"""Public-entry port of the Phase68 S05 row cells and the S06 source cases.

S05 (`_pietto_execution_rows_probe`) and S06 (`_pietto_execution_source_assurance_probe`)
read their cases through the private execution layer of a checkout. This port
reads the same cases, on the same S06 retained-source fixture, through the
public entries of an installed Pietto only: one owned container per target,
then one fresh `-I -B` worker per target in the given environment that
compiles each case with `pietto.execution.compile_query` and reads it on every
route of the target with `execute`. `judge` holds the facts to the independent
literal oracles of S05/S06; given two runs (two installs) it also compares
their facts. Facts only a private layer can see are not judged; `PYTHON_ONLY`
names each with its proposed public replacement. An explicit command, never
run by pytest:

    PY tests/_pietto_execution_rows_public.py run --directory NEW --python INSTALLED_PY
    PY tests/_pietto_execution_rows_public.py judge RUN [RUN]
"""

from __future__ import annotations

import argparse
import importlib
from collections import Counter
from datetime import date, datetime, time as clock
from decimal import Decimal
import json
import os
from pathlib import Path
import re
import sys
from typing import Any
from uuid import UUID

ROOT = Path(__file__).resolve().parents[1]
FORMAT = "pietto.execution-rows-public.v1"
ROUTES = {"postgres": ("postgres_rows", "postgres_adbc"), "mysql": ("mysql_rows",)}
POLICY = {"preserve_literals": "preserve", "bind_safe_literals": "bind-safe"}
WORKER_SECONDS = 3600
LIMIT_SECONDS = 120
# S06's literal R2 values (`_pietto_execution_source_assurance_check`).
BIG = 9007199254740993
DEFAULT = 9007199254740995
THIRD = float.fromhex("0x1.5555555555555p-2")
TWO_THIRDS = float.fromhex("0x1.5555555555555p-1")
SEVEN_TYPES = (
    "timestamp[us]",
    "timestamp[us]",
    "extension<arrow.uuid>",
    "extension<arrow.uuid>",
    "int32",
    "bool",
    "double",
    "string",
)
WIDTHS = {
    "pg_int2": "int16",
    "pg_int4": "int32",
    "pg_int8": "int64",
    "my_smallint": "int16",
    "my_int": "int32",
    "my_bigint": "int64",
    "my_signed_int": "int64",
}
TERMINAL = ("EOF", "COMMIT_ACK", "COMPLETE")
# Each route's own normal cleanup term (0.2.3 `project_job_publication.CLEAN`).
CLEAN = {
    "postgres_rows": "CLOSED",
    "postgres_adbc": "LOCAL_CLOSED_REMOTE_UNOBSERVED",
    "mysql_rows": "LOCAL_CLOSED_REMOTE_UNOBSERVED",
}
# Facts the original probes judged on private objects, not judged here, each
# with the public or wire fact proposed in its place (lead rules, R-W9-57).
PYTHON_ONLY = {
    "submissions": "the SQL and arguments handed to psycopg/ADBC/mysql-connector; "
    "proposed: the public emission's `sql` (judged for the seven cells) and the "
    "rows against the independent oracle",
    "context": "the session's user, isolation, read-only, encoding and search_path "
    "read through the route's own connection; proposed: l3probepg's and "
    "l3probemy's server-table witnesses of the same session",
    "metadata": "wire type OIDs (PostgreSQL) and column type codes/flags (MySQL) "
    "seen by the Python driver; proposed: the Arrow schema of every batch "
    "against the contract's storage kinds (judged)",
    "native_calls": "mysql-connector prepare/execute/fetch/close calls and the ADBC "
    "execute/_bind calls; proposed: the outcome terminals (judged) and "
    "l3probemy's COM_STMT_EXECUTE server witness",
    "raw": "the driver's raw values before the consumer; proposed: the delivered "
    "values against the oracle (judged)",
    "origins": "the `pietto._project` modules a worker loaded and their files; "
    "proposed: the installed distribution's RECORD",
    "bound": "S05 bound_cases (private `bind_values` of a template); proposed: the "
    "public `parameters=` cells of the joint acceptance and api_probe",
    "nested": "S05 nested_cases (S10 Collect on postgres_rows); covered by the "
    "engine cells `exec/postgres_*/collect-*`",
    "requirements": "S06 retained-source requirements, refinement and enumeration "
    "objects; proposed: the joint acceptance's public R2 save/recover steps",
}


