"""RG-SW-14's reproducer: verified export over a real save on PostgreSQL."""

from __future__ import annotations

import dataclasses
import os

import pytest

import pietto.execution as execution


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
