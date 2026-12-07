"""S11 job store: specification, identities, publisher fence, history, damage."""

from dataclasses import asdict
from datetime import date, datetime
from decimal import Decimal
import json
import os
import sqlite3
from uuid import UUID

import pytest

from _pietto_execution_jobs_probe import (
    SENTINEL,
    compiled_template,
    owner_outcome,
    parameter_source,
    qualified,
    root_of,
    trust,
    typed_parameter_source,
)
from pietto._project import project_job_store as s
from pietto._project import project_job_workspace as w
from pietto._project.project_compiled_schema import MAX_DEPTH, CompiledError
from pietto._project.project_execution_binding_verification import atom
from pietto._project.project_execution_template import (
    BindingError,
    bind_values,
    describe_compiled_binding,
    named_values,
)
from _pietto_jobs_store_verification import verify_store
from pietto._project.project_job_workspace import JobStoreError
from _pietto_cli_python_route import python_route


@pytest.fixture(scope="module")
def built(tmp_path_factory):
    """Two-slot templates per tag: WHERE Int plus one seeded typed literal."""
    root = tmp_path_factory.mktemp("s11-templates")
    return {
        seed: compiled_template(root / str(i), seed=seed)
        for i, seed in enumerate(("True", "1", "1.5", '"seed"'))
    }


@pytest.fixture
def workspace(tmp_path):
    if not qualified(tmp_path):
        yield None
        return
    handle = w.create_workspace(str(tmp_path / "workspace"))
    yield handle
    handle.close()


def op():
    return s.new_operation()


def values_for(template, *choices):
    return tuple(
        (slot, choice[slot.tag]) for slot, choice in zip(template.slots, choices)
    )


A = {"Int": 5, "Bool": True, "Float": -0.0, "Text": ""}
B = {"Int": -(2**63), "Bool": False, "Float": 0.0, "Text": SENTINEL + "雪é😀 ? %s $1"}


def job_with_generation(workspace, template, choice=A, route="postgres_rows"):
    job = s.register_job(workspace, template, operation=op()).get("job")
    publisher = s.claim_publisher(workspace, job, operation=op())
    binding = bind_values(template, values_for(template, choice, choice))
    record = s.register_binding(publisher, binding, operation=op()).get("binding")
    generation = s.register_generation(
        publisher, record, binding, route=route, isolation="stable", operation=op()
    ).get("generation")
    return job, publisher, binding, record, generation


def test_live_and_loaded_entries_store_the_same_pinned_bytes_as_distinct_jobs(
    tmp_path, workspace
):
    if workspace is None:
        return
    from pietto._project.project_compiled_loading import load_compiled
    from pietto._project.project_execution_template import prepare_compiled_template

    live, built = compiled_template(tmp_path / "live")
    loaded = prepare_compiled_template(load_compiled(built.payload, **trust(built)))
    jobs = [
        s.register_job(workspace, t, operation=op()).get("job") for t in (live, loaded)
    ]
    assert len(set(jobs)) == 2
    for job in jobs:
        record = s.job_record(workspace, job)
        assert (record.pin, record.producer, record.compatibility) == (
            built.pin,
            built.producer,
            built.compatibility,
        )
        assert record.bundle_bytes == len(built.payload)
        assert (record.state, record.publisher_epoch, record.revision) == (
            "ACTIVE",
            0,
            1,
        )
        stored = w.read(
            workspace,
            lambda c: c.execute(
                "SELECT bundle FROM job WHERE identity = ?", (job,)
            ).fetchone()[0],
        )
        assert stored == built.payload
        fresh = s.load_job(workspace, job, **trust(built))
        root = root_of(fresh)
        assert root.expected_pin == built.pin and root is not root_of(live)


@pytest.mark.parametrize("seed", ("True", "1", "1.5", '"seed"'))
def test_typed_vectors_round_trip_a_b_a_with_fresh_bindings(built, tmp_path, seed):
    if not qualified(tmp_path):
        return
    template, build = built[seed]
    root = str(tmp_path / "workspace")
    workspace = w.create_workspace(root)
    identity = workspace.identity
    job = s.register_job(workspace, template, operation=op()).get("job")
    publisher = s.claim_publisher(workspace, job, operation=op())
    original = [bind_values(template, values_for(template, x, x)) for x in (A, B, A)]
    records = [
        s.register_binding(publisher, b, operation=op()).get("binding")
        for b in original
    ]
    assert len(set(records)) == 3
    publisher.close()
    workspace.close()
    reopened = w.open_workspace(root, expected_identity=identity)
    try:
        fresh_template = s.load_job(reopened, job, **trust(build))
        rebound = [s.bind_record(reopened, job, fresh_template, r) for r in records]
        for before, after in zip(original, rebound, strict=True):
            assert tuple(atom(v) for v in after.values) == tuple(
                atom(v) for v in before.values
            )
            assert tuple(atom(v) for v in after.arguments) == tuple(
                atom(v) for v in before.arguments
            )
        references = {b.instance_reference for b in original + rebound}
        assert len(references) == 6
        route = "postgres_rows"
        described = [
            json.dumps(
                {
                    k: v
                    for k, v in asdict(
                        describe_compiled_binding(b, route=route)
                    ).items()
                    if k != "binding_reference"
                },
                default=repr,
            )
            for b in rebound
        ]
        assert described[0] == described[2]
        if "Float" in [x.tag for x in template.slots]:
            assert [atom(v) for v in rebound[0].values] != [
                atom(v) for v in rebound[1].values
            ]
        assert verify_store(reopened)["bindings"] == 3
    finally:
        reopened.close()


