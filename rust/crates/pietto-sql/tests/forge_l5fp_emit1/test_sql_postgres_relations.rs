//! `tests/test_sql_postgres_relations.py` (base `c32efdd`).

use pietto_diag::errors::Severity;
use pietto_ir::ir::model::ScriptIR;

use super::{
    codes, compile_at, diagnostic_naming, names, postgres, rel, relation_named, s, source_named,
    src, swapped, text, with_connector, with_filter_literal, with_first_callee,
};

const SOURCE: &str = "shape User:\n    email: Text | None\n    deleted_at: Timestamp | None\n\
source users: User = postgres.table(\"public.users\")\n";

const USER_EMAILS: &str = "table user_emails:\n    from users\n    select:\n        email\n";

fn compile(source: &str) -> ScriptIR {
    compile_at(source, "postgres-relations.pietto", false)
}

fn with_users_connector(name: Option<&str>, table: Option<&str>) -> ScriptIR {
    let script_ir = compile(&format!("{SOURCE}{USER_EMAILS}"));
    let source = source_named(&script_ir, "users");
    let bad = with_connector(&source, name, table.map(|t| vec![s(t)]));
    swapped(&script_ir, &[(src(&source), src(&bad))])
}

/// tests/test_sql_postgres_relations.py::test_unsupported_source_connector_reports_pie_b1000_without_crashing
#[test]
fn test_unsupported_source_connector_reports_pie_b1000_without_crashing() {
    let result = postgres(&with_users_connector(Some("unsupported.table"), None));
    assert!(result.artifacts.is_empty());
    let diagnostic = diagnostic_naming(&result, "user_emails");
    assert_eq!(diagnostic.code, "PIE-B1000");
    assert!(text(diagnostic).contains("postgres.table(Text)"));
}

/// tests/test_sql_postgres_relations.py::test_nul_in_source_table_name_reports_pie_b1000
#[test]
fn test_nul_in_source_table_name_reports_pie_b1000() {
    let result = postgres(&with_users_connector(None, Some("public.\0users")));
    assert!(result.artifacts.is_empty());
    assert_eq!(result.diagnostics.len(), 1);
    let diagnostic = &result.diagnostics[0];
    assert_eq!(diagnostic.code, "PIE-B1000");
    assert!(text(diagnostic).contains("identifiers must not contain NUL"));
    assert!(!text(diagnostic).contains('\0'));
}

/// tests/test_sql_postgres_relations.py::test_malformed_dotted_source_table_name_reports_pie_b1000
#[test]
fn test_malformed_dotted_source_table_name_reports_pie_b1000() {
    for table_name in ["a.b.c", ".users", "public.", "a..b"] {
        let result = postgres(&with_users_connector(None, Some(table_name)));
        assert!(result.artifacts.is_empty(), "{table_name}");
        assert_eq!(codes(&result), ["PIE-B1000"], "{table_name}");
        assert!(
            text(&result.diagnostics[0])
                .ends_with("PostgreSQL table name must be <table> or <schema>.<table>"),
            "{table_name}"
        );
    }
}

/// tests/test_sql_postgres_relations.py::test_nul_in_relation_literal_reports_pie_b1000
#[test]
fn test_nul_in_relation_literal_reports_pie_b1000() {
    let script_ir = compile(&format!(
        "{SOURCE}table matching_users:\n    from users\n    where email == \"safe\"\n    \
         select:\n        email\n"
    ));
    let relation = relation_named(&script_ir, "matching_users");
    let bad = with_filter_literal(&relation, "bad\0value");
    let result = postgres(&swapped(&script_ir, &[(rel(&relation), rel(&bad))]));
    assert!(result.artifacts.is_empty());
    assert_eq!(result.diagnostics.len(), 1);
    let diagnostic = &result.diagnostics[0];
    assert_eq!(diagnostic.code, "PIE-B1000");
    assert!(text(diagnostic).contains("string literals must not contain NUL"));
    assert!(!text(diagnostic).contains('\0'));
}

