//! `tests/test_semantic_window_nullability_formulas.py`: the formula, context
//! and evidence carriers constructed directly, as the Python tests construct
//! them. Wrong-type cases (a string or `True` for an index, a list or set for
//! a tuple, `object()` members, a string reason) are type-enforced: `i64`,
//! `Vec`, the two-element `(NullabilityFormula, NullabilityFormula)` tuple,
//! `EffectiveNullability`, `NullabilityEvaluationFailureReason`.

use std::sync::Arc;

use pietto_semantic::semantic::generic_compatibility::{
    ConcreteTypeExpression, GenericSignature, LogicalTypeIdentity, ParameterDefault,
    SignatureParameter, TypeExpression, TypeVariable, VariableTypeExpression,
};
use pietto_semantic::semantic::model::{EffectiveNullability, TypeKind};
use pietto_semantic::semantic::nullability_formulas::{
    AlwaysNullableFormula, AnyNullableFormula, AnyOfFormula, NonNullFormula,
    NullabilityArgumentEvidence, NullabilityDefaultEvidence, NullabilityEvaluationContext,
    NullabilityEvaluationEvidence, NullabilityEvaluationFailureReason, NullabilityEvaluationMatch,
    NullabilityEvaluationResult, NullabilityEvaluationUnsupported, NullabilityFormula,
    NullabilityFormulaKind, NullableFormula, NullableIfDefaultOmittedFormula,
    SameAsArgumentFormula, SignatureResultFormula, evaluate_signature_result_nullability,
};

use crate::{assert_py_err, forge};

use EffectiveNullability::{NonNull, Nullable, Unknown};

fn variable() -> TypeExpression {
    TypeExpression::VariableTypeExpression(Arc::new(VariableTypeExpression {
        name: "T".to_owned(),
    }))
}

fn int() -> TypeExpression {
    TypeExpression::ConcreteTypeExpression(Arc::new(ConcreteTypeExpression {
        logical_type: LogicalTypeIdentity::new("Int", TypeKind::Builtin).expect("Int"),
    }))
}

fn parameter(
    position: i64,
    type_expression: TypeExpression,
    optional: bool,
    default: Option<ParameterDefault>,
) -> Arc<SignatureParameter> {
    Arc::new(SignatureParameter {
        position,
        type_expression,
        optional,
        default,
    })
}

fn signature(parameters: Vec<Arc<SignatureParameter>>) -> Arc<GenericSignature> {
    let variable_t = Arc::new(TypeVariable {
        name: "T".to_owned(),
        constraints: Vec::new(),
    });
    GenericSignature::new(vec![variable_t], parameters, variable()).expect("a signature")
}

/// `_two_parameter_signature()`.
fn two_parameter_signature() -> Arc<GenericSignature> {
    signature(vec![
        parameter(0, variable(), false, None),
        parameter(1, int(), false, None),
    ])
}

/// `_navigation_signature()`.
fn navigation_signature() -> Arc<GenericSignature> {
    signature(vec![
        parameter(0, variable(), false, None),
        parameter(1, int(), true, None),
        parameter(2, variable(), true, Some(ParameterDefault::Omitted)),
    ])
}

/// `_optional_without_default_signature()`.
fn optional_without_default_signature() -> Arc<GenericSignature> {
    signature(vec![
        parameter(0, variable(), false, None),
        parameter(1, variable(), true, None),
    ])
}

fn non_null() -> NullabilityFormula {
    NullabilityFormula::NonNullFormula(Arc::new(NonNullFormula::new()))
}

fn nullable() -> NullabilityFormula {
    NullabilityFormula::NullableFormula(Arc::new(NullableFormula::new()))
}

fn same(index: i64) -> NullabilityFormula {
    NullabilityFormula::SameAsArgumentFormula(Arc::new(
        SameAsArgumentFormula::new(index).expect("same"),
    ))
}

fn any_nullable(indices: &[i64]) -> NullabilityFormula {
    NullabilityFormula::AnyNullableFormula(Arc::new(
        AnyNullableFormula::new(indices.to_vec()).expect("any"),
    ))
}

fn default_omitted(index: i64) -> NullabilityFormula {
    NullabilityFormula::NullableIfDefaultOmittedFormula(Arc::new(
        NullableIfDefaultOmittedFormula::new(index).expect("default"),
    ))
}

