"""Windows over computed values, and arithmetic over windows and in `having`: the rows of each
form on DuckDB and SQLite, against a small oracle that computes each value from the rows."""

from __future__ import annotations

from collections.abc import Callable, Iterable
import json
from pathlib import Path
import re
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

source items: Item = {connector}

"""


def _number(value: int | None) -> tuple[bool, int]:
    """Ascending order, `None` last, as every target orders a window."""
    return value is None, value or 0


def _falling(value: int | None) -> tuple[bool, int]:
    return value is None, -(value or 0)


def _total(values: Iterable[int | None]) -> int | None:
    known = [value for value in values if value is not None]
    return sum(known) if known else None


def _divided(left: int | None, right: int | None) -> int | None:
    """Pietto divides two Ints toward zero."""
    if left is None or right is None:
        return None
    return abs(left) // abs(right) * (1 if (left < 0) == (right < 0) else -1)


def _before(values: list[Any]) -> list[Any]:
    return [None, *values[:-1]]


def _rank(values: list[int | None], key: Callable[[int | None], Any]) -> list[int]:
    return [1 + sum(key(other) < key(value) for other in values) for value in values]


def _third(value: int | None) -> int | None:
    """`k % 3` with the sign of `k`."""
    return None if value is None else abs(value) % 3 * (1 if value >= 0 else -1)


def _groups(key: Callable[[Row], Any]) -> dict[Any, list[Row]]:
    found: dict[Any, list[Row]] = {}
    for row in ROWS:
        found.setdefault(key(row), []).append(row)
    return found


def _by_third() -> list[tuple[int | None, int | None, int]]:
    """The key `k % 3`, the sum of `x` and the count of each group, in the order of the key."""
    groups = _groups(lambda row: _third(row[2]))
    return sorted(
        (
            (key, _total(row[3] for row in rows), len(rows))
            for key, rows in groups.items()
        ),
        key=lambda group: _number(group[0]),
    )


def _keys() -> list[Row]:
    groups = _by_third()
    keys = [key for key, _, _ in groups]
    totals = [total for _, total, _ in groups]
    every = _total(totals)
    return list(
        zip(
            keys,
            totals,
            _before(totals),
            _before(keys),
            _rank(totals, _falling),
            [_divided(None if t is None else t * 100, every) for t in totals],
            strict=True,
        )
    )


def _pairs() -> list[Row]:
    groups = _groups(lambda row: (None if row[1] is None else row[1].upper(), row[2]))
    counts: dict[Any, int] = {}
    for (name, _), rows in groups.items():
        counts[name] = counts.get(name, 0) + len(rows)
    return [
        (
            len(rows),
            1 + sum(n == name and _number(o) < _number(k) for n, o in groups),
            counts[name],
        )
        for (name, k), rows in groups.items()
    ]


def _steps() -> list[Row]:
    values = [row[3] for row in ROWS]
    ranks = _rank(values, _falling)
    return [
        (
            row[0],
            None if None in (row[3], before) else row[3] - before,
            before or 0,
            "low" if rank > 3 else row[1],
            _divided(row[3], 18),
        )
        for row, before, rank in zip(ROWS, _before(values), ranks, strict=True)
    ]


def _renamed() -> list[Row]:
    groups = _groups(lambda row: row[2])
    keys = sorted(groups, key=_number)
    totals = [_total(row[3] for row in groups[key]) for key in keys]
    counts: list[int | None] = [len(groups[key]) for key in keys]
    places = _rank(keys, _number)
    return list(
        zip(
            keys,
            totals,
            totals,
            _before(keys),
            _before(totals),
            _rank(counts, _number),
            [a - b for a, b in zip(places, _rank(totals, _number), strict=True)],
            strict=True,
        )
    )


def _covered() -> list[Row]:
    values = [row[3] for row in ROWS]
    before = [None, *(None if x is None else x + 1 for x in values[:-1])]
    most = max(x for x in values if x is not None)
    return [
        (row[0], row[3], row[0] * -2, last, most, -2)
        for row, last in zip(ROWS, before, strict=True)
    ]


def _kept() -> list[Row]:
    values = [row[3] for row in ROWS]
    return [
        (row[0],)
        for row, before in zip(ROWS, _before(values), strict=True)
        if row[3] is not None and before is not None and row[3] - before > 0
    ]


def _held() -> list[Row]:
    return [
        (key, count)
        for key, total, count in _by_third()
        if key is not None and total is not None
        if total + key > 3 and count * 2 >= 4
    ]


def _bounded() -> list[Row]:
    values = [row[3] for row in ROWS]
    after = [*values[1:], None]
    return [
        (row[0], 3)
        for row, before, next in zip(ROWS, _before(values), after, strict=True)
        if (before is not None and before > 3) or (next is not None and next < 3)
    ]


def _hidden() -> list[Row]:
    groups = _groups(lambda row: None if row[3] is None else abs(row[3]))
    return [(key, len(rows)) for key, rows in groups.items() if len(rows) > 1]


def _twice() -> list[Row]:
    """The rows with `k + 1` as the `id` of a row whose `x` is less than `k + 1`."""
    nexts = [(row, None if row[2] is None else row[2] + 1) for row in ROWS]
    rows = [
        row
        for row, wanted in nexts
        if wanted is not None
        and any(o[0] == wanted and o[3] is not None and o[3] < wanted for o in ROWS)
    ]
    values = [row[3] for row in rows]
    return [
        (row[0], None if row[3] is None or before is None else row[3] - before)
        for row, before in zip(rows, _before(values), strict=True)
    ]


def _found() -> list[Row]:
    """The rows whose `k` is the `id` of a row, each with the one before it."""
    rows = [row for row in ROWS if any(other[0] == row[2] for other in ROWS)]
    values = [row[3] for row in rows]
    return [
        (row[0], None if row[3] is None or before is None else row[3] - before)
        for row, before in zip(rows, _before(values), strict=True)
    ]


def _second() -> list[Row]:
    groups = _groups(lambda row: row[2])
    keys = sorted(groups, key=_number)
    sizes: list[int | None] = [len(groups[key]) for key in keys]
    found = zip(keys, sizes, _rank(sizes, _number), _before(sizes), strict=True)
    return [
        (key, key, size, size, 1 + place, before)
        for last, (key, size, place, before) in enumerate(found, 1)
        if (_total(sizes[:last]) or 0) > 1
    ]


def _values() -> list[Row]:
    found: list[Row] = []
    for row in ROWS:
        same = [other for other in ROWS if other[1] == row[1]]
        before = [other for other in same if other[0] < row[0]]
        doubled = [None if o[3] is None else o[3] * 2 for o in before]
        found.append(
            (
                row[0],
                doubled[-1] if doubled else None,
                None if same[0][2] is None else same[0][2] + 1,
                _total(None if o[3] is None else o[3] + 1 for o in same),
                _total(o[3] if o[2] == 1 else 0 for o in same),
                sum(o[3] is not None for o in same),
                min((o[3] for o in same if o[3] is not None), default=None),
            )
        )
    return found


# Each query, and what its rows must be.
QUERIES: dict[str, tuple[str, Callable[[], list[Row]]]] = {
    "keys": (
        """\
    from items
    let r = k % 3
    group by r
    select:
        r
        total = sum(x)
        earlier = lag(sum(x)) window(order by r)
        key_before = lag(r) window(order by r)
        place = rank() window(order by sum(x) desc)
        share = sum(x) * 100 / sum(sum(x)) window()
