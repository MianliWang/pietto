//! The crate's one integration-test binary: each former `tests/*.rs` target is a module here
//! and the shared helpers are declared once. `#[path]` mounts each module as a mod-rs file, so
//! its own `mod` declarations resolve as they did at a crate root.
// Sockets (Phase84's no-network guard, rust/clippy.toml): this runtime crate opens them.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#![recursion_limit = "1024"]

#[cfg(unix)]
use pietto_jobs as jobs; // the jobs `forge`'s `super::jobs`

/// pietto-compiled's helpers, which its `forge_l5fp_plan1` files name `crate::common`.
#[allow(dead_code)]
#[path = "../../pietto-compiled/tests/common/mod.rs"]
mod common;
/// The jobs group's builders (`pietto-jobs/tests/forge`), for rows over a real saved job.
#[cfg(unix)]
#[path = "../../pietto-jobs/tests/forge/mod.rs"]
mod forge;

#[path = "../../pietto-emit/tests/forge/recorded_orders.rs"]
mod recorded_orders;

/// Python's `clean` fixture: a test reruns without the ambient `PG*` names.
#[path = "../../pietto-exec/tests/forge/clean.rs"]
mod clean;
#[path = "depth.rs"]
mod depth;
#[path = "forge_l5fp_emit1.rs"]
mod forge_l5fp_emit1;
#[path = "forge_l5fp_exec1.rs"]
mod forge_l5fp_exec1;
#[path = "forge_l5fp_exec2.rs"]
mod forge_l5fp_exec2;
#[path = "forge_l5fp_exec3.rs"]
mod forge_l5fp_exec3;
#[path = "forge_l5fp_jobs2.rs"]
mod forge_l5fp_jobs2;
#[path = "forge_l5fp_jobs3.rs"]
mod forge_l5fp_jobs3;
#[path = "forge_l5fp_plan1.rs"]
mod forge_l5fp_plan1;
#[path = "forge_l5fp_qbir1.rs"]
mod forge_l5fp_qbir1;
#[path = "forge_l5fx_jobs.rs"]
mod forge_l5fx_jobs;
#[path = "identity.rs"]
mod identity;
#[path = "recovery_rules.rs"]
mod recovery_rules;
#[path = "relied_premises.rs"]
mod relied_premises;

/// Every `tests/*.rs` file is a module here or a `[[test]]` target of its own, so a file added
/// later cannot silently stop running.
#[test]
fn every_test_file_is_declared() {
    let (main, manifest) = (include_str!("main.rs"), include_str!("../Cargo.toml"));
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let mut missing = Vec::new();
    for entry in std::fs::read_dir(dir).expect("tests dir") {
        let name = entry
            .expect("entry")
            .file_name()
            .into_string()
            .expect("utf-8");
        let Some(stem) = name.strip_suffix(".rs") else {
            continue;
        };
        if stem != "main"
            && !main.contains(&format!("mod {stem};"))
            && !manifest.contains(&format!("name = \"{stem}\""))
        {
            missing.push(name);
        }
    }
    assert!(
        missing.is_empty(),
        "declare these in tests/main.rs: {missing:?}"
    );
}
