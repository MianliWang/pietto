//! The crate's one integration-test binary: each former `tests/*.rs` target is a module here
//! and the shared helpers are declared once. `#[path]` mounts each module as a mod-rs file, so
//! its own `mod` declarations resolve as they did at a crate root.
#![forbid(clippy::disallowed_types, clippy::disallowed_methods)]
#![allow(clippy::module_inception)] // a former root wraps its submodules in a module of its own name
#![recursion_limit = "1024"] // `Witness::of` checks `Send`/`Sync` over the deep record graph

mod forge;

#[path = "../../pietto-emit/tests/forge/recorded_orders.rs"]
mod recorded_orders;
#[path = "../../pietto-ast/tests/thread_hook.rs"]
mod thread_hook;

#[path = "authored.rs"]
mod authored;
#[path = "compiled_ir.rs"]
mod compiled_ir;
#[path = "compiled_records.rs"]
mod compiled_records;
#[path = "fact_provenance.rs"]
mod fact_provenance;
#[path = "forge_l5fp_pcore1.rs"]
mod forge_l5fp_pcore1;
#[path = "forge_l5fp_plan2.rs"]
mod forge_l5fp_plan2;
#[path = "forge_l5fp_qbir1.rs"]
mod forge_l5fp_qbir1;
#[path = "forge_l5fp_qbir2.rs"]
mod forge_l5fp_qbir2;
#[path = "forge_l5fx_qbir.rs"]
mod forge_l5fx_qbir;
#[path = "grouped_context.rs"]
mod grouped_context;
#[path = "identity.rs"]
mod identity;
#[path = "invalidation.rs"]
mod invalidation;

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
