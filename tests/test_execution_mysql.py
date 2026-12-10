"""Offline MySQL request/owner/protocol boundaries; no database acquisition."""

import json
from dataclasses import replace

import pytest

import _pietto_sql_emission as emission
from _pietto_execution_mysql_access import access
from _pietto_execution_guard_cases import manifest, case_preparation
from _pietto_execution_refinement import capabilities, refined
from _pietto_sql_query_parameters import parameterized_case
from pietto._project.project_execution import (
    PostgresAccess,
    ExecutionError,
    prepare_execution,
)
from pietto._project.project_execution_mysql import MySQLExecution
from pietto._project.project_execution_postgres import PostgresExecution
from pietto._project.project_guard_preparation import prepare_guarded_output
from pietto._project.project_guard_runtime import (
    prepare_guarded_execution,
    ObservedGuardRequest,
)
from pietto._project.project_mysql_view_source import ViewSourceError
from pietto._project.project_refinement import prepare_refinement, TieRefinement
from pietto._project.project_refinement_enumeration import prepare_refined_execution


@pytest.mark.parametrize(
    "name",
    (
        "no_request",
        "bag_one",
        "right_limit_0",
        "right_limit_1",
        "path_whole_positive",
        "refined_pages",
        "refined_violation_outside_page",
    ),
)
def test_exact_mysql_product_entry_shapes(tmp_path, name):
    case = next(c for c in manifest() if c["name"] == name)
    preparation = case_preparation(tmp_path, "mysql", case)
    query = None
    if case["options"].get("refined"):
        query = prepare_refinement(
            preparation.artifact,
            capabilities(preparation.artifact),
            policy=TieRefinement(),
            output=prepare_guarded_output(preparation),
        )
    request = prepare_guarded_execution(preparation, access(), refinement=query)
    owner = MySQLExecution(request)
    assert owner.request is request.execution
    assert owner._connection is None and owner._controller is None
    assert owner.guarded_request is request
    assert (owner.refined_request is None) == (query is None)
    with pytest.raises(ExecutionError, match="EXECUTION_TARGET"):
        PostgresExecution(request)
    with pytest.raises(ValueError):
        MySQLExecution(ObservedGuardRequest(request.program))
    assert "not-a-live-secret" not in repr(request)


def test_ordinary_and_unguarded_refinement_keep_mysql_authority(tmp_path):
    q = refined(tmp_path, "mysql", "G_emission_table_bag", "bag")
    for request in (
        prepare_execution(q.original, access()),
        prepare_refined_execution(q, access()),
    ):
        owner = MySQLExecution(request)
        assert owner.request.artifact is q.original
        assert owner.guarded_request is None
        with pytest.raises(ExecutionError, match="EXECUTION_TARGET"):
            PostgresExecution(request)
    with pytest.raises(ExecutionError, match="EXECUTION_TARGET"):
        prepare_execution(
            q.original,
            PostgresAccess("127.0.0.1", 5432, "lab", "reader", "not-live", "disable"),
        )


def test_access_and_value_mutation_precede_any_connection(tmp_path):
    q = refined(tmp_path, "mysql", "G_emission_table_bag", "bag")
    for a in (
        replace(access(), host="example.invalid"),
        replace(access(), loopback_tls_exception=False),
        replace(access(), transaction_observation="caller_assertion"),
        replace(access(), ca_file=""),
        replace(access(), port=True),
    ):
        with pytest.raises(ExecutionError):
            prepare_execution(q.original, a)
    request = prepare_execution(q.original, access())
    owner = MySQLExecution(request)
    object.__setattr__(request.access, "roles", "foreign")
    with pytest.raises(ExecutionError, match="EXECUTION_RESOURCE_IDENTITY"):
        owner.open()
    assert owner._connections == [] and owner.control_joined


def test_a_parameterized_template_is_refused_before_any_connection(tmp_path):
    body = "query result(low: Int):\n    from rows\n    where id > low\n"
    body += "    select:\n        display_text = text\n"
    _, outcome = parameterized_case(tmp_path, "mysql", body)
    assert outcome.status == "VERIFIED"
    # No live binder exists for a header parameter yet.
    with pytest.raises(ExecutionError, match="EXECUTION_PRODUCER_NOT_DELIVERED"):
        prepare_execution(outcome.artifact, access())


def test_native_statement_rejects_foreign_owner():
    from pietto._project.project_execution_mysql_native import NativeStatement

    with pytest.raises(ExecutionError, match="MYSQL_STATEMENT_OWNER"):
        NativeStatement(object(), b"SELECT 1", (), "query")


def test_mysql_failure_preserves_vendor_code_without_changing_pg_record():
    from dataclasses import asdict
    from pietto._project.project_execution_mysql_native import failure
    from pietto._project.project_execution import ExecutionFailure

    class NativeError(Exception):
        errno = 1317
        sqlstate = "70100"

    assert asdict(failure(NativeError(), "read")) == {
        "phase": "read",
        "kind": "NativeError",
        "sqlstate": "70100",
        "vendor_code": 1317,
    }
    assert set(asdict(ExecutionFailure("read", "Error"))) == {
        "phase",
        "kind",
        "sqlstate",
    }


