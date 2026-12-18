"""Run one explicit, bounded public S18 route campaign."""

from __future__ import annotations

import json
from pathlib import Path
import re
import secrets
import sys
import time
from typing import Any

import _pietto_execution_public_journey_check as journey


def _write(path: Path, value: dict[str, Any]) -> None:
    path.write_text(
        json.dumps(value, indent=2, sort_keys=True) + "\n", encoding="utf-8"
    )


def _publication(value: Any) -> dict[str, Any]:
    return {
        "terminal": value.terminal,
        "checkpoint": value.checkpoint,
        "extent": value.extent,
    }


def _ordinary(
    execution: Any, journey: Any, inputs: Any, relay_inputs: Any, root: Path
) -> dict[str, Any]:
    saved, generation, end, published, trust_refusals = journey.ordinary(
        execution, inputs
    )
    relay = journey.relay(execution, relay_inputs, str(root / "sink"))
    return {
        "save": saved.terminal,
        "trust_refusals": list(trust_refusals),
        "checkpoint": generation.checkpoint,
        "extent": generation.extent,
        "r1": end.terminal,
        "exported": generation.extent,
        "publication": published.terminal,
        "published_extent": published.extent,
        "relay": relay.terminal,
    }


def _r2(
    execution: Any,
    journey: Any,
    workspace: Any,
    fixture: Any,
    route: str,
    access: Any,
    premise: Any,
    prefix_limits: Any,
    recovery_limits: Any,
) -> dict[str, Any]:
    inputs = journey.Inputs(
        workspace,
        fixture.query,
        route,
        access,
        premise,
        recovery_limits,
        fixture.values,
        *fixture.trust,
    )
    prefix, generation, recovery, end, published, trust_refusals = journey.recoverable(
        execution,
        inputs,
        source_requirements=fixture.source_requirements,
        prefix_limits=prefix_limits,
        recovery_limits=recovery_limits,
    )
    return {
        "source": fixture.source,
        "source_order": [list(item) for item in fixture.source_order],
        "source_occurrences": fixture.source_occurrences,
        "expected_extent": fixture.expected_extent,
        "values": list(fixture.values),
        "trust_refusals": list(trust_refusals),
        "prefix": prefix.terminal,
        "recovery": recovery.terminal,
        "checkpoint": generation.checkpoint,
        "extent": generation.extent,
        "closings": len(generation.closings),
        "closing_policy": "recovery_after_failed_prefix",
        "r1": end.terminal,
        "exported": generation.extent,
        "publication": published.terminal,
        "published_extent": published.extent,
    }


def _workspace(execution: Any, root: Path) -> Any:
    return execution.create_workspace(root, budget_bytes=8 * 1024 * 1024)


def _failure_label(value: Any) -> str | None:
    if type(value) is not str:
        return None
    match = re.fullmatch(r"([A-Za-z_][A-Za-z0-9_]*):([A-Z][A-Z0-9_]*)", value)
    if match is not None:
        return match.group(0)
    name = value.partition(":")[0]
    return name if re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", name) else None


def _postgres_inputs(
    execution: Any,
    journey: Any,
    workspace: Any,
    project: Path,
    access: Any,
    limits: Any,
    route: str,
) -> Any:
    return journey.compile_inputs(
        execution,
        workspace,
        str(project),
        module="main.pietto",
        kind="table",
        name="active_items",
        dialect="postgres",
        emission_contract="contract.json",
        literal_policy="bind-safe",
        route=route,
        access=access,
        premise=execution.PostgresDeploymentPremise(("fixture", "pg_catalog")),
        limits=limits,
        values=(1,),
    )


def _mysql_inputs(
    execution: Any, journey: Any, workspace: Any, project: Path, resource: Any
) -> Any:
    return journey.compile_inputs(
        execution,
        workspace,
        str(project),
        module="main.pietto",
        kind="table",
        name="result",
        dialect="mysql",
        emission_contract="contract.json",
        route="mysql_rows",
        access=execution.MySQLAccess(
            "localhost",
            resource.port,
            "phase66",
            "pietto_query",
            resource._passwords[1],
            str(resource.ca_path),
            "pietto_query@%",
        ),
        premise=execution.MySQLDeploymentPremise(("phase66",)),
        limits=execution.ExecutionLimits(batch_rows=2, max_rows=64, seconds=60),
        values=(),
    )


