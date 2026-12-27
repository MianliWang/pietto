//! `tests/test_execution_guard_evidence.py` checks synthetic evidence records with the Python
//! harness checker `_pietto_execution_guard_check.check_attempt` (record bookkeeping: cursors,
//! statements, session, receipts, reconsumption). Its product step is `native_from_record`:
//! the record's native guard statement rebuilt and handed to `verify_native_guard`. The ports
//! here take that step: the guard program of the same manifest case, its rendered `combined`
//! statement, and the record damages that change that statement.

use std::sync::Arc;

use pietto_exec::_project::project_guard_program::{
    NativeGuardStatement, prepare_program, statement_for,
};
use pietto_exec::_project::project_guard_rendering::render_guard;
use pietto_exec::_project::project_guard_verification::verify_native_guard;
use pietto_exec::_project::project_refinement_rendering::{ParameterUse, UseOwnerValue};
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pyvalue::PyInt;

use crate::guard_fixture;

/// `render_guard(statement_for(prepare_program(case_preparation(tmp_path, target, case)),
/// "combined"))` of the manifest case at `guard_preparation.jsonl` line `index`.
fn combined(index: usize, name: &str, target: &str) -> NativeGuardStatement {
    let preparation = guard_fixture::prepared(index, name, target);
    let program = prepare_program(&preparation, None, None).expect("prepare_program");
    let statement = statement_for(&program, "combined", None).expect("statement_for");
    render_guard(&statement).expect("render_guard")
}

/// `NativeGuardStatement(statement, sql, uses, arguments)` as `native_from_record` rebuilds it.
fn native(
    base: &NativeGuardStatement,
    sql: Vec<u8>,
    uses: Vec<Arc<ParameterUse>>,
    arguments: Vec<PyValue>,
) -> NativeGuardStatement {
    NativeGuardStatement {
        statement: base.statement.clone(),
        sql,
        uses,
        arguments,
    }
}

/// tests/test_execution_guard_evidence.py::test_complete_synthetic_record_damage_is_rejected
///
/// The three damages that reach the native statement (`sql`, `arguments`, `control_owner`) are
/// refused by `verify_native_guard`; the other nine change only the record's bookkeeping, which
/// the Python harness checker alone reads (l5harness's ruling B route).
#[test]
fn test_complete_synthetic_record_damage_is_rejected() {
    let honest = combined(0, "bag_one", "postgres");
    verify_native_guard(&honest).expect("the synthetic record's statement verifies");
    let rebuilt = native(
        &honest,
        honest.sql.clone(),
        honest.uses.clone(),
        honest.arguments.clone(),
    );
    verify_native_guard(&rebuilt).expect("an unchanged rebuild verifies");
    // "sql": guard_native["sql"] += " WHERE TRUE"
    let mut sql = honest.sql.clone();
    sql.extend_from_slice(b" WHERE TRUE");
    let forged = native(&honest, sql, honest.uses.clone(), honest.arguments.clone());
    assert!(verify_native_guard(&forged).is_err(), "sql");
    // "arguments": guard_native["arguments"][0] = dict(kind="int", value="0")
    assert!(!honest.arguments.is_empty());
    let mut arguments = honest.arguments.clone();
    arguments[0] = PyValue::Int(PyInt::from(0));
    let forged = native(&honest, honest.sql.clone(), honest.uses.clone(), arguments);
    assert!(verify_native_guard(&forged).is_err(), "arguments");
    // "control_owner": guard_native["uses"][0]["control"] = 1
    let first = &honest.uses[0];
    let controls = &honest.statement.controls;
    match &first.owner {
        UseOwnerValue::Control(owner) if controls.len() > 1 => {
            assert!(Arc::ptr_eq(owner, &controls[0]), "uses[0] names control 0");
            let mut uses = honest.uses.clone();
            uses[0] = Arc::new(ParameterUse {
                domain: first.domain.clone(),
                owner: UseOwnerValue::Control(controls[1].clone()),
                index: first.index,
                value: first.value.clone(),
                original: first.original.clone(),
            });
            let forged = native(&honest, honest.sql.clone(), uses, honest.arguments.clone());
            assert!(verify_native_guard(&forged).is_err(), "control_owner");
        }
        // One control (or an original use): the record's index 1 names no control, which the
        // harness's own CONTROL bound check refuses before any statement exists.
        _ => assert!(
            !matches!(first.owner, UseOwnerValue::Control(_)) || controls.len() == 1,
            "control_owner"
        ),
    }
}

