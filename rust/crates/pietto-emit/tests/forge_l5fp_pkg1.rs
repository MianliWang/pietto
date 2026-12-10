//! L5 forged-input ports of lane l5fp-pkg1 in pietto-emit (L5-FORGE-INDEX §3-§4): one submodule
//! per Python test file, one Rust test per Python function, each opening with the Python node it
//! ports. The project is the one the Python test wrote, `_pietto_sql_emission.fixture("postgres")`,
//! recorded in `tests/fixtures/forge_l5fp_pkg1.jsonl` by
//! `stage2/prep/l5fp-pkg1/dump_overlay_fixture.py` (c32efdd tests over the pure 0.2.3 package).

#![allow(clippy::arc_with_non_send_sync)] // the plan and emission types are not Send/Sync

/// This binary's recorded projects.
const FIXTURE: &str = "forge_l5fp_pkg1";

/// The ports, `tests/forge_l5fp_pkg1/<python stem>.rs` (a crate root reads its own directory).
mod forge_l5fp_pkg1 {
    mod test_project_editor_overlays;
}
