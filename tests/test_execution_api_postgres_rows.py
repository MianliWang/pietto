"""Public execution alpha on the PostgreSQL rows route, without a database.

Compiling, request checks and refusals use the real public layer and private
owners. Connection-level laws drive the pinned psycopg/libpq against a
loopback protocol stub and observe file opens with inotify; each has a
control that shows the observation would see the unpinned behavior. The
lifecycle wrapper runs over a duck-typed owner. The real-database and
installed-consumer witnesses are tests/_pietto_execution_api_probe.py.
"""

from __future__ import annotations

import ast
import copy
import importlib.util
import json
import os
from pathlib import Path
import pickle
import signal
import socket
import subprocess
import sys
import time
from types import SimpleNamespace
from typing import Any

import pytest

import _pietto_execution_api as api
import pietto.execution as execution

# The parent's Pietto: a child runs its implementation, pure or native.
LIBRARY = Path(execution.__file__).resolve().parents[2]
PASSWORD = "pw-5f1c9e-never-shown"
PREMISE = execution.PostgresDeploymentPremise(schemas=("fixture", "pg_catalog"))
REFUSED = ("SSLKEYLOGFILE", "OPENSSL_CONF", "OPENSSL_MODULES")


def access(
    port: Any = 5432,
    *,
    host: str = "127.0.0.1",
    sslmode: str = "disable",
    user: str = "reader",
    password: str = PASSWORD,
    ca_file: Any = None,
) -> execution.PostgresAccess:
    return execution.PostgresAccess(host, port, "app", user, password, sslmode, ca_file)


def child_environment(**extra: str) -> dict[str, str]:
    """This process's environment without any variable the route refuses or
    that selects the psycopg implementation."""
    kept = {
        k: v
        for k, v in os.environ.items()
        if not k.startswith("PG") and k not in (*REFUSED, "PSYCOPG_IMPL")
    }
    return kept | extra


def ended(error: execution.ExecutionError) -> execution.Outcome:
    """The final outcome an attempt failure carries."""
    assert error.outcome is not None
    return error.outcome


@pytest.fixture(scope="module")
def example(tmp_path_factory):
    return api.write_example(tmp_path_factory.mktemp("execution-example"))


@pytest.fixture(scope="module")
def query(example):
    return execution.compile_query(
        example,
        module="main.pietto",
        kind="table",
        name="active_items",
        dialect="postgres",
        emission_contract="contract.json",
    )


@pytest.fixture
def clean(monkeypatch):
    """No ambient connection input and no PSYCOPG_IMPL; PyArrow (absent from
    the core profile) is replaced only where a test reaches the connection."""
    for name in tuple(os.environ):
        if name.startswith("PG") or name in (*REFUSED, "PSYCOPG_IMPL"):
            monkeypatch.delenv(name)
    return monkeypatch


@pytest.fixture
def sentinel():
    """A loopback port that records whether anything connected to it."""
    listener = socket.create_server(("127.0.0.1", 0))
    listener.setblocking(False)

    def connected():
        try:
            listener.accept()[0].close()
        except BlockingIOError:
            return False
        return True

    yield SimpleNamespace(port=listener.getsockname()[1], connected=connected)
    listener.close()


def compiled(example, **overrides):
    arguments: dict[str, Any] = dict(
        module="main.pietto",
        kind="table",
        name="active_items",
        dialect="postgres",
        emission_contract="contract.json",
    )
    arguments.update(overrides)
    return execution.compile_query(example, **arguments)


NO_FCNTL_CHILD = r"""
import json, sys
sys.modules["fcntl"] = None
import pietto.execution as pe
from pietto.execution import (
    AttemptFailed, CompileRejected, CompiledQuery, DuckDBArrowInput,
    ExecutionError, ExecutionLimits, Failure, HandleMisuse, MySQLAccess,
    MySQLDeploymentPremise, Outcome, PostgresAccess, PostgresDeploymentPremise,
    QueryBundle, ReferenceSinkDescriptor, RequestRejected, ResultBatch,
    ResultHandle, SQLiteFileInput, UnclosedHandleWarning, compile_query,
    create_reference_sink, execute, export_bundle, load_bundle,
)
missing = None
try:
    pe.create_workspace
except ModuleNotFoundError as error:
    missing = error.name
print(json.dumps(missing))
"""


