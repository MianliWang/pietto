//! The crate's one integration-test binary: each former `tests/*.rs` target is a module here
//! and the shared helpers are declared once. `#[path]` mounts each module as a mod-rs file, so
//! its own `mod` declarations resolve as they did at a crate root.
#![recursion_limit = "1024"]

#[macro_use]
mod forge;
#[path = "../../pietto-emit/tests/forge/recorded_orders.rs"]
mod recorded_orders;
#[path = "../../pietto-ast/tests/thread_hook.rs"]
mod thread_hook;
#[path = "../../pietto-ast/tests/vectors/mod.rs"]
mod vectors;

#[path = "arrow_values.rs"]
mod arrow_values;
#[path = "contract_export.rs"]
mod contract_export;
#[path = "copy_window.rs"]
mod copy_window;
#[path = "forge_l5fp_results.rs"]
mod forge_l5fp_results;
#[path = "forge_l5fx_results.rs"]
mod forge_l5fx_results;
#[path = "ipc_bytes.rs"]
mod ipc_bytes;
#[path = "ipc_frame.rs"]
mod ipc_frame;
#[path = "output_binding.rs"]
mod output_binding;
#[path = "verify_leaf.rs"]
mod verify_leaf;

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
