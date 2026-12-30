"""The public execution witnesses' own laws: the probe's database-free consumer
cases run against the installed package and satisfy the independent checker, the
checker accepts the facts a passing family records and refuses each damaged
fact, and the PostgreSQL fixture and the bundle oracles are the documented
setup and output. The Phase70 joint acceptance runs its database-free facts
against the installed package and its native steps against a stand-in owner, and its
checker refuses each damaged fact. No database, Docker, network or
installation."""

from __future__ import annotations

import ast
import copy
from datetime import date, datetime
from decimal import Decimal
from dataclasses import replace
import inspect
import json
import re
import subprocess
import sys
from pathlib import Path
from types import ModuleType, SimpleNamespace
from typing import Any
from uuid import UUID

import pytest

import _pietto_execution_api as api
import _pietto_execution_api_check as check
import _pietto_execution_api_probe as probe
import _pietto_execution_duckdb_native_check as duckdb_native_check
import _pietto_execution_duckdb_native_public as duckdb_public
import _pietto_execution_joint_acceptance as joint
import _pietto_execution_joint_acceptance_check as joint_check
import _pietto_execution_row_security as row_security
import _pietto_execution_rows_public as rows_public
import _pietto_sql_sqlite as sqlite_files

ROOT = Path(__file__).resolve().parents[1]
DUCKDB_ORACLE = (
    "import sys; sys.path.insert(0, sys.argv[1]);"
    "import _pietto_execution_duckdb_native_oracle as oracle; oracle.main(sys.argv[2:])"
)


@pytest.fixture(scope="module")
def duckdb_expected(tmp_path_factory: pytest.TempPathFactory) -> str:
    """The oracle's expected values, written once per module by a fresh
    interpreter with no DuckDB loaded; each test decodes its own copy."""
    target = tmp_path_factory.mktemp("duckdb-oracle") / "expected.json"
    result = subprocess.run(
        [
            sys.executable,
            "-I",
            "-B",
            "-c",
            DUCKDB_ORACLE,
            str(ROOT / "tests"),
            str(target),
        ],
        capture_output=True,
        text=True,
        timeout=300,
    )
    assert result.returncode == 0, result.stderr
    return target.read_text(encoding="utf-8")


def test_the_duckdb_native_checker_accepts_honest_units_and_refuses_each_fabricated_shape(
    duckdb_expected: str,
):
    """The Phase79 DuckDB native checker (preregistration v7) before any
    native output is read: the oracle, in a fresh interpreter with no DuckDB
    loaded, writes the expected values; each unit's honest literal report is
    ACCEPTED, with either admitted outcome where a sub-case has two, and
    every fabricated shape of the preregistration gets its refusal, VOID or
    DEGRADED instead."""
    expected = json.loads(duckdb_expected)
    original = json.dumps(expected)
    verdicts = duckdb_native_check.self_test(expected)
    assert json.dumps(expected) == original
    accepted = [name for name, verdict in verdicts if verdict["verdict"] == "ACCEPTED"]
    honest = [f"honest {unit}" for unit in expected["units"]]
    assert accepted == [*honest, "the other admitted outcome"]


def test_the_duckdb_public_port_judges_public_facts_with_the_frozen_matchers(
    tmp_path, capsys, duckdb_expected: str
):
    """The public-entry port of the DuckDB matrix: each sub-case it leaves to
    the Python route is one of the frozen matrix, the frozen checker's honest
    U2 report passes its judge with only those left out, and one damaged
    public outcome, a duplicated Decimal match or a wrong sum type fails it."""
    run = tmp_path / "run"
    run.mkdir()
    expected = json.loads(duckdb_expected)
    duckdb_public.current_cases(expected)
    (run / "expected.json").write_text(json.dumps(expected), encoding="utf-8")
    for cell, *sub in duckdb_public.PYTHON_ONLY_SUBS:
        assert all(name in expected["cells"][cell] for name in sub), (cell, sub)
    report = duckdb_native_check.honest(expected, "U2")
    prefix = report["identity"]["python"]["prefix"]
    (run / "identity.json").write_text(json.dumps({"prefix": prefix}))

    def judged(records: list) -> tuple[int, dict]:
        lines = "".join(json.dumps(record) + "\n" for record in records)
        (run / "facts.jsonl").write_text(lines, encoding="utf-8")
        code = duckdb_public.main(["judge", str(run)])
        return code, json.loads(capsys.readouterr().out)["units"][0]

    code, unit = judged(report["records"])
    assert (code, unit["not_pass"]) == (0, {})
    assert unit["counts"]["PASS"] + unit["counts"]["PYTHON_ONLY"] == unit["declared"]
    first = next(r for r in report["records"] if r["cell"] == "C08")
    first["facts"]["O"][0] = "CANCELLED"
    refused = next(
        r for r in report["records"] if r["sub"] == "field beyond 38 digits forward"
    )
    refused["facts"]["blockers"][0][-1] = "unrelated suggestion"
    sign = next(r for r in report["records"] if r["sub"] == "int sign forward")
    signed = next(value for key, value in sign["facts"]["rows"] if key == ["Int", "1"])
    assert signed == ["Int", str(-(2**62))]
    signed[1] = str(2**62)
    right = next(r for r in report["records"] if r["sub"] == "right join forward")
    assert [None, ["Text", "70"]] in right["facts"]["rows"]
    right["facts"]["rows"].remove([None, ["Text", "70"]])
    joined = next(r for r in report["records"] if r["sub"] == "decimal key forward")
    assert joined["facts"]["rows"] == [[["Int", "1"]]]
    joined["facts"]["rows"] *= 2
    total = next(r for r in report["records"] if r["sub"] == "sum decimal forward")
    assert total["facts"]["rows"] == [[["Decimal", "0.36"]]]
    total["facts"]["schema"] = [["total", "decimal128(12, 2)", True]]
    code, unit = judged(report["records"])
    assert (code, unit["not_pass"]) == (
        1,
        {
            f"C08 {first['sub']}": ["FAIL", ["O"]],
            "C23 field beyond 38 digits forward": ["FAIL", ["blockers"]],
            "C23 sum decimal forward": ["FAIL", ["schema"]],
            "C24 int sign forward": ["FAIL", ["rows"]],
            "C26 decimal key forward": ["FAIL", ["rows"]],
            "C26 right join forward": ["FAIL", ["O", "rows"]],
        },
    )


@pytest.mark.parametrize(
    "cell", ["C15", *duckdb_public.cases.B2, *duckdb_public.cases.T2]
)
def test_the_duckdb_public_port_gives_what_its_oracle_expects(
    tmp_path: Path, duckdb_expected: str, cell: str
):
    """Every statement of the DuckDB matrix on this wheel, so that a rule which changes one
    of them changes its expectation too; the other cells need processes of their own."""
    pytest.importorskip("pyarrow", reason="the capture needs PyArrow")
    expected = json.loads(duckdb_expected)
    duckdb_public.current_cases(expected)
    identity = {"python": {"prefix": sys.prefix}, "unit_root": sys.prefix}
    ctx = duckdb_public.Context(tmp_path)
    failed = {}
    for sub, want in expected["cells"][cell].items():
        if duckdb_public.python_only(cell, sub) is None:
            facts = duckdb_public._facts(duckdb_public.CELLS[cell], ctx, sub)
            facts = json.loads(json.dumps(facts))
            verdict = duckdb_public._judge_one(
                duckdb_native_check, want, facts, identity
            )
            if verdict[0] != "PASS":
                failed[sub] = (verdict, facts)
    assert failed == {}


@pytest.mark.parametrize("target", ["postgres", "mysql"])
def test_every_case_of_the_rows_public_port_compiles(tmp_path: Path, target: str):
    """The live run reports a refused case only when somebody runs it on the servers."""
    from pietto.execution import CompileRejected, compile_query

    refused = {}
    cases = rows_public.write_cases(tmp_path, target, rows_public.case_names(target))
    for cell in cases:
        try:
            compile_query(
                cell["root"],
                module="main.pietto",
                kind=cell["kind"],
                name="result",
                dialect=target,
                emission_contract="contract.json",
                literal_policy=cell["policy"],
            )
        except CompileRejected as error:
            refused[cell["key"]] = error.emission
    # MySQL has no GROUPS frame.
    groups = {"A_window_groups-exclude"} if target == "mysql" else set()
    assert refused.keys() == groups, refused


def test_the_rows_public_port_judges_public_facts_with_the_s05_s06_oracles(tmp_path):
    """The public-entry port of S05/S06's row cells: honest facts built from
    the independent oracles of compiled cases (a join, S06's ordered windows, a
    seven-type cell whose public SQL is S05's, a LIMIT below a shifted date, each
    statement of LOST_TESTS) pass, and one damaged value, a swapped declared order,
    a widened column and a raised error each fail."""
    from pietto.execution import compile_query

    target = "postgres"
    names = (
        ("W_join_shapes", "cross"),
        ("R2_mixed", "joint"),
        ("R2_seven", "65_values"),
        ("limited_shift", "top"),
        *(("lost_tests", variant) for variant in rows_public.LOST_TESTS),
        ("open_numerics", "values"),
    )
    picked = [case + "-" + variant for case, variant in names]
    facts = {}
    for cell, (case, variant) in zip(
        rows_public.write_cases(tmp_path, target, names), names, strict=True
    ):
        query = compile_query(
            cell["root"],
            module="main.pietto",
            kind=cell["kind"],
            name="result",
            dialect=target,
            emission_contract="contract.json",
            literal_policy=cell["policy"],
        )
        document = json.loads(query.emission)  # pyright: ignore[reportArgumentType]
        want, _ = rows_public.expected(target, case, variant, document["columns"])
        schema = rows_public.expected_schema(target, case, variant, document["columns"])
        route = {
            "schema": schema,
            "raised": None,
            "rows": [[rows_public.encode(v) for v in row] for row in want],
            "batch_schemas": [copy.deepcopy(schema)],
            "outcome": dict(
                zip(("source", "transaction", "delivery"), rows_public.TERMINAL),
                rows=len(want),
                batches=1,
                primary=None,
                cleanup_failures=[],
            ),
        }
        facts[cell["key"]] = {
            "compile": {
                "status": "compiled",
                "sql": document["sql"],
                "columns": document["columns"],
            },
            "routes": {r: copy.deepcopy(route) for r in rows_public.ROUTES[target]},
        }
    assert sorted(facts) == sorted(picked)
    for fact in facts.values():
        for name, route in fact["routes"].items():
            route["outcome"]["cleanup"] = rows_public.CLEAN[name]
    verdicts = rows_public.judge_target(target, facts)
    assert {key: verdicts[key] for key in picked} == {key: [] for key in picked}
    assert {key for key, errors in verdicts.items() if errors == ["missing"]} == {
        case + "-" + variant for case, variant in rows_public.case_names(target)
    } - set(picked)
    facts["W_join_shapes-cross"]["routes"]["postgres_rows"]["rows"][0][0] = ["int", "7"]
    mixed = facts["R2_mixed-joint"]["routes"]["postgres_adbc"]["rows"]
    mixed[0], mixed[1] = mixed[1], mixed[0]
    facts["R2_seven-65_values"]["routes"]["postgres_rows"]["schema"][4][1] = "int64"
    facts["limited_shift-top"]["routes"]["postgres_adbc"]["raised"] = "PIE-R3003"
    verdicts = rows_public.judge_target(target, facts)
    assert {key: verdicts[key] for key in picked if verdicts[key]} == {
        "W_join_shapes-cross": ["postgres_rows: values"],
        "R2_mixed-joint": ["postgres_adbc: declared order"],
        "R2_seven-65_values": ["postgres_rows: schema", "postgres_rows: batch schema"],
        "limited_shift-top": ['postgres_adbc: raised "PIE-R3003"'],
    }


@pytest.mark.parametrize("target", ["postgres", "mysql"])
def test_the_rows_campaign_judges_the_word_of_each_float_failure(tmp_path, target):
    """Every numeric failure case compiles, and a route that names another failure, or
    names one where two kinds are possible, fails the campaign."""
    from pietto.execution import compile_query

    failures = rows_public.FLOAT_FAILURES[target]
    names = tuple(("float_division", variant) for variant in ("tested", *failures))
    misfits = {}
    if (
        target == "postgres"
    ):  # A value that a `numeric` without digits holds and its field does not.
        place = {"relation": ["public", "open_numerics"], "field": "amount"}
        misfits = {
            variant: {"detail": "decimal_overflow", "sqlstate": "22P02", **place}
            for variant, (_, rows) in rows_public.OPEN_NUMERICS.items()
            if rows is None and variant != "float"
        }
        misfits["float"] = {"detail": "float_overflow", "sqlstate": "22003"}
    names += tuple(("open_numerics", variant) for variant in misfits)
    facts = {}
    for cell, (case, variant) in zip(
        rows_public.write_cases(tmp_path, target, names), names, strict=True
    ):
        compile_query(
            cell["root"],
            module="main.pietto",
            kind=cell["kind"],
            name="result",
            dialect=target,
            emission_contract="contract.json",
            literal_policy=cell["policy"],
        )
        if variant == "tested":
            continue
        if case == "open_numerics":
            raised = {"code": "PIE-R3003", **misfits[variant]}
        else:
            _, sqlstate, word = failures[variant]
            raised = {"code": "PIE-R3003", "detail": word, "sqlstate": sqlstate}
        facts[cell["key"]] = {
            "compile": {"status": "compiled"},
            "routes": {
                route: {"raised": dict(raised), "outcome": {"end": "FAILED"}}
                for route in rows_public.ROUTES[target]
            },
        }

    def verdicts():
        found = rows_public.judge_target(target, facts)
        return {key: found[key] for key in facts}

    assert verdicts() == dict.fromkeys(facts, [])
    for fact in facts.values():
        for route in fact["routes"].values():
            named = route["raised"]["detail"] is not None
            route["raised"]["detail"] = None if named else "float_overflow"
    assert verdicts() == dict.fromkeys(
        facts, [f"{route}: numeric failure" for route in rows_public.ROUTES[target]]
    )


def test_the_rows_campaign_judges_whose_rows_a_secured_table_gives():
    """The rows, `Outcome.row_security` and the word and text of a refusal each count on both routes;
    `test_every_case_of_the_rows_public_port_compiles` compiles the cases."""
    facts = {}
    for variant, (_, _, want) in row_security.CASES.items():
        schema = rows_public.expected_schema("postgres", "row_security", variant, [])
        route: dict[str, Any] = dict(
            schema=schema, raised=None, rows=[], batch_schemas=[]
        )
        outcome: dict[str, Any] = dict(end="FAILED", rows=0, batches=0)
        if row_security.refused(variant):
            word, text = want
            route["raised"] = dict(
                code="PIE-R2007", detail=word, text=f"... {text} ..."
            )
        else:
            rows = row_security.expected(variant)
            route["rows"] = [[rows_public.encode(v) for v in row] for row in rows]
            outcome.update(
                zip(("source", "transaction", "delivery"), rows_public.TERMINAL),
                end="COMPLETE",
                rows=len(rows),
                primary=None,
                cleanup_failures=[],
                row_security=want[1],
            )
        routes = {
            name: copy.deepcopy(route | {"outcome": outcome | {"cleanup": clean}})
            for name, clean in rows_public.CLEAN.items()
            if name in rows_public.ROUTES["postgres"]
        }
        compiled = {"status": "compiled", "columns": []}
        facts["row_security-" + variant] = {"compile": compiled, "routes": routes}

    def verdicts():
        found = rows_public.judge_target("postgres", facts)
        return {key.partition("-")[2]: found[key] for key in facts if found[key]}

    assert verdicts() == {}
    routes = {
        variant: facts["row_security-" + variant]["routes"]
        for variant in row_security.CASES
    }
    routes["owner"]["postgres_rows"]["outcome"]["row_security"][0][3] = True
    routes["reader"]["postgres_adbc"]["rows"].append([["int", "2"]])
    routes["called"]["postgres_rows"]["raised"]["detail"] = "view_call_not_admitted"
    routes["away"]["postgres_adbc"]["raised"]["text"] = (
        "a source relation does not qualify"
    )
    routes["loop"]["postgres_rows"]["outcome"]["end"] = "COMPLETE"
    assert verdicts() == {
        "owner": ["postgres_rows: row security"],
        "reader": ["postgres_adbc: values"],
        "called": ["postgres_rows: refusal"],
        "away": ["postgres_adbc: refusal"],
        "loop": ["postgres_rows: refusal"],
    }


def test_mysql_uuid_window_requires_source_refusal_before_delivery():
    key = "uuid_window-varbinary"
    error = {
        "code": "PIE-R2007",
        "detail": "source_column_type_mismatch",
        "phase": "admission",
    }
    outcome = {
        "end": "FAILED",
        "delivery": "FAILED",
        "transaction": "ROLLBACK_ACK",
        "primary": list(error.values()) + [None, "ExecutionError"],
        "rows": 0,
        "batches": 0,
    }
    read = {"raised": error, "rows": [], "outcome": outcome}

    def verdict(**changes):
        fact = {
            "compile": {"status": "compiled"},
            "routes": {"mysql_rows": read | changes},
        }
        return rows_public.judge_target("mysql", {key: fact})[key]

    assert verdict() == []
    assert verdict(raised=None, outcome={"end": "COMPLETE"})
    assert verdict(raised=error | {"phase": "query"})
    assert verdict(raised=error | {"code": "PIE-R3005"})
    assert verdict(raised=error | {"detail": "result_metadata_mismatch"})
    assert verdict(outcome=outcome | {"end": "COMPLETE"})
    assert verdict(outcome=outcome | {"primary": None})
    assert verdict(rows=[[None]])


def test_mysql_consumer_checker_accepts_its_literal_facts_and_refuses_damage():
    command = {"returncode": 0}
    install = {
        recipe: {
            "venv": command,
            "install": command,
            "check": command,
            "python": check.INTERPRETER,
        }
        for recipe in ("core", "execute-mysql")
    }
    report = {
        "format": check.FORMAT,
        "family": "mysql",
        "install": install,
        "core": {
            "returncode": 0,
            "result": {
                "before": [],
                "open": ["PIE-R2001", "dependency_missing", False],
                "after": [],
            },
        },
        "ambient": {
            name: {
                "returncode": 0,
                "result": {
                    "before": [],
                    "request": [
                        "PIE-R2003",
                        "ambient_connection_profile_conflict",
                        False,
                    ],
                    "after": [],
                },
            }
            for name in ("SSLKEYLOGFILE", "OPENSSL_CONF", "OPENSSL_MODULES")
        },
        "shadow": {
            "returncode": 0,
            "result": {
                "before": [],
                "open": ["PIE-R2004", None, False],
                "after": ["pyarrow"],
            },
        },
    }
    assert check.check(report) == {"family": "mysql", "verdict": "ACCEPTED"}
    damaged = copy.deepcopy(report)
    damaged["shadow"]["result"]["open"][0] = "PIE-R2001"
    with pytest.raises(check.Rejected, match="MYSQL_SHADOW"):
        check.check(damaged)


