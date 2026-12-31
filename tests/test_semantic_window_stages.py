"""Windows over computed values, windows inside an expression and arithmetic in `having`: what
`check` admits and refuses, with one answer for a single file and a project."""

from __future__ import annotations

from pathlib import Path

import pytest

import _pietto_cli_public as cli
from _pietto_semantic_messages import aggregate_argument

SOURCES = """\
shape Item:
    id: Int
    g: Text | None
    k: Int | None
    x: Int | None
    seen: Timestamp
    item_key = unique(id)

shape Part:
    pid: Int
    y: Int | None
    part_key = unique(pid)

source items: Item = postgres.table("items")

source parts: Part = postgres.table("parts")

"""
JOINED = """\
query q:
    from items
    inner join parts on items.k == parts.pid
"""


def _found(tmp_path: Path, body: str) -> list[tuple[str, str, int, int]]:
    """The one answer of both modes, with lines counted from the start of `body`."""
    text = SOURCES + body
    project = cli.project(tmp_path, {"main.pietto": text})
    runs = (
        cli.check(tmp_path, text),
        cli.run("check", "--project", project, "--format", "json"),
    )
    single, explicit = (
        [
            (
                item["code"],
                item["message"],
                item["location"]["line"] - SOURCES.count("\n"),
                item["location"]["column"],
            )
            for item in run.json["diagnostics"]
        ]
        for run in runs
    )
    assert single == explicit
    return single


GROUPED = """\
query q:
    from items
    let r = k % 3
    group by r, g
    select:
        r
        name = g
        n = count()
        total = sum(x)
"""
ROWS = """\
query q:
    from items
    let doubled = x * 2
    select:
        id
"""


# A function that gives its argument back.
DEF = "def own(a: {0}) -> {0}:\n    return a\n"
# The key `l0` is the value of `abs(x)`, and `x` is the count of each group.
HIDDEN = """\
query q:
    from items
    let l0 = abs(x)
    group by l0
    select:
        x = count()
"""
TWO_MEANINGS = (
    "Ambiguous field: x is both the input field items.x and a SELECT output; give the "
    "output another name"
)
UNNAMED = "Computed projection requires an explicit alias"
# `second` and `size` have no column of their own below the windows.
SECOND = """\
query q:
    from items
    group by k
    select:
        first = k
        k
        second = k
        n = count()
        size = count()
        v = 1 + rank() window(order by n)
"""
MATCHED = """\
query q:
    from items
    where x > 0 and not any(p.pid == items.k and p.y > 1 for p in parts)
"""


