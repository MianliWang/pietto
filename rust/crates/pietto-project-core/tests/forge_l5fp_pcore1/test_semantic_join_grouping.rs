//! `tests/test_semantic_join_grouping.py`: the joined-aggregation null proof, its evidence
//! carriers and the pre-match inputs of a materialized `on` (`project_joined_aggregation`,
//! `project_current_join_inputs`). Rows of this lane, and one row l5orphans ported; the file's
//! other tests stay with l5tsem2.

use std::collections::BTreeSet;
use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, Definition, Expr, GeneratorExpr};
use pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult;
use pietto_project_core::_project::project_completion::ProjectEffectiveOutputEntry;
use pietto_project_core::_project::project_current_join_inputs::ProjectCurrentPreMatchInputs;
use pietto_project_core::_project::project_current_joins::current_forward_at_most_one;
use pietto_project_core::_project::project_joined_aggregation::{
    _aggregate_attempt, Atom, ProjectConcreteJoinedAggregation, ProjectJoinedAggregateGrainLinkage,
    ProjectJoinedAggregatePairLinkage, ProjectJoinedAggregateResult,
    ProjectJoinedAggregationResult, ProjectJoinedAggregationSet, ProjectJoinedAnyGroupKey,
    ProjectJoinedComputedGroupKeyOccurrence, ProjectJoinedGroupProtection,
    ProjectJoinedStageOutputOccurrence, build_project_joined_aggregation, never_true,
    written_values,
};
use pietto_project_core::_project::project_joined_row_filter::{
    ProjectConcreteJoinedRowFilter, ProjectJoinedRowFilterResult, ProjectNonConcreteJoinedRowFilter,
};
use pietto_project_core::py::NameExprOrDottedNameExpr;
use pyvalue::PyError;

use super::sm;
use crate::forge::py_panic;

const NULLING_HEADER: &str = "shape Order:\n    id: Int\n    customer_id: Int | None\n    amount: Int\n    rush: Bool\n    order_key = unique(id)\nshape Customer:\n    id: Int\n    region_id: Int | None\n    vip: Bool\n    customer_key = unique(id)\nshape Region:\n    id: Int\n    region_key = unique(id)\nshape Payment:\n    id: Int\n    order_id: Int\n    payment_key = unique(id)\nsource orders: Order = postgres.table(\"orders\")\nsource customers: Customer = postgres.table(\"customers\")\nsource regions: Region = postgres.table(\"regions\")\nsource payments: Payment = postgres.table(\"payments\")\nrelationship order_customer(orders: Order, customers: Customer):\n    orders.customer_id == customers.id\nrelationship customer_region(customers: Customer, regions: Region):\n    customers.region_id == regions.id\nrelationship payment_order(payments: Payment, orders: Order):\n    payments.order_id == orders.id\n";
const RIGHT_C: &str =
    "    from orders\n    let c = customers\n    right join c on order_customer(orders, c)\n";

/// tests/test_semantic_join_grouping.py::test_null_proof_visits_only_demanded_operands_in_order
#[test]
fn test_null_proof_visits_only_demanded_operands_in_order() {
    let parsed = pietto_syntax::parser_api::parse_source(
        "query q:\n    from input\n    where (a is None) and (b in ()) and (c or c)\n    select x\n",
        None,
    );
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let (ast, script): (Ast, _) = (parsed.nodes, parsed.ast.expect("a script"));
    let query = (ast.get(script).definitions.iter())
        .find_map(|definition| match definition {
            Definition::QueryDef(id) => Some(*id),
            _ => None,
        })
        .expect("a query");
    let clause = ast.get(query).where_clause.expect("a where clause");
    let mut visits: Vec<String> = Vec::new();
    let mut leaf = |expression: NameExprOrDottedNameExpr| {
        let NameExprOrDottedNameExpr::NameExpr(name) = expression else {
            panic!("a bare name")
        };
        visits.push(ast.get(name).name.clone());
        (BTreeSet::from([Atom::Null, Atom::Value]), None)
    };
    let values = written_values(&ast, ast.get(clause).expression, &mut |name| Ok(leaf(name)))
        .expect("valid expression");
    // `a is None` reads whether `a` may be None; an empty list never reads its value, and
    // `in ()` is FALSE, so the whole condition is never TRUE.
    assert!(never_true(&values));
    assert_eq!(visits, ["a", "c", "c"]);
}

