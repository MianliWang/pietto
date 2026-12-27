"""A project's groups over the rows that an `any(...)` in `where` keeps, beside a `having` or a
window that needs a query of its own: the rows of each aggregate on DuckDB and SQLite, against
values computed here, and the errors, the warnings and the order proof that the query has without
the test."""

from __future__ import annotations

from collections.abc import Callable
import json
from pathlib import Path
import sqlite3
from typing import Any

import pytest

import _pietto_cli_public as cli
import _pietto_sql_check_project as projects
from pietto.compiler import compile_all_sql

Row = tuple[Any, ...]
FIELDS = {"id": "Int", "g": "Text?", "k": "Int?", "x": "Int?"}
ROWS: tuple[Row, ...] = (
    (1, "a", 1, 10),
    (2, "a", 1, None),
    (3, "a", -2, -7),
    (4, "b", 2, 0),
    (5, "b", None, 5),
    (6, None, 4, 3),
    (7, None, None, None),
    (8, "B", 1, 10),
    (9, "", 0, -3),
)
DECLARATIONS = """\
shape Item:
    id: Int
    g: Text | None
    k: Int | None
    x: Int | None
    item_key = unique(id)
    place_key = unique(k)

source items: Item = {connector}

"""


def _known(rows: list[Row]) -> list[int]:
    return [row[3] for row in rows if row[3] is not None]


# Each aggregate that takes the rows of one input and no JOIN rows, with its value for the rows of
# a group, in the order of `id`.
AGGREGATES: dict[str, tuple[str, Callable[[list[Row]], Any]]] = {
    "some": (
        "sum(o.x for o in group if o.k == 1)",
        lambda rows: sum(_known([row for row in rows if row[2] == 1])),
    ),
    "ones": (
        "sum(1 for o in group if o.x > 0) + 1",
        lambda rows: 1 + sum(value > 0 for value in _known(rows)),
    ),
    "one": ("any(o.x == 10 for o in group)", lambda rows: 10 in _known(rows)),
    "each": (
        "all(o.x is not None for o in group)",
        lambda rows: len(_known(rows)) == len(rows),
    ),
    "most": ("max(x + 1)", lambda rows: max(_known(rows), default=None)),
    "first": ("first(x, order by id)", lambda rows: rows[0][3]),
    "last": ("last(x, order by id)", lambda rows: rows[-1][3]),
    "marks": (
        'string_agg("m", "-", order by id)',
        lambda rows: "-".join("m" for _ in rows),
    ),
}
# What a SQLite project has no form for.
POSTGRES_AND_DUCKDB = {"first", "last", "marks"}
TESTS = {"kept": "any", "left": "not any"}
KEYED = "    group by g\n    select:\n        g\n"
TESTED = "    having n in (1, 3)\n"
STAGES = {
    "tested": (KEYED, TESTED),
    "ranked": (KEYED, "        place = 1 + rank() window(order by g)\n"),
    # All rows are one group.
    "alone": (
        "    select:\n",
        "        place = 1 + rank() window(order by count())\n",
    ),
}


def _queries(target: str) -> dict[str, str]:
    return {
        f"{aggregate}_{test}_{stage}": f"""\
query {aggregate}_{test}_{stage}:
    from items
    let low = id
    where {word}(o.id == items.k for o in items) and low < 9
{groups}        n = count()
        value = {written}
{tail}"""
        for aggregate, (written, _) in AGGREGATES.items()
        if target != "sqlite" or aggregate not in POSTGRES_AND_DUCKDB
        for test, word in TESTS.items()
        for stage, (groups, tail) in STAGES.items()
    }


def _expected(name: str) -> list[Row]:
    aggregate, test, stage = name.split("_")
    ids = {row[0] for row in ROWS}
    groups: dict[str | None, list[Row]] = {}
    for row in ROWS:
        if (row[2] in ids) == (test == "kept") and row[0] < 9:
            groups.setdefault(row[1] if stage != "alone" else None, []).append(row)
    value = AGGREGATES[aggregate][1]
    found = []
    order = sorted(groups, key=lambda key: (key is None, key or ""))
    for place, key in enumerate(order, start=2):
        rows = groups[key]
        result = value(rows)
        if aggregate == "most" and result is not None:
            result += 1
        if stage == "alone":
            found.append((len(rows), result, place))
        elif stage == "ranked":
            found.append((key, len(rows), result, place))
        elif len(rows) in (1, 3):
            found.append((key, len(rows), result))
    return found


