//! The crate's one integration-test binary: each former `tests/*.rs` target is a module here
//! and the shared helpers are declared once. `#[path]` mounts each module as a mod-rs file, so
//! its own `mod` declarations resolve as they did at a crate root.
#![forbid(clippy::disallowed_types, clippy::disallowed_methods)]
#![allow(clippy::module_inception)] // a module's inline `mod <stem> { .. }` reads `tests/<stem>/`

mod forge;

#[path = "config_oracle.rs"]
mod config_oracle;
#[path = "discovery_oracle.rs"]
mod discovery_oracle;
#[path = "forge_l5fp_pkg1.rs"]
mod forge_l5fp_pkg1;
#[path = "forge_l5fp_pkg2.rs"]
mod forge_l5fp_pkg2;
#[path = "forge_l5fx_pkg.rs"]
mod forge_l5fx_pkg;
#[path = "loader_oracle.rs"]
mod loader_oracle;
#[path = "locator_oracle.rs"]
mod locator_oracle;
#[path = "manifest_capability_keys.rs"]
mod manifest_capability_keys;
#[path = "manifest_oracle.rs"]
mod manifest_oracle;
#[path = "package_compilation.rs"]
mod package_compilation;
#[path = "package_source.rs"]
mod package_source;
#[path = "package_stream.rs"]
mod package_stream;
#[path = "plan_oracle.rs"]
mod plan_oracle;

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
