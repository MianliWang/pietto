//! The static half of the compiler-pipeline forbids (`_forbid_project_compiler_pipeline` of
//! `test_project_relation_namespace_semantics.py`, `test_project_semantic_input_units.py` and
//! `test_project_semantic_model.py`): no function that `cli.rs`'s project check driver reaches
//! inside `cli.rs` names the single-file analyzer, IR builder, emitters or metadata artifact.

use std::collections::BTreeSet;

/// `fn name(` .. the first line that is exactly `}` after it.
fn body<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let start = text.find(&format!("fn {name}("))?;
    let end = text[start..].find("\n}\n")?;
    Some(&text[start..start + end])
}

/// Every identifier directly followed by `(`.
fn calls(body: &str) -> Vec<String> {
    let ident = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let parts: Vec<&str> = body.split_inclusive(|c: char| !ident(c)).collect();
    (parts.iter())
        .filter_map(|part| part.strip_suffix('('))
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .collect()
}

#[test]
fn project_check_driver_never_names_a_forbidden_stage() {
    let text = include_str!("../../src/cli.rs");
    let forbidden = [
        "analyze(",
        "build_ir(",
        "emit_postgres_file(",
        "emit_mysql_file(",
        "build_semantic_metadata_artifact(",
        "semantic_metadata_artifact_to_json_dict(",
        "render_semantic_metadata_text(",
    ];
    for name in forbidden {
        assert!(
            text.contains(name),
            "cli.rs no longer names {name}: update this test"
        );
    }
    let mut seen = BTreeSet::new();
    let mut pending = vec!["_run_project_check".to_owned()];
    while let Some(name) = pending.pop() {
        let Some(body) = body(text, &name) else {
            continue; // not defined in cli.rs: a callee in another crate (project check, I/O)
        };
        if !seen.insert(name.clone()) {
            continue;
        }
        for forbidden in forbidden {
            assert!(!body.contains(forbidden), "{name} names {forbidden}");
        }
        pending.extend(calls(body));
    }
    assert!(seen.contains("_print_project_check_json") && seen.contains("_render_diagnostics"));
}