def test_nested_generation_description_preserves_order_meaning_and_bundle_identity(
    tmp_path,
    monkeypatch,
):
    python_route(monkeypatch)
    import shutil

    import _pietto_execution_api as api
    import _pietto_execution_nested_oracle as oracle
    import pietto.execution as execution
    from pietto._project.project_compiled_schema import Address

    project = api.write_nested_unnest(tmp_path / "source", "C1_closed", oracle.LEAVES)
    query = execution.compile_query(
        project,
        module="main.pietto",
        kind="query",
        name="result",
        dialect="postgres",
        emission_contract="contract.json",
        literal_policy="preserve",
    )
    bundle = execution.export_bundle(query)
    shutil.rmtree(project)
    loaded = execution.load_bundle(
        bundle.payload,
        expected_pin=bundle.pin,
        accepted_producer=bundle.producer,
        accepted_compatibility=bundle.compatibility,
    )
    descriptions = []
    for current in (query, loaded):
        binding = bind_values(current._template, ())
        description = describe_compiled_binding(binding, route="postgres_rows")
        root = current._template.artifact.request.verification.completed.root
        exports = root.records[root.description.query].get("exports")
        assert all(type(address) is Address for address in exports)
        assert tuple(item[:3] for item in description.outputs) == (
            (0, "id", exports[0]),
            (1, "all_orders", exports[1]),
        )
        assert description.outputs[0][3:] == ("Int", "nullable", None)
        assert description.outputs[1][3:] == (
            "collection",
            "non_null",
            (
                (0, "id", "Int", "non_null", None),
                (1, "v", "Int", "nullable", None),
                (2, "k", "Int", "nullable", None),
                (3, "flag", "Bool", "nullable", None),
                (4, "note", "Text", "nullable", None),
                (5, "ratio", "Float", "nullable", None),
                (6, "price", "Decimal", "nullable", None),
                (7, "ship_day", "Date", "nullable", None),
                (
                    8,
                    "seen_at",
                    "Timestamp",
                    "nullable",
                    (
                        "timestamp",
                        "proleptic_gregorian",
                        "microsecond",
                        "absent",
                        (1000, 1, 1, 0, 0, 0, 0),
                        (9999, 12, 31, 23, 59, 59, 499999),
                    ),
                ),
                (9, "token", "UUID", "nullable", ("uuid", "big_endian", 16)),
            ),
        )
        descriptions.append(s._description(binding, "postgres_rows"))
    assert descriptions[0] == descriptions[1]


def test_signed_zero_and_bool_int_are_distinct_vectors(built, workspace):
    if workspace is None:
        return
    template, _ = built["1.5"]
    job = s.register_job(workspace, template, operation=op()).get("job")
    publisher = s.claim_publisher(workspace, job, operation=op())
    negative = bind_values(template, values_for(template, A, A))
    positive = bind_values(
        template, values_for(template, {**A, "Float": 0.0}, {**A, "Float": 0.0})
    )
    vectors = []
    for binding in (negative, positive):
        record = s.register_binding(publisher, binding, operation=op()).get("binding")
        vectors.append(
            w.read(
                workspace,
                lambda c, r=record: c.execute(
                    "SELECT vector FROM binding WHERE identity = ?", (r,)
                ).fetchone()[0],
            )
        )
    assert vectors[0] != vectors[1] and "-0x0.0p+0" in vectors[0]
    int_template, _ = built["1"]
    with pytest.raises(BindingError):
        bind_values(int_template, values_for(int_template, {**A, "Int": True}, A))
    bool_template, _ = built["True"]
    with pytest.raises(BindingError):
        bind_values(bool_template, values_for(bool_template, A, {**A, "Bool": 1}))


def test_illegal_or_foreign_bindings_do_not_mutate_the_job(built, tmp_path, workspace):
    if workspace is None:
        return
    template, _ = built["1"]
    other, _ = built["True"]
    job, publisher, binding, record, generation = job_with_generation(
        workspace, template
    )
    before = s.job_record(workspace, job)
    foreign = bind_values(other, values_for(other, A, A))
    with pytest.raises(JobStoreError, match="BINDING_ROOT"):
        s.register_binding(publisher, foreign, operation=op())
    changed = bind_values(template, values_for(template, B, B))
    with pytest.raises(JobStoreError, match="BINDING_VECTOR"):
        s.register_generation(
            publisher,
            record,
            changed,
            route="postgres_rows",
            isolation="stable",
            operation=op(),
        )
    with pytest.raises(JobStoreError, match="BINDING_VECTOR"):
        s.open_attempt(publisher, generation, changed, operation=op())
    # Route admissibility stays the S10 owner's own value-free category.
    with pytest.raises(BindingError, match="COMPILED_DESCRIPTION_ROUTE"):
        s.register_generation(
            publisher,
            record,
            binding,
            route="mysql_rows",
            isolation="stable",
            operation=op(),
        )
    with pytest.raises(BindingError):
        bind_values(template, values_for(template, {**A, "Int": 2**63}, A))
    after = s.job_record(workspace, job)
    assert after == before
    assert verify_store(workspace)["operations"] == len(before.operations)


def test_fresh_trust_inputs_and_separate_compatibility_dimensions(
    built, workspace, monkeypatch
):
    if workspace is None:
        return
    template, build = built["1"]
    job = s.register_job(workspace, template, operation=op()).get("job")
    good = trust(build)
    for change, category in (
        ({"expected_pin": "0" * 64}, "JOB_TRUST_INPUT"),
        ({"accepted_producer": "other"}, "JOB_TRUST_INPUT"),
        (
            {"accepted_compatibility": build.compatibility[:-1] + ("0" * 64,)},
            "JOB_TRUST_INPUT",
        ),
    ):
        with pytest.raises(JobStoreError, match=category):
            s.load_job(workspace, job, **{**good, **change})
    from pietto._project import project_compiled_loading

    real = project_compiled_loading.supported_compatibility
    monkeypatch.setattr(
        project_compiled_loading,
        "supported_compatibility",
        lambda: real()[:-1] + ("f" * 64,),
    )
    with pytest.raises(JobStoreError, match="JOB_COMPATIBILITY"):
        s.load_job(workspace, job, **good)
    monkeypatch.setattr(project_compiled_loading, "supported_compatibility", real)
    raw = w.read(
        workspace,
        lambda c: c.execute(
            "SELECT bundle FROM job WHERE identity = ?", (job,)
        ).fetchone()[0],
    )
    rewritten = raw.replace(build.producer.encode(), (build.producer + "x").encode(), 1)
    from pietto._project.project_compiled_schema import content_pin

    def store(bundle, pin):
        w.write(
            workspace,
            lambda c: c.execute(
                "UPDATE job SET bundle = ?, pin = ? WHERE identity = ?",
                (bundle, pin, job),
            ),
        )

    # Rewriting bytes alone: the S10 loader rejects the caller's pin.
    store(rewritten, build.pin)
    with pytest.raises(CompiledError, match="COMPILED_CONTENT_PIN"):
        s.load_job(workspace, job, **good)
    # Rewriting the colocated pin too: the stored copy is not a trust anchor.
    store(rewritten, content_pin(rewritten))
    with pytest.raises(JobStoreError, match="JOB_TRUST_INPUT"):
        s.load_job(workspace, job, **good)
    store(raw, build.pin)
    assert root_of(s.load_job(workspace, job, **good)).expected_pin == build.pin


