"""The preregistered plans of one form: programs, tables, settings and rule.

The hold of tests/_pietto_harness_generated_forms_differential.py runs plans
only explicitly, under the engine slots. These tests open no database and need
no Docker: they keep that the template writes programs PostgreSQL admits at
every clause, that the tables hold the values that can show a difference, that
the settings turn every switch, which results count as the same, that a plan
which changed is refused, and, with both engines replaced, that a hold counts,
finds, shrinks and continues.
"""

from __future__ import annotations

from collections import Counter
from contextlib import contextmanager
from dataclasses import replace
from datetime import date, datetime, timezone
from decimal import Decimal
from fractions import Fraction
import hashlib
import itertools
import json
import math
import os
import random
import re
import signal
import subprocess
import sys
import time
from types import SimpleNamespace
from typing import Any
from unittest.mock import MagicMock, patch

import _pietto_harness_generated_forms_differential as diff
import _pietto_harness_generated_forms_plan as plans
from _pietto_harness_generated_forms_plan import Data, Plan, Program
from _pietto_sql_emission_document import mysql_hint
import pytest

INT = Plan(form="an Int field", expression="{a}", type="Int")
SUM = Plan(form="a sum", expression="sum({n})", kind="aggregate", type="Int")
HIGH = Plan(form="a max", expression="max({a})", kind="aggregate", type="Int")
RUNNING = Plan(
    form="a window sum",
    expression="sum({n}) window(partition by {k})",
    kind="window",
    type="Int",
)
ACROSS = Plan(form="two fields", expression="{a} != {b}", type="Bool")
WIDTHS = Plan(form="two widths of Int", expression="{n} == {a}", type="Bool")
PAIR = Plan(form="an Int beside a Decimal", expression="{a} == {m}", type="Bool")
BELOW = Plan(
    form="an order of two Decimals",
    expression="{m} < {c}",
    type="Bool",
    fields=(*plans.FIELDS, ("c", "Decimal(20, 4)", True)),
)
FLOAT = Plan(form="a Float field", expression="{x}")
EXTREME = Plan(form="a Float max", expression="max({x})", kind="aggregate")
AVERAGE = Plan(form="an average", expression="avg({x})", kind="aggregate")
HIGHEST = Plan(
    form="a window max", expression="max({x}) window(partition by {a})", kind="window"
)
ADDED = Plan(form="a Float sum", expression="sum({x})", kind="aggregate")
ADDED_WINDOW = Plan(
    form="a Float window sum",
    expression="sum({x}) window(partition by {a}, {k})",
    kind="window",
)
ADDED_ALONE = replace(
    ADDED_WINDOW,
    form="a Float window sum of one row",
    expression="sum({x}) window(partition by {a}, {id})",
)


@pytest.mark.parametrize(
    "plan", (INT, SUM, RUNNING, ACROSS, WIDTHS), ids=lambda p: p.form
)
def test_every_clause_of_the_template_is_a_program(plan: Plan) -> None:
    """PostgreSQL admits an admitted expression at each clause in one of the
    modes, or the clause would silently cover nothing."""
    alone = [program for program in plans.programs(plan) if not program.beside]
    clauses = {*plans.CLAUSES[plan.kind](plan, "", ()), *plans._paired(plan)}
    assert {p.clause for p in alone} == clauses
    refused = {}
    for program in alone:
        tried = [
            plans.compiled(plan, program, mode, "postgres") for mode in plans.MODES
        ]
        if not any("sql" in one for one in tried):
            refused[program.clause] = tried
    # A computed Bool pair is no equality of a FULL JOIN.
    computed = {"FULL JOIN on"} if plan in (ACROSS, WIDTHS) else set()
    assert set(refused) <= computed, refused


def test_every_admitted_neighbour_stands_beside_the_form() -> None:
    clauses = Counter(p.beside for p in plans.programs(INT))
    assert set(clauses) == {"", plans.WIDE, *plans.BESIDE}
    assert min(clauses.values()) >= 16
    for beside in plans.BESIDE:
        program = next(p for p in plans.programs(INT) if p.beside == beside)
        both = [plans.compiled(INT, program, "project", t) for t in plans.TARGETS]
        assert all("sql" in one for one in both), (beside, both)


@pytest.mark.parametrize(
    ("plan", "clause", "beside"),
    (
        (INT, "distinct", "WHERE"),
        (INT, "distinct", "LEFT JOIN"),
        (INT, "max, grouped", "WHERE"),
        (INT, "window lag", "WHERE"),
        (INT, "having", "aggregates"),
        (INT, "group by", "windows"),
        (INT, "relation", "Int, Text and Bool expressions"),
        (INT, "relation, read twice", "WHERE"),
        (INT, "union distinct", "not in"),
        (INT, "intersect all", "LEFT JOIN"),
        (INT, "JOIN on", "LEFT JOIN"),
        (INT, "select", plans.WIDE),
        (SUM, "relation", "any"),
        (SUM, "relation", "windows"),
        (SUM, "order by", "LEFT JOIN"),
        (HIGH, "scalar", "scalar read"),
        (RUNNING, "select", plans.WIDE),
        (RUNNING, "relation", "LEFT JOIN"),
    ),
    ids=lambda one: one if isinstance(one, str) else one.form,
)
def test_a_pair_that_both_targets_admit_is_written(plan, clause, beside) -> None:
    """The neighbour also stands over a relation, a set operation and groups."""
    plan = replace(plan, clauses=(clause,))
    (program,) = [p for p in plans.programs(plan) if p.beside == beside]
    tried = [
        [plans.compiled(plan, program, mode, t) for t in plans.TARGETS]
        for mode in plans.MODES
    ]
    assert any(all("sql" in one for one in both) for both in tried), tried


def test_a_group_is_ordered_by_its_output_beside_a_left_join() -> None:
    """Both spell the key's output, which no joined field is named like."""
    held = {(p.clause, p.beside): p for p in plans.programs(SUM)}
    order = held["order by", "LEFT JOIN"]
    assert "sql" in plans.compiled(SUM, order, "single file", "mysql")
    window = held["window over groups", "LEFT JOIN"]
    assert "sql" in plans.compiled(SUM, window, "single file", "mysql")


def test_a_test_between_two_kinds_is_written_with_either_side_pinned() -> None:
    pins = plans._pins(PAIR)
    held = {(p.clause, p.beside): p.text for p in plans.programs(PAIR)}
    assert {"a == 2", "m == 1.5", "m == 9999999999.99"} <= set(pins)
    clauses = set(plans._paired(PAIR, "a pin"))
    assert set(itertools.product(clauses, pins)) <= set(held)
    text = held["JOIN on, alone, turned", "m == 1.5"]
    assert "let r = u\n    inner join r on (r.a == t.m) and t.m == 1.5\n" in text
    text = held["LEFT JOIN on, then where, stored", "a == 2"]
    assert "table held:\n    from u\n" in text and "limit 1000000\n" in text
    assert "left join r on (t.a == r.m)\n    where (t.a == 2)\n" in text
    for plan in (INT, ACROSS, SUM):  # no test between two kinds
        assert plans._pins(plan) == [] and plans._paired(plan) == {}
    chosen = plans.programs(replace(PAIR, clauses=("LEFT JOIN on, then where",)))
    assert [p.beside for p in chosen] == ["", *plans.BESIDE, *pins][-len(chosen) :]


def test_the_order_is_compared_wherever_the_program_promises_it() -> None:
    held = {(p.clause, p.beside): p for p in plans.programs(INT)}
    for beside in ("", "WHERE", "LEFT JOIN", "windows"):
        assert held["select", beside].ordered and held["order by", beside].ordered
        assert held["relation", beside].ordered
    # The rows of these repeat the id, or have no order.
    assert not held["JOIN on", ""].ordered and not held["JOIN on", "LEFT JOIN"].ordered
    assert not held["group by", ""].ordered


def test_a_value_may_stay_uncomputed_only_where_a_plan_chooses() -> None:
    """CASE and coalesce() compute what they show, in both engines."""
    lazy = {p.clause: p.lazy for p in plans.programs(INT) if not p.beside}
    assert not any(lazy[c] for c in ("select", "conditional", "coalesce", "where"))
    assert all(lazy[c] for c in ("in, inner side", "not any", "JOIN on", "LATERAL"))
    beside = {p.clause: p.lazy for p in plans.programs(INT) if p.beside == "WHERE"}
    assert beside["where"] and not beside["select"]


# ---- the template on an engine: PostgreSQL's SQL runs in DuckDB, in this process ----


class _Duck:
    """The tables of a plan in DuckDB, one namespace for each."""

    def __init__(self, plan: Plan, names: set[str]) -> None:
        duckdb = pytest.importorskip("duckdb", reason="the check needs DuckDB")
        self.error, self.plan = duckdb.Error, plan
        self.connection = duckdb.connect()
        self.data = [d for d in plans.data(plan) if d.name in names]
        for index, data in enumerate(self.data):
            for sql in diff._held(plan.fields, data, "postgres", index):
                if not sql.startswith(("DROP", "GRANT")):
                    self.connection.execute(self._own(sql))

    def _own(self, sql: str) -> str:
        return sql.replace(' COLLATE pg_catalog."C"', "").replace("pg_catalog.", "")

    def seen(self, sql: str, index: int) -> dict:
        text = self._own(diff._spelled("postgres", sql, index))
        cursor = self.connection.execute(text)
        return {"names": [c[0] for c in cursor.description], "rows": cursor.fetchall()}


def _compiled(plan: Plan, program: Program, target: str = "postgres") -> str:
    tried = [plans.compiled(plan, program, mode, target) for mode in plans.MODES]
    return next(one["sql"] for one in tried if "sql" in one)


def test_no_neighbour_shows_where_a_target_sorts_null() -> None:
    """The two targets sort it at different ends, which is no difference."""
    form = Plan(form="an Int field", expression="{a}", type="Int")
    duck, shown = _Duck(form, {"mixed"}), 0
    for program in plans.programs(form):
        if program.clause not in ("select", "group by") or not program.beside:
            continue
        text, seen = _compiled(form, program), []
        for place in ("nulls_first", "nulls_last"):
            duck.connection.execute(f"SET default_null_order = '{place}'")
            seen.append(duck.seen(text, 0))
        assert plans.difference(program, *seen) == "", program
        shown += any(None in row for row in seen[0]["rows"])
    assert shown > 5


def test_every_clause_shows_the_form() -> None:
    """Another form in the same place gives other rows over some table, or the
    clause could not show a wrong one: `coalesce(id, FORM)` never did."""
    form = replace(INT, expression="{a} * {n}", edge={"a": (2, 7), "n": (5, 0)})
    other = replace(INT, expression="coalesce({b}, 42)")
    duck = _Duck(form, {"zeros", "mixed", *(f"row {i}" for i in range(9))})
    pairs = {
        p.clause: [p] for p in plans.programs(form) if not p.beside and p.text != ""
    }
    for program in plans.programs(other):
        if not program.beside:
            pairs[program.clause].append(program)
    shows: dict[str, set[bool]] = {}
    for clause, (one, two) in pairs.items():
        if clause == "FULL JOIN on":  # no direct field
            continue
        sql = [_compiled(form, one), _compiled(other, two)]
        for index, data in enumerate(duck.data):
            shown = []
            for text in sql:
                try:
                    shown.append(duck.seen(text, index))
                except duck.error:
                    shown.append({"fails": "out of range"})
            if plans.difference(replace(one, lazy=False), *shown):
                shows.setdefault(clause, set()).add(data.values)
    assert set(shows) == set(pairs) - {"FULL JOIN on"}
    # The edge values are in the one-row tables alone.
    for clause in ("select", "where", "conditional", "coalesce", "nullif"):
        assert True in shows[clause], clause


@pytest.mark.parametrize("plan", (FLOAT, EXTREME, HIGHEST), ids=lambda p: p.form)
def test_a_merged_column_shows_one_zero(plan: Plan) -> None:
    duck = _Duck(plan, {"zeros", "negative zeros", "mixed"})
    checked = Counter()
    for program in plans.programs(plan):
        assert not program.members or program.sums
        if not program.merged or program.beside not in ("", plans.WIDE, "WHERE"):
            continue
        sql = _compiled(plan, program)
        for index in range(len(duck.data)):
            rows = duck.seen(sql, index)["rows"]
            shown = [plans.normal(row[i]) for row in rows for i in program.merged]
            assert "float -0x0.0p+0" not in shown, program
            checked[program.clause] += shown.count("float 0x0.0p+0")
    # A filter of an extreme keeps what is above 0.437.
    expected = {
        p.clause
        for p in plans.programs(plan)
        if p.merged and not p.beside and "0.437" not in p.text
    }
    assert set(+checked) == expected and len(expected) >= 5


