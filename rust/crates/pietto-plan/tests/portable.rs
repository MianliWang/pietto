//! Differential test of `build_project_sql_plan_portable` against the oracle (lane plan2r).
//!
//! `PIETTO_PORTABLE=<dump.jsonl>` (from `tools/plan/dump_portable.py`) runs every case: the
//! parse result is rebuilt as `pietto-results`' `contract_export` test does, each literal
//! policy's plan is built and verified, and a verified plan's portable canonical bytes are
//! compared (FNV-1a 64 and length) with the oracle's; every policy cell must be equal. Without it
//! the test fails, so it is ignored.
//! `PIETTO_PORTABLE_OUT=<dir>` also writes there the bytes of each Rust document that differs.
//! `PIETTO_PORTABLE_CORPUS=<corpus dir>` parses each project with the Rust
//! `check_project_parse_only` instead (the dump's corpus, or its `.synth` roots).

use std::path::PathBuf;
use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, Script};
use pietto_plan::_project::project_sql_plan::build_project_sql_plan;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_project::_project::check::check_project_parse_only;
use pietto_project::py::StrOrPath;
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
            path: path.clone(),
            status: text(field(module, "status")),
        }));
        parsed.push(Arc::new(ProjectParsedInput {
            path,
            script: main,
            scalar_callables: Vec::new(),
            exported_defs: Vec::new(),
            exported_relationships: Vec::new(),
            imported_relationships: Vec::new(),
            imported_nodes: Default::default(),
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
        inode: raw,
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
                canonical_path: PathBuf::from("/root").join(&m.path),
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
            path: "root".to_owned(),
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
    });
    (ast, result)
}

use pietto_plan::_project::project_sql_plan_portable::{
    PortableRaise, build_project_sql_plan_portable,
};
use pietto_plan::_project::project_sql_plan_verification::verify_project_sql_plan;

fn fnv64(data: &[u8]) -> String {
    let mut value: u64 = 0xCBF2_9CE4_8422_2325;
    for byte in data {
        value = (value ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01B3);
    }
    format!("{value:016x} {}", data.len())
}

/// The project root of a case: `<corpus>/inputs/<name>`, or the dump's `.synth/<name>`.
fn case_root(case: &Value, corpus: &str, dump: &str) -> PathBuf {
    let id = text(field(case, "id"));
    let name = id.rsplit_once('#').expect("an owner suffix").0;
    match name.strip_prefix("synth/") {
        Some(synth) => PathBuf::from(dump).with_extension("synth").join(synth),
        None => PathBuf::from(corpus).join("inputs").join(name),
    }
}

/// The case's `expected` entries from the Rust chain: with `root`, its own parse of the project
/// (`check_project_parse_only`); else the oracle's parse result rebuilt from the case.
fn run(case: &Value, root: Option<PathBuf>) -> Vec<String> {
    let (mut ast, parsed) = match root {
        Some(root) => {
            let mut ast = Ast::new();
            let parsed = check_project_parse_only(
                &mut ast,
                &StrOrPath::Path(root),
                None,
                &std::collections::BTreeSet::new(),
            );
            (ast, parsed)
        }
        None => parse_result(case),
    };
    let semantic = build_empty_project_semantic_result(&mut ast, &parsed).expect("semantics");
    let ProjectCompletedSemanticResult::ProjectConcreteCompletedSemanticResult(completed) =
        build_project_completed_semantic_result(&mut ast, &semantic)
    else {
        return vec!["non-concrete".to_owned()];
    };
    let ir = build_project_query_block_ir(&completed, &ast).expect("query-block IR");
    let verification = verify_project_query_block_ir(&ir, &ast).expect("IR verification");
    let bundle = build_project_query_block_ir_analysis_bundle(&verification).expect("bundle");
    let owner = &ir.owners[count(field(case, "owner_index")).expect("an owner index")];
    let mut out = Vec::new();
    for &policy in ProjectSQLLiteralPolicy::ALL {
        let checked = match build_project_sql_plan(&ast, &completed, &bundle, owner, policy)
            .and_then(|plan| {
                verify_project_sql_plan(&ast, &plan, &completed, &bundle, owner, policy, None)
            }) {
            Ok(checked) => checked,
            Err(raised) => {
                out.push(format!("plan {}: {}", raised.class, raised.message));
                continue;
            }
        };
        if !checked.verified() {
            out.push("unverified".to_owned());
            continue;
        }
        out.push(
            match build_project_sql_plan_portable(&ast, &checked, None, None, None) {
                Ok(product) => {
                    let got = format!("ok {}", fnv64(&product.canonical_bytes));
                    let want = list(field(case, "expected")).get(out.len()).map(text);
                    if let Some(dir) = std::env::var_os("PIETTO_PORTABLE_OUT")
                        && want.as_ref() != Some(&got)
                    {
                        let name = format!("{}-{}.bin", text(field(case, "id")), out.len());
                        std::fs::write(
                            PathBuf::from(dir).join(name.replace('/', "_")),
                            &product.canonical_bytes,
                        )
                        .expect("the bytes file");
                    }
                    got
                }
                Err(PortableRaise::Transport(error)) => format!("error {}", error.issue.value()),
                Err(PortableRaise::Other(raised)) => {
                    format!("raise {}: {}", raised.class, raised.message)
                }
            },
        );
    }
    out
}

#[test]
#[ignore = "needs PIETTO_PORTABLE, the full dump"]
fn portable_matches_oracle() {
    let path = std::env::var("PIETTO_PORTABLE").expect("PIETTO_PORTABLE: the full dump");
    let dump = std::fs::read_to_string(&path).expect("the dump");
    static WHERE: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
    std::panic::set_hook(Box::new(|info| {
        if let Some(at) = info.location() {
            *WHERE.lock().unwrap() = format!("{}:{}", at.file(), at.line());
        }
    }));
    let verbose = std::env::var_os("PIETTO_PORTABLE_IDS").is_some();
    let corpus = std::env::var("PIETTO_PORTABLE_CORPUS").ok();
    let (mut equal, mut total, mut cells, mut cells_equal) = (0, 0, 0, 0);
    let mut classes = std::collections::BTreeMap::<String, usize>::new();
    for line in dump.lines() {
        let case = loads(&PyStr::from(line), &mut Hooks::default()).expect("JSON");
        total += 1;
        let expected: Vec<String> = list(field(&case, "expected")).iter().map(text).collect();
        let id = text(field(&case, "id"));
        let actual = match std::panic::catch_unwind(|| {
            run(&case, corpus.as_deref().map(|c| case_root(&case, c, &path)))
        }) {
            Ok(actual) => actual,
            Err(_) => vec![format!("panic {}", WHERE.lock().unwrap())],
        };
        for (index, want) in expected.iter().enumerate() {
            cells += 1;
            let got = actual.get(index).cloned().unwrap_or_default();
            if verbose {
                eprintln!("CELL {id}[{index}] oracle {want} / rust {got}");
            }
            if *want == got {
                cells_equal += 1;
            } else {
                let key = format!("oracle {:.40} / rust {:.60}", want, got);
                *classes.entry(key).or_default() += 1;
                if verbose {
                    eprintln!("DIFF {id}[{index}] oracle {want} / rust {got}");
                }
            }
        }
        if actual == expected {
            equal += 1;
        }
    }
    let _ = std::panic::take_hook();
    eprintln!("portable: {equal}/{total} cases, {cells_equal}/{cells} policy cells equal");
    for (class, n) in &classes {
        eprintln!("  x{n}: {class}");
    }
    assert_eq!(cells_equal, cells, "portable policy cells differ");
}