def _verify_repeated_key(
    execution: Any, resource: Any, project: Path, access: Any, premise: Any
) -> None:
    """Reopening a compiled self-join must check the new snapshot before delivery."""
    from importlib import import_module

    import _pietto_sql_emission as emission
    from _pietto_execution_source_assurance_probe import manager, quoted

    pa = import_module("pyarrow")
    target = resource.target
    pg = target == "postgres"
    namespace = "public" if pg else "phase66"
    table = f"{namespace}.journey_keys"
    source = f"""shape Item:
    id: Int
    key: Int | None
    pair = unique(key, id)

source lhs: Item = {target}.table("{table}")

query checked:
    from lhs
    let other = lhs
    inner join other on lhs.id == other.id
    group by:
        lhs.id
    select:
        customer = lhs.id
        n = count()
"""
    contract = json.loads(emission.join_witness(target, "")["contract"])
    contract["sources"] = contract["sources"][:1]
    contract["sources"][0]["relation"]["name"] = "journey_keys"
    project.mkdir(mode=0o700)
    (project / "pietto.toml").write_text(emission.CONFIG, encoding="utf-8")
    (project / "main.pietto").write_text(source, encoding="utf-8")
    (project / "contract.json").write_text(json.dumps(contract), encoding="utf-8")
    query = execution.compile_query(
        project,
        module="main.pietto",
        kind="query",
        name="checked",
        dialect=target,
        emission_contract="contract.json",
        literal_policy="preserve",
    )
    checked = type(premise)(premise.schemas, verify_keys=True)
    routes = ("postgres_rows", "postgres_adbc") if pg else ("mysql_rows",)

    def read(route: str, policy: Any) -> list[tuple[int, int]]:
        with execution.execute(
            query, route=route, access=access, premise=policy
        ) as result:
            return sorted(
                (row["customer"], row["n"])
                for batch in result
                for row in pa.record_batch(batch).to_pylist()
            )

    identifier, key = quoted("order.id", target), quoted("key value", target)
    manager(
        resource,
        f"CREATE TABLE {table} ({identifier} BIGINT NOT NULL, {key} BIGINT NULL)",
    )
    if pg:
        manager(resource, f"GRANT SELECT ON {table} TO pietto_query")
    manager(
        resource, f"INSERT INTO {table} VALUES (1,NULL),(1,NULL),(90000337,80000673)"
    )
    for route in routes:
        if read(route, checked) != [(1, 4), (90000337, 1)]:
            raise ValueError("NULLABLE_KEY_ROWS")
    manager(resource, f"INSERT INTO {table} VALUES (90000337,80000673)")
    for route in routes:
        if read(route, premise) != [(1, 4), (90000337, 4)]:
            raise ValueError("UNCHECKED_KEY_ROWS")
        try:
            read(route, checked)
        except execution.AttemptFailed as error:
            failure = error.failure
            outcome = error.outcome
            # Only failure text can carry these values. The outcome also
            # includes a random attempt identifier unrelated to the input.
            message = f"{error!r} {failure!r} {failure}"
            private = ("90000337", "80000673", "journey_keys", "key value", "order.id")
            if (
                failure.code != "PIE-R2007"
                or failure.detail != target.upper() + "_SOURCE_UNIQUE"
                or failure.phase != "admission"
                or failure.relation != (namespace, "journey_keys")
                or failure.key_fields != ("key value", "order.id")
                or outcome is None
                or outcome.primary != failure
                or outcome.rows != 0
                or outcome.batches != 0
                or any(value in message for value in private)
            ):
                raise ValueError("KEY_REFUSAL_DETAILS") from error
        else:
            raise ValueError("KEY_RECHECK_REQUIRED")