def test_one_publisher_per_job_and_independent_jobs(built, workspace):
    if workspace is None:
        return
    template, _ = built["1"]
    first = s.register_job(workspace, template, operation=op()).get("job")
    second = s.register_job(workspace, template, operation=op()).get("job")
    holder = s.claim_publisher(workspace, first, operation=op())
    before = s.job_record(workspace, first)
    busy = op()
    with pytest.raises(JobStoreError, match="PUBLISHER_BUSY"):
        s.claim_publisher(workspace, first, operation=busy)
    assert s.query_operation(workspace, busy) is None
    assert s.job_record(workspace, first) == before
    other = s.claim_publisher(workspace, second, operation=op())
    assert (holder.epoch, other.epoch) == (1, 1)
    binding = bind_values(template, values_for(template, A, A))
    s.register_binding(other, binding, operation=op())
    holder.close()
    holder.close()
    again = s.claim_publisher(workspace, first, operation=op())
    assert again.epoch == 2 and again.instance != holder.instance
    lock = os.path.join(workspace.root, "locks", first + ".lock")
    assert not os.get_inheritable(again._fd)
    assert os.stat(lock).st_ino == os.fstat(again._fd).st_ino
    with pytest.raises(JobStoreError, match="JOB_UNKNOWN"):
        s.claim_publisher(workspace, w.new_identity("job"), operation=op())
    assert sorted(os.listdir(os.path.join(workspace.root, "locks"))) == sorted(
        [first + ".lock", second + ".lock"]
    )


def test_stale_epoch_is_rejected_at_the_write_boundary(built, workspace):
    if workspace is None:
        return
    template, _ = built["1"]
    job, old, binding, record, generation = job_with_generation(workspace, template)
    # A direct same-user edit removes the lock file; this bypasses OS exclusion,
    # but the durable epoch still fences the database write boundary.
    os.unlink(os.path.join(workspace.root, "locks", job + ".lock"))
    new = s.claim_publisher(workspace, job, operation=op())
    assert new.epoch == old.epoch + 1
    before = s.job_record(workspace, job)
    for call in (
        lambda: s.register_binding(old, binding, operation=op()),
        lambda: s.register_generation(
            old,
            record,
            binding,
            route="postgres_rows",
            isolation="stable",
            operation=op(),
        ),
        lambda: s.open_attempt(old, generation, binding, operation=op()),
        lambda: s.cancel_job(old, operation=op()),
    ):
        with pytest.raises(JobStoreError, match="PUBLISHER_STALE"):
            call()
    assert s.job_record(workspace, job) == before
    attempt = s.open_attempt(new, generation, binding, operation=op())
    with pytest.raises(JobStoreError, match="ATTEMPT_PUBLISHER"):
        s.record_not_executed(old, attempt, operation=op())
    new.revision -= 1
    with pytest.raises(JobStoreError, match="PUBLISHER_REVISION"):
        s.record_not_executed(new, attempt, operation=op())
    new.revision += 1
    forged = s.Publisher(
        workspace, job, new.epoch, w.new_identity("pub"), new.revision, os.dup(new._fd)
    )
    with pytest.raises(JobStoreError, match="PUBLISHER_STALE"):
        s.record_not_executed(
            forged,
            s.AttemptHandle(
                forged,
                attempt.identity,
                generation,
                1,
                "postgres_rows",
                "stable",
                binding,
            ),
            operation=op(),
        )
    forged.close()
    s.record_not_executed(new, attempt, operation=op())
    verify_store(workspace)


def test_handle_lifetime_and_wrong_owner(built, tmp_path, workspace):
    if workspace is None:
        return
    template, _ = built["1"]
    job, publisher, binding, record, generation = job_with_generation(
        workspace, template
    )
    other_job, other, other_binding, _, other_generation = job_with_generation(
        workspace, template
    )
    attempt = s.open_attempt(other, other_generation, other_binding, operation=op())
    with pytest.raises(JobStoreError, match="ATTEMPT_PUBLISHER"):
        s.record_not_executed(publisher, attempt, operation=op())
    with pytest.raises(JobStoreError, match="GENERATION_UNKNOWN"):
        s.open_attempt(publisher, other_generation, binding, operation=op())
    with pytest.raises(JobStoreError, match="BINDING_UNKNOWN"):
        s.bind_record(workspace, other_job, template, record)
    owner = owner_outcome(binding)
    with pytest.raises(JobStoreError, match="ATTEMPT_OWNER"):
        s.record_attempt(other, attempt, owner, operation=op())
    publisher.close()
    with pytest.raises(JobStoreError, match="PUBLISHER_CLOSED"):
        s.cancel_job(publisher, operation=op())
    publisher._pid = -1
    with pytest.raises(JobStoreError, match="PUBLISHER_FOREIGN_PROCESS"):
        s.cancel_job(publisher, operation=op())
    publisher._pid = os.getpid()


def test_operation_identity_replay_conflict_and_query(built, workspace):
    if workspace is None:
        return
    template, _ = built["1"]
    operation = op()
    first = s.register_job(workspace, template, operation=operation)
    replay = s.register_job(workspace, template, operation=operation)
    assert first.observation == "COMMITTED_THIS_CALL"
    assert replay.observation == "PREVIOUSLY_COMMITTED"
    assert (replay.job, replay.sequence, replay.result) == (
        first.job,
        first.sequence,
        first.result,
    )
    queried = s.query_operation(workspace, operation)
    assert queried is not None and queried.observation == "QUERIED"
    assert (queried.job, queried.result) == (first.job, first.result)
    other, _ = built["True"]
    with pytest.raises(JobStoreError, match="OPERATION_CONFLICT"):
        s.register_job(workspace, other, operation=operation)
    publisher = s.claim_publisher(workspace, first.job, operation=op())
    with pytest.raises(JobStoreError, match="OPERATION_CONFLICT"):
        s.cancel_job(publisher, operation=operation)
    a = bind_values(template, values_for(template, A, A))
    b = bind_values(template, values_for(template, B, B))
    binding_operation = op()
    s.register_binding(publisher, a, operation=binding_operation)
    with pytest.raises(JobStoreError, match="OPERATION_CONFLICT"):
        s.register_binding(publisher, b, operation=binding_operation)
    claim = op()
    publisher.close()
    again = s.claim_publisher(workspace, first.job, operation=claim)
    again.close()
    with pytest.raises(JobStoreError, match="PUBLISHER_CLAIM_REPLAYED"):
        s.claim_publisher(workspace, first.job, operation=claim)
    assert s.query_operation(workspace, op()) is None
    for bad in ("op-1", "job-" + "0" * 32, None, "op-" + "G" * 32):
        with pytest.raises(JobStoreError, match="OPERATION_IDENTITY"):
            s.query_operation(workspace, bad)  # type: ignore[arg-type]
    assert len(s.job_record(workspace, first.job).operations) == 4
    verify_store(workspace)


