//! `tests/test_execution_api_errors.py` (base `c32efdd`): the PIE-R error surface of the public
//! execution alpha.

use std::sync::Arc;

use pietto_exec::_project::project_mysql_view_source::{
    ViewLimits, ViewSourceError, lex, recognize_view,
};
use pietto_exec::_project::project_mysql_view_source_verification::{
    SourceObject, security_paths, verify_closure, verify_view,
};
use pietto_execution::execution::_errors::{self as errors, Raised};
use pietto_plan::_project::project_sql_emission_parameters::PyValue;

const MYSQL_VIEW: &str = "CREATE ALGORITHM=UNDEFINED DEFINER=`root`@`%` SQL SECURITY INVOKER VIEW `v` AS select `t`.`id` AS `id` from `t`";

fn mysql_key() -> (String, String) {
    ("s".to_owned(), "v".to_owned())
}

fn recognize(
    sql: &str,
    limits: &ViewLimits,
) -> Result<pietto_exec::_project::project_mysql_view_source::ViewDefinition, ViewSourceError> {
    recognize_view(&mysql_key(), sql, "utf8mb4", "utf8mb4_0900_bin", limits)
}

fn text(value: &str) -> PyValue {
    PyValue::Str(pyvalue::PyStr::from(value))
}

fn object(
    key: (String, String),
    kind: &str,
    engine: Option<&str>,
    column: [&str; 3],
    view: Option<pietto_exec::_project::project_mysql_view_source::ViewDefinition>,
) -> Arc<SourceObject> {
    Arc::new(SourceObject {
        key,
        kind: kind.to_owned(),
        engine: engine.map(str::to_owned),
        columns: vec![column.iter().map(|c| text(c)).collect()],
        view: view.map(Arc::new),
        context: vec![],
        native_definition: String::new(),
    })
}

/// `_mysql_reader_refusal(word)`: the refusal with `word` that Pietto's MySQL source reader
/// raises.
fn mysql_reader_refusal(word: &str) -> ViewSourceError {
    let limits = ViewLimits::default;
    let view = recognize(MYSQL_VIEW, &limits()).unwrap();
    let call = MYSQL_VIEW.replace("`t`.`id` AS", "abs(`t`.`id`) AS");
    let table = object(
        ("s".into(), "t".into()),
        "BASE TABLE",
        Some("InnoDB"),
        ["id", "VIRTUAL GENERATED", ""],
        None,
    );
    let cycle = recognize(&MYSQL_VIEW.replace("`t`", "`v`"), &limits()).unwrap();
    let result: Result<(), ViewSourceError> = match word {
        "MYSQL_VIEW_LEXICAL_CONTEXT" => {
            let mut forged = view.clone();
            forged.collation = "utf8mb4_0900_ai_ci".into();
            verify_view(&forged, &limits()).map(drop)
        }
        "MYSQL_VIEW_UNQUALIFIED_CALL" => recognize(&call, &limits())
            .and_then(|v| verify_view(&v, &limits()))
            .map(drop),
        "MYSQL_VIEW_NESTING" => lex(
            &format!("select {}1{}", "(".repeat(49), ")".repeat(49)),
            &limits(),
        )
        .map(drop),
        "MYSQL_SOURCE_READ_TIME_GENERATED" => verify_closure(
            std::slice::from_ref(&table.key),
            std::slice::from_ref(&table),
            &[],
            &limits(),
        )
        .map(drop),
        "MYSQL_VIEW_DEPENDENCY_CYCLE" => verify_closure(
            &[mysql_key()],
            &[object(
                mysql_key(),
                "VIEW",
                None,
                ["id", "", ""],
                Some(cycle),
            )],
            &[],
            &limits(),
        )
        .map(drop),
        "MYSQL_VIEW_DEFINITION_SIZE" => lex(
            MYSQL_VIEW,
            &ViewLimits {
                bytes: 8,
                ..limits()
            },
        )
        .map(drop),
        "MYSQL_VIEW_TOKEN_LIMIT" => lex(
            MYSQL_VIEW,
            &ViewLimits {
                tokens: 8,
                ..limits()
            },
        )
        .map(drop),
        "MYSQL_VIEW_EDGE_LIMIT" => recognize(
            MYSQL_VIEW,
            &ViewLimits {
                edges: 0,
                ..limits()
            },
        )
        .map(drop),
        "MYSQL_VIEW_RESOURCE_LIMIT" => verify_view(
            &view,
            &ViewLimits {
                depth: 0,
                ..limits()
            },
        )
        .map(drop),
        "MYSQL_VIEW_SECURITY_LIMIT" => security_paths(
            &[mysql_key()],
            &[],
            "reader@%",
            "NONE",
            &ViewLimits {
                edges: 0,
                ..limits()
            },
        )
        .map(drop),
        "MYSQL_VIEW_OBJECT_LIMIT" => verify_closure(
            std::slice::from_ref(&table.key),
            std::slice::from_ref(&table),
            &[],
            &ViewLimits {
                objects: 0,
                ..limits()
            },
        )
        .map(drop),
        _ => unreachable!("{word}"),
    };
    let caught = result.expect_err(word);
    assert_eq!(caught.0, word);
    caught
}

