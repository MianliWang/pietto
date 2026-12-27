"""Public execution: compile a project query, run it explicitly on
PostgreSQL 18.7 through the PostgreSQL rows route and read typed Arrow batches.

    query = compile_query(project, module=..., kind=..., name=...,
                          dialect="postgres", emission_contract=...)
    with execute(query, route="postgres_rows", access=PostgresAccess(...),
                 premise=PostgresDeploymentPremise(schemas=(...))) as result:
        for batch in result:
            ...

export_bundle() turns a compiled query into bytes and three trust records;
load_bundle() loads such bytes only under the records you pass,
execute(..., values=...) binds explicit values to a bind-safe query's slots,
and execute(..., parameters=...) binds a query's declared parameters by name.
A ``duckdb`` query runs in process over the Arrow tables you pass, with
execute(query, route="duckdb_arrow", access=DuckDBArrowInput(name, table),
premise=None), or a tuple of such inputs, one for each ``duckdb.arrow`` key
(relation name) that the query reads (resources=DuckDBArrowResources(...)
raises its memory, input and thread limits), and a ``sqlite`` query over
one SQLite file you name, opened read-only, with execute(query,
route="sqlite_file", access=SQLiteFileInput(path), premise=None).

From 0.2.3 the query, bundle, result and error names, the PostgreSQL and
MySQL access and premise classes and ExecutionLimits are frozen;
DuckDBArrowInput, DuckDBArrowResources, SQLiteFileInput and the saved-result,
relay, job and R2 names stay alpha under the change clauses of docs/execution.md. Importing it
loads no database driver, no PyArrow and no saved-result job module, which
the saved-result calls import when first named; compiling, exporting,
loading and execute() make no connection.

Managed operator compliance: NOT_INDEPENDENTLY_VERIFIED
Native all-definition lifetime exclusion: NOT_DEMONSTRATED / NOT CLAIMED
"""

from typing import TYPE_CHECKING
import importlib

from pietto.execution._access import (
    DuckDBArrowInput,
    DuckDBArrowResources,
    ExecutionLimits,
    MySQLAccess,
    MySQLDeploymentPremise,
    PostgresAccess,
    PostgresDeploymentPremise,
    SQLiteFileInput,
)

if TYPE_CHECKING:
    from pietto.execution._check import (
        CheckReport,
        CheckResult,
        CompiledChecks,
        check,
        compile_checks,
    )
    from pietto.execution._errors import (
        AttemptFailed,
        CompileRejected,
        ExecutionError,
        Failure,
        HandleMisuse,
        RequestRejected,
    )
    from pietto.execution._handle import (
        Outcome,
        ResultBatch,
        ResultHandle,
        RowSecurity,
        UnclosedHandleWarning,
        execute,
    )
    from pietto.execution._query import (
        CompiledQuery,
        QueryBundle,
        compile_query,
        export_bundle,
        load_bundle,
    )
    from pietto.execution._inspection import (
        GenerationObservation,
        JobObservation,
        inspect_job,
    )
    from pietto.execution._publication import (
        PublicationReply,
        publish_saved_generation,
    )
    from pietto.execution._r2 import R2SourceInput, recover, save_recoverable
    from pietto.execution._reference_sink import (
        ReferenceSinkDescriptor,
        create_reference_sink,
    )
    from pietto.execution._relay import RelayCloseHandle, RelayReply, relay_live
    from pietto.execution._retirement import retire_generation
    from pietto.execution._saved import SaveCloseHandle, SaveReply, save
    from pietto.execution._saved_read import (
        SavedBatch,
        SavedRead,
        SavedReadEnd,
        new_consumer_identity,
        open_saved_read,
        release_saved_read,
    )
    from pietto.execution._verified_export import VerifiedExport, verified_export
    from pietto.execution._workspace import (
        OperationReply,
        WorkspaceRef,
        create_workspace,
        new_operation,
        open_workspace,
        operation_result,
    )

# The compile, execution, result and error names stand on the project
# compiler; their owners are imported when one of their names is first read,
# so importing this package loads only the access, input, premise and limit
# classes.
_COMPILER_OWNERS = {
    "CheckReport": "_check",
    "CheckResult": "_check",
    "CompiledChecks": "_check",
    "check": "_check",
    "compile_checks": "_check",
    "AttemptFailed": "_errors",
    "CompileRejected": "_errors",
    "ExecutionError": "_errors",
    "Failure": "_errors",
    "HandleMisuse": "_errors",
    "RequestRejected": "_errors",
    "Outcome": "_handle",
    "ResultBatch": "_handle",
    "ResultHandle": "_handle",
    "RowSecurity": "_handle",
    "UnclosedHandleWarning": "_handle",
    "execute": "_handle",
    "CompiledQuery": "_query",
    "QueryBundle": "_query",
    "compile_query": "_query",
    "export_bundle": "_query",
    "load_bundle": "_query",
}

