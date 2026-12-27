//! Mirror of `pietto.ir.lowering` (`src/pietto/ir/lowering.py`, 1659 lines; Pietto 191f0eed).
//!
//! Python's keyword arguments that every recursive call passes on unchanged are one [`Env`];
//! Python's exceptions are [`LoweringError`], raised where Python raises them and caught where
//! Python catches them. Each IR object runs its `__post_init__` where Python constructs it, in
//! Python's argument evaluation order, so the first failure is Python's.
#![allow(clippy::too_many_arguments, clippy::type_complexity)] // Python signatures kept (RS-6)

use std::collections::{BTreeSet, HashMap};
use std::ops::Deref;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    AnyExpr, Ast, AuthoredWindowFrame, AuthoredWindowFrameExclusion, AuthoredWindowFrameKind,
    CallExpr, CastExpr, Expr, Id, LiteralValue, NameOrDotted, NodeId, NodeKind, OrderItem,
    SourceDef, Span, TypeDef, TypeExpr, WindowExpr, WindowFrameBoundKind, WindowFrameUnit,
    WindowSpec, WindowUseKind,
};
use pietto_ast::window_identity::WindowFunctionRole;
use pietto_semantic::py::{FromClauseOrJoinClauseOrAnyExpr, SourceDefOrTableDefOrQueryDef};
use pietto_semantic::semantic::aggregates::{
    GROUP_TEST_AGGREGATE_NAMES, ORDERED_VALUE_AGGREGATE_NAMES, SUM_AGGREGATE_NAME, SumOverNothing,
    aggregate_composition_leaves, aggregate_reads_let_values,
    generator_aggregate_result_value_type, ordered_value_result, semantic_aggregate_call_name,
    semantic_aggregate_result_value_type, sum_over_nothing,
};
use pietto_semantic::semantic::analyzer::declared_digits;
use pietto_semantic::semantic::catalog::is_builtin_function_name;
use pietto_semantic::semantic::constant_expressions::constant_value;
use pietto_semantic::semantic::decimal_types::Digits;
use pietto_semantic::semantic::expressions::{
    _canonical_value_type, _reads_only_null, decimal_constant_type,
};
use pietto_semantic::semantic::generators::generator_of;
use pietto_semantic::semantic::grouping_sets::{is_flag, sets_of};
use pietto_semantic::semantic::inline_functions::_tree_nodes;
use pietto_semantic::semantic::model::{
    AnyFieldReadInfo, AnyValueSemanticInfo, EffectiveNullability, ResolvedType, RowField,
    RowSchema, SemanticModel, TypeKind, ValueType, ValueTypeKind,
};
use pietto_semantic::semantic::source_connectors::SINGLE_FILE_CONNECTORS;
use pietto_semantic::semantic::window_semantics as ws;
use pyvalue::{PyError, PyErrorKind};

use crate::ir::builder::_MissingSemanticFact;
use crate::ir::diagnostics::missing_semantic_fact_diagnostic;
use crate::ir::joins::{JoinLoweringError, JoinReads};
use crate::ir::model::*;
use crate::py::{
    JoinReadsOrAnyReads, WindowCallIROrAggregateWindowCallIR,
    WindowExpressionAnalysisOrAggregateWindowAnalysis,
};

/// `Mapping[str, RowField]`.
pub type FieldMap = IndexMap<String, Arc<RowField>>;
/// `Mapping[str, Expression]`: the `let:` bindings a relation expands. The row-level reads of
/// one binding share its lowered value, which holds no window and no aggregate call: a copy for
/// each read would take memory for the size of the value times its reads.
#[derive(Debug, Default)]
pub struct LetExpansions {
    bindings: IndexMap<String, Expr>,
    values: Mutex<LetValues>,
}

/// The lowered values of a relation's `let:` bindings over one set of join reads. The input
/// fields and the qualifier are the relation's, the same for each read.
#[derive(Debug, Default)]
struct LetValues {
    reads: Option<Arc<JoinReads>>,
    lowered: HashMap<String, ExpressionIR>,
}

impl Deref for LetExpansions {
    type Target = IndexMap<String, Expr>;

    fn deref(&self) -> &Self::Target {
        &self.bindings
    }
}

impl FromIterator<(String, Expr)> for LetExpansions {
    fn from_iter<T: IntoIterator<Item = (String, Expr)>>(bindings: T) -> Self {
        Self {
            bindings: bindings.into_iter().collect(),
            values: Mutex::default(),
        }
    }
}

impl LetExpansions {
    /// The values that reads in `env` share. A read of an unknown row or inside an `any()` test
    /// depends on where it stands and shares nothing.
    fn values(&self, env: &Env<'_>) -> Option<MutexGuard<'_, LetValues>> {
        let reads = match (env.fields, env.join_reads) {
            (Fields::Unknown(_), _) | (_, Some(JoinReadsOrAnyReads::AnyReads(_))) => return None,
            (_, Some(JoinReadsOrAnyReads::JoinReads(reads))) => Some(reads),
            (_, None) => None,
        };
        let mut values = self.values.lock().unwrap_or_else(PoisonError::into_inner);
        if values.reads.as_ref().map(Arc::as_ptr) != reads.map(Arc::as_ptr) {
            *values = LetValues {
                reads: reads.cloned(),
                lowered: HashMap::new(),
            };
        }
        Some(values)
    }
}

/// `Mapping[str, ExpressionIR]`: grouped window inputs by name.
pub type WindowInputs = IndexMap<String, ExpressionIR>;

/// `{}` for a `fields`, `let_expansions` or `window_input_expressions` given as None.
pub static EMPTY_FIELDS: LazyLock<FieldMap> = LazyLock::new(IndexMap::new);
pub static EMPTY_LETS: LazyLock<LetExpansions> = LazyLock::new(LetExpansions::default);
pub static EMPTY_WINDOW_INPUTS: LazyLock<WindowInputs> = LazyLock::new(IndexMap::new);

/// The exceptions IR lowering raises.
#[derive(Debug, Clone)]
pub enum LoweringError {
    LetExpansion(_LetExpansionLoweringError),
    Window(_WindowExpressionLoweringError),
    Join(JoinLoweringError),
    Missing(_MissingSemanticFact),
    /// An exception no IR code catches (an IR constructor's `ValueError`, a `TypeError`):
    /// it leaves `build_ir`.
    Py(PyError),
}

impl From<PyError> for LoweringError {
    fn from(error: PyError) -> Self {
        Self::Py(error)
    }
}

/// A lowering step's value or the exception it raised.
pub type Lowered<T> = Result<T, LoweringError>;

/// Construct `value`, running its `__post_init__` as the dataclass constructor does.
pub(crate) fn checked<T>(value: T, check: fn(&T) -> Result<(), PyError>) -> Lowered<Arc<T>> {
    check(&value)?;
    Ok(Arc::new(value))
}

/// `StrEnum(value)` of a value the enum lacks.
fn not_valid(value: &str, enum_name: &str) -> LoweringError {
    LoweringError::Py(PyError {
        kind: PyErrorKind::ValueError,
        message: format!("'{value}' is not a valid {enum_name}"),
    })
}

fn let_error(expression: Expr, fact: &str) -> LoweringError {
    LoweringError::LetExpansion(_LetExpansionLoweringError {
        expression,
        fact: fact.to_owned(),
    })
}

fn window_error(expression: Id<WindowExpr>, fact: &str) -> LoweringError {
    LoweringError::Window(_WindowExpressionLoweringError {
        expression: Expr::WindowExpr(expression),
        fact: fact.to_owned(),
    })
}

/// `node.span` of any expression.
pub(crate) fn span_of(ast: &Ast, raw: NodeId) -> &Span {
    pietto_semantic::py::span(ast, raw)
}

/// `.name` of a source, table or query.
pub(crate) fn relation_name<'a>(ast: &'a Ast, relation: &SourceDefOrTableDefOrQueryDef) -> &'a str {
    match relation {
        SourceDefOrTableDefOrQueryDef::SourceDef(id) => &ast.get(*id).name,
        SourceDefOrTableDefOrQueryDef::TableDef(id) => &ast.get(*id).name,
        SourceDefOrTableDefOrQueryDef::QueryDef(id) => &ast.get(*id).name,
    }
}

/// A Decimal constant, which is the literal of its value written with the places of its type,
/// under its sign; None for any other conversion.
pub(crate) fn decimal_constant(
    ast: &Ast,
    expression: Id<CastExpr>,
    span: &Arc<SourceSpan>,
    value_type: &Arc<TypeRefIR>,
) -> Option<ExpressionIR> {
    decimal_constant_type(ast, expression)?;
    let places = usize::try_from(value_type.digits.0?.scale).ok()?;
    let number = constant_value(ast, ast.get(expression).value)?;
    let (negative, value) = number.at_scale(places)?.written()?;
    let literal = ExpressionIR::LiteralIR(Arc::new(LiteralIR {
        value: static_value(&value),
        span: Arc::clone(span),
        value_type: Arc::clone(value_type),
    }));
    Some(if negative {
        ExpressionIR::UnaryIR(Arc::new(UnaryIR {
            operand: literal,
            operator: "-".to_owned(),
            span: Arc::clone(span),
            value_type: Arc::clone(value_type),
        }))
    } else {
        literal
    })
}

/// A literal's value in the IR.
pub(crate) fn static_value(value: &LiteralValue) -> StaticValue {
    match value {
        LiteralValue::None => StaticValue::None,
        LiteralValue::Bool(value) => StaticValue::Bool(*value),
        LiteralValue::Int(value) => StaticValue::Int(
            value
                .decimal_unlimited()
                .parse()
                .expect("an IR int literal fits i128 (PIE-S2364)"),
        ),
        LiteralValue::Float(value) => StaticValue::Float(*value),
        LiteralValue::Decimal(value) => StaticValue::Decimal((**value).clone()),
        LiteralValue::Str(value) => StaticValue::Str(value.clone()),
        LiteralValue::Date(date) => StaticValue::Date(
            i32::from(date.year),
            u32::from(date.month),
            u32::from(date.day),
        ),
        LiteralValue::DateTime(value) => StaticValue::DateTime(*value),
    }
}

