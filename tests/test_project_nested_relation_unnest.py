"""Unnest binding (S05): each Unnest let of a declaration body is its own
catalog occurrence that its one JOIN binds by identity; its argument, its
uses and its place are admitted or refused, before lowering exists."""

import json
from pathlib import Path
from typing import Any

import pytest

from pietto.cli import main as cli_main

# Twenty-two lines: the Collect read is 22:18, so a
# body's first line is 24, its Unnest let usually 25 (argument 25:20) and its
# JOIN 26.
HEAD = """shape Customer:
    id: Int
    name: Text
    id_key = unique(id)
shape Order:
    id: Int
    customer_id: Int
    total: Int
    id_key = unique(id)
source customers: Customer = postgres.table("customers")
source orders: Order = postgres.table("orders")
query parent:
    let all_orders:
        from orders
        select:
            id
            total
        order by id
    from customers
    select:
        id
        nested = collect all_orders
"""
# Completion builds the row of a producer with an authored JOIN, a set or a
# table function; its Collect output is typed before it, its other fields
# against the completed row.
JOINED_HEAD = HEAD.replace(
    "    from customers\n",
    "    from customers\n    let c2 = customers\n"
    "    inner join c2 on customers.id == c2.id\n",
).replace("        id\n        nested", "        id = customers.id\n        nested")


def _query(*lines: str, name: str = "expanded") -> str:
    return f"query {name}:\n" + "".join(f"    {line}\n" for line in lines)


