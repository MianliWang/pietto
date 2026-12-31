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
    let call = MYSQL_VIEW.replace("`t`.`id` AS", "rand(`t`.`id`) AS");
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
            forged.collation = "latin1_bin".into();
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
            &|_, _| true,
            std::slice::from_ref(&table),
            &[],
            &limits(),
            &mut None,
        )
        .map(drop),
        "MYSQL_VIEW_DEPENDENCY_CYCLE" => verify_closure(
            &[mysql_key()],
            &|_, _| true,
            &[object(
                mysql_key(),
                "VIEW",
                None,
                ["id", "", ""],
                Some(cycle),
            )],
            &[],
            &limits(),
            &mut None,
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
            &|_, _| true,
            std::slice::from_ref(&table),
            &[],
            &ViewLimits {
                objects: 0,
                ..limits()
            },
            &mut None,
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
            let explanation = match word {
                "MYSQL_VIEW_UNQUALIFIED_CALL" => {
                    "a view, or a generated column, that the query reads calls a function or an \
                     operator that the route does not admit: read the tables below the view, or store \
                     its rows in a table"
                }
                "MYSQL_VIEW_LEXICAL_CONTEXT" => {
                    "a view was made in a session of another character set, holds a CAST AS CHAR and was \
                     made under utf8mb4_0900_bin, or compares the text of a \
                     function with another spelling of it, which the collation of the reader decides: \
                     create or replace it after SET NAMES utf8mb4, or give that text a COLLATE"
                }
                "MYSQL_SOURCE_READ_TIME_GENERATED" => {
                    "the query, or a view that it reads, names a VIRTUAL generated column of a MySQL \
                     table, or each column of the expression of an indexed generated column that does \
                     not hold the expression's values: store the VIRTUAL column or leave it out; give \
                     the indexed one, and each CAST in it, a type that holds the value, or drop its \
                     index"
                }
                _ => entry[1],
            };
            assert_eq!(
                refusal.__str__().as_deref(),
                Some(
                    format!(
                        "{expected} {}: {explanation} (detail={}, phase=admission, cause=ViewSourceError)",
                        entry[0],
                        errors::project(expected, word)
                    )
                    .as_str()
                ),
                "{word} deadline={deadline}"
            );
        }
    }
}

/// A server of another version is named in the text of the failure on each server route, whatever
/// its code; a session that is set another way has no text of its own.
#[test]
fn another_server_version_has_one_text_on_every_route() {
    let version = "the server is not the selected route's pinned version";
    let unknown = "the attempt failed for a reason this alpha does not classify yet";
    for (label, code, text) in [
        ("EXECUTION_TARGET_VERSION", "PIE-R2005", version),
        ("POSTGRES_ADBC_SERVER_VERSION", "PIE-R3999", version),
        ("MYSQL_SERVER_VERSION", "PIE-R3999", version),
        ("POSTGRES_ADBC_NATIVE_CONTEXT", "PIE-R3999", unknown),
    ] {
        let class = ("pietto._project.project_execution", "ExecutionError");
        let raised = Raised::new(class, label);
        let refusal =
            errors::attempt_failure(&raised, Some("admission"), false, true, false, false);
        assert_eq!(refusal.code, code, "{label}");
        let shown = refusal.__str__().expect("a text");
        assert!(shown.contains(text), "{label}: {shown}");
    }
}

/// Error 3024 of a `mysql_rows` premise scan (its own `MAX_EXECUTION_TIME`, or the read
/// wait at that 10 s) is PIE-R3002 with the server's SQLSTATE and the driver's class, as
/// PostgreSQL's 57014 is, and PIE-R3001 once the deadline has passed; the same error of any other
/// statement stays PIE-R3003, whose detail names the server's own limit.
#[test]
fn test_a_mysql_premise_scan_that_its_bound_ends_is_a_statement_timeout() {
    let mut raised = Raised::new(
        ("mysql.connector.errors", "DatabaseError"),
        "3024 (HY000): Query execution was interrupted, maximum statement execution time exceeded",
    );
    raised.sqlstate = Some("HY000".to_owned());
    let limit = Some("statement_time_limit_exceeded");
    for (deadline, bound, code, detail) in [
        (false, true, "PIE-R3002", None),
        (true, true, "PIE-R3001", None),
        (false, false, "PIE-R3003", limit),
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
            (code, detail, Some("HY000"), Some("DatabaseError")),
            "deadline={deadline} bound={bound}"
        );
    }
}

/// A limit of the server that ends a statement has one word, by MySQL's error number or
/// PostgreSQL's SQLSTATE, on each server route. A number with several causes has none, and the
/// server's text, which can quote a value, never enters the message.
#[test]
fn a_limit_of_the_server_is_named_by_its_number() {
    const MYSQL: (&str, &str) = ("mysql.connector.errors", "DatabaseError");
    let refusal = |class: (&str, &str), state: &str, text: &str, connected: bool| {
        let mut raised = Raised::new(class, text);
        raised.sqlstate = Some(state.to_owned());
        errors::attempt_failure(&raised, Some("query"), false, connected, true, false)
    };
    for (number, state, word) in [
        ("1037", "HY001", Some("server_memory_limit_exceeded")),
        ("1038", "HY001", Some("sort_memory_limit_exceeded")),
        ("1104", "42000", Some("join_size_limit_exceeded")),
        ("1114", "HY000", Some("temporary_space_limit_exceeded")),
        ("1153", "08S01", Some("packet_size_limit_exceeded")),
        ("1205", "HY000", Some("lock_wait_limit_exceeded")),
        ("1226", "42000", Some("account_limit_exceeded")),
        ("1436", "HY000", Some("stack_depth_limit_exceeded")),
        ("1461", "42000", Some("prepared_statement_limit_exceeded")),
        ("3024", "HY000", Some("statement_time_limit_exceeded")),
        ("3699", "HY000", Some("matches_time_limit_exceeded")),
        ("3698", "HY000", Some("matches_stack_limit_exceeded")),
        ("3636", "HY000", Some("recursion_depth_limit_exceeded")),
        (
            "4081",
            "HY000",
            Some("global_connection_memory_limit_exceeded"),
        ),
        ("4082", "HY000", Some("connection_memory_limit_exceeded")),
        ("1053", "08S01", Some("session_missing")),
        ("3169", "HY000", Some("session_missing")),
        ("4031", "HY000", Some("session_missing")),
        // Any error of a file, and a number of the driver's own errors, which have no SQLSTATE.
        ("3", "HY000", None),
        ("10380", "HY000", None),
        ("2013", "HY000", None),
    ] {
        let text = format!("{number} ({state}): a server's text with 1038 and 'a value'");
        let got = refusal(MYSQL, state, &text, true);
        assert_eq!((&*got.code, got.detail.as_deref()), ("PIE-R3003", word));
        let shown = got.__str__().unwrap();
        assert!(!shown.contains("a value"), "{shown}");
        // MySQL's numbers are no SQLSTATE, and another driver's text is no number.
        assert_eq!(
            refusal(("psycopg", "Error"), state, &text, true).detail,
            None
        );
        assert_eq!(refusal(MYSQL, state, &text, false).detail, None);
    }
    for (state, word) in [
        ("25P03", Some("transaction_idle_limit_exceeded")),
        ("25P04", Some("transaction_time_limit_exceeded")),
        ("53100", Some("disk_space_limit_exceeded")),
        ("53200", Some("server_memory_limit_exceeded")),
        ("53400", Some("temporary_space_limit_exceeded")),
        ("54001", Some("stack_depth_limit_exceeded")),
        ("55P03", Some("lock_wait_limit_exceeded")),
        ("57P01", Some("session_missing")),
        ("57P02", Some("session_missing")),
        ("57P04", Some("session_missing")),
        ("57P05", Some("session_missing")),
        ("54000", None),
        ("53000", None),
    ] {
        for module in ["psycopg.errors", "adbc_driver_manager"] {
            let got = refusal((module, "OperationalError"), state, "1038 (HY001): x", true);
            assert_eq!((&*got.code, got.detail.as_deref()), ("PIE-R3003", word));
            assert_eq!(got.sqlstate.as_deref(), Some(state));
        }
    }
    // The statement timeout that the routes themselves set.
    for module in ["psycopg.errors", "adbc_driver_manager"] {
        let got = refusal((module, "OperationalError"), "57014", "x", true);
        assert_eq!((&*got.code, got.detail), ("PIE-R3002", None));
    }
}