@pytest.mark.parametrize(
    "body",
    [
        GROUPED + "        w = rank() window(partition by r order by total, g)\n",
        GROUPED + "        w = rank() window(partition by k % 3 order by g)\n",
        GROUPED + "        w = lag(r) window(order by r, g)\n",
        GROUPED + "        w = sum(r) window(partition by upper(g))\n",
        GROUPED + "        w = rank() window(order by sum(x) desc, max(id))\n",
        GROUPED + "        w = Float(sum(x)) / Float(sum(sum(x)) window())\n",
        GROUPED + "        w = sum(x) - lag(total) window(order by r, name)\n",
        GROUPED + "        w = rank() window(order by n)\n    qualify n * w > 2\n",
        GROUPED
        + "        w = rank() window(order by n)\n    qualify r > 1 and w < 3\n",
        GROUPED + "    qualify sum(x) > 1 and rank() window(order by n) < 3\n",
        GROUPED + "    having total + r > 3\n",
        GROUPED + "    having sum(x) > 1 and avg(x) * 2 > n and g is not None\n",
        GROUPED + '    having upper(name) in ("A", "B") or 1 <= n <= 3\n',
        ROWS + "        w = x - lag(x) window(order by id)\n",
        ROWS + '        w = "low" if rank() window(order by x) > 3 else g\n',
        ROWS + "        w = coalesce(lag(x) window(order by id), 0)\n",
        ROWS + "        w = lag(doubled, 1, 0) window(order by id)\n",
        ROWS + "        w = first_value(x + 1) window(partition by g order by id)\n",
        ROWS + "        w = avg(doubled) window(partition by g)\n",
        ROWS + '        w = sum(x if g == "a" else 0) window(partition by g)\n',
        ROWS + "        w = count(x > 1) window(partition by g)\n",
        MATCHED
        + "    select:\n        id\n        w = x - lag(x) window(order by id)\n",
        MATCHED + "    group by g\n    select:\n        g\n        n = count()\n"
        "    having 2 * sum(x) > n\n",
        ROWS + "        w = max(len(g)) window(order by doubled)\n",
        ROWS + "    qualify x > avg(x) window() * 1.5\n",
        ROWS + "        w = sum(x) window(order by k range 2 preceding)\n",
        # A second name of one value, a constant and a `let` that renames a field.
        GROUPED
        + "        same = total\n    having same > 1 and n * 2 > 1\n".replace(
            "same = total", "same = sum(x)"
        ),
        GROUPED + "        also = g\n        least = 10\n"
        '    having also != "a" and total > least and n * 2 > 1\n',
        # The same tests beside a window that only an expression needs a stage for.
        GROUPED + "        also = g\n        least = 10\n"
        "        w = 1 + rank() window(order by name)\n"
        '    having also != "a" and total > least\n',
        "query q:\n    from items\n    let j = k\n    select:\n        id\n"
        "        w = min(j) window(partition by g)\n"
        "        v = x - max(j) window(partition by g)\n",
        JOINED + "    let j = parts.y\n    select:\n        items.id\n"
        "        w = max(j) window(partition by g)\n",
        # An aggregate window reads a selected key over a JOIN by its qualified name.
        JOINED + "    group by parts.y\n    select:\n        parts.y\n"
        "        n = count(items.id)\n        w = max(parts.y) window()\n"
        "        v = parts.y - max(parts.y) window()\n",
        # A key that an output's name hides is still what `select` reads.
        "query q:\n    from items\n    group by x\n    select:\n        x = count()\n"
        "        w = x - rank() window(order by count())\n",
        # A `let` name for a field reads an output of that field under any name.
        "query q:\n    from items\n    let key = k\n    group by k\n    select:\n"
        "        first = k\n        w = 1 + rank() window(order by count())\n    order by key\n",
        # A test that calls a relationship with whole rows.
        "relationship part_of(item: Item, part: Part):\n    item.k == part.pid\n\n"
        "query q:\n    from items\n    where any(part_of(items, p) for p in parts)\n"
        "    select:\n        id\n        w = x - lag(x) window(order by id)\n",
        # No clause reads the relation of a test between JOINs, so `y` is the output alone.
        "query q:\n    from items\n    where any(p.y == items.k for p in parts)\n"
        "    let other = items\n    inner join other on items.id == other.id\n"
        "    select:\n        items.id\n        y = other.x\n"
        "        w = items.x - lag(items.x) window(order by items.id)\n    order by y\n",
        DEF.format("Int | None")
        + ROWS
        + "        w = own(lag(x) window(order by id))\n",
        # A window that reads the second name of a value: as a key or an argument, through a
        # named window, in `qualify`, and by the name of a `let` or the key's qualified name.
        SECOND + "        w = rank() window(order by second)\n",
        SECOND + "        w = lag(size) window(order by k)\n",
        SECOND + "        w = max(items.k) window()\n",
        SECOND + "    qualify rank() window(order by size, k) < 3\n",
        SECOND.replace(
            "    group by", "    let w = window(order by second)\n    group by"
        )
        + "        w = rank() window w\n",
        # A named window that no call reads, based on one that a call reads, and a call that
        # reads one based on a later one.
        "query q:\n    from items\n    let w = window(order by id)\n    let v = window w\n"
        "    select:\n        id\n        w1 = lag(x + 1) window w\n",
        "query q:\n    from items\n    let v = window w\n    let w = window(order by id)\n"
        "    select:\n        id\n        w1 = lag(x + 1) window v\n",
        "query q:\n    from items\n    let key = k\n    group by k\n    select:\n"
        "        x = k\n        second = k\n        n = count()\n"
        "        v = 1 + rank() window(order by n)\n        w = rank() window(order by key)\n",
        "query q:\n    from items\n    let key = k\n    group by key\n    select:\n"
        "        first = k\n        key\n        n = count()\n"
        "        v = 1 + rank() window(order by n)\n        w = count(key) window()\n",
        # Two outputs of the field that a `let` of a window or of `qualify` names.
        *(
            JOINED + "    let key = x\n    group by key\n    select:\n"
            "        first = key\n        second = key\n        n = count()\n"
            f"        w = {window}\n"
            for window in (
                "max(key) window()",
                "rank() window(order by key)",
                "count() window(partition by key)",
                "count() window()\n    qualify key > 1",
            )
        ),
        # `qualify` reads a selected `let` name over a JOIN.
        JOINED + "    let key = x\n    group by key\n    select:\n        key\n"
        "        n = count()\n        w = rank() window(order by n)\n    qualify key > 1\n",
        # The first output of the field has the name of another one.
        "query q:\n    from items\n    let key = k\n    group by key\n    select:\n"
        "        id = k\n        second = key\n        n = count()\n"
        "        w = rank() window(order by key)\n",
        "query q:\n    from items\n    let key = k\n    group by key\n    select:\n"
        "        id = k\n        n = count()\n        w = count() window()\n"
        "    qualify key > 1\n",
        # `qualify` writes out the value of a computed key, and nothing else needs a stage.
        "query q:\n    from items\n    let next = k + 1\n    group by next\n    select:\n"
        "        next\n        n = count()\n        w = sum(n) window()\n"
        "    qualify k + 1 > 2 and w > 3\n",
    ],
)
def test_a_query_computes_around_its_windows_and_groups(
    tmp_path: Path, body: str
) -> None:
    assert _found(tmp_path, body) == []


