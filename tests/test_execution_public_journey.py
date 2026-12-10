"""S18 public caller wiring; the native candidate campaign invokes the producer."""

from __future__ import annotations

from types import SimpleNamespace


import _pietto_execution_public_journey_runner as runner


def test_publication_report_uses_its_public_fields():
    assert runner._publication(
        SimpleNamespace(terminal="PUBLISHED", checkpoint="ckp-1", extent=3)
    ) == {"terminal": "PUBLISHED", "checkpoint": "ckp-1", "extent": 3}


def test_r2_bridge_observer_calls_each_original_once_and_redacts_failure():
    calls, observed = [], []

    class Jobs:
        @staticmethod
        def capture_recoverable():
            calls.append("capture")
            return SimpleNamespace(
                terminal="FAILED",
                settlement="RELEASED",
                failure="ExecutionError:GENERATION_NOT_COMPLETE",
            ), None

        @staticmethod
        def recover_recoverable():
            calls.append("recover")
            return SimpleNamespace(
                terminal="FAILED",
                settlement="UNKNOWN",
                failure="ValueError:unstructured detail",
            ), None

    originals = runner._observe_r2_bridges(Jobs, observed)
    Jobs.capture_recoverable()
    Jobs.recover_recoverable()
    runner._restore_r2_bridges(Jobs, originals)
    assert calls == ["capture", "recover"]
    assert observed == [
        {
            "bridge": "capture_recoverable",
            "terminal": "FAILED",
            "settlement": "RELEASED",
            "failure": "ExecutionError:GENERATION_NOT_COMPLETE",
        },
        {
            "bridge": "recover_recoverable",
            "terminal": "FAILED",
            "settlement": "UNKNOWN",
            "failure": "ValueError",
        },
    ]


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
