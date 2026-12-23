"""S11 qualified workspace: the storage class decides what a profile refusal does."""

import json
import os
import subprocess
import sys

import pytest

import _pietto_execution_jobs_probe as probe
from pietto import execution
from pathlib import Path
import stat


def refuse(root, *, budget_bytes):
    """`create_workspace` on an engine the allowlist does not name."""
    raise execution.RequestRejected(
        execution.Failure(
            "PIE-R1009",
            "WORKSPACE_REFUSED",
            "workspace_engine_mismatch",
            cause="JobStoreError",
        )
    )


@pytest.mark.parametrize(
    "environ,option,expected",
    [
        ({}, None, "report"),
        ({"GITHUB_ACTIONS": "false"}, None, "report"),
        ({"GITHUB_ACTIONS": "true"}, None, "hosted-refusal"),
        ({"GITHUB_ACTIONS": "true"}, "report", "report"),
        (
            {"GITHUB_ACTIONS": "true", "PIETTO_STORAGE_CLASS": "qualified"},
            None,
            "qualified",
        ),
        ({"PIETTO_STORAGE_CLASS": "report"}, "report", "report"),
        (
            {"PIETTO_STORAGE_CLASS": "report"},
            "qualified",
            "PIETTO_STORAGE_CLASS_CONFLICT",
        ),
        ({}, "ext4", "PIETTO_STORAGE_CLASS_UNKNOWN"),
        ({"PIETTO_STORAGE_CLASS": ""}, None, "PIETTO_STORAGE_CLASS_UNKNOWN"),
    ],
)
def test_storage_class_declaration_wins_and_fails_closed(environ, option, expected):
    if expected.startswith("PIETTO_"):
        with pytest.raises(ValueError, match="^" + expected + "$"):
            probe.storage_class(environ, option)
    else:
        assert probe.storage_class(environ, option) == expected


@pytest.mark.parametrize("declared", probe.STORAGE_CLASSES)
def test_storage_class_decides_what_an_observed_refusal_does(
    tmp_path, monkeypatch, declared
):
    # An unqualified engine refuses on every host; no class grants qualification.
    monkeypatch.setattr(execution, "create_workspace", refuse)
    monkeypatch.setattr(probe, "STORAGE_CLASS_OPTION", declared)
    monkeypatch.delenv(probe.STORAGE_CLASS_VARIABLE, raising=False)
    if declared == "hosted-refusal":
        assert probe.qualified(tmp_path) is False
    elif declared == "qualified":
        with pytest.raises(
            pytest.fail.Exception,
            match="^PIETTO_STORAGE_REQUIRED workspace_engine_mismatch$",
        ):
            probe.qualified(tmp_path)
    else:
        with pytest.raises(
            pytest.skip.Exception,
            match="^PIETTO_NOT_RUN storage-positive workspace_engine_mismatch$",
        ):
            probe.qualified(tmp_path)
    assert not (tmp_path / "refused-workspace").exists()


def test_a_qualified_profile_leaves_no_workspace_behind(tmp_path):
    if not probe.qualified(tmp_path):
        return
    assert not (tmp_path / "refused-workspace").exists()


def test_probe_import_and_hosted_refusal_do_not_import_pytest(tmp_path):
    # Bundle producers and consumers import the probe in venvs without pytest.
    code = (
        "import sys; sys.path.insert(0, sys.argv[1])\n"
        "import _pietto_execution_jobs_probe as probe\n"
        "from pietto import execution\n"
        "def refuse(root, *, budget_bytes):\n"
        "    raise execution.RequestRejected(execution.Failure(\n"
        "        'PIE-R1009', 'WORKSPACE_REFUSED', 'workspace_engine_mismatch'))\n"
        "execution.create_workspace = refuse\n"
        "assert probe.qualified(sys.argv[2]) is False\n"
        "assert 'pytest' not in sys.modules\n"
    )
    environ = {**os.environ, "GITHUB_ACTIONS": "true"}
    environ.pop(probe.STORAGE_CLASS_VARIABLE, None)
    subprocess.run(
        [
            sys.executable,
            "-I",
            "-B",
            "-c",
            code,
            str(probe.ROOT / "tests"),
            str(tmp_path),
        ],
        check=True,
        env=environ,
    )


def test_job_lookups_load_no_arrow_and_no_driver(tmp_path):
    # The job store's own lookups need neither Arrow nor a database driver.
    if not probe.qualified(tmp_path):
        return
    code = (
        "import json, sys\n"
        "from pietto import execution as e\n"
        "ws = e.create_workspace(sys.argv[1], budget_bytes=1 << 26)\n"
        "ws = e.open_workspace(ws.root, expected_identity=ws.identity)\n"
        "try:\n"
        "    e.inspect_job(ws, job='absent')\n"
        "except e.RequestRejected as error:\n"
        "    detail = error.detail\n"
        "found = e.operation_result(ws, e.new_operation())\n"
        "loaded = sorted(n for n in sys.modules if n.split('.')[0] in\n"
        "    ('pyarrow', 'psycopg', 'mysql', 'adbc_driver_manager',\n"
        "     'adbc_driver_postgresql', 'duckdb'))\n"
        "print(json.dumps([detail, found, loaded]))\n"
    )
    done = subprocess.run(
        [sys.executable, "-I", "-B", "-c", code, str(tmp_path / "workspace")],
        capture_output=True,
        text=True,
        timeout=120,
        check=True,
    )
    assert json.loads(done.stdout) == ["internal_job_unknown", None, []]


# Forged-input tests: ported to Rust by the forge-port lanes (owner 2026-12-07), kept until then.


@pytest.fixture
def qualified(tmp_path):
    return probe.qualified(tmp_path)


def snapshot(root: Path):
    return {
        p.name: (p.read_bytes(), p.stat().st_mtime_ns, stat.S_IMODE(p.lstat().st_mode))
        for p in sorted(root.iterdir())
        if p.is_file()
    }
