//! The crate's one integration-test binary: each former `tests/*.rs` target is a module here
//! and the shared helpers are declared once. `#[path]` mounts each module as a mod-rs file, so
//! its own `mod` declarations resolve as they did at a crate root.
#![forbid(clippy::disallowed_types, clippy::disallowed_methods)]
#![allow(clippy::module_inception)] // a module's inline `mod <stem> { .. }` reads `tests/<stem>/`

#[macro_use]
#[path = "../../pietto-project-core/tests/forge/mod.rs"]
mod forge;
mod common;
#[path = "../../pietto-ast/tests/thread_hook.rs"]
mod thread_hook;

#[path = "editor_oracle.rs"]
mod editor_oracle;
#[path = "forge_l5fp_pcore1.rs"]
mod forge_l5fp_pcore1;
#[path = "forge_l5fp_pcore2.rs"]
mod forge_l5fp_pcore2;
#[path = "forge_l5fp_pkg1.rs"]
mod forge_l5fp_pkg1;
#[path = "forge_l5fp_pkg2.rs"]
mod forge_l5fp_pkg2;
#[path = "key_transfer.rs"]
mod key_transfer;
#[path = "let_visibility.rs"]
mod let_visibility;
#[path = "lineage.rs"]
mod lineage;
#[path = "package_check.rs"]
mod package_check;
#[path = "package_resolution.rs"]
mod package_resolution;
#[path = "query_block.rs"]
mod query_block;
#[path = "result_roles.rs"]
mod result_roles;
#[path = "row_keys.rs"]
mod row_keys;
#[path = "selection_oracle.rs"]
mod selection_oracle;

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
