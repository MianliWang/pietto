"""Shared inputs of the `pietto contract` owners: the four catalog snapshots measured on
PostgreSQL 18.7, MySQL 8.4.13, DuckDB 2.0.1 and SQLite 3.53.1 (TPC-H as the compete model's
hand contracts describe it, keys and foreign keys included, plus a table of edge cases;
`extra.postgres.sql` makes PostgreSQL's), and a two-source project over them."""

from __future__ import annotations

from collections.abc import Callable
import json
from pathlib import Path
import re
from typing import Any

import _pietto_cli_public as cli

FIXTURES = Path(__file__).parent / "fixtures" / "contract"
DIALECTS = ("postgres", "mysql", "duckdb", "sqlite")
CONNECTORS = {
    "postgres": 'postgres.table("{}")',
    "mysql": 'mysql.table("tpch.{}")',
    "duckdb": 'duckdb.arrow("{}")',
    "sqlite": 'sqlite.table("{}")',
}
SHAPES = """shape Region:
    r_regionkey: Int
    r_name: Text
    r_comment: Text
    region_key = unique(r_regionkey)

shape Nation:
    n_nationkey: Int
    n_name: Text
    n_regionkey: Int
    n_comment: Text
    nation_key = unique(n_nationkey)
"""


def snapshot(dialect: str) -> dict[str, Any]:
    """The measured snapshot of `dialect`."""
    return json.loads(
        (FIXTURES / f"snapshot.{dialect}.json").read_text(encoding="utf-8")
    )


def relation(document: dict[str, Any], namespace: str, name: str) -> dict[str, Any]:
    """One relation of a snapshot document."""
    return next(
        r
        for r in document["relations"]
        if (r["namespace"], r["name"]) == (namespace, name)
    )


def write_snapshot(
    directory: Path,
    dialect: str,
    change: Callable[[dict[str, Any]], None] | None = None,
    name: str = "catalog.json",
) -> Path:
    """The measured snapshot of `dialect`, changed by `change`, written to `directory/name`."""
    document = snapshot(dialect)
    if change is not None:
        change(document)
    path = directory / name
    path.write_text(json.dumps(document), encoding="utf-8")
    return path


def project(directory: Path, dialect: str, extra: dict[str, str] | None = None) -> Path:
    """Sources `region` and `nation` with their shapes, and a query of the region names."""
    sources = "\n".join(
        f"source {name}: {shape} = {CONNECTORS[dialect].format(name)}"
        for name, shape in (("region", "Region"), ("nation", "Nation"))
    )
    query = "\nquery regions:\n    from region\n    select:\n        r_regionkey\n        r_name\n"
    return cli.project(
        directory,
        {"main.pietto": SHAPES + "\n" + sources + "\n" + query, **(extra or {})},
    )


def draft(root: Path, dialect: str, *options: str | Path) -> cli.Run:
    """`pietto contract draft` of `root` with `--emission-contract contract.json`."""
    return cli.run(
        "contract",
        "draft",
        "--project",
        root,
        "--dialect",
        dialect,
        "--emission-contract",
        "contract.json",
        *options,
    )


def check(root: Path, against: Path, *options: str) -> cli.Run:
    """`pietto contract check` of `root`'s `contract.json` against `against`."""
    return cli.run(
        "contract",
        "check",
        "--project",
        root,
        "--emission-contract",
        "contract.json",
        "--against",
        against,
        *options,
    )


def details(items: list[dict[str, Any]]) -> list[tuple[str, str | None, str | None]]:
    """(detail, source name, field) of each review or check item."""
    return [
        (item["detail"], (item["source"] or {}).get("name"), item["field"])
        for item in items
    ]


def unqualified(sql: str) -> list[str]:
    """What a PostgreSQL catalog statement leaves to the `search_path`: an operator, a function, a
    type or a relation without `pg_catalog`, and each form that looks an `=` up under its bare name."""
    text = re.sub(r"'(?:[^']|'')*'", "''", sql)
    text = re.sub(r"OPERATOR\(pg_catalog\.[^\w)]+\)|(?<=[.(])\*| -(?=\d)", " ", text)
    forms = r"\b(?:IN|LIKE|BETWEEN|USING|NULLIF)\b|\bCASE (?!WHEN\b)"
    found = re.findall(rf"[-+*/<>=~!@#%^&|]+|{forms}|::(?!pg_catalog\.)\"?\w+", text)
    # The names of its own WITH clauses, and what the grammar itself reads.
    own = re.findall(r"(\w+)(?:\(\w+\))? AS (?:MATERIALIZED )?\(", text)
    called = re.findall(r"(?<![\w.])(?<!AS )(?<!RECURSIVE )(\w+)\(", text)
    found += [name for name in called if name.upper() != "COALESCE"]
    read = re.findall(r"\b(?:FROM|JOIN) (\w+)\b(?!\.)", text)
    return found + [name for name in read if name not in (*own, "LATERAL")]
