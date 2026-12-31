"""A total that adds a stored row more than once, through a table or a window: the message of
`check` has a text for each of its two readings, and each text gives that reading."""

from __future__ import annotations

from collections.abc import Callable, Iterable, Sequence
import json
from pathlib import Path
import re
import sqlite3
from typing import Any

import pytest

import _pietto_cli_public as cli
import _pietto_sql_check_project as projects
import _pietto_sql_repeated_rows as repeated
from _pietto_sql_repeated_rows import Program, Stored, Totals, Way
from pietto.compiler import compile_all_sql

_REFUSED = {"file": "PIE-S2381", "project": "PIE-S2333"}


def _write(root: Path, target: str, text: str) -> str:
    """The program in `root`, as a project with its contract and as a file; its whole text."""
    text = repeated.declarations(target) + text
    sources = [
        projects.source(target, "main.pietto", name, fields)
        for name, fields in repeated.FIELDS.items()
    ]
    projects.write(root, {"main.pietto": text}, projects.contract(target, *sources))
    return text


def _checked(root: Path, text: str) -> dict[str, list[dict[str, Any]]]:
    """The errors that a file and a project give for `text`."""
    text = _write(root, "sqlite", text)
    found = {
        "file": cli.run("check", root / "main.pietto", "--format", "json"),
        "project": cli.run("check", "--project", root, "--format", "json"),
    }
    lines = text.splitlines()
    shown = {}
    for mode, run in found.items():
        shown[mode] = [
            item | {"text": lines[item["location"]["line"] - 1].strip()}
            for item in run.json["diagnostics"]
            if item["severity"] == "error"
        ]
    return shown


def _refusals(root: Path, programs: Sequence[Program]) -> dict[str, dict[str, Any]]:
    """The refusal of each program that has one, by its name; the same in both modes."""
    text = "".join(program.tables() + program.query() for program in programs)
    found = _checked(root, text)
    by_line = {}
    for mode, items in found.items():
        assert {item["code"] for item in items} <= {_REFUSED[mode]}, items
        by_line[mode] = {
            item["location"]["line"]: (item["message"], item["suggestion"])
            for item in items
        }
    assert by_line["file"] == by_line["project"]
    whole = (repeated.declarations("sqlite") + text).splitlines()
    named = {}
    for item in found["project"]:
        above = whole[: item["location"]["line"]]
        name = next(line for line in reversed(above) if line.startswith("query "))
        named[name.removeprefix("query ").rstrip(":")] = item
    return named


def _statements(root: Path, target: str, programs: str) -> dict[str, dict[str, str]]:
    """The SQL of each query, by its mode."""
    _write(root, target, programs)
    emitted = compile_all_sql(
        root, kind="query", dialect=target, emission_contract="contract.json"
    )
    batch = json.loads(emitted.document)
    assert batch["status"] == "VERIFIED", batch
    found = {
        "project": {
            item["owner"]["name"]: item["document"]["sql"] for item in batch["items"]
        }
    }
    if target != "duckdb":
        run = cli.run(
            *("emit-sql", root / "main.pietto", "--dialect", target),
            *("--format", "json"),
        )
        assert run.code == 0, run.json["diagnostics"]
        names = found["project"]
        found["file"] = {
            item["name"]: item["sql"]
            for item in run.json["artifacts"]
            if item["name"] in names
        }
    return found


def _rows(data: Stored, name: str) -> Iterable[tuple[int | None, ...]]:
    return [tuple(row[field] for field in repeated.FIELDS[name]) for row in data[name]]


def _totals(rows: Iterable[Sequence[Any]]) -> Totals:
    """The groups with their totals; the rows of a window show each more than once."""
    return {
        tuple(row[:-1]): round(row[-1], 9) if isinstance(row[-1], float) else row[-1]
        for row in rows
    }


def _agrees(way: Way, data: Stored, found: Totals) -> bool:
    wanted = way.program.totals(data, once=way.once)
    if way.counts:
        wanted = {key: total or 0 for key, total in wanted.items()}
    return found == wanted


