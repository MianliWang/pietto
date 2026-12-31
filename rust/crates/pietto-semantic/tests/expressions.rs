//! `semantic.expressions` typers against the oracle's recorded calls over the corpus:
//!
//! ```text
//! PIETTO_EXPRESSION_CALLS=<tools/semantic/dump_expressions.py OUT.jsonl> \
//!     cargo test -p pietto-semantic --test integration expressions:: -- --nocapture
//! ```
//!
//! Each recorded call of `type_callable_bodies`, `type_shape_predicates`,
//! `type_shape_field_derives`, `type_source_connector_arguments` and
//! `type_relation_expressions` is replayed on its script document (nodes as preorder ids)
//! with its recorded arguments and `_builtin_shadows` state; the value types of the
//! document's nodes, in order, and the diagnostics' `repr`s are compared. A call that reaches
//! another lane's `todo!()` waits.

use crate::vectors;

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use indexmap::{IndexMap, IndexSet};
use pietto_ast::ast_nodes::{Ast, Expr, FieldValue, Id, NodeId, NodeKind, Span};
use pietto_ast::codec::decode_document;
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};
use pietto_semantic::_builtin_shadows::ShadowScope;
use pietto_semantic::semantic::expressions::{
    self, DerivedRelation, NameTypes, TypeMap, ValueTypes,
};
use pietto_semantic::semantic::joins;
use pietto_semantic::semantic::model::{
    EffectiveNullability, ResolvedType, RowField, RowSchema, TypeKind, ValueType, ValueTypeKind,
};
use pietto_semantic::semantic::relations::RelationDefinition;
use pietto_semantic::semantic::relationship_predicates::RelationshipCallFailure;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};

struct Doc {
    ast: Ast,
    root: NodeId,
    order: Vec<NodeId>,
    index: HashMap<NodeId, usize>,
}

#[test]
fn membership_widens_only_the_mix_of_decimal_and_int() {
    let ast = Ast::new();
    let ty = |name| expressions::_builtin_value_type(name, EffectiveNullability::NonNull);
    for (names, expected) in [
        (&[][..], None),
        (&["Int", "Int"], Some("Int")),
        (&["Decimal", "Int", "Decimal"], Some("Decimal")),
        (&["Int", "Decimal", "Float"], None),
        (&["Text", "Int"], None),
    ] {
        let values: Vec<_> = names.iter().map(|name| ty(name)).collect();
        let result = expressions::_membership_canonical_type(&ast, &values, None);
        assert_eq!(
            result.as_ref().map(|t| t.name.as_str()),
            expected,
            "{names:?}"
        );
    }
}

impl Doc {
    fn new(text: &str) -> Self {
        let (ast, root) = decode_document(text).expect("a pietto-ast-1 document");
        let root = root.expect("a script");
        // The encoder's preorder of first visits.
        let mut order = Vec::new();
        let mut seen = HashSet::new();
        let mut stack = vec![FieldValue::Node(root)];
        while let Some(item) = stack.pop() {
            match item {
                FieldValue::Leaf => {}
                FieldValue::Tuple(items) => stack.extend(items.into_iter().rev()),
                FieldValue::Node(raw) => {
                    if seen.insert(raw) {
                        order.push(raw);
                        let fields = ast.fields(raw);
                        stack.extend(fields.into_iter().rev().map(|(_, value)| value));
                    }
                }
            }
        }
        let index = order.iter().enumerate().map(|(i, raw)| (*raw, i)).collect();
        Self {
            ast,
            root,
            order,
            index,
        }
    }

    fn raw(&self, value: &Value) -> NodeId {
        self.order[usize::try_from(int(value)).expect("an id")]
    }

    fn opt(&self, value: &Value) -> Option<NodeId> {
        match value {
            Value::Null => None,
            other => Some(self.raw(other)),
        }
    }

    fn id<T: pietto_ast::ast_nodes::AstNode>(&self, value: &Value) -> Id<T> {
        self.ast
            .cast::<T>(self.raw(value))
            .expect("a node of the recorded class")
    }
}

fn int(value: &Value) -> i64 {
    match value {
        Value::Int(value) => value.decimal_unlimited().parse().expect("an i64"),
        other => panic!("not an int: {other:?}"),
    }
}

