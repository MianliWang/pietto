"""`compile_checks()` and `check()`: the counts and the samples of a project's data rules on
planted tables, the rules that cannot be counted, what a call refuses before it reads anything, and
the rule that a failure names.
The `sqlite_file` cells need the measured SQLite build; the servers' statements run in
`rust/crates/pietto-exec/tests/scripted/`."""

from __future__ import annotations

from collections import Counter
import contextlib
import copy
import dataclasses
import importlib.util
import json
import math
from pathlib import Path
import pickle
import re
import sqlite3
from typing import Any

import pytest

import _pietto_sql_check_oracle as oracle
import _pietto_sql_check_project as checked
import _pietto_sql_instants as instants
import _pietto_sql_time as time_forms
from _pietto_execution_duckdb import restated
from pietto import execution
from pietto.compiler import ProjectSession

# The rules whose count relies on a field without NULL or on a key.
RELYING = {
    "among_few",
    "found_heavy",
    "heavy_parent",
    "heavy_where",
    "joined",
    "known",
    "known_beside_a_window",
    "known_few",
    "matched_or_no_kind",
    "raised",
}
KINDS = {"Int": "int64", "Text": "string", "Float": "double", "Date": "date32"}


def _pyarrow() -> Any:
    return pytest.importorskip("pyarrow", reason="the capture needs PyArrow")


def _checks(
    root: Path | ProjectSession, target: str, **selectors: Any
) -> execution.CompiledChecks:
    return execution.compile_checks(
        root, dialect=target, emission_contract="contract.json", **selectors
    )


def _table(pa: Any, fields: dict[str, str], rows: list[dict[str, Any]]) -> Any:
    """The rows as a table whose schema says of each field that it may be NULL."""
    from datetime import date

    def held(field: str, value: Any) -> Any:
        return date.fromisoformat(value) if field == "born" and value else value

    return pa.table(
        {
            f"c_{field}" if field == "kind" else field: pa.array(
                [held(field, row[field]) for row in rows],
                getattr(
                    pa, "float64" if kind[:5] == "Float" else KINDS[kind.rstrip("?")]
                )(),
            )
            for field, kind in fields.items()
        }
    )


def _inputs(pa: Any, data: oracle.Tables) -> tuple[execution.DuckDBArrowInput, ...]:
    return tuple(
        execution.DuckDBArrowInput(name, _table(pa, fields, data[name]))
        for name, fields in (("parents", checked.PARENT), ("children", checked.CHILD))
    )


def _run(
    checks: execution.CompiledChecks,
    access: Any,
    route: str = "duckdb_arrow",
    **options: Any,
) -> execution.CheckReport:
    return execution.check(checks, route=route, access=access, premise=None, **options)


def _broken(
    failure: execution.Failure,
    data: oracle.Tables,
    expected: dict[str, Counter[tuple[object, ...]]],
) -> bool:
    """Whether the data breaks the declared fact that `failure` names, as often as it says. On
    DuckDB a value outside its domain has a place and no count."""
    if failure.code != "PIE-R2007" or failure.relation is None:
        return False
    if failure.detail == "source_value_out_of_range":
        # A selection without the rule of that domain tells no more than the place.
        rule = f"{failure.relation[1]}.{failure.field}.domain"
        broken = expected.get(rule)
        counted = failure.relation[0] == "main"
        if broken is None:
            return (failure.count is not None) is counted
        return failure.count == (broken.total() if counted else None) and bool(broken)
    rows = data[failure.relation[1]]
    if failure.field is not None:
        found = sum(row[failure.field] is None for row in rows)
    else:
        keys = Counter(tuple(row[f] for f in failure.key_fields or ()) for row in rows)
        found = sum(n > 1 for key, n in keys.items() if None not in key)
    named = "source_key_duplicate" if failure.field is None else "source_null_found"
    return failure.detail == named and failure.count == found > 0


def _judge(
    report: execution.CheckReport,
    expected: dict[str, Counter[tuple[object, ...]]],
    samples: int,
    data: oracle.Tables,
) -> list[str]:
    """The rules whose result is not the oracle's. A rule that relies on what the data breaks is
    UNPROVEN, and no other rule is; where only the samples rely on it, they alone are missing."""
    assert [result.name for result in report.results] == list(expected)
    wrong = []
    for result, rows in zip(report.results, expected.values(), strict=True):
        counted = (rows.total(), "FAILED" if rows else "PASSED")
        shown = min(samples, rows.total())
        if (failure := result.failure) is not None:
            relies = result.name in RELYING
            if failure.detail == "source_value_out_of_range":
                relies = result.kind in ("check", "shape_check", "type_ensure")
            if result.violations is None and relies and result.name != "covered":
                counted = (None, "UNPROVEN")
            named = (failure.rule, failure.rule_kind) == (result.name, result.kind)
            ran = result.violations is None or shown > 0
            if not (named and ran and _broken(failure, data, expected)):
                wrong.append(f"{result.name}: {failure}")
            shown = 0
        held = Counter(oracle_row(row) for row in result.samples)
        if (
            (result.violations, result.status) != counted
            or held - Counter(oracle_row(row) for row in rows.elements())
            or held.total() != shown
            or any(len(row) != len(result.sample_columns) for row in result.samples)
            or result.elapsed < 0
        ):
            wrong.append(f"{result.name}: {result} for {rows}")
    statuses = {result.status for result in report.results}
    worst = [s for s in ("FAILED", "UNPROVEN", "PASSED") if s in statuses]
    return wrong + ([] if report.status == worst[0] else [report.status])


def oracle_row(row: tuple[object, ...]) -> tuple[object, ...]:
    """A row with its dates as the oracle writes them; the zeros of a key are one value."""
    return tuple(str(v) if type(v).__name__ == "date" else v for v in row)


@pytest.fixture(scope="module")
def duckdb_checks(
    tmp_path_factory: pytest.TempPathFactory,
) -> execution.CompiledChecks:
    root = checked.project(tmp_path_factory.mktemp("rules") / "p", "duckdb")
    return _checks(root, "duckdb")


def test_the_counts_and_samples_are_the_oracles_on_duckdb(
    duckdb_checks: execution.CompiledChecks,
) -> None:
    """Every rule of two modules in one attempt, over data that breaks every declaration."""
    pa = _pyarrow()
    pytest.importorskip("duckdb")
    planted: set[str] = set()
    unproven: set[str] = set()
    for seed in range(12):
        data = oracle.tables(seed)
        expected = checked.violations("duckdb", data)
        report = _run(duckdb_checks, _inputs(pa, data), samples=seed % 4)
        assert _judge(report, expected, seed % 4, data) == [], seed
        assert report.route == "duckdb_arrow" and report.elapsed > 0
        planted |= {r.name for r in report.results if r.status == "FAILED"}
        unproven |= {r.name for r in report.results if r.status == "UNPROVEN"}
    assert {"covered", "heavy_parent", "children.age.domain", "one_per_kind"} <= planted
    assert {"people.parent_code", "people.code.not_null"} <= planted
    assert {"heavy_parent", "raised"} <= unproven