def test_each_text_of_a_refused_total_gives_the_reading_that_it_names(
    tmp_path: Path,
) -> None:
    """Generated programs: each text is written into its program, compiles in both modes for each
    target, and its rows on SQLite and DuckDB are those of a count over the stored rows."""
    programs = repeated.programs(160, seed=11)
    refusals = _refusals(tmp_path / "check", programs)
    found = []
    for program in programs:
        if refusal := refusals.get(program.name):
            assert refusal["message"].endswith(f"; {refusal['suggestion']}")
            offered = repeated.ways(program, refusal["suggestion"])
            # Each reading has a text, but where a row has no key that names it.
            assert {way.once for way in offered} == {True, False} or (
                "unique key of" in refusal["suggestion"]
                or "in a query of its own" in refusal["suggestion"]
            ), refusal["suggestion"]
            found.extend(offered)
    assert len(refusals) > 60 and len(found) > 100
    texts = "".join(
        re.sub(rf"\b{way.program.name}(?=\b|_)", f"w{number}", way.text)
        for number, way in enumerate(found)
    )
    for target in projects.TARGETS:
        for mode, queries in _statements(tmp_path / target, target, texts).items():
            assert queries.keys() == {f"w{number}" for number in range(len(found))}
            if target == "sqlite":
                _judged(found, queries, mode)


def _database(data: Stored) -> sqlite3.Connection:
    database = sqlite3.connect(":memory:")
    for name, fields in repeated.FIELDS.items():
        database.execute(f"CREATE TABLE {name} ({', '.join(fields)})")
        marks = ", ".join("?" * len(fields))
        database.executemany(f"INSERT INTO {name} VALUES ({marks})", _rows(data, name))
    return database


def _judged(ways: Sequence[Way], queries: dict[str, str], mode: str) -> None:
    for seed in range(4):
        data = repeated.stored(seed)
        database = _database(data)
        for number, way in enumerate(ways):
            rows = _totals(database.execute(queries[f"w{number}"]).fetchall())
            assert _agrees(way, data, rows), (mode, way.text, rows)
        database.close()


def test_an_accepted_total_adds_each_stored_row_once(tmp_path: Path) -> None:
    """Of the same programs, each that `check` accepts gives one total under both readings."""
    programs = repeated.programs(400, seed=23)
    refusals = _refusals(tmp_path, programs)
    accepted = [item for item in programs if item.name not in refusals]
    assert len(accepted) > 30
    for program in accepted:
        for seed in range(30):
            data = repeated.stored(seed)
            assert program.totals(data, once=True) == program.totals(data, once=False)


def test_a_total_over_a_walk_adds_each_visit(tmp_path: Path) -> None:
    """A visit is a row of its own, whichever edges a step joins to find it. An order that stands
    beside several visits is none."""
    walk = (
        "    let walk:\n        recursive union all limit {}:\n"
        "            anchor orders.id\n            step orders.id, orders.fee\n"
    )
    totals = "n = count(vertex), total = sum(vertex)"
    text = "".join(
        f"query q{number}:\n{walk.format(limit)}    from walk\n    select {columns}\n\n"
        for number, (limit, columns) in enumerate(
            [
                ("0", totals),
                ("2", totals),
                ("2 as paths", "n = count(path_1), total = sum(path_0)"),
            ]
        )
    )
    assert _checked(tmp_path, text) == {"file": [], "project": []}
    for mode, queries in _statements(tmp_path, "sqlite", text).items():
        for seed in range(4):
            data = repeated.stored(seed)
            fees = {row["id"]: row["fee"] for row in data["orders"]}
            paths: list[list[Any]] = [[vertex] for vertex in fees]
            for path in paths:  # which grows
                if len(path) < 3 and path[-1] in fees:
                    paths.append([*path, fees[path[-1]]])
            database = _database(data)
            for name, kept, column in (("q0", 1, -1), ("q1", 3, -1)):
                visits = [path[column] for path in paths if len(path) <= kept]
                rows = database.execute(queries[name]).fetchall()
                assert rows == [(len(visits), sum(visits))], (mode, name)
            (row,) = database.execute(queries["q2"]).fetchall()
            assert row == (
                sum(len(path) > 1 for path in paths),
                sum(path[0] for path in paths),
            )
            database.close()

    beside = (
        f"query beside:\n{walk.format(2)}    from orders\n"
        "    inner join walk on walk.vertex == orders.fee\n"
        "    select total = sum(orders.amount)\n"
    )
    for mode, errors in _checked(tmp_path, beside).items():
        assert [item["code"] for item in errors] == [_REFUSED[mode]]
    # Each vertex stands once in a walk to its end, so each order does beside it.
    once = beside.replace("all limit 2", "distinct")
    assert _checked(tmp_path, once) == {"file": [], "project": []}
    for mode, queries in _statements(tmp_path, "sqlite", once).items():
        for seed in range(4):
            data = repeated.stored(seed)
            amounts = [row["amount"] or 0 for row in data["orders"]]
            (total,) = _database(data).execute(queries["beside"]).fetchone()
            assert total == sum(amounts), mode


