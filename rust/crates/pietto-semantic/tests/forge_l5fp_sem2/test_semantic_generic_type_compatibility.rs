//! `tests/test_semantic_generic_type_compatibility.py`: the generic
//! compatibility carriers' `__post_init__` refusals and binding failures.
//! Every `TypeError` case of the Python file (a non-`str` name, a `str`
//! kind or constraint, a list for a tuple, a `bool`/`str` position, an
//! `int` optional, a `str` default, a non-expression or non-signature
//! member) is type-enforced (Q1): `String`, `TypeKind`, `Vec<TypeConstraint>`,
//! `i64`, `bool`, `Option<ParameterDefault>`, `TypeExpression`,
//! `&GenericSignature`, `&[Option<Arc<LogicalTypeIdentity>>]`. `repr()`
//! texts and frozen assignment (`Arc`) have no Rust image.

use std::sync::Arc;

use pietto_semantic::semantic::generic_compatibility::{
    ConcreteTypeExpression, GenericSignature, LogicalTypeIdentity, OverloadOutcome, OverloadSet,
    ParameterDefault, SignatureBindingResult as Bound, SignatureMatch, SignatureMismatch,
    SignatureParameter, TypeConstraint as C, TypeExpression, TypeVariable, TypeVariableBinding,
    VariableTypeExpression, bind_signature, select_overload, supports_constraint,
};
use pietto_semantic::semantic::model::TypeKind;
use pyvalue::PyError;

use crate::assert_py_err;
use crate::forge::hash_of;

fn builtin(name: &str) -> Arc<LogicalTypeIdentity> {
    LogicalTypeIdentity::new(name, TypeKind::Builtin).unwrap()
}

fn concrete(logical_type: &Arc<LogicalTypeIdentity>) -> TypeExpression {
    TypeExpression::ConcreteTypeExpression(Arc::new(ConcreteTypeExpression {
        logical_type: logical_type.clone(),
    }))
}

fn variable(name: &str) -> TypeExpression {
    TypeExpression::VariableTypeExpression(Arc::new(VariableTypeExpression {
        name: name.to_owned(),
    }))
}

fn parameter(position: i64, type_expression: TypeExpression, optional: bool) -> SignatureParameter {
    SignatureParameter {
        position,
        type_expression,
        optional,
        default: None,
    }
}

fn type_variable(name: &str, constraints: &[C]) -> TypeVariable {
    TypeVariable {
        name: name.to_owned(),
        constraints: constraints.to_vec(),
    }
}

/// `_concrete_signature(parameter_types, result)`.
fn concrete_signature(
    parameter_types: &[&Arc<LogicalTypeIdentity>],
    result: &Arc<LogicalTypeIdentity>,
) -> Arc<GenericSignature> {
    concrete_signature_from(parameter_types, result, None)
}

/// `_concrete_signature(parameter_types, result, optional_from=optional_from)`.
fn concrete_signature_from(
    parameter_types: &[&Arc<LogicalTypeIdentity>],
    result: &Arc<LogicalTypeIdentity>,
    optional_from: Option<usize>,
) -> Arc<GenericSignature> {
    let parameters = (parameter_types.iter().enumerate())
        .map(|(index, logical_type)| {
            let optional = optional_from.is_some_and(|from| index >= from);
            Arc::new(parameter(index as i64, concrete(logical_type), optional))
        })
        .collect();
    GenericSignature::new(vec![], parameters, concrete(result)).unwrap()
}

/// `_variable_signature(constraints, repeated=repeated)`.
fn variable_signature(constraints: &[C], repeated: bool) -> Arc<GenericSignature> {
    variable_signature_with(constraints, repeated, false, None)
}

/// `_variable_signature(constraints, repeated=, optional=, result=)`.
fn variable_signature_with(
    constraints: &[C],
    repeated: bool,
    optional: bool,
    result: Option<&Arc<LogicalTypeIdentity>>,
) -> Arc<GenericSignature> {
    let mut parameters = vec![Arc::new(parameter(0, variable("T"), optional))];
    if repeated {
        parameters.push(Arc::new(parameter(1, variable("T"), false)));
    }
    GenericSignature::new(
        vec![Arc::new(type_variable("T", constraints))],
        parameters,
        result.map_or_else(|| variable("T"), concrete),
    )
    .unwrap()
}

