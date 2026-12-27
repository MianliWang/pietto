use pietto_emit::_project::project_sql_emission_results::LimitValue;
use std::sync::Arc;

use pietto_emit::_project::project_sql_emission_ast::{RowColumn, Unit};
use pietto_emit::_project::project_sql_emission_rows::PlanRef;
use pietto_emit::_project::project_sql_emission_verification::{
    _verify_base_structure, verify_row_query,
};

use crate::forge::{
    artifact_with, assert_bytes_refused, build_case, cases, emission_issues, param, with_final,
    with_units,
};
use crate::{forge_l5fx_emit::FIXTURE, graft};

const STEM: &str = "test_sql_result_bounds";

/// `col(target, alias, name)`.
fn col(q: &str, alias: &str, name: &str) -> String {
    format!("{q}{alias}{q}.{q}{name}{q}")
}

/// tests/test_sql_result_bounds.py::test_rendered_byte_corruptions_are_rejected
#[test]
fn test_rendered_byte_corruptions_are_rejected() {
    let groups = cases(
        FIXTURE,
        "test_sql_result_bounds",
        "test_rendered_byte_corruptions_are_rejected",
    );
    assert_eq!(groups.len(), 10);
    for (id, calls) in groups {
        let case = build_case(&calls[0]);
        let sql = String::from_utf8(case.artifact().rendered.sql.clone()).expect("UTF-8");
        let q = if param(&id, &["postgres", "mysql"]) == "postgres" {
            "\""
        } else {
            "`"
        };
        let key = col(q, "t0", "c0");
        let corrupted = match param(
            &id,
            &[
                "distinct_dropped_from_bytes",
                "direction_swapped_in_bytes",
                "limit_value_changed_in_bytes",
                "key_rendered_as_ordinal",
                "order_by_moved_into_cte",
            ],
        ) {
            "distinct_dropped_from_bytes" => sql.replacen("DISTINCT ", "", 1),
            "direction_swapped_in_bytes" => sql.replacen(" DESC LIMIT", " ASC  LIMIT", 1),
            "limit_value_changed_in_bytes" => sql.replacen(" LIMIT 2", " LIMIT 1", 1),
            "key_rendered_as_ordinal" => {
                sql.replace(&format!("ORDER BY {key} DESC"), "ORDER BY 1 DESC")
            }
            _ => sql
                .replace(&format!(" ORDER BY {key} DESC LIMIT 2"), "")
                .replace(
                    &format!("AS {q}c0{q} FROM"),
                    &format!("AS {q}c0{q} ORDER BY {q}s0{q}.{q}order.id{q} DESC FROM"),
                ),
        };
        assert_bytes_refused(&case, &corrupted, &id);
    }
}