fn any_of(left: NullabilityFormula, right: NullabilityFormula) -> NullabilityFormula {
    NullabilityFormula::AnyOfFormula(Arc::new(AnyOfFormula::new((left, right))))
}

/// `_navigation_formula()`.
fn navigation_formula() -> NullabilityFormula {
    any_of(any_nullable(&[0, 2]), default_omitted(2))
}

/// tests/test_semantic_window_nullability_formulas.py::test_private_module_enum_carrier_and_privacy_shapes_are_exact
///
/// Each carrier's field set is an exhaustive struct pattern (a field added or
/// removed stops the build); frozen, slots and keyword-only construction are
/// type-enforced (`Arc`-shared values, struct literals); `__all__ == ()` and
/// the module's imports are Python module surface.
#[test]
fn test_private_module_enum_carrier_and_privacy_shapes_are_exact() {
    let association =
        SignatureResultFormula::new(navigation_signature(), navigation_formula()).expect("valid");
    let SignatureResultFormula {
        signature: _,
        nullability,
    } = &*association;
    let NullabilityFormula::AnyOfFormula(formula) = nullability else {
        panic!("an AnyOfFormula");
    };
    let AnyOfFormula { children: _, kind } = &**formula;
    assert_eq!(*kind, NullabilityFormulaKind::AnyOf);
    let context = NullabilityEvaluationContext::new(vec![Unknown], vec![1, 2]).expect("context");
    let NullabilityEvaluationContext {
        argument_nullabilities: _,
        omitted_positions: _,
    } = &*context;
    let NullabilityEvaluationResult::NullabilityEvaluationMatch(matched) =
        evaluate_signature_result_nullability(&association, &context)
    else {
        panic!("a match");
    };
    let NullabilityEvaluationMatch { value: _, evidence } = &*matched;
    let NullabilityEvaluationEvidence {
        kind: _,
        value: _,
        arguments: _,
        default: _,
        children,
    } = &**evidence;
    let NullabilityArgumentEvidence {
        parameter_position: _,
        supplied: _,
        value: _,
        contribution: _,
    } = &*children[0].arguments[0];
    let NullabilityDefaultEvidence {
        parameter_position: _,
        omitted: _,
        contribution: _,
    } = &**children[1].default.as_ref().expect("a default row");
    let NullabilityEvaluationUnsupported {
        reason: _,
        parameter_position: _,
    } = NullabilityEvaluationUnsupported {
        reason: NullabilityEvaluationFailureReason::ContextArityMismatch,
        parameter_position: None,
    };
}

/// tests/test_semantic_window_nullability_formulas.py::test_argument_index_scalar_validation_is_exact
#[test]
fn test_argument_index_scalar_validation_is_exact() {
    assert_py_err!(SameAsArgumentFormula::new(-1), ValueError);
    assert_py_err!(NullableIfDefaultOmittedFormula::new(-1), ValueError);
}

/// tests/test_semantic_window_nullability_formulas.py::test_any_nullable_index_tuple_order_duplicates_and_bounds_are_exact
#[test]
fn test_any_nullable_index_tuple_order_duplicates_and_bounds_are_exact() {
    for indices in [vec![1], vec![1, 0], vec![0, 0]] {
        let formula = AnyNullableFormula::new(indices.clone()).expect("valid");
        assert_eq!(formula.argument_indices, indices);
    }
    for indices in [vec![], vec![0, 1, 2], vec![-1]] {
        assert_py_err!(AnyNullableFormula::new(indices), ValueError);
    }
}

/// tests/test_semantic_window_nullability_formulas.py::test_any_of_child_tuple_order_duplicates_and_arity_are_exact
///
/// The empty, one-, three-element and non-formula cases are type-enforced
/// (`children: (NullabilityFormula, NullabilityFormula)`).
#[test]
fn test_any_of_child_tuple_order_duplicates_and_arity_are_exact() {
    for (left, right) in [
        (non_null(), nullable()),
        (nullable(), non_null()),
        (non_null(), non_null()),
    ] {
        let formula = AnyOfFormula::new((left.clone(), right.clone()));
        assert_eq!(formula.children, (left, right));
    }
}

