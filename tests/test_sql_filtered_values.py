"""A row that a filter leaves out fails nothing on PostgreSQL and DuckDB (docs/language.md,
"Filtered values"), whatever order the server gives the conditions that it has in one place."""

from __future__ import annotations

from datetime import date
import json
from pathlib import Path
import re
from typing import Any

import pytest

import _pietto_cli_public as cli_public
import _pietto_sql_duckdb as duckdb_public
import _pietto_sql_emission as probe
import _pietto_sql_emission_public as emission_public
from pietto import execution

READER = "query result:\n    from g\n    where v > 5\n    select id\n"


def _filtered(where: str, value: str = "100 / id") -> str:
    return f"query g:\n    from rows\n    where {where}\n    select id, flag, v = {value}\n"


def _joined(kind: str, where: str, value: str) -> str:
    """`rows` twice; `where` is the end of the `on`, or a clause of its own."""
    return (
        "query g:\n    from rows\n    let r = rows\n"
        f"    {kind} join r on r.id == rows.id{where}\n"
        f"    select id = rows.id, v = {value}\n"
    )


def _project(
    tmp_path: Path, body: str, policy: str = "preserve_literals"
) -> tuple[str, list[str]]:
    """The PostgreSQL SQL of a project over the table `rows`, with short names, and the roles of
    its ranges. A second reader checks the document."""
    item = probe.parameterized_fixture(
        "postgres", body, policy, protocol=policy != "preserve_literals"
    )
    _, data = probe.compile_case(tmp_path, item["source"], item["contract"], policy)
    document = emission_public.decode_public(data)
    assert document["status"] == "VERIFIED", document
    sql = re.sub(r"CAST\((\d+) AS pg_catalog\.int8\)", r"\1", document["sql"])
    for name, short in (
        ('"public"."phase66 source é"', "rows"),
        ("order.id", "id"),
        ("flag value", "flag"),
        ('"', ""),
    ):
        sql = sql.replace(name, short)
    return sql, [item["role"] for item in document["ranges"]]


@pytest.mark.parametrize(
    ("body", "parts"),
    [
        # PostgreSQL tests `v > 5` first, as the cheaper condition.
        (
            _filtered("id < 0 or id > 0") + READER,
            (
                "((s0.id < 0) OR (s0.id > 0)) AS kept",
                "CASE WHEN t1.kept THEN (100 / t1.c0) END",
            ),
        ),
        (
            _filtered("flag", "id + 1") + READER,
            ("s0.flag IS TRUE AS kept", "CASE WHEN t1.kept THEN (t1.c0 + 1) END"),
        ),
        # A filter of another table than the value's, in a `where` and in an `on`.
        (
            _joined("inner", "\n    where r.flag", "100 / rows.id") + READER,
            ("CASE WHEN t1.kept THEN (100 / t1.c0) END",),
        ),
        (
            _joined("inner", " and r.flag", "100 / rows.id") + READER,
            ("m1.flag IS TRUE AS kept", "CASE WHEN t0.kept THEN (100 / t0.c0) END"),
        ),
        # PostgreSQL sorts by the value before the JOIN.
        (
            _joined("inner", "\n    where r.flag", "100 / rows.id")
            + "query result:\n    from g\n    select id, v\n    order by v, id\n",
            ("CASE WHEN t1.kept THEN (100 / t1.c0) END",),
        ),
        # Within one condition.
        (
            "query result:\n    from rows\n    where flag and 100 / id > 5\n    select id\n",
            ("(s0.flag AND (CASE WHEN s0.flag THEN (100 / s0.id) END > 5))",),
        ),
        # The test before the groups is one more key of them.
        (
            _filtered("flag").replace(
                "    select id, flag, v = 100 / id\n",
                "    group by id\n    select id, v = 100 / id, n = count()\n",
            )
            + READER,
            (
                "GROUP BY t1.c0, t1.kept",
                "CASE WHEN t2.kept THEN (100 / t2.c0) END",
            ),
        ),
        (
            "query g:\n    from rows\n    group by id\n"
            "    select id, v = 100 / id, n = count()\n    having id != 0\n" + READER,
            ("(t1.c0 <> 0) AS kept", "CASE WHEN t2.kept THEN (100 / t2.c0) END"),
        ),
        # It tests one below a union.
        (
            _filtered("flag")
            + "query o:\n    from rows\n    select id, flag, v = id\n"
            + "query h:\n    union all g, o\n"
            + READER.replace("from g", "from h"),
            ("CASE WHEN t1.kept THEN (100 / t1.c0) END",),
        ),
        # The filter on the divisor is enough, and the other one is not asked.
        (
            _joined("inner", "\n    where r.flag and rows.id > 0", "100 / rows.id")
            + READER,
            ("(t0.c0 > 0) AS kept2", "CASE WHEN t1.kept2 THEN (100 / t1.c0) END"),
        ),
    ],
)
def test_postgres_projects_guard_a_value_behind_a_filter(
    tmp_path: Path, body: str, parts: tuple[str, ...]
) -> None:
    sql, roles = _project(tmp_path, body)
    for part in parts:
        assert part in sql
    assert roles.count("kept_open") == roles.count("kept_close") == 1
    assert "every_row" not in roles
    _replayed(tmp_path)


def _replayed(tmp_path: Path) -> None:
    """Saved and loaded, the query keeps its bytes."""
    query = execution.compile_query(
        tmp_path,
        module="main.pietto",
        kind="query",
        name="result",
        dialect="postgres",
        emission_contract="contract.json",
        literal_policy="preserve",
    )
    bundle = execution.export_bundle(query)
    loaded = execution.load_bundle(
        bundle.payload,
        expected_pin=bundle.pin,
        accepted_producer=bundle.producer,
        accepted_compatibility=bundle.compatibility,
    )
    assert execution.export_bundle(loaded).payload == bundle.payload


def test_postgres_projects_add_no_key_to_groups_with_several_sets(
    tmp_path: Path,
) -> None:
    """PostgreSQL tests no condition below them, but one beside their `having`."""
    item = probe.parameterized_fixture(
        "postgres",
        "query g:\n    from rows\n    where flag\n    group by rollup(id)\n"
        "    select id, all_id = grouping(id), v = 100 / id\n    having count() > 1\n"
        + READER,
        protocol=False,
    )
    _, data = probe.compile_case(
        tmp_path, item["source"], item["contract"], "preserve_literals"
    )
    sql = json.loads(data)["sql"]
    assert 'GROUP BY ROLLUP ("t1"."c0"))' in sql
    assert sql.count("CASE WHEN") == sql.count('AS "kept"') == 1
    _replayed(tmp_path)


@pytest.mark.parametrize(
    "body",
    [
        # No condition reads the value.
        _filtered("flag") + "query result:\n    from g\n    select id, v\n",
        # The first test computes the value, and has failed where it fails.
        "query result:\n    from rows\n    where 100 / id > 5 and 100 / id < 90\n    select id\n",
        # Nothing can fail.
        _filtered("flag", "len(text)") + READER,
        _filtered("flag", "id / 100") + READER,
        # Groups are there before the value and the sort by it.
        "query result:\n    from rows\n    where flag\n    group by text\n"
        "    select text, most = max(id) + 1\n    order by most, text\n",
        # The value tests its divisor itself.
        _filtered("flag", "100 / id if id != 0 else None") + READER,
        # Equal keys of a JOIN are no filter, and MySQL's and PostgreSQL's server tests stay apart.
        _joined("inner", "", "100 / rows.id") + READER,
        # PostgreSQL computes a relation with a LIMIT, or one that is read twice, by itself.
        _filtered("flag") + "    order by id\n    limit 9\n" + READER,
        _filtered("flag")
        + "query h:\n    from g\n    select id\nquery result:\n    from g\n"
        "    inner join h on h.id == g.id\n    where g.v > 5\n    select g.id\n",
        # An index on `rows.id` can find the end of a range that is not a quotient.
        "query result:\n    from rows\n    let r = rows\n"
        "    inner join r on r.id == rows.id\n    where r.flag and rows.id + 1 > 5\n"
        "    select id = rows.id\n",
    ],
)
def test_postgres_projects_leave_any_other_statement_alone(
    tmp_path: Path, body: str
) -> None:
    _, roles = _project(tmp_path, body)
    assert not [
        role for role in roles if role.startswith("kept") or role == "every_row"
    ]


