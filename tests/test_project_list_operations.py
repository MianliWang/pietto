"""List operations of one row over its collected field in a `schema_version =
2` project: `len(c.xs)`, `sum(... for o in c.xs [if TEST])` and
`any(TEST for o in c.xs)`.

Each is one value per row, typed Int, Int and Bool, None exactly when the
row may have no container; it is admitted in a SELECT item, a row `let` or the
WHERE of a table or query without JOIN, GROUP BY, aggregate, DISTINCT, window
or QUALIFY. Every other spelling or place reports one exact diagnostic.
"""

from __future__ import annotations

import json
from pathlib import Path

import pytest

from pietto.cli import main as cli_main

HEAD = """shape Row:
    id: Int
shape Kid:
    id: Int
    amount: Int | None
    paid: Bool | None
    price: Decimal
source rows: Row = postgres.table("rows")
source kids: Kid = postgres.table("kids")
query parent:
    let mine:
        capture rows
        from kids
        where kids.id == rows.id
        select:
            id
            amount
            paid
            price
        order by id
    from rows
    select:
        id
        xs = collect mine
"""


def _root(tmp_path: Path, body: str, schema_version: int = 2) -> Path:
    root = tmp_path / "project"
    root.mkdir()
    (root / "pietto.toml").write_text(
        f'schema_version = {schema_version}\n[sources]\ninclude = ["*.pietto"]\n',
        encoding="utf-8",
    )
    (root / "main.pietto").write_text(HEAD + body, encoding="utf-8")
    return root


def _query(name: str, *items: str, tail: str = "") -> str:
    lines = [f"query {name}:", "    from parent", tail]
    lines += ["    select:", "        id", *(f"        {item}" for item in items)]
    return "\n".join(line for line in lines if line) + "\n"


ADMITTED = (
    "n = len(parent.xs)",
    "total = sum(o.amount for o in parent.xs)",
    "paid_total = sum(o.amount for o in parent.xs if o.paid)",
    "paid_count = sum(1 for o in parent.xs if o.paid)",
    "has_paid = any(o.paid for o in parent.xs)",
    "has_big = any(o.amount > 3 and o.id < 2 for o in parent.xs)",
    "plus = len(parent.xs) + 1",
)


# An element is another row than the one that reads the list: an outer read
# is never rewritten to a field of the element.
_OUTSIDE = (
    "read the element's fields as `o.f` and the row's values outside the generator"
)
# Spellings refused before semantic analysis: the first rule each breaks.
GATED = (
    (
        "b = sum(1 for o in parent.xs)",
        "sum(",
        "PIE-S2334",
        "sum(1 for o in parent.xs) counts every element",
        "write `len(parent.xs)`",
    ),
    (
        "b = sum(o.amount + 1 for o in parent.xs)",
        "sum(",
        "PIE-S2315",
        "sum of a list adds 1 or one field of o; expression bodies are not "
        "supported yet",
        None,
    ),
    (
        "b = sum(o.amount if o.paid else 0 for o in parent.xs)",
        "sum(",
        "PIE-S2315",
        "sum of a list adds 1 or one field of o; expression bodies are not "
        "supported yet",
        "filter with `if` after the source: `sum(o.f for o in parent.xs if ...)`",
    ),
    (
        "b = sum(amount for o in parent.xs)",
        "sum(",
        "PIE-S2315",
        "sum of a list adds 1 or one field of o; expression bodies are not "
        "supported yet",
        "read the element as `o.amount`",
    ),
    (
        "b = any(o.paid for o in parent.xs if o.id > 1)",
        "any(",
        "PIE-S2334",
        "any takes its test in the body",
        "write `any(p and q for o in parent.xs)`",
    ),
    (
        "b = len(o for o in parent.xs)",
        "len(",
        "PIE-S2334",
        "len takes no generator",
        "count the list with `len(parent.xs)`",
    ),
    (
        "b = count(1 for o in parent.xs if o.paid)",
        "count(",
        "PIE-S2334",
        "count takes no generator",
        "count the matching elements with `sum(1 for o in parent.xs if ...)`",
    ),
    (
        "b = max(o.amount for o in parent.xs)",
        "max(",
        "PIE-S2334",
        "max takes no generator; a list max is not available",
        "`sum` and `any` take a list generator",
    ),
    (
        "b = all(o.paid for o in parent.xs)",
        "all(",
        "PIE-S2334",
        "all takes no list generator",
        "`sum` and `any` take a list generator",
    ),
    (
        "b = first(o.amount for o in parent.xs)",
        "first(",
        "PIE-S2334",
        "first takes no generator; a list first is not available",
        "`sum` and `any` take a list generator",
    ),
    (
        "b = sum(o.amount for o in parent.xs if id > 1)",
        "id > 1",
        "PIE-S2334",
        "Generator reads id outside its member",
        _OUTSIDE,
    ),
    (
        "b = any(parent.id > 1 for o in parent.xs)",
        "parent.id",
        "PIE-S2334",
        "Generator reads parent.id outside its member",
        _OUTSIDE,
    ),
    (
        "b = any(len(parent.xs) > 0 for o in parent.xs)",
        "parent.xs) > 0",
        "PIE-S2334",
        "Generator reads parent.xs outside its member",
        _OUTSIDE,
    ),
    (
        "b = len(xs)",
        "xs)",
        "PIE-S2334",
        "len reads a row's collected list through its row",
        "write `len(parent.xs)`",
    ),
    (
        "b = sum(o.amount for o in xs)",
        "xs)",
        "PIE-S2301",
        "Unknown or unavailable generator source: xs",
        "a row's collected list is read through its row: `for o in parent.xs`",
    ),
)


# Spellings the project checks refuse with the element's or the field's types.


def test_the_project_check_json_reports_a_list_refusal_with_its_hint(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    root = _root(tmp_path, _query("stats", *ADMITTED[:2], GATED[0][0]))

    assert cli_main(["check", "--project", str(root), "--format", "json"]) == 1
    document = json.loads(capsys.readouterr().out)
    assert [
        (
            item["code"],
            item["location"]["line"],
            item["location"]["column"],
            item["suggestion"],
        )
        for item in document["diagnostics"]
    ] == [("PIE-S2334", 31, 13, "write `len(parent.xs)`")]
