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


def typed_case(root: Path, target: str, body: str) -> None:
    """Write ``body`` over ``TYPED_FIELDS`` with the exact source carriers, the
    identifier-case premise and the native parameter protocol, and its
    contract, for a public compile of it at ``root / target``."""
    entry, _, block = body.partition("\n")
    probe.temporal_project(
        root / target,
        target,
        block,
        fields=TYPED_FIELDS,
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
