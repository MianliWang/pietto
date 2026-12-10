"""Emission contracts of the nested-relation sources.

``contract`` adds the statement premises a generated scope or a placeholder
needs to S06's two-source contract, and ``oracle_contract`` declares the
literal oracle's seed tables (D-T1).
"""

from __future__ import annotations

import json

import _pietto_execution_nested_oracle as oracle
from _pietto_plan_nested import emission_contract


def contract(
    target: str = "postgres", *, parameters: bool = False, library: bool = False
) -> str:
    """S06's two-source contract with the statement premises a generated scope
    and, with ``parameters``, a placeholder need; ``library`` selects `orders`
    from lib.pietto."""
    document = json.loads(emission_contract(target))
    if library:
        document["sources"][1]["selector"]["module"] = "lib.pietto"
    postgres = target == "postgres"
    document["environment"].append(
        {
            "key": "identifier_case",
            "scope": "statement",
            "value": "quoted_exact" if postgres else "lower_case_table_names=0",
        }
    )
    if parameters:
        document["environment"].append(
            {
                "key": "parameter_protocol",
                "scope": "statement",
                "value": "postgres_extended" if postgres else "mysql_prepared",
            }
        )
    return json.dumps(document)


# The literal oracle's leaf representations on PostgreSQL (default leaves).
_ORACLE_REPRESENTATIONS = {
    "Int": {
        "storage": {"kind": "pg_int8"},
        "domain": {"kind": "int_range", "min": str(-(2**63)), "max": str(2**63 - 1)},
    },
    "Bool": {"storage": {"kind": "pg_bool"}, "domain": {"kind": "bool01"}},
    "Text": {
        "storage": {"kind": "pg_text"},
        "domain": {
            "kind": "text",
            "max_characters": 64,
            "encoding": "UTF8",
            "collation": "C",
            "padding": "NO PAD",
        },
    },
    "Float": {
        "storage": {"kind": "pg_float8"},
        "domain": {"kind": "finite_float", "format": "binary64"},
    },
    "Decimal": {
        "storage": {"kind": "pg_numeric", "precision": 18, "scale": 4},
        "domain": {"kind": "decimal", "precision": 18, "scale": 4},
    },
    "Date": {"storage": {"kind": "pg_date"}, "domain": {"kind": "date"}},
    "Timestamp": {
        "storage": {"kind": "pg_timestamp", "fractional_seconds": 6},
        "domain": {"kind": "timestamp"},
    },
    "UUID": {
        "storage": {"kind": "pg_uuid"},
        "domain": {"kind": "uuid", "encoding": "standard_bytes"},
    },
}


def oracle_contract(leaves=oracle.DEFAULT_LEAVES) -> str:
    """A PostgreSQL contract for the literal oracle's FULL seed tables."""
    tables = oracle.seed("FULL", leaves)
    return json.dumps(
        {
            "format": "pietto.emission-contract.v1",
            "target": {"family": "postgres", "release": "18.6"},
            "sources": [
                {
                    "scan": "relation_rows",
                    "selector": {
                        "module": "main.pietto",
                        "kind": "source",
                        "name": table.name,
                    },
                    "relation": {"namespace": "public", "name": table.name},
                    "fields": [
                        {
                            "ordinal": ordinal,
                            "name": column.name,
                            "column": column.name,
                            "representation": {
                                "storage": _ORACLE_REPRESENTATIONS[column.kind][
                                    "storage"
                                ],
                                "nullable": column.nullable,
                                "domain": _ORACLE_REPRESENTATIONS[column.kind][
                                    "domain"
                                ],
                            },
                        }
                        for ordinal, column in enumerate(table.columns)
                    ],
                    "premises": [
                        {"key": key, "scope": "source", "value": True}
                        for key in ("row_domain_matches", "read_only_object")
                    ],
                }
                for table in tables.values()
            ],
            "environment": [
                {"key": "client_encoding", "scope": "statement", "value": "UTF8"},
                {
                    "key": "operator_environment",
                    "scope": "statement",
                    "value": "builtin_only",
                },
                {
                    "key": "identifier_case",
                    "scope": "statement",
                    "value": "quoted_exact",
                },
            ],
        }
    )
