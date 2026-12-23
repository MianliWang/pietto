"""Independent checker of the public execution witnesses; data only.

It judges the raw facts `_pietto_execution_api_probe` wrote against literal
oracles: the interpreter, the server's TLS and pg_hba.conf rules, the
fixture's rows, the documented examples' output over TLS and on loopback, the
PIE-R codes and terminal states each case must reach, the 10 second statement
limit, the effects an attempt leaves, query bundles and their records, the
refusals of changed bytes, foreign records, values and a code change, the
steps of one loaded bundle, the TLS cells of both PostgreSQL routes, and the
absence of every password.
"""

from __future__ import annotations

import ast
from collections import Counter
from datetime import date, datetime
from decimal import Decimal
import json
import re
from typing import Any, cast
from uuid import UUID

FORMAT = "pietto.execution-api-witness.v1"
# fixture.items rows with id > 1, as a bag: the documented query's oracle.
ROWS = [[2, "two"], [2, "two"], [3, "three"], [5, "five"]]
DEMO_SCHEMA = [["id", "int64", False], ["label", "string", False]]
NESTED_SCHEMA = [
    ["renamed", "int64", False],
    ["c", "list<item: struct<i: int64 not null, b: bool, t: string> not null>", False],
]
NESTED_CHILDREN = [
    {"i": 7, "b": True, "t": "a"},
    {"i": 7, "b": True, "t": "a"},
    {"i": 5, "b": None, "t": None},
    {"i": -9223372036854775808, "b": False, "t": ',{}"\\'},
    {"i": 9223372036854775807, "b": True, "t": ""},
    {"i": 0, "b": False, "t": "NULL"},
    {"i": 4, "b": False, "t": "é"},
    {"i": 1, "b": True, "t": "x"},
]
NATIVE_TYPES = {
    "id": "int64",
    "v": "int64",
    "k": "int64",
    "flag": "bool",
    "note": "string",
    "ratio": "double",
    "price": "decimal128(18, 4)",
    "ship_day": "date32[day]",
    "seen_at": "timestamp[us]",
    "token": "extension<arrow.uuid>",
}
DECIMAL256 = Decimal("12345678901234567890123456789012345678901234567856.7890")
AMBIENT = (
    "PGHOST",
    "PGPASSWORD",
    "PGSERVICE",
    "SSLKEYLOGFILE",
    "OPENSSL_CONF",
    "OPENSSL_MODULES",
)
REFUSALS = {
    "premise_none": ["PIE-R1001", "PUBLIC_PREMISE_REQUIRED", False],
    "route_unknown": ["PIE-R1003", "PUBLIC_ROUTE_UNAVAILABLE", False],
    "socket_host": ["PIE-R1002", "EXECUTION_ACCESS_PROFILE", False],
    "sql_text": ["PIE-R1002", "PUBLIC_QUERY_TYPE", False],
}
ROLES = ("pietto_cleartext", "pietto_md5", "pietto_trust")
# The interpreter the docs name for the witness.
INTERPRETER = ["CPython", "3.13.13", "Linux", "x86_64"]
# pg_hba.conf as the server reports it, first match first: the refused
# methods, the documented hostssl line and loopback host line of the reader,
# and the fixture's manager.
HBA = [
    ["local", ["all"], "trust"],
    ["host", ["pietto_trust"], "trust"],
    ["host", ["pietto_cleartext"], "password"],
    ["host", ["pietto_md5"], "md5"],
    ["hostssl", ["pietto_reader"], "scram-sha-256"],
    ["host", ["pietto_reader"], "scram-sha-256"],
    ["host", ["pietto_manager"], "scram-sha-256"],
]
TLS = ("TLSv1.2", "TLSv1.3")
EXAMPLE_REPR = (
    "CompiledQuery(module='main.pietto', kind='table', name='active_items',"
    " dialect='postgres', release='18.6', literal_policy='preserve',"
    " origin='live')"
)
# The documented bundle script: the loaded query's origin and slots, then the
# ids with id > 1 and with id > 3, each attempt complete.
BUNDLE_EXAMPLE = ["bundle ('Int',)", "1 [2, 2, 3, 5] COMPLETE", "3 [5] COMPLETE"]
CONSUME_EXAMPLE = [
    "id: int64 not null",
    "label: string not null",
    "COMPLETE 4 [2, 2, 3, 5]",
    "PIE-R3004 FAILED 2",
]
# The documented table compiled bind-safe and loaded from its bundle.
BUNDLE_LOADED = {
    "origin": "bundle",
    "module": "main.pietto",
    "kind": "table",
    "name": "active_items",
    "dialect": "postgres",
    "release": "18.6",
    "literal_policy": "bind-safe",
    "slots": ["Int"],
    "emission": None,
}
# [code, detail, password shown, chained] of each refused bundle input.
BUNDLE_REFUSALS = {
    "tampered": ["PIE-R1007", "bundle_pin_mismatch", False, False],
    "truncated": ["PIE-R1007", "bundle_pin_mismatch", False, False],
    "sql_self_pinned": ["PIE-R1008", "bundle_format_mismatch", False, False],
    "mixed_records": ["PIE-R1008", "bundle_producer_mismatch", False, False],
    "foreign_compatibility": [
        "PIE-R1005",
        "accepted_compatibility_mismatch",
        False,
        False,
    ],
    "pin_none": ["PIE-R1001", "PUBLIC_TRUST_INPUT_REQUIRED", False, False],
    "bundle_as_pin": ["PIE-R1002", "PUBLIC_TRUST_INPUT_TYPE", False, False],
    "upper_pin": ["PIE-R1002", "PUBLIC_TRUST_INPUT_TYPE", False, False],
    "payload_text": ["PIE-R1002", "PUBLIC_PAYLOAD_TYPE", False, False],
    "payload_bytearray": ["PIE-R1002", "PUBLIC_PAYLOAD_TYPE", False, False],
    "payload_empty": ["PIE-R1002", "bundle_size_out_of_range", False, False],
    "export_bytes": ["PIE-R1002", "PUBLIC_QUERY_TYPE", False, False],
    "value_bool": ["PIE-R1006", "BINDING_VALUE:0:Int", False, False],
    "value_count": ["PIE-R1006", "BINDING_SLOTS", False, False],
    "values_list": ["PIE-R1002", "PUBLIC_VALUES_TYPE", False, False],
}
# Worker 2 of the code change, on its copied and then changed package.
CODE_CHANGE = {
    "old_records": ["PIE-R1005", "accepted_compatibility_mismatch", False, False],
    "relabeled": ["PIE-R1008", "bundle_compatibility_mismatch", False, False],
    "execute_live": ["PIE-R1005", "COMPILED_COMPATIBILITY", False, False],
    "execute_loaded": ["PIE-R1005", "COMPILED_COMPATIBILITY", False, False],
    "records_after_change": [
        "PIE-R1005",
        "accepted_compatibility_mismatch",
        False,
        False,
    ],
}
RECORD_NAMES = ["accepted_compatibility", "accepted_producer", "expected_pin"]
STEPS = ("first", "other_role", "revoked", "granted", "refused_value", "again")
# The ordered example's statement as the server shows it while it waits.
ADBC_ACTIVE_STATEMENT = (
    'WITH "p0" ("c0", "c1") AS (SELECT "s0"."item_id" AS "c0", "s0"."item_label"'
    ' AS "c1" FROM "fixture"."items" AS "s0" WHERE ("s0"."item_id" > CAST($1 AS'
    ' pg_catalog.int8))), "p1" ("c0", "c1", "c2") AS (SELECT "t1"."c0" AS "c0",'
    ' "t1"."c1" AS "c1", "t1"."c0" AS "c2" FROM "p0" AS "t1") SELECT "t0"."c0" AS'
    ' "id", "t0"."c1" AS "label" FROM "p1" AS "t0" ORDER BY "t0"."c2" ASC'
)

NATIVE_OIDS = {
    "id": 20,
    "v": 20,
    "k": 20,
    "flag": 16,
    "note": 25,
    "ratio": 701,
    "price": 1700,
    "ship_day": 1082,
    "seen_at": 1114,
    "token": 2950,
}
SERVER_ENCODING = ["SELECT current_setting('server_encoding')", None]
# The one-column reply each preflight statement's RowDescription announces.
PREFLIGHT_REPLY = {
    "SELECT current_setting(": ["current_setting", 25],
    "SELECT COUNT(*)": ["count", 20],
    "SELECT COALESCE(": ["coalesce", 23],
}
ADBC_QUALIFY = (
    "SELECT c.oid::bigint FROM pg_catalog.pg_class c JOIN pg_catalog.pg_namespace n"
    " ON n.oid=c.relnamespace WHERE n.nspname=$1 AND c.relname=$2"
)


class Rejected(ValueError):
    pass


def need(condition: object, reason: str) -> None:
    if not condition:
        raise Rejected(reason)


def result(record: Any, reason: Any) -> Any:
    need(type(record) is dict and record.get("returncode") == 0, reason)
    value = record.get("result")
    need(type(value) is dict, reason)
    return value


def hex64(value: Any) -> bool:
    return (
        type(value) is str
        and len(value) == 64
        and all(c in "0123456789abcdef" for c in value)
    )


def check_records(records: Any, reason: str) -> None:
    need(type(records) is dict and sorted(records) == RECORD_NAMES, reason)
    need(all(hex64(v) for v in records.values()), reason)


def check_install(install: Any, recipes: Any) -> None:
    for recipe in recipes:
        commands = install.get(recipe)
        need(type(commands) is dict, "INSTALL")
        for step in ("venv", "install", "check"):
            need(commands.get(step, {}).get("returncode") == 0, "INSTALL")
        need(commands.get("python") == INTERPRETER, "INTERPRETER")


def unopened(value: Any) -> None:
    need(value.get("after_import") == [], "IMPORT_LOADED_DRIVER")
    need(value.get("unopened") == [[], "NOT_STARTED", False], "UNOPENED_EFFECT")


def refused(
    record: Any, code: Any, detail: Any, reason: Any, *, connected: bool = False
) -> Any:
    value = result(record, reason)
    unopened(value)
    need((value.get("code"), value.get("detail")) == (code, detail), reason)
    need(value.get("shown") is False and value.get("chained") is False, "CREDENTIAL")
    outcome = value.get("outcome") or {}
    need(
        (outcome.get("end"), outcome.get("transaction"), outcome.get("cleanup"))
        == ("FAILED", "NOT_STARTED", "CLOSED"),
        reason,
    )
    need(record.get("connected") is connected, reason)
    return value