@pytest.mark.parametrize("control", (False, True))
def test_mysql_native_connection_disables_attributes_and_trace_context(
    control, monkeypatch
):
    """Both private sessions must opt out before Connector/Python configures them."""
    from types import SimpleNamespace
    from pietto._project import project_execution_mysql_native as native

    class CheckpointReached(Exception):
        pass

    class Connection:
        created = []

        def __init__(self):
            self._authenticator = SimpleNamespace(
                _switch_auth_strategy=lambda *args, **kwargs: None,
                setup_ssl=lambda *args, **kwargs: None,
            )
            self.otel_context_propagation = True
            self.calls = []
            type(self).created.append(self)

        def connect(self, **kwargs):
            self.calls.append((self.otel_context_propagation, kwargs))

    module = SimpleNamespace(
        MySQLConnection=Connection,
        ClientFlag=SimpleNamespace(CONNECT_ARGS=1 << 20),
    )
    monkeypatch.setattr(native, "drivers", lambda: (module,))
    calls = []

    def checkpoint():
        calls.append(None)
        if len(calls) == 2:
            raise CheckpointReached

    owner = SimpleNamespace(
        _connections=[],
        _connection=None,
        _owned_connection=None,
        _control_connection=None,
        _owned_control_connection=None,
        control_events=[],
        request=SimpleNamespace(access=access()),
        _checkpoint=checkpoint,
        _remaining=lambda: 5,
    )
    with pytest.raises(CheckpointReached):
        native.connect(owner, control=control)
    (connection,) = Connection.created
    enabled, kwargs = connection.calls[0]
    assert enabled is False
    assert kwargs["client_flags"] == [-(1 << 20)]
    assert "conn_attrs" not in kwargs
    assert owner._connections == [connection]
    if control:
        assert owner._owned_control_connection is connection
    else:
        assert owner._owned_connection is connection


@pytest.mark.parametrize(
    "explain,diagnostic,accepted",
    (
        (True, ("Note", 1003, "rewritten plan"), True),
        (False, ("Note", 1003, "rewritten plan"), False),
        (True, ("Warning", 3135, "mode warning"), False),
        (True, ("Note", 9999, "unknown"), False),
    ),
)
def test_only_explain_plan_note_has_a_purpose_bound_exception(
    explain, diagnostic, accepted
):
    from types import SimpleNamespace
    from pietto._project.project_execution_mysql_native import read_control
    from pietto._project.project_execution import ExecutionLimits

    class Cursor:
        description = ()
        warning_count = 1

        def execute(self, sql, arguments=()):
            pass

        def fetchmany(self, count):
            return [diagnostic]

        def fetchone(self):
            return None

        def close(self):
            pass

    connection = SimpleNamespace(unread_result=False, cursor=lambda **options: Cursor())
    owner = SimpleNamespace(
        _connection=connection,
        _checkpoint=lambda: None,
        _charge_internal=lambda rows: None,
        _controls=[],
        _cleanup_errors=[],
        control_events=[],
        request=SimpleNamespace(limits=ExecutionLimits()),
    )
    if accepted:
        assert read_control(owner, "EXPLAIN SELECT * FROM `v`", explain=explain) == (
            (),
            (),
        )
        assert owner.control_events == [("explain_notes", (("Note", 1003),))]
    else:
        with pytest.raises(ExecutionError, match="MYSQL_CONTROL_WARNING"):
            read_control(owner, "EXPLAIN SELECT * FROM `v`", explain=explain)
    assert owner._controls == []


@pytest.mark.parametrize("damage", ("sql", "purpose", "arguments", "foreign_statement"))
def test_native_submission_is_bound_to_original_authority(tmp_path, damage):
    from pietto._project.project_execution_mysql_native import NativeStatement

    q = refined(tmp_path, "mysql", "G_emission_table_bag", "bag")
    owner = MySQLExecution(prepare_execution(q.original, access()))
    statement = NativeStatement(owner, q.original.rendered.sql, (), "query")
    owner._statement = statement
    owner._verify_submission(statement)
    if damage == "sql":
        statement.sql += b"; SELECT 1"
    elif damage == "purpose":
        statement.purpose = "page"
    elif damage == "arguments":
        statement.arguments = (1,)
    else:
        statement = NativeStatement(owner, q.original.rendered.sql, (), "query")
    with pytest.raises(ValueError):
        owner._verify_submission(statement)
    assert owner._connections == []


def test_unstarted_control_thread_can_be_cleaned_without_a_join_error():
    from types import SimpleNamespace
    from pietto._project.project_execution_mysql_control import MySQLControl

    owner = SimpleNamespace(attempt="offline", control_events=[])
    control = MySQLControl(owner)
    control.join()
    assert control.thread.ident is None and not control.thread.is_alive()