def test_the_query_of_the_members_holds_what_a_class_averages() -> None:
    """Each class of a result is one of the members' classes."""
    duck = _Duck(AVERAGE, {"zeros", "negative zeros", "mixed"})
    checked = set()
    for program in plans.programs(AVERAGE):
        if program.beside not in ("", plans.WIDE, "WHERE", "LEFT JOIN"):
            continue
        assert bool(program.members) == bool(program.sums)
        if not program.members:
            continue
        query = replace(program, text=program.members)
        sql, members = _compiled(AVERAGE, program), _compiled(AVERAGE, query)
        for index in range(len(duck.data)):
            result, held = duck.seen(sql, index), duck.seen(members, index)
            told, classes = plans.classes(result["names"], held)
            assert not set(told) & set(program.sums), program
            for row in result["rows"]:
                key = tuple(plans._unsigned(plans.normal(row[i])) for i in told)
                assert key in classes, (program.clause, program.beside, row)
                checked.add(program.clause)
    expected = {p.clause for p in plans.programs(AVERAGE) if p.sums and not p.beside}
    assert checked == expected and len(expected) >= 7


def test_the_template_names_the_columns_that_show_a_sum_or_an_average() -> None:
    average = {"avg, one group": (0,), "avg, grouped": (1,)}
    summed = {"sum, one group": (0,), "sum, grouped": (1,)}
    for plan, named in ((FLOAT, average | summed), (INT, average)):
        held = {p.clause: p.sums for p in plans.programs(plan) if not p.beside}
        assert {clause: columns for clause, columns in held.items() if columns} == named


@pytest.mark.parametrize(
    "plan", (ADDED, ADDED_WINDOW, ADDED_ALONE), ids=lambda p: p.form
)
def test_the_members_of_a_sum_are_the_rows_that_it_added(plan: Plan) -> None:
    """Not those that the neighbour's test left out, nor another partition's: a
    wider class would excuse the sign of a zero that no row of its own has."""
    duck, checked = _Duck(plan, {"zeros", "mixed"}), Counter()
    besides = ("", plans.WIDE, "WHERE", "any", "not in", "LEFT JOIN")
    for program in plans.programs(plan):
        twice = program.clause == "relation, read twice"
        assert program.sums == {"one group": (0,)}.get(
            program.clause, (1, 2) if twice else (1,)
        )
        if program.beside not in besides or program.clause in (
            "union distinct",  # the class holds both sides
            "relation, grouped",  # and here the rows of every window
        ):
            continue
        sql = _compiled(plan, program)
        members = _compiled(plan, replace(program, text=program.members))
        for index in range(len(duck.data)):
            result, held = duck.seen(sql, index), duck.seen(members, index)
            told, classes = plans.classes(result["names"], held)
            for row in result["rows"]:
                key = tuple(plans._unsigned(plans.normal(row[i])) for i in told)
                added = sum(classes[key])
                shown = [row[i] for i in program.sums]
                assert shown == [added] * len(shown), (program, row, classes[key])
                checked[program.clause, program.beside] += 1
    assert len({clause for clause, _ in checked}) >= 6
    assert {beside for _, beside in checked} == set(besides)


def test_the_members_are_asked_in_the_mode_that_has_their_query() -> None:
    """A program that both modes have, and members that a DISTINCT over a table
    gives: only projects have one."""
    side = "table m1:\n    from t\n    select:\n        x\n"
    side += "table m:\n    from m1\n    select distinct:\n        x\n"
    members = side + "query q:\n    from m\n    select:\n        member = x\n"
    own = Program("own", "query q:\n    from t\n    select:\n        x\n")
    own = replace(own, sums=(0,), members=members)
    alone = replace(own, text=members)
    asked = [plans.compiled(FLOAT, own, mode, "members") for mode in plans.MODES]
    assert "refused" in plans.compiled(FLOAT, alone, "single file", "postgres")
    assert "sql" in asked[0] and asked[0] == asked[1]


def test_a_window_tells_its_classes_by_the_fields_of_its_partition() -> None:
    told = {
        "partition by {a}": ["a"],
        "partition by {a}, {id} order by {id} desc": ["a", "id"],
        "partition by {k} order by {id} rows between 1 preceding and current row": [
            "k"
        ],
        "partition by {a} % 2": [],
        "partition by {a}, {b} % 2": [],
        "order by {id}": [],
    }
    for window, fields in told.items():
        plan = replace(HIGHEST, expression=f"max({{x}}) window({window})")
        assert plans._partition(plan) == fields, window
    # The rows of another form show no more than before.
    assert plans._partition(RUNNING) == []


def test_a_plan_chooses_clauses_and_adds_its_own_programs() -> None:
    own = Program("own", sql=(("postgres", "SELECT 1"), ("mysql", "SELECT 2")))
    plan = replace(INT, clauses=("select", "group by"), programs=(own,))
    held = plans.programs(plan)
    assert {p.clause for p in held} == {"select", "group by", "own"}
    assert plans.compiled(plan, own, "SQL", "mysql") == {"sql": "SELECT 2"}
    with pytest.raises(ValueError, match="no such clause"):
        plans.programs(replace(INT, clauses=("grouped by",)))


def test_a_refusal_keeps_its_codes_and_reasons() -> None:
    program = Program("x", "query q:\n    from t\n    select:\n        x = nope\n")
    for mode in plans.MODES:
        assert plans.compiled(INT, program, mode, "mysql")["refused"][0].startswith(
            "PIE-S2102 "
        )


def test_a_program_that_compile_query_alone_refuses_is_a_refusal(monkeypatch) -> None:
    from pietto import execution

    failure = execution.Failure("PIE-R1004", "QUERY_NOT_EXECUTABLE", "none")
    refuse = MagicMock(side_effect=execution.RequestRejected(failure))
    monkeypatch.setattr(execution, "compile_query", refuse)
    (program, *_) = plans.programs(INT)
    (reason,) = plans.compiled(INT, program, "project", "mysql")["refused"]
    assert reason.startswith("compile_query: ") and "PIE-R1004" in reason
    assert "sql" in plans.compiled(INT, program, "single file", "mysql")


def test_a_contract_that_the_compiler_refuses_is_named() -> None:
    plan = replace(INT, fields=(*plans.FIELDS, ("v", "Timestamp(7)", True)))
    refused = plans.compiled(plan, plans.programs(plan)[0], "project", "mysql")
    at = len(plans.FIELDS)
    assert refused["refused"][0].startswith(
        f"emission_contract_schema sources/0/fields/{at}/representation/storage: "
    )


# ---- the tables ----


def _column(plan: Plan, rows: tuple, name: str) -> list:
    return [row[[f[0] for f in plan.fields].index(name)] for row in rows]


def _signs(values: list) -> set:
    return {math.copysign(1, v) for v in values if v == 0 and v is not None}


def test_the_tables_hold_what_can_show_a_difference() -> None:
    plan = replace(INT, expression="{x} * {n}")
    held = {each.name: each for each in plans.data(plan)}
    assert held["empty"].t == held["empty"].u == held["empty u"].u == ()
    assert _signs(_column(plan, held["zeros"].t, "x")) == {-1, 1}
    assert _signs(_column(plan, held["negative zeros"].t, "x")) == {-1}
    wide = set(_column(plan, held["zeros"].t, "w")) - {None}
    assert {len(text) for text in wide} == {1000} and len(wide) == 2
    assert None in _column(plan, held["mixed"].t, "a")
    repeated = Counter(_column(plan, held["mixed"].t, "a"))
    assert max(repeated.values()) > 1
    assert held["mixed, keyed"].t == held["mixed"].t and held["mixed, keyed"].keyed
    assert len(held["spill"].t) == 3000 and len(held["spill"].u) == 600
    # More than the 2 MiB of the smallest TempTable.
    assert (
        sum(len(w.encode()) for w in _column(plan, held["spill"].t, "w") if w) > 2.5e6
    )
    # MySQL's sum of Ints in a single file is an exact Decimal (docs/language.md).
    ints = set(_column(plan, held["large Floats"].t, "a"))
    assert ints <= {None, *plans.POOL["Int64"]}
    largest = set(_column(plan, held["large Floats"].t, "x")) - {None}
    assert largest == {1e200, 1e308} and math.isinf(sum([1e308] * 2))
    extremes = _column(plan, held["extremes"].t, "a")
    assert {2**63 - 1, -(2**63), 2**53 + 1} <= set(extremes)
    single = [each for each in held.values() if each.values]
    assert all(each.t[0][plan_index("p")] is True for each in single)
    pairs = [(e.t[0][plan_index("x")], e.t[0][plan_index("n")]) for e in single]
    assert all(each.t == each.u and len(each.t) == 1 for each in single)
    assert len(set(map(repr, pairs))) == len(pairs) == 11 * 10
    assert {"(-0.0, 0)", "(0.0, 0)", "(None, None)", "(1e+308, 2147483647)"} <= set(
        map(repr, pairs)
    )


def plan_index(name: str) -> int:
    return [field[0] for field in plans.FIELDS].index(name)


def test_products_left_out_are_counted() -> None:
    plan = replace(INT, expression="{a} + {b} + {n}")
    single = [each for each in plans.data(plan) if each.values]
    assert len(single) == plans.ONE_ROW_TABLES
    record = {"cells": [], "not judged": [], "done": []}
    lines = plans._uncovered(plan, record, [])
    assert "800 of 1000 products of the values of ['a', 'b', 'n']" in lines


def test_a_text_field_gets_values_of_its_own_length() -> None:
    kinds = ("Text(3)", "Text(100)", "Text(800)", "Text(2000)")
    fields = (
        ("id", "Int64", False),
        *((f"c{i}", k, True) for i, k in enumerate(kinds)),
    )
    plan = Plan(form="lengths", expression="{c0}", type="Text", fields=fields)
    plans.checked(plan)
    held = {each.name: each for each in plans.data(plan)}
    for at, size in enumerate((3, 100, 800, 2000), 1):
        for name in ("zeros", "extremes", "spill"):
            longest = max(len(row[at] or "") for row in held[name].t)
            assert longest <= size
        ends = {row[at][-1] for row in held["zeros"].t if row[at] and size >= 100}
        assert ends == ({"a", "b"} if size >= 100 else set())
    sql = " ".join(diff._held(fields, held["mixed, keyed"], "mysql", 0))
    assert "INDEX (c1), INDEX (c2(99)), INDEX (c3(99))" in sql


def test_a_folded_field_is_a_text_whose_mysql_column_folds_letter_case() -> None:
    fields = (("id", "Int64", False), ("k", "Folded(64)", True))
    plan = Plan(form="folded", expression="{k}", type="Text", fields=fields)
    texts = replace(plan, fields=(fields[0], ("k", "Text(64)", True)))
    assert plans.data(plan) == plans.data(texts)
    program = plans.checked(plan)[0]
    assert "    k: Text | None\n" in plans.module_text(plan, program, "mysql")
    row: Any = SimpleNamespace(fields=fields)
    for target, collation in (("mysql", "utf8mb4_0900_ai_ci"), ("postgres", "C")):
        assert f'"collation":"{collation}"' in plans.forms.contract(row, target)
        tables = " ".join(diff._tables(fields, {"t": ()}, target))
        assert re.findall(r'k .* COLLATE "?(\w+)"?', tables) == [collation]


HALF = datetime(2024, 1, 31, 23, 59, 59, 500_000)