@pytest.mark.parametrize("injection", ["before_commit", "after_commit"])
def test_injected_ambiguous_commit_has_zero_or_one_queryable_effect(
    built, tmp_path, monkeypatch, injection
):
    if not qualified(tmp_path):
        return
    template, _ = built["1"]
    root = str(tmp_path / "workspace")
    workspace = w.create_workspace(root)
    identity = workspace.identity
    real = w.commit

    def injected(connection):
        # Explicit application fault injection, not an observed device failure.
        if injection == "after_commit":
            real(connection)
        raise sqlite3.OperationalError("injected disk I/O error")

    operation = op()
    monkeypatch.setattr(w, "commit", injected)
    with pytest.raises(JobStoreError, match="STORE_COMMIT_UNKNOWN"):
        s.register_job(workspace, template, operation=operation)
    with pytest.raises(JobStoreError, match="WORKSPACE_RETIRED"):
        s.query_operation(workspace, operation)
    workspace.close()
    monkeypatch.setattr(w, "commit", real)
    fresh = w.open_workspace(root, expected_identity=identity)
    try:
        queried = s.query_operation(fresh, operation)
        jobs = w.read(
            fresh, lambda c: c.execute("SELECT count(*) FROM job").fetchone()[0]
        )
        if injection == "before_commit":
            assert queried is None and jobs == 0
        else:
            assert queried is not None and queried.observation == "QUERIED"
            assert jobs == 1
        verify_store(fresh)
    finally:
        fresh.close()


def test_layered_history_keeps_unknown_beside_later_attempts(built, workspace):
    if workspace is None:
        return
    template, _ = built["1"]
    job, first, binding, record, generation = job_with_generation(workspace, template)
    interrupted = s.open_attempt(first, generation, binding, operation=op())
    with pytest.raises(JobStoreError, match="ATTEMPT_OPEN"):
        s.open_attempt(first, generation, binding, operation=op())
    first.close()
    second = s.claim_publisher(workspace, job, operation=op())
    with pytest.raises(JobStoreError, match="ATTEMPT_PUBLISHER"):
        s.record_not_executed(second, interrupted, operation=op())
    s.interrupt_attempt(second, interrupted.identity, operation=op())
    with pytest.raises(JobStoreError, match="ATTEMPT_TERMINAL"):
        s.interrupt_attempt(second, interrupted.identity, operation=op())
    fresh = s.bind_record(workspace, job, template, record)
    owner_attempt = s.open_attempt(second, generation, fresh, operation=op())
    with pytest.raises(JobStoreError, match="ATTEMPT_PUBLISHER"):
        s.interrupt_attempt(second, owner_attempt.identity, operation=op())
    with pytest.raises(JobStoreError, match="ATTEMPT_OWNER"):
        s.record_attempt(second, owner_attempt, owner_outcome(binding), operation=op())
    owner = owner_outcome(fresh, password=SENTINEL + "-password", connect=True)
    recorded = s.record_attempt(second, owner_attempt, owner, operation=op())
    assert recorded.get("kind") == "OUTCOME"
    with pytest.raises(JobStoreError, match="ATTEMPT_TERMINAL"):
        s.interrupt_attempt(second, owner_attempt.identity, operation=op())
    history = s.job_record(workspace, job)
    assert [
        (a.ordinal, a.publisher_epoch, a.terminal, a.terminal_epoch)
        for a in history.attempts
    ] == [
        (1, 1, "INTERRUPTED", 2),
        (2, 2, "OUTCOME", 2),
    ]
    old, new = (dict(a.outcome or ()) for a in history.attempts)
    assert old == s.INTERRUPTED
    assert (
        new["source"],
        new["transaction"],
        new["cleanup"],
        new["local_durable_result"],
    ) == (
        "FAILED",
        "NOT_STARTED",
        "CLOSED",
        "NOT_IMPLEMENTED",
    )
    assert new["remote_source_use_end"] == "REMOTE_QUIESCENCE_UNCONFIRMED"
    assert new["binding_reference"] == fresh.instance_reference
    assert verify_store(workspace)["terminals"] == 2


@pytest.mark.parametrize("route", ["postgres_rows", "postgres_adbc", "mysql_rows"])
def test_every_route_owner_records_its_exact_closed_layers(tmp_path, built, route):
    """Each route closes with its own cleanup vocabulary; an open owner refuses."""
    if not qualified(tmp_path):
        return
    from pietto._project.project_execution import compiled_attempt_outcome

    if route == "mysql_rows":
        template, _ = compiled_template(tmp_path / "mysql", target="mysql")
    else:
        template, _ = built["1"]
    workspace = w.create_workspace(str(tmp_path / "workspace"))
    try:
        job, publisher, binding, _record, generation = job_with_generation(
            workspace, template, route=route
        )
        attempt = s.open_attempt(publisher, generation, binding, operation=op())
        owner = owner_outcome(binding, route=route)
        owner._closed = False
        with pytest.raises(JobStoreError, match="ATTEMPT_OWNER_OPEN"):
            s.record_attempt(publisher, attempt, owner, operation=op())
        owner._closed = True
        s.record_attempt(publisher, attempt, owner, operation=op())
        (stored,) = s.job_record(workspace, job).attempts
        assert {
            k: list(v) if type(v) is tuple else v for k, v in (stored.outcome or ())
        } == json.loads(json.dumps(asdict(compiled_attempt_outcome(owner))))
        verify_store(workspace)
    finally:
        workspace.close()


def test_cancellation_forbids_new_work_but_not_truthful_terminals(built, workspace):
    if workspace is None:
        return
    template, _ = built["1"]
    job, publisher, binding, record, generation = job_with_generation(
        workspace, template
    )
    attempt = s.open_attempt(publisher, generation, binding, operation=op())
    cancelled = s.cancel_job(publisher, operation=op())
    assert dict(cancelled.result) == {
        "revision": cancelled.get("revision"),
        "state": "CANCELLED",
    }
    for call in (
        lambda: s.register_binding(publisher, binding, operation=op()),
        lambda: s.register_generation(
            publisher,
            record,
            binding,
            route="postgres_rows",
            isolation="stable",
            operation=op(),
        ),
        lambda: s.open_attempt(publisher, generation, binding, operation=op()),
        lambda: s.cancel_job(publisher, operation=op()),
    ):
        with pytest.raises(JobStoreError, match="JOB_STATE"):
            call()
    s.record_attempt(publisher, attempt, owner_outcome(binding), operation=op())
    publisher.close()
    later = s.claim_publisher(workspace, job, operation=op())
    with pytest.raises(JobStoreError, match="JOB_STATE"):
        s.open_attempt(later, generation, binding, operation=op())
    record_state = s.job_record(workspace, job)
    assert record_state.state == "CANCELLED" and record_state.publisher_epoch == 2
    verify_store(workspace)