fn signature(
    type_variables: Vec<TypeVariable>,
    parameters: Vec<SignatureParameter>,
    result: TypeExpression,
) -> Result<Arc<GenericSignature>, PyError> {
    GenericSignature::new(
        type_variables.into_iter().map(Arc::new).collect(),
        parameters.into_iter().map(Arc::new).collect(),
        result,
    )
}

fn args(types: &[Option<&Arc<LogicalTypeIdentity>>]) -> Vec<Option<Arc<LogicalTypeIdentity>>> {
    types.iter().map(|item| item.cloned()).collect()
}

/// `_assert_unsupported(result, mismatch_type)`.
fn mismatch(result: Bound) -> SignatureMismatch {
    match result {
        Bound::SignatureUnsupported(unsupported) => unsupported.mismatch.clone(),
        Bound::SignatureMatch(matched) => panic!("matched: {matched:?}"),
    }
}

fn matched(result: Bound) -> Arc<SignatureMatch> {
    match result {
        Bound::SignatureMatch(matched) => matched,
        Bound::SignatureUnsupported(unsupported) => panic!("unsupported: {unsupported:?}"),
    }
}

/// tests/test_semantic_generic_type_compatibility.py::test_private_module_enum_carrier_and_privacy_shapes_are_exact
///
/// Enum member orders and values; the dataclass/slots/keyword-only and
/// import/`__all__`/`hasattr(pietto, ...)` pins are Python surface (Q1, no
/// Rust image).
#[test]
fn test_private_module_enum_carrier_and_privacy_shapes_are_exact() {
    assert_eq!(C::ALL, [C::Scalar, C::Comparable, C::Orderable, C::Numeric]);
    assert_eq!(ParameterDefault::ALL, [ParameterDefault::Omitted]);
    assert_eq!(
        OverloadOutcome::ALL,
        [
            OverloadOutcome::Match,
            OverloadOutcome::Unsupported,
            OverloadOutcome::Ambiguous
        ]
    );
    assert_eq!(
        C::ALL.iter().map(|item| item.value()).collect::<Vec<_>>(),
        ["scalar", "comparable", "orderable", "numeric"]
    );
}

/// tests/test_semantic_generic_type_compatibility.py::test_logical_type_identity_validation_equality_hash_and_repr_are_exact
///
/// The `name-type` and `kind-type` cases (`TypeError`) are type-enforced;
/// the `repr` substrings have no Rust image.
#[test]
fn test_logical_type_identity_validation_equality_hash_and_repr_are_exact() {
    assert_eq!(
        builtin("Int"),
        LogicalTypeIdentity::new("Int", TypeKind::Builtin).unwrap()
    );
    let value = LogicalTypeIdentity::new("OrderState", TypeKind::Enum).unwrap();
    assert_eq!(
        (value.name.as_str(), value.kind),
        ("OrderState", TypeKind::Enum)
    );
    let shape = || LogicalTypeIdentity::new("OrderRow", TypeKind::Shape).unwrap();
    assert_eq!(hash_of(&shape()), hash_of(&shape()));
    assert_ne!(
        value,
        LogicalTypeIdentity::new("orderState", TypeKind::Enum).unwrap()
    );
    assert_eq!(
        [builtin("Int"), builtin("Int")]
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len(),
        1
    );
    assert_py_err!(
        LogicalTypeIdentity::new("not-valid", TypeKind::Enum),
        ValueError,
        "logical type name must match"
    );
    assert_py_err!(
        LogicalTypeIdentity::new("Alias", TypeKind::TypeAlias),
        ValueError,
        "must be BUILTIN, ENUM, or SHAPE"
    );
    assert_py_err!(
        LogicalTypeIdentity::new("Integer", TypeKind::Builtin),
        ValueError,
        "not in the exact catalog"
    );
}

/// tests/test_semantic_generic_type_compatibility.py::test_type_variable_name_and_constraint_validation_is_exact
///
/// `name-type`, `container`, `member` (`TypeError`) and `frozen` are
/// type-enforced; `repr` has no Rust image.
#[test]
fn test_type_variable_name_and_constraint_validation_is_exact() {
    let valid = |name: &str, constraints: &[C]| {
        let value = type_variable(name, constraints);
        value.__post_init__().unwrap();
        value
    };
    assert!(valid("T", &[]).constraints.is_empty());
    assert_eq!(
        valid("T", &[C::Numeric, C::Scalar]).constraints,
        [C::Numeric, C::Scalar]
    );
    assert_ne!(valid("T", &[]), valid("t", &[]));
    assert_py_err!(
        type_variable("T-U", &[]).__post_init__(),
        ValueError,
        "type variable name must match"
    );
    assert_py_err!(
        type_variable("T", &[C::Scalar, C::Scalar]).__post_init__(),
        ValueError,
        "constraints must be unique"
    );
    hash_of(&valid("T", &[C::Numeric]));
}