def test_a_result_names_its_rule_its_source_and_its_columns(
    duckdb_checks: execution.CompiledChecks,
) -> None:
    pa = _pyarrow()
    report = _run(duckdb_checks, _inputs(pa, oracle.tables(3)))
    found = {result.name: result for result in report.results}
    key = found["people.parent_code"]
    assert (key.module, key.kind) == ("a_parents.pietto", "unique")
    assert key.source == ("a_parents.pietto", "people")
    assert key.relation == ("arrow", "parents")
    assert key.columns == ("code", "region")
    assert found["children.age.domain"].columns == ("age",)
    # A declared check names no field, but in the form of a `references` check.
    assert found["covered"].columns == ("parent_code", "region")
    assert found["positive"].columns == ()
    assert key.sample_columns == ("code", "region", "rows")
    assert found["children.age.domain"].sample_columns == tuple(checked.CHILD)
    assert found["positive"].sample_columns == ("id", "value")
    assert found["one_per_kind"].source[0] == "main.pietto"
    assert all(result.samples == () for result in report.results)
    assert repr(duckdb_checks) == (
        f"CompiledChecks(dialect='duckdb', rules=<{len(found)}>)"
    )
    with pytest.raises(dataclasses.FrozenInstanceError):
        key.violations = 0  # type: ignore[misc]


def test_a_value_outside_its_domain_is_counted_and_sampled_as_it_is_stored(
    tmp_path: Path,
) -> None:
    pa = _pyarrow()
    fields = {"price": "Float?", "note": "Text?"}
    root = checked.write(
        tmp_path / "p",
        {
            "main.pietto": "shape Item:\n    price: Float | None\n    note: Text | None\n\n"
            'source items: Item = duckdb.arrow("items")\n'
        },
        checked.contract(
            "duckdb",
            checked.source(
                "duckdb",
                "main.pietto",
                "items",
                fields,
                {"note": {"max_characters": 2}},
            ),
        ),
    )
    table = pa.table(
        {"price": [1.5, math.nan, math.inf, None], "note": ["ab", "abc", None, ""]}
    )
    report = _run(
        _checks(root, "duckdb"), execution.DuckDBArrowInput("items", table), samples=5
    )
    found = {result.name: result for result in report.results}
    price, note = found["items.price.domain"], found["items.note.domain"]
    assert (price.violations, note.violations) == (2, 1)
    assert sorted(repr(row[0]) for row in price.samples) == ["inf", "nan"]
    assert note.samples[0][1] == "abc"


def test_a_rule_that_reads_a_value_outside_its_domain_is_not_counted(
    tmp_path: Path,
) -> None:
    """A query relies on the domains of what it reads: only the rule of a sound field counts."""
    pa = _pyarrow()
    fields = {"id": "Int", "price": "Float?", "note": "Text?", "place": "Int?"}
    rules = {"dear": "price > 1.0", "noted": 'note == "ab"', "placed": "place < 5"}
    root = checked.write(
        tmp_path / "p",
        {
            "main.pietto": "shape Item:\n    id: Int\n    price: Float | None\n"
            "    note: Text | None\n    place: Int | None\n\n"
            'source items: Item = duckdb.arrow("items")\n\n'
            + "".join(
                f"check {name}:\n    from items\n    ensure {condition}\n\n"
                for name, condition in rules.items()
            )
        },
        checked.contract(
            "duckdb",
            checked.source(
                "duckdb",
                "main.pietto",
                "items",
                fields,
                {"note": {"max_characters": 2}, "place": {"min": "0", "max": "9"}},
            ),
        ),
    )
    table = pa.table(
        {
            "id": [1, 2, 3],
            "price": [math.nan, math.inf, 2.0],
            "note": ["ab", "abc", None],
            "place": [4, 5, 3],
        }
    )
    access = execution.DuckDBArrowInput("items", table)
    report = _run(_checks(root, "duckdb"), access, samples=1)
    found = {result.name: result for result in report.results}
    for name, field in (("dear", "price"), ("noted", "note")):
        result = found[name]
        assert (result.status, result.violations) == ("UNPROVEN", None), name
        failure = result.failure
        assert failure is not None
        assert (failure.code, failure.detail) == (
            "PIE-R2007",
            "source_value_out_of_range",
        )
        assert failure.relation == ("arrow", "items")
        assert (failure.field, failure.rule) == (field, name)
    # The rows of a violated rule show the broken fields too.
    placed = found["placed"]
    assert (placed.status, placed.violations, placed.samples) == ("FAILED", 1, ())
    assert placed.failure is not None and placed.failure.field == "price"
    assert found["items.price.domain"].violations == 2


def test_a_count_asks_for_the_columns_of_its_rule_only(tmp_path: Path) -> None:
    pa = _pyarrow()
    root = checked.write(
        tmp_path / "p",
        {
            "main.pietto": "shape Item:\n    id: Int\n    price: Float\n"
            '    item_id = unique(id)\n\nsource items: Item = duckdb.arrow("items")\n'
        },
        checked.contract(
            "duckdb",
            checked.source(
                "duckdb", "main.pietto", "items", {"id": "Int", "price": "Float"}
            ),
        ),
    )
    ids = execution.DuckDBArrowInput("items", pa.table({"id": [1, 2, 2]}))
    unique = _checks(root, "duckdb", name="items.item_id")
    # A key's rows are the key and its number of rows.
    for samples in (0, 1):
        (result,) = _run(unique, ids, samples=samples).results
        assert (result.violations, len(result.samples)) == (1, samples)
    full = _checks(root, "duckdb", name="items.id.not_null")
    assert _run(full, ids).status == "PASSED"
    with pytest.raises(execution.RequestRejected) as refused:
        _run(full, ids, samples=1)
    failure = refused.value.failure
    assert (failure.detail, failure.field) == ("source_column_missing", "price")
    # Damaged data has no value to count: no rule of it runs.
    damaged = restated(pa, ids.table, 9)
    with pytest.raises(execution.RequestRejected) as refused:
        _run(unique, execution.DuckDBArrowInput("items", damaged))
    failure = refused.value.failure
    assert (failure.detail, failure.field) == ("source_value_out_of_range", "id")
    assert failure.rule == "items.item_id"