/// tests/test_semantic_join_grouping.py::test_null_argument_does_not_visit_a_where_let
///
/// Q2 (a): the public half (no diagnostic for a 300-conjunct WHERE LET under a RIGHT JOIN); the
/// `_namespace_leaf` visit count has no Rust seam.
#[test]
fn test_null_argument_does_not_visit_a_where_let() {
    let repeated = vec!["orders.amount > 0"; 300].join(" and ");
    let source = format!(
        "{NULLING_HEADER}query result:\n{RIGHT_C}    let w = {repeated}\n    where w\n    select:\n        n = count(orders.id)\n"
    );
    let one = sm::completed("grouping_where_let", &source);
    let found: Vec<(&str, &pyvalue::PyStr)> = (one.completed.diagnostics.iter())
        .map(|d| (d.code.as_str(), &d.message))
        .collect();
    assert!(found.is_empty(), "{found:?}");
}

/// `PROJECT_SOURCE` of the Python file.
const PROJECT_SOURCE: &str = include_str!("join_grouping.pietto");

/// The module fixture `built`: the completed project's aggregation sets, one per current tail,
/// in the completion's schedule order of the joined queries.
struct Built {
    one: sm::One,
    aggregations: Vec<Arc<ProjectJoinedAggregationSet>>,
}

fn built(name: &str) -> Built {
    let one = sm::completed(name, PROJECT_SOURCE);
    let aggregations: Vec<_> = (one.completed.effective_outputs.current_tails.iter())
        .map(|tail| tail.window_set.aggregation_set.clone())
        .collect();
    assert!(!aggregations.is_empty());
    let expected: Vec<String> = (one.completed.completion.schedule.iter())
        .filter(|owner| match &owner.definition {
            pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652::Definition(
                Definition::QueryDef(id),
            ) => !one.ast.get(*id).join_clauses.is_empty(),
            _ => false,
        })
        .map(|owner| owner.identity.declared_name.clone())
        .collect();
    let actual: Vec<String> = (aggregations.iter())
        .flat_map(|values| values.results.iter())
        .map(input_filter_entry_name)
        .collect();
    assert!(!expected.is_empty());
    assert_eq!(actual, expected);
    Built { one, aggregations }
}

fn input_filter_entry_name(result: &ProjectJoinedAggregationResult) -> String {
    let input_filter = match result {
        ProjectJoinedAggregationResult::ProjectConcreteJoinedAggregation(r) => {
            ProjectJoinedRowFilterResult::ProjectConcreteJoinedRowFilter(r.input_filter.clone())
        }
        ProjectJoinedAggregationResult::ProjectNonConcreteJoinedAggregation(r) => {
            r.input_filter.clone()
        }
    };
    let entry = match &input_filter {
        ProjectJoinedRowFilterResult::ProjectConcreteJoinedRowFilter(f) => f.entry.clone(),
        ProjectJoinedRowFilterResult::ProjectNonConcreteJoinedRowFilter(f) => f.entry.clone(),
    };
    entry.owner.identity.declared_name.clone()
}

/// `_result(built, name)`.
fn result(built: &Built, name: &str) -> ProjectJoinedAggregationResult {
    let matches: Vec<_> = (built.aggregations.iter())
        .flat_map(|values| values.results.iter())
        .filter(|result| input_filter_entry_name(result) == name)
        .cloned()
        .collect();
    assert_eq!(matches.len(), 1, "{name}");
    matches[0].clone()
}

fn concrete(result: ProjectJoinedAggregationResult) -> Arc<ProjectConcreteJoinedAggregation> {
    match result {
        ProjectJoinedAggregationResult::ProjectConcreteJoinedAggregation(r) => r,
        _ => panic!("not concrete"),
    }
}

// `replace(carrier, ...)` of the joined-aggregation carriers: a field-for-field copy that the
// test changes, then `__post_init__`.

fn copy_aggregation(r: &ProjectConcreteJoinedAggregation) -> ProjectConcreteJoinedAggregation {
    ProjectConcreteJoinedAggregation {
        filter_set: r.filter_set.clone(),
        input_filter: r.input_filter.clone(),
        mode: r.mode,
        group_keys: r.group_keys.clone(),
        aggregates: r.aggregates.clone(),
        stage_outputs: r.stage_outputs.clone(),
        group_protections: r.group_protections.clone(),
        grain_linkages: r.grain_linkages.clone(),
        read_once: r.read_once,
        pair_linkages: r.pair_linkages.clone(),
        satisfying: r.satisfying.clone(),
        post_aggregate: r.post_aggregate.clone(),
        diagnostics: r.diagnostics.clone(),
    }
}

