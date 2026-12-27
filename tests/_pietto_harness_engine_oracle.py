"""In-process DuckDB and SQLite oracles of the generated forms.

For a case of tests/_pietto_harness_generated_forms.py this module draws
seeded rows for its sources ``t`` and ``u``, loads them into an in-memory
SQLite database or DuckDB connection as tables ``t`` and ``u``, and writes the
case's own SQL from the case alone: every expression fully parenthesized,
each ``let`` inlined, ``==`` and ``!=`` as ``=`` and ``<>``, SQL's
three-valued ``AND`` and ``OR``, ``count()`` as ``COUNT(*)`` and each ORDER BY
key with ``NULLS LAST``, the language's one place of None (docs/language.md).
The same text runs on both engines. Rows come
back normalized by the generator's oracle types, so that SQLite's 0 and 1
compare with ``Bool`` values and DuckDB's dates and decimals with SQLite's
text and reals; a zero keeps its sign.

The engines share no words for the time profile, so Python's ``datetime``
answers its cases (``answers``).

It never imports pietto: the test owner compares the product's public
outputs with what these engines return.
"""

from __future__ import annotations

from collections import Counter
from collections.abc import Callable, Sequence
from datetime import UTC, date, datetime, timedelta
from decimal import Decimal
import operator
import random
from typing import Any

import _pietto_harness_generated_forms as forms

ROWS = 6  # rows of each source, ids 1 to ROWS
# Small pools with the generator's literals, ties and both signs; every Int
# stays far inside the contract's range under three nested operators, and
# every Float is a short binary fraction, so sums and products are exact.
VALUES: dict[str, tuple[Any, ...]] = {
    "Int": (-7, -1, 0, 1, 7, 12),
    "Float": (-1.5, 0.0, 0.5, 2.0, 3.25),
    "Text": ("a", "A", "Zz", "b", ""),
    "Bool": (True, False),
    "Date": ("2025-12-31", "2026-01-31", "2026-02-01"),
    # Both sides of 1970, one microsecond apart, and an hour of a clock change.
    **dict.fromkeys(
        ("Timestamp", "Instant"),
        (
            "1969-12-31 23:59:59.999999",
            "1970-01-01 00:00:00.000000",
            "2024-02-29 23:59:59.500000",
            "2024-03-10 02:30:00.000000",
        ),
    ),
}
_SQL_TYPES = {
    "sqlite": {"Int": "INTEGER", "Float": "REAL", "Text": "TEXT", "Bool": "INTEGER"},
    "duckdb": {
        "Int": "BIGINT",
        "Float": "DOUBLE",
        "Text": "VARCHAR",
        "Bool": "BOOLEAN",
    },
}
_DATE = {"sqlite": "TEXT", "duckdb": "DATE"}  # SQLite keeps ISO text, in date order
_OPERATORS = {"==": "=", "!=": "<>"}


def rows(case: forms.Case, source: str) -> list[tuple[Any, ...]]:
    """The rows of ``source`` (``t`` or ``u``): deterministic per case."""
    rng = random.Random(f"rows:{case.profile}:{case.seed}:{source}")
    return [
        (
            ident,
            *(
                None if nullable and rng.random() < 0.3 else rng.choice(VALUES[kind])
                for _, kind, nullable in case.fields[1:]
            ),
        )
        for ident in range(1, ROWS + 1)
    ]


def load(connection: Any, case: forms.Case, engine: str) -> None:
    """Create and fill ``t`` and ``u`` on a sqlite3 or duckdb connection."""
    types = _SQL_TYPES[engine] | dict.fromkeys(forms.TIMES, _DATE[engine])
    columns = ", ".join(
        f'"{name}" {types[kind]}{"" if nullable else " NOT NULL"}'
        for name, kind, nullable in case.fields
    )
    marks = ", ".join("?" for _ in case.fields)
    for source in ("t", "u"):
        connection.execute(f'CREATE TABLE "{source}" ({columns})')
        connection.executemany(
            f'INSERT INTO "{source}" VALUES ({marks})', rows(case, source)
        )


def _name(field: str) -> str:
    return ".".join(f'"{part}"' for part in field.split("."))


def _sql(case: forms.Case, expression: tuple) -> str:
    tag = expression[0]
    if tag == "field":
        return _name(expression[1])
    if tag == "let":
        return _sql(case, dict(case.lets)[expression[1]])
    if tag == "lit":
        kind, text = expression[1:]
        if kind == "Text":
            return "'" + text[1:-1] + "'"
        return text.upper() if kind == "Bool" else text
    if tag == "neg":
        # SQLite's unary minus loses -0.0. Subtracting from -0.0 flips both signs.
        if forms.typed(case, expression)[0] == "Float":
            return f"(-0e0 - {_sql(case, expression[1])})"
        return f"(-{_sql(case, expression[1])})"
    if tag in ("arith", "cmp", "bool"):
        operator = _OPERATORS.get(expression[1], expression[1].upper())
        return f"({_sql(case, expression[2])} {operator} {_sql(case, expression[3])})"
    if tag == "call":
        arguments = ", ".join(_sql(case, a) for a in expression[2:])
        # SQLite ABS keeps a negative zero. Pietto's abs always clears the sign.
        if expression[1] == "abs" and forms.typed(case, expression)[0] == "Float":
            return f"(ABS({arguments}) + 0e0)"
        return f"{expression[1].upper()}({arguments})"
    if tag == "isnone":
        return f"({_sql(case, expression[1])} IS {'NOT ' if expression[2] else ''}NULL)"
    if tag == "agg":
        argument = _sql(case, expression[2]) if expression[2] else "*"
        call = f"{expression[1].upper()}({argument})"
        return f"COALESCE({call}, 0)" if expression[1] == "sum" else call
    raise ValueError(tag)


