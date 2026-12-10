"""Public live relay uses a fresh source and an explicit local sink contract."""

from __future__ import annotations

import inspect

import pytest

import pietto.execution as execution


def test_live_relay_has_no_saved_reply_recovery_input():
    assert "save_reply" not in inspect.signature(execution.relay_live).parameters


def test_pending_relay_cleanup_projects_a_close_failure_and_allows_retry():
    class Pending:
        def __init__(self):
            self.calls = 0

        def close(self):
            self.calls += 1
            if self.calls == 1:
                raise RuntimeError("relay-close-secret")

    pending = Pending()
    handle = execution.RelayCloseHandle(pending)
    with pytest.raises(execution.RequestRejected) as refused:
        handle.close()
    assert (
        "relay-close-secret" not in str(refused.value)
        and refused.value.__cause__ is None
        and refused.value.__context__ is None
        and handle.closed is False
    )
    handle.close()
    assert handle.closed is True and pending.calls == 2