@pytest.mark.parametrize(
    ("more", "where"),
    [
        ("", "any(r.id == rows.id and r.flag for r in rows)"),
        ("query z:\n    from rows\n    where flag\n    select id\n", "id in z"),
    ],
)
def test_postgres_projects_end_a_filter_over_another_relation(
    tmp_path: Path, more: str, where: str
) -> None:
    """The SQL has the filter once: a second one could run for each row by itself."""
    sql, roles = _project(tmp_path, more + _filtered(where) + READER)
    assert roles.count("every_row") == sql.count(" OFFSET 0)") == 1
    assert "kept" not in sql
    _replayed(tmp_path)
    # Where nothing needs it, there is none.
    body = _filtered(where) + "query result:\n    from g\n    select id, v\n"
    _, roles = _project(tmp_path / "other", more + body)
    assert "every_row" not in roles


@pytest.mark.parametrize(
    ("kind", "table", "written"),
    [("left", "r", "INNER"), ("full", "r", "RIGHT"), ("right", "rows", "INNER")],
)
def test_postgres_projects_write_the_join_that_the_filter_leaves(
    tmp_path: Path, kind: str, table: str, written: str
) -> None:
    """PostgreSQL does not find it behind the CASE."""
    body = _joined(kind, f"\n    where {table}.flag", f"100 / {table}.id") + READER
    sql, roles = _project(tmp_path, body)
    assert f"rows AS m0 {written} JOIN rows AS m1" in sql
    assert roles.count("kept_open") == 1
    _replayed(tmp_path)
    # Without a CASE the statement keeps the JOIN of its author.
    body = _joined(kind, f"\n    where {table}.flag", f"{table}.id") + READER
    sql, _ = _project(tmp_path / "other", body)
    assert f"rows AS m0 {kind.upper()} JOIN rows AS m1" in sql


@pytest.mark.parametrize(
    "reader",
    [
        # An `any` before a JOIN.
        "query result:\n    let p = rows\n    from rows\n"
        "    where any(m.v == rows.id for m in g)\n    left join p on p.id == rows.id\n"
        "    select id = rows.id\n",
        # The body of a `let` with a `capture`.
        "query result:\n    let m:\n        capture rows\n        from g\n"
        "        where g.v == rows.id\n        select g.id\n"
        "    from rows\n    where exists m\n    select id = rows.id\n",
    ],
)
def test_postgres_projects_keep_an_outer_join_that_a_test_reads(
    tmp_path: Path, reader: str
) -> None:
    """The test drops the rows without a match, but it is no condition of the statement."""
    body = _joined("left", "\n    where rows.flag", "100 / r.id") + reader
    sql, _ = _project(tmp_path, body)
    assert "rows AS m0 LEFT JOIN rows AS m1" in sql
    _replayed(tmp_path)


def test_postgres_projects_tell_a_removed_row_from_one_without_a_match(
    tmp_path: Path,
) -> None:
    """The filter of `g` has no value for a row of `rows` without one of `g`."""
    body = (
        "query g:\n    from rows\n    where flag\n    select id\n"
        "query h:\n    from rows\n    left join g on g.id == rows.id\n"
        "    select id = rows.id, v = 100 / (1 if g.id is None else g.id)\n"
        "query result:\n    from h\n    where v > 5\n    select id\n"
    )
    sql, _ = _project(tmp_path, body)
    assert " IS NOT FALSE" in sql
    _replayed(tmp_path)


def test_postgres_projects_write_a_placeholder_once(tmp_path: Path) -> None:
    body = _filtered("id != 7", "100 / id") + READER
    sql, roles = _project(tmp_path, body, "bind_safe_literals")
    assert "kept" not in sql and "kept_open" not in roles


HEAD = """shape Row:
    row_key = unique(id)
    id: Int
    a: Int
    b: Int
    flag: Bool
source rows: Row = postgres.table("app.rows")
source more: Row = postgres.table("app.more")

"""
QUOTIENT = '(CAST("a" AS bigint) / "b")'


def _file(tmp_path: Path, body: str) -> str:
    """The SQL of the last definition of a single file."""
    run = cli_public.emit_sql(tmp_path, HEAD + body, "postgres")
    assert run.code == 0, run.err
    return run.text.rpartition("-- result\n")[2]


@pytest.mark.parametrize(
    ("body", "part"),
    [
        (
            _filtered("b < 0 or b > 0", "a / b") + READER,
            f'CASE WHEN (("b" < 0) OR ("b" > 0)) THEN {QUOTIENT} ELSE NULL END AS "v"',
        ),
        (
            "query g:\n    from rows\n    group by a, b\n"
            "    select id = a, b, v = a / b, n = count()\n    having b != 0\n"
            + READER,
            f'CASE WHEN ("b" <> 0) THEN {QUOTIENT} ELSE NULL END AS "v"',
        ),
        (
            _joined("inner", "\n    where r.flag", "rows.a / rows.b") + READER,
            'CASE WHEN "r"."flag" THEN (CAST("rows"."a" AS bigint) / "rows"."b") ELSE NULL',
        ),
        (
            _joined("left", "\n    where r.flag", "rows.a / r.b") + READER,
            'INNER JOIN "app"."rows" AS "r" ON',
        ),
    ],
)
def test_postgres_files_guard_a_value_behind_a_filter(
    tmp_path: Path, body: str, part: str
) -> None:
    sql = _file(tmp_path, body)
    assert part in sql
    assert sql.count("CASE WHEN") == 1 and "OFFSET" not in sql


@pytest.mark.parametrize(
    ("body", "fenced"),
    [
        (_filtered("flag", "a / b") + "query result:\n    from g\n    select v\n", 0),
        (_filtered("flag", "a / b if b != 0 else None") + READER, 0),
        (
            "query result:\n    from rows\n    where a / b > 5 and a / b < 9\n    select id\n",
            0,
        ),
        # A filter over another relation, and a set, whose operands have no common name.
        (_filtered("any(m.id == rows.id for m in more)", "a / b") + READER, 1),
        (
            _filtered("flag", "a / b")
            + "query o:\n    from more\n    select id, flag, v = b\n"
            + "query h:\n    union all g, o\n"
            + READER.replace("from g", "from h"),
            1,
        ),
        # The relation of the filter sorts by the value itself, which no OFFSET can keep apart.
        (
            "query result:\n    from rows\n"
            "    where any(m.id == rows.id for m in more)\n    select id, v = a * 2\n"
            "    order by v\n",
            0,
        ),
    ],
)
def test_postgres_files_fence_only_what_no_test_tells(
    tmp_path: Path, body: str, fenced: int
) -> None:
    sql = _file(tmp_path, body)
    assert sql.count("\nOFFSET 0\n") == fenced
    assert sql.count("CASE WHEN") == ("else None" in body)
    assert sql.count("EXISTS (") == body.count("any(")


def _tested(rest: str) -> str:
    """`g` over the rows of `rows` with one in `good`, a filtered table, and a JOIN after the test."""
    return (
        "query good:\n    from more\n    where b != 0\n    select id, b\n"
        "query g:\n    let r = more\n    from rows\n"
        f"    where any(m.id == rows.id and 100 / m.b > 1 for m in good)\n{rest}"
    )


