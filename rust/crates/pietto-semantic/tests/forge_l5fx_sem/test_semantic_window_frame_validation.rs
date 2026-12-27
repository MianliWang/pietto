//! `tests/test_semantic_window_frame_validation.py` (base `c32efdd`): frame
//! validation and function frame policies over hand-built specifications.

use std::sync::Arc;

use pietto_ast::ast_nodes::{
    Ast, AuthoredWindowFrameExclusion as AuthoredExclusion, AuthoredWindowFrameKind as Kind,
    CallExpr, Expr, Id, NameOrDotted, OrderItem, Span, WindowExpr, WindowFrameBound,
    WindowFrameBoundKind as B, WindowFrameUnit as Unit, WindowSpec, WindowUseKind,
};
use pietto_ast::window_identity::WindowFunctionIdentity;
use pietto_semantic::py::ValidatedFrameOrValidatedFrameNotApplicable as Frame;
use pietto_semantic::semantic::window_analysis::{
    _RANKING_POLICIES, builtin_window_function_frame_policy,
};
use pietto_semantic::semantic::window_semantics::{
    self as w, WindowComponentOrigin as Origin, WindowFrameApplicability as Applicability,
    WindowFrameEmptinessClassification as Class, WindowFrameExclusion as Exclusion,
    WindowFrameStructuralFailureKind as Structural, WindowFunctionFramePolicyKind as PolicyKind,
    WindowValidationIssueKind as Issue,
};

use crate::forge::{self, failure, validated, validated_frame};
use crate::{assert_py_err, replace};

const BOUND_CATEGORY_ORDER: [B; 5] = [
    B::UnboundedPreceding,
    B::OffsetPreceding,
    B::CurrentRow,
    B::OffsetFollowing,
    B::UnboundedFollowing,
];

fn base() -> Span {
    forge::span(Some("slice3.pietto"), 1, 1, 1, 2)
}

/// `_span(column)`.
fn span(column: u32) -> Span {
    forge::columns(&base(), column, column + 1)
}

fn frame_identity() -> Arc<WindowFunctionIdentity> {
    forge::identity(&["extension"], "moving_value")
}

fn frame_policy() -> Arc<w::WindowFunctionFramePolicy> {
    forge::policy(&frame_identity(), PolicyKind::FrameSensitive)
}

/// `_name(name, column=column)`.
fn name(ast: &mut Ast, name: &str, column: u32) -> Expr {
    let end = column + u32::try_from(name.len()).expect("short");
    Expr::NameExpr(forge::name(ast, forge::columns(&base(), column, end), name))
}

/// `_bound(kind, column=column)`: an offset bound's offset is `_literal(column)`.
fn bound(ast: &mut Ast, kind: B, column: u32) -> Id<WindowFrameBound> {
    let offset = matches!(kind, B::OffsetPreceding | B::OffsetFollowing)
        .then(|| Expr::LiteralExpr(forge::literal(ast, span(column), i64::from(column))));
    forge::bound(ast, kind, offset).expect("a bound")
}

/// `_resolved(...)`'s keyword arguments.
struct Resolved {
    start: B,
    end: B,
    unit: Unit,
    exclusion: Exclusion,
    partition_by: Vec<Expr>,
    order_by: Vec<Id<OrderItem>>,
    start_bound: Option<Id<WindowFrameBound>>,
    end_bound: Option<Id<WindowFrameBound>>,
}

impl Default for Resolved {
    fn default() -> Self {
        Self {
            start: B::CurrentRow,
            end: B::CurrentRow,
            unit: Unit::Rows,
            exclusion: Exclusion::NoOthers,
            partition_by: vec![],
            order_by: vec![],
            start_bound: None,
            end_bound: None,
        }
    }
}

