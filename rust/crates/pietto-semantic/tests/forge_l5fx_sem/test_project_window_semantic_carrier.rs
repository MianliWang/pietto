//! `tests/test_project_window_semantic_carrier.py` (base `c32efdd`), its
//! `semantic.window_semantics` carrier rows, built by hand as the Python test
//! builds them. The `_project.window_semantics` rows live in
//! `pietto-project-core/tests/forge_l5fx_sem.rs`.

use std::sync::Arc;

use pietto_ast::ast_nodes::{
    Ast, CallExpr, Expr, Id, NameOrDotted, Span, WindowExpr, WindowSpec, WindowUseKind,
};
use pietto_ast::window_identity::WindowFunctionIdentity;
use pietto_semantic::semantic::model::{
    EffectiveNullability as Nullability, ResolvedType, TypeKind, ValueType, ValueTypeKind,
};
use pietto_semantic::semantic::window_semantics::{
    self as w, WindowExpressionStage as Stage, WindowResultAvailabilityKind as AvailabilityKind,
};
use pyvalue::PyStr;

use crate::assert_py_err;
use crate::forge;

/// `_span(path=path, line=line, end_line=end_line)` (columns 9..43).
fn span(path: Option<&str>, line: u32, end_line: u32) -> Span {
    forge::span(path, line, 9, end_line, 43)
}

fn default_span() -> Span {
    span(Some("query.pietto"), 3, 3)
}

/// `_identity(name)`.
fn identity(name: &str) -> Arc<WindowFunctionIdentity> {
    forge::identity(&[], name)
}

/// `_window_expression(span=span, identity=identity, argument_count=...)`.
fn window_expression(
    ast: &mut Ast,
    span: &Span,
    identity: &WindowFunctionIdentity,
    argument_count: usize,
) -> Id<WindowExpr> {
    let callee = forge::name(ast, span.clone(), &identity.name);
    let arguments = (0..argument_count)
        .map(|index| Expr::NameExpr(forge::name(ast, span.clone(), &format!("arg_{index}"))))
        .collect();
    let call = ast.push(CallExpr {
        span: span.clone(),
        callee: NameOrDotted::NameExpr(callee),
        arguments,
        aggregate_order_by: vec![],
    });
    let partition = Expr::NameExpr(forge::name(ast, span.clone(), "account_id"));
    let frame = forge::omitted_frame(ast);
    let spec = ast.push(WindowSpec {
        span: span.clone(),
        partition_by: vec![partition],
        order_by: vec![],
        frame,
    });
    forge::push(
        ast,
        WindowExpr {
            span: span.clone(),
            call,
            spec,
            identity: identity.clone(),
            use_kind: WindowUseKind::Inline,
            base: None,
            nth_direction: None,
            null_treatment: None,
        },
    )
    .expect("a window")
}

/// `WindowOccurrenceIdentity(...)` as given (its `__post_init__` not yet run).
fn occurrence_values(ordinal: i64) -> w::WindowOccurrenceIdentity {
    w::WindowOccurrenceIdentity {
        source_id: PyStr::from("query.pietto"),
        relation_name: "ranked".to_owned(),
        selected_output_ordinal: ordinal,
        span: default_span(),
    }
}

/// `_occurrence(ordinal=ordinal)`.
fn occurrence(ordinal: i64) -> Arc<w::WindowOccurrenceIdentity> {
    let occurrence = occurrence_values(ordinal);
    occurrence.__post_init__().expect("an occurrence");
    Arc::new(occurrence)
}

/// `_value_type(nullability=..., kind=...)`.
fn value_type(nullability: Nullability, kind: ValueTypeKind) -> Arc<ValueType> {
    Arc::new(ValueType {
        resolved_type: Arc::new(ResolvedType {
            name: "Int".to_owned(),
            kind: TypeKind::Builtin,
            definition: None,
        }),
        nullability,
        kind,
    })
}

/// `_availability()`.
fn availability() -> Arc<w::WindowResultAvailability> {
    let availability = w::WindowResultAvailability {
        kind: AvailabilityKind::Concrete,
        value_type: Some(value_type(Nullability::NonNull, ValueTypeKind::Known)),
        reason: None,
    };
    availability.__post_init__().expect("an availability");
    Arc::new(availability)
}

/// tests/test_project_window_semantic_carrier.py::test_semantic_private_module_enum_carrier_and_privacy_shapes_are_exact
///
/// The field tuples, keyword-only signatures and the frozen `setattr` are type-enforced:
/// `WindowOccurrenceIdentity`, `WindowResultAvailability`, `WindowExpressionSemanticFact`
/// and `WindowExpressionUnsupported` are Rust structs held in `Arc` (no `&mut` through it).
#[test]
fn test_semantic_private_module_enum_carrier_and_privacy_shapes_are_exact() {
    assert_eq!(Stage::ALL, [Stage::Window]);
    assert_eq!(Stage::Window.value(), "WINDOW");
    occurrence(0);
}

/// tests/test_project_window_semantic_carrier.py::test_window_occurrence_identity_equality_hash_repr_and_repeatability_are_exact
#[test]
fn test_window_occurrence_identity_equality_hash_repr_and_repeatability_are_exact() {
    for different in [false, true] {
        let first = occurrence(1);
        let second = occurrence(if different { 2 } else { 1 });
        assert_eq!(first == second, !different);
        assert_eq!(
            forge::hash_of(&first) == forge::hash_of(&second),
            !different
        );
        assert_eq!(format!("{:?}", occurrence(1)), format!("{first:?}"));
    }
}

