from __future__ import annotations

import importlib.util
from collections.abc import Callable
from pathlib import Path
from types import ModuleType
from typing import cast

import pytest

import _pietto_cli_public as cli_public


REPO_ROOT = Path(__file__).resolve().parents[1]
GOLDEN_ROOT = REPO_ROOT / "tests" / "fixtures" / "golden"
CHECK_GOLDENS_PATH = REPO_ROOT / "scripts" / "check_goldens.py"

POSTGRES_INPUT = Path("tests/fixtures/phase24/postgres_decimal_aggregate.pietto")
MYSQL_INPUT = Path("tests/fixtures/phase24/mysql_decimal_aggregate.pietto")
POSTGRES_GROUPED_INPUT = Path(
    "tests/fixtures/phase24/postgres_grouped_decimal_aggregate.pietto"
)
MYSQL_GROUPED_INPUT = Path(
    "tests/fixtures/phase24/mysql_grouped_decimal_aggregate.pietto"
)
POSTGRES_GOLDEN = "emit_sql_decimal_aggregate.sql"
MYSQL_GOLDEN = "emit_mysql_decimal_aggregate.sql"
POSTGRES_GROUPED_GOLDEN = "emit_sql_grouped_decimal_aggregate.sql"
MYSQL_GROUPED_GOLDEN = "emit_mysql_grouped_decimal_aggregate.sql"

DECIMAL_SQL_CASES: tuple[
    tuple[Path, str, str, str],
    ...,
] = (
    (POSTGRES_INPUT, POSTGRES_GOLDEN, "postgres", "decimal_order_stats"),
    (MYSQL_INPUT, MYSQL_GOLDEN, "mysql", "decimal_order_stats"),
    (
        POSTGRES_GROUPED_INPUT,
        POSTGRES_GROUPED_GOLDEN,
        "postgres",
        "decimal_order_stats_by_status",
    ),
    (
        MYSQL_GROUPED_INPUT,
        MYSQL_GROUPED_GOLDEN,
        "mysql",
        "decimal_order_stats_by_status",
    ),
)
PHASE24_DECIMAL_SQL_GOLDENS = {
    POSTGRES_GOLDEN,
    MYSQL_GOLDEN,
    POSTGRES_GROUPED_GOLDEN,
    MYSQL_GROUPED_GOLDEN,
}


@pytest.mark.parametrize(
    ("input_path", "golden_name", "dialect", "artifact_name"),
    DECIMAL_SQL_CASES,
)
def test_direct_backend_decimal_aggregate_sql_matches_reviewed_golden(
    input_path: Path,
    golden_name: str,
    dialect: str,
    artifact_name: str,
) -> None:
    run = cli_public.run("emit-sql", input_path, "--dialect", dialect, cwd=REPO_ROOT)

    assert (run.code, run.err) == (0, b"")
    assert run.text.startswith(f"-- {artifact_name}\n")
    assert run.out == _golden_bytes(golden_name)