def check_consumer_cases(cases: Any) -> None:
    """The database-free laws, from an installed prefix or the checkout."""
    imports = result(cases.get("imports"), "IMPORTS")
    unopened(imports)
    need(imports.get("refusals") == REFUSALS, "REQUEST_REFUSALS")
    need(cases["imports"].get("connected") is False, "IMPORT_CONNECTED")
    ambient = cases.get("ambient") or {}
    need(sorted(ambient) == sorted(AMBIENT), "AMBIENT_DENOMINATOR")
    for name in AMBIENT:
        value = refused(
            ambient[name],
            "PIE-R2003",
            "EXECUTION_AMBIENT_CONNECTION_PROFILE",
            "AMBIENT_" + name,
        )
        need(value.get("after_open") == [], "AMBIENT_LOADED_DRIVER")
        need(ambient[name].get("keylog_created") is False, "KEYLOG_OPENED")
    # Neither a shadowing psycopg copy nor a psycopg_c copy that calls itself
    # binary is ever imported (RG-D-L3N2-2, PL.149; l5pgdeps): the extension's
    # client is compiled in and the route checks only PyArrow, so it connects
    # to the sentinel, which never answers, and no copy receives a connection
    # string. Without PyArrow it refuses the missing dependency first and
    # connects nowhere.
    shadow = cases.get("shadow") or {}
    copy = cases.get("psycopg_c") or {}
    for record, reason in ((shadow, "SHADOW"), (copy, "PSYCOPG_C")):
        arrow = result(record, reason).get("pyarrow")
        need(type(arrow) is bool, reason)
        if arrow:
            value = refused(record, "PIE-R2004", None, reason, connected=True)
        else:
            value = refused(record, "PIE-R2001", "EXECUTION_DEPENDENCY_MISSING", reason)
        loaded = ["pyarrow"] if arrow else []
        need(value.get("after_open") == loaded, reason + "_LOADED")
        need(value.get("psycopg_file") is None, reason + "_IMPORTED")
    need(
        shadow.get("shadow_imported") is False
        and shadow.get("shadow_connected") is False,
        "SHADOW_IMPORTED",
    )
    need(
        copy.get("copy_imported") is False and copy.get("copy_received") is False,
        "PSYCOPG_C_IMPORTED",
    )
    identity = cases.get("identity") or {}
    clean = result(identity.get("clean"), "IDENTITY")
    stray = result(identity.get("stray"), "IDENTITY")
    need(stray.get("metadata") == "9.9.9", "IDENTITY_CONTROL")
    need(clean.get("metadata") != "9.9.9", "IDENTITY_CONTROL")
    # The stray dist-info changes neither the records an export returns nor
    # what a load accepts.
    exported = clean.get("records")
    need(type(exported) is list and len(exported) == 3, "IDENTITY_BUNDLE")
    need(all(hex64(r) for r in exported), "IDENTITY_BUNDLE")
    strayed = stray.get("records")
    need(type(strayed) is list and len(strayed) == 3, "IDENTITY_BUNDLE")
    # No public entry reports the installed code identity itself
    # (`semantic_build_identity()` is private); the compatibility record
    # stands in for it: the stray working directory's export names the same.
    need(strayed[2] == exported[2], "IDENTITY_FOLLOWS_CWD")
    need(strayed == exported, "IDENTITY_BUNDLE")
    need(clean.get("origin") == stray.get("origin") == "bundle", "IDENTITY_BUNDLE")
    check_bundles(cases.get("bundles"))
    check_code_change(cases.get("code_change") or {})
    # The compatibility is the installed code's: every export of this install,
    # from each worker, working directory and project, names the one value
    # (check_code_change: another one after the code changes).
    bundles = cases["bundles"]["result"]
    named = {
        *(r[2] for r in (exported, strayed, bundles["records"])),
        bundles.get("other_compatibility"),
        cases["code_change"]["export"]["result"]["records"]["accepted_compatibility"],
    }
    need(named == {exported[2]}, "IDENTITY")


def check_bundles(record: Any) -> None:
    """Export, load and re-export of one query; unopened attempts with values;
    the refused bundle inputs; nothing loaded, connected or exposed."""
    value = result(record, "BUNDLES")
    unopened(value)
    records = value.get("records")
    need(type(records) is list and len(records) == 3, "BUNDLE_RECORDS")
    need(
        all(hex64(r) for r in [*records, value.get("payload_sha256")]), "BUNDLE_RECORDS"
    )
    need(value.get("equal") == [True, True, True], "BUNDLE_RECORDS")
    need(value.get("loaded") == BUNDLE_LOADED, "BUNDLE_LOADED")
    need(value.get("refusals") == BUNDLE_REFUSALS, "BUNDLE_REFUSALS")
    attempts = value.get("attempts") or []
    need(len(attempts) == 2 and len(set(attempts)) == 2, "BUNDLE_EFFECTS")
    need(value.get("ends") == ["NOT_STARTED", "NOT_STARTED"], "BUNDLE_EFFECTS")
    need(value.get("password_in_payload") is False, "BUNDLE_EFFECTS")
    need(value.get("after") == [], "BUNDLE_EFFECTS")
    need(record.get("connected") is False, "BUNDLE_EFFECTS")


def check_code_change(change: Any) -> None:
    """Worker 2 imported the changed copy; old records, relabeled bytes and,
    after one more change, every earlier query and record are refused."""
    exported = result(change.get("export"), "CODE_CHANGE")
    changed = result(change.get("run"), "CODE_CHANGE")
    check_records(exported.get("records"), "CODE_CHANGE")
    need(changed.get("imported") == change.get("copy"), "CODE_CHANGE_COPY")
    need(exported.get("imported") != change.get("copy"), "CODE_CHANGE_COPY")
    need(changed.get("compatibility_changed") is True, "CODE_CHANGE")
    need(changed.get("own_load") == "bundle", "CODE_CHANGE")
    need(changed.get("refusals") == CODE_CHANGE, "CODE_CHANGE")
    need(change.get("connected") is False, "CODE_CHANGE")


def check_consumer(report: Any) -> Any:
    check_install(report.get("install", {}), ("core", "execute-postgres"))
    core = refused(
        report.get("core"),
        "PIE-R2001",
        "EXECUTION_DEPENDENCY_MISSING",
        "CORE_FALLBACK",
    )
    need(core.get("after_open") == [], "CORE_LOADED_DRIVER")
    schema = result(report.get("core_schema"), "CORE_SCHEMA")
    unopened(schema)
    refused_schema = schema.get("schema") or {}
    need(
        (refused_schema.get("code"), refused_schema.get("detail"))
        == ("PIE-R4004", "EXECUTION_DEPENDENCY_MISSING"),
        "CORE_SCHEMA",
    )
    need(
        refused_schema.get("shown") is False
        and refused_schema.get("chained") is False
        and report["core_schema"].get("connected") is False,
        "CORE_SCHEMA",
    )
    cancelled = result(report.get("core_cancel"), "CORE_CANCEL")
    unopened(cancelled)
    cancel_outcome = cancelled.get("outcome") or {}
    need(
        cancelled.get("cancel_return") is True
        and (cancelled.get("code"), cancelled.get("detail")) == ("PIE-R3009", None)
        and cancelled.get("shown") is False
        and cancelled.get("chained") is False
        and cancel_outcome.get("end") == "CANCELLED"
        and cancel_outcome.get("transaction") == "NOT_STARTED"
        and cancel_outcome.get("cancel") == [True, False, False]
        and report["core_cancel"].get("connected") is False,
        "CORE_CANCEL",
    )
    bundle = refused(
        report.get("core_bundle"),
        "PIE-R2001",
        "EXECUTION_DEPENDENCY_MISSING",
        "CORE_BUNDLE_FALLBACK",
    )
    need(bundle.get("origin") == "bundle", "CORE_BUNDLE_FALLBACK")
    need(bundle.get("after_open") == [], "CORE_LOADED_DRIVER")
    check_consumer_cases(report.get("cases") or {})
    return {"family": "consumer", "verdict": "ACCEPTED"}


def check_mysql(report: Any) -> Any:
    check_install(report.get("install", {}), ("core", "execute-mysql"))
    core = result(report.get("core"), "MYSQL_CORE")
    need(core.get("before") == [], "MYSQL_CORE_IMPORT")
    need(
        core.get("open") == ["PIE-R2001", "EXECUTION_DEPENDENCY_MISSING", False],
        "MYSQL_CORE",
    )
    need(core.get("after") == [], "MYSQL_CORE_IMPORT")
    ambient = report.get("ambient")
    need(
        type(ambient) is dict
        and sorted(ambient) == ["OPENSSL_CONF", "OPENSSL_MODULES", "SSLKEYLOGFILE"],
        "MYSQL_AMBIENT_DENOMINATOR",
    )
    ambient = cast(dict[str, Any], ambient)
    for name, record in ambient.items():
        value = result(record, "MYSQL_AMBIENT_" + name)
        need(value.get("before") == [], "MYSQL_AMBIENT_IMPORT")
        need(
            value.get("request")
            == ["PIE-R2003", "EXECUTION_AMBIENT_CONNECTION_PROFILE", False],
            "MYSQL_AMBIENT_" + name,
        )
        need(value.get("after") == [], "MYSQL_AMBIENT_IMPORT")
    shadow = result(report.get("shadow"), "MYSQL_SHADOW")
    need(shadow.get("before") == [], "MYSQL_SHADOW_IMPORT")
    # The client is built into the wheel (l5depsdrop): a shadowing `mysql`
    # package is never imported, and the attempt connects to the closed port.
    need(shadow.get("open") == ["PIE-R2004", None, False], "MYSQL_SHADOW")
    need(shadow.get("after") == ["pyarrow"], "MYSQL_SHADOW_IMPORT")
    return {"family": "mysql", "verdict": "ACCEPTED"}


def check_postgres_adbc(report: Any) -> Any:
    check_install(report.get("install", {}), ("core", "execute-postgres-adbc"))
    core = result(report.get("core"), "ADBC_CORE")
    need(core.get("before") == [], "ADBC_CORE_IMPORT")
    need(
        core.get("open") == ["PIE-R2001", "EXECUTION_DEPENDENCY_MISSING", False],
        "ADBC_CORE",
    )
    need(core.get("after") == [], "ADBC_CORE_IMPORT")
    ambient = report.get("ambient")
    need(
        type(ambient) is dict
        and sorted(ambient) == ["OPENSSL_CONF", "OPENSSL_MODULES", "SSLKEYLOGFILE"],
        "ADBC_AMBIENT_DENOMINATOR",
    )
    ambient = cast(dict[str, Any], ambient)
    for name, record in ambient.items():
        value = result(record, "ADBC_AMBIENT_" + name)
        need(value.get("before") == [], "ADBC_AMBIENT_IMPORT")
        need(
            value.get("request")
            == ["PIE-R2003", "EXECUTION_AMBIENT_CONNECTION_PROFILE", False],
            "ADBC_AMBIENT_" + name,
        )
        need(value.get("after") == [], "ADBC_AMBIENT_IMPORT")
    shadow = result(report.get("shadow"), "ADBC_SHADOW")
    need(shadow.get("before") == [], "ADBC_SHADOW_IMPORT")
    need(
        shadow.get("open") == ["PIE-R2002", "POSTGRES_ADBC_DRIVER_PROFILE", False],
        "ADBC_SHADOW",
    )
    # The driver package is found, never imported (l5depsdrop): the shadowing
    # copy is refused before anything is imported.
    need(shadow.get("after") == [], "ADBC_SHADOW_IMPORT")
    return {"family": "postgres_adbc", "verdict": "ACCEPTED"}


def outcome_of(value: Any, reason: Any) -> Any:
    outcome = value.get("outcome")
    need(type(outcome) is dict, reason)
    ack = outcome.get("transaction") in ("COMMIT_ACK", "ROLLBACK_ACK")
    need(
        outcome.get("remote")
        == ("TRANSACTION_ACK" if ack else "REMOTE_QUIESCENCE_UNCONFIRMED"),
        reason,
    )
    cancel = outcome.get("cancel")
    need(
        type(cancel) is list
        and len(cancel) == 3
        and all(type(value) is bool for value in cancel)
        and (not cancel[1] or cancel[0])
        and (not cancel[2] or cancel[0]),
        reason,
    )
    return outcome


def check_server(server: Any) -> None:
    need(server.get("version") == "180006", "SERVER_VERSION")
    need(server.get("ssl") == "on", "SERVER_TLS")
    need(server.get("password_encryption") == "scram-sha-256", "SCRAM_DEFAULT")
    need(
        server.get("reader_settings") == ["statement_timeout=0"],
        "READER_STATEMENT_LIMIT",
    )
    hba = server.get("hba") or []
    need(all(row[3] is None for row in hba), "HBA_ERROR")
    need([row[:3] for row in hba] == HBA, "HBA_METHODS")
    hashes = {row[0]: (row[1], row[2]) for row in server.get("hashes") or []}
    need(hashes.get("pietto_reader") == (True, False), "SCRAM_ROLE")
    need(hashes.get("pietto_cleartext") == (True, False), "SCRAM_ROLE")
    need(hashes.get("pietto_md5") == (False, True), "MD5_ROLE")


