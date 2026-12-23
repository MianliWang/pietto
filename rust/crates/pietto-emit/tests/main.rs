//! The crate's one integration-test binary: each former `tests/*.rs` target is a module here
//! and the shared helpers are declared once. `#[path]` mounts each module as a mod-rs file, so
//! its own `mod` declarations resolve as they did at a crate root.
#![forbid(clippy::disallowed_types, clippy::disallowed_methods)]
#![allow(clippy::module_inception)] // a former root wraps its submodules in a module of its own name

#[allow(clippy::arc_with_non_send_sync)] // the plan and emission types are not `Send`/`Sync`
mod forge;

#[path = "../../pietto-ast/tests/thread_hook.rs"]
mod thread_hook;

#[path = "aggregation_oracle.rs"]
mod aggregation_oracle;
#[path = "compiled_meaning.rs"]
mod compiled_meaning;
#[path = "compiled_plan.rs"]
mod compiled_plan;
#[path = "compiled_readers.rs"]
mod compiled_readers;
#[path = "compiled_render.rs"]
mod compiled_render;
#[path = "compiled_result_body.rs"]
mod compiled_result_body;
#[path = "compiled_stages.rs"]
mod compiled_stages;
#[path = "compiled_units.rs"]
mod compiled_units;
#[path = "contract_checks.rs"]
mod contract_checks;
#[path = "cube_export.rs"]
mod cube_export;
#[path = "dbt_export.rs"]
mod dbt_export;
#[path = "details.rs"]
mod details;
#[path = "duckdb_laws_oracle.rs"]
mod duckdb_laws_oracle;
#[path = "duckdb_sql.rs"]
mod duckdb_sql;
#[path = "export_cases.rs"]
mod export_cases;
#[path = "forge_l5fp_emit1.rs"]
mod forge_l5fp_emit1;
#[path = "forge_l5fp_emit2.rs"]
mod forge_l5fp_emit2;
#[path = "forge_l5fp_pkg1.rs"]
mod forge_l5fp_pkg1;
#[path = "forge_l5fp_qbir1.rs"]
mod forge_l5fp_qbir1;
#[path = "forge_l5fx_emit.rs"]
mod forge_l5fx_emit;
#[path = "forge_l5fx_plan.rs"]
mod forge_l5fx_plan;
#[path = "forge_l5fx_qbir.rs"]
mod forge_l5fx_qbir;
#[path = "inspection.rs"]
mod inspection;
#[path = "laws_oracle.rs"]
mod laws_oracle;
#[path = "levels.rs"]
mod levels;
#[path = "lineage.rs"]
mod lineage;
#[path = "memory_project.rs"]
mod memory_project;
#[path = "order_expressions.rs"]
mod order_expressions;
#[path = "package_owners.rs"]
mod package_owners;
#[path = "paired_oracle.rs"]
mod paired_oracle;
#[path = "premises_oracle.rs"]
mod premises_oracle;
#[path = "ranked_oracle.rs"]
mod ranked_oracle;
#[path = "read_contract.rs"]
mod read_contract;
#[path = "rewrites.rs"]
mod rewrites;
#[path = "rewrites_distinct.rs"]
mod rewrites_distinct;
#[path = "rows_carriers.rs"]
mod rows_carriers;
#[path = "rows_tables.rs"]
mod rows_tables;
#[path = "serialize_integrity.rs"]
mod serialize_integrity;
#[path = "sited_oracle.rs"]
mod sited_oracle;
#[path = "sqlite_emission.rs"]
mod sqlite_emission;
#[path = "sqlite_laws.rs"]
mod sqlite_laws;
#[path = "sqlite_projects.rs"]
mod sqlite_projects;
#[path = "sqlite_sql.rs"]
mod sqlite_sql;
#[path = "suggestions_oracle.rs"]
mod suggestions_oracle;
#[path = "values_oracle.rs"]
mod values_oracle;
#[path = "verification_laws.rs"]
mod verification_laws;
#[path = "verification_mutants.rs"]
mod verification_mutants;
#[path = "verification_results.rs"]
mod verification_results;
#[path = "window_laws_oracle.rs"]
mod window_laws_oracle;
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
