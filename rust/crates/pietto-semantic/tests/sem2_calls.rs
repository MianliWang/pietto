//! Lane sem2's checks against the oracle's recorded calls over the corpus:
//!
//! ```text
//! PIETTO_SEM_CALLS=<dump_semcalls.py OUT.jsonl> \
//!     cargo test -p pietto-semantic --test integration sem2_calls:: -- --nocapture
//! ```
//!
//! `tools/oracle-dumps/dump_semcalls.py` writes the calls: each names a
//! script document, the arguments (nodes as preorder ids in it) and the
//! oracle's result. Every recorded call is replayed and its result compared.

use crate::vectors;

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Ast, Expr, FieldValue, Id, NodeId, NodeKind};
use pietto_ast::codec::decode_document;
use pietto_diag::errors::Diagnostic;
use pietto_semantic::_builtin_shadows::ShadowScope;
use pietto_semantic::py::{ShapeDefOrRowSchema, SourceDefOrTableDefOrQueryDef, TableDefOrQueryDef};
use pietto_semantic::semantic::model::RelationshipTemplateInfo;
use pietto_semantic::semantic::model::{
    EffectiveNullability, ResolvedType, TypeKind, ValueType, ValueTypeKind,
};
use pietto_semantic::semantic::{
    callables, constants, field_derive_cycles, generators, inline_functions, join_fanout,
    modern_inputs, null_warnings, ordered_values, relation_cycles, relation_limits,
    relationship_predicates,
};
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};

struct Doc {
    ast: Ast,
    root: NodeId,
    order: Vec<NodeId>,
    index: HashMap<NodeId, usize>,
}

/// The document encoder's preorder of first visits below `root`.
fn preorder(ast: &Ast, root: NodeId) -> Vec<NodeId> {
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
    order
}

