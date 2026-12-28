//! The crate's one integration-test binary: each former `tests/*.rs` target is a module here
//! and the shared helpers are declared once. `#[path]` mounts each module as a mod-rs file, so
//! its own `mod` declarations resolve as they did at a crate root.
// Sockets (Phase84's no-network guard, rust/clippy.toml): this runtime crate opens them.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#![allow(clippy::module_inception)] // a module's inline `mod <stem> { .. }` reads `tests/<stem>/`
#![recursion_limit = "1024"]

#[macro_use]
mod forge;
mod scripted;
// The owner oracles' guard manifest preparations (`_pietto_execution_guard_cases.planned`).
mod guard_fixture;
use guard_fixture::recorded_orders;
#[path = "../../pietto-compiled/tests/common/recorded_reliances.rs"]
mod recorded_reliances;
#[path = "../../pietto-ast/tests/thread_hook.rs"]
mod thread_hook;
#[path = "../../pietto-ast/tests/vectors/mod.rs"]
mod vectors;

// guard_fixture's JSON readers.
fn get<'a>(value: &'a pyvalue::json::Value, name: &str) -> Option<&'a pyvalue::json::Value> {
    match value {
        pyvalue::json::Value::Object(pairs) => (pairs.iter())
            .find(|(k, _)| *k == pyvalue::json::Key::Str(pyvalue::PyStr::from(name)))
            .map(|(_, v)| v),
        _ => None,
    }
}

fn s(value: &pyvalue::json::Value) -> String {
    match value {
        pyvalue::json::Value::Str(t) => t.as_str().expect("utf-8").to_owned(),
        other => panic!("not a str: {other:?}"),
    }
}

fn int(value: &pyvalue::json::Value) -> i64 {
    match value {
        pyvalue::json::Value::Int(n) => n.decimal_unlimited().parse().expect("i64"),
        other => panic!("not an int: {other:?}"),
    }
}

/// The Arrow metadata of a dumped ADBC column. The dumps left out the type that the driver gives
/// with a text column: `POSTGRESQL:type` is `text`.
fn adbc_metadata(arrow_type: &str, dumped: Vec<(String, String)>) -> Vec<(String, String)> {
    if arrow_type == "string" && dumped.is_empty() {
        vec![(
            "504f535447524553514c3a74797065".to_owned(),
            "74657874".to_owned(),
        )]
    } else {
        dumped
    }
}

#[path = "binding_oracle.rs"]
mod binding_oracle;
#[path = "compiled_asof.rs"]
mod compiled_asof;
#[path = "compiled_guarded_oracle.rs"]
mod compiled_guarded_oracle;
mod compiled_lookups;
#[path = "duckdb_result_oracle.rs"]
mod duckdb_result_oracle;
#[path = "enumeration_oracle.rs"]
mod enumeration_oracle;
#[path = "execution_request_oracle.rs"]
mod execution_request_oracle;
#[path = "execution_source.rs"]
mod execution_source;
#[path = "forge_l5fp_emit2.rs"]
mod forge_l5fp_emit2;
#[path = "forge_l5fp_exec1.rs"]
mod forge_l5fp_exec1;
#[path = "forge_l5fp_exec2.rs"]
mod forge_l5fp_exec2;
#[path = "forge_l5fp_exec3.rs"]
mod forge_l5fp_exec3;
#[path = "forge_l5fp_plan1.rs"]
mod forge_l5fp_plan1;
#[path = "forge_l5fp_plan2.rs"]
mod forge_l5fp_plan2;
#[path = "forge_l5fp_qbir1.rs"]
mod forge_l5fp_qbir1;
#[path = "forge_l5fp_results.rs"]
mod forge_l5fp_results;
#[path = "forge_l5fx_exec.rs"]
mod forge_l5fx_exec;
#[path = "forge_l5fx_qbir.rs"]
mod forge_l5fx_qbir;
#[path = "guard_preparation_oracle.rs"]
mod guard_preparation_oracle;
#[path = "lower_window_oracle.rs"]
mod lower_window_oracle;
#[path = "lowering_oracle.rs"]
mod lowering_oracle;
#[path = "mysql_scripted.rs"]
mod mysql_scripted;
#[path = "mysql_view_oracle.rs"]
mod mysql_view_oracle;
#[path = "mysql_views.rs"]
mod mysql_views;
#[path = "native_binding_oracle.rs"]
mod native_binding_oracle;
#[path = "nested_oracle.rs"]
mod nested_oracle;
#[path = "pg_catalog_oracle.rs"]
mod pg_catalog_oracle;
#[path = "pg_native_oracle.rs"]
mod pg_native_oracle;
#[path = "pg_reply_oracle.rs"]
mod pg_reply_oracle;
#[path = "postgres_driver_selection.rs"]
mod postgres_driver_selection;
#[path = "postgres_scripted.rs"]
mod postgres_scripted;
#[path = "postgres_views.rs"]
mod postgres_views;
#[path = "projection_oracle.rs"]
mod projection_oracle;
#[path = "r2_inputs_oracle.rs"]
mod r2_inputs_oracle;
#[path = "refinement_oracle.rs"]
mod refinement_oracle;
#[path = "refinement_order.rs"]
mod refinement_order;
#[path = "render_oracle.rs"]
mod render_oracle;
#[path = "route_facts_oracle.rs"]
mod route_facts_oracle;
#[path = "source_observation_oracle.rs"]
mod source_observation_oracle;
#[path = "sqlite_result_oracle.rs"]
mod sqlite_result_oracle;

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