@pytest.mark.parametrize(
    ("golden_name", "expected_fragments"),
    [
        (
            POSTGRES_GOLDEN,
            (
                'SUM("amount") AS "total_amount"',
                'SUM("orders"."amount") AS "total_amount_qualified"',
                'AVG("amount") AS "average_amount"',
                'AVG("orders"."amount") AS "average_amount_qualified"',
                'MIN("amount") AS "smallest_amount"',
                'MIN("orders"."amount") AS "smallest_amount_qualified"',
                'MAX("amount") AS "largest_amount"',
                'MAX("orders"."amount") AS "largest_amount_qualified"',
            ),
        ),
        (
            MYSQL_GOLDEN,
            (
                "SUM(`amount`) AS `total_amount`",
                "SUM(`orders`.`amount`) AS `total_amount_qualified`",
                "AVG(`amount`) AS `average_amount`",
                "AVG(`orders`.`amount`) AS `average_amount_qualified`",
                "MIN(`amount`) AS `smallest_amount`",
                "MIN(`orders`.`amount`) AS `smallest_amount_qualified`",
                "MAX(`amount`) AS `largest_amount`",
                "MAX(`orders`.`amount`) AS `largest_amount_qualified`",
            ),
        ),
        (
            POSTGRES_GROUPED_GOLDEN,
            (
                'SUM("amount") AS "total_amount"',
                'AVG("amount") AS "average_amount"',
                'MIN("amount") AS "smallest_amount"',
                'MAX("orders"."amount") AS "largest_amount"',
                "GROUP BY",
                '    "status"',
            ),
        ),
        (
            MYSQL_GROUPED_GOLDEN,
            (
                "SUM(`amount`) AS `total_amount`",
                "AVG(`amount`) AS `average_amount`",
                "MIN(`amount`) AS `smallest_amount`",
                "MAX(`orders`.`amount`) AS `largest_amount`",
                "GROUP BY",
                "    `status`",
            ),
        ),
    ],
)
def test_decimal_aggregate_goldens_lock_no_cast_function_shape(
    golden_name: str,
    expected_fragments: tuple[str, ...],
) -> None:
    sql = _golden_text(golden_name)

    for fragment in expected_fragments:
        assert fragment in sql
    assert "CAST(" not in sql
    assert "::" not in sql


def test_phase24_decimal_aggregate_goldens_are_registered_and_audited() -> None:
    goldens = _check_goldens()
    sql_fixtures = cast(frozenset[str], getattr(goldens, "SQL_FIXTURES"))
    fixture_inputs = cast(
        dict[str, tuple[str, ...]],
        getattr(goldens, "FIXTURE_INPUTS"),
    )
    reference_tests = cast(tuple[Path, ...], getattr(goldens, "REFERENCE_TESTS"))
    audit = cast(Callable[[Path], tuple[str, ...]], getattr(goldens, "audit"))

    assert PHASE24_DECIMAL_SQL_GOLDENS <= sql_fixtures
    assert fixture_inputs[POSTGRES_GOLDEN] == (POSTGRES_INPUT.as_posix(),)
    assert fixture_inputs[MYSQL_GOLDEN] == (MYSQL_INPUT.as_posix(),)
    assert fixture_inputs[POSTGRES_GROUPED_GOLDEN] == (
        POSTGRES_GROUPED_INPUT.as_posix(),
    )
    assert fixture_inputs[MYSQL_GROUPED_GOLDEN] == (MYSQL_GROUPED_INPUT.as_posix(),)
    assert Path("tests/test_sql_decimal_aggregate_sql.py") in reference_tests
    assert audit(REPO_ROOT) == ()


_SUM_CLAMP = (
    "MySQL stores a Decimal sum in at most 65 digits and clamps a larger total without an "
    "error: {call} in its SQL adds {values}, and only values of at most 46 digits keep "
    "every total within 65; no MySQL form of such a sum exists yet"
)
_AVERAGE_CLAMP = (
    "MySQL stores a Decimal average in at most 65 digits with 4 more decimal places than "
    "its values and clamps a larger one without an error: an AVG in its SQL averages "
    "{values}, and only values of at most 61 digits keep every average within 65; no "
    "MySQL form of such an average exists yet"
)


def _sum_clamp(call: str, digits: int) -> str:
    return _SUM_CLAMP.format(call=call, values=f"values of up to {digits} digits")


