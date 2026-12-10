import pytest
from typing import cast

from pietto.ir.model import (
    WindowFrameBoundIR,
    WindowFrameBoundKindIR,
    WindowFrameExclusionIR,
    WindowFrameIR,
    WindowFrameUnitIR,
)
from pietto.sql.expressions import render_window_components_sql


def test_postgres_refuses_a_hand_built_groups_frame_without_order_by():
    groups = WindowFrameIR(
        unit=WindowFrameUnitIR.GROUPS,
        start=WindowFrameBoundIR(WindowFrameBoundKindIR.UNBOUNDED_PRECEDING),
        end=WindowFrameBoundIR(WindowFrameBoundKindIR.CURRENT_ROW),
        exclusion=WindowFrameExclusionIR.NO_OTHERS,
        frame_is_explicit=True,
        end_is_explicit=True,
        exclusion_is_explicit=False,
    )
    with pytest.raises(ValueError, match="PostgreSQL GROUPS frames require ORDER BY"):
        render_window_components_sql((), (), groups)
    rows = WindowFrameIR(
        unit=WindowFrameUnitIR.ROWS,
        start=WindowFrameBoundIR(WindowFrameBoundKindIR.UNBOUNDED_PRECEDING),
        end=WindowFrameBoundIR(WindowFrameBoundKindIR.CURRENT_ROW),
        exclusion=WindowFrameExclusionIR.NO_OTHERS,
        frame_is_explicit=True,
        end_is_explicit=True,
        exclusion_is_explicit=False,
    )
    assert render_window_components_sql((), (), rows) == (
        "ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW EXCLUDE NO OTHERS",
    )
    with pytest.raises(ValueError, match="PostgreSQL window frame must be exact"):
        render_window_components_sql((), (), cast(WindowFrameIR, object()))
