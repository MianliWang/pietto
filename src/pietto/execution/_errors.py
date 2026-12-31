"""PIE-R codes and the errors of the public execution alpha.

Error text is built only from fixed vocabulary, the code, its category and
explanation, the public detail word, the phase, the server's SQLSTATE and
the exception class name, and from the names of the relation, the columns,
their types and the data rule at fault. Of a view, and of row security on PostgreSQL, it also names the
function, the policy and the roles: the owner of a view, and the role that the connection has. No driver
message, SQL, value or other access field enters it, and a public error is raised outside the handler of
the private exception it classifies, so neither ``__cause__`` nor ``__context__`` links one.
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
    name; code against these. ``detail`` names the rule or the cause by a word
    of the table "Detail words" (docs/spec/diagnostics.md), which may change
    between alpha releases. ``phase`` names where it happened,
    ``sqlstate`` is the server's SQLSTATE and ``cause`` the exception class.

    When one relation of the data is not as the query relies on it, ``relation``
    is the physical (namespace, relation name) pair, and ``field`` is the column
    at fault or ``key_fields`` the columns of the key, in the key's order.
    ``count`` is how many rows hold NULL there, or on ``sqlite_file`` a value
    that the field does not read, or how many key values more than one row has,
    when the data was read. ``found_type`` is the type of a column that has
    another one than the contract states, ``expected_type``, which is None where
    no contract can state the type; on ``sqlite_file`` the two also name the
    types of such a value and of the field. ``function`` is the function or the
    operator that a view or a row security policy calls, or what it reads that
    is no table of yours, and that the route does not admit. On a
    ``PIE-R3005`` that a value causes, ``field`` is the label of its result
    column. The attributes are None for other failures; the error text gives
    those that are not, and never a value of the data.

    On a failure of check(), ``rule`` is the name of the data rule that was
    running and ``rule_kind`` its kind, else None.

    ``explanation`` is what the error text says of this failure in place of
    the fixed explanation of its code, else None: of a value that its
    ``Decimal`` slot does not hold, the slot's type and the digits it needs;
    of a view, a generated column or a type, why the route does not read it.
    """

    code: str
    category: str
    detail: str | None = None
    phase: str | None = None
    sqlstate: str | None = None
    cause: str | None = None
    relation: tuple[str, str] | None = field(default=None, kw_only=True, repr=False)
    key_fields: tuple[str, ...] | None = field(default=None, kw_only=True, repr=False)
    count: int | None = field(default=None, kw_only=True, repr=False)
    found_type: str | None = field(default=None, kw_only=True, repr=False)
    expected_type: str | None = field(default=None, kw_only=True, repr=False)
    function: str | None = field(default=None, kw_only=True, repr=False)
    rule: str | None = field(default=None, kw_only=True, repr=False)
    rule_kind: str | None = field(default=None, kw_only=True, repr=False)
    explanation: str | None = field(default=None, kw_only=True, repr=False)
    # Last: below it, `field` in this class body is this attribute.
    field: str | None = field(default=None, kw_only=True, repr=False)

    def __str__(self) -> str:
        return _native._execution_failure_text(
            self.code,
            self.category,
            self.detail,
            self.phase,
            self.sqlstate,
            self.cause,
            (
                self.relation,
                self.field,
                self.key_fields,
                self.count,
                self.found_type,
                self.expected_type,
                self.function,
                self.rule,
            ),
            self.explanation,
        )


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

    def __reduce__(self) -> tuple[object, ...]:
        # An exception is copied and unpickled from its args, which hold the text alone.
        return type(self), (self.status, self.emission, str(self)), self.__dict__
