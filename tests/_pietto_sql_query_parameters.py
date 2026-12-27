"""Header-parameter query projects over exact typed source carriers."""

from __future__ import annotations

from pathlib import Path

import _pietto_sql_emission as probe

PROTOCOL = {"postgres": "postgres_extended", "mysql": "mysql_prepared"}


# One source of each Decimal/Date/Timestamp/UUID carrier beside an int4 id:
# (name, Pietto type, nullable), the carriers of a typed header parameter.
TYPED_FIELDS = (
    ("id", "Int", False),
    ("ts", "Timestamp", False),
    ("d", "Date", False),
    ("d2", "Date", True),
    ("u", "UUID", False),
    ("money", "Decimal(9, 2)", False),
)

# A nullable field of every type of a header parameter, two of Int, beside them.
SCALAR_FIELDS = (
    *TYPED_FIELDS,
    ("a", "Int", True),
    ("b", "Int", True),
    ("x", "Float", True),
    ("s", "Text", True),
    ("r", "Bool", True),
)


def typed_case(root: Path, target: str, body: str, fields=TYPED_FIELDS) -> None:
    """Write ``body`` over ``fields`` with the exact source carriers, the
    identifier-case premise and the native parameter protocol, and its
    contract, for a public compile of it at ``root / target``."""
    entry, _, block = body.partition("\n")
    probe.temporal_project(
        root / target,
        target,
        block,
        fields=fields,
        entry=entry,
        environment=(
            {
                "key": "identifier_case",
                "scope": "statement",
                "value": "quoted_exact"
                if target == "postgres"
                else "lower_case_table_names=0",
            },
            {
                "key": "parameter_protocol",
                "scope": "statement",
                "value": PROTOCOL[target],
            },
        ),
    )


# A let read twice whose copy MySQL 8.4 reparses: in the copy the first `?` of
# `p` stands as far from the body's `(` as the `?` of `k` from the statement's
# start, so the plain text would bind `e` for `a` in the condition that MySQL
# pushes below the DISTINCT.
COPIED_VALUES = """query result(a: Int, b: Int, c: Int, e: Int):
    let r:
        from rows
        select:
            id
            k = e - id - id
    let p:
        from r
        select:
            id
            hit = k in (a, b, c)
    let q:
        from p
        let o = p
        inner join o on o.id == p.id
        select distinct:
            id = p.id
            hit = o.hit
    from q
    where hit
    select:
        id
"""


# The same values in a let that a let read twice reads once: MySQL parses `m`
# again for its second read, and `p` with it. The last value stands in a stage
# that MySQL parses once.
COPIED_COPY = """query result(a: Int, b: Int, c: Int, e: Int, f: Int):
    let r:
        from rows
        select:
            id
            k = e - id - id
    let p:
        from r
        select:
            id
            hit = k in (a, b, c)
    let m:
        from p
        select:
            id = p.id
            hit = p.hit
    let q:
        from m
        let o = m
        inner join o on o.id == m.id
        select distinct:
            id = m.id
            hit = o.hit
    from q
    where hit and q.id != f
    select:
        id
"""
