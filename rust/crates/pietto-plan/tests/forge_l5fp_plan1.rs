//! Forged-input ports of lane l5fp-plan1 (`stage2/lanes/L5-FORGE-INDEX.md` §4): each test is one
//! Python test function of Pietto 0.2.3 (its first doc line names it), built from the same
//! source text, forged the same way and refused the same way.
#![allow(clippy::arc_with_non_send_sync)] // the plan's records are not `Send`/`Sync`

#[path = "forge_l5fp_plan1/common.rs"]
mod common;

#[path = "forge_l5fp_plan1/test_harness_plan_conformance.rs"]
mod test_harness_plan_conformance;