def tamper(root, *statements):
    raw = sqlite3.connect(os.path.join(root, "store.sqlite"), isolation_level=None)
    try:
        raw.execute("PRAGMA foreign_keys = OFF")
        raw.execute("PRAGMA ignore_check_constraints = ON")
        for statement, parameters in statements:
            raw.execute(statement, parameters)
    finally:
        raw.close()


def build_history(workspace, template):
    job, publisher, binding, record, generation = job_with_generation(
        workspace, template
    )
    attempt = s.open_attempt(publisher, generation, binding, operation=op())
    s.record_attempt(publisher, attempt, owner_outcome(binding), operation=op())
    other = s.register_job(workspace, template, operation=op()).get("job")
    publisher.close()
    return job, other, record, generation, attempt.identity


@pytest.mark.parametrize(
    "damage,category",
    [
        ("epoch_without_claim", "JOB_STATE"),
        ("revision", "JOB_STATE"),
        ("state", "JOB_STATE|INTEGRITY"),
        ("generation_job", "INTEGRITY"),
        ("attempt_epoch", "ATTEMPT_HISTORY"),
        ("terminal_only", "TERMINAL_HISTORY"),
        ("missing_history", "OPERATION_SEQUENCE"),
        ("pin", "JOB_BUNDLE"),
        ("vector_reencoded_tag", "BINDING_VECTOR|BINDING_HISTORY"),
        ("description_swapped_slots", "GENERATION_DESCRIPTION|GENERATION_HISTORY"),
        ("duplicate_terminal_kind", "TERMINAL_HISTORY"),
    ],
)
def test_independent_checker_rejects_damage(tmp_path, built, damage, category):
    if not qualified(tmp_path):
        return
    template, _ = built["1"]
    root = str(tmp_path / "workspace")
    workspace = w.create_workspace(root)
    identity = workspace.identity
    job, other, record, generation, attempt = build_history(workspace, template)
    workspace.close()
    statements = {
        "epoch_without_claim": (
            "UPDATE job SET publisher_epoch = publisher_epoch + 1 WHERE identity = ?",
            (job,),
        ),
        "revision": (
            "UPDATE job SET revision = revision + 1 WHERE identity = ?",
            (job,),
        ),
        "state": ("UPDATE job SET state = 'PAUSED' WHERE identity = ?", (job,)),
        "generation_job": (
            "UPDATE generation SET job = ? WHERE identity = ?",
            (other, generation),
        ),
        "attempt_epoch": (
            "UPDATE attempt SET publisher_epoch = 2 WHERE identity = ?",
            (attempt,),
        ),
        "terminal_only": (
            'UPDATE attempt_terminal SET outcome = replace(outcome, \'"transaction":"NOT_STARTED"\', \'"transaction":"COMMIT_ACK"\') WHERE attempt = ?',
            (attempt,),
        ),
        "missing_history": ("DELETE FROM operation WHERE sequence = 3", ()),
        "pin": ("UPDATE job SET pin = ? WHERE identity = ?", ("0" * 64, job)),
        "vector_reencoded_tag": (
            'UPDATE binding SET vector = replace(vector, \'["Int","5"]\', \'["Bool",true]\') WHERE identity = ?',
            (record,),
        ),
        "description_swapped_slots": (
            "UPDATE generation SET description = replace(description, '\"Int\"', '\"Text\"') WHERE identity = ?",
            (generation,),
        ),
        "duplicate_terminal_kind": (
            "UPDATE attempt_terminal SET kind = 'INTERRUPTED' WHERE attempt = ?",
            (attempt,),
        ),
    }
    tamper(root, statements[damage])
    try:
        reopened = w.open_workspace(root, expected_identity=identity)
    except JobStoreError as error:
        assert str(error) == "WORKSPACE_SCHEMA"
        return
    try:
        with pytest.raises(JobStoreError, match="STORE_INVARIANT_(" + category + ")"):
            verify_store(reopened)
    finally:
        reopened.close()


def test_coordinated_reencoding_needs_the_independent_literal_oracle(tmp_path, built):
    """A consistent rewrite of vector AND history passes structural checks; only the
    frozen literal oracle (not the store's decoder) detects the changed value."""
    if not qualified(tmp_path):
        return
    template, _ = built["1"]
    root = str(tmp_path / "workspace")
    workspace = w.create_workspace(root)
    identity = workspace.identity
    job, other, record, generation, attempt = build_history(workspace, template)
    workspace.close()
    tamper(
        root,
        (
            'UPDATE binding SET vector = replace(vector, \'["Int","5"]\', \'["Int","6"]\')',
            (),
        ),
        (
            "UPDATE operation SET request = replace(request, ?, ?)",
            ('[\\"Int\\",\\"5\\"]', '[\\"Int\\",\\"6\\"]'),
        ),
    )
    reopened = w.open_workspace(root, expected_identity=identity)
    try:
        verify_store(reopened)
        rebound = s.bind_record(reopened, job, template, record)
        oracle = tuple(A[slot.tag] for slot in template.slots)
        assert tuple(atom(v) for v in rebound.values) != tuple(atom(v) for v in oracle)
    finally:
        reopened.close()


def test_damaged_stored_vector_is_a_typed_refusal(tmp_path, built):
    if not qualified(tmp_path):
        return
    template, _ = built["1"]
    root = str(tmp_path / "workspace")
    workspace = w.create_workspace(root)
    identity = workspace.identity
    job, other, record, generation, attempt = build_history(workspace, template)
    workspace.close()
    for damaged in ('[["Int","05"],["Int","5"]]', "not-json", '[["Int"]]'):
        tamper(
            root,
            ("UPDATE binding SET vector = ? WHERE identity = ?", (damaged, record)),
        )
        reopened = w.open_workspace(root, expected_identity=identity)
        try:
            with pytest.raises(JobStoreError, match="BINDING_VECTOR"):
                s.bind_record(reopened, job, template, record)
        finally:
            reopened.close()


