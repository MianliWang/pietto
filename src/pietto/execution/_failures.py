"""The classification of private refusals into the PIE-R failures of the
public execution alpha (`pietto.execution._errors`).

Only fixed vocabulary is read: the category word of a private owner's
refusal, the server's SQLSTATE and the exception class; never a driver
message, SQL, value or access field."""

from __future__ import annotations

import re

from pietto._project import project_duckdb_sql as duckdb_sql
from pietto._project import project_execution as ex
from pietto._project.project_compiled_schema import CompiledError
from pietto._project.project_execution_source import SourceAdmissionError
from pietto._project.project_execution_template import BindingError
from pietto._project.project_guard_preparation import GuardPreparationError
from pietto._project.project_mysql_view_source import ViewSourceError
from pietto._project.project_result_contract import ResultError
from pietto._project.project_scalar_meaning import ScalarMeaningError
from pietto.execution._errors import failure

__all__: tuple[str, ...] = ()

# Private owner refusals carry exactly one upper-case category word.
_OWNER_ERRORS = (
    ex.ExecutionError,
    BindingError,
    CompiledError,
    GuardPreparationError,
    ResultError,
    ScalarMeaningError,
    SourceAdmissionError,
    ViewSourceError,
    ValueError,
    TimeoutError,
)
# Refusals of the compiled query itself while an attempt is prepared.
_QUERY_ERRORS = (
    BindingError,
    CompiledError,
    GuardPreparationError,
    ResultError,
    ScalarMeaningError,
    SourceAdmissionError,
    ValueError,
)
# The error each checked DuckDB `Float` operation raises, by its
# exception class and arguments, and the detail word it becomes; a batch
# read raises it as OSError.
_DUCKDB_GUARDS = {
    (kind, ("Invalid Input Error: " + text,)): word
    for kind in ("InvalidInputException", "OSError")
    for text, word in (
        (duckdb_sql.FLOAT_OVERFLOW, "DUCKDB_FLOAT_OVERFLOW"),
        (duckdb_sql.FLOAT_UNDERFLOW, "DUCKDB_FLOAT_UNDERFLOW"),
    )
}
_WORD = re.compile(r"[A-Z][A-Z0-9_]*(?::[0-9]+:[A-Za-z]+)?")
_SQLSTATE = re.compile(r"[0-9A-Z]{5}")

