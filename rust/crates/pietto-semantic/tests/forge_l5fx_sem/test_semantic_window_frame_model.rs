//! `tests/test_semantic_window_frame_model.py` (base `c32efdd`): the authored
//! and resolved frame carriers, built by hand as the Python tests build them.

use std::sync::Arc;

use pietto_ast::ast_nodes::{
    Ast, AuthoredWindowFrame, AuthoredWindowFrameExclusion as AuthoredExclusion,
    AuthoredWindowFrameKind as Kind, Expr, Id, OrderItem, Span, WindowFrameBound,
    WindowFrameBoundKind as B, WindowFrameUnit as Unit,
};
use pietto_semantic::semantic::window_semantics::{
    self as w, WindowComponentOrigin as Origin, WindowFrameApplicability as Applicability,
    WindowFrameExclusion as Exclusion,
};

use crate::forge::{self, bound_value, hash_of};
use crate::{assert_py_err, replace};

fn base() -> Span {
    forge::span(Some("slice2.pietto"), 1, 1, 1, 2)
}

/// `_literal(value, column=column)`.
fn literal(ast: &mut Ast, value: i64, column: u32) -> Expr {
    Expr::LiteralExpr(forge::literal(
        ast,
        forge::columns(&base(), column, column + 1),
        value,
    ))
}

/// `_name(name)`.
fn name(ast: &mut Ast, name: &str) -> Expr {
    let end = 1 + u32::try_from(name.len()).expect("short");
    Expr::NameExpr(forge::name(ast, forge::columns(&base(), 1, end), name))
}

/// `_order(name)`.
fn order(ast: &mut Ast, field: &str) -> Id<OrderItem> {
    let expression = name(ast, field);
    forge::order(ast, expression)
}

/// `_bound(kind, offset)`.
fn bound(ast: &mut Ast, kind: B, offset: Option<Expr>) -> Id<WindowFrameBound> {
    forge::bound(ast, kind, offset).expect("a bound")
}

/// `_omitted_spec(partition_by=..., order_by=...)`.
fn omitted_spec(
    ast: &mut Ast,
    partition_by: Vec<Expr>,
    order_by: Vec<Id<OrderItem>>,
) -> Arc<w::AuthoredWindowSpecification> {
    let frame = forge::omitted_frame(ast);
    forge::authored(base(), partition_by, order_by, frame)
}

/// `_explicit_default_frame(exclusion)`: RANGE BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW.
fn explicit_default_frame(ast: &mut Ast, exclusion: AuthoredExclusion) -> Id<AuthoredWindowFrame> {
    let start = bound(ast, B::UnboundedPreceding, None);
    let end = bound(ast, B::CurrentRow, None);
    forge::frame(
        ast,
        Kind::Between,
        Some(Unit::Range),
        Some(start),
        Some(end),
        exclusion,
    )
    .expect("a frame")
}

/// `replace(authored, frame=frame)`.
fn with_frame(
    authored: &Arc<w::AuthoredWindowSpecification>,
    frame: Id<AuthoredWindowFrame>,
) -> Arc<w::AuthoredWindowSpecification> {
    Arc::new(replace!(@set **authored, frame = frame))
}

fn resolve(
    ast: &mut Ast,
    authored: &Arc<w::AuthoredWindowSpecification>,
    applicability: Applicability,
) -> Arc<w::ResolvedWindowSpecification> {
    forge::resolve(ast, authored, applicability)
}

type BoundValue = Option<(B, Option<Expr>)>;

/// `_effective_frame_key(frame)`, bounds compared by value as Python's dataclass equality does.
fn effective_frame_key(
    ast: &Ast,
    frame: &w::ResolvedWindowFrame,
) -> (
    Applicability,
    Option<Unit>,
    BoundValue,
    BoundValue,
    Option<Exclusion>,
) {
    (
        frame.applicability,
        frame.unit,
        frame.start.map(|start| bound_value(ast, start)),
        frame.end.map(|end| bound_value(ast, end)),
        frame.exclusion,
    )
}

/// The fields of an authored frame (Python's dataclass equality of a frame).
fn frame_value(
    ast: &Ast,
    frame: Id<AuthoredWindowFrame>,
) -> (
    Kind,
    Option<Unit>,
    BoundValue,
    BoundValue,
    AuthoredExclusion,
) {
    let frame = ast.get(frame);
    (
        frame.kind,
        frame.unit,
        frame.start.map(|start| bound_value(ast, start)),
        frame.end.map(|end| bound_value(ast, end)),
        frame.exclusion,
    )
}

