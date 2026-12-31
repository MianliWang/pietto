"""PIE-R error surface of the public execution alpha: the documented code set,
the deterministic classification of private refusals and driver exceptions,
fixed-vocabulary text without credentials, and no exception chaining."""

from __future__ import annotations

import copy
import dataclasses
import hashlib
import importlib
from pathlib import Path
from typing import Any
import pickle
import re
import shutil

import pytest

import _pietto_execution_api as api
import _pietto_execution_duckdb as duck
import _pietto_execution_jobs_probe as workspace_probe
import _pietto_project_package as package_tree
import _pietto_sql_sqlite as sqlite_files
import pietto.execution as execution
from pietto import _native
from pietto.compiler import compile_sql
from pietto.execution import _errors as errors

ROOT = Path(__file__).resolve().parents[1]
PASSWORD = "pw-3a9d71-never-shown"
HOST = "host-51b0.invalid"


def test_error_vocabulary_matches_the_documented_categories():
    spec = (ROOT / "docs/spec/diagnostics.md").read_text(encoding="utf-8")
    categories = re.findall(r"^\| `(PIE-R\d+)` \| (\w+):", spec, re.MULTILINE)
    copy_of_codes = _native._execution_error_codes()
    copy_of_codes.clear()
    assert errors.CODES == _native._execution_error_codes()
    assert sorted(categories) == sorted(
        (code, category) for code, (category, _) in errors.CODES.items()
    )
    for code, category in categories:
        failure = errors.failure(code)
        assert str(failure) == f"{code} {category}: {errors.CODES[code][1]}"
    with pytest.raises(KeyError):
        errors.failure("unknown")


def test_detail_words_match_the_documented_table():
    """The wheel's registry of detail words is the page's table: the same words
    in the same order, each with its layers and codes."""
    page = (ROOT / "docs/spec/diagnostics.md").read_text(encoding="utf-8")
    table = page.split("\n## Detail words\n", 1)[1].split("\n## ", 1)[0]
    documented = re.findall(r"^\| `([^`]+)` \| ([^|]+) \| ([^|]+) \|", table, re.M)
    registered = [
        (
            ":".join([word, *(f"<{name}>" for name in params)]),
            ", ".join(
                ["compile"] * bool(compiled)
                + ["run"] * bool(run)
                + ["import"] * bool(imported)
                + reports
            ),
            ", ".join(f"`{code}`" for code in compiled + run + imported) or "none",
        )
        for word, (
            compiled,
            run,
            imported,
            reports,
            params,
        ) in _native._detail_words().items()
    ]
    assert registered == [row for row in documented if row[0] != "internal_<label>"]


