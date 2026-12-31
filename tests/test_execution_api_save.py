"""Public ordinary-save request and opaque workspace behavior."""

from __future__ import annotations

import dataclasses
import json
from pathlib import Path
import socket
import subprocess
import sys
from typing import Any

import pytest

import _pietto_execution_api as api
import _pietto_execution_jobs_probe as probe
import _pietto_sql_instants as instants
import pietto.execution as execution


@pytest.fixture(scope="module")
def project(tmp_path_factory):
    return api.write_example(tmp_path_factory.mktemp("execution-save"))


@pytest.fixture(scope="module")
def query(project):
    return execution.compile_query(
        project,
        module="main.pietto",
        kind="table",
        name="active_items",
        dialect="postgres",
        emission_contract="contract.json",
    )


SINCE = (
    "\nquery since(low: Int, note: Text | None):\n    from items\n"
    "    where id > low and (note is None or label != note)\n    select:\n"
    "        id\n        next = low + 1\n"
)


@pytest.fixture(scope="module")
def since(tmp_path_factory):
    project = api.write_example(tmp_path_factory.mktemp("execution-save-parameters"))
    main = project / "main.pietto"
    main.write_text(main.read_text(encoding="utf-8") + SINCE, encoding="utf-8")
    return execution.compile_query(
        project,
        module="main.pietto",
        kind="query",
        name="since",
        dialect="postgres",
        emission_contract="contract.json",
    )


def test_saved_surface_exports_only_opaque_public_carriers():
    assert {
        "WorkspaceRef",
        "OperationReply",
        "SaveCloseHandle",
        "SaveReply",
        "create_workspace",
        "open_workspace",
        "new_operation",
        "operation_result",
        "save",
    } <= set(execution.__all__)
    workspace = object.__new__(execution.WorkspaceRef)
    object.__setattr__(workspace, "root", "/private-root")
    object.__setattr__(workspace, "identity", "ws-" + "1" * 32)
    assert "connection" not in repr(workspace)


def test_relay_checks_a_sink_path_like_its_string(query, tmp_path):
    path = tmp_path / "sink-雪"
    # A matching sink reaches the absent workspace, before any source attempt.
    workspace = execution.WorkspaceRef(str(tmp_path / "absent"), "ws-" + "0" * 32)
    request: dict[str, Any] = dict(
        operation=execution.new_operation(),
        route="postgres_rows",
        access=execution.PostgresAccess("192.0.2.1", 1, "app", "reader", "unused"),
        premise=execution.PostgresDeploymentPremise(("fixture", "pg_catalog")),
        expected_sink_identity="snk-" + "0" * 32,
        sink_namespace="rows",
        sink_epoch=1,
        sink_retention="r",
        sink_budget_bytes=1,
    )

    def refusal(root, **changes):
        with pytest.raises(execution.RequestRejected) as caught:
            execution.relay_live(
                workspace, query, sink_root=root, **(request | changes)
            )
        return caught.value.failure

    class BrokenPath:
        def __fspath__(self):
            raise ValueError("invalid path")

    # These are no paths. Each wheel refuses them before the store, which only some can open.
    assert refusal(BrokenPath()).detail == "sink_root_mismatch"
    assert refusal(bytes(path)).detail == "sink_root_mismatch"
    assert refusal(None).detail == "sink_root_missing"
    if not probe.qualified(tmp_path):
        return
    sink = execution.create_reference_sink(
        path, namespace="rows", epoch=1, retention_seconds=3600
    )
    request |= dict(
        expected_sink_identity=sink.identity,
        sink_namespace=sink.namespace,
        sink_epoch=sink.epoch,
        sink_retention=sink.retention,
        sink_budget_bytes=sink.budget_bytes,
    )
    for root, changes, detail in (
        (path, {}, "internal_workspace_object"),
        (path, {"sink_epoch": 2}, "sink_epoch_mismatch"),
        (path, {"expected_sink_identity": "snk-" + "0" * 32}, "sink_identity_mismatch"),
        (path, {"sink_namespace": Path("rows")}, "sink_namespace_mismatch"),
        (Path("relative"), {}, "internal_workspace_path"),
        (tmp_path / "raw-\udcff", {}, None),
    ):
        reference = refusal(str(root), **changes)
        assert reference.detail == detail
        if detail is None:
            assert (reference.code, reference.cause) == (
                "PIE-R1009",
                "UnicodeEncodeError",
            )
        assert refusal(root, **changes) == reference