def test_a_constant_that_a_table_shows_is_no_row_beside_an_amount(
    tmp_path: Path,
) -> None:
    """A product with a flag of the lines adds the amount of an order for each line that has it,
    in the query with the JOIN and behind it; one with None in place of the constant does not."""
    values = {
        "flag": "orders.amount * flagged.flag",
        "sign": "orders.amount - flagged.flag",
        "part": "orders.amount * flagged.part",
        "kept": "orders.amount * flagged.kept",
        "qty": "orders.amount * flagged.qty",
        "alone": "flagged.flag * flagged.qty",
    }
    joined = (
        "    from flagged\n    inner join orders on orders.id == flagged.order_id\n"
    )
    text = (
        "table flagged:\n    from lines\n    select:\n        order_id\n        qty\n"
        "        flag = 1 if qty > 1 else 0\n        part = qty if qty > 1 else 1\n"
        "        kept = qty if qty > 1 else None\n\n"
        f"table facts:\n{joined}    select:\n"
        + "".join(f"        {name} = {value}\n" for name, value in values.items())
        + "\n"
    )
    for name, value in values.items():
        text += f"query one_{name}:\n{joined}    select one_{name} = sum({value})\n\n"
        text += f"query two_{name}:\n    from facts\n    select two_{name} = sum({name})\n\n"
    repeats = ["flag", "sign", "part"]
    for mode, errors in _checked(tmp_path, text).items():
        assert {item["code"] for item in errors} == {_REFUSED[mode]}
        assert [item["text"].split()[1] for item in errors] == [
            f"{way}_{name}" for name in repeats for way in ("one", "two")
        ]


@pytest.mark.parametrize("shown", ("fee + 1", "fee", "id"))
def test_a_window_over_the_rows_of_another_one_keeps_only_their_key(
    tmp_path: Path, shown: str
) -> None:
    """Whatever item stands first in the place of the key: the plan and its check agree."""
    text = f"""query first:
    from orders
    select id, fee, place = rank() window(order by id)
    qualify place < 9

query again:
    from first
    select v = {shown}, best = rank() window(partition by fee order by id)

"""
    for target in projects.TARGETS:
        root = tmp_path / target
        _write(root, target, text)
        emitted = compile_all_sql(
            root, kind="query", dialect=target, emission_contract="contract.json"
        )
        batch = json.loads(emitted.document)
        assert batch["status"] == "VERIFIED", batch


_NOTES = """shape Order:
    id: Int
    placed: Int
    name: Text
    order_key = unique(id)

shape Line:
    order_id: Int
    line_no: Int
    line_key = unique(order_id, line_no)

shape Pay:
    order_id: Int
    paid: Int

source orders: Order = sqlite.table("orders")
source lines: Line = sqlite.table("lines")
source pays: Pay = sqlite.table("pays")

"""
_FACTS = """table facts:
    from orders
    inner join lines on lines.order_id == orders.id
    select oid = orders.id, placed, name, line_no

"""
_ORDERS = [(1, 2, "a"), (2, 1, "b"), (3, 2, "b"), (4, 1, "a"), (5, 3, "c")]
_LINES = [(1, 1), (1, 2), (2, 1), (3, 1), (3, 2), (3, 3), (4, 1)]


def _refusal(root: Path, text: str) -> list[str]:
    """The ways that `check` names for the one error of `text`."""
    path = root / "main.pietto"
    path.write_text(text, encoding="utf-8")
    [found] = cli.run("check", path, "--format", "json").json["diagnostics"]
    assert found["code"] == "PIE-S2381"
    ways: list[str] = found["suggestion"].split("; ")
    return ways


def _split(way: str) -> tuple[str, str, str]:
    """The keys of the first query of `way`, what it selects beside them, and the call of the
    second."""
    parts = re.search(
        r"`group by ([^`]*)` in .*? first query.*?, select them and `(.*?)`, and take "
        r"`(.*?)` in",
        way,
    )
    assert parts is not None, way
    return parts[1], parts[2], parts[3]


def _written(way: str, source: str) -> str:
    """The two queries of `way`, of which the first reads `source`."""
    keys, added, call = _split(way)
    return (
        f"table first:\n    from {source}\n    group by {keys}\n    select {keys}, {added}\n\n"
        f"query q:\n    from first\n    select total = {call}\n"
    )


