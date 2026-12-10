"""Opaque public references to v7 saved-result workspaces."""

from __future__ import annotations

from pietto import _native as _extension

from dataclasses import dataclass
import json
import os

from pietto.execution._errors import Failure, RequestRejected

__all__ = [
    "OperationReply",
    "WorkspaceRef",
    "create_workspace",
    "new_operation",
    "open_workspace",
    "operation_result",
]


@dataclass(frozen=True, slots=True)
class WorkspaceRef:
    """A v7 workspace name and identity, never its SQLite connection."""

    root: str
    identity: str

    def __reduce_ex__(self, protocol):
        raise TypeError("WorkspaceRef cannot be pickled or copied")


@dataclass(frozen=True, slots=True)
class OperationReply:
    """One recorded private step, or the durable result of an earlier call."""

    operation: str
    kind: str
    job: str
    sequence: int
    result: tuple[tuple[str, object], ...]
    observation: str


def _native(name, *arguments):
    """The extension's call (api.execution): its values, or its refusal raised."""
    tag, *values = getattr(_extension, name)(*arguments)
    if tag == "request":
        raise RequestRejected(Failure(*values))
    return values


def _native_reply(fields):
    """The OperationReply of the extension's fields; the result reads as the store's."""
    operation, kind, job, sequence, result, observation = fields
    # The store's `_pairs` of the extension's JSON, which it wrote from a stored
    # row, so it never nests deeper than a stored row may.
    pairs = tuple(
        (k, tuple(v) if type(v) is list else v)
        for k, v in sorted(json.loads(result).items())
    )
    return OperationReply(operation, kind, job, sequence, pairs, observation)


def create_workspace(
    root: str | os.PathLike[str], *, budget_bytes: int
) -> WorkspaceRef:
    """Create exactly one v7 workspace at ``root``.

    The returned reference owns no open file descriptor.  There is no format
    selector, migration, scheduler or deletion operation on this API.
    """
    return WorkspaceRef(*_native("create_workspace", root, budget_bytes))


def open_workspace(
    root: str | os.PathLike[str], *, expected_identity: str
) -> WorkspaceRef:
    """Verify and name an existing v7 workspace without opening a coordinator."""
    return WorkspaceRef(*_native("open_workspace", root, expected_identity))


def new_operation() -> str:
    """Return one caller-held identity for the next durable save step."""
    return _extension.new_operation()


def operation_result(workspace: WorkspaceRef, operation: str) -> OperationReply | None:
    """Read one recorded step.  It never retries or advances a save flow."""
    (fields,) = _native("operation_result", workspace, operation)
    return None if fields is None else _native_reply(fields)
