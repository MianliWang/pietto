"""Run one explicit, bounded public S18 route campaign."""

from __future__ import annotations

import json
from itertools import product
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
    # The window's order ends with the declared key of the sources, which are views: no catalog
    # proves a view's key, and a saved attempt takes no "data".
    premise = type(premise)(premise.schemas, verify="trust")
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
    if prefix.failure is None or prefix.failure.code != "PIE-R3004":
        raise ValueError("PREFIX_FAILURE")
    if recovery.failure is not None:
        raise ValueError("RECOVERY_FAILURE")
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
    """Reopening a compiled self-join that relies on a key, written out or as a path
    of a model, must verify it against the new snapshot before delivery: by default
    from the catalog, which has no such key, under verify="data" from the rows, and
    not at all under "trust"."""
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
    inner join other on lhs.id == other.id and lhs.key == other.key
    group by:
        lhs.id
    select:
        customer = lhs.id
        n = sum(lhs.id)

model lhs:
    twin = lhs on twin.id == lhs.id and twin.key == lhs.key
    total = sum(id)

query measured:
    from lhs
    where key is not None
    group by twin.id
    select:
        customer = twin.id
        n = total
"""
    contract = json.loads(emission.join_witness(target, "")["contract"])
    contract["sources"] = contract["sources"][:1]
    contract["sources"][0]["relation"]["name"] = "journey_keys"
    project.mkdir(mode=0o700)
    (project / "pietto.toml").write_text(emission.CONFIG, encoding="utf-8")
    (project / "main.pietto").write_text(source, encoding="utf-8")
    (project / "contract.json").write_text(json.dumps(contract), encoding="utf-8")
    queries = [
        execution.compile_query(
            project,
            module="main.pietto",
            kind="query",
            name=name,
            dialect=target,
            emission_contract="contract.json",
            literal_policy="preserve",
        )
        for name in ("checked", "measured")
    ]
    workspace = _workspace(execution, project.with_name(project.name + "-saved"))
    checked = type(premise)(premise.schemas, verify="data")
    trusted = type(premise)(premise.schemas, verify="trust")
    routes = ("postgres_rows", "postgres_adbc") if pg else ("mysql_rows",)

    def read(query: Any, route: str, policy: Any) -> list[tuple[int, int]]:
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
    one = 90000337
    cases = list(product(queries, routes))
    for query, route in cases:
        if read(query, route, checked) != [(one, one)]:
            raise ValueError("NULLABLE_KEY_ROWS")
    manager(resource, f"INSERT INTO {table} VALUES (90000337,80000673)")
    for query, route in cases:
        if read(query, route, trusted) != [(one, 4 * one)]:
            raise ValueError("TRUSTED_KEY_ROWS")
        for policy, detail, count in (
            (premise, "source_key_unproven", None),
            (checked, "source_key_duplicate", 1),
        ):
            try:
                read(query, route, policy)
            except execution.AttemptFailed as error:
                failure = error.failure
                outcome = error.outcome
                # Only failure text can carry these values. The outcome also
                # includes a random attempt identifier unrelated to the input.
                message = f"{error!r} {failure!r} {failure}"
                private = (str(one), "80000673")
                # The text names the relation and the key, and `repr(failure)` does not.
                names = ("journey_keys", "key value", "order.id")
                if (
                    failure.code != "PIE-R2007"
                    or failure.detail != detail
                    or failure.phase != "admission"
                    or failure.relation != (namespace, "journey_keys")
                    or failure.key_fields != ("key value", "order.id")
                    or failure.field is not None
                    or failure.count != count
                    or outcome is None
                    or outcome.primary != failure
                    or outcome.rows != 0
                    or outcome.batches != 0
                    or any(value in message for value in private)
                    or any(name not in str(failure) for name in names)
                    or any(name in repr(failure) for name in names)
                ):
                    raise ValueError("KEY_REFUSAL_DETAILS") from error
                # A saved run and the same call after it say the same.
                if policy is checked:  # verify="data" is only for execute()
                    continue
                operation = execution.new_operation()
                for terminal in ("FAILED", "REPLY_LOST_OR_PARTIAL"):
                    reply = execution.save(
                        workspace,
                        query,
                        operation=operation,
                        route=route,
                        access=access,
                        premise=policy,
                    )
                    if (reply.terminal, reply.failure) != (terminal, failure):
                        raise ValueError("SAVED_KEY_REFUSAL_DETAILS") from error
            else:
                raise ValueError("KEY_RECHECK_REQUIRED")


def _verify_collation(
    execution: Any, resource: Any, project: Path, access: Any, premise: Any
) -> None:
    """A Text column whose own collation is not one of bytes is compared, ordered and
    grouped by its bytes, also where PostgreSQL plans a conditional as the column alone,
    `lower` reads its letters after a key too, and one that the
    contract declares wrongly is refused, as is a nondeterministic one that the query
    reads, also by a saved run."""
    from importlib import import_module

    import _pietto_sql_emission as emission
    from _pietto_execution_source_assurance_probe import manager

    pa = import_module("pyarrow")
    target = resource.target
    pg = target == "postgres"
    namespace = "public" if pg else "phase66"
    own, binary = (
        ("en_US.utf8", "C") if pg else ("utf8mb4_0900_ai_ci", "utf8mb4_0900_bin")
    )
    source = f"""shape Parent:
    code: Text
    parent_code = unique(code)

