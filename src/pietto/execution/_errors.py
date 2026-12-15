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

from pietto import _native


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

# Category and fixed explanation, shared with native execution.
CODES = _native._execution_error_codes()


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