_WIDE_DECIMAL_SUMS = """type Wide = Decimal(60, 0)

shape Row:
    id: Int
    k: Int
    a46: Decimal(46, 2)
    a47: Decimal(47, 2)
    a27: Decimal(27, 2)
    a28: Decimal(28, 2)
    c40: Decimal(40, 2)
    c42: Decimal(42, 0)
    c43: Decimal(43, 0)
    a61: Decimal(61, 2)
    a62: Decimal(62, 2)
    w: Wide
    plain: Decimal
    row_key = unique(id)

source h: Row = mysql.table("h")

query g46:
    from h
    group by k
    select:
        k
        total = sum(a46)

query g47:
    from h
    group by k
    select:
        k
        total = sum(a47)

query whole47:
    from h
    select total = sum(a47)

query avg47:
    from h
    group by k
    select:
        k
        mean = avg(a47)

query whole_avg47:
    from h
    select mean = avg(a47)

query window47:
    from h
    select:
        id
        running = sum(a47) window(order by id)

query window_avg47:
    from h
    select:
        id
        running = avg(a47) window(order by id)

query whole_avg61:
    from h
    select mean = avg(a61)

query window_avg61:
    from h
    select:
        id
        running = avg(a61) window(order by id)

query whole_avg62:
    from h
    select mean = avg(a62)

query window_avg62:
    from h
    select:
        id
        running = avg(a62) window(order by id)

table average62:
    from h
    select mean = avg(a62)

query read_average62:
    from average62
    select mean

query product46:
    from h
    group by k
    select:
        k
        total = sum(a27 * k)

query product47:
    from h
    group by k
    select:
        k
        total = sum(a28 * k)

query plus47:
    from h
    group by k
    select:
        k
        total = sum(a46 + a27)

query aliased:
    from h
    group by k
    select:
        k
        total = sum(w)

query bare:
    from h
    group by k
    select:
        k
        total = sum(plain)

query running40:
    from h
    group by k
    select:
        k
        total = sum(c40)
        running = sum(total) window(order by k)

query running_avg42:
    from h
    group by k
    select:
        k
        mean = avg(c42)
        running = sum(mean) window(order by k)

query running_avg43:
    from h
    group by k
    select:
        k
        mean = avg(c43)
        running = sum(mean) window(order by k)

table renamed:
    from h
    select:
        k
        v = a47

query from_renamed:
    from renamed
    group by k
    select:
        k
        total = sum(v)

table computed:
    from h
    select:
        k
        x = a28 * k

query from_computed:
    from computed
    select total = sum(x)

table daily27:
    from h
    group by k
    select:
        k
        total = sum(a27)

query grand27:
    from daily27
    select grand = sum(total)

table daily28:
    from h
    group by k
    select:
        k
        total = sum(a28)

query grand28:
    from daily28
    select grand = sum(total)
"""


