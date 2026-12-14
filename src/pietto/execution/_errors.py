"""PIE-R codes and the errors of the public execution alpha.

Error text is built only from fixed vocabulary: the code, its category and
explanation, the private category word, the phase, the server's SQLSTATE and
the exception class name. No driver message, SQL, value or access field
enters it, and a public error is raised outside the handler of the private
exception it classifies, so neither ``__cause__`` nor ``__context__`` links one.
"""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import TYPE_CHECKING


if TYPE_CHECKING:
    from pietto.execution._handle import Outcome

__all__ = [
    "AttemptFailed",
    "CompileRejected",
    "ExecutionError",
    "Failure",
    "HandleMisuse",
    "RequestRejected",
]

# Every public code: (category, fixed explanation). docs/spec/diagnostics.md
# documents exactly these codes.
CODES = {
    "PIE-R1001": (
        "INPUT_MISSING",
        "a required argument is None; Pietto never substitutes a default for it",
    ),
    "PIE-R1002": (
        "INPUT_INVALID",
        "an input has the wrong type or an unsupported value",
    ),
    "PIE-R1003": (
        "ROUTE_REFUSED",
        "the route is not available in this alpha or does not fit the compiled query",
    ),
    "PIE-R1004": (
        "QUERY_NOT_EXECUTABLE",
        "the verified query cannot be prepared for execution",
    ),
    "PIE-R1005": (
        "CODE_IDENTITY",
        "the installed Pietto or ANTLR runtime code is not the code the query was"
        " compiled or accepted for, or its identity cannot be established",
    ),
    "PIE-R1006": (
        "VALUE_REFUSED",
        "the values do not fit the query's slots: their number differs, or a"
        " value's exact type or range is not its slot's",
    ),
    "PIE-R1007": (
        "BUNDLE_CONTENT",
        "the bundle bytes are not the bytes the expected pin names",
    ),
    "PIE-R1008": (
        "BUNDLE_NOT_ACCEPTED",
        "the bundle bytes are malformed, fail verification, or name a producer or"
        " compatibility other than the accepted ones",
    ),
    "PIE-R1009": (
        "WORKSPACE_REFUSED",
        "the saved-result workspace is absent, invalid, unqualified or not v7",
    ),
    "PIE-R1010": (
        "OPERATION_REFUSED",
        "the caller operation identity is invalid or conflicts with a recorded step",
    ),
    "PIE-R1999": (
        "REQUEST_UNCLASSIFIED",
        "the request was refused for a reason this alpha does not classify yet",
    ),
    "PIE-R2001": (
        "DEPENDENCY_MISSING",
        "a pinned dependency of the route is not installed;"
        " install the selected route's documented extra",
    ),
    "PIE-R2002": (
        "DRIVER_PROFILE",
        "the importable driver or PyArrow is not the route's pinned distribution,"
        " version and selected binary implementation, or is a copy from another"
        " location; or the driver or PyArrow cannot be loaded",
    ),
    "PIE-R2003": (
        "AMBIENT_ENVIRONMENT",
        "a refused route environment variable is set; unset it for this process",
    ),
    "PIE-R2004": (
        "CONNECTION_FAILED",
        "the selected route's connection, TLS profile or authentication failed;"
        " PostgreSQL requires TCP SCRAM-SHA-256, a password encrypted with"
        " password_encryption='scram-sha-256', a first matching pg_hba.conf"
        " scram-sha-256 line and, with a ca_file, a server certificate that this"
        " CA verifies for the host; MySQL requires caching_sha2_password, TLS"
        " and a caller CA that verifies server identity",
    ),
    "PIE-R2005": (
        "TARGET_VERSION",
        "the server is not the selected route's pinned version (PostgreSQL 18.6"
        " or MySQL 8.4.12)",
    ),
    "PIE-R2006": (
        "SESSION_CONTEXT",
        "the session or its read-only transaction does not have the required settings",
    ),
    "PIE-R2007": (
        "SOURCE_QUALIFICATION",
        "a source relation does not qualify under the declared deployment premise",
    ),
    "PIE-R3001": ("DEADLINE", "the attempt reached its deadline (limits.seconds)"),
    "PIE-R3002": (
        "STATEMENT_TIMEOUT",
        "the server canceled a statement at the 10 second statement limit",
    ),
    "PIE-R3003": (
        "SERVER_ERROR",
        "the server or the open connection reported an error",
    ),
    "PIE-R3004": (
        "RESOURCE_LIMIT",
        "a row or byte limit would be exceeded; the whole batch was refused,"
        " not truncated",
    ),
    "PIE-R3005": (
        "RESULT_CHECK",
        "returned metadata or values do not match the result contract",
    ),
    "PIE-R3006": (
        "FINALIZATION",
        "the attempt could not commit or clean up at its end",
    ),
    "PIE-R3007": ("CONSUMER_ERROR", "the caller's code raised inside the with block"),
    "PIE-R3008": (
        "INTERRUPTED",
        "a BaseException that is not an Exception, such as KeyboardInterrupt,"
        " ended the attempt",
    ),
    "PIE-R3009": ("CANCELLED", "the caller cancelled the attempt before it completed"),
    "PIE-R3999": (
        "ATTEMPT_UNCLASSIFIED",
        "the attempt failed for a reason this alpha does not classify yet",
    ),
    "PIE-R4001": (
        "HANDLE_REUSED",
        "a result handle runs one attempt once; call execute() again for another",
    ),
    "PIE-R4002": ("BATCH_CLOSED", "the batch is closed"),
    "PIE-R4003": ("BATCH_TRANSFER", "the batch cannot be exported as requested"),
    "PIE-R4004": (
        "SCHEMA_EXPORT",
        "the result schema cannot be exported: PyArrow is missing, is not the"
        " pinned distribution or cannot be loaded, or the schema cannot be built;"
        " the attempt is unchanged",
    ),
    "PIE-R5001": ("CLEANUP_FAILED", "a cleanup step failed"),
    "PIE-R5002": (
        "DROPPED_UNCLOSED",
        "an open result handle was garbage-collected, or was still open at"
        " interpreter exit, without close(); use it as a context manager",
    ),
}