/// `_resolved(...)`: a BETWEEN frame resolved as APPLICABLE.
fn resolved(ast: &mut Ast, options: Resolved) -> Arc<w::ResolvedWindowSpecification> {
    let start = match options.start_bound {
        Some(start) => start,
        None => bound(ast, options.start, 2),
    };
    let end = match options.end_bound {
        Some(end) => end,
        None => bound(ast, options.end, 3),
    };
    let exclusion =
        AuthoredExclusion::from_value(options.exclusion.value()).expect("an authored exclusion");
    let frame = forge::frame(
        ast,
        Kind::Between,
        Some(options.unit),
        Some(start),
        Some(end),
        exclusion,
    )
    .expect("a frame");
    let authored = forge::authored(base(), options.partition_by, options.order_by, frame);
    forge::resolve(ast, &authored, Applicability::Applicable)
}

/// `_omitted_resolved(applicability)`.
fn omitted_resolved(
    ast: &mut Ast,
    applicability: Applicability,
) -> Arc<w::ResolvedWindowSpecification> {
    let frame = forge::omitted_frame(ast);
    let authored = forge::authored(base(), vec![], vec![], frame);
    forge::resolve(ast, &authored, applicability)
}

/// `_validate(resolved)` under `FRAME_IDENTITY` and `FRAME_POLICY`.
fn validate(
    ast: &Ast,
    resolved: &Arc<w::ResolvedWindowSpecification>,
    arguments: &[Expr],
) -> forge::Validation {
    forge::validate(
        ast,
        resolved,
        &frame_identity(),
        Some(&frame_policy()),
        arguments,
    )
}

/// `_nested_window(column)`.
fn nested_window(ast: &mut Ast, column: u32) -> Id<WindowExpr> {
    let callee = forge::name(
        ast,
        forge::columns(&base(), column, column + 10),
        "row_number",
    );
    let call = ast.push(CallExpr {
        span: span(column),
        callee: NameOrDotted::NameExpr(callee),
        arguments: vec![],
        aggregate_order_by: vec![],
        by: None,
    });
    let partition = name(ast, "account_id", column + 1);
    let frame = forge::omitted_frame(ast);
    let spec = ast.push(WindowSpec {
        span: span(column),
        partition_by: vec![partition],
        order_by: vec![],
        frame,
    });
    forge::push(
        ast,
        WindowExpr {
            span: span(column),
            call,
            spec,
            identity: (*forge::identity(&[], "row_number")).clone(),
            use_kind: WindowUseKind::Inline,
            base: None,
            nth_direction: None,
            null_treatment: None,
        },
    )
    .expect("a window")
}

fn issue_kinds(failure: &w::WindowSpecificationValidationFailure) -> Vec<Issue> {
    failure.issues.iter().map(|issue| issue.kind).collect()
}

fn expected_structural_failures(start: B, end: B) -> Vec<Structural> {
    let rank = |kind| BOUND_CATEGORY_ORDER.iter().position(|item| *item == kind);
    let mut failures = vec![];
    if start == B::UnboundedFollowing {
        failures.push(Structural::StartUnboundedFollowing);
    }
    if end == B::UnboundedPreceding {
        failures.push(Structural::EndUnboundedPreceding);
    }
    if rank(start) > rank(end) {
        failures.push(Structural::ReversedBoundCategories);
    }
    failures
}

/// tests/test_semantic_window_frame_validation.py::test_all_bound_category_pairs_have_exact_structural_outcomes
#[test]
fn test_all_bound_category_pairs_have_exact_structural_outcomes() {
    for start in BOUND_CATEGORY_ORDER {
        for end in BOUND_CATEGORY_ORDER {
            let mut ast = Ast::new();
            let spec = resolved(
                &mut ast,
                Resolved {
                    start,
                    end,
                    ..Resolved::default()
                },
            );
            let result = validate(&ast, &spec, &[]);
            let expected = expected_structural_failures(start, end);
            if expected.is_empty() {
                validated_frame(&validated(result));
                continue;
            }
            let result = failure(result);
            assert_eq!(issue_kinds(&result), [Issue::StructurallyInvalidFrame]);
            let structural = result.issues[0]
                .structural_failure
                .as_ref()
                .expect("structural evidence");
            assert_eq!(structural.failures, expected);
            assert_eq!(structural.classification, Class::StructurallyInvalid);
        }
    }
}