/// tests/test_semantic_window_nullability_formulas.py::test_formula_depth_node_and_child_bounds_are_exact
#[test]
fn test_formula_depth_node_and_child_bounds_are_exact() {
    let cases = [
        (any_of(any_of(non_null(), nullable()), non_null()), "depth"),
        (any_of(non_null(), any_of(nullable(), non_null())), "depth"),
        (any_of(any_nullable(&[0, 2]), same(0)), "references"),
        (
            any_of(any_nullable(&[0, 2]), any_nullable(&[0, 2])),
            "references",
        ),
    ];
    for (formula, pattern) in cases {
        assert_py_err!(
            SignatureResultFormula::new(navigation_signature(), formula),
            ValueError,
            pattern
        );
    }
}

/// tests/test_semantic_window_nullability_formulas.py::test_evaluation_context_container_member_and_order_shapes_are_exact
///
/// The container and member cases (a list, a string member, `True`) are
/// type-enforced (`Vec<EffectiveNullability>`, `Vec<i64>`).
#[test]
fn test_evaluation_context_container_member_and_order_shapes_are_exact() {
    for omitted in [vec![-1], vec![1, 1], vec![2, 1]] {
        assert_py_err!(
            NullabilityEvaluationContext::new(Vec::new(), omitted),
            ValueError
        );
    }
    let context = NullabilityEvaluationContext::new(vec![Unknown], vec![1, 2]).expect("valid");
    assert_eq!(context.argument_nullabilities, [Unknown]);
    assert_eq!(context.omitted_positions, [1, 2]);
}

/// tests/test_semantic_window_nullability_formulas.py::test_signature_result_wrapper_rejects_out_of_range_references
#[test]
fn test_signature_result_wrapper_rejects_out_of_range_references() {
    for formula in [
        same(3),
        any_nullable(&[3]),
        any_nullable(&[0, 3]),
        default_omitted(3),
    ] {
        assert_py_err!(
            SignatureResultFormula::new(navigation_signature(), formula),
            ValueError,
            "outside"
        );
    }
}

/// tests/test_semantic_window_nullability_formulas.py::test_default_reference_requires_optional_omitted_marker
#[test]
fn test_default_reference_requires_optional_omitted_marker() {
    let association =
        SignatureResultFormula::new(navigation_signature(), default_omitted(2)).expect("valid");
    assert_eq!(association.nullability, default_omitted(2));
    assert_py_err!(
        SignatureResultFormula::new(two_parameter_signature(), default_omitted(1)),
        ValueError,
        "optional"
    );
    assert_py_err!(
        SignatureResultFormula::new(optional_without_default_signature(), default_omitted(1)),
        ValueError,
        "ParameterDefault.OMITTED"
    );
    let formula = any_of(default_omitted(2), default_omitted(2));
    let association =
        SignatureResultFormula::new(navigation_signature(), formula.clone()).expect("valid");
    assert_eq!(association.nullability, formula);
}

/// tests/test_semantic_window_nullability_formulas.py::test_evaluation_evidence_carrier_invariants_are_exact
#[test]
fn test_evaluation_evidence_carrier_invariants_are_exact() {
    let argument =
        |parameter_position, supplied, value, contribution| NullabilityArgumentEvidence {
            parameter_position,
            supplied,
            value,
            contribution,
        };
    let supplied = argument(0, true, Some(Unknown), Unknown);
    supplied.__post_init__().expect("valid");
    assert_eq!(supplied.value, Some(supplied.contribution));
    let omitted = argument(2, false, None, NonNull);
    omitted.__post_init__().expect("valid");
    assert_eq!(omitted.value, None);
    assert_py_err!(
        argument(0, true, None, NonNull).__post_init__(),
        TypeError,
        "supplied value must be an exact EffectiveNullability"
    );
    for row in [
        argument(0, true, Some(Unknown), NonNull),
        argument(2, false, Some(Unknown), NonNull),
        argument(2, false, None, Unknown),
    ] {
        assert_py_err!(row.__post_init__(), ValueError);
    }
    let default = NullabilityDefaultEvidence {
        parameter_position: 2,
        omitted: true,
        contribution: NonNull,
    };
    assert_py_err!(default.__post_init__(), ValueError);
    let evidence = NullabilityEvaluationEvidence {
        kind: NullabilityFormulaKind::AnyOf,
        value: NonNull,
        arguments: Vec::new(),
        default: None,
        children: Vec::new(),
    };
    assert_py_err!(evidence.__post_init__(), ValueError);
}

