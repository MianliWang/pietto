//! `tests/test_plan_grouped.py`: real aggregate boundaries and exact determinant/output evidence.
//! The corpus source `_joined_aggregates()` is `tests/fixtures/forge_l5fp_plan2/
//! joined_aggregates.pietto` (written by `stage2/prep/l5fp-plan2/dump_grouped.py`).

use std::path::PathBuf;
use std::sync::Arc;

use pietto_ast::ast_nodes::QueryDef;
use pietto_plan::_project::project_sql_plan::{
    ProjectSQLDemand, ProjectSQLOriginRole, ProjectSQLPlan, ProjectSQLPlanRef,
};
use pietto_plan::_project::project_sql_plan_aggregation::{
    GroupKey, ProjectSQLAggregateEmptyInput, ProjectSQLResultReference, Reference, composition_fact,
};
use pietto_plan::_project::project_sql_plan_expressions::{
    ProjectSQLExpression as X, ProjectSQLExpressionRole, ProjectSQLSite, ProjectSQLStagePort,
    ProjectSQLStagePortKind,
};
use pietto_plan::_project::project_sql_plan_inspection::inspect_project_sql_plan;
use pietto_plan::_project::project_sql_plan_verification::ProjectSQLPlanVerification;
use pietto_plan::py::ProjectRowFieldOrLetBindingEtc4210bf as PortKey;
use pietto_plan::py::ProjectRowFieldOrValueType;
use pietto_plan::py::ProjectSQLPlanOrProjectSQLPlanUnavailable as Plan;
use pietto_plan::py::ProjectSQLPlanScopeOrProjectSQLPlanRef as Subject;
use pietto_project_core::_project::module_catalog::occ_def_raw;
use pietto_project_core::_project::project_joined_aggregation::{
    ProjectJoinedAggregationMode, ProjectJoinedSatisfyingOutputReference,
};

use crate::forge::{self, Graft, Roots};
use crate::forge_l5fp_plan2::common::{PRESERVE, plan_product};

/// The source of `tests/fixtures/forge_l5fp_plan2/<name>.pietto`.
fn fixture(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/forge_l5fp_plan2")
        .join(format!("{name}.pietto"));
    std::fs::read_to_string(path).expect("source")
}

/// The module fixture `aggregation_plans`: two `_joined_aggregates()` products (one arena).
fn aggregation_plans() -> (
    Roots,
    Arc<ProjectSQLPlan>,
    Arc<ProjectSQLPlanVerification>,
    Arc<ProjectSQLPlan>,
) {
    let source = fixture("joined_aggregates");
    let mut roots = forge::many("aggregation_plans", &[&source, &source], false);
    let other = plan_product(&roots.remove(1)).0;
    let roots = roots.remove(0);
    let (plan, checked) = plan_product(&roots);
    (roots, plan, checked, other)
}

/// tests/test_plan_grouped.py::test_aggregate_inventories_are_complete
#[test]
fn test_aggregate_inventories_are_complete() {
    let (roots, plan, _, other) = aggregation_plans();
    macro_rules! inventories {
        ($($inventory:ident),*) => {$(
            for mutation in ["empty", "duplicate", "foreign"] {
                let values = &plan.$inventory;
                let changed = match mutation {
                    "empty" => vec![],
                    // `(*values, values[0])`.
                    "duplicate" => values.iter().chain([&values[0]]).cloned().collect(),
                    _ => other.$inventory.clone(),
                };
                assert!(
                    !roots.verified(graft!(plan, $inventory = changed), PRESERVE),
                    "{} {mutation}",
                    stringify!($inventory)
                );
            }
        )*};
    }
    inventories!(
        aggregations,
        group_keys,
        aggregates,
        aggregate_projections,
        aggregate_risks,
        origins,
        demands
    );
}

