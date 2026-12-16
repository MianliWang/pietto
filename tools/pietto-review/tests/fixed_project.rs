//! Offline review transcripts. There is no protocol listener in this test.
use pietto_review::{context, run};
use serde_json::Value;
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
        let mut pair = Vec::new();
        for op in ["check", "compile"] {
            let (exit, out, err) = if op == "check" {
                run(&["check", "--project", p, "--format", "json"])
            } else {
                run(&[
                    "emit-sql",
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