def test_adbc_consumer_checker_accepts_its_literal_facts_and_refuses_damage():
    command = {"returncode": 0}
    install = {
        recipe: {
            "venv": command,
            "install": command,
            "check": command,
            "python": check.INTERPRETER,
        }
        for recipe in ("core", "execute-postgres-adbc")
    }
    report = {
        "format": check.FORMAT,
        "family": "postgres_adbc",
        "install": install,
        "core": {
            "returncode": 0,
            "result": {
                "before": [],
                "open": ["PIE-R2001", "dependency_missing", False],
                "after": [],
            },
        },
        "ambient": {
            name: {
                "returncode": 0,
                "result": {
                    "before": [],
                    "request": [
                        "PIE-R2003",
                        "ambient_connection_profile_conflict",
                        False,
                    ],
                    "after": [],
                },
            }
            for name in ("SSLKEYLOGFILE", "OPENSSL_CONF", "OPENSSL_MODULES")
        },
        "shadow": {
            "returncode": 0,
            "result": {
                "before": [],
                "open": ["PIE-R2002", "driver_profile_mismatch", False],
                "after": [],
            },
        },
    }
    assert check.check(report) == {"family": "postgres_adbc", "verdict": "ACCEPTED"}
    damaged = copy.deepcopy(report)
    damaged["ambient"]["OPENSSL_CONF"]["result"]["after"] = ["pyarrow"]
    with pytest.raises(check.Rejected, match="ADBC_AMBIENT_IMPORT"):
        check.check(damaged)


def test_importing_the_witness_modules_acquires_nothing(tmp_path):
    code = (
        "import sys; sys.path[:0] = [sys.argv[1]];"
        "import _pietto_execution_api_probe, _pietto_execution_api_check;"
        "import _pietto_execution_joint_acceptance;"
        "import _pietto_execution_joint_acceptance_check;"
        "print(sorted({m.split('.')[0] for m in sys.modules}"
        " & {'psycopg', 'pyarrow', 'pietto', 'docker'}))"
    )
    result = subprocess.run(
        [
            sys.executable,
            "-I",
            "-B",
            "-c",
            code,
            str(ROOT / "tests"),
        ],
        capture_output=True,
        text=True,
        cwd=tmp_path,
        timeout=60,
    )
    assert result.returncode == 0, result.stderr
    assert result.stdout.strip() == "[]" and list(tmp_path.iterdir()) == []


def test_the_pg_witness_records_framing_and_metadata_but_no_values():
    import struct

    import _pietto_execution_pg_witness as pg_witness

    def message(kind, body):
        return kind.encode() + struct.pack("!i", 4 + len(body)) + body

    state: dict[str, Any] = {}
    back = bytearray(
        message("R", struct.pack("!i", 10) + b"SCRAM-SHA-256-PLUS\0SCRAM-SHA-256\0\0")
        + message("S", b"client_encoding\0UTF8\0")
        + message("K", b"\0" * 8)
        + message("Z", b"I")
        + message(
            "T",
            struct.pack("!h", 1) + b"id\0" + struct.pack("!IhIhih", 7, 1, 20, 8, -1, 1),
        )
        + message("D", struct.pack("!hi", 1, 8) + b"secret!!")
        + message("D", struct.pack("!hi", 1, 8) + b"secret!!")
        + message("C", b"SELECT 2\0")
        + message("E", b"SERROR\0VERROR\0C57014\0Mcanceling secret\0\0")
        + message("Z", b"T")[:3]
    )
    events: list[Any] = []
    pg_witness.events(back, pg_witness.backend_event, state, events)
    assert events == [
        ["R", 10, ["SCRAM-SHA-256-PLUS", "SCRAM-SHA-256"]],
        ["S", "client_encoding", "UTF8"],
        ["K"],
        ["Z", "I"],
        ["T", [["id", 20, -1, 1]]],
        ["D", 2, 28],
        ["C", "SELECT 2"],
        ["E", "ERROR", "57014"],
    ]
    assert len(back) == 3 and state == {"auth": 10}
    front = bytearray(
        message(
            "p",
            b"SCRAM-SHA-256-PLUS\0"
            + struct.pack("!i", 9)
            + b"p=tls-server-end-point,,n=,r=nonce",
        )
        + message("P", b"\0SELECT $1\0" + struct.pack("!hI", 1, 20))
        + message(
            "B",
            b"\0\0"
            + struct.pack("!hhhi", 1, 1, 1, 8)
            + b"secret!!"
            + struct.pack("!hh", 1, 1),
        )
        + message("D", b"P\0")
        + message("E", b"\0" + struct.pack("!i", 0))
        + message("S", b"")
        + message("Q", b"SELECT 1\0")
        + message("X", b"")
    )
    events = []
    pg_witness.events(front, pg_witness.frontend_event, state, events)
    assert events == [
        ["p", "sasl", "SCRAM-SHA-256-PLUS", "p=tls-server-end-point"],
        ["P", "", pg_witness.digest(b"SELECT $1"), [20]],
        ["B", "", "", [1], [8], [1]],
        ["D", "P", ""],
        ["E", "", 0],
        ["S"],
        ["Q", pg_witness.digest(b"SELECT 1")],
        ["X"],
    ]
    assert "secret" not in json.dumps(events) and "nonce" not in json.dumps(events)
    startup = (
        struct.pack("!ii", 0, 196608) + b"user\0pietto_reader\0database\0phase66\0\0"
    )
    assert pg_witness.startup_event(startup) == [
        "startup",
        3,
        0,
        [["user", "pietto_reader"], ["database", "phase66"]],
    ]
    assert pg_witness.startup_event(struct.pack("!iiii", 16, 80877102, 1, 2)) == [
        "cancel"
    ]
    assert pg_witness.parse_log(
        [
            "@a.1@pietto_reader@ LOG:  execute <unnamed>: SELECT $1",
            "@a.1@pietto_reader@ DETAIL:  Parameters: $1 = '65'",
            "@b.2@pietto_manager@ LOG:  pietto-witness end 2",
            "@c.3@@ LOG:  checkpoint starting: time",
            "@a.1@pietto_reader@ LOG:  statement: SELECT 1,",
            "\t2",
        ],
        "pietto_manager",
    ) == [
        [
            "pietto_reader",
            [
                ["LOG", "execute <unnamed>: SELECT $1"],
                ["DETAIL", "Parameters: $1 = '65'"],
                ["LOG", "statement: SELECT 1,\n2"],
            ],
        ]
    ]


@pytest.fixture(scope="module")
def installed_facts(tmp_path_factory):
    """The consumer cases, each a fresh `-I` worker of the installed package."""
    return probe.consumer_cases(
        sys.executable, tmp_path_factory.mktemp("execution-witness") / "cases"
    )


def test_installed_consumer_cases_satisfy_the_checker(installed_facts):
    check.check_consumer_cases(installed_facts)
    assert all(
        record.get("connected") is False
        for record in (
            *installed_facts["ambient"].values(),
            installed_facts["bundles"],
            installed_facts["code_change"],
        )
    )
    # The code change touched a copy only: the installed code is unchanged.
    import pietto

    run = installed_facts["code_change"]["run"]["result"]
    assert run["imported"] != pietto.__file__
    assert (
        installed_facts["code_change"]["export"]["result"]["imported"]
        == pietto.__file__
    )


@pytest.mark.parametrize(
    "damage,reason",
    (
        (
            lambda f: f["imports"]["result"].update(after_import=["psycopg"]),
            "IMPORT_LOADED_DRIVER",
        ),
        (lambda f: f["imports"].update(connected=True), "IMPORT_CONNECTED"),
        (
            lambda f: f["imports"]["result"]["refusals"].update(sql_text=None),
            "REQUEST_REFUSALS",
        ),
        (
            lambda f: f["imports"]["result"]["refusals"].update(route_unknown=None),
            "REQUEST_REFUSALS",
        ),
        (lambda f: f["ambient"].pop("OPENSSL_CONF"), "AMBIENT_DENOMINATOR"),
        (
            lambda f: f["ambient"]["PGHOST"]["result"].update(code="PIE-R2004"),
            "AMBIENT_PGHOST",
        ),
        (
            lambda f: f["ambient"]["SSLKEYLOGFILE"].update(keylog_created=True),
            "KEYLOG_OPENED",
        ),
        (
            lambda f: f["ambient"]["PGSERVICE"]["result"].update(shown=True),
            "CREDENTIAL",
        ),
        (lambda f: f["shadow"].update(shadow_connected=True), "SHADOW_IMPORTED"),
        (
            lambda f: f["shadow"]["result"].update(psycopg_file="psycopg/__init__.py"),
            "SHADOW_IMPORTED",
        ),
        (
            lambda f: f["shadow"]["result"].update(
                code="PIE-R2002", detail="internal_driver_version"
            ),
            "SHADOW",
        ),
        (lambda f: f["shadow"]["result"].pop("pyarrow"), "SHADOW"),
        (
            lambda f: f["identity"]["stray"]["result"].update(metadata="4.13.2"),
            "IDENTITY_CONTROL",
        ),
        (
            lambda f: f["identity"]["clean"]["result"].update(metadata="9.9.9"),
            "IDENTITY_CONTROL",
        ),
        (lambda f: f["shadow"].update(shadow_imported=True), "SHADOW_IMPORTED"),
        (lambda f: f.pop("psycopg_c"), "PSYCOPG_C"),
        (
            lambda f: f["psycopg_c"]["result"].update(
                code="PIE-R2002", detail="internal_driver_library"
            ),
            "PSYCOPG_C",
        ),
        (
            lambda f: f["psycopg_c"]["result"].update(after_open=["psycopg"]),
            "PSYCOPG_C_LOADED",
        ),
        (
            lambda f: f["psycopg_c"]["result"].update(
                pyarrow=not f["psycopg_c"]["result"]["pyarrow"]
            ),
            "PSYCOPG_C",
        ),
        (lambda f: f["psycopg_c"]["result"].pop("pyarrow"), "PSYCOPG_C"),
        (lambda f: f["psycopg_c"].update(copy_imported=True), "PSYCOPG_C_IMPORTED"),
        (lambda f: f["psycopg_c"].update(copy_received=True), "PSYCOPG_C_IMPORTED"),
        (
            lambda f: f["identity"]["stray"]["result"]["records"].__setitem__(
                2, "0" * 64
            ),
            "IDENTITY_FOLLOWS_CWD",
        ),
        (
            lambda f: f["bundles"]["result"]["records"].__setitem__(2, "0" * 64),
            "IDENTITY",
        ),
        (
            lambda f: f["bundles"]["result"].update(other_compatibility="0" * 64),
            "IDENTITY",
        ),
        (lambda f: f["bundles"]["result"].pop("other_compatibility"), "IDENTITY"),
        (
            lambda f: f["code_change"]["export"]["result"]["records"].update(
                accepted_compatibility="0" * 64
            ),
            "IDENTITY",
        ),
        (
            lambda f: f["identity"]["stray"]["result"]["records"].__setitem__(
                0, "0" * 64
            ),
            "IDENTITY_BUNDLE",
        ),
        (
            lambda f: f["identity"]["clean"]["result"].update(origin="live"),
            "IDENTITY_BUNDLE",
        ),
        (lambda f: f["identity"]["stray"]["result"].pop("records"), "IDENTITY_BUNDLE"),
        (
            lambda f: [
                f["identity"][where]["result"].pop("records")
                for where in ("clean", "stray")
            ],
            "IDENTITY_BUNDLE",
        ),
        (
            lambda f: [
                f["identity"][where]["result"].update(
                    records=[
                        "X" * 64,
                        "Y" * 64,
                        f["identity"][where]["result"]["records"][2],
                    ]
                )
                for where in ("clean", "stray")
            ],
            "IDENTITY_BUNDLE",
        ),
        (lambda f: f["bundles"].update(returncode=1), "BUNDLES"),
        (
            lambda f: f["bundles"]["result"].update(after_import=["psycopg"]),
            "IMPORT_LOADED_DRIVER",
        ),
        (
            lambda f: f["bundles"]["result"]["records"].__setitem__(0, "X" * 64),
            "BUNDLE_RECORDS",
        ),
        (
            lambda f: f["bundles"]["result"].update(payload_sha256=None),
            "BUNDLE_RECORDS",
        ),
        (lambda f: f["bundles"]["result"]["records"].pop(), "BUNDLE_RECORDS"),
        (
            lambda f: f["bundles"]["result"].update(equal=[True, False, True]),
            "BUNDLE_RECORDS",
        ),
        (
            lambda f: f["bundles"]["result"]["loaded"].update(emission="{}"),
            "BUNDLE_LOADED",
        ),
        (
            lambda f: f["bundles"]["result"]["loaded"].update(origin="live"),
            "BUNDLE_LOADED",
        ),
        (
            lambda f: f["bundles"]["result"]["refusals"].update(
                tampered=["PIE-R1008", "bundle_format_mismatch", False, False]
            ),
            "BUNDLE_REFUSALS",
        ),
        (
            lambda f: f["bundles"]["result"]["refusals"]["value_bool"].__setitem__(
                2, True
            ),
            "BUNDLE_REFUSALS",
        ),
        (
            lambda f: f["bundles"]["result"]["refusals"]["mixed_records"].__setitem__(
                3, True
            ),
            "BUNDLE_REFUSALS",
        ),
        (
            lambda f: f["bundles"]["result"]["refusals"].update(
                foreign_compatibility=None
            ),
            "BUNDLE_REFUSALS",
        ),
        (
            lambda f: f["bundles"]["result"]["refusals"].pop("pin_none"),
            "BUNDLE_REFUSALS",
        ),
        (
            lambda f: f["bundles"]["result"].update(attempts=["a", "a"]),
            "BUNDLE_EFFECTS",
        ),
        (
            lambda f: f["bundles"]["result"].update(ends=["NOT_STARTED", "OPEN"]),
            "BUNDLE_EFFECTS",
        ),
        (
            lambda f: f["bundles"]["result"].update(password_in_payload=True),
            "BUNDLE_EFFECTS",
        ),
        (
            lambda f: f["bundles"]["result"].update(after=["pyarrow"]),
            "BUNDLE_EFFECTS",
        ),
        (lambda f: f["bundles"].update(connected=True), "BUNDLE_EFFECTS"),
        (lambda f: f["code_change"]["export"].update(returncode=1), "CODE_CHANGE"),
        (lambda f: f["code_change"]["run"].update(result=None), "CODE_CHANGE"),
        (
            lambda f: f["code_change"]["export"]["result"]["records"].update(
                expected_pin="x"
            ),
            "CODE_CHANGE",
        ),
        (
            lambda f: f["code_change"]["run"]["result"].update(
                imported=f["code_change"]["export"]["result"]["imported"]
            ),
            "CODE_CHANGE_COPY",
        ),
        (
            lambda f: f["code_change"]["export"]["result"].update(
                imported=f["code_change"]["copy"]
            ),
            "CODE_CHANGE_COPY",
        ),
        (
            lambda f: f["code_change"]["run"]["result"].update(
                compatibility_changed=False
            ),
            "CODE_CHANGE",
        ),
        (
            lambda f: f["code_change"]["run"]["result"].update(own_load="live"),
            "CODE_CHANGE",
        ),
        (
            lambda f: f["code_change"]["run"]["result"]["refusals"].update(
                relabeled=["PIE-R1005", "accepted_compatibility_mismatch", False, False]
            ),
            "CODE_CHANGE",
        ),
        (
            lambda f: f["code_change"]["run"]["result"]["refusals"].update(
                execute_loaded=None
            ),
            "CODE_CHANGE",
        ),
        (lambda f: f["code_change"].update(connected=True), "CODE_CHANGE"),
    ),
)
def test_the_checker_refuses_each_damaged_consumer_fact(
    installed_facts, damage, reason
):
    facts = copy.deepcopy(installed_facts)
    damage(facts)
    with pytest.raises(check.Rejected, match="^" + reason + "$"):
        check.check_consumer_cases(facts)


def _install(*recipes):
    steps = {step: {"returncode": 0} for step in ("venv", "install", "check")}
    return {recipe: {**steps, "python": list(check.INTERPRETER)} for recipe in recipes}


def _core(origin):
    return {
        "returncode": 0,
        "connected": False,
        "result": {
            "after_import": [],
            "origin": origin,
            "unopened": [[], "NOT_STARTED", False],
            "code": "PIE-R2001",
            "detail": "dependency_missing",
            "shown": False,
            "chained": False,
            "outcome": {
                "end": "FAILED",
                "transaction": "NOT_STARTED",
                "cleanup": "CLOSED",
            },
            "after_open": [],
        },
    }


def _core_schema():
    value = _core("live")
    value["result"]["schema"] = {
        "code": "PIE-R4004",
        "detail": "dependency_missing",
        "shown": False,
        "chained": False,
    }
    return value


def _core_cancel():
    value = _core("live")
    value["result"].update(
        cancel_return=True,
        code="PIE-R3009",
        detail=None,
        outcome={
            "end": "CANCELLED",
            "transaction": "NOT_STARTED",
            "cancel": [True, False, False],
        },
    )
    return value


def consumer_report(cases):
    """A report with the facts a passing consumer family records around the
    installed package's consumer cases."""
    return {
        "format": check.FORMAT,
        "family": "consumer",
        "install": _install("core", "execute-postgres"),
        "core": _core("live"),
        "core_schema": _core_schema(),
        "core_cancel": _core_cancel(),
        "core_bundle": _core("bundle"),
        "cases": copy.deepcopy(cases),
    }


def test_the_checker_accepts_the_consumer_facts(installed_facts):
    assert check.check(consumer_report(installed_facts)) == {
        "family": "consumer",
        "verdict": "ACCEPTED",
    }


