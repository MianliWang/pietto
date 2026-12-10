"""D69.10 bounded, read-only verified export of one fixed saved snapshot."""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import TYPE_CHECKING, Any

from pietto.execution._workspace import WorkspaceRef, _native

if TYPE_CHECKING:
    from pietto.execution._handle import ResultBatch

__all__ = ["VerifiedExport", "verified_export"]


@dataclass(frozen=True, slots=True)
class VerifiedExport:
    """One process-local fixed snapshot reader; exhaustion is local scope only."""

    # The extension's class takes these fields (its signature and match args) from here.
    _workspace: Any
    _acceptance: Any
    _reader: Any
    _position: int = 0
    _member: int = 0
    _offset: int = 0
    _closed: bool = False
    _held: Any = field(default=None, repr=False, compare=False)

    # The extension's class has these; for type checkers only (_native_class copies public functions).
    def __iter__(self) -> VerifiedExport:
        raise NotImplementedError

    def __next__(self) -> ResultBatch:
        raise NotImplementedError

    def __enter__(self) -> VerifiedExport:
        raise NotImplementedError

    def __exit__(self, kind, error, traceback) -> None:
        raise NotImplementedError

    def close(self) -> None:
        raise NotImplementedError


def verified_export(
    workspace: WorkspaceRef,
    *,
    job: str,
    generation: str,
    checkpoint: str,
    scope: str,
    extent: int,
    purpose: str,
    route: str,
    values: tuple,
    expected_pin: str,
    accepted_producer: str,
    accepted_compatibility: str,
    seconds: int,
    batch_rows: int,
    parameters: dict[str, object] | None = None,
) -> VerifiedExport:
    """Open no coordinator and write no row while verifying one fixed snapshot.

    ``values`` and ``parameters`` restate the saved binding as for
    open_saved_read()."""

    from pietto.execution import _native_classes
    from pietto.execution._handle import ResultBatch

    (export,) = _native(
        "verified_export",
        workspace,
        job,
        generation,
        checkpoint,
        scope,
        extent,
        purpose,
        route,
        values,
        expected_pin,
        accepted_producer,
        accepted_compatibility,
        seconds,
        batch_rows,
        parameters,
    )
    _native_classes(VerifiedExport, ResultBatch)
    return export
