//! `tests/test_sql_project_scalar_expressions.py`: the MySQL scalar cells and the work
//! bound of nested calls.

use pyvalue::json::Value;

use crate::forge::{Case, build_case, cases, document, field, param, text};
use crate::forge_l5fp_emit2::FIXTURE;

const FILE: &str = "test_sql_project_scalar_expressions";

/// The public blockers' details.
fn details(case: &Case) -> Vec<String> {
    let public = document(case);
    let Value::Array(blockers) = field(&public, "blockers") else {
        panic!("blockers")
    };
    (blockers.iter())
        .map(|b| text(field(field(b, "subject"), "detail")))
        .collect()
}

/// The programs of tests/test_sql_project_scalar_expressions.py::
/// test_mysql_project_nested_lpad_is_refused_in_linear_work: MySQL refused every depth, and now
/// emits each until its derived tables pass the statement's nesting limit.
#[test]
fn mysql_project_nested_lpad_emits_up_to_the_nesting_limit() {
    // In a debug build this direct entry needs more than 4 MiB for the
    // deepest case. The CLI and Python entry points use the command stack.
    std::thread::Builder::new()
        .stack_size(16 << 20)
        .spawn(check_nested_lpad)
        .expect("start the nesting test")
        .join()
        .expect("check nested LPAD at every depth");
}

fn check_nested_lpad() {
    let all = cases(
        FIXTURE,
        FILE,
        "test_mysql_project_nested_lpad_is_refused_in_linear_work",
    );
    assert_eq!(all.len(), 5, "depths 4, 8, 16, 32, 64");
    for (id, calls) in all {
        let case = build_case(&calls[0]);
        if id.contains("64") {
            let nesting = "select_nesting_limit_exceeded";
            assert_eq!(details(&case), [nesting], "{id}");
        } else {
            assert_eq!(text(field(&document(&case), "status")), "VERIFIED", "{id}");
        }
    }
}