def check_effects(value: Any, reason: str) -> None:
    """An attempt that ended leaves no thread, no workspace module and no
    file in the working directory, HOME or TMPDIR."""
    before, after = value.get("before") or {}, value.get("after") or {}
    need(after.get("threads") == ["MainThread"], reason + "_THREADS")
    need(before.get("jobs") == [] and after.get("jobs") == [], reason + "_WORKSPACE")
    files = before.get("files") or {}
    need(sorted(files) == ["cwd", "home", "tmp"], reason + "_FILES")
    need(files["home"] == files["tmp"] == [], reason + "_FILES")
    need(after.get("files") == files, reason + "_FILES")


def check_example(record: Any) -> None:
    need(type(record) is dict and record.get("returncode") == 0, "EXAMPLE")
    need(record.get("shown") is False, "CREDENTIAL")
    lines = record.get("stdout", "").strip().splitlines()
    need(len(lines) >= 3 and lines[0] == EXAMPLE_REPR, "EXAMPLE_COMPILE")
    need(
        lines[-2:] == ["COMPLETE COMMIT_ACK CLOSED", "PIE-R1001 INPUT_MISSING"],
        "EXAMPLE_END",
    )
    found: list[list[Any]] = []
    for line in lines[1:-2]:
        batch: list[dict[str, Any]] = ast.literal_eval(line)
        need(type(batch) is list and batch, "EXAMPLE_BATCH")
        found.extend([row["id"], row["label"]] for row in batch)
    need(Counter(map(tuple, found)) == Counter(map(tuple, ROWS)), "EXAMPLE_ROWS")


def check_bundle_example(record: Any) -> None:
    need(type(record) is dict and record.get("returncode") == 0, "BUNDLE_EXAMPLE")
    need(record.get("shown") is False, "CREDENTIAL")
    lines = record.get("stdout", "").strip().splitlines()
    need(lines == BUNDLE_EXAMPLE, "BUNDLE_EXAMPLE")


def check_consume_example(record: Any) -> None:
    need(type(record) is dict and record.get("returncode") == 0, "CONSUME_EXAMPLE")
    need(record.get("shown") is False, "CREDENTIAL")
    need(
        record.get("stdout", "").strip().splitlines() == CONSUME_EXAMPLE,
        "CONSUME_EXAMPLE",
    )


def completed(record: Any, rows: Any, reason: str) -> None:
    outcome = record.get("outcome") or {}
    need("code" not in record and record.get("rows") == rows, reason)
    need(
        (outcome.get("end"), outcome.get("transaction")) == ("COMPLETE", "COMMIT_ACK"),
        reason,
    )


def witness_statements(record: Any) -> list[list[Any]]:
    """The statements of the record's sessions in the server's own log, in
    order, each [sql, parameters] (`DETAIL: Parameters: ...` or None)."""
    witness = record.get("witness") if type(record) is dict else None
    sessions: Any = witness.get("log") if type(witness) is dict else None
    need(type(sessions) is list, "WITNESS_LOG")
    out: list[list[Any]] = []
    for session in sessions:
        need(type(session) is list and len(session) == 2, "WITNESS_LOG")
        for line in session[1]:  # pyright: ignore[reportGeneralTypeIssues]
            severity, message = line
            if severity == "LOG" and message.startswith(("execute ", "statement: ")):
                out.append([message.split(": ", 1)[1], None])
            elif severity == "DETAIL" and message.startswith("Parameters: ") and out:
                out[-1][1] = message[len("Parameters: ") :]
    return out


def bound(relation: str, cap: int) -> list[Any]:
    return [
        f'SELECT COUNT(*) FROM (SELECT 1 FROM "public"."{relation}" LIMIT $1)'
        ' AS "__pietto_nested_bound"',
        f"$1 = '{cap}'",
    ]


def text_bound(relation: str, column: str) -> list[Any]:
    return [
        f'SELECT COALESCE(MAX(LEAST(COALESCE(octet_length("{column}"),0),$1)),0)'
        f' FROM "public"."{relation}"',
        "$1 = '257'",
    ]


def wire_descriptions(record: Any) -> list[list[Any]]:
    """Each RowDescription the server sent through the relay, [[name, oid]]."""
    witness = record.get("witness") if type(record) is dict else None
    wire: Any = witness.get("wire") if type(witness) is dict else None
    need(type(wire) is list, "WITNESS_WIRE")
    return [
        [field[:2] for field in event[1]]
        for connection in wire
        for event in connection.get("back", [])
        if event[0] == "T"
    ]


def check_preflight(record: Any, expected: list[list[Any]], reason: str) -> None:
    """The source-bound preflight statements and their bind values, as the
    server logged them for the reader's session, in order."""
    texts = {sql for sql, _ in expected}
    found = [s for s in witness_statements(record) if s[0] in texts]
    need(found == expected, reason)
    descriptions = wire_descriptions(record)
    for sql, _ in expected:
        reply = [v for k, v in PREFLIGHT_REPLY.items() if sql.startswith(k)]
        need(reply in descriptions, reason)


def check_nested(record: Any, *, closed: bool, bundle: bool = False) -> None:
    value = result(record, "NESTED")
    need(value.get("schema") == NESTED_SCHEMA, "NESTED_SCHEMA")
    preopen = value.get("schema_preopen") or {}
    need(
        preopen.get("closed") is False
        and preopen.get("end") == "NOT_STARTED"
        and preopen.get("loaded") == ["pyarrow"],
        "NESTED_SCHEMA_PREOPEN",
    )
    rows = value.get("rows")
    need(type(rows) is list and len(rows) == 5, "NESTED_PARENT_ROWS")
    nested_rows = cast(list[dict[str, Any]], rows)
    need(
        all(
            type(row) is dict
            and set(row) == {"renamed", "c"}
            and type(row["c"]) is list
            for row in nested_rows
        ),
        "NESTED_ROWS",
    )
    need(
        all(type(row["renamed"]) is int for row in nested_rows), "NESTED_PARENT_VALUES"
    )
    parents = Counter(row["renamed"] for row in nested_rows)
    need(parents == Counter({0: 1, 2: 1, 5: 2, 7: 1}), "NESTED_PARENT_VALUES")
    import _pietto_execution_nested_oracle as oracle

    def tie(*indexes):
        return oracle.Segment(
            tuple(NESTED_CHILDREN[index] for index in indexes), len(indexes)
        )

    # Native fixture seq groups; ties permit permutations, never another parent.
    closed_groups = (tie(0, 2, 3, 7), tie(1, 4, 5), tie(6))
    captured_groups = {
        0: (tie(0), tie(1)),
        2: (tie(2),),
        5: (tie(3), tie(4, 5), tie(6)),
        7: (),
    }
    for row in nested_rows:
        children = row["c"]
        need(
            all(
                type(child) is dict and set(child) == {"i", "b", "t"}
                for child in children
            ),
            "NESTED_ROWS",
        )
        ordered = [{key: child[key] for key in ("i", "b", "t")} for child in children]
        expected = closed_groups if closed else captured_groups[row["renamed"]]
        need(
            not oracle.check(ordered, expected),
            "NESTED_CLOSED" if closed else "NESTED_CAPTURED",
        )
    if not closed:
        by_parent = [row for row in nested_rows if row["renamed"] == 7]
        need(len(by_parent) == 1 and by_parent[0]["c"] == [], "NESTED_EMPTY")
        need(
            any(
                child["b"] is None and child["t"] is None
                for row in nested_rows
                for child in row["c"]
            ),
            "NESTED_NULLABLE",
        )
    outcome = outcome_of(value, "NESTED")
    need(
        (
            outcome.get("end"),
            outcome.get("transaction"),
            outcome.get("cleanup"),
            outcome.get("rows"),
        )
        == ("COMPLETE", "COMMIT_ACK", "CLOSED", 5),
        "NESTED_END",
    )
    need(value.get("origin") == ("bundle" if bundle else "live"), "NESTED_ORIGIN")
    check_preflight(
        record,
        [
            SERVER_ENCODING,
            bound("rows", 65),
            bound("kids", 17),
            text_bound("kids", "t"),
        ],
        "NESTED_PREFLIGHT_REPLIES",
    )
    check_effects(value, "NESTED")


def _fields(leaves) -> tuple[str, ...]:
    import _pietto_execution_nested_oracle as oracle

    return oracle.child_fields(leaves)


def _untag(value):
    if type(value) is list:
        return [_untag(item) for item in value]
    if type(value) is not dict:
        return value
    tag_keys = set(value)
    if tag_keys not in (
        {"kind", "value"},
        {"fold", "kind", "value"},
        {"kind", "tuple", "value"},
    ):
        return {key: _untag(item) for key, item in value.items()}
    kind, raw = value["kind"], value["value"]
    try:
        if kind == "float" and type(raw) is str and set(value) == {"kind", "value"}:
            return float.fromhex(raw)
        if (
            kind == "decimal"
            and type(raw) is str
            and tag_keys == {"kind", "tuple", "value"}
        ):
            parts = value["tuple"]
            decimal = Decimal(raw)
            if (
                type(parts) is list
                and len(parts) == 3
                and type(parts[0]) is int
                and type(parts[1]) is list
                and type(parts[2]) is int
                and decimal.as_tuple() == (parts[0], tuple(parts[1]), parts[2])
            ):
                return decimal
            raise ValueError
        if kind == "date" and type(raw) is str and set(value) == {"kind", "value"}:
            return date.fromisoformat(raw)
        if (
            kind == "timestamp"
            and type(raw) is str
            and tag_keys == {"fold", "kind", "value"}
            and value["fold"] == 0
        ):
            return datetime.fromisoformat(raw).replace(fold=0)
        if kind == "uuid" and type(raw) is str and set(value) == {"kind", "value"}:
            return UUID(hex=raw)
    except (TypeError, ValueError):
        pass
    raise Rejected("NATIVE_TAG")


def _replace_decimal256(value):
    if type(value) is list:
        return [_replace_decimal256(item) for item in value]
    if type(value) is dict:
        return {key: _replace_decimal256(item) for key, item in value.items()}
    return DECIMAL256 if value == Decimal("99999999999999.9999") else value


def check_unnest(
    record: Any, name: str, leaves=None, *, bundle: bool = False, decimal256=False
) -> None:
    import _pietto_execution_nested_oracle as oracle

    leaves = oracle.DEFAULT_LEAVES if leaves is None else oracle.leaves_of(leaves)
    labels = ("id", *_fields(leaves))
    value = result(record, "UNNEST")
    schema = [[label, NATIVE_TYPES[label], True] for label in labels]
    if decimal256:
        schema[labels.index("price")][1] = "decimal256(60, 4)"
    need(value.get("schema") == schema, "UNNEST_SCHEMA")
    need(
        value.get("schema_preopen")
        == {"closed": False, "end": "NOT_STARTED", "loaded": ["pyarrow"]},
        "UNNEST_SCHEMA_PREOPEN",
    )
    raw_rows = value.get("rows")
    need(type(raw_rows) is list, "UNNEST_ROWS")
    rows = []
    for row in raw_rows:
        need(type(row) is dict and set(row) == set(labels), "UNNEST_ROWS")
        rows.append({label: _untag(row[label]) for label in labels})
    expected = oracle.expected(name, "FULL", leaves)
    if decimal256:
        expected = tuple(
            oracle.Segment(
                tuple(_replace_decimal256(item) for item in segment.candidates),
                segment.take,
            )
            for segment in expected
        )
    need(not oracle.check(rows, expected), "UNNEST_ROWS")
    count = sum(segment.take for segment in expected)
    outcome = outcome_of(value, "UNNEST")
    need(
        (
            outcome.get("end"),
            outcome.get("transaction"),
            outcome.get("cleanup"),
            outcome.get("rows"),
        )
        == ("COMPLETE", "COMMIT_ACK", "CLOSED", count),
        "UNNEST_END",
    )
    need(value.get("origin") == ("bundle" if bundle else "live"), "UNNEST_ORIGIN")
    # The query's RowDescription as the server sent it, through the relay.
    need(
        [[label, NATIVE_OIDS[label]] for label in labels] in wire_descriptions(record),
        "UNNEST_METADATA",
    )
    relation = "orders_decimal256" if decimal256 else "orders"
    check_preflight(
        record,
        [SERVER_ENCODING, bound("customers", 65), bound(relation, 17)]
        + ([text_bound(relation, "note")] if "Text" in leaves else []),
        "UNNEST_PREFLIGHT_REPLIES",
    )
    check_effects(value, "UNNEST")


