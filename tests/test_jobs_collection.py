"""S17 v7 boundary, explicit retirement, protection roots and concurrent safe GC.

No database or Arrow: captures use ARROW_FREE_STORAGE_STEP frames through the
real claim, lease and publish path; closing owners are SYNTHETIC_CLOSED_OWNER;
S13/S15/S16 steps use their labelled Arrow-free replacements. Retirement,
fences, roots, leases, tombstones, unlinks, directory synchronization, removals
and the independent verifier run for real. Readers are real SnapshotReaders over
a binding-free StoredOutput (ARROW_FREE_READER: lease, fresh tombstone check and
raw member reads; IPC decoding is execution-profile evidence).
"""

import json
import os
import sqlite3
from typing import Any, cast
import time

import pytest

import _pietto_execution_runtime_probe as probe
from _pietto_execution_jobs_probe import compiled_template, qualified
from pietto._project import project_job_capture as c
from pietto._project import project_job_chunks as k
from pietto._project import project_job_collection as col
from pietto._project import project_job_store as s
from pietto._project import project_job_workspace as w
from _pietto_jobs_store_verification import verify_store

op = probe.op


@pytest.fixture(scope="module")
def built(tmp_path_factory):
    return compiled_template(tmp_path_factory.mktemp("s17") / "small", entry="bundle")


@pytest.fixture
def setup(tmp_path, built, monkeypatch):
    if not qualified(tmp_path):
        yield None
        return
    probe.arrow_free(monkeypatch)
    template, compiled = built
    workspace, job, publisher, binding, record, generation = probe.store(
        tmp_path / "workspace", template
    )
    runtime = probe.open_runtime(
        probe.setup_namespace(workspace=workspace), workers=3, connections=3
    )
    x = probe.setup_namespace(
        workspace=workspace,
        job=job,
        publisher=publisher,
        binding=binding,
        record=record,
        generation=generation,
        built=compiled,
        template=template,
        root=tmp_path,
        runtime=runtime,
    )
    yield x
    for opened in {id(runtime): runtime, id(x.runtime): x.runtime}.values():
        opened.close()
    for item in (x.publisher, x.workspace):
        if not item._closed:
            item.close()


def captured(x, sizes=(2, 1, 3), generation=None):
    """A complete capture under a granted admission; returns its generation."""
    generation = generation or x.generation
    session, admission = probe.grant_capture(
        x.runtime, x, x.publisher, generation, x.binding, list(sizes)
    )
    x.runtime.release(admission)
    return session


def collect(x, **quanta):
    return x.runtime.collect(**quanta)


def present(x, session=None, generation=None):
    snapshot = c.checkpoint_snapshot(x.workspace, x.job, generation or x.generation)
    names = set(os.listdir(os.path.join(x.workspace.root, "chunks")))
    return [m.file in names for m in snapshot.members]


def reader(x, snapshot):
    """ARROW_FREE_READER: a real SnapshotReader over a binding-free output."""
    output = c.StoredOutput(
        snapshot.job, snapshot.generation, snapshot.contract, snapshot.scheme, None
    )
    return c.SnapshotReader(x.workspace, snapshot, output)


def history(x):
    return {
        table: probe.rows(x.workspace, f"SELECT count(*) FROM {table}")[0][0]
        for table in (
            "chunk",
            "checkpoint",
            "checkpoint_member",
            "attempt",
            "operation",
        )
    }


# --- v7 boundary --------------------------------------------------------------


# --- retirement --------------------------------------------------------------


# --- protection roots ------------------------------------------------------------


def k_sink(handle):
    from pietto._project.project_job_sink import open_sink

    return open_sink(handle.root, expected_identity=handle.identity)


# --- the mandatory positive and its history ----------------------------------


# --- abandoned claims, aliases, foreign and missing objects --------------------


# --- injected cuts, resume and query ----------------------------------------------


# --- S14 old islands and live candidates ------------------------------------------


# --- product verifier over coordinated row damages ---------------------------------


def damaged(x, statement):
    """A copy of the store with one coordinated row damage (FKs off for the edit)."""
    copy = x.root / ("damage-" + w.new_identity("op")[3:11])
    copy.mkdir(mode=0o700)
    target = copy / "store.sqlite"
    with sqlite3.connect(target) as out:
        x.workspace.use().backup(out)
    out.close()
    connection = sqlite3.connect(target, isolation_level=None)
    connection.execute("PRAGMA foreign_keys = OFF")
    for sql, values in statement:
        connection.execute(sql, values)
    connection.close()
    return target


