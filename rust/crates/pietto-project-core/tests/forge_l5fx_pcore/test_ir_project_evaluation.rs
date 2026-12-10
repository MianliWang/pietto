//! `tests/test_ir_project_evaluation.py`: the evaluation context stage.

use std::sync::Arc;

use pietto_project_core::_project::project_ir_properties::ProjectIRProvidedProperty;

use super::ir::{build_stage, declared, semantic_project};
use super::sources::EVALUATION_SOURCE;
use crate::forge::{drop_last, dup_first, graft_from};

/// tests/test_ir_project_evaluation.py::test_context_carriers_are_private_frozen_complete_and_canonical
///
/// Frozen, `__slots__`, keyword-only and `__all__ == ()` are type-enforced
/// (`ProjectIRAggregateEvaluationContext`, `ProjectIRWindowOperatorEvaluationContext`,
/// `ProjectIRWindowResultEvaluationContext`, `ProjectIREvaluationContextStage`).
#[test]
fn test_context_carriers_are_private_frozen_complete_and_canonical() {
    let (stages, semantic) = semantic_project(
        "evaluation_canonical",
        &[("main.pietto", EVALUATION_SOURCE)],
    );
    let stage = build_stage(&stages, &semantic);
    assert_eq!(
        (stage.aggregate_contexts.iter())
            .map(|context| declared(&context.semantic_facts))
            .collect::<Vec<_>>(),
        [
            "aggregate_only",
            "grouped",
            "where_group",
            "satisfying",
            "full"
        ]
    );
    assert_eq!(
        (stage.window_operator_contexts.iter())
            .map(|context| declared(&context.semantic_facts))
            .collect::<Vec<_>>(),
        ["windowed", "full"]
    );
    assert_eq!(
        (stage.window_result_contexts.iter())
            .map(|context| (
                declared(&context.operator_context.semantic_facts),
                context
                    .window_fact
                    .output_name
                    .clone()
                    .expect("an output name")
            ))
            .collect::<Vec<_>>(),
        [
            ("windowed".to_owned(), "ranking".to_owned()),
            ("windowed".to_owned(), "ranked".to_owned()),
            ("full".to_owned(), "ranking".to_owned()),
        ]
    );
    let fragments = (stage.aggregate_contexts.iter())
        .map(|context| context.fragment.semantic_facts())
        .chain(
            (stage.window_operator_contexts.iter())
                .map(|context| context.fragment.semantic_facts()),
        );
    assert!(
        fragments
            .map(|facts| declared(&facts))
            .all(|name| name != "broken")
    );
}

/// tests/test_ir_project_evaluation.py::test_contexts_reuse_exact_effects_and_reject_rebuilt_semantic_policy_effect
///
/// `not hasattr(aggregate, "aggregate_policy")` is type-enforced
/// (`ProjectIRAggregateEvaluationContext` declares no such field).
#[test]
fn test_contexts_reuse_exact_effects_and_reject_rebuilt_semantic_policy_effect() {
    let (stages, semantic) = semantic_project(
        "evaluation_authority",
        &[("main.pietto", EVALUATION_SOURCE)],
    );
    let stage = build_stage(&stages, &semantic);
    let aggregate = &stage.aggregate_contexts[0];
    let result = &stage.window_result_contexts[0];
    assert_py_err!(
        replace!(&**aggregate; semantic_facts = Arc::new((*aggregate.semantic_facts).clone())),
        ValueError,
        "exact semantic authority"
    );
    assert_py_err!(
        replace!(&**result; policy = Arc::new((*result.policy).clone())),
        ValueError,
        "policy/effect authority"
    );
    assert_py_err!(
        replace!(&**result; effect = Arc::new((*result.effect).clone())),
        ValueError,
        "policy/effect authority"
    );
    let property_stage = &result.operator_context.fragment.property_stage;
    assert!(property_stage.provided.iter().any(|property| matches!(
        property,
        ProjectIRProvidedProperty::ProjectIRProvidedEvaluationPolicy(policy)
            if Arc::ptr_eq(policy, &result.policy)
    )));
    assert!((property_stage.effects.iter()).any(|effect| Arc::ptr_eq(effect, &result.effect)));
}

/// tests/test_ir_project_evaluation.py::test_evaluation_stage_rejects_missing_duplicate_and_foreign_contexts
#[test]
fn test_evaluation_stage_rejects_missing_duplicate_and_foreign_contexts() {
    let (stages, semantic) =
        semantic_project("evaluation_complete", &[("main.pietto", EVALUATION_SOURCE)]);
    let stage = build_stage(&stages, &semantic);
    assert_py_err!(
        replace!(&*stage; aggregate_contexts = drop_last(&stage.aggregate_contexts)),
        ValueError,
        "complete aggregate"
    );
    assert_py_err!(
        replace!(&*stage; aggregate_contexts = dup_first(&stage.aggregate_contexts)),
        ValueError,
        "complete aggregate"
    );
    assert_py_err!(
        replace!(&*stage; window_result_contexts = drop_last(&stage.window_result_contexts)),
        ValueError,
        "complete window-result"
    );
    let (foreign_stages, foreign_semantic) =
        semantic_project("evaluation_foreign", &[("main.pietto", EVALUATION_SOURCE)]);
    let foreign = build_stage(&foreign_stages, &foreign_semantic);
    assert_py_err!(
        replace!(&*stage; window_operator_contexts = graft_from(
            &stage.window_operator_contexts,
            &foreign.window_operator_contexts,
        )),
        ValueError,
        "complete window contexts"
    );
}
