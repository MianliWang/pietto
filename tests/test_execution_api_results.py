"""Public result-schema export and bounded-consumption documentation."""

from __future__ import annotations

from datetime import datetime
from itertools import product
import json
from typing import Any
from uuid import UUID

import pytest

import _pietto_execution_api as api
import _pietto_sql_emission as emission
import _pietto_sql_time as time_forms
import pietto.execution as execution


def test_schema_export_is_the_only_new_handle_arrow_surface():
    assert "__arrow_c_schema__" in vars(execution.ResultHandle)
    assert (
        not {
            "__arrow_c_array__",
            "__arrow_c_stream__",
            "fetchall",
            "read_all",
            "to_pandas",
            "to_table",
        }
        & vars(execution.ResultHandle).keys()
    )


def test_results_documentation_has_the_consumption_script_and_output(tmp_path):
    blocks = api.results_blocks()
    assert "pa.schema(result)" in blocks["python"]
    assert blocks["text"].splitlines() == [
        "id: int64 not null",
        "label: string not null",
        "COMPLETE 4 [2, 2, 3, 5]",
        "PIE-R3004 FAILED 2",
    ]
    api.write_example(tmp_path)
    assert (tmp_path / "consume_query.py").read_text(encoding="utf-8") == blocks[
        "python"
    ]


def _wide(directory, fields):
    """The documented query with `fields` selected columns."""
    project = api.write_example(directory)
    main = project / "main.pietto"
    head = main.read_text(encoding="utf-8").split("table active_items")[0]
    main.write_text(
        head
        + "table active_items:\n    from items\n    select:\n"
        + "".join(f"        v{i} = id\n" for i in range(fields)),
        encoding="utf-8",
    )
    return execution.compile_query(
        project,
        module="main.pietto",
        kind="table",
        name="active_items",
        dialect="postgres",
        emission_contract="contract.json",
    )


def _refusal(action):
    with pytest.raises(execution.RequestRejected) as refused:
        action()
    return refused.value.code, refused.value.detail


WIDE_ACCESS: dict[str, Any] = dict(
    route="postgres_rows",
    access=execution.PostgresAccess("127.0.0.1", 9, "app", "reader", "pw"),
    premise=execution.PostgresDeploymentPremise(("fixture", "pg_catalog")),
)


def test_string_agg_has_the_schema_of_a_text_column(tmp_path):
    """PostgreSQL returns `text` without a declared width for it, alone, read
    through a set and beside a key."""
    pa = pytest.importorskip("pyarrow", reason="it reads the exported schema")
    project = api.write_example(tmp_path)
    main = project / "main.pietto"
    head = main.read_text(encoding="utf-8").split("table active_items")[0]
    names = 'string_agg(label, ",", order by label)'
    for body in (
        f"    from items\n    select names = {names}\n",
        f"    let a:\n        from items\n        select names = {names}\n"
        "    let b:\n        from items\n        select names = label\n"
        "    let both:\n        union all a, b\n"
        "    from both\n    select names\n",
        f"    from items\n    group by label\n    select names = {names}, label\n",
    ):
        main.write_text(head + "table active_items:\n" + body, encoding="utf-8")
        query = execution.compile_query(
            project,
            module="main.pietto",
            kind="table",
            name="active_items",
            dialect="postgres",
            emission_contract="contract.json",
        )
        handle = execution.execute(query, **WIDE_ACCESS)
        assert pa.schema(handle).field("names") == pa.field("names", pa.string())
        handle.close()


MYSQL_ACCESS: dict[str, Any] = dict(
    route="mysql_rows",
    access=execution.MySQLAccess(
        "mysql.example.test", 3306, "app", "reader", "pw", "/ca.pem", "reader"
    ),
    premise=execution.MySQLDeploymentPremise(schemas=("phase66",)),
)


