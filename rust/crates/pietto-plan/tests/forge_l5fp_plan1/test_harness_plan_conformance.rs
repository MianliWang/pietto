//! `tests/test_harness_plan_conformance.py`: whole-plan portable documents whose forged records,
//! fields and runtime bindings the pure checker and the correspondence check refuse.

use std::sync::Arc;

use pietto_ast::ast_nodes::{Expr, LiteralValue};
use pietto_observe::_project::project_sql_plan_portable_schema::{Document, Record, Value};
use pietto_observe::_project::project_sql_plan_pure_boundary::{
    Inspection, Status, evaluate_project_sql_plan_document, parse_project_sql_plan_document,
};
use pietto_plan::_project::project_sql_plan::{
    ProjectSQLDemand, ProjectSQLPlan, build_project_sql_plan,
};
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralDemand;
use pietto_plan::_project::project_sql_plan_portable::{
    _corresponds, Key, ProjectSQLPlanPortable, RuntimeIssue, build_project_sql_plan_portable,
    verify_project_sql_plan_portable,
};
use pietto_plan::_project::project_sql_plan_requirements::{
    ProjectSQLDemandFamily, ProjectSQLDemandLinkKind,
};
use pietto_plan::_project::project_sql_plan_results::ProjectSQLResultBoundary;
use pietto_plan::_project::project_sql_plan_verification::verify_project_sql_plan;
use pietto_plan::py::ProjectIRLogicalOperatorOccurrenceOrProjectIRQueryBlockOperatorOccurrenceEtcacc49c as Operator;
use pietto_plan::py::ProjectIRQueryBlockResultPropertiesOrProjectIRPropertyStage as Stage;
use pietto_plan::py::ProjectSQLPlanOrProjectSQLPlanUnavailable as Plan;
use pietto_project_core::_project::project_ir_properties::{
    ProjectIRPropertyStage, ProjectIRProvidedProperty, ProjectIRProvidedRelationOrdering,
};
use pyvalue::PyInt;

use crate::forge_l5fp_plan1::common::*;

const LITERAL_ANCESTRY_SOURCE: &str = "shape Row:\n    id: Int\nsource rows: Row = postgres.table(\"rows\")\nquery result:\n    from rows\n    select:\n        value = id + 1\n";