/// tests/test_semantic_window_frame_model.py::test_non_offset_bounds_are_typed_hashable_and_forbid_offsets
#[test]
fn test_non_offset_bounds_are_typed_hashable_and_forbid_offsets() {
    for kind in [B::UnboundedPreceding, B::CurrentRow, B::UnboundedFollowing] {
        let mut ast = Ast::new();
        let made = bound(&mut ast, kind, None);
        assert_eq!(bound_value(&ast, made), (kind, None));
        hash_of(&made);
        let offset = literal(&mut ast, 1, 1);
        assert_py_err!(forge::bound(&mut ast, kind, Some(offset)), ValueError);
    }
}

/// tests/test_semantic_window_frame_model.py::test_offset_bounds_retain_the_exact_existing_expression_object
///
/// `offset=object()` is type-enforced: `WindowFrameBound::offset: Option<Expr>`.
#[test]
fn test_offset_bounds_retain_the_exact_existing_expression_object() {
    for kind in [B::OffsetPreceding, B::OffsetFollowing] {
        let mut ast = Ast::new();
        let expression = literal(&mut ast, 7, 1);
        let made = bound(&mut ast, kind, Some(expression));
        assert_eq!(ast.get(made).offset, Some(expression));
        hash_of(&made);
        assert_py_err!(forge::bound(&mut ast, kind, None), TypeError);
    }
}

/// tests/test_semantic_window_frame_model.py::test_shorthand_and_between_forms_exhaustively_represent_authorship
#[test]
fn test_shorthand_and_between_forms_exhaustively_represent_authorship() {
    for unit in Unit::ALL {
        for exclusion in AuthoredExclusion::ALL {
            let mut ast = Ast::new();
            let offset = literal(&mut ast, 2, 1);
            let start = bound(&mut ast, B::OffsetPreceding, Some(offset));
            let offset = literal(&mut ast, 3, 1);
            let end = bound(&mut ast, B::OffsetFollowing, Some(offset));
            let shorthand = forge::frame(
                &mut ast,
                Kind::Shorthand,
                Some(*unit),
                Some(start),
                None,
                *exclusion,
            )
            .expect("shorthand");
            let between = forge::frame(
                &mut ast,
                Kind::Between,
                Some(*unit),
                Some(start),
                Some(end),
                *exclusion,
            )
            .expect("between");
            assert_eq!(ast.get(shorthand).end, None);
            assert_eq!(ast.get(between).end, Some(end));
            assert_ne!(frame_value(&ast, shorthand), frame_value(&ast, between));
            hash_of(&(shorthand, between));
        }
    }
}

/// tests/test_semantic_window_frame_model.py::test_omitted_frame_forbids_every_explicit_component
#[test]
fn test_omitted_frame_forbids_every_explicit_component() {
    for change in 0..4 {
        let mut ast = Ast::new();
        let current = bound(&mut ast, B::CurrentRow, None);
        let mut frame = AuthoredWindowFrame {
            kind: Kind::Omitted,
            unit: None,
            start: None,
            end: None,
            exclusion: AuthoredExclusion::Omitted,
        };
        match change {
            0 => frame.unit = Some(Unit::Rows),
            1 => frame.start = Some(current),
            2 => frame.end = Some(current),
            _ => frame.exclusion = AuthoredExclusion::NoOthers,
        }
        assert_py_err!(forge::push(&mut ast, frame), ValueError);
    }
}

/// tests/test_semantic_window_frame_model.py::test_explicit_frame_shape_invariants_reject_missing_or_extra_end
#[test]
fn test_explicit_frame_shape_invariants_reject_missing_or_extra_end() {
    for kind in [Kind::Shorthand, Kind::Between] {
        let mut ast = Ast::new();
        let start = bound(&mut ast, B::CurrentRow, None);
        let end = (kind == Kind::Between).then(|| bound(&mut ast, B::CurrentRow, None));
        let frame = forge::frame(
            &mut ast,
            kind,
            Some(Unit::Rows),
            Some(start),
            end,
            AuthoredExclusion::Omitted,
        )
        .expect("frame");
        let written = ast.get(frame).clone();
        let forged_end = if kind == Kind::Shorthand {
            Some(bound(&mut ast, B::CurrentRow, None))
        } else {
            None
        };
        let forged = replace!(@set written, end = forged_end);
        assert_py_err!(forge::push(&mut ast, forged), ValueError);
        let forged = replace!(@set written, unit = None);
        assert_py_err!(forge::push(&mut ast, forged), ValueError);
        let forged = replace!(@set written, start = None);
        assert_py_err!(forge::push(&mut ast, forged), ValueError);
    }
}

