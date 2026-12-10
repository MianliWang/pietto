//! L5 forged-input ports of lane l5fp-emit1 (L5-FORGE-INDEX §3-§4) whose refusal sits in project
//! emission: one submodule per Python test file, one Rust test per Python function, each opening
//! with the Python node it ports. The projects are the ones each Python test built, recorded in
//! `tests/fixtures/forge_l5fp_emit1.jsonl` by `stage2/prep/l5fp-emit1/dump_artifact_cases.py`
//! (the module fixture `built` of `test_sql_artifact_requirements.py`, from the c32efdd helper).

#![allow(clippy::arc_with_non_send_sync)] // the plan and emission types are not Send/Sync

/// This binary's recorded `build_case` calls.
const FIXTURE: &str = "forge_l5fp_emit1";

/// The ports, `tests/forge_l5fp_emit1/<python stem>.rs`.
mod forge_l5fp_emit1 {
    mod test_cli_project_emit_sql;
    mod test_sql_artifact_requirements;
    mod test_sql_sqlite_project_emission;
}
