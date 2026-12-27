"""A project query's JOIN row, as `check --project` reads it: every field of
every binding stays a distinct occurrence, and each JOIN kind's nulling,
an inner JOIN's match proof and each input's field types reach the reads
after it."""

from __future__ import annotations

from collections import defaultdict
from pathlib import Path

import pytest

from _pietto_cli_public import project, run
from _pietto_semantic_joins import left_join_warning


# The join-differential probe's primary project (its helper left with the Python compiler).
PRIMARY_MAIN_SOURCE = """shape CustomerRow:
    id: Int
    customer_key = unique(id)
shape OrderRow:
    id: Int
    customer_id: Int
    product_id: Int
    amount: Int | None
    order_key = unique(id)
shape ReturnRow:
    id: Int
    customer_id: Int
    reason_id: Int
    amount: Int | None
    return_key = unique(id)
source customers: CustomerRow = postgres.table("customers")
source orders: OrderRow = postgres.table("orders")
source returns: ReturnRow = postgres.table("returns")
query orders_by_customer:
    from orders
    group by:
        customer_id
    select:
        customer_id
        total = sum(amount)
        order_count = count()
query orders_by_customer_copy:
    from orders
    group by:
        customer_id
    select:
        customer_id
        total = sum(amount)
query orders_by_customer_product:
    from orders
    group by:
        customer_id
        product_id
    select:
        customer_id
        product_id
        total = sum(amount)
query returns_by_customer:
    from returns
    group by:
        customer_id
    select:
        customer_id
        total = sum(amount)
query returns_by_customer_reason:
    from returns
    group by:
        customer_id
        reason_id
    select:
        customer_id
        reason_id
        return_count = count()
query global_orders:
    from orders
    select:
        total = count()
query global_returns:
    from returns
    select:
        total = count()
relationship customer_orders_raw(customer: CustomerRow, orders: OrderRow):
    customer.id == orders.customer_id
relationship orders_customer_unique_target(orders: OrderRow, customer: CustomerRow):
    orders.customer_id == customer.id
relationship nullable_amounts(orders: OrderRow, returns: ReturnRow):
    orders.amount == returns.amount
relationship composite_raw(orders: OrderRow, returns: ReturnRow):
    orders.customer_id == returns.customer_id and orders.product_id == returns.reason_id
query direct_unique_join:
    from customers
    let coarse_orders = orders_by_customer
    inner join coarse_orders on customers.id == coarse_orders.customer_id
    select:
        id
query explicit_one_join:
    from customers
    let coarse_orders = orders_by_customer
    inner join coarse_orders on customers.id == coarse_orders.customer_id
    select:
        id
query left_one_join:
    from customers
    let coarse_orders = orders_by_customer
    left join coarse_orders on customers.id == coarse_orders.customer_id
    select:
        id
query variant_direct:
    from customers
    let coarse_returns = returns_by_customer
    inner join coarse_returns on customers.id == coarse_returns.customer_id
    select:
        id
query variant_explicit:
    from customers
    let coarse_returns = returns_by_customer
    inner join coarse_returns on customers.id == coarse_returns.customer_id
    select:
        id
query unique_target_inner:
    from orders
    let customer = customers
    inner join customer on orders_customer_unique_target(orders, customer)
    select:
        id
query unique_target_left:
    from orders
    let customer = customers
    left join customer on orders_customer_unique_target(orders, customer)
    select:
        id
query fanout_join:
    from customers
    inner join orders on customer_orders_raw(customers, orders)
    select:
        id
query aligned_join:
    from orders_by_customer
    let copy = orders_by_customer_copy
    inner join copy on orders_by_customer.customer_id == copy.customer_id
    select:
        customer_id
query comparable_join:
    from orders_by_customer
    let fine = orders_by_customer_product
    inner join fine on orders_by_customer.customer_id == fine.customer_id
    select:
        customer_id
query chasm_join:
    from customers
    let fine_orders = orders_by_customer_product
    inner join fine_orders on customers.id == fine_orders.customer_id
    let fine_returns = returns_by_customer_reason
    inner join fine_returns on customers.id == fine_returns.customer_id
    select:
        id
query incompatible_join:
    from orders_by_customer_product
    let fine_returns = returns_by_customer_reason
    inner join fine_returns on orders_by_customer_product.customer_id == fine_returns.customer_id
    select:
        customer_id
query reused_join:
    from customers
    let first_orders = orders_by_customer
    inner join first_orders on customers.id == first_orders.customer_id
    let second_orders = orders_by_customer
    inner join second_orders on customers.id == second_orders.customer_id
    select:
        id
query multihop_join:
    from customers
    let coarse_orders = orders_by_customer
    inner join coarse_orders on customers.id == coarse_orders.customer_id
    let coarse_returns = returns_by_customer
    inner join coarse_returns on coarse_orders.customer_id == coarse_returns.customer_id
    select:
        id
query self_fact_join:
    from orders_by_customer
    let parent = orders_by_customer
    left join parent on orders_by_customer.customer_id == parent.customer_id
    select:
        customer_id
query global_join:
    from global_orders
    let counted_returns = global_returns
    inner join counted_returns on global_orders.total == counted_returns.total
    select:
        total
query ambiguous_fact_join:
    from orders_by_customer
    let coarse_returns = returns_by_customer
    inner join coarse_returns on orders_by_customer.customer_id == coarse_returns.customer_id
    select:
        customer_id
query missing_fact_join:
    from orders_by_customer
    let fine_returns = returns_by_customer_reason
    inner join fine_returns
    select:
        customer_id
query bad_relationship_join:
    from customers
    let coarse_returns = returns_by_customer
    inner join coarse_returns on absent_relationship(customers, coarse_returns)
    select:
        id
query bad_role_join:
    from customers
    let coarse_returns = returns_by_customer
    inner join coarse_returns on missing.id == coarse_returns.customer_id
    select:
        id
query nullable_match_join:
    from orders
    let returned = returns
    inner join returned on nullable_amounts(orders, returned)
    select:
        order_id = orders.id
query composite_match_join:
    from orders
    let returned = returns
    inner join returned on composite_raw(orders, returned)
    select:
        order_id = orders.id
query chasm_aggregate_refusal:
    from customers
    let fine_orders = orders_by_customer_product
    inner join fine_orders on customers.id == fine_orders.customer_id
    let fine_returns = returns_by_customer_reason
    inner join fine_returns on customers.id == fine_returns.customer_id
    select:
        orders_total = sum(fine_orders.total)
query predicate_key_inner_outputs:
    from orders
    let customer = customers
    inner join customer on orders_customer_unique_target(orders, customer)
    select:
        order_id = orders.id
        matched_customer_id = customer.id
query predicate_key_left_outputs:
    from orders
    let customer = customers
    left join customer on orders_customer_unique_target(orders, customer)
    select:
        order_id = orders.id
        matched_customer_id = customer.id
"""