@pytest.mark.parametrize("target", ["postgres", "mysql"])
def test_durations_and_instants_reach_the_workspace_and_the_sink(tmp_path, target):
    """A `Duration` and an `Instant` pass every check that comes before a call opens the
    workspace or the sink, which are not there. `save_recoverable` refuses both on MySQL,
    where R2 takes what `0.1.11` compiled."""
    workspace = object.__new__(execution.WorkspaceRef)
    object.__setattr__(workspace, "root", str(tmp_path / "absent"))
    object.__setattr__(workspace, "identity", "ws-" + "1" * 32)
    forms = ("bt - at", "at", 'local(at, "UTC")', 'instant(ts, "UTC") - at')
    query = instants.compiled(tmp_path / "project", target, *forms)
    assert query.emission is not None
    source = json.loads(query.emission)["request"]["contract"]["sources"][0]
    namespace, name = source["relation"]["namespace"], source["relation"]["name"]
    access: Any
    premise: Any
    if target == "postgres":
        access = execution.PostgresAccess(
            "127.0.0.1", 5432, "app", "reader", "pw", "disable"
        )
        premise = execution.PostgresDeploymentPremise((namespace, "pg_catalog"))
    else:
        access = execution.MySQLAccess(
            "localhost", 3306, "app", "reader", "pw", "/ca.pem", "reader@%"
        )
        premise = execution.MySQLDeploymentPremise((namespace,))
    given: dict[str, Any] = {
        "operation": execution.new_operation(),
        "route": f"{target}_rows",
        "access": access,
        "premise": premise,
    }
    token = execution.R2SourceInput(
        namespace, name, "p", "v1", "r1", "app", "p", "SELECT 1", ("a",), "reader", "g"
    )
    refused = []
    with pytest.raises(execution.RequestRejected) as failure:
        execution.save(workspace, query, **given)
    refused.append(failure.value.detail)
    with pytest.raises(execution.RequestRejected) as failure:
        execution.save_recoverable(
            workspace,
            query,
            source_requirements=(token,),
            limits=execution.ExecutionLimits(),
            **given,
        )
    refused.append(failure.value.detail)
    with pytest.raises(execution.RequestRejected) as failure:
        execution.relay_live(
            workspace,
            query,
            sink_root=str(tmp_path / "no-sink"),
            expected_sink_identity="sink-" + "0" * 32,
            sink_namespace="rows",
            sink_epoch=1,
            sink_retention="r",
            sink_budget_bytes=1 << 23,
            limits=execution.ExecutionLimits(),
            **given,
        )
    refused.append(failure.value.detail)
    absent = "internal_workspace_object"
    recovery = absent if target == "postgres" else "recovery_form_not_admitted"
    assert refused == [absent, recovery, "sink_identity_mismatch"]


TOTALLED = "recovery_group_key_not_admitted"


