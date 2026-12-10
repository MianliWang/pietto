//! Forged-input ports of lane l5fp-qbir1 in pietto-plan (`stage2/lanes/L5-FORGE-INDEX.md` §4):
//! each test is one Python test function of Pietto 0.2.3 (its first doc line names it), built
//! from the same source text, forged the same way and refused the same way.
#![allow(clippy::arc_with_non_send_sync)] // the plan's records are not `Send`/`Sync`

#[path = "forge_l5fp_qbir1/test_plan_nested_relations.rs"]
mod test_plan_nested_relations;