def check_oracle_nested(
    record: Any, name: str, leaves, *, bundle: bool = False
) -> None:
    import _pietto_execution_nested_oracle as oracle

    leaves = oracle.leaves_of(leaves)
    program = oracle.program(name, leaves)
    let = cast(Any, program.spec).lets[0]
    child = ", ".join(
        field + ": " + NATIVE_TYPES[field] + (" not null" if field == "id" else "")
        for field in ("id", *_fields(leaves))
    )
    value = result(record, "NESTED_FULL")
    need(
        value.get("schema")
        == [
            ["id", "int64", True],
            [let.name, "list<item: struct<" + child + "> not null>", False],
        ],
        "NESTED_SCHEMA",
    )
    need(
        value.get("schema_preopen")
        == {"closed": False, "end": "NOT_STARTED", "loaded": ["pyarrow"]},
        "NESTED_SCHEMA_PREOPEN",
    )
    raw_rows = value.get("rows")
    need(type(raw_rows) is list, "NESTED_ROWS")
    assert isinstance(raw_rows, list)
    child_labels = ("id", *_fields(leaves))
    rows = []
    for row in raw_rows:
        need(type(row) is dict and set(row) == {"id", let.name}, "NESTED_ROWS")
        children = row[let.name]
        need(type(children) is list, "NESTED_ROWS")
        assert isinstance(children, list)
        ordered = []
        for child_row in children:
            need(
                type(child_row) is dict and set(child_row) == set(child_labels),
                "NESTED_ROWS",
            )
            ordered.append({label: _untag(child_row[label]) for label in child_labels})
        # JSON object order is not the already-verified Arrow field order.
        rows.append({"id": _untag(row["id"]), let.name: ordered})
    expected = oracle.expected(name, "FULL", leaves)
    need(not oracle.check(rows, expected), "NESTED_ROWS")
    count = sum(segment.take for segment in expected)
    outcome = outcome_of(value, "NESTED_FULL")
    need(
        (
            outcome.get("end"),
            outcome.get("transaction"),
            outcome.get("cleanup"),
            outcome.get("rows"),
        )
        == ("COMPLETE", "COMMIT_ACK", "CLOSED", count),
        "NESTED_END",
    )
    need(value.get("origin") == ("bundle" if bundle else "live"), "NESTED_ORIGIN")
    check_preflight(
        record,
        [SERVER_ENCODING, bound("customers", 65), bound("orders", 17)]
        + ([text_bound("orders", "note")] if "Text" in leaves else []),
        "NESTED_PREFLIGHT_REPLIES",
    )
    check_effects(value, "NESTED_FULL")


def check_steps(steps: Any) -> None:
    """One bundle loaded once without its source, then each step on it: the
    reader with values 1, 3 and 1 again, a refused role, the revoked and
    granted privilege, a refused value; distinct attempts and no effects."""
    need(steps.get("returncode") == 0, "BUNDLE_STEPS")
    records = steps.get("records") or []
    need(len(records) == len(STEPS) + 2, "BUNDLE_STEPS")
    first, *done, after = records
    need(
        first == {"loaded": BUNDLE_LOADED, "source_present": False},
        "BUNDLE_STEPS_LOADED",
    )
    need([r.get("step") for r in done] == list(STEPS), "BUNDLE_STEPS")
    by = {r["step"]: r for r in done}
    completed(by["first"], sorted(ROWS), "BUNDLE_STEPS_FIRST")
    completed(by["granted"], [[5, "five"]], "BUNDLE_STEPS_GRANTED")
    completed(by["again"], sorted(ROWS), "BUNDLE_STEPS_AGAIN")
    role = by["other_role"]
    outcome = role.get("outcome") or {}
    need(
        (role.get("code"), outcome.get("end"), outcome.get("transaction"))
        == ("PIE-R2004", "FAILED", "NOT_STARTED"),
        "BUNDLE_STEPS_OTHER_ROLE",
    )
    revoked = by["revoked"]
    need(
        (
            revoked.get("code"),
            revoked.get("sqlstate"),
            (revoked.get("outcome") or {}).get("end"),
        )
        == ("PIE-R3003", "42501", "FAILED"),
        "BUNDLE_STEPS_REVOKED",
    )
    value = by["refused_value"]
    need(
        (value.get("code"), value.get("detail"), value.get("attempt"))
        == ("PIE-R1006", "BINDING_VALUE:0:Int", None)
        and "outcome" not in value,
        "BUNDLE_STEPS_REFUSED_VALUE",
    )
    for record in done:
        need(
            record.get("shown", False) is False
            and record.get("chained", False) is False,
            "CREDENTIAL",
        )
    attempts = [r.get("attempt") for r in done if r.get("attempt") is not None]
    need(len(attempts) == 5 and len(set(attempts)) == 5, "BUNDLE_STEPS_ATTEMPTS")
    need(after.get("threads") == ["MainThread"], "BUNDLE_STEPS_THREADS")
    need(after.get("jobs") == [], "BUNDLE_STEPS_WORKSPACE")
    need(after.get("files") == {"cwd": [], "home": [], "tmp": []}, "BUNDLE_STEPS_FILES")


def composed_expectation(*, outer, grouped=False):
    schema = (
        [["id", "int64", False]]
        if outer
        else [[name, "int64", False] for name in ("parent_id", "child_id", "tag_id")]
    )
    schema.append(
        ["retained", "list<item: struct<id: int64 not null> not null>", outer]
    )
    rows = (
        [{"id": 7, "retained": None}]
        if outer
        else [
            {
                "parent_id": parent,
                "child_id": child,
                "tag_id": child,
                "retained": [{"id": 1}, {"id": 2}],
            }
            for parent in (1, 2)
            for child in ((2,) if grouped else (1, 2, 3))
        ]
    )
    return schema, rows


def check_composed_nested(record, *, outer, grouped=False):
    value = result(record, "COMPOSED_NESTED")
    schema, rows = composed_expectation(outer=outer, grouped=grouped)
    need(value.get("schema") == schema, "COMPOSED_SCHEMA")
    need(
        type(value.get("rows")) is list
        and Counter(json.dumps(row, sort_keys=True) for row in value["rows"])
        == Counter(json.dumps(row, sort_keys=True) for row in rows),
        "COMPOSED_ROWS",
    )
    need(value.get("origin") == ("live" if outer else "bundle"), "COMPOSED_ORIGIN")
    need(
        value.get("schema_preopen")
        == {"closed": False, "end": "NOT_STARTED", "loaded": ["pyarrow"]},
        "COMPOSED_PREOPEN",
    )
    prefix = "pietto_s16_outer_" if outer else "pietto_s16_"
    sources = (
        [("tags", 65), ("rows", 17), ("orders", 17)]
        if outer
        else [("rows", 17), ("tags", 65), ("orders", 17)]
    )
    check_preflight(
        record,
        [SERVER_ENCODING, *(bound(prefix + name, cap) for name, cap in sources)],
        "COMPOSED_PREFLIGHT",
    )
    need(
        value.get("binding")
        == {
            "parameters": [["min_child", "Int", False]] if grouped else [],
            "slots": [],
        },
        "COMPOSED_BINDING",
    )
    outcome = outcome_of(value, "COMPOSED")
    need(
        (
            outcome.get("end"),
            outcome.get("transaction"),
            outcome.get("cleanup"),
            outcome.get("rows"),
        )
        == ("COMPLETE", "COMMIT_ACK", "CLOSED", len(rows)),
        "COMPOSED_END",
    )
    check_effects(value, "COMPOSED")


def _nested_law_rows(value, member, leaves):
    """Restore JSON object order only after checking the actual Arrow layout."""
    import _pietto_harness_nested_metamorphic as laws
    import _pietto_execution_nested_oracle as oracle

    tables = oracle.seed("FULL", leaves)
    scalars, children = laws._layout(member.spec, tables)
    non_null_v = (
        isinstance(member.spec, oracle.Unnest)
        and member.spec.join == "inner"
        and member.spec.on == "o.v > 10"
    )
    schema = [
        [label, NATIVE_TYPES[label], not (non_null_v and label == "v")]
        for label in scalars
    ]
    if isinstance(member.spec, oracle.Collect):
        for let in member.spec.lets:
            fields = ", ".join(
                label
                + ": "
                + NATIVE_TYPES[label]
                + ("" if tables[let.table].column(label).nullable else " not null")
                for label in children[let.name]
            )
            schema.append(
                [let.name, "list<item: struct<" + fields + "> not null>", False]
            )
    observed = value.get("schema")
    need(
        type(observed) is list
        and all(
            type(field) is list and len(field) == 3 and type(field[2]) is bool
            for field in observed
        )
        and observed == schema,
        "NESTED_LAWS_SCHEMA",
    )
    rows = _untag(value.get("rows"))
    labels = (*scalars, *children)
    need(type(rows) is list, "NESTED_LAWS_ROWS")
    ordered = []
    for row in cast(list[dict[str, Any]], rows):
        need(type(row) is dict and set(row) == set(labels), "NESTED_LAWS_ROWS")
        record = {label: row[label] for label in scalars}
        for label, fields in children.items():
            child_rows = row[label]
            need(
                type(child_rows) is list
                and all(
                    type(child) is dict and set(child) == set(fields)
                    for child in child_rows
                ),
                "NESTED_LAWS_ROWS",
            )
            record[label] = [
                {field: child[field] for field in fields}
                for child in cast(list[dict[str, Any]], child_rows)
            ]
        ordered.append(record)
    return ordered


def check_nested_laws(records):
    import _pietto_harness_nested_metamorphic as laws

    need(
        type(records) is dict and set(records) == set(laws.NATIVE_LEAVES),
        "NESTED_LAWS_MATRIX",
    )
    pids = []
    for profile, datasets in cast(dict[str, Any], records).items():
        need(
            type(datasets) is dict and set(datasets) == set(laws.NATIVE_DATASETS),
            "NESTED_LAWS_MATRIX",
        )
        leaves = laws.NATIVE_LEAVES[profile]
        members = {member.name: member for member in laws.corpus(leaves)}
        found = {origin: {} for origin in ("live", "bundle")}
        for dataset, programs in cast(dict[str, Any], datasets).items():
            need(
                type(programs) is dict
                and set(programs) == set(laws.NATIVE_PROGRAMS[profile]),
                "NESTED_LAWS_MATRIX",
            )
            for name, origins in cast(dict[str, Any], programs).items():
                need(
                    type(origins) is dict and set(origins) == set(found),
                    "NESTED_LAWS_MATRIX",
                )
                for origin, record in cast(dict[str, Any], origins).items():
                    value = result(record, "NESTED_LAWS_RECORD")
                    need(
                        value.get("origin") == origin
                        and value.get("project_absent") is (origin == "bundle"),
                        "NESTED_LAWS_ORIGIN",
                    )
                    pid = value.get("pid")
                    need(type(pid) is int and pid > 0, "NESTED_LAWS_PROCESS")
                    pids.append(pid)
                    rows = _nested_law_rows(value, members[name], leaves)
                    outcome = outcome_of(value, "NESTED_LAWS_OUTCOME")
                    need(
                        outcome.get("end") == "COMPLETE"
                        and outcome.get("source") == "EOF"
                        and outcome.get("transaction") == "COMMIT_ACK"
                        and outcome.get("cleanup") == "CLOSED"
                        and outcome.get("primary") is None
                        and outcome.get("cleanup_failures") == []
                        and type(outcome.get("rows")) is int
                        and outcome["rows"] == len(rows),
                        "NESTED_LAWS_OUTCOME",
                    )
                    check_effects(value, "NESTED_LAWS")
                    found[origin][name, dataset] = rows
        for actual in found.values():
            try:
                laws.native_verdicts(actual, profile)
            except ValueError:
                raise Rejected("NESTED_LAWS_VERDICT") from None
    need(len(set(pids)) == len(pids), "NESTED_LAWS_PROCESS")


