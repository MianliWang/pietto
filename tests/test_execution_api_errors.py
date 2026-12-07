"""PIE-R error surface of the public execution alpha: the documented code set,
the deterministic classification of private refusals and driver exceptions,
fixed-vocabulary text without credentials, and no exception chaining."""

from __future__ import annotations

import copy
from dataclasses import replace
import importlib
import os
from pathlib import Path
import pickle
import re
import socket
import traceback

import pytest

import _pietto_execution_api as api
import pietto.execution as execution
from pietto._project import project_arrow_result
from pietto._project import project_duckdb_sql as duckdb_sql
from pietto._project import project_execution as ex
from pietto._project import project_mysql_view_source as view_source
from pietto._project.project_compiled_schema import CompiledError
from pietto._project.project_execution_template import BindingError
from pietto._project.project_mysql_view_source_verification import (
    SourceObject,
    security_paths,
    verify_closure,
    verify_view,
)
from pietto._project.project_result_contract import ResultError
from pietto.execution import _errors as errors
from _pietto_cli_python_route import on_python, python_route

ROOT = Path(__file__).resolve().parents[1]
PASSWORD = "pw-3a9d71-never-shown"
HOST = "host-51b0.invalid"


class DriverError(Exception):
    """A foreign driver exception whose message must never be read."""

    def __init__(self, message, sqlstate=None):
        super().__init__(message)
        self.sqlstate = sqlstate


class ForeignValueError(ValueError):
    """A foreign ValueError subclass, as Arrow raises, whose message must never
    be read although it has the form of a private word."""


def test_documented_runtime_codes_are_exactly_the_implemented_codes():
    document = (ROOT / "docs/spec/diagnostics.md").read_text(encoding="utf-8")
    section = document.split("## Runtime Diagnostics", 1)[1]
    rows = re.findall(r"^\| `(PIE-R[0-9]{4})` \| ([A-Z_]+): ", section, re.M)
    assert dict(rows) == {
        code: category for code, (category, _) in errors.CODES.items()
    }
    assert len(rows) == len(set(code for code, _ in rows))
    assert set(re.findall(r"`(PIE-R[0-9]{4})`", document)) == set(errors.CODES)
    assert len({category for category, _ in errors.CODES.values()}) == len(errors.CODES)


@pytest.mark.parametrize(
    "error,code",
    (
        (ex.ExecutionError("POSTGRES_DEPLOYMENT_PREMISE_REQUIRED"), "PIE-R1001"),
        (ex.ExecutionError("EXECUTION_ACCESS_PROFILE"), "PIE-R1002"),
        (ex.ExecutionError("POSTGRES_DEPLOYMENT_PREMISE_SCOPE"), "PIE-R1002"),
        (ex.ExecutionError("COMPILED_FRESH_PROFILE_REQUIRED"), "PIE-R1003"),
        (ex.ExecutionError("COLLECTION_ROUTE"), "PIE-R1003"),
        (ex.ExecutionError("UNFULFILLED_RUNTIME_OBLIGATION"), "PIE-R1004"),
        (ex.ExecutionError("COLLECTION_LEAF"), "PIE-R1004"),
        (BindingError("BINDING_VALUE:0:Int"), "PIE-R1006"),
        (BindingError("BINDING_VALUE:1:Text"), "PIE-R1006"),
        (BindingError("BINDING_SLOTS"), "PIE-R1006"),
        (BindingError("BINDING_INVALID"), "PIE-R1004"),
        (CompiledError("COMPILED_EXPORT_SHAPE"), "PIE-R1004"),
        (ResultError("PRODUCER_UNSUPPORTED"), "PIE-R1004"),
        (ex.ExecutionError("COMPILED_COMPATIBILITY"), "PIE-R1005"),
        (CompiledError("COMPILED_CODE_ORIGIN"), "PIE-R1005"),
        (ex.ExecutionError("SOMETHING_NEW"), "PIE-R1999"),
        (DriverError("x"), "PIE-R1999"),
        (ValueError("lower case is no category"), "PIE-R1999"),
        # Unclassified unless raised while the query is prepared (below).
        (RecursionError("maximum recursion depth exceeded"), "PIE-R1999"),
    ),
)
def test_request_refusals_are_classified_by_their_category_word(error, code):
    refusal = errors.request_failure(error)
    assert refusal.code == code
    assert refusal.category == errors.CODES[code][0]


