//! Decoder of `tools/irsql/ir_dump.py`'s JSON into the Rust IR (feature `oracle-codec`, tests only).
//! Generated once from `ir/model.rs`'s structs and maintained with them since; the oracle tests
//! that decode the dumped IR through it guard it.
#![allow(clippy::redundant_closure, clippy::redundant_closure_call)]

use std::sync::Arc;

use pyvalue::json::{Key, Value as V};

use crate::ir::model::*;

/// Parse one JSON text (Python `json.loads`).
pub fn parse(text: &str) -> V {
    pyvalue::json_read::loads(
        &pyvalue::PyStr::from(text),
        &mut pyvalue::json_read::Hooks::default(),
    )
    .expect("valid JSON")
}

/// `obj[key]`.
pub fn get<'a>(v: &'a V, key: &str) -> &'a V {
    lookup(v, key).unwrap_or_else(|| panic!("missing key {key}"))
}

/// `obj.get(key)`.
pub fn lookup<'a>(v: &'a V, key: &str) -> Option<&'a V> {
    let V::Object(pairs) = v else {
        panic!("not an object")
    };
    pairs
        .iter()
        .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key)))
        .map(|(_, value)| value)
}

/// The dataclass name under `$`.
pub fn class(v: &V) -> &str {
    s_ref(get(v, "$"))
}

pub fn s_ref(v: &V) -> &str {
    match v {
        V::Str(s) => s.as_str().expect("UTF-8 text"),
        _ => panic!("not a str: {v:?}"),
    }
}

pub fn s(v: &V) -> String {
    s_ref(v).to_owned()
}

/// A `str` as Python holds it, lone surrogates kept.
pub fn py_s(v: &V) -> pyvalue::PyStr {
    match v {
        V::Str(s) => s.clone(),
        _ => panic!("not a str: {v:?}"),
    }
}

pub fn int(v: &V) -> i64 {
    match v {
        V::Int(i) => i.decimal_unlimited().parse().expect("an i64"),
        _ => panic!("not an int: {v:?}"),
    }
}

pub fn b(v: &V) -> bool {
    match v {
        V::Bool(value) => *value,
        _ => panic!("not a bool: {v:?}"),
    }
}

pub fn opt<T>(v: &V, f: impl Fn(&V) -> T) -> Option<T> {
    if matches!(v, V::Null) {
        None
    } else {
        Some(f(v))
    }
}

pub fn list<T>(v: &V, f: impl Fn(&V) -> T) -> Vec<T> {
    match v {
        V::Array(items) => items.iter().map(f).collect(),
        _ => panic!("not a list: {v:?}"),
    }
}

pub fn en<E: Copy>(all: &[E], value: fn(E) -> &'static str, v: &V) -> E {
    let text = s_ref(v);
    *all.iter()
        .find(|item| value(**item) == text)
        .unwrap_or_else(|| panic!("unknown enum value {text}"))
}

pub fn static_value(v: &V) -> StaticValue {
    match v {
        V::Null => StaticValue::None,
        V::Bool(value) => StaticValue::Bool(*value),
        V::Int(_) => StaticValue::Int(int(v).into()),
        V::Float(value) => StaticValue::Float(*value),
        V::Str(_) => StaticValue::Str(s(v).into()),
        V::Object(_) if lookup(v, "$dt").is_some() => StaticValue::DateTime(
            pietto_ast::ast_nodes::DateTime::from_isoformat(s_ref(get(v, "$dt")))
                .expect("an isoformat datetime"),
        ),
        V::Object(_) => {
            let iso = s_ref(get(v, "$d"));
            let mut parts = iso
                .split('-')
                .map(|part| part.parse::<u32>().expect("a date part"));
            let (year, month, day) = (
                parts.next().unwrap(),
                parts.next().unwrap(),
                parts.next().unwrap(),
            );
            StaticValue::Date(year as i32, month, day)
        }
        V::Array(_) => panic!("not a static value: {v:?}"),
    }
}

#[allow(non_snake_case)]
pub fn dec_SourceSpan(v: &V) -> SourceSpan {
    SourceSpan {
        path: (|v| opt(v, py_s))(get(v, "path")),
        line: (int)(get(v, "line")),
        column: (int)(get(v, "column")),
        end_line: (int)(get(v, "end_line")),
        end_column: (int)(get(v, "end_column")),
    }
}

#[allow(non_snake_case)]
pub fn dec_SymbolId(v: &V) -> SymbolId {
    SymbolId {
        namespace: (|v| en(SymbolNamespace::ALL, SymbolNamespace::value, v))(get(v, "namespace")),
        name: (s)(get(v, "name")),
    }
}

#[allow(non_snake_case)]
pub fn dec_FieldId(v: &V) -> FieldId {
    FieldId {
        owner: (|v| opt(v, |v| Arc::new(dec_SymbolId(v))))(get(v, "owner")),
        name: (s)(get(v, "name")),
        input: (|v| opt(v, int))(get(v, "input")),
    }
}