def check_nested_saved(entry, name):
    """Three independent processes preserve one complete durable parent stream."""
    import re
    import _pietto_execution_nested_oracle as oracle

    def natural(value: Any) -> bool:
        return type(value) is int and value >= 0

    def digest(value: Any) -> bool:
        return type(value) is str and re.fullmatch(r"[0-9a-f]{64}", value) is not None

    def schema_shape(value: Any) -> bool:
        return type(value) is list and all(
            type(field) is list
            and len(field) == 3
            and type(field[0]) is str
            and type(field[1]) is str
            and type(field[2]) is bool
            for field in value
        )

    def numeric_rows(value: Any) -> bool:
        return type(value) is list and all(
            type(row) is list and all(natural(item) for item in row) for row in value
        )

    need(
        type(entry) is dict and set(entry) == {"save", "r1", "export"}, "SAVED_RECORDS"
    )
    saved, replayed, exported = (
        result(entry[k], "SAVED_" + k.upper()) for k in ("save", "r1", "export")
    )
    if name == "all_leaves":
        program = oracle.program("C1_closed", oracle.LEAVES)
        assert isinstance(program.spec, oracle.Collect)
        let = program.spec.lets[0]
        labels = ("id", *_fields(oracle.LEAVES))
        child = ", ".join(
            label + ": " + NATIVE_TYPES[label] + (" not null" if label == "id" else "")
            for label in labels
        )
        schema = [
            ["id", "int64", True],
            [let.name, "list<item: struct<" + child + "> not null>", False],
        ]
        values: Any = _untag(saved.get("rows"))
        need(
            type(values) is list
            and all(
                type(row) is dict
                and set(row) == {"id", let.name}
                and type(row[let.name]) is list
                for row in values
            ),
            "SAVED_ROWS",
        )
        ordered = []
        for row in cast(list[dict[str, Any]], values):
            need(
                all(
                    type(child_row) is dict and set(child_row) == set(labels)
                    for child_row in row[let.name]
                ),
                "SAVED_ROWS",
            )
            ordered.append(
                {
                    "id": row["id"],
                    let.name: [
                        {label: child_row[label] for label in labels}
                        for child_row in row[let.name]
                    ],
                }
            )
        expected = oracle.expected("C1_closed", "FULL", oracle.LEAVES)
        need(not oracle.check(ordered, expected), "SAVED_ROWS")
        count = sum(segment.take for segment in expected)
    else:
        need(name in ("retained", "empty"), "SAVED_CASE")
        schema, rows = composed_expectation(outer=False)
        rows = [] if name == "empty" else rows
        need(
            type(saved.get("rows")) is list
            and Counter(json.dumps(row, sort_keys=True) for row in saved["rows"])
            == Counter(json.dumps(row, sort_keys=True) for row in rows),
            "SAVED_ROWS",
        )
        count = len(rows)
    need(
        schema_shape(saved.get("schema"))
        and saved.get("schema") == schema
        and saved.get("origin") == "bundle",
        "SAVED_SCHEMA",
    )
    terminal = saved.get("save")
    need(
        type(terminal) is list
        and len(terminal) == 3
        and terminal[:2] == ["COMPLETED", "RELEASED"]
        and terminal[2] is True,
        "SAVED_TERMINAL",
    )
    ranges = [[i, min(i + 2, count)] for i in range(0, count, 2)] or [[0, 0]]
    snapshot = saved.get("snapshot")
    need(
        type(snapshot) is dict
        and natural(snapshot.get("frontier"))
        and numeric_rows(snapshot.get("committed")),
        "SAVED_SNAPSHOT",
    )
    need(
        snapshot
        == {
            "frontier": count,
            "committed": ranges,
            "holes": [],
        },
        "SAVED_SNAPSHOT",
    )
    descriptor: Any = saved.get("saved")
    need(
        type(descriptor) is dict
        and set(descriptor)
        == {
            "root",
            "identity",
            "job",
            "generation",
            "checkpoint",
            "frontier",
            "pin",
            "producer",
            "compatibility",
            "project",
        },
        "SAVED_DESCRIPTOR",
    )
    for key, prefix in (
        ("identity", "ws"),
        ("job", "job"),
        ("generation", "gen"),
        ("checkpoint", "ckp"),
    ):
        identity = descriptor[key]
        need(
            type(identity) is str
            and re.fullmatch(prefix + r"-[0-9a-f]{32}", identity) is not None,
            "SAVED_IDENTITY",
        )
    need(
        natural(descriptor["frontier"])
        and descriptor["frontier"] == count
        and all(digest(descriptor[k]) for k in ("pin", "producer", "compatibility")),
        "SAVED_TRUST",
    )
    need(
        saved.get("bundle")
        == {key: descriptor[key] for key in ("pin", "producer", "compatibility")},
        "SAVED_TRUST",
    )
    pids = [value.get("pid") for value in (saved, replayed, exported)]
    need(
        all(type(pid) is int and pid > 0 for pid in pids) and len(set(pids)) == 3,
        "SAVED_PROCESSES",
    )
    for value in (saved, replayed, exported):
        need(value.get("project_absent") is True, "SAVED_SOURCE_ABSENT")
        need(
            value.get("after", {}).get("threads") == ["MainThread"]
            and value.get("before", {}).get("files")
            == value.get("after", {}).get("files")
            == {"cwd": [], "home": [], "tmp": []},
            "SAVED_EFFECTS",
        )
    for value in (replayed, exported):
        need(
            schema_shape(value.get("schema")) if count else value.get("schema") is None,
            "SAVED_SCHEMA",
        )
        need(
            type(value.get("sizes")) is list
            and all(natural(size) for size in value["sizes"])
            and numeric_rows(value.get("spans")),
            "SAVED_DELIVERY",
        )
        need(
            value.get("drivers") == ["pyarrow"]
            and value.get("rows") == saved["rows"]
            and value.get("schema") == (schema if count else None)
            and value.get("sizes") == [1] * count,
            "SAVED_DELIVERY",
        )
    if name == "all_leaves":
        import _pietto_harness_nested_metamorphic as laws

        member = next(
            member
            for member in laws.corpus(oracle.LEAVES)
            if member.name == "C1_closed"
        )
        for value in (saved, replayed, exported):
            reports = laws.law_verdicts(
                {("C1_closed", "FULL"): _nested_law_rows(value, member, oracle.LEAVES)},
                oracle.LEAVES,
            )
            need(
                all(verdict.value != laws.VIOLATED for verdict in reports.values())
                and {
                    key[2]
                    for key, verdict in reports.items()
                    if verdict.value == laws.HOLDS
                }
                >= {"C-CLOSED", "O-SORTED"},
                "SAVED_LAWS",
            )
    end = replayed.get("end")
    need(
        type(end) is list and len(end) == 3 and natural(end[1]) and natural(end[2]),
        "SAVED_ACK",
    )
    need(
        replayed.get("spans") == [[i, i + 1] for i in range(count)]
        and end == ["SAVED_SCOPE_EXHAUSTED", count, count],
        "SAVED_ACK",
    )
    operations = replayed.get("operations")
    need(
        type(operations) is list
        and len(operations) == 2 * count + 3
        and len(set(operations)) == len(operations)
        and all(
            type(v) is str and re.fullmatch(r"op-[0-9a-f]{32}", v) is not None
            for v in operations
        ),
        "SAVED_OPERATIONS",
    )
    need(
        exported.get("spans") == []
        and exported.get("operations") == []
        and exported.get("end") == "SCOPE_EXHAUSTED",
        "SAVED_EXPORT_END",
    )
    tables = {
        "operation",
        "consumer",
        "acknowledgement",
        "replay_session",
        "runtime_owner",
        "admission",
        "admission_settlement",
    }
    for value in (replayed, exported):
        for key in ("before_control", "after_control"):
            state: Any = value.get(key)
            need(
                type(state) is dict
                and set(state) == {"tables", "files"}
                and type(state["tables"]) is dict
                and set(state["tables"]) == tables
                and type(state["files"]) is dict
                and bool(state["files"]),
                "SAVED_CONTROL",
            )
            need(
                all(
                    type(item) is list
                    and len(item) == 2
                    and natural(item[0])
                    and digest(item[1])
                    for item in cast(dict[str, Any], state["tables"]).values()
                ),
                "SAVED_CONTROL",
            )
            for path, item in cast(dict[str, Any], state["files"]).items():
                need(
                    type(path) is str
                    and type(item) is list
                    and len(item) == 3
                    and natural(item[0])
                    and item[0] in (4, 8)
                    and natural(item[1]),
                    "SAVED_FILES",
                )
                need(
                    item[2] is None
                    if item[0] == 4 or path.endswith("-shm")
                    else digest(item[2]),
                    "SAVED_FILES",
                )
    increments = {
        "operation": 2 * count + 3,
        "consumer": 1,
        "replay_session": 1,
        "acknowledgement": count,
    }
    for table in tables:
        before = replayed["before_control"]["tables"][table]
        after = replayed["after_control"]["tables"][table]
        change = increments.get(table, 0)
        need(
            after[0] == before[0] + change
            and (after[1] != before[1] if change else after == before),
            "SAVED_DURABLE_ACK",
        )
    need(
        exported["before_control"]
        == replayed["after_control"]
        == exported["after_control"],
        "SAVED_EXPORT_WRITES",
    )


MANUAL_FAILURES = [["PIE-R5001", "transaction", "ExecutionError"]]
# libpq's cancel_safe reading the relay's close of the cancel connection as
# a failure (R-W9-61).
CANCEL_FAILURE = ["PIE-R5001", "cancel", "OperationalError"]


def check_manual_cancel(record: Any) -> None:
    """One blocked public statement cancelled by the controller's call."""
    manual = record or {}
    manual_result = manual.get("result") or {}
    manual_outcome = manual_result.get("outcome") or {}
    need(
        manual.get("returncode") == 0
        and manual.get("blocked") == [["active", "Lock"]]
        and manual_result.get("cancel_return") is True
        and (manual_result.get("code"), manual_result.get("detail"))
        == ("PIE-R3009", None)
        and manual_result.get("shown") is False
        and manual_result.get("chained") is False
        and (
            manual_outcome.get("end"),
            manual_outcome.get("transaction"),
            manual_outcome.get("cleanup"),
        )
        == ("CANCELLED", "UNKNOWN", "FAILED")
        and manual_outcome.get("remote") == "REMOTE_QUIESCENCE_UNCONFIRMED"
        and manual_outcome.get("cancel") == [True, True, True]
        and manual_outcome.get("cleanup_failures") == MANUAL_FAILURES,
        "MANUAL_CANCEL",
    )


# PC2.02: each route that exports or saves a record refuses a schema-4 package
# root's query: [code, detail, password shown, chained].
PACKAGE_ROOT_REFUSALS = {
    name: ["PIE-R1004", "PACKAGE_ROOT_ENTRY", False, False]
    for name in ("export_bundle", "save", "save_recoverable", "recover", "relay_live")
}