/// What the store says of an argument of `recover`, of a root, of another call and of a sink is not
/// laid on the workspace. A word that has no text of its own keeps the code's.
#[test]
fn a_refusal_of_the_store_names_its_cause() {
    const CODE: &str = "absent, invalid";
    for (label, cause) in [
        ("CONTINUATION_PREDECESSOR", "checkpoint"),
        ("EXTRACTION_UNKNOWN", "saved page"),
        ("GENERATION_UNKNOWN", "generation"),
        ("JOB_UNKNOWN", "job"),
        ("PUBLISHER_BUSY", "another call uses the job"),
        ("RETENTION_EXPIRED", "retention of the reference sink"),
        ("RUNTIME_BUSY", "takes one at a time"),
        ("SINK_COMMIT_UNKNOWN", "confirm the commit of a row"),
        ("SINK_EFFECT", "8 MiB"),
        ("SINK_EXISTS", "exists already"),
        ("SINK_OBJECT", "the reference sink, not the workspace"),
        ("SINK_RETENTION_EXPIRED", "retention of the reference sink"),
        ("STREAM_BATCH_LIMIT", "16 MiB"),
        ("WORKSPACE_EXISTS", "exists already"),
        ("WORKSPACE_FORMAT", CODE),
        ("WORKSPACE_OBJECT", "too many open files"),
        ("WORKSPACE_PARENT", "nobody else can write to"),
        ("WORKSPACE_PATH", "or a doubled or trailing `/`"),
        ("WORKSPACE_PROFILE_FILESYSTEM", "ext4"),
    ] {
        let raised = Raised::new(("pietto_jobs", "JobStoreError"), label);
        let shown = errors::workspace_failure(&raised).__str__().unwrap();
        assert!(shown.starts_with("PIE-R1009"), "{shown}");
        assert!(
            shown.contains(cause) && shown.contains(CODE) == (cause == CODE),
            "{shown}"
        );
    }
}

/// Without a word of the server, a driver that lost its connection says so in a text of its own.
/// The ADBC driver's text is the server's, in the server's language, and has no word.
#[test]
fn a_broken_connection_is_a_missing_session() {
    const MYSQL: &str = "mysql.connector.errors";
    let missing = Some("session_missing");
    for (module, name, text, word) in [
        (MYSQL, "InterfaceError", "2013: Lost connection", missing),
        (MYSQL, "OperationalError", "2055: Lost connection", missing),
        (MYSQL, "OperationalError", "2006: gone away", missing),
        (
            MYSQL,
            "OperationalError",
            "MySQL Connection not available",
            missing,
        ),
        (
            MYSQL,
            "OperationalError",
            "MySQL Connection not available.",
            missing,
        ),
        (MYSQL, "InternalError", "Unread result found", None),
        (
            "psycopg",
            "OperationalError",
            "consuming input failed: eof",
            missing,
        ),
        (
            "psycopg",
            "OperationalError",
            "sending query failed: x",
            missing,
        ),
        (
            "psycopg",
            "OperationalError",
            "the connection is closed",
            missing,
        ),
        ("psycopg", "OperationalError", "error", None),
        (
            "adbc_driver_manager",
            "OperationalError",
            "FATAL: 57P01",
            None,
        ),
    ] {
        let raised = Raised::new((module, name), text);
        let refusal = |deadline, connected| {
            errors::attempt_failure(&raised, Some("query"), deadline, connected, true, false)
        };
        let got = refusal(false, true);
        assert_eq!(
            (&*got.code, got.detail.as_deref()),
            ("PIE-R3003", word),
            "{text}"
        );
        assert_eq!(
            (&*refusal(true, true).code, refusal(true, true).detail),
            ("PIE-R3001", None)
        );
        assert_eq!(
            (&*refusal(false, false).code, refusal(false, false).detail),
            ("PIE-R2004", None)
        );
    }
}

/// The waits of the MySQL driver end with the server's number 3024 but no SQLSTATE: the 10 second
/// read wait has its own word, since no setting of the server raises it, as has the same wait for
/// the attempt's second connection, and the write wait none.
#[test]
fn a_wait_of_the_mysql_driver_is_no_limit_of_the_server() {
    for (name, text, word) in [
        (
            "ReadTimeoutError",
            "3024: \n    The Read Operation timed out.",
            Some("read_wait_limit_exceeded"),
        ),
        (
            "ConnectionTimeoutError",
            "3024: \n    The Read Operation timed out.",
            Some("read_wait_limit_exceeded"),
        ),
        (
            "ConnectionTimeoutError",
            "2003: Can't connect to MySQL server on 'h:1' (timed out)",
            Some("read_wait_limit_exceeded"),
        ),
        (
            "WriteTimeoutError",
            "3024: \n    The Write Operation timed out.",
            None,
        ),
        ("OperationalError", "1205: no error of a server", None),
    ] {
        let raised = Raised::new(("mysql.connector.errors", name), text);
        for (deadline, bound, code, detail) in [
            (false, false, "PIE-R3003", word),
            (false, true, "PIE-R3002", None),
            (true, false, "PIE-R3001", None),
        ] {
            let got = errors::attempt_failure(&raised, Some("query"), deadline, true, true, bound);
            assert_eq!(
                (&*got.code, got.detail.as_deref(), got.sqlstate.as_deref()),
                (code, detail, None),
                "{name}"
            );
        }
    }
}

/// Each premise that is not proven or does not hold is PIE-R2007 with its own word on both server
/// families, and the error's text says what to change. A saved or relayed run gives the same text
/// and refuses `verify="data"`, so the text names the calls that take it.
#[test]
fn a_failed_premise_has_its_word_and_its_fix() {
    for (label, word, fix) in [
        ("NULL_UNPROVEN", "source_null_unproven", "validate it"),
        (
            "NULL_UNPROVEN",
            "source_null_unproven",
            "with execute() or check(), pass verify=\"data\"",
        ),
        ("NULL_FOUND", "source_null_found", "declare it with None"),
        (
            "KEY_UNPROVEN",
            "source_key_unproven",
            "with execute() or check(), pass verify=\"data\"",
        ),
        ("UNIQUE", "source_key_duplicate", "remove the duplicates"),
    ] {
        for family in ["POSTGRES", "MYSQL"] {
            let raised = Raised::new(
                ("pietto._project.project_execution", "ExecutionError"),
                &format!("{family}_SOURCE_{label}"),
            );
            let failure =
                errors::attempt_failure(&raised, Some("admission"), false, true, false, false);
            assert_eq!(
                (failure.code.as_str(), failure.detail.as_deref()),
                ("PIE-R2007", Some(word)),
                "{family}"
            );
            let text = failure.__str__().expect("text");
            assert!(text.contains(fix), "{text}");
        }
    }
}