def test_without_fcntl_the_documented_names_import():
    """Without `fcntl`, which Windows CPython lacks, the names that
    docs/execution.md lists as fcntl-free import and a workspace name raises
    ModuleNotFoundError for `fcntl`. Linux stands in for Windows by hiding
    `fcntl` from the installed package."""
    result = subprocess.run(
        [sys.executable, "-I", "-B", "-c", NO_FCNTL_CHILD],
        capture_output=True,
        text=True,
        timeout=120,
    )
    assert result.returncode == 0, result.stderr
    assert json.loads(result.stdout) == "fcntl"


@pytest.mark.parametrize(
    "blocks",
    (api.example_blocks, api.bundle_blocks),
    ids=("run_query", "bundle_query"),
)
def test_the_documented_script_uses_only_public_imports(blocks):
    """The external user's scripts need no checkout or test helper: they
    import the standard library, PyArrow and `pietto.execution` only."""
    tree = ast.parse(blocks()["python"])
    imported = {
        alias.name
        for node in ast.walk(tree)
        if isinstance(node, ast.Import)
        for alias in node.names
    } | {
        node.module
        for node in ast.walk(tree)
        if isinstance(node, ast.ImportFrom) and node.module
    }
    assert imported == {"sys", "pyarrow", "pietto.execution"}
    names = {
        alias.name
        for node in ast.walk(tree)
        if isinstance(node, ast.ImportFrom)
        for alias in node.names
    }
    assert names <= set(execution.__all__)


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
    project = api.write_example(tmp_path_factory.mktemp("execution-parameters"))
    main = project / "main.pietto"
    main.write_text(main.read_text(encoding="utf-8") + SINCE, encoding="utf-8")
    return project


@pytest.mark.parametrize("grouping", ["", "    group by key\n"])
def test_numeric_extrema_compile_and_replay_over_one_input(tmp_path, grouping):
    import _pietto_sql_emission as probe

    item = probe.aggregate_fixture("postgres", "X_aggregate_grouped", "hidden")
    header = probe.AGGREGATE_HEADER.format(target="postgres")
    for bindings, low, high in (
        ("    let a = value + 1\n    let b = agg.value * 2\n", "a", "b"),
        ("", "value + 1", "agg.value * 2"),
        ("    let d = value * 2\n", "d + 1", "d + 1"),
    ):
        body = (
            "query result:\n    from agg\n"
            + bindings
            + grouping
            + f"    select low = min({low}), high = max({high})\n"
        )
        _, emitted = probe.compile_case(tmp_path, header + body, item["contract"])
        assert json.loads(emitted)["status"] == "VERIFIED"
        query = compiled(tmp_path, kind="query", name="result")
        assert query.emission == emitted
        bundle = execution.export_bundle(query)
        loaded = execution.load_bundle(
            bundle.payload,
            expected_pin=bundle.pin,
            accepted_producer=bundle.producer,
            accepted_compatibility=bundle.compatibility,
        )
        assert loaded.origin == "bundle" and loaded.slots == query.slots


@pytest.mark.parametrize(
    "selection",
    [
        "    select low = min(value % value)\n",
        "    select low = min(1 + 2)\n",
        "    let d = value % 2\n    select low = min(d + 1)\n",
        "    let other = agg\n"
        "    inner join other on other.rid == agg.rid\n"
        "    select low = max(agg.value + other.value)\n",
    ],
)
def test_invalid_numeric_extrema_still_fail_before_execution(tmp_path, selection):
    import _pietto_sql_emission as probe

    item = probe.aggregate_fixture("postgres", "X_aggregate_grouped", "hidden")
    source = probe.AGGREGATE_HEADER.format(target="postgres")
    source += "query result:\n    from agg\n" + selection
    _, emitted = probe.compile_case(tmp_path, source, item["contract"])
    assert "PIE-S2315" in {d["code"] for d in json.loads(emitted)["diagnostics"]}
    with pytest.raises(execution.CompileRejected) as refused:
        compiled(tmp_path, kind="query", name="result")
    assert refused.value.emission == emitted


