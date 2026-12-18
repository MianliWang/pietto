//! `tests/test_semantic_join_bindings.py`: joined scalar binding environments and their roots.

use std::sync::Arc;

use pietto_ast::ast_nodes::{DottedNameExpr, Span};
use pietto_project_core::_project::module_carrier::ProjectCompilationMode;
use pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult;
use pietto_project_core::_project::project_ir_construction::ProjectIRSingleRelationFragment;
use pietto_project_core::_project::project_query_block::{
    ProjectCurrentJoinedRowSource, ProjectQueryBlockConstructionResult,
    build_project_query_block_from_relation,
};
use pietto_project_core::_project::project_scalar_bindings::{
    ProjectJoinedScalarBindingEnvironment, ProjectVisibleJoinedBinding,
    build_project_joined_scalar_binding_environment, resolve_project_joined_scalar_reference,
};
use pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedLetNamespaceResult;
use pietto_project_core::_project::project_scalar_references::{
    ProjectScalarEnvironment, ProjectScalarReferenceOccurrence, build_project_scalar_environment,
};
use pietto_project_core::py::{
    NameExprOrDottedNameExpr,
    ProjectConcreteJoinedRowSemanticsOrProjectNonConcreteJoinedRowSemanticsEtc7d2e43 as Readiness,
};

use crate::forge::{Project, Stages, py_panic};

