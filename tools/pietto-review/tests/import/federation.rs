//! Drive the separate, opt-in local command. Only the test oracle executes
//! the synthetic report SQL, with both source tables in a single database.
use super::{REPORT, Value, Workspace, fs, json};
use rusqlite::Connection;
use sha2::{Digest, Sha256};
use std::fmt::Write as _;

const REPORT_SQL: &str = "SELECT a.id,b.units FROM app.ledger a LEFT JOIN app.lines b ON a.id=b.id";
const RUN: &[&str] = &[
    "run-federation",
    REPORT,
    "sqlite",
    "review.json",
    "cut.json",
    "saved.json",
    "--allow-synthetic",
    "approval.json",
    "ledger.db",
    "lines.db",
];
const PLAN: &[&str] = &[
    "plan-federation",
    REPORT,
    "sqlite",
    "review.json",
    "cut.json",
];
const LEDGER: &str = "(1),(1),(2),(3),(NULL),(-9223372036854775808),(9223372036854775807)";
const LINES: &str = "(10,1),(10,1),(11,1),(12,2),(99,NULL),(-11,-9223372036854775808),(9223372036854775807,9223372036854775807)";

fn questionnaire(w: &Workspace, sql: &str) -> Value {
    w.write(REPORT, sql);
    let mut review = w.ok(&["review-plan", REPORT, "sqlite"]);
    review["executor"] = json!("west");
    review["common_snapshot"] = json!("cut42");
    for (index, table, columns) in [(0, "ledger", vec!["id"]), (1, "lines", vec!["units", "id"])] {
        let mut facts = json!({
            "provider":"west", "catalog":"shop", "binding":table,
            "epoch":"42", "snapshot":"cut42", "role":"reader", "tenant":"test",
            "view_authority":"base", "policy_version":"v1", "row_filter":"none",
            "grant":"allow", "equality":"binary","order":"binary",
            "precision":"exact", "time_zone":"UTC",
            "columns":columns.into_iter().map(|name|json!({"name":name,"type":"bigint",
                "nullable":name=="id","grant":"allow","mask":"none"})).collect::<Vec<_>>()
        });
        let input = &mut review["inputs"][index];
        input["proposed"] = facts.clone();
        if index == 1 {
            facts["provider"] = json!("east");
            input["transfer"] = json!("allow");
        }
        input["source"] = facts;
    }
    review
}

fn save(w: &Workspace, review: &Value) -> Value {
    let inputs = &review["inputs"];
    let cut = json!({"format":"pietto-federation-cut-v1","common_snapshot":"cut42","epoch":"42",
    "providers":[
        {"provider":"east","dialect":"sqlite","snapshot_id":"east-78","relations":[
            {"name":["app","lines"],"observation":inputs[1]["source"]}]},
        {"provider":"west","dialect":"sqlite","snapshot_id":"west-923","relations":[
            {"name":["app","ledger"],"observation":inputs[0]["source"]},
            {"name":["app","lines"],"observation":inputs[1]["proposed"]}]}
    ]});
    w.write("review.json", &review.to_string());
    w.write("cut.json", &cut.to_string());
    let plan = w.ok(PLAN);
    w.write("saved.json", &plan.to_string());
    plan
}

fn approve(w: &Workspace) -> Value {
    let hash = |name: &str| {
        let mut result = String::new();
        for byte in Sha256::digest(fs::read(w.0.join(name)).unwrap()) {
            write!(result, "{byte:02x}").unwrap();
        }
        result
    };
    let approval = json!({
        "format":"pietto-federation-synthetic-v1","plan_sha256":hash("saved.json"),
        "snapshots":[
            {"provider":"west","snapshot_id":"west-923","sha256":hash("ledger.db")},
            {"provider":"east","snapshot_id":"east-78","sha256":hash("lines.db")}
        ]
    });
    w.write("approval.json", &approval.to_string());
    approval
}