/// tests/test_semantic_window_nullability_formulas.py::test_evaluation_unsupported_carrier_invariants_are_exact
///
/// `wrong-reason` (a string reason) is type-enforced
/// (`NullabilityEvaluationFailureReason`).
#[test]
fn test_evaluation_unsupported_carrier_invariants_are_exact() {
    use NullabilityEvaluationFailureReason as R;
    let unsupported = |reason, parameter_position| NullabilityEvaluationUnsupported {
        reason,
        parameter_position,
    };
    let valid = unsupported(R::ContextArityMismatch, None);
    valid.__post_init__().expect("valid");
    assert_eq!(valid.parameter_position, None);
    for result in [
        unsupported(R::ContextArityMismatch, Some(0)),
        unsupported(R::RequiredParameterOmitted, None),
        unsupported(R::InvalidOmissionContext, None),
    ] {
        assert_py_err!(result.__post_init__(), ValueError);
    }
}

/// tests/test_semantic_window_nullability_formulas.py::test_formula_result_and_evidence_equality_hash_repr_are_repeatable
///
/// `repr` is `Debug`: equal for equal values, with no address in it.
#[test]
fn test_formula_result_and_evidence_equality_hash_repr_are_repeatable() {
    let formula = navigation_formula();
    let wrapper =
        SignatureResultFormula::new(navigation_signature(), formula.clone()).expect("valid");
    let context = NullabilityEvaluationContext::new(vec![Unknown], vec![1, 2]).expect("valid");
    let result = evaluate_signature_result_nullability(&wrapper, &context);
    let reprs = [
        (
            format!("{formula:?}"),
            forge::hash_of(&formula),
            formula == navigation_formula(),
        ),
        (
            format!("{wrapper:?}"),
            forge::hash_of(&wrapper),
            *wrapper == *wrapper,
        ),
        (
            format!("{context:?}"),
            forge::hash_of(&context),
            *context == *context,
        ),
        (
            format!("{result:?}"),
            forge::hash_of(&result),
            result == result.clone(),
        ),
    ];
    let again = [
        format!("{:?}", navigation_formula()),
        format!("{wrapper:?}"),
        format!("{context:?}"),
        format!(
            "{:?}",
            evaluate_signature_result_nullability(&wrapper, &context)
        ),
    ];
    for ((repr, hash, equal), repeated) in reprs.into_iter().zip(again) {
        assert!(equal);
        assert_eq!(repr, repeated);
        assert!(!repr.contains("0x"), "{repr}");
        assert_ne!(hash, 0);
    }
    let _ = (Nullable, AlwaysNullableFormula::new());
}

// ---- l5tsem4 `port-crate` rows: positive evaluations of the formulas ----

/// `_simple_signature()`.
fn simple_signature() -> Arc<GenericSignature> {
    signature(vec![parameter(0, variable(), false, None)])
}

fn context(
    arguments: &[EffectiveNullability],
    omitted: &[i64],
) -> Arc<NullabilityEvaluationContext> {
    NullabilityEvaluationContext::new(arguments.to_vec(), omitted.to_vec()).expect("a context")
}

fn evaluate(
    signature: Arc<GenericSignature>,
    formula: NullabilityFormula,
    arguments: &[EffectiveNullability],
    omitted: &[i64],
) -> NullabilityEvaluationResult {
    let association = SignatureResultFormula::new(signature, formula).expect("an association");
    evaluate_signature_result_nullability(&association, &context(arguments, omitted))
}

/// `_match(...)`: the evaluation must be a match.
fn matched(
    signature: Arc<GenericSignature>,
    formula: NullabilityFormula,
    arguments: &[EffectiveNullability],
    omitted: &[i64],
) -> Arc<NullabilityEvaluationMatch> {
    match evaluate(signature, formula, arguments, omitted) {
        NullabilityEvaluationResult::NullabilityEvaluationMatch(found) => found,
        other => panic!("a match, not {other:?}"),
    }
}

fn unsupported_result(
    reason: NullabilityEvaluationFailureReason,
    parameter_position: Option<i64>,
) -> NullabilityEvaluationResult {
    NullabilityEvaluationResult::NullabilityEvaluationUnsupported(Arc::new(
        NullabilityEvaluationUnsupported {
            reason,
            parameter_position,
        },
    ))
}

