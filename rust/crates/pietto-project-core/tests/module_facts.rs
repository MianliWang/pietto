//! Differential test of the explicit-module catalogs, export surfaces and import bindings
//! against `tools/oracle-dumps/dump_module_facts.py` (one JSON line per oracle builder call).
//! The committed fixture always runs; `PIETTO_MODULE_FACTS=<dump.jsonl>` runs a full dump.

use crate::vectors;

use std::path::PathBuf;
use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, NodeId, Script, Span};
use pietto_project_base::_project::path_trust::{
    ProjectFilesystemState, ProjectPhysicalIdentity, ProjectPinnedRoot,
};
use pietto_project_core::_project::model::{
    ProjectInput, ProjectNominalDeclarationIdentity, ProjectParsedInput, ProjectSymbolNamespace,
};
use pietto_project_core::_project::module_bindings::_build_project_module_binding_environment_set;
use pietto_project_core::_project::module_carrier::{
    _build_project_logical_modules, ProjectCompilationMode, ProjectLogicalModule,
    ProjectModuleIdentity,
};
use pietto_project_core::_project::module_catalog::{
    _build_project_module_catalog_set, ProjectDeclarationOccurrence, relation_reads,
};
use pietto_project_core::_project::module_exports::{
    _build_project_module_export_surface_set, ProjectImportedExportCandidate,
};
use pietto_project_core::_project::selected_input_index::{
    ProjectSelectedInputEntry, ProjectSelectedInputIndex,
};
use pietto_project_core::py::ProjectDeclarationOccurrenceOrProjectImportedExportCandidate as From_;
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

fn span(s: &Span) -> String {
    format!(
        "{}:{}-{}:{}#{}",
        s.line, s.column, s.end_line, s.end_column, s.occurrence
    )
}
fn node(ast: &Ast, raw: NodeId) -> String {
    format!(
        "{}@{}",
        ast.kind(raw).name(),
        span(ast.node(raw).span().expect("a span"))
    )
}
fn ident(i: &ProjectNominalDeclarationIdentity) -> String {
    format!(
        "{}|{}|{}|{}",
        i.module_path.as_str().unwrap(),
        i.namespace.value(),
        i.declaration_kind.value(),
        i.declared_name
    )
}
fn opt(value: Option<i64>) -> String {
    value.map_or_else(|| "-".to_owned(), |v| v.to_string())
}
fn occ(ast: &Ast, o: &ProjectDeclarationOccurrence) -> String {
    format!(
        "{}@{}.{}.{}.{}.{} def={} auth={}",
        ident(&o.identity),
        o.module_position,
        o.declaration_position,
        opt(o.let_position),
        opt(o.unnest_position),
        if o.table_function.is_some() {
            "tf"
        } else {
            "-"
        },
        node(
            ast,
            pietto_project_core::_project::module_catalog::occ_def_raw(&o.definition)
        ),
        node(ast, o.authored()),
    )
}
fn cand(c: &ProjectImportedExportCandidate) -> String {
    format!(
        "{}|{}|{}|{}->{}@{}.{}@{}",
        c.owning_module_path.as_str().unwrap(),
        c.namespace.value(),
        c.declaration_kind.value(),
        c.local_binding_name,
        ident(&c.target_identity),
        c.module_statement_position,
        c.item_position,
        span(&c.source_span)
    )
}
fn join<T>(items: &[T], f: impl Fn(&T) -> String) -> String {
    items.iter().map(f).collect::<Vec<_>>().join(";")
}

/// A case's modules rebuilt in one arena, with a selected-input index over a fake root.
struct Rebuilt {
    ast: Ast,
    inputs: Vec<Arc<ProjectInput>>,
    parsed: Vec<Arc<ProjectParsedInput>>,
    modules: Vec<Arc<ProjectLogicalModule>>,
    index: Arc<ProjectSelectedInputIndex>,
}