@pytest.mark.parametrize(
    "changed", ("server", "account", "role", "database", "epoch_shape")
)
def test_native_epoch_requires_same_server_and_explicit_control_context(
    monkeypatch, changed
):
    from types import SimpleNamespace
    from pietto._project import project_execution_mysql_context as context

    row = [
        7,
        11,
        "ACTIVE",
        "READ ONLY",
        "REPEATABLE READ",
        "NO",
        "server-a",
        "pietto_query@%",
        "NONE",
        "phase66",
    ]
    owner = SimpleNamespace(
        _connection=object(),
        _control_connection=object(),
        session_id=3,
        request=SimpleNamespace(access=access(), isolation="stable"),
        context=(None,) * 14 + ("server-a",),
    )
    monkeypatch.setattr(
        context, "read_control", lambda *args, **kwargs: ((), (tuple(row),))
    )
    assert context.native_epoch(owner, control=True) == tuple(row)
    if changed == "epoch_shape":
        row.pop()
    else:
        row[{"server": 6, "account": 7, "role": 8, "database": 9}[changed]] = "foreign"
    with pytest.raises(ExecutionError, match="MYSQL_TRANSACTION_OBSERVATION_REQUIRED"):
        context.native_epoch(owner, control=True)


def test_observed_source_eof_does_not_complete_early_consumer_delivery(tmp_path):
    q = refined(tmp_path, "mysql", "G_emission_table_bag", "bag")
    owner = MySQLExecution(prepare_execution(q.original, access()))
    owner._source = "EOF"
    owner._delivery = "OPEN"
    owner.close()
    assert owner.outcome.source == "EOF"
    assert owner.outcome.delivery == "INCOMPLETE"
    assert owner.outcome.transaction == "NOT_STARTED"


def test_mysql_terminal_owner_fact_is_first_winner(tmp_path):
    q = refined(tmp_path, "mysql", "G_emission_table_bag", "bag")
    owner = MySQLExecution(prepare_execution(q.original, access()))

    assert owner.cancel() == {
        "requested": True,
        "sent": False,
        "observed": False,
        "late": False,
    }
    assert owner._terminal == "CANCELLED" and owner._cancel.is_set()
    assert owner.cancel(deadline=True) == {
        "requested": False,
        "sent": False,
        "observed": False,
        "late": True,
    }
    assert owner._terminal == "CANCELLED" and not owner.deadline_expired


@pytest.mark.parametrize(
    "damage", ("false", "string", "access", "sources", "scope", "basis")
)
def test_explicit_deployment_declares_exact_access_and_source_scope(tmp_path, damage):
    from pietto._project.project_execution import MySQLDeploymentPremise

    artifact = refined(tmp_path, "mysql", "G_emission_table_bag", "bag").original
    a = access()
    premise = MySQLDeploymentPremise(a, artifact.request.sources, ("phase66",))
    bad = {
        "false": False,
        "string": "accepted",
        "access": replace(premise, access=access()),
        "sources": replace(premise, sources=()),
        "scope": replace(premise, schemas=("elsewhere",)),
        "basis": replace(premise, basis="NATIVE_LOCKED"),
    }[damage]
    with pytest.raises(ExecutionError, match="MYSQL_DEPLOYMENT_PREMISE"):
        prepare_execution(artifact, a, mysql_deployment=bad)
    owner = MySQLExecution(prepare_execution(artifact, a, mysql_deployment=premise))
    object.__setattr__(premise, "schemas", ("elsewhere",))
    with pytest.raises(ExecutionError, match="EXECUTION_RESOURCE_IDENTITY"):
        owner.open()
    assert owner._connections == []


def test_explicit_premise_reaches_metadata_but_does_not_replace_qualification(
    tmp_path, monkeypatch
):
    from pietto._project.project_execution import MySQLDeploymentPremise
    from pietto._project import project_execution_mysql_context as context

    artifact = refined(tmp_path, "mysql", "G_emission_table_bag", "bag").original
    a = access()
    owner = MySQLExecution(
        prepare_execution(
            artifact,
            a,
            mysql_deployment=MySQLDeploymentPremise(
                a, artifact.request.sources, ("phase66",)
            ),
        )
    )
    monkeypatch.setattr(owner, "_refresh", lambda: None)
    calls = []

    def metadata(_, sql, args=()):
        calls.append(sql)
        return (), ((1,),) if sql == "SELECT @@sql_quote_show_create" else ()

    monkeypatch.setattr(context, "read_control", metadata)
    with pytest.raises(ExecutionError, match="MYSQL_SOURCE_METADATA_REQUIRED"):
        context.qualify_sources(owner)
    assert len(calls) == 2 and "information_schema.TABLES" in calls[-1]
    assert owner._qualification is None
    assert owner.assurance["native_lifetime_protection"] == "NOT_DEMONSTRATED"
    assert owner.assurance["premise_compliance"] == "NOT_INDEPENDENTLY_VERIFIED"


