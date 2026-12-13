"""Public PostgreSQL ADBC route checks that need no PostgreSQL service."""

from __future__ import annotations

import sys

import pytest

import _pietto_execution_api as api
import pietto.execution as execution


PASSWORD = "pw-adbc-never-shown"
ACCESS = execution.PostgresAccess("127.0.0.1", 5432, "app", "reader", PASSWORD)
PREMISE = execution.PostgresDeploymentPremise(schemas=("fixture", "pg_catalog"))


@pytest.fixture(scope="module")
def query(tmp_path_factory):
    return execution.compile_query(
        api.write_example(tmp_path_factory.mktemp("execution-adbc-public")),
        module="main.pietto",
        kind="table",
        name="active_items",
        dialect="postgres",
        emission_contract="contract.json",
    )


SINCE = """
query since(low: Int, note: Text | None):
    from items
    where id > low and (note is None or label != note)
    select:
        id
        tag = note
        next = low + 1
"""


@pytest.fixture(scope="module")
def since(tmp_path_factory):
    project = api.write_example(tmp_path_factory.mktemp("execution-adbc-parameters"))
    main = project / "main.pietto"
    main.write_text(main.read_text(encoding="utf-8") + SINCE, encoding="utf-8")
    return execution.compile_query(
        project,
        module="main.pietto",
        kind="query",
        name="since",
        dialect="postgres",
        emission_contract="contract.json",
        literal_policy="bind-safe",
    )


class Submitted(Exception):
    """Stops a statement at the driver's execute call."""


def test_adbc_requires_the_existing_postgres_public_access_and_premise(query):
    with pytest.raises(execution.RequestRejected) as access:
        execution.execute(
            query,
            route="postgres_adbc",
            access=execution.MySQLAccess(
                "db", 3306, "app", "reader", PASSWORD, "/ca.pem", "reader"
            ),
            premise=PREMISE,
        )
    with pytest.raises(execution.RequestRejected) as premise:
        execution.execute(
            query,
            route="postgres_adbc",
            access=ACCESS,
            premise=execution.MySQLDeploymentPremise(schemas=("fixture",)),
        )
    assert (access.value.code, access.value.detail) == (
        "PIE-R1002",
        "PUBLIC_ACCESS_TYPE",
    )
    assert (premise.value.code, premise.value.detail) == (
        "PIE-R1002",
        "PUBLIC_PREMISE_TYPE",
    )


def test_adbc_refuses_a_verify_keys_that_is_not_a_bool(query):
    """Phase87: as on postgres_rows, with the ADBC premise's own word."""
    for value in (1, None):
        premise = execution.PostgresDeploymentPremise(
            ("fixture", "pg_catalog"),
            verify_keys=value,  # pyright: ignore[reportArgumentType]
        )
        with pytest.raises(execution.RequestRejected) as refused:
            execution.execute(
                query, route="postgres_adbc", access=ACCESS, premise=premise
            )
        assert (refused.value.code, refused.value.detail) == (
            "PIE-R1002",
            "POSTGRES_ADBC_DEPLOYMENT_PREMISE_SCOPE",
        ), value


def test_adbc_bridge_does_not_reimport_after_a_legitimate_arrow_consumer(query):
    pyarrow = pytest.importorskip("pyarrow")

    assert pyarrow.__name__ == "pyarrow"
    before = set(sys.modules)
    execution.execute(query, route="postgres_adbc", access=ACCESS, premise=PREMISE)
    assert not {
        name
        for name in set(sys.modules) - before
        if name.partition(".")[0]
        in {"adbc_driver_manager", "adbc_driver_postgresql", "pyarrow"}
    }
