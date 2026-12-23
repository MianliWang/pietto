//! Forged-input ports of lane l5fp-emit1 (L5-FORGE-INDEX §4) whose refusal sits in the
//! file-mode SQL emitters: one submodule per Python test file, each test's first doc line
//! naming its Python test (base `c32efdd`). Script IR is built from the test's own source text
//! (parse -> analyze -> `build_ir`), then the definition or expression the Python test replaces
//! is rebuilt with the same forged field; hand-built expressions use the same constructors.

use std::sync::Arc;

use pietto_diag::errors::{Diagnostic, Severity, StrOrPath};
use pietto_ir::ir::model::{
    BinaryIR, CallIR, ComparisonIR, DefinitionIR, ExpressionIR, FieldRefIR, FilterIR, LiteralIR,
    NullabilityIR, RelationIR, ScriptIR, SourceIR, SourceSpan, StaticValue, SymbolId,
    SymbolNamespace, TypeKindIR, TypeRefIR, UnaryIR,
};
use pietto_sql::sql::model::SqlResult;
use pyvalue::PyStr;

#[path = "forge_l5fp_emit1/test_sql_join_emission.rs"]
mod test_sql_join_emission;
#[path = "forge_l5fp_emit1/test_sql_mysql_api.rs"]
mod test_sql_mysql_api;
#[path = "forge_l5fp_emit1/test_sql_mysql_relations.rs"]
mod test_sql_mysql_relations;
#[path = "forge_l5fp_emit1/test_sql_postgres_api.rs"]
mod test_sql_postgres_api;
#[path = "forge_l5fp_emit1/test_sql_postgres_artifact_formatting.rs"]
mod test_sql_postgres_artifact_formatting;
#[path = "forge_l5fp_emit1/test_sql_postgres_expressions.rs"]
mod test_sql_postgres_expressions;
#[path = "forge_l5fp_emit1/test_sql_postgres_metadata.rs"]
mod test_sql_postgres_metadata;
#[path = "forge_l5fp_emit1/test_sql_postgres_relation_dependencies.rs"]
mod test_sql_postgres_relation_dependencies;
#[path = "forge_l5fp_emit1/test_sql_postgres_relations.rs"]
mod test_sql_postgres_relations;
#[path = "forge_l5fp_emit1/test_sql_window_aggregate.rs"]
mod test_sql_window_aggregate;

/// The tests' `_compile` / `_compile_ir`: parse at `path`, analyse without an error, lower the
/// parsed AST (`normalized`: the analysed script, as the CLI does for JOINs) without a diagnostic.
pub fn compile_at(source: &str, path: &str, normalized: bool) -> ScriptIR {
    let path = PyStr::from(path);
    let parsed = pietto_syntax::parser_api::parse_source(source, Some(StrOrPath::Str(&path)));
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let mut nodes = parsed.nodes;
    let script = parsed.ast.expect("an AST");
    let semantic = pietto_semantic::semantic::analyzer::analyze(&mut nodes, script, None);
    assert!(
        (semantic.diagnostics.iter()).all(|d| d.severity != Severity::Error),
        "{:?}",
        semantic.diagnostics
    );
    let root = if normalized {
        semantic.script.expect("a normalized script")
    } else {
        script
    };
    let lowered = pietto_ir::ir::builder::build_ir(&nodes, root, &semantic.model).expect("IR");
    assert!(lowered.diagnostics.is_empty(), "{:?}", lowered.diagnostics);
    lowered.ir.as_deref().expect("IR").clone()
}

/// `_definition(script_ir, SourceIR, name)`.
pub fn source_named(script_ir: &ScriptIR, name: &str) -> Arc<SourceIR> {
    (script_ir.definitions.iter())
        .find_map(|d| match d {
            DefinitionIR::SourceIR(s) if s.name == name => Some(s.clone()),
            _ => None,
        })
        .expect("the source")
}

/// `_definition(script_ir, RelationIR, name)`.
pub fn relation_named(script_ir: &ScriptIR, name: &str) -> Arc<RelationIR> {
    (script_ir.definitions.iter())
        .find_map(|d| match d {
            DefinitionIR::RelationIR(r) if r.name == name => Some(r.clone()),
            _ => None,
        })
        .expect("the relation")
}

