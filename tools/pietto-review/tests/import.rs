//! Drive the review binary through its public commands. All SQL files are
//! synthetic. A separate compiler call reopens each published project.
#![forbid(unsafe_code)]

use pietto_review::run;
use serde_json::{Value, json};
use std::{fs, path::PathBuf, process::Command};

const CONTRACT: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../examples/projects/postgres/contract.json"
));
const SQL: &str = "-- Old report\nSELECT l.order_id, COUNT(*) AS n FROM app.lines AS l WHERE l.qty >= 2 GROUP BY l.order_id;\n";
const REPORT: &str = "legacy/report.sql";
const CHANGES: &[&str] = &["changes", "reviews/first"];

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

    /// `pietto import convert` of the report into `reviews/first`: its exit code.
    fn convert(&self, dialect: &str, database: &str) -> i64 {
        let path = |name: &str| self.0.join(name).to_str().unwrap().to_owned();
        let (sql, contract, output) = (path(REPORT), path("contract.json"), path("reviews/first"));
        run(&[
            "import",
            "convert",
            &sql,
            "--dialect",
            dialect,
            "--database",
            database,
            "--emission-contract",
            &contract,
            "--name",
            "report",
            "--output",
            &output,
        ])
        .0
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

#[test]
fn changes_reads_the_project_that_pietto_import_wrote() {
    let w = Workspace::new("plain");
    w.write(REPORT, SQL);
    assert_eq!(w.convert("postgres", "warehouse"), 0);
    w.review(&["order_id", "n"]);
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
    assert_eq!(w.convert("postgres", "warehouse"), 2);
    assert_eq!(w.read("reviews/first/main.pietto"), "# reviewer edit\n");
    assert!(!w.0.join("reviews/first/generated.sql").exists());
}

#[test]
fn plan_binds_the_sql_and_complete_ordered_occurrences() {
    let w = Workspace::new("plan");
    let sql = "SELECT a.id,b.units FROM app.ledger a LEFT JOIN app.ledger b ON a.id=b.id";
    w.write(REPORT, sql);
    let generate = ["review-plan", REPORT, "postgres"];
    let inspect = ["review-plan", REPORT, "postgres", "plan.json"];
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
    w.write(REPORT, &format!("{sql}\n"));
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
fn a_mysql_query_that_pietto_wrote_reads_as_without_its_hint() {
    let w = Workspace::new("own-hint");
    w.use_example_contract("mysql");
    let read = |sql: &str| {
        w.write(REPORT, sql);
        let plan = w.ok(&["review-plan", REPORT, "mysql"]);
        let effects = w.ok(&["review-effects", REPORT, "mysql"]);
        assert_eq!(w.convert("mysql", "app"), 0);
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
            REPORT,
            &format!("(SELECT {hint}{side}) EXCEPT DISTINCT (SELECT {side})"),
        );
        let effects = w.ok(&["review-effects", REPORT, "mysql"]);
        effects["statements"][0]["effect"].clone()
    };
    let set = hint.replace("firstmatch=on", "firstmatch=on,hash_set_operations=off");
    assert_eq!(effect("")["kind"], "set");
    assert_eq!(effect(&set), effect(""));
}