/// tests/test_sql_project_scalar_expressions.py::test_q1_scalar_ast_and_bytes_tampering_are_rejected
#[test]
fn test_q1_scalar_ast_and_bytes_tampering_are_rejected() {
    use std::sync::Arc;

    use pietto_emit::_project::project_sql_emission_ast::{RowColumn, Unit};
    use pietto_emit::_project::project_sql_emission_rows::{RowOriginal, RowValue, SQLOperation};
    use pietto_ir::ir::model::SymbolId;
    use pietto_plan::_project::project_sql_plan_expressions::{
        ProjectSQLExpression as PlanExpr, ProjectSQLScalarCall,
    };

    use crate::forge::{
        artifact_with, copy_body, emission_issues, rendered_with, units, value_column_with,
        with_units,
    };

    let all = cases(
        FIXTURE,
        FILE,
        "test_q1_scalar_ast_and_bytes_tampering_are_rejected",
    );
    assert_eq!(all.len(), 9, "three target/callee pairs by three mutations");
    for (id, calls) in all {
        let target = param(&id, &["postgres", "mysql"]);
        let callee = param(&id, &["lower", "concat"]);
        let mutation = param(&id, &["operands", "callee", "rendered_sql"]);
        let case = build_case(&calls[0]);
        let artifact = case.artifact();
        let bodies = units(case.query());
        // The first value column whose value is a scalar call of `callee`.
        let (at, index, column, operation, call) = (bodies.iter().enumerate())
            .find_map(|(at, unit)| {
                let Unit::Row(body) = unit else { return None };
                (body.columns.iter().enumerate()).find_map(|(index, column)| {
                    let RowColumn::Value(column) = column else {
                        return None;
                    };
                    let RowValue::SQLOperation(operation) = &column.value else {
                        return None;
                    };
                    let RowOriginal::Project(PlanExpr::ProjectSQLScalarCall(call)) =
                        &operation.original
                    else {
                        return None;
                    };
                    (operation.kind == "scalar_call" && call.callee_symbol.name == callee)
                        .then(|| (at, index, column.clone(), operation.clone(), call.clone()))
                })
            })
            .unwrap_or_else(|| panic!("{id}: no {callee} call"));
        let replaced = |value: SQLOperation| {
            let Unit::Row(body) = &bodies[at] else {
                unreachable!()
            };
            let mut copy = copy_body(body);
            let value = RowValue::SQLOperation(Arc::new(value));
            copy.columns[index] = RowColumn::Value(value_column_with(&column, value));
            let mut all = bodies.clone();
            all[at] = Unit::Row(Arc::new(copy));
            artifact_with(artifact, None, Some(with_units(case.query(), all)))
        };
        let changed = match mutation {
            "operands" => replaced(SQLOperation {
                original: operation.original.clone(),
                kind: operation.kind.clone(),
                operands: Vec::new(),
                repeats: Vec::new(),
                realization: operation.realization.clone(),
            }),
            "callee" => {
                let renamed = ProjectSQLScalarCall {
                    r#ref: call.r#ref.clone(),
                    site: call.site.clone(),
                    value_type: call.value_type.clone(),
                    expression: call.expression,
                    callee_symbol: Arc::new(SymbolId {
                        name: "upper".into(),
                        ..(*call.callee_symbol).clone()
                    }),
                    arguments: call.arguments.clone(),
                };
                replaced(SQLOperation {
                    original: RowOriginal::Project(PlanExpr::ProjectSQLScalarCall(Arc::new(
                        renamed,
                    ))),
                    kind: operation.kind.clone(),
                    operands: operation.operands.clone(),
                    repeats: Vec::new(),
                    realization: operation.realization.clone(),
                })
            }
            _ => {
                let (before, after) = match (callee, target) {
                    ("lower", "postgres") => ("lower(", "upper("),
                    ("lower", "mysql") => ("LOWER(", "UPPER("),
                    _ => (" || ", ", "),
                };
                let sql = std::str::from_utf8(&artifact.rendered.sql).expect("UTF-8");
                let changed = sql.replacen(before, after, 1);
                assert_ne!(changed, sql, "{id}");
                let rendered = Arc::new(rendered_with(&artifact.rendered, changed.into_bytes()));
                artifact_with(artifact, Some(rendered), None)
            }
        };
        assert!(!emission_issues(&changed).is_empty(), "{id}: verified");
    }
}

/// `verify_project_sql_emission(artifact, artifact.request).verified` of a built case.
fn verified(case: &Case) -> bool {
    use std::sync::Arc;

    use pietto_emit::_project::project_sql_emission::EmissionArtifact;
    use pietto_emit::_project::project_sql_emission_verification::verify_project_sql_emission;

    let artifact: Arc<dyn EmissionArtifact> = case.outcome.artifact.clone().expect("an artifact");
    verify_project_sql_emission(&artifact, &case.artifact().request).verified()
}

/// tests/test_sql_project_scalar_expressions.py::test_a_mysql_timestamp_nullif_casts_its_text_back_to_datetime6
///
/// The test-side observation export and pure-boundary parse retire with their helpers (09:18Z
/// harness-helper class). The project is `emit_temporal`'s, recorded as a `build_case` call by
/// `stage2/prep/l5fp-emit2/capture_worlds.py` (`build_neutral` is that pipeline).
#[test]
fn test_a_mysql_timestamp_nullif_casts_its_text_back_to_datetime6() {
    use std::sync::Arc;

    use crate::forge::{artifact_with, emission_issues, rendered_with};

    let all = cases(
        FIXTURE,
        FILE,
        "test_a_mysql_timestamp_nullif_casts_its_text_back_to_datetime6",
    );
    assert_eq!(all.len(), 2);
    for (id, calls) in all {
        let target = param(&id, &["postgres", "mysql"]);
        let case = build_case(&calls[0]);
        let artifact = case.artifact();
        assert!(verified(&case), "{id}");
        let public = document(&case);
        let Value::Array(columns) = field(&public, "columns") else {
            panic!("columns")
        };
        let storage = field(
            field(field(&columns[0], "representation"), "storage"),
            "kind",
        );
        let expected = if target == "postgres" {
            "pg_timestamp"
        } else {
            "my_datetime"
        };
        assert_eq!(text(storage), expected, "{id}");
        let sql = std::str::from_utf8(&artifact.rendered.sql).expect("UTF-8");
        if target == "postgres" {
            assert!(
                !sql.contains("CAST(CAST(") && sql.matches("NULLIF(").count() == 3,
                "{id}"
            );
            continue;
        }
        let plain = "NULLIF(`s0`.`stamp`, `s0`.`optional_stamp`)";
        let cast = format!("CAST(CAST({plain} AS CHAR) AS DATETIME(6))");
        assert_eq!(sql.matches(cast.as_str()).count(), 2, "{id}");
        assert_eq!(sql.matches("NULLIF(").count(), 3, "{id}");
        assert!(sql.contains("NULLIF(`s0`.`identifier`, `s0`.`optional_identifier`) AS `key`"));
        let changed = sql.replace(&cast, plain).into_bytes();
        let rendered = Arc::new(rendered_with(&artifact.rendered, changed));
        let issues = emission_issues(&artifact_with(artifact, Some(rendered), None));
        assert!(!issues.is_empty(), "{id}: verified");
    }
}