/// tests/test_semantic_window_frame_model.py::test_authored_specification_requires_exact_tuples_span_and_frame
///
/// Each forged field is type-enforced: `AuthoredWindowSpecification { span: Span, partition_by:
/// Vec<Expr>, order_by: Vec<Id<OrderItem>>, frame: Id<AuthoredWindowFrame> }` holds neither an
/// `object()` nor a list in place of the tuple.
#[test]
fn test_authored_specification_requires_exact_tuples_span_and_frame() {
    let mut ast = Ast::new();
    let frame = forge::omitted_frame(&mut ast);
    let partition = name(&mut ast, "account_id");
    let ordering = order(&mut ast, "observed_at");
    let specification = forge::authored(base(), vec![partition], vec![ordering], frame);
    assert_eq!(specification.frame, frame);
    assert!(specification.__post_init__().is_ok());
}

/// tests/test_semantic_window_frame_model.py::test_omitted_applicable_frame_resolves_the_exact_pietto_default
#[test]
fn test_omitted_applicable_frame_resolves_the_exact_pietto_default() {
    for has_ordering in [false, true] {
        let mut ast = Ast::new();
        let partition = name(&mut ast, "account_id");
        let ordering = if has_ordering {
            vec![order(&mut ast, "observed_at")]
        } else {
            vec![]
        };
        let authored = omitted_spec(&mut ast, vec![partition], ordering);
        let resolved = resolve(&mut ast, &authored, Applicability::Applicable);
        assert!(Arc::ptr_eq(&resolved.authored, &authored));
        assert_eq!(resolved.partition_by, authored.partition_by);
        assert_eq!(resolved.order_by, authored.order_by);
        assert_eq!(resolved.partition_origin, Origin::LocallyAuthored);
        assert_eq!(
            resolved.ordering_origin,
            if has_ordering {
                Origin::LocallyAuthored
            } else {
                Origin::EffectiveDefault
            }
        );
        let frame = &resolved.frame;
        assert_eq!(frame.applicability, Applicability::Applicable);
        assert_eq!(frame.origin, Origin::EffectiveDefault);
        assert_eq!(frame.authored, authored.frame);
        assert_eq!(frame.unit, Some(Unit::Range));
        assert_eq!(
            bound_value(&ast, frame.start.expect("start")),
            (B::UnboundedPreceding, None)
        );
        assert_eq!(
            bound_value(&ast, frame.end.expect("end")),
            (B::CurrentRow, None)
        );
        assert_eq!(frame.exclusion, Some(Exclusion::NoOthers));
    }
}

/// tests/test_semantic_window_frame_model.py::test_omitted_and_explicit_default_equivalent_frames_keep_distinct_authorship
#[test]
fn test_omitted_and_explicit_default_equivalent_frames_keep_distinct_authorship() {
    let mut ast = Ast::new();
    let ordering = order(&mut ast, "observed_at");
    let omitted = omitted_spec(&mut ast, vec![], vec![ordering]);
    let frame = explicit_default_frame(&mut ast, AuthoredExclusion::NoOthers);
    let explicit = with_frame(&omitted, frame);
    let omitted_resolved = resolve(&mut ast, &omitted, Applicability::Applicable);
    let explicit_resolved = resolve(&mut ast, &explicit, Applicability::Applicable);
    assert_ne!(
        frame_value(&ast, omitted.frame),
        frame_value(&ast, explicit.frame)
    );
    assert_eq!(omitted_resolved.frame.origin, Origin::EffectiveDefault);
    assert_eq!(explicit_resolved.frame.origin, Origin::LocallyAuthored);
    assert_eq!(
        effective_frame_key(&ast, &omitted_resolved.frame),
        effective_frame_key(&ast, &explicit_resolved.frame)
    );
    assert_ne!(omitted_resolved.frame, explicit_resolved.frame);
}

