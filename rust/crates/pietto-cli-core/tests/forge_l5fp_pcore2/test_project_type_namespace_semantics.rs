//! `tests/test_project_type_namespace_semantics.py`: the project text check stays parse-only.

use std::process::Command;

use crate::forge_l5fp_pcore2::project;

/// tests/test_project_type_namespace_semantics.py::test_project_text_check_output_remains_parse_only
#[test]
fn test_project_text_check_output_remains_parse_only() {
    let root = project(
        "type_namespace_text",
        &[(
            "good.pietto",
            "shape Row:\n    id: Int\nsource rows: Row = postgres.table(\"rows\")\n",
        )],
    );
    let out = Command::new(env!("CARGO_BIN_EXE_pietto"))
        .args(["check", "--project"])
        .arg(&root)
        .output()
        .expect("pietto runs");
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        String::from_utf8(out.stdout).expect("utf-8"),
        "Project check OK: .\nFiles checked: 1\n"
    );
    assert_eq!(String::from_utf8(out.stderr).expect("utf-8"), "");
}