def check_package_root(report: Any, bind: Any) -> None:
    """A schema-4 package root of the example runs on postgres_rows and
    postgres_adbc as its schema-2 twin does, and the five routes that export
    or save a record refuse it with no workspace, sink or server effect."""
    rows = result(report.get("package_root_rows"), "PACKAGE_ROOT_ROWS")
    keys = ("origin", "unopened", "schema", "schema_preopen", "rows", "outcome")
    need(
        [rows.get(k) for k in keys] == [bind.get(k) for k in keys], "PACKAGE_ROOT_ROWS"
    )
    check_effects(rows, "PACKAGE_ROOT_ROWS")
    adbc = result(report.get("package_root_adbc"), "PACKAGE_ROOT_ADBC").get("rows")
    adbc = adbc if type(adbc) is dict else {}
    outcome = outcome_of(adbc, "PACKAGE_ROOT_ADBC")
    need(
        [adbc.get(k) for k in ("route", "sslmode", "schema", "rows")]
        == ["postgres_adbc", "require", DEMO_SCHEMA, ROWS]
        and [outcome.get(k) for k in ("end", "source", "transaction", "delivery")]
        == ["COMPLETE", "EOF", "COMMIT_ACK", "COMPLETE"]
        and [outcome.get(k) for k in ("rows", "primary", "cleanup_failures")]
        == [4, None, []],
        "PACKAGE_ROOT_ADBC",
    )
    record = report.get("package_root")
    value = result(record, "PACKAGE_ROOT")
    need(value.get("facts") == [True] * 10, "PACKAGE_ROOT_FACTS")
    need(value.get("refusals") == PACKAGE_ROOT_REFUSALS, "PACKAGE_ROOT_REFUSALS")
    need(
        type(value.get("before")) is dict
        and value.get("after") == value.get("before")
        and value.get("sink") is False,
        "PACKAGE_ROOT_EFFECT",
    )
    need(
        (record.get("witness") or {}).get("wire") == []
        and witness_statements(record) == [],
        "PACKAGE_ROOT_SERVER",
    )


def check_postgres(report: Any) -> Any:
    check_nested_laws(report.get("nested_laws"))
    check_install(
        report.get("install", {}), ("execute-postgres", "execute-postgres-adbc")
    )
    check_server(report.get("server") or {})
    saved = report.get("nested_saved")
    need(
        type(saved) is dict and set(saved) == {"retained", "all_leaves", "empty"},
        "SAVED_CASES",
    )
    for name, entry in saved.items():
        check_nested_saved(entry, name)
    check_example(report.get("example"))
    check_example(report.get("example_loopback"))
    bind = result(report.get("bind_safe"), "BIND_SAFE")
    need(bind.get("schema") == DEMO_SCHEMA, "RESULT_SCHEMA")
    preopen = bind.get("schema_preopen") or {}
    need(
        preopen.get("closed") is False
        and preopen.get("end") == "NOT_STARTED"
        and preopen.get("loaded") == ["pyarrow"],
        "RESULT_SCHEMA_PREOPEN",
    )
    need(bind.get("rows") == sorted(ROWS), "BIND_SAFE_ROWS")
    outcome = outcome_of(bind, "BIND_SAFE")
    need(
        (outcome["end"], outcome["transaction"], outcome["cleanup"], outcome["rows"])
        == ("COMPLETE", "COMMIT_ACK", "CLOSED", 4),
        "BIND_SAFE_END",
    )
    check_effects(bind, "BIND_SAFE")
    empty = result(report.get("schema_empty"), "EMPTY_RESULT")
    need(empty.get("schema") == DEMO_SCHEMA and empty.get("rows") == [], "EMPTY_RESULT")
    need(
        empty.get("schema_preopen") == preopen,
        "EMPTY_RESULT_PREOPEN",
    )
    empty_outcome = outcome_of(empty, "EMPTY_RESULT")
    need(
        (empty_outcome["end"], empty_outcome["transaction"], empty_outcome["rows"])
        == ("COMPLETE", "COMMIT_ACK", 0),
        "EMPTY_RESULT",
    )
    check_package_root(report, bind)
    for key, name in (
        ("unnest_cross", "U1_cross"),
        ("unnest_inner", "U2_inner_true"),
        ("unnest_left", "U4_left_true"),
        ("unnest_left_on", "U5_left_v_gt_10"),
        ("unnest_bundle", "U4_left_true"),
    ):
        check_unnest(report.get(key), name, bundle=key == "unnest_bundle")
    for key, name, leaves, bundle in (
        ("unnest_float_decimal", "U1_cross", ("Int", "Float", "Decimal"), False),
        (
            "unnest_temporal",
            "U2_inner_true",
            ("Int", "Date", "Timestamp", "UUID"),
            False,
        ),
        (
            "unnest_full_bundle",
            "U4_left_true",
            ("Int", "Bool", "Text", "Float", "Decimal", "Date", "Timestamp", "UUID"),
            True,
        ),
    ):
        check_unnest(report.get(key), name, leaves, bundle=bundle)
    check_unnest(
        report.get("unnest_decimal256"),
        "U1_cross",
        ("Int", "Decimal"),
        decimal256=True,
    )
    for key, name, leaves, bundle in (
        ("nested_float_decimal", "C2_captured", ("Int", "Float", "Decimal"), False),
        ("nested_temporal", "C2_captured", ("Int", "Date", "Timestamp", "UUID"), False),
        (
            "nested_full_bundle",
            "C1_closed",
            ("Int", "Bool", "Text", "Float", "Decimal", "Date", "Timestamp", "UUID"),
            True,
        ),
    ):
        check_oracle_nested(report.get(key), name, leaves, bundle=bundle)
    check_composed_nested(report.get("nested_retained_bundle"), outer=False)
    check_composed_nested(report.get("nested_outer_null"), outer=True)
    check_composed_nested(
        report.get("nested_grouped_parameter_bundle"), outer=False, grouped=True
    )
    unnest_limit = result(report.get("unnest_limit"), "UNNEST_LIMIT")
    unnest_outcome = outcome_of(unnest_limit, "UNNEST_LIMIT")
    # Refused at admission: the statement itself is never submitted.
    need(
        (
            unnest_limit.get("code"),
            unnest_limit.get("detail"),
            unnest_outcome["primary"],
        )
        == (
            "PIE-R3004",
            "POSTGRES_SOURCE_RESOURCE_LIMIT",
            [
                "PIE-R3004",
                "POSTGRES_SOURCE_RESOURCE_LIMIT",
                "admission",
                None,
                "ExecutionError",
            ],
        ),
        "UNNEST_LIMIT",
    )
    need(
        (
            unnest_outcome.get("end"),
            unnest_outcome.get("transaction"),
            unnest_outcome.get("cleanup"),
            unnest_outcome.get("rows"),
            unnest_outcome.get("batches"),
        )
        == ("FAILED", "ROLLBACK_ACK", "CLOSED", 0, 0),
        "UNNEST_LIMIT_END",
    )
    check_nested(report.get("nested_captured"), closed=False)
    check_nested(report.get("nested_closed"), closed=True)
    check_nested(report.get("nested_bundle"), closed=True, bundle=True)
    nested_stopped = result(report.get("nested_stopped"), "NESTED_STOPPED")
    need(nested_stopped.get("schema") == NESTED_SCHEMA, "NESTED_STOPPED_SCHEMA")
    nested_stop_outcome = outcome_of(nested_stopped, "NESTED_STOPPED")
    need(
        nested_stopped.get("first_rows") > 0
        and (
            nested_stop_outcome.get("end"),
            nested_stop_outcome.get("transaction"),
            nested_stop_outcome.get("primary"),
        )
        == ("STOPPED_EARLY", "ROLLBACK_ACK", None),
        "NESTED_STOPPED",
    )
    check_effects(nested_stopped, "NESTED_STOPPED")
    nested_cancelled = result(report.get("nested_cancelled"), "NESTED_CANCEL")
    nested_cancel_outcome = outcome_of(nested_cancelled, "NESTED_CANCEL")
    need(
        nested_cancelled.get("cancel_return") is True
        and (nested_cancelled.get("code"), nested_cancelled.get("detail"))
        == ("PIE-R3009", None)
        and nested_cancelled.get("shown") is False
        and nested_cancelled.get("chained") is False
        and (
            nested_cancel_outcome.get("end"),
            nested_cancel_outcome.get("transaction"),
            nested_cancel_outcome.get("cancel"),
        )
        == ("CANCELLED", "NOT_STARTED", [True, False, False]),
        "NESTED_CANCEL",
    )
    nested_refused = result(report.get("nested_refused"), "NESTED_BOUND")
    nested_refusal_outcome = outcome_of(nested_refused, "NESTED_BOUND")
    need(
        nested_refused.get("schema") == NESTED_SCHEMA
        and nested_refused.get("opened") is not True
        and (nested_refused.get("code"), nested_refused.get("detail"))
        == ("PIE-R3004", "POSTGRES_SOURCE_RESOURCE_LIMIT")
        and nested_refused.get("shown") is False
        and nested_refused.get("chained") is False
        and (
            nested_refusal_outcome.get("end"),
            nested_refusal_outcome.get("rows"),
            nested_refusal_outcome.get("batches"),
        )
        == ("FAILED", 0, 0),
        "NESTED_BOUND",
    )
    early = result(report.get("early_stop"), "EARLY_STOP")
    outcome = outcome_of(early, "EARLY_STOP")
    need(early.get("first_rows") == 1, "EARLY_STOP")
    need(
        (outcome["end"], outcome["transaction"], outcome["rows"], outcome["primary"])
        == ("STOPPED_EARLY", "ROLLBACK_ACK", 1, None),
        "EARLY_STOP_END",
    )
    check_effects(early, "EARLY_STOP")
    interrupted = result(report.get("interrupt"), "INTERRUPT")
    interrupted_outcome = outcome_of(interrupted, "INTERRUPT")
    need(
        interrupted.get("reraised") is True
        and (interrupted_outcome.get("end"), interrupted_outcome.get("transaction"))
        == ("FAILED", "ROLLBACK_ACK")
        and (interrupted_outcome.get("primary") or [None])[0] == "PIE-R3008"
        and interrupted_outcome.get("cancel") == [False, False, False],
        "INTERRUPT",
    )
    buffered = result(report.get("native_unlimited"), "NATIVE_BUFFERING")
    limited = result(report.get("native_limited"), "QUERY_LIMIT")
    need(
        buffered.get("delivered_rows") == limited.get("delivered_rows") == 1
        and buffered.get("first_row")
        == limited.get("first_row")
        == [{"id": 2, "label": "two"}]
        # Only the delivered row's bytes, though the query had four rows.
        and buffered.get("bytes") == limited.get("bytes") == 21,
        "NATIVE_BUFFERING",
    )
    need(
        buffered.get("second") == "REFUSED"
        and (buffered.get("failure") or {}).get("code") == "PIE-R3004"
        and (buffered.get("outcome") or {}).get("end") == "FAILED"
        and (buffered.get("outcome") or {}).get("transaction") == "ROLLBACK_ACK"
        and (buffered.get("outcome") or {}).get("rows") == 1
        and (buffered.get("outcome") or {}).get("batches") == 1
        and limited.get("second") == "EOF"
        and (limited.get("outcome") or {}).get("end") == "COMPLETE"
        and (limited.get("outcome") or {}).get("transaction") == "COMMIT_ACK"
        and (limited.get("outcome") or {}).get("rows") == 1
        and (limited.get("outcome") or {}).get("batches") == 1,
        "QUERY_LIMIT",
    )
    check = result(report.get("result_check"), "RESULT_CHECK")
    need(
        (check.get("code"), check.get("detail")) == ("PIE-R3005", "VALUE_DOMAIN"),
        "RESULT_CHECK",
    )
    outcome = outcome_of(check, "RESULT_CHECK")
    need(
        (outcome["end"], outcome["transaction"], outcome["cleanup"])
        == ("FAILED", "ROLLBACK_ACK", "CLOSED"),
        "RESULT_CHECK_END",
    )
    authentication = report.get("authentication") or {}
    need(sorted(authentication) == list(ROLES), "AUTH_DENOMINATOR")
    for role in ROLES:
        value = result(authentication[role], "AUTH_" + role)
        need(
            (value.get("code"), value.get("cause"))
            == ("PIE-R2004", "OperationalError"),
            "AUTH_" + role,
        )
        need(
            value.get("shown") is False and value.get("chained") is False, "CREDENTIAL"
        )
        need(value["outcome"]["transaction"] == "NOT_STARTED", "AUTH_" + role)
    timeout = result(report.get("statement_timeout"), "STATEMENT_TIMEOUT")
    need(
        (timeout.get("code"), timeout.get("sqlstate")) == ("PIE-R3002", "57014"),
        "STATEMENT_TIMEOUT",
    )
    # Only Pietto's limit applies (60 s deadline, no server-side limit for the
    # role). The window, counted from the opened attempt, confirms that this
    # limit of about 10 s ended the statement: without it the deadline would,
    # and a cap of 12 s or more falls outside. The exact 10 000 ms is pinned
    # offline (test_each_statement_is_limited_to_exactly_10_seconds).
    opened = timeout.get("opened")
    need(
        type(opened) is float and 9.5 <= timeout.get("seconds", 0) - opened < 12.0,
        "STATEMENT_TIMEOUT_SECONDS",
    )
    outcome = outcome_of(timeout, "STATEMENT_TIMEOUT")
    need(outcome["end"] == "FAILED", "STATEMENT_TIMEOUT_END")
    need(outcome["primary"][2] == "execute", "STATEMENT_TIMEOUT_PHASE")
    # The aborted transaction is closed with the connection, not rolled back.
    need(
        (outcome["transaction"], outcome["cleanup"], outcome["cleanup_failures"])
        == ("UNKNOWN", "FAILED", [["PIE-R5001", "transaction", "ExecutionError"]]),
        "STATEMENT_TIMEOUT_END",
    )
    check_manual_cancel(report.get("manual_cancel"))
    manual = report.get("manual_cancel") or {}
    # The reader's TLS as the server sees it while the statement waits.
    tls = manual.get("tls") or []
    need(len(tls) == 1 and tls[0][0] is True and tls[0][1] in TLS, "CANCEL_TLS")
    # Through the relay the controller's one CancelRequest reached the server
    # and cancelled the statement. Whether libpq then reports its cancel as
    # sent depends on when the relay's close of the cancel connection reaches
    # it (R-W9-61, set membership as R-W9-58): `cancel_sent` True or False and
    # that cancel's cleanup failure present or absent; every other fact is
    # the direct cancel's, which the check above judges whole.
    wired = report.get("manual_cancel_wire") or {}
    wired_result = wired.get("result") or {}
    wired_outcome = wired_result.get("outcome") or {}
    cancel: Any = wired_outcome.get("cancel")
    need(
        type(cancel) is list
        and len(cancel) == 3
        and type(cancel[1]) is bool
        and wired_outcome.get("cleanup_failures")
        in (MANUAL_FAILURES, [CANCEL_FAILURE, *MANUAL_FAILURES]),
        "MANUAL_CANCEL_WIRE",
    )
    settled = {
        **wired_result,
        "outcome": {
            **wired_outcome,
            "cancel": [cancel[0], True, cancel[2]],
            "cleanup_failures": MANUAL_FAILURES,
        },
    }
    need(
        (wired.get("returncode"), wired.get("blocked"), settled)
        == (0, manual.get("blocked"), manual.get("result")),
        "MANUAL_CANCEL_WIRE",
    )
    need(cancel_requests(wired) == 1, "MANUAL_CANCEL_REQUEST")
    drop: Any = report.get("dropped") or {}
    value: Any = drop.get("result")
    need(drop.get("returncode") == 0 and type(value) is dict, "DROPPED")
    need(value.get("warnings") == [["PIE-R5002", "DROPPED", True]], "DROPPED_WARNING")
    need(drop.get("during") == 1, "DROPPED_SESSION")
    tls = drop.get("tls") or []
    need(len(tls) == 1 and tls[0][0] is True and tls[0][1] in TLS, "ACTUAL_TLS")
    need(2.0 <= (drop.get("exit_delay") or 0) < 30.0, "DROPPED_EXIT_DELAY")
    need(drop.get("after") == 0, "DROPPED_SESSION_LEFT")
    exported = result(report.get("bundle_export"), "BUNDLE_EXPORT")
    check_records(exported.get("records"), "BUNDLE_EXPORT")
    check_steps(report.get("bundle_steps") or {})
    check_bundle_example(report.get("bundle_example"))
    check_consume_example(report.get("consume_example"))
    need((report.get("cleanup") or {}).get("status") == "success", "RESOURCE_CLEANUP")
    return {"family": "postgres", "verdict": "ACCEPTED"}