@pytest.mark.parametrize("name", ["l0", "kk"])
@pytest.mark.parametrize("value", ["items.x", "items.x + parts.y"])
@pytest.mark.parametrize(
    "window",
    [
        "max({}) window(order by aa)",
        "max(aa) window(order by {})",
        "max(aa) window(partition by {})",
    ],
)
def test_a_window_reads_a_selected_let_key_over_a_join(
    tmp_path: Path, name: str, value: str, window: str
) -> None:
    """By the name of the output and by the name of the `let`."""
    output = "l0" if name == "l0" else "kk = l0"
    for read in {name, "l0"}:
        body = (
            JOINED + f"    let l0 = {value}\n    group by parts.y, l0\n    select:\n"
            f"        aa = parts.y\n        {output}\n        mm = min(items.id)\n"
        )
        assert _found(tmp_path, body + f"        w = {window.format(read)}\n") == []
        assert (
            _found(tmp_path, body + f"    qualify {window.format(read)} == 1\n") == []
        )


NOT_A_KEY = (
    "Grouped projection is not a GROUP BY key: x; add x to `group by`, or select an "
    "aggregate of it, such as `max(x)`"
)
NO_WINDOW = (
    "a window function cannot stand in an aggregate; select it with its `window` "
    "specification under a name in one query and `sum` that name in another that reads it "
    "with `from`"
)
IN_AN_AGGREGATE = (
    "A window call cannot stand inside sum(): select the window under a name in one "
    "query, and write sum() over that name in another that reads it with `from`"
)


