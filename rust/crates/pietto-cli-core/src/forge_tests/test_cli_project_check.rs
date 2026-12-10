//! `tests/test_cli_project_check.py` (base `c32efdd`), lane l5fp-front2.
//!
//! `_forbid_project_output_pipelines`: no single-file stage (`parse`, `semantic`, `ir`, `sql`,
//! `metadata`) is reached; `_forbid_project_semantic_builder`: `project-semantic` is not reached.

use std::path::{Path, PathBuf};

use super::{SEMANTIC, SQL, Value, json, project_root, run, s, scratch, write};

/// No single-file stage ran, and the project semantics were built only when `built`.
fn assert_project_pipeline(result: &super::Run, built: bool) {
    assert!(result.stages.is_empty(), "{result:?}");
    assert_eq!(result.project_semantic, built, "{result:?}");
}

const PROJECT_JSON_KEYS: [&str; 9] = [
    "schema_version",
    "command",
    "mode",
    "ok",
    "project",
    "inputs",
    "diagnostics",
    "cli_errors",
    "result",
];

const VALID_RELATION_SOURCE: &str = "shape User:\n    id: Int\n    email: Text\n\
     source users: User = postgres.table(\"users\")\n\
     table active_users:\n    from users\n    select:\n        id\n";

/// `_project_root(path, config_text=config_text)`.
fn root_with_config(path: &Path, config_text: &str) -> PathBuf {
    write(path, "pietto.toml", config_text);
    path.to_path_buf()
}

/// `_project_root_with_source(path)`.
fn root_with_source(path: &Path) -> PathBuf {
    let root = root_with_config(
        path,
        "schema_version = 1\n\n[sources]\ninclude = [\"models/*.pietto\"]\n",
    );
    write(&root, "models/user.pietto", "shape User:\n    id: Int\n");
    root
}

/// `_root_with_config_directory(path)`.
fn root_with_config_directory(path: &Path) -> PathBuf {
    std::fs::create_dir_all(path.join("pietto.toml")).expect("a config directory");
    path.to_path_buf()
}

/// `make_root(tmp_path)` of one parametrized case.
type MakeRoot = fn(&Path) -> PathBuf;

/// The four roots of the root-and-config error cases: (`tmp_path`, root, kind, path, project).
fn broken_roots() -> Vec<(PathBuf, PathBuf, &'static str, Value, Value)> {
    let no_project = json!({"root": null, "config_path": null});
    let project = json!({"root": ".", "config_path": "pietto.toml"});
    let cases: [(MakeRoot, &str, Value, Value); 4] = [
        (
            |path| path.join("missing"),
            "project_root",
            json!(null),
            no_project.clone(),
        ),
        (
            |path| write(path, "file-root", ""),
            "project_root",
            json!(null),
            no_project,
        ),
        (
            Path::to_path_buf,
            "config_read",
            json!("pietto.toml"),
            project.clone(),
        ),
        (
            root_with_config_directory,
            "config_read",
            json!("pietto.toml"),
            project,
        ),
    ];
    (cases.into_iter())
        .map(|(make_root, kind, path, project)| {
            let tmp_path = scratch();
            let root = make_root(&tmp_path);
            (tmp_path, root, kind, path, project)
        })
        .collect()
}

/// `_read_json_document(capsys)` with the keys in document order.
fn project_document(result: &super::Run) -> Value {
    let document = result.json();
    assert_eq!(result.keys(), PROJECT_JSON_KEYS);
    document
}

fn input(path: &str, status: &str) -> Value {
    json!({"path": path, "kind": "source", "status": status})
}

fn check_counts(total: i64, ok: i64, errors: i64) -> Value {
    json!({"check": {"files_total": total, "files_ok": ok, "files_with_errors": errors}})
}