LOST = (
    "query result:\n    let j = g\n    from more\n    left join j on j.id == more.id\n"
    "    where coalesce(100 / j.b, 7) > 0\n    select id = more.id\n"
)


@pytest.mark.parametrize(
    ("target", "body"),
    [
        # A condition that computes with aggregates, with columns and with a group key.
        (
            "postgres",
            _tested("    left join r on r.id == rows.id\n    group by r.b\n")
            + "    select id = r.b, v = sum(rows.a), n = count()\n    having v / n > 20\n"
            + READER,
        ),
        (
            "postgres",
            _tested("    inner join r on r.id == rows.id\n")
            + "    select id = rows.id, rows.a, r.b\n"
            + READER.replace("v > 5", "a / b > 5"),
        ),
        (
            "postgres",
            _tested("    left join r on r.id == rows.id\n    group by r.b\n")
            + "    select id = r.b, v = 100 / r.b, n = count()\n"
            + READER,
        ),
        # A guard that asks whether the row of `g` is there.
        *(
            (
                target,
                _tested("    right join r on r.id == rows.id\n")
                + "    where coalesce(rows.b, 1) != 0\n"
                + "    select id = nullif(rows.id, 4), b = rows.b\n"
                + LOST,
            )
            for target in ("postgres", "mysql")
        ),
    ],
)
def test_files_read_the_row_of_an_any_in_its_exists_alone(
    tmp_path: Path, target: str, body: str
) -> None:
    head = HEAD.replace("postgres.table", f"{target}.table")
    run = cli_public.emit_sql(tmp_path, head + body, target)
    assert run.code == 0, run.err
    lines = [line for line in run.text.splitlines() if "_pietto_any_1" in line]
    assert lines and all("EXISTS (" in line for line in lines), run.text
    # There the test of `good` still guards what computes with its row.
    guard = 'CASE WHEN "_pietto_any_1"."__pietto_kept" THEN'
    assert (guard in lines[-1]) is (target == "postgres")


@pytest.mark.parametrize("value", ["sum(a) * 2", "sum(a) / sum(b)"])
def test_postgres_files_sort_the_row_of_a_total_without_a_guard(
    tmp_path: Path, value: str
) -> None:
    """A guard would read a field of the rows beside the aggregates."""
    body = f"    where flag\n    select v = {value}\n    order by v\n"
    sql = _file(tmp_path, f"query result:\n    from rows\n{body}")
    assert "ORDER BY" in sql and "CASE WHEN" not in sql
    # The rows of a JOIN keep theirs.
    body = _joined("inner", "\n    where r.flag", "rows.a * 2").replace("g:", "result:")
    sql = _file(tmp_path, f"{body}    order by v, rows.id\n")
    assert 'CASE WHEN "r"."flag" THEN' in sql.partition("ORDER BY")[2]


def test_postgres_files_ask_each_relation_whose_row_a_join_leaves_out(
    tmp_path: Path,
) -> None:
    """The test of the first `on` reads both `x` and `rows`, which the two RIGHT JOINs leave out."""
    sql = _file(
        tmp_path,
        "query m:\n    from more\n    select k = abs(a)\n"
        "query g:\n    let x = m\n    from rows\n"
        "    inner join x on x.k == rows.a and nullif(x.k, rows.b) != 3\n"
        "    let r = more\n    right join r on r.id == rows.id\n"
        "    let s = more\n    right join s on s.id == r.id\n"
        "    select id = s.id, v = x.k\n" + READER,
    )
    assert '("rows"."id" IS NULL) OR (("x"."__pietto_row" IS NULL) OR' in sql, sql
    assert sql.count(' AS "__pietto_row"') == 1


def test_files_tell_a_missing_row_by_a_field_and_no_output(tmp_path: Path) -> None:
    """`place` is a window, which no WHERE can read."""
    head = HEAD.replace("    b: Int\n", "    b: Int | None\n")
    body = (
        "query result:\n    let r = more\n    from rows\n"
        "    right join r on r.id == rows.id and rows.b > 1\n"
        "    where 100 / rows.b > 15 or r.id == 4\n"
        "    select r.id, rows.b, place = rank() window(order by r.id)\n"
        "    order by place\n"
    )
    run = cli_public.emit_sql(tmp_path, head + body, "postgres")
    assert run.code == 0, run.err
    where = run.text.partition("\nWHERE ")[2].partition("\nORDER BY")[0]
    assert '"place"' not in where
    assert 'CASE WHEN (("rows"."id" IS NULL) OR ("rows"."b" > 1)) THEN' in where, where

    # MySQL computes the windows of a QUALIFY in a SELECT of its own, which has no `place`.
    body = (
        "query g:\n    let r = more\n    from rows\n    left join r on r.id == rows.a\n"
        "    let s = more\n    left join s on r.b == s.id\n    select c = r.a\n"
        "query result:\n    let j = g\n    from g\n    right join j on g.c == j.c\n"
        "    where j.c >= 100 / g.c\n"
        "    select place = row_number() window(order by j.c desc, g.c)\n"
        "    qualify j.c != 0\n    order by place\n"
    )
    head = head.replace("postgres.table", "mysql.table")
    run = cli_public.emit_sql(tmp_path, head + body, "mysql")
    assert run.code == 0, run.err
    assert "`place` IS" not in run.text, run.text


@pytest.mark.parametrize("kind", ["Date", "Timestamp"])
def test_postgres_files_filter_before_the_first_week(tmp_path: Path, kind: str) -> None:
    """The week of 1000-01-01 starts outside the calendar."""
    head = HEAD.replace("    a: Int", f"    a: {kind}")
    body = _filtered("flag", 'date_trunc("week", a)') + READER.replace(
        "v > 5", "year(v) > 1000"
    )
    run = cli_public.emit_sql(tmp_path, head + body, "postgres")
    assert run.code == 0, run.err
    assert 'CASE WHEN "flag" THEN' in run.text.rpartition("-- result\n")[2]


DUCK_FIELDS = (
    *((name, "Int", False) for name in ("id", "a", "b")),
    ("day", "Date", False),
)
DUCK_HEAD = (
    "shape Row:\n    row_key = unique(id)\n    id: Int\n    a: Int\n    b: Int\n"
    "    day: Date\n"
    'source rows: Row = duckdb.arrow("rows")\nsource more: Row = duckdb.arrow("more")\n'
)
GOOD = "query good:\n    from more\n    where b != 0\n    select id\n"
RATIO = "query g:\n    from rows\n    select id, a, b, day, v = a / b\n"
DEAR = "abs(b) + abs(b) > 0"


def _duckdb(tmp_path: Path, body: str) -> tuple[str, Any]:
    """How many rows `_duckdb_rows` gives, or the failure's detail."""
    emission, rows = _duckdb_rows(tmp_path, body)
    return emission, len(rows) if isinstance(rows, list) else rows


def _duckdb_rows(tmp_path: Path, body: str) -> tuple[str, Any]:
    """The rows of `result` over 300 rows of which each tenth has `b` 0, or the failure's detail."""
    pa = pytest.importorskip("pyarrow")
    pytest.importorskip("duckdb")
    contract = duckdb_public.contract(
        *(duckdb_public.source_entry(name, DUCK_FIELDS) for name in ("rows", "more"))
    )
    duckdb_public.write(tmp_path / "p", body, contract, DUCK_HEAD)
    query = execution.compile_query(
        tmp_path / "p",
        module="main.pietto",
        kind="query",
        name="result",
        dialect="duckdb",
        emission_contract="contract.json",
    )
    columns = {
        "id": range(1, 301),
        "a": [60] * 300,
        "b": [i % 10 for i in range(1, 301)],
    }
    ints = {
        name: pa.array(list(column), pa.int64()) for name, column in columns.items()
    }
    table = pa.table({**ints, "day": pa.array([date(2026, 1, 1)] * 300, pa.date32())})
    assert query.emission is not None
    emission = json.loads(query.emission)["sql"]
    names = ("rows", "more")[: 1 + ("pietto_arrow_1" in emission)]
    try:
        with execution.execute(
            query,
            route="duckdb_arrow",
            access=tuple(execution.DuckDBArrowInput(name, table) for name in names),
            premise=None,
            parameters=None,
        ) as result:
            batches = [pa.record_batch(batch) for batch in result]
    except execution.AttemptFailed as failure:
        return emission, failure.failure.detail
    return emission, [tuple(row.values()) for b in batches for row in b.to_pylist()]