/// tests/test_semantic_generic_type_compatibility.py::test_alias_unknown_deferred_and_decimal_precision_boundaries_are_exact
///
/// `decimal`: the field set is an exhaustive pattern (no precision/scale).
#[test]
fn test_alias_unknown_deferred_and_decimal_precision_boundaries_are_exact() {
    assert_py_err!(
        LogicalTypeIdentity::new("Unknown", TypeKind::Unknown),
        ValueError,
        "BUILTIN, ENUM, or SHAPE"
    );
    for name in ["DateTime", "Time", "Interval", "Money", "Currency", "Null"] {
        assert_py_err!(
            LogicalTypeIdentity::new(name, TypeKind::Builtin),
            ValueError,
            "not in the exact catalog"
        );
    }
    let LogicalTypeIdentity { name: _, kind: _ } = &*builtin("Decimal");
}

/// tests/test_semantic_generic_type_compatibility.py::test_concrete_and_variable_type_expression_shapes_are_exact
///
/// `concrete-member`, `variable-type` (`TypeError`) and `frozen` are
/// type-enforced; `shape` is the exhaustive patterns.
#[test]
fn test_concrete_and_variable_type_expression_shapes_are_exact() {
    let int = builtin("Int");
    assert_eq!(
        ConcreteTypeExpression {
            logical_type: int.clone()
        }
        .logical_type,
        int
    );
    let reference = VariableTypeExpression {
        name: "T".to_owned(),
    };
    reference.__post_init__().unwrap();
    assert_eq!(reference.name, "T");
    assert_eq!(concrete(&int), concrete(&int));
    hash_of(&reference);
    assert_py_err!(
        VariableTypeExpression {
            name: "T-U".to_owned()
        }
        .__post_init__(),
        ValueError,
        "reference name must match"
    );
    let ConcreteTypeExpression { logical_type: _ } = ConcreteTypeExpression { logical_type: int };
    let VariableTypeExpression { name: _ } = reference;
}

/// tests/test_semantic_generic_type_compatibility.py::test_parameter_position_optional_and_default_contract_is_exact
///
/// `bool-position`, `position-type`, `expression`, `optional-type` and
/// `default-type` (`TypeError`) are type-enforced.
#[test]
fn test_parameter_position_optional_and_default_contract_is_exact() {
    let expression = concrete(&builtin("Int"));
    let required = parameter(0, expression.clone(), false);
    required.__post_init__().unwrap();
    assert_eq!((required.optional, required.default), (false, None));
    let optional = parameter(0, expression.clone(), true);
    optional.__post_init__().unwrap();
    assert_eq!((optional.optional, optional.default), (true, None));
    let marker = SignatureParameter {
        default: Some(ParameterDefault::Omitted),
        ..optional
    };
    marker.__post_init__().unwrap();
    assert_eq!(marker.default, Some(ParameterDefault::Omitted));
    assert_py_err!(
        parameter(-1, expression.clone(), false).__post_init__(),
        ValueError,
        "position must be nonnegative"
    );
    assert_py_err!(
        SignatureParameter {
            default: Some(ParameterDefault::Omitted),
            ..required
        }
        .__post_init__(),
        ValueError,
        "default requires optional=True"
    );
}