/// `_valid_project(path)`.
fn valid_project(dir: &Path) -> PathBuf {
    let root = project_root(dir, &["models/*.pietto"]);
    write(&root, "models/a_shape.pietto", "shape Row:\n    id: Int\n");
    write(
        &root,
        "models/b_source.pietto",
        "source rows: Row = postgres.table(\"rows\")\n",
    );
    write(
        &root,
        "models/c_table.pietto",
        "table projected:\n    from rows\n    select:\n        id\n",
    );
    root
}

/// `_cycle_project(path, source_name=name)`.
fn cycle_project(dir: &Path, name: &str) -> PathBuf {
    let root = project_root(dir, &["*.pietto"]);
    write(
        &root,
        name,
        "table first:\n    from second\n    select:\n        id\n\
         table second:\n    from first\n    select:\n        id\n",
    );
    root
}

/// tests/test_cli_project_check.py::test_project_check_valid_root_config_is_text_only_and_pipeline_free
#[test]
fn test_project_check_valid_root_config_is_text_only_and_pipeline_free() {
    let root = root_with_source(&scratch());
    let result = run(&["check", "--project", s(&root)]);
    assert_eq!(result.code, 0, "{result:?}");
    assert_eq!(result.out, "Project check OK: .\nFiles checked: 1\n");
    assert_eq!(result.err, "");
    assert!(!result.out.contains(s(&root)));
    assert_project_pipeline(&result, true);
}

/// tests/test_cli_project_check.py::test_project_check_root_and_config_errors_are_project_relative
#[test]
fn test_project_check_root_and_config_errors_are_project_relative() {
    for (tmp_path, root, kind, _, _) in broken_roots() {
        let result = run(&["check", "--project", s(&root)]);
        assert_eq!(result.code, 2, "{result:?}");
        assert_eq!(result.out, "");
        assert!(
            (result.err).contains(&format!("project error: {kind}:")),
            "{result:?}"
        );
        assert!(!result.err.contains(s(&tmp_path)), "{result:?}");
        if kind == "config_read" {
            assert!(result.err.contains("(path: pietto.toml)"), "{result:?}");
        }
        assert_project_pipeline(&result, false);
    }
}

/// tests/test_cli_project_check.py::test_project_check_json_success_emits_json_v2_stdout_only
#[test]
fn test_project_check_json_success_emits_json_v2_stdout_only() {
    for format_args in [&["--format", "json"][..], &["--format=json"]] {
        let root = root_with_source(&scratch());
        let mut arguments = vec!["check", "--project", s(&root)];
        arguments.extend(format_args);
        let result = run(&arguments);
        assert_eq!(result.code, 0, "{result:?}");
        let document = project_document(&result);
        assert_eq!(
            document,
            json!({
                "schema_version": 2,
                "command": "check",
                "mode": "project",
                "ok": true,
                "project": {"root": ".", "config_path": "pietto.toml"},
                "inputs": [input("models/user.pietto", "parsed")],
                "diagnostics": [],
                "cli_errors": [],
                "result": check_counts(1, 1, 0),
            })
        );
        assert!(!result.out.contains(s(&root)));
        assert_project_pipeline(&result, true);
    }
}

/// tests/test_cli_project_check.py::test_project_check_json_root_and_config_errors_are_json_v2
#[test]
fn test_project_check_json_root_and_config_errors_are_json_v2() {
    for (tmp_path, root, kind, path, project) in broken_roots() {
        let result = run(&["check", "--project", s(&root), "--format", "json"]);
        assert_eq!(result.code, 2, "{result:?}");
        let document = result.json();
        assert_eq!(document["schema_version"], 2);
        assert_eq!(document["command"], "check");
        assert_eq!(document["mode"], "project");
        assert_eq!(document["ok"], false);
        assert_eq!(document["project"], project);
        assert_eq!(document["inputs"], json!([]));
        assert_eq!(document["diagnostics"], json!([]));
        assert_eq!(document["result"], check_counts(0, 0, 0));
        let cli_errors = document["cli_errors"].as_array().expect("cli_errors");
        assert_eq!(cli_errors.len(), 1);
        assert_eq!(cli_errors[0]["kind"], kind);
        assert!(!cli_errors[0]["message"].as_str().expect("text").is_empty());
        assert_eq!(cli_errors[0]["path"], path);
        assert!(!result.out.contains(s(&tmp_path)), "{result:?}");
        assert_project_pipeline(&result, false);
    }
}

