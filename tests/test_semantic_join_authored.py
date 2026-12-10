from __future__ import annotations

from pathlib import Path
from typing import Any, cast

import pytest
import tempfile

from _pietto_semantic_check import check
from pietto.parser_api import parse_source

from _pietto_cli_public import emit_sql
from _pietto_project_check import _check
from _pietto_semantic_join_facts import located
from _pietto_semantic_joins import JOIN_PREFIX
from dataclasses import dataclass, replace
from pietto._project import check as project_check
from pietto._project.model import (
    ProjectRelationRowSchemaStatus,
    ProjectRowFieldNullability,
    build_empty_project_semantic_result,
)
from pietto._project.project_completed_semantics import (
    build_project_completed_semantic_result,
)
from pietto._project.project_ir import ProjectIRSnapshotScope
from pietto._project.project_ir_composition import build_project_ir_project_plan
from pietto._project.project_ir_construction import (
    ProjectIRAllocationState,
    build_project_ir_single_relation_fragment,
)
from _pietto_ir_pipeline import build_project_ir_pipeline
from pietto.ast_nodes import AuthoredJoinKind, QueryDef, Script
from pietto.ast_nodes import SourceDef
from pietto.semantic import (
    CheckMode,
    EffectiveNullability,
    ResolvedType,
    RowField,
    RowSchema,
    SemanticModel,
    TypeKind,
)
from pietto.semantic.model import (
    JoinFieldRef,
    JoinInfo,
    JoinInputInfo,
    RelationJoinsInfo,
)

_MODES = ("loose", "checked", "strict")

_COMPLETES = "only when an EXPLICIT_MODULES project (schema version 2) completes"


def _graded(diagnostics: object) -> list[tuple[str, str, str, int, int]]:
    return [
        (
            item.code,
            item.severity,
            item.message,
            item.location.line,
            item.location.column,
        )
        for item in cast(tuple[Any, ...], diagnostics)
    ]


@pytest.mark.parametrize("kind", ("mark", "single"))
def test_unsupported_join_kinds_fail_closed(kind: str) -> None:
    source = (
        "query result:\n    from orders\n    let customer = customers\n"
        f"    {kind} join customer on True\n    select:\n        id\n"
    )
    result = parse_source(source, path=f"{kind}.pietto")
    assert result.ast is None and result.diagnostics
    # Only the JOIN kind differs from a program that parses.
    assert parse_source(source.replace(f"{kind} join", "inner join")).diagnostics == ()


def _source() -> str:
    return """shape ARow:
    id: Int
    b_id: Int
    c_id: Int
shape BRow:
    id: Int
    c_id: Int
    b_key = unique(id)
shape CRow:
    id: Int
    c_key = unique(id)
shape DRow:
    id: Int
source a_rows: ARow = postgres.table("a")
source b_rows: BRow = postgres.table("b")
source c_rows: CRow = postgres.table("c")
source d_rows: DRow = postgres.table("d")
relationship ab(a: ARow, b: BRow):
    a.b_id == b.id
relationship bc(b: BRow, c: CRow):
    b.c_id == c.id
relationship ac(a: ARow, c: CRow):
    a.c_id == c.id
query explicit_one:
    from a_rows
    let b = b_rows
    inner join b on ab(a_rows, b)
    select:
        id
query explicit_multi:
    from a_rows
    let b = b_rows
    left join b on ab(a_rows, b)
    let c = c_rows
    left join c on bc(b, c)
    select:
        id
query branching:
    from a_rows
    let b = b_rows
    inner join b on ab(a_rows, b)
    let c = c_rows
    left join c on ac(a_rows, c)
    select:
        id
query repeated_inputs:
    from a_rows
    let first_b = b_rows
    inner join first_b on ab(a_rows, first_b)
    let second_b = b_rows
    inner join second_b on ab(a_rows, second_b)
    select:
        id
query joined_target:
    from a_rows
    let joined = explicit_one
    inner join joined on True
    select:
        id
query downstream:
    from explicit_one
    select:
        id
query unrelated:
    from d_rows
    select:
        id
"""


