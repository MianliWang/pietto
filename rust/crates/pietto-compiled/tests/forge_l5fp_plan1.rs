//! Forged-input ports of lane l5fp-plan1 (`stage2/lanes/L5-FORGE-INDEX.md` §4) whose structures
//! are compiled inputs: each test is one Python test function of Pietto 0.2.3 (its first doc line
//! names it), built from the same source text, forged the same way and refused the same way.

#[path = "forge_l5fp_plan1/common.rs"]
mod lane;

#[path = "forge_l5fp_plan1/test_execution_compiled_families.rs"]
mod test_execution_compiled_families;

#[allow(dead_code)] // `stub_statuses` serves pietto-execution's binary
#[path = "forge_l5fp_plan1/replay.rs"]
mod replay;

#[path = "forge_l5fp_plan1/hooks.rs"]
mod hooks;
