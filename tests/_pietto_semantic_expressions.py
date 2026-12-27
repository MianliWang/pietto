"""Shared single-file semantic fixtures, read through the public CLI.

Each call writes the source to a temporary file and runs `pietto.cli.main` in
process with `--format=json`, so the pure and the native install are asked the
same question and answer with the same public bytes.
"""

from __future__ import annotations

import contextlib
import io
import json
import tempfile
from pathlib import Path
from typing import Any, NamedTuple

from _pietto_cli_public import project, run
import pietto.cli as cli


_BOUNDARY_SHAPE = """shape Order:
    status: Text
    active: Bool
    amount: Int
    tax: Int
    optional_amount: Int | None
    score: Float
    weight: Float | None
    price: Decimal
    discount: Decimal | None
    order_date: Date | None
    created_at: Timestamp
"""


class Location(NamedTuple):
    line: int | None
    column: int | None
    end_line: int | None
    end_column: int | None


class Diagnostic(NamedTuple):
    code: str
    severity: str
    message: str
    location: Location


class ResolvedType(NamedTuple):
    name: str
    kind: str


_UNKNOWN = ResolvedType("<unknown>", "unknown")


class ValueFacts(NamedTuple):
    """A projection's type as `explain` prints it; `unknown` when it prints none."""

    kind: str
    resolved_type: ResolvedType
    nullability: str


class _UnknownFields(dict[str, ValueFacts]):
    def __missing__(self, name: str) -> ValueFacts:
        return ValueFacts("unknown", _UNKNOWN, "unknown")


def run_json(
    command: str, source: str, *options: str, name: str = "main.pietto"
) -> dict[str, Any]:
    """The JSON document of `pietto COMMAND FILE OPTIONS --format=json`."""
    with tempfile.TemporaryDirectory() as directory:
        path = Path(directory) / name
        path.write_text(source, encoding="utf-8")
        stdout = io.StringIO()
        with contextlib.redirect_stdout(stdout):
            cli.main([command, str(path), *options, "--format=json"])
    return json.loads(stdout.getvalue())


def diagnostics(source: str, *options: str) -> tuple[Diagnostic, ...]:
    """`check`'s diagnostics, in its order."""
    return _diagnostics(run_json("check", source, *options))


def project_diagnostics(source: str) -> tuple[Diagnostic, ...]:
    """`check --project`'s diagnostics of an EXPLICIT_MODULES project of `source` alone."""
    with tempfile.TemporaryDirectory() as directory:
        root = project(Path(directory), {"main.pietto": source})
        return _diagnostics(run("check", "--project", root, "--format=json").json)


def error_codes(source: str, *options: str) -> list[str]:
    """`check`'s error codes, in its order."""
    return [
        item.code for item in diagnostics(source, *options) if item.severity == "error"
    ]


def emitted_sql(source: str, dialect: str = "postgres") -> dict[str, str]:
    """`emit-sql`'s SQL by relation name; it asserts the emission succeeded."""
    document = run_json("emit-sql", source, "--dialect", dialect)
    assert document["ok"] is True, document["diagnostics"]
    return {artifact["name"]: artifact["sql"] for artifact in document["artifacts"]}


class Analysis(NamedTuple):
    """`check`'s diagnostics and `explain`'s types, by relation and name."""

    diagnostics: tuple[Diagnostic, ...]
    fields: dict[str, dict[str, ValueFacts]]
    projections: dict[str, dict[str, ValueFacts]]
    source: str

    def schema(self, relation: str | None = None) -> dict[str, ValueFacts]:
        """The output fields of a relation, the last one when unnamed; every
        field reads `unknown` when explain prints no metadata (an error)."""
        if not self.fields:
            return _UnknownFields()
        return self.fields[relation or list(self.fields)[-1]]

    def projection(self, name: str, relation: str | None = None) -> ValueFacts:
        """A projection's type; `unknown` when explain prints no metadata."""
        if not self.projections:
            return ValueFacts("unknown", _UNKNOWN, "unknown")
        return self.projections[relation or list(self.projections)[-1]][name]


def analysis(source: str, *options: str) -> Analysis:
    """`check` and `explain` of one source with the same options."""
    document = run_json("explain", source, *options)
    relations = document.get("metadata", {}).get("relations", [])
    return Analysis(
        diagnostics(source, *options),
        {
            entry["name"]: {
                item["name"]: _facts(item["type"])
                for item in entry["output_schema"]["fields"]
            }
            for entry in relations
        },
        {
            entry["name"]: {
                item["name"]: _facts(item["type"]) for item in entry["projections"]
            }
            for entry in relations
        },
        source,
    )


def explained_relation(source: str, name: str) -> dict[str, Any]:
    """`explain`'s metadata for one relation; it asserts the metadata exists."""
    document = run_json("explain", source)
    assert "metadata" in document, document["diagnostics"]
    (relation,) = (
        item for item in document["metadata"]["relations"] if item["name"] == name
    )
    return relation


def value_facts(source: str, relation: str, projection: str) -> ValueFacts:
    """One projection's type from `explain`; `unknown` when explain has none."""
    return analysis(source).projection(projection, relation)


def expression_facts(
    expression_source: str,
) -> tuple[ValueFacts, tuple[tuple[str, str], ...]]:
    """Return source typing and diagnostics for a projected expression."""
    source = _projected_source("postgres.table", f"value = {expression_source}")
    result = analysis(source)
    return result.projection("value", "projected"), tuple(
        (item.code, item.message) for item in result.diagnostics
    )


def _projected_source(connector: str, projections: str) -> str:
    return (
        _BOUNDARY_SHAPE
        + f'source orders: Order = {connector}("orders")\n'
        + "table projected:\n"
        + "    from orders\n"
        + "    select:\n"
        + f"        {projections}\n"
    )


def _facts(facts: dict[str, Any]) -> ValueFacts:
    if facts["status"] != "known":
        return ValueFacts("unknown", _UNKNOWN, facts.get("nullability", "unknown"))
    return ValueFacts(
        "known", ResolvedType(facts["name"], facts["kind"]), facts["nullability"]
    )


def _diagnostics(document: dict[str, Any]) -> tuple[Diagnostic, ...]:
    return tuple(
        Diagnostic(
            item["code"],
            item["severity"],
            item["message"],
            Location(
                *(
                    (item["location"] or {}).get(key)
                    for key in ("line", "column", "end_line", "end_column")
                )
            ),
        )
        for item in document["diagnostics"]
    )
