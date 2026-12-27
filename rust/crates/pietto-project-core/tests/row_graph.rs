//! Differential test of `build_project_relation_row_dependency_graph` and
//! `build_project_relation_row_lineage` against every oracle call
//! `tools/oracle-dumps/dump_row_graph.py` records. The committed fixture always runs;
//! `PIETTO_ROW_GRAPH=<dump.jsonl>` runs a full dump.

use std::path::Path;
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Ast, Definition, Script};
use pietto_project_core::_project::let_scope_facts::*;
use pietto_project_core::_project::model::*;
use pietto_project_core::_project::row_dependency_graph::*;
use pietto_project_core::_project::row_lineage::*;
use pietto_semantic::semantic::model::{
    EffectiveNullability, ResolvedType, TypeKind, ValueType, ValueTypeKind,
};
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
fn opt<'v>(value: &'v Value, name: &str) -> Option<&'v Value> {
    let Value::Object(pairs) = value else {
        panic!("an object")
    };
    pairs
        .iter()
        .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(name)))
        .map(|p| &p.1)
}
fn text(value: &Value) -> String {
    let Value::Str(s) = value else {
        panic!("a str: {value:?}")
    };
    s.as_str().expect("utf-8").to_owned()
}
fn items(value: &Value) -> &[Value] {
    let Value::Array(items) = value else {
        panic!("an array")
    };
    items
}
fn repr(value: &Option<String>) -> String {
    value.as_ref().map_or("None".to_owned(), |s| {
        pyvalue::repr::repr_str(&PyStr::from(s.as_str()))
    })
}
fn find<T: Copy>(all: &[T], value: &str, name: impl Fn(T) -> &'static str) -> T {
    *all.iter().find(|v| name(**v) == value).expect(value)
}

fn schema(value: &Value) -> Option<Arc<ProjectRowSchema>> {
    if matches!(value, Value::Null) {
        return None;
    }
    let [unknown, fields] = items(value) else {
        panic!("a schema")
    };
    let resolved_type = Arc::new(ProjectResolvedType {
        name: "Int".to_owned(),
        kind: ProjectResolvedTypeKind::Builtin,
        symbol: None,
        nested: None,
        digits: Default::default(),
    });
    let fields = items(fields)
        .iter()
        .map(|f| {
            let [name, kind] = items(f) else {
                panic!("a field")
            };
            let provenance = (!matches!(kind, Value::Null)).then(|| {
                Arc::new(ProjectRowFieldProvenance {
                    kind: find(ProjectRowFieldProvenanceKind::ALL, &text(kind), |k| {
                        k.value()
                    }),
                    symbol: None,
                    location: None,
                    untyped_null: false,
                })
            });
            (
                text(name),
                Arc::new(ProjectRowField {
                    name: text(name),
                    resolved_type: resolved_type.clone(),
                    nullability: ProjectRowFieldNullability::Unknown,
                    field_def: None,
                    provenance,
                    result_role: ProjectRowResultRole::OrdinaryRowValue,
                }),
            )
        })
        .collect();
    Some(Arc::new(ProjectRowSchema {
        fields,
        is_unknown: matches!(unknown, Value::Bool(true)),
    }))
}

fn state(value: &Value) -> Option<Arc<ProjectRelationRowSchemaState>> {
    match value {
        Value::Null => None,
        state => {
            let [status, reason] = items(state) else {
                panic!("a state")
            };
            let status = find(ProjectRelationRowSchemaStatus::ALL, &text(status), |k| {
                k.value()
            });
            Some(Arc::new(ProjectRelationRowSchemaState {
                status,
                schema: match status {
                    ProjectRelationRowSchemaStatus::Concrete => Some(Arc::new(ProjectRowSchema {
                        fields: IndexMap::new(),
                        is_unknown: false,
                    })),
                    ProjectRelationRowSchemaStatus::Unknown => Some(Arc::new(ProjectRowSchema {
                        fields: IndexMap::new(),
                        is_unknown: true,
                    })),
                    _ => None,
                },
                reason: find(ProjectRelationRowSchemaReason::ALL, &text(reason), |k| {
                    k.value()
                }),
            }))
        }
    }
}

