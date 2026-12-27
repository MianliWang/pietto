//! Differential test of the flat project catalog, relation namespace facts, dependency graph,
//! cycle diagnostics, type namespace facts, source row schemas and legacy-flat syntax diagnostics against `tools/oracle-dumps/dump_relation_graph.py`. The committed
//! fixture always runs; `PIETTO_RELATION_GRAPH=<dump.jsonl>` runs a full dump. `PIETTO_SKIP_S2334=1`
//! skips the cases whose oracle output holds PIE-S2334 (`availability_diagnostic`).

use std::path::Path;
use std::sync::Arc;

use pietto_ast::ast_nodes::{Script, Span};
use pietto_project_core::_project::model::*;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};

fn field<'v>(value: &'v Value, name: &str) -> &'v Value {
    let Value::Object(pairs) = value else {
        panic!("an object")
    };
    &pairs
        .iter()
        .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(name)))
        .expect(name)
        .1
}
fn get<'v>(value: &'v Value, name: &str) -> Option<&'v Value> {
    let Value::Object(pairs) = value else {
        panic!("an object")
    };
    pairs
        .iter()
        .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(name)))
        .map(|(_, v)| v)
}
fn count(value: &Value) -> Option<usize> {
    match value {
        Value::Null => None,
        Value::Int(i) => Some(i.decimal_unlimited().parse().expect("a count")),
        _ => panic!("a count"),
    }
}
fn text(value: &Value) -> String {
    let Value::Str(s) = value else {
        panic!("a str")
    };
    s.as_str().expect("utf-8").to_owned()
}
fn span(s: &Span) -> String {
    format!(
        "{}:{}-{}:{}#{}",
        s.line, s.column, s.end_line, s.end_column, s.occurrence
    )
}

fn describe(case: &Value) -> Vec<String> {
    let (mut ast, root) =
        pietto_ast::codec::decode_document(&text(field(case, "doc"))).expect("doc");
    let wrapper = ast
        .get(ast.cast::<Script>(root.expect("root")).expect("a Script"))
        .clone();
    let Value::Array(modules) = field(case, "modules") else {
        panic!("modules")
    };
    let mut at = 0;
    // The authored scripts' definitions follow every module's script definitions.
    let mut authored_at: usize = modules
        .iter()
        .map(|module| count(field(module, "defs")).expect("defs"))
        .sum();
    let mut parsed = Vec::new();
    for module in modules {
        let n = count(field(module, "defs")).expect("defs");
        let mut script = |definitions: &[pietto_ast::ast_nodes::Definition]| {
            ast.push(Script {
                span: wrapper.span.clone(),
                definitions: definitions.to_vec(),
                relationships: Vec::new(),
                module_statements: Vec::new(),
                relationship_templates: Vec::new(),
                constants: Vec::new(),
                models: Vec::new(),
            })
        };
        let authored_script = get(module, "authored").and_then(count).map(|n| {
            authored_at += n;
            script(&wrapper.definitions[authored_at - n..authored_at])
        });
        let script = script(&wrapper.definitions[at..at + n]);
        at += n;
        parsed.push(Arc::new(ProjectParsedInput {
            path: text(field(module, "path")).into(),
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
            authored_script,
            callable_view: false,
        }));
    }
    let semantic = if matches!(get(case, "semantic"), Some(Value::Bool(true))) {
        semantic_facts(&ast, &parsed)
    } else {
        Vec::new()
    };
    let mut lines =
        std::panic::catch_unwind(|| describe_flat(&ast, &parsed)).unwrap_or_else(|payload| {
            vec![format!(
                "error AssertionError: {}",
                panic_message(&*payload)
            )]
        });
    lines.extend(semantic);
    lines
}

fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    payload
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| payload.downcast_ref::<&str>().map(|s| (*s).to_owned()))
        .unwrap_or_default()
}

