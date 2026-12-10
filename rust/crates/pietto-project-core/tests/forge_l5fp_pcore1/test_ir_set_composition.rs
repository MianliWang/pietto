//! `tests/test_ir_set_composition.py`: forged set scopes, operand uses, operations, fields and
//! type evidence (`project_set_operations`, `project_final_outputs`,
//! `project_row_equivalence`). Rows of this lane only.

use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, Definition};
use pietto_project_core::_project::project_final_outputs::{
    ProjectCompletedSetOutput, ProjectCompletedSetOutputField,
    ProjectEffectiveOutputCompletionEntry as Entry,
};
use pietto_project_core::_project::project_row_equivalence::ProjectRowEquivalenceField;
use pietto_project_core::_project::project_set_operations::{
    ProjectSetInputScope, ProjectSetOperandUse, ProjectSetOperation,
};
use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as OccDef;

use super::common::outputs_with_entries;
use super::sm::{self, Completed};
use crate::forge::py_panic;

/// `_pietto_ir_sources.set_source(replay=False)`.
const SET_SOURCE: &str = "shape Left:\n    id: Int\nshape Right:\n    other: Int | None\nsource lhs: Left = postgres.table(\"lhs\")\nsource rhs: Right = postgres.table(\"rhs\")\ntable combined:\n    union all lhs, rhs\n";

/// `_pietto_ir_sources.set_entry(completed)`, asserted a completed set output.
fn entry(ast: &Ast, completed: &Completed) -> Arc<ProjectCompletedSetOutput> {
    let matches: Vec<&Entry> = (completed.effective_outputs.entries.iter())
        .filter(|entry| sm::owner_name(ast, &entry.owner()) == "combined")
        .collect();
    assert_eq!(matches.len(), 1);
    match matches[0] {
        Entry::ProjectCompletedSetOutput(entry) => entry.clone(),
        _ => panic!("not a set output: {:?}", completed.diagnostics),
    }
}

fn local_and_foreign(name: &str, source: &str) -> (Ast, Completed, Completed) {
    let mut ast = Ast::new();
    let (_local, local) = sm::completed_in(&mut ast, &format!("{name}_local"), source, &[]);
    let (_foreign, foreign) = sm::completed_in(&mut ast, &format!("{name}_foreign"), source, &[]);
    (ast, local, foreign)
}

/// tests/test_ir_set_composition.py::test_foreign_operand_and_field_authority_cannot_graft
///
/// `replace(entry, fields=other.fields)` (`init=False`) is type-enforced:
/// `ProjectCompletedSetOutput::new(ast, root)` derives `fields`.
#[test]
fn test_foreign_operand_and_field_authority_cannot_graft() {
    let (ast, local, foreign) = local_and_foreign("set_graft", SET_SOURCE);
    let (entry, other) = (entry(&ast, &local), entry(&ast, &foreign));
    let [first, second] = &entry.root.uses[..] else {
        panic!("two uses")
    };
    let forges = [
        (
            second.resolution.clone(),
            first.dependency.clone(),
            first.authority.clone(),
        ),
        (
            first.resolution.clone(),
            second.dependency.clone(),
            first.authority.clone(),
        ),
        (
            first.resolution.clone(),
            first.dependency.clone(),
            other.root.uses[0].authority.clone(),
        ),
    ];
    for (resolution, dependency, authority) in forges {
        assert_py_err!(
            py_panic(|| ProjectSetOperandUse::new(
                &ast,
                first.scope.clone(),
                resolution,
                dependency,
                authority
            )),
            ValueError
        );
    }
    assert_py_err!(
        py_panic(|| ProjectSetOperation::new(
            &ast,
            entry.root.scope.clone(),
            vec![first.clone(), first.clone()]
        )),
        ValueError
    );
    assert_py_err!(
        py_panic(|| ProjectCompletedSetOutputField::new(
            entry.root.clone(),
            other.root.columns[0].clone(),
            entry.fields[0].output_position,
        )),
        ValueError
    );
    let entries = (local.effective_outputs.entries.iter())
        .map(|e| match e {
            Entry::ProjectCompletedSetOutput(e) if Arc::ptr_eq(e, &entry) => {
                Entry::ProjectCompletedSetOutput(other.clone())
            }
            e => e.clone(),
        })
        .collect();
    assert_py_err!(
        outputs_with_entries(&ast, &local.effective_outputs, entries),
        ValueError
    );
    assert!(matches!(
        entry.owner().definition,
        OccDef::Definition(Definition::SetRelationDef(_))
    ));
}

/// tests/test_ir_set_composition.py::test_scope_cannot_claim_current_owner_is_already_available
#[test]
fn test_scope_cannot_claim_current_owner_is_already_available() {
    let one = sm::completed("set_owner_available", SET_SOURCE);
    let (ast, completed) = (&one.ast, &one.completed);
    let entry = entry(ast, completed);
    let result = py_panic(|| {
        let scope = &entry.root.scope;
        let mut available = scope.available.clone();
        available.push(Entry::ProjectCompletedSetOutput(entry.clone()));
        let scope = Arc::new(ProjectSetInputScope::new(
            ast,
            scope.completion.clone(),
            scope.base_entry.clone(),
            available,
        ));
        let uses = (entry.root.uses.iter())
            .map(|r#use| {
                Arc::new(ProjectSetOperandUse::new(
                    ast,
                    scope.clone(),
                    r#use.resolution.clone(),
                    r#use.dependency.clone(),
                    r#use.authority.clone(),
                ))
            })
            .collect();
        let root = Arc::new(ProjectSetOperation::new(ast, scope, uses));
        ProjectCompletedSetOutput::new(ast, root)
    })
    .and_then(|forged| {
        let entries = (completed.effective_outputs.entries.iter())
            .map(|e| match e {
                Entry::ProjectCompletedSetOutput(e) if Arc::ptr_eq(e, &entry) => {
                    Entry::ProjectCompletedSetOutput(forged.clone())
                }
                e => e.clone(),
            })
            .collect();
        outputs_with_entries(ast, &completed.effective_outputs, entries)
    });
    assert_py_err!(result, ValueError);
}

/// tests/test_ir_set_composition.py::test_foreign_unused_scope_entry_is_still_a_graft
#[test]
fn test_foreign_unused_scope_entry_is_still_a_graft() {
    let (ast, local, foreign) = local_and_foreign("set_unused_graft", SET_SOURCE);
    let scope = &entry(&ast, &local).root.scope;
    let mut available = scope.available.clone();
    available.push(foreign.effective_outputs.entries[0].clone());
    assert_py_err!(
        py_panic(|| ProjectSetInputScope::new(
            &ast,
            scope.completion.clone(),
            scope.base_entry.clone(),
            available
        )),
        ValueError
    );
}

/// tests/test_ir_set_composition.py::test_foreign_type_root_cannot_certify_computed_input
#[test]
fn test_foreign_type_root_cannot_certify_computed_input() {
    let (before, after) = SET_SOURCE.split_once("table combined:").expect("a set");
    let source = format!(
        "{before}table computed:\n    from lhs\n    select:\n        value = 1\ntable combined:{}",
        after.replace("lhs, rhs", "computed, computed")
    );
    let (ast, local, foreign) = local_and_foreign("set_foreign_types", &source);
    let entry = entry(&ast, &local);
    let evidence = &entry.root.uses[0].fields[0];
    let foreign_types = (foreign.completion.plan.attribution._authority)
        .type_source_resolutions
        .clone();
    assert_py_err!(
        py_panic(|| ProjectRowEquivalenceField::new(
            &ast,
            evidence.selected.clone(),
            foreign_types
        )),
        ValueError
    );
}
