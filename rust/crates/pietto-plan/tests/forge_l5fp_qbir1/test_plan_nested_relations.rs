//! `tests/test_plan_nested_relations.py` (base `c32efdd`): sources `_pietto_plan_nested.sources(shape)`
//! (`stage2/prep/l5fp-qbir1/cases-plan.tsv`, `tests/fixtures/forge_l5fp_qbir1/nested_<shape>/`).
//! The plan forgeries `_graft` the plan's own records: exact. Python's in-place edits of a
//! semantic record the plan shares (an element field, a join condition) rebuild the path from the
//! plan: exact where the verifier accepts that rebuild unchanged, class I otherwise.

use std::path::PathBuf;
use std::sync::Arc;

use pietto_ast::ast_nodes::Expr;
use pietto_plan::_project::project_sql_plan::{
    _nested_port, ProjectSQLDemand, ProjectSQLOriginRole as R, ProjectSQLPlan,
};
use pietto_plan::_project::project_sql_plan_nested::ProjectSQLCollect;
use pietto_plan::_project::project_sql_plan_requirements::{
    ProjectSQLDemandFamily as F, build_project_sql_requirement_report,
    verify_project_sql_requirement_report,
};
use pietto_plan::_project::project_sql_plan_source_maps::{
    build_project_sql_source_map, verify_project_sql_source_map,
};
use pietto_plan::_project::project_sql_plan_target_assessment::{
    build_project_sql_target_assessment, prepare_project_sql_target_request,
    verify_project_sql_target_assessment,
};
use pietto_plan::_project::project_sql_plan_target_mapping::{
    MappingGap, TypeEvidence, type_evidence,
};
use pietto_plan::_project::project_sql_plan_verification::ProjectSQLPlanVerificationIssue as Issue;
use pietto_plan::py::MappingGapOrProjectSQLLiteralRequirement as Gap;
use pietto_plan::py::ProjectIROutputFieldOccurrenceOrProjectIRJoinedRowField as PortField;
use pietto_plan::py::ProjectSQLCollectOrProjectSQLUnnest as Witness;
use pietto_plan::py::ProjectSQLPlanOrProjectSQLPlanUnavailable as Plan;
use pietto_plan::py::ProjectSQLPlanScopeOrProjectSQLPlanRef as Subject;
use pietto_project_core::_project::model::{
    ProjectNestedRelationElementField, ProjectResolvedTypeKind,
    ProjectRowFieldNullability as Nullability,
};
use pietto_semantic::semantic::capability_profiles::{
    CapabilityProfileTarget, CapabilityProfileTargetKind,
};

use crate::forge::{self, Graft, PRESERVE, Roots, swapped};