def test_a_recursion_overflow_is_the_query_s_own_only_while_it_is_prepared():
    """Preparing walks the verified query again, from a deeper stack than its
    emission: a recursion overflow there is PIE-R1004. Before that, one that
    the emission does not report, such as while a caller's path object is
    read, stays unclassified; every other refusal is classified alike at both
    stages."""
    overflow = RecursionError("maximum recursion depth exceeded")
    assert errors.request_failure(overflow, preparing=True) == errors.failure(
        "PIE-R1004", cause="RecursionError"
    )
    assert errors.request_failure(overflow) == errors.failure(
        "PIE-R1999", cause="RecursionError"
    )
    for error in (BindingError("BINDING_INVALID"), DriverError("x")):
        prepared = errors.request_failure(error, preparing=True)
        assert prepared == errors.request_failure(error)


@pytest.mark.parametrize(
    "error,code",
    (
        (CompiledError("PUBLIC_BUNDLE_CODE_IDENTITY"), "PIE-R1005"),
        (CompiledError("COMPILED_CODE_ORIGIN"), "PIE-R1005"),
        (CompiledError("COMPILED_HANDOFF"), "PIE-R1008"),
        (CompiledError("PUBLIC_BUNDLE_SIZE"), "PIE-R1002"),
        (CompiledError("COMPILED_BYTE_LIMIT"), "PIE-R1008"),
        (CompiledError("COMPILED_CONTENT_PIN"), "PIE-R1007"),
        (CompiledError("PUBLIC_BUNDLE_UNSUPPORTED"), "PIE-R1004"),
        (CompiledError("COMPILED_COMPATIBILITY"), "PIE-R1008"),
        (CompiledError("COMPILED_JSON"), "PIE-R1008"),
        (CompiledError("COMPILED_DEPTH_LIMIT"), "PIE-R1008"),
        (CompiledError("COMPILED_CANONICAL"), "PIE-R1008"),
        (BindingError("COMPILED_COMPATIBILITY"), "PIE-R1999"),
        (ValueError("COMPILED_JSON"), "PIE-R1999"),
        (CompiledError("lower case is no category"), "PIE-R1999"),
        (DriverError("x"), "PIE-R1999"),
    ),
)
def test_bundle_refusals_are_classified_by_their_category_word(error, code):
    """load_bundle's acceptance stage: the code identity, the payload's size,
    the pin, then any other loader refusal of the bytes."""
    refusal = errors.bundle_failure(error)
    assert (refusal.code, refusal.category) == (code, errors.CODES[code][0])
    assert refusal.cause == type(error).__name__


def test_value_and_bundle_refusal_text_is_fixed_vocabulary():
    for refusal, text in (
        (
            errors.request_failure(BindingError("BINDING_VALUE:0:Int")),
            "PIE-R1006 VALUE_REFUSED: the values do not fit the query's slots:"
            " their number differs, or a value's exact type or range is not its"
            " slot's (detail=BINDING_VALUE:0:Int, cause=BindingError)",
        ),
        (
            errors.bundle_failure(CompiledError("COMPILED_CONTENT_PIN")),
            "PIE-R1007 BUNDLE_CONTENT: the bundle bytes are not the bytes the"
            " expected pin names (detail=COMPILED_CONTENT_PIN, cause=CompiledError)",
        ),
    ):
        assert str(refusal) == text