const PRIMARY_MAIN_SOURCE: &str = "shape CustomerRow:\n    id: Int\n    customer_key = unique(id)\nshape OrderRow:\n    id: Int\n    customer_id: Int\n    product_id: Int\n    amount: Int | None\n    order_key = unique(id)\nshape ReturnRow:\n    id: Int\n    customer_id: Int\n    reason_id: Int\n    amount: Int | None\n    return_key = unique(id)\nsource customers: CustomerRow = postgres.table(\"customers\")\nsource orders: OrderRow = postgres.table(\"orders\")\nsource returns: ReturnRow = postgres.table(\"returns\")\nquery orders_by_customer:\n    from orders\n    group by:\n        customer_id\n    select:\n        customer_id\n        total = sum(amount)\n        order_count = count()\nquery orders_by_customer_copy:\n    from orders\n    group by:\n        customer_id\n    select:\n        customer_id\n        total = sum(amount)\nquery orders_by_customer_product:\n    from orders\n    group by:\n        customer_id\n        product_id\n    select:\n        customer_id\n        product_id\n        total = sum(amount)\nquery returns_by_customer:\n    from returns\n    group by:\n        customer_id\n    select:\n        customer_id\n        total = sum(amount)\nquery returns_by_customer_reason:\n    from returns\n    group by:\n        customer_id\n        reason_id\n    select:\n        customer_id\n        reason_id\n        return_count = count()\nquery global_orders:\n    from orders\n    select:\n        total = count()\nquery global_returns:\n    from returns\n    select:\n        total = count()\nrelationship customer_orders_raw(customer: CustomerRow, orders: OrderRow):\n    customer.id == orders.customer_id\nrelationship orders_customer_unique_target(orders: OrderRow, customer: CustomerRow):\n    orders.customer_id == customer.id\nrelationship nullable_amounts(orders: OrderRow, returns: ReturnRow):\n    orders.amount == returns.amount\nrelationship composite_raw(orders: OrderRow, returns: ReturnRow):\n    orders.customer_id == returns.customer_id and orders.product_id == returns.reason_id\nquery direct_unique_join:\n    from customers\n    let coarse_orders = orders_by_customer\n    inner join coarse_orders on customers.id == coarse_orders.customer_id\n    select:\n        id\nquery explicit_one_join:\n    from customers\n    let coarse_orders = orders_by_customer\n    inner join coarse_orders on customers.id == coarse_orders.customer_id\n    select:\n        id\nquery left_one_join:\n    from customers\n    let coarse_orders = orders_by_customer\n    left join coarse_orders on customers.id == coarse_orders.customer_id\n    select:\n        id\nquery variant_direct:\n    from customers\n    let coarse_returns = returns_by_customer\n    inner join coarse_returns on customers.id == coarse_returns.customer_id\n    select:\n        id\nquery variant_explicit:\n    from customers\n    let coarse_returns = returns_by_customer\n    inner join coarse_returns on customers.id == coarse_returns.customer_id\n    select:\n        id\nquery unique_target_inner:\n    from orders\n    let customer = customers\n    inner join customer on orders_customer_unique_target(orders, customer)\n    select:\n        id\nquery unique_target_left:\n    from orders\n    let customer = customers\n    left join customer on orders_customer_unique_target(orders, customer)\n    select:\n        id\nquery fanout_join:\n    from customers\n    inner join orders on customer_orders_raw(customers, orders)\n    select:\n        id\nquery aligned_join:\n    from orders_by_customer\n    let copy = orders_by_customer_copy\n    inner join copy on orders_by_customer.customer_id == copy.customer_id\n    select:\n        customer_id\nquery comparable_join:\n    from orders_by_customer\n    let fine = orders_by_customer_product\n    inner join fine on orders_by_customer.customer_id == fine.customer_id\n    select:\n        customer_id\nquery chasm_join:\n    from customers\n    let fine_orders = orders_by_customer_product\n    inner join fine_orders on customers.id == fine_orders.customer_id\n    let fine_returns = returns_by_customer_reason\n    inner join fine_returns on customers.id == fine_returns.customer_id\n    select:\n        id\nquery incompatible_join:\n    from orders_by_customer_product\n    let fine_returns = returns_by_customer_reason\n    inner join fine_returns on orders_by_customer_product.customer_id == fine_returns.customer_id\n    select:\n        customer_id\nquery reused_join:\n    from customers\n    let first_orders = orders_by_customer\n    inner join first_orders on customers.id == first_orders.customer_id\n    let second_orders = orders_by_customer\n    inner join second_orders on customers.id == second_orders.customer_id\n    select:\n        id\nquery multihop_join:\n    from customers\n    let coarse_orders = orders_by_customer\n    inner join coarse_orders on customers.id == coarse_orders.customer_id\n    let coarse_returns = returns_by_customer\n    inner join coarse_returns on coarse_orders.customer_id == coarse_returns.customer_id\n    select:\n        id\nquery self_fact_join:\n    from orders_by_customer\n    let parent = orders_by_customer\n    left join parent on orders_by_customer.customer_id == parent.customer_id\n    select:\n        customer_id\nquery global_join:\n    from global_orders\n    let counted_returns = global_returns\n    inner join counted_returns on global_orders.total == counted_returns.total\n    select:\n        total\nquery ambiguous_fact_join:\n    from orders_by_customer\n    let coarse_returns = returns_by_customer\n    inner join coarse_returns on orders_by_customer.customer_id == coarse_returns.customer_id\n    select:\n        customer_id\nquery missing_fact_join:\n    from orders_by_customer\n    let fine_returns = returns_by_customer_reason\n    inner join fine_returns\n    select:\n        customer_id\nquery bad_relationship_join:\n    from customers\n    let coarse_returns = returns_by_customer\n    inner join coarse_returns on absent_relationship(customers, coarse_returns)\n    select:\n        id\nquery bad_role_join:\n    from customers\n    let coarse_returns = returns_by_customer\n    inner join coarse_returns on missing.id == coarse_returns.customer_id\n    select:\n        id\nquery nullable_match_join:\n    from orders\n    let returned = returns\n    inner join returned on nullable_amounts(orders, returned)\n    select:\n        order_id = orders.id\nquery composite_match_join:\n    from orders\n    let returned = returns\n    inner join returned on composite_raw(orders, returned)\n    select:\n        order_id = orders.id\nquery chasm_aggregate_refusal:\n    from customers\n    let fine_orders = orders_by_customer_product\n    inner join fine_orders on customers.id == fine_orders.customer_id\n    let fine_returns = returns_by_customer_reason\n    inner join fine_returns on customers.id == fine_returns.customer_id\n    select:\n        orders_total = sum(fine_orders.total)\nquery predicate_key_inner_outputs:\n    from orders\n    let customer = customers\n    inner join customer on orders_customer_unique_target(orders, customer)\n    select:\n        order_id = orders.id\n        matched_customer_id = customer.id\nquery predicate_key_left_outputs:\n    from orders\n    let customer = customers\n    left join customer on orders_customer_unique_target(orders, customer)\n    select:\n        order_id = orders.id\n        matched_customer_id = customer.id\n";
const DISCONNECTED_SOURCE: &str = "shape AuditRow:\n    id: Int\nsource audit_rows: AuditRow = postgres.table(\"audit_rows\")\nquery audit_result:\n    from audit_rows\n    select:\n        id\n";
const PROFILE_SOURCE: &str = "\nshape ProfileRow:\n    id: Int\n    label: Text\n    profile_key = unique(id)\nsource profiles: ProfileRow = postgres.table(\"profiles\")\nrelationship customer_profiles(customer: CustomerRow, profile: ProfileRow):\n    customer.id == profile.id\nquery profile_join:\n    from customers\n    let profile = profiles\n    inner join profile on customer_profiles(customers, profile)\n    select:\n        id\n";
/// `_build(root, source)` of `_pietto_ir_join_differential` up to the completed semantics.
fn build(name: &str, source: &str) -> (Stages, Arc<ProjectConcreteCompletedSemanticResult>) {
    Project::new(
        name,
        &[
            (
                "pietto.toml",
                "schema_version = 2\n\n[sources]\ninclude = [\"*.pietto\"]\n",
            ),
            ("main.pietto", source),
            ("z_disconnected.pietto", DISCONNECTED_SOURCE),
        ],
    )
    .completed()
}

