//! `tests/test_semantic_window_exclusion.py` (base `c32efdd`): EXCLUDE
//! membership over windows parsed from the test's own source text.

use std::sync::Arc;

use pietto_ast::ast_nodes::Ast;
use pietto_ast::window_identity::WindowFunctionIdentity;
use pietto_semantic::py::ExcludedFrameMembershipViewOrPeerGroupConstructionFailure as Excluded;
use pietto_semantic::semantic::window_semantics::{self as w, PeerComparisonOutcome as Outcome};

use crate::forge::{self, Peers};
use crate::{assert_py_err, replace};

fn frame_identity() -> Arc<WindowFunctionIdentity> {
    forge::identity(&["slice7"], "exclude_value_contract")
}

/// `_source(frame)` with the default call and `order by id`.
fn source(frame: &str) -> String {
    format!(
        "shape Row:\n    id: Int\n    value: Int\n\
         source rows: Row = postgres.table(\"rows\")\n\
         query framed:\n    from rows\n    select:\n        result = row_number() window(\n\
         \x20           order by\n                id\n            {frame})\n"
    )
}

/// `_validated(frame)`: the arena and the validated specification.
fn validated(frame: &str) -> (Ast, Arc<w::ValidatedWindowSpecification>) {
    let (mut ast, expression) = forge::parse_window(&source(frame), "slice7.pietto");
    let authored = w::authored_window_specification_from_ast(&ast, ast.get(expression).spec);
    let validated = forge::validated_authored(&mut ast, &authored, &frame_identity());
    (ast, validated)
}

/// `_peer_authority(specification, outcomes, partition_size=...)` over one order key.
fn peer_authority(
    specification: &w::ValidatedWindowSpecification,
    outcomes: &[Outcome],
    partition_size: i64,
) -> Peers {
    let rows: Vec<&[Outcome]> = outcomes.iter().map(std::slice::from_ref).collect();
    forge::peer_partition(
        &specification.resolved.order_by,
        &rows,
        Some(partition_size),
    )
}

/// `_three_row_current_group(specification)`.
fn three_row_current_group(
    specification: &w::ValidatedWindowSpecification,
) -> Arc<w::PeerGroupPartition> {
    use Outcome::{Equal, NotEqual};
    forge::partition(peer_authority(
        specification,
        &[
            NotEqual, NotEqual, Equal, Equal, NotEqual, NotEqual, NotEqual,
        ],
        8,
    ))
}

/// tests/test_semantic_window_exclusion.py::test_exclusion_view_is_frozen_lazy_span_authority
///
/// The `range(3, 5, 2)` span is type-enforced: `ExcludedFrameMembershipView::spans:
/// Vec<std::ops::Range<i64>>` holds unit-step ranges only.
#[test]
fn test_exclusion_view_is_frozen_lazy_span_authority() {
    let (_ast, specification) = validated("rows between 2 preceding and 3 following exclude ties");
    let peers = three_row_current_group(&specification);
    let base = 1..7;
    let Excluded::ExcludedFrameMembershipView(result) = w::exclude_frame_membership(
        &specification,
        8,
        &base,
        3,
        Some(&Peers::PeerGroupPartition(peers.clone())),
    )
    .expect("exclusion") else {
        panic!("not an ExcludedFrameMembershipView")
    };
    assert_eq!(result.base_positions, base);
    assert!(Arc::ptr_eq(result.peers.as_ref().expect("peers"), &peers));
    assert!(Arc::ptr_eq(
        &result
            .current_peer_group()
            .expect("group")
            .expect("a group"),
        &peers.group_for_position(3).expect("group")
    ));
    assert_eq!(result.positions(), [1, 3, 5, 6]);
    assert_py_err!(
        replace!(*result, spans = vec![1..7]),
        ValueError,
        "complete, ordered, and exact"
    );
}

/// tests/test_semantic_window_exclusion.py::test_group_and_ties_require_matching_canonical_peer_authority
#[test]
fn test_group_and_ties_require_matching_canonical_peer_authority() {
    let (_ast, specification) =
        validated("rows between unbounded preceding and unbounded following exclude group");
    assert_py_err!(
        w::exclude_frame_membership(&specification, 8, &(0..8), 3, None),
        TypeError,
        "canonical peer authority"
    );
    let mismatched = peer_authority(
        &specification,
        &[Outcome::NotEqual, Outcome::NotEqual, Outcome::NotEqual],
        4,
    );
    assert!(matches!(mismatched, Peers::PeerGroupPartition(_)));
    assert_py_err!(
        w::exclude_frame_membership(&specification, 8, &(0..8), 3, Some(&mismatched)),
        ValueError,
        "same partition size"
    );
}