def check_postgres_adbc_native(report: Any) -> Any:
    """The installed ADBC wheel, not the service-free ADBC consumer profile."""
    check_install(report.get("install", {}), ("execute-postgres-adbc",))
    check_server(report.get("server") or {})
    native = result(report.get("native"), "ADBC_NATIVE")
    need(native.get("after_import") == [], "ADBC_NATIVE_IMPORT")
    expected = [[2, "two"], [2, "two"], [3, "three"], [5, "five"]]
    for name, origin in (("live", "live"), ("bundle", "bundle")):
        value = native.get(name) or {}
        outcome = outcome_of(value, "ADBC_NATIVE_" + name.upper())
        need(
            value.get("origin") == origin
            and value.get("route") == "postgres_adbc"
            and value.get("sslmode") == "require"
            and value.get("schema") == DEMO_SCHEMA
            and value.get("rows") == expected
            and (
                outcome.get("end"),
                outcome.get("source"),
                outcome.get("transaction"),
                outcome.get("delivery"),
                outcome.get("cleanup"),
                outcome.get("rows"),
                outcome.get("batches"),
                outcome.get("cancel"),
                outcome.get("primary"),
                outcome.get("cleanup_failures"),
            )
            == (
                "COMPLETE",
                "EOF",
                "COMMIT_ACK",
                "COMPLETE",
                "LOCAL_CLOSED_REMOTE_UNOBSERVED",
                4,
                1,
                [False, False, False],
                None,
                [],
            ),
            "ADBC_NATIVE_" + name.upper(),
        )
    empty = native.get("empty") or {}
    empty_outcome = outcome_of(empty, "ADBC_EMPTY")
    need(
        empty.get("route") == "postgres_adbc"
        and empty.get("sslmode") == "require"
        and empty.get("schema") == DEMO_SCHEMA
        and empty.get("rows") == []
        and (
            empty_outcome.get("end"),
            empty_outcome.get("source"),
            empty_outcome.get("transaction"),
            empty_outcome.get("delivery"),
            empty_outcome.get("cleanup"),
            empty_outcome.get("rows"),
            empty_outcome.get("batches"),
            empty_outcome.get("cancel"),
            empty_outcome.get("primary"),
            empty_outcome.get("cleanup_failures"),
        )
        == (
            "COMPLETE",
            "EOF",
            "COMMIT_ACK",
            "COMPLETE",
            "LOCAL_CLOSED_REMOTE_UNOBSERVED",
            0,
            0,
            [False, False, False],
            None,
            [],
        ),
        "ADBC_EMPTY",
    )
    bounded = native.get("bounded") or {}
    bounded_outcome = outcome_of(bounded, "ADBC_BOUNDED")
    need(
        bounded.get("route") == "postgres_adbc"
        and bounded.get("sslmode") == "require"
        and bounded.get("schema") == DEMO_SCHEMA
        and bounded.get("rows") == [[2, "two"]]
        and (
            bounded_outcome.get("end"),
            bounded_outcome.get("source"),
            bounded_outcome.get("transaction"),
            bounded_outcome.get("delivery"),
            bounded_outcome.get("cleanup"),
            bounded_outcome.get("rows"),
            bounded_outcome.get("batches"),
            bounded_outcome.get("cancel"),
            bounded_outcome.get("primary"),
            bounded_outcome.get("cleanup_failures"),
        )
        == (
            "COMPLETE",
            "EOF",
            "COMMIT_ACK",
            "COMPLETE",
            "LOCAL_CLOSED_REMOTE_UNOBSERVED",
            1,
            1,
            [False, False, False],
            None,
            [],
        ),
        "ADBC_BOUNDED",
    )
    early = native.get("early") or {}
    need(
        native.get("early_rows") == [{"id": 2, "label": "two"}]
        and (
            early.get("end"),
            early.get("source"),
            early.get("transaction"),
            early.get("delivery"),
            early.get("cleanup"),
            early.get("rows"),
            early.get("batches"),
            early.get("cancel"),
            early.get("primary"),
            early.get("cleanup_failures"),
        )
        == (
            "STOPPED_EARLY",
            "EARLY_CLOSE",
            "ROLLBACK_ACK",
            "INCOMPLETE",
            "LOCAL_CLOSED_REMOTE_UNOBSERVED",
            1,
            1,
            [False, False, False],
            None,
            [],
        )
        and early.get("remote") == "TRANSACTION_ACK",
        "ADBC_EARLY_CLOSE",
    )
    cancelled = native.get("cancelled") or {}
    cancelled_outcome = outcome_of(cancelled, "ADBC_CANCEL")
    need(
        cancelled.get("cancel_return") is True
        and cancelled.get("closed") is True
        and (cancelled.get("code"), cancelled.get("detail")) == ("PIE-R3009", None)
        and cancelled.get("shown") is False
        and cancelled.get("chained") is False
        and (
            cancelled_outcome.get("end"),
            cancelled_outcome.get("source"),
            cancelled_outcome.get("transaction"),
            cancelled_outcome.get("delivery"),
            cancelled_outcome.get("cleanup"),
            cancelled_outcome.get("remote"),
            cancelled_outcome.get("rows"),
            cancelled_outcome.get("batches"),
            cancelled_outcome.get("cancel"),
            cancelled_outcome.get("primary"),
            cancelled_outcome.get("cleanup_failures"),
        )
        == (
            "CANCELLED",
            "FAILED",
            "NOT_STARTED",
            "FAILED",
            "LOCAL_CLOSED_REMOTE_UNOBSERVED",
            "REMOTE_QUIESCENCE_UNCONFIRMED",
            0,
            0,
            [True, False, False],
            ["PIE-R3009", None, None, None, None],
            [],
        ),
        "ADBC_CANCEL",
    )
    check_adbc_qualification(report.get("native"))
    check_adbc_active(
        report.get("active_cancel"),
        terminal="CANCELLED",
        code="PIE-R3009",
        reason="ADBC_ACTIVE_CANCEL",
    )
    check_adbc_active(
        report.get("active_server_timeout"),
        terminal="FAILED",
        code="PIE-R3002",
        reason="ADBC_ACTIVE_SERVER_TIMEOUT",
        manual=False,
    )
    driver = native.get("driver") or {}
    need(
        driver.get("postgresql_version") == driver.get("manager_version") == "1.13.0"
        and all(
            driver.get(name) is True
            for name in (
                "library_record",
                "module_record",
                "module_in_prefix",
                "library_in_prefix",
                "library_exists",
            )
        )
        and all(
            type(driver.get(name)) is str
            for name in ("prefix", "module", "manager_module", "library")
        )
        and driver["library"].endswith(
            "adbc_driver_postgresql/libadbc_driver_postgresql.so"
        ),
        "ADBC_DRIVER_RECORD",
    )
    # The one driver library the process mapped is the prefix's recorded file.
    need(native.get("mapped") == [driver["library"]], "ADBC_DRIVER_MAPPED")
    authentication = report.get("authentication") or {}
    methods = ("trust", "password", "md5", "gss", "sspi")
    need(sorted(authentication) == sorted(methods), "ADBC_AUTH_DENOMINATOR")
    for method in methods:
        record = authentication[method]
        value = result(record, "ADBC_AUTH_" + method)
        outcome = outcome_of(value, "ADBC_AUTH_" + method)
        stub = record.get("stub") or {}
        events = stub.get("events") or []
        need(
            value.get("after_import") == []
            and value.get("unopened") == [[], "NOT_STARTED", False]
            and value.get("code") == "PIE-R2004"
            and value.get("shown") is False
            and value.get("chained") is False
            # The driver package is found, never imported, and the manager is
            # built into the wheel (l5depsdrop).
            and value.get("after_open") == ["pyarrow"]
            and (
                outcome.get("end"),
                outcome.get("source"),
                outcome.get("transaction"),
                outcome.get("delivery"),
                outcome.get("cleanup"),
                outcome.get("rows"),
                outcome.get("batches"),
                outcome.get("cancel"),
                outcome.get("primary"),
                outcome.get("cleanup_failures"),
            )
            == (
                "FAILED",
                "FAILED",
                "NOT_STARTED",
                "FAILED",
                "LOCAL_CLOSED_REMOTE_UNOBSERVED",
                0,
                0,
                [False, False, False],
                ["PIE-R2004", None, "admission", None, "OperationalError"],
                [],
            )
            and stub.get("startup") == ["pietto_reader", "phase66"]
            and events
            and events[0] == ["startup", "pietto_reader", "phase66"]
            and stub.get("replied") is False
            and not any(event[0] == "reply" for event in events),
            "ADBC_AUTH_" + method,
        )
    ambient = report.get("ambient") or {}
    names = ("SSLKEYLOGFILE", "OPENSSL_CONF", "OPENSSL_MODULES")
    need(sorted(ambient) == sorted(names), "ADBC_NATIVE_AMBIENT_DENOMINATOR")
    for name in names:
        record = ambient[name]
        value = result(record, "ADBC_NATIVE_AMBIENT_" + name)
        need(
            value.get("after_import") == []
            and (value.get("code"), value.get("detail"))
            == ("PIE-R2003", "EXECUTION_AMBIENT_CONNECTION_PROFILE")
            and value.get("shown") is False
            and value.get("chained") is False
            and value.get("after_open") == []
            and record.get("connected") is False
            and record.get("keylog_created") is False,
            "ADBC_NATIVE_AMBIENT_" + name,
        )
    need((report.get("cleanup") or {}).get("status") == "success", "RESOURCE_CLEANUP")
    return {"family": "postgres_adbc_native", "verdict": "ACCEPTED"}


