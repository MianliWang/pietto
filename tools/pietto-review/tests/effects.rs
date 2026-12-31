//! Read-only migration review under each SQL parser profile.
#![forbid(unsafe_code)]

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fmt::Write,
    fs,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

fn run(file: &str, sql: &str, dialect: &str) -> Output {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "pietto-effects-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&dir).unwrap();
    let path = dir.join(file);
    fs::write(&path, sql).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_pietto-import"))
        .current_dir(&dir)
        .args(["review-effects", file, dialect])
        .output()
        .unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), sql);
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
    out
}

fn review(sql: &str, dialect: &str) -> Value {
    let out = run("up.sql", sql, dialect);
    assert!(out.status.success(), "{out:?}");
    assert!(out.stderr.is_empty());
    let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
    let mut expected = String::new();
    for byte in Sha256::digest(sql.as_bytes()) {
        write!(expected, "{byte:02x}").unwrap();
    }
    assert_eq!(doc["sql_sha256"], expected);
    assert_eq!(doc["bytes"], sql.len());
    assert_eq!(doc["dialect"], dialect);
    assert_eq!(doc["execution"], "not_run");
    for field in [
        "binding",
        "read_only",
        "affected_rows",
        "transaction_outcome",
    ] {
        assert_eq!(doc[field], "unknown");
    }
    doc
}

fn parsed(sql: &str, dialect: &str, kinds: &[&str]) -> Vec<Value> {
    let mut doc = review(sql, dialect);
    assert_eq!(doc["status"], "parsed_unbound", "{doc}");
    assert_eq!(doc["issue"], Value::Null);
    let rows = doc["statements"].as_array_mut().unwrap();
    assert_eq!(rows.len(), kinds.len(), "{rows:?}");
    rows.iter_mut()
        .zip(kinds)
        .enumerate()
        .map(|(i, (row, kind))| {
            assert_eq!(row["ordinal"], i + 1);
            assert_eq!(row["effect"]["kind"], *kind);
            row["effect"].take()
        })
        .collect()
}

#[test]
fn script_keeps_every_statement_and_unknown_transaction_outcome() {
    let sql = "BEGIN; CREATE TABLE t(i INTEGER); ALTER TABLE t ADD COLUMN x INTEGER;
        SAVEPOINT p; INSERT INTO t VALUES(1,0); UPDATE t SET x=x+1 WHERE i=1;
        DELETE FROM t; ROLLBACK TO SAVEPOINT p; RELEASE SAVEPOINT p;
        DROP TABLE t; COMMIT; BEGIN; ROLLBACK;";
    for dialect in ["postgres", "mysql", "duckdb", "sqlite"] {
        let e = parsed(
            sql,
            dialect,
            &[
                "begin",
                "create_table",
                "alter_table",
                "savepoint",
                "insert",
                "update",
                "delete",
                "rollback_to",
                "release",
                "drop",
                "commit",
                "begin",
                "rollback",
            ],
        );
        for i in [1, 2, 4, 5, 6] {
            assert_eq!(e[i]["target"], json!([{"name":"t","quote":null}]));
        }
        assert_eq!(e[2]["actions"][0]["kind"], "add_column");
        assert_eq!(e[5]["where_present"], true);
        assert_eq!(e[6]["where_present"], false);
        assert_eq!(e[7]["savepoint"]["name"], "p");
        assert_eq!(e[9]["targets"][0], e[1]["target"]);
    }
}

#[test]
fn quoted_names_and_semicolons_preserve_segment_and_token_boundaries() {
    let doc = review(
        " -- line one\n  ;  DELETE FROM \"id.t\" WHERE note=';;'; /* hi */\n-- comment\n UPDATE t SET x=1;",
        "postgres",
    );
    let rows = &doc["statements"];
    assert_eq!(rows[0]["start"], json!({"line":2,"column":6}));
    assert_eq!(rows[0]["end"], json!({"line":2,"column":40}));
    assert_eq!(
        rows[0]["effect"]["target"],
        json!([{"name":"id.t","quote":"\""}])
    );
    assert_eq!(rows[1]["start"], json!({"line":4,"column":2}));
    assert_eq!(rows[1]["end"], json!({"line":4,"column":18}));
}

