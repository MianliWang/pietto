use std::sync::Arc;

use pietto_emit::_project::project_sql_emission_ast::{Producer, Unit, inline_body};
use pietto_emit::_project::project_sql_emission_joins::{JoinBody, JoinInput, JoinOutput};
use pietto_emit::_project::project_sql_emission_results::RowResultBody;
use pietto_emit::_project::project_sql_emission_rows::SQLCapturedReference;
use pietto_emit::_project::project_sql_emission_verification::verify_row_query;
use pietto_emit::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery as Query;
use pietto_project_core::py::BoolOrStr;

use crate::forge::{
    Case, Forge, assert_bytes_refused, assert_forge_refused, build_case, captured_refs, cases,
    copy_captured, copy_input, copy_join, copy_join_column, copy_result, forge_query, limit_with,
    order_with_first_direction, param, producer_unit, realization_with, scan_body,
};
use crate::forge_l5fx_emit::FIXTURE;

const STEM: &str = "test_sql_join_lateral";

/// `verify_row_query(artifact.request, query)` of a case's tree.
fn verified(case: &Case, query: &Query) -> bool {
    verify_row_query(&case.ast, &case.artifact().request, query, None)
}

/// The one JOIN unit whose right input is an inline let body.
fn lateral_unit(case: &Case) -> Arc<JoinBody> {
    let units: Vec<Arc<JoinBody>> = (case.units().into_iter())
        .filter_map(|unit| match unit {
            Unit::Join(join)
                if matches!(&join.inputs.1.producer, Producer::Unit(u) if inline_body(u)) =>
            {
                Some(join)
            }
            _ => None,
        })
        .collect();
    assert_eq!(units.len(), 1);
    units[0].clone()
}

fn quote(id: &str) -> &'static str {
    if param(id, &["postgres", "mysql"]) == "postgres" {
        "\""
    } else {
        "`"
    }
}

/// tests/test_sql_join_lateral.py::test_forged_lateral_bytes_fail_the_byte_verifier
#[test]
fn test_forged_lateral_bytes_fail_the_byte_verifier() {
    let groups = cases(
        FIXTURE,
        "test_sql_join_lateral",
        "test_forged_lateral_bytes_fail_the_byte_verifier",
    );
    assert_eq!(groups.len(), 4);
    for (id, calls) in groups {
        let case = build_case(&calls[0]);
        let sql = String::from_utf8(case.artifact().rendered.sql.clone()).expect("UTF-8");
        let q = quote(&id);
        let corrupted = match param(&id, &["dropped_lateral", "correlation_to_right"]) {
            "dropped_lateral" => sql.replace("CROSS JOIN LATERAL (", "CROSS JOIN ("),
            _ => sql.replace(
                &format!("= {q}m0{q}.{q}key value{q})"),
                &format!("= {q}m1{q}.{q}key value{q})"),
            ),
        };
        assert_bytes_refused(&case, &corrupted, &id);
    }
}

/// tests/test_sql_join_lateral.py::test_forged_lateral_top_k_bytes_fail_the_byte_verifier
#[test]
fn test_forged_lateral_top_k_bytes_fail_the_byte_verifier() {
    let groups = cases(
        FIXTURE,
        "test_sql_join_lateral",
        "test_forged_lateral_top_k_bytes_fail_the_byte_verifier",
    );
    assert_eq!(groups.len(), 4);
    for (id, calls) in groups {
        let case = build_case(&calls[0]);
        let sql = String::from_utf8(case.artifact().rendered.sql.clone()).expect("UTF-8");
        let corrupted = match param(&id, &["dropped_limit", "flipped_direction"]) {
            "dropped_limit" => sql.replace(" LIMIT 2) AS ", ") AS "),
            _ => sql.replace(" DESC, ", " ASC, "),
        };
        assert_bytes_refused(&case, &corrupted, &id);
    }
}