fn evidence(
    kind: NullabilityFormulaKind,
    value: EffectiveNullability,
) -> NullabilityEvaluationEvidence {
    NullabilityEvaluationEvidence {
        kind,
        value,
        arguments: Vec::new(),
        default: None,
        children: Vec::new(),
    }
}

fn argument_row(
    parameter_position: i64,
    value: Option<EffectiveNullability>,
    contribution: EffectiveNullability,
) -> Arc<NullabilityArgumentEvidence> {
    Arc::new(NullabilityArgumentEvidence {
        parameter_position,
        supplied: value.is_some(),
        value,
        contribution,
    })
}

/// `_join(left, right)`.
fn join(left: EffectiveNullability, right: EffectiveNullability) -> EffectiveNullability {
    if [left, right].contains(&Nullable) {
        Nullable
    } else if [left, right].contains(&Unknown) {
        Unknown
    } else {
        NonNull
    }
}

/// tests/test_semantic_window_nullability_formulas.py::test_formula_kind_values_and_union_inventory_are_exact
///
/// `kind` is no constructor argument of any variant (`init=False`): `new()`
/// sets it. The source text pins (`ALL_OF` absent) are Python module surface;
/// the closed seven-kind enum is the Rust witness.
#[test]
fn test_formula_kind_values_and_union_inventory_are_exact() {
    use NullabilityFormulaKind as K;
    assert_eq!(
        K::ALL,
        [
            K::NonNull,
            K::Nullable,
            K::SameAsArg,
            K::AnyNullable,
            K::AlwaysNullable,
            K::NullableIfDefaultOmitted,
            K::AnyOf,
        ]
    );
    assert_eq!(
        K::ALL.iter().map(|kind| kind.value()).collect::<Vec<_>>(),
        [
            "non_null",
            "nullable",
            "same_as_arg",
            "any_nullable",
            "always_nullable",
            "nullable_if_default_omitted",
            "any_of",
        ]
    );
    let variants = [
        non_null(),
        nullable(),
        same(0),
        any_nullable(&[0]),
        NullabilityFormula::AlwaysNullableFormula(Arc::new(AlwaysNullableFormula::new())),
        default_omitted(2),
        any_of(non_null(), nullable()),
    ];
    assert_eq!(
        variants
            .iter()
            .map(NullabilityFormula::kind)
            .collect::<Vec<_>>(),
        K::ALL
    );
}

/// tests/test_semantic_window_nullability_formulas.py::test_constant_formulas_evaluate_with_distinct_ordered_evidence
#[test]
fn test_constant_formulas_evaluate_with_distinct_ordered_evidence() {
    let always = NullabilityFormula::AlwaysNullableFormula(Arc::new(AlwaysNullableFormula::new()));
    for (formula, kind, expected) in [
        (non_null(), NullabilityFormulaKind::NonNull, NonNull),
        (nullable(), NullabilityFormulaKind::Nullable, Nullable),
        (always, NullabilityFormulaKind::AlwaysNullable, Nullable),
    ] {
        let found = matched(simple_signature(), formula, &[NonNull], &[]);
        assert_eq!(
            *found,
            NullabilityEvaluationMatch {
                value: expected,
                evidence: Arc::new(evidence(kind, expected)),
            }
        );
    }
}

/// tests/test_semantic_window_nullability_formulas.py::test_nullable_and_always_nullable_are_distinct_structural_identities
#[test]
fn test_nullable_and_always_nullable_are_distinct_structural_identities() {
    let always = NullabilityFormula::AlwaysNullableFormula(Arc::new(AlwaysNullableFormula::new()));
    assert_ne!(nullable(), always);
    assert_eq!(nullable().kind(), NullabilityFormulaKind::Nullable);
    assert_eq!(always.kind(), NullabilityFormulaKind::AlwaysNullable);
    assert_ne!(format!("{:?}", nullable()), format!("{always:?}"));
    for formula in [nullable(), always] {
        assert_eq!(
            matched(simple_signature(), formula, &[Unknown], &[]).value,
            Nullable
        );
    }
}

/// tests/test_semantic_window_nullability_formulas.py::test_same_as_argument_three_state_truth_table_is_exact
#[test]
fn test_same_as_argument_three_state_truth_table_is_exact() {
    for &value in EffectiveNullability::ALL {
        let found = matched(simple_signature(), same(0), &[value], &[]);
        assert_eq!(found.value, value);
        assert_eq!(
            *found.evidence,
            NullabilityEvaluationEvidence {
                arguments: vec![argument_row(0, Some(value), value)],
                ..evidence(NullabilityFormulaKind::SameAsArg, value)
            }
        );
    }
}