/// The same definition object (`definition is old`).
fn same(a: &DefinitionIR, b: &DefinitionIR) -> bool {
    match (a, b) {
        (DefinitionIR::SourceIR(a), DefinitionIR::SourceIR(b)) => Arc::ptr_eq(a, b),
        (DefinitionIR::RelationIR(a), DefinitionIR::RelationIR(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

/// `ScriptIR(definitions=tuple(new if definition is old else definition ...))`.
pub fn swapped(script_ir: &ScriptIR, pairs: &[(DefinitionIR, DefinitionIR)]) -> ScriptIR {
    ScriptIR {
        definitions: (script_ir.definitions.iter())
            .map(|d| {
                (pairs.iter())
                    .find(|(old, _)| same(old, d))
                    .map_or_else(|| d.clone(), |(_, new)| new.clone())
            })
            .collect(),
    }
}

/// `replace(source, connector=replace(source.connector, name=..., arguments=...))`.
pub fn with_connector(
    source: &SourceIR,
    name: Option<&str>,
    arguments: Option<Vec<StaticValue>>,
) -> Arc<SourceIR> {
    let mut connector = (*source.connector).clone();
    if let Some(name) = name {
        connector.name = name.to_owned();
    }
    if let Some(arguments) = arguments {
        connector.arguments = arguments;
    }
    Arc::new(SourceIR {
        connector: Arc::new(connector),
        ..source.clone()
    })
}

/// `replace(relation, projections=(replace(relation.projections[0], expression=e),))`.
pub fn with_first_projection(relation: &RelationIR, expression: ExpressionIR) -> Arc<RelationIR> {
    let projection = pietto_ir::ir::model::ProjectionIR {
        expression,
        ..(*relation.projections[0]).clone()
    };
    Arc::new(RelationIR {
        projections: vec![Arc::new(projection)],
        ..relation.clone()
    })
}

/// `replace(relation, filter=replace(filter, expression=replace(comparison, right=replace(literal,
/// value=value))))`.
pub fn with_filter_literal(relation: &RelationIR, value: &str) -> Arc<RelationIR> {
    let filter = relation.filter.as_ref().expect("a filter");
    let ExpressionIR::ComparisonIR(comparison) = &filter.expression else {
        panic!("a ComparisonIR")
    };
    let ExpressionIR::LiteralIR(literal) = &comparison.right else {
        panic!("a LiteralIR")
    };
    let right = ExpressionIR::LiteralIR(Arc::new(LiteralIR {
        value: s(value),
        ..(**literal).clone()
    }));
    let expression = ExpressionIR::ComparisonIR(Arc::new(ComparisonIR {
        right,
        ..(**comparison).clone()
    }));
    Arc::new(RelationIR {
        filter: Some(Arc::new(FilterIR {
            expression,
            ..(**filter).clone()
        })),
        ..relation.clone()
    })
}

/// `replace(call, callee=callee, callee_symbol=SymbolId(CALLABLE, callee))` of the first projection.
pub fn with_first_callee(relation: &RelationIR, callee: &str, symbol: bool) -> Arc<RelationIR> {
    let ExpressionIR::CallIR(call) = &relation.projections[0].expression else {
        panic!("a CallIR")
    };
    let mut call = (**call).clone();
    call.callee = callee.into();
    if symbol {
        call.callee_symbol = Some(callable(callee));
    }
    with_first_projection(relation, ExpressionIR::CallIR(Arc::new(call)))
}

pub fn src(source: &Arc<SourceIR>) -> DefinitionIR {
    DefinitionIR::SourceIR(source.clone())
}

pub fn rel(relation: &Arc<RelationIR>) -> DefinitionIR {
    DefinitionIR::RelationIR(relation.clone())
}

pub fn postgres(script_ir: &ScriptIR) -> SqlResult {
    pietto_sql::sql::postgres::emit_postgres_sql(script_ir)
}

pub fn mysql(script_ir: &ScriptIR) -> SqlResult {
    pietto_sql::sql::mysql::emit_mysql_sql(script_ir, false).expect("a MySQL result")
}

/// A diagnostic message as text.
pub fn text(diagnostic: &Diagnostic) -> &str {
    diagnostic.message.as_str().expect("UTF-8 message")
}

/// `[artifact.name for artifact in result.artifacts]`.
pub fn names(result: &SqlResult) -> Vec<&str> {
    result.artifacts.iter().map(|a| a.name.as_str()).collect()
}

/// `[diagnostic.code for diagnostic in result.diagnostics]`.
pub fn codes(result: &SqlResult) -> Vec<&str> {
    result.diagnostics.iter().map(|d| d.code.as_str()).collect()
}

/// The first diagnostic whose message names `needle`.
pub fn diagnostic_naming<'a>(result: &'a SqlResult, needle: &str) -> &'a Diagnostic {
    (result.diagnostics.iter())
        .find(|d| text(d).contains(needle))
        .expect("a diagnostic naming the definition")
}

/// `_diagnostic_definition_name`: the message head's last `: `-separated part.
pub fn definition_name(diagnostic: &Diagnostic) -> &str {
    let head = text(diagnostic).split('.').next().unwrap_or_default();
    head.rsplit(": ").next().unwrap_or_default()
}

/// `SPAN` of the hand-built expression tests.
pub fn span(path: &str) -> Arc<SourceSpan> {
    Arc::new(SourceSpan {
        path: Some(path.into()),
        line: 1,
        column: 1,
        end_line: 1,
        end_column: 2,
    })
}

/// A `TypeRefIR` without symbols (`UNKNOWN_TYPE`, `INT_TYPE`, `FLOAT_TYPE`).
pub fn plain_type(name: &str, kind: TypeKindIR, nullability: NullabilityIR) -> Arc<TypeRefIR> {
    Arc::new(TypeRefIR {
        symbol: None,
        canonical_symbol: None,
        declared_name: name.into(),
        canonical_name: name.into(),
        kind,
        canonical_kind: kind,
        nullability,
        digits: Default::default(),
    })
}

/// `_builtin_type(name, nullability)`: a builtin with its type symbol.
pub fn builtin(name: &str, nullability: NullabilityIR) -> Arc<TypeRefIR> {
    let symbol = Arc::new(SymbolId {
        namespace: SymbolNamespace::Type,
        name: name.into(),
    });
    Arc::new(TypeRefIR {
        symbol: Some(symbol.clone()),
        canonical_symbol: Some(symbol),
        declared_name: name.into(),
        canonical_name: name.into(),
        kind: TypeKindIR::Builtin,
        canonical_kind: TypeKindIR::Builtin,
        nullability,
        digits: Default::default(),
    })
}

pub fn callable(name: &str) -> Arc<SymbolId> {
    Arc::new(SymbolId {
        namespace: SymbolNamespace::Callable,
        name: name.into(),
    })
}

pub fn literal_at(
    span: &Arc<SourceSpan>,
    value_type: &Arc<TypeRefIR>,
    value: StaticValue,
) -> ExpressionIR {
    ExpressionIR::LiteralIR(Arc::new(LiteralIR {
        span: span.clone(),
        value_type: value_type.clone(),
        value,
    }))
}

pub fn field_at(span: &Arc<SourceSpan>, value_type: &Arc<TypeRefIR>, name: &str) -> ExpressionIR {
    ExpressionIR::FieldRefIR(Arc::new(FieldRefIR {
        span: span.clone(),
        value_type: value_type.clone(),
        name: name.into(),
        qualifier: vec![],
        field: None,
    }))
}

pub fn call_at(
    span: &Arc<SourceSpan>,
    value_type: &Arc<TypeRefIR>,
    callee: &str,
    callee_symbol: Option<Arc<SymbolId>>,
    arguments: Vec<ExpressionIR>,
) -> ExpressionIR {
    ExpressionIR::CallIR(Arc::new(CallIR {
        span: span.clone(),
        value_type: value_type.clone(),
        callee: callee.into(),
        callee_symbol,
        arguments,
    }))
}

pub fn unary_at(
    span: &Arc<SourceSpan>,
    value_type: &Arc<TypeRefIR>,
    operator: &str,
    operand: ExpressionIR,
) -> ExpressionIR {
    ExpressionIR::UnaryIR(Arc::new(UnaryIR {
        span: span.clone(),
        value_type: value_type.clone(),
        operator: operator.into(),
        operand,
    }))
}

pub fn binary_at(
    span: &Arc<SourceSpan>,
    value_type: &Arc<TypeRefIR>,
    left: ExpressionIR,
    operator: &str,
    right: ExpressionIR,
) -> ExpressionIR {
    ExpressionIR::BinaryIR(Arc::new(BinaryIR {
        span: span.clone(),
        value_type: value_type.clone(),
        left,
        operator: operator.into(),
        right,
    }))
}

/// `replace(call, value_type=value_type)` of a `CallIR`.
pub fn retyped_call(expression: ExpressionIR, value_type: &Arc<TypeRefIR>) -> ExpressionIR {
    let ExpressionIR::CallIR(call) = expression else {
        panic!("a CallIR")
    };
    ExpressionIR::CallIR(Arc::new(CallIR {
        value_type: value_type.clone(),
        ..(*call).clone()
    }))
}

pub fn s(text: &str) -> StaticValue {
    StaticValue::Str(text.into())
}