/// tests/test_execution_guard_evidence.py::test_data_only_success_and_violation_are_distinct
///
/// Product half only: the two synthetic records' native statements (`bag_one` succeeds,
/// `bag_two_equal_null` is violated) are the rendered `combined` statements of their programs,
/// each with one subject and verified by `verify_native_guard`; the record's success/violation
/// bookkeeping is the harness checker's (held, l5harness's ruling B route).
#[test]
fn test_data_only_success_and_violation_are_distinct() {
    for (index, name) in [(0, "bag_one"), (6, "bag_two_equal_null")] {
        let native = combined(index, name, "postgres");
        assert_eq!(native.statement.kind, "combined", "{name}");
        assert_eq!(native.statement.subjects.len(), 1, "{name}");
        verify_native_guard(&native).unwrap_or_else(|e| panic!("{name}: {e:?}"));
    }
}

/// A guard statement reads a `char(n)` column of its source as text and a column of another
/// collation under the binary one, and is refused without either: the column itself ignores or
/// loses the spaces at its end, or has other keys.
#[test]
fn a_guard_statement_reads_a_char_column_as_text_and_a_collation_as_the_binary_one() {
    let my_char = " AS CHAR CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin";
    for (index, target, stored, char, column, open, close) in [
        (
            2,
            "postgres",
            r#"\"kind\": \"pg_text\""#,
            r#"\"kind\": \"pg_char\", \"length\": 255"#,
            "\"s\".\"key value\"",
            "CAST(",
            " AS pg_catalog.text)",
        ),
        (
            2,
            "postgres",
            r#"\"collation\": \"C\""#,
            r#"\"collation\": \"en_US.utf8\""#,
            "\"s\".\"key value\"",
            "",
            " COLLATE \"C\"",
        ),
        (
            3,
            "mysql",
            r#"\"kind\": \"my_varchar\""#,
            r#"\"kind\": \"my_char\""#,
            "`s`.`key value`",
            "CAST(",
            my_char,
        ),
        (
            3,
            "mysql",
            r#"\"collation\": \"utf8mb4_0900_bin\""#,
            r#"\"collation\": \"utf8mb4_0900_ai_ci\""#,
            "`s`.`key value`",
            "",
            " COLLATE utf8mb4_0900_bin",
        ),
    ] {
        let preparation =
            guard_fixture::edited(index, "source_text_wide", target, "char", |line| {
                line.replace("1024", "255").replace(stored, char)
            });
        let program = prepare_program(&preparation, None, None).expect("prepare_program");
        let statement = statement_for(&program, "combined", None).expect("statement_for");
        let honest = render_guard(&statement).expect("render_guard");
        verify_native_guard(&honest).expect("the read verifies");
        let sql = String::from_utf8(honest.sql.clone()).expect("UTF-8");
        let read = format!("{open}{column}{close}");
        // Nothing reads that column of the left source, so the statement leaves it out.
        assert_eq!(sql.matches(&read).count(), 1, "{target}: {sql}");
        let plain = sql.replace(&read, column);
        let forged = native(
            &honest,
            plain.into_bytes(),
            honest.uses.clone(),
            honest.arguments.clone(),
        );
        assert!(verify_native_guard(&forged).is_err(), "{target}");
    }
}