@pytest.mark.parametrize(
    "error,facts,code",
    (
        (ex.ExecutionError("EXECUTION_DEPENDENCY_MISSING"), {}, "PIE-R2001"),
        (ResultError("ARROW_DEPENDENCY_MISSING"), {}, "PIE-R2001"),
        (ex.ExecutionError("EXECUTION_DRIVER_VERSION"), {}, "PIE-R2002"),
        (ex.ExecutionError("POSTGRES_DRIVER_LIBRARY"), {}, "PIE-R2002"),
        (ImportError("libpq.so.5: cannot open shared object file"), {}, "PIE-R2002"),
        (ex.ExecutionError("EXECUTION_AMBIENT_CONNECTION_PROFILE"), {}, "PIE-R2003"),
        (
            DriverError("connection refused", None),
            {"connected": False, "driver": True},
            "PIE-R2004",
        ),
        (DriverError("connection refused", None), {"connected": False}, "PIE-R3999"),
        (OSError("refused before the driver"), {"connected": False}, "PIE-R3999"),
        (RuntimeError("can't start new thread"), {"connected": False}, "PIE-R3999"),
        (ex.ExecutionError("EXECUTION_TARGET_VERSION"), {}, "PIE-R2005"),
        (ex.ExecutionError("EXECUTION_CONTEXT"), {}, "PIE-R2006"),
        (ex.ExecutionError("POSTGRES_TRANSACTION_CHANGED"), {}, "PIE-R2006"),
        (ex.ExecutionError("POSTGRES_SOURCE_NATIVE_CONTEXT"), {}, "PIE-R2006"),
        (ex.ExecutionError("POSTGRES_SOURCE_RLS_NOT_QUALIFIED"), {}, "PIE-R2007"),
        (
            ex.ExecutionError("MYSQL_SOURCE_TEMPORAL_UUID_QUALIFICATION"),
            {},
            "PIE-R2007",
        ),
        (ex.ExecutionError("POSTGRES_ADBC_DEPLOYMENT_PREMISE_SCOPE"), {}, "PIE-R2007"),
        (TimeoutError("EXECUTION_DEADLINE"), {}, "PIE-R3001"),
        (DriverError("canceled", "57014"), {"deadline": True}, "PIE-R3001"),
        (ex.ExecutionError("EXECUTION_CANCELED"), {"deadline": True}, "PIE-R3001"),
        (DriverError("statement timeout", "57014"), {}, "PIE-R3002"),
        (DriverError("relation missing", "42P01"), {}, "PIE-R3003"),
        (DriverError("server closed the connection", None), {}, "PIE-R3003"),
        (ForeignValueError("EXECUTION_RESOURCE_LIMIT"), {}, "PIE-R3003"),
        (ResultError("EXECUTION_RESOURCE_LIMIT"), {}, "PIE-R3004"),
        (ex.ExecutionError("POSTGRES_SOURCE_RESOURCE_LIMIT"), {}, "PIE-R3004"),
        (ex.ExecutionError("MYSQL_VIEW_OBJECT_LIMIT"), {}, "PIE-R3004"),
        (ex.ExecutionError("MYSQL_VIEW_DEFINITION_SIZE"), {}, "PIE-R3004"),
        (ex.ExecutionError("MYSQL_VIEW_DEPENDENCY_CYCLE"), {}, "PIE-R3999"),
        (ex.ExecutionError("MYSQL_SOURCE_ENGINE"), {}, "PIE-R3999"),
        (ResultError("VALUE_DOMAIN"), {}, "PIE-R3005"),
        (ResultError("EXECUTION_METADATA"), {}, "PIE-R3005"),
        (ex.ExecutionError("EXECUTION_FINALIZATION"), {}, "PIE-R3006"),
        (ex.ExecutionError("EXECUTION_REQUEST_CHANGED"), {}, "PIE-R3999"),
        (ex.ExecutionError("EXECUTION_REUSE"), {"deadline": True}, "PIE-R4001"),
        (ex.ExecutionError("SQLITE_FILE_TYPE"), {"connected": False}, "PIE-R2004"),
        (ex.ExecutionError("SQLITE_SESSION_CONTEXT"), {}, "PIE-R2006"),
        (ex.ExecutionError("SQLITE_FILE_ENCODING"), {}, "PIE-R2007"),
        (ex.ExecutionError("SQLITE_SOURCE_VALUES"), {}, "PIE-R2007"),
        (ex.ExecutionError("SQLITE_SOURCE_INTEGRITY"), {}, "PIE-R2007"),
        (ex.ExecutionError("SQLITE_FILE_LIMIT"), {}, "PIE-R3004"),
        (ex.ExecutionError("SQLITE_SOURCE_LIMIT"), {}, "PIE-R3004"),
        (ResultError("SQLITE_RESULT_CHECK"), {}, "PIE-R3005"),
    ),
)
def test_attempt_failures_are_classified_deterministically(error, facts, code):
    """A deadline wins over the cancellation it caused, a driver exception
    before the session exists is a connection failure (any other exception
    there is unclassified), and the message of a foreign exception is never
    read; reuse stays misuse after a deadline."""
    arguments = {"phase": "read", "deadline": False, "connected": True} | facts
    refusal = errors.attempt_failure(error, **arguments)
    assert refusal.code == code
    assert refusal.phase == "read"
    assert refusal.cause == type(error).__name__