/// tests/test_project_window_semantic_carrier.py::test_window_occurrence_identity_malformed_matrix_fails_closed
///
/// The TypeError scenarios are type-enforced by `WindowOccurrenceIdentity { source_id: PyStr,
/// relation_name: String, selected_output_ordinal: i64, span: Span }`: `source_none`,
/// `source_int`, `relation_none`, `relation_int`, `ordinal_bool`, `ordinal_float`,
/// `ordinal_string`, `ordinal_none`, `span_none`, `span_object`.
#[test]
fn test_window_occurrence_identity_malformed_matrix_fails_closed() {
    let base = occurrence_values(0);
    let scenarios: [(&str, w::WindowOccurrenceIdentity); 6] = [
        (
            "source_empty",
            crate::replace!(@set base, source_id = PyStr::from("")),
        ),
        (
            "source_blank",
            crate::replace!(@set base, source_id = PyStr::from("  ")),
        ),
        (
            "relation_empty",
            crate::replace!(@set base, relation_name = String::new()),
        ),
        (
            "relation_blank",
            crate::replace!(@set base, relation_name = "\t".to_owned()),
        ),
        (
            "ordinal_negative",
            crate::replace!(@set base, selected_output_ordinal = -1),
        ),
        (
            "span_path_mismatch",
            crate::replace!(@set base, span = span(Some("other.pietto"), 3, 3)),
        ),
    ];
    for (scenario, forged) in scenarios {
        let error = assert_py_err!(forged.__post_init__(), ValueError);
        assert!(!error.message.is_empty(), "{scenario}");
    }
}

/// tests/test_project_window_semantic_carrier.py::test_window_result_availability_malformed_matrix_fails_closed
///
/// `kind_string`, `value_wrong_type` and `reason_wrong_type` are type-enforced by
/// `WindowResultAvailability { kind: WindowResultAvailabilityKind, value_type:
/// Option<Arc<ValueType>>, reason: Option<String> }`.
#[test]
fn test_window_result_availability_malformed_matrix_fails_closed() {
    let concrete =
        |value_type: Option<Arc<ValueType>>, reason: Option<&str>| w::WindowResultAvailability {
            kind: AvailabilityKind::Concrete,
            value_type,
            reason: reason.map(str::to_owned),
        };
    let known = || Some(value_type(Nullability::NonNull, ValueTypeKind::Known));
    let mut scenarios = vec![
        ("concrete_missing_value", concrete(None, None)),
        (
            "concrete_unknown_kind",
            concrete(
                Some(value_type(Nullability::NonNull, ValueTypeKind::Unknown)),
                None,
            ),
        ),
        (
            "concrete_unknown_nullability",
            concrete(
                Some(value_type(Nullability::Unknown, ValueTypeKind::Known)),
                None,
            ),
        ),
        ("concrete_reason", concrete(known(), Some("not allowed"))),
    ];
    for (scenario, kind) in [
        ("unknown_with_value", AvailabilityKind::Unknown),
        ("deferred_with_value", AvailabilityKind::Deferred),
        ("blocked_with_value", AvailabilityKind::Blocked),
    ] {
        let forged = w::WindowResultAvailability {
            kind,
            value_type: known(),
            reason: Some("private".to_owned()),
        };
        scenarios.push((scenario, forged));
    }
    scenarios.push((
        "unknown_missing_reason",
        w::WindowResultAvailability {
            kind: AvailabilityKind::Unknown,
            value_type: None,
            reason: None,
        },
    ));
    scenarios.push((
        "deferred_blank_reason",
        w::WindowResultAvailability {
            kind: AvailabilityKind::Deferred,
            value_type: None,
            reason: Some(" ".to_owned()),
        },
    ));
    for (scenario, forged) in scenarios {
        let error = assert_py_err!(forged.__post_init__(), ValueError);
        assert!(!error.message.is_empty(), "{scenario}");
    }
}

/// tests/test_project_window_semantic_carrier.py::test_window_semantic_fact_mismatch_matrix_fails_closed
///
/// `occurrence_type`, `expression_type` (a `CallExpr` where `Id<WindowExpr>` stands),
/// `identity_type`, `result_type` and `stage_type` are type-enforced by
/// `WindowExpressionSemanticFact { occurrence: Arc<WindowOccurrenceIdentity>, expression:
/// Id<WindowExpr>, identity: Arc<WindowFunctionIdentity>, result: Arc<WindowResultAvailability>,
/// stage: WindowExpressionStage }`.
#[test]
fn test_window_semantic_fact_mismatch_matrix_fails_closed() {
    let mut ast = Ast::new();
    let occurrence = occurrence(0);
    let expression = window_expression(&mut ast, &occurrence.span, &identity("row_number"), 0);
    let fact = w::WindowExpressionSemanticFact {
        occurrence: occurrence.clone(),
        expression,
        identity: Arc::new(ast.get(expression).identity.clone()),
        result: availability(),
        stage: Stage::Window,
    };
    fact.__post_init__(&ast).expect("a fact");
    let identity_mismatch = crate::replace!(@set fact, identity = identity("rank"));
    assert_py_err!(identity_mismatch.__post_init__(&ast), ValueError);
    let elsewhere = window_expression(
        &mut ast,
        &span(Some("query.pietto"), 7, 3),
        &identity("row_number"),
        0,
    );
    let span_mismatch = crate::replace!(@set fact, expression = elsewhere);
    assert_py_err!(span_mismatch.__post_init__(&ast), ValueError);
    let unsupported = w::WindowExpressionUnsupported {
        occurrence,
        expression,
        identity: fact.identity.clone(),
        reason: " ".to_owned(),
    };
    assert_py_err!(unsupported.__post_init__(&ast), ValueError);
}
