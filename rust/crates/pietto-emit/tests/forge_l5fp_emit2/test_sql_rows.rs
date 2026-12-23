//! `tests/test_sql_rows.py`: MySQL cells forced past their laws (Python `monkeypatch` on the
//! builder, the `forge-hooks` end-to-end form) meet the live verifier, and refused statements
//! report main's blockers.

use std::cell::RefCell;
use std::sync::Arc;

use pietto_ast::ast_nodes::Ast;
use pietto_emit::_project::forge_hooks::patch;
use pietto_emit::_project::project_sql_emission::EmissionArtifact;
use pietto_emit::_project::project_sql_emission_contract::{Blocker, PreparedEmission};
use pietto_emit::_project::project_sql_emission_rows::{Cell, PlanCells, RowValue};
use pietto_emit::_project::project_sql_emission_verification::verify_project_sql_emission;
use pietto_emit::ports::GuardPort;
use pietto_emit::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery as Query;
use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression as PlanExpr;

use crate::forge::{Case, Record, build_case, cases};
use crate::forge_l5fp_emit2::FIXTURE;
use crate::forge_l5fp_emit2::forge_l5fp_emit2::common::{numeric, numeric_blockers};

const FILE: &str = "test_sql_rows";
const PLAN: &str = "plan_ast_correspondence";

type FloatCell = fn(&Ast, &PreparedEmission, &PlanExpr) -> Option<Cell>;
type Blockers =
    fn(&Ast, &Arc<PreparedEmission>, Option<&dyn Fn(&PreparedEmission)>) -> Vec<Arc<Blocker>>;
type RowQueryCheck = fn(&Ast, &Arc<PreparedEmission>, &Query, Option<&dyn GuardPort>) -> bool;

fn cell(parts: [&str; 3]) -> Cell {
    Cell::Tuple(parts.iter().map(|part| Cell::s(part)).collect())
}

/// `verify_project_sql_emission(artifact, artifact.request).issues` of a built case.
fn live_issues(case: &Case) -> Vec<String> {
    let artifact: Arc<dyn EmissionArtifact> = case.outcome.artifact.clone().expect("an artifact");
    let request = case.artifact().request.clone();
    verify_project_sql_emission(&artifact, &request).issues
}

/// The live verifier refuses a forged success by its plan walk, also with its own derivation
/// of the emission blockers bypassed (`patch.setattr(verification, "emission_blockers", ...)`).
fn assert_live_refusal(case: &Case, id: &str, bypassed_too: bool) {
    assert_eq!(
        case.outcome.status, "VERIFIED",
        "{id}: {:?}",
        case.outcome.blockers
    );
    assert_eq!(live_issues(case), [PLAN], "{id}");
    if bypassed_too {
        let _bypass = patch::<Blockers>("verification.emission_blockers", |_, _, _| Vec::new());
        assert_eq!(live_issues(case), [PLAN], "{id}: blockers bypassed");
    }
}

/// tests/test_sql_rows.py::test_a_mysql_float_row_comparison_forged_past_its_cell_is_refused
///
/// The pure-boundary half (the test-side observation refused by the test-side
/// `_pietto_sql_emission_pure_boundary`) retires with its helpers (09:18Z harness-helper class).
#[test]
fn test_a_mysql_float_row_comparison_forged_past_its_cell_is_refused() {
    let all = cases(
        FIXTURE,
        FILE,
        "test_a_mysql_float_row_comparison_forged_past_its_cell_is_refused",
    );
    assert_eq!(all.len(), 24);
    for (id, calls) in all {
        let case = {
            let _cell = patch::<FloatCell>("rows.mysql_float_cell", |_, _, _| {
                Some(cell(["same_row", "select", "=="]))
            });
            build_case(&calls[0])
        };
        assert_live_refusal(&case, &id, true);
    }
}

/// `_forged_anti`: the build while the cell law admits every comparison as an ANTI cell.
fn forged_anti(record: &Record) -> Case {
    let _cell = patch::<FloatCell>("rows.mysql_float_cell", |_, _, _| {
        Some(cell(["anti", "none", "=="]))
    });
    build_case(record)
}

