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
                        "{expected} {}: {} (detail={}, phase=admission, cause=ViewSourceError)",
                        entry[0],
                        entry[1],
                        errors::project(expected, word)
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
        ("PIE-R2007", Some("source_key_duplicate"))
    );
}

/// MySQL's error 1146 of a temporary table of its own, which the server had no memory to read
/// again, has a word that says so; one of a table that the query reads has none.
#[test]
fn test_a_temporary_table_that_mysql_lost_is_not_a_missing_table() {
    for (table, word) in [
        (
            "./tmp/#sql1_d_1fc3",
            Some("temporary_table_memory_limit_exceeded"),
        ),
        (
            "/var/tmp/#sql1_d_1fc3",
            Some("temporary_table_memory_limit_exceeded"),
        ),
        (
            r".\tmp\#sql1_d_1fc3",
            Some("temporary_table_memory_limit_exceeded"),
        ),
        ("app.orders", None),
        ("app.#sql1_d_1fc3", None),
    ] {
        let mut raised = Raised::new(
            ("mysql.connector.errors", "ProgrammingError"),
            &format!("1146 (42S02): Table '{table}' doesn't exist"),
        );
        raised.sqlstate = Some("42S02".to_owned());
        let failure = errors::attempt_failure(&raised, Some("query"), false, true, true, false);
        assert_eq!(
            (
                failure.code.as_str(),
                failure.detail.as_deref(),
                failure.sqlstate.as_deref(),
                failure.cause.as_deref()
            ),
            ("PIE-R3003", word, Some("42S02"), Some("ProgrammingError")),
            "{table}"
        );
    }
}

/// A server's numeric error gets a detail word only where one kind of failure among those that the
/// statement records can have raised it, and none where a PostgreSQL source computes an `Int` too.
#[test]
fn a_numeric_error_is_named_by_the_only_failure_that_the_statement_records() {
    use pietto_emit::_project::project_sql_emission_rows::{
        TARGET_CHECKED_BINARY64 as OVERFLOW, TARGET_CHECKED_BINARY64_DIVISION as DIVISION,
        TARGET_CHECKED_BINARY64_UNDERFLOW as UNDERFLOW, TARGET_CHECKED_DECIMAL as DECIMAL,
        TARGET_CHECKED_SIGNED64 as INT, TARGET_CHECKED_SIGNED64_DIVISION as INT_DIVISION,
        TARGET_CHECKED_TEXT_PACKET as PACKET,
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
    let (pad, packet) = (Some("lpad_result_limit_exceeded"), ("scalar_call", PACKET));
    assert_eq!(mysql(&guard(6), &[int, underflow_of, packet]), pad);
    assert_eq!(mysql(&guard(6), &quotient), None);
    assert_eq!(mysql(&guard(1), &[packet]), None);
    assert_eq!(mysql(double, &quotient), overflow);
    assert_eq!(mysql(double, &[int]), None);
    // A Decimal past its type: PostgreSQL's conversion or MySQL's error for one.
    let (past, wide) = (Some("decimal_overflow"), ("arithmetic", DECIMAL));
    assert_eq!(
        postgres("22003", &[wide, ("aggregate", DECIMAL)], false),
        past
    );
    assert_eq!(postgres("22003", &[wide], true), None);
    assert_eq!(postgres("22003", &[wide, int], false), None);
    assert_eq!(postgres("22003", &[wide, overflow_of], false), None);
    let decimal = "1690 (22003): DECIMAL value is out of range in 'json_value'";
    assert_eq!(mysql(decimal, &[wide, int, sum, quotient[1]]), past);
    assert_eq!(mysql(decimal, &quotient), None);
    // An `Int` `/` or `%` names its zero divisor, and not the smallest `Int` by -1 (22003).
    let int_zero = Some("int_division_by_zero");
    assert_eq!(postgres("22012", &[int, int_division], false), int_zero);
    assert_eq!(postgres("22012", &[int_division], true), None);
    assert_eq!(postgres("22003", &[int_division], false), None);
    assert_eq!(
        mysql(&guard(5), &[int, int_division, quotient[2]]),
        int_zero
    );
    assert_eq!(mysql(&guard(5), &quotient), None);
    assert_eq!(mysql(&guard(1), &[int_division, sum]), None);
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
            (Some("ExecutionError"), Some("null_device_missing"))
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
        (
            "PIE-R1009",
            Some("internal_workspace_path"),
            Some("JobStoreError")
        )
    );
    assert!(!root.exists());
}

