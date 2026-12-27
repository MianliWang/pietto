from __future__ import annotations

from unittest.mock import ANY
import json
from pathlib import Path

import pytest

from _pietto_semantic_messages import aggregate_argument, untyped
import pietto.cli as cli


DEF_HEAD = (
    "shape Row:\n"
    "    id: Int\n"
    "    n: Int | None\n"
    "    text: Text\n"
    "    row_key = unique(id)\n"
    "shape Other:\n"
    "    id: Int\n"
    "    row_id: Int\n"
    "    label: Text | None\n"
    'source rows: Row = postgres.table("rows")\n'
    'source others: Other = postgres.table("others")\n'
    "def pos(x: Int) -> Bool | None: return x > 0\n"
    "def idi(x: Int) -> Int: return x\n"
    "def idt(x: Text) -> Text: return x\n"
)
# The first line written after DEF_HEAD.
DEF_LINE = 15


def _def_check(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], files: dict[str, str]
) -> list[tuple[str, str, int, int, str]]:
    root = tmp_path / "project"
    _write(
        root, "pietto.toml", 'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n'
    )
    for name, source in files.items():
        _write(root, name, source)
    code = cli.main(["check", "--project", str(root), "--format", "json"])
    diagnostics = json.loads(capsys.readouterr().out)["diagnostics"]
    assert code == (1 if diagnostics else 0)
    return [
        (
            d["code"],
            d["location"]["path"],
            d["location"]["line"],
            d["location"]["column"],
            d["message"],
        )
        for d in diagnostics
    ]