def _project_sql(root: Path, target: str) -> dict[str, str]:
    source = projects.source(target, "main.pietto", "items", FIELDS)
    connector = projects.CONNECTORS[target].format("items")
    model = DECLARATIONS.format(connector=connector) + "\n".join(
        _queries(target).values()
    )
    projects.write(root, {"main.pietto": model}, projects.contract(target, source))
    emitted = compile_all_sql(
        root, kind="query", dialect=target, emission_contract="contract.json"
    )
    batch = json.loads(emitted.document)
    assert batch["status"] == "VERIFIED", batch
    return {item["owner"]["name"]: item["document"]["sql"] for item in batch["items"]}


def _file_sql(root: Path, target: str) -> dict[str, str]:
    connector = projects.CONNECTORS[target].format("items")
    found = {}
    for name, query in _queries(target).items():
        emitted = cli.emit_sql(
            root, DECLARATIONS.format(connector=connector) + query, target
        )
        assert emitted.code == 0, emitted
        found[name] = emitted.text
    return found


def _sqlite_rows(statements: dict[str, str]) -> dict[str, list[Row]]:
    database = sqlite3.connect(":memory:")
    database.execute(
        "CREATE TABLE items (id INTEGER NOT NULL, g TEXT, k INTEGER, x INTEGER)"
    )
    database.executemany("INSERT INTO items VALUES (?, ?, ?, ?)", ROWS)
    found = {name: database.execute(sql).fetchall() for name, sql in statements.items()}
    database.close()
    return found


def _duckdb_rows(statements: dict[str, str]) -> dict[str, list[Row]]:
    duckdb = pytest.importorskip("duckdb")
    database = duckdb.connect()
    database.execute(
        "CREATE TEMP TABLE pietto_arrow_0 (c0 BIGINT, c1 VARCHAR, c2 BIGINT, c3 BIGINT)"
    )
    database.executemany("INSERT INTO pietto_arrow_0 VALUES (?, ?, ?, ?)", ROWS)
    found = {name: database.execute(sql).fetchall() for name, sql in statements.items()}
    database.close()
    return found


@pytest.mark.parametrize(
    ("statements", "rows", "target"),
    [
        (_project_sql, _duckdb_rows, "duckdb"),
        (_project_sql, _sqlite_rows, "sqlite"),
        (_file_sql, _sqlite_rows, "sqlite"),
    ],
    ids=["duckdb-project", "sqlite-project", "sqlite-file"],
)
def test_the_groups_of_tested_rows_have_each_value_of_one_input(
    tmp_path: Path,
    statements: Callable[[Path, str], dict[str, str]],
    rows: Callable[[dict[str, str]], dict[str, list[Row]]],
    target: str,
) -> None:
    found = rows(statements(tmp_path, target))
    assert {name: sorted(values, key=repr) for name, values in found.items()} == {
        name: sorted(_expected(name), key=repr) for name in _queries(target)
    }


@pytest.mark.parametrize("target", ["postgres", "mysql"])
def test_a_project_takes_each_query_that_a_file_takes(
    tmp_path: Path, target: str
) -> None:
    source = projects.source(target, "main.pietto", "items", FIELDS)
    connector = projects.CONNECTORS[target].format("items")
    for name, query in _queries(target).items():
        model = DECLARATIONS.format(connector=connector) + query
        if cli.emit_sql(tmp_path, model, target).code:
            continue
        root = tmp_path / name
        projects.write(root, {"main.pietto": model}, projects.contract(target, source))
        emitted = compile_all_sql(
            root, kind="query", dialect=target, emission_contract="contract.json"
        )
        assert json.loads(emitted.document)["status"] == "VERIFIED", name