@pytest.mark.parametrize(
    "damage,reason",
    (
        (lambda r: r["install"]["core"]["install"].update(returncode=1), "INSTALL"),
        (
            lambda r: r["install"]["execute-postgres"].update(
                python=["CPython", "3.12.14", "Linux", "x86_64"]
            ),
            "INTERPRETER",
        ),
        (lambda r: r["core"]["result"].update(code="PIE-R2002"), "CORE_FALLBACK"),
        (lambda r: r["core"].update(connected=True), "CORE_FALLBACK"),
        (
            lambda r: r["core"]["result"].update(after_open=["psycopg"]),
            "CORE_LOADED_DRIVER",
        ),
        (
            lambda r: r["core"]["result"].update(unopened=[[], "OPEN", False]),
            "UNOPENED_EFFECT",
        ),
        (
            lambda r: r["cases"]["ambient"]["OPENSSL_CONF"]["result"].update(
                after_open=["pyarrow"]
            ),
            "AMBIENT_LOADED_DRIVER",
        ),
        (lambda r: r["install"].pop("core"), "INSTALL"),
        (lambda r: r["core"].update(returncode=1), "CORE_FALLBACK"),
        (lambda r: r["core"].update(result=None), "CORE_FALLBACK"),
        (
            lambda r: r["core_schema"]["result"]["schema"].update(code="PIE-R4003"),
            "CORE_SCHEMA",
        ),
        (lambda r: r["core_schema"].update(connected=True), "CORE_SCHEMA"),
        (
            lambda r: r["core_cancel"]["result"]["outcome"].update(
                cancel=[True, True, False]
            ),
            "CORE_CANCEL",
        ),
        (
            lambda r: r["core"]["result"]["outcome"].update(end="OPEN"),
            "CORE_FALLBACK",
        ),
        (
            lambda r: r["core_bundle"]["result"].update(origin="live"),
            "CORE_BUNDLE_FALLBACK",
        ),
        (
            lambda r: r["core_bundle"]["result"].update(code="PIE-R2002"),
            "CORE_BUNDLE_FALLBACK",
        ),
        (lambda r: r["core_bundle"].update(connected=True), "CORE_BUNDLE_FALLBACK"),
        (lambda r: r.pop("core_bundle"), "CORE_BUNDLE_FALLBACK"),
        (
            lambda r: r["core_bundle"]["result"].update(after_open=["psycopg"]),
            "CORE_LOADED_DRIVER",
        ),
    ),
)
def test_the_checker_refuses_each_damaged_consumer_report(
    installed_facts, damage, reason
):
    report = consumer_report(installed_facts)
    damage(report)
    with pytest.raises(check.Rejected, match="^" + reason + "$"):
        check.check(report)


def _outcome(
    end,
    transaction,
    cleanup="CLOSED",
    rows=0,
    primary=None,
    cancel=(False, False, False),
    cleanup_failures=(),
    batches=1,
):
    ack = transaction in ("COMMIT_ACK", "ROLLBACK_ACK")
    return {
        "end": end,
        "source": "EOF",
        "transaction": transaction,
        "delivery": "COMPLETE",
        "cleanup": cleanup,
        "remote": "TRANSACTION_ACK" if ack else "REMOTE_QUIESCENCE_UNCONFIRMED",
        "rows": rows,
        "batches": batches,
        "primary": primary,
        "cleanup_failures": [list(value) for value in cleanup_failures],
        "cancel": list(cancel),
    }


def _ok(value):
    return {"returncode": 0, "result": value}


def _witness(statements=(), descriptions=(), cancels=0):
    """The server log and relay facts the PostgreSQL witness records."""
    lines = [["LOG", "connection authorized: user=pietto_reader database=phase66"]]
    for sql, parameters in statements:
        lines.append(["LOG", "execute <unnamed>: " + sql])
        if parameters is not None:
            lines.append(["DETAIL", "Parameters: " + parameters])
    replies = [[["current_setting", 25]] for _ in statements]
    connection = {
        "first": [["ssl", "S"], ["startup", 3, 0, [["user", "pietto_reader"]]]],
        "tls": ["TLSv1.3", "TLS_AES_256_GCM_SHA384"],
        "front": [],
        "back": [
            ["T", [[n, oid, -1, 1] for n, oid in d]] for d in [*replies, *descriptions]
        ],
    }
    cancel = {"first": [["cancel"]], "tls": None, "front": [], "back": []}
    return {
        "log": [["pietto_reader", lines]],
        "wire": [connection] + [copy.deepcopy(cancel) for _ in range(cancels)],
    }


def _failure(
    code, detail, cause, transaction, cleanup="CLOSED", sqlstate=None, **extra
):
    return _ok(
        {
            "code": code,
            "detail": detail,
            "cause": cause,
            "sqlstate": sqlstate,
            "shown": False,
            "chained": False,
            "outcome": _outcome(
                "FAILED",
                transaction,
                cleanup,
                primary=[code, detail, extra.pop("phase", "check"), sqlstate, cause],
                batches=extra.pop("batches", 1),
            ),
            **extra,
        }
    )


def _effects():
    files = {"cwd": ["demo-exec", "demo-exec/main.pietto"], "home": [], "tmp": []}
    return {
        "before": {"threads": ["MainThread"], "jobs": [], "files": files},
        "after": {"threads": ["MainThread"], "jobs": [], "files": copy.deepcopy(files)},
    }


def _step(name, attempt, *, rows=None, code=None, sqlstate=None, end="COMPLETE"):
    """One completed or failed step of the loaded bundle."""
    transaction = {
        "COMPLETE": "COMMIT_ACK",
        "PIE-R2004": "NOT_STARTED",
        "PIE-R3003": "UNKNOWN",
    }[code or end]
    primary = None if code is None else [code, None, "check", sqlstate]
    record: dict = {
        "step": name,
        "attempt": attempt,
        "outcome": {"end": end, "transaction": transaction, "primary": primary},
    }
    if rows is not None:
        record["rows"] = rows
    if code is not None:
        record.update(
            code=code, detail=None, sqlstate=sqlstate, shown=False, chained=False
        )
    return record


def _nested_rows(closed):
    children = copy.deepcopy(check.NESTED_CHILDREN)
    if closed:
        return [
            {"renamed": value, "c": copy.deepcopy(children)}
            for value in (0, 2, 5, 5, 7)
        ]
    by_parent = {
        0: children[:2],
        2: children[2:3],
        5: children[3:7],
        7: [],
    }
    return [
        {"renamed": value, "c": copy.deepcopy(by_parent[value])}
        for value in (0, 2, 5, 5, 7)
    ]


def _nested_record(*, closed, bundle=False):
    return _ok(
        {
            "origin": "bundle" if bundle else "live",
            "schema": copy.deepcopy(check.NESTED_SCHEMA),
            "schema_preopen": {
                "closed": False,
                "end": "NOT_STARTED",
                "loaded": ["pyarrow"],
            },
            "rows": _nested_rows(closed),
            "outcome": _outcome("COMPLETE", "COMMIT_ACK", rows=5),
            **_effects(),
        }
    ) | {"witness": _witness([check.SERVER_ENCODING])}


def _unnest_record(name, *, bundle=False):
    import _pietto_execution_nested_oracle as oracle

    rows = oracle.example(oracle.expected(name, "FULL"))
    return _ok(
        {
            "origin": "bundle" if bundle else "live",
            "schema": [
                [label, kind, True]
                for label, kind in (
                    ("id", "int64"),
                    ("v", "int64"),
                    ("k", "int64"),
                    ("flag", "bool"),
                    ("note", "string"),
                )
            ],
            "schema_preopen": {
                "closed": False,
                "end": "NOT_STARTED",
                "loaded": ["pyarrow"],
            },
            "rows": rows,
            "outcome": _outcome("COMPLETE", "COMMIT_ACK", rows=len(rows)),
            **_effects(),
        }
    ) | {
        "witness": _witness(
            [check.SERVER_ENCODING],
            [
                [
                    (label, check.NATIVE_OIDS[label])
                    for label in ("id", "v", "k", "flag", "note")
                ]
            ],
        )
    }


def _wire(value):
    if type(value) is list:
        return [_wire(item) for item in value]
    if type(value) is dict:
        return {key: _wire(item) for key, item in value.items()}
    if type(value) is float:
        return {"kind": "float", "value": value.hex()}
    if type(value) is Decimal:
        parts = value.as_tuple()
        return {
            "kind": "decimal",
            "value": str(value),
            "tuple": [parts.sign, list(parts.digits), parts.exponent],
        }
    if type(value) is datetime:
        return {"kind": "timestamp", "value": value.isoformat(), "fold": value.fold}
    if type(value) is date:
        return {"kind": "date", "value": value.isoformat()}
    if type(value) is UUID:
        return {"kind": "uuid", "value": value.hex}
    return value


def _decimal256_rows(rows):
    if type(rows) is list:
        return [_decimal256_rows(item) for item in rows]
    if type(rows) is dict:
        return {key: _decimal256_rows(item) for key, item in rows.items()}
    return check.DECIMAL256 if rows == Decimal("99999999999999.9999") else rows


def _oracle_unnest_record(name, leaves, *, bundle=False, decimal256=False):
    import _pietto_execution_nested_oracle as oracle

    labels = ("id", *oracle.child_fields(leaves))
    rows = oracle.example(oracle.expected(name, "FULL", leaves))
    if decimal256:
        rows = _decimal256_rows(rows)
    assert isinstance(rows, list)
    schema = [[label, check.NATIVE_TYPES[label], True] for label in labels]
    if decimal256:
        schema[labels.index("price")][1] = "decimal256(60, 4)"
    return _ok(
        {
            "origin": "bundle" if bundle else "live",
            "schema": schema,
            "schema_preopen": {
                "closed": False,
                "end": "NOT_STARTED",
                "loaded": ["pyarrow"],
            },
            "rows": _wire(rows),
            "outcome": _outcome("COMPLETE", "COMMIT_ACK", rows=len(rows)),
            **_effects(),
        }
    ) | {
        "witness": _witness(
            [check.SERVER_ENCODING],
            [[(label, check.NATIVE_OIDS[label]) for label in labels]],
        )
    }


def _composed_record(*, outer, grouped=False):
    schema, rows = check.composed_expectation(outer=outer, grouped=grouped)
    return _ok(
        {
            "origin": "live" if outer else "bundle",
            "schema": schema,
            "schema_preopen": {
                "closed": False,
                "end": "NOT_STARTED",
                "loaded": ["pyarrow"],
            },
            "rows": rows,
            "binding": {
                "parameters": [["min_child", "Int", False]] if grouped else [],
                "slots": [],
            },
            "outcome": _outcome("COMPLETE", "COMMIT_ACK", rows=len(rows)),
            **_effects(),
        }
    ) | {"witness": _witness([check.SERVER_ENCODING])}


def _saved_native_record(name):
    if name == "all_leaves":
        value = _oracle_nested_record(
            "C1_closed",
            ("Int", "Bool", "Text", "Float", "Decimal", "Date", "Timestamp", "UUID"),
            bundle=True,
        )["result"]
        schema, rows = value["schema"], value["rows"]
    else:
        schema, rows = check.composed_expectation(outer=False)
        rows = [] if name == "empty" else rows
    count = len(rows)
    ranges = [[i, min(i + 2, count)] for i in range(0, count, 2)] or [[0, 0]]
    descriptor = {
        "root": "/owned/" + name,
        "identity": "ws-" + "0" * 32,
        "job": "job-" + "1" * 32,
        "generation": "gen-" + "2" * 32,
        "checkpoint": "ckp-" + "3" * 32,
        "frontier": count,
        "pin": "0" * 64,
        "producer": "1" * 64,
        "compatibility": "2" * 64,
        "project": "/deleted/" + name,
    }
    before = {
        "tables": {
            table: [0, "0" * 64]
            for table in (
                "operation",
                "consumer",
                "acknowledgement",
                "replay_session",
                "runtime_owner",
                "admission",
                "admission_settlement",
            )
        },
        "files": {"control": [8, 1, "0" * 64]},
    }
    after = copy.deepcopy(before)
    for table, change in {
        "operation": 2 * count + 3,
        "consumer": 1,
        "replay_session": 1,
        "acknowledgement": count,
    }.items():
        if change:
            after["tables"][table] = [change, "1" * 64]
    shared = {"project_absent": True, "rows": rows, **_effects()}
    for key in ("before", "after"):
        shared[key]["files"] = {"cwd": [], "home": [], "tmp": []}
    saved = {
        **copy.deepcopy(shared),
        "pid": 101,
        "origin": "bundle",
        "schema": schema,
        "save": ["COMPLETED", "RELEASED", True],
        "bundle": {
            key: descriptor[key] for key in ("pin", "producer", "compatibility")
        },
        "saved": descriptor,
        "snapshot": {
            "frontier": count,
            "committed": ranges,
            "holes": [],
        },
    }
    reader = {
        **copy.deepcopy(shared),
        "pid": 102,
        "schema": schema if count else None,
        "drivers": ["pyarrow"],
        "sizes": [1] * count,
        "spans": [[i, i + 1] for i in range(count)],
        "end": ["SAVED_SCOPE_EXHAUSTED", count, count],
        "operations": ["op-" + format(i, "032x") for i in range(2 * count + 3)],
        "before_control": before,
        "after_control": after,
    }
    exported = {
        **copy.deepcopy(shared),
        "pid": 103,
        "schema": schema if count else None,
        "drivers": ["pyarrow"],
        "sizes": [1] * count,
        "spans": [],
        "end": "SCOPE_EXHAUSTED",
        "operations": [],
        "before_control": copy.deepcopy(after),
        "after_control": copy.deepcopy(after),
    }
    return {"save": _ok(saved), "r1": _ok(reader), "export": _ok(exported)}


def _oracle_nested_record(name, leaves, *, bundle=False):
    import _pietto_execution_nested_oracle as oracle

    program = oracle.program(name, leaves)
    assert isinstance(program.spec, oracle.Collect)
    let = program.spec.lets[0]
    child = ", ".join(
        field
        + ": "
        + check.NATIVE_TYPES[field]
        + (" not null" if field == "id" else "")
        for field in ("id", *oracle.child_fields(leaves))
    )
    rows = oracle.example(oracle.expected(name, "FULL", leaves))
    return _ok(
        {
            "origin": "bundle" if bundle else "live",
            "schema": [
                ["id", "int64", True],
                [let.name, "list<item: struct<" + child + "> not null>", False],
            ],
            "schema_preopen": {
                "closed": False,
                "end": "NOT_STARTED",
                "loaded": ["pyarrow"],
            },
            "rows": _wire(rows),
            "outcome": _outcome("COMPLETE", "COMMIT_ACK", rows=len(rows)),
            **_effects(),
        }
    ) | {"witness": _witness([check.SERVER_ENCODING])}


def _native_law_records():
    import _pietto_harness_nested_metamorphic as laws
    import _pietto_execution_nested_oracle as oracle

    report, pid = {}, 5000
    for profile, leaves in laws.NATIVE_LEAVES.items():
        report[profile] = {}
        realized = laws.realized(leaves)
        members = {m.name: m for m in laws.corpus(leaves)}
        tables = oracle.seed("FULL", leaves)
        for dataset in laws.NATIVE_DATASETS:
            programs = {}
            for name in laws.NATIVE_PROGRAMS[profile]:
                spec = members[name].spec
                scalars, children = laws._layout(spec, tables)
                non_null_v = name == "U3_inner_v_gt_10"
                schema = [
                    [
                        label,
                        check.NATIVE_TYPES[label],
                        not (non_null_v and label == "v"),
                    ]
                    for label in scalars
                ]
                if isinstance(spec, oracle.Collect):
                    for let in spec.lets:
                        fields = ", ".join(
                            label
                            + ": "
                            + check.NATIVE_TYPES[label]
                            + (
                                ""
                                if tables[let.table].column(label).nullable
                                else " not null"
                            )
                            for label in children[let.name]
                        )
                        schema.append(
                            [
                                let.name,
                                "list<item: struct<" + fields + "> not null>",
                                False,
                            ]
                        )
                rows = realized[name, dataset]
                origins = {}
                for origin in ("live", "bundle"):
                    pid += 1
                    origins[origin] = _ok(
                        {
                            "pid": pid,
                            "origin": origin,
                            "project_absent": origin == "bundle",
                            "rows": _wire(rows),
                            "schema": copy.deepcopy(schema),
                            "outcome": _outcome(
                                "COMPLETE", "COMMIT_ACK", rows=len(rows)
                            ),
                            **_effects(),
                        }
                    )
                programs[name] = origins
            report[profile][dataset] = programs
    return report


def postgres_report():
    """A report with the facts a passing postgres family records."""
    report = _postgres_facts()
    report["manual_cancel_wire"] = copy.deepcopy(report["manual_cancel"]) | {
        "witness": _witness(cancels=1)
    }
    # PC2.02: the package root's rows are the bind-safe example's, and its five
    # refusals reach no workspace, sink or server.
    report["package_root_rows"] = copy.deepcopy(report["bind_safe"])
    adbc = {
        "route": "postgres_adbc",
        "sslmode": "require",
        "schema": list(check.DEMO_SCHEMA),
        "rows": copy.deepcopy(check.ROWS),
        "outcome": _outcome(
            "COMPLETE", "COMMIT_ACK", "LOCAL_CLOSED_REMOTE_UNOBSERVED", rows=4
        ),
    }
    report["package_root_adbc"] = _ok({"after_import": [], "rows": adbc})
    state = {"tables": {"operation": [0, "0" * 64]}, "files": {"store.sqlite": [8]}}
    refused = {
        "facts": [True] * 10,
        "before": state,
        "refusals": copy.deepcopy(check.PACKAGE_ROOT_REFUSALS),
        "after": copy.deepcopy(state),
        "sink": False,
    }
    report["package_root"] = _ok(refused) | {"witness": {"log": [], "wire": []}}
    return report