/// tests/test_semantic_generic_type_compatibility.py::test_generic_signature_constructor_and_reference_invariants_are_exact
///
/// `containers` and `member` (`TypeError`) are type-enforced.
#[test]
fn test_generic_signature_constructor_and_reference_invariants_are_exact() {
    let int = builtin("Int");
    let t = || type_variable("T", &[]);
    assert!(
        signature(vec![], vec![], concrete(&int))
            .unwrap()
            .parameters
            .is_empty()
    );
    let optional_only = signature(
        vec![t()],
        vec![parameter(0, variable("T"), true)],
        variable("T"),
    )
    .unwrap();
    assert_eq!(optional_only.type_variables, [Arc::new(t())]);
    let cases: [(
        Vec<TypeVariable>,
        Vec<SignatureParameter>,
        TypeExpression,
        &str,
    ); 6] = [
        (
            vec![t(), t()],
            vec![parameter(0, variable("T"), false)],
            variable("T"),
            "names must be unique",
        ),
        (
            vec![],
            vec![parameter(1, concrete(&int), false)],
            concrete(&int),
            "positions must be continuous",
        ),
        (
            vec![],
            vec![
                parameter(0, concrete(&int), true),
                parameter(1, concrete(&int), false),
            ],
            concrete(&int),
            "trailing suffix",
        ),
        (
            vec![],
            vec![parameter(0, variable("T"), false)],
            concrete(&int),
            "reference declared variables",
        ),
        (
            vec![],
            vec![],
            variable("T"),
            "reference declared variables",
        ),
        (
            vec![t()],
            vec![],
            variable("T"),
            "must appear in a parameter",
        ),
    ];
    for (type_variables, parameters, result, pattern) in cases {
        assert_py_err!(
            signature(type_variables, parameters, result),
            ValueError,
            pattern
        );
    }
}

/// tests/test_semantic_generic_type_compatibility.py::test_unconstrained_and_repeated_variable_binding_is_exact
///
/// `arguments-container` and `signature-member` (`TypeError`) are type-enforced.
#[test]
fn test_unconstrained_and_repeated_variable_binding_is_exact() {
    let (int, float) = (builtin("Int"), builtin("Float"));
    let one = matched(bind_signature(
        &variable_signature(&[], false),
        &args(&[Some(&int)]),
    ));
    assert_eq!(
        one.bindings,
        [Arc::new(TypeVariableBinding {
            variable_name: "T".to_owned(),
            logical_type: int.clone(),
            first_parameter_position: 0
        })]
    );
    let enum_type = LogicalTypeIdentity::new("OrderState", TypeKind::Enum).unwrap();
    assert_eq!(
        matched(bind_signature(
            &variable_signature(&[], false),
            &args(&[Some(&enum_type)])
        ))
        .result_type,
        enum_type
    );
    assert_eq!(
        matched(bind_signature(
            &variable_signature(&[], true),
            &args(&[Some(&int), Some(&int)])
        ))
        .bindings
        .len(),
        1
    );
    match mismatch(bind_signature(
        &variable_signature(&[], true),
        &args(&[Some(&int), Some(&float)]),
    )) {
        SignatureMismatch::RepeatedVariableMismatch(mismatch) => {
            assert_eq!(mismatch.parameter_position, 1)
        }
        other => panic!("{other:?}"),
    }
}

/// tests/test_semantic_generic_type_compatibility.py::test_binding_failures_are_structured_ordered_and_fail_closed
///
/// `member-type` (`("Int",)`, `TypeError`) is type-enforced.
#[test]
fn test_binding_failures_are_structured_ordered_and_fail_closed() {
    let [int, float, text, uuid, bool_] = ["Int", "Float", "Text", "UUID", "Bool"].map(builtin);
    match mismatch(bind_signature(
        &variable_signature(&[], true),
        &args(&[None, Some(&float)]),
    )) {
        SignatureMismatch::UnresolvedArgument(mismatch) => {
            assert_eq!(mismatch.parameter_position, 0)
        }
        other => panic!("{other:?}"),
    }
    match mismatch(bind_signature(
        &concrete_signature(&[&int, &text], &bool_),
        &args(&[Some(&float), None]),
    )) {
        SignatureMismatch::ConcreteTypeMismatch(mismatch) => {
            assert_eq!(mismatch.parameter_position, 0)
        }
        other => panic!("{other:?}"),
    }
    match mismatch(bind_signature(
        &variable_signature(&[C::Numeric], true),
        &args(&[Some(&text), Some(&uuid)]),
    )) {
        SignatureMismatch::RepeatedVariableMismatch(mismatch) => {
            assert_eq!(mismatch.parameter_position, 1)
        }
        other => panic!("{other:?}"),
    }
    for (constraints, expected) in [
        (&[C::Numeric][..], C::Numeric),
        (&[C::Orderable, C::Numeric][..], C::Orderable),
    ] {
        match mismatch(bind_signature(
            &variable_signature(constraints, false),
            &args(&[Some(&text)]),
        )) {
            SignatureMismatch::ConstraintMismatch(mismatch) => {
                assert_eq!(mismatch.constraint, expected)
            }
            other => panic!("{other:?}"),
        }
    }
}

