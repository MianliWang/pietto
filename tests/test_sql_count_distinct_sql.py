from __future__ import annotations

import importlib.util
from collections.abc import Callable
from pathlib import Path
from types import ModuleType
from typing import cast

import pytest

import _pietto_cli_public as cli_public
from dataclasses import replace
from pietto.errors import Severity
from pietto.ir import (
    AggregateCallIR,
    ExpressionIR,
    FieldId,
    FieldRefIR,
    LiteralIR,
    NullabilityIR,
    RelationIR,
    ScriptIR,
    SourceSpan,
    SymbolId,
    SymbolNamespace,
    TypeKindIR,
    TypeRefIR,
    build_ir,
)
from pietto.ir.model import StaticValue
from pietto.parser_api import parse_file
from pietto.semantic import analyze
from pietto.sql import SqlResult, emit_postgres_sql
from pietto.sql.expressions import render_expression_sql
from pietto.sql.mysql import emit_mysql_sql
from pietto.sql.mysql_expressions import render_mysql_expression
from pietto.sql.mysql_render import MySqlRenderError


REPO_ROOT = Path(__file__).resolve().parents[1]
GOLDEN_ROOT = REPO_ROOT / "tests" / "fixtures" / "golden"
CHECK_GOLDENS_PATH = REPO_ROOT / "scripts" / "check_goldens.py"

POSTGRES_INPUT = Path("tests/fixtures/phase24/postgres_count_distinct_aggregate.pietto")
MYSQL_INPUT = Path("tests/fixtures/phase24/mysql_count_distinct_aggregate.pietto")
POSTGRES_GROUPED_INPUT = Path(
    "tests/fixtures/phase24/postgres_grouped_count_distinct_aggregate.pietto"
)
MYSQL_GROUPED_INPUT = Path(
    "tests/fixtures/phase24/mysql_grouped_count_distinct_aggregate.pietto"
)
POSTGRES_GOLDEN = "emit_sql_count_distinct_aggregate.sql"
MYSQL_GOLDEN = "emit_mysql_count_distinct_aggregate.sql"
POSTGRES_GROUPED_GOLDEN = "emit_sql_grouped_count_distinct_aggregate.sql"
MYSQL_GROUPED_GOLDEN = "emit_mysql_grouped_count_distinct_aggregate.sql"

COUNT_DISTINCT_SQL_CASES: tuple[
    tuple[Path, str, str, str],
    ...,
] = (
    (POSTGRES_INPUT, POSTGRES_GOLDEN, "postgres", "unique_order_values"),
    (MYSQL_INPUT, MYSQL_GOLDEN, "mysql", "unique_order_values"),
    (
        POSTGRES_GROUPED_INPUT,
        POSTGRES_GROUPED_GOLDEN,
        "postgres",
        "unique_customers_by_status",
    ),
    (
        MYSQL_GROUPED_INPUT,
        MYSQL_GROUPED_GOLDEN,
        "mysql",
        "unique_customers_by_status",
    ),
)
PHASE24_SQL_GOLDENS = {
    POSTGRES_GOLDEN,
    MYSQL_GOLDEN,
    POSTGRES_GROUPED_GOLDEN,
    MYSQL_GROUPED_GOLDEN,
}


@pytest.mark.parametrize(
    ("field_name", "field_type"),
    [
        ("active", "Bool"),
        ("amount", "Int"),
        ("score", "Float | None"),
        ("price", "Decimal(9, 2)"),
        ("status", "Text"),
        ("order_date", "Date | None"),
        ("created_at", "Timestamp"),
        ("customer_id", "UUID"),
    ],
)
def test_direct_renderers_support_count_distinct_field_types(
    field_name: str,
    field_type: str,
    tmp_path: Path,
) -> None:
    for dialect, quote in (("postgres", '"'), ("mysql", "`")):
        source = (
            f"shape Order:\n    {field_name}: {field_type}\n"
            f'source orders: Order = {dialect}.table("orders")\n'
            "table stats:\n    from orders\n    select:\n"
            f"        n = count_distinct({field_name})\n"
        )
        assert _tuple_sql(tmp_path, source, dialect) == [
            f"SELECT COUNT(DISTINCT {quote}{field_name}{quote}) AS {quote}n{quote}"
            f" FROM {quote}orders{quote}"
        ]