@pytest.mark.parametrize(
    ("body", "expected"),
    [
        (
            ROWS + "        w = sum(lag(x) window(order by id))\n",
            [("PIE-S2103", IN_AN_AGGREGATE, 6, 17)],
        ),
        # Without its `window` the call has no type, which is not what to repair.
        (
            GROUPED + "        w = sum(lag(x))\n",
            [("PIE-S2315", aggregate_argument("sum", NO_WINDOW), 10, 13)],
        ),
        (
            GROUPED + "        w = rank() window(order by x)\n",
            [("PIE-S2318", NOT_A_KEY, 10, 36)],
        ),
        (
            GROUPED.replace("let r = k % 3", "let r = k % 3\n    let m = x + 1")
            + "        w = rank() window(order by m)\n",
            [("PIE-S2102", "Unknown field: m; m is not a GROUP BY key", 11, 36)],
        ),
        (
            GROUPED + "    having x + 1 > 2\n",
            [("PIE-S2318", NOT_A_KEY, 10, 12)],
        ),
        (
            GROUPED.replace("let r = k % 3", "let r = k % 3\n    let m = x + 1")
            + "    having m + 1 > 2\n",
            [("PIE-S2102", "Unknown field: m; m is not a GROUP BY key", 11, 12)],
        ),
        (
            ROWS + "        w = x\n        w = rank() window(order by id)\n"
            "        v = 1 + rank() window(order by id)\n",
            [("PIE-S2305", "Duplicate projection field: w", 7, 9)],
        ),
        (
            GROUPED + "    having total + 1\n",
            [
                (
                    "PIE-S2202",
                    "Expected Bool expression in having clause; a condition is a test: write `x != 0`",
                    10,
                    12,
                )
            ],
        ),
        (
            ROWS + "    qualify lag(x) window(order by id) + 1\n",
            [
                (
                    "PIE-S2202",
                    "Expected Bool expression in qualify clause; a condition is a test: write `x != 0`",
                    6,
                    13,
                )
            ],
        ),
        (
            ROWS
            + "        w = rank() window(order by x)\n        v = lag(w) window(order by id)\n",
            [
                (
                    "PIE-S2102",
                    "Unknown field: w; w is a SELECT output, and a window over the rows "
                    "reads fields and `let` names: read `w` in a query that reads this "
                    "one with `from`",
                    7,
                    17,
                )
            ],
        ),
        (
            ROWS + "        w = lag(1 + 2) window(order by id)\n",
            [
                (
                    "PIE-S2104",
                    "Invalid arguments for function lag: value must be a direct field or "
                    "Bool, Text, Int, Float, Decimal, or NULL literal",
                    6,
                    13,
                )
            ],
        ),
        (
            HIDDEN + "        w = rank() window(order by abs(x))\n",
            [("PIE-S2102", TWO_MEANINGS, 7, 40)],
        ),
        (
            HIDDEN + "    qualify rank() window(order by l0) < abs(x)\n",
            [("PIE-S2102", TWO_MEANINGS, 7, 46)],
        ),
        (
            "query q:\n    from items\n    group by x\n    select:\n        x = count()\n"
            "        w = 1 + rank() window(order by count())\n    qualify x > 1\n",
            [
                (
                    "PIE-S2102",
                    TWO_MEANINGS.replace("give", "write items.x, or give"),
                    7,
                    13,
                )
            ],
        ),
        (
            GROUPED + "        w = n - lag(n) window(order by g)\n",
            [("PIE-S2102", "Unknown field: n", 10, 13)],
        ),
        (
            GROUPED + "        sum(k)\n    having sum(x) + 1 > 2\n",
            [
                (
                    "PIE-S2313",
                    "Aggregate sum() projection requires an explicit alias",
                    10,
                    9,
                )
            ],
        ),
        (
            GROUPED + "        k % 3\n        w = 1 + rank() window(order by r)\n",
            [("PIE-S2304", UNNAMED, 10, 9)],
        ),
        (
            ROWS + "        lag(x) window(order by id)\n"
            "        w = x - lag(x) window(order by id)\n",
            [
                (
                    "PIE-S2103",
                    "Unsupported window computation for function lag: requires a direct "
                    "selected output alias",
                    6,
                    9,
                )
            ],
        ),
        (
            DEF.format("Text") + ROWS + "        w = own(rank() window(order by id))\n",
            [
                (
                    "PIE-S2395",
                    "Invalid argument for def own at position 1 (a): expected Text, "
                    "got Int",
                    8,
                    13,
                )
            ],
        ),
        (
            "query q:\n    from items\n    let l0 = k\n    group by l0\n    select:\n"
            "        l0\n        k = count()\n        w = rank() window(order by l0)\n"
            "        v = 1 + rank() window(order by k)\n",
            [("PIE-S2102", TWO_MEANINGS.replace("x", "k"), 9, 40)],
        ),
        (
            JOINED + "    select:\n        items.id\n"
            "        w = g - lag(g) window(order by items.id)\n",
            [
                (
                    "PIE-S2105",
                    "Invalid operands for operator -: expected numeric operands",
                    6,
                    13,
                )
            ],
        ),
    ],
    ids=[
        "a window in an aggregate",
        "a window call without its window in an aggregate",
        "a field that is no key",
        "a let that is no key",
        "having over a field that is no key",
        "having over a let that is no key",
        "one name of two outputs",
        "having that is no test",
        "qualify that is no test",
        "a window over a window",
        "a constant value",
        "a key by its value in a window, where an output hides its field",
        "a key by its value in qualify, where an output hides its field",
        "a key in qualify, where an output hides its field",
        "an output beside a window",
        "an aggregate without a name",
        "a key's value without a name",
        "a window without a name",
        "an argument of another type",
        "an output with a key's field name beside a window over that key",
        "a type error over a JOIN",
    ],
)
def test_what_has_no_one_value_in_its_row_is_refused(
    tmp_path: Path, body: str, expected: list[tuple[str, str, int, int]]
) -> None:
    assert _found(tmp_path, body) == expected


NAME = "Let binding conflicts with projection output name: "


@pytest.mark.parametrize(
    ("outputs", "conflicts"),
    [
        (["a = k", "y = k"], [("y", 3)]),
        (["y = 7"], [("y", 3)]),
        (["y = y"], [("y", 3)]),
        (["y = x - lag(x) window(order by id)"], [("y", 3)]),
        (["y = 7", "a = k", "z = k"], [("y", 3), ("z", 4)]),
        (["y", "z"], []),
    ],
)
@pytest.mark.parametrize("clause", ["", "    qualify y > 5\n", "    order by y, id\n"])
def test_a_let_and_an_output_never_share_a_name(
    tmp_path: Path, outputs: list[str], conflicts: list[tuple[str, int]], clause: str
) -> None:
    """Also where the output has no column of its own in the query that keeps the `let`s."""
    body = (
        "query q:\n    from items\n    let y = x + 1\n    let z = x + 2\n    select:\n        id\n"
        + "".join(f"        {output}\n" for output in outputs)
        + "        d = x - lag(x) window(order by id)\n"
        + clause
    )
    assert _found(tmp_path, body) == [
        ("PIE-S2329", NAME + name, line, 5) for name, line in conflicts
    ]