fn fixture(w: &Workspace, sql: &str) -> Value {
    let review = questionnaire(w, sql);
    let plan = save(w, &review);
    for (i, table, provider, snapshot_id, columns, rows) in [
        (0, "ledger", "west", "west-923", "c0 INTEGER", LEDGER),
        (
            1,
            "lines",
            "east",
            "east-78",
            "c0 INTEGER NOT NULL, c1 INTEGER",
            LINES,
        ),
    ] {
        let db = Connection::open(w.0.join(format!("{table}.db"))).unwrap();
        let document = json!({
            "format":"pietto-synthetic-snapshot-v1","provider":provider,
            "snapshot_id":snapshot_id,"epoch":"42","common_snapshot":"cut42",
            "name":["app",table],
            "source_observation_sha256":plan["inputs"][i]["source_observation_sha256"]
        });
        db.execute_batch(&format!(
            "CREATE TABLE evidence(document TEXT NOT NULL) STRICT;
             CREATE TABLE records({columns}) STRICT;
             INSERT INTO records VALUES {rows};"
        ))
        .unwrap();
        db.execute("INSERT INTO evidence VALUES (?)", [document.to_string()])
            .unwrap();
    }
    approve(w);
    review
}

#[test]
fn both_join_kinds_match_sqlite_for_nulls_duplicates_extremes_and_projection_order() {
    let oracle = Connection::open_in_memory().unwrap();
    oracle
        .execute_batch(&format!(
            "ATTACH ':memory:' AS app;
         CREATE TABLE app.ledger(id INTEGER) STRICT;
         CREATE TABLE app.lines(units INTEGER NOT NULL, id INTEGER) STRICT;
         INSERT INTO app.ledger VALUES {LEDGER};
         INSERT INTO app.lines VALUES {LINES};"
        ))
        .unwrap();
    for sql in [
        REPORT_SQL,
        "SELECT b.units AS amount, a.id, b.units FROM app.ledger a INNER JOIN app.lines b ON (b.id=a.id)",
        "SELECT lines.units,lines.id,ledger.id FROM app.ledger JOIN app.lines ON ledger.id=lines.id",
        "SELECT b.units FROM app.ledger a LEFT OUTER JOIN app.lines b ON b.id=a.id",
    ] {
        let w = Workspace::new("federation-oracle");
        fixture(&w, sql);
        let before = approve(&w);
        let result = w.ok(RUN);
        assert_eq!(before, approve(&w));
        assert_eq!(result["execution"], "local_synthetic");
        assert_eq!(result["snapshot_evidence"], "caller_attested");
        assert_eq!(result["plan_sha256"], before["plan_sha256"]);
        let mut statement = oracle.prepare(sql).unwrap();
        let width = statement.column_count();
        assert_eq!(width, result["columns"].as_array().unwrap().len());
        for (i, label) in statement.column_names().iter().enumerate() {
            let column = &result["columns"][i];
            assert_eq!(column["name"], *label);
            assert_eq!(column["nullable"], *label == "id" || sql.contains("LEFT"));
        }
        let mut expected: Vec<Vec<Option<i64>>> = statement
            .query_map([], |row| (0..width).map(|i| row.get(i)).collect())
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        let mut actual: Vec<Vec<Option<i64>>> =
            serde_json::from_value(result["rows"].clone()).unwrap();
        expected.sort();
        actual.sort();
        assert_eq!(actual, expected);
    }
}