fn copy_protection(p: &ProjectJoinedGroupProtection) -> ProjectJoinedGroupProtection {
    ProjectJoinedGroupProtection {
        input_filter: p.input_filter.clone(),
        input_properties: p.input_properties.clone(),
        introduction_use: p.introduction_use.clone(),
        group_keys: p.group_keys.clone(),
        computed_keys: p.computed_keys.clone(),
        seed: p.seed.clone(),
        strict_keys: p.strict_keys.clone(),
        determinations: p.determinations.clone(),
        protected_factors: p.protected_factors.clone(),
    }
}

fn copy_linkage(l: &ProjectJoinedAggregateGrainLinkage) -> ProjectJoinedAggregateGrainLinkage {
    ProjectJoinedAggregateGrainLinkage {
        aggregate: l.aggregate.clone(),
        multifact_region: l.multifact_region.clone(),
        read_once: l.read_once,
        argument_factors: l.argument_factors.clone(),
        group_protection_factors: l.group_protection_factors.clone(),
        computed_key_factors: l.computed_key_factors.clone(),
        combined_seed: l.combined_seed.clone(),
        closure: l.closure.clone(),
        contextual_grain: l.contextual_grain.clone(),
        final_grain: l.final_grain.clone(),
        final_comparison: l.final_comparison.clone(),
        multiplicity_exposures: l.multiplicity_exposures.clone(),
        multiplicity_risks: l.multiplicity_risks.clone(),
        requirements: l.requirements.clone(),
    }
}

/// `replace(result, group_protections=protections)`.
fn with_protections(
    ast: &Ast,
    result: &ProjectConcreteJoinedAggregation,
    group_protections: Vec<Arc<ProjectJoinedGroupProtection>>,
) -> Result<(), PyError> {
    let forged = ProjectConcreteJoinedAggregation {
        group_protections,
        ..copy_aggregation(result)
    };
    forged.__post_init__(ast)
}

/// `replace(protection, computed_keys=())`.
fn without_computed_keys(
    protection: &ProjectJoinedGroupProtection,
) -> Result<Arc<ProjectJoinedGroupProtection>, PyError> {
    let forged = ProjectJoinedGroupProtection {
        computed_keys: Vec::new(),
        ..copy_protection(protection)
    };
    forged.__post_init__().map(|()| Arc::new(forged))
}

/// tests/test_semantic_join_grouping.py::test_computed_key_evidence_rejects_forged_sides
#[test]
fn test_computed_key_evidence_rejects_forged_sides() {
    let built = built("grouping_computed_sides");
    let ast = &built.one.ast;
    let result = concrete(result(&built, "computed_both_sides_key"));
    let ProjectJoinedAnyGroupKey::ProjectJoinedComputedGroupKeyOccurrence(band) =
        &result.group_keys[0]
    else {
        panic!("a computed group key")
    };
    let forged = ProjectJoinedComputedGroupKeyOccurrence {
        input_filter: band.input_filter.clone(),
        source_ordinal: band.source_ordinal,
        item: band.item,
        resolutions: band.resolutions.clone(),
        field_dependencies: band.field_dependencies[..1].to_vec(),
        value_type: band.value_type.clone(),
    };
    assert_py_err!(forged.__post_init__(ast), ValueError, "exact LET authority");
    assert_py_err!(
        without_computed_keys(&result.group_protections[1]),
        ValueError,
        "complete exact key evidence"
    );
    let [linkage] = &result.grain_linkages[..] else {
        panic!("one grain linkage")
    };
    let evidence = linkage
        .multifact_region
        .evidence()
        .expect("checked JOIN region");
    let factor = &linkage.final_grain.active[0];
    assert_py_err!(
        pietto_project_core::_project::project_multifact::_factor_set(
            &evidence.grain_index,
            &[factor.clone(), factor.clone()]
        ),
        ValueError,
        "exact comparison universe"
    );
    let forged_linkage = ProjectJoinedAggregateGrainLinkage {
        computed_key_factors: Vec::new(),
        ..copy_linkage(linkage)
    };
    let outcome = forged_linkage.__post_init__(ast).and_then(|()| {
        let forged = ProjectConcreteJoinedAggregation {
            grain_linkages: vec![Arc::new(forged_linkage)],
            ..copy_aggregation(&result)
        };
        forged.__post_init__(ast)
    });
    assert_py_err!(outcome, ValueError, "exact source order");
    // The concrete stage re-derives every side's record from the keys: a dropped, reordered or
    // re-membered record is refused, and so is a dropped proving record whose factors the
    // linkage still seeds.
    let [accounts_side, events_side] = &result.group_protections[..] else {
        panic!("two sides")
    };
    let forges: [Box<dyn Fn() -> Result<Vec<_>, PyError>>; 3] = [
        Box::new(|| Ok(vec![accounts_side.clone()])),
        Box::new(|| Ok(vec![events_side.clone(), accounts_side.clone()])),
        Box::new(|| {
            Ok(vec![
                without_computed_keys(accounts_side)?,
                events_side.clone(),
            ])
        }),
    ];
    for forged in forges {
        assert_py_err!(
            forged().and_then(|forged| with_protections(ast, &result, forged)),
            ValueError,
            "cover every group key"
        );
    }
    assert_py_err!(
        with_protections(ast, &result, vec![events_side.clone()]),
        ValueError,
        "exact source order"
    );
}