/// tests/test_semantic_window_frame_validation.py::test_structurally_invalid_frames_cannot_construct_validated_frames
#[test]
fn test_structurally_invalid_frames_cannot_construct_validated_frames() {
    let mut ast = Ast::new();
    let invalid = resolved(
        &mut ast,
        Resolved {
            start: B::UnboundedFollowing,
            end: B::UnboundedPreceding,
            ..Resolved::default()
        },
    );
    let forged = w::ValidatedFrame {
        resolved: invalid.frame.clone(),
        classification: Class::PossiblyEmpty,
    };
    assert_py_err!(
        forged.__post_init__(&ast),
        ValueError,
        "structurally invalid"
    );
    let spec = resolved(&mut ast, Resolved::default());
    let valid = validated(validate(&ast, &spec, &[]));
    assert_py_err!(
        replace!(*validated_frame(&valid), classification = Class::StructurallyInvalid; &ast),
        ValueError,
        "forbid structural invalidity"
    );
}

/// tests/test_semantic_window_frame_validation.py::test_valid_emptiness_classification_is_strongest_conservative_evidence
#[test]
fn test_valid_emptiness_classification_is_strongest_conservative_evidence() {
    for (unit, start, end, exclusion, expected) in [
        (
            Unit::Rows,
            B::CurrentRow,
            B::CurrentRow,
            Exclusion::NoOthers,
            Class::GuaranteedNonempty,
        ),
        (
            Unit::Range,
            B::UnboundedPreceding,
            B::UnboundedFollowing,
            Exclusion::Ties,
            Class::GuaranteedNonempty,
        ),
        (
            Unit::Rows,
            B::CurrentRow,
            B::CurrentRow,
            Exclusion::CurrentRow,
            Class::AlwaysEmpty,
        ),
        (
            Unit::Range,
            B::CurrentRow,
            B::CurrentRow,
            Exclusion::CurrentRow,
            Class::PossiblyEmpty,
        ),
        (
            Unit::Groups,
            B::CurrentRow,
            B::CurrentRow,
            Exclusion::Group,
            Class::AlwaysEmpty,
        ),
        (
            Unit::Rows,
            B::UnboundedPreceding,
            B::CurrentRow,
            Exclusion::Group,
            Class::PossiblyEmpty,
        ),
        (
            Unit::Rows,
            B::OffsetPreceding,
            B::OffsetPreceding,
            Exclusion::NoOthers,
            Class::PossiblyEmpty,
        ),
        (
            Unit::Groups,
            B::OffsetFollowing,
            B::OffsetFollowing,
            Exclusion::NoOthers,
            Class::PossiblyEmpty,
        ),
    ] {
        let mut ast = Ast::new();
        let spec = resolved(
            &mut ast,
            Resolved {
                start,
                end,
                unit,
                exclusion,
                ..Resolved::default()
            },
        );
        let first = validated(validate(&ast, &spec, &[]));
        let second = validated(validate(&ast, &spec, &[]));
        assert_eq!(validated_frame(&first).classification, expected);
        assert_eq!(first, second);
        assert_eq!(forge::hash_of(&first), forge::hash_of(&second));
    }
}