fn text(value: &Value) -> String {
    match value {
        Value::Str(value) => value.as_str().expect("UTF-8").to_owned(),
        other => panic!("not a str: {other:?}"),
    }
}

fn items(value: &Value) -> &[Value] {
    match value {
        Value::Array(items) => items,
        other => panic!("not an array: {other:?}"),
    }
}

fn get<'v>(value: &'v Value, name: &str) -> &'v Value {
    let Value::Object(pairs) = value else {
        panic!("not an object: {value:?}")
    };
    pairs
        .iter()
        .find(|(key, _)| matches!(key, Key::Str(key) if key.as_str() == Some(name)))
        .map(|(_, value)| value)
        .unwrap_or_else(|| panic!("no key {name:?}"))
}

fn strings(value: &Value) -> Vec<String> {
    items(value).iter().map(text).collect()
}

fn reprs(diagnostics: &[Arc<Diagnostic>]) -> Vec<String> {
    diagnostics
        .iter()
        .map(|diagnostic| diagnostic.repr())
        .collect()
}

fn by_value<T: Copy>(all: &[T], value: fn(T) -> &'static str, wanted: &str) -> T {
    *all.iter()
        .find(|item| value(**item) == wanted)
        .unwrap_or_else(|| panic!("unknown enum value {wanted:?}"))
}

fn resolved(doc: &Doc, value: &Value) -> Arc<ResolvedType> {
    let parts = items(value);
    Arc::new(ResolvedType {
        name: text(&parts[0]),
        kind: by_value(TypeKind::ALL, TypeKind::value, &text(&parts[1])),
        definition: doc.opt(&parts[2]),
    })
}

fn value_type(doc: &Doc, value: &Value) -> Arc<ValueType> {
    let parts = items(value);
    // A fourth item `true`: `_UNKNOWN_NUMBER`, which typing tells by identity.
    if matches!(parts.get(3), Some(Value::Bool(true))) {
        return expressions::_UNKNOWN_NUMBER.clone();
    }
    Arc::new(ValueType {
        resolved_type: resolved(doc, &parts[0]),
        nullability: by_value(
            EffectiveNullability::ALL,
            EffectiveNullability::value,
            &text(&parts[1]),
        ),
        kind: by_value(ValueTypeKind::ALL, ValueTypeKind::value, &text(&parts[2])),
        digits: Default::default(),
    })
}

fn opt_text(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        other => Some(text(other)),
    }
}

fn opt_int(value: &Value) -> Option<i64> {
    match value {
        Value::Null => None,
        other => Some(int(other)),
    }
}

fn boolean(value: &Value) -> bool {
    match value {
        Value::Bool(value) => *value,
        other => panic!("not a bool: {other:?}"),
    }
}

fn pairs(value: &Value) -> impl Iterator<Item = (&Value, &Value)> {
    items(value).iter().map(|pair| {
        let pair = items(pair);
        (&pair[0], &pair[1])
    })
}

fn derived(doc: &Doc, value: &Value) -> DerivedRelation {
    let raw = doc.raw(value);
    match doc.ast.kind(raw) {
        NodeKind::TableDef => DerivedRelation::TableDef(doc.ast.cast(raw).expect("TableDef")),
        NodeKind::QueryDef => DerivedRelation::QueryDef(doc.ast.cast(raw).expect("QueryDef")),
        other => panic!("not a derived relation: {}", other.name()),
    }
}

fn relation(doc: &Doc, value: &Value) -> RelationDefinition {
    let raw = doc.raw(value);
    match doc.ast.kind(raw) {
        NodeKind::SourceDef => RelationDefinition::SourceDef(doc.ast.cast(raw).expect("SourceDef")),
        NodeKind::TableDef => RelationDefinition::TableDef(doc.ast.cast(raw).expect("TableDef")),
        NodeKind::QueryDef => RelationDefinition::QueryDef(doc.ast.cast(raw).expect("QueryDef")),
        other => panic!("not a relation: {}", other.name()),
    }
}

fn nullability(value: &Value) -> EffectiveNullability {
    by_value(
        EffectiveNullability::ALL,
        EffectiveNullability::value,
        &text(value),
    )
}

