from __future__ import annotations

import json
from collections.abc import Callable
from dataclasses import replace
from pathlib import Path
from typing import cast

import pytest

import pietto.cli as cli
from pietto.ir import (
    AggregateCallIR,
    ComparisonIR,
    ConnectorIR,
    FieldId,
    FieldRefIR,
    LiteralIR,
    NullabilityIR,
    ProjectionIR,
    RelationIR,
    RelationKindIR,
    RelationSourceIR,
    ResultPredicateIR,
    RowSchemaIR,
    ScriptIR,
    SourceIR,
    SourceSpan,
    SymbolId,
    SymbolNamespace,
    TypeKindIR,
    TypeRefIR,
)
from pietto.ir.model import LimitIR, OrderDirectionIR, OrderItemIR
from pietto.sql import SqlResult, emit_postgres_sql
from pietto.sql.mysql import emit_mysql_sql

SPAN = SourceSpan(
    path="phase25-satisfying-sql.pietto",
    line=1,
    column=1,
    end_line=1,
    end_column=2,
)
ORDERS = SymbolId(SymbolNamespace.RELATION, "orders")
INT_NON_NULL = TypeRefIR(
    symbol=None,
    canonical_symbol=None,
    declared_name="Int",
    canonical_name="Int",
    kind=TypeKindIR.BUILTIN,
    canonical_kind=TypeKindIR.BUILTIN,
    nullability=NullabilityIR.NON_NULL,
)
INT_NULLABLE = TypeRefIR(
    symbol=None,
    canonical_symbol=None,
    declared_name="Int",
    canonical_name="Int",
    kind=TypeKindIR.BUILTIN,
    canonical_kind=TypeKindIR.BUILTIN,
    nullability=NullabilityIR.NULLABLE,
)
TEXT_NON_NULL = TypeRefIR(
    symbol=None,
    canonical_symbol=None,
    declared_name="Text",
    canonical_name="Text",
    kind=TypeKindIR.BUILTIN,
    canonical_kind=TypeKindIR.BUILTIN,
    nullability=NullabilityIR.NON_NULL,
)
BOOL_NON_NULL = TypeRefIR(
    symbol=None,
    canonical_symbol=None,
    declared_name="Bool",
    canonical_name="Bool",
    kind=TypeKindIR.BUILTIN,
    canonical_kind=TypeKindIR.BUILTIN,
    nullability=NullabilityIR.NON_NULL,
)
SOURCE_PREFIX = (
    "shape Order:\n"
    "    region: Text\n"
    "    amount: Int\n"
    'source orders: Order = postgres.table("orders")\n'
)


@pytest.mark.parametrize(
    ("connector", "emitter"),
    [
        ("postgres.table", emit_postgres_sql),
        ("mysql.table", emit_mysql_sql),
    ],
)
def test_result_predicate_without_group_keys_fails_closed_without_artifact(
    connector: str,
    emitter: Callable[[ScriptIR], SqlResult],
) -> None:
    script = _script(connector, _result_predicate(_sum_amount_gt_1000()))
    relation = _relation(script)
    bad_relation = replace(relation, group_keys=())

    result = emitter(_replace_relation(script, bad_relation))

    assert result.artifacts == ()
    assert len(result.diagnostics) == 1
    assert result.diagnostics[0].code == "PIE-B1000"
    assert "result predicate requires GROUP BY" in result.diagnostics[0].message


@pytest.mark.parametrize(
    ("connector", "emitter"),
    [
        ("postgres.table", emit_postgres_sql),
        ("mysql.table", emit_mysql_sql),
    ],
)
def test_malformed_grouped_order_by_remains_fail_closed_with_result_predicate(
    connector: str,
    emitter: Callable[[ScriptIR], SqlResult],
) -> None:
    script = _script(connector, _result_predicate(_sum_amount_gt_1000()))
    relation = _relation(script)
    bad_relation = replace(
        relation,
        order_by=(
            OrderItemIR(
                expression=_amount(),
                direction=OrderDirectionIR.ASC,
                span=SPAN,
            ),
        ),
    )

    result = emitter(_replace_relation(script, bad_relation))

    assert result.artifacts == ()
    assert len(result.diagnostics) == 1
    assert result.diagnostics[0].code == "PIE-B1000"
    assert "must match a selected" in result.diagnostics[0].message