""",
        _keys,
    ),
    "pairs": (
        """\
    from items
    let name = upper(g)
    group by name, k
    select:
        n = count()
        place = rank() window(partition by name order by k)
        together = sum(count()) window(partition by name)
""",
        _pairs,
    ),
    "steps": (
        """\
    from items
    select:
        id
        step = x - lag(x) window(order by id)
        earlier = coalesce(lag(x) window(order by id), 0)
        label = "low" if rank() window(order by x desc) > 3 else g
        part = x / sum(x) window()
""",
        _steps,
    ),
    "kept": (
        """\
    from items
    select id
    qualify x - lag(x) window(order by id) > 0
""",
        _kept,
    ),
    "held": (
        """\
    from items
    let r = k % 3
    group by r
    select:
        r
        n = count()
    having sum(x) + r > 3 and n * 2 >= 4
""",
        _held,
    ),
    "hidden": (
        # The key is `abs(x)`, but the output `x` is the count, which `having` reads.
        """\
    from items
    let size = abs(x)
    group by size
    select:
        size
        x = count()
    having abs(x) > 1
""",
        _hidden,
    ),
    "second": (
        # Windows that read the second name of a value.
        """\
    from items
    group by k
    select:
        first = k
        second = k
        n = count()
        size = count()
        place = 1 + rank() window(order by n)
        earlier = lag(size) window(order by second)
    qualify sum(size) window(order by second) > 1