def test_a_refusal_carries_a_word_of_the_table(tmp_path):
    """The bundle, execution and sink entries, without a server, on a server
    route and on both in-process routes: a detail is a word of the table with
    the refusal's code, its parameters after colons, or `internal_<label>` for
    a check without a row; none is a private label."""
    query = execution.compile_query(
        api.write_example(tmp_path / "project"),
        module="main.pietto",
        kind="table",
        name="active_items",
        dialect="postgres",
        emission_contract="contract.json",
    )
    body = "query result:\n    from orders\n    select:\n        id\n"
    sqlite_files.write(tmp_path / "sqlite", body, sqlite_files.contract())
    from_file = execution.compile_query(
        tmp_path / "sqlite",
        module="main.pietto",
        kind="query",
        name="result",
        dialect="sqlite",
        emission_contract="contract.json",
    )
    from_table = duck.compiled(tmp_path / "duckdb", body)
    bundle = execution.export_bundle(query)
    records = {
        "expected_pin": bundle.pin,
        "accepted_producer": bundle.producer,
        "accepted_compatibility": bundle.compatibility,
    }
    torn = b"{"
    pin = hashlib.sha256(
        b"pietto.compiled-execution.content.v1\0" + len(torn).to_bytes(8, "big") + torn
    ).hexdigest()

    def in_process(query, route, access):
        return execution.execute(query, route=route, access=access, premise=None)

    def execute(host=HOST, **changes):
        request = {
            "route": "postgres_rows",
            "access": execution.PostgresAccess(host, 5432, "app", "reader", PASSWORD),
            "premise": execution.PostgresDeploymentPremise(
                schemas=("fixture", "pg_catalog")
            ),
        }
        return execution.execute(query, **(request | changes))

    words = _native._detail_words()
    for expected, call in (
        (
            "payload_missing",
            lambda: execution.load_bundle(None, **records),  # type: ignore[arg-type]
        ),
        ("bundle_size_out_of_range", lambda: execution.load_bundle(b"", **records)),
        ("bundle_pin_mismatch", lambda: execution.load_bundle(torn, **records)),
        (
            "bundle_format_mismatch",
            lambda: execution.load_bundle(torn, **(records | {"expected_pin": pin})),
        ),
        ("route_not_admitted", lambda: execute(route="mysql")),
        ("route_dialect_mismatch", lambda: execute(route="sqlite_file")),
        ("query_type_mismatch", lambda: execution.export_bundle(bundle)),  # type: ignore[arg-type]
        ("slot_count_mismatch", lambda: execute(values=(1,) * 9)),
        ("access_profile_not_admitted", lambda: execute(host="a,b")),
        ("limits_type_mismatch", lambda: execute(limits={"seconds": 1})),
        (
            "source_relation_missing",
            lambda: in_process(from_table, "duckdb_arrow", ()),
        ),
        (
            "access_not_admitted",
            lambda: in_process(from_file, "sqlite_file", execution.SQLiteFileInput("")),
        ),
        (
            "sink_root_missing",
            lambda: execution.create_reference_sink(
                None, namespace="n", epoch=1, retention_seconds=60
            ),
        ),
    ):
        with pytest.raises(execution.RequestRejected) as refused:
            call()
        assert refused.value.detail == expected
        _, run, _, _, _ = words[expected]
        assert refused.value.code in run, expected


def test_a_sqlite_build_refusal_names_the_measured_build_not_a_driver():
    """PIE-R2002 `engine_build_mismatch` is the wheel's own SQLite: the text names the
    measured build and leaves the driver and PyArrow out; another detail of
    the code keeps its explanation."""
    text = str(errors.failure("PIE-R2002", "engine_build_mismatch"))
    assert text.startswith("PIE-R2002 DRIVER_PROFILE: the SQLite built into this")
    assert "SQLite 3.53.2 compiled by gcc-14.2.1 20250110" in text
    assert "the driver and PyArrow are not involved" in text
    assert text.endswith("(detail=engine_build_mismatch)")
    other = str(errors.failure("PIE-R2002", "pyarrow_version_mismatch"))
    assert other == (
        "PIE-R2002 DRIVER_PROFILE: "
        + errors.CODES["PIE-R2002"][1]
        + " (detail=pyarrow_version_mismatch)"
    )


def test_a_refusal_of_the_code_names_pietto_alone():
    """The wheel ships and needs no other runtime."""
    text = str(errors.failure("PIE-R1005", "accepted_compatibility_mismatch"))
    assert text.startswith("PIE-R1005 CODE_IDENTITY: the installed Pietto code is not ")
    assert "ANTLR" not in text


def test_access_never_shows_or_duplicates_the_password():
    access = execution.PostgresAccess(HOST, 5432, "app", "reader", PASSWORD)
    for text in (repr(access), str(access), format(access)):
        assert PASSWORD not in text and "password=<redacted>" in text
    assert access.sslmode == "require" and access.ca_file is None
    assert repr(access).endswith("password=<redacted>, sslmode='require')")
    verified = execution.PostgresAccess(
        HOST, 5432, "app", "reader", PASSWORD, ca_file="/srv/ca.pem"
    )
    assert repr(verified).endswith(
        "password=<redacted>, sslmode='require', ca_file='/srv/ca.pem')"
    )
    assert PASSWORD not in repr(verified)
    premise = execution.PostgresDeploymentPremise(schemas=("fixture", "pg_catalog"))
    for value in (access, premise):
        for duplicate in (pickle.dumps, copy.copy, copy.deepcopy):
            with pytest.raises(TypeError):
                duplicate(value)
    # Round-trips only the value object built here; limits hold no credential.
    limits = execution.ExecutionLimits(seconds=5)
    assert pickle.loads(pickle.dumps(limits)) == limits