def _postgres_facts():
    example = "\n".join(
        (
            check.EXAMPLE_REPR,
            "[{'id': 3, 'label': 'three'}, {'id': 2, 'label': 'two'}]",
            "[{'id': 5, 'label': 'five'}, {'id': 2, 'label': 'two'}]",
            "COMPLETE COMMIT_ACK CLOSED",
            "PIE-R1001 INPUT_MISSING",
        )
    )
    timeout = _failure(
        "PIE-R3002",
        None,
        "QueryCanceled",
        "UNKNOWN",
        "FAILED",
        "57014",
        phase="execute",
        opened=1.4,
        seconds=11.6,
    )
    timeout["result"]["outcome"]["cleanup_failures"] = [
        ["PIE-R5001", "transaction", "ExecutionError"]
    ]
    return {
        "format": check.FORMAT,
        "family": "postgres",
        "install": _install("execute-postgres", "execute-postgres-adbc"),
        "server": {
            "version": "180007",
            "ssl": "on",
            "password_encryption": "scram-sha-256",
            "reader_settings": ["statement_timeout=0"],
            "hba": [
                ["local", ["all"], "trust", None],
                ["host", ["pietto_trust"], "trust", None],
                ["host", ["pietto_cleartext"], "password", None],
                ["host", ["pietto_md5"], "md5", None],
                ["hostssl", ["pietto_reader"], "scram-sha-256", None],
                ["host", ["pietto_reader"], "scram-sha-256", None],
                ["host", ["pietto_manager"], "scram-sha-256", None],
            ],
            "hashes": [
                ["pietto_cleartext", True, False],
                ["pietto_md5", False, True],
                ["pietto_reader", True, False],
                ["pietto_trust", None, None],
            ],
        },
        "example": {"returncode": 0, "stdout": example + "\n", "shown": False},
        "example_loopback": {"returncode": 0, "stdout": example + "\n", "shown": False},
        "bind_safe": _ok(
            {
                "schema": list(check.DEMO_SCHEMA),
                "schema_preopen": {
                    "closed": False,
                    "end": "NOT_STARTED",
                    "loaded": ["pyarrow"],
                },
                "rows": sorted(check.ROWS),
                "outcome": _outcome("COMPLETE", "COMMIT_ACK", rows=4),
                **_effects(),
            }
        ),
        "schema_empty": _ok(
            {
                "schema": list(check.DEMO_SCHEMA),
                "schema_preopen": {
                    "closed": False,
                    "end": "NOT_STARTED",
                    "loaded": ["pyarrow"],
                },
                "rows": [],
                "outcome": _outcome("COMPLETE", "COMMIT_ACK", rows=0),
            }
        ),
        "unnest_limit": _failure(
            "PIE-R3004",
            "resource_limit_exceeded",
            "ResultError",
            "ROLLBACK_ACK",
            batches=0,
        ),
        "unnest_cross": _unnest_record("U1_cross"),
        "unnest_inner": _unnest_record("U2_inner_true"),
        "unnest_left": _unnest_record("U4_left_true"),
        "unnest_left_on": _unnest_record("U5_left_v_gt_10"),
        "unnest_bundle": _unnest_record("U4_left_true", bundle=True),
        "unnest_float_decimal": _oracle_unnest_record(
            "U1_cross", ("Int", "Float", "Decimal")
        ),
        "unnest_temporal": _oracle_unnest_record(
            "U2_inner_true", ("Int", "Date", "Timestamp", "UUID")
        ),
        "unnest_full_bundle": _oracle_unnest_record(
            "U4_left_true",
            ("Int", "Bool", "Text", "Float", "Decimal", "Date", "Timestamp", "UUID"),
            bundle=True,
        ),
        "unnest_decimal256": _oracle_unnest_record(
            "U1_cross", ("Int", "Decimal"), decimal256=True
        ),
        "nested_laws": _native_law_records(),
        "nested_saved": {
            name: _saved_native_record(name)
            for name in ("retained", "all_leaves", "empty")
        },
        "nested_retained_bundle": _composed_record(outer=False),
        "nested_grouped_parameter_bundle": _composed_record(outer=False, grouped=True),
        "nested_outer_null": _composed_record(outer=True),
        "nested_captured": _nested_record(closed=False),
        "nested_closed": _nested_record(closed=True),
        "nested_bundle": _nested_record(closed=True, bundle=True),
        "nested_float_decimal": _oracle_nested_record(
            "C2_captured", ("Int", "Float", "Decimal")
        ),
        "nested_temporal": _oracle_nested_record(
            "C2_captured", ("Int", "Date", "Timestamp", "UUID")
        ),
        "nested_full_bundle": _oracle_nested_record(
            "C1_closed",
            ("Int", "Bool", "Text", "Float", "Decimal", "Date", "Timestamp", "UUID"),
            bundle=True,
        ),
        "nested_long": _ok(
            {
                "rows": [[n, True] for n in range(1, 71)],
                "outcome": _outcome("COMPLETE", "COMMIT_ACK", rows=70, batches=6),
            }
        ),
        "nested_behind": _ok(
            {
                "rows": [{"id": n} for n in range(1, 71)],
                "outcome": _outcome("COMPLETE", "COMMIT_ACK", rows=70),
            }
        ),
        "nested_stopped": _ok(
            {
                "schema": copy.deepcopy(check.NESTED_SCHEMA),
                "first_rows": 1,
                "outcome": _outcome("STOPPED_EARLY", "ROLLBACK_ACK", rows=1),
                **_effects(),
            }
        ),
        "nested_cancelled": _ok(
            {
                "cancel_return": True,
                "code": "PIE-R3009",
                "detail": None,
                "shown": False,
                "chained": False,
                "outcome": _outcome(
                    "CANCELLED",
                    "NOT_STARTED",
                    rows=0,
                    cancel=(True, False, False),
                    primary=["PIE-R3009", None, None, None, None],
                ),
            }
        ),
        "nested_refused": _failure(
            "PIE-R3004",
            "collection_limit_exceeded",
            "ExecutionError",
            "ROLLBACK_ACK",
            batches=0,
        )
        | {
            "result": _failure(
                "PIE-R3004",
                "collection_limit_exceeded",
                "ExecutionError",
                "ROLLBACK_ACK",
                batches=0,
            )["result"]
            | {
                "opened": True,
                "explained": True,
                "schema": copy.deepcopy(check.NESTED_SCHEMA),
                "schema_preopen": {
                    "closed": False,
                    "end": "NOT_STARTED",
                    "loaded": ["pyarrow"],
                },
            }
        },
        "early_stop": _ok(
            {
                "first_rows": 1,
                "outcome": _outcome("STOPPED_EARLY", "ROLLBACK_ACK", rows=1),
                **_effects(),
            }
        ),
        "interrupt": _ok(
            {
                "reraised": True,
                "outcome": _outcome(
                    "FAILED",
                    "ROLLBACK_ACK",
                    primary=["PIE-R3008", None, "consumer", None],
                ),
            }
        ),
        "native_unlimited": _ok(
            {
                "delivered_rows": 1,
                "first_row": [{"id": 2, "label": "two"}],
                "bytes": 21,
                "second": "REFUSED",
                "failure": {"code": "PIE-R3004"},
                "outcome": _outcome("FAILED", "ROLLBACK_ACK", rows=1),
            }
        ),
        "native_limited": _ok(
            {
                "delivered_rows": 1,
                "first_row": [{"id": 2, "label": "two"}],
                "bytes": 21,
                "second": "EOF",
                "outcome": _outcome("COMPLETE", "COMMIT_ACK", rows=1),
            }
        ),
        "result_check": _failure(
            "PIE-R3005",
            "result_value_out_of_range",
            "ResultError",
            "ROLLBACK_ACK",
        ),
        "authentication": {
            role: _failure(
                "PIE-R2004", None, "OperationalError", "NOT_STARTED", phase="admission"
            )
            for role in check.ROLES
        },
        "statement_timeout": timeout,
        "manual_cancel": _ok(
            {
                "cancel_return": True,
                "code": "PIE-R3009",
                "detail": None,
                "shown": False,
                "chained": False,
                "outcome": _outcome(
                    "CANCELLED",
                    "UNKNOWN",
                    cleanup="FAILED",
                    rows=0,
                    primary=["PIE-R3009", None, None, None, None],
                    cancel=(True, True, True),
                    cleanup_failures=(("PIE-R5001", "transaction", "ExecutionError"),),
                ),
            }
        )
        | {"blocked": [["active", "Lock"]], "tls": [[True, "TLSv1.3"]]},
        "dropped": {
            "returncode": 0,
            "result": {"warnings": [["PIE-R5002", "DROPPED", True]], "dropped_at": 1.0},
            "during": 1,
            "tls": [[True, "TLSv1.3"]],
            "exit_delay": 3.4,
            "after": 0,
        },
        "bundle_export": _ok(
            {
                "records": {
                    "expected_pin": "a" * 64,
                    "accepted_producer": "b" * 64,
                    "accepted_compatibility": "c" * 64,
                }
            }
        ),
        "bundle_steps": {
            "returncode": 0,
            "records": [
                {"loaded": dict(check.BUNDLE_LOADED), "source_present": False},
                _step("first", "a1", rows=sorted(check.ROWS)),
                _step("other_role", "a2", code="PIE-R2004", end="FAILED"),
                _step(
                    "revoked", "a3", code="PIE-R3003", sqlstate="42501", end="FAILED"
                ),
                _step("granted", "a4", rows=[[5, "five"]]),
                {
                    "step": "refused_value",
                    "attempt": None,
                    "code": "PIE-R1006",
                    "detail": "slot_value_mismatch:0:Int",
                    "sqlstate": None,
                    "shown": False,
                    "chained": False,
                },
                _step("again", "a5", rows=sorted(check.ROWS)),
                {
                    "threads": ["MainThread"],
                    "jobs": [],
                    "files": {"cwd": [], "home": [], "tmp": []},
                },
            ],
            "stderr": "",
        },
        "bundle_example": {
            "returncode": 0,
            "stdout": "\n".join(check.BUNDLE_EXAMPLE) + "\n",
            "shown": False,
        },
        "consume_example": {
            "returncode": 0,
            "stdout": "\n".join(check.CONSUME_EXAMPLE) + "\n",
            "shown": False,
        },
        "cleanup": {"status": "success"},
    }


def _swap_children(report, key, row, at):
    children = report[key]["result"]["rows"][row]["c"]
    children[at], children[at + 1] = children[at + 1], children[at]


def _swap_captured_children(report):
    rows = report["nested_captured"]["result"]["rows"]
    rows[0]["c"], rows[1]["c"] = rows[1]["c"], rows[0]["c"]


def _tagged(report, key, kind):
    for row in report[key]["result"]["rows"]:
        for value in row.values():
            if type(value) is dict and value.get("kind") == kind:
                return value
    raise AssertionError("missing tagged native witness value")


def test_the_checker_accepts_the_postgres_oracle_facts():
    report = postgres_report()
    expected = {"family": "postgres", "verdict": "ACCEPTED"}
    assert check.check(report) == expected
    assert check.check(json.loads(json.dumps(report, sort_keys=True))) == expected
    # R-W9-61: through the relay, 0.2.3's cancel may also count as not sent,
    # with or without its cleanup failure.
    outcome = report["manual_cancel_wire"]["result"]["outcome"]
    for sent, failures in (
        (False, [check.CANCEL_FAILURE, *check.MANUAL_FAILURES]),
        (False, check.MANUAL_FAILURES),
        (True, [check.CANCEL_FAILURE, *check.MANUAL_FAILURES]),
    ):
        outcome.update(cancel=[True, sent, True], cleanup_failures=failures)
        assert check.check(report) == expected