def _one_value(root: Path, text: str, rows: dict[str, list[tuple[Any, ...]]]) -> Any:
    """The one value that the query `q` of `text` shows on SQLite over `rows`."""
    [(value,)] = _shown(root, text, rows)
    return value


def _shown(
    root: Path, text: str, rows: dict[str, list[tuple[Any, ...]]]
) -> list[tuple[Any, ...]]:
    """What the query `q` of `text` shows on SQLite over `rows`."""
    path = root / "main.pietto"
    path.write_text(text, encoding="utf-8")
    run = cli.run("emit-sql", path, "--dialect", "sqlite", "--format", "json")
    assert run.code == 0, (run.json["diagnostics"], text)
    [sql] = [item["sql"] for item in run.json["artifacts"] if item["name"] == "q"]
    database = sqlite3.connect(":memory:")
    for name, columns in {
        "orders": "id INTEGER, placed INTEGER, name TEXT",
        "lines": "order_id INTEGER, line_no INTEGER",
        "pays": "order_id INTEGER, paid INTEGER",
    }.items():
        database.execute(f"CREATE TABLE {name} ({columns}) STRICT")
        marks = ", ".join("?" * len(columns.split(", ")))
        database.executemany(f"INSERT INTO {name} VALUES ({marks})", rows.get(name, []))
    found = database.execute(sql).fetchall()
    database.close()
    return found


_JOINED = "    from orders\n    inner join lines on lines.order_id == orders.id\n"


def _per_line(way: str, key: str) -> str:
    """The queries of `way`, which reads a value once for each line, by the `key` of its groups."""
    in_two = re.search(
        r"`group by ([^`]*)` in (?:a|the) first query.*?, select them(.*?) and `(line_value = .*?)`, "
        r"and take `(.*?)` in",
        way,
    )
    in_three = re.search(
        r"select `([^`]*)`(.*?) and `(value = .*?)` in a first query over the same JOINs, "
        r"`group by ([^`]*)` in a second that reads `from` it, select them and `(.*?)`, and take "
        r"`(.*?)` in a third that reads `from` that one",
        way,
    )
    found = in_three or in_two
    assert found is not None, way
    names = found[1]
    for shown, name in re.findall(r"`(\w+) = ([\w.]+)`", found[2]):
        names = re.sub(rf"(?<!\S){re.escape(name)}(?=,|$)", f"{shown} = {name}", names)
    if in_two:
        text = f"table last:\n{_JOINED}    group by {found[1]}\n    select {names}, {found[3]}\n\n"
    else:
        text = (
            f"table rows:\n{_JOINED}    select {names}, {found[3]}\n\ntable last:\n    from rows\n"
            f"    group by {found[4]}\n    select {found[4]}, {found[5]}\n\n"
        )
    return f"{text}query q:\n    from last\n    select {key}{found[found.re.groups]}\n"


@pytest.mark.parametrize(
    ("value", "of"),
    (
        (
            "nullif(orders.placed, lines.line_no)",
            lambda order, line: None if order[1] == line[1] else order[1],
        ),
        (
            "coalesce(nullif(orders.placed, lines.line_no), orders.id)",
            lambda order, line: order[0] if order[1] == line[1] else order[1],
        ),
        ("abs(orders.placed - 2)", lambda order, line: abs(order[1] - 2)),
        (
            "orders.placed * (1 if lines.line_no > 1 else 0)",
            lambda order, line: order[1] * (line[1] > 1),
        ),
        # The form that `sum` and `count` take themselves.
        ("orders.placed + 1", lambda order, line: order[1] + 1),
        (
            "orders.placed if lines.line_no > 1 else 0",
            lambda order, line: order[1] if line[1] > 1 else 0,
        ),
    ),
)
def test_a_window_over_the_lines_reads_a_value_of_any_form_in_queries_that_compile(
    tmp_path: Path,
    value: str,
    of: Callable[[tuple[Any, ...], tuple[int, int]], int | None],
) -> None:
    """The text wrote `sum(nullif(...))`, which no `sum` takes."""
    rows = [
        (order[1], of(order, line))
        for order in _ORDERS
        for line in _LINES
        if line[0] == order[0]
    ]
    for name, total in {
        "sum": sum,
        "avg": lambda kept: sum(kept) / len(kept) if kept else None,
        "count": len,
    }.items():
        call = f"{name}({value}) window(partition by orders.placed)"
        text = f"{_NOTES}query q:\n{_JOINED}    select placed, total = {call}\n"
        way = _refusal(tmp_path, text)[-1]
        shown = _shown(
            tmp_path,
            _NOTES + _per_line(way, "placed, total = "),
            {"orders": _ORDERS, "lines": _LINES},
        )
        wanted = {
            key: total([kept for at, kept in rows if at == key and kept is not None])
            for key, _ in rows
        }
        assert sorted(shown) == sorted((key, wanted[key]) for key, _ in rows), way


