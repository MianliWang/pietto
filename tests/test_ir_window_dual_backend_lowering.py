from __future__ import annotations

from pathlib import Path

import pytest

import _pietto_cli_public as cli_public
import pietto
import pietto.sql as public_sql
from pietto.ir.model import (
    ExpressionIR,
    FieldRefIR,
    LiteralIR,
    NullabilityIR,
    OrderDirectionIR,
    SourceSpan,
    TypeKindIR,
    TypeRefIR,
    WindowCallIR,
    WindowFunctionIdentityIR,
    WindowFunctionRoleIR,
    WindowOrderItemIR,
    WindowNullTreatmentIR,
    WindowSpecIR,
)
from pietto.sql.expressions import render_expression_sql
from pietto.sql.mysql_expressions import render_mysql_expression


IDENTITIES = (
    "row_number",
    "rank",
    "dense_rank",
    "percent_rank",
    "cume_dist",
    "ntile",
    "lag",
    "lead",
)
ZERO_ARGUMENT_IDENTITIES = IDENTITIES[:5]
SQL_NAMES = {
    "row_number": "ROW_NUMBER",
    "rank": "RANK",
    "dense_rank": "DENSE_RANK",
    "percent_rank": "PERCENT_RANK",
    "cume_dist": "CUME_DIST",
    "ntile": "NTILE",
    "lag": "LAG",
    "lead": "LEAD",
}

SOURCE_PREFIX = (
    "shape Row:\n"
    "    id: Int\n"
    "    category: Text | None\n"
    "    amount: Int | None\n"
    "    score: Float\n"
)
SPAN = SourceSpan("slice15.pietto", 1, 1, 1, 2)
INT_TYPE = TypeRefIR(
    symbol=None,
    canonical_symbol=None,
    declared_name="Int",
    canonical_name="Int",
    kind=TypeKindIR.BUILTIN,
    canonical_kind=TypeKindIR.BUILTIN,
    nullability=NullabilityIR.NON_NULL,
)
UNKNOWN_TYPE = TypeRefIR(
    symbol=None,
    canonical_symbol=None,
    declared_name="Unknown",
    canonical_name="Unknown",
    kind=TypeKindIR.UNKNOWN,
    canonical_kind=TypeKindIR.UNKNOWN,
    nullability=NullabilityIR.UNKNOWN,
)


def _source_connector(dialect: str) -> str:
    connector = "postgres" if dialect == "postgresql" else "mysql"
    return SOURCE_PREFIX + f'source rows: Row = {connector}.table("rows")\n'


def _window_call_source(identity: str) -> str:
    if identity in ZERO_ARGUMENT_IDENTITIES:
        return f"{identity}()"
    if identity == "ntile":
        return "ntile(4)"
    if identity == "lag":
        return "lag(amount, 2, amount)"
    return "lead(amount, 0, amount)"


def _single_window_source(identity: str, *, dialect: str = "postgresql") -> str:
    return (
        _source_connector(dialect) + "query windows:\n"
        "    from rows\n"
        "    select:\n"
        f"        result = {_window_call_source(identity)} window(\n"
        "            partition by\n"
        "                category\n"
        "            order by\n"
        "                id desc)\n"
    )


def _literal(value: int) -> LiteralIR:
    return LiteralIR(span=SPAN, value_type=UNKNOWN_TYPE, value=value)


def _field(name: str, *, qualifier: tuple[str, ...] = ()) -> FieldRefIR:
    return FieldRefIR(
        span=SPAN,
        value_type=INT_TYPE,
        name=name,
        qualifier=qualifier,
        field=None,
    )


def _identity(name: str = "row_number") -> WindowFunctionIdentityIR:
    return WindowFunctionIdentityIR(
        namespace=(),
        name=name,
        role=WindowFunctionRoleIR.WINDOW_FUNCTION,
    )


def _order_item(
    expression: ExpressionIR | None = None,
    *,
    direction: OrderDirectionIR = OrderDirectionIR.ASC,
    explicit: bool = False,
) -> WindowOrderItemIR:
    return WindowOrderItemIR(
        expression=_field("id") if expression is None else expression,
        direction=direction,
        direction_is_explicit=explicit,
        span=SPAN,
    )