/// tests/test_semantic_join_grouping.py::test_collection_preserves_exact_current_tail_order_and_base_ledger
#[test]
fn test_collection_preserves_exact_current_tail_order_and_base_ledger() {
    let mut built = built("grouping_collection");
    let entries_before = built.one.completed.completion.entries.clone();
    let completion = built.one.completed.completion.clone();
    for aggregations in built.aggregations.clone() {
        let filters = aggregations.filter_set.clone();
        assert!(Arc::ptr_eq(&filters.completion, &completion));
        let current = filters
            .current_semantics
            .clone()
            .expect("current semantics");
        let owner = current.namespaces.binding_environment.ledger.owner.clone();
        let expected: Vec<_> = (entries_before.iter())
            .filter(|entry| Arc::ptr_eq(&entry.owner(), &owner))
            .collect();
        assert_eq!(expected.len(), 1);
        assert_eq!(filters.results.len(), expected.len());
        assert_eq!(aggregations.results.len(), filters.results.len());
        for (result, input_filter) in aggregations.results.iter().zip(&filters.results) {
            let (entry, joined, semantics) = match input_filter {
                ProjectJoinedRowFilterResult::ProjectConcreteJoinedRowFilter(f) => (
                    f.entry.clone(),
                    f.current_semantics.clone(),
                    Some(f.joined_semantics.clone()),
                ),
                ProjectJoinedRowFilterResult::ProjectNonConcreteJoinedRowFilter(f) => {
                    (f.entry.clone(), f.current_semantics.clone(), None)
                }
            };
            assert!(matches!(
                expected[0],
                ProjectEffectiveOutputEntry::ProjectEffectiveOutputTerminal(terminal)
                    if Arc::ptr_eq(terminal, &entry)
            ));
            assert!(joined.is_some_and(|joined| Arc::ptr_eq(&joined, &current)));
            assert!(semantics.is_none_or(|semantics| Arc::ptr_eq(&semantics, &current)));
            let same_input = match (result, input_filter) {
                (
                    ProjectJoinedAggregationResult::ProjectConcreteJoinedAggregation(r),
                    ProjectJoinedRowFilterResult::ProjectConcreteJoinedRowFilter(f),
                ) => Arc::ptr_eq(&r.input_filter, f),
                (ProjectJoinedAggregationResult::ProjectNonConcreteJoinedAggregation(r), f) => {
                    r.input_filter == *f
                }
                _ => false,
            };
            assert!(same_input);
        }
        // `replace(filters.results[0])`: an equal-looking copy through the constructor.
        let copy = match &filters.results[0] {
            ProjectJoinedRowFilterResult::ProjectConcreteJoinedRowFilter(first) => {
                ProjectJoinedRowFilterResult::ProjectConcreteJoinedRowFilter(
                    ProjectConcreteJoinedRowFilter::new(
                        &built.one.ast,
                        first.completion.clone(),
                        first.entry.clone(),
                        first.current_semantics.clone(),
                        first.kind,
                        first.namespace.clone(),
                        first.where_clause,
                        first.expression_analysis.clone(),
                        first.preservation.clone(),
                        first.diagnostics.clone(),
                        first.retention_effects.clone(),
                    ),
                )
            }
            ProjectJoinedRowFilterResult::ProjectNonConcreteJoinedRowFilter(first) => {
                ProjectJoinedRowFilterResult::ProjectNonConcreteJoinedRowFilter(
                    ProjectNonConcreteJoinedRowFilter::new(
                        &built.one.ast,
                        first.completion.clone(),
                        first.entry.clone(),
                        first.current_semantics.clone(),
                        first.namespace.clone(),
                        first.where_clause,
                        first.expression_analysis.clone(),
                        first.reason,
                        first.diagnostics.clone(),
                    ),
                )
            }
        };
        let ast = &mut built.one.ast;
        assert_py_err!(
            build_project_joined_aggregation(ast, &filters, &copy),
            ValueError,
            "exact Slice-8 membership"
        );
    }
    assert!(built.one.completed.completion.entries == entries_before);
}