# -- values ------------------------------------------------------------------


def encode(value: Any) -> Any:
    """One delivered or expected scalar as exact JSON."""
    if value is None:
        return None
    if type(value) is bool:
        return ["bool", value]
    if type(value) is int:
        return ["int", str(value)]
    if type(value) is float:
        return ["float", value.hex()]
    if type(value) is str:
        return ["text", value]
    if type(value) is bytes:
        return ["bytes", value.hex()]
    if isinstance(value, Decimal):
        # Exact value; the scale is the Arrow type's, judged with the schema.
        return ["decimal", *map(str, value.as_integer_ratio())]
    if isinstance(value, UUID):
        return ["uuid", value.hex]
    if isinstance(value, (datetime, date, clock)):
        return [type(value).__name__, value.isoformat()]
    return ["unregistered", type(value).__name__, repr(value)]


def oracle_python(rows: Any, columns: list[dict]) -> list[list[Any]]:
    """S05's `oracle_values`, to Python values (independent fixture notation)."""
    converted = []
    for row in rows:
        values: list[Any] = []
        for value, column in zip(row, columns, strict=True):
            kind = column["logical_type"]["name"]
            if value["kind"] == "null":
                decoded = None
            elif kind == "Bool":
                raw = value["value"]
                if raw not in (True, False, "0", "1"):
                    raise ValueError("oracle Bool")
                decoded = raw is True or raw == "1"
            elif value["kind"] == "int":
                decoded = int(value["value"])
            elif value["kind"] == "float":
                decoded = float.fromhex(value["value"])
            elif value["kind"] == "decimal":
                decoded = Decimal(value["value"])
            elif kind == "UUID":
                decoded = UUID(hex=value["value"])
            else:
                decoded = value["value"]
            values.append(decoded)
        converted.append(values)
    return converted


# -- cases -------------------------------------------------------------------


def seven(target: str, precision: int, state: str) -> tuple[dict, str, str]:
    """S05 `seven_artifact`'s source and contract."""
    import _pietto_results_product as product

    source = product.temporal_source(target, mixed=True, all_nullable=True)
    contract = json.loads(product.temporal_input(target, mixed=True, all_nullable=True))
    contract["sources"][0]["relation"]["name"] = f"p68seven{precision}_{state}"
    contract["environment"].append(
        dict(
            key="identifier_case",
            scope="statement",
            value="quoted_exact"
            if target == "postgres"
            else "lower_case_table_names=0",
        )
    )
    if precision == 65:
        source = source.replace("Decimal(39, 4)", "Decimal(65, 30)")
        for part in ("storage", "domain"):
            contract["sources"][0]["fields"][8]["representation"][part].update(
                precision=65, scale=30
            )
    return {"main.pietto": source}, json.dumps(contract), "preserve_literals"


def _mysql_uuid_window(variant: str) -> tuple[dict, str, str]:
    """A direct UUID and its window values have different MySQL wire types."""
    import _pietto_results_product as product

    contract = json.loads(product.temporal_input("mysql"))
    contract["environment"].append(
        dict(key="identifier_case", scope="statement", value="lower_case_table_names=0")
    )
    source = contract["sources"][0]
    source["fields"] = source["fields"][2:]
    for index, field in enumerate(source["fields"]):
        field["ordinal"] = index
    header = """shape Row:
    identifier: UUID
    optional_identifier: UUID | None
source rows: Row = mysql.table("rows")
"""
    mixed = """query result:
    from rows
    select:
        identifier
        prev = lag(optional_identifier) window(order by identifier)
        following = lead(identifier) window(order by identifier)
        first_id = first_value(identifier) window(order by identifier)
        last_id = last_value(identifier) window(order by identifier)
        second = nth_value(identifier, 2) window(order by identifier)
"""
    forwarded = """table ranked:
    from rows
    select previous = lag(identifier) window(order by identifier)
query result:
    from ranked
    select previous
"""
    source["relation"]["name"] = "uuid_wrong" if variant == "varbinary" else "uuid_rows"
    body = forwarded if variant == "forwarded" else mixed
    return {"main.pietto": header + body}, json.dumps(contract), "preserve_literals"


