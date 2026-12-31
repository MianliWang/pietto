//! Package `_project` in `pietto-emit`.

// Test seam: dev-dependencies only (L5 forge ports).
#[cfg(feature = "forge-hooks")]
pub mod forge_hooks;
mod project_asof_joins;
pub mod project_catalog_storage;
pub mod project_check_emission;
mod project_check_verification;
pub mod project_cube_export;
mod project_cube_models;
pub mod project_dbt_export;
mod project_dbt_semantics;
pub mod project_duckdb_contract;
pub mod project_duckdb_emission;
pub mod project_duckdb_sql;
mod project_duckdb_times;
mod project_export;
mod project_export_models;
mod project_grouping_sets;
pub mod project_mysql_enum;
pub mod project_needed_rows;
pub mod project_premise_proof;
pub mod project_premises;
pub mod project_scalar_meaning;
pub mod project_sql_emission;
pub mod project_sql_emission_aggregation;
pub mod project_sql_emission_ast;
pub mod project_sql_emission_branches;
mod project_sql_emission_captured;
pub mod project_sql_emission_cli;
pub mod project_sql_emission_contract;
pub(crate) mod project_sql_emission_durations;
pub mod project_sql_emission_enums;
pub mod project_sql_emission_extremes;
mod project_sql_emission_first;
pub mod project_sql_emission_grouping_sets;
pub mod project_sql_emission_guards;
mod project_sql_emission_inputs;
pub mod project_sql_emission_inspection;
pub mod project_sql_emission_joins;
pub mod project_sql_emission_late;
pub mod project_sql_emission_lineage;
mod project_sql_emission_listed;
pub mod project_sql_emission_looked_up;
pub mod project_sql_emission_nested;
pub mod project_sql_emission_orphans;
pub mod project_sql_emission_paired;
pub mod project_sql_emission_pushed;
pub mod project_sql_emission_rendering;
mod project_sql_emission_request;
pub mod project_sql_emission_results;
pub mod project_sql_emission_rows;
pub mod project_sql_emission_scopes;
pub mod project_sql_emission_sets;
pub mod project_sql_emission_suggestions;
pub mod project_sql_emission_unnest;
pub mod project_sql_emission_unread;
pub mod project_sql_emission_values;
pub mod project_sql_emission_verification;
pub mod project_sql_emission_windows;
pub mod project_sqlite_contract;
pub mod project_sqlite_decimals;
pub mod project_sqlite_emission;
mod project_sqlite_first;
pub mod project_sqlite_quotients;
pub mod project_sqlite_sql;
pub mod project_warehouse;

/// Test-only stand-in for a function that a test makes wrong (compiled only under `cargo test`,
/// as pietto-cli-core's `seam`).
#[cfg(test)]
pub(crate) mod seam {
    use std::cell::Cell;

    thread_local! {
        /// The rules of DuckDB emission for computed Decimals made to give one digit too many.
        pub(crate) static WIDER_DECIMAL_RULES: Cell<bool> = const { Cell::new(false) };
    }
}
