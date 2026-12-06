from __future__ import annotations

import hashlib
import json
import os
import re
import runpy
import shlex
import subprocess
import sys
from collections.abc import Callable
from dataclasses import replace
from pathlib import Path

import pytest

import pietto.cli as cli
from _pietto_semantic_join_asof import KEY, TIME, asof_query
import _pietto_semantic_relationship_rows as rows
from pietto.errors import Diagnostic, Severity, SourceLocation
from pietto.ir import (
    AggregateCallIR,
    BinaryIR,
    CallIR,
    ComparisonIR,
    ConnectorIR,
    ExpressionIR,
    FieldId,
    FieldRefIR,
    FilterIR,
    JoinEqualityIR,
    JoinHopIR,
    JoinIR,
    JoinKindIR,
    LiteralIR,
    NullabilityIR,
    ProjectionIR,
    RelationIR,
    RelationInputIR,
    RelationInputRoleIR,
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
    build_ir,
)
from pietto.ir.model import LimitIR, OrderDirectionIR, OrderItemIR
from pietto.parser_api import parse_source
from pietto.semantic import analyze
from pietto.sql import SqlResult, emit_postgres_sql
from pietto.sql.joins import MYSQL, POSTGRESQL, render_conjunction_sql, render_join_sql
from pietto.sql import mysql_paired
from pietto.sql.mysql import emit_mysql_sql
from pietto.sql.mysql_render import MySqlRenderError
from pietto.sql.mysql_render import (
    quote_qualified_identifier as quote_mysql_identifier,
)
from pietto.sql.relations import render_relation_sql
from pietto.sql.render import IdentifierTooLongError, quote_qualified_identifier
from _pietto_cli_python_route import python_route
import pietto

REPO_ROOT = Path(__file__).resolve().parents[1]
GOLDEN_INPUT = "tests/fixtures/postgres/join_mvp.pietto"
GOLDEN_SQL = "tests/fixtures/golden/emit_sql_join_mvp.sql"
# The same input through mysql.table, and its MySQL SQL.
MYSQL_GOLDEN_INPUT = "tests/fixtures/mysql/join_mvp.pietto"
MYSQL_GOLDEN_SQL = "tests/fixtures/golden/emit_mysql_join_mvp.sql"
DIALECTS = ("postgres", "mysql")
SPAN = SourceSpan(
    path="join-emission.pietto", line=3, column=5, end_line=3, end_column=9
)
LONG_BINDING = "r" * 64
# The relation each binding reads, and the SQL name of each relation.
RELATIONS = {
    "orders": "orders",
    "o": "orders",
    "o2": "orders",
    "_pietto_any_1": "orders",
    "customers": "customers",
    "customer": "customers",
    "peer": "customers",
    "region": "regions",
    LONG_BINDING: "regions",
    "c": "named_customers",
    "lines": "lines",
    "ship": "shipments",
}
NAMES = {
    "orders": ("shop", "orders"),
    "customers": ("shop", "customers"),
    "regions": ("shop", "regions"),
    "named_customers": ("named_customers",),
    "lines": ("shop", "lines"),
    "shipments": ("shop", "shipments"),
}
INNER, LEFT, RIGHT, FULL, CROSS, SEMI, ANTI = (
    JoinKindIR.INNER,
    JoinKindIR.LEFT,
    JoinKindIR.RIGHT,
    JoinKindIR.FULL,
    JoinKindIR.CROSS,
    JoinKindIR.SEMI,
    JoinKindIR.ANTI,
)
# A relationship equality, source field first; both fields are Int unless the
# pair names their type.
Pair = tuple[str, str] | tuple[str, str, TypeRefIR]
JoinSpec = tuple[JoinKindIR, str, tuple[Pair, ...], ExpressionIR | None]
FULL_REFUSAL = (
    "PostgreSQL FULL JOIN {} needs an ON made only of equalities between Int "
    "fields of its two sides; Pietto does not rewrite other FULL JOIN conditions yet"
)
PENDING_FULL_REFUSAL = (
    "A SEMI or ANTI JOIN before FULL JOIN {} is not available in PostgreSQL "
    "emission yet"
)


def _for(dialect: str, postgresql: str) -> str:
    """The PostgreSQL SQL or message as MySQL spells it, for `dialect`.

    MySQL quotes with backticks where PostgreSQL uses double quotes; these
    tests use no double quote inside a literal.
    """

    if dialect == "postgres":
        return postgresql
    return postgresql.replace('"', "`").replace("PostgreSQL", "MySQL")


def _type(
    name: str,
    nullability: NullabilityIR = NullabilityIR.NON_NULL,
    *,
    alias: str | None = None,
) -> TypeRefIR:
    return TypeRefIR(
        symbol=SymbolId(SymbolNamespace.TYPE, alias or name),
        canonical_symbol=SymbolId(SymbolNamespace.TYPE, name),
        declared_name=alias or name,
        canonical_name=name,
        kind=TypeKindIR.BUILTIN if alias is None else TypeKindIR.TYPE_ALIAS,
        canonical_kind=TypeKindIR.BUILTIN,
        nullability=nullability,
    )


INT = _type("Int")
INT_NULLABLE = _type("Int", NullabilityIR.NULLABLE)
CUSTOMER_ID = _type("Int", alias="CustomerId")
TEXT = _type("Text")
FLOAT = _type("Float")
BOOL = _type("Bool")


def _read(
    bindings: tuple[str, ...], text: str, value_type: TypeRefIR = INT
) -> FieldRefIR:
    """The field `<binding>.<field>` of the input with that binding."""

    binding, name = text.split(".")
    return FieldRefIR(
        span=SPAN,
        value_type=value_type,
        name=name,
        qualifier=(binding,),
        field=FieldId(
            owner=SymbolId(SymbolNamespace.RELATION, RELATIONS[binding]),
            name=name,
            input=bindings.index(binding),
        ),
    )


def _compare(left: ExpressionIR, operator: str, right: ExpressionIR) -> ComparisonIR:
    return ComparisonIR(
        span=SPAN, value_type=BOOL, left=left, operator=operator, right=right
    )


def _binary(
    left: ExpressionIR, operator: str, right: ExpressionIR, value_type: TypeRefIR = BOOL
) -> BinaryIR:
    return BinaryIR(
        span=SPAN, value_type=value_type, left=left, operator=operator, right=right
    )


def _literal(value: int | str, value_type: TypeRefIR = INT) -> LiteralIR:
    return LiteralIR(span=SPAN, value_type=value_type, value=value)


def _join(
    kind: JoinKindIR,
    source: str,
    *pairs: Pair,
    on: ExpressionIR | None = None,
) -> JoinSpec:
    """A JOIN from `source`, with one hop of `pairs` (source = target) if any."""

    return (kind, source, pairs, on)


def _relation(
    bindings: tuple[str, ...], *joins: JoinSpec, name: str = "q"
) -> RelationIR:
    """A relation whose input k has the binding `bindings[k]`."""

    rows = [0]
    built: list[JoinIR] = []
    for ordinal, (kind, source, pairs, on) in enumerate(joins, start=1):
        source_input = bindings.index(source)
        equalities = tuple(
            JoinEqualityIR(
                left=_read(bindings, left, *value_type),
                right=_read(bindings, right, *value_type),
            )
            for left, right, *value_type in pairs
        )
        hop = JoinHopIR("link", source_input, ordinal, equalities, SPAN)
        built.append(
            JoinIR(
                ordinal=ordinal,
                kind=kind,
                source_input=source_input,
                source_inferred=False,
                target_input=ordinal,
                hops=(hop,) if equalities else (),
                condition=on,
                null_extends={
                    LEFT: (ordinal,),
                    RIGHT: tuple(rows),
                    FULL: (*rows, ordinal),
                }.get(kind, ()),
                span=SPAN,
            )
        )
        if kind not in (SEMI, ANTI):
            rows.append(ordinal)
    inputs = tuple(
        RelationInputIR(
            ordinal=ordinal,
            role=RelationInputRoleIR.TARGET if ordinal else RelationInputRoleIR.FROM,
            target=SymbolId(SymbolNamespace.RELATION, RELATIONS[binding]),
            binding=binding,
            visible=ordinal == 0 or joins[ordinal - 1][0] not in (SEMI, ANTI),
            span=SPAN,
        )
        for ordinal, binding in enumerate(bindings)
    )
    return RelationIR(
        symbol=SymbolId(SymbolNamespace.RELATION, name),
        name=name,
        kind=RelationKindIR.QUERY,
        source=RelationSourceIR(target=inputs[0].target, name=bindings[0], span=SPAN),
        filter=None,
        projections=(),
        row_schema=RowSchemaIR(fields=()),
        span=SPAN,
        inputs=inputs,
        joins=tuple(built),
    )


def _sql(relation: RelationIR, dialect: str = "postgres") -> str:
    """The FROM and JOIN lines, then a WHERE of the pending filters, if any."""

    quote = (
        quote_qualified_identifier if dialect == "postgres" else quote_mysql_identifier
    )
    lines, filters = render_join_sql(
        relation,
        [
            f"{quote(NAMES[item.target.name])} AS {quote((item.binding,))}"
            for item in relation.inputs
        ],
        POSTGRESQL if dialect == "postgres" else MYSQL,
    )
    if filters:
        lines = (*lines, f"WHERE {render_conjunction_sql(filters)}")
    return "\n".join(lines)


OC = ("orders", "customer")
OCR = ("orders", "customer", "region")
CO = ("customers", "o")
CP = ("customers", "peer")
COR = ("customers", "o", "region")
# A JOIN-prefix `any` is a hidden SEMI JOIN whose binding Pietto names.
CAR = ("customers", "_pietto_any_1", "region")
CORP = ("customers", "o", "region", "peer")
LS = ("lines", "ship")
ORDERS_FROM = 'FROM "shop"."orders" AS "orders"'
CUSTOMERS_FROM = 'FROM "shop"."customers" AS "customers"'
LINES_FROM = 'FROM "shop"."lines" AS "lines"'
CUSTOMER = '"shop"."customers" AS "customer"'
REGION = '"shop"."regions" AS "region"'
PEER = '"shop"."customers" AS "peer"'
SHIP = '"shop"."shipments" AS "ship"'
ORDER_CUSTOMER = ("orders.customer_id", "customer.id")
ORDER_BUYER = ("orders.buyer", "customer.name", TEXT)
CUSTOMER_ORDER = ("customers.id", "o.customer_id")
CUSTOMER_REGION = ("customers.region_id", "region.id")
LINE_SHIP = (("lines.ord_id", "ship.ord_id"), ("lines.line_no", "ship.line_no"))
ORDER_CUSTOMER_SQL = '"orders"."customer_id" = "customer"."id"'
CUSTOMER_REGION_SQL = '"customers"."region_id" = "region"."id"'
PEER_IS_CUSTOMER_SQL = '"peer"."id" = "customers"."id"'
LINE_SHIP_SQL = (
    '("lines"."ord_id" = "ship"."ord_id") AND ("lines"."line_no" = "ship"."line_no")'
)
HAS_ORDERS = (
    'EXISTS (SELECT 1 FROM "shop"."orders" AS "o" '
    'WHERE "customers"."id" = "o"."customer_id")'
)
HAS_NO_BIG_ORDERS = (
    'NOT EXISTS (SELECT 1 FROM "shop"."orders" AS "o" '
    'WHERE ("customers"."id" = "o"."customer_id") AND ("o"."amount" > 100))'
)
BIG_ORDER = _compare(_read(CORP, "o.amount"), ">", _literal(100))
PEER_IS_CUSTOMER = _compare(_read(CORP, "peer.id"), "==", _read(CORP, "customers.id"))


def _order_customer(left: TypeRefIR = INT, right: TypeRefIR = INT) -> ComparisonIR:
    return _compare(
        _read(OC, "orders.customer_id", left), "==", _read(OC, "customer.id", right)
    )


def _full_on(left: str, operator: str, right: ExpressionIR | str) -> JoinSpec:
    """A FULL JOIN of `customer` from `orders` on one comparison."""

    return _join(
        FULL,
        "orders",
        on=_compare(
            _read(OC, left),
            operator,
            _read(OC, right) if isinstance(right, str) else right,
        ),
    )


def _golden_artifacts(dialect: str) -> dict[str, str]:
    """Each query of the golden input and its artifact of the golden SQL."""

    source_path, sql_path = GOLDENS[dialect]
    source = (REPO_ROOT / source_path).read_text(encoding="utf-8")
    names = [
        line.removeprefix("query ").removesuffix(":")
        for line in source.splitlines()
        if line.startswith("query ")
    ]
    golden = (REPO_ROOT / sql_path).read_text(encoding="utf-8")
    # emit-sql text: a `-- <name>` line, then the SQL ending with `;`.
    statements = golden.removesuffix(";\n").split(";\n\n")
    return {
        name: statement.removeprefix(f"-- {name}\n")
        for name, statement in zip(names, statements, strict=True)
    }


