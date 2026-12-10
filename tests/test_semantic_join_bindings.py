"""A project query's JOIN bindings, as `check --project` reads a select item
that refers to them: a qualified name by its binding's name only (not the
relation's), a bare name where one binding has the field, an ambiguity where
two do, and each binding of a repeated or intermediate relation on its own."""

from __future__ import annotations

from pathlib import Path

import pytest

from _pietto_project_check import _check
from dataclasses import dataclass, replace
from _pietto_ir_join_differential import PRIMARY_MAIN_SOURCE, _build
from pietto._project import project_query_block as query_blocks
from pietto._project import project_scalar_bindings as scalar_bindings
from pietto._project import project_scalar_references as scalar_references
from pietto._project.module_carrier import ProjectCompilationMode
from pietto._project.project_ir_construction import (
    ProjectIRConcreteSingleRelationFragment,
)
from pietto._project.project_current_joins import ProjectCurrentJoinRegion
from pietto._project.project_completed_semantics import (
    ProjectConcreteCompletedSemanticResult,
)
from pietto.ast_nodes import DottedNameExpr, Span


_BASE = """shape CustomerRow:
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
    amount: Int | None
    return_key = unique(id)
shape ProfileRow:
    id: Int
    label: Text
    profile_key = unique(id)
source customers: CustomerRow = postgres.table("customers")
source orders: OrderRow = postgres.table("orders")
source returns: ReturnRow = postgres.table("returns")
source profiles: ProfileRow = postgres.table("profiles")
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
relationship orders_customer(orders: OrderRow, customer: CustomerRow):
    orders.customer_id == customer.id
relationship customer_profiles(customer: CustomerRow, profile: ProfileRow):
    customer.id == profile.id
"""
_HEADS = {
    "direct": "    from orders\n    let customer = customers\n"
    "    left join customer on orders_customer(orders, customer)\n",
    "profile": "    from customers\n    let profile = profiles\n"
    "    inner join profile on customer_profiles(customers, profile)\n",
    "multihop": "    from customers\n    let coarse_orders = orders_by_customer\n"
    "    inner join coarse_orders on customers.id == coarse_orders.customer_id\n"
    "    let coarse_returns = returns_by_customer\n"
    "    inner join coarse_returns on coarse_orders.customer_id == coarse_returns.customer_id\n",
    "repeated": "    from customers\n    let first_orders = orders_by_customer\n"
    "    inner join first_orders on customers.id == first_orders.customer_id\n"
    "    let second_orders = orders_by_customer\n"
    "    inner join second_orders on customers.id == second_orders.customer_id\n",
}
_QUERY_LINE = _BASE.count("\n") + 1


def _project(head: str, expression: str) -> str:
    return _BASE + f"query q:\n{_HEADS[head]}    select:\n        x = {expression}\n"


def _at(head: str, code: str, message: str) -> list[tuple[str, str, int, int, str]]:
    """The one diagnostic at select item x of query q."""
    return [
        (code, "main.pietto", _QUERY_LINE + _HEADS[head].count("\n") + 2, 13, message)
    ]


def _unknown(head: str, name: str) -> list[tuple[str, str, int, int, str]]:
    return _at(head, "PIE-S2102", f"Unknown field: {name}")


def _ambiguous(
    head: str, name: str, first: str, second: str
) -> list[tuple[str, str, int, int, str]]:
    message = f"Ambiguous field: {name}; write {first}.{name} or {second}.{name}"
    return _at(head, "PIE-S2335", message)


_EXPECTED = {
    ("direct", "customer.id"): [],
    ("direct", "orders.product_id"): [],
    ("direct", "product_id"): [],
    ("direct", "orders.customer_id + customer.id"): [],
    ("direct", "missing.id"): _unknown("direct", "missing.id"),
    ("direct", "customer.missing"): _unknown("direct", "customer.missing"),
    ("direct", "customers.id"): _unknown("direct", "customers.id"),
    ("direct", "customer.nested.id"): _unknown("direct", "customer.nested.id"),
    ("direct", "missing"): _unknown("direct", "missing"),
    ("direct", "id"): _ambiguous("direct", "id", "orders", "customer"),
    ("profile", "len(profile.label)"): [],
    ("profile", "not_a_builtin(profile.label)"): _at(
        "profile", "PIE-S2103", "Unknown function: not_a_builtin"
    ),
    ("multihop", "order_count"): [],
    ("multihop", "coarse_orders.order_count"): [],
    ("multihop", "coarse_returns.customer_id"): [],
    ("multihop", "orders_by_customer.order_count"): _unknown(
        "multihop", "orders_by_customer.order_count"
    ),
    ("multihop", "customer_id"): _ambiguous(
        "multihop", "customer_id", "coarse_orders", "coarse_returns"
    ),
    ("repeated", "first_orders.total"): [],
    ("repeated", "second_orders.total"): [],
    ("repeated", "total"): _ambiguous(
        "repeated", "total", "first_orders", "second_orders"
    ),
}