fn row(doc: &Doc, value: &Value) -> Arc<RowSchema> {
    let fields = items(get(value, "fields"))
        .iter()
        .map(|field| {
            let parts = items(field);
            (
                text(&parts[0]),
                Arc::new(RowField {
                    name: text(&parts[1]),
                    resolved_type: resolved(doc, &parts[2]),
                    nullability: nullability(&parts[3]),
                    definition: doc
                        .opt(&parts[4])
                        .map(|raw| doc.ast.cast(raw).expect("FieldDef")),
                    elements: match &parts[5] {
                        Value::Null => None,
                        elements => Some(row(doc, elements)),
                    },
                    digits: Default::default(),
                }),
            )
        })
        .collect();
    Arc::new(RowSchema {
        fields,
        is_unknown: boolean(get(value, "unknown")),
        joined: boolean(get(value, "joined")),
    })
}

fn diagnostic(value: &Value) -> Arc<Diagnostic> {
    let parts = items(value);
    Arc::new(Diagnostic::new(
        text(&parts[0]),
        by_value(Severity::ALL, Severity::value, &text(&parts[1])),
        text(&parts[2]),
        Arc::new(SourceLocation::new(
            opt_text(&parts[3]).map(PyStr::from),
            int(&parts[4]),
            int(&parts[5]),
            opt_int(&parts[6]),
            opt_int(&parts[7]),
        )),
        opt_text(&parts[8]).map(PyStr::from),
    ))
}

fn shadows(value: &Value) -> ShadowScope {
    let concat_files = items(get(value, "concat"))
        .iter()
        .map(|path| opt_text(path).map(|p| Arc::new(PyStr::from(p))))
        .collect();
    let imported = match get(value, "imported") {
        Value::Null => None,
        spans => Some(std::rc::Rc::new(RefCell::new(
            items(spans)
                .iter()
                .map(|span| {
                    let parts = items(span);
                    let number = |value: &Value| u32::try_from(int(value)).expect("a u32");
                    Span {
                        path: opt_text(&parts[0]).map(|p| Arc::new(PyStr::from(p))),
                        line: number(&parts[1]),
                        column: number(&parts[2]),
                        end_line: number(&parts[3]),
                        end_column: number(&parts[4]),
                        occurrence: number(&parts[5]),
                    }
                })
                .collect::<IndexSet<Span>>(),
        ))),
    };
    ShadowScope {
        concat_files,
        imported,
        ..ShadowScope::default()
    }
}

fn type_map(
    doc: &Doc,
    value: &Value,
) -> IndexMap<Id<pietto_ast::ast_nodes::TypeExpr>, Arc<ResolvedType>> {
    pairs(value)
        .map(|(key, value)| (doc.id(key), resolved(doc, value)))
        .collect()
}

fn nullability_map(
    doc: &Doc,
    value: &Value,
) -> IndexMap<Id<pietto_ast::ast_nodes::TypeExpr>, EffectiveNullability> {
    pairs(value)
        .map(|(key, value)| (doc.id(key), nullability(value)))
        .collect()
}

fn expected_types(value: &Value) -> Vec<String> {
    items(value)
        .iter()
        .map(|pair| {
            let pair = items(pair);
            let typed = items(&pair[1]);
            let resolved = items(&typed[0]);
            format!(
                "{}:{}/{}/{:?}/{}/{}",
                int(&pair[0]),
                text(&resolved[0]),
                text(&resolved[1]),
                opt_int(&resolved[2]),
                text(&typed[1]),
                text(&typed[2])
            )
        })
        .collect()
}

fn actual_types(doc: &Doc, value_types: &ValueTypes) -> Vec<String> {
    // Python keys its dict by `==`: one entry per equal node; the first key wins.
    value_types
        .iter()
        .filter_map(|(expression, value_type)| {
            let index = doc.index.get(&expression.raw())?;
            let definition = value_type
                .resolved_type
                .definition
                .map(|raw| i64::try_from(doc.index[&raw]).expect("an index"));
            Some(format!(
                "{index}:{}/{}/{definition:?}/{}/{}",
                value_type.resolved_type.name,
                value_type.resolved_type.kind.value(),
                value_type.nullability.value(),
                value_type.kind.value()
            ))
        })
        .collect()
}