@pytest.mark.parametrize(
    ("input_path", "golden_name", "dialect", "artifact_name"),
    COUNT_DISTINCT_SQL_CASES,
)
def test_direct_backend_count_distinct_sql_matches_reviewed_golden(
    input_path: Path,
    golden_name: str,
    dialect: str,
    artifact_name: str,
) -> None:
    run = cli_public.run("emit-sql", input_path, "--dialect", dialect, cwd=REPO_ROOT)

    assert (run.code, run.err) == (0, b"")
    assert run.text.startswith(f"-- {artifact_name}\n")
    assert run.out == _golden_bytes(golden_name)


@pytest.mark.parametrize(
    ("golden_name", "expected_fragments"),
    [
        (
            POSTGRES_GOLDEN,
            (
                'COUNT(DISTINCT "customer_id") AS "unique_customers"',
                'COUNT(DISTINCT "orders"."status") AS "unique_statuses"',
                'FROM "orders" AS "orders"',
            ),
        ),
        (
            MYSQL_GOLDEN,
            (
                "COUNT(DISTINCT `customer_id`) AS `unique_customers`",
                "COUNT(DISTINCT `orders`.`status`) AS `unique_statuses`",
                "FROM `orders` AS `orders`",
            ),
        ),
        (
            POSTGRES_GROUPED_GOLDEN,
            (
                'COUNT(DISTINCT "customer_id") AS "unique_customers"',
                'COUNT(DISTINCT "orders"."status") AS "unique_statuses"',
                "GROUP BY",
                '    "status"',
            ),
        ),
        (
            MYSQL_GROUPED_GOLDEN,
            (
                "COUNT(DISTINCT `customer_id`) AS `unique_customers`",
                "COUNT(DISTINCT `orders`.`status`) AS `unique_statuses`",
                "GROUP BY",
                "    `status`",
            ),
        ),
    ],
)
def test_count_distinct_goldens_lock_function_and_qualification_shape(
    golden_name: str,
    expected_fragments: tuple[str, ...],
) -> None:
    sql = _golden_text(golden_name)

    for fragment in expected_fragments:
        assert fragment in sql


@pytest.mark.parametrize(
    ("input_path", "golden_name", "dialect"),
    [
        (
            Path("tests/fixtures/phase19/postgres_count_aggregate.pietto"),
            "emit_sql_count_aggregate.sql",
            "postgres",
        ),
        (
            Path("tests/fixtures/phase19/mysql_count_aggregate.pietto"),
            "emit_mysql_count_aggregate.sql",
            "mysql",
        ),
        (
            Path("tests/fixtures/phase20/postgres_sum_avg_aggregate.pietto"),
            "emit_sql_sum_avg_aggregate.sql",
            "postgres",
        ),
        (
            Path("tests/fixtures/phase20/mysql_sum_avg_aggregate.pietto"),
            "emit_mysql_sum_avg_aggregate.sql",
            "mysql",
        ),
        (
            Path("tests/fixtures/phase22/postgres_min_max_aggregate.pietto"),
            "emit_sql_min_max_aggregate.sql",
            "postgres",
        ),
        (
            Path("tests/fixtures/phase22/mysql_min_max_aggregate.pietto"),
            "emit_mysql_min_max_aggregate.sql",
            "mysql",
        ),
        (
            Path("tests/fixtures/phase23/postgres_count_field_aggregate.pietto"),
            "emit_sql_count_field_aggregate.sql",
            "postgres",
        ),
        (
            Path("tests/fixtures/phase23/mysql_count_field_aggregate.pietto"),
            "emit_mysql_count_field_aggregate.sql",
            "mysql",
        ),
    ],
)
def test_existing_aggregate_goldens_remain_byte_stable(
    input_path: Path,
    golden_name: str,
    dialect: str,
) -> None:
    run = cli_public.run("emit-sql", input_path, "--dialect", dialect, cwd=REPO_ROOT)

    assert (run.code, run.err) == (0, b"")
    assert run.out == _golden_bytes(golden_name)


