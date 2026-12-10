//! `tests/test_project_semantic_model.py`: the project text output stays parse-only output (its
//! static half: `stage.rs`).

use crate::forge_l5fx_pcore::{check, project};

/// tests/test_project_semantic_model.py::test_project_text_output_remains_parse_only
#[test]
fn test_project_text_output_remains_parse_only() {
    let root = project(
        "text_parse_only",
        &[("good.pietto", b"shape Good:\n    id: Int\n")],
    );
    assert_eq!(
        check(&root, &[]),
        (
            0,
            "Project check OK: .\nFiles checked: 1\n".to_owned(),
            String::new()
        )
    );
}
