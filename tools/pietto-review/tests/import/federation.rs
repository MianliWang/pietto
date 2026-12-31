//! Drive the separate, opt-in local command. Only the test oracle executes
//! the synthetic report SQL, with every source table in a single database.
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

const RATES: &str = "(1,10),(2,10),(3,12),(4,NULL),(8,-11)";
const PROVIDERS: [(&str, &str); 3] = [
    ("east", "east-78"),
    ("west", "west-923"),
    ("north", "north-012"),
];

fn site(provider: &str) -> &str {
    PROVIDERS
        .iter()
        .find(|(name, _)| *name == provider)
        .unwrap()
        .1
}

fn questionnaire(w: &Workspace, sql: &str) -> Value {
    w.write(REPORT, sql);
    let mut review = w.ok(&["review-plan", REPORT, "sqlite"]);
    review["executor"] = json!("west");
    review["common_snapshot"] = json!("cut42");
    for input in review["inputs"].as_array_mut().unwrap() {
        let table = input["occurrence"]["name"][1]["name"].as_str().unwrap();
        let (provider, columns) = match table {
            "ledger" => ("west", vec!["id"]),
            "lines" => ("east", vec!["units", "id"]),
            "rates" => ("north", vec!["rate", "id"]),
            _ => panic!("unexpected relation"),
        };
        let mut facts = json!({
            "provider":"west", "catalog":"shop", "binding":table,
            "epoch":"42", "snapshot":"cut42", "role":"reader", "tenant":"test",
            "view_authority":"base", "policy_version":"v1", "row_filter":"none",
            "grant":"allow", "equality":"binary","order":"binary",
            "precision":"exact", "time_zone":"UTC",
            "columns":columns.into_iter().map(|name|json!({"name":name,"type":"bigint",
                "nullable":name=="id","grant":"allow","mask":"none"})).collect::<Vec<_>>()
        });
        input["proposed"] = facts.clone();
        if provider != "west" {
            facts["provider"] = json!(provider);
            input["transfer"] = json!("allow");
        }
        input["source"] = facts;
    }
    review
}

fn save(w: &Workspace, review: &Value) -> Value {
    let mut providers = Vec::new();
    for (provider, id) in PROVIDERS {
        let mut relations = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        for input in review["inputs"].as_array().unwrap() {
            let facts = if provider == "west" {
                &input["proposed"]
            } else {
                &input["source"]
            };
            let table = input["occurrence"]["name"][1]["name"].as_str().unwrap();
            if facts["provider"] == provider && seen.insert(table) {
                relations.push(json!({"name":["app",table],"observation":facts}));
            }
        }
        if !relations.is_empty() {
            providers.push(json!({"provider":provider, "dialect":"sqlite","snapshot_id":id,"relations":relations}));
        }
    }
    let cut = json!({"format":"pietto-federation-cut-v1","common_snapshot":"cut42","epoch":"42",
        "providers":providers});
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
    let plan: Value = serde_json::from_str(&w.read("saved.json")).unwrap();
    let snapshots = plan["inputs"].as_array().unwrap().iter().map(|input| {
        let table = input["occurrence"]["name"][1]["name"].as_str().unwrap();
        let provider = input["source"].as_str().unwrap();
        json!({"provider":provider, "snapshot_id":site(provider), "sha256":hash(&format!("{table}.db"))})
    }).collect::<Vec<_>>();
    let approval = json!({
        "format":"pietto-federation-synthetic-v1","plan_sha256":hash("saved.json"),
        "snapshots":snapshots
    });
    w.write("approval.json", &approval.to_string());
    approval
}