/// tests/test_semantic_join_grouping.py::test_evidence_carriers_reject_forged_protection_grain_pair_and_output
#[test]
fn test_evidence_carriers_reject_forged_protection_grain_pair_and_output() {
    let built = built("grouping_carriers");
    let ast = &built.one.ast;
    let absorbed = concrete(result(&built, "fanout_absorbed"));
    let ProjectJoinedAggregationResult::ProjectNonConcreteJoinedAggregation(chasm) =
        result(&built, "ambiguous_chasm")
    else {
        panic!("a non-concrete chasm")
    };
    let protection = ProjectJoinedGroupProtection {
        protected_factors: Vec::new(),
        ..copy_protection(&absorbed.group_protections[0])
    };
    assert_py_err!(protection.__post_init__(), ValueError, "proven STRICT key");
    let linkage = ProjectJoinedAggregateGrainLinkage {
        argument_factors: Vec::new(),
        ..copy_linkage(&absorbed.grain_linkages[0])
    };
    assert_py_err!(
        linkage.__post_init__(ast),
        ValueError,
        "exact Phase-62 roots"
    );
    let pair = &chasm.pair_linkages[0];
    let pair = ProjectJoinedAggregatePairLinkage {
        left: pair.left.clone(),
        right: pair.right.clone(),
        grain_comparison: pair.grain_comparison.clone(),
        common_grain: pair.common_grain.clone(),
        chasm_candidates: Vec::new(),
        structural: pair.structural,
        finer: pair.finer.clone(),
        multiplicity_risks: pair.multiplicity_risks.clone(),
        requirements: pair.requirements.clone(),
    };
    assert_py_err!(
        pair.__post_init__(),
        ValueError,
        "replay exact grain evidence"
    );
    let output = &absorbed.stage_outputs[0];
    let output = ProjectJoinedStageOutputOccurrence {
        input_filter: output.input_filter.clone(),
        selected_output_ordinal: output.selected_output_ordinal,
        item: output.item,
        output_name: "forged".to_owned(),
        role: output.role,
        value_type: output.value_type.clone(),
        group_key: output.group_key.clone(),
        aggregate: output.aggregate.clone(),
        composition: output.composition.clone(),
        composition_aggregates: output.composition_aggregates.clone(),
        composition_group_keys: output.composition_group_keys.clone(),
    };
    assert_py_err!(output.__post_init__(ast), ValueError, "selected occurrence");
}

/// `_PRODUCED_KEY` of the Python file.
const PRODUCED_KEY: &str = "shape Customer:\n    id: Int\n    slot: Int\n    customer_key = unique(id)\nshape Order:\n    id: Int\n    customer_id: Int\n    order_key = unique(id)\nsource customers: Customer = postgres.table(\"customers\")\nsource orders: Order = postgres.table(\"orders\")\nquery m_source:\n{producer}query p:\n    from customers\n    let m = m_source\n    inner join m on m.k == customers.id\n    select:\n        total = sum(customers.slot)\n";

