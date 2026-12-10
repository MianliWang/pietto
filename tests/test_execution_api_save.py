"""Public ordinary-save request and opaque workspace behavior."""

from __future__ import annotations

import json

import pytest

import _pietto_execution_api as api
import pietto.execution as execution


@pytest.fixture(scope="module")
def query(tmp_path_factory):
    return execution.compile_query(
        api.write_example(tmp_path_factory.mktemp("execution-save")),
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


def test_pending_save_cleanup_projects_a_close_failure_and_allows_retry():
    class Pending:
        def __init__(self):
            self.calls = 0

        def close(self):
            self.calls += 1
            if self.calls == 1:
                raise RuntimeError("save-close-secret")

    pending = Pending()
    handle = execution.SaveCloseHandle(pending)
    with pytest.raises(execution.RequestRejected) as refused:
        handle.close()
    assert (
        "save-close-secret" not in str(refused.value)
        and refused.value.__cause__ is None
        and refused.value.__context__ is None
        and handle.closed is False
    )
    handle.close()
    assert handle.closed is True and pending.calls == 2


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
