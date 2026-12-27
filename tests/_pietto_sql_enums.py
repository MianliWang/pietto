"""Projects and files that read enums: two tables, their contracts, and the SQL of a query."""

from __future__ import annotations

import json
from pathlib import Path
from typing import Any

from _pietto_cli_public import emit_sql, project
from pietto.compiler import compile_sql

LABELS = ("sad", "ok", "happy")
RELEASES = {
    "postgres": "18.7",
    "mysql": "8.4.13",
    "duckdb": "2.0.1",
    "sqlite": "3.53.1",
}
ENVIRONMENT = {
    "postgres": {
        "client_encoding": "UTF8",
        "operator_environment": "builtin_only",
        "identifier_case": "quoted_exact",
        "parameter_protocol": "postgres_extended",
    },
    "mysql": {
        "client_encoding": "utf8mb4",
        "operator_environment": "builtin_only",
        "identifier_case": "lower_case_table_names=0",
        "parameter_protocol": "mysql_prepared",
    },
}
# Each table: its fields with their type, and whether they admit None.
TABLES = {
    "people": (("id", "Int", False), ("mood", "Mood", False), ("was", "Mood", True)),
    "notes": (("nid", "Int", False), ("felt", "Mood", True)),
}


def source(target: str, labels: tuple[str, ...] = LABELS) -> str:
    """The declarations that each query below follows."""
    text = f"enum Mood: {', '.join(labels)}\n"
    for name, fields in TABLES.items():
        text += f"\nshape {name.title()}:\n" + "".join(
            f"    {field}: {kind}{' | None' if none else ''}\n"
            for field, kind, none in fields
        )
        text += f"    {name}_key = unique({fields[0][0]})\n"
    connector = f"{target}.arrow" if target == "duckdb" else f"{target}.table"
    schema = "app." if target in ENVIRONMENT else ""
    for name in TABLES:
        text += f'\nsource {name}: {name.title()} = {connector}("{schema}{name}")'
    return text + "\n\n"


def representation(
    target: str, kind: str, none: bool, labels: tuple[str, ...] = LABELS
) -> dict[str, Any]:
    pg = target == "postgres"
    if kind == "Int":
        storage: dict[str, Any] = {"kind": "pg_int8" if pg else "my_bigint"}
        domain: dict[str, Any] = {"kind": "int_range", "min": "0", "max": "1000"}
    else:
        storage = (
            {"kind": "pg_enum", "schema": "app", "name": kind.lower()}
            if pg
            else {"kind": "my_enum"}
        )
        domain = {"kind": "enum", "labels": list(labels)}
    return {"storage": storage, "nullable": none, "domain": domain}


def contract(target: str, labels: tuple[str, ...] = LABELS) -> dict[str, Any]:
    premises = [
        {"key": key, "scope": "source", "value": True}
        for key in ("row_domain_matches", "read_only_object")
    ]
    return {
        "format": "pietto.emission-contract.v1",
        "target": {"family": target, "release": RELEASES[target]},
        "environment": [
            {"key": key, "scope": "statement", "value": value}
            for key, value in ENVIRONMENT[target].items()
        ],
        "sources": [
            {
                "selector": {"kind": "source", "module": "main.pietto", "name": name},
                "relation": {"namespace": "app", "name": name},
                "scan": "relation_rows",
                "fields": [
                    {
                        "ordinal": at,
                        "name": field,
                        "column": field,
                        "representation": representation(target, kind, none, labels),
                    }
                    for at, (field, kind, none) in enumerate(fields)
                ],
                "premises": premises,
            }
            for name, fields in TABLES.items()
        ],
    }


def write(
    directory: Path,
    target: str,
    query: str,
    *,
    document: dict[str, Any] | None = None,
    labels: tuple[str, ...] = LABELS,
) -> Path:
    """A project whose last query is `result`."""
    return project(
        directory,
        {
            "main.pietto": source(target, labels) + query,
            "contract.json": json.dumps(document or contract(target)),
        },
    )


def emitted(
    directory: Path, target: str, *, literal_policy: str = "preserve"
) -> dict[str, Any]:
    """The emission document of `result`."""
    emission = compile_sql(
        directory,
        module="main.pietto",
        kind="query",
        name="result",
        dialect=target,
        emission_contract="contract.json",
        literal_policy=literal_policy,
    )
    return dict(json.loads(emission.document))


def sql(directory: Path, target: str, query: str) -> str:
    """The verified SQL of a project's query."""
    document = emitted(write(directory, target, query), target)
    assert document["status"] == "VERIFIED", document.get("blockers")
    return str(document["sql"])


def file_sql(directory: Path, target: str, query: str) -> str:
    """The SQL of the last query of a file, on one line."""
    run = emit_sql(directory, source(target) + query, target)
    assert run.code == 0, run
    return " ".join(run.text.split("-- result", 1)[1].split())
