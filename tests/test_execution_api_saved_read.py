"""Public R1 boundary refusals before any saved-result control or source path."""

from __future__ import annotations

import pietto.execution as execution


def _workspace():
    value = object.__new__(execution.WorkspaceRef)
    object.__setattr__(value, "root", "/not-opened")
    object.__setattr__(value, "identity", "ws-" + "0" * 32)
    return value


def test_saved_read_surface_keeps_workspace_and_operations_opaque():
    assert {
        "SavedBatch",
        "SavedRead",
        "SavedReadEnd",
        "new_consumer_identity",
        "open_saved_read",
        "release_saved_read",
    } <= set(execution.__all__)
    consumer = execution.new_consumer_identity()
    assert consumer.startswith("csm-") and "workspace" not in repr(_workspace())