@pytest.mark.parametrize("dialect", ("postgres", "mysql"))
def test_a_shifted_or_truncated_timestamp_keeps_its_meaning(tmp_path, dialect):
    """The routes deliver a Timestamp only where they can name the one civil
    timestamp it comes from: `add_months`, `date_trunc`, `date_bin` and a
    `Duration` that moves it keep that of their value, a column or `now()`."""
    pa = pytest.importorskip("pyarrow", reason="it reads the exported schema")
    forms = {
        "add_months(ts, n)": pa.timestamp("us"),
        'date_trunc("week", add_months(now(), 1))': pa.timestamp("us"),
        'add_months(date_trunc("second", tn), m)': pa.timestamp("us"),
        'date_trunc("week", d)': pa.date32(),
        "months_between(ts, tn)": pa.int64(),
        "ts + (tn - now())": pa.timestamp("us"),
        "hours(n) + (now() - days(1))": pa.timestamp("us"),
        "date_bin(days(7), add_months(ts, 1) - minutes(m))": pa.timestamp("us"),
        "date_bin(minutes(15), ts, start)": pa.timestamp("us"),
        "d - weeks(2)": pa.date32(),
        "abs(tn - ts) * 2": pa.duration("us"),
        "(tn - ts) / n": pa.duration("us"),
        "hours(m) / 2": pa.duration("us"),
        "total_seconds(dn - d)": pa.decimal128(18, 6),
    }
    entry = 'start: Timestamp = "2024-01-01 00:10:00"\nquery result:'
    policies = ("preserve", "bind-safe")
    for number, ((form, kind), policy) in enumerate(product(forms.items(), policies)):
        project = tmp_path / str(number)
        time_forms.project(project, dialect, time_forms.body(form), entry=entry)
        query = execution.compile_query(
            project,
            module="main.pietto",
            kind="query",
            name="result",
            dialect=dialect,
            emission_contract="contract.json",
            literal_policy=policy,
        )
        premise = execution.PostgresDeploymentPremise(("public", "pg_catalog"))
        postgres = dict(WIDE_ACCESS, premise=premise)
        access = MYSQL_ACCESS if dialect == "mysql" else postgres
        handle = execution.execute(query, **access)
        assert pa.schema(handle).field("v").type == kind, form
        handle.close()


TIMES_AND_UUIDS = (
    ("id", "Int", False),
    ("a", "Timestamp", False),
    ("b", "Timestamp", True),
    ("u", "UUID", False),
    ("v", "UUID", True),
)


def _over(fields, directory, dialect, query, entry="query result:", **parameters):
    """What `execute()` prepares of `query` over a table of `fields`, before it connects."""
    protocol = "postgres_extended" if dialect == "postgres" else "mysql_prepared"
    emission.temporal_project(
        directory,
        dialect,
        query,
        fields=fields,
        entry=f'start: Timestamp = "2024-01-01 00:10:00"\n{entry}',
        environment=[dict(key="parameter_protocol", scope="statement", value=protocol)],
    )
    compiled = execution.compile_query(
        directory,
        module="main.pietto",
        kind="query",
        name="result",
        dialect=dialect,
        emission_contract="contract.json",
    )
    premise = execution.PostgresDeploymentPremise(("public", "pg_catalog"))
    postgres = dict(WIDE_ACCESS, premise=premise)
    access = MYSQL_ACCESS if dialect == "mysql" else postgres
    return execution.execute(compiled, parameters=parameters or None, **access)