/// tests/test_semantic_window_nullability_formulas.py::test_any_nullable_all_non_null_and_ordered_evidence_are_exact
#[test]
fn test_any_nullable_all_non_null_and_ordered_evidence_are_exact() {
    for indices in [&[0][..], &[0, 1], &[1, 0], &[0, 0]] {
        let found = matched(
            two_parameter_signature(),
            any_nullable(indices),
            &[NonNull, NonNull],
            &[],
        );
        assert_eq!(found.value, NonNull);
        let arguments = &found.evidence.arguments;
        assert_eq!(
            arguments
                .iter()
                .map(|row| row.parameter_position)
                .collect::<Vec<_>>(),
            indices
        );
        assert!(arguments.iter().all(|row| row.contribution == NonNull));
    }
}

/// tests/test_semantic_window_nullability_formulas.py::test_any_nullable_nullable_precedence_is_exact
#[test]
fn test_any_nullable_nullable_precedence_is_exact() {
    for values in [
        &[Nullable][..],
        &[Nullable, NonNull],
        &[NonNull, Nullable],
        &[Nullable, Unknown],
        &[Unknown, Nullable],
        &[Nullable, Nullable],
    ] {
        let indices = (0..values.len() as i64).collect::<Vec<_>>();
        let signature = if values.len() == 1 {
            simple_signature()
        } else {
            two_parameter_signature()
        };
        let found = matched(signature, any_nullable(&indices), values, &[]);
        assert_eq!(found.value, Nullable);
        assert_eq!(
            found
                .evidence
                .arguments
                .iter()
                .map(|row| row.value.expect("supplied"))
                .collect::<Vec<_>>(),
            values
        );
    }
}

/// tests/test_semantic_window_nullability_formulas.py::test_any_nullable_unknown_precedence_is_exact
#[test]
fn test_any_nullable_unknown_precedence_is_exact() {
    for (values, indices) in [
        (&[Unknown][..], &[0][..]),
        (&[Unknown, NonNull], &[0, 1]),
        (&[NonNull, Unknown], &[0, 1]),
        (&[Unknown, Unknown], &[0, 1]),
        (&[Unknown, NonNull], &[0, 0]),
    ] {
        let signature = if values.len() == 1 {
            simple_signature()
        } else {
            two_parameter_signature()
        };
        let found = matched(signature, any_nullable(indices), values, &[]);
        assert_eq!(found.value, Unknown);
    }
}

/// tests/test_semantic_window_nullability_formulas.py::test_default_omission_formula_supplied_and_omitted_results_are_exact
#[test]
fn test_default_omission_formula_supplied_and_omitted_results_are_exact() {
    for omitted in [false, true] {
        let (arguments, omissions): (&[EffectiveNullability], &[i64]) = if omitted {
            (&[NonNull, NonNull], &[2])
        } else {
            (&[NonNull, NonNull, Unknown], &[])
        };
        let found = matched(
            navigation_signature(),
            default_omitted(2),
            arguments,
            omissions,
        );
        let expected = if omitted { Nullable } else { NonNull };
        assert_eq!(
            *found,
            NullabilityEvaluationMatch {
                value: expected,
                evidence: Arc::new(NullabilityEvaluationEvidence {
                    default: Some(Arc::new(NullabilityDefaultEvidence {
                        parameter_position: 2,
                        omitted,
                        contribution: expected,
                    })),
                    ..evidence(NullabilityFormulaKind::NullableIfDefaultOmitted, expected)
                }),
            }
        );
    }
}

/// tests/test_semantic_window_nullability_formulas.py::test_any_of_complete_three_state_truth_table_is_exact
#[test]
fn test_any_of_complete_three_state_truth_table_is_exact() {
    for &left in EffectiveNullability::ALL {
        for &right in EffectiveNullability::ALL {
            let found = matched(
                two_parameter_signature(),
                any_of(same(0), same(1)),
                &[left, right],
                &[],
            );
            assert_eq!(found.value, join(left, right));
            assert_eq!(
                found
                    .evidence
                    .children
                    .iter()
                    .map(|child| child.value)
                    .collect::<Vec<_>>(),
                [left, right]
            );
        }
    }
}

