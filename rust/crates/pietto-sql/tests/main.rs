//! The crate's one integration-test binary: each former `tests/*.rs` target is a module here
//! and the shared helpers are declared once. `#[path]` mounts each module as a mod-rs file, so
//! its own `mod` declarations resolve as they did at a crate root.
#![forbid(clippy::disallowed_types, clippy::disallowed_methods)]

#[path = "../../pietto-emit/tests/forge/recorded_orders.rs"]
mod recorded_orders;
#[path = "../../pietto-ast/tests/thread_hook.rs"]
mod thread_hook;

#[path = "check_shapes.rs"]
mod check_shapes;
#[path = "forge_l5fp_emit1.rs"]
mod forge_l5fp_emit1;
#[path = "forge_l5fp_emit2.rs"]
mod forge_l5fp_emit2;
#[path = "forge_l5fp_front1.rs"]
mod forge_l5fp_front1;
#[path = "forge_l5fp_qbir2.rs"]
mod forge_l5fp_qbir2;
#[path = "forge_l5fx_front.rs"]
mod forge_l5fx_front;
#[path = "grouping_sets.rs"]
mod grouping_sets;
#[path = "literals.rs"]
mod literals;
#[path = "mysql_ctes.rs"]
mod mysql_ctes;
#[path = "mysql_double.rs"]
mod mysql_double;
#[path = "mysql_paired_names.rs"]
mod mysql_paired_names;
#[path = "mysql_render.rs"]
mod mysql_render;
#[path = "oracle_emit.rs"]
mod oracle_emit;
#[path = "oracle_expressions.rs"]
mod oracle_expressions;
#[path = "output_limit.rs"]
mod output_limit;
#[path = "statement_ctes.rs"]
mod statement_ctes;
#[path = "window_runtime.rs"]
mod window_runtime;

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
