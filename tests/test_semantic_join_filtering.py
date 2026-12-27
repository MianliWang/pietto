"""JOIN row filters (where over a joined row), as `check --project` reports
them: each read resolves in the joined bindings or fails with the single-file
diagnostic, and a where predicate must be Bool."""

from __future__ import annotations

import pytest

from _pietto_cli_public import project, run
from _pietto_semantic_check import check


FILTER_SOURCE = """query where_base_qualified:
    from customers
    let purchase = orders
    inner join purchase on customer_orders(customers, purchase)
    where customers.id > 0
    select:
        id
query where_target_unqualified:
    from customers
    let purchase = orders
    inner join purchase on customer_orders(customers, purchase)
    where amount > 0
    select:
        id
query where_binding_qualified:
    from customers
    let purchase = orders
    inner join purchase on customer_orders(customers, purchase)
    where purchase.amount > 0
    select:
        id
query where_let_chain:
    from customers
    let purchase = orders
    left join purchase on customer_orders(customers, purchase)
    let floor = 1
    let adjusted = purchase.amount + floor
    where adjusted > floor
    select:
        id
query where_nullable_comparison:
    from customers
    let purchase = orders
    left join purchase on customer_orders(customers, purchase)
    where purchase.amount > 0
    select:
        id
query where_is_null:
    from customers
    let purchase = orders
    left join purchase on customer_orders(customers, purchase)
    where purchase.id is None
    select:
        id
query where_is_not_null:
    from customers
    let purchase = orders
    left join purchase on customer_orders(customers, purchase)
    where purchase.id is not None
    select:
        id
query where_builtin_call:
    from customers
    let purchase = orders
    inner join purchase on customer_orders(customers, purchase)
    where len("x") > 0
    select:
        id
query where_ambiguous:
    from customers
    let purchase = orders
    inner join purchase on customer_orders(customers, purchase)
    where id > 0
    select:
        id
query where_unknown_field:
    from customers
    let purchase = orders
    inner join purchase on customer_orders(customers, purchase)
    where missing > 0
    select:
        id
query where_projection_alias:
    from customers
    let purchase = orders
    inner join purchase on customer_orders(customers, purchase)
    where projected > 0
    select:
        projected = purchase.amount
query where_relation_name_fallback:
    from customers
    let purchase = orders
    inner join purchase on customer_orders(customers, purchase)
    where orders.amount > 0
    select:
        id
query where_known_int:
    from customers
    let purchase = orders
    inner join purchase on customer_orders(customers, purchase)
    where purchase.customer_id
    select:
        id
query where_known_text:
    from customers
    let purchase = orders
    inner join purchase on customer_orders(customers, purchase)
    where "text"
    select:
        id
query where_invalid_operator:
    from customers
    let purchase = orders
    inner join purchase on customer_orders(customers, purchase)
    where "text" + 1
    select:
        id
query where_unknown_function:
    from customers
    let purchase = orders
    inner join purchase on customer_orders(customers, purchase)
    where not_a_builtin(purchase.amount) > 0
    select:
        id
query where_invalid_window_call:
    from customers
    let purchase = orders
    inner join purchase on customer_orders(customers, purchase)
    where row_number() > 0
    select:
        id
query where_aggregate:
    from customers
    let purchase = orders
    inner join purchase on customer_orders(customers, purchase)
    where sum(purchase.amount) > 0
    select:
        id
query where_equality_no_refinement:
    from customers
    let purchase = orders
    inner join purchase on customer_orders(customers, purchase)
    where customers.id == purchase.customer_id
    select:
        id
"""

SINGLE_INPUT_PREFIX = """shape Row:
    id: Int
    amount: Int | None
source rows: Row = postgres.table("rows")
"""