/// tests/test_cli_project_check.py::test_project_check_json_parser_diagnostics_do_not_enter_semantics
#[test]
fn test_project_check_json_parser_diagnostics_do_not_enter_semantics() {
    let root = project_root(&scratch(), &["*.pietto", "models/*.pietto"]);
    write(&root, "bad.pietto", "shape Broken\n    id: Int\n");
    write(&root, "models/good.pietto", "shape Good:\n    id: Int\n");
    let result = run(&["check", "--project", s(&root), "--format", "json"]);
    assert_eq!(result.code, 1, "{result:?}");
    let document = result.json();
    assert_eq!(document["ok"], false);
    assert_eq!(
        document["inputs"],
        json!([
            input("bad.pietto", "error"),
            input("models/good.pietto", "parsed")
        ])
    );
    assert_eq!(document["cli_errors"], json!([]));
    assert_eq!(document["result"], check_counts(2, 1, 1));
    let diagnostics = &document["diagnostics"];
    assert_eq!(diagnostics[0]["code"], "PIE-P1000");
    assert_eq!(diagnostics[0]["related_locations"], json!([]));
    assert_eq!(diagnostics[0]["location"]["path"], "bad.pietto");
    assert!(!result.out.contains(s(&root)));
    assert_project_pipeline(&result, false);
}

/// tests/test_cli_project_check.py::test_project_check_json_source_read_and_config_errors_stay_cli_errors
#[test]
fn test_project_check_json_source_read_and_config_errors_stay_cli_errors() {
    let dir = scratch();
    let root = project_root(&dir.join("read-error"), &["*.pietto"]);
    std::fs::write(root.join("bad.pietto"), b"\xff").expect("a source");
    write(&root, "good.pietto", "shape Good:\n    id: Int\n");
    let result = run(&["check", "--project", s(&root), "--format", "json"]);
    assert_eq!(result.code, 2, "{result:?}");
    let document = result.json();
    assert_eq!(
        document["inputs"],
        json!([input("bad.pietto", "error"), input("good.pietto", "parsed")])
    );
    assert_eq!(document["diagnostics"], json!([]));
    assert_eq!(
        document["cli_errors"],
        json!([{"kind": "source_read", "message": "Project source file must be valid UTF-8.", "path": "bad.pietto"}])
    );
    assert_eq!(document["result"], check_counts(2, 1, 1));
    assert_project_pipeline(&result, false);

    let schema_root = root_with_config(
        &dir.join("schema-error"),
        "schema_version = 1\n\n[sources]\ninclude = []\n",
    );
    let result = run(&["check", "--project", s(&schema_root), "--format", "json"]);
    assert_eq!(result.code, 2, "{result:?}");
    let document = result.json();
    assert_eq!(
        document["project"],
        json!({"root": ".", "config_path": "pietto.toml"})
    );
    assert_eq!(document["inputs"], json!([]));
    assert_eq!(document["diagnostics"], json!([]));
    assert_eq!(document["result"], check_counts(0, 0, 0));
    let cli_errors = document["cli_errors"].as_array().expect("cli_errors");
    assert_eq!(cli_errors.len(), 1);
    assert_eq!(cli_errors[0]["kind"], "config_schema");
    assert_eq!(cli_errors[0]["path"], "pietto.toml");
    assert!(!result.out.contains(s(&dir)), "{result:?}");
    assert_project_pipeline(&result, false);
}