def _refusal(checks: Any, **arguments: Any) -> tuple[str, str | None]:
    arguments = {"route": "duckdb_arrow", "access": (), "premise": None, **arguments}
    with pytest.raises(execution.RequestRejected) as refused:
        execution.check(checks, **arguments)
    assert refused.value.failure.rule is None
    return refused.value.code, refused.value.detail


def test_a_request_is_refused_before_anything_is_read(
    duckdb_checks: execution.CompiledChecks, tmp_path: Path
) -> None:
    pa = _pyarrow()
    inputs = _inputs(pa, oracle.tables(1))
    assert _refusal(None) == ("PIE-R1001", "checks_missing")
    assert _refusal(object()) == ("PIE-R1002", "checks_type_mismatch")
    limits = execution.ExecutionLimits(max_rows=5)
    for samples in (-1, True, "1", 1.0, None, 6):
        given = {"access": inputs, "limits": limits, "samples": samples}
        assert _refusal(duckdb_checks, **given) == (
            "PIE-R1002",
            "samples_out_of_range",
        ), samples
    small = execution.DuckDBArrowResources(input_bytes=1)
    for resources, detail in (
        (1, "resources_mismatch"),
        (small, "capture_limit_exceeded"),
    ):
        given = {"access": inputs, "resources": resources}
        assert _refusal(duckdb_checks, **given) == ("PIE-R1002", detail)
    premise = execution.PostgresDeploymentPremise(schemas=("app",))
    assert _refusal(duckdb_checks, access=inputs, premise=premise)[0] == "PIE-R1002"
    for route, code in (("sqlite_file", "PIE-R1003"), ("nowhere", "PIE-R1003")):
        assert _refusal(duckdb_checks, access=inputs, route=route)[0] == code, route
    # One table for each relation that a rule reads, and no other.
    extra = execution.DuckDBArrowInput("other", inputs[0].table)
    for access in (inputs[:1], (*inputs, extra), (inputs[0], *inputs)):
        assert _refusal(duckdb_checks, access=access)[0] == "PIE-R1002"
    with pytest.raises(execution.RequestRejected) as refused:
        execution.export_bundle(duckdb_checks)  # type: ignore[arg-type]
    assert refused.value.failure.code == "PIE-R1002"
    for attempt in (pickle.dumps, copy.copy, copy.deepcopy):
        with pytest.raises(TypeError):
            attempt(duckdb_checks)


PAID = """shape Customer:
    id: Int
    customer_id = unique(id)

shape Order:
    customer: Int
    amount: Int

source customers: Customer = duckdb.arrow("customers")

source orders: Order = duckdb.arrow("orders")

check paid:
    from orders
    let c = customers
    inner join c on orders.customer == c.id
    group by c.id
    ensure sum(orders.amount) > 0

check doubled:
    from orders
    select net = amount * 4
    ensure net > 0

check named:
    from orders
    select net = amount * 4, customer
    ensure customer < 3
"""


@pytest.fixture(scope="module")
def paid(tmp_path_factory: pytest.TempPathFactory) -> execution.CompiledChecks:
    sources = (
        checked.source("duckdb", "main.pietto", name, fields)
        for name, fields in (
            ("customers", {"id": "Int"}),
            ("orders", {"customer": "Int", "amount": "Int"}),
        )
    )
    document = checked.contract("duckdb", *sources)
    root = tmp_path_factory.mktemp("paid") / "p"
    return _checks(checked.write(root, {"main.pietto": PAID}, document), "duckdb")


# The customers, the orders, and what is not the outcome of sound data: for a rule its status, its
# count, and its failure's code, detail, field and key.
@pytest.mark.parametrize(
    ("customers", "orders", "expected"),
    [
        ([1, 2], [(1, 5), (2, 6)], {}),
        (
            [1, 2, 2],
            [(1, 5), (2, -6)],
            {
                "customers.customer_id": ("FAILED", 1),
                "doubled": ("FAILED", 1),
                "paid": (
                    "UNPROVEN",
                    None,
                    "PIE-R2007",
                    "source_key_duplicate",
                    None,
                    ("id",),
                ),
            },
        ),
        (
            [1, None],
            [(1, 5)],
            {
                "customers.id.not_null": ("FAILED", 1),
                "paid": (
                    "UNPROVEN",
                    None,
                    "PIE-R2007",
                    "source_null_found",
                    "id",
                    None,
                ),
            },
        ),
        # The engine refuses the product: `doubled` tests it, `named` only shows it.
        (
            [1, 2],
            [(1, 5), (2, 2**62)],
            {"doubled": ("UNPROVEN", None, "PIE-R3003", None, None, None)},
        ),
        (
            [1, 2],
            [(1, 5), (3, 2**62)],
            {
                "doubled": ("UNPROVEN", None, "PIE-R3003", None, None, None),
                "named": ("FAILED", 1, "PIE-R3003", None, None, None),
            },
        ),
    ],
)
def test_a_rule_that_cannot_be_counted_leaves_the_others_their_results(
    paid: execution.CompiledChecks,
    customers: list[int | None],
    orders: list[tuple[int, int]],
    expected: dict[str, tuple[Any, ...]],
) -> None:
    pa = _pyarrow()
    bought, amounts = zip(*orders, strict=True)
    access = (
        execution.DuckDBArrowInput(
            "customers", pa.table({"id": pa.array(customers, pa.int64())})
        ),
        execution.DuckDBArrowInput(
            "orders", pa.table({"customer": bought, "amount": amounts})
        ),
    )
    report = _run(paid, access, samples=9)
    found: dict[str, tuple[Any, ...]] = {}
    for result in report.results:
        outcome: tuple[Any, ...] = (result.status, result.violations)
        if (failure := result.failure) is not None:
            assert (failure.rule, failure.rule_kind) == (result.name, result.kind)
            assert result.samples == () and f'rule="{result.name}"' in str(failure)
            outcome += (failure.code, failure.detail, failure.field, failure.key_fields)
        elif result.violations:
            assert len(result.samples) == result.violations
        if outcome != ("PASSED", 0):
            found[result.name] = outcome
    assert found == expected
    statuses = [outcome[0] for outcome in expected.values()]
    assert report.status == min(statuses, default="PASSED")