# The completion-ledger probe's three-module project (its helper left with the Python compiler).
def _project_files() -> dict[str, str]:
    return {
        "a.pietto": (
            'from "b.pietto" import query Public as JoinedInput\n'
            "shape LocalRow:\n"
            "    id: Int\n"
            'source local_rows: LocalRow = postgres.table("local_rows")\n'
            "query downstream_b:\n"
            "    from JoinedInput\n"
            "    select:\n"
            "        id\n"
            "query downstream_c:\n"
            "    from downstream_b\n"
            "    select:\n"
            "        id\n"
            "query unsupported_join:\n"
            "    from JoinedInput\n"
            "    let local = local_rows\n"
            "    inner join local\n"
            "    select:\n"
            "        id\n"
        ),
        "b.pietto": (
            'from "c.pietto" import query joined_a as Public\nexport query Public\n'
        ),
        "c.pietto": (
            "shape CustomerRow:\n"
            "    id: Int\n"
            "    customer_key = unique(id)\n"
            "shape OrderRow:\n"
            "    id: Int\n"
            "    customer_id: Int\n"
            "    amount: Int | None\n"
            "    order_key = unique(id)\n"
            'source customers: CustomerRow = postgres.table("customers")\n'
            'source orders: OrderRow = postgres.table("orders")\n'
            'source opaque = postgres.table("opaque")\n'
            "query plain:\n"
            "    from orders\n"
            "    select:\n"
            "        id\n"
            "relationship customer_orders(customer: CustomerRow, orders: OrderRow):\n"
            "    customer.id == orders.customer_id\n"
            "query joined_a:\n"
            "    from customers\n"
            "    let order_input = orders\n"
            "    inner join order_input on customer_orders(customers, order_input)\n"
            "    select:\n"
            "        id\n"
            "query repeated_join:\n"
            "    from customers\n"
            "    let first_orders = orders\n"
            "    inner join first_orders on customer_orders(customers, first_orders)\n"
            "    let second_orders = orders\n"
            "    inner join second_orders on customer_orders(customers, second_orders)\n"
            "    select:\n"
            "        id\n"
            "query computed_orders:\n"
            "    from orders\n"
            "    select:\n"
            "        customer_id\n"
            "        adjusted = amount + 1\n"
            "query lineage_blocked_join:\n"
            "    from customers\n"
            "    let computed = computed_orders\n"
            "    inner join computed on customers.id == computed.customer_id\n"
            "    select:\n"
            "        id\n"
            "query unknown_child:\n"
            "    from opaque\n"
            "    select:\n"
            "        id\n"
            "export query joined_a\n"
        ),
    }


@pytest.fixture(scope="module")
def row_errors(
    tmp_path_factory: pytest.TempPathFactory,
) -> dict[str, tuple[tuple[str, str], ...]]:
    """Each FILTER_SOURCE query's `check --project` diagnostics before its
    `select:` (its from, let, join and where lines), as (code, message)."""
    files = _project_files()
    files["c.pietto"] += FILTER_SOURCE
    result = run(
        "check",
        "--project",
        project(tmp_path_factory.mktemp("filters"), files),
        "--format",
        "json",
    )
    assert result.code == 1 and result.err == b"", result
    owners: dict[int, str] = {}
    name = None
    for number, line in enumerate(files["c.pietto"].splitlines(), 1):
        if line.startswith("query "):
            name = line.removeprefix("query ").removesuffix(":")
        elif line == "    select:":
            name = None
        elif name is not None and name.startswith("where_"):
            owners[number] = name
    found: dict[str, tuple[tuple[str, str], ...]] = {
        name: () for name in owners.values()
    }
    for item in result.json["diagnostics"]:
        name = owners.get(item["location"]["line"])
        if item["location"]["path"] == "c.pietto" and name is not None:
            found[name] += ((item["code"], item["message"]),)
    return found


def test_generic_adapter_retains_exact_post_let_fields_lets_and_function_identity(
    row_errors: dict[str, tuple[tuple[str, str], ...]],
) -> None:
    # Base, target and binding reads, a let chain over a LEFT JOIN, and a
    # builtin call all resolve in the joined row and type as Bool.
    for name in (
        "where_base_qualified",
        "where_target_unqualified",
        "where_binding_qualified",
        "where_let_chain",
        "where_builtin_call",
    ):
        assert row_errors[name] == (), name


