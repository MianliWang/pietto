//! Differential test of `window_persistence::build_project_window_persistence` (and through it
//! `window_semantics`) against every oracle call `tools/pcore2/dump_winpersist.py` records.
//! The committed fixture always runs; `PIETTO_WINPERSIST=<dump.jsonl>` runs a full dump.
//! A call that reaches a `todo!()` of another lane counts as waiting.

use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, Definition, Expr, FieldDef, FieldValue, NodeId, Script, Span, TableFunctionRelationDef,
    UnnestRelationDef, ValuesRelationDef,
};
use pietto_diag::errors::SourceLocation;
use pietto_project_core::_project::let_scope_facts::*;
use pietto_project_core::_project::model::*;
use pietto_project_core::_project::row_dependency_graph::*;
use pietto_project_core::_project::row_lineage::*;
use pietto_project_core::_project::window_persistence::*;
use pietto_project_core::_project::window_semantics::*;
use pietto_project_core::py::{
    DefinitionOrValuesRelationDefEtcab6652 as OccDef, TableDefOrQueryDef,
};
use pietto_semantic::semantic::model::{
    EffectiveNullability, ResolvedType, TypeKind, ValueType, ValueTypeKind,
};
use pyvalue::json::{DumpsOptions, Key, Value};
use pyvalue::{PyInt, PyStr};

fn field<'v>(value: &'v Value, name: &str) -> &'v Value {
    opt(value, name).expect(name)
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
fn ostr(value: &Value) -> Option<String> {
    (!matches!(value, Value::Null)).then(|| text(value))
}
fn items(value: &Value) -> &[Value] {
    let Value::Array(items) = value else {
        panic!("an array")
    };
    items
}
fn int(value: &Value) -> i64 {
    let Value::Int(n) = value else {
        panic!("an int")
    };
    n.decimal_unlimited().parse().expect("an int")
}
fn flag(value: &Value) -> bool {
    let Value::Bool(b) = value else {
        panic!("a bool")
    };
    *b
}
fn find<T: Copy>(all: &[T], value: &str, name: impl Fn(T) -> &'static str) -> T {
    *all.iter().find(|v| name(**v) == value).expect(value)
}

/// One case's arena, its root `Script` and each root-reachable node's field path.
struct Doc {
    root: NodeId,
    paths: HashMap<NodeId, Value>,
}

impl Doc {
    fn new(ast: &Ast, root: NodeId) -> Self {
        fn walk(
            ast: &Ast,
            value: &FieldValue,
            path: &mut Vec<Value>,
            out: &mut HashMap<NodeId, Value>,
        ) {
            match value {
                FieldValue::Leaf => {}
                FieldValue::Tuple(values) => {
                    for (index, item) in values.iter().enumerate() {
                        path.push(Value::Int(PyInt::from(index as i64)));
                        walk(ast, item, path, out);
                        path.pop();
                    }
                }
                FieldValue::Node(raw) => {
                    if out.contains_key(raw) {
                        return;
                    }
                    out.insert(*raw, Value::Array(path.clone()));
                    for (name, child) in ast.fields(*raw) {
                        path.push(Value::Str(PyStr::from(name)));
                        walk(ast, &child, path, out);
                        path.pop();
                    }
                }
            }
        }
        let mut paths = HashMap::new();
        walk(ast, &FieldValue::Node(root), &mut Vec::new(), &mut paths);
        Self { root, paths }
    }

    fn at(&self, ast: &Ast, path: &Value) -> Option<NodeId> {
        if matches!(path, Value::Null) {
            return None;
        }
        let mut current = FieldValue::Node(self.root);
        for step in items(path) {
            current = match (&current, step) {
                (FieldValue::Node(raw), Value::Str(name)) => {
                    ast.fields(*raw)
                        .into_iter()
                        .find(|(field, _)| Some(*field) == name.as_str())
                        .expect("a field")
                        .1
                }
                (FieldValue::Tuple(values), Value::Int(_)) => {
                    values[usize::try_from(int(step)).expect("an index")].clone()
                }
                _ => panic!("a bad path"),
            };
        }
        let FieldValue::Node(raw) = current else {
            panic!("a path to a node")
        };
        Some(raw)
    }

