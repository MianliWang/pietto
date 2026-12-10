"""Shared Project IR source fixtures and bounded test oracles."""

from pathlib import Path

from _pietto_project_join import _source as _join_source
from pietto._project.project_final_outputs import (
    ProjectCompletedEffectiveOutput,
    ProjectCompletedSetOutput,
)


def set_source(
    operator: str = "union",
    quantifier: str = "all",
    *,
    right_type: str = "Int",
    operands: tuple[str, ...] = ("lhs", "rhs"),
    replay: bool = True,
) -> str:
    operands_text = (
        f":\n        from {operands[0]}\n"
        if len(operands) == 1
        else f" {', '.join(operands)}\n"
    )
    text = f"""shape Left:
    id: Int
shape Right:
    other: {right_type} | None
source lhs: Left = postgres.table("lhs")
source rhs: Right = postgres.table("rhs")
table combined:
    {operator}{(" " + quantifier) if quantifier else ""}{operands_text}"""
    if replay:
        text += "query result:\n    from combined\n    select:\n        id\n"
    return text


def set_entry(completed, name: str = "combined"):
    entries = tuple(
        entry
        for entry in completed.effective_outputs.entries
        if entry.owner.definition.name == name
    )
    assert len(entries) == 1
    assert isinstance(
        entries[0], (ProjectCompletedSetOutput, ProjectCompletedEffectiveOutput)
    ), completed.diagnostics
    return entries[0]


def distinct_source(type_name: str = "Int", *, distinct: bool = True) -> str:
    return f"""shape Row:
    value: {type_name} | None
    hidden: Float | None
source rows: Row = postgres.table("rows")
query result:
    from rows
    select{" distinct" if distinct else ""}:
        value
"""


def distinct_entry(completed, name="result") -> ProjectCompletedEffectiveOutput:
    matches = tuple(
        entry
        for entry in completed.effective_outputs.entries
        if entry.owner.definition.name == name
    )
    assert len(matches) == 1
    entry = matches[0]
    assert isinstance(entry, ProjectCompletedEffectiveOutput), (
        entry,
        completed.diagnostics,
    )
    return entry


def vertical_source(kind: str, side: str) -> str:
    source = _join_source("lhs.id == r.id", kind=kind)
    prepared = """table prepared:
    from rhs
    let x = lhs
    inner join x on rhs.id == x.id
    select:
        id = rhs.id
"""
    source = source.replace("query result:\n", prepared + "query result:\n")
    head, query = source.split("query result:\n", 1)
    if side == "right":
        query = query.replace("let r = rhs", "let r = prepared")
    else:
        query = query.replace("from lhs", "from prepared").replace(
            "lhs.id", "prepared.id"
        )
    return head + "query result:\n" + query


def decimal_source(mode: str, tmp_path: Path) -> str:
    if mode == "direct":
        return distinct_source("Decimal(10, 2)")
    if mode == "imported":
        (tmp_path / "types.pietto").write_text(
            "type Base = Decimal(10, 2)\nexport type Base\n"
        )
        (tmp_path / "facade.pietto").write_text(
            'from "types.pietto" import type Base as Public\nexport type Public\n'
        )
        return 'from "facade.pietto" import type Public as Alias\n' + distinct_source(
            "Alias"
        )
    source = "type Base = Decimal(10, 2)\ntype Alias = Base\n" + distinct_source(
        "Alias"
    )
    if mode in {"inherited", "repeated"}:
        source = source.replace("query result:", "table dedup:")
        source += "table combined:\n    union all dedup, dedup\n"
        source += (
            "query result:\n    from combined\n    select distinct:\n        value\n"
            if mode == "inherited"
            else "query result:\n    union all combined, combined\n"
        )
    return source


def _project_files() -> dict[str, str]:
    return {
        "a.pietto": (
            'from "b.pietto" import table Public as Input\n'
            "query final:\n"
            "    from consumer\n"
            "    select:\n"
            "        id\n"
            "query consumer:\n"
            "    from Input\n"
            "    select:\n"
            "        id\n"
            "query second:\n"
            "    from Input\n"
            "    select:\n"
            "        id\n"
            "query full:\n"
            "    from Input\n"
            "    let floor = 0\n"
            "    let child = window base\n"
            "    let base = window(partition by category order by total desc)\n"
            "    where id > floor\n"
            "    group by:\n"
            "        category\n"
            "    select:\n"
            "        category\n"
            "        total = sum(amount)\n"
            "        ranking = row_number() window child\n"
            "    having:\n"
            "        total > 0\n"
            "    order by:\n"
            "        ranking\n"
            "    limit 5\n"
            "query broken:\n"
            "    from Input\n"
            "    select:\n"
            "        missing\n"
        ),
        "b.pietto": (
            'from "c.pietto" import table projected as Public\nexport table Public\n'
        ),
        "c.pietto": (
            "shape Row:\n"
            "    id: Int\n"
            "    amount: Int | None\n"
            "    category: Text | None\n"
            'source rows: Row = postgres.table("rows")\n'
            "table projected:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "        amount\n"
            "        category\n"
            "export table projected\n"
        ),
        "d.pietto": (
            "shape Other:\n"
            "    key: Int\n"
            'source other: Other = postgres.table("other")\n'
            "query other_result:\n"
            "    from other\n"
            "    select:\n"
            "        key\n"
        ),
    }