def test_rows_nested_past_the_store_bound_read_as_rows_that_are_not_json(
    tmp_path, built
):
    """No row the store writes nests deeper than MAX_DEPTH levels. Each reader
    refuses a deeper row before json decodes it, as it refuses a row that is
    not JSON, so json's recursion limit, which differs between interpreters,
    decides neither whether a row reads nor what escapes the store."""

    def arrays(depth: int) -> str:
        # Beside a string of brackets, so the row has more brackets than levels.
        return '["[{",' + "[" * (depth - 1) + "]" * (depth - 1) + "]"

    def objects(depth: int) -> str:
        nested = '{"a":' * (depth - 2) + "{}" + "}" * (depth - 2)
        return '{"job":"[{","x":' + nested + "}"

    assert s._pairs(objects(MAX_DEPTH))[0] == ("job", "[{")
    for row in ("not json", objects(MAX_DEPTH + 1), objects(100_000)):
        with pytest.raises(json.JSONDecodeError):
            s._pairs(row)
    if not qualified(tmp_path):
        return
    template, build = built["1"]
    root = str(tmp_path / "workspace")
    workspace = w.create_workspace(root)
    identity = workspace.identity
    operation = op()
    job = s.register_job(workspace, template, operation=operation).get("job")
    publisher = s.claim_publisher(workspace, job, operation=op())
    binding = bind_values(template, values_for(template, A, A))
    record = s.register_binding(publisher, binding, operation=op()).get("binding")
    publisher.close()
    workspace.close()
    cells = {
        "request": ("operation", "request", operation),
        "result": ("operation", "result", operation),
        "compatibility": ("job", "compatibility", job),
        "vector": ("binding", "vector", record),
    }
    raw = sqlite3.connect(os.path.join(root, "store.sqlite"))
    try:
        stored = {
            name: raw.execute(
                f"SELECT {column} FROM {table} WHERE identity = ?", (key,)
            ).fetchone()[0]
            for name, (table, column, key) in cells.items()
        }
    finally:
        raw.close()
    caller = s.register_job_request(template)

    def outcomes(rows: dict[str, str], request: dict = caller) -> list[str]:
        changed = {**stored, **rows}
        tamper(
            root,
            *(
                (
                    f"UPDATE {table} SET {column} = ? WHERE identity = ?",
                    (changed[name], key),
                )
                for name, (table, column, key) in cells.items()
            ),
        )
        reopened = w.open_workspace(root, expected_identity=identity)
        seen = []
        try:
            for read in (
                lambda: s.query_operation(
                    reopened,
                    operation,
                    expected_kind="register_job",
                    expected_request=request,
                ),
                lambda: s.query_operation(reopened, operation),
                lambda: s.job_record(reopened, job),
                lambda: s.load_job(reopened, job, **trust(build)),
                lambda: s.bind_record(reopened, job, template, record),
            ):
                try:
                    read()
                    seen.append("read")
                except JobStoreError as error:
                    seen.append(str(error))
                except json.JSONDecodeError:
                    seen.append("not JSON")
        finally:
            reopened.close()
        return seen

    def rounds(depth: int | None) -> list[list[str]]:
        """The outcomes with the request, compatibility and vector rows nested
        `depth` levels (None: not JSON), then with the result row."""
        first: dict[str, str]
        if depth is None:
            first = dict.fromkeys(("request", "compatibility", "vector"), "not json")
            return [outcomes(first), outcomes({"result": "not json"})]
        text = '{"bytes":0,"compatibility":' + arrays(depth - 1)
        text += ',"pin":"","producer":""}'
        first = {"request": text, "compatibility": arrays(depth)}
        first["vector"] = arrays(depth)
        # The caller request that the request row records, where json can
        # build one; the readers must refuse even that match past the bound.
        expected = json.loads(text) if depth < 1000 else caller
        return [outcomes(first, expected), outcomes({"result": objects(depth)})]

    unreadable = rounds(None)
    assert unreadable == [
        ["OPERATION_CONFLICT", "read", "not JSON", "not JSON", "BINDING_VECTOR"],
        ["not JSON", "not JSON", "not JSON", "read", "read"],
    ]
    assert rounds(MAX_DEPTH) == [
        ["read", "read", "read", "JOB_COMPATIBILITY", "BINDING_VECTOR"],
        ["read", "read", "read", "read", "read"],
    ]
    for depth in (MAX_DEPTH + 1, 100_000):
        assert rounds(depth) == unreadable


def test_protected_values_and_credentials_stay_confined(tmp_path, built):
    if not qualified(tmp_path):
        return
    template, _ = built['"seed"']
    root = tmp_path / "workspace"
    workspace = w.create_workspace(str(root))
    seen = []
    job, publisher, binding, record, generation = job_with_generation(
        workspace, template, choice=B
    )
    attempt = s.open_attempt(publisher, generation, binding, operation=op())
    password = SENTINEL + "-credential"
    owner = owner_outcome(binding, password=password, connect=True)
    seen.append(s.record_attempt(publisher, attempt, owner, operation=op()))
    for call in (
        lambda: s.register_binding(
            publisher,
            bind_values(template, values_for(template, B, {**B, "Int": 2**63})),
            operation=op(),
        ),
        lambda: s.load_job(
            workspace,
            job,
            expected_pin="0" * 64,
            accepted_producer="x",
            accepted_compatibility=(),
        ),
    ):
        try:
            call()
        except (JobStoreError, BindingError) as error:
            seen.append(error)
    seen += [
        workspace,
        publisher,
        attempt,
        s.job_record(workspace, job),
        s.query_operation(workspace, seen[0].operation),
    ]
    for item in seen:
        assert SENTINEL not in repr(item) and SENTINEL not in str(item)
    publisher.close()
    workspace.close()
    contents = {
        p.relative_to(root).as_posix(): p.read_bytes()
        for p in root.rglob("*")
        if p.is_file()
    }
    assert set(contents) == {
        "store.sqlite",
        "workspace.json",
        "locks/" + job + ".lock",
    }
    assert SENTINEL.encode() in contents["store.sqlite"]
    assert password.encode() not in contents["store.sqlite"]
    assert all(
        SENTINEL.encode() not in v for k, v in contents.items() if k != "store.sqlite"
    )


