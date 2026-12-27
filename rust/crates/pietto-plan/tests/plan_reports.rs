//! SQL plans and their requirement reports over the requirement-report cases of Pietto 0.2.3's
//! `tests/_pietto_plan_reports.py` (`tests/fixtures/plan_reports/`), ported from 0.2.3's
//! `tests/test_plan_*.py`, whose subject modules (`_project.project_sql_plan*`) leave the tree:
//!
//! - grafts (`_graft(plan, demands=...)` and the like): each case is planned under both literal
//!   policies and verified, and then every non-empty inventory is forged three ways (first item
//!   dropped, first item repeated, order reversed); the verifier must refuse each forgery;
//! - `tests/test_plan_demands.py`: the report's typed records keep the plan's own originals.
#![allow(clippy::arc_with_non_send_sync)] // the plan's records are not `Send`/`Sync`

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

use pietto_ast::ast_nodes::Ast;
use pietto_diag::errors::Severity;
use pietto_plan::_project::project_sql_plan::ProjectSQLPlan;
use pietto_plan::_project::project_sql_plan::ProjectSQLPlanRef;
use pietto_plan::_project::project_sql_plan_aggregation::ProjectSQLAggregateDemandKind;
use pietto_plan::_project::project_sql_plan_literals::{
    ProjectSQLLiteralPolicy, ProjectSQLLiteralTag,
};
use pietto_plan::_project::project_sql_plan_requirements::{
    ProjectSQLAggregateEvidenceKind, ProjectSQLDemandFamily, ProjectSQLDemandLinkKind,
    ProjectSQLDemandSubkind, ProjectSQLRealizationPosture, ProjectSQLReportTargetPosture,
    ProjectSQLRequirementReport, build_project_sql_requirement_report, demand_ref,
    verify_project_sql_requirement_report,
};
use pietto_plan::_project::project_sql_plan_results::ProjectSQLResultDemandKind;
use pietto_plan::_project::project_sql_plan_verification::verify_project_sql_plan;
use pietto_plan::py::ProjectSQLPlanOrProjectSQLPlanUnavailable as Plan;
use pietto_project_core::_project::project_single_match::ProjectSingleMatchState;
use pietto_qbir::_project::project_query_block_ir::{
    ProjectIRQueryBlockSnapshot, build_project_query_block_ir,
};
use pietto_qbir::_project::project_query_block_ir_verification::verify_project_query_block_ir;

use crate::forge;

use forge::Roots;

fn roots(name: &str, source: &str) -> Roots {
    // `_pietto_plan_joins._requests`: one direct-binary request per join condition.
    let joined = ["join", "path", "partial_path", "set_membership"].contains(&name);
    let roots = forge::many(name, &[source], joined).remove(0);
    assert!(
        roots.completed.ok,
        "{name}: {:?}",
        roots.completed.diagnostics
    );
    roots
}

impl Roots {
    /// `_pietto_plan_reports._reported`: the plan, verified, and its verified report.
    fn report(
        &self,
        policy: ProjectSQLLiteralPolicy,
    ) -> (Arc<ProjectSQLPlan>, Arc<ProjectSQLRequirementReport>) {
        let plan = self.plan(policy);
        let source = verify_project_sql_plan(
            &self.ast,
            &Plan::ProjectSQLPlan(plan.clone()),
            &self.completed,
            &self.bundle,
            &self.selected,
            policy,
            None,
        )
        .expect("verification");
        assert!(source.verified(), "{:?}", source.issues);
        let report = build_project_sql_requirement_report(&self.ast, &source).expect("report");
        let checked =
            verify_project_sql_requirement_report(&self.ast, &report, &source).expect("checked");
        assert!(checked.verified(), "{:?}", checked.issues);
        (plan, report)
    }
}

fn case(name: &str) -> Roots {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/plan_reports")
        .join(format!("{name}.pietto"));
    roots(name, &std::fs::read_to_string(path).expect("source"))
}