fn ostr(value: &Value) -> Option<String> {
    (!matches!(value, Value::Null)).then(|| text(value))
}
fn int(value: &Value) -> i64 {
    let Value::Int(n) = value else {
        panic!("an int")
    };
    n.decimal_unlimited().parse().expect("an int")
}
fn location(value: &Value) -> Option<Arc<pietto_diag::errors::SourceLocation>> {
    if matches!(value, Value::Null) {
        return None;
    }
    let [path, line, column, end_line, end_column] = items(value) else {
        panic!("a location")
    };
    let oint = |v: &Value| (!matches!(v, Value::Null)).then(|| int(v));
    Some(Arc::new(pietto_diag::errors::SourceLocation::new(
        ostr(path).map(Into::into),
        int(line),
        int(column),
        oint(end_line),
        oint(end_column),
    )))
}
fn node(value: &Value) -> Arc<ProjectRowDependencyNode> {
    let [kind, name, relation, output, binding, source, field_name] = items(value) else {
        panic!("a node")
    };
    Arc::new(ProjectRowDependencyNode {
        kind: find(ProjectRowDependencyNodeKind::ALL, &text(kind), |k| {
            k.value()
        }),
        name: text(name),
        relation_name: ostr(relation),
        output_name: ostr(output),
        binding_name: ostr(binding),
        source_name: ostr(source),
        field_name: ostr(field_name),
    })
}
fn segment(value: &Value) -> Arc<ProjectRowLineageSegment> {
    let [kind, name, relation, source, field_name, output, binding] = items(value) else {
        panic!("a segment")
    };
    Arc::new(ProjectRowLineageSegment {
        kind: find(ProjectRowLineageSegmentKind::ALL, &text(kind), |k| {
            k.value()
        }),
        name: text(name),
        relation_name: ostr(relation),
        source_name: ostr(source),
        field_name: ostr(field_name),
        output_name: ostr(output),
        binding_name: ostr(binding),
    })
}
fn lineage(value: &Value) -> Option<Arc<ProjectRelationRowLineage>> {
    if matches!(value, Value::Null) {
        return None;
    }
    let [status, reason, facts] = items(value) else {
        panic!("a lineage")
    };
    Some(Arc::new(ProjectRelationRowLineage {
        status: find(ProjectRowLineageStatus::ALL, &text(status), |k| k.value()),
        reason: find(ProjectRowLineageReason::ALL, &text(reason), |k| k.value()),
        facts: items(facts)
            .iter()
            .map(|f| {
                let [kind, output, upstream, at] = items(f) else {
                    panic!("a fact")
                };
                Arc::new(ProjectRowLineageFact {
                    kind: find(ProjectRowLineageFactKind::ALL, &text(kind), |k| k.value()),
                    output_segment: segment(output),
                    upstream_segment: segment(upstream),
                    location: location(at),
                })
            })
            .collect(),
    }))
}

fn graph_lines(graph: &ProjectRelationRowDependencyGraph) -> Vec<String> {
    let mut lines = vec![format!(
        "graph {} {}",
        graph.status.value(),
        graph.reason.value()
    )];
    for n in &graph.nodes {
        lines.push(format!(
            "node ProjectRowDependencyNode(kind=<ProjectRowDependencyNodeKind.{}: '{}'>, name={}, relation_name={}, output_name={}, binding_name={}, source_name={}, field_name={})",
            n.kind.value().to_uppercase(),
            n.kind.value(),
            repr(&Some(n.name.clone())),
            repr(&n.relation_name),
            repr(&n.output_name),
            repr(&n.binding_name),
            repr(&n.source_name),
            repr(&n.field_name),
        ));
    }
    for e in &graph.edges {
        lines.push(format!(
            "edge {} {} -> {} {}",
            e.kind.value(),
            e.from_node.name,
            e.to_node.name,
            e.location.as_ref().map_or("None".to_owned(), |l| l.repr())
        ));
    }
    lines
}

