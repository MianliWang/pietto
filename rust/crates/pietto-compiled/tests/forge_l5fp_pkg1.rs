//! L5 forged-input ports of lane l5fp-pkg1 in pietto-compiled (L5-FORGE-INDEX §3-§4): one
//! submodule per Python test file, one Rust test per Python function, each opening with the Python
//! node it ports. The project is `_pietto_sql_emission.fixture("postgres")`, recorded beside
//! pietto-emit's port of the same file (`pietto-emit/tests/fixtures/forge_l5fp_pkg1.jsonl`) and
//! built by pietto-emit's forge kit.

#![allow(clippy::arc_with_non_send_sync)] // the plan and emission types are not Send/Sync

/// pietto-emit's recorded projects, from this crate's `tests/fixtures` (the kit's base).
const FIXTURE: &str = "../../../pietto-emit/tests/fixtures/forge_l5fp_pkg1";

/// The ports, `tests/forge_l5fp_pkg1/<python stem>.rs` (a crate root reads its own directory).
mod forge_l5fp_pkg1 {
    mod test_project_editor_overlays;
}