def test_data_only_qualification_and_cross_attempt_grafts_never_create_live_authority(
    tmp_path,
):
    from pietto._project.project_execution_mysql_context import MySQLSourceQualification

    artifact = refined(tmp_path, "mysql", "G_emission_table_bag", "bag").original
    first = MySQLExecution(prepare_execution(artifact, access()))
    second = MySQLExecution(prepare_execution(artifact, access()))
    data = MySQLSourceQualification(
        first, first.request, None, (), (), (), (), (), ((), (), ())
    )
    first._qualification = first._owned_qualification = data
    with pytest.raises(ExecutionError, match="MYSQL_SOURCE_QUALIFICATION_IDENTITY"):
        data.verify(first)
    second._qualification = second._owned_qualification = data
    with pytest.raises(ExecutionError, match="MYSQL_SOURCE_QUALIFICATION_IDENTITY"):
        data.verify(second)


def test_discovered_dependency_cannot_widen_accepted_scope(tmp_path, monkeypatch):
    from pietto._project.project_execution import MySQLDeploymentPremise
    from pietto._project import project_execution_mysql_context as context

    artifact = refined(tmp_path, "mysql", "G_emission_table_bag", "bag").original
    a = access()
    owner = MySQLExecution(
        prepare_execution(
            artifact,
            a,
            mysql_deployment=MySQLDeploymentPremise(
                a, artifact.request.sources, ("phase66",)
            ),
        )
    )
    monkeypatch.setattr(owner, "_refresh", lambda: None)
    calls = []
    source = artifact.request.sources[0]

    def read(_, sql, args=()):
        calls.append((sql, args))
        if sql == "SELECT @@sql_quote_show_create":
            return (), ((1,),)
        if "information_schema.TABLES" in sql:
            return (), (("VIEW", None),)
        return (), (
            (
                source.name,
                "CREATE ALGORITHM=UNDEFINED DEFINER=`root`@`%` SQL SECURITY DEFINER VIEW `"
                + source.name
                + "` AS select `t`.`id` AS `id` from `outside`.`t`",
                "utf8mb4",
                "utf8mb4_0900_bin",
            ),
        )

    monkeypatch.setattr(context, "read_control", read)
    with pytest.raises(ExecutionError, match="MYSQL_DEPLOYMENT_PREMISE_SCOPE"):
        context.qualify_sources(owner)
    assert len(calls) == 3 and not any(
        args and args[0] == "outside" for _, args in calls
    )
    assert owner._qualification is None


def test_deadline_after_commit_ack_preserves_commit_but_refuses_completion(
    tmp_path, monkeypatch
):
    import time
    from types import SimpleNamespace
    from pietto._project.project_execution import ExecutionLimits
    from pietto._project import project_execution_mysql as product

    artifact = refined(tmp_path, "mysql", "G_emission_table_bag", "bag").original
    owner = MySQLExecution(
        prepare_execution(artifact, access(), limits=ExecutionLimits(seconds=1))
    )
    owner._started = time.monotonic()
    owner._transaction = "OPEN"
    owner._source, owner._delivery = "EOF", "COMPLETE"
    connection = SimpleNamespace(
        unread_result=False, in_transaction=True, shutdown=lambda: None
    )
    control = SimpleNamespace()
    owner._connection = owner._owned_connection = connection
    owner._control_connection = owner._owned_control_connection = control
    owner._transport = owner._control_transport = ("fixture-transport",)
    owner._epoch = owner._initial_epoch = (1, 2, "ACTIVE", "READ ONLY")
    owner._connections.append(connection)
    monkeypatch.setattr(product, "transport_state", lambda c: ("fixture-transport",))

    def commit(_, sql, arguments=(), **options):
        from pietto._project.project_execution_mysql_context import EPOCH_SQL

        if sql == EPOCH_SQL:
            assert options["connection"] is control and options["cleanup"] is True
            return (), (owner._initial_epoch,)
        assert sql == "COMMIT"
        owner._started = time.monotonic() - 2
        return (), ()

    monkeypatch.setattr(product, "read_control", commit)
    owner._finish(True)
    assert owner.outcome.transaction == "COMMIT_ACK"
    assert owner.outcome.delivery == "FAILED"
    failure = owner.outcome.primary
    assert failure is not None and failure.kind == "TimeoutError"
    assert owner.deadline_expired and owner.outcome.cancel_requested


