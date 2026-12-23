"""Public result-schema export and bounded-consumption documentation."""

from __future__ import annotations

import json
from typing import Any

import pytest

import _pietto_execution_api as api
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
    names = 'string_agg(label, ",", order by id)'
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