#[allow(non_snake_case)]
pub fn dec_TypeRefIR(v: &V) -> TypeRefIR {
    TypeRefIR {
        symbol: (|v| opt(v, |v| Arc::new(dec_SymbolId(v))))(get(v, "symbol")),
        canonical_symbol: (|v| opt(v, |v| Arc::new(dec_SymbolId(v))))(get(v, "canonical_symbol")),
        declared_name: (s)(get(v, "declared_name")),
        canonical_name: (s)(get(v, "canonical_name")),
        kind: (|v| en(TypeKindIR::ALL, TypeKindIR::value, v))(get(v, "kind")),
        canonical_kind: (|v| en(TypeKindIR::ALL, TypeKindIR::value, v))(get(v, "canonical_kind")),
        nullability: (|v| en(NullabilityIR::ALL, NullabilityIR::value, v))(get(v, "nullability")),
        digits: Default::default(),
    }
}

#[allow(non_snake_case)]
pub fn dec_RowFieldIR(v: &V) -> RowFieldIR {
    RowFieldIR {
        name: (s)(get(v, "name")),
        type_ref: (|v| Arc::new(dec_TypeRefIR(v)))(get(v, "type_ref")),
        nullability: (|v| en(NullabilityIR::ALL, NullabilityIR::value, v))(get(v, "nullability")),
        span: (|v| opt(v, |v| Arc::new(dec_SourceSpan(v))))(get(v, "span")),
    }
}

#[allow(non_snake_case)]
pub fn dec_RowSchemaIR(v: &V) -> RowSchemaIR {
    RowSchemaIR {
        fields: (|v| list(v, |v| Arc::new(dec_RowFieldIR(v))))(get(v, "fields")),
        is_unknown: (b)(get(v, "is_unknown")),
    }
}

#[allow(non_snake_case)]
pub fn dec_AggregateCallIR(v: &V) -> AggregateCallIR {
    AggregateCallIR {
        span: (|v| Arc::new(dec_SourceSpan(v)))(get(v, "span")),
        value_type: (|v| Arc::new(dec_TypeRefIR(v)))(get(v, "value_type")),
        function: (s)(get(v, "function")),
        arguments: (|v| list(v, expr))(get(v, "arguments")),
        order_by: (|v| list(v, |v| Arc::new(dec_OrderItemIR(v))))(get(v, "order_by")),
        or_zero: lookup(v, "or_zero").is_some_and(b), // since 0.2.9
    }
}

#[allow(non_snake_case)]
pub fn dec_LiteralIR(v: &V) -> LiteralIR {
    LiteralIR {
        span: (|v| Arc::new(dec_SourceSpan(v)))(get(v, "span")),
        value_type: (|v| Arc::new(dec_TypeRefIR(v)))(get(v, "value_type")),
        value: (static_value)(get(v, "value")),
    }
}

#[allow(non_snake_case)]
pub fn dec_FieldRefIR(v: &V) -> FieldRefIR {
    FieldRefIR {
        span: (|v| Arc::new(dec_SourceSpan(v)))(get(v, "span")),
        value_type: (|v| Arc::new(dec_TypeRefIR(v)))(get(v, "value_type")),
        name: (s)(get(v, "name")),
        qualifier: (|v| list(v, s))(get(v, "qualifier")),
        field: (|v| opt(v, |v| Arc::new(dec_FieldId(v))))(get(v, "field")),
    }
}

#[allow(non_snake_case)]
pub fn dec_AnyFieldIR(v: &V) -> AnyFieldIR {
    AnyFieldIR {
        span: (|v| Arc::new(dec_SourceSpan(v)))(get(v, "span")),
        value_type: (|v| Arc::new(dec_TypeRefIR(v)))(get(v, "value_type")),
        binding: (s)(get(v, "binding")),
        source_binding: (s)(get(v, "source_binding")),
        name: (s)(get(v, "name")),
        relation: (|v| Arc::new(dec_SymbolId(v)))(get(v, "relation")),
    }
}

#[allow(non_snake_case)]
pub fn dec_ExistsIR(v: &V) -> ExistsIR {
    ExistsIR {
        span: (|v| Arc::new(dec_SourceSpan(v)))(get(v, "span")),
        value_type: (|v| Arc::new(dec_TypeRefIR(v)))(get(v, "value_type")),
        target: (|v| Arc::new(dec_SymbolId(v)))(get(v, "target")),
        binding: (s)(get(v, "binding")),
        connector: (|v| opt(v, |v| Arc::new(dec_ConnectorIR(v))))(get(v, "connector")),
        authored_span: (|v| Arc::new(dec_SourceSpan(v)))(get(v, "authored_span")),
        authored_occurrence: (int)(get(v, "authored_occurrence")),
        current_occurrence: (int)(get(v, "current_occurrence")),
        authored_context_span: (|v| Arc::new(dec_SourceSpan(v)))(get(v, "authored_context_span")),
        context_span: (|v| Arc::new(dec_SourceSpan(v)))(get(v, "context_span")),
        owner: (|v| Arc::new(dec_SymbolId(v)))(get(v, "owner")),
        authored_join_count: (int)(get(v, "authored_join_count")),
        join_prefix_count: (int)(get(v, "join_prefix_count")),
        predicate: (expr)(get(v, "predicate")),
        captures: (|v| list(v, expr))(get(v, "captures")),
    }
}