/// tests/test_semantic_window_frame_validation.py::test_authorship_default_and_component_origin_survive_validation
#[test]
fn test_authorship_default_and_component_origin_survive_validation() {
    let mut ast = Ast::new();
    let omitted = omitted_resolved(&mut ast, Applicability::Applicable);
    let explicit = resolved(
        &mut ast,
        Resolved {
            start: B::UnboundedPreceding,
            end: B::CurrentRow,
            unit: Unit::Range,
            ..Resolved::default()
        },
    );
    let omitted_validated = validated(validate(&ast, &omitted, &[]));
    let explicit_validated = validated(validate(&ast, &explicit, &[]));
    assert!(Arc::ptr_eq(&omitted_validated.resolved, &omitted));
    assert!(Arc::ptr_eq(
        &validated_frame(&omitted_validated).resolved,
        &omitted.frame
    ));
    assert!(Arc::ptr_eq(
        &omitted_validated.resolved.authored,
        &omitted.authored
    ));
    assert_eq!(
        omitted_validated.resolved.frame.authored,
        omitted.authored.frame
    );
    assert_eq!(
        omitted_validated.resolved.frame.origin,
        Origin::EffectiveDefault
    );
    assert_eq!(
        explicit_validated.resolved.frame.origin,
        Origin::LocallyAuthored
    );
    assert_ne!(
        omitted_validated.resolved.frame.authored,
        explicit_validated.resolved.frame.authored
    );
    assert_eq!(
        validated_frame(&omitted_validated).classification,
        validated_frame(&explicit_validated).classification
    );
}

/// `window_analysis._RANKING_POLICIES[0][0]` and its builtin policy.
fn row_number_policy() -> (
    Arc<WindowFunctionIdentity>,
    Arc<w::WindowFunctionFramePolicy>,
) {
    let identity = Arc::new(_RANKING_POLICIES[0].0.clone());
    let policy = builtin_window_function_frame_policy(&identity).expect("a builtin policy");
    (identity, policy)
}

/// tests/test_semantic_window_frame_validation.py::test_omitted_and_explicit_frames_remain_distinct_for_insensitive_policy
#[test]
fn test_omitted_and_explicit_frames_remain_distinct_for_insensitive_policy() {
    let mut ast = Ast::new();
    let (identity, policy) = row_number_policy();
    let omitted = omitted_resolved(&mut ast, policy.required_frame_applicability());
    let omitted_result = validated(forge::validate(
        &ast,
        &omitted,
        &identity,
        Some(&policy),
        &[],
    ));
    assert!(matches!(
        omitted_result.frame,
        Frame::ValidatedFrameNotApplicable(_)
    ));

    let explicit_authored = resolved(&mut ast, Resolved::default()).authored.clone();
    let explicit = forge::resolve(
        &mut ast,
        &explicit_authored,
        policy.required_frame_applicability(),
    );
    let explicit_result = failure(forge::validate(
        &ast,
        &explicit,
        &identity,
        Some(&policy),
        &[],
    ));
    assert_eq!(
        issue_kinds(&explicit_result),
        [Issue::ExplicitFrameForbidden]
    );
    assert_eq!(
        explicit_result.resolved.frame.authored,
        explicit_authored.frame
    );
}

/// tests/test_semantic_window_frame_validation.py::test_inherited_explicit_frame_is_not_silently_ignored
#[test]
fn test_inherited_explicit_frame_is_not_silently_ignored() {
    let mut ast = Ast::new();
    let (identity, policy) = row_number_policy();
    let applicable = resolved(&mut ast, Resolved::default());
    let frame = replace!(*applicable.frame, origin = Origin::Inherited; &ast).expect("frame");
    let inherited = replace!(*applicable, frame = frame).expect("inherited");
    let result = failure(forge::validate(
        &ast,
        &inherited,
        &identity,
        Some(&policy),
        &[],
    ));
    assert_eq!(
        issue_kinds(&result),
        [
            Issue::FrameApplicabilityMismatch,
            Issue::ExplicitFrameForbidden
        ]
    );
}