/// tests/test_plan_grouped.py::test_aggregate_witness_fields_are_bound
///
/// `position=True` (`group_keys`, `aggregates`) is type-enforced: `position` is `i64`.
#[test]
fn test_aggregate_witness_fields_are_bound() {
    let (roots, plan, _, other) = aggregation_plans();
    macro_rules! witness {
        ($inventory:ident, $index:expr, $field:ident, |$target:ident, $foreign:ident| $value:expr) => {{
            let values = &plan.$inventory;
            let ($target, $foreign) = (&values[$index], &other.$inventory[$index]);
            let _ = ($target, $foreign);
            let mutated = Arc::new(graft!($target, $field = $value));
            let changed = forge::with_entry(values, $index, |_| mutated.clone());
            assert!(
                !roots.verified(graft!(plan, $inventory = changed), PRESERVE),
                "{}.{}",
                stringify!($inventory),
                stringify!($field)
            );
        }};
    }
    witness!(aggregations, 0, mode, |t, f| {
        ProjectJoinedAggregationMode::Global
    });
    witness!(aggregations, 0, keys, |t, f| vec![]);
    witness!(aggregations, 0, results, |t, f| vec![]);
    witness!(aggregations, 0, empty_input, |t, f| {
        ProjectSQLAggregateEmptyInput::OneGlobalRow
    });
    witness!(group_keys, 0, source, |t, f| f.source.clone());
    witness!(group_keys, 0, input, |t, f| t.result.clone());
    witness!(group_keys, 0, result, |t, f| t.input.clone());
    witness!(aggregates, 1, source, |t, f| f.source.clone());
    witness!(aggregates, 1, arguments, |t, f| vec![]);
    witness!(aggregates, 1, result, |t, f| f.result.clone());
    witness!(aggregate_projections, 0, source, |t, f| f.source.clone());
    witness!(aggregate_projections, 0, input, |t, f| plan.input_ports[0]
        .r#ref
        .clone());
    witness!(aggregate_projections, 0, export, |t, f| f.export.clone());
    witness!(aggregate_risks, 0, source, |t, f| f.source.clone());
    witness!(aggregate_risks, 0, aggregation, |t, f| f
        .aggregation
        .clone());
}

/// `hasattr(e, "port")`.
fn has_port(e: &X) -> bool {
    matches!(
        e,
        X::ProjectSQLReference(_)
            | X::ProjectSQLJoinedReference(_)
            | X::ProjectSQLMatchReference(_)
            | X::ProjectSQLAnyReference(_)
            | X::ProjectSQLListOperation(_)
            | X::ProjectSQLResultReference(_)
            | X::ProjectSQLWindowReference(_)
    )
}