@pytest.mark.parametrize("target", ["duckdb", "sqlite"])
def test_a_sample_shows_a_duration_as_a_timedelta(
    tmp_path: Path, request: pytest.FixtureRequest, target: str
) -> None:
    from datetime import datetime, timedelta

    if target == "sqlite":
        request.getfixturevalue("sqlite_rules")
    connector = checked.CONNECTORS[target].format("jobs")
    text = f"""shape Job:
    id: Int
    started: Timestamp
    stopped: Timestamp

source jobs: Job = {connector}

check long:
    from jobs
    let took = stopped - started
    select id, took
    ensure took <= hours(8)
"""
    fields = {"id": "Int", "started": "Timestamp", "stopped": "Timestamp"}
    source = checked.source(target, "main.pietto", "jobs", fields)
    root = checked.write(
        tmp_path / "p", {"main.pietto": text}, checked.contract(target, source)
    )
    pa = _pyarrow()
    start = datetime(2024, 1, 1)
    stops = [start + timedelta(hours=h) for h in (1, 8, 9, 40)]
    checks = _checks(root, target, name="long")
    if target == "duckdb":
        table = pa.table(
            {
                "id": list(range(len(stops))),
                "started": pa.array([start] * len(stops), pa.timestamp("us")),
                "stopped": pa.array(stops, pa.timestamp("us")),
            }
        )
        report = _run(checks, execution.DuckDBArrowInput("jobs", table), samples=5)
    else:
        path = tmp_path / "jobs.db"
        database = sqlite3.connect(path)
        database.execute(
            "CREATE TABLE jobs (id INTEGER NOT NULL, started TEXT NOT NULL, "
            "stopped TEXT NOT NULL) STRICT"
        )
        rows = [
            (n, *(f"{at:%Y-%m-%d %H:%M:%S.%f}" for at in (start, stop)))
            for n, stop in enumerate(stops)
        ]
        database.executemany("INSERT INTO jobs VALUES (?, ?, ?)", rows)
        database.commit()
        database.close()
        report = _run(checks, execution.SQLiteFileInput(path), "sqlite_file", samples=5)
    (result,) = report.results
    assert result.violations == 2
    assert sorted(result.samples) == [(2, timedelta(hours=9)), (3, timedelta(hours=40))]


def test_a_rule_whose_choice_cannot_be_computed_is_unproven(tmp_path: Path) -> None:
    text = f"""start: Timestamp = "2024-01-01 00:00:00"

shape Job:
    id: Int
    left: Int

source jobs: Job = {checked.CONNECTORS["duckdb"].format("jobs")}

check tier:
    from jobs
    ensure start + (days(30) if hours(left) > hours(5) else days(60)) == start + days(30)
"""
    source = checked.source(
        "duckdb", "main.pietto", "jobs", {"id": "Int", "left": "Int"}
    )
    root = checked.write(
        tmp_path / "p", {"main.pietto": text}, checked.contract("duckdb", source)
    )
    pa = _pyarrow()
    # DuckDB computed a wrapped value for one hour more than a Duration holds.
    for left, expected in (
        (6, ("PASSED", 0)),
        (5, ("FAILED", 1)),
        (277_777_778, ("UNPROVEN", None)),
    ):
        table = pa.table({"id": [1], "left": [left]})
        access = execution.DuckDBArrowInput("jobs", table)
        (result,) = _run(_checks(root, "duckdb", name="tier"), access).results
        assert (result.status, result.violations) == expected


def test_a_constant_of_a_rule_is_set_as_for_a_query(tmp_path: Path) -> None:
    connector = checked.CONNECTORS["duckdb"].format("items")
    text = f"""most: Int = 90

shape Item:
    id: Int

source items: Item = {connector}

check few:
    from items
    ensure id < most
"""
    source = checked.source("duckdb", "main.pietto", "items", {"id": "Int"})
    root = checked.write(
        tmp_path / "p", {"main.pietto": text}, checked.contract("duckdb", source)
    )
    pa = _pyarrow()
    access = execution.DuckDBArrowInput("items", pa.table({"id": [1, 5, 90]}))
    for constants, expected in ((None, 1), ({"most": "1_00"}, 0), ({"most": "2"}, 2)):
        report = _run(_checks(root, "duckdb", name="few", constants=constants), access)
        assert report.results[0].violations == expected, constants
    with pytest.raises(execution.CompileRejected, match="no top-level constant nope"):
        _checks(root, "duckdb", constants={"nope": "1"})
    for constants in (["most"], {"most": 2}):
        with pytest.raises(execution.RequestRejected) as refused:
            _checks(root, "duckdb", constants=constants)
        assert refused.value.code == "PIE-R1002"


def test_a_statement_past_its_limits_fails_and_names_its_rule(
    duckdb_checks: execution.CompiledChecks,
) -> None:
    pa = _pyarrow()
    limits = execution.ExecutionLimits(max_bytes=8)
    with pytest.raises(execution.AttemptFailed) as failed:
        _run(
            duckdb_checks,
            _inputs(pa, oracle.tables(3)),
            limits=limits,
        )
    failure = failed.value.failure
    assert failure.code == "PIE-R3004"
    _, name, kind = duckdb_checks.rules[1]
    assert (failure.rule, failure.rule_kind) == (name, kind)
    assert f'rule="{name}"' in str(failed.value) and name not in repr(failure)


@pytest.mark.parametrize("target", ["postgres", "mysql"])
def test_every_rule_of_the_project_compiles_for_a_server(
    tmp_path: Path, target: str
) -> None:
    root = checked.project(tmp_path / "p", target)
    checks = _checks(root, target)
    expected = checked.violations(target, oracle.tables(1))
    assert [name for _, name, _ in checks.rules] == list(expected)
    session = ProjectSession(root)
    first = _checks(session, target)
    assert first.rules == _checks(session, target).rules == checks.rules
    parents = root / "a_parents.pietto"
    text = parents.read_bytes()
    parents.write_bytes(text.replace(b"source people,", b"source missing,"))
    with pytest.raises(execution.CompileRejected) as cached:
        _checks(session, target)
    with pytest.raises(execution.CompileRejected) as fresh:
        _checks(root, target)
    assert cached.value.emission == fresh.value.emission
    parents.write_bytes(text)
    assert _checks(session, target).rules == checks.rules