#[allow(non_snake_case)]
pub fn dec_CallIR(v: &V) -> CallIR {
    CallIR {
        span: (|v| Arc::new(dec_SourceSpan(v)))(get(v, "span")),
        value_type: (|v| Arc::new(dec_TypeRefIR(v)))(get(v, "value_type")),
        callee: (s)(get(v, "callee")),
        callee_symbol: (|v| opt(v, |v| Arc::new(dec_SymbolId(v))))(get(v, "callee_symbol")),
        arguments: (|v| list(v, expr))(get(v, "arguments")),
    }
}

#[allow(non_snake_case)]
pub fn dec_UnaryIR(v: &V) -> UnaryIR {
    UnaryIR {
        span: (|v| Arc::new(dec_SourceSpan(v)))(get(v, "span")),
        value_type: (|v| Arc::new(dec_TypeRefIR(v)))(get(v, "value_type")),
        operator: (s)(get(v, "operator")),
        operand: (expr)(get(v, "operand")),
    }
}

#[allow(non_snake_case)]
pub fn dec_ConditionalIR(v: &V) -> ConditionalIR {
    ConditionalIR {
        span: (|v| Arc::new(dec_SourceSpan(v)))(get(v, "span")),
        value_type: (|v| Arc::new(dec_TypeRefIR(v)))(get(v, "value_type")),
        when_true: (expr)(get(v, "when_true")),
        condition: (expr)(get(v, "condition")),
        when_false: (expr)(get(v, "when_false")),
    }
}

#[allow(non_snake_case)]
pub fn dec_MembershipIR(v: &V) -> MembershipIR {
    MembershipIR {
        span: (|v| Arc::new(dec_SourceSpan(v)))(get(v, "span")),
        value_type: (|v| Arc::new(dec_TypeRefIR(v)))(get(v, "value_type")),
        value: (expr)(get(v, "value")),
        options: (|v| list(v, expr))(get(v, "options")),
        negated: (b)(get(v, "negated")),
    }
}

#[allow(non_snake_case)]
pub fn dec_CastIR(v: &V) -> CastIR {
    CastIR {
        span: (|v| Arc::new(dec_SourceSpan(v)))(get(v, "span")),
        value_type: (|v| Arc::new(dec_TypeRefIR(v)))(get(v, "value_type")),
        value: (expr)(get(v, "value")),
        target: (|v| Arc::new(dec_TypeRefIR(v)))(get(v, "target")),
    }
}

#[allow(non_snake_case)]
pub fn dec_BinaryIR(v: &V) -> BinaryIR {
    BinaryIR {
        span: (|v| Arc::new(dec_SourceSpan(v)))(get(v, "span")),
        value_type: (|v| Arc::new(dec_TypeRefIR(v)))(get(v, "value_type")),
        left: (expr)(get(v, "left")),
        operator: (s)(get(v, "operator")),
        right: (expr)(get(v, "right")),
    }
}

#[allow(non_snake_case)]
pub fn dec_ComparisonIR(v: &V) -> ComparisonIR {
    ComparisonIR {
        span: (|v| Arc::new(dec_SourceSpan(v)))(get(v, "span")),
        value_type: (|v| Arc::new(dec_TypeRefIR(v)))(get(v, "value_type")),
        left: (expr)(get(v, "left")),
        operator: (s)(get(v, "operator")),
        right: (expr)(get(v, "right")),
    }
}

#[allow(non_snake_case)]
pub fn dec_BetweenIR(v: &V) -> BetweenIR {
    BetweenIR {
        span: (|v| Arc::new(dec_SourceSpan(v)))(get(v, "span")),
        value_type: (|v| Arc::new(dec_TypeRefIR(v)))(get(v, "value_type")),
        value: (expr)(get(v, "value")),
        lower: (expr)(get(v, "lower")),
        upper: (expr)(get(v, "upper")),
    }
}

#[allow(non_snake_case)]
pub fn dec_IsNullIR(v: &V) -> IsNullIR {
    IsNullIR {
        span: (|v| Arc::new(dec_SourceSpan(v)))(get(v, "span")),
        value_type: (|v| Arc::new(dec_TypeRefIR(v)))(get(v, "value_type")),
        value: (expr)(get(v, "value")),
        negated: (b)(get(v, "negated")),
    }
}

#[allow(non_snake_case)]
pub fn dec_TypeIR(v: &V) -> TypeIR {
    TypeIR {
        symbol: (|v| Arc::new(dec_SymbolId(v)))(get(v, "symbol")),
        name: (s)(get(v, "name")),
        declared_type: (|v| Arc::new(dec_TypeRefIR(v)))(get(v, "declared_type")),
        canonical_type: (|v| Arc::new(dec_TypeRefIR(v)))(get(v, "canonical_type")),
        span: (|v| Arc::new(dec_SourceSpan(v)))(get(v, "span")),
    }
}