/// tests/test_semantic_window_frame_validation.py::test_missing_mismatched_and_wrong_applicability_policy_fail_closed
#[test]
fn test_missing_mismatched_and_wrong_applicability_policy_fail_closed() {
    let mut ast = Ast::new();
    let spec = resolved(&mut ast, Resolved::default());
    let missing = failure(forge::validate(&ast, &spec, &frame_identity(), None, &[]));
    assert_eq!(issue_kinds(&missing), [Issue::MissingFunctionFramePolicy]);

    let other = forge::policy(
        &forge::identity(&["extension"], "other"),
        PolicyKind::FrameSensitive,
    );
    let mismatched = failure(forge::validate(
        &ast,
        &spec,
        &frame_identity(),
        Some(&other),
        &[],
    ));
    assert_eq!(
        issue_kinds(&mismatched),
        [Issue::FunctionFramePolicyIdentityMismatch]
    );

    let not_applicable = omitted_resolved(&mut ast, Applicability::NotApplicable);
    let wrong = failure(validate(&ast, &not_applicable, &[]));
    assert_eq!(issue_kinds(&wrong), [Issue::FrameApplicabilityMismatch]);
}

/// tests/test_semantic_window_frame_validation.py::test_extension_policy_uses_exact_identity_not_a_builtin_name_switch
#[test]
fn test_extension_policy_uses_exact_identity_not_a_builtin_name_switch() {
    let mut ast = Ast::new();
    let extension_identity = forge::identity(&["vendor"], "row_number");
    assert!(builtin_window_function_frame_policy(&extension_identity).is_none());
    let extension_policy = forge::policy(&extension_identity, PolicyKind::FrameSensitive);
    let spec = resolved(&mut ast, Resolved::default());
    let result = validated(forge::validate(
        &ast,
        &spec,
        &extension_identity,
        Some(&extension_policy),
        &[],
    ));
    assert!(Arc::ptr_eq(&result.function_identity, &extension_identity));
    assert!(Arc::ptr_eq(&result.function_policy, &extension_policy));
}

/// tests/test_semantic_window_frame_validation.py::test_nested_windows_fail_in_every_current_validation_input_role
#[test]
fn test_nested_windows_fail_in_every_current_validation_input_role() {
    for role in [
        "argument",
        "partition",
        "ordering",
        "frame_start",
        "frame_end",
    ] {
        let mut ast = Ast::new();
        let nested = nested_window(&mut ast, 10);
        let mut arguments = vec![];
        let mut options = Resolved {
            start_bound: Some(bound(&mut ast, B::CurrentRow, 1)),
            end_bound: Some(bound(&mut ast, B::CurrentRow, 1)),
            ..Resolved::default()
        };
        match role {
            "argument" => {
                let callee = forge::name(&mut ast, forge::columns(&base(), 1, 9), "identity");
                arguments.push(Expr::CallExpr(ast.push(CallExpr {
                    span: base(),
                    callee: NameOrDotted::NameExpr(callee),
                    arguments: vec![Expr::WindowExpr(nested)],
                    aggregate_order_by: vec![],
                    by: None,
                })));
            }
            "partition" => options.partition_by = vec![Expr::WindowExpr(nested)],
            "ordering" => {
                options.order_by = vec![forge::order(&mut ast, Expr::WindowExpr(nested))];
            }
            "frame_start" => {
                options.start_bound = Some(
                    forge::bound(&mut ast, B::OffsetPreceding, Some(Expr::WindowExpr(nested)))
                        .expect("bound"),
                );
            }
            _ => {
                options.end_bound = Some(
                    forge::bound(&mut ast, B::OffsetFollowing, Some(Expr::WindowExpr(nested)))
                        .expect("bound"),
                );
            }
        }
        let spec = resolved(&mut ast, options);
        let result = failure(validate(&ast, &spec, &arguments));
        assert_eq!(
            issue_kinds(&result),
            [Issue::NestedWindowExpression],
            "{role}"
        );
        assert_eq!(result.issues[0].nested_expressions, [nested], "{role}");
    }
}