def test_mysql_refuses_a_decimal_sum_that_mysql_may_clamp(tmp_path: Path) -> None:
    # MySQL 8.4.12 clamps a stored DECIMAL total at 65 digits without an error: a grouped SUM's
    # or AVG's running total, a window SUM, a SUM in a CTE. Values of at most 46 digits keep
    # every total of fewer than 2^63 rows within 65. The SQL of a computed value fails past its
    # type, which has at most 38 digits unless a wider field gives more.
    path = cli_public.source(tmp_path, _WIDE_DECIMAL_SUMS)

    run = cli_public.run("emit-sql", path, "--dialect", "mysql", "--format", "json")

    assert run.code == 1
    assert [artifact["name"] for artifact in run.json["artifacts"]] == [
        "g46",
        "whole_avg47",
        "window_avg47",
        "whole_avg61",
        "window_avg61",
        "product46",
        "product47",
        "plus47",
        "bare",
        "running40",
        "running_avg42",
        "renamed",
        "computed",
        "from_computed",
        "daily27",
        "grand27",
        "daily28",
        "grand28",
    ]
    # An AVG has 4 more decimal places than its values: values of at most 61 digits keep
    # it within 65, also where a window or a CTE stores it.
    average = _AVERAGE_CLAMP.format(values="values of up to 62 digits")
    refused = [
        ("g47", _sum_clamp("a SUM", 47)),
        ("whole47", _sum_clamp("a SUM", 47)),
        ("avg47", _sum_clamp("an AVG", 47)),
        ("window47", _sum_clamp("a SUM", 47)),
        ("whole_avg62", average),
        ("window_avg62", average),
        ("average62", average),
        ("read_average62", average),
        ("aliased", _sum_clamp("a SUM", 60)),
        ("running_avg43", _sum_clamp("a SUM", 47)),
        ("from_renamed", _sum_clamp("a SUM", 47)),
    ]
    assert [item["message"] for item in run.json["diagnostics"]] == [
        f"MySQL SQL emission is not implemented for RelationIR: {name}. {reason}"
        for name, reason in refused
    ]
    assert set(run.codes) == {"PIE-B1000"}
    sql = {item["name"]: item["sql"] for item in run.json["artifacts"]}
    # The total has the 46 digits of its values: a longer one is reported.
    assert sql["g46"] == (
        "SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */\n"
        "    `k` AS `k`,\n    JSON_VALUE(CAST(SUM(`a46`) AS JSON), '$' "
        "RETURNING DECIMAL(46, 2) ERROR ON ERROR) AS `total`\n"
        "FROM `h`\nGROUP BY\n    `k`"
    )
    # What each `SUM` adds has its type, and fails past it.
    assert (
        "SUM(JSON_VALUE(CAST(`a28` * `k` AS JSON), '$' "
        "RETURNING DECIMAL(38, 2) ERROR ON ERROR))" in sql["product47"]
    )
    assert (
        "SUM(JSON_VALUE(CAST(`a46` + `a27` AS JSON), '$' "
        "RETURNING DECIMAL(46, 2) ERROR ON ERROR))" in sql["plus47"]
    )
    assert (
        "JSON_VALUE(CAST(`a28` * `k` AS JSON), '$' "
        "RETURNING DECIMAL(38, 2) ERROR ON ERROR) AS `x`" in sql["from_computed"]
    )
    assert (
        "JSON_VALUE(CAST(SUM(`a28`) AS JSON), '$' "
        "RETURNING DECIMAL(38, 2) ERROR ON ERROR) AS `total`" in sql["grand28"]
    )
    assert (
        " OVER (ORDER BY `k` ASC) AS JSON), '$' "
        "RETURNING DECIMAL(40, 2) ERROR ON ERROR) AS `running`" in (sql["running40"])
    )
    assert "SUM(`plain`) AS `total`" in sql["bare"]
    postgres = cli_public.source(
        tmp_path,
        _WIDE_DECIMAL_SUMS.replace("mysql.table", "postgres.table"),
        "postgres.pietto",
    )
    run = cli_public.run(
        "emit-sql", postgres, "--dialect", "postgres", "--format", "json"
    )
    assert (run.code, run.codes) == (0, [])


_COMPUTED_DECIMAL_SUMS = """shape Row:
    id: Int
    k: Int
    name: Text
    a60: Decimal(60, 0)
    b60: Decimal(60, 0) | None
    a46: Decimal(46, 2)
    b46: Decimal(46, 2) | None
    a27: Decimal(27, 2)
    a28: Decimal(28, 2)
    a48: Decimal(48, 2)
    paid: Bool
    plain: Decimal
    row_key = unique(id)

source h: Row = mysql.table("h")

table computed:
    from h
    select:
        id
        k
        a27
        a28
        coalesce60 = coalesce(b60, a60)
        coalesce46 = coalesce(b46, a46)
        coalesce62 = coalesce(a27, a60)
        branch60 = a60 if k > 0 else -a60
        branch46 = a46 if k > 0 else None
        branch62 = a60 if k > 0 else a27
        abs60 = abs(a60)
        abs46 = abs(a46)
        round60 = round(a60)
        round46 = round(a46 + a27)
        round47 = round(a46 + a27, 2)
        carry47 = round(a48)
        lag60 = lag(a60) window(order by id)
        lag62 = lag(a46, 1, a60) window(order by id)
        lag46 = lag(a27, 1, a46) window(order by id)
        first60 = first_value(a60) window(order by id)
        nullif60 = nullif(a60, a27)
        nullif27 = nullif(a27, a60)
        len46 = a27 * len(name)
        len47 = a28 * len(name)
        place = rank() window(order by id)
        quotient46 = a27 * (k / 2)
        quotient47 = a28 * (k / 2)
        divisor29 = a28 * (k % 7)
        dividend29 = a28 * (7 % k)
        remainder47 = a28 * (k % id)
        bare27 = coalesce(plain, a27)
        bare60 = coalesce(plain, a60)
        bare61 = a60 + plain

table ranked:
    from computed
    select:
        k
        rank46 = a27 * place
        rank47 = a28 * place

table grouped:
    from h
    group by k
    select:
        k
        top27 = max(a27)
        top28 = max(a28)
        paid_rows = sum(1 for o in group if o.paid)
        pairs = count_distinct(id, name)
        ids = sum(id)
        ks = sum(k)

table counted:
    from grouped
    select:
        k
        filtered46 = top27 * paid_rows
        filtered47 = top28 * paid_rows
        pairs46 = top27 * pairs
        pairs47 = top28 * pairs
        totals65 = top27 * (ids % ks)

table keyed:
    from h
    let v = coalesce(b60, a60)
    group by v
    select:
        v
        n = count()

query keyed_total:
    from keyed
    select total = sum(v)

query running60:
    from computed
    select:
        id
        running = sum(coalesce60) window(order by id)

query running_mean65:
    from h
    group by k
    select:
        k
        total = sum(a46)
        running = avg(total) window(order by k)
"""