fn family(report: &ProjectSQLRequirementReport, family: ProjectSQLDemandFamily) -> usize {
    report
        .entries
        .iter()
        .filter(|entry| entry.family == family)
        .count()
}

/// `test_minimal_demands_are_not_runtime_obligations_or_ready_flags`.
#[test]
fn minimal_demands_are_not_runtime_obligations() {
    let (plan, report) = case("minimal").report(ProjectSQLLiteralPolicy::PreserveLiterals);
    assert!(family(&report, ProjectSQLDemandFamily::Source) > 0);
    assert!(family(&report, ProjectSQLDemandFamily::Export) > 0);
    assert!(report.single_matches.is_empty() && report.hidden_realizations.is_empty());
    assert!(report.summary.original_proved.is_empty());
    assert!(report.summary.enforcement_required.is_empty());
    assert_eq!(
        report.summary.target,
        ProjectSQLReportTargetPosture::NotAssessed
    );
    // An owned source port has no direct demand.
    let port = &plan.source_ports[0].r#ref;
    assert!(
        report
            .entries
            .iter()
            .all(|entry| !Arc::ptr_eq(&entry.subject, port))
    );
    assert_eq!(report.entries.len(), plan.demands.len());
    for (entry, demand) in report.entries.iter().zip(&plan.demands) {
        assert!(Arc::ptr_eq(demand_ref(&entry.demand), demand_ref(demand)));
    }
}

/// `test_aggregate_evidence_is_not_a_synthesized_enforcement_verdict`.
#[test]
fn aggregate_evidence_keeps_the_plans_risks() {
    let (plan, report) = case("aggregate").report(ProjectSQLLiteralPolicy::BindSafeLiterals);
    let kinds: BTreeSet<_> = report
        .aggregate_evidence
        .iter()
        .map(|r| r.kind.value())
        .collect();
    let all: BTreeSet<_> = ProjectSQLAggregateEvidenceKind::ALL
        .iter()
        .map(|k| k.value())
        .collect();
    assert_eq!(kinds, all);
    assert_eq!(report.aggregate_evidence.len(), plan.aggregate_risks.len());
    assert!(report.single_matches.is_empty() && report.summary.enforcement_required.is_empty());
    for (risk, record) in plan.aggregate_risks.iter().zip(&report.aggregate_evidence) {
        assert!(Arc::ptr_eq(&record.original, risk));
    }
    let (hidden, report) = case("hidden_group").report(ProjectSQLLiteralPolicy::PreserveLiterals);
    assert!(!hidden.group_keys.is_empty());
    let group = ProjectSQLDemandSubkind::ProjectSQLAggregateDemandKind(
        ProjectSQLAggregateDemandKind::GroupComparison,
    );
    assert!(report.entries.iter().any(|entry| entry.subkind == group));
}

