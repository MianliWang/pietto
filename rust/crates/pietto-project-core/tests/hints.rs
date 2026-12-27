//! Differential test of `module_graph.import_hints` against `tools/pcore2/dump_hints.py`
//! (one JSON line per oracle call). The committed fixture is that whole dump (`tmp/pcore2-hints.jsonl`).

use std::path::PathBuf;
use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, FunctionDef, Id, Script};
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};
use pietto_project_base::_project::path_trust::{
    ProjectFilesystemState, ProjectPhysicalIdentity, ProjectPinnedRoot,
};
use pietto_project_core::_project::model::{ProjectInput, ProjectParsedInput};
use pietto_project_core::_project::module_bindings::_build_project_module_binding_environment_set;
use pietto_project_core::_project::module_carrier::{
    _build_project_logical_modules, ProjectCompilationMode, ProjectModuleIdentity,
};
use pietto_project_core::_project::module_catalog::_build_project_module_catalog_set;
use pietto_project_core::_project::module_exports::{
    _build_project_module_export_surface_set, ProjectModuleExportSurfaceSet,
};
use pietto_project_core::_project::module_graph::import_hints;
use pietto_project_core::_project::selected_input_index::{
    ProjectSelectedInputEntry, ProjectSelectedInputIndex,
};
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};

fn field<'v>(value: &'v Value, name: &str) -> &'v Value {
    let Value::Object(pairs) = value else {
        panic!("an object")
    };
    pairs
        .iter()
        .find(|(key, _)| matches!(key, Key::Str(s) if s.as_str() == Some(name)))
        .map(|(_, v)| v)
        .unwrap_or_else(|| panic!("no field {name}"))
}
fn text(value: &Value) -> String {
    let Value::Str(s) = value else {
        panic!("a str")
    };
    s.as_str().expect("utf-8").to_owned()
}
fn count(value: &Value) -> Option<usize> {
    match value {
        Value::Null => None,
        Value::Int(i) => Some(i.decimal_unlimited().parse().expect("a count")),
        _ => panic!("a count"),
    }
}

fn strings(value: &Value) -> Vec<String> {
    let Value::Array(items) = value else {
        panic!("a list")
    };
    items.iter().map(text).collect()
}
fn int(value: &Value) -> Option<i64> {
    count(value).map(|n| n as i64)
}

/// Every export surface of the modules, built as `check.py`'s `exports()` builds them.
fn exports(
    ast: &mut Ast,
    parsed: &[Arc<ProjectParsedInput>],
) -> Result<Arc<ProjectModuleExportSurfaceSet>, String> {
    let inputs: Vec<Arc<ProjectInput>> = parsed
        .iter()
        .map(|p| {
            Arc::new(ProjectInput {
                path: p.path.clone(),
                status: "parsed".to_owned(),
            })
        })
        .collect();
    let modules =
        _build_project_logical_modules(ProjectCompilationMode::ExplicitModules, &inputs, parsed)
            .map_err(|e| e.to_string())?;
    let identity = |raw: u64| ProjectPhysicalIdentity {
        device: 0,
        inode: raw.into(),
    };
    let state = |raw: u64| {
        Arc::new(ProjectFilesystemState {
            physical_identity: identity(raw),
            file_type: 0,
            size: 0,
            mtime_ns: 0,
            ctime_ns: 0,
        })
    };
    let entries = modules
        .iter()
        .map(|m| {
            Arc::new(ProjectSelectedInputEntry {
                identity: Arc::new(ProjectModuleIdentity::new(&m.path).expect("a module path")),
                position: m.position,
                project_input: m.project_input.clone(),
                canonical_path: PathBuf::from("/root").join(m.path.as_str().unwrap()),
                logical_leaf_state: state(m.position as u64),
                final_target_state: state(m.position as u64),
                final_leaf_is_symlink: false,
                symlink_target: None,
            })
        })
        .collect();
    let root = Arc::new(ProjectPinnedRoot {
        display_path: "root".to_owned(),
        invocation_path: PathBuf::from("/root"),
        canonical_path: PathBuf::from("/root"),
        physical_identity: identity(u64::MAX),
    });
    let index = ProjectSelectedInputIndex::new(root, entries).map_err(|e| e.to_string())?;
    let catalogs = _build_project_module_catalog_set(ast, &modules).map_err(|e| e.to_string())?;
    let bindings =
        _build_project_module_binding_environment_set(ast, &index, &modules, &catalogs, None)
            .map_err(|e| e.to_string())?;
    _build_project_module_export_surface_set(ast, &catalogs, &bindings.imported_export_candidates)
        .map_err(|e| e.to_string())
}