#[allow(non_snake_case)]
pub fn dec_EnumIR(v: &V) -> EnumIR {
    EnumIR {
        symbol: (|v| Arc::new(dec_SymbolId(v)))(get(v, "symbol")),
        name: (s)(get(v, "name")),
        members: (|v| list(v, s))(get(v, "members")),
        span: (|v| Arc::new(dec_SourceSpan(v)))(get(v, "span")),
    }
}

#[allow(non_snake_case)]
pub fn dec_ShapeFieldDeriveIR(v: &V) -> ShapeFieldDeriveIR {
    ShapeFieldDeriveIR {
        expression: (expr)(get(v, "expression")),
        span: (|v| Arc::new(dec_SourceSpan(v)))(get(v, "span")),
    }
}

#[allow(non_snake_case)]
pub fn dec_ShapeFieldIR(v: &V) -> ShapeFieldIR {
    ShapeFieldIR {
        name: (s)(get(v, "name")),
        type_ref: (|v| Arc::new(dec_TypeRefIR(v)))(get(v, "type_ref")),
        nullability: (|v| en(NullabilityIR::ALL, NullabilityIR::value, v))(get(v, "nullability")),
        span: (|v| Arc::new(dec_SourceSpan(v)))(get(v, "span")),
        derive: (|v| opt(v, |v| Arc::new(dec_ShapeFieldDeriveIR(v))))(get(v, "derive")),
    }
}

#[allow(non_snake_case)]
pub fn dec_ShapeCheckIR(v: &V) -> ShapeCheckIR {
    ShapeCheckIR {
        name: (s)(get(v, "name")),
        expression: (expr)(get(v, "expression")),
        span: (|v| Arc::new(dec_SourceSpan(v)))(get(v, "span")),
    }
}

#[allow(non_snake_case)]
pub fn dec_ShapeUniqueIR(v: &V) -> ShapeUniqueIR {
    ShapeUniqueIR {
        name: (s)(get(v, "name")),
        fields: (|v| list(v, s))(get(v, "fields")),
        span: (|v| Arc::new(dec_SourceSpan(v)))(get(v, "span")),
    }
}

#[allow(non_snake_case)]
pub fn dec_ShapeIndexIR(v: &V) -> ShapeIndexIR {
    ShapeIndexIR {
        name: (s)(get(v, "name")),
        fields: (|v| list(v, s))(get(v, "fields")),
        predicate: (|v| opt(v, expr))(get(v, "predicate")),
        span: (|v| Arc::new(dec_SourceSpan(v)))(get(v, "span")),
    }
}

#[allow(non_snake_case)]
pub fn dec_ShapeIR(v: &V) -> ShapeIR {
    ShapeIR {
        symbol: (|v| Arc::new(dec_SymbolId(v)))(get(v, "symbol")),
        name: (s)(get(v, "name")),
        fields: (|v| list(v, |v| Arc::new(dec_ShapeFieldIR(v))))(get(v, "fields")),
        span: (|v| Arc::new(dec_SourceSpan(v)))(get(v, "span")),
        items: (|v| list(v, shape_item))(get(v, "items")),
    }
}

#[allow(non_snake_case)]
pub fn dec_ParameterIR(v: &V) -> ParameterIR {
    ParameterIR {
        name: (s)(get(v, "name")),
        type_ref: (|v| Arc::new(dec_TypeRefIR(v)))(get(v, "type_ref")),
        span: (|v| Arc::new(dec_SourceSpan(v)))(get(v, "span")),
    }
}

#[allow(non_snake_case)]
pub fn dec_ConstraintIR(v: &V) -> ConstraintIR {
    ConstraintIR {
        symbol: (|v| Arc::new(dec_SymbolId(v)))(get(v, "symbol")),
        name: (s)(get(v, "name")),
        parameters: (|v| list(v, |v| Arc::new(dec_ParameterIR(v))))(get(v, "parameters")),
        return_type: (|v| Arc::new(dec_TypeRefIR(v)))(get(v, "return_type")),
        body: (expr)(get(v, "body")),
        span: (|v| Arc::new(dec_SourceSpan(v)))(get(v, "span")),
    }
}

#[allow(non_snake_case)]
pub fn dec_DeriveIR(v: &V) -> DeriveIR {
    DeriveIR {
        symbol: (|v| Arc::new(dec_SymbolId(v)))(get(v, "symbol")),
        name: (s)(get(v, "name")),
        parameters: (|v| list(v, |v| Arc::new(dec_ParameterIR(v))))(get(v, "parameters")),
        return_type: (|v| Arc::new(dec_TypeRefIR(v)))(get(v, "return_type")),
        body: (expr)(get(v, "body")),
        span: (|v| Arc::new(dec_SourceSpan(v)))(get(v, "span")),
    }
}

#[allow(non_snake_case)]
pub fn dec_ConnectorIR(v: &V) -> ConnectorIR {
    ConnectorIR {
        name: (s)(get(v, "name")),
        arguments: (|v| list(v, static_value))(get(v, "arguments")),
        span: (|v| Arc::new(dec_SourceSpan(v)))(get(v, "span")),
    }
}

