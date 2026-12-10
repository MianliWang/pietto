"""Public one-shot live relay to an explicitly named local reference sink."""

from __future__ import annotations


from dataclasses import dataclass

from pietto.execution._errors import RequestRejected, failure
from pietto.execution._saved import _native_saved
from pietto.execution._workspace import WorkspaceRef, _native

__all__ = ["RelayCloseHandle", "RelayReply", "relay_live"]


class RelayCloseHandle:
    """One pending relay's retained coordinator; it is never a saved reader."""

    __slots__ = ("_pending", "_closed")

    def __init__(self, pending):
        self._pending, self._closed = pending, False

    @property
    def closed(self):
        return self._closed

    def close(self):
        if self._closed:
            return
        # The extension's cleanup refuses as workspace_failure does (RequestRejected).
        self._pending.close()
        self._closed = True

    def __reduce_ex__(self, protocol):
        raise TypeError("RelayCloseHandle cannot be pickled or copied")


@dataclass(frozen=True, slots=True)
class RelayReply:
    """The current observation of one fresh live relay submission."""

    workspace: str
    operation: object | None
    job: str | None
    generation: str | None
    admission: str | None
    terminal: str | None
    settlement: str | None
    cleanup: RelayCloseHandle | None = None


def _refuse(detail):
    raise RequestRejected(failure("PIE-R1002", detail))


def relay_live(
    workspace: WorkspaceRef,
    query,
    *,
    operation: str,
    route: str,
    access,
    premise,
    sink_root,
    expected_sink_identity: str,
    sink_namespace: str,
    sink_epoch: int,
    sink_retention: str,
    sink_budget_bytes: int,
    sink_busy_seconds: float = 5.0,
    limits=None,
    isolation: str = "stable",
    values: tuple | None = None,
    parameters: dict[str, object] | None = None,
) -> RelayReply:
    """Start one fresh live capture/relay; prior saved results are not inputs.

    ``parameters`` binds a query's declared parameters by name."""
    return _native_saved(
        RelayReply,
        RelayCloseHandle,
        _native(
            "relay_live",
            workspace,
            query,
            operation,
            route,
            access,
            premise,
            sink_root,
            expected_sink_identity,
            sink_namespace,
            sink_epoch,
            sink_retention,
            sink_budget_bytes,
            sink_busy_seconds,
            limits,
            isolation,
            values,
            parameters,
        ),
    )