fn run_case(case: &Value) -> Result<Vec<String>, String> {
    let (mut ast, root) =
        pietto_ast::codec::decode_document(&text(field(case, "doc"))).map_err(|e| e.to_string())?;
    let root: Id<Script> = ast.cast(root.expect("a root")).expect("a Script");
    let wrapper = ast.get(root).clone();
    let (mut defs, mut statements, mut templates) = (0, 0, 0);
    let mut parsed = Vec::new();
    let Value::Array(modules) = field(case, "modules") else {
        panic!("modules")
    };
    for module in modules {
        let n = count(field(module, "defs")).expect("defs");
        let c = count(field(module, "callables")).expect("callables");
        let s = count(field(module, "statements")).expect("statements");
        let t = count(field(module, "templates")).expect("templates");
        let definitions = wrapper.definitions[defs..defs + n].to_vec();
        let scalar_callables: Vec<Id<FunctionDef>> = wrapper.definitions[defs + n..defs + n + c]
            .iter()
            .map(|d| ast.cast(d.raw()).expect("a FunctionDef"))
            .collect();
        defs += n + c;
        let script = ast.push(Script {
            span: wrapper.span.clone(),
            definitions,
            relationships: Vec::new(),
            module_statements: wrapper.module_statements[statements..statements + s].to_vec(),
            relationship_templates: wrapper.relationship_templates[templates..templates + t]
                .to_vec(),
            constants: Vec::new(),
            models: Vec::new(),
        });
        statements += s;
        templates += t;
        let def_bodies = (scalar_callables.iter())
            .map(|id| (*id, ast.get(*id).body))
            .collect();
        parsed.push(Arc::new(ProjectParsedInput {
            path: text(field(module, "path")).into(),
            script,
            written: script,
            scalar_callables,
            exported_defs: strings(field(module, "exported_defs")),
            exported_relationships: strings(field(module, "exported_relationships")),
            constants: Vec::new(),
            models: Vec::new(),
            imported_relationships: Vec::new(),
            imported_models: Vec::new(),
            model_reads: Default::default(),
            imported_nodes: Default::default(),
            def_calls: Default::default(),
            def_bodies,
            rule_texts: Default::default(),
            existence_generators: Vec::new(),
            existence_values: Vec::new(),
            authored_script: None,
            callable_view: matches!(field(module, "callable_view"), Value::Bool(true)),
        }));
    }
    let Value::Array(items) = field(case, "diagnostics") else {
        panic!("diagnostics")
    };
    let diagnostics: Vec<Arc<Diagnostic>> = items
        .iter()
        .map(|item| {
            let Value::Array(f) = item else {
                panic!("a diagnostic")
            };
            let opt_text = |v: &Value| match v {
                Value::Null => None,
                v => Some(text(v)),
            };
            Arc::new(Diagnostic::new(
                text(&f[0]),
                *Severity::ALL
                    .iter()
                    .find(|s| s.value() == text(&f[8]))
                    .expect("a severity"),
                text(&f[1]),
                Arc::new(SourceLocation::new(
                    opt_text(&f[2]).map(Into::into),
                    int(&f[3]).expect("line"),
                    int(&f[4]).expect("column"),
                    int(&f[5]),
                    int(&f[6]),
                )),
                opt_text(&f[7]).map(Into::into),
            ))
        })
        .collect();
    let built = exports(&mut ast, &parsed);
    let asked = std::cell::Cell::new(false);
    let surfaces = || {
        asked.set(true);
        built.clone().expect("the export surfaces build")
    };
    let hinted = import_hints(&ast, &diagnostics, &parsed, &surfaces, None);
    let mut lines: Vec<String> = hinted.iter().map(|d| d.repr()).collect();
    if hinted
        .iter()
        .zip(&diagnostics)
        .all(|(new, old)| Arc::ptr_eq(new, old))
    {
        lines.push("same".to_owned());
    }
    if asked.get() {
        lines.push("exports".to_owned());
    }
    Ok(lines)
}

fn check_file(path: &std::path::Path) {
    let data = std::fs::read_to_string(path).expect("a dump");
    let (mut cases, mut equal) = (0, 0);
    let mut first = Vec::new();
    for line in data.lines() {
        let case =
            pyvalue::json_read::loads(&PyStr::from(line), &mut Default::default()).expect("json");
        let Value::Array(expected) = field(&case, "expected") else {
            panic!("expected")
        };
        let expected: Vec<String> = expected.iter().map(text).collect();
        let got = run_case(&case);
        cases += 1;
        if got.as_ref().is_ok_and(|got| *got == expected) {
            equal += 1;
        } else if first.len() < 3 {
            let got = got.map(|g| {
                let at = g
                    .iter()
                    .zip(&expected)
                    .position(|(a, b)| a != b)
                    .unwrap_or(g.len().min(expected.len()));
                format!(
                    "first difference at line {at}: got {:?} want {:?}",
                    g.get(at),
                    expected.get(at)
                )
            });
            first.push(format!("{}: {got:?}", text(field(&case, "id"))));
        }
    }
    eprintln!("{}: {equal}/{cases} byte-equal", path.display());
    assert!(first.is_empty(), "{equal}/{cases} equal; {first:#?}");
}

#[test]
fn committed_fixture() {
    check_file(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/hints.jsonl"));
}