/// `OrderDirectionIR("ASC" if direction is None else direction.upper())`.
pub(crate) fn order_direction(direction: Option<&str>) -> Lowered<OrderDirectionIR> {
    let upper = direction.map_or_else(|| "ASC".to_owned(), str::to_uppercase);
    match upper.as_str() {
        "ASC" => Ok(OrderDirectionIR::Asc),
        "DESC" => Ok(OrderDirectionIR::Desc),
        _ => Err(not_valid(&upper, "OrderDirectionIR")),
    }
}

/// py: `ir/lowering.py:131`
pub static _UNKNOWN_VALUE_TYPE: LazyLock<Arc<ValueType>> = LazyLock::new(|| {
    Arc::new(ValueType {
        resolved_type: _unknown_type("<unknown>"),
        nullability: EffectiveNullability::Unknown,
        kind: ValueTypeKind::Unknown,
        digits: Default::default(),
    })
});

/// py: `ir/lowering.py:138`: the fields of an input row of unknown type. The Python dict
/// subclass is always empty; only its type and `outputs` are read.
#[derive(Debug, Default)]
pub struct UnknownRowFields {
    pub items: FieldMap,
    pub outputs: BTreeSet<String>,
}

impl UnknownRowFields {
    /// py: line 146
    pub fn new(outputs: &BTreeSet<String>) -> Self {
        Self {
            items: IndexMap::new(),
            outputs: outputs.clone(),
        }
    }
}

/// A `fields` argument: a mapping, or an [`UnknownRowFields`] (`type(fields) is UnknownRowFields`).
#[derive(Debug, Clone, Copy)]
pub enum Fields<'a> {
    Known(&'a FieldMap),
    Unknown(&'a UnknownRowFields),
}

impl Fields<'_> {
    /// `name in fields`.
    pub fn contains(&self, name: &str) -> bool {
        match self {
            Self::Known(map) => map.contains_key(name),
            Self::Unknown(unknown) => unknown.items.contains_key(name),
        }
    }
}

/// The keyword arguments `_lower_expr_node` passes on: `fields`, `field_owner`,
/// `field_qualifier`, `let_expansions`, `join_reads` and `window_input_expressions`.
#[derive(Debug, Clone, Copy)]
pub struct Env<'a> {
    pub fields: Fields<'a>,
    pub field_owner: Option<&'a Arc<SymbolId>>,
    pub field_qualifier: Option<&'a str>,
    pub let_expansions: &'a LetExpansions,
    pub join_reads: Option<&'a JoinReadsOrAnyReads>,
    pub window_inputs: &'a WindowInputs,
}

/// py: `ir/lowering.py:151`
pub const _WINDOW_ARGUMENT_ARITIES: &[(&str, &[usize])] = &[
    ("row_number", &[0]),
    ("rank", &[0]),
    ("dense_rank", &[0]),
    ("percent_rank", &[0]),
    ("cume_dist", &[0]),
    ("ntile", &[1]),
    ("lag", &[1, 2, 3]),
    ("lead", &[1, 2, 3]),
    ("first_value", &[1]),
    ("last_value", &[1]),
    ("nth_value", &[2]),
];

/// py: `ir/lowering.py:166`
pub fn lower_type_ref(
    ast: &Ast,
    type_expr: Id<TypeExpr>,
    semantic_model: &SemanticModel,
) -> Arc<TypeRefIR> {
    let resolved = semantic_model.type_resolutions.get(&type_expr);
    let canonical = semantic_model.type_expansions.get(&type_expr);
    let nullability = semantic_model
        .type_nullability
        .get(&type_expr)
        .copied()
        .unwrap_or(EffectiveNullability::Unknown);
    let digits = declared_digits(ast, type_expr, &semantic_model.type_resolutions);
    _type_ref_from_semantics(
        &ast.get(type_expr).name,
        resolved,
        canonical,
        nullability,
        digits,
    )
}

/// The value of a `let` name where it is read. The name holds each quotient and average of the
/// value rounded to its own type, so that a `round` around the name does not take in the exact
/// fraction (rule R): each is written as the `round` that gives that type, which has the same SQL.
pub(crate) fn held(value: ExpressionIR) -> ExpressionIR {
    let value_type = value.value_type();
    if value_type.canonical_name != "Decimal" || value_type.canonical_kind != TypeKindIR::Builtin {
        return value;
    }
    let fraction = match &value {
        ExpressionIR::BinaryIR(node) => node.operator == "/",
        ExpressionIR::AggregateCallIR(call) if call.function == "avg" => true,
        ExpressionIR::UnaryIR(_) | ExpressionIR::ConditionalIR(_) => false,
        ExpressionIR::CallIR(call) if call.callee != "round" => false,
        _ => return value,
    };
    let Some(digits) = value_type.digits.0.filter(|_| fraction) else {
        return value.map_expression_fields(|part| held(part.clone()));
    };
    let int = Arc::new(SymbolId {
        namespace: SymbolNamespace::Type,
        name: "Int".to_owned(),
    });
    let places = ExpressionIR::LiteralIR(Arc::new(LiteralIR {
        value: StaticValue::Int(digits.scale.into()),
        span: value.span().clone(),
        value_type: Arc::new(TypeRefIR {
            symbol: Some(int.clone()),
            canonical_symbol: Some(int),
            declared_name: "Int".to_owned(),
            canonical_name: "Int".to_owned(),
            kind: TypeKindIR::Builtin,
            canonical_kind: TypeKindIR::Builtin,
            nullability: NullabilityIR::NonNull,
            digits: Digits::default(),
        }),
    }));
    ExpressionIR::CallIR(Arc::new(CallIR {
        span: value.span().clone(),
        value_type: value_type.clone(),
        callee: "round".to_owned(),
        callee_symbol: Some(Arc::new(SymbolId {
            namespace: SymbolNamespace::Callable,
            name: "round".to_owned(),
        })),
        arguments: vec![value, places],
    }))
}

/// py: `ir/lowering.py:186`
pub fn lower_canonical_type_ref(
    ast: &Ast,
    type_expr: Id<TypeExpr>,
    semantic_model: &SemanticModel,
) -> Arc<TypeRefIR> {
    let type_ref = lower_type_ref(ast, type_expr, semantic_model);
    Arc::new(TypeRefIR {
        symbol: type_ref.canonical_symbol.clone(),
        canonical_symbol: type_ref.canonical_symbol.clone(),
        declared_name: type_ref.canonical_name.clone(),
        canonical_name: type_ref.canonical_name.clone(),
        kind: type_ref.canonical_kind,
        canonical_kind: type_ref.canonical_kind,
        nullability: type_ref.nullability,
        digits: type_ref.digits,
    })
}

/// py: `ir/lowering.py:204`
pub fn lower_value_type(
    ast: &Ast,
    value_type: &ValueType,
    semantic_model: &SemanticModel,
) -> Arc<TypeRefIR> {
    let resolved = &value_type.resolved_type;
    let mut canonical = resolved;
    if let Some(definition) = resolved.definition.and_then(|raw| ast.cast::<TypeDef>(raw)) {
        canonical = semantic_model
            .type_expansions
            .get(&ast.get(definition).base)
            .unwrap_or(resolved);
    }
    _type_ref_from_semantics(
        &resolved.name,
        Some(resolved),
        Some(canonical),
        value_type.nullability,
        value_type.digits,
    )
}

/// py: `ir/lowering.py:225`
pub fn lower_expr(
    ast: &Ast,
    expression: Expr,
    semantic_model: &Arc<SemanticModel>,
    fields: Option<Fields<'_>>,
    field_owner: Option<&Arc<SymbolId>>,
    field_qualifier: Option<&str>,
    let_expansions: Option<&LetExpansions>,
    window_input_expressions: Option<&WindowInputs>,
    join_reads: Option<&Arc<JoinReads>>,
) -> Lowered<Arc<ExpressionLoweringResult>> {
    if !semantic_model
        .expression_value_types
        .contains_key(&expression)
        && !_is_static_connector_call(ast, expression)
    {
        return Ok(Arc::new(ExpressionLoweringResult {
            expression: None,
            diagnostics: vec![missing_semantic_fact_diagnostic(
                ast,
                expression.raw(),
                "expression value type",
            )],
        }));
    }
    let join_reads = join_reads.map(|reads| JoinReadsOrAnyReads::JoinReads(reads.clone()));
    let env = Env {
        fields: fields.unwrap_or(Fields::Known(&EMPTY_FIELDS)),
        field_owner,
        field_qualifier,
        let_expansions: let_expansions.unwrap_or(&EMPTY_LETS),
        join_reads: join_reads.as_ref(),
        window_inputs: window_input_expressions.unwrap_or(&EMPTY_WINDOW_INPUTS),
    };
    let lowered = match expression {
        Expr::WindowExpr(window) => {
            _lower_window_expr(ast, window, semantic_model, env).map(|lowered| match lowered {
                WindowCallIROrAggregateWindowCallIR::WindowCallIR(node) => {
                    ExpressionIR::WindowCallIR(node)
                }
                WindowCallIROrAggregateWindowCallIR::AggregateWindowCallIR(node) => {
                    ExpressionIR::AggregateWindowCallIR(node)
                }
            })
        }
        _ => _lower_expr_node(ast, expression, semantic_model, env, &BTreeSet::new()),
    };
    match lowered {
        Ok(lowered) => Ok(Arc::new(ExpressionLoweringResult {
            expression: Some(lowered),
            diagnostics: Vec::new(),
        })),
        Err(
            LoweringError::LetExpansion(_LetExpansionLoweringError { expression, fact })
            | LoweringError::Window(_WindowExpressionLoweringError { expression, fact }),
        ) => Ok(Arc::new(ExpressionLoweringResult {
            expression: None,
            diagnostics: vec![missing_semantic_fact_diagnostic(
                ast,
                expression.raw(),
                &fact,
            )],
        })),
        Err(other) => Err(other),
    }
}

