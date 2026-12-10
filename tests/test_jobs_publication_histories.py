"""S16 process histories: real SIGKILL cuts around preparation, validation, the
publication transaction and its reply; notification loss after a successful
return; independent snapshots; both publish/cancel orderings across processes.

Children are spawned interpreters that open their own workspace, claim their
own publisher and take their own fresh acceptances; no live handle crosses a
process boundary. Saved inputs use the labelled Arrow-free storage step and the
closing owner is SYNTHETIC_CLOSED_OWNER (see the probe); the member check is
ARROW_FREE_MEMBER_CHECK. SIGKILL cuts are real process deaths at named
protocol steps, not power-loss certificates.
"""

import json

import pytest

import _pietto_execution_publication_probe as probe
from _pietto_execution_jobs_probe import compiled_template, qualified
from _pietto_execution_jobs_probe import finish, kill, until
from pietto._project import project_job_capture as c
from pietto._project import project_job_publication as p
from pietto._project import project_job_store as s
from pietto._project import project_job_workspace as w
from _pietto_jobs_store_verification import verify_store

op = probe.op


READER = r"""
workspace, _none = attach(claim=False)
connection = workspace.use()
connection.execute("BEGIN")
before = connection.execute("SELECT count(*) FROM publication").fetchone()[0]
barrier("snapshot")
while not os.path.exists(config["go"]):
    time.sleep(0.05)
held = connection.execute("SELECT count(*) FROM publication").fetchone()[0]
connection.execute("COMMIT")
found = p.publication(workspace, config["job"], config["generation"])
protected = sorted(c.protected_chunks(workspace, config["job"]))
emit({"before": before, "held": held, "fresh": None if found is None else
    [found.checkpoint, found.extent, found.members, found.retention, found.operation],
    "protected": protected})
"""


CLAIM = r"""
workspace, _none = attach(claim=False)
try:
    publisher = s.claim_publisher(workspace, config["job"], operation=s.new_operation())
except w.JobStoreError as error:
    emit({"claim": str(error)})
else:
    if config.get("cancel"):
        s.cancel_job(publisher, operation=s.new_operation())
    emit({"claim": "CLAIMED", "epoch": publisher.epoch})
"""

PUBLISH = r"""
workspace, publisher = attach()
prepared = p.prepare_publication(publisher, acceptance(workspace),
    operation=s.new_operation())
result = p.publish_generation(publisher, prepared, operation=config["operation"])
emit({"observation": result.observation, "retention": prepared.retention})
"""


@pytest.fixture(scope="module")
def built(tmp_path_factory):
    return compiled_template(
        tmp_path_factory.mktemp("s16-process") / "small", entry="bundle"
    )


def ready(tmp_path, built):
    """A v6 store whose generation is complete and closed (not yet published);
    the parent then releases its own publisher and handle."""
    template, compiled = built
    workspace, job, publisher, binding, record, generation = probe.store(
        tmp_path / "workspace", template
    )
    session = probe.ordinary(publisher, generation, binding, [2, 2, 1])
    checkpoint = c.checkpoint_snapshot(workspace, job, generation).checkpoint
    config = probe.child_config(
        workspace, job, generation, compiled, session.attempt.identity, checkpoint
    )
    publisher.close()
    workspace.close()
    return config


def fresh(config):
    return w.open_workspace(config["workspace"], expected_identity=config["identity"])


def last(stdout):
    return json.loads(stdout.strip().splitlines()[-1])


def test_old_snapshot_sees_nothing_and_a_fresh_one_sees_everything(
    tmp_path, built, monkeypatch
):
    if not qualified(tmp_path):
        return
    probe.arrow_free(monkeypatch)
    config = ready(tmp_path, built)
    config.update(go=str(tmp_path / "go"))
    workspace = fresh(config)
    publisher = s.claim_publisher(workspace, config["job"], operation=op())
    reader = probe.child(READER, config)
    try:
        acceptance = p.accept_publication(
            workspace,
            config["job"],
            config["generation"],
            checkpoint=config["checkpoint"],
            closing=config["closing"],
            purpose="s16-parent",
            route="postgres_rows",
            isolation="stable",
            values=(1,),
            seconds=600,
            expected_pin=config["pin"],
            accepted_producer=config["producer"],
            accepted_compatibility=tuple(config["compatibility"]),
        )
        prepared = p.prepare_publication(publisher, acceptance, operation=op())
        until(reader, "snapshot")
        operation = op()
        p.publish_generation(publisher, prepared, operation=operation)
        open(config["go"], "x").close()
        seen = last(finish(reader))
    finally:
        if reader.poll() is None:
            kill(reader)
        publisher.close()
    try:
        found = p.publication(workspace, config["job"], config["generation"])
        assert found is not None
        # The held snapshot keeps its older view; a fresh one sees the whole record.
        assert (seen["before"], seen["held"]) == (0, 0)
        assert seen["fresh"] == [
            found.checkpoint,
            found.extent,
            found.members,
            found.retention,
            operation,
        ]
        members = {
            m.chunk
            for m in c.checkpoint_snapshot(
                workspace, config["job"], config["generation"]
            ).members
        }
        assert members <= set(seen["protected"])
    finally:
        workspace.close()


def test_publish_before_cancel_across_processes(tmp_path, built):
    if not qualified(tmp_path):
        return
    config = ready(tmp_path, built)
    config.update(operation=op())
    published = last(finish(probe.child(PUBLISH, config)))
    assert published["observation"] == "COMMITTED_THIS_CALL"
    cancelled = last(finish(probe.child(CLAIM, {**config, "cancel": True})))
    assert cancelled["claim"] == "CLAIMED"
    workspace = fresh(config)
    try:
        found = p.publication(workspace, config["job"], config["generation"])
        assert found is not None and found.operation == config["operation"]
        assert found.retention == published["retention"]
        assert s.job_record(workspace, config["job"]).state == "CANCELLED"
        publisher = s.claim_publisher(workspace, config["job"], operation=op())
        try:
            with pytest.raises(w.JobStoreError, match="RETENTION_PUBLISHED"):
                c.release_retention(publisher, found.retention, operation=op())
        finally:
            publisher.close()
        assert {
            m.chunk
            for m in c.checkpoint_snapshot(
                workspace, config["job"], config["generation"]
            ).members
        } <= c.protected_chunks(workspace, config["job"])
        verify_store(workspace)
    finally:
        workspace.close()