def test_duckdb_orders_nested_predicates_once_per_level(tmp_path: Path) -> None:
    """Each ANY guards its own quotient. Probing all inner predicates twice per
    level would require over 67 million visits to the innermost test."""
    depth = 26
    test = f"m{depth}.id > 0"
    for i in range(depth, 0, -1):
        if i < depth:
            test += f" and 100 / m{i}.id > 0"
        test = f"any({test} for m{i} in more)"
    contract = duckdb_public.contract(
        *(duckdb_public.source_entry(name, DUCK_FIELDS) for name in ("rows", "more"))
    )
    body = f"query result:\n    from rows\n    where {test}\n    select id\n"
    root = duckdb_public.write(tmp_path / "p", body, contract, DUCK_HEAD)
    query = execution.compile_query(
        root,
        module="main.pietto",
        kind="query",
        name="result",
        dialect="duckdb",
        emission_contract="contract.json",
    )
    assert query.emission is not None
    sql = json.loads(query.emission)["sql"]
    assert sql.count("EXISTS (") == depth
    assert sql.count("CASE WHEN") == depth - 1


@pytest.mark.parametrize("where", ["id in good", DEAR])
@pytest.mark.parametrize(
    "reader",
    [
        "from g\n    where v > 0\n    select id, v",
        "from more\n    where any(o.id == more.id and o.v > 0 for o in g)\n    select id",
    ],
)
def test_duckdb_filters_a_let_before_a_reader_tests_it(
    tmp_path: Path, where: str, reader: str
) -> None:
    body = (
        f"{GOOD}query g:\n    from rows\n    let v = a / b\n    where {where}\n    select id, v\n"
        f"query result:\n    {reader}\n"
    )
    assert _duckdb(tmp_path, body)[1] == 270


@pytest.mark.parametrize(
    "value", ["100 / (1 if 1 <= b else 0)", "Decimal(a if b == 0 else 1, 1, 0)"]
)
def test_duckdb_filters_a_compound_value(tmp_path: Path, value: str) -> None:
    body = (
        GOOD
        + RATIO.replace("a / b", value)
        + ("query result:\n    from g\n    where id in good\n    select id, v\n")
    )
    assert _duckdb(tmp_path, body)[1] == 270


@pytest.mark.parametrize(
    ("where", "rows"),
    [
        ("same_value(b, 1)", 30),
        ("b > 0 and any(o.id == 1 for o in more)", 270),
        ("same_value(b, 1) and x == minutes(6)", 0),
    ],
)
def test_duckdb_filters_two_lets_without_rereading_a_discarded_column(
    tmp_path: Path, where: str, rows: int
) -> None:
    body = (
        "query result:\n    from rows\n    let x = minutes(7)\n    let y = days(1)\n"
        f"    where {where}\n    select x, y\n"
    )
    assert _duckdb(tmp_path, body)[1] == rows


def test_duckdb_keeps_the_remaining_tests_after_a_partial_filter(
    tmp_path: Path,
) -> None:
    body = (
        "query result:\n    from rows\n    let x = a / b\n    let y = 100 / b\n"
        "    where b > 0 and same_value(a, 60) and y > 20\n    select x, y\n"
    )
    sql, rows = _duckdb(tmp_path, body)
    assert rows == 120  # b is 1, 2, 3 or 4.
    assert sql.count(" > CAST(0 AS BIGINT)") == 1


def test_duckdb_a_filter_on_one_join_input_still_guards_the_other(
    tmp_path: Path,
) -> None:
    body = (
        "query g:\n    from rows\n    select id, v = a / b\n"
        "query h:\n    from more\n    select id, w = a / b\n"
        "query result:\n    from g\n    inner join h on g.id == h.id\n"
        "    where not any(o.id > 0 for o in more)\n    select g.v, h.w\n"
    )
    assert _duckdb(tmp_path, body)[1] == 0


@pytest.mark.parametrize(
    "body",
    [
        # The filter can fail itself, or reads another relation, here one with a stage of its own.
        *(
            f"{GOOD}{RATIO}query result:\n    from g\n    where {where}\n    select id, v\n"
            for where in (
                DEAR,
                "id in good",
                "any(m.id == g.id and m.b != 0 for m in more)",
                f"id in good and {DEAR}",
            )
        ),
        *(
            f"{GOOD}query result:\n    from rows\n    let v = a / b\n    where {where}\n"
            "    select id, v\n"
            for where in (DEAR, "id in good")
        ),
        # Two relations later, and after JOINs that keep the rows of `g`.
        f"{GOOD}{RATIO}query h:\n    from g\n    where id > 0\n    select id, v\n"
        "query result:\n    from h\n    where id in good\n    select id, v\n",
        *(
            f"{GOOD}{RATIO}query result:\n    from g\n    {kind} join more on more.id == g.id\n"
            "    where g.id in good\n    select g.id, g.v\n"
            for kind in ("inner", "left")
        ),
        # DuckDB takes no condition below an asof JOIN.
        f"{RATIO}query result:\n    from g\n"
        "    asof left join more on more.id == g.id and more.day <= g.day\n"
        "    where g.b != 0\n    select g.id, g.v\n",
        # In one condition, after a test that reads another relation.
        f"{GOOD}query result:\n    from rows\n    where id in good and a / b > 5\n"
        "    select id\n",
        # A test of the value itself has a TRY for the rows that the one before it removes.
        f"{GOOD}{RATIO}query result:\n    from g\n    where id in good and v * v > 5\n"
        "    select id, v\n",
    ],
)
def test_duckdb_computes_no_value_for_a_row_that_a_later_filter_removes(
    tmp_path: Path, body: str
) -> None:
    assert _duckdb(tmp_path, body)[1] == 270


@pytest.mark.parametrize(
    ("body", "form"),
    [
        # The filter stands before the value alone.
        (
            f"{GOOD}{RATIO}query result:\n    from g\n    where id in good\n    select id, v\n",
            {" IN (": 1, "held": 0, "TRY(": 0},
        ),
        (
            f"{RATIO}query result:\n    from g\n    where {DEAR}\n    select id, v\n",
            {" > CAST(0 AS BIGINT)": 1, "held": 0, "TRY(": 0},
        ),
        # DuckDB takes a condition on the value down to a filter that can fail, and tests it first.
        (
            f"query g:\n    from rows\n    let v = a / b\n    where {DEAR}\n    select id, v\n"
            "query h:\n    from g\n    inner join more on more.id == g.id\n    select g.id, g.v\n"
            "query result:\n    from h\n    where v > 1 or v is None\n    select id, v\n",
            {'CASE WHEN "held': 1, "TRY(": 1},
        ),
        # A row that a JOIN leaves out must not fail the filter.
        (
            f"{RATIO}query result:\n    from g\n    inner join more on more.id == g.id\n"
            f"    where {DEAR.replace('b', 'g.b').replace('ag.bs', 'abs')}\n"
            "    select g.id, g.v\n",
            {'CASE WHEN "held': 1, "TRY(": 1},
        ),
    ],
)
def test_duckdb_moves_a_later_filter_or_asks_it_before_the_value(
    tmp_path: Path, body: str, form: dict[str, int]
) -> None:
    emission, rows = _duckdb(tmp_path, body)
    assert rows == 270
    assert {part: emission.count(part) for part in form} == form


