//! Package `_project` in `pietto-emit`.

// Test seam: dev-dependencies only (L5 forge ports).
#[cfg(feature = "forge-hooks")]
pub mod forge_hooks;
mod project_asof_joins;
pub mod project_cube_export;
pub mod project_dbt_export;
pub mod project_duckdb_contract;
pub mod project_duckdb_emission;
pub mod project_duckdb_sql;
mod project_export;
pub mod project_scalar_meaning;
pub mod project_sql_emission;
pub mod project_sql_emission_aggregation;
pub mod project_sql_emission_ast;
pub mod project_sql_emission_cli;
pub mod project_sql_emission_contract;
pub mod project_sql_emission_inspection;
pub mod project_sql_emission_joins;
pub mod project_sql_emission_levels;
pub mod project_sql_emission_lineage;
pub mod project_sql_emission_nested;
pub mod project_sql_emission_paired;
pub mod project_sql_emission_rendering;
pub mod project_sql_emission_results;
pub mod project_sql_emission_rows;
pub mod project_sql_emission_scopes;
pub mod project_sql_emission_sets;
pub mod project_sql_emission_suggestions;
pub mod project_sql_emission_sum_forms;
pub mod project_sql_emission_unnest;
pub mod project_sql_emission_values;
pub mod project_sql_emission_verification;
pub mod project_sql_emission_windows;
pub mod project_sqlite_contract;
pub mod project_sqlite_emission;
pub mod project_sqlite_range;
pub mod project_sqlite_sql;

/// Test-only stand-ins for the functions and constants the Python forged-input tests monkeypatch
/// (L5 forge ports, ruling Q2; compiled only under `cargo test`, as pietto-cli-core's `seam`).
#[cfg(test)]
pub(crate) mod seam {
    use std::cell::Cell;

    thread_local! {
        /// `emission.verify_row_query` patched to `lambda request, query: False`.
        pub(crate) static ROW_QUERY_REFUSED: Cell<bool> = const { Cell::new(false) };
        /// `rows.mysql_float_memberships` patched to `lambda plan: ()`.
        pub(crate) static NO_FLOAT_MEMBERSHIPS: Cell<bool> = const { Cell::new(false) };
        /// `sql_ast.ORDERED_INLINE_READ_TARGETS` patched to `{"postgres", "mysql"}`.
        pub(crate) static ORDERED_INLINE_READ_EVERYWHERE: Cell<bool> = const { Cell::new(false) };
        /// `rows.float_carrier` patched to ignore its `family`.
        pub(crate) static FLOAT_CARRIER_ANY_FAMILY: Cell<bool> = const { Cell::new(false) };
    }
}