TUPLE_SOURCE = (
    "shape Order:\n    id: Int\n    customer_id: Int\n    status: Text | None\n"
    "    price: Float\n    created_at: Timestamp\n    order_key = unique(id)\n"
    "shape Customer:\n    id: Int\n    name: Text | None\n"
    "    customer_key = unique(id)\n"
    'source orders: Order = {target}.table("shop.orders")\n'
    'source customers: Customer = {target}.table("shop.customers")\n'
    "query q:\n    from orders\n"
)
_TUPLE = (
    'COUNT(DISTINCT CASE WHEN "status" IS NOT NULL AND "price" IS NOT NULL '
    'AND "created_at" IS NOT NULL THEN ROW("status", "price", "created_at") END)'
)


@pytest.mark.parametrize(
    ("body", "expected"),
    [
        (
            "    group by customer_id\n    select:\n        customer_id\n"
            "        n = count_distinct(status, price, created_at)\n"
            "    having n > 1\n",
            f'SELECT "customer_id" AS "customer_id", {_TUPLE} AS "n" '
            'FROM "shop"."orders" GROUP BY "customer_id" '
            f"HAVING {_TUPLE} > 1",
        ),
        (
            "    select:\n        n = count_distinct(status, price, created_at)\n",
            f'SELECT {_TUPLE} AS "n" FROM "shop"."orders"',
        ),
        (
            "    inner join customers on orders.customer_id == customers.id\n"
            "    group by orders.customer_id\n"
            "    select:\n        k = orders.customer_id\n"
            "        n = count_distinct(orders.status, customers.name)\n",
            'SELECT "orders"."customer_id" AS "k", COUNT(DISTINCT CASE WHEN '
            '"orders"."status" IS NOT NULL AND "customers"."name" IS NOT NULL '
            'THEN ROW("orders"."status", "customers"."name") END) AS "n" '
            'FROM "shop"."orders" AS "orders" INNER JOIN "shop"."customers" AS '
            '"customers" ON "orders"."customer_id" = "customers"."id" '
            'GROUP BY "orders"."customer_id"',
        ),
    ],
    ids=["grouped_having", "ungrouped", "joined"],
)
def test_count_distinct_of_several_fields_is_one_postgresql_record(
    body: str, expected: str, tmp_path: Path
) -> None:
    """A row with any NULL field counts nothing, as MySQL COUNT(DISTINCT a, b)
    skips it; PostgreSQL compares the records field by field."""
    source = TUPLE_SOURCE.format(target="postgres") + body

    assert _tuple_sql(tmp_path, source, "postgres") == [expected]


def test_count_distinct_of_several_fields_is_native_on_mysql(tmp_path: Path) -> None:
    """MySQL COUNT(DISTINCT a, b) skips a row with any NULL field and counts
    -0.0 and 0.0 once, as the `cd` differential measured."""
    assert _tuple_sql(
        tmp_path,
        TUPLE_SOURCE.format(target="mysql")
        + "    select:\n        n = count_distinct(status, customer_id)\n",
        "mysql",
    ) == ["SELECT COUNT(DISTINCT `status`, `customer_id`) AS `n` FROM `shop`.`orders`"]
    _tuple_sql(
        tmp_path,
        TUPLE_SOURCE.format(target="mysql")
        + "    select:\n        n = count_distinct(status, price)\n",
        "mysql",
    )


def _tuple_sql(directory: Path, source: str, dialect: str) -> list[str]:
    run = cli_public.emit_sql(directory, source, dialect, "--format", "json")
    assert (run.code, run.json["diagnostics"]) == (0, []), run.out
    return [" ".join(item["sql"].split()) for item in run.json["artifacts"]]


def test_phase24_count_distinct_goldens_are_registered_and_audited() -> None:
    goldens = _check_goldens()
    sql_fixtures = cast(frozenset[str], getattr(goldens, "SQL_FIXTURES"))
    fixture_inputs = cast(
        dict[str, tuple[str, ...]],
        getattr(goldens, "FIXTURE_INPUTS"),
    )
    reference_tests = cast(tuple[Path, ...], getattr(goldens, "REFERENCE_TESTS"))
    audit = cast(Callable[[Path], tuple[str, ...]], getattr(goldens, "audit"))

    assert PHASE24_SQL_GOLDENS <= sql_fixtures
    assert fixture_inputs[POSTGRES_GOLDEN] == (POSTGRES_INPUT.as_posix(),)
    assert fixture_inputs[MYSQL_GOLDEN] == (MYSQL_INPUT.as_posix(),)
    assert fixture_inputs[POSTGRES_GROUPED_GOLDEN] == (
        POSTGRES_GROUPED_INPUT.as_posix(),
    )
    assert fixture_inputs[MYSQL_GROUPED_GOLDEN] == (MYSQL_GROUPED_INPUT.as_posix(),)
    assert Path("tests/test_sql_count_distinct_sql.py") in reference_tests
    assert audit(REPO_ROOT) == ()