/// tests/test_execution_api_errors.py::test_a_mysql_source_reader_refusal_keeps_its_word
#[test]
fn test_a_mysql_source_reader_refusal_keeps_its_word() {
    for (word, code) in [
        ("MYSQL_VIEW_LEXICAL_CONTEXT", "PIE-R2007"),
        ("MYSQL_VIEW_UNQUALIFIED_CALL", "PIE-R2007"),
        // A bound of depth whose word also names an unbalanced parenthesis.
        ("MYSQL_VIEW_NESTING", "PIE-R2007"),
        ("MYSQL_SOURCE_READ_TIME_GENERATED", "PIE-R2007"),
        // A bound of depth whose word also names a cycle among views.
        ("MYSQL_VIEW_DEPENDENCY_CYCLE", "PIE-R2007"),
        ("MYSQL_VIEW_DEFINITION_SIZE", "PIE-R3004"),
        ("MYSQL_VIEW_TOKEN_LIMIT", "PIE-R3004"),
        ("MYSQL_VIEW_EDGE_LIMIT", "PIE-R3004"),
        ("MYSQL_VIEW_RESOURCE_LIMIT", "PIE-R3004"),
        ("MYSQL_VIEW_SECURITY_LIMIT", "PIE-R3004"),
        ("MYSQL_VIEW_OBJECT_LIMIT", "PIE-R3004"),
    ] {
        let error = mysql_reader_refusal(word);
        let raised = Raised::new(
            (
                "pietto._project.project_mysql_view_source",
                "ViewSourceError",
            ),
            &error.0,
        );
        for (deadline, expected) in [(false, code), (true, "PIE-R3001")] {
            let refusal =
                errors::attempt_failure(&raised, Some("admission"), deadline, true, false, false);
            let (_, entry) = errors::CODES
                .iter()
                .find(|(c, _)| *c == expected)
                .expect("a code");
            assert_eq!(
                refusal.__str__().as_deref(),
                Some(
                    format!(
                        "{expected} {}: {} (detail={word}, phase=admission, cause=ViewSourceError)",
                        entry[0], entry[1]
                    )
                    .as_str()
                ),
                "{word} deadline={deadline}"
            );
        }
    }
}

/// Phase87 S2: error 3024 of a `mysql_rows` key scan (its own `MAX_EXECUTION_TIME`, or the read
/// wait at that 10 s) is PIE-R3002 with the server's SQLSTATE and the driver's class, as
/// PostgreSQL's 57014 is, and PIE-R3001 once the deadline has passed; the same error of any other
/// statement stays PIE-R3003. A key scan that finds two rows is PIE-R2007.
#[test]
fn test_a_mysql_key_scan_that_its_bound_ends_is_a_statement_timeout() {
    let mut raised = Raised::new(
        ("mysql.connector.errors", "DatabaseError"),
        "3024 (HY000): Query execution was interrupted, maximum statement execution time exceeded",
    );
    raised.sqlstate = Some("HY000".to_owned());
    for (deadline, bound, code) in [
        (false, true, "PIE-R3002"),
        (true, true, "PIE-R3001"),
        (false, false, "PIE-R3003"),
    ] {
        let refusal =
            errors::attempt_failure(&raised, Some("admission"), deadline, true, true, bound);
        assert_eq!(
            (
                refusal.code.as_str(),
                refusal.detail.as_deref(),
                refusal.sqlstate.as_deref(),
                refusal.cause.as_deref()
            ),
            (code, None, Some("HY000"), Some("DatabaseError")),
            "deadline={deadline} bound={bound}"
        );
    }
    let unique = Raised::new(
        ("pietto._project.project_execution", "ExecutionError"),
        "MYSQL_SOURCE_UNIQUE",
    );
    let refusal = errors::attempt_failure(&unique, Some("admission"), false, true, false, false);
    assert_eq!(
        (refusal.code.as_str(), refusal.detail.as_deref()),
        ("PIE-R2007", Some("MYSQL_SOURCE_UNIQUE"))
    );
}