/// tests/test_semantic_join_grouping.py::test_an_on_matches_the_key_of_the_materialized_input
#[test]
fn test_an_on_matches_the_key_of_the_materialized_input() {
    let source = PRODUCED_KEY.replace(
        "{producer}",
        "    from orders\n    let z = id\n    select:\n        k = z\n",
    );
    let one = sm::completed("grouping_materialized_on", &source);
    let completed: &ProjectConcreteCompletedSemanticResult = &one.completed;
    let regions: Vec<_> = (completed.effective_outputs.current_regions.iter())
        .filter(|region| region.ledger.owner.identity.declared_name == "p")
        .collect();
    let [region] = regions[..] else {
        panic!("one region of p")
    };
    let [condition] = &region.operative[..] else {
        panic!("one operative condition")
    };
    let scope = region.input_scope.clone().expect("an input scope");
    // `m.k == customers.id` matches the key of each input.
    assert_eq!(condition.key_matches.len(), scope.bindings.len());
    assert_eq!(scope.bindings.len(), region.input_properties.len());
    for ((key_match, item), properties) in (condition.key_matches.iter())
        .zip(&scope.bindings)
        .zip(&region.input_properties)
    {
        assert!(Arc::ptr_eq(&key_match.binding, &item.binding));
        assert!(Arc::ptr_eq(&key_match.properties, properties));
    }
    let reversed: Vec<_> = region.input_properties.iter().rev().cloned().collect();
    for materialized in [reversed, region.input_properties[..1].to_vec()] {
        assert_py_err!(
            py_panic(|| ProjectCurrentPreMatchInputs::new(
                &one.ast,
                scope.clone(),
                condition.r#use.clone(),
                Vec::new(),
                materialized,
            )),
            ValueError,
            "(foreign|every scope binding)"
        );
    }
}

/// tests/test_semantic_join_grouping.py::test_joined_composition_preserves_every_real_leaf_and_outer_type
///
/// Parametrized over `kind` x `empty`; `replace(repeated, composition_aggregates=...[:1])` is a
/// field-for-field copy with the leaves cut, then `__post_init__`.
#[test]
fn test_joined_composition_preserves_every_real_leaf_and_outer_type() {
    use pietto_semantic::semantic::model::EffectiveNullability;
    let prefix = PROJECT_SOURCE
        .split("query absent_stage:")
        .next()
        .expect("a prefix");
    for kind in ["inner", "left", "right", "full"] {
        for empty in [false, true] {
            let where_ = if empty { "    where False\n" } else { "" };
            let source = format!(
                "{prefix}query composed:\n    from accounts\n    let event = events\n    {kind} join event on account_events(accounts, event)\n    let bucket = abs(accounts.id)\n{where_}    group by:\n        accounts.id\n        event.id\n        bucket\n    select:\n        shifted = bucket + 1\n        total = coalesce(sum(event.metric), 0)\n        repeated = coalesce(sum(event.metric), 0) + coalesce(sum(event.metric), 0)\n        ratio = sum(event.metric) * 100 / count()\n        literal = 7\n        direct = count()\n        both = coalesce(sum(accounts.metric), 0) + coalesce(sum(event.metric), 0)\n    having:\n        total >= 0\n    order by total\n"
            );
            let one = sm::completed(&format!("grouping_composition_{kind}_{empty}"), &source);
            let first = (one.completed.effective_outputs.current_tails.iter())
                .flat_map(|tail| tail.window_set.aggregation_set.results.iter())
                .next()
                .expect("a joined aggregation")
                .clone();
            let ProjectJoinedAggregationResult::ProjectConcreteJoinedAggregation(result) = first
            else {
                panic!("not concrete: {kind} {empty}")
            };
            assert_eq!(result.aggregates.len(), 8);
            assert_eq!(result.grain_linkages.len(), 8);
            assert_eq!(result.pair_linkages.len(), 28);
            for (link, aggregate) in result.grain_linkages.iter().zip(&result.aggregates) {
                assert!(Arc::ptr_eq(&link.aggregate, aggregate));
            }
            let leaves: Vec<_> = (result.stage_outputs.iter())
                .flat_map(|output| match &output.aggregate {
                    Some(aggregate) => vec![aggregate.clone()],
                    None => output.composition_aggregates.clone(),
                })
                .collect();
            assert_eq!(leaves.len(), result.aggregates.len());
            for (leaf, aggregate) in leaves.iter().zip(&result.aggregates) {
                assert!(Arc::ptr_eq(leaf, aggregate));
            }
            let total = &result.stage_outputs[1];
            assert_eq!(total.value_type.nullability, EffectiveNullability::NonNull);
            assert_eq!(
                total.composition_aggregates[0]
                    .result_value_type
                    .nullability,
                EffectiveNullability::NonNull
            );
            let repeated = &result.stage_outputs[2];
            let [left, right] = &repeated.composition_aggregates[..] else {
                panic!("two leaves")
            };
            assert!(left.call != right.call && left.item == right.item);
            assert!(Arc::ptr_eq(
                &left.field_dependencies[0].field_semantics,
                &right.field_dependencies[0].field_semantics
            ));
            assert_eq!(result.stage_outputs[0].composition_group_keys.len(), 1);
            assert!(result.stage_outputs[4].composition_aggregates.is_empty());
            let satisfying = result.satisfying.as_ref().expect("a satisfying analysis");
            let pietto_project_core::_project::project_joined_aggregation::ProjectJoinedSatisfyingReference::ProjectJoinedSatisfyingOutputReference(reference) =
                &satisfying.references[0]
            else {
                panic!("an output reference")
            };
            assert!(Arc::ptr_eq(&reference.output, total));
            let forged = ProjectJoinedStageOutputOccurrence {
                input_filter: repeated.input_filter.clone(),
                selected_output_ordinal: repeated.selected_output_ordinal,
                item: repeated.item,
                output_name: repeated.output_name.clone(),
                role: repeated.role,
                value_type: repeated.value_type.clone(),
                group_key: repeated.group_key.clone(),
                aggregate: repeated.aggregate.clone(),
                composition: repeated.composition.clone(),
                composition_aggregates: repeated.composition_aggregates[..1].to_vec(),
                composition_group_keys: repeated.composition_group_keys.clone(),
            };
            assert_py_err!(forged.__post_init__(&one.ast), ValueError, "complete exact");

            // The same COUNT type does not make a different occurrence interchangeable.
            let direct = &result.stage_outputs[5];
            let count = &result.stage_outputs[3].composition_aggregates[1];
            assert!(Arc::ptr_eq(&count.result_value_type, &direct.value_type));
            let swapped = ProjectJoinedStageOutputOccurrence {
                input_filter: direct.input_filter.clone(),
                selected_output_ordinal: direct.selected_output_ordinal,
                item: direct.item,
                output_name: direct.output_name.clone(),
                role: direct.role,
                value_type: direct.value_type.clone(),
                group_key: None,
                aggregate: Some(count.clone()),
                composition: None,
                composition_aggregates: Vec::new(),
                composition_group_keys: Default::default(),
            };
            assert_py_err!(
                swapped.__post_init__(&one.ast),
                ValueError,
                "exact aggregate occurrence"
            );
        }
    }
}