def main(snapshot: str, evidence: str) -> int:
    snapshot_root, evidence_root = Path(snapshot), Path(evidence)
    evidence_root.mkdir(mode=0o700, parents=True, exist_ok=False)
    sys.path.insert(0, str(snapshot_root / "tests"))
    import _pietto_execution_api as api
    import _pietto_execution_api_probe as probe
    import _pietto_execution_jobs_probe as workspace_probe
    import _pietto_target_conformance_resources as resources_module
    import pietto.execution as execution

    report: dict[str, Any] = {
        "format": "pietto.s18-public-journey.v1",
        "snapshot": str(snapshot_root),
        "status": "STARTED",
    }
    postgres = mysql = None
    try:
        if not workspace_probe.qualified(evidence_root):
            report["status"] = "UNQUALIFIED_STORAGE"
            return 2
        pins = json.loads(
            (snapshot_root / "tests/phase66_target_pins.json").read_text()
        )
        postgres_root, mysql_root = (
            evidence_root / "resources",
            evidence_root / "mysql-resources",
        )
        for root in (postgres_root, mysql_root):
            root.mkdir(mode=0o700, parents=True)
        postgres = resources_module.Resources(
            "postgres", pins["targets"]["postgres"], postgres_root
        )
        mysql = resources_module.Resources(
            "mysql", pins["targets"]["mysql"], mysql_root
        )
        passwords = {role: secrets.token_hex(16) for role in probe.ROLES}
        routes, r2 = {}, {}
        report.update(routes=routes, r2=r2)
        postgres.acquire()
        from _pietto_execution_recovery_cases import (
            live_r2,
            prefix_limits,
            recovery_limits,
            setup_target,
            target_inputs,
        )

        postgres_providers = setup_target(postgres)
        r2_access, r2_premise = target_inputs(postgres)
        _verify_repeated_key(
            execution, postgres, evidence_root / "postgres-keys", r2_access, r2_premise
        )
        for route in ("postgres_rows", "postgres_adbc"):
            r2[route] = _r2(
                execution,
                journey,
                _workspace(execution, evidence_root / (route + "-r2")),
                live_r2(
                    evidence_root / (route + "-r2-project"),
                    postgres_providers,
                    target="postgres",
                ),
                route,
                r2_access,
                r2_premise,
                prefix_limits(),
                recovery_limits(),
            )
        report["server"] = probe.prepare_server(postgres, passwords)
        project = api.write_example(evidence_root / "project")
        access = execution.PostgresAccess(
            "127.0.0.1",
            postgres.port,
            "phase66",
            "pietto_reader",
            passwords["pietto_reader"],
            "require",
        )
        limits = execution.ExecutionLimits(batch_rows=2, max_rows=64, seconds=60)
        for route in ("postgres_rows", "postgres_adbc"):
            inputs = _postgres_inputs(
                execution,
                journey,
                _workspace(execution, evidence_root / route),
                project,
                access,
                limits,
                route,
            )
            relay_inputs = _postgres_inputs(
                execution,
                journey,
                _workspace(execution, evidence_root / (route + "-relay")),
                project,
                access,
                limits,
                route,
            )
            journey.preflight_refusals(execution, inputs)
            routes[route] = {
                "ordinary": _ordinary(
                    execution, journey, inputs, relay_inputs, evidence_root / route
                )
            }

        mysql.acquire()
        from _pietto_execution_api_mysql_native import _configure_tls, _public_project
        from _pietto_execution_source_assurance_probe import manager

        _configure_tls(mysql)
        mysql_providers = setup_target(mysql)
        mysql_access, mysql_premise = target_inputs(mysql)
        _verify_repeated_key(
            execution, mysql, evidence_root / "mysql-keys", mysql_access, mysql_premise
        )
        r2["mysql_rows"] = _r2(
            execution,
            journey,
            _workspace(execution, evidence_root / "mysql-r2"),
            live_r2(
                evidence_root / "mysql-r2-project",
                mysql_providers,
                target="mysql",
            ),
            "mysql_rows",
            mysql_access,
            mysql_premise,
            prefix_limits(),
            recovery_limits(),
        )
        mysql_project_root = evidence_root / "mysql-project"
        mysql_project_root.mkdir(mode=0o700)
        mysql_project = _public_project(mysql_project_root)
        manager(
            mysql,
            "CREATE TABLE phase66.s06_public_rows "
            "(left_id BIGINT NOT NULL,right_key BIGINT NULL)",
        )
        manager(
            mysql,
            "INSERT INTO phase66.s06_public_rows (left_id,right_key) "
            "VALUES (1,NULL),(1,NULL)",
        )
        mysql_inputs = _mysql_inputs(
            execution,
            journey,
            _workspace(execution, evidence_root / "mysql-workspace"),
            mysql_project,
            mysql,
        )
        mysql_relay_inputs = _mysql_inputs(
            execution,
            journey,
            _workspace(execution, evidence_root / "mysql-relay-workspace"),
            mysql_project,
            mysql,
        )
        journey.preflight_refusals(execution, mysql_inputs)
        mysql_journey_root = evidence_root / "mysql-journey"
        mysql_journey_root.mkdir(mode=0o700)
        routes["mysql_rows"] = {
            "ordinary": _ordinary(
                execution,
                journey,
                mysql_inputs,
                mysql_relay_inputs,
                mysql_journey_root,
            )
        }
        report.update(
            status="PASS",
        )
        return 0
    except Exception as error:
        report.update(
            status="FAILED",
            error={
                "type": type(error).__name__,
                "code": getattr(error, "code", None),
                "detail": getattr(error, "detail", None),
                "reason": str(error),
            },
        )
        return 1
    finally:
        report["cleanup"] = {
            "postgres": "not_started"
            if postgres is None
            else postgres.cleanup()["status"],
            "mysql": "not_started" if mysql is None else mysql.cleanup()["status"],
        }
        if report.get("status") == "PASS":
            try:
                journey.check(report)
            except Exception as error:
                report.update(
                    status="FAILED",
                    error={"type": type(error).__name__, "reason": str(error)},
                )
        _write(evidence_root / "report.json", report)
        if report["status"] == "FAILED":
            return 1