#[allow(non_snake_case)]
pub fn dec_SourceIR(v: &V) -> SourceIR {
    SourceIR {
        symbol: (|v| Arc::new(dec_SymbolId(v)))(get(v, "symbol")),
        name: (s)(get(v, "name")),
        shape_symbol: (|v| opt(v, |v| Arc::new(dec_SymbolId(v))))(get(v, "shape_symbol")),
        row_schema: (|v| Arc::new(dec_RowSchemaIR(v)))(get(v, "row_schema")),
        connector: (|v| Arc::new(dec_ConnectorIR(v)))(get(v, "connector")),
        span: (|v| Arc::new(dec_SourceSpan(v)))(get(v, "span")),
    }
}

#[allow(non_snake_case)]
pub fn dec_RelationSourceIR(v: &V) -> RelationSourceIR {
    RelationSourceIR {
        target: (|v| Arc::new(dec_SymbolId(v)))(get(v, "target")),
        name: (s)(get(v, "name")),
        span: (|v| Arc::new(dec_SourceSpan(v)))(get(v, "span")),
    }
}

#[allow(non_snake_case)]
pub fn dec_RelationInputIR(v: &V) -> RelationInputIR {
    RelationInputIR {
        ordinal: (int)(get(v, "ordinal")),
        role: (|v| en(RelationInputRoleIR::ALL, RelationInputRoleIR::value, v))(get(v, "role")),
        target: (|v| Arc::new(dec_SymbolId(v)))(get(v, "target")),
        binding: (s)(get(v, "binding")),
        visible: (b)(get(v, "visible")),
        span: (|v| Arc::new(dec_SourceSpan(v)))(get(v, "span")),
    }
}

#[allow(non_snake_case)]
pub fn dec_JoinEqualityIR(v: &V) -> JoinEqualityIR {
    JoinEqualityIR {
        left: (|v| Arc::new(dec_FieldRefIR(v)))(get(v, "left")),
        right: (|v| Arc::new(dec_FieldRefIR(v)))(get(v, "right")),
    }
}

#[allow(non_snake_case)]
pub fn dec_JoinHopIR(v: &V) -> JoinHopIR {
    JoinHopIR {
        relationship: (s)(get(v, "relationship")),
        left_input: (int)(get(v, "left_input")),
        right_input: (int)(get(v, "right_input")),
        equalities: (|v| list(v, |v| Arc::new(dec_JoinEqualityIR(v))))(get(v, "equalities")),
        span: (|v| Arc::new(dec_SourceSpan(v)))(get(v, "span")),
    }
}

#[allow(non_snake_case)]
pub fn dec_JoinIR(v: &V) -> JoinIR {
    JoinIR {
        ordinal: (int)(get(v, "ordinal")),
        kind: (|v| en(JoinKindIR::ALL, JoinKindIR::value, v))(get(v, "kind")),
        source_input: (int)(get(v, "source_input")),
        source_inferred: (b)(get(v, "source_inferred")),
        target_input: (int)(get(v, "target_input")),
        hops: (|v| list(v, |v| Arc::new(dec_JoinHopIR(v))))(get(v, "hops")),
        condition: (|v| opt(v, expr))(get(v, "condition")),
        null_extends: (|v| list(v, int))(get(v, "null_extends")),
        span: (|v| Arc::new(dec_SourceSpan(v)))(get(v, "span")),
        latest: (|v| opt(v, |v| Arc::new(dec_FieldRefIR(v))))(get(v, "latest")),
    }
}

#[allow(non_snake_case)]
pub fn dec_FilterIR(v: &V) -> FilterIR {
    FilterIR {
        expression: (expr)(get(v, "expression")),
        span: (|v| Arc::new(dec_SourceSpan(v)))(get(v, "span")),
    }
}

#[allow(non_snake_case)]
pub fn dec_ResultPredicateIR(v: &V) -> ResultPredicateIR {
    ResultPredicateIR {
        expression: (expr)(get(v, "expression")),
        span: (|v| Arc::new(dec_SourceSpan(v)))(get(v, "span")),
    }
}

#[allow(non_snake_case)]
pub fn dec_QualifyIR(v: &V) -> QualifyIR {
    QualifyIR {
        expression: (expr)(get(v, "expression")),
        span: (|v| Arc::new(dec_SourceSpan(v)))(get(v, "span")),
    }
}

#[allow(non_snake_case)]
pub fn dec_ProjectionIR(v: &V) -> ProjectionIR {
    ProjectionIR {
        name: (|v| opt(v, s))(get(v, "name")),
        expression: (expr)(get(v, "expression")),
        type_ref: (|v| opt(v, |v| Arc::new(dec_TypeRefIR(v))))(get(v, "type_ref")),
        span: (|v| Arc::new(dec_SourceSpan(v)))(get(v, "span")),
    }
}

#[allow(non_snake_case)]
pub fn dec_WindowFunctionIdentityIR(v: &V) -> WindowFunctionIdentityIR {
    WindowFunctionIdentityIR {
        namespace: (|v| list(v, s))(get(v, "namespace")),
        name: (s)(get(v, "name")),
        role: (|v| en(WindowFunctionRoleIR::ALL, WindowFunctionRoleIR::value, v))(get(v, "role")),
    }
}