BRIDGE_SOURCE = """
query direct_renamed_orders:
    from orders
    select:
        customer_key = customer_id
        raw_amount = amount
query renamed_upstream_join:
    from customers
    let renamed = direct_renamed_orders
    inner join renamed on customers.id == renamed.customer_key
    select:
        id
query computed_orders:
    from orders
    select:
        customer_id
        adjusted = amount + 1
query computed_upstream_join:
    from customers
    let computed = computed_orders
    inner join computed on customers.id == computed.customer_id
    select:
        id
query let_orders:
    from orders
    let adjusted = amount + 1
    select:
        customer_id
        adjusted
query let_upstream_join:
    from customers
    let derived = let_orders
    inner join derived on customers.id == derived.customer_id
    select:
        id
query source_multihop_left:
    from customers
    let ordered = orders
    left join ordered on customer_orders_raw(customers, ordered)
    let returned = returns
    left join returned on composite_raw(ordered, returned)
    select:
        id
query source_multihop_full:
    from customers
    let ordered = orders
    left join ordered on customer_orders_raw(customers, ordered)
    let returned = returns
    full join returned on composite_raw(ordered, returned)
    select:
        id
query repeated_source_join:
    from customers
    let first_orders = orders
    inner join first_orders on customer_orders_raw(customers, first_orders)
    let second_orders = orders
    inner join second_orders on customer_orders_raw(customers, second_orders)
    select:
        id
query nullable_inner_join:
    from orders
    let returned = returns
    inner join returned on nullable_amounts(orders, returned)
    select:
        id
query let_attached_join:
    from orders
    let customer = customers
    left join customer on orders_customer_unique_target(orders, customer)
    let maybe_customer = customer.id
    select:
        amount
query invalid_let_stage_join:
    from orders
    let customer = customers
    left join customer on orders_customer_unique_target(orders, customer)
    let bad = bad + amount
    select:
        amount
"""