/// `Ok(Err(lines))`: a builder raised, `lines` is the oracle's error line.
fn rebuild(case: &Value) -> Result<Result<Rebuilt, Vec<String>>, String> {
    let (mut ast, root) =
        pietto_ast::codec::decode_document(&text(field(case, "doc"))).map_err(|e| e.to_string())?;
    let root: pietto_ast::ast_nodes::Id<Script> =
        ast.cast(root.expect("a root")).expect("a Script");
    let wrapper = ast.get(root).clone();
    let (mut defs, mut statements, mut templates) = (0, 0, 0);
    let (mut inputs, mut parsed) = (Vec::new(), Vec::new());
    let Value::Array(modules) = field(case, "modules") else {
        panic!("modules")
    };
    for module in modules {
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
    let err = |e: pyvalue::PyError| vec![format!("error {}: {}", e.kind.name(), e.message)];
    let modules = match _build_project_logical_modules(
        ProjectCompilationMode::ExplicitModules,
        &inputs,
        &parsed,
    ) {
        Ok(modules) => modules,
        Err(e) => return Ok(Err(err(e))),
    };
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
    let index = Arc::new(ProjectSelectedInputIndex::new(root, entries).map_err(|e| e.to_string())?);
    Ok(Ok(Rebuilt {
        ast,
        inputs,
        parsed,
        modules,
        index,
    }))
}

/// A `semantic` case: `model._project_semantic_result` over the rebuilt modules, each module's
/// source an overlay of the oracle's text (so the inspection digests match).
fn run_semantic(case: &Value, rebuilt: Rebuilt) -> Vec<String> {
    use pietto_project_core::_project::model::{
        _project_semantic_result, ProjectConfigPath, ProjectParseCheckResult, ProjectRoot,
    };
    use pietto_project_core::_project::trusted_source::{ProjectOverlaySource, ProjectSource};
    let Rebuilt {
        mut ast,
        inputs,
        parsed,
        modules,
        index,
    } = rebuilt;
    let Value::Array(sources) = field(case, "sources") else {
        panic!("sources")
    };
    let trusted_source_snapshots = index
        .entries
        .iter()
        .zip(sources)
        .map(|(entry, text_)| {
            ProjectSource::ProjectOverlaySource(Arc::new(ProjectOverlaySource {
                selected_input: entry.clone(),
                source_text: text(text_),
            }))
        })
        .collect();
    let parse_result = Arc::new(ProjectParseCheckResult {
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
    let result = match _project_semantic_result(&mut ast, &parse_result) {
        Ok(result) => result,
        Err(e) => return vec![format!("error {}: {}", e.kind.name(), e.message)],
    };
    let mut lines = vec![format!("ok {}", if result.ok() { "True" } else { "False" })];
    lines.extend(
        result
            .diagnostics
            .iter()
            .map(|d| format!("diag {}", d.repr())),
    );
    if let Some(inspection) = &result.module_inspection_facts {
        lines.push(format!(
            "inspection {}",
            pyvalue::hashlib::sha256_hexdigest(inspection.canonical_bytes())
        ));
    }
    lines
}

fn run_case(case: &Value) -> Result<Vec<String>, String> {
    let rebuilt = match rebuild(case)? {
        Ok(rebuilt) => rebuilt,
        Err(lines) => return Ok(lines),
    };
    if let Value::Object(pairs) = case
        && pairs
            .iter()
            .any(|(key, _)| matches!(key, Key::Str(s) if s.as_str() == Some("kind")))
    {
        return Ok(run_semantic(case, rebuilt));
    }
    let Rebuilt {
        mut ast,
        modules,
        index,
        ..
    } = rebuilt;
    let err = |e: pyvalue::PyError| vec![format!("error {}: {}", e.kind.name(), e.message)];
    let catalogs = match _build_project_module_catalog_set(&mut ast, &modules) {
        Ok(c) => c,
        Err(e) => return Ok(err(e)),
    };
    let bindings = match _build_project_module_binding_environment_set(
        &ast, &index, &modules, &catalogs, None,
    ) {
        Ok(b) => b,
        Err(e) => return Ok(err(e)),
    };
    let exports = match _build_project_module_export_surface_set(
        &ast,
        &catalogs,
        &bindings.imported_export_candidates,
    ) {
        Ok(x) => x,
        Err(e) => return Ok(err(e)),
    };
    let ast = &ast;
    let mut lines = Vec::new();
    for catalog in &catalogs.catalogs {
        lines.push(format!(
            "catalog {}",
            catalog.module_path().as_str().unwrap()
        ));
        for (label, items) in [
            ("occ", &catalog.occurrences),
            ("let", &catalog.lets),
            ("tf", &catalog.table_functions),
            ("unnest", &catalog.unnests),
        ] {
            lines.extend(items.iter().map(|o| format!(" {label} {}", occ(ast, o))));
        }
        for owner in catalog.relation_owners() {
            let reads = match relation_reads(ast, &owner) {
                Ok(names) => names.join(","),
                Err(e) => format!("ERR:{}", e.message),
            };
            lines.push(format!(" owner {} reads={reads}", occ(ast, &owner)));
        }
    }
    let pos = |a: i64, b: i64| format!("{a}.{b}");
    for surface in &exports.surfaces {
        lines.push(format!("surface {}", surface.module.path.as_str().unwrap()));
        for r in &surface.requests {
            lines.push(format!(
                " req {} {} {} {}",
                r.namespace.value(),
                r.declaration_kind.value(),
                r.local_name,
                pos(r.module_statement_position, r.item_position)
            ));
        }
        for e in &surface.entries {
            let from = match &e.resolved_from {
                From_::ProjectDeclarationOccurrence(o) => occ(ast, o),
                From_::ProjectImportedExportCandidate(c) => cand(c),
            };
            lines.push(format!(
                " entry {} {} {} {} {} req={} from={from}",
                e.namespace.value(),
                e.declaration_kind.value(),
                e.exposed_name,
                e.origin.value(),
                ident(&e.target_identity),
                pos(e.request.module_statement_position, e.request.item_position)
            ));
        }
        for i in &surface.issues {
            lines.push(format!(
                " issue {} req={} local=[{}] imported=[{}] prior=[{}]",
                i.status.value(),
                pos(i.request.module_statement_position, i.request.item_position),
                join(&i.local_occurrences, |o| occ(ast, o)),
                join(&i.imported_candidates, |c| cand(c)),
                join(&i.prior_requests, |p| pos(
                    p.module_statement_position,
                    p.item_position
                )),
            ));
        }
    }
    let bident =
        |i: &pietto_project_core::_project::module_bindings::ProjectImportedBindingIdentity| {
            format!(
                "{}|{}|{}|{}",
                i.owning_module_path.as_str().unwrap(),
                i.namespace.value(),
                i.declaration_kind.value(),
                i.local_binding_name
            )
        };
    for env in &bindings.environments {
        lines.push(format!("env {}", env.module.path.as_str().unwrap()));
        for r in &env.requests {
            lines.push(format!(
                " req {} target={} exported={} {}",
                bident(&r.identity),
                r.target_module_path,
                r.exported_name,
                pos(r.module_statement_position, r.item_position)
            ));
        }
        for b in &env.bindings {
            lines.push(format!(
                " bind {} -> {} req={} entry={}|{}",
                bident(&b.identity),
                ident(&b.target_identity),
                pos(b.request.module_statement_position, b.request.item_position),
                b.resolved_entry.owning_module_path.as_str().unwrap(),
                b.resolved_entry.exposed_name
            ));
        }
        for i in &env.issues {
            let asks: String = [
                ProjectSymbolNamespace::Type,
                ProjectSymbolNamespace::Relation,
                ProjectSymbolNamespace::Callable,
            ]
            .into_iter()
            .map(|ns| if i.asks_for(ns) { 'T' } else { 'F' })
            .collect();
            lines.push(format!(
                " issue {} req={} surfaces=[{}] entries=[{}] targets=[{}] local=[{}] competing=[{}] prior=[{}] asks={asks}",
                i.status.value(),
                pos(i.request.module_statement_position, i.request.item_position),
                join(&i.target_surfaces, |s| s.module.path.as_str().unwrap().to_owned()),
                join(&i.target_entries, |e| format!("{}|{}", e.owning_module_path.as_str().unwrap(), e.exposed_name)),
                join(&i.target_occurrences, |o| occ(ast, o)),
                join(&i.local_occurrences, |o| occ(ast, o)),
                join(&i.competing_requests, |c| pos(c.module_statement_position, c.item_position)),
                join(&i.prior_requests, |p| pos(p.module_statement_position, p.item_position)),
            ));
        }
    }
    lines.extend(
        bindings
            .imported_export_candidates
            .iter()
            .map(|c| format!("cand {}", cand(c))),
    );
    Ok(lines)
}

fn check_file(path: &std::path::Path) {
    check_text(
        &path.display().to_string(),
        &std::fs::read_to_string(path).expect("a dump"),
    );
}

fn check_text(name: &str, data: &str) {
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
    eprintln!("{}: {equal}/{cases} byte-equal", name);
    assert!(first.is_empty(), "{equal}/{cases} equal; {first:#?}");
}

#[test]
fn committed_fixture() {
    check_file(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/module_facts.jsonl"),
    );
}

#[test]
fn full_dump() {
    check_text(
        "module_facts.jsonl.zst",
        &vectors::oracle_text("PIETTO_MODULE_FACTS", "module_facts.jsonl.zst"),
    );
}
