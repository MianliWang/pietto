"""Offline fixture/observer/receipt controls; these tests never run a database."""

from __future__ import annotations

import argparse
from copy import deepcopy
import json
from pathlib import Path
import subprocess
from types import SimpleNamespace
from typing import Any
import zipfile

import pytest

from _pietto_cli_public import emit_sql
import _pietto_execution_nested_oracle as nested
import _pietto_sql_emission_public as emission_public
import _pietto_target_conformance as facility
import _pietto_target_conformance_cases as cases
import _pietto_target_conformance_observation as observation
import _pietto_target_conformance_resources as resources
from _pietto_target_conformance_facility import (
    FakeConnection,
    FakeResources,
    _injected_run,
)
from _pietto_repo_facts import REPOSITORY_FACTS
from _pietto_mysql_native_prepared import native_data


@pytest.mark.parametrize("target", cases.TARGETS)
def test_the_legacy_case_expects_the_emitted_statement(
    target: str, tmp_path: Path
) -> None:
    [artifact] = emit_sql(
        tmp_path, cases.legacy_source(target), target, "--format", "json"
    ).json["artifacts"]
    assert artifact["sql"] == cases.legacy_sql(target)


def test_observer_captures_exact_call_values_and_unavailable_nullability() -> None:
    connection = FakeConnection()
    view = observation.Observer("postgres", connection, "query")
    sql, params = cases.control("postgres", "C_parameters")
    result = view.capture(sql, params)
    cases.check_complete(result)
    assert connection.last is not None and connection.last.calls == [(sql, params)]
    assert result["parameters"] == [
        {"kind": "int", "value": "9007199254740993"},
        {"kind": "text", "value": cases.TEXT},
    ]
    assert result["metadata"][0][6] is None
    assert result["buffering"] == "client_complete"
    assert observation.scalar(True) != observation.scalar(1)
    assert observation.scalar(0.0) != observation.scalar(-0.0)
    with pytest.raises(observation.ObserverFailure, match="UNSUPPORTED_VALUE_TYPE"):
        observation.scalar(float("nan"))


@pytest.mark.parametrize(
    "fault,stage",
    [
        ("late_fetch", "fetch"),
        ("metadata", "fetch"),
        ("timeout", "execute"),
        ("close", "close"),
    ],
)
def test_injected_observer_failures_never_publish_complete_rows(
    fault: str, stage: str
) -> None:
    view = observation.Observer("postgres", FakeConnection(fault), "query")
    result = view.capture("SELECT id FROM phase66_rows")
    assert result["status"] == "failed"
    assert any(failure["stage"] == stage for failure in result["failures"])
    if fault == "late_fetch":
        assert result["rows"] == [[{"kind": "int", "value": "1"}]]
    with pytest.raises(ValueError, match="incomplete observation"):
        cases.check_complete(result)


def test_primary_and_close_failures_are_both_preserved() -> None:
    view = observation.Observer("postgres", FakeConnection("primary_close"), "query")
    result = view.capture("SELECT 1/0")
    assert [(error["stage"], error["kind"]) for error in result["failures"]] == [
        ("execute", "InjectedServerError"),
        ("close", "RuntimeError"),
    ]
    assert result["status"] == "failed"


