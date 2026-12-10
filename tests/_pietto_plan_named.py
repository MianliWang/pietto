"""Shared named-producer Project SQL-plan fixtures."""

from _pietto_plan_selected import _source


def _chain(kind: str = "table", family: str = "postgres") -> str:
    base = _source(family=family).split("query result:", 1)[0]
    return (
        base
        + f"""{kind} first:
    from rows
    select:
        a = name
        b = name
        key = id
table second:
    from first
    select:
        renamed = b
        id = key
query result:
    from second
    select:
        id
        value = renamed
"""
    )