/// tests/test_cli_project_check.py::test_project_text_check_fails_on_private_semantic_diagnostics
#[test]
fn test_project_text_check_fails_on_private_semantic_diagnostics() {
    for (name, text, code, message) in [
        (
            "duplicate_b.pietto",
            "shape Row:\n    id: Int\nshape Row:\n    id: Int\n",
            "PIE-S2001",
            "Duplicate symbol name in type namespace: Row",
        ),
        (
            "unknown_type.pietto",
            "shape Broken:\n    id: MissingType\n",
            "PIE-S2002",
            "Unknown type: MissingType",
        ),
        (
            "bad_shape.pietto",
            "enum Status:\n    active\nsource rows: Status = postgres.table(\"rows\")\n",
            "PIE-S2303",
            "Source shape must refer to a shape: Status",
        ),
        (
            "missing_relation.pietto",
            "table projected:\n    from missing_relation\n    select:\n        id\n",
            "PIE-S2301",
            "Unknown relation: missing_relation",
        ),
    ] {
        let root = project_root(&scratch(), &["*.pietto"]);
        write(&root, name, text);
        let result = run(&["check", "--project", s(&root)]);
        assert_eq!(result.code, 1, "{result:?}");
        assert_eq!(result.out, "");
        assert!(result.err.contains(code), "{result:?}");
        assert!(result.err.contains(message), "{result:?}");
        assert!(result.err.contains(&format!("{name}:")), "{result:?}");
        assert!(!result.err.contains(s(&root)), "{result:?}");
        assert_project_pipeline(&result, true);
    }
}

/// tests/test_cli_project_check.py::test_project_relation_check_does_not_enter_output_pipelines
#[test]
fn test_project_relation_check_does_not_enter_output_pipelines() {
    let root = project_root(&scratch(), &["*.pietto"]);
    write(&root, "good.pietto", VALID_RELATION_SOURCE);
    let result = run(&["check", "--project", s(&root)]);
    assert_eq!(result.code, 0, "{result:?}");
    assert_eq!(result.out, "Project check OK: .\nFiles checked: 1\n");
    assert_eq!(result.err, "");
    assert_project_pipeline(&result, true);
}

/// tests/test_cli_project_check.py::test_project_json_semantic_errors_keep_shape_and_count_the_file
#[test]
fn test_project_json_semantic_errors_keep_shape_and_count_the_file() {
    let root = project_root(&scratch(), &["*.pietto"]);
    write(
        &root,
        "missing_relation.pietto",
        "table projected:\n    from missing_relation\n    select:\n        id\n",
    );
    let result = run(&["check", "--project", s(&root), "--format", "json"]);
    assert_eq!(result.code, 1, "{result:?}");
    let document = project_document(&result);
    assert_eq!(document["schema_version"], 2);
    assert_eq!(document["command"], "check");
    assert_eq!(document["mode"], "project");
    assert_eq!(document["ok"], false);
    assert_eq!(
        document["inputs"],
        json!([input("missing_relation.pietto", "parsed")])
    );
    assert_eq!(document["cli_errors"], json!([]));
    assert_eq!(document["result"], check_counts(1, 0, 1));
    let diagnostics = document["diagnostics"].as_array().expect("diagnostics");
    let pairs: Vec<_> = (diagnostics.iter())
        .map(|item| (item["code"].clone(), item["message"].clone()))
        .collect();
    assert_eq!(
        pairs,
        [(
            json!("PIE-S2301"),
            json!("Unknown relation: missing_relation")
        )]
    );
    assert_eq!(diagnostics[0]["severity"], "error");
    assert_eq!(diagnostics[0]["related_locations"], json!([]));
    assert_eq!(
        diagnostics[0]["location"]["path"],
        "missing_relation.pietto"
    );
    assert!(!result.out.contains(s(&root)));
    for private_fact in [
        "ProjectSymbol",
        "catalog",
        "type_resolutions",
        "source_shape_resolutions",
        "relation_resolutions",
    ] {
        assert!(!result.out.contains(private_fact), "{result:?}");
    }
    assert_project_pipeline(&result, true);
}