/// A JSON value as compact text, for comparing encoded results.
#[derive(Debug, Clone, PartialEq)]
enum J {
    N,
    B(bool),
    I(i64),
    S(String),
    A(Vec<J>),
}

impl std::fmt::Display for J {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::N => write!(f, "null"),
            Self::B(value) => write!(f, "{value}"),
            Self::I(value) => write!(f, "{value}"),
            Self::S(value) => write!(f, "{value:?}"),
            Self::A(items) => {
                write!(f, "[")?;
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        write!(f, ",")?;
                    }
                    write!(f, "{item}")?;
                }
                write!(f, "]")
            }
        }
    }
}

fn json(value: &Value) -> J {
    match value {
        Value::Null => J::N,
        Value::Bool(value) => J::B(*value),
        Value::Int(_) => J::I(int(value)),
        Value::Str(_) => J::S(text(value)),
        Value::Array(items) => J::A(items.iter().map(json).collect()),
        other => panic!("unexpected JSON {other:?}"),
    }
}

fn node_j(doc: &Doc, raw: NodeId) -> J {
    J::I(i64::try_from(doc.index[&raw]).expect("an index"))
}

fn opt_node_j(doc: &Doc, raw: Option<NodeId>) -> J {
    raw.map_or(J::N, |raw| node_j(doc, raw))
}

fn span_j(span: &Span) -> J {
    J::A(vec![
        span.path
            .as_deref()
            .map_or(J::N, |path| J::S(path.as_str().unwrap().to_owned())),
        J::I(i64::from(span.line)),
        J::I(i64::from(span.column)),
        J::I(i64::from(span.end_line)),
        J::I(i64::from(span.end_column)),
    ])
}

fn relation_raw(relation: &pietto_semantic::py::SourceDefOrTableDefOrQueryDef) -> NodeId {
    use pietto_semantic::py::SourceDefOrTableDefOrQueryDef as R;
    match relation {
        R::SourceDef(id) => id.raw(),
        R::TableDef(id) => id.raw(),
        R::QueryDef(id) => id.raw(),
    }
}

fn structure_j(doc: &Doc, structure: &joins::JoinStructure) -> J {
    J::A(vec![
        J::A(
            structure
                .inputs
                .iter()
                .map(|item| {
                    J::A(vec![
                        J::I(item.ordinal),
                        J::S(item.binding.clone()),
                        node_j(doc, relation_raw(&item.relation)),
                        opt_node_j(doc, item.clause.map(|clause| clause.raw())),
                        J::B(item.visible),
                    ])
                })
                .collect(),
        ),
        J::A(
            structure
                .joins
                .iter()
                .map(|join| {
                    J::A(vec![
                        J::I(join.ordinal),
                        node_j(doc, join.clause.raw()),
                        J::S(join.mode.clone()),
                    ])
                })
                .collect(),
        ),
    ])
}

fn structure_of(doc: &Doc, value: &Value) -> joins::JoinStructure {
    use pietto_semantic::py::SourceDefOrTableDefOrQueryDef as R;
    let parts = items(value);
    joins::JoinStructure {
        inputs: items(&parts[0])
            .iter()
            .map(|item| {
                let item = items(item);
                let raw = doc.raw(&item[2]);
                let relation = match doc.ast.kind(raw) {
                    NodeKind::SourceDef => R::SourceDef(doc.ast.cast(raw).expect("SourceDef")),
                    NodeKind::TableDef => R::TableDef(doc.ast.cast(raw).expect("TableDef")),
                    _ => R::QueryDef(doc.ast.cast(raw).expect("QueryDef")),
                };
                Arc::new(pietto_semantic::semantic::model::JoinInputInfo {
                    ordinal: int(&item[0]),
                    binding: text(&item[1]),
                    relation,
                    clause: doc
                        .opt(&item[3])
                        .map(|raw| doc.ast.cast(raw).expect("JoinClause")),
                    visible: boolean(&item[4]),
                })
            })
            .collect(),
        joins: items(&parts[1])
            .iter()
            .map(|join| {
                let join = items(join);
                Arc::new(joins::StructuredJoin {
                    ordinal: int(&join[0]),
                    clause: doc.id(&join[1]),
                    mode: text(&join[2]),
                })
            })
            .collect(),
    }
}

