//! `tests/test_semantic_join_conditions.py`: forged JOIN ON conditions, references, fields and
//! null-rejection proofs (`project_join_conditions`). Rows of this lane only.
//!
//! The Python `init=False` replaces (`ready`, a field's `binding`/`input_field`/`nullability`/
//! `value_type`) are type-enforced: `ProjectJoinCondition::replaced` and
//! `ProjectJoinConditionField::new` take only the init fields and derive the rest.

use std::sync::Arc;

use pietto_ast::ast_nodes::Ast;
use pietto_project_core::_project::project_join_conditions::{
    ProjectJoinConditionField, ProjectJoinConditionReference, ProjectJoinNullRejection,
    build_project_join_conditions,
};

use super::sm::{self, Completed};
use crate::forge::py_panic;

/// `_completed(tmp_path / "local", source)` and `_completed(tmp_path / "foreign", source)` in
/// one arena.
fn local_and_foreign(name: &str, source: &str) -> (Ast, Completed, Completed) {
    let mut ast = Ast::new();
    let (_local_project, local) = sm::completed_in(&mut ast, &format!("{name}_local"), source, &[]);
    let (_foreign_project, foreign) =
        sm::completed_in(&mut ast, &format!("{name}_foreign"), source, &[]);
    (ast, local, foreign)
}

/// tests/test_semantic_join_conditions.py::test_foreign_root_and_forged_positive_are_rejected
///
/// `replace(fact, ready=True)` is type-enforced (`ready` is derived, not a parameter of
/// `ProjectJoinCondition::replaced`).
#[test]
fn test_foreign_root_and_forged_positive_are_rejected() {
    let (ast, local, foreign) = local_and_foreign(
        "cond_foreign_root",
        &sm::source(Some("lhs.id == r.id"), "inner"),
    );
    let fact = sm::conditions(&local)[0].clone();
    let foreign_use = sm::conditions(&foreign)[0].r#use.clone();
    assert_py_err!(
        py_panic(|| fact.replaced(&ast, fact.ledger.clone(), foreign_use, fact.inputs.clone())),
        ValueError,
        "exact"
    );
}

/// tests/test_semantic_join_conditions.py::test_sound_ordered_null_rejection_proofs
#[test]
fn test_sound_ordered_null_rejection_proofs() {
    let cases: [(&str, usize); 8] = [
        ("r.key is None", 0),
        ("r.key is not None", 1),
        ("r.key > 0", 1),
        ("lhs.id == r.id and lhs.id == r.id", 4),
        ("lhs.allow_any", 1),
        ("lhs.id + r.id > 0", 0),
        ("lhs.allow_any or r.allow_any", 0),
        ("lhs.id == r.id and (lhs.key == r.key or lhs.allow_any)", 2),
    ];
    for (index, (predicate, proofs)) in cases.into_iter().enumerate() {
        let one = sm::completed(
            &format!("cond_null_proofs_{index}"),
            &sm::source(Some(predicate), "inner"),
        );
        let fact = sm::conditions(&one.completed)[0].clone();
        assert!(fact.ready, "{predicate}");
        assert_eq!(fact.null_rejections.len(), proofs, "{predicate}");
        for proof in &fact.null_rejections {
            assert!(Arc::ptr_eq(&proof.condition(), &fact));
            let target = proof.reference.target.as_ref().expect("a target");
            assert!(Arc::ptr_eq(&proof.field, target));
            assert!(
                fact.references
                    .iter()
                    .any(|r| Arc::ptr_eq(r, &proof.reference))
            );
            assert!(Arc::ptr_eq(&proof.field.environment(), &fact.environment));
        }
        if proofs > 0 {
            let proof = &fact.null_rejections[0];
            assert_py_err!(
                py_panic(|| ProjectJoinNullRejection::new(
                    &one.ast,
                    Arc::downgrade(&fact),
                    &fact,
                    100,
                    proof.reference.clone(),
                )),
                ValueError,
                "exact"
            );
        }
    }
}

/// tests/test_semantic_join_conditions.py::test_condition_rejects_equal_looking_foreign_input_root
#[test]
fn test_condition_rejects_equal_looking_foreign_input_root() {
    let (mut ast, local, foreign) = local_and_foreign(
        "cond_foreign_input",
        &sm::source(Some("lhs.id == r.id"), "inner"),
    );
    let set = sm::conditions(&local)[0].root();
    let ledger = set.uses.ledgers[0].clone();
    let foreign_target = sm::conditions(&foreign)[0].r#use.target_binding.clone();
    let graft = Arc::new(
        replace!(&*ledger.bindings[1] => &ast;
            target = foreign_target.target.clone(),
            output = foreign_target.output.clone(),
        )
        .expect("a binding"),
    );
    let r#use = Arc::new(
        replace!(&*ledger.uses[0] => &ast; target_binding = graft.clone()).expect("a use"),
    );
    let grafted_ledger = Arc::new(
        replace!(&*ledger => &ast;
            bindings = vec![ledger.bindings[0].clone(), graft],
            uses = vec![r#use],
        )
        .expect("a ledger"),
    );
    let grafted_uses =
        Arc::new(replace!(&*set.uses => &ast; ledgers = vec![grafted_ledger]).expect("uses"));
    assert_py_err!(
        py_panic(|| build_project_join_conditions(&mut ast, &grafted_uses)),
        ValueError,
        "exact"
    );
}

/// tests/test_semantic_join_conditions.py::test_field_reference_and_proof_constructors_enforce_membership
///
/// The `init=False` replaces of a field (`binding`, `input_field`, `nullability`, `value_type`)
/// are type-enforced (`ProjectJoinConditionField::new(environment, position, rows)` derives
/// them); `position=-1` is excluded by its `usize` parameter, so the port forges the first
/// position past the environment's rows.
#[test]
fn test_field_reference_and_proof_constructors_enforce_membership() {
    let (ast, local, foreign) = local_and_foreign(
        "cond_membership",
        &sm::source(Some("lhs.id == r.id and lhs.key == r.key"), "inner"),
    );
    let local = sm::conditions(&local)[0].clone();
    let foreign = sm::conditions(&foreign)[0].clone();
    let local_field = local.references[0].target.clone().expect("a local field");
    assert!(foreign.references[0].target.is_some());
    let proof = &local.null_rejections[0];
    assert_py_err!(
        py_panic(|| ProjectJoinNullRejection::new(
            &ast,
            Arc::downgrade(&local),
            &local,
            usize::try_from(proof.conjunct_position).expect("a position"),
            foreign.references[0].clone(),
        )),
        ValueError,
        "exact"
    );
    assert_py_err!(
        py_panic(|| ProjectJoinConditionReference::new(
            &ast,
            &local.references[0].environment,
            1000
        )),
        ValueError,
        "exact"
    );
    let environment = local_field.environment();
    assert_py_err!(
        py_panic(|| ProjectJoinConditionField::new(
            local_field.environment.clone(),
            environment._rows.len(),
            &environment._rows,
        )),
        ValueError,
        "exact"
    );
}