@pytest.mark.parametrize(
    ("name", "status"),
    (
        (
            "where_ambiguous",
            ("PIE-S2335", "Ambiguous field: id; write customers.id or purchase.id"),
        ),
        ("where_unknown_field", ("PIE-S2102", "Unknown field: missing")),
        ("where_projection_alias", ("PIE-S2102", "Unknown field: projected")),
        ("where_relation_name_fallback", ("PIE-S2102", "Unknown field: orders.amount")),
    ),
)
def test_where_visibility_blockers_remain_complete_and_fail_closed(
    row_errors: dict[str, tuple[tuple[str, str], ...]],
    name: str,
    status: tuple[str, str],
) -> None:
    # A select alias and the joined relation's own name are not visible to
    # where; an ambiguous bare name names both bindings.
    assert row_errors[name] == (status,)


@pytest.mark.parametrize(
    ("name", "code"),
    (
        (
            "where_invalid_operator",
            (
                "PIE-S2105",
                "Invalid operands for operator +: expected numeric operands; "
                "use `concat(...)` with `Text(n)` to join Text values",
            ),
        ),
        ("where_unknown_function", ("PIE-S2103", "Unknown function: not_a_builtin")),
        (
            "where_invalid_window_call",
            (
                "PIE-S2103",
                "Window function needs a `window` specification: row_number "
                "(write `row_number() window(order by ...)` in a SELECT item)",
            ),
        ),
    ),
)
def test_existing_kernel_and_invalid_window_behavior_remain_fail_closed(
    row_errors: dict[str, tuple[tuple[str, str], ...]],
    name: str,
    code: tuple[str, str],
) -> None:
    assert row_errors[name] == (code,)


def test_predicate_consumer_accepts_bool_and_rejects_only_known_non_bool(
    row_errors: dict[str, tuple[tuple[str, str], ...]],
) -> None:
    # A nullable comparison and IS [NOT] NULL over a LEFT JOIN are Bool.
    for name in (
        "where_nullable_comparison",
        "where_is_null",
        "where_is_not_null",
        "where_equality_no_refinement",
    ):
        assert row_errors[name] == (), name
    for name, way in (
        ("where_known_int", "purchase.customer_id != 0"),
        ("where_known_text", 'x != ""'),
    ):
        assert row_errors[name] == (
            (
                "PIE-S2202",
                "Expected Bool expression in where clause; a condition is a test: "
                f"write `{way}`",
            ),
        )
    # An unknown field's type is unknown, never a non-Bool.
    assert row_errors["where_unknown_field"] == (
        ("PIE-S2102", "Unknown field: missing"),
    )
    assert row_errors["where_aggregate"] == (
        (
            "PIE-S2308",
            "Aggregate sum() is not allowed in where clause; use it only as a direct aliased select projection; to test each group, select it under a name after `group by`, such as `total = sum(x)`, and write `having total > 0`",
        ),
    )


@pytest.mark.parametrize(
    ("joined_name", "body", "expected_code"),
    (
        (
            "where_target_unqualified",
            "    from rows\n    where amount > 0\n    select:\n        id\n",
            None,
        ),
        (
            "where_let_chain",
            "    from rows\n"
            "    let floor = 1\n"
            "    let adjusted = amount + floor\n"
            "    where adjusted > floor\n"
            "    select:\n"
            "        id\n",
            None,
        ),
        (
            "where_known_int",
            "    from rows\n    where id\n    select:\n        id\n",
            "PIE-S2202",
        ),
        (
            "where_unknown_field",
            "    from rows\n    where missing > 0\n    select:\n        id\n",
            "PIE-S2102",
        ),
        (
            "where_aggregate",
            "    from rows\n    where sum(amount) > 0\n    select:\n        id\n",
            "PIE-S2308",
        ),
    ),
)
def test_equivalent_single_input_where_decisions_remain_compatible(
    row_errors: dict[str, tuple[tuple[str, str], ...]],
    joined_name: str,
    body: str,
    expected_code: str | None,
) -> None:
    single = tuple(
        # The way after the refusal names the operand, which a JOIN qualifies.
        (item.code, item.message.split("; a condition is")[0])
        for item in check(
            SINGLE_INPUT_PREFIX + "query filtered:\n" + body,
            "single-input-where.pietto",
        ).diagnostics
    )
    assert tuple(code for code, _ in single) == (
        () if expected_code is None else (expected_code,)
    )
    joined = tuple(
        (code, message.split("; a condition is")[0])
        for code, message in row_errors[joined_name]
    )
    assert joined == single
