//! `tests/test_semantic_source_connectors.py`: the completed builder's source-connector scan
//! (`project_completed_semantics`). Rows of this lane only.

use std::sync::Arc;

use pietto_project_core::_project::module_carrier::ProjectCompilationMode;
use pietto_project_core::_project::project_completed_semantics::{
    ProjectCompletedSemanticResult, build_project_completed_semantic_result,
};

use super::common::fn_body;
use super::sm;
use crate::forge;

const SHAPE: &str = "shape UserRow:\n    id: UUID\n    email: Text\n";

/// tests/test_semantic_source_connectors.py::test_completed_source_scan_rejects_missing_module_script
///
/// Type-enforced (L3 ruling of 09:18Z, class I): the Python test clears `parsed_input` in place
/// on a module the catalogs share. `ProjectLogicalModule` sits behind `Arc` with no
/// Cell/RefCell/Mutex/atomic field, so no Rust value has a catalog-shared module without its
/// script; a rebuilt module is refused first by the exact-module check. The port keeps the
/// positive half (every module of a completed project has its script) and that refusal.
#[test]
fn test_completed_source_scan_rejects_missing_module_script() {
    let mut one = sm::completed(
        "connectors_missing_script",
        &format!("{SHAPE}source users: UserRow = postgres.table(\"users\")\n"),
    );
    let semantic = one.completed.semantic_result.clone();
    assert!(
        semantic
            .modules
            .iter()
            .all(|module| module.parsed_input.is_some())
    );
    let mut module = (*semantic.modules[0]).clone();
    module.parsed_input = None;
    let mut forged = (*semantic).clone();
    forged.modules[0] = Arc::new(module);
    let forged = Arc::new(forged);
    assert_py_err!(
        forge::py_panic(
            || build_project_completed_semantic_result(&mut one.ast, &forged)
                .expect("complete project")
        ),
        ValueError,
        "exact module evidence|every module script"
    );
}

/// tests/test_semantic_source_connectors.py::test_completed_nonpositive_modes_do_not_run_source_scan
///
/// Q2 (a): the public result of each non-positive mode, and the builder's source returns on
/// `_non_concrete_reason` before it builds the roots whose source scan
/// (`type_source_connector_arguments`) the Python test forbids.
#[test]
fn test_completed_nonpositive_modes_do_not_run_source_scan() {
    for mode in [
        ProjectCompilationMode::LegacyFlat,
        ProjectCompilationMode::PackageRoot,
    ] {
        let semantic = Arc::new(forge::semantic_result(None, None, mode));
        let mut ast = pietto_ast::ast_nodes::Ast::new();
        let ProjectCompletedSemanticResult::ProjectNonConcreteCompletedSemanticResult(result) =
            build_project_completed_semantic_result(&mut ast, &semantic).expect("complete project")
        else {
            panic!("{mode:?}: not non-concrete")
        };
        assert!(result.diagnostics == semantic.diagnostics && !result.ok);
    }
    let source = include_str!("../../src/_project/project_completed_semantics.rs");
    let body = fn_body(source, "build_project_completed_semantic_result");
    let early = body.find("_non_concrete_reason(").expect("the mode gate");
    let roots = body
        .find("_ProjectCompletedSemanticRoots::new(")
        .expect("the roots");
    assert!(early < roots && body[early..roots].contains("return "));
}

/// tests/test_semantic_source_connectors.py::test_completed_checks_defining_modules_once_and_reuses_diagnostics
///
/// Q2 (a): the Python test counts the typing and connector-check calls per module script and
/// checks the completed diagnostics are those calls' objects. Public half: four modules, each with
/// its script, the three connector diagnostics in module order, the same list from the one
/// per-module scan (`_source_connector_diagnostics`, `pub`), and `with_project_single_match_requests`
/// reusing those diagnostic objects (`Arc::ptr_eq`: a second scan would allocate new ones) before
/// its PIE-S2337. Source half: the scan types and checks each script once in its module loop, and
/// the request overlay never calls it.
#[test]
fn test_completed_checks_defining_modules_once_and_reuses_diagnostics() {
    use pietto_project_core::_project::project_completed_semantics::{
        _source_connector_diagnostics, with_project_single_match_requests,
    };
    let a = format!("{SHAPE}source users: UserRow = mysql.table(\"\")\nexport source users\n");
    let c = format!(
        "from \"a.pietto\" import source users as Again\n{SHAPE}source users: UserRow = postgres.table(missing)\nsource second: UserRow = mysql.table(\"\")\n"
    );
    let main = format!(
        "from \"b.pietto\" import source Public as Imported\n{}",
        sm::source(Some("True"), "inner")
    );
    let mut ast = pietto_ast::ast_nodes::Ast::new();
    let (_project, completed) = sm::completed_in(
        &mut ast,
        "connectors_once",
        &main,
        &[
            ("a.pietto", &a),
            (
                "b.pietto",
                "from \"a.pietto\" import source users as Public\nexport source Public\n",
            ),
            ("c.pietto", &c),
        ],
    );
    let modules = &completed.semantic_result.modules;
    assert_eq!(modules.len(), 4);
    assert!(modules.iter().all(|module| module.parsed_input.is_some()));
    let found: Vec<(&str, Option<&str>)> = (completed.diagnostics.iter())
        .map(|d| {
            (
                d.code.as_str(),
                d.location.path.as_ref().and_then(|p| p.as_str()),
            )
        })
        .collect();
    assert_eq!(
        found,
        [
            ("PIE-S2306", Some("a.pietto")),
            ("PIE-S2102", Some("c.pietto")),
            ("PIE-S2306", Some("c.pietto")),
        ]
    );
    let rescanned = _source_connector_diagnostics(
        &mut ast,
        &pietto_semantic::_builtin_shadows::ShadowScope::current(),
        &completed.semantic_result,
    );
    assert_eq!(rescanned.len(), completed.diagnostics.len());
    for (again, emitted) in rescanned.iter().zip(&completed.diagnostics) {
        assert_eq!(**again, **emitted);
        assert!(!Arc::ptr_eq(again, emitted));
    }
    let request = sm::request(&completed, 0);
    for requests in [vec![], vec![request.clone()], vec![request.clone()]] {
        let wrapped = with_project_single_match_requests(&ast, &completed, &requests);
        assert!(Arc::ptr_eq(&wrapped.roots, &completed.roots) && !wrapped.ok);
        for (reused, emitted) in wrapped.diagnostics[..3].iter().zip(&completed.diagnostics) {
            assert!(Arc::ptr_eq(reused, emitted));
        }
        if !requests.is_empty() {
            assert_eq!(
                wrapped.diagnostics.last().expect("a warning").code,
                "PIE-S2337"
            );
        }
    }
    let source = include_str!("../../src/_project/project_completed_semantics.rs");
    let scan = fn_body(source, "_source_connector_diagnostics");
    let looped = &scan[scan.find("for module in modules").expect("the module loop")..];
    for call in [
        "type_source_connector_arguments(",
        "check_source_connectors(",
    ] {
        assert_eq!(scan.matches(call).count(), 1, "{call}");
        assert!(looped.contains(call), "{call}");
    }
    let overlay = fn_body(source, "with_project_single_match_requests");
    assert!(!overlay.contains("_source_connector_diagnostics("));
}
