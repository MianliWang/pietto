"""Run only inside one of the comparison's disposable environments."""

import hashlib
import json
import sqlite3
import subprocess
import sys
from contextlib import closing
from importlib.metadata import distributions
from pathlib import Path

from pietto import _native, execution
from pietto.compiler import compile_sql

CLI = Path(sys.executable).with_name("pietto")
QUERIES = {
    "postgres": "order_totals",
    "mysql": "balances",
    "duckdb": "wait_summary",
    "sqlite": "event_calendar",
}


def compile_example(source, dialect, report):
    project = source / "examples" / "projects" / dialect
    selector = dict(
        module="main.pietto",
        kind="query",
        name=QUERIES[dialect],
        dialect=dialect,
        emission_contract="contract.json",
    )
    options = ["--project", project, "--format", "json"]
    for key, value in selector.items():
        options.extend(["--" + key.replace("_", "-"), value])
    output = subprocess.check_output([CLI, "emit-sql", *options])
    emission = compile_sql(project, **selector)
    assert emission.status == "VERIFIED" and emission.document == output
    report[dialect] = hashlib.sha256(output).hexdigest()
    if dialect in ("postgres", "mysql"):
        summary = subprocess.check_output([CLI, "capabilities", *options])
        assert json.loads(summary)["sql_emission"]["status"] == "VERIFIED"
        report[dialect + "_capabilities"] = hashlib.sha256(summary).hexdigest()
    return execution.compile_query(project, **selector)


def bundle_roundtrip(query, path):
    bundle = execution.export_bundle(query)
    records = dict(
        expected_pin=bundle.pin,
        accepted_producer=bundle.producer,
        accepted_compatibility=bundle.compatibility,
    )
    assert execution.load_bundle(bundle.payload, **records).origin == "bundle"
    path.write_bytes(bundle.payload)
    path.with_suffix(".json").write_text(json.dumps(records))


def reject_foreign_bundles(directory):
    for dialect in ("postgres", "mysql"):
        records = json.loads((directory / f"{dialect}.json").read_text())
        try:
            execution.load_bundle((directory / dialect).read_bytes(), **records)
        except execution.RequestRejected as error:
            assert error.code == "PIE-R1005", error
        else:
            raise AssertionError(f"Accepted a {dialect} bundle from the other build")


def sqlite(query):
    import datetime
    import pyarrow as pa

    path = Path.cwd() / "events.db"
    with closing(sqlite3.connect(path)) as database:
        database.execute(
            "CREATE TABLE events (id INTEGER NOT NULL, occurred_at TEXT NOT NULL) STRICT"
        )
        database.execute("INSERT INTO events VALUES (1, '2024-02-29 23:59:59.999999')")
        database.commit()
    access = execution.SQLiteFileInput(path)
    with execution.execute(
        query, route="sqlite_file", access=access, premise=None
    ) as result:
        rows = []
        for batch in result:
            with batch:
                rows += pa.record_batch(batch).to_pylist()
    assert result.outcome.end == "COMPLETE"
    assert rows == [
        {"id": 1, "event_date": datetime.date(2024, 2, 29), "event_hour": 23}
    ], rows
    return "COMPLETE"


def duckdb(source, mode, report):
    if mode == "base":
        # A table-free query needs no Arrow object to reach the extra check.
        project = source / "examples/projects/duckdb"
        contract = json.loads((project / "contract.json").read_bytes())
        contract["sources"] = []
        Path("contract.json").write_text(json.dumps(contract))
        Path("pietto.toml").write_bytes((project / "pietto.toml").read_bytes())
        Path("main.pietto").write_text("query seed:\n    values(id: Int):\n        1\n")
        query = execution.compile_query(
            Path.cwd(),
            module="main.pietto",
            kind="query",
            name="seed",
            dialect="duckdb",
            emission_contract="contract.json",
        )
        access = ()
    else:
        import pyarrow as pa

        query = compile_example(source, "duckdb", report)
        table = pa.table({"wait_minutes": pa.array([2, None, 3, 8, 12], pa.int64())})
        access = execution.DuckDBArrowInput("visits", table)
    try:
        with execution.execute(
            query, route="duckdb_arrow", access=access, premise=None
        ) as result:
            rows = []
            for batch in result:
                assert mode == "full"
                with batch:
                    rows += pa.record_batch(batch).to_pylist()
    except execution.ExecutionError as error:
        assert mode != "full" and error.code == "PIE-R2001", error
        expected = (
            "ARROW_DEPENDENCY_MISSING"
            if mode == "base"
            else "EXECUTION_DEPENDENCY_MISSING"
        )
        assert error.detail == expected, error
        return [error.code, error.detail]
    assert mode == "full" and result.outcome.end == "COMPLETE"
    assert rows == [{"measured": 4, "median_minutes": 5.5}], rows
    return rows


def probe(mode, source):
    if mode == "foreign":
        reject_foreign_bundles(source)
        return "PIE-R1005"
    installed = {dist.name: dist.version for dist in distributions()}
    expected = {"pip", "pietto"}
    if mode != "base":
        expected.add("pyarrow")
    assert set(installed) == expected, installed
    report = {}
    sqlite_outcome = None
    if mode == "base":
        for dialect in QUERIES:
            query = compile_example(source, dialect, report)
            if dialect in ("postgres", "mysql"):
                bundle_roundtrip(query, Path(dialect))
    else:
        sqlite_outcome = sqlite(compile_example(source, "sqlite", report))
    outcome = duckdb(source, mode, report)
    return dict(
        code_identity=_native.code_identity(),
        installed=installed,
        documents=report,
        duckdb_arrow=outcome,
        sqlite_file=sqlite_outcome,
    )


if __name__ == "__main__":
    if sys.prefix == sys.base_prefix or Path.cwd() != Path(sys.prefix) / "probe":
        raise SystemExit("Use compare.py to create the disposable environment")
    print(json.dumps(probe(sys.argv[1], Path(sys.argv[2]))))