/// tests/test_semantic_generic_type_compatibility.py::test_binding_results_are_immutable_hashable_and_repeatable
///
/// Frozen assignment is type-enforced (`Arc<SignatureMatch>`).
#[test]
fn test_binding_results_are_immutable_hashable_and_repeatable() {
    let (int, float) = (builtin("Int"), builtin("Float"));
    let signature = variable_signature(&[C::Scalar, C::Comparable], true);
    let first = bind_signature(&signature, &args(&[Some(&int), Some(&int)]));
    let second = bind_signature(&signature, &args(&[Some(&int), Some(&int)]));
    assert_eq!(first, second);
    assert_eq!(hash_of(&first), hash_of(&second));
    matched(first);
    let mismatched = bind_signature(&signature, &args(&[Some(&int), Some(&float)]));
    hash_of(&mismatched);
    assert_eq!(
        mismatched,
        bind_signature(&signature, &args(&[Some(&int), Some(&float)]))
    );
}

/// tests/test_semantic_generic_type_compatibility.py::test_overload_collection_preserves_order_and_duplicate_rows
///
/// `invalid` (a list, a `"signature"` member: `TypeError`) is type-enforced
/// (`Vec<Arc<GenericSignature>>`).
#[test]
fn test_overload_collection_preserves_order_and_duplicate_rows() {
    let (int, text) = (builtin("Int"), builtin("Text"));
    let int_signature = concrete_signature(&[&int], &int);
    let text_signature = concrete_signature(&[&text], &text);
    for signatures in [
        vec![],
        vec![int_signature.clone()],
        vec![text_signature.clone(), int_signature.clone()],
        vec![int_signature.clone(), int_signature.clone()],
    ] {
        assert_eq!(
            OverloadSet {
                signatures: signatures.clone()
            }
            .signatures,
            signatures
        );
    }
}

/// tests/test_semantic_generic_type_compatibility.py::test_complete_type_by_constraint_truth_matrix_is_exact
///
/// `_MATRIX_ROWS` x `TypeConstraint` (declaration order), plus the
/// unresolved (`None`) row.
#[test]
fn test_complete_type_by_constraint_truth_matrix_is_exact() {
    let rows: [(Option<(&str, TypeKind)>, [bool; 4]); 14] = [
        (
            Some(("Any", TypeKind::Builtin)),
            [true, false, false, false],
        ),
        (
            Some(("Bool", TypeKind::Builtin)),
            [true, true, false, false],
        ),
        (
            Some(("Bytes", TypeKind::Builtin)),
            [true, false, false, false],
        ),
        (Some(("Date", TypeKind::Builtin)), [true, true, true, false]),
        (
            Some(("Decimal", TypeKind::Builtin)),
            [true, true, true, true],
        ),
        (Some(("Float", TypeKind::Builtin)), [true, true, true, true]),
        (Some(("Int", TypeKind::Builtin)), [true, true, true, true]),
        (
            Some(("Json", TypeKind::Builtin)),
            [true, false, false, false],
        ),
        (
            Some(("Text", TypeKind::Builtin)),
            [true, true, false, false],
        ),
        (
            Some(("Timestamp", TypeKind::Builtin)),
            [true, true, true, false],
        ),
        (
            Some(("UUID", TypeKind::Builtin)),
            [true, true, false, false],
        ),
        (Some(("OrderState", TypeKind::Enum)), [false; 4]),
        (Some(("OrderRow", TypeKind::Shape)), [false; 4]),
        (None, [false; 4]),
    ];
    for (row, expected) in rows {
        let logical_type = row.map(|(name, kind)| LogicalTypeIdentity::new(name, kind).unwrap());
        for (&constraint, expected) in C::ALL.iter().zip(expected) {
            assert_eq!(
                supports_constraint(logical_type.as_deref(), constraint),
                expected,
                "{row:?} {constraint:?}"
            );
        }
    }
}