# Each column of `computed`, `ranked` and `counted` but the keys and `place`, summed by `k` in
# a query of its name.
_COMPUTED_COLUMNS = {
    "computed": [
        "coalesce60",
        "coalesce46",
        "coalesce62",
        "branch60",
        "branch46",
        "branch62",
        "abs60",
        "abs46",
        "round60",
        "round46",
        "round47",
        "carry47",
        "lag60",
        "lag62",
        "lag46",
        "first60",
        "nullif60",
        "nullif27",
        "len46",
        "len47",
        "quotient46",
        "quotient47",
        "divisor29",
        "dividend29",
        "remainder47",
        "bare27",
        "bare60",
        "bare61",
    ],
    "ranked": ["rank46", "rank47"],
    "counted": ["filtered46", "filtered47", "pairs46", "pairs47", "totals65"],
}


def test_mysql_counts_the_digits_of_a_computed_value_before_summing_it(
    tmp_path: Path,
) -> None:
    # MySQL types a COALESCE, CASE, LAG or LEAD by its widest integer part and largest scale,
    # ABS, NULLIF and the other value windows as their value, ROUND to fewer places with one
    # more integer digit, and an Int call, an Int DIV, a COUNT or a rank as a BIGINT; a
    # remainder is no wider than either side (T8), and of two Int sums wider than a BIGINT. The
    # type that the SQL gives the value counts instead where it has fewer digits, as that of
    # `round47` has 46. A bare Decimal adds no digits: a value that reads one keeps native SUM
    # (T14) unless the rest of it passes 46 digits.
    queries = "".join(
        f"\nquery {column}:\n    from {table}\n    group by k\n    select:\n"
        f"        k\n        total = sum({column})\n"
        for table, columns in _COMPUTED_COLUMNS.items()
        for column in columns
    )
    path = cli_public.source(tmp_path, _COMPUTED_DECIMAL_SUMS + queries)

    run = cli_public.run("emit-sql", path, "--dialect", "mysql", "--format", "json")

    assert run.code == 1
    refused = {
        "keyed_total": _sum_clamp("a SUM", 60),
        "running60": _sum_clamp("a SUM", 60),
        "coalesce60": _sum_clamp("a SUM", 60),
        "coalesce62": _sum_clamp("a SUM", 60),
        "branch60": _sum_clamp("a SUM", 60),
        "branch62": _sum_clamp("a SUM", 60),
        "abs60": _sum_clamp("a SUM", 60),
        "round60": _sum_clamp("a SUM", 60),
        "carry47": _sum_clamp("a SUM", 47),
        "lag60": _sum_clamp("a SUM", 60),
        "lag62": _sum_clamp("a SUM", 60),
        "first60": _sum_clamp("a SUM", 60),
        "nullif60": _sum_clamp("a SUM", 60),
        "bare60": _sum_clamp("a SUM", 60),
        "bare61": _sum_clamp("a SUM", 61),
    }
    # With the two warnings of `k / 2`, which truncates.
    assert sorted(run.codes) == ["PIE-B1000"] * len(refused) + ["PIE-S2106"] * 2
    assert [
        item["message"]
        for item in run.json["diagnostics"]
        if item["code"] == "PIE-B1000"
    ] == [
        f"MySQL SQL emission is not implemented for RelationIR: {name}. {reason}"
        for name, reason in refused.items()
    ]
    sql = {item["name"]: item["sql"] for item in run.json["artifacts"]}
    assert list(sql) == [
        "computed",
        "ranked",
        "grouped",
        "counted",
        "keyed",
        "running_mean65",
        "coalesce46",
        "branch46",
        "abs46",
        "round46",
        "round47",
        "lag46",
        "nullif27",
        "len46",
        "len47",
        "quotient46",
        "quotient47",
        "divisor29",
        "dividend29",
        "remainder47",
        "bare27",
        "rank46",
        "rank47",
        "filtered46",
        "filtered47",
        "pairs46",
        "pairs47",
        "totals65",
    ]
    # A total that its type may be too short for is tested; a bare Decimal has none.
    for name in list(sql)[6:]:
        total = f"SUM(`{name}`)"
        tested = f"JSON_VALUE(CAST({total} AS JSON), '$' RETURNING DECIMAL("
        assert (f"{total} AS `total`" if name == "bare27" else tested) in sql[name]


