//! The crate's one integration-test binary: each former `tests/*.rs` target is a module here
//! and the shared helpers are declared once. `#[path]` mounts each module as a mod-rs file, so
//! its own `mod` declarations resolve as they did at a crate root.
#![forbid(clippy::disallowed_types, clippy::disallowed_methods)]
#![allow(clippy::module_inception)] // a module's inline `mod <stem> { .. }` reads `tests/<stem>/`

#[macro_use]
mod forge;
mod common;
#[path = "../../pietto-emit/tests/forge/recorded_orders.rs"]
mod recorded_orders;
#[path = "../../pietto-ast/tests/thread_hook.rs"]
mod thread_hook;
use common::vectors; // pietto-ast's oracle vectors, as `common` mounts them

#[path = "analysis_invalidation.rs"]
mod analysis_invalidation;
#[path = "captures.rs"]
mod captures;
#[path = "compiled_input.rs"]
mod compiled_input;
#[path = "derive_compiled.rs"]
mod derive_compiled;
#[path = "fact_provenance.rs"]
mod fact_provenance;
#[path = "forge_l5fp_front1.rs"]
mod forge_l5fp_front1;
#[path = "forge_l5fp_front2.rs"]
mod forge_l5fp_front2;
#[path = "forge_l5fp_pcore1.rs"]
mod forge_l5fp_pcore1;
#[path = "forge_l5fp_pcore2.rs"]
mod forge_l5fp_pcore2;
#[path = "forge_l5fp_pcore3.rs"]
mod forge_l5fp_pcore3;
#[path = "forge_l5fp_pkg1.rs"]
mod forge_l5fp_pkg1;
#[path = "forge_l5fp_pkg2.rs"]
mod forge_l5fp_pkg2;
#[path = "forge_l5fp_sem1.rs"]
mod forge_l5fp_sem1;
#[path = "forge_l5fx_pcore.rs"]
mod forge_l5fx_pcore;
#[path = "forge_l5fx_sem.rs"]
mod forge_l5fx_sem;
#[path = "hints.rs"]
mod hints;
#[path = "ir_tables.rs"]
mod ir_tables;
#[path = "layered_identity.rs"]
mod layered_identity;
#[path = "mgraph.rs"]
mod mgraph;
#[path = "mgraph_diag.rs"]
mod mgraph_diag;
#[path = "model_states.rs"]
mod model_states;
#[path = "model_validators.rs"]
mod model_validators;
#[path = "module_facts.rs"]
mod module_facts;
#[path = "once.rs"]
mod once;
#[path = "package_compilation.rs"]
mod package_compilation;
#[path = "pcore4_expression_values.rs"]
mod pcore4_expression_values;
#[path = "pcore4_unnest.rs"]
mod pcore4_unnest;
#[path = "project_ir_scope.rs"]
mod project_ir_scope;
#[path = "query_parameters.rs"]
mod query_parameters;
#[path = "relation_graph.rs"]
mod relation_graph;
#[path = "rexpr.rs"]
mod rexpr;
#[path = "rexpr_facts.rs"]
mod rexpr_facts;
#[path = "row_graph.rs"]
mod row_graph;
#[path = "semantic_frames.rs"]
mod semantic_frames;
#[path = "total_order.rs"]
mod total_order;
#[path = "trusted_source.rs"]
mod trusted_source;
#[path = "values.rs"]
mod values;
#[path = "winpersist.rs"]
mod winpersist;
#[path = "work_growth.rs"]
mod work_growth;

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
