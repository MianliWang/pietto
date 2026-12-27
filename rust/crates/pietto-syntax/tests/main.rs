//! The crate's one integration-test binary: each former `tests/*.rs` target is a module here
//! and the shared helpers are declared once. `#[path]` mounts each module as a mod-rs file, so
//! its own `mod` declarations resolve as they did at a crate root.
#![forbid(clippy::disallowed_types, clippy::disallowed_methods)]

#[macro_use]
mod forge;

#[path = "api.rs"]
mod api;
#[path = "check_rules.rs"]
mod check_rules;
#[path = "depth.rs"]
mod depth;
#[path = "fmtmig.rs"]
mod fmtmig;
#[path = "fmtmig_oracle.rs"]
mod fmtmig_oracle;
#[path = "forge_l5fp_front1.rs"]
mod forge_l5fp_front1;
#[path = "forge_l5fx_front.rs"]
mod forge_l5fx_front;
#[path = "grouping_sets.rs"]
mod grouping_sets;
#[path = "h1_trace.rs"]
mod h1_trace;
#[path = "header_lines.rs"]
mod header_lines;
#[path = "model_blocks.rs"]
mod model_blocks;
#[path = "recovery.rs"]
mod recovery;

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