#[allow(clippy::arc_with_non_send_sync)] // the test builds let facts the crate leaves !Send
fn check_case(case: &Value) -> (usize, Vec<String>) {
    let (mut ast, root) =
        pietto_ast::codec::decode_document(&text(field(case, "doc"))).expect("doc");
    let wrapper = ast
        .get(ast.cast::<Script>(root.expect("root")).expect("a Script"))
        .clone();
    let mut at = 0;
    let mut parsed = Vec::new();
    for module in items(field(case, "modules")) {
        let Value::Int(n) = field(module, "defs") else {
            panic!("defs")
        };
        let n: usize = n.decimal_unlimited().parse().expect("a count");
        let script = ast.push(Script {
            span: wrapper.span.clone(),
            definitions: wrapper.definitions[at..at + n].to_vec(),
            relationships: Vec::new(),
            module_statements: Vec::new(),
            relationship_templates: Vec::new(),
            constants: Vec::new(),
            models: Vec::new(),
        });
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
            authored_script: None,
            callable_view: false,
        }));
    }
    let ast: &Ast = &ast;
    let calls: Vec<&Value> = items(field(case, "calls"))
        .iter()
        .filter(|c| opt(c, "outside").is_none())
        .collect();
    if calls.is_empty() && opt(case, "lineage_calls").is_none_or(|c| items(c).is_empty()) {
        return (0, Vec::new());
    }
    let (catalog, _) = _build_project_semantic_catalog(ast, &parsed);
    let value_type = Arc::new(ValueType {
        resolved_type: Arc::new(ResolvedType {
            name: "Int".to_owned(),
            kind: TypeKind::Builtin,
            definition: None,
        }),
        nullability: EffectiveNullability::NonNull,
        kind: ValueTypeKind::Known,
        digits: Default::default(),
    });
    let mut bad = Vec::new();
    for call in &calls {
        let Value::Int(index) = field(call, "definition") else {
            panic!("definition")
        };
        let index: usize = index.decimal_unlimited().parse().expect("an index");
        let (definition, let_clause) = match wrapper.definitions[index] {
            Definition::TableDef(id) => (_DerivedRelation::TableDef(id), ast.get(id).let_clause),
            Definition::QueryDef(id) => (_DerivedRelation::QueryDef(id), ast.get(id).let_clause),
            other => panic!("not a relation: {other:?}"),
        };
        let upstream = match field(call, "upstream") {
            Value::Null => None,
            name => Some(catalog.relation_symbols[&text(name)].clone()),
        };
        let state = state(field(call, "state"));
        let let_facts = match field(call, "let") {
            Value::Null => None,
            facts => {
                let [status, names, count] = items(facts) else {
                    panic!("let facts")
                };
                let bindings = let_clause.map_or(Vec::new(), |c| ast.get(c).bindings.clone());
                assert_eq!(
                    count,
                    &Value::Int(pyvalue::PyInt::from(bindings.len() as i64))
                );
                Some(Arc::new(ProjectRelationLetScopeFacts {
                    status: find(ProjectLetScopeFactsStatus::ALL, &text(status), |k| {
                        k.value()
                    }),
                    reason: ProjectLetScopeFactsReason::ALL[0],
                    clause: let_clause,
                    bindings,
                    binding_expressions: IndexMap::new(),
                    value_types: items(names)
                        .iter()
                        .map(|n| (text(n), value_type.clone()))
                        .collect(),
                    binding_value_types: IndexMap::new(),
                    definition: None,
                    input_schema: None,
                    upstream_definition: None,
                    input_state: None,
                    expression_value_types: IndexMap::new(),
                    diagnostics: Vec::new(),
                    existence_values: Vec::new(),
                }))
            }
        };
        let got = match build_project_relation_row_dependency_graph(
            ast,
            &definition,
            &text(field(call, "fallback_path")).into(),
            upstream.as_ref(),
            schema(field(call, "input")).as_ref(),
            schema(field(call, "output")).as_ref(),
            state.as_ref(),
            let_facts.as_ref(),
        ) {
            Ok(graph) => graph_lines(&graph),
            Err(e) => vec![format!("error {}: {}", e.kind.name(), e.message)],
        };
        let expected: Vec<String> = items(field(call, "expected")).iter().map(text).collect();
        if got != expected {
            let at = got
                .iter()
                .zip(&expected)
                .position(|(a, b)| a != b)
                .unwrap_or(got.len().min(expected.len()));
            bad.push(format!(
                "{} #{index}: line {at}: got {:?} want {:?}",
                text(field(case, "id")),
                got.get(at),
                expected.get(at)
            ));
        }
    }
    let lineage_calls = opt(case, "lineage_calls").map_or(&[][..], items);
    for call in lineage_calls {
        let index = int(field(call, "definition")) as usize;
        let definition = match wrapper.definitions[index] {
            Definition::TableDef(id) => _DerivedRelation::TableDef(id),
            Definition::QueryDef(id) => _DerivedRelation::QueryDef(id),
            other => panic!("not a relation: {other:?}"),
        };
        let upstream = ostr(field(call, "upstream")).map(|n| catalog.relation_symbols[&n].clone());
        let row_schema = match field(call, "row_schema") {
            Value::Null => None,
            unknown => Some(Arc::new(ProjectRowSchema {
                fields: IndexMap::new(),
                is_unknown: matches!(unknown, Value::Bool(true)),
            })),
        };
        let graph = match field(call, "graph") {
            Value::Null => None,
            graph => {
                let [status, reason, edges] = items(graph) else {
                    panic!("a graph")
                };
                Some(Arc::new(ProjectRelationRowDependencyGraph {
                    status: find(ProjectRowDependencyGraphStatus::ALL, &text(status), |k| {
                        k.value()
                    }),
                    reason: find(ProjectRowDependencyGraphReason::ALL, &text(reason), |k| {
                        k.value()
                    }),
                    nodes: Vec::new(),
                    edges: items(edges)
                        .iter()
                        .map(|e| {
                            let [kind, from, to, at] = items(e) else {
                                panic!("an edge")
                            };
                            Arc::new(ProjectRowDependencyEdge {
                                kind: find(ProjectRowDependencyEdgeKind::ALL, &text(kind), |k| {
                                    k.value()
                                }),
                                from_node: node(from),
                                to_node: node(to),
                                location: location(at),
                            })
                        })
                        .collect(),
                }))
            }
        };
        let got = match build_project_relation_row_lineage(
            ast,
            &definition,
            upstream.as_ref(),
            row_schema.as_ref(),
            state(field(call, "state")).as_ref(),
            graph.as_ref(),
            lineage(field(call, "upstream_lineage")).as_ref(),
        ) {
            Ok(got) => Some(got),
            Err(e) => {
                let got = format!("error {}: {}", e.kind.name(), e.message);
                if Value::Str(PyStr::from(got.as_str())) != *field(call, "expected") {
                    bad.push(format!(
                        "{} #{index}: lineage {got}",
                        text(field(case, "id"))
                    ));
                }
                None
            }
        };
        if let Some(got) = got {
            let want = lineage(field(call, "expected"));
            if want.as_deref() != Some(&*got) {
                bad.push(format!(
                    "{} #{index}: lineage got {got:?} want {want:?}",
                    text(field(case, "id"))
                ));
            }
        }
    }
    (calls.len() + lineage_calls.len(), bad)
}

fn check_file(path: &Path) {
    let data = std::fs::read_to_string(path).expect("a dump");
    let (mut calls, mut bad) = (0, Vec::new());
    for line in data.lines() {
        let case =
            pyvalue::json_read::loads(&PyStr::from(line), &mut Default::default()).expect("json");
        let (n, mut b) = check_case(&case);
        calls += n;
        bad.append(&mut b);
    }
    eprintln!(
        "{}: {}/{calls} calls byte-equal",
        path.display(),
        calls - bad.len()
    );
    bad.truncate(5);
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn row_graph() {
    check_file(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/row_graph.jsonl"));
    if let Ok(path) = std::env::var("PIETTO_ROW_GRAPH") {
        check_file(Path::new(&path));
    }
}