/// tests/test_sql_rows.py::test_a_mysql_anti_comparison_forged_past_its_cell_is_refused
///
/// The pure-boundary half retires with its helpers (09:18Z harness-helper class).
#[test]
fn test_a_mysql_anti_comparison_forged_past_its_cell_is_refused() {
    let all = cases(
        FIXTURE,
        FILE,
        "test_a_mysql_anti_comparison_forged_past_its_cell_is_refused",
    );
    assert_eq!(all.len(), 27);
    for (id, calls) in all {
        assert_live_refusal(&forged_anti(&calls[0]), &id, true);
    }
}

/// tests/test_sql_rows.py::test_a_forged_anti_source_only_difference_is_refused_live
#[test]
fn test_a_forged_anti_source_only_difference_is_refused_live() {
    let all = cases(
        FIXTURE,
        FILE,
        "test_a_forged_anti_source_only_difference_is_refused_live",
    );
    assert_eq!(all.len(), 5);
    for (id, calls) in all {
        assert_live_refusal(&forged_anti(&calls[0]), &id, false);
    }
}

/// `_forged_nullsafe`'s replacement: every `same_value` call of the plan is a JOIN cell call.
fn every_same_value(_: &Ast, request: &PreparedEmission) -> PlanCells {
    let plan = request.plan().expect("a plan");
    (plan.expressions.iter())
        .filter_map(|expression| match expression {
            PlanExpr::ProjectSQLScalarCall(call) if call.callee_symbol.name == "same_value" => {
                Some(call.r#ref.clone())
            }
            _ => None,
        })
        .collect()
}

/// tests/test_sql_rows.py::test_a_null_safe_join_condition_forged_past_its_cell_is_refused
///
/// The pure-boundary half retires with its helpers (09:18Z harness-helper class).
#[test]
fn test_a_null_safe_join_condition_forged_past_its_cell_is_refused() {
    let all = cases(
        FIXTURE,
        FILE,
        "test_a_null_safe_join_condition_forged_past_its_cell_is_refused",
    );
    assert_eq!(all.len(), 42);
    for (id, calls) in all {
        let case = {
            let _calls = patch::<fn(&Ast, &PreparedEmission) -> PlanCells>(
                "rows.nullsafe_join_calls",
                every_same_value,
            );
            build_case(&calls[0])
        };
        assert_live_refusal(&case, &id, false);
    }
}

thread_local! {
    static SEEN: RefCell<Vec<Vec<Arc<Blocker>>>> = const { RefCell::new(Vec::new()) };
}

/// The spy on `emission.emission_blockers`: the real derivation, recorded.
fn seen_blockers(
    ast: &Ast,
    request: &Arc<PreparedEmission>,
    guarded: Option<&dyn Fn(&PreparedEmission)>,
) -> Vec<Arc<Blocker>> {
    let found =
        pietto_emit::_project::project_sql_emission_ast::emission_blockers(ast, request, guarded);
    SEEN.with(|seen| seen.borrow_mut().push(found.clone()));
    found
}

/// `monkeypatch.setattr(emission, "verify_row_query", lambda request, query: False)`, then the
/// build of `record`.
fn refused_late(record: &Record) -> Case {
    let _late = patch::<RowQueryCheck>("emission.verify_row_query", |_, _, _, _| false);
    build_case(record)
}

/// tests/test_sql_rows.py::test_a_refused_mysql_cell_query_reports_main_blockers_from_any_check
#[test]
fn test_a_refused_mysql_cell_query_reports_main_blockers_from_any_check() {
    let all = cases(
        FIXTURE,
        FILE,
        "test_a_refused_mysql_cell_query_reports_main_blockers_from_any_check",
    );
    let calls = &all[0].1;
    assert_eq!((all.len(), calls.len()), (1, 2));
    let checked = {
        let _spy = patch::<Blockers>("emission.emission_blockers", seen_blockers);
        build_case(&calls[0])
    };
    // Both a+b and a+1 use the target's signed overflow checks. A late
    // verification failure has no independent physical-range blocker.
    assert_eq!(checked.outcome.status, "VERIFIED");
    assert!(live_issues(&checked).is_empty());
    SEEN.with(|seen| assert!(seen.borrow()[0].is_empty()));
    let failed = refused_late(&calls[1]);
    assert_eq!(failed.outcome.status, "BLOCKED");
    assert_eq!(failed.outcome.blockers.len(), 1);
    let only = &failed.outcome.blockers[0];
    assert_eq!(
        (only.code.as_str(), only.detail.as_str()),
        ("PIE-B1008", "internal_plan_ast_correspondence")
    );
    assert!(only.location.is_none());
}

/// tests/test_sql_rows.py::test_a_refused_mysql_remainder_query_reports_main_blockers_from_a_later_check
#[test]
fn test_a_refused_mysql_remainder_query_reports_main_blockers_from_a_later_check() {
    let all = cases(
        FIXTURE,
        FILE,
        "test_a_refused_mysql_remainder_query_reports_main_blockers_from_a_later_check",
    );
    assert_eq!(all.len(), 1);
    assert_eq!(
        numeric_blockers(&refused_late(&all[0].1[0])),
        numeric(&[("PIE-B1003", "float_remainder_not_admitted", 19, 9)])
    );
}

/// tests/test_sql_rows.py::test_a_refused_mysql_division_query_reports_main_blockers_from_a_later_check
#[test]
fn test_a_refused_mysql_division_query_reports_main_blockers_from_a_later_check() {
    let all = cases(
        FIXTURE,
        FILE,
        "test_a_refused_mysql_division_query_reports_main_blockers_from_a_later_check",
    );
    assert_eq!(all.len(), 2, "one case per literal policy");
    let expected: Vec<(&str, &str, i64, i64)> = [15, 16, 17, 18]
        .into_iter()
        .map(|line| ("PIE-B1003", "binary_operator_not_admitted", line, 9))
        .collect();
    for (id, calls) in all {
        assert_eq!(
            numeric_blockers(&refused_late(&calls[0])),
            numeric(&expected),
            "{id}"
        );
    }
}

/// The public half of a per-projection derivation count: each recorded world (1, 20 and 40
/// cells) is emitted and verifies.
fn assert_worlds_verify(function: &str) {
    let all = cases(FIXTURE, FILE, function);
    let calls = &all[0].1;
    assert_eq!((all.len(), calls.len()), (1, 3));
    for record in calls {
        let case = build_case(record);
        assert!(
            case.outcome.artifact.is_some(),
            "{:?}",
            case.outcome.blockers
        );
        assert!(live_issues(&case).is_empty());
    }
}

/// tests/test_sql_rows.py::test_mysql_remainder_cells_are_derived_once_per_projection
///
/// The call counts (P76-PERF-2) are a Python performance law and retire as D-l5fx-pcore-2 (a)
/// rules; the public half, each world emitted and verified, is ported.
#[test]
fn test_mysql_remainder_cells_are_derived_once_per_projection() {
    assert_worlds_verify("test_mysql_remainder_cells_are_derived_once_per_projection");
}

/// tests/test_sql_rows.py::test_mysql_division_cells_are_derived_once_per_projection
///
/// As the remainder twin: the counts retire (Python performance law), the public half is ported.
#[test]
fn test_mysql_division_cells_are_derived_once_per_projection() {
    assert_worlds_verify("test_mysql_division_cells_are_derived_once_per_projection");
}

/// tests/test_sql_rows.py::test_a_foreign_match_port_is_rejected_by_the_applicability_check
///
/// Rust's `match_applicability` reads the plan through the prepared request (Python's
/// `checked`): the forged plan enters through a copy of the request over a copy of the
/// verification.
#[test]
fn test_a_foreign_match_port_is_rejected_by_the_applicability_check() {
    use pietto_emit::_project::project_sql_emission_contract::{
        Preparation, prepare_project_sql_emission,
    };
    use pietto_emit::_project::project_sql_emission_rows::match_applicability;
    use pietto_plan::_project::project_sql_plan_expressions::{
        ProjectSQLMatchReference, ProjectSQLSite,
    };
    use pietto_plan::py::ProjectSQLPlanOrProjectSQLPlanUnavailable as PlanOrUnavailable;

    use crate::forge::plan_of;
    use crate::graft;

    let all = cases(
        FIXTURE,
        FILE,
        "test_a_foreign_match_port_is_rejected_by_the_applicability_check",
    );
    assert_eq!(all.len(), 2);
    for (id, calls) in all {
        let case = build_case(&calls[0]);
        let Preparation::Prepared(request) = prepare_project_sql_emission(
            &case.ast,
            &case.checked,
            calls[0].contract.as_bytes(),
            None,
            None,
            false,
        ) else {
            panic!("{id}: not prepared")
        };
        let plan = plan_of(&case);
        let sites: Vec<_> = (plan.expression_sites.iter())
            .filter_map(|site| match site {
                ProjectSQLSite::ProjectSQLMatchSite(site) => Some(site.r#ref.clone()),
                _ => None,
            })
            .collect();
        let references: Vec<&Arc<ProjectSQLMatchReference>> = (plan.expressions.iter())
            .filter_map(|expression| match expression {
                PlanExpr::ProjectSQLMatchReference(reference)
                    if sites
                        .iter()
                        .any(|site| Arc::ptr_eq(site, reference.site.r#ref())) =>
                {
                    Some(reference)
                }
                _ => None,
            })
            .collect();
        assert!(
            !references.is_empty(),
            "{id}: the fixture must retain a real pre-match reference"
        );
        // The retained ON condition is applicable as authored.
        assert!(match_applicability(&case.ast, &request).is_empty(), "{id}");
        // A foreign port keeps the same reference spelling, symbol and logical type, and is
        // still rejected because it is not this site's own pre-match port.
        let original = references[0];
        let foreign = Arc::new(graft!(**original, port = plan.sources[0].r#ref.clone()));
        assert!(Arc::ptr_eq(&foreign.symbol, &original.symbol));
        let expressions = (plan.expressions.iter())
            .map(|expression| match expression {
                PlanExpr::ProjectSQLMatchReference(reference)
                    if Arc::ptr_eq(reference, original) =>
                {
                    PlanExpr::ProjectSQLMatchReference(foreign.clone())
                }
                other => other.clone(),
            })
            .collect();
        let changed = Arc::new(graft!(*plan, expressions = expressions));
        let checked = Arc::new(graft!(
            *case.checked,
            plan = PlanOrUnavailable::ProjectSQLPlan(changed)
        ));
        let forged = graft!(*request, verification = checked);
        let problems = match_applicability(&case.ast, &forged);
        let codes: Vec<(&str, &str)> = problems.iter().map(|(c, d, _, _)| (*c, *d)).collect();
        assert_eq!(
            codes,
            [(
                "PIE-B1001",
                "internal_match_reference_outside_pre_match_scope"
            )],
            "{id}"
        );
        assert!(Arc::ptr_eq(&problems[0].2, &foreign.r#ref), "{id}");
    }
}

impl crate::forge::Graft
    for pietto_plan::_project::project_sql_plan_expressions::ProjectSQLMatchReference
{
    fn forge_copy(&self) -> Self {
        Self {
            r#ref: self.r#ref.clone(),
            site: self.site.clone(),
            value_type: self.value_type.clone(),
            expression: self.expression.clone(),
            reference: self.reference.clone(),
            port: self.port.clone(),
            symbol: self.symbol.clone(),
        }
    }
}

/// `replace(operation, kind=..., operands=..., realization=...)`.
fn operation_with(
    value: &RowValue,
    kind: Option<&str>,
    operands: Option<Vec<RowValue>>,
    realization: Option<Arc<pietto_emit::_project::project_sql_emission_rows::Realization>>,
) -> RowValue {
    use pietto_emit::_project::project_sql_emission_rows::SQLOperation;
    let RowValue::SQLOperation(operation) = value else {
        panic!("not an operation")
    };
    RowValue::SQLOperation(Arc::new(SQLOperation {
        original: operation.original.clone(),
        kind: kind.map_or_else(|| operation.kind.clone(), Into::into),
        operands: operands.unwrap_or_else(|| operation.operands.clone()),
        realization: realization.unwrap_or_else(|| operation.realization.clone()),
    }))
}

/// The 10 corruptions of `test_row_correspondence_corruptions_are_rejected`, in its order.
const ROW_MUTATIONS: &[&str] = &[
    "operator",
    "operand_order",
    "stage_binding",
    "carry_column",
    "predicate_root",
    "generated_requirement",
    "original_requirement",
    "both_requirements",
    "parameter",
    "range",
];

/// tests/test_sql_rows.py::test_row_correspondence_corruptions_are_rejected
///
/// `parameter` (`fixed_values=(1,)`, an int where the artifact holds fixed literal records) is
/// type-enforced: `EmissionArtifactBase.fixed_values: Vec<Arc<ProjectSQLFixedLiteralValue>>`.
#[test]
fn test_row_correspondence_corruptions_are_rejected() {
    use pietto_emit::_project::project_sql_emission::{
        EmissionArtifactBase, EmissionOutcome, serialize_project_sql_emission,
    };
    use pietto_emit::_project::project_sql_emission_ast::{RowColumn, Unit};
    use pietto_emit::_project::project_sql_emission_rows::{Dict, PlanRef, SQLStageReference};
    use pyvalue::PyStr;
    use pyvalue::json::Value;
    use pyvalue::json_read::{Hooks, loads};

    use crate::forge::{artifact_with, copy_body, units, value_column_with, with_units};
    use crate::forge_l5fp_emit2::forge_l5fp_emit2::common::status_and_blockers;
    use crate::graft;

    let all = cases(
        FIXTURE,
        FILE,
        "test_row_correspondence_corruptions_are_rejected",
    );
    let case = build_case(&all[0].1[0]);
    let artifact = case.artifact();
    let query = &artifact.ast;
    let bodies = units(query);
    let row = |unit: &Unit| match unit {
        Unit::Row(body) => body.clone(),
        _ => panic!("not a stage body"),
    };
    let last = bodies.len() - 1;
    let final_body = row(&bodies[last]);
    let labelled = |label: &str| {
        (final_body.columns.iter().enumerate())
            .find_map(|(index, column)| match column {
                RowColumn::Value(column) if column.label == label => Some((index, column.clone())),
                _ => None,
            })
            .unwrap_or_else(|| panic!("no {label} column"))
    };
    // `replace(final, columns=...)` with one value column's value replaced.
    let final_value = |label: &str, value: RowValue| {
        let (index, column) = labelled(label);
        let mut copy = copy_body(&final_body);
        copy.columns[index] = RowColumn::Value(value_column_with(&column, value));
        let mut all = bodies.clone();
        all[last] = Unit::Row(Arc::new(copy));
        Some(with_units(query, all))
    };
    for mutation in ROW_MUTATIONS {
        let base = || artifact_with(artifact, None, None);
        let changed: EmissionArtifactBase = match *mutation {
            "operator" => {
                let value =
                    operation_with(&labelled("both").1.value, Some("comparison"), None, None);
                artifact_with(artifact, None, final_value("both", value))
            }
            "operand_order" => {
                let RowValue::SQLOperation(operation) = &labelled("positive").1.value else {
                    panic!("not an operation")
                };
                let reversed = operation.operands.iter().rev().cloned().collect();
                let value =
                    operation_with(&labelled("positive").1.value, None, Some(reversed), None);
                artifact_with(artifact, None, final_value("positive", value))
            }
            "stage_binding" => {
                // A superficially consistent rebinding: same name, same type, other port.
                let RowValue::SQLStageReference(reference) = &labelled("record_id").1.value else {
                    panic!("not a stage reference")
                };
                let other = (row(&bodies[last - 1]).columns.iter())
                    .find_map(|column| {
                        let export = match column {
                            RowColumn::Carry(c) => &c.export,
                            RowColumn::Value(c) => &c.export,
                            _ => return None,
                        };
                        let port = PlanRef::from(export.r#ref().clone());
                        (port != reference.port
                            && column.column().realization().tag == reference.realization.tag)
                            .then_some(port)
                    })
                    .expect("another port of the same type");
                let moved = RowValue::SQLStageReference(Arc::new(SQLStageReference {
                    original: reference.original.clone(),
                    port: other,
                    column: reference.column.clone(),
                    realization: reference.realization.clone(),
                    scope: reference.scope.clone(),
                }));
                artifact_with(artifact, None, final_value("record_id", moved))
            }
            "carry_column" => {
                let body = row(&bodies[1]);
                let carried = (body.columns.iter())
                    .take_while(|column| matches!(column, RowColumn::Carry(_)))
                    .count();
                assert!(carried >= 2);
                let mut copy = copy_body(&body);
                copy.columns.swap(0, 1);
                let mut all = bodies.clone();
                all[1] = Unit::Row(Arc::new(copy));
                artifact_with(artifact, None, Some(with_units(query, all)))
            }
            "predicate_root" => {
                let at = (bodies.iter())
                    .position(|unit| matches!(unit, Unit::Row(body) if body.predicate.is_some()))
                    .expect("a body with a predicate");
                let mut all = bodies.clone();
                all[at] = Unit::Row(Arc::new(graft!(*row(&bodies[at]), predicate = None)));
                artifact_with(artifact, None, Some(with_units(query, all)))
            }
            "generated_requirement" => {
                let mut changed = base();
                changed.generated_requirements.remove(0);
                changed
            }
            "original_requirement" => {
                let mut changed = base();
                changed.original_requirements.remove(0);
                changed
            }
            "both_requirements" => {
                let mut changed = base();
                changed.original_requirements.clear();
                changed.generated_requirements.clear();
                changed
            }
            "parameter" => continue,
            _ => {
                // `twice = doubled`: a stage reference to the let's column.
                let RowValue::SQLStageReference(reference) = &labelled("twice").1.value else {
                    panic!("not a stage reference")
                };
                let text = |value: &str| Value::Str(PyStr::from(value));
                let domain = Dict::from([
                    ("kind".to_owned(), text("int_range")),
                    ("min".to_owned(), text("0")),
                    ("max".to_owned(), text("1")),
                ]);
                let realization = Arc::new(graft!(*reference.realization, domain = domain));
                let widened = RowValue::SQLStageReference(Arc::new(SQLStageReference {
                    original: reference.original.clone(),
                    port: reference.port.clone(),
                    column: reference.column.clone(),
                    realization,
                    scope: reference.scope.clone(),
                }));
                artifact_with(artifact, None, final_value("twice", widened))
            }
        };
        let changed: Arc<dyn EmissionArtifact> = Arc::new(changed);
        let verification = verify_project_sql_emission(&changed, &artifact.request);
        assert!(!verification.issues.is_empty(), "{mutation}: verified");
        let outcome = EmissionOutcome {
            status: case.outcome.status.clone(),
            diagnostics: case.outcome.diagnostics.clone(),
            artifact: Some(changed),
            blockers: case.outcome.blockers.clone(),
            cli_errors: case.outcome.cli_errors.clone(),
            family: case.outcome.family.clone(),
        };
        let bytes = serialize_project_sql_emission(&Arc::new(outcome)).expect("serialized");
        let text = std::str::from_utf8(&bytes).expect("UTF-8");
        let public = loads(&PyStr::from(text), &mut Hooks::default()).expect("JSON");
        let (status, blockers) = status_and_blockers(&public);
        assert_eq!(status, "BLOCKED", "{mutation}");
        assert_eq!(blockers[0].0, "PIE-B1008", "{mutation}");
    }
}

mod cell_laws;