/// tests/test_plan_grouped.py::test_aggregate_expression_uses_cannot_capture_foreign_values
#[test]
fn test_aggregate_expression_uses_cannot_capture_foreign_values() {
    let (roots, plan, checked, other) = aggregation_plans();
    for what in [
        "predicate_reference",
        "predicate_type",
        "argument_type",
        "site_scope",
        "result_scope",
    ] {
        let role = match what {
            "argument_type" => ProjectSQLExpressionRole::AggregateArgument,
            _ => ProjectSQLExpressionRole::Satisfying,
        };
        let site = (plan.expression_sites.iter())
            .find(|s| s.role() == role)
            .expect("site");
        let value = (plan.expressions.iter())
            .find(|e| Arc::ptr_eq(e.site().r#ref(), site.r#ref()) && has_port(e))
            .expect("value");
        let foreign = (other.expressions.iter())
            .find(|e| e.site().role() == role && has_port(e))
            .expect("foreign");
        let candidate = match what {
            "site_scope" => {
                let ProjectSQLSite::ProjectSQLAggregateSite(s) = site else {
                    panic!("{what}: not an aggregate site")
                };
                let changed = ProjectSQLSite::ProjectSQLAggregateSite(Arc::new(graft!(
                    s,
                    block = plan.blocks[0].r#ref.clone()
                )));
                let sites = (plan.expression_sites.iter())
                    .map(|x| match Arc::ptr_eq(x.r#ref(), site.r#ref()) {
                        true => changed.clone(),
                        false => x.clone(),
                    })
                    .collect();
                graft!(plan, expression_sites = sites)
            }
            _ => {
                let changed = match (what, value, foreign) {
                    (
                        "predicate_reference",
                        X::ProjectSQLResultReference(v),
                        X::ProjectSQLResultReference(f),
                    ) => X::ProjectSQLResultReference(Arc::new(graft!(
                        v,
                        reference = f.reference.clone()
                    ))),
                    ("result_scope", X::ProjectSQLResultReference(v), _) => {
                        X::ProjectSQLResultReference(Arc::new(graft!(
                            v,
                            port = plan.stage_ports[0].r#ref.clone()
                        )))
                    }
                    (_, value, _) => {
                        // `_graft(foreign.value_type)`: an equal value type with a new identity.
                        let value_type = Arc::new((*foreign_value_type(foreign)).clone());
                        macro_rules! retyped {
                            ($($variant:ident),*) => {
                                match value {
                                    $(X::$variant(v) => X::$variant(Arc::new(graft!(v, value_type = value_type))),)*
                                    _ => panic!("{what}: an expression this port does not forge"),
                                }
                            };
                        }
                        retyped!(
                            ProjectSQLResultReference,
                            ProjectSQLReference,
                            ProjectSQLJoinedReference
                        )
                    }
                };
                let expressions = (plan.expressions.iter())
                    .map(|e| match Arc::ptr_eq(e.r#ref(), value.r#ref()) {
                        true => changed.clone(),
                        false => e.clone(),
                    })
                    .collect();
                graft!(plan, expressions = expressions)
            }
        };
        let candidate = Arc::new(candidate);
        let result = (roots.verify(&Plan::ProjectSQLPlan(candidate.clone()), PRESERVE))
            .unwrap_or_else(|error| panic!("{what}: verification raised {error:?}"));
        assert!(!result.verified(), "{what}: still verifies");
        let grafted = Arc::new(graft!(checked, plan = Plan::ProjectSQLPlan(candidate)));
        assert_py_err!(
            inspect_project_sql_plan(&roots.ast, &grafted),
            ValueError,
            "VERIFIED"
        );
    }
}

/// `foreign.value_type`.
fn foreign_value_type(e: &X) -> Arc<pietto_semantic::semantic::model::ValueType> {
    match e {
        X::ProjectSQLResultReference(f) => f.value_type.clone(),
        X::ProjectSQLReference(f) => f.value_type.clone(),
        X::ProjectSQLJoinedReference(f) => f.value_type.clone(),
        _ => panic!("a foreign value this port does not read"),
    }
}

/// `_pietto_plan_aggregate._ordinary(body)` (family `postgres`, kind `query`).
fn ordinary(body: &str) -> String {
    format!(
        "shape Row:\n    id: Int\n    value: Int | None\nsource rows: Row = postgres.table(\"rows\")\nquery result:\n    from rows\n{body}"
    )
}

/// The stage port `r` names.
fn port<'a>(plan: &'a ProjectSQLPlan, r: &Arc<ProjectSQLPlanRef>) -> &'a Arc<ProjectSQLStagePort> {
    (plan.stage_ports.iter())
        .find(|p| Arc::ptr_eq(&p.r#ref, r))
        .expect("port")
}

/// tests/test_plan_grouped.py::test_plan_computed_let_determinant_reads_only_its_own_let_port
#[test]
fn test_plan_computed_let_determinant_reads_only_its_own_let_port() {
    let roots = forge::roots(
        "computed_let",
        &ordinary(
            "    let computed = id + 1\n    let other = id + 2\n    group by:\n        computed\n    select:\n        computed\n        total = count()\n        top = max(other)\n",
        ),
    );
    let (plan, _) = plan_product(&roots);
    let ast = &roots.ast;
    let definition =
        (ast.cast::<QueryDef>(occ_def_raw(&roots.selected.definition))).expect("query");
    let clause = ast.get(definition).let_clause.expect("let clause");
    let [computed, other] = ast.get(clause).bindings[..] else {
        panic!("two bindings")
    };
    let [stage] = plan.aggregations.as_slice() else {
        panic!("one aggregation")
    };
    let [key] = plan.group_keys.as_slice() else {
        panic!("one group key")
    };
    let GroupKey::ProjectComputedGroupKeyFact(source) = &key.source else {
        panic!("not a computed group key")
    };
    assert!(matches!(
        stage.authority.keys.as_slice(),
        [GroupKey::ProjectComputedGroupKeyFact(s)] if Arc::ptr_eq(s, source)
    ));
    assert_eq!(source.binding, computed);
    assert!(matches!(&port(&plan, &key.input).key, PortKey::LetBinding(b) if *b == computed));
    assert!(matches!(
        &port(&plan, &key.result).type_evidence,
        ProjectRowFieldOrValueType::ValueType(v) if Arc::ptr_eq(v, &source.value_type)
    ));
    let kinds: Vec<_> = plan.blocks.iter().map(|b| b.kind.value()).collect();
    assert_eq!(kinds, ["let", "let", "aggregate", "projection"]);
    let exports: Vec<_> = (plan.exports.iter())
        .map(|p| p.identity.name.as_str())
        .collect();
    assert_eq!(exports, ["computed", "total", "top"]);
    let block = &port(&plan, &key.input).block;
    let foreign = (plan.stage_ports.iter())
        .find(|p| {
            Arc::ptr_eq(&p.block, block)
                && p.kind == ProjectSQLStagePortKind::Input
                && matches!(&p.key, PortKey::LetBinding(b) if *b == other)
        })
        .expect("foreign");
    let forged = Arc::new(graft!(key, input = foreign.r#ref.clone()));
    assert!(!roots.verified(graft!(plan, group_keys = vec![forged]), PRESERVE));
}

/// `_pietto_plan_aggregate._group_source(visible=visible, keys=keys)` (family `postgres`, kind
/// `query`).
fn group_source(visible: &[(&str, &str)], keys: &[&str]) -> String {
    let selected: String = (visible.iter())
        .map(|(name, expression)| format!("        {name} = {expression}\n"))
        .collect();
    let grouped: String = keys.iter().map(|key| format!("        {key}\n")).collect();
    format!(
        "shape Row:\n    id: Int\n    key: Int | None\n    id_key = unique(id)\nsource lhs: Row = postgres.table(\"lhs\")\nsource rhs: Row = postgres.table(\"rhs\")\nquery result:\n    from lhs\n    let r = rhs\n    left join r on lhs.id == r.id\n    group by:\n{grouped}    select:\n{selected}        total = count()\n"
    )
}

/// tests/test_plan_grouped.py::test_plan_joined_computed_determinant_reads_only_its_own_let_port
///
/// S05j: a determinant computed from both JOIN sides reads its LET port.
#[test]
fn test_plan_joined_computed_determinant_reads_only_its_own_let_port() {
    // `_joined_let(source, lets)`.
    let source = group_source(&[("b", "later")], &["later"]).replace(
        "    group by:\n",
        "    let later = lhs.id > r.key\n    group by:\n",
    );
    let roots = forge::roots("joined_computed", &source);
    let (plan, _) = plan_product(&roots);
    let [stage] = plan.aggregations.as_slice() else {
        panic!("one aggregation")
    };
    let [key] = plan.group_keys.as_slice() else {
        panic!("one group key")
    };
    let GroupKey::ProjectJoinedComputedGroupKeyOccurrence(source) = &key.source else {
        panic!("not a joined computed group key")
    };
    assert!(matches!(
        stage.authority.keys.as_slice(),
        [GroupKey::ProjectJoinedComputedGroupKeyOccurrence(s)] if Arc::ptr_eq(s, source)
    ));
    let occurrence = source.let_value().occurrence.clone();
    assert!(matches!(
        &port(&plan, &key.input).key,
        PortKey::ProjectJoinedLetOccurrence(o) if Arc::ptr_eq(o, &occurrence)
    ));
    assert!(matches!(
        &port(&plan, &key.result).type_evidence,
        ProjectRowFieldOrValueType::ValueType(v) if Arc::ptr_eq(v, &source.value_type)
    ));
    let exports: Vec<_> = (plan.exports.iter())
        .map(|p| p.identity.name.as_str())
        .collect();
    assert_eq!(exports, ["b", "total"]);
    let block = &port(&plan, &key.input).block;
    let foreign = (plan.stage_ports.iter())
        .find(|p| {
            Arc::ptr_eq(&p.block, block)
                && p.kind == ProjectSQLStagePortKind::Input
                && !matches!(&p.key, PortKey::ProjectJoinedLetOccurrence(o) if Arc::ptr_eq(o, &occurrence))
        })
        .expect("foreign");
    let forged = Arc::new(graft!(key, input = foreign.r#ref.clone()));
    assert!(!roots.verified(graft!(plan, group_keys = vec![forged]), PRESERVE));
}

/// `demand.subject`.
fn demand_subject(demand: &ProjectSQLDemand) -> &Arc<ProjectSQLPlanRef> {
    macro_rules! subject {
        ($($variant:ident),+) => {
            match demand {
                $(ProjectSQLDemand::$variant(d) => &d.subject,)+
            }
        };
    }
    subject!(
        ProjectSQLLiteralDemand,
        ProjectSQLSetDemand,
        ProjectSQLValuesDemand,
        ProjectSQLResultDemand,
        ProjectSQLSourceRealizationDemand,
        ProjectSQLExportRepresentationDemand,
        ProjectSQLExpressionDemand,
        ProjectSQLStageValueDemand,
        ProjectSQLFilterDemand,
        ProjectSQLScopeDemand,
        ProjectSQLJoinDemand,
        ProjectSQLAggregateDemand,
        ProjectSQLWindowDemand,
        ProjectSQLCollectionDemand
    )
}

/// tests/test_plan_grouped.py::test_aggregate_origin_roles_and_demand_sites_are_mandatory
#[test]
fn test_aggregate_origin_roles_and_demand_sites_are_mandatory() {
    let (roots, plan, _, _) = aggregation_plans();
    for role in [
        "group_key",
        "aggregate",
        "aggregate_projection",
        "aggregate_risk",
    ] {
        let index = (plan.origins.iter())
            .position(|o| o.role.value() == role)
            .expect("origin");
        let origin = &plan.origins[index];
        let changed = Arc::new(graft!(origin, role = ProjectSQLOriginRole::Expression));
        let origins = forge::with_entry(&plan.origins, index, |_| changed.clone());
        assert!(
            !roots.verified(graft!(plan, origins = origins), PRESERVE),
            "{role} origin"
        );
        let Subject::ProjectSQLPlanRef(subject) = &origin.subject else {
            panic!("{role}: a scope subject")
        };
        let demand_index = (plan.demands.iter())
            .position(|d| Arc::ptr_eq(demand_subject(d), subject))
            .expect("demand");
        let demands = (plan.demands.iter().enumerate())
            .filter(|(i, _)| *i != demand_index)
            .map(|(_, d)| d.clone())
            .collect();
        assert!(
            !roots.verified(graft!(plan, demands = demands), PRESERVE),
            "{role} demand"
        );
    }
}

/// tests/test_plan_grouped.py::test_plan_grouped_composition_reads_hidden_key_and_all_aggregates
#[test]
fn test_plan_grouped_composition_reads_hidden_key_and_all_aggregates() {
    let roots = forge::roots(
        "grouped_composition",
        &ordinary(
            "    group by:\n        id\n    select:\n        label = id + 1\n        total = coalesce(sum(value), 0) + id\n        direct = count()\n        fixed = 7\n",
        ),
    );
    let (plan, _) = plan_product(&roots);
    assert_eq!(plan.group_keys.len(), 1);
    assert_eq!(plan.aggregates.len(), 2);
    assert_eq!(plan.projections.len(), 3);
    assert_eq!(plan.aggregate_projections.len(), 1);
    let references = (plan.expressions.iter())
        .filter(|e| matches!(e, X::ProjectSQLResultReference(_)))
        .count();
    assert_eq!(references, 3);
    let mut checked = 0;
    for output in &plan.aggregations[0].authority.outputs {
        let Some(fact) = composition_fact(output) else {
            continue;
        };
        if fact.leaves.is_empty() {
            // `replace(fact, grouped=False)`.
            let mut forged = (*fact).clone();
            forged.grouped = false;
            let checks = forged.__post_init__(&roots.ast);
            if matches!(fact.expression, pietto_ast::ast_nodes::Expr::LiteralExpr(_)) {
                // A constant stands beside an aggregate of all rows too.
                checks.expect("a constant output");
            } else {
                assert_py_err!(checks, ValueError, "Global aggregate composition");
            }
            checked += 1;
        }
    }
    assert!(checked > 0, "no leafless composition");
}

graftable! {
    pietto_project_core::_project::project_joined_aggregation::ProjectJoinedStageOutputOccurrence {
        input_filter, selected_output_ordinal, item, output_name, role, value_type, group_key,
        aggregate, composition, composition_aggregates, composition_group_keys,
    }
}

/// `view.satisfying_uses(view.aggregations[0].ref)[0]`.
fn first_satisfying_use(plan: &ProjectSQLPlan) -> Arc<ProjectSQLResultReference> {
    let aggregation = &plan.aggregations[0].r#ref;
    (plan.expressions.iter())
        .find_map(|e| match e {
            X::ProjectSQLResultReference(r) if Arc::ptr_eq(&r.site.aggregation, aggregation) => {
                Some(r.clone())
            }
            _ => None,
        })
        .expect("satisfying use")
}

/// tests/test_plan_grouped.py::test_satisfying_target_requires_original_output_object
///
/// Python set the satisfying reference's `output` (joined) or `target_field` (ordinary) in
/// place; here the forged copy replaces the reference in the plan's satisfying use (the roots
/// keep the original).
#[test]
fn test_satisfying_target_requires_original_output_object() {
    for joined in [false, true] {
        let source = match joined {
            true => fixture("joined_aggregates"),
            false => ordinary(
                "    group by:\n        id\n    select:\n        total = sum(value)\n    having:\n        total > 0\n",
            ),
        };
        let mut roots = forge::many("satisfying_target", &[&source, &source], false);
        let other = plan_product(&roots.remove(1)).0;
        let roots = roots.remove(0);
        let (plan, _) = plan_product(&roots);
        let value = first_satisfying_use(&plan);
        let foreign = first_satisfying_use(&other);
        let reference = match (&value.reference, &foreign.reference) {
            (
                Reference::ProjectJoinedSatisfyingOutputReference(r),
                Reference::ProjectJoinedSatisfyingOutputReference(f),
            ) if joined => {
                // `_graft(foreign.output, item=reference.output.item)`.
                let output = graft_arc!(f.output, item = r.output.item);
                Reference::ProjectJoinedSatisfyingOutputReference(Arc::new(
                    ProjectJoinedSatisfyingOutputReference {
                        expression: r.expression,
                        output,
                    },
                ))
            }
            (
                Reference::ProjectRelationClauseDependencyFact(r),
                Reference::ProjectRelationClauseDependencyFact(f),
            ) if !joined => {
                let mut fact = (**r).clone();
                fact.target_field = f.target_field.clone();
                Reference::ProjectRelationClauseDependencyFact(Arc::new(fact))
            }
            _ => panic!("joined={joined}: another reference kind"),
        };
        let forged = X::ProjectSQLResultReference(graft_arc!(value, reference = reference));
        let expressions = (plan.expressions.iter())
            .map(|e| match Arc::ptr_eq(e.r#ref(), &value.r#ref) {
                true => forged.clone(),
                false => e.clone(),
            })
            .collect();
        assert!(
            !roots.verified(graft!(plan, expressions = expressions), PRESERVE),
            "joined={joined}"
        );
    }
}

/// tests/test_plan_grouped.py::test_unknown_aggregate_group_key_fails_closed
///
/// (Lane l5orphans.) Type-enforced: a group key's `GroupByItem.key` is a `NameOrDotted`, so no
/// other expression kind can be one; the aggregate structure holds with the real key.
#[test]
fn test_unknown_aggregate_group_key_fails_closed() {
    let roots = forge::roots("unknown_group_key", &group_source(&[], &["lhs.id"]));
    let (plan, _) = plan_product(&roots);
    assert!(
        pietto_plan::_project::project_sql_plan_verification::_aggregate_structure(
            &roots.ast, &plan
        )
        .expect("structure")
    );
}

/// A RIGHT JOIN gives every factor of its left side a new one, whose source is the factor before, so
/// after `n` of them a factor has a chain of `n` sources. The check of the composed JOINs compares
/// each factor of the chain once: twice the JOINs are about four times the factors.
#[test]
fn composed_joins_compare_each_factor_once() {
    let compared = |joins: usize| {
        let count = || {
            let calls = pietto_semantic::forge_counters::calls();
            *calls.get("ComposedFactors.matches").unwrap_or(&0)
        };
        let lines = |line: fn(usize) -> String| (0..joins).map(line).collect::<String>();
        let source = format!(
            "shape Row:\n    id: Int\n    id_key = unique(id)\n\
             source rows: Row = postgres.table(\"rows\")\n\
             query result:\n    from rows\n{}{}    select:\n        id = rows.id\n",
            lines(|i| format!("    let x{i} = rows\n")),
            lines(|i| format!("    right join x{i} on rows.id == x{i}.id\n")),
        );
        let before = count();
        forge::roots(&format!("composed_joins_{joins}"), &source);
        count() - before
    };
    let (some, more) = (compared(6), compared(12));
    assert!(some > 0 && more <= 5 * some, "{some} -> {more} factors");
}