/// DuckDB's own errors for a Decimal past its type or past the 128 bits that compute it.
#[test]
fn duckdb_names_a_decimal_past_its_type_or_its_128_bits() {
    let word =
        |class: &str, text: &str| errors::native_word(&Raised::new(("duckdb.duckdb", class), text));
    for (class, text) in [
        (
            "OutOfRangeException",
            "Out of Range Error: Overflow in multiplication of INT128 (1 * 2)!",
        ),
        (
            "ConversionException",
            "Conversion Error: Casting value \"1\" to type DECIMAL(2,2) failed: value is out of range!",
        ),
        (
            "ConversionException",
            "Conversion Error: BIGNUM value 2000 is out of range for type INT128",
        ),
    ] {
        assert_eq!(
            word(class, text).as_deref(),
            Some("decimal_overflow"),
            "{text}"
        );
    }
    let other = "Conversion Error: BIGNUM value 2000 is out of range for type INT64";
    assert_eq!(word("ConversionException", other), None);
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
        TARGET_CHECKED_DECIMAL_DIVISION as DECIMAL_DIVISION, TARGET_CHECKED_SIGNED64 as INT,
        TARGET_CHECKED_SIGNED64_DIVISION as INT_DIVISION, TARGET_CHECKED_TEXT_PACKET as PACKET,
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
    assert_eq!(mysql(&guard(8), &[int, underflow_of, packet]), pad);
    assert_eq!(mysql(&guard(8), &quotient), None);
    assert_eq!(mysql(&guard(1), &[packet]), None);
    assert_eq!(mysql(double, &quotient), overflow);
    assert_eq!(mysql(double, &[int]), None);
    // An `Int` `/` or `%` names its zero divisor, and not the smallest `Int` by -1 (22003).
    let (int_zero, divided) = (Some("int_division_by_zero"), ("arithmetic", INT_DIVISION));
    assert_eq!(postgres("22012", &[int, divided], false), int_zero);
    assert_eq!(postgres("22012", &[divided], true), None);
    assert_eq!(postgres("22003", &[divided], false), None);
    let float_divided = ("arithmetic", DIVISION);
    assert_eq!(mysql(&guard(5), &[int, divided, float_divided]), int_zero);
    assert_eq!(mysql(&guard(5), &quotient), None);
    assert_eq!(mysql(&guard(1), &[divided, int]), None);
    // A Decimal past its type: PostgreSQL's conversion, MySQL's error for one.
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
    // A zero divisor of a Decimal: PostgreSQL's own `div`, MySQL's guard.
    let (decimal_zero, ratio) = (
        Some("decimal_division_by_zero"),
        ("arithmetic", DECIMAL_DIVISION),
    );
    assert_eq!(
        postgres(
            "22012",
            &[ratio, wide, ("scalar_call", DECIMAL_DIVISION)],
            false
        ),
        decimal_zero
    );
    assert_eq!(postgres("22012", &[ratio, divided], false), None);
    assert_eq!(postgres("22012", &[ratio, float_divided], false), None);
    assert_eq!(postgres("22003", &[ratio], false), None);
    assert_eq!(postgres("22003", &[ratio, wide], false), past);
    assert_eq!(mysql(&guard(2), &[ratio, divided, wide]), decimal_zero);
    assert_eq!(mysql(&guard(2), &[divided, wide]), None);
}

/// DuckDB words the overflow of a Decimal sum or operation in five ways, and each has one name.
#[test]
fn a_decimal_past_its_type_has_one_name_on_duckdb() {
    let duckdb = |class: &str, text: &str| {
        errors::native_word(&Raised::new(("duckdb", class), text)).unwrap_or_default()
    };
    for text in [
        "Overflow in SUM of DECIMAL: aggregation result does not fit in DECIMAL(38)",
        "Overflow in HUGEINT addition: 9 + 9",
        "Overflow in HUGEINT multiplication: 9 * 2048",
        "Overflow in repeated aggregate state combine",
        "Overflow in multiplication of DECIMAL(38) (9 * 9). You might want to add an explicit cast",
    ] {
        let raised = format!("Out of Range Error: {text}");
        assert_eq!(duckdb("OutOfRangeException", &raised), "decimal_overflow");
        assert_eq!(duckdb("ConversionException", &raised), "");
    }
    let other = "Out of Range Error: Overflow in repeated aggregate";
    assert_eq!(duckdb("OutOfRangeException", other), "");
}

/// A Date or Timestamp outside its range is named by what its own guard raised on the target,
/// whatever the statement records and its sources compute.
#[test]
fn a_date_outside_its_range_is_named_by_its_guard() {
    use pietto_sql::sql::failures::{
        DATE_OUT_OF_RANGE, DECIMAL_MISFIT, DURATION_DIVISION_BY_ZERO, DURATION_OVERFLOW,
        INSTANT_OUT_OF_RANGE, TIMESTAMP_OUT_OF_RANGE, mysql_raised,
    };
    let server = |module: &str, state: &str, text: &str| {
        let mut raised = Raised::new((module, "DataError"), text);
        raised.sqlstate = Some(state.to_owned());
        errors::numeric_word(&raised, &[], true)
    };
    let named = Some("date_out_of_range");
    let postgres = |state: &str, text: &str| server("psycopg.errors", state, text);
    let translated = format!("ungültige Eingabesyntax für Typ timestamp: »{DATE_OUT_OF_RANGE}«");
    assert_eq!(postgres("22007", &translated), named);
    for state in ["22P02", "22007"] {
        let text = format!("invalid input syntax for type timestamp: \"{TIMESTAMP_OUT_OF_RANGE}\"");
        assert_eq!(postgres(state, &text), Some("timestamp_out_of_range"));
    }
    let numeric = |text: &str| format!("invalid input syntax for type numeric: \"{text}\"");
    assert_eq!(postgres("22P02", &numeric(DATE_OUT_OF_RANGE)), named);
    assert_eq!(
        postgres("22P02", &numeric(DURATION_OVERFLOW)),
        Some("duration_overflow")
    );
    assert_eq!(
        postgres("22P02", &numeric(DURATION_DIVISION_BY_ZERO)),
        Some("duration_division_by_zero")
    );
    let misfit = numeric(&format!("{DECIMAL_MISFIT}0/1!"));
    assert_eq!(postgres("22P02", &misfit), Some("decimal_overflow"));
    let moved = format!("invalid input syntax for type timestamp: \"{INSTANT_OUT_OF_RANGE}\"");
    assert_eq!(postgres("22007", &moved), Some("instant_out_of_range"));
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
        // The sums of `mysql_durations` begin with the number of their range.
        (
            "8223372036854775808 + (cast(greatest(least(`x`.`n`,16666666667),-(16666666667)) a",
            Some("duration_overflow"),
        ),
        (
            "8223372036854775808 - ((8223372036854775808 + <cache>(((-(1) * 1)))) - 822337203",
            Some("duration_overflow"),
        ),
        (
            "8939359512055275808 + (timestampdiff(MICROSECOND,TIMESTAMP'1000-01-01 00:00:00.0",
            Some("timestamp_out_of_range"),
        ),
        (
            "9223372036851488626 + ((to_days(`x`.`d`) - <cache>(to_days(DATE'1000-01-01'))) +",
            named,
        ),
        ("8223372036854775807 + `x`.`n`)'", None),
        ("8223372036854775808 * `x`.`n`)'", None),
    ] {
        let text = format!("1690 (22003): BIGINT value is out of range in '({sum}");
        assert_eq!(
            server("mysql.connector.errors", "22003", &text),
            word,
            "{sum}"
        );
    }
    for (sum, word) in [
        ("1 + ~(`x`.`n`))'", Some("duration_division_by_zero")),
        ("1 + ~(?))'", Some("duration_division_by_zero")),
        ("1 + <cache>(~(0)))'", Some("duration_division_by_zero")),
        ("`x`.`u` + ~(`x`.`n`))'", None),
        ("1 + `x`.`u`)'", None),
    ] {
        let text = format!("1690 (22003): BIGINT UNSIGNED value is out of range in '({sum}");
        let found = server("mysql.connector.errors", "22003", &text);
        assert_eq!(found, word, "{sum}");
    }
    let mysql = |number: u8| {
        let text = format!("1690 (22003): {}", mysql_raised(number));
        server("mysql.connector.errors", "22003", &text)
    };
    assert_eq!(
        [6, 7, 12].map(mysql),
        [named, Some("timestamp_out_of_range"), None]
    );
    let duckdb = |text: &str| {
        let class = ("duckdb", "InvalidInputException");
        errors::native_word(&Raised::new(class, &format!("Invalid Input Error: {text}")))
    };
    assert_eq!(duckdb(DATE_OUT_OF_RANGE).as_deref(), named);
    let timestamp = "Pietto Timestamp out of range: the result is outside 1000-01-01 to 9999-12-31 23:59:59.499999; filter the rows first";
    assert_eq!(duckdb(timestamp).as_deref(), Some("timestamp_out_of_range"));
    assert_eq!(
        duckdb(DURATION_OVERFLOW).as_deref(),
        Some("duration_overflow")
    );
    assert_eq!(
        duckdb(DURATION_DIVISION_BY_ZERO).as_deref(),
        Some("duration_division_by_zero")
    );
    assert_eq!(duckdb("Pietto Date out of range"), None);
}