/// tests/test_semantic_generic_type_compatibility.py::test_concrete_mixed_and_independent_variable_binding_is_exact
#[test]
fn test_concrete_mixed_and_independent_variable_binding_is_exact() {
    let [int, float, text, uuid, bool_] = ["Int", "Float", "Text", "UUID", "Bool"].map(builtin);
    // concrete
    let result = matched(bind_signature(
        &concrete_signature(&[&int], &text),
        &args(&[Some(&int)]),
    ));
    assert_eq!(result.result_type, text);
    // concrete-mismatch
    match mismatch(bind_signature(
        &concrete_signature(&[&int], &text),
        &args(&[Some(&float)]),
    )) {
        SignatureMismatch::ConcreteTypeMismatch(mismatch) => assert_eq!(mismatch.expected, int),
        other => panic!("{other:?}"),
    }
    // mixed
    let mixed = signature(
        vec![type_variable("T", &[])],
        vec![
            parameter(0, concrete(&text), false),
            parameter(1, variable("T"), false),
        ],
        variable("T"),
    )
    .unwrap();
    let result = matched(bind_signature(&mixed, &args(&[Some(&text), Some(&int)])));
    assert_eq!(result.result_type, int);
    // independent
    let independent = signature(
        vec![type_variable("U", &[]), type_variable("T", &[])],
        vec![
            parameter(0, variable("T"), false),
            parameter(1, variable("U"), false),
        ],
        variable("U"),
    )
    .unwrap();
    let result = matched(bind_signature(
        &independent,
        &args(&[Some(&int), Some(&text)]),
    ));
    assert_eq!(
        (result.bindings.iter())
            .map(|binding| binding.variable_name.as_str())
            .collect::<Vec<_>>(),
        ["T", "U"]
    );
    assert_eq!(result.result_type, text);
    // zero
    assert_eq!(
        bind_signature(&concrete_signature(&[], &bool_), &[]),
        Bound::SignatureMatch(Arc::new(SignatureMatch {
            bindings: vec![],
            result_type: bool_.clone(),
            constraint_evidence: vec![],
            omitted_positions: vec![],
        }))
    );
    // ordered
    match mismatch(bind_signature(
        &concrete_signature(&[&int, &text], &bool_),
        &args(&[Some(&int), Some(&uuid)]),
    )) {
        SignatureMismatch::ConcreteTypeMismatch(mismatch) => {
            assert_eq!(mismatch.parameter_position, 1)
        }
        other => panic!("{other:?}"),
    }
}

/// tests/test_semantic_generic_type_compatibility.py::test_exact_logical_identity_binding_has_no_case_or_kind_coercion
#[test]
fn test_exact_logical_identity_binding_has_no_case_or_kind_coercion() {
    let identity = |name: &str, kind| LogicalTypeIdentity::new(name, kind).unwrap();
    let b = |name: &str| identity(name, TypeKind::Builtin);
    let cases = [
        (b("Int"), b("Float")),
        (b("Float"), b("Decimal")),
        (b("Text"), b("UUID")),
        (b("Date"), b("Text")),
        (b("Bool"), b("Int")),
        (
            identity("OrderState", TypeKind::Enum),
            identity("orderState", TypeKind::Enum),
        ),
        (
            identity("Entity", TypeKind::Enum),
            identity("Entity", TypeKind::Shape),
        ),
        (
            identity("OrderRow", TypeKind::Shape),
            identity("orderRow", TypeKind::Shape),
        ),
    ];
    let bool_ = b("Bool");
    for (expected, actual) in cases {
        match mismatch(bind_signature(
            &concrete_signature(&[&expected], &bool_),
            &args(&[Some(&actual)]),
        )) {
            SignatureMismatch::ConcreteTypeMismatch(mismatch) => {
                assert_eq!(mismatch.actual, actual)
            }
            other => panic!("{other:?}"),
        }
    }
}

