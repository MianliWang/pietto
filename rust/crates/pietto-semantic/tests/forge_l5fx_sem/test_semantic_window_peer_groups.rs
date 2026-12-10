//! `tests/test_semantic_window_peer_groups.py` (base `c32efdd`): GROUPS peer
//! authority over windows parsed from the test's own source text.

use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, Id, OrderItem, WindowFrameUnit as Unit};
use pietto_ast::window_identity::WindowFunctionIdentity;
use pietto_semantic::py::RangeFrameLogicalViewOrRangeOffsetOrderingFailure as RangeView;
use pietto_semantic::semantic::window_semantics::{
    self as w, PeerComparisonOutcome as Outcome, RangeFrameBoundRole as Role,
};

use crate::forge;
use crate::{assert_py_err, replace};

fn frame_identity() -> Arc<WindowFunctionIdentity> {
    forge::identity(&["slice6"], "group_value_contract")
}

/// `_source(frame, order_by=order_by)`.
fn source(frame: &str, order_by: &[&str]) -> String {
    let ordering = if order_by.is_empty() {
        String::new()
    } else {
        let items: Vec<String> = order_by
            .iter()
            .map(|item| format!("                {item}"))
            .collect();
        format!("            order by\n{}\n", items.join(",\n"))
    };
    format!(
        "shape Row:\n    id: Int\n    secondary: Int\n    value: Int\n\
         source rows: Row = postgres.table(\"rows\")\n\
         query framed:\n    from rows\n    select:\n        result = row_number() window(\n\
         {ordering}            {frame})\n"
    )
}

/// `_validated_frame(frame, order_by=order_by)`: the arena and the validated specification.
fn validated_frame(frame: &str, order_by: &[&str]) -> (Ast, Arc<w::ValidatedWindowSpecification>) {
    let (mut ast, expression) = forge::parse_window(&source(frame, order_by), "slice6.pietto");
    let authored = w::authored_window_specification_from_ast(&ast, ast.get(expression).spec);
    let validated = forge::validated_authored(&mut ast, &authored, &frame_identity());
    (ast, validated)
}

/// `_three_unequal_groups(order_by)`.
fn three_unequal_groups(order_by: &[Id<OrderItem>]) -> Arc<w::PeerGroupPartition> {
    let (equal, not_equal) = (&[Outcome::Equal][..], &[Outcome::NotEqual][..]);
    forge::partition(forge::peer_partition(
        order_by,
        &[equal, equal, not_equal, not_equal, equal, equal, equal],
        None,
    ))
}

/// `GroupsFrameLogicalView(specification=..., peers=...)`.
fn groups_view(
    specification: &Arc<w::ValidatedWindowSpecification>,
    peers: &Arc<w::PeerGroupPartition>,
) -> Arc<w::GroupsFrameLogicalView> {
    let view = w::GroupsFrameLogicalView {
        specification: specification.clone(),
        peers: peers.clone(),
    };
    view.__post_init__().expect("a GROUPS view");
    Arc::new(view)
}

/// tests/test_semantic_window_peer_groups.py::test_peer_comparison_matrix_rejects_missing_or_reordered_authority
#[test]
fn test_peer_comparison_matrix_rejects_missing_or_reordered_authority() {
    let (_ast, validated) = validated_frame("groups current row", &["id", "secondary"]);
    let order_by = validated.resolved.order_by.clone();
    let comparison = Arc::new(w::PeerComparisonEvidence {
        left_row_position: 0,
        right_row_position: 1,
        order_key_position: 0,
        ordering: order_by[0],
        outcome: Outcome::Equal,
    });
    comparison.__post_init__().expect("evidence");
    assert_py_err!(
        w::build_peer_group_partition(2, &order_by, std::slice::from_ref(&comparison)),
        ValueError,
        "cover every adjacent row and key"
    );
    let second_key =
        replace!(*comparison, order_key_position = 1, ordering = order_by[1]).expect("evidence");
    assert_py_err!(
        w::build_peer_group_partition(2, &order_by, &[second_key, comparison]),
        ValueError,
        "complete-key order"
    );
}

/// tests/test_semantic_window_peer_groups.py::test_groups_offsets_require_nonnegative_integer_literal_evidence
#[test]
fn test_groups_offsets_require_nonnegative_integer_literal_evidence() {
    for offset in ["-1", "True", "1.5", "id"] {
        let (ast, validated) = validated_frame(&format!("groups {offset} preceding"), &["id"]);
        let peers = three_unequal_groups(&validated.resolved.order_by);
        assert_py_err!(
            w::groups_frame_interval(&ast, &groups_view(&validated, &peers), 3),
            ValueError,
            "nonnegative integer literal evidence"
        );
    }
}

/// tests/test_semantic_window_peer_groups.py::test_range_current_row_consumes_the_same_canonical_peer_authority
#[test]
fn test_range_current_row_consumes_the_same_canonical_peer_authority() {
    let (mut ast, expression) =
        forge::parse_window(&source("range current row", &["id"]), "slice6.pietto");
    let authored = w::authored_window_specification_from_ast(&ast, ast.get(expression).spec);
    let range_validated = forge::validated_authored(&mut ast, &authored, &frame_identity());
    let groups_frame = replace!(@set *ast.get(authored.frame), unit = Some(Unit::Groups));
    let groups_frame = forge::push(&mut ast, groups_frame).expect("a GROUPS frame");
    let groups_authored = Arc::new(replace!(@set *authored, frame = groups_frame));
    let groups_validated = forge::validated_authored(&mut ast, &groups_authored, &frame_identity());
    assert_eq!(
        range_validated.resolved.order_by,
        groups_validated.resolved.order_by
    );

    let RangeView::RangeFrameLogicalView(range_view) =
        w::range_frame_logical_view(&ast, &range_validated).expect("a RANGE view")
    else {
        panic!("not a RangeFrameLogicalView")
    };
    let peers = three_unequal_groups(&range_view.order_by());
    let groups_view = groups_view(&groups_validated, &peers);
    let range_start =
        w::resolve_range_current_row_boundary(&ast, &range_view, Role::Start, &peers, 5)
            .expect("start");
    let range_end = w::resolve_range_current_row_boundary(&ast, &range_view, Role::End, &peers, 5)
        .expect("end");
    let groups_interval = w::groups_frame_interval(&ast, &groups_view, 5).expect("interval");
    assert_eq!(
        (range_start, range_end + 1),
        (groups_interval.row_start(), groups_interval.row_stop())
    );
}

/// tests/test_semantic_window_peer_groups.py::test_peer_authority_exposes_exclude_readiness_without_excluding
///
/// `not hasattr(peers, "excluded")` is the exhaustive pattern below: `PeerGroupPartition` has
/// no field beyond these four.
#[test]
fn test_peer_authority_exposes_exclude_readiness_without_excluding() {
    let (_ast, validated) = validated_frame("groups current row", &["id"]);
    let peers = three_unequal_groups(&validated.resolved.order_by);
    let group = peers.group_for_position(5).expect("a group");
    let current_position = 5;
    assert_eq!(group.positions().collect::<Vec<_>>(), [4, 5, 6, 7]);
    assert_eq!((group.start, current_position, group.stop), (4, 5, 8));
    let w::PeerGroupPartition {
        partition_size: _,
        order_by: _,
        comparisons: _,
        groups: _,
    } = &*peers;
}