/// A server's numeric error gets a detail word only where one kind of failure among those that the
/// statement records can have raised it, and none where a PostgreSQL source computes an `Int` too.
#[test]
fn a_numeric_error_is_named_by_the_only_failure_that_the_statement_records() {
    use pietto_emit::_project::project_sql_emission_rows::{
        TARGET_CHECKED_BINARY64 as OVERFLOW, TARGET_CHECKED_BINARY64_DIVISION as DIVISION,
        TARGET_CHECKED_BINARY64_UNDERFLOW as UNDERFLOW, TARGET_CHECKED_SIGNED64 as INT,
        TARGET_CHECKED_SIGNED64_DIVISION as INT_DIVISION,
    };
    let quotient = [OVERFLOW, UNDERFLOW, DIVISION].map(|kind| ("arithmetic", kind));
    let (sum, int) = (("aggregate", INT), ("arithmetic", INT));
    let (overflow_of, underflow_of) = (("arithmetic", OVERFLOW), ("arithmetic", UNDERFLOW));
    let guard = |addend: u8| {
        format!(
            "1690 (22003): BIGINT value is out of range in '(cast(9223372036854775807 as signed) + cast({addend} as signed))'"
        )
    };
    let double = "1690 (22003): DOUBLE value is out of range in '(`p`.`s0`.`x` / `p`.`s0`.`y`)'";
    let postgres = |state: &str, evidence: &[(&str, &str)], computing: bool| {
        let mut raised = Raised::new(("psycopg.errors", "DataError"), "translated");
        raised.sqlstate = Some(state.to_owned());
        errors::numeric_word(&raised, evidence, computing)
    };
    let mysql = |text: &str, evidence: &[(&str, &str)]| {
        let mut raised = Raised::new(("mysql.connector.errors", "DataError"), text);
        raised.sqlstate = Some("22003".to_owned());
        errors::numeric_word(&raised, evidence, false)
    };
    let (zero, overflow) = (Some("float_division_by_zero"), Some("float_overflow"));
    let int_division = ("arithmetic", INT_DIVISION);
    assert_eq!(postgres("22012", &quotient, false), zero);
    assert_eq!(postgres("22012", &quotient, true), None);
    assert_eq!(postgres("22012", &[quotient[2], int_division], false), None);
    assert_eq!(postgres("22012", &[overflow_of], false), None);
    assert_eq!(
        postgres("22003", &[overflow_of, overflow_of], false),
        overflow
    );
    assert_eq!(postgres("22003", &quotient, false), None);
    assert_eq!(postgres("22003", &[overflow_of, int], false), None);
    assert_eq!(postgres("22003", &[int], false), None);
    assert_eq!(postgres("22P02", &quotient, false), None);
    assert_eq!(mysql(&guard(4), &quotient), zero);
    assert_eq!(mysql(&guard(1), &quotient), Some("float_underflow"));
    assert_eq!(mysql(&guard(1), &[sum, underflow_of]), None);
    // Only a `sum` writes the guard of an Int: any other Int operation quotes itself.
    assert_eq!(
        mysql(&guard(1), &[int, underflow_of]),
        Some("float_underflow")
    );
    assert_eq!(mysql(&guard(2), &quotient), None);
    assert_eq!(mysql(double, &quotient), overflow);
    assert_eq!(mysql(double, &[int]), None);
}

