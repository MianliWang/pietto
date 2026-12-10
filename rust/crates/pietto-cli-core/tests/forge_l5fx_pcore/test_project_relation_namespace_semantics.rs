//! `tests/test_project_relation_namespace_semantics.py`: a text project check reports relation
//! diagnostics without the compiler pipeline (its static half: `stage.rs`).

use crate::forge_l5fx_pcore::{SEMANTIC_ERROR, check, project};

/// tests/test_project_relation_namespace_semantics.py::test_project_text_check_reports_relation_diagnostics_after_slice7
#[test]
fn test_project_text_check_reports_relation_diagnostics_after_slice7() {
    let root = project(
        "text_relation_error",
        &[("private_relation_error.pietto", SEMANTIC_ERROR.as_bytes())],
    );
    let (code, out, err) = check(&root, &[]);
    assert_eq!((code, out.as_str()), (1, ""));
    assert!(
        err.contains("private_relation_error.pietto:2:5 PIE-S2301 error"),
        "{err}"
    );
    assert!(err.contains("Unknown relation: missing_relation"), "{err}");
}