@pytest.mark.parametrize(
    ("one", "other", "beside"),
    (
        ("Int64", "Decimal(12, 2)", (2, Decimal("1.5"))),
        ("Decimal(12, 0)", "Decimal(12, 2)", (Decimal(0), Decimal("-0.5"))),
        ("Decimal(12, 2)", "Decimal(20, 4)", (Decimal(0), Decimal("-0.0001"))),
        ("Int32", "Int64", (2**31 - 1, 2**31)),
        ("Int64", "Decimal(20, 4)", (25 * 10**15, Decimal("9999999999999999.9999"))),
        (
            "Decimal(12, 0)",
            "Decimal(12, 2)",
            (Decimal("25e9"), Decimal("9999999999.99")),
        ),
        ("Int64", "Float", (2**53 + 1, 2.0**53)),
        ("IntU8", "Int64", (0, -1)),
        ("IntYear", "Int64", (2024, 24)),
        ("Decimal(30, 20)", "Float", (Decimal("9" * 10 + "." + "9" * 20), 1e10)),
        ("Date", "Timestamp", (date(2024, 2, 1), HALF)),
        ("Timestamp(0)", "Timestamp", (datetime(2024, 2, 1), HALF)),
        (
            "Timestamp(3)",
            "Timestamp",
            (HALF.replace(microsecond=1000), HALF.replace(microsecond=500)),
        ),
        ("Text(64)", "Text(1000)", ("é" * 64, "é" * 64 + "a")),
    ),
)
def test_two_kinds_get_values_that_a_key_takes_for_equal(one, other, beside) -> None:
    """Both columns have an index, and each of the two values stands in either
    table and is a constant that a program pins its side to."""
    fields = (*plans.FIELDS, ("v", one, True), ("o", other, True))
    plan = Plan(form="a pair", expression="{v} == {o}", type="Bool", fields=fields)
    plans.checked(plan)
    (table,) = [each for each in plans.data(plan) if each.name == "pairs, keyed"]
    for name, value in zip("vo", beside):
        assert f"{name} == {plans._constant(value)}" in plans._pins(plan)
    for rows, others in ((table.t, table.u), (table.u, table.t)):
        ids = _column(plan, rows, "id")  # the hold reads the rows back in this order
        assert ids == sorted(set(ids))
        found = itertools.product(_column(plan, rows, "v"), _column(plan, others, "o"))
        assert beside in found
    sql = " ".join(diff._held(fields, table, "mysql", 0))
    assert sql.count("INDEX (v") == sql.count("INDEX (o") == 2
    assert f" v {diff._column(one, 'mysql')}, " in sql


@pytest.mark.parametrize(
    ("plan", "pin", "test", "planted"),
    (
        (PAIR, "m == 1.5", '"a" = ({})"m"', r'"a" = CAST(\1"m" AS BIGINT)'),
        (BELOW, "c == -0.0001", '"m" < ({})"c"', r'"m" <= round(\1"c", 2)'),
    ),
    ids=("1.5 is looked up in the key of an Int as 2", "-0.0001 is cut to zero"),
)
def test_a_planted_error_shows_at_every_clause_of_a_pair(
    plan: Plan, pin: str, test: str, planted: str
) -> None:
    """MySQL makes the one of a key that rounds, the other of a constant. A single
    file writes the fields by their names."""
    tables = {d.name for d in plans.data(plan) if d.name == "pairs" or d.values}
    duck, shown = _Duck(plan, tables), set()
    clauses = {c for c in plans._paired(plan, "a pin") if not c.startswith("FULL")}
    for program in plans.programs(plan):
        if program.beside == pin and program.clause in clauses:
            right = plans.compiled(plan, program, "single file", "postgres")["sql"]
            wrong, count = re.subn(test.format(r'(?:"\w+"\.)?'), planted, right)
            assert count == 1, right
            for index in reversed(range(len(duck.data))):  # "pairs" is the last
                seen = [duck.seen(text, index) for text in (right, wrong)]
                if plans.difference(program, *seen) == "rows":
                    shown.add(program.clause)
                    break  # else a table of one row: any row of many meets a `<`
    assert shown == clauses


def _flagged(name: str) -> Program:
    wrong: Any = {name: True}  # `sums` was a flag once
    return Program("own", "query q:\n", **wrong)


def test_a_plan_with_a_mistake_is_refused_before_a_hold() -> None:
    for wrong, why in (
        ({"edge": {"Float": (1.0,)}}, "no such field: .'Float'"),
        ({"pool": {"xx": (1.0,)}}, "no such field: .'xx'"),
        ({"expression": "{nope}"}, "no such field: .'nope'"),
        ({"expression": ""}, "neither an expression nor programs"),
        ({"programs": (_flagged("sums"),)}, "`sums` are tuples of columns"),
        ({"programs": (_flagged("merged"),)}, "`sums` are tuples of columns"),
        ({"programs": (Program("own", "", sums=(0, -1)),)}, "of columns, from 0"),
    ):
        with pytest.raises(ValueError, match=why):
            plans.checked(replace(INT, **wrong))
    assert plans.checked(INT) == plans.programs(INT)


def test_a_value_that_its_column_would_not_give_back_is_refused() -> None:
    """The hold ended for all its plans when a server held another value."""
    bad: dict[str, tuple] = {
        "id": (None,),
        "a": (1.0, True, "1", 2**63, -(2**63) - 1),
        "n": (2**31, Decimal(1)),
        "x": (0, 1, "a", Decimal("0.5"), math.inf, math.nan),
        "k": ("z" * 65, "a\0b", 1, b"a"),
        "p": (1, "True"),
        "d": (datetime(2024, 1, 1), "2024-01-01"),
        "s": (date(2024, 1, 1), datetime(2024, 1, 1, tzinfo=timezone.utc)),
        "m": (1, 0.5, Decimal("0.001"), Decimal("1e10"), Decimal("NaN")),
    }
    assert plans._holds("Timestamp(3)", datetime(2024, 1, 1, 0, 0, 0, 5000))
    assert not plans._holds("Timestamp(3)", datetime(2024, 1, 1, 0, 0, 0, 500))
    for name, values in bad.items():
        for value in values:
            for which in ("edge", "pool"):
                with pytest.raises(ValueError, match=f"an Int field: {name}, .*, can"):
                    plans.checked(replace(INT, **{which: {name: (value,)}}))
    good = {"a": (2**63 - 1, -(2**63), None), "n": (-(2**31),), "x": (-0.0, 5e-324)}
    good |= {"k": ("z" * 64,), "p": (True,), "m": (Decimal("-9999999999.99"),)}
    assert plans.checked(replace(INT, edge=good))
    # More digits than a Decimal computes with: the tool's own values, and the largest.
    for places in (2, 20):
        fields = (*plans.FIELDS[:-1], ("m", f"Decimal(38, {places})", True))
        wide = Plan(form="wide", expression="{m}", type="Decimal", fields=fields)
        assert plans.checked(wide)
        largest = "9" * (38 - places) + "." + "9" * places
        assert plans.checked(replace(wide, edge={"m": (Decimal(largest),)}))
        for past in (largest + "1", "1" + "0" * (38 - places)):
            with pytest.raises(ValueError, match="wide: m, .*, cannot hold"):
                plans.checked(replace(wide, edge={"m": (Decimal(past),)}))
    own = Data("own", ((1, 0),), ())
    plan = Plan(form="own", expression="{x}", data=(own,), fields=(FIELD_ID, FIELD_X))
    with pytest.raises(ValueError, match="own: x, Float, cannot hold 0"):
        plans.checked(plan)
    # More digits than the default Decimal context keeps.
    nines = Decimal("9" * 34 + "." + "9" * 4)
    fields = (FIELD_ID, ("x", "Decimal(38, 4)", True))
    own = Program("own", "query q:\n    from t\n    select x\n")
    wide = replace(plan, data=(Data("own", ((1, nines),), ()),), fields=fields)
    wide = replace(wide, expression="", programs=(own,))
    assert plans.checked(wide)
    with pytest.raises(ValueError, match="own: x, .*, cannot hold"):
        plans.checked(replace(wide, data=(Data("own", ((1, nines * 10),), ()),)))


FIELD_ID, FIELD_X = ("id", "Int64", False), ("x", "Float", True)


def test_the_digest_covers_programs_values_settings_and_the_rule(monkeypatch) -> None:
    fixed = plans.digest(INT)
    assert plans.digest(replace(INT)) == fixed
    zeros = [
        replace(INT, data=(Data("own", ((1, zero),), ()),)) for zero in (0.0, -0.0)
    ]
    changed = [
        *zeros,
        replace(INT, clauses=("select",)),
        replace(INT, edge={"a": (1,)}),
        replace(INT, settings={"own": {"big_tables": "ON"}}),
        replace(INT, programs=(Program("own", "query q:\n"),)),
    ]
    digests = [plans.digest(plan) for plan in changed]
    assert len({fixed, *digests}) == 1 + len(changed)
    for name, value in (
        ("ALIKE", (*plans.ALIKE, "rows")),
        ("MAX_ROWS", 1),
        ("VALUE_SETTINGS", ("default",)),
        ("VALUE_FAILURES", ()),
        ("RULE", plans.RULE[1:]),
    ):
        with monkeypatch.context() as patched:
            patched.setattr(plans, name, value)
            assert plans.digest(INT) != fixed, name
    decides = {plans.judges, plans.applies, plans.classes, plans.values_named}
    decides |= {plans.order_fails, plans.rounding, plans.near, plans.rounded}
    assert decides | {plans._exact, plans.difference} <= set(plans.RULE)


# ---- the settings ----


def test_the_settings_turn_every_switch_and_fill_the_disk() -> None:
    turned = {
        item
        for values in plans.SETTINGS.values()
        for item in values.get("optimizer_switch", "").split(",")
    }
    for switch, value in plans.SWITCHES.items():
        other = f"{switch}={'off' if value == 'on' else 'on'}"
        assert (other in turned) is (switch not in plans.UNTURNED), switch
    engines = {
        values.get("internal_tmp_mem_storage_engine")
        for values in plans.SETTINGS.values()
    }
    assert engines == {None, "MEMORY"}  # TempTable is the default
    assert set(plans.MEASURED) | set(plans.VALUE_SETTINGS) <= set(plans.SETTINGS)
    # A sort that merges its runs on disk is no temporary table there.
    tables = {n for n, v in plans.MEASURED.items() if v == "Created_tmp_disk_tables"}
    assert set(plans.MEASURED) - tables == {"small buffers"} and len(tables) == 5
    # Older servers map the overflow into files before they write a table.
    assert plans.SETTINGS["2 MiB TempTable"]["temptable_max_mmap"] == 0
    with pytest.raises(ValueError, match="other values"):
        plans.merged_settings((INT, replace(INT, settings={"MEMORY": {}})))


def test_a_fixed_switch_is_turned_only_below_a_statement_that_fixes_it() -> None:
    hint = f"SELECT /*+ SET_VAR(optimizer_switch='{plans.PINS}') */ 1"
    for switch in ("derived_merge", "firstmatch"):
        values = plans.SETTINGS[f"{switch}=off"]
        assert plans.applies(hint, values)
        assert not plans.applies("SELECT 1", values)
    assert plans.applies("SELECT 1", plans.SETTINGS["no semijoin"])
    assert plans.applies("SELECT 1", plans.SETTINGS["batched key access"])
    assert plans.applies("SELECT 1", plans.SETTINGS["MEMORY"])


def test_one_row_tables_run_for_values_only() -> None:
    row, many = Data("row 0", ((1,),), ((1,),), values=True), Data("mixed", (), ())
    alone, beside = Program("select"), Program("select", beside="WHERE")
    assert plans.judges(alone, row) and plans.judges(alone, row, "MEMORY")
    assert not plans.judges(alone, row, "big_tables")
    assert not plans.judges(beside, row) and plans.judges(beside, many, "big_tables")


# ---- the rule ----


def _words(one, other, names=("v", "w"), members=None, **program) -> str:
    """``members``: (columns, rows) of the query of them."""
    sides: list[dict] = [
        {"fails": side} if isinstance(side, str) else {"rows": side, "names": names}
        for side in (one, other)
    ]
    if members:
        sides[0]["members"] = {"names": members[0], "rows": members[1]}
    return plans.difference(Program("x", **program), sides[0], sides[1])


def test_which_results_are_the_same() -> None:
    assert _words([(1, "a")], [[1, "a"]]) == ""
    assert _words([(1,), (2,), (2,)], [(2,), (1,), (2,)]) == ""
    assert _words([(1,), (2,), (2,)], [(2,), (1,), (1,)]) == "rows"
    assert _words([(1,), (2,)], [(2,), (1,)], ordered=True) == "order"
    # Exact numbers by their amount, a Bool too; a Float by its bits.
    assert _words([(True, Decimal("1.50"))], [(1, Decimal("1.5"))]) == ""
    assert _words([(Decimal("5"),)], [(5,)]) == ""
    assert _words([(5.0,)], [(5,)]) == "rows"
    assert _words([(0.1 + 0.2,)], [(0.3,)]) == "rows"
    assert _words([("1",)], [(1,)]) == "rows"
    assert _words([(date(2024, 1, 1),)], [(datetime(2024, 1, 1),)]) == "rows"
    assert _words([(None,)], [("",)]) == "rows"


