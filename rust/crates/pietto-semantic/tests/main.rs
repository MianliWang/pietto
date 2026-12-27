//! The crate's one integration-test binary: each former `tests/*.rs` target is a module here
//! and the shared helpers are declared once. `#[path]` mounts each module as a mod-rs file, so
//! its own `mod` declarations resolve as they did at a crate root.
#![forbid(clippy::disallowed_types, clippy::disallowed_methods)]

mod common;
mod forge;
// One copy: `common` mounts the vectors.
use common::vectors;

#[path = "../../pietto-ast/tests/thread_hook.rs"]
mod thread_hook;

#[path = "aggregates.rs"]
mod aggregates;
#[path = "analyzer.rs"]
mod analyzer;
#[path = "asof_join.rs"]
mod asof_join;
#[path = "capabilities.rs"]
mod capabilities;
#[path = "capability_composition.rs"]
mod capability_composition;
#[path = "capability_tables.rs"]
mod capability_tables;
#[path = "capability_windows.rs"]
mod capability_windows;
#[path = "data_rules.rs"]
mod data_rules;
#[path = "existence.rs"]
mod existence;
#[path = "expressions.rs"]
mod expressions;
#[path = "extension_catalog.rs"]
mod extension_catalog;
#[path = "float_calls.rs"]
mod float_calls;
#[path = "forge_l5fp_front1.rs"]
mod forge_l5fp_front1;
#[path = "forge_l5fp_pcore1.rs"]
mod forge_l5fp_pcore1;
#[path = "forge_l5fp_sem1.rs"]
mod forge_l5fp_sem1;
#[path = "forge_l5fp_sem2.rs"]
mod forge_l5fp_sem2;
#[path = "forge_l5fx_sem.rs"]
mod forge_l5fx_sem;
#[path = "generators_gate.rs"]
mod generators_gate;
#[path = "join_rows.rs"]
mod join_rows;
#[path = "let_scopes.rs"]
mod let_scopes;
#[path = "model_paths.rs"]
mod model_paths;
#[path = "models.rs"]
mod models;
#[path = "needed_rows.rs"]
mod needed_rows;
#[path = "premises.rs"]
mod premises;
#[path = "read_once.rs"]
mod read_once;
#[path = "relations.rs"]
mod relations;
#[path = "satisfying.rs"]
mod satisfying;
#[path = "sem2_calls.rs"]
mod sem2_calls;
#[path = "shapes_connectors.rs"]
mod shapes_connectors;
#[path = "signatures.rs"]
mod signatures;
#[path = "time_zones.rs"]
mod time_zones;
#[path = "total_order.rs"]
mod total_order;
#[path = "totals.rs"]
mod totals;
#[path = "window_analysis.rs"]
mod window_analysis;
#[path = "window_semantics.rs"]
mod window_semantics;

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
