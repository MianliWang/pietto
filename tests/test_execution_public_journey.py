"""S18 public caller wiring; the native candidate campaign invokes the producer."""

from __future__ import annotations

from types import SimpleNamespace

import pytest

import _pietto_execution_public_journey_runner as runner


def test_publication_report_uses_its_public_fields():
    assert runner._publication(
        SimpleNamespace(terminal="PUBLISHED", checkpoint="ckp-1", extent=3)
    ) == {"terminal": "PUBLISHED", "checkpoint": "ckp-1", "extent": 3}


def test_r2_target_inputs_remain_explicit_route_callers():
    import _pietto_execution_recovery_cases as recovery
    import pietto.execution as execution

    postgres, pg_premise = recovery.target_inputs(
        SimpleNamespace(target="postgres", port=5432, _passwords=("root", "pg"))
    )
    mysql, mysql_premise = recovery.target_inputs(
        SimpleNamespace(
            target="mysql",
            port=3306,
            _passwords=("root", "mysql"),
            ca_path="/fixture/ca.pem",
        )
    )
    assert type(postgres) is execution.PostgresAccess
    assert pg_premise.schemas == ("public", "pg_catalog")
    assert type(mysql) is execution.MySQLAccess
    assert mysql_premise.schemas == ("phase66",)
    assert mysql.account == "pietto_query@%"
    assert recovery._source_role("mysql") == mysql.account


@pytest.mark.parametrize("target", ["postgres", "mysql"])
def test_live_r2_reads_its_sources_and_records_from_public_facts(tmp_path, target):
    import _pietto_execution_recovery_cases as recovery
    import pietto.execution as execution
    from _pietto_execution_source_assurance_cases import R2_BOUND_RELATION

    provider = {
        "namespace": "public" if target == "postgres" else "phase66",
        "name": R2_BOUND_RELATION,
        **dict.fromkeys(("provider", "version", "revision"), "fixture"),
        **dict.fromkeys(("registry", "definition"), "fixture"),
        "tokens": ("p68_part", "p68_lid"),
    }
    item = recovery.live_r2(tmp_path, (provider,), target=target)
    (source,) = item.source_requirements
    assert type(source) is execution.R2SourceInput
    assert item.source_order == ((provider["namespace"], R2_BOUND_RELATION),)
    assert item.values == (0, 1) and item.query.slots == ("Int", "Int")
    bundle = execution.export_bundle(item.query)
    assert item.trust == (bundle.pin, bundle.producer, bundle.compatibility)
