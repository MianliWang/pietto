//! `tests/test_project_semantic_input_units.py`: text output unchanged, no compiler pipeline (its
//! static half: `stage.rs`).

use crate::forge_l5fx_pcore::{SEMANTIC_ERROR, check, deep_project, project};

/// tests/test_project_semantic_input_units.py::test_project_text_output_remains_unchanged_and_stops_before_compiler
///
/// The parser-error project also holds a file with a semantic error: 0.2.3 reports only the
/// parser error (semantics never run after it); so does the one holding [`crate::forge_l5fx_pcore::deep`].
#[test]
fn test_project_text_output_remains_unchanged_and_stops_before_compiler() {
    let root = project(
        "text_success",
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
    let error_root = project(
        "text_parser_error",
        &[
            ("bad.pietto", b"shape Broken\n    id: Int\n"),
            ("zz.pietto", SEMANTIC_ERROR.as_bytes()),
        ],
    );
    let (code, out, err) = check(&error_root, &[]);
    assert_eq!((code, out.as_str()), (1, ""));
    assert!(err.contains("bad.pietto:"), "{err}");
    assert!(!err.contains(&error_root.display().to_string()), "{err}");
    let parser_error = "bad.pietto:1:13 PIE-P1000 error: Missing ':' before end of line.\n";
    assert_eq!(err, parser_error);
    let deep_root = deep_project(
        "text_parser_error_deep",
        &[("bad.pietto", b"shape Broken\n    id: Int\n")],
    );
    assert_eq!(
        check(&deep_root, &[]),
        (1, String::new(), parser_error.to_owned())
    );
}