/// Every run-time word, its codes and the private labels that it stands for, written out here so
/// that a wrong word or code in the tables of `_errors.rs` or in the registry shows.
const RUN_WORDS: &str = "\
accepted_compatibility_mismatch PIE-R1005
access_missing PIE-R1001 PUBLIC_ACCESS_REQUIRED
access_not_admitted PIE-R1002 EXECUTION_ACCESS
access_profile_not_admitted PIE-R1002 EXECUTION_ACCESS_PROFILE
access_type_mismatch PIE-R1002 PUBLIC_ACCESS_TYPE
account_authentication_not_admitted PIE-R3999 MYSQL_AUTHENTICATION_PROFILE
ambient_connection_profile_conflict PIE-R2003 EXECUTION_AMBIENT_CONNECTION_PROFILE
batch_limit_exceeded PIE-R3004 LIMIT
batch_rows_out_of_range PIE-R1009 ACCEPTANCE_BATCH_ROWS
bundle_compatibility_mismatch PIE-R1008 PIE-R1009
bundle_dialect_not_admitted PIE-R1004 DUCKDB_BUNDLE_ENTRY SQLITE_BUNDLE_ENTRY
bundle_format_mismatch PIE-R1008 PIE-R1009
bundle_inputs_failed PIE-R1008 PIE-R1009
bundle_inputs_unrepresentable PIE-R1004
bundle_pin_mismatch PIE-R1007 PIE-R1009
bundle_producer_mismatch PIE-R1008 PIE-R1009
bundle_size_out_of_range PIE-R1002 PIE-R1009
busy_seconds_out_of_range PIE-R1002 WORKSPACE_BUSY_BOUND
busy_seconds_type_mismatch PIE-R1002 REFERENCE_SINK_BUSY
capture_copy_failed PIE-R1999 DUCKDB_ARROW_CAPTURE_COPY
capture_limit_exceeded PIE-R1002 DUCKDB_ARROW_CAPTURE_LIMIT
checkpoint_missing PIE-R1001 PUBLIC_CHECKPOINT_REQUIRED
checkpoint_type_mismatch PIE-R1002 PUBLIC_CHECKPOINT
closed_batch_not_admitted PIE-R4002 INTEROP_CLOSED PUBLIC_BATCH_CLOSED
closing_missing PIE-R1001 PUBLIC_CLOSING_REQUIRED
code_identity_mismatch PIE-R1005 COMPILED_COMPATIBILITY
code_origin_unproven PIE-R1005 COMPILED_CODE_ORIGIN
collection_child_not_admitted PIE-R1004 COLLECTION_LEAF
collection_limit_exceeded PIE-R3004 COLLECTION_RESOURCE_LIMIT
collection_route_not_admitted PIE-R1003 COLLECTION_ROUTE
compatibility_type_mismatch PIE-R1002 PUBLIC_COMPATIBILITY
compile_argument_mismatch PIE-R1002 PUBLIC_COMPILE_ARGUMENT
compile_argument_missing PIE-R1001 PUBLIC_COMPILE_ARGUMENT
consumer_type_mismatch PIE-R1002 PUBLIC_CONSUMER
date_out_of_range PIE-R3003
deadline_limit_exceeded PIE-R3001 EXECUTION_CANCELED EXECUTION_DEADLINE
decimal_overflow PIE-R3003
dependency_missing PIE-R1009 PIE-R2001 PIE-R4004 EXECUTION_DEPENDENCY_MISSING
driver_library_mismatch PIE-R1009 PIE-R2002 POSTGRES_ADBC_DRIVER_LIBRARY
driver_profile_mismatch PIE-R1009 PIE-R2002 DUCKDB_DRIVER_PROFILE POSTGRES_ADBC_DRIVER_PROFILE
engine_build_mismatch PIE-R2002 SQLITE_BUILD
engine_call_failed PIE-R2004 PIE-R3001 PIE-R3003 SQLITE_ERRORCODE_1
field_meaning_missing PIE-R1004 MEANING_UNAVAILABLE
file_encoding_mismatch PIE-R2007 SQLITE_FILE_ENCODING
file_open_conflict PIE-R2004 SQLITE_FILE_IN_PROCESS
file_size_limit_exceeded PIE-R3004 SQLITE_FILE_LIMIT
file_type_mismatch PIE-R2004 SQLITE_FILE_TYPE
finalization_failed PIE-R3006 EXECUTION_FINALIZATION
float_division_by_zero PIE-R3003
float_overflow PIE-R3003
float_underflow PIE-R3003
fresh_profile_missing PIE-R1003 COMPILED_FRESH_PROFILE_REQUIRED
generation_missing PIE-R1001 PUBLIC_GENERATION_REQUIRED
generation_type_mismatch PIE-R1002 PUBLIC_GENERATION PUBLIC_GENERATION_TYPE
guard_resource_limit_exceeded PIE-R3004 GUARD_RESOURCE_LIMIT
handle_reuse_not_admitted PIE-R4001 EXECUTION_REUSE
int_division_by_zero PIE-R3003
int_overflow PIE-R3003 SQLITE_INTEGER_OVERFLOW
ipc_frame_mismatch PIE-R1009 IPC_FRAME
isolation_missing PIE-R1001 PUBLIC_ISOLATION_REQUIRED
isolation_not_admitted PIE-R1002 EXECUTION_ISOLATION
job_code_mismatch PIE-R1009 JOB_COMPATIBILITY
job_missing PIE-R1001 PUBLIC_JOB_REQUIRED
job_type_mismatch PIE-R1002 PUBLIC_JOB PUBLIC_JOB_TYPE
limits_missing PIE-R1001 PUBLIC_LIMITS_REQUIRED
limits_not_admitted PIE-R1002 EXECUTION_LIMITS
limits_type_mismatch PIE-R1002 PUBLIC_LIMITS_TYPE
lpad_result_limit_exceeded PIE-R3003
null_device_missing PIE-R3999 EXECUTION_NULL_DEVICE
operation_duplicate PIE-R1010 PUBLIC_OPERATION_DISTINCT
operation_identity_mismatch PIE-R1010 PUBLIC_OPERATION_IDENTITY
operation_missing PIE-R1001 PUBLIC_OPERATION_REQUIRED
operation_type_mismatch PIE-R1002 PUBLIC_OPERATION PUBLIC_OPERATION_TYPE
package_root_query_not_admitted PIE-R1004 PACKAGE_ROOT_ENTRY
parameter_names_mismatch PIE-R1006 BINDING_PARAMETERS
parameter_output_not_admitted PIE-R1004 MEANING_OUTPUT
parameter_value_mismatch PIE-R1006 BINDING_PARAMETER
parameters_type_mismatch PIE-R1002 PUBLIC_PARAMETERS_TYPE
payload_missing PIE-R1001 PUBLIC_PAYLOAD_REQUIRED
payload_type_mismatch PIE-R1002 PUBLIC_PAYLOAD_TYPE
physical_source_missing PIE-R1003 MYSQL_ZERO_SOURCE_ROUTE
premise_missing PIE-R1001 MYSQL_DEPLOYMENT_PREMISE_REQUIRED POSTGRES_ADBC_DEPLOYMENT_PREMISE_REQUIRED POSTGRES_DEPLOYMENT_PREMISE_REQUIRED PUBLIC_PREMISE_REQUIRED
premise_scope_mismatch PIE-R1002 PIE-R2007 PIE-R3999 MYSQL_DEPLOYMENT_PREMISE_SCOPE POSTGRES_ADBC_DEPLOYMENT_PREMISE_SCOPE POSTGRES_DEPLOYMENT_PREMISE_SCOPE
premise_type_mismatch PIE-R1002 PUBLIC_PREMISE_TYPE
premise_verify_not_admitted PIE-R1002 PREMISE_VERIFY_KEYS
publication_argument_mismatch PIE-R1002 PUBLIC_PUBLICATION_ARGUMENT
purpose_missing PIE-R1001 PUBLIC_PURPOSE_REQUIRED
purpose_not_admitted PIE-R1002 PIE-R1009 ACCEPTANCE_PURPOSE
pyarrow_missing PIE-R2001 ARROW_DEPENDENCY_MISSING
pyarrow_version_mismatch PIE-R1009 PIE-R2002 PIE-R4004 ARROW_DEPENDENCY_VERSION
query_artifact_mismatch PIE-R1002 EXECUTION_ARTIFACT
query_missing PIE-R1001 PUBLIC_QUERY_REQUIRED
query_route_mismatch PIE-R1003 COMPILED_EXECUTION_ROUTE
query_type_mismatch PIE-R1002 PUBLIC_QUERY_TYPE
recovery_collection_not_admitted PIE-R1004 PUBLIC_R2_COLLECTION
recovery_form_not_admitted PIE-R1004 PUBLIC_R2_UNQUALIFIED_FORM
recovery_group_key_not_admitted PIE-R1004 PUBLIC_R2_COMPUTED_GROUP_KEY
recovery_order_key_not_admitted PIE-R1004 PUBLIC_R2_ORDER_KEY
recovery_paired_form_not_admitted PIE-R1004 PUBLIC_R2_PAIRED_FORM
recovery_source_closure_mismatch PIE-R1004 PUBLIC_R2_SOURCE_CLOSURE
recovery_source_order_mismatch PIE-R1004 PUBLIC_R2_SOURCE_ORDER
recovery_statement_time_not_admitted PIE-R1004 PUBLIC_R2_STATEMENT_SNAPSHOT
recovery_table_function_not_admitted PIE-R1004 PUBLIC_R2_TABLE_FUNCTION_COORDINATE_BASIS
recovery_trust_mismatch PIE-R1008 PUBLIC_R2_TRUST
recovery_values_not_admitted PIE-R1004 PUBLIC_R2_VALUES_COORDINATE_BASIS
refinement_comparison_not_admitted PIE-R1004 REFINEMENT_COMPARISON_DOMAIN
refinement_lateral_join_not_admitted PIE-R1004 REFINEMENT_LATERAL_JOIN
refinement_relation_read_not_admitted PIE-R1004 REFINEMENT_EXPRESSION_BLOCK_READ
refinement_resource_limit_exceeded PIE-R1004 REFINEMENT_RESOURCE_LIMIT
refinement_sql_not_admitted PIE-R1004 REFINEMENT_NATIVE_SQL
register_operation_mismatch PIE-R1002 PUBLIC_REGISTER_OPERATION
relay_collection_not_admitted PIE-R1004 COLLECTION_ENTRY
request_not_admitted PIE-R1002 EXECUTION_REQUEST
resource_limit_exceeded PIE-R3004 EXECUTION_RESOURCE_LIMIT
result_metadata_mismatch PIE-R3005 PIE-R3999 EXECUTION_METADATA
result_null_found PIE-R3005 NULL
result_value_mismatch PIE-R3005 DUCKDB_RESULT_CHECK SQLITE_RESULT_CHECK
result_value_out_of_range PIE-R3005 VALUE_DOMAIN
result_width_limit_exceeded PIE-R1004 LIMIT
route_dialect_mismatch PIE-R1003 EXECUTION_TARGET
route_missing PIE-R1001 PUBLIC_ROUTE_REQUIRED
route_not_admitted PIE-R1003 PUBLIC_ROUTE_UNAVAILABLE
route_type_mismatch PIE-R1002 PUBLIC_ROUTE_TYPE
saved_batch_mismatch PIE-R1002 PUBLIC_SAVED_BATCH
saved_binding_limit_exceeded PIE-R1009 BINDING_VECTOR_SIZE
saved_binding_mismatch PIE-R1009 BINDING_VECTOR
seconds_missing PIE-R1001 PUBLIC_SECONDS_REQUIRED
seconds_out_of_range PIE-R1002 PIE-R1009 ACCEPTANCE_BOUND
server_version_mismatch PIE-R2005 PIE-R3999 EXECUTION_TARGET_VERSION MYSQL_SERVER_VERSION POSTGRES_ADBC_SERVER_VERSION
session_account_mismatch PIE-R3999 MYSQL_SESSION_ACCOUNT
session_connection_mismatch PIE-R2006 EXECUTION_CONNECTION POSTGRES_ADBC_CONNECTION_IDENTITY
session_context_mismatch PIE-R2006 PIE-R3999 EXECUTION_CONTEXT MYSQL_NATIVE_CONTEXT POSTGRES_ADBC_NATIVE_CONTEXT POSTGRES_SOURCE_NATIVE_CONTEXT
session_setting_mismatch PIE-R2006 DUCKDB_SESSION_CONTEXT SQLITE_SESSION_CONTEXT
sink_budget_limit_exceeded PIE-R1002 SINK_BUDGET
sink_budget_mismatch PIE-R1002 REFERENCE_SINK_BUDGET
sink_budget_missing PIE-R1001 REFERENCE_SINK_BUDGET
sink_contract_mismatch PIE-R1002 SINK_CONTRACT
sink_epoch_mismatch PIE-R1002 REFERENCE_SINK_EPOCH
sink_epoch_missing PIE-R1001 REFERENCE_SINK_EPOCH
sink_identity_mismatch PIE-R1002 REFERENCE_SINK_IDENTITY SINK_IDENTITY
sink_identity_missing PIE-R1001 REFERENCE_SINK_IDENTITY
sink_namespace_mismatch PIE-R1002 REFERENCE_SINK_NAMESPACE
sink_namespace_missing PIE-R1001 REFERENCE_SINK_NAMESPACE
sink_open_conflict PIE-R1009 SINK_IN_PROCESS
sink_retention_mismatch PIE-R1002 REFERENCE_SINK_RETENTION
sink_retention_missing PIE-R1001 REFERENCE_SINK_RETENTION
sink_root_mismatch PIE-R1002 REFERENCE_SINK_ROOT
sink_root_missing PIE-R1001 REFERENCE_SINK_ROOT
sink_settings_mismatch PIE-R1002 SINK_SETTINGS
slot_count_mismatch PIE-R1006 BINDING_SLOTS
slot_value_mismatch PIE-R1006 BINDING_VALUE
slot_value_out_of_range PIE-R1004 BINDING_INVALID
source_catalog_missing PIE-R2007 PIE-R3999 MYSQL_SOURCE_METADATA_REQUIRED POSTGRES_SOURCE_CATALOG_REQUIRED
source_collation_not_admitted PIE-R2007 POSTGRES_SOURCE_COLLATION_NOT_QUALIFIED
source_column_type_mismatch PIE-R2007 POSTGRES_SOURCE_COLUMN_TYPE
source_columns_mismatch PIE-R2007 SQLITE_SOURCE_COLUMNS
source_context_missing PIE-R2007 POSTGRES_SOURCE_CONTEXT_REQUIRED
source_encoding_mismatch PIE-R2007 POSTGRES_SOURCE_ENCODING
source_engine_not_admitted PIE-R3999 MYSQL_SOURCE_ENGINE
source_generated_column_not_admitted PIE-R2007 MYSQL_SOURCE_READ_TIME_GENERATED
source_integrity_failed PIE-R2007 SQLITE_SOURCE_INTEGRITY
source_key_duplicate PIE-R1002 PIE-R2007 DUCKDB_ARROW_UNIQUE MYSQL_SOURCE_UNIQUE POSTGRES_SOURCE_UNIQUE SQLITE_SOURCE_UNIQUE
source_null_found PIE-R1002 PIE-R2007 DUCKDB_ARROW_NULL SQLITE_SOURCE_NULL
source_object_mismatch PIE-R2007 SQLITE_SOURCE_OBJECT
source_premise_missing PIE-R2007 POSTGRES_SOURCE_PREMISE_REQUIRED
source_profile_missing PIE-R2007 POSTGRES_SOURCE_PROFILE_REQUIRED
source_relation_not_admitted PIE-R2007 POSTGRES_SOURCE_NOT_QUALIFIED
source_resource_limit_exceeded PIE-R3004 POSTGRES_SOURCE_RESOURCE_LIMIT
source_row_limit_exceeded PIE-R3004 SQLITE_SOURCE_LIMIT
source_row_security_not_admitted PIE-R2007 POSTGRES_SOURCE_RLS_NOT_QUALIFIED
source_schema_mismatch PIE-R1002 DUCKDB_ARROW_SCHEMA
source_temporal_storage_mismatch PIE-R2007 MYSQL_SOURCE_TEMPORAL_UUID_QUALIFICATION POSTGRES_SOURCE_TEMPORAL_UUID_QUALIFICATION
source_type_io_not_admitted PIE-R2007 POSTGRES_SOURCE_TYPE_IO_NOT_QUALIFIED
source_type_not_admitted PIE-R2007 POSTGRES_SOURCE_TYPE_NOT_QUALIFIED
source_value_out_of_range PIE-R1002 PIE-R2007 DUCKDB_ARROW_VALUES SQLITE_SOURCE_VALUES
table_function_not_admitted PIE-R1003 MYSQL_TABLE_FUNCTION_ROUTE
temporary_table_memory_limit_exceeded PIE-R3003
transaction_mismatch PIE-R2006 POSTGRES_ADBC_TRANSACTION_CHANGED POSTGRES_TRANSACTION_CHANGED
transaction_missing PIE-R2006 POSTGRES_ADBC_TRANSACTION_UNESTABLISHED POSTGRES_TRANSACTION_NOT_ESTABLISHED
transaction_status_mismatch PIE-R2006 POSTGRES_ADBC_INITIAL_TRANSACTION POSTGRES_ADBC_TRANSACTION_STATUS POSTGRES_TRANSACTION_STATUS
trust_input_missing PIE-R1001 PUBLIC_TRUST_INPUT_REQUIRED
trust_input_type_mismatch PIE-R1002 PUBLIC_TRUST_INPUT_TYPE
values_missing PIE-R1001 PUBLIC_VALUES_REQUIRED
values_type_mismatch PIE-R1002 PUBLIC_VALUES_TYPE
view_call_not_admitted PIE-R2007 MYSQL_VIEW_UNQUALIFIED_CALL POSTGRES_SOURCE_CALLABLE_NOT_QUALIFIED
view_computed_column_not_admitted PIE-R2007 MYSQL_VIEW_COMPUTED_COLUMN
view_cycle_found PIE-R2007 PIE-R3999 MYSQL_VIEW_DEPENDENCY_CYCLE POSTGRES_SOURCE_CYCLE_OR_DEPTH
view_definition_limit_exceeded PIE-R3004 MYSQL_VIEW_DEFINITION_SIZE
view_edge_limit_exceeded PIE-R3004 MYSQL_VIEW_EDGE_LIMIT
view_expression_not_admitted PIE-R2007 POSTGRES_SOURCE_NODE_NOT_QUALIFIED
view_lexical_context_mismatch PIE-R2007 MYSQL_VIEW_LEXICAL_CONTEXT
view_nesting_limit_exceeded PIE-R2007 MYSQL_VIEW_NESTING
view_object_limit_exceeded PIE-R3004 MYSQL_VIEW_OBJECT_LIMIT
view_resource_limit_exceeded PIE-R3004 MYSQL_VIEW_RESOURCE_LIMIT
view_security_limit_exceeded PIE-R3004 MYSQL_VIEW_SECURITY_LIMIT
view_token_limit_exceeded PIE-R3004 MYSQL_VIEW_TOKEN_LIMIT
workspace_budget_mismatch PIE-R1002 PUBLIC_WORKSPACE_BUDGET
workspace_budget_missing PIE-R1001 PUBLIC_WORKSPACE_BUDGET
workspace_engine_mismatch PIE-R1009 WORKSPACE_PROFILE_SQLITE
workspace_identity_mismatch PIE-R1002 PUBLIC_WORKSPACE_IDENTITY
workspace_identity_missing PIE-R1001 PUBLIC_WORKSPACE_IDENTITY
workspace_open_conflict PIE-R1009 WORKSPACE_IN_PROCESS
workspace_platform_mismatch PIE-R1009 WORKSPACE_PROFILE_PLATFORM
workspace_reference_mismatch PIE-R1002 PUBLIC_WORKSPACE_REFERENCE
workspace_root_mismatch PIE-R1002 PUBLIC_WORKSPACE_ROOT
workspace_root_missing PIE-R1001 PUBLIC_WORKSPACE_ROOT
";

