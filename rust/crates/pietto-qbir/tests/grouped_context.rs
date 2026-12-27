//! `ProjectIRGroupedEvaluationContext` called through `dyn` on a built query-block aggregate
//! context answers as the inherent methods (py `project_query_block_ir.py:491-501` override the
//! base's raising bodies). `tests/fixtures/grouped_context.jsonl` is one
//! `tools/results/dump_contract_export.py` case (venv-191f0eed,
//! `project/O_result_distinct/hidden_group/postgres#0`, one module, `group by: id`).

use std::path::PathBuf;
use std::sync::Arc;

use pietto_ast::ast_nodes::{Id, Script};
use pietto_project_base::_project::path_trust::{
    ProjectFilesystemState, ProjectPhysicalIdentity, ProjectPinnedRoot,
};
use pietto_project_core::_project::model::{
    ProjectConfigPath, ProjectInput, ProjectParseCheckResult, ProjectParsedInput, ProjectRoot,
    build_empty_project_semantic_result,
};
use pietto_project_core::_project::module_carrier::{
    _build_project_logical_modules, ProjectCompilationMode, ProjectModuleIdentity,
};
use pietto_project_core::_project::project_completed_semantics::{
    ProjectCompletedSemanticResult, build_project_completed_semantic_result,
};
use pietto_project_core::_project::project_ir_evaluation_context::ProjectIRGroupedEvaluationContext;
use pietto_project_core::_project::selected_input_index::{
    ProjectSelectedInputEntry, ProjectSelectedInputIndex,
};
use pietto_project_core::_project::trusted_source::{ProjectOverlaySource, ProjectSource};
use pietto_qbir::_project::project_query_block_ir::{
    ProjectIRQueryBlockEntry, build_project_query_block_ir,
};
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};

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

fn first(value: &Value) -> &Value {
    let Value::Array(items) = value else {
        panic!("a list")
    };
    let [item] = items.as_slice() else {
        panic!("one module")
    };
    item
}

/// The oracle's one-module parse result (the root script is the module's script).
fn parse_result(case: &Value) -> (pietto_ast::ast_nodes::Ast, Arc<ProjectParseCheckResult>) {
    let (ast, root) =
        pietto_ast::codec::decode_document(&text(field(case, "doc"))).expect("the AST document");
    let script: Id<Script> = ast.cast(root.expect("a root")).expect("a Script");
    let module = first(field(case, "modules"));
    let path = text(field(module, "path"));
    let inputs = vec![Arc::new(ProjectInput {
        path: path.clone().into(),
        status: text(field(module, "status")),
    })];
    let parsed = vec![Arc::new(ProjectParsedInput {
        path: path.into(),
        script,
        written: script,
        scalar_callables: Vec::new(),
        exported_defs: Vec::new(),
        exported_relationships: Vec::new(),
        constants: Vec::new(),
        models: Vec::new(),
        imported_relationships: Vec::new(),
        imported_models: Vec::new(),
        model_reads: Default::default(),
        imported_nodes: Default::default(),
        def_calls: Default::default(),
        def_bodies: Vec::new(),
        rule_texts: Default::default(),
        existence_generators: Vec::new(),
        existence_values: Vec::new(),
        authored_script: None,
        callable_view: false,
    })];
    let modules =
        _build_project_logical_modules(ProjectCompilationMode::ExplicitModules, &inputs, &parsed)
            .expect("the oracle's modules");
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
    let pinned = Arc::new(ProjectPinnedRoot {
        display_path: "root".to_owned(),
        invocation_path: PathBuf::from("/root"),
        canonical_path: PathBuf::from("/root"),
        physical_identity: identity(u64::MAX),
    });
    let index = Arc::new(ProjectSelectedInputIndex::new(pinned, entries).expect("an index"));
    let trusted_source_snapshots = vec![ProjectSource::ProjectOverlaySource(Arc::new(
        ProjectOverlaySource {
            selected_input: index.entries[0].clone(),
            source_text: text(first(field(case, "sources"))),
        },
    ))];
    let result = Arc::new(ProjectParseCheckResult {
        root: Some(Arc::new(ProjectRoot {
            path: "root".to_owned().into(),
        })),
        config_path: Some(Arc::new(ProjectConfigPath {
            path: "pietto.toml".to_owned(),
        })),
        inputs,
        errors: Vec::new(),
        diagnostics: Vec::new(),
        parsed_inputs: parsed,
        compilation_mode: ProjectCompilationMode::ExplicitModules,
        modules,
        pinned_root: Some(index.pinned_root.clone()),
        selected_input_index: Some(index),
        trusted_source_snapshots,
        module_diagnostic_facts: None,
        package_compilation: None,
    });
    (ast, result)
}

#[test]
fn grouped_context_answers_through_dyn_as_inherent() {
    let line = include_str!("fixtures/grouped_context.jsonl").trim_end();
    let case = loads(&PyStr::from(line), &mut Hooks::default()).expect("JSON");
    let (mut ast, parsed) = parse_result(&case);
    let semantic = build_empty_project_semantic_result(&mut ast, &parsed).expect("semantics");
    let ProjectCompletedSemanticResult::ProjectConcreteCompletedSemanticResult(completed) =
        build_project_completed_semantic_result(&mut ast, &semantic).expect("complete project")
    else {
        panic!("concrete completed semantics")
    };
    let ir = build_project_query_block_ir(&completed, &ast).expect("query-block IR");
    let contexts: Vec<_> = ir
        .entries
        .iter()
        .flat_map(|entry| match entry {
            ProjectIRQueryBlockEntry::ProjectIRReboundExistingOutput(e) => {
                e.aggregate_contexts.clone()
            }
            ProjectIRQueryBlockEntry::ProjectIRCompletedQueryBlockOutput(e) => {
                e.aggregate_contexts.clone()
            }
            _ => Vec::new(),
        })
        .collect();
    assert_eq!(contexts.len(), 1, "one grouped context");
    for context in contexts {
        let dynamic: &dyn ProjectIRGroupedEvaluationContext = context.as_ref();
        assert!(Arc::ptr_eq(
            &dynamic.grouped_operator_node(),
            &context.grouped_operator_node()
        ));
        assert!(Arc::ptr_eq(
            &dynamic.grouped_owner(),
            &context.grouped_owner()
        ));
        assert_eq!(dynamic.grouped_keys().len(), context.grouped_keys().len());
        assert_eq!(context.grouped_keys().len(), 1, "group by: id");
    }
}