/// tests/test_semantic_window_frame_validation.py::test_nested_window_evidence_preserves_source_order_and_multiplicity
#[test]
fn test_nested_window_evidence_preserves_source_order_and_multiplicity() {
    let mut ast = Ast::new();
    let first = nested_window(&mut ast, 10);
    let second = nested_window(&mut ast, 20);
    let spec = resolved(
        &mut ast,
        Resolved {
            partition_by: vec![Expr::WindowExpr(second), Expr::WindowExpr(first)],
            ..Resolved::default()
        },
    );
    let arguments = [Expr::WindowExpr(first), Expr::WindowExpr(first)];
    let result = failure(validate(&ast, &spec, &arguments));
    assert_eq!(
        result.issues[0].nested_expressions,
        [first, first, second, first]
    );
}

/// tests/test_semantic_window_frame_validation.py::test_legal_aggregate_before_window_input_is_not_blanket_rejected
#[test]
fn test_legal_aggregate_before_window_input_is_not_blanket_rejected() {
    let mut ast = Ast::new();
    let callee = forge::name(&mut ast, forge::columns(&base(), 1, 4), "sum");
    let amount = name(&mut ast, "amount", 5);
    let aggregate = Expr::CallExpr(ast.push(CallExpr {
        span: base(),
        callee: NameOrDotted::NameExpr(callee),
        arguments: vec![amount],
        aggregate_order_by: vec![],
        by: None,
    }));
    assert!(pietto_semantic::semantic::aggregates::contains_semantic_aggregate(&ast, aggregate));
    let spec = resolved(&mut ast, Resolved::default());
    validated(validate(&ast, &spec, &[aggregate]));
}

/// tests/test_semantic_window_frame_validation.py::test_validation_preserves_existing_identity_shapes_and_occurrence_distinction
///
/// The field-name tuples are type-enforced: `WindowFunctionIdentity { namespace, name, role }`
/// and `WindowOccurrenceIdentity { source_id, relation_name, selected_output_ordinal, span }`.
#[test]
fn test_validation_preserves_existing_identity_shapes_and_occurrence_distinction() {
    let mut ast = Ast::new();
    let first_spec = resolved(&mut ast, Resolved::default());
    let second_spec = resolved(&mut ast, Resolved::default());
    let first = validated(validate(&ast, &first_spec, &[]));
    let second = validated(validate(&ast, &second_spec, &[]));
    assert!(!Arc::ptr_eq(&first.resolved, &second.resolved));
    assert!(!Arc::ptr_eq(
        &first.resolved.authored,
        &second.resolved.authored
    ));
    assert_eq!(
        validated_frame(&first).classification,
        validated_frame(&second).classification
    );
}

/// tests/test_semantic_window_frame_validation.py::test_validation_rejects_untyped_inputs_without_partial_results
///
/// Every forged argument is type-enforced by `validate_resolved_window_specification(ast:
/// &Ast, resolved: &Arc<ResolvedWindowSpecification>, function_identity:
/// &Arc<WindowFunctionIdentity>, function_policy: Option<&Arc<WindowFunctionFramePolicy>>,
/// argument_expressions: &[Expr])`; the well-typed call validates.
#[test]
fn test_validation_rejects_untyped_inputs_without_partial_results() {
    let mut ast = Ast::new();
    let spec = resolved(&mut ast, Resolved::default());
    validated(validate(&ast, &spec, &[]));
}