MYSQL_KEY = ("s", "v")
MYSQL_VIEW = (
    "CREATE ALGORITHM=UNDEFINED DEFINER=`root`@`%` SQL SECURITY INVOKER VIEW `v`"
    " AS select `t`.`id` AS `id` from `t`"
)


def _mysql_reader_refusal(word):
    """The refusal with ``word`` that Pietto's MySQL source reader raises."""
    limits = view_source.ViewLimits
    view = view_source.recognize_view(MYSQL_KEY, MYSQL_VIEW)
    call = MYSQL_VIEW.replace("`t`.`id` AS", "abs(`t`.`id`) AS")
    table = SourceObject(
        ("s", "t"), "BASE TABLE", "InnoDB", (("id", "VIRTUAL GENERATED", ""),), None, ()
    )
    cycle = view_source.recognize_view(MYSQL_KEY, MYSQL_VIEW.replace("`t`", "`v`"))
    refuse = {
        "MYSQL_VIEW_LEXICAL_CONTEXT": lambda: verify_view(
            replace(view, collation="utf8mb4_0900_ai_ci")
        ),
        "MYSQL_VIEW_UNQUALIFIED_CALL": lambda: verify_view(
            view_source.recognize_view(MYSQL_KEY, call)
        ),
        "MYSQL_VIEW_NESTING": lambda: view_source.lex(
            "select " + "(" * 49 + "1" + ")" * 49
        ),
        "MYSQL_SOURCE_READ_TIME_GENERATED": lambda: verify_closure(
            (table.key,), (table,), ()
        ),
        "MYSQL_VIEW_DEPENDENCY_CYCLE": lambda: verify_closure(
            (MYSQL_KEY,),
            (SourceObject(MYSQL_KEY, "VIEW", None, (("id", "", ""),), cycle, ()),),
            (),
        ),
        "MYSQL_VIEW_DEFINITION_SIZE": lambda: view_source.lex(
            MYSQL_VIEW, limits(bytes=8)
        ),
        "MYSQL_VIEW_TOKEN_LIMIT": lambda: view_source.lex(MYSQL_VIEW, limits(tokens=8)),
        "MYSQL_VIEW_EDGE_LIMIT": lambda: view_source.recognize_view(
            MYSQL_KEY, MYSQL_VIEW, limits=limits(edges=0)
        ),
        "MYSQL_VIEW_RESOURCE_LIMIT": lambda: verify_view(view, limits=limits(depth=0)),
        "MYSQL_VIEW_SECURITY_LIMIT": lambda: security_paths(
            (MYSQL_KEY,), (), "reader@%", "NONE", limits=limits(edges=0)
        ),
        "MYSQL_VIEW_OBJECT_LIMIT": lambda: verify_closure(
            (table.key,), (table,), (), limits=limits(objects=0)
        ),
    }[word]
    with pytest.raises(view_source.ViewSourceError) as caught:
        refuse()
    assert caught.value.args == (word,)
    return caught.value