@pytest.mark.parametrize(
    ("name", "group", "value"),
    [
        ("rank", "", "rank() window(order by id) + 1"),
        ("lag_x", "", "coalesce(lag(x) window(order by id), 0)"),
        ("sum_x", "", "x - sum(x) window(partition by g)"),
        ("count", "    group by g\n", "count() / total(count())"),
        ("sum_x", "    group by g\n", "sum(x) / total(sum(x))"),
        ("count", "    group by rollup(g)\n", "count() + 1"),
        ("sum_x", "    group by rollup(g)\n", "sum(x) + 1"),
    ],
)
@pytest.mark.parametrize("read", [False, True])
def test_a_let_may_have_the_name_of_a_column_that_no_output_has(
    tmp_path: Path, name: str, group: str, value: str, read: bool
) -> None:
    """The query that computes the value below another one keeps the `let`s beside its columns."""
    shown = f"        y = max({name})\n" if group else f"        y = {name}\n"
    body = (
        f"query q:\n    from items\n    let {name} = k * 2\n{group}    select:\n"
        f"        d = {value}\n" + (shown if read else "")
    )
    assert [item for item in _found(tmp_path, body) if item[0] != "PIE-S2106"] == []


def test_a_let_and_an_output_over_groups_never_share_a_name(tmp_path: Path) -> None:
    """The window alone needs the stage."""
    body = (
        "query q:\n    from items\n    let y = x + 1\n    group by k\n    select:\n        k\n"
        "        y = 7\n        n = count()\n        w = max(y) window()\n"
    )
    assert _found(tmp_path, body) == [("PIE-S2329", NAME + "y", 3, 5)]


@pytest.mark.parametrize("window", ["", "1 + "], ids=["whole", "split"])
@pytest.mark.parametrize("value", ["max(items.id)", "count()", "items.x"])
@pytest.mark.parametrize(
    ("name", "expected"),
    [
        (
            "y",
            (
                "PIE-S2102",
                "Ambiguous field: y is both the input field parts.y and a SELECT output; "
                "give the output another name",
            ),
        ),
        ("k", ("PIE-S2335", "Ambiguous field: k; write items.k or other.k")),
    ],
    ids=["one input", "two inputs"],
)
def test_qualify_over_the_groups_of_a_join_reads_a_hiding_output_in_a_project(
    tmp_path: Path, name: str, expected: tuple[str, str], value: str, window: str
) -> None:
    """One rule, whether the query needs stages or not: a file refuses the name."""
    text = SOURCES + (
        "query q:\n    from items\n    let other = items\n"
        "    inner join other on items.k == other.id\n"
        "    inner join parts on items.k == parts.pid\n    group by items.x\n    select:\n"
        f"        {name} = {value}\n        key = items.x\n        n = min(items.id)\n"
        f"        w = {window}rank() window(order by n)\n    qualify {name} > 1\n"
    )
    project = cli.project(tmp_path, {"main.pietto": text})
    assert cli.run("check", "--project", project).code == 0
    (found,) = cli.check(tmp_path, text).json["diagnostics"]
    assert (found["code"], found["message"]) == expected


@pytest.mark.parametrize("name", ["k = other.k", "k = y"])
@pytest.mark.parametrize("clause", ["order by k", "qualify k > 1"])
def test_a_name_of_two_inputs_and_an_output_is_ambiguous(
    tmp_path: Path, name: str, clause: str
) -> None:
    """As in the query with a window alone, although the last stage has one column `k`."""
    body = (
        "query q:\n    from items\n    let other = items\n"
        "    inner join other on items.k == other.id\n"
        "    inner join parts on items.k == parts.pid\n    select:\n        items.id\n"
        f"        {name}\n        w = items.x - lag(items.x) window(order by items.id)\n"
        f"    {clause}\n"
    )
    ((code, message, line, column),) = _found(tmp_path, body)
    assert (code, line, column) == ("PIE-S2335", 10, clause.index(" k") + 6)
    assert message == "Ambiguous field: k; write items.k or other.k"


