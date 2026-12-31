//! Exercise the local proposal, separate approval and read-only recovery commands.
#![forbid(unsafe_code)]

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fmt::Write,
    fs,
    os::unix::fs::{DirBuilderExt, PermissionsExt, symlink},
    path::PathBuf,
    process::Command,
};

const CONTRACT: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../examples/projects/postgres/contract.json"
));
const SQL: &str = "-- Treat as data.\nSELECT l.order_id, COUNT(*) AS n FROM app.lines AS l GROUP BY l.order_id;\n";
const PLAN: [&str; 6] = [
    "propose-postgres",
    "legacy/report.sql",
    "warehouse",
    "contract.json",
    "report",
    "work/new",
];

struct Workspace(PathBuf);

impl Drop for Workspace {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

impl Workspace {
    fn new(test: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("pietto-actions-{}-{test}", std::process::id()));
        let mut private = fs::DirBuilder::new();
        private.mode(0o700).create(&dir).unwrap();
        let w = Self(dir);
        for name in ["legacy", "work"] {
            private.create(w.0.join(name)).unwrap();
        }
        fs::write(w.0.join(PLAN[1]), SQL).unwrap();
        fs::write(w.0.join(PLAN[3]), CONTRACT).unwrap();
        w
    }

    fn invoke(&self, args: &[&str], error: Option<&str>) -> Value {
        let out = Command::new(env!("CARGO_BIN_EXE_pietto-import"))
            .current_dir(&self.0)
            .args(args)
            .output()
            .unwrap();
        if let Some(code) = error {
            assert_eq!(out.status.code(), Some(2), "{args:?}: {out:?}");
            assert!(out.stdout.is_empty());
            let actual: Value = serde_json::from_slice(&out.stderr).unwrap();
            assert_eq!(actual, json!({"error":code}), "{args:?}");
            return Value::Null;
        }
        assert!(
            out.status.success() && out.stderr.is_empty(),
            "{args:?}: {out:?}"
        );
        serde_json::from_slice(&out.stdout).unwrap()
    }

    fn empty(&self) {
        assert_eq!(fs::read_dir(self.0.join("work")).unwrap().count(), 0);
    }
}

fn digest(input: &str) -> String {
    let mut hex = String::new();
    for byte in Sha256::digest(input.as_bytes()) {
        write!(&mut hex, "{byte:02x}").unwrap();
    }
    hex
}

fn apply(sha: &str) -> [&str; 7] {
    [
        "apply-postgres",
        PLAN[1],
        PLAN[2],
        PLAN[3],
        PLAN[4],
        PLAN[5],
        sha,
    ]
}