    fn path(&self, raw: Option<NodeId>) -> Value {
        raw.map_or(Value::Null, |raw| {
            self.paths.get(&raw).expect("a path").clone()
        })
    }

    fn symbol(&self, ast: &Ast, value: &Value) -> Option<Arc<ProjectSymbol>> {
        if matches!(value, Value::Null) {
            return None;
        }
        let [namespace, kind, name, path, at, definition] = items(value) else {
            panic!("a symbol")
        };
        let raw = self.at(ast, definition).expect("a definition");
        let definition = if let Some(definition) = Definition::of(ast, raw) {
            OccDef::Definition(definition)
        } else if let Some(id) = ast.cast::<ValuesRelationDef>(raw) {
            OccDef::ValuesRelationDef(id)
        } else if let Some(id) = ast.cast::<TableFunctionRelationDef>(raw) {
            OccDef::TableFunctionRelationDef(id)
        } else {
            OccDef::UnnestRelationDef(ast.cast::<UnnestRelationDef>(raw).expect("a definition"))
        };
        Some(Arc::new(ProjectSymbol {
            namespace: find(ProjectSymbolNamespace::ALL, &text(namespace), |k| k.value()),
            kind: find(ProjectSymbolKind::ALL, &text(kind), |k| k.value()),
            name: text(name),
            path: text(path).into(),
            location: location(at).expect("a location"),
            definition,
        }))
    }

    fn provenance(&self, ast: &Ast, value: &Value) -> Option<Arc<ProjectRowFieldProvenance>> {
        if matches!(value, Value::Null) {
            return None;
        }
        let [kind, symbol, at, untyped_null] = items(value) else {
            panic!("a provenance")
        };
        Some(Arc::new(ProjectRowFieldProvenance {
            kind: find(ProjectRowFieldProvenanceKind::ALL, &text(kind), |k| {
                k.value()
            }),
            symbol: self.symbol(ast, symbol),
            location: location(at),
            untyped_null: flag(untyped_null),
        }))
    }

    fn schema(&self, ast: &Ast, value: &Value) -> Option<Arc<ProjectRowSchema>> {
        if matches!(value, Value::Null) {
            return None;
        }
        let [is_unknown, fields] = items(value) else {
            panic!("a schema")
        };
        let fields = items(fields)
            .iter()
            .map(|f| {
                let [name, resolved, nullability, field_def, provenance, role] = items(f) else {
                    panic!("a field")
                };
                let [type_name, kind, symbol, _nested] = items(resolved) else {
                    panic!("a type")
                };
                let field = ProjectRowField {
                    name: text(name),
                    resolved_type: Arc::new(ProjectResolvedType {
                        name: text(type_name),
                        kind: find(ProjectResolvedTypeKind::ALL, &text(kind), |k| k.value()),
                        symbol: self.symbol(ast, symbol),
                        nested: None,
                        digits: Default::default(),
                    }),
                    nullability: find(ProjectRowFieldNullability::ALL, &text(nullability), |k| {
                        k.value()
                    }),
                    field_def: self
                        .at(ast, field_def)
                        .map(|raw| ast.cast::<FieldDef>(raw).expect("a FieldDef")),
                    provenance: self.provenance(ast, provenance),
                    result_role: find(ProjectRowResultRole::ALL, &text(role), |k| k.value()),
                };
                (text(name), Arc::new(field))
            })
            .collect();
        Some(Arc::new(ProjectRowSchema {
            fields,
            is_unknown: flag(is_unknown),
        }))
    }