/// py: `ir/lowering.py:287`
pub fn lower_group_key_ref(
    ast: &Ast,
    expression: NameOrDotted,
    semantic_model: &SemanticModel,
    field: &RowField,
    field_owner: &Arc<SymbolId>,
) -> Arc<FieldRefIR> {
    let value_type = lower_value_type(
        ast,
        &ValueType {
            resolved_type: field.resolved_type.clone(),
            nullability: field.nullability,
            kind: ValueTypeKind::Known,
            digits: field.digits,
        },
        semantic_model,
    );
    let (name, qualifier) = match expression {
        NameOrDotted::NameExpr(id) => (ast.get(id).name.clone(), Vec::new()),
        NameOrDotted::DottedNameExpr(id) => {
            let parts = &ast.get(id).parts;
            let (last, rest) = parts.split_last().expect("a dotted name has parts");
            (last.clone(), rest.to_vec())
        }
    };
    Arc::new(FieldRefIR {
        name,
        qualifier,
        field: Some(Arc::new(FieldId {
            owner: Some(field_owner.clone()),
            name: field.name.clone(),
            input: None,
        })),
        span: lower_span(span_of(ast, expression.raw())),
        value_type,
    })
}

/// The window inputs a grouped window reads by name, else the operand lowered.
fn lower_window_operand(
    ast: &Ast,
    semantic_model: &Arc<SemanticModel>,
    env: Env<'_>,
    operand: Expr,
) -> Lowered<ExpressionIR> {
    if let Expr::NameExpr(name) = operand
        && let Some(input) = env.window_inputs.get(&ast.get(name).name)
    {
        return Ok(input.clone());
    }
    _lower_expr_node(ast, operand, semantic_model, env, &BTreeSet::new())
}

/// `lower_aggregate_operand`: an aggregate window's operand, keeping arithmetic and calls
/// over grouped inputs in IR.
fn lower_aggregate_operand(
    ast: &Ast,
    semantic_model: &Arc<SemanticModel>,
    env: Env<'_>,
    operand: Expr,
) -> Lowered<ExpressionIR> {
    if let Expr::NameExpr(name) = operand
        && let Some(input) = env.window_inputs.get(&ast.get(name).name)
    {
        return Ok(input.clone());
    }
    let rec = |item: Expr| lower_aggregate_operand(ast, semantic_model, env, item);
    let value_type = || {
        let semantic = semantic_model
            .expression_value_types
            .get(&operand)
            .expect("KeyError: an aggregate window operand has a value type");
        lower_value_type(ast, semantic, semantic_model)
    };
    let span = || lower_span(span_of(ast, operand.raw()));
    match operand {
        Expr::BinaryExpr(id) => {
            let node = ast.get(id);
            let left = rec(node.left)?;
            let right = rec(node.right)?;
            Ok(ExpressionIR::BinaryIR(Arc::new(BinaryIR {
                left,
                operator: node.operator.clone(),
                right,
                span: span(),
                value_type: value_type(),
            })))
        }
        Expr::UnaryExpr(id) => {
            let node = ast.get(id);
            let operand_ir = rec(node.operand)?;
            Ok(ExpressionIR::UnaryIR(Arc::new(UnaryIR {
                operator: node.operator.clone(),
                operand: operand_ir,
                span: span(),
                value_type: value_type(),
            })))
        }
        Expr::CallExpr(id) => {
            let callee = _callee_name(ast, id);
            let callee_symbol = is_builtin_function_name(&callee).then(|| {
                Arc::new(SymbolId {
                    namespace: SymbolNamespace::Callable,
                    name: callee.clone(),
                })
            });
            let arguments = ast
                .get(id)
                .arguments
                .iter()
                .map(|item| rec(*item))
                .collect::<Lowered<Vec<_>>>()?;
            Ok(ExpressionIR::CallIR(Arc::new(CallIR {
                callee,
                callee_symbol,
                arguments,
                span: span(),
                value_type: value_type(),
            })))
        }
        _ => _lower_expr_node(ast, operand, semantic_model, env, &BTreeSet::new()),
    }
}

/// py: `ir/lowering.py:318`
pub fn _lower_window_expr(
    ast: &Ast,
    expression: Id<WindowExpr>,
    semantic_model: &Arc<SemanticModel>,
    env: Env<'_>,
) -> Lowered<WindowCallIROrAggregateWindowCallIR> {
    let window = ast.get(expression);
    let aggregate_name = semantic_aggregate_call_name(ast, Expr::CallExpr(window.call));
    let analysis = if aggregate_name
        .as_deref()
        .is_some_and(|name| matches!(name, "sum" | "count" | "avg" | "min" | "max"))
    {
        semantic_model
            .aggregate_window_analyses
            .get(&expression)
            .map(|analysis| {
                WindowExpressionAnalysisOrAggregateWindowAnalysis::AggregateWindowAnalysis(
                    analysis.clone(),
                )
            })
    } else {
        semantic_model
            .window_expression_analyses
            .get(&expression)
            .map(|analysis| {
                WindowExpressionAnalysisOrAggregateWindowAnalysis::WindowExpressionAnalysis(
                    analysis.clone(),
                )
            })
    };
    let Some(analysis) = analysis else {
        return Err(window_error(expression, "validated window semantic facts"));
    };
    let (authored, semantic_fact, validated) = match &analysis {
        WindowExpressionAnalysisOrAggregateWindowAnalysis::WindowExpressionAnalysis(item) => (
            item.authored_expression(),
            &item.semantic_fact,
            &item.validated_specification,
        ),
        WindowExpressionAnalysisOrAggregateWindowAnalysis::AggregateWindowAnalysis(item) => (
            item.authored_expression(),
            &item.semantic_fact,
            &item.validated_specification,
        ),
    };
    if authored != expression {
        return Err(window_error(expression, "exact authored window analysis"));
    }
    let effective = ast.get(semantic_fact.expression);
    let identity = &effective.identity;
    let call = ast.get(effective.call);
    let callee_is_name = |name: &str| match call.callee {
        NameOrDotted::NameExpr(id) => ast.get(id).name == name,
        NameOrDotted::DottedNameExpr(_) => false,
    };
    let effective_spec = ast.get(effective.spec);
    if let WindowExpressionAnalysisOrAggregateWindowAnalysis::AggregateWindowAnalysis(_) = &analysis
    {
        if !identity.namespace.is_empty()
            || identity.role != WindowFunctionRole::WindowFunction
            || !callee_is_name(&identity.name)
            || !matches!(
                identity.name.as_str(),
                "sum" | "count" | "avg" | "min" | "max"
            )
        {
            return Err(window_error(
                expression,
                "supported aggregate window function identity",
            ));
        }
        let operand = |item: Expr| lower_aggregate_operand(ast, semantic_model, env, item);
        let pietto_semantic::py::ValidatedFrameOrValidatedFrameNotApplicable::ValidatedFrame(
            validated_frame,
        ) = &validated.frame
        else {
            return Err(window_error(expression, "aggregate window frame"));
        };
        let Some(result_value_type) = &semantic_fact.result.value_type else {
            return Err(window_error(expression, "aggregate window result"));
        };
        let frame =
            if validated_frame.resolved.origin == ws::WindowComponentOrigin::EffectiveDefault {
                None
            } else {
                Some(_lower_effective_window_frame(
                    ast,
                    &validated_frame.resolved,
                    &operand,
                )?)
            };
        let span = lower_span(&window.span);
        let value_type = lower_value_type(ast, result_value_type, semantic_model);
        let arguments = call
            .arguments
            .iter()
            .map(|item| operand(*item))
            .collect::<Lowered<Vec<_>>>()?;
        let partition_by = effective_spec
            .partition_by
            .iter()
            .map(|item| operand(*item))
            .collect::<Lowered<Vec<_>>>()?;
        let order_by = effective_spec
            .order_by
            .iter()
            .map(|item| _lower_window_order_item(ast, *item, &operand))
            .collect::<Lowered<Vec<_>>>()?;
        let spec = checked(
            WindowSpecIR {
                partition_by,
                order_by,
                span: lower_span(&effective_spec.span),
                frame,
            },
            WindowSpecIR::__post_init__,
        )?;
        let named_use = _lower_named_window_use(ast, &analysis, &operand)?;
        return Ok(WindowCallIROrAggregateWindowCallIR::AggregateWindowCallIR(
            checked(
                AggregateWindowCallIR {
                    or_zero: or_zero(
                        &identity.name,
                        &arguments,
                        validated_frame.resolved.holds_its_row(ast),
                    ),
                    span,
                    value_type,
                    function: identity.name.clone(),
                    arguments,
                    spec,
                    named_use,
                },
                AggregateWindowCallIR::__post_init__,
            )?,
        ));
    }
    let WindowExpressionAnalysisOrAggregateWindowAnalysis::WindowExpressionAnalysis(
        window_analysis,
    ) = &analysis
    else {
        unreachable!("the aggregate analysis returned above")
    };
    let arities = _WINDOW_ARGUMENT_ARITIES
        .iter()
        .find(|(name, _)| *name == identity.name)
        .map(|(_, arities)| *arities);
    let Some(arities) = arities.filter(|_| {
        identity.namespace.is_empty()
            && identity.role == WindowFunctionRole::WindowFunction
            && callee_is_name(&identity.name)
    }) else {
        return Err(window_error(
            expression,
            "supported window function identity",
        ));
    };
    if !arities.contains(&call.arguments.len()) {
        return Err(window_error(expression, "supported window function arity"));
    }
    if effective_spec.order_by.is_empty() {
        return Err(window_error(
            expression,
            "nonempty window order specification",
        ));
    }
    if effective_spec.order_by.iter().any(|item| {
        ast.get(*item)
            .direction
            .as_deref()
            .is_some_and(|direction| direction != "asc" && direction != "desc")
    }) {
        return Err(window_error(expression, "supported window order direction"));
    }
    let operand = |item: Expr| lower_window_operand(ast, semantic_model, env, item);
    let frame_ir = match &validated.frame {
        pietto_semantic::py::ValidatedFrameOrValidatedFrameNotApplicable::ValidatedFrame(validated_frame) => {
            Some(_lower_effective_window_frame(ast, &validated_frame.resolved, &operand)?)
        }
        pietto_semantic::py::ValidatedFrameOrValidatedFrameNotApplicable::ValidatedFrameNotApplicable(_) => None,
    };
    let modifiers = if let Some(fact) = &window_analysis.navigation_fact {
        Some(&fact.modifiers)
    } else {
        window_analysis
            .frame_value_fact
            .as_ref()
            .map(|fact| &fact.modifiers)
    };
    let null_treatment = modifiers
        .and_then(|modifiers| modifiers.null_treatment)
        .map(|value| match value {
            ws::WindowNullTreatment::RespectNulls => WindowNullTreatmentIR::RespectNulls,
            ws::WindowNullTreatment::IgnoreNulls => WindowNullTreatmentIR::IgnoreNulls,
        });
    let nth_direction = modifiers
        .and_then(|modifiers| modifiers.nth_direction)
        .map(|value| match value {
            ws::WindowNthDirection::FromFirst => WindowNthDirectionIR::FromFirst,
            ws::WindowNthDirection::FromLast => WindowNthDirectionIR::FromLast,
        });
    let named_use = _lower_named_window_use(ast, &analysis, &operand)?;
    let span = lower_span(&window.span);
    let value_type = lower_value_type(
        ast,
        semantic_model
            .expression_value_types
            .get(&Expr::WindowExpr(expression))
            .expect("KeyError: a window expression has a value type"),
        semantic_model,
    );
    let identity_ir = checked(
        WindowFunctionIdentityIR {
            namespace: identity.namespace.clone(),
            name: identity.name.clone(),
            role: WindowFunctionRoleIR::WindowFunction,
        },
        WindowFunctionIdentityIR::__post_init__,
    )?;
    let arguments = call
        .arguments
        .iter()
        .map(|item| operand(*item))
        .collect::<Lowered<Vec<_>>>()?;
    let partition_by = effective_spec
        .partition_by
        .iter()
        .map(|item| operand(*item))
        .collect::<Lowered<Vec<_>>>()?;
    let order_by = effective_spec
        .order_by
        .iter()
        .map(|item| _lower_window_order_item(ast, *item, &operand))
        .collect::<Lowered<Vec<_>>>()?;
    let spec = checked(
        WindowSpecIR {
            partition_by,
            order_by,
            span: lower_span(&effective_spec.span),
            frame: frame_ir,
        },
        WindowSpecIR::__post_init__,
    )?;
    Ok(WindowCallIROrAggregateWindowCallIR::WindowCallIR(checked(
        WindowCallIR {
            span,
            value_type,
            identity: identity_ir,
            arguments,
            spec,
            null_treatment,
            null_treatment_is_explicit: modifiers
                .is_some_and(|modifiers| modifiers.null_treatment_is_explicit()),
            nth_direction,
            nth_direction_is_explicit: modifiers
                .is_some_and(|modifiers| modifiers.nth_direction_is_explicit()),
            named_use,
        },
        WindowCallIR::__post_init__,
    )?))
}

