"""Public source-free saved-result replay over one fixed checkpoint."""

from __future__ import annotations

from pietto import _native as _extension
from dataclasses import dataclass

from pietto.execution._handle import ResultBatch
from pietto.execution._workspace import (
    OperationReply,
    WorkspaceRef,
    _native,
    _native_reply,
)

__all__ = [
    "SavedBatch",
    "SavedRead",
    "SavedReadEnd",
    "new_consumer_identity",
    "open_saved_read",
    "release_saved_read",
]


def new_consumer_identity() -> str:
    """Allocate a caller-held identity for one saved-result reader."""
    return _extension.new_consumer_identity()


@dataclass(frozen=True, slots=True)
class SavedBatch:
    """One issued saved extent and its existing caller-owned ResultBatch."""

    delivery: str
    generation: str
    start: int
    stop: int
    batch: ResultBatch
    _delivery: object


@dataclass(frozen=True, slots=True)
class SavedReadEnd:
    """Fixed saved-scope exhaustion; it is neither source EOF nor an ACK."""

    terminal: str
    generation: str
    checkpoint: str
    extent: int
    acknowledged: int


class SavedRead:
    """One opaque saved-result reader. Only ``ack`` advances its frontier."""

    def __init__(self, workspace, publisher, session):
        self._workspace, self._publisher, self._replay = workspace, publisher, session
        self._closed = False

    def next(self, rows: int, *, operation: str) -> SavedBatch | SavedReadEnd:
        raise NotImplementedError

    def ack(self, batch: SavedBatch, *, operation: str) -> OperationReply:
        raise NotImplementedError

    def close(self) -> None:
        raise NotImplementedError

    # The extension's class has these; for type checkers only (_native_class copies public functions).
    def __enter__(self) -> SavedRead:
        raise NotImplementedError

    def __exit__(self, kind, error, traceback) -> None:
        raise NotImplementedError


def open_saved_read(
    workspace: WorkspaceRef,
    *,
    job: str,
    generation: str,
    checkpoint: str,
    consumer: str,
    register_operation: str | None = None,
    open_operation: str,
    expected_pin: str,
    accepted_producer: str,
    accepted_compatibility: str,
    values: tuple,
    scope: str = "complete_capture",
    extent: int,
    purpose: str,
    route: str,
    batch_rows: int,
    seconds: int,
    parameters: dict[str, object] | None = None,
) -> SavedRead:
    """Open one source-free R1 reader with caller-held durable operations.

    ``values`` and ``parameters`` restate the saved generation's binding:
    each must equal the saved value with the same type (saved_binding_mismatch); a
    binding that names parameters requires ``parameters``."""

    from pietto.execution import _native_classes

    (reader,) = _native(
        "open_saved_read",
        workspace,
        job,
        generation,
        checkpoint,
        consumer,
        register_operation,
        open_operation,
        expected_pin,
        accepted_producer,
        accepted_compatibility,
        values,
        scope,
        extent,
        purpose,
        route,
        batch_rows,
        seconds,
        parameters,
    )
    _native_classes(SavedRead, ResultBatch)
    return reader


def release_saved_read(
    workspace: WorkspaceRef,
    *,
    job: str,
    generation: str,
    checkpoint: str,
    consumer: str,
    operation: str,
    expected_pin: str,
    accepted_producer: str,
    accepted_compatibility: str,
    values: tuple,
    scope: str = "complete_capture",
    extent: int,
    purpose: str,
    route: str,
    batch_rows: int,
    seconds: int,
    parameters: dict[str, object] | None = None,
) -> OperationReply:
    """Release one registered reader retention after fresh trust acceptance;
    ``values`` and ``parameters`` restate the saved binding as for
    open_saved_read()."""

    return _native_reply(
        _native(
            "release_saved_read",
            workspace,
            job,
            generation,
            checkpoint,
            consumer,
            operation,
            expected_pin,
            accepted_producer,
            accepted_compatibility,
            values,
            scope,
            extent,
            purpose,
            route,
            batch_rows,
            seconds,
            parameters,
        )
    )