@pytest.mark.parametrize("dialect", ("postgres", "mysql"))
def test_a_value_computed_from_times_or_uuids_keeps_their_meaning(tmp_path, dialect):
    pa = pytest.importorskip("pyarrow", reason="it reads the exported schema")
    given = dict(p=datetime(2022, 2, 28), q=None, r=UUID(int=7), s=None)
    header = "query result(p: Timestamp, q: Timestamp | None, r: UUID, s: UUID | None):"
    select = "    from rows\n    select:\n        id\n"
    times = """        t0 = coalesce(b, a)
        t1 = coalesce(b, start)
        t2 = nullif(a, b)
        t3 = a if id > 1 else b if id > 0 else None
        t4 = max(a, b)
        t5 = coalesce(b, now())
        t6 = date_trunc("day", coalesce(b, a)) + days(1)
"""
    uuids = """        u0 = coalesce(v, u)
        u1 = nullif(v, u)
        u2 = u if id > 1 else None
"""
    chosen = """        t0 = p
        t1 = q
        t2 = date_trunc("month", p)
        t3 = coalesce(b, q, p)
        u0 = r
        u1 = s
        u2 = coalesce(v, r)
"""
    grouped = """    from one
    group by g
    select:
        t0 = max(x)
        t1 = coalesce(min(x), max(y))
        t2 = min(y)
"""
    one = "table one:\n    from rows\n    select id, g = id % 2, x = coalesce(b, a), y = a, z = coalesce(v, u)\n"
    windows = """    from one
    select:
        id
        t0 = lag(x) window(order by id)
        t1 = max(x) window(partition by g)
        u0 = first_value(z) window(order by id)
"""
    joined = """    from one
    let o = one
    left join o on one.id == o.g
    select t0 = o.x, t1 = coalesce(o.x, one.y), u0 = coalesce(o.z, one.z)
"""
    # What the scalar reads is the one time and the one UUID of an output.
    last = """    let it:
        from rows
        select x = a, z = u
        order by id desc
        limit 1
    from rows
    select id, t0 = scalar it.x, u0 = scalar it.z, u1 = coalesce(scalar it.z, v)
"""
    both = (
        "table left_:\n    from rows\n    select id, t0 = a\n"
        "table right_:\n    from rows\n    select id, t0 = coalesce(b, start)\n"
        "query result:"
    )
    cases = [
        (select + times + uuids, "query result:", {}),
        (select + chosen, header, given),
        # The table has no time and no UUID of its own.
        (select + chosen.replace("b, ", "").replace("v, ", "s, "), header, given),
        (grouped, one + "query result:", {}),
        (windows, one + "query result:", {}),
        (joined, one + "query result:", {}),
        ("    union all left_, right_\n", both, {}),
        (last, "query result:", {}),
    ]
    if dialect == "postgres":
        ends = "t0 = first(a, order by id), t1 = last(b, order by id), u0 = first(v, order by id)"
        cases.append((f"    from rows\n    select {ends}\n", "query result:", {}))
    kinds = {"t": pa.timestamp("us"), "u": pa.uuid(), "i": None}
    for number, (query, entry, parameters) in enumerate(cases):
        root = tmp_path / str(number)
        fields = TIMES_AND_UUIDS[:1] if number == 2 else TIMES_AND_UUIDS
        handle = _over(fields, root, dialect, query, entry, **parameters)
        for field in pa.schema(handle):
            assert kinds[field.name[0]] in (None, field.type), (number, field)
        handle.close()


@pytest.mark.parametrize("dialect", ("postgres", "mysql"))
@pytest.mark.parametrize(
    "form", ("start", 'date_trunc("day", start)', "start if id > 1 else None")
)
def test_a_timestamp_that_constants_alone_give_is_refused(tmp_path, dialect, form):
    query = f"    from rows\n    select id, a, v = {form}\n"
    with pytest.raises(execution.RequestRejected) as refused:
        _over(TIMES_AND_UUIDS, tmp_path, dialect, query)
    assert refused.value.code == "PIE-R1004"
    assert refused.value.detail == "parameter_output_not_admitted"


@pytest.mark.parametrize("dialect", ("postgres", "mysql"))
def test_a_route_takes_the_averages_of_durations(tmp_path, dialect):
    pa = pytest.importorskip("pyarrow", reason="it reads the exported schema")
    queries = (
        "    from rows\n    group by m\n"
        "    select m, v = avg(tn - ts), w = avg(tn - ts if n > 0 else None) / 2\n",
        "    from rows\n    let gap = tn - ts\n    select:\n        id\n"
        "        v = avg(gap) window(order by id)\n        w = sum(gap) window(order by id)\n",
        "    from rows\n    let gap = tn - ts\n    select:\n        id\n"
        "        v = avg(gap) window(order by id rows between p preceding and current row)\n"
        "        w = gap / p\n",
    )
    for number, query in enumerate(queries):
        project = tmp_path / str(number)
        entry = f"query result{'(p: Int)' if ' p ' in query else ''}:"
        time_forms.project(project, dialect, query, entry=entry)
        compiled = execution.compile_query(
            project,
            module="main.pietto",
            kind="query",
            name="result",
            dialect=dialect,
            emission_contract="contract.json",
        )
        premise = execution.PostgresDeploymentPremise(("public", "pg_catalog"))
        postgres = dict(WIDE_ACCESS, premise=premise)
        access = MYSQL_ACCESS if dialect == "mysql" else postgres
        values = {"parameters": {"p": 2}} if " p " in query else {}
        handle = execution.execute(compiled, **values, **access)
        schema = pa.schema(handle)
        assert [schema.field(name).type for name in "vw"] == [pa.duration("us")] * 2
        handle.close()


