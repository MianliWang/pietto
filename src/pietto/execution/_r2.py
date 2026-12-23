"""Explicit live-only same-source R2 entrypoints."""

from __future__ import annotations


from pietto.execution._access import R2SourceInput
from pietto.execution._saved import (
    SaveCloseHandle,
    SaveReply,
    _native_saved,
)
from pietto.execution._workspace import WorkspaceRef, _native

__all__ = ["R2SourceInput", "recover", "save_recoverable"]


def _native_r2(name, *arguments):
    """The extension's save_recoverable or recover: its SaveReply, or its refusal raised."""
    return _native_saved(SaveReply, SaveCloseHandle, _native(name, *arguments))


def save_recoverable(
    workspace: WorkspaceRef,
    query,
    *,
    source_requirements: tuple[R2SourceInput, ...],
    operation: str,
    route: str,
    access,
    premise,
    limits,
    isolation: str = "stable",
    values: tuple | None = None,
    job: str | None = None,
    parameters: dict[str, object] | None = None,
) -> SaveReply:
    """Create an R2 generation by recording explicit retention before progress.

    ``parameters`` binds a query's declared parameters by name; a new
    generation may use new values."""
    return _native_r2(
        "save_recoverable",
        workspace,
        query,
        source_requirements,
        operation,
        route,
        access,
        premise,
        limits,
        isolation,
        values,
        job,
        parameters,
    )


def recover(
    workspace: WorkspaceRef,
    *,
    job: str,
    generation: str,
    checkpoint: str | None,
    query,
    source_requirements: tuple[R2SourceInput, ...],
    operation: str,
    route: str,
    access,
    premise,
    limits,
    expected_pin: str,
    accepted_producer: str,
    accepted_compatibility: str,
    purpose: str,
    seconds: int,
    isolation: str = "stable",
    values: tuple | None = None,
    parameters: dict[str, object] | None = None,
) -> SaveReply:
    """Make one new R2 attempt; an existing operation never reruns its source.

    ``values`` and ``parameters`` restate the saved generation's binding:
    each must equal the saved value with the same type (saved_binding_mismatch)."""
    return _native_r2(
        "recover",
        workspace,
        job,
        generation,
        checkpoint,
        query,
        source_requirements,
        operation,
        route,
        access,
        premise,
        limits,
        expected_pin,
        accepted_producer,
        accepted_compatibility,
        purpose,
        seconds,
        isolation,
        values,
        parameters,
    )
