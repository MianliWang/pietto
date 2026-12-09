"""PIE-R error surface of the public execution alpha: the documented code set,
the deterministic classification of private refusals and driver exceptions,
fixed-vocabulary text without credentials, and no exception chaining."""

from __future__ import annotations

import copy
import importlib
from pathlib import Path
import pickle

import pytest

import _pietto_execution_api as api
import _pietto_project_package as package_tree
import pietto.execution as execution
from pietto.compiler import compile_sql
from pietto.execution import _errors as errors

ROOT = Path(__file__).resolve().parents[1]
PASSWORD = "pw-3a9d71-never-shown"
HOST = "host-51b0.invalid"


def test_access_never_shows_or_duplicates_the_password():
    access = execution.PostgresAccess(HOST, 5432, "app", "reader", PASSWORD)
    for text in (repr(access), str(access), format(access)):
        assert PASSWORD not in text and "password=<redacted>" in text
    assert access.sslmode == "require" and access.ca_file is None
    assert repr(access).endswith("password=<redacted>, sslmode='require')")
    verified = execution.PostgresAccess(
        HOST, 5432, "app", "reader", PASSWORD, ca_file="/srv/ca.pem"
    )
    assert repr(verified).endswith(
        "password=<redacted>, sslmode='require', ca_file='/srv/ca.pem')"
    )
    assert PASSWORD not in repr(verified)
    premise = execution.PostgresDeploymentPremise(schemas=("fixture", "pg_catalog"))
    for value in (access, premise):
        for duplicate in (pickle.dumps, copy.copy, copy.deepcopy):
            with pytest.raises(TypeError):
                duplicate(value)
    # Round-trips only the value object built here; limits hold no credential.
    limits = execution.ExecutionLimits(seconds=5)
    assert pickle.loads(pickle.dumps(limits)) == limits


def _refused_call(cls, arguments, keywords):
    with pytest.raises(TypeError) as refused:
        cls(*arguments, **keywords)
    return str(refused.value)


@pytest.mark.parametrize(
    "name, owner",
    (
        ("ResultBatch", "_handle"),
        ("ResultHandle", "_handle"),
        ("SavedRead", "_saved_read"),
        ("VerifiedExport", "_verified_export"),
    ),
)
def test_a_result_class_takes_subclasses_and_refuses_calls_as_python_s(name, owner):
    """Each result class read from `pietto.execution` can be subclassed, and a
    call whose arguments do not bind to the Python class's `__init__` raises
    the TypeError that class raises (the interpreter's own text), from the
    class or a subclass, on either implementation."""
    python = getattr(importlib.import_module(f"pietto.execution.{owner}"), name)
    public = getattr(execution, name)
    subclass = type("Sub", (public,), {})
    assert subclass.__mro__[1:] == public.__mro__
    calls = (
        ((), {}),
        ((1,), {}),
        ((1, 2), {}),
        (tuple(range(9)), {}),
        ((), {"workspce": 1}),
        ((1,), {"workspace": 2, "_workspace": 3}),
    )
    for arguments, keywords in calls:
        expected = _refused_call(python, arguments, keywords)
        assert _refused_call(public, arguments, keywords) == expected
        assert _refused_call(subclass, arguments, keywords) == expected


def test_a_package_root_query_compiles_only_to_sql(tmp_path):
    """PC6: a schema-4 root's VERIFIED emission is PIE-R1004 PACKAGE_ROOT_ENTRY,
    raised before any template; a refused one is the command's document."""
    project = api.write_example(tmp_path)
    arguments = {
        "module": "main.pietto",
        "kind": "table",
        "name": "active_items",
        "dialect": "postgres",
        "emission_contract": "contract.json",
    }
    main = (project / "main.pietto").read_bytes()
    for source, status in (
        (main, "VERIFIED"),
        (main + b"\nquery bad:\n    from nosuch\n    select:\n        id\n", "BLOCKED"),
    ):
        package_tree._write_package_tree(
            project,
            package_tree._TreePackage("deps/model", "model"),
            package_tree._TreePackage(
                ".",
                "demo",
                assets=(("main.pietto", source),),
                dependencies=("deps/model",),
            ),
        )
        emission = compile_sql(project, **arguments)
        assert emission.status == status
        if status == "VERIFIED":
            with pytest.raises(execution.RequestRejected) as refused:
                execution.compile_query(project, **arguments)
            assert refused.value.failure == errors.failure(
                "PIE-R1004", "PACKAGE_ROOT_ENTRY"
            )
            assert refused.value.__cause__ is None and refused.value.__context__ is None
        else:
            with pytest.raises(execution.CompileRejected) as rejected:
                execution.compile_query(project, **arguments)
            assert (rejected.value.status, rejected.value.emission) == (
                status,
                emission.document,
            )


def test_public_surface_is_exactly_these_names():
    """The supported exports; no private owner, coordinator, runtime or
    collect entry is part of them."""
    assert execution.__all__ == sorted(execution.__all__)
    assert set(execution.__all__) == {
        "AttemptFailed",
        "CompileRejected",
        "CompiledQuery",
        "DuckDBArrowInput",
        "ExecutionError",
        "ExecutionLimits",
        "Failure",
        "GenerationObservation",
        "HandleMisuse",
        "JobObservation",
        "MySQLAccess",
        "MySQLDeploymentPremise",
        "OperationReply",
        "Outcome",
        "PostgresAccess",
        "PostgresDeploymentPremise",
        "PublicationReply",
        "QueryBundle",
        "R2SourceInput",
        "ReferenceSinkDescriptor",
        "RelayCloseHandle",
        "RelayReply",
        "RequestRejected",
        "ResultBatch",
        "ResultHandle",
        "SQLiteFileInput",
        "SaveCloseHandle",
        "SaveReply",
        "SavedBatch",
        "SavedRead",
        "SavedReadEnd",
        "UnclosedHandleWarning",
        "VerifiedExport",
        "WorkspaceRef",
        "compile_query",
        "create_reference_sink",
        "create_workspace",
        "execute",
        "export_bundle",
        "inspect_job",
        "load_bundle",
        "new_consumer_identity",
        "new_operation",
        "open_saved_read",
        "open_workspace",
        "operation_result",
        "publish_saved_generation",
        "relay_live",
        "release_saved_read",
        "recover",
        "retire_generation",
        "save",
        "save_recoverable",
        "verified_export",
    }
    for name in execution.__all__:
        assert getattr(execution, name).__module__.startswith("pietto.execution.")
    runtime = (ROOT / "docs/spec/diagnostics.md").read_text(encoding="utf-8")
    runtime = runtime.split("## Runtime Diagnostics", 1)[1]
    for declaration in (
        "Managed operator compliance: NOT_INDEPENDENTLY_VERIFIED",
        "Native all-definition lifetime exclusion: NOT_DEMONSTRATED / NOT CLAIMED",
    ):
        assert declaration in (execution.__doc__ or "")
        assert declaration in (ROOT / "docs/execution.md").read_text(encoding="utf-8")
        assert declaration in runtime