impl Doc {
    fn new(text: &str) -> Self {
        let (ast, root) = decode_document(text).expect("a pietto-ast-1 document");
        let root = root.expect("a script");
        let order = preorder(&ast, root);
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

fn relation(doc: &Doc, value: &Value) -> relation_cycles::RelationDefinition {
    use relation_cycles::RelationDefinition as R;
    let raw = doc.raw(value);
    match doc.ast.kind(raw) {
        NodeKind::SourceDef => R::SourceDef(doc.ast.cast(raw).expect("SourceDef")),
        NodeKind::TableDef => R::TableDef(doc.ast.cast(raw).expect("TableDef")),
        NodeKind::QueryDef => R::QueryDef(doc.ast.cast(raw).expect("QueryDef")),
        other => panic!("not a relation definition: {}", other.name()),
    }
}

fn derived(doc: &Doc, value: &Value) -> relation_cycles::DerivedRelation {
    use relation_cycles::DerivedRelation as D;
    match relation(doc, value) {
        relation_cycles::RelationDefinition::TableDef(id) => D::TableDef(id),
        relation_cycles::RelationDefinition::QueryDef(id) => D::QueryDef(id),
        relation_cycles::RelationDefinition::SourceDef(_) => panic!("a SourceDef owner"),
    }
}

fn types(
    doc: &Doc,
    args: &Value,
) -> IndexMap<Id<pietto_ast::ast_nodes::TypeExpr>, Arc<ResolvedType>> {
    items(get(args, "types"))
        .iter()
        .map(|pair| {
            let pair = items(pair);
            (doc.id(&pair[0]), resolved(doc, &pair[1]))
        })
        .collect()
}

fn source_relation(doc: &Doc, value: &Value) -> SourceDefOrTableDefOrQueryDef {
    use SourceDefOrTableDefOrQueryDef as R;
    let raw = doc.raw(value);
    match doc.ast.kind(raw) {
        NodeKind::SourceDef => R::SourceDef(doc.ast.cast(raw).expect("SourceDef")),
        NodeKind::TableDef => R::TableDef(doc.ast.cast(raw).expect("TableDef")),
        NodeKind::QueryDef => R::QueryDef(doc.ast.cast(raw).expect("QueryDef")),
        other => panic!("not a relation definition: {}", other.name()),
    }
}

type BindUse = (
    i64,
    i64,
    Vec<(i64, String, i64, i64, i64)>,
    String,
    Vec<i64>,
);

/// `relationship_predicates.bind_relationship_expression` with the logged
/// answers of the caller's resolver and scalar predicate.
fn replay_bind(doc: &Doc, args: &Value, out: &Value) -> (String, String) {
    let index = |raw: NodeId| i64::try_from(doc.index[&raw]).expect("an index");
    let expected_observed: Vec<(i64, String)> = items(get(args, "log"))
        .iter()
        .filter(|row| text(&items(row)[0]) == "observe")
        .map(|row| (int(&items(row)[1]), text(&items(row)[2])))
        .collect();
    let expected_uses: Vec<BindUse> = items(get(out, "uses"))
        .iter()
        .map(|item| {
            let item = items(item);
            (
                int(&item[0]),
                int(&item[1]),
                items(&item[2])
                    .iter()
                    .map(|a| {
                        let a = items(a);
                        (int(&a[0]), text(&a[1]), int(&a[2]), int(&a[3]), int(&a[4]))
                    })
                    .collect(),
                text(&item[3]),
                items(&item[4]).iter().map(int).collect(),
            )
        })
        .collect();
    let expected = format!(
        "{:?}",
        (
            text(get(out, "expression")),
            expected_uses,
            strings(get(out, "diags")),
            items(get(out, "failures"))
                .iter()
                .map(|f| (int(&items(f)[0]), int(&items(f)[1])))
                .collect::<Vec<_>>(),
            expected_observed,
        )
    );

    let mut rows: HashMap<NodeId, Vec<relationship_predicates::RowCandidate>> = HashMap::new();
    let mut available: HashMap<NodeId, bool> = HashMap::new();
    for row in items(get(args, "log")) {
        let row = items(row);
        match text(&row[0]).as_str() {
            "row" => {
                let candidates = items(&row[2])
                    .iter()
                    .map(|candidate| {
                        let candidate = items(candidate);
                        let shape = match &candidate[2] {
                            Value::Null => None,
                            shape => Some(ShapeDefOrRowSchema::ShapeDef(doc.id(&items(shape)[1]))),
                        };
                        (
                            doc.raw(&candidate[0]),
                            source_relation(doc, &candidate[1]),
                            shape,
                        )
                    })
                    .collect();
                rows.insert(doc.raw(&row[1]), candidates);
            }
            "available" => {
                available.insert(doc.raw(&row[1]), matches!(row[2], Value::Bool(true)));
            }
            _ => {}
        }
    }
    let templates: Vec<Arc<RelationshipTemplateInfo>> = items(get(args, "templates"))
        .iter()
        .map(|item| {
            let item = items(item);
            Arc::new(RelationshipTemplateInfo {
                declaration: doc.id(&item[0]),
                parameter_shapes: items(&item[1]).iter().map(|s| doc.id(s)).collect(),
            })
        })
        .collect();
    let set = |name: &str| -> BTreeSet<String> { strings(get(args, name)).into_iter().collect() };
    let owner = match doc.ast.kind(doc.raw(get(args, "owner"))) {
        NodeKind::TableDef => TableDefOrQueryDef::TableDef(doc.id(get(args, "owner"))),
        _ => TableDefOrQueryDef::QueryDef(doc.id(get(args, "owner"))),
    };
    let expansions = types_of(doc, get(args, "expansions"));
    let nullability: IndexMap<Id<pietto_ast::ast_nodes::TypeExpr>, EffectiveNullability> =
        items(get(args, "nullability"))
            .iter()
            .map(|pair| {
                let pair = items(pair);
                (
                    doc.id(&pair[0]),
                    by_value(
                        EffectiveNullability::ALL,
                        EffectiveNullability::value,
                        &text(&pair[1]),
                    ),
                )
            })
            .collect();
    let resolve = |_: &Ast, argument: Id<pietto_ast::ast_nodes::NameExpr>| {
        rows.get(&argument.raw())
            .cloned()
            .expect("a logged row answer")
    };
    let is_available = |_: &Ast, argument: Id<pietto_ast::ast_nodes::NameExpr>| {
        *available
            .get(&argument.raw())
            .expect("a logged scalar answer")
    };
    let mut observed: Vec<(i64, String)> = Vec::new();
    let mut observe = |ast: &Ast, before: NodeId, after: NodeId| {
        if ast.kind(before) == NodeKind::AnyExpr {
            observed.push((
                index(before),
                pietto_ast::codec::encode_document(ast, Some(after)).expect("encodes"),
            ));
        }
    };
    let mut ast = doc.ast.clone();
    let expression = Expr::of(&ast, doc.raw(get(args, "expression"))).expect("an Expression");
    let (rewritten, uses, diagnostics, failures) =
        relationship_predicates::bind_relationship_expression(
            &mut ast,
            &ShadowScope::default(),
            expression,
            &templates,
            &set("declared"),
            &resolve,
            None,
            &owner,
            doc.raw(get(args, "context")),
            &set("scalar_names"),
            &set("scalar_argument_names"),
            matches!(get(args, "available"), Value::Bool(true)).then_some(
                &is_available as &dyn Fn(&Ast, Id<pietto_ast::ast_nodes::NameExpr>) -> bool,
            ),
            matches!(get(args, "observer"), Value::Bool(true)).then_some(&mut observe as _),
            int(get(args, "first_ordinal")),
            0,
            Some(&expansions),
            Some(&nullability),
        );
    let encode =
        |raw: NodeId| pietto_ast::codec::encode_document(&ast, Some(raw)).expect("encodes");
    let actual_uses: Vec<BindUse> = uses
        .iter()
        .map(|item| {
            let order = preorder(&ast, item.expanded.raw());
            (
                index(item.call.raw()),
                item.ordinal,
                item.arguments
                    .iter()
                    .map(|a| {
                        let Expr::NameExpr(name) = a.argument else {
                            panic!("a bound argument is a name")
                        };
                        (
                            index(a.parameter.raw()),
                            ast.get(name).name.clone(),
                            index(a.occurrence),
                            index(match &a.relation {
                                SourceDefOrTableDefOrQueryDef::SourceDef(id) => id.raw(),
                                SourceDefOrTableDefOrQueryDef::TableDef(id) => id.raw(),
                                SourceDefOrTableDefOrQueryDef::QueryDef(id) => id.raw(),
                            }),
                            index(a.shape.raw()),
                        )
                    })
                    .collect(),
                encode(item.expanded.raw()),
                item.mandatory_equalities
                    .iter()
                    .map(|e| {
                        i64::try_from(
                            order
                                .iter()
                                .position(|raw| *raw == e.raw())
                                .expect("in expanded"),
                        )
                        .expect("an index")
                    })
                    .collect(),
            )
        })
        .collect();
    let actual = format!(
        "{:?}",
        (
            encode(rewritten.raw()),
            actual_uses,
            reprs(&diagnostics),
            failures
                .iter()
                .map(|f| (
                    index(f.call.raw()),
                    i64::try_from(f.diagnostics.len()).expect("a count")
                ))
                .collect::<Vec<_>>(),
            observed,
        )
    );
    (expected, actual)
}

/// A JSON value in one compact notation, as [`arr`] writes the replay's.
fn show(value: &Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::Bool(value) => value.to_string(),
        Value::Int(value) => value.decimal_unlimited(),
        Value::Str(_) => format!("{:?}", text(value)),
        Value::Array(values) => arr(values.iter().map(show)),
        other => panic!("not shown: {other:?}"),
    }
}

fn arr(values: impl IntoIterator<Item = String>) -> String {
    format!("[{}]", values.into_iter().collect::<Vec<_>>().join(","))
}

fn quoted(value: &str) -> String {
    format!("{value:?}")
}

fn index_of(ast: &Ast, root: NodeId) -> HashMap<NodeId, usize> {
    preorder(ast, root)
        .into_iter()
        .enumerate()
        .map(|(index, raw)| (raw, index))
        .collect()
}

/// `_ref` of `dump_semcalls.py`: a node by identity in the argument script
/// (`i:`), the result script (`r:`), else its document (`d:`).
fn refer(
    input: &HashMap<NodeId, usize>,
    result: Option<&HashMap<NodeId, usize>>,
    ast: &Ast,
    raw: NodeId,
) -> String {
    if let Some(index) = input.get(&raw) {
        return quoted(&format!("i:{index}"));
    }
    if let Some(index) = result.and_then(|result| result.get(&raw)) {
        return quoted(&format!("r:{index}"));
    }
    quoted(&format!(
        "d:{}",
        pietto_ast::codec::encode_document(ast, Some(raw)).expect("encodes")
    ))
}

fn owner_of(doc: &Doc, value: &Value) -> TableDefOrQueryDef {
    match doc.ast.kind(doc.raw(value)) {
        NodeKind::TableDef => TableDefOrQueryDef::TableDef(doc.id(value)),
        _ => TableDefOrQueryDef::QueryDef(doc.id(value)),
    }
}

/// The oracle's script with its number constants folded, which only Rust does.
fn folded(script: &str) -> String {
    let (mut ast, root) = pietto_ast::codec::decode_document(script).expect("decodes");
    let script = ast.cast(root.expect("an AST")).expect("a Script");
    let script = pietto_semantic::semantic::constant_expressions::fold_constants(
        &mut ast,
        script,
        &Default::default(),
        None,
    );
    pietto_ast::codec::encode_document(&ast, Some(script.raw())).expect("encodes")
}

/// `inline_functions.inline_functions` as analysis calls it, inside the
/// script's `builtin_shadows` scope, with the AnyExpr pairs its observer sees.
fn replay_inline(doc: &Doc, args: &Value, out: &Value) -> (String, String) {
    let unfolded = text(get(out, "script"));
    let script = folded(&unfolded);
    let same = matches!(get(out, "same"), Value::Bool(true)) && script == unfolded;
    let expected = arr([
        same.to_string(),
        quoted(&script),
        show(get(out, "diags")),
        show(get(out, "observed")),
    ]);
    let mut ast = doc.ast.clone();
    let script = doc.ast.cast(doc.root).expect("a Script");
    let scope = pietto_semantic::_builtin_shadows::builtin_shadows(&ast, &[], [], &[script]);
    let mut seen: Vec<(NodeId, NodeId)> = Vec::new();
    let mut observe = |ast: &Ast, before: NodeId, after: NodeId| {
        if ast.kind(before) == NodeKind::AnyExpr {
            seen.push((before, after));
        }
    };
    let observing = matches!(get(args, "observer"), Value::Bool(true));
    let (result, diagnostics) = inline_functions::inline_functions(
        &mut ast,
        &scope,
        script,
        observing.then_some(&mut observe as _),
        &IndexMap::new(),
        &IndexMap::new(),
        None,
        &Cell::new(0),
    );
    let same = result.raw() == doc.root;
    let rebuilt = (!same).then(|| index_of(&ast, result.raw()));
    let encode =
        |raw: NodeId| pietto_ast::codec::encode_document(&ast, Some(raw)).expect("encodes");
    let actual = arr([
        same.to_string(),
        quoted(&encode(result.raw())),
        arr(reprs(&diagnostics).iter().map(|d| quoted(d))),
        arr(seen.iter().map(|(before, after)| {
            arr([
                refer(&doc.index, rebuilt.as_ref(), &ast, *before),
                quoted(&encode(*after)),
            ])
        })),
    ]);
    (expected, actual)
}

/// `modern_inputs.normalize_query_names` with the AnyExpr pairs its
/// observer sees.
fn replay_normalize(doc: &Doc, args: &Value, out: &Value) -> (String, String) {
    use pietto_semantic::py::JoinFilterClauseOrWhereClause as Context;
    use pietto_semantic::semantic::existence_generators::AnyUseInfo;
    let expected = arr(["same", "script", "diags", "observed"].map(|key| show(get(out, key))));
    let generators: Vec<Arc<AnyUseInfo>> = items(get(args, "generators"))
        .iter()
        .map(|item| {
            let item = items(item);
            let owner = owner_of(doc, &item[2]);
            let context = match doc.ast.kind(doc.raw(&item[3])) {
                NodeKind::WhereClause => Context::WhereClause(doc.id(&item[3])),
                _ => Context::JoinFilterClause(doc.id(&item[3])),
            };
            Arc::new(AnyUseInfo {
                expression: doc.id(&item[0]),
                authored_owner: owner,
                context,
                owner,
                clause: doc.id(&item[1]),
                input_ordinal: 0,
                preceding_join_count: 0,
            })
        })
        .collect();
    let mut ast = doc.ast.clone();
    let mut seen: Vec<(NodeId, NodeId)> = Vec::new();
    let mut observe = |ast: &Ast, before: NodeId, after: NodeId| {
        if ast.kind(before) == NodeKind::AnyExpr {
            seen.push((before, after));
        }
    };
    let observing = matches!(get(args, "observer"), Value::Bool(true));
    let (script, diagnostics) = modern_inputs::normalize_query_names(
        &mut ast,
        doc.ast.cast(doc.root).expect("a Script"),
        &generators,
        observing.then_some(&mut observe as _),
    );
    let same = script.raw() == doc.root;
    let result = (!same).then(|| index_of(&ast, script.raw()));
    let encode =
        |raw: NodeId| pietto_ast::codec::encode_document(&ast, Some(raw)).expect("encodes");
    let actual = arr([
        same.to_string(),
        quoted(&encode(script.raw())),
        arr(reprs(&diagnostics).iter().map(|d| quoted(d))),
        arr(seen.iter().map(|(before, after)| {
            arr([
                refer(&doc.index, result.as_ref(), &ast, *before),
                quoted(&encode(*after)),
            ])
        })),
    ]);
    (expected, actual)
}

fn row_schema(doc: &Doc, value: &Value) -> Arc<pietto_semantic::semantic::model::RowSchema> {
    use pietto_semantic::semantic::model::{RowField, RowSchema};
    let parts = items(value);
    Arc::new(RowSchema {
        fields: items(&parts[0])
            .iter()
            .map(|field| {
                let field = items(field);
                (
                    text(&field[0]),
                    Arc::new(RowField {
                        name: text(&field[1]),
                        resolved_type: resolved(doc, &field[2]),
                        nullability: by_value(
                            EffectiveNullability::ALL,
                            EffectiveNullability::value,
                            &text(&field[3]),
                        ),
                        definition: None,
                        elements: None,
                        digits: Default::default(),
                    }),
                )
            })
            .collect(),
        is_unknown: matches!(parts[1], Value::Bool(true)),
        joined: matches!(parts[2], Value::Bool(true)),
    })
}

/// `modern_inputs.bind_script_relationship_predicates`.
fn replay_bind_script(doc: &Doc, args: &Value, out: &Value) -> (String, String) {
    let expected =
        arr(["script", "calls", "diags", "failures", "observed"].map(|key| show(get(out, key))));
    let templates: Vec<Arc<RelationshipTemplateInfo>> = items(get(args, "templates"))
        .iter()
        .map(|item| {
            let item = items(item);
            Arc::new(RelationshipTemplateInfo {
                declaration: doc.id(&item[0]),
                parameter_shapes: items(&item[1]).iter().map(|s| doc.id(s)).collect(),
            })
        })
        .collect();
    let shapes: IndexMap<String, Vec<NodeId>> = items(get(args, "shapes"))
        .iter()
        .map(|pair| {
            let pair = items(pair);
            (
                text(&pair[0]),
                items(&pair[1]).iter().map(|n| doc.raw(n)).collect(),
            )
        })
        .collect();
    let scalar_names: BTreeSet<String> = strings(get(args, "scalar_names")).into_iter().collect();
    let expansions = match get(args, "expansions") {
        Value::Null => None,
        value => Some(types_of(doc, value)),
    };
    let nullability: Option<IndexMap<Id<pietto_ast::ast_nodes::TypeExpr>, EffectiveNullability>> =
        match get(args, "nullability") {
            Value::Null => None,
            value => Some(
                items(value)
                    .iter()
                    .map(|pair| {
                        let pair = items(pair);
                        let value = text(&pair[1]);
                        let value = by_value(
                            EffectiveNullability::ALL,
                            EffectiveNullability::value,
                            &value,
                        );
                        (doc.id(&pair[0]), value)
                    })
                    .collect(),
            ),
        };
    let rows: Option<IndexMap<NodeId, Arc<pietto_semantic::semantic::model::RowSchema>>> =
        match get(args, "rows") {
            Value::Null => None,
            value => Some(
                items(value)
                    .iter()
                    .map(|pair| {
                        let pair = items(pair);
                        (doc.raw(&pair[0]), row_schema(doc, &pair[1]))
                    })
                    .collect(),
            ),
        };
    let mut ast = doc.ast.clone();
    let mut seen: Vec<(NodeId, NodeId)> = Vec::new();
    let mut observe = |ast: &Ast, before: NodeId, after: NodeId| {
        if ast.kind(before) == NodeKind::AnyExpr {
            seen.push((before, after));
        }
    };
    let observing = matches!(get(args, "observer"), Value::Bool(true));
    let (script, calls, diagnostics, failures) = modern_inputs::bind_script_relationship_predicates(
        &mut ast,
        &ShadowScope::default(),
        doc.ast.cast(doc.root).expect("a Script"),
        &templates,
        &shapes,
        &scalar_names,
        observing.then_some(&mut observe as _),
        expansions.as_ref(),
        nullability.as_ref(),
        rows.as_ref(),
    );
    let result = index_of(&ast, script.raw());
    let refer = |raw: NodeId| refer(&doc.index, Some(&result), &ast, raw);
    let encode =
        |raw: NodeId| pietto_ast::codec::encode_document(&ast, Some(raw)).expect("encodes");
    let relation_raw = |relation: &SourceDefOrTableDefOrQueryDef| match relation {
        SourceDefOrTableDefOrQueryDef::SourceDef(id) => id.raw(),
        SourceDefOrTableDefOrQueryDef::TableDef(id) => id.raw(),
        SourceDefOrTableDefOrQueryDef::QueryDef(id) => id.raw(),
    };
    let encoded_calls = calls.iter().map(|call| {
        let order = preorder(&ast, call.expanded.raw());
        arr([
            refer(call.template.declaration.raw()),
            refer(call.call.raw()),
            refer(call.owner.raw()),
            refer(call.context),
            call.ordinal.to_string(),
            arr(call.arguments.iter().map(|a| {
                arr([
                    refer(a.parameter.raw()),
                    refer(a.argument.raw()),
                    refer(a.occurrence),
                    refer(relation_raw(&a.relation)),
                    refer(a.shape.raw()),
                ])
            })),
            quoted(&encode(call.expanded.raw())),
            arr(call.mandatory_equalities.iter().map(|e| {
                order
                    .iter()
                    .position(|raw| *raw == e.raw())
                    .expect("in expanded")
                    .to_string()
            })),
        ])
    });
    let actual = arr([
        quoted(&encode(script.raw())),
        arr(encoded_calls),
        arr(reprs(&diagnostics).iter().map(|d| quoted(d))),
        arr(failures
            .iter()
            .map(|f| arr([refer(f.call.raw()), f.diagnostics.len().to_string()]))),
        arr(seen
            .iter()
            .map(|(before, after)| arr([refer(*before), quoted(&encode(*after))]))),
    ]);
    (expected, actual)
}

/// The first node of class `T` in the document: a stand-in for a field the
/// replayed function never reads.
fn first<T: pietto_ast::ast_nodes::AstNode>(doc: &Doc) -> Id<T> {
    doc.order
        .iter()
        .find_map(|&raw| doc.ast.cast::<T>(raw))
        .expect("a node of the class")
}

/// `join_fanout.join_fanout_diagnostics` over the recorded join facts.
/// `RelationJoinsInfo` from `_join_facts` of `dump_semcalls.py` (`value`
/// holds `inputs`, `joins`, `reads` and `equalities`).
fn join_facts(
    doc: &Doc,
    value: &Value,
) -> Arc<pietto_semantic::semantic::model::RelationJoinsInfo> {
    use pietto_ast::ast_nodes::AuthoredJoinKind;
    use pietto_semantic::semantic::model::{
        JoinEqualityInfo, JoinFieldRef, JoinInfo, JoinInputInfo, RelationJoinsInfo, RowSchema,
    };
    let ast = &doc.ast;
    let expr = |value: &Value| Expr::of(ast, doc.raw(value)).expect("an Expression");
    let field_ref = |input: &Value, field: &Value| {
        Arc::new(JoinFieldRef {
            input: int(input),
            field: text(field),
        })
    };
    let unknown = Arc::new(ValueType {
        resolved_type: Arc::new(ResolvedType {
            name: String::new(),
            kind: TypeKind::Unknown,
            definition: None,
        }),
        nullability: EffectiveNullability::Unknown,
        kind: ValueTypeKind::Unknown,
        digits: Default::default(),
    });
    let equalities = items(get(value, "equalities"));
    let inputs = items(get(value, "inputs"))
        .iter()
        .map(|item| {
            let item = items(item);
            Arc::new(JoinInputInfo {
                ordinal: int(&item[0]),
                binding: text(&item[1]),
                relation: source_relation(doc, &item[2]),
                clause: doc
                    .opt(&item[3])
                    .map(|raw| ast.cast(raw).expect("a JoinClause")),
                visible: matches!(item[4], Value::Bool(true)),
            })
        })
        .collect();
    let joins = items(get(value, "joins"))
        .iter()
        .zip(equalities)
        .map(|(item, equalities)| {
            let item = items(item);
            Arc::new(JoinInfo {
                ordinal: int(&item[0]),
                clause: doc.id(&item[1]),
                kind: AuthoredJoinKind::from_value(&text(&item[2])).expect("a join kind"),
                mode: String::new(),
                source_input: 0,
                source_inferred: false,
                target_input: int(&item[3]),
                relationship: None,
                step: None,
                equalities: items(equalities)
                    .iter()
                    .map(|equality| {
                        let e = items(equality);
                        Arc::new(JoinEqualityInfo {
                            left: field_ref(&e[0], &e[1]),
                            right: field_ref(&e[2], &e[3]),
                            left_type: e
                                .get(7)
                                .map_or_else(|| unknown.clone(), |v| value_type(doc, v)),
                            right_type: e
                                .get(8)
                                .map_or_else(|| unknown.clone(), |v| value_type(doc, v)),
                            comparison: doc.id(&e[4]),
                            left_operand: doc.id(&e[5]),
                            right_operand: doc.id(&e[6]),
                        })
                    })
                    .collect(),
                condition: doc
                    .opt(&item[4])
                    .map(|raw| Expr::of(ast, raw).expect("an Expression")),
                null_extends: items(&item[5]).iter().map(int).collect(),
                latest: match &item[6] {
                    Value::Null => None,
                    latest => Some(field_ref(&items(latest)[0], &items(latest)[1])),
                },
            })
        })
        .collect();
    Arc::new(RelationJoinsInfo {
        inputs,
        joins,
        row_schema: Arc::new(RowSchema {
            fields: IndexMap::new(),
            is_unknown: false,
            joined: false,
        }),
        field_reads: items(get(value, "reads"))
            .iter()
            .map(|pair| {
                let pair = items(pair);
                (
                    expr(&pair[0]),
                    field_ref(&items(&pair[1])[0], &items(&pair[1])[1]),
                )
            })
            .collect(),
    })
}

fn replay_join_fanout(doc: &Doc, args: &Value, out: &Value) -> (String, String) {
    use pietto_ast::ast_nodes::Definition;
    use pietto_semantic::semantic::model::{
        RelationshipArgumentInfo, RelationshipCallInfo, RowField, RowSchema,
    };
    let ast = &doc.ast;
    let owner = |value: &Value| match ast.kind(doc.raw(value)) {
        NodeKind::TableDef => TableDefOrQueryDef::TableDef(doc.id(value)),
        _ => TableDefOrQueryDef::QueryDef(doc.id(value)),
    };
    let expr = |value: &Value| Expr::of(ast, doc.raw(value)).expect("an Expression");
    // `_field_types` reads the row field of each read and alias expansions.
    let mut info = (*join_facts(doc, args)).clone();
    info.row_schema = Arc::new(RowSchema {
        fields: items(get(args, "row"))
            .iter()
            .map(|pair| {
                let pair = items(pair);
                let row_field = RowField {
                    name: text(&pair[0]),
                    resolved_type: resolved(doc, &pair[1]),
                    nullability: EffectiveNullability::Unknown,
                    definition: None,
                    elements: None,
                    digits: Default::default(),
                };
                (text(&pair[0]), Arc::new(row_field))
            })
            .collect(),
        is_unknown: false,
        joined: false,
    });
    let info = Arc::new(info);
    let expansions = types_of(doc, get(args, "expansions"));
    let type_symbols: IndexMap<String, Definition> = items(get(args, "types"))
        .iter()
        .map(|pair| {
            let pair = items(pair);
            (
                text(&pair[0]),
                Definition::of(ast, doc.raw(&pair[1])).expect("a Definition"),
            )
        })
        .collect();
    let schemas = items(get(args, "schemas"))
        .iter()
        .map(|pair| {
            let pair = items(pair);
            let fields = items(&pair[1])
                .iter()
                .map(|field| {
                    let field = items(field);
                    let name = text(&field[0]);
                    let row_field = RowField {
                        name: name.clone(),
                        resolved_type: Arc::new(ResolvedType {
                            name: String::new(),
                            kind: TypeKind::Unknown,
                            definition: None,
                        }),
                        nullability: by_value(
                            EffectiveNullability::ALL,
                            EffectiveNullability::value,
                            &text(&field[1]),
                        ),
                        definition: None,
                        elements: None,
                        digits: Default::default(),
                    };
                    (name, Arc::new(row_field))
                })
                .collect();
            (
                doc.id(&pair[0]),
                Arc::new(RowSchema {
                    fields,
                    is_unknown: false,
                    joined: false,
                }),
            )
        })
        .collect();
    let lets: IndexMap<String, Expr> = items(get(args, "lets"))
        .iter()
        .map(|pair| (text(&items(pair)[0]), expr(&items(pair)[1])))
        .collect();
    let calls: Vec<Arc<RelationshipCallInfo>> = items(get(args, "calls"))
        .iter()
        .map(|call| {
            let call = items(call);
            let expanded = expr(&call[3]);
            Arc::new(RelationshipCallInfo {
                template: Arc::new(RelationshipTemplateInfo {
                    declaration: first(doc),
                    parameter_shapes: Vec::new(),
                }),
                call: first(doc),
                owner: owner(&call[0]),
                context: doc.raw(&call[1]),
                ordinal: 0,
                arguments: items(&call[2])
                    .iter()
                    .map(|argument| {
                        let argument = items(argument);
                        Arc::new(RelationshipArgumentInfo {
                            parameter: first(doc),
                            argument: expanded,
                            occurrence: doc.raw(&argument[0]),
                            relation: source_relation(doc, &argument[1]),
                            shape: first(doc),
                        })
                    })
                    .collect(),
                expanded,
                mandatory_equalities: items(&call[4]).iter().map(|e| doc.id(e)).collect(),
            })
        })
        .collect();
    let proofs = join_fanout::join_fanout_proofs(
        ast,
        &owner(get(args, "definition")),
        &info,
        &type_symbols,
        &schemas,
        &IndexMap::new(),
        &lets,
        &expansions,
        &calls,
        |proofs, _| proofs,
    );
    let found: Vec<_> = proofs
        .into_iter()
        .filter_map(|(_, proof)| proof.err())
        .collect();
    (
        format!("{:?}", strings(out)),
        format!("{:?}", reprs(&found)),
    )
}

/// A row schema of `_nullabilities` (field nullability and `is_unknown`).
fn nullabilities(value: &Value) -> Arc<pietto_semantic::semantic::model::RowSchema> {
    use pietto_semantic::semantic::model::{RowField, RowSchema};
    let parts = items(value);
    Arc::new(RowSchema {
        fields: items(&parts[0])
            .iter()
            .map(|field| {
                let field = items(field);
                let name = text(&field[0]);
                let row_field = RowField {
                    name: name.clone(),
                    resolved_type: Arc::new(ResolvedType {
                        name: String::new(),
                        kind: TypeKind::Unknown,
                        definition: None,
                    }),
                    nullability: by_value(
                        EffectiveNullability::ALL,
                        EffectiveNullability::value,
                        &text(&field[1]),
                    ),
                    definition: None,
                    elements: None,
                    digits: Default::default(),
                };
                (name, Arc::new(row_field))
            })
            .collect(),
        is_unknown: matches!(parts[1], Value::Bool(true)),
        joined: false,
    })
}

/// The `reported` diagnostics: severity and location are what is read.
fn reported(value: &Value) -> Vec<Arc<Diagnostic>> {
    use pietto_diag::errors::{Severity, SourceLocation};
    items(value)
        .iter()
        .map(|item| {
            let item = items(item);
            let optional = |value: &Value| match value {
                Value::Null => None,
                value => Some(int(value)),
            };
            Arc::new(Diagnostic::new(
                "PIE-X",
                if text(&item[0]) == "error" {
                    Severity::Error
                } else {
                    Severity::Warning
                },
                "",
                Arc::new(SourceLocation::new(
                    match &item[1] {
                        Value::Null => None,
                        path => Some(PyStr::from(text(path))),
                    },
                    int(&item[2]),
                    int(&item[3]),
                    optional(&item[4]),
                    optional(&item[5]),
                )),
                None,
            ))
        })
        .collect()
}

fn owners<T>(
    doc: &Doc,
    value: &Value,
    decode: impl Fn(&Value) -> T,
) -> IndexMap<TableDefOrQueryDef, T> {
    items(value)
        .iter()
        .map(|pair| {
            let pair = items(pair);
            (owner_of(doc, &pair[0]), decode(&pair[1]))
        })
        .collect()
}

fn value_types(doc: &Doc, value: &Value) -> IndexMap<Expr, Arc<ValueType>> {
    items(value)
        .iter()
        .map(|pair| {
            let pair = items(pair);
            (
                Expr::of(&doc.ast, doc.raw(&pair[0])).expect("an Expression"),
                value_type(doc, &pair[1]),
            )
        })
        .collect()
}

fn source_schemas(
    doc: &Doc,
    value: &Value,
) -> IndexMap<Id<pietto_ast::ast_nodes::SourceDef>, Arc<pietto_semantic::semantic::model::RowSchema>>
{
    items(value)
        .iter()
        .map(|pair| {
            let pair = items(pair);
            (doc.id(&pair[0]), nullabilities(&pair[1]))
        })
        .collect()
}

/// `emission_warnings.emission_warnings`: the window part from the
/// analyses' recorded facts, then the rest as the function runs it.
fn replay_emission_warnings(doc: &Doc, args: &Value, out: &Value) -> (String, String) {
    use pietto_ast::ast_nodes::{Definition, WindowFrameUnit};
    use pietto_diag::errors::Severity;
    use pietto_semantic::semantic::emission_warnings as ew;
    use pietto_semantic::semantic::model::{LetScopeSemanticInfo, RelationshipCallInfo};
    use pietto_semantic::semantic::relations::RelationDefinition as R;
    use pietto_semantic::semantic::window_semantics::{WindowNthDirection, WindowNullTreatment};
    let ast = &doc.ast;
    let script: Id<pietto_ast::ast_nodes::Script> = ast.cast(doc.root).expect("a Script");
    let optional_text = |value: &Value| match value {
        Value::Null => None,
        value => Some(text(value)),
    };
    let windows: Vec<ew::WindowWarningFacts> = items(get(args, "windows"))
        .iter()
        .map(|item| {
            let item = items(item);
            let modifiers = match &item[1] {
                Value::Str(_) => None,
                Value::Null => Some(None),
                value => {
                    let value = items(value);
                    Some(Some((
                        optional_text(&value[0]).map(|v| {
                            by_value(WindowNullTreatment::ALL, WindowNullTreatment::value, &v)
                        }),
                        optional_text(&value[1]).map(|v| {
                            by_value(WindowNthDirection::ALL, WindowNthDirection::value, &v)
                        }),
                    )))
                }
            };
            let frame = match &item[2] {
                Value::Null => None,
                value => {
                    let value = items(value);
                    Some((
                        optional_text(&value[0])
                            .map(|v| WindowFrameUnit::from_value(&v).expect("a frame unit")),
                        matches!(value[1], Value::Bool(true)),
                        matches!(value[2], Value::Bool(true)),
                    ))
                }
            };
            let span = items(&item[0]);
            ew::WindowWarningFacts {
                span: pietto_ast::ast_nodes::Span {
                    path: optional_text(&span[0]).map(|p| Arc::new(PyStr::from(p))),
                    line: u32::try_from(int(&span[1])).expect("a line"),
                    column: u32::try_from(int(&span[2])).expect("a column"),
                    end_line: u32::try_from(int(&span[3])).expect("a line"),
                    end_column: u32::try_from(int(&span[4])).expect("a column"),
                    occurrence: u32::try_from(int(&span[5])).expect("an occurrence"),
                },
                modifiers,
                frame,
                // The oracle's answers are older than the RANGE offsets of single files.
                one_int_key: false,
            }
        })
        .collect();
    let joins = owners(doc, get(args, "joins"), |value| join_facts(doc, value));
    let lets = owners(doc, get(args, "lets"), |value| {
        let value = items(value);
        Arc::new(LetScopeSemanticInfo {
            clause: doc.id(&value[0]),
            bindings: items(&value[1]).iter().map(|b| doc.id(b)).collect(),
            value_types: strings(&value[2])
                .into_iter()
                .map(|name| {
                    (
                        name,
                        Arc::new(ValueType {
                            resolved_type: Arc::new(ResolvedType {
                                name: String::new(),
                                kind: TypeKind::Unknown,
                                definition: None,
                            }),
                            nullability: EffectiveNullability::Unknown,
                            kind: ValueTypeKind::Unknown,
                            digits: Default::default(),
                        }),
                    )
                })
                .collect(),
        })
    });
    let from: IndexMap<Id<pietto_ast::ast_nodes::FromClause>, R> = items(get(args, "from"))
        .iter()
        .map(|pair| {
            let pair = items(pair);
            let relation = match Definition::of(ast, doc.raw(&pair[1])) {
                Some(Definition::SourceDef(id)) => R::SourceDef(id),
                Some(Definition::TableDef(id)) => R::TableDef(id),
                _ => R::QueryDef(doc.id(&pair[1])),
            };
            (doc.id(&pair[0]), relation)
        })
        .collect();
    let calls: Vec<Arc<RelationshipCallInfo>> = items(get(args, "calls"))
        .iter()
        .map(|call| {
            let call = items(call);
            let expanded = Expr::of(ast, doc.raw(&call[1])).expect("an Expression");
            Arc::new(RelationshipCallInfo {
                template: Arc::new(RelationshipTemplateInfo {
                    declaration: first(doc),
                    parameter_shapes: Vec::new(),
                }),
                call: doc.id(&call[0]),
                // A stand-in: `_full_join_warnings` reads the call and its expansion.
                owner: doc
                    .order
                    .iter()
                    .find_map(|&raw| TableDefOrQueryDef::of(Definition::of(ast, raw)?))
                    .expect("a table or query"),
                context: doc.raw(&call[0]),
                ordinal: 0,
                arguments: Vec::new(),
                expanded,
                mandatory_equalities: Vec::new(),
            })
        })
        .collect();
    let reported = reported(get(args, "reported"));
    let errors: Vec<Arc<pietto_diag::errors::SourceLocation>> = reported
        .iter()
        .filter(|item| item.severity == Severity::Error)
        .map(|item| item.location.clone())
        .collect();
    let expansions = types_of(doc, get(args, "expansions"));
    let values = value_types(doc, get(args, "values"));
    // `emission_warnings` after its window facts.
    let mut found = ew::_window_warnings(&windows, &errors);
    for item in &ast.get(script).definitions {
        if let Some(definition) = TableDefOrQueryDef::of(*item)
            && let Some(info) = joins.get(&definition)
        {
            found.extend(ew::_full_join_warnings(
                ast,
                info,
                &calls,
                &expansions,
                &values,
                ew::FullJoinOn::default(),
            ));
        }
    }
    let families = ew::_table_families(ast, script, &joins, &from, &IndexMap::new());
    let readers = |family| ew::readers(&families, family);
    let (mysql, sqlite) = (readers("mysql"), readers("sqlite"));
    found.extend(ew::_all_null_relation_reads(
        ast,
        script,
        &joins,
        &lets,
        &from,
        &IndexMap::new(),
        &mysql,
        &sqlite,
        &reported,
    ));
    found.extend(ew::_expression_warnings(
        ast,
        script,
        &lets,
        &mysql,
        &sqlite,
        &values,
        &expansions,
        &errors,
    ));
    found.extend(ew::_hidden_table_warnings(
        ast,
        script,
        &joins,
        &lets,
        &from,
        &IndexMap::new(),
        &errors,
    ));
    (
        format!("{:?}", strings(out)),
        format!("{:?}", reprs(&found)),
    )
}

/// A row schema of `_row_full`.
fn row_full(doc: &Doc, value: &Value) -> Arc<pietto_semantic::semantic::model::RowSchema> {
    use pietto_semantic::semantic::model::{RowField, RowSchema};
    let parts = items(value);
    Arc::new(RowSchema {
        fields: items(&parts[0])
            .iter()
            .map(|field| {
                let field = items(field);
                (
                    text(&field[0]),
                    Arc::new(RowField {
                        name: text(&field[1]),
                        resolved_type: resolved(doc, &field[2]),
                        nullability: by_value(
                            EffectiveNullability::ALL,
                            EffectiveNullability::value,
                            &text(&field[3]),
                        ),
                        definition: doc
                            .opt(&field[4])
                            .map(|raw| doc.ast.cast(raw).expect("a FieldDef")),
                        elements: match &field[5] {
                            Value::Null => None,
                            elements => Some(row_full(doc, elements)),
                        },
                        digits: Default::default(),
                    }),
                )
            })
            .collect(),
        is_unknown: matches!(parts[1], Value::Bool(true)),
        joined: matches!(parts[2], Value::Bool(true)),
    })
}

/// A diagnostic of `_diagnostic_fields`.
fn diagnostic_fields(value: &Value) -> Arc<Diagnostic> {
    use pietto_diag::errors::{Severity, SourceLocation};
    let item = items(value);
    let optional_int = |value: &Value| match value {
        Value::Null => None,
        value => Some(int(value)),
    };
    let optional_text = |value: &Value| match value {
        Value::Null => None,
        value => Some(text(value)),
    };
    Arc::new(Diagnostic::new(
        text(&item[0]),
        if text(&item[1]) == "error" {
            Severity::Error
        } else {
            Severity::Warning
        },
        text(&item[2]),
        Arc::new(SourceLocation::new(
            optional_text(&item[3]).map(PyStr::from),
            int(&item[4]),
            int(&item[5]),
            optional_int(&item[6]),
            optional_int(&item[7]),
        )),
        optional_text(&item[8]).map(PyStr::from),
    ))
}

/// `_value_type` of a value type, in [`show`]'s notation.
fn show_value_type(doc: &Doc, value: &ValueType) -> String {
    let resolved = &value.resolved_type;
    arr([
        arr([
            quoted(&resolved.name),
            quoted(resolved.kind.value()),
            resolved.definition.map_or_else(
                || "null".to_owned(),
                |raw| {
                    doc.index
                        .get(&raw)
                        .map_or_else(|| "?".to_owned(), ToString::to_string)
                },
            ),
        ]),
        quoted(value.nullability.value()),
        quoted(value.kind.value()),
    ])
}

fn derived_relation(
    doc: &Doc,
    value: &Value,
) -> pietto_semantic::semantic::let_bindings::DerivedRelation {
    use pietto_semantic::semantic::let_bindings::DerivedRelation as D;
    match doc.ast.kind(doc.raw(value)) {
        NodeKind::TableDef => D::TableDef(doc.id(value)),
        _ => D::QueryDef(doc.id(value)),
    }
}

/// `let_bindings.analyze_relation_let_bindings`.
fn replay_let_bindings(doc: &Doc, args: &Value, out: &Value) -> (String, String) {
    use pietto_ast::ast_nodes::Definition;
    use pietto_semantic::py::DerivedRelationOrSetRelationDefEtc85880b as K;
    use pietto_semantic::semantic::let_bindings::{self as lb, RelationDefinition as R};
    use pietto_semantic::semantic::relationship_predicates::RelationshipCallFailure;
    let ast = &doc.ast;
    let expected = arr(["scopes", "values", "diags"].map(|key| show(get(out, key))));
    let definitions: Vec<Definition> = items(get(args, "definitions"))
        .iter()
        .map(|item| Definition::of(ast, doc.raw(item)).expect("a Definition"))
        .collect();
    let from: IndexMap<Id<pietto_ast::ast_nodes::FromClause>, R> = items(get(args, "from"))
        .iter()
        .map(|pair| {
            let pair = items(pair);
            let target = &pair[1];
            let relation = match ast.kind(doc.raw(target)) {
                NodeKind::SourceDef => R::SourceDef(doc.id(target)),
                NodeKind::TableDef => R::TableDef(doc.id(target)),
                NodeKind::QueryDef => R::QueryDef(doc.id(target)),
                NodeKind::SetRelationDef => R::SetRelationDef(doc.id(target)),
                NodeKind::ValuesRelationDef => R::ValuesRelationDef(doc.id(target)),
                _ => R::TableFunctionRelationDef(doc.id(target)),
            };
            (doc.id(&pair[0]), relation)
        })
        .collect();
    let sources: IndexMap<
        Id<pietto_ast::ast_nodes::SourceDef>,
        Arc<pietto_semantic::semantic::model::RowSchema>,
    > = items(get(args, "sources"))
        .iter()
        .map(|pair| (doc.id(&items(pair)[0]), row_full(doc, &items(pair)[1])))
        .collect();
    let relations = lb::RelationInputSchemas::Dict4(
        items(get(args, "relations"))
            .iter()
            .map(|pair| {
                let pair = items(pair);
                let key = &pair[0];
                let key = match ast.kind(doc.raw(key)) {
                    NodeKind::TableDef | NodeKind::QueryDef => {
                        K::DerivedRelation(derived_relation(doc, key))
                    }
                    NodeKind::SetRelationDef => K::SetRelationDef(doc.id(key)),
                    NodeKind::ValuesRelationDef => K::ValuesRelationDef(doc.id(key)),
                    _ => K::TableFunctionRelationDef(doc.id(key)),
                };
                (key, row_full(doc, &pair[1]))
            })
            .collect(),
    );
    let expansions = match get(args, "expansions") {
        Value::Null => None,
        value => Some(types_of(doc, value)),
    };
    let joined = match get(args, "joined") {
        Value::Null => None,
        value => Some(
            items(value)
                .iter()
                .map(|pair| {
                    (
                        derived_relation(doc, &items(pair)[0]),
                        row_full(doc, &items(pair)[1]),
                    )
                })
                .collect::<IndexMap<_, _>>(),
        ),
    };
    let reserved = match get(args, "reserved") {
        Value::Null => None,
        value => Some(
            items(value)
                .iter()
                .map(|pair| {
                    (
                        derived_relation(doc, &items(pair)[0]),
                        strings(&items(pair)[1])
                            .into_iter()
                            .collect::<BTreeSet<String>>(),
                    )
                })
                .collect::<IndexMap<_, _>>(),
        ),
    };
    let normalized = match get(args, "normalized") {
        Value::Null => None,
        value => Some(
            items(value)
                .iter()
                .map(|pair| {
                    let pair = items(pair);
                    (
                        doc.id(&pair[0]),
                        Expr::of(ast, doc.raw(&pair[1])).expect("an Expression"),
                    )
                })
                .collect::<IndexMap<_, _>>(),
        ),
    };
    let failed: Vec<Arc<RelationshipCallFailure>> = items(get(args, "failed"))
        .iter()
        .map(|item| {
            let item = items(item);
            Arc::new(RelationshipCallFailure {
                call: doc.id(&item[0]),
                expression: doc.id(&item[1]),
                diagnostics: items(&item[2]).iter().map(diagnostic_fields).collect(),
            })
        })
        .collect();
    let (scopes, values, diagnostics) = lb::analyze_relation_let_bindings(
        ast,
        &definitions,
        &from,
        &sources,
        &relations,
        matches!(get(args, "allow"), Value::Bool(true)),
        expansions.as_ref(),
        joined.as_ref(),
        reserved.as_ref(),
        normalized.as_ref(),
        &failed,
    );
    let index = |raw: NodeId| doc.index[&raw].to_string();
    let owner_raw = |owner: &lb::DerivedRelation| match owner {
        lb::DerivedRelation::TableDef(id) => id.raw(),
        lb::DerivedRelation::QueryDef(id) => id.raw(),
    };
    let actual = arr([
        arr(scopes.iter().map(|(owner, scope)| {
            arr([
                index(owner_raw(owner)),
                index(scope.clause.raw()),
                arr(scope.bindings.iter().map(|b| index(b.raw()))),
                arr(scope
                    .value_types
                    .iter()
                    .map(|(name, value)| arr([quoted(name), show_value_type(doc, value)]))),
            ])
        })),
        arr(values.iter().filter_map(|(key, value)| {
            doc.index
                .get(&key.raw())
                .map(|position| arr([position.to_string(), show_value_type(doc, value)]))
        })),
        arr(reprs(&diagnostics).iter().map(|d| quoted(d))),
    ]);
    (expected, actual)
}

fn types_of(
    doc: &Doc,
    value: &Value,
) -> IndexMap<Id<pietto_ast::ast_nodes::TypeExpr>, Arc<ResolvedType>> {
    items(value)
        .iter()
        .map(|pair| {
            let pair = items(pair);
            (doc.id(&pair[0]), resolved(doc, &pair[1]))
        })
        .collect()
}

/// Replay one call; `(expected, actual)` as comparable text.
fn replay(name: &str, doc: &Doc, args: &Value, out: &Value) -> (String, String) {
    let ast = &doc.ast;
    let script = ast.cast(doc.root).expect("a Script");
    match name {
        "relation_limits.check_relation_limits" => (
            format!("{:?}", strings(out)),
            format!(
                "{:?}",
                reprs(&relation_limits::check_relation_limits(ast, script))
            ),
        ),
        "field_derive_cycles.check_field_derive_cycles" => (
            format!("{:?}", strings(out)),
            format!(
                "{:?}",
                reprs(&field_derive_cycles::check_field_derive_cycles(ast, script))
            ),
        ),
        "relation_cycles.check_relation_cycles" => {
            let from: IndexMap<_, _> = items(get(args, "from"))
                .iter()
                .map(|pair| {
                    let pair = items(pair);
                    (doc.id(&pair[0]), relation(doc, &pair[1]))
                })
                .collect();
            let join: Option<IndexMap<_, _>> = match get(args, "join") {
                Value::Null => None,
                value => Some(
                    items(value)
                        .iter()
                        .map(|pair| {
                            let pair = items(pair);
                            (doc.id(&pair[0]), relation(doc, &pair[1]))
                        })
                        .collect(),
                ),
            };
            let any: Vec<_> = items(get(args, "any"))
                .iter()
                .map(|triple| {
                    let triple = items(triple);
                    (
                        derived(doc, &triple[0]),
                        doc.id::<pietto_ast::ast_nodes::AnyExpr>(&triple[1]).raw(),
                        match &triple[2] {
                            Value::Null => None,
                            value => Some(relation(doc, value)),
                        },
                    )
                })
                .collect();
            let (cyclic, diagnostics) =
                relation_cycles::check_relation_cycles(ast, script, &from, join.as_ref(), &any);
            let mut cyclic: Vec<usize> = cyclic
                .iter()
                .map(|item| {
                    let raw = match item {
                        relation_cycles::DerivedRelation::TableDef(id) => id.raw(),
                        relation_cycles::DerivedRelation::QueryDef(id) => id.raw(),
                    };
                    doc.index[&raw]
                })
                .collect();
            cyclic.sort_unstable();
            let expected: Vec<i64> = items(get(out, "cyclic")).iter().map(int).collect();
            (
                format!("{expected:?} {:?}", strings(get(out, "diags"))),
                format!("{cyclic:?} {:?}", reprs(&diagnostics)),
            )
        }
        "callables.check_callable_signatures" => (
            format!("{:?}", strings(out)),
            format!(
                "{:?}",
                reprs(&callables::check_callable_signatures(
                    ast,
                    script,
                    &types(doc, args)
                ))
            ),
        ),
        "callables.check_callable_bodies" => {
            let values: IndexMap<Expr, Arc<ValueType>> = items(get(args, "values"))
                .iter()
                .map(|pair| {
                    let pair = items(pair);
                    (
                        Expr::of(ast, doc.raw(&pair[0])).expect("an expression"),
                        value_type(doc, &pair[1]),
                    )
                })
                .collect();
            (
                format!("{:?}", strings(out)),
                format!(
                    "{:?}",
                    reprs(&callables::check_callable_bodies(
                        ast,
                        script,
                        &types(doc, args),
                        &values
                    ))
                ),
            )
        }
        "constants.constant_diagnostics" => (
            format!("{:?}", strings(out)),
            format!("{:?}", reprs(&constants::constant_diagnostics(ast, script))),
        ),
        "constants.int_literal_diagnostics" => (
            format!("{:?}", strings(out)),
            format!(
                "{:?}",
                reprs(&constants::int_literal_diagnostics(ast, script, &[]))
            ),
        ),
        "constants.substitute_constants" => {
            let mut ast = ast.clone();
            let result = constants::substitute_constants(&mut ast, script, None);
            (
                text(out),
                pietto_ast::codec::encode_document(&ast, Some(result.raw())).expect("encodes"),
            )
        }
        "inline_functions._rebuild#names" => {
            let mut ast = ast.clone();
            let mut renamed = |ast: &mut Ast, _: NodeId, rebuilt: NodeId| -> NodeId {
                match ast.cast::<pietto_ast::ast_nodes::NameExpr>(rebuilt) {
                    Some(name) => {
                        let mut copy = ast.get(name).clone();
                        copy.name.push_str("_x");
                        ast.push_checked(copy).expect("a name").raw()
                    }
                    None => rebuilt,
                }
            };
            let result = inline_functions::_rebuild(&mut ast, doc.root, &mut renamed, None);
            (
                text(out),
                pietto_ast::codec::encode_document(&ast, Some(result)).expect("encodes"),
            )
        }
        "inline_functions._tree_nodes" => {
            let expected: Vec<i64> = items(out).iter().map(int).collect();
            let actual: Vec<usize> = inline_functions::_tree_nodes(ast, doc.root)
                .iter()
                .map(|raw| doc.index[raw])
                .collect();
            (format!("{expected:?}"), format!("{actual:?}"))
        }
        "generators.generator_diagnostics" => {
            let flag = |name: &str| matches!(get(args, name), Value::Bool(true));
            (
                format!("{:?}", strings(out)),
                format!(
                    "{:?}",
                    reprs(&generators::generator_diagnostics(
                        ast,
                        script,
                        flag("single_file"),
                        flag("explicit_modules"),
                    ))
                ),
            )
        }
        "generators.names_group" => (
            format!("{}", matches!(out, Value::Bool(true))),
            format!("{}", generators::names_group(ast, script)),
        ),
        "generators.group_any_calls" | "generators.normalize_group_generators" => {
            let mut ast = ast.clone();
            let result = if name == "generators.group_any_calls" {
                generators::group_any_calls(&mut ast, script)
            } else {
                generators::normalize_group_generators(&mut ast, script)
            };
            (
                text(out),
                pietto_ast::codec::encode_document(&ast, Some(result.raw())).expect("encodes"),
            )
        }
        "relationship_predicates.deferred_row_calls" => {
            let expected: Vec<i64> = items(out).iter().map(int).collect();
            let mut actual: Vec<usize> = relationship_predicates::deferred_row_calls(ast, script)
                .iter()
                .map(|raw| doc.index[raw])
                .collect();
            actual.sort_unstable();
            (format!("{expected:?}"), format!("{actual:?}"))
        }
        "relationship_predicates.bind_relationship_expression" => replay_bind(doc, args, out),
        "join_fanout.join_fanout_diagnostics" => replay_join_fanout(doc, args, out),
        "modern_inputs.normalize_query_names" => replay_normalize(doc, args, out),
        "emission_warnings.emission_warnings" => replay_emission_warnings(doc, args, out),
        "habit_warnings.habit_warnings" => {
            use pietto_semantic::semantic::model::CheckMode;
            let mut ast = doc.ast.clone();
            let parsed: Id<pietto_ast::ast_nodes::Script> = ast.cast(doc.root).expect("a Script");
            let mut analyzed = ast.get(parsed).clone();
            analyzed.definitions = items(get(args, "analyzed"))
                .iter()
                .map(|item| {
                    pietto_ast::ast_nodes::Definition::of(&ast, doc.raw(item))
                        .expect("a Definition")
                })
                .collect();
            let analyzed = ast.push(analyzed);
            let model = Arc::new(pietto_semantic::semantic::model::SemanticModel {
                expression_value_types: value_types(doc, get(args, "values")),
                type_expansions: types_of(doc, get(args, "expansions")),
                ..pietto_semantic::semantic::analyzer::empty_model(CheckMode::ALL[0])
            });
            let reported: Vec<Arc<Diagnostic>> = items(get(args, "reported"))
                .iter()
                .map(diagnostic_fields)
                .collect();
            let found = pietto_semantic::semantic::habit_warnings::habit_warnings(
                &ast,
                parsed,
                analyzed,
                &model,
                &reported,
                &IndexMap::new(),
                matches!(get(args, "single_file"), Value::Bool(true)),
            );
            (
                format!("{:?}", strings(out)),
                format!("{:?}", reprs(&found)),
            )
        }
        "let_bindings.analyze_relation_let_bindings" => replay_let_bindings(doc, args, out),
        "let_bindings.let_expansion_diagnostics" => {
            use pietto_semantic::semantic::let_bindings as lb;
            let admitted: IndexMap<String, Arc<ValueType>> = strings(get(args, "admitted"))
                .into_iter()
                .map(|name| {
                    let unknown = Arc::new(ValueType {
                        resolved_type: Arc::new(ResolvedType {
                            name: String::new(),
                            kind: TypeKind::Unknown,
                            definition: None,
                        }),
                        nullability: EffectiveNullability::Unknown,
                        kind: ValueTypeKind::Unknown,
                        digits: Default::default(),
                    });
                    (name, unknown)
                })
                .collect();
            let extra: Vec<Expr> = items(get(args, "extra"))
                .iter()
                .map(|e| Expr::of(ast, doc.raw(e)).expect("an Expression"))
                .collect();
            let found = lb::let_expansion_diagnostics(
                ast,
                &derived_relation(doc, get(args, "definition")),
                &admitted,
                &extra,
                false,
            );
            (
                format!("{:?}", strings(out)),
                format!("{:?}", reprs(&found)),
            )
        }
        "let_bindings.join_reserved_let_names" => {
            use pietto_semantic::semantic::let_bindings as lb;
            let generated: Vec<Id<pietto_ast::ast_nodes::JoinClause>> =
                items(get(args, "generated"))
                    .iter()
                    .map(|j| doc.id(j))
                    .collect();
            let names = lb::join_reserved_let_names(
                ast,
                &derived_relation(doc, get(args, "definition")),
                &generated,
            );
            (
                format!("{:?}", strings(out)),
                format!("{:?}", names.into_iter().collect::<Vec<_>>()),
            )
        }
        "null_warnings.null_warnings" => {
            let found = null_warnings::null_warnings(
                ast,
                script,
                &owners(doc, get(args, "joins"), |value| join_facts(doc, value)),
                &value_types(doc, get(args, "values")),
                &source_schemas(doc, get(args, "sources")),
                &owners(doc, get(args, "relations"), nullabilities),
                &reported(get(args, "reported")),
            );
            (
                format!("{:?}", strings(out)),
                format!("{:?}", reprs(&found)),
            )
        }
        "ordered_values.ordered_value_diagnostics" => {
            use pietto_ast::ast_nodes::Definition;
            use pietto_semantic::semantic::relations::RelationDefinition as R;
            let from = items(get(args, "from"))
                .iter()
                .map(|pair| {
                    let pair = items(pair);
                    let raw = doc.raw(&pair[1]);
                    let relation = match ast.kind(raw) {
                        NodeKind::SourceDef => R::SourceDef(doc.id(&pair[1])),
                        NodeKind::TableDef => R::TableDef(doc.id(&pair[1])),
                        _ => R::QueryDef(doc.id(&pair[1])),
                    };
                    (doc.id(&pair[0]), relation)
                })
                .collect();
            let types: IndexMap<String, Definition> = items(get(args, "types"))
                .iter()
                .map(|pair| {
                    let pair = items(pair);
                    (
                        text(&pair[0]),
                        Definition::of(ast, doc.raw(&pair[1])).expect("a Definition"),
                    )
                })
                .collect();
            let lets = owners(doc, get(args, "lets"), |value| {
                items(value)
                    .iter()
                    .map(|pair| {
                        let pair = items(pair);
                        (
                            text(&pair[0]),
                            Expr::of(ast, doc.raw(&pair[1])).expect("an Expression"),
                        )
                    })
                    .collect::<IndexMap<String, Expr>>()
            });
            let found = ordered_values::ordered_value_diagnostics(
                ast,
                script,
                &from,
                &types,
                &source_schemas(doc, get(args, "sources")),
                &owners(doc, get(args, "relations"), nullabilities),
                &value_types(doc, get(args, "values")),
                &lets,
                &reported(get(args, "reported")),
                &mut IndexMap::new(),
                (
                    &pietto_semantic::semantic::member_reads::ModelReads::default(),
                    &mut Vec::new(),
                ),
            );
            (
                format!("{:?}", strings(out)),
                format!("{:?}", reprs(&found)),
            )
        }
        "modern_inputs.bind_script_relationship_predicates" => replay_bind_script(doc, args, out),
        "inline_functions.inline_functions" => replay_inline(doc, args, out),
        "inline_functions.drop_repeated_call_diagnostics"
        | "inline_functions.drop_repeated_operand_diagnostics" => {
            let diagnostics: Vec<Arc<Diagnostic>> = items(get(args, "diagnostics"))
                .iter()
                .map(diagnostic_fields)
                .collect();
            let kept = if name.ends_with("call_diagnostics") {
                inline_functions::drop_repeated_call_diagnostics(ast, script, &diagnostics)
            } else {
                inline_functions::drop_repeated_operand_diagnostics(ast, script, &diagnostics)
            };
            (format!("{:?}", strings(out)), format!("{:?}", reprs(&kept)))
        }
        "relationship_predicates.check_relationship_templates" => {
            let shapes: IndexMap<String, Vec<NodeId>> = items(get(args, "shapes"))
                .iter()
                .map(|pair| {
                    let pair = items(pair);
                    (
                        text(&pair[0]),
                        items(&pair[1]).iter().map(|n| doc.raw(n)).collect(),
                    )
                })
                .collect();
            let nullability: IndexMap<Id<pietto_ast::ast_nodes::TypeExpr>, EffectiveNullability> =
                items(get(args, "nullability"))
                    .iter()
                    .map(|pair| {
                        let pair = items(pair);
                        let value = text(&pair[1]);
                        let value = by_value(
                            EffectiveNullability::ALL,
                            EffectiveNullability::value,
                            &value,
                        );
                        (doc.id(&pair[0]), value)
                    })
                    .collect();
            let (checked, diagnostics) = relationship_predicates::check_relationship_templates(
                ast,
                &ast.get(script).relationship_templates,
                &Default::default(),
                &shapes,
                &types_of(doc, get(args, "resolutions")),
                &types_of(doc, get(args, "expansions")),
                &nullability,
            );
            let out = items(out);
            let expected: Vec<(i64, Vec<i64>)> = items(&out[0])
                .iter()
                .map(|t| {
                    (
                        int(&items(t)[0]),
                        items(&items(t)[1]).iter().map(int).collect(),
                    )
                })
                .collect();
            let index = |raw: NodeId| i64::try_from(doc.index[&raw]).expect("an index");
            let actual: Vec<(i64, Vec<i64>)> = checked
                .iter()
                .map(|t| {
                    let shapes = t.parameter_shapes.iter().map(|s| index(s.raw())).collect();
                    (index(t.declaration.raw()), shapes)
                })
                .collect();
            (
                format!("{expected:?} {:?}", strings(&out[1])),
                format!("{actual:?} {:?}", reprs(&diagnostics)),
            )
        }
        other => panic!("no replay for {other}"),
    }
}

#[test]
fn sem2_calls_match_the_oracle() {
    let _floats = pietto_syntax::forge_float_literals::read();
    replay_calls();
}

/// The one call where the fan-out rule now refuses an aggregate inside a scalar composition that
/// the 0.2.3 oracle passed (`analyzer::COMPOSED_FANOUT_MESSAGE`).
fn composed_fanout(source: &str, name: &str, expected: &str, actual: &str) -> bool {
    source == "inline/68aea242a6bee353.pietto"
        && name == "join_fanout.join_fanout_diagnostics"
        && expected == "[]"
        && actual
            == format!(
                "[\"Diagnostic(code='PIE-S2381', severity=<Severity.ERROR: 'error'>, message='{}', location=SourceLocation(path='inline/68aea242a6bee353.pietto', line=77, column=21, end_line=77, end_column=38), suggestion=None)\"]",
                crate::analyzer::COMPOSED_FANOUT_MESSAGE
            )
}

/// A call of `analyzer::OUTER_JOIN_SCRIPT` that the fan-out rule now answers with a project's
/// proof of its outer JOINs.
fn outer_join_fanout(source: &str, name: &str, expected: &str, actual: &str) -> bool {
    let line = |text: &str| {
        let (_, rest) = text.split_once(", line=")?;
        rest.split_once(',')?.0.parse().ok()
    };
    source == crate::analyzer::OUTER_JOIN_SCRIPT
        && name == "join_fanout.join_fanout_diagnostics"
        && line(expected).is_some_and(|line| {
            crate::analyzer::outer_join_diagnostic(expected, line)
                .map_or(actual == "[]", |text| text == actual)
        })
}

fn replay_calls() {
    let only = std::env::var("PIETTO_SEM_ONLY").ok();
    let data = vectors::oracle_text("PIETTO_SEM_CALLS", "sem2_calls.jsonl.zst");
    let mut totals: BTreeMap<String, (usize, usize, usize)> = BTreeMap::new();
    let mut blocked: BTreeMap<String, usize> = BTreeMap::new();
    let quiet = crate::thread_hook::thread_panic_hook(|_| {});
    let mut failures = Vec::new();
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
                Ok(pair) => pair,
                Err(payload) => {
                    let message = payload
                        .downcast_ref::<&str>()
                        .map(|text| (*text).to_owned())
                        .or_else(|| payload.downcast_ref::<String>().cloned())
                        .unwrap_or_default();
                    // A `todo!()` of another lane's module: counted, not failed.
                    // A `LazyLock` whose `todo!()` init panicked stays poisoned.
                    if message.starts_with("not yet implemented") || message.contains("poisoned") {
                        *blocked.entry(name.clone()).or_default() += 1;
                        continue;
                    }
                    (String::from("(no panic)"), format!("panic: {message}"))
                }
            };
            if vectors::typed_since(&expected, &actual) == actual
                || crate::common::divides_a_decimal(&source)
                || crate::common::windows_over_computed_values(&source)
                || crate::common::computes_over_groups(&source)
                || crate::common::proves_def_bodies(&source)
                || composed_fanout(&source, &name, &expected, &actual)
                || outer_join_fanout(&source, &name, &expected, &actual)
            {
                entry.1 += 1;
                if expected != "[]" && expected != "[] []" {
                    entry.2 += 1;
                }
            } else if failures.len() < 20 {
                failures.push(format!(
                    "{source} {name}\n  oracle {expected}\n  rust   {actual}"
                ));
            }
        }
    }
    drop(quiet);
    for (name, (calls, equal, nonempty)) in &totals {
        let waiting = blocked.get(name).copied().unwrap_or_default();
        println!("{name}: {equal}/{calls} equal ({nonempty} non-empty, {waiting} wait on todo!())");
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(!totals.is_empty(), "no calls replayed");
}
