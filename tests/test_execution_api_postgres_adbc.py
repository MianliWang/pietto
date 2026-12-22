"""Public PostgreSQL ADBC route checks that need no PostgreSQL service."""

from __future__ import annotations

import base64
import hashlib
import importlib.metadata
import json
from pathlib import Path
import subprocess
import sys

import pytest

import _pietto_execution_api as api
import pietto.execution as execution


# The parent's Pietto: a child runs it too.
LIBRARY = Path(execution.__file__).resolve().parents[2]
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


ATTEMPT_CHILD = r"""
import json, os, sys
os.environ.clear()
library, front, project = sys.argv[1:]
sys.path[:0] = [front, library]
import pietto.execution as pe
query = pe.compile_query(project, module="main.pietto", kind="table",
    name="active_items", dialect="postgres", emission_contract="contract.json")
handle = pe.execute(query, route="postgres_adbc",
    access=pe.PostgresAccess("127.0.0.1", 9, "app", "reader", "pw", "require"),
    premise=pe.PostgresDeploymentPremise(schemas=("fixture", "pg_catalog")))
try:
    with handle:
        pass
except pe.AttemptFailed as error:
    print(json.dumps([error.code, error.detail]))
"""


def _install(site, name, version, *, recorded=True):
    """A distribution as its wheel installs it. Its package leaves a file
    `imported` when it runs, and its library cannot load. If not `recorded`,
    its RECORD lists neither, as for another package of that name."""
    package = site / name.replace("-", "_")
    info = site / f"{package.name}-{version}.dist-info"
    package.mkdir(parents=True)
    info.mkdir()
    record = ""
    for file, data in (
        ("__init__.py", b"open(__file__ + '.imported', 'w').close()\n"),
        (f"lib{package.name}.so", b"no library"),
    ):
        (package / file).write_bytes(data)
        digest = base64.urlsafe_b64encode(hashlib.sha256(data).digest())
        record += f"{package.name}/{file},sha256={digest.decode().rstrip('=')},\n"
    (info / "METADATA").write_text(f"Name: {name}\nVersion: {version}\n")
    (info / "RECORD").write_text(record if recorded else "")


@pytest.mark.parametrize("case", ["no manager", "another", "shadow", "driver shadow"])
def test_no_adbc_package_is_imported_and_no_manager_is_checked(tmp_path, case):
    """RG-PL150-5-ADBC (PL.150 (5)): the driver manager is compiled in, so an
    attempt with no adbc-driver-manager, another version of it or a shadowing
    package goes on to load the driver's library, where 0.2.3 refused it. A
    shadowing driver package is refused, before anything of it runs."""
    pytest.importorskip("pyarrow", reason="the route checks it before the library")
    manager = "adbc-driver-manager"
    if case == "no manager" and any(importlib.metadata.distributions(name=manager)):
        pytest.skip(f"{manager} is installed here")
    site = tmp_path / "site"
    _install(site, "adbc-driver-postgresql", "1.13.0", recorded=case != "driver shadow")
    if case != "no manager":
        version = "9.9.9" if case == "another" else "1.13.0"
        _install(site, manager, version, recorded=case != "shadow")
    result = subprocess.run(
        [sys.executable, "-I", "-B", "-c", ATTEMPT_CHILD, str(LIBRARY), str(site)]
        + [str(api.write_example(tmp_path / "example"))],
        capture_output=True,
        text=True,
        cwd=tmp_path,
        timeout=120,
    )
    assert result.returncode == 0, result.stderr
    assert json.loads(result.stdout) == (
        ["PIE-R2002", "POSTGRES_ADBC_DRIVER_PROFILE"]
        if case == "driver shadow"
        else ["PIE-R2004", None]
    )
    assert not list(site.rglob("*.imported"))