@pytest.mark.parametrize(("head", "expression"), tuple(_EXPECTED))
def test_a_select_item_reads_the_join_bindings_by_their_names(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], head: str, expression: str
) -> None:
    files = {"main.pietto": _project(head, expression)}
    assert _check(tmp_path, capsys, files) == _EXPECTED[head, expression]


PROFILE_SOURCE = """
shape ProfileRow:
    id: Int
    label: Text
    profile_key = unique(id)
source profiles: ProfileRow = postgres.table("profiles")
relationship customer_profiles(customer: CustomerRow, profile: ProfileRow):
    customer.id == profile.id
query profile_join:
    from customers
    let profile = profiles
    inner join profile on customer_profiles(customers, profile)
    select:
        id
"""


@dataclass(frozen=True, slots=True)
class _Built:
    direct: scalar_bindings.ProjectJoinedScalarBindingEnvironment
    multihop: scalar_bindings.ProjectJoinedScalarBindingEnvironment
    repeated: scalar_bindings.ProjectJoinedScalarBindingEnvironment
    profile: scalar_bindings.ProjectJoinedScalarBindingEnvironment
    ordinary: scalar_references.ProjectConcreteScalarEnvironment
    foreign_profile: scalar_bindings.ProjectJoinedScalarBindingEnvironment


def _span(column: int) -> Span:
    return Span(
        path="slice4.pietto",
        line=1,
        column=column,
        end_line=1,
        end_column=column + 1,
    )


def _joined_environment(
    completed: ProjectConcreteCompletedSemanticResult,
    name: str,
) -> scalar_bindings.ProjectJoinedScalarBindingEnvironment:
    matches = tuple(
        readiness.namespaces.binding_environment
        for readiness in completed.effective_outputs.current_readiness
        if readiness.namespaces.binding_environment.ledger.owner.definition.name == name
    )
    assert len(matches) == 1
    environment = matches[0]
    assert isinstance(environment.region, ProjectCurrentJoinRegion)
    assert any(
        environment.region is region
        for region in completed.effective_outputs.current_regions
    )
    return environment


@pytest.fixture(scope="module")
def built(tmp_path_factory: pytest.TempPathFactory) -> _Built:
    _, completed, _, _ = _build(
        tmp_path_factory.mktemp("joined-bindings") / "project",
        PRIMARY_MAIN_SOURCE + PROFILE_SOURCE,
        reverse_creation=False,
    )
    fragments = tuple(
        fragment
        for fragment in completed.completion.plan.fragments
        if type(fragment) is ProjectIRConcreteSingleRelationFragment
        and fragment.semantic_facts.owner.definition.name == "orders_by_customer"
    )
    assert len(fragments) == 1
    ordinary_query_block = query_blocks.build_project_query_block_from_relation(
        compilation_mode=ProjectCompilationMode.EXPLICIT_MODULES,
        owner=fragments[0].semantic_facts.owner,
        fragment=fragments[0],
    )
    assert type(ordinary_query_block) is query_blocks.ProjectConcreteQueryBlock
    ordinary = scalar_references.build_project_scalar_environment(ordinary_query_block)
    assert type(ordinary) is scalar_references.ProjectConcreteScalarEnvironment
    _, foreign, _, _ = _build(
        tmp_path_factory.mktemp("foreign-joined-bindings") / "project",
        PRIMARY_MAIN_SOURCE.split("query orders_by_customer:", 1)[0] + PROFILE_SOURCE,
        reverse_creation=False,
    )
    return _Built(
        direct=_joined_environment(completed, "unique_target_left"),
        multihop=_joined_environment(completed, "multihop_join"),
        repeated=_joined_environment(completed, "reused_join"),
        profile=_joined_environment(completed, "profile_join"),
        ordinary=ordinary,
        foreign_profile=_joined_environment(foreign, "profile_join"),
    )


def _binding(
    environment: scalar_bindings.ProjectJoinedScalarBindingEnvironment,
    name: str,
) -> scalar_bindings.ProjectVisibleJoinedBinding:
    matches = tuple(
        binding for binding in environment.bindings if binding.binding.name == name
    )
    assert len(matches) == 1
    return matches[0]


def test_joined_binding_scope_rejects_ordinary_and_foreign_roots(built: _Built) -> None:
    with pytest.raises(TypeError, match="verified joined row source"):
        scalar_bindings.build_project_joined_scalar_binding_environment(built.ordinary)
    local, foreign = built.profile, built.foreign_profile
    assert local.region is not foreign.region
    expression = DottedNameExpr(span=_span(60), parts=("profile", "label"))
    reference = scalar_references.ProjectScalarReferenceOccurrence(
        environment=foreign.scalar_environment, expression=expression
    )
    with pytest.raises(ValueError, match="same-root"):
        scalar_bindings.resolve_project_joined_scalar_reference(local, reference)
    with pytest.raises(ValueError, match="exact base and condition roots"):
        replace(local.row_source, region=foreign.region)
    with pytest.raises(ValueError, match="JOIN provenance"):
        replace(
            _binding(local, "profile"),
            introduction_use=_binding(foreign, "profile").introduction_use,
        )
