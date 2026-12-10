"""D69.10 verified export over a real v7 saved snapshot."""

from __future__ import annotations

import copy
import dataclasses
import os
import pickle
from typing import Any, cast

import pytest

import _pietto_execution_jobs_probe as workspace_probe
import _pietto_jobs_public_cases as cases
import pietto.execution as execution
from _pietto_cli_python_route import python_route


def _tree(root):
    """Names, kinds and sizes under a workspace without reading contents."""
    result = {}
    for directory, names, files in os.walk(root):
        for name in names + files:
            path = os.path.join(directory, name)
            state = os.lstat(path)
            result[os.path.relpath(path, root)] = (state.st_mode >> 12, state.st_size)
    return result


def _facts(case):
    """The public read leaves both the durable rows and the workspace tree alone."""
    from pietto._project import project_job_workspace as workspace

    tables = (
        "operation",
        "consumer",
        "acknowledgement",
        "replay_session",
        "runtime_owner",
        "admission",
        "admission_settlement",
    )
    counts = workspace.read(
        case.workspace,
        lambda connection: {
            table: connection.execute(f"SELECT count(*) FROM {table}").fetchone()[0]
            for table in tables
        },
    )
    return _tree(case.workspace.root), counts


def _retire(case):
    from pietto._project import project_job_collection as collection
    from pietto._project import project_job_store as store

    publisher = store.claim_publisher(
        case.workspace, case.job, operation=store.new_operation()
    )
    try:
        collection.retire_generation(
            publisher, case.generation, operation=store.new_operation()
        )
    finally:
        publisher.close()


def _export(case, **changes):
    pin, producer, compatibility = case.trust
    arguments: dict[str, Any] = dict(
        job=case.job,
        generation=case.generation,
        checkpoint=case.snapshot.checkpoint,
        scope="committed_prefix",
        extent=case.snapshot.frontier,
        purpose="verified-export",
        route="postgres_rows",
        values=case.user_values,
        expected_pin=pin,
        accepted_producer=producer,
        accepted_compatibility=compatibility[-1],
        seconds=60,
        batch_rows=2,
    )
    arguments.update(changes)
    return execution.verified_export(case.reference, **cast(Any, arguments))


def test_verified_export_checks_the_parameters_type_before_workspace_open(
    monkeypatch,
):
    from pietto._project import project_job_workspace as workspace

    export = execution.verified_export

    monkeypatch.setattr(
        workspace,
        "open_workspace",
        lambda *arguments, **keywords: pytest.fail("opened private workspace"),
    )
    reference = object.__new__(execution.WorkspaceRef)
    object.__setattr__(reference, "root", "/not-opened")
    object.__setattr__(reference, "identity", "ws-" + "0" * 32)
    with pytest.raises(execution.RequestRejected) as refused:
        export(
            reference,
            job="job-" + "0" * 32,
            generation="gen-" + "0" * 32,
            checkpoint="ckp-" + "0" * 32,
            scope="committed_prefix",
            extent=0,
            purpose="verified-export",
            route="postgres_rows",
            values=(),
            expected_pin="0" * 64,
            accepted_producer="0" * 64,
            accepted_compatibility="0" * 64,
            seconds=60,
            batch_rows=2,
            parameters=cast(Any, {1: 5}),
        )
    assert (refused.value.code, refused.value.detail) == (
        "PIE-R1002",
        "PUBLIC_PARAMETERS_TYPE",
    )


def test_verified_export_reads_one_fixed_real_snapshot_without_writes(
    tmp_path, monkeypatch
):
    python_route(monkeypatch)
    case = cases.completed_saved_result(tmp_path, monkeypatch)
    if case is None:
        pytest.skip("qualified local storage is unavailable")
    try:
        pa = pytest.importorskip("pyarrow")

        before = _tree(case.workspace.root)
        with _export(case) as exported:
            rows = []
            schema = None
            for batch in exported:
                with batch:
                    value = pa.record_batch(batch)
                    schema = value.schema
                    rows.extend(
                        tuple(row[name] for name in value.schema.names)
                        for row in value.to_pylist()
                    )
        assert rows == list(case.expected_rows)
        assert schema == case.expected_schema
        assert _tree(case.workspace.root) == before
    finally:
        case.close()


