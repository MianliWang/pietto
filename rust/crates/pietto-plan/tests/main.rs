//! The crate's one integration-test binary: each former `tests/*.rs` target is a module here
//! and the shared helpers are declared once. `#[path]` mounts each module as a mod-rs file, so
//! its own `mod` declarations resolve as they did at a crate root.
#![forbid(clippy::disallowed_types, clippy::disallowed_methods)]

#[macro_use]
mod forge;
// `plan_ast`'s corpus helpers, which mount the vectors `portable` reads (one copy).
#[path = "../../pietto-semantic/tests/common/mod.rs"]
mod semantic_common;
use semantic_common::vectors;

#[path = "../../pietto-ast/tests/thread_hook.rs"]
mod thread_hook;

#[path = "emission_parameters.rs"]
mod emission_parameters;
#[path = "forge_l5fp_plan1.rs"]
mod forge_l5fp_plan1;
#[path = "forge_l5fp_plan2.rs"]
mod forge_l5fp_plan2;
#[path = "forge_l5fp_plan3.rs"]
mod forge_l5fp_plan3;
#[path = "forge_l5fp_qbir1.rs"]
mod forge_l5fp_qbir1;
#[path = "forge_l5fx_plan.rs"]
mod forge_l5fx_plan;
#[path = "forge_l5fx_qbir.rs"]
mod forge_l5fx_qbir;
#[path = "plan_ast.rs"]
mod plan_ast;
#[path = "plan_reports.rs"]
mod plan_reports;
#[path = "portable.rs"]
mod portable;
#[path = "reads.rs"]
mod reads;
#[path = "rewrites.rs"]
mod rewrites;
#[path = "rewrites_distinct.rs"]
mod rewrites_distinct;
#[path = "scalar_valid.rs"]
mod scalar_valid;
#[path = "single_match.rs"]
mod single_match;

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