fn bound_kind(kind: WindowFrameBoundKind) -> WindowFrameBoundKindIR {
    match kind {
        WindowFrameBoundKind::UnboundedPreceding => WindowFrameBoundKindIR::UnboundedPreceding,
        WindowFrameBoundKind::OffsetPreceding => WindowFrameBoundKindIR::OffsetPreceding,
        WindowFrameBoundKind::CurrentRow => WindowFrameBoundKindIR::CurrentRow,
        WindowFrameBoundKind::OffsetFollowing => WindowFrameBoundKindIR::OffsetFollowing,
        WindowFrameBoundKind::UnboundedFollowing => WindowFrameBoundKindIR::UnboundedFollowing,
    }
}

fn frame_unit(unit: WindowFrameUnit) -> WindowFrameUnitIR {
    match unit {
        WindowFrameUnit::Rows => WindowFrameUnitIR::Rows,
        WindowFrameUnit::Range => WindowFrameUnitIR::Range,
        WindowFrameUnit::Groups => WindowFrameUnitIR::Groups,
    }
}

/// py: `ir/lowering.py:567`
pub fn _lower_window_bound(
    ast: &Ast,
    kind: WindowFrameBoundKind,
    offset: Option<Expr>,
    lower_operand: &dyn Fn(Expr) -> Lowered<ExpressionIR>,
) -> Lowered<Arc<WindowFrameBoundIR>> {
    let _ = ast;
    let offset = offset.map(lower_operand).transpose()?;
    checked(
        WindowFrameBoundIR {
            kind: bound_kind(kind),
            offset,
        },
        WindowFrameBoundIR::__post_init__,
    )
}

/// py: `ir/lowering.py:578`
pub fn _lower_window_order_item(
    ast: &Ast,
    item: Id<OrderItem>,
    lower_operand: &dyn Fn(Expr) -> Lowered<ExpressionIR>,
) -> Lowered<Arc<WindowOrderItemIR>> {
    let node = ast.get(item);
    let expression = lower_operand(node.expression)?;
    checked(
        WindowOrderItemIR {
            expression,
            direction: order_direction(node.direction.as_deref())?,
            direction_is_explicit: node.direction.is_some(),
            nulls_first: node.null_order().is_first(),
            span: lower_span(&node.span),
        },
        WindowOrderItemIR::__post_init__,
    )
}

/// py: `ir/lowering.py:594`
pub fn _lower_effective_window_frame(
    ast: &Ast,
    resolved: &ws::ResolvedWindowFrame,
    lower_operand: &dyn Fn(Expr) -> Lowered<ExpressionIR>,
) -> Lowered<Arc<WindowFrameIR>> {
    let unit = resolved.unit.expect("an effective frame has a unit");
    let start = ast.get(resolved.start.expect("an effective frame has a start"));
    let end = ast.get(resolved.end.expect("an effective frame has an end"));
    let exclusion = resolved
        .exclusion
        .expect("an effective frame has an exclusion");
    let authored = ast.get(resolved.authored);
    let start_ir = _lower_window_bound(ast, start.kind, start.offset, lower_operand)?;
    let end_ir = _lower_window_bound(ast, end.kind, end.offset, lower_operand)?;
    checked(
        WindowFrameIR {
            unit: frame_unit(unit),
            start: start_ir,
            end: end_ir,
            exclusion: match exclusion {
                ws::WindowFrameExclusion::NoOthers => WindowFrameExclusionIR::NoOthers,
                ws::WindowFrameExclusion::CurrentRow => WindowFrameExclusionIR::CurrentRow,
                ws::WindowFrameExclusion::Group => WindowFrameExclusionIR::Group,
                ws::WindowFrameExclusion::Ties => WindowFrameExclusionIR::Ties,
            },
            frame_is_explicit: authored.kind != AuthoredWindowFrameKind::Omitted,
            end_is_explicit: authored.kind == AuthoredWindowFrameKind::Between,
            exclusion_is_explicit: authored.exclusion != AuthoredWindowFrameExclusion::Omitted,
        },
        WindowFrameIR::__post_init__,
    )
}

/// py: `ir/lowering.py:629`
pub fn _lower_authored_window_frame(
    ast: &Ast,
    frame: Id<AuthoredWindowFrame>,
    lower_operand: &dyn Fn(Expr) -> Lowered<ExpressionIR>,
) -> Lowered<Option<Arc<WindowFrameIR>>> {
    let frame = ast.get(frame);
    if frame.kind == AuthoredWindowFrameKind::Omitted {
        return Ok(None);
    }
    let unit = frame.unit.expect("an authored frame has a unit");
    let start = ast.get(frame.start.expect("an authored frame has a start"));
    let end_ir = if frame.kind == AuthoredWindowFrameKind::Shorthand {
        checked(
            WindowFrameBoundIR {
                kind: WindowFrameBoundKindIR::CurrentRow,
                offset: None,
            },
            WindowFrameBoundIR::__post_init__,
        )?
    } else {
        let end = ast.get(frame.end.expect("a BETWEEN frame has an end"));
        _lower_window_bound(ast, end.kind, end.offset, lower_operand)?
    };
    let exclusion = match frame.exclusion {
        AuthoredWindowFrameExclusion::Omitted | AuthoredWindowFrameExclusion::NoOthers => {
            WindowFrameExclusionIR::NoOthers
        }
        AuthoredWindowFrameExclusion::CurrentRow => WindowFrameExclusionIR::CurrentRow,
        AuthoredWindowFrameExclusion::Group => WindowFrameExclusionIR::Group,
        AuthoredWindowFrameExclusion::Ties => WindowFrameExclusionIR::Ties,
    };
    let start_ir = _lower_window_bound(ast, start.kind, start.offset, lower_operand)?;
    Ok(Some(checked(
        WindowFrameIR {
            unit: frame_unit(unit),
            start: start_ir,
            end: end_ir,
            exclusion,
            frame_is_explicit: true,
            end_is_explicit: frame.kind == AuthoredWindowFrameKind::Between,
            exclusion_is_explicit: frame.exclusion != AuthoredWindowFrameExclusion::Omitted,
        },
        WindowFrameIR::__post_init__,
    )?))
}

/// py: `ir/lowering.py:663`
pub fn _lower_named_local_spec(
    ast: &Ast,
    specification: Option<Id<WindowSpec>>,
    fallback_span: &Span,
    lower_operand: &dyn Fn(Expr) -> Lowered<ExpressionIR>,
) -> Lowered<Arc<NamedWindowLocalSpecIR>> {
    let Some(specification) = specification else {
        return checked(
            NamedWindowLocalSpecIR {
                partition_by: Vec::new(),
                order_by: Vec::new(),
                frame: None,
                span: lower_span(fallback_span),
            },
            NamedWindowLocalSpecIR::__post_init__,
        );
    };
    let spec = ast.get(specification);
    let partition_by = spec
        .partition_by
        .iter()
        .map(|item| lower_operand(*item))
        .collect::<Lowered<Vec<_>>>()?;
    let order_by = spec
        .order_by
        .iter()
        .map(|item| _lower_window_order_item(ast, *item, lower_operand))
        .collect::<Lowered<Vec<_>>>()?;
    let frame = _lower_authored_window_frame(ast, spec.frame, lower_operand)?;
    checked(
        NamedWindowLocalSpecIR {
            partition_by,
            order_by,
            frame,
            span: lower_span(&spec.span),
        },
        NamedWindowLocalSpecIR::__post_init__,
    )
}