@pytest.mark.parametrize(
    "field,value",
    (("expected_pin", "0" * 64), ("accepted_producer", "0" * 64), ("extent", 2)),
)
def test_verified_export_refuses_wrong_trust_or_fixed_extent_before_delivery(
    tmp_path, monkeypatch, field, value
):
    case = cases.completed_saved_result(tmp_path, monkeypatch)
    if case is None:
        pytest.skip("qualified local storage is unavailable")
    try:
        before = _tree(case.workspace.root)
        with pytest.raises(execution.RequestRejected):
            _export(case, **{field: value})
        assert _tree(case.workspace.root) == before
    finally:
        case.close()


def test_verified_export_accepts_only_the_public_scalar_compatibility_record(
    tmp_path, monkeypatch
):
    python_route(monkeypatch)
    case = cases.completed_saved_result(tmp_path, monkeypatch)
    if case is None:
        pytest.skip("qualified local storage is unavailable")
    try:
        before = _facts(case)
        with pytest.raises(execution.RequestRejected) as refused:
            _export(case, accepted_compatibility=case.trust[2])
        assert (refused.value.code, refused.value.detail) == (
            "PIE-R1002",
            "PUBLIC_COMPATIBILITY",
        )
        assert _facts(case) == before
    finally:
        case.close()


@pytest.mark.parametrize("damage", ("missing", "corrupt"))
def test_verified_export_refuses_a_missing_or_corrupt_committed_member(
    tmp_path, monkeypatch, damage
):
    python_route(monkeypatch)
    case = cases.completed_saved_result(tmp_path, monkeypatch)
    if case is None:
        pytest.skip("qualified local storage is unavailable")
    try:
        member = case.snapshot.members[0]
        path = os.path.join(case.workspace.root, "chunks", member.file)
        original = open(path, "rb").read()
        directory = case.workspace.directory("chunks")
        try:
            if damage == "missing":
                os.unlink(path)
            else:
                with open(path, "wb") as stream:
                    stream.write(b"not a Pietto chunk")
            with _export(case) as exported:
                with pytest.raises(execution.RequestRejected) as refused:
                    next(exported)
            assert refused.value.__cause__ is None and refused.value.__context__ is None
        finally:
            os.close(directory)
            if damage == "missing":
                with open(path, "wb") as stream:
                    stream.write(original)
            elif os.path.exists(path):
                with open(path, "wb") as stream:
                    stream.write(original)
    finally:
        case.close()