def verify_copy(x, target):
    """verify_store over the damaged copy through a minimal read-only handle."""
    connection = sqlite3.connect(target, isolation_level=None)
    handle = probe.setup_namespace(
        identity=x.workspace.identity,
        format=x.workspace.format,
        use=lambda: connection,
        _retired=False,
    )
    try:
        import _pietto_jobs_store_verification as v

        def read(_workspace, body):
            connection.execute("BEGIN")
            try:
                return body(connection)
            finally:
                connection.execute("ROLLBACK")

        original = v.read
        v.read = read
        try:
            return v.verify_store(cast(Any, handle))
        finally:
            v.read = original
    finally:
        connection.close()


# --- bounded passes, symlinks, storage failure, yielding and root races ----------


def probe_rows(x, sql):
    workspace = w.open_workspace(
        x.workspace.root, expected_identity=x.workspace.identity
    )
    try:
        return workspace.use().execute(sql).fetchone()[0]
    finally:
        workspace.close()


# --- pure models and the independent checker over a real core history -------------


def backup(x, name):
    target = x.root / (name + ".sqlite")
    with sqlite3.connect(target) as out:
        x.workspace.use().backup(out)
    out.close()
    return target


def units_of(runtime_, handles, data):
    vectors = {r[0]: json.loads(r[4]) for r in data["admission"]}
    units = {}
    for handle in handles:
        state = runtime_.query(handle)
        units[handle] = {
            "events": [list(e) for e in state.events],
            "vector": vectors.get(
                handle,
                dict.fromkeys(
                    ("connections", "workers", "memory", "durable", "operations"), 0
                ),
            ),
            "job": state.job,
            "generation": state.generation,
            "durable_cancel": state.durable_cancel,
            "settlement": state.settlement,
        }
    return units