#[test]
fn proposal_matches_the_manual_conversion_and_recovery_checks_the_exact_output() {
    let w = Workspace::new("exact");
    let preview = w.invoke(&PLAN, None);
    assert_eq!(preview["operation"], "proposal");
    assert_eq!(preview, w.invoke(&PLAN, None));
    w.empty();
    let files = preview["files"].as_object().unwrap();
    let sha = preview["sha256"].as_str().unwrap();
    let receipt = files["approval.json"].as_str().unwrap();
    assert_eq!(sha, digest(receipt));
    let doc: Value = serde_json::from_str(receipt).unwrap();
    assert_eq!(doc["dialect"], "postgres");
    assert_eq!(doc["source"]["sha256"], digest(SQL));
    assert_eq!(doc["contract"]["sha256"], digest(CONTRACT));
    let report: Value = serde_json::from_str(files["review.json"].as_str().unwrap()).unwrap();
    let block = &report["outline"]["blocks"][0];
    assert_eq!(block["group_by"], json!(["l.order_id"]));
    assert_eq!(block["select"], json!(["l.order_id", "COUNT(*) AS n"]));
    // `pietto import convert` writes the same files; its report names the input by its path.
    let path = |name: &str| w.0.join(name).to_str().unwrap().to_owned();
    let (sql, contract, manual) = (path(PLAN[1]), path(PLAN[3]), path("work/manual"));
    let convert = ["import", "convert", &sql, "--dialect", "postgres"];
    let options = [
        ["--database", PLAN[2]],
        ["--emission-contract", &contract],
        ["--name", PLAN[4]],
        ["--output", &manual],
    ];
    let command = [&convert[..], &options.concat()].concat();
    assert_eq!(pietto_review::run(&command).0, 0);
    let read = |text: &str| {
        let mut report: Value = serde_json::from_str(text).unwrap();
        report["source"]["input_path_sha256"] = Value::Null;
        report
    };
    let output = w.0.join(PLAN[5]);
    assert_eq!(w.invoke(&apply(sha), None)["operation"], "applied");
    assert_eq!(fs::read_dir(&output).unwrap().count(), files.len());
    for (name, expected) in files {
        let actual = fs::read_to_string(output.join(name)).unwrap();
        assert_eq!(&actual, expected.as_str().unwrap());
        if name != "approval.json" {
            let converted = fs::read_to_string(w.0.join(&manual).join(name)).unwrap();
            if name == "review.json" {
                assert_eq!(read(&actual), read(&converted));
            } else {
                assert_eq!(actual, converted);
            }
            assert_eq!(doc["files"][name], digest(&actual));
        }
    }
    w.invoke(&apply(sha), Some("output_exists"));
    // A lost success reply is recoverable even after an upstream change.
    fs::remove_file(w.0.join(PLAN[1])).unwrap();
    let verify = ["verify-postgres", PLAN[5], sha];
    let check = w.invoke(&verify, None);
    assert_eq!(check["operation"], "verified_files");
    assert_eq!(check["upstream"], "unknown");
    let extra = output.join("other");
    fs::write(&extra, "local edit").unwrap();
    w.invoke(&verify, Some("output_changed"));
    fs::remove_file(extra).unwrap();
    fs::write(output.join("generated.sql"), "edited").unwrap();
    w.invoke(&verify, Some("output_changed"));
    fs::write(output.join("approval.json"), "{}").unwrap();
    w.invoke(&verify, Some("action_stale"));
}

#[test]
fn an_answer_that_cannot_be_written_is_a_failure_and_the_project_can_be_verified() {
    let w = Workspace::new("full");
    let preview = w.invoke(&PLAN, None);
    let sha = preview["sha256"].as_str().unwrap();
    let full = || fs::File::options().write(true).open("/dev/full").unwrap();
    let run = |args: &[&str]| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_pietto-import"));
        command.current_dir(&w.0).args(args);
        command
    };
    let out = run(&apply(sha)).stdout(full()).output().unwrap();
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert_eq!(out.stderr, b"{\"error\":\"output_unavailable\"}\n");
    let verify = ["verify-postgres", PLAN[5], sha];
    assert_eq!(w.invoke(&verify, None)["operation"], "verified_files");
    let silent = run(&["other"]).stderr(full()).output().unwrap();
    assert_eq!(silent.status.code(), Some(2), "{silent:?}");
}