/// A Date outside its range is named by what its own guard raised on the target, whatever the
/// statement records and its sources compute.
#[test]
fn a_date_outside_its_range_is_named_by_its_guard() {
    use pietto_sql::sql::failures::DATE_OUT_OF_RANGE;
    let server = |module: &str, state: &str, text: &str| {
        let mut raised = Raised::new((module, "DataError"), text);
        raised.sqlstate = Some(state.to_owned());
        errors::numeric_word(&raised, &[], true)
    };
    let named = Some("date_out_of_range");
    let postgres = |state: &str, text: &str| server("psycopg.errors", state, text);
    let translated = format!("ungültige Eingabesyntax für Typ timestamp: »{DATE_OUT_OF_RANGE}«");
    assert_eq!(postgres("22007", &translated), named);
    assert_eq!(postgres("22003", &translated), None);
    assert_eq!(
        postgres("22007", "invalid input syntax for type timestamp: \"x\""),
        None
    );
    // MySQL quotes the first 512 bytes of the failed sum; it computes a constant once.
    for (sum, word) in [
        (
            "9223372036854775801 + ((to_days(`x`.`d`) - to_days((DATE'9999-12-31' - inter",
            named,
        ),
        (
            "9223372036854775801 + ((<cache>(to_days((DATE'0999-12-31' - interval great",
            named,
        ),
        (
            "9223372036854775801 + ((`x`.`n` - to_days(`x`.`d`)) + 6))'",
            None,
        ),
        (
            "9223372036854775800 + ((to_days(`x`.`d`) - to_days(`x`.`e`)) + 6))'",
            None,
        ),
    ] {
        let text = format!("1690 (22003): BIGINT value is out of range in '({sum}");
        assert_eq!(
            server("mysql.connector.errors", "22003", &text),
            word,
            "{sum}"
        );
    }
    let duckdb = |text: &str| {
        let class = ("duckdb", "InvalidInputException");
        errors::native_word(&Raised::new(class, &format!("Invalid Input Error: {text}")))
    };
    assert_eq!(duckdb(DATE_OUT_OF_RANGE).as_deref(), named);
    assert_eq!(duckdb("Pietto Date out of range"), None);
}

/// PostgreSQL's `lpad` to a width above what the server gives is named by what its guard raised,
/// whatever the statement records and its sources compute.
#[test]
fn an_lpad_past_its_limit_is_named_by_its_guard() {
    use pietto_sql::sql::failures::LPAD_RESULT_LIMIT;
    let postgres = |state: &str, text: &str| {
        let mut raised = Raised::new(("psycopg.errors", "DataError"), text);
        raised.sqlstate = Some(state.to_owned());
        errors::numeric_word(&raised, &[], true)
    };
    let raised = format!("invalid input syntax for type integer: \"{LPAD_RESULT_LIMIT}\"");
    assert_eq!(
        postgres("22P02", &raised),
        Some("lpad_result_limit_exceeded")
    );
    assert_eq!(postgres("22003", &raised), None);
    assert_eq!(postgres("54000", "requested length too large"), None);
}