def test_a_statement_error_keeps_the_transaction_and_is_rolled_back(
    tmp_path, monkeypatch
):
    """MySQL does not end the transaction on a statement error such as 1242,
    and the connector clears `unread_result` when it raises one: finalization
    checks the original transaction and sends ROLLBACK (PostgreSQL instead
    leaves an aborted transaction UNKNOWN)."""
    import time
    from types import SimpleNamespace

    import mysql.connector.errors as mysql_errors

    from pietto._project import project_execution_mysql as product
    from pietto._project.project_execution_mysql_context import EPOCH_SQL

    artifact = refined(tmp_path, "mysql", "G_emission_table_bag", "bag").original
    owner = MySQLExecution(prepare_execution(artifact, access()))
    owner._started = time.monotonic()
    owner._transaction = "OPEN"
    connection = SimpleNamespace(
        unread_result=False, in_transaction=True, shutdown=lambda: None
    )
    control = SimpleNamespace()
    owner._connection = owner._owned_connection = connection
    owner._control_connection = owner._owned_control_connection = control
    owner._transport = owner._control_transport = ("fixture-transport",)
    owner._epoch = owner._initial_epoch = (1, 2, "ACTIVE", "READ ONLY")
    owner._connections.append(connection)
    monkeypatch.setattr(product, "transport_state", lambda c: ("fixture-transport",))
    sent = []

    def control_statement(_, sql, arguments=(), **options):
        sent.append(sql)
        return (), ((owner._initial_epoch,) if sql == EPOCH_SQL else ())

    monkeypatch.setattr(product, "read_control", control_statement)
    error = mysql_errors.get_mysql_exception(
        1242, "Subquery returns more than 1 row", "21000"
    )
    owner._failed(error, "query")
    assert sent == [EPOCH_SQL, "ROLLBACK"]
    outcome = owner.outcome
    assert (outcome.transaction, outcome.delivery, outcome.cleanup_failures) == (
        "ROLLBACK_ACK",
        "FAILED",
        (),
    )
    assert outcome.primary is not None
    assert (outcome.primary.phase, outcome.primary.sqlstate) == ("query", "21000")


def test_catalog_persistent_table_does_not_qualify_temporary_shadow(
    tmp_path, monkeypatch
):
    from pietto._project.project_execution import MySQLDeploymentPremise
    from pietto._project import project_execution_mysql_context as context
    from pietto._project.project_execution_source import identifier

    artifact = refined(tmp_path, "mysql", "G_emission_table_bag", "bag").original
    a = access()
    owner = MySQLExecution(
        prepare_execution(
            artifact,
            a,
            mysql_deployment=MySQLDeploymentPremise(
                a, artifact.request.sources, ("phase66",)
            ),
        )
    )
    monkeypatch.setattr(owner, "_refresh", lambda: None)
    source = artifact.request.sources[0]

    def read(_, sql, args=()):
        if sql == "SELECT @@sql_quote_show_create":
            return (), ((1,),)
        if "information_schema.TABLES" in sql:
            return (), (("BASE TABLE", "InnoDB"),)
        assert sql.startswith("SHOW CREATE TABLE")
        return (), (
            (
                source.name,
                "CREATE TEMPORARY TABLE "
                + identifier(source.name, family="mysql")
                + " (`id` bigint) ENGINE=MyISAM",
            ),
        )

    monkeypatch.setattr(context, "read_control", read)
    with pytest.raises(ExecutionError, match="MYSQL_SOURCE_PERSISTENT_IDENTITY"):
        context.qualify_sources(owner)
    assert owner._qualification is None


def _source_closure(root, shape, size):
    """The views (by name, their texts' bodies) and tables of a source."""

    def view(*below):
        return " union all ".join(
            f"select `x`.`id` AS `id` from `{b}` `x`" for b in below
        )

    if shape == "bytes":
        return {}, {root: size}
    if shape == "objects":
        tables = [f"t{i}" for i in range(size - 5)]
        views = {f"g{i}": view(*tables[i::4]) for i in range(4)}
        return views | {root: view(*views)}, dict.fromkeys(tables)
    if shape == "chain":
        path = [root] + [f"d{i}" for i in range(1, size)] + ["t"]
    else:
        path = [f"b{i}" for i in range(1, size[0] + 1)] + ["a", "t"]
    views = {a: view(b) for a, b in zip(path, path[1:])}
    if shape == "diamond":
        views[root] = view(*(("a", "b1") if size[1] == "a" else ("b1", "a")))
    return views, {"t": None}