@pytest.mark.parametrize(
    "body",
    [
        "    select id, w = max(x + 1) window(order by id)\n",
        "    select id, w = 1 + min(-id) window()\n",
        "    group by g\n    select g, w = 1 + max(sum(x) + 1) window(order by g)\n",
    ],
)
@pytest.mark.parametrize(
    "test", ["", "    where any(o.id == items.k for o in items)\n"]
)
def test_a_window_over_a_computed_value_is_no_aggregate_of_the_rows(
    tmp_path: Path, test: str, body: str
) -> None:
    source = projects.source("postgres", "main.pietto", "items", FIELDS)
    connector = projects.CONNECTORS["postgres"].format("items")
    query = f"query q:\n    from items\n{test}{body}"
    model = DECLARATIONS.format(connector=connector) + query
    projects.write(
        tmp_path, {"main.pietto": model}, projects.contract("postgres", source)
    )
    emitted = compile_all_sql(
        tmp_path, kind="query", dialect="postgres", emission_contract="contract.json"
    )
    assert json.loads(emitted.document)["status"] == "VERIFIED", emitted.document


TIES = (
    "The order of first does not end in a unique key, so rows that tie have no promised "
    "order; end the `order by` with the fields of a `unique(...)` key of its source, such "
    "as `id`"
)
NULLABLE = (
    "Order key k of first may be None, and rows with None in a unique key may tie; add "
    "`k is not None` to the query's `where` as a top-level `and` test, or end the `order "
    "by` with a unique key that is never None"
)


@pytest.mark.parametrize("test", ["", "any(o.id == items.k for o in items)"])
@pytest.mark.parametrize(
    ("key", "beside", "message"),
    [
        ("x", "", TIES),
        ("k", "", NULLABLE),
        ("k", "k is not None", None),
        ("id", "x > 1", None),
    ],
)
def test_the_order_of_first_is_proved_by_the_keys_of_the_source(
    tmp_path: Path, test: str, key: str, beside: str, message: str | None
) -> None:
    where = " and ".join(part for part in (test, beside) if part)
    query = (
        "query q:\n    from items\n"
        + (f"    where {where}\n" if where else "")
        + f"    group by g\n    select g, n = count(), a = first(x, order by {key})\n"
        + "    having n in (1, 3)\n"
    )
    source = projects.source("postgres", "main.pietto", "items", FIELDS)
    connector = projects.CONNECTORS["postgres"].format("items")
    model = DECLARATIONS.format(connector=connector) + query
    projects.write(
        tmp_path, {"main.pietto": model}, projects.contract("postgres", source)
    )
    checked = cli.run("check", "--project", str(tmp_path), "--format", "json")
    messages = [(item["code"], item["message"]) for item in checked.json["diagnostics"]]
    assert messages == ([("PIE-S2104", message)] if message else [])


def _checked(root: Path, model: str) -> list[tuple[str, str, str]]:
    """What `check` says of a project that holds `model` alone: code, message and text."""
    source = projects.source("postgres", "main.pietto", "items", FIELDS)
    projects.write(root, {"main.pietto": model}, projects.contract("postgres", source))
    checked = cli.run("check", "--project", str(root), "--format", "json")
    lines = model.splitlines()
    found = []
    for item in checked.json["diagnostics"]:
        place = item["location"]
        text = lines[place["line"] - 1][place["column"] - 1 :]
        found.append((item["code"], item["message"], text))
    return found


@pytest.mark.parametrize("aggregate", AGGREGATES)
def test_the_tests_beside_any_keep_their_warnings(
    tmp_path: Path, aggregate: str
) -> None:
    connector = projects.CONNECTORS["postgres"].format("items")
    for place, (beside, codes) in enumerate(
        [
            ("x / 2 > 1", ["PIE-S2106"]),
            ("half / 2 > 1", ["PIE-S2106"]),
            ("x not in (1, None)", ["PIE-S2107"]),
            ("half not in (1, None) and x / 2 > 1", ["PIE-S2106", "PIE-S2107"]),
        ]
    ):
        found = []
        for number, test in enumerate(("", "any(o.id == items.k for o in items) and ")):
            query = (
                f"query q:\n    from items\n    let half = x + 1\n    where:\n        {beside}\n"
                + (f"        {test.removesuffix(' and ')}\n" if test else "")
                + f"    group by g\n    select g, n = count(), a = {AGGREGATES[aggregate][0]}\n"
                + "    having n in (1, 3)\n"
            )
            model = DECLARATIONS.format(connector=connector) + query
            found.append(_checked(tmp_path / f"{place}-{number}", model))
        assert sorted(code for code, _, _ in found[0]) == codes
        assert found[1] == found[0]