/// The registry (`pietto_diag::details`) holds exactly the words and codes of [`RUN_WORDS`], and
/// each label has its word under each of them.
#[test]
fn test_the_registry_holds_the_run_time_words_with_their_codes() {
    use std::collections::BTreeSet;
    let mut words = vec![];
    let mut labels = BTreeSet::new();
    for line in RUN_WORDS.lines() {
        let mut items = line.split(' ');
        let word = items.next().unwrap_or_default();
        let (codes, of): (Vec<&str>, Vec<&str>) = items.partition(|item| item.starts_with("PIE-R"));
        for (label, code) in of.iter().flat_map(|l| codes.iter().map(move |c| (l, c))) {
            let shown = errors::project(code, label);
            assert_eq!(shown.split(':').next(), Some(word), "{code} {label}");
        }
        labels.extend(of.iter().map(|label| (*label, word)));
        words.push((word, codes));
    }
    let registered: Vec<(&str, Vec<&str>)> = (pietto_diag::details::WORDS.iter())
        .filter(|entry| !entry.run.is_empty())
        .map(|entry| (entry.word, entry.run.to_vec()))
        .collect();
    assert_eq!(words, registered);
    let tables: BTreeSet<(&str, &str)> = (errors::_PUBLIC_WORDS.iter().copied())
        .chain((errors::_PUBLIC_WORDS_BY_CODE.iter()).map(|(label, _, word)| (*label, *word)))
        .chain([("SQLITE_ERRORCODE_1", "engine_call_failed")])
        .collect();
    assert_eq!(labels, tables);
    // The code tables give no label a code that its word does not have.
    for (label, code) in [errors::_REQUEST, errors::_BUNDLE, errors::_ATTEMPT].concat() {
        let word = errors::project(code, label);
        assert!(
            word.starts_with("internal_")
                || words.iter().any(|(w, c)| *w == word && c.contains(&code)),
            "{code} {label}: {word}"
        );
    }
}