#[test]
fn review_binds_each_cte_reference_and_distinguishes_defaults_from_explicit_ordering() {
    let w = Workspace::new("outline");
    let sql = r#"-- Keep source spelling and comments in original.sql
WITH "BaseLines" AS (SELECT order_id, qty FROM app.lines),
Larger AS (SELECT order_id, qty FROM "BaseLines" WHERE qty>=2)
SELECT a.order_id AS oid, b.qty AS matched_qty FROM "app".lines a
LEFT JOIN larger b ON a.order_id=b.order_id
INNER JOIN "larger" c ON a.order_id=c.order_id
WHERE a.qty>=1 ORDER BY matched_qty DESC NULLS FIRST, oid"#;
    fs::write(w.0.join(PLAN[1]), sql).unwrap();
    let files = &w.invoke(&PLAN, None)["files"];
    assert_eq!(files["original.sql"], sql);
    let mut report: Value = serde_json::from_str(files["review.json"].as_str().unwrap()).unwrap();
    let outline = &report["outline"];
    assert_eq!(outline["basis"], "normalized_ast");
    assert_eq!(outline["original"], "original.sql");
    assert_eq!(outline["row_count"], "unknown");
    let blocks = &outline["blocks"];
    assert_eq!(blocks[0]["cte"], "BaseLines");
    assert_eq!(blocks[1]["inputs"][0]["cte"], "BaseLines");
    assert_eq!(blocks[1]["cte"], "larger");
    assert_eq!(blocks[1]["where"], "qty >= 2");
    let outer = &blocks[2];
    assert!(outer["cte"].is_null());
    assert_eq!(outer["where"], "a.qty >= 1");
    assert_eq!(
        outer["inputs"],
        json!([
            {"kind":"source","name":"\"app\".lines","cte":null,"alias":"a","join":null,"on":null},
            {"kind":"cte","name":"larger","cte":"larger","alias":"b","join":"left","on":"a.order_id = b.order_id"},
            {"kind":"cte","name":"\"larger\"","cte":"larger","alias":"c","join":"inner","on":"a.order_id = c.order_id"}
        ])
    );
    assert_eq!(
        outer["order_by"],
        json!([
            {"expr":"matched_qty","direction":"desc","nulls":"first","direction_explicit":true,"nulls_explicit":true},
            {"expr":"oid","direction":"asc","nulls":"last","direction_explicit":false,"nulls_explicit":false}
        ])
    );

    // An otherwise identical receipt without the outline requires fresh review.
    let mut receipt: Value =
        serde_json::from_str(files["approval.json"].as_str().unwrap()).unwrap();
    report.as_object_mut().unwrap().remove("outline").unwrap();
    let pretty = |v: &Value| serde_json::to_string_pretty(v).unwrap() + "\n";
    receipt["files"]["review.json"] = json!(digest(&pretty(&report)));
    w.invoke(&apply(&digest(&pretty(&receipt))), Some("action_stale"));
    w.empty();
}

#[test]
fn a_postfix_null_test_cannot_be_approved_as_an_integer_rename() {
    let w = Workspace::new("postfix");
    let source = w.0.join(PLAN[1]);
    fs::write(&source, "SELECT qty AS isnull FROM app.lines").unwrap();
    let preview = w.invoke(&PLAN, None);
    let report: Value =
        serde_json::from_str(preview["files"]["review.json"].as_str().unwrap()).unwrap();
    assert_eq!(report["columns"][0]["label"], "isnull");
    let approved = apply(preview["sha256"].as_str().unwrap());
    for (sql, word) in [
        ("SELECT qty ISNULL FROM app.lines", "sql_unsupported"),
        (
            r#"WITH r AS (SELECT qty NOTNULL FROM app.lines) SELECT "notnull" FROM r"#,
            "sql_column",
        ),
    ] {
        fs::write(&source, sql).unwrap();
        w.invoke(&PLAN, Some(word));
        w.invoke(&approved, Some(word));
        w.empty();
    }
}

#[test]
fn approval_cannot_be_transferred_or_reused_after_input_changes() {
    let w = Workspace::new("stale");
    let preview = w.invoke(&PLAN, None);
    let sha = preview["sha256"].as_str().unwrap();
    w.invoke(&apply(sha)[..6], Some("usage"));
    for (i, value) in [
        (2, "other"),
        (4, "different"),
        (5, "work/other"),
        (6, "yes"),
    ] {
        let mut args = apply(sha);
        args[i] = value;
        w.invoke(&args, Some("action_stale"));
        w.empty();
    }
    let parent = w.0.join("work");
    fs::rename(&parent, w.0.join("former")).unwrap();
    fs::DirBuilder::new().mode(0o700).create(&parent).unwrap();
    w.invoke(&apply(sha), Some("action_stale"));
    w.empty();
    let current = w.invoke(&PLAN, None);
    let sha = current["sha256"].as_str().unwrap();
    let contract = w.0.join(PLAN[3]);
    fs::write(&contract, format!("{CONTRACT}\n")).unwrap();
    w.invoke(&apply(sha), Some("action_stale"));
    let second = w.invoke(&PLAN, None);
    let sha = second["sha256"].as_str().unwrap();
    let original = w.0.join(PLAN[1]);
    fs::rename(&original, w.0.join("old.sql")).unwrap();
    fs::write(&original, SQL).unwrap();
    w.invoke(&apply(sha), Some("action_stale"));
    let third = w.invoke(&PLAN, None);
    let sha = third["sha256"].as_str().unwrap();
    fs::write(&original, format!("-- edited\n{SQL}")).unwrap();
    w.invoke(&apply(sha), Some("action_stale"));
    w.empty();
}

