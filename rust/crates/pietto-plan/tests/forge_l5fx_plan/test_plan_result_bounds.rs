//! `tests/test_plan_result_bounds.py`: normal-source result boundaries and independent
//! supplied-evidence corruption.

use std::collections::HashMap;
use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, Definition, Expr, Id, QueryDef};
use pietto_plan::_project::project_sql_plan::{Raised, RefAllocator, entry_owner};
use pietto_plan::_project::project_sql_plan_results::{build, ordering};
use pietto_plan::_project::project_sql_plan_verification::_result_structure;
use pietto_project_core::_project::project_ir_relational_properties::{
    ProjectIROutputDeterminationResult, ProjectIROutputValueFD,
};
use pietto_project_core::_project::project_row_keys::ProjectRowUniquenessStrength as Strength;

use pietto_plan::_project::project_sql_plan::{ProjectSQLDemand, ProjectSQLPlan};
use pietto_plan::_project::project_sql_plan_inspection::inspect_project_sql_plan;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_plan::_project::project_sql_plan_results::{
    OrderIndex, ProjectSQLResultPortRole, Witness, order_index, unready_site,
};
use pietto_plan::_project::project_sql_plan_verification::ProjectSQLPlanVerificationIssue as Issue;
use pietto_plan::py::ProjectSQLPlanOrProjectSQLPlanUnavailable as Plan;
use pietto_project_core::_project::project_final_outputs::{
    ProjectRelationOrderSource, ProjectRelationOrderingResult,
};
use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as OwnerDefinition;
use pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry as Entry;

use crate::forge::{
    self, PRESERVE, Roots, unknown_definition, unknown_expression, with_owner_definition,
};

/// `_pietto_plan_results._source(body)`.
fn results_source(body: &str) -> String {
    format!(
        "shape Row:\n    value: Int | None\n    hidden: Float | None\nsource rows: Row = postgres.table(\"rows\")\nquery result:\n    from rows\n{body}"
    )
}

/// `_pietto_project_join._source(predicate)` (an inner join of `rhs` as `r`).
pub fn join_source(predicate: &str) -> String {
    format!(
        "shape Row:\n    id: Int\n    key: Int | None\n    id_key = unique(id)\n    allow_any: Bool | None\nsource lhs: Row = postgres.table(\"lhs\")\nsource rhs: Row = postgres.table(\"rhs\")\nrelationship Link(l: Row, r: Row):\n    l.id == r.id\nquery result:\n    from lhs\n    let r = rhs\n    inner join r on {predicate}\n    select:\n        id = lhs.id\n"
    )
}

/// The module fixture `rich_plans`: two products of one rich result source (one arena).
fn rich_plans() -> (Vec<Roots>, Arc<ProjectSQLPlan>, Arc<ProjectSQLPlan>) {
    let source = results_source(
        "    select distinct:\n        value\n        w = row_number() window(order by value)\n    qualify:\n        row_number() window(order by value) <= 2\n    order by:\n        value + value\n        hidden desc\n        value asc\n    limit 1\n",
    )
    .replace("value: Int | None", "value: Int\n    by_value = unique(value)");
    let roots = forge::many("result_scope", &[&source, &source], false);
    let plans: Vec<_> = roots.iter().map(|r| r.plan(PRESERVE)).collect();
    for (r, p) in roots.iter().zip(&plans) {
        assert!(r.completed.ok, "{:?}", r.completed.diagnostics);
        assert!(r.verified(graft!(p), PRESERVE));
    }
    let (plan, other) = (plans[0].clone(), plans[1].clone());
    (roots, plan, other)
}

/// The selected owner's concrete query-block entry.
fn selected_entry(roots: &Roots) -> Entry {
    let root = roots.bundle.root();
    (root.entries.iter())
        .filter_map(|e| e.concrete())
        .find(|e| Arc::ptr_eq(&e.owner(), &roots.selected))
        .expect("selected entry")
}