#[test]
fn the_first_input_can_be_the_transferred_side() {
    let w = Workspace::new("federation-order");
    let previous = fixture(&w, REPORT_SQL);
    w.write(
        REPORT,
        "SELECT l.units, r.id FROM app.lines l LEFT JOIN app.ledger r ON l.id=r.id",
    );
    let mut review = w.ok(&["review-plan", REPORT, "sqlite"]);
    for key in ["common_snapshot", "executor"] {
        review[key] = previous[key].clone();
    }
    for i in [0, 1] {
        for key in ["source", "proposed", "transfer"] {
            review["inputs"][i][key] = previous["inputs"][1 - i][key].clone();
        }
    }
    w.write("review.json", &review.to_string());
    w.write("saved.json", &w.ok(PLAN).to_string());
    let mut grant = approve(&w);
    grant["snapshots"].as_array_mut().unwrap().reverse();
    w.write("approval.json", &grant.to_string());
    let mut args = RUN.to_vec();
    args.swap(8, 9);
    let result = w.ok(&args);
    assert_eq!(
        result["columns"],
        json!([
            {"name":"units","input":0,"position":0,"type":"bigint","nullable":false},
            {"name":"id","input":1,"position":0,"type":"bigint","nullable":true}
        ])
    );
    let rows = result["rows"].as_array().unwrap();
    assert_eq!(rows.iter().filter(|row| **row == json!([10, 1])).count(), 4);
    assert!(rows.contains(&json!([99, null])));
}