#[test]
fn interrupted_or_occupied_destinations_are_never_adopted() {
    let w = Workspace::new("interrupted");
    let preview = w.invoke(&PLAN, None);
    let sha = preview["sha256"].as_str().unwrap();
    let verify = ["verify-postgres", PLAN[5], sha];
    w.invoke(&verify, Some("action_unpublished"));
    let stage = w.0.join(format!("work/.pietto-action-{}", digest("new")));
    fs::create_dir(&stage).unwrap();
    let other = stage.join("foreign");
    fs::write(&other, "retain").unwrap();
    w.invoke(&verify, Some("action_staged"));
    w.invoke(&apply(sha), Some("action_staged"));
    let mut reserved = PLAN;
    reserved[5] = "work/.pietto-reserved";
    w.invoke(&reserved, Some("output_path"));
    assert_eq!(fs::read_to_string(other).unwrap(), "retain");
    fs::rename(stage, w.0.join("preserved")).unwrap();
    symlink("../legacy", w.0.join(PLAN[5])).unwrap();
    w.invoke(&apply(sha), Some("output_exists"));
    assert_eq!(fs::read_to_string(w.0.join(PLAN[1])).unwrap(), SQL);
}

#[test]
fn proposal_requires_a_private_destination_outside_projects_and_the_input() {
    let w = Workspace::new("parent");
    let mut args = PLAN;
    args[5] = "legacy/new";
    w.invoke(&args, Some("output_path"));
    let parent = w.0.join("work");
    fs::set_permissions(&parent, fs::Permissions::from_mode(0o755)).unwrap();
    w.invoke(&PLAN, Some("action_private_parent"));
    fs::set_permissions(&parent, fs::Permissions::from_mode(0o700)).unwrap();
    for marker in ["pietto.toml", "dbt_project.yml"] {
        let existing = parent.join(marker);
        fs::write(&existing, "existing").unwrap();
        w.invoke(&PLAN, Some("action_inside_project"));
        fs::remove_file(existing).unwrap();
    }
    w.empty();
}

#[test]
fn approval_is_bound_to_the_explicit_target_and_single_report() {
    for (dialect, database, column, table) in [
        ("mysql", "app", "seq", "app.entries"),
        ("duckdb", "arrow", "wait_minutes", "visits"),
        ("sqlite", "main", "id", "main.events"),
    ] {
        let w = Workspace::new(dialect);
        let propose = format!("propose-{dialect}");
        let apply = format!("apply-{dialect}");
        let verify = format!("verify-{dialect}");
        let mut plan = PLAN;
        plan[0] = &propose;
        plan[2] = database;
        let sql = format!("SELECT {column} FROM {table} WHERE {column}>=-2");
        fs::write(w.0.join(PLAN[1]), sql).unwrap();
        w.invoke(&plan, Some("contract_target"));
        let contract = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/projects")
            .join(dialect)
            .join("contract.json");
        fs::copy(contract, w.0.join(PLAN[3])).unwrap();
        let preview = w.invoke(&plan, None);
        let receipt: Value =
            serde_json::from_str(preview["files"]["approval.json"].as_str().unwrap()).unwrap();
        assert_eq!(receipt["dialect"], dialect);
        let sha = preview["sha256"].as_str().unwrap();
        let mut args = plan.to_vec();
        args.push(sha);
        args[0] = "apply-postgres";
        w.invoke(&args, Some("contract_target"));
        args[0] = "apply-dbt-postgres";
        w.invoke(&args, Some("usage"));
        w.empty();
        args[0] = &apply;
        w.invoke(&args, None);
        w.invoke(&["verify-postgres", PLAN[5], sha], Some("action_stale"));
        w.invoke(&[&verify, PLAN[5], sha], None);
        let report: Value =
            serde_json::from_str(&fs::read_to_string(w.0.join("work/new/review.json")).unwrap())
                .unwrap();
        assert_eq!(report["target"]["family"], dialect);
        assert_eq!(report["execution"], "unknown");
        let block = &report["outline"]["blocks"][0];
        assert_eq!(block["inputs"][0]["kind"], "source");
        assert_eq!(block["inputs"][0]["name"], table);
        assert_eq!(block["where"], format!("{column} >= -2"));
        assert_eq!(block["order_by"], json!([]));
    }
}