def test_a_public_error_or_warning_is_the_same_after_a_copy_and_a_pickle(tmp_path):
    """A process pool sends what a call raised as a pickle: one that cannot be read back
    breaks the pool, or its caller waits forever."""
    project = api.write_example(tmp_path / "project")
    arguments: dict[str, Any] = {
        "module": "main.pietto",
        "kind": "table",
        "dialect": "postgres",
        "emission_contract": "contract.json",
    }
    with pytest.raises(execution.CompileRejected) as refused:
        execution.compile_query(project, name="absent", **arguments)
    handle = execution.execute(
        execution.compile_query(project, name="active_items", **arguments),
        route="postgres_rows",
        access=execution.PostgresAccess(HOST, 5432, "app", "reader", PASSWORD),
        premise=execution.PostgresDeploymentPremise(schemas=("fixture", "pg_catalog")),
    )
    outcome = handle.outcome
    failure = errors.failure("PIE-R3002", phase="fetch", sqlstate="57014")
    warning = execution.UnclosedHandleWarning(outcome)
    for value in (
        refused.value,
        execution.RequestRejected(failure),
        execution.AttemptFailed(failure, attempt=outcome.attempt, outcome=outcome),
        execution.HandleMisuse(failure),
        warning,
    ):
        value.add_note("a note of the caller")
        for duplicate in (
            copy.copy(value),
            copy.deepcopy(value),
            pickle.loads(pickle.dumps(value)),
        ):
            assert type(duplicate) is type(value) and duplicate is not value
            assert (str(duplicate), duplicate.args, vars(duplicate)) == (
                str(value),
                value.args,
                vars(value),
            )
    assert (refused.value.status, warning.outcome) == ("INPUT_REJECTED", outcome)
    # pytest-xdist builds a warning again from its args, and only a TypeError tells it to
    # show the text instead. The handle itself stays in its process.
    with pytest.raises(TypeError):
        execution.UnclosedHandleWarning(*warning.args)
    with pytest.raises(TypeError):
        pickle.dumps(handle)


def _refused_call(cls, arguments, keywords):
    with pytest.raises(TypeError) as refused:
        cls(*arguments, **keywords)
    return str(refused.value)


@pytest.mark.parametrize(
    "detail, names, place",
    (
        (
            "source_key_duplicate",
            {"key_fields": ("item code", 'a"b'), "count": 3},
            r'key_fields=("item code", "a\"b"), count=3',
        ),
        ("source_null_unproven", {"field": "item\ncode"}, r'field="item\ncode"'),
        (
            "source_column_type_mismatch",
            {"field": "code", "found_type": "text", "expected_type": "bigint"},
            'field="code", found_type="text", expected_type="bigint"',
        ),
        (
            "source_null_found",
            {"field": "code", "count": 41, "rule": "r", "rule_kind": "not_null"},
            'field="code", count=41, rule="r"',
        ),
        ("view_call_not_admitted", {"function": "random"}, 'function="random"'),
        (
            "view_call_not_admitted",
            {"function": 'app."Of"(integer)'},
            r'function="app.\"Of\"(integer)"',
        ),
    ),
)
def test_the_text_of_a_failure_names_its_place_and_its_repr_does_not(
    detail, names, place
):
    args = ("PIE-R2007", "SOURCE_QUALIFICATION", detail)
    plain = execution.Failure(*args, "open")
    fields = [
        field.name
        for field in dataclasses.fields(execution.Failure)
        if field.kw_only and field.name not in ("rule", "rule_kind", "explanation")
    ]
    assert [getattr(plain, name) for name in fields] == [None] * 7
    relation = ("sales.eu", "order.items")
    failure = execution.Failure(*args, "open", relation=relation, **names)
    raised = execution.AttemptFailed(failure)
    named = {"relation": relation} | names
    assert {name: getattr(raised.failure, name) for name in named} == named
    assert repr(failure) == repr(plain)
    text = str(failure)
    assert text == str(raised) and "\n" not in text
    assert text.startswith("PIE-R2007 SOURCE_QUALIFICATION: ")
    assert text.endswith(
        f'(detail={detail}, relation="sales.eu"."order.items", {place}, phase=open)'
    )
    _refused_call(execution.Failure, (*args, None, None, None, relation), {})