@pytest.mark.parametrize(
    "shape,size,expected",
    (
        ("chain", 47, 48),
        ("chain", 48, (ViewSourceError, "MYSQL_VIEW_SECURITY_LIMIT")),
        ("chain", 49, (ExecutionError, "MYSQL_VIEW_DEPENDENCY_CYCLE")),
        ("diamond", (47, "a"), (ViewSourceError, "MYSQL_VIEW_SECURITY_LIMIT")),
        ("diamond", (47, "b1"), (ExecutionError, "MYSQL_VIEW_DEPENDENCY_CYCLE")),
        ("diamond", (48, "a"), (ExecutionError, "MYSQL_VIEW_DEPENDENCY_CYCLE")),
        ("objects", 128, 128),
        ("objects", 129, (ExecutionError, "MYSQL_VIEW_OBJECT_LIMIT")),
        ("bytes", 262144, 1),
        ("bytes", 262145, (ExecutionError, "MYSQL_VIEW_DEFINITION_SIZE")),
    ),
)
def test_source_reader_bounds_hold_at_the_documented_numbers(
    tmp_path, monkeypatch, shape, size, expected
):
    """docs/execution.md#mysql-rows: more than 128 tables and views, more than
    262,144 bytes of SHOW CREATE text and a table or view that the reader
    reaches more than 48 levels below a source are refused as the attempt
    reads the definitions. A chain puts t `size` levels below the source. In
    a diamond, the source reads a, which reads t, and b1 -> ... -> bk -> a;
    the reader reads a once, on the first path. With k = 47, a is 48 levels
    down the chain: the reader reaches t 49 levels down only when b1 comes
    first; with a first, only the invocation path is too deep. With k = 48,
    the reader reaches a itself 49 levels down, whichever comes first. An
    admitted closure stops only at the live qualification."""
    from pietto._project.project_execution import MySQLDeploymentPremise
    from pietto._project import project_execution_mysql_context as context
    from pietto._project.project_execution_source import identifier

    artifact = refined(tmp_path, "mysql", "G_emission_table_bag", "bag").original
    a = access()
    owner = MySQLExecution(
        prepare_execution(
            artifact,
            a,
            mysql_deployment=MySQLDeploymentPremise(
                a, artifact.request.sources, ("phase66",)
            ),
        )
    )
    monkeypatch.setattr(owner, "_refresh", lambda: None)
    views, tables = _source_closure(artifact.request.sources[0].name, shape, size)
    keys = []

    def read(_, sql, args=()):
        if sql == "SELECT @@sql_quote_show_create":
            return (), ((1,),)
        if "information_schema.TABLES" in sql:
            keys.append(args[1])
            return (), (
                ("VIEW", None) if args[1] in views else ("BASE TABLE", "InnoDB"),
            )
        if "information_schema.COLUMNS" in sql:
            return (), (("id", "", ""),)
        name = keys[-1]
        quoted = identifier(name, family="mysql")
        if sql.startswith("SHOW CREATE VIEW"):
            head = "CREATE ALGORITHM=UNDEFINED DEFINER=`root`@`%` SQL SECURITY INVOKER"
            text = f"{head} VIEW {quoted} AS {views[name]}"
            return (), ((name, text, "utf8mb4", "utf8mb4_0900_bin"),)
        text = f"CREATE TABLE {quoted} (`id` bigint) ENGINE=InnoDB"
        length = tables[name]
        if length is not None:
            text += " COMMENT='" + "a" * (length - len(text.encode()) - 11) + "'"
            assert len(text.encode()) == length
        return (), ((name, text),)

    monkeypatch.setattr(context, "read_control", read)
    if type(expected) is int:
        with pytest.raises(ExecutionError, match="MYSQL_SOURCE_QUALIFICATION_IDENTITY"):
            context.qualify_sources(owner)
        assert len(owner._sources) == expected
    else:
        with pytest.raises(expected[0]) as caught:
            context.qualify_sources(owner)
        assert type(caught.value) is expected[0] and caught.value.args == expected[1:]
        assert owner._qualification is None


@pytest.mark.parametrize(
    "reverse,refused,count,expected",
    (
        (False, {}, 4, ("PIE-R3999", "MYSQL_SOURCE_QUALIFICATION_IDENTITY")),
        (True, {}, 4, ("PIE-R3999", "MYSQL_SOURCE_QUALIFICATION_IDENTITY")),
        (
            False,
            {"phase66 set right é": "VIEW", "registry phase66 set left é": "MyISAM"},
            2,
            ("PIE-R2007", "MYSQL_VIEW_LEXICAL_CONTEXT"),
        ),
    ),
)
def test_source_reader_reads_sources_then_registry_relations_in_contract_order(
    tmp_path, monkeypatch, reverse, refused, count, expected
):
    """docs/execution.md#mysql-rows: the reader takes the query's sources in
    contract order, then the registry relation of each R2 source input in the
    same order, so the first refusal on that order decides the code. A union
    reads two sources, whose contract entries are kept or reversed; with every
    object admitted, the reader reads all four, and the closure stops only at
    the live qualification. With the later source a view that MySQL records
    under utf8mb4_0900_ai_ci and the first registry relation a MyISAM table,
    it stops at the view: PIE-R2007, not the table's PIE-R3999."""
    from pietto._project.project_execution import MySQLDeploymentPremise
    from pietto._project import project_execution_mysql_context as context
    from pietto._project.project_execution_source import identifier
    from pietto.execution import _failures as errors

    item = emission.fixture("mysql", "S_set_forms", "union_all")
    contract = json.loads(item["contract"])
    if reverse:
        contract["sources"].reverse()
    names = [s["relation"]["name"] for s in contract["sources"]]
    checked, outcome = emission.build_case(
        tmp_path, item["source"], json.dumps(contract, ensure_ascii=False)
    )
    artifact = outcome.artifact
    assert checked.verified and artifact is not None
    query = prepare_refinement(
        artifact,
        tuple(
            replace(c, registry_name="registry " + c.source.name)
            for c in capabilities(artifact)
        ),
        policy=TieRefinement(),
    )
    a = access()
    owner = MySQLExecution(
        prepare_refined_execution(
            query,
            a,
            mysql_deployment=MySQLDeploymentPremise(
                a, artifact.request.sources, ("phase66",)
            ),
        )
    )
    monkeypatch.setattr(owner, "_refresh", lambda: None)
    keys = []

    def read(_, sql, args=()):
        if sql == "SELECT @@sql_quote_show_create":
            return (), ((1,),)
        if "information_schema.TABLES" in sql:
            keys.append(args)
            kind = refused.get(args[1], "InnoDB")
            return (), (("VIEW", None) if kind == "VIEW" else ("BASE TABLE", kind),)
        if "information_schema.COLUMNS" in sql:
            return (), (("id", "", ""),)
        name = keys[-1][1]
        quoted = identifier(name, family="mysql")
        if sql.startswith("SHOW CREATE VIEW"):
            head = "CREATE ALGORITHM=UNDEFINED DEFINER=`root`@`%` SQL SECURITY INVOKER"
            text = f"{head} VIEW {quoted} AS select `x`.`id` AS `id` from `t` `x`"
            return (), ((name, text, "utf8mb4", "utf8mb4_0900_ai_ci"),)
        engine = refused.get(name, "InnoDB")
        return (), ((name, f"CREATE TABLE {quoted} (`id` bigint) ENGINE={engine}"),)

    monkeypatch.setattr(context, "read_control", read)
    with pytest.raises((ExecutionError, ViewSourceError)) as caught:
        context.qualify_sources(owner)
    order = [*names, *("registry " + name for name in names)]
    assert keys == [("phase66", name) for name in order[:count]]
    refusal = errors.attempt_failure(
        caught.value, phase="admission", deadline=False, connected=True
    )
    assert (refusal.code, refusal.detail) == expected
    assert (owner._qualification is None) == bool(refused)


