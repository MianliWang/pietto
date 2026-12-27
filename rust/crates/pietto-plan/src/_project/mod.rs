//! Package `_project` in `pietto-plan`.

#[cfg(test)]
mod forge_tests;
#[cfg(test)]
mod forge_tests_l5fp_plan2;
#[cfg(test)]
mod forge_tests_l5fp_plan3;
pub mod project_sql_emission_parameters;
pub mod project_sql_plan;
pub mod project_sql_plan_aggregation;
pub mod project_sql_plan_expressions;
pub mod project_sql_plan_inspection;
pub mod project_sql_plan_joins;
pub mod project_sql_plan_literals;
pub mod project_sql_plan_nested;
pub mod project_sql_plan_portable;
pub mod project_sql_plan_reads;
pub mod project_sql_plan_requirements;
pub mod project_sql_plan_results;
pub mod project_sql_plan_rewrites;
pub mod project_sql_plan_sets;
pub mod project_sql_plan_source_maps;
pub mod project_sql_plan_target_assessment;
pub mod project_sql_plan_target_mapping;
pub mod project_sql_plan_values;
pub mod project_sql_plan_verification;
pub mod project_sql_plan_windows;
