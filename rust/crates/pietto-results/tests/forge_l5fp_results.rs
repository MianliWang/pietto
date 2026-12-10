//! Forged-input and internal-object tests of `tests/test_results_{reader,ipc,arrow_ownership,
//! ingress,timestamp_uuid,portability,nested_relations}.py` (lane l5fp-results, `stage2/lanes/L5-FORGE-INDEX.md` §4): each test builds its
//! roots from source text through `emit_project_sql`, applies the Python test's forgery and
//! asserts its refusal. Python's `_arrow` (the lazy pyarrow import) and its SDK stand-ins have no
//! Rust counterpart: arrow-rs is linked and the IPC payload walk reads real encapsulated
//! messages, built here with arrow-ipc's own flatbuffer builders (`common.rs`).
#![allow(clippy::arc_with_non_send_sync)]

#[path = "forge_l5fp_results/common.rs"]
mod common;
#[path = "forge_l5fp_results/test_results_arrow_ownership.rs"]
mod test_results_arrow_ownership;
#[path = "forge_l5fp_results/test_results_ingress.rs"]
mod test_results_ingress;
#[path = "forge_l5fp_results/test_results_ipc.rs"]
mod test_results_ipc;
#[path = "forge_l5fp_results/test_results_nested_relations.rs"]
mod test_results_nested_relations;
#[path = "forge_l5fp_results/test_results_portability.rs"]
mod test_results_portability;
#[path = "forge_l5fp_results/test_results_reader.rs"]
mod test_results_reader;
#[path = "forge_l5fp_results/test_results_timestamp_uuid.rs"]
mod test_results_timestamp_uuid;
