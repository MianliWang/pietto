//! `export_result_contract` over whole Rust project pipelines against
//! `tools/results/dump_contract_export.py` (one JSON line per table/query owner). The
//! committed fixture always runs; `PIETTO_CONTRACT_EXPORT=<dump.jsonl>` runs a full dump.
//!
//! Each case rebuilds the oracle's one-arena parse result (as `pietto-project-core`'s
//! `module_facts` test does), then runs the neutral chain the Python result tests use:
//! semantic result, completed semantics, query-block IR, its verification and analysis bundle,
//! `build_project_sql_plan`, `verify_project_sql_plan`, `build_result_contract` and
//! `export_result_contract`. A stage that panics (an upstream `todo!()`) counts as unreached.

use std::path::PathBuf;
use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, Script};
use pietto_emit::py::ProjectSQLPlanVerificationOrCompiledSQLPlanVerification as Verification;
use pietto_observe::_project::project_result_contract_pure_boundary::DocumentLimits;
use pietto_plan::_project::project_sql_plan::build_project_sql_plan;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_plan::_project::project_sql_plan_verification::verify_project_sql_plan;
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
use pietto_project_core::_project::selected_input_index::{
    ProjectSelectedInputEntry, ProjectSelectedInputIndex,
};
use pietto_project_core::_project::trusted_source::{ProjectOverlaySource, ProjectSource};
use pietto_qbir::_project::project_query_block_ir::build_project_query_block_ir;
use pietto_qbir::_project::project_query_block_ir_verification::{
    build_project_query_block_ir_analysis_bundle, verify_project_query_block_ir,
};
use pietto_results::_project::project_result_contract::{Raise, build_result_contract};
use pietto_results::_project::project_result_contract_portable::export_result_contract;
use pietto_results::_project::project_result_ipc::contract_digest;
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

fn count(value: &Value) -> Option<usize> {
    match value {
        Value::Null => None,
        Value::Int(i) => Some(i.decimal_unlimited().parse().expect("a count")),
        _ => panic!("a count"),
    }
}

fn list(value: &Value) -> &[Value] {
    let Value::Array(items) = value else {
        panic!("a list")
    };
    items
}