def test_a_parameterized_query_compiles_and_names_its_parameters(since):
    """The command emits the unbound v2 template; compiling it keeps the same
    bytes and names each declared parameter, and its bundle gives the same
    unbound template."""
    query = compiled(since, kind="query", name="since", literal_policy="bind-safe")
    assert query.parameters == (("low", "Int", False), ("note", "Text", True))
    assert query.slots == ("Int",)
    assert query.emission is not None
    document = json.loads(query.emission)
    assert document["format"] == "pietto.sql-emission.v2"
    assert [p["name"] for p in document["parameters"]] == ["low", "note"]
    assert compiled(since).parameters == ()
    bundle = execution.export_bundle(query)
    assert json.loads(bundle.payload)["format"] == "pietto.compiled-execution.v3"
    assert execution.export_bundle(query) == bundle
    loaded = execution.load_bundle(
        bundle.payload,
        expected_pin=bundle.pin,
        accepted_producer=bundle.producer,
        accepted_compatibility=bundle.compatibility,
    )
    assert (loaded.origin, loaded.parameters, loaded.slots, loaded.emission) == (
        "bundle",
        query.parameters,
        query.slots,
        None,
    )
    assert execution.export_bundle(loaded) == bundle


def test_a_query_without_a_header_takes_no_parameter_name(query):
    # A query without a header binds an empty mapping and refuses any name.
    execution.execute(
        query, route="postgres_rows", access=access(), premise=PREMISE, parameters={}
    ).close()
    with pytest.raises(execution.RequestRejected) as refused:
        execution.execute(
            query,
            route="postgres_rows",
            access=access(),
            premise=PREMISE,
            parameters={"low": 5},
        )
    assert (refused.value.code, refused.value.detail) == (
        "PIE-R1006",
        "parameter_names_mismatch",
    )


@pytest.mark.parametrize(
    "change,code",
    (
        ({"module": None}, "PIE-R1001"),
        ({"kind": "view"}, "PIE-R1002"),
        ({"dialect": "oracle"}, "PIE-R1002"),
        ({"literal_policy": "bind_safe"}, "PIE-R1002"),
        ({"literal_policy": None}, "PIE-R1001"),
        ({"emission_contract": Path("contract.json")}, "PIE-R1002"),
        ({"name": 7}, "PIE-R1002"),
    ),
)
def test_compile_arguments_are_checked_before_the_project_is_read(
    tmp_path, change, code
):
    with pytest.raises(execution.RequestRejected) as refused:
        compiled(tmp_path / "absent", **change)
    problem = "missing" if code == "PIE-R1001" else "mismatch"
    assert (refused.value.code, refused.value.detail) == (
        code,
        f"compile_argument_{problem}",
    )
    with pytest.raises(execution.RequestRejected, match="PIE-R1001"):
        execution.compile_query(
            None,  # type: ignore[arg-type]
            module="m",
            kind="table",
            name="n",
            dialect="postgres",
            emission_contract="c",
        )


# k is a lag offset, b an ntile bucket count and p an nth_value position; v and
# f are a window value and a lag default, which only their type constrains.


def test_compiled_query_is_created_only_by_compile_query_or_load_bundle(query):
    with pytest.raises(TypeError, match=r"compile_query\(\) or load_bundle\(\)"):
        execution.CompiledQuery()
    with pytest.raises(AttributeError):
        query.dialect = "mysql"  # type: ignore[misc]
    for duplicate in (pickle.dumps, copy.copy, copy.deepcopy):
        with pytest.raises(TypeError):
            duplicate(query)


