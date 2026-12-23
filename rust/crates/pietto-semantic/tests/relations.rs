//! `_flat_relational_admission` and `semantic.relations` against the oracle:
//!
//! ```text
//! PIETTO_AST_DUMPS=<dumps dir> PIETTO_RELATION_FACTS=<dump_relations.py OUT.txt> \
//!     cargo test -p pietto-semantic --test integration relations::
//! ```

use crate::common;

use common::{check_corpus, sp, walk};
use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Ast, ConditionalExpr, Definition, JoinClause, NodeId, Script};
use pietto_semantic::_flat_relational_admission::{
    legacy_flat_refusals, syntax_diagnostics, unsupported_join,
};
use pietto_semantic::py::RelationDefinitionOrDiagnostic;
use pietto_semantic::semantic::constructor_calls::written_extremum;
use pietto_semantic::semantic::relations::{
    RelationDefinition, join_target, resolve_relation_inputs,
};

fn definition_name(ast: &Ast, d: Definition) -> Option<String> {
    let raw = d.raw();
    ast.fields(raw)
        .iter()
        .find(|(name, _)| *name == "name")
        .map(|_| match d {
            Definition::TypeDef(id) => ast.get(id).name.clone(),
            Definition::EnumDef(id) => ast.get(id).name.clone(),
            Definition::ConstraintDef(id) => ast.get(id).name.clone(),
            Definition::DeriveDef(id) => ast.get(id).name.clone(),
            Definition::ShapeDef(id) => ast.get(id).name.clone(),
            Definition::SourceDef(id) => ast.get(id).name.clone(),
            Definition::TableDef(id) => ast.get(id).name.clone(),
            Definition::QueryDef(id) => ast.get(id).name.clone(),
            Definition::SetRelationDef(id) => ast.get(id).name.clone(),
            Definition::BlockRelationDef(id) => ast.get(id).name.clone(),
            Definition::FunctionDef(id) => ast.get(id).name.clone(),
            Definition::CheckRuleDef(id) => ast.get(id).name.clone(),
        })
}

fn relation(ast: &Ast, r: RelationDefinition) -> String {
    format!("{}@{}", ast.kind(r.raw()).name(), sp(ast, r.raw()))
}

fn facts(ast: &mut Ast, root: NodeId) -> Vec<String> {
    let ast = &*ast;
    let script = ast.cast::<Script>(root).expect("a Script");
    let definitions = ast.get(script).definitions.clone();
    let mut symbols: IndexMap<String, Definition> = IndexMap::new();
    for &d in &definitions {
        if let Some(name) = definition_name(ast, d) {
            symbols.insert(name, d);
        }
    }
    let mut lines = Vec::new();
    for &d in &definitions {
        for distinct in [false, true] {
            for joins in [false, true] {
                let found: Vec<String> = syntax_diagnostics(ast, d, distinct, joins)
                    .iter()
                    .map(|x| x.repr())
                    .collect();
                lines.push(format!(
                    "S {} {}{} {}",
                    sp(ast, d.raw()),
                    u8::from(distinct),
                    u8::from(joins),
                    found.join(" | ")
                ));
            }
        }
    }
    for (index, d) in legacy_flat_refusals(ast, script).iter().enumerate() {
        lines.push(format!("F {index:04} {}", d.repr()));
    }
    let (resolutions, diagnostics) = resolve_relation_inputs(ast, script, &symbols);
    for (index, (clause, r)) in resolutions.iter().enumerate() {
        lines.push(format!(
            "R {index:04} {} {}",
            sp(ast, clause.raw()),
            relation(ast, *r)
        ));
    }
    for (index, d) in diagnostics.iter().enumerate() {
        lines.push(format!("R d{index:04} {}", d.repr()));
    }
    for raw in walk(ast, root) {
        let Some(clause) = ast.cast::<JoinClause>(raw) else {
            continue;
        };
        let target = match join_target(ast, clause, &symbols) {
            RelationDefinitionOrDiagnostic::RelationDefinition(r) => relation(ast, r),
            RelationDefinitionOrDiagnostic::Diagnostic(d) => d.repr(),
        };
        lines.push(format!(
            "J {} {} {target}",
            sp(ast, raw),
            u8::from(unsupported_join(ast, clause))
        ));
    }
    for raw in walk(ast, root) {
        let Some(conditional) = ast.cast::<ConditionalExpr>(raw) else {
            continue;
        };
        let shown = written_extremum(ast, conditional).map_or_else(
            || "-".to_owned(),
            |(name, left, chosen, parts)| {
                let parts: Vec<String> = parts.iter().map(|x| sp(ast, x.raw())).collect();
                format!(
                    "{name} {} {} {}",
                    sp(ast, left.raw()),
                    sp(ast, chosen.raw()),
                    parts.join(",")
                )
            },
        );
        lines.push(format!("X {} {shown}", sp(ast, raw)));
    }
    lines
}

#[test]
fn corpus_relation_facts() {
    check_corpus("PIETTO_RELATION_FACTS", "relations.txt.zst", facts);
}
