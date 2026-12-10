//! `tests/test_semantic_aggregate_facts.py`: the per-aggregate fact catalog of the multi-fact
//! analysis (`project_multifact`), read from the completed semantics of the file's project.

use std::sync::Arc;

use pietto_project_core::_project::model::ProjectAnyAggregateResultFact;
use pietto_project_core::_project::project_multifact::{
    ProjectAggregateFactOccurrence, ProjectMultiFactAnalysis,
};

use crate::forge::{Project, py_panic};

/// `_source()`.
const SOURCE: &str = "shape CustomerRow:\n    id: Int\n    customer_key = unique(id)\nshape OrderRow:\n    id: Int\n    customer_id: Int\n    product_id: Int\n    amount: Int | None\n    order_key = unique(id)\nshape ReturnRow:\n    id: Int\n    customer_id: Int\n    reason_id: Int\n    amount: Int | None\n    return_key = unique(id)\nsource customers: CustomerRow = postgres.table(\"customers\")\nsource orders: OrderRow = postgres.table(\"orders\")\nsource returns: ReturnRow = postgres.table(\"returns\")\nquery orders_by_customer:\n    from orders\n    group by:\n        customer_id\n    select:\n        customer_id\n        total = sum(amount)\n        order_count = count()\nquery orders_by_customer_copy:\n    from orders\n    group by:\n        customer_id\n    select:\n        customer_id\n        total = sum(amount)\nquery orders_by_customer_product:\n    from orders\n    group by:\n        customer_id\n        product_id\n    select:\n        customer_id\n        product_id\n        total = sum(amount)\nquery returns_by_customer:\n    from returns\n    group by:\n        customer_id\n    select:\n        customer_id\n        total = sum(amount)\nquery returns_by_customer_reason:\n    from returns\n    group by:\n        customer_id\n        reason_id\n    select:\n        customer_id\n        reason_id\n        return_count = count()\nquery global_orders:\n    from orders\n    select:\n        total = count()\nquery global_returns:\n    from returns\n    select:\n        total = count()\nquery windowed:\n    from orders\n    select:\n        id\n        ranking = row_number() window(order by id)\nrelationship customer_orders_raw(customer: CustomerRow, order: OrderRow):\n    customer.id == order.customer_id\nquery missing_fact_join:\n    from orders_by_customer\n    let reasons = returns_by_customer_reason\n    inner join reasons on orders_by_customer.customer_id == reasons.customer_id\n    select:\n        customer_id = orders_by_customer.customer_id\nquery joined_aggregate_text:\n    from customers\n    let raw_orders = orders\n    inner join raw_orders on customer_orders_raw(customers, raw_orders)\n    select:\n        total = count()\n";

/// `_build(root)`: the analysis the completed semantics verified (`verify_project_phase62`'s
/// root is `build_project_multifact_analysis` over the same stages).
fn built() -> (pietto_ast::ast_nodes::Ast, Arc<ProjectMultiFactAnalysis>) {
    let project = Project::new(
        "agg_facts",
        &[
            (
                "pietto.toml",
                "schema_version = 2\n\n[sources]\ninclude = [\"*.pietto\"]\n",
            ),
            ("main.pietto", SOURCE),
        ],
    );
    let (stages, completed) = project.completed();
    (stages.ast, Arc::clone(&completed.verification.root))
}

fn output_name(fact: &ProjectAnyAggregateResultFact) -> &str {
    match fact {
        ProjectAnyAggregateResultFact::ProjectAggregateResultFact(fact) => &fact.output_name,
        ProjectAnyAggregateResultFact::ProjectAggregateCompositionResultFact(fact) => {
            &fact.output_name
        }
    }
}

/// `_fact(built, owner, output)`.
fn fact(
    built: &ProjectMultiFactAnalysis,
    owner: &str,
    output: &str,
) -> Arc<ProjectAggregateFactOccurrence> {
    let matches: Vec<_> = (built.facts.iter())
        .filter(|fact| {
            fact.context.semantic_facts.owner.identity.declared_name == owner
                && output_name(&fact.aggregate_result) == output
        })
        .cloned()
        .collect();
    assert_eq!(matches.len(), 1, "{owner}.{output}");
    Arc::clone(&matches[0])
}

/// tests/test_semantic_aggregate_facts.py::test_carriers_reject_detached_fact_and_locality_authority
#[test]
fn test_carriers_reject_detached_fact_and_locality_authority() {
    let (_ast, built) = built();
    let total = fact(&built, "orders_by_customer", "total");
    let shifted = ProjectAggregateFactOccurrence {
        selected_output_ordinal: total.selected_output_ordinal + 1,
        ..(*total).clone()
    };
    assert_py_err!(
        py_panic(|| shifted.__post_init__()),
        ValueError,
        "selected output"
    );
    let homes: Vec<_> = (built.home_localities.iter())
        .filter(|item| Arc::ptr_eq(&item.fact, &total))
        .collect();
    let [home] = &homes[..] else {
        panic!("one home locality")
    };
    let other = fact(&built, "orders_by_customer", "order_count");
    let detached =
        pietto_project_core::_project::project_multifact::ProjectAggregateFactHomeLocality {
            home_field: Arc::clone(&other.home_field),
            ..(***home).clone()
        };
    assert_py_err!(
        py_panic(|| detached.__post_init__()),
        ValueError,
        "exact fact result authority"
    );
    let unindexed = ProjectMultiFactAnalysis {
        facts_by_context: Default::default(),
        ..(*built).clone()
    };
    assert_py_err!(
        py_panic(|| unindexed.__post_init__()),
        ValueError,
        "context facts index"
    );
}
