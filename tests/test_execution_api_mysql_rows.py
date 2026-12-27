"""Public MySQL rows route checks that need no MySQL service."""

from __future__ import annotations

import copy
import pickle

import pytest

import _pietto_execution_api as api
import pietto.execution as execution


PASSWORD = "pw-mysql-never-shown"
ACCESS = execution.MySQLAccess(
    "mysql.example.test", 3306, "app", "reader", PASSWORD, "/ca.pem", "reader"
)
PREMISE = execution.MySQLDeploymentPremise(schemas=("fixture",))


def test_mysql_access_and_premise_redact_and_refuse_copy():
    assert "password=<redacted>" in repr(ACCESS)
    assert PASSWORD not in repr(ACCESS)
    for value in (ACCESS, PREMISE):
        for duplicate in (pickle.dumps, copy.copy, copy.deepcopy):
            with pytest.raises(TypeError):
                duplicate(value)


@pytest.fixture(scope="module")
def parameterized(tmp_path_factory):
    return _parameterized(tmp_path_factory.mktemp("execution-mysql-parameters"))


def _parameterized(project):
    """A MySQL query that declares parameters, compiled from its own contract."""
    import _pietto_sql_emission as probe

    item = probe.fixture("mysql", "Q_query_parameters", "preserve")
    (project / "pietto.toml").write_text(probe.CONFIG, encoding="utf-8")
    (project / "main.pietto").write_text(item["source"], encoding="utf-8")
    (project / "contract.json").write_text(item["contract"], encoding="utf-8")
    return execution.compile_query(
        project,
        module="main.pietto",
        kind="query",
        name="result",
        dialect="mysql",
        emission_contract="contract.json",
    )


@pytest.mark.parametrize("policy", ["preserve", "bind-safe"])
@pytest.mark.parametrize("variant", ["top", "empty", "nulls", "derived"])
def test_mysql_closed_values_still_require_a_deployment_premise(
    tmp_path, policy, variant
):
    """A live or reloaded VALUES query still checks deployment before I/O."""
    import _pietto_sql_emission as probe
    import _pietto_sql_emission_public as emission_public

    source, contract = probe.mysql_values_only(variant)
    probe.write_case(tmp_path, source)
    (tmp_path / "contract.json").write_bytes(probe.encoded(contract))
    query = execution.compile_query(
        tmp_path,
        module="main.pietto",
        kind="query",
        name="result",
        dialect="mysql",
        emission_contract="contract.json",
        literal_policy=policy,
    )
    assert query.emission is not None
    document = emission_public.decode_public(query.emission)
    assert all(
        item["kind"] != "source_realization" for item in document["requirements"]
    )
    assert (" WHERE FALSE" if variant == "empty" else "VALUES ROW(") in document["sql"]
    assert document["sql"].count("?") == int(
        variant == "derived" and policy == "bind-safe"
    )
    bundle = execution.export_bundle(query)
    loaded = execution.load_bundle(
        bundle.payload,
        expected_pin=bundle.pin,
        accepted_producer=bundle.producer,
        accepted_compatibility=bundle.compatibility,
    )
    assert execution.export_bundle(loaded).payload == bundle.payload
    for prepared in (query, loaded):
        with pytest.raises(execution.RequestRejected) as rejected:
            execution.execute(
                prepared,
                route="mysql_rows",
                access=ACCESS,
                premise=execution.MySQLDeploymentPremise(("mysql",)),
            )
        assert (rejected.value.code, rejected.value.detail) == (
            "PIE-R1002",
            "premise_scope_mismatch",
        )
        handle = execution.execute(
            prepared, route="mysql_rows", access=ACCESS, premise=PREMISE
        )
        assert handle.outcome.end == "NOT_STARTED"
        handle.close()


def test_mysql_values_do_not_admit_a_table_function(tmp_path):
    import json

    project = api.write_join_witness(
        tmp_path / "mysql",
        "mysql",
        """query result:
    let seed:
        values(id: Int):
            1
    from generate_series(1, 3, 1) as n
    let r = seed
    inner join r on n.n == r.id
    select id = r.id, number = n.n
""",
    )
    with pytest.raises(execution.CompileRejected) as refused:
        execution.compile_query(
            project,
            module="main.pietto",
            kind="query",
            name="result",
            dialect="mysql",
            emission_contract="contract.json",
        )
    assert refused.value.status == "BLOCKED"
    document = json.loads(refused.value.emission)
    assert ("PIE-B1003", "table_function_not_admitted") in [
        (b["code"], b["subject"]["detail"]) for b in document["blockers"]
    ]


@pytest.fixture(scope="module")
def tls(tmp_path_factory):
    return api.tls_material(tmp_path_factory.mktemp("tls"))


def _tls_events(query, tls, certificate, ca, host="127.0.0.1"):
    """One attempt against a MySQL stub that presents `certificate`, with the
    caller's `ca`: the stub's events. The stub never authenticates, so every
    attempt ends with PIE-R2004 before a session exists."""
    pytest.importorskip("pyarrow", reason="the extension needs it to connect")
    with api.MySQLStub(tls=api.server_tls(tls, certificate)) as stub:
        access = execution.MySQLAccess(
            host, stub.port, "app", "reader", PASSWORD, str(tls[ca]), "reader"
        )
        handle = execution.execute(
            query,
            route="mysql_rows",
            access=access,
            premise=execution.MySQLDeploymentPremise(schemas=("phase66",)),
            parameters={"low": 1, "label": None},
        )
        with pytest.raises(execution.AttemptFailed) as failed:
            with handle:
                pass
    error = failed.value
    assert error.outcome is not None
    assert (error.code, error.failure.cause, error.outcome.transaction) == (
        "PIE-R2004",
        "InterfaceError",
        "NOT_STARTED",
    )
    assert error.failure.relation is None and error.failure.key_fields is None
    assert error.outcome.primary == handle.outcome.primary == error.failure
    # A caller can bypass frozen fields on a Python snapshot.
    object.__setattr__(error.failure, "relation", ("other", "table"))
    object.__setattr__(error.outcome.primary, "key_fields", ("forged",))
    reread = handle.outcome.primary
    assert reread is not None and reread.relation is None and reread.key_fields is None
    assert stub.events[0] == ("ssl_request", True)
    return stub.events[1:]