/// tests/test_sql_join_lateral.py::test_a_forged_lateral_input_fails_the_independent_verifier
#[test]
fn test_a_forged_lateral_input_fails_the_independent_verifier() {
    let function = "test_a_forged_lateral_input_fails_the_independent_verifier";
    for (id, calls) in cases(FIXTURE, STEM, function) {
        let mutation = param(
            &id,
            &[
                "right_alias",
                "other_left_column",
                "nullable_drift",
                "truncated_let",
                "named_producer",
            ],
        );
        let case = build_case(&calls[0]);
        let query = case.query();
        assert!(matches!(query, Query::SQLJoinQuery(_)), "{id}");
        let unit = lateral_unit(&case);
        let (left, right) = (unit.inputs.0.clone(), unit.inputs.1.clone());
        let mut refs = captured_refs(query);
        refs.sort_by_key(|r| r.original.r#ref().position);
        // lhs.key and r.id in the let's WHERE, then r.key in its SELECT.
        let names: Vec<&str> = refs.iter().map(|r| r.column.name.as_str()).collect();
        assert_eq!(names, ["c1", "c2", "c3"], "{id}");
        assert!(
            refs.iter().all(|r| Arc::ptr_eq(&r.scope, &left.symbol)),
            "{id}"
        );
        let (second, third) = (refs[1].clone(), refs[2].clone());
        let forge = |forged: bool| {
            let captured = |old: &Arc<SQLCapturedReference>, now: &Arc<SQLCapturedReference>| {
                Arc::ptr_eq(old, &second).then(|| {
                    let mut copy = copy_captured(now);
                    match (forged, mutation) {
                        (false, _) => {}
                        // A valid alias of the same JOIN: its own right input.
                        (true, "right_alias") => copy.scope = right.symbol.clone(),
                        (true, "other_left_column") => copy.column = third.column.clone(),
                        (true, _) => copy.realization = realization_with(&now.realization, false),
                    }
                    Arc::new(copy)
                })
            };
            let input = |old: &Arc<JoinInput>, now: &Arc<JoinInput>| {
                Arc::ptr_eq(old, &right).then(|| {
                    let mut copy = copy_input(now);
                    match (forged, mutation) {
                        (false, _) => {}
                        (true, "truncated_let") => {
                            copy.producer = scan_body(producer_unit(&right.producer))
                        }
                        // The capture-free left producer of the same statement.
                        (true, _) => copy.producer = left.producer.clone(),
                    }
                    Arc::new(copy)
                })
            };
            let hooks = if matches!(mutation, "truncated_let" | "named_producer") {
                Forge {
                    input: Some(&input),
                    ..Forge::default()
                }
            } else {
                Forge {
                    captured: Some(&captured),
                    ..Forge::default()
                }
            };
            forge_query(query, hooks)
        };
        assert_forge_refused(query, &forge, &|q| verified(&case, q), &id);
    }
}

/// tests/test_sql_join_lateral.py::test_a_forged_left_lateral_output_fails_the_independent_verifier
#[test]
fn test_a_forged_left_lateral_output_fails_the_independent_verifier() {
    let function = "test_a_forged_left_lateral_output_fails_the_independent_verifier";
    for (id, calls) in cases(FIXTURE, STEM, function) {
        let case = build_case(&calls[0]);
        let query = case.query();
        assert!(matches!(query, Query::SQLJoinQuery(_)), "{id}");
        let joins: Vec<Arc<JoinBody>> = (case.units().into_iter())
            .filter_map(|unit| match unit {
                Unit::Join(join) => Some(join),
                _ => None,
            })
            .collect();
        assert_eq!(joins.len(), 1, "{id}");
        let JoinOutput::Column(column) = &joins[0].columns[2] else {
            panic!("{id}: not a carried column")
        };
        let realization = column.column.realization.clone().expect("realization");
        assert_eq!(realization.nullable, BoolOrStr::Bool(true), "{id}");
        // The let's NOT NULL id claimed non-null after the LEFT JOIN.
        let forge = |forged: bool| {
            let join = |old: &Arc<JoinBody>, now: &Arc<JoinBody>| {
                Arc::ptr_eq(old, &joins[0]).then(|| {
                    let mut copy = copy_join(now);
                    let mut output = copy_join_column(column);
                    if forged {
                        let mut stage = (*column.column).clone();
                        stage.realization = Some(realization_with(&realization, false));
                        output.column = Arc::new(stage);
                    }
                    copy.columns[2] = JoinOutput::Column(Arc::new(output));
                    Arc::new(copy)
                })
            };
            forge_query(
                query,
                Forge {
                    join: Some(&join),
                    ..Forge::default()
                },
            )
        };
        assert_forge_refused(query, &forge, &|q| verified(&case, q), &id);
    }
}

/// tests/test_sql_join_lateral.py::test_a_forged_lateral_top_k_fails_the_independent_verifier
#[test]
fn test_a_forged_lateral_top_k_fails_the_independent_verifier() {
    let function = "test_a_forged_lateral_top_k_fails_the_independent_verifier";
    for (id, calls) in cases(FIXTURE, STEM, function) {
        let mutation = param(
            &id,
            &[
                "limit_value",
                "order_direction",
                "named_result",
                "dropped_result",
            ],
        );
        let case = build_case(&calls[0]);
        let query = case.query();
        assert!(matches!(query, Query::SQLJoinQuery(_)), "{id}");
        let unit = lateral_unit(&case);
        let right = unit.inputs.1.clone();
        let Unit::Result(result) = producer_unit(&right.producer).clone() else {
            panic!("{id}: the right input is not a result body")
        };
        assert!(result.limit.is_some() && result.order.is_some(), "{id}");
        let units = case.units();
        let forge = |forged: bool| {
            let forge_result = |old: &Arc<RowResultBody>, now: &Arc<RowResultBody>| {
                Arc::ptr_eq(old, &result).then(|| {
                    let mut copy = copy_result(now);
                    match (forged, mutation) {
                        (false, _) => {}
                        (true, "limit_value") => {
                            copy.limit = Some(limit_with(now.limit.as_ref().expect("limit"), 3))
                        }
                        (true, "order_direction") => {
                            copy.order = Some(order_with_first_direction(
                                now.order.as_ref().expect("order"),
                                "ASC",
                            ))
                        }
                        // The name an ordinary result body of the same position would take.
                        (true, _) => copy.symbol = units[0].symbol().cloned(),
                    }
                    Arc::new(copy)
                })
            };
            let input = |old: &Arc<JoinInput>, now: &Arc<JoinInput>| {
                Arc::ptr_eq(old, &right).then(|| {
                    let mut copy = copy_input(now);
                    if forged {
                        // ORDER BY and LIMIT dropped: the JOIN reads the let's projection.
                        copy.producer = Producer::Unit(Unit::Row(result.scan.body.clone()));
                    }
                    Arc::new(copy)
                })
            };
            let hooks = if mutation == "dropped_result" {
                Forge {
                    input: Some(&input),
                    ..Forge::default()
                }
            } else {
                Forge {
                    result: Some(&forge_result),
                    ..Forge::default()
                }
            };
            forge_query(query, hooks)
        };
        assert_forge_refused(query, &forge, &|q| verified(&case, q), &id);
    }
}