#[test]
fn query_wrappers_keep_writes_visible() {
    let e = parsed(
        "WITH d AS (DELETE FROM app.orders RETURNING id)
        INSERT INTO archive.orders SELECT id FROM d;
        WITH u AS (UPDATE t SET (x,y)=(1,2) RETURNING x) SELECT x FROM u;
        SELECT * FROM t FOR UPDATE OF t; SELECT id INTO public.copy FROM t;
        EXPLAIN (ANALYZE FALSE) DELETE FROM t; PREPARE stmt AS DELETE FROM t;",
        "postgres",
        &[
            "insert",
            "query",
            "query",
            "select_into",
            "explain",
            "prepare",
        ],
    );
    assert_eq!(e[0]["target"][0]["name"], "archive");
    let deletion = &e[0]["ctes"][0]["effect"];
    assert_eq!(deletion["kind"], "delete");
    assert_eq!(deletion["target"][0]["name"], "app");
    let update = &e[1]["ctes"][0]["effect"];
    assert_eq!(update["kind"], "update");
    assert_eq!(update["assignment_targets"][0][1][0]["name"], "y");
    assert_eq!(e[2]["locks"][0]["kind"], "UPDATE");
    assert_eq!(e[3]["target"][1]["name"], "copy");
    assert_eq!(e[4]["analyze_present"], true);
    for nested in &e[4..] {
        assert_eq!(nested["impact"], "unknown");
        assert_eq!(nested["statement"]["kind"], "delete");
    }
}

#[test]
fn joined_aliases_are_never_selected_as_a_unique_target() {
    let e = parsed(
        "UPDATE t a JOIN u b ON a.i=b.i SET a.x=1,b.y=2;
        DELETE a,b FROM t a JOIN u b ON a.i=b.i;
        DELETE FROM a,b USING t a JOIN u b ON a.i=b.i;",
        "mysql",
        &["update", "delete", "delete"],
    );
    for item in &e {
        assert!(item["target"].is_null());
    }
    assert_eq!(e[0]["assignment_targets"][0][0][0]["name"], "a");
    assert_eq!(e[0]["assignment_targets"][1][0][0]["name"], "b");
    assert_eq!(e[1]["target_aliases"], e[2]["target_aliases"]);
    assert_eq!(e[2]["target_aliases"][1][0]["name"], "b");
    let pg = parsed(
        "DELETE FROM t USING u WHERE t.id = u.id;",
        "postgres",
        &["delete"],
    );
    assert_eq!(pg[0]["target"][0]["name"], "t");
}

#[test]
fn mysql_modifiers_are_never_taken_for_a_table() {
    let accounts = json!([{"name":"accounts","quote":null}]);
    for sql in [
        "UPDATE IGNORE accounts SET balance = 0",
        "UPDATE LOW_PRIORITY ignore accounts AS a SET a.balance = 0",
        "DELETE QUICK FROM accounts",
        "DELETE LOW_PRIORITY /* now */ QUICK IGNORE FROM accounts WHERE id = 1",
    ] {
        let doc = review(sql, "mysql");
        let row = &doc["statements"][0];
        assert_eq!(row["effect"]["target"], accounts, "{doc}");
        assert_eq!(row["evidence"]["inputs"][0]["name"], accounts, "{doc}");
        assert_eq!(row["end"], json!({"line":1,"column":sql.len() + 1}));
    }
    let e = parsed(
        "DELETE IGNORE a FROM accounts a JOIN b ON a.i=b.i;
        DELETE QUICK FROM a USING accounts a JOIN b ON a.i=b.i;
        EXPLAIN UPDATE IGNORE accounts SET balance = 0;
        INSERT INTO accounts VALUES (1) ON DUPLICATE KEY UPDATE quick = 1;",
        "mysql",
        &["delete", "delete", "explain", "insert"],
    );
    for item in &e[..2] {
        assert_eq!(item["target_aliases"], json!([[{"name":"a","quote":null}]]));
    }
    assert_eq!(e[2]["statement"]["target"], accounts);
    // A word before a dot is the name of a database.
    let e = parsed(
        "UPDATE ignore.t SET i=1; UPDATE IGNORE low_priority.t SET i=1;
        DELETE quick.t FROM quick.t JOIN b ON quick.t.i=b.i;",
        "mysql",
        &["update", "update", "delete"],
    );
    assert_eq!(e[0]["target"][0]["name"], "ignore");
    assert_eq!(e[1]["target"][0]["name"], "low_priority");
    assert_eq!(e[2]["target_aliases"][0][0]["name"], "quick");
    // A quoted name is a name, and the words are names of tables for the other engines.
    for (sql, dialect) in [
        ("UPDATE `ignore` accounts SET balance = 0", "mysql"),
        ("UPDATE ignore accounts SET balance = 0", "postgres"),
    ] {
        let e = parsed(sql, dialect, &["update"]);
        assert_eq!(e[0]["target"][0]["name"], "ignore");
    }
}