/// tests/test_execution_api_errors.py::test_public_errors_carry_no_credential_or_chained_driver_exception
///
/// Python cleared the ambient `PG*`/TLS/`PSYCOPG_IMPL` variables and stubbed the PyArrow pin
/// check: here the case runs in a child process with an empty environment, and the pin check is
/// the shell's "met" answer. A Rust error chains nothing by construction (no `__cause__`).
#[test]
fn test_public_errors_carry_no_credential_or_chained_driver_exception() {
    const CASE: &str = "public-errors";
    if std::env::var(crate::forge_l5fp_exec1::CHILD).as_deref() != Ok(CASE) {
        let done = crate::forge_l5fp_exec1::child(
            "test_execution_api_errors::test_public_errors_carry_no_credential_or_chained_driver_exception",
            CASE,
            &[],
        );
        assert!(
            done.status.success(),
            "{}{}",
            String::from_utf8_lossy(&done.stdout),
            String::from_utf8_lossy(&done.stderr)
        );
        return;
    }
    use crate::forge_l5fp_exec1::test_execution_api_postgres_adbc::{compiled, example, supported};
    use pietto_execution::execution::_access::{
        ExecutionLimits, PostgresAccess, PostgresDeploymentPremise,
    };
    use pietto_execution::execution::_errors::ExecutionError;
    use pietto_execution::execution::_handle::execute;
    use pietto_execution::py::{Instance, Value};
    const PASSWORD: &str = "pw-3a9d71-never-shown";
    let _ = pietto_exec::_project::project_execution::PIN_CHECK.set(|_, _, _| Ok(()));
    let s = |t: &str| Value::Str(pyvalue::PyStr::from(t));
    let query = compiled(
        &example("public-errors", ""),
        "table",
        "active_items",
        "preserve",
    );
    let premise = Value::Object(Instance::PostgresDeploymentPremise(Arc::new(
        PostgresDeploymentPremise {
            schemas: Value::Tuple(vec![s("fixture"), s("pg_catalog")]),
            verify_keys: pietto_execution::py::Value::Bool(false),
        },
    )));
    let access = |host: &str, port: u16, sslmode: &str| {
        Value::Object(Instance::PostgresAccess(Arc::new(PostgresAccess {
            host: s(host),
            port: Value::Int(i64::from(port).into()),
            database: s("app"),
            user: s("reader"),
            password: s(PASSWORD),
            sslmode: s(sslmode),
            ca_file: Value::None,
        })))
    };
    let run = |access: Value| {
        execute(
            &Value::Object(Instance::CompiledQuery(query.clone())),
            &s("postgres_rows"),
            &access,
            &premise,
            &Value::Object(Instance::ExecutionLimits(Arc::new(
                ExecutionLimits::default(),
            ))),
            &s("stable"),
            &Value::None,
            &Value::None,
            &supported(),
        )
    };
    let Err(refused) = run(access("/var/run/postgresql", 5432, "require")) else {
        panic!("a socket access was accepted")
    };
    let port = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("listener");
        listener.local_addr().expect("address").port()
    };
    let handle = run(access("127.0.0.1", port, "disable")).unwrap_or_else(|_| panic!("refused"));
    let Err(ExecutionError::AttemptFailed(failed)) = handle.__enter__().map(drop) else {
        panic!("not an AttemptFailed")
    };
    if cfg!(unix) {
        assert_eq!(failed.failure.cause.as_deref(), Some("OperationalError"));
    } else {
        // No null character device to name in libpq's file options: the attempt is refused
        // before it connects (0.2.3's `Path("/dev/null").stat()` fails there too).
        let failure = (
            failed.failure.cause.as_deref(),
            failed.failure.detail.as_deref(),
        );
        assert_eq!(
            failure,
            (Some("ExecutionError"), Some("EXECUTION_NULL_DEVICE"))
        );
    }
    for (text, rendered) in [
        (
            refused.failure.__str__().unwrap_or_default(),
            format!("{refused:?}"),
        ),
        (
            failed.failure.__str__().unwrap_or_default(),
            format!("{failed:?}"),
        ),
    ] {
        assert!(!rendered.contains(PASSWORD) && !text.contains(&port.to_string()));
        assert!(!text.contains("/var/run/postgresql"));
    }
    let outcome = failed.outcome.clone().expect("an outcome");
    assert!(!format!("{outcome:?}").contains(PASSWORD));
    assert_eq!(outcome.primary.as_ref(), Some(&*failed.failure));
    assert!(!handle.__repr__().contains(PASSWORD));
    assert!(!query.__repr__().unwrap_or_default().contains(PASSWORD));
}

/// On Windows, where the job store has no `fcntl`, `create_reference_sink` refuses every root
/// with PIE-R1009 (`JobStoreError`, `WORKSPACE_PATH`) before anything is written.
#[cfg(windows)]
#[test]
fn test_on_windows_the_reference_sink_refuses() {
    use pietto_execution::execution::_reference_sink::create_reference_sink;
    use pietto_execution::py::Value;
    let root = std::env::temp_dir().join(format!("pietto-sink-{}", std::process::id()));
    let s = |text: &str| Value::Str(pyvalue::PyStr::from(text));
    let refused = create_reference_sink(
        &s(root.to_str().expect("UTF-8")),
        &s("ns"),
        &Value::Int(1_i64.into()),
        &Value::Int(60_i64.into()),
        &Value::Int(1_048_576_i64.into()),
        &Value::Float(5.0),
    )
    .expect_err("refused");
    let failure = &refused.failure;
    assert_eq!(
        (
            failure.code.as_str(),
            failure.detail.as_deref(),
            failure.cause.as_deref()
        ),
        ("PIE-R1009", Some("WORKSPACE_PATH"), Some("JobStoreError"))
    );
    assert!(!root.exists());
}