/// The address of a demand's object (Python's `id(demand)`).
fn demand_addr(demand: &ProjectSQLDemand) -> usize {
    macro_rules! addr {
        ($($variant:ident),*) => {
            match demand {
                $(ProjectSQLDemand::$variant(d) => Arc::as_ptr(d).cast::<()>() as usize,)*
            }
        };
    }
    addr!(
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

fn addr<T: ?Sized>(value: &Arc<T>) -> usize {
    Arc::as_ptr(value).cast::<()>() as usize
}

/// `tuple(d for d in plan.demands if type(d) is ProjectSQLLiteralDemand)`.
fn literal_demands(plan: &ProjectSQLPlan) -> Vec<Arc<ProjectSQLLiteralDemand>> {
    (plan.demands.iter())
        .filter_map(|d| match d {
            ProjectSQLDemand::ProjectSQLLiteralDemand(d) => Some(d.clone()),
            _ => None,
        })
        .collect()
}

fn ok_parse(product: &ProjectSQLPlanPortable) {
    let outcome = parse_project_sql_plan_document(&product.canonical_bytes);
    assert_eq!(outcome.status, Status::Ok);
    assert_eq!(outcome.document.as_ref(), Some(&*product.document));
    assert_eq!(
        outcome.canonical_bytes.as_ref(),
        Some(&product.canonical_bytes)
    );
}

fn invalid_relation(document: &Document) {
    let outcome = evaluate_project_sql_plan_document(document);
    assert_eq!(outcome.status, Status::InvalidRelation);
    assert!(outcome.canonical_bytes.is_none());
}

/// tests/test_harness_plan_conformance.py::test_literal_ancestry_cannot_disagree_with_retained_report_links
#[test]
fn test_literal_ancestry_cannot_disagree_with_retained_report_links() {
    for retain_leaf in [false, true] {
        let (roots, verified) = construction("ancestry", LITERAL_ANCESTRY_SOURCE, BIND_SAFE, None);
        let plan = plan_of(&verified);
        assert!(plan.literal_slots.len() == 1 && plan.bind_uses.len() == 1);
        let demands = literal_demands(&plan);
        let [demand] = &demands[..] else {
            panic!("one literal demand")
        };
        let [ancestor, leaf] = &demand.contexts[..] else {
            panic!("two contexts")
        };
        let Expr::BinaryExpr(binary) = ancestor.expression else {
            panic!("a binary ancestor")
        };
        let binary = roots.ast.get(binary);
        assert_eq!(binary.operator, "+");
        assert_eq!(binary.right, leaf.expression);
        let Expr::LiteralExpr(literal) = leaf.expression else {
            panic!("a literal leaf")
        };
        assert!(
            matches!(&roots.ast.get(literal).value, LiteralValue::Int(v) if *v == PyInt::from(1))
        );
        assert_eq!(demand.r#use.slot.site.position.literal, literal);

        let product = portable(&roots, &verified);
        ok_parse(&product);
        let report = &product.context.report.report;
        assert_eq!(report.links.len(), 2);
        assert!(
            report
                .links
                .iter()
                .all(|link| link.kind == ProjectSQLDemandLinkKind::LiteralContext
                    && demand_addr(&link.source.demand) == addr(demand))
        );
        let targets: Vec<_> = (report.links.iter())
            .map(|link| demand_addr(&link.target.demand))
            .collect();
        assert_eq!(targets, [addr(ancestor), addr(leaf)]);

        let record = record(&product, demand);
        assert_eq!(record.kind, "project_sql_literal_demand");
        let contexts = items(field(record, "contexts"));
        let expected: Vec<Value> = [ancestor, leaf]
            .iter()
            .map(|c| ref_to(crate::forge_l5fp_plan1::common::record(&product, c)))
            .collect();
        assert_eq!(contexts, &expected[..]);
        let replacement = match retain_leaf {
            true => contexts[1..].to_vec(),
            false => Vec::new(),
        };
        let document = change(&product.document, record, "contexts", sequence(replacement));
        // The expression, ancestry, demand and both report links remain declared: an internal
        // contradiction, independent of source authentication.
        let graft = ProjectSQLPlanPortable {
            context: product.context.clone(),
            document: Arc::new(document.clone()),
            canonical_bytes: product.canonical_bytes.clone(),
            bindings: product.bindings.clone(),
        };
        assert!(!_corresponds(&roots.ast, &graft).expect("corresponds"));
        let graft = Arc::new(graft);
        let checked = verify_project_sql_plan_portable(&roots.ast, &graft, &verified, None)
            .expect("verification");
        assert_eq!(checked.issues, [RuntimeIssue::Correspondence]);
        invalid_relation(&document);
    }
}

/// The module fixture `nested_literals`.
fn nested_literals() -> (
    crate::forge::Roots,
    Arc<ProjectSQLPlanPortable>,
    Vec<Arc<ProjectSQLLiteralDemand>>,
) {
    let source = LITERAL_ANCESTRY_SOURCE.replace(
        "value = id + 1",
        "first = (id + 1) * (2 * id + 3)\n        second = (id + 1) * (2 * id + 3)",
    );
    let (roots, verified, product) = relation_product("nested", &source, BIND_SAFE);
    let plan = plan_of(&verified);
    let demands = literal_demands(&plan);
    assert!(demands.len() == 6 && plan.literal_slots.len() == 6 && plan.bind_uses.len() == 6);
    let values: Vec<_> = (demands.iter())
        .map(|d| match &d.value.value {
            LiteralValue::Int(v) => v.clone(),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(values, [1, 2, 3, 1, 2, 3].map(PyInt::from));
    let depths: Vec<_> = demands.iter().map(|d| d.contexts.len()).collect();
    assert_eq!(depths, [3, 4, 3, 3, 4, 3]);
    assert!(demands[0].contexts[0].site != demands[3].contexts[0].site);
    (roots, product, demands)
}

/// tests/test_harness_plan_conformance.py::test_contexts_are_complete_ordered_and_local
#[test]
fn test_contexts_are_complete_ordered_and_local() {
    let _floats = pietto_syntax::forge_float_literals::read();
    let (_roots, product, demands) = nested_literals();
    let record = record(&product, &demands[0]);
    let contexts = items(field(record, "contexts"));
    assert_eq!(contexts.len(), 3);
    let foreign = items(field(
        crate::forge_l5fp_plan1::common::record(&product, &demands[3]),
        "contexts",
    ));
    assert_eq!(foreign.len(), 3);
    for mutation in [
        "empty",
        "missing_leaf",
        "reverse",
        "duplicate",
        "foreign_context",
    ] {
        let replacement = match mutation {
            "empty" => Vec::new(),
            "missing_leaf" => contexts[..2].to_vec(),
            "reverse" => crate::forge::reversed(contexts),
            "duplicate" => vec![
                contexts[0].clone(),
                contexts[0].clone(),
                contexts[2].clone(),
            ],
            _ => vec![foreign[0].clone(), contexts[1].clone(), contexts[2].clone()],
        };
        reject_changed(&product, record, "contexts", sequence(replacement));
    }
}

/// tests/test_harness_plan_conformance.py::test_ancestry_connects_its_actual_context_root_to_the_bound_leaf
#[test]
fn test_ancestry_connects_its_actual_context_root_to_the_bound_leaf() {
    let _floats = pietto_syntax::forge_float_literals::read();
    let (_roots, product, demands) = nested_literals();
    let record = record(&product, &demands[0].r#use.slot.site.position);
    let ancestry = items(field(record, "ancestry"));
    assert_eq!(ancestry.len(), 2);
    let first = items(&ancestry[0]);
    assert_eq!(first.len(), 2);
    assert_eq!(first[1], integer("0"));
    let foreign = items(field(
        crate::forge_l5fp_plan1::common::record(&product, &demands[3].r#use.slot.site.position),
        "ancestry",
    ));
    for mutation in [
        "empty",
        "shortened",
        "reversed",
        "wrong_operand",
        "negative_operand",
        "foreign_parent",
        "malformed_step",
    ] {
        let replacement = match mutation {
            "empty" => Vec::new(),
            "shortened" => ancestry[1..].to_vec(),
            "reversed" => crate::forge::reversed(ancestry),
            "wrong_operand" => vec![
                sequence(vec![first[0].clone(), integer("1")]),
                ancestry[1].clone(),
            ],
            "negative_operand" => vec![
                sequence(vec![first[0].clone(), integer("-1")]),
                ancestry[1].clone(),
            ],
            "foreign_parent" => vec![foreign[0].clone(), ancestry[1].clone()],
            _ => vec![sequence(first[..1].to_vec()), ancestry[1].clone()],
        };
        reject_changed(&product, record, "ancestry", sequence(replacement));
    }
}

/// tests/test_harness_plan_conformance.py::test_literal_links_use_each_reports_own_ordered_entries
#[test]
fn test_literal_links_use_each_reports_own_ordered_entries() {
    let _floats = pietto_syntax::forge_float_literals::read();
    let (_roots, product, demands) = nested_literals();
    let supplied = product.context.assessment.clone().expect("assessment");
    let pair = [
        product.context.report.report.clone(),
        supplied.assessment.report.clone(),
    ];
    for report_number in [0, 1] {
        let (report, other) = (&pair[report_number], &pair[1 - report_number]);
        assert!((report.entries.iter()).all(|e| !other.entries.iter().any(|o| Arc::ptr_eq(e, o))));
        let ours: Vec<_> = (report.entries.iter())
            .map(|e| demand_addr(&e.demand))
            .collect();
        let theirs: Vec<_> = (other.entries.iter())
            .map(|e| demand_addr(&e.demand))
            .collect();
        assert_eq!(ours, theirs);
        let links: Vec<_> = (report.links.iter())
            .filter(|link| demand_addr(&link.source.demand) == addr(&demands[0]))
            .collect();
        assert_eq!(links.len(), 3);
        let targets: Vec<_> = (links.iter())
            .map(|link| demand_addr(&link.target.demand))
            .collect();
        let contexts: Vec<_> = demands[0].contexts.iter().map(addr).collect();
        assert_eq!(targets, contexts);
        let report_record = record(&product, report);
        let values = items(field(report_record, "links"));
        assert_eq!(values.len(), 20);
        for mutation in [
            "missing",
            "duplicate",
            "reverse",
            "wrong_position",
            "swapped_target",
            "foreign_target",
            "foreign_source",
            "wrong_kind",
        ] {
            let at = format!("{report_number} {mutation}");
            if let "missing" | "duplicate" | "reverse" = mutation {
                let replacement = match mutation {
                    "missing" => values[1..].to_vec(),
                    "duplicate" => [&values[..1], values].concat(),
                    _ => crate::forge::reversed(values),
                };
                let document = change(
                    &product.document,
                    report_record,
                    "links",
                    sequence(replacement),
                );
                let outcome = evaluate_project_sql_plan_document(&document);
                assert_eq!(outcome.status, Status::InvalidRelation, "{at}");
                continue;
            }
            let link_record = record(&product, links[0]);
            let entry_of = |demand: usize| {
                let found: Vec<_> = (other.entries.iter())
                    .filter(|e| demand_addr(&e.demand) == demand)
                    .collect();
                assert_eq!(found.len(), 1);
                found[0].clone()
            };
            let foreign_target = entry_of(addr(&demands[0].contexts[0]));
            let foreign_source = entry_of(addr(&demands[0]));
            let (name, replacement) = match mutation {
                "wrong_position" => ("position", integer("1")),
                "swapped_target" => ("target", ref_to(record(&product, &links[1].target))),
                "foreign_target" => ("target", ref_to(record(&product, &foreign_target))),
                "foreign_source" => ("source", ref_to(record(&product, &foreign_source))),
                _ => ("kind", enum_value("single_match_root_proof")),
            };
            let document = change(&product.document, link_record, name, replacement);
            let outcome = evaluate_project_sql_plan_document(&document);
            assert_eq!(outcome.status, Status::InvalidRelation, "{at}");
            assert!(outcome.canonical_bytes.is_none());
        }
    }
}

/// tests/test_harness_plan_conformance.py::test_removing_contexts_and_all_their_links_still_contradicts_ancestry
#[test]
fn test_removing_contexts_and_all_their_links_still_contradicts_ancestry() {
    let (roots, verified) = construction("removing", LITERAL_ANCESTRY_SOURCE, BIND_SAFE, None);
    let product =
        build_project_sql_plan_portable(&roots.ast, &verified, None, None, None).expect("portable");
    let report = &product.context.report.report;
    let literal: Vec<_> = (report.entries.iter())
        .filter(|e| e.family == ProjectSQLDemandFamily::Literal)
        .collect();
    let [entry] = &literal[..] else {
        panic!("one literal entry")
    };
    let ProjectSQLDemand::ProjectSQLLiteralDemand(original) = &entry.demand else {
        panic!("a literal demand")
    };
    assert!(original.contexts.len() == 2 && original.r#use.slot.site.position.ancestry.len() == 1);
    let empty = || sequence(Vec::new());
    let document = change(
        &product.document,
        record(&product, original),
        "contexts",
        empty(),
    );
    let document = change(&document, record(&product, report), "links", empty());
    let document = Document {
        records: (document.records.iter())
            .filter(|r| r.kind != "project_sql_demand_link")
            .cloned()
            .collect(),
        ..document
    };
    invalid_relation(&document);
}

/// tests/test_harness_plan_conformance.py::test_zero_ancestry_shared_producers_and_empty_bound_inventories
#[test]
fn test_zero_ancestry_shared_producers_and_empty_bound_inventories() {
    let shared = "shape Row:\n    id: Int\nsource rows: Row = postgres.table(\"rows\")\ntable shared:\n    from rows\n    let one = 1\n    select:\n        one\nquery result:\n    union all:\n        from shared\n        from shared\n";
    for (case, expected) in [
        ("direct", &[1][..]),
        ("shared", &[1]),
        ("preserve", &[]),
        ("no_bound", &[]),
    ] {
        let source = match case {
            "direct" => LITERAL_ANCESTRY_SOURCE.replace("id + 1", "1"),
            "shared" => shared.to_owned(),
            "preserve" => LITERAL_ANCESTRY_SOURCE.to_owned(),
            _ => CONTROL.to_owned(),
        };
        let policy = if case == "preserve" {
            PRESERVE
        } else {
            BIND_SAFE
        };
        let (_roots, verified, product) = relation_product(case, &source, policy);
        let plan = plan_of(&verified);
        let demands = literal_demands(&plan);
        let contexts: Vec<_> = demands.iter().map(|d| d.contexts.len()).collect();
        assert_eq!(contexts, expected, "{case}");
        assert!(plan.literal_slots.len() == demands.len() && plan.bind_uses.len() == demands.len());
        if case == "shared" {
            assert!(plan.bindings.definitions.len() == 3 && plan.input_uses.len() == 3);
            assert!(demands[0].r#use.slot.site.position.ancestry.is_empty());
        }
        ok_parse(&product);
    }
}

/// tests/test_harness_plan_conformance.py::test_pure_literal_repair_never_calls_runtime_helpers_or_encoding
///
/// INDEX §4 forbid: the pure checker is `pietto-observe`, whose only dependencies are `indexmap`
/// and `pyvalue` (its `Cargo.toml`): it cannot call `demand_contexts`, the report builders and
/// verifiers or `_encode_context`, all in pietto-plan, which depends on it. Q2 (a): the public
/// result, parsing the canonical bytes, is unchanged.
#[test]
fn test_pure_literal_repair_never_calls_runtime_helpers_or_encoding() {
    let _floats = pietto_syntax::forge_float_literals::read();
    let (_roots, product, _) = nested_literals();
    let outcome = parse_project_sql_plan_document(&product.canonical_bytes);
    assert_eq!(outcome.status, Status::Ok);
    assert_eq!(
        outcome.canonical_bytes.as_ref(),
        Some(&product.canonical_bytes)
    );
}

/// tests/test_harness_plan_conformance.py::test_literal_link_positions_include_both_direct_root_proof_links
#[test]
fn test_literal_link_positions_include_both_direct_root_proof_links() {
    assert!(PATH_UNIQUE.ends_with("        id = lhs.id\n"));
    let roots =
        crate::forge::joined_roots("root_links", &format!("{PATH_UNIQUE}        flag = 1\n"));
    let plan = roots.plan(BIND_SAFE);
    let verified = verify_project_sql_plan(
        &roots.ast,
        &Plan::ProjectSQLPlan(plan.clone()),
        &roots.completed,
        &roots.bundle,
        &roots.selected,
        BIND_SAFE,
        None,
    )
    .expect("verification");
    assert!(verified.verified());
    let product =
        build_project_sql_plan_portable(&roots.ast, &verified, None, None, None).expect("portable");
    let report = &product.context.report.report;
    let mut kinds: Vec<_> = (report.links.iter()).map(|link| link.kind).collect();
    kinds.sort_by_key(|k| *k as u8);
    kinds.dedup();
    assert_eq!(
        kinds,
        [
            ProjectSQLDemandLinkKind::LiteralContext,
            ProjectSQLDemandLinkKind::ProofRoot
        ]
    );
    let root_links: Vec<_> = (report.links.iter())
        .filter(|link| link.kind == ProjectSQLDemandLinkKind::ProofRoot)
        .collect();
    assert!(root_links.len() == plan.single_matches.len() && root_links.len() == 2);
    assert!(root_links.iter().all(|link| matches!(
        (&link.source.demand, &link.target.demand),
        (
            ProjectSQLDemand::ProjectSQLJoinDemand(_),
            ProjectSQLDemand::ProjectSQLJoinDemand(_)
        )
    )));
    for obligation in &plan.single_matches {
        let proofs: Vec<_> = (plan.single_match_proofs.iter())
            .filter(|proof| Arc::ptr_eq(&proof.obligation, &obligation.r#ref))
            .collect();
        let [proof] = &proofs[..] else {
            panic!("one proof")
        };
        assert!(proof.parent.is_none() && proof.children.is_empty());
    }
    let literal: Vec<_> = (report.links.iter())
        .filter(|link| link.kind == ProjectSQLDemandLinkKind::LiteralContext)
        .collect();
    let [link] = &literal[..] else {
        panic!("one literal link")
    };
    assert!(link.position as usize == report.links.len() - 1 && link.position > 0);
    assert_eq!(
        evaluate_project_sql_plan_document(&product.document).status,
        Status::Ok
    );
    reject_changed(&product, record(&product, link), "position", integer("0"));
}

/// tests/test_harness_plan_conformance.py::test_a_prefix_any_join_document_keeps_its_right_membership_and_rows
#[test]
fn test_a_prefix_any_join_document_keeps_its_right_membership_and_rows() {
    for (kind, policy) in [("semi", BIND_SAFE), ("anti", PRESERVE)] {
        let negation = if kind == "anti" { "not " } else { "" };
        let source = join_source("inner").replace(
            "    inner join r on True\n",
            &format!("    where {negation}any(True for r in r)\n    let later = rhs\n    inner join later on True\n"),
        );
        let (roots, verified) = construction(kind, &source, policy, Some("direct"));
        let plan = plan_of(&verified);
        let kinds: Vec<_> = plan.joins.iter().map(|j| j.kind.value()).collect();
        assert_eq!(kinds, [kind, "inner"]);
        let join = &plan.joins[0];
        let right: Vec<_> = (plan.join_inputs.iter())
            .filter(|i| Arc::ptr_eq(&i.join, &join.r#ref) && i.ordinal == 1)
            .collect();
        let [right] = &right[..] else {
            panic!("one right input")
        };
        assert!(right.ports.len() == 3 && join.outputs.len() == 3);
        let rows = |k: &str| {
            if k == "semi" {
                "left_exists"
            } else {
                "left_not_exists"
            }
        };
        assert_eq!(join.rows.value(), rows(kind));
        let other = rows(if kind == "semi" { "anti" } else { "semi" });
        let product = portable(&roots, &verified);
        for (record, name, value) in [
            (record(&product, right), "ports", sequence(Vec::new())),
            (record(&product, join), "rows", enum_value(other)),
        ] {
            let changed = change(&product.document, record, name, value);
            let outcome = evaluate_project_sql_plan_document(&changed);
            assert_eq!(outcome.status, Status::InvalidRelation, "{kind} {name}");
            assert!(outcome.canonical_bytes.is_none());
        }
    }
}

/// tests/test_harness_plan_conformance.py::test_right_global_fixture_requires_the_existing_joined_producer
#[test]
fn test_right_global_fixture_requires_the_existing_joined_producer() {
    let (roots, verified) = construction(
        "right_global",
        &proof_right_global(),
        PRESERVE,
        Some("result_direct"),
    );
    let plan = plan_of(&verified);
    let kinds: Vec<_> = plan.joins.iter().map(|j| j.kind.value()).collect();
    assert_eq!(kinds, ["inner", "inner"]);
    let [obligation] = &plan.single_matches[..] else {
        panic!("one obligation")
    };
    assert_eq!(obligation.assessment.state.value(), "proved");
    assert!(Arc::ptr_eq(
        &obligation.request.owner,
        &verified.selected_owner
    ));
    assert!(!obligation.downstream_enforcement_required);
    let [proof] = &plan.single_match_proofs[..] else {
        panic!("one proof")
    };
    assert_eq!(proof.source.source.kind.value(), "right_global");
    assert!(!proof.source.premise_nodes.is_empty() && plan.aggregations.len() == 1);
    let product = portable(&roots, &verified);
    assert_eq!(
        parse_project_sql_plan_document(&product.canonical_bytes).status,
        Status::Ok
    );
}

fn operator_node(
    operator: &Operator,
) -> Arc<pietto_project_core::_project::project_ir::ProjectIRPlanNodeOccurrence> {
    match operator {
        Operator::ProjectIRLogicalOperatorOccurrence(o) => o.node.clone(),
        Operator::ProjectIRQueryBlockOperatorOccurrence(o) => o.node.clone(),
        #[allow(unreachable_patterns)]
        _ => panic!("an operator with a node"),
    }
}

fn stage(boundary: &ProjectSQLResultBoundary) -> &Arc<ProjectIRPropertyStage> {
    match &boundary.properties {
        Stage::ProjectIRPropertyStage(stage) => stage,
        Stage::ProjectIRQueryBlockResultProperties(_) => panic!("a property stage"),
    }
}

/// `_provided_at(plan, name, kind)`.
fn provided_at(
    plan: &ProjectSQLPlan,
    name: &str,
    kind: &str,
) -> (
    Arc<ProjectSQLResultBoundary>,
    Arc<ProjectIRProvidedRelationOrdering>,
) {
    let definitions: Vec<_> = (plan.bindings.definitions.iter())
        .filter(|d| d.entry.owner().identity.declared_name == name)
        .collect();
    let [definition] = &definitions[..] else {
        panic!("one definition")
    };
    let boundaries: Vec<_> = (plan.result_boundaries.iter())
        .filter(|b| Arc::ptr_eq(&b.definition, &definition.r#ref) && b.kind.value() == kind)
        .collect();
    let [boundary] = &boundaries[..] else {
        panic!("one boundary")
    };
    let node = operator_node(&boundary.operator);
    let provided: Vec<_> = (stage(boundary).provided.iter())
        .filter_map(|p| match p {
            ProjectIRProvidedProperty::ProjectIRProvidedRelationOrdering(o)
                if Arc::ptr_eq(&o.output.occurrence.producer, &node) =>
            {
                Some(o.clone())
            }
            _ => None,
        })
        .collect();
    let [provided] = &provided[..] else {
        panic!("one provided ordering")
    };
    ((*boundary).clone(), provided.clone())
}

struct OrderingPair {
    roots: crate::forge::Roots,
    verified: Arc<pietto_plan::_project::project_sql_plan_verification::ProjectSQLPlanVerification>,
    product: Arc<ProjectSQLPlanPortable>,
    first: Arc<ProjectSQLResultBoundary>,
    first_order: Arc<ProjectIRProvidedRelationOrdering>,
    limited_order: Arc<ProjectIRProvidedRelationOrdering>,
    second: Arc<ProjectSQLResultBoundary>,
    second_order: Arc<ProjectIRProvidedRelationOrdering>,
}

/// The module fixture `ordering_pair`.
fn ordering_pair() -> OrderingPair {
    let (roots, verified) = construction("ordering_pair", ORDERING_PAIR, PRESERVE, None);
    let plan = plan_of(&verified);
    let (first, first_order) = provided_at(&plan, "first", "relation_ordering");
    let (first_limit, limited_order) = provided_at(&plan, "first", "limit");
    let (second, second_order) = provided_at(&plan, "second", "relation_ordering");
    assert!(Arc::ptr_eq(stage(&first), stage(&first_limit)));
    assert!(!Arc::ptr_eq(stage(&first), stage(&second)));
    assert!(!Arc::ptr_eq(&first_order, &limited_order));
    assert!(!Arc::ptr_eq(&first_order.output, &limited_order.output));
    assert_eq!(first_order.items, limited_order.items);
    let directions = |o: &ProjectIRProvidedRelationOrdering| -> Vec<Option<String>> {
        (o.items.iter())
            .map(|i| roots.ast.get(*i).direction.clone())
            .collect()
    };
    assert_eq!(directions(&first_order), [Some("desc".to_owned()), None]);
    assert_eq!(
        directions(&second_order),
        [Some("asc".to_owned()), Some("desc".to_owned())]
    );
    let product = portable(&roots, &verified);
    OrderingPair {
        roots,
        verified,
        product,
        first,
        first_order,
        limited_order,
        second,
        second_order,
    }
}

/// tests/test_harness_plan_conformance.py::test_provided_ordering_fields_preserve_exact_output_evidence_and_items
#[test]
fn test_provided_ordering_fields_preserve_exact_output_evidence_and_items() {
    let pair = ordering_pair();
    let product = &pair.product;
    let (first, limited, second) = (&pair.first_order, &pair.limited_order, &pair.second_order);
    let record = record(product, first);
    let values = items(field(record, "items"));
    assert_eq!(values.len(), 2);
    for mutation in [
        "missing_items",
        "duplicate_items",
        "reversed_items",
        "foreign_items",
        "foreign_output",
        "same_owner_output",
        "foreign_evidence",
    ] {
        let (name, replacement) = match mutation {
            "missing_items" => ("items", sequence(Vec::new())),
            "duplicate_items" => (
                "items",
                sequence(vec![values[0].clone(), values[0].clone()]),
            ),
            "reversed_items" => ("items", sequence(crate::forge::reversed(values))),
            "foreign_items" => (
                "items",
                field(
                    crate::forge_l5fp_plan1::common::record(product, second),
                    "items",
                )
                .clone(),
            ),
            "foreign_output" => (
                "output",
                ref_to(crate::forge_l5fp_plan1::common::record(
                    product,
                    &second.output,
                )),
            ),
            "same_owner_output" => (
                "output",
                ref_to(crate::forge_l5fp_plan1::common::record(
                    product,
                    &limited.output,
                )),
            ),
            _ => (
                "evidence",
                ref_to(crate::forge_l5fp_plan1::common::record(
                    product,
                    &second.evidence,
                )),
            ),
        };
        reject_changed(product, record, name, replacement);
    }
}

/// tests/test_harness_plan_conformance.py::test_provided_ordering_requires_its_authored_clause_and_property_inventory
#[test]
fn test_provided_ordering_requires_its_authored_clause_and_property_inventory() {
    let pair = ordering_pair();
    let product = &pair.product;
    let plan = plan_of(&pair.verified);
    let order_of = |boundary: &ProjectSQLResultBoundary| {
        let found: Vec<_> = (plan.orders.iter())
            .filter(|o| Arc::ptr_eq(&o.boundary, &boundary.r#ref))
            .collect();
        assert_eq!(found.len(), 1);
        found[0].clone()
    };
    let (first_order, second_order) = (order_of(&pair.first), order_of(&pair.second));
    assert!(Arc::ptr_eq(
        &first_order.source.owner,
        &pair.first_order.evidence.owner
    ));
    reject_changed(
        product,
        record(product, &first_order.source),
        "clause",
        ref_to(node_record(product, second_order.source.clause.raw())),
    );
    let first_stage = record(product, stage(&pair.first));
    let second_stage = record(product, stage(&pair.second));
    let first_items = items(field(first_stage, "provided"));
    let second_items = items(field(second_stage, "provided"));
    let first_ref = ref_to(record(product, &pair.first_order));
    let second_ref = ref_to(record(product, &pair.second_order));
    assert_eq!(first_items.iter().filter(|v| **v == first_ref).count(), 1);
    assert_eq!(second_items.iter().filter(|v| **v == second_ref).count(), 1);
    let swap = |values: &[Value], from: &Value, to: &Value| {
        sequence(
            (values.iter())
                .map(|v| if v == from { to.clone() } else { v.clone() })
                .collect(),
        )
    };
    let document = change(
        &product.document,
        first_stage,
        "provided",
        swap(first_items, &first_ref, &second_ref),
    );
    let document = change(
        &document,
        second_stage,
        "provided",
        swap(second_items, &second_ref, &first_ref),
    );
    assert_eq!(document.records.len(), product.document.records.len());
    invalid_relation(&document);
}

/// tests/test_harness_plan_conformance.py::test_provided_ordering_schema_rejects_missing_and_wrong_kind_fields
#[test]
fn test_provided_ordering_schema_rejects_missing_and_wrong_kind_fields() {
    let pair = ordering_pair();
    let product = &pair.product;
    let record = record(product, &pair.first_order);
    let position = (product.document.records.iter())
        .position(|r| r == record)
        .expect("position");
    for (index, name) in ["output", "evidence", "items"].into_iter().enumerate() {
        let missing = Record {
            fields: (record.fields.iter())
                .filter(|f| f.name != name)
                .cloned()
                .collect(),
            ..record.clone()
        };
        let document = Document {
            records: crate::forge::with_entry(&product.document.records, position, |_| missing),
            ..(*product.document).clone()
        };
        let outcome = evaluate_project_sql_plan_document(&document);
        assert_eq!(outcome.status, Status::InvalidField, "{name}");
        assert!(outcome.canonical_bytes.is_none());
        // A valid record of a different domain is not an output, evidence or item.
        let mut wrong = ref_to(record);
        if name == "items" {
            wrong = sequence(vec![wrong]);
        }
        let document = change(&product.document, record, name, wrong);
        let outcome = evaluate_project_sql_plan_document(&document);
        assert_eq!(outcome.status, Status::InvalidRef, "{name}");
        assert!(outcome.canonical_bytes.is_none());
        assert_eq!(outcome.record_position, Some(position));
        assert_eq!(outcome.field_position, Some(index));
    }
}

/// tests/test_harness_plan_conformance.py::test_provided_ordering_same_looking_runtime_grafts_are_not_document_authenticity
///
/// The Rust `_corresponds` encodes the context again by design (its doc comment: the objects
/// are immutable), so Python's "the encoder is never called" half has no Rust counterpart; the
/// refusal itself is ported.
#[test]
fn test_provided_ordering_same_looking_runtime_grafts_are_not_document_authenticity() {
    let pair = ordering_pair();
    let product = &pair.product;
    let first = &pair.first_order;
    for member in ["carrier", "output", "evidence", "item"] {
        let mut ast = (*pair.roots.ast).clone();
        // `copy(original)`: an equal object of a new identity (kept alive below).
        let (original, foreign, _keep): (Key, Key, Box<dyn std::any::Any>) = match member {
            "carrier" => {
                let copy = Arc::new((**first).clone());
                let key = |v: &Arc<ProjectIRProvidedRelationOrdering>| Key::Rec(addr(v), "");
                (key(first), key(&copy), Box::new(copy))
            }
            "output" => {
                let copy = Arc::new((*first.output).clone());
                (
                    Key::Rec(addr(&first.output), ""),
                    Key::Rec(addr(&copy), ""),
                    Box::new(copy),
                )
            }
            "evidence" => {
                let copy = Arc::new((*first.evidence).clone());
                (
                    Key::Rec(addr(&first.evidence), ""),
                    Key::Rec(addr(&copy), ""),
                    Box::new(copy),
                )
            }
            _ => {
                let raw = first.items[0].raw();
                let span = ast.node(raw).span().expect("span").clone();
                let copy = ast.replace_span(raw, span).expect("copy");
                (Key::Node(raw), Key::Node(copy), Box::new(()))
            }
        };
        let same = |a: &Key, b: &Key| match (a, b) {
            (Key::Rec(x, _), Key::Rec(y, _)) => x == y,
            _ => a == b,
        };
        let bindings: Vec<_> = (product.bindings.iter())
            .map(|(r, key)| match same(key, &original) {
                true => (
                    r.clone(),
                    match (&foreign, key) {
                        (Key::Rec(a, _), Key::Rec(_, t)) => Key::Rec(*a, t),
                        _ => foreign.clone(),
                    },
                ),
                false => (r.clone(), key.clone()),
            })
            .collect();
        assert_ne!(bindings, product.bindings, "{member}");
        let graft = Arc::new(ProjectSQLPlanPortable {
            bindings,
            context: product.context.clone(),
            document: product.document.clone(),
            canonical_bytes: product.canonical_bytes.clone(),
        });
        assert_eq!(
            evaluate_project_sql_plan_document(&graft.document).status,
            Status::Ok
        );
        assert!(
            !_corresponds(&ast, &graft).expect("corresponds"),
            "{member}"
        );
        let checked = verify_project_sql_plan_portable(&ast, &graft, &pair.verified, None)
            .expect("verification");
        assert_eq!(checked.issues, [RuntimeIssue::Correspondence], "{member}");
    }
}

/// tests/test_harness_plan_conformance.py::test_provided_ordering_rebound_and_completed_ordering_keep_distinct_routes
#[test]
fn test_provided_ordering_rebound_and_completed_ordering_keep_distinct_routes() {
    let source = format!(
        "{}query result:\n    from upstream\n    select:\n        id\n    order by:\n        id\n    limit 1\n",
        MIXED_QUALIFY.replace("query result:", "table upstream:")
    );
    let (roots, verified) = construction("rebound", &source, PRESERVE, None);
    let plan = plan_of(&verified);
    let [boundary, limited] = &plan.result_boundaries[..] else {
        panic!("two boundaries")
    };
    assert!(boundary.kind.value() == "relation_ordering" && limited.kind.value() == "limit");
    let ordering = |b: &ProjectSQLResultBoundary| {
        match &b.properties {
        Stage::ProjectIRQueryBlockResultProperties(p) => match &p.ordering {
            Some(pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockRelationOrdering::ProjectIRProvidedRelationOrdering(o)) => o.clone(),
            _ => panic!("a provided ordering"),
        },
        Stage::ProjectIRPropertyStage(_) => panic!("result properties"),
    }
    };
    let (ordering, preserved) = (ordering(boundary), ordering(limited));
    assert!(!Arc::ptr_eq(&ordering, &preserved) && ordering.items == preserved.items);
    let product =
        build_project_sql_plan_portable(&roots.ast, &verified, None, None, None).expect("portable");
    assert_eq!(
        record(&product, &ordering).kind,
        "project_ir_provided_relation_ordering"
    );
    assert_eq!(
        parse_project_sql_plan_document(&product.canonical_bytes).status,
        Status::Ok
    );
    reject_changed(
        &product,
        record(&product, &ordering),
        "output",
        ref_to(record(&product, &preserved.output)),
    );

    let completed = format!(
        "{}query result:\n    from upstream\n    select:\n        id\n    order by:\n        id\n",
        join_source("cross").replace("query result:", "table upstream:")
    );
    let (roots, other) = construction("completed", &completed, PRESERVE, None);
    let product =
        build_project_sql_plan_portable(&roots.ast, &other, None, None, None).expect("portable");
    let inspection = Inspection::new(&parse_project_sql_plan_document(&product.canonical_bytes))
        .expect("inspection");
    assert!(
        inspection
            .for_kind(&"project_ir_provided_relation_ordering".into())
            .expect("kind")
            .is_empty()
    );
    assert!(
        !inspection
            .for_kind(&"project_relation_ordering".into())
            .expect("kind")
            .is_empty()
    );
}

/// tests/test_harness_plan_conformance.py::test_provided_ordering_pure_check_has_no_runtime_dependency
///
/// INDEX §4 forbid: `pietto-observe` (the pure checker) depends only on `indexmap` and `pyvalue`,
/// so it cannot reach `ProjectIRProvidedRelationOrdering::new` (pietto-project-core),
/// `_row_properties`, `_encode_context` or `_corresponds` (pietto-plan). Q2 (a): the public result.
#[test]
fn test_provided_ordering_pure_check_has_no_runtime_dependency() {
    let pair = ordering_pair();
    let outcome = parse_project_sql_plan_document(&pair.product.canonical_bytes);
    assert_eq!(outcome.status, Status::Ok);
    assert_eq!(
        outcome.canonical_bytes.as_ref(),
        Some(&pair.product.canonical_bytes)
    );
}

/// tests/test_harness_plan_conformance.py::test_literal_policy_rebuild_preserves_authored_ast_and_visible_semantic_fields
#[test]
fn test_literal_policy_rebuild_preserves_authored_ast_and_visible_semantic_fields() {
    let _floats = pietto_syntax::forge_float_literals::read();
    let (roots, preserve) = construction("rebuild", ROW_SHARED, PRESERVE, None);
    let old = plan_of(&preserve);
    let Plan::ProjectSQLPlan(bound) = build_project_sql_plan(
        &roots.ast,
        &preserve.completed,
        &preserve.analysis_bundle,
        &preserve.selected_owner,
        BIND_SAFE,
    )
    .expect("plan") else {
        panic!("plan unavailable")
    };
    let checked = verify_project_sql_plan(
        &roots.ast,
        &Plan::ProjectSQLPlan(bound.clone()),
        &preserve.completed,
        &preserve.analysis_bundle,
        &preserve.selected_owner,
        BIND_SAFE,
        None,
    )
    .expect("verification");
    assert!(checked.verified() && Arc::ptr_eq(&checked.completed, &preserve.completed));
    let literals = |p: &ProjectSQLPlan| -> Vec<_> {
        p.literal_sites.iter().map(|s| s.position.literal).collect()
    };
    assert_eq!(literals(&old), literals(&bound));
    let identities =
        |p: &ProjectSQLPlan| -> Vec<_> { p.exports.iter().map(|e| e.identity.clone()).collect() };
    assert_eq!(identities(&old), identities(&bound));
    assert!(old.literal_slots.is_empty() && bound.literal_slots.len() == 17);
    let product =
        build_project_sql_plan_portable(&roots.ast, &preserve, None, None, None).expect("portable");
    let verification = verify_project_sql_plan_portable(&roots.ast, &product, &checked, None)
        .expect("verification");
    assert_eq!(verification.issues, [RuntimeIssue::InvalidRequest]);
}

/// tests/test_harness_plan_conformance.py::test_target_only_reassessment_keeps_the_original_neutral_request
#[test]
fn test_target_only_reassessment_keeps_the_original_neutral_request() {
    let (roots, verified) = construction("reassessment", CONTROL, PRESERVE, None);
    let plan = plan_of(&verified);
    let (envelope, scope) = (verified.envelope.clone(), plan.scope.clone());
    let applicable = assessment(&roots, &verified, "applicable");
    let mismatched = assessment(&roots, &verified, "mismatch");
    assert!(!Arc::ptr_eq(&applicable.request, &mismatched.request));
    assert!(Arc::ptr_eq(&applicable.source_verification, &verified));
    assert!(Arc::ptr_eq(&mismatched.source_verification, &verified));
    assert!(Arc::ptr_eq(&plan_of(&verified), &plan));
    assert!(match (&verified.envelope, &envelope) {
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        (None, None) => true,
        _ => false,
    });
    assert!(Arc::ptr_eq(&plan_of(&verified).scope, &scope));
    assert!(
        applicable
            .assessment
            .lookups
            .iter()
            .any(|q| q.profile_applicable)
    );
    assert!(
        !mismatched
            .assessment
            .lookups
            .iter()
            .any(|q| q.profile_applicable)
    );
    assert_eq!(
        applicable.assessment.summary.posture.value(),
        "incomplete_requirement_assessment"
    );
    assert_eq!(
        mismatched.assessment.summary.posture.value(),
        "incomplete_requirement_assessment"
    );
    let product =
        build_project_sql_plan_portable(&roots.ast, &verified, None, None, Some(&applicable))
            .expect("portable");
    assert!(
        !verify_project_sql_plan_portable(&roots.ast, &product, &verified, Some(&mismatched))
            .expect("verification")
            .verified()
    );
}