/// tests/test_cli_project_check.py::test_parser_errors_short_circuit_project_semantic_building
#[test]
fn test_parser_errors_short_circuit_project_semantic_building() {
    for json_mode in [false, true] {
        let root = project_root(&scratch(), &["*.pietto"]);
        write(&root, "bad.pietto", "shape Broken\n    id: Int\n");
        let mut arguments = vec!["check", "--project", s(&root)];
        if json_mode {
            arguments.extend(["--format", "json"]);
        }
        let result = run(&arguments);
        assert_eq!(result.code, 1, "{result:?}");
        if json_mode {
            let document = project_document(&result);
            assert_eq!(document["inputs"], json!([input("bad.pietto", "error")]));
            assert_eq!(document["cli_errors"], json!([]));
            assert_eq!(result.codes(), ["PIE-P1000"]);
        } else {
            assert_eq!(result.out, "");
            assert!(result.err.contains("bad.pietto:"), "{result:?}");
            assert!(result.err.contains("PIE-P1000"), "{result:?}");
        }
        assert_project_pipeline(&result, false);
    }
}

/// tests/test_cli_project_check.py::test_source_read_errors_short_circuit_project_semantic_building
#[test]
fn test_source_read_errors_short_circuit_project_semantic_building() {
    for json_mode in [false, true] {
        let root = project_root(&scratch(), &["*.pietto"]);
        std::fs::write(root.join("bad.pietto"), b"\xff").expect("a source");
        let mut arguments = vec!["check", "--project", s(&root)];
        if json_mode {
            arguments.extend(["--format", "json"]);
        }
        let result = run(&arguments);
        assert_eq!(result.code, 2, "{result:?}");
        if json_mode {
            let document = project_document(&result);
            assert_eq!(document["diagnostics"], json!([]));
            assert_eq!(document["inputs"], json!([input("bad.pietto", "error")]));
            assert_eq!(
                document["cli_errors"],
                json!([{"kind": "source_read", "message": "Project source file must be valid UTF-8.", "path": "bad.pietto"}])
            );
        } else {
            assert_eq!(result.out, "");
            assert!(
                (result.err).contains("Project source file must be valid UTF-8."),
                "{result:?}"
            );
        }
        assert_project_pipeline(&result, false);
    }
}

/// tests/test_cli_project_check.py::test_config_errors_short_circuit_json_project_semantic_building
#[test]
fn test_config_errors_short_circuit_json_project_semantic_building() {
    let root = root_with_config(
        &scratch().join("project"),
        "schema_version = 1\n\n[sources]\ninclude = []\n",
    );
    let result = run(&["check", "--project", s(&root), "--format", "json"]);
    assert_eq!(result.code, 2, "{result:?}");
    let document = project_document(&result);
    assert_eq!(document["inputs"], json!([]));
    assert_eq!(document["diagnostics"], json!([]));
    let cli_errors = document["cli_errors"].as_array().expect("cli_errors");
    assert_eq!(cli_errors.len(), 1);
    assert_eq!(cli_errors[0]["kind"], "config_schema");
    assert_eq!(cli_errors[0]["path"], "pietto.toml");
    assert_project_pipeline(&result, false);
}

/// tests/test_cli_project_check.py::test_valid_project_text_and_json_success_remain_compatible
#[test]
fn test_valid_project_text_and_json_success_remain_compatible() {
    let text_root = valid_project(&scratch().join("text-project"));
    let result = run(&["check", "--project", s(&text_root)]);
    assert_eq!(result.code, 0, "{result:?}");
    assert_eq!(result.out, "Project check OK: .\nFiles checked: 3\n");
    assert_eq!(result.err, "");
    assert_project_pipeline(&result, true);

    let json_root = valid_project(&scratch().join("json-project"));
    let result = run(&["check", "--project", s(&json_root), "--format", "json"]);
    assert_eq!(result.code, 0, "{result:?}");
    let document = project_document(&result);
    assert_eq!(document["ok"], true);
    assert_eq!(document["diagnostics"], json!([]));
    assert_eq!(document["cli_errors"], json!([]));
    assert_eq!(
        document["inputs"],
        json!([
            input("models/a_shape.pietto", "parsed"),
            input("models/b_source.pietto", "parsed"),
            input("models/c_table.pietto", "parsed"),
        ])
    );
    assert_eq!(document["result"], check_counts(3, 3, 0));
    assert_project_pipeline(&result, true);
}