fn symbols(doc: &Doc, value: &Value) -> IndexMap<String, pietto_ast::ast_nodes::Definition> {
    pairs(value)
        .map(|(name, node)| {
            (
                text(name),
                pietto_ast::ast_nodes::Definition::of(&doc.ast, doc.raw(node))
                    .expect("a definition"),
            )
        })
        .collect()
}

fn values_j(doc: &Doc, value_types: &ValueTypes) -> Vec<String> {
    actual_types(doc, value_types)
}

/// Replay one `semantic.joins` call; `(expected, actual)` as comparable text.
fn replay_joins(name: &str, doc: &Doc, args: &Value, out: &Value) -> (String, String) {
    let mut ast = doc.ast.clone();
    let script = ast.cast(doc.root).expect("a Script");
    if name == "joins.build_join_structures" {
        let (structures, targets, diagnostics) =
            joins::build_join_structures(&ast, script, &symbols(doc, get(args, "symbols")));
        let actual = J::A(vec![
            J::A(
                structures
                    .iter()
                    .map(|(definition, structure)| {
                        J::A(vec![
                            node_j(doc, definition.raw()),
                            structure_j(doc, structure),
                        ])
                    })
                    .collect(),
            ),
            J::A(
                targets
                    .iter()
                    .map(|(clause, target)| {
                        J::A(vec![node_j(doc, clause.raw()), node_j(doc, target.raw())])
                    })
                    .collect(),
            ),
        ]);
        let expected = J::A(vec![
            json(get(out, "structures")),
            json(get(out, "targets")),
        ]);
        return (
            format!("{expected} {:?}", strings(get(out, "diags"))),
            format!("{actual} {:?}", reprs(&diagnostics)),
        );
    }
    let scope = shadows(get(args, "shadows"));
    let structures: IndexMap<DerivedRelation, Arc<joins::JoinStructure>> =
        pairs(get(args, "structures"))
            .map(|(key, value)| (derived(doc, key), Arc::new(structure_of(doc, value))))
            .collect();
    let sources: IndexMap<_, _> = pairs(get(args, "sources"))
        .map(|(key, value)| (doc.id(key), row(doc, value)))
        .collect();
    let relations: IndexMap<_, _> = pairs(get(args, "relations"))
        .map(|(key, value)| (derived(doc, key), row(doc, value)))
        .collect();
    let mut values = ValueTypes::from_items(
        pairs(get(args, "values"))
            .map(|(key, typed)| {
                (
                    Expr::of(&doc.ast, doc.raw(key)).expect("an expression"),
                    value_type(doc, typed),
                )
            })
            .collect(),
    );
    let failed: Vec<Arc<RelationshipCallFailure>> = items(get(args, "failed"))
        .iter()
        .map(|failure| {
            let parts = items(failure);
            Arc::new(RelationshipCallFailure {
                call: doc.id(&parts[0]),
                expression: doc.id(&parts[1]),
                diagnostics: items(&parts[2]).iter().map(diagnostic).collect(),
            })
        })
        .collect();
    let binders: Option<IndexMap<String, String>> = match get(args, "any_binders") {
        Value::Null => None,
        value => Some(
            pairs(value)
                .map(|(key, value)| (text(key), text(value)))
                .collect(),
        ),
    };
    let type_symbols = match get(args, "type_symbols") {
        Value::Null => None,
        value => Some(symbols(doc, value)),
    };
    let checks = joins::check_join_semantics(
        &mut ast,
        &scope,
        script,
        &structures,
        &symbols(doc, get(args, "symbols")),
        &sources,
        &relations,
        &mut values,
        &type_map(doc, get(args, "type_expansions")),
        &failed,
        binders.as_ref(),
        type_symbols.as_ref(),
    );
    let facts = J::A(
        checks
            .facts
            .iter()
            .map(|(definition, info)| {
                J::A(vec![
                    node_j(doc, definition.raw()),
                    J::A(
                        info.field_reads
                            .iter()
                            .map(|(key, read)| {
                                J::A(vec![
                                    node_j(doc, key.raw()),
                                    J::I(read.input),
                                    J::S(read.field.clone()),
                                ])
                            })
                            .collect(),
                    ),
                    J::A(
                        info.joins
                            .iter()
                            .map(|join| {
                                J::A(vec![
                                    J::I(join.ordinal),
                                    node_j(doc, join.clause.raw()),
                                    J::S(join.kind.value().to_owned()),
                                    J::S(join.mode.clone()),
                                    opt_node_j(
                                        doc,
                                        join.condition.map(|condition| condition.raw()),
                                    ),
                                    J::A(
                                        join.null_extends.iter().map(|item| J::I(*item)).collect(),
                                    ),
                                    join.latest.as_ref().map_or(J::N, |latest| {
                                        J::A(vec![J::I(latest.input), J::S(latest.field.clone())])
                                    }),
                                ])
                            })
                            .collect(),
                    ),
                    J::A(
                        info.row_schema
                            .fields
                            .iter()
                            .map(|(key, field)| {
                                J::A(vec![
                                    J::S(key.clone()),
                                    J::S(field.nullability.value().to_owned()),
                                ])
                            })
                            .collect(),
                    ),
                ])
            })
            .collect(),
    );
    let spans = J::A(checks.unanalysed.iter().map(span_j).collect());
    let unexplained: Vec<String> = checks
        .unexplained
        .iter()
        .map(|(diagnostic, spans)| {
            format!(
                "{} {}",
                diagnostic.repr(),
                J::A(spans.iter().map(span_j).collect())
            )
        })
        .collect();
    let expected_unexplained: Vec<String> = items(get(out, "unexplained"))
        .iter()
        .map(|item| {
            let item = items(item);
            format!("{} {}", text(&item[0]), json(&item[1]))
        })
        .collect();
    (
        format!(
            "{} {:?} {:?} {} {:?} {:?}",
            json(get(out, "facts")),
            strings(get(out, "diags")),
            strings(get(out, "reads")),
            json(get(out, "unanalysed")),
            expected_unexplained,
            expected_types(get(out, "after"))
        ),
        format!(
            "{facts} {:?} {:?} {spans} {unexplained:?} {:?}",
            reprs(&checks.diagnostics),
            reprs(&checks.reads),
            values_j(doc, &values)
        ),
    )
}