def test_open_verification_is_inside_attempt_deadline_before_connect(
    tmp_path, monkeypatch
):
    from pietto._project.project_execution import ExecutionLimits
    from pietto._project import project_execution_mysql as product

    artifact = refined(tmp_path, "mysql", "G_emission_table_bag", "bag").original
    owner = MySQLExecution(
        prepare_execution(artifact, access(), limits=ExecutionLimits(seconds=1))
    )
    ticks = iter((10.0, 12.0))
    from types import SimpleNamespace

    monkeypatch.setattr(product, "time", SimpleNamespace(monotonic=lambda: next(ticks)))
    monkeypatch.setattr(product, "verify_execution_request", lambda request: None)
    monkeypatch.setattr(
        product,
        "connect",
        lambda *a, **kw: (_ for _ in ()).throw(AssertionError("late connection")),
    )
    with pytest.raises(TimeoutError, match="EXECUTION_DEADLINE"):
        owner.open()
    assert owner._connections == [] and owner.control_joined
    assert owner.outcome.delivery == "FAILED" and owner.deadline_expired


@pytest.mark.parametrize(
    "damage", ({"status_flag": 8193 | 8}, {"status_flag": 1}, {"warning_count": 1})
)
def test_native_eof_requires_readonly_epoch_without_warnings_or_more_results(damage):
    from pietto._project.project_execution_mysql_native import NativeStatement

    statement = object.__new__(NativeStatement)
    packet = dict(status_flag=8193, warning_count=0)
    statement._packet(packet)
    with pytest.raises(ExecutionError, match="MYSQL_PROTOCOL_STATUS"):
        statement._packet(dict(packet, **damage))


def _row(value):
    """A binary-protocol row of one BIGINT column."""
    return b"\x00\x00" + value.to_bytes(8, "little", signed=True)


def _scripted_statement(*payloads):
    """An executed statement whose pinned driver reads these result packets;
    past the script the server sends nothing (the driver's read timeout)."""
    from types import SimpleNamespace
    from typing import Any, cast

    from mysql.connector.connection import MySQLConnection
    from mysql.connector.constants import FieldType
    from mysql.connector.errors import ReadTimeoutError
    from mysql.connector.protocol import MySQLProtocol
    from pietto._project.project_execution_mysql_native import NativeStatement

    packets = [
        len(p).to_bytes(3, "little") + bytes([i]) + p for i, p in enumerate(payloads)
    ]

    def recv(read_timeout):
        if not packets:
            # The pinned driver's own read-timeout error, errno included; not
            # the server's max_execution_time error 3024.
            raise ReadTimeoutError(errno=3024)
        return packets.pop(0)

    connection = MySQLConnection()
    connection._protocol = MySQLProtocol()
    connection._socket = cast(Any, SimpleNamespace(recv=recv))
    connection.unread_result = True
    statement = object.__new__(NativeStatement)
    statement.owner = cast(
        Any,
        SimpleNamespace(
            _begin_operation=lambda _: None,
            _end_operation=lambda _: None,
            _timeout=lambda: 10,
            _checkpoint=lambda: None,
            _source="READING",
        ),
    )
    statement.verify = lambda: None
    statement.connection, statement.purpose = connection, "query"
    statement.metadata = (("v", FieldType.LONGLONG, None, None, None, None, 1, 0, 63),)
    statement.executed, statement.terminal = True, None
    return statement, packets


