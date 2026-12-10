//! Forged-input ports of lane l5fp-plan2 (`stage2/lanes/L5-FORGE-INDEX.md` §4): each test is one
//! Python test function of Pietto 0.2.3 (its first doc line names it), built from the same
//! source text, forged the same way and refused the same way.
#![allow(clippy::arc_with_non_send_sync)] // the plan's records are not `Send`/`Sync`

#[path = "forge_l5fp_plan2/common.rs"]
mod common;

#[path = "forge_l5fp_plan2/test_plan_demands.rs"]
mod test_plan_demands;

#[path = "forge_l5fp_plan2/test_plan_source_maps.rs"]
mod test_plan_source_maps;

#[path = "forge_l5fp_plan2/test_plan_grouped.rs"]
mod test_plan_grouped;

#[path = "forge_l5fp_plan2/test_plan_row_values.rs"]
mod test_plan_row_values;