/// tests/test_semantic_window_frame_model.py::test_omitted_and_explicit_no_others_have_equal_effective_exclusion_only
#[test]
fn test_omitted_and_explicit_no_others_have_equal_effective_exclusion_only() {
    let mut ast = Ast::new();
    let omitted_exclusion = explicit_default_frame(&mut ast, AuthoredExclusion::Omitted);
    let explicit_exclusion = explicit_default_frame(&mut ast, AuthoredExclusion::NoOthers);
    let ordering = order(&mut ast, "observed_at");
    let authored = omitted_spec(&mut ast, vec![], vec![ordering]);
    let omitted_resolved = resolve(
        &mut ast,
        &with_frame(&authored, omitted_exclusion),
        Applicability::Applicable,
    );
    let explicit_resolved = resolve(
        &mut ast,
        &with_frame(&authored, explicit_exclusion),
        Applicability::Applicable,
    );
    assert_eq!(
        ast.get(omitted_exclusion).exclusion,
        AuthoredExclusion::Omitted
    );
    assert_eq!(
        ast.get(explicit_exclusion).exclusion,
        AuthoredExclusion::NoOthers
    );
    assert_eq!(omitted_resolved.frame.exclusion, Some(Exclusion::NoOthers));
    assert_eq!(explicit_resolved.frame.exclusion, Some(Exclusion::NoOthers));
    assert_eq!(
        effective_frame_key(&ast, &omitted_resolved.frame),
        effective_frame_key(&ast, &explicit_resolved.frame)
    );
    assert_ne!(omitted_resolved.frame, explicit_resolved.frame);
}

/// tests/test_semantic_window_frame_model.py::test_explicit_nondefault_exclusions_resolve_exactly
#[test]
fn test_explicit_nondefault_exclusions_resolve_exactly() {
    for (authored_exclusion, effective) in [
        (AuthoredExclusion::CurrentRow, Exclusion::CurrentRow),
        (AuthoredExclusion::Group, Exclusion::Group),
        (AuthoredExclusion::Ties, Exclusion::Ties),
    ] {
        let mut ast = Ast::new();
        let omitted = omitted_spec(&mut ast, vec![], vec![]);
        let frame = explicit_default_frame(&mut ast, authored_exclusion);
        let authored = with_frame(&omitted, frame);
        let resolved = resolve(&mut ast, &authored, Applicability::Applicable);
        assert_eq!(resolved.frame.exclusion, Some(effective));
        assert_eq!(
            ast.get(resolved.frame.authored).exclusion,
            authored_exclusion
        );
    }
}

/// tests/test_semantic_window_frame_model.py::test_shorthand_and_explicit_between_current_row_keep_distinct_authorship
#[test]
fn test_shorthand_and_explicit_between_current_row_keep_distinct_authorship() {
    let mut ast = Ast::new();
    let offset = literal(&mut ast, 4, 1);
    let start = bound(&mut ast, B::OffsetPreceding, Some(offset));
    let shorthand = forge::frame(
        &mut ast,
        Kind::Shorthand,
        Some(Unit::Rows),
        Some(start),
        None,
        AuthoredExclusion::Omitted,
    )
    .expect("shorthand");
    let end = bound(&mut ast, B::CurrentRow, None);
    let between = forge::frame(
        &mut ast,
        Kind::Between,
        Some(Unit::Rows),
        Some(start),
        Some(end),
        AuthoredExclusion::Omitted,
    )
    .expect("between");
    let ordering = order(&mut ast, "observed_at");
    let authored = omitted_spec(&mut ast, vec![], vec![ordering]);
    let shorthand_resolved = resolve(
        &mut ast,
        &with_frame(&authored, shorthand),
        Applicability::Applicable,
    );
    let between_resolved = resolve(
        &mut ast,
        &with_frame(&authored, between),
        Applicability::Applicable,
    );
    assert_eq!(shorthand_resolved.frame.start, Some(start));
    assert_eq!(
        bound_value(&ast, shorthand_resolved.frame.end.expect("end")),
        (B::CurrentRow, None)
    );
    assert_ne!(frame_value(&ast, shorthand), frame_value(&ast, between));
    assert_eq!(
        effective_frame_key(&ast, &shorthand_resolved.frame),
        effective_frame_key(&ast, &between_resolved.frame)
    );
    assert_ne!(shorthand_resolved.frame, between_resolved.frame);
}

