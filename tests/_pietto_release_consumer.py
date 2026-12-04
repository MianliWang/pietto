"""Pietto's consumer sample (R10): a program that uses public surfaces only.

scripts/package_smoke.py runs it with `python -I` in each installed cell, so it
imports Pietto from the installed wheel and nothing from the checkout, and
tests/test_release_installation.py runs it on the checkout. It asserts public
behaviour and pins no version: the CLI's JSON through `pietto.cli.main`, the
Python compile API and its equality with the CLI, the path that builds the
input of `pietto.sql.emit_postgres_sql`, a compiled query that `execute`
refuses before any connection and, where DuckDB is installed, a
`duckdb_arrow` batch that each `pietto.interop` function converts, or refuses
when its extra is missing.
"""

from __future__ import annotations

import contextlib
import importlib
import importlib.util
import io
import json
import sys
import tempfile
from pathlib import Path
from typing import Any

import pietto.cli
from pietto import execution, interop
from pietto.compiler import compile_sql
from pietto.ir import build_ir
from pietto.parser_api import parse_source
from pietto.semantic import analyze
from pietto.sql import SqlArtifactKind, emit_postgres_sql

CONFIG = 'schema_version = 2\n\n[sources]\ninclude = ["*.pietto"]\n'
SOURCE = """shape Item:
    id: Int
    label: Text
    qty: Int
    price: Float

source items: Item = {source}

table active_items:
    from items
    where id > 1
    select:
        id
        label
        qty
        price
"""
QUERY = {
    "module": "main.pietto",
    "kind": "table",
    "name": "active_items",
    "emission_contract": "contract.json",
}
INT = {"kind": "int_range", "min": "0", "max": "100"}
TEXT = {
    "kind": "text",
    "max_characters": 64,
    "encoding": "UTF8",
    "collation": "C",
    "padding": "NO PAD",
}
FLOAT = {"kind": "finite_float", "format": "binary64"}
TARGETS = {
    "postgres": (
        'postgres.table("fixture.items")',
        {"family": "postgres", "release": "18.6"},
        {"namespace": "fixture", "name": "items"},
        "relation_rows",
        ("pg_int8", "pg_text", "pg_int8", "pg_float8"),
        "postgres_extended",
    ),
    "duckdb": (
        'duckdb.arrow("items")',
        {"family": "duckdb", "release": "2.0.1"},
        {"namespace": "arrow", "name": "items"},
        "arrow_registration",
        ("arrow_int64", "arrow_string", "arrow_int64", "arrow_float64"),
        "duckdb_prepared",
    ),
}


def project(root: Path, dialect: str) -> Path:
    source, target, relation, scan, storages, protocol = TARGETS[dialect]
    fields = zip(("id", "label", "qty", "price"), storages, (INT, TEXT, INT, FLOAT))
    contract = {
        "format": "pietto.emission-contract.v1",
        "target": target,
        "sources": [
            {
                "selector": {
                    "module": "main.pietto",
                    "kind": "source",
                    "name": "items",
                },
                "relation": relation,
                "scan": scan,
                "fields": [
                    {
                        "ordinal": ordinal,
                        "name": name,
                        "column": name,
                        "representation": {
                            "storage": {"kind": storage},
                            "nullable": False,
                            "domain": domain,
                        },
                    }
                    for ordinal, (name, storage, domain) in enumerate(fields)
                ],
                "premises": [
                    {"key": key, "scope": "source", "value": True}
                    for key in ("row_domain_matches", "read_only_object")
                ],
            }
        ],
        "environment": [
            {"key": key, "scope": "statement", "value": value}
            for key, value in (
                ("client_encoding", "UTF8"),
                ("operator_environment", "builtin_only"),
                *(
                    (("identifier_case", "quoted_exact"),)
                    if dialect == "postgres"
                    else ()
                ),
                ("parameter_protocol", protocol),
            )
        ],
    }
    root.mkdir()
    (root / "pietto.toml").write_text(CONFIG, encoding="utf-8")
    (root / "main.pietto").write_text(SOURCE.format(source=source), encoding="utf-8")
    (root / "contract.json").write_text(json.dumps(contract), encoding="utf-8")
    return root


