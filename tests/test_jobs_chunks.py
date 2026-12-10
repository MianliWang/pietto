"""S12 chunk frame, coordinate atoms, coverage law, v1/v2 split and file protocol."""

import errno
import json
import os
import sqlite3

import pytest

import _pietto_execution_capture_probe as probe
from _pietto_execution_jobs_probe import compiled_template, qualified
from pietto._project import project_job_capture as c
from pietto._project import project_job_chunks as k
from pietto._project import project_job_store as s
from pietto._project import project_job_workspace as w
from _pietto_jobs_store_verification import verify_store
from pietto._project.project_job_workspace import JobStoreError


@pytest.fixture(scope="module")
def built(tmp_path_factory):
    root = tmp_path_factory.mktemp("s12-templates")
    return {
        "small": compiled_template(root / "small", entry="bundle"),
        "small_live": compiled_template(root / "small-live"),
        "seven": probe.seven_template(root / "seven"),
    }


@pytest.mark.parametrize(
    "rewrite",
    [
        lambda d: {**d, "features": []},
        lambda d: {**d, "format": "pietto.job-workspace.v1"},
        lambda d: {**d, "format": "pietto.job-workspace.v8"},
        lambda d: {**d, "features": ["result-chunks", "gc"]},
    ],
)
def test_mismatched_or_future_versions_refuse_before_sqlite(
    tmp_path, monkeypatch, rewrite
):
    if not qualified(tmp_path):
        return
    root = tmp_path / "workspace"
    workspace = w.create_workspace(str(root), format=w.FORMAT_V2)
    workspace.close()
    path = root / "workspace.json"
    document = rewrite(json.loads(path.read_bytes()))
    path.write_bytes((k.canonical(document) + "\n").encode())
    before = probe.tree(root)

    def forbidden(*args, **kwargs):
        raise AssertionError("SQLite opened before the envelope was accepted")

    monkeypatch.setattr(w, "_connect", forbidden)
    with pytest.raises(JobStoreError, match="WORKSPACE_FORMAT"):
        w.open_workspace(str(root), expected_identity=workspace.identity)
    assert probe.tree(root) == before
    for bad in ("pietto.job-workspace.v8", None, b"pietto.job-workspace.v2"):
        with pytest.raises(JobStoreError, match="WORKSPACE_FORMAT"):
            w.create_workspace(str(tmp_path / "other"), format=bad)  # type: ignore[arg-type]
    assert not (tmp_path / "other").exists()


def test_capture_apis_refuse_v1_without_upgrade(tmp_path, built):
    if not qualified(tmp_path):
        return
    template, _ = built["small"]
    workspace, job, publisher, binding, _record, generation = probe.store(
        tmp_path / "v1", template, (1,), format=w.FORMAT
    )
    try:
        attempt = s.open_attempt(publisher, generation, binding, operation=probe.op())
        before = probe.tree(tmp_path / "v1")
        schema = w.expected_schema()
        for call in (
            lambda: c.begin_capture(
                publisher, attempt, probe.pg_owner(binding), operation=probe.op()
            ),
            lambda: c.checkpoint_snapshot(workspace, job, generation),
            lambda: c.retain_checkpoint(
                publisher, generation, scope={"purpose": "read"}, operation=probe.op()
            ),
            lambda: c.protected_chunks(workspace, job),
            lambda: c.classify_files(workspace),
        ):
            with pytest.raises(JobStoreError, match="WORKSPACE_CAPTURE_FORMAT"):
                call()
        with pytest.raises(JobStoreError, match="WORKSPACE_CAPTURE_FORMAT"):
            workspace.directory("chunks")
        assert probe.tree(tmp_path / "v1") == before
        connection = workspace.use()
        assert connection.execute("PRAGMA user_version").fetchone()[0] == 1
        assert (
            tuple(
                connection.execute(
                    "SELECT type, name, tbl_name, sql FROM sqlite_schema ORDER BY type, name"
                )
            )
            == schema
        )
        assert verify_store(workspace)["attempts"] == 1
    finally:
        publisher.close()
        workspace.close()


def test_failed_v2_creation_removes_only_owned_objects(tmp_path, monkeypatch):
    if not qualified(tmp_path):
        return

    def fail(*args, **kwargs):
        raise sqlite3.OperationalError("injected")

    monkeypatch.setattr(w, "_configure", fail)
    with pytest.raises(sqlite3.OperationalError):
        w.create_workspace(str(tmp_path / "workspace"), format=w.FORMAT_V2)
    assert not (tmp_path / "workspace").exists()
    monkeypatch.undo()
    (tmp_path / "taken").mkdir(mode=0o700)
    with pytest.raises(JobStoreError, match="WORKSPACE_EXISTS"):
        w.create_workspace(str(tmp_path / "taken"), format=w.FORMAT_V2)
    assert os.listdir(tmp_path / "taken") == []


@pytest.fixture
def v2(tmp_path):
    if not qualified(tmp_path):
        yield None
        return
    handle = w.create_workspace(str(tmp_path / "workspace"), format=w.FORMAT_V2)
    yield handle
    if not handle._closed:
        handle.close()


def names(workspace, directory):
    return sorted(os.listdir(os.path.join(workspace.root, directory)))


@pytest.mark.parametrize(
    "fault,code,final",
    [
        ("short_write", "CHUNK_IO", False),
        ("file_fsync", "CHUNK_IO", False),
        ("link", "CHUNK_IO", False),
        ("directory_fsync", "CHUNK_ORPHANED_IO", True),
    ],
)
def test_injected_io_faults_leave_no_reference(v2, monkeypatch, fault, code, final):
    if v2 is None:
        return
    calls = []
    real_sync, real_write = k._sync, os.write

    def sync(fd):
        calls.append(fd)
        if (fault == "file_fsync" and len(calls) == 1) or (
            fault == "directory_fsync" and len(calls) == 2
        ):
            raise OSError(errno.EIO, "injected")
        real_sync(fd)

    def link(*args):
        raise OSError(errno.EIO, "injected")

    if fault == "short_write":
        monkeypatch.setattr(k.os, "write", lambda fd, view: 0)
    monkeypatch.setattr(k, "_sync", sync)
    if fault == "link":
        monkeypatch.setattr(k, "_link", link)
    identity = w.new_identity("chk")
    with pytest.raises(JobStoreError, match=code):
        k.write_chunk(v2, identity, b"x" * 100)
    monkeypatch.setattr(k.os, "write", real_write)
    assert names(v2, "staging") == []
    assert names(v2, "chunks") == ([identity + ".chunk"] if final else [])
