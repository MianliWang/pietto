//! The crate's one integration-test binary: each former `tests/*.rs` target is a module here
//! and the shared helpers are declared once. `#[path]` mounts each module as a mod-rs file, so
//! its own `mod` declarations resolve as they did at a crate root.
#![forbid(clippy::disallowed_types, clippy::disallowed_methods)]

mod forge;

#[path = "../../pietto-ast/tests/thread_hook.rs"]
mod thread_hook;

#[path = "forge_l5fp_front1.rs"]
mod forge_l5fp_front1;
#[path = "forge_l5fp_qbir2.rs"]
mod forge_l5fp_qbir2;
#[path = "forge_l5fp_sem1.rs"]
mod forge_l5fp_sem1;
#[path = "forge_l5fp_sem2.rs"]
mod forge_l5fp_sem2;
#[path = "forge_l5fx_qbir.rs"]
mod forge_l5fx_qbir;
#[path = "forge_l5fx_sem.rs"]
mod forge_l5fx_sem;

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
