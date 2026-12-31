"""execute(): one explicit attempt on the selected rows route, its result
handle, its batches and its terminal outcome."""

from __future__ import annotations

from pietto import _native as _extension
from pietto.execution import _native_classes

from dataclasses import dataclass
import warnings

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
from pietto.execution._errors import (
    Failure,
    failure,
)

# Two lines, so that the lines below keep their numbers (the
# UnclosedHandleWarning of the Python path names its line).
from pietto.execution._query import CompiledQuery

__all__ = [
    "Outcome",
    "ResultBatch",
    "ResultHandle",
    "RowSecurity",
    "UnclosedHandleWarning",
    "execute",
]

ROUTES = ("postgres_rows", "postgres_adbc", "mysql_rows", "duckdb_arrow", "sqlite_file")


@dataclass(frozen=True, slots=True)
class RowSecurity:
    """Whose rows a PostgreSQL attempt saw of one relation.

    ``relation`` is a table with row security, or a view that tests
    ``current_user`` itself. ``role`` is the connection's role.
    ``policies_of`` is the role whose policies the server applies to the table:
    the same one, or the owner of the view through which the query reads it; it
    is None for a view that tests ``current_user``. ``active`` is False where
    that role reads past the policies, as the table's owner, a superuser and a
    role with BYPASSRLS do.
    """

    relation: tuple[str, str]
    role: str
    policies_of: str | None
    active: bool


@dataclass(frozen=True, slots=True)
class Outcome:
    """A snapshot of one attempt's terminal state.

    ``end`` is NOT_STARTED, OPEN, COMPLETE (read to the end and committed),
    STOPPED_EARLY (closed before the end), CANCELLED (manual cancellation won),
    DEADLINE, FAILED or, in an
    UnclosedHandleWarning only, DROPPED. ``source``, ``transaction``,
    ``delivery`` and ``cleanup`` are the owner's layered states; the
    transaction is COMMIT_ACK or ROLLBACK_ACK only after the server
    acknowledged it, and UNKNOWN stays UNKNOWN. ``remote_source_use_end`` is
    TRANSACTION_ACK only then, otherwise REMOTE_QUIESCENCE_UNCONFIRMED.
    ``primary`` is the failure that ended the attempt and ``cleanup_failures``
    the cleanup steps that failed after it. ``resources`` holds the limits
    that a ``duckdb_arrow`` attempt runs under, each field set, and is None on
    the other routes. ``notes`` holds a word for each thing that a reader of
    the rows should know of how the attempt went, and is empty else:
    ``second_run_with_big_tables``, of a ``mysql_rows`` attempt whose rows are
    those of the moment of its second run (``ExecutionLimits.second_run``).
    ``row_security`` says whose rows a PostgreSQL attempt saw: one RowSecurity for
    each relation whose rows depend on the role, and each role that reads it.
    Once the attempt is closed, its outcome no longer changes.
    """

    attempt: str
    route: str
    end: str
    source: str
    transaction: str
    delivery: str
    cleanup: str
    remote_source_use_end: str
    rows: int
    batches: int
    bytes: int
    deadline_expired: bool
    cancel_requested: bool
    cancel_sent: bool
    cancel_observed: bool
    primary: Failure | None
    cleanup_failures: tuple[Failure, ...]
    premise_compliance: str = "NOT_INDEPENDENTLY_VERIFIED"
    native_definition_lifetime_exclusion: str = "NOT_DEMONSTRATED"
    resources: DuckDBArrowResources | None = None
    notes: tuple[str, ...] = ()
    row_security: tuple[RowSecurity, ...] = ()


class UnclosedHandleWarning(ResourceWarning):
    """PIE-R5002: an open result handle was garbage-collected, or was still
    open at interpreter exit. ``outcome`` is its snapshot with ``end``
    DROPPED. Pietto does no I/O for it: the server session and its read-only
    transaction stay open until the attempt's resources are garbage-collected
    after its deadline timer ran, or until the process exits; the deadline
    only cancels a statement that is still running. Python hides
    ResourceWarning by default (``-W default::ResourceWarning`` shows it)."""

    def __init__(self, outcome):
        if not isinstance(outcome, Outcome):
            # pytest-xdist builds a warning again from its args, which hold the text, and
            # shows the text itself where that is a TypeError.
            raise TypeError("an UnclosedHandleWarning is built from an Outcome")
        notice = failure("PIE-R5002")
        super().__init__(str(notice) + " (attempt=" + outcome.attempt + ")")
        self.code = notice.code
        self.outcome = outcome

    def __reduce__(self) -> tuple[object, ...]:
        return type(self), (self.outcome,), self.__dict__