#[test]
fn dialect_forms_preserve_conflict_actions_and_multiple_ddl_targets() {
    let mysql = parsed(
        "REPLACE INTO t VALUES(1); INSERT INTO t VALUES(1) ON DUPLICATE KEY UPDATE i=3;",
        "mysql",
        &["insert", "insert"],
    );
    assert_eq!(mysql[0]["replace"], true);
    assert_eq!(mysql[1]["conflict"], "duplicate_key_update");
    let sqlite = parsed(
        "INSERT OR REPLACE INTO t VALUES(1); UPDATE OR REPLACE t SET i=2;",
        "sqlite",
        &["insert", "update"],
    );
    assert!(sqlite.iter().all(|s| s["replace"] == true));
    for (word, dialect, ignore, conflict) in [
        ("OR IGNORE", "sqlite", true, Value::Null),
        ("OR IGNORE", "duckdb", true, Value::Null),
        ("OR ROLLBACK", "sqlite", false, json!("unknown")),
        ("", "sqlite", false, Value::Null),
    ] {
        let sql = format!("INSERT {word} INTO t VALUES(1);");
        let e = parsed(&sql, dialect, &["insert"]);
        let found = [&e[0]["ignore"], &e[0]["replace"], &e[0]["conflict"]];
        assert_eq!(found, [&json!(ignore), &json!(false), &conflict], "{sql}");
    }
    // SQLite rolls back for a key that the ON CONFLICT clause does not name.
    let both = "INSERT OR ROLLBACK INTO t VALUES(1) ON CONFLICT(i) DO NOTHING;";
    let e = parsed(both, "sqlite", &["insert"]);
    assert_eq!(e[0]["conflict"], "unknown");
    let duck = parsed(
        "MERGE INTO t USING u ON t.i=u.i WHEN MATCHED THEN DELETE
        WHEN NOT MATCHED THEN INSERT VALUES(u.i);",
        "duckdb",
        &["merge"],
    );
    assert_eq!(duck[0]["actions"], json!(["delete", "insert"]));
    let pg = parsed(
        "INSERT INTO t VALUES (1) ON CONFLICT DO NOTHING;
        CREATE TABLE x AS SELECT * FROM y; CREATE UNIQUE INDEX ix ON x(id);
        CREATE VIEW v AS SELECT * FROM x; ALTER TABLE x RENAME TO b;
        ALTER TABLE b DROP COLUMN id CASCADE; TRUNCATE TABLE a,b RESTART IDENTITY CASCADE;
        DROP TABLE IF EXISTS a,b CASCADE;",
        "postgres",
        &[
            "insert",
            "create_table",
            "create_index",
            "create_view",
            "alter_table",
            "alter_table",
            "truncate",
            "drop",
        ],
    );
    assert_eq!(pg[0]["conflict"], "do_nothing");
    assert_eq!(pg[1]["source"]["kind"], "query");
    assert_eq!(pg[2]["table"], pg[1]["target"]);
    assert_eq!(pg[4]["actions"][0]["to"], pg[5]["target"]);
    assert_eq!(pg[5]["actions"][0]["cascade"], true);
    assert_eq!(pg[6]["identity"], "restart");
    assert_eq!(pg[6]["targets"], pg[7]["targets"]);
    assert_eq!(pg[7]["targets"][1], pg[5]["target"]);
    assert_eq!(pg[7]["cascade"], true);
}