/// tests/test_cli_project_check.py::test_single_file_surfaces_do_not_use_project_semantic_builder
#[test]
fn test_single_file_surfaces_do_not_use_project_semantic_builder() {
    let dir = scratch();
    let check_source = write(&dir, "shape_only.pietto", "shape Row:\n    id: Int\n");
    let relation_source = write(&dir, "relation.pietto", VALID_RELATION_SOURCE);

    let result = run(&["check", s(&check_source)]);
    assert_eq!(result.code, 0, "{result:?}");
    assert_eq!(result.out, format!("OK: {}\n", s(&check_source)));
    assert_eq!(result.err, "");
    assert_eq!(result.stages, SEMANTIC);
    assert!(!result.project_semantic, "{result:?}");

    let result = run(&["check", s(&check_source), "--format", "json"]);
    assert_eq!(result.code, 0, "{result:?}");
    let check_document = result.json();
    assert_eq!(check_document["schema_version"], 1);
    assert_eq!(check_document["command"], "check");
    assert!(check_document.get("mode").is_none());
    assert_eq!(result.stages, SEMANTIC);
    assert!(!result.project_semantic, "{result:?}");

    let result = run(&["emit-sql", s(&relation_source), "--dialect", "postgres"]);
    assert_eq!(result.code, 0, "{result:?}");
    assert!(result.out.contains("SELECT"), "{result:?}");
    assert!(!result.out.contains("PIE-S2302"), "{result:?}");
    assert_eq!(result.err, "");
    assert_eq!(result.stages, SQL);
    assert!(!result.project_semantic, "{result:?}");

    let result = run(&["explain", s(&relation_source), "--format", "json"]);
    assert_eq!(result.code, 0, "{result:?}");
    let explain_document = result.json();
    assert_eq!(
        explain_document["artifact"],
        "Semantic Metadata Artifact v1"
    );
    assert_eq!(explain_document["schema_version"], 1);
    assert_eq!(explain_document["command"], "explain");
    assert!(explain_document.get("mode").is_none());
    assert!(!result.project_semantic, "{result:?}");
}

/// tests/test_cli_project_check.py::test_project_cycle_check_does_not_enter_single_file_output_pipelines
#[test]
fn test_project_cycle_check_does_not_enter_single_file_output_pipelines() {
    for json_mode in [false, true] {
        let root = cycle_project(&scratch(), "cycle_project.pietto");
        let mut arguments = vec!["check", "--project", s(&root)];
        if json_mode {
            arguments.extend(["--format", "json"]);
        }
        let result = run(&arguments);
        assert_eq!(result.code, 1, "{result:?}");
        assert_project_pipeline(&result, true);
        if json_mode {
            let document = result.json();
            let diagnostics = document["diagnostics"].as_array().expect("diagnostics");
            let pairs: Vec<_> = (diagnostics.iter())
                .map(|item| (item["code"].clone(), item["message"].clone()))
                .collect();
            assert_eq!(
                pairs,
                [(
                    json!("PIE-S2302"),
                    json!("Relation cycle detected: first -> second -> first")
                )]
            );
            continue;
        }
        assert_eq!(result.out, "");
        assert!(
            (result.err).contains("cycle_project.pietto:6:5 PIE-S2302 error"),
            "{result:?}"
        );
        assert!(
            (result.err).contains("Relation cycle detected: first -> second -> first"),
            "{result:?}"
        );
    }
}