# The extension warns from _dropped's code: its file, the line of its warnings.warn and its
# module globals (pietto-native's Dropped); it never calls it, so _outcome is only its name.
# fmt: off
def _outcome(*arguments, **keywords): ...
































































def _dropped(owner, route):
    # A garbage-collection callback: no I/O and no lock, only a snapshot.
    warnings.warn(UnclosedHandleWarning(_outcome(owner, route, None, dropped=True)))
# fmt: on


class ResultBatch:
    """One checked batch of result rows, owned by the caller.

    Export it through the Arrow PyCapsule interface, for example with
    ``pyarrow.record_batch(batch)``; the imported Arrow batch shares its
    buffers and stays valid after the batch is closed. Close it (or use it as
    a context manager) when done.
    """

    def __init__(self, *arguments, **keywords):
        raise TypeError("ResultBatch objects are returned by a ResultHandle")

    # The extension's class has these; for type checkers only (_native_class copies public functions).
    @property
    def num_rows(self) -> int:
        raise NotImplementedError

    @property
    def closed(self) -> bool:
        raise NotImplementedError

    def __arrow_c_schema__(self) -> object:
        raise NotImplementedError

    def __arrow_c_array__(self, requested_schema=None) -> tuple[object, object]:
        raise NotImplementedError

    def __enter__(self) -> ResultBatch:
        raise NotImplementedError

    def __exit__(self, kind, error, traceback) -> None:
        raise NotImplementedError

    def close(self) -> None:
        raise NotImplementedError


class ResultHandle:
    """One attempt of one compiled query on one route; execute() creates it
    unopened. Use it as a context manager (``with``) or iterate it: entering,
    or the first ``next()``, connects; each ``next()`` returns a ResultBatch;
    the end of the result commits and closes. close() before the end stops
    early and rolls back. ``pyarrow.schema(handle)`` returns the schema of its
    batches without opening or consuming the attempt. Use it from one thread;
    ``cancel()`` is the sole operation a controller thread may call while
    another thread consumes the handle.
    """

    def __init__(self, *arguments, **keywords):
        raise TypeError("ResultHandle objects are created by execute()")

    # The extension's class has these; for type checkers only (_native_class copies public functions).
    @property
    def attempt(self) -> str:
        raise NotImplementedError

    @property
    def route(self) -> str:
        raise NotImplementedError

    @property
    def closed(self) -> bool:
        raise NotImplementedError

    @property
    def outcome(self) -> Outcome:
        raise NotImplementedError

    def __arrow_c_schema__(self) -> object:
        raise NotImplementedError

    def __enter__(self) -> ResultHandle:
        raise NotImplementedError

    def __iter__(self) -> ResultHandle:
        raise NotImplementedError

    def __next__(self) -> ResultBatch:
        raise NotImplementedError

    def __exit__(self, kind, error, traceback) -> None:
        raise NotImplementedError

    def close(self) -> None:
        """Close the attempt; idempotent. Before the end this stops early."""
        raise NotImplementedError

    def cancel(self) -> None:
        """Request cancellation; the sole cross-thread handle operation.

        It returns ``None``. Its settled requested/sent/observed facts and
        terminal winner are in ``outcome``; a late request selects no other terminal.
        """
        raise NotImplementedError