/// tests/test_semantic_window_frame_model.py::test_frame_not_applicable_is_typed_and_preserves_authored_evidence
#[test]
fn test_frame_not_applicable_is_typed_and_preserves_authored_evidence() {
    for explicit in [false, true] {
        let mut ast = Ast::new();
        let ordering = order(&mut ast, "observed_at");
        let mut authored = omitted_spec(&mut ast, vec![], vec![ordering]);
        if explicit {
            let frame = explicit_default_frame(&mut ast, AuthoredExclusion::Omitted);
            authored = with_frame(&authored, frame);
        }
        let resolved = resolve(&mut ast, &authored, Applicability::NotApplicable);
        let frame = &resolved.frame;
        assert_eq!(frame.applicability, Applicability::NotApplicable);
        assert_eq!(frame.origin, Origin::NotApplicable);
        assert_eq!(frame.authored, authored.frame);
        assert_eq!(
            (frame.unit, frame.start, frame.end, frame.exclusion),
            (None, None, None, None)
        );
        let applicable = resolve(&mut ast, &authored, Applicability::Applicable);
        assert_ne!(resolved.frame, applicable.frame);
    }
}

/// tests/test_semantic_window_frame_model.py::test_resolved_frame_applicability_origin_and_payload_invariants_fail_closed
#[test]
fn test_resolved_frame_applicability_origin_and_payload_invariants_fail_closed() {
    let mut ast = Ast::new();
    let omitted = forge::omitted_frame(&mut ast);
    let spec = omitted_spec(&mut ast, vec![], vec![]);
    let default = resolve(&mut ast, &spec, Applicability::Applicable)
        .frame
        .clone();
    assert_py_err!(
        replace!(*default, origin = Origin::NotApplicable; &ast),
        ValueError
    );
    assert_py_err!(replace!(*default, unit = None; &ast), ValueError);
    assert_py_err!(
        replace!(*default, unit = Some(Unit::Rows); &ast),
        ValueError
    );
    let explicit_frame = explicit_default_frame(&mut ast, AuthoredExclusion::Omitted);
    assert_py_err!(
        replace!(*default, authored = explicit_frame; &ast),
        ValueError
    );
    let spec = omitted_spec(&mut ast, vec![], vec![]);
    let frame = explicit_default_frame(&mut ast, AuthoredExclusion::Omitted);
    let explicit = resolve(
        &mut ast,
        &with_frame(&spec, frame),
        Applicability::Applicable,
    )
    .frame
    .clone();
    let start = bound(&mut ast, B::UnboundedPreceding, None);
    assert_py_err!(replace!(*explicit, start = Some(start); &ast), ValueError);
    assert_py_err!(
        replace!(*explicit, exclusion = Some(Exclusion::Ties); &ast),
        ValueError
    );
    let not_applicable = w::ResolvedWindowFrame {
        applicability: Applicability::NotApplicable,
        origin: Origin::NotApplicable,
        authored: omitted,
        unit: None,
        start: None,
        end: None,
        exclusion: None,
    };
    not_applicable.__post_init__(&ast).expect("not applicable");
    assert_py_err!(
        replace!(not_applicable, unit = Some(Unit::Rows); &ast),
        ValueError
    );
    assert_py_err!(
        replace!(not_applicable, origin = Origin::EffectiveDefault; &ast),
        ValueError
    );
}