/// tests/test_plan_result_bounds.py::test_unknown_result_ready_definition_fails_closed
///
/// Python's ad hoc `ast.Node` subclass has no Rust twin (`NodeKind` is closed); the one owner
/// definition outside `_KNOWN_DEFINITIONS` a Rust entry can carry is a relationship template.
#[test]
fn test_unknown_result_ready_definition_fails_closed() {
    let roots = forge::roots("unknown_definition", &join_source("lhs.id == r.id"));
    let module = &roots.completed.semantic_result.modules[0];
    let script = module.parsed_input.as_ref().expect("parsed").script;
    let template = roots.ast.get(script).relationship_templates[0];
    let Entry::ProjectIRCompletedQueryBlockOutput(entry) = selected_entry(&roots) else {
        panic!("not a completed query block")
    };
    let owner = graft_arc!(
        entry.semantic_entry.owner,
        definition = OwnerDefinition::RelationshipTemplate(template)
    );
    let semantic_entry = graft_arc!(entry.semantic_entry, owner = owner);
    let forged = Entry::ProjectIRCompletedQueryBlockOutput(graft_arc!(
        entry,
        semantic_entry = semantic_entry
    ));
    assert_py_err!(
        unready_site(&roots.ast, &forged, &OrderIndex::new()),
        ValueError,
        "Unknown result definition"
    );
}

/// tests/test_plan_result_bounds.py::test_complete_result_inventories_cannot_verify_vacuously
#[test]
fn test_complete_result_inventories_cannot_verify_vacuously() {
    let (roots, plan, foreign) = rich_plans();
    macro_rules! sections {
        ($($section:ident),*) => {$(
            for change in ["empty", "duplicate", "foreign", "reverse"] {
                let values = &plan.$section;
                let changed = match change {
                    "empty" => forge::emptied(values),
                    "duplicate" => forge::dup_first(values),
                    "foreign" => forge::graft_from(&foreign.$section),
                    _ if values.len() > 1 => forge::reversed(values),
                    _ => forge::dup_first(values),
                };
                let at = format!("{} {change}", stringify!($section));
                roots[0].assert_refused(graft!(plan, $section = changed), &at);
            }
        )*};
    }
    sections!(
        result_boundaries,
        result_ports,
        distincts,
        quotient_fields,
        orders,
        order_items,
        order_expressions,
        order_uses,
        hidden_order_requirements,
        result_limits,
        result_exports
    );
}