/// tests/test_sql_postgres_relations.py::test_unsupported_projection_expression_becomes_pie_b1000
#[test]
fn test_unsupported_projection_expression_becomes_pie_b1000() {
    let script_ir = compile(&format!(
        "{SOURCE}table user_emails:\n    from users\n    select:\n        \
         normalized = lower(email)\n"
    ));
    let relation = relation_named(&script_ir, "user_emails");
    let bad = with_first_callee(&relation, "unsupported", true);
    let result = postgres(&swapped(&script_ir, &[(rel(&relation), rel(&bad))]));
    assert!(result.artifacts.is_empty());
    let diagnostic = diagnostic_naming(&result, "user_emails");
    assert_eq!(diagnostic.code, "PIE-B1000");
    assert_eq!(diagnostic.severity, Severity::Error);
    assert!(text(diagnostic).contains("Unsupported PostgreSQL function call"));
}

/// tests/test_sql_postgres_relations.py::test_relation_emitter_does_not_run_frontend_or_ir_builder
///
/// The Python test forbids `parse_source`, `analyze` and `build_ir` during emission (INDEX §4
/// forbid). `emit_postgres_sql` takes only `&ScriptIR`: no source text, AST arena or semantic
/// model reaches it, so none of the three can run (type-enforced: `fn(&ScriptIR) -> SqlResult`);
/// the public half (the relation's artifact from the IR alone) runs here.
#[test]
fn test_relation_emitter_does_not_run_frontend_or_ir_builder() {
    let script_ir = compile(&format!("{SOURCE}{USER_EMAILS}"));
    let emit: fn(&ScriptIR) -> pietto_sql::sql::model::SqlResult = postgres;
    assert_eq!(names(&emit(&script_ir)), ["user_emails"]);
}

#[test]
fn single_file_distinct_keeps_its_token_and_the_projected_row() {
    let script = compile(
        "shape Row:\n    id: Int\n    n: Int | None\nsource rows: Row = postgres.table(\"rows\")\n\
         query q:\n    from rows\n    select distinct n, key = rows.id\n    order by key desc, n\n    limit 2\n",
    );
    let q = relation_named(&script, "q");
    let token = q.distinct.as_ref().unwrap();
    assert_eq!((token.line, token.column, token.end_column), (7, 12, 20));
    let result = postgres(&script);
    assert!(result.diagnostics.is_empty(), "{result:?}");
    let sql = &result.artifacts[0].sql;
    assert!(sql.starts_with("SELECT DISTINCT\n"), "{sql}");
    assert!(sql.contains("ORDER BY\n"), "{sql}");
    assert!(sql.ends_with("LIMIT 2"), "{sql}");
    for other in [
        super::mysql(&script),
        pietto_sql::sql::sqlite::emit_sqlite_sql(&script, None),
    ] {
        assert!(other.artifacts.is_empty());
        assert_eq!(codes(&other), ["PIE-B1000"]);
        assert!(text(&other.diagnostics[0]).contains(".table(Text)"));
    }
}

#[test]
fn distinct_keeps_text_and_nullable_keys_on_each_matching_connector() {
    for family in ["postgres", "mysql", "sqlite"] {
        let script = compile(&format!(
            "shape Row:\n    v: Text | None\n    b: Bool\nsource data: Row = {family}.table(\"sample\")\n\
             query q:\n    from data\n    where b\n    select distinct label = data.v, b\n    order by label desc, b\n    limit 2\n",
        ));
        let result = match family {
            "postgres" => postgres(&script),
            "mysql" => super::mysql(&script),
            _ => pietto_sql::sql::sqlite::emit_sqlite_sql(&script, None),
        };
        assert!(result.diagnostics.is_empty(), "{family}: {result:?}");
        let sql = &result.artifacts[0].sql;
        // MySQL keeps the rows apart by the bytes of `v`, whatever its collation.
        let (select, key) = match family {
            "mysql" => (
                format!("SELECT {}\n", pietto_sql::sql::mysql_render::MYSQL_HINT),
                "GROUP BY\n    `data`.`v` COLLATE utf8mb4_0900_bin,\n    `b`\n",
            ),
            _ => ("SELECT DISTINCT\n".into(), "SELECT DISTINCT\n"),
        };
        assert!(sql.starts_with(&select) && sql.contains(key), "{sql}");
        assert!(
            sql.contains("WHERE ") && sql.contains("ORDER BY\n"),
            "{sql}"
        );
        assert!(sql.ends_with("LIMIT 2"), "{sql}");
    }
}