@pytest.mark.parametrize(
    ("keys", "saved", "recovered"),
    [
        ("label", "internal_workspace_object", "recovery_trust_mismatch"),
        ("rollup(label)", TOTALLED, TOTALLED),
        ("grouping sets((id, label), (id))", TOTALLED, TOTALLED),
    ],
)
def test_recovery_takes_no_total(tmp_path, keys, saved, recovered):
    """A total has None for a key, by which no page can name its row: refused before a call opens
    the workspace, which is not there."""
    project = api.write_example(tmp_path)
    main = project / "main.pietto"
    text = f"\nquery totals:\n    from items\n    group by {keys}\n    select label, n = count()\n"
    main.write_text(main.read_text(encoding="utf-8") + text, encoding="utf-8")
    query = execution.compile_query(
        project,
        module="main.pietto",
        kind="query",
        name="totals",
        dialect="postgres",
        emission_contract="contract.json",
    )
    assert query.emission is not None
    workspace = object.__new__(execution.WorkspaceRef)
    object.__setattr__(workspace, "root", str(tmp_path / "absent"))
    object.__setattr__(workspace, "identity", "ws-" + "1" * 32)
    source = execution.R2SourceInput(
        *("fixture", "items", "p", "v1", "r1", "app", "p", "SELECT 1"),
        ("a",),
        "reader",
        "g",
    )
    given: dict[str, Any] = {
        "operation": execution.new_operation(),
        "route": "postgres_rows",
        "access": execution.PostgresAccess(
            "127.0.0.1", 5432, "app", "reader", "pw", "disable"
        ),
        "premise": execution.PostgresDeploymentPremise(("fixture", "pg_catalog")),
        "source_requirements": (source,),
        "limits": execution.ExecutionLimits(),
    }
    with pytest.raises(execution.RequestRejected) as failure:
        execution.save_recoverable(workspace, query, **given)
    assert failure.value.detail == saved
    with pytest.raises(execution.RequestRejected) as failure:
        execution.recover(
            workspace,
            job="job-" + "1" * 32,
            generation="gen-" + "1" * 32,
            checkpoint=None,
            query=query,
            expected_pin="0" * 64,
            accepted_producer="0" * 64,
            accepted_compatibility="0" * 64,
            purpose="a test",
            seconds=1,
            **given,
        )
    assert failure.value.detail == recovered


@pytest.mark.parametrize("reply", [execution.SaveReply, execution.RelayReply])
def test_a_reply_has_no_failure_by_default(reply):
    *known, failure = dataclasses.fields(reply)
    assert (failure.name, failure.default) == ("failure", None)
    assert reply(*[None] * (len(known) - 1)).failure is None


# What a later process says of the run: the same call, with the same operation.
LATER = """
import json, sys
from pietto import execution
project, root, identity, operation, port = sys.argv[1:]
query = execution.compile_query(
    project, module="main.pietto", kind="table", name="active_items",
    dialect="postgres", emission_contract="contract.json",
)
reply = execution.save(
    execution.open_workspace(root, expected_identity=identity), query,
    operation=operation, route="postgres_rows",
    access=execution.PostgresAccess(
        "127.0.0.1", int(port), "app", "reader", "pw-never-shown", "disable"
    ),
    premise=execution.PostgresDeploymentPremise(("fixture", "pg_catalog")),
)
print(json.dumps([reply.terminal, str(reply.failure), repr(reply.failure)]))
"""


def test_a_failed_save_or_relay_says_what_execute_raises(project, query, tmp_path):
    if not probe.qualified(tmp_path):
        return
    pytest.importorskip("pyarrow", reason="the extension needs it to connect")
    workspace = execution.create_workspace(tmp_path / "store", budget_bytes=1 << 26)
    sink = execution.create_reference_sink(
        tmp_path / "sink", namespace="rows", epoch=1, retention_seconds=3600
    )
    operation = execution.new_operation()
    # A port that is bound and not listened on refuses each connection.
    with socket.socket() as closed:
        closed.bind(("127.0.0.1", 0))
        port = closed.getsockname()[1]
        request = {
            "route": "postgres_rows",
            "access": execution.PostgresAccess(
                "127.0.0.1", port, "app", "reader", "pw-never-shown", "disable"
            ),
            "premise": execution.PostgresDeploymentPremise(("fixture", "pg_catalog")),
        }
        with pytest.raises(execution.AttemptFailed) as raised:
            with execution.execute(query, **request):
                pass
        failure = raised.value.failure
        assert failure.code == "PIE-R2004"
        saved = execution.save(workspace, query, operation=operation, **request)
        relayed = execution.relay_live(
            workspace,
            query,
            operation=execution.new_operation(),
            sink_root=sink.root,
            expected_sink_identity=sink.identity,
            sink_namespace=sink.namespace,
            sink_epoch=sink.epoch,
            sink_retention=sink.retention,
            sink_budget_bytes=sink.budget_bytes,
            **request,
        )
        later = subprocess.run(
            [sys.executable, "-I", "-B", "-c", LATER, project]
            + [workspace.root, workspace.identity, operation, str(port)],
            capture_output=True,
            text=True,
            timeout=120,
        )
    assert (saved.terminal, saved.failure) == ("FAILED", failure)
    assert (relayed.terminal, relayed.failure) == ("FAILED", failure)
    assert later.returncode == 0, later.stderr
    assert json.loads(later.stdout) == [
        "REPLY_LOST_OR_PARTIAL",
        str(failure),
        repr(failure),
    ]


