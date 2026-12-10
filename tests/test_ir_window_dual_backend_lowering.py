from __future__ import annotations

import dataclasses
from functools import lru_cache
from pathlib import Path
from typing import cast

import pytest

import _pietto_cli_public as cli_public
import pietto
import pietto.sql as public_sql
from pietto.ast_nodes import Script
from pietto.ir import build_ir
from pietto.ir.model import (
    CallIR,
    ExpressionIR,
    FieldRefIR,
    LiteralIR,
    NullabilityIR,
    OrderDirectionIR,
    RelationIR,
    ScriptIR,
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
from pietto.parser_api import parse_source
from pietto.semantic import analyze
from pietto.semantic.model import SemanticResult
from pietto.sql.expressions import render_expression_sql
from pietto.sql.mysql import emit_mysql_sql
from pietto.sql.mysql_expressions import render_mysql_expression
from pietto.sql.postgres import emit_postgres_sql


REPO_ROOT = Path(__file__).resolve().parents[1]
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


def _read(relative: str) -> str:
    return (REPO_ROOT / relative).read_text(encoding="utf-8")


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


@lru_cache(maxsize=None)
def _compile(source: str) -> tuple[Script, SemanticResult, ScriptIR]:
    parsed = parse_source(source, path="slice15.pietto")
    assert parsed.diagnostics == ()
    assert parsed.ast is not None
    semantic = analyze(parsed.ast)
    assert semantic.diagnostics == ()
    ir_result = build_ir(parsed.ast, semantic.model)
    assert ir_result.diagnostics == ()
    assert ir_result.ir is not None
    return parsed.ast, semantic, ir_result.ir


def _relation(script_ir: ScriptIR, name: str | None = None) -> RelationIR:
    relations = tuple(
        item for item in script_ir.definitions if isinstance(item, RelationIR)
    )
    if name is None:
        assert relations
        return relations[-1]
    return next(item for item in relations if item.name == name)


def _window(expression: ExpressionIR) -> WindowCallIR:
    assert isinstance(expression, WindowCallIR)
    return expression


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


def _unchecked_dataclass(
    instance_type: type[object], values: dict[str, object]
) -> object:
    instance = object.__new__(instance_type)
    for name, value in values.items():
        object.__setattr__(instance, name, value)
    return instance


def _unchecked_identity(**changes: object) -> WindowFunctionIdentityIR:
    values: dict[str, object] = {
        "namespace": (),
        "name": "row_number",
        "role": WindowFunctionRoleIR.WINDOW_FUNCTION,
    }
    values.update(changes)
    return cast(
        WindowFunctionIdentityIR,
        _unchecked_dataclass(WindowFunctionIdentityIR, values),
    )


def _unchecked_order_item(**changes: object) -> WindowOrderItemIR:
    values: dict[str, object] = {
        "expression": _field("id"),
        "direction": OrderDirectionIR.ASC,
        "direction_is_explicit": False,
        "span": SPAN,
    }
    values.update(changes)
    return cast(
        WindowOrderItemIR,
        _unchecked_dataclass(WindowOrderItemIR, values),
    )


def _unchecked_spec(**changes: object) -> WindowSpecIR:
    values: dict[str, object] = {
        "partition_by": (),
        "order_by": (_order_item(),),
        "span": SPAN,
        "frame": None,
    }
    values.update(changes)
    return cast(WindowSpecIR, _unchecked_dataclass(WindowSpecIR, values))


def _unchecked_window(**changes: object) -> WindowCallIR:
    values: dict[str, object] = {
        "span": SPAN,
        "value_type": INT_TYPE,
        "identity": _identity(),
        "arguments": (),
        "spec": _spec(),
        "null_treatment": None,
        "null_treatment_is_explicit": False,
        "nth_direction": None,
        "nth_direction_is_explicit": False,
        "named_use": None,
    }
    values.update(changes)
    return cast(WindowCallIR, _unchecked_dataclass(WindowCallIR, values))


def _replace_only_window(script_ir: ScriptIR, replacement: ExpressionIR) -> ScriptIR:
    target = _relation(script_ir, "windows")
    assert len(target.projections) == 1
    projection = target.projections[0]
    replaced_relation = dataclasses.replace(
        target,
        projections=(dataclasses.replace(projection, expression=replacement),),
    )
    definitions = tuple(
        replaced_relation if item is target else item for item in script_ir.definitions
    )
    return dataclasses.replace(script_ir, definitions=definitions)


def _malformed_script_ir(
    case: int,
    *,
    dialect: str,
    variant: int = 0,
) -> ScriptIR:
    _, _, script_ir = _compile(_single_window_source("row_number", dialect=dialect))
    valid = _window(_relation(script_ir, "windows").projections[0].expression)
    if case == 0:
        replacement = _unchecked_window(
            identity=_unchecked_identity(namespace=("extension",))
        )
    elif case == 1:
        replacement = _unchecked_window(identity=_unchecked_identity(name="ROW_NUMBER"))
    elif case == 2:
        replacement = _unchecked_window(
            identity=_unchecked_identity(role="window_function")
        )
    elif case == 3:
        replacement = _unchecked_window(arguments=(_literal(1),))
    elif case == 4:
        malformed_windows = (
            _unchecked_window(arguments=[_literal(1)]),
            _unchecked_window(spec=_unchecked_spec(partition_by=[_field("category")])),
            _unchecked_window(span=object()),
            _unchecked_window(value_type=object()),
            _unchecked_window(spec=_unchecked_spec(span=object())),
            _unchecked_window(
                spec=_unchecked_spec(order_by=(_unchecked_order_item(span=object()),))
            ),
        )
        replacement = malformed_windows[variant]
    elif case == 5:
        replacement = _unchecked_window(spec=_unchecked_spec(order_by=()))
    elif case == 6:
        malformed_items = (
            _unchecked_order_item(direction="ASC"),
            _unchecked_order_item(direction_is_explicit=1),
            _unchecked_order_item(
                direction=OrderDirectionIR.DESC,
                direction_is_explicit=False,
            ),
            object(),
        )
        replacement = _unchecked_window(
            spec=_unchecked_spec(order_by=(malformed_items[variant],))
        )
    else:
        replacement = CallIR(
            span=valid.span,
            value_type=valid.value_type,
            callee="lower",
            callee_symbol=None,
            arguments=(valid,),
        )
    return _replace_only_window(script_ir, replacement)


def _sql_for(source: str, dialect: str) -> str:
    _, _, script_ir = _compile(source)
    result = (
        emit_postgres_sql(script_ir)
        if dialect == "postgresql"
        else emit_mysql_sql(script_ir)
    )
    assert result.diagnostics == ()
    assert len(result.artifacts) == 1
    return result.artifacts[0].sql


@pytest.mark.parametrize("_case", range(4))
def test_window_ir_carrier_fields_frozen_slots_equality_and_hashing_are_exact(
    _case: int,
) -> None:
    carrier_types = (
        WindowFunctionIdentityIR,
        WindowOrderItemIR,
        WindowSpecIR,
        WindowCallIR,
    )
    expected_fields = (
        ("namespace", "name", "role"),
        ("expression", "direction", "direction_is_explicit", "span"),
        ("partition_by", "order_by", "span", "frame"),
        (
            "span",
            "value_type",
            "identity",
            "arguments",
            "spec",
            "null_treatment",
            "null_treatment_is_explicit",
            "nth_direction",
            "nth_direction_is_explicit",
            "named_use",
        ),
    )
    instances = (
        _identity(),
        _order_item(),
        _spec(),
        _manual_window(),
    )
    carrier_type = carrier_types[_case]
    instance = instances[_case]
    assert dataclasses.is_dataclass(carrier_type)
    assert (
        tuple(field.name for field in dataclasses.fields(carrier_type))
        == (expected_fields[_case])
    )
    assert "__dict__" not in dir(instance)
    assert instance == instances[_case]
    assert hash(instance) == hash(instances[_case])
    first_field = expected_fields[_case][0]
    with pytest.raises(dataclasses.FrozenInstanceError):
        setattr(instance, first_field, getattr(instance, first_field))


@pytest.mark.parametrize("_case", range(8))
def test_window_ir_identity_constructor_validation_is_exact(_case: int) -> None:
    if _case == 0:
        identity = _identity()
        assert identity == WindowFunctionIdentityIR(
            (), "row_number", WindowFunctionRoleIR.WINDOW_FUNCTION
        )
        return
    if _case == 1:
        identity = WindowFunctionIdentityIR(
            ("vendor", "analytics"),
            "future_rank",
            WindowFunctionRoleIR.WINDOW_FUNCTION,
        )
        assert identity.namespace == ("vendor", "analytics")
        return
    invalid = (
        {"namespace": ["vendor"]},
        {"namespace": (1,)},
        {"namespace": ("",)},
        {"name": 1},
        {"name": ""},
        {"role": "window_function"},
    )[_case - 2]
    values: dict[str, object] = {
        "namespace": (),
        "name": "rank",
        "role": WindowFunctionRoleIR.WINDOW_FUNCTION,
    }
    values.update(invalid)
    with pytest.raises((TypeError, ValueError)):
        WindowFunctionIdentityIR(**values)  # type: ignore[arg-type]


@pytest.mark.parametrize("_case", range(8))
def test_window_ir_order_item_constructor_validation_is_exact(_case: int) -> None:
    if _case < 3:
        direction, explicit = (
            (OrderDirectionIR.ASC, False),
            (OrderDirectionIR.ASC, True),
            (OrderDirectionIR.DESC, True),
        )[_case]
        item = _order_item(direction=direction, explicit=explicit)
        assert (item.direction, item.direction_is_explicit) == (
            direction,
            explicit,
        )
        return
    invalid = (
        {"expression": object()},
        {"direction": "ASC"},
        {"direction_is_explicit": 1},
        {"span": object()},
        {
            "direction": OrderDirectionIR.DESC,
            "direction_is_explicit": False,
        },
    )[_case - 3]
    values: dict[str, object] = {
        "expression": _field("id"),
        "direction": OrderDirectionIR.ASC,
        "direction_is_explicit": False,
        "span": SPAN,
    }
    values.update(invalid)
    with pytest.raises((TypeError, ValueError)):
        WindowOrderItemIR(**values)  # type: ignore[arg-type]


@pytest.mark.parametrize("_case", range(7))
def test_window_ir_spec_constructor_validation_is_exact(_case: int) -> None:
    if _case == 0:
        spec = _spec()
        assert spec.partition_by == () and len(spec.order_by) == 1
        return
    if _case == 1:
        field = _field("category")
        item = _order_item(field, direction=OrderDirectionIR.DESC, explicit=True)
        spec = _spec(partition_by=(field, field), order_by=(item, item))
        assert spec.partition_by == (field, field)
        assert spec.order_by == (item, item)
        return
    if _case == 6:
        spec = WindowSpecIR(partition_by=(), order_by=(), span=SPAN)
        assert spec.order_by == ()
        with pytest.raises((TypeError, ValueError)):
            WindowSpecIR(partition_by=(), order_by=(), span=object())  # type: ignore[arg-type]
        return
    invalid = (
        {"partition_by": [_field("id")]},
        {"partition_by": (object(),)},
        {"order_by": [_order_item()]},
        {"order_by": (object(),)},
    )[_case - 2]
    values: dict[str, object] = {
        "partition_by": (),
        "order_by": (_order_item(),),
        "span": SPAN,
    }
    values.update(invalid)
    with pytest.raises((TypeError, ValueError)):
        WindowSpecIR(**values)  # type: ignore[arg-type]


@pytest.mark.parametrize("_case", range(17))
def test_window_ir_call_constructor_validation_and_arity_are_exact(
    _case: int,
) -> None:
    if _case < 8:
        name = IDENTITIES[_case]
        if name in ZERO_ARGUMENT_IDENTITIES:
            arguments: tuple[ExpressionIR, ...] = ()
        elif name == "ntile":
            arguments = (_literal(4),)
        else:
            arguments = (_field("amount"),)
        call = _manual_window(name, arguments=arguments)
        assert call.identity.name == name
        assert call.arguments == arguments
        assert call.identity.namespace == ()
        return
    invalid_values: tuple[dict[str, object], ...] = (
        {"identity": _identity("row_number"), "arguments": (_literal(1),)},
        {"identity": _identity("ntile"), "arguments": ()},
        {"identity": _identity("lag"), "arguments": ()},
        {
            "identity": _identity("lead"),
            "arguments": tuple(_literal(index) for index in range(4)),
        },
        {"arguments": []},
        {"arguments": (object(),)},
        {"identity": object()},
        {"spec": object()},
        # A ranking or navigation call needs an order; an aggregate need not.
        {"spec": _spec(order_by=())},
    )
    values: dict[str, object] = {
        "span": SPAN,
        "value_type": INT_TYPE,
        "identity": _identity(),
        "arguments": (),
        "spec": _spec(),
    }
    values.update(invalid_values[_case - 8])
    with pytest.raises((TypeError, ValueError)):
        WindowCallIR(**values)  # type: ignore[arg-type]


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


@pytest.mark.parametrize("_case", range(8))
def test_postgres_malformed_window_ir_becomes_pie_b1000(_case: int) -> None:
    variants = range(6) if _case == 4 else range(4) if _case == 6 else range(1)
    for variant in variants:
        result = emit_postgres_sql(
            _malformed_script_ir(
                _case,
                dialect="postgresql",
                variant=variant,
            )
        )
        assert result.artifacts == ()
        assert len(result.diagnostics) == 1
        diagnostic = result.diagnostics[0]
        assert diagnostic.code == "PIE-B1000"
        assert diagnostic.location.path == "slice15.pietto"
        assert "PostgreSQL SQL emission is not implemented" in diagnostic.message


@pytest.mark.parametrize("_case", range(8))
def test_mysql_malformed_window_ir_becomes_pie_b1000(_case: int) -> None:
    variants = range(6) if _case == 4 else range(4) if _case == 6 else range(1)
    for variant in variants:
        result = emit_mysql_sql(
            _malformed_script_ir(_case, dialect="mysql", variant=variant)
        )
        assert result.artifacts == ()
        assert len(result.diagnostics) == 1
        diagnostic = result.diagnostics[0]
        assert diagnostic.code == "PIE-B1000"
        assert diagnostic.location.path == "slice15.pietto"
        assert "MySQL SQL emission is not implemented" in diagnostic.message


@pytest.mark.parametrize("dialect", ("postgresql", "mysql"))
@pytest.mark.parametrize(
    ("carrier", "field"),
    ((WindowCallIR, "null_treatment"), (WindowSpecIR, "frame")),
)
def test_missing_window_ir_slot_becomes_pie_b1000(
    dialect: str, carrier: type[WindowCallIR] | type[WindowSpecIR], field: str
) -> None:
    _, _, script_ir = _compile(_single_window_source("row_number", dialect=dialect))
    valid = _window(_relation(script_ir, "windows").projections[0].expression)
    broken = dataclasses.replace(valid, spec=dataclasses.replace(valid.spec))
    node = broken if carrier is WindowCallIR else broken.spec
    object.__delattr__(node, field)
    damaged = _replace_only_window(script_ir, broken)
    result = (
        emit_postgres_sql(damaged)
        if dialect == "postgresql"
        else emit_mysql_sql(damaged)
    )
    assert result.artifacts == ()
    assert len(result.diagnostics) == 1
    diagnostic = result.diagnostics[0]
    assert diagnostic.code == "PIE-B1000"
    assert diagnostic.location.path == "slice15.pietto"
    assert diagnostic.message.endswith(
        f"Incomplete IR node {carrier.__name__}: missing {field}"
    )


def test_public_sql_has_no_mysql_emitter_and_package_has_no_version() -> None:
    assert "emit_mysql_sql" not in public_sql.__all__
    assert not hasattr(public_sql, "emit_mysql_sql")
    assert not hasattr(pietto, "__version__")