/// One projection at the public entry: a label's word, with its parameters, `internal_*` for a
/// label without one, and a public word as it is.
#[test]
fn test_a_private_label_becomes_one_public_word() {
    for (code, label, word) in [
        (
            "PIE-R1006",
            "BINDING_VALUE:3:Int",
            "slot_value_mismatch:3:Int",
        ),
        ("PIE-R3003", "SQLITE_ERRORCODE_9", "engine_call_failed:9"),
        ("PIE-R1004", "LIMIT", "result_width_limit_exceeded"),
        ("PIE-R3004", "LIMIT", "batch_limit_exceeded"),
        (
            "PIE-R1008",
            "COMPILED_GENERATED_NAME",
            "internal_compiled_generated_name",
        ),
        (
            "PIE-R1004",
            "EXECUTION_REALIZATION_NOT_DELIVERED",
            "internal_lowering_not_delivered",
        ),
        (
            "PIE-R1004",
            "PUBLIC_R2_STAGE:2:Int",
            "internal_recovery_stage:2:Int",
        ),
    ] {
        let shown = errors::failure(code, Some(label), None, None, None);
        assert_eq!(shown.detail.as_deref(), Some(word), "{label}");
        assert_eq!(errors::project(code, word), word, "a word stays");
        let name = word.split(':').next().unwrap_or_default();
        assert!(pietto_diag::details::grammatical(name), "{word}");
    }
}