@pytest.mark.parametrize(
    "word,code",
    (
        ("MYSQL_VIEW_LEXICAL_CONTEXT", "PIE-R2007"),
        ("MYSQL_VIEW_UNQUALIFIED_CALL", "PIE-R2007"),
        # A bound of depth whose word also names an unbalanced parenthesis.
        ("MYSQL_VIEW_NESTING", "PIE-R2007"),
        ("MYSQL_SOURCE_READ_TIME_GENERATED", "PIE-R2007"),
        # A bound of depth whose word also names a cycle among views.
        ("MYSQL_VIEW_DEPENDENCY_CYCLE", "PIE-R2007"),
        ("MYSQL_VIEW_DEFINITION_SIZE", "PIE-R3004"),
        ("MYSQL_VIEW_TOKEN_LIMIT", "PIE-R3004"),
        ("MYSQL_VIEW_EDGE_LIMIT", "PIE-R3004"),
        ("MYSQL_VIEW_RESOURCE_LIMIT", "PIE-R3004"),
        ("MYSQL_VIEW_SECURITY_LIMIT", "PIE-R3004"),
        ("MYSQL_VIEW_OBJECT_LIMIT", "PIE-R3004"),
    ),
)
def test_a_mysql_source_reader_refusal_keeps_its_word(word, code):
    """mysql_rows admits a view source only in its native profile, for example
    created under utf8mb4_0900_bin, and a table without a VIRTUAL generated
    column; Pietto's own refusal is not a server error. One with one of the
    six words of its reader's fixed bounds is a resource limit, as on
    PostgreSQL and SQLite; nesting deeper than the reader parses keeps
    MYSQL_VIEW_NESTING's PIE-R2007, and the reader's
    MYSQL_VIEW_DEPENDENCY_CYCLE keeps its PIE-R2007. Past the deadline,
    PIE-R3001 wins with the same word as its detail."""
    error = _mysql_reader_refusal(word)
    for deadline, expected in ((False, code), (True, "PIE-R3001")):
        refusal = errors.attempt_failure(
            error, phase="admission", deadline=deadline, connected=True
        )
        category, explanation = errors.CODES[expected]
        assert str(refusal) == (
            f"{expected} {category}: {explanation} (detail={word},"
            " phase=admission, cause=ViewSourceError)"
        )


def _sqlite_error(kind, message, code):
    error = kind(message)
    error.sqlite_errorcode = code
    return error


def test_an_error_sqlite_raised_is_named_by_its_extended_code():
    """PL.47: the extended result code, and the message only for the one
    SQLITE_ERROR the route expects at run time; the message is never shown,
    and a foreign exception's code attribute is not read."""
    import sqlite3

    cases = [
        (sqlite3.OperationalError, "integer overflow", 1, "SQLITE_INTEGER_OVERFLOW"),
        (sqlite3.OperationalError, "no such table: t", 1, "SQLITE_ERRORCODE_1"),
        (sqlite3.IntegrityError, "cannot store TEXT", 3091, "SQLITE_ERRORCODE_3091"),
        (sqlite3.DatabaseError, "database disk image", 779, "SQLITE_ERRORCODE_779"),
        (sqlite3.OperationalError, "interrupted", 9, "SQLITE_ERRORCODE_9"),
    ]
    for kind, message, code, detail in cases:
        error = _sqlite_error(kind, message, code)
        assert errors.native_word(error) == detail
        for connected, expected in ((True, "PIE-R3003"), (False, "PIE-R2004")):
            refusal = errors.attempt_failure(
                error, phase="query", deadline=False, connected=connected, driver=True
            )
            assert (refusal.code, refusal.detail) == (expected, detail)
            assert message not in str(refusal)
    assert errors.native_word(sqlite3.ProgrammingError("closed")) is None
    assert errors.native_word(_sqlite_error(DriverError, "x", 5)) is None
    assert errors.native_word(_sqlite_error(sqlite3.OperationalError, "x", "5")) is None
    deadline = errors.attempt_failure(
        _sqlite_error(sqlite3.OperationalError, "interrupted", 9),
        phase="source",
        deadline=True,
        connected=True,
    )
    assert (deadline.code, deadline.detail) == ("PIE-R3001", "SQLITE_ERRORCODE_9")


