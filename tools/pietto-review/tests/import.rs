//! Drive the review binary through its public commands. All SQL and dbt files
//! are synthetic. A separate compiler call reopens each published project.
#![forbid(unsafe_code)]

#[path = "../src/bin/pietto-import/manifest_fixture.rs"]
mod fixture;

use fixture::{ID, UP, sample};
use pietto_review::run;
use serde_json::{Value, json};
use std::{fs, os::unix::fs::symlink, path::PathBuf, process::Command};

const CONTRACT: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../examples/projects/postgres/contract.json"
));
const SQL: &str = "-- Old report\nSELECT l.order_id, COUNT(*) AS n FROM app.lines AS l WHERE l.qty >= 2 GROUP BY l.order_id;\n";
const PLAIN: &[&str] = &[
    "postgres",
    "legacy/report.sql",
    "warehouse",
    "contract.json",
    "report",
    "reviews/first",
];
const DBT: &[&str] = &[
    "dbt-postgres",
    "legacy",
    ID,
    "warehouse",
    "contract.json",
    "report",
    "reviews/first",
];
const SCAN: &[&str] = &["scan", "legacy", "postgres"];
const CHANGES: &[&str] = &["changes", "reviews/first"];
const RAW: &str = "legacy/models/report.sql";
const BUILT: &str = "legacy/target/compiled/trial/models/report.sql";
const MANIFEST: &str = "legacy/target/manifest.json";

struct Workspace(PathBuf);