def test_mysql_refuses_squares_of_squares_in_each_relation(
    tmp_path: Path,
) -> None:
    """A square of 38 digits has 38 again, so no count of digits grows with the relations;
    MySQL cannot compute the first one that reads such a value exactly."""
    squares = "".join(f"    let w{i} = w{i - 1} * w{i - 1}\n" for i in range(1, 11))
    tables = "".join(
        f"table s{i}:\n    from s{i - 1}\n    let w0 = v\n{squares}"
        "    select:\n        id\n        v = w10\n    order by id\n    limit 100\n"
        for i in range(1, 8)
    )
    source = (
        "shape Row:\n    id: Int\n    a: Decimal(20, 0)\n    row_key = unique(id)\n"
        'source h: Row = mysql.table("h")\n'
        "table s0:\n    from h\n    select:\n        id\n        v = a\n"
        f"{tables}query q:\n    from s7\n    select total = sum(v)\n"
    )
    run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")

    assert run.code == 1, run.json
    message = run.json["diagnostics"][-1]["message"]
    assert "this `*` needs 10; round an operand first" in message


def test_mysql_refuses_a_clamped_sum_after_its_server_limits(tmp_path: Path) -> None:
    # The relation's other refusals keep their text: here MySQL's 127 windows in one SELECT.
    ranks = "".join(
        f"        r{n} = rank() window(order by id, k + {n})\n" for n in range(128)
    )
    run = cli_public.emit_sql(
        tmp_path,
        "shape Row:\n    id: Int\n    k: Int\n    a60: Decimal(60, 0)\n"
        '\nsource h: Row = mysql.table("h")\n'
        "\nquery many:\n    from h\n    select:\n        id\n"
        f"{ranks}        total = sum(a60) window(order by id)\n",
        "mysql",
        "--format",
        "json",
    )

    assert (run.code, run.codes, run.json["artifacts"]) == (1, ["PIE-B1000"], [])
    message = run.json["diagnostics"][0]["message"]
    assert "more than 127 windows in one SELECT" in message
    assert "Decimal sum" not in message


def _check_goldens() -> ModuleType:
    spec = importlib.util.spec_from_file_location(
        "pietto_phase24_decimal_check_goldens",
        CHECK_GOLDENS_PATH,
    )
    assert spec is not None
    assert spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def _golden_text(name: str) -> str:
    return (GOLDEN_ROOT / name).read_text(encoding="utf-8")


def _golden_bytes(name: str) -> bytes:
    return (GOLDEN_ROOT / name).read_bytes()


# Forged-input tests: ported to Rust by the forge-port lanes (owner 2026-12-07), kept until then.