_REQUEST = {
    "POSTGRES_DEPLOYMENT_PREMISE_REQUIRED": "PIE-R1001",
    "POSTGRES_ADBC_DEPLOYMENT_PREMISE_REQUIRED": "PIE-R1001",
    "MYSQL_DEPLOYMENT_PREMISE_REQUIRED": "PIE-R1001",
    "EXECUTION_REQUEST": "PIE-R1002",
    "EXECUTION_ARTIFACT": "PIE-R1002",
    "EXECUTION_ACCESS": "PIE-R1002",
    "EXECUTION_ACCESS_PROFILE": "PIE-R1002",
    "EXECUTION_LIMITS": "PIE-R1002",
    "EXECUTION_ISOLATION": "PIE-R1002",
    "POSTGRES_DEPLOYMENT_PREMISE_INVALID": "PIE-R1002",
    "POSTGRES_DEPLOYMENT_PREMISE_SCOPE": "PIE-R1002",
    "POSTGRES_ADBC_DEPLOYMENT_PREMISE_INVALID": "PIE-R1002",
    "POSTGRES_ADBC_DEPLOYMENT_PREMISE_SCOPE": "PIE-R1002",
    "MYSQL_DEPLOYMENT_PREMISE_INVALID": "PIE-R1002",
    "MYSQL_DEPLOYMENT_PREMISE_SCOPE": "PIE-R1002",
    "EXECUTION_AMBIENT_CONNECTION_PROFILE": "PIE-R2003",
    "COMPILED_FRESH_PROFILE_REQUIRED": "PIE-R1003",
    "COMPILED_EXECUTION_ROUTE": "PIE-R1003",
    "MYSQL_ZERO_SOURCE_ROUTE": "PIE-R1003",
    "MYSQL_TABLE_FUNCTION_ROUTE": "PIE-R1003",
    "COLLECTION_ROUTE": "PIE-R1003",
    "EXECUTION_TARGET": "PIE-R1003",
    "UNFULFILLED_RUNTIME_OBLIGATION": "PIE-R1004",
    "EXECUTION_PRODUCER_NOT_DELIVERED": "PIE-R1004",
    "EXECUTION_REALIZATION_NOT_DELIVERED": "PIE-R1004",
    "COLLECTION_LEAF": "PIE-R1004",
    "COMPILED_COMPATIBILITY": "PIE-R1005",
    "COMPILED_CODE_ORIGIN": "PIE-R1005",
    "BINDING_SLOTS": "PIE-R1006",
    "BINDING_PARAMETERS": "PIE-R1006",
}
# load_bundle's acceptance stage: the caller's records and the bundle bytes.
_BUNDLE = {
    "PUBLIC_BUNDLE_CODE_IDENTITY": "PIE-R1005",
    "COMPILED_CODE_ORIGIN": "PIE-R1005",
    "PUBLIC_BUNDLE_SIZE": "PIE-R1002",
    "COMPILED_CONTENT_PIN": "PIE-R1007",
    "PUBLIC_BUNDLE_UNSUPPORTED": "PIE-R1004",
}
_ATTEMPT = {
    "EXECUTION_DEPENDENCY_MISSING": "PIE-R2001",
    "ARROW_DEPENDENCY_MISSING": "PIE-R2001",
    "EXECUTION_DRIVER_VERSION": "PIE-R2002",
    "ARROW_DEPENDENCY_VERSION": "PIE-R2002",
    "POSTGRES_DRIVER_LIBRARY": "PIE-R2002",
    "POSTGRES_ADBC_DRIVER_PROFILE": "PIE-R2002",
    "POSTGRES_ADBC_DRIVER_LIBRARY": "PIE-R2002",
    "DUCKDB_DRIVER_PROFILE": "PIE-R2002",
    "SQLITE_FILE_TYPE": "PIE-R2004",
    "EXECUTION_AMBIENT_CONNECTION_PROFILE": "PIE-R2003",
    "EXECUTION_TARGET_VERSION": "PIE-R2005",
    "EXECUTION_CONTEXT": "PIE-R2006",
    "EXECUTION_CONNECTION": "PIE-R2006",
    "POSTGRES_SOURCE_NATIVE_CONTEXT": "PIE-R2006",
    "DUCKDB_SESSION_CONTEXT": "PIE-R2006",
    "SQLITE_SESSION_CONTEXT": "PIE-R2006",
    "SQLITE_FILE_ENCODING": "PIE-R2007",
    # The shared source qualification names an object outside the premise.
    "POSTGRES_ADBC_DEPLOYMENT_PREMISE_SCOPE": "PIE-R2007",
    "MYSQL_SOURCE_TEMPORAL_UUID_QUALIFICATION": "PIE-R2007",
    "EXECUTION_DEADLINE": "PIE-R3001",
    "EXECUTION_RESOURCE_LIMIT": "PIE-R3004",
    "POSTGRES_SOURCE_RESOURCE_LIMIT": "PIE-R3004",
    # The fixed bounds of the MySQL source reader, whoever raises them.
    "MYSQL_VIEW_DEFINITION_SIZE": "PIE-R3004",
    "MYSQL_VIEW_EDGE_LIMIT": "PIE-R3004",
    "MYSQL_VIEW_OBJECT_LIMIT": "PIE-R3004",
    "MYSQL_VIEW_RESOURCE_LIMIT": "PIE-R3004",
    "MYSQL_VIEW_SECURITY_LIMIT": "PIE-R3004",
    "MYSQL_VIEW_TOKEN_LIMIT": "PIE-R3004",
    "GUARD_RESOURCE_LIMIT": "PIE-R3004",
    "LIMIT": "PIE-R3004",
    "SQLITE_FILE_LIMIT": "PIE-R3004",
    "SQLITE_SOURCE_LIMIT": "PIE-R3004",
    "EXECUTION_FINALIZATION": "PIE-R3006",
}
_ATTEMPT_PREFIXES = (
    ("POSTGRES_ADBC_CONNECTION_", "PIE-R2006"),
    ("POSTGRES_ADBC_INITIAL_", "PIE-R2006"),
    ("POSTGRES_ADBC_TRANSACTION_", "PIE-R2006"),
    ("POSTGRES_TRANSACTION_", "PIE-R2006"),
    ("POSTGRES_SOURCE_", "PIE-R2007"),
    ("SQLITE_SOURCE_", "PIE-R2007"),
)


def category_word(error):
    """The category word of a private owner's refusal, or None for a driver or
    Arrow exception, whose message is never read."""
    args = getattr(error, "args", None)
    if (
        type(error) in _OWNER_ERRORS
        and type(args) is tuple
        and len(args) == 1
        and type(args[0]) is str
        and _WORD.fullmatch(args[0])
    ):
        return args[0]
    return None


def sqlstate(error):
    state = getattr(error, "sqlstate", None)
    return state if type(state) is str and _SQLSTATE.fullmatch(state) else None