def test_the_zero_of_a_merged_column_has_no_sign_on_either_side() -> None:
    assert _words([(-0.0,)], [(0.0,)]) == "zero sign"
    assert _words([(-0.0,)], [(0.0,)], merged=(0,)) == "zero sign"
    assert _words([(-0.0,)], [(-0.0,)]) == ""
    assert _words([(-0.0,)], [(-0.0,)], merged=(0,)) == "zero sign"
    assert _words([(0.0,)], [(0.0,)], merged=(0,)) == ""
    split = [(-0.0, 2)], [(0.0, 1), (-0.0, 1)]
    assert _words(*split, merged=(0,)) == "rows"
    # Another column keeps its zeros.
    assert _words([(0.0, -0.0)], [(0.0, -0.0)], merged=(0,)) == ""
    assert _words([(0.0, -0.0)], [(0.0, 0.0)], merged=(0,)) == "zero sign"


def test_a_zero_sign_is_named_so_beside_rows_that_sort_between() -> None:
    rows = [(None, -505.0), (None, 0.0)], [(None, -505.0), (None, -0.0)]
    assert _words(*rows) == "zero sign"
    assert _words([(-0.0, 1), (1.0, 2)], [(1.0, 2), (0.0, 1)], ordered=True) != ""


def test_a_program_without_a_query_of_its_members_reads_the_fields_it_names() -> None:
    fields = (("id", "Int64", False), ("x", "Float", True), ("y", "Float", True))
    data = Data("own", ((1, -0.0, 0.0),), ((1, None, 2.0),))
    program = Program("own", "query q:\n    from t\n    select distinct:\n        x\n")
    held = plans.values_named(program, fields, data)
    assert repr(held["rows"]) == "[(-0.0,), (None,)]"
    both = Program("own", sql=(("postgres", 'SELECT "x" + "y"'), ("mysql", "")))
    assert repr(plans.values_named(both, fields, data)["rows"]) == (
        "[(-0.0,), (0.0,), (None,), (2.0,)]"
    )


def test_another_order_of_adding_stays_within_the_rounding() -> None:
    for values in ([-0.0, 0.5, 1e6], [2**53 - 1, 1], [0.1], [], [None]):
        assert plans.rounding(values) == 0, values
    for values in ([0.1, 0.2], [-(2**63), 2**63 - 1, 7], [1e308, 1e200]):
        assert plans.rounding(values) > 0, values
    # Every order leaves the range, or none does; with two signs it decides.
    assert not plans.order_fails([1e308, 1e308])
    assert not plans.order_fails([1e200, -1e200])
    assert plans.order_fails([1e308, 1e308, -1e308])
    rng, moved = random.Random(3), 0
    for size in (2, 3, 7, 40, 400):
        for scale in (1, 1e-3, 1e12):
            values = [rng.choice((0.1, -0.3, scale)) * rng.random() for _ in "x" * size]
            most, sums = plans.rounding(values), []
            for _ in range(20):
                rng.shuffle(values)
                total = 0.0  # sum() makes up for the rounding
                for value in values:
                    total += value
                sums.append(total)
            assert max(sums) - min(sums) <= most < abs(math.fsum(values)) / 1e6 + 1e-6
            assert (max(sums) - min(sums)) / size <= most
            moved += len(set(sums)) > 1
    assert moved > 5
    # Each member may lose half a bit of the sum: one order drops them all.
    assert (last := 1.0 + 400 * 2**-53) - 1.0 > 2**-45
    assert last - 1.0 <= plans.rounding([1.0, *[2**-53] * 400]) < 2**-42


SUMS = [(1, 0.1 + 0.2 + 0.3), (2, 2.0), (3, None)]
SUMMED = (
    ["a", "member"],
    [(1, 0.1), (1, 0.2), (1, 0.3), (2, 0.5), (2, 1.5), (3, None)],
)


@pytest.mark.parametrize(
    "rows, words",
    (
        ([(3, None), (2, 2.0), (1, 0.3 + 0.2 + 0.1)], "same within rounding"),
        ([(1, 0.6), (2, 2.0)], "rows"),
        ([], "rows"),
        ([(1, 0.6), (2, 2.0), (3, None), (3, None)], "rows"),
        ([(1, 600.0), (2, 2000.0), (3, None)], "rows"),
        ([(1, 1.2), (2, 2.0), (3, None)], "rows"),
        ([(1, 0.6000000001), (2, 2.0), (3, None)], "rows"),
        ([(1, None), (2, 2.0), (3, None)], "rows"),
        ([(1, 0.6), (2, 2.0), (3, 0.0)], "rows"),
        ([(9, 0.6), (2, 2.0), (3, None)], "rows"),
        # The members of 2 add up exactly in every order.
        ([(1, 0.6), (2, math.nextafter(2.0, 3)), (3, None)], "rows"),
        ([(1, Decimal("0.6")), (2, 2.0), (3, None)], "rows"),
    ),
)
def test_a_sum_is_compared_within_the_rounding_of_its_own_class(rows, words) -> None:
    """A test of the sum keeps the same rows for every order: no sum of the
    drawn values, or of a tenth of them, is near the template's limit."""
    limit = Fraction(plans._TESTS["Float"].removeprefix("{} > "))
    assert (limit * 20).denominator > 1
    names = ("a", "v")
    assert SUMS[0][1] != 0.6
    assert _words(SUMS, rows, names, SUMMED, sums=(1,)) == words
    assert _words(SUMS, rows, names, SUMMED) == "rows"


def test_the_rounding_of_a_sum_hides_nothing_else() -> None:
    loose = (["member"], [(0.1,), (0.2,), (0.3,), (-0.6,)])
    names, near = ("v",), "same within rounding"
    held: dict = {"names": names, "members": loose, "sums": (0,)}
    # No order of members that round gives -0.0.
    assert _words([(0.0,)], [(1.1102230246251565e-16,)], **held) == near
    assert _words([(0.0,)], [(-0.0,)], **held) == "zero sign"
    # The sign of one class is named so beside another that rounds.
    split = (["a", "member"], [(1, -0.0), (2, 0.1), (2, 0.2), (2, 0.3)])
    signs = [(1, -0.0), (2, 0.6)], [(1, 0.0), (2, 0.6000000000000001)]
    assert _words(*signs, ("a", "v"), split, sums=(1,)) == "zero sign"
    # Two sums of one class, as of a UNION, and a column beside the sum.
    pair = [(0.6,), (0.1,)], [(0.1,), (0.6000000000000001,)]
    assert _words(*pair, **held) == near
    assert _words(pair[0], [(0.6,), (0.6,)], **held) == "rows"
    # As numbers: the text of one just below 0.5 comes after that of 0.3.
    assert _words([(0.3,), (0.5,)], [(0.3,), (0.49999999999999994,)], **held) == near
    beside = {**held, "names": ("v", "c")}
    assert _words([(0.6, 4)], [(0.6000000000000001, 4)], **beside) == near
    assert _words([(0.6, 4)], [(0.6000000000000001, 5)], **beside) == "rows"
    assert _words([(0.6, 0.6)], [(0.6, 0.6000000000000001)], **beside) == "rows"
    # A merged column beside it shows one zero.
    zeros = {**beside, "merged": (1,)}
    assert _words([(0.6, 0.0)], [(0.6000000000000001, 0.0)], **zeros) == near
    assert _words([(0.6, -0.0)], [(0.6000000000000001, 0.0)], **zeros) == "zero sign"


def test_sums_that_round_alike_may_change_places_in_their_order() -> None:
    one, two, tail = 0.6, 0.6000000000000001, [(3, 5.0), (4, None), (5, None)]
    added = [(a, m) for a in (1, 2) for m in (0.1, 0.2, 0.3)]
    members = (["a", "member"], [*added, *tail])
    held: dict = {"names": ("a", "v"), "members": members, "sums": (1,)}
    held |= {"ordered": True, "null_key": 1}
    rows = [(1, one), (2, two), *tail]
    near = "same within rounding"
    assert _words(rows, [(1, one), (2, one), *tail], **held) == near
    assert _words(rows, [(2, one), (1, two), *tail], **held) == near
    # A place that no rounding explains, and one that the tie of NULLs has.
    far = [(3, 5.0), (1, one), (2, one), *tail[1:]]
    assert _words(rows, far, **held) == "order"
    late = [(1, one), (2, one), (3, 5.0), (5, None), (4, None)]
    assert _words(rows, late, **held) == "order"
    # Not for the rounding of a third class.
    huge = [(6, 1e308), (6, -1e308), (6, 0.1), (6, 1e300)]
    beside = held | {"members": (["a", "member"], [(7, 3.0), *tail, *huge])}
    rows_of = [(7, 3.0), (3, 5.0), (6, 1e300)]
    assert _words(rows_of, [rows_of[i] for i in (1, 0, 2)], **beside) == "order"
    # By a key beside the sum, every place counts, that of a second key too.
    keyed = held | {"null_key": 0}
    assert _words(rows, [(2, one), (1, two), *tail], **keyed) == "order"
    keyed["names"] = ("a", "v", "c")
    tied = [(1, one, 1), (1, one, 2)], [(1, two, 2), (1, two, 1)]
    assert _words(*tied, **keyed) == "order"
    assert _words(tied[0], tied[1][::-1], **keyed) == near


def test_a_failure_is_left_to_the_order_where_the_order_decides_the_range() -> None:
    wide = (["member"], [(1e308,), (1e308,), (-1e308,)])
    kept = "left to the row order"
    assert _words("out of range", [(1e308,)], members=wide, sums=(0,)) == kept
    same = (["member"], [(1e308,), (1e308,)])
    words = _words("out of range", [(1e308,)], members=same, sums=(0,))
    assert words == "MySQL alone returns"
    assert _words("out of range", [(1e308,)], members=wide) == "MySQL alone returns"


def test_null_keeps_the_place_that_its_target_gives_it() -> None:
    last, first = [(1, 5), (2, None), (3, None)], [(2, None), (3, None), (1, 5)]
    assert _words(last, first, ordered=True, null_key=1) == ""
    assert _words(last, first, ordered=True) == "order"
    tied = [(3, None), (2, None), (1, 5)]
    assert _words(last, tied, ordered=True, null_key=1) == "order"


def test_failures_are_compared_by_kind() -> None:
    assert _words("out of range", "out of range") == ""
    assert _words("out of range", "division by zero") == "fails in another way"
    assert _words([(1,)], "out of range") == "MySQL alone fails"
    assert _words("out of range", [(1,)]) == "MySQL alone returns"
    assert _words([(1,)], "out of range", lazy=True) == "left to the plan"
    assert _words("division by zero", [(1,)], lazy=True) == "left to the plan"
    # No plan leaves the statement's own failure out.
    for own in ("error 1062", "error 1064", "a value that its type does not have"):
        assert _words([(1,)], own, lazy=True, sums=True) == "MySQL alone fails"
    assert _words([(1,)], "timeout") == "not judged: timeout"
    # Nor does a server without the disk or the memory say anything about it.
    assert _words([(1,)], "no room") == _words("no room", [(1,)])
    assert _words([(1,)], "no room") == "not judged: no room" in plans.UNJUDGED
    assert set(plans.UNJUDGED) < set(plans.ALIKE) and "same" not in plans.UNJUDGED


@pytest.mark.parametrize(
    ("code", "message", "kind"),
    (
        ("22012", "division by zero", "division by zero"),
        (1690, "DOUBLE value is out of range in '(`t`.`x` * 2)'", "out of range"),
        (
            1690,
            "BIGINT value is out of range in"
            " '(cast(9223372036854775807 as signed) + cast(1 as signed))'",
            "out of range",
        ),
        (1690, "... '(9223372036854775807 + 2)'", "division by zero"),
        (1690, "... '(9223372036854775807 + 4)'", "division by zero"),
        (1690, "... '(9223372036854775807 + 5)'", "division by zero"),
        (1690, "... '(9223372036854775807 + 6)'", "datetime out of range"),
        (1690, "... '(9223372036854775807 + 7)'", "datetime out of range"),
        (1690, "... '(9223372036854775807 + 8)'", "too long"),
        (
            1690,
            "BIGINT value is out of range in '(9223372036854775801 + ((to_days(...",
            "datetime out of range",
        ),
        (
            "22007",
            'invalid input syntax for type date: "Pietto Date out of range: ..."',
            "datetime out of range",
        ),
        (
            "22P02",
            'invalid input syntax for type bigint: "Pietto Timestamp out of range"',
            "datetime out of range",
        ),
        (
            "22P02",
            'invalid input syntax for type integer: "Pietto lpad result limit ..."',
            "too long",
        ),
        (
            "22P02",
            'invalid input syntax for type bigint: "Pietto Duration division by zero: ..."',
            "division by zero",
        ),
        (1690, "BIGINT UNSIGNED ... '(1 + ~(`t`.`n`))'", "division by zero"),
        (1690, "BIGINT UNSIGNED ... '(1 + <cache>(~(0)))'", "division by zero"),
        ("22007", 'invalid input syntax for type date: "x"', "error 22007"),
        (1690, "... '(9223372036854775807 + `d2`.`t`.`a`)'", "out of range"),
        (1690, "... '(9223372036854775807 + 25)'", "out of range"),
        # The guard passed, and the product round it left 64 bits.
        (
            1690,
            "BIGINT value is out of range in '((if((`t`.`b` = 0),"
            "(cast(9223372036854775807 as signed) + cast(5 as signed)),1)"
            " * (`t`.`a` DIV `t`.`b`)) * 2)'",
            "out of range",
        ),
        (1242, "Subquery returns more than 1 row", "more than one row"),
        (1064, "You have an error in your SQL syntax", "error 1064"),
    ),
)
def test_failure_kinds(code, message, kind) -> None:
    assert plans.failure(code, message) == kind