@pytest.mark.parametrize(
    "detail, said",
    (
        # MySQL hides a relation or column that the user has no privilege on.
        ("source_relation_missing", "or this user may not see it"),
        ("source_column_missing", "or this user may not see it"),
        (
            "source_column_type_mismatch",
            "where no storage describes that type, leave the column out of the query",
        ),
        ("source_collation_mismatch", "declare the column's own collation"),
        # PostgreSQL's routes read no column with one, whatever the contract says.
        (
            "source_collation_mismatch",
            "No contract can name a nondeterministic collation, and a query that reads a "
            "PostgreSQL column with one is refused, also where a view reads the column: "
            "give it a collation of pg_catalog",
        ),
        ("source_collation_not_admitted", "give the column a collation of pg_catalog"),
        ("source_type_not_admitted", "leave the column out of the query"),
        ("source_view_rows_missing", "run REFRESH MATERIALIZED VIEW first"),
        ("view_call_not_admitted", "read the tables below the view, or store its rows"),
        ("view_expression_not_admitted", "read the tables below the view"),
        (
            "view_read_twice_not_admitted",
            "read it once, in a query of its own, and read that query twice, or join it",
        ),
        ("source_relation_conflict", "REFRESH ... CONCURRENTLY leaves readable"),
        (
            "source_resource_limit_exceeded",
            "8 MiB of catalog rows, or 128 roles in 64 levels, which are the reader, each owner",
        ),
        (
            "source_row_security_not_admitted",
            '{"key":"row_security","scope":"source","value":"ROLE"} to the source\'s "premises"',
        ),
        ("source_row_security_role_mismatch", "connect as that role"),
        (
            "source_row_security_policy_missing",
            "the server shows this role no row at all",
        ),
        ("policy_call_not_admitted", "or write the policy with current_user"),
        ("policy_expression_not_admitted", "a role that the policy does not bind"),
        ("view_computed_column_not_admitted", "with a distinct or a limit, whose rows"),
        ("view_lexical_context_mismatch", "after SET NAMES utf8mb4, or give that text"),
    ),
)
def test_the_text_of_a_stale_contract_names_each_cause_and_repair(detail, said):
    failure = execution.Failure("PIE-R2007", "SOURCE_QUALIFICATION", detail)
    assert said in str(execution.AttemptFailed(failure))


def test_a_type_that_no_contract_states_is_named_with_its_column():
    failure = execution.Failure(
        "PIE-R2007",
        "SOURCE_QUALIFICATION",
        "source_type_not_admitted",
        relation=("app", "films"),
        field="m",
        found_type="app.mood",
    )
    assert failure.expected_type is None
    assert str(failure) == (
        "PIE-R2007 SOURCE_QUALIFICATION: column m of app.films has the type app.mood, "
        "which this query reads and no contract storage describes: leave the column out "
        "of the query "
        '(detail=source_type_not_admitted, relation="app"."films", field="m", '
        'found_type="app.mood")'
    )


@pytest.mark.parametrize(
    "detail, said",
    (
        ("file_type_mismatch", "give the path of the database file"),
        ("file_open_conflict", "close it there, or execute in another process"),
        ("engine_call_failed:26", "is no SQLite database"),
        ("engine_call_failed:14", "check the file, its permissions"),
    ),
)
def test_the_text_of_a_file_that_does_not_open_speaks_of_no_server(detail, said):
    text = str(execution.Failure("PIE-R2004", "CONNECTION_FAILED", detail))
    assert "SQLiteFileInput names" in text and said in text
    assert "PostgreSQL" not in text and "MySQL" not in text
    # A lock that is held up to the deadline ends the attempt at its deadline.
    late = execution.Failure("PIE-R3001", "DEADLINE", detail)
    assert "limits.seconds" in str(late)