@pytest.fixture
def saved_on_postgres(tmp_path):
    """One ordinary save of the documented example on the pinned PostgreSQL
    18.6 through the public API only (the S18 public journey's server, project
    and inputs): the journey's inputs and the saved generation; the container
    is removed after the test. Only where engine-slot postgres holds a slot."""
    import json
    from pathlib import Path
    import secrets

    import _pietto_execution_api as api
    import _pietto_execution_api_probe as probe
    import _pietto_execution_jobs_probe as workspace_probe
    import _pietto_execution_public_journey_check as journey
    import _pietto_target_conformance_resources as resources

    suffix = os.environ.get("PIETTO_ENGINE_SLOT_POSTGRES_SUFFIX")
    if not suffix:
        pytest.skip("no PostgreSQL: run under engine-slot postgres")
    if not workspace_probe.qualified(tmp_path):
        pytest.skip("qualified local storage is unavailable")
    pins = json.loads((Path(__file__).parent / "phase66_target_pins.json").read_text())
    (tmp_path / "resources").mkdir(mode=0o700)
    postgres = resources.Resources(
        "postgres", pins["targets"]["postgres"], tmp_path / "resources"
    )
    postgres.name += suffix  # engine-slot's containers carry the slot's suffix
    postgres.network_name = postgres.name + "-network"
    passwords = {role: secrets.token_hex(16) for role in probe.ROLES}
    try:
        postgres.acquire()
        probe.prepare_server(postgres, passwords)
        inputs = journey.compile_inputs(
            execution,
            execution.create_workspace(tmp_path / "workspace", budget_bytes=2**23),
            str(api.write_example(tmp_path / "project")),
            module="main.pietto",
            kind="table",
            name="active_items",
            dialect="postgres",
            emission_contract="contract.json",
            route="postgres_rows",
            access=execution.PostgresAccess(
                "127.0.0.1",
                postgres.port,
                "phase66",
                "pietto_reader",
                passwords["pietto_reader"],
                "require",
            ),
            premise=execution.PostgresDeploymentPremise(("fixture", "pg_catalog")),
            limits=execution.ExecutionLimits(batch_rows=2, max_rows=64, seconds=60),
            values=(1,),
        )
        saved = execution.save(
            inputs.workspace,
            inputs.query,
            operation=execution.new_operation(),
            route=inputs.route,
            access=inputs.access,
            premise=inputs.premise,
            limits=inputs.limits,
            values=inputs.values,
        )
        assert (saved.terminal, saved.settlement, saved.cleanup) == (
            "COMPLETED",
            "RELEASED",
            None,
        )
        yield inputs, journey.generation(execution, inputs.workspace, saved)
    finally:
        cleanup = postgres.cleanup()["status"]
    assert cleanup == "success"


def test_a_verified_export_is_python_s_dataclass_only_on_python(saved_on_postgres):
    """RG-SW-14: the export reads the same rows on both builds, but the object
    differs. Python's VerifiedExport is a frozen dataclass with slots over
    private fields; where api.execution runs native it is the extension's
    class, which pietto.execution gives the Python class's doc, signature and
    dataclass fields before an export is first returned or the name is read, and
    no such attributes: its repr
    is the default one, dataclasses.replace, asdict and astuple raise
    AttributeError, and it cannot be constructed directly. The export comes
    from the public API alone, over a real save on PostgreSQL."""
    VerifiedExport = execution.VerifiedExport  # read before any export exists
    names = ["_workspace", "_acceptance", "_reader", "_position"]
    names += ["_member", "_offset", "_closed", "_held"]
    inputs, captured = saved_on_postgres
    with execution.verified_export(
        inputs.workspace,
        job=captured.job,
        generation=captured.identity,
        checkpoint=captured.checkpoint,
        scope="complete_capture",
        extent=captured.extent,
        purpose="verified-export",
        route=inputs.route,
        values=inputs.values,
        expected_pin=inputs.expected_pin,
        accepted_producer=inputs.accepted_producer,
        accepted_compatibility=inputs.accepted_compatibility,
        seconds=60,
        batch_rows=2,
    ) as exported:
        assert type(exported) is VerifiedExport and dataclasses.is_dataclass(exported)
        assert [field.name for field in dataclasses.fields(exported)] == names
        assert repr(exported) == (
            "<pietto.execution._verified_export.VerifiedExport object at "
            f"{id(exported):#x}>"
        )
        for function in (
            dataclasses.replace,
            dataclasses.asdict,
            dataclasses.astuple,
        ):
            with pytest.raises(AttributeError, match="no attribute '_workspace'"):
                function(exported)
        with pytest.raises(TypeError, match="cannot create 'VerifiedExport'"):
            VerifiedExport(1, 2, 3)