def _measurement_status(sample: dict[str, Any]) -> str:
    required = (
        "container_cpu_percent",
        "container_memory_used_bytes",
        "container_memory_limit_bytes",
        "database_clock",
        "database_client_realtime_offset_bounds_ns",
    )
    return (
        "OBSERVED"
        if all(sample.get(key) is not None for key in required)
        else "PARTIAL"
    )


def _measure_targets(
    pins: dict[str, Any],
    evidence_root: Path,
    resources_module: Any,
    observer: Any,
    *,
    clock: Any = time.monotonic,
) -> tuple[list[dict[str, Any]], BaseException | None]:
    """Acquire, sample, and close each target before the next target begins."""
    targets: list[dict[str, Any]] = []
    interrupted: BaseException | None = None
    for target in ("postgres", "mysql"):
        resource = None
        started = clock()
        row: dict[str, Any] = {"target": target, "status": "STARTED"}
        try:
            target_root = evidence_root / target
            target_root.mkdir(mode=0o700, parents=True)
            resource = resources_module.Resources(
                target, pins["targets"][target], target_root
            )
            with resources_module.deadline(20 * 60):
                resource.acquire()
                sample = observer.observe(resource)
            row.update(status=_measurement_status(sample), sample=sample)
        except BaseException as error:
            row.update(
                status="FAILED",
                error={
                    "type": type(error).__name__,
                    "reason": _failure_label(str(error)),
                },
            )
            interrupted = error if not isinstance(error, Exception) else None
        finally:
            row["elapsed_seconds"] = clock() - started
            try:
                row["cleanup"] = (
                    "not_started" if resource is None else resource.cleanup()["status"]
                )
            except BaseException as error:
                row["cleanup"] = "FAILED_EXCEPTION"
                row["cleanup_error"] = type(error).__name__
                interrupted = error if not isinstance(error, Exception) else interrupted
            if resource is not None and row["cleanup"] != "success":
                row["status"] = "CLEANUP_FAILED"
            if row["elapsed_seconds"] > 20 * 60:
                row["status"] = "TIME_CAP_EXCEEDED"
            targets.append(row)
        if row["status"] in {"FAILED", "CLEANUP_FAILED", "TIME_CAP_EXCEEDED"}:
            break
        if interrupted is not None:
            break
    return targets, interrupted


def measurement_main(snapshot: str, evidence: str) -> int:
    """Calibrate two current owned containers serially; it runs no query journey."""
    snapshot_root, evidence_root = Path(snapshot), Path(evidence)
    evidence_root.mkdir(mode=0o700, parents=True, exist_ok=False)
    sys.path.insert(0, str(snapshot_root / "tests"))
    import _pietto_harness_resource_observer as observer
    import _pietto_target_conformance_resources as resources_module

    pins = json.loads((snapshot_root / "tests/phase66_target_pins.json").read_text())
    targets, interrupted = _measure_targets(
        pins, evidence_root, resources_module, observer
    )
    report: dict[str, Any] = {
        "format": "pietto.resource-calibration.v1",
        "snapshot": str(snapshot_root),
        "targets": targets,
        "sample_bound": 2,
        "status": "PASS"
        if len(targets) == 2 and all(row["status"] == "OBSERVED" for row in targets)
        else "PARTIAL_OR_FAILED",
    }
    _write(evidence_root / "report.json", report)
    if interrupted is not None:
        raise interrupted
    return 0 if report["status"] == "PASS" else 1


if __name__ == "__main__":
    if sys.argv[1] == "measure":
        raise SystemExit(measurement_main(sys.argv[2], sys.argv[3]))
    raise SystemExit(main(sys.argv[1], sys.argv[2]))