fn fixture(w: &Workspace, sql: &str) -> Value {
    let review = questionnaire(w, sql);
    let plan = save(w, &review);
    for input in plan["inputs"].as_array().unwrap() {
        let table = input["occurrence"]["name"][1]["name"].as_str().unwrap();
        let provider = input["source"].as_str().unwrap();
        let snapshot_id = site(provider);
        let (columns, rows) = match table {
            "ledger" => ("c0 INTEGER", LEDGER),
            "lines" => ("c0 INTEGER NOT NULL, c1 INTEGER", LINES),
            "rates" => ("c0 INTEGER NOT NULL, c1 INTEGER", RATES),
            _ => panic!("unexpected relation"),
        };
        let path = w.0.join(format!("{table}.db"));
        if path.exists() {
            continue;
        }
        let db = Connection::open(path).unwrap();
        let document = json!({
            "format":"pietto-synthetic-snapshot-v1","provider":provider,
            "snapshot_id":snapshot_id,"epoch":"42","common_snapshot":"cut42",
            "name":["app",table],
            "source_observation_sha256":input["source_observation_sha256"]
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

fn oracle() -> Connection {
    let oracle = Connection::open_in_memory().unwrap();
    oracle
        .execute_batch(&format!(
            "ATTACH ':memory:' AS app;
         CREATE TABLE app.ledger(id INTEGER) STRICT;
         CREATE TABLE app.lines(units INTEGER NOT NULL, id INTEGER) STRICT;
         INSERT INTO app.ledger VALUES {LEDGER};
         INSERT INTO app.lines VALUES {LINES};
         CREATE TABLE app.rates(rate INTEGER NOT NULL, id INTEGER) STRICT;
         INSERT INTO app.rates VALUES {RATES};"
        ))
        .unwrap();
    oracle
}

fn compare(oracle: &Connection, sql: &str, result: &Value, ordered: bool) {
    let mut stmt = oracle.prepare(sql).unwrap();
    let columns = result["columns"].as_array().unwrap();
    assert_eq!(
        stmt.column_names(),
        columns
            .iter()
            .map(|c| c["name"].as_str().unwrap())
            .collect::<Vec<_>>()
    );
    let mut expected: Vec<Vec<Option<i64>>> = stmt
        .query_map([], |row| (0..columns.len()).map(|i| row.get(i)).collect())
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    let mut actual: Vec<Vec<Option<i64>>> = serde_json::from_value(result["rows"].clone()).unwrap();
    if !ordered {
        expected.sort();
        actual.sort();
    }
    assert_eq!(actual, expected, "{sql}");
}

#[test]
fn both_join_kinds_match_sqlite_for_nulls_duplicates_extremes_and_projection_order() {
    let oracle = oracle();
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
        for column in result["columns"].as_array().unwrap() {
            assert_eq!(
                column["nullable"],
                column["name"] == "id" || sql.contains("LEFT")
            );
        }
        compare(&oracle, sql, &result, false);
    }
}

#[test]
fn a_byte_order_mark_is_no_part_of_the_report() {
    let w = Workspace::new("federation-mark");
    fixture(&w, REPORT_SQL);
    let plain = w.ok(RUN);
    fixture(&w, &format!("\u{feff}{REPORT_SQL}"));
    let marked = w.ok(RUN);
    assert_ne!(marked["plan_sha256"], plain["plan_sha256"]);
    for part in ["columns", "rows"] {
        assert_eq!(marked[part], plain[part]);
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
    approve(&w);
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
            format!("{REPORT_SQL} WHERE a.id > 0.5"),
            "federation_operation",
        ),
        (
            format!("{REPORT_SQL} WHERE {}", ["a.id > 0"; 17].join(" OR ")),
            "federation_operation",
        ),
        (
            format!("{REPORT_SQL} WHERE b.units = 9223372036854775808"),
            "federation_operation",
        ),
        (
            format!("{REPORT_SQL} WHERE a.id=0AND b.id=1"),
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

const CHAIN: &str =
    "FROM app.ledger a LEFT JOIN app.lines b ON b.id=a.id LEFT JOIN app.rates c ON b.units=c.id";
const REPEATED: &str = "SELECT a.id,b.units,c.rate,d.units FROM app.ledger a LEFT JOIN app.lines b ON a.id=b.id LEFT JOIN app.rates c ON c.id=b.units INNER JOIN app.lines d ON d.id=a.id ORDER BY 1,2,3,4";

#[test]
fn filtered_chains_groups_and_order_match_a_single_sqlite_snapshot() {
    let oracle = oracle();
    let three = [RUN, &["rates.db"]].concat();
    let four = [RUN, &["rates.db", "lines.db"]].concat();
    let totals = "COUNT(*) AS n, COUNT(c.rate) AS nr, SUM(c.rate) AS total, MIN(b.units) AS low, MAX(b.units) AS high";
    for (sql, args) in [
        (
            format!(
                "{REPORT_SQL} WHERE a.id >= -9223372036854775808 AND (a.id < 2 OR b.units IS NULL) ORDER BY a.id DESC, b.units"
            ),
            RUN,
        ),
        (
            format!(
                "SELECT a.id, b.units, c.rate {CHAIN} WHERE c.rate IS NOT NULL OR a.id IS NULL ORDER BY 1 DESC NULLS FIRST, 2, 3 DESC"
            ),
            &three,
        ),
        (
            format!(
                "SELECT a.id AS k, {totals} {CHAIN} GROUP BY a.id ORDER BY total DESC NULLS LAST, k"
            ),
            &three,
        ),
        (
            format!("SELECT {totals} {CHAIN} WHERE b.units <> b.units"),
            &three,
        ),
        (
            format!("SELECT a.id, {totals} {CHAIN} WHERE 1 = 0 GROUP BY a.id"),
            &three,
        ),
        (
            format!(
                "SELECT b.units,c.rate {CHAIN} GROUP BY b.units,c.rate ORDER BY 1 NULLS LAST,2"
            ),
            &three,
        ),
        (REPEATED.to_string(), &four),
    ] {
        let w = Workspace::new("federation-chains");
        fixture(&w, &sql);
        let result = w.ok(args);
        compare(&oracle, &sql, &result, true);
        let columns = result["columns"].as_array().unwrap();
        if sql.contains("COUNT(*)") {
            let count = columns.iter().find(|c| c["name"] == "n").unwrap();
            assert_eq!(
                *count,
                json!({"name":"n","input":null,"position":null,"type":"bigint","nullable":false})
            );
            let sum = columns.iter().find(|c| c["name"] == "total").unwrap();
            assert_eq!(
                *sum,
                json!({"name":"total","input":2,"position":0,"type":"bigint","nullable":true})
            );
        }
    }
}

#[test]
fn every_occurrence_needs_approval_and_repeated_reads_need_identical_bytes() {
    let w = Workspace::new("federation-repeated");
    let review = fixture(&w, REPEATED);
    let mut args = [RUN, &["rates.db", "lines.db"]].concat();
    w.refuses(&args[..11], "federation_approval");
    w.refuses(&[&args[..], &["lines.db"]].concat(), "usage");
    args[8] = "absent.db";
    let mut approval = approve(&w);
    approval["snapshots"][3]["sha256"] = json!("a".repeat(64));
    w.write("approval.json", &approval.to_string());
    w.refuses(&args, "federation_approval");
    approve(&w);
    for (field, value) in [
        ("/inputs/2/transfer", json!("deny")),
        ("/inputs/2/source/columns/0/grant", Value::Null),
        ("/inputs/2/proposed/columns/0/nullable", Value::Null),
        ("/inputs/3/source/epoch", json!("43")),
    ] {
        let mut changed = review.clone();
        *changed.pointer_mut(field).unwrap() = value;
        w.write("review.json", &changed.to_string());
        w.refuses(&args, "federation_hold");
    }
    w.write("review.json", &review.to_string());
    args[8] = "ledger.db";
    let db = Connection::open(w.0.join("rates.db")).unwrap();
    db.execute_batch("UPDATE evidence SET document=replace(document,'north-012','north-013')")
        .unwrap();
    approve(&w);
    w.refuses(&args, "federation_evidence");
    db.execute_batch("ALTER TABLE records DROP COLUMN c1")
        .unwrap();
    approve(&w);
    w.refuses(&args, "federation_schema");
    drop(db);
    // A stale digest on a later image wins before decoding the first.
    w.write("ledger.db", "invalid image");
    approve(&w);
    w.write("rates.db", "changed after approval");
    w.refuses(&args, "federation_digest");
}

#[test]
fn reject_ambiguous_order_unsupported_aggregates_and_overflow() {
    let from = "FROM app.ledger a LEFT JOIN app.lines b ON a.id=b.id";
    for sql in [
        format!("{REPORT_SQL} ORDER BY id"),
        format!("{REPORT_SQL} ORDER BY 3"),
        format!("SELECT a.id AS k,b.units AS k {from} ORDER BY k"),
        format!("SELECT COUNT(DISTINCT b.units) AS n {from}"),
        format!("SELECT COUNT(*) OVER () AS n, b.units {from}"),
        format!("SELECT SUM(b.units + 1) AS n {from}"),
        format!("SELECT MIN(b.units) AS n {from} GROUP BY 1"),
    ] {
        let w = Workspace::new("federation-ambiguous");
        let review = questionnaire(&w, &sql);
        w.write("review.json", &review.to_string());
        w.write("cut.json", "{}");
        w.refuses(PLAN, "federation_hold");
    }
    for (sql, code) in [
        (
            format!("SELECT a.id, SUM(b.units) AS n {from}"),
            "federation_operation",
        ),
        (
            format!("SELECT a.id, SUM(b.units) AS n {from} GROUP BY b.units"),
            "federation_operation",
        ),
        (
            format!("SELECT SUM(b.units) AS n {from}"),
            "federation_overflow",
        ),
    ] {
        let w = Workspace::new("federation-group-refusal");
        fixture(&w, &sql);
        w.refuses(RUN, code);
    }
}

#[test]
fn intermediate_explosion_is_bounded_before_grouping_or_filtering() {
    let w = Workspace::new("federation-intermediate");
    fixture(
        &w,
        &format!("SELECT COUNT(*) AS n, MIN(c.rate) AS low {CHAIN} WHERE 1 = 0"),
    );
    let args = [RUN, &["rates.db"]].concat();
    replace(&w, 64, 64);
    assert_eq!(w.ok(&args)["rows"], json!([[0, null]]));
    replace(&w, 64, 65);
    w.refuses(&args, "federation_rows");
}

#[test]
fn grouping_and_order_preserve_reads_without_charging_aliases_as_source_fields() {
    let w = Workspace::new("federation-reads");
    let sql = "SELECT a.id,COUNT(*) AS n,COUNT(b.units) AS matched,SUM(b.units) AS total
               FROM app.ledger a LEFT JOIN app.lines b ON a.id=b.id
               WHERE a.id IS NOT NULL GROUP BY a.id ORDER BY total DESC NULLS LAST,a.id";
    fixture(&w, sql);
    let plan = w.ok(PLAN);
    assert_eq!(plan["inputs"][0]["references"], json!([0, 0, 0, 0, 0]));
    assert_eq!(plan["inputs"][1]["references"], json!([1, 0, 0]));
    compare(&oracle(), sql, &w.ok(RUN), true);
    let inner = sql.replace("LEFT JOIN", "JOIN");
    let review = questionnaire(&w, &inner);
    save(&w, &review);
    approve(&w);
    let result = w.ok(RUN);
    compare(&oracle(), &inner, &result, true);
    assert_eq!(result["columns"][3]["nullable"], false);
    // This extension only applies to the reviewed SQLite dialect.
    w.write(REPORT, "SELECT SUM(b.units) AS total FROM app.ledger a JOIN app.lines b ON a.id=b.id GROUP BY a.id ORDER BY 1");
    for dialect in ["postgres", "mysql", "duckdb"] {
        assert!(w.ok(&["review-plan", REPORT, dialect])["inputs"][0]["references"].is_null());
    }
}
