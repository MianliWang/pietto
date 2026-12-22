"""Shared text of PIE-S2315, which many semantic owners assert for their own
aggregate argument forms."""

from __future__ import annotations


def staging(name: str) -> str:
    """The way of a typed `sum` or `avg` argument that fields alone cannot write."""
    return (
        "select the expression under a name in one query and "
        f"`{name}` that name in another that reads it with `from`"
    )


def staged_column(name: str) -> str:
    """The way of a `sum` or `avg` of a conditional whose `else` is None."""
    return (
        "select `v = x if test else None` in one query, then "
        f"`{name}(v)` in another that reads it with `from`, which skips the None rows"
    )


def untyped(name: str, cause: str = "the argument has no type") -> str:
    """No way: an argument without a type, with the cause PIE-S2105 names."""
    return f"{cause}, and no {name} of it exists yet"


def decimal_division(name: str) -> str:
    """No way: a `/` that reads a Decimal has no result type."""
    return untyped(name, "a `/` that reads a Decimal has no result type")


def aggregate_argument(name: str, way: str | None = None) -> str:
    """PIE-S2315 for an aggregate argument that the rules refuse. `sum` and
    `avg` state their rule and the ways past it for fields joined by `+`, `-`
    and `*`, or `way` instead (`""` for none)."""
    if name not in ("sum", "avg"):
        return (
            f"Aggregate function {name} requires a direct field argument; "
            "expression arguments are not supported yet"
        )
    rule = (
        f"Aggregate function {name} takes a field, or fields joined by `+`, `-` "
        "and `*`, of an Int, Float or Decimal type; a number literal may join "
        "them only in an Int or Float result"
    )
    if way is None:
        way = (
            "write it as fields joined by `+`, `-` and `*` alone, such as "
            f"`{name}(p - p * d)` for `{name}(p * (1 - d))`, also in a def over the "
            "fields, or " + staging(name)
        )
    return f"{rule}; {way}" if way else rule
