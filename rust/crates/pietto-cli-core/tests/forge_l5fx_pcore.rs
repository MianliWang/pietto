//! Forged-input tests of the pcore group (lane l5fx-pcore) that drive the `pietto` bin: the Python
//! tests that forbid a stage by `monkeypatch` while `cli.main` runs a project check, ported by
//! INDEX §4 / ruling Q2 (a): the same input's public output equals 0.2.3's (the JSON ones with a
//! second file whose semantic error shows only if the forbidden stage ran), and
//! `stage::project_check_driver_never_names_a_forbidden_stage` checks the stage driver statically.
//! Each test's first doc line names its Python function (`stage2/prep/l5fx-pcore/ported.tsv`).

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

mod forge_l5fx_pcore {
    mod stage;
    mod test_project_json_v2_semantic_diagnostics;
    mod test_project_parse_only_check;
    mod test_project_relation_namespace_semantics;
    mod test_project_semantic_input_units;
    mod test_project_semantic_model;
}

/// The Python tests' `_project_root(tmp_path, include=("*.pietto",))` config.
const CONFIG: &str = "schema_version = 1\n\n[sources]\ninclude = [\"*.pietto\"]\nexclude = []\n";
/// Schema 2: 0.2.3 checks [`deep`] clean under the schema 1 [`CONFIG`].
const CONFIG_V2: &str = "schema_version = 2\n[sources]\ninclude = [\"*.pietto\"]\n";
/// A file whose only error is semantic (PIE-S2301): in a document only if semantics ran.
const SEMANTIC_ERROR: &str =
    "table projected:\n    from missing_relation\n    select:\n        id\n";

/// A parsed file 601 expression levels deep (past the project bound of 490; 0.2.3 refuses past
/// 492): under [`CONFIG_V2`], PIE-S2006 whenever `build_empty_project_semantic_result` runs, so it
/// witnesses that stage directly (`stage2/prep/l5fx-pcore/cli_oracle.sh`'s deep cases).
fn deep() -> String {
    format!(
        "{}table result:\n    from rows\n    where {}\n    select:\n        id\n",
        include_str!("fixtures/depth/head.pietto"),
        ["id == 1"; 600].join(" and ")
    )
}

/// A [`CONFIG_V2`] project holding [`deep`] as `deep.pietto` and `files`.
fn deep_project(name: &str, files: &[(&str, &[u8])]) -> PathBuf {
    let root = project(name, files);
    std::fs::write(root.join("pietto.toml"), CONFIG_V2).expect("pietto.toml");
    std::fs::write(root.join("deep.pietto"), deep()).expect("deep.pietto");
    root
}

/// A fresh `project` dir with `pietto.toml` = [`CONFIG`] and `files`, unique per call.
fn project(name: &str, files: &[(&str, &[u8])]) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("forge_l5fx_pcore")
        .join(format!(
            "{name}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ))
        .join("project");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("a project dir");
    std::fs::write(root.join("pietto.toml"), CONFIG).expect("pietto.toml");
    for (path, bytes) in files {
        std::fs::write(root.join(path), bytes).expect("a source");
    }
    root
}

/// `cli.main(["check", "--project", root, *extra])`: exit code, stdout, stderr.
fn check(root: &Path, extra: &[&str]) -> (i32, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_pietto"))
        .args(["check", "--project"])
        .arg(root)
        .args(extra)
        .output()
        .expect("pietto runs");
    let text = |bytes: Vec<u8>| String::from_utf8(bytes).expect("utf-8 output");
    (
        out.status.code().expect("an exit code"),
        text(out.stdout),
        text(out.stderr),
    )
}