/// tests/test_semantic_window_nullability_formulas.py::test_any_of_evaluates_every_child_in_declared_order
///
/// The source pin (`child_results = tuple(`) is Python text; both unsupported
/// orders returning the omitted child's refusal is the behaviour it pins.
#[test]
fn test_any_of_evaluates_every_child_in_declared_order() {
    use NullabilityFormulaKind as K;
    let kinds = |found: &NullabilityEvaluationMatch| {
        found
            .evidence
            .children
            .iter()
            .map(|child| child.kind)
            .collect::<Vec<_>>()
    };
    let found = matched(
        navigation_signature(),
        any_of(nullable(), non_null()),
        &[NonNull],
        &[1, 2],
    );
    assert_eq!(kinds(&found), [K::Nullable, K::NonNull]);
    let always =
        || NullabilityFormula::AlwaysNullableFormula(Arc::new(AlwaysNullableFormula::new()));
    let found = matched(
        navigation_signature(),
        any_of(always(), always()),
        &[NonNull],
        &[1, 2],
    );
    assert_eq!(kinds(&found), [K::AlwaysNullable, K::AlwaysNullable]);
    for formula in [any_of(same(2), same(0)), any_of(same(0), same(2))] {
        assert_eq!(
            evaluate(navigation_signature(), formula, &[Unknown], &[1, 2]),
            unsupported_result(
                NullabilityEvaluationFailureReason::OmittedArgumentReferenced,
                Some(2)
            )
        );
    }
}

/// tests/test_semantic_window_nullability_formulas.py::test_signature_result_wrapper_accepts_valid_formula_references
#[test]
fn test_signature_result_wrapper_accepts_valid_formula_references() {
    let always = NullabilityFormula::AlwaysNullableFormula(Arc::new(AlwaysNullableFormula::new()));
    for formula in [
        non_null(),
        nullable(),
        always,
        same(0),
        any_nullable(&[0, 2]),
        navigation_formula(),
    ] {
        let association =
            SignatureResultFormula::new(navigation_signature(), formula.clone()).expect("valid");
        assert_eq!(association.signature, navigation_signature());
        assert_eq!(association.nullability, formula);
    }
}

/// tests/test_semantic_window_nullability_formulas.py::test_incompatible_contexts_return_ordered_structured_unsupported
#[test]
fn test_incompatible_contexts_return_ordered_structured_unsupported() {
    use NullabilityEvaluationFailureReason as R;
    type Case = (
        &'static [EffectiveNullability],
        &'static [i64],
        R,
        Option<i64>,
    );
    let cases: [Case; 8] = [
        (&[NonNull; 4], &[], R::ContextArityMismatch, None),
        (&[], &[0, 1, 2], R::RequiredParameterOmitted, Some(0)),
        (&[NonNull], &[2], R::MissingArgumentNullability, Some(1)),
        (&[NonNull], &[1], R::MissingArgumentNullability, Some(2)),
        (&[NonNull; 2], &[2, 3], R::InvalidOmissionContext, Some(3)),
        (&[NonNull; 2], &[1, 2], R::InvalidOmissionContext, Some(1)),
        (&[NonNull; 3], &[3], R::InvalidOmissionContext, Some(3)),
        (&[NonNull; 3], &[2], R::InvalidOmissionContext, Some(2)),
    ];
    for (arguments, omissions, reason, position) in cases {
        assert_eq!(
            evaluate(navigation_signature(), non_null(), arguments, omissions),
            unsupported_result(reason, position),
            "{arguments:?} {omissions:?}"
        );
    }
}

/// tests/test_semantic_window_nullability_formulas.py::test_omitted_same_as_arg_fails_closed_and_any_nullable_is_neutral
#[test]
fn test_omitted_same_as_arg_fails_closed_and_any_nullable_is_neutral() {
    assert_eq!(
        evaluate(navigation_signature(), same(2), &[NonNull], &[1, 2]),
        unsupported_result(
            NullabilityEvaluationFailureReason::OmittedArgumentReferenced,
            Some(2)
        )
    );
    for value in [NonNull, Unknown, Nullable] {
        let found = matched(
            navigation_signature(),
            any_nullable(&[0, 2]),
            &[value],
            &[1, 2],
        );
        assert_eq!(found.value, value);
        assert_eq!(found.evidence.arguments[1], argument_row(2, None, NonNull));
    }
}