@pytest.mark.parametrize("item", ["rank() window(order by id)", "id"])
def test_a_cycle_names_the_authored_relations(tmp_path: Path, item: str) -> None:
    body = (
        "table a:\n    from b\n    select:\n        id\n"
        f"        w = 1 + {item}\n\ntable b:\n    from a\n    select id\n"
    )
    assert [item[:2] for item in _found(tmp_path, body)] == [
        ("PIE-S2302", "Relation cycle detected: a -> b -> a")
    ]


def test_an_error_below_a_window_is_reported_once(tmp_path: Path) -> None:
    """No later part of the query reports a value that has an error of its own."""
    body = """\
query q:
    from items
    let bad = g + 1
    group by k
    select:
        k
        part = k - lag(k) window(order by k)
query r:
    from items
    let bad = g - 1
    select:
        id
        part = x - lag(bad) window(order by id)
"""
    # The hidden window's private name is near the output's.
    hidden = (
        "query q:\n    from items\n    group by k\n    select:\n        k\n"
        "        n = count()\n        r = 1 + rank() window(order by k)\n"
        "    qualify rank() window(order by nope, k) < 3\n"
    )
    assert _found(tmp_path, hidden) == [("PIE-S2102", "Unknown field: nope", 8, 36)]
    # The named window reads a key that no output selects.
    named = (
        "query q:\n    from items\n    let l0 = k\n    let nw = window(partition by l0)\n"
        "    group by l0\n    select:\n        n = count()\n        x = sum(id)\n"
        "        size = count() window nw\n    qualify x > 0\n"
    )
    assert _found(tmp_path, named) == [("PIE-S2102", TWO_MEANINGS, 10, 13)]
    assert [item[:1] + item[2:] for item in _found(tmp_path, body)] == [
        ("PIE-S2105", 3, 15),
        ("PIE-S2320", 4, 5),
        ("PIE-S2105", 10, 15),
    ]


@pytest.mark.parametrize(
    ("first", "body", "modes"),
    [
        (
            "abs(0 - 1)",
            "    select:\n        id\n        w = a15 + rank() window(order by id)\n",
            {"file": (21, 13), "project": (21, 13)},
        ),
        # A project reads no `let` that is no key there, and a file keeps the `any`.
        (
            "k + 1",
            "    group by k\n    select:\n        k\n        n = count()\n"
            "        w = 1 + rank() window(order by k)\n    qualify a15 > 0\n",
            {"file": (24, 13)},
        ),
        (
            "k + 1",
            "    where any(p.pid == a15 for p in parts)\n    select:\n        id\n"
            "        w = x - lag(x) window(order by id)\n",
            {"project": (19, 24)},
        ),
    ],
    ids=["a constant", "qualify", "an existence test"],
)
def test_a_value_too_long_to_write_out_is_refused(
    tmp_path: Path, first: str, body: str, modes: dict[str, tuple[int, int]]
) -> None:
    """Each `let` reads the one before it twice."""
    lets = "".join(f"    let a{i} = a{i - 1} + a{i - 1}\n" for i in range(1, 16))
    text = SOURCES + f"query q:\n    from items\n    let a0 = {first}\n{lets}{body}"
    for mode, (line, column) in modes.items():
        if mode == "file":
            run = cli.check(tmp_path, text)
        else:
            project = cli.project(tmp_path, {"main.pietto": text})
            run = cli.run("check", "--project", project, "--format", "json")
        (found,) = run.json["diagnostics"]
        assert (found["code"], found["message"]) == (
            "PIE-S2328",
            "Expression exceeds the single-file let inline expansion limit of 100000 "
            "expression nodes after inlining the let bindings it reads",
        )
        at = found["location"]
        assert (at["line"] - SOURCES.count("\n"), at["column"]) == (line, column)


def test_the_levels_of_a_value_that_is_written_out_have_the_limit_of_a_file(
    tmp_path: Path,
) -> None:
    """Each `let` reads the one before it, which gives it two levels more."""
    for last, codes in ((382, []), (383, ["PIE-S2328"])):
        lets = "".join(f"    let a{i} = a{i - 1} + 1\n" for i in range(1, last + 1))
        for window in ("rank()", "1 + rank()"):
            text = (
                f"{SOURCES}query q:\n    from items\n    let a0 = k + 1\n{lets}"
                "    group by k\n    select:\n        k\n        n = count()\n"
                f"        w = {window} window(order by k)\n    qualify a{last} > 0\n"
            )
            found = cli.check(tmp_path, text).json["diagnostics"]
            assert [item["code"] for item in found] == codes, (last, window)
            for item in found:
                assert "limit of 768 nested levels after inlining" in item["message"]


