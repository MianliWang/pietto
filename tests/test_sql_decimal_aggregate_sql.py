from __future__ import annotations

import importlib.util
import json
import re
from collections.abc import Callable
from pathlib import Path
from types import ModuleType
from typing import cast

import pytest

from pietto import execution

import _pietto_cli_public as cli_public
import _pietto_sql_decimal_sums as decimal_sums
from _pietto_sql_emission_document import without_alias_digest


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

    assert run.code == 0
    # Each average of a bare Decimal warns.
    assert {line.split()[1] for line in run.err.splitlines()} == {b"PIE-S2114"}
    assert run.text.startswith(f"-- {artifact_name}\n")
    assert run.out == _golden_bytes(golden_name)


@pytest.mark.parametrize(
    ("golden_name", "expected_fragments"),
    [
        (
            POSTGRES_GOLDEN,
            (
                'COALESCE(SUM("amount"), 0) AS "total_amount"',
                'COALESCE(SUM("orders"."amount"), 0) AS "total_amount_qualified"',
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
                "COALESCE(SUM(`amount`), 0) AS `total_amount`",
                "COALESCE(SUM(`orders`.`amount`), 0) AS `total_amount_qualified`",
                "AVG(`amount`) AS `average_amount`",
                "AVG(`orders`.`amount`) AS `average_amount_qualified`",
                "MIN(COALESCE(`amount`)) AS `smallest_amount`",
                "MIN(COALESCE(`orders`.`amount`)) AS `smallest_amount_qualified`",
                "MAX(COALESCE(`amount`)) AS `largest_amount`",
                "MAX(COALESCE(`orders`.`amount`)) AS `largest_amount_qualified`",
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
    "every total within 65; {way}"
)


def _sum_clamp(call: str, digits: int, places: int | None = 2) -> str:
    way = "declare the digits of each field that a value reads, Decimal(p, s)"
    if places is not None:
        way = f"select each value as Decimal(x, 46, {places}) in an earlier query, which fails for one of more digits"
    values = f"values of up to {digits} digits"
    return _SUM_CLAMP.format(call=call, values=values, way=way)


_WIDE_DECIMAL_SUMS = """type Wide = Decimal(60, 0)

shape Row:
    id: Int
    k: Int
    a46: Decimal(46, 2)
    a47: Decimal(47, 2)
    fine47: Decimal(47, 12)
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
        mean = avg(fine47)

query whole_avg47:
    from h
    select mean = avg(fine47)

query window47:
    from h
    select:
        id
        running = sum(a47) window(order by id)

query window_avg47:
    from h
    select:
        id
        running = avg(fine47) window(order by id)

query avg46:
    from h
    select mean = avg(a46)

query rounded_avg46:
    from h
    select mean = round(avg(a46), 6)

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

table narrow61:
    from h
    select x = Decimal(a61, 45, 2)

query avg_narrow61:
    from narrow61
    select mean = avg(x)
"""


def test_mysql_refuses_a_decimal_sum_that_mysql_may_clamp(tmp_path: Path) -> None:
    # MySQL 8.4.12 clamps a stored DECIMAL total at 65 digits without an error: a grouped SUM's
    # or AVG's running total, a window SUM, a SUM in a CTE. Values of at most 46 digits keep
    # every total of fewer than 2^63 rows within 65. SQL tests a computed value by its type, so a
    # product, a sum or a total whose exact type passes 46 digits has the digits of that type.
    path = cli_public.source(tmp_path, _WIDE_DECIMAL_SUMS)

    run = cli_public.run("emit-sql", path, "--dialect", "mysql", "--format", "json")

    assert run.code == 1
    assert [artifact["name"] for artifact in run.json["artifacts"]] == [
        "g46",
        "rounded_avg46",
        "product46",
        "product47",
        "plus47",
        "bare",
        "running40",
        "running_avg42",
        "running_avg43",
        "renamed",
        "computed",
        "from_computed",
        "daily27",
        "grand27",
        "daily28",
        "grand28",
        "narrow61",
        "avg_narrow61",
    ]
    # A Decimal average divides that SUM, so its values have at most 46 digits too. With 44 of
    # them before the point its quotient of 12 places needs more words than MySQL keeps, and
    # one of 6 places does not.
    words = (
        "MySQL computes Decimals in nine words of nine digits and loses decimal places "
        "without an error past them: this average needs {}; "
    )
    fewer = "round an operand first, round(x, n), or keep fewer places of values of at most "
    fewer += "46 digits, round(avg(x), 6)"
    # Fewer places do not help wider values, and no query rounds the operand of its average.
    narrower = (
        "select each value as Decimal(x, 45, 2) in an earlier query, which fails for one "
        "of more digits"
    )
    refused = [
        ("g47", _sum_clamp("a SUM", 47)),
        ("whole47", _sum_clamp("a SUM", 47)),
        ("avg47", _sum_clamp("an AVG", 47, 12)),
        ("whole_avg47", _sum_clamp("an AVG", 47, 12)),
        ("window47", _sum_clamp("a SUM", 47)),
        ("window_avg47", _sum_clamp("an AVG", 47, 12)),
        ("avg46", words.format(10) + fewer),
        ("whole_avg61", words.format(11) + narrower),
        ("window_avg61", words.format(11) + narrower),
        ("whole_avg62", words.format(11) + narrower),
        ("window_avg62", words.format(11) + narrower),
        ("average62", words.format(11) + narrower),
        ("read_average62", words.format(11) + narrower),
        ("aliased", _sum_clamp("a SUM", 60, 0)),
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
        "    ANY_VALUE(`k`) AS `k`,\n    JSON_VALUE(CAST(SUM(`a46`) AS JSON), _utf8mb4'$' "
        "RETURNING DECIMAL(46, 2) ERROR ON ERROR) AS `total`\n"
        "FROM `h`\nGROUP BY\n    COALESCE(`k`, `k`)"
    )
    # What each `SUM` adds has its type, and fails past it.
    assert (
        "SUM(JSON_VALUE(CAST(`a28` * `k` AS JSON), _utf8mb4'$' "
        "RETURNING DECIMAL(38, 2) ERROR ON ERROR))" in sql["product47"]
    )
    assert (
        "SUM(JSON_VALUE(CAST(`a46` + `a27` AS JSON), _utf8mb4'$' "
        "RETURNING DECIMAL(46, 2) ERROR ON ERROR))" in sql["plus47"]
    )
    assert (
        "JSON_VALUE(CAST(`a28` * `k` AS JSON), _utf8mb4'$' "
        "RETURNING DECIMAL(38, 2) ERROR ON ERROR) AS `x`" in sql["from_computed"]
    )
    assert (
        "JSON_VALUE(CAST(SUM(`a28`) AS JSON), _utf8mb4'$' "
        "RETURNING DECIMAL(38, 2) ERROR ON ERROR) AS `total`" in sql["grand28"]
    )
    assert (
        " OVER (ORDER BY ANY_VALUE(`k`) ASC) AS JSON), _utf8mb4'$' "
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


_NONE_ROWS = """shape Row:
    id: Int
    k: Int
    n: Int
    f: Float
    price: Decimal(12, 2)
    fine: Decimal(20, 16)
    day: Date
    at: Timestamp
    name: Text
    row_key = unique(id)

source rows: Row = mysql.table("rows")

"""


@pytest.mark.parametrize(
    ("value", "written"),
    [
        ("coalesce(none, n)", "COALESCE(NULL, `n`)"),
        ("coalesce(n, more)", "COALESCE(`n`, NULL)"),
        ("n if id > 0 else none", "CASE WHEN (`id` > 0) THEN `n` ELSE NULL END"),
        ("coalesce(-none, n)", "COALESCE(NULL, `n`)"),
        ("coalesce(more + 1, n)", "COALESCE(NULL, `n`)"),
        ("coalesce(abs(none), n)", "COALESCE(NULL, `n`)"),
        ("coalesce(nullif(none, 1), n)", "COALESCE(NULL, `n`)"),
        ("coalesce(-None, n)", "COALESCE(NULL, `n`)"),
        ("coalesce(None + None, n)", "COALESCE(NULL, `n`)"),
        ("coalesce(none, at)", "COALESCE(NULL, `at`)"),
        ("coalesce(more, day)", "COALESCE(NULL, `day`)"),
        # NULL takes the type of the first value of a NULLIF, and an ABS has one.
        (
            "coalesce(nullif(None, 1), n)",
            "COALESCE(NULLIF(CAST(NULL AS SIGNED), 1), `n`)",
        ),
        (
            "coalesce(nullif(None, 1.5), price)",
            "COALESCE(NULLIF(CAST(NULL AS DECIMAL), 1.5), `price`)",
        ),
        ("coalesce(abs(coalesce(None, None)), price)", "COALESCE(NULL, `price`)"),
        (
            "coalesce(lower(None), name)",
            "COALESCE(LOWER(CAST(NULL AS CHAR CHARACTER SET utf8mb4) COLLATE"
            " utf8mb4_0900_bin), `name`)",
        ),
        # MySQL gives no NULL a collation.
        (
            "nullif(name, None if id > 3 else None)",
            "utf8mb4_0900_bin, (CASE WHEN (`id` > 3) THEN NULL ELSE NULL END))",
        ),
        # The value has the type of its other parts.
        (
            '1 if coalesce(none, day) == "2024-01-01 10:00:00" else 0',
            "COALESCE(NULL, `day`) = DATE '2024-01-01'",
        ),
        ("coalesce(more, n) / 2", "DIV 2"),
        ("coalesce(more, f) / f", "ELSE COALESCE(NULL, `f`) / `f` END"),
        (
            "coalesce(none, price) / 3",
            "CAST(ROUND((COALESCE(NULL, `price`) + 0.0000000000000)"
            " / CAST(3 AS DECIMAL(19, 0)), 12) AS DECIMAL(22, 12))",
        ),
        (
            "2 * (price if id > 0 else none) + n",
            "CAST((2 * (CASE WHEN (`id` > 0) THEN `price` ELSE NULL END)) + `n`"
            " AS DECIMAL(22, 2))",
        ),
        (
            "coalesce(none, n, price)",
            "CAST(COALESCE(NULL, `n`, `price`) AS DECIMAL(21, 2))",
        ),
        (
            "Decimal(coalesce(none, n), 5, 2)",
            "RETURNING DECIMAL(5, 2) ERROR ON ERROR)",
        ),
        (
            "Decimal(price if id > 0 else more, 20, 6)",
            "CAST(CASE WHEN (`id` > 0) THEN `price` ELSE NULL END AS DECIMAL(20, 6))",
        ),
        (
            "Float(coalesce(none, n)) / f",
            "ELSE (CAST(COALESCE(NULL, `n`) AS DOUBLE)) / `f` END",
        ),
        (
            "add_months(coalesce(none, at), 1)",
            "DATE_ADD(COALESCE(NULL, `at`), INTERVAL CASE WHEN 1 NOT BETWEEN",
        ),
        # A BETWEEN with a NULL would compare the numbers in binary64.
        ("n if 5 <= n <= none else 1", "WHEN ((`n` >= 5) AND NULL) THEN"),
        ("n if none <= n <= 5 else 1", "WHEN ((`n` <= 5) AND NULL) THEN"),
        # What reads such a column alone, or tests it, keeps its column.
        ("none", "`none` AS `v`"),
        ("none is None", "`none` IS NULL"),
        ("none == n", "`none` = `n`"),
    ],
)
def test_a_mysql_value_beside_a_column_of_none_reads_null(
    tmp_path: Path, value: str, written: str
) -> None:
    """MySQL stores a column of NULLs as a binary text. In a value it makes a text of a number, a
    Date or a Timestamp beside it, and 9007199254740992 is 9007199254740993 there."""
    source = _NONE_ROWS + (
        "table some:\n    from rows\n"
        "    select:\n        id\n        n\n        f\n        price\n        fine\n        day\n"
        "        at\n        name\n        none = None if id > 3 else None\n"
        "    order by id\n    limit 5\n\n"
        "table others:\n    from some\n"
        "    select id, n, f, price, fine, day, at, name, none, more = none\n\n"
        f"query result:\n    from others\n    select id, v = {value}\n"
    )
    run = cli_public.run(
        "emit-sql", cli_public.source(tmp_path, source), "--dialect", "mysql"
    )
    assert run.code == 0, run
    sql = run.out.decode("utf-8")
    assert "    CASE WHEN (`id` > 3) THEN NULL ELSE NULL END AS `none`\n" in sql
    assert written in sql.rpartition("SELECT ")[2]


@pytest.mark.parametrize(
    ("value", "reason"),
    [
        (
            "Decimal(coalesce(none, fine), 12, 2)",
            "Decimal(x, p, s) reads a value that can have more than s decimal places",
        ),
        ("coalesce(none, fine) * fine", "this `*` needs 32"),
        ("coalesce(none, fine) * fine * fine", "this `*` needs 48"),
    ],
)
def test_mysql_refuses_the_places_that_a_value_beside_none_would_lose(
    tmp_path: Path, value: str, reason: str
) -> None:
    source = _NONE_ROWS + (
        "table some:\n    from rows\n    select id, fine, none = None\n\n"
        f"query result:\n    from some\n    select id, v = {value}\n"
    )
    run = cli_public.run(
        "emit-sql",
        cli_public.source(tmp_path, source),
        "--dialect",
        "mysql",
        "--format",
        "json",
    )
    assert run.codes == ["PIE-B1000"]
    assert reason in run.json["diagnostics"][0]["message"]


def test_a_mysql_file_knows_its_columns_of_none_in_any_order(tmp_path: Path) -> None:
    """The type of `w`, which is that of `n`, and the None of `j` reach a query that the file
    writes before their tables, and a QUALIFY reads an output of its own query."""
    source = _NONE_ROWS + (
        "query result:\n    from second\n"
        "    select id, h = w / 2, z = coalesce(j, n), own = None, r = place\n"
        "    qualify coalesce(own, r) == 1\n\n"
        "table second:\n    from first\n"
        "    select:\n        id\n        n\n        w = coalesce(none, n)\n        j = none\n"
        "        place = rank() window(order by id)\n\n"
        "table first:\n    from rows\n    select id, n, none = None\n"
    )
    source = source.replace(", r = place\n", ", r = rank() window(order by id)\n")
    run = cli_public.run(
        "emit-sql", cli_public.source(tmp_path, source), "--dialect", "mysql"
    )
    assert run.code == 0, run
    sql = run.out.decode("utf-8").partition("-- second")[0]
    assert "`w` DIV 2 AS `h`" in sql
    assert "COALESCE(NULL, `n`) AS `z`" in sql
    assert "COALESCE(NULL, `r`) = 1" in sql


@pytest.mark.parametrize("read", ["k", "raw.k"])
def test_a_mysql_column_of_a_source_without_a_shape_is_no_output_of_its_name(
    tmp_path: Path, read: str
) -> None:
    source = (
        'source raw = mysql.table("raw")\n\n'
        f"table masked:\n    from raw\n    where coalesce({read}, id) == 7 or 1 <= id <= {read}\n"
        f"    select id, k = None, j = {read}, shown = coalesce({read}, id)\n"
        f"    order by coalesce({read}, id)\n\n"
        "query result:\n    from masked\n    select id, v = coalesce(j, id), w = coalesce(k, id)\n\n"
        # A QUALIFY reads the output, here too.
        f"query kept:\n    from raw\n    select id, k = None, shown = coalesce({read}, id)\n"
        "    qualify coalesce(k, id) == 7\n"
    )
    run = cli_public.run(
        "emit-sql", cli_public.source(tmp_path, source), "--dialect", "mysql"
    )
    assert run.code == 0, run
    sql = without_alias_digest(run.out.decode("utf-8"))
    masked, _, result = sql.partition("-- result")
    result, _, kept = result.partition("-- kept")
    is_bare = "COALESCE(`k`, `id`)" in masked
    # The ORDER BY of `masked` reads the table by a name that no view's own table has.
    column = "`k`" if is_bare else "`__pietto_input1`.`k`"
    assert (
        f"WHERE (COALESCE({column}, `id`) = 7) OR (`id` BETWEEN 1 AND {column})"
        in masked
    )
    assert (
        f"NULL AS `k`,\n    {column} AS `j`,\n    COALESCE({column}, `id`) AS `shown`"
        in masked
    )
    assert "COALESCE(`j`, `id`) AS `v`,\n    COALESCE(NULL, `id`) AS `w`" in result
    column = "`k`" if is_bare else "`raw`.`k`"
    assert f"COALESCE({column}, `id`) AS `shown`" in kept
    assert "WHERE\n    COALESCE(NULL, `id`) = 7" in kept


@pytest.mark.parametrize(
    "value",
    [
        "add_months(day, n)",
        "add_months(at, n)",
        'date_trunc("month", add_months(day, n))',
        "rank() window(order by add_months(day, n))",
    ],
)
def test_a_mysql_column_of_none_leaves_the_sql_beside_it_as_it_is(
    tmp_path: Path, value: str
) -> None:
    """The months can be None too, and a key that can be None sorts last by a term of its own."""
    rows = _NONE_ROWS.replace("    n: Int\n", "    n: Int | None\n")
    written: list[str] = []
    for note in ("", ", note = None"):
        source = f"query result:\n    from rows\n    select id{note}, due = {value}\n"
        source += "    order by due, id\n    limit 1\n"
        run = cli_public.run(
            "emit-sql", cli_public.source(tmp_path, rows + source), "--dialect", "mysql"
        )
        assert run.code == 0, run
        written.append(run.out.decode("utf-8"))
    bare, beside = written
    assert ") IS NULL, " in bare
    assert beside.replace("    NULL AS `note`,\n", "") == bare


_MOVED = "add_months(coalesce(none, at), 1)"


@pytest.mark.parametrize(
    "result",
    [
        # Another relation reads the column.
        'where v <= "2024-02-29 10:00:00"\n    select id, w = add_months(v, 1)',
        'select id, w = date_trunc("month", v)',
        "select id, w = lag(v, 1, v) window(order by id)\n"
        '    qualify w == "2024-02-29 10:00:00"',
        "group by v\n    select v, w = max(v)\n"
        '    having max(v) == "2024-02-29 10:00:00"',
        # Another value reads the call.
        *(
            f"select id, w = add_months({value}, 1)"
            for value in (
                _MOVED,
                f"coalesce({_MOVED}, {_MOVED})",
                f"nullif({_MOVED}, add_months(coalesce(at, none), 2))",
                f"{_MOVED} if id > 1 else add_months(coalesce(at, none), 2)",
                f"max({_MOVED}, add_months(coalesce(at, none), 2))",
                f'date_trunc("month", {_MOVED})',
            )
        ),
        f"select id, w = first_value({_MOVED}) window(order by id)\n"
        '    qualify w == "2024-02-29 10:00:00"',
        f"select id, w = max({_MOVED}) window(order by id)\n"
        '    qualify w == "2024-02-29 10:00:00"',
        # A check reads it.
        'select id, v\n    ensure v == "2024-02-29 10:00:00"',
    ],
)
def test_a_mysql_timestamp_beside_none_that_add_months_moves_stays_one(
    tmp_path: Path, result: str
) -> None:
    """The analysis takes the call for a Date, as it does not know the type of its argument. The
    SQL is that of the same file over a Timestamp column that is NULL in each row."""
    checks = "ensure" in result
    kind = "check" if checks else "query"
    options = ("--kind", "check") if checks else ()
    rows = _NONE_ROWS.replace("    name: Text\n", "    late: Timestamp | None\n")
    written: list[str] = []
    for none in ("late", "None"):
        source = rows + (
            f"table some:\n    from rows\n    select id, at, none = {none}\n\n"
            f"table moved:\n    from some\n    select id, at, none, v = {_MOVED}\n\n"
            f"{kind} result:\n    from moved\n    {result}\n"
        )
        path = cli_public.source(tmp_path, source)
        run = cli_public.run("emit-sql", path, "--dialect", "mysql", *options)
        assert run.code == 0, run
        written.append(run.out.decode("utf-8"))
    typed, beside = written
    typed = typed.replace("`late` AS `none`", "NULL AS `none`")
    typed = re.sub(r"(?<!AS )(?<!    )`none`", "NULL", typed)
    assert "TIMESTAMP '1000-01-01 00:00:00'" in typed
    # A value beside None can be None as far as the analysis knows, so MAX reads a COALESCE.
    assert re.sub(r"MAX\(COALESCE\((`\w+`)\)\)", r"MAX(\1)", beside) == typed


@pytest.mark.parametrize(
    ("value", "timed"),
    [
        ("coalesce(none, at) if id == 1 else day", True),
        ("day if id == 1 else coalesce(at, none)", True),
        ("coalesce(none, day) if id == 1 else day", False),
    ],
)
def test_a_mysql_date_beside_a_timestamp_and_none_keeps_the_time_of_day(
    value: str, timed: bool, tmp_path: Path
) -> None:
    """The analysis gives a value beside None no type. A Date lost the time of the other days."""
    source = (
        f"{_NONE_ROWS}table some:\n    from rows\n    select id, at, day, none = None\n\n"
        f"query result:\n    from some\n    select id, w = add_months({value}, 1)\n"
    )
    path = cli_public.source(tmp_path, source)
    run = cli_public.run("emit-sql", path, "--dialect", "mysql")
    assert run.code == 0, run
    assert (b"TIMESTAMP '1000-01-01 00:00:00'" in run.out) is timed, run.out


def test_mysql_writes_the_value_of_a_range_with_none_once(tmp_path: Path) -> None:
    value = "n"
    for number in range(20):
        value = f"(1 if {number} <= {value} <= none else 2)"
    source = _NONE_ROWS + (
        "table some:\n    from rows\n    select id, n, none = None\n\n"
        f"query result:\n    from some\n    select id, v = {value}\n"
    )
    run = cli_public.run(
        "emit-sql", cli_public.source(tmp_path, source), "--dialect", "mysql"
    )
    assert run.code == 0, run
    assert run.out.decode("utf-8").rpartition("SELECT ")[2].count("`n`") == 1


def test_mysql_gives_an_enum_or_text_that_is_always_none_a_collation(
    tmp_path: Path,
) -> None:
    """MySQL gives a bare NULL none, and refuses the COLLATE of the comparison (error 1253)."""
    source = (
        "enum Status:\n    open\n    closed\n\n"
        "shape Item:\n    id: Int\n    status: Status\n    name: Text\n\n"
        'source items: Item = mysql.table("items")\n\n'
        "query result:\n    from items\n"
        "    where nullif(None, status) == status or concat(None, None) == name\n"
        "    select id\n"
    )
    run = cli_public.run(
        "emit-sql", cli_public.source(tmp_path, source), "--dialect", "mysql"
    )
    assert run.code == 0, run
    absent = "CAST(NULL AS CHAR CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin"
    sql = run.out.decode("utf-8")
    assert f"NULLIF({absent}, `status`) COLLATE utf8mb4_0900_bin = `status`" in sql
    assert f"CONCAT({absent}, NULL) COLLATE utf8mb4_0900_bin = `name`" in sql


@pytest.mark.parametrize(
    ("dialect", "absent"),
    [
        ("postgres", "abs(CAST(NULL AS numeric))"),
        ("mysql", "ABS(CAST(NULL AS DECIMAL))"),
    ],
)
def test_the_abs_of_none_is_a_decimal(
    tmp_path: Path, dialect: str, absent: str
) -> None:
    """A database gives the abs of a bare NULL in binary64, and then the value beside it: MySQL
    keeps two zeros of it apart in a group."""
    source = _NONE_ROWS + (
        "query result:\n    from rows\n"
        "    select a = coalesce(abs(None), price), b = price if k > 0 else abs(None)\n"
    )
    run = cli_public.run(
        "emit-sql",
        cli_public.source(tmp_path, source.replace("mysql.table", f"{dialect}.table")),
        "--dialect",
        dialect,
    )
    assert run.code == 0, run
    assert run.out.decode("utf-8").count(absent) == 2


_COMPUTED_DECIMAL_SUMS = """shape Row:
    id: Int
    k: Int
    name: Text
    a60: Decimal(60, 0)
    b60: Decimal(60, 0) | None
    a46: Decimal(46, 2)
    fine46: Decimal(46, 12)
    b46: Decimal(46, 2) | None
    a27: Decimal(27, 2)
    a28: Decimal(28, 2)
    a48: Decimal(48, 2)
    price: Decimal(12, 2)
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
        first60 = first_value(a60) window(partition by id order by id)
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
        dotted46 = a27 * 100000000000000000.0
        dotted47 = a27 * 1000000000000000000.0
        cast46 = Decimal(a28, 46, 2)
        cast47 = Decimal(a28, 47, 2)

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
        top12 = max(price)
        paid_rows = sum(1 for o in group if o.paid)
        pairs = count_distinct(id, name)
        ids = sum(id)
        ks = sum(k)
        rest = sum(id) % 7
        ones = k % 10

table counted:
    from grouped
    select:
        k
        filtered46 = top27 * paid_rows
        filtered47 = top28 * paid_rows
        pairs46 = top27 * pairs
        pairs47 = top28 * pairs
        totals65 = top27 * (ids % ks)
        top12
        spare = coalesce(rest, 1)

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
        total = sum(fine46)
        running = avg(total) window(order by k)

query product31:
    from h
    select total = sum(price * (k * id))

query difference31:
    from h
    select total = sum(price * ((k + id - 1) * k))

query remainder36:
    from grouped
    select total = sum(top12 * (rest * (ones * ones)))

query product69:
    from grouped
    select total = sum(top12 * (ids * k))

query remainder32:
    from grouped
    select total = sum(top12 * (rest * k))

query remainder51:
    from counted
    select total = sum(top12 * (spare * k * k))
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
        "dotted46",
        "dotted47",
        "cast46",
        "cast47",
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
    # remainder is no wider than either side (T8), and of two Int sums wider than a BIGINT. An
    # Int `+`, `-` or `*` of BIGINTs is a BIGINT or fails, and a short one of short values, but
    # not one that reads an Int sum. A
    # bare Decimal adds no digits: a value that reads one keeps native SUM (T14) unless the
    # rest of it passes 46 digits. A number with a dot has the digits that it writes, and
    # `Decimal(x, p, s)` those of its type. SQL tests an operation whose exact result can pass its
    # type, so its values have at most the digits of the type: a COALESCE of a (27, 2) and a
    # (60, 0) is a (60, 2).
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
        "keyed_total": _sum_clamp("a SUM", 60, 0),
        "running60": _sum_clamp("a SUM", 60, 0),
        "product69": _sum_clamp("a SUM", 69),
        "remainder51": _sum_clamp("a SUM", 51),
        "coalesce60": _sum_clamp("a SUM", 60, 0),
        "coalesce62": _sum_clamp("a SUM", 60),
        "branch60": _sum_clamp("a SUM", 60, 0),
        "branch62": _sum_clamp("a SUM", 60),
        "abs60": _sum_clamp("a SUM", 60, 0),
        "round60": _sum_clamp("a SUM", 60, 0),
        "carry47": _sum_clamp("a SUM", 47, 0),
        "lag60": _sum_clamp("a SUM", 60, 0),
        "lag62": _sum_clamp("a SUM", 60),
        "first60": _sum_clamp("a SUM", 60, 0),
        "nullif60": _sum_clamp("a SUM", 60),
        "bare60": _sum_clamp("a SUM", 60, None),
        "bare61": _sum_clamp("a SUM", 61, None),
        "cast47": _sum_clamp("a SUM", 47),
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
        "product31",
        "difference31",
        "remainder36",
        "remainder32",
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
        "dotted46",
        "dotted47",
        "cast46",
        "rank46",
        "rank47",
        "filtered46",
        "filtered47",
        "pairs46",
        "pairs47",
        "totals65",
    ]
    # A total that its type may be too short for is tested; a bare Decimal has none.
    for name in list(sql)[10:]:
        call = f"SUM(`{name}`)"
        total = f"COALESCE({call}, 0)" if f"COALESCE({call}, 0)" in sql[name] else call
        tested = f"JSON_VALUE(CAST({total} AS JSON), _utf8mb4'$' RETURNING DECIMAL("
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


@pytest.mark.parametrize("digits", (15, 18))
def test_mysql_sums_shares_and_deviations_by_their_tested_types(
    tmp_path: Path, digits: int
) -> None:
    """The SQL of a product fails past the 38 digits of its type, before MySQL adds it."""
    text = f"""shape Row:
    id: Int
    a: Decimal({digits}, 2)
    b: Decimal({digits}, 2)

source t: Row = mysql.table("t")

table whole:
    from t
    select total = sum(a), mean = avg(a)

table parts:
    from t
    cross join whole
    select:
        id = t.id
        a = t.a
        b = t.b
        share = t.a / whole.total
        short = round(t.a / whole.total, 9)
        apart = t.a - whole.mean
"""
    products = {
        "share * share": 24,
        "a * b * share": 16,
        "short * short": 18,
        "a * b * short": 13,
        "apart * apart": 24,
    }
    text += "".join(
        f"\nquery q{n}:\n    from parts\n    select x = sum({product})\n"
        for n, product in enumerate(products)
    )
    path = cli_public.source(tmp_path, text)

    run = cli_public.run("emit-sql", path, "--dialect", "mysql", "--format", "json")

    # A share of Decimal(18, 2) values has 30 digits, which MySQL cannot multiply exactly.
    wide = ["q0", "q1"] if digits == 18 else []
    messages = [item["message"] for item in run.json["diagnostics"]]
    assert run.codes == ["PIE-B1000"] * len(wide)
    for name, message in zip(wide, messages, strict=True):
        assert f": {name}. MySQL computes Decimals in nine words" in message
        assert "round an operand first, round(x, n)" in message
    sql = {item["name"]: item["sql"] for item in run.json["artifacts"]}
    assert list(sql) == ["whole", "parts"] + [
        f"q{n}" for n in range(5) if f"q{n}" not in wide
    ]
    for n, places in enumerate(products.values()):
        if f"q{n}" in sql:
            right = f" AS JSON), _utf8mb4'$' RETURNING DECIMAL(38, {places}) ERROR ON ERROR)"
            assert f"{right}), 0){right} AS `x`" in sql[f"q{n}"]


@pytest.mark.parametrize(
    ("value", "call", "digits"),
    [
        ("a", "sum({})", 46),
        # An average of more than 43 digits before the point is refused in turn.
        ("a", "round(avg({}), 6)", 45),
        ("price * ks", "avg({})", 45),
        # Many places, a factor and a tie to even leave the values less room.
        ("a", "round(avg({}), 25)", 36),
        ("a", "round(avg({}) * 1000000000, 6)", 36),
        ("a", 'round(avg({}), 6, "half_even")', 38),
        # No type is narrow enough for 25 places.
        ("a", 'round(avg({}), 25, "half_even")', 38),
    ],
)
def test_mysql_sums_values_converted_as_its_refusal_of_a_sum_says(
    tmp_path: Path, value: str, call: str, digits: int
) -> None:
    text = f"""shape Row:
    k: Int
    a: Decimal(47, 2)
    price: Decimal(12, 2)

source t: Row = mysql.table("t")

table totals:
    from t
    group by k
    select:
        a = max(a)
        price = max(price)
        ks = sum(k)

table converted:
    from totals
    select v = Decimal({value}, {digits}, 2)

query q:
    from {{}}
    select x = {{}}
"""
    fewer = call.replace(', 25, "', ', 6, "')
    refused, run = [
        cli_public.emit_sql(tmp_path, text.format(*item), "mysql", "--format", "json")
        for item in (("totals", call.format(value)), ("converted", fewer.format("v")))
    ]
    [message] = [item["message"] for item in refused.json["diagnostics"]]
    assert ("keep fewer places, such as 6, and select" in message) == (fewer != call)
    assert f"value as Decimal(x, {digits}, 2) in an earlier query," in message
    assert run.codes == []
    converted = run.json["artifacts"][1]["sql"]
    assert f"DECIMAL({digits}, 2)" in converted
    assert value != "a" or f"'$' RETURNING DECIMAL({digits}, 2) ERROR" in converted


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


# The one rule of an exact Decimal sum on the three project targets: a value of
# precision p and scale s sums to Decimal(min(p + 19, max(38, p)), s), checked
# where the type has fewer than p + 19 digits.


def _form(document):
    """How a DuckDB statement writes its Decimal sum: as DuckDB's own, as the
    sums of the values above and below zero, or as those of two halves."""
    if "Pietto Decimal overflow" in document["sql"]:
        return "halves"
    zero = r" THEN CAST\(0 AS DECIMAL\(\d+,\d+\)\) ELSE "
    return "signs" if re.search(zero, document["sql"]) else "own"


@pytest.mark.parametrize(
    ("dialect", "total", "mean"),
    [
        (
            "postgres",
            'CAST(COALESCE(SUM(("price" * (1 - "d"))), 0) AS pg_catalog.numeric(38, 4))',
            'COUNT(("price" * 2))',
        ),
        (
            "mysql",
            "JSON_VALUE(CAST(COALESCE(SUM((`price` * (1 - `d`))), 0) AS JSON), _utf8mb4'$' "
            "RETURNING DECIMAL(38, 4) ERROR ON ERROR)",
            "COUNT((`price` * 2))",
        ),
    ],
)
def test_a_file_sums_a_decimal_expression_with_an_int_literal(
    tmp_path: Path, dialect: str, total: str, mean: str
) -> None:
    path = cli_public.source(
        tmp_path,
        "shape Row:\n    price: Decimal(12, 2)\n    d: Decimal(12, 2)\n"
        f'source rows: Row = {dialect}.table("rows")\n'
        "query q:\n    from rows\n    select:\n"
        "        t = sum(price * (1 - d))\n        m = avg(price * 2)\n",
    )
    run = cli_public.run("emit-sql", path, "--dialect", dialect, "--format", "json")
    assert (run.code, run.codes) == (0, [])
    (artifact,) = run.json["artifacts"]
    assert total in artifact["sql"] and mean in artifact["sql"]


def _sum_document(root, target, body, edit=None):
    from pietto.compiler import compile_sql

    emission = compile_sql(
        decimal_sums.write(root, target, body, edit),
        module="main.pietto",
        kind="query",
        name="q",
        dialect=target,
        emission_contract="contract.json",
    )
    return json.loads(emission.document)


def _refusals(document):
    return [(b["code"], b["subject"]["detail"]) for b in document["blockers"]]


@pytest.mark.parametrize("target", ("postgres", "mysql", "duckdb"))
@pytest.mark.parametrize("name", decimal_sums.PROGRAMS)
def test_a_project_decimal_sum_has_one_type_on_every_target(tmp_path, name, target):
    body, output, (precision, scale), checked = decimal_sums.PROGRAMS[name]
    document = _sum_document(tmp_path / "p", target, body)
    assert document["status"] == "VERIFIED", _refusals(document)
    (column,) = [c for c in document["columns"] if c["label"] == output]
    assert column["logical_type"]["parameters"] == {
        "precision": precision,
        "scale": scale,
    }
    sql = document["sql"]
    if target == "postgres":
        assert f" AS pg_catalog.numeric({precision}, {scale}))" in sql
    elif target == "mysql":
        assert ("JSON_VALUE(" in sql) == (checked or "sum(wide)" in body)
        target_type = f"DECIMAL({precision},{scale})"
        if checked:
            assert (
                f" AS JSON), _utf8mb4'$' RETURNING {target_type} ERROR ON ERROR)" in sql
            )
        else:
            assert f" AS {target_type})" in sql
    elif not checked:
        assert f" AS DECIMAL({precision},{scale}))" in sql
    elif "sum(wide)" in body:
        assert _form(document) == ("halves" if "preceding" in body else "signs")


@pytest.mark.parametrize("target", ("postgres", "mysql", "duckdb"))
def test_a_set_takes_a_decimal_field_beside_a_sum_and_a_product(tmp_path, target):
    # One number of decimal places is enough, and the column has the digits of the widest.
    parts = (
        "query one:\n    from orders\n    select v = amount\n\n"
        "query two:\n    from orders\n    group by cust_id\n"
        "    select v = sum(price)\n\n"
        "query three:\n    from orders\n    select v = amount - price\n\n"
        "query mean:\n    from orders\n    group by cust_id\n"
        "    select v = round(avg(price), 2)\n\n"
        "query apart:\n    from orders\n    select distinct v = amount - price\n\n"
        "query q:\n    {} {}\n"
    )
    for number, (operation, operands, precision) in enumerate(
        (
            ("union all", "one, two", 31),
            ("union all", "mean, two", 31),
            ("union distinct", "one, three", 13),
            ("union all", "one, apart", 13),
            ("except distinct", "two, three", 31),
            ("union all", "one, two, three, one", 31),
            ("except all", "one, three", 13),
            ("intersect distinct", "one, three, two", 31),
        )
    ):
        document = _sum_document(
            tmp_path / str(number), target, parts.format(operation, operands)
        )
        assert document["status"] == "VERIFIED", _refusals(document)
        (column,) = document["columns"]
        assert column["logical_type"]["parameters"] == {
            "precision": precision,
            "scale": 2,
        }
        # PostgreSQL gives an INTERSECT or EXCEPT the type of its first operand, and a
        # UNION that of the one operand whose rows its plan keeps.
        first = f'CAST("o0"."c0" AS pg_catalog.numeric({precision}, 2)) AS "v"'
        narrow = target == "postgres" and operands[:3] in ("one", "mea")
        assert (first in document["sql"]) == narrow
        second = f'CAST("o1"."c0" AS pg_catalog.numeric({precision}, 2)) AS "v"'
        assert second not in document["sql"] or "union" in operation
        # Its execution reads the types again from the compiled facts.
        execution.compile_query(
            tmp_path / str(number),
            module="main.pietto",
            kind="query",
            name="q",
            dialect=target,
            emission_contract="contract.json",
        )


def test_tpch_query_1_sums_in_one_query_on_every_target(tmp_path):
    body = decimal_sums.PROGRAMS["tpch_q1"][0]
    for target in ("postgres", "mysql", "duckdb"):
        document = _sum_document(tmp_path / target, target, body)
        assert document["status"] == "VERIFIED", (target, document["diagnostics"])
        types = {
            c["label"]: c["logical_type"].get("parameters")
            for c in document["columns"]
            if c["label"].startswith("sum_")
        }
        assert types == {
            "sum_qty": {"precision": 34, "scale": 2},
            "sum_base_price": {"precision": 34, "scale": 2},
            "sum_disc_price": {"precision": 38, "scale": 4},
            "sum_charge": {"precision": 38, "scale": 6},
        }


@pytest.mark.parametrize(
    "call, window",
    (("sum", r"OVER \((.*?)\) AS JSON\)"), ("avg", r"WINDOW `w0` AS \((.*?)\)")),
)
def test_a_mysql_window_total_reads_its_text_key_by_its_bytes(tmp_path, call, window):
    """A window has the binary COLLATE of its key beside a column of another
    collation: a checked total is one call, and the two of an average read the window
    from the WINDOW clause."""

    def own(document):
        for source in document["sources"]:
            for field in source["fields"]:
                domain = field["representation"]["domain"]
                if domain["kind"] == "text":
                    domain["collation"] = "utf8mb4_0900_ai_ci"

    body = (
        f"query q:\n{decimal_sums.JOIN}    select:\n        id = orders.o_id\n"
        f"        total = {call}(orders.wide)"
        " window(partition by c.region order by orders.o_id)\n"
    )
    keys = []
    for edit in (None, own):
        document = _sum_document(tmp_path / str(len(keys)), "mysql", body, edit)
        assert document["status"] == "VERIFIED", _refusals(document)
        (text,) = re.findall(window, document["sql"])
        key = re.fullmatch("PARTITION BY (.*?) ORDER BY .*", text)
        assert key is not None, text
        keys.append(key[1])
        assert document["sql"].count("OVER (") == (call == "sum")
    assert keys[1] == keys[0] + " COLLATE utf8mb4_0900_bin"


SUM_OF_X = "query q:\n    from numbers\n    select total = sum(x)\n"
GROUPED_X = "query q:\n    from numbers\n    group by k\n    select:\n        k\n        total = sum(x)\n"


def _numbers(root, target, precision, scale, body=SUM_OF_X, **bounds):
    from pietto.compiler import compile_sql

    decimal_sums.write_numbers(root, target, precision, scale, body, **bounds)
    emission = compile_sql(
        root,
        module="main.pietto",
        kind="query",
        name="q",
        dialect=target,
        emission_contract="contract.json",
    )
    return json.loads(emission.document)


@pytest.mark.parametrize("body", (SUM_OF_X, GROUPED_X), ids=("whole", "grouped"))
@pytest.mark.parametrize(
    "precision, scale, result, guarded",
    (
        (1, 1, 20, False),
        (19, 0, 38, False),
        (20, 0, 38, True),
        (43, 30, 43, True),
        (46, 30, 46, True),
        (47, 0, None, True),
        (65, 2, None, True),
    ),
)
def test_mysql_sums_a_decimal_of_at_most_46_digits(
    tmp_path, body, precision, scale, result, guarded
):
    """MySQL keeps 65 digits of a running total, 46 digits and 19 for the
    number of rows; no unique key is needed for that."""
    document = _numbers(tmp_path / "p", "mysql", precision, scale, body)
    if result is None:
        assert _refusals(document) == [("PIE-B1004", "decimal_sum_limit_exceeded")]
        return
    assert document["status"] == "VERIFIED", _refusals(document)
    total = "SUM(`s0`.`x`)"
    target_type = f"DECIMAL({result},{scale})"
    if guarded:
        returning = f"RETURNING {target_type} ERROR ON ERROR"
        expected = f"JSON_VALUE(CAST({total} AS JSON), _utf8mb4'$' {returning})"
    else:
        expected = f"CAST({total} AS {target_type})"
    assert document["sql"].count(expected) == 1, document["sql"]
    representation = document["columns"][-1]["representation"]
    pair = {"precision": result, "scale": scale}
    assert representation["storage"] == {"kind": "my_decimal"} | pair
    assert representation["domain"] == {"kind": "decimal"} | pair


@pytest.mark.parametrize(
    "precision, scale, result", ((19, 0, 38), (20, 0, 38), (38, 38, 38), (65, 2, 65))
)
def test_postgres_checks_a_decimal_sum_at_38_digits_or_its_argument(
    tmp_path, precision, scale, result
):
    document = _numbers(tmp_path / "p", "postgres", precision, scale)
    assert document["status"] == "VERIFIED", _refusals(document)
    assert (
        f'CAST(COALESCE(SUM("s0"."x"), 0) AS pg_catalog.numeric({result}, {scale}))'
        in document["sql"]
    )


@pytest.mark.parametrize(
    "precision, bounds, form",
    (
        (19, {}, "own"),
        # 16 GiB of 16-byte values are 2**30 rows, and 10**29 * 2**30 < 2**127.
        (29, {}, "own"),
        (30, {}, "signs"),
        (38, {}, "signs"),
        (38, {"min": "0"}, "own"),
        (38, {"max": "0"}, "own"),
        (38, {"min": "-1"}, "signs"),
        (38, {"min": "0", "max": "100"}, "own"),
    ),
)
def test_duckdb_sums_natively_only_where_no_running_total_overflows(
    tmp_path, precision, bounds, form
):
    document = _numbers(tmp_path / "p", "duckdb", precision, 0, **bounds)
    assert document["status"] == "VERIFIED", _refusals(document)
    assert _form(document) == form, document["sql"]
    (total,) = document["columns"]
    # A type never depends on a bound, and a result publishes none.
    pair = {"precision": 38, "scale": 0}
    assert total["logical_type"]["parameters"] == pair
    assert total["representation"]["domain"] == {"kind": "decimal"} | pair


@pytest.mark.parametrize(
    "value, native",
    (
        ("-x", True),
        ("x + x", True),
        ("x - y", False),
        ("x - 1", False),
        ("x if k > 1 else x + x", True),
        ("x if k > 1 else -x", False),
        ("coalesce(nullif(x, 1), x + x)", True),
        ("coalesce(nullif(x, 1), -x)", False),
        ("x union all x", True),
        ("x union all y", False),
        ("sum(x)", True),
        ("sum(-x)", True),
        ("sum(x - y)", False),
    ),
)
def test_duckdb_carries_the_bounds_of_a_decimal_through_a_computation(
    tmp_path, value, native
):
    """A value of 30 digits over one source sums natively only with one sign,
    which each computed value takes from the field's least value, 0. A total by
    group of 28 digits has 38, and its own sum is native with either sign."""
    first, _, second = value.partition(" union all ")
    digits, by = (28, "    group by k\n") if first.startswith("sum") else (30, "")
    body = f"table one:\n    from numbers\n{by}    select v = {first}\n"
    if second:
        body += (
            f"table two:\n    from numbers\n    select v = {second}\n"
            "table both:\n    union all one, two\n"
        )
    name = "both" if second else "one"
    body += f"query q:\n    from {name}\n    select total = sum(v)\n"
    document = _numbers(tmp_path / "p", "duckdb", digits, 0, body, min="0")
    assert document["status"] == "VERIFIED", _refusals(document)
    assert _form(document) == ("own" if native else "signs"), document["sql"]
    unbounded = _numbers(tmp_path / "none", "duckdb", digits, 0, body)
    assert _form(unbounded) == "signs"


def test_duckdb_takes_a_decimal_bound_with_zeros_at_its_end(tmp_path):
    document = _numbers(tmp_path / "p", "duckdb", 38, 2, min="0.00", max="1000.50")
    assert document["status"] == "VERIFIED", _refusals(document)
    assert _form(document) == "own", document["sql"]


# Each way that the suggestion of a refused Decimal sum names.
@pytest.mark.parametrize("call", ("sum", "avg"))
@pytest.mark.parametrize(
    "target, precision, scale, argument, advice",
    (
        ("mysql", 60, 20, "round(x, 2)", "v = round(x, 2), and write sum(v) or avg(v)"),
        ("mysql", 38, 0, "x", "such as Decimal(38, 0)"),
        ("mysql", 46, 0, "x", "values of at most 46 digits"),
        ("postgres", 65, 0, "x", "PostgreSQL project adds values of up to 65 digits"),
    ),
)
def test_the_ways_that_a_refused_decimal_sum_names_compile(
    tmp_path, call, target, precision, scale, argument, advice
):
    total = f"{call}(v)"
    staged = (
        "table rounded:\n    from numbers\n    select v = {}\n"
        "query q:\n    from rounded\n    select total = {}\n"
    ).format
    refused = _numbers(tmp_path / "refused", "mysql", 60, 20, staged("x", total))
    (blocker,) = refused["blockers"]
    assert blocker["subject"]["detail"] == "decimal_sum_limit_exceeded"
    assert advice in blocker["suggestion"]
    if (call, target, precision) == ("avg", "mysql", 46):
        # Its 12 decimal places leave MySQL's average room for 43 digits before the point.
        wide = _numbers(tmp_path / "wide", target, 46, 0, staged(argument, total))
        (blocker,) = wide["blockers"]
        assert blocker["subject"]["detail"] == "decimal_digits_limit_exceeded"
        assert "an average as sum(x) / count(x)" in blocker["suggestion"]
        for value, status in (
            ("round(avg(v), 2)", "BLOCKED"),
            ("round(sum(v) / count(v), 2)", "VERIFIED"),
        ):
            body = staged(argument, value)
            document = _numbers(tmp_path / status, target, 46, 0, body)
            assert document["status"] == status, _refusals(document)
        total = "sum(v) / count(v)"
    document = _numbers(
        tmp_path / "p", target, precision, scale, staged(argument, total)
    )
    assert document["status"] == "VERIFIED", _refusals(document)


@pytest.mark.parametrize("call", ("sum(x)", "avg(x)", "sum(x * 2)", "max(x * 2)"))
def test_duckdb_aggregates_decimals_beside_a_header_parameter(tmp_path, call):
    """The suggestion of `aggregate_not_admitted` names these without a limit."""
    body = (
        "query q(least: Int):\n    from numbers\n    where k > least\n"
        f"    select total = {call}\n"
    )
    document = _numbers(tmp_path / "p", "duckdb", 12, 2, body)
    assert document["status"] == "VERIFIED", _refusals(document)


@pytest.mark.parametrize(
    "dialect, total",
    (
        (
            "postgres",
            'CAST(SUM(("x" * 2)) OVER (ORDER BY "id" ASC) AS pg_catalog.numeric(32, 2))',
        ),
        ("mysql", "CAST(SUM((`x` * 2)) OVER (ORDER BY `id` ASC) AS DECIMAL(32, 2))"),
    ),
)
def test_a_window_sums_a_decimal_expression(tmp_path, dialect, total):
    query = "query q:\n    from {}\n    select total = sum(x * 2) window(order by {})\n"
    path = cli_public.source(
        tmp_path,
        "shape Row:\n    id: Int\n    x: Decimal(12, 2)\n    row_key = unique(id)\n"
        f'source rows: Row = {dialect}.table("rows")\n' + query.format("rows", "id"),
    )
    run = cli_public.run("emit-sql", path, "--dialect", dialect, "--format", "json")
    assert (run.code, run.codes) == (0, [])
    (artifact,) = run.json["artifacts"]
    assert total in artifact["sql"]
    project = _numbers(tmp_path / "p", dialect, 12, 2, query.format("numbers", "k, x"))
    assert project["status"] == "VERIFIED", _refusals(project)


_ROW_BOUNDS = {
    "one row for each key of a JOIN": """table one:
    from numbers
    group by k
    select:
        k
        x = max(x)
query q:
    from one
    let b = one
    inner join b on b.k == one.k
    select total = sum(one.x)
""",
    "a JOIN without a key": """query q:
    from numbers
    let b = numbers
    inner join b on b.k == numbers.k
    select total = sum(numbers.x + b.x) window(partition by numbers.k)
""",
    "a union": """table one:
    from numbers
    select:
        k
        x
table two:
    union all one, one
query q:
    from two
    select total = sum(x) window(partition by k)
""",
}


@pytest.mark.parametrize(
    "shape, precision",
    (
        ("one row for each key of a JOIN", 29),
        # As many rows as an Int counts, each with one digit more for the sum of two values.
        ("a JOIN without a key", 18),
        ("a union", 28),
    ),
)
def test_duckdb_counts_the_rows_that_a_sum_can_add(tmp_path, shape, precision):
    """One more digit than the rows of the shape allow needs the exact form."""
    for digits, form in ((precision, "own"), (precision + 1, "signs")):
        document = _numbers(
            tmp_path / str(digits), "duckdb", digits, 0, _ROW_BOUNDS[shape]
        )
        assert document["status"] == "VERIFIED", _refusals(document)
        assert _form(document) == form, document["sql"]


@pytest.mark.parametrize(
    "frame, whole",
    (
        ("partition by k", True),
        ("order by k, x", True),
        ("order by k, x rows between unbounded preceding and current row", True),
        ("order by k, x rows between unbounded preceding and 2 following", True),
        ("order by k, x rows between 2 preceding and unbounded following", True),
        (
            "order by k, x rows between unbounded preceding and unbounded following",
            True,
        ),
        ("order by k, x groups between current row and unbounded following", True),
        ("order by k, x rows between 1 preceding and current row", False),
        ("order by k, x rows between unbounded preceding and 1 preceding", False),
        ("order by k, x rows between 1 following and unbounded following", False),
        (
            "order by k, x rows between unbounded preceding and current row"
            " exclude current row",
            False,
        ),
    ),
)
@pytest.mark.parametrize("name", ("sum", "avg"))
def test_a_duckdb_window_adds_halves_where_no_frame_holds_the_partition(
    tmp_path, name, frame, whole
):
    """DuckDB also adds up parts of the partition that no frame reads. A frame
    may fit where such a part does not, so neither the values' one sign nor the
    split by sign proves its sum, unless one frame holds every row of the
    partition and must then fit itself."""
    body = f"query q:\n    from numbers\n    select:\n        k\n        total = {name}(x) window({frame})\n"
    for number, bounds in enumerate(({}, {"min": "0"})):
        document = _numbers(tmp_path / str(number), "duckdb", 38, 0, body, **bounds)
        assert document["status"] == "VERIFIED", _refusals(document)
        form = ("own" if bounds else "signs") if whole else "halves"
        assert _form(document) == form, document["sql"]


@pytest.mark.parametrize(
    "precision, call, once",
    ((19, "sum(x * x)", True), (19, "avg(x * x)", True), (9, "sum(x * x)", False)),
)
def test_duckdb_computes_an_argument_that_a_form_reads_twice_once(
    tmp_path, precision, call, once
):
    """The sums by sign and the average read the column of the block's input
    that holds the argument; a sum that reads it once keeps it in place."""
    document = _numbers(
        tmp_path / "p",
        "duckdb",
        precision,
        0,
        f"query q:\n    from numbers\n    select total = {call}\n",
    )
    assert document["status"] == "VERIFIED", _refusals(document)
    sql, product = document["sql"], '("c1" * "c1")'
    assert sql.count(product) == 1, sql
    column = f'FROM (SELECT *, {product} AS "a0" FROM temp.main."pietto_arrow_0"'
    assert (column in sql) is once, sql
    assert (f"sum({product})" in sql) is not once, sql


@pytest.mark.parametrize(
    "call, text",
    (
        ("sum(x * x)", '(CAST("c1" AS DECIMAL(19,1)) * "c1")'),
        ("avg(x * x)", '(CAST("c1" AS DECIMAL(19,1)) * "c1")'),
        # 38 digits, whatever the digits of the products.
        (
            "sum(x * x * (x * x))",
            '((CAST("c1" AS DECIMAL(19,1)) * "c1")'
            ' * (CAST("c1" AS DECIMAL(19,1)) * "c1"))',
        ),
        # The digits of this sum follow from those of the product.
        (
            "sum(x * x + x)",
            '(CAST(CAST("c1" AS DECIMAL(19,1)) * "c1" AS DECIMAL(24,2)) + "c1")',
        ),
        ("sum(x * k)", '("c1" * "c0")'),
    ),
)
def test_a_duckdb_product_has_a_cast_only_where_its_reader_needs_its_type(
    tmp_path, call, text
):
    """The left factor of 19 digits makes DuckDB multiply in 128 bits; a sum
    and an operation of 38 digits take the wider type that this gives."""
    body = f"query q:\n    from numbers\n    select total = {call}\n"
    document = _numbers(tmp_path / "p", "duckdb", 12, 1, body)
    assert document["status"] == "VERIFIED", _refusals(document)
    sql = document["sql"]
    assert f"sum({text})" in sql or f'{text} AS "a0"' in sql, sql


def test_mysql_checks_the_whole_units_of_a_staged_average(tmp_path: Path) -> None:
    """A product can fit as whole units even when it needs ten words in dollars."""
    source = """shape Item:
    g: Int
    a: Decimal(15, 2) | None
    c: Decimal(15, 2)

source items: Item = mysql.table("items")

query grouped:
    from items
    group by g
    select r = round(avg(a) * max(c) * (max(g) / count() window()), 2)

query totals:
    from items
    group by g
    select r = round(total(avg(a)) * max(c) * (max(g) / count() window()), 2)

query too_wide:
    from items
    group by g
    select r = round(avg(a) * max(c) * count() window() * max(g), 2)
"""
    run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")
    statements = {item["name"]: item["sql"] for item in run.json["artifacts"]}
    assert list(statements) == ["grouped", "totals"]
    for sql in statements.values():
        # Both factors are in hundredths. Keep one division by 10000 times
        # the non-null count, including its empty-group guard.
        assert " * 100) AS DECIMAL(34, 0))" in sql
        assert " * 100) AS DECIMAL(15, 0))" in sql
        assert "CAST(NULLIF(" in sql and " AS DECIMAL(19, 0)) * 10000)" in sql
    # One more Int makes the product too wide even in whole units.
    [error] = [d for d in run.json["diagnostics"] if d["severity"] == "error"]
    assert error["code"] == "PIE-B1000"
    assert "RelationIR: too_wide." in error["message"]
    assert "nine words of nine digits" in error["message"]