def _check_goldens() -> ModuleType:
    spec = importlib.util.spec_from_file_location(
        "pietto_phase24_check_goldens",
        CHECK_GOLDENS_PATH,
    )
    assert spec is not None
    assert spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def _golden_text(name: str) -> str:
    return (GOLDEN_ROOT / name).read_text(encoding="utf-8")


def _golden_bytes(name: str) -> bytes:
    return (GOLDEN_ROOT / name).read_bytes()


# Forged-input tests: ported to Rust by the forge-port lanes (owner 2026-12-07), kept until then.


SPAN = SourceSpan(
    path="phase24-count-distinct-sql.pietto",
    line=1,
    column=1,
    end_line=1,
    end_column=2,
)


OWNER = SymbolId(SymbolNamespace.RELATION, "orders")


UNKNOWN_TYPE = TypeRefIR(
    symbol=None,
    canonical_symbol=None,
    declared_name="<unknown>",
    canonical_name="<unknown>",
    kind=TypeKindIR.UNKNOWN,
    canonical_kind=TypeKindIR.UNKNOWN,
    nullability=NullabilityIR.UNKNOWN,
)


ANY_NULLABLE = TypeRefIR(
    symbol=SymbolId(SymbolNamespace.TYPE, "Any"),
    canonical_symbol=SymbolId(SymbolNamespace.TYPE, "Any"),
    declared_name="Any",
    canonical_name="Any",
    kind=TypeKindIR.BUILTIN,
    canonical_kind=TypeKindIR.BUILTIN,
    nullability=NullabilityIR.NULLABLE,
)


INT_NON_NULL = TypeRefIR(
    symbol=SymbolId(SymbolNamespace.TYPE, "Int"),
    canonical_symbol=SymbolId(SymbolNamespace.TYPE, "Int"),
    declared_name="Int",
    canonical_name="Int",
    kind=TypeKindIR.BUILTIN,
    canonical_kind=TypeKindIR.BUILTIN,
    nullability=NullabilityIR.NON_NULL,
)


INT_NULLABLE = TypeRefIR(
    symbol=SymbolId(SymbolNamespace.TYPE, "Int"),
    canonical_symbol=SymbolId(SymbolNamespace.TYPE, "Int"),
    declared_name="Int",
    canonical_name="Int",
    kind=TypeKindIR.BUILTIN,
    canonical_kind=TypeKindIR.BUILTIN,
    nullability=NullabilityIR.NULLABLE,
)


FLOAT_NON_NULL = TypeRefIR(
    symbol=SymbolId(SymbolNamespace.TYPE, "Float"),
    canonical_symbol=SymbolId(SymbolNamespace.TYPE, "Float"),
    declared_name="Float",
    canonical_name="Float",
    kind=TypeKindIR.BUILTIN,
    canonical_kind=TypeKindIR.BUILTIN,
    nullability=NullabilityIR.NON_NULL,
)


FLOAT_NULLABLE = TypeRefIR(
    symbol=SymbolId(SymbolNamespace.TYPE, "Float"),
    canonical_symbol=SymbolId(SymbolNamespace.TYPE, "Float"),
    declared_name="Float",
    canonical_name="Float",
    kind=TypeKindIR.BUILTIN,
    canonical_kind=TypeKindIR.BUILTIN,
    nullability=NullabilityIR.NULLABLE,
)


TEXT_NON_NULL = TypeRefIR(
    symbol=SymbolId(SymbolNamespace.TYPE, "Text"),
    canonical_symbol=SymbolId(SymbolNamespace.TYPE, "Text"),
    declared_name="Text",
    canonical_name="Text",
    kind=TypeKindIR.BUILTIN,
    canonical_kind=TypeKindIR.BUILTIN,
    nullability=NullabilityIR.NON_NULL,
)