def test_a_stored_batch_takes_only_its_binding_schema_as_a_requested_schema(
    tmp_path, monkeypatch
):
    """A batch that a job store checked (a verified export's, as a saved read's
    and an engine route's) exports its rows only under its binding's schema:
    another requested schema (one whose field name is not UTF-8 included), or a
    request that is no Arrow schema capsule, is PIE-R4003 BATCH_TRANSFER
    INTEROP_REQUEST where PyArrow would cast."""
    pa = pytest.importorskip("pyarrow")
    case = cases.completed_saved_result(tmp_path, monkeypatch)
    if case is None:
        pytest.skip("qualified local storage is unavailable")
    case.close()  # the export opens the workspace itself (RD-R-W9-35)
    with _export(case) as exported:
        with next(exported) as batch:
            schema = pa.schema(batch)
            assert schema == pa.record_batch(batch).schema
            capsules = batch.__arrow_c_array__(schema.__arrow_c_schema__())
            assert pa.RecordBatch._import_from_c_capsule(*capsules).schema == schema
            other = (
                pa.schema([f.with_name(f.name + "_x") for f in schema]),
                pa.schema([f.with_type(pa.string()) for f in schema]),
                pa.schema([f.with_nullable(not f.nullable) for f in schema]),
                pa.schema([pa.field(b"\xff", pa.int64())]),
            )
            for requested in (*(s.__arrow_c_schema__() for s in other), 1):
                with pytest.raises(execution.HandleMisuse) as refused:
                    batch.__arrow_c_array__(requested)
                failure = refused.value.failure
                assert (failure.code, failure.detail, failure.cause) == (
                    "PIE-R4003",
                    "INTEROP_REQUEST",
                    "ResultError",
                )
            with pytest.raises(execution.HandleMisuse, match="INTEROP_REQUEST"):
                pa.record_batch(batch, schema=other[1])


def test_a_stored_batch_s_copy_shares_its_managed_batch_and_none_pickles(
    tmp_path, monkeypatch
):
    """copy.copy of a stored batch holds the same managed batch: it exports
    under the binding's schema only, and closing it closes the original's
    exports (PIE-R4002 INTEROP_CLOSED) though not the original itself;
    deepcopy and pickle refuse, since the managed batch holds its binding."""
    pa = pytest.importorskip("pyarrow")
    case = cases.completed_saved_result(tmp_path, monkeypatch)
    if case is None:
        pytest.skip("qualified local storage is unavailable")
    case.close()  # the export opens the workspace itself (RD-R-W9-35)
    with _export(case) as exported:
        batch = next(exported)
        for make in (copy.deepcopy, lambda item: pickle.loads(pickle.dumps(item))):
            with pytest.raises(TypeError, match="cannot pickle 'mappingproxy' object"):
                make(batch)
        twin = copy.copy(batch)
        schema = pa.schema(batch)
        assert type(twin) is type(batch) and pa.schema(twin) == schema
        widened = pa.schema([f.with_type(pa.string()) for f in schema])
        with pytest.raises(execution.HandleMisuse, match="INTEROP_REQUEST"):
            pa.record_batch(twin, schema=widened)
        twin.close()
        assert twin.closed and not batch.closed
        with pytest.raises(execution.HandleMisuse) as refused:
            pa.record_batch(batch)
        failure = refused.value.failure
        assert (failure.code, failure.detail) == ("PIE-R4002", "INTEROP_CLOSED")


def test_verified_export_ignores_an_uncommitted_staging_file(tmp_path, monkeypatch):
    python_route(monkeypatch)
    case = cases.completed_saved_result(tmp_path, monkeypatch)
    if case is None:
        pytest.skip("qualified local storage is unavailable")
    try:
        path = os.path.join(case.workspace.root, "staging", "uncommitted")
        with open(path, "wb") as stream:
            stream.write(b"not a committed chunk")
        with _export(case) as exported:
            rows = []
            for batch in exported:
                rows.append(batch.num_rows)
                batch.close()
            assert rows == [2, 1]
        assert os.path.exists(path)
    finally:
        case.close()


def test_verified_export_early_close_releases_its_reader_lease_without_writes(
    tmp_path, monkeypatch
):
    python_route(monkeypatch)
    case = cases.completed_saved_result(tmp_path, monkeypatch)
    if case is None:
        pytest.skip("qualified local storage is unavailable")
    try:
        from pietto._project import project_job_chunks as chunks

        before = _facts(case)
        exported = _export(case)
        batch = next(exported)
        batch.close()
        exported.close()
        with chunks.Lease(case.workspace, case.generation, exclusive=True, wait=0):
            pass
        assert _facts(case) == before
    finally:
        case.close()