# The text values keep their scale independently of Python's Decimal context.
_MAX_AMOUNT = "9" * 13 + "." + "9" * 30
_UNIT = "0." + "0" * 29 + "1"
MYSQL_SUMS = {
    "carry": (16, 0, ("9999999999999999", "1"), "10000000000000000"),
    "negative": (17, 2, ("-999999999999999.99", "-0.01"), "-1000000000000000.00"),
    "cancel": (43, 30, (_MAX_AMOUNT, _UNIT, "-" + _MAX_AMOUNT, None), _UNIT),
    "empty": (43, 30, (), None),
    "null": (16, 2, (None, None), None),
}


def case_names(target: str) -> tuple[tuple[str, str], ...]:
    from _pietto_execution_source_assurance_cases import CASES

    if target == "mysql":
        return (
            CASES
            + tuple(
                ("uuid_window", variant)
                for variant in ("mixed", "forwarded", "varbinary")
            )
            + tuple(("decimal_sum", variant) for variant in MYSQL_SUMS)
        )
    return CASES


def write_cases(
    work: Path, target: str, names: tuple[tuple[str, str], ...]
) -> list[dict[str, Any]]:
    import _pietto_execution_source_assurance_cases as sa
    import _pietto_sql_emission as emission

    cells = []
    for index, (case, variant) in enumerate(names):
        if case == "uuid_window":
            files, contract, policy = _mysql_uuid_window(variant)
        elif case == "decimal_sum":
            precision, scale, _, _ = MYSQL_SUMS[variant]
            source, declaration = emission.mysql_decimal_sum(
                precision,
                scale,
                nullable=variant != "carry",
                relation="amount_" + variant,
            )
            files = {"main.pietto": source}
            contract, policy = json.dumps(declaration), "preserve_literals"
        elif case == "R2_seven":
            precision, state = variant.split("_")
            files, contract, policy = seven(target, int(precision), state)
        else:
            item = sa.fixture(target, case, variant)
            files = emission.source_files(item["source"])
            contract, policy = item["contract"], item.get("policy", "preserve_literals")
        root = work / f"c{index:02d}"
        root.mkdir()
        (root / "pietto.toml").write_text(emission.CONFIG)
        for name, text in sorted(files.items()):
            if Path(name).name != name or not name.endswith(".pietto"):
                raise ValueError("closed fixture module path required")
            (root / name).write_text(text, encoding="utf-8", newline="\n")
        found = re.findall(r"^(table|query) result\b", files["main.pietto"], re.M)
        if len(found) != 1:
            raise ValueError("result declaration of " + case)
        (root / "contract.json").write_text(
            contract if isinstance(contract, str) else contract.decode()
        )
        cells.append(
            dict(
                key=case + "-" + variant,
                root=str(root),
                kind=found[0],
                policy=POLICY[policy],
            )
        )
    return cells


# -- worker (installed prefix, public entries only) ---------------------------


def _raised(error: BaseException) -> dict[str, Any]:
    fact: dict[str, Any] = {"class": type(error).__name__}
    for name in ("code", "detail"):
        if hasattr(error, name):
            fact[name] = getattr(error, name)
    failure = getattr(error, "failure", None)
    if failure is not None:
        fact.update(phase=failure.phase, sqlstate=failure.sqlstate, cause=failure.cause)
    return fact


def _failure(failure: Any) -> Any:
    if failure is None:
        return None
    return [
        failure.code,
        failure.detail,
        failure.phase,
        failure.sqlstate,
        failure.cause,
    ]


def _schema(schema: Any) -> list[list[Any]]:
    return [[field.name, str(field.type), field.nullable] for field in schema]