@pytest.mark.parametrize(
    "certificate, ca, system, reached",
    (
        ("server", "ca", None, True),
        ("server", "other_ca", None, False),
        ("server", "other_ca", "ca", False),
        ("elsewhere", "ca", None, False),
    ),
)
def test_only_the_caller_ca_file_is_trusted(
    parameterized, tls, monkeypatch, certificate, ca, system, reached
):
    """RG-L3MYSQLCA-1: the handshake response, which carries the account's
    credentials, goes only to a server whose certificate chains to the
    caller's `ca_file` and names the host. A system CA (here OpenSSL's default
    file, SSL_CERT_FILE) is not trusted: 0.2.3's connector loaded those too."""
    if system is not None:
        monkeypatch.setenv("SSL_CERT_FILE", str(tls[system]))
    events = _tls_events(parameterized, tls, certificate, ca)
    assert (("response",) in events) is reached, events


def test_a_common_name_names_the_host_only_to_openssl(parameterized, tls):
    """RG-SW-23-MYSQL: the certificate `localhost` names the host localhost
    only in its common name, beside an IP SAN of another address. The
    connector's OpenSSL (`verify_identity`) falls back to the common name when
    the certificate has no DNS SAN, so it completes the handshake and sends
    the handshake response; where api.execution runs native, rustls/webpki
    never reads the common name and ends the handshake with an alert."""
    events = _tls_events(parameterized, tls, "localhost", "ca", "localhost")
    assert events == [("tls_failed", "SSLError")]


def test_mysql_access_and_premise_refuse_field_assignment():
    """An access or premise stays as constructed: assigning or deleting a field
    is refused, so an execution reaches the server and scope the caller named."""
    names = ("host", "port", "database", "user", "password", "ca_file", "account")
    for value, fields in (
        (ACCESS, (*names, "roles")),
        (PREMISE, ("schemas", "verify")),
    ):
        for name in fields:
            before = getattr(value, name)
            with pytest.raises(AttributeError):
                setattr(value, name, "elsewhere")
            with pytest.raises(AttributeError):
                delattr(value, name)
            assert getattr(value, name) == before


def test_verify_is_a_keyword_only_mode_that_is_the_catalog_by_default(parameterized):
    """`verify` is keyword-only and "catalog" by default, repr() names it only
    when it is not, and any other value than its three texts is refused with the
    premise's own word before any connection; each mode prepares an attempt."""
    default = execution.MySQLDeploymentPremise(schemas=("phase66",))
    assert default.verify == "catalog"
    assert repr(default) == "MySQLDeploymentPremise(schemas=('phase66',))"
    data = execution.MySQLDeploymentPremise(("phase66",), verify="data")
    assert repr(data) == "MySQLDeploymentPremise(schemas=('phase66',), verify='data')"
    trust = execution.MySQLDeploymentPremise(("phase66",), verify="trust")
    assert repr(trust) == "MySQLDeploymentPremise(schemas=('phase66',), verify='trust')"
    with pytest.raises(TypeError):
        execution.MySQLDeploymentPremise(("phase66",), "data")  # type: ignore[misc]
    parameters = {"low": 1, "label": None}
    for value in (True, False, None, "", "Data", b"data"):
        premise = execution.MySQLDeploymentPremise(("phase66",), verify=value)  # pyright: ignore[reportArgumentType]
        with pytest.raises(execution.RequestRejected) as refused:
            execution.execute(
                parameterized,
                route="mysql_rows",
                access=ACCESS,
                premise=premise,
                parameters=parameters,
            )
        assert (refused.value.code, refused.value.detail) == (
            "PIE-R1002",
            "premise_scope_mismatch",
        ), value
    for premise in (default, data, trust):
        handle = execution.execute(
            parameterized,
            route="mysql_rows",
            access=ACCESS,
            premise=premise,
            parameters=parameters,
        )
        assert handle.outcome.end == "NOT_STARTED"
        handle.close()


def test_a_second_run_is_a_limit_that_is_on_by_default(parameterized):
    """`second_run` is a bool, as the other limits are numbers, and an outcome has no
    note before its attempt ran."""
    assert execution.ExecutionLimits().second_run is True
    for value in (True, False, None, 0, 1, "no"):
        limits = execution.ExecutionLimits(second_run=value)  # pyright: ignore[reportArgumentType]

        def attempt():
            return execution.execute(
                parameterized,
                route="mysql_rows",
                access=ACCESS,
                premise=execution.MySQLDeploymentPremise(("phase66",)),
                limits=limits,
                parameters={"low": 1, "label": None},
            )

        if isinstance(value, bool):
            handle = attempt()
            assert (handle.outcome.end, handle.outcome.notes) == ("NOT_STARTED", ())
            handle.close()
            continue
        with pytest.raises(execution.RequestRejected) as refused:
            attempt()
        assert (refused.value.code, refused.value.detail) == (
            "PIE-R1002",
            "limits_not_admitted",
        ), value
