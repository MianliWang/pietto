"""Authored project-join sources."""

from __future__ import annotations


BASE = """shape Row:
    id: Int
    key: Int | None
    allow_any: Bool | None
source lhs: Row = postgres.table("lhs")
source rhs: Row = postgres.table("rhs")
relationship Link(l: Row, r: Row):
    l.id == r.id
"""


def _source(predicate: str | None, *, kind: str = "inner") -> str:
    on = "" if predicate is None else f" on {predicate}"
    return (
        BASE
        + f"""query result:
    from lhs
    let r = rhs
    {kind} join r{on}
    select:
        id = lhs.id
"""
    )