/// The oracle's explicit-module parse result, every module in one arena.
fn parse_result(case: &Value) -> (Ast, Arc<ProjectParseCheckResult>) {
    let (mut ast, root) =
        pietto_ast::codec::decode_document(&text(field(case, "doc"))).expect("the AST document");
    let root: pietto_ast::ast_nodes::Id<Script> =
        ast.cast(root.expect("a root")).expect("a Script");
    let wrapper = ast.get(root).clone();
    let (mut defs, mut statements, mut templates) = (0, 0, 0);
    let (mut inputs, mut parsed) = (Vec::new(), Vec::new());
    for module in list(field(case, "modules")) {
        let path = text(field(module, "path"));
        let script = |ast: &mut Ast, definitions, module_statements, relationship_templates| {
            ast.push(Script {
                span: wrapper.span.clone(),
                definitions,
                relationships: Vec::new(),
                module_statements,
                relationship_templates,
                constants: Vec::new(),
                models: Vec::new(),
            })
        };
        let n = count(field(module, "defs")).expect("defs");
        let plain = wrapper.definitions[defs..defs + n].to_vec();
        defs += n;
        let authored = count(field(module, "authored")).map(|n| {
            defs += n;
            wrapper.definitions[defs - n..defs].to_vec()
        });
        let s = count(field(module, "statements")).expect("statements");
        let t = count(field(module, "templates")).expect("templates");
        let main = script(
            &mut ast,
            plain,
            wrapper.module_statements[statements..statements + s].to_vec(),
            wrapper.relationship_templates[templates..templates + t].to_vec(),
        );
        statements += s;
        templates += t;
        let authored_script =
            authored.map(|definitions| script(&mut ast, definitions, Vec::new(), Vec::new()));
        inputs.push(Arc::new(ProjectInput {
            path: path.clone().into(),
            status: text(field(module, "status")),
        }));
        parsed.push(Arc::new(ProjectParsedInput {
            path: path.into(),
            script: main,
            written: main,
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
            authored_script,
            callable_view: matches!(field(module, "callable_view"), Value::Bool(true)),
        }));
    }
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
    let trusted_source_snapshots = index
        .entries
        .iter()
        .zip(list(field(case, "sources")))
        .map(|(entry, source)| {
            ProjectSource::ProjectOverlaySource(Arc::new(ProjectOverlaySource {
                selected_input: entry.clone(),
                source_text: text(source),
            }))
        })
        .collect();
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

fn raised(exc: &Raise) -> String {
    match exc {
        Raise::Result(error) => format!("error ResultError: {}", error.category),
        Raise::Meaning(error) => format!("error ScalarMeaningError: {error:?}"),
        Raise::Other(raised) => format!("error {}: {}", raised.class, raised.message),
    }
}

/// The case's `expected` lines from the Rust chain.
fn run(case: &Value) -> Vec<String> {
    let (mut ast, parsed) = parse_result(case);
    let semantic = build_empty_project_semantic_result(&mut ast, &parsed).expect("semantics");
    let ProjectCompletedSemanticResult::ProjectConcreteCompletedSemanticResult(completed) =
        build_project_completed_semantic_result(&mut ast, &semantic).expect("complete project")
    else {
        return vec!["non-concrete".to_owned()];
    };
    let ir = build_project_query_block_ir(&completed, &ast).expect("query-block IR");
    let verification = verify_project_query_block_ir(&ir, &ast).expect("IR verification");
    let bundle = build_project_query_block_ir_analysis_bundle(&verification).expect("bundle");
    let wanted: Vec<i64> = list(field(case, "owner"))
        .iter()
        .map(|v| count(v).expect("a position") as i64)
        .collect();
    // A `let`, unnest or table-function owner shares its parent's positions: take it by index.
    let owner = &ir.owners[count(field(case, "owner_index")).expect("an owner index")];
    assert_eq!(
        [owner.module_position, owner.declaration_position],
        wanted[..],
        "the owner"
    );
    let policy = ProjectSQLLiteralPolicy::PreserveLiterals;
    let checked =
        match build_project_sql_plan(&ast, &completed, &bundle, owner, policy).and_then(|plan| {
            verify_project_sql_plan(&ast, &plan, &completed, &bundle, owner, policy, None)
        }) {
            Ok(checked) => checked,
            Err(raised) => return vec![format!("plan {}: {}", raised.class, raised.message)],
        };
    if !checked.verified() {
        return vec!["unverified".to_owned()];
    }
    let checked = Verification::ProjectSQLPlanVerification(checked);
    let exported = build_result_contract(&ast, &checked, None).and_then(|contract| {
        let export = export_result_contract(&ast, &contract, &checked, DocumentLimits::default())?;
        Ok((export, contract_digest(&ast, &contract)?))
    });
    match exported {
        Ok((export, digest)) => vec![
            "ok".to_owned(),
            String::from_utf8(export.canonical_bytes().to_vec()).expect("UTF-8 JSON"),
            digest.iter().map(|b| format!("{b:02x}")).collect(),
        ],
        Err(exc) => vec![raised(&exc)],
    }
}

#[test]
fn contract_export_matches_oracle() {
    let path = std::env::var("PIETTO_CONTRACT_EXPORT").unwrap_or_else(|_| {
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/contract_export.jsonl"
        )
        .into()
    });
    let dump = std::fs::read_to_string(&path).expect("the dump");
    // An upstream `todo!()` is an unreached case here, not a failure of this crate; the hook
    // keeps where it panicked.
    static WHERE: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
    let hook = crate::thread_hook::thread_panic_hook(|info| {
        if let Some(at) = info.location() {
            *WHERE.lock().unwrap() = format!("{}:{}", at.file(), at.line());
        }
    });
    let (mut equal, mut unreached, mut total) = (0, 0, 0);
    let mut failures = Vec::new();
    let mut panics = std::collections::BTreeMap::<String, usize>::new();
    // Both sides built a contract (`ok` or a raise from it): this crate's scope, exact.
    let reached = |lines: &[String]| lines[0] == "ok" || lines[0].starts_with("error ");
    let mut upstream = std::collections::BTreeMap::<String, usize>::new();
    for line in dump.lines() {
        let case = loads(&PyStr::from(line), &mut Hooks::default()).expect("JSON");
        total += 1;
        let expected: Vec<String> = list(field(&case, "expected")).iter().map(text).collect();
        match std::panic::catch_unwind(|| run(&case)) {
            Ok(actual) if actual == expected => {
                equal += 1;
                if std::env::var_os("PIETTO_CONTRACT_EXPORT_IDS").is_some() {
                    eprintln!("equal {}", text(field(&case, "id")));
                }
            }
            // A plan or verification stage that differs is the upstream lane's divergence.
            Ok(actual) if !(reached(&actual) && reached(&expected)) => {
                let key = format!("oracle {:.60} / rust {:.60}", expected[0], actual[0]);
                *upstream.entry(key).or_default() += 1;
            }
            Ok(actual) => failures.push(format!(
                "{}\n  expected {:.400}\n  actual   {:.400}",
                text(field(&case, "id")),
                expected.join(" | "),
                actual.join(" | ")
            )),
            Err(payload) => {
                unreached += 1;
                let message = payload
                    .downcast_ref::<String>()
                    .cloned()
                    .or_else(|| payload.downcast_ref::<&str>().map(|s| (*s).to_owned()))
                    .unwrap_or_default();
                let at = WHERE.lock().unwrap().clone();
                let message: String = message.chars().take(80).collect();
                *panics.entry(format!("{at} {message}")).or_default() += 1;
            }
        }
    }
    drop(hook);
    let differ: usize = upstream.values().sum();
    eprintln!(
        "contract_export: {equal} equal, {} divergent, {differ} upstream stage divergent, \
         {unreached} unreached, {total} cases",
        failures.len()
    );
    for (message, n) in &panics {
        eprintln!("  unreached x{n}: {message}");
    }
    for (stages, n) in &upstream {
        eprintln!("  upstream x{n}: {stages}");
    }
    assert!(
        failures.is_empty(),
        "{} divergent:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