COLLECTED = """\
table others:
    from items
    select:
        key = k
        value = id

table listed:
    let found:
        capture items
        from others
        where others.key == items.id
        select value
        order by value
    from items
    select:
        id
        g
        k
        x
        found = collect found

"""


@pytest.mark.parametrize("target", ["postgres", "duckdb"])
def test_a_collected_relation_that_the_groups_do_not_read_is_no_part_of_them(
    tmp_path: Path, target: str
) -> None:
    """Also where an output has its name."""
    source = projects.source(target, "main.pietto", "items", FIELDS)
    connector = projects.CONNECTORS[target].format("items")
    queries = _queries(target)
    names = [name for name in queries if "first" not in name and "last" not in name]
    for output in ("n", "found"):
        model = DECLARATIONS.format(connector=connector) + COLLECTED
        for name in names:
            query = queries[name].replace("    from items\n", "    from listed\n")
            query = query.replace("items.k", "listed.k")
            query = query.replace("n = count()", f"{output} = count()")
            model += query.replace("having n", f"having {output}") + "\n"
        root = tmp_path / output
        projects.write(root, {"main.pietto": model}, projects.contract(target, source))
        emitted = compile_all_sql(
            root, kind="query", dialect=target, emission_contract="contract.json"
        )
        batch = json.loads(emitted.document)
        assert batch["status"] == "VERIFIED", batch
        if target != "duckdb":
            continue
        rows = _duckdb_rows(
            {item["owner"]["name"]: item["document"]["sql"] for item in batch["items"]}
        )
        assert {name: sorted(values, key=repr) for name, values in rows.items()} == {
            name: sorted(_expected(name), key=repr) for name in names
        }


def test_a_field_that_only_the_tested_relation_collects_stays_a_field(
    tmp_path: Path,
) -> None:
    source = projects.source("postgres", "main.pietto", "items", FIELDS)
    connector = projects.CONNECTORS["postgres"].format("items")
    tested = COLLECTED.replace("        x\n        found =", "        x =")
    query = (
        "query q:\n    from items\n    where any(o.id == items.k for o in listed)\n"
        "    group by g\n    select g, n = count(), a = max(x + 1)\n    having n in (1, 3)\n"
    )
    model = DECLARATIONS.format(connector=connector) + tested + query
    projects.write(
        tmp_path, {"main.pietto": model}, projects.contract("postgres", source)
    )
    emitted = compile_all_sql(
        tmp_path, kind="query", dialect="postgres", emission_contract="contract.json"
    )
    assert json.loads(emitted.document)["status"] == "VERIFIED", emitted.document


@pytest.mark.parametrize(
    ("value", "tail", "code", "at"),
    [
        ("max(len(listed.found)), n = count()", TESTED, "PIE-S2805", "listed.found"),
        (
            "sum(1 for o in group if len(o.found) > 1), n = count()",
            TESTED,
            "PIE-S2805",
            "o.found",
        ),
        ("max(xx + 1), n = count()", TESTED, "PIE-S2102", "xx"),
        # In a window the output does not hide the field.
        (
            "max(x + 1), found = count(), w = 1 + rank() window(order by found)",
            "",
            "PIE-S2805",
            "found)",
        ),
    ],
)
def test_the_groups_of_a_collecting_table_name_the_read_that_is_wrong(
    tmp_path: Path, value: str, tail: str, code: str, at: str
) -> None:
    connector = projects.CONNECTORS["postgres"].format("items")
    found = []
    for test in ("", "    where any(o.id == listed.k for o in items)\n"):
        query = (
            f"query q:\n    from listed\n{test}    group by g\n"
            f"    select g, a = {value}\n{tail}"
        )
        model = DECLARATIONS.format(connector=connector) + COLLECTED + query
        found.append(_checked(tmp_path / str(len(found)), model))
    assert [(code, text.startswith(at)) for code, _, text in found[0]] == [(code, True)]
    assert found[1] == found[0]
