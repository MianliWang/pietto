//! `tests/test_sql_grouped.py`: a guarded MySQL SUM column forged in the emission graph, and
//! MySQL cells forced past their laws or refused by a later check (Python `monkeypatch` on the
//! builder, the `forge-hooks` end-to-end form). The rows whose deepest reader is compiled replay
//! or the live template are in pietto-compiled's and pietto-exec's `forge_l5fp_qbir1` binaries;
//! each test's pure-boundary and `probe.decode_public` halves (test-side readers) retire with
//! their helpers (L3-RULINGS 09:18Z harness-helper class).

use std::cell::RefCell;
use std::sync::Arc;

use pietto_ast::ast_nodes::Ast;
use pietto_emit::_project::forge_hooks::patch;
use pietto_emit::_project::project_sql_emission::EmissionArtifact;
use pietto_emit::_project::project_sql_emission_aggregation::{
    AggregateStage, AggregateValueColumn,
};
use pietto_emit::_project::project_sql_emission_ast::{
    RowBody, RowColumn, Unit, emission_blockers,
};
use pietto_emit::_project::project_sql_emission_contract::{Blocker, PreparedEmission};
use pietto_emit::_project::project_sql_emission_rendering::render_row_sql;
use pietto_emit::_project::project_sql_emission_results::RowResultUse;
use pietto_emit::_project::project_sql_emission_rows::Cell;
use pietto_emit::_project::project_sql_emission_verification::{
    verify_project_sql_emission, verify_row_bytes,
};
use pietto_emit::ports::GuardPort;
use pietto_emit::py::SQLRowQueryOrCompiledSQLQuery;
use pietto_emit::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery as Query;
use pyvalue::json::Value;

use crate::forge::{
    Case, artifact_over, build_case, cases, copy_body, copy_result, document, field, text, units,
    with_units,
};
use crate::forge_l5fp_qbir1::FIXTURE;

const FILE: &str = "test_sql_grouped";

type Blockers =
    fn(&Ast, &Arc<PreparedEmission>, Option<&dyn Fn(&PreparedEmission)>) -> Vec<Arc<Blocker>>;
type RowQueryCheck = fn(&Ast, &Arc<PreparedEmission>, &Query, Option<&dyn GuardPort>) -> bool;

/// The live verifier's issues over a built case's artifact.
fn live_issues(case: &Case) -> Vec<String> {
    let artifact: Arc<dyn EmissionArtifact> = case.outcome.artifact.clone().expect("an artifact");
    verify_project_sql_emission(&artifact, &case.artifact().request).issues
}

fn int(value: &Value) -> Option<i64> {
    match value {
        Value::Null => None,
        Value::Int(value) => Some(value.decimal_unlimited().parse().expect("an int")),
        other => panic!("not an int: {other:?}"),
    }
}

/// One public blocker: (code, detail, suggestion, line, column).
type Refusal = (String, String, String, Option<i64>, Option<i64>);

/// `_pietto_sql_float_cells.refusals(outcome, body)`: the published blockers with each line
/// counted in `body` (`offset` lines of probe header precede it).
fn refusals(case: &Case, offset: i64) -> Vec<Refusal> {
    let Value::Array(blockers) = field(&document(case), "blockers").clone() else {
        panic!("blockers")
    };
    (blockers.iter())
        .map(|blocker| {
            let (line, column) = match field(blocker, "location") {
                Value::Null => (None, None),
                location => (
                    int(field(location, "line")).map(|line| line - offset),
                    int(field(location, "column")),
                ),
            };
            (
                text(field(blocker, "code")),
                text(field(field(blocker, "subject"), "detail")),
                text(field(blocker, "suggestion")),
                line,
                column,
            )
        })
        .collect()
}

fn refusal(row: (&str, &str, &str, Option<i64>, Option<i64>)) -> Refusal {
    (row.0.into(), row.1.into(), row.2.into(), row.3, row.4)
}

/// `_s03_blockers(outcome)` / `_numeric_blockers(outcome)` over located blockers.
fn located(case: &Case) -> Vec<(String, String, i64, i64)> {
    (refusals(case, 0).into_iter())
        .map(|(code, detail, _, line, column)| {
            (
                code,
                detail,
                line.expect("a line"),
                column.expect("a column"),
            )
        })
        .collect()
}