@pytest.mark.parametrize("where", ["b != 0 and a > 0", "b is not None and b > 0", None])
def test_duckdb_statements_that_need_no_held_filter_have_none(
    tmp_path: Path, where: str | None
) -> None:
    end = f"    where {where}\n" if where else ""
    emission, _ = _duckdb(
        tmp_path, f"{RATIO}query result:\n    from g\n{end}    select id, v\n"
    )
    assert "held" not in emission


@pytest.mark.parametrize("where", ["id in good", f"id in good and {DEAR} or id == 10"])
def test_duckdb_still_fails_for_a_row_that_the_filter_keeps(
    tmp_path: Path, where: str
) -> None:
    good = GOOD.replace("b != 0", "id > 0")
    body = (
        f"{good}{RATIO}query result:\n    from g\n    where {where}\n    select id, v\n"
    )
    assert _duckdb(tmp_path, body)[1] == "int_division_by_zero"


# No divisor is 0 here, which the compiler does not know.
SAFE = RATIO.replace("a / b", "a / (b + 1)")


@pytest.mark.parametrize(
    ("body", "answer"),
    [
        # Without the value of the row that fails the test, a condition on it removes the row.
        (
            "query result:\n    from g\n    inner join more on more.id == g.v\n"
            "    where 100 / g.b > 5\n    select g.id, g.v\n",
            "int_division_by_zero",
        ),
        (
            "query h:\n    from g\n    where v > 3\n    select id, b, v\n"
            "query result:\n    from h\n    where 100 / b > 5\n    select id, v\n",
            "int_division_by_zero",
        ),
        # And where the value removes the row, no later test fails for it.
        (
            "query h:\n    from g\n    where not any(m.id == g.v for m in more)\n"
            "    select id, b, v\n"
            "query result:\n    from h\n    where 100 / b > 5\n    select id, v\n",
            [],
        ),
    ],
)
def test_duckdb_a_row_whose_test_fails_has_its_value(
    tmp_path: Path, body: str, answer: Any
) -> None:
    sql, rows = _duckdb_rows(tmp_path, SAFE + body)
    assert rows == answer
    assert sql.count('CASE WHEN "held') == sql.count("coalesce(TRY(") == 1


def test_duckdb_a_failing_test_withholds_a_value_that_no_condition_reads(
    tmp_path: Path,
) -> None:
    """The JOIN leaves the row out, for which the test and the value both fail."""
    body = (
        f"{GOOD}{RATIO}query result:\n    from g\n    inner join good on good.id == g.id\n"
        "    where 100 / g.b > 5\n    select g.id, g.v\n"
    )
    sql, rows = _duckdb(tmp_path, body)
    assert rows == 270
    assert sql.count("(TRY(") == 1 and "coalesce(TRY(" not in sql


@pytest.mark.parametrize("first", ["abs(b) > 0", "b * b > 0", "id % 10 > 0", "b != 0"])
@pytest.mark.parametrize("second", ["100 / b in (33, 20)", "100 / b == 33 or b == 5"])
@pytest.mark.parametrize(
    "tests",
    [
        "query result:\n    from g\n    where {} and {}\n    select id, v\n",
        "query h:\n    from g\n    where {}\n    select id, b, v\n"
        "query result:\n    from h\n    where {}\n    select id, v\n",
    ],
)
def test_duckdb_runs_no_later_test_for_a_row_that_an_earlier_one_removes(
    tmp_path: Path, first: str, second: str, tests: str
) -> None:
    """In one WHERE DuckDB runs a test that compares with a constant after the others."""
    body = SAFE + tests.format(first, second)
    assert _duckdb(tmp_path / "removed", body)[1] == 60
    body = SAFE + tests.format("abs(b) >= 0", second)
    assert _duckdb(tmp_path / "kept", body)[1] == "int_division_by_zero"


@pytest.mark.parametrize("first", ["abs(b) > 0", "b * b > 0", "id % 10 > 0", "b != 0"])
@pytest.mark.parametrize(
    "tests",
    [
        "query result:\n    from g\n    where {0} and {1}\n    select id, v\n",
        "query result:\n    from g\n    where {0} and 100 / b > 1 and {1}\n    select id, v\n",
        "query result:\n    from g\n    where {0} and {1} and 100 / b > 1\n    select id, v\n",
        "query k:\n    from g\n    where {0}\n    select id, b, v\n"
        "query g2:\n    from k\n    where 100 / b > 1\n    select id, b, v\n"
        "query result:\n    from g2\n    where {2}\n    select id, v\n",
    ],
)
def test_duckdb_looks_up_no_row_that_an_earlier_test_removes(
    tmp_path: Path, first: str, tests: str
) -> None:
    """DuckDB joins the relation that a test reads before it asks a CASE. The test fails here only for
    what a row with a `b` of 0 finds."""
    found = [
        f"any(m.id == {row}.id and 100 / m.b > 20 for m in more)" for row in ("g", "g2")
    ]
    body = SAFE + tests.format(first, *found)
    assert _duckdb(tmp_path / "removed", body)[1] == 120
    body = SAFE + tests.format("abs(b) >= 0", *found)
    assert _duckdb(tmp_path / "kept", body)[1] == "int_division_by_zero"


