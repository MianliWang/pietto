use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process::Command;

use pietto_ast::ast_nodes::Ast;
use pietto_cli_core::cli::main;
use pietto_project::_project::check::{
    _check_project_semantics_with_facts, EditorPass, check_project_parse_only,
};
use pietto_project::_project_explain::lineage::EditorModule;
use pietto_project::forge_counters::PROJECTED;
use pietto_project::py::StrOrPath;
use pyvalue::PyStr;

const TOML: &str = "schema_version = 2\n\n[sources]\ninclude = [\"*.pietto\"]\n";
const MODELS: &str = "shape User:
    id: UUID
    email: Text | None
    deleted_at: Timestamp | None

source users: User = postgres.table(\"public.users\")

export (
    shape User,
    source users,
)
";
const A_OK: &str = "from \"models.pietto\" import (
    source users,
)

table active_users:
    from users
    where deleted_at is None
    select:
        id
        email
";

/// tests/test_project_editor_overlays.py::test_cli_project_checks_do_not_build_editor_facts
///
/// Q2 (b): Python forbids `check._project_editor_facts` while `cli.main` runs `check --project
/// --format json`. Here pietto-project's `PROJECTED` (thread-local; `cli::main` runs on the
/// caller's thread) records each `_project_editor_facts` result: none over the same in-process
/// run, whose JSON (the bin's) has no diagnostics, while the editor's pass makes one.
#[test]
fn test_cli_project_checks_do_not_build_editor_facts() {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("forge_l5fp_pkg1_{}", std::process::id()))
        .join("harbor");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("dir");
    std::fs::write(root.join("pietto.toml"), TOML).expect("config");
    std::fs::write(root.join("models.pietto"), MODELS).expect("models");
    std::fs::write(root.join("a.pietto"), A_OK).expect("a");
    let text = root.to_str().expect("UTF-8 root");

    let argv = ["check", "--project", text, "--format", "json"];
    assert_eq!(
        main(Some(argv.iter().map(|arg| PyStr::from(*arg)).collect())),
        0
    );
    assert_eq!(PROJECTED.with_borrow(Vec::len), 0);
    let out = Command::new(env!("CARGO_BIN_EXE_pietto"))
        .args(argv)
        .output()
        .expect("pietto runs");
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).expect("JSON");
    assert_eq!(json["diagnostics"], serde_json::json!([]));

    let mut ast = Ast::new();
    let parsed = check_project_parse_only(
        &mut ast,
        &StrOrPath::Path(root.clone()),
        None,
        &BTreeSet::new(),
    );
    let modules: Vec<_> = (parsed.parsed_inputs.iter())
        .map(|input| EditorModule {
            path: input.path.clone(),
            script: input.script,
            changes: Vec::new(),
        })
        .collect();
    let (_, _, _, _, facts) = _check_project_semantics_with_facts(
        &mut ast,
        &parsed,
        Some(&mut EditorPass::of(&modules, &mut Default::default())),
        None,
    );
    assert_eq!((facts.len(), PROJECTED.with_borrow(Vec::len)), (2, 1));
    let _ = std::fs::remove_dir_all(root.parent().expect("parent"));
}