/// `object.__setattr__(column, name, value)` on the S02 column, as a copy of the column and its
/// body inside the same query (the graph is immutable `Arc`s).
fn with_column(query: &Query, edit: impl Fn(&mut AggregateValueColumn)) -> Query {
    let mut rebuilt: Vec<(Arc<RowBody>, Arc<RowBody>)> = Vec::new();
    let bodies: Vec<Unit> = (units(query).into_iter())
        .map(|unit| {
            let Unit::Row(body) = &unit else { return unit };
            if !(body.columns.iter()).any(|c| matches!(c, RowColumn::AggregateValue(_))) {
                return unit;
            }
            let mut copy = copy_body(body);
            for column in &mut copy.columns {
                let RowColumn::AggregateValue(old) = column else {
                    continue;
                };
                let mut new = AggregateValueColumn {
                    ordinal: old.ordinal,
                    export: old.export.clone(),
                    aggregate: old.aggregate.clone(),
                    function: old.function.clone(),
                    spelling: old.spelling.clone(),
                    distinct: old.distinct,
                    argument_cast: old.argument_cast.clone(),
                    argument: old.argument.clone(),
                    symbol: old.symbol.clone(),
                    label: old.label.clone(),
                    column: old.column.clone(),
                    delimiter: old.delimiter.clone(),
                    order_by: old.order_by.clone(),
                    result_cast: old.result_cast.clone(),
                    extra_arguments: old.extra_arguments.clone(),
                    repeats: old.repeats.clone(),
                };
                edit(&mut new);
                let (old, new) = (old.clone(), Arc::new(new));
                *column = RowColumn::AggregateValue(new.clone());
                // The stage lists the same column object (Python's edit reaches both).
                let stage = copy.aggregation.as_ref().expect("an aggregate stage");
                copy.aggregation = Some(Arc::new(AggregateStage {
                    aggregation: stage.aggregation.clone(),
                    keys: stage.keys.clone(),
                    values: (stage.values.iter())
                        .map(|v| {
                            if Arc::ptr_eq(v, &old) {
                                new.clone()
                            } else {
                                v.clone()
                            }
                        })
                        .collect(),
                    mode: stage.mode.clone(),
                    empty_input: stage.empty_input.clone(),
                }));
            }
            let copy = Arc::new(copy);
            rebuilt.push((body.clone(), copy.clone()));
            Unit::Row(copy)
        })
        .collect();
    // A result body scanning the stage body scans the copy (one object in Python).
    let bodies = (bodies.into_iter())
        .map(|unit| {
            let Unit::Result(result) = &unit else {
                return unit;
            };
            let Some((_, new)) =
                (rebuilt.iter()).find(|(old, _)| Arc::ptr_eq(old, &result.scan.body))
            else {
                return unit;
            };
            let mut copy = copy_result(result);
            copy.scan = Arc::new(RowResultUse {
                body: new.clone(),
                boundary: result.scan.boundary.clone(),
                symbol: result.scan.symbol.clone(),
            });
            Unit::Result(Arc::new(copy))
        })
        .collect();
    with_units(query, bodies)
}

/// One in-place edit of the S02 column.
type Edit = fn(&mut AggregateValueColumn);

/// tests/test_sql_grouped.py::test_a_forged_guarded_mysql_sum_column_is_refused
#[test]
fn test_a_forged_guarded_mysql_sum_column_is_refused() {
    let all = cases(
        FIXTURE,
        FILE,
        "test_a_forged_guarded_mysql_sum_column_is_refused",
    );
    let case = build_case(&all[0].1[0]);
    let artifact = case.artifact();
    let query = case.query();
    let Query::SQLRowQuery(_) = query else {
        panic!("not an SQLRowQuery")
    };
    let found: Vec<_> = (units(query).iter())
        .filter_map(|unit| match unit {
            Unit::Row(body) => Some(body.columns.clone()),
            _ => None,
        })
        .flatten()
        .filter(|column| matches!(column, RowColumn::AggregateValue(_)))
        .collect();
    assert_eq!(found.len(), 1, "one S02 column");
    let render = |query: &Query| {
        let Query::SQLRowQuery(row) = query else {
            panic!("row query")
        };
        render_row_sql(
            &case.ast,
            &SQLRowQueryOrCompiledSQLQuery::SQLRowQuery(row.clone()),
        )
    };
    // The unchanged copy renders and verifies: each refusal below is its forgery's own. Its
    // rendering is the artifact's bytes over the copy (`rendered.ast is query` in Python).
    let unchanged = with_column(query, |_| {});
    assert_eq!(
        render(&unchanged).expect("rendered").sql,
        artifact.rendered.sql
    );
    assert_eq!(
        verify_row_bytes(
            &case.ast,
            &unchanged,
            &artifact_over(artifact, &unchanged).rendered
        ),
        Ok(true)
    );
    let forgeries: [(&str, Edit); 3] = [
        ("distinct", |c| c.distinct = true),
        ("argument_cast", |c| c.argument_cast = Some("SIGNED".into())),
        ("result_cast", |c| c.result_cast = Some("SIGNED".into())),
    ];
    for (name, forge) in forgeries {
        let forged = with_column(query, forge);
        let Err(error) = render(&forged) else {
            panic!("{name}: rendered")
        };
        assert_eq!(
            (error.class, error.message.as_str()),
            ("ValueError", "unrenderable MySQL sum"),
            "{name}"
        );
        assert_eq!(
            verify_row_bytes(
                &case.ast,
                &forged,
                &artifact_over(artifact, &forged).rendered
            ),
            Ok(false),
            "{name}"
        );
    }
    assert_eq!(
        verify_row_bytes(&case.ast, query, &artifact.rendered),
        Ok(true)
    );
}

