"""Narrow public retirement of one caller-owned unpublished generation."""

from __future__ import annotations

from pietto.execution._workspace import (
    OperationReply,
    WorkspaceRef,
    _native,
    _native_reply,
)

__all__ = ["retire_generation"]


def retire_generation(
    workspace: WorkspaceRef, *, job: str, generation: str, operation: str
) -> OperationReply:
    """Retire one caller-owned unpublished generation.

    This removes only its implicit latest-checkpoint root. It never collects
    files, releases another retention, exposes a coordinator or retries a
    caller operation. A recorded incompatible job is refused before opening a
    coordinator; a replacement coordinator may still reconcile old admissions
    only through the private runtime's existing narrow allowance.
    """
    return _native_reply(
        _native(
            "retire_generation",
            workspace,
            job,
            generation,
            operation,
        )
    )