@pytest.mark.parametrize(
    "damage,reason",
    (
        (_swap_captured_children, "NESTED_CAPTURED"),
        (
            lambda r: r["nested_captured"]["result"]["rows"][2]["c"].reverse(),
            "NESTED_CAPTURED",
        ),
        (lambda r: r["unnest_left"]["result"]["rows"].pop(), "UNNEST_ROWS"),
        (lambda r: r["unnest_cross"]["result"]["rows"][0].pop("note"), "UNNEST_ROWS"),
        (
            lambda r: r["unnest_cross"]["result"]["rows"][0].update(extra=None),
            "UNNEST_ROWS",
        ),
        (lambda r: r["unnest_left_on"]["result"]["rows"].pop(), "UNNEST_ROWS"),
        (lambda r: r["unnest_bundle"]["result"].update(origin="live"), "UNNEST_ORIGIN"),
        (
            lambda r: _tagged(r, "unnest_float_decimal", "decimal")[
                "tuple"
            ].__setitem__(2, -5),
            "NATIVE_TAG",
        ),
        (
            lambda r: _tagged(r, "unnest_temporal", "timestamp").update(fold=1),
            "NATIVE_TAG",
        ),
        (
            lambda r: r["unnest_full_bundle"]["result"]["schema"][6].__setitem__(
                1, "decimal128(18, 3)"
            ),
            "UNNEST_SCHEMA",
        ),
        (
            lambda r: r["unnest_limit"]["result"]["outcome"]["primary"].__setitem__(
                2, "execute"
            ),
            "UNNEST_LIMIT",
        ),
        (
            lambda r: r["native_unlimited"]["result"].update(bytes=84),
            "NATIVE_BUFFERING",
        ),
        (lambda r: r.update(format="other"), "ENVELOPE"),
        (lambda r: r.update(family="other"), "ENVELOPE"),
        (lambda r: r["install"].pop("execute-postgres"), "INSTALL"),
        (lambda r: r["server"]["hashes"][0].__setitem__(1, False), "SCRAM_ROLE"),
        (lambda r: r["bind_safe"].update(returncode=1), "BIND_SAFE"),
        (
            lambda r: r["bind_safe"]["result"]["schema"].__setitem__(
                0, ["id", "int32", False]
            ),
            "RESULT_SCHEMA",
        ),
        (
            lambda r: r["bind_safe"]["result"]["schema_preopen"].update(end="OPEN"),
            "RESULT_SCHEMA_PREOPEN",
        ),
        (
            lambda r: r["schema_empty"]["result"].update(rows=[[2, "two"]]),
            "EMPTY_RESULT",
        ),
        (
            lambda r: r["nested_closed"]["result"]["rows"][0]["c"].pop(),
            "NESTED_CLOSED",
        ),
        # The two kids of (5, 2), which the key tells apart.
        (lambda r: _swap_children(r, "nested_closed", 0, 4), "NESTED_CLOSED"),
        (lambda r: _swap_children(r, "nested_captured", 2, 1), "NESTED_CAPTURED"),
        (
            lambda r: r["nested_bundle"]["result"].update(origin="live"),
            "NESTED_ORIGIN",
        ),
        (
            lambda r: r["native_unlimited"]["result"]["outcome"].update(rows=0),
            "QUERY_LIMIT",
        ),
        (
            lambda r: r["native_limited"]["result"]["outcome"].update(
                transaction="ROLLBACK_ACK"
            ),
            "QUERY_LIMIT",
        ),
        (lambda r: r["bind_safe"]["result"].update(outcome=None), "BIND_SAFE"),
        (
            lambda r: r["bind_safe"]["result"]["before"]["files"].pop("tmp"),
            "BIND_SAFE_FILES",
        ),
        (
            lambda r: [
                r["bind_safe"]["result"][when]["files"]["home"].append(".pietto")
                for when in ("before", "after")
            ],
            "BIND_SAFE_FILES",
        ),
        (lambda r: r["early_stop"].update(result=None), "EARLY_STOP"),
        (
            lambda r: r["interrupt"]["result"]["outcome"].update(
                primary=["PIE-R3007", None, "consumer", None]
            ),
            "INTERRUPT",
        ),
        (lambda r: r["early_stop"]["result"].update(first_rows=2), "EARLY_STOP"),
        (
            lambda r: r["authentication"]["pietto_trust"]["result"].update(shown=True),
            "CREDENTIAL",
        ),
        (
            lambda r: r["authentication"]["pietto_cleartext"]["result"].update(
                chained=True
            ),
            "CREDENTIAL",
        ),
        (
            lambda r: r["authentication"]["pietto_md5"]["result"]["outcome"].update(
                transaction="OPEN"
            ),
            "AUTH_pietto_md5",
        ),
        (
            # Another server error ending the statement inside the window
            # (here a lock timeout) is not the statement limit.
            lambda r: r["statement_timeout"]["result"].update(
                code="PIE-R3003", sqlstate="55P03"
            ),
            "STATEMENT_TIMEOUT",
        ),
        (
            lambda r: r["statement_timeout"]["result"].update(code="PIE-R3001"),
            "STATEMENT_TIMEOUT",
        ),
        (
            lambda r: r["statement_timeout"]["result"]["outcome"].update(
                end="DEADLINE"
            ),
            "STATEMENT_TIMEOUT_END",
        ),
        (
            lambda r: r["install"]["execute-postgres"]["check"].update(returncode=1),
            "INSTALL",
        ),
        (
            lambda r: r["install"]["execute-postgres"].update(python=None),
            "INTERPRETER",
        ),
        (lambda r: r["server"].update(version="180005"), "SERVER_VERSION"),
        (lambda r: r["server"].update(ssl="off"), "SERVER_TLS"),
        (lambda r: r["server"].update(password_encryption="md5"), "SCRAM_DEFAULT"),
        (lambda r: r["server"].update(reader_settings=None), "READER_STATEMENT_LIMIT"),
        (lambda r: r["server"]["hba"][4].__setitem__(3, "bad line"), "HBA_ERROR"),
        (lambda r: r["server"]["hba"][4].__setitem__(0, "host"), "HBA_METHODS"),
        (lambda r: r["server"]["hba"][4].__setitem__(2, "md5"), "HBA_METHODS"),
        (
            lambda r: r["server"]["hba"].insert(0, ["host", ["all"], "trust", None]),
            "HBA_METHODS",
        ),
        (lambda r: r["server"]["hashes"][2].__setitem__(1, False), "SCRAM_ROLE"),
        (lambda r: r["server"]["hashes"][1].__setitem__(2, False), "MD5_ROLE"),
        (lambda r: r["example_loopback"].update(returncode=1), "EXAMPLE"),
        (
            lambda r: r["example"].update(
                stdout=r["example"]["stdout"].replace(
                    "release='18.7'", "release='18.5'"
                )
            ),
            "EXAMPLE_COMPILE",
        ),
        (
            lambda r: r["example"].update(
                stdout=r["example"]["stdout"].replace(
                    "COMPLETE COMMIT_ACK CLOSED", "[]\nCOMPLETE COMMIT_ACK CLOSED"
                )
            ),
            "EXAMPLE_BATCH",
        ),
        (
            lambda r: r["example"].update(
                stdout=r["example"]["stdout"].replace("five", "six")
            ),
            "EXAMPLE_ROWS",
        ),
        (
            lambda r: r["example"].update(
                stdout=r["example"]["stdout"].replace(
                    "COMPLETE COMMIT_ACK", "FAILED UNKNOWN"
                )
            ),
            "EXAMPLE_END",
        ),
        (lambda r: r["example"].update(shown=True), "CREDENTIAL"),
        (
            lambda r: r["bind_safe"]["result"].update(rows=check.ROWS[:3]),
            "BIND_SAFE_ROWS",
        ),
        (
            lambda r: r["bind_safe"]["result"]["outcome"].update(cleanup="FAILED"),
            "BIND_SAFE_END",
        ),
        (
            lambda r: r["bind_safe"]["result"]["after"].update(
                threads=["MainThread", "pietto-deadline-x"]
            ),
            "BIND_SAFE_THREADS",
        ),
        (
            lambda r: r["bind_safe"]["result"]["after"].update(
                jobs=["pietto._project.project_job_store"]
            ),
            "BIND_SAFE_WORKSPACE",
        ),
        (
            lambda r: r["early_stop"]["result"]["outcome"].update(
                transaction="COMMIT_ACK", remote="TRANSACTION_ACK"
            ),
            "EARLY_STOP_END",
        ),
        (
            lambda r: r["early_stop"]["result"]["after"]["files"]["home"].append(
                ".pietto"
            ),
            "EARLY_STOP_FILES",
        ),
        (
            lambda r: r["early_stop"]["result"]["after"]["files"]["cwd"].append(
                "workspace.sqlite"
            ),
            "EARLY_STOP_FILES",
        ),
        (
            lambda r: r["result_check"]["result"].update(code="PIE-R3999"),
            "RESULT_CHECK",
        ),
        (
            lambda r: r["result_check"]["result"]["outcome"].update(cleanup="FAILED"),
            "RESULT_CHECK_END",
        ),
        (
            lambda r: r["authentication"]["pietto_md5"]["result"].update(
                code="PIE-R3003"
            ),
            "AUTH_pietto_md5",
        ),
        (lambda r: r["authentication"].pop("pietto_trust"), "AUTH_DENOMINATOR"),
        (
            lambda r: r["statement_timeout"]["result"].update(seconds=3.0),
            "STATEMENT_TIMEOUT_SECONDS",
        ),
        (
            lambda r: r["statement_timeout"]["result"].update(seconds=10.4),
            "STATEMENT_TIMEOUT_SECONDS",
        ),
        (
            lambda r: r["statement_timeout"]["result"].update(seconds=16.4),
            "STATEMENT_TIMEOUT_SECONDS",
        ),
        (
            lambda r: r["statement_timeout"]["result"].pop("opened"),
            "STATEMENT_TIMEOUT_SECONDS",
        ),
        (
            lambda r: r["statement_timeout"]["result"]["outcome"].update(
                remote="TRANSACTION_ACK"
            ),
            "STATEMENT_TIMEOUT",
        ),
        (
            lambda r: r["statement_timeout"]["result"]["outcome"][
                "primary"
            ].__setitem__(2, "read"),
            "STATEMENT_TIMEOUT_PHASE",
        ),
        (
            lambda r: r["statement_timeout"]["result"]["outcome"].update(
                transaction="ROLLBACK_ACK", remote="TRANSACTION_ACK"
            ),
            "STATEMENT_TIMEOUT_END",
        ),
        (
            lambda r: r["statement_timeout"]["result"]["outcome"].update(
                cleanup_failures=[]
            ),
            "STATEMENT_TIMEOUT_END",
        ),
        (
            lambda r: r["statement_timeout"]["result"]["outcome"].update(
                cancel=[False, True, False]
            ),
            "STATEMENT_TIMEOUT",
        ),
        (
            lambda r: r["manual_cancel"]["result"]["outcome"].update(
                transaction="ROLLBACK_ACK", remote="TRANSACTION_ACK", cleanup="CLOSED"
            ),
            "MANUAL_CANCEL",
        ),
        (lambda r: r["dropped"].update(returncode=1), "DROPPED"),
        (lambda r: r["dropped"]["result"].update(warnings=[]), "DROPPED_WARNING"),
        (lambda r: r["dropped"].update(during=0), "DROPPED_SESSION"),
        (lambda r: r["dropped"].update(tls=[[False, None]]), "ACTUAL_TLS"),
        (lambda r: r["dropped"].update(tls=[]), "ACTUAL_TLS"),
        (lambda r: r["dropped"].update(exit_delay=0.1), "DROPPED_EXIT_DELAY"),
        (lambda r: r["dropped"].update(after=1), "DROPPED_SESSION_LEFT"),
        (lambda r: r["cleanup"].update(status="failed"), "RESOURCE_CLEANUP"),
        (
            lambda r: r["example"].update(
                stdout=r["example"]["stdout"].replace(", origin='live'", "")
            ),
            "EXAMPLE_COMPILE",
        ),
        (lambda r: r["bundle_export"].update(returncode=1), "BUNDLE_EXPORT"),
        (
            lambda r: r["bundle_export"]["result"]["records"].update(
                expected_pin="A" * 64
            ),
            "BUNDLE_EXPORT",
        ),
        (
            lambda r: r["bundle_export"]["result"]["records"].pop("accepted_producer"),
            "BUNDLE_EXPORT",
        ),
        (lambda r: r["bundle_steps"].update(returncode=1), "BUNDLE_STEPS"),
        (lambda r: r["bundle_steps"]["records"].pop(3), "BUNDLE_STEPS"),
        (
            lambda r: r["bundle_steps"]["records"][1].update(step="again"),
            "BUNDLE_STEPS",
        ),
        (
            lambda r: r["bundle_steps"]["records"][0].update(source_present=True),
            "BUNDLE_STEPS_LOADED",
        ),
        (
            lambda r: r["bundle_steps"]["records"][0]["loaded"].update(origin="live"),
            "BUNDLE_STEPS_LOADED",
        ),
        (
            lambda r: r["bundle_steps"]["records"][1].update(
                rows=sorted(check.ROWS)[:3]
            ),
            "BUNDLE_STEPS_FIRST",
        ),
        (
            lambda r: r["bundle_steps"]["records"][1]["outcome"].update(
                transaction="ROLLBACK_ACK"
            ),
            "BUNDLE_STEPS_FIRST",
        ),
        (
            lambda r: r["bundle_steps"]["records"][2].update(code="PIE-R2007"),
            "BUNDLE_STEPS_OTHER_ROLE",
        ),
        (
            lambda r: r["bundle_steps"]["records"][2]["outcome"].update(
                transaction="ROLLBACK_ACK"
            ),
            "BUNDLE_STEPS_OTHER_ROLE",
        ),
        (
            lambda r: r["bundle_steps"]["records"][3].update(sqlstate="42P01"),
            "BUNDLE_STEPS_REVOKED",
        ),
        (
            lambda r: r["bundle_steps"]["records"][3].update(code="PIE-R2007"),
            "BUNDLE_STEPS_REVOKED",
        ),
        (
            lambda r: r["bundle_steps"]["records"][3]["outcome"].update(end="COMPLETE"),
            "BUNDLE_STEPS_REVOKED",
        ),
        (
            lambda r: r["bundle_steps"]["records"][4]["outcome"].update(end="FAILED"),
            "BUNDLE_STEPS_GRANTED",
        ),
        (
            lambda r: r["bundle_steps"]["records"][4].update(rows=sorted(check.ROWS)),
            "BUNDLE_STEPS_GRANTED",
        ),
        (
            lambda r: r["bundle_steps"]["records"][5].update(attempt="a6"),
            "BUNDLE_STEPS_REFUSED_VALUE",
        ),
        (
            lambda r: r["bundle_steps"]["records"][5].update(
                detail="slot_count_mismatch"
            ),
            "BUNDLE_STEPS_REFUSED_VALUE",
        ),
        (
            lambda r: r["bundle_steps"]["records"][5].update(
                outcome=r["bundle_steps"]["records"][1]["outcome"]
            ),
            "BUNDLE_STEPS_REFUSED_VALUE",
        ),
        (
            lambda r: r["bundle_steps"]["records"][6].update(code="PIE-R3003"),
            "BUNDLE_STEPS_AGAIN",
        ),
        (
            lambda r: r["bundle_steps"]["records"][3].update(shown=True),
            "CREDENTIAL",
        ),
        (
            lambda r: r["bundle_steps"]["records"][5].update(chained=True),
            "CREDENTIAL",
        ),
        (
            lambda r: r["bundle_steps"]["records"][6].update(attempt="a1"),
            "BUNDLE_STEPS_ATTEMPTS",
        ),
        (
            lambda r: r["bundle_steps"]["records"][7].update(
                threads=["MainThread", "pietto-deadline-x"]
            ),
            "BUNDLE_STEPS_THREADS",
        ),
        (
            lambda r: r["bundle_steps"]["records"][7].update(
                jobs=["pietto._project.project_job_store"]
            ),
            "BUNDLE_STEPS_WORKSPACE",
        ),
        (
            lambda r: r["bundle_steps"]["records"][7]["files"]["cwd"].append(
                "active_items.bundle"
            ),
            "BUNDLE_STEPS_FILES",
        ),
        (
            lambda r: r["bundle_steps"]["records"][7]["files"]["home"].append(
                ".pietto"
            ),
            "BUNDLE_STEPS_FILES",
        ),
        (lambda r: r["bundle_example"].update(returncode=1), "BUNDLE_EXAMPLE"),
        (
            lambda r: r["bundle_example"].update(
                stdout=r["bundle_example"]["stdout"].replace("3 [5]", "3 [5, 5]")
            ),
            "BUNDLE_EXAMPLE",
        ),
        (
            lambda r: r["bundle_example"].update(
                stdout=r["bundle_example"]["stdout"].replace("bundle", "live")
            ),
            "BUNDLE_EXAMPLE",
        ),
        (lambda r: r["bundle_example"].update(shown=True), "CREDENTIAL"),
        (lambda r: r["consume_example"].update(returncode=1), "CONSUME_EXAMPLE"),
        (
            lambda r: r["nested_captured"]["witness"]["log"][0][1].append(
                [
                    "LOG",
                    'execute <unnamed>: SELECT COUNT(*) FROM (SELECT 1 FROM "rows"'
                    ' LIMIT $1) AS "__pietto_nested_bound"',
                ]
            ),
            "NESTED_ENCODING",
        ),
        (
            lambda r: r["nested_full_bundle"]["witness"]["log"][0][1].pop(),
            "NESTED_ENCODING",
        ),
        (
            lambda r: r["unnest_cross"]["witness"]["log"][0][1].pop(1),
            "UNNEST_ENCODING",
        ),
        (
            lambda r: r["unnest_cross"]["witness"]["wire"][0]["back"][-1][1][
                0
            ].__setitem__(1, 23),
            "UNNEST_METADATA",
        ),
        (lambda r: r["unnest_temporal"].pop("witness"), "WITNESS_WIRE"),
        (
            lambda r: r["nested_outer_null"]["witness"]["log"][0][1].pop(),
            "COMPOSED_ENCODING",
        ),
        (
            lambda r: r["nested_long"]["result"]["rows"].__setitem__(4, [5, False]),
            "NESTED_LONG_ROWS",
        ),
        (
            lambda r: r["nested_long"]["result"]["outcome"].update(batches=1),
            "NESTED_LONG_BATCHES",
        ),
        (lambda r: r["nested_behind"]["result"]["rows"].pop(), "NESTED_BEHIND"),
        (lambda r: r["nested_closed"]["witness"].update(log=None), "WITNESS_LOG"),
        (lambda r: r["manual_cancel"].update(tls=[[False, None]]), "CANCEL_TLS"),
        (lambda r: r["manual_cancel"].pop("tls"), "CANCEL_TLS"),
        (
            lambda r: r["manual_cancel_wire"]["witness"]["wire"].pop(),
            "MANUAL_CANCEL_REQUEST",
        ),
        (
            lambda r: r["manual_cancel_wire"].update(returncode=1),
            "MANUAL_CANCEL_WIRE",
        ),
        (
            lambda r: r["manual_cancel_wire"]["result"]["outcome"].update(end="FAILED"),
            "MANUAL_CANCEL_WIRE",
        ),
        # R-W9-61: outside the set, or another fact than the direct cancel's.
        (
            lambda r: r["manual_cancel_wire"]["result"]["outcome"][
                "cancel"
            ].__setitem__(1, None),
            "MANUAL_CANCEL_WIRE",
        ),
        (
            lambda r: r["manual_cancel_wire"]["result"]["outcome"][
                "cancel"
            ].__setitem__(2, False),
            "MANUAL_CANCEL_WIRE",
        ),
        (
            lambda r: r["manual_cancel_wire"]["result"]["outcome"].update(
                cleanup_failures=[
                    ["PIE-R5001", "cancel", "ExecutionError"],
                    *check.MANUAL_FAILURES,
                ]
            ),
            "MANUAL_CANCEL_WIRE",
        ),
        (
            lambda r: r["manual_cancel_wire"]["result"]["outcome"].update(
                cleanup_failures=[*check.MANUAL_FAILURES, check.CANCEL_FAILURE]
            ),
            "MANUAL_CANCEL_WIRE",
        ),
        (
            lambda r: r["manual_cancel_wire"]["result"]["outcome"].update(
                cleanup_failures=[]
            ),
            "MANUAL_CANCEL_WIRE",
        ),
        (
            lambda r: r["manual_cancel_wire"]["result"].update(shown=True),
            "MANUAL_CANCEL_WIRE",
        ),
        (
            lambda r: r["nested_captured"]["witness"]["wire"][0]["back"].pop(0),
            "NESTED_ENCODING",
        ),
        (lambda r: r["install"].pop("execute-postgres-adbc"), "INSTALL"),
        (
            lambda r: r["package_root_rows"]["result"]["rows"].pop(),
            "PACKAGE_ROOT_ROWS",
        ),
        (
            lambda r: r["package_root_adbc"]["result"]["rows"]["rows"].pop(),
            "PACKAGE_ROOT_ADBC",
        ),
        (
            lambda r: r["package_root"]["result"]["facts"].__setitem__(9, False),
            "PACKAGE_ROOT_FACTS",
        ),
        (
            lambda r: r["package_root"]["result"]["refusals"]["recover"].__setitem__(
                1, "relay_collection_not_admitted"
            ),
            "PACKAGE_ROOT_REFUSALS",
        ),
        (
            lambda r: r["package_root"]["result"]["after"]["tables"].update(
                operation=[1, "1" * 64]
            ),
            "PACKAGE_ROOT_EFFECT",
        ),
        (
            lambda r: r["package_root"]["result"].update(sink=True),
            "PACKAGE_ROOT_EFFECT",
        ),
        (
            lambda r: r["package_root"].update(witness=_witness()),
            "PACKAGE_ROOT_SERVER",
        ),
    ),
)
def test_the_checker_refuses_each_damaged_postgres_fact(damage, reason):
    report = postgres_report()
    damage(report)
    with pytest.raises(check.Rejected, match="^" + reason + "$"):
        check.check(report)


def postgres_adbc_native_report():
    """Literal raw facts for the installed, TCP SCRAM ADBC witness."""
    report = _postgres_adbc_native_facts()
    qualified = [
        ["BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY", None],
        [check.ADBC_QUALIFY, "$1 = 'fixture', $2 = 'items'"],
        [check.ADBC_ACTIVE_STATEMENT, "$1 = '1'"],
        ["COMMIT", None],
    ]
    report["native"]["witness"] = {
        "log": [_witness(qualified)["log"][0] for _ in range(5)],
        "wire": [],
    }
    report["active_cancel"]["witness"] = _witness(cancels=1)
    report["active_server_timeout"]["witness"] = _witness()
    return report


def _postgres_adbc_native_facts():
    rows = [[2, "two"], [2, "two"], [3, "three"], [5, "five"]]

    def adbc_outcome(*args, **kwargs):
        value = _outcome(*args, **kwargs)
        value["cleanup"] = "LOCAL_CLOSED_REMOTE_UNOBSERVED"
        return value

    def completed(origin, values, count):
        outcome = adbc_outcome("COMPLETE", "COMMIT_ACK", rows=count)
        outcome["batches"] = 0 if count == 0 else 1
        return {
            "origin": origin,
            "route": "postgres_adbc",
            "sslmode": "require",
            "schema": list(check.DEMO_SCHEMA),
            "rows": copy.deepcopy(values),
            "outcome": outcome,
        }

    early = adbc_outcome("STOPPED_EARLY", "ROLLBACK_ACK", rows=1)
    early.update(source="EARLY_CLOSE", delivery="INCOMPLETE")
    cancelled = adbc_outcome(
        "CANCELLED",
        "NOT_STARTED",
        primary=["PIE-R3009", None, None, None, None],
        cancel=(True, False, False),
    )
    cancelled.update(source="FAILED", delivery="FAILED", batches=0)

    def refused_adbc_outcome():
        value = adbc_outcome(
            "FAILED",
            "NOT_STARTED",
            primary=["PIE-R2004", None, "admission", None, "OperationalError"],
        )
        value.update(source="FAILED", delivery="FAILED", batches=0)
        return value

    def active_adbc(terminal, code, *, manual=True):
        value = adbc_outcome(
            terminal,
            "UNKNOWN",
            primary=[
                code,
                None,
                "query",
                None if manual else "57014",
                "OperationalError",
            ],
            cancel=(True, True, True) if manual else (False, False, False),
        )
        value.update(
            source="FAILED",
            delivery="FAILED",
            batches=0,
            cleanup="FAILED_REMOTE_UNOBSERVED",
        )
        attempt = "active-attempt-" + terminal
        return {
            "returncode": 0,
            "blocked": [["active", "Lock"]],
            "attempt": attempt,
            "purpose": "query",
            "active": {
                "attempt": attempt,
                "closed": False,
                "statement": check.ADBC_ACTIVE_STATEMENT,
            },
            "result": {
                "active": {"attempt": attempt, "closed": False},
                "closed": True,
                "raised": "AttemptFailed",
                **({"cancel_return": True} if manual else {}),
                "outcome": value,
                "late_cancel_return": True,
                "outcome_after_late": copy.deepcopy(value),
            },
        }

    authentication = {}
    for method in ("trust", "password", "md5", "gss", "sspi"):
        authentication[method] = _ok(
            {
                "after_import": [],
                "unopened": [[], "NOT_STARTED", False],
                "code": "PIE-R2004",
                "detail": None,
                "shown": False,
                "chained": False,
                "after_open": ["pyarrow"],
                "outcome": refused_adbc_outcome(),
            }
        )
        authentication[method]["stub"] = {
            "events": [["startup", "pietto_reader", "phase66"], ["closed", "EOFError"]],
            "replied": False,
            "startup": ["pietto_reader", "phase66"],
        }
    ambient = {
        name: _ok(
            {
                "after_import": [],
                "code": "PIE-R2003",
                "detail": "ambient_connection_profile_conflict",
                "shown": False,
                "chained": False,
                "after_open": [],
            }
        )
        for name in ("SSLKEYLOGFILE", "OPENSSL_CONF", "OPENSSL_MODULES")
    }
    for record in ambient.values():
        record.update(connected=False, keylog_created=False)
    return {
        "format": check.FORMAT,
        "family": "postgres_adbc_native",
        "install": _install("execute-postgres-adbc"),
        "server": copy.deepcopy(postgres_report()["server"]),
        "native": _ok(
            {
                "after_import": [],
                "live": completed("live", rows, 4),
                "bundle": completed("bundle", rows, 4),
                "empty": completed("live", [], 0),
                "bounded": completed("live", [[2, "two"]], 1),
                "early_rows": [{"id": 2, "label": "two"}],
                "early": early,
                "cancelled": {
                    "cancel_return": True,
                    "closed": True,
                    "code": "PIE-R3009",
                    "detail": None,
                    "shown": False,
                    "chained": False,
                    "outcome": cancelled,
                },
                "driver": {
                    "prefix": "/prefix",
                    "postgresql_version": "1.13.0",
                    "manager_version": "1.13.0",
                    "module": "/prefix/lib/python3.13/site-packages/adbc_driver_postgresql/__init__.py",
                    "manager_module": "/prefix/lib/python3.13/site-packages/adbc_driver_manager/__init__.py",
                    "library": "/prefix/lib/python3.13/site-packages/adbc_driver_postgresql/libadbc_driver_postgresql.so",
                    "library_record": True,
                    "module_record": True,
                    "module_in_prefix": True,
                    "library_in_prefix": True,
                    "library_exists": True,
                },
                "mapped": [
                    "/prefix/lib/python3.13/site-packages/adbc_driver_postgresql/libadbc_driver_postgresql.so"
                ],
            }
        ),
        "authentication": authentication,
        "ambient": ambient,
        "active_cancel": active_adbc("CANCELLED", "PIE-R3009"),
        "active_server_timeout": active_adbc("FAILED", "PIE-R3002", manual=False),
        "cleanup": {"status": "success"},
    }


def test_the_checker_accepts_the_postgres_adbc_native_raw_facts():
    assert check.check(postgres_adbc_native_report()) == {
        "family": "postgres_adbc_native",
        "verdict": "ACCEPTED",
    }


def test_finish_checks_the_exclusive_json_report_with_ordered_stub_events(tmp_path):
    report = postgres_adbc_native_report()
    events = (
        ("startup", "pietto_reader", "phase66"),
        ("closed", "EOFError"),
        ("closed", "EOFError"),
    )
    for record in report["authentication"].values():
        record["stub"]["events"] = events

    verdict = probe.finish(tmp_path, report)
    written = json.loads((tmp_path / "report.json").read_text(encoding="utf-8"))
    assert written["authentication"]["trust"]["stub"]["events"] == [
        list(event) for event in events
    ]
    assert (
        verdict
        == check.check(written)
        == {
            "family": "postgres_adbc_native",
            "verdict": "ACCEPTED",
        }
    )


