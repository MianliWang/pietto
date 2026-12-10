//! L5 forge ports of lane l5fx-jobs that need no private runtime field (the others live in the
//! in-crate `_project::forge_tests`). One submodule per Python test file; each test's first
//! doc line names its Python original. The group's builders are `forge` (`tests/forge/`).
#![cfg(target_os = "linux")] // the forge ports need a store (`tests/main.rs`)

use crate::forge;

/// The fixtures' own check: the small template's store verifies, with the base counts the
/// history replay derives.
#[test]
fn forge_store_verifies() {
    let st = forge::small_store("self-check");
    let counts = forge::verify_store(&st.workspace).unwrap();
    let expected = [
        ("jobs", 1),
        ("bindings", 1),
        ("generations", 1),
        ("attempts", 0),
        ("terminals", 0),
        ("operations", 4),
        ("captures", 0),
        ("chunks", 0),
    ];
    for (name, count) in expected {
        assert_eq!(counts[name], count, "{name}");
    }
}