class InvalidInputException(Exception):
    """A stand-in with the class name and module of DuckDB's error."""


InvalidInputException.__module__ = "_duckdb"


def test_a_checked_duckdb_float_operation_is_named_by_its_word():
    """The exact error of each checked Float operation, or the OSError
    that a batch read raises in its place, becomes a detail word, whose
    failure's text is that of any PIE-R3003, with no hint; any other DuckDB
    error, or a look-alike of another class, has no word."""
    for text, word in (
        (duckdb_sql.FLOAT_OVERFLOW, "DUCKDB_FLOAT_OVERFLOW"),
        (duckdb_sql.FLOAT_UNDERFLOW, "DUCKDB_FLOAT_UNDERFLOW"),
    ):
        error = InvalidInputException("Invalid Input Error: " + text)
        assert errors.native_word(error) == word
        refusal = errors.attempt_failure(
            error, phase="query", deadline=False, connected=True
        )
        assert (refusal.code, refusal.detail) == ("PIE-R3003", word)
        assert text not in str(refusal)
        assert str(refusal).endswith(", cause=InvalidInputException)")
        # A batch read raises the same error as OSError.
        assert errors.native_word(OSError("Invalid Input Error: " + text)) == word
    for error in (
        InvalidInputException("Invalid Input Error: x"),
        InvalidInputException("Invalid Input Error: " + duckdb_sql.FLOAT_OVERFLOW, []),
        DriverError("Invalid Input Error: " + duckdb_sql.FLOAT_OVERFLOW),
        OSError("Invalid Input Error: x"),
        FileNotFoundError("Invalid Input Error: " + duckdb_sql.FLOAT_OVERFLOW),
    ):
        assert errors.native_word(error) is None


def test_cancelled_deadline_and_server_timeout_have_distinct_runtime_codes():
    """Manual control, elapsed local deadline and server timeout are separate."""
    cancelled = errors.failure("PIE-R3009")
    deadline = errors.attempt_failure(
        TimeoutError("EXECUTION_DEADLINE"),
        phase="read",
        deadline=False,
        connected=True,
    )
    server_timeout = errors.attempt_failure(
        DriverError("statement timeout", "57014"),
        phase="read",
        deadline=False,
        connected=True,
    )
    assert [
        (item.code, item.category) for item in (cancelled, deadline, server_timeout)
    ] == [
        ("PIE-R3009", "CANCELLED"),
        ("PIE-R3001", "DEADLINE"),
        ("PIE-R3002", "STATEMENT_TIMEOUT"),
    ]


def test_batch_export_refusals_name_closed_and_transfer():
    assert errors.batch_failure(ResultError("INTEROP_CLOSED")).code == "PIE-R4002"
    assert errors.batch_failure(ResultError("INTEROP_SPENT")).code == "PIE-R4003"
    assert errors.batch_failure(DriverError("pyarrow said no")).code == "PIE-R4003"


def test_failure_text_is_fixed_vocabulary():
    leaking = DriverError(
        f'connection to server at "{HOST}" failed: password "{PASSWORD}"', "28P01"
    )
    refusal = errors.attempt_failure(
        leaking, phase="admission", deadline=False, connected=False, driver=True
    )
    text = str(refusal)
    assert text == (
        "PIE-R2004 CONNECTION_FAILED: "
        + errors.CODES["PIE-R2004"][1]
        + " (phase=admission, sqlstate=28P01, cause=DriverError)"
    )
    assert HOST not in text and PASSWORD not in text
    assert errors.sqlstate(DriverError("x", "not a state")) is None
    error = execution.AttemptFailed(refusal, attempt="a1")
    assert str(error) == text and (error.code, error.category) == (
        "PIE-R2004",
        "CONNECTION_FAILED",
    )
    assert error.detail is None and error.attempt == "a1"
    assert issubclass(execution.RequestRejected, execution.ExecutionError)
    assert issubclass(execution.HandleMisuse, execution.ExecutionError)
    assert not issubclass(execution.CompileRejected, execution.ExecutionError)