@pytest.mark.parametrize(
    "damage,reason",
    (
        (lambda r: r["install"].pop("execute-postgres-adbc"), "INSTALL"),
        (lambda r: r["server"]["hba"][4].__setitem__(2, "md5"), "HBA_METHODS"),
        (
            lambda r: r["native"]["result"]["live"].update(origin="bundle"),
            "ADBC_NATIVE_LIVE",
        ),
        (
            lambda r: r["native"]["result"]["live"]["outcome"].update(cleanup="CLOSED"),
            "ADBC_NATIVE_LIVE",
        ),
        (
            lambda r: r["native"]["result"]["bundle"]["rows"].reverse(),
            "ADBC_NATIVE_BUNDLE",
        ),
        (
            lambda r: r["native"]["result"]["early"].update(
                remote="REMOTE_QUIESCENCE_UNCONFIRMED"
            ),
            "ADBC_EARLY_CLOSE",
        ),
        (
            lambda r: r["native"]["result"]["cancelled"]["outcome"].update(
                transaction="COMMIT_ACK"
            ),
            "ADBC_CANCEL",
        ),
        (
            lambda r: r["native"]["result"]["mapped"].append("/usr/lib/libpq.so.5"),
            "ADBC_DRIVER_MAPPED",
        ),
        (
            lambda r: r["active_cancel"]["active"].update(statement="SELECT 1"),
            "ADBC_ACTIVE_CANCEL_STATEMENT",
        ),
        (
            lambda r: r["active_cancel"]["result"].update(active={"purpose": "query"}),
            "ADBC_ACTIVE_CANCEL_STATEMENT",
        ),
        (
            lambda r: r["active_server_timeout"].update(blocked=[]),
            "ADBC_ACTIVE_SERVER_TIMEOUT_BARRIER",
        ),
        (
            lambda r: r["active_server_timeout"]["result"].update(cancel_return=False),
            "ADBC_ACTIVE_SERVER_TIMEOUT",
        ),
        (
            lambda r: r["active_cancel"]["result"]["outcome"].update(end="DEADLINE"),
            "ADBC_ACTIVE_CANCEL",
        ),
        (
            lambda r: r["active_server_timeout"]["result"]["outcome"].update(
                transaction="COMMIT_ACK"
            ),
            "ADBC_ACTIVE_SERVER_TIMEOUT",
        ),
        (
            lambda r: r["active_cancel"]["result"]["outcome"].update(
                cancel=[True, False, True]
            ),
            "ADBC_ACTIVE_CANCEL",
        ),
        (
            lambda r: r["active_server_timeout"]["result"].update(
                outcome_after_late={}
            ),
            "ADBC_ACTIVE_SERVER_TIMEOUT",
        ),
        (
            lambda r: r["native"]["result"]["driver"].update(library_record=False),
            "ADBC_DRIVER_RECORD",
        ),
        (
            lambda r: r["authentication"]["password"]["stub"].update(replied=True),
            "ADBC_AUTH_password",
        ),
        (
            lambda r: r["authentication"]["gss"]["result"]["outcome"].update(
                cleanup="CLOSED"
            ),
            "ADBC_AUTH_gss",
        ),
        (
            lambda r: r["authentication"]["md5"]["result"].update(shown=True),
            "ADBC_AUTH_md5",
        ),
        (
            lambda r: r["ambient"]["SSLKEYLOGFILE"].update(keylog_created=True),
            "ADBC_NATIVE_AMBIENT_SSLKEYLOGFILE",
        ),
        (
            lambda r: r["ambient"]["OPENSSL_CONF"]["result"].update(
                after_open=["pyarrow"]
            ),
            "ADBC_NATIVE_AMBIENT_OPENSSL_CONF",
        ),
        (lambda r: r["native"]["witness"]["log"].pop(), "ADBC_QUALIFICATION"),
        (
            lambda r: r["native"]["witness"]["log"][0][1].pop(1),
            "ADBC_QUALIFICATION",
        ),
        (
            lambda r: r["native"]["witness"]["log"][2][1].pop(4),
            "ADBC_QUALIFICATION",
        ),
        (
            lambda r: r["active_cancel"]["witness"]["wire"].pop(),
            "ADBC_ACTIVE_CANCEL_CANCEL_REQUEST",
        ),
        (
            lambda r: r["active_server_timeout"]["witness"]["wire"].append(
                {"first": [["cancel"]]}
            ),
            "ADBC_ACTIVE_SERVER_TIMEOUT_CANCEL_REQUEST",
        ),
        (lambda r: r["cleanup"].update(status="failed"), "RESOURCE_CLEANUP"),
    ),
)
def test_the_checker_refuses_each_damaged_postgres_adbc_native_fact(damage, reason):
    report = postgres_adbc_native_report()
    damage(report)
    with pytest.raises(check.Rejected, match="^" + reason + "$"):
        check.check(report)


def postgres_tls_report(wheel="pietto-0.2.3-cp313-abi3-manylinux_2_28_x86_64.whl"):
    """Literal raw facts of the TLS cells as `wheel` records them: 0.2.3's
    facts, and for a native wheel RG-SW-23's cell refused like `mismatch`."""
    native = not wheel.endswith("-py3-none-any.whl")
    digests = {
        name: format(i, "x") * 64 for i, name in enumerate(check.TLS_MATERIAL, 1)
    }
    cells = {}
    for cell in check.TLS_CELLS:
        for route in check.TLS_ROUTES:
            name = cell + "/" + route
            source = "mismatch" if native and name in check.TLS_REGISTERED else cell
            facts = check.tls_expected(source, route)
            log = [
                [
                    "pietto_reader",
                    [
                        [
                            "LOG",
                            "connection authorized: user=pietto_reader database=phase66"
                            " application_name=pietto_private_execution"
                            + (
                                ""
                                if protocol is None
                                else f" SSL enabled (protocol={protocol},"
                                " cipher=TLS_AES_256_GCM_SHA384, bits=256)"
                            ),
                        ],
                        ["LOG", "statement: COMMIT"],
                    ],
                ]
                for protocol in facts["readers"]
            ]
            if source == "wrong_ca":
                alert = "could not accept SSL connection: tlsv1 alert unknown ca"
                log = [["[unknown]", [["LOG", alert]]]]
            cells[name] = {
                "returncode": 0,
                "result": facts["result"],
                "witness": {"log": log},
                "cell": list(check.TLS_CELLS[cell]),
            }
    return {
        "format": check.FORMAT,
        "family": "postgres_tls",
        "context": {"wheel": wheel},
        "install": _install("execute-postgres", "execute-postgres-adbc"),
        "server": copy.deepcopy(postgres_report()["server"]),
        "certificates": digests,
        "served": {name: digests[name] for name in ("server", "elsewhere", "common")},
        "cells": cells,
        "cleanup": {"status": "success"},
    }


@pytest.mark.parametrize(
    ("wheel", "registered"),
    (
        ("pietto-0.2.3-cp313-abi3-manylinux_2_28_x86_64.whl", ["RG-SW-23"]),
        ("pietto-0.2.3-py3-none-any.whl", []),
    ),
)
def test_the_checker_accepts_the_tls_cells_of_both_builds(wheel, registered):
    assert check.check(postgres_tls_report(wheel)) == {
        "family": "postgres_tls",
        "verdict": "ACCEPTED",
        "registered": registered,
    }


def _reader(record, protocol):
    record["witness"]["log"][0][1][0][1] = (
        "connection authorized: user=pietto_reader database=phase66"
        + ("" if protocol is None else f" SSL enabled (protocol={protocol}, bits=256)")
    )


@pytest.mark.parametrize(
    ("damage", "reason"),
    (
        # RG-SW-23 is the native build's: on 0.2.3 that cell connects.
        (
            lambda r: r["context"].update(wheel="pietto-0.2.3-py3-none-any.whl"),
            "TLS_COMMON_NAME_POSTGRES_ROWS",
        ),
        # A refusal that reached the server's startup is no TLS refusal.
        (
            lambda r: r["cells"]["wrong_ca/postgres_rows"]["witness"].update(
                log=[["pietto_reader", [["LOG", "connection authorized: user=x"]]]]
            ),
            "TLS_WRONG_CA_POSTGRES_ROWS",
        ),
        (
            lambda r: r["cells"]["mismatch/postgres_adbc"]["result"].update(
                rows=[[2, "two"]]
            ),
            "TLS_MISMATCH_POSTGRES_ADBC",
        ),
        (
            lambda r: r["cells"]["wrong_ca/postgres_adbc"]["result"]["refused"].update(
                shown=True
            ),
            "TLS_WRONG_CA_POSTGRES_ADBC",
        ),
        (
            lambda r: _reader(r["cells"]["verified/postgres_rows"], "TLSv1.2"),
            "TLS_VERIFIED_POSTGRES_ROWS",
        ),
        (
            lambda r: _reader(r["cells"]["require/postgres_adbc"], None),
            "TLS_REQUIRE_POSTGRES_ADBC",
        ),
        (
            lambda r: _reader(r["cells"]["disable/postgres_rows"], "TLSv1.3"),
            "TLS_DISABLE_POSTGRES_ROWS",
        ),
        (
            lambda r: r["cells"]["common_name/postgres_adbc"]["result"][
                "outcome"
            ].update(end="FAILED"),
            "TLS_COMMON_NAME_POSTGRES_ADBC",
        ),
        (
            lambda r: r["cells"]["require/postgres_rows"]["witness"]["log"].append(
                ["pietto_manager", []]
            ),
            "TLS_REQUIRE_POSTGRES_ROWS_SESSION",
        ),
        (lambda r: r["cells"].pop("disable/postgres_adbc"), "TLS_CELLS"),
        # The cell ran with another CA file than its table names.
        (
            lambda r: r["cells"]["wrong_ca/postgres_rows"].update(
                cell=["server", "require", "ca"]
            ),
            "TLS_WRONG_CA_POSTGRES_ROWS",
        ),
        (lambda r: r["served"].update(common=r["certificates"]["ca"]), "TLS_SERVED"),
        (lambda r: r["certificates"].pop("other_ca"), "TLS_MATERIAL"),
        (lambda r: r["cleanup"].update(status="failed"), "RESOURCE_CLEANUP"),
    ),
)
def test_the_checker_refuses_each_damaged_tls_fact(damage, reason):
    report = postgres_tls_report()
    damage(report)
    with pytest.raises(check.Rejected, match="^" + reason + "$"):
        check.check(report)


def test_the_fixture_holds_every_key_that_its_programs_declare(tmp_path):
    """Each program compiles, and the route asks the catalog for a key that an
    order relies on (PIE-R2007), so each `unique` is one of its table. Only the
    rows that repeat an id have none: no order of their programs reads it."""
    import _pietto_harness_nested_metamorphic as metamorphic

    projects = [
        api.write_nested_collect(tmp_path, closed=False),
        api.write_nested_collect(tmp_path, closed=True),
        api.write_nested_long(tmp_path / "long"),
        api.write_nested_unnest(tmp_path / "unnest", "U1_cross"),
        api.write_nested_unnest(tmp_path / "decimal", "U1_cross", decimal256=True),
        api.write_composed_nested(tmp_path / "composed"),
        api.write_composed_nested(tmp_path / "outer", outer=True),
        api.write_grouped_composed_nested(tmp_path / "grouped"),
    ]
    projects += [
        api.write_nested_program(
            tmp_path / dataset / profile / member.name,
            member.files,
            leaves,
            relation_prefix=f"pietto_s21_{dataset.lower()}_",
        )
        for profile, leaves in metamorphic.NATIVE_LEAVES.items()
        for dataset in metamorphic.NATIVE_DATASETS
        for member in metamorphic.corpus(leaves)
        if member.name in metamorphic.NATIVE_PROGRAMS[profile]
    ]
    asked = set()
    for project in projects:
        _compiled(project)
        text = "".join(p.read_text() for p in sorted(project.glob("*.pietto")))
        shape = r"(?m)^shape (\w+):\n(?:    .+\n)*?    \w+ = unique\((.+)\)$"
        keys = dict(re.findall(shape, text))
        shapes = dict(re.findall(r"(?m)^source (\w+): (\w+) = ", text))
        for source in json.loads((project / "contract.json").read_text())["sources"]:
            if key := keys.get(shapes[source["selector"]["name"]]):
                asked.add(f"public.{source['relation']['name']} ADD UNIQUE ({key})")
    asked.remove("public.rows ADD UNIQUE (id)")
    statements = probe.statements(dict.fromkeys(probe.ROLES, "x"))
    held = {s.removeprefix("ALTER TABLE ") for s in statements if "ADD UNIQUE" in s}
    assert held == asked
    # What lets a query wait is an index of the fixture, and never the table.
    index = probe.HOLD.removeprefix("REINDEX INDEX fixture.")
    assert any(s.startswith(f"CREATE INDEX {index} ON ") for s in statements)


def _compiled(project, *, kind="query", name="result", literal_policy="preserve"):
    """The SQL of one export, compiled as the probes compile it."""
    import pietto.execution as execution

    query = execution.compile_query(
        project,
        module="main.pietto",
        kind=kind,
        name=name,
        dialect="postgres",
        emission_contract="contract.json",
        literal_policy=literal_policy,
    )
    assert query.emission is not None
    return json.loads(query.emission)["sql"]


def test_the_adbc_probe_waits_for_the_statement_that_the_compiler_writes(tmp_path):
    sql = {
        tail: _compiled(
            api.write_example(tmp_path / str(n), tail=tail),
            kind="table",
            name="active_items",
            literal_policy="bind-safe",
        )
        for n, tail in enumerate(("", probe.ORDERED, probe.LIMITED))
    }
    assert sql[probe.ORDERED] == check.ADBC_ACTIVE_STATEMENT
    assert len(set(sql.values())) == 3


def test_the_fixture_is_the_documented_setup_and_hides_every_password():
    """The fixture runs the documented relation and role statements (database
    `app` replaced), its rows are the oracle's, the reader's password reaches
    the server only as a verifier, and pg_hba.conf has the documented reader
    lines in place, first match first."""
    passwords = {role: f"secret-{n}" for n, role in enumerate(probe.ROLES)}
    statements = probe.statements(passwords)
    relation = api.statements(api.example_blocks()["sql"])
    assert list(statements[: len(relation)]) == relation
    insert = relation[-1].removeprefix("INSERT INTO fixture.items VALUES ")
    assert ast.literal_eval("[" + insert + "]") == list(probe.ROWS)
    kept = [list(row) for row in probe.ROWS if row[0] > 1]
    assert sorted(kept) == sorted(check.ROWS)
    assert all(0 <= row[0] <= 100 for row in probe.ROWS)
    assert any(row[0] > 100 for row in probe.WIDE_ROWS)
    role = [
        s.replace(" DATABASE app ", " DATABASE phase66 ")
        for s in api.statements(api.setup_blocks()["sql"])
    ]
    assert all(s in statements for s in role)
    assert "ALTER ROLE pietto_reader SET statement_timeout = 0" in statements
    with_secret = [s for s in statements if any(p in s for p in passwords.values())]
    assert [s.split()[2] for s in with_secret] == ["pietto_cleartext", "pietto_md5"]
    md5 = statements.index("SET password_encryption = 'md5'")
    assert statements[md5 + 1].startswith("CREATE ROLE pietto_md5")
    assert statements[md5 + 2] == "RESET password_encryption"
    lines = [line.split() for line in probe.hba()]
    assert [(m[0], m[2], m[-1]) for m in lines] == [
        (row[0], row[1][0], row[2]) for row in check.HBA
    ]
    assert {m[2]: m[-1] for m in lines if m[2] in probe.ROLES} == probe.ROLES
    assert json.loads(json.dumps(postgres_report())) == postgres_report()
    # The bundle steps revoke and grant again exactly the documented grant,
    # with roles of the fixture.
    assert probe.PRIVILEGE["granted"] in api.statements(api.setup_blocks()["sql"])
    assert probe.PRIVILEGE["revoked"] == probe.PRIVILEGE["granted"].replace(
        "GRANT", "REVOKE"
    ).replace(" TO ", " FROM ")
    assert [s["name"] for s in probe.BUNDLE_STEPS] == list(check.STEPS)
    assert {s["user"] for s in probe.BUNDLE_STEPS} <= set(probe.ROLES)


def test_the_bundle_oracles_are_the_documented_output():
    """The documented bundle script's printed lines are the checker's oracle,
    computed from the fixture's rows for the values 1 and 3."""
    docs = (ROOT / "docs/execution.md").read_text(encoding="utf-8")
    section = docs.split("\n## Query bundles\n", 1)[1].split("\n## ", 1)[0]
    printed = " ".join(section.split("It prints", 1)[1].split("\n\n", 1)[0].split())
    assert printed == (
        "`"
        + check.BUNDLE_EXAMPLE[0]
        + "`, then `"
        + check.BUNDLE_EXAMPLE[1]
        + "` and `"
        + check.BUNDLE_EXAMPLE[2]
        + "`."
    )
    for line, value in zip(check.BUNDLE_EXAMPLE[1:], (1, 3), strict=True):
        ids = sorted(i for i, _label in probe.ROWS if i > value)
        assert line == f"{value} {ids} COMPLETE"
    assert [[i, label] for i, label in probe.ROWS if i > 3] == [[5, "five"]]


class _Cursor:
    def __init__(self, executed):
        self.executed = executed

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        return False

    def execute(self, statement):
        text = statement if type(statement) is str else statement.as_string(None)
        self.executed.append(text)


def test_the_reader_password_is_set_as_the_documented_password_command():
    """Like psql's `\\password`, only a verifier libpq computed reaches the
    server, after the documented SET commands that keep the session from
    logging it and choose SCRAM-SHA-256."""
    executed: list[str] = []
    requested = []

    def encrypt(password, user, algorithm=None):
        requested.append((password, user, algorithm))
        return b"SCRAM-SHA-256$4096:c2FsdA==$c3RvcmVk:c2VydmVy"

    manager = type(
        "Manager",
        (),
        {
            "cursor": lambda self: _Cursor(executed),
            "pgconn": type("PGconn", (), {"encrypt_password": staticmethod(encrypt)})(),
        },
    )()
    probe.set_password(manager, "pietto_reader", "never-sent")
    assert requested == [(b"never-sent", b"pietto_reader", None)]
    assert executed == [
        "SET log_statement = 'none'",
        "SET log_min_error_statement = 'panic'",
        "SET password_encryption = 'scram-sha-256'",
        'ALTER USER "pietto_reader" PASSWORD'
        " 'SCRAM-SHA-256$4096:c2FsdA==$c3RvcmVk:c2VydmVy'",
    ]


# The Phase70 joint acceptance (S17): the database-free facts of every shape on
# every route from the installed package, the runner's native steps through a stand-in
# owner, and the independent checker's laws.