def _root(tmp_path: Path, sources: dict[str, str]) -> Path:
    root = tmp_path / "project"
    root.mkdir(parents=True)
    (root / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    for name, source in sources.items():
        (root / name).write_text(source, encoding="utf-8")
    return root


_Checked = list[tuple[str, int, int, str, str | None]]


def _checked(
    capsys: pytest.CaptureFixture[str], tmp_path: Path, sources: dict[str, str]
) -> _Checked:
    """The complete ordered diagnostics of `pietto check --project`."""

    root = _root(tmp_path, sources)
    code = cli_main(["check", "--project", str(root), "--format", "json"])
    document = json.loads(capsys.readouterr().out)
    assert code == int(
        any(item["severity"] == "error" for item in document["diagnostics"])
    )
    return [
        (
            item["code"],
            item["location"]["line"],
            item["location"]["column"],
            item["message"],
            item["suggestion"],
        )
        for item in document["diagnostics"]
    ]


def _located(items: _Checked) -> list[tuple[str, int, int, str]]:
    return [(code, line, column, message) for code, line, column, message, _ in items]


# --- AC-01: catalog occurrences and identity ---


# --- AC-02: resolution by identity ---


def test_an_unnest_name_that_a_relation_also_has_stays_ambiguous(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    assert _checked(
        capsys,
        tmp_path,
        {
            "main.pietto": HEAD
            + _query("from parent", "let o = unnest(parent.nested)", "cross join o")
            + "    select:\n        id = parent.id\n"
            + _query("from orders", "select:", "    id", name="o")
        },
    ) == [("PIE-S2604", 26, 5, "Ambiguous JOIN input: o", None)]


# --- AC-03: an admitted Unnest checks like any other JOIN (D-S06-1) ---


ADMITTED = {
    "cross": ("cross join o",),
    "inner": ("inner join o on o.total > 10",),
    "left-true": ("left join o on True",),
    "left-where": ("left join o on True", "where o.total > 10"),
    "left-on-match": ("left join o on o.total > 10",),
    "on-reads-parent": ("left join o on o.total > parent.id",),
}


@pytest.mark.parametrize("join", ADMITTED.values(), ids=ADMITTED.keys())
def test_an_admitted_unnest_checks(
    tmp_path: Path,
    join: tuple[str, ...],
    capsys: pytest.CaptureFixture[str],
) -> None:
    source = HEAD + _query(
        "from parent",
        "let o = unnest(parent.nested)",
        *join,
        "select:",
        "    id = parent.id",
        "    total = o.total",
        "order by total desc, parent.id",
        "limit 3",
    )
    # A WHERE that asks for a match of the left join is a warning, not an error.
    warned = ["PIE-S2383"] if "where o.total > 10" in join else []
    assert [
        code for code, *_ in _checked(capsys, tmp_path, {"main.pietto": source})
    ] == warned


@pytest.mark.parametrize(
    "body",
    [
        (
            "let p = parent",
            "from p",
            "let o = unnest(p.nested)",
            "cross join o",
            "select:",
            "    id = p.id",
        ),
        (
            "from customers",
            "let p = parent",
            "left join p on customers.id == p.id",
            "let o = unnest(p.nested)",
            "left join o on True",
            "select:",
            "    name",
            "    total = o.total",
        ),
        (
            "from customers",
            "let p = parent",
            "inner join p on customers.id == p.id",
            "let o = unnest(p.nested)",
            "cross join o",
            "select:",
            "    name",
            "    total = o.total",
        ),
        (
            "from customers",
            "let p = parent",
            "cross join p",
            "let o = unnest(p.nested)",
            "cross join o",
            "select:",
            "    name",
            "    total = o.total",
        ),
    ],
    ids=["from-alias", "left-joined-parent", "join-binding", "cross-joined-parent"],
)
def test_an_unnest_of_an_alias_or_join_binding_checks(
    tmp_path: Path,
    body: tuple[str, ...],
    capsys: pytest.CaptureFixture[str],
) -> None:
    assert _checked(capsys, tmp_path, {"main.pietto": HEAD + _query(*body)}) == []


def test_an_unnest_of_an_imported_relation_and_of_a_joined_producer(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    producer = JOINED_HEAD + "export (\n    query parent,\n)\n"
    reader = 'from "main.pietto" import (\n    query parent,\n)\n' + _query(
        "from parent",
        "let o = unnest(parent.nested)",
        "cross join o",
        "select:",
        "    total = o.total",
    )
    # A producer whose row completion builds still types its Collect output.
    diagnostics = _checked(
        capsys, tmp_path, {"main.pietto": producer, "reader.pietto": reader}
    )
    assert diagnostics == []


_HANDED = {
    # The relations between `parent` and its reader, and the nested field that they
    # hand on to it.
    "once": (("from parent", "select:", "    id", "    nested"), ("nested",)),
    "renamed": (
        ("from parent", "select:", "    id = parent.id", "    rows = parent.nested"),
        ("rows",),
    ),
    "two names": (
        ("from parent", "select:", "    id", "    nested", "    rows = parent.nested"),
        ("rows", "nested"),
    ),
    "joined": (
        (
            "from customers",
            "inner join parent on parent.id == customers.id",
            "select:",
            "    id = customers.id",
            "    rows = parent.nested",
        ),
        ("rows",),
    ),
}


@pytest.mark.parametrize("twice", [False, True], ids=["one", "two"])
@pytest.mark.parametrize("imported", [False, True], ids=["local", "imported"])
@pytest.mark.parametrize(("body", "fields"), _HANDED.values(), ids=_HANDED.keys())
def test_an_unnest_of_a_collection_that_another_relation_hands_on(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    body: tuple[str, ...],
    fields: tuple[str, ...],
    imported: bool,
    twice: bool,
) -> None:
    """The reader's field is the Collect's own output under another owner, and
    under each name that its relations gave it."""

    parts = [HEAD, _query(*body, name="held")]
    last = "held"
    if twice:
        carried = tuple(f"    {field}" for field in fields)
        parts.append(_query("from held", "select:", "    id", *carried, name="again"))
        last = "again"
    readers = [
        _query(
            f"from {last}",
            f"let o = unnest({last}.{field})",
            "cross join o",
            "select:",
            f"    id = {last}.id",
            "    total = o.total",
            name=f"reader_{field}",
        )
        for field in fields
    ]
    sources = {"main.pietto": "".join(parts + readers)}
    if imported:
        port = f"(\n    query {last},\n)\n"
        sources = {
            "main.pietto": "".join(parts) + f"export {port}",
            "reader.pietto": f'from "main.pietto" import {port}' + "".join(readers),
        }
    assert _checked(capsys, tmp_path, sources) == []


def test_the_language_example_checks(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    source = (
        HEAD
        + _query("from parent", "let o = unnest(parent.nested)", "cross join o")
        + "    select:\n        id = parent.id\n        total = o.total\n"
    )
    root = _root(tmp_path, {"main.pietto": source})
    assert cli_main(["check", "--project", str(root)]) == 0
    assert capsys.readouterr().out == "Project check OK: .\nFiles checked: 1\n"
    assert _checked(capsys, tmp_path / "json", {"main.pietto": source}) == []


# --- AC-04 to AC-06: fields, references, nullability, presence and grain ---


@pytest.mark.parametrize(
    ("lines", "expected"),
    [
        (
            ("cross join o", "where o.missing > 1", "select:", "    id = parent.id"),
            [("PIE-S2102", 27, 11, "Unknown field: o.missing")],
        ),
        (
            ("cross join o", "select:", "    id = parent.id", "    m = o.missing"),
            [("PIE-S2102", 29, 13, "Unknown field: o.missing")],
        ),
        (
            ("left join o on o.missing == 1", "select:", "    id = parent.id"),
            [("PIE-S2335", 26, 20, "JOIN ON reference is unknown: o.missing")],
        ),
        (
            (
                "cross join o",
                "where parent.nested == parent.nested",
                "select:",
                "    id = parent.id",
            ),
            [
                (
                    "PIE-S2805",
                    27,
                    column,
                    "Nested relation field parent.nested cannot be read in WHERE: "
                    "a collected relation has no comparison, ordering, grouping or "
                    "scalar value.",
                )
                for column in (11, 28)
            ],
        ),
        (
            # `o` has an `id` too, so a bare `id` names no one input.
            ("cross join o", "select:", "    id", "    total = o.total"),
            [("PIE-S2335", 28, 9, "Ambiguous field: id; write parent.id or o.id")],
        ),
    ],
    ids=[
        "where-unknown",
        "select-unknown",
        "on-unknown",
        "parent-nested-read",
        "shared-name-alone",
    ],
)
def test_unnest_field_reads_report_what_alias_let_reads_report(
    tmp_path: Path,
    lines: tuple[str, ...],
    expected: list[tuple[str, int, int, str]],
    capsys: pytest.CaptureFixture[str],
) -> None:
    source = HEAD + _query("from parent", "let o = unnest(parent.nested)", *lines)
    unnest = _checked(capsys, tmp_path / "unnest", {"main.pietto": source})
    alias = _checked(
        capsys,
        tmp_path / "alias",
        {
            "main.pietto": HEAD
            + _query("from parent", "let o = kids", *lines)
            + _query("from orders", "select:", "    id", "    total", name="kids")
        },
    )
    assert _located(alias) == expected
    assert unnest == alias


# --- AC-07: a test-local oracle of the Unnest operators ---


def _unnest_rows(
    parents: list[tuple[str, list[int | None] | None]], kind: str, on: Any
) -> list[tuple[str, int | None]]:
    """Each output row of one Unnest JOIN over (parent, nested value) rows: a
    child row matches only when `on` is True (None and False never match),
    and a LEFT JOIN keeps one placeholder row per parent without a match."""

    rows: list[tuple[str, int | None]] = []
    for parent, nested in parents:
        matched = [child for child in (nested or []) if on(child) is True]
        rows.extend((parent, child) for child in matched)
        if kind == "left" and not matched:
            rows.append((parent, None))
    return rows


def _greater(limit: int) -> Any:
    return lambda value: None if value is None else value > limit


def test_the_unnest_oracle_minimal_counterexamples() -> None:
    parents: list[tuple[str, list[int | None] | None]] = [
        ("A", [7, 7]),
        ("A", [7, 7]),
        ("B", []),
    ]
    always = _greater(-1)
    assert len(_unnest_rows(parents, "cross", always)) == 4
    assert len(_unnest_rows(parents, "inner", always)) == 4
    assert len(_unnest_rows(parents, "left", always)) == 5
    assert _unnest_rows(parents, "left", _greater(10)) == [
        ("A", None),
        ("A", None),
        ("B", None),
    ]
    assert _unnest_rows([("C", None)], "left", always) == [("C", None)]
    assert _unnest_rows([("C", None)], "cross", always) == []
    # An UNKNOWN condition never matches: a None child joins no row.
    assert _unnest_rows([("D", [None])], "inner", _greater(10)) == []
    assert _unnest_rows([("D", [None])], "left", _greater(10)) == [("D", None)]


# --- AC-08, AC-09: PIE-S2807 and PIE-S2806, each alone ---


_REFUSED_USE = (
    "Read `o.field` after its JOIN; to use the unnested rows elsewhere, read "
    "this table or query with `from`."
)


def _read(use: str) -> str:
    return f"Unnest o is read only by its JOIN, not by {use}."


def _beside(construct: str, name: str = "o") -> str:
    return (
        f"Unnest {name} is not yet available beside {construct} in the same table "
        "or query: unnest in one table or query, and read it with `from` in "
        "another that does the rest."
    )


STD = ("from parent", "let o = unnest(parent.nested)")
REFUSED = {
    "right": (
        (*STD, "right join o on True", "select:", "    total = o.total"),
        [
            (
                26,
                5,
                "Unnest o can be joined only by cross, inner or left join.",
                "Write `cross join o`, `inner join o on ...` or `left join o on True`.",
            )
        ],
    ),
    "full": (
        (*STD, "full join o on True", "select:", "    total = o.total"),
        [
            (
                26,
                5,
                "Unnest o can be joined only by cross, inner or left join.",
                "Write `cross join o`, `inner join o on ...` or `left join o on True`.",
            )
        ],
    ),
    "two-joins": (
        (*STD, "cross join o", "cross join o", "select:", "    id = parent.id"),
        [(27, 5, "Unnest o is joined more than once: one JOIN reads an Unnest.", None)],
    ),
    "group-by": (
        (
            *STD,
            "cross join o",
            "group by parent.id",
            "select:",
            "    id = parent.id",
            "    n = count()",
        ),
        [(25, 5, _beside("GROUP BY"), None)],
    ),
    "aggregate": (
        (*STD, "cross join o", "select:", "    n = count()"),
        [(25, 5, _beside("an aggregate"), None)],
    ),
    "having": (
        (*STD, "cross join o", "select:", "    id = parent.id", "having count() > 1"),
        [(25, 5, _beside("HAVING"), None)],
    ),
    "window": (
        (
            *STD,
            "cross join o",
            "select:",
            "    id = parent.id",
            "    r = row_number() window(order by o.total)",
        ),
        [(25, 5, _beside("a window"), None)],
    ),
    "qualify": (
        (
            *STD,
            "cross join o",
            "select:",
            "    id = parent.id",
            "qualify row_number() window(order by parent.id) == 1",
        ),
        [(25, 5, _beside("QUALIFY"), None)],
    ),
    "distinct": (
        (*STD, "cross join o", "select distinct:", "    id = parent.id"),
        [(25, 5, _beside("SELECT DISTINCT"), None)],
    ),
    "any": (
        (
            *STD,
            "cross join o",
            "where any(x.total > 1 for x in o)",
            "select:",
            "    id = parent.id",
        ),
        [(25, 5, _beside("any(...)"), None)],
    ),
    "collect-other": (
        (
            "let k:",
            "    from orders",
            "    select:",
            "        id",
            "    order by id",
            *STD,
            "cross join o",
            "select:",
            "    id = parent.id",
            "    ks = collect k",
        ),
        [(30, 5, _beside("a Collect read"), None)],
    ),
    "two-unnests": (
        (
            *STD,
            "let o2 = unnest(parent.nested)",
            "cross join o",
            "cross join o2",
            "select:",
            "    id = parent.id",
        ),
        [
            (25, 5, _beside("another Unnest"), None),
            (26, 5, _beside("another Unnest", "o2"), None),
        ],
    ),
    "unnest-of-unnest": (
        (
            *STD,
            "cross join o",
            "let o2 = unnest(o.total)",
            "cross join o2",
            "select:",
            "    id = parent.id",
        ),
        [
            (25, 5, _beside("another Unnest"), None),
            (27, 5, _beside("another Unnest", "o2"), None),
        ],
    ),
    "right-before": (
        (
            "from parent",
            "let c = customers",
            "right join c on parent.id == c.id",
            "let o = unnest(parent.nested)",
            "cross join o",
            "select:",
            "    total = o.total",
        ),
        [
            (
                27,
                5,
                _beside("a RIGHT or FULL JOIN that may null-extend parent"),
                None,
            )
        ],
    ),
    # A FULL JOIN target is refused here, never by PIE-S2806, whose CROSS,
    # INNER or LEFT JOIN text refuses a RIGHT JOIN target.
    "full-join-target": (
        (
            "from customers",
            "let p = parent",
            "full join p on customers.id == p.id",
            "let o = unnest(p.nested)",
            "cross join o",
            "select:",
            "    total = o.total",
        ),
        [(27, 5, _beside("a RIGHT or FULL JOIN that may null-extend p"), None)],
    ),
    "relation-let": (
        (
            "let inner_rows:",
            "    from parent",
            "    let o = unnest(parent.nested)",
            "    cross join o",
            "    select:",
            "        t = o.total",
            "from inner_rows",
            "select:",
            "    t",
        ),
        [
            (
                26,
                9,
                "Unnest o is not yet available in a relation let: unnest in the "
                "table or query itself.",
                None,
            )
        ],
    ),
    "from": (
        (
            "let o = unnest(parent.nested)",
            "from o",
            "cross join o",
            "select:",
            "    t = o.total",
        ),
        [(25, 5, _read("from"), _REFUSED_USE)],
    ),
    "join-before-let": (
        (
            "from parent",
            "cross join o",
            "let o = unnest(parent.nested)",
            "cross join o",
            "select:",
            "    id = parent.id",
        ),
        [(25, 5, _read("a JOIN written before the let"), _REFUSED_USE)],
    ),
    "exists": (
        (*STD, "cross join o", "where exists o", "select:", "    id = parent.id"),
        [(27, 11, _read("exists"), _REFUSED_USE)],
    ),
    "scalar": (
        (*STD, "cross join o", "select:", "    x = scalar o.total"),
        [(28, 13, _read("scalar"), _REFUSED_USE)],
    ),
    "in": (
        (*STD, "cross join o", "where parent.id in o", "select:", "    x = parent.id"),
        [(27, 11, _read("in"), _REFUSED_USE)],
    ),
    "not-in": (
        (
            *STD,
            "cross join o",
            "where parent.id not in o",
            "select:",
            "    x = parent.id",
        ),
        [(27, 11, _read("not in"), _REFUSED_USE)],
    ),
    "collect": (
        (*STD, "cross join o", "select:", "    x = parent.id", "    again = collect o"),
        [(29, 17, _read("collect"), _REFUSED_USE)],
    ),
    "set-operation": (
        (
            "let a:",
            "    from orders",
            "    select:",
            "        id",
            "let b:",
            "    union all a, o",
            *STD,
            "cross join o",
            "select:",
            "    id = parent.id",
        ),
        [(29, 22, _read("a set operation"), _REFUSED_USE)],
    ),
    "let": (
        (
            *STD,
            "let o2 = o",
            "cross join o",
            "cross join o2",
            "select:",
            "    id = parent.id",
        ),
        [(26, 5, _read("a let"), _REFUSED_USE)],
    ),
}


@pytest.mark.parametrize(("body", "expected"), REFUSED.values(), ids=REFUSED.keys())
def test_an_unnest_use_or_place_that_is_not_admitted_is_one_pie_s2807(
    tmp_path: Path,
    body: tuple[str, ...],
    expected: list[tuple[int, int, str, str | None]],
    capsys: pytest.CaptureFixture[str],
) -> None:
    assert _checked(capsys, tmp_path, {"main.pietto": HEAD + _query(*body)}) == [
        ("PIE-S2807", line, column, message, suggestion)
        for line, column, message, suggestion in expected
    ]


def test_a_capture_line_of_an_unnest_is_one_pie_s2807(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    source = HEAD + (
        "query expanded:\n"
        "    let same:\n"
        "        capture o\n"
        "        from orders\n"
        "        where orders.id == o.id\n"
        "        select:\n"
        "            id\n"
        "    from parent\n"
        "    let o = unnest(parent.nested)\n"
        "    cross join o\n"
        "    where exists same\n"
        "    select:\n"
        "        total = o.total\n"
    )
    assert _checked(capsys, tmp_path, {"main.pietto": source}) == [
        ("PIE-S2807", 25, 9, _read("a capture line"), _REFUSED_USE)
    ]


@pytest.mark.parametrize(
    "local",
    [
        ("    let o = orders", "    from o"),
        (
            "    from customers",
            "    let o = orders",
            "    inner join o on o.customer_id == customers.id",
        ),
    ],
    ids=["from", "join"],
)
def test_a_relation_let_that_names_its_own_o_reads_that_one(
    tmp_path: Path,
    local: tuple[str, ...],
    capsys: pytest.CaptureFixture[str],
) -> None:
    # The Unnest is not visible in a let body, which reads its own `o`.
    body = (
        "let side:",
        *local,
        "    select:",
        "        oid = o.id",
        "from parent",
        "let o = unnest(parent.nested)",
        "cross join o",
        "let s = side",
        "inner join s on s.oid == o.id",
        "select:",
        "    t = o.total",
    )
    assert _checked(capsys, tmp_path, {"main.pietto": HEAD + _query(*body)}) == []


_NOT_BEFORE = (
    "Write `let o = unnest(binding.field)` after the FROM or JOIN whose binding "
    "has the nested field."
)


def _not_visible(argument: str, binding: str) -> str:
    return (
        f"Unnest argument {argument} is not available: {binding} is not the FROM "
        "input or a CROSS, INNER or LEFT JOIN written before let o."
    )


ARGUMENTS = {
    "unknown-binding": (
        ("from parent", "let o = unnest(nobody.nested)", "cross join o"),
        [(25, 20, _not_visible("nobody.nested", "nobody"), _NOT_BEFORE)],
    ),
    "later-binding": (
        (
            "from customers",
            "let o = unnest(pp.nested)",
            "let pp = parent",
            "inner join pp on customers.id == pp.id",
            "cross join o",
        ),
        [(25, 20, _not_visible("pp.nested", "pp"), _NOT_BEFORE)],
    ),
    "let-before-from": (
        ("let o = unnest(parent.nested)", "from parent", "cross join o"),
        [(24, 20, _not_visible("parent.nested", "parent"), _NOT_BEFORE)],
    ),
    "right-join-target": (
        (
            "from customers",
            "let p = parent",
            "right join p on customers.id == p.id",
            "let o = unnest(p.nested)",
            "cross join o",
        ),
        [(27, 20, _not_visible("p.nested", "p"), _NOT_BEFORE)],
    ),
    "from-alias-name": (
        ("let p = parent", "from p", "let o = unnest(parent.nested)", "cross join o"),
        [
            (
                26,
                20,
                "Unnest argument parent.nested is not available: FROM reads parent "
                "as p; write `unnest(p.nested)`.",
                "Write `unnest(p.nested)`.",
            )
        ],
    ),
    "table-function": (
        (
            "from generate_series(1, 3, 1) as n",
            "let o = unnest(n.nested)",
            "cross join o",
        ),
        [
            (
                25,
                20,
                "Unnest argument n.nested is not available: n is a table function, "
                "which has no nested fields.",
                None,
            )
        ],
    ),
}


@pytest.mark.parametrize(("body", "expected"), ARGUMENTS.values(), ids=ARGUMENTS.keys())
def test_an_unnest_argument_binding_that_is_not_admitted_is_one_pie_s2806(
    tmp_path: Path,
    body: tuple[str, ...],
    expected: list[tuple[int, int, str, str | None]],
    capsys: pytest.CaptureFixture[str],
) -> None:
    source = HEAD + _query(*body, "select:", "    x = 1")
    assert _checked(capsys, tmp_path, {"main.pietto": source}) == [
        ("PIE-S2806", line, column, message, suggestion)
        for line, column, message, suggestion in expected
    ]


def _field_type(argument: str, field: str, binding: str, type_name: str) -> str:
    return (
        f"Unnest argument {argument} is not available: field {field} of {binding} "
        f"has type {type_name}; only a field that a `collect` SELECT item outputs "
        "can be unnested."
    )


SET_HEAD = HEAD + "query both:\n    union all customers, customers\n"
SERIES = (
    "let v:",
    "    from generate_series(1, 3, 1) as n",
    "    select:",
    "        n",
    "from v",
)
FIELDS = {
    "unknown-field": (
        HEAD + _query("from parent", "let o = unnest(parent.missing)", "cross join o"),
        [("PIE-S2102", 25, 20, "Unknown field: parent.missing")],
    ),
    "scalar-field": (
        HEAD + _query("from parent", "let o = unnest(parent.id)", "cross join o"),
        [("PIE-S2806", 25, 20, _field_type("parent.id", "id", "parent", "Int"))],
    ),
    "joined-producer-unknown-field": (
        JOINED_HEAD
        + _query("from parent", "let o = unnest(parent.missing)", "cross join o"),
        [("PIE-S2102", 27, 20, "Unknown field: parent.missing")],
    ),
    "joined-producer-scalar-field": (
        JOINED_HEAD
        + _query("from parent", "let o = unnest(parent.id)", "cross join o"),
        [("PIE-S2806", 27, 20, _field_type("parent.id", "id", "parent", "Int"))],
    ),
    "set-producer-unknown-field": (
        SET_HEAD + _query("from both", "let o = unnest(both.missing)", "cross join o"),
        [("PIE-S2102", 27, 20, "Unknown field: both.missing")],
    ),
    "series-let-scalar-field": (
        HEAD + _query(*SERIES, "let o = unnest(v.n)", "cross join o"),
        [("PIE-S2806", 29, 20, _field_type("v.n", "n", "v", "Int"))],
    ),
    "series-let-unknown-field": (
        HEAD + _query(*SERIES, "let o = unnest(v.missing)", "cross join o"),
        [("PIE-S2102", 29, 20, "Unknown field: v.missing")],
    ),
}


@pytest.mark.parametrize(("source", "expected"), FIELDS.values(), ids=FIELDS.keys())
def test_an_unnest_field_that_is_no_typed_collect_output_reports_once(
    tmp_path: Path,
    source: str,
    expected: list[tuple[str, int, int, str]],
    capsys: pytest.CaptureFixture[str],
) -> None:
    # With no PIE-S2333, PIE-S2334 or PIE-S2335 of its JOIN.
    assert (
        _located(
            _checked(
                capsys,
                tmp_path,
                {"main.pietto": source + "    select:\n        x = 1\n"},
            )
        )
        == expected
    )


@pytest.mark.parametrize(
    ("source", "expected"),
    [
        (
            HEAD
            + "query both:\n    union all parent, parent\n"
            + _query("from both", "let o = unnest(both.nested)", "cross join o"),
            [
                *(
                    (
                        "PIE-S2805",
                        24,
                        column,
                        "Set operand parent outputs nested relation field nested: a "
                        "set operation over a collected relation is not available.",
                    )
                    for column in (15, 23)
                ),
            ],
        ),
        (
            HEAD.replace(
                "        nested = collect all_orders\n",
                "        nested = collect all_orders\n        z = None\n",
            )
            + _query("from parent", "let o = unnest(parent.z)", "cross join o"),
            [
                (
                    "PIE-S2333",
                    23,
                    13,
                    "A None output has no type in a project: select a typed value that may be None instead, such as `x if test else None` with a typed `x`, or a field of a typed VALUES let",
                )
            ],
        ),
    ],
    ids=["set-of-collected", "producer-not-completed"],
)
def test_an_unnest_field_whose_producer_reports_its_own_error_reports_nothing(
    tmp_path: Path,
    source: str,
    expected: list[tuple[str, int, int, str]],
    capsys: pytest.CaptureFixture[str],
) -> None:
    assert (
        _located(
            _checked(
                capsys,
                tmp_path,
                {"main.pietto": source + "    select:\n        x = 1\n"},
            )
        )
        == expected
    )


@pytest.mark.parametrize("output", ["", "        z = None\n"], ids=["", "none-output"])
def test_an_unnest_of_a_refused_collect_reports_only_the_producer_error(
    tmp_path: Path,
    output: str,
    capsys: pytest.CaptureFixture[str],
) -> None:
    # The None output of the relation is no proven cause, so its fallback stays out too.
    source = HEAD.replace("        order by id\n", "") + output
    source += _query(
        "from parent",
        "let o = unnest(parent.nested)",
        "cross join o",
        "select:",
        "    total = o.total",
    )
    assert [
        (code, line, column)
        for code, line, column, _, _ in _checked(
            capsys, tmp_path, {"main.pietto": source}
        )
    ] == [("PIE-S2804", 21, 18)]


@pytest.mark.parametrize(
    ("where", "order", "ends"),
    [
        ("where lines.order_id == orders.id", "seq", None),
        ("where lines.order_id == orders.id", "amount", "`seq`"),
        # Without the test, a list holds the lines of every order.
        ("", "seq", "`order_id`"),
        ("", "order_id, seq", None),
        ("", "amount", None),
    ],
)
def test_a_collect_needs_an_order_whose_ties_change_no_list(
    tmp_path: Path,
    where: str,
    order: str,
    ends: str | None,
    capsys: pytest.CaptureFixture[str],
) -> None:
    selected = "amount" if (where, order) == ("", "amount") else "seq, amount"
    source = (
        "shape Order:\n    id: Int\n    order_key = unique(id)\n\n"
        "shape Line:\n    order_id: Int\n    seq: Int\n    amount: Int\n"
        "    line_key = unique(order_id, seq)\n\n"
        'source orders: Order = postgres.table("orders")\n'
        'source lines: Line = postgres.table("lines")\n\n'
        "query result:\n    let own:\n        capture orders\n"
        "        from lines\n"
        + (f"        {where}\n" if where else "")
        + f"        select {selected}\n        order by {order}\n"
        "    from orders\n    select orders.id, own = collect own\n"
    )
    found = _checked(capsys, tmp_path, {"main.pietto": source})
    assert [code for code, *_ in found] == ([] if ends is None else ["PIE-S2804"])
    if ends is not None:
        assert f"in let own, end it with {ends}" in str(found[0][-1])


@pytest.mark.parametrize(
    ("let", "expected"),
    [
        (
            "    let own:\n        union all:\n            from orders\n"
            "            from orders\n",
            "Relation let own read by `collect` has no ORDER BY, and a set operation and "
            "a VALUES body take none: read own with `from` in another let that ends in "
            "`order by`, and collect that let.",
        ),
        (
            "    let own:\n        values(id: Int):\n            1\n            2\n",
            "Relation let own read by `collect` has no ORDER BY, and a set operation and "
            "a VALUES body take none: read own with `from` in another let that ends in "
            "`order by`, and collect that let.",
        ),
        (
            "    let own:\n        from orders\n        let c = customers\n"
            "        inner join c on c.id == orders.customer_id\n"
            "        select orders.id, c.name\n",
            "Relation let own read by `collect` has no ORDER BY: add `order by` to own and "
            "end it with a unique field, such as a key, because rows that tie on every key "
            "have no promised order.",
        ),
    ],
    ids=["set", "values", "join"],
)
def test_a_collected_let_without_an_order_names_its_way(
    tmp_path: Path, let: str, expected: str, capsys: pytest.CaptureFixture[str]
) -> None:
    source = f"{HEAD}query result:\n{let}    from customers\n"
    source += "    select id, own = collect own\n"
    line = source.count("\n")
    assert _located(_checked(capsys, tmp_path, {"main.pietto": source})) == [
        ("PIE-S2804", line, 22, expected)
    ]


@pytest.mark.parametrize(
    ("joined", "expected"),
    [
        ("on c.nope == orders.customer_id", ("PIE-S2335", 26, 21)),
        ("on c.id == orders.customer_id", None),
    ],
    ids=["fails", "completes"],
)
def test_a_list_of_joined_rows_reports_only_what_its_relation_reports(
    tmp_path: Path,
    joined: str,
    expected: tuple[str, int, int] | None,
    capsys: pytest.CaptureFixture[str],
) -> None:
    source = HEAD + _query(
        "from orders",
        "let c = customers",
        f"inner join c {joined}",
        "select orders.id, orders.customer_id, c.name, twice = orders.total * 2",
        name="named",
    )
    source += _query(
        "let own:",
        "    capture customers",
        "    from named",
        "    where named.customer_id == customers.id",
        "    select id, name, twice",
        "    order by id",
        "from customers",
        "select id, own = collect own",
        name="listed",
    )
    source += _query(
        "from listed",
        "let o = unnest(listed.own)",
        "left join o on o.twice > 1",
        "select listed.id, o.name",
    )
    found = _located(_checked(capsys, tmp_path, {"main.pietto": source}))
    assert [item[:3] for item in found] == ([] if expected is None else [expected])


@pytest.mark.parametrize(
    ("argument", "join", "expected"),
    [
        (
            "parent.id",
            "cross join o on True",
            [("PIE-S2806", 25, 20), ("PIE-S2336", 26, 5)],
        ),
        (
            "parent.zzz",
            "cross join o on True",
            [("PIE-S2102", 25, 20), ("PIE-S2336", 26, 5)],
        ),
        (
            "parent.id",
            "inner join o on parent.id",
            [("PIE-S2806", 25, 20), ("PIE-S2202", 26, 21)],
        ),
        (
            "parent.id",
            'inner join o on parent.id + "x"',
            [("PIE-S2806", 25, 20), ("PIE-S2105", 26, 21)],
        ),
    ],
)
def test_an_unnest_argument_error_retires_only_the_input_diagnostics_of_its_join(
    tmp_path: Path,
    argument: str,
    join: str,
    expected: list[tuple[str, int, int]],
    capsys: pytest.CaptureFixture[str],
) -> None:
    source = HEAD + _query(
        "from parent", f"let o = unnest({argument})", join, "select:", "    x = 1"
    )
    assert [
        (code, line, column)
        for code, line, column, _, _ in _checked(
            capsys, tmp_path, {"main.pietto": source}
        )
    ] == expected


@pytest.mark.parametrize(
    "before",
    [
        ("from parent", "cross join parent"),
        ("from parent", "cross join nosuch"),
        ("from nosuch",),
    ],
    ids=["several-inputs", "unknown-join", "unknown-from"],
)
def test_an_unnest_of_a_binding_that_is_not_one_relation_keeps_its_join_diagnostics(
    tmp_path: Path,
    before: tuple[str, ...],
    capsys: pytest.CaptureFixture[str],
) -> None:
    """D-S05-2: no input wins, and its JOIN reports what any JOIN reports."""

    binding = before[-1].split()[-1]
    lines = ("cross join o", "select:", "    t = o.total")
    unnest = _checked(
        capsys,
        tmp_path / "unnest",
        {
            "main.pietto": HEAD
            + _query(*before, f"let o = unnest({binding}.nested)", *lines)
        },
    )
    alias = _checked(
        capsys,
        tmp_path / "alias",
        {
            "main.pietto": HEAD
            + _query(*before, "let o = kids", *lines)
            + _query("from orders", "select:", "    id", "    total", name="kids")
        },
    )
    assert unnest == alias
    # The JOIN follows the reported failure of an earlier input or JOIN, as
    # any JOIN does, so it reports nothing of its own.
    assert 25 + len(before) not in {item[1] for item in alias}


def test_a_header_parameter_named_like_an_unnest_field_collides_as_after_an_alias_let(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    lines = ("cross join o", "select:", "    pid = parent.id", "    t = total")
    name = "expanded(total: Int)"
    unnest = _checked(
        capsys,
        tmp_path / "unnest",
        {
            "main.pietto": HEAD
            + _query("from parent", "let o = unnest(parent.nested)", *lines, name=name)
        },
    )
    alias = _checked(
        capsys,
        tmp_path / "alias",
        {
            "main.pietto": HEAD
            + _query("from parent", "let o = orders", *lines, name=name)
        },
    )
    collision = (
        "PIE-S2354",
        23,
        16,
        "Query parameter name is also a field, let, relation, output or window name.",
    )
    assert _located(alias) == [collision]
    assert _located(unnest) == [collision]


# --- AC-10, AC-11: inherited JOIN diagnostics and unchanged neighbours ---


def test_a_right_join_after_an_unnest_reports_what_it_reports_after_an_alias_let(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    lines = (
        "cross join o",
        "let r = orders",
        "right join r",
        "select:",
        "    x = parent.id",
    )
    unnest = _checked(
        capsys,
        tmp_path / "unnest",
        {
            "main.pietto": HEAD
            + _query("from parent", "let o = unnest(parent.nested)", *lines)
        },
    )
    alias = _checked(
        capsys,
        tmp_path / "alias",
        {
            "main.pietto": HEAD
            + _query("from parent", "let o = kids", *lines)
            + _query("from orders", "select:", "    id", "    total", name="kids")
        },
    )
    assert unnest == alias
    assert alias == [
        ("PIE-S2335", 28, 5, "JOIN source binding is unknown.", unnest[0][4]),
        (
            "PIE-S2333",
            28,
            5,
            "JOIN r: write `on` with the condition that matches parent or o to orders",
            unnest[1][4],
        ),
    ]


def test_an_unnest_let_without_its_join_keeps_its_ordinary_call(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    source = HEAD + _query(
        "from parent", "let o = unnest(parent.nested)", "select:", "    id"
    )
    assert [
        (code, line, column)
        for code, line, column, _, _ in _checked(
            capsys, tmp_path, {"main.pietto": source}
        )
    ] == [("PIE-S2103", 25, 13), ("PIE-S2805", 25, 20)]


# --- AC-12, AC-13: one authority, one visibility rule, determinism ---


def test_unnest_checks_are_independent_of_their_order(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    sources = [
        HEAD + _query(*body, "select:", "    x = 1")
        for body in (
            *(body for body, _ in REFUSED.values()),
            *(body for body, _ in ARGUMENTS.values()),
        )
    ]
    forward = [
        _checked(capsys, tmp_path / f"f{index}", {"main.pietto": source})
        for index, source in enumerate(sources)
    ]
    backward = [
        _checked(capsys, tmp_path / f"b{index}", {"main.pietto": source})
        for index, source in reversed(list(enumerate(sources)))
    ]
    assert forward == backward[::-1]
    assert all(items for items in forward)


# --- A collected list has no order ---


@pytest.mark.parametrize(
    ("lines", "name", "line"),
    [
        (("group by nested", "select nested, n = count()"), "nested", 28),
        (("group by id, nested", "select id, y = nested, n = count()"), "y", 28),
        (("group by nested", "select id = nested, n = count()"), "id", 28),
        (("select y = nested, id",), "y", 27),
    ],
    ids=["key", "renamed-key", "key-named-as-a-field", "renamed-field"],
)
def test_an_order_by_an_output_that_shows_a_list_is_refused(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    lines: tuple[str, ...],
    name: str,
    line: int,
) -> None:
    """A grouped one ended `check` with a traceback."""
    # A list is a group key only where its order never ties.
    keyed = "    total: Int\n    order_key = unique(id)\n"
    head = HEAD.replace("    total: Int\n", keyed)
    body = _query("from parent", *lines, f"order by {name}")
    assert _located(_checked(capsys, tmp_path, {"main.pietto": head + body})) == [
        (
            "PIE-S2805",
            line,
            14,
            f"Nested relation field {name} cannot be read in ORDER BY: a collected "
            "relation has no comparison, ordering, grouping or scalar value.",
        )
    ]
    unordered = {"main.pietto": head + _query("from parent", *lines)}
    assert not _checked(capsys, tmp_path / "unordered", unordered)