def test_verified_export_reads_a_retired_generation_without_new_state(
    tmp_path, monkeypatch
):
    python_route(monkeypatch)
    case = cases.completed_saved_result(tmp_path, monkeypatch)
    if case is None:
        pytest.skip("qualified local storage is unavailable")
    try:
        pa = pytest.importorskip("pyarrow")

        _retire(case)
        before = _facts(case)
        with _export(case) as exported:
            rows = []
            for batch in exported:
                with batch:
                    rows.extend(pa.record_batch(batch).to_pylist())
        assert [tuple(row.values()) for row in rows] == list(case.expected_rows)
        assert _facts(case) == before
    finally:
        case.close()


def test_verified_export_refuses_a_collected_member_without_writes(
    tmp_path, monkeypatch
):
    case = cases.completed_saved_result(tmp_path, monkeypatch)
    if case is None:
        pytest.skip("qualified local storage is unavailable")
    try:
        from pietto._project import project_job_runtime as runtime

        _retire(case)
        opened = runtime.open_runtime(
            case.reference.root, expected_identity=case.reference.identity
        )
        try:
            assert opened.collect().decided
        finally:
            opened.close()
        before = _facts(case)
        with pytest.raises(execution.RequestRejected) as refused:
            _export(case)
        assert refused.value.code == "PIE-R1009"
        assert refused.value.__cause__ is None and refused.value.__context__ is None
        assert _facts(case) == before
    finally:
        case.close()


def test_verified_export_survives_an_exhausted_operation_quota_without_writes(
    tmp_path, monkeypatch
):
    python_route(monkeypatch)
    case = cases.completed_saved_result(tmp_path, monkeypatch)
    if case is None:
        pytest.skip("qualified local storage is unavailable")
    try:
        from pietto._project import project_job_store as store
        from pietto._project import project_job_workspace as workspace
        from pietto._project import project_public_jobs as jobs
        from pietto._project import project_job_runtime as runtime
        from pietto._project import project_execution as private_execution

        before = _facts(case)
        operations = before[1]["operation"]
        monkeypatch.setitem(
            store.LIMITS, "operation", operations + store.CONTROL_OPERATIONS
        )
        monkeypatch.setattr(jobs, "_DATA_OPERATIONS", operations)

        def forbidden(*args, **kwargs):
            raise AssertionError("VERIFIED_EXPORT_RUNTIME_OR_SOURCE")

        monkeypatch.setattr(runtime, "open_runtime", forbidden)
        monkeypatch.setattr(runtime, "_owner", forbidden)
        with pytest.raises(workspace.JobStoreError, match="RUNTIME_UNIT_BOUND"):
            jobs.capture(
                case.reference,
                job=case.job,
                generation=case.generation,
                template=case.template,
                route="postgres_rows",
                access=private_execution.PostgresAccess(
                    "127.0.0.1", 9, "phase66", "pietto_query", "pw", "disable"
                ),
                schemas=("public", "pg_catalog"),
                limits=private_execution.ExecutionLimits(batch_rows=2, seconds=600),
                isolation="stable",
                values=case.user_values,
            )
        with _export(case) as exported:
            assert [batch.num_rows for batch in exported] == [2, 1]
        assert _facts(case) == before
    finally:
        case.close()


@pytest.mark.parametrize("batch_rows", (1, 2, 3))
def test_verified_export_reads_each_member_once_when_rebatching(
    tmp_path, monkeypatch, batch_rows
):
    python_route(monkeypatch)
    case = cases.completed_saved_result(tmp_path, monkeypatch)
    if case is None:
        pytest.skip("qualified local storage is unavailable")
    try:
        from pietto._project import project_job_capture as capture

        reads, read = [], capture.SnapshotReader.read

        def counted(self, index):
            reads.append(index)
            return read(self, index)

        monkeypatch.setattr(capture.SnapshotReader, "read", counted)
        with _export(case, batch_rows=batch_rows) as exported:
            for batch in exported:
                batch.close()
        assert reads == [0, 1]
    finally:
        case.close()