#[test]
fn joined_string_aggregate_keeps_delimiter_and_repeated_keys_out_of_grain() {
    use pietto_project_core::_project::project_joined_aggregation::ProjectJoinedAggregateOccurrence;
    let (prefix, _) = PROJECT_SOURCE
        .split_once("query absent_stage:")
        .expect("a prefix");
    let source = format!(
        "{prefix}query names:\n    from accounts\n    let event = events\n    inner join event on account_events(accounts, event)\n    select labels = lower(string_agg(event.label, accounts.label, order by event.id, event.id desc))\n"
    );
    let one = sm::completed("joined_ordered_string", &source);
    assert!(one.completed.ok, "{:?}", one.completed.diagnostics);
    let result = one
        .completed
        .effective_outputs
        .current_tails
        .iter()
        .flat_map(|tail| &tail.window_set.aggregation_set.results)
        .next();
    let Some(ProjectJoinedAggregationResult::ProjectConcreteJoinedAggregation(result)) = result
    else {
        panic!("a concrete joined aggregation")
    };
    let output = &result.stage_outputs[0];
    let aggregate = &output.composition_aggregates[0];
    assert_eq!(aggregate.field_dependencies.len(), 1);
    assert_eq!(aggregate.extra_argument_analyses.len(), 3);
    let leaf = &output.composition.as_ref().expect("a composition").leaves[0];
    let call = one.ast.get(aggregate.call);
    assert!(
        call.arguments
            .iter()
            .all(|part| leaf.argument_value_types.contains_key(part))
    );
    for key in &call.aggregate_order_by {
        assert!(
            leaf.argument_value_types
                .contains_key(&one.ast.get(*key).expression)
        );
    }
    let mut swapped = ProjectJoinedAggregateOccurrence {
        input_filter: aggregate.input_filter.clone(),
        selected_output_ordinal: aggregate.selected_output_ordinal,
        item: aggregate.item,
        call: aggregate.call,
        function_name: aggregate.function_name.clone(),
        argument_analysis: aggregate.argument_analysis.clone(),
        field_dependencies: aggregate.field_dependencies.clone(),
        extra_argument_analyses: aggregate.extra_argument_analyses.clone(),
        result_value_type: aggregate.result_value_type.clone(),
    };
    swapped.extra_argument_analyses.swap(1, 2);
    assert_py_err!(
        swapped.__post_init__(&one.ast),
        ValueError,
        "exact namespace typing"
    );
}