#[test]
fn multi_action_changes_retain_targets_and_defer_trigger_body() {
    let mysql = parsed(
        "RENAME TABLE a TO b,c TO a; LOCK TABLES t WRITE; UNLOCK TABLES;",
        "mysql",
        &["rename_table", "lock_tables", "unlock_tables"],
    );
    assert_eq!(mysql[0]["actions"][0]["from"], mysql[0]["actions"][1]["to"]);
    assert_eq!(mysql[0]["actions"][1]["from"][0]["name"], "c");
    assert_eq!(mysql[1]["locks"][0]["kind"], "WRITE");
    let flush = review("FLUSH TABLES WITH READ LOCK; UNLOCK TABLES;", "mysql");
    let rows = &flush["statements"];
    assert_eq!(rows[0]["end"], json!({"line":1,"column":28}), "{flush}");
    assert_eq!(rows[1]["effect"]["kind"], "unlock_tables");
    let open = review("FLUSH TABLES )", "mysql");
    assert_eq!(open["issue"]["code"], "statement_boundary");
    let sqlite = parsed(
        "BEGIN IMMEDIATE; CREATE TRIGGER tr AFTER INSERT ON foo BEGIN
        DELETE FROM y; UPDATE t SET x=2; END; ROLLBACK;",
        "sqlite",
        &["begin", "create_trigger", "rollback"],
    );
    assert_eq!(sqlite[0]["modifier"], "IMMEDIATE");
    assert_eq!(sqlite[1]["table"][0]["name"], "foo");
    let body = &sqlite[1]["deferred_body"];
    assert_eq!(body[0]["target"][0]["name"], "y");
    assert_eq!(body[1]["target"][0]["name"], "t");
    let pg = parsed(
        "SET TRANSACTION READ ONLY; GRANT SELECT ON t TO r; REVOKE SELECT ON t FROM r;",
        "postgres",
        &["set_transaction", "grant", "revoke"],
    );
    assert_eq!(pg[0]["modes"], json!(["READ ONLY"]));
    assert_eq!(pg[1]["impact"], "permission");
}

#[test]
fn dynamic_calls_and_unknown_effects_do_not_disclose_arguments() {
    let e = parsed(
        "SET search_path TO public; CALL f('private_arg'); EXECUTE stmt;
        SELECT nextval('private_arg'); COPY t FROM '/private_arg'; COPY t TO STDOUT;",
        "postgres",
        &[
            "unknown",
            "call",
            "execute",
            "query",
            "copy_from",
            "copy_to",
        ],
    );
    for item in &e[..4] {
        assert_eq!(item["impact"], "unknown");
    }
    assert!(!format!("{e:?}").contains("private_arg"));
}

#[test]
fn incomplete_or_unbounded_script_never_leaves_a_partial_list() {
    for (sql, code) in [
        ("; /* comment */ ;", "sql_empty"),
        (
            "UPDATE t SET i = 8;\n INSERT INTO ; DROP TABLE t;",
            "sql_syntax",
        ),
        (
            "UPDATE t SET i = 8;\n SELECT 1 END DELETE FROM t;",
            "statement_boundary",
        ),
        (
            "UPDATE t SET i = 8;\n COPY t FROM STDIN;\n1\n\\.\n",
            "copy_stdin",
        ),
        ("EXPLAIN ANALYZE COPY t FROM STDIN;", "copy_stdin"),
        ("UPDATE t SET i = 8; SELECT 'unterminated;", "sql_syntax"),
        ("SELECT 1; /*! DELETE FROM t */", "sql_conditional_comment"),
        ("SELECT 1; {{x}}", "sql_template"),
        (&"SELECT 1;".repeat(683), "sql_limit"),
    ] {
        let doc = review(sql, "postgres");
        assert_eq!(doc["status"], "unknown");
        assert_eq!(doc["statements"], json!([]));
        assert_eq!(doc["issue"]["code"], code, "{doc}");
        if sql.contains("\n ") {
            assert_eq!(doc["issue"]["ordinal"], 2);
            assert_eq!(doc["issue"]["start"], json!({"line":2,"column":2}));
        }
        if code == "statement_boundary" {
            assert_eq!(doc["issue"]["unexpected"], json!({"line":2,"column":11}));
        }
    }
}