@pytest.mark.parametrize(
    "value",
    (
        "orders.name",
        "orders.name if lines.line_no > 1 else None",
        'lower(orders.name if lines.line_no > 1 else "-")',
    ),
)
def test_a_list_of_the_texts_of_a_join_has_a_text_for_each_line(
    tmp_path: Path, value: str
) -> None:
    """The message told to multiply a text by the number of its lines."""
    call = f'string_agg({value}, "|", order by lines.line_no, orders.id)'
    text = f"{_NOTES}query q:\n{_JOINED}    select total = {call}\n"
    once, each = _refusal(tmp_path, text)
    assert "orders" in once and "times" not in once + each
    text = _NOTES + _per_line(each, "total = ")
    if value == "orders.name":
        rows = {"orders": _ORDERS, "lines": _LINES}
        assert _one_value(tmp_path, text, rows) == "a|b|b|a|a|b|b"
        return
    # A SQLite file has no `string_agg` of a conditional.
    path = tmp_path / "main.pietto"
    path.write_text(text, encoding="utf-8")
    assert cli.run("check", path, "--format", "json").json["diagnostics"] == []


def test_each_text_of_a_list_keeps_the_order_of_the_list(tmp_path: Path) -> None:
    """The keys that stand before the text, after it or alone, in both directions."""
    joined = [
        order for order in _ORDERS for line_order, _ in _LINES if line_order == order[0]
    ]
    once = [order for order in _ORDERS if order[0] in {at for at, _ in _LINES}]
    for order, key in {
        "name": lambda row: (row[2],),
        "placed, name": lambda row: (row[1], row[2]),
        "placed desc, name": lambda row: (-row[1], row[2]),
        "name, placed desc": lambda row: (row[2], -row[1]),
        "oid": lambda row: (row[0],),
        "oid desc": lambda row: (-row[0],),
        "placed desc, oid": lambda row: (-row[1], row[0]),
    }.items():
        call = f'string_agg(name, "\\n", order by {order})'
        text = f"{_NOTES}{_FACTS}query q:\n    from facts\n    select total = {call}\n"
        ways = _refusal(tmp_path, text)
        for way, rows in zip(ways, (once, joined), strict=True):
            shown = _one_value(
                tmp_path,
                _NOTES + _FACTS + _written(way, "facts"),
                {"orders": _ORDERS, "lines": _LINES},
            )
            wanted = "\n".join(row[2] for row in sorted(rows, key=key))
            assert shown == wanted, (order, way)


def test_a_key_is_asked_for_with_what_must_be_true_of_the_rows(tmp_path: Path) -> None:
    """Two payments of an order are two rows: with a key of the order declared for them the first
    query made one of two of one amount. The text gives each payment once where the message says."""
    table = """table paid:
    from lines
    inner join pays on pays.order_id == lines.order_id
    select order_id = lines.order_id, line_no, paid

"""
    text = f"{_NOTES}{table}query q:\n    from paid\n    select total = sum(paid)\n"
    once, other, each = _refusal(tmp_path, text)
    condition = "if `order_id` names one row of pays: declare `pays_key = unique(order_id)` in shape Pay, "
    assert condition in once
    assert other == "if not, give shape Pay a key of its own and group by that"
    declared = _NOTES.replace(
        "    paid: Int\n", "    paid: Int\n    pays_key = unique(order_id)\n"
    )
    two_queries = _written(once, "paid")
    pays = [(1, 10), (3, 5), (4, 5)]
    rows: dict[str, list[tuple[Any, ...]]] = {"lines": _LINES, "pays": pays}
    assert _one_value(tmp_path, declared + table + two_queries, rows) == 20
    # Once for each line needs no key, whatever the payments are.
    assert each.endswith("take `sum(paid * lines)` there")
    each_line = two_queries.replace("sum(paid)", "sum(paid * lines)")
    rows["pays"] = [(1, 10), (1, 10), (3, 5)]
    assert _one_value(tmp_path, _NOTES + table + each_line, rows) == 55