/// `test_hidden_order_is_pending_realization_and_never_an_available_value`.
#[test]
fn hidden_order_is_a_pending_realization() {
    let (plan, report) = case("hidden_order").report(ProjectSQLLiteralPolicy::PreserveLiterals);
    let [record] = report.hidden_realizations.as_slice() else {
        panic!("one hidden realization")
    };
    let [original] = plan.hidden_order_requirements.as_slice() else {
        panic!("one hidden order requirement")
    };
    assert!(Arc::ptr_eq(&record.original, original));
    assert_eq!(record.posture, ProjectSQLRealizationPosture::Pending);
    assert_eq!(
        record.entry.subkind,
        ProjectSQLDemandSubkind::ProjectSQLResultDemandKind(ProjectSQLResultDemandKind::Hidden)
    );
    assert!(
        plan.result_ports
            .iter()
            .all(|port| !Arc::ptr_eq(&port.r#ref, &original.r#ref))
    );
    let [pending] = report.summary.pending_realizations.as_slice() else {
        panic!("one pending realization")
    };
    assert!(Arc::ptr_eq(pending, record));
    assert!(report.summary.enforcement_required.is_empty());
}

/// `test_literal_composite_propositions_and_bidirectional_context_links`.
#[test]
fn literal_demands_link_to_their_contexts() {
    let _floats = pietto_syntax::forge_float_literals::read();
    let roots = case("literal_tags");
    for policy in ProjectSQLLiteralPolicy::ALL {
        let (plan, report) = roots.report(*policy);
        let literals: Vec<_> = (report.entries.iter())
            .filter(|entry| entry.family == ProjectSQLDemandFamily::Literal)
            .collect();
        assert_eq!(literals.len(), plan.bind_uses.len(), "{policy:?}");
        if *policy == ProjectSQLLiteralPolicy::BindSafeLiterals {
            let tags: BTreeSet<_> = literals.iter().filter_map(|e| e.subkind.value()).collect();
            // The case reads each number with a dot as a Float.
            let all: BTreeSet<_> = (ProjectSQLLiteralTag::ALL.iter())
                .filter(|t| **t != ProjectSQLLiteralTag::Decimal)
                .map(|t| t.value())
                .collect();
            assert_eq!(tags, all);
        }
        for entry in literals {
            let pietto_plan::_project::project_sql_plan::ProjectSQLDemand::ProjectSQLLiteralDemand(
                demand,
            ) = &entry.demand
            else {
                panic!("a literal entry holds a literal demand")
            };
            let edges: Vec<_> = (report.links.iter())
                .filter(|link| Arc::ptr_eq(&link.source, entry))
                .collect();
            assert_eq!(edges.len(), demand.contexts.len());
            assert!(
                edges
                    .iter()
                    .all(|e| e.kind == ProjectSQLDemandLinkKind::LiteralContext)
            );
        }
    }
}

macro_rules! forge {
    ($roots:expr, $plan:expr, $policy:expr, $at:expr, $copy:ident;
     $($field:ident),* $(,)?) => {{
        let mut forged = 0;
        $(
            let items = &$plan.$field;
            let mut variants = Vec::new();
            if !items.is_empty() {
                variants.push(("dropped", items[1..].to_vec()));
                let mut repeated = items.clone();
                repeated.insert(0, items[0].clone());
                variants.push(("repeated", repeated));
                if items.len() > 1 {
                    variants.push(("reversed", items.iter().rev().cloned().collect()));
                }
            }
            for (how, value) in variants {
                let plan = ProjectSQLPlan { $field: value, ..$copy(&$plan) };
                assert!(
                    !$roots.verified(plan, $policy),
                    "{}: {} {how} still verifies",
                    $at,
                    stringify!($field)
                );
                forged += 1;
            }
        )*
        forged
    }};
}

macro_rules! plan_fields {
    ($($field:ident),* $(,)?) => {
        fn copy(plan: &ProjectSQLPlan) -> ProjectSQLPlan {
            ProjectSQLPlan {
                literal_policy: plan.literal_policy,
                fixed_envelope: plan.fixed_envelope.clone(),
                scope: plan.scope.clone(),
                bindings: plan.bindings.clone(),
                $($field: plan.$field.clone(),)*
            }
        }

        fn forge_all(roots: &Roots, plan: &ProjectSQLPlan, policy: ProjectSQLLiteralPolicy, at: &str) -> usize {
            forge!(roots, plan, policy, at, copy; $($field),*)
        }
    };
}

plan_fields!(
    parameters,
    literal_sites,
    literal_slots,
    bind_uses,
    sources,
    blocks,
    input_uses,
    source_ports,
    input_ports,
    all_exports,
    exports,
    projections,
    boundaries,
    expression_block_uses,
    captures,
    symbols,
    origins,
    demands,
    expression_sites,
    expressions,
    operands,
    stage_ports,
    let_values,
    filters,
    joins,
    join_inputs,
    join_ports,
    relationship_matches,
    join_tails,
    single_matches,
    single_match_proofs,
    aggregations,
    group_keys,
    aggregates,
    aggregate_projections,
    aggregate_risks,
    windows,
    window_uses,
    window_arguments,
    window_policies,
    window_projections,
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
    result_exports,
    set_bodies,
    set_operands,
    set_inputs,
    set_columns,
    values_bodies,
    values_columns,
    collects,
    unnests,
);

#[test]
fn grafted_plan_inventories_fail_verification() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/plan_reports");
    let mut names: Vec<_> = std::fs::read_dir(&dir)
        .expect("fixtures")
        .map(|entry| entry.expect("entry").path())
        .collect();
    names.sort();
    assert_eq!(names.len(), 16);
    let mut forged = 0;
    for path in names {
        let name = path
            .file_stem()
            .expect("stem")
            .to_string_lossy()
            .into_owned();
        let roots = roots(&name, &std::fs::read_to_string(&path).expect("source"));
        for policy in ProjectSQLLiteralPolicy::ALL {
            let at = format!("{name} {policy:?}");
            let plan = roots.plan(*policy);
            assert!(
                roots.verified(copy(&plan), *policy),
                "{at}: the copy verifies"
            );
            forged += forge_all(&roots, &plan, *policy, &at);
            // The scalar members are grafted from the other policy's plan.
            for other in ProjectSQLLiteralPolicy::ALL.iter().filter(|p| *p != policy) {
                let theirs = roots.plan(*other);
                let grafted = ProjectSQLPlan {
                    literal_policy: *other,
                    ..copy(&plan)
                };
                assert!(!roots.verified(grafted, *policy), "{at}: literal_policy");
                let grafted = ProjectSQLPlan {
                    fixed_envelope: theirs.fixed_envelope.clone(),
                    ..copy(&plan)
                };
                let same = Arc::ptr_eq(&theirs.fixed_envelope, &plan.fixed_envelope);
                assert!(
                    same || !roots.verified(grafted, *policy),
                    "{at}: fixed_envelope"
                );
            }
        }
    }
    println!("{forged} forged inventories refused");
    assert!(forged > 500, "{forged}");
}

fn fixtures() -> Vec<(String, Roots)> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/plan_reports");
    let mut paths: Vec<_> = std::fs::read_dir(&dir)
        .expect("fixtures")
        .map(|entry| entry.expect("entry").path())
        .collect();
    paths.sort();
    assert_eq!(paths.len(), 16);
    (paths.into_iter())
        .map(|path| {
            let name = path
                .file_stem()
                .expect("stem")
                .to_string_lossy()
                .into_owned();
            let source = std::fs::read_to_string(&path).expect("source");
            let roots = roots(&name, &source);
            (name, roots)
        })
        .collect()
}