def test_verified_export_hands_out_a_slice_over_its_member_s_buffers(tmp_path):
    """A rebatched member goes out as its slice: the offset, the member's buffers and its
    bitmap, even where the slice holds no NULL; so does a copy of the batch."""
    pa = pytest.importorskip("pyarrow")
    with pytest.MonkeyPatch.context() as patch:
        python_route(patch)
        case = cases.completed_saved_result(tmp_path, patch, cases.NULL_FIRST_ROWS)
    if case is None:
        pytest.skip("qualified local storage is unavailable")
    case.close()  # the installed route opens the workspace itself
    # The case asked Python's SQLite; the export runs on the installed route's.
    if not workspace_probe.qualified(tmp_path):
        pytest.skip("qualified local storage is unavailable")

    def i64(*values):
        return b"".join(value.to_bytes(8, "little") for value in values).hex()

    first = [(0, 0, None, i64(2)), (1, 0, "02", i64(0))]
    second = [(0, 1, None, i64(2, 2)), (0, 1, "02", i64(0, 3))]
    pair = [(0, 0, None, i64(2, 2)), (1, 0, "02", i64(0, 3))]
    last = [(0, 0, None, i64(3)), (0, 0, None, i64(4))]
    expected = {
        1: ([17, 17, 16], [first, second, last]),
        2: ([33, 16], [pair, last]),
        3: ([33, 16], [pair, last]),
    }
    for batch_rows, (nbytes, layouts) in expected.items():
        with _export(case, batch_rows=batch_rows) as exported:
            records = [
                (pa.record_batch(batch), pa.record_batch(copy.copy(batch)))
                for batch in exported
            ]
        assert [record.nbytes for record, _ in records] == nbytes
        assert [cases.batch_layout(record) for record, _ in records] == layouts
        assert [cases.batch_layout(copied) for _, copied in records] == layouts


@pytest.mark.parametrize("failure", ("expired", "foreign", "reader_closed"))
def test_verified_export_rechecks_cache_before_a_held_member(
    tmp_path, monkeypatch, failure
):
    python_route(monkeypatch)
    case = cases.completed_saved_result(tmp_path, monkeypatch)
    if case is None:
        pytest.skip("qualified local storage is unavailable")
    exported = None
    try:
        from pietto._project import project_job_capture as capture
        from pietto._project import project_job_replay as replay

        reads, read = [], capture.SnapshotReader.read

        def counted(self, index):
            reads.append(index)
            return read(self, index)

        monkeypatch.setattr(capture.SnapshotReader, "read", counted)
        exported = _export(case, batch_rows=1)
        first = next(exported)
        first.close()
        assert reads == [0] and exported._held is not None
        if failure == "expired":
            monkeypatch.setattr(
                replay, "_monotonic", lambda: exported._acceptance._deadline
            )
            expected = "ACCEPTANCE_EXPIRED"
            with pytest.raises(execution.RequestRejected) as refused:
                next(exported)
        elif failure == "foreign":
            expected = "ACCEPTANCE_FOREIGN_PROCESS"
            with monkeypatch.context() as foreign:
                foreign.setattr(replay.os, "getpid", lambda: -1)
                with pytest.raises(execution.RequestRejected) as refused:
                    next(exported)
        else:
            expected = "READER_CLOSED"
            exported._reader.close()
            with pytest.raises(execution.RequestRejected) as refused:
                next(exported)
        assert (refused.value.code, refused.value.detail) == ("PIE-R1009", expected)
        assert reads == [0] and exported._held is None
    finally:
        if exported is not None:
            exported.close()
        case.close()
