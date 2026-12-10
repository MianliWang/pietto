"""The public ordinary saved-result entry.  Advanced reads stay elsewhere."""

from __future__ import annotations

from dataclasses import dataclass
from typing import Any

from pietto.execution._access import (
    ExecutionLimits,
    MySQLAccess,
    MySQLDeploymentPremise,
    PostgresAccess,
    PostgresDeploymentPremise,
)
from pietto.execution._errors import RequestRejected, failure
from pietto.execution._query import CompiledQuery
from pietto.execution._workspace import (
    OperationReply,
    WorkspaceRef,
    _native,
    _native_reply,
)

__all__ = ["SaveCloseHandle", "SaveReply", "save"]


class SaveCloseHandle:
    """The only public control for an ADBC cleanup that remains unobserved."""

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
        raise TypeError("SaveCloseHandle cannot be pickled or copied")


@dataclass(frozen=True, slots=True)
class SaveReply:
    """The factual terminal observation of one ordinary capture flow."""

    workspace: str
    operation: OperationReply | None
    job: str | None
    generation: str | None
    admission: str | None
    terminal: str
    settlement: str | None
    cleanup: SaveCloseHandle | None = None


def _native_saved(reply, handle, fields):
    """A SaveReply or RelayReply of the extension's fields, its cleanup around the
    extension's pending close."""
    workspace, operation, job, generation, admission, terminal, settlement, cleanup = (
        fields
    )
    return reply(
        workspace,
        None if operation is None else _native_reply(operation),
        job,
        generation,
        admission,
        terminal,
        settlement,
        None if cleanup is None else handle(cleanup),
    )


def _refuse(code, detail):
    raise RequestRejected(failure(code, detail))


def _values(query: Any, values: Any) -> Any:
    if values is None:
        return tuple(
            slot.original.site.position.literal.value for slot in query._template.slots
        )
    return values


def _parameters(parameters: Any) -> dict | None:
    """A private copy of a caller's ``parameters``: None or a dict with string
    keys (PIE-R1002 otherwise); names and values are checked by binding."""
    if parameters is None:
        return None
    if type(parameters) is not dict or any(type(k) is not str for k in parameters):
        _refuse("PIE-R1002", "PUBLIC_PARAMETERS_TYPE")
    return dict(parameters)


def save(
    workspace: WorkspaceRef,
    query: CompiledQuery,
    *,
    operation: str,
    route: str,
    access: PostgresAccess | MySQLAccess,
    premise: PostgresDeploymentPremise | MySQLDeploymentPremise,
    limits: ExecutionLimits = ExecutionLimits(),
    isolation: str = "stable",
    values: tuple | None = None,
    job: str | None = None,
    parameters: dict[str, object] | None = None,
) -> SaveReply:
    """Save one ordinary query result; the supplied operation is never retried.

    It runs a fresh source attempt through private runtime admission and records
    its own attempt/capture/checkpoint lifecycle.  A replayed caller operation
    only reports its recorded first step, because later steps may be unknown.
    ``parameters`` binds a query's declared parameters by name, as for
    execute(); the job records their values with the slot values.
    """
    return _native_saved(
        SaveReply,
        SaveCloseHandle,
        _native(
            "save",
            workspace,
            query,
            operation,
            route,
            access,
            premise,
            limits,
            isolation,
            values,
            job,
            parameters,
        ),
    )


def operation_result(workspace: WorkspaceRef, operation: str) -> OperationReply | None:
    from pietto.execution._workspace import operation_result as lookup

    return lookup(workspace, operation)
