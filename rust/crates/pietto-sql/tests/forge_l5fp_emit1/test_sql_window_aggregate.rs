//! `tests/test_sql_window_aggregate.py` (base `c32efdd`).

use std::sync::Arc;

use pietto_ir::ir::model::{
    WindowFrameBoundIR, WindowFrameBoundKindIR, WindowFrameExclusionIR, WindowFrameIR,
    WindowFrameUnitIR,
};
use pietto_sql::sql::expressions::render_window_components_sql;
use pietto_sql::sql::render::SqlErrorKind;

fn frame(unit: WindowFrameUnitIR) -> Arc<WindowFrameIR> {
    let bound = |kind| Arc::new(WindowFrameBoundIR { kind, offset: None });
    Arc::new(WindowFrameIR {
        unit,
        start: bound(WindowFrameBoundKindIR::UnboundedPreceding),
        end: bound(WindowFrameBoundKindIR::CurrentRow),
        exclusion: WindowFrameExclusionIR::NoOthers,
        frame_is_explicit: true,
        end_is_explicit: true,
        exclusion_is_explicit: false,
    })
}

/// tests/test_sql_window_aggregate.py::test_postgres_refuses_a_hand_built_groups_frame_without_order_by
///
/// The last case (`cast(WindowFrameIR, object())`: "PostgreSQL window frame must be exact") is
/// type-enforced: the frame parameter is `Option<&Arc<WindowFrameIR>>`.
#[test]
fn test_postgres_refuses_a_hand_built_groups_frame_without_order_by() {
    let groups = frame(WindowFrameUnitIR::Groups);
    groups.__post_init__().expect("a valid frame");
    let error = render_window_components_sql(&[], &[], Some(&groups), None).unwrap_err();
    assert_eq!(error.kind, SqlErrorKind::ValueError);
    assert!(
        error
            .message
            .contains("PostgreSQL GROUPS frames require ORDER BY")
    );
    let rows = frame(WindowFrameUnitIR::Rows);
    assert_eq!(
        render_window_components_sql(&[], &[], Some(&rows), None).unwrap(),
        ["ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW EXCLUDE NO OTHERS"]
    );
}