#[test]
fn a_review_and_even_a_matching_plan_do_not_authorize_a_run() {
    let w = Workspace::new("federation-authority");
    let review = fixture(&w, REPORT_SQL);
    w.refuses(&RUN[..6], "usage");
    for (i, word) in [(2, "postgres"), (6, "--allow")] {
        let mut unsupported = RUN.to_vec();
        unsupported[i] = word;
        w.refuses(&unsupported, "usage");
    }
    let base = approve(&w);
    for (path, value) in [
        ("/format", json!("pietto-federation-plan-v1")),
        ("/plan_sha256", json!("f".repeat(64))),
        ("/snapshots/0/provider", json!("east")),
        ("/snapshots/1/snapshot_id", json!("east-79")),
        ("/snapshots/1/sha256", json!("unknown")),
        ("/snapshots", json!([base["snapshots"][0]])),
    ] {
        let mut altered = base.clone();
        *altered.pointer_mut(path).unwrap() = value;
        w.write("approval.json", &altered.to_string());
        w.refuses(RUN, "federation_approval");
    }
    let mut extra = base.clone();
    extra["snapshots"][1]["path"] = json!("lines.db");
    w.write("approval.json", &extra.to_string());
    w.refuses(RUN, "plan_shape");
    w.write(
        "approval.json",
        &format!(r#"{{"format":null,{}"#, &base.to_string()[1..]),
    );
    w.refuses(RUN, "invalid_or_duplicate_json");
    w.write("approval.json", &base.to_string());
    let mut swapped = RUN.to_vec();
    swapped.swap(8, 9);
    w.refuses(&swapped, "federation_digest");
    // A byte-only change to the plan passes semantic replay, yet is unapproved.
    w.write("saved.json", &format!("{}\n", w.read("saved.json")));
    w.refuses(RUN, "federation_approval");
    let mut changed = save(&w, &review);
    changed["steps"][2]["depends_on"] = json!([0]);
    w.write("saved.json", &changed.to_string());
    approve(&w);
    w.refuses(RUN, "federation_mismatch");
    save(&w, &review);
    approve(&w);
    for (pointer, value) in [
        ("/inputs/1/transfer", json!("deny")),
        ("/inputs/1/transfer", Value::Null),
        ("/inputs/0/source/grant", json!("deny")),
        ("/inputs/1/proposed/columns/1/grant", json!("unknown")),
        ("/inputs/1/source/tenant", json!("other")),
        ("/inputs/0/source/epoch", json!("41")),
    ] {
        let mut denied = review.clone();
        *denied.pointer_mut(pointer).unwrap() = value;
        w.write("review.json", &denied.to_string());
        w.refuses(RUN, "federation_hold");
    }
    // New, consistent reader evidence cannot authorize the old images.
    let mut reassigned = review;
    for input in reassigned["inputs"].as_array_mut().unwrap() {
        for side in ["source", "proposed"] {
            input[side]["tenant"] = json!("other");
        }
    }
    save(&w, &reassigned);
    approve(&w);
    w.refuses(RUN, "federation_evidence");
    w.write(REPORT, "DELETE FROM app.ledger");
    w.refuses(RUN, "sql_not_query");
}

#[test]
fn policy_is_checked_before_access_to_either_image() {
    let w = Workspace::new("federation-policy");
    let review = fixture(&w, REPORT_SQL);
    for (path, value) in [
        ("/row_filter", "own_tenant"),
        ("/view_authority", "caller"),
        ("/columns/0/mask", "regional"),
        ("/columns/1/type", "text"),
    ] {
        let mut altered = review.clone();
        for side in ["source", "proposed"] {
            *altered["inputs"][1][side].pointer_mut(path).unwrap() = json!(value);
        }
        save(&w, &altered);
        approve(&w);
        let mut missing = RUN.to_vec();
        missing[8] = "absent.db";
        w.refuses(&missing, "federation_policy");
    }
    let mut extra = review.clone();
    extra["inputs"][0]["transfer"] = json!("allow");
    save(&w, &extra);
    approve(&w);
    w.refuses(RUN, "federation_policy");
    save(&w, &review);
    let mut cut: Value = serde_json::from_str(&w.read("cut.json")).unwrap();
    cut["providers"][0]["dialect"] = json!("snowflake");
    w.write("cut.json", &cut.to_string());
    w.write("saved.json", &w.ok(PLAN).to_string());
    approve(&w);
    w.refuses(RUN, "federation_policy");
}

#[test]
fn a_supported_review_is_not_a_catch_all_execution_route() {
    for (sql, code) in [
        (
            format!("{REPORT_SQL} WHERE a.id > 0"),
            "federation_operation",
        ),
        (
            REPORT_SQL.replace("a.id=b.id", "a.id>b.id"),
            "federation_operation",
        ),
        (
            REPORT_SQL.replace("b.units", "b.units + 1"),
            "federation_operation",
        ),
        (
            REPORT_SQL.replace("LEFT JOIN", "RIGHT JOIN"),
            "federation_operation",
        ),
        (
            "SELECT a.id,b.units,b.id FROM app.ledger a JOIN app.lines b ON a.id=a.id".to_owned(),
            "federation_operation",
        ),
        (REPORT_SQL.replace(",b.units", ""), "federation_policy"),
        // The SQL parser treats the lowercase postfix operator as an alias.
        (
            REPORT_SQL.replace("a.id,", "a.id isnull,"),
            "federation_operation",
        ),
        (
            REPORT_SQL.replace("a.id,", "a.id AS from,"),
            "federation_operation",
        ),
        (
            REPORT_SQL.replace("a.id,", "a.id indexed,"),
            "federation_operation",
        ),
        (
            REPORT_SQL.replace("b.units", &["b.units"; 17].join(",")),
            "federation_operation",
        ),
    ] {
        let w = Workspace::new("federation-subset");
        fixture(&w, &sql);
        w.refuses(RUN, code);
    }
}

#[test]
fn each_side_requires_exact_embedded_identity_and_physical_schema() {
    for name in ["ledger.db", "lines.db"] {
        for (sql, code) in [
            (
                "UPDATE evidence SET document=replace(document, 'cut42', 'cut43')",
                "federation_evidence",
            ),
            (
                r#"UPDATE evidence SET document=replace(document, '"epoch":"42"', '"epoch":"43"')"#,
                "federation_evidence",
            ),
            (
                r#"UPDATE evidence SET document=replace(document, '"snapshot_id":"', '"snapshot_id":"stale-')"#,
                "federation_evidence",
            ),
            (
                r#"UPDATE evidence SET document=replace(document, '"source_observation_sha256":"', '"source_observation_sha256":"0')"#,
                "federation_evidence",
            ),
            (
                "INSERT INTO evidence SELECT * FROM evidence",
                "federation_evidence",
            ),
            ("DELETE FROM evidence", "federation_evidence"),
            ("CREATE TABLE other(x TEXT)", "federation_schema"),
            (
                "ALTER TABLE records ADD COLUMN hidden INTEGER",
                "federation_schema",
            ),
            (
                "DROP TABLE records; CREATE VIEW records AS SELECT 1 AS c0",
                "federation_schema",
            ),
        ] {
            let w = Workspace::new("federation-schema");
            fixture(&w, REPORT_SQL);
            Connection::open(w.0.join(name))
                .unwrap()
                .execute_batch(sql)
                .unwrap();
            w.refuses(RUN, "federation_digest");
            approve(&w);
            w.refuses(RUN, code);
        }
    }
}

#[test]
fn reject_incomplete_nonregular_and_oversized_snapshots() {
    let w = Workspace::new("federation-files");
    fixture(&w, REPORT_SQL);
    for suffix in ["-journal", "-wal", "-shm"] {
        let name = format!("lines.db{suffix}");
        w.write(&name, "");
        w.refuses(RUN, "federation_image");
        fs::remove_file(w.0.join(name)).unwrap();
    }
    let mut args = RUN.to_vec();
    std::os::unix::fs::symlink("lines.db", w.0.join("linked.db")).unwrap();
    args[9] = "linked.db";
    w.refuses(&args, "not_regular");
    let file = w.0.join("lines.db");
    let link = w.0.join("also-lines.db");
    fs::hard_link(&file, &link).unwrap();
    w.refuses(RUN, "identity");
    fs::remove_file(link).unwrap();
    let mut bytes = fs::read(&file).unwrap();
    fs::write(&file, &bytes[..24]).unwrap();
    approve(&w);
    w.refuses(RUN, "federation_image");
    bytes[18..20].copy_from_slice(&[2, 2]);
    fs::write(&file, &bytes).unwrap();
    approve(&w);
    w.refuses(RUN, "federation_image");
    bytes[18..20].copy_from_slice(&[1, 1]);
    bytes.push(0);
    fs::write(&file, &bytes).unwrap();
    approve(&w);
    w.refuses(RUN, "federation_image");
    fs::write(&file, vec![0; 1024 * 1024 + 1]).unwrap();
    w.refuses(RUN, "size_limit");
}

fn replace(w: &Workspace, left: usize, right: usize) {
    for (name, count, value) in [
        ("ledger.db", left, "(1)"),
        ("lines.db", right, "(9223372036854775807,1)"),
    ] {
        let db = Connection::open(w.0.join(name)).unwrap();
        db.execute_batch("DELETE FROM records").unwrap();
        if count != 0 {
            let values = vec![value; count].join(",");
            db.execute_batch(&format!("INSERT INTO records VALUES {values}"))
                .unwrap();
        }
    }
    approve(w);
}

#[test]
fn budgets_refuse_the_entire_result_even_if_a_prefix_or_empty_side_would_fit() {
    let w = Workspace::new("federation-budgets");
    fixture(&w, REPORT_SQL);
    for (left, right, expected) in [
        (0, 1, 0),
        (1, 0, 1),
        (256, 1, 256),
        (1, 256, 256),
        (64, 64, 4096),
    ] {
        replace(&w, left, right);
        assert_eq!(w.ok(RUN)["rows"].as_array().unwrap().len(), expected);
    }
    for (left, right) in [(257, 0), (0, 257), (65, 64)] {
        replace(&w, left, right);
        w.refuses(RUN, "federation_rows");
    }
    let wide = Workspace::new("federation-bytes");
    fixture(
        &wide,
        &REPORT_SQL.replace("a.id,b.units", &["b.units"; 16].join(",")),
    );
    replace(&wide, 64, 64);
    wide.refuses(RUN, "federation_size");
}
