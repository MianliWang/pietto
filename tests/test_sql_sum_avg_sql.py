from __future__ import annotations

import json
from pathlib import Path
from typing import cast

import pytest

import _pietto_cli_public as cli_public
from _pietto_sql_emission_document import MYSQL_HINT
import pietto.cli as cli

REPO_ROOT = Path(__file__).resolve().parents[1]
GOLDEN_ROOT = REPO_ROOT / "tests" / "fixtures" / "golden"
POSTGRES_INPUT = Path("tests/fixtures/phase20/postgres_sum_avg_aggregate.pietto")
MYSQL_INPUT = Path("tests/fixtures/phase20/mysql_sum_avg_aggregate.pietto")
POSTGRES_GOLDEN = "emit_sql_sum_avg_aggregate.sql"
MYSQL_GOLDEN = "emit_mysql_sum_avg_aggregate.sql"


@pytest.mark.parametrize(
    ("input_path", "dialect", "golden_name"),
    [
        (POSTGRES_INPUT, "postgres", POSTGRES_GOLDEN),
        (MYSQL_INPUT, "mysql", MYSQL_GOLDEN),
    ],
)
def test_cli_text_sum_avg_sql_matches_reviewed_golden(
    input_path: Path,
    dialect: str,
    golden_name: str,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    monkeypatch.chdir(REPO_ROOT)

    assert cli.main(["emit-sql", str(input_path), "--dialect", dialect]) == 0

    captured = capsys.readouterr()
    assert captured.err == ""
    assert captured.out.encode("utf-8") == _golden_bytes(golden_name)


@pytest.mark.parametrize(
    ("input_path", "dialect", "golden_name"),
    [
        (POSTGRES_INPUT, "postgres", POSTGRES_GOLDEN),
        (MYSQL_INPUT, "mysql", MYSQL_GOLDEN),
    ],
)
def test_cli_json_sum_avg_sql_success_preserves_v1_shape(
    input_path: Path,
    dialect: str,
    golden_name: str,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    monkeypatch.chdir(REPO_ROOT)

    assert (
        cli.main(
            [
                "emit-sql",
                str(input_path),
                "--dialect",
                dialect,
                "--format",
                "json",
            ]
        )
        == 0
    )

    result = _read_json(capsys)

    assert set(result) == {
        "schema_version",
        "command",
        "ok",
        "path",
        "dialect",
        "diagnostics",
        "cli_errors",
        "artifacts",
        "output",
    }
    assert result["schema_version"] == 1
    assert result["command"] == "emit-sql"
    assert result["ok"] is True
    assert result["dialect"] == dialect
    assert result["diagnostics"] == []
    assert result["cli_errors"] == []
    assert result["output"] is None
    artifacts = cast(list[dict[str, object]], result["artifacts"])
    assert artifacts == [
        {
            "kind": "relation",
            "name": "paid_order_stats",
            "sql": _golden_sql(golden_name),
        }
    ]


@pytest.mark.parametrize(
    ("input_path", "dialect", "golden_name"),
    [
        (POSTGRES_INPUT, "postgres", POSTGRES_GOLDEN),
        (MYSQL_INPUT, "mysql", MYSQL_GOLDEN),
    ],
)
def test_cli_json_sum_avg_sql_output_writes_exact_sql(
    input_path: Path,
    dialect: str,
    golden_name: str,
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    output_path = tmp_path / f"{dialect}-sum-avg.sql"
    monkeypatch.chdir(REPO_ROOT)

    assert (
        cli.main(
            [
                "emit-sql",
                str(input_path),
                "--dialect",
                dialect,
                "--format",
                "json",
                "--output",
                str(output_path),
            ]
        )
        == 0
    )

    result = _read_json(capsys)

    assert result["ok"] is True
    assert result["diagnostics"] == []
    assert result["output"] == {"path": str(output_path), "written": True}
    artifacts = cast(list[dict[str, object]], result["artifacts"])
    assert artifacts[0]["sql"] == _golden_sql(golden_name)
    assert output_path.read_bytes() == _golden_bytes(golden_name)


@pytest.mark.parametrize(
    ("select_body", "expected_code"),
    [
        ("        revenue = sum(1)\n", "PIE-S2315"),
        ("        average = avg(1)\n", "PIE-S2315"),
        ("        revenue = sum(status)\n", "PIE-S2314"),
        ("        average = avg(status)\n", "PIE-S2314"),
        ("        revenue = sum(avg(amount))\n", "PIE-S2311"),
        (
            "        revenue = sum(amount) if any(o.amount > 0 for o in orders) else 1\n",
            "PIE-S2310",
        ),
        ("        status\n        revenue = sum(amount)\n", "PIE-S2312"),
    ],
)
def test_invalid_sum_avg_shapes_stop_before_sql_without_artifacts(
    select_body: str,
    expected_code: str,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = tmp_path / "invalid-sum-avg.pietto"
    path.write_text(
        "shape Order:\n"
        "    status: Text\n"
        "    amount: Int\n"
        "    price: Decimal\n"
        'source orders: Order = postgres.table("orders")\n'
        "table paid_order_stats:\n"
        "    from orders\n"
        "    select:\n"
        f"{select_body}",
        encoding="utf-8",
    )

    assert (
        cli.main(
            [
                "emit-sql",
                str(path),
                "--dialect",
                "postgres",
                "--format",
                "json",
            ]
        )
        == 1
    )

    result = _read_json(capsys)
    diagnostics = cast(list[dict[str, object]], result["diagnostics"])
    codes = [diagnostic["code"] for diagnostic in diagnostics]

    assert result["ok"] is False
    assert codes == [expected_code]
    assert "PIE-B1000" not in codes
    assert result["artifacts"] == []


_MYSQL_READINGS = (
    "shape Reading:\n"
    "    id: Int\n"
    "    station: Int\n"
    "    level: Float | None\n"
    "    hits: Int\n"
    "    id_key = unique(id)\n"
    ""
    'source readings: Reading = mysql.table("readings")\n'
    "\n"
)


def _total(argument: str, over: str = "") -> str:
    """MySQL's guarded sum of a Float."""
    return (
        f"CASE WHEN ABS(SUM({argument}){over}) < 1e300 THEN SUM({argument}){over} "
        f"+ 0e0 ELSE SUM({argument} * 0.5e0){over} * 2e0 END"
    )


WINDOW_HINT = MYSQL_HINT.replace(" */", " SET_VAR(windowing_use_high_precision=ON) */")


def test_mysql_float_totals_fail_where_mysql_reads_an_overflow_as_zero(
    tmp_path: Path,
) -> None:
    # MySQL 8.4 raises no error where a DOUBLE SUM or AVG overflows: the client reads 0.0, or
    # the largest DOUBLE once a temporary table has held the total, as for this ORDER BY.
    # Twice the sum of the halves raises error 1690 in both cases. Inside an expression the
    # guarded total is one operand. avg(Int) cannot overflow and keeps its SQL.
    path = cli_public.source(
        tmp_path,
        _MYSQL_READINGS + "query station_levels:\n"
        "    from readings\n"
        "    group by station\n"
        "    select:\n"
        "        station\n"
        "        total = sum(level)\n"
        "        rest = 2.0 - sum(level)\n"
        "        lowered = -avg(level)\n"
        "        mean_hits = avg(hits)\n"
        "        lowest = min(level)\n"
        "    having total > 1.0\n"
        "    order by total desc\n",
    )

    run = cli_public.run("emit-sql", path, "--dialect", "mysql")

    total = _total("`level`")
    assert (run.code, run.err) == (0, b"")
    assert run.text == (
        "-- station_levels\n"
        f"SELECT {MYSQL_HINT}\n"
        "    ANY_VALUE(`station`) AS `station`,\n"
        f"    COALESCE({total}, 0e0) AS `total`,\n"
        f"    2.0e0 - COALESCE({total}, 0e0) AS `rest`,\n"
        f"    -({total} / COUNT(`level`)) AS `lowered`,\n"
        "    AVG(CAST(`hits` AS DOUBLE)) AS `mean_hits`,\n"
        "    MIN(`level`) + 0 AS `lowest`\n"
        "FROM `readings`\n"
        "GROUP BY\n"
        "    COALESCE(`station`, `station`)\n"
        "HAVING\n"
        f"    COALESCE({total}, 0e0) > 1.0e0\n"
        "ORDER BY\n"
        f"    COALESCE({total}, 0e0) DESC;\n"
    )


def test_postgres_float_totals_have_one_zero_and_no_sum_of_squares(
    tmp_path: Path,
) -> None:
    # PostgreSQL gives -0.0 for a sum of -0.0 only, and its AVG fails once the sum of the
    # squares overflows, as for two values of 1e200. avg(Int) and a Decimal have neither.
    # The zero is inside the call: a `real` column plus 0.0 adds up in double precision.
    path = cli_public.source(
        tmp_path,
        _MYSQL_READINGS.replace("mysql.table", "postgres.table")
        + "query station_levels:\n"
        "    from readings\n"
        "    group by station\n"
        "    select:\n"
        "        station\n"
        "        total = sum(level)\n"
        "        rest = 2.0 - sum(level)\n"
        "        lowered = -avg(level)\n"
        "        mean_hits = avg(hits)\n"
        "    having total > 1.0\n"
        "query running:\n"
        "    from readings\n"
        "    select:\n"
        "        id\n"
        "        total = sum(level) window(order by id)\n"
        "        mean = avg(level) window(order by id)\n",
    )

    run = cli_public.run("emit-sql", path, "--dialect", "postgres")

    assert (run.code, run.err) == (0, b"")
    grouped, _, windows = run.text.partition("-- running\n")
    assert '    COALESCE(SUM("level" + 0.0), 0.0) AS "total",\n' in grouped
    two, one = (f"CAST('{n}' AS pg_catalog.float8)" for n in ("2.0", "1.0"))
    assert f'    {two} - COALESCE(SUM("level" + 0.0), 0.0) AS "rest",\n' in grouped
    mean = 'SUM("level" + 0.0) / COUNT("level")'
    assert f'    -({mean}) AS "lowered",\n' in grouped
    assert 'AVG(CAST("hits" AS double precision)) AS "mean_hits"\n' in grouped
    assert f'    COALESCE(SUM("level" + 0.0), 0.0) > {one};\n' in grouped
    over = 'OVER (ORDER BY "id" ASC)'
    assert windows == (
        "SELECT\n"
        '    "id" AS "id",\n'
        f'    COALESCE(SUM("level" + 0.0) {over}, 0.0) AS "total",\n'
        f'    SUM("level" + 0.0) {over} / COUNT("level") {over} AS "mean"\n'
        'FROM "readings";\n'
    )


def test_mysql_float_window_totals_read_one_named_window(tmp_path: Path) -> None:
    # MySQL computes each OVER clause apart, 30 times as slow for a guard of three, so equal
    # windows are declared once, beside the authored ones. The statement fixes the setting
    # without which MySQL loses small values beside large ones in a sliding frame.
    path = cli_public.source(
        tmp_path,
        _MYSQL_READINGS + "query running:\n"
        "    from readings\n"
        "    let __pietto_window = window(partition by station order by id)\n"
        "    select:\n"
        "        id\n"
        "        own = sum(level) window __pietto_window\n"
        "        total = sum(level) window(order by id)\n"
        "        mean = avg(level) window(order by id)\n"
        "        near = avg(level * 2.0) window(order by id rows 2 preceding)\n"
        "        place = row_number() window(order by id)\n",
    )

    run = cli_public.run("emit-sql", path, "--dialect", "mysql")

    first, second = " OVER `__pietto_window2`", " OVER `__pietto_window3`"
    near = "(`level` * 2.0e0)"
    assert (run.code, run.err) == (0, b"")
    assert run.text == (
        "-- running\n"
        f"SELECT {WINDOW_HINT}\n"
        "    `id` AS `id`,\n"
        f"    COALESCE({_total('`level`', ' OVER `__pietto_window`')}, 0e0) AS `own`,\n"
        f"    COALESCE({_total('`level`', first)}, 0e0) AS `total`,\n"
        f"    {_total('`level`', first)} / COUNT(`level`){first} AS `mean`,\n"
        f"    {_total(near, second)} / COUNT({near}){second} AS `near`,\n"
        f"    CAST(ROW_NUMBER(){first} AS SIGNED) AS `place`\n"
        "FROM `readings`\n"
        "WINDOW\n"
        "    `__pietto_window` AS (PARTITION BY `station` ORDER BY `id` ASC),\n"
        "    `__pietto_window2` AS (ORDER BY `id` ASC),\n"
        "    `__pietto_window3` AS (ORDER BY `id` ASC ROWS 2 PRECEDING);\n"
    )


def test_mysql_guards_a_float_total_once_over_a_frame_without_this_row(
    tmp_path: Path,
) -> None:
    # The calls of one total, and values over one authored window, read one window.
    path = cli_public.source(
        tmp_path,
        _MYSQL_READINGS + "query beside:\n"
        "    from readings\n"
        "    let earlier = window(order by id rows between 3 preceding and 1 preceding)\n"
        "    select:\n"
        "        total = sum(level) window(order by id rows between 1 following and 2 following)\n"
        "        mean = avg(level) window earlier\n"
        "        last = last_value(hits) window earlier\n",
    )

    run = cli_public.run("emit-sql", path, "--dialect", "mysql")

    after, before = " OVER `__pietto_window`", " OVER `earlier`"
    total = f"{_total('`level`', before)} / COUNT(`level`){before}"
    assert (run.code, run.err) == (0, b"")
    assert run.text == (
        "-- beside\n"
        f"SELECT {WINDOW_HINT}\n"
        f"    COALESCE(CASE WHEN LEAD(1){after} = 1 THEN {_total('`level`', after)} END, 0e0) AS `total`,\n"
        f"    CASE WHEN ROW_NUMBER(){before} > 1 THEN {total} END AS `mean`,\n"
        f"    CASE WHEN ROW_NUMBER(){before} > 1 THEN LAST_VALUE(`hits`){before} END"
        " AS `last`\n"
        "FROM `readings`\n"
        "WINDOW\n"
        "    `earlier` AS (ORDER BY `id` ASC ROWS BETWEEN 3 PRECEDING AND 1 PRECEDING),\n"
        "    `__pietto_window` AS (ORDER BY `id` ASC ROWS BETWEEN 1 FOLLOWING AND 2 FOLLOWING);\n"
    )


def test_mysql_windows_of_other_totals_keep_their_sql(tmp_path: Path) -> None:
    # An average of Int adds up DOUBLE values too, so its statement fixes the setting.
    fields = (
        ("lowest = min(level)", "MIN(COALESCE(`level`))", "lowest", MYSQL_HINT),
        ("hit_total = sum(hits)", "SUM(`hits`)", "hit_total", MYSQL_HINT),
        ("mean = avg(hits)", "AVG(CAST(`hits` AS DOUBLE))", "mean", WINDOW_HINT),
    )
    for field, sql, name, hint in fields:
        keys, zero = "`id` ASC", ""
        if name == "lowest":  # Rows that tie stand by the value, the least first.
            keys += ", `level` IS NULL, `level` ASC ROWS UNBOUNDED PRECEDING"
            zero = " + 0"
        path = cli_public.source(
            tmp_path,
            _MYSQL_READINGS + "query running:\n"
            "    from readings\n"
            f"    select {field} window(order by id)\n",
        )

        run = cli_public.run("emit-sql", path, "--dialect", "mysql")

        assert (run.code, run.err) == (0, b"")
        assert run.text == (
            "-- running\n"
            f"SELECT {hint}\n"
            f"    {sql} OVER (ORDER BY {keys}){zero} AS `{name}`\n"
            "FROM `readings`;\n"
        )


def test_a_mysql_statement_fixes_the_setting_for_a_relation_that_it_reads(
    tmp_path: Path,
) -> None:
    path = cli_public.source(
        tmp_path,
        _MYSQL_READINGS + "table running:\n"
        "    from readings\n"
        "    select:\n"
        "        id\n"
        "        total = sum(level) window(order by id)\n"
        "query high:\n"
        "    from running\n"
        "    where total > 1.0\n"
        "    select id\n"
        "query other:\n"
        "    from readings\n"
        "    select id\n",
    )

    run = cli_public.run("emit-sql", path, "--dialect", "mysql")

    assert (run.code, run.err) == (0, b"")
    _, high = run.text.split("-- high\n")
    high, other = high.split("-- other\n")
    assert f")\nSELECT {WINDOW_HINT}\n" in high and high.count("SET_VAR(") == 2
    assert WINDOW_HINT not in other and MYSQL_HINT in other


def _golden_text(name: str) -> str:
    return (GOLDEN_ROOT / name).read_text(encoding="utf-8")


def _golden_sql(name: str) -> str:
    """The SQL of a one-artifact golden, without its `--` name line and `;`."""

    return _golden_text(name).split("\n", 1)[1].removesuffix(";\n")


def _golden_bytes(name: str) -> bytes:
    return (GOLDEN_ROOT / name).read_bytes()


def _read_json(capsys: pytest.CaptureFixture[str]) -> dict[str, object]:
    captured = capsys.readouterr()
    assert captured.err == ""
    return cast(dict[str, object], json.loads(captured.out))
