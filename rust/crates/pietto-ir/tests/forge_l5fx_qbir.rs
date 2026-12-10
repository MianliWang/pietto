//! The file-mode IR forge fixtures' proof (lane l5fx-qbir): the builder lowers a source text and
//! the kit's `replace!` forges an IR record the way the Python tests do; the l5fp-qbir2 ports of
//! `tests/test_ir_*.py` join this binary's pattern in their own `forge_l5fp_qbir2.rs`.
#![allow(clippy::arc_with_non_send_sync)]

use crate::forge;

use forge::build;

/// The builder lowers one declaration and leaves no diagnostic for a clean source.
#[test]
fn file_mode_ir_builder_lowers_a_clean_source() {
    let built = build(
        "shape Row:\n    id: Int\nsource rows: Row = postgres.table(\"rows\")\nquery q:\n    from rows\n    select id\n",
    );
    assert!(
        built.ir.diagnostics.is_empty(),
        "{:?}",
        built.ir.diagnostics
    );
    assert!(built.ir.ir.is_some());
}