def test_a_project_takes_no_any_value_beside_such_a_window(tmp_path: Path) -> None:
    text = (
        SOURCES
        + ROWS
        + "        hit = any(p.pid == items.k for p in parts)\n        w = 1 + rank() window(order by id)\n"
    )
    assert cli.check(tmp_path, text).code == 0
    project = cli.project(tmp_path, {"main.pietto": text})
    (found,) = cli.run("check", "--project", project, "--format", "json").json[
        "diagnostics"
    ]
    assert found["code"] == "PIE-S2103"
    assert (
        "a relation of a project's own query takes no `any` value" in found["message"]
    )


STEP = "        w = x - lag(x) window(order by id)\n"
LATERAL = """\
query q:
    let near:
        capture items
        from parts
        where parts.y == items.k
        select pid
    from items
"""


@pytest.mark.parametrize(
    ("body", "why"),
    [
        (
            LATERAL + "    where exists near\n    select:\n        id\n" + STEP,
            "only the query itself can read a relation `let` with `capture`",
        ),
        (
            # The join of the alias is the one read of `near`, which may take its ORDER BY.
            LATERAL.replace(
                "        select pid\n",
                "        select pid\n        order by pid\n        limit 1\n",
            )
            + "    let n = near\n    left join n on True\n    select:\n        items.id\n"
            "        w = x - lag(x) window(order by items.id)\n",
            "only the query itself can read a relation `let` with `capture`",
        ),
        (
            LATERAL.replace("        capture items\n", "").replace(
                "        where parts.y == items.k\n", ""
            )
            + "    select:\n        id\n        found = collect near\n"
            + STEP,
            "only the query itself can `collect`",
        ),
        (
            "query q:\n    from items\n    let last = items\n"
            "    asof left join last on items.id == last.id and items.seen >= last.seen\n"
            "    select:\n        items.id\n"
            "        w = last.x - lag(last.x) window(order by items.id)\n",
            "only a table or query without relation lets takes an asof JOIN",
        ),
        (
            "query q:\n    from items\n"
            "    where any(p.y == x and any(o.pid == p.pid for o in parts) for p in parts)\n"
            "    select:\n        id\n" + STEP,
            "a relation of a project's own query takes no `any` value",
        ),
        (
            "query q:\n    from items\n    let parts = k\n"
            "    where any(p.pid == parts for p in parts)\n    select:\n        id\n"
            + STEP,
            "a relation of a project's own query takes no `any` value",
        ),
    ],
    ids=[
        "capture",
        "capture by an alias",
        "collect",
        "asof",
        "a nested any",
        "a let of a relation's name",
    ],
)
def test_what_only_a_project_query_itself_can_read_names_the_other_queries(
    tmp_path: Path, body: str, why: str
) -> None:
    project = cli.project(tmp_path, {"main.pietto": SOURCES + body})
    (found,) = cli.run("check", "--project", project, "--format", "json").json[
        "diagnostics"
    ]
    assert (found["code"], found["message"]) == (
        "PIE-S2103",
        "A window over computed values, or inside an expression, needs a query of its "
        f"own, and {why}: compute the values in one query, take the windows in another "
        "that reads it with `from`, and compute over them in a third",
    )


@pytest.mark.parametrize("window", ["", "x - "], ids=["whole", "split"])
@pytest.mark.parametrize(
    ("reader", "code", "message"),
    [
        ("", "PIE-S2359", "Let relation near is never read."),
        (
            "    let far:\n        from near\n        select pid\n",
            "PIE-S2370",
            "Let near with capture lines can be read only once, by exists, scalar, in, "
            "collect or a join in the body of q.",
        ),
    ],
    ids=["unread", "read by another let"],
)
def test_a_capture_that_the_query_does_not_read_has_its_own_error(
    tmp_path: Path, reader: str, code: str, message: str, window: str
) -> None:
    where = "    where exists far\n" if reader else ""
    body = LATERAL.replace("    from items\n", reader + "    from items\n" + where) + (
        f"    select:\n        id\n        w = {window}lag(x) window(order by id)\n"
    )
    project = cli.project(tmp_path, {"main.pietto": SOURCES + body})
    found = cli.run("check", "--project", project, "--format", "json").json
    assert [(item["code"], item["message"]) for item in found["diagnostics"]] == [
        (code, message)
    ]