# Reads after the BRIDGE_SOURCE joins; `inc` takes a non-null Int, so
# PIE-S2395 names each read the JOIN leaves nullable.
READ_SOURCE = """def inc(x: Int) -> Int | None: return x + 1
query nn_inner:
    from orders
    let returned = returns
    inner join returned on nullable_amounts(orders, returned)
    select:
        a = inc(orders.amount)
        b = inc(returned.amount)
query nn_let_attached:
    from orders
    let customer = customers
    left join customer on orders_customer_unique_target(orders, customer)
    let maybe_customer = customer.id
    select:
        a = inc(amount)
        b = inc(customer.id)
        c = inc(maybe_customer)
        d = inc(orders.id)
query nn_multihop_left:
    from customers
    let ordered = orders
    left join ordered on customer_orders_raw(customers, ordered)
    let returned = returns
    left join returned on composite_raw(ordered, returned)
    select:
        a = inc(customers.id)
        b = inc(ordered.id)
        c = inc(returned.id)
query nn_multihop_full:
    from customers
    let ordered = orders
    left join ordered on customer_orders_raw(customers, ordered)
    let returned = returns
    full join returned on composite_raw(ordered, returned)
    select:
        a = inc(customers.id)
        b = inc(ordered.id)
        c = inc(returned.id)
query nn_unique_inner:
    from orders
    let customer = customers
    inner join customer on orders_customer_unique_target(orders, customer)
    select:
        a = inc(orders.id)
        b = inc(customer.id)
query occurrences_left:
    from orders
    let customer = customers
    left join customer on orders_customer_unique_target(orders, customer)
    select:
        id
        first = orders.id
        second = customer.id
        rest = orders.customer_id + orders.product_id
query renamed_reads:
    from customers
    let renamed = direct_renamed_orders
    inner join renamed on customers.id == renamed.customer_key
    select:
        a = inc(renamed.customer_key)
        b = inc(renamed.raw_amount)
        c = renamed.amount
query computed_reads:
    from customers
    let computed = computed_orders
    inner join computed on customers.id == computed.customer_id
    let derived = let_orders
    inner join derived on customers.id == derived.customer_id
    select:
        a = inc(computed.customer_id)
        b = inc(computed.adjusted)
        c = inc(derived.adjusted)
"""
NULLABLE = (
    "PIE-S2395",
    "Invalid argument for def inc at position 1 (x): expected Int, got Int | None",
)


@pytest.fixture(scope="module")
def reported(
    tmp_path_factory: pytest.TempPathFactory,
) -> dict[str, list[tuple[str, str, str]]]:
    """`check --project` on PRIMARY_MAIN_SOURCE + BRIDGE_SOURCE + READ_SOURCE:
    each declaration's diagnostics as (code, message, the line's text)."""
    text = PRIMARY_MAIN_SOURCE + BRIDGE_SOURCE + READ_SOURCE
    root = project(tmp_path_factory.mktemp("joined-reads"), {"main.pietto": text})
    result = run("check", "--project", root, "--format", "json")
    assert result.code == 1 and result.err == b"", result
    lines = text.splitlines()
    owners = []
    name = ""
    for line in lines:
        if line and not line.startswith(" "):
            name = line.split()[1].split("(")[0].removesuffix(":")
        owners.append(name)
    found: dict[str, list[tuple[str, str, str]]] = defaultdict(list)
    for item in result.json["diagnostics"]:
        line = item["location"]["line"]
        found[owners[line - 1]].append(
            (item["code"], item["message"], lines[line - 1].strip())
        )
    return found


def test_every_final_occurrence_is_covered_once_without_duplicate_collapse(
    reported: dict[str, list[tuple[str, str, str]]],
) -> None:
    # Both `id` fields stay in the joined row: a bare read names both, a
    # qualified read finds each, and the other fields resolve.
    assert reported["occurrences_left"] == [
        ("PIE-S2335", "Ambiguous field: id; write orders.id or customer.id", "id")
    ]