def test_access_never_shows_or_duplicates_the_password():
    access = execution.PostgresAccess(HOST, 5432, "app", "reader", PASSWORD)
    for text in (repr(access), str(access), format(access)):
        assert PASSWORD not in text and "password=<redacted>" in text
    assert access.sslmode == "require" and access.ca_file is None
    assert repr(access).endswith("password=<redacted>, sslmode='require')")
    verified = execution.PostgresAccess(
        HOST, 5432, "app", "reader", PASSWORD, ca_file="/srv/ca.pem"
    )
    assert repr(verified).endswith(
        "password=<redacted>, sslmode='require', ca_file='/srv/ca.pem')"
    )
    assert PASSWORD not in repr(verified)
    premise = execution.PostgresDeploymentPremise(schemas=("fixture", "pg_catalog"))
    for value in (access, premise):
        for duplicate in (pickle.dumps, copy.copy, copy.deepcopy):
            with pytest.raises(TypeError):
                duplicate(value)
    # Round-trips only the value object built here; limits hold no credential.
    limits = execution.ExecutionLimits(seconds=5)
    assert pickle.loads(pickle.dumps(limits)) == limits


@pytest.fixture(scope="module")
def query(tmp_path_factory):
    return on_python(
        execution.compile_query,
        api.write_example(tmp_path_factory.mktemp("execution-errors")),
        module="main.pietto",
        kind="table",
        name="active_items",
        dialect="postgres",
        emission_contract="contract.json",
    )


def test_public_errors_carry_no_credential_or_chained_driver_exception(
    query, monkeypatch
):
    """G13: a request refusal from a private check and an attempt failure from
    a real driver exception carry neither the password nor the driver's
    message, and no private exception is reachable as cause or context."""
    python_route(monkeypatch)
    for name in tuple(os.environ):
        if name.startswith("PG") or name in (*ex.AMBIENT_TLS, "PSYCOPG_IMPL"):
            monkeypatch.delenv(name)
    premise = execution.PostgresDeploymentPremise(schemas=("fixture", "pg_catalog"))
    socket_access = execution.PostgresAccess(
        "/var/run/postgresql", 5432, "app", "reader", PASSWORD
    )
    with pytest.raises(execution.RequestRejected) as refused:
        execution.execute(
            query, route="postgres_rows", access=socket_access, premise=premise
        )
    listener = socket.create_server(("127.0.0.1", 0))
    port = listener.getsockname()[1]
    listener.close()
    monkeypatch.setattr(project_arrow_result, "pinned", lambda: None)
    handle = execution.execute(
        query,
        route="postgres_rows",
        access=execution.PostgresAccess(
            "127.0.0.1", port, "app", "reader", PASSWORD, "disable"
        ),
        premise=premise,
    )
    with pytest.raises(execution.AttemptFailed) as failed:
        with handle:
            pass
    assert failed.value.failure.cause == "OperationalError"
    for error in (refused.value, failed.value):
        assert error.__cause__ is None and error.__context__ is None
        rendered = "".join(traceback.format_exception(error)) + repr(error)
        assert PASSWORD not in rendered and str(port) not in str(error)
        assert "/var/run/postgresql" not in str(error)
    outcome = failed.value.outcome
    assert outcome is not None and PASSWORD not in repr(outcome)
    assert outcome.primary == failed.value.failure
    assert PASSWORD not in repr(handle) and PASSWORD not in repr(query)


def _refused_call(cls, arguments, keywords):
    with pytest.raises(TypeError) as refused:
        cls(*arguments, **keywords)
    return str(refused.value)