shape Child:
    id: Int
    code: Text

source parents: Parent = {target}.table("{namespace}.journey_parents")
source children: Child = {target}.table("{namespace}.journey_children")

query codes:
    from parents
    select:
        code
    order by code

query spelled:
    from parents
    select distinct code

query letters:
    from spelled
    select:
        code
        low = lower(code)
    order by code

query fallback(flag: Bool):
    from parents
    select:
        shown = code if flag else "z"
    order by shown
    limit 2

query totals:
    from children
    inner join parents on children.code == parents.code
    group by:
        parents.code
    select:
        code = parents.code
        n = sum(children.id * 1)
    order by code
"""

    def compiled(name: str, collation: str) -> Any:
        contract = json.loads(emission.join_witness(target, "")["contract"])
        base = contract["sources"][0]
        fields = json.loads(emission.fixture(target)["contract"])["sources"][0][
            "fields"
        ]
        kept = {"id": fields[0], "code": fields[2]}
        kept["code"]["representation"]["domain"]["collation"] = collation
        if name == "fallback":
            contract["environment"].append(
                {
                    "key": "parameter_protocol",
                    "scope": "statement",
                    "value": "postgres_extended" if pg else "mysql_prepared",
                }
            )
        contract["sources"] = [
            base
            | {
                "selector": base["selector"] | {"name": relation},
                "relation": {"namespace": namespace, "name": f"journey_{relation}"},
                "fields": [
                    kept[field] | {"name": field, "ordinal": ordinal, "column": field}
                    for ordinal, field in enumerate(fields)
                ],
            }
            for relation, fields in (
                ("parents", ["code"]),
                ("children", ["id", "code"]),
            )
        ]
        root = project / f"{name}-{collation}"
        root.mkdir(mode=0o700, parents=True)
        (root / "pietto.toml").write_text(emission.CONFIG, encoding="utf-8")
        (root / "main.pietto").write_text(source, encoding="utf-8")
        (root / "contract.json").write_text(json.dumps(contract), encoding="utf-8")
        return execution.compile_query(
            root,
            module="main.pietto",
            kind="query",
            name=name,
            dialect=target,
            emission_contract="contract.json",
        )

    text = "text" if pg else f"VARCHAR(64) CHARACTER SET utf8mb4 COLLATE {own}"
    for statement in (
        f"CREATE TABLE {namespace}.journey_parents (code {text} NOT NULL)",
        f"CREATE TABLE {namespace}.journey_children (id BIGINT NOT NULL, code {text} NOT NULL)",
        f"INSERT INTO {namespace}.journey_parents VALUES ('b'), ('a'), ('B'), ('A'), ('É')",
        f"INSERT INTO {namespace}.journey_children VALUES (10, 'a'), (5, 'b'), (1, 'A')",
    ):
        manager(resource, statement)
    if pg:
        for name in ("parents", "children"):
            manager(resource, f"GRANT SELECT ON public.journey_{name} TO pietto_query")
    # No index proves the key, and one in the column's own collation could not hold the rows.
    checked = type(premise)(premise.schemas, verify="data")
    expected = {
        "codes": [{"code": code} for code in "ABabÉ"],
        "letters": [{"code": code, "low": code.lower()} for code in "ABabÉ"],
        "fallback": [{"shown": code} for code in "AB"],
        "totals": [
            {"code": "A", "n": 1},
            {"code": "a", "n": 10},
            {"code": "b", "n": 5},
        ],
    }
    routes = ("postgres_rows", "postgres_adbc") if pg else ("mysql_rows",)

    def verify_rows(name: str, route: str, **bound: Any) -> None:
        with execution.execute(
            queries[name], route=route, access=access, premise=checked, **bound
        ) as result:
            if [
                row for batch in result for row in pa.record_batch(batch).to_pylist()
            ] != expected[name]:
                raise ValueError("COLLATION_ROWS")

    def refused(wrong: Any, route: str, premise: Any, **bound: Any) -> Any:
        try:
            with execution.execute(
                wrong, route=route, access=access, premise=premise, **bound
            ) as result:
                list(result)
        except execution.AttemptFailed as error:
            failure = error.failure
            if (
                failure.code != "PIE-R2007"
                or failure.detail != "source_collation_mismatch"
                or failure.phase != "admission"
                or failure.field != "code"
                or failure.relation is None
                or failure.relation[0] != namespace
                or failure.key_fields is not None
                or failure.count is not None
            ):
                raise ValueError("COLLATION_REFUSAL_DETAILS") from error
            return failure
        else:
            raise ValueError("COLLATION_CHECK_REQUIRED")

    queries = {name: compiled(name, own) for name in expected}
    for name in expected:
        wrong = compiled(name, binary)
        bound: dict[str, Any] = {}
        if name == "fallback":
            bound["parameters"] = {"flag": True}
        for route in routes:
            verify_rows(name, route, **bound)
            refused(wrong, route, premise, **bound)
    if pg:
        # `en_US` is `en_US.utf8` by another name, and PostgreSQL compares no column of the
        # one with a column of the other (42P22).
        manager(
            resource,
            "ALTER TABLE public.journey_children ALTER COLUMN code TYPE text "
            'COLLATE pg_catalog."en_US"',
        )
        for route in routes:
            refused(queries["totals"], route, checked)
        manager(
            resource,
            "CREATE COLLATION public.journey_ci (provider = icu, "
            "locale = 'und-u-ks-level2', deterministic = false)",
        )
        workspace = _workspace(execution, project.with_name(project.name + "-saved"))
        parents = "ALTER TABLE public.journey_parents "
        # A nondeterministic column that no query names stops nothing.
        manager(resource, parents + "ADD COLUMN mail text COLLATE public.journey_ci")
        for route in routes:
            verify_rows("codes", route)
        manager(
            resource,
            parents + "ALTER COLUMN code TYPE text COLLATE public.journey_ci",
        )
        for route in routes:
            failure = refused(queries["codes"], route, premise)
            reply = execution.save(
                workspace,
                queries["codes"],
                operation=execution.new_operation(),
                route=route,
                access=access,
                premise=premise,
            )
            if (reply.terminal, reply.failure) != ("FAILED", failure):
                raise ValueError("SAVED_COLLATION_REFUSAL_DETAILS")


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
        _verify_collation(
            execution, postgres, evidence_root / "postgres-text", r2_access, r2_premise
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
        _verify_collation(
            execution, mysql, evidence_root / "mysql-text", mysql_access, mysql_premise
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
