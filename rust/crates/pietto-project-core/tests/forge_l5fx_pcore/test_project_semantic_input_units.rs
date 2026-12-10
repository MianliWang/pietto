//! `tests/test_project_semantic_input_units.py`: parsed inputs in selected order.

use std::sync::Arc;

use pietto_project_core::_project::model::ProjectInput;
use pyvalue::PyStr;

use crate::forge::Project;

/// tests/test_project_semantic_input_units.py::test_project_check_retains_parsed_inputs_in_selected_order
#[test]
fn test_project_check_retains_parsed_inputs_in_selected_order() {
    let project = Project::new(
        "input_units_order",
        &[
            (
                "pietto.toml",
                "schema_version = 1\n\n[sources]\ninclude = [\"models/*.pietto\", \"*.pietto\"]\n\
                 exclude = [\"models/tmp/*.pietto\"]\n",
            ),
            ("root.pietto", "shape Root:\n    id: Int\n"),
            ("models/z.pietto", "shape Zed:\n    id: Int\n"),
            ("models/a.pietto", "shape Alpha:\n    id: Int\n"),
            ("models/tmp/skip.pietto", "not parsed\n"),
        ],
    );
    let stages = project.parse();
    let expected: Vec<_> = ["models/a.pietto", "models/z.pietto", "root.pietto"]
        .map(|path| {
            Arc::new(ProjectInput {
                path: PyStr::from(path),
                status: "parsed".to_owned(),
            })
        })
        .into();
    assert!(stages.parsed.ok());
    assert!(stages.parsed.errors.is_empty() && stages.parsed.diagnostics.is_empty());
    assert_eq!(stages.parsed.inputs, expected);
    assert_eq!(
        (stages.parsed.parsed_inputs.iter())
            .map(|parsed| parsed.path.clone())
            .collect::<Vec<_>>(),
        (expected.iter())
            .map(|item| item.path.clone())
            .collect::<Vec<_>>()
    );
    let root = project.path().display().to_string();
    for parsed in &stages.parsed.parsed_inputs {
        let path = parsed.path.as_str().expect("utf-8");
        assert!(!std::path::Path::new(path).is_absolute());
        let script = stages.ast.get(parsed.script);
        assert_eq!(script.span.path.as_deref(), Some(&parsed.path));
        let first = script.definitions.first().expect("a definition");
        let span = stages.ast.node(first.raw()).span().expect("a span");
        assert_eq!(span.path.as_deref(), Some(&parsed.path));
        assert!(!format!("{:?}", script.span).contains(&root));
    }
}