def cli(*argv: str) -> tuple[int, str]:
    out = io.StringIO()
    with contextlib.redirect_stdout(out):
        code = pietto.cli.main(list(argv))
    return code, out.getvalue()


def check_cli_json(root: Path) -> None:
    code, out = cli("check", str(root / "main.pietto"), "--format", "json")
    document = json.loads(out)
    assert code == 0 and document["schema_version"] == 1, out
    assert document["command"] == "check" and document["ok"] is True, out
    assert document["diagnostics"] == [] and document["cli_errors"] == [], out
    (root / "bad.pietto").write_text(
        'shape A:\n    id: Int\n\nsource a: A = postgres.table("a")\n\n'
        "table t:\n    from a\n    select:\n        x = nosuch(id)\n",
        encoding="utf-8",
    )
    code, out = cli("check", str(root / "bad.pietto"), "--format", "json")
    document = json.loads(out)
    assert code == 1 and document["ok"] is False, out
    assert document["diagnostics"], out
    assert all(item["code"].startswith("PIE-") for item in document["diagnostics"])
    (root / "bad.pietto").unlink()


def check_compile_api(root: Path) -> None:
    emission = compile_sql(root, dialect="postgres", **QUERY)
    document = json.loads(emission.document)
    assert emission.status == document["status"] == "VERIFIED", document
    assert document["format"] == "pietto.sql-emission.v1", document
    assert document["sql"].startswith(("SELECT", "WITH")), document["sql"]
    selectors = ("--module", "main.pietto", "--kind", "table", "--name", "active_items")
    code, out = cli(
        "emit-sql", "--project", str(root), *selectors, "--dialect", "postgres",
        "--emission-contract", "contract.json", "--format", "json",
    )  # fmt: skip
    # The Equality Law: the document is the CLI's stdout byte for byte.
    assert code == 0 and out.encode() == emission.document


def check_emit_postgres_sql(root: Path) -> None:
    parsed = parse_source((root / "main.pietto").read_text(encoding="utf-8"))
    assert parsed.ast is not None and not parsed.diagnostics
    analyzed = analyze(parsed.ast)
    assert analyzed.script is not None and not analyzed.diagnostics
    lowered = build_ir(analyzed.script, analyzed.model)
    assert lowered.ir is not None and not lowered.diagnostics
    result = emit_postgres_sql(lowered.ir)
    assert not result.diagnostics
    [artifact] = result.artifacts
    assert (artifact.kind, artifact.name) == (SqlArtifactKind.RELATION, "active_items")
    code, out = cli("emit-sql", str(root / "main.pietto"), "--dialect", "postgres")
    assert code == 0 and artifact.sql.strip() in out, (artifact.sql, out)


def check_execute_refusal(root: Path) -> None:
    query = execution.compile_query(root, dialect="postgres", **QUERY)
    access = execution.PostgresAccess(
        host="127.0.0.1", port=9, database="app", user="u", password="p"
    )
    try:
        execution.execute(query, route="postgres_rows", access=access, premise=None)
    except execution.RequestRejected as error:
        # RequestRejected means that nothing connected.
        assert error.code == "PIE-R1001", error.code
    else:
        raise AssertionError("execute() accepted a query without its premise")