@pytest.mark.parametrize(
    "name, owner",
    (
        ("ResultBatch", "_handle"),
        ("ResultHandle", "_handle"),
        ("SavedRead", "_saved_read"),
        ("VerifiedExport", "_verified_export"),
    ),
)
def test_a_result_class_takes_subclasses_and_refuses_calls_as_python_s(name, owner):
    """Each result class read from `pietto.execution` can be subclassed, and a
    call whose arguments do not bind to the Python class's `__init__` raises
    the TypeError that class raises (the interpreter's own text), from the
    class or a subclass, on either implementation."""
    python = getattr(importlib.import_module(f"pietto.execution.{owner}"), name)
    public = getattr(execution, name)
    subclass = type("Sub", (public,), {})
    assert subclass.__mro__[1:] == public.__mro__
    calls = (
        ((), {}),
        ((1,), {}),
        ((1, 2), {}),
        (tuple(range(9)), {}),
        ((), {"workspce": 1}),
        ((1,), {"workspace": 2, "_workspace": 3}),
    )
    for arguments, keywords in calls:
        expected = _refused_call(python, arguments, keywords)
        assert _refused_call(public, arguments, keywords) == expected
        assert _refused_call(subclass, arguments, keywords) == expected


def test_a_package_root_query_runs_only_on_the_direct_routes(tmp_path):
    """PC2.02: a schema-4 root's VERIFIED query compiles to an execution with
    its schema-2 twin's facts; the five routes that export or save a record
    refuse it PIE-R1004 package_root_query_not_admitted, unchained, before any workspace
    or sink effect; a BLOCKED one stays the command's document."""
    arguments: dict[str, Any] = {
        "module": "main.pietto",
        "kind": "table",
        "name": "active_items",
        "dialect": "postgres",
        "emission_contract": "contract.json",
    }
    project = api.write_example(tmp_path / "root")
    main = (project / "main.pietto").read_bytes()

    def tree(source):
        package_tree._write_package_tree(
            project,
            package_tree._TreePackage("deps/model", "model"),
            package_tree._TreePackage(
                ".",
                "demo",
                assets=(("main.pietto", source),),
                dependencies=("deps/model",),
            ),
        )

    tree(main)
    query = execution.compile_query(project, **arguments)
    # The schema-2 twin: the same modules, the dependency's included.
    shutil.copytree(project, tmp_path / "twin")
    (tmp_path / "twin/pietto.toml").write_text(
        'schema_version = 2\n\n[sources]\ninclude = ["*.pietto", "deps/model/*.pietto"]\n',
        encoding="utf-8",
    )
    twin = execution.compile_query(tmp_path / "twin", **arguments)
    facts = ("origin", "module", "kind", "name", "dialect", "release")
    facts += ("literal_policy", "slots", "parameters", "emission")
    assert [getattr(query, name) for name in facts] == [
        getattr(twin, name) for name in facts
    ]
    bundle = execution.export_bundle(twin)

    def refused(route):
        with pytest.raises(execution.RequestRejected) as refusal:
            route()
        assert refusal.value.failure == errors.failure(
            "PIE-R1004", "package_root_query_not_admitted"
        )
        assert refusal.value.__cause__ is None and refusal.value.__context__ is None

    refused(lambda: execution.export_bundle(query))
    blocked = main + b"\nquery bad:\n    from nosuch\n    select:\n        id\n"
    tree(blocked)
    emission = compile_sql(project, **arguments)
    assert emission.status == "BLOCKED"
    with pytest.raises(execution.CompileRejected) as rejected:
        execution.compile_query(project, **arguments)
    assert (rejected.value.status, rejected.value.emission) == (
        "BLOCKED",
        emission.document,
    )
    # The four routes below take a workspace, which only qualified storage opens.
    if not workspace_probe.qualified(tmp_path):
        pytest.skip("qualified local storage is unavailable")
    workspace = execution.create_workspace(
        tmp_path / "workspace", budget_bytes=64 * 1024 * 1024
    )

    def state():
        paths = (tmp_path / "workspace").rglob("*")
        return {p: p.read_bytes() if p.is_file() else None for p in paths}

    stored = state()
    request = {
        "operation": execution.new_operation(),
        "route": "postgres_rows",
        "access": execution.PostgresAccess(HOST, 5432, "app", "reader", PASSWORD),
        "premise": execution.PostgresDeploymentPremise(
            schemas=("fixture", "pg_catalog")
        ),
    }
    recoverable = {
        **request,
        "source_requirements": (),
        "limits": execution.ExecutionLimits(),
    }
    sink = {
        "sink_root": tmp_path / "sink",
        "expected_sink_identity": "sink-" + "0" * 32,
        "sink_namespace": "n",
        "sink_epoch": 1,
        "sink_retention": "r",
        "sink_budget_bytes": 1,
    }
    for route in (
        lambda: execution.save(workspace, query, **request),
        lambda: execution.save_recoverable(workspace, query, **recoverable),
        lambda: execution.recover(
            workspace,
            job="job-" + "5" * 32,
            generation="gen-" + "6" * 32,
            checkpoint=None,
            query=query,
            expected_pin=bundle.pin,
            accepted_producer=bundle.producer,
            accepted_compatibility=bundle.compatibility,
            purpose="audit",
            seconds=1,
            **recoverable,
        ),
        lambda: execution.relay_live(workspace, query, **request, **sink),
    ):
        refused(route)
    assert state() == stored
    assert not (tmp_path / "sink").exists()