impl Drop for Workspace {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

impl Workspace {
    fn new(test: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("pietto-import-{}-{test}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let space = Self(root);
        for dir in ["legacy", "reviews"] {
            fs::create_dir(space.0.join(dir)).unwrap();
        }
        space.write("contract.json", CONTRACT);
        space
    }

    fn write(&self, path: &str, content: &str) {
        fs::write(self.0.join(path), content).unwrap();
    }

    fn read(&self, path: &str) -> String {
        fs::read_to_string(self.0.join(path)).unwrap()
    }

    fn dbt(&self) {
        let m = sample();
        fs::create_dir_all(self.0.join("legacy/models")).unwrap();
        fs::create_dir_all(self.0.join("legacy/target/compiled/trial/models")).unwrap();
        self.write("legacy/dbt_project.yml", "name: trial\n");
        self.write(MANIFEST, &m.to_string());
        let raw = m["nodes"][ID]["raw_code"].as_str().unwrap();
        self.write(RAW, &format!("{}\r\n", raw.replace('\n', "\r\n")));
        self.write(BUILT, m["nodes"][ID]["compiled_code"].as_str().unwrap());
    }

    fn invoke(&self, args: &[&str]) -> std::process::Output {
        Command::new(env!("CARGO_BIN_EXE_pietto-import"))
            .current_dir(&self.0)
            .args(args)
            .output()
            .unwrap()
    }

    fn ok(&self, args: &[&str]) -> Value {
        let out = self.invoke(args);
        assert!(
            out.status.success() && out.stderr.is_empty(),
            "{args:?}: {out:?}"
        );
        serde_json::from_slice(&out.stdout).unwrap()
    }

    fn refuses(&self, args: &[&str], code: &str) {
        let out = self.invoke(args);
        assert_eq!(out.status.code(), Some(2), "{args:?}: {out:?}");
        assert!(out.stdout.is_empty());
        assert_eq!(
            serde_json::from_slice::<Value>(&out.stderr).unwrap(),
            json!({"error":code})
        );
    }

    fn no_candidate(&self) {
        // The parent must also be free of any partially staged directories.
        assert!(
            fs::read_dir(self.0.join("reviews"))
                .unwrap()
                .next()
                .is_none()
        );
    }

    fn review(&self, labels: &[&str]) -> Value {
        self.review_for("postgres", labels)
    }

    fn review_for(&self, dialect: &str, labels: &[&str]) -> Value {
        let root = self.0.join("reviews/first");
        let project = root.to_str().unwrap();
        let check = |args: &[&str]| -> Value {
            let (exit, out, err) = run(args);
            assert_eq!(exit, 0, "{args:?}");
            assert!(err.is_empty());
            serde_json::from_slice(&out).unwrap()
        };
        assert_eq!(
            check(&["check", "--project", project, "--format", "json"])["ok"],
            true
        );
        let emitted = check(&[
            "emit-sql",
            "--project",
            project,
            "--module",
            "main.pietto",
            "--kind",
            "query",
            "--name",
            "report",
            "--dialect",
            dialect,
            "--emission-contract",
            "contract.json",
            "--format",
            "json",
        ]);
        assert_eq!(emitted["status"], "VERIFIED");
        assert_eq!(emitted["sql"], self.read("reviews/first/generated.sql"));
        let review = pietto_review::context::report(
            "compile",
            project,
            "main.pietto",
            "report",
            dialect,
            "contract.json",
            true,
        );
        assert_eq!(review["document"], emitted);
        assert_eq!(
            self.read("reviews/first/contract.json"),
            self.read("contract.json")
        );
        let report: Value = serde_json::from_str(&self.read("reviews/first/review.json")).unwrap();
        assert_eq!(report["target"], emitted["target"]);
        assert_eq!(report["check"], "passed");
        assert_eq!(report["emission"], "VERIFIED");
        for key in [
            "execution",
            "readback",
            "policy",
            "equivalence",
            "project_freshness",
        ] {
            assert_eq!(report[key], "unknown");
        }
        assert_eq!(report["review"], "pending");
        assert_eq!(report["columns"].as_array().unwrap().len(), labels.len());
        for (i, &label) in labels.iter().enumerate() {
            let column = &emitted["columns"][i];
            assert_eq!(column["label"], label);
            assert_eq!(
                report["columns"][i],
                json!({
                    "ordinal":i,"label":label,"type":column["logical_type"],"nullable":column["nullable"]
                })
            );
        }
        assert_eq!(self.ok(CHANGES)["changed_or_unreadable"], json!([]));
        report
    }
}

fn file<'a>(scan: &'a Value, path: &str) -> &'a Value {
    scan["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["path"] == path)
        .unwrap()
}

#[test]
fn scan_keeps_unselected_and_unreadable_files_without_exposing_sql() {
    let w = Workspace::new("scan");
    w.write("legacy/report.sql", SQL);
    w.write("legacy/script.SQL", "SELECT 'private;note'; SELECT 2");
    w.write("legacy/empty.sql", "  ");
    w.write("legacy/write.sql", "DELETE FROM app.lines");
    symlink("report.sql", w.0.join("legacy/link.sql")).unwrap();
    let undetermined = w.ok(&["scan", "legacy"]);
    assert_eq!(
        file(&undetermined, "report.sql")["status"],
        "dialect_required"
    );
    let scan = w.ok(SCAN);
    assert_eq!(scan, w.ok(SCAN));
    for path in ["legacy/report.sql/", "legacy/report.sql/."] {
        w.refuses(&["scan", path, "postgres"], "invalid_path");
    }
    assert_eq!(scan["execution"], "unknown");
    assert_eq!(scan["binding"], "unknown");
    assert_eq!(file(&scan, "report.sql")["status"], "parsed_unbound");
    assert_eq!(file(&scan, "script.SQL")["queries"], 2);
    assert_eq!(file(&scan, "empty.sql")["status"], "sql_empty");
    assert_eq!(file(&scan, "write.sql")["status"], "sql_not_query");
    assert_eq!(file(&scan, "link.sql")["status"], "not_regular");
    assert!(!scan.to_string().contains("private;note"));
    assert_eq!(w.read("legacy/report.sql"), SQL);
    w.no_candidate();
}

#[test]
fn plain_query_round_trip_and_manual_edits_are_preserved() {
    let w = Workspace::new("plain");
    w.write("legacy/report.sql", SQL);
    assert_eq!(w.ok(PLAIN)["review"], "pending");
    let report = w.review(&["order_id", "n"]);
    assert!(report["source"]["model"].is_null());
    assert_eq!(w.read("legacy/report.sql"), SQL);
    assert_eq!(w.read("reviews/first/original.sql"), SQL);
    w.write("legacy/report.sql", "SELECT qty FROM app.lines");
    let local = w.ok(CHANGES);
    assert_eq!(local["upstream"], "unknown");
    assert_eq!(local["changed_or_unreadable"], json!([]));
    w.write("reviews/first/main.pietto", "# reviewer edit\n");
    fs::remove_file(w.0.join("reviews/first/generated.sql")).unwrap();
    assert_eq!(
        w.ok(CHANGES)["changed_or_unreadable"],
        json!(["main.pietto", "generated.sql"])
    );
    w.refuses(PLAIN, "output_exists");
    assert_eq!(w.read("reviews/first/main.pietto"), "# reviewer edit\n");
    assert!(!w.0.join("reviews/first/generated.sql").exists());
}

#[test]
fn contract_and_publish_failures_leave_no_project_or_staging_files() {
    let w = Workspace::new("rejected");
    w.write("legacy/report.sql", SQL);
    fs::remove_file(w.0.join("contract.json")).unwrap();
    w.refuses(PLAIN, "contract_file");
    w.no_candidate();
    let mut contract: Value = serde_json::from_str(CONTRACT).unwrap();
    contract["sources"][0]["premises"] = json!([]);
    w.write("contract.json", &contract.to_string());
    // Validation fails after the initial project files were written.
    w.refuses(PLAIN, "candidate_emission");
    w.no_candidate();
    w.write("contract.json", CONTRACT);
    let mut inside = PLAIN.to_vec();
    *inside.last_mut().unwrap() = "legacy/converted";
    w.refuses(&inside, "output_path");
    assert!(!w.0.join("legacy/converted").exists());
    w.write("legacy/report.sql", "SELECT * FROM app.lines");
    w.refuses(PLAIN, "sql_unsupported");
    w.no_candidate();
}

#[test]
fn dbt_snapshot_has_one_model_and_preserves_both_texts() {
    let w = Workspace::new("dbt");
    w.dbt();
    let (raw, built, manifest) = (w.read(RAW), w.read(BUILT), w.read(MANIFEST));
    let scan = w.ok(SCAN);
    assert_eq!(scan["manifest"], "inventory");
    assert_eq!(scan["models"].as_array().unwrap().len(), 1);
    let model = &scan["models"][0];
    assert_eq!(model["id"], ID);
    assert_eq!(model["dependencies"], json!([UP]));
    assert_eq!(model["snapshot"], "snapshot_matches_files");
    assert_eq!(model["binding"], "unknown");
    assert_eq!(file(&scan, "models/report.sql")["model_ids"], json!([ID]));
    assert_eq!(file(&scan, "models/report.sql")["status"], "sql_template");
    assert_eq!(file(&scan, "target")["status"], "excluded");
    w.ok(DBT);
    let report = w.review(&["order_id"]);
    assert_eq!(report["source"]["model"], ID);
    assert_eq!(w.read("reviews/first/original.sql"), built);
    assert_eq!(w.read("reviews/first/model.sql"), raw);
    assert_eq!(
        (w.read(RAW), w.read(BUILT), w.read(MANIFEST)),
        (raw, built, manifest)
    );
    for file in ["pietto.toml", "contract.json", "original.sql", "model.sql"] {
        w.write(&format!("reviews/first/{file}"), "edited");
    }
    assert_eq!(
        w.ok(CHANGES)["changed_or_unreadable"],
        json!(["pietto.toml", "contract.json", "original.sql", "model.sql"])
    );
    for key in ["model", "manifest_sha256", "model_sha256"] {
        let mut broken = report.clone();
        broken["source"].as_object_mut().unwrap().remove(key);
        w.write("reviews/first/review.json", &broken.to_string());
        w.refuses(CHANGES, "review_format");
    }
}

#[test]
fn dbt_file_drift_and_consistently_stale_builds_are_distinct() {
    let w = Workspace::new("drift");
    w.dbt();
    let raw = w.read(RAW);
    w.write(RAW, &raw.replace("SELECT  ", "SELECT "));
    // A whitespace change can leave the normalized dbt checksum unchanged.
    assert_eq!(w.ok(SCAN)["models"][0]["snapshot"], "dbt_source_changed");
    w.refuses(DBT, "dbt_source_changed");
    w.write(RAW, &raw);
    let stale = w.read(BUILT).replace("order_id", "qty");
    fs::remove_file(w.0.join(BUILT)).unwrap();
    w.refuses(DBT, "dbt_compiled_file");
    w.write(BUILT, &stale);
    assert_eq!(w.ok(SCAN)["models"][0]["snapshot"], "dbt_compiled_changed");
    w.refuses(DBT, "dbt_compiled_changed");
    let mut manifest = sample();
    manifest["nodes"][ID]["compiled_code"] = json!(stale);
    w.write(MANIFEST, &manifest.to_string());
    assert_eq!(
        w.ok(SCAN)["models"][0]["snapshot"],
        "snapshot_matches_files"
    );
    w.refuses(DBT, "dbt_expansion");
    w.no_candidate();
}

#[test]
fn verified_projections_are_bound_to_target_and_namespace() {
    for (dialect, ns, sql, labels) in [
        (
            "mysql",
            "app",
            "SELECT e.seq, e.delta_cents AS amount FROM app.entries AS e",
            vec!["seq", "amount"],
        ),
        (
            "duckdb",
            "arrow",
            "SELECT wait_minutes AS minutes FROM visits",
            vec!["minutes"],
        ),
        (
            "sqlite",
            "main",
            "SELECT id, occurred_at FROM main.events",
            vec!["id", "occurred_at"],
        ),
    ] {
        let w = Workspace::new(dialect);
        let example = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/projects")
            .join(dialect)
            .join("contract.json");
        let contract = fs::read_to_string(example).unwrap();
        let mut cmd = PLAIN.to_vec();
        cmd[0] = dialect;
        cmd[2] = ns;
        w.write(cmd[1], sql);
        w.refuses(&cmd, "contract_target");
        w.write("contract.json", &contract);
        cmd[2] = "wrong";
        w.refuses(&cmd, "sql_source");
        cmd[2] = ns;
        for suffix in [" LIMIT ALL", " WHERE 1 = 1", " ORDER BY 1"] {
            w.write(cmd[1], &format!("{sql}{suffix}"));
            w.refuses(&cmd, "sql_unsupported");
        }
        w.no_candidate();
        w.write(cmd[1], sql);
        w.ok(&cmd);
        let review = w.review_for(dialect, &labels);
        assert_eq!(review["target"]["family"], dialect);
        assert_eq!(w.read("reviews/first/original.sql"), sql);
    }
}

#[test]
fn closed_ctes_preserve_scope_and_reject_untranslated_blocks() {
    let w = Workspace::new("cte");
    for (sql, reason) in [
        (
            "WITH RECURSIVE r AS (SELECT qty FROM app.lines) SELECT qty FROM r",
            "sql_unsupported",
        ),
        (
            "WITH r AS MATERIALIZED (SELECT qty FROM app.lines) SELECT qty FROM r",
            "sql_unsupported",
        ),
        (
            "WITH r AS (SELECT qty FROM app.lines) SELECT qty FROM app.lines",
            "sql_unused_cte",
        ),
        (
            "WITH lines AS (SELECT qty FROM app.lines) SELECT qty FROM lines",
            "sql_identifier",
        ),
    ] {
        w.write(PLAIN[1], sql);
        w.refuses(PLAIN, reason);
    }
    w.no_candidate();
    let sql = "WITH raw_lines AS (SELECT qty FROM app.lines), qty_rows AS (SELECT qty AS amount FROM raw_lines WHERE qty > 0) SELECT amount FROM qty_rows";
    w.write(PLAIN[1], sql);
    w.ok(PLAIN);
    w.review(&["amount"]);
    let src = w.read("reviews/first/main.pietto");
    assert!(src.contains("    let raw_lines:") && src.contains("    let qty_rows:"));
}

#[test]
fn join_occurrences_use_query_order_and_keep_outer_nullability() {
    let w = Workspace::new("join");
    let mut c: Value = serde_json::from_str(CONTRACT).unwrap();
    let mut right = c["sources"][0].clone();
    right["selector"]["name"] = json!("extras");
    right["relation"]["name"] = json!("extras");
    c["sources"].as_array_mut().unwrap().insert(0, right);
    w.write("contract.json", &c.to_string());
    w.write(PLAIN[1], SQL);
    w.refuses(PLAIN, "contract_sources");
    w.write(PLAIN[1],"SELECT a.order_id AS oid, b.qty AS amount FROM app.lines AS a LEFT JOIN app.extras AS b ON a.order_id=b.order_id WHERE a.qty > 0");
    w.ok(PLAIN);
    let report = w.review(&["oid", "amount"]);
    let occ = &report["source"]["occurrences"];
    assert_eq!(occ[0]["project_source"], "lines");
    assert_eq!(occ[1]["project_source"], "extras");
    assert_eq!(report["columns"][1]["nullable"], true);
}

#[test]
fn plan_binds_the_sql_and_complete_ordered_occurrences() {
    let w = Workspace::new("plan");
    let sql = "SELECT a.id,b.units FROM app.ledger a LEFT JOIN app.ledger b ON a.id=b.id";
    w.write(PLAIN[1], sql);
    let generate = ["review-plan", PLAIN[1], "postgres"];
    let inspect = ["review-plan", PLAIN[1], "postgres", "plan.json"];
    let template = w.ok(&generate);
    assert_eq!(template["inputs"][1]["references"], json!(["id", "units"]));
    w.write("plan.json", &template.to_string());
    let result = w.ok(&inspect);
    assert_eq!(result["status"], "hold");
    assert_eq!(result["authorization"], "unknown");
    let mut bad = template.clone();
    bad["inputs"].as_array_mut().unwrap().swap(0, 1);
    w.write("plan.json", &bad.to_string());
    w.refuses(&inspect, "plan_inputs");
    w.write(
        "plan.json",
        r#"{"common_snapshot":null,"common_snapshot":"second"}"#,
    );
    w.refuses(&inspect, "invalid_or_duplicate_json");
    w.write("plan.json", &template.to_string());
    w.write(PLAIN[1], &format!("{sql}\n"));
    w.refuses(&inspect, "plan_identity");
    w.no_candidate();
}

#[test]
fn finite_replays_reject_duplicate_keys_and_leave_the_input_alone() {
    let w = Workspace::new("replay");
    for (cmd, doc) in [
        (
            "replay-events",
            json!({"window_ms":5,"allowed_lateness_ms":0,"events":[{"kind":"add","time_ms":4,"id":"one","key":"k"}]}),
        ),
        (
            "replay-graph",
            json!({"mode":"distinct","anchors":[1],"edges":[[1,2],[2,1]]}),
        ),
    ] {
        let args = [cmd, "replay.json"];
        w.write(args[1], r#"{"a":1,"\u0061":2}"#);
        w.refuses(&args, "invalid_or_duplicate_json");
        w.write(args[1], &doc.to_string());
        assert!(w.ok(&args).is_object());
        assert_eq!(w.read(args[1]), doc.to_string());
    }
    w.no_candidate();
}

#[test]
fn typed_cte_with_positional_aggregates_round_trips_through_the_public_compiler() {
    let w = Workspace::new("typed-cte");
    let sql = "WITH r(item,amount) AS (SELECT order_id,qty FROM app.lines WHERE qty >= CAST(0 AS pg_catalog.int8)) SELECT item, COUNT(1) AS n, CAST(SUM(CAST(amount AS pg_catalog.int8)) AS pg_catalog.int8) AS total FROM r GROUP BY 1 ORDER BY 2 DESC NULLS LAST";
    w.write("legacy/report.sql", sql);
    w.ok(PLAIN);
    let report = w.review(&["item", "n", "total"]);
    assert_eq!(
        report["outline"]["blocks"][0]["cte_columns"],
        json!(["item", "amount"])
    );
    assert_eq!(w.read("reviews/first/original.sql"), sql);
    let code = w.read("reviews/first/main.pietto");
    for line in [
        "item = order_id",
        "amount = qty",
        "group by item",
        "n = count()",
        "total = sum(amount)",
        "order by n desc",
    ] {
        assert!(code.contains(line), "{line} in {code}");
    }
}

#[test]
fn postgres_filter_keeps_the_signed_minimum_and_rejects_out_of_range_casts() {
    let w = Workspace::new("signed-min");
    let write = |value: &str| {
        w.write(
            "legacy/report.sql",
            &format!("SELECT order_id FROM app.lines WHERE qty = CAST({value} AS bigint)"),
        )
    };
    for value in ["-9223372036854775809", "9223372036854775808"] {
        write(value);
        w.refuses(PLAIN, "sql_unsupported");
        w.no_candidate();
    }
    write("-9223372036854775808");
    w.ok(PLAIN);
    w.review(&["order_id"]);
    assert!(
        w.read("reviews/first/generated.sql")
            .contains("CAST(-9223372036854775808 AS pg_catalog.int8)")
    );
}

#[test]
fn comparison_preserves_case_distinct_arrow_columns() {
    let w = Workspace::new("arrow-case");
    let mut doc: Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/projects/duckdb/contract.json"
    )))
    .unwrap();
    let mut second = doc["sources"][0]["fields"][0].clone();
    second["ordinal"] = json!(1);
    second["name"] = json!("previous");
    second["column"] = json!("WAIT_MINUTES");
    doc["sources"][0]["fields"]
        .as_array_mut()
        .unwrap()
        .push(second);
    w.write("arrow.json", &doc.to_string());
    assert_eq!(
        w.ok(&["compare-contracts", "arrow.json", "arrow.json"])["changed"],
        false
    );
}