def check_duckdb_batch_and_interop(root: Path) -> dict[str, str]:
    pa: Any = importlib.import_module("pyarrow")
    query = execution.compile_query(root, dialect="duckdb", **QUERY)
    table = pa.table(
        {
            "id": pa.array([0, 2, 3], pa.int64()),
            "label": pa.array(["zero", "two", "three"], pa.string()),
            "qty": pa.array([0, 1, 2], pa.int64()),
            "price": pa.array([0.5, 1.5, 2.5], pa.float64()),
        }
    )
    access = execution.DuckDBArrowInput("items", table)
    outcomes: dict[str, str] = {}
    rows = []
    with execution.execute(
        query, route="duckdb_arrow", access=access, premise=None
    ) as result:
        for batch in result:
            with batch:
                rows += pa.record_batch(batch).to_pylist()
                outcomes |= convert(batch)
    assert result.outcome.end == "COMPLETE", result.outcome
    assert sorted(rows, key=lambda row: row["id"]) == [
        {"id": 2, "label": "two", "qty": 1, "price": 1.5},
        {"id": 3, "label": "three", "qty": 2, "price": 2.5},
    ], rows
    return outcomes


def convert(batch: execution.ResultBatch) -> dict[str, str]:
    """Each function on the batch: its result when its target is installed,
    else the ModuleNotFoundError that names its extra."""
    ax = None
    if importlib.util.find_spec("matplotlib") is not None:
        figure: Any = importlib.import_module("matplotlib.figure")
        ax = figure.Figure().add_subplot()
    calls = {
        "to_pandas": ("pandas", lambda: list(interop.to_pandas(batch).columns)),
        "to_polars": ("polars", lambda: interop.to_polars(batch).columns),
        "to_numpy": ("numpy", lambda: sorted(interop.to_numpy(batch, 0).tolist())),
        "to_scipy_csr": (
            "scipy",
            lambda: interop.to_scipy_csr(batch, 0, 2, 3, (4, 3)).nnz,
        ),
        "plot_line": (
            "matplotlib",
            lambda: type(interop.plot_line(batch, 0, 3, ax=ax)).__name__,
        ),
        "plot_scatter": (
            "matplotlib",
            lambda: type(interop.plot_scatter(batch, 2, 3, ax=ax)).__name__,
        ),
    }
    expected = {
        "to_pandas": ["id", "label", "qty", "price"],
        "to_polars": ["id", "label", "qty", "price"],
        "to_numpy": [2, 3],
        "to_scipy_csr": 2,
        "plot_line": "Line2D",
        "plot_scatter": "PathCollection",
    }
    outcomes = {}
    for name, (target, call) in calls.items():
        if importlib.util.find_spec(target) is not None:
            # No package-check cell installs DuckDB beside an interop target, so
            # CI never runs this branch; the interop consumers check each conversion.
            assert call() == expected[name], name
            outcomes[name] = "converted"
        else:
            try:
                call()
            except ModuleNotFoundError:
                outcomes[name] = "refused: extra missing"
            else:
                raise AssertionError(f"{name} ran without {target}")
    # A field that no function admits is refused before any target import.
    try:
        interop.to_numpy(batch, 1)
    except ValueError:
        outcomes["to_numpy of Text"] = "refused: field"
    else:
        raise AssertionError("to_numpy admitted a Text field")
    return outcomes


def main() -> int:
    ran: dict[str, object] = {}
    with tempfile.TemporaryDirectory(prefix="pietto-consumer-") as temporary:
        root = project(Path(temporary) / "postgres", "postgres")
        check_cli_json(root)
        check_compile_api(root)
        check_emit_postgres_sql(root)
        check_execute_refusal(root)
        ran["postgres"] = "cli json, compile api, emit_postgres_sql, refusal"
        if all(importlib.util.find_spec(m) for m in ("pyarrow", "duckdb")):
            ran["duckdb_arrow"] = check_duckdb_batch_and_interop(
                project(Path(temporary) / "duckdb", "duckdb")
            )
        else:
            ran["duckdb_arrow"] = "not run: needs pyarrow and duckdb"
    print(f"[consumer-sample] {json.dumps(ran, sort_keys=True)}", flush=True)
    return 0


if __name__ == "__main__":
    sys.exit(main())