def test_execute_reports_the_first_refusal_in_the_documented_order(query):
    order = (
        ("query", "SELECT 1", "query_type_mismatch"),
        ("route", "postgres_other", "route_not_admitted"),
        ("access", None, "access_missing"),
        ("premise", None, "premise_missing"),
        ("limits", None, "limits_missing"),
        ("isolation", "read committed", "isolation_not_admitted"),
    )
    for position, (name, _value, detail) in enumerate(order):
        arguments: dict[str, Any] = dict(
            query=query, route="postgres_rows", access=access(), premise=PREMISE
        )
        arguments.update({n: v for n, v, _d in order[position:]})
        target = arguments.pop("query")
        with pytest.raises(execution.RequestRejected) as refused:
            execution.execute(target, **arguments)
        assert refused.value.detail == detail, name


def test_values_are_checked_after_every_type_in_the_documented_order(query):
    """After all presence and type checks (the route's availability right
    after its type), the values of premise, access, isolation (its type
    included) and limits are checked in that order."""
    uncovered = execution.PostgresDeploymentPremise(schemas=("public",))
    socket_host = access(host="/var/run/postgresql")
    wide = execution.ExecutionLimits(batch_rows=5000)
    pairs = (
        (dict(route="mysql_rows", access=None), "route_dialect_mismatch"),
        (dict(premise=uncovered, limits={"seconds": 1}), "limits_type_mismatch"),
        (dict(premise=uncovered, isolation=None), "isolation_missing"),
        (dict(access=socket_host, isolation=5), "access_profile_not_admitted"),
        (dict(isolation=5, limits=wide), "isolation_not_admitted"),
        (
            dict(access=socket_host, premise=uncovered),
            "premise_scope_mismatch",
        ),
        (
            dict(access=socket_host, isolation="read committed"),
            "access_profile_not_admitted",
        ),
        (dict(isolation="read committed", limits=wide), "isolation_not_admitted"),
        (dict(limits=wide), "limits_not_admitted"),
    )
    for changes, detail in pairs:
        arguments: dict[str, Any] = dict(
            route="postgres_rows", access=access(), premise=PREMISE
        )
        arguments.update(changes)
        with pytest.raises(execution.RequestRejected) as refused:
            execution.execute(query, **arguments)
        assert refused.value.detail == detail, changes


def test_omitted_route_access_or_premise_is_a_type_error(query):
    for missing in ("route", "access", "premise"):
        arguments: dict[str, Any] = dict(
            route="postgres_rows", access=access(), premise=PREMISE
        )
        del arguments[missing]
        with pytest.raises(TypeError, match=missing):
            execution.execute(query, **arguments)  # type: ignore[call-arg]


def test_each_execute_is_a_fresh_unopened_attempt(query):
    first = execution.execute(
        query, route="postgres_rows", access=access(), premise=PREMISE
    )
    second = execution.execute(
        query, route="postgres_rows", access=access(), premise=PREMISE
    )
    assert first.attempt != second.attempt and first.route == "postgres_rows"
    assert (first.outcome.end, first.closed) == ("NOT_STARTED", False)
    assert repr(first) == (
        f"ResultHandle(route='postgres_rows', attempt='{first.attempt}',"
        " end='NOT_STARTED')"
    )
    with pytest.raises(TypeError):
        execution.ResultHandle()
    with pytest.raises(TypeError):
        pickle.dumps(first)
    first.close()
    outcome = first.outcome
    assert (outcome.end, outcome.transaction, outcome.cleanup) == (
        "NOT_STARTED",
        "NOT_STARTED",
        "CLOSED",
    )
    assert outcome.remote_source_use_end == "REMOTE_QUIESCENCE_UNCONFIRMED"
    with pytest.raises(execution.HandleMisuse) as misuse:
        first.__enter__()
    assert misuse.value.code == "PIE-R4001"
    assert first.outcome == outcome