@pytest.mark.parametrize("dialect", ("postgres", "mysql"))
def test_saved_relay_and_r2_calls_refuse_a_premise_that_reads_the_data(
    tmp_path, dialect
):
    """save, save_recoverable, recover and relay_live take no premise with
    verify="data", PostgreSQL's or MySQL's: PIE-R1002
    premise_verify_not_admitted, unchained, at the premise's place among their
    argument checks (after the access, before the limits), before any
    workspace or sink effect; a verify that is no mode gets the premise's own
    word, as on execute(). The other two modes pass that check: the limits
    are refused after it."""
    if dialect == "postgres":
        project = api.write_example(tmp_path / "project")
        name = ("table", "active_items")
        route, scope = "postgres_rows", "premise_scope_mismatch"
        access = execution.PostgresAccess(HOST, 5432, "app", "reader", PASSWORD)

    else:
        import _pietto_sql_emission as probe

        item = probe.fixture("mysql", "Q_query_parameters", "preserve")
        project = tmp_path / "project"
        project.mkdir()
        (project / "pietto.toml").write_text(probe.CONFIG, encoding="utf-8")
        (project / "main.pietto").write_text(item["source"], encoding="utf-8")
        (project / "contract.json").write_text(item["contract"], encoding="utf-8")
        name = ("query", "result")
        route, scope = "mysql_rows", "premise_scope_mismatch"
        access = execution.MySQLAccess(
            HOST, 3306, "app", "reader", PASSWORD, "/ca.pem", "reader"
        )

    def premise(verify):
        if dialect == "postgres":
            return execution.PostgresDeploymentPremise(
                ("fixture", "pg_catalog"), verify=verify
            )
        return execution.MySQLDeploymentPremise(("phase66",), verify=verify)

    query = execution.compile_query(
        project,
        module="main.pietto",
        kind=name[0],
        name=name[1],
        dialect=dialect,
        emission_contract="contract.json",
    )
    bundle = execution.export_bundle(query)
    if not workspace_probe.qualified(tmp_path):
        pytest.skip("qualified local storage is unavailable")
    workspace = execution.create_workspace(
        tmp_path / "workspace", budget_bytes=64 * 1024 * 1024
    )

    def state():
        paths = (tmp_path / "workspace").rglob("*")
        return {p: p.read_bytes() if p.is_file() else None for p in paths}

    stored = state()
    sink = {
        "sink_root": tmp_path / "sink",
        "expected_sink_identity": "sink-" + "0" * 32,
        "sink_namespace": "n",
        "sink_epoch": 1,
        "sink_retention": "r",
        "sink_budget_bytes": 1,
    }

    def refused(verify, **changes):
        request = {
            "operation": execution.new_operation(),
            "route": route,
            "access": access,
            "premise": premise(verify),
        }
        if dialect == "mysql":
            request["parameters"] = {"low": 0, "label": None}
        recoverable = {
            **request,
            "source_requirements": (),
            "limits": execution.ExecutionLimits(),
        }
        request.update(changes)
        recoverable.update(changes)
        details = []
        for invoke in (
            lambda: execution.save(workspace, query, **request),
            lambda: execution.save_recoverable(workspace, query, **recoverable),
            lambda: execution.recover(
                workspace,
                job="job-" + "5" * 32,
                generation="gen-" + "6" * 32,
                checkpoint=None,
                query=query,
                expected_pin=bundle.pin,
                accepted_producer=bundle.producer,
                accepted_compatibility=bundle.compatibility,
                purpose="audit",
                seconds=1,
                **recoverable,
            ),
            lambda: execution.relay_live(workspace, query, **request, **sink),
        ):
            with pytest.raises(execution.RequestRejected) as refusal:
                invoke()
            assert refusal.value.__cause__ is None
            assert refusal.value.__context__ is None
            details.append((refusal.value.code, refusal.value.detail))
        return set(details)

    assert refused("data") == {("PIE-R1002", "premise_verify_not_admitted")}
    assert refused("data", limits={"seconds": 1}) == {
        ("PIE-R1002", "premise_verify_not_admitted")
    }
    assert refused("data", access=None) == {("PIE-R1001", "access_missing")}
    assert refused(True) == {("PIE-R1002", scope)}
    for verify in ("catalog", "trust"):
        words = refused(verify, limits={"seconds": 1})
        assert words == {("PIE-R1002", "limits_type_mismatch")}
    assert state() == stored
    assert not (tmp_path / "sink").exists()


