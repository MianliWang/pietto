//! The crate's one integration-test binary: each former `tests/*.rs` target is a module here
//! and the shared helpers are declared once. `#[path]` mounts each module as a mod-rs file, so
//! its own `mod` declarations resolve as they did at a crate root.
#![allow(clippy::module_inception)] // a module's inline `mod <stem> { .. }` reads `tests/<stem>/`

mod support;

#[path = "capability_pure_boundary.rs"]
mod capability_pure_boundary;
#[path = "emission_portable_schema.rs"]
mod emission_portable_schema;
#[path = "extension_catalog_inspection_pure_boundary.rs"]
mod extension_catalog_inspection_pure_boundary;
#[path = "extension_catalog_pure_boundary.rs"]
mod extension_catalog_pure_boundary;
#[path = "forge_l5fp_front1.rs"]
mod forge_l5fp_front1;
#[path = "forge_l5fp_front2.rs"]
mod forge_l5fp_front2;
#[path = "module_pure_boundary.rs"]
mod module_pure_boundary;
#[path = "module_pure_ports.rs"]
mod module_pure_ports;
#[path = "package_pure_boundary.rs"]
mod package_pure_boundary;
#[path = "plan_portable_schema.rs"]
mod plan_portable_schema;
#[path = "project_query_block_ir_pure_boundary.rs"]
mod project_query_block_ir_pure_boundary;
#[path = "project_sql_plan_pure_boundary.rs"]
mod project_sql_plan_pure_boundary;
#[path = "result_contract_pure_boundary.rs"]
mod result_contract_pure_boundary;

/// Every `tests/*.rs` file is a module here or a `[[test]]` target of its own, so a file added
/// later cannot silently stop running.
#[test]
fn every_test_file_is_declared() {
    let (main, manifest) = (include_str!("main.rs"), include_str!("../Cargo.toml"));
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let mut missing = Vec::new();
    for entry in std::fs::read_dir(dir).expect("tests dir") {
        let name = entry.expect("entry").file_name().into_string().expect("utf-8");
        let Some(stem) = name.strip_suffix(".rs") else { continue };
        if stem != "main"
            && !main.contains(&format!("mod {stem};"))
            && !manifest.contains(&format!("name = \"{stem}\""))
        {
            missing.push(name);
        }
    }
    assert!(missing.is_empty(), "declare these in tests/main.rs: {missing:?}");
}