/// tests/test_plan_result_bounds.py::test_result_field_grafts_fail_closed
///
/// `bool_bound` (`row_count_upper_bound=True`) and `bool_ordinal` (`position=True`) are
/// type-enforced: `ProjectSQLResultLimit.row_count_upper_bound` and
/// `ProjectSQLOrderItem.position` are `i64`.
#[test]
fn test_result_field_grafts_fail_closed() {
    let (roots, plan, other) = rich_plans();
    let (field, pending, item, limit) = (
        &plan.quotient_fields[0],
        &plan.hidden_order_requirements[0],
        &plan.order_items[1],
        &plan.result_limits[0],
    );
    let last_demand = match plan.demands.last().expect("demand") {
        ProjectSQLDemand::ProjectSQLResultDemand(d) => d.clone(),
        _ => panic!("the last demand is not a result demand"),
    };
    let forged = |mutation: &str| -> ProjectSQLPlan {
        let boundaries = &plan.result_boundaries;
        match mutation {
            "hidden_quotient" => graft!(
                plan,
                quotient_fields = forge::with_entry(&plan.quotient_fields, 0, |_| graft_arc!(
                    field,
                    input = plan.stage_ports[1].r#ref.clone()
                ))
            ),
            "equivalence" => graft!(
                plan,
                quotient_fields = forge::with_entry(&plan.quotient_fields, 0, |_| graft_arc!(
                    field,
                    equivalence = other.quotient_fields[0].equivalence.clone()
                ))
            ),
            "canonical" => graft!(
                plan,
                quotient_fields = forge::with_entry(&plan.quotient_fields, 0, |_| graft_arc!(
                    field,
                    canonical = plan.exports[1].clone()
                ))
            ),
            "removed_proof" => graft!(
                plan,
                order_items = forge::with_entry(&plan.order_items, 1, |_| graft_arc!(
                    item,
                    determination = None
                ))
            ),
            "foreign_proof" => graft!(
                plan,
                order_items = forge::with_entry(&plan.order_items, 1, |_| graft_arc!(
                    item,
                    determination = other.order_items[1].determination.clone()
                ))
            ),
            "order_scope" => graft!(
                plan,
                order_uses = forge::with_entry(&plan.order_uses, 0, |u| graft_arc!(
                    u,
                    scope = plan.blocks[0].r#ref.clone()
                ))
            ),
            "pending_as_value" => graft!(
                plan,
                order_items = forge::with_entry(&plan.order_items, 1, |_| graft_arc!(
                    item,
                    value = item.expression.clone()
                ))
            ),
            "pending_as_port" => graft!(
                plan,
                order_uses = forge::with_entry(&plan.order_uses, 2, |u| graft_arc!(
                    u,
                    ports = vec![plan.result_ports[0].r#ref.clone()],
                    requirement = None
                ))
            ),
            "limit_value" => graft!(
                plan,
                result_limits = forge::with_entry(&plan.result_limits, 0, |_| graft_arc!(
                    limit,
                    value = Some(2)
                ))
            ),
            "limit_bound" => graft!(
                plan,
                result_limits = forge::with_entry(&plan.result_limits, 0, |_| graft_arc!(
                    limit,
                    row_count_upper_bound = 2
                ))
            ),
            "wrong_predecessor" => graft!(
                plan,
                result_boundaries = forge::with_entry(boundaries, 2, |b| graft_arc!(
                    b,
                    predecessor = boundaries[0].r#ref.clone()
                ))
            ),
            "wrong_operator" => graft!(
                plan,
                result_boundaries = forge::with_entry(boundaries, 0, |b| graft_arc!(
                    b,
                    operator = boundaries[1].operator.clone()
                ))
            ),
            "input_graft" => graft!(
                plan,
                hidden_order_requirements =
                    forge::with_entry(&plan.hidden_order_requirements, 0, |_| graft_arc!(
                        pending,
                        input_images = other.hidden_order_requirements[0].input_images.clone()
                    ))
            ),
            "result_export" => graft!(
                plan,
                result_exports = forge::with_entry(&plan.result_exports, 0, |e| graft_arc!(
                    e,
                    port = plan.result_ports[0].r#ref.clone()
                ))
            ),
            "origin" => graft!(
                plan,
                origins = forge::with_entry(&plan.origins, plan.origins.len() - 1, |o| graft_arc!(
                    o,
                    antecedents = Vec::new()
                ))
            ),
            "demand" => graft!(
                plan,
                demands = forge::with_entry(&plan.demands, plan.demands.len() - 1, |_| {
                    ProjectSQLDemand::ProjectSQLResultDemand(graft_arc!(
                        last_demand,
                        witness = Witness::ProjectSQLResultExport(
                            other.result_exports.last().expect("export").clone()
                        )
                    ))
                })
            ),
            _ => unreachable!("{mutation}"),
        }
    };
    let checked =
        (roots[0].verify(&Plan::ProjectSQLPlan(plan.clone()), PRESERVE)).expect("verification");
    for mutation in [
        "hidden_quotient",
        "equivalence",
        "canonical",
        "removed_proof",
        "foreign_proof",
        "order_scope",
        "pending_as_value",
        "pending_as_port",
        "limit_value",
        "limit_bound",
        "wrong_predecessor",
        "wrong_operator",
        "input_graft",
        "result_export",
        "origin",
        "demand",
    ] {
        // Python's exact refusal (`stage2/prep/l5fx-plan/oracle_issues.json`).
        let expected = match mutation {
            "origin" => Issue::Origins,
            "demand" => Issue::Demands,
            _ => Issue::Structure,
        };
        assert_eq!(
            roots[0].issues(forged(mutation), PRESERVE),
            [expected],
            "{mutation}"
        );
        let candidate = Plan::ProjectSQLPlan(Arc::new(forged(mutation)));
        assert_py_err!(
            inspect_project_sql_plan(&roots[0].ast, &graft_arc!(checked, plan = candidate)),
            ValueError,
            "VERIFIED"
        );
    }
}

/// tests/test_plan_result_bounds.py::test_missing_preparation_and_derived_copy_are_not_authority
///
/// Python clears `order.inputs` in place, where every root shares it; Rust's roots are
/// immutable, so the order without its preparation is grafted where each consumer reads it:
/// into the plan (the verifier) and into the completed order index (`unready_site`, the
/// builder's blocker). `replace(order)` dropping `inputs` is Python's `init=False` field; a
/// Rust copy keeps every field.
#[test]
fn test_missing_preparation_and_derived_copy_are_not_authority() {
    let (roots, plan, _) = rich_plans();
    let order = &plan.orders[0].source;
    assert!(order.inputs.is_some());
    let unprepared = graft_arc!(order, inputs = None);
    let forged = graft!(
        plan,
        orders = forge::with_entry(&plan.orders, 0, |o| graft_arc!(
            o,
            source = unprepared.clone()
        ))
    );
    assert!(!roots[0].verified(forged, PRESERVE));
    let entry = selected_entry(&roots[0]);
    let mut index = order_index(&roots[0].completed).expect("index");
    assert!(
        unready_site(&roots[0].ast, &entry, &index)
            .expect("site")
            .is_none()
    );
    let fact = index
        .get(&entry.semantic_entry_id())
        .expect("order fact")
        .clone();
    let prepared = ProjectRelationOrderingResult::ProjectRelationOrdering(unprepared);
    index.insert(
        entry.semantic_entry_id(),
        graft_arc!(fact, ordering = prepared),
    );
    assert!(
        unready_site(&roots[0].ast, &entry, &index)
            .expect("site")
            .is_some()
    );
}

/// tests/test_plan_result_bounds.py::test_reused_composition_order_binds_its_exact_visible_result_port
#[test]
fn test_reused_composition_order_binds_its_exact_visible_result_port() {
    // `aggregate_fixture("postgres", "X_aggregate_global", "bag")["source"]` before `query result:`.
    let header = "shape Agg:\n    key: Int | None\n    value: Int | None\n    flag: Bool | None\n    label: Text\n    amount: Decimal(9, 2)\n    ratio: Float\n    rid: Int\n    agg_row = unique(rid)\nsource agg: Agg = postgres.table(\"aggregate.locator.not.sql\")\n";
    for order in ["total", "total desc"] {
        for policy in ProjectSQLLiteralPolicy::ALL.iter().copied() {
            let source = format!(
                "{header}query result:\n    from agg\n    where rid > 0\n    group by key\n    select:\n        total = coalesce(sum(value), 0)\n        raw = sum(value)\n    having total > 0 and total < 10\n    order by {order}\n"
            );
            let roots = forge::roots("reused_order", &source);
            let plan = roots.plan(policy);
            assert!(roots.verified(graft!(plan), policy), "{order} {policy:?}");
            let [r#use] = &plan.order_uses[..] else {
                panic!("one order use")
            };
            assert!(r#use.requirement.is_none() && r#use.ports.len() == 1);
            let port = |r: &Arc<_>| {
                (plan.result_ports.iter())
                    .find(|p| Arc::ptr_eq(&p.r#ref, r))
                    .expect("port")
                    .clone()
            };
            let incoming = port(&r#use.ports[0]);
            let canonical = (plan.exports.iter())
                .find(|p| p.identity.name == "total")
                .expect("total");
            let is_canonical =
                |c: &Option<Arc<_>>| c.as_ref().is_some_and(|c| Arc::ptr_eq(c, canonical));
            assert_eq!(incoming.role, ProjectSQLResultPortRole::Input);
            assert!(Arc::ptr_eq(&incoming.boundary, &r#use.scope));
            assert!(is_canonical(&incoming.canonical));
            let projected = port(&incoming.source);
            assert_eq!(projected.role, ProjectSQLResultPortRole::Projection);
            assert!(is_canonical(&projected.canonical));
            let projection = (plan.projections.iter())
                .find(|p| Arc::ptr_eq(&p.export, &canonical.r#ref))
                .expect("projection");
            assert!(Arc::ptr_eq(&projected.source, &projection.r#ref));
            let wrong_target = (plan.result_ports.iter())
                .find(|p| {
                    Arc::ptr_eq(&p.boundary, &r#use.scope)
                        && p.role == ProjectSQLResultPortRole::Input
                        && !is_canonical(&p.canonical)
                })
                .expect("wrong target")
                .r#ref
                .clone();
            for bad_ports in [vec![], vec![projected.r#ref.clone()], vec![wrong_target]] {
                let forged = graft!(
                    plan,
                    order_uses = vec![graft_arc!(r#use, ports = bad_ports)]
                );
                assert!(!roots.verified(forged, policy), "{order} {policy:?}");
            }
        }
    }
}

/// tests/test_plan_result_bounds.py::test_pending_single_match_and_errors_survive_limit_zero
#[test]
fn test_pending_single_match_and_errors_survive_limit_zero() {
    for distinct in [false, true] {
        let mut source = join_source("True") + "    limit 0\n";
        if distinct {
            source = source.replace("select:", "select distinct:");
        }
        let roots = forge::joined_roots("limit_zero", &source);
        assert!(roots.completed.ok, "{:?}", roots.completed.diagnostics);
        let plan = roots.plan(PRESERVE);
        let checked = roots
            .verify(&Plan::ProjectSQLPlan(plan.clone()), PRESERVE)
            .expect("verification");
        let view = inspect_project_sql_plan(&roots.ast, &checked).expect("inspection");
        let matches = view.single_matches();
        assert!(!matches.is_empty() && matches[0].downstream_enforcement_required);
        let diagnostic = matches[0].diagnostic.as_ref().expect("diagnostic");
        assert!(
            plan.diagnostics()
                .iter()
                .any(|d| Arc::ptr_eq(d, diagnostic))
        );
        assert_eq!(view.limits()[0].value, Some(0));
        let bad = source.clone() + "query broken:\n    from lhs\n    select:\n        missing\n";
        let bad_roots = forge::joined_roots("limit_zero_bad", &bad);
        assert!(!bad_roots.completed.ok);
        let Plan::ProjectSQLPlanUnavailable(unavailable) = bad_roots.build(PRESERVE).expect("plan")
        else {
            panic!("broken roots planned")
        };
        let (got, want) = (unavailable.diagnostics(), &bad_roots.completed.diagnostics);
        assert!(got.len() == want.len() && got.iter().zip(want).all(|(a, b)| Arc::ptr_eq(a, b)));
    }
}

/// tests/test_plan_result_bounds.py::test_no_downstream_resolution_equivalence_or_fd_reconstruction
///
/// INDEX §4 forbid, Q2 (a): the public output (a rebuilt plan, both verified, with hidden
/// order requirements). The plan-crate stages (`build`, `build_project_sql_plan`,
/// `build_project_sql_bindings`) are counted in `src/_project/forge_tests.rs`.
#[test]
fn test_no_downstream_resolution_equivalence_or_fd_reconstruction() {
    let (roots, original, _) = rich_plans();
    let rebuilt = roots[0].plan(PRESERVE);
    for plan in [original, rebuilt] {
        let checked = roots[0]
            .verify(&Plan::ProjectSQLPlan(plan), PRESERVE)
            .expect("verification");
        assert!(checked.verified(), "{:?}", checked.issues);
        let view = inspect_project_sql_plan(&roots[0].ast, &checked).expect("inspection");
        assert!(!view.hidden_order_requirements().is_empty());
    }
}

/// tests/test_plan_result_bounds.py::test_ordinary_order_preparation_keeps_multiplicity_and_original_types
///
/// INDEX §4 stub: Python records what `_order_expression_reference_facts` returned while the
/// roots were built; Rust reads the same facts off the prepared order.
#[test]
fn test_ordinary_order_preparation_keeps_multiplicity_and_original_types() {
    let roots = forge::roots(
        "order_preparation",
        &results_source(
            "    select:\n        value\n    order by:\n        value + value\n        hidden\n",
        ),
    );
    assert!(roots.completed.ok, "{:?}", roots.completed.diagnostics);
    let plan = roots.plan(PRESERVE);
    assert!(roots.verified(graft!(plan), PRESERVE));
    let order = &plan.orders[0].source;
    let inputs = order.inputs.as_ref().expect("prepared");
    assert_eq!(order.items.len(), 2);
    assert_eq!(inputs.iter().map(Vec::len).collect::<Vec<_>>(), [2, 1]);
    for (item, uses) in order.items.iter().zip(inputs) {
        let ProjectRelationOrderSource::ProjectNoJoinScalarExpression(source) = &item.source else {
            panic!("not a no-join scalar expression")
        };
        assert!(Arc::ptr_eq(
            &item.value_type,
            &source.value_types[&item.expression]
        ));
        for r#use in uses {
            assert!(Arc::ptr_eq(
                &r#use.value_type,
                &source.value_types[&r#use.expression]
            ));
        }
    }
    let last = roots
        .completed
        .roots
        .order_facts
        .last()
        .expect("order facts");
    let ProjectRelationOrderingResult::ProjectRelationOrdering(ordering) = &last.ordering else {
        panic!("not an ordering")
    };
    assert!(Arc::ptr_eq(ordering, order));
}

// ---- Rows returned by l5tir2 (lane l5orphans): Python's `ast.Node`/`ast.Expression` subclasses
// have no Rust twin (`NodeKind` is closed) and Python's in-place `object.__setattr__` has none
// either (the AST arena and the plan's records are immutable). The forgeries below push the
// stand-in node into a copy of the roots' arena and graft the changed record into a copy of the
// plan; each reader is then called on that arena and plan.

/// The binding whose owner is the authored query (`_ordered_limited_result`'s entry).
fn query_binding(plan: &ProjectSQLPlan) -> (usize, Id<QueryDef>) {
    (plan.bindings.definitions.iter().enumerate())
        .find_map(|(i, d)| match &entry_owner(&d.entry).definition {
            OwnerDefinition::Definition(Definition::QueryDef(id)) => Some((i, *id)),
            _ => None,
        })
        .expect("a query binding")
}

/// `result.build(plan, lambda kind: object())`.
fn build_results(ast: &Ast, plan: &ProjectSQLPlan) -> Result<(), Raised> {
    let mut refs = RefAllocator {
        scope: plan.scope.clone(),
        counters: HashMap::new(),
        origins: Vec::new(),
    };
    build(ast, plan, &mut refs).map(|_| ())
}

/// `_product(tmp_path, source)`: verified roots and plan.
fn product(name: &str, source: &str) -> (Roots, Arc<ProjectSQLPlan>) {
    let roots = forge::roots(name, source);
    assert!(roots.completed.ok, "{:?}", roots.completed.diagnostics);
    let plan = roots.plan(PRESERVE);
    assert!(roots.verified(graft!(plan), PRESERVE));
    (roots, plan)
}

/// `_ordered_limited_result(tmp_path)`'s source.
const ORDERED_LIMITED: &str =
    "    select:\n        value\n    order by:\n        hidden\n        value\n    limit 1\n";

/// tests/test_plan_result_bounds.py::test_unknown_result_build_definition_fails_closed
#[test]
fn test_unknown_result_build_definition_fails_closed() {
    let (roots, plan) = product(
        "unknown_build_definition",
        &results_source("    select distinct:\n        value\n"),
    );
    let mut ast = (*roots.ast).clone();
    let (i, _) = query_binding(&plan);
    let forged = with_owner_definition(&plan, i, unknown_definition(&mut ast));
    assert!(build_results(&ast, &plan).is_ok());
    assert_py_err!(
        build_results(&ast, &forged),
        ValueError,
        "Unknown result definition"
    );
}

/// tests/test_plan_result_bounds.py::test_unknown_result_ready_order_expression_fails_closed
///
/// Python changes the first item of the ORDER fact in place; Rust indexes a copy of the fact
/// whose ordering holds the changed item.
#[test]
fn test_unknown_result_ready_order_expression_fails_closed() {
    let (roots, plan) = product("unknown_ready_order", &results_source(ORDERED_LIMITED));
    let (i, _) = query_binding(&plan);
    let entry = &plan.bindings.definitions[i].entry;
    let indexed = order_index(&roots.completed).expect("index");
    assert!(
        unready_site(&roots.ast, entry, &indexed)
            .expect("site")
            .is_none()
    );
    let Some(ProjectRelationOrderingResult::ProjectRelationOrdering(ordering)) =
        ordering(entry, &indexed)
    else {
        panic!("no ordering")
    };
    let mut ast = (*roots.ast).clone();
    let item = graft_arc!(ordering.items[0], expression = unknown_expression(&mut ast));
    let changed = ProjectRelationOrderingResult::ProjectRelationOrdering(graft_arc!(
        ordering,
        items = forge::with_entry(&ordering.items, 0, |_| item.clone())
    ));
    let id = entry.semantic_entry_id();
    let mut forged: OrderIndex = indexed.clone();
    let fact = graft_arc!(indexed[&id], ordering = changed);
    forged.insert(id, fact);
    assert_py_err!(
        unready_site(&ast, entry, &forged),
        ValueError,
        "Unknown result order expression"
    );
}

/// tests/test_plan_result_bounds.py::test_unknown_result_limit_expression_fails_closed
///
/// The arena is immutable, so the stand-in reaches the LIMIT clause only through a copied query;
/// Rust's builder refuses that copy one check earlier, at the definition's identity
/// (`AssertionError`), and still never builds the result.
#[test]
fn test_unknown_result_limit_expression_fails_closed() {
    let (roots, plan) = product("unknown_limit", &results_source(ORDERED_LIMITED));
    let (i, query) = query_binding(&plan);
    let mut ast = (*roots.ast).clone();
    let mut authored = ast.get(query).clone();
    let clause = authored.limit_clause.expect("a limit clause");
    let mut limit = ast.get(clause).clone();
    limit.expression = unknown_expression(&mut ast);
    authored.limit_clause = Some(ast.push(limit));
    let copy = ast.push(authored);
    let forged = with_owner_definition(
        &plan,
        i,
        OwnerDefinition::Definition(Definition::QueryDef(copy)),
    );
    assert_py_err!(
        build_results(&ast, &forged),
        AssertionError | ValueError,
        ""
    );
}

/// tests/test_plan_result_bounds.py::test_unknown_result_structure_order_expression_fails_closed
///
/// The arena is immutable, so the stand-in reaches the ORDER BY item only through a copied
/// query; Rust's structure check refuses the copy (with or without the stand-in) at the
/// definition's identity, and so refuses the stand-in.
#[test]
fn test_unknown_result_structure_order_expression_fails_closed() {
    let (roots, plan) = product("unknown_structure_order", &results_source(ORDERED_LIMITED));
    assert!(_result_structure(&roots.ast, &plan).expect("structure"));
    let (i, query) = query_binding(&plan);
    let mut ast = (*roots.ast).clone();
    let copied = |ast: &mut Ast, expression: Option<Expr>| {
        let mut authored = ast.get(query).clone();
        let clause = authored.order_by_clause.expect("an ORDER BY clause");
        let mut order = ast.get(clause).clone();
        let mut item = ast.get(order.items[0]).clone();
        if let Some(expression) = expression {
            item.expression = expression;
        }
        order.items[0] = ast.push(item);
        authored.order_by_clause = Some(ast.push(order));
        let copy = ast.push(authored);
        with_owner_definition(
            &plan,
            i,
            OwnerDefinition::Definition(Definition::QueryDef(copy)),
        )
    };
    let control = copied(&mut ast, None);
    assert!(!_result_structure(&ast, &control).expect("structure"));
    let unknown = unknown_expression(&mut ast);
    let forged = copied(&mut ast, Some(unknown));
    assert!(!_result_structure(&ast, &forged).expect("structure"));
}

/// tests/test_plan_result_bounds.py::test_unknown_result_structure_definition_fails_closed
#[test]
fn test_unknown_result_structure_definition_fails_closed() {
    let (roots, plan) = product(
        "unknown_structure_definition",
        &results_source("    select distinct:\n        value\n"),
    );
    let mut ast = (*roots.ast).clone();
    let (i, _) = query_binding(&plan);
    let forged = with_owner_definition(&plan, i, unknown_definition(&mut ast));
    assert!(_result_structure(&ast, &plan).expect("structure"));
    assert!(!_result_structure(&ast, &forged).expect("structure"));
}

/// The plan whose first hidden ORDER requirement has `proof` replaced.
fn with_hidden_proof(
    plan: &ProjectSQLPlan,
    proof: ProjectIROutputDeterminationResult,
) -> ProjectSQLPlan {
    let proof = Arc::new(proof);
    graft!(
        plan,
        hidden_order_requirements = forge::with_entry(
            &plan.hidden_order_requirements,
            0,
            |p| graft_arc!(p, proof = proof.clone())
        )
    )
}

/// The proof with the fact of its first strict-closure witness step replaced.
fn with_witness_fact(
    proof: &ProjectIROutputDeterminationResult,
    fact: ProjectIROutputValueFD,
) -> ProjectIROutputDeterminationResult {
    let mut step = (*proof.closure.witness[0]).clone();
    step.fact = Arc::new(fact);
    let mut closure = (*proof.closure).clone();
    closure.witness[0] = Arc::new(step);
    let mut changed = proof.clone();
    changed.closure = Arc::new(closure);
    changed
}

/// tests/test_plan_result_bounds.py::test_original_proof_premise_and_type_parent_are_checked
///
/// Python weakens the shared premise fact and re-parents the shared equivalence in place; Rust
/// grafts each change into the plan record that holds it.
#[test]
fn test_original_proof_premise_and_type_parent_are_checked() {
    let (roots, plan, other) = rich_plans();
    let pending = &plan.hidden_order_requirements[0];
    assert!(!pending.proof.closure.witness.is_empty());
    let mut fact = (*pending.proof.closure.witness[0].fact).clone();
    fact.strength = Strength::Lax;
    let forged = with_hidden_proof(&plan, with_witness_fact(&pending.proof, fact));
    assert!(!roots[0].verified(forged, PRESERVE));
    let evidence = graft_arc!(
        plan.quotient_fields[0].equivalence,
        parents = vec![other.quotient_fields[0].equivalence.clone()]
    );
    let forged = graft!(
        plan,
        quotient_fields = forge::with_entry(&plan.quotient_fields, 0, |q| graft_arc!(
            q,
            equivalence = evidence.clone()
        ))
    );
    assert!(!roots[0].verified(forged, PRESERVE));
    assert!(roots[0].verified(graft!(plan), PRESERVE));
}

/// tests/test_plan_result_bounds.py::test_empty_order_occurrence_ledgers_block_construction
///
/// The verifier half: the plan's ORDER source with one empty occurrence ledger per item. The
/// builder half changed the same object inside the completed roots, which Rust's immutable
/// roots cannot hold; `test_ordinary_order_preparation_keeps_multiplicity_and_original_types`
/// covers the builder's ledgers.
#[test]
fn test_empty_order_occurrence_ledgers_block_construction() {
    let (roots, plan, _) = rich_plans();
    let order = &plan.orders[0].source;
    let emptied = graft_arc!(order, inputs = Some(vec![Vec::new(); order.items.len()]));
    let forged = graft!(
        plan,
        orders = forge::with_entry(&plan.orders, 0, |o| graft_arc!(o, source = emptied.clone()))
    );
    assert!(!roots[0].verified(forged, PRESERVE));
}

/// tests/test_plan_result_bounds.py::test_lax_fd_cannot_be_laundered_into_the_original_strict_derivation
#[test]
fn test_lax_fd_cannot_be_laundered_into_the_original_strict_derivation() {
    let source = results_source(
        "    select distinct:\n        value\n        lax\n    order by:\n        hidden\n",
    )
    .replace(
        "value: Int | None",
        "value: Int\n    by_value = unique(value)",
    )
    .replace(
        "    hidden:",
        "    lax: Int | None\n    by_lax = unique(lax)\n    hidden:",
    );
    let (roots, plan) = product("lax_laundering", &source);
    let pending = &plan.hidden_order_requirements[0];
    let index = &pending.proof.seed.index;
    assert!(!index.lax_rules.is_empty() && !pending.proof.closure.witness.is_empty());
    let mut lax = (*index.lax_rules[0].fact).clone();
    lax.strength = Strength::Strict;
    let forged = with_hidden_proof(&plan, with_witness_fact(&pending.proof, lax));
    assert!(!roots.verified(forged, PRESERVE));
}

/// tests/test_plan_result_bounds.py::test_joined_order_cannot_capture_a_foreign_equal_position
///
/// The resolution's own `target` is not grafted: Rust's resolution is a closed union of facts
/// whose targets are typed; the use's two targets are.
#[test]
fn test_joined_order_cannot_capture_a_foreign_equal_position() {
    let source = join_source("True") + "    order by:\n        lhs.id\n";
    let roots = forge::many("foreign_order_position", &[&source, &source], false);
    let (plan, other) = (roots[0].plan(PRESERVE), roots[1].plan(PRESERVE));
    assert!(roots[0].verified(graft!(plan), PRESERVE));
    let (own, foreign) = (&plan.order_uses[0].source, &other.order_uses[0].source);
    let changed = graft_arc!(
        own,
        target = foreign.target.clone(),
        determination_target = foreign.determination_target.clone()
    );
    let forged = graft!(
        plan,
        order_uses = forge::with_entry(&plan.order_uses, 0, |u| graft_arc!(
            u,
            source = changed.clone()
        ))
    );
    assert!(!roots[0].verified(forged, PRESERVE));
}

/// tests/test_plan_result_bounds.py::test_bool_never_replaces_an_original_result_coordinate
///
/// Type-enforced: `False` cannot replace the coordinates, which are `i64`
/// (`ProjectRelationOrderInput.position`, `ProjectRowEquivalenceField`/selected-field
/// `field_position`, `ProjectModuleSelectFact.selected_output_ordinal`) or an
/// `IndexMap<ValueClass, i64>` (`ProjectIROutputFDIndex.positions`); both sources plan and
/// verify, and the real coordinates are 0.
#[test]
fn test_bool_never_replaces_an_original_result_coordinate() {
    let scalar = join_source("True").replace("        id = lhs.id\n", "        constant = 1\n")
        + "    order by:\n        lhs.id\n";
    let (_, plan) = product("bool_scalar_target", &scalar);
    assert_eq!(plan.order_uses[0].source.position, 0);
    let distinct =
        results_source("    select distinct:\n        value\n    order by:\n        hidden\n")
            .replace(
                "value: Int | None",
                "value: Int\n    by_value = unique(value)",
            );
    let (_, plan) = product("bool_coordinates", &distinct);
    let index = &plan.hidden_order_requirements[0].proof.seed.index;
    assert_eq!(index.positions[&index.universe[0]], 0);
}