/// The failures of a conversion between time zones, each by what its form raises on the target.
#[test]
fn a_time_zone_failure_is_named_by_its_guard() {
    use pietto_sql::sql::failures::{LOCAL_TIME_DUPLICATE, LOCAL_TIME_MISSING, mysql_raised};
    let zones = [("time_zone", "Mars/Base"), ("time_zone", "CET")];
    let server = |module: &str, state: &str, text: &str| {
        let mut raised = Raised::new((module, "DataError"), text);
        raised.sqlstate = Some(state.to_owned());
        errors::numeric_word(&raised, &zones, true)
    };
    let mysql = |failed: &str| {
        let text = format!("1690 (22003): {failed}");
        server("mysql.connector.errors", "22003", &text)
    };
    let (missing, duplicate) = (Some("local_time_missing"), Some("local_time_duplicate"));
    let unknown = Some("time_zone_missing");
    assert_eq!(
        [9, 10, 11, 12].map(|n| mysql(&mysql_raised(n))),
        [unknown, missing, duplicate, None]
    );
    for (number, word) in [
        ("9221226120055775808", Some("time_zone_out_of_range")),
        ("9221226292855775808", Some("time_zone_out_of_range")),
        ("9221226292855775807", None),
    ] {
        let sum = "BIGINT value is out of range in '(";
        let failed = format!("{sum}{number} + timestampdiff(MICROSECOND,TIMESTAMP'1970-");
        assert_eq!(mysql(&failed), word);
        assert_eq!(mysql(&format!("{sum}{number} * `t`.`n`)'")), None);
    }
    let quoted = |text: &str| format!("invalid input syntax for type timestamp: \"{text}\"");
    let postgres = |state: &str, text: &str| server("psycopg.errors", state, text);
    assert_eq!(postgres("22007", &quoted(LOCAL_TIME_MISSING)), missing);
    assert_eq!(postgres("22007", &quoted(LOCAL_TIME_DUPLICATE)), duplicate);
    // The server's words are those of its `lc_messages`, and the zone is the one that the SQL names.
    for (state, text, word) in [
        ("22023", "time zone \"Mars/Base\" not recognized", unknown),
        ("22023", "Zeitzone »Mars/Base« nicht erkannt", unknown),
        ("22023", "Zeitzone »Europe/Brussels« nicht erkannt", unknown),
        ("22023", "time zone \"Venus/Base\" not recognized", None),
        ("22000", "time zone \"Mars/Base\" not recognized", None),
    ] {
        assert_eq!(postgres(state, text), word, "{state} {text}");
    }
    let duckdb = |text: &str| {
        let class = ("duckdb", "InvalidInputException");
        errors::native_word(&Raised::new(class, &format!("Invalid Input Error: {text}")))
    };
    assert_eq!(duckdb(LOCAL_TIME_MISSING).as_deref(), missing);
    assert_eq!(duckdb(LOCAL_TIME_DUPLICATE).as_deref(), duplicate);
}

