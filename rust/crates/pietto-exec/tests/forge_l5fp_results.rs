//! Forged-input ports of lane l5fp-results whose refusals sit in or above this crate
//! (L5-FORGE-INDEX §4): `tests/test_execution_outputs.py` (base `c32efdd`) calls exec's
//! `bind_postgres_output`, `decode_carrier_rows`, `ExecutionPayloads` and
//! `prepare_bound_execution` next to pietto-results' `verify_output`. Each test's first doc line
//! names its Python function.

#[path = "forge_l5fp_results/test_execution_outputs.rs"]
mod test_execution_outputs;