/// `_joined_environment(completed, name)`.
fn joined_environment(
    completed: &ProjectConcreteCompletedSemanticResult,
    name: &str,
) -> Arc<ProjectJoinedScalarBindingEnvironment> {
    let matches: Vec<_> = (completed.effective_outputs.current_readiness.iter())
        .map(|readiness| match readiness {
            Readiness::ProjectConcreteJoinedRowSemantics(r) => {
                r.namespaces.binding_environment.clone()
            }
            Readiness::ProjectNonConcreteJoinedRowSemantics(r) => match &r.namespaces {
                ProjectJoinedLetNamespaceResult::ProjectConcreteJoinedLetNamespaces(n) => {
                    n.binding_environment.clone()
                }
                ProjectJoinedLetNamespaceResult::ProjectNonConcreteJoinedLetNamespaces(n) => {
                    n.binding_environment.clone()
                }
            },
        })
        .filter(|environment| environment.ledger.owner.identity.declared_name == name)
        .collect();
    assert_eq!(matches.len(), 1, "{name}");
    let environment = matches[0].clone();
    assert!(
        (completed.effective_outputs.current_regions.iter())
            .any(|region| Arc::ptr_eq(region, &environment.region))
    );
    environment
}

/// `_binding(environment, name)`.
fn binding(
    environment: &ProjectJoinedScalarBindingEnvironment,
    name: &str,
) -> Arc<ProjectVisibleJoinedBinding> {
    let matches: Vec<_> = (environment.bindings.iter())
        .filter(|binding| binding.binding.name == name)
        .cloned()
        .collect();
    assert_eq!(matches.len(), 1);
    matches[0].clone()
}

/// tests/test_semantic_join_bindings.py::test_joined_binding_scope_rejects_ordinary_and_foreign_roots
#[test]
fn test_joined_binding_scope_rejects_ordinary_and_foreign_roots() {
    let (mut stages, completed) = build(
        "joined-bindings",
        &format!("{PRIMARY_MAIN_SOURCE}{PROFILE_SOURCE}"),
    );
    let fragments: Vec<_> = (completed.completion.plan.fragments.iter())
        .filter_map(|fragment| match fragment {
            ProjectIRSingleRelationFragment::ProjectIRConcreteSingleRelationFragment(item)
                if item.semantic_facts().owner.identity.declared_name == "orders_by_customer" =>
            {
                Some((item.semantic_facts().owner.clone(), fragment.clone()))
            }
            _ => None,
        })
        .collect();
    assert_eq!(fragments.len(), 1);
    let (owner, fragment) = &fragments[0];
    let block = build_project_query_block_from_relation(
        &stages.ast,
        ProjectCompilationMode::ExplicitModules,
        owner,
        fragment,
    );
    assert!(matches!(
        block,
        ProjectQueryBlockConstructionResult::ProjectConcreteQueryBlock(_)
    ));
    let ProjectScalarEnvironment::ProjectConcreteScalarEnvironment(ordinary) =
        build_project_scalar_environment(&block)
    else {
        panic!("a concrete ordinary environment");
    };
    let (_foreign_stages, foreign) = build(
        "foreign-joined-bindings",
        &format!(
            "{}{PROFILE_SOURCE}",
            PRIMARY_MAIN_SOURCE
                .split("query orders_by_customer:")
                .next()
                .expect("a prefix")
        ),
    );
    let local = joined_environment(&completed, "profile_join");
    let foreign = joined_environment(&foreign, "profile_join");

    assert_py_err!(
        build_project_joined_scalar_binding_environment(&ordinary),
        TypeError,
        "verified joined row source"
    );
    assert!(!Arc::ptr_eq(&local.region, &foreign.region));
    let left = binding(&local, "profile");
    let other = binding(&foreign, "profile");
    let introduction = local
        .region
        .introduction(&left.binding)
        .expect("same binding");
    assert!(Arc::ptr_eq(&introduction, &left.introduction_use));
    assert_py_err!(
        local.region.introduction(&other.binding),
        ValueError,
        "exact binding membership"
    );
    let expression = stages.ast.push(DottedNameExpr {
        span: Span {
            path: Some(Arc::new(pyvalue::PyStr::from("slice4.pietto"))),
            line: 1,
            column: 60,
            end_line: 1,
            end_column: 61,
            occurrence: 0,
        },
        parts: vec!["profile".into(), "label".into()],
    });
    let reference = Arc::new(ProjectScalarReferenceOccurrence::new(
        foreign.scalar_environment.clone(),
        NameExprOrDottedNameExpr::DottedNameExpr(expression),
    ));
    assert_py_err!(
        py_panic(|| resolve_project_joined_scalar_reference(&stages.ast, &local, &reference)),
        ValueError,
        "same-root"
    );
    assert_py_err!(
        py_panic(|| ProjectCurrentJoinedRowSource::new(
            local.row_source.base_verification.clone(),
            foreign.region.clone()
        )),
        ValueError,
        "exact base and condition roots"
    );
    let visible = binding(&local, "profile");
    let forged = ProjectVisibleJoinedBinding {
        scalar_environment: visible.scalar_environment.clone(),
        binding: visible.binding.clone(),
        introduction_use: binding(&foreign, "profile").introduction_use.clone(),
        fields: visible.fields.clone(),
    };
    assert_py_err!(forged.__post_init__(), ValueError, "JOIN provenance");
}