def _read(e: Any, pa: Any, query: Any, route: str, inputs: tuple) -> dict[str, Any]:
    access, premise, limits = inputs
    try:
        handle = e.execute(
            query, route=route, access=access, premise=premise, limits=limits
        )
    except BaseException as error:
        return {"refused": _raised(error)}
    fact: dict[str, Any] = {"schema": _schema(pa.schema(handle))}
    rows: list[Any] = []
    sizes: list[int] = []
    schemas: list[Any] = []
    raised = None
    try:
        with handle as result:
            for batch in result:
                record = pa.record_batch(batch)
                sizes.append(record.num_rows)
                schemas.append(_schema(record.schema))
                rows += [
                    [encode(v) for v in row.values()] for row in record.to_pylist()
                ]
    except e.AttemptFailed as error:
        raised = _raised(error)
    o = handle.outcome
    fact.update(
        raised=raised,
        rows=rows,
        batch_sizes=sizes,
        batch_schemas=schemas,
        outcome=dict(
            end=o.end,
            source=o.source,
            transaction=o.transaction,
            delivery=o.delivery,
            cleanup=o.cleanup,
            remote=o.remote_source_use_end,
            rows=o.rows,
            batches=o.batches,
            bytes=o.bytes,
            deadline_expired=o.deadline_expired,
            cancel=[o.cancel_requested, o.cancel_sent, o.cancel_observed],
            primary=_failure(o.primary),
            cleanup_failures=[_failure(f) for f in o.cleanup_failures],
        ),
    )
    return fact