@pytest.mark.parametrize(
    ("target", "kind", "storage", "domain"),
    [
        ("mysql", "Instant", {"kind": "my_timestamp"}, "instant"),
        ("mysql", "Instant", {"kind": "my_datetime"}, "instant"),
        ("postgres", "Instant", {"kind": "pg_timestamptz"}, "instant"),
        ("mysql", "Text", {"kind": "my_char", "length": 9}, "text"),
        ("postgres", "Text", {"kind": "pg_char", "length": 9}, "text"),
    ],
)
def test_a_server_samples_a_column_of_each_storage(
    tmp_path: Path, target: str, kind: str, storage: dict[str, Any], domain: str
) -> None:
    """A rule of one column shows the others as they are stored."""
    root = tmp_path / "p"
    environment = (instants.ZONE,) if storage["kind"] == "my_timestamp" else ()
    query = "    from rows\n    select id\n"
    instants.project(root, target, query, environment=environment)
    given: dict[str, Any] = {"kind": domain}
    if domain == "text":
        given |= {
            "max_characters": 9,
            "encoding": "UTF8" if target == "postgres" else "utf8mb4",
            "collation": "C" if target == "postgres" else "utf8mb4_0900_bin",
            "padding": "NO PAD",
        }
        main = root / "main.pietto"
        main.write_text(main.read_text().replace("    bt: Instant", "    bt: Text"))
    else:
        storage = {**storage, "fractional_seconds": 6}
    contract = json.loads((root / "contract.json").read_text())
    (field,) = (f for f in contract["sources"][0]["fields"] if f["name"] == "bt")
    field["representation"] = {"storage": storage, "nullable": True, "domain": given}
    (root / "contract.json").write_text(json.dumps(contract))
    checks = _checks(root, target, name="rows.at.domain")
    assert [name for _, name, _ in checks.rules] == ["rows.at.domain"]


@pytest.mark.parametrize("target", ["postgres", "mysql"])
def test_a_premise_that_does_not_cover_a_source_is_refused_before_connecting(
    tmp_path: Path, target: str
) -> None:
    """Only the last rule reads the source in the schema that the premise leaves out.

    A PostgreSQL premise without `pg_catalog` is refused too."""
    field = {"id": "Int"}
    text = "shape One:\n    id: Int\n\n" + "".join(
        f"source {name}: One = {checked.CONNECTORS[target].format(name)}\n\n"
        for name in ("inside", "outside")
    )
    sources = [
        checked.source(target, "main.pietto", n, field) for n in ("inside", "outside")
    ]
    sources[1]["relation"] = {"namespace": "other", "name": "outside"}
    root = checked.write(
        tmp_path / "p", {"main.pietto": text}, checked.contract(target, *sources)
    )
    if target == "postgres":
        # Nothing listens on the port, so an attempt would fail with PIE-R2004.
        access: Any = execution.PostgresAccess(
            "127.0.0.1", 1, "app", "reader", "word", "disable"
        )
        premise: Any = execution.PostgresDeploymentPremise
        routes = ["postgres_rows", "postgres_adbc"]
        scopes: list[tuple[str, ...]] = [("app", "pg_catalog"), ("app", "other")]
    else:
        access = execution.MySQLAccess(
            "127.0.0.1", 1, "app", "reader", "word", "/ca.pem", "reader@%"
        )
        premise = execution.MySQLDeploymentPremise
        routes, scopes = ["mysql_rows"], [("app",)]
    checks = _checks(root, target)
    assert [name for _, name, _ in checks.rules][-1].startswith("outside.")
    for route in routes:
        for scope in scopes:
            given = {"route": route, "access": access, "premise": premise(scope)}
            refused = _refusal(checks, **given)
            assert refused == ("PIE-R1002", "premise_scope_mismatch"), (route, scope)


def test_both_postgresql_routes_admit_a_rule_over_a_collection(
    tmp_path: Path,
) -> None:
    """No rule returns a collection, so `postgres_adbc` admits what `execute()` refuses there."""
    text = """shape Order:
    id: Int

source orders: Order = postgres.table("app.orders")

query nested:
    let recent:
        from orders
        select id
        order by id
    from orders
    select:
        parent = id
        items = collect recent

check unnested:
    from nested
    let o = unnest(nested.items)
    cross join o
    select:
        parent = nested.parent
        id = o.id
    ensure o.id > 0
"""
    document = checked.contract(
        "postgres", checked.source("postgres", "main.pietto", "orders", {"id": "Int"})
    )
    checks = _checks(
        checked.write(tmp_path / "p", {"main.pietto": text}, document), "postgres"
    )
    # Nothing listens on the port, and the ADBC driver may not be installed.
    access = execution.PostgresAccess(
        "127.0.0.1", 1, "app", "reader", "word", "disable"
    )
    premise = execution.PostgresDeploymentPremise(schemas=("app", "pg_catalog"))
    for route in ("postgres_rows", "postgres_adbc"):
        with pytest.raises(execution.AttemptFailed) as failed:
            execution.check(checks, route=route, access=access, premise=premise)
        assert failed.value.failure.code in ("PIE-R2001", "PIE-R2004"), route


@pytest.mark.parametrize(
    ("selectors", "expected"),
    [
        ({"name": "nothing"}, "INPUT_REJECTED"),
        ({"module": "nowhere.pietto"}, "INPUT_REJECTED"),
        ({"module": 1}, "PIE-R1002"),
        ({"name": ""}, "INPUT_REJECTED"),
    ],
)
def test_a_selection_without_a_rule_is_refused(
    tmp_path: Path, selectors: dict[str, Any], expected: str
) -> None:
    root = checked.project(tmp_path / "p", "duckdb")
    if expected == "INPUT_REJECTED":
        with pytest.raises(execution.CompileRejected) as rejected:
            _checks(root, "duckdb", **selectors)
        assert expected in rejected.value.emission.decode()
    else:
        with pytest.raises(execution.RequestRejected) as refused:
            _checks(root, "duckdb", **selectors)
        assert refused.value.code == expected


def test_a_rule_that_the_target_cannot_state_refuses_the_whole_selection(
    tmp_path: Path,
) -> None:
    text = "shape Item:\n    id: Int\n    note: Json\n    one_id = unique(id)\n"
    text += "    one_note = unique(note)\n\n"
    text += 'source items: Item = postgres.table("app.items")\n'
    fields = {"id": "Int", "note": "Json"}
    entry = checked.source("postgres", "main.pietto", "items", fields)
    root = checked.write(
        tmp_path / "p", {"main.pietto": text}, checked.contract("postgres", entry)
    )
    with pytest.raises(execution.CompileRejected) as rejected:
        _checks(root, "postgres")
    assert "PIE-B1003" in rejected.value.emission.decode()
    with pytest.raises(execution.CompileRejected):
        _checks(root, "postgres", name="items.one_note")
    assert len(_checks(root, "postgres", name="items.one_id").rules) == 1