/// `WindowRelationOccurrenceIR(SymbolId(RELATION, query_block.relation_name), span)`.
fn window_owner(
    query_block: &ws::QueryBlockOccurrence,
) -> Lowered<Arc<WindowRelationOccurrenceIR>> {
    checked(
        WindowRelationOccurrenceIR {
            symbol: Arc::new(SymbolId {
                namespace: SymbolNamespace::Relation,
                name: query_block.relation_name.clone(),
            }),
            span: lower_span(&query_block.span),
        },
        WindowRelationOccurrenceIR::__post_init__,
    )
}

fn named_occurrence(
    owner: &Arc<WindowRelationOccurrenceIR>,
    occurrence: &ws::NamedWindowOccurrence,
) -> Lowered<Arc<NamedWindowOccurrenceIR>> {
    checked(
        NamedWindowOccurrenceIR {
            owner: owner.clone(),
            ordinal: occurrence.declaration_position,
            span: lower_span(&occurrence.span),
        },
        NamedWindowOccurrenceIR::__post_init__,
    )
}

/// py: `ir/lowering.py:683`
pub fn _lower_named_window_use(
    ast: &Ast,
    analysis: &WindowExpressionAnalysisOrAggregateWindowAnalysis,
    lower_operand: &dyn Fn(Expr) -> Lowered<ExpressionIR>,
) -> Lowered<Option<Arc<NamedWindowUseIR>>> {
    let named = match analysis {
        WindowExpressionAnalysisOrAggregateWindowAnalysis::WindowExpressionAnalysis(item) => {
            &item.resolved_named_use
        }
        WindowExpressionAnalysisOrAggregateWindowAnalysis::AggregateWindowAnalysis(item) => {
            &item.resolved_named_use
        }
    };
    let Some(named) = named else {
        return Ok(None);
    };
    let authored = ast.get(named.composed.expression);
    let occurrence = &named.composed.occurrence;
    let owner = window_owner(&occurrence.query_block)?;
    let target_ir = named_occurrence(&owner, &named.composed.target_template.occurrence)?;
    let base = authored.base.expect("a named window use has a base");
    let kind = match occurrence.kind {
        WindowUseKind::NamedDirect => WindowUseKindIR::NamedDirect,
        WindowUseKind::NamedExtended => WindowUseKindIR::NamedExtended,
        WindowUseKind::Inline => return Err(not_valid("inline", "WindowUseKindIR")),
    };
    let occurrence_ir = checked(
        WindowUseOccurrenceIR {
            owner,
            selected_output_ordinal: occurrence.selected_output_ordinal,
            kind,
            span: lower_span(&occurrence.span),
        },
        WindowUseOccurrenceIR::__post_init__,
    )?;
    let spec_span = &ast.get(authored.spec).span;
    let local_spec = _lower_named_local_spec(ast, Some(authored.spec), spec_span, lower_operand)?;
    Ok(Some(checked(
        NamedWindowUseIR {
            occurrence: occurrence_ir,
            target: target_ir,
            reference_spelling: ast.get(base).name.clone(),
            local_spec,
        },
        NamedWindowUseIR::__post_init__,
    )?))
}

/// py: `ir/lowering.py:721`
pub fn lower_named_window_declarations(
    ast: &Ast,
    namespace: &ws::ResolvedNamedWindowNamespace,
    semantic_model: &Arc<SemanticModel>,
    env: Env<'_>,
) -> Lowered<Vec<Arc<NamedWindowDeclarationIR>>> {
    let owner = window_owner(&namespace.query_block)?;
    let lower_operand = |item: Expr| lower_window_operand(ast, semantic_model, env, item);
    // A dict keyed by occurrence value: a repeated occurrence keeps its first IR.
    let mut occurrences: Vec<(&ws::NamedWindowOccurrence, Arc<NamedWindowOccurrenceIR>)> =
        Vec::new();
    for template in &namespace.templates {
        let lowered = named_occurrence(&owner, &template.occurrence)?;
        match occurrences
            .iter_mut()
            .find(|(occurrence, _)| **occurrence == *template.occurrence)
        {
            Some(entry) => entry.1 = lowered,
            None => occurrences.push((&template.occurrence, lowered)),
        }
    }
    let lookup = |occurrence: &ws::NamedWindowOccurrence| {
        occurrences
            .iter()
            .find(|(key, _)| **key == *occurrence)
            .map(|(_, value)| value.clone())
            .expect("KeyError: a named window target is a template occurrence")
    };
    let mut declarations = Vec::new();
    for template in &namespace.templates {
        let declaration = ast.get(template.declaration);
        let occurrence = lookup(&template.occurrence);
        let base = match &template.base {
            None => None,
            Some(base) => Some(checked(
                NamedWindowBaseIR {
                    spelling: ast.get(base.reference).name.clone(),
                    target: lookup(&base.target),
                },
                NamedWindowBaseIR::__post_init__,
            )?),
        };
        let local_spec =
            _lower_named_local_spec(ast, declaration.spec, &declaration.span, &lower_operand)?;
        declarations.push(checked(
            NamedWindowDeclarationIR {
                occurrence,
                name: declaration.name.clone(),
                base,
                local_spec,
                span: lower_span(&declaration.span),
            },
            NamedWindowDeclarationIR::__post_init__,
        )?);
    }
    Ok(declarations)
}

/// py: `ir/lowering.py:789`: checked local and outer reads of one scalar ANY predicate.
#[derive(Debug)]
pub struct _AnyReads {
    pub info: Arc<AnyValueSemanticInfo>,
    pub model: Arc<SemanticModel>,
    pub parent: Option<JoinReadsOrAnyReads>,
    /// `id(any_expression)` -> its generated binding.
    pub aliases: Arc<IndexMap<Id<AnyExpr>, String>>,
    pub outer: Option<Arc<JoinReads>>,
}

impl PartialEq for _AnyReads {
    /// Python identity (a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for _AnyReads {}

impl _AnyReads {
    /// py: line 792
    pub fn new(
        ast: &Ast,
        info: &Arc<AnyValueSemanticInfo>,
        model: &Arc<SemanticModel>,
        parent: Option<&JoinReadsOrAnyReads>,
        field_qualifier: Option<&str>,
    ) -> Lowered<Self> {
        let (aliases, outer) = match parent {
            Some(JoinReadsOrAnyReads::AnyReads(parent)) => {
                (parent.aliases.clone(), parent.outer.clone())
            }
            _ => {
                let outer = match parent {
                    Some(JoinReadsOrAnyReads::JoinReads(reads)) => Some(reads.clone()),
                    _ => None,
                };
                let mut occupied: BTreeSet<String> = model
                    .any_values
                    .values()
                    .flat_map(|value| value.field_reads.values().map(|read| read.binding.clone()))
                    .collect();
                if let Some(outer) = &outer {
                    occupied.extend(outer.inputs.iter().map(|item| item.binding.clone()));
                }
                if let Some(qualifier) = field_qualifier {
                    occupied.insert(qualifier.to_owned());
                }
                for value in model.any_values.values() {
                    let let_clause = match value.r#use.owner {
                        pietto_semantic::py::TableDefOrQueryDef::TableDef(id) => {
                            ast.get(id).let_clause
                        }
                        pietto_semantic::py::TableDefOrQueryDef::QueryDef(id) => {
                            ast.get(id).let_clause
                        }
                    };
                    if let Some(clause) = let_clause {
                        occupied.extend(
                            ast.get(clause)
                                .bindings
                                .iter()
                                .map(|binding| ast.get(*binding).name.clone()),
                        );
                    }
                }
                let mut used: BTreeSet<String> = occupied
                    .iter()
                    .map(|name| {
                        pyvalue::unicode::casefold(&pyvalue::PyStr::from(name.as_str()))
                            .as_str()
                            .expect("the casefold of a str without surrogates has none")
                            .to_owned()
                    })
                    .collect();
                let mut aliases = IndexMap::new();
                // One run of numbers: a name refused once is refused for every later read.
                let mut names = (1_u64..).map(|number| format!("_pietto_value_{number}"));
                for any_expression in model.any_values.keys() {
                    let name =
                        pietto_semantic::_generated_names::generated_name(&mut names, &mut used)?;
                    aliases.insert(*any_expression, name);
                }
                (Arc::new(aliases), outer)
            }
        };
        Ok(Self {
            info: info.clone(),
            model: model.clone(),
            parent: parent.cloned(),
            aliases,
            outer,
        })
    }

    /// py: line 830
    pub fn field_ref(
        &self,
        ast: &Ast,
        expression: Expr,
        span: &Arc<SourceSpan>,
        value_type: &Arc<TypeRefIR>,
    ) -> Lowered<ExpressionIR> {
        let _ = value_type;
        let Some(read) = self.info.field_reads.get(&expression) else {
            return Err(let_error(expression, "resolved ANY field occurrence"));
        };
        self.capture_ref(ast, expression, read, span)
    }