@pytest.mark.parametrize("count", (2, 256))
def test_native_fetch_raises_a_server_error_that_follows_a_row(count):
    """The pinned read_binary_result appends the previous row again when an
    ERR packet follows one: a 2-row fetch returned it twice as data and a
    larger one waited for the read timeout, losing the SQLSTATE."""
    from mysql.connector.errors import DataError
    from pietto._project.project_execution_mysql_native import MySQLFailure, failure

    error = b"\xff" + (1690).to_bytes(2, "little") + b"#22003BIGINT out of range"
    statement, packets = _scripted_statement(_row(-1), error)
    with pytest.raises(DataError) as raised:
        statement.fetch(count)
    assert packets == [] and not statement.connection.unread_result
    assert failure(raised.value, "query") == MySQLFailure(
        "query", "DataError", "22003", 1690
    )


def test_native_rowset_read_raises_a_server_error_that_follows_its_rows():
    """A guard or page read of at most 3 rows counted the repeated row as a
    fourth and failed with MYSQL_ROWSET_ARITY instead of the server error."""
    from types import SimpleNamespace
    from typing import Any, cast

    from mysql.connector.errors import DataError
    from pietto._project.project_execution_mysql import MySQLExecution
    from pietto._project.project_execution_mysql_native import MySQLFailure, failure

    error = b"\xff" + (1242).to_bytes(2, "little") + b"#21000Subquery returns rows"
    statement, packets = _scripted_statement(_row(1), _row(2), _row(3), error)
    owner = cast(
        Any,
        SimpleNamespace(
            request=SimpleNamespace(limits=SimpleNamespace(batch_rows=256)),
            _charge_internal=lambda rows: None,
        ),
    )
    with pytest.raises(DataError) as raised:
        MySQLExecution._complete_rows(owner, statement, 3)
    assert packets == []
    assert failure(raised.value, "guard") == MySQLFailure(
        "guard", "DataError", "21000", 1242
    )


def test_native_fetch_stops_at_its_count_and_at_the_eof():
    eof = b"\xfe\x00\x00\x01\x20"
    statement, packets = _scripted_statement(_row(1), _row(2), _row(3), eof)
    assert statement.fetch(2) == ((1,), (2,))
    assert len(packets) == 2 and statement.terminal is None
    assert statement.fetch(2) == ((3,),)
    assert statement.terminal == dict(status_flag=8193, warning_count=0)
    assert packets == [] and statement.owner._source == "EOF"
    assert not statement.connection.unread_result


def test_cancel_after_request_verification_precedes_connection(tmp_path, monkeypatch):
    from pietto._project import project_execution_mysql as product

    artifact = refined(tmp_path, "mysql", "G_emission_table_bag", "bag").original
    owner = MySQLExecution(prepare_execution(artifact, access()))
    verify = product.verify_execution_request

    def canceled(request):
        verify(request)
        owner.cancel()

    monkeypatch.setattr(product, "verify_execution_request", canceled)
    monkeypatch.setattr(
        product,
        "connect",
        lambda *a, **kw: (_ for _ in ()).throw(AssertionError("canceled connect")),
    )
    with pytest.raises(ExecutionError, match="EXECUTION_CANCELED"):
        owner.open()
    assert owner.outcome.delivery == "FAILED" and owner._connections == []


def test_registered_partial_control_connection_is_closed(tmp_path, monkeypatch):
    from types import SimpleNamespace
    from pietto._project import project_execution_mysql as product

    artifact = refined(tmp_path, "mysql", "G_emission_table_bag", "bag").original
    owner = MySQLExecution(prepare_execution(artifact, access()))
    closed = []

    def connection(owner_, *, control=False):
        handle = SimpleNamespace(
            connection_id=8 if control else 7,
            unread_result=False,
            shutdown=lambda: closed.append(control),
        )
        owner_._connections.append(handle)
        if control:
            owner_._control_connection = owner_._owned_control_connection = handle
            raise OSError("injected partial control handshake")
        owner_._connection = owner_._owned_connection = handle
        return handle

    monkeypatch.setattr(product, "connect", connection)
    with pytest.raises(OSError, match="partial control"):
        owner.open()
    assert closed == [True, False] and owner.control_joined
    assert owner.outcome.primary is not None and owner.outcome.delivery == "FAILED"


def test_internal_metadata_bytes_cannot_escape_execution_budget(tmp_path):
    from pietto._project.project_execution import ExecutionLimits

    artifact = refined(tmp_path, "mysql", "G_emission_table_bag", "bag").original
    owner = MySQLExecution(
        prepare_execution(artifact, access(), limits=ExecutionLimits(max_bytes=32))
    )
    with pytest.raises(ValueError, match="REFINEMENT_RESOURCE_LIMIT"):
        owner._charge_internal((("x" * 33,),))
    with pytest.raises(ExecutionError, match="EXECUTION_RESOURCE_LIMIT"):
        owner._charge_internal((("x" * 16, "x" * 16),))