@pytest.mark.parametrize(
    ("test", "count"),
    [
        ("b in (0, 100 / b)", 30),
        ("b not in (0, 100 / b)", 270),
        ("not (b in (0, 100 / b))", 270),
        ("(b in (3, 0, 100 / b, 7 % b) or b > 8)", 90),
        ("b in (None, 0, 100 / b)", 30),
    ],
)
@pytest.mark.parametrize(
    "tests",
    [
        "query result:\n    from g\n    where a > 0 and {}\n    select id, v\n",
        "query result:\n    from g\n    where {} and 100 / (b + 1) > 5\n    select id, v\n",
        "query h:\n    from g\n    where abs(a) > 0\n    select id, b, v\n"
        "query result:\n    from h\n    where {}\n    select id, v\n",
        "query h:\n    from g\n    where v > 5\n    select id, b, v\n"
        "query result:\n    from h\n    where {}\n    select id, v\n",
    ],
)
def test_duckdb_an_in_computes_no_option_behind_one_that_holds_the_value(
    tmp_path: Path, tests: str, test: str, count: int
) -> None:
    """In a CASE or a SELECT DuckDB computes them all."""
    _, rows = _duckdb_rows(tmp_path / "held", SAFE + tests.format(test))
    assert len(rows) == count and all(v == 60 // (i % 10 + 1) for i, v in rows)
    # One before it is computed.
    body = SAFE + tests.format(test.replace("0, 100 / b", "100 / b, 0"))
    assert _duckdb(tmp_path / "before", body)[1] == "int_division_by_zero"


def test_duckdb_a_row_that_an_in_keeps_has_its_value(tmp_path: Path) -> None:
    """The stage before the JOIN asks the test too, and holds the value of a row that passes it."""
    body = (
        f"{SAFE}query result:\n    from g\n    inner join more on more.id == g.id\n"
        "    where g.b in (0, 100 / g.b)\n    select n = count(), s = sum(g.v)\n"
    )
    sql, rows = _duckdb_rows(tmp_path, body)
    assert rows == [(30, 1800)]
    assert "(TRY(CASE WHEN (" in sql


@pytest.mark.parametrize(
    "where",
    [
        "from g\n    where abs(b) > 0 and b in (3, -4, id, 7 % 4)",
        "from g\n    where abs(b) > 0 and b not in (0, id)",
        # DuckDB takes these for an `or`.
        "from g\n    where b in (0, 100 / b)",
        "from g\n    where b in (0, 100 / b) and b < 5",
    ],
)
def test_duckdb_an_in_is_one_test_where_none_of_its_options_comes_too_early(
    tmp_path: Path, where: str
) -> None:
    sql, rows = _duckdb(
        tmp_path, f"{SAFE}query result:\n    {where}\n    select id, v\n"
    )
    assert rows > 0 and " THEN TRUE" not in sql and " THEN FALSE" not in sql


# `f` has 28 digits before the point where `b` is 0: with 12 decimal places it has more than 38.
WIDE = (
    "query wide:\n    from rows\n"
    "    let d = 4999999999999999999999999999.9999999999 if b == 0 else Decimal(b, 38, 10)\n"
    "    select id, a, b, x = Decimal(b, 38, 20), f = None if id == 1 else d\n"
    "query g:\n    from wide\n    select id, b, f, x, v = a / (b + 1)\n"
)


@pytest.mark.parametrize(
    ("test", "rows"),
    [
        ("g.f + 0.00000000001 > 5", 150),
        ("g.f - 0.00000000001 > 5", 120),
        ("round(g.f, 12) > 5", 120),
        ("max(g.f, g.x) > 5", 120),
        ("coalesce(g.f, g.x) > 5", 120),
    ],
)
@pytest.mark.parametrize("where", [" and ", "\n    where "])
def test_duckdb_a_test_past_38_digits_fails_for_no_row_that_a_join_leaves_out(
    tmp_path: Path, test: str, rows: int, where: str
) -> None:
    body = (
        f"{GOOD}{WIDE}query result:\n    from g\n    inner join good on good.id == g.id"
        f"{where}{test}\n    select g.id, g.v\n"
    )
    assert _duckdb(tmp_path, body)[1] == rows
    kept = body.replace("b != 0", "b >= 0")
    assert _duckdb(tmp_path / "kept", kept)[1] == "decimal_overflow"


@pytest.mark.parametrize(
    "g",
    [
        *(
            f"{WIDE}query h:\n    from g\n    select id, b, w = {value}\n"
            for value in ("f + 0.00000000001", "f - 0.00000000001", "round(f, 12)")
        ),
        # A pattern that DuckDB cannot read, and a list whose total leaves the range of an Int.
        'query h:\n    from rows\n    select id, b, w = matches("1", "(" if b == 0 else "1")\n',
        'query h:\n    from rows\n    select id, b, w = "1" like ("!" if b == 0 else "1")\n',
        "query lists:\n    let kids:\n        capture rows\n        from more\n"
        "        where more.a == rows.a and rows.b == 0\n"
        "        select id, n = 9223372036854775807\n        order by id\n        limit 2\n"
        "    from rows\n    select id, b, xs = collect kids\n"
        "query h:\n    from lists\n    select id, b, w = sum(k.n for k in lists.xs)\n",
    ],
)
def test_duckdb_computes_nothing_past_its_range_for_a_removed_row(
    tmp_path: Path, g: str
) -> None:
    body = f"{g}query result:\n    from h\n    where b * b {{}} 0\n    select id, w\n"
    assert _duckdb(tmp_path / "removed", body.format(">"))[1] == 270
    assert _duckdb(tmp_path / "kept", body.format(">="))[1] != 300


def test_duckdb_tries_no_pattern_that_it_cannot_read(tmp_path: Path) -> None:
    """No TRY catches the failure of a LIKE. The JOIN leaves out the rows that would fail."""
    body = (
        f"{GOOD}{SAFE}query result:\n    from g\n    inner join good on good.id == g.id\n"
        '    where "1" like ("!" if g.b == 0 else "1")\n    select g.id, g.v\n'
    )
    assert _duckdb(tmp_path, body)[1] == 270


@pytest.mark.parametrize(
    ("value", "held"),
    [
        ("len(lists.xs)", False),
        ("sum(1 for k in lists.xs if k.n > 4)", False),
        ("sum(k.n for k in lists.xs)", True),
    ],
)
def test_duckdb_a_count_of_a_list_waits_for_no_filter(
    tmp_path: Path, value: str, held: bool
) -> None:
    body = (
        "query lists:\n    let kids:\n        capture rows\n        from more\n"
        "        where more.id == rows.id\n        select id, n = b\n        order by id\n"
        "    from rows\n    select id, b, xs = collect kids\n"
        f"query h:\n    from lists\n    select id, b, w = {value}\n"
        "query result:\n    from h\n    where b * b > 0\n    select id, w\n"
    )
    sql, rows = _duckdb(tmp_path, body)
    assert rows == 270
    assert ('"h' in sql) is held


@pytest.mark.parametrize("operands", ["g, o", "o, g"])
@pytest.mark.parametrize(
    "selection",
    [
        "id",
        "id, v",
        "n = count()",
        "n = count(), present = count(v), total = sum(v), mean = avg(v)",
    ],
)
def test_postgres_set_filter_reads_only_the_key(
    tmp_path: Path, operands: str, selection: str
) -> None:
    body = (
        "query g:\n    from rows\n    select id, v = a / b\n"
        "query o:\n    from more\n    select id, v = b\n"
        f"query h:\n    union all {operands}\n"
        "query result:\n    from h\n    where id > 10\n"
        f"    select {selection}\n"
    )
    sql = _file(tmp_path, body)
    assert 'CAST("a" AS bigint) / "b" AS "v"' in sql and 'WHERE "id" > 10' in sql
    assert "OFFSET" not in sql


@pytest.mark.parametrize(
    "prior",
    ["(100 / id) not in ()", "(100 / id > 2 or True)", "(True or 100 / id > 2)"],
)
@pytest.mark.parametrize("mode", ["project", "file"])
def test_postgres_a_skipped_quotient_still_needs_its_guard(
    tmp_path: Path, prior: str, mode: str
) -> None:
    body = (
        "query result:\n    from rows\n"
        f"    where {prior} and abs(id) + abs(id) + abs(id) > 0 and 100 / id > 5\n"
        "    select id\n"
    )
    if mode == "project":
        item = probe.parameterized_fixture("postgres", body)
        _, data = probe.compile_case(tmp_path, item["source"], item["contract"])
        document = json.loads(data)
        assert document["status"] == "VERIFIED"
        sql = document["sql"]
    else:
        sql = _file(tmp_path, body)
    # Earlier conjuncts may have guards of their own.
    guard, then, quotient = sql.upper().rpartition(" THEN ")
    assert then and "/" in quotient
    assert "ABS(" in guard.partition("CASE WHEN")[2]


def test_postgres_set_filter_follows_the_producer(tmp_path: Path) -> None:
    body = (
        "query g:\n    from rows\n    where flag\n    select id, v = a / b\n"
        "query o:\n    from more\n    select id, v = b\n"
        "query h:\n    union all g, o\n"
        "query copy:\n    from h\n    select id, old = v\n"
        "query result:\n    from copy\n    inner join o on o.id == copy.id\n"
        "    where o.v > 0\n    select id = copy.id, v = copy.old\n"
    )
    assert "OFFSET" not in _file(tmp_path, body)
    tested = body.replace("where o.v", "where copy.old")
    (tmp_path / "read").mkdir()
    sql = _file(tmp_path / "read", tested)
    assert 'CASE WHEN "flag"' in sql or "OFFSET 0" in sql


@pytest.mark.parametrize("prior", ["v not in ()", "(v > 2 or True)", "(True or v > 2)"])
@pytest.mark.parametrize("mode", ["file", "project"])
def test_postgres_an_optional_set_column_keeps_its_later_guard(
    tmp_path: Path, prior: str, mode: str
) -> None:
    body = (
        "query g:\n    from rows\n    where id >= 0\n    select id, v = 100 / id\n"
        "query o:\n    from rows\n    select id, v = id\n"
        "query h:\n    union all g, o\nquery result:\n    from h\n"
        f"    where {prior} and abs(id) + abs(id) + abs(id) > 0 and v > 2\n"
        "    select id\n"
    )
    sql = _file(tmp_path, body) if mode == "file" else _project(tmp_path, body)[0]
    assert "OFFSET" not in sql
    # The test of v itself must stay behind the exclusion, even if the
    # quotient in the first operand already has a guard of its own.
    test = sql.upper().rsplit("WHERE ", 1)[1]
    guard, then, last = test.rpartition(" THEN ")
    assert then and "ABS(" in guard.partition("CASE WHEN")[2]
    if mode == "file":
        assert last.startswith('"V" ELSE NULL END) > 2')
    else:
        assert re.match(r"S\d+\.C1 END > 2", last)


@pytest.mark.parametrize("op", ["union all", "union distinct", "intersect all"])
def test_postgres_files_keep_a_filter_before_division_after_the_set(
    tmp_path: Path, op: str
) -> None:
    body = (
        "query g:\n    from rows\n    where abs(b) + abs(b) + abs(b) > 0\n"
        "    select id, a, b\nquery o:\n    from more\n    select id, a, b\n"
        f"query h:\n    {op} g, o\nquery j:\n    from h\n    select id, a, d = b\n"
        "query result:\n    from j\n    where a / d > 2\n    select id\n"
    )
    sql = _file(tmp_path, body)
    assert sql.index("OFFSET 0") < sql.index(' / "d"')


def test_postgres_a_group_filter_before_a_subquery_comparison(tmp_path: Path) -> None:
    body = (
        "query g:\n    from rows\n    group by id\n"
        "    select id, v = 100 / id, n = count()\n    having id != 0\n"
        "query result:\n    from rows\n    where not any(o.v == rows.id for o in g)\n"
        "    select id\n"
    )
    sql, roles = _project(tmp_path, body)
    assert roles.count("every_row") == 1
    assert sql.index("GROUP BY") < sql.index("OFFSET 0") < sql.index("100 /")
    assert "CASE WHEN" not in sql and "NOT EXISTS" in sql


@pytest.mark.parametrize("where", ["g.v > 0", "more.id > 0 and g.v > 0"])
def test_postgres_file_a_join_on_carried_keys_before_a_quotient_test(
    tmp_path: Path, where: str
) -> None:
    body = (
        "query g:\n    from rows\n"
        "    where any(m.id == rows.id and rows.b != 0 for m in more)\n"
        "    select id, v = a / b\nquery result:\n    from more\n"
        f"    left join g on g.id == more.id\n    where {where}\n    select more.id, g.v\n"
    )
    sql = _file(tmp_path, body)
    assert sql.count("OFFSET 0") == sql.count("EXISTS (") == 1
    assert (sql.index("INNER JOIN") < sql.index("OFFSET 0")) == (where == "g.v > 0")


def test_postgres_a_group_filter_does_not_guard_the_other_join_input(
    tmp_path: Path,
) -> None:
    body = (
        "query g:\n    from rows\n    where flag\n    group by id\n"
        "    select id, n = count()\nquery result:\n    from rows\n"
        "    inner join g on rows.id == g.id\n    where rows.id * 2 > g.n\n"
        "    select rows.id\n"
    )
    sql, _ = _project(tmp_path, body)
    assert "GROUP BY" in sql and "kept" not in sql


def test_duckdb_a_fitting_decimal_product_needs_no_held_filter(tmp_path: Path) -> None:
    body = (
        "query g:\n    from rows\n    let v = Decimal(1, 2, 0) * Decimal(2, 2, 0)\n"
        "    select id, b, v\nquery result:\n    from g\n"
        "    where coalesce(b, 0) > 0\n    select id, v\n"
    )
    sql, rows = _duckdb(tmp_path, body)
    assert rows == 270
    assert " * " in sql and "held" not in sql and '"h0"' not in sql


_FILTERED_APPEND = (
    "query g:\n    from rows\n    where abs(b) + abs(b) + abs(b) > 0\n"
    "    select id, a, b, extra = 100 / (id - 11)\n"
    "query o:\n    from more\n    select id, a, b, extra = b\n"
    "query h:\n    union all g, o\n"
)


@pytest.mark.parametrize(
    ("reader", "test"),
    [
        pytest.param("", "a / b > 2", id="direct"),
        pytest.param(
            "query copy:\n    from h\n    select id, a, b, extra\n",
            "a / b > 2",
            id="forwarded",
        ),
        pytest.param(
            "query first:\n    from h\n    select saved = extra, b, id, a\n"
            "query copy:\n    from first\n    select id, a, spare = saved, b\n",
            "a / b > 2",
            id="renamed",
        ),
        pytest.param(
            "query copy:\n    from h\n    select extra, id, a, b\n    order by id\n",
            "a / b > 2",
            id="ordered",
        ),
        pytest.param("", "extra not in () and a / b > 2", id="empty-not-in"),
        pytest.param("", "not (extra in ()) and a / b > 2", id="empty-in"),
    ],
)
def test_postgres_a_fence_does_not_compute_an_unused_append_column(
    tmp_path: Path, reader: str, test: str
) -> None:
    # A row of g with b = 0 must not reach a / b. One with id = 11 and
    # b = 1 must not compute extra just because the set ends in OFFSET.
    source = "copy" if reader else "h"
    result = f"query result:\n    from {source}\n    where {test}\n    select id\n"
    sql = _file(tmp_path, _FILTERED_APPEND + reader + result)
    before, _, append = sql.partition('"h" AS (')
    assert 'AS "extra"' in before
    assert append.index("UNION ALL") < append.index("OFFSET 0") < append.index(QUOTIENT)
    assert all(f'"{name}"' not in append for name in ("extra", "saved", "spare"))


@pytest.mark.parametrize(
    ("selection", "test", "result"),
    [
        pytest.param("id, a, b, saved = extra", "a / b > 2", "id, saved", id="output"),
        pytest.param(
            "id, a, b, saved = extra", "a / b > 2", "n = count(saved)", id="aggregate"
        ),
        pytest.param(
            "id, a, b, saved = extra\n    order by saved", "a / b > 2", "id", id="order"
        ),
        pytest.param(
            "id, a, b, saved = extra",
            "saved not in () and a / b > 2",
            "id, saved",
            id="after-empty",
        ),
    ],
)
def test_postgres_an_append_keeps_a_consumed_column(
    tmp_path: Path, selection: str, test: str, result: str
) -> None:
    body = (
        f"query copy:\n    from h\n    select {selection}\n"
        f"query result:\n    from copy\n    where {test}\n    select {result}\n"
    )
    sql = _file(tmp_path, _FILTERED_APPEND + body)
    append = sql.partition('"h" AS (')[2]
    assert append.count('"extra" AS "extra"') == 2
    assert '"extra" AS "saved"' in append and "OFFSET" not in append


def test_postgres_union_distinct_compares_an_unselected_column(tmp_path: Path) -> None:
    # Equal id, a and b with different extra values must still give two rows.
    body = _FILTERED_APPEND.replace("union all", "union distinct")
    body += "query result:\n    from h\n    where a / b > 2\n    select id\n"
    sql = _file(tmp_path, body)
    append = sql.partition('"h" AS (')[2]
    assert "UNION DISTINCT" in append
    assert append.count('"extra" AS "extra"') == 2


@pytest.mark.parametrize("mode", ["file", "project"])
def test_postgres_constant_alternatives_are_not_copied_into_guards(
    tmp_path: Path, mode: str
) -> None:
    # Each OR admits every row. Copying it into each following guard can
    # exceed the project's artifact size limit before reaching the real test.
    n = 128
    tests = " and ".join(f"(100 / id > {i} or True)" for i in range(n))
    body = (
        f"query result:\n    from rows\n    where {tests} and "
        "abs(id) + abs(id) + abs(id) > 0 and 100 / id > 5\n    select id\n"
    )
    sql = _file(tmp_path, body) if mode == "file" else _project(tmp_path, body)[0]
    assert sql.count(" OR ") == n
    assert sql.count("CASE WHEN") == 1
    assert "abs(" in sql.partition("CASE WHEN")[2].partition(" THEN ")[0]


@pytest.mark.parametrize("mode", ["project", "file"])
@pytest.mark.parametrize(
    ("reader", "after"),
    [
        ("    group by g.v\n    select g.v, n = count()\n", True),
        ("    select o = g.id, z = g.v, i = rows.id\n    order by z, o, i\n", True),
        (
            "    where rows.id > 10\n    group by g.v\n    select g.v, n = count()\n",
            False,
        ),
    ],
)
def test_postgres_join_before_a_required_key(
    tmp_path: Path, mode: str, reader: str, after: bool
) -> None:
    """Group and sort keys are needed on every matched row unless a filter can skip them."""
    body = (
        "query g:\n    from rows\n"
        "    where any(m.id == rows.id and rows.id != 0 for m in rows)\n"
        "    select id, v = 100 / id\n"
        "query result:\n    from g\n    inner join rows on rows.id == g.id\n" + reader
    )
    sql = _file(tmp_path, body) if mode == "file" else _project(tmp_path, body)[0]
    assert sql.count("OFFSET 0") == sql.count("EXISTS (") == 1
    assert (sql.index("INNER JOIN") < sql.index("OFFSET 0")) == after


@pytest.mark.parametrize(
    "producer",
    [
        "query g:\n    from rows\n    inner join more on more.id == rows.id\n"
        "    where rows.b >= more.b\n    select rows.id, v = rows.a / rows.b\n",
        "query pairs:\n    from rows\n    inner join more on more.id == rows.id\n"
        "    where rows.b >= more.b\n    select rows.id, rows.a, rows.b\n"
        "query g:\n    from pairs\n    select id, v = a / b\n",
        "query pairs:\n    from rows\n    inner join more on more.id == rows.id\n"
        "    select rows.id, v = rows.a / rows.b, x = rows.b, y = more.b\n"
        "query g:\n    from pairs\n    where x >= y\n    select id, v\n",
    ],
)
@pytest.mark.parametrize("test", ["m.b != 0", "m.b >= 0"])
def test_duckdb_tests_any_after_the_join_and_before_division(
    tmp_path: Path, producer: str, test: str
) -> None:
    body = (
        f"{producer}query result:\n    from g\n"
        f"    where any(m.id == g.id and {test} for m in more)\n    select id, v\n"
    )
    sql, answer = _duckdb(tmp_path, body)
    assert answer == (270 if test == "m.b != 0" else "int_division_by_zero")
    assert sql.count("OFFSET 0") == sql.count("EXISTS (") == 1
    assert sql.index("INNER JOIN") < sql.index("OFFSET 0") < sql.index("EXISTS (")
    assert sql.index("EXISTS (") < sql.index(" // ")


def test_duckdb_a_join_in_the_other_relation_does_not_hold_the_input(
    tmp_path: Path,
) -> None:
    body = (
        "query pairs:\n    from rows\n    inner join more on more.id == rows.id\n"
        "    select more.id, more.b\n"
        f"{RATIO}query result:\n    from g\n"
        "    where any(m.id == g.id and m.b != 0 for m in pairs)\n    select id, v\n"
    )
    sql, answer = _duckdb(tmp_path, body)
    assert answer == 270
    assert "INNER JOIN" in sql and "OFFSET 0" not in sql


@pytest.mark.parametrize("aggregate", ["min(id)", "sum(id)"])
def test_postgres_filter_before_group_keys_read_by_a_quotient(
    tmp_path: Path, aggregate: str
) -> None:
    body = (
        "query keys:\n    from rows\n    where id != 0\n    group by id\n"
        f"    select id, n = {aggregate}\n"
        "query g:\n    from keys\n    select n, v = 100 / id\n"
        "query result:\n    from g\n    where v > 5\n    select n, v\n"
    )
    sql, roles = _project(tmp_path, body)
    if aggregate == "min(id)":
        assert sql.index("GROUP BY") < sql.index("OFFSET 0") < sql.index("100 /")
        assert "kept" not in sql and roles.count("every_row") == 1
    else:
        # An aggregate that can fail may need a later exclusion of a group.
        assert "OFFSET 0" not in sql and "CASE WHEN" in sql


@pytest.mark.parametrize("op", ["%", "/"])
@pytest.mark.parametrize("previous", [False, True])
def test_postgres_file_having_groups_the_filter_before_a_calculation(
    tmp_path: Path, op: str, previous: bool
) -> None:
    source = "    from rows\n    where a > 0\n"
    if previous:
        source = f"query g:\n{source}    select b\nquery result:\n    from g\n"
    else:
        source = f"query result:\n{source}"
    sql = _file(
        tmp_path,
        source + f"    group by b\n    select n = count(), v = 100 {op} b\n"
        "    having v > 1 and v < 50\n",
    )
    group, having = sql.split("GROUP BY")[1].split("HAVING")
    guard = '"__pietto_kept"' if previous else '"a" > 0'
    assert group.count(guard) == 1
    assert guard in having and "CASE WHEN" in having


def test_postgres_file_having_does_not_group_an_earlier_aggregate_test(
    tmp_path: Path,
) -> None:
    sql = _file(
        tmp_path,
        "query result:\n    from rows\n    where b != 0\n    group by b\n"
        "    select n = count(), v = 100 % b\n    having n > 1 and v > 0\n",
    )
    group, having = sql.split("GROUP BY")[1].split("HAVING")
    assert group.strip() == '"b"'
    assert "COUNT(*)" in having and "CASE WHEN" in having


@pytest.mark.parametrize("reader", [False, True])
def test_postgres_file_a_signed_key_does_not_group_its_input(
    tmp_path: Path, reader: bool
) -> None:
    body = "    from rows\n    let k = +a\n    where a > 0\n"
    if reader:
        body = (
            f"query g:\n{body}    group by k, b\n    select n = count(), b\n"
            "query h:\n    from g\n    select n, v = 100 % b\n"
            "query result:\n    from h\n    where v > 0\n    select n, v\n"
        )
    else:
        body = (
            f"query result:\n{body}    group by k\n"
            "    select n = count(), v = 100 % k\n    having v > 1\n"
        )
    sql = _file(tmp_path, body)
    assert '"a" > 0' in sql.split("GROUP BY")[1].split("HAVING")[0]
    assert "CASE WHEN" in sql


@pytest.mark.parametrize("test", ["b != 0", "0 != b", "id > 0"])
def test_postgres_file_a_test_of_a_group_key_needs_no_extra_key(
    tmp_path: Path, test: str
) -> None:
    body = (
        f"query keys:\n    from rows\n    where {test}\n"
        "    group by a, b\n    select a, b, k = min(id)\n"
        "query g:\n    from keys\n    select k, v = a / b\n"
        "query result:\n    from g\n    where v > 0\n    select k, v\n"
    )
    sql = _file(tmp_path, body)
    assert 'CASE WHEN "__pietto_kept" THEN' in sql
    group = sql.partition("GROUP BY")[2].partition("\n)")[0]
    assert ('"id" > 0' in group) == (test == "id > 0")
    assert "<>" not in group


@pytest.mark.parametrize("join", ["inner", "left"])
def test_postgres_join_can_still_filter_grouped_values(
    tmp_path: Path, join: str
) -> None:
    body = (
        "query keys:\n    from rows\n    where id != 0\n    group by id\n"
        "    select id, k = min(id)\n"
        "query g:\n    from keys\n    select k, v = 100 / id\n"
        f"query result:\n    from rows\n    {join} join g on g.k == rows.id\n"
        "    where g.v > 0\n    select rows.id, v = g.v\n"
    )
    sql, roles = _project(tmp_path, body)
    assert "CASE WHEN" in sql and "kept_open" in roles
    assert "OFFSET 0" not in sql and "every_row" not in roles