""",
        _second,
    ),
    "bounded": (
        """\
    from items
    select:
        id
        least = 3
    qualify lag(x) window(order by id) > least or lead(x) window(order by id) < least
""",
        _bounded,
    ),
    "filtered": (
        # A test between JOINs.
        """\
    from items
    where any(target.id == items.k for target in items)
    let other = items
    inner join other on items.id == other.id
    select:
        items.id
        step = items.x - lag(other.x) window(order by items.id)
""",
        _found,
    ),
    "twice": (
        """\
    from items
    let next = k + 1
    where any(other.id == next and other.x < next for other in items)
    select:
        id
        step = x - lag(x) window(order by id)
""",
        _twice,
    ),
    "found": (
        """\
    from items
    where any(other.id == items.k for other in items)
    select:
        id
        step = x - lag(x) window(order by id)
""",
        _found,
    ),
    # An output has the name of the field that another output, a `let` name, stands for.
    "renamed": (
        """\
    from items
    let key = k
    group by key
    select:
        key
        k = sum(x)
        total = sum(x)
        last = lag(key) window(order by key)
        before = 0 + lag(total) window(order by key)
        place = 0 + rank() window(order by count())
        apart = rank() window(order by key) - rank() window(order by sum(x))
""",
        _renamed,
    ),
    "covered": (
        """\
    from items
    let key = x
    select:
        id
        key
        x = id * -2
        last = lag(key + 1) window(order by id)
        most = max(key) window()
        other = 0 + max(id * -2) window()
""",
        _covered,
    ),
    "computed": (
        """\
    from items
    let next = k + 1
    let same = x
    select:
        id
        doubled = lag(x * 2) window(partition by g order by id)
        first = first_value(next) window(partition by g order by id)
        total = sum(x + 1) window(partition by g)
        ones = sum(x if k == 1 else 0) window(partition by g)
        known = count(x > 1) window(partition by g)
        least = min(same) window(partition by g)
""",
        _values,
    ),
}


def _model(target: str) -> str:
    connector = projects.CONNECTORS[target].format("items")
    return DECLARATIONS.format(connector=connector) + "\n".join(
        f"query {name}:\n{body}" for name, (body, _) in QUERIES.items()
    )


def _project_sql(root: Path, target: str) -> dict[str, str]:
    source = projects.source(target, "main.pietto", "items", FIELDS)
    projects.write(
        root, {"main.pietto": _model(target)}, projects.contract(target, source)
    )
    emitted = compile_all_sql(
        root, kind="query", dialect=target, emission_contract="contract.json"
    )
    batch = json.loads(emitted.document)
    assert batch["status"] == "VERIFIED", batch
    return {item["owner"]["name"]: item["document"]["sql"] for item in batch["items"]}


def _file_sql(root: Path, target: str) -> dict[str, str]:
    connector = projects.CONNECTORS[target].format("items")
    found = {}
    for name, (body, _) in QUERIES.items():
        text = DECLARATIONS.format(connector=connector) + f"query {name}:\n{body}"
        emitted = cli.emit_sql(root, text, target)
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
def test_each_form_has_the_rows_of_the_oracle(
    tmp_path: Path,
    statements: Callable[[Path, str], dict[str, str]],
    rows: Callable[[dict[str, str]], dict[str, list[Row]]],
    target: str,
) -> None:
    found = rows(statements(tmp_path, target))
    assert {name: sorted(values, key=repr) for name, values in found.items()} == {
        name: sorted(oracle(), key=repr) for name, (_, oracle) in QUERIES.items()
    }


@pytest.mark.parametrize(
    ("body", "stages"),
    [
        # `k % 3` is a key's value, but `k` is a key too.
        (
            """\
    from items
    let r = k % 3
    group by k, r
    select:
        k
        n = count()
        together = sum(n) window()
    qualify k % 3 >= 2