def worker() -> int:
    config = json.loads(sys.stdin.readline())
    pa: Any = importlib.import_module("pyarrow")
    import pietto.execution as e

    target = config["target"]
    if target == "postgres":
        access = e.PostgresAccess(**config["access"])
        premise = e.PostgresDeploymentPremise(tuple(config["schemas"]))
    else:
        access = e.MySQLAccess(**config["access"])
        premise = e.MySQLDeploymentPremise(tuple(config["schemas"]))
    inputs = (access, premise, e.ExecutionLimits(seconds=LIMIT_SECONDS))
    facts: dict[str, Any] = {}
    for cell in config["cells"]:
        try:
            query = e.compile_query(
                cell["root"],
                module="main.pietto",
                kind=cell["kind"],
                name="result",
                dialect=target,
                emission_contract="contract.json",
                literal_policy=cell["policy"],
            )
        except e.CompileRejected as error:
            document = json.loads(error.emission)
            facts[cell["key"]] = {
                "compile": {
                    "status": error.status,
                    "codes": [
                        item["code"]
                        for item in (
                            *document["diagnostics"],
                            *document.get("blockers", ()),
                        )
                    ],
                }
            }
            continue
        except e.ExecutionError as error:
            facts[cell["key"]] = {"compile": {"status": "refused", **_raised(error)}}
            continue
        document = json.loads(query.emission)  # pyright: ignore[reportArgumentType]
        facts[cell["key"]] = {
            "compile": {
                "status": "compiled",
                "sql": document["sql"],
                "columns": document["columns"],
                "parameters": [list(item) for item in query.parameters],
            },
            "routes": {
                route: _read(e, pa, query, route, inputs) for route in config["routes"]
            },
        }
    descriptor = os.open(config["output"], os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    with os.fdopen(descriptor, "w", encoding="utf-8") as stream:
        json.dump(facts, stream, sort_keys=True, indent=1)
    return 0


# -- campaign (test tree; owns the containers) ---------------------------------


def run(directory: Path, *, python: Path, targets=("postgres", "mysql")) -> dict:
    import _pietto_execution_api_probe as api_probe
    import _pietto_target_conformance_resources as resources_module
    from _pietto_execution_recovery_cases import setup_target, target_inputs

    directory.mkdir(mode=0o700)
    pins = json.loads((ROOT / "tests/phase66_target_pins.json").read_text())
    report: dict[str, Any] = {"format": FORMAT, "python": str(python), "targets": {}}
    passwords: list[str] = []
    try:
        for target in targets:
            root = directory / ("resources-" + target)
            root.mkdir(mode=0o700)
            resource = resources_module.Resources(target, pins["targets"][target], root)
            passwords.extend(resource._passwords)
            state: dict[str, Any] = {}
            report["targets"][target] = state
            try:
                resource.acquire()
                if target == "mysql":
                    from _pietto_execution_api_mysql_native import _configure_tls

                    _configure_tls(resource)
                setup_target(resource)
                if target == "mysql":
                    from _pietto_execution_source_assurance_probe import manager

                    for variant, (precision, scale, values, _) in MYSQL_SUMS.items():
                        table = "phase66.amount_" + variant
                        required = " NOT NULL" if variant == "carry" else ""
                        manager(
                            resource,
                            f"CREATE TABLE {table} (id BIGINT PRIMARY KEY,"
                            f" money DECIMAL({precision},{scale}){required})",
                        )
                        if values:
                            rows = ", ".join(
                                f"({i}, {value or 'NULL'})"
                                for i, value in enumerate(values)
                            )
                            manager(resource, f"INSERT INTO {table} VALUES {rows}")
                    for name, kind in (
                        ("uuid_rows", "BINARY"),
                        ("uuid_wrong", "VARBINARY"),
                    ):
                        manager(
                            resource,
                            f"CREATE TABLE phase66.{name} (identifier BINARY(16) NOT NULL, optional_identifier {kind}(16))",
                        )
                        manager(
                            resource,
                            f"INSERT INTO phase66.{name} VALUES (X'{1:032x}', X'{3:032x}'), (X'{2:032x}', NULL)",
                        )
                access, premise = target_inputs(resource)
                work = directory / ("work-" + target)
                work.mkdir(mode=0o700)
                cells = write_cases(work, target, case_names(target))
                config = {
                    "target": target,
                    "routes": list(ROUTES[target]),
                    "access": {
                        f: getattr(access, f) for f in access.__dataclass_fields__
                    },
                    "schemas": list(premise.schemas),
                    "cells": cells,
                    "output": str(directory / ("facts-" + target + ".json")),
                }
                record = api_probe.run(
                    python,
                    [str(Path(__file__)), "worker"],
                    cwd=work,
                    stdin=json.dumps(config) + "\n",
                    seconds=WORKER_SECONDS,
                )
                state.update(
                    cells=len(cells),
                    returncode=record["returncode"],
                    seconds=round(record["seconds"], 1),
                    stderr=record["stderr"][-4000:],
                )
            finally:
                state["cleanup"] = resource.cleanup()["status"]
    finally:
        encoded = json.dumps(report, indent=2, sort_keys=True) + "\n"
        if any(secret and secret in encoded for secret in passwords):
            raise ValueError("credential in report")
        (directory / "report.json").write_text(encoded)
    return report


# -- judge (test tree; independent oracles) ------------------------------------


def expected(target: str, case: str, variant: str, columns: list[dict]) -> tuple:
    """Expected Python rows and whether their order is declared."""
    from _pietto_execution_rows_cases import expected as rows_expected, seven_rows

    if case == "decimal_sum":
        value = MYSQL_SUMS[variant][-1]
        return [(None if value is None else Decimal(value),)], False
    if case == "uuid_window":
        a, b, c = (UUID(int=i) for i in (1, 2, 3))
        if variant == "forwarded":
            return [(None,), (a,)], False
        if variant == "mixed":
            return [(a, None, b, a, a, None), (b, c, None, a, b, b)], False
        raise ValueError("a refused UUID source has no result rows")
    if case == "R2_mixed":
        rows = (
            [
                (0, 1, DEFAULT, 1, 0.0, 0.25, 1, 0, 0),
                (BIG, 2, 0, 2, THIRD, 0.75, 1, 0, BIG),
                (BIG, 3, BIG, 2, THIRD, 0.75, 2, BIG, BIG),
                (1, 4, BIG, 4, 1.0, 1.0, 3, BIG, 1),
            ]
            if target == "postgres"
            else [
                (1, 1, DEFAULT, 1, 0.0, 0.25, 1, 1, 1),
                (0, 2, 1, 2, THIRD, 0.5, 1, 1, 0),
                (BIG, 3, 0, 3, TWO_THIRDS, 1.0, 2, 0, BIG),
                (BIG, 4, BIG, 3, TWO_THIRDS, 1.0, 3, BIG, BIG),
            ]
        )
        return rows, True
    if case == "R2_repeated":
        rows = (
            [(0, 1, DEFAULT), (BIG, 2, 0)]
            if target == "postgres"
            else [(1, 1, DEFAULT), (0, 2, 1)]
        )
        return rows + rows, False
    if case == "R2_seven":
        precision, state = variant.split("_")
        if state == "empty":
            return [], False
        if state == "null":
            return [(None,) * 9], False
        return list(seven_rows("postgres", int(precision))), False
    rows, ordered = rows_expected(target, case, variant)
    return oracle_python(rows, columns), ordered


def expected_schema(case: str, variant: str, columns: list[dict]) -> list[list[Any]]:
    if case == "decimal_sum":
        precision, scale, _, _ = MYSQL_SUMS[variant]
        width = 128 if precision <= 16 else 256
        return [["total", f"decimal{width}({precision + 22}, {scale})", True]]
    if case == "uuid_window":
        labels = (
            ("previous",)
            if variant == "forwarded"
            else ("identifier", "prev", "following", "first_id", "last_id", "second")
        )
        return [
            [name, "extension<arrow.uuid>", name != "identifier"] for name in labels
        ]
    if case == "R2_seven":
        precision = int(variant.split("_")[0])
        scale = 4 if precision == 39 else 30
        types = (*SEVEN_TYPES, f"decimal256({precision}, {scale})")
        return [[c["label"], t, True] for c, t in zip(columns, types, strict=True)]
    schema = []
    for column in columns:
        kind, rep = column["logical_type"]["name"], column["representation"]
        if kind == "Int":
            typ = WIDTHS[rep["storage"]["kind"]]
        elif kind == "Decimal":
            domain = rep["domain"]
            width = 128 if domain["precision"] <= 38 else 256
            typ = f"decimal{width}({domain['precision']}, {domain['scale']})"
        else:
            typ = {"Float": "double", "Text": "string", "Bool": "bool"}[kind]
        schema.append([column["label"], typ, column["nullable"] is not False])
    return schema


def judge_route(
    route: str, fact: dict, rows: list, ordered: bool, schema: list
) -> list[str]:
    fails = []
    if "refused" in fact:
        return ["refused " + json.dumps(fact["refused"])]
    if fact["raised"] is not None:
        fails.append("raised " + json.dumps(fact["raised"]))
    o = fact["outcome"]
    terminal = (o["source"], o["transaction"], o["delivery"], o["cleanup"])
    if terminal != (*TERMINAL, CLEAN[route]):
        fails.append("terminals")
    if o["primary"] is not None or o["cleanup_failures"]:
        fails.append("failures")
    if o["rows"] != len(rows) or o["batches"] != len(fact["batch_schemas"]):
        fails.append("denominators")
    if fact["schema"] != schema:
        fails.append("schema")
    if any(s != fact["schema"] for s in fact["batch_schemas"]):
        fails.append("batch schema")
    want = [[encode(v) for v in row] for row in rows]
    if Counter(map(json.dumps, fact["rows"])) != Counter(map(json.dumps, want)):
        fails.append("values")
    elif ordered and fact["rows"] != want:
        fails.append("declared order")
    return fails


def judge_target(target: str, facts: dict) -> dict[str, Any]:
    import _pietto_sql_emission as emission
    from _pietto_execution_rows_probe import seven_sql

    verdicts: dict[str, Any] = {}
    for case, variant in case_names(target):
        key = case + "-" + variant
        fact = facts.get(key)
        if fact is None:
            verdicts[key] = ["missing"]
            continue
        compiled = fact["compile"]
        want = (
            "VERIFIED"
            if case.startswith("R2_") or case in {"uuid_window", "decimal_sum"}
            else emission.expected_status(case, variant, target)
        )
        if want != "VERIFIED":
            verdicts[key] = (
                [] if compiled["status"] == want else ["compile " + compiled["status"]]
            )
            continue
        if compiled["status"] != "compiled":
            verdicts[key] = ["compile " + json.dumps(compiled)]
            continue
        if case == "uuid_window" and variant == "varbinary":
            read = fact["routes"]["mysql_rows"]
            error = read.get("raised") or {}
            outcome = read.get("outcome", {})
            refusal = [
                "PIE-R2007",
                "MYSQL_SOURCE_TEMPORAL_UUID_QUALIFICATION",
                "admission",
            ]
            refused = (
                [error.get(k) for k in ("code", "detail", "phase")] == refusal
                and outcome.get("primary") == [*refusal, None, "ExecutionError"]
                and outcome.get("end") == outcome.get("delivery") == "FAILED"
                and outcome.get("transaction") == "ROLLBACK_ACK"
                and outcome.get("rows") == outcome.get("batches") == 0
                and read.get("rows") == []
            )
            verdicts[key] = [] if refused else ["UUID source qualification"]
            continue
        columns = compiled["columns"]
        rows, ordered = expected(target, case, variant, columns)
        schema = expected_schema(case, variant, columns)
        fails = []
        if case == "R2_seven":
            precision, state = variant.split("_")
            if compiled["sql"] != seven_sql(int(precision), state, target):
                fails.append("seven SQL")
        for route in ROUTES[target]:
            fails += [
                route + ": " + f
                for f in judge_route(
                    route, fact["routes"][route], rows, ordered, schema
                )
            ]
        verdicts[key] = fails
    return verdicts


def judge(runs: list[Path]) -> dict[str, Any]:
    result: dict[str, Any] = {"runs": [], "python_only": sorted(PYTHON_ONLY)}
    loaded = []
    for run_dir in runs:
        report = json.loads((run_dir / "report.json").read_text())
        facts = {}
        summary: dict[str, Any] = {"run": str(run_dir), "targets": {}}
        for target, state in report["targets"].items():
            path = run_dir / ("facts-" + target + ".json")
            if state.get("returncode") != 0 or not path.exists():
                summary["targets"][target] = {"error": state}
                continue
            facts[target] = json.loads(path.read_text())
            verdicts = judge_target(target, facts[target])
            failed = {k: v for k, v in verdicts.items() if v}
            routes = len(ROUTES[target])
            summary["targets"][target] = {
                "cases": len(verdicts),
                "pass": len(verdicts) - len(failed),
                "cells": sum(
                    routes if "routes" in facts[target].get(k, {}) else 1
                    for k in verdicts
                ),
                "failed": failed,
            }
        result["runs"].append(summary)
        loaded.append(facts)
    if len(loaded) == 2:
        differences = []
        for target in sorted(set(loaded[0]) | set(loaded[1])):
            a, b = loaded[0].get(target, {}), loaded[1].get(target, {})
            for key in sorted(set(a) | set(b)):
                if a.get(key) != b.get(key):
                    differences.append(target + " " + key)
        result["differences"] = differences
    result["ok"] = all(
        not t.get("failed") and "error" not in t
        for r in result["runs"]
        for t in r["targets"].values()
    ) and not result.get("differences")
    return result


def main() -> int:
    parser = argparse.ArgumentParser()
    sub = parser.add_subparsers(dest="command", required=True)
    sub.add_parser("worker")
    r = sub.add_parser("run")
    r.add_argument("--directory", type=Path, required=True)
    r.add_argument("--python", type=Path, required=True)
    r.add_argument("--target", action="append", choices=("postgres", "mysql"))
    j = sub.add_parser("judge")
    j.add_argument("runs", type=Path, nargs="+")
    args = parser.parse_args()
    if args.command == "worker":
        return worker()
    sys.path.insert(0, str(ROOT / "tests"))
    if args.command == "run":
        run(
            args.directory,
            python=args.python,
            targets=tuple(args.target or ("postgres", "mysql")),
        )
        print(json.dumps(judge([args.directory]), indent=1))
        return 0
    result = judge(args.runs[:2])
    print(json.dumps(result, indent=1))
    return 0 if result["ok"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
