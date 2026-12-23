//! The crate's one integration-test binary: each former `tests/*.rs` target is a module here
//! and the shared helpers are declared once. `#[path]` mounts each module as a mod-rs file, so
//! its own `mod` declarations resolve as they did at a crate root.
#![forbid(clippy::disallowed_types, clippy::disallowed_methods)]
#![allow(clippy::module_inception)] // a former root wraps its submodules in a module of its own name

#[path = "contract_entry.rs"]
mod contract_entry;
#[path = "export_dbt_entry.rs"]
mod export_dbt_entry;
#[path = "fetch_entry.rs"]
mod fetch_entry;
#[path = "fix_replays.rs"]
mod fix_replays;
#[path = "forge_l5fp_front1.rs"]
mod forge_l5fp_front1;
#[path = "forge_l5fp_pcore1.rs"]
mod forge_l5fp_pcore1;
#[path = "forge_l5fp_pcore2.rs"]
mod forge_l5fp_pcore2;
#[path = "forge_l5fp_pkg1.rs"]
mod forge_l5fp_pkg1;
#[path = "forge_l5fx_pcore.rs"]
mod forge_l5fx_pcore;
#[path = "nonutf8_paths.rs"]
mod nonutf8_paths;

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