@dataclass(frozen=True, slots=True)
class Failure:
    """One classified failure. ``code`` is the PIE-R code and ``category`` its
    name; code against these. ``detail`` is the private category word, which
    may change between alpha releases. ``phase`` names where it happened,
    ``sqlstate`` is the server's SQLSTATE and ``cause`` the exception class.

    On a duplicate found by ``verify_keys``, ``relation`` is the physical
    (namespace, relation name) pair and ``key_fields`` lists the column names
    in scan order. The error text omits these identifiers. Both attributes
    are None for other failures.
    """

    code: str
    category: str
    detail: str | None = None
    phase: str | None = None
    sqlstate: str | None = None
    cause: str | None = None
    relation: tuple[str, str] | None = field(default=None, kw_only=True, repr=False)
    key_fields: tuple[str, ...] | None = field(default=None, kw_only=True, repr=False)

    def __str__(self) -> str:
        context = ", ".join(
            name + "=" + value
            for name, value in (
                ("detail", self.detail),
                ("phase", self.phase),
                ("sqlstate", self.sqlstate),
                ("cause", self.cause),
            )
            if value is not None
        )
        text = self.code + " " + self.category + ": " + CODES[self.code][1]
        return text + (" (" + context + ")" if context else "")


def failure(
    code: str,
    detail: str | None = None,
    *,
    phase: str | None = None,
    sqlstate: str | None = None,
    cause: str | None = None,
) -> Failure:
    return Failure(code, CODES[code][0], detail, phase, sqlstate, cause)


class ExecutionError(Exception):
    """Base of the PIE-R errors: ``failure`` classifies it, ``attempt`` and
    ``outcome`` describe the attempt it ended, if there was one."""

    def __init__(
        self,
        failure: Failure,
        *,
        attempt: str | None = None,
        outcome: Outcome | None = None,
    ):
        super().__init__(str(failure))
        self.failure = failure
        self.attempt = attempt
        self.outcome = outcome

    @property
    def code(self) -> str:
        return self.failure.code

    @property
    def category(self) -> str:
        return self.failure.category

    @property
    def detail(self) -> str | None:
        return self.failure.detail


class RequestRejected(ExecutionError):
    """PIE-R1xxx: refused before any connection; there is no attempt. The
    environment and dependency checks that execute() runs itself raise their
    PIE-R2xxx code here too: PIE-R2003 on ``mysql_rows`` and
    ``postgres_adbc``, PIE-R2001 and PIE-R2002 of the loaded PyArrow on
    ``duckdb_arrow``, and PIE-R2002 of the SQLite build on ``sqlite_file``."""


class AttemptFailed(ExecutionError):
    """PIE-R2xxx and PIE-R3xxx once an attempt opens: the attempt failed and
    is closed; ``outcome`` is its final state."""


class HandleMisuse(ExecutionError):
    """PIE-R4xxx: a handle or batch was used against its lifecycle; the
    attempt's state is unchanged."""


class CompileRejected(Exception):
    """compile_query refused the project input. ``status`` is INPUT_REJECTED
    or BLOCKED and ``emission`` is the ``pietto.sql-emission.v1`` failure
    document, byte for byte what ``pietto emit-sql --project ... --format json``
    prints for the same input; str() is that command's ``--format text`` report.
    """

    def __init__(self, status: str, emission: bytes, text: str):
        super().__init__(text)
        self.status = status
        self.emission = emission