def test_record_and_size_bounds_fail_closed(built, workspace, monkeypatch):
    if workspace is None:
        return
    template, _ = built["1"]
    monkeypatch.setattr(s, "LIMITS", {**s.LIMITS, "job": 1})
    s.register_job(workspace, template, operation=op())
    with pytest.raises(JobStoreError, match="STORE_LIMIT"):
        s.register_job(workspace, template, operation=op())
    monkeypatch.setattr(s, "LIMITS", {**s.LIMITS, "job": 3})
    job, publisher, binding, record, generation = job_with_generation(
        workspace, template
    )
    monkeypatch.setattr(s, "MAX_ATTEMPT_ORDINAL", 1)
    first = s.open_attempt(publisher, generation, binding, operation=op())
    s.record_not_executed(publisher, first, operation=op())
    with pytest.raises(JobStoreError, match="STORE_LIMIT"):
        s.open_attempt(publisher, generation, binding, operation=op())
    monkeypatch.setattr(s, "MAX_VECTOR_BYTES", 4)
    with pytest.raises(JobStoreError, match="BINDING_VECTOR"):
        s.register_binding(publisher, binding, operation=op())
    before = s.job_record(workspace, job)
    monkeypatch.setattr(w, "CONTROL_RESERVE", workspace.budget)
    with pytest.raises(JobStoreError, match="WORKSPACE_BUDGET"):
        s.register_job(workspace, template, operation=op())
    assert s.job_record(workspace, job) == before


SAVED = {"low": 1, "scale": -0.0, "note": None, "flag": True}


@pytest.fixture(scope="module")
def header(tmp_path_factory):
    """A loaded template whose entry query declares Int, Float, Text, Bool."""
    root = tmp_path_factory.mktemp("s11-parameters") / "header"
    return compiled_template(root, source=parameter_source(), entry="bundle")


def parameterized_generation(workspace, template, parameters=SAVED, job=None):
    if job is None:
        job = s.register_job(workspace, template, operation=op()).get("job")
    publisher = s.claim_publisher(workspace, job, operation=op())
    binding = bind_values(template, (), named_values(template, parameters))
    record = s.register_binding(publisher, binding, operation=op()).get("binding")
    generation = s.register_generation(
        publisher,
        record,
        binding,
        route="postgres_rows",
        isolation="stable",
        operation=op(),
    ).get("generation")
    publisher.close()
    return job, binding, record, generation


def test_a_binding_with_parameters_stores_typed_values_and_their_description(
    header, workspace
):
    """v2 binding vector and the "parameter" description interface; NULL keeps
    its declared tag and a new binding of the same job may name new values."""
    if workspace is None:
        return
    template, built = header
    job, binding, record, generation = parameterized_generation(workspace, template)
    vector = (
        workspace.use()
        .execute("SELECT vector FROM binding WHERE identity = ?", (record,))
        .fetchone()[0]
    )
    assert vector == (
        '{"format":"pietto.binding-vector.v2","parameters":[["Int","1"],'
        '["Float","-0x0.0p+0"],["Text",null],["Bool",true]],"slots":[]}'
    )
    description = describe_compiled_binding(binding, route="postgres_rows")
    assert description.interfaces[-1] == ("parameter", 1)
    assert [(p[1], p[2], p[3], p[4]) for p in description.parameters] == [
        ("low", "Int", False, ((0, 1),)),
        ("scale", "Float", True, ((1, 2),)),
        ("note", "Text", True, ((2, 3),)),
        ("flag", "Bool", True, ((3, 4),)),
    ]
    stored = json.loads(
        workspace.use()
        .execute("SELECT description FROM generation WHERE identity = ?", (generation,))
        .fetchone()[0]
    )
    assert [name for name, _ in stored][-1] == "parameters"
    rebound = s.bind_record(workspace, job, template, record)
    assert tuple(atom(v) for v in rebound.parameters) == tuple(
        atom(v) for v in SAVED.values()
    )
    # A new binding of the same job may use new values; each keeps its own.
    changed = {**SAVED, "scale": 0.0, "note": "x"}
    _job, other, other_record, _generation = parameterized_generation(
        workspace, template, changed, job
    )
    assert s.bind_record(workspace, job, template, other_record).parameters == (
        1,
        0.0,
        "x",
        True,
    )
    with pytest.raises(JobStoreError, match="^BINDING_VECTOR$"):
        s.restated(template, rebound, (), changed)
    s.restated(template, rebound, (), dict(SAVED))
    verify_store(workspace)


def _v2(parameters):
    return (
        '{"format":"pietto.binding-vector.v2","parameters":'
        + parameters
        + ',"slots":[]}'
    )


@pytest.mark.parametrize(
    "damaged",
    (
        # The v1 list shape for a job whose bundle declares parameters.
        "[]",
        _v2('[["Int","1"],["Float","0x0.0p+0"],["Text",null],["Int","1"]]'),
        _v2('[["Int",null],["Float","-0x0.0p+0"],["Text",null],["Bool",true]]'),
        _v2('[["Int","1"],["Float","-0x0.0p+0"],["Bool",null],["Bool",true]]'),
        _v2('[["Int","1"],["Float","-0x0.0p+0"],["Text",null]]'),
        _v2('[["Int","1"],["Float","-0x0.0p+0"],["Text",null],["Bool",true]]').replace(
            "v2", "v3"
        ),
    ),
    ids=("v1_shape", "bool_as_int", "null_not_null", "null_other_tag", "short", "v3"),
)
def test_a_damaged_parameter_vector_is_a_typed_refusal(tmp_path, header, damaged):
    """Valid-looking stored values that do not match the bundle's own header
    are refused by the rebinding and by the independent checker."""
    if not qualified(tmp_path):
        return
    template, _ = header
    root = str(tmp_path / "workspace")
    workspace = w.create_workspace(root)
    identity = workspace.identity
    job, _binding, record, _generation = parameterized_generation(workspace, template)
    workspace.close()
    tamper(
        root, ("UPDATE binding SET vector = ? WHERE identity = ?", (damaged, record))
    )
    reopened = w.open_workspace(root, expected_identity=identity)
    try:
        with pytest.raises(JobStoreError, match="^BINDING_VECTOR$"):
            s.bind_record(reopened, job, template, record)
        with pytest.raises(
            JobStoreError, match="STORE_INVARIANT_(BINDING_VECTOR|BINDING_HISTORY)"
        ):
            verify_store(reopened)
    finally:
        reopened.close()


FULL = '[["output",1],["meaning",1],["guard",1],["occurrence",1],["parameter",1]]'