/// The SQL reads a `BIGINT UNSIGNED` as `-(-x)`, which fails above the greatest Int; any other Int
/// operation has no word.
#[test]
fn an_unsigned_value_above_the_greatest_int_is_an_overflow() {
    let mysql = |quoted: &str| {
        let text = format!("1690 (22003): BIGINT value is out of range in '{quoted}'");
        errors::numeric_word(
            &Raised::new(("mysql.connector.errors", "DataError"), &text),
            &[],
            false,
        )
    };
    for quoted in [
        "-(`shop`.`t`.`owner`)",
        "-(-(`shop`.`t`.`owner`))",
        "-(max(`shop`.`t`.`owner`))",
    ] {
        assert_eq!(mysql(quoted), Some("int_overflow"), "{quoted}");
    }
    assert_eq!(mysql("(`shop`.`t`.`s` + 1)"), None);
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
            verify: pietto_execution::py::Value::Str("trust".into()),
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
account_limit_exceeded PIE-R3003
ambient_connection_profile_conflict PIE-R2003 EXECUTION_AMBIENT_CONNECTION_PROFILE
batch_limit_exceeded PIE-R1009 PIE-R3004 LIMIT REFINEMENT_BATCH_LIMIT
batch_rows_out_of_range PIE-R1009 ACCEPTANCE_BATCH_ROWS
bundle_compatibility_mismatch PIE-R1008 PIE-R1009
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
checkpoint_mismatch PIE-R1009 CONTINUATION_PREDECESSOR
checkpoint_missing PIE-R1001 PUBLIC_CHECKPOINT_REQUIRED
checkpoint_type_mismatch PIE-R1002 PUBLIC_CHECKPOINT
checks_missing PIE-R1001
checks_type_mismatch PIE-R1002
closed_batch_not_admitted PIE-R4002 INTEROP_CLOSED PUBLIC_BATCH_CLOSED
closing_missing PIE-R1001 PUBLIC_CLOSING_REQUIRED
code_identity_mismatch PIE-R1005 COMPILED_COMPATIBILITY
code_origin_unproven PIE-R1005 COMPILED_CODE_ORIGIN
collection_child_not_admitted PIE-R1004 COLLECTION_LEAF
collection_limit_exceeded PIE-R3003 PIE-R3004 COLLECTION_RESOURCE_LIMIT
collection_route_not_admitted PIE-R1003 COLLECTION_ROUTE
compatibility_type_mismatch PIE-R1002 PUBLIC_COMPATIBILITY
compile_argument_mismatch PIE-R1002 PUBLIC_COMPILE_ARGUMENT
compile_argument_missing PIE-R1001 PUBLIC_COMPILE_ARGUMENT
connection_memory_limit_exceeded PIE-R3003
consumer_type_mismatch PIE-R1002 PUBLIC_CONSUMER
date_out_of_range PIE-R3003
deadline_limit_exceeded PIE-R3001 EXECUTION_CANCELED EXECUTION_DEADLINE
decimal_division_by_zero PIE-R3003
decimal_overflow PIE-R3003
dependency_missing PIE-R1009 PIE-R2001 PIE-R4004 EXECUTION_DEPENDENCY_MISSING
disk_space_limit_exceeded PIE-R3003
driver_library_mismatch PIE-R1009 PIE-R2002 POSTGRES_ADBC_DRIVER_LIBRARY
driver_profile_mismatch PIE-R1009 PIE-R2002 DUCKDB_DRIVER_PROFILE POSTGRES_ADBC_DRIVER_PROFILE
duration_division_by_zero PIE-R3003
duration_overflow PIE-R3003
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
global_connection_memory_limit_exceeded PIE-R3003
guard_resource_limit_exceeded PIE-R3004 GUARD_RESOURCE_LIMIT
handle_reuse_not_admitted PIE-R4001 EXECUTION_REUSE
instant_out_of_range PIE-R3003
int_division_by_zero PIE-R3003
int_overflow PIE-R3003 SQLITE_INTEGER_OVERFLOW
ipc_frame_mismatch PIE-R1009 IPC_FRAME
isolation_missing PIE-R1001 PUBLIC_ISOLATION_REQUIRED
isolation_not_admitted PIE-R1002 EXECUTION_ISOLATION
job_code_mismatch PIE-R1009 JOB_COMPATIBILITY
job_missing PIE-R1001 PUBLIC_JOB_REQUIRED
job_type_mismatch PIE-R1002 PUBLIC_JOB PUBLIC_JOB_TYPE
join_size_limit_exceeded PIE-R3003
limits_missing PIE-R1001 PUBLIC_LIMITS_REQUIRED
limits_not_admitted PIE-R1002 EXECUTION_LIMITS
limits_type_mismatch PIE-R1002 PUBLIC_LIMITS_TYPE
local_disk_limit_exceeded PIE-R1009 SINK_SPACE STORE_FULL WORKSPACE_SPACE
local_time_duplicate PIE-R3003
local_time_missing PIE-R3003
lock_wait_limit_exceeded PIE-R3003
lpad_result_limit_exceeded PIE-R3003
matches_stack_limit_exceeded PIE-R3003
matches_time_limit_exceeded PIE-R3003
measure_plan_not_admitted PIE-R1004 PUBLIC_R2_MEASURE_PLAN
memory_limit_exceeded PIE-R3003
null_device_missing PIE-R3999 EXECUTION_NULL_DEVICE
operation_duplicate PIE-R1010 PUBLIC_OPERATION_DISTINCT
operation_identity_mismatch PIE-R1010 PUBLIC_OPERATION_IDENTITY
operation_missing PIE-R1001 PUBLIC_OPERATION_REQUIRED
operation_type_mismatch PIE-R1002 PUBLIC_OPERATION PUBLIC_OPERATION_TYPE
package_root_query_not_admitted PIE-R1004 PACKAGE_ROOT_ENTRY
packet_size_limit_exceeded PIE-R3003
parameter_names_mismatch PIE-R1006 BINDING_PARAMETERS
parameter_output_not_admitted PIE-R1004 MEANING_OUTPUT
parameter_value_mismatch PIE-R1006 BINDING_PARAMETER
parameters_type_mismatch PIE-R1002 PUBLIC_PARAMETERS_TYPE
payload_missing PIE-R1001 PUBLIC_PAYLOAD_REQUIRED
payload_type_mismatch PIE-R1002 PUBLIC_PAYLOAD_TYPE
physical_source_missing PIE-R1003 MYSQL_ZERO_SOURCE_ROUTE
policy_call_not_admitted PIE-R2007 POSTGRES_SOURCE_POLICY_CALL_NOT_QUALIFIED
policy_expression_not_admitted PIE-R2007 POSTGRES_SOURCE_POLICY_NODE_NOT_QUALIFIED
premise_missing PIE-R1001 MYSQL_DEPLOYMENT_PREMISE_REQUIRED POSTGRES_ADBC_DEPLOYMENT_PREMISE_REQUIRED POSTGRES_DEPLOYMENT_PREMISE_REQUIRED PUBLIC_PREMISE_REQUIRED
premise_scope_mismatch PIE-R1002 PIE-R2007 PIE-R3999 MYSQL_DEPLOYMENT_PREMISE_SCOPE POSTGRES_ADBC_DEPLOYMENT_PREMISE_SCOPE POSTGRES_DEPLOYMENT_PREMISE_SCOPE
premise_type_mismatch PIE-R1002 PUBLIC_PREMISE_TYPE
premise_verify_not_admitted PIE-R1002 PREMISE_VERIFY
prepared_statement_limit_exceeded PIE-R3003
publication_argument_mismatch PIE-R1002 PUBLIC_PUBLICATION_ARGUMENT
purpose_missing PIE-R1001 PUBLIC_PURPOSE_REQUIRED
purpose_not_admitted PIE-R1002 PIE-R1009 ACCEPTANCE_PURPOSE
pyarrow_missing PIE-R2001 ARROW_DEPENDENCY_MISSING
pyarrow_version_mismatch PIE-R1009 PIE-R2002 PIE-R4004 ARROW_DEPENDENCY_VERSION
query_artifact_mismatch PIE-R1002 EXECUTION_ARTIFACT
query_missing PIE-R1001 PUBLIC_QUERY_REQUIRED
query_route_mismatch PIE-R1003 COMPILED_EXECUTION_ROUTE
query_type_mismatch PIE-R1002 PUBLIC_QUERY_TYPE
read_wait_limit_exceeded PIE-R3003
recovery_collection_not_admitted PIE-R1004 PUBLIC_R2_COLLECTION
recovery_form_not_admitted PIE-R1004 PUBLIC_R2_UNQUALIFIED_FORM
recovery_group_key_not_admitted PIE-R1004 PUBLIC_R2_COMPUTED_GROUP_KEY
recovery_order_key_not_admitted PIE-R1004 PUBLIC_R2_ORDER_KEY
recovery_paired_form_not_admitted PIE-R1004 PUBLIC_R2_PAIRED_FORM
recovery_source_closure_mismatch PIE-R1004 PUBLIC_R2_SOURCE_CLOSURE
recovery_source_mismatch PIE-R1009 EXTRACTION_QUALIFICATION_CHANGED RECONCILIATION_EXTENT RECONCILIATION_MISMATCH RECONCILIATION_PREMATURE_END
recovery_source_order_mismatch PIE-R1004 PUBLIC_R2_SOURCE_ORDER
recovery_statement_time_not_admitted PIE-R1004 PUBLIC_R2_STATEMENT_SNAPSHOT
recovery_table_function_not_admitted PIE-R1004 PUBLIC_R2_TABLE_FUNCTION_COORDINATE_BASIS
recovery_trust_mismatch PIE-R1008 PUBLIC_R2_TRUST
recovery_values_not_admitted PIE-R1004 PUBLIC_R2_VALUES_COORDINATE_BASIS
recursion_depth_limit_exceeded PIE-R3003
refinement_comparison_not_admitted PIE-R1004 REFINEMENT_COMPARISON_DOMAIN
refinement_lateral_join_not_admitted PIE-R1004 REFINEMENT_LATERAL_JOIN
refinement_relation_read_not_admitted PIE-R1004 REFINEMENT_EXPRESSION_BLOCK_READ
refinement_resource_limit_exceeded PIE-R1004 REFINEMENT_RESOURCE_LIMIT
refinement_sql_not_admitted PIE-R1004 REFINEMENT_NATIVE_SQL REFINEMENT_WINDOW_FUNCTION
register_operation_mismatch PIE-R1002 PUBLIC_REGISTER_OPERATION
relay_collection_not_admitted PIE-R1004 COLLECTION_ENTRY
request_not_admitted PIE-R1002 EXECUTION_REQUEST
resource_limit_exceeded PIE-R3004 EXECUTION_RESOURCE_LIMIT REFINEMENT_RESOURCE_LIMIT
resources_mismatch PIE-R1002
resources_not_admitted PIE-R1002
resources_out_of_range PIE-R1002
result_metadata_mismatch PIE-R3005 PIE-R3999 EXECUTION_METADATA REFINEMENT_METADATA
result_null_found PIE-R3005 NULL REFINEMENT_NULL_COORDINATE
result_value_mismatch PIE-R3005 DUCKDB_RESULT_CHECK SQLITE_RESULT_CHECK
result_value_out_of_range PIE-R3005 REFINEMENT_COORDINATE_DOMAIN VALUE_DOMAIN
result_width_limit_exceeded PIE-R1004 LIMIT
route_dialect_mismatch PIE-R1003 EXECUTION_TARGET
route_missing PIE-R1001 PUBLIC_ROUTE_REQUIRED
route_not_admitted PIE-R1003 PUBLIC_ROUTE_UNAVAILABLE
route_type_mismatch PIE-R1002 PUBLIC_ROUTE_TYPE
samples_out_of_range PIE-R1002
saved_attempt_limit_exceeded PIE-R1009 GENERATION_ATTEMPT_LIMIT
saved_batch_limit_exceeded PIE-R1009 GENERATION_CHUNK_LIMIT
saved_batch_mismatch PIE-R1002 PUBLIC_SAVED_BATCH
saved_binding_limit_exceeded PIE-R1009 BINDING_VECTOR_SIZE
saved_binding_mismatch PIE-R1009 BINDING_VECTOR
saved_page_missing PIE-R1009 EXTRACTION_UNKNOWN
saved_size_limit_exceeded PIE-R1009 RUNTIME_ALLOWANCE
seconds_missing PIE-R1001 PUBLIC_SECONDS_REQUIRED
seconds_out_of_range PIE-R1002 PIE-R1009 ACCEPTANCE_BOUND
server_memory_limit_exceeded PIE-R3003
server_version_mismatch PIE-R2005 PIE-R3999 EXECUTION_TARGET_VERSION MYSQL_SERVER_VERSION POSTGRES_ADBC_SERVER_VERSION
session_account_mismatch PIE-R3999 MYSQL_SESSION_ACCOUNT
session_connection_mismatch PIE-R2006 EXECUTION_CONNECTION POSTGRES_ADBC_CONNECTION_IDENTITY
session_context_mismatch PIE-R2006 PIE-R3999 EXECUTION_CONTEXT MYSQL_NATIVE_CONTEXT POSTGRES_ADBC_NATIVE_CONTEXT POSTGRES_SOURCE_NATIVE_CONTEXT
session_missing PIE-R3003 MYSQL_SESSION_MISSING
session_setting_mismatch PIE-R2006 DUCKDB_SESSION_CONTEXT SQLITE_SESSION_CONTEXT
sink_budget_limit_exceeded PIE-R1002 SINK_BUDGET
sink_budget_mismatch PIE-R1002 REFERENCE_SINK_BUDGET
sink_budget_missing PIE-R1001 REFERENCE_SINK_BUDGET
sink_budget_out_of_range PIE-R1002 SINK_BUDGET_BOUND
sink_contract_mismatch PIE-R1002 SINK_CONTRACT
sink_epoch_mismatch PIE-R1002 REFERENCE_SINK_EPOCH
sink_epoch_missing PIE-R1001 REFERENCE_SINK_EPOCH
sink_identity_mismatch PIE-R1002 REFERENCE_SINK_IDENTITY SINK_IDENTITY
sink_identity_missing PIE-R1001 REFERENCE_SINK_IDENTITY
sink_in_use_conflict PIE-R1002 SINK_BUSY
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
sort_memory_limit_exceeded PIE-R3003
source_catalog_missing PIE-R2007 PIE-R3999 MYSQL_SOURCE_METADATA_REQUIRED POSTGRES_SOURCE_CATALOG_REQUIRED
source_collation_mismatch PIE-R2007 GUARD_SOURCE_COLLATION MYSQL_SOURCE_COLLATION_MISMATCH POSTGRES_SOURCE_COLLATION_MISMATCH SOURCE_COLLATION
source_collation_not_admitted PIE-R2007 POSTGRES_SOURCE_COLLATION_NOT_QUALIFIED
source_column_missing PIE-R1002 PIE-R2007 DUCKDB_ARROW_COLUMN_MISSING MYSQL_SOURCE_COLUMN_MISSING POSTGRES_SOURCE_COLUMN_MISSING SQLITE_SOURCE_COLUMN_MISSING
source_column_type_mismatch PIE-R1002 PIE-R2007 DUCKDB_ARROW_COLUMN_TYPE MYSQL_SOURCE_COLUMN_TYPE POSTGRES_SOURCE_COLUMN_TYPE SQLITE_SOURCE_COLUMN_TYPE
source_columns_mismatch PIE-R2007 SQLITE_SOURCE_COLUMNS
source_context_missing PIE-R2007 POSTGRES_SOURCE_CONTEXT_REQUIRED
source_encoding_mismatch PIE-R2007 POSTGRES_SOURCE_ENCODING
source_engine_not_admitted PIE-R3999 MYSQL_SOURCE_ENGINE
source_enum_labels_mismatch PIE-R2007 MYSQL_SOURCE_ENUM_LABELS POSTGRES_SOURCE_ENUM_LABELS
source_generated_column_not_admitted PIE-R2007 MYSQL_SOURCE_READ_TIME_GENERATED
source_integrity_failed PIE-R2007 SQLITE_SOURCE_INTEGRITY
source_key_duplicate PIE-R2007 DUCKDB_SOURCE_UNIQUE MYSQL_SOURCE_UNIQUE POSTGRES_SOURCE_UNIQUE SQLITE_SOURCE_UNIQUE
source_key_unproven PIE-R2007 MYSQL_SOURCE_KEY_UNPROVEN POSTGRES_SOURCE_KEY_UNPROVEN
source_null_found PIE-R1002 PIE-R2007 DUCKDB_ARROW_NULL DUCKDB_SOURCE_NULL MYSQL_SOURCE_NULL_FOUND POSTGRES_SOURCE_NULL_FOUND SQLITE_SOURCE_NULL
source_null_unproven PIE-R2007 MYSQL_SOURCE_NULL_UNPROVEN POSTGRES_SOURCE_NULL_UNPROVEN
source_object_mismatch PIE-R2007 SQLITE_SOURCE_OBJECT
source_premise_missing PIE-R2007 POSTGRES_SOURCE_PREMISE_REQUIRED
source_profile_missing PIE-R2007 POSTGRES_SOURCE_PROFILE_REQUIRED
source_relation_conflict PIE-R2007 POSTGRES_SOURCE_RELATION_CHANGED
source_relation_missing PIE-R1002 PIE-R2007 DUCKDB_ARROW_RELATION_MISSING MYSQL_SOURCE_RELATION_MISSING POSTGRES_SOURCE_RELATION_MISSING SQLITE_SOURCE_RELATION_MISSING
source_relation_not_admitted PIE-R2007 POSTGRES_SOURCE_NOT_QUALIFIED
source_resource_limit_exceeded PIE-R3004 POSTGRES_SOURCE_RESOURCE_LIMIT
source_row_limit_exceeded PIE-R3004 SQLITE_SOURCE_LIMIT
source_row_security_not_admitted PIE-R2007 POSTGRES_SOURCE_RLS_NOT_QUALIFIED
source_row_security_policy_missing PIE-R2007 POSTGRES_SOURCE_RLS_NO_POLICY
source_row_security_role_mismatch PIE-R2007 POSTGRES_SOURCE_RLS_ROLE
source_schema_mismatch PIE-R1002 DUCKDB_ARROW_SCHEMA
source_type_io_not_admitted PIE-R2007 POSTGRES_SOURCE_TYPE_IO_NOT_QUALIFIED
source_type_not_admitted PIE-R2007 POSTGRES_SOURCE_TYPE_NOT_QUALIFIED
source_value_out_of_range PIE-R1002 PIE-R2007 DUCKDB_ARROW_VALUES DUCKDB_SOURCE_VALUES SQLITE_SOURCE_VALUES
source_view_rows_missing PIE-R3003 POSTGRES_SOURCE_VIEW_NOT_POPULATED
stack_depth_limit_exceeded PIE-R3003
statement_time_limit_exceeded PIE-R3003
statement_warning_found PIE-R3003 MYSQL_SCAN_WARNING
table_function_not_admitted PIE-R1003 MYSQL_TABLE_FUNCTION_ROUTE
temporary_space_limit_exceeded PIE-R3003
temporary_table_memory_limit_exceeded PIE-R3003
time_zone_missing PIE-R2006 PIE-R3003 EXECUTION_TIME_ZONE
time_zone_out_of_range PIE-R3003
timestamp_out_of_range PIE-R3003
transaction_idle_limit_exceeded PIE-R3003
transaction_mismatch PIE-R2006 POSTGRES_ADBC_TRANSACTION_CHANGED POSTGRES_TRANSACTION_CHANGED
transaction_missing PIE-R2006 POSTGRES_ADBC_TRANSACTION_UNESTABLISHED POSTGRES_TRANSACTION_NOT_ESTABLISHED
transaction_status_mismatch PIE-R2006 POSTGRES_ADBC_INITIAL_TRANSACTION POSTGRES_ADBC_TRANSACTION_STATUS POSTGRES_TRANSACTION_STATUS
transaction_time_limit_exceeded PIE-R3003
trust_input_missing PIE-R1001 PUBLIC_TRUST_INPUT_REQUIRED
trust_input_type_mismatch PIE-R1002 PUBLIC_TRUST_INPUT_TYPE
values_missing PIE-R1001 PUBLIC_VALUES_REQUIRED
values_type_mismatch PIE-R1002 PUBLIC_VALUES_TYPE
view_call_not_admitted PIE-R2007 MYSQL_SOURCE_VIEW_CALL MYSQL_VIEW_UNQUALIFIED_CALL POSTGRES_SOURCE_CALLABLE_NOT_QUALIFIED SQLITE_SOURCE_VIEW_CALL
view_computed_column_not_admitted PIE-R2007 MYSQL_SOURCE_VIEW_COMPUTED_COLUMN MYSQL_VIEW_COMPUTED_COLUMN
view_cycle_found PIE-R2007 PIE-R3999 MYSQL_VIEW_DEPENDENCY_CYCLE POSTGRES_SOURCE_CYCLE_OR_DEPTH
view_definition_limit_exceeded PIE-R3004 MYSQL_VIEW_DEFINITION_SIZE
view_edge_limit_exceeded PIE-R3004 MYSQL_VIEW_EDGE_LIMIT
view_expression_not_admitted PIE-R2007 MYSQL_SOURCE_VIEW_EXPRESSION MYSQL_VIEW_COMMENT_OR_CONTROL MYSQL_VIEW_DERIVED_ALIAS MYSQL_VIEW_IDENTIFIER MYSQL_VIEW_NUMERIC_TOKEN MYSQL_VIEW_QUALIFICATION MYSQL_VIEW_SYNTAX MYSQL_VIEW_TOKEN MYSQL_VIEW_TRAILING_SYNTAX POSTGRES_SOURCE_NODE_NOT_QUALIFIED SQLITE_SOURCE_VIEW_EXPRESSION
view_lexical_context_mismatch PIE-R2007 MYSQL_VIEW_LEXICAL_CONTEXT
view_nesting_limit_exceeded PIE-R2007 MYSQL_VIEW_NESTING
view_object_limit_exceeded PIE-R3004 MYSQL_VIEW_OBJECT_LIMIT
view_read_twice_not_admitted PIE-R2007 MYSQL_SOURCE_VIEW_READ_TWICE POSTGRES_SOURCE_VIEW_READ_TWICE
view_resource_limit_exceeded PIE-R3004 MYSQL_VIEW_RESOURCE_LIMIT SQLITE_SOURCE_VIEW_BYTES
view_security_limit_exceeded PIE-R3004 MYSQL_VIEW_SECURITY_LIMIT
view_token_limit_exceeded PIE-R3004 MYSQL_VIEW_TOKEN_LIMIT
workspace_budget_limit_exceeded PIE-R1009 WORKSPACE_BUDGET
workspace_budget_mismatch PIE-R1002 PUBLIC_WORKSPACE_BUDGET
workspace_budget_missing PIE-R1001 PUBLIC_WORKSPACE_BUDGET
workspace_budget_out_of_range PIE-R1009 WORKSPACE_BUDGET_BOUND
workspace_engine_mismatch PIE-R1009 WORKSPACE_PROFILE_SQLITE
workspace_identity_mismatch PIE-R1002 PUBLIC_WORKSPACE_IDENTITY
workspace_identity_missing PIE-R1001 PUBLIC_WORKSPACE_IDENTITY
workspace_open_conflict PIE-R1009 WORKSPACE_IN_PROCESS
workspace_platform_mismatch PIE-R1009 WORKSPACE_PROFILE_PLATFORM
workspace_record_limit_exceeded PIE-R1009 STORE_LIMIT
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

/// A failure of the sink names the sink, and a full generation what to change in the call: neither
/// lays it on the workspace.
#[test]
fn a_failure_names_what_it_is_about() {
    let error = |label| {
        Raised::new(
            ("pietto._project.project_job_workspace", "JobStoreError"),
            label,
        )
    };
    let blamed = "the saved-result workspace is absent";
    for label in [
        "SINK_BUDGET",
        "SINK_BUSY",
        "SINK_IN_PROCESS",
        "SINK_IO",
        "SINK_RETIRED",
        "SINK_SCHEMA",
        "SINK_SETTINGS",
    ] {
        let text = errors::sink_failure(&error(label)).__str__().expect("text");
        assert!(text.contains("the reference sink"), "{text}");
        assert!(!text.contains(blamed), "{text}");
    }
    let text = |label| errors::workspace_failure(&error(label)).__str__();
    let batches = text("GENERATION_CHUNK_LIMIT").expect("text");
    assert!(batches.contains("larger batch_rows"), "{batches}");
    let attempts = text("GENERATION_ATTEMPT_LIMIT").expect("text");
    assert!(attempts.contains("a new save"), "{attempts}");
    let waits = text("RUNTIME_CLOSE_UNJOINED").expect("text");
    assert!(waits.contains("call its close() again"), "{waits}");
    let size = text("RUNTIME_ALLOWANCE").expect("text");
    assert!(size.contains("recover() goes on if"), "{size}");
    assert!(size.contains("holds the whole result"), "{size}");
    let budget = text("WORKSPACE_BUDGET").expect("text");
    assert!(budget.contains("needs 68 MiB to begin"), "{budget}");
    // Only the read of a saved result joins batches; another batch has limits to raise.
    let result = ("pietto._project.project_result_contract", "ResultError");
    let joined = errors::workspace_failure(&Raised::new(result, "LIMIT")).raised();
    let joined = joined.__str__().expect("text");
    assert!(joined.contains("ask next() for fewer rows"), "{joined}");
    let own = errors::failure("PIE-R3004", Some("LIMIT"), None, None, None);
    let own = own.__str__().expect("text");
    assert!(!own.contains("next()"), "{own}");
    for text in [batches, attempts, waits, size, joined] {
        assert!(
            !text.contains(blamed) && !text.contains("use a new"),
            "{text}"
        );
    }
}

/// What an earlier call, another program, the time or a process that died has done to a saved result,
/// and an argument that is not the generation's own, is no fault of the workspace: the text says what
/// happened.
#[test]
fn an_ordinary_refusal_does_not_call_the_workspace_invalid() {
    let said = |label: &str| {
        let class = ("pietto._project.project_job_workspace", "JobStoreError");
        let refusal = errors::workspace_failure(&Raised::new(class, label));
        assert_eq!(refusal.code, "PIE-R1009", "{label}");
        let word = format!("internal_{}", label.to_lowercase());
        assert_eq!(refusal.detail.as_deref(), Some(&*word));
        refusal.__str__().expect("text")
    };
    let blamed = "the saved-result workspace is absent";
    for (label, happened) in [
        ("ACCEPTANCE_EXPIRED", "a new operation and more seconds"),
        ("ACCEPTANCE_FOREIGN_PROCESS", "another process opened"),
        ("ACCEPTANCE_ROUTE", "pass the route of the generation"),
        ("ATTEMPT_OPEN", "start a new job"),
        ("CAPTURE_UNKNOWN", "has saved a row"),
        ("CONSUMER_RELEASED", "has released the saved result"),
        ("EXTRACTION_SPECIFICATION", "source_requirements is not"),
        ("GENERATION_PUBLISHED", "is published already"),
        ("GENERATION_RETIRED", "was retired by retire_generation()"),
        ("JOB_REVISION", "changed while inspect_job() read it"),
        ("PUBLICATION_ATTEMPT_OPEN", "start a new job"),
        ("PUBLICATION_CLEANUP", "did not end COMPLETED"),
        ("PUBLICATION_DELIVERY", "did not end COMPLETED"),
        ("PUBLICATION_PRIMARY", "did not end COMPLETED"),
        ("PUBLICATION_SOURCE", "did not end COMPLETED"),
        ("PUBLICATION_TRANSACTION", "did not end COMPLETED"),
        ("PUBLISHER_FOREIGN_PROCESS", "another process opened"),
        ("REPLAY_FOREIGN_PROCESS", "another process opened"),
        ("RETENTION_RELEASED", "has released the saved result"),
        ("RUNTIME_ROUTE", "pass the route of the generation"),
        ("RUNTIME_UNIT_BOUND", "is more than 86400"),
        ("STORE_BUSY", "held the workspace's write lock"),
        ("STORE_COMMIT_UNKNOWN", "did not confirm a commit"),
        ("WORKSPACE_FOREIGN_PROCESS", "another process opened"),
        ("WORKSPACE_RETIRED", "close the reader and open it again"),
    ] {
        let text = said(label);
        assert!(text.contains(happened) && !text.contains(blamed), "{text}");
    }
    // Neither is an argument, or a call before its turn, that its records do not admit.
    for label in [
        "ACCEPTANCE_EXTENT",
        "CHECKPOINT_UNKNOWN",
        "CONSUMER_EXISTS",
        "DELIVERY_PENDING",
        "JOB_TRUST_INPUT",
        "PUBLICATION_BASIS",
        "REPLAY_CLOSED",
        "WORKSPACE_IDENTITY",
    ] {
        let text = said(label);
        assert!(
            text.contains("does not fit what the workspace holds"),
            "{text}"
        );
        assert!(!text.contains(blamed), "{text}");
    }
    // Of the public words only those of the workspace's own bytes, or of an engine or a platform
    // that is not qualified, keep the text of the code.
    let kept: Vec<_> = (pietto_diag::details::WORDS.iter())
        .map(|entry| (entry.word, entry.run))
        .filter(|(word, codes)| codes.contains(&"PIE-R1009") && !word.starts_with("bundle_"))
        .filter(|(word, _)| {
            let refusal = errors::failure("PIE-R1009", Some(word), None, None, None);
            refusal.__str__().expect("text").contains(blamed)
        })
        .map(|(word, _)| word)
        .collect();
    assert_eq!(
        kept,
        [
            "ipc_frame_mismatch",
            "workspace_engine_mismatch",
            "workspace_platform_mismatch"
        ]
    );
    // A workspace whose own records are at fault still says so.
    for label in ["CHECKPOINT_MEMBERS", "JOB_BUNDLE", "WORKSPACE_SCHEMA"] {
        assert!(said(label).contains(blamed));
    }
}

/// A file that the system does not open and a thread that it does not start have no word, and the
/// workspace can be sound: the text names both beside the faults of a workspace, and the cause tells
/// which it is.
#[cfg(unix)]
#[test]
fn a_refusal_of_the_system_is_not_only_the_workspaces() {
    use pietto_jobs::_project::project_job_workspace::JobError;
    use pietto_plan::_project::project_sql_plan::Raised as PlanRaised;
    use rustix::io::Errno;
    let thread = PlanRaised::new("RuntimeError", "can't start new thread");
    for (error, cause, named) in [
        (
            JobError::from(Errno::MFILE),
            "OSError",
            "too many open files",
        ),
        (
            JobError::from(Errno::ACCESS),
            "PermissionError",
            "without permission",
        ),
        (
            JobError::from(thread),
            "RuntimeError",
            "did not start a thread",
        ),
    ] {
        let raised = Raised::from(&error);
        for refusal in [
            errors::workspace_failure(&raised),
            errors::sink_failure(&raised),
        ] {
            let given = (
                refusal.code.as_str(),
                refusal.detail.as_deref(),
                refusal.cause.as_deref(),
            );
            assert_eq!(given, ("PIE-R1009", None, Some(cause)));
            let text = refusal.__str__().expect("text");
            assert!(
                text.contains(named) && text.contains("of the reference sink"),
                "{text}"
            );
        }
    }
}

/// A budget outside its bounds is a cause of its own: nothing is full, and nothing is created.
#[cfg(unix)]
#[test]
fn a_budget_outside_its_bounds_has_its_own_word() {
    use std::os::unix::fs::DirBuilderExt;

    use pietto_execution::execution::_reference_sink::create_reference_sink;
    use pietto_execution::execution::_workspace::create_workspace;
    use pietto_execution::py::Value;
    // The parent must be private even when the runner shares its temporary directory.
    let parent = super::test_execution_nested_relations_admission::scratch("budget");
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(&parent)
        .expect("private parent");
    let root = parent
        .canonicalize()
        .expect("canonical parent")
        .join("store");
    let s = |text: &str| Value::Str(pyvalue::PyStr::from(text));
    let int = |n: i64| Value::Int(n.into());
    let path = s(root.to_str().expect("UTF-8"));
    for budget in [8 * 1024 * 1024 - 1, 4 * 1024 * 1024 * 1024 + 1] {
        let workspace = create_workspace(&path, &int(budget)).expect_err("refused");
        let text = workspace.failure.__str__().expect("text");
        assert!(text.contains("from 8 MiB to 4 GiB"), "{text}");
        assert!(!text.contains("larger budget"), "{text}");
        let busy = Value::Float(5.0);
        let sink = create_reference_sink(&path, &s("ns"), &int(1), &int(60), &int(budget), &busy)
            .expect_err("refused");
        for (failure, code, word) in [
            (
                workspace.failure,
                "PIE-R1009",
                "workspace_budget_out_of_range",
            ),
            (sink.failure, "PIE-R1002", "sink_budget_out_of_range"),
        ] {
            assert_eq!(
                (failure.code.as_str(), failure.detail.as_deref()),
                (code, Some(word))
            );
        }
    }
    assert!(!root.exists());
    std::fs::remove_dir(parent).expect("empty parent");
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
        (
            "bad JSON path: 'Pietto Date out of range: the result is outside 1000-01-01 to 9999-12-31; filter the rows first'",
            "date_out_of_range",
        ),
        (
            "bad JSON path: 'Pietto Timestamp out of range: the result is outside 1000-01-01 to 9999-12-31 23:59:59.499999; filter the rows first'",
            "timestamp_out_of_range",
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

/// The text of a failure at a bound of a list says what holds how much, in place of its code's
/// explanation; the word stays the same. A failure past the deadline is the deadline's.
#[test]
fn a_bound_of_a_list_is_explained_with_its_numbers() {
    use pietto_plan::_project::project_sql_plan::Raised as PlanRaised;
    let sentence = "a row of the result holds 2 bytes, more than batch_bytes (1): raise it";
    let raised = PlanRaised::new(
        "ExecutionError",
        &format!("COLLECTION_RESOURCE_LIMIT: {sentence}"),
    );
    let failure = |deadline| {
        errors::attempt_failure(
            &Raised::from(&raised),
            Some("check"),
            deadline,
            true,
            false,
            false,
        )
    };
    let found = failure(false);
    assert_eq!(
        (&*found.code, found.detail.as_deref()),
        ("PIE-R3004", Some("collection_limit_exceeded"))
    );
    assert_eq!(
        found.__str__().as_deref(),
        Some(&*format!(
            "PIE-R3004 RESOURCE_LIMIT: {sentence} (detail=collection_limit_exceeded, phase=check, \
             cause=ExecutionError)"
        ))
    );
    let late = failure(true);
    assert_eq!((&*late.code, late.explanation), ("PIE-R3001", None));
}