/// The plan of JOIN rows has no form for a generator over the group. No pass leaves one there; if one
/// did, the project would report it, and `check` would not pass what emission refuses.
#[test]
fn a_generator_left_over_joined_rows_is_an_error_of_the_project() {
    let mut built = built("joined_generator");
    let aggregation = concrete(result(&built, "global_safe"));
    let sum = &aggregation.aggregates[0];
    let ast = &mut built.one.ast;
    let mut call = ast.get(sum.call).clone();
    let generator = GeneratorExpr {
        span: call.span.clone(),
        body: call.arguments[0],
        binding_name: "o".to_owned(),
        binding_span: call.span.clone(),
        source: vec!["group".to_owned()],
        source_span: call.span.clone(),
        condition: None,
        source_read: None,
    };
    call.arguments = vec![Expr::GeneratorExpr(ast.push(generator))];
    let call = Expr::CallExpr(ast.push(call));
    let (input, ordinal) = (&sum.input_filter, sum.selected_output_ordinal);
    let ProjectJoinedAggregateResult::ProjectJoinedAggregateIssue(issue) =
        _aggregate_attempt(ast, input, ordinal, sum.item, Some(call)).expect("an attempt")
    else {
        panic!("a generator over JOIN rows is no aggregate")
    };
    let messages: Vec<_> = (issue.diagnostics.iter())
        .map(|item| {
            (
                item.code.as_str(),
                item.message.as_str().unwrap_or_default(),
            )
        })
        .collect();
    let refusal = "sum(... for o in group ...) over JOIN rows is not available yet";
    assert!(
        matches!(&messages[..], [("PIE-S2334", text)] if text.starts_with(refusal)),
        "{messages:?}"
    );
}

/// tests/test_semantic_join_grouping.py::test_modern_predicate_reverse_proof_uses_whole_accumulated_left_key
///
/// Ported by l5orphans (the row read `_completed` and `project_current_joins`, no crate test
/// read them). Python's two `isinstance(..., ProjectCurrentBinaryJoin)` checks are type-enforced:
/// `ProjectCurrentJoinRegion::joins` holds only binary joins.
#[test]
fn test_modern_predicate_reverse_proof_uses_whole_accumulated_left_key() {
    let source = "shape Row:\n    id: Int\n    tenant: Int\n    row_key = unique(id, tenant)\nshape Many:\n    id: Int\nsource lhs: Row = postgres.table(\"lhs\")\nsource rhs: Row = postgres.table(\"rhs\")\nsource events: Many = postgres.table(\"events\")\nrelationship SameId(a: Row, b: Row):\n    a.id == b.id\nrelationship SameTenant(a: Row, b: Row):\n    a.tenant == b.tenant\nquery result:\n    from lhs\n    let e = events\n    left join e on lhs.id == e.id\n    let r = rhs\n    left join r on SameId(lhs, r) and SameTenant(lhs, r)\n    select:\n        id = lhs.id\n        matched = r.id\n";
    let one = sm::completed("grouping_reverse_proof", source);
    let completed: &ProjectConcreteCompletedSemanticResult = &one.completed;
    assert!(completed.ok, "{:?}", completed.diagnostics);
    let regions: Vec<_> = (completed.effective_outputs.current_regions.iter())
        .filter(|region| region.ledger.owner.identity.declared_name == "result")
        .collect();
    let [region] = regions[..] else {
        panic!("one region of result")
    };
    let [first, second] = &region.joins[..] else {
        panic!("two joins")
    };
    assert!(current_forward_at_most_one(&second.condition));
    let accumulated = &second.condition.ledger.bindings[0];
    assert!((second.condition.key_matches.iter()).any(|m| Arc::ptr_eq(&m.binding, accumulated)));
    assert_eq!(region.join_properties.len(), 2);
    for (join, step) in [first, second].into_iter().zip(&region.join_properties) {
        assert!(Arc::ptr_eq(join, &step.join()));
        assert!(step.relational.keys.is_empty());
    }
}
