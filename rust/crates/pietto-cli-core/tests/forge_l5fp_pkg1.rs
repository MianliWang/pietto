//! L5 forged-input port of lane l5fp-pkg1 in pietto-cli-core (L5-FORGE-INDEX §3-§4): a forbid
//! row whose stage the CLI's output cannot show, observed through pietto-project's
//! `forge-counters` recorder (L3-RULINGS 2026-12-07T09:18Z, M14), which only this crate's
//! `[dev-dependencies]` enable. The test's first doc line names its Python function.

/// The ports, `tests/forge_l5fp_pkg1/<python stem>.rs` (a crate root reads its own directory).
mod forge_l5fp_pkg1 {
    mod test_project_editor_overlays;
}