def test_the_steps_of_a_plan_are_read_without_names_and_costs() -> None:
    tree = """-> Remove duplicate t rows using temporary table (weedout)  (cost=4 rows=9)
    -> Inner hash join ((d1.t.x + 0e0) = `<subquery2>`.x)  (cost=4.75 rows=35)
        -> Filter: (o.v is not null)  (cost=0.75 rows=5)
            -> Index scan on o using PRIMARY  (cost=0.75 rows=5)
        -> Single-row index lookup on <subquery2> using <auto_distinct_key> (v=o.v)
            -> Aggregate using temporary table
        -> Batched key access semijoin
            -> Remove duplicates from input sorted on x  (cost=1.2 rows=2)
"""
    found = plans.steps(tree)
    assert found == {
        "Remove duplicate rows using temporary table (weedout)",
        "Inner hash join",
        "Filter",
        "Index scan",
        "Single-row index lookup on <subquery>",
        "Aggregate using temporary table",
        "Batched key access semijoin",
        "Remove duplicates from input sorted",
    }
    assert all(any(step in one for one in found) for step in plans.STEPS.values())


def test_shrinking_keeps_the_rows_and_values_that_show_it() -> None:
    t = tuple((i, i % 3, "x") for i in range(50))
    u = tuple((i, i, "y") for i in range(20))

    def shows(t, u) -> bool:
        return any(a[0] == 41 and b[1] == 7 for a in t for b in u)

    small = plans.shrunk((t, u), [1, 2], shows, lambda: False)
    assert small == (((41, 2, None),), ((7, 7, None),))
    assert plans.shrunk((t, u), [1, 2], shows, lambda: True) == (t, u)


# ---- prepare, a hold of replaced engines, and the report ----

PLAN = """
from _pietto_harness_generated_forms_plan import Plan
PLAN = Plan(form="an Int field", expression="{a}", type="Int", clauses=("select", "group by"))
"""


@pytest.fixture
def prepared(tmp_path):
    (tmp_path / "plan.py").write_text(PLAN)
    directory = tmp_path / "held"
    report = plans.prepare([tmp_path / "plan.py"], directory)
    assert report["plans"][0]["digest"] == plans.digest(
        plans.load(tmp_path / "plan.py")
    )
    return directory


def test_a_changed_plan_is_not_run_and_the_report_says_so(prepared, tmp_path) -> None:
    text, good = plans.summary(prepared)
    assert "CHANGED" not in text and "settings not run: default" in text and not good
    report, _, statements = plans.opened(prepared)
    assert report["status"] == "PREPARED" and len(statements) > 10
    sent = prepared / "statements.json"
    kept = sent.read_text()
    sent.write_text(kept.replace("SELECT", "SELECT ", 1))
    with pytest.raises(ValueError, match="the statements changed"):
        plans.opened(prepared)
    sent.write_text(kept)
    (tmp_path / "plan.py").write_text(PLAN.replace('"group by"', ""))
    with pytest.raises(ValueError, match="changed after its digest was fixed"):
        plans.opened(prepared)
    text, good = plans.summary(prepared)
    assert "THE PLAN CHANGED AFTER ITS DIGEST WAS FIXED" in text and not good


OWN = """
from _pietto_harness_generated_forms_plan import Plan, Program
def pair(postgres, mysql):
    return (("postgres", postgres), ("mysql", mysql))
PLAN = Plan(form="own", programs=({programs},))
"""


def _prepared(tmp_path, *programs: str):
    tmp_path.mkdir(exist_ok=True)
    (tmp_path / "own.py").write_text(OWN.format(programs=", ".join(programs)))
    plans.prepare([tmp_path / "own.py"], tmp_path / "own")
    return tmp_path / "own"


def test_prepare_counts_the_refusals_and_fails_with_nothing_left(
    tmp_path, capsys
) -> None:
    """MySQL refuses a GROUPS frame with an offset at every clause."""
    frame = "groups between 1 preceding and current row"
    text = PLAN.replace("{a}", f"sum({{x}}) window(order by {{id}} {frame})")
    text = text.replace('type="Int"', 'kind="window"').replace('"group by"', '"limit"')
    (tmp_path / "plan.py").write_text(text)
    arguments = ["prepare", str(tmp_path / "plan.py"), "--directory"]
    assert plans.main([*arguments, str(tmp_path / "none")]) == 1
    shown = capsys.readouterr().out
    held = plans.programs(plans.load(tmp_path / "plan.py"))
    count = 2 * len(held)
    assert f": {count} statements, postgres refuses " in shown
    assert f", mysql refuses {count}; NOTHING IS LEFT TO COMPARE" in shown
    (tmp_path / "plan.py").write_text(PLAN)
    assert plans.main([*arguments, str(tmp_path / "some")]) == 0
    assert "NOTHING IS LEFT" not in capsys.readouterr().out
    with pytest.raises(SystemExit):
        plans.main(["prepare", "--directory", str(tmp_path / "other")])


class _Readers:
    """The reader processes of a hold, in this process."""

    def __init__(self, count: int) -> None:
        assert count == diff.SESSIONS

    def __enter__(self):
        return self

    def __exit__(self, *_) -> None:
        pass

    def map(self, call, jobs, end) -> list:
        results = []
        for job in jobs:
            if diff.time.monotonic() > end:
                raise TimeoutError
            results.append(call(job))
        return results


def _session(target: str, setting: str = "", manager: bool = False) -> str:
    diff._SESSION["cost"] = 0
    return setting


@pytest.fixture
def engines(monkeypatch):
    """Both engines replaced: they hold the tables a hold writes, answer every
    statement with ``t``'s first rows, and MySQL with one row less where the
    test says so, or with the failure that ``fails`` gives. ``asked`` lists
    MySQL's statements by setting."""
    held = {}
    state = SimpleNamespace(asked=[], held=held, wrong=lambda sql: False)
    state.fails = lambda target, sql, data: None

    @contextmanager
    def owned(directory, work, report, prepare):
        resource = SimpleNamespace(port=0, ca_path="", _passwords=())
        try:
            yield dict.fromkeys(diff.TARGETS, resource), {}
        finally:
            diff._write(report, directory)

    def tables(fields, data, target, index) -> list[str]:
        held[target, str(index)] = data
        return []

    def asked(target, connection, sql, known=(), most=0) -> dict:
        index = sql.replace('"', "").replace("`", "").split("FROM d")[1].split(".")[0]
        if sql.startswith("EXPLAIN"):
            return {"rows": [["-> Table scan on t  (cost=1 rows=1)"]]}
        data = held[target, index]
        if sql.startswith("SELECT * FROM"):
            return {"rows": data.u if sql.endswith(".u") else data.t}
        rows = [row[:2] for row in data.t[:9]]
        if state.fails(target, sql, data):
            return {"fails": state.fails(target, sql, data)}
        if target == "mysql":
            state.asked.append((connection, sql))
            if rows and state.wrong(sql):
                key, few = diff._hash(rows[1:]), {"warnings": [1292]}
                return few | {"key": key} | ({} if key in known else {"rows": rows[1:]})
        key = diff._hash(rows)
        names = ["id", "a"] if rows else []  # as psycopg streams an empty result
        return {"key": key} | ({} if key in known else {"rows": rows, "names": names})

    monkeypatch.setattr(diff, "_engines", owned)
    monkeypatch.setattr(diff, "_held", tables)
    monkeypatch.setattr(diff, "_asked", asked)
    monkeypatch.setattr(diff, "_run", lambda connection, statements: None)
    monkeypatch.setattr(diff, "_status", lambda connection, setting: 0)
    monkeypatch.setattr(diff, "_set", lambda resource, setting: None)
    monkeypatch.setattr(diff, "_session", _session)
    monkeypatch.setattr(diff, "_Readers", _Readers)
    return state


def test_a_hold_counts_and_shrinks_each_kind_of_difference(prepared, engines) -> None:
    engines.wrong = lambda sql: "GROUP BY" in sql
    report = diff.hold(prepared)
    assert report["status"] == "COMPLETE"
    (record,) = report["plans"]
    assert record["done"] == list(plans.SETTINGS)
    ran = {setting for setting, _ in engines.asked}
    assert ran == set(plans.SETTINGS)  # each statement fixes the switches of PINS
    outcomes = Counter()
    for clause, _, _, _, outcome, count in record["cells"]:
        outcomes[clause, outcome] += count
    assert outcomes["select", "same"] > 1000 and outcomes["select", "rows"] == 0
    assert outcomes["group by", "rows"] == len(record["differences"]) > 1000
    assert outcomes["group by", "warning 1292"] == outcomes["group by", "rows"]
    # A wrong result that an earlier setting gave too is wrong again.
    judged = [sum(c[5] for c in record["cells"] if c[3] == name) for name in ran]
    found = Counter(found[3] for found in record["differences"])
    assert set(found) == ran and min(found.values()) * 4 > min(judged)
    assert outcomes["group by", "same"] == sum(
        c[5] for c in record["cells"] if c[0] == "group by" and c[4] == "same"
    )
    examples = record["examples"]  # the plainest first, one for each neighbour
    assert {(e["clause"], e["words"], e["again"]) for e in examples} == {
        ("group by", "rows", True)
    }
    differ = {tuple(c[:3]) for c in record["cells"] if c[4] == "rows"}
    assert sorted(differ) == sorted(
        (e["clause"], e["beside"], e["mode"]) for e in examples
    )
    example = examples[0]
    assert example["setting"] == "default" and example["beside"] == ""
    assert len(example["t"]) == 1 and example["u"] == []
    text, good = plans.summary(prepared)
    assert not good
    assert "query q:" in text and "mysql gives no rows" in text
    assert "no example:" not in text and "DID NOT SHOW AGAIN" not in text
    for line in (
        "big_tables: Created_tmp_disk_tables is 0 in all of ",
        "small buffers: Sort_merge_passes is 0 in all of ",
        "semijoin by loosescan: no plan had the step",
        "the one-row tables beside a neighbour, or under another setting than default",
        "never written beside aggregates: select",
        "never written by the template: recursive relations",
    ):
        assert line in text, line


def test_a_hold_keeps_tables_that_differ_in_the_sign_of_a_zero(
    tmp_path, engines
) -> None:
    text = PLAN.replace("{a}", "{x}").replace('"Int"', '"Float"')
    (tmp_path / "plan.py").write_text(text)
    plans.prepare([tmp_path / "plan.py"], tmp_path / "held")
    assert diff.hold(tmp_path / "held")["status"] == "COMPLETE"
    x = [name for name, _, _ in plans.FIELDS].index("x")
    rows = [str(data.t[0][x]) for data in engines.held.values() if data.values]
    assert rows.count("0.0") == rows.count("-0.0") == 2  # one table on each target


def test_a_table_that_the_server_holds_otherwise_ends_the_hold(monkeypatch) -> None:
    plan = Plan(form="none", fields=(("id", "Int64", False), ("x", "Float", True)))
    data = Data("two", t=((1, -0.0),), u=((1, None),))
    held = {"t": [[1, -0.0]], "u": [[1, None]]}
    monkeypatch.setitem(diff._HOLD, "data", [(plan.fields, data)])
    monkeypatch.setattr(diff, "_session", MagicMock())
    monkeypatch.setattr(diff, "_run", MagicMock())
    monkeypatch.setattr(
        diff,
        "_asked",
        lambda target, at, sql, most: {"rows": held[sql.split()[3][3:]][: most + 1]},
    )
    diff._load(("mysql", 0))
    held["t"] = [[1, 0.0]]
    with pytest.raises(ValueError, match="mysql does not hold the rows of two.t"):
        diff._load(("mysql", 0))
    held["t"] = [[key, 0.5] for key in range(plans.MAX_ROWS + 9)]  # read back whole
    many = replace(data, t=tuple(map(tuple, held["t"])))
    monkeypatch.setitem(diff._HOLD, "data", [(plan.fields, many)])
    diff._load(("mysql", 0))
    held["t"].reverse()  # a plan may give its rows in any order
    diff._load(("mysql", 0))