#[test]
fn a_carriage_return_in_a_duckdb_comment_never_hides_a_statement() {
    let script = "SELECT 1; -- note\rDELETE FROM t;";
    let doc = review(script, "duckdb");
    assert_eq!(doc["status"], "unknown", "{doc}");
    assert_eq!(doc["issue"], json!({"code":"sql_conditional_comment"}));
    assert_eq!(doc["statements"], json!([]));
    for (sql, dialect) in [
        (script.replace('\r', "\r\n"), "duckdb"),
        (script.to_owned(), "postgres"),
    ] {
        parsed(&sql, dialect, &["query", "delete"]);
    }
}

#[test]
fn an_absolute_path_needs_no_permission_to_list_its_directories() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let root = std::env::temp_dir().join(format!("pietto-effects-path-{}", std::process::id()));
    let home = root.join("home");
    fs::create_dir_all(home.join("me")).unwrap();
    fs::write(home.join("me/up.sql"), "SELECT 1").unwrap();
    symlink("me", home.join("link")).unwrap();
    let mode = |path: &std::path::Path, bits| {
        fs::set_permissions(path, fs::Permissions::from_mode(bits)).unwrap();
    };
    let run = |path: &str| {
        Command::new(env!("CARGO_BIN_EXE_pietto-import"))
            .args([
                "review-effects",
                home.join(path).to_str().unwrap(),
                "duckdb",
            ])
            .output()
            .unwrap()
    };
    for path in [home.join("me"), home.clone()] {
        mode(&path, 0o311);
    }
    let (read, linked) = (run("me/up.sql"), run("link/up.sql"));
    for path in [&home, &home.join("me")] {
        mode(path, 0o700);
    }
    fs::remove_dir_all(root).unwrap();
    assert!(read.status.success(), "{read:?}");
    assert_eq!(linked.status.code(), Some(2));
    assert_eq!(linked.stderr, b"{\"error\":\"not_regular\"}\n");
}

#[test]
fn a_byte_order_mark_is_no_part_of_the_first_statement() {
    let sql = "DELETE FROM t;";
    let marked = format!("\u{feff}{sql}");
    for dialect in ["postgres", "mysql", "duckdb", "sqlite"] {
        let doc = review(&marked, dialect);
        assert_eq!(doc["statements"], review(sql, dialect)["statements"]);
        assert_eq!(doc["statements"][0]["start"], json!({"line":1,"column":1}));
    }
}

#[test]
fn invalid_input_is_a_command_failure() {
    for (name, dialect, sql, error) in [
        ("up.sql", "other", "SELECT 1", "sql_dialect"),
        ("up.txt", "duckdb", "SELECT 1", "sql_path"),
        ("up.sql", "mysql", &" ".repeat(65537), "size_limit"),
    ] {
        let out = run(name, sql, dialect);
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
        assert_eq!(
            serde_json::from_slice::<Value>(&out.stderr).unwrap(),
            json!({"error":error})
        );
    }
}

#[test]
fn preserve_target_columns_and_surface_mismatched_value_widths() {
    let script = "CREATE TABLE ledger (id INT, amount INT);
        INSERT INTO ledger (amount, id) VALUES (203, 71), (400);
        INSERT INTO ledger VALUES (1,2);
        UPDATE ledger SET amount=300 WHERE id=71 RETURNING amount;
        DELETE FROM ledger WHERE id=71 RETURNING id";
    let rows = parsed(
        script,
        "postgres",
        &["create_table", "insert", "insert", "update", "delete"],
    );
    assert_eq!(rows[0]["columns"][0]["name"], "id");
    assert_eq!(rows[1]["columns"][0][0]["name"], "amount");
    assert_eq!(rows[1]["values_widths"], json!([2, 1]));
    assert_eq!(rows[1]["width_mismatch_observed"], true);
    assert_eq!(rows[2]["columns"], json!([]));
    assert_eq!(rows[2]["width_mismatch_observed"], false);
    assert_eq!(rows[3]["returning"], true);
    assert_eq!(rows[4]["returning"], true);
    assert!(!json!(rows).to_string().contains("203"));
}
