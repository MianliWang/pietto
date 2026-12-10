//! Forged-input ports of lane l5fp-plan1 (`stage2/lanes/L5-FORGE-INDEX.md` §4) whose Python test
//! also refuses the forged bundle through the public `load_bundle` (`_load_refusal`): pietto-
//! compiled's replay (`tests/forge_l5fp_plan1/replay.rs` there, its recorded fixture) with
//! `load_bundle`'s calls replayed here as well.

#[allow(dead_code)]
#[path = "../../pietto-compiled/tests/forge_l5fp_plan1/common.rs"]
mod lane;

#[allow(dead_code)]
#[path = "../../pietto-compiled/tests/forge_l5fp_plan1/replay.rs"]
mod replay;

#[allow(dead_code)]
#[path = "../../pietto-compiled/tests/forge_l5fp_plan1/hooks.rs"]
mod hooks;

#[path = "forge_l5fp_plan1/test_execution_compiled_families.rs"]
mod test_execution_compiled_families;