def test_a_refusal_names_its_rule(tmp_path: Path) -> None:
    """The rule of a shape that two sources share stands once in the module: the location in the
    document is that of both."""
    text = "shape Item:\n    id: Int\n    note: Json\n    one_note = unique(note)\n"
    names = ("items", "others")
    for name in names:
        text += f'\nsource {name}: Item = postgres.table("app.{name}")\n'
    fields = {"id": "Int", "note": "Json"}
    root = checked.write(
        tmp_path / "p",
        {"main.pietto": text},
        checked.contract(
            "postgres",
            *(
                checked.source("postgres", "main.pietto", name, fields)
                for name in names
            ),
        ),
    )
    documents = set()
    for name in names:
        with pytest.raises(execution.CompileRejected) as rejected:
            _checks(root, "postgres", name=f"{name}.one_note")
        assert str(rejected.value).startswith(
            f"-- unique {name}.one_note\n-- module: main.pietto\n"
        )
        documents.add(rejected.value.emission)
    assert len(documents) == 1


@pytest.fixture(scope="module")
def sqlite_rules(
    tmp_path_factory: pytest.TempPathFactory, duckdb_checks: execution.CompiledChecks
) -> list[execution.CompiledChecks]:
    """The rules of `a_parents.pietto` as one selection, and each other rule;
    skips without the measured build."""
    _pyarrow()
    tmp_path = tmp_path_factory.mktemp("sqlite")
    root = checked.project(tmp_path / "p", "sqlite")
    rules = [_checks(root, "sqlite", module="a_parents.pietto")]
    missing = execution.SQLiteFileInput(tmp_path / "missing.db")
    try:
        _run(rules[0], missing, "sqlite_file")
    except execution.RequestRejected as error:
        if (error.code, error.detail) != ("PIE-R2002", "engine_build_mismatch"):
            raise
        pytest.skip("the sqlite_file route refuses here: engine_build_mismatch")
    except execution.AttemptFailed:
        pass
    for module, name, _ in duckdb_checks.rules:
        if module == "main.pietto" and name != "children.kind.domain":
            rules.append(_checks(root, "sqlite", name=name))
    assert len(rules) > 20
    return rules


def test_the_counts_and_samples_are_the_oracles_on_sqlite(
    tmp_path: Path, sqlite_rules: list[execution.CompiledChecks]
) -> None:
    ddl = re.sub(" kind ", " c_kind ", oracle.SQLITE_DDL).replace("COLLATE NOCASE", "")
    unproven = 0
    for seed in range(8):
        data = oracle.tables(seed)
        path = tmp_path / f"{seed}.db"
        database = sqlite3.connect(path)
        # The route reads a table that is STRICT and one that is not.
        database.executescript(ddl.replace(");", ") STRICT;") if seed % 2 else ddl)
        for table, rows in data.items():
            for row in rows:
                marks = ", ".join("?" * len(row))
                database.execute(
                    f"INSERT INTO {table} VALUES ({marks})", [*row.values()]
                )
        database.commit()
        database.close()
        expected = checked.violations("sqlite", data)
        for checks in sqlite_rules:
            names = [name for _, name, _ in checks.rules]
            access = execution.SQLiteFileInput(path)
            report = _run(checks, access, "sqlite_file", samples=2)
            wanted = {name: expected[name] for name in names}
            assert _judge(report, wanted, 2, data) == [], seed
            unproven += report.status == "UNPROVEN"
    assert unproven


@pytest.mark.parametrize("mode", ["distinct", "distinct as distances"])
@pytest.mark.parametrize("copies", [3, 1], ids=["column", "rowid"])
def test_sqlite_counts_and_samples_a_walk_beside_an_ordinary_check(
    tmp_path: Path, sqlite_rules: list[execution.CompiledChecks], copies: int, mode: str
) -> None:
    """The walk visits each vertex once. The next check reads every copy of the seed. Only a seed
    without a copy can be the rowid."""
    key = "INTEGER PRIMARY KEY" if copies == 1 else "INTEGER NOT NULL"
    graph = f"""shape Seed:
    node: Int

shape Edge:
    src: Int
    dst: Int

source seeds: Seed = sqlite.table("seeds")
source edges: Edge = sqlite.table("edges")

query reached:
    let walk:
        recursive union {mode}:
            anchor seeds.node
            step edges.src, edges.dst
    from walk
    select vertex

export source seeds, query reached
"""
    rules = """from "graph.pietto" import source seeds, query reached

check small_vertices:
    from reached
    ensure vertex < 2

check small_seeds:
    from seeds
    ensure node < 2
"""
    root = checked.write(
        tmp_path / "p",
        {"graph.pietto": graph, "rules.pietto": rules},
        checked.contract(
            "sqlite",
            checked.source("sqlite", "graph.pietto", "seeds", {"node": "Int"}),
            checked.source(
                "sqlite", "graph.pietto", "edges", {"src": "Int", "dst": "Int"}
            ),
        ),
    )
    checks = _checks(root, "sqlite", module="rules.pietto")
    for seed in (1, 2):
        path = tmp_path / f"walk-{seed}.db"
        with contextlib.closing(sqlite3.connect(path)) as database:
            database.executescript(
                f"CREATE TABLE seeds(node {key});"
                "CREATE TABLE edges(src INTEGER NOT NULL, dst INTEGER NOT NULL);"
                "INSERT INTO edges VALUES (1, 2), (1, 2), (2, 3), (3, 1);"
            )
            database.executemany("INSERT INTO seeds VALUES (?)", [(seed,)] * copies)
            database.commit()
        access = execution.SQLiteFileInput(path)
        report = _run(checks, access, "sqlite_file", samples=2)
        vertices, seeds = report.results
        assert report.status == "FAILED"
        assert vertices.failure is seeds.failure is None
        assert (vertices.status, vertices.violations) == ("FAILED", 2)
        assert vertices.sample_columns == ("vertex",)
        assert Counter(vertices.samples) == Counter([(2,), (3,)])
        if seed == 1:
            assert (seeds.status, seeds.violations, seeds.samples) == ("PASSED", 0, ())
        else:
            assert (seeds.status, seeds.violations) == ("FAILED", copies)
            assert seeds.sample_columns == ("node",)
            assert seeds.samples == ((2,), (2,))[:copies]
            # A count-only attempt never prepares either sample statement.
            counts = _run(checks, access, "sqlite_file", samples=0)
            assert [r.violations for r in counts.results] == [2, copies]
            assert all(r.failure is None and r.samples == () for r in counts.results)