def test_missing_arrow_is_refused_before_the_query_reaches_the_server(
    query, clean, sentinel
):
    """A3: with psycopg importable but PyArrow absent, the attempt is refused
    before it connects instead of after the server ran the statement."""
    clean.setitem(sys.modules, "pyarrow", None)
    handle = execution.execute(
        query, route="postgres_rows", access=access(sentinel.port), premise=PREMISE
    )
    with pytest.raises(execution.AttemptFailed) as failed:
        handle.__enter__()
    assert (failed.value.code, failed.value.detail) == (
        "PIE-R2001",
        "dependency_missing",
    )
    assert ended(failed.value).transaction == "NOT_STARTED"
    assert not sentinel.connected()


SELECTION_CHILD = r"""
import ctypes.util, glob, json, os, sys
src, copy, project, scenario, client, port, password = sys.argv[1:]
sys.path[:0] = [copy, src]
if scenario == "fallback":
    # psycopg-binary cannot be loaded, so psycopg falls back to its ctypes
    # implementation; psycopg-binary's own libpq stands in for the system
    # library that implementation searches for.
    import importlib.util
    package = os.path.dirname(importlib.util.find_spec("psycopg_binary").origin)
    (libpq,) = glob.glob(package + ".libs/libpq-*")
    search = ctypes.util.find_library
    ctypes.util.find_library = lambda name: libpq if name == "pq" else search(name)
    sys.modules["psycopg_binary.pq"] = None
elif scenario == "imported":
    import psycopg  # selects its implementation before PSYCOPG_IMPL is set
    os.environ["PSYCOPG_IMPL"] = "binary"
if client == "psycopg":
    import psycopg
    try:
        psycopg.connect(host="127.0.0.1", port=int(port), dbname="app",
            user="reader", password=password, sslmode="disable",
            gssencmode="disable", connect_timeout=5)
    except psycopg.OperationalError as error:
        result = type(error).__name__
else:
    import pietto.execution as pe
    query = pe.compile_query(project, module="main.pietto", kind="table",
        name="active_items", dialect="postgres", emission_contract="contract.json")
    handle = pe.execute(query, route="postgres_rows",
        access=pe.PostgresAccess("127.0.0.1", int(port), "app", "reader",
            password, "disable"),
        premise=pe.PostgresDeploymentPremise(schemas=("fixture", "pg_catalog")))
    try:
        with handle:
            pass
    except pe.AttemptFailed as error:
        result = [error.code, error.detail]
pq = sys.modules.get("psycopg.pq")
print(json.dumps([result, pq and [pq.__impl__, pq.PGconn.__module__]]))
"""


def _select(example, tmp_path, scenario, client, port, *, copy, impl=None, src=None):
    """One fresh interpreter: psycopg's implementation selection in
    `scenario`, then an attempt of the route (`client` "pietto") or a plain
    psycopg.connect. Returns the attempt's code and detail (or the driver
    error), the implementation psycopg selected (None if never imported) and
    the directory of the psycopg_c copy (written first on the path if `copy`).
    The child's Pietto is `src`'s, by default the checkout's."""
    package = tmp_path / "copy" / "psycopg_c"
    if copy:
        api.write_psycopg_c(package.parent)
    result = subprocess.run(
        [
            sys.executable,
            "-I",
            "-B",
            "-c",
            SELECTION_CHILD,
            str(src or LIBRARY),
            str(package.parent),
            str(example),
            scenario,
            client,
            str(port),
            PASSWORD,
        ],
        capture_output=True,
        text=True,
        cwd=tmp_path,
        timeout=120,
        env=child_environment(**({} if impl is None else {"PSYCOPG_IMPL": impl})),
    )
    assert result.returncode == 0, result.stderr
    return (*json.loads(result.stdout), package)


# Whether a psycopg_c copy is first on the path, and the implementation
# psycopg selects there.
REFUSED_SELECTIONS = {
    "copy": (True, ["binary", "psycopg_c"]),
    "imported": (True, ["binary", "psycopg_c"]),
    "fallback": (False, ["python", "psycopg.pq.pq_ctypes"]),
}


