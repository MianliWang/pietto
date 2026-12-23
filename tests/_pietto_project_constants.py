"""One table of every type that a top-level constant has, as a project for each target: its shape
and source, its emission contract, and the project written to a directory."""

from __future__ import annotations

import json
from pathlib import Path
from typing import Any

CONNECTORS = {
    "postgres": 'postgres.table("app.t")',
    "mysql": 'mysql.table("app.t")',
    "duckdb": 'duckdb.arrow("t")',
    "sqlite": 'sqlite.table("t")',
}
RELEASES = {
    "postgres": "18.6",
    "mysql": "8.4.12",
    "duckdb": "2.0.1",
    "sqlite": "3.53.1",
}
NAMESPACES = {
    "postgres": "app",
    "mysql": "app",
    "duckdb": "arrow",
    "sqlite": "main",
}
ENVIRONMENTS = {
    "postgres": {
        "client_encoding": "UTF8",
        "identifier_case": "quoted_exact",
        "parameter_protocol": "postgres_extended",
    },
    "mysql": {
        "client_encoding": "utf8mb4",
        "identifier_case": "lower_case_table_names=0",
        "parameter_protocol": "mysql_prepared",
    },
    "duckdb": {"client_encoding": "UTF8", "parameter_protocol": "duckdb_prepared"},
    "sqlite": {"client_encoding": "UTF-8", "parameter_protocol": "sqlite_prepared"},
}
COLUMNS = (
    ("id", "Int", False),
    ("n", "Int", True),
    ("f", "Float", False),
    ("s", "Text", False),
    ("b", "Bool", False),
    ("d", "Date", False),
    ("ts", "Timestamp", False),
)
STORAGE = {
    "postgres": ("pg_int8", "pg_float8", "pg_text", "pg_bool", "pg_date"),
    "mysql": ("my_bigint", "my_double", "my_varchar", "my_bool01", "my_date"),
    "duckdb": (
        "arrow_int64",
        "arrow_float64",
        "arrow_string",
        "arrow_bool",
        "arrow_date32",
    ),
    "sqlite": (
        "sqlite_integer",
        "sqlite_real",
        "sqlite_text",
        "sqlite_bool01",
        "sqlite_date_text",
    ),
}
TIMESTAMPS = {
    "postgres": {"kind": "pg_timestamp", "fractional_seconds": 6},
    "mysql": {"kind": "my_datetime", "fractional_seconds": 6},
    "duckdb": {"kind": "arrow_timestamp_us"},
    "sqlite": {"kind": "sqlite_timestamp_text_us"},
}
COLLATIONS = {
    "postgres": "C",
    "mysql": "utf8mb4_0900_bin",
    "duckdb": "C",
    "sqlite": "BINARY",
}
SHAPE = "shape T:\n" + "".join(
    f"    {name}: {kind}{' | None' if nullable else ''}\n"
    for name, kind, nullable in COLUMNS
)


def table(dialect: str) -> str:
    """The shape and the source `t`."""
    return f"{SHAPE}\nsource t: T = {CONNECTORS[dialect]}\n\n"


def _representation(dialect: str, kind: str, nullable: bool) -> dict[str, Any]:
    kinds = ("Int", "Float", "Text", "Bool", "Date")
    storage: dict[str, Any] = (
        dict(TIMESTAMPS[dialect])
        if kind == "Timestamp"
        else {"kind": STORAGE[dialect][kinds.index(kind)]}
    )
    if (dialect, kind) == ("mysql", "Text"):
        storage["length"] = 200
    domains: dict[str, dict[str, Any]] = {
        "Int": {"kind": "int_range", "min": str(-(2**63)), "max": str(2**63 - 1)},
        "Float": {"kind": "finite_float", "format": "binary64"},
        "Text": {
            "kind": "text",
            "max_characters": 200,
            "padding": "NO PAD",
            "encoding": ENVIRONMENTS[dialect]["client_encoding"],
            "collation": COLLATIONS[dialect],
        },
        "Bool": {"kind": "bool01"},
        "Date": {"kind": "date"},
        "Timestamp": {"kind": "timestamp"},
    }
    return {"storage": storage, "nullable": nullable, "domain": domains[kind]}


def contract(dialect: str, module: str = "main.pietto") -> dict[str, Any]:
    """The emission contract of the source `t` that `module` declares."""
    environment = {"operator_environment": "builtin_only", **ENVIRONMENTS[dialect]}
    return {
        "format": "pietto.emission-contract.v1",
        "target": {"family": dialect, "release": RELEASES[dialect]},
        "sources": [
            {
                "selector": {"module": module, "kind": "source", "name": "t"},
                "relation": {"namespace": NAMESPACES[dialect], "name": "t"},
                "scan": (
                    "arrow_registration" if dialect == "duckdb" else "relation_rows"
                ),
                "fields": [
                    {
                        "ordinal": ordinal,
                        "name": name,
                        "column": name,
                        "representation": _representation(dialect, kind, nullable),
                    }
                    for ordinal, (name, kind, nullable) in enumerate(COLUMNS)
                ],
                "premises": [
                    {"key": key, "scope": "source", "value": True}
                    for key in ("row_domain_matches", "read_only_object")
                ],
            }
        ],
        "environment": [
            {"key": key, "scope": "statement", "value": value}
            for key, value in environment.items()
        ],
    }


def write_project(
    root: Path,
    files: dict[str, str],
    dialect: str | None = None,
    module: str = "main.pietto",
) -> Path:
    """A `schema_version = 2` project of `files`, with the contract of `t` in `module` for
    `dialect`."""
    root.mkdir(parents=True)
    (root / "pietto.toml").write_text(
        'schema_version = 2\n\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    if dialect is not None:
        (root / "contract.json").write_text(
            json.dumps(contract(dialect, module)), encoding="utf-8"
        )
    for name, text in files.items():
        (root / name).write_text(text, encoding="utf-8")
    return root
