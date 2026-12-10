//! `tests/test_ir_row_equivalence.py`: forged DISTINCT producers, completed outputs and
//! row-equivalence evidence (`project_final_outputs`, `project_row_equivalence`). Rows of this
//! lane only.
//!
//! The Python `init=False` replaces (`equivalence`, `origin`, `uniqueness` of a DISTINCT; `decimal`
//! of an equivalence field) are type-enforced: `ProjectDistinct::new` and
//! `ProjectRowEquivalenceField::new` take only the init fields and derive the rest.

use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, DistinctClause, Id};
use pietto_project_core::_project::project_final_outputs::{
    ProjectCompletedEffectiveOutput, ProjectCompletedOutputField, ProjectCompletedRowDomain,
    ProjectDistinct, ProjectDistinctOrderProof, ProjectEffectiveOutputCompletionEntry,
};
use pyvalue::PyError;

use super::sm::{self, Completed};
use crate::forge::py_panic;

/// `_pietto_ir_sources.distinct_source(type_name, distinct=distinct)`.
fn distinct_source(type_name: &str) -> String {
    format!(
        "shape Row:\n    value: {type_name} | None\n    hidden: Float | None\nsource rows: Row = postgres.table(\"rows\")\nquery result:\n    from rows\n    select distinct:\n        value\n"
    )
}

/// `_pietto_ir_sources.distinct_entry(completed)`: the one completed output of `result`.
fn entry(ast: &Ast, completed: &Completed) -> Arc<ProjectCompletedEffectiveOutput> {
    let matches: Vec<_> = (completed.effective_outputs.entries.iter())
        .filter(|entry| sm::owner_name(ast, &entry.owner()) == "result")
        .collect();
    assert_eq!(matches.len(), 1);
    match matches[0] {
        ProjectEffectiveOutputCompletionEntry::ProjectCompletedEffectiveOutput(entry) => {
            entry.clone()
        }
        _ => panic!("not completed: {:?}", completed.diagnostics),
    }
}

fn distinct_of(entry: &ProjectCompletedEffectiveOutput) -> Arc<ProjectDistinct> {
    entry.row_domain.distinct.clone().expect("a DISTINCT")
}

/// `replace(distinct, clause=..., fields=..., order_proofs=..., global_input=...)`.
fn distinct_with(
    ast: &Ast,
    distinct: &ProjectDistinct,
    clause: Id<DistinctClause>,
    fields: Vec<Arc<ProjectCompletedOutputField>>,
    order_proofs: Vec<ProjectDistinctOrderProof>,
    global_input: bool,
) -> Result<Arc<ProjectDistinct>, PyError> {
    py_panic(|| {
        ProjectDistinct::new(
            ast,
            &distinct.owner,
            clause,
            distinct.root.clone(),
            fields,
            distinct.types.clone(),
            distinct.ordering.clone(),
            order_proofs,
            distinct.input_domain.clone(),
            global_input,
        )
    })
}

/// `replace(row_domain, distinct=distinct)`.
fn row_domain_with(
    domain: &ProjectCompletedRowDomain,
    distinct: Arc<ProjectDistinct>,
) -> Result<Arc<ProjectCompletedRowDomain>, PyError> {
    py_panic(|| {
        ProjectCompletedRowDomain::new(
            domain.kind,
            Some(distinct),
            domain.set_origin.clone(),
            domain.preserved.clone(),
            domain.grouped_basis.clone(),
        )
    })
}

/// `replace(entry, fields=..., schema=..., row_domain=...)`.
fn output_with(
    ast: &Ast,
    entry: &ProjectCompletedEffectiveOutput,
    fields: Vec<Arc<ProjectCompletedOutputField>>,
    schema: Arc<pietto_project_core::_project::model::ProjectRowSchema>,
    row_domain: Arc<ProjectCompletedRowDomain>,
) -> Result<Arc<ProjectCompletedEffectiveOutput>, PyError> {
    let output = ProjectCompletedEffectiveOutput {
        owner: entry.owner.clone(),
        base_entry: entry.base_entry.clone(),
        root: entry.root.clone(),
        fields,
        schema,
        row_domain,
        ordering: entry.ordering.clone(),
        limit: entry.limit.clone(),
        dependencies: entry.dependencies.clone(),
    };
    py_panic(|| ProjectCompletedEffectiveOutput::new(ast, output))
}

/// `replace(field, field=row_field)` (`replace(field)` with its own row field).
fn field_with(
    ast: &Ast,
    field: &ProjectCompletedOutputField,
    row_field: Arc<pietto_project_core::_project::model::ProjectRowField>,
) -> Result<Arc<ProjectCompletedOutputField>, PyError> {
    py_panic(|| {
        ProjectCompletedOutputField::new(
            ast,
            field.owner.clone(),
            field.select_fact.clone(),
            field.selected_output_ordinal,
            field.item,
            field.output_name.clone(),
            field.identity.clone(),
            field.source.clone(),
            field.type_sources.clone(),
            row_field,
            field.result_role,
        )
    })
}