/// tests/test_semantic_window_nullability_formulas.py::test_lag_lead_omitted_default_readiness_formula_is_exact
#[test]
fn test_lag_lead_omitted_default_readiness_formula_is_exact() {
    for &value in EffectiveNullability::ALL {
        let found = matched(
            navigation_signature(),
            navigation_formula(),
            &[value],
            &[1, 2],
        );
        assert_eq!(found.value, Nullable);
        let [any, omission] = &found.evidence.children[..] else {
            panic!("two children");
        };
        assert_eq!(
            any.arguments,
            [
                argument_row(0, Some(value), value),
                argument_row(2, None, NonNull)
            ]
        );
        assert_eq!(
            omission.default.as_deref(),
            Some(&NullabilityDefaultEvidence {
                parameter_position: 2,
                omitted: true,
                contribution: Nullable,
            })
        );
    }
}

/// tests/test_semantic_window_nullability_formulas.py::test_lag_lead_supplied_default_truth_matrix_is_exact
#[test]
fn test_lag_lead_supplied_default_truth_matrix_is_exact() {
    for &value in EffectiveNullability::ALL {
        for &default in EffectiveNullability::ALL {
            let found = matched(
                navigation_signature(),
                navigation_formula(),
                &[value, Unknown, default],
                &[],
            );
            assert_eq!(found.value, join(value, default));
            let [any, omission] = &found.evidence.children[..] else {
                panic!("two children");
            };
            assert_eq!(
                any.arguments
                    .iter()
                    .map(|row| (row.parameter_position, row.value))
                    .collect::<Vec<_>>(),
                [(0, Some(value)), (2, Some(default))]
            );
            assert_eq!(
                omission.default.as_deref(),
                Some(&NullabilityDefaultEvidence {
                    parameter_position: 2,
                    omitted: false,
                    contribution: NonNull,
                })
            );
        }
    }
}

/// tests/test_semantic_window_nullability_formulas.py::test_lag_and_lead_readiness_associations_are_identity_free
///
/// The field set (`signature`, `nullability`; no `lag`/`lead`) is an
/// exhaustive struct pattern.
#[test]
fn test_lag_and_lead_readiness_associations_are_identity_free() {
    let build = || {
        SignatureResultFormula::new(navigation_signature(), navigation_formula()).expect("valid")
    };
    let association = build();
    assert_eq!(*association, *build());
    let SignatureResultFormula {
        signature: _,
        nullability: _,
    } = &*association;
}

/// tests/test_semantic_window_nullability_formulas.py::test_signature_match_omissions_compose_without_type_binding_changes
#[test]
fn test_signature_match_omissions_compose_without_type_binding_changes() {
    use pietto_semantic::semantic::generic_compatibility::{
        SignatureBindingResult, bind_signature,
    };
    let int = LogicalTypeIdentity::new("Int", TypeKind::Builtin).expect("Int");
    let text = LogicalTypeIdentity::new("Text", TypeKind::Builtin).expect("Text");
    let cases = [
        (vec![text.clone()], vec![NonNull], vec![1, 2], Nullable),
        (
            vec![text.clone(), int.clone()],
            vec![NonNull, NonNull],
            vec![2],
            Nullable,
        ),
        (
            vec![text.clone(), int.clone(), text.clone()],
            vec![Unknown, NonNull, NonNull],
            vec![],
            Unknown,
        ),
        (
            vec![int.clone(), int.clone(), int.clone()],
            vec![Nullable, NonNull, NonNull],
            vec![],
            Nullable,
        ),
    ];
    for (arguments, facts, expected_omitted, expected_value) in cases {
        let bound = arguments.iter().cloned().map(Some).collect::<Vec<_>>();
        let SignatureBindingResult::SignatureMatch(binding) =
            bind_signature(&navigation_signature(), &bound)
        else {
            panic!("a signature match");
        };
        assert_eq!(binding.result_type, arguments[0]);
        assert_eq!(binding.omitted_positions, expected_omitted);
        let found = matched(
            navigation_signature(),
            navigation_formula(),
            &facts,
            &binding.omitted_positions,
        );
        assert_eq!(found.value, expected_value);
    }
}