def test_a_def_belongs_to_its_module(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    exported = DEF_HEAD + "export (\n    source rows,\n    table pos)\n"
    caller = (
        'from "a.pietto" import (\n    source rows)\n'
        "table t:\n    from rows\n    where pos(id)\n    select:\n        id\n"
    )
    assert _def_check(tmp_path, capsys, {"a.pietto": exported, "b.pietto": caller}) == [
        (
            "PIE-S2704",
            "a.pietto",
            DEF_LINE + 2,
            11,
            "Unknown export binding: table pos",
        ),
        (
            "PIE-S2103",
            "b.pietto",
            5,
            11,
            "Unknown function: pos; pos is a def declared but not exported by "
            "a.pietto: export it there with export def pos, then import it with "
            'from "a.pietto" import def pos',
        ),
    ]


def _uncallable(path: str, line: int, column: int, name: str, kind: str):
    return (
        "PIE-S2103",
        path,
        line,
        column,
        f"Unknown function: {name}; {name} is a {kind}, which cannot be called; "
        "write a `def` instead",
    )


def test_a_call_of_a_modules_own_constraint_or_derive_says_it_cannot_be_called(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    declared = DEF_HEAD + (
        "constraint valid(x: Text) -> Bool:\n"
        '    return x like "%a%"\n'
        "derive normalized(x: Text) -> Text:\n"
        "    return lower(x)\n"
        "export (\n    source rows)\n"
        "query q:\n    from rows\n    where valid(text)\n    select:\n        id\n"
        "        m = normalized(text)\n"
    )
    # Another module does not declare the name, so it is only unknown there.
    caller = (
        'from "a.pietto" import (\n    source rows)\n'
        "query t:\n    from rows\n    where valid(text)\n    select:\n        id\n"
    )
    assert _def_check(tmp_path, capsys, {"a.pietto": declared, "b.pietto": caller}) == [
        _uncallable("a.pietto", DEF_LINE + 8, 11, "valid", "constraint"),
        _uncallable("a.pietto", DEF_LINE + 11, 13, "normalized", "derive"),
        ("PIE-S2103", "b.pietto", 5, 11, "Unknown function: valid"),
    ]


def test_a_def_body_call_of_a_derive_says_it_cannot_be_called(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    source = DEF_HEAD + (
        "derive normalized(x: Text) -> Text:\n"
        "    return lower(x)\n"
        "def f(x: Text) -> Text: return normalized(x)\n"
    )
    assert _def_check(tmp_path, capsys, {"a.pietto": source}) == [
        _uncallable("a.pietto", DEF_LINE + 2, 32, "normalized", "derive")
    ]


def _mismatch(name: str, line: int, column: int, expected: str, got: str):
    return (
        "PIE-S2395",
        "a.pietto",
        line,
        column,
        f"Invalid argument for def {name} at position 1 (x): expected {expected}, "
        f"got {got}",
    )


def test_a_project_checks_def_arguments_in_its_typed_positions(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    source = DEF_HEAD + (
        "query q(k: Int, m: Int | None):\n    from rows\n"
        "    where pos(k) and pos(m)\n    select:\n        id\n"
        "        bare = idi(n)\n"
        "query c:\n    let l:\n        capture rows\n        from others\n"
        "        where pos(rows.n)\n        select:\n            id\n"
        "    from rows\n    where exists l\n    select:\n        id\n"
        "query j:\n    from rows\n    let o = others\n"
        "    inner join o on o.row_id == rows.id\n    select:\n        a = rows.id\n"
        "        p = idt(o.label)\n"
    )
    assert _def_check(tmp_path, capsys, {"a.pietto": source}) == [
        _mismatch("pos", DEF_LINE + 2, 22, "Int", "Int | None"),
        _mismatch("idi", DEF_LINE + 5, 16, "Int", "Int | None"),
        _mismatch("pos", DEF_LINE + 10, 15, "Int", "Int | None"),
        _mismatch("idt", DEF_LINE + 23, 13, "Text", "Text | None"),
    ]


def test_a_project_def_reads_local_aliases_and_null_comparisons_once(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """A local alias is its base type in a signature; a comparison with the
    null literal is PIE-S2105 once, in an argument or made by a null
    argument, and a null argument that does not fit is only PIE-S2395, also
    where the body casts it."""
    source = DEF_HEAD + (
        "type Money = Int\n"
        "def bump(x: Money | None) -> Money | None: return x + 1\n"
        "def flag(b: Bool) -> Bool | None: return b or b\n"
        "def low(x: Int | None) -> Bool | None: return x < 3\n"
        "def fl(x: Int) -> Float | None: return Float(x)\n"
        "query q:\n    from rows\n"
        "    where flag(n == None) and low(None) and pos(None)\n"
        "    select:\n        id\n        v = bump(id)\n        w = fl(None)\n"
    )
    never = "comparison with null is never true"
    line = DEF_LINE + 7
    assert _def_check(tmp_path, capsys, {"a.pietto": source}) == [
        (
            "PIE-S2105",
            "a.pietto",
            line,
            16,
            f"Invalid operands for operator ==: {never}; write `is None` instead",
        ),
        (
            "PIE-S2105",
            "a.pietto",
            line,
            31,
            f"Invalid operands for operator <: {never}",
        ),
        _mismatch("pos", line, 45, "Int", "null"),
        _mismatch("fl", line + 4, 13, "Int", "null"),
    ]


def test_a_project_types_a_null_number_beside_numbers_as_a_single_file_does(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """A NULL number beside numbers of other types takes the widest of their
    types (D-12) in a project, as in a single file, and a nullable numeric
    `def` parameter takes one of another numeric type."""
    source = (
        "shape Row:\n    id: Int\n    n: Int | None\n    d: Decimal(9, 2)\n"
        '    fl: Float\nsource rows: Row = postgres.table("rows")\n'
        "def fn(x: Float | None) -> Float | None: return x\n"
        "query q:\n    from rows\n    select:\n        id\n"
        "        a = (None + d) + 1.5\n        b = coalesce(None + fl, 1)\n"
        "        c = fn(None + n)\n        e = coalesce(None + n, d)\n"
        "        f = (None + n) if n > 1 else 1.5\n        g = sign(None + fl)\n"
    )
    assert _def_check(tmp_path, capsys, {"a.pietto": source}) == []


def test_a_legacy_flat_project_types_a_null_number_as_a_single_file_does(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    root = tmp_path / "project"
    _write(
        root,
        "pietto.toml",
        'schema_version = 1\n[sources]\ninclude = ["*.pietto"]\n',
    )
    _write(
        root,
        "a.pietto",
        "shape Row:\n    id: Int\n    n: Int | None\n    d: Decimal(9, 2)\n"
        '    fl: Float\nsource rows: Row = postgres.table("rows")\n'
        "query q:\n    from rows\n    select:\n        id\n"
        "        a = (None + d) + 1.5\n"
        "        b = coalesce(None + fl, 1)\n",
    )

    assert cli.main(["check", "--project", str(root), "--format", "json"]) == 0
    assert json.loads(capsys.readouterr().out)["diagnostics"] == []


_ALWAYS_NULL_HEAD = (
    "shape Order:\n    id: Int\n    amount: Int\n    price: Decimal(10, 2)\n"
    "    rate: Float\n    label: Text\n"
    'source orders: Order = postgres.table("orders")\n'
    "table t0:\n    from orders\n"
)
_READER = "query q1:\n    from t0\n    select:\n        id\n"


@pytest.mark.parametrize(
    ("upstream", "reader"),
    (
        *(
            (f"    select:\n        id\n        o = {value}\n", "")
            for value in (
                "None - 3.0",
                "amount + None",
                "None * 2",
                "amount / None",
                "-(amount + None)",
                "-None",
                "None + None",
                "(None + price) + 1.5",
                "coalesce(None + amount, price)",
                "sign(None + rate)",
                "(None + amount) if amount > 1 else 1.5",
            )
        ),
        *(
            (f"    select:\n        id\n        o = {value}\n", _READER + tail)
            for value, tail in (
                ("amount + 3", "    limit -1\n"),
                ("amount + 3", "        x = nope\n"),
                ("None - 3.0", "    limit -1\n"),
                ("None - 3.0", "        x = nope\n"),
                ("None - 3.0", "        w = o % 2\n"),
                ("None * 2", '        z = o + "a"\n'),
                ("None + None", "    limit -1\n"),
                ("amount + None", "    limit -1\n"),
                ("None", "    limit -1\n"),
                ("amount + (-None)", "    limit -1\n"),
                ("(None + None) + amount", "    limit -1\n"),
                ("same_value(coalesce(None, None), amount)", "    limit -1\n"),
                ("same_value(coalesce(None, None), amount)", "        z = o + 1\n"),
                ("coalesce(None, None) == amount", "    limit -1\n"),
            )
        ),
        ("    let z = None - 3.0\n    select:\n        id\n        o = z\n", ""),
        *(
            (
                f"    group by id\n    select:\n        id\n        o = {value}\n"
                "        n = count()\n",
                _READER + "    limit -1\n",
            )
            for value in (
                "None",
                "coalesce(None, None)",
                "None if count() > 1 else None",
            )
        ),
        (
            "    let n = coalesce(None, None)\n    select:\n        id\n"
            "        o = same_value(n, amount)\n",
            _READER + "    limit -1\n",
        ),
        (
            "    select:\n        id\n"
            "        o = same_value(coalesce(None, None), amount)\n",
            "query q1:\n    from orders\n    let t = t0\n"
            "    inner join t on t.id == orders.id\n"
            "    select:\n        id = orders.id\n        z = t.o\n",
        ),
    ),
)
def test_an_always_null_output_checks_as_in_a_single_file(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], upstream: str, reader: str
) -> None:
    """A relation whose output is always NULL (D-12, or of no type at all), or
    reads an untyped always-NULL value beside typed ones, completes as in a
    single file, so it and each relation that reads it report the errors a
    single file reports (F2), not a bare PIE-S2333, and an output with an
    untyped part gets the emission warning (PIE-S2385) on its line."""
    source = _ALWAYS_NULL_HEAD + upstream + reader
    single = tmp_path / "single.pietto"
    single.write_text(source, encoding="utf-8")
    root = tmp_path / "project"
    _write(
        root, "pietto.toml", 'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n'
    )
    _write(root, "a.pietto", source)
    reports = []
    for argv in (["check", str(single)], ["check", "--project", str(root)]):
        code = cli.main([*argv, "--format", "json"])
        diagnostics = json.loads(capsys.readouterr().out)["diagnostics"]
        errors = [
            (d["code"], d["location"]["line"], d["message"])
            for d in diagnostics
            if d["severity"] == "error"
        ]
        assert code == (1 if errors else 0)
        warnings = [
            (d["code"], d["location"]["line"])
            for d in diagnostics
            if d["code"] == "PIE-S2385"
        ]
        reports.append((errors, warnings))
    assert reports[1] == reports[0]


_NAMED_HEAD = """shape Row:
    id: Int
    day: Date
    name: Text | None
    row_key = unique(id)

source rows: Row = postgres.table("rows")
source more: Row = postgres.table("more")

shape Held:
    id: Int
    row: Row

source held: Held = postgres.table("held")

table pairs:
    from rows
    let m = more
    inner join m on m.id == rows.id
    select:
        id = rows.id
        day = m.day

"""


@pytest.mark.parametrize(
    ("query", "errors"),
    [
        # The value of a cast or a call that has no such argument.
        (
            "    from rows\n    select v = Float(avg(Float(id)))\n",
            [("PIE-S2105", 2, "Invalid cast from Float to Float")],
        ),
        (
            "    from pairs\n    select:\n        id\n        n = len(day)\n",
            [("PIE-S2104", 4, "Invalid argument type for function len")],
        ),
        (
            "    from rows\n    let late = any(m.id == rows.id for m in more)\n"
            "    select:\n        late\n        v = nosuch + 1\n",
            [("PIE-S2102", 5, "Unknown field: nosuch")],
        ),
        # A `let` that a grouped query selects and that is no key.
        (
            "    from rows\n    let next = id + 1\n    group by name\n"
            "    select:\n        name\n        next\n",
            [("PIE-S2329", 2, "Let binding conflicts with projection output name")],
        ),
        (
            "    from rows\n    inner join more on more.id == rows.id\n"
            "    let next = rows.id + 1\n    let last = rows.id\n    group by rows.name\n"
            "    select:\n        rows.name\n        other = last\n        next\n"
            "        n = count()\n",
            [
                ("PIE-S2329", 3, "Let binding conflicts with projection output name"),
                ("PIE-S2102", 8, "Unknown field: last; last is not a GROUP BY key"),
            ],
        ),
        # Its other names report nothing more.
        (
            "    from rows\n    inner join more on more.id == rows.id\n"
            "    let next = rows.id + 1\n    group by rows.name\n    select:\n"
            "        rows.name\n        other = next\n        next\n        n = count()\n",
            [("PIE-S2329", 3, "Let binding conflicts with projection output name")],
        ),
        # A field whose type is a shape.
        (
            "    from held\n    group by id\n    select:\n        id\n"
            "        most = max(row)\n        v = 1 + sum(row + 1)\n",
            [
                ("PIE-S2314", 5, "Aggregate function max expects Int, Float"),
                ("PIE-S2315", 6, "Aggregate function sum takes a field"),
            ],
        ),
        # An `any(...)` of a grouped query, which hides no other error.
        (
            "    from rows\n    group by name\n    select:\n        name\n"
            "        late = not any(m.id == rows.id for m in more)\n"
            "        v = nosuch(sum(id))\n",
            [
                (
                    "PIE-S2319",
                    5,
                    "A grouped output cannot hold `any(...)` over a relation;",
                ),
                ("PIE-S2103", 6, "Unknown function: nosuch"),
            ],
        ),
        (
            "    from rows\n    select:\n        n = count()\n"
            "        late = any(m.id == m.id for m in more)\n",
            [("PIE-S2312", 3, "Aggregate projections cannot be mixed")],
        ),
        # A field that a grouped query does not have, over a table that completes as it does.
        (
            "    from pairs\n    group by id\n    select:\n        id\n        nosuch\n"
            "        n = count()\n",
            [("PIE-S2102", 5, "Unknown field: nosuch")],
        ),
        (
            "    from pairs\n    group by id\n    select:\n        id\n        n = count()\n"
            "        r = rank() window(order by nosuch, count(day))\n",
            [("PIE-S2102", 6, "Unknown field: nosuch")],
        ),
        # A named window that no call reads.
        (
            "    from rows\n    let w = window gone(order by id)\n    select id\n",
            [("PIE-S2111", 2, "Unknown named window in query q: gone")],
        ),
        (
            "    from rows\n    let w = window x(order by id)\n    let x = window w\n"
            "    select id\n",
            [("PIE-S2112", 2, "Named window cycle in query q")],
        ),
        (
            "    from pairs\n    let w = window(order by id)\n"
            "    let x = window w(order by day)\n    select id\n",
            [("PIE-S2113", 3, "Named window x repeats inherited ORDER")],
        ),
        # Also beside windows that do not read it, and once for one that does.
        (
            "    from rows\n    let w = window gone(order by id)\n    select:\n"
            "        id\n        r = row_number() window(order by id)\n",
            [("PIE-S2111", 2, "Unknown named window in query q: gone")],
        ),
        (
            "    from rows\n    let w = window gone(order by id)\n    select:\n"
            "        id\n        r = 1 + row_number() window(order by id)\n",
            [("PIE-S2111", 2, "Unknown named window in query q: gone")],
        ),
        (
            "    from rows\n    let w = window x(order by id)\n    let x = window w\n"
            "    select:\n        id\n        r = row_number() window(order by id)\n"
            "        s = 1 + rank() window x\n",
            [("PIE-S2112", 2, "Named window cycle in query q")],
        ),
        # Outputs over groups: an error inside one stands alone, a form that none takes is named.
        (
            "    from rows\n    group by name\n    select v = name + 1, n = count()\n",
            [("PIE-S2105", 3, "Invalid operands for operator +")],
        ),
        (
            "    from rows\n    group by name\n"
            "    select v = None if id > 1 else None, n = count()\n",
            [("PIE-S2318", 3, "Grouped projection is not a GROUP BY key: id;")],
        ),
        (
            "    from rows\n    group by name\n    select len(name), n = count()\n",
            [("PIE-S2304", 3, "Computed projection requires an explicit alias")],
        ),
        (
            "    from rows\n    group by name\n    select:\n"
            "        v = 1 if any(m.id > 1 for m in more) else 0\n"
            "        n = count() + (1 if any(m.id > 1 for m in more) else 0)\n",
            [
                (
                    "PIE-S2319",
                    4,
                    "A grouped output cannot hold `any(...)` over a relation;",
                ),
                (
                    "PIE-S2310",
                    5,
                    "An output that computes over count() cannot hold `any(...)` over a relation;",
                ),
            ],
        ),
        # The only argument of a call that takes two.
        (
            "    from rows\n    select t = string_agg(len(7), order by id)\n",
            [("PIE-S2104", 2, "Invalid argument type for function len")],
        ),
        # An aggregate within a function, whose argument holds an `any(...)`.
        (
            "    from rows\n"
            "    select n = len(median((id if any(m.id > 1 for m in more) else 1), id))\n",
            [("PIE-S2309", 2, "Aggregate function median expects 1 arguments, got 2")],
        ),
        (
            "    from rows\n    group by name\n    select:\n        name\n"
            "        n = abs(sum((id if any(m.id > 1 for m in more) else 1), 0))\n",
            [
                (
                    "PIE-S2309",
                    5,
                    "Aggregate function sum expects 1 arguments, got 2; a total that starts "
                    "at 0 is `sum(x)`",
                )
            ],
        ),
        # A window over an `any(...)`, whose call is no scalar function.
        (
            "    from rows\n    select:\n        id\n"
            "        r = ntile(any(m.id == rows.id for m in more), id) window(order by id)\n",
            [
                (
                    "PIE-S2104",
                    4,
                    "Invalid arguments for function ntile: expected 1, got 2",
                )
            ],
        ),
    ],
    ids=[
        "cast",
        "call",
        "beside_any",
        "let",
        "joined_let",
        "joined_let_twice",
        "shape_field",
        "grouped_any",
        "global_any",
        "grouped_field",
        "grouped_window_field",
        "window",
        "cycle",
        "component",
        "direct_window",
        "nested_window",
        "read_window",
        "group_type",
        "group_none",
        "group_name",
        "group_any",
        "lone_argument",
        "nested_any",
        "nested_any_sum",
        "window_any",
    ],
)
def test_a_project_names_the_error_that_a_single_file_names(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    query: str,
    errors: list[tuple[str, int, str]],
) -> None:
    """And not only that the relation does not complete, or nothing at all."""
    source = f"{_NAMED_HEAD}query q:\n{query}"
    single = tmp_path / "single.pietto"
    single.write_text(source, encoding="utf-8")
    for argv in (
        [str(single)],
        ["--project", str(_one_module(tmp_path / "project", source))],
    ):
        assert cli.main(["check", *argv, "--format", "json"]) == 1
        found = json.loads(capsys.readouterr().out)["diagnostics"]
        first = source[: source.index("query q:")].count("\n") + 1
        assert [
            (d["code"], d["location"]["line"] - first, d["message"][: len(text)])
            for d, (_, _, text) in zip(found, errors, strict=True)
        ] == errors


_WRONG_CALLS_HEAD = _NAMED_HEAD + (
    "relationship Same(a: Row, b: Row):\n    a.id == b.id\n\n"
    "def twice(x: Int) -> Int: return x * 2\n\n"
)
_JOIN = "    left join more on more.id == rows.id\n"
_LATE = "(1 if any(m.id == rows.id for m in more) else 2)"
_ARITY = "Invalid arguments for function"
_CONTEXT = "Aggregate sum() is not allowed in order by"
_KEY = "Unsupported grouped ORDER BY item"
_FLAG = "any(m.id == 1 and grouping(rows.name) for m in more)"


@pytest.mark.parametrize("join", ["", _JOIN], ids=["alone", "joined"])
@pytest.mark.parametrize(
    ("query", "errors"),
    [
        # Two values that `max` compares hold an `any(...)` as they would without it.
        (
            f"    select rows.id\n    order by max({_LATE}, rows.id)\n",
            [("PIE-S2334", 2, "ANY is not supported in this context")],
        ),
        (
            f"    group by rows.name\n    select rows.name, n = count()\n"
            f"    having min({_LATE}, 1) > 1\n",
            [("PIE-S2334", 3, "ANY is not supported in this context")],
        ),
        # A wrong row of a relationship, alone and beside a name that is nearly one.
        (
            "    where any(Same(rows, p) for p in held)\n    select rows.id\n",
            [
                (
                    "PIE-S2604",
                    1,
                    "Relationship Same parameter b requires declared shape Row",
                )
            ],
        ),
        (
            "    where any(Same(rows, p) for p in held) and rows.nam is None\n"
            "    select rows.id\n",
            [
                (
                    "PIE-S2604",
                    1,
                    "Relationship Same parameter b requires declared shape Row",
                ),
                ("PIE-S2102", 1, "Unknown field: rows.nam; did you mean `rows.name`?"),
            ],
        ),
        (
            "    let same = any(Same(rows, p) for p in held)\n    select rows.id, same\n",
            [
                (
                    "PIE-S2604",
                    1,
                    "Relationship Same parameter b requires declared shape Row",
                )
            ],
        ),
        # Every key of an order.
        (
            "    select rows.id\n    order by lower(rows.id), lower(), now(1), sum(rows.id), "
            "nosuch, twice(rows.name)\n",
            [
                ("PIE-S2104", 2, "Invalid argument type for function lower"),
                ("PIE-S2104", 2, f"{_ARITY} lower: expected 1, got 0"),
                ("PIE-S2104", 2, f"{_ARITY} now: expected 0, got 1"),
                ("PIE-S2308", 2, _CONTEXT),
                ("PIE-S2102", 2, "Unknown field: nosuch"),
                ("PIE-S2395", 2, "Invalid argument for def twice"),
            ],
        ),
        (
            "    select rows.id\n    order by coalesce(), lower(sum(rows.id))\n",
            [
                ("PIE-S2104", 2, f"{_ARITY} coalesce: expected at least 2, got 0"),
                ("PIE-S2308", 2, _CONTEXT),
            ],
        ),
        (
            "    group by rows.name\n    select rows.name, n = count()\n"
            "    order by lower(), n, now(1)\n",
            [("PIE-S2321", 3, _KEY), ("PIE-S2321", 3, _KEY)],
        ),
        # An output over groups that reads no row, and its DISTINCT rows.
        (
            "    group by rows.name\n"
            "    select rows.name, n = count(), a = coalesce(), b = nullif(), c = nullif(None)\n",
            [
                ("PIE-S2104", 2, f"{_ARITY} coalesce: expected at least 2, got 0"),
                ("PIE-S2104", 2, f"{_ARITY} nullif: expected 2, got 0"),
                ("PIE-S2104", 2, f"{_ARITY} nullif: expected 2, got 1"),
            ],
        ),
        (
            "    group by rows.name\n    select distinct:\n        a = lower()\n",
            [("PIE-S2104", 3, f"{_ARITY} lower: expected 1, got 0")],
        ),
        (
            "    group by rows.name\n    select distinct:\n        n = count()\n"
            "        a = days(rows.id, 7)\n",
            [
                ("PIE-S2104", 4, f"{_ARITY} days: expected 1, got 2"),
                ("PIE-S2318", 4, "Grouped projection is not a GROUP BY key: rows.id"),
            ],
        ),
        # A flag of subtotals within an `any(...)`.
        (
            f"    where {_FLAG}\n    select rows.id\n",
            [("PIE-S2117", 1, "`grouping(rows.name)` in `where`: a flag exists only")],
        ),
        (
            f"    let late = {_FLAG}\n    group by rows.name\n"
            "    select rows.name, n = sum(1 if late else 0)\n",
            [("PIE-S2117", 1, "`grouping(rows.name)` in a `let`: a flag exists only")],
        ),
        (
            f"    inner join held on {_FLAG}\n    select rows.id\n",
            [("PIE-S2117", 1, "`grouping(rows.name)` in the `on` of a JOIN: a flag")],
        ),
        (
            f"    select rows.id, late = {_FLAG}\n",
            [("PIE-S2117", 1, "`grouping(rows.name)` in a read of another relation")],
        ),
        (
            f"    group by rollup(rows.name)\n"
            f"    select rows.name, n = sum(1 if {_FLAG} else 0)\n",
            [("PIE-S2117", 2, "`grouping(rows.name)` in the argument of `sum(...)`")],
        ),
        (
            f"    group by rows.name\n    select rows.name, n = count()\n"
            f"    having max(1 if {_FLAG} else 0) > 0\n",
            [("PIE-S2117", 3, "`grouping(rows.name)` in the argument of `max(...)`")],
        ),
        # A relationship in a key that is wrong as a whole.
        (
            "    select rows.id\n"
            "    order by avg(1 if any(Same(rows, m) for m in more) else 2)\n",
            [("PIE-S2308", 2, "Aggregate avg() is not allowed in order by")],
        ),
        # An aggregate in the argument of another, beside an `any(...)`.
        (
            f"    group by rows.name\n"
            f"    select rows.name, n = sum(count() if {_LATE} == 1 else 0)\n",
            [("PIE-S2311", 2, "Nested aggregate count() is not supported")],
        ),
        (
            f"    group by rows.name\n"
            f"    select rows.name, n = avg(sum(rows.id if {_LATE} == 1 else 0))\n",
            [("PIE-S2311", 2, "Nested aggregate sum() is not supported")],
        ),
        (
            f"    group by rows.name\n    select rows.name, n = sum("
            f"rank() window(order by rows.id) if {_LATE} == 1 else 0)\n",
            [("PIE-S2103", 2, "A window call cannot stand inside sum()")],
        ),
        # A test in `where` that a project writes as a JOIN of its own.
        (
            "    where any(count(m.id) for m in more)\n"
            "    select rows.id, n = sum(rows.id * 2) window(order by rows.id)\n",
            [
                (
                    "PIE-S2335",
                    1,
                    "Aggregate expressions are unavailable in ANY predicates.",
                )
            ],
        ),
        (
            "    let g = rows.name\n    let k = rows.id\n    where any(max(g, k) for m in more)\n"
            "    select rows.id, n = sum(rows.id * 2) window(order by rows.id)\n",
            [("PIE-S2104", 3, "Invalid argument types for function max")],
        ),
        (
            "    where any(m.id == rows.id for m in more)\n    group by rollup(rows.name)\n"
            "    select rows.name, n = quantile(rows.id * 2, 0.5)\n",
            [("PIE-S2315", 3, "Aggregate function quantile takes a field")],
        ),
        # A value over the groups that has no type, though each of its parts is right.
        (
            "    group by rows.name\n    select rows.name, n = count() > 1 and None\n",
            [("PIE-S2310", 2, "Pietto finds no type for an output that computes over")],
        ),
        (
            "    group by rows.name\n"
            "    select rows.name, n = 1 if max(rows.id) > 1 or None else 2, k = count()\n",
            [("PIE-S2310", 2, "Pietto finds no type for an output that computes over")],
        ),
        # A later key of a flag, in an output, a `having` and a window.
        (
            "    group by rollup(rows.name)\n"
            "    select rows.name, n = count(), g = grouping_id(rows.name, nosuch)\n",
            [("PIE-S2102", 2, "Unknown field: nosuch")],
        ),
        (
            "    group by rollup(rows.name)\n    select rows.name, n = count()\n"
            "    having grouping_id(rows.name, rows.nosuch) > 0\n",
            [("PIE-S2102", 3, "Unknown field: rows.nosuch")],
        ),
        (
            "    group by rollup(rows.name)\n    select rows.name, n = count(), "
            "r = rank() window(order by grouping_id(rows.name, nosuch))\n",
            [("PIE-S2102", 2, "Unknown field: nosuch")],
        ),
        # A key of a `string_agg` with an `any(...)`.
        (
            "    group by rows.name\n    select:\n        rows.name\n"
            '        t = string_agg(rows.name, ",", order by '
            "any(m.nosuch == rows.id for m in more), rows.id)\n",
            [
                (
                    "PIE-S2102",
                    4,
                    "Unknown or unavailable field in ANY predicate: m.nosuch",
                )
            ],
        ),
    ],
    ids=[
        "any_in_max",
        "any_in_having_min",
        "relationship_where",
        "relationship_where_name",
        "relationship_let",
        "order",
        "order_no_argument",
        "grouped_order",
        "grouped_output",
        "grouped_distinct",
        "grouped_distinct_field",
        "flag_where",
        "flag_let",
        "flag_on",
        "flag_select",
        "flag_argument",
        "flag_having",
        "relationship_order",
        "nested_aggregate",
        "nested_argument",
        "nested_window",
        "test_aggregate",
        "test_max_of_lets",
        "test_quantile",
        "untyped_output",
        "untyped_test",
        "flag_key_output",
        "flag_key_having",
        "flag_key_window",
        "text_order",
    ],
)
def test_a_wrong_call_is_named_as_a_single_file_names_it(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    join: str,
    query: str,
    errors: list[tuple[str, int, str]],
) -> None:
    """In every clause, with and without a JOIN, and with no panic."""
    if join and "distinct" in query and "rows.id, 7" in query:
        query = query.replace("n = count()", "n = max(rows.id)")
    source = f"{_WRONG_CALLS_HEAD}query q:\n    from rows\n{join}{query}"
    single = tmp_path / "single.pietto"
    single.write_text(source, encoding="utf-8")
    first = source[: source.index("query q:")].count("\n") + 2 + bool(join)
    reports = []
    for argv in (
        [str(single)],
        ["--project", str(_one_module(tmp_path / "project", source))],
    ):
        assert cli.main(["check", *argv, "--format", "json"]) == 1
        found = json.loads(capsys.readouterr().out)["diagnostics"]
        reports.append(
            [
                (
                    d["code"],
                    d["location"]["line"],
                    d["location"]["column"],
                    d["message"],
                )
                for d in found
                if d["severity"] == "error"
                and not d["message"].startswith("SELECT DISTINCT is available only")
            ]
        )
    assert reports[0] == reports[1]
    assert [
        (code, line - first, message[: len(text)])
        for (code, line, _, message), (_, _, text) in zip(
            reports[0], errors, strict=True
        )
    ] == errors


@pytest.mark.parametrize(
    "value",
    [
        "any(r.id > 1 for r in group) and None",
        "None or all(r.id > 1 for r in group)",
        "not (any(rows.id > 1 for rows in group) and None)",
        "(any(r.id > 1 for r in group) is None) or None",
    ],
)
def test_a_test_of_the_group_beside_none_is_named(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], value: str
) -> None:
    """`check` of a file passed it and `emit-sql` ended in a panic."""
    source = (
        f"{_WRONG_CALLS_HEAD}query q:\n    from rows\n    group by rows.name\n"
        f"    select rows.name, n = {value}\n"
    )
    single = tmp_path / "single.pietto"
    single.write_text(source, encoding="utf-8")
    project = _one_module(tmp_path / "project", source)
    for argv in (
        ["check", str(single)],
        ["check", "--project", str(project)],
        ["emit-sql", str(single), "--dialect", "postgres"],
    ):
        assert cli.main([*argv, "--format", "json"]) == 1
        (found,) = [
            item
            for item in json.loads(capsys.readouterr().out)["diagnostics"]
            if item["severity"] == "error"
        ]
        assert found["code"] == "PIE-S2310", found
        assert found["message"].startswith("Pietto finds no type for an output")


def test_a_value_of_none_with_an_any_is_no_let_of_its_author(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    source = (
        f"{_NAMED_HEAD}query q:\n    from rows\n    group by name\n    select:\n        name\n"
        '        t = string_agg(name, ",", order by '
        "(None if any(m.id == 1 for m in more) else None), id)\n"
    )
    project = _one_module(tmp_path / "project", source)
    assert cli.main(["check", "--project", str(project), "--format", "json"]) == 1
    [found] = json.loads(capsys.readouterr().out)["diagnostics"]
    assert found["code"] == "PIE-S2333"
    assert found["message"].startswith("A value that is None in every row has no type")


def test_a_hint_for_a_test_in_where_says_the_name_that_its_author_wrote(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """Beside a window over a computed value a project writes the test as a JOIN of its own."""
    source = (
        f"{_NAMED_HEAD}query q:\n    from rows\n    where any(m.id for m in more)\n"
        "    select id, n = sum(id * 2) window(order by id)\n"
    )
    single = tmp_path / "single.pietto"
    single.write_text(source, encoding="utf-8")
    project = _one_module(tmp_path / "project", source)
    for argv in ([str(single)], ["--project", str(project)]):
        assert cli.main(["check", *argv, "--format", "json"]) == 1
        [found] = json.loads(capsys.readouterr().out)["diagnostics"]
        assert found["code"] == "PIE-S2202"
        assert found["message"].startswith("Expected Bool expression in ANY")
        assert "`m.id != 0`" in found["message"]


@pytest.mark.parametrize("join", ["", _JOIN], ids=["alone", "joined"])
@pytest.mark.parametrize("name", ["sum", "max", "min", "count"])
def test_no_message_says_the_name_that_a_project_gives_an_argument(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], join: str, name: str
) -> None:
    """It reads an argument with an `any(...)` by a `let` that nobody wrote."""
    test = "any(m.id == rows.id for m in more)"
    source = _WRONG_CALLS_HEAD.replace(
        "    day: Date\n", "    day: Date\n    ok: Bool\n"
    )
    source += f"query q:\n    from rows\n{join}    group by rows.name\n"
    source += f"    select rows.name, n = {name}(rows.ok if {test} else False)\n"
    single = tmp_path / "single.pietto"
    single.write_text(source, encoding="utf-8")
    project = _one_module(tmp_path / "project", source)
    reports = []
    for argv in ([str(single)], ["--project", str(project)]):
        assert cli.main(["check", *argv, "--format", "json"]) == int(name != "count")
        found = json.loads(capsys.readouterr().out)["diagnostics"]
        reports.append([(d["code"], d["message"]) for d in found])
    if name == "count":
        assert reports == [[], []]
    else:
        assert "__pietto" not in str(reports)
        # With a JOIN a project has a text of its own (PIE-S2315).
        assert join or reports[0] == reports[1]


@pytest.mark.parametrize(
    ("query", "code", "line", "message"),
    [
        (
            "    from rows\n    select:\n        id\n        id + 1\n",
            "PIE-S2304",
            4,
            "Computed projection requires an explicit alias",
        ),
        (
            "    from rows\n    inner join more on more.id == rows.id\n    select:\n"
            "        rows.id\n        row_number() window(order by rows.id)\n",
            "PIE-S2103",
            5,
            "Unsupported window computation for function row_number: requires a direct "
            "selected output alias",
        ),
        (
            "    from rows\n    select n = count()\n    order by n\n",
            "PIE-S2333",
            3,
            "An aggregate without `group by` gives one row, which a project does not "
            "order: remove the `order by`",
        ),
        (
            "    from rows\n    let late = any(m.id == rows.id for m in more)\n"
            "    select r = row_number() window(order by id)\n    qualify late\n",
            "PIE-S2332",
            4,
            "Unknown QUALIFY reference: late; select the windows in an earlier query, "
            "and write this test in the `where` of the query that reads it",
        ),
        (
            "    from rows\n    select:\n        name = id\n"
            "        r = row_number() window(order by id)\n"
            "    qualify r == 1 and name is None\n",
            "PIE-S2332",
            5,
            "Ambiguous QUALIFY reference: name; write the input before a field, or give "
            "the output a name that no field has",
        ),
    ],
    ids=["name", "joined_window_name", "one_row", "let", "ambiguous"],
)
def test_a_project_names_the_way_past_what_only_it_refuses(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    query: str,
    code: str,
    line: int,
    message: str,
) -> None:
    source = f"{_NAMED_HEAD}query q:\n{query}"
    root = _one_module(tmp_path / "project", source)
    assert cli.main(["check", "--project", str(root), "--format", "json"]) == 1
    (found,) = json.loads(capsys.readouterr().out)["diagnostics"]
    first = _NAMED_HEAD.count("\n") + 1
    assert (found["code"], found["location"]["line"] - first) == (code, line)
    assert found["message"] == message


def _one_module(root: Path, source: str) -> Path:
    config = 'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n'
    _write(root, "pietto.toml", config)
    _write(root, "a.pietto", source)
    return root


@pytest.mark.parametrize(
    ("group_by", "order_by"),
    (("    group by id\n", ""), ("", ""), ("    group by id\n", "    order by o\n")),
)
def test_a_none_beside_an_aggregate_warns_in_a_project(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], group_by: str, order_by: str
) -> None:
    """As a None output of a query without an aggregate: `check` passes with PIE-S2385."""
    body = f"{group_by}    select:\n        o = None\n        n = count()\n{order_by}"
    _write(
        tmp_path,
        "pietto.toml",
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n',
    )
    _write(tmp_path, "a.pietto", _ALWAYS_NULL_HEAD + body)
    assert cli.main(["check", "--project", str(tmp_path), "--format", "json"]) == 0
    diagnostics = json.loads(capsys.readouterr().out)["diagnostics"]
    assert [d["code"] for d in diagnostics] == ["PIE-S2385"]


@pytest.mark.parametrize(
    "select",
    [
        "    select k = rows.id, v = None\n",
        "    group by rows.id\n    select v = None if count() > 1 else None, n = count()\n",
        "    select v = None, n = count()\n",
    ],
    ids=["rows", "groups", "all_rows"],
)
def test_a_none_output_over_a_join_warns_in_a_project(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], select: str
) -> None:
    source = (
        f"{_NAMED_HEAD}query q:\n    from rows\n    let m = more\n"
        f"    inner join m on m.id == rows.id\n{select}"
    )
    root = _one_module(tmp_path / "project", source)
    assert cli.main(["check", "--project", str(root), "--format", "json"]) == 0
    (found,) = json.loads(capsys.readouterr().out)["diagnostics"]
    assert (found["code"], found["severity"]) == ("PIE-S2385", "warning")
    assert "`v` is an untyped all-None output" in found["message"]


_OVER_A_JOIN = "    let m = more\n    inner join m on m.id == rows.id\n"


@pytest.mark.parametrize("over", ["", _OVER_A_JOIN], ids=["rows", "join"])
@pytest.mark.parametrize(
    ("reader", "code", "read"),
    [
        ("    from a\n    select k, x = v is None\n", "PIE-S2333", "v is"),
        ("    from a\n    select k, x = coalesce(v, 1)\n", "PIE-S2333", "v, 1"),
        ("    from a\n    let w = v\n    select k, w\n", "PIE-S2333", "v\n"),
        ("    from a\n    group by v\n    select v, n = count()\n", "PIE-S2333", "v\n"),
        ("    from a\n    select n = max(v)\n", "PIE-S2333", "v)"),
        (
            "    from rows\n    inner join a on a.k == rows.id\n"
            "    where a.v is None\n    select rows.id, y = None, a.v\n",
            "PIE-S2333",
            "a.v\n",
        ),
        (
            "    from rows\n    inner join a on a.k == rows.id and a.v is None\n"
            "    select rows.id\n",
            "PIE-S2335",
            "a.v is",
        ),
    ],
    ids=["test", "coalesce", "let", "group", "aggregate", "join", "on"],
)
@pytest.mark.parametrize("passed", [False, True], ids=["own", "passed"])
def test_a_read_of_a_none_output_names_the_output_and_the_way(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    over: str,
    reader: str,
    code: str,
    read: str,
    passed: bool,
) -> None:
    head = (
        f"{_NAMED_HEAD}query a:\n    from rows\n{over}"
        "    select k = rows.id, v = None\n\n"
    )
    if passed:
        # A relation between them that only passes the output on.
        head = head.replace("query a:", "query first:")
        head += "query a:\n    from first\n    select k, v\n\n"
    source = f"{head}query q:\n{reader}"
    root = _one_module(tmp_path / "project", source)
    exit_code = cli.main(["check", "--project", str(root), "--format", "json"])
    found = json.loads(capsys.readouterr().out)["diagnostics"]
    (error,) = [d for d in found if d["severity"] == "error"]
    start = error["location"]
    place = "\n".join(source.split("\n")[start["line"] - 1 :])[start["column"] - 1 :]
    assert (exit_code, error["code"]) == (1, code)
    assert place.startswith(read)
    assert error["message"].removeprefix("JOIN ON reference is unavailable: ") == (
        "`a.v` is None in every row and has no type in a project, where only a set "
        "operation reads it: in `a` select a typed value that may be None instead, such "
        "as `x if test else None` with a typed `x`, or a field of a typed VALUES let"
    )


@pytest.mark.parametrize(
    "reader",
    [
        "    select v, w = abs(k + (-None))\n",
        "    select v = k + 1, w = abs(k + (-None))\n    order by v\n",
    ],
    ids=["passed on", "an output of that name"],
)
def test_a_none_output_that_is_not_the_cause_is_not_named(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], reader: str
) -> None:
    source = (
        f"{_NAMED_HEAD}query a:\n    from rows\n    select k = id, v = None\n\n"
        f"query q:\n    from a\n{reader}"
    )
    root = _one_module(tmp_path / "project", source)
    assert cli.main(["check", "--project", str(root), "--format", "json"]) == 1
    found = json.loads(capsys.readouterr().out)["diagnostics"]
    (error,) = [d for d in found if d["severity"] == "error"]
    assert (error["code"], error["message"]) == (
        "PIE-S2333",
        "Project relation semantic completion is unavailable: q",
    )


def test_a_scalar_read_of_a_none_output_names_the_way(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    source = (
        f"{_NAMED_HEAD}query a:\n    from rows\n    select v = None\n    limit 1\n\n"
        "query q:\n    from rows\n    select id, x = scalar a.v\n"
    )
    root = _one_module(tmp_path / "project", source)
    assert cli.main(["check", "--project", str(root), "--format", "json"]) == 1
    found = json.loads(capsys.readouterr().out)["diagnostics"]
    (error,) = [d for d in found if d["severity"] == "error"]
    assert error["code"] == "PIE-S2348"
    assert error["message"].startswith("`a.v` is None in every row and has no type")


def test_a_relation_a_set_operation_reads_keeps_its_untyped_null_warning(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """A relation that completes again for a `union all` reader still gets the
    PIE-S2385 warning at its typed output that reads an untyped all-None
    value, as for a `from` reader (a single file has no set operations)."""
    root = tmp_path / "project"
    _write(
        root, "pietto.toml", 'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n'
    )
    _write(
        root,
        "a.pietto",
        _ALWAYS_NULL_HEAD + "    select:\n        id\n"
        "        o = same_value(coalesce(None, None), amount)\n"
        "table t1:\n    from orders\n    select:\n        id\n        o = amount > 1\n"
        "query u:\n    union all t0, t1\n",
    )
    assert cli.main(["check", "--project", str(root), "--format", "json"]) == 0
    assert [
        (d["code"], d["location"]["line"], d["message"])
        for d in json.loads(capsys.readouterr().out)["diagnostics"]
    ] == [
        (
            "PIE-S2385",
            12,
            "Project SQL emission is unavailable because `o` reads an untyped "
            "all-None value; this warning does not change check's exit status, "
            "but emit-sql will refuse this relation.",
        )
    ]


def test_an_untyped_output_warning_keeps_project_module_order(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """The PIE-S2385 warning of a module that has no other diagnostic comes
    before the diagnostics of later modules, not after all of them."""
    untyped = _ALWAYS_NULL_HEAD + "    select:\n        id\n        o = None + None\n"
    files = {
        "a.pietto": untyped,
        "b.pietto": _ALWAYS_NULL_HEAD + "    select:\n        o = amount + label\n",
        "c.pietto": untyped,
        "d.pietto": _ALWAYS_NULL_HEAD
        + "    select:\n        o = same_value(amount, None)\n",
    }
    assert [
        (code, path, line)
        for code, path, line, _, _ in _def_check(tmp_path, capsys, files)
    ] == [
        ("PIE-S2385", "a.pietto", 12),
        ("PIE-S2105", "b.pietto", 11),
        ("PIE-S2385", "c.pietto", 12),
        ("PIE-S2104", "d.pietto", 11),
    ]


def test_a_project_def_reads_a_let_bound_to_null_as_null(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """A `let:` name bound to null, also through other lets, is a null
    argument as in a single file: PIE-S2395 alone, also where the body casts
    it, and the relation then needs no PIE-S2333."""
    source = DEF_HEAD + (
        "def fl(x: Int) -> Float | None: return Float(x)\n"
        "query q:\n    from rows\n    let k = None\n    let k2 = k\n"
        "    let k3 = k2\n    select:\n        id\n        a = idi(k)\n"
        "        b = idt(k2)\n        c = idi(k3)\n        d = fl(k)\n"
    )
    line = DEF_LINE + 8
    assert _def_check(tmp_path, capsys, {"a.pietto": source}) == [
        _mismatch("idi", line, 13, "Int", "null"),
        _mismatch("idt", line + 1, 13, "Text", "null"),
        _mismatch("idi", line + 2, 13, "Int", "null"),
        _mismatch("fl", line + 3, 13, "Int", "null"),
    ]


def test_a_project_def_reads_a_let_that_stands_for_null_as_written(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """An argument reading a `let:` name bound to null is checked as written
    out, the literal taking its type from where it stands; a name bound to
    another always-null value is null, as in a single file."""
    source = DEF_HEAD + (
        "query q:\n    from rows\n    let k = None\n    let m = id + None\n"
        "    select:\n        id\n        a = idt(lower(k))\n"
        "        b = idi(coalesce(k, n))\n        c = idi(m)\n        d = idi(m + 1)\n"
    )
    line = DEF_LINE + 6
    assert _def_check(tmp_path, capsys, {"a.pietto": source}) == [
        _mismatch("idt", line, 13, "Text", "Text | None"),
        _mismatch("idi", line + 1, 13, "Int", "Int | None"),
        _mismatch("idi", line + 2, 13, "Int", "null"),
        _mismatch("idi", line + 3, 13, "Int", "null"),
    ]


def test_a_project_def_checks_an_argument_with_its_let_values_written_in(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """An argument is checked as emission writes it, with each `let:` value in
    place of its name, in a WHERE as in a select: a known Bool that is always
    null is null, and a value that reads a let bound to null is typed as the
    null literal written there would make it. A relation with JOIN inputs
    checks it so too, in its lets, WHERE, select and ORDER BY, as it checks
    the value written by hand."""
    joined = (
        "    from rows\n    let p = others\n"
        "    inner join p on p.row_id == rows.id\n"
        "    let m = p.id + None > 1\n    let m2 = m\n"
    )
    source = DEF_HEAD + (
        "def bb(x: Bool) -> Bool: return x is None\n"
        "query w:\n    from rows\n    let b2 = id + None > 1\n"
        "    where bb(b2)\n    select:\n        id\n"
        "query s:\n    from rows\n    let nill = None\n"
        "    let j = coalesce(nill, n)\n    select:\n        id\n        a = idi(j)\n"
        f"query jl:\n{joined}    let c = bb(m2)\n    select:\n        k = rows.id\n"
        f"query jw:\n{joined}    where bb(m)\n    select:\n        k = rows.id\n"
        f"query js:\n{joined}    select:\n        k = rows.id\n        a = bb(m2)\n"
        f"query jo:\n{joined}    select:\n        k = rows.id\n    order by bb(not m)\n"
        f"query jt:\n{joined}    select:\n        k = rows.id\n"
        "        a = bb(p.id + None > 1)\n"
    )
    assert _def_check(tmp_path, capsys, {"a.pietto": source}) == [
        _mismatch("bb", DEF_LINE + 4, 11, "Bool", "null"),
        _mismatch("idi", DEF_LINE + 13, 13, "Int", "Int | None"),
        _mismatch("bb", DEF_LINE + 20, 13, "Bool", "null"),
        _mismatch("bb", DEF_LINE + 29, 11, "Bool", "null"),
        _mismatch("bb", DEF_LINE + 40, 13, "Bool", "null"),
        _mismatch("bb", DEF_LINE + 49, 14, "Bool", "null"),
        _mismatch("bb", DEF_LINE + 58, 13, "Bool", "null"),
    ]


@pytest.mark.parametrize(
    "spelling",
    [
        {"I1": "i1", "I2": "i2", "I8": "i8"},
        {
            "I1": "coalesce(None, 1)",
            "I2": "upper(None) + 1",
            "I8": "lower(coalesce(None, 1))",
        },
    ],
    ids=["let_names", "values_written_in"],
)
def test_a_project_let_value_ill_typed_once_the_null_it_reads_has_a_type_is_an_error(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], spelling: dict[str, str]
) -> None:
    """As in a single file, a `let:` value ill-typed once the null it reads
    takes its type reports its error in its binding, and a def argument that
    reads it, in a let or in a select, adds nothing; the value written by
    hand reports it where it is written, also as the whole argument, and its
    parameter adds nothing."""
    source = DEF_HEAD + (
        "query q:\n    from rows\n    let nill = None\n"
        "    let i1 = coalesce(nill, 1)\n    let i2 = upper(nill) + 1\n"
        "    let i8 = lower(i1)\n    let z = pos({I2})\n    select:\n        id\n"
        "        a = idt(lower({I1}))\n        b = pos({I2})\n        c = idt({I8})\n"
    ).format(**spelling)
    lower_of_int = (
        "Invalid argument type for function lower at position 1: expected Text, got Int"
    )
    # The operator matrix's `+` message for a Text + Int.
    not_numeric = (
        "Invalid operands for operator +: expected numeric operands; "
        "use `concat(...)` with `Text(n)` to join Text values"
    )
    written_in = spelling["I1"] != "i1"
    assert _def_check(tmp_path, capsys, {"a.pietto": source}) == [
        ("PIE-S2105", "a.pietto", DEF_LINE + 4, 14, not_numeric),
        ("PIE-S2104", "a.pietto", DEF_LINE + 5, 14, lower_of_int),
        *(
            [("PIE-S2105", "a.pietto", DEF_LINE + 6, 17, not_numeric)]
            if written_in
            else []
        ),
        ("PIE-S2104", "a.pietto", DEF_LINE + 9, 17, lower_of_int),
        *(
            [
                ("PIE-S2105", "a.pietto", DEF_LINE + 10, 17, not_numeric),
                ("PIE-S2104", "a.pietto", DEF_LINE + 11, 17, lower_of_int),
            ]
            if written_in
            else []
        ),
    ]


@pytest.mark.parametrize(
    "spelling",
    [
        {"H": "h", "G": "g", "W": "w", "NILL": "nill"},
        {
            "H": "coalesce(None, id)",
            "G": "text if True else None",
            "W": "lower(coalesce(None, 1)) is None",
            "NILL": "None",
        },
    ],
    ids=["let_names", "values_written_in"],
)
def test_a_project_def_argument_reports_what_its_written_form_reports(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], spelling: dict[str, str]
) -> None:
    """As in a single file, an argument is checked with the types its `let:`
    values have written in, as the values written by hand are: a `let:` name
    the values read is never an unknown field, also when the relation's
    `let:` types are not all known (`nill`); a value ill-typed once the null
    it reads takes its type reports that in its binding (`e`) and keeps the
    type it still has (`w`); and an argument with an error of its own is not
    checked against its parameter."""
    source = DEF_HEAD + (
        "query q:\n    from rows\n    let nill = None\n    let f = id\n"
        "    let h = coalesce(nill, f)\n    let tt = True\n"
        "    let g = text if tt else nill\n    let j = coalesce(nill, 1)\n"
        "    let e = lower(j)\n    let w = e is None\n    select:\n        id\n"
        "        a = idi(len({H}))\n        b = pos(len({G}))\n        c = idi({W})\n"
        "        d = idi({NILL} + zz)\n"
    ).format(**spelling)
    line = DEF_LINE + 12
    lower_of_int = (
        "Invalid argument type for function lower at position 1: expected Text, got Int"
    )
    assert _def_check(tmp_path, capsys, {"a.pietto": source}) == [
        ("PIE-S2104", "a.pietto", line - 4, 13, lower_of_int),
        (
            "PIE-S2104",
            "a.pietto",
            line,
            17,
            "Invalid argument type for function len at position 1: "
            "expected Text, got Int",
        ),
        _mismatch("pos", line + 1, 13, "Int", "Int | None"),
        *(
            [("PIE-S2104", "a.pietto", line + 2, 17, lower_of_int)]
            if spelling["W"] != "w"
            else []
        ),
        _mismatch("idi", line + 2, 13, "Int", "Bool"),
        ("PIE-S2102", "a.pietto", line + 3, 24, "Unknown field: zz"),
    ]


def test_a_project_def_checks_a_let_that_an_aggregate_reads(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """A `let:` name passed to a def and read by an aggregate, also in
    `satisfying` or inside an expression argument (PL.48 (1)), must fit the
    parameter as the value written out must: PIE-S2395 at the call, as in a
    file, grouped or not and in a JOIN relation, with PIE-S2315 at a `max` of
    one. One that fits is accepted."""
    source = DEF_HEAD + (
        "query g:\n    from rows\n    let f = n\n    group by id\n"
        "    select:\n        id\n        c = count(idi(f))\n"
        "query a:\n    from rows\n    let f = n\n    select:\n"
        "        s = sum(idi(f))\n"
        "query m:\n    from rows\n    let g = id\n    group by id\n"
        "    select:\n        id\n        x = max(idt(g))\n"
        "query s:\n    from rows\n    let f = n\n    group by id\n"
        "    select:\n        id\n        c = count(f)\n"
        "    having count(idi(f)) > 0\n"
        "query j:\n    from rows\n    let o = others\n"
        "    inner join o on o.row_id == rows.id\n    let f = o.label\n"
        "    group by rows.id\n    select:\n        k = rows.id\n        c = count(f)\n"
        "    having count(idt(f)) > 0\n"
        "query e:\n    from rows\n    let f = n\n    select:\n"
        "        s = sum(idi(f) + 1)\n"
        "query i:\n    from rows\n    let f = id\n    select:\n"
        "        s = sum(idi(n + f) * 2)\n"
        "query t:\n    from others\n    let f = label\n    select:\n"
        "        c = count(lower(idt(f)))\n"
        "query fits:\n    from rows\n    let g = id\n    select:\n"
        "        s = sum(idi(g) + 1)\n"
    )

    assert _def_check(tmp_path, capsys, {"a.pietto": source}) == [
        _mismatch("idi", DEF_LINE + 6, 19, "Int", "Int | None"),
        _mismatch("idi", DEF_LINE + 11, 17, "Int", "Int | None"),
        (
            "PIE-S2315",
            "a.pietto",
            DEF_LINE + 18,
            13,
            aggregate_argument("max", untyped("max")),
        ),
        _mismatch("idt", DEF_LINE + 18, 17, "Text", "Int"),
        _mismatch("idi", DEF_LINE + 26, 18, "Int", "Int | None"),
        _mismatch("idt", DEF_LINE + 36, 18, "Text", "Text | None"),
        _mismatch("idi", DEF_LINE + 41, 17, "Int", "Int | None"),
        _mismatch("idi", DEF_LINE + 46, 17, "Int", "Int | None"),
        _mismatch("idt", DEF_LINE + 51, 25, "Text", "Text | None"),
    ]


def test_a_project_def_checks_an_aggregate_or_group_key_passed_to_it(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """An aggregate passed to a def is its result, and a group key passed to
    one is that key, which must fit the parameter as in a single file:
    PIE-S2395 at the call, grouped or not, with JOIN inputs or without, while
    a `count` fits a parameter of a bare type, which is never None."""
    joined = (
        "    from others\n    let r = rows\n    inner join r on r.id == others.row_id\n"
    )
    source = DEF_HEAD + (
        "query g:\n    from rows\n    group by id\n    select:\n        id\n"
        "        a = idt(max(n))\n        b = idi(count(n))\n"
        "query a:\n    from rows\n    select:\n        a = idi(max(n))\n"
        f"query jg:\n{joined}    group by others.id\n    select:\n"
        "        k = others.id\n        a = idi(max(r.n))\n        b = idi(count(r.n))\n"
        f"query jk:\n{joined}    group by r.n\n    select:\n        k = idi(r.n)\n"
        "        c = count()\n"
    )
    assert _def_check(tmp_path, capsys, {"a.pietto": source}) == [
        _mismatch("idt", DEF_LINE + 5, 13, "Text", "Int | None"),
        _mismatch("idi", DEF_LINE + 10, 13, "Int", "Int | None"),
        _mismatch("idi", DEF_LINE + 18, 13, "Int", "Int | None"),
        _mismatch("idi", DEF_LINE + 26, 13, "Int", "Int | None"),
    ]


def test_a_project_relation_selecting_an_unfit_def_argument_has_no_known_columns(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """A field or `let:` name passed to a def it does not fit is unknown, as
    in a single file: a relation that selects it, also as a relation let or
    from another module, has no known columns for the relations that read
    it, which follow its error and report nothing of their own, as when a
    computed output has an error, never the field's or the let's type. One
    that fits keeps the field's type."""
    source = DEF_HEAD + (
        "query q1:\n    from rows\n    let u = True\n    select:\n"
        "        id\n        f = idi(n)\n        t = idi(text)\n        b = idi(u)\n"
        "query q2:\n    from q1\n    select:\n        id\n        x = lower(f)\n"
        "        y = t + 1\n        z = not b\n"
        "query q3:\n    let base:\n        from rows\n        select:\n"
        "            id\n            w = idt(n)\n    from base\n    select:\n"
        "        id\n"
        "query fit:\n    from rows\n    select:\n        o = idi(id)\n"
        "query reader:\n    from fit\n    select:\n        x = lower(o)\n"
        "export (\n    query q1)\n"
    )
    files = {
        "a.pietto": source,
        "b.pietto": 'from "a.pietto" import (\n    query q1)\n'
        "query q4:\n    from q1\n    select:\n        id\n",
    }
    assert _def_check(tmp_path, capsys, files) == [
        _mismatch("idi", DEF_LINE + 5, 13, "Int", "Int | None"),
        _mismatch("idi", DEF_LINE + 6, 13, "Int", "Text"),
        _mismatch("idi", DEF_LINE + 7, 13, "Int", "Bool"),
        _mismatch("idt", DEF_LINE + 20, 17, "Text", "Int | None"),
        (
            "PIE-S2104",
            "a.pietto",
            DEF_LINE + 31,
            13,
            "Invalid argument type for function lower at position 1: "
            "expected Text, got Int",
        ),
    ]


def test_a_grouped_project_relation_selecting_an_unfit_def_key_has_no_known_columns(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """A group key passed to a def it does not fit, a field, a `let:` key or
    an unaliased qualified name, is unknown as without GROUP BY: a relation
    that reads its relation follows its error, as for a key passed to a def
    of another body, and is never typed with the key's type (before:
    PIE-S2104 at `lower`). A key that fits keeps its type."""
    source = DEF_HEAD + (
        "query g1:\n    from rows\n    group by n\n    select:\n        k = idi(n)\n"
        "        c = count()\n"
        "query g2:\n    from rows\n    let w = n + 1\n    group by w\n"
        "    select:\n        k = idi(w)\n        c = count()\n"
        "query g3:\n    from rows\n    group by rows.n\n    select:\n"
        "        idi(rows.n)\n        c = count()\n"
        "query fit:\n    from rows\n    group by id\n    select:\n        k = idi(id)\n"
        "        c = count()\n"
        "query r1:\n    from g1\n    select:\n        x = lower(k)\n"
        "query r2:\n    from g2\n    select:\n        x = lower(k)\n"
        "query r3:\n    from g3\n    select:\n        x = lower(n)\n"
        "query r4:\n    from fit\n    select:\n        x = lower(k)\n"
    )
    assert _def_check(tmp_path, capsys, {"a.pietto": source}) == [
        _mismatch("idi", DEF_LINE + 4, 13, "Int", "Int | None"),
        _mismatch("idi", DEF_LINE + 11, 13, "Int", "Int | None"),
        _mismatch("idi", DEF_LINE + 17, 9, "Int", "Int | None"),
        (
            "PIE-S2104",
            "a.pietto",
            DEF_LINE + 40,
            13,
            "Invalid argument type for function lower at position 1: "
            "expected Text, got Int",
        ),
    ]


def test_a_project_def_refuses_an_imported_alias(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    files = {
        "t.pietto": "type Cash = Int\nexport (\n    type Cash)\n",
        "a.pietto": 'from "t.pietto" import (\n    type Cash)\n'
        "def c(x: Cash | None) -> Int | None: return x\n",
    }
    assert _def_check(tmp_path, capsys, files) == [
        (
            "PIE-S2397",
            "a.pietto",
            3,
            10,
            "Def c parameter x has type Cash; a def parameter or result type is "
            "exactly Bool, Int, Float, Decimal, Text, Date, Timestamp, Duration, Instant or UUID, "
            "without arguments, or an alias of one declared in this file without "
            "arguments or `ensure`; a parameter may also be a Decimal(p, s)",
        )
    ]


REPEATED_DEFS = (
    "def blank(x: Text | None) -> Bool | None: return x is None or x == ''\n"
    "def same(x: Bool | None) -> Bool | None: return x\n"
    "def twice(x: Int) -> Bool | None: return x <= 2 and x <= 3\n"
)
WINDOWED = "(row_number() window(order by {}))\n"
JOINED = (
    "query j:\n    from rows\n    let o = others\n"
    "    inner join o on o.row_id == rows.id\n"
)
REPEATED = {
    "qualify": (
        "query q:\n    from rows\n    select:\n        id\n    qualify:\n"
        "        blank" + WINDOWED.format("id"),
        [("blank", 6, 9, "Text | None", "Int")],
    ),
    "qualify_whole": (
        "query q:\n    from rows\n    select:\n        id\n    qualify:\n"
        "        same" + WINDOWED.format("id"),
        [("same", 6, 9, "Bool | None", "Int")],
    ),
    "joined_qualify": (
        JOINED + "    select:\n        a = rows.id\n    qualify:\n"
        "        blank" + WINDOWED.format("rows.id"),
        [("blank", 8, 9, "Text | None", "Int")],
    ),
    "joined_select": (
        JOINED + "    select:\n        a = rows.id\n        p = blank(o.row_id)\n",
        [("blank", 7, 13, "Text | None", "Int")],
    ),
    "where": (
        "query m:\n    from rows\n    where blank(n)\n    select:\n        id\n",
        [("blank", 3, 11, "Text | None", "Int | None")],
    ),
    "captured_whole": (
        "query c:\n    let l:\n        capture rows\n        from others\n"
        "        where same(rows.id)\n        select:\n            id\n"
        "    from rows\n    where exists l\n    select:\n        id\n",
        [("same", 5, 15, "Bool | None", "Int")],
    ),
    "inner_call_in_where": (
        "query m:\n    from rows\n    where blank(idt(n))\n    select:\n        id\n",
        [("idt", 3, 17, "Text", "Int | None")],
    ),
    "inner_call_in_qualify": (
        "query q:\n    from rows\n    select:\n        id\n    qualify:\n"
        "        blank(idt" + WINDOWED.format("id").rstrip("\n") + ")\n",
        [("idt", 6, 15, "Text", "Int")],
    ),
    "window_argument_used_twice": (
        "query q:\n    from rows\n    select:\n        id\n    qualify:\n"
        "        twice" + WINDOWED.format("id"),
        [],
    ),
}


@pytest.mark.parametrize(("relation", "errors"), REPEATED.values(), ids=REPEATED)
def test_a_project_reports_a_def_argument_mismatch_once(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    relation: str,
    errors: list[tuple[str, int, int, str, str]],
) -> None:
    """Each use of the argument, a typed read the project seeds among them,
    is Unknown to the body after the one report, and a window computation is
    copied for every use; nothing raises."""
    first = DEF_LINE + 3
    assert _def_check(
        tmp_path, capsys, {"a.pietto": DEF_HEAD + REPEATED_DEFS + relation}
    ) == [
        _mismatch(name, first + line - 1, column, expected, got)
        for name, line, column, expected, got in errors
    ]


IDENTITY_SELECTS = {
    "ungrouped": "query u:\n    from rows\n    select:\n        id\n        u = {}\n",
    "grouped": (
        "query u:\n    from rows\n    group by id\n    select:\n        id\n"
        "        u = {}\n"
    ),
}


@pytest.mark.parametrize("relation", IDENTITY_SELECTS.values(), ids=IDENTITY_SELECTS)
def test_an_identity_def_over_an_unknown_field_reports_what_the_field_does(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], relation: str
) -> None:
    """The field's own error is reported once, as for the field written out."""
    reports = [
        [
            (code, path, line, message)
            for code, path, line, _, message in _def_check(
                tmp_path / name, capsys, {"a.pietto": DEF_HEAD + relation.format(text)}
            )
        ]
        for name, text in (("called", "idi(missing)"), ("written", "missing"))
    ]
    assert reports[0] == reports[1]
    assert [report[0] for report in reports[0]].count("PIE-S2102") == 1


def _file_check(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], source: str
) -> list[tuple[str, str, int, int, str]]:
    path = _write(tmp_path / "single", "a.pietto", source)
    code = cli.main(["check", str(path), "--format", "json"])
    diagnostics = json.loads(capsys.readouterr().out)["diagnostics"]
    assert code == (1 if diagnostics else 0)
    return [
        (
            d["code"],
            Path(d["location"]["path"]).name,
            d["location"]["line"],
            d["location"]["column"],
            d["message"],
        )
        for d in diagnostics
    ]


DECLARATION_ERRORS = {
    "shapes, callables and types": (
        "shape S:\n    id: Int\n    t: Text\n    ok = check(nosuch > 0)\n"
        '    ix = index(id) when id + "a" > 0\n    flag = check(id + 1)\n'
        "    amt: Decimal(1, 2)\n    d: Int derive nosuch + 1\n"
        "    e: Text derive id + 1\n    f: Int derive count(id)\n"
        "    g: Int derive h + 1\n    h: Int derive g + 1\n"
        'source s: S = postgres.table("s")\n'
        "type M = Decimal(5, 9)\n"
        "constraint C(x: Int) -> Int:\n    return nosuch\n"
        "constraint P(x: Text, x: Text) -> Bool:\n    return x > 0\n"
        "derive D(x: Int) -> Text:\n    return x + 1\n"
        "derive N(v: Missing) -> Nada:\n    return v\n"
        "derive N(v: Int) -> Int:\n    return v\n"
    ),
    "def arguments": (
        "def twice(x: Int) -> Int: return x * 2\n"
        "constraint C(x: Text) -> Bool:\n    return twice(x) > 0\n"
        "shape Row:\n    id: Int\n    t: Text\n    ok = check(twice(t) > 0)\n"
        "    d: Int derive twice(t)\n"
    ),
}
_SCALE = "Decimal scale must be an integer from 0 to precision"
_TWICE = "Invalid argument for def twice at position 1 (x): expected Int, got Text"
DECLARATION_DIAGNOSTICS = {
    "shapes, callables and types": [
        ("PIE-S2102", "a.pietto", 4, 16, "Unknown field: nosuch"),
        (
            "PIE-S2105",
            "a.pietto",
            5,
            25,
            ANY,
        ),
        (
            "PIE-S2202",
            "a.pietto",
            6,
            18,
            "Expected Bool expression in shape check; a condition is a test: write `x != 0`",
        ),
        ("PIE-S2004", "a.pietto", 7, 10, _SCALE),
        ("PIE-S2102", "a.pietto", 8, 19, "Unknown field: nosuch"),
        (
            "PIE-S2402",
            "a.pietto",
            9,
            20,
            "Field derive body type does not match field type: e",
        ),
        (
            "PIE-S2308",
            "a.pietto",
            10,
            19,
            "Aggregate count() is not allowed in field derive body; use it only "
            "as a direct aliased select projection",
        ),
        ("PIE-S2504", "a.pietto", 11, 5, "Derived field cycle involving g"),
        ("PIE-S2004", "a.pietto", 14, 10, _SCALE),
        ("PIE-S2401", "a.pietto", 15, 25, "Constraint C must return Bool"),
        ("PIE-S2102", "a.pietto", 16, 12, "Unknown field: nosuch"),
        (
            "PIE-S2001",
            "a.pietto",
            17,
            23,
            "Duplicate parameter name in constraint P: x",
        ),
        (
            "PIE-S2105",
            "a.pietto",
            18,
            12,
            "Invalid operands for operator >: expected comparable operands, got Text "
            "and Int; compare a Text with a Text, such as a quoted literal",
        ),
        (
            "PIE-S2402",
            "a.pietto",
            20,
            12,
            "Derive D body type does not match declared return type",
        ),
        ("PIE-S2002", "a.pietto", 21, 13, "Unknown type: Missing"),
        ("PIE-S2002", "a.pietto", 21, 25, "Unknown type: Nada"),
        (
            "PIE-S2001",
            "a.pietto",
            23,
            1,
            "Duplicate symbol name in callable namespace: N",
        ),
    ],
    "def arguments": [
        ("PIE-S2395", "a.pietto", 3, 12, _TWICE),
        ("PIE-S2395", "a.pietto", 7, 16, _TWICE),
        ("PIE-S2395", "a.pietto", 8, 19, _TWICE),
    ],
}


@pytest.mark.parametrize("name", DECLARATION_ERRORS)
def test_a_project_checks_its_declarations_as_a_single_file_does(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str
) -> None:
    """Shape `check`, `index ... when` and field `derive` bodies, constraint
    and derive signatures and bodies, the callable namespace and Decimal
    type arguments report what a single file reports."""
    source = DECLARATION_ERRORS[name]
    expected = DECLARATION_DIAGNOSTICS[name]
    assert _def_check(tmp_path, capsys, {"a.pietto": source}) == expected
    assert _file_check(tmp_path, capsys, source) == expected


def test_a_module_checks_its_declarations_with_the_types_it_imports(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """An imported enum, renamed or through an alias of its module, is that
    enum; an imported Decimal alias is checked as Decimal; a Decimal argument
    is reported once, in the module that writes it."""
    models = (
        "enum Status:\n    active\n    inactive\n"
        "type Money = Decimal(10, 2)\ntype Stat = Status\n"
        "type Bad = Decimal(3, 9)\n"
        "export (\n    enum Status,\n    type Money,\n    type Stat,\n"
        "    type Bad,\n)\n"
    )
    main = (
        'from "models.pietto" import (\n    enum Status as S,\n    type Money,\n'
        "    type Stat,\n    type Bad,\n)\n"
        "derive D(x: Stat) -> S:\n    return x\n"
        "derive E(x: Money) -> Decimal:\n    return x\n"
        "derive G(x: Money) -> Int:\n    return x\n"
        'constraint H(x: S) -> Bool:\n    return x == "active"\n'
        "constraint K(x: Bad) -> Money:\n    return x > 1\n"
        "shape Row:\n    id: Int\n    m: Money\n    s: Stat\n"
        '    ok = check(m > 1 and s == "active")\n'
        '    bad = check(m + "a" > 1)\n'
        "    f: S derive s\n    g: Int derive m\n"
    )
    assert _def_check(
        tmp_path, capsys, {"main.pietto": main, "models.pietto": models}
    ) == [
        (
            "PIE-S2402",
            "main.pietto",
            12,
            12,
            "Derive G body type does not match declared return type",
        ),
        ("PIE-S2401", "main.pietto", 15, 25, "Constraint K must return Bool"),
        (
            "PIE-S2105",
            "main.pietto",
            22,
            17,
            "Invalid operands for operator +: expected numeric operands",
        ),
        (
            "PIE-S2402",
            "main.pietto",
            24,
            19,
            "Field derive body type does not match field type: g",
        ),
        ("PIE-S2004", "models.pietto", 6, 12, _SCALE),
    ]


def test_a_signature_type_whose_name_has_an_error_of_its_own_is_not_unknown(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """A name that an import collision or a duplicate declaration blocks
    reports that error alone; an undeclared name is PIE-S2002."""
    main = (
        'from "models.pietto" import (\n    enum Status,\n)\n'
        "shape Status:\n    id: Int\n"
        "type T = Int\ntype T = Text\n"
        "constraint C(x: Status, y: T, z: Missing) -> Bool:\n    return True\n"
    )
    models = "enum Status:\n    active\nexport (\n    enum Status,\n)\n"
    assert _def_check(
        tmp_path, capsys, {"main.pietto": main, "models.pietto": models}
    ) == [
        (
            "PIE-S2706",
            "main.pietto",
            2,
            10,
            "Import binding collides with a local declaration: Status",
        ),
        (
            "PIE-S2001",
            "main.pietto",
            7,
            1,
            "Duplicate symbol name in type namespace: T",
        ),
        ("PIE-S2002", "main.pietto", 8, 34, "Unknown type: Missing"),
    ]


_CALENDAR_PROJECT = (
    "shape Event:\n"
    "    id: Int\n"
    "    at: Timestamp\n"
    "    end_at: Timestamp | None\n"
    "    on: Date\n"
    "    event_key = unique(id)\n"
    'source events: Event = postgres.table("events")\n'
    "query calendar:\n"
    "    from events\n"
    "    select:\n"
    "        q = quarter(on)\n"
    "        wd = weekday(end_at)\n"
    "        doy = day_of_year(at)\n"
    "        iy = iso_year(on)\n"
    "        iw = iso_week(at)\n"
    "        s = second(at)\n"
    "        us = microsecond(end_at)\n"
    "        m = months_between(at, end_at)\n"
    "        later = add_months(at, 1)\n"
    '        week = date_trunc("week", on)\n'
    '        tick = date_trunc("second", end_at)\n'
)


def test_a_project_types_the_calendar_calls_as_a_single_file_does(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """`check --project` admits the calendar parts, `months_between`,
    `add_months` of a Timestamp and the new truncation units with the
    single-file types; a Date beside a Timestamp is the single-file error."""
    assert _def_check(tmp_path / "ok", capsys, {"main.pietto": _CALENDAR_PROJECT}) == []
    root = str(tmp_path / "ok" / "project")
    assert cli.main(["explain", "--project", root, "--format", "json"]) == 0
    (relation,) = json.loads(capsys.readouterr().out)["relations"]
    assert [
        (c["name"], c["type"]["name"], c["nullability"]) for c in relation["columns"]
    ] == [
        ("q", "Int", "non_null"),
        ("wd", "Int", "nullable"),
        ("doy", "Int", "non_null"),
        ("iy", "Int", "non_null"),
        ("iw", "Int", "non_null"),
        ("s", "Int", "non_null"),
        ("us", "Int", "nullable"),
        ("m", "Int", "nullable"),
        ("later", "Timestamp", "non_null"),
        ("week", "Date", "non_null"),
        ("tick", "Timestamp", "nullable"),
    ]
    mixed = _CALENDAR_PROJECT.replace(
        "months_between(at, end_at)", "months_between(on, at)"
    )
    assert _def_check(tmp_path / "mixed", capsys, {"main.pietto": mixed}) == [
        (
            "PIE-S2104",
            "main.pietto",
            18,
            13,
            "Invalid arguments for function months_between: expected two Dates or two "
            "Timestamps, got Date and Timestamp; date_of(ts) gives a Timestamp's Date",
        )
    ]


_TIME_PROJECT = (
    "shape Trip:\n"
    "    id: Int\n"
    "    start: Timestamp\n"
    "    stop: Timestamp | None\n"
    "    on: Date\n"
    "    seen: Instant\n"
    "    trip_key = unique(id)\n"
    'source trips: Trip = postgres.table("trips")\n'
    "query spans(home: Text):\n"
    "    from trips\n"
    "    let took = stop - start\n"
    "    where took > minutes(30)\n"
    "    select:\n"
    "        due = on + days(3)\n"
    "        later = start + hours(id)\n"
    "        seconds_taken = total_seconds(took)\n"
    '        shown = local(seen, "Europe/Paris")\n'
    '        read = instant(start, "UTC", "raise")\n'
    '        bucket = date_bin(minutes(15), start, "2024-01-01 00:00:00")\n'
    "        took\n"
)


def test_a_project_types_durations_and_instants_as_a_single_file_does(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    assert _def_check(tmp_path / "ok", capsys, {"main.pietto": _TIME_PROJECT}) == []
    root = str(tmp_path / "ok" / "project")
    assert cli.main(["explain", "--project", root, "--format", "json"]) == 0
    (relation,) = json.loads(capsys.readouterr().out)["relations"]
    assert [(c["name"], c["type"]["name"]) for c in relation["columns"]] == [
        ("due", "Date"),
        ("later", "Timestamp"),
        ("seconds_taken", "Decimal"),
        ("shown", "Timestamp"),
        ("read", "Instant"),
        ("bucket", "Timestamp"),
        ("took", "Duration"),
    ]
    # A zone that the caller gives is no literal of the query.
    given = _TIME_PROJECT.replace('"Europe/Paris"', "home")
    ((code, _, line, _, message),) = _def_check(
        tmp_path / "given", capsys, {"main.pietto": given}
    )
    assert (code, line) == ("PIE-S2104", 17)
    assert "a zone read from a field or a parameter is not available" in message


@pytest.mark.parametrize("name", ("Duration", "Instant"))
def test_a_type_that_a_module_declares_or_imports_wins_over_the_built_in_one(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str
) -> None:
    declared = f"type {name} = Int\n"
    reads = (
        f"shape Trip:\n    took: {name}\n"
        'source trips: Trip = postgres.table("trips")\n'
        "query spans:\n    from trips\n    select longer = took + 1\n"
    )
    own = {"main.pietto": declared + reads}
    assert _def_check(tmp_path / "own", capsys, own) == []
    # Another module's declaration means nothing here until an import brings it.
    apart = {"main.pietto": reads, "types.pietto": f"export (type {name})\n{declared}"}
    ((code, path, *_),) = _def_check(tmp_path / "apart", capsys, apart)
    assert (code, path) == ("PIE-S2105", "main.pietto")
    apart["main.pietto"] = f'from "types.pietto" import (type {name})\n{reads}'
    assert _def_check(tmp_path / "imported", capsys, apart) == []
    # A def takes no imported alias, one of this name included.
    apart["main.pietto"] += f"def longer(x: {name}) -> Int:\n    return x + 1\n"
    ((code, path, *_),) = _def_check(tmp_path / "def", capsys, apart)
    assert (code, path) == ("PIE-S2397", "main.pietto")


def test_an_imported_def_keeps_the_types_of_its_own_module(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    files = {
        "spans.pietto": "export (def late)\n"
        "def late(x: Timestamp, gap: Duration) -> Bool:\n"
        '    return x + gap > "2024-01-31 00:00:00"\n',
        "main.pietto": 'from "spans.pietto" import (def late)\n'
        "type Duration = Int\n"
        "shape Trip:\n    start: Timestamp\n    took: Duration\n"
        'source trips: Trip = postgres.table("trips")\n'
        "query result:\n    from trips\n"
        "    select long = took > 5, ends = late(start, minutes(took))\n",
    }
    assert _def_check(tmp_path / "ok", capsys, files) == []
    files["main.pietto"] = files["main.pietto"].replace("minutes(took)", "took")
    ((code, *_),) = _def_check(tmp_path / "mixed", capsys, files)
    assert code == "PIE-S2395"


def _write(root: Path, relative_path: str, source: str) -> Path:
    path = root / relative_path
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(source, encoding="utf-8")
    return path
