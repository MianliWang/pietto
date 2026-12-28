//! The crate's one integration-test binary: each former `tests/*.rs` target is a module here
//! and the shared helpers are declared once. `#[path]` mounts each module as a mod-rs file, so
//! its own `mod` declarations resolve as they did at a crate root.
#![allow(clippy::module_inception)] // a module's inline `mod <stem> { .. }` reads `tests/<stem>/`
#![recursion_limit = "1024"] // auto-trait checks walk deep, recursive type graphs

mod common;
#[path = "../../pietto-ast/tests/thread_hook.rs"]
mod thread_hook;
#[path = "../../pietto-ast/tests/vectors/mod.rs"]
mod vectors;
// pietto-emit's forge rebuilders (lane l5fx-emit): the emission graph rewrite of a captured
// reference (`object.__setattr__` on it in Python).
#[path = "../../pietto-emit/tests/forge/mod.rs"]
mod forge;
use forge::recorded_orders;

#[path = "compile_cases.rs"]
mod compile_cases;
#[path = "description.rs"]
mod description;
#[path = "forge_l5fp_pkg1.rs"]
mod forge_l5fp_pkg1;
#[path = "forge_l5fp_plan1.rs"]
mod forge_l5fp_plan1;
#[path = "lowering.rs"]
mod lowering;
#[path = "nested.rs"]
mod nested;
#[path = "reliances.rs"]
mod reliances;
#[path = "retained.rs"]
mod retained;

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
