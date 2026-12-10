"""Public live relay uses a fresh source and an explicit local sink contract."""

from __future__ import annotations

import inspect


import pietto.execution as execution


def test_live_relay_has_no_saved_reply_recovery_input():
    assert "save_reply" not in inspect.signature(execution.relay_live).parameters