# The saved-result calls stand on the job subsystem; their owners are imported
# when one of their names is first read, so compiling and direct execution
# never load it.
_SAVED_RESULT_OWNERS = {
    "GenerationObservation": "_inspection",
    "JobObservation": "_inspection",
    "inspect_job": "_inspection",
    "PublicationReply": "_publication",
    "publish_saved_generation": "_publication",
    "R2SourceInput": "_r2",
    "recover": "_r2",
    "save_recoverable": "_r2",
    "ReferenceSinkDescriptor": "_reference_sink",
    "create_reference_sink": "_reference_sink",
    "RelayCloseHandle": "_relay",
    "RelayReply": "_relay",
    "relay_live": "_relay",
    "retire_generation": "_retirement",
    "SaveCloseHandle": "_saved",
    "SaveReply": "_saved",
    "save": "_saved",
    "SavedBatch": "_saved_read",
    "SavedRead": "_saved_read",
    "SavedReadEnd": "_saved_read",
    "new_consumer_identity": "_saved_read",
    "open_saved_read": "_saved_read",
    "release_saved_read": "_saved_read",
    "VerifiedExport": "_verified_export",
    "verified_export": "_verified_export",
    "OperationReply": "_workspace",
    "WorkspaceRef": "_workspace",
    "create_workspace": "_workspace",
    "new_operation": "_workspace",
    "open_workspace": "_workspace",
    "operation_result": "_workspace",
}


# The calls return the extension's objects of these classes, so the names are the extension's
# classes, given the Python classes' documented surface (doc, signatures, dataclass fields)
# once: when the name is first read or an entry first returns an instance (execute,
# open_saved_read, verified_export), whichever comes first; what they do stays the extension's.
_NATIVE_CLASSES = ("ResultBatch", "ResultHandle", "SavedRead", "VerifiedExport")
_DRESSED = set()


def __getattr__(name: str) -> object:
    owner = _COMPILER_OWNERS.get(name) or _SAVED_RESULT_OWNERS.get(name)
    if owner is None:
        raise AttributeError(f"module {__name__!r} has no attribute {name!r}")
    if name in _SAVED_RESULT_OWNERS and owner != "_reference_sink":
        # As 0.2.3's job store: where `fcntl` is absent (Windows), reading these
        # names raises its ModuleNotFoundError (docs/execution.md).
        importlib.import_module("fcntl")
    value = getattr(importlib.import_module(f"{__name__}.{owner}"), name)
    if name in _NATIVE_CLASSES:
        value = _native_class(name, value)
    globals()[name] = value
    return value


def _native_classes(*classes):
    """Dress the extension's twins of the Python `classes` before an entry returns one."""
    for python in classes:
        _native_class(python.__name__, python)


def _native_class(name, python):
    from pietto import _native

    native = getattr(_native, name)
    if name in _DRESSED:
        return native
    _DRESSED.add(name)
    import inspect

    native.__doc__ = python.__doc__
    native.__signature__ = inspect.signature(python)
    for key, member in vars(python).items():
        if key in ("__dataclass_fields__", "__dataclass_params__", "__match_args__"):
            setattr(native, key, member)
        elif not key.startswith("_") and inspect.isfunction(member):
            setattr(native, key, _routine(getattr(native, key), member))
    return native


def _routine(method, python):
    """`method` under the signature and doc of the Python class's `python`."""
    import functools

    def routine(*arguments, **keywords):
        return method(*arguments, **keywords)

    return functools.update_wrapper(routine, python)


def __dir__() -> list[str]:
    return sorted({*globals(), *_COMPILER_OWNERS, *_SAVED_RESULT_OWNERS})


__all__ = [
    "AttemptFailed",
    "CheckReport",
    "CheckResult",
    "CompileRejected",
    "CompiledChecks",
    "CompiledQuery",
    "DuckDBArrowInput",
    "DuckDBArrowResources",
    "ExecutionError",
    "ExecutionLimits",
    "Failure",
    "GenerationObservation",
    "HandleMisuse",
    "JobObservation",
    "MySQLAccess",
    "MySQLDeploymentPremise",
    "OperationReply",
    "Outcome",
    "PostgresAccess",
    "PostgresDeploymentPremise",
    "PublicationReply",
    "QueryBundle",
    "R2SourceInput",
    "ReferenceSinkDescriptor",
    "RelayCloseHandle",
    "RelayReply",
    "RequestRejected",
    "ResultBatch",
    "ResultHandle",
    "RowSecurity",
    "SQLiteFileInput",
    "SaveCloseHandle",
    "SaveReply",
    "SavedBatch",
    "SavedRead",
    "SavedReadEnd",
    "UnclosedHandleWarning",
    "VerifiedExport",
    "WorkspaceRef",
    "check",
    "compile_checks",
    "compile_query",
    "create_reference_sink",
    "create_workspace",
    "execute",
    "export_bundle",
    "inspect_job",
    "load_bundle",
    "new_consumer_identity",
    "new_operation",
    "open_saved_read",
    "open_workspace",
    "operation_result",
    "publish_saved_generation",
    "recover",
    "relay_live",
    "release_saved_read",
    "retire_generation",
    "save",
    "save_recoverable",
    "verified_export",
]