def test_join_bearing_semantics_and_project_ir_are_deferred_without_global_failure(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """Named JOIN inputs, branching, repeated and multi-JOIN conditions, a JOIN
    over a JOIN relation and the relations downstream of one check beside the
    unrelated relation: only the bare `id` that several JOIN inputs have is
    refused, at each such SELECT."""

    def ambiguous(line: int, *names: str) -> tuple[str, str, int, int]:
        written = ", ".join(names[:-1]) + " or " + names[-1]
        return ("PIE-S2335", f"Ambiguous field: id; write {written}", line, 9)

    assert [
        (code, message, line, column)
        for code, _path, line, column, message in _check(
            tmp_path, capsys, {"main.pietto": _source()}
        )
    ] == [
        ambiguous(29, "a_rows.id", "b.id"),
        ambiguous(37, "a_rows.id", "b.id", "c.id"),
        ambiguous(45, "a_rows.id", "b.id", "c.id"),
        ambiguous(53, "a_rows.id", "first_b.id", "second_b.id"),
    ]


def test_single_file_set_refusals_keep_both_operations_and_downstream_inputs() -> None:
    semantic = check(
        "shape Order:\n    id: Int\n"
        "shape Customer:\n    id: Int\n"
        'source orders: Order = postgres.table("orders")\n'
        'source customers: Customer = postgres.table("customers")\n'
        "\nquery both:\n    union all:\n        from orders\n        from orders\n"
        "query r:\n    from both\n    select:\n        id\n"
    )
    completes = "only when an EXPLICIT_MODULES project (schema version 2) completes"
    assert [
        (item.code, item.message, item.location.line, item.location.column)
        for item in semantic.diagnostics
    ] == [
        ("PIE-S2334", f"Set operations are available {completes} them.", 9, 5),
        (
            "PIE-S2334",
            f"Set-operation inputs are available {completes} them: both",
            13,
            5,
        ),
    ]


def test_single_file_let_of_a_set_operation_is_refused_as_its_join_is() -> None:
    """`let b = both` names the set operation as the JOIN of `b` reads it:
    the JOIN reports what JOIN both reports, not a misplaced row-value let."""

    semantic = check(
        "shape Order:\n    id: Int\n"
        'source orders: Order = postgres.table("orders")\n'
        "query both:\n    union all:\n        from orders\n        from orders\n"
        "query r:\n    from orders\n    let b = both\n"
        "    inner join b on orders.id == b.id\n    select:\n        x = orders.id\n"
    )
    completes = "only when an EXPLICIT_MODULES project (schema version 2) completes"
    assert [
        (item.code, item.message, item.location.line, item.location.column)
        for item in semantic.diagnostics
    ] == [
        ("PIE-S2334", f"Set operations are available {completes} them.", 5, 5),
        (
            "PIE-S2334",
            f"Set-operation inputs are available {completes} them: both",
            11,
            5,
        ),
    ]


TYPED = (
    "shape Order:\n    id: Int\n"
    "shape Customer:\n    id: Int\n    name: Text\n"
    'source orders: Order = postgres.table("orders")\n'
    'source customers: Customer = postgres.table("customers")\n'
)

JOINED = (
    TYPED + "query joined:\n    from orders\n    let customer = customers\n"
    "    inner join customer on True\n"
)

FIELDS = {
    "select_known": "    select:\n        n = customer.name\n",
    "where_known_bare_id": '    where customer.name == "x"\n    select:\n        id\n',
    "group_known": "    group by:\n        customer.name\n    select:\n        n = count()\n",
    "let_known_bare_id": "    let nm = customer.name\n    select:\n        id\n",
    "order_known_bare_id": "    select:\n        id\n    order by:\n        customer.name\n",
    "window_known_bare_id": (
        "    select:\n        id\n        r = row_number() window(\n"
        "            partition by customer.name\n            order by id)\n"
    ),
    "both_missing": "    select:\n        a = customer.nope\n        b = orders.nope\n",
    "bare_unique": "    select:\n        name\n",
}

FIELD_EXPECTED = {
    "select_known": [],
    "where_known_bare_id": [
        (
            "PIE-S2335",
            "error",
            "Ambiguous field: id; write orders.id or customer.id",
            14,
            9,
            14,
            11,
        )
    ],
    "group_known": [],
    "let_known_bare_id": [
        (
            "PIE-S2335",
            "error",
            "Ambiguous field: id; write orders.id or customer.id",
            14,
            9,
            14,
            11,
        )
    ],
    "order_known_bare_id": [
        (
            "PIE-S2335",
            "error",
            "Ambiguous field: id; write orders.id or customer.id",
            13,
            9,
            13,
            11,
        )
    ],
    "window_known_bare_id": [
        (
            "PIE-S2335",
            "error",
            "Ambiguous field: id; write orders.id or customer.id",
            13,
            9,
            13,
            11,
        ),
        (
            "PIE-S2335",
            "error",
            "Ambiguous field: id; write orders.id or customer.id",
            16,
            22,
            16,
            24,
        ),
    ],
    "both_missing": [
        ("PIE-S2102", "error", "Unknown field: customer.nope", 13, 13, 13, 26),
        ("PIE-S2102", "error", "Unknown field: orders.nope", 14, 13, 14, 24),
    ],
    "bare_unique": [],
}


def _diagnostics(
    source: str,
) -> list[tuple[str, str, str, int, int, int | None, int | None]]:
    result = check(source, "join-cases.pietto")
    assert all(item.location.path == "join-cases.pietto" for item in result.diagnostics)
    return [
        (
            item.code,
            item.severity,
            item.message,
            item.location.line,
            item.location.column,
            item.location.end_line,
            item.location.end_column,
        )
        for item in result.diagnostics
    ]


@pytest.mark.parametrize("case", tuple(FIELDS))
def test_single_file_join_field_positions_keep_complete_diagnostics(case: str) -> None:
    assert _diagnostics(JOINED + FIELDS[case]) == FIELD_EXPECTED[case]


def test_single_file_join_without_shapes_reports_every_unknown_input() -> None:
    source = (
        'source orders = postgres.table("orders")\n'
        'source customers = postgres.table("customers")\n'
        "query joined:\n    from orders\n    let customer = customers\n"
        "    inner join customer on True\n    select:\n        id\n"
        "        n = customer.name\n"
    )
    assert _diagnostics(source) == [
        (
            "PIE-S2303",
            "warning",
            "Source orders has no bound shape; row schema is unknown",
            1,
            1,
            1,
            41,
        ),
        (
            "PIE-S2303",
            "warning",
            "Source customers has no bound shape; row schema is unknown",
            2,
            1,
            2,
            47,
        ),
        (
            "PIE-S2334",
            "error",
            "A JOIN over orders, whose fields are not known, is not available in single files yet; give source orders a shape.",
            6,
            5,
            6,
            32,
        ),
        (
            "PIE-S2334",
            "error",
            "A JOIN over customers, whose fields are not known, is not available in single files yet; give source customers a shape.",
            6,
            5,
            6,
            32,
        ),
    ]


TARGETS = (
    "shape ARow:\n    id: Int\n    b_id: Int\n"
    "shape BRow:\n    id: Int\n    c_id: Int\n"
    "shape CRow:\n    id: Int\n"
    'source a_rows: ARow = postgres.table("a")\n'
    'source b_rows: BRow = postgres.table("b")\n'
    'source c_rows: CRow = postgres.table("c")\n'
    "relationship ab(a: ARow, b: BRow):\n    a.b_id == b.id\n"
    "relationship bc(b: BRow, c: CRow):\n    b.c_id == c.id\n"
    "query joined:\n    from a_rows\n"
)

INPUTS = {
    "direct": "    let b = b_rows\n    inner join b on ab(a_rows, b)\n",
    "left_chain": (
        "    let b = b_rows\n    left join b on ab(a_rows, b)\n"
        "    let c = c_rows\n    left join c on bc(b, c)\n"
    ),
    "inner_chain": (
        "    let b = b_rows\n    inner join b on ab(a_rows, b)\n"
        "    let c = c_rows\n    inner join c on bc(b, c)\n"
    ),
    "unknown_input": "    let b = b_rows\n    inner join b on nowhere.b_id == b.id\n",
    # An `any` input (a SEMI JOIN before S6) is readable only inside its `any`.
    "hidden_semi": (
        "    let b = b_rows\n    where any(ab(a_rows, b) for b in b)\n"
        "    let c = c_rows\n    inner join c on bc(b, c)\n"
    ),
    # A later input cannot satisfy an earlier ON.
    "future_input": (
        "    let c = c_rows\n    inner join c on bc(b, c)\n"
        "    let b = b_rows\n    inner join b on ab(a_rows, b)\n"
    ),
    "duplicate_input": (
        "    let b = b_rows\n    inner join b on ab(a_rows, b)\n"
        "    let b = b_rows\n    inner join b on ab(a_rows, b)\n"
        "    let c = c_rows\n    inner join c on bc(b, c)\n"
    ),
    "missing_target": "    inner join nowhere on True\n",
}
INPUT_EXPECTED = {
    "direct": [],
    "left_chain": [],
    "inner_chain": [],
    "unknown_input": [
        (
            "PIE-S2335",
            "error",
            "JOIN ON reference is unknown: nowhere.b_id",
            19,
            21,
            19,
            33,
        )
    ],
    # The refused row argument is the only error: the call of the declared bc
    # is not an unknown function, b is no scalar read and c is this JOIN's input.
    "hidden_semi": [
        (
            "PIE-S2604",
            "error",
            "Unavailable row argument for relationship bc parameter b",
            21,
            24,
            21,
            25,
        )
    ],
    "future_input": [
        (
            "PIE-S2604",
            "error",
            "Unavailable row argument for relationship bc parameter b",
            19,
            24,
            19,
            25,
        )
    ],
    "duplicate_input": [
        ("PIE-S2604", "error", "Duplicate query local name: b", 20, 5, 20, 19),
        ("PIE-S2604", "error", "Ambiguous JOIN input: b", 21, 5, 21, 34),
    ],
}


@pytest.mark.parametrize("case", tuple(INPUTS))
def test_single_file_join_inputs_keep_complete_diagnostics(case: str) -> None:
    source = TARGETS + INPUTS[case] + "    select:\n        n = a_rows.id\n"
    if case == "missing_target":
        # At the JOIN clause, the one line that names nowhere.
        (line,) = (
            number
            for number, text in enumerate(source.split("\n"), 1)
            if "nowhere" in text
        )
        clause = source.split("\n")[line - 1]
        expected = [
            (
                "PIE-S2301",
                "error",
                "Unknown relation: nowhere",
                line,
                5,
                line,
                len(clause) + 1,
            )
        ]
    else:
        expected = INPUT_EXPECTED[case]
    assert _diagnostics(source) == expected


KIND_INPUTS = {
    "right": (
        "    let customer = customers\n    right join customer on True\n",
        "customer.name",
    ),
    "full": (
        "    let customer = customers\n    full join customer on True\n",
        "customer.name",
    ),
    "cross": (
        "    let customer = customers\n    cross join customer\n",
        "customer.name",
    ),
    # `[not] any` (a SEMI/ANTI JOIN before S6) binds its input only inside it.
    "semi": (
        "    let customer = customers\n    where any(True for customer in customer)\n",
        "customer.name",
    ),
    "anti": (
        "    let customer = customers\n"
        "    where not any(True for customer in customer)\n",
        "customer.name",
    ),
    "same_as_from": (
        "    let orders = customers\n    inner join orders on True\n",
        "orders.nope",
    ),
    "duplicate_name": (
        "    let customer = customers\n    inner join customer on True\n"
        "    let customer = customers\n    left join customer on True\n",
        "customer.name",
    ),
}

KIND_EXPECTED = {
    "right": [],
    # PostgreSQL's FULL JOIN takes only Int field equalities in `on`.
    "full": [
        (
            "PIE-S2385",
            "warning",
            "Single-file SQL emission is unavailable because this FULL JOIN "
            "condition is not an equality between Int fields of its two sides; "
            "this warning does not change check's exit status, but emit-sql will "
            "refuse this relation.",
            11,
            27,
            11,
            31,
        )
    ],
    "cross": [],
    "semi": [("PIE-S2102", "error", "Unknown field: customer.name", 13, 13, 13, 26)],
    "anti": [("PIE-S2102", "error", "Unknown field: customer.name", 13, 13, 13, 26)],
    "same_as_from": [
        ("PIE-S2604", "error", "Ambiguous JOIN input: orders", 11, 5, 11, 30)
    ],
    "duplicate_name": [
        ("PIE-S2604", "error", "Duplicate query local name: customer", 12, 5, 12, 29),
        ("PIE-S2604", "error", "Ambiguous JOIN input: customer", 13, 5, 13, 31),
    ],
}


@pytest.mark.parametrize("case", tuple(KIND_INPUTS))
def test_join_binding_visibility_keeps_every_kind_and_name_collision(case: str) -> None:
    joins, field = KIND_INPUTS[case]
    source = (
        TYPED
        + "query joined:\n    from orders\n"
        + joins
        + f"    select:\n        n = {field}\n"
    )
    assert _diagnostics(source) == KIND_EXPECTED[case]


@pytest.mark.parametrize("kind", ("mark", "single"))
def test_unsupported_join_kinds_fail_closed_and_join_local_on_is_admitted(
    kind: str,
) -> None:
    source = (
        "query result:\n"
        "    from orders\n"
        "    let customer = customers\n"
        f"    {kind} join customer on orders.id == customer.id\n"
        "    select:\n"
        "        orders.id\n"
    )
    result = parse_source(source, path=f"{kind}.pietto")
    assert result.ast is None and result.diagnostics
    admitted = JOIN_PREFIX + source.replace(f"{kind} join", "inner join")
    assert parse_source(admitted, path="join-on.pietto").diagnostics == ()
    assert check(admitted, "join-on.pietto").diagnostics == ()


@pytest.mark.parametrize(
    ("body", "expected"),
    (
        (
            "query q:\n    from orders\n    let customer = customers\n"
            "    right join customer on orders.id == customer.id\n"
            "    select:\n        x = orders.id\n",
            [],
        ),
        (
            "query q:\n    from orders\n    let customer = customers\n"
            "    cross join customer\n    select:\n        x = orders.id\n",
            [],
        ),
        (
            "query both:\n    union all:\n        from orders\n        from orders\n"
            "query r:\n    from both\n    select:\n        id\n",
            [
                (f"Set operations are available {_COMPLETES} them.", 9, 5),
                (f"Set-operation inputs are available {_COMPLETES} them: both", 13, 5),
            ],
        ),
    ),
)
def test_single_file_joins_are_admitted_and_set_refusals_remain(
    body: str,
    expected: list[tuple[str, int, int]],
) -> None:
    semantic = check(
        "shape Order:\n"
        "    id: Int\n"
        "shape Customer:\n"
        "    id: Int\n"
        'source orders: Order = postgres.table("orders")\n'
        'source customers: Customer = postgres.table("customers")\n'
        "\n" + body
    )
    assert [
        (item.message, item.location.line, item.location.column)
        for item in semantic.diagnostics
        if item.code == "PIE-S2334"
    ] == expected


@pytest.mark.parametrize("mode", _MODES)
@pytest.mark.parametrize(
    "tail",
    (
        "    select:\n        n = customer.name\n",
        '    where customer.name == "x"\n    select:\n        orders.id\n',
        "    group by:\n        customer.name\n    select:\n        n = count()\n",
        "    let nm = customer.name\n    select:\n        n = nm\n",
        "    select:\n        orders.id\n    order by:\n        customer.name\n",
        "    select:\n        name\n",
    ),
)
def test_single_file_join_binding_fields_resolve_in_each_clause(
    mode: str, tail: str
) -> None:
    source = (
        JOIN_PREFIX + "query q:\n    from orders\n    let customer = customers\n"
        "    inner join customer on order_customer(orders, customer)\n" + tail
    )
    assert check(source, "main.pietto", "--check-mode", mode).diagnostics == ()
    # Each clause reads the field of the JOIN target.
    assert '"customer"."name"' in _sql(source, "--check-mode", mode)


_COMPLETED = "only when an EXPLICIT_MODULES project (schema version 2) completes"


_SELECT_ID = "    select:\n        x = orders.id\n"


_SHAPELESS = (
    "A JOIN over {}, whose fields are not known, is not available in single "
    "files yet; give source events a shape."
)


def _joined_query(body: str) -> str:
    return JOIN_PREFIX + "query q:\n" + body


_UNBOUND = "Source events has no bound shape; row schema is unknown"


def _located(source: str) -> list[tuple[str, str, int, int]]:
    return located(check(source).diagnostics)


def _sql(source: str, *options: str) -> str:
    """The PostgreSQL that `emit-sql` writes for `source`."""

    with tempfile.TemporaryDirectory() as directory:
        result = emit_sql(Path(directory), source, "postgres", *options)
    assert (result.code, result.err) == (0, b""), result
    return result.text


def _joins(sql: str) -> list[str]:
    """Each JOIN line of `sql` up to its ON."""

    return [
        line.split(" ON ")[0].rstrip(";")
        for line in sql.splitlines()
        if " JOIN " in line
    ]


_MIXED_AGGREGATE_ORDER = (
    "    from orders\n    let r = regions\n    cross join r\n"
    "    select:\n        k = orders.id\n        n = count()\n"
    "    order by:\n        k\n"
)


@pytest.mark.parametrize(
    ("body", "expected"),
    (
        pytest.param(
            "    from orders\n    right join nowhere on orders.id == nowhere.id\n"
            + _SELECT_ID,
            [("PIE-S2301", "Unknown relation: nowhere", 20, 5)],
            id="unknown_target",
        ),
        pytest.param(
            "    from orders\n    inner join both on True\n"
            + _SELECT_ID
            + "query both:\n    union all:\n        from orders\n        from orders\n",
            [
                (
                    "PIE-S2334",
                    f"Set-operation inputs are available {_COMPLETED} them: both",
                    20,
                    5,
                ),
                (
                    "PIE-S2334",
                    f"Set operations are available {_COMPLETED} them.",
                    24,
                    5,
                ),
            ],
            id="set_operation_target",
        ),
        pytest.param(
            "    from orders\n    cross join orders\n" + _SELECT_ID,
            [
                (
                    "PIE-S2335",
                    "JOIN binding cannot have the FROM input's name: orders",
                    20,
                    16,
                )
            ],
            id="binding_named_like_from",
        ),
        pytest.param(
            "    from orders\n    let r = regions\n    cross join r on r.id == orders.id\n"
            + _SELECT_ID,
            [("PIE-S2336", "CROSS JOIN cannot have ON or VIA.", 21, 5)],
            id="cross_with_on",
        ),
        pytest.param(
            "    from orders\n    let r = regions\n    cross join r\n"
            "    select:\n        n = row_number() window(order by orders.id)\n",
            [],
            id="window_call",
        ),
        pytest.param(
            "    from orders\n    let r = regions\n    cross join r\n"
            "    let w = window(order by orders.id)\n" + _SELECT_ID,
            [],
            id="named_window",
        ),
        pytest.param(
            "    from orders\n    let r = regions\n    cross join r\n"
            "    select:\n        n = count()\n    order by:\n        orders.id\n",
            [
                (
                    "PIE-S2334",
                    "ORDER BY is not available after an ungrouped aggregate over JOIN rows: "
                    "the result has one row; remove `order by`.",
                    24,
                    5,
                )
            ],
            id="aggregate_order_by",
        ),
        # A projection beside the aggregate is the mixed projection (PIE-S2312,
        # reported by the projection check), not a one-row result whose ORDER BY
        # the structure refuses.
        pytest.param(
            _MIXED_AGGREGATE_ORDER,
            [
                (
                    "PIE-S2312",
                    "Aggregate projections cannot be mixed with non-aggregate "
                    "projections without GROUP BY",
                    24,
                    13,
                ),
                (
                    "PIE-S2380",
                    "ORDER BY key reads an input field outside an aggregate in a query "
                    "with aggregates and no GROUP BY, which SQL targets reject",
                    26,
                    9,
                ),
            ],
            id="mixed_aggregate_order_by",
        ),
        pytest.param(
            "    from tracked\n    let e = events\n    cross join e\n"
            "    select:\n        x = 1\n"
            "table tracked:\n    from events\n    select:\n        id\n"
            'source events = postgres.table("events")\n',
            [
                ("PIE-S2334", _SHAPELESS.format("tracked"), 21, 5),
                ("PIE-S2334", _SHAPELESS.format("events"), 21, 5),
                ("PIE-S2303", _UNBOUND, 28, 1),
            ],
            id="inputs_without_a_shape",
        ),
        pytest.param(
            "    from events\n    let again = events\n    cross join again\n"
            '    select:\n        x = 1\nsource events = postgres.table("events")\n',
            # One for the FROM input and one for the target, as for two sources.
            [
                ("PIE-S2334", _SHAPELESS.format("events"), 21, 5),
                ("PIE-S2334", _SHAPELESS.format("events"), 21, 5),
                ("PIE-S2303", _UNBOUND, 24, 1),
            ],
            id="self_join_without_a_shape",
        ),
        pytest.param(
            "    from orders\n    cross join nowhere on orders.id == 1\n" + _SELECT_ID,
            [
                ("PIE-S2301", "Unknown relation: nowhere", 20, 5),
                ("PIE-S2336", "CROSS JOIN cannot have ON or VIA.", 20, 5),
            ],
            id="written_parts_beside_an_unknown_target",
        ),
    ),
)
def test_single_file_join_structure_refuses_each_written_part(
    body: str,
    expected: list[tuple[str, str, int, int]],
) -> None:
    source = _joined_query(body)
    assert _located(source) == expected
    if not expected:
        assert _joins(_sql(source))


def test_single_file_join_structure_resolves_each_input_and_mode() -> None:
    source = _joined_query(
        "    from orders\n"
        "    let c = customers\n"
        "    inner join c on order_customer(orders, c)\n"
        "    let r = regions\n"
        "    left join r on customer_region(c, r)\n"
        "    let s = customers\n"
        '    where any(order_customer(orders, s) and s.name != "" for s in s)\n'
        "    let r2 = regions\n"
        "    right join r2 on r2.id == c.region_id\n"
        "    let r3 = regions\n"
        "    cross join r3\n" + _SELECT_ID
    )
    assert _located(source) == []
    # The `any` before the RIGHT JOIN is its hidden SEMI JOIN, an EXISTS in its ON.
    sql = _sql(source)
    assert _joins(sql) == [
        'INNER JOIN "shop"."customers" AS "c"',
        'LEFT JOIN "shop"."regions" AS "r"',
        'RIGHT JOIN "shop"."regions" AS "r2"',
        'CROSS JOIN "shop"."regions" AS "r3"',
    ]
    assert 'AND (EXISTS (SELECT 1 FROM "shop"."customers" AS "_pietto_any_1"' in sql


@pytest.mark.parametrize(
    ("later", "joined", "hidden"),
    (
        pytest.param(
            "    cross join c\n",
            'CROSS JOIN "shop"."customers" AS "c"',
            "_pietto_any_1",
            id="binder_name",
        ),
        pytest.param(
            "    let _pietto_any_1 = regions\n    cross join _pietto_any_1\n",
            'CROSS JOIN "shop"."regions" AS "_pietto_any_1"',
            "_pietto_any_2",
            id="generated_name",
        ),
    ),
)
def test_single_file_hidden_existence_binding_takes_no_authored_binding_name(
    later: str, joined: str, hidden: str
) -> None:
    """The hidden SEMI JOIN of a JOIN-prefix `any` is bound under a generated
    name no authored binding has: a later JOIN may bind the `any` binder's name,
    and an authored binding of the next generated name moves it on."""
    source = _joined_query(
        "    from orders\n    let c = customers\n    where any(True for c in c)\n"
        + later
        + _SELECT_ID
    )
    assert _located(source) == []
    sql = _sql(source)
    assert _joins(sql) == [joined]
    assert f'WHERE EXISTS (SELECT 1 FROM "shop"."customers" AS "{hidden}"' in sql


def test_single_file_join_structure_resolves_no_relationship_from_a_failed_input() -> (
    None
):
    source = _joined_query(
        "    from orders\n    inner join nowhere\n"
        "    let c = customers\n    inner join c\n"
        "    let r = regions\n    inner join r\n" + _SELECT_ID
    )
    # The JOIN of the unknown relation resolves nothing; the later JOINs read
    # the row of the FROM input, which the failed input does not hide, and
    # lack only their `on`.
    assert _located(source) == [
        ("PIE-S2301", "Unknown relation: nowhere", 20, 5),
        (
            "PIE-S2335",
            "JOIN c: write `on` with the condition that matches orders to customers",
            22,
            5,
        ),
        (
            "PIE-S2335",
            "JOIN r: write `on` with the condition that matches orders to regions",
            24,
            5,
        ),
    ]
    unresolved = _joined_query(
        "    from nowhere\n    let r = regions\n    cross join r\n"
        "    select:\n        x = 1\n"
    )
    # The FROM input's own PIE-S2301 is the error; JOIN analysis adds none.
    assert _located(unresolved) == [("PIE-S2301", "Unknown relation: nowhere", 19, 5)]


@pytest.mark.parametrize(
    "joins_text",
    (
        pytest.param(
            "    let c = customers\n    inner join c on order_customer(orders, c)\n",
            id="inner_relationship_equality",
        ),
        pytest.param(
            "    let c = customers\n    left join c on order_customer(orders, c)\n",
            id="left",
        ),
        pytest.param(
            "    let c = customers\n    right join c on orders.customer_id == c.id\n",
            id="right",
        ),
        pytest.param(
            "    let c = customers\n    full join c on orders.customer_id == c.id\n",
            id="full",
        ),
        pytest.param("    let r = regions\n    cross join r\n", id="cross"),
        # A JOIN-prefix `[not] any` is the hidden SEMI/ANTI JOIN: it keeps the
        # left row as it was.
        pytest.param(
            "    let s = customers\n    where any(orders.customer_id == s.id for s in s)\n"
            "    let r = regions\n    cross join r\n",
            id="semi",
        ),
        pytest.param(
            "    let s = customers\n"
            "    where not any(orders.customer_id == s.id for s in s)\n"
            "    let r = regions\n    cross join r\n",
            id="anti",
        ),
        pytest.param(
            "    let s = customers\n    where any(orders.customer_id == s.id for s in s)\n"
            "    let r = regions\n    right join r on r.id == orders.amount\n",
            id="right_after_semi",
        ),
        pytest.param(
            "    let c = customers\n    left join c on orders.customer_id == c.id\n"
            "    let r = regions\n"
            '    inner join r on c.region_id == r.id and c.name != ""\n',
            id="extension_outlasts_a_later_inner_join",
        ),
    ),
)
def test_single_file_joined_rows_follow_each_join_kind(joins_text: str) -> None:
    """Each authored JOIN keeps its kind; the nullability of the joined row is
    pinned by `test_join_output_nullability_reaches_def_parameter_checks`."""

    source = _joined_query("    from orders\n" + joins_text + _SELECT_ID)
    assert _located(source) == []
    sql = _sql(source)
    authored = [
        line.split()[0].upper() for line in joins_text.splitlines() if " join " in line
    ]
    assert [line.split(" JOIN ")[0] for line in _joins(sql)] == authored
    assert ("EXISTS" in sql) is ("any(" in joins_text)
    assert ("NOT EXISTS" in sql) is ("not any(" in joins_text)


def test_single_file_join_on_rows_read_the_rows_before_each_join() -> None:
    source = _joined_query(
        "    from orders\n"
        "    let c = customers\n"
        "    left join c on orders.customer_id == c.id\n"
        "    let r = regions\n"
        "    inner join r on c.region_id == r.id\n" + _SELECT_ID
    )
    assert _located(source) == []
    # The `on` of JOIN r reads c, which the LEFT JOIN before it NULL-extends.
    assert _joins(_sql(source)) == [
        'LEFT JOIN "shop"."customers" AS "c"',
        'INNER JOIN "shop"."regions" AS "r"',
    ]
    assert 'AS "r" ON "c"."region_id" = "r"."id";' in _sql(source)


def test_single_file_join_reads_resolve_against_the_visible_bindings() -> None:
    source = _joined_query(
        "    from orders\n"
        "    let customer = customers\n"
        "    inner join customer on order_customer(orders, customer)\n"
        "    let big = amount > 10\n"
        '    where big and customer.name != ""\n'
        "    select:\n        order_id = orders.id\n        name\n"
        "    order by:\n        customer.id desc\n"
    )
    assert _located(source) == []
    sql = _sql(source)
    assert '    "orders"."id" AS "order_id",\n    "customer"."name" AS "name"\n' in sql
    assert 'WHERE ("orders"."amount" > 10) AND ("customer"."name" <> \'\')' in sql
    assert '"customer"."id" DESC' in sql


def test_single_file_self_join_reads_keep_their_inputs_apart() -> None:
    source = _joined_query(
        "    from customers\n    let peer = customers\n"
        "    left join peer on peer.region_id == customers.region_id\n"
        "    select:\n        customer_id = customers.id\n        peer_id = peer.id\n"
    )
    assert _located(source) == []
    sql = _sql(source)
    assert (
        '    "customers"."id" AS "customer_id",\n    "peer"."id" AS "peer_id"\n' in sql
    )
    assert (
        'LEFT JOIN "shop"."customers" AS "peer" ON "peer"."region_id" = "customers"."region_id"'
        in sql
    )


def test_single_file_join_reads_inside_def_arguments_resolve() -> None:
    source = _joined_query(
        "    from orders\n    let r = regions\n    cross join r\n"
        "    where inc(r.id) > 1\n"
        "    select:\n        bumped = inc(orders.amount)\n"
        "def inc(x: Int) -> Int | None: return x + 1\n"
    )
    assert _located(source) == []
    sql = _sql(source)
    assert '    "orders"."amount" + 1 AS "bumped"\n' in sql
    assert 'WHERE ("r"."id" + 1) > 1' in sql


def test_single_file_join_equalities_follow_the_written_roles() -> None:
    source = _joined_query(
        "    from customers\n"
        "    let peer = customers\n"
        "    inner join peer on referral(peer, customers)\n"
        "    select:\n        x = customers.id\n"
        "relationship referral(referrer: Customer, referee: Customer): "
        "referrer.region_id == referee.id\n"
    )
    assert _located(source) == []
    assert (
        'INNER JOIN "shop"."customers" AS "peer" ON "peer"."region_id" = "customers"."id"'
        in _sql(source)
    )


def test_single_file_join_reads_that_fail_say_why() -> None:
    source = _joined_query(
        "    from orders\n"
        "    let customer = customers\n"
        "    inner join customer on order_customer(orders, customer)\n"
        "    where id > 1\n"
        "    select:\n"
        "        nope = customer.nope\n"
        "        rel = customers.name\n"
        "        other = elsewhere.x\n"
        "        deep = customer.name.x\n"
        "        bare = nothing\n"
    )
    assert _located(source) == [
        ("PIE-S2335", "Ambiguous field: id; write orders.id or customer.id", 22, 11),
        ("PIE-S2102", "Unknown field: customer.nope", 24, 16),
        (
            "PIE-S2102",
            "Unknown field: customers.name; customers names a relation, not a "
            "binding: write customer.name",
            25,
            15,
        ),
        ("PIE-S2102", "Unknown field: elsewhere.x", 26, 17),
        ("PIE-S2102", "Unknown field: customer.name.x", 27, 16),
        ("PIE-S2102", "Unknown field: nothing", 28, 16),
    ]


def test_single_file_join_post_pass_keeps_reads_of_windowed_join_relations() -> None:
    source = _joined_query(
        "    from orders\n    let r = regions\n    cross join r\n"
        "    select:\n        n = row_number() window(order by orders.id)\n"
        "query plain:\n    from orders\n    select:\n        x = orders.id\n"
    )
    assert _located(source) == []
    assert 'ROW_NUMBER() OVER (ORDER BY "orders"."id" ASC) AS "n"' in _sql(source)


def test_single_file_join_with_an_unknown_input_row_says_so_unless_explained() -> None:
    """The unknown relation that tally reads explains the unknown row of the
    JOIN over tally, so that JOIN adds no error; a JOIN over a source without a
    shape says so (`test_single_file_join_structure_refuses_each_written_part`)."""

    source = (
        JOIN_PREFIX + "query q:\n    from orders\n    let t = tally\n    cross join t\n"
        "    select:\n        x = orders.id\n"
        "table tally:\n    from nowhere\n    select:\n        id\n"
    )
    assert _located(source) == [("PIE-S2301", "Unknown relation: nowhere", 25, 5)]


def test_single_file_join_over_a_join_relation_whose_row_is_unknown_says_so_once() -> (
    None
):
    source = (
        JOIN_PREFIX
        + "query q:\n    from orders\n    let m = middle\n    cross join m\n"
        "    select:\n        x = orders.id\n"
        "query middle:\n    from orders\n    let t = tally\n    cross join t\n"
        "    select:\n        y = orders.id\n"
        "table tally:\n    from nowhere\n    select:\n        id\n"
    )
    assert _located(source) == [("PIE-S2301", "Unknown relation: nowhere", 31, 5)]


def test_single_file_join_input_rows_are_built_for_the_given_relations() -> None:
    source = _joined_query(
        "    from orders\n    let s = customers\n"
        "    where any(order_customer(orders, s) for s in s)\n"
        "    let r = regions\n    cross join r\n"
        + _SELECT_ID
        + "query bad:\n    from orders\n    cross join nowhere\n"
        + _SELECT_ID
        + "query plain:\n    from orders\n"
        + _SELECT_ID
        + "query derived:\n    from orders\n    let t = tally\n    cross join t\n"
        + _SELECT_ID
        + "table tally:\n    from orders\n    select:\n        total = orders.amount\n"
    )
    assert _located(source) == [("PIE-S2301", "Unknown relation: nowhere", 28, 5)]


def test_single_file_join_structures_resolve_every_join_target_for_cycles() -> None:
    source = _joined_query(
        "    from orders\n    let c = customers\n"
        "    inner join c on order_customer(orders, c)\n"
        "    let t = tally\n    cross join t\n"
        + _SELECT_ID
        + "query bad:\n    from nowhere\n    let again = q\n    cross join again\n"
        "    cross join missing\n"
        "    cross join both\n"
        + _SELECT_ID
        + "table tally:\n    from orders\n    select:\n        id\n"
        "query both:\n    union all:\n        from orders\n        from orders\n"
    )
    assert _located(source) == [
        ("PIE-S2301", "Unknown relation: nowhere", 27, 5),
        ("PIE-S2301", "Unknown relation: missing", 30, 5),
        (
            "PIE-S2334",
            f"Set-operation inputs are available {_COMPLETED} them: both",
            31,
            5,
        ),
        (
            "PIE-S2334",
            f"Set operations are available {_COMPLETED} them.",
            39,
            5,
        ),
    ]


@pytest.mark.parametrize("mode", _MODES)
@pytest.mark.parametrize(
    ("body", "expected"),
    (
        (
            "    let customer = customers\n"
            "    inner join customer on order_customer(orders, customer)\n"
            '    where customer.name == "x"\n'
            "    select:\n        n = row_number() window(order by orders.id)\n",
            [],
        ),
        (
            "    let customer = customers\n"
            "    inner join customer on order_customer(orders, customer)\n"
            '    where customer.name == "x"\n'
            "    select:\n        n = count()\n"
            "    order by:\n        customer.name\n",
            [
                (
                    "PIE-S2334",
                    "ORDER BY is not available after an ungrouped aggregate over JOIN rows: "
                    "the result has one row; remove `order by`.",
                    25,
                    5,
                )
            ],
        ),
        (
            "    let customer = q\n    cross join customer\n"
            '    where customer.name == "x"\n'
            "    select:\n        name = customer.name\n",
            [("PIE-S2302", "Relation cycle detected: q -> q", 21, 5)],
        ),
    ),
)
def test_join_phase_a_and_cycles_suppress_only_unavailable_row_reads(
    mode: str, body: str, expected: list[tuple[str, str, int, int]]
) -> None:
    source = JOIN_PREFIX + "query q:\n    from orders\n" + body
    found = check(source, "main.pietto", "--check-mode", mode).diagnostics
    assert located(found) == expected


@pytest.mark.parametrize("mode", _MODES)
def test_join_dependency_fixpoint_types_forward_derived_targets(
    mode: str,
) -> None:
    source = (
        JOIN_PREFIX
        + "query q:\n    from orders\n    let target = second\n    cross join target\n    select:\n        n = target.plus + 1\nquery reader:\n    from q\n    select:\n        n\ntable second:\n    from first\n    select:\n        plus = base + 1\ntable first:\n    from customers\n    select:\n        base = id + 1\n"
    )
    assert check(source, "main.pietto", "--check-mode", mode).diagnostics == ()
    assert '"target"."plus" + 1 AS "n"' in _sql(source, "--check-mode", mode)


def test_join_fixpoint_keeps_self_join_occurrences_distinct() -> None:
    source = (
        JOIN_PREFIX
        + "query q:\n    from projected\n    let peer = projected\n    cross join peer\n    select:\n        left_value = projected.value\n        right_value = peer.value\ntable projected:\n    from orders\n    select:\n        value = amount + 1\n"
    )
    assert _located(source) == []
    assert (
        '    "projected"."value" AS "left_value",\n    "peer"."value" AS "right_value"\n'
        in _sql(source)
    )


@pytest.mark.parametrize("mode", _MODES)
def test_join_group_keys_keep_self_join_identity_through_let_and_outputs(
    mode: str,
) -> None:
    source = (
        JOIN_PREFIX
        + "query q:\n    from customers\n    let peer = customers\n    cross join peer\n    let peer_key = peer.id\n    group by:\n        customers.id\n        peer_key\n    select:\n        customer_id = customers.id\n        other_id = peer.id\n        n = count()\n    having n > 0\n    order by:\n        other_id\n"
    )
    assert check(source, "main.pietto", "--check-mode", mode).diagnostics == ()
    sql = _sql(source, "--check-mode", mode)
    assert 'GROUP BY\n    "customers"."id",\n    "peer"."id"\n' in sql
    assert (
        '    "customers"."id" AS "customer_id",\n    "peer"."id" AS "other_id",\n'
        in sql
    )


@pytest.mark.parametrize("mode", _MODES)
def test_join_analyzer_runs_fanout_refusal_after_resolving_reads(
    mode: str,
) -> None:
    result = check(
        (
            JOIN_PREFIX
            + """query q:
    from orders
    let customer = customers
    cross join customer
    select:
        n = count(orders.amount)
"""
        ),
        "main.pietto",
        "--check-mode",
        mode,
    )
    assert located(result.diagnostics) == [
        (
            "PIE-S2381",
            "An aggregate may read rows repeated by JOIN customer; match a unique "
            "key of customer in `on`, use "
            "`any(...)` for an input that only filters rows, or aggregate in a "
            "separate query first; two-level route: group a first query by a "
            "unique key of each input the aggregate reads and by every other "
            "field that query selects, select an aggregate such as `count()` "
            "in it too, then aggregate in a second query that reads `from` it",
            23,
            13,
        )
    ]


@pytest.mark.parametrize("mode", _MODES)
@pytest.mark.parametrize("negation", ("", "not "), ids=("semi", "anti"))
def test_join_any_binder_read_after_its_hidden_join_is_one_diagnostic_per_read(
    mode: str, negation: str
) -> None:
    """The binder of a JOIN-prefix `any` is no binding of the hidden SEMI/ANTI
    JOIN it becomes: a read of its name after it is one unknown field."""
    result = check(
        (
            JOIN_PREFIX
            + f"""query q:
    from orders
    let customer = customers
    where {negation}any(customer.id == orders.customer_id for customer in customer)
    let later = regions
    cross join later
    select:
        n = customer.name
"""
        ),
        "main.pietto",
        "--check-mode",
        mode,
    )
    assert located(result.diagnostics) == [
        ("PIE-S2102", "Unknown field: customer.name", 25, 13)
    ]


def test_join_relation_name_hint_lists_every_visible_binding_in_order() -> None:
    result = check(
        JOIN_PREFIX
        + """query q:
    from orders
    let first = customers
    cross join first
    let second = customers
    cross join second
    select:
        n = customers.name
"""
    )
    assert located(result.diagnostics) == [
        (
            "PIE-S2102",
            "Unknown field: customers.name; customers names a relation, not a binding: "
            "write first.name or second.name",
            25,
            13,
        )
    ]


@pytest.mark.parametrize(
    ("kind", "field", "nullable"),
    (
        ("inner", "orders.customer_id", False),
        ("left", "customer.id", True),
        ("right", "orders.id", True),
        ("full", "customer.id", True),
    ),
)
def test_join_output_nullability_reaches_def_parameter_checks(
    kind: str, field: str, nullable: bool
) -> None:
    result = check(
        JOIN_PREFIX
        + f"""query q:
    from orders
    let customer = customers
    {kind} join customer on orders.customer_id == customer.id
    select:
        n = inc({field})
def inc(x: Int) -> Int | None: return x + 1
"""
    )
    assert located(result.diagnostics) == (
        [
            (
                "PIE-S2395",
                "Invalid argument for def inc at position 1 (x): "
                "expected Int, got Int | None",
                23,
                13,
            )
        ]
        if nullable
        else []
    )


def test_join_cycle_is_found_even_when_its_written_combination_is_invalid() -> None:
    result = check(
        JOIN_PREFIX
        + """query q:
    from orders
    let peer = q
    cross join peer on peer.id == orders.id
    select:
        id = peer.id
"""
    )
    assert _graded(result.diagnostics) == [
        ("PIE-S2302", "error", "Relation cycle detected: q -> q", 21, 5),
        ("PIE-S2336", "error", "CROSS JOIN cannot have ON or VIA.", 21, 5),
    ]


@pytest.mark.parametrize("mode", _MODES)
def test_refused_join_window_keeps_unrelated_scalar_errors(mode: str) -> None:
    result = check(
        (
            JOIN_PREFIX
            + """query q:
    from orders
    let customer = customers
    cross join customer
    select:
        n = row_number() window(order by orders.id)
        bad = frob(1)
"""
        ),
        "main.pietto",
        "--check-mode",
        mode,
    )
    assert located(result.diagnostics) == [
        ("PIE-S2103", "Unknown function: frob", 24, 15)
    ]


def test_a_joined_mixed_aggregate_with_order_by_reports_the_mixed_projection() -> None:
    # Its ORDER BY is not refused as after a one-row aggregate: the mixed
    # projection is reported, with the key that reads an input field outside
    # an aggregate, as without JOIN inputs.
    source = _joined_query(_MIXED_AGGREGATE_ORDER)
    assert parse_source(source, path="main.pietto").diagnostics == ()
    assert _located(source) == [
        (
            "PIE-S2312",
            "Aggregate projections cannot be mixed with non-aggregate projections "
            "without GROUP BY",
            24,
            13,
        ),
        (
            "PIE-S2380",
            "ORDER BY key reads an input field outside an aggregate in a query "
            "with aggregates and no GROUP BY, which SQL targets reject",
            26,
            9,
        ),
    ]


@dataclass(frozen=True, slots=True)
class _Built:
    semantic: Any
    plan: Any
    pipeline: Any
    completed: Any


@pytest.fixture(scope="module")
def built(tmp_path_factory: pytest.TempPathFactory) -> _Built:
    root = tmp_path_factory.mktemp("authored-joins")
    (root / "pietto.toml").write_text(
        'schema_version = 2\n\n[sources]\ninclude = ["*.pietto"]\n',
        encoding="utf-8",
    )
    (root / "main.pietto").write_text(_source(), encoding="utf-8")
    parsed = project_check.check_project_parse_only(root)
    assert parsed.ok, parsed.diagnostics
    semantic = build_empty_project_semantic_result(parsed)
    semantic_facts = semantic.module_semantic_facts
    attribution = semantic.module_attribution_facts
    assert semantic_facts is not None and attribution is not None
    plan = build_project_ir_project_plan(
        semantic_facts=semantic_facts,
        attribution=attribution,
        allocation=ProjectIRAllocationState(scope=ProjectIRSnapshotScope()),
    )
    pipeline = build_project_ir_pipeline(
        semantic_result=semantic,
        allocation=ProjectIRAllocationState(scope=ProjectIRSnapshotScope()),
    )
    completed = build_project_completed_semantic_result(semantic)
    return _Built(semantic=semantic, plan=plan, pipeline=pipeline, completed=completed)


def _conditions(built: _Built, name: str) -> tuple[Any, ...]:
    return tuple(
        condition
        for condition in built.completed.roots.join_conditions.entries
        if condition.ledger.owner.definition.name == name
    )


def _parse(source: str, *, path: str = "slice10.pietto") -> Script:
    result = parse_source(source, path=path)
    assert result.ast is not None, result.diagnostics
    assert result.diagnostics == ()
    return result.ast


def test_named_join_inputs_keep_branching_repetition_and_left_null_identity(
    built: _Built,
) -> None:
    (one,) = _conditions(built, "explicit_one")
    multi_first, multi_last = _conditions(built, "explicit_multi")
    branch_first, branch_last = _conditions(built, "branching")
    repeated_first, repeated_second = _conditions(built, "repeated_inputs")
    for condition in (
        one,
        multi_first,
        multi_last,
        branch_first,
        branch_last,
        repeated_first,
        repeated_second,
    ):
        assert condition.ready and condition.mode == "M3"
        assert condition.use.clause.uses_named_input
        assert len(condition.mandatory_equalities) == 1
    assert (
        multi_first.use.clause.kind
        is multi_last.use.clause.kind
        is AuthoredJoinKind.LEFT
    )
    assert branch_first.use.clause.kind is AuthoredJoinKind.INNER
    assert branch_last.use.clause.kind is AuthoredJoinKind.LEFT
    for condition in (branch_first, branch_last):
        predicate = condition.environment.predicate_expression
        assert predicate is not None
        (call,) = predicate.calls
        assert call.arguments[0].occurrence is condition.ledger.bindings[0].site
        assert call.arguments[1].occurrence is condition.use.clause
        (equality,) = condition.mandatory_equalities
        assert equality.left.binding is condition.ledger.bindings[0]
        assert equality.right.binding is condition.use.target_binding

    first = repeated_first.environment.predicate_expression.calls[0]
    second = repeated_second.environment.predicate_expression.calls[0]
    assert first.template.declaration is second.template.declaration
    assert first.arguments[1].relation is second.arguments[1].relation
    assert first.arguments[1].occurrence is repeated_first.use.clause
    assert second.arguments[1].occurrence is repeated_second.use.clause
    assert first.arguments[1].occurrence is not second.arguments[1].occurrence
    assert repeated_first.use.identity != repeated_second.use.identity
    assert repeated_first.use.target_binding is repeated_first.ledger.bindings[1]
    assert repeated_second.use.target_binding is repeated_first.ledger.bindings[2]
    assert (
        repeated_first.use.target_binding.output
        is repeated_second.use.target_binding.output
    )

    left, right = (reference.target for reference in multi_last.references)
    assert left is not None and right is not None
    assert left.binding is multi_first.use.target_binding
    assert left.nullability is ProjectRowFieldNullability.NULLABLE
    assert left.null_extensions == (multi_first.use.identity,)
    assert right.binding is multi_last.use.target_binding
    assert right.nullability is ProjectRowFieldNullability.NON_NULL
    with pytest.raises(ValueError, match="exact"):
        replace(one, use=repeated_first.use)
    with pytest.raises(ValueError, match="output must match"):
        replace(one.ledger.bindings[0], output=one.use.target_binding.output)


def test_project_ir_constructor_rejects_a_forged_join_marker(
    tmp_path: Path,
) -> None:
    root = tmp_path / "forgery"
    root.mkdir()
    (root / "pietto.toml").write_text(
        'schema_version = 2\n\n[sources]\ninclude = ["*.pietto"]\n',
        encoding="utf-8",
    )
    (root / "main.pietto").write_text(
        "shape Row:\n"
        "    id: Int\n"
        'source rows: Row = postgres.table("rows")\n'
        "query plain:\n"
        "    from rows\n"
        "    select:\n"
        "        id\n",
        encoding="utf-8",
    )
    parsed = project_check.check_project_parse_only(root)
    semantic = build_empty_project_semantic_result(parsed)
    facts = semantic.module_semantic_facts
    attribution = semantic.module_attribution_facts
    assert facts is not None and attribution is not None
    fact = next(
        item
        for environment in facts.environments
        for item in environment.relation_facts
        if item.owner.identity.declared_name == "plain"
    )
    clause = cast(
        QueryDef,
        _parse(
            "query marked:\n"
            "    from rows\n"
            "    let other = rows\n"
            "    inner join other on rows.id == other.id\n"
            "    select:\n"
            "        id\n"
        ).definitions[0],
    ).join_clauses[0]
    definition = cast(QueryDef, fact.owner.definition)
    assert fact.state.status is ProjectRelationRowSchemaStatus.CONCRETE
    assert definition.join_clauses == ()
    object.__setattr__(definition, "join_clauses", (clause,))
    with pytest.raises(ValueError, match="cannot construct a concrete"):
        build_project_ir_single_relation_fragment(
            semantic=fact,
            attribution=attribution,
            allocation=ProjectIRAllocationState(scope=ProjectIRSnapshotScope()),
        )


_JOIN_FACT_SOURCE = """shape Order:
    id: Int
    customer_id: Int
shape Customer:
    id: Int
    name: Text
source orders: Order = postgres.table("orders")
source customers: Customer = postgres.table("customers")
relationship order_customer(o: Order, c: Customer): o.customer_id == c.id
query result:
    from orders
    let customer = customers
    inner join customer on order_customer(orders, customer)
    select:
        customer.name
"""


def test_single_file_join_facts_copy_their_reads_and_default_to_no_joins() -> None:
    script = _parse(_JOIN_FACT_SOURCE)
    orders = cast(SourceDef, script.definitions[2])
    customers = cast(SourceDef, script.definitions[3])
    query = cast(QueryDef, script.definitions[4])
    join = query.join_clauses[0]
    assert join.on_clause is not None
    read = query.select_items[0].expression
    integer = ResolvedType("Int", TypeKind.BUILTIN)
    non_null = EffectiveNullability.NON_NULL
    row = RowSchema(
        fields={
            key: RowField(name=key, resolved_type=resolved, nullability=non_null)
            for key, resolved in (
                ("orders.id", integer),
                ("orders.customer_id", integer),
                ("customer.id", integer),
                ("customer.name", ResolvedType("Text", TypeKind.BUILTIN)),
            )
        },
        joined=True,
    )
    reads = {read: JoinFieldRef(input=1, field="name")}
    info = RelationJoinsInfo(
        inputs=(
            JoinInputInfo(
                ordinal=0, binding="orders", relation=orders, clause=None, visible=True
            ),
            JoinInputInfo(
                ordinal=1,
                binding="customer",
                relation=customers,
                clause=join,
                visible=True,
            ),
        ),
        joins=(
            JoinInfo(
                ordinal=1,
                clause=join,
                kind=AuthoredJoinKind.INNER,
                mode="M3",
                source_input=0,
                source_inferred=False,
                target_input=1,
                relationship=None,
                step=None,
                equalities=(),
                condition=join.on_clause.expression,
                null_extends=(),
            ),
        ),
        row_schema=row,
        field_reads=reads,
    )
    reads.clear()
    model = SemanticModel(mode=CheckMode.CHECKED, relation_joins={query: info})

    assert dict(info.field_reads) == {read: JoinFieldRef(input=1, field="name")}
    assert dict(model.relation_joins) == {query: info}
    read_only = "'mappingproxy' object does not support item assignment"
    with pytest.raises(TypeError, match=read_only):
        info.field_reads[read] = JoinFieldRef(input=0, field="id")  # type: ignore[index]
    with pytest.raises(TypeError, match=read_only):
        model.relation_joins[query] = info  # type: ignore[index]
    assert tuple(row.fields) == (
        "orders.id",
        "orders.customer_id",
        "customer.id",
        "customer.name",
    )
    assert (row.joined, RowSchema().joined) == (True, False)
    assert SemanticModel(mode=CheckMode.CHECKED).relation_joins == {}