def test_a_result_wider_than_one_batch_is_refused_before_it_runs(tmp_path):
    """A batch holds at most 64 Arrow fields: a query whose result needs more
    is refused while it is prepared, before a workspace or connection."""
    fits = _wide(tmp_path / "fits", 64)
    handle = execution.execute(fits, **WIDE_ACCESS)
    assert handle.outcome.end == "NOT_STARTED"
    handle.close()
    wide = _wide(tmp_path / "wide", 65)
    assert _refusal(lambda: execution.execute(wide, **WIDE_ACCESS)) == (
        "PIE-R1004",
        "result_width_limit_exceeded",
    )
    # The width is checked before a premise that does not cover the source.
    premise = execution.PostgresDeploymentPremise(("public", "pg_catalog"))
    narrow = dict(WIDE_ACCESS, premise=premise)
    assert _refusal(lambda: execution.execute(fits, **narrow)) == (
        "PIE-R1002",
        "premise_scope_mismatch",
    )
    assert _refusal(lambda: execution.execute(wide, **narrow)) == (
        "PIE-R1004",
        "result_width_limit_exceeded",
    )
    # The workspace does not exist: opening it first would be PIE-R1009.
    workspace = execution.WorkspaceRef(str(tmp_path / "never"), "ws-" + "0" * 32)
    assert _refusal(
        lambda: execution.save(
            workspace, wide, operation="op-" + "0" * 32, **WIDE_ACCESS
        )
    ) == ("PIE-R1004", "result_width_limit_exceeded")


def test_postgres_adbc_and_mysql_rows_refuse_the_same_width(tmp_path):
    """The width refusal covers every PostgreSQL and MySQL route; the local
    routes deliver such a result whole (their owners' cells)."""
    adbc = dict(WIDE_ACCESS, route="postgres_adbc")
    assert _refusal(lambda: execution.execute(_wide(tmp_path / "pg", 65), **adbc)) == (
        "PIE-R1004",
        "result_width_limit_exceeded",
    )
    access = execution.MySQLAccess(
        "mysql.example.test", 3306, "app", "reader", "pw", "/ca.pem", "reader"
    )

    def mysql(fields):
        body = "table result:\n    from lhs\n    select:\n" + "".join(
            f"        v{i} = id\n" for i in range(fields)
        )
        project = api.write_join_witness(tmp_path / f"my{fields}", "mysql", body)
        contract = json.loads((project / "contract.json").read_text(encoding="utf-8"))
        premise = execution.MySQLDeploymentPremise(
            (contract["sources"][0]["relation"]["namespace"],)
        )
        query = execution.compile_query(
            project,
            module="main.pietto",
            kind="table",
            name="result",
            dialect="mysql",
            emission_contract="contract.json",
        )
        return lambda: execution.execute(
            query, route="mysql_rows", access=access, premise=premise
        )

    mysql(64)().close()
    assert _refusal(mysql(65)) == ("PIE-R1004", "result_width_limit_exceeded")


def test_a_collected_field_counts_each_child_field_against_the_batch(tmp_path):
    import _pietto_results_nested as nested
    import _pietto_results_product as product

    def query(fields):
        project = tmp_path / f"collect{fields}"
        children = tuple((f"c{k}", "Int8", False) for k in range(fields))
        text, contract = nested.collected_input(product, children, alone=True)
        project.mkdir()
        (project / "pietto.toml").write_text(
            'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n'
        )
        (project / "main.pietto").write_text(text, encoding="utf-8")
        (project / "contract.json").write_bytes(contract)
        return execution.compile_query(
            project,
            module="main.pietto",
            kind="query",
            name="result",
            dialect="postgres",
            emission_contract="contract.json",
        )

    premise = execution.PostgresDeploymentPremise(("public", "pg_catalog"))
    arguments = dict(WIDE_ACCESS, premise=premise)
    # One list field and its 63 child fields: 64 Arrow fields fit a batch.
    handle = execution.execute(query(63), **arguments)
    assert handle.outcome.end == "NOT_STARTED"
    handle.close()
    # One list field and its 64 child fields: 65 Arrow fields.
    wide = query(64)
    assert _refusal(lambda: execution.execute(wide, **arguments)) == (
        "PIE-R1004",
        "result_width_limit_exceeded",
    )