def test_source_satisfying_text_emit_sql_succeeds_with_having(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(tmp_path, "satisfying.pietto", _valid_satisfying_source())

    assert cli.main(["emit-sql", str(path), "--dialect", "postgres"]) == 0

    captured = capsys.readouterr()
    assert captured.err == ""
    assert captured.out == f"-- revenue\n{_expected_postgres_satisfying_sql()};\n"


def test_source_satisfying_having_uses_underlying_expressions_not_aliases(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(tmp_path, "satisfying.pietto", _alias_satisfying_source())

    assert cli.main(["emit-sql", str(path), "--dialect", "postgres"]) == 0

    captured = capsys.readouterr()
    assert captured.err == ""
    having = _having_clause(captured.out)
    assert (
        'CAST(SUM(CAST("amount" AS pg_catalog.int8)) AS pg_catalog.int8) > 1000'
        in having
    )
    assert "\"region\" <> 'test'" in having
    assert '"total_amount"' not in having
    assert '"r"' not in having


def test_source_satisfying_json_emit_sql_preserves_v1_shape(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(tmp_path, "satisfying.pietto", _valid_satisfying_source())

    assert (
        cli.main(
            [
                "emit-sql",
                str(path),
                "--dialect",
                "postgres",
                "--format=json",
            ]
        )
        == 0
    )

    captured = capsys.readouterr()
    assert captured.err == ""
    result = cast(dict[str, object], json.loads(captured.out))
    assert set(result) == {
        "schema_version",
        "command",
        "ok",
        "path",
        "dialect",
        "diagnostics",
        "cli_errors",
        "artifacts",
        "output",
    }
    assert result["schema_version"] == 1
    assert result["command"] == "emit-sql"
    assert result["ok"] is True
    assert result["dialect"] == "postgres"
    assert result["diagnostics"] == []
    assert result["cli_errors"] == []
    assert result["output"] is None
    artifacts = cast(list[dict[str, object]], result["artifacts"])
    assert artifacts == [
        {
            "kind": "relation",
            "name": "revenue",
            "sql": _expected_postgres_satisfying_sql(),
        }
    ]


def test_source_satisfying_text_output_writes_having_sql(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(tmp_path, "satisfying.pietto", _valid_satisfying_source())
    output = tmp_path / "out.sql"

    assert (
        cli.main(
            [
                "emit-sql",
                str(path),
                "--dialect",
                "postgres",
                "--output",
                str(output),
            ]
        )
        == 0
    )

    captured = capsys.readouterr()
    assert captured.out == ""
    assert captured.err == ""
    assert output.read_text(encoding="utf-8") == (
        f"-- revenue\n{_expected_postgres_satisfying_sql()};\n"
    )


def test_source_satisfying_json_output_writes_having_sql(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(tmp_path, "satisfying.pietto", _valid_satisfying_source())
    output = tmp_path / "out.sql"

    assert (
        cli.main(
            [
                "emit-sql",
                str(path),
                "--dialect",
                "postgres",
                "--format=json",
                "--output",
                str(output),
            ]
        )
        == 0
    )

    captured = capsys.readouterr()
    assert captured.err == ""
    result = cast(dict[str, object], json.loads(captured.out))
    assert result["ok"] is True
    assert result["output"] == {"path": str(output), "written": True}
    artifacts = cast(list[dict[str, object]], result["artifacts"])
    assert artifacts[0]["sql"] == _expected_postgres_satisfying_sql()
    assert output.read_text(encoding="utf-8") == (
        f"-- revenue\n{_expected_postgres_satisfying_sql()};\n"
    )


def test_invalid_source_satisfying_still_fails_before_text_sql(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(tmp_path, "satisfying.pietto", _invalid_satisfying_source())
    _forbid_ir_and_sql(monkeypatch)

    assert cli.main(["emit-sql", str(path), "--dialect", "postgres"]) == 1

    captured = capsys.readouterr()
    assert captured.out == ""
    assert "PIE-S2324 error: Unknown select output in having: missing" in captured.err


def test_invalid_source_satisfying_json_output_does_not_replace_file(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(tmp_path, "satisfying.pietto", _invalid_satisfying_source())
    output = _write(tmp_path, "out.sql", "old SQL\n")
    _forbid_ir_and_sql(monkeypatch)

    assert (
        cli.main(
            [
                "emit-sql",
                str(path),
                "--dialect",
                "postgres",
                "--format=json",
                "--output",
                str(output),
            ]
        )
        == 1
    )

    captured = capsys.readouterr()
    assert captured.err == ""
    result = cast(dict[str, object], json.loads(captured.out))
    assert result["ok"] is False
    assert result["artifacts"] == []
    assert result["output"] == {"path": str(output), "written": False}
    diagnostics = cast(list[dict[str, object]], result["diagnostics"])
    assert [diagnostic["code"] for diagnostic in diagnostics] == ["PIE-S2324"]
    assert output.read_text(encoding="utf-8") == "old SQL\n"


def _script(
    connector: str,
    result_predicate: ResultPredicateIR | None,
    *,
    limit: LimitIR | None = None,
    table_name: str = "orders",
) -> ScriptIR:
    source = SourceIR(
        symbol=ORDERS,
        name="orders",
        shape_symbol=None,
        row_schema=RowSchemaIR(fields=()),
        connector=ConnectorIR(
            name=connector,
            arguments=(table_name,),
            span=SPAN,
        ),
        span=SPAN,
    )
    relation = RelationIR(
        symbol=SymbolId(SymbolNamespace.RELATION, "high_value_regions"),
        name="high_value_regions",
        kind=RelationKindIR.TABLE,
        source=RelationSourceIR(target=ORDERS, name="orders", span=SPAN),
        filter=None,
        projections=(
            ProjectionIR(
                name="r",
                expression=_region(),
                type_ref=TEXT_NON_NULL,
                span=SPAN,
            ),
            ProjectionIR(
                name="total_amount",
                expression=_sum_amount(),
                type_ref=INT_NULLABLE,
                span=SPAN,
            ),
        ),
        row_schema=RowSchemaIR(fields=()),
        span=SPAN,
        limit=limit,
        group_keys=(_region(),),
        result_predicate=result_predicate,
    )
    return ScriptIR(definitions=(source, relation))


def _relation(script: ScriptIR) -> RelationIR:
    relation = script.definitions[1]
    assert isinstance(relation, RelationIR)
    return relation


def _replace_relation(script: ScriptIR, relation: RelationIR) -> ScriptIR:
    return ScriptIR(definitions=(script.definitions[0], relation))


def _result_predicate(expression: ComparisonIR) -> ResultPredicateIR:
    return ResultPredicateIR(expression=expression, span=SPAN)


def _sum_amount_gt_1000() -> ComparisonIR:
    return ComparisonIR(
        left=_sum_amount(),
        operator=">",
        right=LiteralIR(value=1000, span=SPAN, value_type=INT_NON_NULL),
        span=SPAN,
        value_type=BOOL_NON_NULL,
    )


def _sum_amount() -> AggregateCallIR:
    return AggregateCallIR(
        function="sum",
        arguments=(_amount(),),
        span=SPAN,
        value_type=INT_NULLABLE,
    )


def _amount() -> FieldRefIR:
    return FieldRefIR(
        name="amount",
        qualifier=(),
        field=FieldId(owner=ORDERS, name="amount"),
        span=SPAN,
        value_type=INT_NON_NULL,
    )


def _region() -> FieldRefIR:
    return FieldRefIR(
        name="region",
        qualifier=(),
        field=FieldId(owner=ORDERS, name="region"),
        span=SPAN,
        value_type=TEXT_NON_NULL,
    )


def _having_clause(sql: str) -> str:
    _prefix, having = sql.split("HAVING\n", maxsplit=1)
    return having.split("\nLIMIT", maxsplit=1)[0]


def _valid_satisfying_source(*, connector: str = "postgres.table") -> str:
    return (
        _source_prefix(connector) + "table revenue:\n"
        "    from orders\n"
        "    group by:\n"
        "        region\n"
        "    select:\n"
        "        region\n"
        "        total_amount = sum(amount)\n"
        "    having:\n"
        "        total_amount > 1000\n"
    )


def _alias_satisfying_source() -> str:
    return (
        SOURCE_PREFIX + "table revenue:\n"
        "    from orders\n"
        "    group by:\n"
        "        region\n"
        "    select:\n"
        "        r = region\n"
        "        total_amount = sum(amount)\n"
        "    having:\n"
        '        total_amount > 1000 and r != "test"\n'
    )


def _invalid_satisfying_source() -> str:
    return (
        SOURCE_PREFIX + "table revenue:\n"
        "    from orders\n"
        "    group by:\n"
        "        region\n"
        "    select:\n"
        "        region\n"
        "        total_amount = sum(amount)\n"
        "    having:\n"
        "        missing > 1000\n"
    )


def _source_prefix(connector: str) -> str:
    return (
        "shape Order:\n"
        "    region: Text\n"
        "    amount: Int\n"
        f'source orders: Order = {connector}("orders")\n'
    )


def _expected_postgres_satisfying_sql() -> str:
    return (
        "SELECT\n"
        '    "region" AS "region",\n'
        '    CAST(SUM(CAST("amount" AS pg_catalog.int8)) AS pg_catalog.int8) AS "total_amount"\n'
        'FROM "orders"\n'
        "GROUP BY\n"
        '    "region"\n'
        "HAVING\n"
        '    CAST(SUM(CAST("amount" AS pg_catalog.int8)) AS pg_catalog.int8) > 1000'
    )


def _write(tmp_path: Path, name: str, source: str) -> Path:
    path = tmp_path / name
    path.write_text(source, encoding="utf-8")
    return path


def _forbid_ir_and_sql(monkeypatch: pytest.MonkeyPatch) -> None:
    def unexpected_call(*args: object, **kwargs: object) -> object:
        del args, kwargs
        raise AssertionError("invalid satisfying source must fail before IR and SQL")

    monkeypatch.setattr(cli.ir_api, "build_ir", unexpected_call)
    monkeypatch.setattr(cli.sql_api, "emit_postgres_sql", unexpected_call)