def test_notice_objects_are_copied_and_loss_is_failure(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    connection = FakeConnection()
    view = observation.Observer("postgres", connection, "manager")
    diagnostic = SimpleNamespace(
        severity_nonlocalized="NOTICE",
        sqlstate="42P07",
        message_primary="already exists",
    )
    connection.callback(diagnostic)
    diagnostic.message_primary = "expired storage"
    assert view.diagnostics()["details"][0]["message"] == "already exists"
    assert view.diagnostics()["total"] is None
    monkeypatch.setattr(observation, "MAX_DIAGNOSTICS", 0)
    connection.callback(diagnostic)
    assert view.diagnostics()["complete"] is False
    monkeypatch.setattr(
        view,
        "diagnostics",
        lambda: {
            "protocol": "postgres_notices",
            "total": None,
            "details": [],
            "complete": False,
        },
    )
    result = view.capture("SELECT 1 AS v")
    assert result["status"] == "failed"
    assert result["failures"][0]["kind"] == "DIAGNOSTICS_INCOMPLETE"


def test_mysql_diagnostic_total_details_and_close_failure_are_separate() -> None:
    class DiagnosticCursor:
        sql = ""
        calls: list[str] = []

        def execute(self, sql: str) -> None:
            self.sql = sql
            self.calls.append(sql)

        def fetchall(self) -> list[tuple[Any, ...]]:
            return (
                [(2,)]
                if self.sql == "SHOW COUNT(*) WARNINGS"
                else [("Warning", 1265, "truncated")]
            )

        def close(self) -> None:
            raise RuntimeError("injected diagnostic close")

    cursor = DiagnosticCursor()
    view = observation.Observer(
        "mysql", SimpleNamespace(cursor=lambda **kwargs: cursor), "manager"
    )
    result = view.diagnostics()
    assert cursor.calls == ["SHOW COUNT(*) WARNINGS", "SHOW WARNINGS"]
    assert result["total"] == 2 and len(result["details"]) == 1
    assert result["details"][0]["sqlstate"] is None
    assert result["complete"] is False
    assert view.diagnostic_failures[0]["stage"] == "diagnostics.close"


def test_injected_recovery_uses_one_session_and_retains_failed_prefix() -> None:
    connection = FakeConnection()
    view = observation.Observer("postgres", connection, "query")
    result: dict[str, Any] = {"id": "E_recovery", "observations": []}
    facility.execute_case("E_recovery", "postgres", view, view, {}, result)
    # Injected recovery behavior is not actual-driver identity evidence.
    with pytest.raises(ValueError, match="cursor route identity"):
        cases.check_case(result, "postgres")
    assert result["recovery"] == "success"
    assert result["session_before"] == result["session_after"] == 41
    assert [result["observations"][i]["rows"] for i in (0, 2)] == [
        [[{"kind": "int", "value": "1"}]],
        [[{"kind": "int", "value": "2"}]],
    ]
    assert result["session_before"] == result["session_after"] == 41
    assert (result["state_after_failure"], result["state_after_recovery"]) == (3, 0)
    connection.fault = "recovery"
    failed: dict[str, Any] = {"id": "E_recovery", "observations": []}
    with pytest.raises(RuntimeError, match="rollback"):
        facility.execute_case("E_recovery", "postgres", view, view, {}, failed)
    assert failed["recovery"] == "failed"
    assert failed["observations"][1]["failures"][0]["sqlstate"] == "22012"


def test_owned_cleanup_retains_failures_and_never_deletes_foreign_resources(
    tmp_path: Path,
) -> None:
    pins, _ = facility.load_pins(facility.PINS)
    resource = FakeResources("postgres", pins["targets"]["postgres"], tmp_path)
    resource.fail_stop = True
    resource.manager = FakeConnection("connection_close")
    cleanup = resource.cleanup()
    assert cleanup["status"] == "failed" and cleanup["absent"] == {
        "container": True,
        "network": True,
    }
    assert {failure["stage"] for failure in cleanup["failures"]} == {
        "manager.close",
        "container.stop",
    }
    other = tmp_path / "other"
    other.mkdir()
    foreign = FakeResources("postgres", pins["targets"]["postgres"], other)
    foreign.foreign = True
    assert foreign.cleanup()["status"] == "failed"
    assert not any(command[1] in {"stop", "rm"} for command in foreign.commands)


def test_setup_failure_still_cleans_acquired_resources_and_writes_failure_receipt(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(facility, "Resources", FakeResources)
    monkeypatch.setattr(facility, "installed_generation", lambda *args: {})
    monkeypatch.setattr(facility, "driver_info", lambda *args: {})
    receipt = _injected_run(tmp_path, monkeypatch)
    assert receipt["status"] == "failed" and receipt["cleanup"]["status"] == "success"
    assert receipt["failures"][0]["category"] == "INFRASTRUCTURE_FAILURE"
    assert receipt["cleanup"]["absent"] == {"container": True, "network": True}


def test_generation_children_run_serially_with_their_own_deadlines(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    calls: list[tuple[list[str], Path, int]] = []

    def fake_command(
        argv: list[str], *, cwd: Path, timeout: int, stdin: str | None = None
    ) -> bytes:
        calls.append((argv, cwd, timeout))
        if argv[0] == "uv":
            return b""
        if argv[2] == "-c":
            return b'{"stdout": ""}'
        if len(argv) == 4:
            return b"{}"
        raise subprocess.TimeoutExpired(argv, timeout)

    monkeypatch.setattr(facility, "command", fake_command)
    monkeypatch.setattr(
        facility,
        "venv",
        SimpleNamespace(EnvBuilder=lambda **_: SimpleNamespace(create=lambda _: None)),
    )
    (tmp_path / "private").mkdir()
    probe = facility.EMISSION_PROBE
    expected = {
        "package_members": {"pietto/__init__.py": facility.digest(b"")},
        "harness": {
            probe.relative_to(facility.ROOT).as_posix(): facility.digest(
                probe.read_bytes()
            )
        },
    }
    wheel = tmp_path / "pietto.whl"
    with zipfile.ZipFile(wheel, "w") as archive:
        archive.writestr("pietto/__init__.py", b"")
        archive.writestr("pietto/_native.abi3.so", b"extension")
    with pytest.raises(subprocess.TimeoutExpired):
        facility.installed_generation("postgres", tmp_path, expected, wheel)
    scratch = tmp_path / "private" / "scratch"
    python = str(tmp_path / "private" / "venv" / "bin" / "python")
    # The run's own wheel is installed as given; nothing is built from the checkout.
    assert [call[0][:2] for call in calls] == [
        ["uv", "pip"],
        [python, "-I"],
        [python, "-I"],
        [python, "-I"],
    ]
    assert "--no-deps" in calls[0][0]
    legacy, emission, console = calls[1:]
    assert legacy[0][2] == "-c" and legacy[1:] == (scratch, 30)
    assert emission == (
        [python, "-I", str(scratch / "emission_probe.py"), "postgres"],
        scratch,
        120,
    )
    # Slice13: the console child follows the probe child serially with the
    # legacy child's 30 s deadline and names the installed console file.
    assert console == (
        [
            python,
            "-I",
            str(scratch / "emission_probe.py"),
            "postgres",
            "console",
            str(tmp_path / "private" / "venv" / "bin" / "pietto"),
        ],
        scratch,
        30,
    )
    assert (scratch / "emission_probe.py").read_bytes() == probe.read_bytes()


def test_generation_timeout_prevents_case_execution_and_fails_the_receipt(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    def timed_out(*args: Any) -> dict[str, Any]:
        raise subprocess.TimeoutExpired(["emission_probe.py", "postgres"], 120)

    monkeypatch.setattr(facility, "installed_generation", timed_out)
    receipt = _injected_run(tmp_path, monkeypatch)
    assert receipt["status"] == "failed" and receipt["generation"] is None
    assert receipt["cases"] == [] and receipt["drivers"] is None
    assert [
        (failure["stage"], failure["kind"], failure["category"])
        for failure in receipt["failures"]
    ] == [("generation", "TimeoutExpired", "UNRESOLVED_ATTRIBUTION")]
    assert receipt["cleanup"]["status"] == "success"
    assert receipt["cleanup"]["absent"] == {"container": True, "network": True}


def _observation(
    target: str,
    sql: str,
    rows: list[Any],
    names: list[str],
    types: list[int],
    params: list[Any] | None = None,
    *,
    identity: str = "query",
) -> dict[str, Any]:
    return {
        "sql": sql,
        "sql_sha256": facility.digest(sql.encode()),
        "parameters": params or [],
        "identity": identity,
        "prepared": target == "postgres" or bool(params),
        "buffering": "client_complete" if target == "postgres" else "unbuffered",
        "status": "success",
        "execute": "success",
        "fetch": "success" if names else "not_applicable",
        "close": "success",
        "metadata": [
            [name, kind, None, None, None, None, None]
            for name, kind in zip(names, types, strict=True)
        ]
        if names
        else None,
        "rows": rows,
        "diagnostics": {
            "protocol": "postgres_notices"
            if target == "postgres"
            else "mysql_warnings",
            "total": None if target == "postgres" else 0,
            "details": [],
            "complete": True,
        },
        "failures": [],
        "cursor_type": "psycopg.RawCursor"
        if target == "postgres"
        else "mysql.connector.cursor.MySQLCursorPrepared"
        if params
        else "mysql.connector.cursor.MySQLCursor",
        "api": "psycopg.RawCursor"
        if target == "postgres"
        else "mysql.connector.cursor.MySQLCursorPrepared"
        if params
        else "mysql.connector.cursor.MySQLCursor",
        "native": None,
    }


def _collect_labels(layout):
    """The positional result labels of a Collect parent row."""
    return [
        name
        for label, children in layout
        for name in ((label,) if children is None else (label, *children))
    ]


def _native_control_data(target):
    first = _observation(
        target, "SELECT 1 AS v", [[{"kind": "int", "value": "1"}]], ["v"], [23]
    )
    bad = _observation(
        target,
        "SELECT CAST($1 AS integer)"
        if target == "postgres"
        else "DO JSON_EXTRACT(?, '$')",
        [],
        [],
        [],
        [{"kind": "text", "value": "{"}],
    )
    bad.update(
        status="failed",
        execute="failed",
        fetch="not_started",
        failures=[
            {
                "stage": "execute",
                "kind": "ServerError",
                "sqlstate": "22P02" if target == "postgres" else "22032",
                "vendor_code": None if target == "postgres" else 3141,
            }
        ],
    )
    if target == "mysql":
        bad["diagnostics"].update(
            total=1,
            details=[
                {
                    "severity": "Error",
                    "vendor_code": 3141,
                    "sqlstate": None,
                    "message": "synthetic invalid JSON",
                }
            ],
        )
    second = _observation(
        target, "SELECT 2 AS v", [[{"kind": "int", "value": "2"}]], ["v"], [23]
    )
    warning = _observation(
        target,
        "CREATE TABLE IF NOT EXISTS phase66_rows (id BIGINT NOT NULL)"
        if target == "postgres"
        else "INSERT IGNORE INTO phase66_diagnostic_rows VALUES ('abcdef')",
        [],
        [],
        [],
        identity="fixture_manager",
    )
    warning["diagnostics"].update(
        total=None if target == "postgres" else 1,
        details=[
            {
                "severity": "NOTICE" if target == "postgres" else "Warning",
                "sqlstate": "42P07" if target == "postgres" else None,
                "vendor_code": None if target == "postgres" else 1265,
                "message": "synthetic warning",
            }
        ],
    )
    empty = _observation(
        target,
        "SELECT id FROM phase66_rows WHERE 1=0",
        [],
        ["id"],
        [20 if target == "postgres" else 8],
    )
    observations = [first, bad, second, warning, empty]
    if target == "mysql":
        native_data(warning, session=40)
        mismatch = _observation(target, "SELECT ? AS v", [], [], [])
        mismatch.update(
            status="failed",
            execute="not_started",
            fetch="not_started",
            failures=[{"stage": "parameter_count", "kind": "NATIVE_PARAMETER_COUNT"}],
        )
        observations.append(mismatch)
        late = _observation(
            target,
            "SELECT JSON_EXTRACT(?, '$')",
            [],
            ["JSON_EXTRACT(?, '$')"],
            [245],
            [{"kind": "text", "value": "{"}],
        )
        late.update(
            status="failed",
            execute="success",
            fetch="failed",
            failures=[
                {
                    "stage": "fetch",
                    "kind": "DataError",
                    "sqlstate": "22032",
                    "vendor_code": 3141,
                }
            ],
            diagnostics=deepcopy(bad["diagnostics"]),
        )
        observations.append(late)
        observations.append(
            _observation(
                target, "SELECT 3 AS v", [[{"kind": "int", "value": "3"}]], ["v"], [23]
            )
        )
    return {
        "id": "Q_native_lifecycle",
        "observations": observations,
        "session_before": 41,
        "session_after": 41,
        "recovery": "success",
    }


def _console_record(
    target: str, item: dict[str, Any], directory: Path
) -> dict[str, Any]:
    """Run the real CLI in-process over real files; the installed child does the
    same through the console entrypoint, so the record shapes are identical."""
    import contextlib
    import io

    from pietto import cli

    probe = facility.emission
    fixture_item = probe.fixture(target, item["id"], item["variant"])
    directory.mkdir(parents=True, exist_ok=True)
    (directory / "pietto.toml").write_text(probe.CONFIG)
    for name, content in sorted(probe.source_files(fixture_item["source"]).items()):
        (directory / name).write_text(content, encoding="utf-8")
    (directory / "contract.json").write_text(fixture_item["contract"], encoding="utf-8")
    artifact = directory / "artifact.json"
    argv = [
        "emit-sql",
        "--project",
        str(directory),
        "--module",
        "main.pietto",
        "--kind",
        item["kind"],
        "--name",
        "result",
        "--dialect",
        target,
        "--emission-contract",
        "contract.json",
        "--format",
        item["format"],
    ]
    if item["policy"] == "bind_safe_literals":
        argv += ["--literal-policy", "bind-safe"]
    if item["output"]:
        argv += ["--output", str(artifact)]
    out = io.TextIOWrapper(io.BytesIO(), encoding="utf-8", newline="")
    err = io.StringIO()
    with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
        status = cli.main(argv)
    out.flush()
    stdout = out.buffer.getvalue().decode("utf-8")
    artifact_text = artifact.read_text(encoding="utf-8") if artifact.exists() else None
    public = artifact_text if item["output"] else stdout
    return {
        **item,
        "exit_code": status,
        "stderr": err.getvalue(),
        "stdout": stdout if item["format"] == "text" else None,
        "stdout_sha256": facility.digest(stdout.encode()),
        "artifact_sha256": None
        if artifact_text is None
        else facility.digest(artifact_text.encode()),
        "public_sha256": facility.digest((public or "").encode()),
    }


@pytest.fixture(scope="module", autouse=True)
def _validated_once() -> Any:
    """One validation memo for the module: validation is a pure function of
    an artifact's bytes, so the receipts' unchanged artifacts are validated
    once, not again in every corruption's verification; a changed artifact is
    other bytes and is validated afresh."""
    with emission_public.public_validation_memo():
        yield


@pytest.mark.parametrize("target", cases.TARGETS)
def test_the_legacy_case_expects_what_the_compiler_emits(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], target: str
) -> None:
    from pietto import cli

    source = tmp_path / "legacy.pietto"
    source.write_text(cases.legacy_source(target), encoding="utf-8")
    status = cli.main(["emit-sql", str(source), "--dialect", target, "--format=json"])
    assert status == 0
    assert json.loads(capsys.readouterr().out)["artifacts"] == [
        {"kind": "relation", "name": "legacy_rows", "sql": cases.legacy_sql(target)}
    ]


@pytest.fixture(scope="module")
def valid_receipts(
    tmp_path_factory: pytest.TempPathFactory,
) -> tuple[dict[str, Any], str, dict[str, Any], dict[str, dict[str, Any]]]:
    pins, pins_digest = facility.load_pins(facility.PINS)
    expected = facility.inputs()
    result = {}
    for target in cases.TARGETS:
        legacy = {
            "schema_version": 1,
            "command": "emit-sql",
            "ok": True,
            "path": "legacy.pietto",
            "dialect": target,
            "diagnostics": [],
            "cli_errors": [],
            "artifacts": [
                {
                    "kind": "relation",
                    "name": "legacy_rows",
                    "sql": cases.legacy_sql(target),
                }
            ],
            "output": None,
        }
        stdout = json.dumps(legacy) + "\n"
        # The wheel: the tree's glue and one extension module.
        members = expected["package_members"] | {"pietto/_native.abi3.so": "e" * 64}

        def origins(names: frozenset[str]) -> dict[str, dict[str, str]]:
            return {
                name: {"member": member, "sha256": members[member]}
                for name, member in (
                    (
                        name,
                        "pietto/__init__.py"
                        if name == "pietto"
                        else "pietto/_native.abi3.so"
                        if name == "pietto._native"
                        else name.replace(".", "/") + ".py",
                    )
                    for name in sorted(names)
                )
            }

        generation = {
            "exit_code": 0,
            "stdout": stdout,
            "stderr": "",
            "origins": origins(facility.GENERATION_MODULES),
            "console_sha256": "c" * 64,
            "isolated": 1,
            "version": facility.CANDIDATE_VERSION,
            "identity": True,
            "wheel_sha256": "d" * 64,
            "wheel_members": members,
            "source_sha256": facility.digest(cases.legacy_source(target).encode()),
            "stdout_sha256": facility.digest(stdout.encode()),
        }
        probe = facility.emission
        emission_records = []
        for item in probe.generation_inputs(target):
            _, public = probe.compile_case(
                tmp_path_factory.mktemp("synthetic-emission"),
                item["source"],
                item["contract"],
                item["policy"],
            )
            emission_records.append(
                {
                    "id": item["id"],
                    "variant": item["variant"],
                    "source_sha256": facility.digest(
                        probe.source_bytes(item["source"])
                    ),
                    "contract_sha256": facility.digest(item["contract"].encode()),
                    "public": public.decode(),
                    "public_sha256": facility.digest(public),
                }
            )
        generation["emission"] = {
            "records": emission_records,
            "isolated": 1,
            "origins": origins(facility.EMISSION_MODULES),
            "probe_sha256": expected["harness"][
                facility.EMISSION_PROBE.relative_to(facility.ROOT).as_posix()
            ],
            "config_sha256": facility.digest(probe.CONFIG.encode()),
        }
        console_records = [
            _console_record(target, item, tmp_path_factory.mktemp("synthetic-console"))
            for item in probe.console_inputs(target)
        ]
        generation["console"] = {
            "records": console_records,
            "isolated": 1,
            "origins": origins(facility.CONSOLE_MODULES),
            "probe_sha256": expected["harness"][
                facility.EMISSION_PROBE.relative_to(facility.ROOT).as_posix()
            ],
            "config_sha256": facility.digest(probe.CONFIG.encode()),
            "console_sha256": "c" * 64,
        }
        synthetic_observations: dict[tuple[str, str], dict[str, Any]] = {}
        case_rows = []
        for case_id in cases.CASE_IDS[:3]:
            sql = (
                cases.legacy_sql(target)
                if case_id == "A_legacy"
                else cases.control(target, case_id)[0]
            )
            names = {
                "A_legacy": ["id"],
                "B_result": ["id", "note"],
                "C_parameters": ["a", "txt", "again"],
            }[case_id]
            types = {
                "postgres": {
                    "A_legacy": [20],
                    "B_result": [20, 1043],
                    "C_parameters": [20, 25, 20],
                },
                "mysql": {
                    "A_legacy": [8],
                    "B_result": [8, 253],
                    "C_parameters": [8, 253, 8],
                },
            }[target][case_id]
            params = (
                []
                if case_id != "C_parameters"
                else [
                    {"kind": "int", "value": "9007199254740993"},
                    {"kind": "text", "value": cases.TEXT},
                ]
                + (
                    [{"kind": "int", "value": "9007199254740993"}]
                    if target == "mysql"
                    else []
                )
            )
            case_rows.append(
                {
                    "id": case_id,
                    "observations": [
                        _observation(
                            target,
                            sql,
                            cases.expected_rows(case_id),
                            names,
                            types,
                            params,
                        )
                    ],
                }
            )
        d_sql = (
            "CREATE TABLE IF NOT EXISTS phase66_rows (id BIGINT NOT NULL)"
            if target == "postgres"
            else "INSERT IGNORE INTO phase66_diagnostic_rows VALUES ('abcdef')"
        )
        notice = _observation(target, d_sql, [], [], [], identity="fixture_manager")
        notice["diagnostics"]["details"] = (
            [{"severity": "NOTICE", "sqlstate": "42P07", "message": "already exists"}]
            if target == "postgres"
            else [
                {
                    "severity": "Warning",
                    "vendor_code": 1265,
                    "sqlstate": None,
                    "message": "truncated",
                }
            ]
        )
        if target == "mysql":
            notice["diagnostics"]["total"] = 1
        d = {
            "id": "D_diagnostics",
            "observations": [
                notice,
                _observation(
                    target,
                    "SELECT 1 AS v",
                    [[{"kind": "int", "value": "1"}]],
                    ["v"],
                    [23 if target == "postgres" else 3],
                ),
            ],
        }
        if target == "mysql":
            truncated = deepcopy(notice)
            truncated.update(
                status="failed",
                failures=[{"kind": "DIAGNOSTICS_INCOMPLETE", "stage": "diagnostics"}],
            )
            truncated["diagnostics"] = {
                "protocol": "mysql_warnings",
                "total": 1,
                "details": [],
                "complete": False,
            }
            d["observations"].append(truncated)
            d["settings"] = [
                _observation(target, sql, [], [], [], identity="fixture_manager")
                for sql in (
                    "SET SESSION max_error_count=0",
                    "SET SESSION max_error_count=64",
                )
            ]
        case_rows.append(d)
        for case_id in cases.SLICE2_CASE_IDS[4:]:
            privilege = case_id == "F_privilege_cleanup"
            bad_sql = (
                (
                    "CREATE TABLE public.phase66_denied (id BIGINT)"
                    if target == "postgres"
                    else "CREATE DATABASE phase66_denied"
                )
                if privilege
                else (
                    "SELECT 1/0"
                    if target == "postgres"
                    else "SELECT missing_column FROM phase66_rows"
                )
            )
            code = (
                ("42501" if privilege else "22012")
                if target == "postgres"
                else ("42000" if privilege else "42S22")
            )
            vendor = None if target == "postgres" else (1044 if privilege else 1054)
            bad = _observation(target, bad_sql, [], [], [])
            bad.update(
                status="failed",
                execute="failed",
                fetch="not_started",
                failures=[
                    {
                        "stage": "execute",
                        "kind": "ServerError",
                        "sqlstate": code,
                        "vendor_code": vendor,
                    }
                ],
            )
            if target == "mysql":
                bad["diagnostics"] = {
                    "protocol": "mysql_warnings",
                    "total": 1,
                    "details": [
                        {
                            "severity": "Error",
                            "vendor_code": vendor,
                            "message": "denied",
                            "sqlstate": None,
                        }
                    ],
                    "complete": True,
                }
            case: dict[str, Any] = {
                "id": case_id,
                "observations": [
                    _observation(
                        target,
                        "SELECT 1 AS v",
                        [[{"kind": "int", "value": "1"}]],
                        ["v"],
                        [23],
                    ),
                    bad,
                    _observation(
                        target,
                        "SELECT 2 AS v",
                        [[{"kind": "int", "value": "2"}]],
                        ["v"],
                        [23],
                    ),
                ],
                "recovery": "success",
                "session_before": 41,
                "session_after": 41,
            }
            if privilege:
                case["privileges_verified"] = True
                if target == "postgres":
                    flags = [
                        True,
                        False,
                        False,
                        True,
                        False,
                        True,
                        False,
                        False,
                        False,
                        False,
                        False,
                        False,
                        False,
                        False,
                    ]
                    case["privilege_observations"] = [
                        _observation(
                            target,
                            facility.PG_PRIVILEGES,
                            [
                                [
                                    {"kind": "text", "value": "pietto_query"},
                                    *(
                                        {"kind": "bool", "value": value}
                                        for value in flags
                                    ),
                                ]
                            ],
                            ["role", *("flag" + str(index) for index in range(14))],
                            [19, *([16] * 14)],
                        )
                    ]
                else:
                    case["privilege_observations"] = [
                        _observation(
                            target,
                            "SELECT CURRENT_USER(), CURRENT_ROLE()",
                            [
                                [
                                    {"kind": "text", "value": "pietto_query@%"},
                                    {"kind": "text", "value": "NONE"},
                                ]
                            ],
                            ["user", "role"],
                            [253, 253],
                        ),
                        _observation(
                            target,
                            "SHOW GRANTS FOR CURRENT_USER",
                            [
                                [
                                    {
                                        "kind": "text",
                                        "value": "GRANT USAGE ON *.* TO `pietto_query`@`%`",
                                    }
                                ],
                                [
                                    {
                                        "kind": "text",
                                        "value": "GRANT SELECT ON `phase66`.* TO `pietto_query`@`%`",
                                    }
                                ],
                            ],
                            ["grants"],
                            [253],
                        ),
                    ]
            else:
                case.update(
                    begin=_observation(target, "BEGIN", [], [], []),
                    state_after_failure=3 if target == "postgres" else True,
                    state_after_recovery=0 if target == "postgres" else False,
                )
            case_rows.append(case)
        values = (
            [
                "18.7 (Debian 18.7-1.pgdg12+5)",
                "180007",
                "PostgreSQL 18.7 (Debian 18.7-1.pgdg12+5)",
                "UTF8",
                "UTF8",
                "UTC",
                "10s",
                "pietto_manager",
                "63",
            ]
            if target == "postgres"
            else [
                "8.4.13",
                "MySQL Community Server - GPL",
                "x86_64",
                "Linux",
                "utf8mb4",
                "utf8mb4_0900_bin",
                resources.MYSQL_MODE,
                "10000",
                "root@%",
                "0",
            ]
        )
        env = {
            "query": _observation(
                target,
                facility.ENVIRONMENT_QUERIES[target],
                [
                    [
                        {
                            "kind": "int"
                            if target == "mysql" and index in {7, 9}
                            else "text",
                            "value": value,
                        }
                        for index, value in enumerate(values)
                    ]
                ],
                ["v" + str(index) for index in range(len(values))],
                [25] * len(values),
                identity="fixture_manager",
            ),
            "values": values,
            "image_config": pins["targets"][target]["config_digest"],
            "platform": "linux/amd64",
            "transport": {"mode": "loopback_plaintext"},
        }
        if target == "mysql":
            env["transport"] = {
                "mode": "owned_ca_tls",
                "ca": {
                    "container_id": "a" * 64,
                    "image_config": pins["targets"][target]["config_digest"],
                    "sha256": "e" * 64,
                },
                "verify_certificate": True,
                "verify_hostname": False,
                "allowed_versions": ["TLSv1.2", "TLSv1.3"],
                "certificate_policy": "ca_chain",
                "sessions": [
                    {
                        "identity": identity,
                        "session_id": session_id,
                        "observation": _observation(
                            target,
                            facility.MYSQL_TLS_QUERY,
                            [
                                [
                                    {"kind": "text", "value": "Ssl_cipher"},
                                    {"kind": "text", "value": "TLS_AES_256_GCM_SHA384"},
                                ],
                                [
                                    {"kind": "text", "value": "Ssl_version"},
                                    {"kind": "text", "value": "TLSv1.3"},
                                ],
                            ],
                            ["Variable_name", "Value"],
                            [253, 253],
                            identity=identity,
                        ),
                    }
                    for identity, session_id in (("fixture_manager", 40), ("query", 41))
                ],
            }
        cleanup = {
            "status": "success",
            "absent": {"container": True, "network": True},
            "failures": [],
            "elapsed_seconds": 1.0,
            "container_id": "a" * 64,
            "network_id": "b" * 64,
            "image_cache_retained": pins["targets"][target]["repository"]
            + "@"
            + pins["targets"][target]["platform_digest"],
        }
        events = [
            {
                "event": "image_verified",
                "reference": pins["targets"][target]["repository"]
                + "@"
                + pins["targets"][target]["platform_digest"],
                "contract": "descriptor",
                "runtime_image_id": pins["targets"][target]["platform_digest"],
                "descriptor_digest": pins["targets"][target]["platform_digest"],
                "os": "linux",
                "architecture": "amd64",
            },
            {"event": "network_acquired", "id": "b" * 64},
            {
                "event": "network_observed",
                "observation": {
                    "id": "b" * 64,
                    "driver": "bridge",
                    "internal": False,
                    "options": {"com.docker.network.bridge.gateway_mode_ipv4": "nat"},
                },
            },
            {"event": "container_acquired", "id": "a" * 64},
            {
                "event": "container_start_observed",
                "id": "a" * 64,
                "image": pins["targets"][target]["platform_digest"],
                "running": True,
                "ports": {
                    ("5432/tcp" if target == "postgres" else "3306/tcp"): [
                        {"HostIp": "127.0.0.1", "HostPort": "12345"}
                    ]
                },
            },
            {"event": "container_removed", "id": "a" * 64},
            {"event": "network_removed", "id": "b" * 64},
            {"event": "cleanup_complete", "result": cleanup},
        ]
        if target == "mysql":
            events.insert(
                3, {"event": "ca_extracted", "identity": env["transport"]["ca"]}
            )
        submissions = 20
        for case_id, variants in probe.VARIANTS.items():
            row = {"id": case_id, "observations": [], "variants": []}
            for record in [r for r in emission_records if r["id"] == case_id]:
                before = submissions
                document = emission_public.decode_public(record["public"].encode())
                if document["status"] == "VERIFIED":
                    named = case_id in {
                        "M_named_chain",
                        "N_imported_chain",
                        "O_named_later",
                        "L_let_relations",
                        "L_relation_exists",
                        "L_relation_scalar",
                        "L_relation_membership",
                    }
                    types = (
                        [25, 20, 16, 1700, 701]
                        if target == "postgres"
                        else [253, 8, 1, 246, 5]
                    )
                    if named:
                        types.append(20 if target == "postgres" else 8)
                    rows = (cases.chain_rows if named else cases.emission_rows)(
                        target, empty=record["variant"] == "empty"
                    )
                    if (case_id, record["variant"]) in cases.FILTERED_VARIANTS:
                        rows = cases.positive_id_rows(rows)
                    names: list[str] = [
                        str(label)
                        for label in (probe.CHAIN_LABELS if named else probe.LABELS)
                    ]
                    if (
                        case_id == "L_emission_blocked"
                        and record["variant"] in cases.MEANING_VARIANTS
                    ):
                        rows = cases.meaning_rows(target, record["variant"])
                        names = [str(label) for label in probe.LABELS]
                        types = cases.meaning_metadata(target, record["variant"])
                    if (
                        case_id == "V_row_blocked"
                        and record["variant"] in cases.BOOL_PROJECTIONS
                    ):
                        rows, label, code = cases.bool_projection(
                            target, record["variant"]
                        )
                        names, types = [label], [code]
                    if (case_id, record["variant"]) in cases.CHECKED_BIGINT_ROWS:
                        rows, label = cases.checked_bigint_expectation(
                            target, case_id, record["variant"]
                        )
                        names, types = [label], [20 if target == "postgres" else 8]
                    if case_id in {"T_row_direct", "U_row_named"}:
                        rows = cases.row_result_rows(
                            target, empty=record["variant"].startswith("empty")
                        )
                        names = [str(label) for label in probe.ROW_LABELS]
                        types = cases.row_result_metadata(target)
                    if (case_id, record["variant"]) == (
                        "L_relation_membership",
                        "select_truth",
                    ):
                        rows = cases.membership_truth_rows(target)
                        names = [str(label) for label in probe.MEMBERSHIP_TRUTH_LABELS]
                        types = [16 if target == "postgres" else 8] * len(names)
                    if record["variant"] == "truth_table":
                        rows = cases.truth_rows(target)
                        names = [str(label) for label in probe.TRUTH_LABELS]
                        types = [16 if target == "postgres" else 8] * len(names)
                    if (case_id, record["variant"]) in cases.FLOAT_EXPECTED:
                        rows, names, types = cases.float_receipt_rows(
                            target, case_id, record["variant"]
                        )
                    elif case_id in {
                        "W_join_shapes",
                        "W_join_values",
                        "V_join_full",
                        "V_join_nullsafe",
                    }:
                        rows = cases.join_rows(record["variant"], target)
                        names = [
                            str(label) for label in probe.JOIN_LABELS[record["variant"]]
                        ]
                        types = cases.join_metadata(target, record["variant"])
                    elif case_id in probe.WINDOW_CASES:
                        key = cases.window_key(case_id, record["variant"])
                        rows = cases.WINDOW_EXPECTATIONS[key]
                        names = [str(label) for label in cases.WINDOW_LABELS[key]]
                        types = cases.window_metadata(target, key)
                    elif case_id in probe.AGGREGATE_CASES:
                        rows = cases.aggregate_rows(target, case_id, record["variant"])
                        names = [
                            str(label)
                            for label in probe.aggregate_labels(
                                probe.AGGREGATE_LABELS, case_id, record["variant"]
                            )
                        ]
                        types = cases.aggregate_types(
                            target, case_id, record["variant"]
                        )
                    elif (case_id, record["variant"]) in cases.MIGRATED_JOIN_ROWS:
                        rows = cases.MIGRATED_JOIN_ROWS[case_id, record["variant"]]
                        names = [
                            str(label)
                            for label in cases.MIGRATED_JOIN_LABELS[
                                case_id, record["variant"]
                            ]
                        ]
                        types = [20 if target == "postgres" else 8] * len(names)
                    elif case_id == "M_metamorphic_composition":
                        rows, labels, types = cases.metamorphic_expectation(
                            target, record["variant"]
                        )
                        names = list(labels)
                    elif case_id == "Q_values_rows":
                        rows, labels, types = cases.values_expectation(
                            target, record["variant"]
                        )
                        names = list(labels)
                    elif case_id == "Q_table_function_series":
                        rows, labels, types = cases.series_expectation(
                            target, record["variant"]
                        )
                        names = list(labels)
                    elif case_id == "L_relation_collect":
                        segments, layout, types = cases.collect_expectation(
                            record["variant"]
                        )
                        rows = cases.collect_cells(nested.example(segments), layout)
                        names = _collect_labels(layout)
                    elif case_id == "L_retained_collection":
                        rows, names, types = cases.retained_expectation(
                            record["variant"]
                        )
                    elif case_id == "G_scan_row_domains":
                        rows, labels, types, _ = cases.row_domain_expectation(
                            target, record["variant"]
                        )
                        names = list(labels)
                    elif case_id in probe.RESULT_CASES or (
                        (case_id, record["variant"]) in cases.RESULT_MIGRATED
                    ):
                        rows, labels, types, _, _ = cases.result_expectation(
                            target, case_id, record["variant"]
                        )
                        names = [str(label) for label in labels]
                    elif case_id in probe.SET_CASES or (
                        (case_id, record["variant"]) in cases.SET_MIGRATED
                    ):
                        rows, labels, types, _, _ = cases.set_expectation(
                            target, case_id, record["variant"]
                        )
                        names = [str(label) for label in labels]
                    if case_id == "Q_query_parameters":
                        rows, labels, types = cases.parameter_expectation(
                            target, record["variant"]
                        )
                        names = list(labels)
                    observation = _observation(
                        target,
                        document["sql"],
                        rows,
                        names,
                        types,
                        cases.parameter_records(
                            document, probe.bindings(case_id, record["variant"])
                        ),
                    )
                    observation["prepared"] = True
                    observation["cursor_type"] = (
                        "psycopg.RawCursor"
                        if target == "postgres"
                        else "mysql.connector.cursor.MySQLCursorPrepared"
                    )
                    if case_id == "P_native_identifiers":
                        number = "7" if record["variant"].startswith("plain") else "11"
                        observation = _observation(
                            target,
                            document["sql"],
                            []
                            if record["variant"].startswith("empty")
                            else [[{"kind": "int", "value": number}]] * 2,
                            ["id"],
                            [20 if target == "postgres" else 8],
                        )
                        observation["prepared"] = True
                    elif case_id in {"R_fixed_direct", "S_fixed_named"}:
                        is_named = case_id == "S_fixed_named"
                        labels = (
                            probe.FIXED_NAMED_LABELS if is_named else probe.FIXED_LABELS
                        )
                        tags = probe.FIXED_NAMED_TAGS if is_named else probe.FIXED_TAGS
                        observation = _observation(
                            target,
                            document["sql"],
                            cases.fixed_rows(
                                target,
                                named=is_named,
                                empty=record["variant"].startswith("empty"),
                            ),
                            list(labels),
                            cases.fixed_metadata(target, named=is_named),
                            cases.parameter_records(document),
                        )
                        observation["prepared"] = True
                        if target == "mysql":
                            for metadata, tag in zip(
                                observation["metadata"], tags, strict=True
                            ):
                                metadata.extend((0, 309 if tag == "Text" else 63))
                    elif (
                        target == "mysql"
                        and case_id == "L_emission_blocked"
                        and record["variant"] == "uuid_meaning"
                    ):
                        # MySQL BINARY(16) is a binary carrier, so the native
                        # receipt keeps its raw bytes instead of text-decoding it.
                        observation["metadata"][-1].extend((0, 63))
                    if target == "postgres":
                        observation["api"] = observation["cursor_type"]
                    row["observations"].append(observation)
                    synthetic_observations[case_id, record["variant"]] = observation
                    submissions += 1
                row["variants"].append(
                    {
                        "variant": record["variant"],
                        "public_sha256": record["public_sha256"],
                        "submission_before": before,
                        "submission_after": submissions,
                    }
                )
            case_rows.append(row)
        console_row: dict[str, Any] = {
            "id": probe.CONSOLE_CASE,
            "observations": [],
            "witnesses": [],
        }
        api_by_input = {(r["id"], r["variant"]): r for r in emission_records}
        for record in console_records:
            before = submissions
            api_record = api_by_input[record["id"], record["variant"]]
            assert record["public_sha256"] == api_record["public_sha256"]
            document = emission_public.decode_public(api_record["public"].encode())
            if document["status"] == "VERIFIED":
                console_row["observations"].append(
                    deepcopy(synthetic_observations[record["id"], record["variant"]])
                )
                submissions += 1
            console_row["witnesses"].append(
                {
                    "witness": record["witness"],
                    "id": record["id"],
                    "variant": record["variant"],
                    "public_sha256": record["public_sha256"],
                    "submission_before": before,
                    "submission_after": submissions,
                }
            )
        case_rows.append(console_row)
        case_rows.append(_native_control_data(target))
        case_rows.sort(key=lambda case: cases.CASE_IDS.index(case["id"]))
        events[4:4] = [
            {"event": "connection_closed", "identity": "query", "session_id": 41},
            {"event": "connection_closed", "identity": "manager", "session_id": 40},
        ]
        result[target] = {
            "format": facility.FORMAT,
            "target": target,
            "commit": "1" * 40,
            "run_id": "synthetic",
            "run_attempt": 1,
            "inputs": expected,
            "pins_sha256": pins_digest,
            "pin": pins["targets"][target],
            "case_ids": list(cases.CASE_IDS),
            "full_manifest": True,
            "status": "success",
            "drivers": {
                "versions": pins["drivers"],
                "postgres_implementation": "binary",
                "mysql_implementation": "pure",
                "libpq_version": 180007,
                "libpq_build_version": 180007,
                "python": "3.13.13",
            },
            "generation": generation,
            "environment": env,
            "setup": [
                _observation(target, sql, [], [], [], identity="fixture_manager")
                for sql in [
                    *(sql for sql, _ in cases.setup(target)),
                    *(
                        [
                            "CREDENTIAL_MANAGEMENT",
                            "REVOKE ALL ON DATABASE phase66 FROM PUBLIC",
                            "GRANT CONNECT ON DATABASE phase66 TO pietto_query",
                            "REVOKE CREATE ON SCHEMA public FROM PUBLIC",
                            "GRANT USAGE ON SCHEMA public TO pietto_query",
                            "GRANT SELECT ON ALL TABLES IN SCHEMA public TO pietto_query",
                        ]
                        if target == "postgres"
                        else [
                            "CREDENTIAL_MANAGEMENT",
                            "GRANT SELECT ON phase66.* TO 'pietto_query'@'%'",
                        ]
                    ),
                ]
            ],
            "cases": case_rows,
            "resources": events,
            "cleanup": cleanup,
            "failures": [],
        }
        for index, params in (
            (
                3,
                [
                    {"kind": "int", "value": "1"},
                    {"kind": "int", "value": "7"},
                    {"kind": "null"},
                ],
            ),
            (
                4,
                [
                    {"kind": "int", "value": "2"},
                    {"kind": "int", "value": "7"},
                    {"kind": "null"},
                ],
            ),
            (
                5,
                [
                    {"kind": "int", "value": "3"},
                    {"kind": "int", "value": "9007199254740993"},
                    {"kind": "text", "value": cases.TEXT},
                ],
            ),
        ):
            result[target]["setup"][index]["parameters"] = params
            result[target]["setup"][index]["prepared"] = True
        loading = [
            *cases.emission_setup_parameters(target),
            *cases.aggregate_setup_parameters(target),
        ]
        for index, params in enumerate(loading, 7):
            result[target]["setup"][index]["parameters"] = params
            result[target]["setup"][index]["prepared"] = target == "postgres" or bool(
                params
            )
        collect_base = (
            len(cases.setup(target))
            - len(cases.retained_setup(target))
            - len(cases.collect_setup(target))
        )
        for index, params in enumerate(
            cases.collect_setup_parameters(target), collect_base
        ):
            result[target]["setup"][index]["parameters"] = params
        if target == "mysql":

            def migrate(value, *, transaction_control=False):
                if type(value) is list:
                    for child in value:
                        migrate(child)
                elif type(value) is dict:
                    if "sql_sha256" in value:
                        if value["identity"] == "query" and not transaction_control:
                            # Only the missing column is resolved at prepare;
                            # the denied CREATE DATABASE still fails at execute.
                            if any(
                                f.get("vendor_code") == 1054 for f in value["failures"]
                            ):
                                value["execute"] = "not_started"
                                value["failures"][0]["stage"] = "prepare"
                            native_data(value, session=41)
                        elif value["native"] is None and value["prepared"]:
                            value["api"] = value["cursor_type"] = (
                                "mysql.connector.cursor.MySQLCursorPrepared"
                            )
                        return
                    for key, child in value.items():
                        migrate(child, transaction_control=key == "begin")

            migrate(result[target])
    return pins, pins_digest, expected, result


@pytest.mark.parametrize("target", cases.TARGETS)
def test_data_only_receipt_controls_have_nonempty_positive_denominators(
    valid_receipts: Any, target: str
) -> None:
    pins, pins_digest, expected, receipts = valid_receipts
    facility.verify_receipt(
        receipts[target], target, pins, pins_digest, expected, "1" * 40, "synthetic", 1
    )


@pytest.mark.parametrize(
    "mutation",
    [
        "empty",
        "missing",
        "duplicate",
        "stale",
        "pins",
        "psycopg",
        "psycopg-binary",
        "libpq_version",
        "libpq_build_version",
        "build",
        "sql",
        "parameters",
        "fixture_parameters",
        "computed_order",
        "begin",
        "identity",
        "metadata",
        "origin",
        "extension_identity",
        "cleanup",
        "cleanup_journal",
        "network",
        "ports",
        "recovery",
        "privileges",
        "extra",
        "image_contract",
        "image_binding",
    ],
)
@pytest.mark.parametrize("target", cases.TARGETS)
def test_receipt_corruption_is_rejected_without_any_resource(
    valid_receipts: Any, target: str, mutation: str
) -> None:
    pins, pins_digest, expected, receipts = valid_receipts
    receipt = deepcopy(receipts[target])
    if mutation == "empty":
        receipt["case_ids"] = []
    elif mutation == "missing":
        receipt["cases"].pop()
    elif mutation == "duplicate":
        receipt["cases"][1] = deepcopy(receipt["cases"][0])
    elif mutation == "stale":
        receipt["commit"] = "2" * 40
    elif mutation == "pins":
        receipt["pin"]["platform_digest"] = "sha256:" + "0" * 64
    elif mutation in ("psycopg", "psycopg-binary"):
        receipt["drivers"]["versions"][mutation] = "0.0.0"
    elif mutation in ("libpq_version", "libpq_build_version"):
        # Another client release than the reviewed one, 18.7 like the server's.
        receipt["drivers"][mutation] = 180006
    elif mutation == "build":
        receipt["environment"]["values"][0] = "unreviewed"
    elif mutation == "sql":
        receipt["cases"][2]["observations"][0]["sql"] += " -- substituted"
    elif mutation == "parameters":
        receipt["cases"][2]["observations"][0]["parameters"][0] = {
            "kind": "float",
            "value": "0x1p53",
        }
    elif mutation == "fixture_parameters":
        receipt["setup"][5]["parameters"][1]["value"] = "9007199254740992"
    elif mutation == "computed_order":
        case = next(c for c in receipt["cases"] if c["id"] == "V_result_blocked")
        submitted = [
            v["variant"]
            for v in case["variants"]
            if v["submission_after"] != v["submission_before"]
        ]
        observation = case["observations"][submitted.index("order_expression")]
        rows = observation["rows"]
        # Preserve the whole bag, including the tied large integers.
        rows[0], rows[1] = rows[1], rows[0]
        if target == "mysql":
            native_data(observation, session=41)
    elif mutation == "begin":
        del receipt["cases"][4]["begin"]
    elif mutation == "identity":
        receipt["cases"][0]["observations"][0]["identity"] = "fixture_manager"
    elif mutation == "metadata":
        receipt["cases"][1]["observations"][0]["metadata"] = None
    elif mutation == "origin":
        receipt["generation"]["origins"]["pietto.cli"]["member"] = (
            "checkout/src/pietto/cli.py"
        )
    elif mutation == "extension_identity":
        # R-L5-6: the extension's code identity is not its build's marker.
        receipt["generation"]["identity"] = False
    elif mutation == "cleanup":
        receipt["cleanup"]["status"] = "unknown"
    elif mutation == "image_contract":
        # Renaming the contract without its own exposed digest is not evidence.
        image = next(
            event
            for event in receipt["resources"]
            if event["event"] == "image_verified"
        )
        image["contract"] = "classic"
        image["descriptor_digest"] = None
    elif mutation == "image_binding":
        started = next(
            event
            for event in receipt["resources"]
            if event["event"] == "container_start_observed"
        )
        started["image"] = pins["targets"][target]["config_digest"]
    elif mutation == "cleanup_journal":
        receipt["resources"] = []
    elif mutation == "network":
        next(
            event
            for event in receipt["resources"]
            if event["event"] == "network_observed"
        )["observation"]["internal"] = True
    elif mutation == "ports":
        next(
            event
            for event in receipt["resources"]
            if event["event"] == "container_start_observed"
        )["ports"] = {}
    elif mutation == "recovery":
        receipt["cases"][4]["session_after"] = 42
    elif mutation == "privileges":
        receipt["cases"][5]["privilege_observations"][0]["rows"] = []
    else:
        receipt["unexpected"] = True
    with pytest.raises(ValueError, match="invalid target receipt") as error:
        facility.verify_receipt(
            receipt, target, pins, pins_digest, expected, "1" * 40, "synthetic", 1
        )
    if mutation == "computed_order":
        assert str(error.value.__cause__) == "result boundary ordered row mismatch"
    elif mutation in ("psycopg", "psycopg-binary"):
        assert str(error.value.__cause__) == "wrong actual driver/library identity"


@pytest.mark.parametrize("status", ["failure", "cancelled", "skipped", "", None])
@pytest.mark.parametrize("job", ["compiler_status", "target_status"])
def test_aggregate_rejects_unsuccessful_required_jobs(
    tmp_path: Path, status: Any, job: str
) -> None:
    pins, pins_digest = facility.load_pins(facility.PINS)
    args = argparse.Namespace(
        target=None,
        compiler_status="success",
        target_status="success",
        evidence_dir=tmp_path,
    )
    setattr(args, job, status)
    with pytest.raises(ValueError, match="required job"):
        facility.verify_directory(args, pins, pins_digest)


def test_pins_and_raw_receipts_are_strict_data(tmp_path: Path) -> None:
    pins, _ = facility.load_pins(facility.PINS)
    assert set(pins["targets"]) == {"postgres", "mysql"}
    other = tmp_path / "pins.json"
    other.write_bytes(facility.PINS.read_bytes())
    with pytest.raises(ValueError, match="checked-in"):
        facility.load_pins(other)
    other.write_text('{"a":1,"a":2}')
    with pytest.raises(ValueError, match="duplicate"):
        facility.read_json(other)
    other.write_text('{"number":NaN}')
    with pytest.raises(ValueError, match="invalid JSON"):
        facility.read_json(other)


def test_receipt_reader_rejects_replacement_at_open(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    path = tmp_path / "receipt.json"
    path.write_text('{"old":1}')
    replacement = tmp_path / "replacement.json"
    replacement.write_text('{"new":2}')
    original = facility.os.open

    def replace_before_open(name: Any, flags: int) -> int:
        replacement.replace(path)
        return original(name, flags)

    monkeypatch.setattr(facility.os, "open", replace_before_open)
    with pytest.raises(ValueError, match="replaced"):
        facility.read_json(path)


def test_aggregate_cli_requires_observed_prerequisites(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    assert (
        facility.main(
            [
                "verify-receipts",
                "--pins",
                str(facility.PINS),
                "--evidence-dir",
                str(tmp_path),
                "--expected-commit",
                "1" * 40,
                "--run-id",
                "synthetic",
                "--run-attempt",
                "1",
            ]
        )
        == 1
    )
    assert "required job" in capsys.readouterr().err


@pytest.mark.parametrize(
    "corruption", ["cipher", "version", "ca", "session", "settings"]
)
def test_mysql_transport_and_diagnostic_control_corruption_rejected(
    valid_receipts: Any, corruption: str
) -> None:
    pins, pins_digest, expected, receipts = valid_receipts
    receipt = deepcopy(receipts["mysql"])
    transport = receipt["environment"]["transport"]
    if corruption in {"cipher", "version"}:
        transport["sessions"][1]["observation"]["rows"][int(corruption == "version")][
            1
        ]["value"] = ""
    elif corruption == "ca":
        transport["ca"]["container_id"] = "f" * 64
    elif corruption == "session":
        transport["sessions"][1]["session_id"] = 42
    else:
        receipt["cases"][3]["settings"] = []
    with pytest.raises(ValueError, match="invalid target receipt"):
        facility.verify_receipt(
            receipt, "mysql", pins, pins_digest, expected, "1" * 40, "synthetic", 1
        )


def test_directory_and_native_upload_boundary(
    valid_receipts: Any, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    pins, pins_digest, expected, receipts = valid_receipts
    monkeypatch.setattr(facility, "inputs", lambda: expected)
    args = argparse.Namespace(
        target=None,
        compiler_status="success",
        target_status="success",
        evidence_dir=tmp_path,
        expected_commit="1" * 40,
        run_id="synthetic",
        run_attempt=1,
    )
    for target, receipt in receipts.items():
        (tmp_path / f"phase66-{target}-synthetic-1.json").write_bytes(
            facility.canonical(receipt)
        )
    facility.verify_directory(args, pins, pins_digest)
    mysql = tmp_path / "phase66-mysql-synthetic-1.json"
    duplicate = tmp_path / "duplicate"
    duplicate.mkdir()
    extra = duplicate / mysql.name
    extra.write_bytes(mysql.read_bytes())
    with pytest.raises(ValueError, match="duplicated"):
        facility.verify_directory(args, pins, pins_digest)
    extra.unlink()
    mysql.unlink()
    with pytest.raises(ValueError, match="missing"):
        facility.verify_directory(args, pins, pins_digest)
    args.target = "postgres"
    args.compiler_status = args.target_status = None
    args.artifact_id = "123"
    args.artifact_digest = facility.digest(
        (tmp_path / "phase66-postgres-synthetic-1.json").read_bytes()
    )
    facility.verify_directory(args, pins, pins_digest)
    args.artifact_digest = "0" * 64
    with pytest.raises(ValueError, match="digest mismatch"):
        facility.verify_directory(args, pins, pins_digest)


def test_helpers_stay_test_only_and_do_not_extend_product_or_history() -> None:
    for path in facility.HELPERS:
        facts = REPOSITORY_FACTS.python(path)
        assert not any(
            module.startswith("pietto._project") for module in facts.imported_modules
        )
    assert cases.SLICE2_CASE_IDS == (
        "A_legacy",
        "B_result",
        "C_parameters",
        "D_diagnostics",
        "E_recovery",
        "F_privilege_cleanup",
    )
    assert resources.ENDPOINT == "unix:///var/run/docker.sock"
    assert resources.STARTUP_SECONDS == 120 and resources.MAX_CONNECT_ATTEMPTS == 3
    assert len(resources.CONNECT_CHECKPOINTS) == 2
    assert (
        resources.QUERY_SECONDS,
        resources.READ_SECONDS,
        resources.CLEANUP_SECONDS,
    ) == (10, 20, 30)


def test_ci_uses_strict_raw_same_run_receipt_transport() -> None:
    workflow = (facility.ROOT / ".github/workflows/ci.yml").read_text()
    # Coverage artifacts have separate owners; retain the exact native transport.
    target = workflow.split("  target_conformance:\n", 1)[1].split(
        "  target_conformance_aggregate:\n", 1
    )[0]
    aggregate = workflow.split("  target_conformance_aggregate:\n", 1)[1]
    # This run's two receipts and the native wheel the receipt environment installs.
    assert aggregate.count("digest-mismatch: error") == 3
    assert target.count("archive: false") == 1
    assert (
        "path: ${{ runner.temp }}/phase66-target/${{ matrix.target }}/phase66-${{ matrix.target }}-${{ github.run_id }}-${{ github.run_attempt }}.json"
        in workflow
    )
    assert (
        "actions/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9" in workflow
    )
    assert (
        "actions/download-artifact@9000827ccba6bdab643e8b6fd33ac0654aef8333" in workflow
    )
    assert "    outputs:" not in workflow
    for target in cases.TARGETS:
        assert (
            f"name: phase66-{target}-${{{{ github.run_id }}}}-${{{{ github.run_attempt }}}}.json"
            in workflow
        )
    assert (
        '--compiler-status "$COMPILER_STATUS" --target-status "$TARGET_STATUS"'
        in workflow
    )
    assert (
        '--artifact-digest "$ARTIFACT_DIGEST" --artifact-id "$ARTIFACT_ID"' in workflow
    )


def test_test_dependency_group_preserves_runtime_metadata() -> None:
    import tomllib

    project = tomllib.loads((facility.ROOT / "pyproject.toml").read_text())
    assert project["project"]["dependencies"] == []
    assert project["dependency-groups"]["target-conformance"] == [
        "psycopg[binary]==3.3.11",
        "mysql-connector-python==26.10.0",
    ]
    assert (
        project["dependency-groups"]["dev"].count(
            {"include-group": "target-conformance"}
        )
        == 1
    )


def test_database_environment_is_not_ambient(monkeypatch: pytest.MonkeyPatch) -> None:
    for key in (
        "PGHOST",
        "PGSERVICE",
        "PGPASSFILE",
        "PGOPTIONS",
        "DATABASE_URL",
        "MYSQL_PWD",
        "MYSQL_HOME",
        "DOCKER_CONTEXT",
        "DOCKER_HOST",
        "SSLKEYLOGFILE",
        "OPENSSL_CONF",
        "OPENSSL_MODULES",
    ):
        monkeypatch.setenv(key, "unrelated")
    environment = resources.clean_environment()
    assert not any(key.startswith("PG") for key in environment)
    assert (
        not {"DATABASE_URL", "MYSQL_PWD", "MYSQL_HOME", "DOCKER_CONTEXT", "DOCKER_HOST"}
        & environment.keys()
    )
    assert environment["PSYCOPG_IMPL"] == "binary"
    assert not {"SSLKEYLOGFILE", "OPENSSL_CONF", "OPENSSL_MODULES"} & environment.keys()


@pytest.mark.parametrize(
    "bad",
    [
        None,
        [],
        [{"HostIp": "0.0.0.0", "HostPort": "12345"}],
        [{"HostIp": "127.0.0.1", "HostPort": ""}],
        [{"HostIp": "127.0.0.1", "HostPort": "65536"}],
        [{"HostIp": "127.0.0.1", "HostPort": "12345"}] * 2,
    ],
)
def test_actual_port_binding_is_required_and_exclusive(bad: Any) -> None:
    good = {"HostIp": "127.0.0.1", "HostPort": "12345"}
    assert (
        resources.loopback_port({"3306/tcp": [good], "33060/tcp": None}, "3306")
        == 12345
    )
    with pytest.raises(ValueError, match="port binding"):
        resources.loopback_port({"3306/tcp": bad}, "3306")
    with pytest.raises(ValueError, match="port binding"):
        resources.loopback_port({"3306/tcp": [good], "33060/tcp": [good]}, "3306")


def test_mysql_connection_keeps_ca_verification_and_explicit_modern_tls(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    import mysql.connector
    import time

    arguments: dict[str, Any] = {}
    sentinel = mysql.connector.MySQLConnection()

    def connect(**kwargs: Any) -> object:
        arguments.update(kwargs)
        return sentinel

    monkeypatch.setattr(mysql.connector, "connect", connect)
    pins, _ = facility.load_pins(facility.PINS)
    resource = resources.Resources("mysql", pins["targets"]["mysql"], tmp_path)
    resource.startup_started = time.monotonic()
    monkeypatch.setenv("SSLKEYLOGFILE", str(tmp_path / "unrelated-keys"))
    assert resource.connect(query=False) is sentinel
    assert arguments["ssl_ca"] == str(resource.ca_path)
    assert arguments["ssl_verify_cert"] is True
    assert arguments["ssl_verify_identity"] is False
    assert arguments["tls_versions"] == ["TLSv1.2", "TLSv1.3"]
    assert arguments["use_pure"] is True
    assert "SSLKEYLOGFILE" not in resources.os.environ
    message = "native SSL failure " + resource._passwords[0]
    resource.event(
        "connect_failed", failure={"message": resource.without_secrets(message)}
    )
    assert resource.events[-1]["failure"]["message"] == "native SSL failure [REDACTED]"


@pytest.mark.parametrize(
    "mutation",
    (
        "emission_origin",
        "missing_extension_origin",
        "foreign_extension",
        "source_hash",
        "contract_hash",
        "probe_hash",
        "public_sha",
        "public_sql",
        "public_range",
        "case_record_swap",
        "negative_submission",
        "missing_new_case",
        "missing_variant",
        "wrong_rejection_path",
        "console_origin",
        "console_public",
        "console_exit_code",
        "console_stdout_file",
        "console_witness_missing",
        "console_negative_submission",
    ),
)
@pytest.mark.parametrize("target", cases.TARGETS)
def test_new_installed_public_chain_corruptions_are_rejected(
    valid_receipts, mutation, target
):
    pins, pins_digest, expected, receipts = valid_receipts
    receipt = deepcopy(receipts[target])
    emission = receipt["generation"]["emission"]
    record = emission["records"][0]
    if mutation == "emission_origin":
        emission["origins"]["pietto.compiler"]["member"] = "checkout/compiler.py"
    elif mutation == "missing_extension_origin":
        # The generation child must have loaded the wheel's extension (R-L5-6);
        # a receipt without that origin is incomplete.
        del emission["origins"]["pietto._native"]
    elif mutation == "foreign_extension":
        emission["origins"]["pietto._native"]["sha256"] = "f" * 64
    elif mutation == "source_hash":
        record["source_sha256"] = "0" * 64
    elif mutation == "contract_hash":
        record["contract_sha256"] = "0" * 64
    elif mutation == "probe_hash":
        emission["probe_sha256"] = "0" * 64
    elif mutation == "public_sha":
        record["public_sha256"] = "0" * 64
    elif mutation in {"public_sql", "public_range", "wrong_rejection_path"}:
        if mutation == "wrong_rejection_path":
            record = next(
                r for r in emission["records"] if r["id"] == "K_emission_rejected"
            )
        document = json.loads(record["public"])
        if mutation == "public_sql":
            document["sql"] = document["sql"].replace("SELECT", "DELETE", 1)
        elif mutation == "public_range":
            document["ranges"][-1]["end"] -= 1
        else:
            document["cli_errors"][0]["path"] = "different/selector"
        record["public"] = facility.emission.encoded(document).decode()
        record["public_sha256"] = facility.digest(record["public"].encode())
        for case in receipt["cases"]:
            if case["id"] == record["id"]:
                for variant in case["variants"]:
                    if variant["variant"] == record["variant"]:
                        variant["public_sha256"] = record["public_sha256"]
    elif mutation == "case_record_swap":
        receipt["cases"][6]["variants"][0]["public_sha256"] = emission["records"][1][
            "public_sha256"
        ]
    elif mutation == "negative_submission":
        receipt["cases"][10]["variants"][0]["submission_after"] += 1
    elif mutation == "missing_new_case":
        receipt["cases"].pop()
    elif mutation == "missing_variant":
        emission["records"].pop()
    # Slice13: the installed-console chain is verified with the same strictness.
    console = receipt["generation"]["console"]
    if mutation == "console_origin":
        console["origins"]["pietto.cli"]["member"] = "checkout/cli.py"
    elif mutation == "console_public":
        # A real API artifact, but not the one produced from the same input.
        console["records"][0]["public_sha256"] = emission["records"][1]["public_sha256"]
    elif mutation == "console_exit_code":
        console["records"][0]["exit_code"] = 1
    elif mutation == "console_stdout_file":
        console["records"][1]["stdout_sha256"] = console["records"][0]["stdout_sha256"]
    elif mutation == "console_witness_missing":
        console["records"].pop()
    elif mutation == "console_negative_submission":
        case = next(c for c in receipt["cases"] if c["id"] == "CLI_console_emission")
        case["witnesses"][-1]["submission_after"] += 1
    with pytest.raises(ValueError):
        facility.verify_receipt(
            receipt, target, pins, pins_digest, expected, "1" * 40, "synthetic", 1
        )


@pytest.mark.parametrize(
    "mutation,reason",
    (
        ("v2_receipt", "stale or malformed receipt identity"),
        ("v2_label", "stale or malformed receipt identity"),
        ("stray_public", "emission transfer fields"),
        ("variant_digest", "public artifact transfer substitution"),
        ("missing_record", "emission variant denominator mismatch"),
    ),
)
@pytest.mark.parametrize("target", cases.TARGETS)
def test_v3_variants_bind_the_one_generation_document(
    valid_receipts: Any, target: str, mutation: str, reason: str
) -> None:
    pins, pins_digest, expected, receipts = valid_receipts
    receipt = deepcopy(receipts[target])
    records = receipt["generation"]["emission"]["records"]
    by_input = {(r["id"], r["variant"]): r for r in records}
    variant = next(c for c in receipt["cases"] if c["id"] == records[0]["id"])[
        "variants"
    ][0]
    if mutation == "v2_receipt":
        # The v2 layout: every variant also carried its document's bytes.
        receipt["format"] = "pietto.target-conformance-receipt.v2"
        for case in receipt["cases"]:
            for item in case.get("variants", ()):
                item["public"] = by_input[case["id"], item["variant"]]["public"]
    elif mutation == "v2_label":
        receipt["format"] = "pietto.target-conformance-receipt.v2"
    elif mutation == "stray_public":
        variant["public"] = records[0]["public"]
    elif mutation == "variant_digest":
        # A real document digest, but another variant's.
        variant["public_sha256"] = records[1]["public_sha256"]
    else:
        records.pop(0)
    with pytest.raises(ValueError, match="invalid target receipt") as error:
        facility.verify_receipt(
            receipt, target, pins, pins_digest, expected, "1" * 40, "synthetic", 1
        )
    assert str(error.value.__cause__) == reason


def test_emission_case_needs_exactly_one_generation_record(
    valid_receipts: Any,
) -> None:
    receipt = valid_receipts[3]["postgres"]
    records = receipt["generation"]["emission"]["records"]
    case = next(c for c in receipt["cases"] if c["id"] == records[0]["id"])
    cases.check_case(case, "postgres", receipt["generation"])
    for damaged in (records[1:], [records[0], *records]):
        with pytest.raises(ValueError, match="record missing or duplicated"):
            cases.check_case(case, "postgres", {"emission": {"records": damaged}})
    with pytest.raises(ValueError, match="case denominator"):
        cases.check_case(case, "postgres", None)


def server_error_observation(*, privilege: bool, native: bool = True) -> dict[str, Any]:
    """Data-only: the exact layers observed against the pinned MySQL 8.4.13."""
    from _pietto_mysql_native_prepared import API

    at_prepare = native and not privilege
    return {
        "api": API if native else "mysql.connector.cursor.MySQLCursorPrepared",
        "status": "failed",
        "execute": "not_started" if at_prepare else "failed",
        "close": "success",
        "diagnostics": {
            "protocol": "mysql_warnings",
            "total": 1,
            "details": [
                {"severity": "Error", "vendor_code": 1044 if privilege else 1054}
            ],
            "complete": True,
        },
        "failures": [
            {
                "stage": "prepare" if at_prepare else "execute",
                "sqlstate": "42000" if privilege else "42S22",
                "vendor_code": 1044 if privilege else 1054,
            }
        ],
    }


def test_native_server_errors_keep_their_own_reported_layer() -> None:
    # MySQL resolves a missing column while preparing, but checks the CREATE
    # DATABASE privilege only at execution; one uniform layer would be wrong.
    cases.check_server_error(server_error_observation(privilege=False), "mysql")
    cases.check_server_error(
        server_error_observation(privilege=True), "mysql", privilege=True
    )
    swapped = server_error_observation(privilege=True)
    swapped["execute"] = "not_started"
    swapped["failures"][0]["stage"] = "prepare"
    with pytest.raises(ValueError, match="wrong failure layer"):
        cases.check_server_error(swapped, "mysql", privilege=True)
    moved = server_error_observation(privilege=False)
    moved["execute"] = "failed"
    moved["failures"][0]["stage"] = "execute"
    with pytest.raises(ValueError, match="wrong failure layer"):
        cases.check_server_error(moved, "mysql")
    # An ordinary cursor has no prepare step, and PostgreSQL never goes native.
    cases.check_server_error(
        server_error_observation(privilege=False, native=False), "mysql"
    )
    postgres = server_error_observation(privilege=False, native=False)
    postgres["api"] = "psycopg.RawCursor"
    postgres["failures"][0]["sqlstate"] = "22012"
    with pytest.raises(ValueError, match="wrong failure layer"):
        cases.check_server_error(dict(postgres, execute="not_started"), "postgres")
    cases.check_server_error(postgres, "postgres")


# The exact result column that MySQL 8.4.12 and 8.4.13 report for empty_text in
# every R_fixed_direct variant, PRESERVE and BIND alike, recorded in
# claude-mysql-focused-6. Written out here so the observed side of these
# regressions never comes from the oracle under test.
OBSERVED_EMPTY_TEXT = ["empty_text", 253, None, None, None, None, 1, 128, 309]
EMPTY_TEXT = cases.emission.FIXED_LABELS.index("empty_text")


def fixed_case(receipt: dict[str, Any], case_id: str = "R_fixed_direct") -> Any:
    return next(case for case in receipt["cases"] if case["id"] == case_id)


def substitute_result_column(record: Any, position: int, column: list[Any]) -> int:
    """Replace one result column everywhere this observation records it."""
    replaced = 0

    def walk(node: Any) -> None:
        nonlocal replaced
        if type(node) is list:
            if (
                len(node) > position
                and type(node[position]) is list
                and node[position][:1] == column[:1]
            ):
                node[position] = list(column)
                replaced += 1
                return
            for child in node:
                walk(child)
        elif type(node) is dict:
            for child in node.values():
                walk(child)

    walk(record)
    if not replaced:
        raise AssertionError("no recorded result column matched")
    return replaced


def replace_everywhere(record: Any, column: list[Any], replacement: list[Any]) -> int:
    """Replace one recorded result column by value, wherever the receipt holds it."""
    replaced = 0

    def walk(node: Any) -> None:
        nonlocal replaced
        if type(node) is list:
            for index, child in enumerate(node):
                if child == column:
                    node[index] = list(replacement)
                    replaced += 1
                else:
                    walk(child)
        elif type(node) is dict:
            for child in node.values():
                walk(child)

    walk(record)
    if not replaced:
        raise AssertionError("no recorded result column matched")
    return replaced


def observed_mysql_receipt(receipts: Any, case_id: str = "R_fixed_direct") -> Any:
    receipt = deepcopy(receipts["mysql"])
    for record in fixed_case(receipt, case_id)["observations"]:
        substitute_result_column(record, EMPTY_TEXT, OBSERVED_EMPTY_TEXT)
    return receipt


def accept_receipt(receipt: Any, valid: Any, target: str = "mysql") -> None:
    pins, pins_digest, expected, _ = valid
    facility.verify_receipt(
        receipt, target, pins, pins_digest, expected, "1" * 40, "synthetic", 1
    )


def reject_receipt(receipt: Any, valid: Any, target: str = "mysql") -> None:
    with pytest.raises(ValueError, match="invalid target receipt"):
        accept_receipt(receipt, valid, target)


def test_empty_text_anchor_requires_the_observed_var_string_type(
    valid_receipts: Any,
) -> None:
    accept_receipt(observed_mysql_receipt(valid_receipts[3]), valid_receipts)
    # The oracle states 253 explicitly; it is not optional and not a set.
    assert cases.fixed_metadata("mysql", named=False)[EMPTY_TEXT] == 253
    assert cases.fixed_metadata("postgres", named=False)[EMPTY_TEXT] == 25
    variants = [
        v["variant"] for v in fixed_case(valid_receipts[3]["mysql"])["variants"]
    ]
    preserve = [i for i, v in enumerate(variants) if not v.endswith("bind")]
    bind = [i for i, v in enumerate(variants) if v.endswith("bind")]
    assert len(preserve) == 3 and len(bind) == 3
    for code in (254, 252, 15, 8):
        for selected in (preserve, bind, range(len(variants))):
            receipt = observed_mysql_receipt(valid_receipts[3])
            observations = fixed_case(receipt)["observations"]
            for index in selected:
                substitute_result_column(
                    observations[index],
                    EMPTY_TEXT,
                    [OBSERVED_EMPTY_TEXT[0], code, *OBSERVED_EMPTY_TEXT[2:]],
                )
            reject_receipt(receipt, valid_receipts)


def test_receipt_verification_validates_each_distinct_public_artifact_once(
    valid_receipts: Any, monkeypatch: pytest.MonkeyPatch
) -> None:
    validated: list[bytes] = []
    validate = emission_public._validated_public

    def counted(data: bytes) -> dict[str, Any]:
        validated.append(data)
        return validate(data)

    monkeypatch.setattr(emission_public, "_validated_public", counted)
    # Outside the module's memo (_validated_once), so every validation counts.
    monkeypatch.setattr(emission_public, "_VALIDATED_PUBLIC", None)
    pins, pins_digest, expected, receipts = valid_receipts
    receipt = deepcopy(receipts["mysql"])
    facility._verify_receipt(
        receipt, "mysql", pins, pins_digest, expected, "1" * 40, "synthetic", 1
    )
    unmemoized = set(validated)
    validated.clear()
    accept_receipt(receipt, valid_receipts)
    # Each distinct artifact is validated exactly once, and the memo skips none.
    assert len(validated) == len(set(validated))
    assert (
        set(validated)
        == unmemoized
        >= {
            record["public"].encode("utf-8")
            for record in receipt["generation"]["emission"]["records"]
        }
    )
    with emission_public.public_validation_memo():
        first = emission_public.decode_public(validated[0])
        second = emission_public.decode_public(validated[0])
    assert first == second and first is not second
    assert emission_public._VALIDATED_PUBLIC is None


@pytest.mark.parametrize(
    "change",
    (
        "other_column_type",
        "label",
        "collation",
        "arity",
        "position_swap",
        "value_kind",
        "null_value",
        "multiplicity",
        "parameters",
        "empty_result_metadata",
        "named_case_type",
    ),
)
def test_fixed_value_receipt_keeps_every_other_expectation(
    valid_receipts: Any, change: str
) -> None:
    receipt = observed_mysql_receipt(valid_receipts[3])
    case = fixed_case(receipt)
    first = case["observations"][0]
    if change == "other_column_type":
        substitute_result_column(
            first, 16, ["trailing_text", 254, None, None, None, None, 1, 128, 309]
        )
    elif change == "label":
        replace_everywhere(
            first, OBSERVED_EMPTY_TEXT, ["renamed", *OBSERVED_EMPTY_TEXT[1:]]
        )
    elif change == "collation":
        replace_everywhere(first, OBSERVED_EMPTY_TEXT, [*OBSERVED_EMPTY_TEXT[:8], 255])
    elif change == "arity":
        first["metadata"].pop()
    elif change == "position_swap":
        # Move the Text anchor onto the leading Int column's position.
        other = list(first["metadata"][0])
        sentinel = ["__swapped__", *OBSERVED_EMPTY_TEXT[1:]]
        replace_everywhere(first, OBSERVED_EMPTY_TEXT, sentinel)
        replace_everywhere(first, other, OBSERVED_EMPTY_TEXT)
        replace_everywhere(first, sentinel, other)
    elif change == "value_kind":
        first["rows"][0][EMPTY_TEXT] = {
            "kind": "bytes",
            "value": "",
        }
    elif change == "null_value":
        first["rows"][0][EMPTY_TEXT] = {"kind": "null"}
    elif change == "multiplicity":
        first["rows"].pop()
    elif change == "parameters":
        bound = case["observations"][1]
        bound["parameters"] = bound["parameters"][:-1]
    elif change == "empty_result_metadata":
        empty = case["observations"][4]
        assert empty["rows"] == []
        empty["metadata"] = None
    else:
        named = fixed_case(receipt, "S_fixed_named")["observations"][0]
        named["metadata"][-1][1] = 254
    reject_receipt(receipt, valid_receipts)


@pytest.mark.parametrize("law", ("F4", "F5", "F9"))
@pytest.mark.parametrize("target", cases.TARGETS)
def test_metamorphic_laws_catch_an_oracle_that_agrees_with_a_wrong_result(
    valid_receipts: Any, monkeypatch: pytest.MonkeyPatch, target: str, law: str
) -> None:
    """Slice15: the observation and its own case oracle drift together."""
    pins, pins_digest, expected, receipts = valid_receipts
    receipt = deepcopy(receipts[target])
    one, zero = [[{"kind": "int", "value": "11"}]], [[{"kind": "int", "value": "0"}]]
    window = cases.window_key("A_window_named", "shared")
    named = cases.WINDOW_EXPECTATIONS[window][:-1]
    case_id, variant, wrong = {
        "F4": ("M_metamorphic_composition", "union_filter_operands", one),
        "F5": ("W_join_shapes", "anti", zero),
        "F9": ("A_window_named", "shared", named),
    }[law]
    if law == "F4":
        metamorphic = cases.metamorphic_expectation
        monkeypatch.setattr(
            cases,
            "metamorphic_expectation",
            lambda t, v: (
                (wrong, *metamorphic(t, v)[1:]) if v == variant else metamorphic(t, v)
            ),
        )
    elif law == "F5":
        join_rows = cases.join_rows
        monkeypatch.setattr(
            cases,
            "join_rows",
            lambda v, t="postgres": wrong if v == variant else join_rows(v, t),
        )
    else:
        monkeypatch.setitem(cases.WINDOW_EXPECTATIONS, window, named)
    # A MySQL observation also replays its native wire rows; that transport check
    # is orthogonal to this control, which drifts only the decoded result.
    monkeypatch.setattr(cases, "verify_native", lambda observation: None)
    case = next(c for c in receipt["cases"] if c["id"] == case_id)
    verified = [
        v["variant"]
        for v in case["variants"]
        if v["submission_after"] != v["submission_before"]
    ]
    case["observations"][verified.index(variant)]["rows"] = deepcopy(wrong)
    cases.check_case(case, target, receipt["generation"])
    with pytest.raises(ValueError, match="metamorphic relation violated: " + law):
        cases.check_relations(receipt["cases"])
    with pytest.raises(ValueError, match="invalid target receipt"):
        facility.verify_receipt(
            receipt, target, pins, pins_digest, expected, "1" * 40, "synthetic", 1
        )


def test_the_series_case_is_submitted_and_checked_against_its_own_oracle(
    valid_receipts: Any,
) -> None:
    """Phase70 S15: PostgreSQL submits both series variants and checks each one
    against the hand oracle; MySQL blocks both before any submission."""
    receipts = valid_receipts[3]
    for target in cases.TARGETS:
        status = "VERIFIED" if target == "postgres" else "BLOCKED"
        # Receipt v3: each public document stays once, in its generation record.
        public = {
            r["variant"]: json.loads(r["public"])
            for r in receipts[target]["generation"]["emission"]["records"]
            if r["id"] == "Q_table_function_series"
        }
        variants = fixed_case(receipts[target], "Q_table_function_series")["variants"]
        assert [
            (
                v["variant"],
                public[v["variant"]]["status"],
                v["submission_after"] - v["submission_before"],
            )
            for v in variants
        ] == [
            ("ascending", status, int(status == "VERIFIED")),
            ("joined", status, int(status == "VERIFIED")),
        ]
    receipt = deepcopy(receipts["postgres"])
    case = fixed_case(receipt, "Q_table_function_series")
    # A valid-looking substitute: the series 1, 2, 4 instead of 1, 2, 3.
    assert case["observations"][0]["rows"][-1] == [{"kind": "int", "value": "3"}]
    case["observations"][0]["rows"][-1] = [{"kind": "int", "value": "4"}]
    with pytest.raises(ValueError, match="series BAG or metadata mismatch"):
        cases.check_case(case, "postgres", receipt["generation"])
    reject_receipt(receipt, valid_receipts, "postgres")


# -- Phase71 S08 AC-F7: L_relation_collect and the receipt v3 'array' cell ----


@pytest.fixture(scope="module")
def collect_documents(
    tmp_path_factory: pytest.TempPathFactory,
) -> dict[str, dict[str, Any]]:
    probe = facility.emission
    documents = {}
    for variant in probe.COLLECT_VARIANTS:
        item = probe.fixture("postgres", "L_relation_collect", variant)
        _, public = probe.compile_case(
            tmp_path_factory.mktemp("collect"),
            item["source"],
            item["contract"],
            item["policy"],
        )
        documents[variant] = emission_public.decode_public(public)
    return documents


def _collect_observation(document, variant, rows=None):
    """A synthetic PostgreSQL submission of one variant: the oracle's own
    example realization unless ``rows`` replaces it."""
    segments, layout, types = cases.collect_expectation(variant)
    if rows is None:
        rows = cases.collect_cells(nested.example(segments), layout)
    value = _observation(
        "postgres", document["sql"], rows, _collect_labels(layout), types
    )
    value["prepared"] = True
    return value


def _cells(*values):
    return [observation.scalar(value) for value in values]


def _group(*values):
    """One nested group's count and single array (or NULL when empty)."""
    return [
        observation.scalar(len(values)),
        observation.scalar(list(values)) if values else {"kind": "null"},
    ]


def _damage_captured_empty(rows):
    rows[2][1:] = _group(None)  # `[]` read as one all-NULL child


def _damage_captured_null_child(rows):
    rows[3][1:] = _group()  # `[{v: None}]` read as `[]`


def _damage_captured_parent(rows):
    del rows[2]  # a CROSS JOIN LATERAL drops the parent without children


def _damage_captured_empty_array(rows):
    rows[2][2] = {"kind": "array", "items": []}  # COALESCE-like empty array


def _damage_captured_count(rows):
    rows[4][1] = observation.scalar(2)


def _damage_siblings_product(rows):
    # Joining the siblings before collecting: 3 x 2 rows in each array.
    rows[4][1:] = [
        *_group(13, 13, 14, 14, 15, 15),
        *_group(50, 51, 50, 51, 50, 51),
    ]


def _damage_ties_outside(rows):
    rows[0][2]["items"][2] = observation.scalar(15)
    rows[0][3]["items"][2] = observation.scalar(3)


def _damage_ties_order(rows):
    for array in rows[0][2:]:
        array["items"][0], array["items"][2] = array["items"][2], array["items"][0]


def _damage_closed_duplicate(rows):
    rows[0][1:] = _group(5, 6, 7, 8, 9, None)


def _damage_grouped_alignment(rows):
    rows[0][2]["items"].reverse()


def _damage_text_null_string(rows):
    rows[3][2]["items"][0] = {"kind": "null"}


def _damage_text_empty_string(rows):
    rows[0][2]["items"][1] = {"kind": "null"}


def _damage_decimal_scale(rows):
    rows[0][2]["items"][0] = {"kind": "decimal", "value": "1.1"}


def _damage_hidden_nulls_first(rows):
    rows[0][1:3] = _group(11, 12, 16)


def _damage_parent_limit(rows):
    rows[1][0] = observation.scalar(1)
    rows[1][1:] = _group(7, 7)


def _damage_distinct_duplicate(rows):
    rows[0][1:] = _group(None, 9, 8, 7, 7, 6, 5)


def _damage_topk_extra(rows):
    rows[4][1:] = _group(9, 8, 5)


COLLECT_DAMAGES = {
    "captured_empty_as_null_child": ("captured", _damage_captured_empty),
    "captured_null_child_as_empty": ("captured", _damage_captured_null_child),
    "captured_parent_dropped": ("captured", _damage_captured_parent),
    "captured_empty_array_not_null": ("captured", _damage_captured_empty_array),
    "captured_count_not_aligned": ("captured", _damage_captured_count),
    "siblings_joined_before_collecting": ("siblings", _damage_siblings_product),
    "ties_member_outside_boundary": ("ties", _damage_ties_outside),
    "ties_keys_not_monotone": ("ties", _damage_ties_order),
    "closed_duplicate_lost": ("closed", _damage_closed_duplicate),
    "grouped_arrays_misaligned": ("grouped_let", _damage_grouped_alignment),
    "text_null_string_as_null": ("text_quoting", _damage_text_null_string),
    "text_empty_string_as_null": ("text_quoting", _damage_text_empty_string),
    "decimal_scale_lost": ("decimal_child", _damage_decimal_scale),
    "hidden_key_nulls_first": ("hidden_nullable_key", _damage_hidden_nulls_first),
    "parent_limit_wrong_parent": ("parent_order_limit", _damage_parent_limit),
    "distinct_duplicate_kept": ("distinct_let", _damage_distinct_duplicate),
    "topk_limit_ignored": ("topk", _damage_topk_extra),
}


def test_each_collect_variant_passes_its_own_independent_oracle(
    collect_documents: dict[str, dict[str, Any]],
) -> None:
    assert tuple(collect_documents) == facility.emission.COLLECT_VARIANTS
    for variant, document in collect_documents.items():
        cases.check_collect_case(
            _collect_observation(document, variant), document, variant
        )


@pytest.mark.parametrize("name", sorted(COLLECT_DAMAGES))
def test_the_collect_oracle_refuses_a_wrong_result(
    collect_documents: dict[str, dict[str, Any]], name: str
) -> None:
    variant, damage = COLLECT_DAMAGES[name]
    document = collect_documents[variant]
    good = _collect_observation(document, variant)
    rows = deepcopy(good["rows"])
    damage(rows)
    assert rows != good["rows"]
    with pytest.raises(ValueError):
        cases.check_collect_case(
            _collect_observation(document, variant, rows), document, variant
        )


@pytest.mark.parametrize(
    ("variant", "column", "oid"),
    (
        ("int4_child", 3, 1016),
        ("decimal_child", 3, 1016),
        ("text_quoting", 3, 25),
        ("closed", 2, 1016),
    ),
)
def test_the_collect_oracle_refuses_a_wrong_physical_or_label_metadata(
    collect_documents: dict[str, dict[str, Any]], variant: str, column: int, oid: int
) -> None:
    document = collect_documents[variant]
    value = _collect_observation(document, variant)
    value["metadata"][column - 1][1] = oid
    with pytest.raises(ValueError, match="physical metadata"):
        cases.check_collect_case(value, document, variant)
    value = _collect_observation(document, variant)
    value["metadata"][-1][0] = "renamed"
    with pytest.raises(ValueError, match="physical metadata"):
        cases.check_collect_case(value, document, variant)


def test_each_parent_of_a_closed_let_holds_the_one_boundary_member(
    collect_documents: dict[str, dict[str, Any]],
) -> None:
    # F-4: a closed let is not promised one evaluation. Its order ends in `id`,
    # so each evaluation keeps the same member at the LIMIT.
    document = collect_documents["ties"]
    value = _collect_observation(document, "ties")
    members = [[cell["value"] for cell in row[2]["items"]] for row in value["rows"]]
    assert members == [["12", "16", "10"]] * 5
    cases.check_collect_case(value, document, "ties")
    value["rows"][1][2]["items"][2] = {"kind": "int", "value": "13"}
    with pytest.raises(ValueError, match="collect rows mismatch"):
        cases.check_collect_case(value, document, "ties")


def test_the_collect_oracle_is_stated_from_the_authored_rows() -> None:
    # Hand-stated values of the authored rows, independent of the oracle's
    # code and of any SQL: the captured parents' bags, `[]` beside one child
    # whose field is None, and sibling reads of 3 and 2 rows, not 6.
    def example(variant):
        segments, layout, _ = cases.collect_expectation(variant)
        return [
            {label: row[label] for label, _ in layout}
            for row in nested.example(segments)
        ]

    assert [
        (row["id"], [child["v"] for child in row["kids"]])
        for row in example("captured")
    ] == [(1, [7, 7]), (1, [7, 7]), (2, []), (3, [None]), (4, [9, 8, 5])]
    assert [
        (row["id"], len(row["items"]), len(row["paid"])) for row in example("siblings")
    ] == [(1, 2, 1), (1, 2, 1), (2, 0, 0), (3, 1, 0), (4, 3, 2)]
    assert {
        tuple(sorted((c["v"] is None, c["v"] or 0) for c in row["bag"]))
        for row in example("closed")
    } == {
        (
            (False, 5),
            (False, 6),
            (False, 7),
            (False, 7),
            (False, 8),
            (False, 9),
            (True, 0),
        )
    }
    assert [row["id"] for row in example("parent_order_limit")] == [4, 3]
    assert [[c["note"] for c in row["notes"]] for row in example("text_quoting")] == [
        [',{}"\\', ""],
        [',{}"\\', ""],
        [],
        ["NULL"],
        ["雪 é 😀", None, "x"],
    ]
    # The rows the oracle reads are the rows the fixture manager loads.
    loaded = [params for _, params in cases.collect_setup("postgres") if params]
    assert loaded == [row for rows in cases.COLLECT_ROWS.values() for row in rows]
    assert cases.collect_setup("mysql") == ()
    # Neither the oracle nor the expectation imports the compiler.
    for path in (
        Path(nested.__file__),
        Path(cases.__file__),
    ):
        imported = REPOSITORY_FACTS.python(path).imported_modules
        assert not any(module.split(".")[0] == "pietto" for module in imported)


def test_mysql_refuses_each_collect_read_of_every_variant(tmp_path: Path) -> None:
    probe = facility.emission
    for variant in probe.COLLECT_VARIANTS:
        item = probe.fixture("mysql", "L_relation_collect", variant)
        _, public = probe.compile_case(
            tmp_path / variant, item["source"], item["contract"], item["policy"]
        )
        document = emission_public.decode_public(public)
        reads = item["source"].count(" = collect ")
        assert (
            probe.expected_status("L_relation_collect", variant, "mysql")
            == (document["status"])
        )
        assert [(b["code"], b["subject"]["detail"]) for b in document["blockers"]] == [
            ("PIE-B1003", "collect_not_admitted")
        ] * reads


def test_the_array_cell_is_one_closed_layer_of_scalar_cells() -> None:
    assert observation.scalar([7, None, "a"]) == {
        "kind": "array",
        "items": [
            {"kind": "int", "value": "7"},
            {"kind": "null"},
            {"kind": "text", "value": "a"},
        ],
    }
    assert observation.scalar([]) == {"kind": "array", "items": []}
    with pytest.raises(observation.ObserverFailure, match="UNSUPPORTED_VALUE_TYPE"):
        observation.scalar([[1]])
    for cell in (
        {"kind": "null"},
        {"kind": "array", "items": []},
        {"kind": "array", "items": [{"kind": "null"}, {"kind": "int", "value": "1"}]},
        {"kind": "decimal", "value": "1.10"},
    ):
        cases.check_cell(cell)
    for cell in (
        {"kind": "array", "items": [{"kind": "array", "items": []}]},
        {"kind": "array"},
        {"kind": "array", "items": "1"},
        {"kind": "array", "items": [], "value": "x"},
        {"kind": "list", "items": []},
        {"kind": "int", "value": 1},
        {"kind": "bool", "value": "true"},
        {"kind": "null", "value": None},
        ["int", "1"],
    ):
        with pytest.raises(ValueError):
            cases.check_cell(cell)


def test_a_receipt_row_with_an_unknown_cell_is_incomplete() -> None:
    value = _observation(
        "postgres", "SELECT 1", [[{"kind": "array", "items": []}]], ["v"], [1016]
    )
    cases.check_complete(value)
    value["rows"][0][0] = {"kind": "set", "items": []}
    with pytest.raises(ValueError, match="cell"):
        cases.check_complete(value)


@pytest.mark.parametrize("variant", ("unnest", "outer"))
def test_retained_collection_native_oracle_and_container_damage(tmp_path, variant):
    probe = facility.emission
    item = probe.fixture("postgres", "L_retained_collection", variant)
    _, public = probe.compile_case(tmp_path / "pg", item["source"], item["contract"])
    document = emission_public.decode_public(public)
    assert document["status"] == "VERIFIED"
    rows, names, types = cases.retained_expectation(variant)
    value = _observation("postgres", document["sql"], deepcopy(rows), names, types)
    cases.check_retained_collection(value, document, variant)
    changes = (
        (
            lambda r: r[0][-1]["items"].reverse(),
            lambda r: r.pop(),
        )
        if variant == "unnest"
        else (
            lambda r: r[1].__setitem__(1, observation.scalar(0)),
            lambda r: r[1].__setitem__(2, {"kind": "array", "items": []}),
        )
    )
    for change in changes:
        damaged = deepcopy(value)
        change(damaged["rows"])
        with pytest.raises(ValueError):
            cases.check_retained_collection(damaged, document, variant)
    item = probe.fixture("mysql", "L_retained_collection", variant)
    _, refused = probe.compile_case(
        tmp_path / "mysql", item["source"], item["contract"]
    )
    refusal = emission_public.decode_public(refused)
    assert refusal["artifact"] is None
    cases.check_retained_refusal(refusal, variant)


def test_retained_fixture_is_available_in_the_isolated_copied_probe(tmp_path):
    import subprocess
    import sys

    copied = tmp_path / "emission_probe.py"
    copied.write_bytes(Path(facility.emission.__file__).read_bytes())
    result = subprocess.run(
        [
            sys.executable,
            "-I",
            "-c",
            'import runpy,sys; m=runpy.run_path(sys.argv[1]); [m["retained_collection_fixture"](t,v) for t in ("postgres","mysql") for v in ("unnest","outer")]',
            str(copied),
        ],
        cwd=tmp_path,
        capture_output=True,
        text=True,
        check=False,
    )
    assert result.returncode == 0, result.stderr


BIG = cases.BIG


def test_every_postgres_float_cell_has_one_oracle():
    """Each F_float_values program and each Float witness that now emits on
    PostgreSQL has exactly one oracle, which accepts an observation built from
    the seeds. MySQL also runs the qualified single-column DISTINCT cases."""
    emission = facility.emission
    float_keys = {
        (emission.FLOAT_CASE, v) for v in emission.VARIANTS[emission.FLOAT_CASE]
    }
    migrated = {
        ("V_row_blocked", "float_comparison"),
        ("V_row_blocked", "float_arithmetic"),
        ("V_aggregate_blocked", "float_key"),
        ("V_result_blocked", "float_distinct"),
        ("V_set_blocked", "float_intersect_all"),
    }
    assert set(cases.FLOAT_EXPECTED) == float_keys | migrated
    for key, (labels, logical, expected) in cases.FLOAT_EXPECTED.items():
        assert emission.expected_status(*key, "postgres") == "VERIFIED"
        assert emission.expected_status(*key, "mysql") == (
            "VERIFIED"
            if key[0] == emission.FLOAT_CASE
            and key[1] in emission.FLOAT_ON_BOTH_TARGETS
            or key in emission.MIGRATED_TO_SUCCESS
            or key
            in {
                ("V_row_blocked", "float_arithmetic"),
                ("V_row_blocked", "float_comparison"),
            }
            else "BLOCKED"
        )
        assert len(labels) == len(logical)
        cases.check_float_rows(cases.float_witness(expected), expected)


@pytest.mark.parametrize(
    "variant,observed",
    (
        # Rows without an order.
        ("fd_rows", [(1.5,), (0.0,)]),
        ("fg_ratio", [(1.5, 1), (0.0, 3)]),
        ("fi_all", [(1.5,), (0.0,), (0.0,)]),
        # ORDER ties are free inside a group; LIMIT may cut any boundary member.
        ("fo_ascending", [(1, 0.0), (BIG, -0.0), (BIG, -0.0), (0, 1.5)]),
        ("fo_descending", [(0, 1.5), (BIG, -0.0), (1, 0.0), (BIG, -0.0)]),
        ("fo_limit", [(1, 0.0), (BIG, -0.0)]),
    ),
)
def test_the_float_oracle_admits_rows_that_no_order_tells_apart(variant, observed):
    _, _, expected = cases.FLOAT_EXPECTED[facility.emission.FLOAT_CASE, variant]
    cases.check_float_rows(observed, expected)


@pytest.mark.parametrize(
    "variant,observed,reason",
    (
        ("fd_rows", [(-0.0,), (0.0,), (1.5,)], "transport"),
        ("fd_rows", [(-0.0,), (1.5,)], "transport"),
        ("fu_left_right", [(-0.0,), (0.0,), (1.5,)], "transport"),
        ("fd_negative", [(-0.0,)], "transport"),
        ("fi_negative", [(-0.0,)], "transport"),
        ("fg_ratio", [(-0.0, 3), (1.5, 1)], "transport"),
        ("fe_rows_all", [(-0.0,)], "transport"),
        (
            "fc_where",
            [(BIG, 0.0), (BIG, -0.0), (1, 0.0)],
            "transport",
        ),
        (
            "fw_windows",
            [(BIG, 0.4, 1.0), (BIG, 0.75, 1.0), (0, 0.0, 0.25)],
            "transport",
        ),
        ("fg_widened", [(9007199254740994.0, 2), (0.0, 1), (1.0, 1)], "transport"),
        ("fg_ratio", [(0.0, 2), (0.0, 1), (1.5, 1)], "transport"),
        ("fo_limit", [(BIG, -0.0), (0, 1.5)], "tie group"),
        ("fo_ascending", [(0, 1.5), (BIG, -0.0), (BIG, -0.0), (1, 0.0)], "tie group"),
        ("fo_ascending", [(BIG, -0.0), (BIG, -0.0), (0, 1.5)], "row count"),
        (
            "fj_left",
            [(1.5, None), (-0.0, None), (0.0, 0.0), (0.0, 0.0)],
            "transport",
        ),
        ("fe_all", [(0.0,)], "transport"),
        ("fx_any", [(0.0,), (0.0,)], "transport"),
    ),
)
def test_the_float_oracle_refuses_each_contract_violation(variant, observed, reason):
    """Two rows for one class, a class that shows -0.0, a changed transport bit, a
    wrong count, a LIMIT outside the boundary tie group and a NULL-extended zero
    LEFT JOIN row each fail (P1-P5)."""
    _, _, expected = cases.FLOAT_EXPECTED[facility.emission.FLOAT_CASE, variant]
    with pytest.raises(ValueError, match=reason):
        cases.check_float_rows(observed, expected)


def _float_document(variant):
    labels, logical, _ = cases.FLOAT_EXPECTED[facility.emission.FLOAT_CASE, variant]
    return {
        "columns": [
            {"label": label, "logical_type": {"name": tag}}
            for label, tag in zip(labels, logical, strict=True)
        ]
    }


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_a_float_observation_decodes_cells_and_checks_metadata(target):
    """Receipt cells decode by logical type (a MySQL Bool is an int 0/1 cell)
    and the physical metadata is positional."""
    case = facility.emission.FLOAT_CASE
    physical = cases.FLOAT_PHYSICAL[target]
    rows = [
        [{"kind": "int", "value": str(i)}, {"kind": "float", "value": r.hex()}]
        for i, r in cases.FLOAT_ROWS
        if r == 0
    ]
    observation = {
        "rows": rows,
        "metadata": [["record_id", physical["Int"]], ["r", physical["Float"]]],
    }
    document = _float_document("fc_where")
    cases.check_float_case(observation, document, target, case, "fc_where")
    rows[0][1] = {"kind": "float", "value": (0.0).hex()}
    with pytest.raises(ValueError, match="transport"):
        cases.check_float_case(observation, document, target, case, "fc_where")
    observation["metadata"][1][1] = physical["Int"]
    with pytest.raises(ValueError, match="physical metadata"):
        cases.check_float_case(observation, document, target, case, "fc_where")
    cells, labels, types = cases.float_receipt_rows(target, case, "fc_rows")
    assert {cell["kind"] for row in cells for cell in row[2:13]} == {
        "bool" if target == "postgres" else "int"
    }
    truth = {
        "rows": cells,
        "metadata": [[label, kind] for label, kind in zip(labels, types)],
    }
    cases.check_float_case(truth, _float_document("fc_rows"), target, case, "fc_rows")


def test_checked_remainder_oracle_keeps_exact_dividend_sign_and_bag():
    label, remainder = cases.CHECKED_BIGINT_ROWS["V_row_blocked", "modulo"]
    assert label == "rest"
    assert [
        remainder(value)
        for value in (-(1 << 63), -(1 << 63) + 1, -7, -2, -1, 0, 1, 2, 7, (1 << 63) - 1)
    ] == [0, -1, -1, 0, -1, 0, 1, 0, 1, 1]
    rows, label = cases.checked_bigint_expectation(
        "postgres", "V_row_blocked", "modulo"
    )
    assert label == "rest"
    assert rows == [[{"kind": "int", "value": value}] for value in ("1", "1", "0", "1")]