#[allow(non_snake_case)]
pub fn dec_WindowOrderItemIR(v: &V) -> WindowOrderItemIR {
    WindowOrderItemIR {
        expression: (expr)(get(v, "expression")),
        direction: (|v| en(OrderDirectionIR::ALL, OrderDirectionIR::value, v))(get(v, "direction")),
        direction_is_explicit: (b)(get(v, "direction_is_explicit")),
        nulls_first: lookup(v, "nulls_first").is_some_and(b),
        span: (|v| Arc::new(dec_SourceSpan(v)))(get(v, "span")),
    }
}

#[allow(non_snake_case)]
pub fn dec_WindowFrameBoundIR(v: &V) -> WindowFrameBoundIR {
    WindowFrameBoundIR {
        kind: (|v| {
            en(
                WindowFrameBoundKindIR::ALL,
                WindowFrameBoundKindIR::value,
                v,
            )
        })(get(v, "kind")),
        offset: (|v| opt(v, expr))(get(v, "offset")),
    }
}

#[allow(non_snake_case)]
pub fn dec_WindowFrameIR(v: &V) -> WindowFrameIR {
    WindowFrameIR {
        unit: (|v| en(WindowFrameUnitIR::ALL, WindowFrameUnitIR::value, v))(get(v, "unit")),
        start: (|v| Arc::new(dec_WindowFrameBoundIR(v)))(get(v, "start")),
        end: (|v| Arc::new(dec_WindowFrameBoundIR(v)))(get(v, "end")),
        exclusion: (|v| {
            en(
                WindowFrameExclusionIR::ALL,
                WindowFrameExclusionIR::value,
                v,
            )
        })(get(v, "exclusion")),
        frame_is_explicit: (b)(get(v, "frame_is_explicit")),
        end_is_explicit: (b)(get(v, "end_is_explicit")),
        exclusion_is_explicit: (b)(get(v, "exclusion_is_explicit")),
    }
}

#[allow(non_snake_case)]
pub fn dec_WindowRelationOccurrenceIR(v: &V) -> WindowRelationOccurrenceIR {
    WindowRelationOccurrenceIR {
        symbol: (|v| Arc::new(dec_SymbolId(v)))(get(v, "symbol")),
        span: (|v| Arc::new(dec_SourceSpan(v)))(get(v, "span")),
    }
}

#[allow(non_snake_case)]
pub fn dec_NamedWindowOccurrenceIR(v: &V) -> NamedWindowOccurrenceIR {
    NamedWindowOccurrenceIR {
        owner: (|v| Arc::new(dec_WindowRelationOccurrenceIR(v)))(get(v, "owner")),
        ordinal: (int)(get(v, "ordinal")),
        span: (|v| Arc::new(dec_SourceSpan(v)))(get(v, "span")),
    }
}

#[allow(non_snake_case)]
pub fn dec_NamedWindowBaseIR(v: &V) -> NamedWindowBaseIR {
    NamedWindowBaseIR {
        spelling: (s)(get(v, "spelling")),
        target: (|v| Arc::new(dec_NamedWindowOccurrenceIR(v)))(get(v, "target")),
    }
}

#[allow(non_snake_case)]
pub fn dec_NamedWindowLocalSpecIR(v: &V) -> NamedWindowLocalSpecIR {
    NamedWindowLocalSpecIR {
        partition_by: (|v| list(v, expr))(get(v, "partition_by")),
        order_by: (|v| list(v, |v| Arc::new(dec_WindowOrderItemIR(v))))(get(v, "order_by")),
        frame: (|v| opt(v, |v| Arc::new(dec_WindowFrameIR(v))))(get(v, "frame")),
        span: (|v| Arc::new(dec_SourceSpan(v)))(get(v, "span")),
    }
}

#[allow(non_snake_case)]
pub fn dec_NamedWindowDeclarationIR(v: &V) -> NamedWindowDeclarationIR {
    NamedWindowDeclarationIR {
        occurrence: (|v| Arc::new(dec_NamedWindowOccurrenceIR(v)))(get(v, "occurrence")),
        name: (s)(get(v, "name")),
        base: (|v| opt(v, |v| Arc::new(dec_NamedWindowBaseIR(v))))(get(v, "base")),
        local_spec: (|v| Arc::new(dec_NamedWindowLocalSpecIR(v)))(get(v, "local_spec")),
        span: (|v| Arc::new(dec_SourceSpan(v)))(get(v, "span")),
    }
}

#[allow(non_snake_case)]
pub fn dec_WindowUseOccurrenceIR(v: &V) -> WindowUseOccurrenceIR {
    WindowUseOccurrenceIR {
        owner: (|v| Arc::new(dec_WindowRelationOccurrenceIR(v)))(get(v, "owner")),
        selected_output_ordinal: (int)(get(v, "selected_output_ordinal")),
        kind: (|v| en(WindowUseKindIR::ALL, WindowUseKindIR::value, v))(get(v, "kind")),
        span: (|v| Arc::new(dec_SourceSpan(v)))(get(v, "span")),
    }
}