GOLDENS = {
    "postgres": (GOLDEN_INPUT, GOLDEN_SQL),
    "mysql": (MYSQL_GOLDEN_INPUT, MYSQL_GOLDEN_SQL),
}
GOLDEN_ARTIFACTS = {dialect: _golden_artifacts(dialect) for dialect in DIALECTS}
# The JOIN relations of the golden as IR lowers them, with the lines their
# artifacts carry after the JOIN block: a tail sql/relations.py writes.
GOLDEN_JOINS = {
    "order_names": (_relation(OC, _join(INNER, "orders", ORDER_CUSTOMER)), ()),
    "customer_regions": (
        _relation(("customers", "region"), _join(LEFT, "customers", CUSTOMER_REGION)),
        (),
    ),
    "orders_or_customers": (
        _relation(OC, _join(RIGHT, "orders", on=_order_customer(INT_NULLABLE))),
        (),
    ),
    "order_customer_pairs": (
        _relation(OC, _join(FULL, "orders", on=_order_customer(INT_NULLABLE))),
        (),
    ),
    "order_region_pairs": (
        _relation(("orders", "region"), _join(CROSS, "orders")),
        (),
    ),
    "big_order_names": (
        _relation(
            OC,
            _join(
                INNER,
                "orders",
                on=_binary(
                    _order_customer(INT_NULLABLE),
                    "and",
                    _compare(_read(OC, "orders.amount"), ">", _literal(5)),
                ),
            ),
        ),
        (),
    ),
    "orders_with_named_customers": (
        _relation(
            OC,
            _join(
                LEFT,
                "orders",
                ORDER_CUSTOMER,
                on=_compare(
                    _read(OC, "customer.name", TEXT), "!=", _literal("x", TEXT)
                ),
            ),
        ),
        (),
    ),
    "recent_order_regions": (
        _relation(
            OCR,
            _join(INNER, "orders", ORDER_CUSTOMER),
            _join(LEFT, "customer", ("customer.region_id", "region.id")),
        ),
        (
            'WHERE "orders"."amount" > 1',
            "ORDER BY",
            '    "orders"."id" DESC',
            "LIMIT 10",
        ),
    ),
    "regions_and_ordering_customers": (
        _relation(
            CAR,
            _join(SEMI, "customers", ("customers.id", "_pietto_any_1.customer_id")),
            _join(RIGHT, "customers", CUSTOMER_REGION),
        ),
        (),
    ),
    "customer_peers": (
        _relation(
            CP,
            _join(
                LEFT,
                "customers",
                on=_binary(
                    _compare(
                        _read(CP, "peer.region_id"),
                        "==",
                        _read(CP, "customers.region_id"),
                    ),
                    "and",
                    _compare(_read(CP, "peer.id"), "!=", _read(CP, "customers.id")),
                ),
            ),
        ),
        (),
    ),
    "order_stats": (
        _relation(OC, _join(INNER, "orders", ORDER_CUSTOMER)),
        (
            "GROUP BY",
            '    "customer"."id",',
            '    "customer"."name"',
            "HAVING",
            "    COUNT(*) > 1",
        ),
    ),
    "orders_of_named_customers": (
        _relation(
            ("orders", "c"),
            _join(
                INNER,
                "orders",
                on=_compare(
                    _read(("orders", "c"), "orders.customer_id"),
                    "==",
                    _read(("orders", "c"), "c.id"),
                ),
            ),
        ),
        (),
    ),
}


# The golden's other queries have no JOIN: `named_customers`, and the two that
# filter with a tail `where [not] any(...)`, a correlated EXISTS read. MySQL
# emulates the FULL JOIN of `order_customer_pairs` with a derived table.
@pytest.mark.parametrize(
    ("dialect", "name"),
    [
        (dialect, name)
        for dialect in DIALECTS
        for name in GOLDEN_ARTIFACTS[dialect]
        if name in GOLDEN_JOINS and (dialect, name) != ("mysql", "order_customer_pairs")
    ],
)
def test_each_golden_join_relation_renders_its_reviewed_from_and_join_lines(
    dialect: str, name: str
) -> None:
    relation, tail = GOLDEN_JOINS[name]
    lines = GOLDEN_ARTIFACTS[dialect][name].split("\n")
    # The statement's own SELECT follows the CTEs it defines.
    if lines[0].startswith("WITH "):
        lines = lines[lines.index(")") + 1 :]
    start = next(index for index, line in enumerate(lines) if line.startswith("FROM "))

    assert lines[start:] == [
        *_sql(relation, dialect).split("\n"),
        *(_for(dialect, line) for line in tail),
    ]


# The golden's last-position existence filters, once a SEMI and an ANTI JOIN:
# a tail `where [not] any(...)` reads its relation under its own value alias.
GOLDEN_TAIL_ANY = {
    "customers_with_orders": HAS_ORDERS.replace('"o"', '"_pietto_value_1"'),
    "customers_without_big_orders": HAS_NO_BIG_ORDERS.replace(
        '"o"', '"_pietto_value_2"'
    ),
}


@pytest.mark.parametrize("dialect", DIALECTS)
@pytest.mark.parametrize(
    "name",
    [
        name
        for name in GOLDEN_ARTIFACTS["postgres"]
        if name not in GOLDEN_JOINS and name != "named_customers"
    ],
)
def test_each_golden_tail_any_renders_its_reviewed_exists_filter(
    name: str, dialect: str
) -> None:
    lines = GOLDEN_ARTIFACTS[dialect][name].split("\n")
    start = next(index for index, line in enumerate(lines) if line.startswith("FROM "))

    assert lines[start:] == [
        _for(dialect, CUSTOMERS_FROM),
        _for(dialect, f"WHERE {GOLDEN_TAIL_ANY[name]}"),
    ]


@pytest.mark.parametrize(
    ("join", "expected"),
    [
        pytest.param(
            _join(INNER, "customers", CUSTOMER_REGION),
            f"INNER JOIN {REGION} ON {CUSTOMER_REGION_SQL}\nWHERE {HAS_ORDERS}",
            id="inner",
        ),
        pytest.param(
            _join(LEFT, "customers", CUSTOMER_REGION),
            f"LEFT JOIN {REGION} ON {CUSTOMER_REGION_SQL}\nWHERE {HAS_ORDERS}",
            id="left",
        ),
        pytest.param(
            _join(CROSS, "customers"),
            f"CROSS JOIN {REGION}\nWHERE {HAS_ORDERS}",
            id="cross",
        ),
        pytest.param(
            _join(SEMI, "customers", CUSTOMER_REGION),
            f"WHERE ({HAS_ORDERS}) AND "
            f"(EXISTS (SELECT 1 FROM {REGION} WHERE {CUSTOMER_REGION_SQL}))",
            id="semi",
        ),
        pytest.param(
            _join(ANTI, "customers", CUSTOMER_REGION),
            f"WHERE ({HAS_ORDERS}) AND "
            f"(NOT EXISTS (SELECT 1 FROM {REGION} WHERE {CUSTOMER_REGION_SQL}))",
            id="anti",
        ),
        pytest.param(
            _join(RIGHT, "customers", CUSTOMER_REGION),
            f"RIGHT JOIN {REGION} ON ({CUSTOMER_REGION_SQL}) AND ({HAS_ORDERS})",
            id="right",
        ),
    ],
)
@pytest.mark.parametrize("dialect", DIALECTS)
def test_a_pending_filter_stays_until_a_right_join_takes_it_into_its_on(
    join: JoinSpec, expected: str, dialect: str
) -> None:
    relation = _relation(COR, _join(SEMI, "customers", CUSTOMER_ORDER), join)

    assert _sql(relation, dialect) == _for(dialect, f"{CUSTOMERS_FROM}\n{expected}")


@pytest.mark.parametrize(
    ("relation", "expected"),
    [
        pytest.param(
            _relation(
                CORP,
                _join(SEMI, "customers", CUSTOMER_ORDER),
                _join(LEFT, "customers", CUSTOMER_REGION),
                _join(RIGHT, "customers", on=PEER_IS_CUSTOMER),
            ),
            f"LEFT JOIN {REGION} ON {CUSTOMER_REGION_SQL}\n"
            f"RIGHT JOIN {PEER} ON ({PEER_IS_CUSTOMER_SQL}) AND ({HAS_ORDERS})",
            id="semi-left-right",
        ),
        pytest.param(
            _relation(
                CORP,
                _join(SEMI, "customers", CUSTOMER_ORDER),
                _join(RIGHT, "customers", CUSTOMER_REGION),
                _join(FULL, "customers", on=PEER_IS_CUSTOMER),
            ),
            f"RIGHT JOIN {REGION} ON ({CUSTOMER_REGION_SQL}) AND ({HAS_ORDERS})\n"
            f"FULL JOIN {PEER} ON {PEER_IS_CUSTOMER_SQL}",
            id="semi-right-full",
        ),
        pytest.param(
            _relation(
                CORP,
                _join(ANTI, "customers", CUSTOMER_ORDER, on=BIG_ORDER),
                _join(INNER, "customers", CUSTOMER_REGION),
                _join(RIGHT, "customers", on=PEER_IS_CUSTOMER),
            ),
            f"INNER JOIN {REGION} ON {CUSTOMER_REGION_SQL}\n"
            f"RIGHT JOIN {PEER} ON ({PEER_IS_CUSTOMER_SQL}) AND ({HAS_NO_BIG_ORDERS})",
            id="anti-inner-right",
        ),
        pytest.param(
            _relation(
                ("customers", "o", "o2", "peer"),
                _join(SEMI, "customers", CUSTOMER_ORDER),
                _join(ANTI, "customers", ("customers.id", "o2.customer_id")),
                _join(RIGHT, "customers", on=PEER_IS_CUSTOMER),
            ),
            f"RIGHT JOIN {PEER} ON ({PEER_IS_CUSTOMER_SQL}) AND ({HAS_ORDERS}) AND "
            '(NOT EXISTS (SELECT 1 FROM "shop"."orders" AS "o2" '
            'WHERE "customers"."id" = "o2"."customer_id"))',
            id="semi-anti-right",
        ),
        pytest.param(
            _relation(
                ("customers", "region", "o"),
                _join(RIGHT, "customers", CUSTOMER_REGION),
                _join(SEMI, "customers", CUSTOMER_ORDER),
            ),
            f"RIGHT JOIN {REGION} ON {CUSTOMER_REGION_SQL}\nWHERE {HAS_ORDERS}",
            id="right-semi",
        ),
    ],
)
@pytest.mark.parametrize("dialect", DIALECTS)
def test_pending_filters_enter_the_next_right_join_in_join_order(
    relation: RelationIR, expected: str, dialect: str
) -> None:
    if dialect == "mysql" and any(join.kind is FULL for join in relation.joins):
        # MySQL has no FULL JOIN; its emitter renders one as a derived table.
        with pytest.raises(MySqlRenderError, match="^MySQL has no FULL JOIN$"):
            _sql(relation, dialect)
        return
    assert _sql(relation, dialect) == _for(dialect, f"{CUSTOMERS_FROM}\n{expected}")


@pytest.mark.parametrize(
    ("relation", "binding"),
    [
        pytest.param(
            _relation(
                COR,
                _join(SEMI, "customers", CUSTOMER_ORDER),
                _join(FULL, "customers", CUSTOMER_REGION),
            ),
            "region",
            id="semi-full",
        ),
        pytest.param(
            _relation(
                ("customers", "o", "region", "o2", "peer"),
                _join(SEMI, "customers", CUSTOMER_ORDER),
                _join(RIGHT, "customers", CUSTOMER_REGION),
                _join(SEMI, "customers", ("customers.id", "o2.customer_id")),
                _join(FULL, "customers", ("customers.id", "peer.id")),
            ),
            "peer",
            id="semi-right-semi-full",
        ),
        pytest.param(
            _relation(
                ("customers", "o", "peer"),
                _join(ANTI, "customers", CUSTOMER_ORDER),
                _join(
                    FULL,
                    "customers",
                    on=_compare(
                        _read(("customers", "o", "peer"), "peer.name", TEXT),
                        "==",
                        _read(("customers", "o", "peer"), "customers.name", TEXT),
                    ),
                ),
            ),
            "peer",
            id="anti-then-a-text-full",
        ),
    ],
)
@pytest.mark.parametrize("dialect", DIALECTS)
def test_a_full_join_after_a_pending_filter_is_refused(
    relation: RelationIR, binding: str, dialect: str
) -> None:
    with pytest.raises((ValueError, MySqlRenderError)) as raised:
        _sql(relation, dialect)

    assert str(raised.value) == _for(dialect, PENDING_FULL_REFUSAL.format(binding))


@pytest.mark.parametrize(
    ("relation", "expected"),
    [
        pytest.param(
            _relation(OC, _join(FULL, "orders", on=_order_customer(INT_NULLABLE))),
            f"{ORDERS_FROM}\nFULL JOIN {CUSTOMER} ON {ORDER_CUSTOMER_SQL}",
            id="nullable-int",
        ),
        pytest.param(
            _relation(
                OC, _join(FULL, "orders", on=_order_customer(CUSTOMER_ID, CUSTOMER_ID))
            ),
            f"{ORDERS_FROM}\nFULL JOIN {CUSTOMER} ON {ORDER_CUSTOMER_SQL}",
            id="alias-of-int",
        ),
        pytest.param(
            _relation(OC, _full_on("customer.id", "==", "orders.customer_id")),
            f'{ORDERS_FROM}\nFULL JOIN {CUSTOMER} ON "customer"."id" = '
            '"orders"."customer_id"',
            id="target-side-first",
        ),
        pytest.param(
            _relation(
                OC,
                _join(
                    FULL,
                    "orders",
                    on=_binary(
                        _order_customer(),
                        "and",
                        _binary(
                            _compare(
                                _read(OC, "orders.amount"),
                                "==",
                                _read(OC, "customer.region_id"),
                            ),
                            "and",
                            _compare(
                                _read(OC, "orders.id"), "==", _read(OC, "customer.id")
                            ),
                        ),
                    ),
                ),
            ),
            f"{ORDERS_FROM}\nFULL JOIN {CUSTOMER} ON ({ORDER_CUSTOMER_SQL}) AND "
            '(("orders"."amount" = "customer"."region_id") AND '
            '("orders"."id" = "customer"."id"))',
            id="nested-and",
        ),
        pytest.param(
            _relation(
                OC,
                _join(
                    FULL,
                    "orders",
                    ORDER_CUSTOMER,
                    on=_compare(
                        _read(OC, "customer.region_id"),
                        "==",
                        _read(OC, "orders.amount"),
                    ),
                ),
            ),
            f"{ORDERS_FROM}\nFULL JOIN {CUSTOMER} ON ({ORDER_CUSTOMER_SQL}) AND "
            '("customer"."region_id" = "orders"."amount")',
            id="int-hop-and-int-on",
        ),
        pytest.param(
            _relation(LS, _join(FULL, "lines", *LINE_SHIP)),
            f"{LINES_FROM}\nFULL JOIN {SHIP} ON {LINE_SHIP_SQL}",
            id="composite-hop",
        ),
        pytest.param(
            _relation(
                OCR,
                _join(INNER, "orders", ORDER_CUSTOMER),
                _join(
                    FULL,
                    "customer",
                    on=_compare(
                        _read(OCR, "region.id"), "==", _read(OCR, "customer.region_id")
                    ),
                ),
            ),
            f"{ORDERS_FROM}\nINNER JOIN {CUSTOMER} ON {ORDER_CUSTOMER_SQL}\n"
            f'FULL JOIN {REGION} ON "region"."id" = "customer"."region_id"',
            id="target-of-an-earlier-join",
        ),
    ],
)
def test_a_full_join_on_int_field_equalities_across_its_sides_is_native(
    relation: RelationIR, expected: str
) -> None:
    assert _sql(relation) == expected