@pytest.mark.parametrize("sources", [("wide", "narrow"), ("narrow", "wide")])
@pytest.mark.parametrize("target", ["duckdb", "sqlite"])
def test_two_sources_over_one_relation_rely_each_on_their_own_declaration(
    tmp_path: Path,
    request: pytest.FixtureRequest,
    target: str,
    sources: tuple[str, str],
) -> None:
    """What the rule of one source found of a column says nothing of the other's narrower field."""
    pa = _pyarrow()
    if target == "sqlite":
        request.getfixturevalue("sqlite_rules")
    text, entries = "", []
    for name in sources:
        mark, end = ("?", " | None") if name == "wide" else ("", "")
        narrowed = {"n": {"min": "-5", "max": "5"}, "note": {"max_characters": 2}}
        fields = {"id": "Int", "n": f"Int{mark}", "note": f"Text{mark}"}
        entry = checked.source(
            target, "main.pietto", name, fields, None if mark else narrowed
        )
        entry["relation"]["name"] = "items"
        entries.append(entry)
        text += (
            f"shape {name.title()}:\n    id: Int\n    n: Int{end}\n    note: Text{end}\n\n"
            f"source {name}: {name.title()} = {checked.CONNECTORS[target].format('items')}\n\n"
        )
        for field, condition in (("n", "n > 0"), ("note", 'note != "z"')):
            text += (
                f"check {name}_{field}:\n    from {name}\n    ensure {condition}\n\n"
            )
    root = checked.write(
        tmp_path / "p", {"main.pietto": text}, checked.contract(target, *entries)
    )
    checks = _checks(root, target)
    for at, (n, note, wide, narrow) in enumerate(
        [
            (99, "abc", ("PASSED", 0, None), "source_value_out_of_range"),
            (None, None, ("FAILED", 1, None), "source_null_found"),
        ]
    ):
        rows = [(1, 1, "ab"), (2, n, note)]
        if target == "duckdb":
            columns = dict(zip(("id", "n", "note"), zip(*rows), strict=True))
            types = {"id": pa.int64(), "n": pa.int64(), "note": pa.string()}
            table = pa.table({k: pa.array(v, types[k]) for k, v in columns.items()})
            report = _run(checks, execution.DuckDBArrowInput("items", table))
        else:
            path = tmp_path / f"{at}.db"
            database = sqlite3.connect(path)
            database.execute(
                "CREATE TABLE items (id INTEGER NOT NULL, n INTEGER, note TEXT) STRICT"
            )
            database.executemany("INSERT INTO items VALUES (?, ?, ?)", rows)
            database.commit()
            database.close()
            report = _run(checks, execution.SQLiteFileInput(path), "sqlite_file")
        found = {
            result.name: (
                result.status,
                result.violations,
                result.failure and result.failure.detail,
            )
            for result in report.results
            if result.kind == "check"
        }
        for field in ("n", "note"):
            assert found[f"wide_{field}"] == wide
            assert found[f"narrow_{field}"] == ("UNPROVEN", None, narrow)


@pytest.mark.parametrize("sources", [("whole", "words"), ("words", "whole")])
def test_a_second_source_that_declares_a_column_as_another_type_is_refused_on_sqlite(
    tmp_path: Path,
    sqlite_rules: list[execution.CompiledChecks],
    sources: tuple[str, str],
) -> None:
    text, entries = "", []
    for name in sources:
        kind = {"whole": "Int", "words": "Text"}[name]
        entry = checked.source("sqlite", "main.pietto", name, {"v": kind})
        entry["relation"]["name"] = "items"
        entries.append(entry)
        text += (
            f"shape {name.title()}:\n    v: {kind}\n\n"
            f"source {name}: {name.title()} = {checked.CONNECTORS['sqlite'].format('items')}\n\n"
        )
    root = checked.write(
        tmp_path / "p", {"main.pietto": text}, checked.contract("sqlite", *entries)
    )
    path = tmp_path / "items.db"
    database = sqlite3.connect(path)
    database.execute("CREATE TABLE items (v INTEGER NOT NULL) STRICT")
    database.close()
    with pytest.raises(execution.AttemptFailed) as failed:
        _run(_checks(root, "sqlite"), execution.SQLiteFileInput(path), "sqlite_file")
    assert failed.value.failure.code == "PIE-R2007"
    assert failed.value.failure.detail == "source_column_type_mismatch"


@pytest.mark.parametrize("sources", [("money", "words"), ("words", "money")])
def test_a_decimal_kept_as_text_says_nothing_of_a_text_over_its_column(
    tmp_path: Path,
    sqlite_rules: list[execution.CompiledChecks],
    sources: tuple[str, str],
) -> None:
    """Only the Text is decoded: a value that is no UTF-8 is a wrong Decimal and an unread Text."""
    text, entries = "", []
    for name in sources:
        kind = {"money": "Decimal(6, 2)", "words": "Text"}[name]
        entry = checked.source("sqlite", "main.pietto", name, {"v": kind.split("(")[0]})
        entry["relation"]["name"] = "items"
        entries.append(entry)
        text += (
            f"shape {name.title()}:\n    v: {kind}\n    v_key = unique(v)\n\n"
            f"source {name}: {name.title()} = {checked.CONNECTORS['sqlite'].format('items')}\n\n"
        )
    root = checked.write(
        tmp_path / "p", {"main.pietto": text}, checked.contract("sqlite", *entries)
    )
    path = tmp_path / "items.db"
    database = sqlite3.connect(path)
    database.execute("CREATE TABLE items (v TEXT NOT NULL) STRICT")
    database.execute("INSERT INTO items VALUES ('1.50'), (CAST(X'FF41' AS TEXT))")
    database.commit()
    database.close()
    report = _run(
        _checks(root, "sqlite"), execution.SQLiteFileInput(path), "sqlite_file"
    )
    unread = ("UNPROVEN", None)
    assert {r.name: (r.status, r.violations) for r in report.results} == {
        "money.v.not_null": ("PASSED", 0),
        "money.v.domain": ("FAILED", 1),
        "money.v_key": ("PASSED", 0),
        "words.v.not_null": unread,
        "words.v.domain": unread,
        "words.v_key": unread,
    }


