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

    fn use_example_contract(&self, dialect: &str) {
        let example = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/projects")
            .join(dialect)
            .join("contract.json");
        self.write("contract.json", &fs::read_to_string(example).unwrap());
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
    w.write("legacy/end.sql", "SELECT 1 END; DROP TABLE app.lines");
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
    // The SQL parser stops at the END without an error.
    assert_eq!(file(&scan, "end.sql")["status"], "sql_syntax");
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
fn dbt_ctes_preserve_one_exact_source_expansion_without_hidden_joins() {
    use sha2::{Digest, Sha256};
    use std::fmt::Write;

    let w = Workspace::new("dbt-cte");
    w.dbt();
    let call = "{{ source('shop', 'lines') }}";
    let write = |raw: &str, compiled: &str| {
        let mut manifest = sample();
        let node = &mut manifest["nodes"][ID];
        let mut checksum = String::new();
        for byte in Sha256::digest(raw.as_bytes()) {
            write!(&mut checksum, "{byte:02x}").unwrap();
        }
        node["checksum"]["checksum"] = json!(checksum);
        node["raw_code"] = json!(raw);
        node["compiled_code"] = json!(compiled);
        w.write(MANIFEST, &manifest.to_string());
        w.write(RAW, raw);
        w.write(BUILT, compiled);
    };
    let first = format!("r AS (SELECT order_id, qty FROM {call})");
    let self_join = "SELECT a.order_id FROM r a JOIN r b ON a.order_id = b.order_id";
    for raw in [
        format!("WITH RECURSIVE {first} SELECT order_id FROM r"),
        format!("WITH {first} {self_join}"),
        format!("WITH {first}, paired AS ({self_join}) SELECT order_id FROM paired"),
    ] {
        write(&raw, &raw.replace(call, fixture::REL));
        w.refuses(DBT, "dbt_dependency");
        w.no_candidate();
    }
    let raw = format!(
        "WITH {first}, kept(item) AS (SELECT order_id FROM r WHERE qty > 1) SELECT item FROM kept"
    );
    let compiled = raw.replace(call, fixture::REL);
    write(&raw, &compiled.replace("qty > 1", "qty > 2"));
    w.refuses(DBT, "dbt_expansion");
    w.no_candidate();
    write(&raw, &compiled);
    w.ok(DBT);
    let report = w.review(&["item"]);
    assert_eq!(report["source"]["model"], ID);
    assert_eq!(
        report["outline"]["blocks"][1]["cte_columns"],
        json!(["item"])
    );
    assert_eq!(w.read("reviews/first/model.sql"), raw);
    assert_eq!(w.read("reviews/first/original.sql"), compiled);
    let code = w.read("reviews/first/main.pietto");
    assert!(code.contains("let kept:") && code.contains("where qty > 1"));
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
        let mut cmd = PLAIN.to_vec();
        cmd[0] = dialect;
        cmd[2] = ns;
        w.write(cmd[1], sql);
        w.refuses(&cmd, "contract_target");
        w.use_example_contract(dialect);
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
fn decimal_columns_keep_width_scale_and_nullability_including_unread_inputs() {
    for (dialect, ns, table, kind, p, s) in [
        ("postgres", "warehouse", "app.lines", "pg_numeric", 65, 65),
        ("mysql", "app", "app.entries", "my_decimal", 65, 30),
        ("duckdb", "arrow", "visits", "arrow_decimal128", 38, 38),
    ] {
        let w = Workspace::new(&format!("decimal-{dialect}"));
        w.use_example_contract(dialect);
        let mut cmd = PLAIN.to_vec();
        cmd[0] = dialect;
        cmd[2] = ns;
        let mut contract: Value = serde_json::from_str(&w.read("contract.json")).unwrap();
        let fields = contract["sources"][0]["fields"].as_array_mut().unwrap();
        for (name, precision, scale, nullable) in [
            ("price", 12, 2, true),
            ("gross_fee", p, s, false),
            ("unused_fee", 1, 0, false),
        ] {
            fields.push(json!({
                "ordinal": fields.len(), "column":name, "name":name,
                "representation":{
                    "storage":{"kind":kind,"precision":precision,"scale":scale},
                    "domain":{"kind":"decimal","precision":precision,"scale":scale},
                    "nullable":nullable
                }
            }));
        }
        let sql = format!("SELECT price AS amount, gross_fee FROM {table} WHERE price IS NULL");
        w.write(cmd[1], &sql);
        // A malformed representation must fail even without a reference in SQL.
        let last = fields.len() - 1;
        for (precision, scale) in [(0, 0), (1, 2), (p + 1, 0), (p, s + 1)] {
            let mut invalid = contract.clone();
            let repr = &mut invalid["sources"][0]["fields"][last]["representation"];
            for key in ["storage", "domain"] {
                repr[key]["precision"] = json!(precision);
                repr[key]["scale"] = json!(scale);
            }
            w.write("contract.json", &invalid.to_string());
            w.refuses(&cmd, "sql_storage");
        }
        for (key, value) in [
            ("domain", json!(1)),
            ("storage", json!(null)),
            ("storage", json!("0")),
        ] {
            let mut invalid = contract.clone();
            invalid["sources"][0]["fields"][last]["representation"][key]["scale"] = value;
            w.write("contract.json", &invalid.to_string());
            w.refuses(&cmd, "sql_storage");
        }
        w.no_candidate();
        w.write("contract.json", &contract.to_string());
        w.ok(&cmd);
        let report = w.review_for(dialect, &["amount", "gross_fee"]);
        for (i, precision, scale, nullable) in [(0, 12, 2, true), (1, p, s, false)] {
            let col = &report["columns"][i];
            assert_eq!(col["type"]["name"], "Decimal");
            assert_eq!(
                col["type"]["parameters"],
                json!({"precision":precision,"scale":scale})
            );
            assert_eq!(col["nullable"], nullable);
        }
        let code = w.read("reviews/first/main.pietto");
        assert!(code.contains("unused_fee: Decimal(1, 0)\n"));
        assert!(code.contains("where price is None"));
    }
}

#[test]
fn direct_filters_round_trip_the_signed_minimum_and_reject_overflow() {
    for (dialect, ns, table, column, expected) in [
        (
            "postgres",
            "warehouse",
            "app.lines",
            "order_id",
            "CAST(-9223372036854775808 AS pg_catalog.int8)",
        ),
        (
            "mysql",
            "app",
            "app.entries",
            "seq",
            "CAST(-9223372036854775808 AS SIGNED)",
        ),
        (
            "duckdb",
            "arrow",
            "visits",
            "wait_minutes",
            "CAST(-9223372036854775808 AS BIGINT)",
        ),
        (
            "sqlite",
            "main",
            "main.events",
            "id",
            "(-9223372036854775808)",
        ),
    ] {
        let w = Workspace::new(&format!("signed-min-{dialect}"));
        w.use_example_contract(dialect);
        let mut cmd = PLAIN.to_vec();
        cmd[0] = dialect;
        cmd[2] = ns;
        let write = |value: &str| {
            w.write(
                cmd[1],
                &format!("SELECT {column} FROM {table} WHERE {column} >= {value}"),
            )
        };
        for value in ["-9223372036854775809", "9223372036854775808"] {
            write(value);
            w.refuses(&cmd, "sql_unsupported");
            w.no_candidate();
        }
        write("-9223372036854775808");
        w.ok(&cmd);
        w.review_for(dialect, &[column]);
        let sql = w.read("reviews/first/generated.sql");
        assert!(sql.contains(&format!(">= {expected}")), "{dialect}: {sql}");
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
    next["target"]["release"] = json!("17.0");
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

const MYSQL: [&str; 6] = [
    "mysql",
    "legacy/report.sql",
    "app",
    "contract.json",
    "report",
    "reviews/first",
];

fn mysql_report(name: &str, precision: u8, joined: bool) -> Workspace {
    let w = Workspace::new(name);
    w.use_example_contract("mysql");
    let mut contract: Value = serde_json::from_str(&w.read("contract.json")).unwrap();
    let sources = contract["sources"].as_array_mut().unwrap();
    let fields = sources[0]["fields"].as_array_mut().unwrap();
    fields.push(
        json!({"ordinal":fields.len(),"name":"price","column":"price","representation":{
            "storage":{"kind":"my_decimal","precision":precision,"scale":2},
            "domain":{"kind":"decimal","precision":precision,"scale":2},"nullable":true
        }}),
    );
    if joined {
        let mut other = sources[0].clone();
        other["selector"]["name"] = json!("items");
        other["relation"]["name"] = json!("items");
        sources.push(other);
    }
    w.write("contract.json", &contract.to_string());
    w
}

#[test]
fn mysql_counts_keep_the_input_grain_and_do_not_turn_nullable_counts_into_rows() {
    let w = mysql_report("counts", 12, false);
    w.write(MYSQL[1],"SELECT delta_cents, COUNT(price) AS n, COUNT(1) AS qty FROM app.entries GROUP BY delta_cents");
    w.ok(&MYSQL);
    w.review_for("mysql", &["delta_cents", "n", "qty"]);
    let program = w.read("reviews/first/main.pietto");
    assert!(program.contains("n = count(price)") && program.contains("qty = count()"));
    for kind in ["left", "inner"] {
        let w = mysql_report(kind, 12, true);
        let relation =
            format!("FROM app.entries AS a {kind} JOIN app.`items` AS b ON a.seq = b.seq");
        let sql = format!("SELECT a.seq AS k, COUNT(*) AS n {relation} GROUP BY a.seq");
        for (bad, code) in [
            (sql.replace("COUNT(*)", "COUNT(b.seq)"), "candidate_check"),
            (
                sql.replace("COUNT(*)", "COUNT(DISTINCT b.seq)"),
                "sql_unsupported",
            ),
            (sql.replace("COUNT(*)", "COUNT (*)"), "sql_unsupported"),
            (sql.replace("COUNT(*)", "SUM(b.price)"), "sql_unsupported"),
            (sql.replace("= b.seq", "= a.seq"), "sql_unsupported"),
            (
                sql.replace("GROUP BY a.seq", "GROUP BY b.seq"),
                "sql_unsupported",
            ),
        ] {
            w.write(MYSQL[1], &bad);
            w.refuses(&MYSQL, code);
            w.no_candidate();
        }
        w.write(MYSQL[1], &sql);
        w.ok(&MYSQL);
        let r = w.review_for("mysql", &["k", "n"]);
        let inputs = &r["source"]["occurrences"];
        assert_eq!(inputs[0]["binding"], "a");
        assert_eq!(inputs[1]["project_source"], "items");
        assert_eq!(inputs[1]["join"], kind);
        assert!(
            w.read("reviews/first/main.pietto")
                .contains(&format!("{kind} join b on a.seq == b.seq"))
        );
    }
}

#[test]
fn a_mysql_query_that_pietto_wrote_reads_as_without_its_hint() {
    let w = mysql_report("own-hint", 12, false);
    let read = |sql: &str| {
        w.write(MYSQL[1], sql);
        let plan = w.ok(&["review-plan", MYSQL[1], "mysql"]);
        let effects = w.ok(&["review-effects", MYSQL[1], "mysql"]);
        w.ok(&MYSQL);
        w.review_for("mysql", &["d"]);
        let generated = w.read("reviews/first/generated.sql");
        fs::remove_dir_all(w.0.join("reviews/first")).unwrap();
        let effect = effects["statements"][0]["effect"].clone();
        (plan["inputs"].clone(), effect, generated)
    };
    let hint = "/*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ ";
    let plain = read("SELECT delta_cents AS d FROM app.entries");
    assert_eq!(plain.0[0]["references"], json!(["delta_cents"]));
    let hinted = format!("SELECT {hint}delta_cents AS d FROM app.entries");
    assert_eq!(read(&hinted), plain);
    let own = plain.2;
    assert_eq!(own.matches(hint).count(), 1);
    assert_eq!(read(&own), read(&own.replace(hint, "")));
    // The hint of a query with an INTERSECT or EXCEPT turns one switch more.
    let effect = |hint: &str| {
        let side = "delta_cents FROM app.entries";
        w.write(
            MYSQL[1],
            &format!("(SELECT {hint}{side}) EXCEPT DISTINCT (SELECT {side})"),
        );
        let effects = w.ok(&["review-effects", MYSQL[1], "mysql"]);
        effects["statements"][0]["effect"].clone()
    };
    let set = hint.replace("firstmatch=on", "firstmatch=on,hash_set_operations=off");
    assert_eq!(effect("")["kind"], "set");
    assert_eq!(effect(&set), effect(""));
}

#[test]
fn mysql_amount_sum_needs_a_specific_non_null_integer_key_and_native_result_width() {
    let sql = "SELECT SUM(price) AS total FROM app.entries";
    let mut cmd = MYSQL.to_vec();
    cmd.extend(["--assume-unique", "entries.seq"]);
    let w = mysql_report("no-assumptions", 12, false);
    w.write(MYSQL[1], sql);
    w.refuses(&MYSQL, "sql_unique");
    for key in [
        "seq",
        "other.seq",
        "entries.price",
        "entries.absent",
        "entries.seq.more",
    ] {
        let mut invalid = cmd.clone();
        invalid[7] = key;
        w.refuses(&invalid, "sql_unique");
    }
    for unrelated in [
        "SELECT seq FROM app.entries",
        "SELECT COUNT(*) AS n FROM app.entries",
        "SELECT SUM(price) AS total FROM app.entries WHERE seq > 0",
        "SELECT SUM(price) AS total FROM app.entries GROUP BY seq",
        "SELECT a.seq, COUNT(b.seq) AS qty FROM app.entries a LEFT JOIN app.entries b ON a.seq = b.seq GROUP BY a.seq",
    ] {
        w.write(MYSQL[1], unrelated);
        w.refuses(&cmd, "sql_unique");
    }
    w.write(MYSQL[1], sql);
    let mut c: Value = serde_json::from_str(&w.read("contract.json")).unwrap();
    c["sources"][0]["fields"][0]["representation"]["nullable"] = json!(true);
    w.write("contract.json", &c.to_string());
    w.refuses(&cmd, "sql_unique");
    w.no_candidate();
    let w = mysql_report("too-wide", 44, false);
    w.write(MYSQL[1], sql);
    w.refuses(&cmd, "sql_unsupported");
    w.no_candidate();
    for precision in [12, 43] {
        let w = mysql_report("sum", precision, false);
        w.write(MYSQL[1], sql);
        w.ok(&cmd);
        let r = w.review_for("mysql", &["total"]);
        assert_eq!(r["columns"][0]["nullable"], true);
        assert_eq!(
            r["columns"][0]["type"]["parameters"],
            json!({"precision":precision+22,"scale":2})
        );
        assert!(
            w.read("reviews/first/main.pietto")
                .contains("imported_key = unique(seq)")
        );
    }
}

#[test]
fn mysql_proposal_names_both_key_identities_and_binds_approval_to_the_assumption() {
    use std::os::unix::fs::PermissionsExt;
    let w = mysql_report("proposed-sum", 12, false);
    fs::set_permissions(w.0.join("reviews"), fs::Permissions::from_mode(0o700)).unwrap();
    let mut c: Value = serde_json::from_str(&w.read("contract.json")).unwrap();
    c["sources"][0]["fields"][0]["column"] = json!("actual_id");
    c["sources"][0]["fields"][1]["column"] = json!("seq");
    w.write("contract.json", &c.to_string());
    w.write(MYSQL[1], "SELECT SUM(price) AS total FROM app.entries");
    let mut cmd = MYSQL.to_vec();
    cmd[0] = "propose-mysql";
    cmd.extend(["--assume-unique", "entries.seq"]);
    let proposal = w.ok(&cmd);
    let sha = proposal["sha256"].as_str().unwrap();
    let receipt: Value =
        serde_json::from_str(proposal["files"]["approval.json"].as_str().unwrap()).unwrap();
    assert_eq!(
        receipt["assumed_unique"],
        json!({"field":"entries.seq","namespace":"app","relation":"entries","physical_column":"actual_id","verification":"not_checked"})
    );
    cmd[0] = "apply-mysql";
    cmd.insert(6, sha);
    w.refuses(&cmd[..7], "sql_unique");
    cmd[8] = "entries.delta_cents";
    w.refuses(&cmd, "action_stale");
    w.no_candidate();
    cmd[8] = "entries.seq";
    w.ok(&cmd);
    let r = w.review_for("mysql", &["total"]);
    assert_eq!(r["source"]["assumed_unique"], receipt["assumed_unique"]);
    w.ok(&["verify-mysql", MYSQL[5], sha]);
}

#[test]
fn duckdb_grouped_counts_keep_source_order_nullable_keys_and_explicit_sorting() {
    let w = Workspace::new("duck-counts");
    w.use_example_contract("duckdb");
    let mut contract: Value = serde_json::from_str(&w.read("contract.json")).unwrap();
    let mut right = contract["sources"][0].clone();
    right["selector"]["name"] = json!("partners");
    right["relation"]["name"] = json!("partners");
    right["fields"][0]["column"] = json!("region");
    right["fields"][0]["representation"]["nullable"] = json!(false);
    contract["sources"].as_array_mut().unwrap().insert(0, right);
    w.write("contract.json", &contract.to_string());
    let mut cmd = PLAIN.to_vec();
    cmd[0] = "duckdb";
    cmd[2] = "arrow";
    let sql = "SELECT b.region AS k, COUNT(1) AS n FROM visits a LEFT JOIN partners b ON a.wait_minutes=b.region GROUP BY 1 ORDER BY 2 DESC NULLS LAST\n-- Generated by example\n";
    for (bad, reason) in [
        (
            sql.replace("COUNT(1)", "COUNT(DISTINCT a.wait_minutes)"),
            "sql_unsupported",
        ),
        (
            sql.replace("COUNT(1)", "SUM(a.wait_minutes)"),
            "sql_unsupported",
        ),
        (sql.replace("GROUP BY 1", "GROUP BY 2"), "sql_unsupported"),
        (sql.replace("BY 2 DESC", "BY 1 DESC"), "sql_unsupported"),
        (sql.replace("BY 2 DESC", "BY 3 DESC"), "sql_unsupported"),
        (sql.replace("DESC NULLS LAST", "DESC"), "sql_unsupported"),
        (
            sql.replace("DESC NULLS LAST", "NULLS LAST"),
            "sql_unsupported",
        ),
        (sql.replace("LEFT JOIN", "FULL JOIN"), "sql_unsupported"),
        (
            sql.replace("COUNT(1)", "COUNT(b.region)"),
            "candidate_check",
        ),
        (
            sql.replace("partners b", "partners A")
                .replace("b.region", "A.region"),
            "sql_source",
        ),
        (sql.replace("=b.region", ">b.region"), "sql_unsupported"),
        (
            sql.replace("example", "example\rWHERE a.wait_minutes = 7"),
            "sql_source",
        ),
        (
            sql.replace("example", "example\nWHERE a.wait_minutes = 7"),
            "sql_source",
        ),
        (sql.replace("example", "{{ input }}"), "sql_template"),
    ] {
        w.write(cmd[1], &bad);
        w.refuses(&cmd, reason);
    }
    w.no_candidate();
    let mut inner = cmd.clone();
    inner[5] = "reviews/inner";
    w.write(
        cmd[1],
        &sql.replace("LEFT JOIN", "INNER JOIN")
            .replace("COUNT(1)", "COUNT(b.region)"),
    );
    w.ok(&inner);
    assert!(w.read("reviews/inner/main.pietto").contains("n = count()"));
    w.write(cmd[1], sql);
    w.ok(&cmd);
    let review = w.review_for("duckdb", &["k", "n"]);
    assert_eq!(w.read("reviews/first/original.sql"), sql);
    assert_eq!(review["columns"][0]["nullable"], true);
    assert_eq!(review["columns"][1]["nullable"], false);
    assert_eq!(
        review["source"]["occurrences"][0]["project_source"],
        "visits"
    );
    assert_eq!(review["source"]["occurrences"][1]["join"], "left");
    let block = &review["outline"]["blocks"][0];
    assert_eq!(block["group_by"], json!(["1"]));
    assert_eq!(block["order_by"][0]["nulls"], "last");
    let program = w.read("reviews/first/main.pietto");
    assert!(
        program.contains("left join b on a.wait_minutes == b.wait_minutes")
            && program.contains("group by b.wait_minutes")
            && program.contains("n = count()")
            && program.contains("order by n desc")
    );
}

#[test]
fn duckdb_filter_and_count_preserve_nullable_column_reads() {
    let w = Workspace::new("duck-filter");
    w.use_example_contract("duckdb");
    let sql = "SELECT wait_minutes AS minutes, COUNT(wait_minutes) AS known, COUNT(*) AS n FROM visits WHERE wait_minutes IS NULL OR wait_minutes >= 3 GROUP BY wait_minutes";
    let mut cmd = PLAIN.to_vec();
    cmd[0] = "duckdb";
    cmd[2] = "arrow";
    w.write(cmd[1], sql);
    w.ok(&cmd);
    w.review_for("duckdb", &["minutes", "known", "n"]);
    let program = w.read("reviews/first/main.pietto");
    assert!(
        program.contains("where wait_minutes is None or wait_minutes >= 3")
            && program.contains("known = count(wait_minutes)")
            && program.contains("n = count()")
    );
}

#[test]
fn duckdb_sums_need_the_checked_cast_or_a_decimal_column() {
    let w = Workspace::new("duck-sums");
    w.use_example_contract("duckdb");
    let mut contract: Value = serde_json::from_str(&w.read("contract.json")).unwrap();
    contract["sources"][0]["fields"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "ordinal":1,"column":"fee","name":"fee",
            "representation":{
                "storage":{"kind":"arrow_decimal128","precision":19,"scale":0},
                "domain":{"kind":"decimal","precision":19,"scale":0},
                "nullable":true
            }
        }));
    let mut joined = contract.clone();
    let mut right = contract["sources"][0].clone();
    right["selector"]["name"] = json!("partners");
    right["relation"]["name"] = json!("partners");
    joined["sources"].as_array_mut().unwrap().push(right);
    w.write("contract.json", &contract.to_string());
    let mut cmd = PLAIN.to_vec();
    cmd[0] = "duckdb";
    cmd[2] = "arrow";
    let checked = "CAST(SUM(wait_minutes) AS BIGINT)";
    let guard = |tested: &str, added: &str, empty: &str, fallback: &str| {
        format!(
            "CASE WHEN MAX({tested}) IS NULL THEN {empty} ELSE COALESCE(SUM({added}), {fallback}) END"
        )
    };
    let sql = format!(
        "SELECT wait_minutes AS k, COUNT(*) AS n, {checked} AS total, SUM(fee) AS fees FROM visits GROUP BY 1 ORDER BY 2 DESC NULLS LAST"
    );
    // DuckDB sums BIGINT as HUGEINT and never fails within it. Any form but
    // the checked cast changes the result type or loses the overflow failure.
    for bad in [
        sql.replace(checked, "SUM(wait_minutes)"),
        sql.replace(checked, "SUM(wait_minutes)::BIGINT"),
        sql.replace(checked, "TRY_CAST(SUM(wait_minutes) AS BIGINT)"),
        sql.replace(checked, "CAST(SUM(wait_minutes) AS INTEGER)"),
        sql.replace(checked, "CAST(SUM(wait_minutes) AS HUGEINT)"),
        sql.replace(checked, "CAST(SUM(DISTINCT wait_minutes) AS BIGINT)"),
        sql.replace(checked, "CAST(COUNT(wait_minutes) AS BIGINT)"),
        sql.replace(checked, "CAST(SUM(fee) AS BIGINT)"),
        sql.replace(checked, "CAST(wait_minutes AS BIGINT)"),
        sql.replace("SUM(fee)", "CAST(SUM(fee) AS DECIMAL(38,0))"),
        sql.replace("SUM(fee)", "SUM(DISTINCT fee)"),
        // The generated guard keeps HUGEINT on an int64 column, and it must
        // test and add the same column with the exact NULL and zero results.
        sql.replace(
            "SUM(fee)",
            &guard("wait_minutes", "wait_minutes", "NULL", "0"),
        ),
        sql.replace("SUM(fee)", &guard("wait_minutes", "fee", "NULL", "0")),
        sql.replace("SUM(fee)", &guard("fee", "fee", "NULL", "1")),
        sql.replace("SUM(fee)", &guard("fee", "fee", "0", "0")),
        // A sum can be NULL, so its position depends on the NULL order.
        sql.replace("BY 2 DESC", "BY 3 DESC"),
        sql.replace("BY 2 DESC", "BY 4 DESC"),
    ] {
        w.write(cmd[1], &bad);
        w.refuses(&cmd, "sql_unsupported");
    }
    // Pietto sums a Decimal over one source read only.
    w.write("contract.json", &joined.to_string());
    w.write(
        cmd[1],
        "SELECT a.wait_minutes AS k, SUM(a.fee) AS fees FROM visits a INNER JOIN partners b ON a.wait_minutes=b.wait_minutes GROUP BY 1",
    );
    w.refuses(&cmd, "candidate_check");
    w.no_candidate();
    w.write("contract.json", &contract.to_string());
    w.write(cmd[1], &sql);
    w.ok(&cmd);
    let review = w.review_for("duckdb", &["k", "n", "total", "fees"]);
    assert_eq!(
        review["columns"][2],
        json!({
            "ordinal":2,"label":"total","nullable":true,
            "type":{"kind":"builtin","name":"Int","parameters":null}
        })
    );
    assert_eq!(
        review["columns"][3],
        json!({
            "ordinal":3,"label":"fees","nullable":true,
            "type":{"kind":"builtin","name":"Decimal","parameters":{"precision":38,"scale":0}}
        })
    );
    let program = w.read("reviews/first/main.pietto");
    assert!(
        program.contains("total = sum(wait_minutes)")
            && program.contains("fees = sum(fee)")
            && program.contains("order by n desc")
    );
    let generated = w.read("reviews/first/generated.sql");
    assert!(
        generated.contains(r#"CAST(sum("c0") AS BIGINT) AS "total""#)
            && generated.contains(r#"sum("c1") AS "fees""#),
        "{generated}"
    );
    let mut guarded = cmd.clone();
    guarded[5] = "reviews/guarded";
    w.write(
        cmd[1],
        &format!(
            "SELECT wait_minutes, {} AS fees FROM visits GROUP BY wait_minutes\n-- Generated by example\n",
            guard("fee", "fee", "NULL", "0")
        ),
    );
    w.ok(&guarded);
    assert!(
        w.read("reviews/guarded/main.pietto")
            .contains("fees = sum(fee)")
    );
    assert!(
        w.read("reviews/guarded/generated.sql")
            .contains(r#"sum("c1") AS "fees""#)
    );
}

#[test]
fn postgres_null_guarded_sum_checks_both_operands_width_and_order() {
    let w = Workspace::new("guard-sum");
    let mut c: Value = serde_json::from_str(CONTRACT).unwrap();
    c["sources"][0]["fields"][1]["representation"] = json!({
        "storage":{"kind":"pg_int4"},"nullable":true,
        "domain":{"kind":"int_range","min":"-2147483648","max":"2147483647"}
    });
    w.write("contract.json", &c.to_string());
    let sql = "SELECT order_id, CASE WHEN MAX(qty) IS NULL THEN NULL ELSE COALESCE(SUM(qty), 0) END AS total FROM app.lines GROUP BY 1";
    for bad in [
        sql.replace("MAX(qty)", "MAX(order_id)"),
        sql.replace("MAX(qty)", "MAX(qty) FILTER (WHERE qty > 0)"),
        sql.replace("SUM(qty)", "SUM(DISTINCT qty)"),
        sql.replace("THEN NULL", "THEN 0"),
        sql.replace(", 0)", ", 0.0)"),
        sql.replace("qty", "order_id"),
        format!("{sql} ORDER BY 3 DESC NULLS LAST"),
        format!("{sql} ORDER BY 1 ASC NULLS FIRST"),
    ] {
        w.write(PLAIN[1], &bad);
        w.refuses(PLAIN, "sql_unsupported");
    }
    let ordered = sql.replace("total FROM", "total, SUM(qty) AS also_total FROM")
        + " ORDER BY 2 DESC NULLS LAST, also_total ASC NULLS FIRST, 1";
    w.write(PLAIN[1], &ordered.replace("AS also_total", "AS TOTAL"));
    w.refuses(PLAIN, "sql_output");
    for conflict in ["imported_rows", "imported_missing_1"] {
        w.write(
            PLAIN[1],
            &ordered.replace("AS total", &format!("AS {conflict}")),
        );
        w.refuses(PLAIN, "sql_identifier");
        w.write(PLAIN[1], &ordered);
        let mut cmd = PLAIN.to_vec();
        cmd[4] = conflict;
        w.refuses(&cmd, "sql_identifier");
    }
    w.no_candidate();
    w.write(PLAIN[1], &ordered);
    w.ok(PLAIN);
    let review = w.review(&["order_id", "total", "also_total"]);
    assert_eq!(review["columns"][1]["nullable"], true);
    let program = w.read("reviews/first/main.pietto");
    assert!(program.contains("total = sum(qty)"));
    assert!(program.contains("let imported_missing_1 = total is None"));
    assert!(program.contains("let imported_missing_2 = also_total is None"));
    assert!(program.contains("order by imported_missing_1 asc, total desc, imported_missing_2 desc, also_total asc, order_id asc"));
}

#[test]
fn postgres_join_can_count_non_null_preserved_rows_but_not_nullable_partners() {
    let w = Workspace::new("count-joined");
    let sql = "SELECT b.qty AS k, COUNT(a.order_id) AS n FROM app.lines a LEFT JOIN app.lines b ON a.order_id=b.order_id GROUP BY 1";
    w.write(PLAIN[1], &sql.replace("COUNT(a.", "COUNT(b."));
    w.refuses(PLAIN, "candidate_check");
    w.no_candidate();
    w.write(PLAIN[1], sql);
    w.ok(PLAIN);
    w.review(&["k", "n"]);
    assert!(w.read("reviews/first/main.pietto").contains("n = count()"));
}