@pytest.mark.parametrize(
    ("relation", "binding"),
    [
        pytest.param(
            _relation(
                OC,
                _join(
                    FULL,
                    "orders",
                    on=_compare(
                        _read(OC, "orders.buyer", TEXT),
                        "==",
                        _read(OC, "customer.name", TEXT),
                    ),
                ),
            ),
            "customer",
            id="text-key",
        ),
        pytest.param(
            _relation(
                OC,
                _join(
                    FULL,
                    "orders",
                    on=_compare(
                        _read(OC, "orders.amount"),
                        "==",
                        _read(OC, "customer.score", FLOAT),
                    ),
                ),
            ),
            "customer",
            id="int-and-float",
        ),
        pytest.param(
            _relation(OC, _full_on("orders.customer_id", "==", _literal(1))),
            "customer",
            id="int-field-and-literal",
        ),
        pytest.param(
            _relation(OC, _full_on("customer.id", "==", "customer.region_id")),
            "customer",
            id="two-target-fields",
        ),
        pytest.param(
            _relation(
                OCR,
                _join(INNER, "orders", ORDER_CUSTOMER),
                _join(
                    FULL,
                    "orders",
                    on=_compare(
                        _read(OCR, "orders.customer_id"),
                        "==",
                        _read(OCR, "customer.id"),
                    ),
                ),
            ),
            "region",
            id="two-earlier-inputs",
        ),
        pytest.param(
            _relation(OC, _full_on("orders.customer_id", "<", "customer.id")),
            "customer",
            id="not-an-equality",
        ),
        pytest.param(
            _relation(OC, _full_on("orders.customer_id", "!=", "customer.id")),
            "customer",
            id="not-equal",
        ),
        pytest.param(
            _relation(
                OC,
                _join(
                    FULL,
                    "orders",
                    on=_binary(
                        _order_customer(),
                        "and",
                        _binary(
                            _order_customer(),
                            "and",
                            _compare(
                                _read(OC, "orders.id"), "!=", _read(OC, "customer.id")
                            ),
                        ),
                    ),
                ),
            ),
            "customer",
            id="nested-and-bad-leaf",
        ),
        pytest.param(
            _relation(
                OC,
                _join(
                    FULL,
                    "orders",
                    on=_binary(
                        _order_customer(),
                        "or",
                        _compare(
                            _read(OC, "orders.id"), "==", _read(OC, "customer.id")
                        ),
                    ),
                ),
            ),
            "customer",
            id="or",
        ),
        pytest.param(
            _relation(
                OC,
                _join(
                    FULL,
                    "orders",
                    on=_compare(
                        _binary(_read(OC, "orders.customer_id"), "+", _literal(0), INT),
                        "==",
                        _read(OC, "customer.id"),
                    ),
                ),
            ),
            "customer",
            id="computed-operand",
        ),
        pytest.param(
            _relation(
                OC,
                _join(
                    FULL,
                    "orders",
                    ORDER_CUSTOMER,
                    on=_compare(
                        _read(OC, "customer.name", TEXT),
                        "==",
                        _read(OC, "orders.buyer", TEXT),
                    ),
                ),
            ),
            "customer",
            id="int-hop-and-text-on",
        ),
        pytest.param(
            _relation(OC, _join(FULL, "orders", ORDER_BUYER)),
            "customer",
            id="text-hop",
        ),
        pytest.param(
            _relation(
                OC, _join(FULL, "orders", ("orders.score", "customer.score", FLOAT))
            ),
            "customer",
            id="float-hop",
        ),
        pytest.param(
            _relation(
                LS,
                _join(FULL, "lines", LINE_SHIP[0], ("lines.code", "ship.code", TEXT)),
            ),
            "ship",
            id="composite-hop-with-a-text-pair",
        ),
        pytest.param(
            _relation(
                OC,
                _join(
                    FULL,
                    "orders",
                    ORDER_BUYER,
                    on=_compare(
                        _read(OC, "customer.region_id"),
                        "==",
                        _read(OC, "orders.amount"),
                    ),
                ),
            ),
            "customer",
            id="text-hop-and-int-on",
        ),
    ],
)
@pytest.mark.parametrize("dialect", DIALECTS)
def test_a_full_join_on_anything_else_is_refused(
    relation: RelationIR, binding: str, dialect: str
) -> None:
    with pytest.raises((ValueError, MySqlRenderError)) as raised:
        _sql(relation, dialect)

    assert str(raised.value) == _for(dialect, FULL_REFUSAL.format(binding))


@pytest.mark.parametrize(
    ("join", "expected"),
    [
        pytest.param(
            _join(INNER, "lines", *LINE_SHIP),
            f"INNER JOIN {SHIP} ON {LINE_SHIP_SQL}",
            id="hop",
        ),
        pytest.param(
            _join(
                LEFT,
                "lines",
                *LINE_SHIP,
                on=_compare(_read(LS, "ship.qty"), ">", _read(LS, "lines.qty")),
            ),
            f'LEFT JOIN {SHIP} ON {LINE_SHIP_SQL} AND ("ship"."qty" > "lines"."qty")',
            id="hop-then-on",
        ),
    ],
)
@pytest.mark.parametrize("dialect", DIALECTS)
def test_a_composite_relationship_matches_every_pair_in_declared_order(
    join: JoinSpec, expected: str, dialect: str
) -> None:
    assert _sql(_relation(LS, join), dialect) == _for(
        dialect, f"{LINES_FROM}\n{expected}"
    )


@pytest.mark.parametrize(
    ("conjuncts", "expected"),
    [
        pytest.param(("a = b",), "a = b", id="one"),
        pytest.param(("a = b", "(c) OR (d)"), "(a = b) AND ((c) OR (d))", id="two"),
        pytest.param(("x", "y", "z"), "(x) AND (y) AND (z)", id="three"),
    ],
)
def test_one_conjunct_stays_bare_and_several_are_each_parenthesized(
    conjuncts: tuple[str, ...], expected: str
) -> None:
    assert render_conjunction_sql(conjuncts) == expected


def test_a_join_binding_postgresql_would_truncate_is_refused() -> None:
    bindings = ("orders", LONG_BINDING)
    relation = replace(
        _relation(bindings, _join(CROSS, "orders")),
        projections=(_projection("id", _read(bindings, "orders.id")),),
    )

    with pytest.raises(IdentifierTooLongError) as raised:
        render_relation_sql(
            relation,
            sources={
                item.symbol: item
                for item in (_postgres_source("orders"), _postgres_source("regions"))
            },
            relations={},
        )

    assert str(raised.value) == (
        f'PostgreSQL identifier "{"r" * 24}..." is 64 bytes, over the 63 bytes '
        "PostgreSQL keeps of a name"
    )


def test_every_join_input_resolves_before_a_binding_is_quoted() -> None:
    bindings = ("orders", LONG_BINDING, "customer")
    relation = replace(
        _relation(bindings, _join(CROSS, "orders"), _join(CROSS, "orders")),
        projections=(_projection("id", _read(bindings, "orders.id")),),
    )

    with pytest.raises(ValueError) as raised:
        render_relation_sql(
            relation,
            sources={
                item.symbol: item
                for item in (
                    _postgres_source("orders"),
                    _postgres_source("regions"),
                    _mysql_source("customers"),
                )
            },
            relations={},
        )

    assert str(raised.value) == (
        "PostgreSQL relation emission requires postgres.table(Text)"
    )


@pytest.mark.parametrize(
    ("kind", "null_extends", "message"),
    [
        pytest.param("full", (0, 1), FULL_REFUSAL.format("customer"), id="plain-full"),
        pytest.param("outer", (), "'outer' is not a valid JoinKindIR", id="unknown"),
    ],
)
def test_a_join_kind_is_read_as_its_join_kind_or_refused(
    kind: str, null_extends: tuple[int, ...], message: str
) -> None:
    relation = _relation(
        OC,
        _join(
            INNER,
            "orders",
            on=_compare(
                _read(OC, "orders.buyer", TEXT), "==", _read(OC, "customer.name", TEXT)
            ),
        ),
    )
    join = replace(relation.joins[0], kind=kind, null_extends=null_extends)

    with pytest.raises(ValueError) as raised:
        _sql(replace(relation, joins=(join,)))

    assert str(raised.value) == message


def test_mysql_emits_each_join_relation_and_refuses_a_name_too_long() -> None:
    def order_names(name: str) -> RelationIR:
        return replace(
            _relation(OC, _join(INNER, "orders", ORDER_CUSTOMER), name=name),
            projections=(
                _projection("order_id", _read(OC, "orders.id")),
                _projection("customer_name", _read(OC, "customer.name", TEXT)),
            ),
        )

    script = ScriptIR(
        definitions=(
            _mysql_source("orders"),
            _mysql_source("customers"),
            order_names("order_names"),
            _order_ids(),
            order_names("n" * 65),
        )
    )

    result = emit_mysql_sql(script)

    assert [(artifact.name, artifact.sql) for artifact in result.artifacts] == [
        (
            "order_names",
            "SELECT\n    `orders`.`id` AS `order_id`,\n"
            "    `customer`.`name` AS `customer_name`\n"
            "FROM `shop`.`orders` AS `orders`\n"
            "INNER JOIN `shop`.`customers` AS `customer` "
            "ON `orders`.`customer_id` = `customer`.`id`",
        ),
        ("order_ids", "SELECT\n    `id` AS `id`\nFROM `shop`.`orders`"),
    ]
    assert result.diagnostics == (
        Diagnostic(
            code="PIE-B1000",
            severity=Severity.ERROR,
            message=(
                f"MySQL SQL emission is not implemented for RelationIR: {'n' * 65}. "
                "MySQL relation identifier must not exceed 64 characters"
            ),
            location=SourceLocation(
                path="join-emission.pietto",
                line=3,
                column=5,
                end_line=3,
                end_column=9,
            ),
        ),
    )


def _mysql_source(name: str) -> SourceIR:
    return SourceIR(
        symbol=SymbolId(SymbolNamespace.RELATION, name),
        name=name,
        shape_symbol=None,
        row_schema=RowSchemaIR(fields=()),
        connector=ConnectorIR(
            name="mysql.table", arguments=(f"shop.{name}",), span=SPAN
        ),
        span=SPAN,
    )


def _order_ids() -> RelationIR:
    orders = SymbolId(SymbolNamespace.RELATION, "orders")
    return RelationIR(
        symbol=SymbolId(SymbolNamespace.RELATION, "order_ids"),
        name="order_ids",
        kind=RelationKindIR.QUERY,
        source=RelationSourceIR(target=orders, name="orders", span=SPAN),
        filter=None,
        projections=(
            ProjectionIR(
                name="id",
                expression=FieldRefIR(
                    span=SPAN,
                    value_type=INT,
                    name="id",
                    qualifier=(),
                    field=FieldId(owner=orders, name="id"),
                ),
                type_ref=INT,
                span=SPAN,
            ),
        ),
        row_schema=RowSchemaIR(fields=()),
        span=SPAN,
    )


def _compile_source(source: str) -> ScriptIR:
    parsed = parse_source(source, path="join-emission.pietto")
    assert parsed.diagnostics == ()
    assert parsed.ast is not None
    semantic = analyze(parsed.ast)
    assert not any(d.severity is Severity.ERROR for d in semantic.diagnostics), (
        semantic.diagnostics
    )
    assert semantic.script is not None
    lowered = build_ir(semantic.script, semantic.model)
    assert lowered.diagnostics == ()
    assert lowered.ir is not None
    return lowered.ir


@pytest.mark.parametrize("dialect", DIALECTS)
def test_complete_join_sql_matches_golden(dialect: str) -> None:
    source_path, sql_path = GOLDENS[dialect]
    emitter = emit_postgres_sql if dialect == "postgres" else emit_mysql_sql
    result = emitter(_compile_source((REPO_ROOT / source_path).read_text()))

    assert result.diagnostics == ()
    assert [(a.name, a.sql) for a in result.artifacts] == list(
        GOLDEN_ARTIFACTS[dialect].items()
    )
    assert (
        "\n\n".join(f"-- {a.name}\n{a.sql};" for a in result.artifacts) + "\n"
    ).encode() == (REPO_ROOT / sql_path).read_bytes()