graftable! {
    pietto_project_core::_project::model::ProjectNestedRelationElementField { position, identity, field, effective_nullability }
    pietto_project_core::_project::model::ProjectNestedRelationType { element_relation, element_fields, collection_depth, unique_order }
    pietto_project_core::_project::model::ProjectRowField { name, resolved_type, nullability, field_def, provenance, result_role }
    pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleCollectReadFact { read, target, closed, nested_type, order_by_clause, limit_clause, diagnostic }
    pietto_project_core::_project::project_current_joins::ProjectCurrentBinaryJoin { condition, left_input, right_input, left_fields, starting_allocation, prefix, input_scope, r#use, kind, node, input_slots, input_uses, output, field_inputs, properties, ending_allocation }
}

/// `sources(shape)["main.pietto"]`.
fn source(shape: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/forge_l5fp_qbir1")
        .join(format!("nested_{shape}"))
        .join("main.pietto");
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// `nested_roots(...)` and `build_project_sql_plan(*roots)` (a plan, not unavailable).
fn built(shape: &str) -> (Roots, Arc<ProjectSQLPlan>) {
    let roots = forge::roots(shape, &source(shape));
    let plan = roots.plan(PRESERVE);
    (roots, plan)
}

/// [`built`] and `_check(roots, plan).verified` (`_unnest_check`).
fn checked(shape: &str) -> (Roots, Arc<ProjectSQLPlan>) {
    let (roots, plan) = built(shape);
    assert!(roots.verified(graft!(plan), PRESERVE));
    (roots, plan)
}

/// `_check(roots, plan).issues`.
fn issues(roots: &Roots, plan: ProjectSQLPlan) -> Vec<Issue> {
    let plan = Plan::ProjectSQLPlan(Arc::new(plan));
    let checked = roots.verify(&plan, PRESERVE).expect("a verification");
    checked.issues.clone()
}

fn subject_is(
    subject: &Subject,
    r#ref: &Arc<pietto_plan::_project::project_sql_plan::ProjectSQLPlanRef>,
) -> bool {
    matches!(subject, Subject::ProjectSQLPlanRef(s) if Arc::ptr_eq(s, r#ref))
}

fn port_name(field: &PortField) -> String {
    match field {
        PortField::ProjectIROutputFieldOccurrence(f) => f.evidence.name.clone(),
        PortField::ProjectIRJoinedRowField(f) => f.evidence.name.clone(),
    }
}

fn port_nullability(field: &PortField) -> Nullability {
    match field {
        PortField::ProjectIROutputFieldOccurrence(f) => f.effective_nullability,
        PortField::ProjectIRJoinedRowField(f) => f.effective_nullability,
    }
}

/// tests/test_plan_nested_relations.py::test_a_joined_read_completes_each_capture_once_in_line_order
#[test]
fn test_a_joined_read_completes_each_capture_once_in_line_order() {
    let (roots, plan) = checked("joined_capture");
    let [value] = &plan.collects[..] else {
        panic!("one Collect")
    };
    let [first, second] = &value.captures[..] else {
        panic!("two captures")
    };
    for captures in [
        vec![first.clone()],
        vec![second.clone(), first.clone()],
        vec![first.clone(), first.clone()],
        [value.captures.clone(), vec![first.clone()]].concat(),
    ] {
        let changed = graft!(
            plan,
            collects = vec![graft_arc!(value, captures = captures)]
        );
        assert_eq!(issues(&roots, changed), [Issue::Structure]);
    }
}

/// tests/test_plan_nested_relations.py::test_reports_maps_and_assessments_cover_the_collection_family
#[test]
fn test_reports_maps_and_assessments_cover_the_collection_family() {
    for shape in ["closed", "top_k", "joined_capture", "reader", "unnest_left"] {
        let (roots, plan) = checked(shape);
        let verification =
            (roots.verify(&Plan::ProjectSQLPlan(plan.clone()), PRESERVE)).expect("a verification");
        let ast = &roots.ast;
        let report = build_project_sql_requirement_report(ast, &verification).expect("report");
        let checked =
            verify_project_sql_requirement_report(ast, &report, &verification).expect("checked");
        assert!(checked.verified(), "{shape}: {:?}", checked.issues);
        let collection = report
            .indexes
            .by_family
            .get(&F::Collection)
            .map_or(0, Vec::len);
        assert_eq!(
            collection,
            3 * plan.collects.len() + 2 * plan.unnests.len(),
            "{shape}"
        );
        assert!(collection > 0, "{shape}");
        let source_map = build_project_sql_source_map(ast, &verification).expect("source map");
        let mapped = verify_project_sql_source_map(ast, &source_map, &verification).expect("map");
        assert!(mapped.verified(), "{shape}");
        for (family, release) in [("postgresql", "18.6"), ("mysql", "8.4.12")] {
            let kind = CapabilityProfileTargetKind::Database;
            let target = CapabilityProfileTarget::new(kind, family, release, None, None);
            let target = Arc::new(target.expect("target"));
            let request = prepare_project_sql_target_request(Some(&target), None, &[], None)
                .expect("request");
            let product =
                build_project_sql_target_assessment(ast, &verification, &request, Some(&checked))
                    .expect("assessment");
            let assessed =
                verify_project_sql_target_assessment(ast, &product, &verification, &request)
                    .expect("assessment verification");
            assert!(assessed.verified(), "{shape} {family}");
            for demand in &product.demands {
                // `getattr(resolved, "kind", None) is ProjectResolvedTypeKind.NESTED_RELATION`.
                let nested = match type_evidence(&demand.entry.demand) {
                    Some(TypeEvidence::ProjectResolvedType(t)) => {
                        t.kind == ProjectResolvedTypeKind::NestedRelation
                    }
                    Some(TypeEvidence::ProjectRowField(f)) => {
                        f.resolved_type.kind == ProjectResolvedTypeKind::NestedRelation
                    }
                    Some(TypeEvidence::ValueType(_)) | None => false,
                };
                if demand.entry.family == F::Collection {
                    // A residual original requirement, never a capability key.
                    let [aspect] = &demand.aspects[..] else {
                        panic!("{shape}: one aspect")
                    };
                    assert!(aspect.proposition.key.is_none());
                    assert!(matches!(
                        aspect.proposition.gap,
                        Some(Gap::MappingGap(MappingGap::Collection))
                    ));
                } else if nested {
                    assert!(demand.aspects.iter().all(|a| a.proposition.key.is_none()));
                }
            }
        }
    }
}

/// tests/test_plan_nested_relations.py::test_every_supplied_collect_record_is_checked_independently
#[test]
fn test_every_supplied_collect_record_is_checked_independently() {
    // `foreign`: `_plan(tmp_path, "closed")`, built into the same arena.
    let many = forge::many(
        "collect_records",
        &[&source("parallel"), &source("closed")],
        false,
    );
    let roots = &many[0];
    let plan = roots.plan(PRESERVE);
    assert!(roots.verified(graft!(plan), PRESERVE));
    let [first, second] = &plan.collects[..] else {
        panic!("two Collects")
    };
    let foreign = many[1].plan(PRESERVE).collects[0].clone();
    let other = (plan.bindings.definitions.iter())
        .find(|d| Arc::ptr_eq(&d.r#ref, &second.producer))
        .expect("the producer's definition");
    let scalars: Vec<_> = plan.exports.iter().filter(|p| !_nested_port(p)).collect();
    let [scalar] = &scalars[..] else {
        panic!("one scalar export")
    };
    let cases: Vec<(&str, Vec<Arc<ProjectSQLCollect>>)> = vec![
        ("deleted", vec![first.clone()]),
        (
            "duplicated",
            vec![first.clone(), first.clone(), second.clone()],
        ),
        ("swapped", vec![second.clone(), first.clone()]),
        ("foreign", vec![foreign, second.clone()]),
        (
            "other-children",
            vec![
                graft_arc!(
                    first,
                    children = other.exports.iter().map(|p| p.r#ref.clone()).collect()
                ),
                second.clone(),
            ],
        ),
        (
            "truncated-children",
            vec![
                graft_arc!(second, children = second.children[..1].to_vec()),
                first.clone(),
            ],
        ),
        (
            "swapped-children",
            vec![
                first.clone(),
                graft_arc!(
                    second,
                    children = second.children.iter().rev().cloned().collect()
                ),
            ],
        ),
        (
            "scalar-export",
            vec![
                graft_arc!(first, export = scalar.r#ref.clone()),
                second.clone(),
            ],
        ),
        (
            "other-use",
            vec![
                graft_arc!(first, r#use = second.r#use.clone()),
                second.clone(),
            ],
        ),
        (
            "other-fact",
            vec![
                graft_arc!(first, fact = second.fact.clone()),
                second.clone(),
            ],
        ),
    ];
    for (name, values) in cases {
        assert_eq!(
            issues(roots, graft!(plan, collects = values)),
            [Issue::Structure],
            "{name}"
        );
    }
}

/// tests/test_plan_nested_relations.py::test_a_rebuilt_producer_field_is_its_element_by_identity_and_type
#[test]
fn test_a_rebuilt_producer_field_is_its_element_by_identity_and_type() {
    let (roots, plan) = checked("distinct_producer");
    let [value] = &plan.collects[..] else {
        panic!("one Collect")
    };
    let nested_type = value.fact.nested_type.as_ref().expect("a nested type");
    let [element] = &nested_type.element_fields[..] else {
        panic!("one element field")
    };
    let export = (plan.all_exports.iter())
        .find(|p| Arc::ptr_eq(&p.r#ref, &value.export))
        .expect("the Collect's export");
    // type-enforced (class I): Python set the field in place on the element the plan's Collect
    // shares with the completed result (`Arc<ProjectNestedRelationElementField>` in
    // `Arc<ProjectModuleCollectReadFact>`, no Cell/RefCell/Mutex/atomic field); a Collect rebuilt
    // around a copy is refused by identity already, unchanged and forged.
    let with_element = |element: ProjectNestedRelationElementField| {
        let nested_type = graft_arc!(nested_type, element_fields = vec![Arc::new(element)]);
        let fact = graft_arc!(value.fact, nested_type = Some(nested_type));
        graft!(plan, collects = vec![graft_arc!(value, fact = fact)])
    };
    assert_eq!(
        issues(&roots, with_element(graft!(element))),
        [Issue::Structure],
        "unchanged"
    );
    let forged = [
        (
            "identity",
            graft!(
                element,
                identity = graft_arc!(element.identity, name = "other".into())
            ),
        ),
        (
            "field",
            graft!(
                element,
                field = graft_arc!(element.field, nullability = Nullability::Nullable)
            ),
        ),
        (
            "field",
            graft!(
                element,
                field = graft_arc!(
                    element.field,
                    resolved_type = export.field.evidence.resolved_type.clone()
                )
            ),
        ),
    ];
    for (name, item) in forged {
        assert_eq!(
            issues(&roots, with_element(item)),
            [Issue::Structure],
            "{name}"
        );
    }
    assert!(roots.verified(graft!(plan), PRESERVE));
}

/// tests/test_plan_nested_relations.py::test_a_collect_reading_an_exists_block_use_is_refused
#[test]
fn test_a_collect_reading_an_exists_block_use_is_refused() {
    let closed = source("closed");
    let text = closed.replace(
        "    from rows\n    select:\n        id\n        nested",
        "    from rows\n    where exists children\n    select:\n        id\n        nested",
    );
    assert_ne!(text, closed);
    let roots = forge::roots("collect_exists", &text);
    let plan = roots.plan(PRESERVE);
    assert!(roots.verified(graft!(plan), PRESERVE));
    let [value] = &plan.collects[..] else {
        panic!("one Collect")
    };
    let exists: Vec<_> = (plan.expression_block_uses.iter())
        .filter(|u| !matches!(u.expression(&roots.ast), Expr::CollectRelationExpr(_)))
        .collect();
    let [exists] = &exists[..] else {
        panic!("one exists read")
    };
    let changed = graft!(
        plan,
        collects = vec![graft_arc!(value, r#use = exists.r#ref.clone())]
    );
    assert_eq!(issues(&roots, changed), [Issue::Structure]);
}

/// tests/test_plan_nested_relations.py::test_captures_projections_demands_and_origins_are_exclusive
#[test]
fn test_captures_projections_demands_and_origins_are_exclusive() {
    let (roots, plan) = checked("top_k");
    let [value] = &plan.collects[..] else {
        panic!("one Collect")
    };
    let [capture] = &plan.captures[..] else {
        panic!("one capture")
    };
    for collect in [
        graft_arc!(value, captures = vec![]),
        graft_arc!(value, captures = vec![value.r#ref.clone()]),
    ] {
        assert_eq!(
            issues(&roots, graft!(plan, collects = vec![collect])),
            [Issue::Structure]
        );
    }
    // A capture completed by anything but its Collect read is refused.
    let read = plan.expressions[0].r#ref().clone();
    let changed = graft!(plan, captures = vec![graft_arc!(capture, read = read)]);
    assert!(!roots.verified(changed, PRESERVE));

    // A ProjectSQLProjection of the nested export is refused.
    let projections: Vec<_> = (plan.projections.iter())
        .filter(|p| {
            plan.exports
                .iter()
                .any(|e| Arc::ptr_eq(&p.export, &e.r#ref))
        })
        .collect();
    let [projection] = &projections[..] else {
        panic!("one projection of an export")
    };
    let extra = graft_arc!(projection, export = value.export.clone());
    let changed = graft!(
        plan,
        projections = [plan.projections.clone(), vec![extra]].concat()
    );
    assert!(!roots.verified(changed, PRESERVE));

    let positions: Vec<_> = (plan.demands.iter().enumerate())
        .filter(|(_, d)| matches!(d, ProjectSQLDemand::ProjectSQLCollectionDemand(_)))
        .map(|(i, _)| i)
        .collect();
    let exchanged = swapped(&plan.demands, positions[0], positions[1]);
    let deleted: Vec<_> = (plan.demands.iter().enumerate())
        .filter(|(i, _)| *i != positions[2])
        .map(|(_, d)| d.clone())
        .collect();
    for changed in [exchanged, deleted] {
        assert_eq!(
            issues(&roots, graft!(plan, demands = changed)),
            [Issue::Demands]
        );
    }

    let positions: Vec<_> = (plan.origins.iter().enumerate())
        .filter(|(_, o)| subject_is(&o.subject, &value.r#ref))
        .map(|(i, _)| i)
        .collect();
    let [position] = positions[..] else {
        panic!("one origin of the Collect")
    };
    let mut origins = plan.origins.clone();
    origins[position] = graft_arc!(origins[position], role = R::Projection);
    assert_eq!(
        issues(&roots, graft!(plan, origins = origins)),
        [Issue::Origins]
    );
}

/// tests/test_plan_nested_relations.py::test_an_export_representation_of_a_nested_port_is_refused
#[test]
fn test_an_export_representation_of_a_nested_port_is_refused() {
    let (roots, plan) = built("closed");
    let [value] = &plan.collects[..] else {
        panic!("one Collect")
    };
    let bindings = &plan.bindings;
    let port = (bindings.all_exports.iter())
        .find(|p| Arc::ptr_eq(&p.r#ref, &value.export))
        .expect("the nested port");
    let template = (bindings.demands.iter())
        .find_map(|d| match d {
            ProjectSQLDemand::ProjectSQLExportRepresentationDemand(d) => Some(d.clone()),
            _ => None,
        })
        .expect("an export representation demand");
    let extra = graft_arc!(
        template,
        subject = port.r#ref.clone(),
        field = port.field.clone(),
        logical_type = port.field.evidence.resolved_type.clone(),
        nullability = port.field.effective_nullability,
    );
    let demands = [
        bindings.demands.clone(),
        vec![ProjectSQLDemand::ProjectSQLExportRepresentationDemand(
            extra,
        )],
    ]
    .concat();
    let changed = graft!(plan, bindings = graft_arc!(bindings, demands = demands));
    let checked =
        (roots.verify(&Plan::ProjectSQLPlan(Arc::new(changed)), PRESERVE)).expect("a verification");
    assert!(!checked.issues.is_empty() && !checked.verified());
}

/// tests/test_plan_nested_relations.py::test_the_producer_order_is_the_one_its_own_boundary_owns
#[test]
fn test_the_producer_order_is_the_one_its_own_boundary_owns() {
    let (roots, plan) = built("parallel");
    let [first, second] = &plan.orders[..] else {
        panic!("two orders")
    };
    assert!(!roots.verified(
        graft!(plan, orders = vec![second.clone(), first.clone()]),
        PRESERVE
    ));
    assert!(!roots.verified(graft!(plan, orders = vec![first.clone()]), PRESERVE));
}

/// tests/test_plan_nested_relations.py::test_every_supplied_unnest_record_is_checked_independently
#[test]
fn test_every_supplied_unnest_record_is_checked_independently() {
    // `foreign`: `_plan(tmp_path, "unnest_cross")`, built into the same arena.
    let many = forge::many(
        "unnest_records",
        &[&source("unnest_two_bodies"), &source("unnest_cross")],
        false,
    );
    let roots = &many[0];
    let plan = roots.plan(PRESERVE);
    assert!(roots.verified(graft!(plan), PRESERVE));
    let [first, second] = &plan.unnests[..] else {
        panic!("two Unnests")
    };
    let foreign = many[1].plan(PRESERVE).unnests[0].clone();
    let join = (plan.joins.iter())
        .find(|j| Arc::ptr_eq(&j.r#ref, &first.join))
        .expect("the first Unnest's join");
    let left = (plan.join_inputs.iter())
        .find(|i| Arc::ptr_eq(&i.r#ref, &join.inputs.0))
        .expect("its left input");
    let scalar = (left.ports.iter())
        .find(|p| !Arc::ptr_eq(p, &first.source))
        .expect("a scalar port");
    let [other_collect] = &plan.collects[..] else {
        panic!("one Collect")
    };
    let changed = vec![
        ("deleted", vec![first.clone()]),
        (
            "duplicated",
            vec![first.clone(), first.clone(), second.clone()],
        ),
        ("swapped", vec![second.clone(), first.clone()]),
        ("foreign", vec![foreign, second.clone()]),
        (
            "other-join",
            vec![
                graft_arc!(first, join = second.join.clone()),
                second.clone(),
            ],
        ),
        (
            "other-input",
            vec![
                graft_arc!(first, input = join.inputs.0.clone()),
                second.clone(),
            ],
        ),
        (
            "other-definition",
            vec![
                graft_arc!(first, definition = second.definition.clone()),
                second.clone(),
            ],
        ),
        (
            "scalar-source",
            vec![graft_arc!(first, source = scalar.clone()), second.clone()],
        ),
        (
            "other-collect",
            vec![
                graft_arc!(first, collect = first.r#ref.clone()),
                second.clone(),
            ],
        ),
        (
            "truncated-outputs",
            vec![
                graft_arc!(first, outputs = first.outputs[..1].to_vec()),
                second.clone(),
            ],
        ),
        (
            "swapped-outputs",
            vec![
                graft_arc!(
                    first,
                    outputs = first.outputs.iter().rev().cloned().collect()
                ),
                second.clone(),
            ],
        ),
        (
            "left-outputs",
            vec![
                graft_arc!(
                    first,
                    outputs = join.outputs[..first.outputs.len()].to_vec()
                ),
                second.clone(),
            ],
        ),
        (
            "other-semantic",
            vec![
                graft_arc!(first, semantic = second.semantic.clone()),
                second.clone(),
            ],
        ),
    ];
    let port = (plan.join_ports.iter())
        .find(|p| Arc::ptr_eq(&p.r#ref, scalar))
        .expect("the scalar port");
    assert_eq!(port_name(&port.field), "id");
    assert!(Arc::ptr_eq(&other_collect.r#ref, &first.collect));
    assert!(Arc::ptr_eq(&first.collect, &second.collect));
    for (name, values) in changed {
        assert_eq!(
            issues(roots, graft!(plan, unnests = values)),
            [Issue::Structure],
            "{name}"
        );
    }
}

/// tests/test_plan_nested_relations.py::test_an_inner_unnest_narrows_only_the_elements_its_on_proves
#[test]
fn test_an_inner_unnest_narrows_only_the_elements_its_on_proves() {
    let (roots, plan) = checked("unnest_inner_nullable");
    let [value] = &plan.unnests[..] else {
        panic!("one Unnest")
    };
    let join = (plan.joins.iter())
        .find(|j| Arc::ptr_eq(&j.r#ref, &value.join))
        .expect("the Unnest's join");
    let nested_type = value.semantic.nested_type.as_ref().expect("a nested type");
    let [_, other] = &nested_type.element_fields[..] else {
        panic!("two element fields")
    };
    assert_eq!(other.field.nullability, Nullability::Nullable);
    let port = (plan.join_ports.iter())
        .find(|p| Arc::ptr_eq(&p.r#ref, &value.outputs[1]))
        .expect("the narrowed port");
    assert_eq!(port_nullability(&port.field), Nullability::NonNull);
    // Without the `on` proof the narrowed element is no longer its own. type-enforced (class I):
    // Python emptied the proofs in place on the condition the plan's join shares with the
    // completed result (`Arc<ProjectJoinCondition>`, no Cell/RefCell/Mutex/atomic field); a join
    // rebuilt around a copy is refused by identity already, unchanged and forged.
    let condition = &join.source.source.condition;
    assert!(!condition.null_rejections.is_empty());
    let with_condition = |condition: Arc<
        pietto_project_core::_project::project_join_conditions::ProjectJoinCondition,
    >| {
        let binary = graft_arc!(join.source.source, condition = condition.clone());
        let composed = graft_arc!(join.source, source = binary, condition = condition);
        let joins = (plan.joins.iter())
            .map(|j| match Arc::ptr_eq(j, join) {
                true => graft_arc!(join, source = composed.clone()),
                false => j.clone(),
            })
            .collect();
        graft!(plan, joins = joins)
    };
    assert_eq!(
        issues(&roots, with_condition(graft_arc!(condition))),
        [Issue::Structure],
        "unchanged"
    );
    let forged = with_condition(graft_arc!(condition, null_rejections = vec![]));
    assert_eq!(issues(&roots, forged), [Issue::Structure]);
    assert!(roots.verified(graft!(plan), PRESERVE));
}

/// tests/test_plan_nested_relations.py::test_an_unnest_demand_or_origin_out_of_place_is_refused
#[test]
fn test_an_unnest_demand_or_origin_out_of_place_is_refused() {
    let (roots, plan) = checked("unnest_cross");
    let [value] = &plan.unnests[..] else {
        panic!("one Unnest")
    };
    let positions: Vec<_> = (plan.demands.iter().enumerate())
        .filter(|(_, d)| {
            matches!(d, ProjectSQLDemand::ProjectSQLCollectionDemand(c)
                if matches!(&c.witness, Witness::ProjectSQLUnnest(u) if Arc::ptr_eq(u, value)))
        })
        .map(|(i, _)| i)
        .collect();
    let exchanged = swapped(&plan.demands, positions[0], positions[1]);
    let deleted: Vec<_> = (plan.demands.iter().enumerate())
        .filter(|(i, _)| *i != positions[1])
        .map(|(_, d)| d.clone())
        .collect();
    for changed in [exchanged, deleted] {
        assert_eq!(
            issues(&roots, graft!(plan, demands = changed)),
            [Issue::Demands]
        );
    }
    let positions: Vec<_> = (plan.origins.iter().enumerate())
        .filter(|(_, o)| subject_is(&o.subject, &value.r#ref))
        .map(|(i, _)| i)
        .collect();
    let [position] = positions[..] else {
        panic!("one origin of the Unnest")
    };
    for role in [R::Join, R::Collect] {
        let mut origins = plan.origins.clone();
        origins[position] = graft_arc!(origins[position], role = role);
        assert_eq!(
            issues(&roots, graft!(plan, origins = origins)),
            [Issue::Origins],
            "{role:?}"
        );
    }
}

/// tests/test_plan_nested_relations.py::test_an_unnest_read_by_another_input_use_is_refused
#[test]
fn test_an_unnest_read_by_another_input_use_is_refused() {
    let (roots, plan) = checked("unnest_cross");
    let [value] = &plan.unnests[..] else {
        panic!("one Unnest")
    };
    let join = (plan.joins.iter())
        .find(|j| Arc::ptr_eq(&j.r#ref, &value.join))
        .expect("the Unnest's join");
    let right = (plan.join_inputs.iter())
        .find(|i| Arc::ptr_eq(&i.r#ref, &value.input))
        .expect("the Unnest's input");
    // The JOIN's own binding is the only input use of an Unnest's rows.
    let changed = graft_arc!(right, binding_use = None);
    let inputs = (plan.join_inputs.iter())
        .map(|i| match Arc::ptr_eq(i, right) {
            true => changed.clone(),
            false => i.clone(),
        })
        .collect();
    assert!(!roots.verified(graft!(plan, join_inputs = inputs), PRESERVE));
    assert!(Arc::ptr_eq(&join.inputs.1, &right.r#ref));
}