def execute(
    query: CompiledQuery,
    *,
    route: str,
    access: PostgresAccess
    | MySQLAccess
    | DuckDBArrowInput
    | tuple[DuckDBArrowInput, ...]
    | SQLiteFileInput,
    premise: PostgresDeploymentPremise | MySQLDeploymentPremise | None,
    limits: ExecutionLimits = ExecutionLimits(),
    isolation: str = "stable",
    values: tuple | None = None,
    parameters: dict[str, object] | None = None,
    resources: DuckDBArrowResources | None = None,
) -> ResultHandle:
    """Prepare one attempt of ``query`` and return its unopened ResultHandle.

    ``route``, ``access`` and ``premise`` have no default; ``None`` is refused
    (PIE-R1001), except that ``premise`` is None on ``duckdb_arrow`` and
    ``sqlite_file``.
    ``route`` must fit the query's selected dialect. ``isolation`` is
    ``stable`` (REPEATABLE READ READ ONLY on the PostgreSQL and MySQL routes)
    or ``serializable``. ``values`` is None, which binds the values the query
    was compiled with, or a tuple with exactly one value of its slot's exact
    type for each of ``query.slots``; nothing is converted, but a ``Decimal``
    slot takes an int too, and only a number that its type holds exactly.
    ``parameters``
    gives the query's declared parameters (``query.parameters``) by name: a
    dict with exactly one entry for each, whose value has the parameter's
    exact type, or is None for a nullable parameter; nothing is converted.
    None is an empty dict. ``resources`` is None or, on ``duckdb_arrow`` only,
    a DuckDBArrowResources that changes what the attempt may use. Every request
    check runs here, before any connection: first query, route, access,
    premise and limits are given and of the right type and isolation is
    given, in that order, with the route's availability for the query
    checked right after its type (PIE-R1003), and ``resources`` after limits;
    then ``values`` is None or a
    tuple and ``parameters`` is None or a dict with string keys
    (PIE-R1002); then the query is bound afresh to the values and
    parameters (PIE-R1006, PIE-R1004) and the installed code identity is
    read again (PIE-R1005); then, on the PostgreSQL and MySQL routes, a
    result wider than one batch is refused (PIE-R1004 LIMIT), then the
    values of premise, access, isolation (its type included) and limits, in
    that order. The first failure is raised as RequestRejected. The driver
    and environment are checked when the attempt opens. Each call is a new
    attempt.

    On ``route="duckdb_arrow"`` (a ``duckdb`` query), ``access`` is a
    DuckDBArrowInput or a tuple of them and ``premise`` is None (another
    value is PIE-R1002), since the route takes no deployment premise, and
    ``isolation`` is exactly ``stable``, the owned capture snapshot. After
    the binding and code identity checks (PIE-R1006, PIE-R1004, PIE-R1005),
    these checks take the place of the premise, access, isolation and
    limits values, in this order: each input's name is a non-empty string
    and its table a ``pyarrow.Table`` already loaded, the names are distinct
    and are exactly the contract's ``relation.name`` values that the query
    reads, then isolation, limits and resources; then the loaded PyArrow is
    the pinned distribution (PIE-R2001 when it is not installed, otherwise
    PIE-R2002, raised here as RequestRejected), and each table's selected
    columns are admitted and copied (PIE-R1002 ``source_*``, ``capture_*``),
    1 GiB of them unless ``resources`` raises the limit. The handle
    is returned only after those copies exist. The pinned duckdb and the
    session are checked when the attempt opens.

    On ``route="sqlite_file"`` (a ``sqlite`` query), ``access`` is a
    SQLiteFileInput and ``premise`` is None (another value is PIE-R1002),
    and ``isolation`` is exactly ``stable``, the attempt's one read
    transaction. A ``Text`` parameter holding NUL is PIE-R1006. After the
    binding and code identity checks, these checks take the place of the
    premise, access, isolation and limits values, in this order: the path
    is a non-empty ``str`` or ``os.PathLike`` without NUL (PIE-R1002
    access_not_admitted), then isolation and limits; then the platform is
    Linux x86-64 and the linked SQLite is the qualified build (PIE-R2002
    engine_build_mismatch, raised here as RequestRejected). No file is opened here;
    the pinned PyArrow, the file and its source are checked when the
    attempt opens (docs/spec/sqlite-project-v1.md, "Execution").
    """
    # Imported here, not at the top, so that the lines above keep their numbers (the
    # UnclosedHandleWarning of the Python path names its line).

    from typing import cast

    from pietto.execution._query import _native_result

    (handle,) = _native_result(
        _extension.execute(
            query,
            route,
            access,
            premise,
            limits,
            isolation,
            values,
            parameters,
            resources,
        )
    )
    _native_classes(ResultHandle, ResultBatch)
    # _native_result raises on refusals and leaves only the success payload.
    return cast(ResultHandle, handle)
