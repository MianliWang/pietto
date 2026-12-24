"""The `duckdb_arrow` execution route: its request checks, the owned capture,
the session and the attempt's lifecycle (docs/spec/duckdb-arrow-route-v1.md;
D79.03, D79.04, D79.06 and AD79.01). Cells that need PyArrow skip with a
reason where it is not installed; the engine is compiled in (l5depsdrop)."""

from __future__ import annotations

import _thread
import copy
import ctypes
import dataclasses
import json
import math
import operator
import pickle
import subprocess
import sys

from datetime import UTC, date, datetime
from decimal import Decimal, localcontext
from pathlib import Path
from typing import Any
from uuid import UUID

import pytest

import _pietto_execution_api as api
import _pietto_project_package as package_tree
from _pietto_execution_duckdb import (
    CUSTOMERS,
    ROWS,
    bag,
    checked,
    compiled,
    customers,
    events,
    joined,
    orders,
    projection,
    run,
)
from _pietto_sql_duckdb import (
    DATA_BODY,
    DATA_FIELDS,
    DATA_HEADER,
    GROUPED,
    HEADER,
    JOINED,
    JOINED_GROUPED,
    JOINED_HEADER,
    KEYED_HEADER,
    ORDERED,
    PREDICATED,
    PROJECTION,
    RANKED_FIRST,
    RANKED_JOINS,
    SELF_GROUPED,
    SELF_JOINED,
    TWIN_JOINED,
    TYPED_FIELDS,
    TYPED_HEADER,
    UUID_BODY,
    UUID_FIELDS,
    UUID_FILTER,
    UUID_HEADER,
    UUID_OPTIONAL,
    contract,
    filtered,
    joined_contract,
    narrowed,
    set_read_in_part,
    source_entry,
    write,
)

from pietto import execution

# The statement reads pietto_running, an endless Arrow stream that a test
# registers on the attempt's own connection; the engine pulls each batch from
# its generator, so the test sees the statement running inside the engine
# with no Python UDF (DuckDB's needs NumPy, which the execute-duckdb closure
# lacks). Only an interrupt stops it, or the watchdog WATCHDOG_SECONDS after
# its first batch.
# The spec's session table ("Session and attempt", D79.06 and PL.47) in its
# order: the setting, the value set and the value read back.
# The values the spec reads back unchanged at 2.0.1, in its order, then the
# aliases of threads and memory_limit.
OPERATORS = {
    "==": operator.eq,
    "!=": operator.ne,
    "<": operator.lt,
    "<=": operator.le,
    ">": operator.gt,
    ">=": operator.ge,
}


def _pyarrow() -> Any:
    return pytest.importorskip("pyarrow", reason="the capture needs PyArrow")


def _engine() -> Any:
    return _pyarrow()