def _standing(value):
    """A value of the type and the text that an oracle names, or the oracle's own."""
    if not isinstance(value, dict):
        return value
    return type(value["type"], (), {"__str__": lambda _: value["text"]})()


class _JointBatch:
    """A stand-in result batch; the stand-in `pyarrow.record_batch` returns it."""

    def __init__(self, rows):
        self.rows = rows

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        return None

    def to_pylist(self):
        return [dict(enumerate(map(_standing, row))) for row in self.rows]


class _JointResults(_JointBatch):
    """A stand-in result handle or verified export of one batch."""

    outcome = SimpleNamespace(end="COMPLETE", transaction="COMMIT_ACK", primary=None)

    def __iter__(self):
        return iter((_JointBatch(self.rows),))


class _JointFailed(_JointResults):
    """A stand-in result handle whose first read is the server's error."""

    def __init__(self, error):
        self.error = error

    def __iter__(self):
        raise self.error


class _JointReader:
    def __init__(self, rows, end):
        self.items = [SimpleNamespace(batch=_JointBatch(rows)), end]

    def next(self, rows, *, operation):
        return self.items.pop(0)

    def ack(self, item, *, operation):
        return None

    def close(self):
        return None


def _joint_stand_in():
    """The public module, with each call the runner's native steps make bound
    to its real signature (kept visible for `parameters=`) and answered from
    the checker's oracle of the shape in `module.shape` by a stand-in owner of
    one generation per workspace."""
    import pietto.execution as real
    from pietto.execution._errors import failure

    module = SimpleNamespace(**{name: getattr(real, name) for name in real.__all__})

    def answers(name):
        signature = inspect.signature(getattr(real, name))

        def decorate(body):
            def call(*args, **keywords):
                return body(**signature.bind(*args, **keywords).arguments)

            call.__signature__ = signature  # type: ignore[attr-defined]
            setattr(module, name, call)
            return body

        return decorate

    def oracle():
        return joint_check.ORACLES[module.shape.name]

    def rows(parameters):
        return oracle()["rows"][module.shape.bindings.index(parameters)]

    def failed(route):
        """The server's error and the attempt it ends on `route`, as
        documented."""
        code, state = oracle()["failure"]
        end, transaction, cleanup, failures = {
            "postgres_rows": ("FAILED", "UNKNOWN", "FAILED", ("PIE-R5001",)),
            "postgres_adbc": (
                "FAILED",
                "UNKNOWN",
                "LOCAL_CLOSED_REMOTE_UNOBSERVED",
                (),
            ),
            "mysql_rows": ("FAILED", "ROLLBACK_ACK", "CLOSED", ()),
        }[route]
        outcome = SimpleNamespace(
            end=end,
            transaction=transaction,
            cleanup=cleanup,
            cleanup_failures=tuple(
                failure(item, phase="transaction") for item in failures
            ),
        )
        return real.AttemptFailed(failure(code, sqlstate=state), outcome=outcome)  # type: ignore[arg-type]

    def saved(workspace, values, parameters):
        """The saved binding, typed, as a restatement must repeat it."""
        workspace.binding = typed(values, parameters)

    def typed(values, parameters):
        named = sorted((parameters or {}).items())
        return [(type(v), v) for v in values], [(k, type(v), v) for k, v in named]

    def restating(workspace, values, parameters):
        if typed(values, parameters) != workspace.binding:
            raise real.RequestRejected(failure("PIE-R1009", "saved_binding_mismatch"))

    def generation(workspace, rows, closings, frontier=None):
        workspace.rows = rows
        workspace.current = SimpleNamespace(
            identity="gen-1",
            checkpoint="ckp-1",
            frontier=len(rows) if frontier is None else frontier,
            holes=(),
            observed_end=len(rows) if frontier is None else None,
            closings=tuple("close-" + str(i) for i in range(closings)),
        )

    def reply(terminal):
        return SimpleNamespace(
            job="job-1",
            generation="gen-1",
            terminal=terminal,
            settlement="RELEASED",
            cleanup=None,
        )

    @answers("execute")
    def _execute(query, route, parameters=None, **rest):
        if "failure" in oracle():
            return _JointFailed(failed(route))
        return _JointResults(rows(parameters))

    @answers("create_workspace")
    def _create(root, budget_bytes):
        return SimpleNamespace(root=str(root), released=set())

    @answers("inspect_job")
    def _inspect(workspace, job):
        return SimpleNamespace(generations=(workspace.current,))

    @answers("save")
    def _save(workspace, query, values, parameters=None, **rest):
        if "failure" in oracle():
            return reply("FAILED")
        saved(workspace, values, parameters)
        generation(workspace, rows(parameters), 1)
        return reply("COMPLETED")

    @answers("open_saved_read")
    def _open(workspace, consumer, values, parameters=None, **rest):
        restating(workspace, values, parameters)
        if consumer in workspace.released:
            raise real.RequestRejected(
                failure("PIE-R1009", "internal_consumer_released")
            )
        n = len(workspace.rows)
        end = real.SavedReadEnd("SAVED_SCOPE_EXHAUSTED", "gen-1", "ckp-1", n, n)
        return _JointReader(workspace.rows, end)

    @answers("verified_export")
    def _export(workspace, **rest):
        return _JointResults(workspace.rows)

    @answers("publish_saved_generation")
    def _publish(workspace, **rest):
        return SimpleNamespace(terminal="PUBLISHED", extent=len(workspace.rows))

    @answers("release_saved_read")
    def _release(workspace, consumer, **rest):
        workspace.released.add(consumer)
        return SimpleNamespace(kind="release_retention")

    @answers("save_recoverable")
    def _prefix(workspace, query, values, parameters=None, **rest):
        saved(workspace, values, parameters)
        generation(workspace, rows(parameters), 1, frontier=8)
        return reply("FAILED")

    @answers("recover")
    def _recover(workspace, values, parameters=None, **rest):
        restating(workspace, values, parameters)
        generation(workspace, workspace.rows, 2)
        return reply("COMPLETED")

    @answers("create_reference_sink")
    def _sink(root, namespace, epoch, retention_seconds, **rest):
        return SimpleNamespace(
            root=str(root),
            identity="sink-1",
            namespace=namespace,
            epoch=epoch,
            retention="r",
            budget_bytes=1,
            busy_seconds=5.0,
        )

    @answers("relay_live")
    def _relay(workspace, query, parameters=None, **rest):
        if "failure" in oracle():
            return reply("FAILED")
        generation(workspace, rows(parameters), 1)
        return reply("COMPLETED")

    return module


@pytest.fixture(scope="module")
def joint_shape(tmp_path_factory):
    """`joint_shape(name)`: a copy of one shape's database-free facts on every
    route from the installed package, with the runner's native steps through the
    stand-in owner. Each shape compiles once per target and module, when a
    test first needs it."""
    stand_in = _joint_stand_in()
    work = tmp_path_factory.mktemp("joint")
    arrow = ModuleType("pyarrow")
    setattr(arrow, "record_batch", lambda batch: batch)
    found: dict[str, Any] = {}

    def native(case, probes):
        stand_in.shape = case.shape
        access, schemas = joint.probe_inputs(case.target, work / "ca.pem")
        inputs = {"access": access, "schemas": schemas, "providers": ()}
        with pytest.MonkeyPatch.context() as patch:
            patch.setitem(sys.modules, "pyarrow", arrow)
            return joint._native(replace(case, execution=stand_in), probes, inputs)

    def facts(name):
        if name not in found:
            table = tuple(shape for shape in joint.SHAPES if shape.name == name)
            report = joint.offline_report(work / name, native, table)
            found[name] = report["shapes"][name]
        return copy.deepcopy(found[name])

    return facts


def _offline(record):
    """One shape's facts without the native steps, as `offline_report`."""
    for facts in record["routes"].values():
        del facts["native"]
    return record


@pytest.mark.parametrize("name", list(joint_check.ORACLES))
def test_offline_joint_facts_match_the_literal_oracles(joint_shape, name):
    """Compile, bundle, the pre-connect probe of every operation and the
    parameter negatives match the checker's literal oracle on every route; no
    probe connected or reached a workspace it was refused before."""
    joint_check.check_shape(
        name, _offline(joint_shape(name)), "offline", list(joint_check.ROUTES)
    )


def _sql(dialect, change):
    def damage(record):
        fact = record["dialects"][dialect]["compile"]
        fact["sql"] = change(fact["sql"])

    return damage


def _probe_fact(route, operation, **changes):
    return lambda record: record["routes"][route]["probe"][operation].update(changes)


OFFLINE_DAMAGES = {
    "COMPILE_let_chain_postgres": (
        "let_chain",
        lambda r: r["dialects"]["postgres"]["compile"].update(slots=[]),
    ),
    "SQL_let_chain_postgres": ("let_chain", _sql("postgres", lambda s: s + " $2")),
    "SQL_param_where_mysql": ("param_where", _sql("mysql", lambda s: s + " ?")),
    "BUNDLE_let_chain_mysql": (
        "let_chain",
        lambda r: r["dialects"]["mysql"]["bundle"]["reexported"].__setitem__(1, False),
    ),
    # A loaded parameterized query keeps its declared parameters.
    "BUNDLE_param_where_postgres": (
        "param_where",
        lambda r: r["dialects"]["postgres"]["bundle"]["query"].__setitem__(7, []),
    ),
    "PROBE_let_chain_postgres_rows_execute": (
        "let_chain",
        _probe_fact("postgres_rows", "execute", connected=True),
    ),
    "PROBE_let_chain_mysql_rows_save": (
        "let_chain",
        _probe_fact("mysql_rows", "save", workspace=True),
    ),
    "PROBE_let_chain_postgres_adbc_recover": (
        "let_chain",
        _probe_fact("postgres_adbc", "recover", detail="internal_workspace_identity"),
    ),
    "PROBE_let_chain_postgres_rows_relay_live": (
        "let_chain",
        _probe_fact("postgres_rows", "relay_live", code="PIE-R1009"),
    ),
    # Every route runs a query that declares parameters.
    "PROBE_param_where_postgres_adbc_execute": (
        "param_where",
        _probe_fact(
            "postgres_adbc",
            "execute",
            outcome="refused",
            code="PIE-R1003",
            detail="PUBLIC_PARAMETERS_ROUTE",
        ),
    ),
    "PROBE_param_where_mysql_rows_save_recoverable": (
        "param_where",
        _probe_fact("mysql_rows", "save_recoverable", connected=True),
    ),
    "NEGATIVE_param_where_postgres_rows_obligation": (
        "param_where",
        lambda r: r["routes"]["postgres_rows"]["negatives"]["obligation"].update(
            code="PIE-R1006"
        ),
    ),
    "NEGATIVE_param_where_mysql_rows": (
        "param_where",
        lambda r: r["routes"]["mysql_rows"]["negatives"].pop("missing"),
    ),
    "NATIVE_let_chain_postgres_rows": (
        "let_chain",
        lambda r: r["routes"]["postgres_rows"].update(native={}),
    ),
    "DIALECTS_let_chain": ("let_chain", lambda r: r["dialects"].pop("mysql")),
    "ROUTES_let_chain": ("let_chain", lambda r: r["routes"].pop("postgres_adbc")),
    # An R2 refusal must be its shape's own word, before any workspace.
    "PROBE_computed_key_join_postgres_adbc_save_recoverable": (
        "computed_key_join",
        _probe_fact(
            "postgres_adbc",
            "save_recoverable",
            code="PIE-R1009",
            detail="internal_workspace_object",
        ),
    ),
    "PROBE_values_join_mysql_rows_recover": (
        "values_join",
        _probe_fact(
            "mysql_rows", "recover", detail="refinement_relation_read_not_admitted"
        ),
    ),
    "PROBE_in_closed_postgres_rows_save_recoverable": (
        "in_closed",
        _probe_fact(
            "postgres_rows",
            "save_recoverable",
            detail="recovery_values_not_admitted",
        ),
    ),
    # A sourceless VALUES query still needs a compiled bundle and route.
    "COMPILE_values_only_mysql": (
        "values_only",
        lambda r: r["dialects"]["mysql"]["compile"].update(outcome="rejected"),
    ),
    "BUNDLE_values_only_mysql": (
        "values_only",
        lambda r: r["dialects"]["mysql"].update(bundle=None),
    ),
    "ROUTES_values_only": (
        "values_only",
        lambda r: r["routes"].pop("mysql_rows"),
    ),
    # MySQL BLOCKS the table function itself.
    "COMPILE_series_only_mysql": (
        "series_only",
        lambda r: r["dialects"]["mysql"]["compile"]["details"].pop(),
    ),
    "PROBE_lateral_left_mysql_rows_recover": (
        "lateral_left",
        _probe_fact(
            "mysql_rows", "recover", detail="refinement_relation_read_not_admitted"
        ),
    ),
    "PROBE_series_join_postgres_rows_save_recoverable": (
        "series_join",
        _probe_fact(
            "postgres_rows",
            "save_recoverable",
            detail="recovery_values_not_admitted",
        ),
    ),
    "SQL_param_capture_mysql": ("param_capture", _sql("mysql", lambda s: s + " ?")),
}


@pytest.mark.parametrize("reason", sorted(OFFLINE_DAMAGES))
def test_the_joint_checker_refuses_each_damaged_offline_fact(joint_shape, reason):
    name, damage = OFFLINE_DAMAGES[reason]
    record = _offline(joint_shape(name))
    damage(record)
    with pytest.raises(joint_check.Rejected, match="^" + reason + "$"):
        joint_check.check_shape(name, record, "offline", list(joint_check.ROUTES))


@pytest.mark.parametrize(
    ("damage", "reason"),
    (
        (lambda r: r.update(format="pietto.execution-joint-acceptance.v0"), "FORMAT"),
        (lambda r: r.update(mode="installed"), "MODE"),
        (lambda r: r["shapes"].pop("let_chain"), "SHAPES"),
    ),
)
def test_the_joint_checker_refuses_a_damaged_envelope(
    joint_shape, monkeypatch, damage, reason
):
    oracles = {"let_chain": joint_check.ORACLES["let_chain"]}
    monkeypatch.setattr(joint_check, "ORACLES", oracles)
    report = {
        "format": joint_check.FORMAT,
        "mode": "offline",
        "shapes": {"let_chain": _offline(joint_shape("let_chain"))},
    }
    damage(report)
    with pytest.raises(joint_check.Rejected, match="^" + reason + "$"):
        joint_check.check(report)


@pytest.mark.parametrize("name", list(joint_check.ORACLES))
def test_the_runner_native_steps_bind_the_public_signatures(joint_shape, name):
    """Every native step binds the real public signature and records what the
    checker reads: exactly the operations whose probes passed, on every
    route, with the oracle's rows or the server's failure."""
    joint_check.check_shape(name, joint_shape(name), "native", list(joint_check.ROUTES))


def _native_of(route, *path):
    def damage(record, change):
        value = record["routes"][route]["native"]
        for key in path:
            value = value[key]
        change(value)

    return damage


NATIVE_DAMAGES = {
    "EXECUTE_let_chain_postgres_rows": (
        _native_of("postgres_rows", "execute", 0, "live", "rows"),
        lambda rows: rows.pop(),
    ),
    "LOADED_let_chain_mysql_rows": (
        _native_of("mysql_rows", "execute", 0, "loaded"),
        lambda fact: fact.update(end="FAILED"),
    ),
    "SAVE_let_chain_postgres_adbc": (
        _native_of("postgres_adbc", "save"),
        lambda fact: fact.update(closings=2),
    ),
    "R1_let_chain_postgres_rows": (
        _native_of("postgres_rows", "save", "r1"),
        lambda fact: fact["end"].__setitem__(3, 0),
    ),
    "R1_EXPORT_let_chain_postgres_rows": (
        _native_of("postgres_rows", "save", "r1", "export"),
        lambda rows: rows.append([1, None]),
    ),
    "R1_PUBLICATION_let_chain_mysql_rows": (
        _native_of("mysql_rows", "save", "r1"),
        lambda fact: fact.update(publication=["FAILED", 16]),
    ),
    "R1_VECTOR_let_chain_postgres_rows": (
        _native_of("postgres_rows", "save", "r1", "vectors"),
        lambda fact: fact.update(bool_for_int={"outcome": "opened"}),
    ),
    "R1_RELEASE_let_chain_postgres_adbc": (
        _native_of("postgres_adbc", "save", "r1"),
        lambda fact: fact.update(released_reopen={"outcome": "opened"}),
    ),
    "R2_let_chain_postgres_rows": (
        _native_of("postgres_rows", "r2"),
        lambda fact: fact.update(prefix=["COMPLETED", False]),
    ),
    "RELAY_let_chain_mysql_rows": (
        _native_of("mysql_rows", "relay_live"),
        lambda fact: fact.update(extent=15),
    ),
    # R2 of a shape of fewer than nine rows runs its probes only.
    "NATIVE_param_where_postgres_adbc": (
        _native_of("postgres_adbc"),
        lambda fact: fact.update(r2={}),
    ),
    "R1_RESTATED_param_where_mysql_rows": (
        _native_of("mysql_rows", "save", "r1", "restated"),
        lambda fact: fact.update(empty_for_null={"outcome": "opened"}),
    ),
    "R1_RESTATED_param_r2_postgres_rows": (
        _native_of("postgres_rows", "save", "r1", "restated"),
        lambda fact: fact.pop("missing"),
    ),
    "R2_RESTATED_param_r2_postgres_adbc": (
        _native_of("postgres_adbc", "r2", "restated"),
        lambda fact: fact.update(bool_for_int={"outcome": "recovered"}),
    ),
    "R2_param_r2_mysql_rows": (
        _native_of("mysql_rows", "r2", "rows"),
        lambda rows: rows.remove([1, 1]),
    ),
    "RELAY_param_capture_postgres_rows": (
        _native_of("postgres_rows", "relay_live"),
        lambda fact: fact.update(extent=6),
    ),
    # LEFT keeps a left row whose every pair the ON rejects, once, as NULL.
    "EXECUTE_lateral_left_postgres_adbc": (
        _native_of("postgres_adbc", "execute", 0, "live", "rows"),
        lambda rows: rows.remove([1, None]),
    ),
    # A LIMIT taken before the correlation would make `b` FALSE for BIG.
    "LOADED_in_limit_postgres_rows": (
        _native_of("postgres_rows", "execute", 0, "loaded", "rows"),
        lambda rows: next(row for row in rows if row[0] != 0).__setitem__(2, False),
    ),
    "EXECUTE_param_where_postgres_rows": (
        _native_of("postgres_rows", "execute"),
        lambda runs: runs.pop(),
    ),
    "LOADED_param_where_postgres_rows": (
        _native_of("postgres_rows", "execute", 1),
        lambda run: run.update(loaded={}),
    ),
    "R2_let_reuse_mysql_rows": (
        _native_of("mysql_rows", "r2", "rows"),
        lambda rows: rows.remove([0, 1]),
    ),
    "EXECUTE_values_only_postgres_adbc": (
        _native_of("postgres_adbc", "execute", 0, "live", "rows"),
        lambda rows: rows.remove([2, None, None, None]),
    ),
    # NULL NOT IN an empty relation is TRUE, not NULL.
    "EXECUTE_in_closed_mysql_rows": (
        _native_of("mysql_rows", "execute", 0, "live", "rows"),
        lambda rows: next(row for row in rows if row[1] is None).__setitem__(4, None),
    ),
    "EXECUTE_scalar_many_postgres_rows": (
        _native_of("postgres_rows", "execute", 0, "live"),
        lambda fact: fact.update(sqlstate="42501"),
    ),
    "LOADED_scalar_many_postgres_adbc": (
        _native_of("postgres_adbc", "execute", 0, "loaded"),
        lambda fact: fact.update(attempt=["FAILED", "ROLLBACK_ACK", "CLOSED", []]),
    ),
    # postgres_adbc closes locally: no PIE-R5001 cleanup failure.
    "EXECUTE_scalar_many_postgres_adbc": (
        _native_of("postgres_adbc", "execute", 0, "live"),
        lambda fact: fact.update(
            attempt=["FAILED", "UNKNOWN", "FAILED", [["PIE-R5001", "transaction"]]]
        ),
    ),
    "LOADED_scalar_many_mysql_rows": (
        _native_of("mysql_rows", "execute", 0, "loaded"),
        lambda fact: fact["attempt"].__setitem__(1, "UNKNOWN"),
    ),
    "EXECUTE_scalar_many_mysql_rows": (
        _native_of("mysql_rows", "execute", 0, "live"),
        lambda fact: fact.update(attempt=["COMPLETE", "COMMIT_ACK", "CLOSED", []]),
    ),
    "SAVE_scalar_many_postgres_rows": (
        _native_of("postgres_rows", "save"),
        lambda fact: fact.update(extent=0),
    ),
    "RELAY_scalar_many_mysql_rows": (
        _native_of("mysql_rows", "relay_live"),
        lambda fact: fact.update(terminal="COMPLETED"),
    ),
}