UUID_NON_NULL = TypeRefIR(
    symbol=SymbolId(SymbolNamespace.TYPE, "UUID"),
    canonical_symbol=SymbolId(SymbolNamespace.TYPE, "UUID"),
    declared_name="UUID",
    canonical_name="UUID",
    kind=TypeKindIR.BUILTIN,
    canonical_kind=TypeKindIR.BUILTIN,
    nullability=NullabilityIR.NON_NULL,
)


BYTES_NON_NULL = TypeRefIR(
    symbol=SymbolId(SymbolNamespace.TYPE, "Bytes"),
    canonical_symbol=SymbolId(SymbolNamespace.TYPE, "Bytes"),
    declared_name="Bytes",
    canonical_name="Bytes",
    kind=TypeKindIR.BUILTIN,
    canonical_kind=TypeKindIR.BUILTIN,
    nullability=NullabilityIR.NON_NULL,
)


JSON_NON_NULL = TypeRefIR(
    symbol=SymbolId(SymbolNamespace.TYPE, "Json"),
    canonical_symbol=SymbolId(SymbolNamespace.TYPE, "Json"),
    declared_name="Json",
    canonical_name="Json",
    kind=TypeKindIR.BUILTIN,
    canonical_kind=TypeKindIR.BUILTIN,
    nullability=NullabilityIR.NON_NULL,
)


@pytest.mark.parametrize(
    ("input_path", "emitter"),
    [
        (POSTGRES_INPUT, emit_postgres_sql),
        (MYSQL_INPUT, emit_mysql_sql),
    ],
)
@pytest.mark.parametrize(
    "case",
    [
        "no_arguments",
        "too_many_arguments",
        "non_field_argument",
        "unresolved_field_argument",
        "unknown_field_type",
        "any_field_type",
        "bytes_field_type",
        "json_field_type",
        "malformed_result_type",
        "malformed_result_nullability",
    ],
)
def test_malformed_hand_built_count_distinct_ir_fails_closed_with_pie_b1000(
    input_path: Path,
    emitter: Callable[[ScriptIR], SqlResult],
    case: str,
) -> None:
    script_ir = _compile(input_path)
    relation = _relation_ir(script_ir)
    projection = relation.projections[0]
    bad_relation = replace(
        relation,
        projections=(replace(projection, expression=_malformed_count_distinct(case)),),
    )
    definitions = tuple(
        bad_relation if definition is relation else definition
        for definition in script_ir.definitions
    )

    result = emitter(ScriptIR(definitions=definitions))

    assert result.artifacts == ()
    assert len(result.diagnostics) == 1
    assert result.diagnostics[0].code == "PIE-B1000"
    assert result.diagnostics[0].severity is Severity.ERROR


def test_direct_malformed_count_distinct_renderer_errors_stay_dialect_specific() -> (
    None
):
    count_literal = _aggregate(
        "count_distinct",
        INT_NON_NULL,
        _literal(1, INT_NON_NULL),
    )

    with pytest.raises(
        ValueError,
        match="direct field or lower/trim Text transform",
    ):
        render_expression_sql(count_literal)
    with pytest.raises(
        MySqlRenderError,
        match="direct field or lower/trim Text transform",
    ):
        render_mysql_expression(count_literal)


def test_count_distinct_tuple_ir_renders_only_its_contract() -> None:
    members = (
        _field("status", TEXT_NON_NULL, qualifier=("orders",)),
        _field("score", FLOAT_NULLABLE),
        _field("customer_id", UUID_NON_NULL),
    )
    aggregate = _aggregate("count_distinct_tuple", INT_NON_NULL, *members)

    assert render_expression_sql(aggregate) == (
        'COUNT(DISTINCT CASE WHEN "orders"."status" IS NOT NULL AND "score" IS NOT '
        'NULL AND "customer_id" IS NOT NULL THEN ROW("orders"."status", "score", '
        '"customer_id") END)'
    )
    assert render_mysql_expression(aggregate) == (
        "COUNT(DISTINCT `orders`.`status`, `score`, `customer_id`)"
    )
    assert (
        render_mysql_expression(
            _aggregate("count_distinct_tuple", INT_NON_NULL, members[0], members[2])
        )
        == "COUNT(DISTINCT `orders`.`status`, `customer_id`)"
    )
    for malformed in (
        _aggregate("count_distinct_tuple", INT_NON_NULL, members[0]),
        _aggregate("count_distinct_tuple", INT_NULLABLE, *members),
        _aggregate(
            "count_distinct_tuple", INT_NON_NULL, members[0], _literal(1, INT_NON_NULL)
        ),
        _aggregate(
            "count_distinct_tuple",
            INT_NON_NULL,
            members[0],
            _field("amount", INT_NON_NULL, resolved=False),
        ),
        _aggregate(
            "count_distinct_tuple",
            INT_NON_NULL,
            members[0],
            _field("raw", BYTES_NON_NULL),
        ),
    ):
        with pytest.raises(ValueError, match="count_distinct_tuple violates"):
            render_expression_sql(malformed)