def test_nullability_coheres_for_original_inner_left_and_transitive_cases(
    reported: dict[str, list[tuple[str, str, str]]],
) -> None:
    # An inner JOIN on nullable amounts proves both non-null.
    assert reported["nn_inner"] == []
    assert reported["nn_unique_inner"] == []
    # A LEFT JOIN nulls its target, and a let over it; the base keeps its own.
    assert reported["nn_let_attached"] == [
        (*NULLABLE, "a = inc(amount)"),
        (*NULLABLE, "b = inc(customer.id)"),
        (*NULLABLE, "c = inc(maybe_customer)"),
    ]
    # Each later JOIN nulls what it nulls, transitively through the middle.
    assert reported["nn_multihop_left"] == [
        (*NULLABLE, "b = inc(ordered.id)"),
        (*NULLABLE, "c = inc(returned.id)"),
    ]
    assert reported["nn_multihop_full"] == [
        (*NULLABLE, "a = inc(customers.id)"),
        (*NULLABLE, "b = inc(ordered.id)"),
        (*NULLABLE, "c = inc(returned.id)"),
    ]


def test_source_and_renamed_relation_lineage_reuse_exact_attribution(
    reported: dict[str, list[tuple[str, str, str]]],
) -> None:
    # A renamed relation output joins and reads by its output names only.
    assert "renamed_upstream_join" not in reported
    assert reported["renamed_reads"] == [
        (*NULLABLE, "b = inc(renamed.raw_amount)"),
        ("PIE-S2102", "Unknown field: renamed.amount", "c = renamed.amount"),
    ]
    assert reported["source_multihop_left"] == [
        (
            "PIE-S2335",
            "Ambiguous field: id; write customers.id, ordered.id or returned.id",
            "id",
        )
    ]


def test_computed_and_let_inputs_retain_completed_field_authority(
    reported: dict[str, list[tuple[str, str, str]]],
) -> None:
    # A computed output and a selected let join as inputs and keep their
    # completed types.
    assert "computed_upstream_join" not in reported
    assert "let_upstream_join" not in reported
    nullable = (
        "PIE-S2395",
        "Invalid argument for def inc at position 1 (x): expected Int, got Int | None",
    )
    assert reported["computed_reads"] == [
        (*nullable, "b = inc(computed.adjusted)"),
        (*nullable, "c = inc(derived.adjusted)"),
    ]


def test_repeated_and_unselected_occurrences_keep_distinct_rows_and_shared_roots(
    reported: dict[str, list[tuple[str, str, str]]],
) -> None:
    # Two bindings of one source stay two occurrences, and an unselected
    # middle binding's fields stay in the row.
    assert reported["repeated_source_join"] == [
        (
            "PIE-S2335",
            "Ambiguous field: id; write customers.id, first_orders.id "
            "or second_orders.id",
            "id",
        )
    ]
    assert reported["source_multihop_full"] == [
        (
            "PIE-S2335",
            "Ambiguous field: id; write customers.id, ordered.id or returned.id",
            "id",
        )
    ]


def test_let_success_absence_and_failure_attach_without_partial_stage(
    reported: dict[str, list[tuple[str, str, str]]],
) -> None:
    assert "let_attached_join" not in reported
    assert reported["unique_target_left"] == [
        ("PIE-S2335", "Ambiguous field: id; write orders.id or customer.id", "id")
    ]
    assert reported["invalid_let_stage_join"] == [
        (
            "PIE-S2330",
            "Let binding cannot reference itself: bad",
            "let bad = bad + amount",
        )
    ]


ENUM_JOIN_SOURCE = """enum Status:
    active
    suspended
shape Order:
    id: Int
    customer_id: Int
    status: Status{modifier}
source orders: Order = postgres.table("orders")
shape Customer:
    id: Int
    status: Status{modifier}
source customers: Customer = postgres.table("customers")
relationship order_customer(order: Order, customer: Customer):
    order.customer_id == customer.id
{inputs}query q:
    from {left}
    let c = {right}
    {kind} join c{condition}    select:
        id = {left}.id
"""


ENUM_JOIN_ON = " on orders.customer_id == c.id\n"


ENUM_JOIN_FORMS = {
    **{
        f"{kind}_on": (kind, ENUM_JOIN_ON)
        for kind in ("inner", "left", "right", "full", "semi", "anti")
    },
    "cross": ("cross", "\n"),
    **{
        f"{kind}_predicate": (kind, " on order_customer(orders, c)\n")
        for kind in ("inner", "left", "right", "full", "semi", "anti")
    },
}


def _completed_diagnostics(root: Path, source: str) -> list[tuple[str, str, int, int]]:
    """`check --project` on a project of `source` as (code, message, line, column)."""
    result = run(
        "check",
        "--project",
        project(root, {"main.pietto": source}),
        "--format",
        "json",
    )
    assert result.err == b"", result
    if result.codes == ["PIE-S2383"]:
        assert (
            result.code == 0 and result.json["diagnostics"][0]["severity"] == "warning"
        )
    return [
        (
            item["code"],
            item["message"],
            item["location"]["line"],
            item["location"]["column"],
        )
        for item in result.json["diagnostics"]
    ]