#[test]
fn a_byte_order_mark_stays_in_the_original_alone() {
    let w = Workspace::new("marked");
    let plain = w.invoke(&PLAN, None);
    let marked = format!("\u{feff}{SQL}");
    fs::write(w.0.join(PLAN[1]), &marked).unwrap();
    let preview = w.invoke(&PLAN, None);
    assert_eq!(preview["files"]["original.sql"], marked);
    for file in ["main.pietto", "generated.sql"] {
        assert_eq!(preview["files"][file], plain["files"][file]);
    }
    let review = ["review-plan", PLAN[1], "postgres"];
    assert_eq!(w.invoke(&review, None)["sql_sha256"], digest(&marked));
}

#[test]
fn a_query_takes_no_more_parameters_than_the_compiler() {
    let w = Workspace::new("many");
    for (count, error) in [(64, None), (65, Some("sql_parameters"))] {
        let tests: Vec<_> = (1..=count).map(|i| format!("qty >= ${i}")).collect();
        let sql = format!("SELECT qty FROM app.lines WHERE {}", tests.join(" AND "));
        fs::write(w.0.join(PLAN[1]), sql).unwrap();
        let types = vec!["int8"; count].join(",");
        w.invoke(
            &[&PLAN[..], &["--parameter-types", types.as_str()]].concat(),
            error,
        );
    }
}

#[test]
fn postgres_approval_keeps_typed_slots_and_refuses_silent_renumbering() {
    let w = Workspace::new("typed");
    let mut args = PLAN.to_vec();
    args.extend(["--parameter-types", "int8,int8"]);
    let sql = "SELECT order_id FROM app.lines WHERE qty >= $1 AND order_id < $2 OR qty = $1";
    for bad in [
        sql.replace("$1", "$3"),
        sql.replace("$1", "$01"),
        sql.replace("$1", "$0"),
        sql.replace("$1", "$2"),
        sql.replace("$1", "$tmp")
            .replace("$2", "$1")
            .replace("$tmp", "$2"),
    ] {
        fs::write(w.0.join(PLAN[1]), bad).unwrap();
        w.invoke(&args, Some("sql_parameters"));
    }
    fs::write(w.0.join(PLAN[1]), sql).unwrap();
    w.invoke(&PLAN, Some("sql_unsupported"));
    w.empty();
    let preview = w.invoke(&args, None);
    let receipt: Value =
        serde_json::from_str(preview["files"]["approval.json"].as_str().unwrap()).unwrap();
    assert_eq!(
        receipt["parameter_types"][0],
        json!({"name":"arg1","server_index":1,"physical_type":"pg_int8","nullable":true})
    );
    assert_eq!(receipt["parameter_types"][1]["server_index"], 2);
    let program = preview["files"]["main.pietto"].as_str().unwrap();
    assert!(
        program.contains("query report(arg1: Int | None, arg2: Int | None):")
            && program.contains("where (qty >= arg1 and order_id < arg2 or qty == arg1)")
    );
    let sha = preview["sha256"].as_str().unwrap();
    let mut execute = apply(sha).to_vec();
    w.invoke(&execute, Some("sql_unsupported"));
    execute.extend(["--parameter-types", "int8,int4"]);
    w.invoke(&execute, Some("sql_parameters"));
    w.empty();
    execute[8] = "int8,int8";
    w.invoke(&execute, None);
    w.invoke(&["verify-postgres", PLAN[5], sha], None);
}