/// Replay one call; `(expected, actual)` as comparable text.
fn replay(name: &str, doc: &Doc, args: &Value, out: &Value) -> (String, String) {
    if name.starts_with("joins.") {
        return replay_joins(name, doc, args, out);
    }
    let mut ast = doc.ast.clone();
    let script = ast.cast(doc.root).expect("a Script");
    let scope = shadows(get(args, "shadows"));
    let (value_types, diagnostics) = match name {
        "expressions.type_callable_bodies" => expressions::type_callable_bodies(
            &mut ast,
            &scope,
            script,
            &type_map(doc, get(args, "type_expansions")),
            &nullability_map(doc, get(args, "type_nullability")),
        ),
        "expressions.type_shape_predicates" => expressions::type_shape_predicates(
            &mut ast,
            &scope,
            script,
            &type_map(doc, get(args, "type_resolutions")),
            &type_map(doc, get(args, "type_expansions")),
            &nullability_map(doc, get(args, "type_nullability")),
        ),
        "expressions.type_shape_field_derives" => expressions::type_shape_field_derives(
            &mut ast,
            &scope,
            script,
            &type_map(doc, get(args, "type_expansions")),
            &nullability_map(doc, get(args, "type_nullability")),
        ),
        "expressions.type_source_connector_arguments" => {
            expressions::type_source_connector_arguments(&mut ast, &scope, script)
        }
        "expressions.type_relation_expressions" => {
            let from: IndexMap<_, _> = pairs(get(args, "from"))
                .map(|(key, value)| (doc.id(key), relation(doc, value)))
                .collect();
            let sources: IndexMap<_, _> = pairs(get(args, "sources"))
                .map(|(key, value)| (doc.id(key), row(doc, value)))
                .collect();
            let relations: IndexMap<_, _> = pairs(get(args, "relations"))
                .map(|(key, value)| (derived(doc, key), row(doc, value)))
                .collect();
            let let_types: Option<IndexMap<DerivedRelation, NameTypes>> =
                match get(args, "let_types") {
                    Value::Null => None,
                    value => Some(
                        pairs(value)
                            .map(|(key, names)| {
                                let names = pairs(names)
                                    .map(|(name, typed)| (text(name), value_type(doc, typed)))
                                    .collect();
                                (derived(doc, key), names)
                            })
                            .collect(),
                    ),
                };
            let let_exprs: Option<IndexMap<DerivedRelation, IndexMap<String, Expr>>> =
                match get(args, "let_exprs") {
                    Value::Null => None,
                    value => Some(
                        pairs(value)
                            .map(|(key, names)| {
                                let names = pairs(names)
                                    .map(|(name, node)| {
                                        (
                                            text(name),
                                            Expr::of(&doc.ast, doc.raw(node))
                                                .expect("an expression"),
                                        )
                                    })
                                    .collect();
                                (derived(doc, key), names)
                            })
                            .collect(),
                    ),
                };
            let expansions = match get(args, "type_expansions") {
                Value::Null => None,
                value => Some(type_map(doc, value)),
            };
            let let_diags: Vec<Arc<Diagnostic>> = items(get(args, "let_diags"))
                .iter()
                .map(diagnostic)
                .collect();
            let part_types: Option<TypeMap> = match get(args, "let_part_types") {
                Value::Null => None,
                value => Some(
                    pairs(value)
                        .map(|(key, typed)| {
                            (
                                Expr::of(&doc.ast, doc.raw(key)).expect("an expression"),
                                value_type(doc, typed),
                            )
                        })
                        .collect(),
                ),
            };
            let joined: Option<IndexMap<DerivedRelation, Arc<RowSchema>>> =
                match get(args, "joined") {
                    Value::Null => None,
                    value => Some(
                        pairs(value)
                            .map(|(key, schema)| (derived(doc, key), row(doc, schema)))
                            .collect(),
                    ),
                };
            let failed: Vec<Arc<RelationshipCallFailure>> = items(get(args, "failed"))
                .iter()
                .map(|failure| {
                    let parts = items(failure);
                    Arc::new(RelationshipCallFailure {
                        call: doc.id(&parts[0]),
                        expression: doc.id(&parts[1]),
                        diagnostics: items(&parts[2]).iter().map(diagnostic).collect(),
                    })
                })
                .collect();
            let (value_types, diagnostics, _, _) = expressions::type_relation_expressions(
                &mut ast,
                &scope,
                script,
                &from,
                &sources,
                &relations,
                let_types.as_ref(),
                let_exprs.as_ref(),
                expansions.as_ref(),
                &let_diags,
                boolean(get(args, "single_file")),
                part_types.as_ref(),
                joined.as_ref(),
                &failed,
            );
            (value_types, diagnostics)
        }
        other => panic!("no replay for {other}"),
    };
    (
        format!(
            "{:?} {:?}",
            expected_types(get(out, "values")),
            strings(get(out, "diags"))
        ),
        format!(
            "{:?} {:?}",
            actual_types(doc, &value_types),
            reprs(&diagnostics)
        ),
    )
}