def oracle_sql(case: forms.Case) -> str:
    """The case's query, without its LIMIT, as SQL that SQLite and DuckDB
    both run; ``disagreement`` applies the LIMIT."""
    items = ", ".join(f'{_sql(case, e)} AS "{name}"' for name, e in case.items)
    text = f'SELECT {items} FROM "t" AS "t"'
    if case.join is not None:
        kind, on = case.join
        text += f' {kind.upper()} JOIN "u" AS "r"'
        text += f" ON {_sql(case, on)}" if on else ""
    if case.where is not None:
        text += f" WHERE {_sql(case, case.where)}"
    if case.keys:
        text += " GROUP BY " + ", ".join(_name(key) for key in case.keys)
    if case.order:
        text += " ORDER BY " + ", ".join(
            f"{_name(key)} {'DESC' if desc else 'ASC'} NULLS LAST"
            for key, desc in case.order
        )
    return text


MICROSECOND = timedelta(microseconds=1)
_TESTS: dict[str, Callable[[Any, Any], bool]] = {
    "==": operator.eq,
    "!=": operator.ne,
    "<": operator.lt,
    "<=": operator.le,
    ">": operator.gt,
    ">=": operator.ge,
}


def python_value(kind: str, text: Any) -> Any:
    """Python's value of a source's value, whose dates and times are texts."""
    if not isinstance(text, str) or kind == "Text":
        return text
    if kind == "Date":
        return date.fromisoformat(text)
    return datetime.fromisoformat(text).replace(
        tzinfo=UTC if kind == "Instant" else None
    )