def test_the_examples_go_on_and_the_report_names_the_missing(
    prepared, engines, monkeypatch
) -> None:
    engines.wrong = lambda sql: "GROUP BY" in sql
    made = diff._example
    with monkeypatch.context() as patched:  # the time ends with the first example

        def clock() -> float:
            return 1e6 * bool(engines.made)

        def example(*arguments):
            engines.made.append(arguments)
            return made(*arguments) | {"again": False}

        engines.made = []
        patched.setattr(diff, "time", SimpleNamespace(monotonic=clock))
        patched.setattr(diff, "_example", example)
        (record,) = diff.hold(prepared)["plans"]
    assert len(record["examples"]) == 1
    text, _ = plans.summary(prepared)
    assert "IT DID NOT SHOW AGAIN ON THESE ROWS ALONE" in text
    assert "-- no example: rows: group by beside WHERE, project, " in text
    diff.hold(prepared)
    assert "-- no example" not in plans.summary(prepared)[0]


def test_the_examples_end_in_time_and_each_plan_s_are_kept(
    tmp_path, engines, monkeypatch
) -> None:
    for name in ("one", "two"):
        (tmp_path / f"{name}.py").write_text(PLAN.replace("an Int field", name))
    held, over = tmp_path / "held", []
    plans.prepare([tmp_path / "one.py", tmp_path / "two.py"], held)

    def examples(record, statements, resource, end) -> None:
        kept = json.loads((held / "report.json").read_text())["plans"]
        assert [one["examples"] for one in kept] == [["shown"]] * len(over) + [[]] * (
            2 - len(over)
        )
        over.append(end - time.monotonic())
        record["examples"].append("shown")

    monkeypatch.setattr(diff, "_examples", examples)
    diff.hold(held)
    kept = json.loads((held / "report.json").read_text())["plans"]
    assert [one["examples"] for one in kept] == [["shown"], ["shown"]]
    # Half of the time for the first plan, and what is left for the last.
    assert 0 < over[0] <= diff._EXAMPLES / 2 < over[1] <= diff._EXAMPLES < 180


def test_only_a_judged_plan_without_a_difference_ends_well(
    prepared, engines, capsys
) -> None:
    run = ["run", "--directory", str(prepared)]
    assert plans.main(run) == 0
    assert "differences: 0" in capsys.readouterr().out
    assert plans.main(["report", "--directory", str(prepared)]) == 0


def test_a_difference_ends_a_run_with_status_1(prepared, engines) -> None:
    engines.wrong = lambda sql: "GROUP BY" in sql
    assert plans.main(["run", "--directory", str(prepared)]) == 1


def test_a_clause_that_never_ends_is_named_and_no_good_result(
    prepared, engines, capsys
) -> None:
    def fails(target, sql, data):
        slow = target == "mysql" and "GROUP BY" in sql and data.t
        return "timeout" if slow else None

    engines.fails = fails
    assert plans.main(["run", "--directory", str(prepared)]) == 1
    text = capsys.readouterr().out
    assert "differences: 0" in text and "status COMPLETE" in text
    assert "NOTHING WAS JUDGED: group by, project; group by, single file; " in text
    assert "not judged: timeout, setting default: group by, project " in text


def test_a_clause_where_both_engines_always_fail_is_named(prepared, engines) -> None:
    engines.fails = lambda target, sql, data: "out of range" * ("GROUP BY" in sql)
    diff.hold(prepared)
    text, good = plans.summary(prepared)
    assert "both engines always fail: group by, project\n" in text and good
    assert "always fail: select" not in text


def test_a_timeout_over_many_rows_alone_is_named(prepared, engines) -> None:
    engines.fails = lambda target, sql, data: (
        "timeout" if target == "mysql" and len(data.t) > 1000 else None
    )
    diff.hold(prepared)
    text, good = plans.summary(prepared)
    assert good and "NOTHING WAS JUDGED" not in text
    assert "not judged: timeout, setting big_tables: " in text


def test_what_postgresql_does_not_finish_is_not_judged(
    prepared, engines, monkeypatch
) -> None:
    engines.fails = lambda target, sql, data: (
        "timeout" if target == "postgres" and len(data.t) > 1000 else None
    )
    (record,) = diff.hold(prepared)["plans"]
    assert {why for *_, why in record["not judged"]} == {"timeout"}
    assert "PostgreSQL, timeout: select, project, spill" in plans.summary(prepared)[0]
    assert not any("timeout" in cell[4] for cell in record["cells"])
    engines.fails = lambda target, sql, data: None
    monkeypatch.setattr(plans, "MAX_ROWS", 8)
    held = plans.load(prepared.parent / "plan.py")
    program = plans.programs(held)[0]
    sql = {"postgres": 'SELECT 1 FROM "app"."t"', "mysql": "SELECT 1 FROM `app`.`t`"}
    diff._HOLD["statements"] = [(program, sql)]
    index = [data.name for _, data in diff._HOLD["data"]].index("spill")
    assert diff._reference((0, [index])) == [{"fails": "more rows than are read"}]
    # It failed at first for a value that no result needs, and its next plan leaves
    # that value out; or MySQL fails after the rows that are read. A cut answer
    # beside a failure says nothing.
    engines.wrong = lambda sql: True
    job = "default", 0, [(index, {"fails": "division by zero"})]
    assert diff._observed(job)[1] == [("left to the plan", None, "")]
    engines.wrong = lambda sql: False
    engines.fails = lambda target, sql, data: (
        "division by zero" if target == "postgres" else None
    )
    assert diff._observed(job)[1] == [("left to the plan", None, "division by zero")]
    monkeypatch.setattr(plans, "MAX_ROWS", 5_000)
    returns = "MySQL alone returns", None, "division by zero"
    assert diff._observed(job)[1] == [returns]
    # That next plan gives what MySQL gives, whose rows no later setting reads again.
    engines.fails = lambda target, sql, data: None
    ((words, key, _),) = diff._observed(job)[1]
    assert words == "same" and key
    known = {"fails": "division by zero", "known": {key}}
    assert diff._observed(("MEMORY", 0, [(index, known)]))[1] == [("same", key, "")]


def test_a_column_that_a_program_does_not_have_leaves_that_program_unjudged(
    tmp_path, engines
) -> None:
    """The comparison ended the hold for all its plans, and named neither."""
    engines.wrong = lambda sql: "0" in sql
    same, wrong = "SELECT 1 FROM `app`.`t`", "SELECT 0 FROM `app`.`t`"
    own = ROWS.format(name="own", mysql=same)[:-1] + ", sums=(1,))"
    past = ROWS.format(name="past", mysql=wrong)[:-1] + ", sums=(2,))"
    directory = _prepared(tmp_path, own, past)
    (record,) = diff.hold(directory)["plans"]
    assert {cell[4] for cell in record["cells"]} == {"same"}
    text, good = plans.summary(directory)
    fewer = "PostgreSQL, fewer columns than `sums` names: "
    assert fewer + "past, " in text and fewer + "own" not in text
    assert "NOTHING WAS JUDGED: past" in text and not good


def test_plans_that_share_a_table_keep_their_own_names_for_it(
    tmp_path, engines
) -> None:
    """The hold loads such a table once. Every plan reported it by the first one's
    name, and an example that was asked again read another table."""
    engines.wrong = lambda sql: "0" in sql
    own = ROWS.format(name="own", mysql="SELECT 0 FROM `app`.`t`")
    for name in ("mine", "theirs"):
        rows = f'data=(Data("{name}", ((1, *[None] * 12),), ()),), programs='
        text = OWN.format(programs=own).replace("programs=", rows, 1)
        text = text.replace("import Plan", "import Data, Plan")
        (tmp_path / f"{name}.py").write_text(text)
    files = [tmp_path / "mine.py", tmp_path / "theirs.py"]
    plans.prepare(files, tmp_path / "held")
    mine, theirs = diff.hold(tmp_path / "held")["plans"]
    names = [{found[2] for found in one["differences"]} for one in (mine, theirs)]
    assert names[0] - names[1] == {"mine"} and names[1] - names[0] == {"theirs"}
    assert [one["examples"][0]["data"] for one in (mine, theirs)] == ["mine", "theirs"]


def test_a_table_of_values_does_not_stand_for_a_table_of_plans(
    tmp_path, engines
) -> None:
    """Two plans have the same rows: for one they are values, which two settings
    judge, for the other a table like any, which every setting judges."""
    engines.wrong = lambda sql: "0" in sql
    own = ROWS.format(name="own", mysql="SELECT 0 FROM `app`.`t`")
    for name, values in (("mine", True), ("theirs", False)):
        rows = f'data=(Data("{name}", ((7, *[None] * 12),), (), values={values}),)'
        text = OWN.format(programs=own).replace("programs=", f"{rows}, programs=", 1)
        text = text.replace("import Plan", "import Data, Plan")
        (tmp_path / f"{name}.py").write_text(text)
    files = [tmp_path / "mine.py", tmp_path / "theirs.py"]
    plans.prepare(files, tmp_path / "held")
    mine, theirs = (
        {found[3] for found in one["differences"] if found[2] == name}
        for one, name in zip(diff.hold(tmp_path / "held")["plans"], ("mine", "theirs"))
    )
    assert mine == set(plans.VALUE_SETTINGS) < theirs


def test_a_program_whose_merged_columns_are_more_than_it_has_is_judged(
    tmp_path, engines
) -> None:
    """A plan of many programs names them once, as `merged=range(14)`; 967 such
    statements stood without a judged cell for it."""
    engines.wrong = lambda sql: "0" in sql
    wrong = "SELECT 0 FROM `app`.`t`"
    own = ROWS.format(name="own", mysql=wrong)[:-1] + ", merged=tuple(range(14)))"
    (record,) = diff.hold(_prepared(tmp_path, own))["plans"]
    assert record["not judged"] == [] and record["judged"] == [0]
    assert {found[4] for found in record["differences"]} == {"rows"}
    assert _words([(-0.0,)], [(0.0,)], merged=(0, 5)) == "zero sign"


def test_a_difference_keeps_the_failure_and_a_full_server_makes_none(
    tmp_path, engines
) -> None:
    own = ROWS.format(name="own", mysql="SELECT 1 FROM `app`.`t`")
    own = own.replace("lazy=True", "")
    for mine, code, words in (
        ("mysql", 1038, "MySQL alone fails"),
        ("postgres", "22012", "MySQL alone returns"),
        ("mysql", 1114, "not judged: no room"),
        ("mysql", 1030, "not judged: no room"),
        ("mysql", 1021, "not judged: no room"),
        ("postgres", "53100", None),
        ("postgres", "53200", None),
    ):
        failed = plans.failure(code, "")
        engines.fails = lambda target, sql, data: (
            failed if (target, len(data.t) > 1000) == (mine, True) else None
        )
        (place := tmp_path / str(code)).mkdir()
        (record,) = diff.hold(_prepared(place, own))["plans"]
        told = {cell[4] for cell in record["cells"]} - {"same", "warning 1292"}
        assert told == ({words} if words else set()), code
        found = {(found[4], found[5]) for found in record["differences"]}
        assert found == (set() if "no room" in failed else {(words, failed)})
        assert {why for *_, why in record["not judged"]} == (
            set() if words else {"no room"}
        )


def test_a_plan_without_a_judged_cell_is_no_good_result(tmp_path, engines) -> None:
    """Alone it ended with a traceback, and beside another plan well."""
    directory = _prepared(tmp_path, 'Program("own", sql=pair("SELECT 1", "SELECT 1"))')
    sent = json.loads((directory / "statements.json").read_text())
    sent[0][3]["mysql"] = {"refused": ["no"]}
    text = json.dumps(sent)
    (directory / "statements.json").write_text(text)
    report = json.loads((directory / "report.json").read_text())
    report["statements"] = hashlib.sha256(text.encode()).hexdigest()
    (directory / "report.json").write_text(json.dumps(report))
    assert diff.hold(directory)["status"] == "COMPLETE"
    text, good = plans.summary(directory)
    assert "NO CELL OF THE PLAN WAS JUDGED" in text and not good
    assert "SQL, mysql refuses (no): own" in text