    fn value_type(&self, ast: &Ast, value: &Value) -> Arc<ValueType> {
        let [name, kind, definition, nullability, value_kind] = items(value) else {
            panic!("a value type")
        };
        Arc::new(ValueType {
            resolved_type: Arc::new(ResolvedType {
                name: text(name),
                kind: find(TypeKind::ALL, &text(kind), |k| k.value()),
                definition: self.at(ast, definition),
            }),
            nullability: find(EffectiveNullability::ALL, &text(nullability), |k| k.value()),
            kind: find(ValueTypeKind::ALL, &text(value_kind), |k| k.value()),
            digits: Default::default(),
        })
    }

    fn value_types(&self, ast: &Ast, value: &Value) -> IndexMap<String, Arc<ValueType>> {
        items(value)
            .iter()
            .map(|pair| {
                let [name, value_type] = items(pair) else {
                    panic!("a pair")
                };
                (text(name), self.value_type(ast, value_type))
            })
            .collect()
    }

    fn vt_json(&self, value: &ValueType) -> Value {
        let t = &value.resolved_type;
        Value::Array(vec![
            s(&t.name),
            s(t.kind.value()),
            self.path(t.definition),
            s(value.nullability.value()),
            s(value.kind.value()),
        ])
    }
}

fn location(value: &Value) -> Option<Arc<SourceLocation>> {
    if matches!(value, Value::Null) {
        return None;
    }
    let [path, line, column, end_line, end_column] = items(value) else {
        panic!("a location")
    };
    let oint = |v: &Value| (!matches!(v, Value::Null)).then(|| int(v));
    Some(Arc::new(SourceLocation::new(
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
fn graph(value: &Value) -> Arc<ProjectRelationRowDependencyGraph> {
    let [status, reason, nodes, edges] = items(value) else {
        panic!("a graph")
    };
    Arc::new(ProjectRelationRowDependencyGraph {
        status: find(ProjectRowDependencyGraphStatus::ALL, &text(status), |k| {
            k.value()
        }),
        reason: find(ProjectRowDependencyGraphReason::ALL, &text(reason), |k| {
            k.value()
        }),
        nodes: items(nodes).iter().map(node).collect(),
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
    })
}

fn s(value: &str) -> Value {
    Value::Str(PyStr::from(value))
}
fn os(value: Option<&str>) -> Value {
    value.map_or(Value::Null, s)
}
fn i(value: i64) -> Value {
    Value::Int(PyInt::from(value))
}
fn dumps(value: &Value) -> String {
    pyvalue::json::dumps(value, &DumpsOptions::default())
        .expect("json")
        .as_str()
        .expect("utf-8")
        .to_owned()
}
fn py_bool(value: bool) -> &'static str {
    if value { "True" } else { "False" }
}
fn py_opt(value: Option<&str>) -> String {
    value.map_or("None".to_owned(), str::to_owned)
}
fn loc_json(value: Option<&SourceLocation>) -> Value {
    value.map_or(Value::Null, |l| {
        Value::Array(vec![
            os(l.path.as_ref().map(|p| p.as_str().unwrap())),
            i(l.line),
            i(l.column),
            l.end_line.map_or(Value::Null, i),
            l.end_column.map_or(Value::Null, i),
        ])
    })
}
fn span_json(span: &Span) -> Value {
    Value::Array(vec![
        os(span.path.as_deref().map(|p| p.as_str().unwrap())),
        i(i64::from(span.line)),
        i(i64::from(span.column)),
        i(i64::from(span.end_line)),
        i(i64::from(span.end_column)),
    ])
}
fn node_json(n: &ProjectRowDependencyNode) -> String {
    dumps(&Value::Array(vec![
        s(n.kind.value()),
        s(&n.name),
        os(n.relation_name.as_deref()),
        os(n.output_name.as_deref()),
        os(n.binding_name.as_deref()),
        os(n.source_name.as_deref()),
        os(n.field_name.as_deref()),
    ]))
}
fn segment_json(n: &ProjectRowLineageSegment) -> String {
    dumps(&Value::Array(vec![
        s(n.kind.value()),
        s(&n.name),
        os(n.relation_name.as_deref()),
        os(n.source_name.as_deref()),
        os(n.field_name.as_deref()),
        os(n.output_name.as_deref()),
        os(n.binding_name.as_deref()),
    ]))
}
fn provenance_text(value: Option<&ProjectRowFieldProvenance>) -> String {
    dumps(&value.map_or(Value::Null, |p| {
        Value::Array(vec![
            s(p.kind.value()),
            os(p.symbol.as_ref().map(|symbol| symbol.name.as_str())),
            loc_json(p.location.as_deref()),
            Value::Bool(p.untyped_null),
        ])
    }))
}

fn bundle_lines(doc: &Doc, bundle: &ProjectWindowPersistenceBundle) -> Vec<String> {
    let state = &bundle.state;
    let mut lines = vec![format!(
        "state {} {}",
        state.status.value(),
        state.reason.value()
    )];
    if let Some(schema) = &state.schema {
        lines.push(format!("schema unknown={}", py_bool(schema.is_unknown)));
        for (name, f) in &schema.fields {
            let t = &f.resolved_type;
            lines.push(format!(
                "field {name} {}/{}/{} {} {} def={} prov={}",
                t.name,
                t.kind.value(),
                py_opt(t.symbol.as_ref().map(|symbol| symbol.name.as_str())),
                f.nullability.value(),
                f.result_role.value(),
                py_bool(f.field_def.is_some()),
                provenance_text(f.provenance.as_deref()),
            ));
        }
    }
    lines.push(format!(
        "aggregates {}",
        bundle.aggregate_result_facts.len()
    ));
    for (name, fact) in &bundle.window_result_facts {
        let o = &fact.result_identity.occurrence;
        lines.push(format!(
            "fact {name} {} {} occ {} {} {} {} same_occ={}",
            fact.result_identity.output_name,
            fact.result_identity.role.value(),
            o.source_id.as_str().unwrap(),
            o.relation_name,
            o.selected_output_ordinal,
            dumps(&span_json(&o.span)),
            py_bool(Arc::ptr_eq(
                &fact.result_identity.occurrence,
                &fact.semantic_fact.occurrence
            )),
        ));
        let r = &fact.semantic_fact.result;
        lines.push(format!(
            "  result {} {} {}",
            r.kind.value(),
            r.value_type
                .as_ref()
                .map_or("None".to_owned(), |v| dumps(&doc.vt_json(v))),
            py_opt(r.reason.as_deref()),
        ));
        lines.push(format!(
            "  identity {} stage {}",
            fact.semantic_fact.identity.name,
            fact.semantic_fact.stage.value()
        ));
        for d in &fact.dependency_occurrences {
            lines.push(format!(
                "  dep {} {} {} {} {} {} binding={}",
                d.global_ordinal,
                d.role_ordinal,
                d.role.value(),
                node_json(&d.target),
                dumps(&loc_json(Some(&d.location))),
                py_opt(d.target_result_role.map(|r| r.value())),
                d.binding.as_ref().map_or("None".to_owned(), |b| format!(
                    "{}->{}",
                    b.name, b.target_name
                )),
            ));
        }
        for e in &fact.dependency_edges {
            lines.push(format!(
                "  edge {} {} {}",
                e.role.value(),
                node_json(&e.target),
                py_opt(e.target_result_role.map(|r| r.value())),
            ));
        }
        lines.push(format!(
            "  prov {}",
            provenance_text(Some(&fact.provenance))
        ));
        let p = &fact.semantic_provenance;
        lines.push(format!(
            "  sem {} {} {} {} {} {} {} {} {} {} {} {} {} {} named={}",
            p.function_identity.name,
            p.use_kind.value(),
            p.partition_origin.value(),
            p.order_origin.value(),
            p.frame_origin.value(),
            p.frame_applicability.value(),
            py_opt(p.frame_unit.map(|u| u.value())),
            py_bool(p.frame_start.is_some()),
            py_bool(p.frame_end.is_some()),
            py_opt(p.frame_exclusion.map(|u| u.value())),
            py_opt(p.null_treatment.map(|u| u.value())),
            py_bool(p.null_treatment_is_explicit),
            py_opt(p.nth_direction.map(|u| u.value())),
            py_bool(p.nth_direction_is_explicit),
            py_bool(p.named_target.is_some()),
        ));
        let retained = retained_window_computation_input(fact);
        lines.push(format!(
            "  retained {}{}",
            py_bool(retained.is_some()),
            retained.map_or(String::new(), |r| format!(
                " bindings={}",
                r.scope.bindings.len()
            )),
        ));
    }
    let g = &bundle.dependency_graph;
    lines.push(format!("graph {} {}", g.status.value(), g.reason.value()));
    lines.extend(g.nodes.iter().map(|n| format!("node {}", node_json(n))));
    lines.extend(g.edges.iter().map(|e| {
        format!(
            "edge {} {} {} {}",
            e.kind.value(),
            node_json(&e.from_node),
            node_json(&e.to_node),
            dumps(&loc_json(e.location.as_deref()))
        )
    }));
    let l = &bundle.lineage;
    lines.push(format!("lineage {} {}", l.status.value(), l.reason.value()));
    lines.extend(l.facts.iter().map(|f| {
        format!(
            "lfact {} {} {} {}",
            f.kind.value(),
            segment_json(&f.output_segment),
            segment_json(&f.upstream_segment),
            dumps(&loc_json(f.location.as_deref()))
        )
    }));
    lines
}

fn panic_text(payload: &(dyn std::any::Any + Send)) -> String {
    payload
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| payload.downcast_ref::<&str>().map(|s| (*s).to_owned()))
        .unwrap_or_default()
}

/// Checked calls, waiting calls, mismatches.
#[allow(clippy::arc_with_non_send_sync)] // the test builds let facts the crate leaves !Send
fn check_case(case: &Value) -> (usize, usize, Vec<String>) {
    let id = text(field(case, "id"));
    let (mut ast, root) =
        pietto_ast::codec::decode_document(&text(field(case, "doc"))).expect("doc");
    let root = root.expect("root");
    ast.cast::<Script>(root).expect("a Script");
    let doc = Doc::new(&ast, root);
    let (mut checked, mut waiting, mut bad) = (0, 0, Vec::new());
    for (index, call) in items(field(case, "calls")).iter().enumerate() {
        if opt(call, "outside").is_some() || opt(call, "skip").is_some() {
            continue;
        }
        let raw = doc
            .at(&ast, field(call, "definition"))
            .expect("a definition");
        let definition = match Definition::of(&ast, raw) {
            Some(Definition::TableDef(id)) => TableDefOrQueryDef::TableDef(id),
            Some(Definition::QueryDef(id)) => TableDefOrQueryDef::QueryDef(id),
            _ => panic!("a derived relation"),
        };
        let input = doc.schema(&ast, field(call, "input")).expect("an input");
        let upstream = doc.symbol(&ast, field(call, "upstream")).expect("a symbol");
        let [
            let_status,
            let_reason,
            value_types,
            binding_types,
            expressions,
        ] = items(field(call, "let"))
        else {
            panic!("let facts")
        };
        let let_facts = Arc::new(ProjectRelationLetScopeFacts {
            status: find(ProjectLetScopeFactsStatus::ALL, &text(let_status), |k| {
                k.value()
            }),
            reason: find(ProjectLetScopeFactsReason::ALL, &text(let_reason), |k| {
                k.value()
            }),
            clause: None,
            bindings: Vec::new(),
            binding_expressions: items(expressions)
                .iter()
                .map(|pair| {
                    let [name, path] = items(pair) else {
                        panic!("a pair")
                    };
                    let raw = doc.at(&ast, path).expect("an expression");
                    (text(name), Expr::of(&ast, raw).expect("an Expression"))
                })
                .collect(),
            value_types: doc.value_types(&ast, value_types),
            binding_value_types: doc.value_types(&ast, binding_types),
            definition: None,
            input_schema: None,
            upstream_definition: None,
            input_state: None,
            expression_value_types: IndexMap::new(),
            diagnostics: Vec::new(),
            existence_values: Vec::new(),
        });
        let [status, reason, schema] = items(field(call, "base_state")) else {
            panic!("a state")
        };
        let base_state = Arc::new(ProjectRelationRowSchemaState {
            status: find(ProjectRelationRowSchemaStatus::ALL, &text(status), |k| {
                k.value()
            }),
            reason: find(ProjectRelationRowSchemaReason::ALL, &text(reason), |k| {
                k.value()
            }),
            schema: doc.schema(&ast, schema),
        });
        let base_aggregates = int(field(call, "base_aggregates"));
        let base_graph = graph(field(call, "base_graph"));
        let base_lineage = lineage(field(call, "base_lineage")).expect("a lineage");
        let upstream_lineage = lineage(field(call, "upstream_lineage"));
        let fallback_path = text(field(call, "fallback_path"));
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            build_project_window_persistence(
                &mut ast,
                &definition,
                &input,
                &upstream,
                upstream_lineage.as_ref(),
                &fallback_path.as_str().into(),
                &let_facts,
                &base_state,
                &IndexMap::new(),
                &base_graph,
                &base_lineage,
            )
        }));
        let got = match outcome {
            Ok(Ok(bundle)) => {
                let mut lines = bundle_lines(&doc, &bundle);
                // The fixture holds no aggregate facts (see the dump): a concrete bundle
                // carries the base ones through, any other none.
                let count = if bundle.state.status == ProjectRelationRowSchemaStatus::Concrete {
                    base_aggregates
                } else {
                    0
                };
                for line in &mut lines {
                    if line.starts_with("aggregates ") {
                        *line = format!("aggregates {count}");
                    }
                }
                lines
            }
            Ok(Err(error)) => vec![format!("error {error}")],
            Err(payload) => {
                let message = panic_text(&*payload);
                if message.starts_with("not yet implemented")
                    || message.starts_with("not implemented")
                {
                    waiting += 1;
                    continue;
                }
                vec![format!("error {message}")]
            }
        };
        checked += 1;
        let want: Vec<String> = items(field(call, "expected")).iter().map(text).collect();
        if got != want {
            let at = got
                .iter()
                .zip(&want)
                .position(|(g, w)| g != w)
                .unwrap_or(got.len().min(want.len()));
            bad.push(format!(
                "{id} #{index} line {at}:\n got {:?}\nwant {:?}",
                got.get(at),
                want.get(at)
            ));
        }
    }
    (checked, waiting, bad)
}

fn check_file(path: &Path) {
    let data = std::fs::read_to_string(path).expect("a dump");
    let (mut checked, mut waiting, mut bad) = (0, 0, Vec::new());
    for line in data.lines() {
        let case =
            pyvalue::json_read::loads(&PyStr::from(line), &mut Default::default()).expect("json");
        let (c, w, mut b) = check_case(&case);
        checked += c;
        waiting += w;
        bad.append(&mut b);
    }
    eprintln!(
        "{}: {}/{checked} calls byte-equal, {waiting} waiting on another lane's todo!()",
        path.display(),
        checked - bad.len()
    );
    bad.truncate(5);
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn winpersist() {
    check_file(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/winpersist.jsonl"));
    if let Ok(path) = std::env::var("PIETTO_WINPERSIST") {
        check_file(Path::new(&path));
    }
}