/// tests/test_sql_grouped.py::test_mysql_sum_cells_are_derived_once_per_aggregation
///
/// Retired half: the `rows.mysql_sum_query` call counts are a Python performance law
/// (D-l5fx-pcore-2 (a)). Public half: the one-sum and forty-sum worlds both emit VERIFIED.
#[test]
fn test_mysql_sum_cells_are_derived_once_per_aggregation() {
    let all = cases(
        FIXTURE,
        FILE,
        "test_mysql_sum_cells_are_derived_once_per_aggregation",
    );
    let calls = &all[0].1;
    assert_eq!(calls.len(), 2);
    for (count, record) in [1, 40].into_iter().zip(calls) {
        let sums = (record.files.values()).map(|body| body.matches(" = sum(a)\n").count());
        assert_eq!(sums.sum::<usize>(), count);
        let case = build_case(record);
        assert_eq!(
            case.outcome.status, "VERIFIED",
            "{count}: {:?}",
            case.outcome.blockers
        );
    }
}

/// tests/test_sql_grouped.py::test_a_refused_s03_statement_reports_main_blockers_from_a_later_check
#[test]
fn test_a_refused_s03_statement_reports_main_blockers_from_a_later_check() {
    let all = cases(
        FIXTURE,
        FILE,
        "test_a_refused_s03_statement_reports_main_blockers_from_a_later_check",
    );
    let _late = patch::<RowQueryCheck>("emission.verify_row_query", |_, _, _, _| false);
    let case = build_case(&all[0].1[0]);
    assert_eq!(
        located(&case),
        [(
            "PIE-B1004".to_owned(),
            "sum_range_proof_missing".to_owned(),
            22,
            9
        )]
    );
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
    let found = emission_blockers(ast, request, guarded);
    SEEN.with(|seen| seen.borrow_mut().push(found.clone()));
    found
}

/// `_pietto_sql_float_cells._RELEASE` and `KEY_FORM_REFUSAL["group.h"]`, and the probe header's
/// line count before group.h's body (`stage2/prep/l5fp-qbir1/grouped_tables.py`).
const RELEASE: (&str, &str, &str, Option<i64>, Option<i64>) = (
    "PIE-B1003",
    "target_release_mismatch",
    "the reviewed mysql release is \"8.4.12\"",
    None,
    None,
);
const MAIN: (&str, &str, &str, Option<i64>, Option<i64>) = (
    "PIE-B1003",
    "group_key_type_not_admitted",
    "Use a reviewed direct projection or grouping/order/set form with matching carriers, or keep \
     this declaration in check/plan; do not widen equality or coerce operands to force emission.",
    Some(4),
    Some(9),
);
const OFFSET: i64 = 65;

/// tests/test_sql_grouped.py::test_a_refused_mysql_float_group_key_cell_reports_main_blockers
#[test]
fn test_a_refused_mysql_float_group_key_cell_reports_main_blockers() {
    let all = cases(
        FIXTURE,
        FILE,
        "test_a_refused_mysql_float_group_key_cell_reports_main_blockers",
    );
    let calls = &all[0].1;
    assert_eq!(calls.len(), 2);
    assert!(calls[0].contract.contains(r#""release":"8.4.11""#));
    let _spy = patch::<Blockers>("emission.emission_blockers", seen_blockers);
    let release = build_case(&calls[0]);
    let first: Vec<(String, String)> = SEEN.with(|seen| {
        (seen.borrow()[0].iter())
            .map(|b| (b.code.clone(), b.detail.clone()))
            .collect()
    });
    assert_eq!(
        first,
        [
            (RELEASE.0.to_owned(), RELEASE.1.to_owned()),
            (MAIN.0.to_owned(), MAIN.1.to_owned())
        ]
    );
    assert_eq!(
        refusals(&release, OFFSET),
        [refusal(RELEASE), refusal(MAIN)]
    );
    let _late = patch::<RowQueryCheck>("emission.verify_row_query", |_, _, _, _| false);
    assert_eq!(refusals(&build_case(&calls[1]), OFFSET), [refusal(MAIN)]);
}

/// tests/test_sql_grouped.py::test_a_mysql_float_group_key_forged_past_its_cell_is_refused
///
/// `forged_key_artifact`: built while `rows.mysql_float_key_cell` answers `("group", ("H",))`;
/// the live verifier, unpatched, refuses it from its plan.
#[test]
fn test_a_mysql_float_group_key_forged_past_its_cell_is_refused() {
    let all = cases(
        FIXTURE,
        FILE,
        "test_a_mysql_float_group_key_forged_past_its_cell_is_refused",
    );
    assert_eq!(all.len(), 8);
    for (id, calls) in all {
        let case = {
            let _cell = patch::<fn(&Ast, &PreparedEmission) -> Option<Cell>>(
                "rows.mysql_float_key_cell",
                |_, _| {
                    Some(Cell::Tuple(vec![
                        Cell::s("group"),
                        Cell::Tuple(vec![Cell::s("H")]),
                    ]))
                },
            );
            build_case(&calls[0])
        };
        assert_eq!(case.outcome.status, "VERIFIED", "{id}");
        assert_eq!(live_issues(&case), ["plan_ast_correspondence"], "{id}");
    }
}