@pytest.mark.parametrize("view", [False, True])
def test_the_domain_rule_of_an_ordinary_table_counts_values_of_another_type(
    tmp_path: Path, sqlite_rules: list[execution.CompiledChecks], view: bool
) -> None:
    """A table that is not STRICT, or a view of one, holds them. A sample shows each as the file has it, but for a text
    that is no UTF-8, where the count stands."""
    fields = {"n": "Int?", "raw": "Bytes?"}
    root = checked.write(
        tmp_path / "p",
        {
            "main.pietto": "shape Item:\n    n: Int | None\n    raw: Bytes | None\n\n"
            f"source items: Item = {checked.CONNECTORS['sqlite'].format('items')}\n"
        },
        checked.contract(
            "sqlite", checked.source("sqlite", "main.pietto", "items", fields)
        ),
    )
    path = tmp_path / "items.db"
    for value, samples in (
        ("7", [("abc", None), (7.5, None)]),
        ("CAST(X'FF41' AS TEXT)", None),
    ):
        database = sqlite3.connect(path)
        database.executescript(
            f"DROP {'VIEW' if view else 'TABLE'} IF EXISTS items; CREATE TABLE items (n INT, raw);"
            f"INSERT INTO items VALUES (5, X'00'), ('abc', NULL), (7.5, NULL), ({value}, 'a')"
        )
        if view:
            database.executescript(
                "DROP TABLE IF EXISTS stored; ALTER TABLE items RENAME TO stored;"
                "CREATE VIEW items AS SELECT * FROM stored ORDER BY rowid DESC LIMIT 9"
            )
        database.close()
        report = _run(
            _checks(root, "sqlite"),
            execution.SQLiteFileInput(path),
            "sqlite_file",
            samples=5,
        )
        number, raw = report.results
        assert (number.name, raw.name) == ("items.n.domain", "items.raw.domain")
        if samples:
            assert (number.violations, sorted(number.samples, key=repr)) == (2, samples)
            assert (raw.violations, raw.samples) == (1, ((7, "a"),))
            continue
        for result, count in ((number, 3), (raw, 1)):
            assert (result.status, result.violations) == ("FAILED", count)
            failure = result.failure
            assert result.samples == () and failure is not None
            assert (failure.code, failure.detail, failure.relation) == (
                "PIE-R2007",
                "source_value_out_of_range",
                ("main", "items"),
            )


def test_all_rules_of_a_project_count_over_a_view_as_over_its_table(
    tmp_path: Path, sqlite_rules: list[execution.CompiledChecks]
) -> None:
    """The declaration of a field and a check of the project each name its column, in ways of their
    own. The attempt reads each column of a view once for all of them."""
    fields = {"id": "Int", "word": "Text"}
    text = f"""shape Item:
    id: Int
    word: Text
    word_key = unique(word)

source items: Item = {checked.CONNECTORS["sqlite"].format("items")}

shape Word:
    word: Text

source words: Word = {checked.CONNECTORS["sqlite"].format("words")}

check few:
    from items
    ensure id < 2

check known:
    from items
    ensure id < 9 or word == "a"

check listed:
    from items
    ensure any(w.word == items.word for w in words)
"""
    entries = [
        checked.source("sqlite", "main.pietto", "items", fields),
        checked.source("sqlite", "main.pietto", "words", {"word": "Text"}),
    ]
    root = checked.write(
        tmp_path / "p", {"main.pietto": text}, checked.contract("sqlite", *entries)
    )
    path = tmp_path / "items.db"
    for made in (
        "ALTER TABLE stored RENAME TO items; ALTER TABLE kept RENAME TO words",
        "CREATE VIEW items AS SELECT word, id FROM stored;"
        "CREATE VIEW words AS SELECT word FROM kept",
    ):
        path.unlink(missing_ok=True)
        with contextlib.closing(sqlite3.connect(path)) as database:
            database.executescript(
                "CREATE TABLE stored (id INTEGER PRIMARY KEY, word TEXT, more INT);"
                "INSERT INTO stored VALUES (1, 'a', 0), (2, 'a', 0), (3, 'b', 0);"
                f"CREATE TABLE kept (word TEXT); INSERT INTO kept VALUES ('b'), ('c'); {made}"
            )
        report = _run(
            _checks(root, "sqlite"), execution.SQLiteFileInput(path), "sqlite_file"
        )
        assert {r.name: (r.violations, r.failure) for r in report.results} == {
            "items.id.not_null": (0, None),
            "items.id.domain": (0, None),
            "items.word.not_null": (0, None),
            "items.word.domain": (0, None),
            "items.word_key": (1, None),
            "words.word.not_null": (0, None),
            "words.word.domain": (0, None),
            "few": (2, None),
            "known": (0, None),
            "listed": (2, None),
        }, made


@pytest.mark.parametrize(
    ("kind", "declared", "right"),
    [
        ("Text", "VARCHAR(10)", "a"),
        ("Date", "DATE", "2024-01-01"),
        ("Timestamp", "DATETIME", "2024-01-01 10:00:00.000000"),
    ],
)
def test_the_rules_of_a_text_count_a_blob_that_is_no_text(
    tmp_path: Path,
    sqlite_rules: list[execution.CompiledChecks],
    kind: str,
    declared: str,
    right: str,
) -> None:
    """The bytes of a BLOB are no text to decode, whatever they are. Those of a text are."""
    root = checked.write(
        tmp_path / "p",
        {
            "main.pietto": f"shape Item:\n    v: {kind}\n    v_key = unique(v)\n\n"
            f"source items: Item = {checked.CONNECTORS['sqlite'].format('items')}\n"
        },
        checked.contract(
            "sqlite", checked.source("sqlite", "main.pietto", "items", {"v": kind})
        ),
    )
    path = tmp_path / "items.db"
    with contextlib.closing(sqlite3.connect(path)) as database:
        database.execute(f"CREATE TABLE items (v {declared})")
        rows = [(right,), (b"\x89PNG",), (b"\x89PN2",), (b"\x89PN2",), (None,)]
        database.executemany("INSERT INTO items VALUES (?)", rows)
        database.commit()

    def run() -> dict[str, execution.CheckResult]:
        report = _run(
            _checks(root, "sqlite"),
            execution.SQLiteFileInput(path),
            "sqlite_file",
            samples=5,
        )
        return {result.name: result for result in report.results}

    found = run()
    assert {name: result.violations for name, result in found.items()} == {
        "items.v.not_null": 1,
        "items.v.domain": 3,
        "items.v_key": 1,
    }
    samples = found["items.v.domain"].samples
    assert sorted(samples) == [(b"\x89PN2",), (b"\x89PN2",), (b"\x89PNG",)]
    with contextlib.closing(sqlite3.connect(path)) as database:
        database.execute("INSERT INTO items VALUES (CAST(X'FF41' AS TEXT))")
        database.commit()
    assert {result.status for result in run().values()} == {"UNPROVEN"}


def test_a_rule_takes_buckets_from_a_timestamp_constant(tmp_path: Path) -> None:
    rule = (
        'start: Timestamp = "2024-01-01 00:10:00"\n'
        "check started:\n    from rows\n"
        "    ensure date_bin(minutes(15), ts, start) <= ts\n"
        "query result:"
    )
    root = tmp_path / "project"
    time_forms.project(root, "postgres", "    from rows\n    select id\n", entry=rule)
    assert "started" in [name for _, name, _ in _checks(root, "postgres").rules]


def test_the_values_of_pietto_execution_name_the_checks() -> None:
    names = {"CheckReport", "CheckResult", "CompiledChecks", "check", "compile_checks"}
    assert names <= set(execution.__all__)
    assert importlib.util.find_spec("pietto.execution._check") is not None