ROWS = 'Program({name!r}, sql=pair(\'SELECT 1 FROM "app"."t"\', {mysql!r}), lazy=True)'


def test_a_statement_that_mysql_cannot_run_is_a_difference_in_a_lazy_clause(
    tmp_path, engines
) -> None:
    mysql = "SELECT 1 FROM `app`.`t`"
    directory = _prepared(tmp_path, ROWS.format(name="in, inner side", mysql=mysql))
    outcome = SimpleNamespace(words="error 1064")
    engines.fails = lambda target, sql, data: (
        outcome.words if target == "mysql" else None
    )
    (record,) = diff.hold(directory)["plans"]
    assert {cell[4] for cell in record["cells"]} == {"MySQL alone fails"}
    text, good = plans.summary(directory)
    assert not good and "mysql gives error 1064" in text
    outcome.words = "division by zero"
    directory = _prepared(tmp_path / "x", ROWS.format(name="in", mysql=mysql))
    (record,) = diff.hold(directory)["plans"]
    assert record["differences"] == []
    text, good = plans.summary(directory)
    assert "left to the plan, setting default: in, SQL " in text
    assert "NOTHING WAS JUDGED: in, SQL" in text and not good


def test_a_setting_names_the_statements_that_it_leaves_out(tmp_path, engines) -> None:
    hint = f"SELECT /*+ SET_VAR(optimizer_switch='{plans.PINS}') */ 1 FROM `app`.`t`"
    directory = _prepared(
        tmp_path,
        ROWS.format(name="with", mysql=hint),
        ROWS.format(name="without", mysql="SELECT 1 FROM `app`.`t`"),
    )
    diff.hold(directory)
    left = "firstmatch=off, a switch that the statement does not fix: "
    assert f"{left}without, SQL\n" in plans.summary(directory)[0]
    alone = ROWS.format(name="without", mysql="SELECT 1 FROM `app`.`t`")
    directory = _prepared(tmp_path / "alone", alone)
    diff.hold(directory)
    assert f"{left}every statement\n" in plans.summary(directory)[0]


def test_a_wrong_zero_sign_shows_beside_programs_with_other_zeros(
    tmp_path, engines, monkeypatch
) -> None:
    """GROUP BY that shows ``x`` as it is: a merged column is wrong even where both
    targets show one zero, and no other program is."""
    x, y = plan_index("x"), plan_index("y")
    asked = diff._asked

    def zeros(target, connection, sql, known=(), most=0):
        if "SHOWN" not in sql or sql.startswith("EXPLAIN"):
            return asked(target, connection, sql, known, most)
        held = engines.held[target, sql.replace('"', "`").split("`d")[1].split("`")[0]]
        rows = [(row[x],) for row in held.t if row[x] == 0][:1]
        return {"key": diff._hash(rows), "rows": rows, "names": ["x"]}

    monkeypatch.setattr(diff, "_asked", zeros)
    shown = 'SELECT SHOWN x FROM "app"."t"'
    own = f"sql=pair({shown!r}, {shown.replace(chr(34), '`')!r})"
    directory = _prepared(
        tmp_path,
        f"Program('merged', merged=(0,), {own})",
        f"Program('as stored', {own})",
        ROWS.format(name="other zeros", mysql="SELECT y FROM `app`.`t`"),
    )
    (record,) = diff.hold(directory)["plans"]
    held = {each.name: each for each in plans.data(plans.load(tmp_path / "own.py"))}
    assert _signs([row[y] for row in held["zeros"].t]) == {-1, 1}
    found = {(found[0], found[2], found[4]) for found in record["differences"]}
    assert (0, "negative zeros", "zero sign") in found
    assert {(number, words) for number, _, words in found} == {(0, "zero sign")}


def test_a_sum_that_rounds_is_judged_and_a_lost_group_is_a_difference(
    tmp_path, engines, monkeypatch
) -> None:
    asked, last = diff._asked, [(1, 0.3 + 0.2 + 0.1), (2, 2.0), (3, None)]
    answers = {"MEMBERS": SUMMED[1], "LOST": last[:2], "ADDED": last}

    def summed(target, connection, sql, known=(), most=0):
        if "SHOWN" not in sql or sql.startswith("EXPLAIN"):
            return asked(target, connection, sql, known, most)
        (rows,) = [rows for word, rows in answers.items() if word in sql] or [SUMS]
        names = SUMMED[0] if "MEMBERS" in sql else ["a", "v"]
        return {"key": diff._hash(rows), "rows": rows, "names": names}

    monkeypatch.setattr(diff, "_asked", summed)
    one = 'SELECT {} SHOWN 1 FROM "app"."t"'
    own = f"sums=(1,), members={one.format('MEMBERS')!r}, sql=pair({one.format('')!r}, "
    runs = {
        word: _prepared(
            tmp_path / word,
            f"Program('own', {own}{one.format(word).replace(chr(34), '`')!r}))",
        )
        for word in ("ADDED", "LOST")
    }
    (record,) = diff.hold(runs["ADDED"])["plans"]
    assert {cell[4] for cell in record["cells"]} == {"same within rounding"}
    text, good = plans.summary(runs["ADDED"])
    assert good and '{"same within rounding": ' in text
    (record,) = diff.hold(runs["LOST"])["plans"]
    assert {cell[4] for cell in record["cells"]} == {"rows"}
    assert not plans.summary(runs["LOST"])[1]


def test_the_report_names_a_form_that_has_no_class(tmp_path) -> None:
    line = "  no class for a form that computes with a min, max, sum or avg of Floats"
    for expression, kind, named in (
        ("max({x}) * 2.0", "Float", True),
        ("coalesce(sum({x}), 1.0)", "Float", True),
        ("coalesce(sum({n} * 0.1), 0.0)", "Float", True),
        ("max({x}) - min({y})", "Float", True),
        ("max({x})", "Float", False),
        ("max({n}) * 2", "Int", False),
    ):
        text = PLAN.replace("{a}", expression)
        text = text.replace('type="Int"', f'type="{kind}", kind="aggregate"')
        text = text.replace('"select", "group by"', '"grouped",')
        name = str(len(list(tmp_path.iterdir())))
        (tmp_path / f"{name}.py").write_text(text)
        plans.prepare([tmp_path / f"{name}.py"], tmp_path / name)
        assert (line in plans.summary(tmp_path / name)[0]) == named, expression


def test_the_report_names_a_cleanup_that_failed(prepared, engines) -> None:
    diff.hold(prepared)
    assert "cleanup" not in plans.summary(prepared)[0]
    report = json.loads((prepared / "report.json").read_text())
    slow = "failed, container.stop TimeoutExpired"
    report |= {"status": "FAILED", "cleanup": {"mysql": slow, "postgres": "success"}}
    (prepared / "report.json").write_text(json.dumps(report))
    text, good = plans.summary(prepared)
    assert "  the cleanup of mysql: failed, container.stop TimeoutExpired\n" in text
    assert "cleanup of postgres" not in text and not good


def test_a_hold_that_its_time_ends_is_continued(prepared, engines, monkeypatch) -> None:
    first = diff.hold(prepared, seconds=0)
    assert first["status"] == "PARTIAL" and first["plans"][0]["done"] == []
    assert engines.asked == []
    assert "settings not run: default" in plans.summary(prepared)[0]
    with monkeypatch.context() as patched:  # the time ends in the second setting

        def clock() -> float:
            return 1e6 * (bool(engines.asked) and engines.asked[-1][0] == "MEMORY")

        patched.setattr(diff, "time", SimpleNamespace(monotonic=clock))
        (record,) = diff.hold(prepared)["plans"]
        assert plans.main(["report", "--directory", str(prepared)]) == 1
    text, good = plans.summary(prepared)  # the first setting was judged and clean
    assert "status PARTIAL" in text and "differences: 0" in text and not good
    assert record["done"] == ["default"]
    assert {cell[3] for cell in record["cells"]} == {"default"}
    engines.asked.clear()
    report = diff.hold(prepared)
    assert "default" not in {setting for setting, _ in engines.asked}
    assert report["status"] == "COMPLETE" and len(report["holds"]) == 3
    text, good = plans.summary(prepared)
    assert "differences: 0" in text and good


def test_a_session_holds_the_values_of_its_setting(monkeypatch) -> None:
    held = {"optimizer_switch": "mrr=on,semijoin=off", "big_tables": "1"}
    settings = {
        "one": {"optimizer_switch": "semijoin=off", "big_tables": "ON"},
        "other": {"optimizer_switch": "semijoin=off,mrr=off"},
    }
    monkeypatch.setattr(diff, "_SESSION", {})
    monkeypatch.setitem(diff._HOLD, "settings", settings)
    monkeypatch.setitem(diff._HOLD, "fixed", [])
    monkeypatch.setattr(diff, "_open", lambda target, manager: MagicMock())
    monkeypatch.setattr(
        diff,
        "_asked",
        lambda target, connection, sql: {"rows": [[held[sql.split("@@")[1]]]]},
    )
    first = diff._session("mysql", "one")
    assert diff._session("mysql", "one") is first
    with pytest.raises(diff._NotHeld, match="other: optimizer_switch is mrr=on"):
        diff._session("mysql", "other")
    first.close.assert_called_once()


def test_a_statement_keeps_the_switches_that_it_fixes_in_each_session(
    monkeypatch,
) -> None:
    """MySQL's default for hashed sets is on: the statement's own value has to
    count in the session, or the hold would judge other statements."""
    hint = mysql_hint(sets=True)
    assert plans.fixed(f"SELECT {hint} 1") == f"{plans.PINS},hash_set_operations=off"
    server = SimpleNamespace(reads_hints=True)

    def asked(target, connection, sql) -> dict:
        own = plans.fixed(sql) if server.reads_hints else ""
        return {"rows": [[own or f"{plans.PINS},hash_set_operations=on"]]}

    monkeypatch.setattr(diff, "_SESSION", {})
    monkeypatch.setitem(diff._HOLD, "settings", {"default": {}, "again": {}})
    monkeypatch.setitem(diff._HOLD, "fixed", [plans.PINS, plans.fixed(hint)])
    monkeypatch.setattr(diff, "_open", lambda target, manager: MagicMock())
    monkeypatch.setattr(diff, "_asked", asked)
    diff._session("mysql", "default")
    server.reads_hints = False
    with pytest.raises(diff._NotHeld, match="again: with .*=off a statement has"):
        diff._session("mysql", "again")


def test_a_setting_begins_at_the_defaults_of_the_others(monkeypatch) -> None:
    server = {"big_tables": "OFF", "optimizer_switch": "", "tmp_table_size": "16M"}
    held = dict(server)

    def manager(resource, sql: str) -> None:
        name, value = sql.removeprefix("SET GLOBAL ").split(" = ")
        held[name] = server[name] if value == "DEFAULT" else value.strip("'")

    monkeypatch.setattr("_pietto_execution_source_assurance_probe.manager", manager)
    settings = {
        "one": {"big_tables": "ON", "optimizer_switch": "mrr=off"},
        "other": {"optimizer_switch": "semijoin=off"},
    }
    monkeypatch.setitem(diff._HOLD, "settings", settings)
    for name in ("one", "other", "one"):
        diff._set(None, name)
        assert held == server | settings[name], name


def test_the_members_of_a_class_are_read_whole(monkeypatch) -> None:
    """Or the sums of a large class would be those of a part."""

    def asked(target, connection, sql, known=(), most=plans.MAX_ROWS) -> dict:
        return {"rows": [(1.0,)] * min(9000, most + 1), "names": ["member"]}

    monkeypatch.setattr(diff, "_asked", asked)
    monkeypatch.setattr(diff, "_session", _session)
    program = Program("own", sums=(0,))
    one = diff._postgres(program, {"postgres": "", "members": ""}, 0, ())
    assert len(one["members"]["rows"]) == 9000