    /// py: line 844
    pub fn capture_ref(
        &self,
        ast: &Ast,
        expression: Expr,
        read: &AnyFieldReadInfo,
        span: &Arc<SourceSpan>,
    ) -> Lowered<ExpressionIR> {
        let value_type = lower_value_type(ast, &read.value_type, &self.model);
        let relation = Arc::new(SymbolId {
            namespace: SymbolNamespace::Relation,
            name: relation_name(ast, &read.relation).to_owned(),
        });
        if let FromClauseOrJoinClauseOrAnyExpr::AnyExpr(occurrence) = read.occurrence {
            let mut scope = Some(self);
            let visible = loop {
                match scope {
                    Some(reads) if reads.info.r#use.expression != occurrence => {
                        scope = match &reads.parent {
                            Some(JoinReadsOrAnyReads::AnyReads(parent)) => Some(parent),
                            _ => None,
                        };
                    }
                    found => break found.is_some(),
                }
            };
            let binding = if visible {
                self.aliases.get(&occurrence).cloned()
            } else {
                None
            };
            let Some(binding) = binding else {
                return Err(let_error(expression, "visible ANY binder"));
            };
            return Ok(ExpressionIR::AnyFieldIR(checked(
                AnyFieldIR {
                    span: span.clone(),
                    value_type,
                    binding,
                    source_binding: read.binding.clone(),
                    name: read.field_name.clone(),
                    relation,
                },
                AnyFieldIR::__post_init__,
            )?));
        }
        let (from_clause, join_clauses) = match self.info.r#use.owner {
            pietto_semantic::py::TableDefOrQueryDef::TableDef(id) => {
                (ast.get(id).from_clause, &ast.get(id).join_clauses)
            }
            pietto_semantic::py::TableDefOrQueryDef::QueryDef(id) => {
                (ast.get(id).from_clause, &ast.get(id).join_clauses)
            }
        };
        let ordinal = if read.occurrence == FromClauseOrJoinClauseOrAnyExpr::FromClause(from_clause)
        {
            0
        } else {
            let positions: Vec<usize> = join_clauses
                .iter()
                .enumerate()
                .filter(|(_, clause)| {
                    read.occurrence == FromClauseOrJoinClauseOrAnyExpr::JoinClause(**clause)
                })
                .map(|(index, _)| index + 1)
                .collect();
            if positions.len() != 1 {
                return Err(let_error(expression, "visible outer input occurrence"));
            }
            positions[0]
        };
        let field = match &self.outer {
            None => {
                if ordinal != 0 {
                    return Err(let_error(expression, "outer JOIN input"));
                }
                FieldId {
                    owner: Some(relation),
                    name: read.field_name.clone(),
                    input: None,
                }
            }
            Some(outer) => {
                let Some(input_value) = outer.inputs.get(ordinal) else {
                    return Err(let_error(expression, "outer JOIN input ordinal"));
                };
                if input_value.binding != read.binding || input_value.target != relation {
                    return Err(let_error(expression, "exact outer JOIN input"));
                }
                FieldId {
                    owner: Some(relation),
                    name: read.field_name.clone(),
                    input: Some(ordinal as i64),
                }
            }
        };
        Ok(ExpressionIR::FieldRefIR(Arc::new(FieldRefIR {
            span: span.clone(),
            value_type,
            name: read.field_name.clone(),
            qualifier: vec![read.binding.clone()],
            field: Some(Arc::new(field)),
        })))
    }
}

/// py: `ir/lowering.py:909`
pub fn _any_connector(ast: &Ast, iterator: Id<SourceDef>) -> Lowered<Arc<ConnectorIR>> {
    let connector = ast.get(iterator).connector;
    let Expr::CallExpr(call) = connector else {
        return Err(let_error(connector, "static ANY source connector"));
    };
    let mut arguments = Vec::new();
    for item in &ast.get(call).arguments {
        let Expr::LiteralExpr(literal) = item else {
            return Err(let_error(*item, "static ANY source connector argument"));
        };
        arguments.push(static_value(&ast.get(*literal).value));
    }
    Ok(Arc::new(ConnectorIR {
        name: _callee_name(ast, call),
        arguments,
        span: lower_span(&ast.get(call).span),
    }))
}

/// `join_reads.field_ref(...)` of a JOIN relation's or an ANY predicate's reads.
fn reads_field_ref(
    ast: &Ast,
    reads: &JoinReadsOrAnyReads,
    expression: Expr,
    span: &Arc<SourceSpan>,
    value_type: &Arc<TypeRefIR>,
) -> Lowered<ExpressionIR> {
    match reads {
        JoinReadsOrAnyReads::JoinReads(reads) => reads
            .field_ref(ast, expression, span, value_type)
            .map(ExpressionIR::FieldRefIR),
        JoinReadsOrAnyReads::AnyReads(reads) => reads.field_ref(ast, expression, span, value_type),
    }
}

