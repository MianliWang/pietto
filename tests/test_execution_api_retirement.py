"""Public retirement stays fenced to one caller-owned v7 generation."""

from __future__ import annotations


import pietto.execution as execution


def workspace_ref():
    value = object.__new__(execution.WorkspaceRef)
    object.__setattr__(value, "root", "/not-opened")
    object.__setattr__(value, "identity", "ws-" + "0" * 32)
    return value


def test_retirement_is_the_only_new_public_control_export():
    assert "retire_generation" in execution.__all__
    assert not {"collect", "open_runtime", "reconcile", "Runtime"} & set(
        execution.__all__
    )
