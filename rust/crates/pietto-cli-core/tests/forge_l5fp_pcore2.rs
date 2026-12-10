//! Forged-input tests of lane l5fp-pcore2 that drive the `pietto` bin: a Python test that forbids
//! the compiler output stages by `monkeypatch` while `cli.main` runs a project check, ported by
//! INDEX §4 / ruling Q2 (a): the same input's public output equals 0.2.3's (the Python test's own
//! literal), and l5fx-pcore's `stage::project_check_driver_never_names_a_forbidden_stage` checks the
//! stage driver statically (the same seven forbidden callables).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

/// A fresh `project` dir with the Python `_project_root(tmp_path, include=("*.pietto",))` config.
pub(crate) fn project(name: &str, files: &[(&str, &str)]) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("forge_l5fp_pcore2")
        .join(format!(
            "{name}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ))
        .join("project");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("a project dir");
    std::fs::write(
        root.join("pietto.toml"),
        "schema_version = 1\n\n[sources]\ninclude = [\"*.pietto\"]\nexclude = []\n",
    )
    .expect("pietto.toml");
    for (path, text) in files {
        std::fs::write(root.join(path), text).expect("a source");
    }
    root
}

mod forge_l5fp_pcore2 {
    mod test_project_type_namespace_semantics;
}