@pytest.mark.skipif(sys.platform != "linux", reason="Linux enforces RLIMIT_AS")
def test_a_save_has_its_threads_in_an_address_space_of_two_gibibytes(project, tmp_path):
    """The control thread and the worker each ask for a stack of 512 MiB, beside that of the
    command, and a limit of the address space counts a whole stack."""
    if not probe.qualified(tmp_path):
        return
    pytest.importorskip("pyarrow", reason="the extension needs it to connect")
    workspace = execution.create_workspace(tmp_path / "store", budget_bytes=1 << 26)
    limit = "import resource as r\nr.setrlimit(r.RLIMIT_AS, (2 << 30, 2 << 30))"
    with socket.socket() as closed:
        closed.bind(("127.0.0.1", 0))
        done = subprocess.run(
            [sys.executable, "-I", "-B", "-c", limit + LATER, project]
            + [workspace.root, workspace.identity, execution.new_operation()]
            + [str(closed.getsockname()[1])],
            capture_output=True,
            text=True,
            timeout=120,
        )
    assert done.returncode == 0, done.stderr
    terminal, failure, _ = json.loads(done.stdout)
    # The worker ran, and found nobody at the port.
    assert (terminal, failure[:9]) == ("FAILED", "PIE-R2004")


def test_pending_save_cleanup_is_retained_until_the_explicit_close():
    class Pending:
        def __init__(self):
            self.calls = 0

        def close(self):
            self.calls += 1

    pending = Pending()
    handle = execution.SaveCloseHandle(pending)
    assert handle.closed is False
    handle.close()
    handle.close()
    assert handle.closed is True and pending.calls == 1


VALUES_JOIN = """
query tagged:
    let tags:
        values(tid: Int, tag: Text):
            1, "one"
            2, "two"
    from items
    let t = tags
    inner join t on items.id == t.tid
    select:
        id
        tag = t.tag
"""
VALUES_ONLY = """
query tagged:
    values(tid: Int, tag: Text):
        1, "one"
"""
MYSQL_VALUES_JOIN = """query tagged:
    let tags:
        values(tid: Int, tag: Text):
            1, "one"
    from lhs
    let t = tags
    inner join t on lhs.id == t.tid
    select:
        id = lhs.id
        tag = t.tag
"""


def values_query(directory, case):
    """A VALUES join beside a physical source on either target, or a
    PostgreSQL query whose only input is a VALUES body."""
    if case == "mysql_join":
        project = api.write_join_witness(
            directory / "mysql", "mysql", MYSQL_VALUES_JOIN
        )
    else:
        project = api.write_example(directory)
        main = project / "main.pietto"
        body = VALUES_JOIN if case == "postgres_join" else VALUES_ONLY
        main.write_text(main.read_text(encoding="utf-8") + body, encoding="utf-8")
        if case == "postgres_only":
            contract = json.loads(
                (project / "contract.json").read_text(encoding="utf-8")
            )
            contract["sources"] = []
            (project / "contract.json").write_text(
                json.dumps(contract), encoding="utf-8"
            )
    return execution.compile_query(
        project,
        module="main.pietto",
        kind="query",
        name="tagged",
        dialect="mysql" if case == "mysql_join" else "postgres",
        emission_contract="contract.json",
    )