#[allow(non_snake_case)]
pub fn dec_NamedWindowUseIR(v: &V) -> NamedWindowUseIR {
    NamedWindowUseIR {
        occurrence: (|v| Arc::new(dec_WindowUseOccurrenceIR(v)))(get(v, "occurrence")),
        target: (|v| Arc::new(dec_NamedWindowOccurrenceIR(v)))(get(v, "target")),
        reference_spelling: (s)(get(v, "reference_spelling")),
        local_spec: (|v| Arc::new(dec_NamedWindowLocalSpecIR(v)))(get(v, "local_spec")),
    }
}

#[allow(non_snake_case)]
pub fn dec_WindowSpecIR(v: &V) -> WindowSpecIR {
    WindowSpecIR {
        partition_by: (|v| list(v, expr))(get(v, "partition_by")),
        order_by: (|v| list(v, |v| Arc::new(dec_WindowOrderItemIR(v))))(get(v, "order_by")),
        span: (|v| Arc::new(dec_SourceSpan(v)))(get(v, "span")),
        frame: (|v| opt(v, |v| Arc::new(dec_WindowFrameIR(v))))(get(v, "frame")),
    }
}

#[allow(non_snake_case)]
pub fn dec_WindowCallIR(v: &V) -> WindowCallIR {
    WindowCallIR {
        span: (|v| Arc::new(dec_SourceSpan(v)))(get(v, "span")),
        value_type: (|v| Arc::new(dec_TypeRefIR(v)))(get(v, "value_type")),
        identity: (|v| Arc::new(dec_WindowFunctionIdentityIR(v)))(get(v, "identity")),
        arguments: (|v| list(v, expr))(get(v, "arguments")),
        spec: (|v| Arc::new(dec_WindowSpecIR(v)))(get(v, "spec")),
        null_treatment: (|v| {
            opt(v, |v| {
                en(WindowNullTreatmentIR::ALL, WindowNullTreatmentIR::value, v)
            })
        })(get(v, "null_treatment")),
        null_treatment_is_explicit: (b)(get(v, "null_treatment_is_explicit")),
        nth_direction: (|v| {
            opt(v, |v| {
                en(WindowNthDirectionIR::ALL, WindowNthDirectionIR::value, v)
            })
        })(get(v, "nth_direction")),
        nth_direction_is_explicit: (b)(get(v, "nth_direction_is_explicit")),
        named_use: (|v| opt(v, |v| Arc::new(dec_NamedWindowUseIR(v))))(get(v, "named_use")),
    }
}

#[allow(non_snake_case)]
pub fn dec_AggregateWindowCallIR(v: &V) -> AggregateWindowCallIR {
    AggregateWindowCallIR {
        span: (|v| Arc::new(dec_SourceSpan(v)))(get(v, "span")),
        value_type: (|v| Arc::new(dec_TypeRefIR(v)))(get(v, "value_type")),
        function: (s)(get(v, "function")),
        arguments: (|v| list(v, expr))(get(v, "arguments")),
        spec: (|v| Arc::new(dec_WindowSpecIR(v)))(get(v, "spec")),
        named_use: (|v| opt(v, |v| Arc::new(dec_NamedWindowUseIR(v))))(get(v, "named_use")),
        or_zero: lookup(v, "or_zero").is_some_and(b), // since 0.2.9
    }
}

#[allow(non_snake_case)]
pub fn dec_OrderItemIR(v: &V) -> OrderItemIR {
    OrderItemIR {
        expression: (expr)(get(v, "expression")),
        direction: (|v| en(OrderDirectionIR::ALL, OrderDirectionIR::value, v))(get(v, "direction")),
        nulls_first: lookup(v, "nulls_first").is_some_and(b),
        span: (|v| Arc::new(dec_SourceSpan(v)))(get(v, "span")),
    }
}

#[allow(non_snake_case)]
pub fn dec_LimitIR(v: &V) -> LimitIR {
    LimitIR {
        value: (int)(get(v, "value")),
        span: (|v| Arc::new(dec_SourceSpan(v)))(get(v, "span")),
    }
}