/// tests/test_sql_result_bounds.py::test_grouped_order_helper_drift_is_rejected_independently
#[test]
fn test_grouped_order_helper_drift_is_rejected_independently() {
    let function = "test_grouped_order_helper_drift_is_rejected_independently";
    for (id, calls) in cases(FIXTURE, STEM, function) {
        let mutation = param(&id, &["None", "helper_reads_the_key", "total_is_helper"]);
        let case = build_case(&calls[0]);
        let artifact = case.artifact();
        let [Unit::Row(aggregate), Unit::Row(stage), Unit::Result(result)] = &case.units()[..]
        else {
            panic!("{id}: aggregate, stage and result bodies")
        };
        let mut columns = stage.columns.clone();
        let helper_ref = match &columns[2] {
            RowColumn::Carry(helper) => helper.export.r#ref().clone(),
            RowColumn::AggregateProjection(helper) => helper.export.r#ref.clone(),
            _ => panic!("{id}: helper"),
        };
        match mutation {
            "helper_reads_the_key" => {
                columns[2] = match (&columns[0], &columns[2]) {
                    (RowColumn::Carry(key), RowColumn::Carry(helper)) => {
                        RowColumn::Carry(Arc::new(graft!(
                            helper,
                            input_port = key.input_port.clone(),
                            read = key.read.clone()
                        )))
                    }
                    (
                        RowColumn::AggregateProjection(key),
                        RowColumn::AggregateProjection(helper),
                    ) => RowColumn::AggregateProjection(Arc::new(graft!(
                        helper,
                        input_port = key.input_port.clone(),
                        read = key.read.clone()
                    ))),
                    // Python assigns the one port object: the stage key's plan port.
                    (RowColumn::AggregateProjection(key), RowColumn::Carry(helper)) => {
                        RowColumn::Carry(Arc::new(graft!(
                            helper,
                            input_port = PlanRef::Project(key.input_port.clone()),
                            read = key.read.clone()
                        )))
                    }
                    (RowColumn::Carry(key), RowColumn::AggregateProjection(helper)) => {
                        let PlanRef::Project(port) = &key.input_port else {
                            panic!("{id}: a compiled port")
                        };
                        RowColumn::AggregateProjection(Arc::new(graft!(
                            helper,
                            input_port = port.clone(),
                            read = key.read.clone()
                        )))
                    }
                    other => panic!("{id}: key and helper {other:?}"),
                }
            }
            "total_is_helper" => {
                let terminal = PlanRef::Project(helper_ref);
                columns[1] = match &columns[1] {
                    RowColumn::Carry(total) => RowColumn::Carry(Arc::new(graft!(
                        total,
                        column = Arc::new(graft!(total.column, terminal = terminal))
                    ))),
                    RowColumn::Value(total) => RowColumn::Value(Arc::new(graft!(
                        total,
                        column = Arc::new(graft!(total.column, terminal = terminal))
                    ))),
                    RowColumn::AggregateProjection(total) => {
                        RowColumn::AggregateProjection(Arc::new(graft!(
                            total,
                            column = Arc::new(graft!(total.column, terminal = terminal))
                        )))
                    }
                    _ => panic!("{id}: total"),
                };
            }
            _ => {}
        }
        let stage = Arc::new(graft!(stage, columns = columns));
        let scan = Arc::new(graft!(result.scan, body = stage.clone()));
        let result = Arc::new(graft!(result, scan = scan));
        let ast = with_units(
            case.query(),
            vec![
                Unit::Row(aggregate.clone()),
                Unit::Row(stage),
                Unit::Result(result),
            ],
        );
        // The unchanged rebuild is the control: only the drift itself is refused.
        assert_eq!(
            verify_row_query(&case.ast, &artifact.request, &ast, None),
            mutation == "None",
            "{id}"
        );
        if mutation != "None" {
            let issues = emission_issues(&artifact_with(artifact, None, Some(ast)));
            assert!(
                issues.contains(&"plan_ast_correspondence"),
                "{id}: {issues:?}"
            );
        }
    }
}