@pytest.mark.parametrize("scenario", sorted(REFUSED_SELECTIONS))
def test_no_other_psycopg_implementation_receives_the_connection(
    example, tmp_path, sentinel, scenario
):
    """Trust item 4 (RG-D-L3N2-2, PL.149; l5pgdeps): the extension connects
    with its own client and checks no psycopg distribution, so the route never
    imports psycopg or a findable psycopg_c copy that calls itself binary; only
    the child's own import ("imported") selects an implementation. No refusal,
    and the password never reaches psycopg or the copy."""
    copy, selected = REFUSED_SELECTIONS[scenario]
    outcome, found, package = _select(
        example, tmp_path, scenario, "pietto", sentinel.port, copy=copy, src=LIBRARY
    )
    arrow = importlib.util.find_spec("pyarrow") is not None
    # Nothing answers on the sentinel's port.
    assert outcome == (
        ["PIE-R2004", None] if arrow else ["PIE-R2001", "dependency_missing"]
    )
    imported = scenario == "imported"
    assert found == (selected if imported else None)
    assert (package / "imported").exists() is imported
    assert not (package / "received").exists() and sentinel.connected() is arrow


LOUD_CHILD = r"""
import json, sys
src, copy, project, port = sys.argv[1:]
sys.path[:0] = [copy, src]
import pietto.execution as pe
query = pe.compile_query(project, module="main.pietto", kind="table",
    name="active_items", dialect="postgres", emission_contract="contract.json")
handle = pe.execute(query, route="postgres_rows",
    access=pe.PostgresAccess("127.0.0.1", int(port), "app", "reader", "pw-loud",
        "disable"),
    premise=pe.PostgresDeploymentPremise(schemas=("fixture", "pg_catalog")))
try:
    with handle:
        pass
except pe.AttemptFailed as error:
    result = [error.code, error.detail]
drivers = {"psycopg", "psycopg_binary", "psycopg_c"}
print(json.dumps([result, sorted({n.split(".")[0] for n in sys.modules} & drivers)]))
"""
LOUD_PSYCOPG_C = """
import pathlib
pathlib.Path(__file__).with_name("imported").write_text("yes")
raise SystemExit("a psycopg_c copy was imported")
"""


def test_a_findable_psycopg_c_is_never_imported(example, tmp_path, sentinel):
    """RG-D-L3N2-2 (PL.149; l5pgdeps): a psycopg_c copy first on sys.path
    whose import would end the interpreter is never imported, and after the
    attempt none of psycopg, psycopg_binary and psycopg_c is loaded: the
    extension checks only PyArrow and its client reaches the server."""
    package = tmp_path / "copy" / "psycopg_c"
    package.mkdir(parents=True)
    (package / "__init__.py").write_text(LOUD_PSYCOPG_C)

    def attempt(port):
        result = subprocess.run(
            [sys.executable, "-I", "-B", "-c", LOUD_CHILD, str(LIBRARY)]
            + [str(package.parent), str(example), str(port)],
            capture_output=True,
            text=True,
            cwd=tmp_path,
            timeout=120,
            env=child_environment(),
        )
        assert result.returncode == 0, result.stderr
        return json.loads(result.stdout)

    pytest.importorskip("pyarrow", reason="the extension needs it to connect")
    with api.PostgresStub(auth="password") as stub:
        outcome, loaded = attempt(stub.port)
    assert outcome == ["PIE-R2004", None]
    assert stub.events[0] == ("startup", "reader", "app") and not stub.replied
    assert loaded == [] and not (package / "imported").exists()


@pytest.mark.parametrize("scenario", sorted(REFUSED_SELECTIONS))
def test_psycopg_itself_hands_those_implementations_the_password(
    example, tmp_path, scenario
):
    """Control: in the same state a plain psycopg.connect gives the password
    to the copy, or to the server through the ctypes implementation."""
    copy, selected = REFUSED_SELECTIONS[scenario]
    with api.PostgresStub(auth="password") as stub:
        outcome, found, package = _select(
            example, tmp_path, scenario, "psycopg", stub.port, copy=copy
        )
    assert (outcome, found) == ("OperationalError", selected) and stub.replied
    if copy:
        assert PASSWORD.encode() in (package / "received").read_bytes()