def test_the_question_for_the_status_is_no_table_on_disk(monkeypatch) -> None:
    """SHOW STATUS may write one itself, which says nothing of the statement."""
    server = SimpleNamespace(count=0, writes=0)

    def asked(target, connection, sql, known=()) -> dict:
        if sql.startswith("SHOW"):
            server.count += 1
            return {"rows": [["Created_tmp_disk_tables", str(server.count)]]}
        if sql.startswith("SELECT @@"):
            return {"rows": [["1"]]}
        server.count += server.writes
        return {"key": b"", "rows": [(1,)]}

    monkeypatch.setattr(diff, "_SESSION", {})
    monkeypatch.setattr(diff, "_open", lambda target, manager: MagicMock())
    monkeypatch.setattr(diff, "_asked", asked)
    data = Data("many", ((1,),) * 1000, ())
    sql = {"mysql": "SELECT 1"}
    for name, value in (
        ("data", [((), data)]),
        ("statements", [(Program("own"), sql)]),
        ("settings", {"big_tables": {"big_tables": "ON"}}),
        ("fixed", []),
    ):
        monkeypatch.setitem(diff._HOLD, name, value)
    key = {"key": diff._hash([("1",)])}
    for server.writes, wrote in ((0, [0, 1]), (1, [1, 1])):
        *_, seen = diff._observed(("big_tables", 0, [(0, key)]))
        assert seen == wrote


def test_a_question_about_the_session_is_asked_again(monkeypatch) -> None:
    """A server that is full for a moment fails even these reads."""
    late = {"fails": "too long"}
    answers = [
        late,
        {"rows": [["Created_tmp_disk_tables", "7"]]},
        late,
        {"rows": ["1"]},
    ]
    monkeypatch.setattr(diff, "_asked", lambda *_: answers.pop(0))
    monkeypatch.setattr(diff.time, "sleep", lambda _: None)
    assert diff._status(None, "big_tables") == 7
    monkeypatch.setattr(diff, "_SESSION", {})
    monkeypatch.setitem(diff._HOLD, "settings", {"one": {"big_tables": "ON"}})
    monkeypatch.setitem(diff._HOLD, "fixed", [])
    monkeypatch.setattr(diff, "_open", lambda target, manager: MagicMock())
    diff._session("mysql", "one")
    assert not answers
    monkeypatch.setattr(diff, "_asked", lambda *_: {"fails": "timeout"})
    with pytest.raises(ValueError, match="not answer SHOW .*tmp_disk_tables': timeout"):
        diff._status(None, "big_tables")


def test_a_setting_that_the_server_does_not_hold_is_not_counted(
    prepared, engines, monkeypatch
) -> None:
    def session(target, setting="", manager=False):
        if setting == "MEMORY":
            raise diff._NotHeld("MEMORY: internal_tmp_mem_storage_engine is TempTable")
        return _session(target, setting, manager)

    monkeypatch.setattr(diff, "_session", session)
    report = diff.hold(prepared)
    assert report["status"] == "PARTIAL"
    assert "MEMORY" not in report["plans"][0]["done"]
    assert {cell[3] for cell in report["plans"][0]["cells"]} & {"MEMORY"} == set()
    assert "MEMORY: internal_tmp_mem" in plans.summary(prepared)[0]


def test_a_crash_names_its_statement_and_stays_in_the_report(
    prepared, engines, monkeypatch
) -> None:
    asked = diff._asked

    def crashing(target, connection, sql, known=(), most=0):
        if target == "mysql" and connection == "MEMORY" and "GROUP BY" in sql:
            raise ConnectionError(f"2013: {sql}")
        return asked(target, connection, sql, known, most)

    with monkeypatch.context() as patched:
        patched.setattr(diff, "_asked", crashing)
        with pytest.raises(ConnectionError):
            diff.hold(prepared)
    text, good = plans.summary(prepared)
    assert "A SERVER CRASHED: ConnectionError: 2013: " in text and "GROUP BY" in text
    assert not good and "by setting: default" in text
    assert diff.hold(prepared)["status"] == "COMPLETE"  # a clean hold after it
    text, good = plans.summary(prepared)
    assert "A SERVER CRASHED: " in text and "differences: 0" in text and not good


# ---- the reader processes, and one MySQL result ----

forked = pytest.mark.skipif(sys.platform == "win32", reason="the hold forks")


def _script(text: str) -> list[str]:
    """In a process of its own: a test worker has threads, so it does not fork."""
    return [sys.executable, "-c", text]


_ENVIRONMENT = os.environ | {"PYTHONPATH": os.path.dirname(diff.__file__)}
READERS = """
import multiprocessing, os, signal, time
import _pietto_harness_generated_forms_differential as diff
def work(seconds):
    if seconds == 9: os._exit(1)
    if seconds < 0: raise ConnectionError(f"2013: {seconds}")
    time.sleep(seconds)
    return seconds
def tried(readers, jobs, end):
    try: return readers.map(work, jobs, end)
    except Exception as error: return f"{type(error).__name__}: {error}"
def blocked(name): return getattr(signal, name) in signal.pthread_sigmask(signal.SIG_BLOCK, [])
def interrupt(*_): raise KeyboardInterrupt
stops = ["SIGINT", "SIGTERM", "SIGHUP"]
for name in stops: signal.signal(getattr(signal, name), interrupt)
soon = time.monotonic() + 60
start = multiprocessing.context.ForkProcess.start
def stopped(reader):
    start(reader)
    os.kill(os.getpid(), signal.SIGTERM)
multiprocessing.context.ForkProcess.start = stopped
try: diff._Readers(3)
except KeyboardInterrupt: print("stopped", multiprocessing.active_children())
multiprocessing.context.ForkProcess.start = start
ended = []
def watch(name):
    call = getattr(multiprocessing.context.ForkProcess, name)
    def watched(reader):
        ended.append((name, *map(blocked, stops)))
        call(reader)
    setattr(multiprocessing.context.ForkProcess, name, watched)
watch("kill")
watch("join")
with diff._Readers(3) as readers:
    print(readers.map(blocked, stops, soon))
    print([blocked(name) for name in stops])
    print(tried(readers, [0.05, 0.0, 0.02, 0.0, 0.01], soon))
    print(tried(readers, [-1, -2, 0.3, *[-3] * 50], soon))
    print(tried(readers, [0.02, 0.01], soon))
    print(tried(readers, [30] * 4, time.monotonic() + 0.2))
with diff._Readers(2) as readers:
    print(tried(readers, [0.1, 9], soon))
print(len(ended), sorted(set(ended)))
"""


@forked
def test_the_readers_answer_in_order_and_stop_at_the_end() -> None:
    started = time.monotonic()
    held = subprocess.run(
        _script(READERS), env=_ENVIRONMENT, capture_output=True, text=True, timeout=60
    )
    assert held.stdout.splitlines() == [
        "stopped []",  # a stop below the start of a reader hides none of them
        "[True, True, True]",  # one of the whole group ends none of them
        "[False, False, False]",
        "[0.05, 0.0, 0.02, 0.0, 0.01]",
        # Each session's statement is named once, and no job starts after it.
        "ConnectionError: the server went away below 2013: -1; 2013: -2",
        "[0.02, 0.01]",
        "TimeoutError: the time of the hold is over",
        "RuntimeError: a reader died: 9",
        # Nor does a stop hide one that ends.
        "10 [('join', True, True, True), ('kill', True, True, True)]",
    ], held.stderr
    assert time.monotonic() - started < 20


STOPPED = """
import os, signal, sys, time
from pathlib import Path
import _pietto_harness_generated_forms_differential as diff
class Resource:
    def __init__(self, target): self.target = target
    def cleanup(self): print("removed", self.target, flush=True); return {"status": "success"}
diff._resource = lambda target, path: Resource(target)
diff._write = lambda report, directory: None
class Readers(diff._Readers):
    def __exit__(self, *_):
        os.kill(os.getpid(), getattr(signal, sys.argv[-1]))  # the second stop
        super().__exit__()
        print("closed", flush=True)
with diff._engines(Path("."), Path("."), {}, lambda resource: None):
    with Readers(diff.SESSIONS) as readers:
        readers.map(time.sleep, [0.01] * 40, time.monotonic() + 60)
        print("idle", flush=True)
        time.sleep(60)
"""


@forked
@pytest.mark.parametrize("name", ("SIGTERM", "SIGHUP", "SIGINT"))
def test_a_stop_of_the_whole_group_still_removes_the_containers(name: str) -> None:
    """`timeout` and a closed session signal every process, the readers that
    wait for work too, and may do so twice."""
    held = subprocess.Popen(
        [*_script(STOPPED), name],
        env=_ENVIRONMENT,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        start_new_session=True,
    )
    try:
        assert held.stdout is not None and held.stdout.readline() == "idle\n"
        os.killpg(held.pid, getattr(signal, name))
        shown, errors = held.communicate(timeout=20)
        assert shown == "closed\nremoved postgres\nremoved mysql\n"
        assert errors.count("Traceback") == 1, errors  # the readers say nothing
        with pytest.raises(ProcessLookupError):  # no reader is left
            os.killpg(held.pid, 0)
    finally:
        if held.poll() is None:
            os.killpg(held.pid, signal.SIGKILL)


def _mysql(rows: list, connected: bool = True) -> MagicMock:
    """A connection whose next statement gives ``rows``, or raises it."""
    connection = MagicMock(warning_count=0)
    connection.is_connected.return_value = connected
    cursor = connection.cursor.return_value.__enter__.return_value
    cursor.description = [("v", 253)]
    if isinstance(rows, Exception):
        cursor.execute.side_effect = rows
    cursor.fetchmany.side_effect = lambda count: rows[:count]
    return connection


def test_one_mysql_result_is_bounded_and_a_lost_server_is_raised(monkeypatch) -> None:
    connector = pytest.importorskip("mysql.connector", reason="needs the driver")
    monkeypatch.setattr(diff, "_SESSION", {})
    many = _mysql([(b"1",)] * 9000)
    assert len(diff._asked("mysql", many, "SELECT 1")["rows"]) == plans.MAX_ROWS + 1
    seen = diff._asked("mysql", _mysql([(b"\xc3",)]), "SELECT 1")
    assert seen == {"fails": "a value that its type does not have"}
    assert diff._asked("mysql", _mysql([("é".encode(),)]), "")["rows"] == [["é"]]
    error = connector.OperationalError("MySQL Connection not available.")
    with pytest.raises(ConnectionError, match="not available.*: SELECT 2"):
        diff._asked("mysql", _mysql(error, connected=False), "SELECT 2")
    with pytest.raises(ConnectionError, match="not available.*: INSERT 3$"):
        diff._run(_mysql(error, connected=False), ["INSERT 3"])
    with pytest.raises(connector.OperationalError):  # its server goes on
        diff._run(_mysql(error), ["INSERT 3"])
    gone = MagicMock(spec=("closed", "cursor"), closed=True)
    gone.cursor.side_effect = OSError("the socket")
    with pytest.raises(ConnectionError, match="the socket: INSERT 4"):
        diff._run(gone, ["INSERT 4"])
    refused = connector.Error("no such column", errno=1054)
    assert diff._asked("mysql", _mysql(refused), "") == {"fails": "error 1054"}
    monkeypatch.setattr(diff, "_open", MagicMock(side_effect=error))
    with pytest.raises(ConnectionError, match="mysql takes no session"):
        diff._session("mysql", "default")


def test_a_hold_starts_larger_containers_of_local_images_only(monkeypatch) -> None:
    sent: list[tuple] = []
    given = ("--memory", "1g", "--cpus", "2", "--pids-limit", "9")
    given += ("--tmpfs", "/data:rw,size=536870912", "image")

    def prepared(resource) -> str:
        resource.docker("container", "create", *given)
        with pytest.raises(RuntimeError, match="not on this host"):
            resource.docker("image", "pull", "image")
        return "endpoint"

    monkeypatch.setattr(diff, "_prepare", prepared)
    monkeypatch.setattr(
        "_pietto_execution_source_assurance_probe.manager", lambda *_: None
    )
    resource = SimpleNamespace(target="mysql", docker=lambda *one: sent.append(one))
    assert diff._sized(resource) == "endpoint"
    held = ("--memory", "3g", "--cpus", "8", "--pids-limit", "256")
    held += ("--tmpfs", "/data:rw,size=1610612736", "image")
    assert sent == [("container", "create", "--pull=never", *held)]


def test_the_tables_of_a_hold_do_not_fill_the_server_s_log(monkeypatch) -> None:
    """A MySQL server whose disk is full waits for room, and answers nothing."""
    pytest.importorskip("mysql.connector", reason="needs the driver")
    monkeypatch.setattr(diff, "_SESSION", {})
    monkeypatch.setitem(diff._HOLD, "servers", {"mysql": (1, "", ("m", "r"))})
    with patch("mysql.connector.connect") as connect:
        cursor = connect.return_value.cursor.return_value.__enter__.return_value
        cursor.description = None
        diff._session("mysql", manager=True)
    cursor.execute.assert_called_once_with("SET SESSION sql_log_bin = 0")
    assert 0 < connect.call_args.kwargs["read_timeout"] <= 30
