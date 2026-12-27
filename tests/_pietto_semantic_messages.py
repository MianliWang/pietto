"""Shared text of PIE-S2315, which many semantic owners assert for their own
aggregate argument forms."""

from __future__ import annotations


def staging(name: str) -> str:
    """The way of a typed `sum` or `avg` argument that fields alone cannot write."""
    return (
        "select the expression under a name in one query and "
        f"`{name}` that name in another that reads it with `from`"
    )


def joined_staging(name: str) -> str:
    """The same over JOIN rows."""
    return (
        f"{staging(name)}; where a JOIN repeats the row, a query between the two groups by "
        "its key"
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


def aggregate_argument(name: str, way: str | None = None) -> str:
    """PIE-S2315 for an aggregate argument that the rules refuse. `sum`, `avg`, `count` and, in a query
    that reads one input, `min` and `max` state their rule and `way` past it, a staging query by
    default (`""` for none)."""
    if name in ("stddev", "variance", "pstdev", "pvariance", "median", "quantile"):
        way = staging(name) if way is None else way
        return f"Aggregate function {name} takes a field or `Float(...)`; {way}"
    if name == "count":
        rule = (
            "Aggregate function count takes a field, fields and constants joined by `+`, `-`, "
            "`*`, `%`, `and` and `or`, `lower(...)`, `trim(...)` or `len(...)` of these, or a "
            "conditional of these"
        )
        way = staging(name) if way is None else way
        return f"{rule}; {way}" if way else rule
    if name not in ("sum", "avg", "min", "max"):
        return (
            f"Aggregate function {name} requires a direct field argument; "
            "expression arguments are not supported yet"
        )
    types = (
        "Int, Float, Decimal or Duration"
        if name in ("sum", "avg")
        else "Int, Float, Decimal, Date, Timestamp, Duration or Instant"
    )
    rule = (
        f"Aggregate function {name} takes a field, fields and number literals "
        "joined by `+`, `-` and `*`, `Float(...)` of these, or a conditional of these, of "
        f"an {types} type"
    )
    if way is None:
        way = staging(name)
    return f"{rule}; {way}" if way else rule