def _attempt(query, connection):
    handle = execution.execute(
        query, route="postgres_rows", access=connection, premise=PREMISE
    )
    with pytest.raises(execution.AttemptFailed) as failed:
        with handle:
            pass
    return failed.value


def test_the_stub_sees_a_password_that_an_unpinned_client_sends():
    """Control: without require_auth the same stub receives the password."""
    import psycopg

    with api.PostgresStub(auth="password") as stub:
        with pytest.raises(psycopg.OperationalError):
            psycopg.connect(
                host="127.0.0.1",
                port=stub.port,
                dbname="app",
                user="reader",
                password=PASSWORD,
                sslmode="disable",
                gssencmode="disable",
                connect_timeout=5,
            )
    assert stub.replied


@pytest.fixture(scope="module")
def tls(tmp_path_factory):
    return api.tls_material(tmp_path_factory.mktemp("tls"))


def test_a_common_name_names_the_host_only_to_libpq(query, clean, tls):
    """RG-SW-23: with `ca_file`, the certificate `common` names the host
    127.0.0.1 only in its common name, beside a DNS SAN of another name. The
    pinned libpq (`verify-full`) falls back to the common name when the
    certificate has no SAN of the host's kind, so it completes the handshake
    and sends the startup; where api.execution runs native, rustls/webpki
    never reads the common name and ends the handshake with an alert. The
    stub never authenticates, so both attempts end with PIE-R2004."""
    pytest.importorskip("pyarrow", reason="the extension needs it to connect")
    with api.PostgresStub(ssl=b"S", tls=api.server_tls(tls, "common")) as stub:
        error = _attempt(
            query, access(stub.port, sslmode="require", ca_file=str(tls["ca"]))
        )
    assert (error.code, error.failure.cause) == ("PIE-R2004", "OperationalError")
    assert stub.events[:2] == [
        ("ssl_request",),
        ("tls_failed", "SSLError"),
    ]
    assert not any(e[0] == "startup" for e in stub.events)


INTERRUPTED_CHILD = r"""
import json, signal, sys
src, project, sslmode, port, password = sys.argv[1:]
sys.path.insert(0, src)
import pietto.execution as pe
query = pe.compile_query(project, module="main.pietto", kind="table",
    name="active_items", dialect="postgres", emission_contract="contract.json")
handle = pe.execute(query, route="postgres_rows",
    access=pe.PostgresAccess("127.0.0.1", int(port), "app", "reader", password, sslmode),
    premise=pe.PostgresDeploymentPremise(schemas=("fixture", "pg_catalog")))
seen = []
def late(*_):
    raise TimeoutError("mine")
signal.signal(signal.SIGUSR1, lambda *_: seen.append("handled"))
signal.signal(signal.SIGUSR2, late)
signal.signal(signal.SIGINT, signal.default_int_handler)
raised = None
try:
    with handle:
        pass
except BaseException as error:
    raised = type(error).__name__
o = handle.outcome
print(json.dumps([seen, raised, o.end, o.primary and [o.primary.code, o.primary.cause],
    o.cancel_requested, o.cancel_sent, o.cancel_observed]))
"""