/// tests/test_ir_row_equivalence.py::test_foreign_and_equal_looking_authority_cannot_graft
///
/// The `init=False` replaces (`equivalence`, `origin`, `uniqueness`) are type-enforced.
#[test]
fn test_foreign_and_equal_looking_authority_cannot_graft() {
    let mut ast = Ast::new();
    let (_a, result) = sm::completed_in(&mut ast, "roweq_graft_a", &distinct_source("Int"), &[]);
    let (_b, foreign) = sm::completed_in(&mut ast, "roweq_graft_b", &distinct_source("Int"), &[]);
    let (entry, other) = (entry(&ast, &result), entry(&ast, &foreign));
    let distinct = distinct_of(&entry);
    assert!(other.row_domain.distinct.is_some());
    // `replace(distinct.clause)`: an equal-looking copy of the authored clause node.
    let copy = ast.push(ast.get(distinct.clause).clone());
    assert_py_err!(
        distinct_with(
            &ast,
            &distinct,
            copy,
            distinct.fields.clone(),
            distinct.order_proofs.clone(),
            distinct.global_input,
        ),
        ValueError
    );
    assert_py_err!(
        output_with(
            &ast,
            &entry,
            entry.fields.clone(),
            entry.schema.clone(),
            other.row_domain.clone(),
        ),
        ValueError
    );
    let copies: Vec<_> = (entry.fields.iter())
        .map(|field| field_with(&ast, field, field.field.clone()).expect("a field copy"))
        .collect();
    assert_py_err!(
        output_with(
            &ast,
            &entry,
            copies,
            entry.schema.clone(),
            entry.row_domain.clone()
        ),
        ValueError
    );
}

/// tests/test_ir_row_equivalence.py::test_decimal_parameters_are_exact_not_nullable_or_widened
///
/// `replace(first, decimal=wider.decimal)` is type-enforced (`ProjectRowEquivalenceField::new`
/// derives `decimal` from the field's type authority).
#[test]
fn test_decimal_parameters_are_exact_not_nullable_or_widened() {
    let source = distinct_source("Decimal(10, 2)")
        .replace(
            "    hidden: Float | None",
            "    same: Decimal(10, 2)\n    wider: Decimal(12, 2) | None\n    scale: Decimal(10, 3) | None",
        )
        .replace(
            "        value\n",
            "        value\n        same\n        wider\n        scale\n",
        );
    let one = sm::completed("roweq_decimal_params", &source);
    assert!(one.completed.ok, "{:?}", one.completed.diagnostics);
    let distinct = distinct_of(&entry(&one.ast, &one.completed));
    let [first, same, wider, scale] = &distinct.equivalence.evidence[..] else {
        panic!("four evidence fields")
    };
    assert_eq!(first.decimal, same.decimal);
    assert_ne!(first.decimal, wider.decimal);
    assert_ne!(first.decimal, scale.decimal);
}

/// tests/test_ir_row_equivalence.py::test_decimal_source_type_evidence_cannot_be_substituted
#[test]
fn test_decimal_source_type_evidence_cannot_be_substituted() {
    let source = distinct_source("Decimal(10, 2)")
        .replace(
            "    hidden: Float | None",
            "    other: Decimal(12, 3) | None",
        )
        .replace("        value\n", "        value\n        other\n");
    let one = sm::completed("roweq_decimal_source", &source);
    let ast = &one.ast;
    let entry = entry(ast, &one.completed);
    let distinct = distinct_of(&entry);
    let [first, second] = &entry.fields[..] else {
        panic!("two fields")
    };
    let row_field = Arc::new(pietto_project_core::_project::model::ProjectRowField {
        field_def: second.field.field_def,
        ..(*first.field).clone()
    });
    let forged = field_with(ast, first, row_field).expect("a forged field");
    let forged_fields = vec![forged, second.clone()];
    let result = distinct_with(
        ast,
        &distinct,
        distinct.clause,
        forged_fields.clone(),
        distinct.order_proofs.clone(),
        distinct.global_input,
    )
    .and_then(|forged_distinct| {
        let mut schema = (*entry.schema).clone();
        schema.fields = (forged_fields.iter())
            .map(|f| (f.output_name.clone(), f.field.clone()))
            .collect();
        output_with(
            ast,
            &entry,
            forged_fields.clone(),
            Arc::new(schema),
            row_domain_with(&entry.row_domain, forged_distinct)?,
        )
    });
    assert_py_err!(result, ValueError, "field|type|source");
}

/// tests/test_ir_row_equivalence.py::test_order_evidence_cannot_be_removed
#[test]
fn test_order_evidence_cannot_be_removed() {
    let source = distinct_source("Int") + "    order by:\n        value\n";
    let one = sm::completed("roweq_order_removed", &source);
    let entry = entry(&one.ast, &one.completed);
    let distinct = distinct_of(&entry);
    let result = distinct_with(
        &one.ast,
        &distinct,
        distinct.clause,
        distinct.fields.clone(),
        Vec::new(),
        distinct.global_input,
    )
    .and_then(|forged| {
        output_with(
            &one.ast,
            &entry,
            entry.fields.clone(),
            entry.schema.clone(),
            row_domain_with(&entry.row_domain, forged)?,
        )
    });
    assert_py_err!(result, ValueError, "ORDER|order");
}

/// tests/test_ir_row_equivalence.py::test_distinct_producer_itself_requires_closed_roots
///
/// `mutation="root"` (`root=object()`) is type-enforced (`ProjectFinalOutputRoot`).
#[test]
fn test_distinct_producer_itself_requires_closed_roots() {
    let source = distinct_source("Int") + "    order by:\n        value\n";
    let one = sm::completed("roweq_closed_roots", &source);
    let distinct = distinct_of(&entry(&one.ast, &one.completed));
    let forge = |order_proofs, global_input| {
        distinct_with(
            &one.ast,
            &distinct,
            distinct.clause,
            distinct.fields.clone(),
            order_proofs,
            global_input,
        )
    };
    assert_py_err!(
        forge(distinct.order_proofs.clone(), true),
        TypeError | ValueError
    );
    assert_py_err!(
        forge(Vec::new(), distinct.global_input),
        TypeError | ValueError
    );
}