@pytest.mark.parametrize("mode", ["loose", "checked", "strict"])
def test_cli_join_golden_checks_and_emits_in_every_mode(
    mode: str, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    monkeypatch.chdir(REPO_ROOT)
    assert cli.main(["check", GOLDEN_INPUT, "--check-mode", mode]) == 0
    checked = capsys.readouterr()
    assert checked.err == ""
    assert (
        cli.main(
            ["emit-sql", GOLDEN_INPUT, "--dialect", "postgres", "--check-mode", mode]
        )
        == 0
    )
    emitted = capsys.readouterr()
    assert emitted.err == ""
    assert emitted.out.encode() == (REPO_ROOT / GOLDEN_SQL).read_bytes()


def test_readme_quick_start_checks_strictly_and_emits_the_sql_it_prints(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """The README quick start runs as written and prints the SQL it shows."""
    readme = (REPO_ROOT / "README.md").read_text(encoding="utf-8")
    section = readme.split("## Quick start", 1)[1].split("\n## ", 1)[0]
    blocks = re.findall(r"```(\w+)\n(.*?)```", section, re.S)
    assert [language for language, _ in blocks] == ["pietto", "bash", "sql"]
    source, commands, sql = (body for _, body in blocks)
    assert "`check` prints `OK: shop.pietto`" in section
    (tmp_path / "shop.pietto").write_text(source, encoding="utf-8")
    monkeypatch.chdir(tmp_path)
    check, emit = (shlex.split(line) for line in commands.splitlines())
    assert check[:2] == ["pietto", "check"] and emit[:2] == ["pietto", "emit-sql"]
    assert cli.main([*check[1:], "--check-mode", "strict", "--format", "json"]) == 0
    assert json.loads(capsys.readouterr().out)["diagnostics"] == []
    assert cli.main(check[1:]) == 0
    assert capsys.readouterr() == ("OK: shop.pietto\n", "")
    assert cli.main(emit[1:]) == 0
    assert capsys.readouterr() == (sql, "")


@pytest.mark.parametrize("output_format", ["text", "json"])
@pytest.mark.parametrize(
    ("dialect", "joins", "reason", "warning"),
    [
        (
            dialect,
            "    let p = peers\n    full join p on rows.name == p.name\n",
            _for(dialect, FULL_REFUSAL.format("p")),
            ("13:20", "this FULL JOIN equality is not between canonical Int fields"),
        )
        for dialect in DIALECTS
    ]
    + [
        (
            dialect,
            "    where any(rows.id == s.id for s in peers)\n"
            "    let p = peers\n    full join p on rows.id == p.id\n",
            _for(dialect, PENDING_FULL_REFUSAL.format("p")),
            (
                "14:5",
                "a `where any(...)` or `where not any(...)` filter comes before "
                "this FULL JOIN",
            ),
        )
        for dialect in DIALECTS
    ],
    ids=["text-full", "mysql-text-full", "semi-full", "mysql-semi-full"],
)
def test_cli_refuses_one_join_relation_and_keeps_other_artifacts(
    output_format: str,
    dialect: str,
    joins: str,
    reason: str,
    warning: tuple[str, str] | None,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    source = (
        "shape Row:\n    id: Int\n    name: Text\n"
        f'source rows: Row = {dialect}.table("shop.rows")\n'
        f'source peers: Row = {dialect}.table("shop.peers")\n'
        "query okay:\n    from rows\n    select:\n        id\n"
        "query refused:\n    from rows\n" + joins + "    select:\n        rows.id\n"
    )
    path = tmp_path / "refusal.pietto"
    path.write_text(source)
    assert (
        cli.main(
            ["emit-sql", str(path), "--dialect", dialect, "--format", output_format]
        )
        == 1
    )
    captured = capsys.readouterr()
    quote = "`" if dialect == "mysql" else '"'
    expected_sql = (
        f"SELECT\n    {quote}id{quote} AS {quote}id{quote}\n"
        f"FROM {quote}shop{quote}.{quote}rows{quote}"
    )
    backend = "MySQL" if dialect == "mysql" else "PostgreSQL"
    message = (
        f"{backend} SQL emission is not implemented for RelationIR: refused. {reason}"
    )
    warning_message = (
        None
        if warning is None
        else (
            f"Single-file SQL emission is unavailable because {warning[1]}; this "
            "warning does not change check's exit status, but emit-sql will "
            "refuse this relation."
        )
    )
    if output_format == "text":
        assert captured.out == f"-- okay\n{expected_sql};\n"
        assert captured.err == (
            (
                f"{path}:{warning[0]} PIE-S2385 warning: {warning_message}\n"
                if warning is not None
                else ""
            )
            + f"{path}:10:1 PIE-B1000 error: {message}\n"
        )
    else:
        assert captured.err == ""
        payload = json.loads(captured.out)
        assert payload["ok"] is False
        assert payload["cli_errors"] == []
        assert payload["artifacts"] == [
            {"kind": "relation", "name": "okay", "sql": expected_sql}
        ]
        diagnostics = payload["diagnostics"]
        assert len(diagnostics) == 1 + (warning is not None)
        if warning is not None:
            reported = diagnostics.pop(0)
            assert (reported["code"], reported["severity"]) == (
                "PIE-S2385",
                "warning",
            )
            assert reported["message"] == warning_message
            assert reported["location"]["path"] == str(path)
            assert (
                f"{reported['location']['line']}:{reported['location']['column']}"
                == warning[0]
            )
        diagnostic = diagnostics[0]
        assert diagnostic["code"] == "PIE-B1000"
        assert diagnostic["severity"] == "error"
        assert diagnostic["message"] == message
        assert diagnostic["location"]["path"] == str(path)
        assert diagnostic["location"]["line"] == 10
        assert diagnostic["location"]["column"] == 1


def _postgres_source(name: str) -> SourceIR:
    source = _mysql_source(name)
    return replace(source, connector=replace(source.connector, name="postgres.table"))


def _projection(name: str, expression: ExpressionIR) -> ProjectionIR:
    return ProjectionIR(
        name=name, expression=expression, type_ref=expression.value_type, span=SPAN
    )


@pytest.mark.parametrize("kind", [INNER, LEFT, RIGHT, SEMI, ANTI, FULL])
def test_join_and_exists_conditions_keep_the_text_null_guard(kind: JoinKindIR) -> None:
    null = LiteralIR(span=SPAN, value_type=BOOL, value=None)
    condition = CallIR(
        span=SPAN,
        value_type=BOOL,
        callee="coalesce",
        callee_symbol=None,
        arguments=(null, null),
    )
    relation = _relation(OC, _join(kind, "orders", on=condition))
    with pytest.raises(ValueError) as raised:
        _sql(relation)
    assert str(raised.value) == (
        FULL_REFUSAL.format("customer")
        if kind is FULL
        else "PostgreSQL types a CASE, COALESCE or NULLIF of only NULL values as text, "
        "which a condition does not take"
    )
    # MySQL takes a NULL of any type where it takes a Boolean.
    if kind is not FULL:
        condition = replace(
            condition, callee_symbol=SymbolId(SymbolNamespace.CALLABLE, "coalesce")
        )
        relation = _relation(OC, _join(kind, "orders", on=condition))
        assert "COALESCE(NULL, NULL)" in _sql(relation, "mysql")


@pytest.mark.parametrize("wrapped", [False, True])
def test_untyped_null_output_is_refused_when_a_join_target_reads_it(
    wrapped: bool,
) -> None:
    null = LiteralIR(span=SPAN, value_type=BOOL, value=None)
    expression: ExpressionIR = null
    if wrapped:
        expression = CallIR(
            span=SPAN,
            value_type=BOOL,
            callee="coalesce",
            callee_symbol=None,
            arguments=(null, null),
        )
    upstream = replace(
        _order_ids(),
        symbol=SymbolId(SymbolNamespace.RELATION, "named_customers"),
        name="named_customers",
        projections=(_projection("value", expression),),
    )
    joined = replace(
        _relation(("orders", "c"), _join(CROSS, "orders")),
        projections=(_projection("id", _read(("orders", "c"), "orders.id")),),
    )
    result = emit_postgres_sql(
        ScriptIR(definitions=(_postgres_source("orders"), upstream, joined))
    )
    # q defines named_customers, the JOIN target it reads, as a CTE.
    assert result.artifacts == ()
    assert result.diagnostics == tuple(
        Diagnostic(
            code="PIE-B1000",
            severity=Severity.ERROR,
            message=f"PostgreSQL SQL emission is not implemented for RelationIR: {name}. "
            "PostgreSQL types a NULL output that another relation reads as text, "
            "which Pietto leaves untyped",
            location=SourceLocation(
                path=SPAN.path, line=3, column=5, end_line=3, end_column=9
            ),
        )
        for name in ("named_customers", "q")
    )


@pytest.mark.parametrize("dialect", DIALECTS)
def test_grouped_self_join_keeps_both_occurrence_keys_and_the_existing_tail(
    dialect: str,
) -> None:
    left, right = _read(CP, "customers.id"), _read(CP, "peer.id")
    count = AggregateCallIR(span=SPAN, value_type=INT, function="count", arguments=())
    relation = replace(
        _relation(CP, _join(CROSS, "customers")),
        projections=(
            _projection("left_id", left),
            _projection("right_id", right),
            _projection("n", count),
        ),
        group_keys=(left, right),
        result_predicate=ResultPredicateIR(
            expression=_compare(count, ">", _literal(1)), span=SPAN
        ),
        order_by=(
            OrderItemIR(expression=right, direction=OrderDirectionIR.DESC, span=SPAN),
        ),
        limit=LimitIR(value=5, span=SPAN),
    )
    result = _emit(dialect, relation, "customers")
    assert result.diagnostics == ()
    assert result.artifacts[0].sql == _for(
        dialect,
        'SELECT\n    "customers"."id" AS "left_id",\n    "peer"."id" AS "right_id",\n'
        '    COUNT(*) AS "n"\nFROM "shop"."customers" AS "customers"\n'
        'CROSS JOIN "shop"."customers" AS "peer"\nGROUP BY\n'
        '    "customers"."id",\n    "peer"."id"\nHAVING\n    COUNT(*) > 1\n'
        'ORDER BY\n    "peer"."id" DESC\nLIMIT 5',
    )


def _emit(dialect: str, relation: RelationIR, *sources: str) -> SqlResult:
    """Emit `relation` for `dialect`, reading each named shop table."""

    if dialect == "postgres":
        return emit_postgres_sql(
            ScriptIR(definitions=(*map(_postgres_source, sources), relation))
        )
    return emit_mysql_sql(
        ScriptIR(definitions=(*map(_mysql_source, sources), relation))
    )


@pytest.mark.parametrize("dialect", DIALECTS)
def test_pending_exists_precedes_authored_where(dialect: str) -> None:
    condition = _compare(_read(CO, "customers.id"), ">", _literal(1))
    relation = replace(
        _relation(CO, _join(SEMI, "customers", CUSTOMER_ORDER)),
        projections=(_projection("id", _read(CO, "customers.id")),),
        filter=FilterIR(expression=condition, span=SPAN),
    )
    result = _emit(dialect, relation, "customers", "orders")
    assert result.diagnostics == ()
    assert result.artifacts[0].sql == _for(
        dialect,
        'SELECT\n    "customers"."id" AS "id"\n' + CUSTOMERS_FROM + "\n"
        f'WHERE ({HAS_ORDERS}) AND ("customers"."id" > 1)',
    )


# Single-file sources whose `q` both targets emit; the MySQL SQL, then the
# PostgreSQL SQL when it is not the MySQL SQL with double quotes.
JOIN_PRELUDE = (
    "shape Order:\n"
    "    id: Int\n"
    "    customer_id: Int | None\n"
    "    amount: Int\n"
    "    day: Date\n"
    "    order_key = unique(id)\n"
    "shape Customer:\n"
    "    id: Int\n"
    "    name: Text\n"
    "    region_id: Int | None\n"
    "    customer_key = unique(id)\n"
    "shape Region:\n"
    "    id: Int\n"
    "    label: Text\n"
    "    region_key = unique(id)\n"
    'source orders: Order = {dialect}.table("shop.orders")\n'
    'source customers: Customer = {dialect}.table("shop.customers")\n'
    'source regions: Region = {dialect}.table("shop.regions")\n'
    "relationship order_customer(order: Order, customer: Customer):\n"
    "    order.customer_id == customer.id\n"
)
LIMITED_ORDERS = (
    "query top:\n"
    "    from orders\n"
    "    select:\n"
    "        id\n"
    "        customer_id\n"
    "    order by:\n"
    "        amount desc\n"
    "    limit 2\n"
)
EMITTED_JOINS = {
    "window": (
        "query q:\n"
        + (
            "    from orders\n"
            "    let c = customers\n"
            "    inner join c on orders.customer_id == c.id\n"
            "    select:\n"
            "        oid = orders.id\n"
            "        rn = row_number() window(partition by c.id order by orders.id)\n"
            "        prev = lag(orders.amount) window(partition by c.id order by orders.id)\n"
        ),
        (
            "SELECT\n"
            "    `orders`.`id` AS `oid`,\n"
            "    CAST(ROW_NUMBER() OVER (PARTITION BY `c`.`id` ORDER BY `orders`.`id` ASC) AS SIGNED) AS `rn`,\n"
            "    LAG(`orders`.`amount`) OVER (PARTITION BY `c`.`id` ORDER BY `orders`.`id` ASC) AS `prev`\n"
            "FROM `shop`.`orders` AS `orders`\n"
            "INNER JOIN `shop`.`customers` AS `c` ON `orders`.`customer_id` = `c`.`id`"
        ),
        (
            "SELECT\n"
            '    "orders"."id" AS "oid",\n'
            '    ROW_NUMBER() OVER (PARTITION BY "c"."id" ORDER BY "orders"."id" ASC) AS "rn",\n'
            '    LAG("orders"."amount") OVER (PARTITION BY "c"."id" ORDER BY "orders"."id" ASC) AS "prev"\n'
            'FROM "shop"."orders" AS "orders"\n'
            'INNER JOIN "shop"."customers" AS "c" ON "orders"."customer_id" = "c"."id"'
        ),
    ),
    "named-window": (
        "query q:\n"
        + (
            "    from orders\n"
            "    let c = customers\n"
            "    inner join c on orders.customer_id == c.id\n"
            "    let w = window(partition by c.id order by orders.id)\n"
            "    select:\n"
            "        oid = orders.id\n"
            "        rn = row_number() window w\n"
            "        rk = rank() window w\n"
        ),
        (
            "SELECT\n"
            "    `orders`.`id` AS `oid`,\n"
            "    CAST(ROW_NUMBER() OVER `w` AS SIGNED) AS `rn`,\n"
            "    CAST(RANK() OVER `w` AS SIGNED) AS `rk`\n"
            "FROM `shop`.`orders` AS `orders`\n"
            "INNER JOIN `shop`.`customers` AS `c` ON `orders`.`customer_id` = `c`.`id`\n"
            "WINDOW\n"
            "    `w` AS (PARTITION BY `c`.`id` ORDER BY `orders`.`id` ASC)"
        ),
        (
            "SELECT\n"
            '    "orders"."id" AS "oid",\n'
            '    ROW_NUMBER() OVER "w" AS "rn",\n'
            '    RANK() OVER "w" AS "rk"\n'
            'FROM "shop"."orders" AS "orders"\n'
            'INNER JOIN "shop"."customers" AS "c" ON "orders"."customer_id" = "c"."id"\n'
            "WINDOW\n"
            '    "w" AS (PARTITION BY "c"."id" ORDER BY "orders"."id" ASC)'
        ),
    ),
    "qualify-hidden-input": (
        "query q:\n"
        + (
            "    from orders\n"
            "    let c = customers\n"
            "    inner join c on orders.customer_id == c.id\n"
            "    select:\n"
            "        oid = orders.id\n"
            "    qualify c.region_id is not None and row_number() window(partition by c.id order by orders.id) <= 2\n"
            "    order by:\n"
            "        oid asc\n"
            "    limit 3\n"
        ),
        (
            "SELECT\n"
            "    `oid`\n"
            "FROM (\n"
            "SELECT\n"
            "    `orders`.`id` AS `oid`,\n"
            "    CAST(ROW_NUMBER() OVER (PARTITION BY `c`.`id` ORDER BY `orders`.`id` ASC) AS SIGNED) AS `__pietto_qualify_0`,\n"
            "    `c`.`region_id` AS `__pietto_qualify_1`,\n"
            "    `orders`.`id` AS `__pietto_qualify_2`\n"
            "FROM `shop`.`orders` AS `orders`\n"
            "INNER JOIN `shop`.`customers` AS `c` ON `orders`.`customer_id` = `c`.`id`\n"
            ") AS `__pietto_qualify`\n"
            "WHERE\n"
            "    (`__pietto_qualify_1` IS NOT NULL) AND (`__pietto_qualify_0` <= 2)\n"
            "ORDER BY\n"
            "    `__pietto_qualify_2` ASC\n"
            "LIMIT 3"
        ),
        (
            "SELECT\n"
            '    "oid"\n'
            "FROM (\n"
            "SELECT\n"
            '    "orders"."id" AS "oid",\n'
            '    ROW_NUMBER() OVER (PARTITION BY "c"."id" ORDER BY "orders"."id" ASC) AS "__pietto_qualify_0",\n'
            '    "c"."region_id" AS "__pietto_qualify_1",\n'
            '    "orders"."id" AS "__pietto_qualify_2"\n'
            'FROM "shop"."orders" AS "orders"\n'
            'INNER JOIN "shop"."customers" AS "c" ON "orders"."customer_id" = "c"."id"\n'
            ') AS "__pietto_qualify"\n'
            "WHERE\n"
            '    ("__pietto_qualify_1" IS NOT NULL) AND ("__pietto_qualify_0" <= 2)\n'
            "ORDER BY\n"
            '    "__pietto_qualify_2" ASC\n'
            "LIMIT 3"
        ),
    ),
    "aggregate-window": (
        "query q:\n"
        + (
            "    from orders\n"
            "    let c = customers\n"
            "    inner join c on orders.customer_id == c.id\n"
            "    select:\n"
            "        oid = orders.id\n"
            "        running = sum(orders.amount) window(partition by c.id order by orders.id)\n"
            "        n = count() window(partition by c.id)\n"
        ),
        (
            "SELECT\n"
            "    `orders`.`id` AS `oid`,\n"
            "    SUM(`orders`.`amount`) OVER (PARTITION BY `c`.`id` ORDER BY `orders`.`id` ASC) AS `running`,\n"
            "    COUNT(*) OVER (PARTITION BY `c`.`id`) AS `n`\n"
            "FROM `shop`.`orders` AS `orders`\n"
            "INNER JOIN `shop`.`customers` AS `c` ON `orders`.`customer_id` = `c`.`id`"
        ),
        (
            "SELECT\n"
            '    "orders"."id" AS "oid",\n'
            '    CAST(SUM(CAST("orders"."amount" AS pg_catalog.int8)) '
            'OVER (PARTITION BY "c"."id" ORDER BY "orders"."id" ASC) '
            'AS pg_catalog.int8) AS "running",\n'
            '    COUNT(*) OVER (PARTITION BY "c"."id") AS "n"\n'
            'FROM "shop"."orders" AS "orders"\n'
            'INNER JOIN "shop"."customers" AS "c" ON "orders"."customer_id" = "c"."id"'
        ),
    ),
    "date-trunc": (
        "query q:\n"
        + (
            "    from orders\n"
            "    let c = customers\n"
            "    left join c on orders.customer_id == c.id\n"
            "    select:\n"
            "        oid = orders.id\n"
            '        m = date_trunc("month", orders.day)\n'
        ),
        (
            "SELECT\n"
            "    `orders`.`id` AS `oid`,\n"
            "    DATE_SUB(`orders`.`day`, INTERVAL (DAYOFMONTH(`orders`.`day`) - 1) DAY) AS `m`\n"
            "FROM `shop`.`orders` AS `orders`\n"
            "LEFT JOIN `shop`.`customers` AS `c` ON `orders`.`customer_id` = `c`.`id`"
        ),
        (
            "SELECT\n"
            '    "orders"."id" AS "oid",\n'
            '    CAST(date_trunc(\'month\', CAST("orders"."day" AS timestamp)) AS date) AS "m"\n'
            'FROM "shop"."orders" AS "orders"\n'
            'LEFT JOIN "shop"."customers" AS "c" ON "orders"."customer_id" = "c"."id"'
        ),
    ),
    "full-target-side-first": (
        "query q:\n"
        + (
            "    from orders\n"
            "    let c = customers\n"
            "    full join c on c.id == orders.customer_id\n"
            "    select:\n"
            "        oid = orders.id\n"
            "        cid = c.id\n"
        ),
        (
            "SELECT\n"
            "    `__pietto_full`.`__pietto_full_0` AS `oid`,\n"
            "    `__pietto_full`.`__pietto_full_1` AS `cid`\n"
            "FROM (\n"
            "SELECT\n"
            "    `orders`.`id` AS `__pietto_full_0`,\n"
            "    `c`.`id` AS `__pietto_full_1`\n"
            "FROM `shop`.`orders` AS `orders`\n"
            "LEFT JOIN `shop`.`customers` AS `c` ON `c`.`id` = `orders`.`customer_id`\n"
            "UNION ALL\n"
            "SELECT\n"
            "    `orders`.`id` AS `__pietto_full_0`,\n"
            "    `c`.`id` AS `__pietto_full_1`\n"
            "FROM `shop`.`orders` AS `orders`\n"
            "RIGHT JOIN `shop`.`customers` AS `c` ON `c`.`id` = `orders`.`customer_id`\n"
            "WHERE `orders`.`customer_id` IS NULL\n"
            ") AS `__pietto_full`"
        ),
        (
            "SELECT\n"
            '    "orders"."id" AS "oid",\n'
            '    "c"."id" AS "cid"\n'
            'FROM "shop"."orders" AS "orders"\n'
            'FULL JOIN "shop"."customers" AS "c" ON "c"."id" = "orders"."customer_id"'
        ),
    ),
    "full-two-equalities": (
        "query q:\n"
        + (
            "    from orders\n"
            "    let c = customers\n"
            "    full join c on orders.customer_id == c.id and orders.amount == c.region_id\n"
            "    select:\n"
            "        oid = orders.id\n"
            "        cid = c.id\n"
        ),
        (
            "SELECT\n"
            "    `__pietto_full`.`__pietto_full_0` AS `oid`,\n"
            "    `__pietto_full`.`__pietto_full_1` AS `cid`\n"
            "FROM (\n"
            "SELECT\n"
            "    `orders`.`id` AS `__pietto_full_0`,\n"
            "    `c`.`id` AS `__pietto_full_1`\n"
            "FROM `shop`.`orders` AS `orders`\n"
            "LEFT JOIN `shop`.`customers` AS `c` ON (`orders`.`customer_id` = `c`.`id`) AND (`orders`.`amount` = `c`.`region_id`)\n"
            "UNION ALL\n"
            "SELECT\n"
            "    `orders`.`id` AS `__pietto_full_0`,\n"
            "    `c`.`id` AS `__pietto_full_1`\n"
            "FROM `shop`.`orders` AS `orders`\n"
            "RIGHT JOIN `shop`.`customers` AS `c` ON (`orders`.`customer_id` = `c`.`id`) AND (`orders`.`amount` = `c`.`region_id`)\n"
            "WHERE `orders`.`customer_id` IS NULL\n"
            ") AS `__pietto_full`"
        ),
        (
            "SELECT\n"
            '    "orders"."id" AS "oid",\n'
            '    "c"."id" AS "cid"\n'
            'FROM "shop"."orders" AS "orders"\n'
            'FULL JOIN "shop"."customers" AS "c" ON ("orders"."customer_id" = "c"."id") AND ("orders"."amount" = "c"."region_id")'
        ),
    ),
    "full-relationship": (
        "query q:\n"
        + (
            "    from orders\n"
            "    let c = customers\n"
            "    full join c on order_customer(orders, c)\n"
            "    select:\n"
            "        oid = orders.id\n"
            "        cid = c.id\n"
        ),
        (
            "SELECT\n"
            "    `__pietto_full`.`__pietto_full_0` AS `oid`,\n"
            "    `__pietto_full`.`__pietto_full_1` AS `cid`\n"
            "FROM (\n"
            "SELECT\n"
            "    `orders`.`id` AS `__pietto_full_0`,\n"
            "    `c`.`id` AS `__pietto_full_1`\n"
            "FROM `shop`.`orders` AS `orders`\n"
            "LEFT JOIN `shop`.`customers` AS `c` ON `orders`.`customer_id` = `c`.`id`\n"
            "UNION ALL\n"
            "SELECT\n"
            "    `orders`.`id` AS `__pietto_full_0`,\n"
            "    `c`.`id` AS `__pietto_full_1`\n"
            "FROM `shop`.`orders` AS `orders`\n"
            "RIGHT JOIN `shop`.`customers` AS `c` ON `orders`.`customer_id` = `c`.`id`\n"
            "WHERE `orders`.`customer_id` IS NULL\n"
            ") AS `__pietto_full`"
        ),
        (
            "SELECT\n"
            '    "orders"."id" AS "oid",\n'
            '    "c"."id" AS "cid"\n'
            'FROM "shop"."orders" AS "orders"\n'
            'FULL JOIN "shop"."customers" AS "c" ON "orders"."customer_id" = "c"."id"'
        ),
    ),
    "full-then-left": (
        "query q:\n"
        + (
            "    from orders\n"
            "    let c = customers\n"
            "    full join c on orders.customer_id == c.id\n"
            "    let r = regions\n"
            "    left join r on r.id == c.region_id\n"
            "    where orders.amount > 1\n"
            "    select:\n"
            "        oid = orders.id\n"
            "        label = r.label\n"
            "    order by:\n"
            "        orders.id desc\n"
            "    limit 5\n"
        ),
        (
            "SELECT\n"
            "    `__pietto_full`.`__pietto_full_0` AS `oid`,\n"
            "    `r`.`label` AS `label`\n"
            "FROM (\n"
            "SELECT\n"
            "    `orders`.`id` AS `__pietto_full_0`,\n"
            "    `c`.`region_id` AS `__pietto_full_1`,\n"
            "    `orders`.`amount` AS `__pietto_full_2`\n"
            "FROM `shop`.`orders` AS `orders`\n"
            "LEFT JOIN `shop`.`customers` AS `c` ON `orders`.`customer_id` = `c`.`id`\n"
            "UNION ALL\n"
            "SELECT\n"
            "    `orders`.`id` AS `__pietto_full_0`,\n"
            "    `c`.`region_id` AS `__pietto_full_1`,\n"
            "    `orders`.`amount` AS `__pietto_full_2`\n"
            "FROM `shop`.`orders` AS `orders`\n"
            "RIGHT JOIN `shop`.`customers` AS `c` ON `orders`.`customer_id` = `c`.`id`\n"
            "WHERE `orders`.`customer_id` IS NULL\n"
            ") AS `__pietto_full`\n"
            "LEFT JOIN `shop`.`regions` AS `r` ON `r`.`id` = `__pietto_full`.`__pietto_full_1`\n"
            "WHERE `__pietto_full`.`__pietto_full_2` > 1\n"
            "ORDER BY\n"
            "    `__pietto_full`.`__pietto_full_0` DESC\n"
            "LIMIT 5"
        ),
        (
            "SELECT\n"
            '    "orders"."id" AS "oid",\n'
            '    "r"."label" AS "label"\n'
            'FROM "shop"."orders" AS "orders"\n'
            'FULL JOIN "shop"."customers" AS "c" ON "orders"."customer_id" = "c"."id"\n'
            'LEFT JOIN "shop"."regions" AS "r" ON "r"."id" = "c"."region_id"\n'
            'WHERE "orders"."amount" > 1\n'
            "ORDER BY\n"
            '    "orders"."id" DESC\n'
            "LIMIT 5"
        ),
    ),
    "full-then-right": (
        "query q:\n"
        + (
            "    from orders\n"
            "    let c = customers\n"
            "    full join c on orders.customer_id == c.id\n"
            "    let r = regions\n"
            "    right join r on r.id == c.region_id\n"
            "    select:\n"
            "        oid = orders.id\n"
            "        cid = c.id\n"
            "        rid = r.id\n"
        ),
        (
            "SELECT\n"
            "    `__pietto_full`.`__pietto_full_0` AS `oid`,\n"
            "    `__pietto_full`.`__pietto_full_1` AS `cid`,\n"
            "    `r`.`id` AS `rid`\n"
            "FROM (\n"
            "SELECT\n"
            "    `orders`.`id` AS `__pietto_full_0`,\n"
            "    `c`.`id` AS `__pietto_full_1`,\n"
            "    `c`.`region_id` AS `__pietto_full_2`\n"
            "FROM `shop`.`orders` AS `orders`\n"
            "LEFT JOIN `shop`.`customers` AS `c` ON `orders`.`customer_id` = `c`.`id`\n"
            "UNION ALL\n"
            "SELECT\n"
            "    `orders`.`id` AS `__pietto_full_0`,\n"
            "    `c`.`id` AS `__pietto_full_1`,\n"
            "    `c`.`region_id` AS `__pietto_full_2`\n"
            "FROM `shop`.`orders` AS `orders`\n"
            "RIGHT JOIN `shop`.`customers` AS `c` ON `orders`.`customer_id` = `c`.`id`\n"
            "WHERE `orders`.`customer_id` IS NULL\n"
            ") AS `__pietto_full`\n"
            "RIGHT JOIN `shop`.`regions` AS `r` ON `r`.`id` = `__pietto_full`.`__pietto_full_2`"
        ),
        (
            "SELECT\n"
            '    "orders"."id" AS "oid",\n'
            '    "c"."id" AS "cid",\n'
            '    "r"."id" AS "rid"\n'
            'FROM "shop"."orders" AS "orders"\n'
            'FULL JOIN "shop"."customers" AS "c" ON "orders"."customer_id" = "c"."id"\n'
            'RIGHT JOIN "shop"."regions" AS "r" ON "r"."id" = "c"."region_id"'
        ),
    ),
    "full-then-full": (
        "query q:\n"
        + (
            "    from orders\n"
            "    let c = customers\n"
            "    full join c on orders.customer_id == c.id\n"
            "    let r = regions\n"
            "    full join r on r.id == c.region_id\n"
            "    select:\n"
            "        oid = orders.id\n"
            "        cid = c.id\n"
            "        rid = r.id\n"
        ),
        (
            "SELECT\n"
            "    `__pietto_full`.`__pietto_full_0` AS `oid`,\n"
            "    `__pietto_full`.`__pietto_full_1` AS `cid`,\n"
            "    `__pietto_full`.`__pietto_full_2` AS `rid`\n"
            "FROM (\n"
            "SELECT\n"
            "    `__pietto_full`.`__pietto_full_0` AS `__pietto_full_0`,\n"
            "    `__pietto_full`.`__pietto_full_1` AS `__pietto_full_1`,\n"
            "    `r`.`id` AS `__pietto_full_2`\n"
            "FROM (\n"
            "SELECT\n"
            "    `orders`.`id` AS `__pietto_full_0`,\n"
            "    `c`.`id` AS `__pietto_full_1`,\n"
            "    `c`.`region_id` AS `__pietto_full_2`\n"
            "FROM `shop`.`orders` AS `orders`\n"
            "LEFT JOIN `shop`.`customers` AS `c` ON `orders`.`customer_id` = `c`.`id`\n"
            "UNION ALL\n"
            "SELECT\n"
            "    `orders`.`id` AS `__pietto_full_0`,\n"
            "    `c`.`id` AS `__pietto_full_1`,\n"
            "    `c`.`region_id` AS `__pietto_full_2`\n"
            "FROM `shop`.`orders` AS `orders`\n"
            "RIGHT JOIN `shop`.`customers` AS `c` ON `orders`.`customer_id` = `c`.`id`\n"
            "WHERE `orders`.`customer_id` IS NULL\n"
            ") AS `__pietto_full`\n"
            "LEFT JOIN `shop`.`regions` AS `r` ON `r`.`id` = `__pietto_full`.`__pietto_full_2`\n"
            "UNION ALL\n"
            "SELECT\n"
            "    `__pietto_full`.`__pietto_full_0` AS `__pietto_full_0`,\n"
            "    `__pietto_full`.`__pietto_full_1` AS `__pietto_full_1`,\n"
            "    `r`.`id` AS `__pietto_full_2`\n"
            "FROM (\n"
            "SELECT\n"
            "    `orders`.`id` AS `__pietto_full_0`,\n"
            "    `c`.`id` AS `__pietto_full_1`,\n"
            "    `c`.`region_id` AS `__pietto_full_2`\n"
            "FROM `shop`.`orders` AS `orders`\n"
            "LEFT JOIN `shop`.`customers` AS `c` ON `orders`.`customer_id` = `c`.`id`\n"
            "UNION ALL\n"
            "SELECT\n"
            "    `orders`.`id` AS `__pietto_full_0`,\n"
            "    `c`.`id` AS `__pietto_full_1`,\n"
            "    `c`.`region_id` AS `__pietto_full_2`\n"
            "FROM `shop`.`orders` AS `orders`\n"
            "RIGHT JOIN `shop`.`customers` AS `c` ON `orders`.`customer_id` = `c`.`id`\n"
            "WHERE `orders`.`customer_id` IS NULL\n"
            ") AS `__pietto_full`\n"
            "RIGHT JOIN `shop`.`regions` AS `r` ON `r`.`id` = `__pietto_full`.`__pietto_full_2`\n"
            "WHERE `__pietto_full`.`__pietto_full_2` IS NULL\n"
            ") AS `__pietto_full`"
        ),
        (
            "SELECT\n"
            '    "orders"."id" AS "oid",\n'
            '    "c"."id" AS "cid",\n'
            '    "r"."id" AS "rid"\n'
            'FROM "shop"."orders" AS "orders"\n'
            'FULL JOIN "shop"."customers" AS "c" ON "orders"."customer_id" = "c"."id"\n'
            'FULL JOIN "shop"."regions" AS "r" ON "r"."id" = "c"."region_id"'
        ),
    ),
    "full-group-count": (
        "query q:\n"
        + (
            "    from orders\n"
            "    let c = customers\n"
            "    full join c on orders.customer_id == c.id\n"
            "    group by c.id\n"
            "    select:\n"
            "        cid = c.id\n"
            "        n = count()\n"
        ),
        (
            "SELECT\n"
            "    `__pietto_full`.`__pietto_full_0` AS `cid`,\n"
            "    COUNT(*) AS `n`\n"
            "FROM (\n"
            "SELECT\n"
            "    `c`.`id` AS `__pietto_full_0`\n"
            "FROM `shop`.`orders` AS `orders`\n"
            "LEFT JOIN `shop`.`customers` AS `c` ON `orders`.`customer_id` = `c`.`id`\n"
            "UNION ALL\n"
            "SELECT\n"
            "    `c`.`id` AS `__pietto_full_0`\n"
            "FROM `shop`.`orders` AS `orders`\n"
            "RIGHT JOIN `shop`.`customers` AS `c` ON `orders`.`customer_id` = `c`.`id`\n"
            "WHERE `orders`.`customer_id` IS NULL\n"
            ") AS `__pietto_full`\n"
            "GROUP BY\n"
            "    `__pietto_full`.`__pietto_full_0`"
        ),
        (
            "SELECT\n"
            '    "c"."id" AS "cid",\n'
            '    COUNT(*) AS "n"\n'
            'FROM "shop"."orders" AS "orders"\n'
            'FULL JOIN "shop"."customers" AS "c" ON "orders"."customer_id" = "c"."id"\n'
            "GROUP BY\n"
            '    "c"."id"'
        ),
    ),
    "full-window": (
        "query q:\n"
        + (
            "    from orders\n"
            "    let c = customers\n"
            "    full join c on orders.customer_id == c.id\n"
            "    select:\n"
            "        oid = orders.id\n"
            "        rn = row_number() window(order by c.id)\n"
        ),
        (
            "SELECT\n"
            "    `__pietto_full`.`__pietto_full_0` AS `oid`,\n"
            "    CAST(ROW_NUMBER() OVER (ORDER BY `__pietto_full`.`__pietto_full_1` ASC) AS SIGNED) AS `rn`\n"
            "FROM (\n"
            "SELECT\n"
            "    `orders`.`id` AS `__pietto_full_0`,\n"
            "    `c`.`id` AS `__pietto_full_1`\n"
            "FROM `shop`.`orders` AS `orders`\n"
            "LEFT JOIN `shop`.`customers` AS `c` ON `orders`.`customer_id` = `c`.`id`\n"
            "UNION ALL\n"
            "SELECT\n"
            "    `orders`.`id` AS `__pietto_full_0`,\n"
            "    `c`.`id` AS `__pietto_full_1`\n"
            "FROM `shop`.`orders` AS `orders`\n"
            "RIGHT JOIN `shop`.`customers` AS `c` ON `orders`.`customer_id` = `c`.`id`\n"
            "WHERE `orders`.`customer_id` IS NULL\n"
            ") AS `__pietto_full`"
        ),
        (
            "SELECT\n"
            '    "orders"."id" AS "oid",\n'
            '    ROW_NUMBER() OVER (ORDER BY "c"."id" ASC) AS "rn"\n'
            'FROM "shop"."orders" AS "orders"\n'
            'FULL JOIN "shop"."customers" AS "c" ON "orders"."customer_id" = "c"."id"'
        ),
    ),
    "full-qualify": (
        "query q:\n"
        + (
            "    from orders\n"
            "    let c = customers\n"
            "    full join c on orders.customer_id == c.id\n"
            "    select:\n"
            "        oid = orders.id\n"
            "        cid = c.id\n"
            "    qualify row_number() window(partition by c.id order by orders.id) == 1\n"
        ),
        (
            "SELECT\n"
            "    `oid`,\n"
            "    `cid`\n"
            "FROM (\n"
            "SELECT\n"
            "    `__pietto_full`.`__pietto_full_0` AS `oid`,\n"
            "    `__pietto_full`.`__pietto_full_1` AS `cid`,\n"
            "    CAST(ROW_NUMBER() OVER (PARTITION BY `__pietto_full`.`__pietto_full_1` ORDER BY `__pietto_full`.`__pietto_full_0` ASC) AS SIGNED) AS `__pietto_qualify_0`\n"
            "FROM (\n"
            "SELECT\n"
            "    `orders`.`id` AS `__pietto_full_0`,\n"
            "    `c`.`id` AS `__pietto_full_1`\n"
            "FROM `shop`.`orders` AS `orders`\n"
            "LEFT JOIN `shop`.`customers` AS `c` ON `orders`.`customer_id` = `c`.`id`\n"
            "UNION ALL\n"
            "SELECT\n"
            "    `orders`.`id` AS `__pietto_full_0`,\n"
            "    `c`.`id` AS `__pietto_full_1`\n"
            "FROM `shop`.`orders` AS `orders`\n"
            "RIGHT JOIN `shop`.`customers` AS `c` ON `orders`.`customer_id` = `c`.`id`\n"
            "WHERE `orders`.`customer_id` IS NULL\n"
            ") AS `__pietto_full`\n"
            ") AS `__pietto_qualify`\n"
            "WHERE\n"
            "    `__pietto_qualify_0` = 1"
        ),
        (
            "SELECT\n"
            '    "oid",\n'
            '    "cid"\n'
            "FROM (\n"
            "SELECT\n"
            '    "orders"."id" AS "oid",\n'
            '    "c"."id" AS "cid",\n'
            '    ROW_NUMBER() OVER (PARTITION BY "c"."id" ORDER BY "orders"."id" ASC) AS "__pietto_qualify_0"\n'
            'FROM "shop"."orders" AS "orders"\n'
            'FULL JOIN "shop"."customers" AS "c" ON "orders"."customer_id" = "c"."id"\n'
            ') AS "__pietto_qualify"\n'
            "WHERE\n"
            '    "__pietto_qualify_0" = 1'
        ),
    ),
    "full-over-limit-cte": (
        LIMITED_ORDERS
        + "query q:\n"
        + (
            "    from top\n"
            "    let c = customers\n"
            "    full join c on top.customer_id == c.id\n"
            "    select:\n"
            "        oid = top.id\n"
            "        cid = c.id\n"
        ),
        (
            "WITH `top` AS (\n"
            "SELECT\n"
            "    `id` AS `id`,\n"
            "    `customer_id` AS `customer_id`\n"
            "FROM `shop`.`orders`\n"
            "ORDER BY\n"
            "    `amount` DESC\n"
            "LIMIT 2\n"
            ")\n"
            "SELECT\n"
            "    `__pietto_full`.`__pietto_full_0` AS `oid`,\n"
            "    `__pietto_full`.`__pietto_full_1` AS `cid`\n"
            "FROM (\n"
            "SELECT\n"
            "    `top`.`id` AS `__pietto_full_0`,\n"
            "    `c`.`id` AS `__pietto_full_1`\n"
            "FROM `top` AS `top`\n"
            "LEFT JOIN `shop`.`customers` AS `c` ON `top`.`customer_id` = `c`.`id`\n"
            "UNION ALL\n"
            "SELECT\n"
            "    `top`.`id` AS `__pietto_full_0`,\n"
            "    `c`.`id` AS `__pietto_full_1`\n"
            "FROM `top` AS `top`\n"
            "RIGHT JOIN `shop`.`customers` AS `c` ON `top`.`customer_id` = `c`.`id`\n"
            "WHERE `top`.`customer_id` IS NULL\n"
            ") AS `__pietto_full`"
        ),
        (
            'WITH "top" AS (\n'
            "SELECT\n"
            '    "id" AS "id",\n'
            '    "customer_id" AS "customer_id"\n'
            'FROM "shop"."orders"\n'
            "ORDER BY\n"
            '    "amount" DESC\n'
            "LIMIT 2\n"
            ")\n"
            "SELECT\n"
            '    "top"."id" AS "oid",\n'
            '    "c"."id" AS "cid"\n'
            'FROM "top" AS "top"\n'
            'FULL JOIN "shop"."customers" AS "c" ON "top"."customer_id" = "c"."id"'
        ),
    ),
    "full-tail-any": (
        "query q:\n"
        + (
            "    from orders\n"
            "    let c = customers\n"
            "    full join c on orders.customer_id == c.id\n"
            "    where any(r.id == c.region_id for r in regions)\n"
            "    select:\n"
            "        oid = orders.id\n"
            "        cid = c.id\n"
        ),
        (
            "SELECT\n"
            "    `__pietto_full`.`__pietto_full_0` AS `oid`,\n"
            "    `__pietto_full`.`__pietto_full_1` AS `cid`\n"
            "FROM (\n"
            "SELECT\n"
            "    `orders`.`id` AS `__pietto_full_0`,\n"
            "    `c`.`id` AS `__pietto_full_1`,\n"
            "    `c`.`region_id` AS `__pietto_full_2`\n"
            "FROM `shop`.`orders` AS `orders`\n"
            "LEFT JOIN `shop`.`customers` AS `c` ON `orders`.`customer_id` = `c`.`id`\n"
            "UNION ALL\n"
            "SELECT\n"
            "    `orders`.`id` AS `__pietto_full_0`,\n"
            "    `c`.`id` AS `__pietto_full_1`,\n"
            "    `c`.`region_id` AS `__pietto_full_2`\n"
            "FROM `shop`.`orders` AS `orders`\n"
            "RIGHT JOIN `shop`.`customers` AS `c` ON `orders`.`customer_id` = `c`.`id`\n"
            "WHERE `orders`.`customer_id` IS NULL\n"
            ") AS `__pietto_full`\n"
            "WHERE EXISTS (SELECT 1 FROM `shop`.`regions` AS `_pietto_value_1` WHERE `_pietto_value_1`.`id` = `__pietto_full`.`__pietto_full_2`)"
        ),
        (
            "SELECT\n"
            '    "orders"."id" AS "oid",\n'
            '    "c"."id" AS "cid"\n'
            'FROM "shop"."orders" AS "orders"\n'
            'FULL JOIN "shop"."customers" AS "c" ON "orders"."customer_id" = "c"."id"\n'
            'WHERE EXISTS (SELECT 1 FROM "shop"."regions" AS "_pietto_value_1" WHERE "_pietto_value_1"."id" = "c"."region_id")'
        ),
    ),
    # A set-insensitive aggregate over a repeating JOIN, an aggregate of the
    # many side of a LEFT or RIGHT JOIN whose `on` matches the other side's
    # key, an anti-join through a never-None field and a JOIN on every GROUP
    # BY key of a grouped query emit one ordinary grouped JOIN.
    "left-set-insensitive": (
        "query q:\n"
        + (
            "    from customers\n"
            "    let o = orders\n"
            "    left join o on order_customer(o, customers)\n"
            "    group by customers.region_id\n"
            "    select:\n"
            "        rid = customers.region_id\n"
            "        top = max(o.amount)\n"
            "        n = count_distinct(customers.id)\n"
        ),
        (
            "SELECT\n"
            "    `customers`.`region_id` AS `rid`,\n"
            "    MAX(`o`.`amount`) AS `top`,\n"
            "    COUNT(DISTINCT `customers`.`id`) AS `n`\n"
            "FROM `shop`.`customers` AS `customers`\n"
            "LEFT JOIN `shop`.`orders` AS `o` ON `o`.`customer_id` = `customers`.`id`\n"
            "GROUP BY\n"
            "    `customers`.`region_id`"
        ),
        None,
    ),
    "left-many-side": (
        "query q:\n"
        + (
            "    from customers\n"
            "    let o = orders\n"
            "    left join o on order_customer(o, customers)\n"
            "    group by customers.region_id\n"
            "    select:\n"
            "        rid = customers.region_id\n"
            "        n = count(o.id)\n"
        ),
        (
            "SELECT\n"
            "    `customers`.`region_id` AS `rid`,\n"
            "    COUNT(`o`.`id`) AS `n`\n"
            "FROM `shop`.`customers` AS `customers`\n"
            "LEFT JOIN `shop`.`orders` AS `o` ON `o`.`customer_id` = `customers`.`id`\n"
            "GROUP BY\n"
            "    `customers`.`region_id`"
        ),
        None,
    ),
    "right-many-side": (
        "query q:\n"
        + (
            "    from orders\n"
            "    let c = customers\n"
            "    right join c on order_customer(orders, c)\n"
            "    group by c.region_id\n"
            "    select:\n"
            "        rid = c.region_id\n"
            "        n = count(orders.id)\n"
        ),
        (
            "SELECT\n"
            "    `c`.`region_id` AS `rid`,\n"
            "    COUNT(`orders`.`id`) AS `n`\n"
            "FROM `shop`.`orders` AS `orders`\n"
            "RIGHT JOIN `shop`.`customers` AS `c` ON `orders`.`customer_id` = `c`.`id`\n"
            "GROUP BY\n"
            "    `c`.`region_id`"
        ),
        None,
    ),
    "left-anti-join": (
        "query q:\n"
        + (
            "    from customers\n"
            "    let o = orders\n"
            "    left join o on order_customer(o, customers)\n"
            "    where o.id is None\n"
            "    group by customers.region_id\n"
            "    select:\n"
            "        rid = customers.region_id\n"
            "        n = count(customers.id)\n"
        ),
        (
            "SELECT\n"
            "    `customers`.`region_id` AS `rid`,\n"
            "    COUNT(`customers`.`id`) AS `n`\n"
            "FROM `shop`.`customers` AS `customers`\n"
            "LEFT JOIN `shop`.`orders` AS `o` ON `o`.`customer_id` = `customers`.`id`\n"
            "WHERE `o`.`id` IS NULL\n"
            "GROUP BY\n"
            "    `customers`.`region_id`"
        ),
        None,
    ),
    "left-grouped-key": (
        "query per_customer:\n"
        "    from orders\n"
        "    group by customer_id\n"
        "    select:\n"
        "        customer_id\n"
        "        n = count()\n"
        "query q:\n"
        + (
            "    from customers\n"
            "    let p = per_customer\n"
            "    left join p on p.customer_id == customers.id\n"
            "    group by customers.region_id\n"
            "    select:\n"
            "        rid = customers.region_id\n"
            "        n = count(customers.id)\n"
            "        m = count(p.n)\n"
        ),
        (
            "WITH `per_customer` AS (\n"
            "SELECT\n"
            "    `customer_id` AS `customer_id`,\n"
            "    COUNT(*) AS `n`\n"
            "FROM `shop`.`orders`\n"
            "GROUP BY\n"
            "    `customer_id`\n"
            ")\n"
            "SELECT\n"
            "    `customers`.`region_id` AS `rid`,\n"
            "    COUNT(`customers`.`id`) AS `n`,\n"
            "    COUNT(`p`.`n`) AS `m`\n"
            "FROM `shop`.`customers` AS `customers`\n"
            "LEFT JOIN `per_customer` AS `p` ON `p`.`customer_id` = `customers`.`id`\n"
            "GROUP BY\n"
            "    `customers`.`region_id`"
        ),
        None,
    ),
}


@pytest.mark.parametrize("dialect", DIALECTS)
@pytest.mark.parametrize(
    "source", (rows.CANONICAL, rows.HEAD + rows.GROUPED), ids=("left", "grouped")
)
def test_a_relationship_over_query_rows_emits_its_written_on(
    source: str, dialect: str
) -> None:
    emitter = emit_postgres_sql if dialect == "postgres" else emit_mysql_sql

    def emitted(text: str) -> list[tuple[str, str]]:
        result = emitter(
            _compile_source(text.replace("postgres.table", f"{dialect}.table"))
        )
        assert result.diagnostics == ()
        return [(artifact.name, artifact.sql) for artifact in result.artifacts]

    assert emitted(source) == emitted(rows.written_on(source))


@pytest.mark.parametrize("dialect", DIALECTS)
@pytest.mark.parametrize("name", EMITTED_JOINS)
def test_each_join_relation_emits_on_both_targets(name: str, dialect: str) -> None:
    body, mysql_sql, postgres_sql = EMITTED_JOINS[name]
    source = JOIN_PRELUDE.format(dialect=dialect) + "\n" + body
    emitter = emit_postgres_sql if dialect == "postgres" else emit_mysql_sql
    result = emitter(_compile_source(source))

    assert result.diagnostics == ()
    assert result.artifacts[-1].name == "q"
    if dialect == "mysql":
        assert result.artifacts[-1].sql == mysql_sql
    else:
        assert result.artifacts[-1].sql == (
            mysql_sql.replace("`", '"') if postgres_sql is None else postgres_sql
        )


_GOLDEN_INVENTORY = runpy.run_path(str(REPO_ROOT / "scripts/check_goldens.py"))
_GOLDEN_PROGRAMS = sorted(
    {
        path
        for name, paths in _GOLDEN_INVENTORY["FIXTURE_INPUTS"].items()
        if name.endswith(".sql")
        for path in paths
    }
)


@pytest.mark.parametrize("input_path", _GOLDEN_PROGRAMS)
@pytest.mark.parametrize("dialect", ["postgres", "mysql"])
def test_appending_a_join_keeps_every_existing_golden_artifact(
    input_path: str, dialect: str
) -> None:
    source = (
        (REPO_ROOT / input_path)
        .read_text()
        .replace("mysql.table", "postgres.table")
        .replace("sqlite.table", "postgres.table")
        .replace("postgres.table", f"{dialect}.table")
    )
    original = _compile_source(source)
    shaped = next(
        (
            item
            for item in original.definitions
            if isinstance(item, SourceIR)
            and item.shape_symbol is not None
            and item.row_schema.fields
        ),
        None,
    )
    if shaped is None:
        pytest.skip("The golden input has no shaped source")
    name, binding = "join_probe", "join_probe_peer"
    while name in source or binding in source:
        name += "0"
        binding += "0"
    appended = _compile_source(
        source + f"\nquery {name}:\n    from {shaped.name}\n"
        f"    let {binding} = {shaped.name}\n    cross join {binding}\n"
        f"    select:\n        join_probe_key = {shaped.name}.{shaped.row_schema.fields[0].name}\n"
    )
    emitter = emit_postgres_sql if dialect == "postgres" else emit_mysql_sql
    before, after = emitter(original), emitter(appended)
    assert after.artifacts[:-1] == before.artifacts
    assert after.artifacts[-1].name == name
    assert "CROSS JOIN " in after.artifacts[-1].sql
    assert after.diagnostics == before.diagnostics


@pytest.mark.parametrize("command", ["check", "emit-sql"])
def test_join_golden_is_deterministic_across_hash_seeds(command: str) -> None:
    arguments = [
        sys.executable,
        "-c",
        "from pietto.cli import main; raise SystemExit(main())",
        command,
        GOLDEN_INPUT,
    ]
    if command == "emit-sql":
        arguments.extend(["--dialect", "postgres"])
    outputs = []
    for seed in ("0", "1"):
        environment = {
            **os.environ,
            "PYTHONHASHSEED": seed,
            "PYTHONPATH": str(Path(pietto.__file__).resolve().parents[1]),
        }
        completed = subprocess.run(
            arguments, cwd=REPO_ROOT, env=environment, capture_output=True, check=False
        )
        assert completed.returncode == 0, completed.stderr
        outputs.append((completed.stdout, completed.stderr))
    assert outputs[0] == outputs[1]


_ASOF_PG = (
    'SELECT\n    "orders"."id" AS "order_id",\n    "{t}"."amount_cents" AS "c"\n'
    'FROM "shop"."orders" AS "orders"\n'
    '{kind} JOIN LATERAL (SELECT * FROM "shop"."{table}" AS "{t}" WHERE {where} '
    'ORDER BY "{t}"."valid_from" DESC LIMIT 1) AS "{t}" ON TRUE'
)
_ASOF_KEY = '("orders"."product_id" = "price"."product_id")'
_ASOF_TIME = '("orders"."ordered_at" >= "price"."valid_from")'
_ASOF_SEMI = (
    "let s = prices\n    where any(s.product_id == orders.product_id for s in s)\n"
    "    let price = prices"
)


def _asof_sql(dialect: str, **query: str) -> tuple[list[str], list[tuple[str, str]]]:
    source = asof_query(
        connector="mysql" if dialect == "mysql" else "postgres", **query
    )
    parsed = parse_source(source, path="asof.pietto")
    assert parsed.ast is not None
    semantic = analyze(parsed.ast)
    assert semantic.diagnostics == () and semantic.script is not None
    lowered = build_ir(semantic.script, semantic.model)
    assert lowered.ir is not None
    emit = emit_postgres_sql if dialect == "postgres" else emit_mysql_sql
    result = emit(lowered.ir)
    return (
        [item.sql for item in result.artifacts if item.name == "q"],
        [(item.code, item.message) for item in result.diagnostics],
    )


@pytest.mark.parametrize(
    ("query", "sql"),
    [
        (
            {"join": f"asof left join price on {KEY} and {TIME}"},
            _ASOF_PG.format(
                t="price",
                kind="LEFT",
                table="prices",
                where=f"{_ASOF_KEY} AND {_ASOF_TIME}",
            ),
        ),
        (
            {"join": f"asof inner join price on {KEY} and {TIME}"},
            _ASOF_PG.format(
                t="price",
                kind="INNER",
                table="prices",
                where=f"{_ASOF_KEY} AND {_ASOF_TIME}",
            ),
        ),
        (
            {
                "join": f"asof left join price on {KEY} and orders.region == "
                f"price.region and {TIME}",
                "let": "let price = prices3",
            },
            _ASOF_PG.format(
                t="price",
                kind="LEFT",
                table="prices3",
                where=f'({_ASOF_KEY} AND ("orders"."region" = "price"."region")) '
                f"AND {_ASOF_TIME}",
            ),
        ),
        (
            {
                "join": "asof inner join price on orders.ordered_at >= price.valid_from",
                "let": "let price = rates",
            },
            _ASOF_PG.format(
                t="price", kind="INNER", table="rates", where=_ASOF_TIME[1:-1]
            ),
        ),
        (
            {"join": f"asof left join price on {KEY} and {TIME}", "let": _ASOF_SEMI},
            _ASOF_PG.format(
                t="price",
                kind="LEFT",
                table="prices",
                where=f"{_ASOF_KEY} AND {_ASOF_TIME}",
            )
            + '\nWHERE EXISTS (SELECT 1 FROM "shop"."prices" AS "_pietto_any_1" '
            'WHERE "_pietto_any_1"."product_id" = "orders"."product_id")',
        ),
    ],
    ids=["left", "inner", "two_keys", "zero_keys", "semi_first"],
)
@pytest.mark.parametrize("dialect", ["postgres", "mysql"])
def test_an_asof_join_renders_as_the_latest_lateral_row(
    query: dict[str, str], sql: str, dialect: str
) -> None:
    """MySQL writes the PostgreSQL lateral row with its own quotes."""

    expected = sql if dialect == "postgres" else sql.replace('"', "`")
    assert _asof_sql(dialect, **query) == ([expected], [])


_ASOF_FULL = "let p2 = prices_id\n    full join p2 on orders.id == p2.id"


@pytest.mark.parametrize(
    "query",
    [
        {
            "join": f"asof left join price on {KEY} and {TIME}",
            "let": f"{_ASOF_FULL}\n    let price = prices",
        },
        {
            "join": f"asof inner join price on {KEY} and {TIME}",
            "let": f"{_ASOF_FULL}\n    let price = prices",
        },
        {
            "join": f"asof left join price on {KEY} and {TIME}",
            "after": f"    {_ASOF_FULL}\n",
        },
    ],
    ids=["full_before", "full_before_inner", "full_after"],
)
def test_mysql_refuses_an_asof_join_in_a_relation_with_a_full_join(
    query: dict[str, str],
) -> None:
    """PostgreSQL writes both JOINs natively; MySQL, which emulates the FULL
    JOIN with UNION ALL, keeps the asof JOIN refused there."""

    [sql], diagnostics = _asof_sql("postgres", **query)
    assert "\nFULL JOIN " in sql and " JOIN LATERAL " in sql and diagnostics == []
    assert _asof_sql("mysql", **query) == (
        [],
        [
            (
                "PIE-B1000",
                "MySQL SQL emission is not implemented for RelationIR: q. MySQL "
                "has no ASOF JOIN in a relation with a FULL JOIN yet; emit with "
                "--dialect postgres",
            )
        ],
    )


# PAIRS.md 5.3 P-S25-2 to 8 of the Phase77 qualification pack, in the order of
# mysql_paired.FORMS: each query's `asof_query` parts and the pack's MySQL SQL,
# its fragment counts (kind, asof JOINs, UNION ALLs, p2 and p3 right-only
# branches, the lateral WHERE).
_S25_LEFT = f"asof left join price on {KEY} and {TIME}"
_S25_INNER = f"asof inner join price on {KEY} and {TIME}"
_S25_BEFORE = f"{_ASOF_FULL}\n    let price = prices"
_S25_AFTER = f"    {_ASOF_FULL}\n"
_S25_P3 = "    let p3 = prices_id\n    full join p3 on orders.id == p3.id\n"
_S25_ORDERS = "`orders`.`product_id` = `price`.`product_id`) AND (`orders`.`ordered_at`"
_S25_PORT_12 = (
    "`__pietto_full`.`__pietto_full_1` = `price`.`product_id`) AND "
    "(`__pietto_full`.`__pietto_full_2`"
)
_S25_PORT_23 = (
    "`__pietto_full`.`__pietto_full_2` = `price`.`product_id`) AND "
    "(`__pietto_full`.`__pietto_full_3`"
)
_S25_FORMS: dict[str, tuple[dict[str, str], tuple[object, ...]]] = {
    "full_before": (
        {"join": _S25_LEFT, "let": _S25_BEFORE},
        ("LEFT", 1, 1, 1, 0, _S25_PORT_12),
    ),
    "full_before_inner": (
        {"join": _S25_INNER, "let": _S25_BEFORE},
        ("INNER", 1, 1, 1, 0, _S25_PORT_12),
    ),
    "full_after": (
        {"join": _S25_LEFT, "after": _S25_AFTER},
        ("LEFT", 2, 1, 1, 0, _S25_ORDERS),
    ),
    "full_after_inner": (
        {"join": _S25_INNER, "after": _S25_AFTER},
        ("INNER", 2, 1, 1, 0, _S25_ORDERS),
    ),
    "between_fulls": (
        {"join": _S25_LEFT, "let": _S25_BEFORE, "after": _S25_P3},
        ("LEFT", 2, 3, 2, 1, _S25_PORT_12),
    ),
    "full_inner_ids": (
        {
            "join": _S25_INNER,
            "let": _S25_BEFORE,
            "select": "select order_id = orders.id, full_id = p2.id, "
            "c = price.amount_cents",
        },
        ("INNER", 1, 1, 1, 0, _S25_PORT_23),
    ),
    "two_fulls_inner": (
        {
            "join": _S25_INNER,
            "let": _S25_BEFORE,
            "after": _S25_P3,
            "select": "select order_id = orders.id, first_full_id = p2.id, "
            "second_full_id = p3.id, c = price.amount_cents",
        },
        ("INNER", 2, 3, 2, 1, _S25_PORT_23),
    ),
}
# Every name of the seven files, the `mysql.table` locator parts included.
_S25_NAMES = (
    "Order Price PriceOn Price3 PriceId PriceTwo PriceNone Rate PriceKeyed id"
    " product_id region ordered_at ordered_on week_start score amount valid_from"
    " valid_to valid_on amount_cents price_key on_key p3_key id_key a_key b_key"
    " rate_key order_price o p orders prices prices_on prices3 prices_id"
    " prices_two prices_none rates prices_keyed shop price_table q price p2 p3"
    " order_id c full_id first_full_id second_full_id"
).split()
_S25_FOLDS = list(dict.fromkeys(name.lower() for name in _S25_NAMES))
# Price and price stay equal ignoring case, as in the forms.
_S25_RENAMES = {
    "short": {
        name: ("N" if name[0].isupper() else "n") + str(_S25_FOLDS.index(name.lower()))
        for name in _S25_NAMES
    },
    "63_bytes": {name: name + "_" * (63 - len(name)) for name in _S25_NAMES},
}
_S25_MAIN = (
    "MySQL SQL emission is not implemented for RelationIR: q. MySQL has no ASOF "
    "JOIN in a relation with a FULL JOIN yet; emit with --dialect postgres"
)


def _s25_form(name: str) -> str:
    return asof_query(connector="mysql", **_S25_FORMS[name][0])


def _s25_emit(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], source: str, *options: str
) -> tuple[int, str]:
    path = tmp_path / "shop.pietto"
    # A carriage return unpairs a file, so Windows must not write one.
    path.write_text(source, encoding="utf-8", newline="\n")
    code = cli.main(["emit-sql", str(path), "--dialect", "mysql", *options])
    return code, capsys.readouterr().out


def _s25_main(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
    source: str,
) -> tuple[int, str]:
    """The JSON output with no file paired, which is main's."""

    with monkeypatch.context() as patch:
        patch.setattr(mysql_paired, "FORMS", ())
        return _s25_emit(tmp_path, capsys, source, "--format", "json")


def test_the_paired_s25_files_are_the_qualification_pack_forms() -> None:
    """Each digest is of the pack's text: the shapes with `mysql.table`, then
    one query `q`, names and empty lines aside."""

    texts = [mysql_paired.file_text(_s25_form(name)) for name in _S25_FORMS]
    assert [hashlib.sha256(text.encode()).hexdigest() for text in texts if text] == [
        form[0] for form in mysql_paired.FORMS
    ]


@pytest.mark.parametrize("rename", ["none", *_S25_RENAMES])
@pytest.mark.parametrize("name", list(_S25_FORMS))
def test_mysql_emits_an_asof_join_beside_a_full_join_in_a_paired_file(
    name: str, rename: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """The pack's SQL with only the file's names changed; empty lines and the
    final newline do not count."""

    source, expected = _s25_form(name), _S25_FORMS[name][1]
    names = _S25_RENAMES.get(rename, {})
    if rename == "short":
        source = source.replace("\n\n", "\n\n\n")
    elif rename != "none":
        source = "\n".join(line for line in source.split("\n") if line)
    source = re.sub(
        r"[A-Za-z_]\w*", lambda match: names.get(match[0], match[0]), source
    )
    code, output = _s25_emit(tmp_path, capsys, source, "--format", "json")
    document = json.loads(output)
    assert (code, document["diagnostics"]) == (0, [])
    assert [item["name"] for item in document["artifacts"]] == [
        names.get(label, label) for label in ("price_table", "q")
    ]
    back = {new: old for old, new in names.items()}
    sql = re.sub(
        r"`([^`]*)`",
        lambda match: f"`{back.get(match[1], match[1])}`",
        document["artifacts"][1]["sql"],
    )
    kind, asof, unions, p2, p3, where = expected
    counts = {
        "LATERAL": asof,
        f"{kind} JOIN LATERAL (SELECT * FROM `shop`.`prices` AS `price` WHERE "
        f"({where} >= `price`.`valid_from`) ORDER BY `price`.`valid_from` DESC "
        "LIMIT 1) AS `price` ON TRUE": asof,
        "UNION ALL": unions,
        "RIGHT JOIN `shop`.`prices_id` AS `p2` ON `orders`.`id` = `p2`.`id`\n"
        "WHERE `orders`.`id` IS NULL\n) AS `__pietto_full`": p2,
        "RIGHT JOIN `shop`.`prices_id` AS `p3` ON "
        "`__pietto_full`.`__pietto_full_0` = `p3`.`id`\n"
        "WHERE `__pietto_full`.`__pietto_full_0` IS NULL\n) AS `__pietto_full`": p3,
    }
    assert {fragment: sql.count(fragment) for fragment in counts} == counts


def test_mysql_text_output_emits_a_paired_s25_file(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    code, output = _s25_emit(tmp_path, capsys, _s25_form("between_fulls"))
    assert code == 0
    assert output.count("UNION ALL") == 3 and output.count("LEFT JOIN LATERAL") == 2


_S25_TABLE = '"shop.prices_id"'
_S25_UNPAIRED: dict[str, Callable[[str], str]] = {
    "one_part_tables": lambda text: text.replace('"shop.', '"'),
    "another_schema": lambda text: text.replace(_S25_TABLE, '"db.prices_id"'),
    "schema_equal_ignoring_case": lambda text: text.replace(
        _S25_TABLE, '"Shop.prices_id"'
    ),
    # The source prices_id and its table share a name in the forms.
    "table_renamed_alone": lambda text: text.replace(_S25_TABLE, '"shop.ids"'),
    "schema_with_a_space": lambda text: text.replace('"shop.', '"sh op.'),
    "non_ascii_schema": lambda text: text.replace('"shop.', '"sh\u00f6p.'),
    # The Kelvin sign folds to an ASCII k without being one.
    "kelvin_sign_schema": lambda text: text.replace('"shop.', '"\u212a.'),
    "schema_of_64_bytes": lambda text: text.replace('"shop.', f'"{"s" * 64}.'),
    "name_of_64_bytes": lambda text: re.sub(r"\bp3\b", "p" * 64, text),
    "pietto_name": lambda text: re.sub(r"\bp3\b", "__PIETTO_p3", text),
    # A column of prices equal to valid_from ignoring case, which the lateral
    # SELECT * reads beside it.
    "columns_equal_ignoring_case": lambda text: re.sub(
        r"\bvalid_to\b", "Valid_from", text
    ),
    "two_spaces": lambda text: text.replace(", c = ", ",  c = "),
    "comment": lambda text: text.replace("\nquery q:", "\n# q\nquery q:"),
    "where": lambda text: text.replace(
        "    select order_id", "    where orders.id > 0\n    select order_id"
    ),
    "limit": lambda text: text + "    limit 5\n",
    "later_query": lambda text: (
        text + "\nquery r:\n    from q\n    select n = q.order_id\n"
    ),
    "blank_line_of_spaces": lambda text: text.replace(
        "\n\nquery q:", "\n    \nquery q:"
    ),
    "trailing_space": lambda text: text.replace("query q:\n", "query q: \n"),
    "trailing_tab": lambda text: text.replace("query q:\n", "query q:\t\n"),
    "crlf": lambda text: text.replace("\n", "\r\n"),
    "bom": lambda text: "\ufeff" + text,
    "locator_part_with_a_space": lambda text: text.replace(
        _S25_TABLE, '"shop. prices_id"'
    ),
    # P-S25-9, the FULL ON that reads the asof row, until the owner keeps it.
    "full_on_asof": lambda _: asof_query(
        connector="mysql",
        join=_S25_LEFT,
        after="    let p2 = prices_id\n    full join p2 on price.product_id == p2.id\n",
        select="select order_id = orders.id, c = price.amount_cents, pid = p2.id",
    ),
}


@pytest.mark.parametrize("change", _S25_UNPAIRED.values(), ids=list(_S25_UNPAIRED))
def test_mysql_keeps_main_output_for_a_file_that_is_not_a_paired_form(
    change: Callable[[str], str],
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Anything but a name changed, or a name that is not one, keeps the whole
    output main gives."""

    source = change(_s25_form("between_fulls"))
    main = _s25_main(tmp_path, monkeypatch, capsys, source)
    assert _S25_MAIN in [item["message"] for item in json.loads(main[1])["diagnostics"]]
    assert _s25_emit(tmp_path, capsys, source, "--format", "json") == main


def test_a_paired_s25_file_whose_emission_differs_keeps_main_output(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    """Another SQL, or a refusal only the paired emission meets, reports main's
    whole output (rule two)."""

    python_route(monkeypatch)
    source = _s25_form("full_before")
    main = _s25_main(tmp_path, monkeypatch, capsys, source)
    assert [item["message"] for item in json.loads(main[1])["diagnostics"]] == [
        _S25_MAIN
    ]
    with monkeypatch.context() as patch:
        patch.setattr(
            mysql_paired,
            "FORMS",
            tuple((form[0], form[0]) for form in mysql_paired.FORMS),
        )
        assert _s25_emit(tmp_path, capsys, source, "--format", "json") == main

    def refused(script_ir: ScriptIR) -> SqlResult:
        result = emit_mysql_sql(script_ir)
        later = Diagnostic(
            "PIE-B1000", Severity.ERROR, "later", SourceLocation("q.pietto", 1, 1)
        )
        return replace(result, diagnostics=(*result.diagnostics, later))

    monkeypatch.setattr(mysql_paired, "emit_mysql_sql", refused)
    assert _s25_emit(tmp_path, capsys, source, "--format", "json") == main


def test_a_nul_cannot_spell_a_replaced_s25_name() -> None:
    """A later `Order` written as the placeholder of the first would give the
    form's text; the parser refuses a NUL too, but pairing does not rely on it."""

    source = _s25_form("full_before")
    at = source.index("Order", source.index("Order") + 1)
    forged = source[:at] + "\x000.0\x00" + source[at + len("Order") :]
    assert mysql_paired.file_text(source) is not None
    assert mysql_paired.file_text(forged) is None


# The two-level route: `per_order` counts the items of each order, grouped by
# the declared key of orders, and `per_customer` sums its rows, one per order.
_TWO_LEVEL = """shape Order:
    id: Int
    customer_id: Int
    amount: Int
    pk = unique(id)

shape Item:
    id: Int
    order_id: Int
    qty: Int

source orders: Order = {connector}.table("orders")

source items: Item = {connector}.table("items")

query per_order:
    from orders
    let it = items
    left join it on orders.id == it.order_id
    group by:
        orders.id
        orders.customer_id
        orders.amount
    select:
        id = orders.id
        customer_id = orders.customer_id
        amount = orders.amount
        lines = count(it.id)

query per_customer:
    from per_order
    group by customer_id
    select:
        customer_id
        revenue = sum(amount)
        lines = sum(lines)
"""
_PER_ORDER = (
    "SELECT\n"
    '    "orders"."id" AS "id",\n'
    '    "orders"."customer_id" AS "customer_id",\n'
    '    "orders"."amount" AS "amount",\n'
    '    COUNT("it"."id") AS "lines"\n'
    'FROM "orders" AS "orders"\n'
    'LEFT JOIN "items" AS "it" ON "orders"."id" = "it"."order_id"\n'
    "GROUP BY\n"
    '    "orders"."id",\n'
    '    "orders"."customer_id",\n'
    '    "orders"."amount"'
)
_PER_CUSTOMER = {
    "postgres": (
        'SELECT\n    "customer_id" AS "customer_id",\n'
        '    CAST(SUM(CAST("amount" AS pg_catalog.int8)) AS pg_catalog.int8) '
        'AS "revenue",\n'
        '    CAST(SUM(CAST("lines" AS pg_catalog.int8)) AS pg_catalog.int8) '
        'AS "lines"\n'
    ),
    "mysql": (
        'SELECT\n    "customer_id" AS "customer_id",\n'
        '    SUM("amount") AS "revenue",\n    SUM("lines") AS "lines"\n'
    ),
}


@pytest.mark.parametrize("dialect", ("postgres", "mysql"))
def test_the_two_level_route_counts_per_key_then_sums_per_group(dialect: str) -> None:
    """The first query reads each order once per item and groups by its key,
    so its count is admitted; the second reads one row per order and sums
    them in a CTE over the first. Without the key the count is PIE-S2381."""

    source = _TWO_LEVEL.format(connector=dialect)
    emit = emit_postgres_sql if dialect == "postgres" else emit_mysql_sql

    def emitted(text: str) -> tuple[dict[str, str], list[str]]:
        parsed = parse_source(text, path="two_level.pietto")
        assert parsed.ast is not None
        semantic = analyze(parsed.ast)
        if semantic.diagnostics:
            return {}, [item.code for item in semantic.diagnostics]
        assert semantic.script is not None
        lowered = build_ir(semantic.script, semantic.model)
        assert lowered.ir is not None
        result = emit(lowered.ir)
        return (
            {item.name: item.sql for item in result.artifacts},
            [item.code for item in result.diagnostics],
        )

    def quote(text: str) -> str:
        return text if dialect == "postgres" else text.replace('"', "`")

    per_order = quote(_PER_ORDER)
    per_customer = quote(
        f'WITH "per_order" AS (\n{_PER_ORDER}\n)\n'
        + _PER_CUSTOMER[dialect]
        + 'FROM "per_order"\nGROUP BY\n    "customer_id"'
    )
    assert emitted(source) == (
        {"per_order": per_order, "per_customer": per_customer},
        [],
    )
    assert emitted(source.replace("    pk = unique(id)\n", "")) == ({}, ["PIE-S2381"])