def check_adbc_qualification(record: Any) -> None:
    """Each of the five executions qualifies its source on the server, in its
    read-only repeatable-read transaction, before the query runs."""
    qualified = 0
    for session in (record.get("witness") or {}).get("log") or []:
        statements = witness_statements({"witness": {"log": [session]}})
        if [ADBC_QUALIFY, "$1 = 'fixture', $2 = 'items'"] not in statements:
            continue
        at = statements.index([ADBC_QUALIFY, "$1 = 'fixture', $2 = 'items'"])
        need(
            session[0] == "pietto_reader"
            and statements[0]
            == ["BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY", None]
            and any(sql.startswith('WITH "p0"') for sql, _ in statements[at:]),
            "ADBC_QUALIFICATION",
        )
        qualified += 1
    need(qualified == 5, "ADBC_QUALIFICATION")


def cancel_requests(record: Any) -> int:
    """The CancelRequests that reached the server through the relay."""
    witness = record.get("witness") if type(record) is dict else None
    wire: Any = witness.get("wire") if type(witness) is dict else None
    need(type(wire) is list, "WITNESS_WIRE")
    return sum(
        connection.get("first", [None])[-1:] == [["cancel"]] for connection in wire
    )


def check_adbc_active(
    record: Any, *, terminal: str, code: str, reason: str, manual=True
) -> None:
    """The route's query active on the server, never merely the worker's
    declared purpose."""
    need(type(record) is dict and record.get("returncode") == 0, reason)
    # A manual cancel sends one CancelRequest; the server's timeout none.
    need(cancel_requests(record) == int(manual), reason + "_CANCEL_REQUEST")
    need(
        record.get("blocked") == [["active", "Lock"]]
        and type(record.get("attempt")) is str
        and bool(record["attempt"]),
        reason + "_BARRIER",
    )
    value = result(record, reason)
    need(
        record.get("active")
        == {
            "attempt": record["attempt"],
            "closed": False,
            "statement": ADBC_ACTIVE_STATEMENT,
        }
        and value.get("active") == {"attempt": record["attempt"], "closed": False},
        reason + "_STATEMENT",
    )
    outcome = outcome_of(value, reason)
    primary = outcome.get("primary") or []
    cleanup = outcome.get("cleanup")
    failures = outcome.get("cleanup_failures")
    need(
        value.get("closed") is True
        and value.get("raised") == "AttemptFailed"
        and (
            value.get("cancel_return") is True
            if manual
            else "cancel_return" not in value
        )
        and (
            outcome.get("end"),
            outcome.get("source"),
            outcome.get("transaction"),
            outcome.get("delivery"),
            outcome.get("remote"),
            outcome.get("rows"),
            outcome.get("batches"),
            outcome.get("cancel"),
        )
        == (
            terminal,
            "FAILED",
            "UNKNOWN",
            "FAILED",
            "REMOTE_QUIESCENCE_UNCONFIRMED",
            0,
            0,
            [True, True, True] if manual else [False, False, False],
        )
        and cleanup
        in (
            "FAILED_REMOTE_UNOBSERVED",
            "LOCAL_CLOSED_REMOTE_UNOBSERVED",
        )
        and type(primary) is list
        and len(primary) == 5
        and primary[0] == code
        and (manual or primary[3] == "57014")
        and type(failures) is list
        and all(type(failure) is list and len(failure) == 3 for failure in failures)
        and value.get("late_cancel_return") is True
        and value.get("outcome_after_late") == outcome,
        reason,
    )


# The TLS cells (the probe's TLS_CELLS): the certificate the server presents,
# the caller's sslmode and its CA file; `tls_material` makes them at run time.
TLS_CELLS = {
    "require": ("server", "require", None),
    "verified": ("server", "require", "ca"),
    "wrong_ca": ("server", "require", "other_ca"),
    "disable": ("server", "disable", None),
    "mismatch": ("elsewhere", "require", "ca"),
    "common_name": ("common", "require", "ca"),
}
TLS_MATERIAL = [
    "ca",
    "common",
    "elsewhere",
    "localhost",
    "other_ca",
    "other_ip",
    "server",
]
# Per route: the cleanup word of an attempt that ended, and the reader's
# sessions per attempt as the server logs them (the ADBC driver opens two).
TLS_ROUTES = {
    "postgres_rows": ("CLOSED", 1),
    "postgres_adbc": ("LOCAL_CLOSED_REMOTE_UNOBSERVED", 2),
}
TLS_PROTOCOL = re.compile(r" SSL enabled \(protocol=([^,)]+)")
# The cells that connect on 0.2.3 (CPython 3.13.13, psycopg 3.3.9 and the ADBC
# driver over libpq, PostgreSQL 18.6; captured 2026-12-08); every other cell is
# refused with PIE-R2004 before any startup message reaches the server.
TLS_CONNECTS = {"require", "verified", "disable", "common_name"}
# Registered differences of the native build: the cell, its register row, and
# the cell whose facts it has instead (the same refusal).
TLS_REGISTERED = {"common_name/postgres_rows": ("RG-SW-23", "mismatch/postgres_rows")}


def tls_expected(cell: str, route: str) -> Any:
    """0.2.3's facts of one cell."""
    cleanup, sessions = TLS_ROUTES[route]
    if cell in TLS_CONNECTS:
        outcome = {
            "batches": 1,
            "cleanup": cleanup,
            "cleanup_failures": [],
            "delivery": "COMPLETE",
            "end": "COMPLETE",
            "primary": None,
            "remote": "TRANSACTION_ACK",
            "rows": 4,
            "source": "EOF",
            "transaction": "COMMIT_ACK",
        }
        protocol = None if TLS_CELLS[cell][1] == "disable" else "TLSv1.3"
        result = {"outcome": outcome, "route": route, "rows": ROWS}
        return {"result": result, "readers": [protocol] * sessions}
    primary = ["PIE-R2004", None, "admission", None, "OperationalError"]
    outcome = {
        "batches": 0,
        "cleanup": cleanup,
        "cleanup_failures": [],
        "delivery": "FAILED",
        "end": "FAILED",
        "primary": primary,
        "remote": "REMOTE_QUIESCENCE_UNCONFIRMED",
        "rows": 0,
        "source": "FAILED",
        "transaction": "NOT_STARTED",
    }
    refused = {
        "cause": "OperationalError",
        "chained": False,
        "code": "PIE-R2004",
        "detail": None,
        "outcome": outcome,
        "shown": False,
        "sqlstate": None,
    }
    return {"result": {"refused": refused, "route": route}, "readers": []}


def tls_facts(record: Any, reason: str) -> Any:
    """The worker's public result and, from the server log, the TLS protocol
    of each reader session (None without TLS); no other user's session."""
    value = result(record, reason)
    log = (record.get("witness") or {}).get("log")
    need(type(log) is list, reason)
    readers = []
    for user, entries in cast(list[Any], log):
        need(user in ("pietto_reader", "[unknown]"), reason + "_SESSION")
        if user == "pietto_reader":
            authorized = [
                m for _s, m in entries if m.startswith("connection authorized:")
            ]
            need(len(authorized) == 1, reason + "_SESSION")
            protocol = TLS_PROTOCOL.search(authorized[0])
            readers.append(protocol and protocol.group(1))
    return {"result": value, "readers": readers}


def check_postgres_tls(report: Any) -> Any:
    """Both routes' TLS profiles against the server's real certificates: the
    cells equal 0.2.3's facts but the registered ones; a refused cell never
    reaches the startup message, so no user name or password leaves."""
    check_install(
        report.get("install", {}), ("execute-postgres", "execute-postgres-adbc")
    )
    check_server(report.get("server") or {})
    certificates = report.get("certificates") or {}
    need(sorted(certificates) == TLS_MATERIAL, "TLS_MATERIAL")
    need(all(hex64(value) for value in certificates.values()), "TLS_MATERIAL")
    need(
        report.get("served")
        == {name: certificates[name] for name in ("server", "elsewhere", "common")},
        "TLS_SERVED",
    )
    cells = report.get("cells") or {}
    names = [cell + "/" + route for cell in TLS_CELLS for route in TLS_ROUTES]
    need(sorted(cells) == sorted(names), "TLS_CELLS")
    native = not str((report.get("context") or {}).get("wheel")).endswith(
        "-py3-none-any.whl"
    )
    registered = []
    for name in names:
        reason = "TLS_" + name.replace("/", "_").upper()
        need(cells[name].get("cell") == list(TLS_CELLS[name.split("/")[0]]), reason)
        facts = tls_facts(cells[name], reason)
        if native and name in TLS_REGISTERED:
            row, instead = TLS_REGISTERED[name]
            need(facts == tls_facts(cells[instead], reason), reason + "_" + row)
            registered.append(row)
            continue
        need(facts == tls_expected(*name.split("/")), reason)
    need((report.get("cleanup") or {}).get("status") == "success", "RESOURCE_CLEANUP")
    return {"family": "postgres_tls", "verdict": "ACCEPTED", "registered": registered}


def check(report: Any) -> Any:
    need(type(report) is dict and report.get("format") == FORMAT, "ENVELOPE")
    family = report.get("family")
    need(
        family
        in (
            "consumer",
            "mysql",
            "postgres",
            "postgres_adbc",
            "postgres_adbc_native",
            "postgres_tls",
        ),
        "ENVELOPE",
    )
    family = cast(str, family)
    if "offline_resources" in report:
        from pathlib import Path
        from _pietto_target_conformance_resources import verify_offline_evidence

        target = "mysql" if family == "mysql" else "postgres"
        pin = json.loads(
            Path(__file__).with_name("phase66_target_pins.json").read_text()
        )["targets"][target]
        need(
            verify_offline_evidence(report["offline_resources"], target, pin),
            "OFFLINE_RESOURCES",
        )
    return {
        "consumer": check_consumer,
        "mysql": check_mysql,
        "postgres": check_postgres,
        "postgres_adbc": check_postgres_adbc,
        "postgres_adbc_native": check_postgres_adbc_native,
        "postgres_tls": check_postgres_tls,
    }[family](report)