#[test]
fn snapshot_comparison_distinguishes_missing_evidence_from_unaffected_keys() {
    let w = Workspace::new("compare");
    const DIFF: &[&str] = &["compare-contracts", "contract.json", "later.json"];
    const WITH_KEYS: &[&str] = &[
        "compare-contracts",
        "contract.json",
        "later.json",
        "keys.json",
    ];
    let mut next: Value = serde_json::from_str(CONTRACT).unwrap();
    let selector = next["sources"][0]["selector"].clone();
    let key = json!({"selector":selector, "fields":["order_id","qty"]});
    let other = json!({"selector":selector, "fields":["order_id"]});
    w.write("keys.json", &json!([other, key]).to_string());
    w.write("later.json", &next.to_string());
    let same = w.ok(DIFF);
    assert_eq!(same["changed"], false);
    assert_eq!(same["key_evidence"], "unknown");
    assert_eq!(w.ok(WITH_KEYS)["affected_keys"], json!([]));
    let mut bounds = next.clone();
    let max = &mut bounds["sources"][0]["fields"][1]["representation"]["domain"]["max"];
    *max = json!("1234");
    w.write("later.json", &bounds.to_string());
    let changed = w.ok(WITH_KEYS);
    assert_eq!(changed["affected_keys"], json!([key]));
    assert_eq!(
        changed["sources"][0]["fields"][0]["representation_changes"],
        json!(["domain"])
    );
    assert!(!changed.to_string().contains("1234"));
    w.write(
        "later.json",
        &bounds
            .to_string()
            .replace("\"1234\"", "18446744073709551616"),
    );
    w.refuses(WITH_KEYS, "contract_number");
    let f = &mut next["sources"][0]["fields"][1];
    f["column"] = json!("counted");
    f["representation"]["storage"]["kind"] = json!("pg_int4");
    f["representation"]["nullable"] = json!(true);
    next["sources"][0]["fields"][2]["name"] = json!("cents");
    w.write("later.json", &next.to_string());
    let report = w.ok(WITH_KEYS);
    assert_eq!(report["affected_keys"], json!([key]));
    let fields = &report["sources"][0]["fields"];
    assert_eq!(fields[0]["before"]["column"], "qty");
    assert_eq!(fields[0]["after"]["storage"], "pg_int4");
    assert_eq!(fields[0]["after"]["nullable"], true);
    assert_eq!(
        fields[0]["representation_changes"],
        json!(["nullable", "storage"])
    );
    assert_eq!(fields[1]["status"], "removed");
    assert_eq!(fields[2]["status"], "added");
    assert_eq!(report["equivalence"], "unknown");
    let new = next.clone();
    next["sources"] = json!([]);
    w.write("later.json", &next.to_string());
    assert_eq!(w.ok(WITH_KEYS)["affected_keys"], json!([other, key]));
    next = new;
    next["target"]["release"] = json!("18.7");
    w.write("later.json", &next.to_string());
    assert_eq!(w.ok(WITH_KEYS)["affected_keys"], json!([other, key]));
    w.write("keys.json", &json!([key, key]).to_string());
    w.refuses(WITH_KEYS, "contract_keys");
    w.write(
        "keys.json",
        &json!([{"selector":selector,"fields":["unknown"]}]).to_string(),
    );
    w.refuses(WITH_KEYS, "contract_keys");
    let original = next.clone();
    next["sources"][0]["fields"][0]["column"] = json!("COUNTED");
    w.write("later.json", &next.to_string());
    assert_eq!(w.ok(DIFF)["changed"], true);
    for family in ["mysql", "sqlite"] {
        next["target"]["family"] = json!(family);
        w.write("later.json", &next.to_string());
        w.refuses(DIFF, "contract_fields");
    }
    next = original;
    next["sources"][0]["fields"][0]["name"] = json!("qty");
    w.write("later.json", &next.to_string());
    w.refuses(DIFF, "contract_fields");
    w.write("later.json", r#"{"format":1,"format":2}"#);
    w.refuses(DIFF, "invalid_or_duplicate_json");
    assert_eq!(w.read("contract.json"), CONTRACT);
    w.no_candidate();
}