/// tests/test_semantic_window_frame_model.py::test_component_origin_seam_accepts_exact_inherited_evidence_only
///
/// `partition_origin="inherited"` is type-enforced: `partition_origin: WindowComponentOrigin`.
#[test]
fn test_component_origin_seam_accepts_exact_inherited_evidence_only() {
    let mut ast = Ast::new();
    let spec = omitted_spec(&mut ast, vec![], vec![]);
    let frame = explicit_default_frame(&mut ast, AuthoredExclusion::Omitted);
    let base_resolved = resolve(
        &mut ast,
        &with_frame(&spec, frame),
        Applicability::Applicable,
    );
    let authored = omitted_spec(&mut ast, vec![], vec![]);
    let partition = vec![name(&mut ast, "account_id")];
    let ordering = vec![order(&mut ast, "observed_at")];
    let inherited_frame = replace!(*base_resolved.frame, origin = Origin::Inherited; &ast)
        .expect("an inherited frame");
    let inherited = w::ResolvedWindowSpecification {
        authored,
        partition_by: partition.clone(),
        order_by: ordering.clone(),
        partition_origin: Origin::Inherited,
        ordering_origin: Origin::Inherited,
        frame: inherited_frame,
    };
    inherited.__post_init__().expect("inherited");
    assert_eq!(inherited.partition_origin, Origin::Inherited);
    assert_eq!(inherited.ordering_origin, Origin::Inherited);
    assert_eq!(inherited.frame.origin, Origin::Inherited);
    assert_py_err!(replace!(inherited, partition_by = vec![]), ValueError);
    assert_py_err!(
        replace!(inherited, ordering_origin = Origin::NotApplicable),
        ValueError
    );

    let local_authored = omitted_spec(&mut ast, partition, ordering);
    let local = resolve(&mut ast, &local_authored, Applicability::Applicable);
    let other = name(&mut ast, "other");
    assert_py_err!(replace!(*local, partition_by = vec![other]), ValueError);
    assert_py_err!(
        replace!(*local, partition_origin = Origin::Inherited),
        ValueError
    );
}

/// tests/test_semantic_window_frame_model.py::test_slice2_does_not_implement_bound_legality
#[test]
fn test_slice2_does_not_implement_bound_legality() {
    let mut ast = Ast::new();
    let start = bound(&mut ast, B::UnboundedFollowing, None);
    let end = bound(&mut ast, B::UnboundedPreceding, None);
    let frame = forge::frame(
        &mut ast,
        Kind::Between,
        Some(Unit::Groups),
        Some(start),
        Some(end),
        AuthoredExclusion::Omitted,
    )
    .expect("frame");
    let spec = omitted_spec(&mut ast, vec![], vec![]);
    let authored = with_frame(&spec, frame);
    let resolved = resolve(&mut ast, &authored, Applicability::Applicable);
    assert_eq!(resolved.frame.start, ast.get(authored.frame).start);
    assert_eq!(resolved.frame.end, ast.get(authored.frame).end);
}

/// tests/test_semantic_window_frame_model.py::test_resolution_is_pure_deterministic_hashable_and_environment_independent
///
/// The frozen assignment is type-enforced: `Arc<ResolvedWindowFrame>` gives no `&mut`.
/// The resolver reads no process state (no environment variable, no working directory);
/// the working directory still changes between the two calls, as `monkeypatch.chdir` did.
#[test]
fn test_resolution_is_pure_deterministic_hashable_and_environment_independent() {
    let mut ast = Ast::new();
    let offset = literal(&mut ast, 5, 1);
    let start = bound(&mut ast, B::OffsetPreceding, Some(offset));
    let frame = forge::frame(
        &mut ast,
        Kind::Shorthand,
        Some(Unit::Rows),
        Some(start),
        None,
        AuthoredExclusion::Ties,
    )
    .expect("frame");
    let partition = name(&mut ast, "account_id");
    let ordering = order(&mut ast, "observed_at");
    let authored = forge::authored(base(), vec![partition], vec![ordering], frame);
    let first = resolve(&mut ast, &authored, Applicability::Applicable);
    let previous = std::env::current_dir().expect("cwd");
    std::env::set_current_dir(env!("CARGO_TARGET_TMPDIR")).expect("chdir");
    let second = resolve(&mut ast, &authored, Applicability::Applicable);
    std::env::set_current_dir(previous).expect("chdir back");
    // A shorthand's effective end is a fresh CURRENT ROW bound per call (Python compares it by value).
    let (first_end, second_end) = (
        first.frame.end.expect("end"),
        second.frame.end.expect("end"),
    );
    assert_eq!(bound_value(&ast, first_end), bound_value(&ast, second_end));
    let second = replace!(@set *second, frame = Arc::new(replace!(@set *second.frame, end = Some(first_end))));
    assert_eq!(*first, second);
    assert_eq!(hash_of(&*first), hash_of(&second));
    assert_eq!(first.frame.start, ast.get(authored.frame).start);
    assert_eq!(
        ast.get(first.frame.start.expect("start")).offset,
        Some(offset)
    );
}