def test_public_surface_is_exactly_these_names():
    """The supported exports; no private owner, coordinator, runtime or
    collect entry is part of them."""
    assert execution.__all__ == sorted(execution.__all__)
    assert set(execution.__all__) == {
        "AttemptFailed",
        "CheckReport",
        "CheckResult",
        "CompileRejected",
        "CompiledChecks",
        "CompiledQuery",
        "DuckDBArrowInput",
        "DuckDBArrowResources",
        "ExecutionError",
        "ExecutionLimits",
        "Failure",
        "GenerationObservation",
        "HandleMisuse",
        "JobObservation",
        "MySQLAccess",
        "MySQLDeploymentPremise",
        "OperationReply",
        "Outcome",
        "PostgresAccess",
        "PostgresDeploymentPremise",
        "PublicationReply",
        "QueryBundle",
        "R2SourceInput",
        "ReferenceSinkDescriptor",
        "RelayCloseHandle",
        "RelayReply",
        "RequestRejected",
        "ResultBatch",
        "ResultHandle",
        "RowSecurity",
        "SQLiteFileInput",
        "SaveCloseHandle",
        "SaveReply",
        "SavedBatch",
        "SavedRead",
        "SavedReadEnd",
        "UnclosedHandleWarning",
        "VerifiedExport",
        "WorkspaceRef",
        "check",
        "compile_checks",
        "compile_query",
        "create_reference_sink",
        "create_workspace",
        "execute",
        "export_bundle",
        "inspect_job",
        "load_bundle",
        "new_consumer_identity",
        "new_operation",
        "open_saved_read",
        "open_workspace",
        "operation_result",
        "publish_saved_generation",
        "relay_live",
        "release_saved_read",
        "recover",
        "retire_generation",
        "save",
        "save_recoverable",
        "verified_export",
    }
    for name in execution.__all__:
        assert getattr(execution, name).__module__.startswith("pietto.execution.")
    runtime = (ROOT / "docs/spec/diagnostics.md").read_text(encoding="utf-8")
    runtime = runtime.split("## Runtime Diagnostics", 1)[1]
    for declaration in (
        "Managed operator compliance: NOT_INDEPENDENTLY_VERIFIED",
        "Native all-definition lifetime exclusion: NOT_DEMONSTRATED / NOT CLAIMED",
    ):
        assert declaration in (execution.__doc__ or "")
        assert declaration in (ROOT / "docs/execution.md").read_text(encoding="utf-8")
        assert declaration in runtime
