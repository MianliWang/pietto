//! `project_values` and `project_table_function` against the oracle, over the
//! corpus and `tools/pcore2/handmade`:
//!
//! ```text
//! PIETTO_AST_DUMPS=<dump_ast.py OUT_DIR> PIETTO_VALUES_HANDMADE=<HANDMADE_OUT> \
//! PIETTO_VALUES_FACTS=<dump_values.py OUT.jsonl> \
//!     cargo test -p pietto-project-core --test values
//! ```
//!
//! The fact lines are the ones `tools/pcore2/dump_values.py` writes.

use crate::common;

use std::sync::Arc;

use common::{py_bool, span};
use pietto_ast::ast_nodes::{
    Ast, ModuleDeclarationKind, TableFunctionFromClause, TableFunctionRelationDef, ValuesBody,
    ValuesRelationDef,
};
use pietto_diag::errors::Diagnostic;
use pietto_project_core::_project::model::ProjectRowSchema;
use pietto_project_core::_project::project_table_function::ProjectTableFunctionRelation;
use pietto_project_core::_project::project_values::{
    ProjectValuesColumn, ProjectValuesLiteral, ProjectValuesRelation,
};
use pyvalue::PyStr;

fn literal(value: &ProjectValuesLiteral) -> String {
    match value {
        ProjectValuesLiteral::Bool(value) => py_bool(*value).to_owned(),
        ProjectValuesLiteral::Int(value) => value.decimal_unlimited(),
        ProjectValuesLiteral::Float(value) => pyvalue::float::repr(*value),
        ProjectValuesLiteral::Decimal(value) => value.format_f(),
        ProjectValuesLiteral::Str(value) => pyvalue::repr::repr_str(&PyStr::from(value.as_str())),
        ProjectValuesLiteral::None => "None".to_owned(),
    }
}

fn columns(
    lines: &mut Vec<String>,
    head: &str,
    columns: &[Arc<ProjectValuesColumn>],
    schema: Option<&Arc<ProjectRowSchema>>,
    diagnostics: &[Arc<Diagnostic>],
) {
    for column in columns {
        let field = &column.field;
        assert!(field.field_def.is_none() && field.provenance.is_none());
        lines.push(format!(
            "{head} C {} {} {} {} {} {} {} {} {} None None",
            column.position,
            column.name,
            column.logical_type,
            py_bool(column.nullable),
            field.name,
            field.resolved_type.name,
            field.resolved_type.kind.value(),
            field.nullability.value(),
            field.result_role.value(),
        ));
    }
    lines.push(match schema {
        None => format!("{head} S None"),
        Some(schema) => format!(
            "{head} S {} {}",
            schema.fields.keys().cloned().collect::<Vec<_>>().join(" "),
            py_bool(schema.is_unknown)
        ),
    });
    for (index, diagnostic) in diagnostics.iter().enumerate() {
        lines.push(format!("{head} D{index:04} {}", diagnostic.repr()));
    }
}

fn facts(ast: &mut Ast) -> Vec<String> {
    let mut lines = Vec::new();
    for raw in ast.ids().collect::<Vec<_>>() {
        if let Some(body) = ast.cast::<ValuesBody>(raw) {
            let head = format!("V {}", span(&ast.get(body).span));
            let view = ast.push(ValuesRelationDef {
                span: ast.get(body).span.clone(),
                name: "v".to_owned(),
                kind: ModuleDeclarationKind::Table,
                body,
            });
            let relation = ProjectValuesRelation::new(ast, view);
            columns(
                &mut lines,
                &head,
                &relation.columns,
                relation.schema.as_ref(),
                &relation.diagnostics,
            );
            for (index, row) in relation.rows.iter().enumerate() {
                let row: Vec<String> = row.iter().map(literal).collect();
                lines.push(format!("{head} R{index:04} {}", row.join(", ")));
            }
        } else if let Some(clause) = ast.cast::<TableFunctionFromClause>(raw) {
            let head = format!("T {}", span(&ast.get(clause).span));
            let view = ast.push(TableFunctionRelationDef {
                span: ast.get(clause).span.clone(),
                name: ast.get(clause).binding_name.clone(),
                kind: ModuleDeclarationKind::Query,
                source: clause,
            });
            let relation = ProjectTableFunctionRelation::new(ast, view);
            columns(
                &mut lines,
                &head,
                &relation.columns,
                relation.schema.as_ref(),
                &relation.diagnostics,
            );
            let arguments: Vec<String> = relation.arguments.iter().map(i64::to_string).collect();
            lines.push(format!(
                "{head} F {} {} [{}] {}",
                relation
                    .signature
                    .as_ref()
                    .map_or("None", |signature| signature.identity.as_str()),
                py_bool(relation.signature.as_ref().is_some_and(|s| s.admitted())),
                arguments.join(", "),
                relation.row_count
            ));
        }
    }
    lines.sort();
    lines
}

#[test]
fn corpus_values_facts() {
    let _floats = pietto_syntax::forge_float_literals::read();
    let expected = common::expected("PIETTO_VALUES_FACTS", "values.jsonl.zst");
    let needles = ["\"ValuesBody\"", "\"TableFunctionFromClause\""];
    let (mut total, mut with_facts, mut lines, mut failures) = (0, 0, 0, Vec::new());
    for (name, mut ast, _) in common::sources(
        "PIETTO_VALUES_HANDMADE",
        "values-handmade.pack.zst",
        &needles,
    ) {
        let found = facts(&mut ast);
        total += 1;
        with_facts += usize::from(!found.is_empty());
        lines += found.len();
        let want = expected.get(&name).cloned().unwrap_or_default();
        if found != want {
            failures.push(format!(
                "{name}:\n{}",
                common::first_difference(&found, &want)
            ));
        }
    }
    println!(
        "{} of {total} sources agree ({with_facts} with facts, {lines} lines)",
        total - failures.len()
    );
    assert_eq!(with_facts, expected.len());
    assert!(failures.is_empty(), "{failures:#?}");
}