const NOW_SQL: &str = "(statement_timestamp() AT TIME ZONE 'UTC')";

/// tests/test_sql_project_scalar_expressions.py::test_now_is_one_utc_statement_snapshot_evaluated_at_execution
///
/// The emission half (MySQL's refusal, PostgreSQL's SQL and columns). The observation export
/// and pure boundary retire with their helpers (09:18Z harness-helper class); the compiled
/// bundle and live template half (`build_compiled`, `load_compiled`, `emit_compiled`,
/// `prepare_live_template`, crates this one cannot depend on) is listed open in the lane's
/// progress file.
#[test]
fn test_now_is_one_utc_statement_snapshot_evaluated_at_execution() {
    let all = cases(
        FIXTURE,
        FILE,
        "test_now_is_one_utc_statement_snapshot_evaluated_at_execution",
    );
    assert_eq!(all.len(), 2);
    for (id, calls) in all {
        let target = param(&id, &["postgres", "mysql"]);
        let case = build_case(&calls[0]);
        assert!(verified(&case), "{id}");
        let sql = std::str::from_utf8(&case.artifact().rendered.sql).expect("UTF-8");
        if target == "mysql" {
            assert_eq!(sql.matches("UTC_TIMESTAMP(6)").count(), 3, "{id}");
            assert!(
                sql.contains("WHERE (`s0`.`stamp` <= UTC_TIMESTAMP(6))"),
                "{id}"
            );
            assert!(
                sql.contains("UTC_TIMESTAMP(6) AS `seen`, DATE(UTC_TIMESTAMP(6)) AS `day`"),
                "{id}"
            );
        } else {
            assert_eq!(sql.matches(NOW_SQL).count(), 3, "{id}");
            assert!(
                sql.contains(&format!("WHERE (\"s0\".\"stamp\" <= {NOW_SQL})")),
                "{id}"
            );
            assert!(
                sql.contains(&format!(
                    "{NOW_SQL} AS \"seen\", CAST({NOW_SQL} AS date) AS \"day\""
                )),
                "{id}"
            );
        }
        let public = document(&case);
        let Value::Array(columns) = field(&public, "columns") else {
            panic!("columns")
        };
        let seen = (columns.iter())
            .find(|column| text(field(column, "label")) == "seen")
            .expect("seen");
        assert_eq!(
            text(field(field(seen, "logical_type"), "name")),
            "Timestamp"
        );
        assert!(
            matches!(field(seen, "nullable"), Value::Bool(false)),
            "{id}"
        );
    }
}

/// A change in clause or neighboring expression no longer invalidates
/// a call with the same proven inputs. Keep the old statement witnesses.
#[test]
fn mysql_scalar_calls_use_their_own_arguments() {
    for (id, calls) in cases(
        FIXTURE,
        FILE,
        "test_mysql_lpad_and_now_cell_laws_keep_their_own_conditions",
    ) {
        let case = build_case(&calls[0]);
        assert!(verified(&case), "{id}: {:?}", case.outcome.blockers);
    }
}