@pytest.mark.parametrize(
    "table,column,old,new,category",
    (
        # A NUL is a valid scalar but no PostgreSQL Text value.
        ("binding", "vector", '["Text",null]', '["Text","\\u0000"]', "BINDING_VECTOR"),
        (
            "generation",
            "description",
            '["interfaces",' + FULL + "]",
            '["interfaces",[["parameter",1]]]',
            "GENERATION_DESCRIPTION",
        ),
        (
            "generation",
            "description",
            '["interfaces",' + FULL + "]",
            '["interfaces",' + FULL + '],["interfaces",' + FULL + "]",
            "GENERATION_DESCRIPTION",
        ),
    ),
    ids=("postgres_text_nul", "interfaces_cut", "member_twice"),
)
def test_a_consistent_rewrite_of_a_parameterized_binding_is_refused(
    tmp_path, header, table, column, old, new, category
):
    """A stored value or description rewritten together with the request
    that recorded it keeps the history consistent; the checker still derives
    the value domain and the whole description shape from the job's bundle."""
    if not qualified(tmp_path):
        return
    template, _ = header
    root = str(tmp_path / "workspace")
    workspace = w.create_workspace(root)
    identity = workspace.identity
    job, _binding, record, generation = parameterized_generation(workspace, template)
    entity = record if table == "binding" else generation
    stored = (
        workspace.use()
        .execute(f"SELECT {column} FROM {table} WHERE identity = ?", (entity,))
        .fetchone()[0]
    )
    assert stored.count(old) == 1
    workspace.close()
    tamper(
        root,
        (
            f"UPDATE {table} SET {column} = ? WHERE identity = ?",
            (stored.replace(old, new), entity),
        ),
        (
            "UPDATE operation SET request = replace(request, ?, ?)",
            (json.dumps(old)[1:-1], json.dumps(new)[1:-1]),
        ),
    )
    reopened = w.open_workspace(root, expected_identity=identity)
    try:
        with pytest.raises(JobStoreError, match=f"^STORE_INVARIANT_{category}$"):
            verify_store(reopened)
        if table == "binding":
            with pytest.raises(JobStoreError, match="^BINDING_VECTOR$"):
                s.bind_record(reopened, job, template, record)
    finally:
        reopened.close()


TYPED = {
    "day": date(2024, 2, 29),
    "at": datetime(2024, 1, 2, 3, 4, 5, 600),
    "key": UUID("12345678-1234-5678-1234-567812345678"),
    "amount": Decimal("-12.50"),
}
TYPED_VECTOR = (
    '{"format":"pietto.binding-vector.v2","parameters":[["Date","2024-02-29"],'
    '["Timestamp","2024-01-02 03:04:05.000600"],'
    '["UUID","12345678-1234-5678-1234-567812345678"],["Decimal","-12.5"]],'
    '"slots":[]}'
)


@pytest.fixture(scope="module")
def typed_header(tmp_path_factory):
    """A loaded template whose entry query declares Date, Timestamp, UUID and
    Decimal(9, 2), all nullable."""
    root = tmp_path_factory.mktemp("s09-typed-parameters") / "header"
    return compiled_template(root, source=typed_parameter_source(), entry="bundle")


def test_typed_parameters_store_their_canonical_text_and_rebind_by_value(
    typed_header, workspace
):
    """Each Decimal, Date, Timestamp or UUID value is
    stored as ``[tag, canonical text]`` in the v2 vector (no new format: only
    new values), a NULL keeps its tag, and a stored binding rebinds to values
    of the same Python types and equal values; the description interface is
    unchanged."""
    if workspace is None:
        return
    template, _ = typed_header
    job, binding, record, _generation = parameterized_generation(
        workspace, template, TYPED
    )

    def vector(identity):
        return (
            workspace.use()
            .execute("SELECT vector FROM binding WHERE identity = ?", (identity,))
            .fetchone()[0]
        )

    assert vector(record) == TYPED_VECTOR
    description = describe_compiled_binding(binding, route="postgres_rows")
    assert description.interfaces[-1] == ("parameter", 1)
    assert [p[1:4] for p in description.parameters] == [
        ("day", "Date", True),
        ("at", "Timestamp", True),
        ("key", "UUID", True),
        ("amount", "Decimal", True),
    ]
    rebound = s.bind_record(workspace, job, template, record)
    assert [(type(v), v) for v in rebound.parameters] == [
        (type(v), v) for v in TYPED.values()
    ]
    _job, _binding, nulls, _generation = parameterized_generation(
        workspace, template, dict.fromkeys(TYPED), job
    )
    assert vector(nulls) == (
        '{"format":"pietto.binding-vector.v2","parameters":[["Date",null],'
        '["Timestamp",null],["UUID",null],["Decimal",null]],"slots":[]}'
    )
    assert verify_store(workspace)["bindings"] == 2


@pytest.mark.parametrize(
    ("old", "new"),
    (
        ('["Decimal","-12.5"]', '["Decimal","-12.50"]'),
        ('["Decimal","-12.5"]', '["Decimal","-12.555"]'),
        ('["Decimal","-12.5"]', '["Decimal","-1.25E+1"]'),
        ('["Decimal","-12.5"]', '[["Decimal"],"-12.5"]'),
        ('["Date","2024-02-29"]', '["Date","2023-02-29"]'),
        ('["Date","2024-02-29"]', '["Date","0999-02-28"]'),
        ('["Date","2024-02-29"]', '["Timestamp","2024-02-29 00:00:00.000000"]'),
        (
            '["Timestamp","2024-01-02 03:04:05.000600"]',
            '["Timestamp","2024-01-02T03:04:05.000600"]',
        ),
        (
            '["UUID","12345678-1234-5678-1234-567812345678"]',
            '["UUID","12345678123456781234567812345678"]',
        ),
    ),
    ids=(
        "decimal_trailing_zero",
        "decimal_beyond_scale",
        "decimal_exponent",
        "unhashable_tag",
        "date_not_a_day",
        "date_before_the_civil_interval",
        "date_as_timestamp",
        "timestamp_t_separator",
        "uuid_without_hyphens",
    ),
)
def test_a_damaged_typed_parameter_vector_is_a_typed_refusal(
    tmp_path, typed_header, old, new
):
    """Only the canonical text of a valid value of the declared tag (and, for
    a Decimal, within its declared precision and scale) is a stored value:
    the rebinding and the independent checker both refuse anything else."""
    if not qualified(tmp_path):
        return
    template, _ = typed_header
    root = str(tmp_path / "workspace")
    workspace = w.create_workspace(root)
    identity = workspace.identity
    job, _binding, record, _generation = parameterized_generation(
        workspace, template, TYPED
    )
    workspace.close()
    damaged = TYPED_VECTOR.replace(old, new)
    assert damaged != TYPED_VECTOR
    tamper(
        root, ("UPDATE binding SET vector = ? WHERE identity = ?", (damaged, record))
    )
    reopened = w.open_workspace(root, expected_identity=identity)
    try:
        with pytest.raises(JobStoreError, match="^BINDING_VECTOR$"):
            s.bind_record(reopened, job, template, record)
        with pytest.raises(
            JobStoreError, match="STORE_INVARIANT_(BINDING_VECTOR|BINDING_HISTORY)"
        ):
            verify_store(reopened)
    finally:
        reopened.close()