@pytest.mark.parametrize("form", ENUM_JOIN_FORMS)
def test_an_enum_field_joins_whatever_its_declared_nullability(
    tmp_path: Path, form: str
) -> None:
    # Scalar typing reads an enum field as its enum, as a single file does,
    # whatever the JOIN makes of the field: the JOIN completes, and so does a
    # read of the field after it, for every modifier. `semi` and `anti` are
    # the tail `any` and `not any` tests over the same relation and predicate.
    kind, condition = ENUM_JOIN_FORMS[form]
    reads = ("orders.status",) + (() if kind in {"semi", "anti"} else ("c.status",))
    for position, modifier in enumerate(("", " | None")):
        source = ENUM_JOIN_SOURCE.format(
            modifier=modifier,
            inputs="",
            left="orders",
            kind=kind,
            right="customers",
            condition=condition,
        )
        if kind in {"semi", "anti"}:
            negation = "not " if kind == "anti" else ""
            predicate = condition.removeprefix(" on ").removesuffix("\n")
            source = source.replace(
                f"    {kind} join c{condition}",
                f"    where {negation}any({predicate} for c in c)\n",
            )
        assert _completed_diagnostics(tmp_path / f"{position}", source) == []
        for ordinal, read in enumerate(reads):
            assert (
                _completed_diagnostics(
                    tmp_path / f"{position}-{ordinal}", f"{source}        s = {read}\n"
                )
                == []
            )


@pytest.mark.parametrize("kind", ("inner", "left", "full", "cross"))
@pytest.mark.parametrize(
    "relation",
    [
        "table b:\n    from orders\n    select:\n        id\n        status\n",
        "table b:\n    from orders\n    group by:\n        id\n        status\n"
        "    select:\n        id\n        status\n        n = count()\n",
    ],
    ids=("selected", "grouped"),
)
def test_a_relation_output_with_an_enum_field_joins_whatever_its_nullability(
    tmp_path: Path, kind: str, relation: str
) -> None:
    condition = "\n" if kind == "cross" else " on b.id == c.id\n"
    for position, modifier in enumerate(("", " | None")):
        source = ENUM_JOIN_SOURCE.format(
            modifier=modifier,
            inputs=relation,
            left="b",
            kind=kind,
            right="b",
            condition=condition,
        )
        assert _completed_diagnostics(tmp_path / f"{position}", source) == []
        assert (
            _completed_diagnostics(
                tmp_path / f"{position}-read", f"{source}        s = c.status\n"
            )
            == []
        )


ENUM_GROUPED = "    group by:\n        orders.id\n        c.status\n"


ENUM_WINDOW = "        rn = row_number() window(partition by {} order by {})\n"


ENUM_LET = (
    "query q:\n    let x:\n        from orders\n        select:\n"
    "            id\n            customer_id\n            status\n"
)


