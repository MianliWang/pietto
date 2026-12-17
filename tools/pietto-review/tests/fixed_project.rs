//! Offline review transcripts. There is no protocol listener in this test.
use pietto_review::{context, run};
use serde_json::{Value, json};
use std::{fs, path::PathBuf};

struct Space(PathBuf);
impl Drop for Space {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn fixed_project_reads_current_bytes_and_keeps_failures_separate() {
    let root = std::env::temp_dir().join(format!("review-workflow-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let project = Space(root);
    let p = project.0.to_str().unwrap();
    let example =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/projects/postgres");
    for name in ["main.pietto", "pietto.toml", "contract.json"] {
        fs::copy(example.join(name), project.0.join(name)).unwrap();
    }
    let mut rows = Vec::new();
    let mut observe = |module: &str, name: &str, contract: &str| {
        let mut pair: Vec<(String, Vec<u8>)> = Vec::new();
        for op in ["check", "compile", "capabilities"] {
            let (exit, out, err) = if op == "check" {
                run(&["check", "--project", p, "--format", "json"])
            } else {
                run(&[
                    if op == "compile" {
                        "emit-sql"
                    } else {
                        "capabilities"
                    },
                    "--project",
                    p,
                    "--module",
                    module,
                    "--kind",
                    "query",
                    "--name",
                    name,
                    "--dialect",
                    "postgres",
                    "--emission-contract",
                    contract,
                    "--format",
                    "json",
                ])
            };
            assert!(err.is_empty());
            let d: Value = serde_json::from_slice(&out).unwrap();
            let mut report = context::report(op, p, module, name, "postgres", contract, true);
            assert_eq!(report["exit"], exit);
            assert_eq!(
                report.as_object_mut().unwrap().remove("document").unwrap(),
                d
            );
            let summary = context::report(op, p, module, name, "postgres", contract, false);
            assert_eq!(report, summary);
            if op == "capabilities" {
                assert_eq!(summary["check"]["ok"], d["check"]["ok"]);
                assert_eq!(
                    summary["sql_emission"]["status"],
                    d["sql_emission"]["status"]
                );
                assert_eq!(
                    summary["sql_emission"]["limitation"],
                    d["sql_emission"]["limitation"]
                );
                assert_eq!(summary["status"], pair[1].0);
                if !d["cli_errors"].as_array().unwrap().is_empty() {
                    assert_eq!(summary["cli_errors"], d["cli_errors"]);
                }
            }
            for private in [
                p,
                "order_totals",
                "missing_rows",
                "lines",
                "contract.json",
                "SELECT ",
                "private_text",
                "秘密",
            ] {
                assert!(!summary.to_string().contains(private));
            }
            pair.push((report["status"].as_str().unwrap().to_owned(), out));
        }
        rows.push(pair);
    };
    let normal = ("main.pietto", "order_totals", "contract.json");
    let main = project.0.join(normal.0);
    let other = project.0.join("scratch.pietto");
    let original = fs::read_to_string(&main).unwrap();
    observe(normal.0, normal.1, normal.2);
    observe(normal.0, "misspelled", normal.2);
    observe(normal.0, normal.1, "missing.json");
    fs::write(
        &other,
        "query broken:\n    from missing_rows\n    select id\n",
    )
    .unwrap();
    observe(normal.0, normal.1, normal.2);
    fs::write(&other, &original).unwrap();
    observe(normal.0, normal.1, normal.2);
    observe("scratch.pietto", normal.1, normal.2);
    fs::remove_file(&other).unwrap();
    observe(normal.0, normal.1, normal.2);
    fs::write(&main, format!("\n{original}")).unwrap();
    observe(normal.0, normal.1, normal.2);
    fs::write(&main, &original).unwrap();
    observe(normal.0, normal.1, normal.2);
    fs::write(
        &main,
        format!(
            "# 秘密 🦆 private_text\r\n{}",
            original
                .replace("qty * unit_cents", "missing_rows * unit_cents")
                .replace('\n', "\r\n")
        ),
    )
    .unwrap();
    observe(normal.0, normal.1, normal.2);
    assert_eq!(rows[0], rows[6]);
    assert_eq!(rows[0], rows[8]);
    assert_ne!(rows[0][1].1, rows[7][1].1);
    assert_eq!(rows[0][1].0, "VERIFIED");
    assert_eq!(rows[1][1].0, "INPUT_REJECTED");
    assert_eq!(rows[2][1].0, "INPUT_REJECTED");
    assert_eq!(rows[4][1].0, "VERIFIED");
    assert_eq!(rows[5][1].0, "BLOCKED");
    for i in [3, 9] {
        assert_eq!(rows[i][0].0, "BLOCKED");
        assert_eq!(rows[i][1].0, "BLOCKED");
    }
}

#[test]
fn the_same_blocker_code_can_mean_unsupported_or_unknown() {
    let root = std::env::temp_dir().join(format!("review-reasons-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let project = Space(root);
    let example = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/projects/mysql");
    fs::copy(example.join("pietto.toml"), project.0.join("pietto.toml")).unwrap();
    let source = fs::read_to_string(example.join("main.pietto")).unwrap();
    let schema = source.split_once("query balances:").unwrap().0;
    let contract: Value =
        serde_json::from_slice(&fs::read(example.join("contract.json")).unwrap()).unwrap();
    let mut older = contract.clone();
    older["target"]["release"] = json!("8.4.1");
    let mut no_mapping = contract.clone();
    no_mapping["sources"] = json!([]);
    let full = format!(
        "{schema}query balances:\n    from entries\n    let hidden_rows = entries\n    full join hidden_rows on entries.seq < hidden_rows.seq\n    select entries.seq\n"
    );
    for (program, input, code, detail, limitation) in [
        (
            &full,
            &contract,
            "PIE-B1003",
            "mysql_full_join_approved_non_support",
            "unsupported",
        ),
        (
            &source,
            &older,
            "PIE-B1003",
            "target_release_not_reviewed",
            "unknown",
        ),
        (
            &source,
            &no_mapping,
            "PIE-B1001",
            "source_mapping_missing",
            "unknown",
        ),
    ] {
        fs::write(project.0.join("main.pietto"), program).unwrap();
        fs::write(project.0.join("contract.json"), input.to_string()).unwrap();
        let run = |op| {
            context::report(
                op,
                project.0.to_str().unwrap(),
                "main.pietto",
                "balances",
                "mysql",
                "contract.json",
                false,
            )
        };
        let report = run("capabilities");
        assert_eq!(report["check"]["ok"], true, "{report}");
        assert_eq!(
            report["sql_emission"],
            json!({"status":"BLOCKED","limitation":limitation})
        );
        assert_eq!(report["blockers"], run("compile")["blockers"]);
        let blockers = report["blockers"].as_array().unwrap();
        assert!(!blockers.is_empty());
        for reason in blockers {
            assert_eq!(reason["code"], code);
            assert_eq!(reason["detail"], detail);
        }
        for secret in [
            "entries",
            "main.pietto",
            "hidden_rows",
            "8.4.1",
            "balances",
            "SELECT ",
        ] {
            assert!(!report.to_string().contains(secret));
        }
    }
}