/// tests/test_sql_result_bounds.py::test_plan_ast_corruptions_are_rejected_independently
///
/// type-enforced, the two plan forgeries Python makes in place on `request.plan` (L3-RULINGS
/// 2026-12-07T09:18Z Class I: the plan records sit behind `Arc` with no Cell/RefCell/Mutex/atomic
/// field), each also a value the Rust field cannot hold: `hidden_requirement_as_value` puts a
/// one-attribute `SimpleNamespace(item=...)` into `hidden_order_requirements`
/// (`Vec<Arc<ProjectSQLHiddenOrderRequirement>>`), and `forged_reason` sets
/// `equivalence.reason` to the string `"float_equivalence_deferred"`, which is no member of
/// `ProjectRowEquivalenceReason` (`Option<ProjectRowEquivalenceReason>`).
#[test]
fn test_plan_ast_corruptions_are_rejected_independently() {
    let function = "test_plan_ast_corruptions_are_rejected_independently";
    for (id, calls) in cases(FIXTURE, STEM, function) {
        let mutation = param(
            &id,
            &[
                "distinct_removed",
                "distinct_added",
                "order_removed",
                "order_item_omitted",
                "order_items_reordered",
                "direction_flipped",
                "null_posture_spelled",
                "port_rebound",
                "hidden_requirement_as_value",
                "limit_removed",
                "limit_changed",
                "limit_zero_deleted",
                "visible_field_omitted",
                "quotient_reordered",
                "forged_reason",
            ],
        );
        if matches!(mutation, "hidden_requirement_as_value" | "forged_reason") {
            continue;
        }
        let main = build_case(&calls[0]);
        let artifact = main.artifact();
        let Some(Unit::Result(body)) = main.units().last().cloned() else {
            panic!("{id}: the final unit is not a result body")
        };
        let order = body.order.clone().expect("order");
        let distinct = body.distinct.clone().expect("distinct");
        let limit = body.limit.clone().expect("limit");
        let items = &order.items;
        let with_items = |items: Vec<_>| Some(Arc::new(graft!(order, items = items)));
        let mut other = None;
        let changed = match mutation {
            "distinct_removed" => graft!(body, distinct = None),
            "order_removed" => graft!(body, order = None),
            "order_item_omitted" => graft!(body, order = with_items(items[..1].to_vec())),
            "order_items_reordered" => graft!(
                body,
                order = with_items(vec![
                    Arc::new(graft!(items[1], position = 0)),
                    Arc::new(graft!(items[0], position = 1)),
                ])
            ),
            "direction_flipped" => graft!(
                body,
                order = with_items(vec![
                    Arc::new(graft!(items[0], direction = "asc".into())),
                    items[1].clone(),
                ])
            ),
            "null_posture_spelled" => graft!(
                body,
                order = with_items(vec![
                    items[0].clone(),
                    Arc::new(graft!(
                        items[1],
                        nulls = pietto_ast::ast_nodes::NullOrder::First
                    )),
                ])
            ),
            "port_rebound" => graft!(
                body,
                order = with_items(vec![
                    Arc::new(graft!(
                        items[0],
                        port = items[1].port.clone(),
                        read = items[1].read.clone()
                    )),
                    items[1].clone(),
                ])
            ),
            "limit_removed" => graft!(body, limit = None),
            "limit_changed" => graft!(
                body,
                limit = Some(Arc::new(graft!(limit, value = LimitValue::Static(3))))
            ),
            "visible_field_omitted" => graft!(
                body,
                columns = body.columns[..1].to_vec(),
                terminals = body.terminals[..1].to_vec(),
                distinct = Some(Arc::new(graft!(
                    distinct,
                    fields = distinct.fields[..1].to_vec()
                )))
            ),
            "quotient_reordered" => {
                let fields = distinct.fields.iter().rev().cloned().collect();
                graft!(
                    body,
                    distinct = Some(Arc::new(graft!(distinct, fields = fields)))
                )
            }
            _ => {
                // distinct_added and limit_zero_deleted graft onto another statement's tree.
                let case = build_case(&calls[1]);
                let Some(Unit::Result(plain)) = case.units().last().cloned() else {
                    panic!("{id}: the other final unit is not a result body")
                };
                let changed = if mutation == "distinct_added" {
                    graft!(plain, distinct = body.distinct.clone())
                } else {
                    graft!(plain, limit = None)
                };
                other = Some(case);
                changed
            }
        };
        let case = other.as_ref().unwrap_or(&main);
        let request = &case.artifact().request;
        let grafted = with_final(case.query(), Unit::Result(Arc::new(changed)));
        assert!(
            !verify_row_query(&case.ast, request, &grafted, None),
            "{id}"
        );
        let issues = _verify_base_structure(
            Some(&artifact_with(artifact, None, Some(grafted))),
            request,
            None,
        );
        assert!(
            issues.contains(&"plan_ast_correspondence"),
            "{id}: {issues:?}"
        );
    }
}
