//! Forged-input ports of lane l5fp-plan3 (`stage2/lanes/L5-FORGE-INDEX.md` §4): each test is one
//! Python test function of Pietto 0.2.3 (its first doc line names it), built from the same
//! source text, forged the same way and refused the same way.
#![allow(clippy::arc_with_non_send_sync)] // the plan's records are not `Send`/`Sync`

#[path = "forge_l5fp_plan3/common.rs"]
mod common;

#[path = "forge_l5fp_plan3/test_plan_set_bodies.rs"]
mod test_plan_set_bodies;

#[path = "forge_l5fp_plan3/test_plan_fixed_literals.rs"]
mod test_plan_fixed_literals;

#[path = "forge_l5fp_plan3/test_plan_windows.rs"]
mod test_plan_windows;

#[path = "forge_l5fp_plan3/test_harness_plan_portability.rs"]
mod test_harness_plan_portability;

#[path = "forge_l5fp_plan3/test_plan_target_profiles.rs"]
mod test_plan_target_profiles;