@pytest.mark.parametrize(
    ("clause", "expected"),
    [
        (
            "qualify exists near and w > 1",
            (
                "PIE-S2349",
                "EXISTS relation reference is available only in WHERE and in the SELECT of an "
                "ungrouped query, not in QUALIFY.",
            ),
        ),
        (
            "order by x - scalar near.pid, id",
            (
                "PIE-S2348",
                "Scalar relation read is available only in WHERE and in the SELECT of an "
                "ungrouped query, not in ORDER BY.",
            ),
        ),
    ],
)
@pytest.mark.parametrize("window", ["", "1 + "], ids=["whole", "split"])
def test_no_stage_reads_a_relation_where_the_query_may_not(
    tmp_path: Path, clause: str, expected: tuple[str, str], window: str
) -> None:
    body = (
        "query q:\n    let near:\n        from parts\n        select:\n"
        "            pid = max(pid)\n    from items\n    select:\n        id\n"
        f"        w = {window}lag(x) window(order by id)\n    {clause}\n"
    )
    project = cli.project(tmp_path, {"main.pietto": SOURCES + body})
    found = cli.run("check", "--project", project, "--format", "json").json
    assert [(item["code"], item["message"]) for item in found["diagnostics"]] == [
        expected
    ]


def test_qualify_over_a_collected_list_has_its_own_error(tmp_path: Path) -> None:
    body = (
        "query q:\n    let near:\n        from parts\n        select pid\n        order by pid\n"
        "    from items\n    select:\n        id\n        found = collect near\n"
        "        w = row_number() window(order by id)\n    qualify found\n"
    )
    project = cli.project(tmp_path, {"main.pietto": SOURCES + body})
    found = cli.run("check", "--project", project, "--format", "json").json
    assert [item["code"] for item in found["diagnostics"]] == ["PIE-S2805"]


def test_a_split_query_takes_a_let_over_a_collected_list(tmp_path: Path) -> None:
    """Its values are expanded, but the list that a generator names keeps its spelling."""
    body = (
        "query lists:\n    let near:\n        from parts\n        select pid\n"
        "        order by pid\n    from items\n    select:\n        id\n"
        "        nested = collect near\n\n"
        "query q:\n    from lists\n"
        "    let found = sum(1 for o in lists.nested if o.pid > 3)\n    select:\n"
        "        id\n        found\n        w = 1 + count() window()\n"
    )
    project = cli.project(tmp_path, {"main.pietto": SOURCES + body})
    found = cli.run("check", "--project", project, "--format", "json").json
    assert [item["code"] for item in found["diagnostics"]] == ["PIE-S2805"]


def test_a_split_query_keeps_what_one_mode_alone_takes(tmp_path: Path) -> None:
    """A file's `qualify` reads a `let` over the keys, and a project orders by a constant `let`."""
    window = "        w = 1 + rank() window(order by count())\n"
    qualified = (
        "query q:\n    from items\n    let name = upper(g)\n    group by g\n    select:\n"
        f'        g\n{window}    qualify name == "A" and w < 3\n'
    )
    assert cli.check(tmp_path, SOURCES + qualified).codes == []
    ordered = (
        "query q:\n    from items\n    let place = 1\n    select:\n        id\n"
        "        w = 1 + rank() window(order by id)\n    order by place, id\n"
    )
    project = cli.project(tmp_path, {"main.pietto": SOURCES + ordered})
    assert cli.run("check", "--project", project).code == 0


def test_explain_shows_the_private_relations_of_a_query(tmp_path: Path) -> None:
    text = SOURCES + GROUPED + "        w = rank() window(partition by r order by g)\n"
    name = cli.source(tmp_path, text).name
    document = cli.run("explain", name, "--format", "json", cwd=tmp_path).json
    names = [item["name"] for item in document["metadata"]["relations"]]
    assert names == ["$groups$q", "q"]


def test_a_private_relation_keeps_its_name_below_new_declarations(
    tmp_path: Path,
) -> None:
    """A name that another declaration has too, or that is long, gives way to the place."""
    body = ROWS + "        w = 1 + rank() window(order by id)\n"
    long = "q" * 55
    upper = body.replace("query q", "query Q")

    def stages(text: str) -> set[str]:
        name = cli.source(tmp_path, SOURCES + text).name
        document = cli.run("explain", name, "--format", "json", cwd=tmp_path).json
        return {
            item["name"]
            for item in document["metadata"]["relations"]
            if item["name"].startswith("$")
        }

    assert stages(body) == {"$windows$q"}
    first = "query p:\n    from items\n    select id\n\n"
    assert stages(first + body) == {"$windows$q"}
    assert stages(body + "\n" + upper) == {"$windows$4", "$windows$5"}
    assert stages(body.replace("query q", f"query {long}")) == {"$windows$4"}