/// tests/test_semantic_generic_type_compatibility.py::test_optional_trailing_parameter_binding_and_omission_is_exact
#[test]
fn test_optional_trailing_parameter_binding_and_omission_is_exact() {
    let [int, text, uuid, bool_] = ["Int", "Text", "UUID", "Bool"].map(builtin);
    let omitted = |signature: &GenericSignature,
                   arguments: &[Option<&Arc<LogicalTypeIdentity>>]| {
        matched(bind_signature(signature, &args(arguments)))
            .omitted_positions
            .clone()
    };
    // omitted
    assert_eq!(
        omitted(
            &concrete_signature_from(&[&int, &text], &bool_, Some(1)),
            &[Some(&int)]
        ),
        [1]
    );
    // default
    let default = signature(
        vec![],
        vec![SignatureParameter {
            position: 0,
            type_expression: concrete(&int),
            optional: true,
            default: Some(ParameterDefault::Omitted),
        }],
        concrete(&bool_),
    )
    .unwrap();
    assert_eq!(omitted(&default, &[]), [0]);
    // supplied
    assert_eq!(
        omitted(
            &concrete_signature_from(&[&int], &bool_, Some(0)),
            &[Some(&int)]
        ),
        [0; 0]
    );
    // unbound
    match mismatch(bind_signature(
        &variable_signature_with(&[], false, true, None),
        &[],
    )) {
        SignatureMismatch::UnboundResult(mismatch) => assert_eq!(mismatch.variable_name, "T"),
        other => panic!("{other:?}"),
    }
    // optional-result
    assert_eq!(
        matched(bind_signature(
            &variable_signature_with(&[], false, true, None),
            &args(&[Some(&text)])
        ))
        .result_type,
        text
    );
    // two-omitted
    assert_eq!(
        omitted(
            &concrete_signature_from(&[&int, &text], &bool_, Some(0)),
            &[]
        ),
        [0, 1]
    );
    // one-of-two
    assert_eq!(
        omitted(
            &concrete_signature_from(&[&int, &text, &uuid], &bool_, Some(1)),
            &[Some(&int), Some(&text)]
        ),
        [2]
    );
}

/// tests/test_semantic_generic_type_compatibility.py::test_arity_mismatch_evidence_is_exact
#[test]
fn test_arity_mismatch_evidence_is_exact() {
    let [int, text, uuid, bool_] = ["Int", "Text", "UUID", "Bool"].map(builtin);
    let one = concrete_signature(&[&int], &bool_);
    let three = concrete_signature_from(&[&int, &text, &uuid], &bool_, Some(2));
    let cases: [(
        &GenericSignature,
        Vec<Option<&Arc<LogicalTypeIdentity>>>,
        (i64, i64, i64),
    ); 4] = [
        (&one, vec![], (1, 1, 0)),
        (&one, vec![Some(&int), Some(&int)], (1, 1, 2)),
        (&three, vec![Some(&int)], (2, 3, 1)),
        (
            &three,
            vec![Some(&int), Some(&text), Some(&uuid), Some(&bool_)],
            (2, 3, 4),
        ),
    ];
    for (signature, arguments, expected) in cases {
        match mismatch(bind_signature(signature, &args(&arguments))) {
            SignatureMismatch::ArityMismatch(mismatch) => assert_eq!(
                (mismatch.minimum, mismatch.maximum, mismatch.actual),
                expected
            ),
            other => panic!("{other:?}"),
        }
    }
}

/// tests/test_semantic_generic_type_compatibility.py::test_multiple_constraint_evidence_uses_declaration_order
#[test]
fn test_multiple_constraint_evidence_uses_declaration_order() {
    let [int, date, bool_, decimal] = ["Int", "Date", "Bool", "Decimal"].map(builtin);
    let cases: [(&Arc<LogicalTypeIdentity>, &[C]); 4] = [
        (&int, &[C::Scalar, C::Comparable, C::Orderable, C::Numeric]),
        (&date, &[C::Orderable, C::Scalar, C::Comparable]),
        (&bool_, &[C::Comparable, C::Scalar]),
        (&decimal, &[C::Numeric, C::Orderable]),
    ];
    for (logical_type, constraints) in cases {
        let result = matched(bind_signature(
            &variable_signature(constraints, false),
            &args(&[Some(logical_type)]),
        ));
        assert_eq!(
            (result.constraint_evidence.iter())
                .map(|evidence| evidence.constraint)
                .collect::<Vec<_>>(),
            constraints
        );
        assert!(
            result
                .constraint_evidence
                .iter()
                .all(|evidence| evidence.supported)
        );
        assert!(
            (result.constraint_evidence.iter()).all(|evidence| evidence.parameter_position == 0)
        );
    }
}

/// tests/test_semantic_generic_type_compatibility.py::test_variable_and_concrete_result_resolution_is_exact
#[test]
fn test_variable_and_concrete_result_resolution_is_exact() {
    let [int, decimal, bool_] = ["Int", "Decimal", "Bool"].map(builtin);
    assert_eq!(
        matched(bind_signature(
            &variable_signature_with(&[], false, false, Some(&bool_)),
            &args(&[Some(&int)])
        ))
        .result_type,
        bool_
    );
    assert_eq!(
        matched(bind_signature(
            &variable_signature(&[], false),
            &args(&[Some(&decimal)])
        ))
        .result_type,
        decimal
    );
}