def _compile(path: Path) -> ScriptIR:
    parse_result = parse_file(REPO_ROOT / path)
    assert parse_result.diagnostics == ()
    assert parse_result.ast is not None

    semantic_result = analyze(parse_result.ast)
    assert all(
        diagnostic.severity is not Severity.ERROR
        for diagnostic in semantic_result.diagnostics
    )

    ir_result = build_ir(parse_result.ast, semantic_result.model)
    assert ir_result.diagnostics == ()
    assert ir_result.ir is not None
    return ir_result.ir


def _relation_ir(script_ir: ScriptIR) -> RelationIR:
    relations = [
        definition
        for definition in script_ir.definitions
        if isinstance(definition, RelationIR)
    ]
    assert len(relations) == 1
    return relations[0]


def _malformed_count_distinct(case: str) -> AggregateCallIR:
    if case == "no_arguments":
        return _aggregate("count_distinct", INT_NON_NULL)
    if case == "too_many_arguments":
        return _aggregate(
            "count_distinct",
            INT_NON_NULL,
            _field("customer_id", UUID_NON_NULL),
            _field("status", TEXT_NON_NULL),
        )
    if case == "non_field_argument":
        return _aggregate("count_distinct", INT_NON_NULL, _literal(1, INT_NON_NULL))
    if case == "unresolved_field_argument":
        return _aggregate(
            "count_distinct",
            INT_NON_NULL,
            _field("customer_id", UUID_NON_NULL, resolved=False),
        )
    if case == "unknown_field_type":
        return _aggregate("count_distinct", INT_NON_NULL, _field("value", UNKNOWN_TYPE))
    if case == "any_field_type":
        return _aggregate(
            "count_distinct",
            INT_NON_NULL,
            _field("anything", ANY_NULLABLE),
        )
    if case == "bytes_field_type":
        return _aggregate(
            "count_distinct",
            INT_NON_NULL,
            _field("raw", BYTES_NON_NULL),
        )
    if case == "json_field_type":
        return _aggregate(
            "count_distinct",
            INT_NON_NULL,
            _field("payload", JSON_NON_NULL),
        )
    if case == "malformed_result_type":
        return _aggregate(
            "count_distinct",
            FLOAT_NON_NULL,
            _field("customer_id", UUID_NON_NULL),
        )
    if case == "malformed_result_nullability":
        return _aggregate(
            "count_distinct",
            INT_NULLABLE,
            _field("customer_id", UUID_NON_NULL),
        )
    raise AssertionError(f"Unknown malformed count_distinct case: {case}")


def _aggregate(
    function: str,
    value_type: TypeRefIR,
    *arguments: ExpressionIR,
) -> AggregateCallIR:
    return AggregateCallIR(
        span=SPAN,
        value_type=value_type,
        function=function,
        arguments=arguments,
    )


def _field(
    name: str,
    value_type: TypeRefIR,
    *,
    qualifier: tuple[str, ...] = (),
    resolved: bool = True,
) -> FieldRefIR:
    return FieldRefIR(
        span=SPAN,
        value_type=value_type,
        name=name,
        qualifier=qualifier,
        field=FieldId(owner=OWNER, name=name) if resolved else None,
    )


def _literal(value: StaticValue, value_type: TypeRefIR) -> LiteralIR:
    return LiteralIR(span=SPAN, value_type=value_type, value=value)