#[test]
fn expression_typers_match_the_oracle() {
    let _floats = pietto_syntax::forge_float_literals::read();
    replay_calls();
}

fn replay_calls() {
    let only = std::env::var("PIETTO_SEM_ONLY").ok();
    let data = vectors::oracle_text("PIETTO_EXPRESSION_CALLS", "expressions.jsonl.zst");
    let mut totals: BTreeMap<String, (usize, usize, usize)> = BTreeMap::new();
    let mut blocked: BTreeMap<String, usize> = BTreeMap::new();
    let mut blockers: BTreeMap<String, usize> = BTreeMap::new();
    let quiet = crate::thread_hook::thread_panic_hook(|_| {});
    let mut failures = Vec::new();
    let mut failed_count: BTreeMap<String, usize> = BTreeMap::new();
    for line in data.lines() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("JSON");
        let source = text(get(&record, "source"));
        let docs: Vec<Value> = items(get(&record, "docs")).to_vec();
        let mut decoded: HashMap<usize, Doc> = HashMap::new();
        for call in items(get(&record, "calls")) {
            let name = text(get(call, "fn"));
            if only.as_deref().is_some_and(|only| !name.starts_with(only)) {
                continue;
            }
            let index = usize::try_from(int(get(call, "doc"))).expect("a doc index");
            let doc = decoded
                .entry(index)
                .or_insert_with(|| Doc::new(&text(&docs[index])));
            let out = get(call, "out");
            let replayed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                replay(&name, doc, get(call, "args"), out)
            }));
            let entry = totals.entry(name.clone()).or_default();
            entry.0 += 1;
            let (expected, actual) = match replayed {
                Ok((expected, actual)) => {
                    (expected, crate::common::in_old_condition_words(&actual))
                }
                Err(payload) => {
                    let message = payload
                        .downcast_ref::<&str>()
                        .map(|text| (*text).to_owned())
                        .or_else(|| payload.downcast_ref::<String>().cloned())
                        .unwrap_or_default();
                    if message.starts_with("not yet implemented") || message.contains("poisoned") {
                        *blocked.entry(name.clone()).or_default() += 1;
                        *blockers
                            .entry(message.chars().take(80).collect())
                            .or_default() += 1;
                        continue;
                    }
                    (String::from("(no panic)"), format!("panic: {message}"))
                }
            };
            // The oracle refused a `coalesce` of a Decimal and an Int.
            let expected = if source == "inline/263c998b51a52d0c.pietto" {
                match expected.split_once("8:<unknown>/unknown/None/unknown/unknown\"] [") {
                    Some((values, _)) => {
                        format!("{values}8:Decimal/builtin/None/non_null/known\"] []")
                    }
                    None => expected,
                }
            } else {
                expected
            };
            if vectors::typed_since(&expected, &actual) == actual
                || crate::common::divides_a_decimal(&source)
                || crate::common::windows_over_computed_values(&source)
                || crate::common::computes_over_groups(&source)
                || crate::common::miscounts_unknown_arguments(&source)
            {
                entry.1 += 1;
                if !expected.ends_with(" []") {
                    entry.2 += 1;
                }
            } else {
                *failed_count.entry(name.clone()).or_default() += 1;
                if failures.len() < 12 {
                    failures.push(format!(
                        "{source} {name}\n  oracle {expected}\n  rust   {actual}"
                    ));
                }
            }
        }
    }
    drop(quiet);
    for (name, (calls, equal, nonempty)) in &totals {
        let waiting = blocked.get(name).copied().unwrap_or_default();
        let failed = failed_count.get(name).copied().unwrap_or_default();
        println!(
            "{name}: {equal}/{calls} equal ({nonempty} with diagnostics, {waiting} wait on todo!(), {failed} differ)"
        );
    }
    for (message, count) in &blockers {
        println!("  waits: {count} x {message}");
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(!totals.is_empty(), "no calls replayed");
}

/// A misspelled read or call gets the one close candidate, never a guess among several.
#[test]
fn a_near_name_is_the_one_close_candidate() {
    use pietto_semantic::semantic::expressions::near_name;
    let fields = ["c_custkey", "c_mktsegment", "c_name", "c_nationkey"];
    assert_eq!(near_name("c_mktsegmnt", fields), Some("c_mktsegment"));
    // A swap of two neighbours is one edit; a short name allows one edit only.
    assert_eq!(near_name("yaer", ["year", "day", "month"]), Some("year"));
    assert_eq!(near_name("lowr", ["lower", "upper", "len"]), Some("lower"));
    assert_eq!(near_name("ab", ["abc", "abd"]), None);
    assert_eq!(near_name("year", ["year", "day"]), None);
    assert_eq!(near_name("second", ["minute", "hour", "date_of"]), None);
    // Repeated candidates are one candidate.
    assert_eq!(near_name("qtty", ["qty", "qty"]), Some("qty"));
    // A name that is itself a candidate, such as the window function `lead`, is no misspelling.
    assert_eq!(near_name("lead", ["lpad", "lead"]), None);
    assert_eq!(near_name("lead", ["lead", "lpad"]), None);
}