def _spec(
    *,
    partition_by: tuple[ExpressionIR, ...] = (),
    order_by: tuple[WindowOrderItemIR, ...] | None = None,
) -> WindowSpecIR:
    return WindowSpecIR(
        partition_by=partition_by,
        order_by=(_order_item(),) if order_by is None else order_by,
        span=SPAN,
    )


def _manual_window(
    name: str = "row_number",
    *,
    arguments: tuple[ExpressionIR, ...] | None = None,
    spec: WindowSpecIR | None = None,
) -> WindowCallIR:
    if arguments is None:
        arguments = () if name in ZERO_ARGUMENT_IDENTITIES else (_literal(1),)
    return WindowCallIR(
        span=SPAN,
        value_type=INT_TYPE,
        identity=_identity(name),
        arguments=arguments,
        spec=_spec() if spec is None else spec,
        null_treatment=(
            WindowNullTreatmentIR.RESPECT_NULLS if name in {"lag", "lead"} else None
        ),
    )


def _expected_single_window_sql(identity: str, *, dialect: str) -> str:
    quote = '"' if dialect == "postgresql" else "`"
    if identity in ZERO_ARGUMENT_IDENTITIES:
        arguments = ""
    elif identity == "ntile":
        arguments = "4"
    elif identity == "lag":
        arguments = f"{quote}amount{quote}, 2, {quote}amount{quote}"
    else:
        arguments = f"{quote}amount{quote}, 0, {quote}amount{quote}"
    expression = (
        f"{SQL_NAMES[identity]}({arguments}) OVER "
        f"(PARTITION BY {quote}category{quote} ORDER BY {quote}id{quote} DESC)"
    )
    if dialect == "mysql" and identity in {
        "row_number",
        "rank",
        "dense_rank",
        "ntile",
    }:
        # MySQL returns a rank or bucket as BIGINT UNSIGNED; it is cast to SIGNED.
        expression = f"CAST({expression} AS SIGNED)"
    return f"SELECT\n    {expression} AS {quote}result{quote}\nFROM {quote}rows{quote}"


@pytest.mark.parametrize("_case", range(8))
def test_postgres_exact_sql_bytes_for_all_identities(
    tmp_path: Path, _case: int
) -> None:
    identity = IDENTITIES[_case]
    source = _single_window_source(identity, dialect="postgresql")
    run = cli_public.emit_sql(tmp_path, source, "postgres")
    assert (run.code, run.err) == (0, b"")
    sql = _expected_single_window_sql(identity, dialect="postgresql")
    assert run.text == f"-- windows\n{sql};\n"


# A window key may name a `let` computed from input fields, also through a
# `def` call; the inline expression stays refused (PIE-S2103).


@pytest.mark.parametrize("_case", range(6))
def test_backend_identifier_quoting_and_escaping_differences_are_exact(
    _case: int,
) -> None:
    names = (
        "simple",
        'double"quote',
        "back`tick",
        "select",
        "with space",
        "Unicode_λ",
    )
    name = names[_case]
    expression = _manual_window(
        "row_number",
        spec=_spec(
            partition_by=(_field(name),),
            order_by=(
                _order_item(
                    _field(name, qualifier=("owner",)),
                    direction=OrderDirectionIR.DESC,
                    explicit=True,
                ),
            ),
        ),
    )
    postgres = render_expression_sql(expression)
    mysql = render_mysql_expression(expression)
    postgres_name = name.replace('"', '""')
    mysql_name = name.replace("`", "``")
    assert f'PARTITION BY "{postgres_name}"' in postgres
    assert f'ORDER BY "owner"."{postgres_name}" DESC' in postgres
    assert f"PARTITION BY `{mysql_name}`" in mysql
    assert f"ORDER BY `owner`.`{mysql_name}` DESC" in mysql
    assert postgres != mysql


def test_public_sql_has_no_mysql_emitter_and_package_has_no_version() -> None:
    assert "emit_mysql_sql" not in public_sql.__all__
    assert not hasattr(public_sql, "emit_mysql_sql")
    assert not hasattr(pietto, "__version__")