fn overloads(signatures: &[&Arc<GenericSignature>]) -> OverloadSet {
    OverloadSet {
        signatures: signatures
            .iter()
            .map(|signature| Arc::clone(signature))
            .collect(),
    }
}

fn is_match(result: &Bound) -> bool {
    matches!(result, Bound::SignatureMatch(_))
}

/// tests/test_semantic_generic_type_compatibility.py::test_overload_selection_match_and_unsupported_outcomes_are_exact
#[test]
fn test_overload_selection_match_and_unsupported_outcomes_are_exact() {
    let (int, text) = (builtin("Int"), builtin("Text"));
    let int_signature = concrete_signature(&[&int], &int);
    let text_signature = concrete_signature(&[&text], &text);
    let arguments = args(&[Some(&int)]);
    // empty
    let selection = select_overload(&overloads(&[]), &arguments);
    assert_eq!(
        (selection.outcome, selection.evaluations.len()),
        (OverloadOutcome::Unsupported, 0)
    );
    // match
    let selection = select_overload(&overloads(&[&int_signature]), &arguments);
    assert_eq!(selection.outcome, OverloadOutcome::Match);
    assert!(is_match(&selection.evaluations[0].result));
    // unsupported
    let selection = select_overload(&overloads(&[&text_signature]), &arguments);
    assert_eq!(selection.outcome, OverloadOutcome::Unsupported);
    assert!(!is_match(&selection.evaluations[0].result));
    // mixed
    let selection = select_overload(&overloads(&[&text_signature, &int_signature]), &arguments);
    assert_eq!(selection.outcome, OverloadOutcome::Match);
    assert_eq!(
        (selection.evaluations.iter())
            .map(|item| is_match(&item.result))
            .collect::<Vec<_>>(),
        [false, true]
    );
}

fn assert_ambiguous_in_order(
    signatures: &[&Arc<GenericSignature>],
    int: &Arc<LogicalTypeIdentity>,
) -> usize {
    let selection = select_overload(&overloads(signatures), &args(&[Some(int)]));
    assert_eq!(selection.outcome, OverloadOutcome::Ambiguous);
    assert_eq!(
        (selection.evaluations.iter())
            .map(|item| item.index)
            .collect::<Vec<_>>(),
        (0..signatures.len() as i64).collect::<Vec<_>>()
    );
    (selection.evaluations.iter())
        .filter(|item| is_match(&item.result))
        .count()
}

/// tests/test_semantic_generic_type_compatibility.py::test_overload_ambiguity_preserves_every_matching_candidate_in_order
#[test]
fn test_overload_ambiguity_preserves_every_matching_candidate_in_order() {
    let (int, text) = (builtin("Int"), builtin("Text"));
    let int_signature = concrete_signature(&[&int], &int);
    let generic_signature = variable_signature(&[], false);
    let mismatch_signature = concrete_signature(&[&text], &text);
    for signatures in [
        vec![&int_signature, &int_signature],
        vec![&generic_signature, &int_signature],
        vec![&int_signature, &mismatch_signature, &generic_signature],
        vec![&int_signature, &generic_signature, &int_signature],
        vec![&mismatch_signature, &generic_signature, &int_signature],
    ] {
        assert!(assert_ambiguous_in_order(&signatures, &int) >= 2);
    }
}

/// tests/test_semantic_generic_type_compatibility.py::test_overload_selection_has_no_first_match_or_tiebreaker
#[test]
fn test_overload_selection_has_no_first_match_or_tiebreaker() {
    let [int, text, bool_] = ["Int", "Text", "Bool"].map(builtin);
    let generic = variable_signature(&[], false);
    let concrete_int = concrete_signature(&[&int], &int);
    let concrete_bool = concrete_signature(&[&int], &bool_);
    let concrete_text = concrete_signature(&[&text], &text);
    for signatures in [
        vec![&generic, &concrete_int],
        vec![&concrete_int, &concrete_bool],
        vec![&concrete_int, &generic],
        vec![&concrete_int, &concrete_text, &generic],
    ] {
        assert_ambiguous_in_order(&signatures, &int);
    }
}
