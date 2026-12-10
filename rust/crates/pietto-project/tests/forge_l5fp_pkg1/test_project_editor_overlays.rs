use pietto_project::_project::check::{
    _check_project_semantics_with_facts, check_project_semantics,
};

use std::sync::Arc;

use pietto_ast::ast_nodes::Ast;
use pietto_diag::errors::Diagnostic;
use pietto_project_core::_project::model::ProjectParseCheckResult;

use crate::forge::Project;

/// What `check --project` gets back: diagnostics, ok and related locations, no editor facts.
type Checked<Related> = (Vec<Arc<Diagnostic>>, bool, Related);

const MODELS: &str = "shape User:\n    id: UUID\n    email: Text | None\n    deleted_at: Timestamp | None\n\nsource users: User = postgres.table(\"public.users\")\n\nexport (\n    shape User,\n    source users,\n)\n";
const A_OK: &str = "from \"models.pietto\" import (\n    source users,\n)\n\ntable active_users:\n    from users\n    where deleted_at is None\n    select:\n        id\n        email\n";

/// tests/test_project_editor_overlays.py::test_cli_project_checks_do_not_build_editor_facts
///
/// Q2 (a) for the `forbid` of `_project_editor_facts`: `check --project` (pietto-cli-core) runs
/// `check_project_semantics`, whose result type holds no editor facts (static witness below) and
/// which passes `editor_facts = false`, the flag that alone builds them (the editor check is the
/// only `true` caller). The same pass with the flag builds facts for both modules.
#[test]
fn test_cli_project_checks_do_not_build_editor_facts() {
    let _: fn(&mut Ast, &Arc<ProjectParseCheckResult>) -> Checked<_> = check_project_semantics;
    let project = Project::new("editor", &[("models.pietto", MODELS), ("a.pietto", A_OK)]);
    let mut stages = project.parse();
    assert!(stages.parsed.ok());
    let (diagnostics, ok, _) = check_project_semantics(&mut stages.ast, &stages.parsed);
    assert!(diagnostics.is_empty() && ok);
    let (_, _, _, stopped, facts) =
        _check_project_semantics_with_facts(&mut stages.ast, &stages.parsed, false);
    assert!(stopped.is_empty() && facts.is_empty());
    let (_, _, _, _, facts) =
        _check_project_semantics_with_facts(&mut stages.ast, &stages.parsed, true);
    assert_eq!(facts.len(), 2);
}