""",
            [],
        ),
        # The window reads the field of `key` as `first`, which has a column.
        (
            """\
    from items
    let key = k
    group by key
    select:
        first = k
        key
        n = count()
        place = 1 + rank() window(order by key)
""",
            ["$windows$q"],
        ),
    ],
)
def test_a_query_has_the_stages_that_it_needs(
    tmp_path: Path, body: str, stages: list[str]
) -> None:
    connector = projects.CONNECTORS["postgres"].format("items")
    text = DECLARATIONS.format(connector=connector) + f"query q:\n{body}"
    emitted = cli.emit_sql(tmp_path, text, "postgres")
    assert emitted.code == 0, emitted
    assert sorted(set(re.findall(r"\$\w+\$\w+", emitted.text))) == stages


@pytest.mark.parametrize("target", ["postgres", "mysql"])
def test_a_file_states_the_same_statement_as_its_two_queries(
    tmp_path: Path, target: str
) -> None:
    """The short form is today's longer text: the stage's name is the only difference."""
    declarations = DECLARATIONS.format(
        connector=projects.CONNECTORS[target].format("items")
    )
    short = """\
query q:
    from items
    let r = k % 3
    group by r
    select:
        r
        total = sum(x)
        earlier = lag(sum(x)) window(order by r)
"""
    longer = """\
table grouped:
    from items
    let r = k % 3
    group by r
    select:
        r
        total = sum(x)

query q:
    from grouped
    select:
        r
        total
        earlier = lag(total) window(order by r)
"""
    staged = cli.emit_sql(tmp_path, declarations + short, target)
    assert staged.code == 0, staged
    both = cli.emit_sql(tmp_path, declarations + longer, target)
    assert both.code == 0, both
    assert "$groups$" in staged.text
    assert _named(staged.text) == _named(both.text[both.text.rindex("WITH ") :])


def _named(text: str) -> str:
    """A statement whose private stage takes the name of the longer form's table."""
    return text[text.index("WITH ") :].replace("$groups$q", "grouped").strip()


def test_a_having_keeps_no_test_behind_one_that_it_may_need(
    tmp_path: Path,
) -> None:
    """Those that compute nothing come first, and the others in the order of the author."""
    text = DECLARATIONS.format(
        connector=projects.CONNECTORS["postgres"].format("items")
    )
    query = """\
query q:
    from items
    group by k
    select:
        k
        total = sum(x)
        v = 100 / count(x)
    having {}
"""
    found = []
    for having in (
        "v < 90 and count(x) * 2 > 0 and v > 5 and total > 1 and max(x) > 7",
        "v < 90 and total > 1 and count(x) * 2 > 0 and v > 5",
        "v < 90 and v > 5 and total > 1",
        "v < 90 and -count(x) < 0 and total > 1",
    ):
        emitted = cli.emit_sql(tmp_path, text + query.format(having), "postgres")
        assert emitted.code == 0, emitted
        # Without the CASEs that repeat a test before a value, the innermost first, and their column.
        sql = re.sub(r'\n.* AS "__pietto_kept\d*"', "", emitted.text)
        while "CASE WHEN " in sql:
            head, _, guarded = sql.rpartition("CASE WHEN ")
            value = guarded.partition(" THEN ")[2]
            sql = head + value.replace(" ELSE NULL END", "", 1)
        tests = re.findall(r"HAVING|WHERE|[<>] \d+", sql)
        found.append(" ".join(tests))
    assert found == [
        "HAVING > 1 WHERE > 7 < 90 > 0 > 5",
        "HAVING > 1 < 90 WHERE > 0 > 5",
        "HAVING < 90 > 5 > 1",
        "HAVING > 1 < 90 WHERE < 0",
    ]