#[allow(non_snake_case)]
pub fn dec_RelationIR(v: &V) -> RelationIR {
    RelationIR {
        symbol: (|v| Arc::new(dec_SymbolId(v)))(get(v, "symbol")),
        name: (s)(get(v, "name")),
        kind: (|v| en(RelationKindIR::ALL, RelationKindIR::value, v))(get(v, "kind")),
        source: (|v| Arc::new(dec_RelationSourceIR(v)))(get(v, "source")),
        filter: (|v| opt(v, |v| Arc::new(dec_FilterIR(v))))(get(v, "filter")),
        // Older IR witnesses predate single-file DISTINCT.
        distinct: lookup(v, "distinct").and_then(|v| opt(v, |v| Arc::new(dec_SourceSpan(v)))),
        projections: (|v| list(v, |v| Arc::new(dec_ProjectionIR(v))))(get(v, "projections")),
        row_schema: (|v| Arc::new(dec_RowSchemaIR(v)))(get(v, "row_schema")),
        span: (|v| Arc::new(dec_SourceSpan(v)))(get(v, "span")),
        order_by: (|v| list(v, |v| Arc::new(dec_OrderItemIR(v))))(get(v, "order_by")),
        limit: (|v| opt(v, |v| Arc::new(dec_LimitIR(v))))(get(v, "limit")),
        group_keys: (|v| list(v, expr))(get(v, "group_keys")),
        // Older IR witnesses predate grouping sets.
        grouping_sets: Vec::new(),
        result_predicate: (|v| opt(v, |v| Arc::new(dec_ResultPredicateIR(v))))(get(
            v,
            "result_predicate",
        )),
        qualify: (|v| opt(v, |v| Arc::new(dec_QualifyIR(v))))(get(v, "qualify")),
        named_windows: (|v| list(v, |v| Arc::new(dec_NamedWindowDeclarationIR(v))))(get(
            v,
            "named_windows",
        )),
        inputs: (|v| list(v, |v| Arc::new(dec_RelationInputIR(v))))(get(v, "inputs")),
        joins: (|v| list(v, |v| Arc::new(dec_JoinIR(v))))(get(v, "joins")),
        // Older IR witnesses predate single-file set operations.
        set: None,
    }
}

#[allow(non_snake_case)]
pub fn dec_ScriptIR(v: &V) -> ScriptIR {
    ScriptIR {
        definitions: (|v| list(v, definition))(get(v, "definitions")),
    }
}

pub fn expr(v: &V) -> ExpressionIR {
    match class(v) {
        "AggregateCallIR" => ExpressionIR::AggregateCallIR(Arc::new(dec_AggregateCallIR(v))),
        "LiteralIR" => ExpressionIR::LiteralIR(Arc::new(dec_LiteralIR(v))),
        "FieldRefIR" => ExpressionIR::FieldRefIR(Arc::new(dec_FieldRefIR(v))),
        "AnyFieldIR" => ExpressionIR::AnyFieldIR(Arc::new(dec_AnyFieldIR(v))),
        "ExistsIR" => ExpressionIR::ExistsIR(Arc::new(dec_ExistsIR(v))),
        "CallIR" => ExpressionIR::CallIR(Arc::new(dec_CallIR(v))),
        "UnaryIR" => ExpressionIR::UnaryIR(Arc::new(dec_UnaryIR(v))),
        "ConditionalIR" => ExpressionIR::ConditionalIR(Arc::new(dec_ConditionalIR(v))),
        "MembershipIR" => ExpressionIR::MembershipIR(Arc::new(dec_MembershipIR(v))),
        "CastIR" => ExpressionIR::CastIR(Arc::new(dec_CastIR(v))),
        "BinaryIR" => ExpressionIR::BinaryIR(Arc::new(dec_BinaryIR(v))),
        "ComparisonIR" => ExpressionIR::ComparisonIR(Arc::new(dec_ComparisonIR(v))),
        "BetweenIR" => ExpressionIR::BetweenIR(Arc::new(dec_BetweenIR(v))),
        "IsNullIR" => ExpressionIR::IsNullIR(Arc::new(dec_IsNullIR(v))),
        "WindowCallIR" => ExpressionIR::WindowCallIR(Arc::new(dec_WindowCallIR(v))),
        "AggregateWindowCallIR" => {
            ExpressionIR::AggregateWindowCallIR(Arc::new(dec_AggregateWindowCallIR(v)))
        }
        other => panic!("not a ExpressionIR: {other}"),
    }
}

pub fn definition(v: &V) -> DefinitionIR {
    match class(v) {
        "TypeIR" => DefinitionIR::TypeIR(Arc::new(dec_TypeIR(v))),
        "EnumIR" => DefinitionIR::EnumIR(Arc::new(dec_EnumIR(v))),
        "ShapeIR" => DefinitionIR::ShapeIR(Arc::new(dec_ShapeIR(v))),
        "ConstraintIR" => DefinitionIR::ConstraintIR(Arc::new(dec_ConstraintIR(v))),
        "DeriveIR" => DefinitionIR::DeriveIR(Arc::new(dec_DeriveIR(v))),
        "SourceIR" => DefinitionIR::SourceIR(Arc::new(dec_SourceIR(v))),
        "RelationIR" => DefinitionIR::RelationIR(Arc::new(dec_RelationIR(v))),
        other => panic!("not a DefinitionIR: {other}"),
    }
}

pub fn shape_item(v: &V) -> ShapeItemIR {
    match class(v) {
        "ShapeFieldIR" => ShapeItemIR::ShapeFieldIR(Arc::new(dec_ShapeFieldIR(v))),
        "ShapeCheckIR" => ShapeItemIR::ShapeCheckIR(Arc::new(dec_ShapeCheckIR(v))),
        "ShapeUniqueIR" => ShapeItemIR::ShapeUniqueIR(Arc::new(dec_ShapeUniqueIR(v))),
        "ShapeIndexIR" => ShapeItemIR::ShapeIndexIR(Arc::new(dec_ShapeIndexIR(v))),
        other => panic!("not a ShapeItemIR: {other}"),
    }
}
