"""Relation-local `let` scopes, with and without JOIN inputs, through the
public CLI (`check`, `explain`, and `check --project`/`explain --project`).

The joined scalar namespaces, their reference resolutions and the single-file
let scopes have no public surface: these tests assert what they decide, the
diagnostics and the column types, on the same sources.
"""

from __future__ import annotations

import contextlib
import io
import json
from pathlib import Path
import re
from typing import Any

import pytest

from _pietto_semantic_expressions import analysis, diagnostics, error_codes
import pietto.cli as cli
from _pietto_ir_join_differential import PRIMARY_MAIN_SOURCE
from _pietto_ir_join_differential import _build
from collections.abc import MutableMapping
from dataclasses import FrozenInstanceError
from dataclasses import replace
from pietto._project import project_scalar_namespaces as scalar_namespaces
from pietto._project import project_scalar_references as scalar_references
from pietto._project.project_completed_semantics import (
    ProjectConcreteCompletedSemanticResult,
)
from pietto.ast_nodes import QueryDef
from pietto.ast_nodes import TableDef
from pietto.parser_api import parse_source
from pietto.semantic import SemanticResult
from pietto.semantic import analyze
from types import MappingProxyType
from typing import cast


# The relations of _pietto_ir_join_differential.PRIMARY_MAIN_SOURCE that the
# joined-let queries read.
BASE = """shape CustomerRow:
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
query returns_by_customer:
    from returns
    group by:
        customer_id
    select:
        customer_id
        total = sum(amount)
relationship orders_customer_unique_target(orders: OrderRow, customer: CustomerRow):
    orders.customer_id == customer.id
"""


LET_PREFIX = """
shape ProfileRow:
    id: Int
    label: Text
    profile_key = unique(id)
source profiles: ProfileRow = postgres.table("profiles")
relationship customer_profiles(customer: CustomerRow, profile: ProfileRow):
    customer.id == profile.id
"""

LET_SOURCE = (
    LET_PREFIX
    + """query let_chain_join:
    from orders
    let customer = customers
    left join customer on orders_customer_unique_target(orders, customer)
    let subtotal = amount + 1
    let doubled = subtotal + customer.id
    let maybe_customer = customer.id
    select:
        doubled_value = doubled
query let_call_join:
    from customers
    let profile = profiles
    inner join profile on customer_profiles(customers, profile)
    let normalized = lower(profile.label)
    let size = len(normalized)
    select:
        normalized_value = normalized
query no_let_join:
    from orders
    let customer = customers
    left join customer on orders_customer_unique_target(orders, customer)
    select:
        amount
query self_let_join:
    from orders
    let customer = customers
    left join customer on orders_customer_unique_target(orders, customer)
    let gross = gross + amount
    select:
        amount
query self_field_let_join:
    from orders
    let customer = customers
    left join customer on orders_customer_unique_target(orders, customer)
    let amount = amount + 1
    select:
        product_id
query forward_let_join:
    from orders
    let customer = customers
    left join customer on orders_customer_unique_target(orders, customer)
    let gross = net + amount
    let net = amount
    select:
        amount
query field_shadow_let_join:
    from orders
    let customer = customers
    left join customer on orders_customer_unique_target(orders, customer)
    let amount = product_id
    select:
        product_id
query ambiguous_field_shadow_let_join:
    from orders
    let customer = customers
    left join customer on orders_customer_unique_target(orders, customer)
    let id = amount
    select:
        product_id
query relation_shadow_let_join:
    from orders
    let customer = customers
    left join customer on orders_customer_unique_target(orders, customer)
    let customers = amount
    select:
        amount
query base_relation_shadow_let_join:
    from orders
    let customer = customers
    left join customer on orders_customer_unique_target(orders, customer)
    let orders = amount
    select:
        amount
query projection_collision_let_join:
    from orders
    let customer = customers
    left join customer on orders_customer_unique_target(orders, customer)
    let gross = amount + 1
    select:
        gross = amount
query direct_selected_let_join:
    from orders
    let customer = customers
    left join customer on orders_customer_unique_target(orders, customer)
    let gross = amount + 1
    select:
        gross
query projection_alias_leak_let_join:
    from orders
    let customer = customers
    left join customer on orders_customer_unique_target(orders, customer)
    let gross = later_alias + amount
    select:
        later_alias = amount
query qualified_let_join:
    from orders
    let customer = customers
    left join customer on orders_customer_unique_target(orders, customer)
    let gross = amount + 1
    let net = orders.gross
    select:
        amount
query aggregate_let_join:
    from orders
    let customer = customers
    left join customer on orders_customer_unique_target(orders, customer)
    let gross = sum(amount)
    select:
        amount
query unknown_function_let_join:
    from orders
    let customer = customers
    left join customer on orders_customer_unique_target(orders, customer)
    let gross = not_a_builtin(amount)
    select:
        amount
query unknown_then_reference_let_join:
    from orders
    let customer = customers
    left join customer on orders_customer_unique_target(orders, customer)
    let bad = not_a_builtin(amount)
    let later = bad + 1
    select:
        amount
query invalid_operator_let_join:
    from customers
    let profile = profiles
    inner join profile on customer_profiles(customers, profile)
    let bad = profile.label + 1
    select:
        id
query hidden_name_let_join:
    from customers
    let coarse_orders = orders_by_customer
    inner join coarse_orders on customers.id == coarse_orders.customer_id
    let coarse_returns = returns_by_customer
    inner join coarse_returns on coarse_orders.customer_id == coarse_returns.customer_id
    let order_count = 1
    select:
        order_count
query hidden_lookup_let_join:
    from customers
    let coarse_orders = orders_by_customer
    inner join coarse_orders on customers.id == coarse_orders.customer_id
    let coarse_returns = returns_by_customer
    inner join coarse_returns on coarse_orders.customer_id == coarse_returns.customer_id
    let leaked = orders_by_customer.order_count
    select:
        id
"""
)