def request_failure(error, *, preparing=False):
    """Classify a refusal raised while a request is prepared (no I/O).

    ``preparing``: raised while the verified query's template, binding or
    request was prepared, where a recursion overflow is the query's own."""
    word = category_word(error)
    if word in _REQUEST:
        code = _REQUEST[word]
    elif word is not None and word.startswith(("BINDING_VALUE:", "BINDING_PARAMETER:")):
        code = "PIE-R1006"
    elif word is not None and type(error) in _QUERY_ERRORS:
        code = "PIE-R1004"
    elif preparing and type(error) is RecursionError:
        # Preparing walks the verified query again, from a deeper stack than
        # its emission did: a query that nests too deeply for that.
        code = "PIE-R1004"
    else:
        code = "PIE-R1999"
    return failure(code, word, cause=type(error).__name__)


def workspace_failure(error):
    """Map private workspace/control refusals without exposing their message."""
    word = category_word(error)
    text = str(error) if type(error).__name__ == "JobStoreError" else ""
    code = "PIE-R1010" if text.startswith("OPERATION_") else "PIE-R1009"
    return failure(
        code, word or (text if text.isupper() else None), cause=type(error).__name__
    )


def sink_failure(error):
    """Map an explicit local reference-sink refusal without its message."""
    word = category_word(error)
    text = str(error) if type(error).__name__ == "JobStoreError" else ""
    code = (
        "PIE-R1002"
        if text
        in {
            "SINK_BUDGET",
            "SINK_BUSY",
            "SINK_CONTRACT",
            "SINK_IDENTITY",
            "SINK_NAMESPACE",
            "SINK_RETENTION",
            "SINK_SETTINGS",
            "WORKSPACE_BUSY_BOUND",
        }
        else "PIE-R1009"
    )
    return failure(
        code, word or (text if text.isupper() else None), cause=type(error).__name__
    )


def bundle_failure(error):
    """Classify a refusal of the caller's records or the bundle bytes (no I/O)."""
    word = category_word(error)
    if word in _BUNDLE:
        code = _BUNDLE[word]
    elif word is not None and type(error) is CompiledError:
        code = "PIE-R1008"
    else:
        code = "PIE-R1999"
    return failure(code, word, cause=type(error).__name__)


def native_word(error):
    """The detail of an error that SQLite raised: its extended result code
    (``sqlite_errorcode``), and its message only where the code is not
    enough, never ``sqlite_errorname`` (a STRICT type error's name is
    ``unknown``); or the word of a checked DuckDB `Float` operation's error.
    The message is read, never shown."""
    args = getattr(error, "args", None)
    if type(error) is OSError or type(error).__module__.split(".")[0] in (
        "duckdb",
        "_duckdb",
    ):
        if type(args) is not tuple or any(type(a) is not str for a in args):
            return None
        return _DUCKDB_GUARDS.get((type(error).__name__, args))
    code = getattr(error, "sqlite_errorcode", None)
    if type(error).__module__ != "sqlite3" or type(code) is not int or code < 0:
        return None
    if code == 1 and getattr(error, "args", None) == ("integer overflow",):
        return "SQLITE_INTEGER_OVERFLOW"
    return f"SQLITE_ERRORCODE_{code}"


def attempt_failure(error, *, phase, deadline, connected, driver=False):
    """Classify an exception that ended an attempt. A deadline wins over the
    exception it caused; before the session exists, an exception of the
    route's driver (`driver`) is a connection failure and any other one is
    unclassified. An error SQLite raised keeps its native name as the
    detail."""
    word = category_word(error)
    state = sqlstate(error)
    if word == "EXECUTION_REUSE":
        code = "PIE-R4001"
    elif deadline:
        code = "PIE-R3001"
    elif word is not None:
        code = _ATTEMPT.get(word) or next(
            (c for prefix, c in _ATTEMPT_PREFIXES if word.startswith(prefix)), None
        )
        if code is None:
            code = {
                ResultError: "PIE-R3005",
                SourceAdmissionError: "PIE-R2007",
                ViewSourceError: "PIE-R2007",
            }.get(type(error), "PIE-R3999")
    elif isinstance(error, ImportError):
        code = "PIE-R2002"
    elif not connected:
        code = "PIE-R2004" if driver else "PIE-R3999"
    elif state == "57014":
        code = "PIE-R3002"
    else:
        code = "PIE-R3003"
    return failure(
        code,
        word or native_word(error),
        phase=phase,
        sqlstate=state,
        cause=type(error).__name__,
    )


def record_failure(record, code):
    """A failure the owner recorded without raising it through the public layer."""
    return failure(
        code, phase=record.phase, sqlstate=sqlstate(record), cause=record.kind
    )


def batch_failure(error):
    word = category_word(error)
    code = "PIE-R4002" if word == "INTEROP_CLOSED" else "PIE-R4003"
    return failure(code, word, cause=type(error).__name__)


def schema_failure(error):
    """Classify a schema-export refusal without exposing private messages."""
    return failure("PIE-R4004", category_word(error), cause=type(error).__name__)
