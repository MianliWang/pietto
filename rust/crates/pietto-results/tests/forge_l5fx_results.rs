//! Forged-input and internal-object tests of `tests/test_results_{contract,text,numeric,
//! scalar_carriers,decimal}.py` (lane l5fx-results, `stage2/lanes/L5-FORGE-INDEX.md` §4): each
//! test builds its roots from source text through `emit_project_sql`, applies the Python test's
//! forgery and asserts its refusal. Python's `_arrow` (the lazy pyarrow import) has no Rust
//! counterpart: arrow-rs is linked, so `ARROW_DEPENDENCY_MISSING` cases assert the binding
//! instead, and the `monkeypatch.setattr(arrow, "_arrow", forbidden)` guards need no stand-in.
#![allow(clippy::arc_with_non_send_sync)]

#[path = "forge_l5fx_results/test_results_contract.rs"]
mod test_results_contract;
#[path = "forge_l5fx_results/test_results_decimal.rs"]
mod test_results_decimal;
#[path = "forge_l5fx_results/test_results_numeric.rs"]
mod test_results_numeric;
#[path = "forge_l5fx_results/test_results_scalar_carriers.rs"]
mod test_results_scalar_carriers;
#[path = "forge_l5fx_results/test_results_text.rs"]
mod test_results_text;