/// tests/test_semantic_window_frame_validation.py::test_validated_stage_types_are_closed_private_frozen_and_exact
///
/// Each Python member name is its value upper-cased, so the values pin both. The field
/// tuples are the exhaustive patterns below (a field added or removed stops the build); the
/// frozen dataclasses are `Arc`-held structs. Python's `__all__ == ()`, its absence from the
/// `pietto` and `pietto.semantic` namespaces and the missing `TargetLowerableWindowSpecification`
/// pin the Python module surface, which these crates do not export.
#[test]
fn test_validated_stage_types_are_closed_private_frozen_and_exact() {
    let values = |values: Vec<&'static str>| values;
    assert_eq!(
        values(Class::ALL.iter().map(|item| item.value()).collect()),
        [
            "structurally_invalid",
            "guaranteed_nonempty",
            "possibly_empty",
            "always_empty"
        ]
    );
    assert_eq!(
        values(Structural::ALL.iter().map(|item| item.value()).collect()),
        [
            "start_unbounded_following",
            "end_unbounded_preceding",
            "reversed_bound_categories"
        ]
    );
    assert_eq!(
        values(PolicyKind::ALL.iter().map(|item| item.value()).collect()),
        ["frame_sensitive", "frame_insensitive_explicit_forbidden"]
    );
    assert_eq!(
        values(Issue::ALL.iter().map(|item| item.value()).collect()),
        [
            "structurally_invalid_frame",
            "missing_function_frame_policy",
            "function_frame_policy_identity_mismatch",
            "frame_applicability_mismatch",
            "explicit_frame_forbidden",
            "groups_frame_requires_order",
            "nested_window_expression"
        ]
    );
    let field_sets = |frame: &w::ValidatedFrame,
                      specification: &w::ValidatedWindowSpecification| {
        let w::ValidatedFrame {
            resolved: _,
            classification: _,
        } = frame;
        let w::ValidatedWindowSpecification {
            resolved: _,
            function_identity: _,
            function_policy: _,
            argument_expressions: _,
            frame: _,
        } = specification;
    };
    let mut ast = Ast::new();
    let spec = resolved(&mut ast, Resolved::default());
    let specification = validated(validate(&ast, &spec, &[]));
    let Frame::ValidatedFrame(frame) = &specification.frame else {
        panic!("not a ValidatedFrame")
    };
    field_sets(frame, &specification);
}

/// tests/test_semantic_window_frame_validation.py::test_builtin_policies_derive_from_exact_live_identity_metadata
///
/// Python's `policy.identity is identity` is equality here: the policy holds its own `Arc`
/// of the registered identity's value.
#[test]
fn test_builtin_policies_derive_from_exact_live_identity_metadata() {
    use pietto_semantic::semantic::window_analysis::_DISTRIBUTION_FUNCTIONS;
    use pietto_semantic::semantic::window_navigation_analysis::{
        _FRAME_VALUE_IDENTITIES, _NAVIGATION_IDENTITIES,
    };
    let identities: Vec<&WindowFunctionIdentity> = (_RANKING_POLICIES.iter().map(|row| &row.0))
        .chain(_DISTRIBUTION_FUNCTIONS.iter().map(|row| &row.0))
        .chain(_NAVIGATION_IDENTITIES.iter().map(|row| &row.0))
        .chain(_FRAME_VALUE_IDENTITIES.iter().map(|row| &row.0))
        .collect();
    let policies: Vec<_> = (identities.iter())
        .map(|identity| builtin_window_function_frame_policy(identity).expect("a policy"))
        .collect();
    let names: Vec<&str> = identities
        .iter()
        .map(|identity| identity.name.as_str())
        .collect();
    assert_eq!(
        names,
        [
            "row_number",
            "rank",
            "dense_rank",
            "percent_rank",
            "cume_dist",
            "ntile",
            "lag",
            "lead",
            "first_value",
            "last_value",
            "nth_value"
        ]
    );
    for (identity, policy) in identities.iter().zip(&policies) {
        assert_eq!(*policy.identity, **identity);
    }
    assert!(
        (policies[..8].iter())
            .all(|policy| policy.kind == PolicyKind::FrameInsensitiveExplicitForbidden)
    );
    assert!(
        policies[8..]
            .iter()
            .all(|policy| policy.kind == PolicyKind::FrameSensitive)
    );
}