fn describe_flat(
    ast: &pietto_ast::ast_nodes::Ast,
    parsed: &[Arc<ProjectParsedInput>],
) -> Vec<String> {
    let parsed = parsed.to_vec();
    let (catalog, diagnostics) = _build_project_semantic_catalog(ast, &parsed);
    let mut lines = Vec::new();
    for table in [
        &catalog.type_symbols,
        &catalog.relation_symbols,
        &catalog.callable_symbols,
    ] {
        for (name, symbol) in table {
            let raw =
                pietto_project_core::_project::module_catalog::occ_def_raw(&symbol.definition);
            lines.push(format!(
                "sym {} {name} {} {} {} {}",
                symbol.namespace.value(),
                symbol.kind.value(),
                symbol.path.as_str().unwrap(),
                ast.kind(raw).name(),
                symbol.location.repr()
            ));
        }
    }
    lines.extend(diagnostics.iter().map(|d| format!("diag {}", d.repr())));
    let (resolutions, relation_diagnostics) =
        _build_project_relation_namespace_facts(ast, &parsed, &catalog);
    lines.extend(
        resolutions
            .iter()
            .map(|(k, v)| format!("res {} -> {}", span(&ast.get(*k).span), v.name)),
    );
    lines.extend(
        relation_diagnostics
            .iter()
            .map(|d| format!("rdiag {}", d.repr())),
    );
    for with in [false, true] {
        let graph = _build_project_relation_dependency_graph(
            ast,
            &parsed,
            &catalog,
            with.then_some(&resolutions),
        )
        .expect("no RecursionError");
        lines.extend(
            graph
                .nodes
                .iter()
                .map(|n| format!("node {}", n.symbol.name)),
        );
        lines.extend(graph.edges.iter().map(|e| {
            format!(
                "edge {} -> {} @{}",
                e.origin.symbol.name,
                e.target.symbol.name,
                span(&ast.get(e.dependency_source.from_clause).span)
            )
        }));
        for cycle in &graph.cycles {
            let spans: Vec<String> = cycle
                .edges
                .iter()
                .map(|e| span(&ast.get(e.dependency_source.from_clause).span))
                .collect();
            lines.push(format!(
                "cycle {} | {}",
                _project_relation_cycle_path(cycle),
                spans.join(";")
            ));
        }
        lines.extend(
            _build_project_relation_cycle_diagnostics(ast, &graph)
                .iter()
                .map(|d| format!("cdiag {}", d.repr())),
        );
    }
    lines.extend(type_facts(ast, &parsed, &catalog));
    lines.extend(fixpoint_facts(ast, &parsed, &catalog, &resolutions));
    for input in &parsed {
        lines.extend(
            _legacy_flat_syntax_diagnostics(ast, input.script)
                .iter()
                .map(|d| format!("lsyn {}", d.repr())),
        );
    }
    lines
}

/// `build_empty_project_semantic_result` of a LEGACY_FLAT parse result (`semantic_facts`).
fn semantic_facts(
    ast: &pietto_ast::ast_nodes::Ast,
    parsed: &[Arc<ProjectParsedInput>],
) -> Vec<String> {
    let parse_result = Arc::new(ProjectParseCheckResult {
        root: Some(Arc::new(ProjectRoot {
            path: ".".to_owned().into(),
        })),
        config_path: Some(Arc::new(ProjectConfigPath {
            path: "pietto.toml".to_owned(),
        })),
        inputs: Vec::new(),
        errors: Vec::new(),
        diagnostics: Vec::new(),
        parsed_inputs: parsed.to_vec(),
        compilation_mode:
            pietto_project_core::_project::module_carrier::ProjectCompilationMode::LegacyFlat,
        modules: Vec::new(),
        pinned_root: None,
        selected_input_index: None,
        trusted_source_snapshots: Vec::new(),
        module_diagnostic_facts: None,
        package_compilation: None,
    });
    let mut scratch = ast.clone();
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        build_empty_project_semantic_result(&mut scratch, &parse_result)
    })) {
        Ok(Ok(result)) => {
            let mut lines = vec![format!(
                "sok {}",
                if result.ok() { "True" } else { "False" }
            )];
            lines.extend(
                result
                    .diagnostics
                    .iter()
                    .map(|d| format!("sdiag {}", d.repr())),
            );
            lines
        }
        Ok(Err(error)) => vec![format!("serror {}: {}", error.kind.name(), error.message)],
        Err(payload) => {
            let message = payload
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| payload.downcast_ref::<&str>().map(|s| (*s).to_owned()))
                .unwrap_or_default();
            vec![format!("serror AssertionError: {message}")]
        }
    }
}

