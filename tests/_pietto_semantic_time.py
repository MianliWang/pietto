"""One shape with a field of each time type, and what `check` says of one SELECT item over it."""

from __future__ import annotations

from _pietto_semantic_check import check, projections

FIELDS = (
    "shape Trip:\n"
    "    id: Int\n"
    "    a: Timestamp\n"
    "    b: Timestamp | None\n"
    "    d: Date\n"
    "    n: Int\n"
    "    m: Int | None\n"
    "    ratio: Float\n"
    "    zone: Text\n"
    "    i: Instant\n"
    "    j: Instant | None\n"
    "    f: Duration\n"
    "    key = unique(id)\n"
)


CIVIL_TEXT = (
    'write "YYYY-MM-DD HH:MM:SS", with up to six fractional digits, from '
    "1000-01-01 00:00:00 to 9999-12-31 23:59:59.499999"
)
SOURCE = 'source trips: Trip = {}.table("trips")\n'


def program(item: str, connector: str = "postgres", lets: str = "") -> str:
    return (
        f"{FIELDS}{SOURCE.format(connector)}"
        f"query result:\n    from trips\n{lets}    select:\n        v = {item}\n"
    )


def typed(item: str, lets: str = "") -> tuple[str, str]:
    """The type and nullability of an item that checks."""
    source = program(item, lets=lets)
    assert check(source).diagnostics == ()
    value = projections(source)["result"]["v"]
    assert value.type.kind == "builtin"
    return value.type.name, value.type.nullability


def refused(item: str, lets: str = "") -> list[tuple[str, str, str | None]]:
    """The code, message and suggestion of each diagnostic."""
    result = check(program(item, lets=lets))
    return [(d.code, d.message, d.suggestion) for d in result.diagnostics]