def _quotient(value: timedelta, by: int) -> timedelta:
    """``value / by``, rounded once to a microsecond, a tie away from zero."""
    count, rest = divmod(abs(value // MICROSECOND), abs(by))
    count += 2 * rest >= abs(by)
    return (count if (value < timedelta()) == (by < 0) else -count) * MICROSECOND


def _test(name: str, values: list[Any]) -> bool | None:
    """``and`` and ``or`` of values that may be None."""
    decided = name == "or"
    if decided in values:
        return decided
    return None if None in values else not decided


def _computed(case: forms.Case, expression: tuple, row: dict[str, Any]) -> Any:
    """Python's value of an expression of the time profile."""

    def of(item: tuple) -> Any:
        return _computed(case, item, row)

    tag, name = expression[:2]
    if tag == "field":
        return row[name]
    if tag == "let":
        return of(dict(case.lets)[name])
    if tag == "lit":
        return int(expression[2]) if name == "Int" else expression[2]
    if tag == "isnone":
        return (of(name) is None) != expression[2]
    if tag == "if":
        return of(expression[2 if of(name) else 3])
    if tag == "neg":
        value = of(name)
        return None if value is None else -value
    values = [of(item) for item in expression[2:]]
    if tag == "bool":
        return _test(name, values)
    if name == "coalesce":
        return values[0] if values[0] is not None else values[1]
    if values[0] is None:
        return None
    if name == "nullif":
        return None if values[0] == values[1] else values[0]
    if tag == "in":
        first, *options = values
        found = _test("or", [None if o is None else first == o for o in options])
        return None if found is None else found != name
    if None in values:
        return None
    if tag == "cmp":
        return _TESTS[name](*values)
    if tag == "arith":
        first, second = values
        if name == "/":
            return _quotient(first, second)
        return {"+": operator.add, "-": operator.sub, "*": operator.mul}[name](
            first, second
        )
    return {
        "abs": abs,
        "total_seconds": lambda d: Decimal(d // MICROSECOND).scaleb(-6),
        "local": lambda at, _: at.replace(tzinfo=None),
        "instant": lambda ts, _: ts.replace(tzinfo=UTC),
    }.get(name, lambda n: timedelta(**{name: n}))(*values)


def _aggregate(case: forms.Case, expression: tuple, rows: list[dict[str, Any]]) -> Any:
    _, name, argument = expression
    values = [_computed(case, argument, row) for row in rows]
    values = [value for value in values if value is not None]
    if name == "count":
        return len(values)
    if name == "sum":
        return sum(values, timedelta())
    if not values:
        return None
    if name in ("min", "max"):
        return min(values) if name == "min" else max(values)
    return _quotient(sum(values, timedelta()), len(values))


def _joined(case: forms.Case, t: list[dict], u: list[dict]) -> list[dict[str, Any]]:
    """The rows that the query reads, each by the names that it reads them by."""
    if case.join is None:
        return t
    kind, on = case.join
    left = [{f"t.{name}": value for name, value in row.items()} for row in t]
    right = [{f"r.{name}": value for name, value in row.items()} for row in u]
    pairs = [
        (i, j)
        for i, one in enumerate(left)
        for j, other in enumerate(right)
        if on is None or _computed(case, on, one | other)
    ]
    absent = {f"{side}.{name}": None for side in "tr" for name, *_ in case.fields}
    joined = [left[i] | right[j] for i, j in pairs]
    if kind == "left":
        joined += [
            absent | row for i, row in enumerate(left) if i not in {p[0] for p in pairs}
        ]
    if kind == "right":
        joined += [
            absent | row
            for j, row in enumerate(right)
            if j not in {p[1] for p in pairs}
        ]
    return joined


def answers(case: forms.Case, t: Sequence[tuple], u: Sequence[tuple]) -> list[tuple]:
    """Python's rows of a case of the time profile over rows of ``t`` and ``u``,
    without its LIMIT."""
    names = [name for name, *_ in case.fields]
    held = [[dict(zip(names, row, strict=True)) for row in rows] for rows in (t, u)]
    rows = _joined(case, *held)
    if case.where is not None:
        rows = [row for row in rows if _computed(case, case.where, row)]
    for key, descending in reversed(case.order):
        known = [row for row in rows if row[key] is not None]
        known.sort(key=lambda row: row[key], reverse=descending)
        rows = known + [row for row in rows if row[key] is None]
    if case.form != "aggregate":
        return [tuple(_computed(case, e, row) for _, e in case.items) for row in rows]
    groups: dict[tuple, list[dict[str, Any]]] = {} if case.keys else {(): []}
    for row in rows:
        groups.setdefault(tuple(row[key] for key in case.keys), []).append(row)
    return [
        tuple(
            _aggregate(case, e, group) if e[0] == "agg" else group[0][e[1]]
            for _, e in case.items
        )
        for group in groups.values()
    ]


def python_rows(case: forms.Case, source: str) -> list[tuple]:
    """``rows`` with Python's dates and times."""
    kinds = [kind for _, kind, _ in case.fields]
    return [
        tuple(python_value(kind, value) for kind, value in zip(kinds, row, strict=True))
        for row in rows(case, source)
    ]


def _value(kind: str, value: Any) -> Any:
    if value is None or kind in ("Int", "Text"):
        return value
    if kind == "Duration":  # SQLite holds its microseconds
        return value // MICROSECOND if isinstance(value, timedelta) else value
    if isinstance(value, datetime):
        return value.replace(tzinfo=None).isoformat(" ", "microseconds")
    if kind.startswith("Decimal"):  # SQLite's text
        return Decimal(value)
    if kind == "Bool":
        return bool(value) if value in (0, 1) else value
    if kind == "Float":
        return float(value)
    return str(value)  # a date or time: DuckDB's and SQLite's text, both ISO


def normalized(case: forms.Case, records: Sequence[Sequence[Any]]) -> list[tuple]:
    """``records`` as tuples of comparable values, in the oracle's types."""
    kinds = [kind for _, kind, _ in forms.expected_columns(case)]
    return [
        tuple(_value(kind, value) for kind, value in zip(kinds, record, strict=True))
        for record in records
    ]


def _key(row: tuple) -> tuple:
    # `True == 1`, `1.0 == 1` and `-0.0 == 0.0` in Python; a type and a repr
    # tell each pair apart.
    return tuple((type(value).__name__, repr(value)) for value in row)


def ordered(case: forms.Case) -> bool:
    """Whether the case's ORDER BY fixes the order of every output row: a
    row form ends with the unique ``id``, and an aggregate form's keys name
    its groups; a JOIN repeats ``t.id``."""
    if case.form == "row":
        return True
    return case.form == "aggregate" and {k for k, _ in case.order} >= set(case.keys)


def disagreement(case: forms.Case, seen: list[tuple], wanted: list[tuple]) -> str:
    """Why ``seen`` is not a result of the case whose unlimited oracle rows
    are ``wanted``, or an empty string. Under an order with ties a LIMIT may
    keep any of the tied rows, so there the count and bag inclusion bind."""
    keys, want = [_key(row) for row in seen], [_key(row) for row in wanted]
    if case.limit is not None:
        if len(keys) != min(case.limit, len(want)):
            return "row count differs"
        if not ordered(case):
            return "" if not Counter(keys) - Counter(want) else "rows outside the bag"
        want = want[: case.limit]
    if ordered(case):
        return "" if keys == want else "rows differ"
    return "" if Counter(keys) == Counter(want) else "bags differ"


def null_in_non_null(case: forms.Case, records: list[tuple]) -> list[str]:
    """The columns that the oracle types ``non_null`` but hold a NULL."""
    columns = forms.expected_columns(case)
    return [
        name
        for index, (name, _, state) in enumerate(columns)
        if state == forms.NON_NULL and any(row[index] is None for row in records)
    ]