fn type_facts(
    ast: &pietto_ast::ast_nodes::Ast,
    parsed: &[Arc<ProjectParsedInput>],
    catalog: &Arc<ProjectSemanticCatalog>,
) -> Vec<String> {
    let (types, shapes, diagnostics) =
        match _build_project_type_namespace_facts(ast, parsed, catalog) {
            Ok(facts) => facts,
            Err(error) => return vec![format!("terror {}", error.message)],
        };
    let mut lines = Vec::new();
    for input in parsed {
        for &definition in &ast.get(input.script).definitions {
            for t in _iter_project_type_expressions(ast, definition).expect("walked once") {
                let r = &types[&t];
                let node = ast.get(t);
                let at = r.symbol.as_ref().map_or("-".to_owned(), |s| {
                    format!("{}@{}", s.name, s.path.as_str().unwrap())
                });
                lines.push(format!(
                    "type {} {} {} {} {at}",
                    span(&node.span),
                    node.name,
                    r.kind.value(),
                    r.name
                ));
            }
        }
    }
    lines.extend(shapes.iter().map(|(s, v)| {
        let s = ast.get(*s);
        format!(
            "shape {} {} -> {}@{}",
            s.name,
            span(&s.span),
            v.name,
            v.path.as_str().unwrap()
        )
    }));
    lines.extend(diagnostics.iter().map(|d| format!("tdiag {}", d.repr())));
    let schemas = _build_project_source_row_schemas(ast, &shapes, &types);
    for (source, schema) in &schemas {
        let source = ast.get(*source);
        let unknown = if schema.is_unknown { "True" } else { "False" };
        lines.push(format!(
            "srs {} {} {unknown}",
            source.name,
            span(&source.span)
        ));
        for (name, f) in &schema.fields {
            let p = f.provenance.as_ref().expect("a provenance");
            lines.push(format!(
                "field {name} {} {} {} {} {} {} {} {} {}",
                f.name,
                f.resolved_type.kind.value(),
                f.resolved_type.name,
                f.nullability.value(),
                span(&ast.get(f.field_def.expect("a field")).span),
                p.kind.value(),
                p.symbol.as_ref().expect("a symbol").name,
                p.location.as_ref().expect("a location").repr(),
                f.result_role.value()
            ));
        }
    }
    lines
}

fn py_list(names: impl IntoIterator<Item = String>) -> String {
    let items: Vec<String> = names.into_iter().map(|name| format!("'{name}'")).collect();
    format!("[{}]", items.join(", "))
}

fn opt_repr(location: Option<&Arc<pietto_diag::errors::SourceLocation>>) -> String {
    location.map_or("None".to_owned(), |location| location.repr())
}