/// The job store's refusal keeps a public word that the store raises, and a text that is neither
/// that nor a label gives no detail.
#[test]
fn test_a_job_store_may_raise_a_public_word() {
    for (text, word) in [
        (
            "WORKSPACE_PROFILE_SQLITE",
            Some("workspace_engine_mismatch"),
        ),
        (
            "workspace_engine_mismatch",
            Some("workspace_engine_mismatch"),
        ),
        ("workspace is locked", None),
    ] {
        let error = Raised::new(
            ("pietto._project.project_job_workspace", "JobStoreError"),
            text,
        );
        let failure = errors::workspace_failure(&error);
        assert_eq!(failure.detail.as_deref(), word, "{text}");
    }
}

/// A lower-case word that is not registered is Pietto's own mistake.
#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "source_thing_missing is not registered")]
fn test_an_unregistered_public_word_is_refused_in_a_debug_build() {
    errors::project("PIE-R2007", "source_thing_missing");
}

/// Nor may a public call raise a word with a code that the registry does not give it, so each
/// refusal of a test on a debug build checks its pair.
#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "is not registered with its code")]
fn test_a_word_with_another_code_is_refused_in_a_debug_build() {
    let failure = errors::failure(
        "PIE-R1002",
        Some("PUBLIC_ACCESS_REQUIRED"),
        None,
        None,
        None,
    );
    errors::RequestRejected::new(failure);
}

/// A failure that the SQL raises by name (`json_extract('{}', 'Pietto Float overflow')`) has the
/// word of that name, and any other SQLite error its number.
#[test]
fn test_a_failure_that_the_sql_names_comes_before_the_error_code() {
    let raised = |text: &str| Raised {
        sqlite_errorcode: Some(1),
        ..Raised::new(("sqlite3", "OperationalError"), text)
    };
    for (text, word) in [
        ("bad JSON path: 'Pietto Float overflow'", "float_overflow"),
        (
            "bad JSON path: 'Pietto Float underflow: use Decimal'",
            "float_underflow",
        ),
        (
            "bad JSON path: 'Pietto Float division by zero'",
            "float_division_by_zero",
        ),
        ("bad JSON path: 'Pietto Float'", "engine_call_failed:1"),
        ("bad JSON path: 'Float overflow'", "engine_call_failed:1"),
        ("integer overflow", "int_overflow"),
    ] {
        let failure =
            errors::attempt_failure(&raised(text), Some("read"), false, true, true, false);
        assert_eq!(
            (failure.code.as_str(), failure.detail.as_deref()),
            ("PIE-R3003", Some(word)),
            "{text}"
        );
    }
}