def test_verified_values_require_empty_access_and_check_pyarrow_on_every_call(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    pa = _engine()
    document = contract()
    document["sources"] = []
    root = write(
        tmp_path / "simple",
        """query q:
    let seed:
        values(id: Int):
            1
            2
            1
    from seed
    select id
    order by id
""",
        document,
        header="",
    )
    query = checked(
        execution.compile_query(
            root,
            module="main.pietto",
            kind="query",
            name="q",
            dialect="duckdb",
            emission_contract="contract.json",
        )
    )
    assert _refusal(query, access=None) == ("PIE-R1001", "access_missing")
    extra = execution.DuckDBArrowInput("orders", orders(pa))
    assert _refusal(query, access=extra) == ("PIE-R1002", "source_schema_mismatch")
    with execution.execute(
        query, route="duckdb_arrow", access=(), premise=None
    ) as handle:
        rows = [row for batch in handle for row in pa.record_batch(batch).to_pylist()]
    assert rows == [{"id": 1}, {"id": 1}, {"id": 2}]
    # Even with no input table the route delivers PyArrow batches.
    missing = ("PIE-R2001", "ARROW_DEPENDENCY_MISSING")
    monkeypatch.setattr("pietto._extras.pyarrow", lambda: (None, missing))
    assert _refusal(query, access=()) == ("PIE-R2001", "pyarrow_missing")
    assert _refusal(query, access=extra) == ("PIE-R1002", "source_schema_mismatch")


def test_typed_values_result_keeps_field_names_and_bag(tmp_path: Path) -> None:
    pa = _engine()
    document = contract()
    document["sources"] = []
    root = write(
        tmp_path / "p",
        """query result:
    values(k: Int, K: Text | None, amount: Float | None, paid: Bool | None):
        -9223372036854775808, "é's", -0.0, False
        9223372036854775807, None, 1.5, True
        1, "", None, None
        1, "", None, None
""",
        document,
        header="",
    )
    query = execution.compile_query(
        root,
        module="main.pietto",
        kind="query",
        name="result",
        dialect="duckdb",
        emission_contract="contract.json",
    )
    with execution.execute(
        query, route="duckdb_arrow", access=(), premise=None
    ) as handle:
        assert list(pa.schema(handle)) == [
            pa.field("k", pa.int64(), nullable=False),
            pa.field("K", pa.string()),
            pa.field("amount", pa.float64()),
            pa.field("paid", pa.bool_()),
        ]
        rows = [row for batch in handle for row in pa.record_batch(batch).to_pylist()]
    assert bag(rows) == bag(
        [
            dict(k=-(2**63), K="é's", amount=-0.0, paid=False),
            dict(k=2**63 - 1, K=None, amount=1.5, paid=True),
            dict(k=1, K="", amount=None, paid=None),
            dict(k=1, K="", amount=None, paid=None),
        ]
    )
    assert math.copysign(1, next(r["amount"] for r in rows if r["k"] < 0)) < 0


def test_duckdb_like_preserves_case_escapes_and_nulls(tmp_path: Path) -> None:
    pa = _engine()
    data = orders(
        pa,
        tuple(
            (i, 1, text, True, 0.0)
            for i, text in enumerate((None, "a%中!", "aX中!", "A%中!", "a%xy!", "a%xy"))
        ),
    )
    query = compiled(
        tmp_path / "likes",
        """table result:
    from orders
    select:
        id
        hit = note like "a!%_!!"
        miss = note not like "a!%_!!"
    order by id
""",
    )
    rows, _ = run(pa, query, data)
    assert [(r["hit"], r["miss"]) for r in rows] == [
        (None, None),
        (True, False),
        *[(False, True)] * 4,
    ]
    filtered = compiled(
        tmp_path / "filtered",
        """table result:
    from orders
    where note like "a!%%" and note not like "%!!"
    select id
""",
    )
    assert run(pa, filtered, data)[0] == [{"id": 5}]


def test_duckdb_clock_comparisons_use_utc_date_and_timestamp(tmp_path: Path) -> None:
    pa = _engine()
    query = compiled(
        tmp_path / "clock_filter",
        """table result:
    from orders
    where day <= date_of(now()) and now() > at
    select id
""",
        typed=True,
    )
    earlier, later = datetime(1971, 1, 1), datetime(2999, 1, 1)
    data = events(
        pa,
        tuple(
            (i, day, stamp, None, Decimal("1"))
            for i, (day, stamp) in enumerate(
                (
                    (earlier.date(), earlier),
                    (later.date(), earlier),
                    (earlier.date(), later),
                    (None, earlier),
                )
            )
        ),
    )
    assert run(pa, query, data)[0] == [{"id": 0}]


def test_duckdb_month_shifts_and_decimal_rounding(tmp_path: Path) -> None:
    pa = _engine()
    query = compiled(
        tmp_path / "calendar",
        """table result:
    from orders
    select:
        shifted = add_months(day, 1)
        by_field = add_months(day, id)
        rounded = round(cost, 1)
        tens = round(cost, -1)
        units = round(big)
    order by id
""",
        typed=True,
    )
    at = datetime(2024, 1, 1)
    table = events(
        pa,
        (
            (-1, date(2024, 3, 31), at, Decimal("-25.05"), Decimal("-2.5")),
            (1, date(2024, 1, 31), at, Decimal("9999999999.99"), Decimal("2.5")),
            (2, date(2024, 2, 29), at, Decimal("0.05"), Decimal("0")),
            (3, None, at, None, Decimal("1")),
        ),
    )
    rows, handle = run(pa, query, table)
    assert pa.schema(handle).field("rounded").type == pa.decimal128(12, 1)
    assert pa.schema(handle).field("tens").type == pa.decimal128(11, 0)
    assert pa.schema(handle).field("units").type == pa.decimal128(29, 0)
    leap = date(2024, 2, 29)
    assert [tuple(row.values()) for row in rows] == [
        (date(2024, 4, 30), leap, Decimal("-25.1"), -30, -3),
        (leap, leap, Decimal("10000000000.0"), 10000000000, 3),
        (date(2024, 3, 29), date(2024, 4, 29), Decimal("0.1"), 0, 0),
        (None, None, None, None, 1),
    ]


@pytest.mark.parametrize(
    ("expr", "input_value", "result"),
    (
        ("amount + 1", 2**63 - 1, 4),
        ("amount - 1", -(2**63), 2),
        ("amount * 2", 2**62, 6),
        ("-amount", -(2**63), -3),
        ("abs(amount)", -(2**63), 3),
        ("amount / -1", -(2**63), -3),
        ("(amount + 1) - 1", 2**63 - 1, 3),
        ("sum(-amount)", -(2**63), -3),
        ("abs(amount + 1)", 2**63 - 1, 4),
        ("-amount + id", -(2**63), -2),
        ("(amount / -1) + 1", -(2**63), -2),
    ),
)
def test_signed_integer_operations_fail_on_overflow(
    tmp_path: Path, expr: str, input_value: int, result: int
) -> None:
    pa = _engine()
    query = compiled(
        tmp_path / "q", f"table result:\n    from orders\n    select n = {expr}\n"
    )

    def table(x: int) -> Any:
        return orders(pa, ((1, x, None, True, 0.0),))

    assert run(pa, query, table(3))[0] == [{"n": result}]
    error = _failed(_handle(pa, query, table(input_value)))
    assert (error.code, error.failure.phase) == ("PIE-R3003", "query")


@pytest.mark.parametrize(
    "expr",
    (
        "sum(amount + 1)",
        "avg(amount + 1)",
        "count(amount + 1)",
        "row_number() window(order by amount + 1)",
    ),
)
def test_integer_inputs_are_checked_before_aggregation_or_ordering(
    tmp_path: Path, expr: str
) -> None:
    pa = _engine()
    query = compiled(
        tmp_path / "q", f"table result:\n    from orders\n    select n = {expr}\n"
    )
    # DuckDB may otherwise turn sum(x+1) into sum(x)+count(x). The final
    # sum fits, but the first row must fail before cancellation.
    data = orders(pa, ((1, 2**63 - 1, None, True, 0.0), (2, -(2**63), None, True, 0.0)))
    error = _failed(_handle(pa, query, data))
    assert (error.code, error.failure.phase) == ("PIE-R3003", "query")


def test_composed_calendar_values_preserve_nulls_and_month_ends(tmp_path: Path) -> None:
    pa = _engine()
    query = compiled(
        tmp_path / "dates",
        """table result:
    from orders
    select:
        period = year(day) * 100 + month(day)
        next_day = add_months(date_of(at), 1)
        hour_start = date_of(date_trunc("hour", at))
    order by id
""",
        typed=True,
    )
    table = events(
        pa,
        (
            (1, date(2024, 2, 29), datetime(2024, 1, 31, 23, 59), None, Decimal("1")),
            (2, None, datetime(2023, 1, 31), None, Decimal("2")),
        ),
    )
    rows, handle = run(pa, query, table)
    assert [tuple(row.values()) for row in rows] == [
        (202402, date(2024, 2, 29), date(2024, 1, 31)),
        (None, date(2023, 2, 28), date(2023, 1, 31)),
    ]
    assert pa.schema(handle).types == [pa.int64(), pa.date32(), pa.date32()]


@pytest.mark.parametrize("staged", (False, True))
def test_a_month_shift_outside_the_civil_dates_fails_by_name(
    tmp_path: Path, staged: bool
) -> None:
    # DuckDB's own dates go far past both ends of Pietto's; a larger `id` is no
    # DuckDB month count.
    pa = _engine()
    shift = "add_months(add_months(day, id), 0)" if staged else "add_months(day, id)"
    query = compiled(
        tmp_path / "shift",
        f"table result:\n    from orders\n    select id, moved = {shift}\n",
        typed=True,
    )

    def table(*rows: tuple[int, date | None]) -> Any:
        at = datetime(2024, 1, 1)
        return events(pa, tuple((*row, at, None, Decimal("0")) for row in rows))

    first, last = date(1000, 1, 31), date(9999, 12, 31)
    inside = table((107999, first), (-107999, last), (95999, date(2000, 1, 15)))
    rows, _ = run(pa, query, inside)
    assert bag(rows) == bag(
        [
            {"id": 107999, "moved": last},
            {"id": -107999, "moved": first},
            {"id": 95999, "moved": date(9999, 12, 15)},
        ]
    )
    rows, _ = run(pa, query, table((2**63 - 1, None), (1, date(2024, 1, 31))))
    assert {row["id"]: row["moved"] for row in rows} == {
        2**63 - 1: None,
        1: date(2024, 2, 29),
    }
    for months, day in (
        (1, date(9999, 12, 15)),
        (-1, first),
        (2**31, date(2024, 1, 31)),
        (-(2**63), last),
    ):
        failure = _failed(_handle(pa, query, table((0, last), (months, day)))).failure
        assert (failure.code, failure.detail, failure.phase) == (
            "PIE-R3003",
            "date_out_of_range",
            "query",
        )


def test_a_limit_keeps_a_month_shift_from_a_row_only_in_an_earlier_table(
    tmp_path: Path,
) -> None:
    # DuckDB computes the values of a sorted query before the sort (docs/language.md,
    # "Dates out of range").
    pa = _engine()
    top = "    order by id\n    limit 1\n"
    one, two = (
        compiled(tmp_path / name, text, typed=True)
        for name, text in (
            (
                "one",
                "table result:\n    from orders\n"
                f"    select id, moved = add_months(day, 1)\n{top}",
            ),
            (
                "two",
                f"table first:\n    from orders\n    select id, day\n{top}"
                "table result:\n    from first\n"
                "    select id, moved = add_months(day, 1)\n",
            ),
        )
    )
    at = datetime(2024, 1, 1)
    table = events(
        pa,
        tuple(
            (key, day, at, None, Decimal("0"))
            for key, day in ((1, date(2024, 1, 31)), (2, date(9999, 12, 31)))
        ),
    )
    assert run(pa, two, table)[0] == [{"id": 1, "moved": date(2024, 2, 29)}]
    failure = _failed(_handle(pa, one, table)).failure
    assert (failure.code, failure.detail) == ("PIE-R3003", "date_out_of_range")


def test_row_min_max_keep_the_first_zero_and_either_null(tmp_path: Path) -> None:
    pa = _engine()
    query = joined(
        tmp_path / "extrema",
        """table result:
    from orders
    select hi = max(a, b), lo = min(a, b)
    order by id
""",
        """shape Row:
    id: Int
    a: Float | None
    b: Float | None
source orders: Row = duckdb.arrow("orders")
""",
        contract(
            source_entry(
                fields=(
                    ("id", "Int", False),
                    ("a", "Float", True),
                    ("b", "Float", True),
                )
            )
        ),
    )
    table = pa.table(
        {
            "id": [1, 2, 3, 4, 5],
            "a": [-0.0, 0.0, 3.0, None, 3.0],
            "b": [0.0, -0.0, None, 5.0, 5.0],
        }
    )
    rows, handle = run(pa, query, table)
    assert all(f.nullable for f in pa.schema(handle))
    for row, sign in zip(rows[:2], (-1.0, 1.0), strict=True):
        assert all(v == 0.0 and math.copysign(1.0, v) == sign for v in row.values())
    assert rows[2:] == [
        dict(hi=None, lo=None),
        dict(hi=None, lo=None),
        dict(hi=5.0, lo=3.0),
    ]


def test_integer_median_interpolates_after_cast_and_ignores_nulls(
    tmp_path: Path,
) -> None:
    pa = _engine()
    query = joined(
        tmp_path / "median",
        """table result:
    from orders
    select mid = median(amount), half = quantile(amount, 0.5)
""",
        """shape Row:
    amount: Int | None
source orders: Row = duckdb.arrow("orders")
""",
        contract(source_entry(fields=(("amount", "Int", True),))),
    )
    for values, expected in (
        ([], None),
        ([None], None),
        ([4, 1, None, 1, 5], 2.5),
        ([4, 1, None, 9], 4.0),
        # A weighted sum or the native quantile_cont gives -512.0 here.
        ([-(2**63), 2**63 - 1025], 0.0),
    ):
        data = pa.table({"amount": pa.array(values, pa.int64())})
        rows, handle = run(pa, query, data)
        assert rows == [dict(mid=expected, half=expected)]
        assert pa.schema(handle).types == [pa.float64(), pa.float64()]


def test_duckdb_statement_clock_is_utc_and_float_ties_round_away(
    tmp_path: Path,
) -> None:
    pa = _engine()
    query = compiled(
        tmp_path / "clock",
        """table result:
    from orders
    select:
        first_at = now()
        other_at = now()
        today = date_of(now())
        rounded = round(price)
    order by id
""",
    )
    table = orders(pa, ((1, 1, None, True, -2.5), (2, 0, "x", False, 2.5)))
    before = datetime.now(UTC).replace(tzinfo=None)
    rows, handle = run(pa, query, table)
    after = datetime.now(UTC).replace(tzinfo=None)
    assert pa.schema(handle).field("first_at").type == pa.timestamp("us")
    at = rows[0]["first_at"]
    assert before <= at <= after
    assert rows == [
        dict(first_at=at, other_at=at, today=at.date(), rounded=value)
        for value in (-3.0, 3.0)
    ]


# One compile of each B1 query per module for the cells that only read it; a
# cell that changes its query or needs its own project compiles afresh.
@pytest.fixture(scope="module")
def filtered_query(tmp_path_factory: pytest.TempPathFactory) -> execution.CompiledQuery:
    return compiled(tmp_path_factory.mktemp("filtered") / "p")


@pytest.fixture(scope="module")
def projection_query(
    tmp_path_factory: pytest.TempPathFactory,
) -> execution.CompiledQuery:
    return projection(tmp_path_factory.mktemp("projection") / "p")


@pytest.fixture(scope="module")
def joined_query(tmp_path_factory: pytest.TempPathFactory) -> execution.CompiledQuery:
    return joined(tmp_path_factory.mktemp("joined") / "p", JOINED)


def _refusal(query: Any, **arguments: Any) -> tuple[str, str | None]:
    arguments = {"route": "duckdb_arrow", "premise": None, **arguments}
    with pytest.raises(execution.RequestRejected) as refused:
        execution.execute(query, **arguments)
    assert refused.value.__cause__ is None and refused.value.__context__ is None
    return refused.value.code, refused.value.detail


def _failed(handle: Any) -> Any:
    with pytest.raises(execution.AttemptFailed) as failed:
        with handle as result:
            list(result)
    return failed.value


def _handle(pa: Any, query: Any, table: Any = None, **arguments: Any) -> Any:
    return execution.execute(
        query,
        route="duckdb_arrow",
        access=execution.DuckDBArrowInput(
            "orders", orders(pa) if table is None else table
        ),
        premise=None,
        **arguments,
    )


def test_the_input_is_a_frozen_value_that_refuses_pickle_and_copy() -> None:
    table = object()
    value = execution.DuckDBArrowInput("orders", table)
    assert repr(value) == "DuckDBArrowInput(name='orders', table=<object>)"
    assert value.table is table and "DuckDBArrowInput" in execution.__all__
    with pytest.raises(dataclasses.FrozenInstanceError):
        value.name = "other"  # type: ignore[misc]
    for attempt in (pickle.dumps, copy.copy, copy.deepcopy):
        with pytest.raises(TypeError, match="caller-owned table; it cannot be pickled"):
            attempt(value)


CHECKS_CHILD = r"""
import json, sys
sys.path[:0] = json.loads(sys.argv[1])
from pietto import execution
from pietto.execution import DuckDBArrowInput as Input, ExecutionLimits as Limits
query = execution.compile_query(sys.argv[2], module="main.pietto", kind="query",
    name="result", dialect="duckdb", emission_contract="contract.json")
pg = execution.PostgresAccess("127.0.0.1", 5432, "d", "u", "p")
ok = dict(route="duckdb_arrow", access=Input("orders", object()), premise=None,
    parameters={"min_amount": 1})
cases = [
    (None, {}), ("SELECT 1", {}), (query, {"route": None}), (query, {"route": 1}),
    (query, {"route": "postgres_rows"}), (query, {"route": "duckdb"}),
    (query, {"access": None}), (query, {"access": pg}),
    (query, {"premise": execution.PostgresDeploymentPremise(("pg_catalog",))}),
    (query, {"limits": None}), (query, {"limits": 1}), (query, {"isolation": None}),
    (query, {"values": []}), (query, {"parameters": {1: 2}}),
    (query, {"values": (1,)}), (query, {"parameters": {}}),
    (query, {"parameters": {"min_amount": 1, "x": 2}}),
    (query, {"parameters": {"min_amount": True}}),
    (query, {"parameters": {"min_amount": 2 ** 63}}),
    (query, {"parameters": {"min_amount": None}}),
    (query, {}), (query, {"access": Input("", object())}),
    (query, {"access": Input(b"orders", object())}),
    # Earlier checks win: 6 over 7, 7 over 8.
    (query, {"values": [], "parameters": {}}),
    (query, {"values": (1,), "access": Input("", object())}),
]
seen = []
for value, change in cases:
    try:
        execution.execute(value, **{**ok, **change})
    except execution.RequestRejected as error:
        seen.append([error.code, error.detail])
loaded = sorted(n for n in sys.modules if n.partition(".")[0] in ("pyarrow", "duckdb", "_duckdb"))
print(json.dumps({"seen": seen, "loaded": loaded}))
"""


def test_checks_one_to_eight_refuse_in_order_and_import_nothing(
    tmp_path: Path,
) -> None:
    """Checks 1-8 of the spec's execute API, first failure first; none of
    them imports PyArrow or DuckDB (check 8 reads a loaded `pyarrow.lib`)."""
    root = write(tmp_path / "p", filtered(">="), contract())
    result = subprocess.run(
        [
            sys.executable,
            "-I",
            "-B",
            "-c",
            CHECKS_CHILD,
            json.dumps(sys.path),
            str(root),
        ],
        capture_output=True,
        text=True,
        timeout=300,
    )
    assert result.returncode == 0, result.stderr
    facts = json.loads(result.stdout)
    assert facts["loaded"] == []
    assert facts["seen"] == [
        ["PIE-R1001", "query_missing"],
        ["PIE-R1002", "query_type_mismatch"],
        ["PIE-R1001", "route_missing"],
        ["PIE-R1002", "route_type_mismatch"],
        ["PIE-R1003", "route_dialect_mismatch"],
        ["PIE-R1003", "route_not_admitted"],
        ["PIE-R1001", "access_missing"],
        ["PIE-R1002", "access_type_mismatch"],
        ["PIE-R1002", "premise_type_mismatch"],
        ["PIE-R1001", "limits_missing"],
        ["PIE-R1002", "limits_type_mismatch"],
        ["PIE-R1001", "isolation_missing"],
        ["PIE-R1002", "values_type_mismatch"],
        ["PIE-R1002", "parameters_type_mismatch"],
        ["PIE-R1006", "slot_count_mismatch"],
        ["PIE-R1006", "parameter_names_mismatch"],
        ["PIE-R1006", "parameter_names_mismatch"],
        ["PIE-R1006", "parameter_value_mismatch:0:Int"],
        ["PIE-R1006", "parameter_value_mismatch:0:Int"],
        ["PIE-R1006", "parameter_value_mismatch:0:Int"],
        ["PIE-R1002", "access_not_admitted"],
        ["PIE-R1002", "access_not_admitted"],
        ["PIE-R1002", "access_not_admitted"],
        ["PIE-R1002", "values_type_mismatch"],
        ["PIE-R1006", "slot_count_mismatch"],
    ]


CAPTURE_CHILD = r"""
import json, sys
sys.path[:0] = json.loads(sys.argv[1])
import pyarrow as pa
from pietto import execution
from pietto.execution import DuckDBArrowInput as Input, ExecutionLimits as Limits
query = execution.compile_query(sys.argv[2], module="main.pietto", kind="query",
    name="result", dialect="duckdb", emission_contract="contract.json")
table = pa.table({"id": pa.array([1], pa.int64()), "amount": pa.array([5], pa.int64()),
    "note": pa.array([None], pa.string()), "ok": [True], "price": [1.0]})
ok = dict(route="duckdb_arrow", access=Input("orders", table), premise=None,
    parameters={"min_amount": 1})
cases = [
    {"access": Input("Orders", table)}, {"access": Input("orders ", table)},
    {"isolation": "serializable"}, {"isolation": 1},
    {"limits": Limits(batch_rows=0)}, {"limits": Limits(seconds=float("nan"))},
    {"access": Input("orders", table.drop_columns(["ok"]))},
    # Earlier checks win: 9 over 10, 10 over 11, 11 over 13.
    {"access": Input("other", table), "isolation": "serializable"},
    {"isolation": "x", "limits": Limits(batch_rows=0)},
    {"limits": Limits(batch_rows=0), "access": Input("orders", table.drop_columns(["ok"]))},
]
seen = []
for change in cases:
    try:
        execution.execute(query, **{**ok, **change})
    except execution.RequestRejected as error:
        seen.append([error.code, error.detail])
handle = execution.execute(query, **ok)
loaded = sorted(n for n in sys.modules if n.partition(".")[0] in ("duckdb", "_duckdb"))
print(json.dumps({"seen": seen, "loaded": loaded, "end": handle.outcome.end}))
handle.close()
"""


def test_checks_nine_to_thirteen_refuse_in_order_and_import_no_duckdb(
    tmp_path: Path,
) -> None:
    """The name is used exactly (no case folding or trimming); the handle
    exists only after the capture, and nothing before the attempt opens
    imports DuckDB."""
    _pyarrow()
    root = write(tmp_path / "p", filtered(">="), contract())
    result = subprocess.run(
        [
            sys.executable,
            "-I",
            "-B",
            "-c",
            CAPTURE_CHILD,
            json.dumps(sys.path),
            str(root),
        ],
        capture_output=True,
        text=True,
        timeout=300,
    )
    assert result.returncode == 0, result.stderr
    assert json.loads(result.stdout) == {
        "seen": [
            ["PIE-R1002", "source_schema_mismatch"],
            ["PIE-R1002", "source_schema_mismatch"],
            ["PIE-R1002", "isolation_not_admitted"],
            ["PIE-R1002", "isolation_not_admitted"],
            ["PIE-R1002", "limits_not_admitted"],
            ["PIE-R1002", "limits_not_admitted"],
            ["PIE-R1002", "source_schema_mismatch"],
            ["PIE-R1002", "source_schema_mismatch"],
            ["PIE-R1002", "isolation_not_admitted"],
            ["PIE-R1002", "limits_not_admitted"],
        ],
        "loaded": [],
        "end": "NOT_STARTED",
    }


def _invalid_utf8(pa: Any) -> Any:
    offsets = pa.py_buffer(bytes([0, 0, 0, 0, 2, 0, 0, 0]))
    return pa.Array.from_buffers(
        pa.string(), 1, [None, offsets, pa.py_buffer(b"\xff\xfe")]
    )


def _forged(pa: Any) -> dict[str, Any]:
    """Tables that differ from the compiled source in one way each."""
    one = ((1, 5, "a", True, 1.5),)
    base = orders(pa, one)

    class Tagged(pa.ExtensionType):
        def __init__(self) -> None:
            super().__init__(pa.int64(), "pietto.test.tagged")

        def __arrow_ext_serialize__(self) -> bytes:
            return b""

        @classmethod
        def __arrow_ext_deserialize__(cls, storage_type: Any, serialized: bytes) -> Any:
            return cls()

    return {
        "missing column": base.drop_columns(["amount"]),
        "duplicate column": base.append_column("id", pa.array([2], pa.int64())),
        "case-folded column": base.rename_columns(
            ["ID", "amount", "note", "ok", "price"]
        ),
        "int32": orders(pa, one, id=pa.array([1], pa.int32())),
        "extension": orders(
            pa,
            one,
            id=pa.ExtensionArray.from_storage(Tagged(), pa.array([1], pa.int64())),
        ),
        "large_string": orders(pa, one, note=pa.array(["a"], pa.large_string())),
        "string_view": orders(pa, one, note=pa.array(["a"], pa.string_view())),
        "dictionary": orders(pa, one, note=pa.array(["a"]).dictionary_encode()),
        "null type": orders(pa, one, note=pa.array([None], pa.null())),
        "float32": orders(pa, one, price=pa.array([1.5], pa.float32())),
        "null in a non-null field": orders(pa, one, id=pa.array([None], pa.int64())),
        "NaN": orders(pa, one, price=pa.array([math.nan])),
        "+Inf": orders(pa, one, price=pa.array([math.inf])),
        "-Inf": orders(pa, one, price=pa.array([-math.inf])),
        "invalid UTF-8": orders(pa, one, note=_invalid_utf8(pa)),
        "too many characters": orders(pa, one, note=pa.array(["x" * 101])),
        "too many characters, each a NUL": orders(pa, one, note=pa.array(["\0" * 101])),
    }


def test_the_capture_refuses_every_forged_table_before_any_session(
    filtered_query: execution.CompiledQuery,
) -> None:
    pa = _pyarrow()
    query = filtered_query
    for name, table in _forged(pa).items():
        refused = _refusal(
            query,
            access=execution.DuckDBArrowInput("orders", table),
            parameters={"min_amount": 1},
        )
        detail = {
            "null in a non-null field": "source_null_found",
            "NaN": "source_value_out_of_range",
            "+Inf": "source_value_out_of_range",
            "-Inf": "source_value_out_of_range",
            "invalid UTF-8": "source_value_out_of_range",
            "too many characters": "source_value_out_of_range",
            "too many characters, each a NUL": "source_value_out_of_range",
        }.get(name, "source_schema_mismatch")
        assert refused == ("PIE-R1002", detail), name
    admitted = orders(pa, ((1, 5, "é" * 100, True, -0.0),))
    _handle(pa, query, admitted, parameters={"min_amount": 1}).close()


_WITHOUT_ROOM = """
import resource, sys
from pathlib import Path
import pyarrow as pa
from _pietto_execution_duckdb import compiled, orders
from pietto import execution

def run(table):
    access = execution.DuckDBArrowInput("orders", table)
    with execution.execute(query, route="duckdb_arrow", access=access, premise=None) as result:
        return sum(pa.record_batch(batch).num_rows for batch in result)

body = "query result:\\n    from orders\\n    select id, note, ok\\n    order by note, id\\n"
query = compiled(Path(sys.argv[1]) / "p", body)
rows, copies, width, room = map(int, sys.argv[2:])
small = orders(pa)
notes = ("x" * width if n % 7 else None for n in range(rows))
large = orders(pa, tuple((n, 5, note, n % 2 == 0, 1.5) for n, note in enumerate(notes)))
large = pa.concat_tables([large] * copies)
print(run(small))
pages = int(Path("/proc/self/statm").read_text().split()[0])
limit = pages * resource.getpagesize() + (room << 10)
resource.setrlimit(resource.RLIMIT_AS, (limit, limit))
try:
    print("ok", run(large))
except execution.ExecutionError as error:
    print(type(error).__name__, error.code, error.detail)
except MemoryError:
    print("MemoryError")
print(run(small))
"""


def _without_room(tmp_path: Path, *numbers: int) -> str:
    """What a result over a table of `rows` times `copies` rows, with notes of `width` letters,
    ends with where the process may map `room` KiB more; the process goes on as before."""
    _engine()
    done = subprocess.run(
        [
            sys.executable,
            "-c",
            _WITHOUT_ROOM,
            tmp_path,
            *map(str, numbers),
        ],
        capture_output=True,
        text=True,
        timeout=60,
        cwd=Path(__file__).parent,
    )
    assert done.returncode == 0, done.stderr
    before, end, again = done.stdout.splitlines()
    assert before == again != "0"
    return end


@pytest.mark.skipif(sys.platform != "linux", reason="RLIMIT_AS bounds a Linux process")
def test_a_capture_that_finds_no_memory_for_its_copy_is_a_typed_failure(
    tmp_path: Path,
) -> None:
    end = _without_room(tmp_path, 100_000, 10, 100, 64 << 10)
    assert end == "RequestRejected PIE-R1999 capture_copy_failed"


@pytest.mark.skipif(sys.platform != "linux", reason="RLIMIT_AS bounds a Linux process")
@pytest.mark.parametrize("room", (-512, -256, -128))
def test_a_result_ends_where_its_thread_finds_no_memory(
    tmp_path: Path, room: int
) -> None:
    """The system gives the thread, but not the memory of its first Python frame."""
    end = _without_room(tmp_path, 20_000, 45, 44, room)
    assert end.split()[0] in {"ok", "RequestRejected", "AttemptFailed", "MemoryError"}


@pytest.mark.parametrize(
    "error", (RuntimeError("can't start new thread"), MemoryError())
)
def test_a_result_needs_no_thread_of_python(
    filtered_query: execution.CompiledQuery,
    monkeypatch: pytest.MonkeyPatch,
    error: Exception,
) -> None:
    """The thread only stands in for the reader's: a process that has none left gets its rows."""
    pa = _engine()
    arguments: Any = {"parameters": {"min_amount": 1}}
    expected = _rows(_handle(pa, filtered_query, **arguments))
    asked = []

    def start(*_arguments: object, **_options: object) -> None:
        asked.append(error)
        raise error

    monkeypatch.setattr(_thread, "start_joinable_thread", start)
    assert _rows(_handle(pa, filtered_query, **arguments)) == expected != []
    assert asked == [error]


def test_an_int_outside_the_declared_range_is_refused(tmp_path: Path) -> None:
    pa = _pyarrow()
    document = contract()
    domain = document["sources"][0]["fields"][1]["representation"]["domain"]
    domain.update(min="-100", max="100")
    root = write(tmp_path / "p", filtered(">="), document)
    query = execution.compile_query(
        root,
        module="main.pietto",
        kind="query",
        name="result",
        dialect="duckdb",
        emission_contract="contract.json",
    )
    for amount, admitted in ((100, True), (-100, True), (101, False), (-101, False)):
        table = orders(pa, ((1, amount, None, True, 0.0),))
        arguments: dict[str, Any] = {"parameters": {"min_amount": 1}}
        if admitted:
            _handle(pa, query, table, **arguments).close()
        else:
            access = execution.DuckDBArrowInput("orders", table)
            assert _refusal(query, access=access, **arguments) == (
                "PIE-R1002",
                "source_value_out_of_range",
            )


def _inputs(pa: Any, *names: str, **tables: Any) -> tuple[Any, ...]:
    """DuckDBArrowInput values of the named tables, `orders` and
    `customers` by default."""
    built = {"orders": orders(pa), "customers": customers(pa)} | tables
    return tuple(execution.DuckDBArrowInput(name, built[name]) for name in names)


@pytest.mark.parametrize("kind", ("right", "full", "cross"))
def test_outer_and_cross_join_bags_with_unmatched_and_empty_inputs(
    tmp_path: Path, kind: str
) -> None:
    pa = _engine()
    on = "" if kind == "cross" else " on orders.amount == customers.id"
    body = (
        "table result:\n    from orders\n"
        f"    {kind} join customers{on}\n"
        "    select:\n        id = orders.id\n        name = customers.name\n"
    )
    query = joined(tmp_path / "p", body)
    for left, right in ((ROWS[:2] * 2, CUSTOMERS[:2] * 2), ((), CUSTOMERS), (ROWS, ())):
        inputs = _inputs(
            pa,
            "orders",
            "customers",
            orders=orders(pa, left),
            customers=customers(pa, right),
        )
        handle = execution.execute(
            query, route="duckdb_arrow", access=inputs, premise=None
        )
        with handle as result:
            rows = [
                row for batch in result for row in pa.record_batch(batch).to_pylist()
            ]
        expected = [
            {"id": order[0], "name": customer[1]}
            for order in left
            for customer in right
            if kind == "cross" or order[1] == customer[0]
        ]
        if kind in ("right", "full"):
            expected.extend(
                {"id": None, "name": c[1]}
                for c in right
                if all(o[1] != c[0] for o in left)
            )
        if kind == "full":
            expected.extend(
                {"id": o[0], "name": None}
                for o in left
                if all(o[1] != c[0] for c in right)
            )
        assert bag(rows) == bag(expected)


def test_right_join_extends_every_prior_read_after_left_join(tmp_path: Path) -> None:
    pa = _engine()
    body = """table result:
    from orders
    left join customers on customers.id == orders.amount
    right join buyers on buyers.id == orders.id
    select:
        id = orders.id
        cid = customers.id
        customer = upper(customers.name)
        bid = buyers.id
"""
    query = joined(tmp_path / "p", body)
    inputs = _inputs(pa, "orders", "customers")
    handle = execution.execute(query, route="duckdb_arrow", access=inputs, premise=None)
    with handle as result:
        rows = [row for batch in result for row in pa.record_batch(batch).to_pylist()]
    assert sorted((r["bid"], r["id"], r["cid"], r["customer"]) for r in rows) == [
        (1, 1, 5, "A"),
        (5, 5, None, None),
        (10, None, None, None),
        (15, None, None, None),
    ]


def _staged(body: str, fields: str) -> str:
    """`body` with its earlier input `orders` read through a first table of
    `fields`, so that the asof JOIN is a JOIN stage."""
    first = f"table first:\n    from orders\n    select {fields}\n\n"
    return first + body.replace("from orders", "from first").replace(
        "orders.", "first."
    )


@pytest.mark.parametrize("staged", (False, True))
@pytest.mark.parametrize("kind", ("inner", "left"))
def test_asof_chooses_the_latest_matching_time_and_preserves_ties(
    tmp_path: Path, kind: str, staged: bool
) -> None:
    pa = _engine()
    header = (
        TYPED_HEADER.replace(
            "    big: Decimal(38, 10)",
            "    big: Decimal(38, 10)\n    key = unique(id, at)",
        )
        + 'source later: Event = duckdb.arrow("later")\n'
    )
    document = contract(
        source_entry(fields=TYPED_FIELDS), source_entry("later", fields=TYPED_FIELDS)
    )
    body = f"""table result:
    from orders
    asof {kind} join later on orders.id == later.id and orders.at >= later.at
    select id = orders.id, matched = later.id, amount = later.cost
"""
    if staged:
        body = _staged(body, "id, at")

    def event(identifier: int, tick: int, cost: int | None = None) -> tuple:
        return (
            identifier,
            None,
            datetime(2026, 1, 1, 0, 0, 0, tick),
            None if cost is None else Decimal(cost),
            Decimal(0),
        )

    # Without an aggregate, the unique declaration is unchecked. Preserve
    # both latest ties for each occurrence of the duplicated earlier row.
    left = events(pa, (event(1, 5), event(1, 5), event(2, 4), event(3, 4), event(4, 3)))
    right = events(
        pa,
        (
            event(1, 3, 7),
            event(1, 5, 8),
            event(1, 5, -1),
            event(1, 6, 11),
            event(2, 3),
            event(3, 5, 20),
        ),
    )
    inputs = _inputs(pa, "orders", "later", orders=left, later=right)

    def read(name: str, text: str) -> list:
        query = joined(tmp_path / name, text, header, document)
        handle = execution.execute(
            query, route="duckdb_arrow", access=inputs, premise=None
        )
        with handle as result:
            return [
                tuple(row.values())
                for batch in result
                for row in pa.record_batch(batch).to_pylist()
            ]

    expected = [(1, 1, Decimal(8)), (1, 1, Decimal(-1))] * 2 + [(2, 2, None)]
    if kind == "left":
        expected += [(3, None, None), (4, None, None)]
    assert sorted(read("rows", body)) == sorted(expected)
    # A post-filter cannot fall back to an earlier row.
    head, _, tail = body.rpartition("    select")
    filtered = head + "    where later.cost > 0.00\n    select" + tail
    assert read("filtered", filtered) == [(1, 1, Decimal(8))] * 2
    if staged:
        return
    aggregated = body.split("    select")[0] + "    select n = count()\n"
    query = joined(tmp_path / "aggr", aggregated, header, document)
    distinct = _inputs(
        pa, "orders", "later", orders=events(pa, (event(1, 5),)), later=right
    )
    assert _refusal(query, access=distinct) == ("PIE-R1002", "source_key_duplicate")


@pytest.mark.parametrize("staged", (False, True))
def test_asof_without_keys_excludes_null_dates_and_accepts_reversed_time(
    tmp_path: Path, staged: bool
) -> None:
    pa = _engine()
    header = (
        TYPED_HEADER.replace(
            "    big: Decimal(38, 10)",
            "    big: Decimal(38, 10)\n    key = unique(day)",
        )
        + 'source later: Event = duckdb.arrow("later")\n'
    )
    document = contract(
        source_entry(fields=TYPED_FIELDS), source_entry("later", fields=TYPED_FIELDS)
    )
    body = """table result:
    from orders
    asof left join later on later.day <= orders.day
    select id = orders.id, matched = later.id
"""
    if staged:
        body = _staged(body, "id, day")

    def event(identifier: int, day: int | None) -> tuple:
        return (
            identifier,
            None if day is None else date(2026, 1, day),
            datetime(2026, 1, 1),
            None,
            Decimal(0),
        )

    query = joined(tmp_path / "p", body, header, document)
    left = events(pa, (event(1, None), event(2, 2), event(3, 4)))
    right = events(pa, (event(4, None), event(5, 3), event(6, 1)))
    inputs = _inputs(pa, "orders", "later", orders=left, later=right)
    handle = execution.execute(query, route="duckdb_arrow", access=inputs, premise=None)
    with handle as result:
        rows = [
            tuple(row.values())
            for batch in result
            for row in pa.record_batch(batch).to_pylist()
        ]
    assert sorted(rows) == [(1, None), (2, 6), (3, 5)]


@pytest.mark.parametrize("staged", (False, True))
def test_asof_with_two_keys_never_chooses_a_row_that_matches_one_key(
    tmp_path: Path, staged: bool
) -> None:
    """Each key matches its own field: an earlier joined row that matches only
    the first key, or only the second, is never chosen."""
    pa = _engine()
    header = """shape Order:
    id: Int
    a: Int
    b: Int
    d: Date

shape Price:
    a: Int
    b: Int
    d: Date
    v: Int
    price_key = unique(a, b, d)

source orders: Order = duckdb.arrow("orders")
source later: Price = duckdb.arrow("later")
"""
    body = """table result:
    from orders
    asof left join later on orders.a == later.a and later.b == orders.b and orders.d >= later.d
    select id = orders.id, v = later.v
"""
    if staged:
        body = _staged(body, "id, a, b, d")
    a, b, d = (("a", "Int", False), ("b", "Int", False), ("d", "Date", False))
    document = contract(
        source_entry(fields=(("id", "Int", False), a, b, d)),
        source_entry("later", fields=(a, b, d, ("v", "Int", False))),
    )
    query = joined(tmp_path / "p", body, header, document)

    def days(*numbers: int) -> Any:
        return pa.array([date(2026, 1, n) for n in numbers], pa.date32())

    left = pa.table(
        {"id": [1, 2, 3], "a": [1, 2, 1], "b": [2, 1, 1], "d": days(5, 5, 5)}
    )
    right = pa.table(
        {
            "a": [1, 1, 2, 1],
            "b": [2, 2, 1, 1],
            "d": days(1, 3, 4, 6),
            "v": [10, 11, 20, 30],
        }
    )
    inputs = _inputs(pa, "orders", "later", orders=left, later=right)
    handle = execution.execute(query, route="duckdb_arrow", access=inputs, premise=None)
    with handle as result:
        rows = [
            tuple(row.values())
            for batch in result
            for row in pa.record_batch(batch).to_pylist()
        ]
    # Order 3's prices of its first key alone (days 1 and 3) and of its second
    # alone (day 4) are earlier; its one price of both keys (day 6) is later.
    assert sorted(rows) == [(1, 11), (2, 20), (3, None)]


@pytest.mark.parametrize("staged", (False, True))
def test_asof_after_a_left_join_bounds_its_keys_by_the_unmatched_rows_too(
    tmp_path: Path, staged: bool
) -> None:
    """The earlier rows of an asof JOIN after a `left join` are all that
    JOIN's rows, those without a match included: an order without a buyer,
    the latest of its key, still finds the latest price at or before it."""
    pa = _engine()
    header = """shape Order:
    id: Int
    a: Int
    d: Date

shape Buyer:
    id: Int

shape Price:
    a: Int
    d: Date
    v: Int
    price_key = unique(a, d)

source orders: Order = duckdb.arrow("orders")
source buyers: Buyer = duckdb.arrow("buyers")
source later: Price = duckdb.arrow("later")
"""
    body = """table result:
    from orders
    left join buyers on buyers.id == orders.id
    asof left join later on orders.a == later.a and orders.d >= later.d
    select id = orders.id, buyer = buyers.id, v = later.v
"""
    if staged:
        body = _staged(body, "id, a, d")
    key, a, d = (("id", "Int", False), ("a", "Int", False), ("d", "Date", False))
    document = contract(
        source_entry(fields=(key, a, d)),
        source_entry("buyers", fields=(key,)),
        source_entry("later", fields=(a, d, ("v", "Int", False))),
    )
    query = joined(tmp_path / "p", body, header, document)

    def days(*numbers: int) -> Any:
        return pa.array([date(2026, 1, n) for n in numbers], pa.date32())

    tables = {
        "orders": pa.table({"id": [1, 2], "a": [1, 1], "d": days(5, 2)}),
        "buyers": pa.table({"id": [2]}),
        "later": pa.table({"a": [1, 1], "d": days(1, 4), "v": [7, 8]}),
    }
    inputs = _inputs(pa, *tables, **tables)
    handle = execution.execute(query, route="duckdb_arrow", access=inputs, premise=None)
    with handle as result:
        rows = [
            tuple(row.values())
            for batch in result
            for row in pa.record_batch(batch).to_pylist()
        ]
    # Order 1 has no buyer and key 1's latest time, day 5: its price is day 4's.
    assert sorted(rows) == [(1, None, 8), (2, 2, 7)]


def test_the_first_delivery_of_each_event_and_its_rate_are_one_statement(
    tmp_path: Path,
) -> None:
    """The first delivery of each event (a `qualify` of `row_number`), joined
    to the latest rate of its currency at or before its time, then the buys
    with an amount, in one statement: a rate at the event's time is chosen, a
    later one is not, and a `None` currency matches none."""
    pa = _engine()
    header = """shape Event:
    event_id: Int
    event_time: Timestamp
    kind: Text
    currency: Text | None
    amount_cents: Int | None
    ingest_id: Int
    delivery_key = unique(ingest_id)

shape Rate:
    currency: Text
    rate_time: Timestamp
    usd_per_unit: Decimal(12, 6)
    rate_key = unique(currency, rate_time)

source events: Event = duckdb.arrow("events")
source rates: Rate = duckdb.arrow("rates")
"""
    body = """query first:
    from events
    select event_id, event_time, kind, currency, amount_cents
    qualify row_number() window(partition by event_id order by ingest_id) == 1

query result:
    from first
    let r = rates
    asof left join r on first.currency == r.currency and first.event_time >= r.rate_time
    where:
        first.kind == "buy"
        first.amount_cents is not None
    select:
        event_id = first.event_id
        rate_time = r.rate_time
        usd_cents = first.amount_cents * r.usd_per_unit
    order by event_id
"""
    event_fields = (
        ("event_id", "Int", False),
        ("event_time", "Timestamp", False),
        ("kind", "Text", False),
        ("currency", "Text", True),
        ("amount_cents", "Int", True),
        ("ingest_id", "Int", False),
    )
    rate_fields = (
        ("currency", "Text", False),
        ("rate_time", "Timestamp", False),
        ("usd_per_unit", "Decimal(12, 6)", False),
    )
    document = contract(
        source_entry("events", event_fields), source_entry("rates", rate_fields)
    )
    query = joined(tmp_path / "p", body, header, document)
    assert "ASOF LEFT JOIN" in json.loads(query.emission)["sql"]  # pyright: ignore[reportArgumentType]

    def day(n: int) -> datetime:
        return datetime(2026, 1, n)

    rows = (
        (1, day(10), "buy", "EUR", 999, 2),
        (1, day(10), "buy", "EUR", 100, 1),
        (2, day(5), "buy", "EUR", 200, 3),
        (3, day(10), "view", "EUR", None, 4),
        (4, day(10), "buy", None, 50, 5),
        (5, day(1), "buy", "USD", 70, 6),
        (6, day(10), "buy", "EUR", None, 7),
    )
    types = (pa.int64(), pa.timestamp("us"), pa.string(), pa.string(), pa.int64())
    events = pa.table(
        {
            name: pa.array([row[k] for row in rows], type=(*types, pa.int64())[k])
            for k, (name, _, _) in enumerate(event_fields)
        }
    )
    rates = pa.table(
        {
            "currency": pa.array(["EUR", "EUR", "EUR", "USD"]),
            "rate_time": pa.array(
                [day(4), day(5), day(11), day(2)], pa.timestamp("us")
            ),
            "usd_per_unit": pa.array(
                [Decimal("1.1"), Decimal("1.2"), Decimal("9"), Decimal("1")],
                pa.decimal128(12, 6),
            ),
        }
    )
    inputs = _inputs(pa, "events", "rates", events=events, rates=rates)
    handle = execution.execute(query, route="duckdb_arrow", access=inputs, premise=None)
    with handle as result:
        got = [
            tuple(row.values())
            for batch in result
            for row in pa.record_batch(batch).to_pylist()
        ]
    assert got == [
        (1, day(5), Decimal("120")),
        (2, day(5), Decimal("240")),
        (4, None, None),
        (5, None, None),
    ]


def test_a_float_join_key_matches_minus_zero_and_zero(tmp_path: Path) -> None:
    """Pietto's `==` on the JOIN key: -0.0 matches 0.0, and each value keeps
    its sign."""
    pa = _engine()
    body = (
        "table result:\n    from orders\n"
        "    inner join customers on orders.price == customers.rate\n"
        "    select:\n        id = orders.id\n        price = orders.price\n"
        "        rate = customers.rate\n"
    )
    query = joined(tmp_path / "p", body)
    handle = execution.execute(
        query,
        route="duckdb_arrow",
        access=_inputs(pa, "orders", "customers"),
        premise=None,
    )
    with handle as result:
        rows = [r for batch in result for r in pa.record_batch(batch).to_pylist()]
    found = sorted(
        (r["id"], math.copysign(1, r["price"]), math.copysign(1, r["rate"]))
        for r in rows
    )
    assert found == [(2, -1, -1), (3, 1, 1), (5, 1, -1)]


def test_arithmetic_and_typed_keys_run_over_join_rows(tmp_path: Path) -> None:
    """Arithmetic over LEFT JOIN rows is NULL where the joined side has no
    match or a NULL operand, and a `Date` key joins equal days."""
    pa = _engine()
    document = narrowed(joined_contract())
    body = (
        "table result:\n    from orders\n"
        "    left join customers on orders.amount == customers.id\n"
        "    select:\n        id = orders.id\n        s = orders.amount + customers.id\n"
        "        r = customers.rate * orders.price\n"
    )
    query = joined(tmp_path / "arith", body, document=document)
    rows = ((1, 5, "a", True, 1.5), (2, 10, None, False, -0.0), (3, 7, "z", True, 2.0))
    access = _inputs(pa, "orders", "customers", orders=orders(pa, rows))
    handle = execution.execute(query, route="duckdb_arrow", access=access, premise=None)
    with handle as result:
        got = [r for batch in result for r in pa.record_batch(batch).to_pylist()]
    assert sorted(got, key=lambda r: r["id"]) == [
        {"id": 1, "s": 10, "r": 0.75},
        {"id": 2, "s": 20, "r": None},
        {"id": 3, "s": None, "r": None},
    ]
    header = TYPED_HEADER + 'source later: Event = duckdb.arrow("later")\n'
    document = contract(
        source_entry(fields=TYPED_FIELDS), source_entry("later", TYPED_FIELDS)
    )
    body = (
        "table result:\n    from orders\n"
        "    inner join later on orders.day == later.day\n"
        "    select:\n        id = orders.id\n        other = later.id\n"
    )
    query = joined(tmp_path / "day", body, header, document)
    at, cost, big = datetime(2024, 1, 1), Decimal("1.00"), Decimal("0")
    days = (date(2024, 1, 1), date(2024, 2, 29), None)
    left = events(pa, tuple((k, day, at, cost, big) for k, day in enumerate(days)))
    right = events(
        pa, tuple((10 + k, day, at, cost, big) for k, day in enumerate(days))
    )
    access = (
        execution.DuckDBArrowInput("orders", left),
        execution.DuckDBArrowInput("later", right),
    )
    handle = execution.execute(query, route="duckdb_arrow", access=access, premise=None)
    with handle as result:
        got = [r for batch in result for r in pa.record_batch(batch).to_pylist()]
    assert sorted((r["id"], r["other"]) for r in got) == [(0, 10), (1, 11)]


def test_arithmetic_over_a_chain_of_joins_is_null_on_its_left_joined_read(
    tmp_path: Path,
) -> None:
    """Each JOIN's kind decides the nullability of arithmetic over its own
    read: NULL rows come only from a LEFT JOIN's read, before or after an
    INNER JOIN, and the result check finds each column as documented."""
    pa = _engine()
    body = (
        "table result:\n    from orders\n"
        "    {0} join customers on customers.id == orders.amount\n"
        "    {1} join buyers on buyers.id == orders.id\n"
        "    select:\n        id = orders.id\n"
        "        c = customers.id + orders.id\n        b = buyers.id + orders.id\n"
    )
    rows = ((1, 5, "a", True, 1.5), (2, 10, None, False, 0.0))
    rows += ((3, 7, "z", True, 2.0), (5, 7, "y", False, 1.0))
    access = _inputs(pa, "orders", "customers", orders=orders(pa, rows))
    for kinds, expected in (
        (("inner", "left"), [(1, 6, 2), (2, 12, None)]),
        (("left", "inner"), [(1, 6, 2), (5, None, 10)]),
    ):
        root = tmp_path / "_".join(kinds)
        query = joined(root, body.format(*kinds), document=narrowed(joined_contract()))
        handle = execution.execute(
            query, route="duckdb_arrow", access=access, premise=None
        )
        with handle as result:
            got = [r for batch in result for r in pa.record_batch(batch).to_pylist()]
        assert sorted((r["id"], r["c"], r["b"]) for r in got) == expected, kinds


def test_the_inputs_must_name_each_relation_once(
    joined_query: execution.CompiledQuery,
    projection_query: execution.CompiledQuery,
) -> None:
    """Check 3 takes one input or a tuple of inputs; check 8 each input's
    name and table; check 9 the names, which must be exactly the relation
    names that the query reads, each once."""
    pa = _pyarrow()
    query = joined_query
    arguments: dict[str, Any] = {"parameters": {"least": 0}}
    schema = ("PIE-R1002", "source_schema_mismatch")
    for access, refused in (
        (_inputs(pa, "orders", "customers", "orders"), schema),
        (_inputs(pa, "orders"), schema),
        (_inputs(pa, "orders")[0], schema),
        ((), schema),
        (_inputs(pa, "orders", "customers", "more", more=orders(pa)), schema),
        (
            list(_inputs(pa, "orders", "customers")),
            ("PIE-R1002", "access_type_mismatch"),
        ),
        (
            (*_inputs(pa, "orders"), ("customers", customers(pa))),
            ("PIE-R1002", "access_type_mismatch"),
        ),
        (
            (*_inputs(pa, "orders"), execution.DuckDBArrowInput("", customers(pa))),
            ("PIE-R1002", "access_not_admitted"),
        ),
        (
            (*_inputs(pa, "orders"), execution.DuckDBArrowInput("customers", object())),
            ("PIE-R1002", "access_not_admitted"),
        ),
    ):
        assert _refusal(query, access=access, **arguments) == refused, access
    single = projection_query
    rows, _handle_ = run(pa, single, orders(pa))
    handle = execution.execute(
        single, route="duckdb_arrow", access=_inputs(pa, "orders"), premise=None
    )
    with handle as result:
        assert [r for b in result for r in pa.record_batch(b).to_pylist()] == rows


def test_the_capture_checks_each_later_input_as_it_checks_the_first(
    tmp_path: Path,
) -> None:
    """Steps 3 and 4 of the capture check every input against its read, not
    only the first: a later input of another Arrow type, an `Int` outside
    the `int_range` that rule 7c's proof reads, a NULL in a non-null field,
    a `Float` that is not finite, a `Text` beyond its characters, or a
    `Date`, `Timestamp` or `Decimal` outside its interval, is refused before
    any session, each cause by its own word."""
    pa = _engine()

    def refused(name: str) -> tuple[str, str]:
        if name == "null in a non-null field":
            return ("PIE-R1002", "source_null_found")
        types = ("int32", "large_string", "float32", "timestamp_ns", "decimal_scale")
        problem = "schema_mismatch" if name in types else "value_out_of_range"
        return ("PIE-R1002", f"source_{problem}")

    body = (
        "table result:\n    from orders\n"
        "    inner join customers on customers.name == orders.note\n"
        "    select:\n        id = orders.id\n        s = orders.amount + customers.id\n"
    )
    query = joined(tmp_path / "p", body, document=narrowed(joined_contract()))
    first = orders(pa, ((1, 5, "a", True, 1.5),))
    later = customers(pa, ((7, "a", 0.5),))
    columns = {"id": 0, "name": 1, "rate": 2}
    forged = {
        "int32": ("id", pa.array([7], pa.int32())),
        "large_string": ("name", pa.array(["a"], pa.large_string())),
        "float32": ("rate", pa.array([0.5], pa.float32())),
        "beyond the int_range": ("id", pa.array([5000], pa.int64())),
        "below the int_range": ("id", pa.array([-1001], pa.int64())),
        "null in a non-null field": ("name", pa.array([None], pa.string())),
        "NaN": ("rate", pa.array([math.nan])),
        "-Inf": ("rate", pa.array([-math.inf])),
        "too many characters": ("name", pa.array(["a" * 101])),
    }
    for name, (column, array) in forged.items():
        table = later.set_column(columns[column], column, array)
        access = (
            execution.DuckDBArrowInput("orders", first),
            execution.DuckDBArrowInput("customers", table),
        )
        assert _refusal(query, access=access) == refused(name), name
    access = (
        execution.DuckDBArrowInput("orders", first),
        execution.DuckDBArrowInput("customers", later),
    )
    handle = execution.execute(query, route="duckdb_arrow", access=access, premise=None)
    with handle as result:
        rows = [r for batch in result for r in pa.record_batch(batch).to_pylist()]
    assert rows == [{"id": 1, "s": 12}]
    header = TYPED_HEADER + 'source later: Event = duckdb.arrow("later")\n'
    document = contract(
        source_entry(fields=TYPED_FIELDS), source_entry("later", TYPED_FIELDS)
    )
    body = (
        "table result:\n    from orders\n"
        "    inner join later on orders.id == later.id\n"
        "    select:\n        id = orders.id\n        day = later.day\n"
        "        at = later.at\n        cost = later.cost\n"
    )
    query = joined(tmp_path / "typed", body, header, document)
    one = TYPED_ROWS[:1]
    at = pa.array([datetime(2024, 1, 1)])
    forged = {
        "timestamp_ns": ("at", at.cast(pa.timestamp("ns"))),
        "decimal_scale": ("cost", pa.array([Decimal("1")], pa.decimal128(12, 3))),
        "date_before_1000": ("day", pa.array([date(999, 12, 31)], pa.date32())),
        "timestamp_past_the_civil_end": (
            "at",
            pa.array([datetime(9999, 12, 31, 23, 59, 59, 500000)], pa.timestamp("us")),
        ),
        "decimal_beyond_its_precision": (
            "cost",
            _over(pa, 10**12, pa.decimal128(12, 2)),
        ),
    }
    for name, (column, array) in forged.items():
        access = (
            execution.DuckDBArrowInput("orders", events(pa, one)),
            execution.DuckDBArrowInput("later", events(pa, one, **{column: array})),
        )
        assert _refusal(query, access=access) == refused(name), name
    access = (
        execution.DuckDBArrowInput("orders", events(pa, one)),
        execution.DuckDBArrowInput("later", events(pa, one)),
    )
    handle = execution.execute(query, route="duckdb_arrow", access=access, premise=None)
    with handle as result:
        rows = [r for batch in result for r in pa.record_batch(batch).to_pylist()]
    assert [r["id"] for r in rows] == [1]


def test_aggregates_over_join_rows_check_every_declared_key(
    tmp_path: Path, joined_query: execution.CompiledQuery
) -> None:
    """D79.24: with an aggregate over JOIN rows, an input that breaks a
    declared `unique(...)` key is refused before any session; without an
    aggregate it is not checked."""
    pa = _engine()
    grouped = joined(tmp_path / "grouped", JOINED_GROUPED)
    rows = [
        r
        for batch in _joined_result(pa, grouped, _inputs(pa, "orders", "customers"))
        for r in pa.record_batch(batch).to_pylist()
    ]
    assert [(r["name"], r["n"], r["total"]) for r in rows] == [
        ("c", 1, 15),
        ("x", 1, 10),
    ]
    assert math.copysign(1, rows[1]["top"]) == -1
    twice = customers(pa, CUSTOMERS + ((5, "b", None),))
    access = _inputs(pa, "orders", "customers", customers=twice)
    assert _refusal(grouped, access=access, parameters={"least": 6}) == (
        "PIE-R1002",
        "source_key_duplicate",
    )
    execution.execute(
        joined_query,
        route="duckdb_arrow",
        access=access,
        premise=None,
        parameters={"least": 0},
    ).close()
    # Every declared key, not only the one a proof used: a second key on
    # `name` breaks where the first, on `id`, holds.
    header = JOINED_HEADER.replace(
        "    key = unique(id)\n", "    key = unique(id)\n    other = unique(name)\n"
    )
    keyed = joined(tmp_path / "keyed", JOINED_GROUPED, header)
    named = customers(pa, CUSTOMERS + ((99, "a", None),))
    access = _inputs(pa, "orders", "customers", customers=named)
    assert _joined_result(pa, grouped, access)
    assert _refusal(keyed, access=access, parameters={"least": 6}) == (
        "PIE-R1002",
        "source_key_duplicate",
    )
    handle = execution.execute(
        keyed,
        route="duckdb_arrow",
        access=_inputs(pa, "orders", "customers"),
        premise=None,
        parameters={"least": 6},
    )
    handle.close()


def test_an_aggregate_over_one_source_checks_no_declared_key(
    tmp_path: Path,
) -> None:
    """D79.24 checks declared keys only where an aggregate reads JOIN rows:
    over one source whose shape declares `unique(id)`, an input with a
    repeated id is read, and both of its rows counted."""
    pa = _engine()
    body = (
        "table result:\n    from orders\n    group by ok\n"
        "    select:\n        ok\n        n = count()\n"
    )
    query = joined(tmp_path / "p", body, KEYED_HEADER)
    rows = ((1, 5, "a", True, 1.5), (1, 6, "b", True, 2.0))
    access = _inputs(pa, "orders", orders=orders(pa, rows))
    handle = execution.execute(query, route="duckdb_arrow", access=access, premise=None)
    with handle as result:
        got = [r for batch in result for r in pa.record_batch(batch).to_pylist()]
    assert got == [{"ok": True, "n": 2}]


def test_a_sum_over_a_join_triangle_reads_each_order_once(tmp_path: Path) -> None:
    """One `on` that ties the JOIN's input to two earlier ones gives an order
    one customer and that customer one buyer, though every buyer stands
    beside every order before it."""
    pa = _engine()
    body = (
        "table result:\n    from orders\n    cross join buyers\n"
        "    inner join customers on orders.amount == customers.id "
        "and customers.id == buyers.id\n"
        "    select:\n        total = sum(orders.amount)\n"
        "        n = count(orders.id)\n"
    )
    query = joined(tmp_path / "p", body)
    handle = execution.execute(
        query,
        route="duckdb_arrow",
        access=_inputs(pa, "orders", "customers"),
        premise=None,
    )
    with handle as result:
        rows = [r for batch in result for r in pa.record_batch(batch).to_pylist()]
    amounts = [o[1] for o in ROWS if o[1] in {c[0] for c in CUSTOMERS}]
    assert rows == [{"total": sum(amounts), "n": len(amounts)}]


def _joined_result(pa: Any, query: Any, access: Any) -> list[Any]:
    handle = execution.execute(
        query,
        route="duckdb_arrow",
        access=access,
        premise=None,
        parameters={"least": 6},
    )
    with handle as result:
        return list(result)


def test_a_join_that_repeats_rows_stops_at_the_limit(tmp_path: Path) -> None:
    """D79.20: a JOIN of 1,000 by 1,000 rows on one value reads only the
    batches up to max_rows, then refuses the next one."""
    pa = _engine()
    body = (
        "table result:\n    from orders\n"
        "    inner join customers on orders.note == customers.name\n"
        "    select:\n        id = orders.id\n        other = customers.id\n"
    )
    query = joined(tmp_path / "p", body)
    many = orders(pa, ((1, 5, "a", True, 1.0),) * 1000)
    names = customers(pa, tuple((k, "a", None) for k in range(1000)))
    handle = execution.execute(
        query,
        route="duckdb_arrow",
        access=_inputs(pa, "orders", "customers", orders=many, customers=names),
        premise=None,
        limits=execution.ExecutionLimits(batch_rows=1000, max_rows=3000),
    )
    failure = _failed(handle)
    outcome = handle.outcome
    assert (failure.code, outcome.rows, outcome.batches) == ("PIE-R3004", 3000, 3)
    assert outcome.transaction == "UNKNOWN"


# Orders within -1000 to 1000: each order's parent is the order whose id is
# its amount; orders 1 and 4 share a parent, and order 3 has none.
PARENTED = (
    (1, 2, "a", True, 1.5),
    (2, 3, None, False, -0.0),
    (3, 9, "c", True, 2.0),
    (4, 2, None, True, 4.0),
)


def _rows(handle: Any) -> list[dict[str, Any]]:
    pa = _pyarrow()
    with handle as result:
        return [r for batch in result for r in pa.record_batch(batch).to_pylist()]


def test_a_self_join_on_a_nullable_key_matches_no_null(tmp_path: Path) -> None:
    """TWIN_JOINED's INNER JOIN on `note`: each order whose note is not None
    matches itself, filtered by the second read's price, and order 2, whose
    note is None and whose price -0.0 passes that filter, matches nothing,
    not even itself."""
    pa = _engine()
    query = joined(tmp_path / "p", TWIN_JOINED)
    handle = execution.execute(
        query,
        route="duckdb_arrow",
        access=execution.DuckDBArrowInput("orders", orders(pa)),
        premise=None,
    )
    expected = sorted(
        (a[0], b[0])
        for a in ROWS
        for b in ROWS
        if a[2] is not None and a[2] == b[2] and b[4] >= 0.0
    )
    assert sorted((r["id"], r["other"]) for r in _rows(handle)) == expected
    assert expected == [(1, 1), (3, 3), (5, 5)]


def test_a_self_join_that_aggregates_checks_the_key_of_each_read(
    tmp_path: Path,
) -> None:
    """D79.24 over both reads of one input: SELF_GROUPED's groups are the
    oracle's; an input that repeats a declared id is refused before any
    session, and the same input runs a self-join without an aggregate."""
    pa = _engine()
    grouped = joined(tmp_path / "grouped", SELF_GROUPED, KEYED_HEADER)
    access = execution.DuckDBArrowInput("orders", orders(pa, PARENTED))
    arguments: dict[str, Any] = {"parameters": {"least": 0}}
    handle = execution.execute(
        grouped, route="duckdb_arrow", access=access, premise=None, **arguments
    )
    rows = _rows(handle)
    # Parents: 1 and 4 have order 2 (not ok), 2 has order 3 (ok), 3 none.
    assert [(r["ok"], r["n"], r["total"], r["top"]) for r in rows] == [
        (None, 1, 9, None),
        (False, 2, 4, -0.0),
        (True, 1, 3, 2.0),
    ]
    assert math.copysign(1, rows[1]["top"]) == -1
    repeated = orders(pa, (*PARENTED, (4, 1, "d", True, 0.5)))
    access = execution.DuckDBArrowInput("orders", repeated)
    assert _refusal(grouped, access=access, **arguments) == (
        "PIE-R1002",
        "source_key_duplicate",
    )
    plain = joined(
        tmp_path / "plain", SELF_JOINED, KEYED_HEADER, narrowed(joined_contract())
    )
    handle = execution.execute(plain, route="duckdb_arrow", access=access, premise=None)
    assert len(_rows(handle)) == len(PARENTED) + 1


def test_join_keys_follow_the_physical_columns_of_each_capture(tmp_path: Path) -> None:
    """Two reads share a composite key, one changes its second column and
    one reads the same ordinals from a different input."""
    pa = _pyarrow()
    header = """shape Item:
    id: Int
    seq: Int
    key = unique(id, seq)
source base: Item = duckdb.arrow("shared")
source limited: Item = duckdb.arrow("shared")
source mapped: Item = duckdb.arrow("shared")
source later: Item = duckdb.arrow("later")
"""
    body = """query result:
    from base
    inner join limited on base.id == limited.id and base.seq == limited.seq
    inner join mapped on base.id == mapped.id and base.seq == mapped.seq
    inner join later on base.id == later.id and base.seq == later.seq
    select n = count()
"""
    fields = (("id", "Int", False), ("seq", "Int", False))
    base, limited, mapped = (
        source_entry(name, fields, "shared") for name in ("base", "limited", "mapped")
    )
    limited["fields"][0]["representation"]["domain"]["max"] = "2"
    mapped["fields"][0]["representation"]["domain"]["min"] = "1"
    mapped["fields"][1]["column"] = "alternate"
    document = contract(base, limited, mapped, source_entry("later", fields))
    query = joined(tmp_path / "p", body, header, document)

    # Each component repeats, but the complete keys are unique.
    valid = {"id": (1, 2, 2), "seq": (1, 1, 2)}
    shared = valid | {"alternate": valid["seq"]}

    def inputs(
        first: dict[str, tuple[int, ...]], second: dict[str, tuple[int, ...]]
    ) -> tuple[Any, ...]:
        return (
            execution.DuckDBArrowInput("shared", pa.table(first)),
            execution.DuckDBArrowInput("later", pa.table(second)),
        )

    execution.execute(
        query, route="duckdb_arrow", access=inputs(shared, valid), premise=None
    ).close()
    duplicate = (1, 1, 1)
    for read, access in {
        "base": inputs(shared | {"seq": duplicate}, valid),
        "mapped": inputs(shared | {"alternate": duplicate}, valid),
        "later": inputs(shared, valid | {"seq": duplicate}),
        "limited": inputs(shared | {"id": (1, 2, 3)}, valid),
        "mapped minimum": inputs(shared | {"id": (0, 2, 2)}, valid),
    }.items():
        ranged = read in ("limited", "mapped minimum")
        detail = "source_value_out_of_range" if ranged else "source_key_duplicate"
        assert _refusal(query, access=access) == ("PIE-R1002", detail), read


def test_each_operator_returns_the_oracle_bag_and_keeps_its_values(
    tmp_path: Path,
) -> None:
    """The oracle is computed in Python from the input before each run; an
    input-row permutation gives the same bag, and -0.0 keeps its sign bit."""
    pa = _engine()
    for position, (spelling, compare) in enumerate(OPERATORS.items()):
        query = compiled(tmp_path / str(position), filtered(spelling))
        for parameter in (-(2**63), 0, 10, 2**63 - 1):
            expected = bag(
                [{"id": r[0], "price": r[4]} for r in ROWS if compare(r[1], parameter)]
            )
            arguments = {"parameters": {"min_amount": parameter}}
            rows, handle = run(pa, query, orders(pa), **arguments)
            assert bag(rows) == expected, (spelling, parameter)
            assert handle.outcome.end == "COMPLETE"
            reversed_rows, _ = run(pa, query, orders(pa, ROWS[::-1]), **arguments)
            assert bag(reversed_rows) == expected
    rows, _ = run(
        pa,
        compiled(tmp_path / "eq", filtered("==")),
        orders(pa),
        parameters={"min_amount": 10},
    )
    assert (
        rows == [{"id": 2, "price": -0.0}] and math.copysign(1.0, rows[0]["price"]) < 0
    )
    rows, _ = run(pa, projection(tmp_path / "projection"), orders(pa))
    assert bag(rows) == bag([{"id": r[0], "note": r[2]} for r in ROWS])


def _and(a: bool | None, b: bool | None) -> bool | None:
    return False if a is False or b is False else None if None in (a, b) else True


def _or(a: bool | None, b: bool | None) -> bool | None:
    return True if a is True or b is True else None if None in (a, b) else False


def _not(a: bool | None) -> bool | None:
    return None if a is None else not a


def _eq(a: Any, b: Any) -> bool | None:
    return None if a is None or b is None else a == b


def _predicated(row: tuple[Any, ...], p: dict[str, Any]) -> bool:
    """PREDICATED's `where` over one row in three-valued logic."""
    id_, amount, note, ok, price = row
    first = _and(p["low"] <= amount, _not(_eq(note, p["label"])))
    second = _and(ok == p["flag"], price < p["cap"])
    third = _and(_and(amount != p["low"], note is None), id_ > -3)
    return _or(_or(first, second), third) is True


PREDICATED_PARAMETERS = (
    {"label": "a", "low": 10, "flag": True, "cap": 0.0},
    {"label": "", "low": -(2**63), "flag": False, "cap": -0.5},
    {"label": "é", "low": 2**63 - 1, "flag": True, "cap": 2.5},
    {"label": "c", "low": 5, "flag": False, "cap": -1.0},
)


def test_distinct_values_keep_nulls_and_negative_zero(tmp_path: Path) -> None:
    pa = _engine()
    body = (
        "table result:\n    from orders\n    select distinct note, price\n"
        "    order by note\n    limit 3\n"
    )
    query = compiled(tmp_path / "p", body)
    data = ((1, 1, None, True, -0.0), (2, 1, "é", False, 0.0), (3, 2, "é", True, -0.0))
    rows, _ = run(pa, query, orders(pa, data * 2))
    assert rows == [{"note": "é", "price": 0.0}, {"note": None, "price": -0.0}]
    assert math.copysign(1, rows[1]["price"]) == -1


def test_count_distinct_skips_any_null_component(tmp_path: Path) -> None:
    pa = _engine()
    body = (
        "table result:\n    from orders\n"
        "    select n = count_distinct(note), pairs = count_distinct(note, price)\n"
    )
    query = compiled(tmp_path / "p", body)
    data = (
        (1, 1, None, True, 1.0),
        (2, 1, "é", True, -0.0),
        (3, 1, "é", False, 0.0),
        (4, 1, "é", True, 2.0),
        (5, 1, "é ", True, 2.0),
    )
    for subset, n, pairs in (((), 0, 0), (data[:1], 0, 0), (data * 2, 2, 3)):
        rows, handle = run(pa, query, orders(pa, subset))
        assert rows == [{"n": n, "pairs": pairs}]
        assert pa.schema(handle) == pa.schema(
            [pa.field(label, pa.int64(), nullable=False) for label in ("n", "pairs")]
        )


def test_distinct_tuple_in_having_and_order(tmp_path: Path) -> None:
    pa = _engine()
    body = (
        "table result:\n    from orders\n    group by ok\n"
        "    select ok, n = count_distinct(price, note)\n"
        "    having n > 0\n    order by n\n"
    )
    rows, _ = run(pa, compiled(tmp_path / "p", body), orders(pa, ROWS * 2))
    assert rows == [{"ok": False, "n": 1}, {"ok": True, "n": 3}]


def test_direct_filters_keep_sql_three_valued_logic(tmp_path: Path) -> None:
    pa = _engine()
    body = (
        "query result(hi: Int):\n    from orders\n"
        "    where ok and id <= amount <= hi and id in (1, 3, None)\n"
        "    select id\n    order by id\n"
    )
    query = compiled(tmp_path / "p", body)
    rows, _ = run(pa, query, orders(pa), parameters={"hi": 15})
    assert rows == [{"id": 1}, {"id": 3}]
    negated = compiled(tmp_path / "q", body.replace("id in", "id not in"))
    assert run(pa, negated, orders(pa), parameters={"hi": 15})[0] == []


@pytest.mark.parametrize(
    "value",
    (
        "any(o.amount == orders.id for o in orders)",
        "any(Pays(o, orders) for o in orders)",
    ),
)
def test_a_let_that_is_one_any_keeps_each_row_once(tmp_path: Path, value: str) -> None:
    pa = _engine()
    body = f"""relationship Pays(left: Order, right: Order): left.amount == right.id

table result:
    from orders
    let found = {value}
    where found or id > 3
    select id, found, missing = not found
"""
    # Three rows have the amount 3: the rows of id 3 come once each.
    data = (
        (1, 3, None, True, 0.0),
        (3, 3, "a", True, 0.0),
        (3, 3, "a", True, 0.0),
        (4, 1, "b", True, 0.0),
        (2, 1, "c", True, 0.0),
    )
    rows, _ = run(pa, compiled(tmp_path / "p", body), orders(pa, data))
    assert bag(rows) == [
        (("id", 1), ("found", True), ("missing", False)),
        (("id", 3), ("found", True), ("missing", False)),
        (("id", 3), ("found", True), ("missing", False)),
        (("id", 4), ("found", False), ("missing", True)),
    ]


def test_text_calls_keep_nulls_unicode_spaces_and_empty_text(tmp_path: Path) -> None:
    pa = _engine()
    body = """table result:
    from orders
    select:
        n = len(note)
        cleaned = trim(note)
        lo = lower(note)
        hi = upper(note)
        piece = substr(note, 2, 2)
        changed = replace(note, "é", "'a")
        title = concat(note, "!", note)
        blank = concat(note, None)
        found = contains(note, "é")
        head = starts_with(note, "a")
        tail = ends_with(note, "e")
    order by id
"""
    notes = (None, "", "  é👀 ", "\tadvice\t", "ace")
    data = tuple((k, 0, text, False, 0.0) for k, text in enumerate(notes))
    rows, _ = run(pa, compiled(tmp_path / "p", body), orders(pa, data))
    assert all(v is None for v in rows[0].values())
    for row, text in zip(rows[1:], notes[1:], strict=True):
        assert text is not None
        assert row == dict(
            n=len(text),
            cleaned=text.strip(" "),
            lo=text.lower(),
            hi=text.upper(),
            piece=text[1:3],
            changed=text.replace("é", "'a"),
            title=f"{text}!{text}",
            blank=None,
            found="é" in text,
            head=text.startswith("a"),
            tail=text.endswith("e"),
        )


def test_lpad_does_not_shorten_text_and_comparisons_project_nulls(
    tmp_path: Path,
) -> None:
    pa = _engine()
    body = """table result:
    from orders
    select:
        padded = lpad(note, 3, "😄")
        original = lpad(note, -1, "x")
        same = note == "é"
        signed = amount < id
    order by id
"""
    notes = (None, "", "é", "aé👀z")
    data = tuple((k, 1, text, False, 0.0) for k, text in enumerate(notes))
    rows, _ = run(pa, compiled(tmp_path / "p", body), orders(pa, data))
    for k, row in enumerate(rows):
        text = notes[k]
        assert row == dict(
            padded=None if text is None else text.rjust(3, "😄"),
            original=text,
            same=None if text is None else text == "é",
            signed=1 < k,
        )


COUNTS = """query result(start: Int, length: Int, width: Int, fill: Text, back: Int,
        before: Int, most: Int):
    from orders
    select:
        id
        part = substr(note, start, length)
        padded = lpad(note, width, fill)
        earlier = lag(id, back) window(order by id)
        low = min(id) window(order by id rows before preceding)
    order by id
    limit most
"""
COUNT_NAMES = ("start", "length", "width", "fill", "back", "before", "most")


def test_a_bound_count_reads_as_its_literal(tmp_path: Path) -> None:
    pa = _engine()
    query = compiled(tmp_path / "p", COUNTS)
    notes = ("a", None, "aé👀z")
    data = tuple((k, 1, text, False, 0.0) for k, text in enumerate(notes))
    top = 2**63 - 1
    for values in (
        (1, 1, 3, "😄", 1, 1, 9),
        (2, 2**31 - 1, 0, "x", 0, 0, 2),
        (2**31 - 1, 0, -(2**31), "x", 2, top, top),
        (1, 1, 1, "x", 1, 1, 0),
    ):
        start, length, width, fill, back, before, most = values
        rows, _ = run(
            pa,
            query,
            orders(pa, data),
            parameters=dict(zip(COUNT_NAMES, values, strict=True)),
        )
        assert (
            rows
            == [
                dict(
                    id=k,
                    part=None if text is None else text[start - 1 : start - 1 + length],
                    padded=None if text is None else text.rjust(width, fill),
                    earlier=k - back if k >= back else None,
                    low=max(0, k - before),
                )
                for k, text in enumerate(notes)
            ][:most]
        )


def test_a_count_outside_its_place_is_refused_before_the_engine(
    tmp_path: Path,
) -> None:
    pa = _engine()
    query = compiled(tmp_path / "p", COUNTS)
    access = execution.DuckDBArrowInput("orders", orders(pa))
    held = dict(zip(COUNT_NAMES, (1, 0, 0, "x", 0, 0, 0), strict=True))
    for name, *refused in (
        ("start", 0, 2**31),
        ("length", -1, 2**31),
        ("width", 2**31),
        ("fill", "", "xy", 1),
        ("back", -1, 2**63),
        ("before", -1, 2**63, None),
        ("most", -1, 2**63, True),
    ):
        ordinal = COUNT_NAMES.index(name)
        tag = "Text" if name == "fill" else "Int"
        for value in refused:
            parameters = {**held, name: value}
            assert _refusal(query, access=access, parameters=parameters) == (
                "PIE-R1006",
                f"parameter_value_mismatch:{ordinal}:{tag}",
            ), (name, value)


WINDOW_VALUES = {
    "Int": (-5, 5, None),
    "Text": ("aé", ""),
    "Bool": (False,),
    "Float": (-0.0, 0.5),
    "Date": (date(2024, 2, 29),),
    "Timestamp": (datetime(2024, 2, 29, 23, 59, 59, 499999),),
    "Decimal(9, 2)": (Decimal("-12.50"),),
}


@pytest.mark.parametrize("declared", sorted(WINDOW_VALUES))
def test_a_window_value_is_the_bound_parameter(tmp_path: Path, declared: str) -> None:
    """The value of a window function is a value, not a count: it binds below 0 too."""
    pa = _engine()
    query = compiled(
        tmp_path / "p",
        f"query result(k: {declared} | None):\n    from orders\n    select:\n"
        "        id\n        first = first_value(k) window(order by id)\n"
        "        earlier = lag(k, 1) window(order by id)\n    order by id\n",
    )
    data = tuple((k, k, None, False, 0.0) for k in range(3))
    for value in WINDOW_VALUES[declared]:
        rows, _ = run(pa, query, orders(pa, data), parameters={"k": value})
        assert [_bits(row["first"]) for row in rows] == [_bits(value)] * 3
        assert [_bits(row["earlier"]) for row in rows] == [
            _bits(None),
            _bits(value),
            _bits(value),
        ]


# (header, the lines of the query, the bound values, the literals in their place)
STAGED_PARAMETERS = {
    "filtered-window": (
        "low: Int, keep: Int",
        "    let ranked:\n        from orders\n        where amount > {low}\n"
        "        select:\n            id\n            note\n"
        "            place = row_number() window(order by amount desc)\n"
        "    from ranked\n    where place <= {keep}\n    select:\n        id\n"
        "        note\n        place\n",
        {"low": 5, "keep": 2},
        {"low": "5", "keep": "2"},
    ),
    "grouped-below": (
        "word: Text, least: Int",
        "    let groups:\n        from orders\n"
        "        where not starts_with(note, {word})\n        group by ok\n"
        "        select:\n            ok\n            rows = count()\n"
        "            dear = sum(1 for o in group if o.amount > {least})\n"
        "    from groups\n    where rows >= {least}\n    select:\n        ok\n"
        "        rows\n        dear\n        more = rows + {least}\n",
        {"word": "a", "least": 1},
        {"word": '"a"', "least": "1"},
    ),
    "read-twice": (
        "cost: Float, blank: Text",
        "    let picked:\n        from orders\n        select:\n            id\n"
        "            hit = same_value(price, {cost})\n"
        "            text = coalesce(note, {blank})\n    let other = picked\n"
        "    from picked\n    inner join other on other.id == picked.id\n    select:\n"
        "        id = picked.id\n        hit = other.hit\n        text = picked.text\n",
        {"cost": 0.0, "blank": "none"},
        {"cost": "0.0", "blank": '"none"'},
    ),
}


@pytest.mark.parametrize("case", sorted(STAGED_PARAMETERS))
def test_a_staged_statement_binds_a_parameter_as_its_literal(
    tmp_path: Path, case: str
) -> None:
    pa = _engine()
    header, lines, values, literals = STAGED_PARAMETERS[case]
    bound, _ = run(
        pa,
        compiled(
            tmp_path / "bound",
            f"query result({header}):\n" + lines.format(**{k: k for k in values}),
        ),
        orders(pa),
        parameters=values,
    )
    written = compiled(
        tmp_path / "written", "query result:\n" + lines.format(**literals)
    )
    assert bound
    assert bag(bound) == bag(run(pa, written, orders(pa))[0])


def test_scalar_nullability_conversion_and_choice(tmp_path: Path) -> None:
    pa = _engine()
    body = (
        "table result:\n    from orders\n    select:\n"
        '        v = coalesce(None, note, "none")\n        q = nullif(note, "")\n'
        "        missing = note is None\n        present = note is not None\n"
        '        eq = same_value(note, "a")\n        choice = price if ok else None\n'
        "        s = Text(amount)\n        n = Float(amount)\n        mag = abs(price)\n        i = sign(amount)\n"
        "    order by id\n"
    )
    rows, handle = run(pa, compiled(tmp_path / "p", body), orders(pa))
    assert [f.nullable for f in pa.schema(handle)] == [
        False,
        True,
        False,
        False,
        False,
        True,
        False,
        False,
        False,
        False,
    ]
    for row, (_, amount, note, ok, price) in zip(rows, ROWS, strict=True):
        assert row == dict(
            v="none" if note is None else note,
            q=note or None,
            missing=note is None,
            present=note is not None,
            eq=note == "a",
            choice=price if ok else None,
            s=str(amount),
            n=float(amount),
            mag=abs(price),
            i=1 if amount > 0 else -1,
        )


def test_boolean_calls_filter_nulls_and_keep_literal_percent(tmp_path: Path) -> None:
    pa = _engine()
    body = (
        "table result:\n    from orders\n"
        '    where starts_with(note, "%") or not same_value(note, note)\n'
        "    select id\n"
    )
    data = ((1, 0, "%é", False, 1.0), (2, 0, "", False, 1.0), (3, 0, None, True, 0.0))
    rows, _ = run(pa, compiled(tmp_path / "p", body), orders(pa, data))
    assert rows == [{"id": 1}]


def test_predicates_return_the_three_valued_oracle_bag(tmp_path: Path) -> None:
    """PREDICATED over ROWS for each parameter set, against its oracle in
    three-valued logic computed before the run, for both input orders."""
    pa = _engine()
    query = compiled(tmp_path / "p", PREDICATED)
    for parameters in PREDICATED_PARAMETERS:
        expected = bag(
            [{"id": r[0], "note": r[2]} for r in ROWS if _predicated(r, parameters)]
        )
        for rows in (ROWS, ROWS[::-1]):
            delivered, handle = run(pa, query, orders(pa, rows), parameters=parameters)
            assert bag(delivered) == expected, parameters
            assert handle.outcome.end == "COMPLETE"


# Quotes, a backslash and multibyte text, both Int extremes, a negative zero
# and floats whose shortest decimal has an exponent, each written as a literal.
LITERAL_ROWS = (
    (1, 5, "it's", True, 1.5),
    (2, -(2**63), "a\\b", False, -0.0),
    (3, 2**63 - 1, "é€", True, 0.0),
    (4, 0, None, False, 0.000001),
    (5, 7, 'say "hi"', True, 0.1),
)
LITERAL_CELLS = (
    ("amount == -9223372036854775808", lambda r: r[1] == -(2**63)),
    ("amount == 9223372036854775807", lambda r: r[1] == 2**63 - 1),
    ("amount > -5 and amount < 6", lambda r: -5 < r[1] < 6),
    ("price == -0.0", lambda r: r[4] == 0.0),
    ("price == 0.000001 or price == 0.1", lambda r: r[4] in (0.000001, 0.1)),
    (r'''note == "it's" or note == "a\\b"''', lambda r: r[2] in ("it's", "a\\b")),
    ("note == 'say \"hi\"'", lambda r: r[2] == 'say "hi"'),
    ('note > "z"', lambda r: r[2] is not None and r[2] > "z"),
    ('not (note == "it\\\'s")', lambda r: r[2] is not None and r[2] != "it's"),
    ("note is None or ok == False", lambda r: r[2] is None or not r[3]),
    ("not (note is None) and amount > 0", lambda r: r[2] is not None and r[1] > 0),
    ("ok != True and not (price > 0.05)", lambda r: not r[3] and not r[4] > 0.05),
)


def test_literals_return_the_oracle_bag(tmp_path: Path) -> None:
    pa = _engine()
    for position, (where, keep) in enumerate(LITERAL_CELLS):
        body = PROJECTION.replace("    select:", f"    where {where}\n    select:")
        query = compiled(tmp_path / str(position), body)
        expected = bag([{"id": r[0], "note": r[2]} for r in LITERAL_ROWS if keep(r)])
        for rows in (LITERAL_ROWS, LITERAL_ROWS[::-1]):
            delivered, _ = run(pa, query, orders(pa, rows))
            assert bag(delivered) == expected, where


GROUPED_ROWS = (
    (1, 5, "a", True, 1.5),
    (2, 10, None, False, -0.0),
    (3, 15, "a", True, 0.0),
    (4, -7, None, False, -1.0),
    (5, 20, "a", False, 2.5),
    (6, 1, "a\x00", True, 3.0),
)


def test_a_grouped_query_returns_the_oracle_bag(tmp_path: Path) -> None:
    """GROUPED's groups, aggregates and having against a Python oracle
    computed before each run, NULL keys forming one group and `'a'` and
    `'a\\0'` two; a sum outside signed 64 bits fails the statement, and an
    aggregate without group by gives one row over no rows."""
    pa = _engine()
    query = compiled(tmp_path / "grouped", GROUPED)
    groups: dict[tuple[Any, Any], list[tuple[Any, ...]]] = {}
    for row in GROUPED_ROWS:
        groups.setdefault((row[2], row[3]), []).append(row)
    for minimum in (-(2**63), 15, 2**63 - 1):
        expected = bag(
            [
                {
                    "note": note,
                    "ok": ok,
                    "n": len(rows),
                    "filled": sum(r[2] is not None for r in rows),
                    "c1": sum(r[1] for r in rows),
                    "low": min(r[4] for r in rows),
                    "high": max(r[0] for r in rows),
                }
                for (note, ok), rows in groups.items()
                if sum(r[1] for r in rows) >= minimum
            ]
        )
        table = orders(pa, GROUPED_ROWS)
        rows, handle = run(pa, query, table, parameters={"min_total": minimum})
        assert bag(rows) == expected and handle.outcome.end == "COMPLETE"
    overflow = ((1, 2**63 - 1, "a", True, 0.0), (2, 1, "a", True, 0.0))
    handle = _handle(pa, query, orders(pa, overflow), parameters={"min_total": 0})
    failure = _failed(handle)
    assert (failure.code, failure.failure.phase) == ("PIE-R3003", "query")
    body = "table result:\n    from orders\n    select:\n        n = count()\n"
    rows, _ = run(pa, compiled(tmp_path / "global", body), orders(pa, ()))
    assert rows == [{"n": 0}]


# Order keys over ROWS, the rows' ids in the order PostgreSQL gives: NULL
# last ascending and first descending, Text by its bytes, -0.0 and 0.0 tied
# (broken by id), false before true, and the first rows within a limit.
ORDER_CELLS = (
    ("note desc\n        id", None, [2, 5, 3, 1, 4]),
    ("note\n        id", 3, [4, 1, 3]),
    ("price\n        id desc", None, [4, 5, 2, 1, 3]),
    ("ok\n        id desc", None, [4, 2, 5, 3, 1]),
    ("id", 0, []),
)


def test_ordered_queries_return_the_oracle_order(tmp_path: Path) -> None:
    """Each cell's ids in its order for both input orders, and ORDERED's
    groups in the oracle's order, sorted in Python before the run, cut to
    the first four of five."""
    pa = _engine()
    for position, (keys, limit, ids) in enumerate(ORDER_CELLS):
        body = PROJECTION + f"    order by:\n        {keys}\n"
        body += "" if limit is None else f"    limit {limit}\n"
        query = compiled(tmp_path / str(position), body)
        for rows in (ROWS, ROWS[::-1]):
            delivered, handle = run(pa, query, orders(pa, rows))
            assert [r["id"] for r in delivered] == ids, keys
            assert handle.outcome.end == "COMPLETE"
    rows = (*GROUPED_ROWS, (7, 2, "b", True, 4.0))
    groups: dict[tuple[Any, Any], list[tuple[Any, ...]]] = {}
    for row in rows:
        groups.setdefault((row[2], row[3]), []).append(row)
    expected = sorted(
        (
            {
                "note": note,
                "ok": ok,
                "n": len(members),
                "filled": sum(r[2] is not None for r in members),
                "c1": sum(r[1] for r in members),
                "low": min(r[4] for r in members),
                "high": max(r[0] for r in members),
            }
            for (note, ok), members in groups.items()
        ),
        key=lambda r: (-r["c1"], r["low"], r["note"] is None, r["note"] or ""),
    )
    query = compiled(tmp_path / "ordered", ORDERED)
    delivered, _ = run(pa, query, orders(pa, rows), parameters={"min_total": 0})
    assert len(expected) == 5 and delivered == expected[:4]


# A NUL at the start, in the middle and at the end, values of only NUL (the
# last at max_characters), values longer than DuckDB's 12 inline bytes, and
# the prefixes that a cut at the first NUL would collapse into.
NUL_NOTES = (
    "\0a",
    "a\0b",
    "a\0",
    "\0",
    "\0\0\0",
    "\0" * 100,
    "a",
    "",
    "é\0é",
    "abcdefghijkl\0mnopq",
    "abcdefghijk\0",
    None,
)


def test_a_nul_in_text_reaches_duckdb_and_the_caller_unchanged(
    projection_query: execution.CompiledQuery, tmp_path: Path
) -> None:
    """The capture admits a NUL anywhere in a Text value, copies it as is,
    and the projection and the filtered query deliver every value byte for
    byte, each value distinct from its prefixes."""
    pa = _engine()
    rows = tuple((k, k % 3, note, True, 1.0) for k, note in enumerate(NUL_NOTES))
    table = orders(pa, rows)
    query = projection_query
    delivered, handle = run(pa, query, table)
    assert handle.outcome.end == "COMPLETE"
    assert bag(delivered) == bag([{"id": r[0], "note": r[2]} for r in rows])
    body = filtered("!=").replace("        price\n", "        note\n")
    delivered, handle = run(
        pa, compiled(tmp_path / "q", body), table, parameters={"min_amount": 1}
    )
    assert handle.outcome.end == "COMPLETE"
    assert bag(delivered) == bag(
        [{"id": r[0], "note": r[2]} for r in rows if r[1] != 1]
    )


def test_a_batch_is_charged_the_nbytes_its_consumer_imports(
    projection_query: execution.CompiledQuery,
) -> None:
    """Step 4 of the session on whichever install runs it: a batch carries
    a validity bitmap on every column, one without NULL included, and is
    charged its own `nbytes`, so `outcome.bytes` is the sum of what the
    consumer imports and a copy of a batch imports the same. The numbers
    are 0.2.3's on `orders`."""
    pa = _engine()
    for limits, nbytes in (
        (execution.ExecutionLimits(batch_rows=2), [27, 27, 16]),
        (execution.ExecutionLimits(), [66]),
    ):
        handle = _handle(pa, projection_query, limits=limits)
        with handle as result:
            delivered = list(result)
            batches = [pa.record_batch(batch) for batch in delivered]
            copies = [pa.record_batch(copy.copy(batch)) for batch in delivered]
        assert [b.nbytes for b in batches] == nbytes
        assert [b.nbytes for b in copies] == nbytes
        assert all(c.buffers()[0] is not None for b in batches for c in b.columns)
        assert handle.outcome.bytes == sum(nbytes)
    # The bound of one batch has its own word.
    limits = execution.ExecutionLimits(batch_bytes=65)
    failure = _failed(_handle(pa, projection_query, limits=limits))
    assert (failure.code, failure.detail) == ("PIE-R3004", "batch_limit_exceeded")
    # max_bytes 54 admits exactly the first two batches and refuses the third.
    limits = execution.ExecutionLimits(batch_rows=2, max_bytes=54)
    failure = _failed(_handle(pa, projection_query, limits=limits))
    assert (failure.code, failure.detail) == ("PIE-R3004", "resource_limit_exceeded")
    outcome = failure.outcome
    assert outcome is not None
    assert (outcome.batches, outcome.rows, outcome.bytes) == (2, 4, 54)


def test_the_extension_rebuilds_a_batch_only_from_a_live_pyarrow_batch(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """The extension's batch reconstructor (`ResultBatch.__reduce__`'s, which
    passes a PyArrow RecordBatch) imports through the Arrow C data interface,
    which trusts its producer: it takes only an exact `pyarrow.RecordBatch`
    (TypeError), and refuses a capsule pair already imported (ValueError) even
    from a producer posing as one, whose structs it would read after release,
    and one that releases its schema while handing out its array. A column's
    bitmap without a NULL stays when its null count is unknown (-1, which
    only such a producer writes: PyArrow's export counts)."""
    from pietto import _native

    pa = _pyarrow()
    rebuild = _native._result_batch
    data = pa.record_batch({"a": [1, 2, 3]})

    class Producer:
        def __init__(self, pair: Any) -> None:
            self.pair = pair

        def __arrow_c_array__(self, requested_schema: Any = None) -> Any:
            return self.pair

    only = "_result_batch takes a pyarrow.RecordBatch"
    for other in (Producer(data.__arrow_c_array__()), data.to_struct_array(), None):
        with pytest.raises(TypeError, match=only):
            rebuild(other, False)
    batch = rebuild(data, False)
    assert pa.record_batch(batch).equals(data)
    assert pa.record_batch(pickle.loads(pickle.dumps(batch))).equals(data)
    imported = data.__arrow_c_array__()
    pa.RecordBatch._import_from_c_capsule(*imported)  # moves both structs out
    fresh, taken = data.__arrow_c_array__(), data.__arrow_c_array__()
    monkeypatch.setattr(pa.lib, "RecordBatch", Producer)

    class Releasing:  # no tuple: item 1 runs Python that moves item 0 out
        def __getitem__(self, index: int) -> Any:
            if index == 0:
                return fresh[0]
            pa.Schema._import_from_c_capsule(fresh[0])
            return fresh[1]

    spent = [(imported, "ArrowSchema"), ((fresh[0], imported[1]), "ArrowArray")]
    spent.append((Releasing(), "ArrowSchema"))  # after the read of fresh[0] above
    for pair, struct in spent:
        with pytest.raises(ValueError, match=f"Cannot import released {struct}"):
            rebuild(Producer(pair), False)
    rebuild(Producer(taken), False)  # moves the array out; the schema is only read
    with pytest.raises(ValueError, match="Cannot import released ArrowArray"):
        rebuild(Producer(taken), False)
    pointer = ctypes.PYFUNCTYPE(ctypes.c_void_p, ctypes.py_object, ctypes.c_char_p)(
        ("PyCapsule_GetPointer", ctypes.pythonapi)
    )
    bitmap, values = pa.py_buffer(b"\x07"), pa.array([1, 2, 3]).buffers()[1]
    column = pa.Array.from_buffers(pa.int64(), 3, [bitmap, values])
    unknown = pa.record_batch([column], names=["a"]).__arrow_c_array__()
    # The struct's `children` at byte 48, the child's `null_count` at byte 8.
    children = ctypes.c_void_p.from_address(
        pointer(unknown[1], b"arrow_array") + 48
    ).value
    assert children is not None
    child = ctypes.c_void_p.from_address(children).value
    assert child is not None
    ctypes.c_int64.from_address(child + 8).value = -1
    kept = pa.record_batch(rebuild(Producer(unknown), False))
    assert kept.column(0).buffers()[0] is not None


def test_a_column_the_query_does_not_read_is_never_looked_up(
    projection_query: execution.CompiledQuery,
) -> None:
    """The capture finds the columns the query reads by name; another
    column's name, one that is not UTF-8 included (PyArrow's `field.name`
    raises on it), equals none of them and leaves the rows as they are."""
    pa = _engine()
    other = pa.array([0] * len(ROWS))
    table = orders(pa).append_column(pa.field(b"\xff", pa.int64()), other)
    rows, handle = run(pa, projection_query, table)
    assert handle.outcome.end == "COMPLETE" and len(rows) == len(ROWS)
    assert bag(rows) == bag(run(pa, projection_query, orders(pa))[0])


def test_a_result_wider_than_a_database_route_batch_is_delivered_whole(
    tmp_path: Path,
) -> None:
    """PIE-R1004 `LIMIT` for 65 fields is the PostgreSQL and MySQL routes'
    only (docs/execution.md, "Errors")."""
    pa = _engine()
    body = "table result:\n    from orders\n    select:\n" + "".join(
        f"        v{i} = id\n" for i in range(65)
    )
    rows, handle = run(pa, compiled(tmp_path / "p", body), orders(pa))
    assert bag(rows) == bag([{f"v{i}": row[0] for i in range(65)} for row in ROWS])
    assert handle.outcome.end == "COMPLETE"


# Arithmetic over optional operands whose Int range proves every product (3037000499 is
# the largest square root below 2^63), arithmetic and signs of both types.
PAIR = (
    ("id", "Int", False),
    ("a", "Int", True),
    ("b", "Int", True),
    ("x", "Float", True),
    ("y", "Float", True),
)
PAIR_HEADER = """shape Pair:
    id: Int
    a: Int | None
    b: Int | None
    x: Float | None
    y: Float | None

source orders: Pair = duckdb.arrow("orders")
"""
PAIR_BODY = """table result:
    from orders
    select:
        id
        s = a + b
        d = a - b
        m = a * b
        fs = x + y
        fd = x - y
        fm = x * y
        n = -x
        p = +x
"""
ROOT_63 = 3037000499
PAIR_ROWS = (
    (1, ROOT_63, ROOT_63, 1.5, 2.25),
    (2, -ROOT_63, ROOT_63, -0.0, 0.0),
    (3, None, 5, None, 1.0),
    (4, 0, -ROOT_63, 5e-324, 0.75),
    (5, 7, None, 2.2250738585072014e-308, 0.5),
    (6, -1, 1, 0.0, 1e-200),
    (7, 1, -1, 0.1, 0.2),
    (8, 2, 3, -0.0, -0.0),
)


def _pair(
    pa: Any,
    tmp_path: Path,
    body: str = PAIR_BODY,
    low: int = -ROOT_63,
    high: int = ROOT_63,
) -> tuple[Any, Any]:
    entry = source_entry(fields=PAIR)
    for field in entry["fields"][1:3]:
        field["representation"]["domain"].update(min=str(low), max=str(high))
    root = write(tmp_path / "p", body, contract(entry), PAIR_HEADER)
    query = checked(
        execution.compile_query(
            root,
            module="main.pietto",
            kind="table",
            name="result",
            dialect="duckdb",
            emission_contract="contract.json",
        )
    )
    types = (pa.int64(), pa.int64(), pa.int64(), pa.float64(), pa.float64())

    def table(rows: tuple[tuple[Any, ...], ...]) -> Any:
        return pa.table(
            {
                name: pa.array([row[k] for row in rows], type=types[k])
                for k, (name, _, _) in enumerate(PAIR)
            }
        )

    return query, table


def _bits(value: Any) -> Any:
    return value.hex() if type(value) is float else value


def test_checked_averages_sums_and_float_statistics(tmp_path: Path) -> None:
    pa = _engine()
    body = """table result:
    from orders
    select:
        mean_int = avg(a)
        mean = avg(x)
        total = sum(x)
        sample = variance(x)
        population = pvariance(x)
        deviation = stddev(x)
        spread = pstdev(x)
"""
    query, table = _pair(pa, tmp_path, body)
    missing = (1, None, None, None, None)
    for rows in ((), (missing,)):
        result, handle = run(pa, query, table(rows))
        assert len(result) == 1 and all(v is None for v in result[0].values())
        assert all(f.nullable and f.type == pa.float64() for f in pa.schema(handle))
    one = (2, 1, 0, -0.0, 0.0)
    result, _ = run(pa, query, table((one, missing)))
    assert result == [
        dict(
            mean_int=1.0,
            mean=0.0,
            total=0.0,
            sample=None,
            population=0.0,
            deviation=None,
            spread=0.0,
        )
    ]
    data = (missing, (2, -3, 0, -1.0, 0.0), (3, 4, 0, 3.0, 0.0), (4, 2, 0, 1.0, 0.0))
    expected = dict(
        mean_int=1.0,
        mean=1.0,
        total=3.0,
        sample=4.0,
        population=8 / 3,
        deviation=2.0,
        spread=math.sqrt(8 / 3),
    )
    for sample in (data, data[::-1]):
        result, _ = run(pa, query, table(sample))
        assert result[0] == pytest.approx(expected)


def test_int_average_rounds_before_accumulation_and_repeats_in_having(
    tmp_path: Path,
) -> None:
    pa = _engine()
    body = """table result:
    from orders
    where id > 0
    group by ok
    select ok, mean = avg(amount), s = sum(price)
    having mean >= 0.0
    order by mean
"""
    data = (
        (0, 1, None, True, 1.0),
        (1, -(2**63), None, True, 2.0),
        (2, 2**63 - 1, None, True, 3.0),
        (3, 2, None, False, 4.0),
    )
    rows, handle = run(pa, compiled(tmp_path / "p", body), orders(pa, data))
    assert rows == [dict(ok=True, mean=0.0, s=5.0), dict(ok=False, mean=2.0, s=4.0)]
    assert pa.schema(handle).field("mean").type == pa.float64()


@pytest.mark.parametrize(
    ("call", "second"),
    (("sum", 1.0), ("avg", 1.0), ("variance", -1.0), ("stddev", -1.0)),
)
def test_nonfinite_float_aggregates_fail_closed(
    tmp_path: Path, call: str, second: float
) -> None:
    pa = _engine()
    query = compiled(
        tmp_path / "p",
        f"table result:\n    from orders\n    select t = {call}(price)\n",
    )
    data = ((1, 0, None, True, 1e308), (2, 1, None, True, second * 1e308))
    failure = _failed(_handle(pa, query, orders(pa, data))).failure
    assert (failure.code, failure.detail) == ("PIE-R3003", "float_overflow")


def test_signed_int_division_and_remainder_follow_the_dividend(tmp_path: Path) -> None:
    pa = _engine()
    body = """table result:
    from orders
    select:
        pos = +a
        neg = -a
        quotient = a / -3
        rest = a % -3
        positive = a / 3
        remainder = a % 3
    order by id
"""
    query, table = _pair(pa, tmp_path, body)
    values = (7, -7, 0, None, -ROOT_63)
    data = tuple((k, x, None, None, None) for k, x in enumerate(values))
    rows, _ = run(pa, query, table(data))
    for row, x in zip(rows, values, strict=True):
        if x is None:
            assert all(v is None for v in row.values())
        else:
            q = (abs(x) // 3) * (-1 if x < 0 else 1)
            r = x - q * 3
            assert row == dict(
                pos=x, neg=-x, quotient=-q, rest=r, positive=q, remainder=r
            )


@pytest.mark.parametrize(
    "body",
    [
        "table result:\n    from orders\n    select id, q = a / b, r = a % b\n",
        "table base:\n    from orders\n    let q = a / b\n    let r = a % b\n"
        "    select id, q, r\n\ntable result:\n    from base\n    select id, q, r\n",
    ],
    ids=("projection", "stage"),
)
def test_int_division_by_a_field_follows_postgresql(tmp_path: Path, body: str) -> None:
    """A quotient truncates towards zero, a remainder has the dividend's sign,
    a NULL dividend over zero stays NULL, and a zero divisor fails."""
    pa = _engine()
    query, table = _pair(pa, tmp_path, body, -(2**63), 2**63 - 1)
    pairs = (
        (7, -2, -3, 1),
        (-7, 2, -3, -1),
        (-(2**63), 1, -(2**63), 0),
        (2**63 - 1, -1, 1 - 2**63, 0),
        (None, 0, None, None),
        (5, None, None, None),
    )
    data = tuple((k, a, b, None, None) for k, (a, b, _, _) in enumerate(pairs))
    rows, _ = run(pa, query, table(data))
    assert bag(rows) == bag(
        [{"id": k, "q": q, "r": r} for k, (_, _, q, r) in enumerate(pairs)]
    )
    for a, b, detail in ((1, 0, "int_division_by_zero"), (-(2**63), -1, None)):
        data = ((1, a, b, None, None),)
        failure = _failed(_handle(pa, query, table(data))).failure
        assert (failure.code, failure.detail) == ("PIE-R3003", detail)


def test_arithmetic_returns_the_oracle_values(tmp_path: Path) -> None:
    """Python's exact Int and binary64 results, the sign of every zero,
    subnormal products and NULL operands included, for both input orders."""
    pa = _engine()
    query, table = _pair(pa, tmp_path)

    def oracle(row: tuple[Any, ...]) -> dict[str, Any]:
        id_, a, b, x, y = row

        def both(f: Any, u: Any, v: Any) -> Any:
            return None if u is None or v is None else f(u, v)

        return {
            "id": id_,
            "s": both(operator.add, a, b),
            "d": both(operator.sub, a, b),
            "m": both(operator.mul, a, b),
            "fs": both(operator.add, x, y),
            "fd": both(operator.sub, x, y),
            "fm": both(operator.mul, x, y),
            "n": None if x is None else -x,
            "p": x,
        }

    expected = bag([{k: _bits(v) for k, v in oracle(r).items()} for r in PAIR_ROWS])
    for rows in (PAIR_ROWS, PAIR_ROWS[::-1]):
        delivered, _ = run(pa, query, table(rows))
        got = [{k: _bits(v) for k, v in row.items()} for row in delivered]
        assert bag(got) == expected


def test_a_float_result_outside_binary64_fails_the_statement(tmp_path: Path) -> None:
    """An infinity or a zero product of non-zero operands is never returned:
    the statement fails with PIE-R3003 and its own detail, and its text
    carries no hint, which only the documentation gives."""
    pa = _engine()
    query, table = _pair(pa, tmp_path)
    big, tiny = sys.float_info.max, 1e-200
    for x, y, detail in (
        (big, big, "float_overflow"),
        (-big, big, "float_overflow"),
        (1e200, 1e200, "float_overflow"),
        (tiny, tiny, "float_underflow"),
        (-tiny, tiny, "float_underflow"),
        (5e-324, 0.5, "float_underflow"),
    ):
        handle = _handle(pa, query, table(((1, 0, 0, x, y),)))
        failure = _failed(handle).failure
        assert (failure.code, failure.detail, failure.phase, failure.cause) == (
            "PIE-R3003",
            detail,
            "query",
            "InvalidInputException",
        )
        assert str(failure).endswith(", cause=InvalidInputException)")
        assert handle.outcome.end == "FAILED"
    # The first 2,048 rows read; the next row fails while its batch is read,
    # which raises the check's error as OSError, still named by its word.
    rows = tuple((k, 0, 0, 1.0, 1.0) for k in range(2048))
    handle = _handle(pa, query, table((*rows, (2048, 0, 0, big, big))))
    failure = _failed(handle).failure
    assert (failure.code, failure.detail, failure.phase, failure.cause) == (
        "PIE-R3003",
        "float_overflow",
        "query",
        "OSError",
    )
    # A + or a - alone, with no product beside it to fail the same rows.
    for value, x in (("fs = x + y", big), ("fd = x - y", -big)):
        body = f"table result:\n    from orders\n    select:\n        {value}\n"
        query, table = _pair(pa, tmp_path / value[:2], body)
        failure = _failed(_handle(pa, query, table(((1, 0, 0, x, big),)))).failure
        assert (failure.code, failure.detail) == ("PIE-R3003", "float_overflow")


STAGED_PAIR = """table base:
    from orders
    where x is not None
    select id, a, x, y

table result:
    from base
    select:
        id
        q = x / y
        m = (x - y) * x
        t = x if a > 0 else None
        c = coalesce(a, -1) * 2
"""


def test_staged_float_quotients_and_products_follow_postgres_float8(
    tmp_path: Path,
) -> None:
    """A staged block divides and multiplies as PostgreSQL's float8 does:
    Python's binary64 values, and a failure for a zero divisor (22012) and
    for a result outside binary64 or a non-zero quotient that rounds to 0
    (22003); a NULL dividend over a zero divisor stays NULL."""
    pa = _engine()
    query, table = _pair(pa, tmp_path, STAGED_PAIR)
    rows = (
        (1, 3, None, 7.5, 2.0),
        (2, -1, None, -0.0, 4.0),
        (3, None, None, 1.5, -0.5),
        (4, 2, None, 2.0, None),
        (5, 0, None, None, 0.0),
    )

    def oracle(id_: int, a: Any, x: Any, y: Any) -> dict[str, Any]:
        both = x is not None and y is not None
        return {
            "id": id_,
            "q": x / y if both else None,  # pyright: ignore[reportOptionalOperand]
            "m": (x - y) * x if both else None,  # pyright: ignore[reportOptionalOperand]
            "t": None if a is None or a <= 0 else x,
            "c": (-1 if a is None else a) * 2,
        }

    delivered, _ = run(pa, query, table(rows))
    expected = [oracle(i, a, x, y) for i, a, _, x, y in rows if x is not None]
    assert bag([{k: _bits(v) for k, v in r.items()} for r in delivered]) == bag(
        [{k: _bits(v) for k, v in r.items()} for r in expected]
    )
    big = sys.float_info.max
    for x, y, detail in (
        (1.0, 0.0, "float_division_by_zero"),
        (0.0, -0.0, "float_division_by_zero"),
        (big, 0.5, "float_overflow"),
        (5e-324, 4.0, "float_underflow"),
        (1e-200, 1e200, "float_underflow"),
    ):
        failure = _failed(_handle(pa, query, table(((1, 1, 0, x, y),)))).failure
        assert (failure.code, failure.detail, failure.phase) == (
            "PIE-R3003",
            detail,
            "query",
        )


_ALL = "table base:\n    from orders\n    select id, amount, note, ok, price\n\n"
_TOP = "table top:\n    from orders\n"
_FROM_TOP = "    limit 2\n\ntable result:\n    from top\n    select id\n"
_RANKED_ROWS = [
    {"ok": True, "n": 3, "high": 2**63 - 1, "again": 2**63 - 1},
    {"ok": False, "n": 2, "high": 10, "again": 10},
]
# The operands of set_read_in_part over ROWS; neither holds a row twice.
_BY_ID, _BY_AMOUNT = ({(r[3], r[k]) for r in ROWS} for k in (0, 1))
# Staged statements with a stage read once (inlined), one read twice (fenced),
# JOIN stages over a shared ranked stage on either side (fenced, in their
# written order), stages that drop the fields no later stage reads (a UNION ALL
# and an ordered limit too), and stages that keep every column (DISTINCT, a
# set other than UNION ALL, an ordering by position), with the rows the oracle
# gives over ROWS.
STAGED_ROWS = {
    "read_once": (
        "table result:\n    from orders\n    let q = price + price\n    select id, q\n",
        [{"id": r[0], "q": r[4] + r[4]} for r in ROWS],
    ),
    "read_twice": (
        _ALL + "table result:\n    union all base, base\n",
        [dict(zip(("id", "amount", "note", "ok", "price"), r)) for r in ROWS * 2],
    ),
    "shared_ranked_stage": (RANKED_JOINS, _RANKED_ROWS),
    "shared_on_the_left": (RANKED_FIRST, _RANKED_ROWS),
    "unread_fields": (
        _ALL + "table result:\n    from base\n    where ok\n    select id\n",
        [{"id": r[0]} for r in ROWS if r[3]],
    ),
    "distinct": (
        "table kinds:\n    from orders\n    select distinct ok, note\n\n"
        "table result:\n    from kinds\n    select n = count()\n",
        [{"n": len({(r[3], r[2]) for r in ROWS})}],
    ),
    "union_all_read_once": (
        _ALL + "table twice:\n    union all base, base\n\n"
        "table result:\n    from twice\n    select id\n",
        [{"id": r[0]} for r in ROWS * 2],
    ),
    "union_distinct": (
        set_read_in_part("union distinct"),
        [{"ok": ok} for ok, _ in _BY_ID | _BY_AMOUNT],
    ),
    "except_all": (
        set_read_in_part("except all"),
        [{"ok": ok} for ok, _ in _BY_ID - _BY_AMOUNT],
    ),
    "intersect_all": (
        set_read_in_part("intersect all"),
        [{"ok": ok} for ok, _ in _BY_ID & _BY_AMOUNT],
    ),
    "ordered_by_fields": (
        _TOP
        + "    select id, amount, note\n    order by amount desc, id\n"
        + _FROM_TOP,
        [{"id": r[0]} for r in sorted(ROWS, key=lambda r: (-r[1], r[0]))[:2]],
    ),
    "ordered_by_position": (
        _TOP + "    select id, k = id * 2\n    order by k desc\n" + _FROM_TOP,
        [{"id": r[0]} for r in sorted(ROWS, key=lambda r: -r[0])[:2]],
    ),
}


@pytest.mark.parametrize("case", STAGED_ROWS)
def test_staged_fences_and_pruned_columns_keep_the_rows(
    tmp_path: Path, case: str
) -> None:
    pa = _engine()
    body, expected = STAGED_ROWS[case]
    rows, handle = run(pa, compiled(tmp_path / "p", body), orders(pa))
    assert bag(rows) == bag(expected)
    assert handle.outcome.end == "COMPLETE"


def test_staged_float_sums_of_expressions_are_checked(tmp_path: Path) -> None:
    pa = _engine()
    body = (
        "table result:\n    from orders\n    group by a\n    select:\n        a\n"
        "        total = sum(x * y)\n        mean = avg(x - y)\n    order by a\n"
    )
    query, table = _pair(pa, tmp_path, body)
    rows = (
        (1, 1, 0, 1.5, 2.0),
        (2, 1, 0, -0.5, 4.0),
        (3, None, 0, 2.0, None),
        (4, 2, 0, 0.25, 0.25),
    )
    delivered, _ = run(pa, query, table(rows))
    assert delivered == [
        {"a": 1, "total": 1.0, "mean": -2.5},
        {"a": 2, "total": 0.0625, "mean": 0.0},
        {"a": None, "total": None, "mean": None},
    ]
    big = sys.float_info.max
    rows = ((1, 1, 0, big, 1.0), (2, 1, 0, big, 1.0))
    failure = _failed(_handle(pa, query, table(rows))).failure
    assert (failure.code, failure.detail) == ("PIE-R3003", "float_overflow")


def test_a_late_failure_keeps_whole_delivered_batches_and_the_route(
    tmp_path: Path,
) -> None:
    """Batches delivered before a statement fails stay delivered: whole
    batches of rows that precede the failing row, each once. Nothing after
    it arrives, the attempt ends FAILED and the next attempt is unaffected."""
    pa = _engine()
    body = (
        "table result:\n    from orders\n    select:\n        id\n        fs = x + y\n"
    )
    query, table = _pair(pa, tmp_path, body)
    # Enough rows before the failing one to pass the engine's result buffer,
    # so some batches arrive first; how many is not part of the contract.
    before, after = 1_000_000, 1_000
    zeros = pa.array([0] * (before + 1 + after), type=pa.int64())
    values = pa.array([1.0] * before + [sys.float_info.max] + [1.0] * after)
    data = pa.table(
        {
            "id": pa.array(range(before + 1 + after), type=pa.int64()),
            "a": zeros,
            "b": zeros,
            "x": values,
            "y": values,
        }
    )
    handle = _handle(pa, query, data)
    ids: list[int] = []
    sizes: list[int] = []
    with pytest.raises(execution.AttemptFailed) as failed:
        with handle as result:
            for batch in result:
                delivered = pa.record_batch(batch)
                assert set(delivered.column("fs").to_pylist()) == {2.0}
                sizes.append(delivered.num_rows)
                ids += delivered.column("id").to_pylist()
    failure = failed.value.failure
    assert (failure.code, failure.detail, failure.phase) == (
        "PIE-R3003",
        "float_overflow",
        "query",
    )
    assert ids and set(sizes) == {256}
    assert len(set(ids)) == len(ids) and max(ids) < before
    outcome = handle.outcome
    assert (outcome.end, outcome.source, outcome.delivery) == (
        "FAILED",
        "INCOMPLETE",
        "FAILED",
    )
    assert (outcome.rows, outcome.batches) == (len(ids), len(sizes))
    rows, again = run(pa, query, table(((1, 0, 0, 1.0, 1.0),)))
    assert rows == [{"id": 1, "fs": 2.0}] and again.outcome.end == "COMPLETE"


# Arithmetic over group keys: a NULL group, a -0.0 group and an Int square
# at the edge of its proved range; each group's key value is unambiguous.
GROUPED_PAIR = """table result:
    from orders
    group by a, x
    select:
        a
        x
        t = a * a
        f = x * x
        g = -x
        n = count()
"""
GROUPED_PAIR_ROWS = (
    (None, 1.5),
    (None, 1.5),
    (2, -0.0),
    (2, -0.0),
    (3, 0.0),
    (ROOT_63, None),
    (-ROOT_63, 2.5),
    (None, None),
)


def test_grouped_arithmetic_returns_the_oracle_values(tmp_path: Path) -> None:
    """Each group's keys, their Int and Float arithmetic and its count, the
    sign of every zero included; a key whose square underflows fails."""
    pa = _engine()
    query, table = _pair(pa, tmp_path, GROUPED_PAIR)
    counts: dict[tuple[Any, Any], int] = {}
    for key in GROUPED_PAIR_ROWS:
        counts[key] = counts.get(key, 0) + 1
    expected = bag(
        [
            {
                "a": _bits(a),
                "x": _bits(x),
                "t": None if a is None else a * a,
                "f": None if x is None else _bits(x * x),
                "g": None if x is None else _bits(-x),
                "n": n,
            }
            for (a, x), n in counts.items()
        ]
    )
    rows = tuple((k, a, 0, x, 0.0) for k, (a, x) in enumerate(GROUPED_PAIR_ROWS))
    delivered, _ = run(pa, query, table(rows))
    assert bag([{k: _bits(v) for k, v in row.items()} for row in delivered]) == expected
    handle = _handle(pa, query, table(((1, 1, 0, 1e-200, 0.0),)))
    failure = _failed(handle).failure
    assert (failure.code, failure.detail) == ("PIE-R3003", "float_underflow")


# Each tier 2 type at both ends of its interval, NULL where the field admits
# it, and Decimals that differ in their last digit.
BIG = Decimal("9999999999999999999999999999.9999999999")
TYPED_ROWS = (
    (
        1,
        date(1000, 1, 1),
        datetime(1000, 1, 1),
        Decimal("-9999999999.99"),
        BIG.copy_negate(),
    ),
    (
        2,
        date(9999, 12, 31),
        datetime(9999, 12, 31, 23, 59, 59, 499999),
        Decimal("9999999999.99"),
        BIG,
    ),
    (
        3,
        None,
        datetime(2024, 1, 1, 10, 0, 0, 500000),
        Decimal("0.12"),
        Decimal("1E-10"),
    ),
    (4, date(2024, 1, 1), datetime(2024, 1, 1), None, Decimal("0E-10")),
    (
        5,
        date(2023, 12, 31),
        datetime(2023, 12, 31, 23, 59, 59, 999999),
        Decimal("0.13"),
        Decimal("-1E-10"),
    ),
)
TYPED_NAMES = ("id", "day", "at", "cost", "big")


def test_decimal_products_widen_before_multiplying(tmp_path: Path) -> None:
    pa = _engine()
    body = """query result(k: Decimal(16, 4)):
    from orders
    select:
        doubled = cost + cost
        difference = cost - k
        squared = cost * cost
        scaled = cost * k
        amount = id * cost
        reversed = -cost
        whole = +big
    order by id
"""
    query = compiled(tmp_path / "p", body, typed=True)
    inputs = (
        (-(2**63), *TYPED_ROWS[0][1:]),
        *TYPED_ROWS[1:-1],
        (2**63 - 1, *TYPED_ROWS[-1][1:]),
    )
    k = Decimal("-999999999999.9999")
    rows, handle = run(pa, query, events(pa, inputs), parameters={"k": k})
    assert [f.type for f in pa.schema(handle)] == [
        pa.decimal128(p, s)
        for p, s in ((13, 2), (17, 4), (24, 4), (28, 6), (31, 2), (12, 2), (38, 10))
    ]
    with localcontext() as ctx:
        ctx.prec = 80
        for row, (identifier, _, _, cost, big) in zip(rows, inputs, strict=True):
            assert row["whole"] == big
            if cost is None:
                assert all(v is None for key, v in row.items() if key != "whole")
            else:
                assert row == dict(
                    doubled=cost + cost,
                    difference=cost - k,
                    squared=cost * cost,
                    scaled=cost * k,
                    amount=identifier * cost,
                    reversed=-cost,
                    whole=big,
                )


@pytest.mark.parametrize(
    "body",
    (
        "table result:\n    from orders\n    select id, v = {}\n    order by id\n",
        "table result:\n    from orders\n    let v = {}\n    where v != 0\n    select id, v\n"
        "    order by id\n",
    ),
    ids=("one_stage", "staged"),
)
def test_a_decimal_fails_only_for_a_value_past_its_type(
    tmp_path: Path, body: str
) -> None:
    """The type holds 38 digits where the exact result may need more: a value that
    fits is exact, and one that does not fails and is never rounded or wrapped."""
    pa = _engine()
    fits = (TYPED_ROWS[2], TYPED_ROWS[4])
    results = {
        "big + 1": (10, lambda row: row[4] + 1),
        "0 - big - id": (10, lambda row: -row[4] - row[0]),
        "big * 10": (10, lambda row: row[4] * 10),
        "big * cost": (12, lambda row: row[4] * row[3]),
        "big * (1 - cost)": (12, lambda row: row[4] * (1 - row[3])),
    }
    for number, (expression, (scale, exact)) in enumerate(results.items()):
        query = compiled(tmp_path / f"p{number}", body.format(expression), typed=True)
        rows, handle = run(pa, query, events(pa, fits))
        assert pa.schema(handle).field("v").type == pa.decimal128(38, scale)
        assert rows == [{"id": row[0], "v": exact(row)} for row in fits]
        past = (*TYPED_ROWS[1][:3], Decimal("-99.99"), BIG)
        failure = _failed(_handle(pa, query, events(pa, (fits[0], past)))).failure
        assert (failure.code, failure.detail, failure.phase) == (
            "PIE-R3003",
            "decimal_overflow",
            "query",
        ), expression


@pytest.mark.parametrize(
    ("expression", "digits", "expected"),
    (
        ("cost if id > 2 else 0", (12, 2), ("0.00", "0.12")),
        ("coalesce(cost, big)", (38, 10), ("9999999999.99", "0.12")),
        ("max(cost, 1)", (12, 2), ("9999999999.99", "1.00")),
        ("min(cost, big)", (38, 10), ("9999999999.99", "1E-10")),
        ("nullif(cost, id)", (21, 2), ("9999999999.99", "0.12")),
        # The second value is only compared, and 30 digits before its point fit no Decimal(38, 10).
        ("nullif(big, cost * cost * cost)", (38, 10), (str(BIG), "1E-10")),
        ("round(cost, 4)", (14, 4), ("9999999999.9900", "0.1200")),
        # The first `big` does not fit the type, and the conditional does not take it.
        (
            "cost if cost is not None else nullif(big, round(cost, 12))",
            (38, 12),
            ("9999999999.99", "0.12"),
        ),
    ),
)
def test_a_branch_of_decimals_has_one_type(
    tmp_path: Path,
    expression: str,
    digits: tuple[int, int],
    expected: tuple[str, str],
) -> None:
    pa = _engine()
    body = f"table result:\n    from orders\n    select v = {expression}\n    order by id\n"
    rows, handle = run(
        pa,
        compiled(tmp_path / "p", body, typed=True),
        events(pa, (TYPED_ROWS[1], TYPED_ROWS[2])),
    )
    assert pa.schema(handle).field("v").type == pa.decimal128(*digits)
    assert [row["v"] for row in rows] == [Decimal(value) for value in expected]


def test_temporal_and_decimal_calls_keep_exact_values(tmp_path: Path) -> None:
    pa = _engine()
    body = (
        "table result:\n    from orders\n    select:\n"
        "        y = year(day)\n        m = month(at)\n        d = day(at)\n"
        "        h = hour(at)\n        mi = minute(at)\n        dt = date_of(at)\n"
        '        part = date_trunc("month", day)\n        short = date_trunc("hour", at)\n'
        "        s = sign(cost)\n        x = abs(big)\n    order by id\n"
    )
    rows, handle = run(
        pa, compiled(tmp_path / "p", body, typed=True), events(pa, TYPED_ROWS)
    )
    assert pa.schema(handle).field("x").type == pa.decimal128(38, 10)
    for row, (_, day, at, cost, big) in zip(rows, TYPED_ROWS, strict=True):
        assert row == dict(
            y=day.year if day else None,
            m=at.month,
            d=at.day,
            h=at.hour,
            mi=at.minute,
            dt=at.date(),
            part=day.replace(day=1) if day else None,
            short=at.replace(minute=0, second=0, microsecond=0),
            s=None if cost is None else (cost > 0) - (cost < 0),
            x=big.copy_abs(),
        )


@pytest.mark.parametrize("join", ("inner", "left"))
def test_decimal_join_keeps_exact_matches_multiplicity_and_nulls(
    tmp_path: Path, join: str
) -> None:
    pa = _engine()
    header = TYPED_HEADER + 'source later: Event = duckdb.arrow("later")\n'
    document = contract(
        source_entry(fields=TYPED_FIELDS), source_entry("later", TYPED_FIELDS)
    )
    body = (
        "table result:\n    from orders\n"
        f"    {join} join later on later.big == orders.big and orders.cost == later.cost\n"
        "    select:\n        id = orders.id\n        other = later.id\n        amount = later.big\n"
    )
    query = joined(tmp_path / "p", body, header, document)
    # Only the last digit differs. A binary64 equality would add a match.
    near = Decimal("9999999999999999999999999999.9999999998")
    same = TYPED_ROWS[1]
    left = pa.concat_tables(
        [events(pa, TYPED_ROWS).slice(0, 2), events(pa, (same, *TYPED_ROWS[2:]))]
    )
    right = (
        TYPED_ROWS[0],
        same,
        same,
        (*same[:-1], near),
        (*TYPED_ROWS[2][:-2], Decimal("0.13"), Decimal("1E-10")),
        TYPED_ROWS[3],
    )
    for rows in (right, ()):
        handle = execution.execute(
            query,
            route="duckdb_arrow",
            access=(
                execution.DuckDBArrowInput("orders", left),
                execution.DuckDBArrowInput("later", events(pa, rows)),
            ),
            premise=None,
        )
        expected = []
        for a in left.to_pylist():
            matches = [
                b
                for b in rows
                if a["cost"] is not None and (a["cost"], a["big"]) == b[-2:]
            ]
            expected.extend(
                {"id": a["id"], "other": b[0], "amount": b[-1]} for b in matches
            )
            if not matches and join == "left":
                expected.append({"id": a["id"], "other": None, "amount": None})
        assert bag(_rows(handle)) == bag(expected)
        assert pa.schema(handle).field("amount") == pa.field(
            "amount", pa.decimal128(38, 10), nullable=join == "left"
        )


@pytest.mark.parametrize("other", (3, 4), ids=("cost", "big"))
@pytest.mark.parametrize("key", (0, 3), ids=("id", "cost"))
def test_decimal_join_keys_of_other_digits_match_exactly(
    tmp_path: Path, key: int, other: int
) -> None:
    pa = _engine()
    names = [name for name, _, _ in TYPED_FIELDS]
    body = (
        "table result:\n    from orders\n"
        f"    inner join later on orders.{names[key]} == later.{names[other]}\n"
        "    select:\n        id = orders.id\n        partner = later.id\n"
        "    order by orders.id, later.id\n"
    )
    header = TYPED_HEADER + 'source later: Event = duckdb.arrow("later")\n'
    document = contract(
        source_entry(fields=TYPED_FIELDS), source_entry("later", TYPED_FIELDS)
    )
    day, at = date(2026, 1, 1), datetime(2026, 1, 1)
    values = ("1", "2.5", "2.50", "9999999999.99", "2.49", None)
    left = [
        (k + 1, day, at, None if value is None else Decimal(value), BIG)
        for k, value in enumerate(values)
    ]
    near = ("1", "2.5000000001", "2.5", "9999999999.99", "4", BIG)
    right = [
        (k + 1, day, at, None if value is None else Decimal(value), Decimal(big))
        for k, (value, big) in enumerate(zip(values, near, strict=True))
    ]
    with execution.execute(
        joined(tmp_path / "p", body, header, document),
        route="duckdb_arrow",
        access=(
            execution.DuckDBArrowInput("orders", events(pa, left)),
            execution.DuckDBArrowInput("later", events(pa, right)),
        ),
        premise=None,
    ) as handle:
        rows = [row for batch in handle for row in pa.record_batch(batch).to_pylist()]
    assert rows == [
        {"id": a[0], "partner": b[0]}
        for a in left
        for b in right
        if a[key] is not None and a[key] == b[other]
    ]


def test_aggregating_a_decimal_join_checks_declared_keys_before_execution(
    tmp_path: Path,
) -> None:
    pa = _engine()
    header = TYPED_HEADER.replace(
        "    big: Decimal(38, 10)", "    big: Decimal(38, 10)\n    key = unique(big)"
    )
    body = (
        "table result:\n    from orders\n    let later = orders\n"
        "    inner join later on later.big == orders.big\n"
        "    select n = count()\n"
    )
    query = joined(
        tmp_path / "p", body, header, contract(source_entry(fields=TYPED_FIELDS))
    )
    assert _rows(_handle(pa, query, events(pa, TYPED_ROWS))) == [{"n": 5}]
    duplicate = events(pa, (*TYPED_ROWS, TYPED_ROWS[0]))
    assert _refusal(query, access=execution.DuckDBArrowInput("orders", duplicate)) == (
        "PIE-R1002",
        "source_key_duplicate",
    )


def test_decimal_sums_group_filter_order_and_keep_null_groups(tmp_path: Path) -> None:
    pa = _engine()
    body = (
        "table result:\n    from orders\n    where id > 0\n    group by id\n"
        "    select:\n        id\n        total = sum(cost)\n"
        "    order by:\n        total desc\n"
    )
    query = compiled(tmp_path / "p", body, typed=True)
    high = TYPED_ROWS[1]
    null = TYPED_ROWS[3]
    table = pa.concat_tables(
        [
            events(pa, (high, null, (0, *high[1:]))),
            events(pa, (high, TYPED_ROWS[0], (2, *null[1:]))),
        ]
    )
    rows, handle = run(pa, query, table)
    assert rows == [
        {"id": 4, "total": None},
        {"id": 2, "total": Decimal("19999999999.98")},
        {"id": 1, "total": Decimal("-9999999999.99")},
    ]
    assert pa.schema(handle).field("total") == pa.field("total", pa.decimal128(38, 2))
    assert run(pa, query, events(pa, ()))[0] == []


@pytest.mark.parametrize("precision,scale", ((1, 0), (1, 1), (19, 0), (38, 38)))
def test_decimal_sums_keep_scale_and_return_null_for_no_values(
    tmp_path: Path, precision: int, scale: int
) -> None:
    pa = _engine()
    kind = f"Decimal({precision}, {scale})"
    header = f'shape Line:\n    cost: {kind} | None\nsource orders: Line = duckdb.arrow("orders")\n'
    document = contract(source_entry(fields=(("cost", kind, True),)))
    query = joined(
        tmp_path / "p",
        "table result:\n    from orders\n    select total = sum(cost)\n",
        header,
        document,
    )
    edge = Decimal(f"{10**precision - 1}E-{scale}")
    for values, expected in (((), None), ((None,), None), ((edge, None), edge)):
        table = pa.table(
            {"cost": pa.array(values, type=pa.decimal128(precision, scale))}
        )
        rows, handle = run(pa, query, table)
        assert rows == [{"total": expected}]
        assert pa.schema(handle) == pa.schema(
            [pa.field("total", pa.decimal128(38, scale))]
        )


def test_projected_nullable_parameters_keep_all_carriers_and_sql_null(
    tmp_path: Path,
) -> None:
    pa = _engine()
    body = """query result(n: Int | None, s: Text | None, b: Bool | None, f: Float | None, d: Date | None, ts: Timestamp | None, k: Decimal(38, 38) | None):
    from orders
    select:
        exact = k
        given = n
        label = s
        flag = b
        ratio = f
        day = d
        stamp = ts
        equal = amount == n
        adjusted = price + f
"""
    query = compiled(tmp_path / "p", body)
    params = dict(
        n=5,
        s="été",
        b=False,
        f=0.0,
        d=date(2000, 2, 29),
        ts=datetime(2024, 2, 29, 23, 59, 59, 999999),
        k=Decimal("0." + "9" * 38),
    )
    one = orders(pa, ROWS[:1])
    rows, handle = run(pa, query, one, parameters=params)
    assert rows == [
        dict(
            exact=params["k"],
            given=5,
            label="été",
            flag=False,
            ratio=0.0,
            day=params["d"],
            stamp=params["ts"],
            equal=True,
            adjusted=1.5,
        )
    ]
    schema = pa.schema(handle)
    assert all(field.nullable for field in schema)
    assert schema.field("exact").type == pa.decimal128(38, 38)
    missing = dict.fromkeys(params)
    rows, handle = run(pa, query, one, parameters=missing)
    assert rows == [dict.fromkeys(schema.names)]
    assert pa.schema(handle) == schema
    filtered_query = compiled(
        tmp_path / "filter",
        body.replace("    select:", "    where amount == n\n    select:"),
    )
    assert run(pa, filtered_query, one, parameters=missing)[0] == []
    access = execution.DuckDBArrowInput("orders", one)
    assert _refusal(query, access=access, parameters={}) == (
        "PIE-R1006",
        "parameter_names_mismatch",
    )
    assert _refusal(query, access=access, parameters={**missing, "n": True}) == (
        "PIE-R1006",
        "parameter_value_mismatch:0:Int",
    )


def test_duckdb_decimal_parameter_matches_the_last_fractional_digit(
    tmp_path: Path,
) -> None:
    pa = _engine()
    query = joined(
        tmp_path / "p",
        """query result(k: Decimal(38, 38)):
    from orders
    where cost == k or cost is None
    select cost
""",
        """shape Line:
    cost: Decimal(38, 38) | None
source orders: Line = duckdb.arrow("orders")
""",
        contract(source_entry(fields=(("cost", "Decimal(38, 38)", True),))),
    )
    kind = pa.decimal128(38, 38)
    high = Decimal("0." + "9" * 38)
    near = Decimal("0." + "9" * 37 + "8")
    inputs = (high, near, high.copy_negate(), Decimal("1E-38"))
    # Neither the parameter nor the Arrow input may round to the interpreter's precision.
    with localcontext(prec=8):
        table = pa.table({"cost": pa.array((*inputs, None), type=kind)})
        for value in inputs:
            rows, handle = run(pa, query, table, parameters={"k": value})
            assert bag(rows) == bag([dict(cost=value), dict(cost=None)])
            assert pa.schema(handle) == table.schema
    for invalid in (None, Decimal("1"), Decimal("1E-39")):
        assert _refusal(
            query,
            access=execution.DuckDBArrowInput("orders", table),
            parameters={"k": invalid},
        ) == ("PIE-R1006", "parameter_value_mismatch:0:Decimal")


def test_decimal_sum_fails_on_final_or_intermediate_native_overflow(
    tmp_path: Path,
) -> None:
    pa = _engine()
    body = "table result:\n    from orders\n    select total = sum(big)\n"
    query = compiled(tmp_path / "p", body, typed=True)
    unit = Decimal("1E-10")
    for edge, step in ((BIG, unit), (BIG.copy_negate(), unit.copy_negate())):
        # The last sum fits mathematically but this reduction order exceeds HUGEINT.
        for values in ((edge, step), (edge, edge, edge.copy_negate())):
            table = events(
                pa,
                TYPED_ROWS[: len(values)],
                big=pa.array(values, type=pa.decimal128(38, 10)),
            )
            handle = _handle(pa, query, table)
            failure = _failed(handle).failure
            assert (failure.code, failure.phase, failure.detail) == (
                "PIE-R3003",
                "query",
                None,
            )
            assert "999999" not in str(failure)
            assert (handle.outcome.end, handle.outcome.rows) == ("FAILED", 0)
    rows, _ = run(pa, query, events(pa, TYPED_ROWS[:2]))
    assert rows == [{"total": Decimal("0E-10")}]


def _typed_rows(selected: tuple[str, ...] = TYPED_NAMES) -> list[dict[str, Any]]:
    return [
        {name: row[TYPED_NAMES.index(name)] for name in selected} for row in TYPED_ROWS
    ]


def test_typed_fields_round_trip_their_civil_and_decimal_extremes(
    tmp_path: Path,
) -> None:
    """Each value reaches the caller unchanged, as date32, timestamp[us]
    without a time zone and decimal128(p, s), with its compiled nullability."""
    pa = _engine()
    body = "table result:\n    from orders\n    select:\n" + "".join(
        f"        {name}\n" for name in TYPED_NAMES
    )
    query = compiled(tmp_path / "p", body, typed=True)
    rows, handle = run(pa, query, events(pa, TYPED_ROWS))
    assert bag(rows) == bag(_typed_rows())
    assert pa.schema(handle) == pa.schema(
        [
            pa.field("id", pa.int64(), nullable=False),
            pa.field("day", pa.date32()),
            pa.field("at", pa.timestamp("us"), nullable=False),
            pa.field("cost", pa.decimal128(12, 2)),
            pa.field("big", pa.decimal128(38, 10), nullable=False),
        ]
    )


def _lt(a: Any, b: Any) -> bool:
    return a is not None and a < b


# Each `where` of one comparison or test and its oracle over a row's values;
# a NULL operand makes a comparison unknown, which keeps no row.
TYPED_WHERES = (
    (
        'day >= "2024-01-01"',
        lambda r: r["day"] is not None and r["day"] >= date(2024, 1, 1),
    ),
    ('"1000-01-01" == day', lambda r: r["day"] == date(1000, 1, 1)),
    (
        'at < "2024-01-01 10:00:00.5"',
        lambda r: r["at"] < datetime(2024, 1, 1, 10, 0, 0, 500000),
    ),
    (
        'at == "9999-12-31 23:59:59.499999"',
        lambda r: r["at"] == datetime(9999, 12, 31, 23, 59, 59, 499999),
    ),
    ("cost > 0.125", lambda r: r["cost"] is not None and r["cost"] > Decimal("0.125")),
    ("cost == 0.120", lambda r: r["cost"] == Decimal("0.12")),
    ("cost != 0.13", lambda r: r["cost"] is not None and r["cost"] != Decimal("0.13")),
    ("cost <= -9999999999.99", lambda r: _lt(r["cost"], Decimal("-9999999999.98"))),
    ("big > 0.0000000001", lambda r: r["big"] > Decimal("1E-10")),
    ("big >= 0.0000000001", lambda r: r["big"] >= Decimal("1E-10")),
    ("big < 9999999999999999999999999999.9999999999", lambda r: r["big"] < BIG),
    ("big > -1", lambda r: r["big"] > -1),
    ("day is None", lambda r: r["day"] is None),
    ("cost is not None", lambda r: r["cost"] is not None),
)


def test_typed_comparisons_with_literals_return_the_oracle_bag(
    tmp_path: Path,
) -> None:
    """A Date or Timestamp beside a Text literal of its civil spelling, and a
    Decimal beside the exact decimal that a number literal writes."""
    pa = _engine()
    table = events(pa, TYPED_ROWS)
    for position, (where, oracle) in enumerate(TYPED_WHERES):
        body = (
            f"table result:\n    from orders\n    where {where}\n"
            "    select:\n        id\n"
        )
        query = compiled(tmp_path / str(position), body, typed=True)
        rows, _ = run(pa, query, table)
        expected = [{"id": r["id"]} for r in _typed_rows() if oracle(r)]
        assert bag(rows) == bag(expected), where


def test_typed_groups_and_order_return_the_oracle(tmp_path: Path) -> None:
    """`count`, `min` and `max` of each type per `Date` group, NULL first in
    descending order as on the PostgreSQL emitter, and `min` and `max` of a
    `Date` and a `Timestamp` over all rows as date32 and timestamp[us]."""
    pa = _engine()
    body = (
        "table result:\n    from orders\n    group by day\n    select:\n"
        "        day\n        first = min(at)\n        low = min(cost)\n"
        "        top = max(big)\n        n = count(cost)\n"
        "    order by:\n        day desc\n"
    )
    query = compiled(tmp_path / "p", body, typed=True)
    rows, _ = run(pa, query, events(pa, TYPED_ROWS + TYPED_ROWS[2:3]))
    days = sorted(_typed_rows(), key=lambda r: (r["day"] is not None, r["day"]))
    assert [r["day"] for r in rows] == [None, *(r["day"] for r in days[::-1][:-1])]
    assert rows[0] == {
        "day": None,
        "first": datetime(2024, 1, 1, 10, 0, 0, 500000),
        "low": Decimal("0.12"),
        "top": Decimal("1E-10"),
        "n": 2,
    }
    assert rows[2] == {
        "day": date(2024, 1, 1),
        "first": datetime(2024, 1, 1),
        "low": None,
        "top": Decimal("0E-10"),
        "n": 0,
    }
    body = (
        "table result:\n    from orders\n    select:\n"
        "        lo = min(day)\n        hi = max(day)\n        last = max(at)\n"
    )
    query = compiled(tmp_path / "extremes", body, typed=True)
    rows, handle = run(pa, query, events(pa, TYPED_ROWS))
    days = [r["day"] for r in _typed_rows() if r["day"] is not None]
    last = max(r["at"] for r in _typed_rows())
    assert rows == [{"lo": min(days), "hi": max(days), "last": last}]
    assert pa.schema(handle) == pa.schema(
        [("lo", pa.date32()), ("hi", pa.date32()), ("last", pa.timestamp("us"))]
    )


def _over(pa: Any, value: int, kind: Any) -> Any:
    """One decimal128 value of `kind` whose unscaled integer is `value`,
    which may have more digits than `kind`'s precision."""
    data = pa.py_buffer(value.to_bytes(16, "little", signed=True))
    return pa.Array.from_buffers(kind, 1, [None, data])


def test_the_capture_refuses_typed_columns_beyond_their_type_or_interval(
    tmp_path: Path,
) -> None:
    """Only date32, timestamp[us] without a time zone and decimal128 of the
    declared (p, s) are admitted, each inside its interval; every other type
    or value is refused before any session, a value by its own word."""
    pa = _pyarrow()
    body = "table result:\n    from orders\n    select:\n        id\n"
    query = compiled(tmp_path / "p", body, typed=True)
    one = TYPED_ROWS[:1]
    day, at = pa.array([date(2024, 1, 1)]), pa.array([datetime(2024, 1, 1)])
    forged = {
        "timestamp_ns": {"at": at.cast(pa.timestamp("ns"))},
        "timestamp_ms": {"at": at.cast(pa.timestamp("ms"))},
        "timestamp_utc": {"at": at.cast(pa.timestamp("us", tz="UTC"))},
        "timestamp_null": {"at": pa.array([None], pa.timestamp("us"))},
        "date64": {"day": day.cast(pa.date64())},
        "date_text": {"day": pa.array(["2024-01-01"])},
        "decimal_precision": {"cost": pa.array([Decimal("1")], pa.decimal128(13, 2))},
        "decimal_scale": {"cost": pa.array([Decimal("1")], pa.decimal128(12, 3))},
        "decimal256": {"cost": pa.array([Decimal("1")], pa.decimal256(12, 2))},
        "decimal_float": {"cost": pa.array([1.0])},
        "date_before_1000": {"day": pa.array([date(999, 12, 31)], pa.date32())},
        "date_beyond_9999": {
            "day": pa.array([2_932_897], pa.int32()).cast(pa.date32())
        },
        "timestamp_past_the_civil_end": {
            "at": pa.array(
                [datetime(9999, 12, 31, 23, 59, 59, 500000)], pa.timestamp("us")
            )
        },
        "timestamp_before_1000": {
            "at": pa.array(
                [datetime(999, 12, 31, 23, 59, 59, 999999)], pa.timestamp("us")
            )
        },
        "decimal_beyond_its_precision": {
            "cost": _over(pa, 10**12, pa.decimal128(12, 2))
        },
        "decimal_below_its_precision": {
            "big": _over(pa, -(10**38), pa.decimal128(38, 10))
        },
    }
    for name, columns in forged.items():
        access = execution.DuckDBArrowInput("orders", events(pa, one, **columns))
        ranged = name.startswith(("date_be", "timestamp_past", "timestamp_before"))
        detail = (
            "source_null_found"
            if name == "timestamp_null"
            else "source_value_out_of_range"
            if ranged or name.endswith("_its_precision")
            else "source_schema_mismatch"
        )
        assert _refusal(query, access=access) == ("PIE-R1002", detail), name
    edges = {
        "cost": _over(pa, 10**12 - 1, pa.decimal128(12, 2)),
        "big": _over(pa, -(10**38) + 1, pa.decimal128(38, 10)),
    }
    _handle(pa, query, events(pa, one, **edges)).close()


def test_other_entry_points_refuse_a_duckdb_query(
    filtered_query: execution.CompiledQuery, tmp_path: Path
) -> None:
    """No bundle, saved result, recovery, relay or job: each refuses before it
    builds or opens anything (the workspace below does not exist)."""
    query = filtered_query
    with pytest.raises(execution.RequestRejected) as refused:
        execution.export_bundle(query)
    assert (refused.value.code, refused.value.detail) == (
        "PIE-R1004",
        "bundle_dialect_not_admitted",
    )
    workspace = execution.WorkspaceRef(str(tmp_path / "absent"), "ws-" + "0" * 32)
    common: dict[str, Any] = {
        "operation": execution.new_operation(),
        "access": execution.DuckDBArrowInput("orders", object()),
        "premise": None,
        "limits": execution.ExecutionLimits(),
    }
    calls = {
        "save": lambda **k: execution.save(workspace, query, **k),
        "save_recoverable": lambda **k: execution.save_recoverable(
            workspace, query, source_requirements=(), **k
        ),
        "recover": lambda **k: execution.recover(
            workspace,
            job="j",
            generation="g",
            checkpoint=None,
            query=query,
            source_requirements=(),
            expected_pin="0" * 64,
            accepted_producer="x",
            accepted_compatibility="x",
            purpose="p",
            seconds=1,
            **k,
        ),
        "relay_live": lambda **k: execution.relay_live(
            workspace,
            query,
            sink_root=str(tmp_path / "sink"),
            expected_sink_identity="x",
            sink_namespace="x",
            sink_epoch=1,
            sink_retention="x",
            sink_budget_bytes=1,
            **k,
        ),
    }
    for name, call in calls.items():
        for selected, word in (
            ("duckdb_arrow", "route_not_admitted"),
            ("postgres_rows", "route_dialect_mismatch"),
        ):
            with pytest.raises(execution.RequestRejected) as refused:
                call(route=selected, **common)
            assert (refused.value.code, refused.value.detail) == (
                "PIE-R1003",
                word,
            ), (name, selected)
    assert not (tmp_path / "absent").exists() and not (tmp_path / "sink").exists()


def test_a_package_root_query_returns_its_schema_2_twins_rows(tmp_path: Path) -> None:
    """PC2.02: a schema-4 package root's query runs on the route and returns
    the rows of its schema-2 twin (the same module and contract)."""
    pa = _engine()
    twin = compiled(tmp_path / "twin")
    root = tmp_path / "root"
    compiled(root)
    source = (root / "main.pietto").read_bytes()
    package_tree._write_package_tree(
        root,
        package_tree._TreePackage(".", "demo", assets=(("main.pietto", source),)),
    )
    query = execution.compile_query(
        root,
        module="main.pietto",
        kind="query",
        name="result",
        dialect="duckdb",
        emission_contract="contract.json",
    )
    rows, _ = run(pa, query, orders(pa))
    assert rows and bag(rows) == bag(run(pa, twin, orders(pa))[0])


def test_the_existing_routes_keep_their_premises_and_refusals(tmp_path: Path) -> None:
    """`premise=None` is accepted on `duckdb_arrow` only."""
    query = execution.compile_query(
        api.write_example(tmp_path / "example"),
        module="main.pietto",
        kind="table",
        name="active_items",
        dialect="postgres",
        emission_contract="contract.json",
    )
    pg = execution.PostgresAccess("127.0.0.1", 5432, "d", "u", "p")
    duck = execution.DuckDBArrowInput("items", object())
    for selected, access, premise, expected in (
        ("postgres_rows", pg, None, ("PIE-R1001", "premise_missing")),
        ("postgres_adbc", pg, None, ("PIE-R1001", "premise_missing")),
        ("postgres_rows", duck, None, ("PIE-R1002", "access_type_mismatch")),
        ("duckdb_arrow", duck, None, ("PIE-R1003", "route_dialect_mismatch")),
        ("mysql_rows", duck, None, ("PIE-R1003", "route_dialect_mismatch")),
    ):
        assert (
            _refusal(query, route=selected, access=access, premise=premise) == expected
        )


def test_uuid_network_bytes_and_nullable_parameter_round_trip(tmp_path: Path) -> None:
    pa = _engine()
    document = contract(source_entry(fields=UUID_FIELDS))
    query = joined(tmp_path / "p", UUID_BODY, UUID_HEADER, document)
    target = UUID("804321ab-cdef-1278-abcd-12345678ffff")
    values = [None, UUID(int=0), target, UUID(int=2**128 - 1), target]
    raw = [None if v is None else v.bytes for v in values]
    table = pa.table(
        {
            "id": pa.array(range(len(raw)), type=pa.int64()),
            "uid": pa.chunked_array([raw[:2], raw[2:]], type=pa.binary(16)),
            "other": pa.array([target.bytes] * len(raw), type=pa.binary(16)),
        }
    )
    for parameter in (target, None):
        handle = _handle(
            pa,
            query,
            table,
            parameters={"chosen": parameter},
            limits=execution.ExecutionLimits(batch_rows=2),
        )
        with handle as result:
            batches = [pa.record_batch(batch) for batch in result]
        assert len(batches) >= 3
        assert handle.outcome.bytes == sum(batch.nbytes for batch in batches)
        rows = [row for batch in batches for row in batch.to_pylist()]
        schema = pa.schema(handle)
        for name, nullable in (("uid", True), ("other", False), ("given", True)):
            assert schema.field(name) == pa.field(name, pa.uuid(), nullable=nullable)
        assert rows == [
            dict(
                id=i,
                uid=v,
                other=target,
                given=parameter,
                equal=None if v is None or parameter is None else v == parameter,
                different=None if v is None else target != v,
                missing=v is None,
            )
            for i, v in enumerate(values)
        ]
    for index, (predicate, expected) in enumerate(
        (
            ("uid == chosen", [2, 4]),
            ("chosen != uid and uid is not None", [1, 3]),
            ("uid is None", [0]),
        )
    ):
        body = UUID_BODY.replace("    select:", f"    where {predicate}\n    select:")
        selected = joined(tmp_path / f"filter{index}", body, UUID_HEADER, document)
        rows, _ = run(pa, selected, table, parameters={"chosen": target})
        assert [row["id"] for row in rows] == expected
        if index == 0:
            assert run(pa, selected, table, parameters={"chosen": None})[0] == []
    optional = joined(tmp_path / "optional", UUID_OPTIONAL, UUID_HEADER, document)
    grouped = joined(
        tmp_path / "counts",
        UUID_FILTER + "    group by id\n    select id, n = count()\n    order by id\n",
        UUID_HEADER,
        document,
    )
    for chosen, minimum, ids in (
        (None, 0, [0, 1, 2, 3, 4]),
        (target, 2, [2, 4]),
        (target, 3, [4]),
        (UUID(int=1), 0, []),
    ):
        params = {"chosen": chosen, "min_id": minimum}
        rows, _ = run(pa, optional, table, parameters=params)
        assert rows == [
            dict(
                id=i,
                minimum=minimum,
                missing=chosen is None,
                supplied=chosen is not None,
            )
            for i in ids
        ]
        rows, _ = run(pa, grouped, table, parameters=params)
        assert rows == [dict(id=i, n=1) for i in ids]
    for value in (target.bytes, str(target)):
        assert _refusal(
            query,
            access=execution.DuckDBArrowInput("orders", table),
            parameters={"chosen": value},
        ) == ("PIE-R1006", "parameter_value_mismatch:0:UUID")
    for wrong in (
        pa.array(raw, type=pa.binary()),
        pa.array(raw, type=pa.uuid()),
        pa.array([b"x" * 15] * len(raw), type=pa.binary(15)),
    ):
        bad = table.set_column(1, "uid", wrong)
        assert _refusal(
            query,
            access=execution.DuckDBArrowInput("orders", bad),
            parameters={"chosen": target},
        ) == ("PIE-R1002", "source_schema_mismatch")


def test_binary_and_json_survive_capture_read_and_null_checks(tmp_path: Path) -> None:
    pa = _engine()
    document = contract(source_entry(fields=DATA_FIELDS))
    query = joined(tmp_path / "p", DATA_BODY, DATA_HEADER, document)
    payloads = [None, b"", b"\x00\xff", b"\xff", b"\x00"]
    other = [b"", b"", b"\x00\xff", b"\x00", b""]
    values = [
        None,
        "null",
        ' { "x": 1, "x": 2 } ',
        '"\\u03c0"',
        "[" + "9" * 5000 + "]",
    ]
    table = pa.table(
        {
            "id": pa.array(range(5), type=pa.int64()),
            "payload": pa.chunked_array([payloads[:2], payloads[2:]], type=pa.binary()),
            "other": pa.array(other, type=pa.binary()),
            "doc": pa.chunked_array([values[:3], values[3:]], type=pa.string()),
        }
    )
    access = execution.DuckDBArrowInput("orders", table)
    handle = execution.execute(
        query,
        route="duckdb_arrow",
        access=access,
        premise=None,
        limits=execution.ExecutionLimits(batch_rows=2),
    )
    with handle as result:
        batches = [pa.record_batch(batch) for batch in result]
    assert len(batches) >= 3
    for batch in batches:
        assert batch.schema.field("payload").type == pa.binary()
        assert batch.schema.field("doc").type == pa.string()
    rows = [row for batch in batches for row in batch.to_pylist()]
    assert rows == [
        {
            "id": i,
            "payload": p,
            "doc": v,
            "equal": None if p is None else p == q,
            "different": None if p is None else p != q,
            "no_data": p is None,
            "no_doc": v is None,
        }
        for i, (p, q, v) in enumerate(zip(payloads, other, values))
    ]
    filtered = DATA_BODY.replace(
        "    select:", "    where payload != other and doc is not None\n    select:"
    )
    different = joined(tmp_path / "different", filtered, DATA_HEADER, document)
    assert run(pa, different, table)[0] == rows[3:]
    no_doc = DATA_BODY.replace("    select:", "    where doc is None\n    select:")
    only_null = joined(tmp_path / "null", no_doc, DATA_HEADER, document)
    assert run(pa, only_null, table)[0] == rows[:1]
    # Check the whole selected column before a predicate can hide bad data.
    filtered = DATA_BODY.replace("    select:", "    where id == 0\n    select:")
    only_first = joined(tmp_path / "filtered", filtered, DATA_HEADER, document)
    for bad in ("", "{", "1 2", "[NaN]", '"a\x00b"'):
        wrong = table.set_column(
            3, "doc", pa.array(values[:-1] + [bad], type=pa.string())
        )
        assert _refusal(
            only_first, access=execution.DuckDBArrowInput("orders", wrong)
        ) == ("PIE-R1002", "source_value_out_of_range")
    for index, name, array in (
        (1, "payload", pa.array(payloads, type=pa.large_binary())),
        (2, "other", pa.array([""] * 5, type=pa.string())),
        (3, "doc", pa.array(values, type=pa.large_string())),
        (3, "doc", pa.array([b"null"] * 5, type=pa.binary())),
    ):
        wrong = table.set_column(index, name, array)
        assert _refusal(query, access=execution.DuckDBArrowInput("orders", wrong)) == (
            "PIE-R1002",
            "source_schema_mismatch",
        )


def test_bytes_key_compares_native_payloads_and_checks_declared_uniqueness(
    tmp_path: Path,
) -> None:
    pa = _engine()
    header = DATA_HEADER.replace(
        "    doc: Json | None", "    doc: Json | None\n    key = unique(other)"
    )
    body = """table result:
    from orders
    let more = orders
    inner join more on orders.payload == more.other
    select n = count()
"""
    document = contract(source_entry(fields=DATA_FIELDS))
    query = joined(tmp_path / "p", body, header, document)
    table = pa.table(
        {
            "id": pa.array([1, 2, 3]),
            "payload": pa.array([b"\xff", b"", None], type=pa.binary()),
            "other": pa.array([b"", b"\xff", b"\x00"], type=pa.binary()),
            "doc": pa.array([None, None, None], type=pa.string()),
        }
    )
    assert run(pa, query, table)[0] == [{"n": 2}]
    duplicate = pa.concat_tables([table, table.slice(1, 1)])
    assert _refusal(query, access=execution.DuckDBArrowInput("orders", duplicate)) == (
        "PIE-R1002",
        "source_key_duplicate",
    )


def test_native_regexp_matches_uses_ascii_digits_and_propagates_null(
    tmp_path: Path,
) -> None:
    pa = _engine()
    body = """query result(pattern: Text):
    from orders
    select id, hit = matches(note, pattern)
    order by id
"""
    query = joined(tmp_path / "p", body, HEADER, contract())
    # RE2 \d is ASCII, unlike the Unicode digit class in MySQL's ICU.
    table = orders(
        pa, note=pa.array(["letter2", "١", None, "", "3.14"], type=pa.string())
    )
    rows, _ = run(pa, query, table, parameters={"pattern": r"\d"})
    assert [row["hit"] for row in rows] == [True, False, None, False, True]
    # Positive lookahead is unsupported by RE2. The failure hides bound data.
    pattern = "letter(?=2)"
    failure = _failed(_handle(pa, query, table, parameters={"pattern": pattern}))
    assert (failure.code, failure.failure.phase) == ("PIE-R3003", "query")
    assert pattern not in str(failure)
    filtered = body.replace(
        "    select", "    where matches(note, pattern)\n    select"
    )
    admitted = joined(tmp_path / "f", filtered, HEADER, contract())
    rows, _ = run(pa, admitted, table, parameters={"pattern": "^[0-9]+"})
    assert rows == [{"id": 5, "hit": True}]


def test_window_peers_order_nulls_physical_frames_and_qualify(tmp_path: Path) -> None:
    pa = _engine()
    body = """table result:
    from orders
    select:
        id
        position = row_number() window(order by id)
        peer = rank() window(order by note)
        dense = dense_rank() window(order by note)
        fraction = percent_rank() window(order by note)
        upto = cume_dist() window(order by note)
        bucket = ntile(2) window(order by id)
        prev = lag(note) window(order by id)
        soon = lead(note, 1) window(order by id)
        top = first_value(note) window(order by id)
        rolling = sum(amount) window(order by id rows between 1 preceding and current row)
        members = count() window(partition by note)
        mean_value = avg(amount) window(partition by note)
    qualify:
        position <= 3
    order by id
"""
    query = compiled(tmp_path / "report", body)
    data = (
        (1, 10, "x", True, 0.0),
        (2, 20, None, True, 0.0),
        (3, 30, "x", False, 0.0),
        (4, 50, "a", True, 0.0),
    )
    expected = [
        (1, 1, 2, 2, 1 / 3, 0.75, 1, None, None, "x", 10, 2, 20.0),
        (2, 2, 4, 3, 1.0, 1.0, 1, "x", "x", "x", 30, 1, 20.0),
        (3, 3, 2, 2, 1 / 3, 0.75, 2, None, "a", "x", 50, 2, 20.0),
    ]
    for sample in (data, data[::-1], ()):
        rows, handle = run(pa, query, orders(pa, sample))
        assert [tuple(row.values()) for row in rows] == (expected if sample else [])
        assert pa.schema(handle).field("prev").nullable
        assert not pa.schema(handle).field("members").nullable


def test_window_aggregate_overflow_and_decimal_scale(tmp_path: Path) -> None:
    pa = _engine()
    for name, value in (("amount", 2**62), ("price", 1.0e308)):
        body = f"""table result:
    from orders
    select total = sum({name}) window(partition by ok)
"""
        query = compiled(tmp_path / name, body)
        pair = (1, value if name == "amount" else 0, None, True, float(value))
        assert _failed(_handle(pa, query, orders(pa, (pair, pair)))).code == "PIE-R3003"
    exact = compiled(
        tmp_path / "exact",
        """table result:
    from orders
    select:
        id
        prev = lag(cost) window(order by id)
        total = sum(cost) window(order by id rows between 1 preceding and current row)
    order by id
""",
        typed=True,
    )
    at = datetime(2024, 1, 1)
    data = (
        (1, None, at, Decimal("2.50"), Decimal("1")),
        (2, None, at, None, Decimal("2")),
    )
    rows, handle = run(pa, exact, events(pa, data))
    assert pa.schema(handle).field("prev").type == pa.decimal128(12, 2)
    assert pa.schema(handle).field("total").type == pa.decimal128(38, 2)
    assert [tuple(row.values()) for row in rows] == [
        (1, None, Decimal("2.50")),
        (2, Decimal("2.50"), Decimal("2.50")),
    ]


def test_group_generators_and_ordered_aggregates(tmp_path: Path) -> None:
    pa = _engine()
    header = HEADER.replace(
        "    price: Float", "    price: Float\n    key = unique(id)"
    )
    body = """table result:
    from orders
    select:
        n = sum(1 for o in group if o.note == "a")
        total = sum(o.amount for o in group if o.ok)
        some = any(o.note == "a" for o in group)
        every = all(o.note == "a" for o in group)
        earliest = first(note, order by id)
        latest = last(note, order by id)
        txt = string_agg(note, ",", order by id desc)
"""
    query = joined(tmp_path / "p", body, header, contract(source_entry()))
    data = (
        (1, 9, None, True, 0.0),
        (2, 20, "a", False, 0.0),
        (3, 30, "c", True, 0.0),
    )
    for sample, expected in (
        ((), (0, 0, False, True, None, None, None)),
        (data[1:2], (1, 0, True, True, "a", "a", "a")),
        (data[::-1], (1, 39, True, False, None, "c", "c,a")),
    ):
        rows, _ = run(pa, query, orders(pa, sample))
        assert [tuple(row.values()) for row in rows] == [expected]
    assert _refusal(
        query, access=execution.DuckDBArrowInput("orders", orders(pa, data * 2))
    ) == ("PIE-R1002", "source_key_duplicate")


@pytest.mark.parametrize(
    ("operation", "copies"),
    [
        ("union all", (4, 3, 2, 1)),
        ("union distinct", (1, 1, 1, 1)),
        ("intersect all", (2, 1, 0, 0)),
        ("intersect distinct", (1, 1, 0, 0)),
        ("except all", (0, 1, 2, 0)),
        ("except distinct", (0, 0, 1, 0)),
    ],
)
def test_staged_sets_preserve_nulls_duplicates_and_typed_columns(
    tmp_path: Path, operation: str, copies: tuple[int, ...]
) -> None:
    pa = _engine()
    body = f"""table accepted:
    from orders
    where ok
    select note, price
table rejected:
    from orders
    where not ok
    select note, price
table result:
    {operation}:
        from accepted
        from rejected
"""
    query = compiled(tmp_path / "p", body)
    keys = [(None, -0.0), ("x", 1.5), ("é", 9.0), ("é", 9.0)]
    data = tuple(
        (i, i, keys[i][0], keep, keys[i][1])
        for keep, ids in ((True, [0, 0, 1, 1, 2, 2]), (False, [0, 0, 1, 3]))
        for i in ids
    )
    expected = [
        dict(note=text, price=num)
        for (text, num), count in zip(keys, copies)
        for _ in range(count)
    ]
    for sample in (data, data[::-1], ()):
        rows, handle = run(pa, query, orders(pa, sample))
        assert bag(rows) == (bag(expected) if sample else [])
        assert all(
            math.copysign(1, row["price"]) == -1 for row in rows if row["note"] is None
        )
        assert pa.schema(handle).field("note").nullable


def test_staged_local_relation_and_membership_preserve_unknown(tmp_path: Path) -> None:
    pa = _engine()
    body = """query result:
    let subset:
        from orders
        where ok
        select note
    let totals:
        from subset
        select n = count()
    from orders
    where exists subset
    select:
        id
        present = note in subset
        missing = note not in subset
        n = scalar totals.n
    order by id
"""
    query = compiled(tmp_path / "project", body)
    data = ((1, 1, None, True, 0.0), (2, 2, "a", True, 1.0), (3, 3, "b", False, 2.0))
    rows, _ = run(pa, query, orders(pa, data))
    assert [tuple(row.values()) for row in rows] == [
        (1, None, None, 2),
        (2, True, False, 2),
        (3, None, None, 2),
    ]
    assert run(pa, query, orders(pa, data[-1:]))[0] == []


@pytest.mark.parametrize("negated", (False, True))
def test_staged_self_existence_uses_outer_row_and_never_multiplies(
    tmp_path: Path, negated: bool
) -> None:
    pa = _engine()
    body = f"""table result:
    from orders
    where {"not " if negated else ""}any(other.amount == orders.id for other in orders)
    select id
    order by id
"""
    query = compiled(tmp_path / "p", body)
    data = ((1, 3, "a", True, 1.0), (2, 3, None, True, 1.0), (3, 1, "c", False, 1.0))
    rows, _ = run(pa, query, orders(pa, data))
    assert [row["id"] for row in rows] == ([2] if negated else [1, 3])


def test_staged_derived_self_join_and_typed_values_match_by_ordinal(
    tmp_path: Path,
) -> None:
    pa = _engine()
    body = """query result:
    let picked:
        from orders
        select note, id
    from picked
    let other = picked
    left join other on picked.note == other.note
    select a = picked.id, b = other.id
"""
    query = compiled(tmp_path / "self", body)
    data = ((1, 3, "a", True, 1.0), (2, 3, None, True, 1.0), (3, 1, "a", False, 1.0))
    rows, handle = run(pa, query, orders(pa, data))
    assert pa.schema(handle).field("b").nullable
    assert bag(rows) == bag(
        [dict(a=a, b=b) for a in [1, 3] for b in [1, 3]] + [dict(a=2, b=None)]
    )
    seed = compiled(
        tmp_path / "values",
        """query result:
    let seed:
        values(id: Int | None, label: Text | None, price: Float | None, paid: Bool | None):
            1, "é", 1.5, True
            1, "é", 1.5, True
            2, None, None, False
            4, "missing", 3.0, True
            None, "unknown", -0.0, None
    from orders
    full join seed on orders.id == seed.id
    select a = orders.id, b = seed.id, label = seed.label, cost = seed.price, paid = seed.paid
""",
    )
    rows, handle = run(pa, seed, orders(pa, data))
    assert all(field.nullable for field in pa.schema(handle))
    assert bag(rows) == bag(
        [dict(a=1, b=1, label="é", cost=1.5, paid=True)] * 2
        + [
            dict(a=2, b=2, label=None, cost=None, paid=False),
            dict(a=3, b=None, label=None, cost=None, paid=None),
            dict(a=None, b=4, label="missing", cost=3.0, paid=True),
            dict(a=None, b=None, label="unknown", cost=-0.0, paid=None),
        ]
    )
    unknown = next(r for r in rows if r["label"] == "unknown")
    assert math.copysign(1, unknown["cost"]) < 0


@pytest.mark.parametrize(
    ("kind", "alone"),
    (
        ("inner", ()),
        ("left", ((3, None),)),
        ("right", ((None, 3),)),
        ("full", ((3, None), (None, 3))),
    ),
)
def test_same_value_joins_two_null_keys_and_two_zeros(
    tmp_path: Path, kind: str, alone: tuple[tuple[int | None, int | None], ...]
) -> None:
    pa = _engine()
    body = f"""query result:
    from orders
    let other = orders
    {kind} join other on same_value(orders.note, other.note) and same_value(other.price, orders.price) and orders.amount == other.id
    select a = orders.id, b = other.id
"""
    query = compiled(tmp_path / "p", body)
    data = (
        (1, 2, None, True, 0.0),
        (2, 1, None, True, -0.0),
        (3, 1, "a", True, 1.0),
    )
    rows, _ = run(pa, query, orders(pa, data))
    assert sorted((tuple(row.values()) for row in rows), key=repr) == sorted(
        ((1, 2), (2, 1), *alone), key=repr
    )


def test_staged_group_by_having_order_and_signed_sum(tmp_path: Path) -> None:
    pa = _engine()
    body = """table result:
    from orders
    group by note
    select:
        note
        total = sum(o.amount for o in group if o.ok)
    having total > 1
    order by total desc
    limit 2
"""
    query = compiled(tmp_path / "group", body)
    data = (
        (1, 1, "a", True, 1.0),
        (2, 3, "a", False, 1.0),
        (3, 4, "b", True, 1.0),
        (4, 5, None, True, 1.0),
        (5, -2, None, True, 1.0),
    )
    rows, _ = run(pa, query, orders(pa, data[::-1]))
    assert rows == [dict(note="b", total=4), dict(note=None, total=3)]
    over = ((1, 2**62, "a", True, 0.0),) * 2
    assert _failed(_handle(pa, query, orders(pa, over))).code == "PIE-R3003"
    aggregate = joined(
        tmp_path / "aggregate",
        "table result:\n    from orders\n    select total = sum(amount + id)\n",
        HEADER,
        narrowed(contract()),
    )
    assert run(pa, aggregate, orders(pa, data))[0] == [{"total": 26}]


def test_integer_range_offsets_follow_the_order_direction_and_keep_peers(
    tmp_path: Path,
) -> None:
    pa = _engine()
    query = joined(
        tmp_path / "frame",
        """table result:
    from orders
    select:
        id
        past = sum(id) window(order by amount range 2 preceding)
        future = sum(id) window(order by amount desc range 2 preceding)
        nearby = count() window(order by amount range between 2 preceding and 1 following exclude current row)
    order by id
""",
        HEADER,
        narrowed(contract()),
    )
    data = orders(
        pa, tuple((i, n, None, False, 0.0) for i, n in enumerate((1, 3, 3, 4, 7), 1))
    )
    rows, _ = run(pa, query, data)
    assert [tuple(row.values()) for row in rows] == [
        (1, 1, 6, 0),
        (2, 6, 9, 3),
        (3, 6, 9, 3),
        (4, 9, 4, 2),
        (5, 5, 5, 0),
    ]


def test_a_range_frame_ends_before_the_current_row_over_several_vectors(
    tmp_path: Path,
) -> None:
    pa = _engine()
    query = joined(
        tmp_path / "frame",
        """table result:
    from orders
    let earlier = window(partition by ok order by amount range between unbounded preceding and 1 preceding)
    select:
        id
        n = count() window earlier
        total = sum(id) window earlier
        least = min(id) window earlier
        most = max(id) window earlier
        mean = avg(id) window earlier
        first_key = first_value(amount) window earlier
        second_key = nth_value(amount, 2) window earlier
        last_key = last_value(amount) window earlier
        upto = count() window(order by amount desc range between unbounded preceding and 0 preceding)
        others = count() window(order by amount range between unbounded preceding and 0 preceding exclude group)
""",
        HEADER,
        narrowed(contract()),
    )
    # DuckDB computes 2,048 rows at a time. The stale bound that it read was
    # often a key of an earlier vector, so these keys are also row positions
    # inside a run of equal keys, where such a bound cuts the frame short. The
    # old SQL fails only under an allocator that returns memory it never wrote,
    # such as jemalloc, so the test of the written SQL is the regression guard.
    data = tuple(
        (i % 1000, 600 + i * 7 % 4, None, i % 3 == 0, 0.0) for i in range(6000)
    )

    def expected(key: int, ok: bool) -> tuple[Any, ...]:
        inside = [(k, i) for i, k, _, o, _ in data if o == ok and k < key]
        ids, keys = [i for _, i in inside], sorted(k for k, _ in inside)
        values = (
            (sum(ids), min(ids), max(ids), sum(ids) / len(ids))
            + (keys[0], keys[1], keys[-1])
            if inside
            else (None,) * 7
        )
        upto = sum(k >= key for _, k, *_ in data)
        return len(inside), *values, upto, sum(k < key for _, k, *_ in data)

    want = {(k, o): expected(k, o) for k in range(600, 604) for o in (False, True)}
    rows, _ = run(pa, query, orders(pa, data))
    assert bag(rows) == bag(
        [dict(zip(rows[0], (i, *want[k, o]))) for i, k, _, o, _ in data]
    )


def test_staged_navigation_and_peer_exclusions(tmp_path: Path) -> None:
    pa = _engine()
    query = compiled(
        tmp_path / "p",
        """table result:
    from orders
    select:
        id
        last_note = last_value(note) window(order by id)
        second = nth_value(amount, 2) window(order by id)
        prev = lag(note, 1, "empty") window(order by id)
        peers = count() window(order by note groups between 1 preceding and current row)
        alone = sum(amount) window(order by note range current row exclude ties)
        others = count() window(order by note range current row exclude current row)
    order by id
""",
    )
    data = ((3, 30, "a", True, 1.0), (1, 10, "a", True, 1.0), (2, 20, None, True, 1.0))
    rows, _ = run(pa, query, orders(pa, data))
    assert [tuple(row.values()) for row in rows] == [
        (1, "a", None, "empty", 2, 10, 1),
        (2, None, 20, "a", 3, 20, 0),
        (3, "a", 20, None, 2, 30, 1),
    ]


def test_staged_scalar_distinguishes_no_row_one_row_and_multiple_rows(
    tmp_path: Path,
) -> None:
    pa = _engine()
    query = compiled(
        tmp_path / "p",
        """table requested:
    from orders
    where ok
    select id, amount
table result:
    from orders
    select id, n = scalar requested.amount
    order by id
""",
    )
    first = (1, 17, "x", True, 0.0)
    second = (2, 5, None, False, 0.0)
    for data, expected in (((second,), None), ((first, second), 17)):
        rows, handle = run(pa, query, orders(pa, data))
        assert rows == [dict(id=row[0], n=expected) for row in data]
        assert pa.schema(handle).field("n").nullable
    assert _failed(_handle(pa, query, orders(pa, (first, first)))).code == "PIE-R3003"