def test_independent_checker_recomputes_a_core_history_and_names_each_damage(
    setup, monkeypatch
):
    import _pietto_execution_runtime_check as check

    x = setup
    if x is None:
        return
    x.publisher.close()
    opened = x.runtime
    handles = []
    jobs = {}

    def new_job(name):
        job_, publisher, _binding, _record, generation = probe.another_job(
            x.workspace, x.template
        )
        publisher.close()
        jobs[name] = (job_, generation)
        return job_, generation

    a_job, a_generation = x.job, x.generation
    b_job, b_generation = new_job("B")
    gate = probe.Gate()
    probe.PLANS[a_generation] = probe.Plan(1, 1)
    probe.PLANS[b_generation] = probe.Plan(1, gate, 1)
    handles.append(opened.submit(probe.unit(x, "CAPTURE", b_generation, b_job)))
    assert gate.entered.wait(60)
    handles.append(opened.submit(probe.unit(x, "CAPTURE")))
    assert opened.wait(handles[-1], 60).terminal == "COMPLETED"
    gate.released.set()
    assert opened.wait(handles[0], 60).terminal == "COMPLETED"
    snapshot = c.checkpoint_snapshot(x.workspace, a_job, a_generation)
    replay = opened.submit(
        probe.unit(
            x,
            "REPLAY",
            checkpoint=snapshot.checkpoint,
            extent=snapshot.frontier,
            rows=1,
            batch_rows=1,
        )
    )
    handles.append(replay)
    acked = set()
    while opened.query(replay).terminal is None:
        item = opened.take(replay, 1)
        if item is None or item.identity in acked:
            time.sleep(0.01)
            continue
        acked.add(item.identity)
        opened.ack(replay, item)
    assert opened.wait(replay, 60).terminal == "COMPLETED"
    closing = s.job_record(x.workspace, a_job).attempts[0].identity
    handles.append(
        opened.submit(
            probe.unit(x, "PUBLISH", checkpoint=snapshot.checkpoint, closing=closing)
        )
    )
    assert opened.wait(handles[-1], 60).terminal == "COMPLETED"
    c_job, c_generation = new_job("C")
    cancel_gate = probe.Gate()
    probe.PLANS[c_generation] = probe.Plan(1, cancel_gate)
    handles.append(opened.submit(probe.unit(x, "CAPTURE", c_generation, c_job)))
    assert cancel_gate.entered.wait(60)
    opened.cancel(handles[-1])
    assert opened.wait(handles[-1], 60).durable_cancel == "COMMITTED"
    # A killed producer: an attempt left open, then interrupted by a takeover.
    d_job, d_generation = new_job("D")
    publisher = s.claim_publisher(x.workspace, d_job, operation=op())
    _binding = s.bind_record(
        x.workspace,
        d_job,
        x.template,
        probe.rows(
            x.workspace,
            "SELECT binding FROM generation WHERE identity = ?",
            (d_generation,),
        )[0][0],
    )
    killed = s.open_attempt(publisher, d_generation, _binding, operation=op()).identity
    publisher.close()
    publisher = s.claim_publisher(x.workspace, d_job, operation=op())
    s.interrupt_attempt(publisher, killed, operation=op())
    publisher.close()
    # Reader before the decision, then retirement and collection of B.
    b_snapshot = c.checkpoint_snapshot(x.workspace, b_job, b_generation)
    held = reader(x, b_snapshot)
    reads = [(b_generation, time.monotonic_ns(), "READ")]
    held.close()
    publisher = s.claim_publisher(x.workspace, b_job, operation=op())
    col.retire_generation(publisher, b_generation, operation=op())
    publisher.close()
    assert opened.collect().decided
    decisions = [(b_generation, time.monotonic_ns())]
    # A cut: decided and unlinked, never observed by that incarnation.
    e_job, e_generation = new_job("E")
    probe.PLANS[e_generation] = probe.Plan(1)
    handles.append(opened.submit(probe.unit(x, "CAPTURE", e_generation, e_job)))
    assert opened.wait(handles[-1], 60).terminal == "COMPLETED"
    publisher = s.claim_publisher(x.workspace, e_job, operation=op())
    col.retire_generation(publisher, e_generation, operation=op())
    publisher.close()
    real_sync = k._sync
    monkeypatch.setattr(k, "_sync", lambda fd: (_ for _ in ()).throw(OSError(5, "EIO")))
    with pytest.raises(OSError):
        opened.collect()
    monkeypatch.setattr(k, "_sync", real_sync)
    cut_epoch = opened.owner.epoch
    cut_chunks = [
        r[0]
        for r in probe.rows(
            x.workspace,
            "SELECT chunk FROM tombstone WHERE generation = ?",
            (e_generation,),
        )
    ]
    first_units = units_of(opened, handles, check.load(backup(x, "interim")))
    opened.close()
    second = probe.open_runtime(x, workers=3, connections=3)
    x.runtime = second
    assert second.collect().resumed
    # A decided subject whose unlink failed: still present, not removed.
    f_job, f_generation = new_job("F")
    probe.PLANS[f_generation] = probe.Plan(1)
    f_handle = second.submit(probe.unit(x, "CAPTURE", f_generation, f_job))
    assert second.wait(f_handle, 60).terminal == "COMPLETED"
    publisher = s.claim_publisher(x.workspace, f_job, operation=op())
    col.retire_generation(publisher, f_generation, operation=op())
    publisher.close()
    real_unlink = k._unlink
    monkeypatch.setattr(
        k, "_unlink", lambda name, fd: (_ for _ in ()).throw(OSError(5, "EIO"))
    )
    with pytest.raises(OSError):
        second.collect()
    monkeypatch.setattr(k, "_unlink", real_unlink)
    data = check.load(backup(x, "final"))
    units = {**first_units, **units_of(second, [f_handle], data)}
    for handle in units:
        units[handle]["vector"] = {
            r[0]: json.loads(r[4]) for r in data["admission"]
        }.get(handle, units[handle]["vector"])
    evidence = {
        "data": data,
        "units": units,
        "policy": {
            "connections": 3,
            "workers": 3,
            "memory": 512 * 1024 * 1024,
            "durable": 64 * 1024 * 1024,
            "operations": 65536,
        },
        "files": check.inventory(x.workspace.root),
        "killed": [killed],
        "cut": ("K3_unlinked_before_sync", cut_epoch, cut_chunks),
        "acked": acked,
        "reads": reads,
        "decisions": decisions,
    }
    facts = check.check_all(evidence)
    assert facts["published"] == 1 and facts["retired"] == 3 and facts["removals"] >= 2
    rejected = {kind: check.rejects(kind, evidence) for kind in check.DAMAGES}
    assert len(rejected) == 13 and len(set(rejected.values())) == 12
    verify_store(x.workspace)
