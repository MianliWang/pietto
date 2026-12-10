from __future__ import annotations

from dataclasses import replace
from pathlib import Path

import pytest

from pietto._project import check as project_check
from pietto._project import project_grain
from pietto._project import project_ir_joins as joins
from pietto._project import project_ir_relational_properties as relational
from pietto._project import project_multifact as multifact
from pietto._project import project_relationship_uses as relationship_uses
from pietto._project import project_row_keys, project_value_fds
from pietto._project.model import build_empty_project_semantic_result
from pietto._project.project_ir import ProjectIRSnapshotScope
from pietto._project.project_ir_composition import build_project_ir_project_plan
from pietto._project.project_ir_construction import ProjectIRAllocationState
from pietto._project.project_ir_evaluation_context import (
    build_project_ir_evaluation_context_stage,
)
from pietto._project.project_ir_verification import verify_project_ir_stage


def _source() -> str:
    return """shape CustomerRow:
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
query windowed:
    from orders
    select:
        id
        ranking = row_number() window(order by id)
relationship customer_orders_raw(customer: CustomerRow, order: OrderRow):
    customer.id == order.customer_id
query missing_fact_join:
    from orders_by_customer
    let reasons = returns_by_customer_reason
    inner join reasons on orders_by_customer.customer_id == reasons.customer_id
    select:
        customer_id = orders_by_customer.customer_id
query joined_aggregate_text:
    from customers
    let raw_orders = orders
    inner join raw_orders on customer_orders_raw(customers, raw_orders)
    select:
        total = count()
"""


def _build(root: Path) -> multifact.ProjectMultiFactAnalysis:
    root.mkdir(parents=True, exist_ok=True)
    (root / "pietto.toml").write_text(
        'schema_version = 2\n\n[sources]\ninclude = ["*.pietto"]\n',
        encoding="utf-8",
    )
    (root / "main.pietto").write_text(_source(), encoding="utf-8")
    parsed = project_check.check_project_parse_only(root)
    assert parsed.ok, parsed.diagnostics
    semantic = build_empty_project_semantic_result(parsed)
    keys = project_row_keys.build_project_row_keys(semantic)
    value_fds = project_value_fds.build_project_value_fds(keys)
    semantic_facts = semantic.module_semantic_facts
    attribution = semantic.module_attribution_facts
    assert semantic_facts is not None and attribution is not None
    plan = build_project_ir_project_plan(
        semantic_facts=semantic_facts,
        attribution=attribution,
        allocation=ProjectIRAllocationState(scope=ProjectIRSnapshotScope()),
    )
    evaluation = build_project_ir_evaluation_context_stage(plan)
    origins = project_grain.build_project_grain_origins(value_fds, evaluation)
    verified = verify_project_ir_stage(evaluation)
    base_properties = relational.build_project_ir_relational_property_stage(
        origins, verified
    )
    use_set = relationship_uses.build_project_relationship_uses(
        semantic, base_properties
    )
    join_stage = joins.build_project_ir_join_region(
        base_plan=plan,
        base_relational=base_properties,
        uses=use_set,
        allocation=plan.ending_allocation,
    )
    return multifact.build_project_multifact_analysis(
        evaluation=evaluation,
        base_relational=base_properties,
        join_regions=join_stage,
    )


@pytest.fixture(scope="module")
def built(
    tmp_path_factory: pytest.TempPathFactory,
) -> multifact.ProjectMultiFactAnalysis:
    return _build(tmp_path_factory.mktemp("p62s12"))


def _fact(
    built: multifact.ProjectMultiFactAnalysis, owner: str, output: str
) -> multifact.ProjectAggregateFactOccurrence:
    matches = tuple(
        fact
        for fact in built.facts
        if fact.context.semantic_facts.owner.definition.name == owner
        and fact.aggregate_result.output_name == output
    )
    assert len(matches) == 1
    return matches[0]


def test_carriers_reject_detached_fact_and_locality_authority(
    built: multifact.ProjectMultiFactAnalysis,
) -> None:
    fact = _fact(built, "orders_by_customer", "total")
    with pytest.raises(ValueError, match="selected output"):
        replace(fact, selected_output_ordinal=fact.selected_output_ordinal + 1)
    (home,) = (item for item in built.home_localities if item.fact is fact)
    other = _fact(built, "orders_by_customer", "order_count")
    with pytest.raises(ValueError, match="exact fact result authority"):
        replace(home, home_field=other.home_field)
    with pytest.raises(ValueError, match="context facts index"):
        replace(built, facts_by_context={})