# (before SELECT, after its first output, expected diagnostics) per read of
# c.status after a LEFT JOIN, as docs/language.md states them: each is checked
# as a single file checks a read of an enum field.
ENUM_JOINED_READS = {
    "where_is_null": ("    where c.status is None\n", "", []),
    "where_comparisons": (
        '    where c.status == "active" or c.id > 0\n',
        "",
        [],
    ),
    "where_coalesce": (
        '    where coalesce(c.status, "x") == "active"\n',
        "",
        [
            (
                "PIE-S2104",
                "Invalid argument types for function coalesce: expected same "
                "canonical type",
                'coalesce(c.status, "x")',
            )
        ],
    ),
    "select_comparison": ("", '        v = c.status != "active"\n', []),
    "let_test": ("    let v = c.status is not None\n", "", []),
    "order_comparison": ("", '    order by:\n        c.status >= "active"\n', []),
    # Before: a literal that is not a label of the enum was not checked.
    "order_comparison_not_a_label": (
        "",
        '    order by:\n        c.status >= "b"\n',
        [
            (
                "PIE-S2105",
                "Invalid operands for operator >=: expected comparable operands, got Status and Text; write the literal in the other operand's type",
                'c.status >= "b"',
            )
        ],
    ),
    "group_key": (ENUM_GROUPED, "        n = count()\n", []),
    # Before: a list of labels was refused, as if each label were Text.
    "where_in": (
        '    where c.status in ("active", "suspended")\n',
        "",
        [
            (
                "PIE-S2383",
                left_join_warning("c.status"),
                'c.status in ("active", "suspended")',
            )
        ],
    ),
    "where_in_not_a_label": (
        '    where c.status in ("active", "gone")\n',
        "",
        [
            (
                "PIE-S2105",
                "Invalid operands for operator in: expected same canonical "
                "membership operands",
                'c.status in ("active", "gone")',
            )
        ],
    ),
    "where_between": (
        '    where "active" <= c.status <= "suspended"\n',
        "",
        [
            (
                "PIE-S2383",
                left_join_warning("c.status"),
                '"active" <= c.status <= "suspended"',
            )
        ],
    ),
    "where_between_not_labels": (
        '    where "a" <= c.status <= "z"\n',
        "",
        [
            (
                "PIE-S2105",
                "Invalid operands for operator between: expected comparable operands, "
                "got Status and Text; write the literal in the other operand's type",
                '"a" <= c.status <= "z"',
            )
        ],
    ),
    "where_not_like": (
        '    where c.status not like "a%"\n',
        "",
        [
            (
                "PIE-S2105",
                "Invalid operands for operator not like: expected Text operands",
                'c.status not like "a%"',
            )
        ],
    ),
    "select_call": (
        "",
        "        v = lower(c.status)\n",
        [
            (
                "PIE-S2104",
                "Invalid argument type for function lower at position 1: "
                "expected Text, got Status",
                "lower(c.status)",
            )
        ],
    ),
    "order_field": ("", "    order by:\n        c.status\n", []),
    # The joined row has two `Status` fields; their equal type symbols are no
    # conflict, so an output of that enum is typed as with one.
    "group_key_selected": (
        ENUM_GROUPED,
        "        v = c.status\n        n = count()\n",
        [],
    ),
    "group_key_computed": (
        ENUM_GROUPED,
        "        v = c.status if count() > 1 else None\n        n = count()\n",
        [],
    ),
    "let_selected": ("    let e = c.status\n", "        v = e\n", []),
    "computed_selected": (
        "",
        "        v = coalesce(c.status, orders.status)\n",
        [],
    ),
    "aggregate": (
        "    group by:\n        orders.id\n",
        "        n = count(c.status)\n",
        [
            (
                "PIE-S2314",
                "Aggregate function count expects concrete non-Any field "
                "argument, got Status",
                "count(c.status)",
            )
        ],
    ),
    "window_partition": ("", ENUM_WINDOW.format("c.status", "orders.id"), []),
    "window_order": ("", ENUM_WINDOW.format("orders.id", "c.status"), []),
}


@pytest.mark.parametrize("read", ENUM_JOINED_READS)
def test_after_a_join_an_enum_field_reads_as_its_enum(
    tmp_path: Path, read: str
) -> None:
    before, after, expected = ENUM_JOINED_READS[read]
    for position, modifier in enumerate(("", " | None")):
        source = ENUM_JOIN_SOURCE.format(
            modifier=modifier,
            inputs="",
            left="orders",
            kind="left",
            right="customers",
            condition=ENUM_JOIN_ON + before,
        )
        source += after
        located = []
        for code, message, expression in expected:
            assert source.count(expression) == 1
            offset = source.index(expression)
            line = source[:offset].count("\n") + 1
            column = offset - source.rfind("\n", 0, offset)
            located.append((code, message, line, column))
        assert _completed_diagnostics(tmp_path / f"{position}", source) == located


@pytest.mark.parametrize(
    ("left", "right", "condition"),
    [
        ("x", "customers", " on x.customer_id == c.id\n"),
        ("customers", "x", " on customers.id == c.customer_id\n"),
    ],
    ids=("from", "target"),
)
def test_a_relation_let_with_an_enum_field_is_a_join_input(
    tmp_path: Path, left: str, right: str, condition: str
) -> None:
    # Its enum field is typed, so its rows complete as a JOIN input, with the
    # field or without it.
    for position, modifier in enumerate(("", " | None")):
        source = ENUM_JOIN_SOURCE.format(
            modifier=modifier,
            inputs="",
            left=left,
            kind="inner",
            right=right,
            condition=condition,
        ).replace("query q:\n", ENUM_LET)
        assert _completed_diagnostics(tmp_path / f"{position}", source) == []
        without_field = source.replace("            status\n", "")
        assert _completed_diagnostics(tmp_path / f"{position}-", without_field) == []