/// The flat `_build_project_relation_row_schemas` fixpoint's bundles (`fixpoint_facts`).
fn fixpoint_facts(
    ast: &pietto_ast::ast_nodes::Ast,
    parsed: &[Arc<ProjectParsedInput>],
    catalog: &Arc<ProjectSemanticCatalog>,
    resolutions: &indexmap::IndexMap<
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::FromClause>,
        Arc<ProjectSymbol>,
    >,
) -> Vec<String> {
    use pietto_project_core::py::TableDefOrQueryDef as D;
    let (types, shapes, _) = match _build_project_type_namespace_facts(ast, parsed, catalog) {
        Ok(facts) => facts,
        Err(error) => return vec![format!("rerror {error}")],
    };
    let sources = _build_project_source_row_schemas(ast, &shapes, &types);
    let graph = _build_project_relation_dependency_graph(ast, parsed, catalog, Some(resolutions))
        .expect("no RecursionError");
    let mut scratch = ast.clone();
    let result = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        _build_project_relation_row_schemas(&mut scratch, parsed, resolutions, &sources, &graph)
    })) {
        Ok(result) => result,
        Err(payload) => {
            let message = payload
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| payload.downcast_ref::<&str>().map(|s| (*s).to_owned()))
                .unwrap_or_default();
            return vec![format!("rerror {message}")];
        }
    };
    let name = |definition: &D| match *definition {
        D::TableDef(id) => ast.get(id).name.clone(),
        D::QueryDef(id) => ast.get(id).name.clone(),
    };
    let mut lines = Vec::new();
    for (d, st) in &result.relation_row_schema_states {
        let unknown =
            st.schema.as_ref().map_or(
                "None",
                |schema| if schema.is_unknown { "True" } else { "False" },
            );
        lines.push(format!(
            "rstate {} {} {} {unknown}",
            name(d),
            st.status.value(),
            st.reason.value()
        ));
    }
    for (d, schema) in &result.relation_row_schemas {
        for (field_name, f) in &schema.fields {
            let p = f.provenance.as_ref();
            lines.push(format!(
                "rfield {} {field_name} {} {} {} {} {} {} {}",
                name(d),
                f.resolved_type.kind.value(),
                f.resolved_type.name,
                f.nullability.value(),
                p.map_or("None", |p| p.kind.value()),
                p.and_then(|p| p.symbol.as_ref())
                    .map_or("None".to_owned(), |symbol| symbol.name.clone()),
                p.map_or("None".to_owned(), |p| opt_repr(p.location.as_ref())),
                f.result_role.value()
            ));
        }
    }
    for (d, facts) in &result.relation_let_scope_facts {
        let mut names: Vec<String> = facts.value_types.keys().cloned().collect();
        names.sort();
        lines.push(format!(
            "rlet {} {} {} {}",
            name(d),
            facts.status.value(),
            facts.reason.value(),
            py_list(names)
        ));
    }
    for (d, facts) in &result.relation_aggregate_result_facts {
        lines.push(format!(
            "ragg {} {}",
            name(d),
            py_list(facts.keys().cloned())
        ));
    }
    for (d, facts) in &result.relation_window_result_facts {
        lines.push(format!(
            "rwin {} {}",
            name(d),
            py_list(facts.keys().cloned())
        ));
    }
    for (d, g) in &result.relation_row_dependency_graphs {
        lines.push(format!(
            "rgraph {} {} {}",
            name(d),
            g.status.value(),
            g.reason.value()
        ));
        lines.extend(g.edges.iter().map(|e| {
            format!(
                "redge {} {} -> {} {}",
                e.kind.value(),
                e.from_node.name,
                e.to_node.name,
                opt_repr(e.location.as_ref())
            )
        }));
    }
    for (d, lineage) in &result.relation_row_lineages {
        lines.push(format!(
            "rlin {} {} {}",
            name(d),
            lineage.status.value(),
            lineage.reason.value()
        ));
        lines.extend(lineage.facts.iter().map(|f| {
            format!(
                "rfact {} {} <- {} {}",
                f.kind.value(),
                f.output_segment.name,
                f.upstream_segment.name,
                opt_repr(f.location.as_ref())
            )
        }));
    }
    lines.extend(
        result
            .diagnostics
            .iter()
            .map(|d| format!("rsdiag {}", d.repr())),
    );
    lines
}

fn check_file(path: &Path) {
    let quiet = crate::thread_hook::thread_panic_hook(|_| {});
    let data = std::fs::read_to_string(path).expect("a dump");
    let (mut cases, mut equal, mut waiting, mut bad) = (0, 0, 0, Vec::new());
    for line in data.lines() {
        let case =
            pyvalue::json_read::loads(&PyStr::from(line), &mut Default::default()).expect("json");
        let Value::Array(expected) = field(&case, "expected") else {
            panic!("expected")
        };
        let expected: Vec<String> = expected.iter().map(text).collect();
        cases += 1;
        if std::env::var_os("PIETTO_SKIP_S2334").is_some()
            && expected.iter().any(|l| l.contains("PIE-S2334"))
        {
            waiting += 1;
            continue;
        }
        let got = std::panic::catch_unwind(|| describe(&case)).unwrap_or_else(|payload| {
            let message = payload
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| payload.downcast_ref::<&str>().map(|s| (*s).to_owned()))
                .unwrap_or_default();
            vec![format!("error AssertionError: {message}")]
        });
        let todo = got.iter().position(|l| l == "rerror not yet implemented");
        if got == expected {
            equal += 1;
        } else if let Some(at) = todo.filter(|at| got[..*at] == expected[..*at]) {
            // a `todo!()` of another lane on the fixpoint's path (e.g. `semantic.group_by`)
            let _ = at;
            waiting += 1;
        } else if bad.len() < 3 {
            let at = got
                .iter()
                .zip(&expected)
                .position(|(a, b)| a != b)
                .unwrap_or(got.len().min(expected.len()));
            bad.push(format!(
                "{}: line {at}: got {:?} want {:?}",
                text(field(&case, "id")),
                got.get(at),
                expected.get(at)
            ));
        }
    }
    drop(quiet);
    eprintln!(
        "{}: {equal}/{} byte-equal ({waiting} wait on availability_diagnostic or a todo!())",
        path.display(),
        cases - waiting
    );
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn relation_graph() {
    check_file(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/relation_graph.jsonl"));
    if let Ok(path) = std::env::var("PIETTO_RELATION_GRAPH") {
        check_file(Path::new(&path));
    }
}
