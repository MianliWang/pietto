//! Forged-input ports of lane l5fx-plan (`stage2/lanes/L5-FORGE-INDEX.md` §4): each test is one
//! Python test function of Pietto 0.2.3 (its first doc line names it), built from the same
//! source text, forged the same way and refused the same way.
#![allow(clippy::arc_with_non_send_sync)] // the plan's records are not `Send`/`Sync`

#[path = "forge_l5fx_plan/test_plan_selected_scan.rs"]
pub mod test_plan_selected_scan;

#[path = "forge_l5fx_plan/test_plan_named_producers.rs"]
mod test_plan_named_producers;

#[path = "forge_l5fx_plan/test_plan_result_bounds.rs"]
pub mod test_plan_result_bounds;

#[path = "forge_l5fx_plan/test_plan_join_scopes.rs"]
mod test_plan_join_scopes;

#[path = "forge_l5fx_plan/test_sql_query_parameters.rs"]
mod test_sql_query_parameters;