def _decimal_queries(tmp_path: Path, target: str, text: str) -> list[dict[str, Any]]:
    source = projects.source(
        target, "main.pietto", "items", {"g": "Int", "a": "Decimal?"}
    )
    if target == "sqlite":
        source["fields"][1]["representation"]["storage"] = {
            "kind": "sqlite_decimal_integer"
        }
    projects.write(tmp_path, {"main.pietto": text}, projects.contract(target, source))
    emitted = compile_all_sql(
        tmp_path, kind="query", dialect=target, emission_contract="contract.json"
    )
    batch = json.loads(emitted.document)
    assert batch["status"] == "VERIFIED", batch
    return batch["items"]


def test_a_group_average_beside_a_window_rounds_once(tmp_path: Path) -> None:
    """Only the grouped average of a single fraction stays exact across the window."""
    text = """\
shape Item:
    g: Int
    a: Decimal(6, 2) | None

source items: Item = sqlite.table("items")

query q:
    from items
    let w = window(partition by g)
    group by g
    select:
        g
        one = round(avg(a) * 0.06 * (max(g) / count() window w), 2)
        signed = round(-avg(a) * 0.06 * rank() window(order by g), 2)
        two = round(avg(a) + 0.02 / (12 * (max(g) / count() window w)), 2)
        guarded = round(abs(avg(a)) * 0.06 * count() window w, 2)
    order by g
"""
    [item] = _decimal_queries(tmp_path, "sqlite", text)
    database = sqlite3.connect(":memory:")
    database.execute("CREATE TABLE items (g INTEGER NOT NULL, a INTEGER)")
    database.executemany(
        "INSERT INTO items VALUES (?, ?)",
        [(1, 100), (1, None), (2, None)] + [(1, 0)] * 11,
    )
    rows = database.execute(item["document"]["sql"]).fetchall()
    database.close()
    # 1/12 * 0.06 is exactly half a cent. The terms in the 'two' output
    # round separately to 0.083333333333 + 0.001666666667 = 0.085.
    assert rows == [(1, "0.01", "-0.01", "0.09", "0.00"), (2, None, None, None, None)]


@pytest.mark.parametrize("target", projects.TARGETS)
def test_staged_averages_keep_the_digits_of_their_inputs(
    tmp_path: Path, target: str
) -> None:
    text = f"""\
shape Item:
    g: Int
    a: Decimal(6, 2) | None

source items: Item = {projects.CONNECTORS[target].format("items")}

query windows:
    from items
    let w = window(partition by g)
    group by g
    select:
        one = round(avg(a) * 0.06 * count() window w, 2)
        shifted = round(avg(a * 2) * 0.03 * count() window w, 2)
        guarded = round(avg(a if g == 1 else 0) * coalesce(max(a), 0) * count() window w, 2)
        written = round(sum(a) / nullif(count(a), 0) * 0.06 * count() window w, 2)
        directed = round(avg(a) * round(max(a), -6, "floor") * count() window w, 2)
        nested = round(avg(a) * round(avg(a), 2) * count() window w, 2)

query totals:
    from items
    group by g
    select:
        one = round(total(avg(a)) * 0.06 * max(g), 2)
        rounded = round(total(avg(a)) * round(max(a), 2), 2)
        carry = round(avg(a) * total(coalesce(round(max(a), 1), 0)), 2)
        fraction = round(total(avg(a)) * round(max(a) / 3, 2), 2)
        middle = round(total(avg(a)) * median(a), 2)
        interpolated = round(total(avg(a)) * quantile(a, 0.75), 2)
        converted = round(total(avg(a)) * Decimal(max(a)), 2)
        elapsed = round(total(avg(a)) * total_seconds(seconds(max(g))), 2)
"""
    # Four integer digits, 19 for the Int, a carry and two places. The
    # product a * 2 adds a digit. A written sum keeps its own wider type.
    assert {
        item["owner"]["name"]: [
            column["logical_type"]["parameters"]["precision"]
            for column in item["document"]["columns"]
        ]
        for item in _decimal_queries(tmp_path, target, text)
    } == {
        "windows": [26, 27, 30, 38, 32, 30],
        "totals": [26, 11, 12, 11, 11, 11, 11, 19],
    }