/// py: `ir/lowering.py:929`
pub fn _lower_expr_node(
    ast: &Ast,
    expression: Expr,
    semantic_model: &Arc<SemanticModel>,
    env: Env<'_>,
    let_stack: &BTreeSet<String>,
) -> Lowered<ExpressionIR> {
    let empty_stack = BTreeSet::new();
    let rec = |item: Expr| _lower_expr_node(ast, item, semantic_model, env, let_stack);
    let rec_list = |items: &[Expr]| {
        items
            .iter()
            .map(|item| rec(*item))
            .collect::<Lowered<Vec<_>>>()
    };
    let value_type = lower_value_type(
        ast,
        semantic_model
            .expression_value_types
            .get(&expression)
            .unwrap_or(&_UNKNOWN_VALUE_TYPE),
        semantic_model,
    );
    let span = lower_span(span_of(ast, expression.raw()));

    if let Expr::AnyExpr(any) = expression {
        let Some(info) = semantic_model.any_values.get(&any) else {
            return Err(let_error(expression, "resolved ANY value facts"));
        };
        if info.r#use.expression != any {
            return Err(let_error(expression, "exact ANY occurrence"));
        }
        let reads = Arc::new(_AnyReads::new(
            ast,
            info,
            semantic_model,
            env.join_reads,
            env.field_qualifier,
        )?);
        let connector = match info.iterator {
            SourceDefOrTableDefOrQueryDef::SourceDef(source) => Some(_any_connector(ast, source)?),
            _ => None,
        };
        let any_reads = JoinReadsOrAnyReads::AnyReads(reads.clone());
        let predicate = _lower_expr_node(
            ast,
            info.predicate,
            semantic_model,
            Env {
                join_reads: Some(&any_reads),
                ..env
            },
            let_stack,
        )?;
        let mut captures = Vec::new();
        for read in &info.captures {
            let matches: Vec<Expr> = semantic_model
                .any_values
                .values()
                .flat_map(|value| {
                    value
                        .field_reads
                        .iter()
                        .filter(|(_, candidate)| Arc::ptr_eq(candidate, read))
                        .map(|(occurrence, _)| *occurrence)
                })
                .collect();
            if matches.len() != 1 {
                return Err(let_error(expression, "exact ANY capture occurrence"));
            }
            let occurrence_span = lower_span(span_of(ast, matches[0].raw()));
            captures.push(reads.capture_ref(ast, matches[0], read, &occurrence_span)?);
        }
        let authored = span_of(ast, info.r#use.authored_expression.raw());
        let exists = ExistsIR {
            target: Arc::new(SymbolId {
                namespace: SymbolNamespace::Relation,
                name: relation_name(ast, &info.iterator).to_owned(),
            }),
            binding: reads.aliases[&any].clone(),
            connector,
            authored_span: lower_span(authored),
            authored_occurrence: i64::from(authored.occurrence),
            current_occurrence: i64::from(span_of(ast, expression.raw()).occurrence),
            authored_context_span: lower_span(span_of(ast, info.r#use.authored_context)),
            context_span: lower_span(span_of(ast, info.r#use.context)),
            owner: Arc::new(SymbolId {
                namespace: SymbolNamespace::Relation,
                name: match info.r#use.owner {
                    pietto_semantic::py::TableDefOrQueryDef::TableDef(id) => {
                        ast.get(id).name.clone()
                    }
                    pietto_semantic::py::TableDefOrQueryDef::QueryDef(id) => {
                        ast.get(id).name.clone()
                    }
                },
            }),
            authored_join_count: info.r#use.authored_join_count,
            join_prefix_count: info.r#use.join_prefix_count,
            predicate,
            captures,
            span,
            value_type,
        };
        return match exists.__post_init__() {
            Ok(()) => Ok(ExpressionIR::ExistsIR(Arc::new(exists))),
            Err(error) if error.kind == PyErrorKind::ValueError => {
                Err(let_error(expression, "checked ANY Bool value"))
            }
            Err(error) => Err(error.into()),
        };
    }
    if let Expr::WindowExpr(window) = expression {
        let outer = match env.join_reads {
            Some(JoinReadsOrAnyReads::AnyReads(_)) => None,
            other => other,
        };
        let lowered = _lower_window_expr(
            ast,
            window,
            semantic_model,
            Env {
                join_reads: outer,
                ..env
            },
        )?;
        return Ok(match lowered {
            WindowCallIROrAggregateWindowCallIR::WindowCallIR(node) => {
                ExpressionIR::WindowCallIR(node)
            }
            WindowCallIROrAggregateWindowCallIR::AggregateWindowCallIR(node) => {
                ExpressionIR::AggregateWindowCallIR(node)
            }
        });
    }
    if let Expr::LiteralExpr(literal) = expression {
        return Ok(ExpressionIR::LiteralIR(Arc::new(LiteralIR {
            value: static_value(&ast.get(literal).value.typed(&value_type.canonical_name)),
            span,
            value_type,
        })));
    }
    if let (Expr::NameExpr(_) | Expr::DottedNameExpr(_), Some(JoinReadsOrAnyReads::AnyReads(reads))) =
        (expression, env.join_reads)
        && reads.info.field_reads.contains_key(&expression)
    {
        return reads.field_ref(ast, expression, &span, &value_type);
    }
    if let Expr::NameExpr(name_id) = expression {
        let name = &ast.get(name_id).name;
        if let Some(expanded) = env.let_expansions.get(name) {
            if let_stack.contains(name) {
                return Err(let_error(expression, "acyclic let binding expansion"));
            }
            if !semantic_model.expression_value_types.contains_key(expanded) {
                return Err(let_error(*expanded, "let binding expression value type"));
            }
            let shared = (env.let_expansions.values(&env))
                .and_then(|values| values.lowered.get(name).cloned());
            let lowered = if let Some(shared) = shared {
                shared
            } else {
                let mut stack = let_stack.clone();
                stack.insert(name.clone());
                let lowered = _lower_expr_node(ast, *expanded, semantic_model, env, &stack)?;
                if let Some(mut values) = env.let_expansions.values(&env) {
                    values.lowered.insert(name.clone(), lowered.clone());
                }
                lowered
            };
            // Each read copies the let's value: a `None` is of the type its
            // read takes, as an inline `None` there is (D-12), and an `Int`
            // has the digits of its read, not of a literal.
            if let ExpressionIR::LiteralIR(literal) = &lowered
                && literal.value == StaticValue::None
                && value_type.canonical_kind == TypeKindIR::Builtin
            {
                return Ok(ExpressionIR::LiteralIR(Arc::new(LiteralIR {
                    value: StaticValue::None,
                    span: literal.span.clone(),
                    value_type,
                })));
            }
            return Ok(held(match lowered {
                ExpressionIR::LiteralIR(mut literal) => {
                    let literal_type = &mut Arc::make_mut(&mut literal).value_type;
                    Arc::make_mut(literal_type).digits = value_type.digits;
                    ExpressionIR::LiteralIR(literal)
                }
                ExpressionIR::UnaryIR(mut sign) => {
                    let sign_type = &mut Arc::make_mut(&mut sign).value_type;
                    Arc::make_mut(sign_type).digits = value_type.digits;
                    ExpressionIR::UnaryIR(sign)
                }
                lowered => lowered,
            }));
        }
        if let Some(reads) = env.join_reads {
            return reads_field_ref(ast, reads, expression, &span, &value_type);
        }
        let known = env.fields.contains(name)
            || matches!(env.fields, Fields::Unknown(unknown)
                if !let_stack.is_empty() || !unknown.outputs.contains(name));
        return Ok(ExpressionIR::FieldRefIR(Arc::new(FieldRefIR {
            name: name.clone(),
            qualifier: Vec::new(),
            field: known.then(|| {
                Arc::new(FieldId {
                    owner: env.field_owner.cloned(),
                    name: name.clone(),
                    input: None,
                })
            }),
            span,
            value_type,
        })));
    }
    if let Expr::DottedNameExpr(dotted) = expression {
        if let Some(reads) = env.join_reads {
            return reads_field_ref(ast, reads, expression, &span, &value_type);
        }
        let parts = &ast.get(dotted).parts;
        let known = parts.len() == 2
            && env.field_qualifier == Some(parts[0].as_str())
            && (env.fields.contains(&parts[1]) || matches!(env.fields, Fields::Unknown(_)));
        let (last, rest) = parts.split_last().expect("a dotted name has parts");
        return Ok(ExpressionIR::FieldRefIR(Arc::new(FieldRefIR {
            name: last.clone(),
            qualifier: rest.to_vec(),
            field: known.then(|| {
                Arc::new(FieldId {
                    owner: env.field_owner.cloned(),
                    name: parts[1].clone(),
                    input: None,
                })
            }),
            span,
            value_type,
        })));
    }
    if let Expr::CallExpr(call_id) = expression {
        let call = ast.get(call_id);
        let callee = _callee_name(ast, call_id);
        let generator = generator_of(ast, expression.raw());
        if let Some(generator) = generator
            && _is_valid_aggregate_projection(ast, call_id, semantic_model, &value_type).is_some()
        {
            // The member row is the input row: its test, after the summed
            // field of a conditional sum, reads the row (`semantic.generators`);
            // the body of a test of the group is its test.
            let generator = ast.get(generator);
            let tested = GROUP_TEST_AGGREGATE_NAMES.contains(&callee.as_str());
            let counted = !tested && matches!(generator.body, Expr::LiteralExpr(_));
            let function = if tested {
                format!("group_{callee}")
            } else if counted {
                "filtered_count".to_owned()
            } else {
                "filtered_sum".to_owned()
            };
            let operands = generator.operands();
            let arguments = operands[usize::from(counted)..]
                .iter()
                .map(|part| _lower_expr_node(ast, *part, semantic_model, env, &empty_stack))
                .collect::<Lowered<Vec<_>>>()?;
            return Ok(ExpressionIR::AggregateCallIR(Arc::new(AggregateCallIR {
                function,
                arguments,
                order_by: Vec::new(),
                or_zero: false,
                span,
                value_type,
            })));
        }
        if is_flag(ast, expression) {
            return Ok(ExpressionIR::AggregateCallIR(Arc::new(AggregateCallIR {
                function: callee,
                arguments: rec_list(&call.arguments)?,
                order_by: Vec::new(),
                or_zero: false,
                span,
                value_type,
            })));
        }
        if let Some(grouped) =
            _is_valid_aggregate_projection(ast, call_id, semantic_model, &value_type)
        {
            // The distinct tuples of several fields have their own identity.
            let function = if callee == "count_distinct" && call.arguments.len() > 1 {
                "count_distinct_tuple".to_owned()
            } else {
                callee.clone()
            };
            let mut arguments = Vec::new();
            for argument in &call.arguments {
                let lets =
                    _aggregate_argument_let_expansions(ast, &callee, *argument, env.let_expansions);
                arguments.push(_lower_expr_node(
                    ast,
                    *argument,
                    semantic_model,
                    Env {
                        let_expansions: lets,
                        ..env
                    },
                    &empty_stack,
                )?);
            }
            let mut order_by = Vec::new();
            for item in &call.aggregate_order_by {
                let item = ast.get(*item);
                order_by.push(Arc::new(OrderItemIR {
                    expression: rec(item.expression)?,
                    direction: order_direction(item.direction.as_deref())?,
                    nulls_first: item.null_order().is_first(),
                    span: lower_span(&item.span),
                }));
            }
            return Ok(ExpressionIR::AggregateCallIR(Arc::new(AggregateCallIR {
                or_zero: or_zero(&function, &arguments, grouped),
                function,
                arguments,
                order_by,
                span,
                value_type,
            })));
        }
        let callee_symbol = is_builtin_function_name(&callee).then(|| {
            Arc::new(SymbolId {
                namespace: SymbolNamespace::Callable,
                name: callee.clone(),
            })
        });
        return Ok(ExpressionIR::CallIR(Arc::new(CallIR {
            callee,
            callee_symbol,
            arguments: rec_list(&call.arguments)?,
            span,
            value_type,
        })));
    }
    Ok(match expression {
        Expr::UnaryExpr(id) => {
            let node = ast.get(id);
            ExpressionIR::UnaryIR(Arc::new(UnaryIR {
                operator: node.operator.clone(),
                operand: rec(node.operand)?,
                span,
                value_type,
            }))
        }
        Expr::ConditionalExpr(id) => {
            let node = ast.get(id);
            let when_true = rec(node.when_true)?;
            let condition = rec(node.condition)?;
            let when_false = rec(node.when_false)?;
            ExpressionIR::ConditionalIR(Arc::new(ConditionalIR {
                when_true,
                condition,
                when_false,
                span,
                value_type,
            }))
        }
        Expr::MembershipExpr(id) => {
            let node = ast.get(id);
            let value = rec(node.value)?;
            ExpressionIR::MembershipIR(Arc::new(MembershipIR {
                value,
                options: rec_list(&node.options)?,
                negated: node.negated,
                span,
                value_type,
            }))
        }
        Expr::CastExpr(id) => {
            if let Some(constant) = decimal_constant(ast, id, &span, &value_type) {
                return Ok(constant);
            }
            let node = ast.get(id);
            let value = rec(node.value)?;
            ExpressionIR::CastIR(Arc::new(CastIR {
                value,
                target: lower_canonical_type_ref(ast, node.target, semantic_model),
                span,
                value_type,
            }))
        }
        Expr::BinaryExpr(id) => {
            let node = ast.get(id);
            let left = rec(node.left)?;
            let right = rec(node.right)?;
            ExpressionIR::BinaryIR(Arc::new(BinaryIR {
                left,
                operator: node.operator.clone(),
                right,
                span,
                value_type,
            }))
        }
        Expr::ComparisonExpr(id) => {
            let node = ast.get(id);
            let left = rec(node.left)?;
            let right = rec(node.right)?;
            ExpressionIR::ComparisonIR(Arc::new(ComparisonIR {
                left,
                operator: node.operator.clone(),
                right,
                span,
                value_type,
            }))
        }
        Expr::BetweenExpr(id) => {
            let node = ast.get(id);
            let value = rec(node.value)?;
            let lower = rec(node.lower)?;
            let upper = rec(node.upper)?;
            ExpressionIR::BetweenIR(Arc::new(BetweenIR {
                value,
                lower,
                upper,
                span,
                value_type,
            }))
        }
        Expr::IsNullExpr(id) => {
            let node = ast.get(id);
            ExpressionIR::IsNullIR(Arc::new(IsNullIR {
                value: rec(node.value)?,
                negated: node.negated,
                span,
                value_type,
            }))
        }
        other => {
            return Err(LoweringError::Py(PyError {
                kind: PyErrorKind::TypeError,
                message: format!(
                    "Unsupported expression AST node: {}",
                    ast.kind(other.raw()).name()
                ),
            }));
        }
    })
}

/// py: `ir/lowering.py:1414`
pub fn _aggregate_argument_let_expansions<'a>(
    ast: &Ast,
    function_name: &str,
    argument: Expr,
    let_expansions: &'a LetExpansions,
) -> &'a LetExpansions {
    // A whole `let:` name of `min` or `max` is inlined too (PL.48 (3)).
    let whole_name = matches!(function_name, "min" | "max")
        && matches!(argument, Expr::NameExpr(id) if let_expansions.contains_key(&ast.get(id).name));
    // The predicate of an `any(...)` reads a name as it does outside the aggregate.
    let holds_any = || {
        (_tree_nodes(ast, argument.raw()).into_iter())
            .any(|node| ast.kind(node) == NodeKind::AnyExpr)
    };
    if whole_name
        || aggregate_reads_let_values(ast, function_name, argument, Some(let_expansions))
        || holds_any()
    {
        return let_expansions;
    }
    &EMPTY_LETS
}

/// py: `ir/lowering.py:1429`
pub fn _callee_name(ast: &Ast, expression: Id<CallExpr>) -> String {
    match ast.get(expression).callee {
        NameOrDotted::NameExpr(id) => ast.get(id).name.clone(),
        NameOrDotted::DottedNameExpr(id) => ast.get(id).parts.join("."),
    }
}

/// py: `ir/lowering.py:1437`
#[derive(Debug, Clone)]
pub struct _LetExpansionLoweringError {
    pub expression: Expr,
    pub fact: String,
}

/// py: `ir/lowering.py:1446`
#[derive(Debug, Clone)]
pub struct _WindowExpressionLoweringError {
    pub expression: Expr,
    pub fact: String,
}

/// The `select_items` and `group_by_clause` of a table or query.
fn relation_select(
    ast: &Ast,
    relation: pietto_semantic::py::TableDefOrQueryDef,
) -> (
    &[Id<pietto_ast::ast_nodes::SelectItem>],
    Option<Id<pietto_ast::ast_nodes::GroupByClause>>,
) {
    match relation {
        pietto_semantic::py::TableDefOrQueryDef::TableDef(id) => {
            let node = ast.get(id);
            (&node.select_items, node.group_by_clause)
        }
        pietto_semantic::py::TableDefOrQueryDef::QueryDef(id) => {
            let node = ast.get(id);
            (&node.select_items, node.group_by_clause)
        }
    }
}

/// py: `ir/lowering.py:1455`. For a valid aggregate, whether each group of its relation has a row.
pub fn _is_valid_aggregate_projection(
    ast: &Ast,
    expression: Id<CallExpr>,
    semantic_model: &SemanticModel,
    value_type: &TypeRefIR,
) -> Option<bool> {
    let call = Expr::CallExpr(expression);
    let function_name = semantic_aggregate_call_name(ast, call)?;
    let semantic_value_type = semantic_model.expression_value_types.get(&call)?;
    for (relation, schema) in &semantic_model.relation_row_schemas {
        let (select_items, clause) = relation_select(ast, *relation);
        let grouped = clause.is_some() && sets_of(ast, clause).iter().all(|set| !set.is_empty());
        for item in select_items {
            let item = ast.get(*item);
            let Some(alias) = &item.alias else {
                continue;
            };
            if !aggregate_composition_leaves(ast, item.expression)
                .unwrap_or_default()
                .contains(&call)
            {
                continue;
            }
            if !_aggregate_type_matches_ir(
                ast,
                &function_name,
                expression,
                semantic_model,
                semantic_value_type,
                value_type,
                grouped,
            ) {
                return None;
            }
            let field = schema.fields.get(alias);
            if item.expression != call {
                let valid = field.is_some_and(|field| {
                    field.resolved_type.kind != TypeKind::Unknown
                        || _reads_only_null(ast, item.expression, &IndexMap::new())
                });
                return valid.then_some(grouped);
            }
            let valid = field.is_some_and(|field| {
                field.resolved_type.kind == semantic_value_type.resolved_type.kind
                    && field.resolved_type.name == semantic_value_type.resolved_type.name
                    && field.nullability == semantic_value_type.nullability
            });
            return valid.then_some(grouped);
        }
    }
    None
}

/// Whether the SQL of the aggregate `function` over `arguments` gives 0 where there is nothing to add.
fn or_zero(function: &str, arguments: &[ExpressionIR], has_row: bool) -> bool {
    let never_none = (arguments.iter())
        .all(|value| value.value_type().nullability == crate::ir::model::NullabilityIR::NonNull);
    function == SUM_AGGREGATE_NAME
        && sum_over_nothing(never_none, has_row) == SumOverNothing::OrZero
}

/// py: `ir/lowering.py:1500`
pub fn _aggregate_type_matches_ir(
    ast: &Ast,
    function_name: &str,
    expression: Id<CallExpr>,
    semantic_model: &SemanticModel,
    semantic_value_type: &ValueType,
    value_type: &TypeRefIR,
    grouped: bool,
) -> bool {
    let arguments = &ast.get(expression).arguments;
    let canonical = |argument: Expr| {
        semantic_model
            .expression_value_types
            .get(&argument)
            .map(|argument_type| {
                _canonical_value_type(
                    ast,
                    argument_type,
                    Some(&semantic_model.type_expansions),
                    false,
                )
            })
    };
    let mut expected = if matches!(function_name, "string_agg" | "quantile") && arguments.len() == 2
    {
        canonical(arguments[0]).and_then(|argument| {
            semantic_aggregate_result_value_type(function_name, Some(&argument))
        })
    } else if arguments.is_empty() {
        semantic_aggregate_result_value_type(function_name, None)
    } else if arguments.len() == 1 || function_name == "count_distinct" {
        // A `count_distinct` of several fields has the type of one of them.
        canonical(arguments[0]).and_then(|argument| {
            if matches!(arguments[0], Expr::GeneratorExpr(_)) {
                generator_aggregate_result_value_type(function_name, &argument)
            } else {
                semantic_aggregate_result_value_type(function_name, Some(&argument))
            }
        })
    } else {
        None
    };
    if let Some(value) = &expected
        && ORDERED_VALUE_AGGREGATE_NAMES.contains(&function_name)
    {
        expected = Some(ordered_value_result(value, grouped));
    }
    expected.is_some_and(|expected| {
        *semantic_value_type == *expected
            && value_type.canonical_kind == TypeKindIR::Builtin
            && value_type.canonical_name == expected.resolved_type.name
            && value_type.nullability == _lower_nullability(expected.nullability)
    })
}

/// py: `ir/lowering.py:1554`
pub fn _is_static_connector_call(ast: &Ast, expression: Expr) -> bool {
    matches!(expression, Expr::CallExpr(call)
        if SINGLE_FILE_CONNECTORS.contains(&_callee_name(ast, call).as_str()))
}

/// py: `ir/lowering.py:1563`
pub fn lower_row_schema(
    ast: &Ast,
    schema: &RowSchema,
    semantic_model: &SemanticModel,
) -> Arc<RowSchemaIR> {
    Arc::new(RowSchemaIR {
        fields: schema
            .fields
            .values()
            .map(|field| _lower_row_field(ast, field, semantic_model))
            .collect(),
        is_unknown: schema.is_unknown,
    })
}

/// py: `ir/lowering.py:1577`
pub fn _lower_row_field(
    ast: &Ast,
    field: &RowField,
    semantic_model: &SemanticModel,
) -> Arc<RowFieldIR> {
    let (type_ref, span) = match field.definition {
        Some(definition) => {
            let definition = ast.get(definition);
            (
                lower_type_ref(ast, definition.type_expr, semantic_model),
                Some(lower_span(&definition.span)),
            )
        }
        None => (
            _type_ref_from_semantics(
                &field.resolved_type.name,
                Some(&field.resolved_type),
                Some(&field.resolved_type),
                field.nullability,
                field.digits,
            ),
            None,
        ),
    };
    Arc::new(RowFieldIR {
        name: field.name.clone(),
        type_ref,
        nullability: _lower_nullability(field.nullability),
        span,
    })
}

/// py: `ir/lowering.py:1604`
pub fn _type_ref_from_semantics(
    declared_name: &str,
    resolved: Option<&Arc<ResolvedType>>,
    canonical: Option<&Arc<ResolvedType>>,
    nullability: EffectiveNullability,
    digits: Digits,
) -> Arc<TypeRefIR> {
    let resolved = resolved
        .cloned()
        .unwrap_or_else(|| _unknown_type(declared_name));
    let canonical = canonical
        .cloned()
        .unwrap_or_else(|| _unknown_type("<unknown>"));
    Arc::new(TypeRefIR {
        symbol: _type_symbol(&resolved),
        canonical_symbol: _type_symbol(&canonical),
        declared_name: declared_name.to_owned(),
        canonical_name: canonical.name.clone(),
        kind: type_kind(resolved.kind),
        canonical_kind: type_kind(canonical.kind),
        nullability: _lower_nullability(nullability),
        digits,
    })
}

fn type_kind(kind: TypeKind) -> TypeKindIR {
    match kind {
        TypeKind::Builtin => TypeKindIR::Builtin,
        TypeKind::TypeAlias => TypeKindIR::TypeAlias,
        TypeKind::Enum => TypeKindIR::Enum,
        TypeKind::Shape => TypeKindIR::Shape,
        TypeKind::Unknown => TypeKindIR::Unknown,
    }
}

/// py: `ir/lowering.py:1627`
pub fn _type_symbol(resolved: &ResolvedType) -> Option<Arc<SymbolId>> {
    (resolved.kind != TypeKind::Unknown).then(|| {
        Arc::new(SymbolId {
            namespace: SymbolNamespace::Type,
            name: resolved.name.clone(),
        })
    })
}

/// py: `ir/lowering.py:1638`
pub fn _unknown_type(name: &str) -> Arc<ResolvedType> {
    Arc::new(ResolvedType {
        name: name.to_owned(),
        kind: TypeKind::Unknown,
        definition: None,
    })
}

/// py: `ir/lowering.py:1644`
pub fn _lower_nullability(value: EffectiveNullability) -> NullabilityIR {
    match value {
        EffectiveNullability::NonNull => NullabilityIR::NonNull,
        EffectiveNullability::Nullable => NullabilityIR::Nullable,
        EffectiveNullability::Unknown => NullabilityIR::Unknown,
    }
}

/// py: `ir/lowering.py:1650`
pub fn lower_span(span: &Span) -> Arc<SourceSpan> {
    Arc::new(SourceSpan {
        path: span.path.as_deref().cloned(),
        line: i64::from(span.line),
        column: i64::from(span.column),
        end_line: i64::from(span.end_line),
        end_column: i64::from(span.end_column),
    })
}