@pytest.mark.parametrize(
    "name, owner",
    (
        ("ResultBatch", "_handle"),
        ("ResultHandle", "_handle"),
        ("SavedRead", "_saved_read"),
        ("VerifiedExport", "_verified_export"),
    ),
)
def test_a_result_class_takes_subclasses_and_refuses_calls_as_python_s(name, owner):
    """Each result class read from `pietto.execution` can be subclassed, and a
    call whose arguments do not bind to the Python class's `__init__` raises
    the TypeError that class raises (the interpreter's own text), from the
    class or a subclass, on either implementation."""
    python = getattr(importlib.import_module(f"pietto.execution.{owner}"), name)
    public = getattr(execution, name)
    subclass = type("Sub", (public,), {})
    assert subclass.__mro__[1:] == public.__mro__
    calls = (
        ((), {}),
        ((1,), {}),
        ((1, 2), {}),
        (tuple(range(9)), {}),
        ((), {"workspce": 1}),
        ((1,), {"workspace": 2, "_workspace": 3}),
    )
    for arguments, keywords in calls:
        expected = _refused_call(python, arguments, keywords)
        assert _refused_call(public, arguments, keywords) == expected
        assert _refused_call(subclass, arguments, keywords) == expected


def test_public_surface_is_exactly_these_names():
    """The supported exports; no private owner, coordinator, runtime or
    collect entry is part of them."""
    assert execution.__all__ == sorted(execution.__all__)
    assert set(execution.__all__) == {
        "AttemptFailed",
        "CompileRejected",
        "CompiledQuery",
        "DuckDBArrowInput",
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
        "SQLiteFileInput",
        "SaveCloseHandle",
        "SaveReply",
        "SavedBatch",
        "SavedRead",
        "SavedReadEnd",
        "UnclosedHandleWarning",
        "VerifiedExport",
        "WorkspaceRef",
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
        "relay_live",
        "release_saved_read",
        "recover",
        "retire_generation",
        "save",
        "save_recoverable",
        "verified_export",
    }
    for name in execution.__all__:
        assert getattr(execution, name).__module__.startswith("pietto.execution.")
    runtime = (ROOT / "docs/spec/diagnostics.md").read_text(encoding="utf-8")
    runtime = runtime.split("## Runtime Diagnostics", 1)[1]
    for declaration in (
        "Managed operator compliance: NOT_INDEPENDENTLY_VERIFIED",
        "Native all-definition lifetime exclusion: NOT_DEMONSTRATED / NOT CLAIMED",
    ):
        assert declaration in (execution.__doc__ or "")
        assert declaration in (ROOT / "docs/execution.md").read_text(encoding="utf-8")
        assert declaration in runtime


def test_a_multi_row_scalar_read_is_the_server_error_with_sqlstate_21000():
    """A scalar read of more than one row is the database's own runtime error
    (no LIMIT is added): PostgreSQL CardinalityViolation, MySQL error 1242 and
    an ADBC error all carry SQLSTATE 21000 and classify as PIE-R3003."""
    import mysql.connector.errors as mysql_errors
    import psycopg.errors as pg_errors

    from pietto._project import project_execution_mysql_native as mysql_native
    from pietto._project import project_execution_postgres_adbc_native as adbc

    class AdbcOperationalError(Exception):
        """The pinned ADBC driver's error for 21000: a message and a sqlstate."""

        def __init__(self, message, sqlstate):
            super().__init__(message)
            self.sqlstate = sqlstate

    postgres = pg_errors.CardinalityViolation(
        "more than one row returned by a subquery used as an expression"
    )
    mysql = mysql_errors.get_mysql_exception(
        1242, "Subquery returns more than 1 row", "21000"
    )
    adbc_error = AdbcOperationalError("[libpq] more than one row", "21000")
    for error in (postgres, mysql, adbc_error):
        refusal = errors.attempt_failure(
            error, phase="read", deadline=False, connected=True
        )
        assert (refusal.code, refusal.category, refusal.sqlstate) == (
            "PIE-R3003",
            "SERVER_ERROR",
            "21000",
        )
        assert "more than" not in str(refusal)
    recorded = mysql_native.failure(mysql, "read")
    assert (recorded.sqlstate, recorded.vendor_code) == ("21000", 1242)
    assert errors.record_failure(recorded, "PIE-R3003").sqlstate == "21000"
    assert adbc.failure(adbc_error, "read").sqlstate == "21000"