EARLY_LET_SOURCES = {
    "duplicate_let_join": """query duplicate_let_join:
    from orders
    let customer = customers
    left join customer on orders_customer_unique_target(orders, customer)
    let gross = amount + 1
    let gross = amount - 1
    select:
        amount
""",
    "binding_shadow_let_join": """query binding_shadow_let_join:
    from orders
    let customer = customers
    left join customer on orders_customer_unique_target(orders, customer)
    let customer = amount
    select:
        amount
""",
}
SINGLE_INPUT_PREFIX = """shape Order:
    id: Int
    amount: Int | None
    product_id: Int
source orders: Order = postgres.table("orders")
"""


LET_QUERIES = {
    match.group(1): match.group(0)
    for match in re.finditer(r"^query (\w+):\n(?:    .*\n)+", LET_SOURCE, re.MULTILINE)
}


def _project_document(root: Path, command: str, source: str) -> dict[str, Any]:
    root.mkdir(parents=True, exist_ok=True)
    (root / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    (root / "main.pietto").write_text(source, encoding="utf-8")
    stdout = io.StringIO()
    with contextlib.redirect_stdout(stdout):
        cli.main([command, "--project", str(root), "--format", "json"])
    return json.loads(stdout.getvalue())


def _let_facts(root: Path, body: str) -> tuple[bool, list[tuple[str, str, int, int]]]:
    """`check --project` of BASE + LET_PREFIX + one query body: ok, and each
    diagnostic with its line counted from the body's first line."""
    document = _project_document(root, "check", BASE + LET_PREFIX + body)
    offset = (BASE + LET_PREFIX).count("\n")
    return document["ok"], [
        (
            item["code"],
            item["message"],
            item["location"]["line"] - offset,
            item["location"]["column"],
        )
        for item in document["diagnostics"]
    ]


def _columns(root: Path, body: str) -> dict[str, list[tuple[str, str, str]]]:
    """`explain --project`'s columns by relation, for BASE + LET_PREFIX + body."""
    document = _project_document(root, "explain", BASE + LET_PREFIX + body)
    assert document["ok"] is True, document["diagnostics"]
    return {
        relation["name"]: [
            (column["name"], column["type"]["name"], column["nullability"])
            for column in relation["columns"]
        ]
        for relation in document["relations"]
    }


def test_concrete_joined_let_queries_check_clean(tmp_path: Path) -> None:
    for name in ("let_chain_join", "let_call_join", "no_let_join"):
        assert _let_facts(tmp_path / name, LET_QUERIES[name]) == (True, [])


_LOOKUP = (
    "query lookup:\n"
    "    from orders\n"
    "    let customer = customers\n"
    "    left join customer on orders_customer_unique_target(orders, customer)\n"
    "{lets}"
    "    select:\n"
    "{select}"
)
_SUBTOTAL = "    let subtotal = amount + 1\n"


@pytest.mark.parametrize(
    ("lets", "select", "expected"),
    (
        (_SUBTOTAL, "        value = subtotal\n", (True, [])),
        (_SUBTOTAL, "        value = customer.id\n", (True, [])),
        (
            _SUBTOTAL,
            "        value = orders.subtotal\n",
            (False, [("PIE-S2102", "Unknown field: orders.subtotal", 7, 17)]),
        ),
        (
            _SUBTOTAL,
            "        value = customers.id\n",
            (False, [("PIE-S2102", "Unknown field: customers.id", 7, 17)]),
        ),
        (
            _SUBTOTAL,
            "        doubled_value = subtotal\n        value = doubled_value\n",
            (False, [("PIE-S2102", "Unknown field: doubled_value", 8, 17)]),
        ),
        (
            "    let subtotal = subtotal\n",
            "        amount\n",
            (
                False,
                [("PIE-S2330", "Let binding cannot reference itself: subtotal", 5, 20)],
            ),
        ),
        (
            _SUBTOTAL + "    let doubled = subtotal + 1\n",
            "        value = doubled\n",
            (True, []),
        ),
    ),
    ids=(
        "bare-let",
        "join-field",
        "qualified-let",
        "relation-fallback",
        "projection-alias",
        "current-binding",
        "prior-binding",
    ),
)
def test_post_let_lookup_keeps_bare_let_and_qualified_field_domains_distinct(
    tmp_path: Path,
    lets: str,
    select: str,
    expected: tuple[bool, list[tuple[str, str, int, int]]],
) -> None:
    """After the lets, a bare name reads a let and a qualified name a JOIN
    field; a let is never read qualified, a relation never by its raw name,
    a projection alias never by a later item, and a binding never by itself."""
    assert _let_facts(tmp_path, _LOOKUP.format(lets=lets, select=select)) == expected


def test_type_kernel_reuse_covers_chains_calls_and_left_null_extension(
    tmp_path: Path,
) -> None:
    columns = _columns(
        tmp_path,
        "query let_chain_join:\n"
        "    from orders\n"
        "    let customer = customers\n"
        "    left join customer on orders_customer_unique_target(orders, customer)\n"
        "    let subtotal = amount + 1\n"
        "    let doubled = subtotal + customer.id\n"
        "    let maybe_customer = customer.id\n"
        "    select:\n"
        "        subtotal_value = subtotal\n"
        "        doubled_value = doubled\n"
        "        maybe_customer_value = maybe_customer\n"
        "query let_call_join:\n"
        "    from customers\n"
        "    let profile = profiles\n"
        "    inner join profile on customer_profiles(customers, profile)\n"
        "    let normalized = lower(profile.label)\n"
        "    let size = len(normalized)\n"
        "    select:\n"
        "        normalized_value = normalized\n"
        "        size_value = size\n",
    )
    assert columns["let_chain_join"] == [
        ("subtotal_value", "Int", "unknown"),
        ("doubled_value", "Int", "unknown"),
        ("maybe_customer_value", "Int", "nullable"),
    ]
    assert columns["let_call_join"] == [
        ("normalized_value", "Text", "non_null"),
        ("size_value", "Int", "non_null"),
    ]


def test_duplicate_let_and_input_names_reject_before_join_namespaces(
    tmp_path: Path,
) -> None:
    assert _let_facts(tmp_path / "early", "".join(EARLY_LET_SOURCES.values())) == (
        False,
        [
            ("PIE-S2604", "Duplicate query local name: gross", 6, 5),
            ("PIE-S2604", "Duplicate query local name: customer", 13, 5),
        ],
    )
    assert [
        (item.code, item.message)
        for item in diagnostics(
            SINGLE_INPUT_PREFIX
            + "query comparison:\n    from orders\n    let gross = amount + 1\n"
            "    let gross = amount - 1\n    select amount\n"
        )
    ] == [("PIE-S2604", "Duplicate query local name: gross")]
    document = _project_document(
        tmp_path / "duplicate-row-local",
        "check",
        """shape Row:
    id: Int
    key: Int | None
    flag: Bool | None
source rows: Row = postgres.table("rows")
query result:
    from rows
    let a = id
    let a = key
    select:
        value = a
""",
    )
    assert document["ok"] is False
    assert [
        (
            item["code"],
            item["severity"],
            item["message"],
            item["location"]["path"],
            item["location"]["line"],
            item["location"]["column"],
            item["location"]["end_line"],
            item["location"]["end_column"],
            item.get("suggestion"),
        )
        for item in document["diagnostics"]
    ] == [
        (
            "PIE-S2604",
            "error",
            "Duplicate query local name: a",
            "main.pietto",
            9,
            5,
            9,
            16,
            None,
        )
    ]


@pytest.mark.parametrize(
    ("name", "expected"),
    (
        (
            "self_let_join",
            [("PIE-S2330", "Let binding cannot reference itself: gross", 5, 17)],
        ),
        (
            "forward_let_join",
            [("PIE-S2330", "Let binding cannot reference a later binding: net", 5, 17)],
        ),
        (
            "self_field_let_join",
            [
                ("PIE-S2329", "Let binding cannot shadow input field: amount", 5, 5),
                ("PIE-S2330", "Let binding cannot reference itself: amount", 5, 18),
            ],
        ),
    ),
)
def test_dependency_failures_publish_no_post_let_or_winner(
    tmp_path: Path, name: str, expected: list[tuple[str, str, int, int]]
) -> None:
    assert _let_facts(tmp_path, LET_QUERIES[name]) == (False, expected)


@pytest.mark.parametrize(
    ("name", "message"),
    (
        ("field_shadow_let_join", "Let binding cannot shadow input field: amount"),
        (
            "ambiguous_field_shadow_let_join",
            "Let binding cannot shadow input field: id",
        ),
        (
            "relation_shadow_let_join",
            "Let binding cannot shadow input relation: customers",
        ),
        (
            "base_relation_shadow_let_join",
            "Let binding cannot shadow input relation: orders",
        ),
    ),
)
def test_visible_fields_bindings_and_relation_names_all_block_shadowing(
    tmp_path: Path, name: str, message: str
) -> None:
    assert _let_facts(tmp_path, LET_QUERIES[name]) == (
        False,
        [("PIE-S2329", message, 5, 5)],
    )


def test_explicit_intermediate_fields_block_shadowing_and_raw_relation_qualifiers(
    tmp_path: Path,
) -> None:
    assert _let_facts(tmp_path / "name", LET_QUERIES["hidden_name_let_join"]) == (
        False,
        [("PIE-S2329", "Let binding cannot shadow input field: order_count", 7, 5)],
    )
    assert _let_facts(tmp_path / "lookup", LET_QUERIES["hidden_lookup_let_join"]) == (
        False,
        [("PIE-S2102", "Unknown field: orders_by_customer.order_count", 7, 18)],
    )


def test_projection_collision_alias_visibility_and_direct_selection_laws(
    tmp_path: Path,
) -> None:
    assert _let_facts(
        tmp_path / "collision", LET_QUERIES["projection_collision_let_join"]
    ) == (
        False,
        [
            (
                "PIE-S2329",
                "Let binding conflicts with projection output name: gross",
                5,
                5,
            )
        ],
    )
    direct = LET_QUERIES["direct_selected_let_join"]
    assert _let_facts(tmp_path / "direct", direct) == (True, [])
    assert _columns(tmp_path / "direct-columns", direct)[
        "direct_selected_let_join"
    ] == [("gross", "Int", "unknown")]
    assert _let_facts(
        tmp_path / "leak", LET_QUERIES["projection_alias_leak_let_join"]
    ) == (
        False,
        [("PIE-S2102", "Unknown field: later_alias", 5, 17)],
    )
    assert _let_facts(tmp_path / "qualified", LET_QUERIES["qualified_let_join"]) == (
        False,
        [("PIE-S2102", "Unknown field: orders.gross", 6, 15)],
    )


def test_existing_aggregate_and_kernel_diagnostics_are_retained(tmp_path: Path) -> None:
    assert _let_facts(tmp_path / "aggregate", LET_QUERIES["aggregate_let_join"]) == (
        False,
        [
            (
                "PIE-S2308",
                "Aggregate sum() is not allowed in let binding; use it only as a "
                "direct aliased select projection",
                5,
                17,
            )
        ],
    )
    assert _let_facts(
        tmp_path / "function", LET_QUERIES["unknown_function_let_join"]
    ) == (False, [("PIE-S2103", "Unknown function: not_a_builtin", 5, 17)])
    assert _let_facts(
        tmp_path / "operator", LET_QUERIES["invalid_operator_let_join"]
    ) == (
        False,
        [
            (
                "PIE-S2105",
                "Invalid operands for operator +: expected numeric operands; use "
                "`concat(...)` with `Text(n)` to join Text values",
                5,
                15,
            ),
            (
                "PIE-S2335",
                "Ambiguous field: id; write customers.id or profile.id",
                7,
                9,
            ),
        ],
    )


def test_prior_unknown_type_is_not_misclassified_as_forward_dependency(
    tmp_path: Path,
) -> None:
    """`later` reads `bad`, whose type is unknown: one PIE-S2103 at the call,
    no PIE-S2330 for the read."""
    assert _let_facts(tmp_path, LET_QUERIES["unknown_then_reference_let_join"]) == (
        False,
        [("PIE-S2103", "Unknown function: not_a_builtin", 5, 15)],
    )


_JOINED_LET_SOURCE = """shape T:
    id: Int
    t: Text
    t_key = unique(id)
shape O:
    oid: Int
    tid: Int
    o_key = unique(oid)
source src: T = postgres.table("src")
source oth: O = postgres.table("oth")
def lk(x: Text, p: Text) -> Bool | None: return x like p
def tnn(x: Text) -> Text: return x
def inl(x: Int | None) -> Int | None: return x
"""


def _joined_let_diagnostics(
    root: Path, queries: tuple[tuple[str, str], ...]
) -> list[tuple[str, str, int, int]]:
    document = _project_document(
        root,
        "check",
        _JOINED_LET_SOURCE
        + "".join(
            f"query {name}:\n    from src\n    let o = oth\n"
            f"    inner join o on o.tid == src.id\n{body}"
            for name, body in queries
        ),
    )
    offset = _JOINED_LET_SOURCE.count("\n")
    return [
        (
            item["code"],
            item["message"],
            item["location"]["line"] - offset,
            item["location"]["column"],
        )
        for item in document["diagnostics"]
    ]


_ESCAPE = (
    "Invalid operands for operator like: expected a pattern that does not end "
    "in the escape character ! (write !! for a literal !)"
)


def test_a_joined_let_name_bound_to_a_pattern_is_checked_as_the_pattern(
    tmp_path: Path,
) -> None:
    """A LIKE pattern read through a `let:` name of a relation with JOIN inputs
    is checked as the literal it is bound to, as without JOIN inputs, in a
    later binding, the WHERE, a SELECT item and a def argument: a pattern
    ending in an unpaired `!` is PIE-S2105 at the test. Before, it passed and
    emission wrote a pattern PostgreSQL rejects."""
    assert _joined_let_diagnostics(
        tmp_path,
        (
            (
                "in_let",
                '    let pp = "a!"\n    let m = src.t like pp\n    select:\n        id = src.id\n',
            ),
            (
                "in_where",
                '    let pp = "a!"\n    where src.t like pp\n    select:\n        id = src.id\n',
            ),
            (
                "in_select",
                '    let pp = "a!"\n    select:\n        id = src.id\n        m = src.t like pp\n',
            ),
            (
                "in_def",
                '    let pp = "a!"\n    where lk(src.t, pp)\n    select:\n        id = src.id\n',
            ),
            (
                "paired",
                '    let pp = "a!!"\n    where src.t like pp\n    select:\n        id = src.id\n',
            ),
        ),
    ) == [
        ("PIE-S2105", _ESCAPE, 6, 13),
        ("PIE-S2105", _ESCAPE, 14, 11),
        ("PIE-S2105", _ESCAPE, 24, 13),
        ("PIE-S2105", _ESCAPE, 30, 11),
    ]


def test_a_joined_null_binding_is_written_into_later_bindings(
    tmp_path: Path,
) -> None:
    """A `let:` binding of unknown type without an error of its own, such as
    `k = null`, and one that reads it, are written into a later binding's def
    argument and null test, as without JOIN inputs, so their errors are
    reported; the relation stays non-concrete, so it fails closed with
    PIE-S2333 when no binding has an error. Before, every relation here was
    PIE-S2333."""
    lets = "    let k = None\n    let w = coalesce(k, o.oid)\n"
    assert _joined_let_diagnostics(
        tmp_path,
        (
            ("unfit", f"{lets}    let v = tnn(w)\n    select:\n        x = v\n"),
            ("never", f"{lets}    let v = o.oid == k\n    select:\n        x = v\n"),
            ("closed", f"{lets}    select:\n        x = w\n"),
        ),
    ) == [
        (
            "PIE-S2395",
            "Invalid argument for def tnn at position 1 (x): expected Text, got Int",
            7,
            13,
        ),
        (
            "PIE-S2105",
            "Invalid operands for operator ==: comparison with null is never "
            "true; write `is None` instead",
            16,
            13,
        ),
        (
            "PIE-S2333",
            "Project relation semantic completion is unavailable: closed",
            19,
            1,
        ),
    ]


def test_a_joined_def_argument_reads_let_values_with_their_join_fields(
    tmp_path: Path,
) -> None:
    """With JOIN inputs, a def argument that reads a `let:` binding whose value
    reads a JOIN field and another binding is checked with the value written
    in, typed with the types of the fields it reads, as without JOIN inputs:
    in a SELECT item, a WHERE or a later binding it fits its `Int | None`
    parameter, and passed to a `Text` parameter it is PIE-S2395.
    Before, the value written in had no type for its JOIN field, so it was of
    unknown type and the relations but the WHERE one were PIE-S2333."""
    lets = "    let a = src.id\n    let c = a + o.oid\n"
    assert _joined_let_diagnostics(
        tmp_path,
        (
            ("selected", f"{lets}    select:\n        x = inl(c)\n"),
            (
                "filtered",
                f"{lets}    where inl(c) > 0\n    select:\n        x = o.oid\n",
            ),
            ("bound", f"{lets}    let d = inl(c)\n    select:\n        x = d\n"),
            ("unfit", f"{lets}    select:\n        x = tnn(c)\n"),
        ),
    ) == [
        (
            "PIE-S2395",
            "Invalid argument for def tnn at position 1 (x): expected Text, "
            "got Int of unknown nullability",
            34,
            13,
        )
    ]


def test_a_joined_def_argument_reads_join_fields_at_any_depth(
    tmp_path: Path,
) -> None:
    """A JOIN field the value of a `let:` binding reads below a part that is
    written as it is, as in `-o.oid`, `o.oid * 2`, `len(src.t)`, a condition
    or an `in` test, types that value as without JOIN inputs: a def argument
    that reads the binding fits its `Int | None` parameter, and passed to a
    `Text` parameter in a WHERE it is PIE-S2395. Before, such a value
    had no type: the relations whose argument fits but the WHERE one were
    PIE-S2333, and the unfit argument passed."""
    lets = "    let a = src.id\n"
    assert _joined_let_diagnostics(
        tmp_path,
        (
            (
                "negated",
                f"{lets}    let c = a + (-o.oid)\n    select:\n        x = inl(c)\n",
            ),
            (
                "scaled",
                f"{lets}    let c = a + o.oid * 2\n    let d = inl(c)\n"
                "    select:\n        x = d\n",
            ),
            (
                "called",
                f"{lets}    let c = a + len(src.t)\n    where inl(c) > 0\n"
                "    select:\n        x = o.oid\n",
            ),
            (
                "tested",
                f"{lets}    let c = a if not (o.oid in (1, 2)) else 0\n"
                "    select:\n        x = inl(c)\n",
            ),
            (
                "unfit",
                f"{lets}    let c = a + (-o.oid)\n    where tnn(c) is not None\n"
                "    select:\n        x = o.oid\n",
            ),
        ),
    ) == [
        (
            "PIE-S2395",
            "Invalid argument for def tnn at position 1 (x): expected Text, "
            "got Int of unknown nullability",
            41,
            11,
        )
    ]


def test_a_joined_read_of_a_null_binding_is_typed_where_it_stands(
    tmp_path: Path,
) -> None:
    """With JOIN inputs, a read of a binding bound to `null` takes its type
    from where it stands and a binding that reads one has the type of its
    value as written, as without JOIN inputs, so a later binding, SELECT item
    or WHERE that is ill-typed with those types reports its error: with
    `k = null` and `j = coalesce(k, 1)`, `d = len(j)` and `x = lower(j)` are
    PIE-S2104. Before, each relation here was a bare PIE-S2333."""
    lets = "    let k = None\n    let j = coalesce(k, 1)\n"
    assert _joined_let_diagnostics(
        tmp_path,
        (
            ("binding", f"{lets}    let d = len(j)\n    select:\n        x = o.oid\n"),
            ("selected", f"{lets}    select:\n        x = lower(j)\n"),
            (
                "filtered",
                '    let k = None\n    where coalesce(k, o.oid) == "a"\n    select:\n        x = o.oid\n',
            ),
        ),
    ) == [
        (
            "PIE-S2104",
            "Invalid argument type for function len at position 1: expected Text, "
            "got Int",
            7,
            13,
        ),
        (
            "PIE-S2104",
            "Invalid argument type for function lower at position 1: expected "
            "Text, got Int",
            17,
            13,
        ),
        (
            "PIE-S2105",
            "Invalid operands for operator ==: expected comparable operands",
            23,
            11,
        ),
    ]


@pytest.mark.parametrize(
    ("joined_name", "single_body"),
    (
        (
            "self_let_join",
            "    from orders\n    let gross = gross + amount\n    select:\n        amount\n",
        ),
        (
            "forward_let_join",
            "    from orders\n    let gross = net + amount\n    let net = amount\n    select:\n        amount\n",
        ),
        (
            "field_shadow_let_join",
            "    from orders\n    let amount = product_id\n    select:\n        product_id\n",
        ),
        (
            "base_relation_shadow_let_join",
            "    from orders\n    let orders = amount\n    select:\n        amount\n",
        ),
        (
            "projection_collision_let_join",
            "    from orders\n    let gross = amount + 1\n    select:\n        gross = amount\n",
        ),
        (
            "direct_selected_let_join",
            "    from orders\n    let gross = amount + 1\n    select:\n        gross\n",
        ),
        (
            "unknown_then_reference_let_join",
            "    from orders\n    let bad = not_a_builtin(amount)\n    let later = bad + 1\n    select:\n        amount\n",
        ),
    ),
)
def test_single_input_let_decisions_match_existing_semantics(
    tmp_path: Path, joined_name: str, single_body: str
) -> None:
    """A query with JOIN inputs decides each let as the same query on one input."""
    joined_ok, joined = _let_facts(tmp_path / "joined", LET_QUERIES[joined_name])
    single = _project_document(
        tmp_path / "single",
        "check",
        SINGLE_INPUT_PREFIX + "query comparison:\n" + single_body,
    )
    assert joined_ok is single["ok"]
    assert [(code, message) for code, message, _, _ in joined] == [
        (item["code"], item["message"]) for item in single["diagnostics"]
    ]


_LET_INPUT = """shape Order:
    id: Int
    customer_id: Int | None
shape Customer:
    id: Int
source orders: Order = postgres.table("orders")
source customers: Customer = postgres.table("customers")
query q:
    from orders
{lets}    inner join c on orders.customer_id == c.id
    select:
        x = orders.id
"""


@pytest.mark.parametrize(
    ("lets", "expected"),
    (
        ("    let c = nosuch\n", [("PIE-S2301", "Unknown relation: nosuch", 10, 13)]),
        (
            "    let c = later\n    let later = customers\n",
            [
                (
                    "PIE-S2330",
                    "Let binding cannot reference a later binding: later",
                    10,
                    13,
                )
            ],
        ),
        ("    let c = customers\n", []),
    ),
    ids=("unknown", "later", "known"),
)
def test_a_let_that_a_join_reads_names_a_relation(
    lets: str, expected: list[tuple[str, str, int, int]]
) -> None:
    """A later JOIN reads `c` as its input, so the value of `let c` names a
    relation, as `from` does: an unknown name is an unknown relation, at the
    value, not a misplaced row-value let (PIE-S2604)."""

    assert [
        (item.code, item.message, item.location.line, item.location.column)
        for item in diagnostics(_LET_INPUT.format(lets=lets))
    ] == expected


SOURCE_PREFIX = (
    "shape Order:\n"
    "    id: Int\n"
    "    amount: Int\n"
    "    tax: Int | None\n"
    "    status: Text\n"
    'source orders: Order = postgres.table("orders")\n'
)


def test_semantic_model_let_scopes_is_empty_for_relations_without_let() -> None:
    assert (
        diagnostics(
            SOURCE_PREFIX
            + "query plain_orders:\n    from orders\n    select:\n        amount\n"
        )
        == ()
    )


@pytest.mark.parametrize("keyword", ["table", "query"])
def test_table_and_query_let_scopes_store_clause_and_bindings(keyword: str) -> None:
    result = analysis(
        SOURCE_PREFIX + f"{keyword} enriched_orders:\n"
        "    from orders\n"
        "    let gross = amount + tax\n"
        "    select:\n"
        "        gross_value = gross\n"
    )

    assert [item.code for item in result.diagnostics if item.severity == "error"] == []
    assert (
        result.projection("gross_value", "enriched_orders").resolved_type.name == "Int"
    )


def test_source_ordered_bindings_and_value_types_are_preserved() -> None:
    result = analysis(
        SOURCE_PREFIX + "query enriched_orders:\n"
        "    from orders\n"
        "    let normalized = lower(trim(status))\n"
        "    let status_len = len(normalized)\n"
        "    let gross = amount + tax\n"
        "    select:\n"
        "        normalized_value = normalized\n"
        "        status_length = status_len\n"
        "        gross_value = gross\n"
    )

    assert [
        (name, facts.resolved_type.name)
        for name, facts in result.projections["enriched_orders"].items()
    ] == [
        ("normalized_value", "Text"),
        ("status_length", "Int"),
        ("gross_value", "Int"),
    ]


def test_binding_expression_value_types_remain_in_semantic_model() -> None:
    result = analysis(
        SOURCE_PREFIX + "query enriched_orders:\n"
        "    from orders\n"
        "    let gross = amount + tax\n"
        "    select:\n"
        "        gross_value = gross\n"
    )

    assert (
        result.projection("gross_value", "enriched_orders").resolved_type.name == "Int"
    )


def test_invalid_binding_names_are_excluded_from_admitted_value_types() -> None:
    codes = error_codes(
        SOURCE_PREFIX + "query enriched_orders:\n"
        "    from orders\n"
        "    let amount = tax\n"
        "    let orders = tax\n"
        "    select:\n"
        "        amount\n"
    )

    assert codes.count("PIE-S2329") == 2


def test_dependency_order_storage_is_deterministic() -> None:
    result = analysis(
        SOURCE_PREFIX + "query enriched_orders:\n"
        "    from orders\n"
        "    let normalized = lower(trim(status))\n"
        "    let status_len = len(normalized)\n"
        "    select:\n"
        "        status_length = status_len\n"
    )

    assert [item.code for item in result.diagnostics if item.severity == "error"] == []
    assert (
        result.projection("status_length", "enriched_orders").resolved_type.name
        == "Int"
    )


def test_pie_s2328_is_not_emitted_for_supported_row_level_let_relations() -> None:
    codes = error_codes(
        SOURCE_PREFIX
        + "table enriched_orders:\n"
        + "    from orders\n"
        + "    let gross = amount + tax\n"
        + "    select:\n"
        + "        gross_value = gross\n"
        + "query filtered_orders:\n"
        + "    from orders\n"
        + "    let net = amount - tax\n"
        + "    select:\n"
        + "        net_value = net\n"
    )

    assert codes.count("PIE-S2328") == 0


def _joined_namespaces(
    completed: ProjectConcreteCompletedSemanticResult,
    name: str,
) -> scalar_namespaces.ProjectJoinedLetNamespaceResult:
    matches = tuple(
        readiness.namespaces
        for readiness in completed.effective_outputs.current_readiness
        if readiness.namespaces.binding_environment.ledger.owner.definition.name == name
    )
    assert len(matches) == 1
    result = matches[0]
    assert any(
        result.binding_environment.region is region
        for region in completed.effective_outputs.current_regions
    )
    return result


@pytest.fixture(scope="module")
def environments(
    tmp_path_factory: pytest.TempPathFactory,
) -> dict[str, scalar_namespaces.ProjectJoinedLetNamespaceResult]:
    _, completed, _, _ = _build(
        tmp_path_factory.mktemp("joined-let-scopes") / "project",
        PRIMARY_MAIN_SOURCE + LET_SOURCE,
        reverse_creation=False,
    )
    names = tuple(
        line.removeprefix("query ").removesuffix(":")
        for line in LET_SOURCE.splitlines()
        if line.startswith("query ")
    )
    return {name: _joined_namespaces(completed, name) for name in names}


def _analyze(
    environments: dict[str, scalar_namespaces.ProjectJoinedLetNamespaceResult],
    name: str,
) -> scalar_namespaces.ProjectJoinedLetNamespaceResult:
    return environments[name]


def test_namespace_chain_retains_exact_root_occurrences_and_prefixes(
    environments: dict[str, scalar_namespaces.ProjectJoinedLetNamespaceResult],
) -> None:
    environment = environments["let_chain_join"].binding_environment
    result = _analyze(environments, "let_chain_join")
    assert type(result) is scalar_namespaces.ProjectConcreteJoinedLetNamespaces
    definition = cast(QueryDef, environment.ledger.owner.definition)
    assert definition.let_clause is not None
    assert result.binding_environment is environment
    assert result.post_join_input.binding_environment is environment
    assert result.post_join_input.bindings is environment.bindings
    assert result.post_join_input.visible_fields is environment.visible_fields
    assert result.post_join_input.hidden_fields is environment.hidden_fields
    assert result.post_join_input.let_values == ()
    assert result.post_join_input.projection_aliases == ()
    assert all(
        occurrence.binding is binding
        and occurrence.owner is environment.ledger.owner
        and occurrence.source_ordinal == ordinal
        for ordinal, (occurrence, binding) in enumerate(
            zip(
                result.occurrences,
                definition.let_clause.bindings,
                strict=True,
            )
        )
    )
    assert tuple(
        tuple(value.occurrence.binding.name for value in namespace.let_values)
        for namespace in result.binding_namespaces
    ) == ((), ("subtotal",), ("subtotal", "doubled"))
    assert tuple(value.occurrence.binding.name for value in result.values) == (
        "subtotal",
        "doubled",
        "maybe_customer",
    )
    assert result.post_let.let_values is result.values
    assert result.post_let.projection_aliases == ()
    assert all(
        value.namespace is result.binding_namespaces[position]
        for position, value in enumerate(result.values)
    )
    for value in result.values:
        leaves = scalar_references.scalar_field_reference_leaves(
            value.occurrence.expression
        )
        assert len(value.resolutions) == len(leaves)
        for resolution, leaf in zip(value.resolutions, leaves, strict=True):
            assert resolution.reference.expression is leaf
            assert resolution.reference.environment is environment.scalar_environment
            assert resolution.target is not None
            assert value.value_types[leaf] is resolution.target.value_type
            if isinstance(
                resolution, scalar_namespaces.ProjectJoinedLetReferenceResolution
            ):
                assert resolution.namespace is value.namespace
                assert any(
                    resolution.target is earlier
                    for earlier in value.namespace.let_values
                )
    with pytest.raises(FrozenInstanceError):
        setattr(
            result.post_let,
            "stage",
            scalar_namespaces.ProjectScalarNamespaceStage.POST_JOIN_INPUT,
        )

    no_let = _analyze(environments, "no_let_join")
    assert type(no_let) is scalar_namespaces.ProjectConcreteJoinedLetNamespaces
    assert no_let.occurrences == ()
    assert no_let.binding_namespaces == ()
    assert no_let.post_let.let_values == ()


def test_retained_let_resolutions_are_complete_and_validation_does_not_resolve(
    environments: dict[str, scalar_namespaces.ProjectJoinedLetNamespaceResult],
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    result = _analyze(environments, "let_chain_join")
    assert isinstance(result, scalar_namespaces.ProjectConcreteJoinedLetNamespaces)
    value = result.values[1]
    assert len(value.resolutions) == 2

    def forbidden(*args, **kwargs):
        raise AssertionError("Retention checks must not resolve or infer")

    monkeypatch.setattr(
        scalar_namespaces, "resolve_project_joined_namespace_reference", forbidden
    )
    monkeypatch.setattr(scalar_namespaces, "infer_row_expression", forbidden)
    copied = replace(value)
    assert copied.resolutions is value.resolutions
    for resolutions in (
        (),
        value.resolutions[:1],
        tuple(reversed(value.resolutions)),
        (value.resolutions[0], value.resolutions[0]),
        result.values[0].resolutions,
    ):
        with pytest.raises(ValueError):
            replace(value, resolutions=resolutions)


def test_semantic_model_let_scope_mappings_are_read_only() -> None:
    relation, semantic = _analyze_relation(
        "query enriched_orders:\n"
        "    from orders\n"
        "    let gross = amount + tax\n"
        "    select:\n"
        "        gross_value = gross\n"
    )

    scope = semantic.model.let_scopes[relation]
    assert isinstance(semantic.model.let_scopes, MappingProxyType)
    assert isinstance(scope.value_types, MappingProxyType)

    with pytest.raises(TypeError):
        cast(MutableMapping[object, object], semantic.model.let_scopes)[object()] = (
            object()
        )
    with pytest.raises(TypeError):
        cast(MutableMapping[str, object], scope.value_types)["other"] = object()


def _analyze_relation(source: str) -> tuple[TableDef | QueryDef, SemanticResult]:
    result = parse_source(SOURCE_PREFIX + source, path="let_model.pietto")
    assert result.diagnostics == ()
    assert result.ast is not None
    semantic = analyze(result.ast)
    # Semantic facts describe the analyzed script, where each modern
    # `let name = expression` declaration is normalized into the let clause.
    assert semantic.script is not None
    relation = cast(TableDef | QueryDef, semantic.script.definitions[-1])
    return relation, semantic