@pytest.mark.skipif(os.name == "nt", reason="Windows refuses the route")
@pytest.mark.parametrize(
    ("sslmode", "sent", "raised", "code"),
    [
        ("disable", "SIGINT", "KeyboardInterrupt", "PIE-R3008"),
        ("require", "SIGINT", "KeyboardInterrupt", "PIE-R3008"),
        ("require", "SIGUSR2", "TimeoutError", "PIE-R3007"),
    ],
)
def test_a_signal_handler_that_raises_cancels_the_statement_that_runs(
    example, tls, sslmode, sent, raised, code
):
    """Ctrl-C while a call waits for the server ends the call at once and the
    statement at the server; a handler that raises nothing ends neither."""
    pytest.importorskip("pyarrow", reason="the extension needs it to connect")
    server_tls = api.server_tls(tls, "server") if sslmode == "require" else None
    with api.SilentPostgres(PASSWORD, tls=server_tls) as stub:
        arguments = (LIBRARY, example, sslmode, stub.port, PASSWORD)
        child = subprocess.Popen(
            [sys.executable, "-c", INTERRUPTED_CHILD, *map(str, arguments)],
            env=child_environment(),
            stdout=subprocess.PIPE,
            text=True,
        )
        try:
            until = time.monotonic() + 60
            while not stub.events and time.monotonic() < until:
                time.sleep(0.01)
            child.send_signal(signal.Signals["SIGUSR1"])
            time.sleep(0.5)
            assert [event[0] for event in stub.events] == ["statement"]
            child.send_signal(signal.Signals[sent])
            since = time.monotonic()
            out, _ = child.communicate(timeout=60)
        finally:
            child.kill()
            child.wait()
    assert time.monotonic() - since < 5
    assert stub.events[1:] == [("cancel", 7, 11)]
    assert json.loads(out) == [
        ["handled"],
        raised,
        "CANCELLED",
        [code, raised],
        True,
        True,
        True,
    ]


def test_postgres_access_and_premise_refuse_field_assignment():
    """An access or premise stays as constructed: assigning or deleting a field
    is refused, so an execution reaches the server and scope the caller named."""
    access = execution.PostgresAccess(
        "db.example.test", 5432, "app", "reader", "pw", "verify-full", "/ca.pem"
    )
    premise = execution.PostgresDeploymentPremise(schemas=("public",))
    names = ("host", "port", "database", "user", "password", "sslmode", "ca_file")
    for value, fields in ((access, names), (premise, ("schemas", "verify"))):
        for name in fields:
            before = getattr(value, name)
            with pytest.raises(AttributeError):
                setattr(value, name, "elsewhere")
            with pytest.raises(AttributeError):
                delattr(value, name)
            assert getattr(value, name) == before


def test_verify_is_a_keyword_only_mode_that_is_the_catalog_by_default(query):
    """`verify` is keyword-only and "catalog" by default, repr() names it only
    when it is not, and any other value than its three texts is refused with the
    premise's own word at the premise's place among the values, before the
    access's; each mode prepares an attempt. `verify_keys` is gone."""
    schemas = ("fixture", "pg_catalog")
    default = execution.PostgresDeploymentPremise(schemas=schemas)
    assert default.verify == "catalog"
    shown = "PostgresDeploymentPremise(schemas=('fixture', 'pg_catalog')"
    assert repr(default) == shown + ")"
    data = execution.PostgresDeploymentPremise(schemas, verify="data")
    assert repr(data) == shown + ", verify='data')"
    trust = execution.PostgresDeploymentPremise(schemas, verify="trust")
    assert repr(trust) == shown + ", verify='trust')"
    with pytest.raises(TypeError):
        execution.PostgresDeploymentPremise(schemas, "data")  # type: ignore[misc]
    with pytest.raises(TypeError):
        execution.PostgresDeploymentPremise(schemas, verify_keys=True)  # type: ignore[call-arg]
    socket_host = access(host="/var/run/postgresql")
    for value in (True, False, None, "", "Data", b"data"):
        premise = execution.PostgresDeploymentPremise(schemas, verify=value)  # pyright: ignore[reportArgumentType]
        with pytest.raises(execution.RequestRejected) as refused:
            execution.execute(
                query, route="postgres_rows", access=socket_host, premise=premise
            )
        assert (refused.value.code, refused.value.detail) == (
            "PIE-R1002",
            "premise_scope_mismatch",
        ), value
    for premise in (default, data, trust):
        handle = execution.execute(
            query, route="postgres_rows", access=access(), premise=premise
        )
        assert handle.outcome.end == "NOT_STARTED"
        handle.close()