@pytest.mark.parametrize("reason", sorted(NATIVE_DAMAGES))
def test_the_joint_checker_refuses_each_damaged_native_fact(joint_shape, reason):
    name = max((n for n in joint_check.ORACLES if "_" + n + "_" in reason), key=len)
    locate, change = NATIVE_DAMAGES[reason]
    record = joint_shape(name)
    locate(record, change)
    with pytest.raises(joint_check.Rejected, match="^" + reason + "$"):
        joint_check.check_shape(name, record, "native", list(joint_check.ROUTES))


def _joint_native_report(joint_shape, names: tuple[str, ...]) -> dict[str, Any]:
    targets = ["postgres", "mysql"]
    return {
        "format": joint_check.FORMAT,
        "mode": "native",
        "context": {
            "probe": "1" * 64,
            "check": "2" * 64,
            "docs": "3" * 64,
            "wheel": "pietto-0.1.2-py3-none-any.whl",
            "wheel_sha256": "4" * 64,
        },
        "install": _install("routes"),
        "targets": targets,
        "workers": {t: {"returncode": 0, "origin": "installed"} for t in targets},
        "cleanup": {t: "success" for t in targets},
        "shapes": {name: joint_shape(name) for name in names},
    }


def test_only_a_native_report_of_both_targets_is_accepted(joint_shape, monkeypatch):
    oracles = {"let_chain": joint_check.ORACLES["let_chain"]}
    monkeypatch.setattr(joint_check, "ORACLES", oracles)
    report = _joint_native_report(joint_shape, ("let_chain",))
    accepted = {
        "family": "joint-acceptance",
        "mode": "native",
        "verdict": "ACCEPTED",
        "pending": [],
    }
    assert joint_check.check(report) == accepted
    # One target leaves the other target's routes pending; the campaigns of
    # both targets, judged together, are accepted.
    postgres, mysql = copy.deepcopy(report), copy.deepcopy(report)
    for part, target, other in (
        (postgres, "postgres", "mysql"),
        (mysql, "mysql", "postgres"),
    ):
        part.update(targets=[target])
        for key in ("workers", "cleanup"):
            part[key].pop(other)
        part["shapes"]["let_chain"]["dialects"].pop(other)
        for route, owner in joint_check.ROUTES.items():
            if owner == other:
                part["shapes"]["let_chain"]["routes"].pop(route)
    verdict = joint_check.check(postgres)
    assert (verdict["verdict"], verdict["pending"]) == ("MATCHED", ["route:mysql_rows"])
    assert joint_check.check(joint_check.combined([postgres, mysql])) == accepted
    with pytest.raises(joint_check.Rejected, match="^TARGETS$"):
        joint_check.combined([postgres, postgres])
    mysql["context"]["wheel_sha256"] = "5" * 64
    with pytest.raises(joint_check.Rejected, match="^CONTEXT$"):
        joint_check.combined([postgres, mysql])
    # Database-free facts alone are never an acceptance.
    offline = {
        "format": joint_check.FORMAT,
        "mode": "offline",
        "shapes": {"let_chain": _offline(joint_shape("let_chain"))},
    }
    assert joint_check.check(offline)["pending"] == ["offline"]


@pytest.mark.parametrize(
    ("damage", "reason"),
    (
        (lambda r: r["context"].update(wheel_sha256="0"), "CONTEXT"),
        (
            lambda r: r["install"]["routes"].update(
                python=["CPython", "3.12.14", "Linux", "x86_64"]
            ),
            "INSTALL",
        ),
        (lambda r: r.update(targets=["postgres", "postgres"]), "TARGETS"),
        (lambda r: r["workers"]["mysql"].update(origin="checkout"), "WORKER"),
        (lambda r: r["cleanup"].update(postgres="failed"), "CLEANUP"),
    ),
)
def test_the_joint_checker_refuses_a_damaged_native_envelope(
    joint_shape, damage, reason
):
    report = _joint_native_report(joint_shape, ("let_chain",))
    damage(report)
    with pytest.raises(joint_check.Rejected, match="^" + reason + "$"):
        joint_check.check(report)


@pytest.mark.parametrize(
    ("wheel", "accepted"),
    (
        ("pietto-0.2.3-py3-none-any.whl", True),
        ("pietto-0.2.3-cp313-abi3-manylinux_2_28_x86_64.whl", True),
        ("pietto-0.2.3-cp312-abi3-manylinux_2_28_x86_64.whl", False),
        ("pietto-0.2.3-cp313-abi3-win_amd64.whl", True),
        ("pietto-0.2.3-cp313-cp313-linux_x86_64.whl", False),
        ("pietto-0.2.3.tar.gz", False),
    ),
)
def test_the_joint_checker_takes_the_release_wheels_alone(
    joint_shape, monkeypatch, wheel, accepted
):
    """The release's pure wheel and its native abi3 wheels may be a
    campaign's candidate; any other file is refused as its context."""
    monkeypatch.setattr(
        joint_check, "ORACLES", {"let_chain": joint_check.ORACLES["let_chain"]}
    )
    report = _joint_native_report(joint_shape, ("let_chain",))
    report["context"]["wheel"] = wheel
    if accepted:
        assert joint_check.check(report)["verdict"] == "ACCEPTED"
    else:
        with pytest.raises(joint_check.Rejected, match="^CONTEXT$"):
            joint_check.check(report)


def test_a_joint_campaign_of_some_shapes_is_at_most_matched(joint_shape, monkeypatch):
    """`--shape` (natural CI's `Qualified 3.13` job runs `param_r2`): the
    selected shapes are judged as in a full campaign, and every other shape
    stays pending, so a subset is never accepted."""
    oracles = {name: joint_check.ORACLES[name] for name in ("let_chain", "param_r2")}
    monkeypatch.setattr(joint_check, "ORACLES", oracles)
    report = _joint_native_report(joint_shape, ("let_chain",))
    report["selected"] = ["let_chain"]
    verdict = joint_check.check(report)
    assert (verdict["verdict"], verdict["pending"]) == ("MATCHED", ["shape:param_r2"])
    postgres, mysql = copy.deepcopy(report), copy.deepcopy(report)
    for part, target, other in (
        (postgres, "postgres", "mysql"),
        (mysql, "mysql", "postgres"),
    ):
        part.update(targets=[target])
        for key in ("workers", "cleanup"):
            part[key].pop(other)
        part["shapes"]["let_chain"]["dialects"].pop(other)
        for route, owner in joint_check.ROUTES.items():
            if owner == other:
                part["shapes"]["let_chain"]["routes"].pop(route)
    assert joint_check.check(postgres)["pending"] == [
        "route:mysql_rows",
        "shape:param_r2",
    ]
    assert joint_check.check(joint_check.combined([postgres, mysql])) == verdict
    mysql.pop("selected")
    with pytest.raises(joint_check.Rejected, match="^SELECTED$"):
        joint_check.combined([postgres, mysql])
    for selected in (
        [],
        "let_chain",
        ["let_chain", "let_chain"],
        ["param_r2", "let_chain"],
        ["let_chain", "nested"],
    ):
        damaged = dict(report, selected=selected)
        with pytest.raises(joint_check.Rejected, match="^SELECTED$"):
            joint_check.check(damaged)
    # The facts must be exactly those of the selection.
    for selected in (["param_r2"], ["let_chain", "param_r2"]):
        with pytest.raises(joint_check.Rejected, match="^SHAPES$"):
            joint_check.check(dict(report, selected=selected))


def test_a_joint_campaign_runs_only_its_selected_shapes(tmp_path, monkeypatch):
    """`run(shapes=...)` hands the selection to each target's worker and
    records it; an unknown name is refused before anything is created."""
    import _pietto_execution_api_probe as api_probe
    import _pietto_execution_jobs_probe as workspace_probe
    import _pietto_execution_recovery_cases as recovery
    import _pietto_target_conformance_resources as resources_module

    configs, reports = [], []

    class Resources:
        def __init__(self, target, pin, root):
            self.target, self.port, self.ca_path = target, 1, root / "ca.pem"
            self._passwords = ("manager", "query")

        def acquire(self):
            return None

        def cleanup(self):
            return {"status": "success"}

    def worker(python, command, *, cwd, stdin, seconds):
        config = json.loads(stdin)
        configs.append(config)
        shapes = {name: {"dialects": {}, "routes": {}} for name in config["shapes"]}
        facts = {"origin": "installed", "shapes": shapes}
        Path(config["output"]).write_text(json.dumps(facts))
        return {"returncode": 0, "seconds": 1.0, "stderr": ""}

    monkeypatch.setattr(workspace_probe, "qualified", lambda path: True)
    monkeypatch.setattr(
        api_probe, "prefixes", lambda *args, **kwargs: ({"routes": "py"}, {})
    )
    monkeypatch.setattr(api_probe, "run", worker)
    monkeypatch.setattr(resources_module, "Resources", Resources)
    monkeypatch.setattr(recovery, "setup_target", lambda resource: [])
    monkeypatch.setattr(joint, "finish", lambda *args: reports.append(args[1]))
    wheel = tmp_path / "pietto-0.2.2-py3-none-any.whl"
    wheel.write_bytes(b"wheel")
    options = {"wheel": wheel, "interpreter": Path("python"), "targets": ("postgres",)}
    joint.run(tmp_path / "campaign", shapes=["param_r2"], **options)
    assert [config["shapes"] for config in configs] == [["param_r2"]]
    (report,) = reports
    assert report["selected"] == ["param_r2"] and list(report["shapes"]) == ["param_r2"]
    joint.run(tmp_path / "every", **options)
    assert configs[-1]["shapes"] == reports[-1]["selected"] == list(joint_check.ORACLES)
    for shapes in (["nested"], [], ["param_r2", "nested"]):
        with pytest.raises(ValueError, match="^UNKNOWN_SHAPE$"):
            joint.run(tmp_path / "refused", shapes=shapes, **options)
        assert not (tmp_path / "refused").exists()


@pytest.mark.parametrize(
    "outer, field",
    ((False, "rows"), (True, "schema"), (True, "rows")),
)
def test_composed_native_checker_rejects_lost_occurrence_or_nullability(outer, field):
    record = _composed_record(outer=outer)
    value = record["result"]
    if field == "rows":
        if outer:
            value["rows"][0]["retained"] = []
        else:
            value["rows"][0]["retained"].reverse()
    else:
        value["schema"][-1][-1] = False
    with pytest.raises(ValueError):
        check.check_composed_nested(record, outer=outer)


def test_composed_native_checker_rejects_wrong_parameter_binding():
    record = _composed_record(outer=False, grouped=True)
    check.check_composed_nested(record, outer=False, grouped=True)
    record["result"]["binding"]["parameters"] = []
    with pytest.raises(check.Rejected, match="COMPOSED_BINDING"):
        check.check_composed_nested(record, outer=False, grouped=True)


@pytest.mark.parametrize(
    "damage",
    (
        "child",
        "duplicate",
        "ack",
        "scope",
        "source",
        "process",
        "write",
        "schema",
        "empty",
    ),
)
def test_native_saved_checker_rejects_lost_child_or_durable_scope(damage):
    name = (
        "empty"
        if damage == "empty"
        else "all_leaves"
        if damage == "child"
        else "retained"
    )
    record = _saved_native_record(name)
    check.check_nested_saved(record, name)
    if damage == "child":
        record["r1"]["result"]["rows"][0][
            record["save"]["result"]["schema"][1][0]
        ].pop()
    elif damage == "duplicate":
        record["export"]["result"]["rows"].pop()
    elif damage == "ack":
        record["r1"]["result"]["end"][-1] += 1
    elif damage == "scope":
        record["save"]["result"]["snapshot"]["committed"][0][1] += 1
    elif damage == "source":
        record["r1"]["result"]["drivers"].append("psycopg")
    elif damage == "process":
        record["r1"]["result"]["pid"] = record["save"]["result"]["pid"]
    elif damage == "write":
        record["export"]["result"]["after_control"]["tables"]["operation"][0] += 1
    elif damage == "schema":
        record["export"]["result"]["schema"][-1][-1] = True
    else:
        record["save"]["result"]["snapshot"]["committed"] = []
    with pytest.raises(check.Rejected):
        check.check_nested_saved(record, name)


@pytest.mark.parametrize(
    "damage", ("counter_bool", "terminal_int", "trust", "durable_ack", "file_bytes")
)
def test_native_saved_checker_rejects_typed_or_control_evidence_damage(damage):
    record = _saved_native_record("empty")
    check.check_nested_saved(record, "empty")
    if damage == "counter_bool":
        record["save"]["result"]["snapshot"]["frontier"] = False
    elif damage == "terminal_int":
        record["save"]["result"]["save"][2] = 1
    elif damage == "trust":
        record["save"]["result"]["saved"]["pin"] = "f" * 64
    elif damage == "durable_ack":
        record["r1"]["result"]["after_control"]["tables"]["consumer"] = [0, "0" * 64]
    else:
        record["export"]["result"]["after_control"]["files"]["control"][2] = "f" * 64
    with pytest.raises(check.Rejected):
        check.check_nested_saved(record, "empty")


@pytest.mark.parametrize(
    "damage",
    ("missing", "origin", "schema", "duplicate", "outcome", "process", "nullable"),
)
def test_native_law_reader_refuses_damaged_actual_records(damage):
    report = _native_law_records()
    record = report["nested"]["FULL"]["U4_left_true"]["bundle"]["result"]
    if damage == "missing":
        del report["nested"]["MINIMAL"]["C1_closed"]
    elif damage == "origin":
        record["project_absent"] = False
    elif damage == "schema":
        record["schema"][0][2] = 1
    elif damage == "duplicate":
        record["rows"].pop()
        record["outcome"]["rows"] -= 1
    elif damage == "outcome":
        record["outcome"]["rows"] = True
    elif damage == "nullable":
        report["nested"]["FULL"]["U3_inner_v_gt_10"]["bundle"]["result"]["schema"][1][
            2
        ] = True
    else:
        record["pid"] = report["nested"]["FULL"]["U4_left_true"]["live"]["result"][
            "pid"
        ]
    with pytest.raises(check.Rejected, match="NESTED_LAWS"):
        check.check_nested_laws(report)


def test_the_sqlite_route_judge_accepts_its_result_and_refuses_each_fabricated_shape():
    """The judge of the `sqlite_file` route's native cells (lesson 72-4)
    reads only the columns and records it is given: the honest result
    passes, in order and as a bag, and every fabricated fail-open shape
    fails, a value of another Python type or zero sign that Python's `==`
    would let through included."""
    columns = [("id", "int64", False), ("note", "string", True), ("ok", "bool", False)]
    rows = [(1, "a", True), (2, None, False), (2, None, False), (3, "-0.0", True)]
    records = [dict(zip(("id", "note", "ok"), row, strict=True)) for row in rows]
    sqlite_files.judge(columns, records, columns, rows)
    sqlite_files.judge(columns, records[::-1], columns, rows, ordered=False)
    floats = [("x", "double", False)]
    sqlite_files.judge(floats, [{"x": -0.0}, {"x": 1.0}], floats, [(-0.0,), (1.0,)])

    def replaced(index, **change):
        return [r | change if i == index else r for i, r in enumerate(records)]

    fabricated = [
        ("no records", columns, []),
        ("a missing row", columns, records[:-1]),
        ("an extra row", columns, [*records, records[0]]),
        ("a lost duplicate", columns, [*records[:2], records[3], records[0]]),
        ("rows out of order", columns, [records[1], records[0], *records[2:]]),
        ("an int for a bool", columns, replaced(0, ok=1)),
        ("a bool for an int", columns, replaced(0, id=True)),
        ("a float for an int", columns, replaced(0, id=1.0)),
        ("bytes for a string", columns, replaced(0, note=b"a")),
        ("a string for NULL", columns, replaced(1, note="None")),
        ("NULL for a value", columns, replaced(0, note=None)),
        ("another column name", [("ID", "int64", False), *columns[1:]], records),
        ("another column type", [("id", "double", False), *columns[1:]], records),
        ("another nullability", [("id", "int64", True), *columns[1:]], records),
        ("columns as a tuple", tuple(columns), records),
        ("records as a tuple", columns, tuple(records)),
        ("a record of tuples", columns, [tuple(r.values()) for r in records]),
        ("keys out of order", columns, [dict(reversed(r.items())) for r in records]),
        ("an extra key", columns, replaced(0, extra=1)),
    ]
    for name, fabricated_columns, fabricated_records in fabricated:
        # As a bag, only the order may change.
        for ordered in (True, False)[: 1 if name == "rows out of order" else 2]:
            with pytest.raises(AssertionError):
                sqlite_files.judge(
                    fabricated_columns,
                    fabricated_records,
                    columns,
                    rows,
                    ordered=ordered,
                )
                pytest.fail(f"accepted: {name}, ordered={ordered}")
    for value in (0.0, -0, 1):
        with pytest.raises(AssertionError):
            sqlite_files.judge(
                floats, [{"x": value}, {"x": 1.0}], floats, [(-0.0,), (1.0,)]
            )