/// `test_original_single_match_scope_proofs_and_posture` and
/// `test_except_membership_and_limit_zero_retain_original_warning`: every single-match record
/// keeps the plan's original, its state, enforcement flag, diagnostic and proof entries, and is
/// summarized by its posture.
#[test]
fn single_match_records_keep_the_plans_originals() {
    let mut records = 0;
    for (name, roots) in fixtures() {
        let (plan, report) = roots.report(ProjectSQLLiteralPolicy::BindSafeLiterals);
        assert_eq!(
            report.single_matches.len(),
            plan.single_matches.len(),
            "{name}"
        );
        // The Python test's `{entry.subject: entry}` map: the last join entry wins.
        let entry_of = |subject: &Arc<ProjectSQLPlanRef>| {
            (report.entries.iter())
                .filter(|e| e.family == ProjectSQLDemandFamily::Join)
                .rfind(|e| Arc::ptr_eq(&e.subject, subject))
                .expect("join entry")
        };
        for (original, record) in plan.single_matches.iter().zip(&report.single_matches) {
            records += 1;
            assert!(Arc::ptr_eq(&record.original, original), "{name}");
            assert!(
                Arc::ptr_eq(&record.entry, entry_of(&original.r#ref)),
                "{name}"
            );
            assert_eq!(record.state, original.assessment.state, "{name}");
            assert_eq!(
                record.enforcement_required, original.downstream_enforcement_required,
                "{name}"
            );
            assert_eq!(
                record.diagnostic.as_ref().map(Arc::as_ptr),
                original.diagnostic.as_ref().map(Arc::as_ptr),
                "{name}"
            );
            let proofs: Vec<_> = (plan.single_match_proofs.iter())
                .filter(|p| Arc::ptr_eq(&p.obligation, &original.r#ref))
                .map(|p| entry_of(&p.r#ref))
                .collect();
            assert_eq!(record.proof_entries.len(), proofs.len(), "{name}");
            assert!(
                (record.proof_entries.iter().zip(&proofs)).all(|(a, b)| Arc::ptr_eq(a, b)),
                "{name}"
            );
            let summary = if record.state == ProjectSingleMatchState::LegalUnproved {
                let warning = record.diagnostic.as_ref().expect("warning");
                assert_eq!(warning.severity, Severity::Warning, "{name}");
                &report.summary.enforcement_required
            } else {
                assert!(!record.enforcement_required, "{name}");
                &report.summary.original_proved
            };
            assert!(summary.iter().any(|r| Arc::ptr_eq(r, record)), "{name}");
        }
    }
    assert!(records >= 3, "{records}");
    // EXCEPT membership under LIMIT 0 keeps the original warning.
    let (plan, report) = case("set_membership").report(ProjectSQLLiteralPolicy::BindSafeLiterals);
    assert_eq!(plan.result_limits[0].value, Some(0));
    assert!(report.single_matches[0].enforcement_required);
}

/// The query-block counterpart of `grafted_plan_inventories_fail_verification` (the
/// `test_ir_*` grafts of `_project.project_query_block_ir_verification`): a snapshot copy
/// verifies, and every forged inventory is refused at construction (`__post_init__`, as
/// `dataclasses.replace` runs it) or by the verifier.
#[test]
fn grafted_query_block_inventories_fail_verification() {
    fn refused(ast: &Ast, root: ProjectIRQueryBlockSnapshot) -> bool {
        root.__post_init__().is_err()
            || verify_project_query_block_ir(&Arc::new(root), ast).map_or(true, |v| !v.verified())
    }
    let mut forged = 0;
    for (name, roots) in fixtures() {
        let ir = build_project_query_block_ir(&roots.completed, &roots.ast).expect("ir");
        let copy = || ProjectIRQueryBlockSnapshot {
            completed: ir.completed.clone(),
            base_plan: ir.base_plan.clone(),
            join_stage: ir.join_stage.clone(),
            owners: ir.owners.clone(),
            dependencies: ir.dependencies.clone(),
            schedule: ir.schedule.clone(),
            entries: ir.entries.clone(),
            grain_origins: ir.grain_origins.clone(),
            structural: ir.structural.clone(),
            requirements: ir.requirements.clone(),
            expression_uses: ir.expression_uses.clone(),
            capture_uses: ir.capture_uses.clone(),
            captured_fields: ir.captured_fields.clone(),
        };
        assert!(!refused(&roots.ast, copy()), "{name}: the copy verifies");
        macro_rules! forge {
            ($($field:ident),*) => {$(
                let items = &ir.$field;
                if !items.is_empty() {
                    let mut repeated = items.clone();
                    repeated.insert(0, items[0].clone());
                    let mut variants = vec![("dropped", items[1..].to_vec()), ("repeated", repeated)];
                    if items.len() > 1 {
                        variants.push(("reversed", items.iter().rev().cloned().collect()));
                    }
                    for (how, value) in variants {
                        let root = ProjectIRQueryBlockSnapshot { $field: value, ..copy() };
                        assert!(refused(&roots.ast, root), "{name}: {} {how} still verifies", stringify!($field));
                        forged += 1;
                    }
                }
            )*};
        }
        forge!(
            owners,
            dependencies,
            schedule,
            entries,
            requirements,
            expression_uses,
            capture_uses,
            captured_fields
        );
    }
    println!("{forged} forged query-block inventories refused");
    assert!(forged > 100, "{forged}");
}
