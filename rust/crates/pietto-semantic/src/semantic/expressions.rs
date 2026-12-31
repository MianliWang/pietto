//! Mirror of `pietto.semantic.expressions` (`src/pietto/semantic/expressions.py`, 7104 lines; Pietto 191f0eed).
//!
//! Shapes (IMPLEMENTATION_FREEDOM, blueprint 3.3/3.6):
//! - the twelve keyword arguments every typer threads are one [`Infer`] context; the
//!   `_builtin_shadows` ContextVars are its `shadows` scope;
//! - the `value_types` dict and its subclasses (`_FailedRelationshipTypes`, `_WrittenTypes`,
//!   `DefBodyTypes`) are one [`ValueTypes`] with a [`TypesKind`]; a `ChainMap` of it and the
//!   field types of a `LetValues` is the pair `(value_types, fallback)`;
//! - `bare_value_expressions`, a plain mapping or a `LetValues` (whose `MappingProxyType` hides
//!   it), is [`Lets`]; `LetValues` keeps its mutable state in cells, as Python mutates it
//!   through every reference;
//! - `LetValues.typed` keeps the identity of the diagnostics list (`typed[0] is diagnostics`)
//!   as the list's address, see [`list_id`].
#![allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::too_many_lines,
    clippy::fn_params_excessive_bools
)] // Python signatures kept (RS-6)

use pyvalue::PyStr;
use std::cell::Cell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};
use std::sync::{Mutex, MutexGuard, PoisonError};

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, BetweenExpr, CallExpr, CapturedFieldExpr, CastExpr, ConditionalExpr, Definition, Expr, Id,
    LiteralExpr, LiteralOrigin, LiteralValue, MembershipExpr, ModuleDeclarationKind, NameExpr,
    NameOrDotted, NodeId, Nullability, Script, SelectItem, ShapeDef, ShapeItem, Span, TypeArgument,
    TypeDef, TypeExpr, UnaryExpr, WindowExpr,
};
use pietto_ast::inline_argument::InlinedArgument;
use pietto_diag::errors::{Diagnostic, Fix, Severity, SourceLocation};
use pietto_diag::python_words::{self, Kind};

use crate::_builtin_shadows::{ShadowScope, in_concat_file};
use crate::semantic::aggregates::{
    INTERNAL_ORDER_ONLY, ORDERED_AGGREGATE_NAMES, ORDERED_VALUE_AGGREGATE_NAMES,
    SEMANTIC_AGGREGATE_NAMES, accepts_argument_form, accepts_projection_argument,
    aggregate_argument_can_use_let_scope, aggregate_composition_leaves, aggregate_reads_let_values,
    aggregates_rows, contains_semantic_aggregate, count_distinct_tuple_diagnostic, counting_way,
    extremum_reads_let, extremum_refuses_let, fewer_digits, generator_aggregate_result_value_type,
    has_unknown_field_reference, internal_order_diagnostic, invalid_context_diagnostic,
    is_count_distinct_tuple, is_semantic_aggregate_call, list_generator_of, ordered_value_result,
    quantile_digits, quantile_fraction_diagnostic, renamed_field, semantic_aggregate_call_name,
    semantic_projection_aggregate_result_value_type, unknown_places_diagnostic,
    with_quantile_digits,
};
use crate::semantic::analyzer::_decimal_precision_scale_fact;
use crate::semantic::catalog::{
    _ADD_MONTHS_TIMESTAMP, BuiltinFunction, CIVIL_DATE_PART_NAMES, GROUPING_FLAG_NAMES,
    builtin_signature, is_builtin_function_name,
};
use crate::semantic::constant_expressions::{
    constant_digits, constant_value, divides_by_int_name, free_constant, holds_rounded_constant,
    written_number,
};
use crate::semantic::constant_numbers::ConstantNumber;
use crate::semantic::constants;
use crate::semantic::constructor_calls::written_extremum;
use crate::semantic::decimal_quotients::{self, Core, Fraction, Part, Step};
use crate::semantic::decimal_rounding::{ROUNDINGS, Rounding};
use crate::semantic::decimal_types::{self, DecimalType, Digits, TooFine};
use crate::semantic::grouping_sets::{MOST_FLAGS, flag_type, is_flag, sets_of};
use crate::semantic::inline_functions::{_children, _text};
use crate::semantic::model::{
    EffectiveNullability, ResolvedType, RowField, RowSchema, TypeKind, ValueType, ValueTypeKind,
};
use crate::semantic::relationship_predicates::RelationshipCallFailure;
use crate::semantic::row_lookup::{bare_field, has_bare_field, qualified_field};
use crate::semantic::times;
use crate::semantic::typed_places;
use crate::semantic::window_navigation_analysis::_is_count_parameter;

/// py: `semantic/expressions.py:106`
pub use crate::semantic::relations::RelationDefinition;
/// py: `semantic/expressions.py:107`
pub type DerivedRelation = crate::py::TableDefOrQueryDef;

/// A diagnostics list (a Python `list[Diagnostic]` out-parameter).
pub type Diags = Vec<Arc<Diagnostic>>;
/// `dict[Expression, ValueType]` (keyed by node identity, see the crate's open design point).
pub type TypeMap = IndexMap<Expr, Arc<ValueType>>;
/// `Mapping[TypeExpr, ResolvedType]`.
pub type TypeExpansions = IndexMap<Id<TypeExpr>, Arc<ResolvedType>>;
/// `Mapping[str, ValueType]`.
pub type NameTypes = IndexMap<String, Arc<ValueType>>;
/// `Mapping[str, Expression]`.
pub type NameExprs = IndexMap<String, Expr>;

static EMPTY_LETS: LazyLock<NameExprs> = LazyLock::new(IndexMap::new);
static EMPTY_NAMES: LazyLock<BTreeSet<String>> = LazyLock::new(BTreeSet::new);

/// The identity of a diagnostics list (`typed[0] is diagnostics`): its address. A list typing
/// records stays alive while any part typed into it can be read back (`_written_form` reads
/// the parts of the expression typed into the live list), so no dead list's address is
/// compared with a live one's there.
#[must_use]
pub fn list_id(diagnostics: &Diags) -> usize {
    std::ptr::from_ref(diagnostics).addr()
}

/// Python's clamped `items[start:end]`.
fn slice<T>(items: &[T], start: usize, end: usize) -> &[T] {
    let end = end.min(items.len());
    &items[start.min(end)..end]
}

fn span_of(ast: &Ast, expression: Expr) -> &Span {
    crate::py::span(ast, expression.raw())
}

/// py: `semantic/expressions.py:109`
pub static _UNKNOWN_VALUE_TYPE: LazyLock<Arc<ValueType>> = LazyLock::new(|| {
    Arc::new(ValueType {
        resolved_type: Arc::new(ResolvedType {
            name: "<unknown>".to_owned(),
            kind: TypeKind::Unknown,
            definition: None,
        }),
        nullability: EffectiveNullability::Unknown,
        kind: ValueTypeKind::Unknown,
        digits: Default::default(),
    })
});

fn unknown() -> Arc<ValueType> {
    _UNKNOWN_VALUE_TYPE.clone()
}

fn builtin_function(name: &str, parameters: &[&str], result: &str) -> Arc<BuiltinFunction> {
    Arc::new(BuiltinFunction {
        name: name.to_owned(),
        parameter_types: parameters.iter().map(|&item| item.to_owned()).collect(),
        return_type: result.to_owned(),
    })
}

/// py: `semantic/expressions.py:114`
pub static _NULLIF_SIGNATURE: LazyLock<Arc<BuiltinFunction>> =
    LazyLock::new(|| builtin_function("nullif", &["T", "T"], "T"));
/// py: `semantic/expressions.py:115`
pub static _SAME_VALUE_SIGNATURE: LazyLock<Arc<BuiltinFunction>> =
    LazyLock::new(|| builtin_function("same_value", &["T", "T"], "Bool"));
/// py: `semantic/expressions.py:116`
pub static _SIGN_SIGNATURE: LazyLock<Arc<BuiltinFunction>> =
    LazyLock::new(|| builtin_function("sign", &["Int|Decimal"], "Int"));

/// py: `semantic/expressions.py:119` (`_KNOWN_EXPRESSIONS`): every [`Expr`] class is one, so
/// `type(expression) not in _KNOWN_EXPRESSIONS` never holds for a typed expression.
#[must_use]
pub const fn _known_expression(_expression: Expr) -> bool {
    true
}

/// py: `semantic/expressions.py:144`
pub const QUERY_PARAMETER_TYPES: &[&str] = &[
    "Bool",
    "Int",
    "Float",
    "Text",
    "Decimal",
    "Date",
    "Timestamp",
    "UUID",
];

/// py: `semantic/expressions.py:154`
#[must_use]
pub fn _query_parameter_nullability(nullability: Nullability) -> Option<EffectiveNullability> {
    match nullability {
        Nullability::NotNull => Some(EffectiveNullability::NonNull),
        Nullability::Nullable => Some(EffectiveNullability::Nullable),
        Nullability::Implicit => None,
    }
}

/// The flavour of a [`ValueTypes`]: which Python dict subclass it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TypesKind {
    /// A plain `dict`.
    #[default]
    Plain,
    /// `_FailedRelationshipTypes`.
    FailedRelationship,
    /// `_WrittenTypes`.
    Written,
}

/// `dict[Expression, ValueType]` and its subclasses: the types, and for
/// `_FailedRelationshipTypes`/`_WrittenTypes` the failures by call identity, and for
/// `_WrittenTypes` the diagnostics of each kept part by identity.
#[derive(Clone, Debug, Default)]
pub struct ValueTypes {
    pub items: TypeMap,
    pub kind: TypesKind,
    pub diagnostics: HashMap<NodeId, Diags>,
    pub failures: IndexMap<NodeId, Arc<RelationshipCallFailure>>,
}

impl Deref for ValueTypes {
    type Target = TypeMap;
    fn deref(&self) -> &TypeMap {
        &self.items
    }
}

impl DerefMut for ValueTypes {
    fn deref_mut(&mut self) -> &mut TypeMap {
        &mut self.items
    }
}

impl ValueTypes {
    /// A plain `{}`.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// A plain dict holding `items`.
    #[must_use]
    pub fn from_items(items: TypeMap) -> Self {
        Self {
            items,
            ..Self::default()
        }
    }

    /// py: `semantic/expressions.py:580` (`_FailedRelationshipTypes(failures)`)
    #[must_use]
    pub fn failed(failures: &[Arc<RelationshipCallFailure>]) -> Self {
        Self {
            kind: TypesKind::FailedRelationship,
            failures: failures
                .iter()
                .map(|failure| (failure.expression.raw(), failure.clone()))
                .collect(),
            ..Self::default()
        }
    }

    /// py: `semantic/expressions.py:594` (`_WrittenTypes()`)
    #[must_use]
    pub fn written() -> Self {
        Self {
            kind: TypesKind::Written,
            ..Self::default()
        }
    }

    /// `isinstance(value_types, (_FailedRelationshipTypes, _WrittenTypes))`.
    #[must_use]
    pub fn holds_failures(&self) -> bool {
        matches!(
            self.kind,
            TypesKind::FailedRelationship | TypesKind::Written
        )
    }
}

/// `bare_value_expressions`: a plain mapping, or a [`LetValues`] (`type(lets) is LetValues`).
#[derive(Clone, Copy, Debug)]
pub enum Lets<'a> {
    Plain(&'a NameExprs),
    Values(&'a LetValues),
}

impl<'a> Lets<'a> {
    /// The mapping.
    #[must_use]
    pub fn map(self) -> &'a NameExprs {
        match self {
            Self::Plain(map) => map,
            Self::Values(values) => &values.items,
        }
    }

    /// `self` when `type(self) is LetValues`.
    #[must_use]
    pub fn values(self) -> Option<&'a LetValues> {
        match self {
            Self::Plain(_) => None,
            Self::Values(values) => Some(values),
        }
    }

    /// `MappingProxyType(self)`: the same names, no longer a `LetValues`.
    #[must_use]
    pub fn proxy(self) -> Self {
        Self::Plain(self.map())
    }
}

fn lets_map(lets: Option<Lets<'_>>) -> Option<&NameExprs> {
    lets.map(Lets::map)
}

fn let_values(lets: Option<Lets<'_>>) -> Option<&LetValues> {
    lets.and_then(Lets::values)
}

/// `type(lets) is LetValues and lets.differs`.
fn differing(lets: Option<Lets<'_>>) -> Option<&LetValues> {
    let_values(lets).filter(|values| values.differs())
}

/// A project JOIN seeds the types of field reads, but a method receiver occurs only in the
/// callee's spelling. This lookup is for its diagnostic alone.
type MethodField<'a> = &'a dyn Fn(&str) -> Option<Arc<ResolvedType>>;

/// The keyword arguments every typer of this module threads (`_infer`'s), plus the
/// `_builtin_shadows` scope its ContextVars hold.
#[derive(Clone, Copy)]
pub struct Infer<'a> {
    pub method_field: Option<MethodField<'a>>,
    pub shadows: &'a ShadowScope,
    pub row_schema: &'a RowSchema,
    pub report_unknown_name: bool,
    pub field_qualifier: Option<&'a str>,
    pub allow_aggregate_projection: bool,
    pub bare_value_types: Option<&'a NameTypes>,
    pub bare_value_expressions: Option<Lets<'a>>,
    pub suppressed_unknown_names: Option<&'a BTreeSet<String>>,
    pub type_expansions: Option<&'a TypeExpansions>,
    pub relation_columns: Option<&'a TypeMap>,
}

impl<'a> Infer<'a> {
    /// The defaults with `row_schema` and `report_unknown_name`.
    #[must_use]
    pub fn new(
        shadows: &'a ShadowScope,
        row_schema: &'a RowSchema,
        report_unknown_name: bool,
    ) -> Self {
        Self {
            shadows,
            row_schema,
            report_unknown_name,
            field_qualifier: None,
            method_field: None,
            allow_aggregate_projection: false,
            bare_value_types: None,
            bare_value_expressions: None,
            suppressed_unknown_names: None,
            type_expansions: None,
            relation_columns: None,
        }
    }

    /// The arguments a typer passes to `_infer` for an operand: all but
    /// `allow_aggregate_projection`.
    #[must_use]
    pub fn child(&self) -> Self {
        Self {
            allow_aggregate_projection: false,
            ..*self
        }
    }

    fn lets(&self) -> Option<&'a NameExprs> {
        lets_map(self.bare_value_expressions)
    }
}

/// py: `semantic/expressions.py:163` — the `checks_inlined_arguments` decorator applied to
/// one call of a clause-specific typer `infer`, which types `expression` into `diagnostics`
/// and `value_types`: the type it records for the expression is the checked one.
pub fn checks_inlined_arguments(
    ast: &mut Ast,
    expression: Expr,
    diagnostics: &mut Diags,
    value_types: &mut ValueTypes,
    type_expansions: Option<&TypeExpansions>,
    infer: impl FnOnce(&mut Ast, &mut Diags, &mut ValueTypes) -> Arc<ValueType>,
) -> Arc<ValueType> {
    let reported = diagnostics.len();
    let inferred = infer(ast, diagnostics, value_types);
    let value_type = _check_inlined_argument(
        ast,
        expression,
        inferred,
        diagnostics,
        type_expansions,
        Some(reported),
    );
    value_types.insert(expression, value_type.clone());
    value_type
}

/// py: `semantic/expressions.py:193`
pub fn _check_inlined_argument(
    ast: &Ast,
    expression: Expr,
    value_type: Arc<ValueType>,
    diagnostics: &mut Diags,
    type_expansions: Option<&TypeExpansions>,
    reported: Option<usize>,
) -> Arc<ValueType> {
    let erroneous =
        reported.is_some_and(|reported| _has_error(slice(diagnostics, reported, usize::MAX)));
    if _fits_parameters(
        ast,
        expression,
        &value_type,
        diagnostics,
        type_expansions,
        erroneous,
        None,
        None,
    ) {
        return value_type;
    }
    unknown()
}

pub(crate) fn parameter_error(slot: &InlinedArgument) -> String {
    format!(
        "Invalid argument for def {} at position {} ({}):",
        slot.function, slot.position, slot.parameter
    )
}

/// py: `semantic/expressions.py:216`
#[must_use]
pub fn _has_error(diagnostics: &[Arc<Diagnostic>]) -> bool {
    diagnostics
        .iter()
        .any(|item| item.severity == Severity::Error)
}

/// py: `semantic/expressions.py:220`
pub fn _fits_parameters(
    ast: &Ast,
    expression: Expr,
    value_type: &ValueType,
    diagnostics: &mut Diags,
    type_expansions: Option<&TypeExpansions>,
    erroneous: bool,
    null: Option<bool>,
    unchecked: Option<&dyn Fn() -> bool>,
) -> bool {
    if ast.inlined_arguments(expression).is_empty() {
        return true;
    }
    let null_cell = Cell::new(null);
    let is_null = || match null_cell.get() {
        Some(null) => null,
        None => {
            let null = always_null(ast, expression, None);
            null_cell.set(Some(null));
            null
        }
    };
    let known = value_type.kind != ValueTypeKind::Unknown;
    if !known && (erroneous || !is_null()) {
        return true;
    }
    let canonical = if known {
        _canonical_resolved_type(ast, value_type, type_expansions)
    } else {
        None
    };
    // Report every failed call. Its value becomes unknown inside that call,
    // but an independent use of the same column still has its inferred type.
    let mut usable = false;
    'calls: for (_, slots) in ast.argument_checks(expression) {
        for slot in slots {
            let type_fits = !known
                || canonical.as_ref().is_some_and(|canonical| {
                    canonical.kind == TypeKind::Builtin
                        && (canonical.name == slot.type_name
                            || (slot.nullable && _fits_null_number(canonical, slot, &is_null)))
                });
            if type_fits
                && (slot.nullable
                    || (value_type.nullability == EffectiveNullability::NonNull && !is_null())
                    || (value_type.nullability == EffectiveNullability::Unknown
                        && unchecked.is_some()
                        && !is_null()
                        && unchecked.is_some_and(|unchecked| unchecked())))
            {
                continue;
            }
            let actual = if type_fits && is_null() {
                "null".to_owned()
            } else {
                let name = canonical
                    .as_ref()
                    .map_or(&value_type.resolved_type.name, |canonical| &canonical.name);
                format!("{name}{}", _nullability_text(value_type.nullability))
            };
            let expected = if slot.nullable { " | None" } else { "" };
            diagnostics.push(Arc::new(Diagnostic::new(
                "PIE-S2395",
                Severity::Error,
                format!(
                    "{} expected {}{expected}, got {actual}",
                    parameter_error(slot),
                    slot.type_name
                ),
                _span_location(&slot.call),
                None,
            )));
            // An inner call's parameter comes first; once it does not fit, the
            // value is unknown to every call around it.
            continue 'calls;
        }
        usable = true;
    }
    usable
}

/// py: `semantic/expressions.py:316` (`_UNKNOWN_SPREADING`)
fn _unknown_spreading(expression: Expr) -> bool {
    matches!(
        expression,
        Expr::CallExpr(_)
            | Expr::BinaryExpr(_)
            | Expr::UnaryExpr(_)
            | Expr::ConditionalExpr(_)
            | Expr::CastExpr(_)
            | Expr::BetweenExpr(_)
            | Expr::MembershipExpr(_)
    )
}

/// py: `semantic/expressions.py:327`
#[must_use]
pub fn _typed_beside_unknown(
    ast: &Ast,
    expression: Expr,
    value_types: &TypeMap,
    row_schema: &RowSchema,
    lets: Option<Lets<'_>>,
) -> bool {
    let empty = TypeMap::new();
    let part_types = let_values(lets).map_or(&empty, |values| &values.part_types);
    let names = lets_map(lets);
    let mut pending = vec![expression];
    let mut expanded: HashSet<String> = HashSet::new();
    while let Some(node) = pending.pop() {
        if let Expr::NameExpr(id) = node {
            let name = &ast.get(id).name;
            if let Some(value) = names
                .filter(|names| !names.is_empty())
                .and_then(|names| names.get(name))
                && !has_bare_field(row_schema, name)
                && !expanded.contains(name)
            {
                expanded.insert(name.clone());
                pending.push(*value);
            }
            continue;
        }
        let like = matches!(node, Expr::ComparisonExpr(id)
            if matches!(ast.get(id).operator.as_str(), "like" | "not like"));
        if !_unknown_spreading(node) && !like {
            continue;
        }
        let children = _captured_field_children(ast, node);
        if matches!(node, Expr::CallExpr(_))
            && children.iter().any(|child| {
                value_types
                    .get(child)
                    .or_else(|| part_types.get(child))
                    .is_some_and(|child_type| child_type.kind == ValueTypeKind::Unknown)
            })
        {
            return true;
        }
        pending.extend(children);
    }
    false
}

/// py: `semantic/expressions.py:375` (`_RETYPED_FROM_OPERANDS`)
fn _retyped_from_operands(expression: Expr) -> bool {
    matches!(
        expression,
        Expr::LiteralExpr(_)
            | Expr::UnaryExpr(_)
            | Expr::BinaryExpr(_)
            | Expr::ComparisonExpr(_)
            | Expr::BetweenExpr(_)
            | Expr::IsNullExpr(_)
            | Expr::ConditionalExpr(_)
            | Expr::MembershipExpr(_)
            | Expr::CastExpr(_)
            | Expr::CallExpr(_)
    )
}

/// `dataclasses.replace(node)`: a copy, equal to it, without its `def` parameters.
fn replaced(ast: &mut Ast, expression: Expr) -> Expr {
    let raw = ast
        .replace_children(expression.raw(), &mut |_, child| child)
        .expect("replace() of a checked node passes its checks");
    Expr::of(ast, raw).expect("a copy of an expression is an expression")
}

/// py: `semantic/expressions.py:389`
pub fn unfit_argument(
    ast: &mut Ast,
    shadows: &ShadowScope,
    function_name: &str,
    argument: Expr,
    let_expansions: Option<&NameExprs>,
    value_types: Option<&TypeMap>,
    type_expansions: Option<&TypeExpansions>,
) -> bool {
    let Some(value_types) = value_types else {
        return false;
    };
    if ast.inlined_arguments(argument).is_empty() {
        return false;
    }
    let (value_type, null, erroneous);
    if aggregate_argument_can_use_let_scope(ast, function_name, argument, let_expansions) {
        let bindings = let_expansions.expect("a let scope argument reads its bindings");
        let Expr::NameExpr(id) = argument else {
            unreachable!("a let scope argument is a name")
        };
        let name = ast.get(id).name.clone();
        value_type = value_types.get(&bindings[&name]).cloned();
        // A read of a binding has no error of its own; a binding with one is
        // not written in, so it is not null (`_written_null`).
        null = _written_null(ast, shadows, &name, bindings, value_types, type_expansions);
        erroneous = false;
    } else if _retyped_from_operands(argument) {
        let mut operands = ValueTypes::new();
        for child in _captured_field_children(ast, argument) {
            if let Some(child_type) = value_types.get(&child) {
                operands.insert(child, child_type.clone());
            }
        }
        let copy = replaced(ast, argument);
        let row = RowSchema::default();
        let mut cx = Infer::new(shadows, &row, false);
        cx.type_expansions = type_expansions;
        let typed = _infer(ast, copy, &cx, &mut operands, &mut Vec::new(), None);
        null = always_null(ast, argument, None);
        erroneous = null
            && typed.kind == ValueTypeKind::Unknown
            && _has_own_error(ast, shadows, argument, value_types, type_expansions);
        value_type = Some(typed);
    } else {
        return false;
    }
    value_type.is_some_and(|value_type| {
        !_fits_parameters(
            ast,
            argument,
            &value_type,
            &mut Vec::new(),
            type_expansions,
            erroneous,
            Some(null),
            None,
        )
    })
}

/// py: `semantic/expressions.py:445`
pub fn _written_null(
    ast: &mut Ast,
    shadows: &ShadowScope,
    name: &str,
    bindings: &NameExprs,
    value_types: &TypeMap,
    type_expansions: Option<&TypeExpansions>,
) -> bool {
    let mut reached: HashSet<String> = HashSet::from([name.to_owned()]);
    let mut pending = vec![name.to_owned()];
    while let Some(current) = pending.pop() {
        let mut nodes = vec![bindings[&current]];
        while let Some(node) = nodes.pop() {
            let Expr::NameExpr(id) = node else {
                nodes.extend(_null_operands(ast, node));
                continue;
            };
            let read = &ast.get(id).name;
            if bindings.contains_key(read) && !reached.contains(read) {
                reached.insert(read.clone());
                pending.push(read.clone());
            }
        }
    }
    let mut nulls: IndexMap<String, bool> = IndexMap::new();
    for (current, &value) in bindings {
        if !reached.contains(current) {
            continue;
        }
        let null = always_null(ast, value, Some(&nulls))
            && !_has_own_error(ast, shadows, value, value_types, type_expansions);
        nulls.insert(current.clone(), null);
    }
    nulls[name]
}

/// py: `semantic/expressions.py:481`
pub fn _has_own_error(
    ast: &mut Ast,
    shadows: &ShadowScope,
    expression: Expr,
    value_types: &TypeMap,
    type_expansions: Option<&TypeExpansions>,
) -> bool {
    let mut seeds = ValueTypes::new();
    let mut pending = vec![expression];
    while let Some(node) = pending.pop() {
        let children = _captured_field_children(ast, node);
        if !children.is_empty() {
            pending.extend(children);
        } else if let Some(seed) = value_types.get(&node) {
            seeds.insert(node, seed.clone());
        } else if matches!(node, Expr::CapturedFieldExpr(_)) {
            // Typed only by its let's capture environment.
            return true;
        }
    }
    let mut found = Vec::new();
    let copy = replaced(ast, expression);
    let row = RowSchema::default();
    let mut cx = Infer::new(shadows, &row, false);
    cx.type_expansions = type_expansions;
    _infer(ast, copy, &cx, &mut seeds, &mut found, None);
    _has_error(&found)
}

/// py: `semantic/expressions.py:516` — the `let:` values typing follows by name, and what
/// writing them into `def` arguments found (see the Python docstring).
#[derive(Debug, Default)]
pub struct LetValues {
    pub items: NameExprs,
    pub erroneous: BTreeSet<String>,
    pub field_types: Option<TypeMap>,
    pub part_types: TypeMap,
    pub written: Mutex<IndexMap<String, Option<Arc<_Written>>>>,
    pub differs: AtomicBool,
    /// By expression identity: ([`list_id`] of the list it was typed into, start, end).
    pub typed: Mutex<HashMap<NodeId, (usize, usize, usize)>>,
    pub checked: Mutex<HashMap<NodeId, Option<Arc<_Written>>>>,
}
impl PartialEq for LetValues {
    /// Python identity (a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for LetValues {}
impl std::hash::Hash for LetValues {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state);
    }
}
/// The state a `LetValues` keeps (never held across a call that locks it again).
fn lock<T>(state: &Mutex<T>) -> MutexGuard<'_, T> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

impl LetValues {
    /// `self.differs`.
    #[must_use]
    pub fn differs(&self) -> bool {
        self.differs.load(Ordering::Relaxed)
    }

    /// py: line 547
    #[must_use]
    pub fn new(
        values: Option<&NameExprs>,
        erroneous: Option<BTreeSet<String>>,
        field_types: Option<TypeMap>,
        part_types: Option<&TypeMap>,
    ) -> Self {
        Self {
            items: values.cloned().unwrap_or_default(),
            erroneous: erroneous.unwrap_or_default(),
            field_types,
            part_types: part_types.cloned().unwrap_or_default(),
            ..Self::default()
        }
    }

    /// `len(self)`.
    #[must_use]
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// `not self`.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

/// py: `semantic/expressions.py:565`
#[derive(Debug, Clone, PartialEq)]
pub struct _Written {
    pub form: Expr,
    pub value_type: Option<Arc<ValueType>>,
    pub always_null: bool,
    pub size: i64,
    pub levels: i64,
    pub errors: Vec<Arc<Diagnostic>>,
}

/// `dataclasses.replace(error, location=at)`.
fn relocated(error: &Diagnostic, at: &Arc<SourceLocation>) -> Arc<Diagnostic> {
    Arc::new(Diagnostic {
        location: at.clone(),
        ..error.clone()
    })
}

fn lookup<'m>(
    value_types: &'m ValueTypes,
    fallback: Option<&'m TypeMap>,
    node: Expr,
) -> Option<&'m Arc<ValueType>> {
    value_types
        .get(&node)
        .or_else(|| fallback.and_then(|fallback| fallback.get(&node)))
}

struct FormWalk<'w> {
    lets: &'w LetValues,
    row_schema: &'w RowSchema,
    value_types: &'w ValueTypes,
    fallback: Option<&'w TypeMap>,
    diagnostics: Option<&'w Diags>,
    root_type: Option<&'w Arc<ValueType>>,
    reads_let: &'w dyn Fn(&str) -> bool,
    seeds: ValueTypes,
}

impl FormWalk<'_> {
    fn keep(&mut self, part: Expr, value_type: Arc<ValueType>, node: Expr) {
        self.seeds.insert(part, value_type);
        let typed = lock(&self.lets.typed).get(&node.raw()).copied();
        if let (Some((list, start, end)), Some(diagnostics)) = (typed, self.diagnostics)
            && list == list_id(diagnostics)
        {
            self.seeds
                .diagnostics
                .insert(part.raw(), slice(diagnostics, start, end).to_vec());
        }
    }

    fn walk(
        &mut self,
        ast: &mut Ast,
        node: Expr,
        root: bool,
    ) -> Option<(Expr, bool, bool, i64, i64)> {
        if !root {
            let checked = lock(&self.lets.checked).get(&node.raw()).cloned();
            if let Some(argument) = checked {
                let argument = argument?;
                let Some(value_type) = argument.value_type.clone() else {
                    return Some((
                        node,
                        false,
                        argument.always_null,
                        argument.size,
                        argument.levels,
                    ));
                };
                // Still the argument of its calls: one that does not fit stays
                // unknown, and is no null literal, around it.
                let own = ast.inlined_arguments(node).to_vec();
                let form = if _is_null_literal(ast, argument.form) {
                    let mut slots = ast.inlined_arguments(argument.form).to_vec();
                    slots.extend(own);
                    let at = span_of(ast, argument.form).clone();
                    _null_fitting(ast, &at, &slots)
                } else {
                    own.into_iter().fold(argument.form, |form, slot| {
                        ast.with_inlined_argument(form, slot)
                    })
                };
                self.keep(form, value_type, node);
                return Some((
                    form,
                    true,
                    argument.always_null,
                    argument.size,
                    argument.levels,
                ));
            }
        }
        if let Expr::NameExpr(id) = node {
            let name = ast.get(id).name.clone();
            if !has_bare_field(self.row_schema, &name) && (self.reads_let)(&name) {
                let written = lock(&self.lets.written).get(&name).cloned().flatten();
                if let Some(written) = written {
                    if _is_null_literal(ast, written.form) {
                        let mut slots = ast.inlined_arguments(written.form).to_vec();
                        if !root {
                            slots.extend(ast.inlined_arguments(node).iter().cloned());
                        }
                        let at = span_of(ast, node).clone();
                        let literal = _null_fitting(ast, &at, &slots);
                        return Some((literal, true, true, written.size, written.levels));
                    }
                    let typed_here = if root {
                        self.root_type.cloned()
                    } else {
                        lookup(self.value_types, self.fallback, node).cloned()
                    };
                    if !(!written.errors.is_empty()
                        || written.always_null
                        || typed_here != written.value_type)
                    {
                        // Typed where it stands as it is written.
                        return Some((node, false, false, written.size, written.levels));
                    }
                    let result = if root { replaced(ast, node) } else { node };
                    self.seeds.insert(
                        result,
                        written
                            .value_type
                            .clone()
                            .expect("a written binding has its type"),
                    );
                    let at = _span_location(span_of(ast, node));
                    self.seeds.diagnostics.insert(
                        result.raw(),
                        written
                            .errors
                            .iter()
                            .map(|error| relocated(error, &at))
                            .collect(),
                    );
                    return Some((
                        result,
                        true,
                        written.always_null,
                        written.size,
                        written.levels,
                    ));
                }
            }
        }
        if matches!(node, Expr::CapturedFieldExpr(_))
            && lookup(self.value_types, self.fallback, node).is_none()
        {
            return None;
        }
        let (mut size, mut levels) = (1_i64, 0_i64);
        let mut walked: Vec<(Expr, Expr, bool)> = Vec::new();
        let mut nulls: HashMap<NodeId, bool> = HashMap::new();
        for child in _captured_field_children(ast, node) {
            let (form, changed, null, child_size, child_levels) = self.walk(ast, child, false)?;
            nulls.insert(child.raw(), null);
            // A let read may already count a saturated expansion.
            size = size.saturating_add(child_size);
            levels = levels.max(child_levels);
            walked.push((child, form, changed));
        }
        levels += crate::semantic::let_bindings::_level_weight(ast, node);
        let operands: Vec<bool> = _null_operands(ast, node)
            .iter()
            .map(|child| nulls[&child.raw()])
            .collect();
        let null = match node {
            Expr::LiteralExpr(id) => matches!(ast.get(id).value, LiteralValue::None),
            Expr::CallExpr(_) | Expr::ConditionalExpr(_) => {
                !operands.is_empty() && operands.iter().all(|&null| null)
            }
            _ => operands.iter().any(|&null| null),
        };
        if !walked.iter().any(|(_, _, changed)| *changed)
            || (matches!(node, Expr::CallExpr(_)) && is_semantic_aggregate_call(ast, node))
        {
            return Some((node, false, null, size, levels));
        }
        for &(child, _, changed) in &walked {
            if !changed
                && let Some(child_type) = lookup(self.value_types, self.fallback, child).cloned()
            {
                self.keep(child, child_type, child);
            }
        }
        let forms: HashMap<NodeId, Expr> = walked
            .iter()
            .map(|&(child, form, _)| (child.raw(), form))
            .collect();
        let mut result = _with_children(ast, node, &forms);
        if !root {
            for slot in ast.inlined_arguments(node).to_vec() {
                result = ast.with_inlined_argument(result, slot);
            }
        }
        if let Some(failure) = self.seeds.failures.get(&node.raw()).cloned() {
            let Expr::CallExpr(call) = result else {
                panic!("AssertionError: a failed relationship call stays a call")
            };
            self.seeds.failures.insert(
                result.raw(),
                Arc::new(RelationshipCallFailure {
                    call: failure.call,
                    expression: call,
                    diagnostics: failure.diagnostics.clone(),
                }),
            );
        }
        Some((result, true, null, size, levels))
    }
}

/// py: `semantic/expressions.py:600` — `value_types` with `fallback` is the Python
/// `ChainMap(value_types, lets.field_types)` (`fallback` holds the field types).
pub fn _written_form(
    ast: &mut Ast,
    expression: Expr,
    lets: &LetValues,
    row_schema: &RowSchema,
    value_types: &ValueTypes,
    fallback: Option<&TypeMap>,
    diagnostics: Option<&Diags>,
    root: bool,
    root_type: Option<&Arc<ValueType>>,
    reads_let: &dyn Fn(&str) -> bool,
) -> Option<(Expr, ValueTypes, bool, bool, i64, i64)> {
    let mut seeds = ValueTypes::written();
    if value_types.holds_failures() {
        seeds.failures.extend(
            value_types
                .failures
                .iter()
                .map(|(key, value)| (*key, value.clone())),
        );
    }
    let mut walk = FormWalk {
        lets,
        row_schema,
        value_types,
        fallback,
        diagnostics,
        root_type,
        reads_let,
        seeds,
    };
    let (form, changed, null, size, levels) = walk.walk(ast, expression, root)?;
    Some((form, walk.seeds, changed, null, size, levels))
}

/// py: `semantic/expressions.py:747`
pub fn _null_fitting(ast: &mut Ast, span: &Span, slots: &[InlinedArgument]) -> Expr {
    let literal = Expr::LiteralExpr(ast.push(LiteralExpr {
        span: span.clone(),
        value: LiteralValue::None,
    }));
    for slot in slots {
        if !slot.nullable {
            return ast.with_inlined_argument(literal, slot.clone());
        }
    }
    literal
}

/// py: `semantic/expressions.py:760`
#[must_use]
pub fn _span_location(span: &Span) -> Arc<SourceLocation> {
    crate::py::location(span)
}

/// py: `semantic/expressions.py:770`
pub fn _with_children(ast: &mut Ast, node: Expr, forms: &HashMap<NodeId, Expr>) -> Expr {
    let raw = ast
        .replace_children(node.raw(), &mut |_, child| {
            forms.get(&child).map_or(child, |form| form.raw())
        })
        .expect("replace() with typed forms passes its checks");
    Expr::of(ast, raw).expect("a rebuilt expression is an expression")
}

/// py: `semantic/expressions.py:786`
pub fn _write_lets(
    ast: &mut Ast,
    shadows: &ShadowScope,
    lets: &LetValues,
    row_schema: &RowSchema,
    value_types: &ValueTypes,
    field_qualifier: Option<&str>,
    bare_value_types: Option<&NameTypes>,
    type_expansions: Option<&TypeExpansions>,
) {
    let pending: Vec<String> = {
        let written = lock(&lets.written);
        let mut pending: Vec<String> = lets
            .items
            .keys()
            .rev()
            .take_while(|name| !written.contains_key(*name))
            .cloned()
            .collect();
        pending.reverse();
        pending
    };
    // The parts of a value are typed as where it is bound: by the row, or by
    // the field types the values read where there is no row.
    let fallback = lets.field_types.as_ref();
    for name in pending {
        lock(&lets.written).insert(name.clone(), None);
        if lets.erroneous.contains(&name) {
            continue;
        }
        let Some((form, mut seeds, changed, null, size, levels)) = _written_form(
            ast,
            lets.items[&name],
            lets,
            row_schema,
            value_types,
            fallback,
            None,
            false,
            None,
            &|_| true,
        ) else {
            continue;
        };
        let mut found: Diags = Vec::new();
        let value_type = if _is_null_literal(ast, form) {
            // A read writes the literal itself (`_written_form`).
            unknown()
        } else if let Some(bare) = bare_value_types
            .and_then(|types| types.get(&name))
            .filter(|_| !changed)
        {
            bare.clone()
        } else {
            // Without a row, a field below a part that is not kept whole, as
            // in `not o.flag`, takes the type it has where it is bound.
            let field_types = lets.field_types.as_ref();
            let mut nodes = if field_types.is_some_and(|types| !types.is_empty()) {
                vec![form]
            } else {
                Vec::new()
            };
            while let Some(node) = nodes.pop() {
                if !matches!(node, Expr::NameExpr(_) | Expr::DottedNameExpr(_)) {
                    nodes.extend(_captured_field_children(ast, node));
                } else if let Some(field_type) = field_types.and_then(|types| types.get(&node)) {
                    seeds.entry(node).or_insert_with(|| field_type.clone());
                }
            }
            let mut cx = Infer::new(shadows, row_schema, false);
            cx.field_qualifier = field_qualifier;
            cx.bare_value_types = bare_value_types;
            cx.bare_value_expressions = Some(Lets::Plain(&lets.items));
            cx.type_expansions = type_expansions;
            _infer(ast, form, &cx, &mut seeds, &mut found, None)
        };
        // Each error moves to the read that writes the value in, so the
        // binding keeps one of each.
        let at = _span_location(span_of(ast, lets.items[&name]));
        let mut errors: Vec<Arc<Diagnostic>> = Vec::new();
        for error in found
            .iter()
            .filter(|error| error.severity == Severity::Error)
        {
            let error = relocated(error, &at);
            if !errors.contains(&error) {
                errors.push(error);
            }
        }
        let written = Arc::new(_Written {
            form,
            value_type: Some(value_type.clone()),
            always_null: null,
            size,
            levels: levels + 1,
            errors,
        });
        lock(&lets.written).insert(name.clone(), Some(written.clone()));
        // A read is typed as its binding is where that is known, else unknown.
        let read_type = bare_value_types
            .and_then(|types| types.get(&name))
            .cloned()
            .unwrap_or_else(unknown);
        lets.differs.store(
            lets.differs() || null || !written.errors.is_empty() || value_type != read_type,
            Ordering::Relaxed,
        );
    }
}

/// py: `semantic/expressions.py:884`
#[must_use]
pub fn _reads_let_in_argument(
    ast: &Ast,
    expressions: &[Expr],
    lets: &LetValues,
    row_schema: &RowSchema,
) -> bool {
    let mut pending: Vec<(Expr, bool)> = expressions.iter().map(|&item| (item, false)).collect();
    while let Some((node, argument)) = pending.pop() {
        let argument = argument || !ast.inlined_arguments(node).is_empty();
        if argument
            && let Expr::NameExpr(id) = node
            && lets.items.contains_key(&ast.get(id).name)
            && !has_bare_field(row_schema, &ast.get(id).name)
        {
            return true;
        }
        pending.extend(
            _captured_field_children(ast, node)
                .into_iter()
                .map(|child| (child, argument)),
        );
    }
    false
}

/// py: `semantic/expressions.py:907`
pub fn _written_argument(
    ast: &mut Ast,
    expression: Expr,
    value_type: &Arc<ValueType>,
    lets: &LetValues,
    cx: &Infer<'_>,
    value_types: &ValueTypes,
    diagnostics: &Diags,
) -> Option<(Arc<ValueType>, bool, Diags)> {
    let row_schema = cx.row_schema;
    // As `_name_value_type` reads a name that is no field: where it reads
    // no `let:` value, as in a grouped select, the name is unknown.
    let reads_let = |name: &str| {
        row_schema.is_unknown
            || cx
                .bare_value_types
                .is_some_and(|types| types.contains_key(name))
            || cx
                .suppressed_unknown_names
                .is_some_and(|names| names.contains(name))
    };
    let item = _written_form(
        ast,
        expression,
        lets,
        row_schema,
        value_types,
        None,
        Some(diagnostics),
        true,
        Some(value_type),
        &reads_let,
    );
    let Some((form, mut seeds, changed, null, size, levels)) = item else {
        lock(&lets.checked).insert(expression.raw(), None);
        return None;
    };
    if !changed {
        lock(&lets.checked).insert(
            expression.raw(),
            Some(Arc::new(_Written {
                form: expression,
                value_type: None,
                always_null: null,
                size,
                levels,
                errors: Vec::new(),
            })),
        );
        return None;
    }
    if crate::semantic::let_bindings::_exceeds(size, levels) {
        lock(&lets.checked).insert(expression.raw(), None);
        return None;
    }
    let mut found: Diags = Vec::new();
    let form_cx = Infer {
        bare_value_expressions: Some(Lets::Plain(&lets.items)),
        relation_columns: cx.relation_columns,
        ..*cx
    };
    let form_type = _infer(ast, form, &form_cx, &mut seeds, &mut found, None);
    lock(&lets.checked).insert(
        expression.raw(),
        Some(Arc::new(_Written {
            form,
            value_type: Some(form_type.clone()),
            always_null: null,
            size,
            levels,
            errors: Vec::new(),
        })),
    );
    Some((form_type, null, found))
}

/// py: `semantic/expressions.py:980`
#[must_use]
pub fn always_null(ast: &Ast, expression: Expr, names: Option<&IndexMap<String, bool>>) -> bool {
    let mut results: HashMap<NodeId, bool> = HashMap::new();
    let mut pending: Vec<(Expr, bool)> = vec![(expression, false)];
    while let Some((node, ready)) = pending.pop() {
        let children = _null_operands(ast, node);
        if !children.is_empty() && !ready {
            pending.push((node, true));
            pending.extend(children.into_iter().map(|child| (child, false)));
            continue;
        }
        let operands: Vec<bool> = children.iter().map(|child| results[&child.raw()]).collect();
        let result = match node {
            Expr::LiteralExpr(id) => matches!(ast.get(id).value, LiteralValue::None),
            Expr::NameExpr(id) => names
                .and_then(|names| names.get(&ast.get(id).name).copied())
                .unwrap_or(false),
            Expr::CallExpr(_) | Expr::ConditionalExpr(_) => {
                !operands.is_empty() && operands.iter().all(|&null| null)
            }
            _ => operands.iter().any(|&null| null),
        };
        results.insert(node.raw(), result);
    }
    results[&expression.raw()]
}

/// py: `semantic/expressions.py:1012`
#[must_use]
pub fn _null_operands(ast: &Ast, node: Expr) -> Vec<Expr> {
    match node {
        Expr::UnaryExpr(id) => vec![ast.get(id).operand],
        Expr::ComparisonExpr(id) => {
            let node = ast.get(id);
            vec![node.left, node.right]
        }
        Expr::BinaryExpr(id) if !matches!(ast.get(id).operator.as_str(), "and" | "or") => {
            let node = ast.get(id);
            vec![node.left, node.right]
        }
        Expr::CallExpr(id)
            if matches!(ast.get(id).callee, NameOrDotted::NameExpr(callee)
                if ast.get(callee).name == "coalesce") =>
        {
            ast.get(id).arguments.clone()
        }
        Expr::ConditionalExpr(id) => {
            let node = ast.get(id);
            vec![node.when_true, node.when_false]
        }
        _ => Vec::new(),
    }
}

/// py: `semantic/expressions.py:1035` (`_NULLABILITY_TEXT`)
#[must_use]
pub fn _nullability_text(nullability: EffectiveNullability) -> &'static str {
    match nullability {
        EffectiveNullability::NonNull => "",
        EffectiveNullability::Nullable => " | None",
        EffectiveNullability::Unknown => " of unknown nullability",
    }
}

/// py: `semantic/expressions.py:1044`: the type of a header parameter; `decimal` is the precision
/// and scale that a `Decimal` declares.
///
/// # Panics
/// The `ValueError` of a parameter without a validated declaration, which no checked
/// header holds.
#[must_use]
pub fn query_parameter_value_type(
    type_name: &str,
    nullability: Nullability,
    decimal: Option<(i64, i64)>,
) -> Arc<ValueType> {
    let effective = _query_parameter_nullability(nullability);
    let digits = decimal.map(|(precision, scale)| DecimalType { precision, scale });
    match effective {
        Some(effective) if QUERY_PARAMETER_TYPES.contains(&type_name) => _with_digits(
            _builtin_value_type(type_name, effective),
            Digits(digits, false),
        ),
        _ => panic!("ValueError: Query parameter lacks a validated declaration."),
    }
}

fn script_definitions(ast: &Ast, script: Id<Script>) -> Vec<Definition> {
    ast.get(script).definitions.clone()
}

/// py: `semantic/expressions.py:1053`
pub fn type_callable_bodies(
    ast: &mut Ast,
    shadows: &ShadowScope,
    script: Id<Script>,
    type_expansions: &TypeExpansions,
    type_nullability: &IndexMap<Id<TypeExpr>, EffectiveNullability>,
) -> (ValueTypes, Diags) {
    let mut value_types = ValueTypes::new();
    let mut diagnostics: Diags = Vec::new();
    for definition in script_definitions(ast, script) {
        let (body, context, row_schema) = match definition {
            Definition::ConstraintDef(id) => (
                ast.get(id).body,
                "constraint body",
                _callable_row_schema(
                    ast,
                    &ast.get(id).parameters,
                    type_expansions,
                    type_nullability,
                ),
            ),
            Definition::DeriveDef(id) => (
                ast.get(id).body,
                "derive body",
                _callable_row_schema(
                    ast,
                    &ast.get(id).parameters,
                    type_expansions,
                    type_nullability,
                ),
            ),
            _ => continue,
        };
        _append_invalid_count_context_diagnostic(ast, body, &mut diagnostics, context);
        let cx = Infer::new(shadows, &row_schema, true);
        _infer(ast, body, &cx, &mut value_types, &mut diagnostics, None);
    }
    (value_types, diagnostics)
}

/// py: `semantic/expressions.py:1092`
pub fn type_shape_predicates(
    ast: &mut Ast,
    shadows: &ShadowScope,
    script: Id<Script>,
    type_resolutions: &TypeExpansions,
    type_expansions: &TypeExpansions,
    type_nullability: &IndexMap<Id<TypeExpr>, EffectiveNullability>,
) -> (ValueTypes, Diags) {
    let mut value_types = ValueTypes::new();
    let mut diagnostics: Diags = Vec::new();
    for definition in script_definitions(ast, script) {
        let Definition::ShapeDef(shape) = definition else {
            continue;
        };
        let row_schema = _shape_row_schema(ast, shape, type_resolutions, type_nullability);
        for item in ast.get(shape).items.clone() {
            let (expression, context) = match item {
                ShapeItem::CheckDef(id) => (ast.get(id).expression, "shape check"),
                ShapeItem::IndexDef(id) => match ast.get(id).predicate {
                    Some(predicate) => (predicate, "index predicate"),
                    None => continue,
                },
                _ => continue,
            };
            let start = diagnostics.len();
            _append_invalid_count_context_diagnostic(ast, expression, &mut diagnostics, context);
            let mut cx = Infer::new(shadows, &row_schema, true);
            cx.type_expansions = Some(type_expansions);
            _infer(
                ast,
                expression,
                &cx,
                &mut value_types,
                &mut diagnostics,
                None,
            );
            let explained = _has_error(slice(&diagnostics, start, usize::MAX));
            _append_condition_diagnostic(
                ast,
                shadows,
                expression,
                context,
                &value_types,
                &mut diagnostics,
                Some(type_expansions),
                explained,
                None,
                None,
            );
        }
    }
    (value_types, diagnostics)
}

/// py: `semantic/expressions.py:1147`
pub fn _append_condition_diagnostic(
    ast: &Ast,
    shadows: &ShadowScope,
    expression: Expr,
    context: &str,
    value_types: &TypeMap,
    diagnostics: &mut Diags,
    type_expansions: Option<&TypeExpansions>,
    explained: bool,
    row_schema: Option<&RowSchema>,
    lets: Option<&NameExprs>,
) {
    let diagnostic = crate::semantic::predicate_checks::_check_bool_expression_in(
        ast,
        shadows,
        expression,
        context,
        value_types,
        type_expansions,
        explained,
        row_schema,
        lets,
    );
    if let Some(diagnostic) = diagnostic {
        diagnostics.push(diagnostic);
    }
}

/// py: `semantic/expressions.py:1179`
pub fn type_shape_field_derives(
    ast: &mut Ast,
    shadows: &ShadowScope,
    script: Id<Script>,
    type_expansions: &TypeExpansions,
    type_nullability: &IndexMap<Id<TypeExpr>, EffectiveNullability>,
) -> (ValueTypes, Diags) {
    let mut value_types = ValueTypes::new();
    let mut diagnostics: Diags = Vec::new();
    for definition in script_definitions(ast, script) {
        let Definition::ShapeDef(shape) = definition else {
            continue;
        };
        let row_schema = _shape_row_schema(ast, shape, type_expansions, type_nullability);
        for field in ast.get(shape).fields() {
            let Some(derive) = ast.get(field).derive_expression else {
                continue;
            };
            _append_invalid_count_context_diagnostic(
                ast,
                derive,
                &mut diagnostics,
                "field derive body",
            );
            let cx = Infer::new(shadows, &row_schema, true);
            _infer(ast, derive, &cx, &mut value_types, &mut diagnostics, None);
        }
    }
    (value_types, diagnostics)
}

/// py: `semantic/expressions.py:1217`
pub fn type_source_connector_arguments(
    ast: &mut Ast,
    shadows: &ShadowScope,
    script: Id<Script>,
) -> (ValueTypes, Diags) {
    let mut value_types = ValueTypes::new();
    let mut diagnostics: Diags = Vec::new();
    let empty_environment = RowSchema::default();
    for definition in script_definitions(ast, script) {
        let Definition::SourceDef(source) = definition else {
            continue;
        };
        let Expr::CallExpr(connector) = ast.get(source).connector else {
            continue;
        };
        for argument in ast.get(connector).arguments.clone() {
            _append_invalid_count_context_diagnostic(
                ast,
                argument,
                &mut diagnostics,
                "source connector argument",
            );
            let cx = Infer::new(shadows, &empty_environment, true);
            _infer(ast, argument, &cx, &mut value_types, &mut diagnostics, None);
        }
    }
    (value_types, diagnostics)
}

/// The fields `TableDef` and `QueryDef` share that typing reads.
#[derive(Clone, Debug)]
struct Relation {
    name: String,
    qualifier: String,
    where_clause: Option<Expr>,
    group_keys: Option<Vec<NameOrDotted>>,
    /// Whether each of its groups has a row: a GROUP BY without a set of no key.
    groups_of_rows: bool,
    select_items: Vec<Id<SelectItem>>,
    order_keys: Option<Vec<Expr>>,
    qualify: Option<Expr>,
    let_bindings: Option<Vec<(String, Span)>>,
    has_named_windows: bool,
}

fn relation(ast: &Ast, definition: DerivedRelation) -> Relation {
    macro_rules! view {
        ($node:expr) => {{
            let node = $node;
            let from = ast.get(node.from_clause);
            Relation {
                name: node.name.clone(),
                qualifier: from
                    .binding_name
                    .clone()
                    .filter(|name| !name.is_empty())
                    .unwrap_or_else(|| from.source_name.clone()),
                where_clause: node.where_clause.map(|clause| ast.get(clause).expression),
                group_keys: node.group_by_clause.map(|clause| {
                    ast.get(clause)
                        .items
                        .iter()
                        .map(|&item| ast.get(item).key)
                        .collect()
                }),
                select_items: node.select_items.clone(),
                groups_of_rows: node.group_by_clause.is_some()
                    && (sets_of(ast, node.group_by_clause).iter()).all(|set| !set.is_empty()),
                order_keys: node.order_by_clause.map(|clause| {
                    ast.get(clause)
                        .items
                        .iter()
                        .map(|&item| ast.get(item).expression)
                        .collect()
                }),
                qualify: node.qualify_clause.map(|clause| ast.get(clause).expression),
                let_bindings: node.let_clause.map(|clause| {
                    ast.get(clause)
                        .bindings
                        .iter()
                        .map(|&binding| {
                            let binding = ast.get(binding);
                            (binding.name.clone(), binding.span.clone())
                        })
                        .collect()
                }),
                has_named_windows: !node.named_windows.is_empty(),
            }
        }};
    }
    match definition {
        DerivedRelation::TableDef(id) => view!(ast.get(id)),
        DerivedRelation::QueryDef(id) => view!(ast.get(id)),
    }
}

fn select_item(ast: &Ast, item: Id<SelectItem>) -> (Option<String>, Expr) {
    let item = ast.get(item);
    (item.alias.clone(), item.expression)
}

fn let_binding_values(ast: &Ast, definition: DerivedRelation) -> Vec<(String, Expr)> {
    let clause = match definition {
        DerivedRelation::TableDef(id) => ast.get(id).let_clause,
        DerivedRelation::QueryDef(id) => ast.get(id).let_clause,
    };
    clause.map_or_else(Vec::new, |clause| {
        ast.get(clause)
            .bindings
            .iter()
            .map(|&binding| {
                let binding = ast.get(binding);
                (binding.name.clone(), binding.expression)
            })
            .collect()
    })
}

fn let_bindings_relation(
    definition: DerivedRelation,
) -> crate::semantic::let_bindings::DerivedRelation {
    match definition {
        DerivedRelation::TableDef(id) => {
            crate::semantic::let_bindings::DerivedRelation::TableDef(id)
        }
        DerivedRelation::QueryDef(id) => {
            crate::semantic::let_bindings::DerivedRelation::QueryDef(id)
        }
    }
}

fn group_by_relation(definition: DerivedRelation) -> crate::semantic::group_by::DerivedRelation {
    match definition {
        DerivedRelation::TableDef(id) => crate::semantic::group_by::DerivedRelation::TableDef(id),
        DerivedRelation::QueryDef(id) => crate::semantic::group_by::DerivedRelation::QueryDef(id),
    }
}

/// What `type_relation_expressions` returns.
pub type RelationExpressionTypes = (
    ValueTypes,
    Diags,
    IndexMap<Id<WindowExpr>, crate::py::WindowExpressionAnalysisOrAggregateWindowAnalysis>,
    IndexMap<DerivedRelation, Arc<crate::semantic::window_semantics::ResolvedNamedWindowNamespace>>,
);

/// The window analysis a select item or hidden QUALIFY window gets, recorded as Python does.
fn analyze_window(
    ast: &mut Ast,
    definition: DerivedRelation,
    item: Id<SelectItem>,
    ordinal: usize,
    input_schema: &Arc<RowSchema>,
    qualifier: &str,
    value_types: &mut ValueTypes,
    diagnostics: &mut Diags,
    let_value_types: Option<&NameTypes>,
    let_expressions: Option<Lets<'_>>,
    named_window_namespace: Option<
        &Arc<crate::semantic::window_semantics::ResolvedNamedWindowNamespace>,
    >,
    type_expansions: Option<&TypeExpansions>,
    allow_hidden: bool,
    single_file: bool,
) -> crate::py::WindowExpressionAnalysisOrAggregateWindowAnalysisEtc25bfe4 {
    let (_, expression) = select_item(ast, item);
    let source_id = span_of(ast, expression)
        .path
        .as_deref()
        .map_or_else(|| PyStr::from(relation(ast, definition).name), Clone::clone);
    let empty_types = NameTypes::new();
    crate::semantic::window_analysis::analyze_window_expression(
        ast,
        &definition,
        item,
        i64::try_from(ordinal).expect("an ordinal fits an i64"),
        &source_id,
        input_schema,
        qualifier,
        &mut value_types.items,
        diagnostics,
        Some(let_value_types.unwrap_or(&empty_types)),
        // `let_expressions or {}`: an empty `LetValues` is falsy.
        Some(
            let_expressions
                .filter(|lets| !lets.map().is_empty())
                .unwrap_or(Lets::Plain(&EMPTY_LETS)),
        ),
        named_window_namespace,
        type_expansions,
        false,
        allow_hidden,
        true,
        !single_file,
    )
}

/// py: `semantic/expressions.py:1249`
pub fn type_relation_expressions(
    ast: &mut Ast,
    shadows: &ShadowScope,
    script: Id<Script>,
    from_resolutions: &IndexMap<Id<pietto_ast::ast_nodes::FromClause>, RelationDefinition>,
    source_row_schemas: &IndexMap<Id<pietto_ast::ast_nodes::SourceDef>, Arc<RowSchema>>,
    relation_row_schemas: &IndexMap<DerivedRelation, Arc<RowSchema>>,
    relation_let_value_types: Option<&IndexMap<DerivedRelation, NameTypes>>,
    relation_let_expressions: Option<&IndexMap<DerivedRelation, NameExprs>>,
    type_expansions: Option<&TypeExpansions>,
    let_diagnostics: &[Arc<Diagnostic>],
    single_file: bool,
    let_part_types: Option<&TypeMap>,
    joined_inputs: Option<&IndexMap<DerivedRelation, Arc<RowSchema>>>,
    failed_relationship_calls: &[Arc<RelationshipCallFailure>],
) -> RelationExpressionTypes {
    use crate::semantic::window_semantics::WindowResultAvailabilityKind;
    let mut value_types = if failed_relationship_calls.is_empty() {
        ValueTypes::new()
    } else {
        ValueTypes::failed(failed_relationship_calls)
    };
    let mut diagnostics: Diags = Vec::new();
    let mut window_analyses = IndexMap::new();
    let mut named_window_namespaces = IndexMap::new();
    let empty_value_types = IndexMap::new();
    let relation_let_value_types = relation_let_value_types.unwrap_or(&empty_value_types);
    let computed;
    let relation_let_expressions = if let Some(expressions) = relation_let_expressions {
        expressions
    } else {
        computed = _relation_let_expressions(ast, script, relation_let_value_types);
        &computed
    };

    for item in script_definitions(ast, script) {
        let Some(definition) = DerivedRelation::of(item) else {
            continue;
        };
        let rel = relation(ast, definition);
        let input_schema = match joined_inputs.and_then(|inputs| inputs.get(&definition)) {
            Some(schema) => schema.clone(),
            None => _input_schema(
                ast,
                definition,
                from_resolutions,
                source_row_schemas,
                relation_row_schemas,
            ),
        };
        let qualifier = rel.qualifier.clone();
        let let_value_types = relation_let_value_types.get(&definition);
        let rejected_lets = rejected_let_names(ast, definition, let_value_types);
        let mut erroneous_lets = rejected_lets.clone();
        erroneous_lets.extend(_let_names_with_diagnostics(
            ast,
            definition,
            let_diagnostics,
        ));
        let let_values = relation_let_expressions
            .get(&definition)
            .map(|expressions| {
                LetValues::new(
                    Some(expressions),
                    Some(erroneous_lets.clone()),
                    None,
                    let_part_types,
                )
            });
        if let Some(values) = &let_values {
            let relation_expressions = crate::semantic::let_bindings::_relation_expressions(
                ast,
                &let_bindings_relation(definition),
            );
            if _reads_let_in_argument(ast, &relation_expressions, values, &input_schema) {
                _write_lets(
                    ast,
                    shadows,
                    values,
                    &input_schema,
                    &value_types,
                    Some(&qualifier),
                    let_value_types,
                    type_expansions,
                );
            }
        }
        let let_expressions = let_values.as_ref().map(Lets::Values);
        let let_map = lets_map(let_expressions);
        let join_windows_refused = false;
        let mut named_window_namespace_failed = false;
        let mut named_window_namespace = None;
        if rel.has_named_windows && !join_windows_refused {
            use crate::py::ResolvedNamedWindowNamespaceOrNamedWindowResolutionFailure as Resolution;
            match crate::semantic::window_semantics::resolve_named_window_namespace(
                ast,
                &definition,
            )
            .unwrap_or_else(|error| panic!("{error}"))
            {
                Resolution::NamedWindowResolutionFailure(failure) => {
                    diagnostics.extend(
                        crate::semantic::window_analysis::named_window_resolution_diagnostics(
                            ast,
                            &crate::py::NamedWindowResolutionFailureOrNamedWindowUseResolutionFailure::NamedWindowResolutionFailure(failure),
                        ),
                    );
                    named_window_namespace_failed = true;
                }
                Resolution::ResolvedNamedWindowNamespace(namespace) => {
                    named_window_namespaces.insert(definition, namespace.clone());
                    named_window_namespace = Some(namespace);
                }
            }
        }
        let items: Vec<(Option<String>, Expr)> = rel
            .select_items
            .iter()
            .map(|&item| select_item(ast, item))
            .collect();
        let selected_output_names: Vec<Option<String>> = rel
            .select_items
            .iter()
            .map(|&item| _relation_projection_output_name(ast, item))
            .collect();
        let mut selected_output_name_counts: IndexMap<String, usize> = IndexMap::new();
        for name in selected_output_names.iter().flatten() {
            *selected_output_name_counts.entry(name.clone()).or_default() += 1;
        }
        let count = |name: &str| selected_output_name_counts.get(name).copied().unwrap_or(0);
        let duplicate_window_output_names: HashSet<String> = items
            .iter()
            .filter_map(|(alias, expression)| match (alias, expression) {
                (Some(alias), Expr::WindowExpr(_)) if count(alias) != 1 => Some(alias.clone()),
                _ => None,
            })
            .collect();
        let mut window_alias_value_types: NameTypes = NameTypes::new();
        let mut key_let_value_types: Option<NameTypes> = None;
        if rel.group_keys.is_some()
            && let Some(let_types) = let_value_types.filter(|types| !types.is_empty())
        {
            // A `let` name that renames a key's field reads that key, as the
            // field does, wherever a grouped select item reads it.
            let lets = let_map.unwrap_or(&EMPTY_LETS);
            key_let_value_types = Some(
                let_types
                    .iter()
                    .filter(|(name, _)| {
                        crate::semantic::group_by::renames_group_key(
                            ast,
                            &group_by_relation(definition),
                            name,
                            &input_schema,
                            lets,
                        )
                    })
                    .map(|(name, value_type)| (name.clone(), value_type.clone()))
                    .collect(),
            );
        }
        let base = {
            let mut cx = Infer::new(shadows, &input_schema, true);
            cx.field_qualifier = Some(&qualifier);
            cx.bare_value_types = let_value_types;
            cx.bare_value_expressions = let_expressions;
            cx.suppressed_unknown_names = Some(&rejected_lets);
            cx.type_expansions = type_expansions;
            cx
        };
        if let Some(where_) = rel.where_clause {
            let start = diagnostics.len();
            _append_invalid_count_context_diagnostic(ast, where_, &mut diagnostics, "where clause");
            let where_type = _infer(ast, where_, &base, &mut value_types, &mut diagnostics, None);
            let explained = where_type.kind == ValueTypeKind::Known
                || unknown_explained(
                    ast,
                    where_,
                    slice(&diagnostics, start, usize::MAX),
                    &input_schema,
                    let_expressions,
                );
            _append_condition_diagnostic(
                ast,
                shadows,
                where_,
                "where clause",
                &value_types,
                &mut diagnostics,
                type_expansions,
                explained,
                Some(&input_schema),
                let_map,
            );
        }
        let any_aggregate = items
            .iter()
            .any(|(_, expression)| contains_semantic_aggregate(ast, *expression));
        for (selected_output_ordinal, (&item, (alias, expression))) in
            rel.select_items.iter().zip(&items).enumerate()
        {
            let expression = *expression;
            if let Expr::WindowExpr(window) = expression {
                if join_windows_refused || named_window_namespace_failed {
                    continue;
                }
                let window_diagnostic_count = diagnostics.len();
                let analysis = analyze_window(
                    ast,
                    definition,
                    item,
                    selected_output_ordinal,
                    &input_schema,
                    &qualifier,
                    &mut value_types,
                    &mut diagnostics,
                    let_value_types,
                    let_expressions,
                    named_window_namespace.as_ref(),
                    type_expansions,
                    false,
                    single_file,
                );
                // A window read of a let name PIE-S2329 refused reports nothing
                // more. Dropping its unknown-field report afterwards keeps the
                // analysis stopping there without a fallback in its place.
                let refused_reads: HashSet<PyStr> = rejected_lets
                    .iter()
                    .map(|name| PyStr::from(format!("Unknown field: {name}")))
                    .collect();
                let tail = diagnostics.split_off(window_diagnostic_count.min(diagnostics.len()));
                diagnostics.extend(tail.into_iter().filter(|diagnostic| {
                    diagnostic.code != "PIE-S2102"
                        || !refused_reads.contains(
                            &without_near_name_hint(diagnostic)
                                .unwrap_or_else(|| diagnostic.message.clone()),
                        )
                }));
                if let Some((analysis, specification, result)) = window_result(analysis) {
                    window_analyses.insert(window, analysis);
                    diagnostics.extend(_window_literal_range_diagnostics(
                        ast,
                        window,
                        &specification,
                        Some(&input_schema),
                        let_map.unwrap_or(&EMPTY_LETS),
                        &erroneous_lets,
                    ));
                    if result.kind == WindowResultAvailabilityKind::Concrete
                        && let Some(value_type) = &result.value_type
                    {
                        value_types.insert(expression, value_type.clone());
                        if let Some(alias) = alias
                            && count(alias) == 1
                        {
                            window_alias_value_types.insert(alias.clone(), value_type.clone());
                        }
                    }
                }
                continue;
            }
            // The query of the groups of several sets selects each flag whole, over its keys.
            if single_file
                && let Some(flag) = flag_type(ast, expression)
                && let Expr::CallExpr(call) = expression
            {
                checks_inlined_arguments(
                    ast,
                    expression,
                    &mut diagnostics,
                    &mut value_types,
                    type_expansions,
                    |ast, diagnostics, types| {
                        _call_argument_types(ast, call, &base, types, diagnostics);
                        flag
                    },
                );
                continue;
            }
            // Type aggregate leaves in their row scope before the scalar result.
            if alias.is_some() && !is_semantic_aggregate_call(ast, expression) {
                for leaf in aggregate_composition_leaves(ast, expression).unwrap_or_default() {
                    if !is_semantic_aggregate_call(ast, leaf) {
                        continue;
                    }
                    let cx = Infer {
                        allow_aggregate_projection: true,
                        ..base
                    };
                    let typed = _infer(ast, leaf, &cx, &mut value_types, &mut diagnostics, None);
                    if semantic_aggregate_call_name(ast, leaf)
                        .is_some_and(|name| ORDERED_VALUE_AGGREGATE_NAMES.contains(&name.as_str()))
                    {
                        let typed = ordered_value_result(&typed, rel.groups_of_rows);
                        typed_places::keep_typed(ast, leaf, None, &typed);
                        value_types.insert(leaf, typed);
                    }
                }
            }
            let select_let_value_types = if (rel.group_keys.is_none()
                && !contains_semantic_aggregate(ast, expression))
                || alias.is_some()
                || matches!((expression, &rel.group_keys), (Expr::NameExpr(name), Some(keys))
                    if keys.iter().any(|key| matches!(key, NameOrDotted::NameExpr(key)
                        if ast.get(*key).name == ast.get(name).name)))
            {
                let_value_types
            } else {
                key_let_value_types.as_ref()
            };
            let cx = Infer {
                // Bare projection diagnostics are owned by schema propagation.
                report_unknown_name: !matches!(expression, Expr::NameExpr(_)),
                allow_aggregate_projection: _is_direct_aggregate_projection(ast, item),
                bare_value_types: select_let_value_types,
                ..base
            };
            _infer(
                ast,
                expression,
                &cx,
                &mut value_types,
                &mut diagnostics,
                None,
            );
            if semantic_aggregate_call_name(ast, expression)
                .is_some_and(|name| ORDERED_VALUE_AGGREGATE_NAMES.contains(&name.as_str()))
                && let Some(typed) = value_types.get(&expression).cloned()
                && typed.kind == ValueTypeKind::Known
            {
                let typed = ordered_value_result(&typed, rel.groups_of_rows);
                typed_places::keep_typed(ast, expression, None, &typed);
                value_types.insert(expression, typed);
            }
        }
        if let Some(qualify) = rel.qualify {
            for (hidden_ordinal, window) in (items.len()..).zip(_window_expressions(ast, qualify)) {
                if join_windows_refused || named_window_namespace_failed {
                    continue;
                }
                let span = ast.get(window).span.clone();
                let item = ast.push(SelectItem {
                    span,
                    alias: None,
                    expression: Expr::WindowExpr(window),
                });
                let analysis = analyze_window(
                    ast,
                    definition,
                    item,
                    hidden_ordinal,
                    &input_schema,
                    &qualifier,
                    &mut value_types,
                    &mut diagnostics,
                    let_value_types,
                    let_expressions,
                    named_window_namespace.as_ref(),
                    type_expansions,
                    true,
                    single_file,
                );
                if let Some((analysis, specification, result)) = window_result(analysis) {
                    window_analyses.insert(window, analysis);
                    diagnostics.extend(_window_literal_range_diagnostics(
                        ast,
                        window,
                        &specification,
                        Some(&input_schema),
                        let_map.unwrap_or(&EMPTY_LETS),
                        &erroneous_lets,
                    ));
                    if result.kind == WindowResultAvailabilityKind::Concrete
                        && let Some(value_type) = &result.value_type
                    {
                        value_types.insert(Expr::WindowExpr(window), value_type.clone());
                    }
                } else {
                    value_types.insert(Expr::WindowExpr(window), unknown());
                }
            }
            let output_types: NameTypes = selected_output_names
                .iter()
                .zip(&items)
                .filter_map(|(name, (_, expression))| {
                    let name = name.as_ref()?;
                    (count(name) == 1).then(|| {
                        (
                            name.clone(),
                            value_types.get(expression).cloned().unwrap_or_else(unknown),
                        )
                    })
                })
                .collect();
            append_qualify_diagnostics(
                ast,
                shadows,
                qualify,
                definition,
                &input_schema,
                &mut value_types,
                &mut diagnostics,
                let_value_types,
                let_expressions,
                &rejected_lets,
                &output_types,
                single_file,
                type_expansions,
            );
        }
        if let Some(order_keys) = &rel.order_keys
            && rel.group_keys.is_none()
        {
            // A key that names a SELECT output alone reads that output, which
            // emission restates as it inlines a `let:` value; a name two
            // outputs share is a duplicate output already.
            let outputs: NameExprs = selected_output_names
                .iter()
                .zip(&items)
                .filter_map(|(name, (_, expression))| {
                    let name = name.as_ref()?;
                    (!matches!(expression, Expr::WindowExpr(_)) && count(name) == 1)
                        .then(|| (name.clone(), *expression))
                })
                .collect();
            let let_names: BTreeSet<String> = let_value_types
                .into_iter()
                .flat_map(|types| types.keys().cloned())
                .chain(rejected_lets.iter().cloned())
                .collect();
            for &key in order_keys {
                let mut resolve = |ast: &mut Ast,
                                   diagnostics: &mut Diags|
                 -> (NameExprs, BTreeSet<String>) {
                    let mut order_bare_value_types: Option<NameTypes> = let_value_types.cloned();
                    let key_name = match key {
                        Expr::NameExpr(id) => Some(ast.get(id).name.clone()),
                        _ => None,
                    };
                    if let Some(name) = &key_name {
                        if window_alias_value_types.contains_key(name) {
                            let mut types = window_alias_value_types.clone();
                            types.extend(
                                let_value_types
                                    .into_iter()
                                    .flatten()
                                    .map(|(key, value)| (key.clone(), value.clone())),
                            );
                            order_bare_value_types = Some(types);
                        } else if duplicate_window_output_names.contains(name) {
                            let mut types = NameTypes::from([(name.clone(), unknown())]);
                            types.extend(
                                let_value_types
                                    .into_iter()
                                    .flatten()
                                    .map(|(key, value)| (key.clone(), value.clone())),
                            );
                            order_bare_value_types = Some(types);
                        }
                    }
                    let ambiguity = match key {
                        Expr::NameExpr(id) => order_output_ambiguity(
                            ast,
                            id,
                            definition,
                            &input_schema,
                            let_map,
                            &let_names,
                        ),
                        _ => None,
                    };
                    let mut order_lets: NameExprs = let_map.cloned().unwrap_or_default();
                    if let Some(ambiguity) = ambiguity {
                        diagnostics.push(ambiguity);
                    } else if let Some(name) = &key_name
                        && selected_output_name_counts.contains_key(name)
                        && !_names_window_output(ast, definition, name)
                        && !rejected_lets.contains(name)
                        && !order_bare_value_types
                            .as_ref()
                            .is_some_and(|types| types.contains_key(name))
                        && !input_schema.is_unknown
                        && !has_bare_field(&input_schema, name)
                    {
                        let output = outputs.get(name).copied();
                        let mut types: NameTypes = let_value_types.cloned().unwrap_or_default();
                        types.insert(
                            name.clone(),
                            output.map_or_else(unknown, |output| {
                                value_types.get(&output).cloned().unwrap_or_else(unknown)
                            }),
                        );
                        order_bare_value_types = Some(types);
                        if let Some(output) = output {
                            order_lets.insert(name.clone(), output);
                        }
                    }
                    let cx = Infer {
                        bare_value_types: order_bare_value_types.as_ref(),
                        ..base
                    };
                    _infer(ast, key, &cx, &mut value_types, diagnostics, None);
                    (order_lets, rejected_lets.clone())
                };
                append_order_key_diagnostics(
                    ast,
                    key,
                    &mut diagnostics,
                    &mut resolve,
                    &input_schema,
                    any_aggregate,
                    single_file,
                );
            }
        }
    }
    (
        value_types,
        diagnostics,
        window_analyses,
        named_window_namespaces,
    )
}

/// The analysis (narrow and wide unions) and its result, for a window analysis that
/// is a `WindowExpressionAnalysis` or an `AggregateWindowAnalysis`.
fn window_result(
    analysis: crate::py::WindowExpressionAnalysisOrAggregateWindowAnalysisEtc25bfe4,
) -> Option<(
    crate::py::WindowExpressionAnalysisOrAggregateWindowAnalysis,
    crate::py::WindowExpressionAnalysisOrAggregateWindowAnalysisEtcddcd29,
    Arc<crate::semantic::window_semantics::WindowResultAvailability>,
)> {
    use crate::py::WindowExpressionAnalysisOrAggregateWindowAnalysis as Analysis;
    use crate::py::WindowExpressionAnalysisOrAggregateWindowAnalysisEtc25bfe4 as Any;
    use crate::py::WindowExpressionAnalysisOrAggregateWindowAnalysisEtcddcd29 as Wide;
    match analysis {
        Any::WindowExpressionAnalysis(analysis) => Some((
            Analysis::WindowExpressionAnalysis(analysis.clone()),
            Wide::WindowExpressionAnalysis(analysis.clone()),
            analysis.semantic_fact.result.clone(),
        )),
        Any::AggregateWindowAnalysis(analysis) => Some((
            Analysis::AggregateWindowAnalysis(analysis.clone()),
            Wide::AggregateWindowAnalysis(analysis.clone()),
            analysis.semantic_fact.result.clone(),
        )),
        Any::WindowExpressionUnsupported(_) => None,
    }
}

/// py: `semantic/expressions.py:1754`
#[must_use]
pub fn _window_expressions(ast: &Ast, expression: Expr) -> Vec<Id<WindowExpr>> {
    if let Expr::WindowExpr(window) = expression {
        return vec![window];
    }
    _captured_field_children(ast, expression)
        .into_iter()
        .flat_map(|child| _window_expressions(ast, child))
        .collect()
}

/// py: `semantic/expressions.py:1764`
pub fn append_qualify_diagnostics(
    ast: &mut Ast,
    shadows: &ShadowScope,
    qualify: Expr,
    definition: DerivedRelation,
    input_schema: &RowSchema,
    value_types: &mut ValueTypes,
    diagnostics: &mut Diags,
    let_value_types: Option<&NameTypes>,
    let_expressions: Option<Lets<'_>>,
    rejected_lets: &BTreeSet<String>,
    output_types: &NameTypes,
    single_file: bool,
    type_expansions: Option<&TypeExpansions>,
) {
    let rel = relation(ast, definition);
    let let_map = lets_map(let_expressions);
    let mut qualify_input: Option<RowSchema> = None;
    let mut qualify_lets: NameTypes = let_value_types.cloned().unwrap_or_default();
    let mut grouped_input = None;
    if single_file
        && (rel.group_keys.is_some()
            || rel
                .select_items
                .iter()
                .any(|&item| contains_semantic_aggregate(ast, select_item(ast, item).1)))
    {
        grouped_input = Some(_grouped_qualify_input(
            ast,
            definition,
            input_schema,
            &qualify_lets,
            let_map.unwrap_or(&EMPTY_LETS),
        ));
    }
    let let_names: BTreeSet<String> = let_value_types
        .into_iter()
        .flat_map(|types| types.keys().cloned())
        .chain(rejected_lets.iter().cloned())
        .collect();
    for name in _bare_names(ast, qualify) {
        let ambiguity = qualify_output_ambiguity(
            ast,
            name,
            definition,
            input_schema,
            let_map,
            &let_names,
            grouped_input.as_ref().map(|(schema, _)| schema),
        );
        if let Some(ambiguity) = ambiguity {
            diagnostics.push(ambiguity);
        }
    }
    let start = diagnostics.len();
    if single_file {
        // An aggregate is read through the selected output computing it.
        _append_invalid_count_context_diagnostic(ast, qualify, diagnostics, "qualify clause");
        if diagnostics.len() == start
            && let Some((schema, lets)) = grouped_input
        {
            qualify_input = Some(schema);
            qualify_lets = lets;
        }
    }
    let mut bare: NameTypes = qualify_lets;
    bare.extend(
        output_types
            .iter()
            .map(|(key, value)| (key.clone(), value.clone())),
    );
    let row = qualify_input.as_ref().unwrap_or(input_schema);
    let mut cx = Infer::new(shadows, row, true);
    cx.field_qualifier = Some(&rel.qualifier);
    cx.bare_value_types = Some(&bare);
    cx.bare_value_expressions = let_expressions;
    cx.suppressed_unknown_names = Some(rejected_lets);
    cx.type_expansions = type_expansions;
    let qualify_type = _infer(ast, qualify, &cx, value_types, diagnostics, None);
    let explained = qualify_type.kind == ValueTypeKind::Known
        || unknown_explained(
            ast,
            qualify,
            slice(diagnostics, start, usize::MAX),
            input_schema,
            let_expressions,
        );
    _append_condition_diagnostic(
        ast,
        shadows,
        qualify,
        "qualify clause",
        value_types,
        diagnostics,
        type_expansions,
        explained,
        Some(input_schema),
        let_map,
    );
}

/// py: `semantic/expressions.py:1852`
#[must_use]
pub fn _grouped_qualify_input(
    ast: &Ast,
    definition: DerivedRelation,
    input_schema: &RowSchema,
    let_value_types: &NameTypes,
    let_expressions: &NameExprs,
) -> (RowSchema, NameTypes) {
    let rel = relation(ast, definition);
    let row = if input_schema.is_unknown {
        (*crate::semantic::group_by::open_input_schema(ast, &group_by_relation(definition))).clone()
    } else {
        input_schema.clone()
    };
    let (keys, key_names): (Option<BTreeSet<String>>, HashSet<String>) = match &rel.group_keys {
        None => (Some(BTreeSet::new()), HashSet::new()),
        Some(group_keys) => {
            let value_types: TypeMap = let_expressions
                .iter()
                .filter_map(|(name, value)| {
                    let_value_types
                        .get(name)
                        .map(|value_type| (*value, value_type.clone()))
                })
                .collect();
            let keys = crate::semantic::group_by::group_key_fields(
                ast,
                &group_by_relation(definition),
                &Arc::new(row.clone()),
                Some(let_expressions),
                Some(&value_types),
            );
            let key_names = group_keys
                .iter()
                .filter_map(|key| match key {
                    NameOrDotted::NameExpr(id) => Some(ast.get(*id).name.clone()),
                    NameOrDotted::DottedNameExpr(_) => None,
                })
                .collect();
            (keys, key_names)
        }
    };
    let Some(keys) = keys else {
        return (input_schema.clone(), let_value_types.clone());
    };
    let qualifier = rel.qualifier;
    // Each `let:` value is walked once: a let reads another field when its
    // value does directly or through a let it names that does.
    let mut reading: HashSet<String> = HashSet::new();
    let mut readers: IndexMap<String, Vec<String>> = IndexMap::new();
    for (name, &value) in let_expressions {
        if key_names.contains(name) {
            continue;
        }
        let mut pending = vec![value];
        while let Some(expression) = pending.pop() {
            match expression {
                Expr::NameExpr(id) => {
                    let read = &ast.get(id).name;
                    if let Some(field) = bare_field(&row, read) {
                        if !keys.contains(&field.name) {
                            reading.insert(name.clone());
                        }
                    } else if let_expressions.contains_key(read) && !key_names.contains(read) {
                        readers.entry(read.clone()).or_default().push(name.clone());
                    }
                }
                Expr::DottedNameExpr(id) => {
                    let field = qualified_field(&row, &ast.get(id).parts, &qualifier);
                    if field.is_some_and(|field| !keys.contains(&field.name)) {
                        reading.insert(name.clone());
                    }
                }
                Expr::AnyExpr(id) => {
                    // Its own row's fields are qualified with its binder.
                    pending.push(ast.get(id).predicate);
                }
                _ => pending.extend(_captured_field_children(ast, expression)),
            }
        }
    }
    let mut spread: Vec<String> = reading.iter().cloned().collect();
    while let Some(read) = spread.pop() {
        for reader in readers.get(&read).cloned().unwrap_or_default() {
            if reading.insert(reader.clone()) {
                spread.push(reader);
            }
        }
    }
    let schema = RowSchema {
        fields: row
            .fields
            .iter()
            .filter(|(name, _)| keys.contains(*name))
            .map(|(name, field)| (name.clone(), field.clone()))
            .collect(),
        is_unknown: false,
        joined: row.joined,
    };
    let lets = let_value_types
        .iter()
        .filter(|(name, _)| !reading.contains(*name))
        .map(|(name, value_type)| (name.clone(), value_type.clone()))
        .collect();
    (schema, lets)
}

/// py: `semantic/expressions.py:1945`
#[must_use]
pub fn _bare_names(ast: &Ast, expression: Expr) -> Vec<Id<NameExpr>> {
    match expression {
        Expr::NameExpr(id) => vec![id],
        Expr::WindowExpr(_) => Vec::new(),
        _ => _captured_field_children(ast, expression)
            .into_iter()
            .flat_map(|child| _bare_names(ast, child))
            .collect(),
    }
}

/// py: `semantic/expressions.py:1957`
pub const _SIGNED64_MAX: i128 = (1_i128 << 63) - 1;
/// py: `semantic/expressions.py:1959`
pub const _WINDOW_COUNT_POSITIONS: &[(&str, usize)] =
    &[("ntile", 0), ("lag", 1), ("lead", 1), ("nth_value", 1)];

/// A Python `int` literal as an `i128`, or None past that range (its sign in the second).
fn int_value(value: &pyvalue::PyInt) -> (Option<i128>, bool) {
    let text = value.decimal_unlimited();
    (text.parse::<i128>().ok(), text.starts_with('-'))
}

fn literal_int(ast: &Ast, expression: Expr) -> Option<(Option<i128>, bool)> {
    match expression {
        Expr::LiteralExpr(id) => match &ast.get(id).value {
            LiteralValue::Int(value) => Some(int_value(value)),
            _ => None,
        },
        _ => None,
    }
}

/// py: `semantic/expressions.py:1962`, with `counts` always set: a project refuses a count
/// literal beyond signed 64 bits as a single file does.
#[must_use]
pub fn _window_literal_range_diagnostics(
    ast: &Ast,
    expression: Id<WindowExpr>,
    analysis: &crate::py::WindowExpressionAnalysisOrAggregateWindowAnalysisEtcddcd29,
    input_schema: Option<&RowSchema>,
    let_expressions: &NameExprs,
    erroneous_lets: &BTreeSet<String>,
) -> Diags {
    let empty = RowSchema::default();
    let input_schema = input_schema.unwrap_or(&empty);
    let window = ast.get(expression);
    let name = &window.identity.name;
    let mut messages: Vec<String> = Vec::new();
    use crate::py::WindowExpressionAnalysisOrAggregateWindowAnalysisEtcddcd29 as Analysis;
    let specification = match analysis {
        Analysis::WindowExpressionAnalysis(analysis) => &analysis.validated_specification,
        Analysis::AggregateWindowAnalysis(analysis) => &analysis.validated_specification,
        Analysis::WindowComputationAnalysis(analysis) => &analysis.validated_specification,
        Analysis::AggregateWindowComputation(analysis) => &analysis.validated_specification,
    };
    let frame = &specification.resolved.frame;
    let offsets: Vec<(Expr, Expr)> = [frame.start, frame.end]
        .into_iter()
        .flatten()
        .filter_map(|bound| ast.get(bound).offset)
        .map(|offset| {
            (
                offset,
                let_value(ast, offset, input_schema, Some(let_expressions)),
            )
        })
        .collect();
    if let Some(unit) = frame.unit
        && offsets.iter().any(|&(offset, value)| {
            !literal_int(ast, value).is_some_and(|(value, _)| {
                value.is_some_and(|value| (0..=_SIGNED64_MAX).contains(&value))
            }) && !_is_count_parameter(ast, value)
                && !_reads_erroneous_let(ast, offset, input_schema, let_expressions, erroneous_lets)
        })
    {
        messages.push(format!(
            "Invalid window frame for function {name}: {} offsets must be nonnegative integer \
             literals up to {_SIGNED64_MAX}",
            unit.value().to_ascii_uppercase()
        ));
    }
    let position = _WINDOW_COUNT_POSITIONS
        .iter()
        .find(|(function, _)| function == name)
        .map(|&(_, position)| position);
    let call = ast.get(window.call);
    if let Some(position) = position
        && let Some(&count) = call.arguments.get(position)
        && literal_int(ast, count).is_some_and(|(value, negative)| match value {
            Some(value) => value > _SIGNED64_MAX,
            None => !negative,
        })
    {
        messages.push(format!(
            "Invalid arguments for function {name}: integer literal must not exceed {_SIGNED64_MAX}"
        ));
    }
    let at = _span_location(&call.span);
    messages
        .into_iter()
        .map(|message| {
            Arc::new(Diagnostic::new(
                "PIE-S2104",
                Severity::Error,
                message,
                at.clone(),
                None,
            ))
        })
        .collect()
}

/// py: `semantic/expressions.py:2044`
#[must_use]
pub fn _reads_erroneous_let(
    ast: &Ast,
    expression: Expr,
    input_schema: &RowSchema,
    let_expressions: &NameExprs,
    erroneous_lets: &BTreeSet<String>,
) -> bool {
    let mut pending = vec![expression];
    let mut expanded: HashSet<String> = HashSet::new();
    while let Some(node) = pending.pop() {
        if let Expr::NameExpr(id) = node {
            let name = &ast.get(id).name;
            if !has_bare_field(input_schema, name) {
                if erroneous_lets.contains(name) {
                    return true;
                }
                if let Some(value) = let_expressions.get(name)
                    && expanded.insert(name.clone())
                {
                    pending.push(*value);
                }
                continue;
            }
        }
        pending.extend(_captured_field_children(ast, node));
    }
    false
}

/// py: `semantic/expressions.py:2067`
#[must_use]
pub fn _let_names_with_diagnostics(
    ast: &Ast,
    definition: DerivedRelation,
    diagnostics: &[Arc<Diagnostic>],
) -> BTreeSet<String> {
    let Some(bindings) = relation(ast, definition).let_bindings else {
        return BTreeSet::new();
    };
    let starts: Vec<(u32, u32)> = bindings
        .iter()
        .map(|(_, span)| (span.line, span.column))
        .collect();
    let mut names = BTreeSet::new();
    for diagnostic in diagnostics {
        let location = &diagnostic.location;
        let at = (location.line, location.column);
        let index =
            starts.partition_point(|&(line, column)| (i64::from(line), i64::from(column)) <= at);
        let Some(index) = index.checked_sub(1) else {
            continue;
        };
        let (name, span) = &bindings[index];
        if location.path.as_ref() == span.path.as_deref()
            && at < (i64::from(span.end_line), i64::from(span.end_column))
        {
            names.insert(name.clone());
        }
    }
    names
}

mod nulls;
pub use nulls::{
    _contextual_fixed_null_literal_types, _contextual_null_literal_type,
    _contextual_null_literal_types, _is_null_literal, _let_chain, _null_reads, _reads_null_literal,
    _reads_only_null, NullType, let_value,
};

/// py: `semantic/expressions.py:2128` — `resolve` appends the key's own errors and returns
/// the `let:` values it reads and the names that read nothing.
pub fn append_order_key_diagnostics(
    ast: &mut Ast,
    key: Expr,
    diagnostics: &mut Diags,
    resolve: &mut dyn FnMut(&mut Ast, &mut Diags) -> (NameExprs, BTreeSet<String>),
    input_schema: &RowSchema,
    aggregated: bool,
    bare_constants: bool,
) {
    let start = diagnostics.len();
    _append_invalid_count_context_diagnostic(ast, key, diagnostics, "order by");
    let (lets, rejected) = resolve(ast, diagnostics);
    if diagnostics.len() > start {
        return;
    }
    let problem = _order_key_problem(
        ast,
        key,
        input_schema,
        &lets,
        aggregated,
        bare_constants,
        &rejected,
    );
    if let Some(problem) = problem {
        diagnostics.push(_order_key_diagnostic(ast, key, problem));
    }
}

/// py: `semantic/expressions.py:2163`
#[must_use]
pub fn _order_key_problem(
    ast: &Ast,
    expression: Expr,
    input_schema: &RowSchema,
    let_expressions: &NameExprs,
    aggregated: bool,
    bare_constants: bool,
    rejected_lets: &BTreeSet<String>,
) -> Option<&'static str> {
    if bare_constants && _is_bare_constant(ast, expression, input_schema, Some(let_expressions)) {
        return Some(
            "Constant ORDER BY key: a target reads a bare constant key as a column position or rejects it",
        );
    }
    if aggregated
        && _reads_input_field_outside_aggregate(
            ast,
            expression,
            input_schema,
            let_expressions,
            rejected_lets,
        )
    {
        return Some(
            "ORDER BY key reads an input field outside an aggregate in a query with aggregates and \
             no GROUP BY, which SQL targets reject",
        );
    }
    None
}

/// py: `semantic/expressions.py:2198`
#[must_use]
pub fn _is_bare_constant(
    ast: &Ast,
    expression: Expr,
    input_schema: &RowSchema,
    let_expressions: Option<&NameExprs>,
) -> bool {
    let mut value = let_value(ast, expression, input_schema, let_expressions);
    // A binding that reads itself, `let x = -x`, is reported there.
    let mut seen: HashSet<Expr> = HashSet::new();
    while let Expr::UnaryExpr(id) = value
        && matches!(ast.get(id).operator.as_str(), "+" | "-")
        && seen.insert(value)
    {
        value = let_value(ast, ast.get(id).operand, input_schema, let_expressions);
    }
    matches!(value, Expr::LiteralExpr(_))
}

/// py: `semantic/expressions.py:2211`
#[must_use]
pub fn _reads_input_field_outside_aggregate(
    ast: &Ast,
    expression: Expr,
    input_schema: &RowSchema,
    let_expressions: &NameExprs,
    rejected_lets: &BTreeSet<String>,
) -> bool {
    let mut pending = vec![expression];
    let mut expanded: HashSet<String> = HashSet::new();
    while let Some(node) = pending.pop() {
        match node {
            Expr::NameExpr(id) => {
                let name = &ast.get(id).name;
                if has_bare_field(input_schema, name) {
                    return true;
                }
                if let Some(value) = let_expressions.get(name) {
                    if expanded.insert(name.clone()) {
                        pending.push(*value);
                    }
                } else if input_schema.is_unknown && !rejected_lets.contains(name) {
                    return true;
                }
            }
            Expr::DottedNameExpr(_) => return true,
            Expr::WindowExpr(_) => {}
            Expr::CallExpr(_) if is_semantic_aggregate_call(ast, node) => {}
            _ => pending.extend(_captured_field_children(ast, node)),
        }
    }
    false
}

/// py: `semantic/expressions.py:2241`
#[must_use]
pub fn _order_key_diagnostic(ast: &Ast, expression: Expr, message: &str) -> Arc<Diagnostic> {
    Arc::new(Diagnostic::new(
        "PIE-S2380",
        Severity::Error,
        message,
        _span_location(span_of(ast, expression)),
        None,
    ))
}

/// py: `semantic/expressions.py:2257`
#[must_use]
pub fn rejected_let_names<V>(
    ast: &Ast,
    definition: DerivedRelation,
    admitted: Option<&IndexMap<String, V>>,
) -> BTreeSet<String> {
    let (Some(bindings), Some(admitted)) = (relation(ast, definition).let_bindings, admitted)
    else {
        return BTreeSet::new();
    };
    bindings
        .into_iter()
        .map(|(name, _)| name)
        .filter(|name| !admitted.contains_key(name))
        .collect()
}

/// CPython's recursion limit: a frame past it raises RecursionError.
const PYTHON_RECURSION_LIMIT: usize = 1000;

thread_local! {
    /// Python's frame depth at the innermost frame the project completion models (lane
    /// capbound2): the caller of `infer_row_expression` when it types a row expression.
    static PYTHON_FRAMES: Cell<usize> = const { Cell::new(0) };
    /// Whether a typing under [`PYTHON_FRAMES`] needed a frame past the recursion limit.
    static PYTHON_RECURSION: Cell<bool> = const { Cell::new(false) };
}

/// `frames` more Python frames until it drops: placed in a Rust function whose Python twin
/// holds that many frames (itself, a closure it calls) on the way to `infer_row_expression`.
/// The outermost one gives the caller's depth ([`run_python_frames`]).
#[must_use]
pub struct PythonFrames(usize);

impl PythonFrames {
    pub fn enter(frames: usize) -> Self {
        let outer = PYTHON_FRAMES.get();
        PYTHON_FRAMES.set(outer + frames);
        Self(outer)
    }
}

impl Drop for PythonFrames {
    fn drop(&mut self) {
        PYTHON_FRAMES.set(self.0);
    }
}

/// Runs `body` [`PythonFrames`] `frames` deep: `None` when a row typing in it would have raised
/// Python's RecursionError (the walk itself runs to the end; the caller raises). Python stops at
/// that frame, so a panic `body` raises after it (a later TypeError or ValueError) is `None` too.
pub fn run_python_frames<T>(frames: usize, body: impl FnOnce() -> T) -> Option<T> {
    PYTHON_RECURSION.set(false);
    let ran = {
        let _frames = PythonFrames::enter(frames);
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(body))
    };
    if PYTHON_RECURSION.replace(false) {
        return None;
    }
    Some(ran.unwrap_or_else(|payload| std::panic::resume_unwind(payload)))
}

#[cfg(test)]
mod python_frames_tests {
    use super::*;

    #[test]
    fn a_panic_after_a_recursion_is_the_recursion() {
        assert_eq!(run_python_frames(3, || PYTHON_FRAMES.get()), Some(3));
        assert_eq!(PYTHON_FRAMES.get(), 0);
        let later = || -> u8 {
            PYTHON_RECURSION.set(true);
            panic!("ValueError: later")
        };
        assert_eq!(run_python_frames(1, later), None);
        assert!(!PYTHON_RECURSION.get());
        assert_eq!(run_python_frames(1, || PYTHON_RECURSION.set(true)), None);
        let resumed =
            std::panic::catch_unwind(|| run_python_frames::<u8>(1, || panic!("ValueError: x")));
        assert_eq!(
            resumed.unwrap_err().downcast_ref::<&str>(),
            Some(&"ValueError: x")
        );
        assert_eq!(PYTHON_FRAMES.get(), 0);
    }
}

/// The deepest Python frame `_infer` of `expression` reaches when it runs at frame `depth`,
/// counting only the frames every such walk holds (a lower bound, so never a refusal Python
/// does not make): a binary node types its operands through `_binary_value_type` (2 frames a
/// level), a comparison other than LIKE types them itself and then reads them through
/// `_reads_null_literal`, its two generator expressions and `_let_chain` (4 frames); a node
/// already typed returns at once. Measured on CPython 3.13.13 (`tools/capbound2`). A node that a chain
/// of `let`s shares is read again only at a greater depth.
fn _infer_frames(ast: &Ast, expression: Expr, types: &ValueTypes, depth: usize) -> usize {
    let mut deepest = depth;
    let mut read: HashMap<Expr, usize> = HashMap::new();
    let mut pending = vec![(expression, depth)];
    while let Some((node, depth)) = pending.pop() {
        deepest = deepest.max(depth);
        if types.contains_key(&node) || read.get(&node).is_some_and(|known| *known >= depth) {
            continue;
        }
        read.insert(node, depth);
        let (left, right, depth) = match node {
            Expr::BinaryExpr(id) => (ast.get(id).left, ast.get(id).right, depth + 2),
            Expr::ComparisonExpr(id) => {
                if !matches!(ast.get(id).operator.as_str(), "like" | "not like") {
                    deepest = deepest.max(depth + 4);
                }
                (ast.get(id).left, ast.get(id).right, depth + 1)
            }
            _ => continue,
        };
        pending.extend([(left, depth), (right, depth)]);
    }
    deepest
}

/// py: `semantic/expressions.py:2276` in the skeleton's shape, which lane sem2's window
/// analysis calls: plain `let:` values, a plain `value_types` dict.
///
/// shortcut: types a copy of the arena (the kernel may build nodes) under the open
/// `_builtin_shadows` scope; move the callers to [`infer_row_expression_in`] once they hold a
/// `&mut Ast`.
pub fn infer_row_expression(
    ast: &Ast,
    expression: Expr,
    row_schema: &RowSchema,
    value_types: &mut TypeMap,
    diagnostics: &mut Diags,
    report_unknown_name: bool,
    field_qualifier: Option<&str>,
    bare_value_types: Option<&NameTypes>,
    bare_value_expressions: Option<&NameExprs>,
    suppressed_unknown_names: Option<&BTreeSet<String>>,
    type_expansions: Option<&TypeExpansions>,
    relation_columns: Option<&TypeMap>,
    captured_value_types: Option<
        &IndexMap<Id<CapturedFieldExpr>, crate::py::ValueTypeOrDiagnostic>,
    >,
    failed_relationship_calls: &[Arc<RelationshipCallFailure>],
) -> Arc<ValueType> {
    #[cfg(feature = "forge-counters")]
    crate::forge_counters::hit("semantic.expressions.infer_row_expression");
    infer_row_expression_lets(
        &mut ast.clone(),
        expression,
        row_schema,
        value_types,
        diagnostics,
        report_unknown_name,
        field_qualifier,
        bare_value_types,
        bare_value_expressions.map(Lets::Plain),
        suppressed_unknown_names,
        type_expansions,
        relation_columns,
        captured_value_types,
        failed_relationship_calls,
    )
}

/// [`infer_row_expression`] in the caller's arena, with `bare_value_expressions` that may be a
/// [`LetValues`]: the forms a `LetValues` writes are nodes of `ast`, so every typing that shares
/// one shares the arena.
pub fn infer_row_expression_lets(
    ast: &mut Ast,
    expression: Expr,
    row_schema: &RowSchema,
    value_types: &mut TypeMap,
    diagnostics: &mut Diags,
    report_unknown_name: bool,
    field_qualifier: Option<&str>,
    bare_value_types: Option<&NameTypes>,
    bare_value_expressions: Option<Lets<'_>>,
    suppressed_unknown_names: Option<&BTreeSet<String>>,
    type_expansions: Option<&TypeExpansions>,
    relation_columns: Option<&TypeMap>,
    captured_value_types: Option<
        &IndexMap<Id<CapturedFieldExpr>, crate::py::ValueTypeOrDiagnostic>,
    >,
    failed_relationship_calls: &[Arc<RelationshipCallFailure>],
) -> Arc<ValueType> {
    let shadows = ShadowScope::current();
    let cx = Infer {
        field_qualifier,
        bare_value_types,
        bare_value_expressions,
        suppressed_unknown_names,
        type_expansions,
        relation_columns,
        ..Infer::new(&shadows, row_schema, report_unknown_name)
    };
    let mut types = ValueTypes::from_items(std::mem::take(value_types));
    let value_type = infer_row_expression_in(
        ast,
        expression,
        &cx,
        &mut types,
        diagnostics,
        captured_value_types,
        failed_relationship_calls,
    );
    *value_types = types.items;
    value_type
}

/// py: `semantic/expressions.py:2276`
pub fn infer_row_expression_in(
    ast: &mut Ast,
    expression: Expr,
    cx: &Infer<'_>,
    value_types: &mut ValueTypes,
    diagnostics: &mut Diags,
    captured_value_types: Option<
        &IndexMap<Id<CapturedFieldExpr>, crate::py::ValueTypeOrDiagnostic>,
    >,
    failed_relationship_calls: &[Arc<RelationshipCallFailure>],
) -> Arc<ValueType> {
    let wrapped =
        !failed_relationship_calls.is_empty() && value_types.kind != TypesKind::FailedRelationship;
    let mut own = ValueTypes::new();
    let types: &mut ValueTypes = if wrapped {
        own = ValueTypes::failed(failed_relationship_calls);
        own.items.extend(
            value_types
                .items
                .iter()
                .map(|(key, value)| (*key, value.clone())),
        );
        &mut own
    } else {
        value_types
    };
    // Python's `_infer` of the expression runs 2 frames below the modelled caller.
    let frames = PYTHON_FRAMES.get();
    if frames > 0 && _infer_frames(ast, expression, types, frames + 2) > PYTHON_RECURSION_LIMIT {
        PYTHON_RECURSION.set(true);
    }
    let seed = types.get(&expression).cloned();
    let mut refused: Diags = Vec::new();
    if let Some(captured_value_types) = captured_value_types.filter(|types| !types.is_empty()) {
        let mut pending = vec![expression];
        while let Some(node) = pending.pop() {
            let Expr::CapturedFieldExpr(id) = node else {
                let mut children = _captured_field_children(ast, node);
                children.reverse();
                pending.extend(children);
                continue;
            };
            if types.contains_key(&node) {
                continue;
            }
            let captured = match &captured_value_types[&id] {
                crate::py::ValueTypeOrDiagnostic::Diagnostic(diagnostic) => {
                    if cx.report_unknown_name {
                        refused.push(diagnostic.clone());
                    }
                    unknown()
                }
                crate::py::ValueTypeOrDiagnostic::ValueType(value_type) => value_type.clone(),
            };
            types.insert(node, captured);
        }
    }
    if let Some(values) = let_values(cx.bare_value_expressions)
        && lock(&values.written).len() < values.len()
        && _reads_let_in_argument(ast, &[expression], values, cx.row_schema)
    {
        _write_lets(
            ast,
            cx.shadows,
            values,
            cx.row_schema,
            types,
            cx.field_qualifier,
            cx.bare_value_types,
            cx.type_expansions,
        );
    }
    let start = diagnostics.len();
    let value_type = _infer(ast, expression, cx, types, diagnostics, None);
    if !refused.is_empty() {
        // A refused captured field reports in source order with the
        // expression's other diagnostics, which keep their own order.
        let inferred = diagnostics.split_off(start);
        let mut refused = std::collections::VecDeque::from(refused);
        for diagnostic in inferred {
            while let Some(first) = refused.front()
                && _source_before(first, &diagnostic)
            {
                diagnostics.push(refused.pop_front().expect("a front item"));
            }
            diagnostics.push(diagnostic);
        }
        diagnostics.extend(refused);
    }
    let failed = types.kind == TypesKind::FailedRelationship;
    let owned: HashSet<*const Diagnostic> = if failed {
        types
            .failures
            .values()
            .flat_map(|failure| failure.diagnostics.iter().map(Arc::as_ptr))
            .collect()
    } else {
        HashSet::new()
    };
    if wrapped {
        let items = std::mem::take(&mut own.items);
        value_types.items.extend(items);
    }
    if failed {
        let mut seen: HashSet<*const Diagnostic> = HashSet::new();
        diagnostics.retain(|diagnostic| {
            let identity = Arc::as_ptr(diagnostic);
            !owned.contains(&identity) || seen.insert(identity)
        });
    }
    if let Some(seed) = seed {
        // A read the caller seeded that is the whole expression is the
        // caller's own result.
        return seed;
    }
    if matches!(expression, Expr::CapturedFieldExpr(_)) && !wrapped {
        // A whole captured field is typed here, so one that does not fit a
        // def parameter is recorded as Unknown, as a computed expression is
        // (in the wrapping dict alone where one wraps `value_types`).
        value_types.insert(expression, value_type.clone());
    }
    value_type
}

/// py: `semantic/expressions.py:2393`
#[must_use]
pub fn _source_before(first: &Diagnostic, second: &Diagnostic) -> bool {
    (first.location.line, first.location.column) < (second.location.line, second.location.column)
}

/// py: `semantic/expressions.py:2402`
#[must_use]
pub fn _captured_field_children(ast: &Ast, expression: Expr) -> Vec<Expr> {
    match expression {
        Expr::CallExpr(id) => {
            let call = ast.get(id);
            call.arguments
                .iter()
                .copied()
                .chain(
                    call.aggregate_order_by
                        .iter()
                        .map(|&item| ast.get(item).expression),
                )
                .collect()
        }
        Expr::UnaryExpr(id) => vec![ast.get(id).operand],
        Expr::ConditionalExpr(id) => {
            let node = ast.get(id);
            vec![node.when_true, node.condition, node.when_false]
        }
        Expr::MembershipExpr(id) => {
            let node = ast.get(id);
            std::iter::once(node.value)
                .chain(node.options.iter().copied())
                .collect()
        }
        Expr::CastExpr(id) => vec![ast.get(id).value],
        Expr::RelationMembershipExpr(id) => vec![ast.get(id).value],
        Expr::BinaryExpr(id) => {
            let node = ast.get(id);
            vec![node.left, node.right]
        }
        Expr::ComparisonExpr(id) => {
            let node = ast.get(id);
            vec![node.left, node.right]
        }
        Expr::BetweenExpr(id) => {
            let node = ast.get(id);
            vec![node.value, node.lower, node.upper]
        }
        Expr::IsNullExpr(id) => vec![ast.get(id).value],
        Expr::GeneratorExpr(id) => ast.get(id).operands(),
        _ => Vec::new(),
    }
}

/// py: `semantic/expressions.py:2431`
#[must_use]
pub fn _callable_row_schema(
    ast: &Ast,
    parameters: &[Id<pietto_ast::ast_nodes::Parameter>],
    type_expansions: &TypeExpansions,
    type_nullability: &IndexMap<Id<TypeExpr>, EffectiveNullability>,
) -> RowSchema {
    let mut fields: IndexMap<String, Arc<RowField>> = IndexMap::new();
    for &parameter in parameters {
        let parameter = ast.get(parameter);
        if fields.contains_key(&parameter.name) {
            continue;
        }
        fields.insert(
            parameter.name.clone(),
            Arc::new(RowField {
                name: parameter.name.clone(),
                resolved_type: type_expansions[&parameter.r#type].clone(),
                nullability: type_nullability[&parameter.r#type],
                definition: None,
                elements: None,
                digits: Default::default(),
            }),
        );
    }
    RowSchema {
        fields,
        ..RowSchema::default()
    }
}

/// py: `semantic/expressions.py:2451`
#[must_use]
pub fn _shape_row_schema(
    ast: &Ast,
    shape: Id<pietto_ast::ast_nodes::ShapeDef>,
    type_resolutions: &TypeExpansions,
    type_nullability: &IndexMap<Id<TypeExpr>, EffectiveNullability>,
) -> RowSchema {
    let mut fields: IndexMap<String, Arc<RowField>> = IndexMap::new();
    for field in ast.get(shape).fields() {
        let node = ast.get(field);
        if fields.contains_key(&node.name) {
            continue;
        }
        fields.insert(
            node.name.clone(),
            Arc::new(RowField {
                name: node.name.clone(),
                resolved_type: type_resolutions[&node.type_expr].clone(),
                nullability: type_nullability[&node.type_expr],
                definition: Some(field),
                elements: None,
                digits: crate::semantic::analyzer::declared_digits(
                    ast,
                    node.type_expr,
                    type_resolutions,
                ),
            }),
        );
    }
    RowSchema {
        fields,
        ..RowSchema::default()
    }
}

/// py: `semantic/expressions.py:2472`
#[must_use]
pub fn _input_schema(
    ast: &Ast,
    definition: DerivedRelation,
    from_resolutions: &IndexMap<Id<pietto_ast::ast_nodes::FromClause>, RelationDefinition>,
    source_row_schemas: &IndexMap<Id<pietto_ast::ast_nodes::SourceDef>, Arc<RowSchema>>,
    relation_row_schemas: &IndexMap<DerivedRelation, Arc<RowSchema>>,
) -> Arc<RowSchema> {
    let from_clause = match definition {
        DerivedRelation::TableDef(id) => ast.get(id).from_clause,
        DerivedRelation::QueryDef(id) => ast.get(id).from_clause,
    };
    match from_resolutions.get(&from_clause) {
        Some(RelationDefinition::SourceDef(target)) => source_row_schemas[target].clone(),
        Some(RelationDefinition::TableDef(target)) => {
            relation_row_schemas[&DerivedRelation::TableDef(*target)].clone()
        }
        Some(RelationDefinition::QueryDef(target)) => {
            relation_row_schemas[&DerivedRelation::QueryDef(*target)].clone()
        }
        None => Arc::new(RowSchema {
            is_unknown: true,
            ..RowSchema::default()
        }),
    }
}

/// py: `semantic/expressions.py:2489`
#[must_use]
pub fn _is_direct_aggregate_projection(ast: &Ast, item: Id<SelectItem>) -> bool {
    let (alias, expression) = select_item(ast, item);
    alias.is_some()
        && matches!(expression, Expr::CallExpr(_))
        && is_semantic_aggregate_call(ast, expression)
}

/// py: `semantic/expressions.py:2498`
#[must_use]
pub fn _relation_projection_output_name(ast: &Ast, item: Id<SelectItem>) -> Option<String> {
    let (alias, expression) = select_item(ast, item);
    if alias.is_some() {
        return alias;
    }
    match expression {
        Expr::NameExpr(id) => Some(ast.get(id).name.clone()),
        Expr::DottedNameExpr(id) => ast.get(id).parts.last().cloned(),
        _ => None,
    }
}

/// py: `semantic/expressions.py:2510`
#[must_use]
pub fn _relation_let_expressions(
    ast: &Ast,
    script: Id<Script>,
    relation_let_value_types: &IndexMap<DerivedRelation, NameTypes>,
) -> IndexMap<DerivedRelation, NameExprs> {
    let mut expressions = IndexMap::new();
    for item in script_definitions(ast, script) {
        let Some(definition) = DerivedRelation::of(item) else {
            continue;
        };
        if relation(ast, definition).let_bindings.is_none() {
            continue;
        }
        let Some(admitted) = relation_let_value_types
            .get(&definition)
            .filter(|names| !names.is_empty())
        else {
            continue;
        };
        expressions.insert(
            definition,
            let_binding_values(ast, definition)
                .into_iter()
                .filter(|(name, _)| admitted.contains_key(name))
                .collect(),
        );
    }
    expressions
}

/// py: `semantic/expressions.py:2531`
pub fn _infer(
    ast: &mut Ast,
    expression: Expr,
    cx: &Infer<'_>,
    value_types: &mut ValueTypes,
    diagnostics: &mut Diags,
    argument_null: Option<bool>,
) -> Arc<ValueType> {
    let operand_cx = cx.child();
    if value_types.holds_failures()
        && let Some(failure) = value_types.failures.get(&expression.raw()).cloned()
        && !(value_types.kind == TypesKind::Written && value_types.contains_key(&expression))
    {
        let reported = diagnostics.len();
        let Expr::CallExpr(call) = expression else {
            panic!("AssertionError: a failed relationship call is a call")
        };
        for argument in ast.get(call).arguments.clone() {
            if matches!(argument, Expr::NameExpr(_)) {
                value_types.insert(argument, unknown());
            } else {
                _infer(ast, argument, &operand_cx, value_types, diagnostics, None);
            }
        }
        value_types.insert(expression, unknown());
        diagnostics.extend(failure.diagnostics.iter().cloned());
        if let Some(values) = differing(cx.bare_value_expressions) {
            lock(&values.typed).insert(
                expression.raw(),
                (list_id(diagnostics), reported, diagnostics.len()),
            );
        }
        return unknown();
    }
    let reported = diagnostics.len();
    if let Some(existing) = value_types.get(&expression).cloned() {
        let mut existing = existing;
        if value_types.kind == TypesKind::Written {
            // A part of a written form kept whole reports what typing it
            // reported, as the part itself written here would.
            diagnostics.extend(
                value_types
                    .diagnostics
                    .remove(&expression.raw())
                    .unwrap_or_default(),
            );
        }
        if !ast.inlined_arguments(expression).is_empty() {
            // A caller may seed the type of a read it owns (a captured field,
            // a joined field, a scalar read, a QUALIFY output). The seed stays
            // the caller's evidence; a use that does not fit is Unknown to the
            // expression around it, as a computed one is.
            existing = _check_inlined_argument(
                ast,
                expression,
                existing,
                diagnostics,
                cx.type_expansions,
                Some(reported),
            );
        }
        if let Some(values) = differing(cx.bare_value_expressions) {
            lock(&values.typed).insert(
                expression.raw(),
                (list_id(diagnostics), reported, diagnostics.len()),
            );
        }
        let around = typed_places::Around {
            types: value_types,
            expansions: cx.type_expansions,
            lets: cx.lets(),
        };
        typed_places::keep(ast, expression, &existing, &around);
        return existing;
    }

    let row_schema = cx.row_schema;
    let lets = cx.lets();
    let type_expansions = cx.type_expansions;
    let mut value_type: Arc<ValueType> = match expression {
        Expr::WindowExpr(id) => {
            let call = ast.get(id).call;
            let name = _callee_name(ast, call);
            diagnostics.push(_unknown_function_diagnostic(
                ast, cx.shadows, call, &name, None, None,
            ));
            return unknown();
        }
        Expr::LiteralExpr(id) => _literal_value_type(ast, id),
        Expr::ParameterRefExpr(id) => {
            let node = ast.get(id);
            query_parameter_value_type(&node.type_name, node.nullability, node.decimal)
        }
        Expr::NameExpr(id) => _name_value_type(
            ast,
            id,
            row_schema,
            diagnostics,
            cx.report_unknown_name,
            cx.bare_value_types,
            cx.suppressed_unknown_names,
        ),
        Expr::DottedNameExpr(id) if cx.field_qualifier.is_some() => _qualified_name_value_type(
            ast,
            id,
            row_schema,
            diagnostics,
            cx.field_qualifier.unwrap_or_default(),
            cx.report_unknown_name,
        ),
        Expr::CallExpr(id) => {
            let value_type = _call_value_type(ast, id, cx, value_types, diagnostics);
            if diagnostics.len() == reported {
                let arguments = ast.get(id).arguments.clone();
                let nulls = || {
                    _null_reads(
                        ast,
                        &arguments,
                        row_schema,
                        cx.bare_value_types,
                        cx.bare_value_expressions,
                        true,
                        None,
                    )
                };
                _number_call_type(
                    ast,
                    cx.shadows,
                    id,
                    value_type,
                    value_types,
                    diagnostics,
                    type_expansions,
                    &nulls,
                )
            } else {
                value_type
            }
        }
        Expr::CapturedFieldExpr(_) => {
            // A captured field is typed only by its let's capture environment.
            panic!("AssertionError: Captured field read lacks its capture environment.")
        }
        Expr::GeneratorExpr(id) => {
            // An admitted generator (`semantic.generators`) reads input row
            // values in its body and test, and has the type of its body.
            let generator = ast.get(id).clone();
            for operand in generator.operands() {
                _infer(ast, operand, &operand_cx, value_types, diagnostics, None);
            }
            if let Some(condition) = generator.condition {
                let explained = diagnostics.len() > reported;
                _append_condition_diagnostic(
                    ast,
                    cx.shadows,
                    condition,
                    "generator test",
                    value_types,
                    diagnostics,
                    type_expansions,
                    explained,
                    None,
                    None,
                );
            }
            value_types.items[&generator.body].clone()
        }
        // An existence test is never NULL; its relation is resolved, scheduled
        // and checked by the owner of the relation name, not by this kernel.
        Expr::RelationExistsExpr(_) | Expr::AnyExpr(_) => {
            _builtin_value_type("Bool", EffectiveNullability::NonNull)
        }
        // A scalar read's type is its read block column's, which only the
        // relation-name owner knows; a caller supplies it in ``value_types``.
        // A collected relation is a nested value, never a scalar one.
        Expr::RelationScalarExpr(_) | Expr::CollectRelationExpr(_) => unknown(),
        Expr::RelationMembershipExpr(id) => {
            let value = ast.get(id).value;
            let mut left_type = _infer(ast, value, &operand_cx, value_types, diagnostics, None);
            let column = cx
                .relation_columns
                .and_then(|columns| columns.get(&expression))
                .cloned();
            let null = _null_reads(
                ast,
                &[value],
                row_schema,
                cx.bare_value_types,
                cx.bare_value_expressions,
                false,
                None,
            );
            if let Some(column) = &column
                && null[0]
            {
                // A bare NULL takes the known column's type, as in the literal list.
                let contextual = _contextual_null_literal_types(
                    ast,
                    &[value, expression],
                    &[left_type.clone(), column.clone()],
                    value_types,
                    type_expansions,
                    &[null[0], false],
                    false,
                );
                if let Some(contextual) = contextual {
                    left_type = contextual[0].clone();
                }
            }
            let literal = _comparison_literal(ast, value, row_schema, lets);
            if let Some(column) = &column {
                left_type = _membership_text_literal_types(
                    ast,
                    &[literal.clone(), None],
                    &[left_type.clone(), column.clone()],
                    type_expansions,
                )[0]
                .clone();
                let mut types = [left_type, column.clone()];
                constants_follow(ast, &[value], &mut types, value_types, type_expansions);
                [left_type, _] = types;
            }
            if left_type.kind == ValueTypeKind::Unknown {
                unknown()
            } else if let Some(column) = &column
                && _membership_canonical_type(
                    ast,
                    &[left_type.clone(), column.clone()],
                    type_expansions,
                )
                .is_none()
            {
                let column = std::slice::from_ref(column);
                diagnostics.push(match misspelled(ast, column, &[literal], type_expansions) {
                    Some(problem) => _operator_operands_diagnostic(ast, expression, &problem, None),
                    None => _invalid_operator_operands_diagnostic(
                        ast,
                        expression,
                        "same canonical membership operands",
                    ),
                });
                unknown()
            } else {
                _builtin_value_type("Bool", EffectiveNullability::Nullable)
            }
        }
        Expr::IsNullExpr(id) => {
            let value = ast.get(id).value;
            _infer(ast, value, &operand_cx, value_types, diagnostics, None);
            _builtin_value_type("Bool", EffectiveNullability::NonNull)
        }
        Expr::UnaryExpr(id) => _unary_value_type(ast, id, cx, value_types, diagnostics),
        Expr::ConditionalExpr(id) => {
            let value_type = _conditional_value_type(ast, id, cx, value_types, diagnostics);
            if diagnostics.len() > reported
                && let Some(written) = written_extremum(ast, id)
            {
                let read = [written.1, written.2]
                    .map(|argument| value_types.get(&argument).cloned().unwrap_or_else(unknown));
                _report_extremum_at_call(
                    ast,
                    id,
                    &written,
                    &read,
                    diagnostics,
                    reported,
                    row_schema,
                    cx,
                );
            }
            value_type
        }
        Expr::MembershipExpr(id) => _membership_value_type(ast, id, cx, value_types, diagnostics),
        Expr::CastExpr(id) => _cast_value_type(ast, id, cx, value_types, diagnostics),
        Expr::BinaryExpr(id) => _binary_value_type(ast, id, cx, value_types, diagnostics),
        Expr::ComparisonExpr(id) => {
            let node = ast.get(id).clone();
            let mut operand_types = [node.left, node.right]
                .map(|operand| _infer(ast, operand, &operand_cx, value_types, diagnostics, None));
            constants_follow(
                ast,
                &[node.left, node.right],
                &mut operand_types,
                value_types,
                type_expansions,
            );
            let [left_type, right_type] = operand_types;
            let (value_type, mut expected): (Arc<ValueType>, Option<String>);
            if matches!(node.operator.as_str(), "like" | "not like") {
                // LIKE reads a type alias operand as the type it expands to.
                let (typed, problem) = resolved_like_value_type(
                    &_canonical_value_type(ast, &left_type, type_expansions, false),
                    &_canonical_value_type(ast, &right_type, type_expansions, false),
                );
                value_type = typed;
                expected = problem.map(str::to_owned);
                if expected.is_none()
                    && _ends_in_unpaired_like_escape(
                        ast,
                        let_value(ast, node.right, row_schema, lets),
                    )
                {
                    expected = Some(
                        "a pattern that does not end in the escape character ! (write !! for a literal !)"
                            .to_owned(),
                    );
                }
            } else if _reads_null_literal(ast, &[node.left, node.right], row_schema, lets, false) {
                // `null is null` is TRUE, so a test of null against null has no remedy.
                let remedy =
                    if _reads_null_literal(ast, &[node.left, node.right], row_schema, lets, true) {
                        None
                    } else {
                        match node.operator.as_str() {
                            "==" => Some("is None"),
                            "!=" => Some("is not None"),
                            _ => None,
                        }
                    };
                diagnostics.push(_null_comparison_diagnostic(ast, expression, remedy));
                value_type = unknown();
                expected = None;
            } else {
                let literals = comparison_literals(ast, node.left, node.right, row_schema, lets);
                let (typed, problem) = resolved_comparison_value_type(
                    ast,
                    &left_type,
                    &right_type,
                    type_expansions,
                    Some(&literals),
                );
                value_type = typed;
                expected = None;
                if let Some(problem) = problem {
                    // Both operands have a type here: a comparison family is known.
                    diagnostics.push(comparison_diagnostic(
                        ast,
                        expression,
                        problem,
                        [&left_type, &right_type],
                        &literals,
                        type_expansions,
                    ));
                }
            }
            if let Some(expected) = expected {
                diagnostics.push(_invalid_operator_operands_diagnostic(
                    ast, expression, &expected,
                ));
            }
            value_type
        }
        Expr::BetweenExpr(id) => _between_value_type(ast, id, cx, value_types, diagnostics),
        // Unsupported forms remain opaque so calls and arithmetic are not
        // accidentally checked through their child expressions.
        Expr::DottedNameExpr(_) => unknown(),
    };
    if diagnostics.len() == reported
        && matches!(
            expression,
            Expr::ComparisonExpr(_) | Expr::BetweenExpr(_) | Expr::MembershipExpr(_)
        )
        && let Some(expected) = _number_test_expected(
            ast,
            expression,
            value_types,
            row_schema,
            lets,
            type_expansions,
        )
    {
        value_type = unknown();
        diagnostics.push(_invalid_operator_operands_diagnostic(
            ast, expression, &expected,
        ));
    }

    if !ast.inlined_arguments(expression).is_empty() {
        let mut written = None;
        if let Some(values) = differing(cx.bare_value_expressions) {
            // Checked as emission writes it, with each `let:` value in place.
            written = _written_argument(
                ast,
                expression,
                &value_type,
                values,
                cx,
                value_types,
                diagnostics,
            );
        }
        let ast_ref: &Ast = ast;
        let unchecked = || {
            _typed_beside_unknown(
                ast_ref,
                expression,
                value_types,
                row_schema,
                cx.bare_value_expressions,
            )
        };
        let fits;
        match written {
            None => {
                let erroneous = _has_error(slice(diagnostics, reported, usize::MAX));
                let mut found = std::mem::take(diagnostics);
                fits = _fits_parameters(
                    ast_ref,
                    expression,
                    &value_type,
                    &mut found,
                    type_expansions,
                    erroneous,
                    argument_null,
                    Some(&unchecked),
                );
                *diagnostics = found;
            }
            Some((form_type, null, found)) => {
                // The literal spelling's diagnostics, in place of those typing it
                // as it stands reported, decide whether it fits.
                diagnostics.truncate(reported);
                let erroneous = _has_error(&found);
                diagnostics.extend(found);
                let mut current = std::mem::take(diagnostics);
                fits = _fits_parameters(
                    ast_ref,
                    expression,
                    &form_type,
                    &mut current,
                    type_expansions,
                    erroneous,
                    Some(null),
                    Some(&unchecked),
                );
                *diagnostics = current;
                if fits {
                    // Typed as written, also for the expression around it.
                    value_type = form_type;
                } else if let Some(values) = let_values(cx.bare_value_expressions) {
                    let mut checked = lock(&values.checked);
                    let previous = checked[&expression.raw()]
                        .clone()
                        .expect("a written argument is recorded");
                    checked.insert(
                        expression.raw(),
                        Some(Arc::new(_Written {
                            value_type: Some(unknown()),
                            ..(*previous).clone()
                        })),
                    );
                }
            }
        }
        if !fits {
            value_type = unknown();
        }
    }
    let around = typed_places::Around {
        types: value_types,
        expansions: type_expansions,
        lets,
    };
    typed_places::keep(ast, expression, &value_type, &around);
    value_types.insert(expression, value_type.clone());
    if let Some(values) = differing(cx.bare_value_expressions) {
        lock(&values.typed).insert(
            expression.raw(),
            (list_id(diagnostics), reported, diagnostics.len()),
        );
    }
    value_type
}

/// Whether `expression` is a number other than 0 that the source writes in this place, a sign
/// allowed. The name of a constant is none, since `--set` gives it another value. A slot counts
/// by the number that the query writes: each value of a slot gives the same types, and 0 for a
/// divisor fails the statement.
#[must_use]
pub fn written_nonzero(ast: &Ast, mut expression: Expr) -> bool {
    while let Expr::UnaryExpr(id) = expression
        && matches!(ast.get(id).operator.as_str(), "+" | "-")
    {
        expression = ast.get(id).operand;
    }
    let Expr::LiteralExpr(id) = expression else {
        return false;
    };
    let id = ast.replaced_literal(id.raw()).unwrap_or(id);
    ast.literal_origin(id.raw()).is_none()
        && (ast.get(id).value.typed("Float").binary64()).is_some_and(|number| number != 0.0)
}

/// py: `semantic/expressions.py:3082`
pub fn _unary_value_type(
    ast: &mut Ast,
    expression: Id<UnaryExpr>,
    cx: &Infer<'_>,
    value_types: &mut ValueTypes,
    diagnostics: &mut Diags,
) -> Arc<ValueType> {
    let start = diagnostics.len();
    let node = ast.get(expression).clone();
    let operand_type = _infer(
        ast,
        node.operand,
        &cx.child(),
        value_types,
        diagnostics,
        None,
    );
    let lets = cx.lets();
    let (mut result, mut expected) = resolved_unary_value_type(
        &node.operator,
        &_canonical_value_type(ast, &operand_type, cx.type_expansions, false),
    );
    if node.operator == "not"
        && operand_type.kind == ValueTypeKind::Unknown
        && _not_bool_condition(
            ast,
            cx.shadows,
            node.operand,
            &operand_type,
            cx.row_schema,
            lets,
            cx.type_expansions,
        )
        && !unknown_explained(
            ast,
            node.operand,
            slice(diagnostics, start, usize::MAX),
            cx.row_schema,
            cx.bare_value_expressions,
        )
    {
        // `not` reads its operand as a condition.
        expected = Some("Bool operand");
    }
    if expected.is_some()
        && matches!(node.operator.as_str(), "+" | "-")
        && let Some(null_number) = _null_number_type(
            ast,
            &[node.operand],
            std::slice::from_ref(&operand_type),
            cx.row_schema,
            cx.bare_value_expressions,
            cx.type_expansions,
            false,
            None,
        )
    {
        result = null_number;
        expected = None;
    }
    if let Some(expected) = expected {
        let way = (node.operator == "not")
            .then(|| operand_condition_way(ast, node.operand, &operand_type, cx.type_expansions))
            .flatten();
        diagnostics.push(with_way(
            _invalid_operator_operands_diagnostic(ast, Expr::UnaryExpr(expression), expected),
            way,
        ));
    } else if Arc::ptr_eq(&operand_type, &_UNKNOWN_NUMBER)
        && matches!(node.operator.as_str(), "+" | "-")
    {
        result = _UNKNOWN_NUMBER.clone();
    }
    result
}

/// py: `semantic/expressions.py:3153` — the two-argument form; the one-argument form is
/// `resolved_unary_value_type("+", operand_type)`.
#[must_use]
pub fn resolved_unary_value_type(
    operator: &str,
    operand_type: &ValueType,
) -> (Arc<ValueType>, Option<&'static str>) {
    if operand_type.kind == ValueTypeKind::Unknown {
        return (unknown(), None);
    }
    let same = || {
        Arc::new(ValueType {
            resolved_type: operand_type.resolved_type.clone(),
            nullability: operand_type.nullability,
            kind: ValueTypeKind::Known,
            digits: operand_type.digits,
        })
    };
    if operator == "not" {
        if _is_builtin(operand_type, "Bool") {
            return (same(), None);
        }
        return (unknown(), Some("Bool operand"));
    }
    if !(_is_numeric(operand_type)
        || _is_builtin(operand_type, "Decimal")
        || _is_builtin(operand_type, "Duration"))
    {
        return (unknown(), Some("numeric operand"));
    }
    (same(), None)
}

/// py: `semantic/expressions.py:3186`
pub fn _conditional_value_type(
    ast: &mut Ast,
    expression: Id<ConditionalExpr>,
    cx: &Infer<'_>,
    value_types: &mut ValueTypes,
    diagnostics: &mut Diags,
) -> Arc<ValueType> {
    let operand_cx = cx.child();
    let node = ast.get(expression).clone();
    let whole = Expr::ConditionalExpr(expression);
    let row_schema = cx.row_schema;
    let type_expansions = cx.type_expansions;
    let start = diagnostics.len();
    let mut when_true_type = _infer(
        ast,
        node.when_true,
        &operand_cx,
        value_types,
        diagnostics,
        None,
    );
    let true_end = diagnostics.len();
    let mut condition_type = _infer(
        ast,
        node.condition,
        &operand_cx,
        value_types,
        diagnostics,
        None,
    );
    let condition_end = diagnostics.len();
    let mut when_false_type = _infer(
        ast,
        node.when_false,
        &operand_cx,
        value_types,
        diagnostics,
        None,
    );
    let mut erroneous: HashSet<NodeId> = HashSet::new();
    for (child, value_type, from, to) in [
        (node.when_true, &when_true_type, start, true_end),
        (node.condition, &condition_type, true_end, condition_end),
        (node.when_false, &when_false_type, condition_end, usize::MAX),
    ] {
        if value_type.kind == ValueTypeKind::Unknown && _has_error(slice(diagnostics, from, to)) {
            erroneous.insert(child.raw());
        }
    }
    let branch_nulls = _null_reads(
        ast,
        &[node.when_true, node.when_false],
        row_schema,
        cx.bare_value_types,
        cx.bare_value_expressions,
        true,
        Some(&erroneous),
    );
    let (when_true_null, when_false_null) = (branch_nulls[0], branch_nulls[1]);
    let condition_null = _null_reads(
        ast,
        &[node.condition],
        row_schema,
        cx.bare_value_types,
        cx.bare_value_expressions,
        false,
        Some(&erroneous),
    )[0];
    if let Some(branch_types) = _contextual_null_literal_types(
        ast,
        &[node.when_true, node.when_false],
        &[when_true_type.clone(), when_false_type.clone()],
        value_types,
        type_expansions,
        &[when_true_null, when_false_null],
        true,
    ) {
        when_true_type = branch_types[0].clone();
        when_false_type = branch_types[1].clone();
    }
    let mut branches = [when_true_type, when_false_type];
    constants_follow(
        ast,
        &[node.when_true, node.when_false],
        &mut branches,
        value_types,
        type_expansions,
    );
    count_declared_ints(
        ast,
        &[node.when_true, node.when_false],
        &mut branches,
        value_types,
        type_expansions,
    );
    [when_true_type, when_false_type] = branches;
    if condition_null && condition_type.kind == ValueTypeKind::Unknown {
        condition_type = _contextual_null_literal_type(&NullType::Name("Bool"));
        value_types.insert(node.condition, condition_type.clone());
    }
    let lets = cx.lets();
    if [&when_true_type, &condition_type, &when_false_type]
        .iter()
        .any(|value_type| value_type.kind == ValueTypeKind::Unknown)
    {
        // A branch of unknown type without an error of its own leaves the
        // condition to be checked.
        let explained = |diagnostics: &Diags| {
            unknown_explained(
                ast,
                whole,
                slice(diagnostics, start, usize::MAX),
                row_schema,
                cx.bare_value_expressions,
            )
        };
        if _not_bool_condition(
            ast,
            cx.shadows,
            node.condition,
            &condition_type,
            row_schema,
            lets,
            type_expansions,
        ) && !explained(diagnostics)
        {
            diagnostics.push(with_way(
                _invalid_operator_operands_diagnostic(ast, whole, "Bool condition"),
                operand_condition_way(ast, node.condition, &condition_type, type_expansions),
            ));
        } else if _is_canonical_builtin(ast, &condition_type, "Bool", type_expansions)
            || !explained(diagnostics)
        {
            // A branch mismatch does not depend on an unchecked condition's type.
            let branch_types =
                _nulls_as_numbers(&[when_true_type.clone(), when_false_type.clone()], &|| {
                    vec![when_true_null, when_false_null]
                });
            let expected = _number_misfit(
                ast,
                &|types: &[Arc<ValueType>]| {
                    if _membership_canonical_type(ast, types, type_expansions).is_some() {
                        None
                    } else {
                        Some("same canonical branch types".to_owned())
                    }
                },
                &branch_types,
                type_expansions,
            );
            if let Some(expected) = expected {
                diagnostics.push(_invalid_operator_operands_diagnostic(ast, whole, &expected));
            } else if _of_numbers(ast, &branch_types, type_expansions, false)
                && _is_canonical_builtin(ast, &condition_type, "Bool", type_expansions)
            {
                return _UNKNOWN_NUMBER.clone();
            }
        }
        return unknown();
    }
    if !_is_canonical_builtin(ast, &condition_type, "Bool", type_expansions) {
        diagnostics.push(with_way(
            _invalid_operator_operands_diagnostic(ast, whole, "Bool condition"),
            operand_condition_way(ast, node.condition, &condition_type, type_expansions),
        ));
        return unknown();
    }
    let branches = [when_true_type.clone(), when_false_type.clone()];
    let mut canonical = _membership_canonical_type(ast, &branches, type_expansions);
    if canonical.is_none() {
        canonical = _null_number_type(
            ast,
            &[node.when_true, node.when_false],
            &branches,
            row_schema,
            cx.bare_value_expressions,
            type_expansions,
            false,
            None,
        )
        .map(|null_number| null_number.resolved_type.clone());
    }
    let Some(canonical) = canonical else {
        if let Some(mixed) = decimal_beside_float(
            ast,
            whole,
            &[node.when_true, node.when_false],
            &branches,
            type_expansions,
        ) {
            diagnostics.push(mixed);
            return unknown();
        }
        diagnostics.push(_invalid_operator_operands_diagnostic(
            ast,
            whole,
            &format!(
                "same canonical branch types, got {} and {}",
                _canonical_value_type(ast, &when_true_type, type_expansions, true)
                    .resolved_type
                    .name,
                _canonical_value_type(ast, &when_false_type, type_expansions, true)
                    .resolved_type
                    .name
            ),
        ));
        return unknown();
    };
    Arc::new(ValueType {
        digits: _branch_digits(ast, &canonical, &branches, type_expansions),
        resolved_type: canonical,
        nullability: _join_nullability(&[when_true_type.nullability, when_false_type.nullability]),
        kind: ValueTypeKind::Known,
    })
}

/// py: `semantic/expressions.py:3366`
pub fn _membership_value_type(
    ast: &mut Ast,
    expression: Id<MembershipExpr>,
    cx: &Infer<'_>,
    value_types: &mut ValueTypes,
    diagnostics: &mut Diags,
) -> Arc<ValueType> {
    let operand_cx = cx.child();
    let node = ast.get(expression).clone();
    let whole = Expr::MembershipExpr(expression);
    let row_schema = cx.row_schema;
    let type_expansions = cx.type_expansions;
    let lets = cx.lets();
    let operands: Vec<Expr> = std::iter::once(node.value)
        .chain(node.options.iter().copied())
        .collect();
    let mut erroneous: HashSet<NodeId> = HashSet::new();
    let mut child_types: Vec<Arc<ValueType>> = Vec::new();
    for &child in &operands {
        let start = diagnostics.len();
        let child_type = _infer(ast, child, &operand_cx, value_types, diagnostics, None);
        if child_type.kind == ValueTypeKind::Unknown
            && _has_error(slice(diagnostics, start, usize::MAX))
        {
            erroneous.insert(child.raw());
        }
        child_types.push(child_type);
    }
    // A non-empty list tests `value == option` for each option: always NULL
    // when every test reads the null literal; another option may still match.
    if !node.options.is_empty() {
        let null_value = _reads_null_literal(ast, &[node.value], row_schema, lets, false);
        if null_value || _reads_null_literal(ast, &node.options, row_schema, lets, true) {
            let remedy = if null_value {
                None
            } else if node.negated {
                Some("is not None")
            } else {
                Some("is None")
            };
            diagnostics.push(_null_comparison_diagnostic(ast, whole, remedy));
            return unknown();
        }
    }
    let literals: Vec<Option<LiteralValue>> = operands
        .iter()
        .map(|&operand| _comparison_literal(ast, operand, row_schema, lets))
        .collect();
    child_types = _membership_text_literal_types(ast, &literals, &child_types, type_expansions);
    let nulls = _null_reads(
        ast,
        &operands,
        row_schema,
        cx.bare_value_types,
        cx.bare_value_expressions,
        true,
        Some(&erroneous),
    );
    if let Some(contextual) = _contextual_null_literal_types(
        ast,
        &operands,
        &child_types,
        value_types,
        type_expansions,
        &nulls,
        true,
    ) {
        child_types = contextual;
    }
    constants_follow(
        ast,
        &operands,
        &mut child_types,
        value_types,
        type_expansions,
    );
    // A null option that operands of two types leave untyped is checked as if
    // it were not there.
    let kept: Vec<(Expr, Arc<ValueType>)> = operands
        .iter()
        .zip(&child_types)
        .zip(&nulls)
        .enumerate()
        .filter(|(position, ((_, value_type), null))| {
            *position == 0 || !(**null && value_type.kind == ValueTypeKind::Unknown)
        })
        .map(|(_, ((operand, value_type), _))| (*operand, value_type.clone()))
        .collect();
    let checked: Vec<Arc<ValueType>> = kept
        .iter()
        .map(|(_, value_type)| value_type.clone())
        .collect();
    if checked
        .iter()
        .any(|value_type| value_type.kind == ValueTypeKind::Unknown)
    {
        return unknown();
    }
    let kept_operands: Vec<Expr> = kept.iter().map(|(operand, _)| *operand).collect();
    if _membership_canonical_type(ast, &checked, type_expansions).is_none()
        && _null_number_type(
            ast,
            &kept_operands,
            &checked,
            row_schema,
            cx.bare_value_expressions,
            type_expansions,
            false,
            Some(&_membership_canonical_type),
        )
        .is_none()
    {
        if kept.len() < operands.len()
            && kept[1..].iter().all(|(option, option_type)| {
                let option = *option;
                let literals = comparison_literals(ast, node.value, option, row_schema, lets);
                resolved_comparison_value_type(
                    ast,
                    &checked[0],
                    option_type,
                    type_expansions,
                    Some(&literals),
                )
                .1
                .is_none()
            })
        {
            // Comparable operands keep their gradual pairing, but the
            // membership result is Bool and its NULL option can make it NULL.
            return _builtin_value_type("Bool", EffectiveNullability::Nullable);
        }
        diagnostics.push(
            decimal_beside_float(ast, whole, &kept_operands, &checked, type_expansions)
                .unwrap_or_else(|| {
                    let literals: Vec<_> = (kept_operands.iter())
                        .map(|&operand| _comparison_literal(ast, operand, row_schema, lets))
                        .collect();
                    match misspelled(ast, &checked, &literals, type_expansions) {
                        Some(problem) => _operator_operands_diagnostic(ast, whole, &problem, None),
                        None => _invalid_operator_operands_diagnostic(
                            ast,
                            whole,
                            "same canonical membership operands",
                        ),
                    }
                }),
        );
        return unknown();
    }
    if node.options.is_empty() {
        return _builtin_value_type("Bool", EffectiveNullability::NonNull);
    }
    _builtin_value_type("Bool", argument_nullability(&child_types))
}

/// py: `semantic/expressions.py:3500`
pub fn _cast_value_type(
    ast: &mut Ast,
    expression: Id<CastExpr>,
    cx: &Infer<'_>,
    value_types: &mut ValueTypes,
    diagnostics: &mut Diags,
) -> Arc<ValueType> {
    let diagnostic_count = diagnostics.len();
    let node = ast.get(expression).clone();
    let mut value_type = _infer(ast, node.value, &cx.child(), value_types, diagnostics, None);
    let target = ast.get(node.target).clone();
    let target_name = target.name.clone();
    let digits = _decimal_precision_scale_fact(ast, node.target).0;
    let supported_target = target.nullability == Nullability::Implicit
        && match target_name.as_str() {
            "Float" | "Text" => target.arguments.is_empty(),
            "Decimal" => target.arguments.is_empty() || digits.is_some(),
            _ => false,
        };
    if value_type.kind == ValueTypeKind::Unknown {
        // A null operand and the target are known without the operand's type;
        // a silent unknown operand is refused unless the cast is to Float or Text. Only
        // the operand's own error explains it, also one in a `let:` value it
        // reads, as written there it would be its own: an unknown input row
        // does not, since both admitted casts read the operand's type.
        let explained = diagnostics.len() > diagnostic_count
            || let_values(cx.bare_value_expressions).is_some_and(|values| {
                _reads_erroneous_let(
                    ast,
                    node.value,
                    cx.row_schema,
                    &values.items,
                    &values.erroneous,
                )
            });
        // A `let:` name bound to null is the null literal emission inlines; a
        // null def argument that does not fit its parameter is PIE-S2395 alone.
        let null_operand = _reads_null_literal(ast, &[node.value], cx.row_schema, cx.lets(), false);
        if null_operand || !(explained || supported_target) {
            diagnostics.push(_invalid_cast_diagnostic(
                ast,
                expression,
                &value_type,
                cx.type_expansions,
                null_operand,
            ));
        }
        return unknown();
    }
    if target_name == "Decimal" {
        // The digits of a number that no `Int` holds are a Decimal's here (rule L7).
        let decimal = _builtin_value_type("Decimal", EffectiveNullability::NonNull);
        let mut types = [value_type, decimal];
        constants_follow(ast, &[node.value], &mut types, value_types, None);
        [value_type, _] = types;
    }
    let from = |name| _is_canonical_builtin(ast, &value_type, name, cx.type_expansions);
    if !supported_target || !(from("Int") || target_name != "Text" && from("Decimal")) {
        diagnostics.push(_invalid_cast_diagnostic(
            ast,
            expression,
            &value_type,
            cx.type_expansions,
            false,
        ));
        return unknown();
    }
    let result = _builtin_value_type(&target_name, value_type.nullability);
    if target_name != "Decimal" {
        return result;
    }
    note_declared_int(ast, node.value, value_types);
    let value_digits = _operand_digits(ast, &value_type, cx.type_expansions);
    let Some(digits) = digits else {
        return _with_digits(result, Digits(value_digits, value_type.digits.1));
    };
    if let Some(from) = value_digits
        && from.scale > digits.scale
    {
        let (precision, scale) = (digits.precision, digits.scale);
        // Each parameter's implicit cast has its own spelling and edit range.
        for (id, slots) in ast.argument_checks(Expr::CastExpr(expression)) {
            let Some(expression) = ast.cast::<CastExpr>(id) else {
                continue;
            };
            let node = ast.get(expression);
            let value = expression_text(ast, node.value, None);
            // A `def` argument stands where the call writes it, under no conversion of its own.
            let argument = slots
                .first()
                .filter(|_| node.span == *crate::py::span(ast, node.value.raw()));
            let written = value.as_deref().unwrap_or("x");
            let (code, subject, form) = match argument {
                Some(argument) => (
                    "PIE-S2395",
                    format!(
                        "Invalid argument for def {} at position {} ({}): it has {} decimal places \
                         and the parameter {scale}",
                        argument.function, argument.position, argument.parameter, from.scale
                    ),
                    format!("round({written}, {scale})"),
                ),
                None => (
                    "PIE-S2104",
                    format!(
                        "Invalid arguments for constructor Decimal: the value has {} decimal places \
                         and the type {scale}",
                        from.scale
                    ),
                    format!("Decimal(round({written}, {scale}), {precision}, {scale})"),
                ),
            };
            // The tree has the value of a top-level constant and not its name.
            let way = match value {
                Some(_) => format!("write {form}"),
                None => format!("round it to {scale} decimal places with round(...)"),
            };
            let refusal = Arc::new(Diagnostic::new(
                code,
                Severity::Error,
                format!("{subject}; {way}"),
                _span_location(&node.span),
                Some(PyStr::from(way)),
            ));
            diagnostics.push(
                match value.and(expression_text(ast, Expr::CastExpr(expression), None)) {
                    Some(read) => refusal.fixed(Fix {
                        title: format!("Write {form}"),
                        location: _span_location(&node.span),
                        text: form,
                        open: false,
                        read: Some(read),
                        also: Vec::new(),
                    }),
                    None => refusal,
                },
            );
        }
        return unknown();
    }
    _with_digits(
        result,
        Digits(
            Some(DecimalType {
                precision: digits.precision,
                scale: digits.scale,
            }),
            value_type.digits.1,
        ),
    )
}

/// py: `semantic/expressions.py:3575`
pub fn _binary_value_type(
    ast: &mut Ast,
    expression: Id<pietto_ast::ast_nodes::BinaryExpr>,
    cx: &Infer<'_>,
    value_types: &mut ValueTypes,
    diagnostics: &mut Diags,
) -> Arc<ValueType> {
    let operand_cx = cx.child();
    let node = ast.get(expression).clone();
    let whole = Expr::BinaryExpr(expression);
    let row_schema = cx.row_schema;
    let type_expansions = cx.type_expansions;
    let lets = cx.lets();
    let operator = node.operator.as_str();
    let start = diagnostics.len();
    let mut operand_types = [node.left, node.right]
        .map(|operand| _infer(ast, operand, &operand_cx, value_types, diagnostics, None));
    constants_follow(
        ast,
        &[node.left, node.right],
        &mut operand_types,
        value_types,
        type_expansions,
    );
    count_declared_ints(
        ast,
        &[node.left, node.right],
        &mut operand_types,
        value_types,
        type_expansions,
    );
    let [left_type, right_type] = operand_types;
    // The `+` hints point to `concat` where it is the builtin.
    let joins = !in_concat_file(cx.shadows, ast, expression.raw());
    // An operator reads a type alias as the type it expands to.
    let (mut result, mut expected) = resolved_binary_value_type(
        operator,
        &_canonical_value_type(ast, &left_type, type_expansions, false),
        &_canonical_value_type(ast, &right_type, type_expansions, false),
        joins,
        written_nonzero(ast, node.right),
    );
    let arithmetic = matches!(operator, "+" | "-" | "*" | "/" | "%");
    if matches!(operator, "and" | "or")
        && result.kind == ValueTypeKind::Unknown
        && expected.is_none()
        && [(node.left, &left_type), (node.right, &right_type)]
            .iter()
            .any(|(operand, operand_type)| {
                _not_bool_condition(
                    ast,
                    cx.shadows,
                    *operand,
                    operand_type,
                    row_schema,
                    lets,
                    type_expansions,
                )
            })
        && !unknown_explained(
            ast,
            whole,
            slice(diagnostics, start, usize::MAX),
            row_schema,
            cx.bare_value_expressions,
        )
    {
        // Each operand is a condition, which an operand of unknown type
        // without an error of its own leaves to be checked.
        expected = Some("Bool operands".to_owned());
    } else if arithmetic && result.kind == ValueTypeKind::Unknown && expected.is_none() {
        // A null operand takes the other's type, which the operator must take;
        // the result, always null, is then of the operator's result type over
        // two operands of that type, unless an operand's own error, such as a
        // `let:` name that is an unknown field where it is read, explains it.
        let mut broke = false;
        for (null, other_type) in [(node.left, &right_type), (node.right, &left_type)] {
            if other_type.kind == ValueTypeKind::Known
                && _reads_null_literal(ast, &[null], row_schema, lets, false)
            {
                let canonical = _canonical_value_type(ast, other_type, type_expansions, false);
                let (typed, problem) =
                    resolved_binary_value_type(operator, &canonical, &canonical, joins, false);
                expected = problem;
                if expected.is_none() && !_has_error(slice(diagnostics, start, usize::MAX)) {
                    if typed.kind == ValueTypeKind::Known {
                        result = Arc::new(ValueType {
                            nullability: EffectiveNullability::Nullable,
                            ..(*typed).clone()
                        });
                        // The null is of the type it takes, as SQL types it.
                        value_types.insert(
                            null,
                            _contextual_null_literal_type(&NullType::Resolved(
                                canonical.resolved_type.clone(),
                            )),
                        );
                    } else if _of_numbers(
                        ast,
                        &[canonical.clone(), canonical.clone()],
                        type_expansions,
                        operator == "/",
                    ) {
                        result = _UNKNOWN_NUMBER.clone();
                    }
                }
                broke = true;
                break;
            }
        }
        if !broke {
            // An operand that is a number of unknown type (`_UNKNOWN_NUMBER`).
            expected = _number_misfit(
                ast,
                &|types: &[Arc<ValueType>]| {
                    resolved_binary_value_type(operator, &types[0], &types[1], joins, false).1
                },
                &[left_type.clone(), right_type.clone()],
                type_expansions,
            );
            if expected.as_deref() == Some(_TEXT_INT_JOIN) {
                // Such a number is no Int, which `Text(n)` alone takes.
                expected = Some(_TEXT_JOIN.to_owned());
            }
            if expected.is_none()
                && _of_numbers(
                    ast,
                    &[left_type.clone(), right_type.clone()],
                    type_expansions,
                    operator == "/",
                )
            {
                result = _UNKNOWN_NUMBER.clone();
            }
        }
    }
    if expected.is_some()
        && arithmetic
        && let Some(null_number) = _null_number_type(
            ast,
            &[node.left, node.right],
            &[left_type.clone(), right_type.clone()],
            row_schema,
            cx.bare_value_expressions,
            type_expansions,
            operator == "%",
            None,
        )
    {
        result = null_number;
        expected = None;
    }
    if let Some(expected) = expected {
        let canonical = |value_type: &Arc<ValueType>| {
            _canonical_value_type(ast, value_type, type_expansions, false)
        };
        let operand_types = [&left_type, &right_type].map(canonical);
        let [left, right] = [&operand_types[0], &operand_types[1]]
            .map(|operand| builtin_name(operand).unwrap_or_default());
        // `%` of a Date or a Timestamp keeps the rule of `%`.
        let temporal = (expected == "numeric operands"
            || [left, right]
                .iter()
                .any(|name| matches!(*name, "Duration" | "Instant")))
        .then(|| times::refusal(operator, left, right))
        .flatten()
        .filter(|_| arithmetic);
        diagnostics.push(match temporal {
            // The canonical names, which a project's operands also have.
            _ if [_DECIMAL_FLOAT, _DECIMAL_FLOAT_QUOTIENT].contains(&expected.as_str()) => {
                decimal_beside_float_diagnostic(
                    ast,
                    whole,
                    &[
                        (node.left, canonical(&left_type)),
                        (node.right, canonical(&right_type)),
                    ],
                )
            }
            Some((rule, hint)) => _ruled_operands_diagnostic(ast, whole, &rule, hint),
            _ => {
                let way = match operator {
                    "and" | "or" => junction_way(
                        ast,
                        operator,
                        [(node.left, &left_type), (node.right, &right_type)],
                        type_expansions,
                    ),
                    "*" if joins => {
                        repeated_text_way(ast, [(node.left, left), (node.right, right)])
                    }
                    _ => None,
                };
                with_way(
                    _invalid_operator_operands_diagnostic(ast, whole, &expected),
                    way,
                )
            }
        });
    }
    if _is_builtin(&result, "Date")
        && ![(node.left, &left_type), (node.right, &right_type)]
            .iter()
            .any(|(operand, operand_type)| {
                _is_canonical_builtin(ast, operand_type, "Duration", type_expansions)
                    && times::whole_days(ast, *operand, lets)
            })
    {
        diagnostics.push(_ruled_operands_diagnostic(
            ast,
            whole,
            times::DATE_RULE,
            times::DATE_HINT,
        ));
        return unknown();
    }
    if _is_builtin(&result, "Decimal") {
        // A null operand adds no digit.
        let digits = |operand: Expr, operand_type: &ValueType| {
            if operand_type.kind == ValueTypeKind::Unknown {
                return _reads_null_literal(ast, &[operand], row_schema, lets, false)
                    .then_some(decimal_types::NULL);
            }
            _operand_digits(ast, operand_type, type_expansions)
        };
        let typed = digits(node.left, &left_type)
            .zip(digits(node.right, &right_type))
            .and_then(|(left, right)| decimal_quotients::arithmetic(operator, left, right));
        let digits = match typed.transpose() {
            Ok(typed) => typed.map(|typed| typed.digits),
            Err(fine) => {
                diagnostics.extend(_too_fine_diagnostic(
                    ast,
                    whole,
                    fine,
                    None,
                    type_expansions,
                ));
                // It adds no digit, as a None, so that nothing refuses what reads it again.
                Some(decimal_types::NULL)
            }
        };
        let parts = [left_type.digits, right_type.digits];
        return _with_digits(result, Digits::of(digits, &parts, operator == "/"));
    }
    result
}

/// [`decimal_beside_float_diagnostic`] of a choice between `operands`; None where no Decimal
/// stands beside a Float.
fn decimal_beside_float(
    ast: &Ast,
    whole: Expr,
    operands: &[Expr],
    operand_types: &[Arc<ValueType>],
    type_expansions: Option<&TypeExpansions>,
) -> Option<Arc<Diagnostic>> {
    let typed: Vec<_> = (operands.iter().copied())
        .zip(
            (operand_types.iter())
                .map(|found| _canonical_value_type(ast, found, type_expansions, true)),
        )
        .collect();
    ["Decimal", "Float"]
        .iter()
        .all(|name| typed.iter().any(|(_, found)| _is_builtin(found, name)))
        .then(|| decimal_beside_float_diagnostic(ast, whole, &typed))
}

/// PIE-S2105 for a Decimal beside a Float in `whole`, an operation or a choice between values: no
/// value converts by itself. It names the Decimal and the form with `Float(...)`, also where a
/// dotted literal made an `Int` a Decimal.
pub fn decimal_beside_float_diagnostic(
    ast: &Ast,
    whole: Expr,
    operands: &[(Expr, Arc<ValueType>)],
) -> Arc<Diagnostic> {
    let of = |name| {
        (operands.iter())
            .find(|(_, operand_type)| _is_builtin(operand_type, name))
            .map(|(operand, _)| *operand)
    };
    let (Some(decimal), Some(float)) = (of("Decimal"), of("Float")) else {
        unreachable!("a Decimal beside a Float")
    };
    let text = |expression| expression_text(ast, expression, None);
    let converted = expression_text(ast, decimal, Some(decimal));
    // An `Int` name has any value, so `Float(...)` around the calculation would round it first.
    let named = divides_by_int_name(ast, decimal);
    let form = if named {
        None
    } else if let Expr::BinaryExpr(_) = whole {
        expression_text(ast, whole, Some(decimal))
    } else {
        (converted.as_ref().zip(text(decimal)))
            .map(|(converted, written)| format!("{converted} for {written}"))
    };
    let hint = match &form {
        Some(form) => format!("write {form}"),
        None if named => {
            "make the Int name in it a Float, as in n: Float = 9 or 5.0 / Float(n)".to_owned()
        }
        None => "convert the Decimal with Float(...)".to_owned(),
    };
    let mut names: Vec<&str> = Vec::new();
    for (_, operand_type) in operands {
        let name = operand_type.resolved_type.name.as_str();
        if matches!(name, "Decimal" | "Float") && !names.contains(&name) {
            names.push(name);
        }
    }
    let rule = match (dotted_literal(ast, decimal), text(decimal), text(float)) {
        (Some(literal), Some(decimal), Some(float)) => format!(
            "`{decimal}` is an exact Decimal because `{literal}` is an exact decimal; it does not \
             mix with the Float `{float}`"
        ),
        _ if let Expr::BinaryExpr(id) = whole => {
            let rule = match ast.get(id).operator.as_str() {
                "/" | "%" => _DECIMAL_FLOAT_QUOTIENT,
                _ => _DECIMAL_FLOAT,
            };
            format!("{rule}, here {}", names.join(" and "))
        }
        _ => format!(
            "a Decimal does not mix with a Float, here {}",
            names.join(" and ")
        ),
    };
    let refusal = _ruled_operands_diagnostic(ast, whole, &rule, &hint);
    let (parent, part) = converted_part(ast, whole, decimal);
    match form.zip(expression_text(ast, part, Some(part))) {
        Some((form, text)) => {
            with_operand_fix(ast, refusal, format!("Write {form}"), (parent, part), text)
        }
        None => refusal,
    }
}

/// The dotted literal that alone makes `expression` a Decimal: every other value it reads beside
/// that literal is an `Int` name.
fn dotted_literal(ast: &Ast, expression: Expr) -> Option<String> {
    let Expr::BinaryExpr(id) = expression else {
        return None;
    };
    let node = ast.get(id);
    let (literal, other) = match (
        constant_value(ast, node.left),
        constant_value(ast, node.right),
    ) {
        (Some(_), None) => (node.left, node.right),
        (None, Some(_)) => (node.right, node.left),
        _ => return None,
    };
    let whole = constant_value(ast, literal)?.is_integer();
    if whole {
        dotted_literal(ast, other)
    } else {
        expression_text(ast, literal, None)
    }
}

/// What the author wrote where `expression` is a column or a value that a pass put there.
pub(crate) fn as_written(ast: &Ast, mut expression: Expr) -> Expr {
    while let Some(written) = (ast.written(expression.raw())).and_then(|raw| Expr::of(ast, raw)) {
        expression = written;
    }
    expression
}

/// [`as_written`], and `o.f` for the field that a generator over the group reads so. Outside the
/// generator the bare name reads it.
pub(crate) fn as_read(ast: &Ast, expression: Expr) -> Expr {
    let written = as_written(ast, expression);
    let member = ast.member(written.raw()).and_then(|raw| Expr::of(ast, raw));
    member.unwrap_or(written)
}

/// `expression` as Pietto source, `floated` within it converted with `Float(...)`: a number
/// constant beside it is a Float then, so only the other operand is converted. None for a form
/// that a message does not repeat: a long or an inlined one.
#[must_use]
pub fn expression_text(ast: &Ast, expression: Expr, floated: Option<Expr>) -> Option<String> {
    let (text, _) = form_text(ast, expression, floated, true)?;
    (text.chars().count() <= 80).then_some(text)
}

/// The text of [`expression_text`], and how tightly its operator binds. With `members` the text
/// stands where `expression` does, in its generator.
fn form_text(
    ast: &Ast,
    expression: Expr,
    floated: Option<Expr>,
    members: bool,
) -> Option<(String, u8)> {
    const WHOLE: u8 = 9;
    if !ast.inlined_arguments(expression).is_empty() {
        return None;
    }
    let binds = |operator: &str| match operator {
        "+" | "-" => Some(1),
        "*" | "/" | "%" => Some(2),
        _ => None,
    };
    let operand = |operand, floated, least: u8| {
        let (text, bound) = form_text(ast, operand, floated, members)?;
        Some(if bound < least {
            format!("({text})")
        } else {
            text
        })
    };
    if floated == Some(expression) {
        if let Expr::BinaryExpr(id) = expression {
            let node = ast.get(id);
            let free = |operand| free_constant(ast, operand).is_some();
            let (left, right) = match (free(node.left), free(node.right)) {
                (true, false) => (None, Some(node.right)),
                (false, true) => (Some(node.left), None),
                _ => {
                    return Some((
                        format!("Float({})", form_text(ast, expression, None, members)?.0),
                        WHOLE,
                    ));
                }
            };
            let bound = binds(&node.operator)?;
            let left = operand(node.left, left, bound)?;
            let right = operand(node.right, right, bound + 1)?;
            return Some((format!("{left} {} {right}", node.operator), bound));
        }
        if let Expr::CastExpr(id) = expression
            && ast.get(ast.get(id).target).name == "Decimal"
            && free_constant(ast, ast.get(id).value).is_some()
        {
            return form_text(ast, ast.get(id).value, None, members)
                .filter(|_| span_of(ast, expression) != span_of(ast, ast.get(id).value));
        }
        return Some((
            format!("Float({})", form_text(ast, expression, None, members)?.0),
            WHOLE,
        ));
    }
    match expression {
        _ if ast.written(expression.raw()).is_some() => {
            form_text(ast, as_written(ast, expression), floated, members)
        }
        _ if members && as_read(ast, expression) != expression => {
            form_text(ast, as_read(ast, expression), floated, members)
        }
        Expr::NameExpr(id) => Some((ast.get(id).name.clone(), WHOLE)),
        Expr::DottedNameExpr(id) => Some((ast.get(id).parts.join("."), WHOLE)),
        Expr::LiteralExpr(id)
            if !(ast.literal_origin(id.raw())).is_some_and(LiteralOrigin::is_constant) =>
        {
            match &ast.get(id).value {
                LiteralValue::Int(value) => Some((value.decimal_unlimited(), WHOLE)),
                LiteralValue::Decimal(value) => Some((value.format_f(), WHOLE)),
                LiteralValue::Float(value) => Some((format!("Float({value})"), WHOLE)),
                _ => None,
            }
        }
        Expr::UnaryExpr(id) if matches!(ast.get(id).operator.as_str(), "+" | "-") => {
            let node = ast.get(id);
            // `--x` has the warning PIE-P1009.
            let operand = operand(node.operand, floated, 4)?;
            Some((format!("{}{operand}", node.operator), 3))
        }
        Expr::BinaryExpr(id) => {
            let node = ast.get(id);
            let bound = binds(&node.operator)?;
            let left = operand(node.left, floated, bound)?;
            let right = operand(node.right, floated, bound + 1)?;
            Some((format!("{left} {} {right}", node.operator), bound))
        }
        Expr::CastExpr(id) => {
            let node = ast.get(id);
            if span_of(ast, expression) == span_of(ast, node.value) {
                return None;
            }
            let target = ast.get(node.target);
            let mut arguments = vec![form_text(ast, node.value, floated, members)?.0];
            arguments.extend(
                (target.arguments.iter()).map(|&argument| _type_argument_text(ast, argument)),
            );
            Some((format!("{}({})", target.name, arguments.join(", ")), WHOLE))
        }
        Expr::CallExpr(id) if ast.get(id).aggregate_order_by.is_empty() => {
            // A pass writes the generator of a `sum` over JOIN rows as an argument.
            let members = members && !aggregates_rows(ast, expression);
            let arguments: Option<Vec<String>> = (ast.get(id).arguments.iter())
                .map(|&argument| Some(form_text(ast, argument, floated, members)?.0))
                .collect();
            Some((
                format!("{}({})", _callee_name(ast, id), arguments?.join(", ")),
                WHOLE,
            ))
        }
        _ => None,
    }
}

/// py: `semantic/expressions.py:3724`
#[must_use]
pub fn _canonical_value_type(
    ast: &Ast,
    value_type: &Arc<ValueType>,
    type_expansions: Option<&TypeExpansions>,
    enum_: bool,
) -> Arc<ValueType> {
    if value_type.kind != ValueTypeKind::Known
        || value_type.resolved_type.kind != TypeKind::TypeAlias
    {
        return value_type.clone();
    }
    let Some(canonical) = _canonical_resolved_type(ast, value_type, type_expansions) else {
        return value_type.clone();
    };
    if !(canonical.kind == TypeKind::Builtin || (enum_ && canonical.kind == TypeKind::Enum)) {
        return value_type.clone();
    }
    Arc::new(ValueType {
        resolved_type: canonical,
        nullability: value_type.nullability,
        kind: ValueTypeKind::Known,
        digits: value_type.digits,
    })
}

/// py: `semantic/expressions.py:3749`. The value is None only where an operand is, except that a
/// `/` or `%` may be None by any divisor that is not a `written_nonzero` (`nonzero`).
#[must_use]
pub fn resolved_binary_value_type(
    operator: &str,
    left_type: &ValueType,
    right_type: &ValueType,
    joins: bool,
    nonzero: bool,
) -> (Arc<ValueType>, Option<String>) {
    if left_type.kind == ValueTypeKind::Unknown || right_type.kind == ValueTypeKind::Unknown {
        return (unknown(), None);
    }
    let refused = |expected: &str| (unknown(), Some(expected.to_owned()));
    let nullability = match _join_nullability(&[left_type.nullability, right_type.nullability]) {
        EffectiveNullability::NonNull if matches!(operator, "/" | "%") && !nonzero => {
            EffectiveNullability::Nullable
        }
        joined => joined,
    };
    let typed = |name: &str| (_builtin_value_type(name, nullability), None);
    if let [Some(left), Some(right)] = [left_type, right_type].map(builtin_name)
        && let Some(name) = times::arithmetic(operator, left, right)
    {
        return typed(name);
    }
    if operator == "/" {
        // SQL division: Int / Int is Int, truncated toward zero, and a Float
        // operand gives Float. A Decimal divides, and is divided by, a Decimal
        // or an Int; every other known operand type is not numeric.
        if _is_numeric(left_type) && _is_numeric(right_type) {
            let float = _is_builtin(left_type, "Float") || _is_builtin(right_type, "Float");
            return typed(if float { "Float" } else { "Int" });
        }
        if ![left_type, right_type]
            .iter()
            .all(|value_type| _is_numeric(value_type) || _is_builtin(value_type, "Decimal"))
        {
            return refused("numeric operands");
        }
        if _is_decimal_float_pair(left_type, right_type) {
            return refused(_DECIMAL_FLOAT_QUOTIENT);
        }
        return typed("Decimal");
    }
    if matches!(operator, "and" | "or") {
        if _is_builtin(left_type, "Bool") && _is_builtin(right_type, "Bool") {
            return typed("Bool");
        }
        return refused("Bool operands");
    }
    if operator == "%" {
        if _is_builtin(left_type, "Int") && _is_builtin(right_type, "Int") {
            return typed("Int");
        }
        if _is_builtin(left_type, "Float") && _is_builtin(right_type, "Float") {
            return typed("Float");
        }
        if _is_decimal_float_pair(left_type, right_type) {
            return refused(_DECIMAL_FLOAT_QUOTIENT);
        }
        if [left_type, right_type].iter().all(|value_type| {
            ["Int", "Decimal"]
                .iter()
                .any(|name| _is_builtin(value_type, name))
        }) {
            return typed("Decimal");
        }
        return refused("Int operands");
    }
    if matches!(operator, "+" | "-" | "*") {
        if let Some(name) = _binary_arithmetic_result_type(operator, left_type, right_type) {
            return typed(name);
        }
        if operator == "+" && _is_builtin(left_type, "Text") {
            return refused(_text_plus_expected(right_type, joins));
        }
        if operator == "+" && _is_builtin(right_type, "Text") {
            return refused(_text_plus_expected(left_type, joins));
        }
        if _is_decimal_float_pair(left_type, right_type) {
            return refused(_DECIMAL_FLOAT);
        }
        return refused("numeric operands");
    }
    (unknown(), None)
}

/// py: `semantic/expressions.py:3807`
pub const _DECIMAL_FLOAT: &str = "a Decimal does not mix with a Float in `+`, `-` or `*`";
/// The same rule of the two operators that divide.
pub const _DECIMAL_FLOAT_QUOTIENT: &str = "a Decimal does not mix with a Float in `/` or `%`";
/// py: `semantic/expressions.py:3810`
pub const _TEXT_JOIN: &str = "numeric operands; use `concat(...)` to join Text values";
/// py: `semantic/expressions.py:3811`
pub const _TEXT_INT_JOIN: &str =
    "numeric operands; use `concat(...)` with `Text(n)` to join Text values";

/// py: `semantic/expressions.py:3816`
#[must_use]
pub fn _text_plus_expected(partner: &ValueType, joins: bool) -> &'static str {
    if !joins {
        return "numeric operands; string concatenation is not supported yet";
    }
    if _is_builtin(partner, "Text") {
        return _TEXT_JOIN;
    }
    if _is_builtin(partner, "Int") {
        return _TEXT_INT_JOIN;
    }
    "numeric operands"
}

/// py: `semantic/expressions.py:3832`
pub const _COMPARISON_FAMILIES: &[(&str, &str)] = &[
    ("Int", "numeric"),
    ("Float", "numeric"),
    ("Decimal", "numeric"),
    ("Text", "text"),
    ("Bool", "boolean"),
    ("Date", "temporal"),
    ("Timestamp", "temporal"),
    ("Duration", "duration"),
    ("Instant", "instant"),
    ("UUID", "identifier"),
    ("Bytes", "binary"),
    ("Json", "json"),
];
/// py: `semantic/expressions.py:3846`
pub const _TEXT_CONSTANT_FAMILIES: &[&str] = &["temporal", "identifier", "binary", "json"];

/// A comparison family (`_comparison_family`): a builtin family name, or an enum or shape
/// declaration of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Family {
    Builtin(&'static str),
    Declared(TypeKind, Option<NodeId>),
}

/// py: `semantic/expressions.py:3849` — `literals` holds each operand's literal value
/// (`comparison_literals`), None for an operand that is not a literal.
#[must_use]
pub fn resolved_comparison_value_type(
    ast: &Ast,
    left_type: &ValueType,
    right_type: &ValueType,
    type_expansions: Option<&TypeExpansions>,
    literals: Option<&[Option<LiteralValue>; 2]>,
) -> (Arc<ValueType>, Option<&'static str>) {
    let resolved = [
        _comparison_resolved_type(ast, left_type, type_expansions),
        _comparison_resolved_type(ast, right_type, type_expansions),
    ];
    let families = [
        _comparison_family(resolved[0].as_deref()),
        _comparison_family(resolved[1].as_deref()),
    ];
    if families.iter().any(Option::is_none)
        || families[0] == families[1]
        || families.iter().enumerate().any(|(position, family)| {
            *family == Some(Family::Builtin("text"))
                && _text_compares_with(
                    ast,
                    resolved[1 - position]
                        .as_deref()
                        .expect("a family has a type"),
                    literals.and_then(|literals| literals[position].as_ref()),
                    literals.is_some(),
                )
        })
    {
        return (
            _builtin_value_type(
                "Bool",
                _join_nullability(&[left_type.nullability, right_type.nullability]),
            ),
            None,
        );
    }
    (unknown(), Some("comparable operands"))
}

/// PIE-S2105 for two operands that do not compare: a text that is [`misspelled`], or
/// [`comparison_refusal`].
#[must_use]
pub fn comparison_diagnostic(
    ast: &Ast,
    expression: Expr,
    problem: &str,
    operands: [&Arc<ValueType>; 2],
    literals: &[Option<LiteralValue>; 2],
    type_expansions: Option<&TypeExpansions>,
) -> Arc<Diagnostic> {
    if let Some(problem) = misspelled(ast, &operands.map(Arc::clone), literals, type_expansions) {
        return _operator_operands_diagnostic(ast, expression, &problem, None);
    }
    let (rule, hint) = comparison_refusal(ast, problem, operands, literals, type_expansions);
    _ruled_operands_diagnostic(ast, expression, &rule, hint)
}

/// What is wrong with the first of `literals` that writes a day no month has beside a Date or a
/// Timestamp among `types`, or that is no UUID beside one.
pub(crate) fn misspelled(
    ast: &Ast,
    types: &[Arc<ValueType>],
    literals: &[Option<LiteralValue>],
    type_expansions: Option<&TypeExpansions>,
) -> Option<String> {
    let wrong = types.iter().find_map(|value_type| {
        misspelling(_comparison_resolved_type(ast, value_type, type_expansions).as_deref())
    })?;
    (literals.iter()).find_map(|literal| wrong(literal_text(literal.as_ref())?))
}

/// What tells of a text beside a value of the type `other` why it spells no value of that type.
fn misspelling(other: Option<&ResolvedType>) -> Option<fn(&str) -> Option<String>> {
    match _comparison_family(other)? {
        Family::Builtin("temporal") => Some(times::missing_day),
        Family::Builtin("identifier") => Some(constants::no_uuid),
        _ => None,
    }
}

/// PIE-S2105's detail for two operands that do not compare (`problem`), with both types, and
/// the way, also its suggestion: a literal takes the other operand's type, except beside a
/// shape, which has no literal; two reads need one type.
#[must_use]
pub fn comparison_refusal(
    ast: &Ast,
    problem: &str,
    operands: [&Arc<ValueType>; 2],
    literals: &[Option<LiteralValue>; 2],
    type_expansions: Option<&TypeExpansions>,
) -> (String, &'static str) {
    let [left_type, right_type] = operands;
    let other = match literals {
        [Some(_), None] => Some(right_type),
        [None, Some(_)] => Some(left_type),
        _ => None,
    }
    .filter(|value_type| {
        _comparison_resolved_type(ast, value_type, type_expansions)
            .is_none_or(|resolved| resolved.kind != TypeKind::Shape)
    })
    .map(|value_type| _canonical_value_type(ast, value_type, type_expansions, false));
    let names = [left_type, right_type]
        .map(|operand| _canonical_value_type(ast, operand, type_expansions, false));
    let time = times::comparison_hint(
        builtin_name(&names[0]).unwrap_or_default(),
        builtin_name(&names[1]).unwrap_or_default(),
    );
    let hint = match other {
        _ if let Some(time) = time => time,
        Some(other) if _is_builtin(&other, "Text") => {
            "compare a Text with a Text, such as a quoted literal"
        }
        Some(other) if _is_numeric(&other) || _is_builtin(&other, "Decimal") => {
            "compare a number with a number, such as an unquoted literal"
        }
        Some(_) => "write the literal in the other operand's type",
        None => "compare two values of one type; in a JOIN `on`, match keys of one type",
    };
    (
        // Canonical names, an enum's for an alias of it: a project's operands have no alias names.
        format!(
            "expected {problem}, got {} and {}",
            _canonical_value_type(ast, left_type, type_expansions, true)
                .resolved_type
                .name,
            _canonical_value_type(ast, right_type, type_expansions, true)
                .resolved_type
                .name
        ),
        hint,
    )
}

/// py: `semantic/expressions.py:3884`
#[must_use]
pub fn comparison_literals(
    ast: &Ast,
    left: Expr,
    right: Expr,
    row_schema: &RowSchema,
    lets: Option<&NameExprs>,
) -> [Option<LiteralValue>; 2] {
    [
        _comparison_literal(ast, left, row_schema, lets),
        _comparison_literal(ast, right, row_schema, lets),
    ]
}

/// py: `semantic/expressions.py:3899` (a literal `None` value is `Some(LiteralValue::None)`)
#[must_use]
pub fn _comparison_literal(
    ast: &Ast,
    operand: Expr,
    row_schema: &RowSchema,
    lets: Option<&NameExprs>,
) -> Option<LiteralValue> {
    match let_value(ast, operand, row_schema, lets) {
        Expr::LiteralExpr(id) => Some(ast.get(id).value.clone()),
        _ => None,
    }
}

fn literal_text(literal: Option<&LiteralValue>) -> Option<&str> {
    match literal {
        Some(LiteralValue::Str(text)) => Some(text),
        _ => None,
    }
}

/// py: `semantic/expressions.py:3908`
#[must_use]
pub fn _operands_do_not_compare(
    ast: &Ast,
    operands: &[(Expr, Arc<ValueType>)],
    row_schema: &RowSchema,
    lets: Option<&NameExprs>,
    type_expansions: Option<&TypeExpansions>,
) -> bool {
    let mut seen: IndexMap<
        Family,
        IndexMap<Option<String>, (Arc<ValueType>, Option<LiteralValue>)>,
    > = IndexMap::new();
    for (operand, operand_type) in operands {
        let Some(family) = _comparison_family(
            _comparison_resolved_type(ast, operand_type, type_expansions).as_deref(),
        ) else {
            continue;
        };
        let literal = _comparison_literal(ast, *operand, row_schema, lets);
        let key = if family == Family::Builtin("text") {
            literal_text(literal.as_ref()).map(str::to_owned)
        } else {
            None
        };
        if seen
            .get(&family)
            .is_some_and(|keys| keys.contains_key(&key))
        {
            continue;
        }
        let refused = seen
            .iter()
            .filter(|(other_family, _)| **other_family != family)
            .flat_map(|(_, other_keys)| other_keys.values())
            .any(|(other_type, other_literal)| {
                resolved_comparison_value_type(
                    ast,
                    operand_type,
                    other_type,
                    type_expansions,
                    Some(&[literal.clone(), other_literal.clone()]),
                )
                .1
                .is_some()
            });
        if refused {
            return true;
        }
        seen.entry(family)
            .or_default()
            .insert(key, (operand_type.clone(), literal));
    }
    false
}

/// py: `semantic/expressions.py:3949`
#[must_use]
pub fn _text_compares_with(
    ast: &Ast,
    other: &ResolvedType,
    literal: Option<&LiteralValue>,
    checked: bool,
) -> bool {
    if _comparison_family(Some(other)).is_some_and(
        |family| matches!(family, Family::Builtin(name) if _TEXT_CONSTANT_FAMILIES.contains(&name)),
    ) {
        return !checked
            || literal_text(literal).is_some_and(|text| {
                misspelling(Some(other)).is_none_or(|wrong| wrong(text).is_none())
            });
    }
    other.kind == TypeKind::Enum
        && (!checked
            || literal_text(literal).is_some_and(|text| {
                other
                    .definition
                    .and_then(|definition| ast.cast::<pietto_ast::ast_nodes::EnumDef>(definition))
                    .is_some_and(|definition| {
                        ast.get(definition)
                            .members
                            .iter()
                            .any(|member| member == text)
                    })
            }))
}

/// py: `semantic/expressions.py:3965`
#[must_use]
pub fn _ends_in_unpaired_like_escape(ast: &Ast, pattern: Expr) -> bool {
    let Expr::LiteralExpr(id) = pattern else {
        return false;
    };
    let LiteralValue::Str(text) = &ast.get(id).value else {
        return false;
    };
    let trailing = text.chars().rev().take_while(|&c| c == '!').count();
    trailing % 2 == 1
}

/// py: `semantic/expressions.py:3976`
#[must_use]
pub fn resolved_like_value_type(
    left_type: &ValueType,
    right_type: &ValueType,
) -> (Arc<ValueType>, Option<&'static str>) {
    if left_type.kind == ValueTypeKind::Unknown || right_type.kind == ValueTypeKind::Unknown {
        return (unknown(), None);
    }
    if !(_is_builtin(left_type, "Text") && _is_builtin(right_type, "Text")) {
        return (unknown(), Some("Text operands"));
    }
    (
        _builtin_value_type(
            "Bool",
            _join_nullability(&[left_type.nullability, right_type.nullability]),
        ),
        None,
    )
}

/// py: `semantic/expressions.py:3995`
#[must_use]
pub fn _canonical_resolved_type(
    ast: &Ast,
    value_type: &ValueType,
    type_expansions: Option<&TypeExpansions>,
) -> Option<Arc<ResolvedType>> {
    if value_type.kind == ValueTypeKind::Unknown {
        return None;
    }
    let resolved = &value_type.resolved_type;
    if resolved.kind != TypeKind::TypeAlias {
        return Some(resolved.clone());
    }
    let definition = resolved
        .definition
        .and_then(|definition| ast.cast::<TypeDef>(definition))?;
    type_expansions?.get(&ast.get(definition).base).cloned()
}

/// py: `semantic/expressions.py:4009`
#[must_use]
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
pub fn _shared_canonical_type(
    ast: &Ast,
    value_types: &[Arc<ValueType>],
    type_expansions: Option<&TypeExpansions>,
) -> Option<Arc<ResolvedType>> {
    let (first, others) = value_types.split_first()?;
    let canonical = _canonical_resolved_type(ast, first, type_expansions)?;
    for other in others {
        if _canonical_resolved_type(ast, other, type_expansions)? != canonical {
            return None;
        }
    }
    Some(canonical)
}

/// py: `semantic/expressions.py:4032`
#[must_use]
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
pub fn _membership_canonical_type(
    ast: &Ast,
    value_types: &[Arc<ValueType>],
    type_expansions: Option<&TypeExpansions>,
) -> Option<Arc<ResolvedType>> {
    if let Some(shared) = _shared_canonical_type(ast, value_types, type_expansions) {
        return Some(shared);
    }
    let (mut integer, mut decimal) = (false, false);
    for value in value_types {
        let ty = _canonical_resolved_type(ast, value, type_expansions)?;
        match (ty.kind, ty.name.as_str()) {
            (TypeKind::Builtin, "Int") => integer = true,
            (TypeKind::Builtin, "Decimal") => decimal = true,
            _ => return None,
        }
    }
    if integer && decimal {
        return Some(Arc::new(ResolvedType {
            name: "Decimal".to_owned(),
            kind: TypeKind::Builtin,
            definition: None,
        }));
    }
    None
}

/// py: `semantic/expressions.py:4060`
#[must_use]
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
pub fn _membership_text_literal_types(
    ast: &Ast,
    literals: &[Option<LiteralValue>],
    value_types: &[Arc<ValueType>],
    type_expansions: Option<&TypeExpansions>,
) -> Vec<Arc<ValueType>> {
    let target = value_types.iter().find_map(|value| {
        let resolved = _comparison_resolved_type(ast, value, type_expansions)?;
        let accepts_text = resolved.kind == TypeKind::Enum
            || _comparison_family(Some(&resolved)).is_some_and(|family| {
                matches!(family, Family::Builtin(name) if _TEXT_CONSTANT_FAMILIES.contains(&name))
            });
        accepts_text.then_some((value, resolved))
    });
    let Some((target, resolved)) = target else {
        return value_types.to_vec();
    };
    assert_eq!(
        literals.len(),
        value_types.len(),
        "zip() arguments differ in length"
    );
    literals
        .iter()
        .zip(value_types)
        .map(|(literal, value_type)| {
            if _is_canonical_builtin(ast, value_type, "Text", type_expansions)
                && _text_compares_with(ast, &resolved, literal.as_ref(), true)
            {
                Arc::new(ValueType {
                    resolved_type: target.resolved_type.clone(),
                    nullability: value_type.nullability,
                    kind: ValueTypeKind::Known,
                    digits: value_type.digits,
                })
            } else {
                value_type.clone()
            }
        })
        .collect()
}

/// py: `semantic/expressions.py:4098`
#[must_use]
pub fn _join_nullability(nullabilities: &[EffectiveNullability]) -> EffectiveNullability {
    joined_nullability(nullabilities.iter().copied())
}

fn argument_nullability(arguments: &[Arc<ValueType>]) -> EffectiveNullability {
    joined_nullability(arguments.iter().map(|item| item.nullability))
}

fn joined_nullability(values: impl Iterator<Item = EffectiveNullability>) -> EffectiveNullability {
    let mut result = EffectiveNullability::NonNull;
    for value in values {
        match value {
            EffectiveNullability::Nullable => return EffectiveNullability::Nullable,
            EffectiveNullability::Unknown => result = EffectiveNullability::Unknown,
            EffectiveNullability::NonNull => {}
        }
    }
    result
}

/// py: `semantic/expressions.py:4108`
#[must_use]
pub fn _comparison_resolved_type(
    ast: &Ast,
    value_type: &ValueType,
    type_expansions: Option<&TypeExpansions>,
) -> Option<Arc<ResolvedType>> {
    if value_type.kind != ValueTypeKind::Known {
        return None;
    }
    let resolved_type = &value_type.resolved_type;
    if let Some(type_expansions) = type_expansions
        && resolved_type.kind == TypeKind::TypeAlias
    {
        // Single-file row fields keep alias names; compare the canonical expansion.
        let definition = resolved_type
            .definition
            .and_then(|definition| ast.cast::<TypeDef>(definition))
            .expect("AssertionError: a type alias names its TypeDef");
        return Some(type_expansions[&ast.get(definition).base].clone());
    }
    Some(resolved_type.clone())
}

/// py: `semantic/expressions.py:4123`
#[must_use]
pub fn _comparison_family(resolved_type: Option<&ResolvedType>) -> Option<Family> {
    let resolved_type = resolved_type?;
    if matches!(resolved_type.kind, TypeKind::Enum | TypeKind::Shape) {
        return Some(Family::Declared(
            resolved_type.kind,
            resolved_type.definition,
        ));
    }
    if resolved_type.kind != TypeKind::Builtin {
        return None;
    }
    _COMPARISON_FAMILIES
        .iter()
        .find(|(name, _)| *name == resolved_type.name)
        .map(|&(_, family)| Family::Builtin(family))
}

/// py: `semantic/expressions.py:4133`
pub fn _between_value_type(
    ast: &mut Ast,
    expression: Id<BetweenExpr>,
    cx: &Infer<'_>,
    value_types: &mut ValueTypes,
    diagnostics: &mut Diags,
) -> Arc<ValueType> {
    let operand_cx = cx.child();
    let node = ast.get(expression).clone();
    let whole = Expr::BetweenExpr(expression);
    let row_schema = cx.row_schema;
    let lets = cx.lets();
    let operands = [node.value, node.lower, node.upper];
    let mut child_types =
        operands.map(|child| _infer(ast, child, &operand_cx, value_types, diagnostics, None));
    chain_constants_follow(
        ast,
        &operands,
        &mut child_types,
        value_types,
        cx.type_expansions,
    );
    // `value >= lower and value <= upper` is always NULL when both comparisons
    // read the null literal; one null bound is never TRUE but may be FALSE.
    if _reads_null_literal(ast, &[node.value], row_schema, lets, false)
        || _reads_null_literal(ast, &[node.lower, node.upper], row_schema, lets, true)
    {
        diagnostics.push(_null_comparison_diagnostic(ast, whole, None));
        return unknown();
    }
    // A null bound leaves the test a Bool that the other bound decides.
    let mut known = vec![(node.value, child_types[0].clone())];
    for (bound, bound_type) in [node.lower, node.upper].into_iter().zip(&child_types[1..]) {
        if !_reads_null_literal(ast, &[bound], row_schema, lets, false) {
            known.push((bound, bound_type.clone()));
        }
    }
    if known
        .iter()
        .any(|(_, child_type)| child_type.kind == ValueTypeKind::Unknown)
    {
        return unknown();
    }
    // Two written texts take the third operand's type. A Text column keeps its own comparison.
    let written = |operand| {
        matches!(
            _comparison_literal(ast, operand, row_schema, lets),
            Some(LiteralValue::Str(_))
        )
    };
    let outer = match known.as_slice() {
        [(value, _), lower, upper] if written(*value) && (written(lower.0) || written(upper.0)) => {
            Some((lower, upper))
        }
        _ => None,
    };
    let adjacent = known[1..].iter().map(|bound| (&known[0], bound));
    for ((left, left_type), (right, right_type)) in adjacent.chain(outer) {
        let literals = comparison_literals(ast, *left, *right, row_schema, lets);
        let (_, expected) = resolved_comparison_value_type(
            ast,
            left_type,
            right_type,
            cx.type_expansions,
            Some(&literals),
        );
        if let Some(expected) = expected {
            diagnostics.push(comparison_diagnostic(
                ast,
                whole,
                expected,
                [left_type, right_type],
                &literals,
                cx.type_expansions,
            ));
            return unknown();
        }
    }
    // The surviving comparison has been checked. Give a bare NULL bound
    // the value's type, as for a NULL option in a membership test. Keep
    // the expression and both bounds so a failed comparison stays false.
    if let [(_, value), (_, other)] = known.as_slice()
        && let Some(bound) = [node.lower, node.upper].into_iter().find(
            |bound| matches!(bound, Expr::LiteralExpr(id) if matches!(ast.get(*id).value, LiteralValue::None))
        )
        && let Some(canonical) = _canonical_resolved_type(ast, value, cx.type_expansions)
    {
        // A written middle value compares in the other bound's type on both sides.
        // Keep the declaration of an enum whose label the comparison just checked.
        let context = if let Some(LiteralValue::Str(text)) =
            _comparison_literal(ast, node.value, row_schema, lets)
            && let Some(against) = _canonical_resolved_type(ast, other, cx.type_expansions)
            && (against.kind == TypeKind::Enum
                || against.kind == TypeKind::Builtin && constants::spells(&against.name, &text))
        {
            against
        } else {
            canonical
        };
        value_types.insert(bound, _contextual_null_literal_type(&NullType::Resolved(context)));
    }
    if known.len() < 3 {
        return _builtin_value_type("Bool", EffectiveNullability::Nullable);
    }
    let nullabilities = child_types.map(|child_type| child_type.nullability);
    _builtin_value_type("Bool", _join_nullability(&nullabilities))
}

mod calls;
pub(crate) use calls::_rounding_mode;
pub use calls::{
    _LPAD_FILL_HINT, _NUMBER_NAMES, _NUMBER_TYPES, _UNKNOWN_NUMBER, _aggregate_value_type,
    _append_invalid_count_context_diagnostic, _builtin_argument_mismatch, _call_argument_types,
    _call_value_type, _callee_name, _civil_date_part_value_type, _coalesce_value_type,
    _date_trunc_value_type, _decimal_part, _fits_null_number, _invalid_lpad_fill_diagnostic,
    _invalid_substr_bounds_diagnostic, _is_number, _lpad_fill, _months_between_value_type,
    _not_bool_condition, _null_number_type, _nullif_value_type, _nulls_as_numbers,
    _number_argument_mismatch, _number_call_type, _number_misfit, _number_test_expected,
    _of_numbers, _reads_reported_unknown_name, _report_extremum_at_call, _round_fraction,
    _round_value_type, _same_value_call_type, _sign_value_type, _static_literal,
    _valid_static_substr_bounds, _written_nulls, SharedRule, StaticLiteral, condition_value_type,
    conditional_part_errors, is_unknown_number, null_arithmetic_argument_diagnostics,
    round_of_a_rounded_quotient, unknown_explained,
};

/// py: `semantic/expressions.py:6211`
#[must_use]
pub fn _literal_value_type(ast: &Ast, expression: Id<LiteralExpr>) -> Arc<ValueType> {
    let mut value = &ast.get(expression).value;
    // A bound Decimal keeps the digits of the number that the source writes in its place.
    if let (LiteralValue::Decimal(_), Some(written)) =
        (value, ast.replaced_literal(expression.raw()))
    {
        value = &ast.get(written).value;
    }
    let value_type = resolved_literal_value_type(value);
    match ast.literal_origin(expression.raw()) {
        Some(LiteralOrigin::Decimal(precision, scale)) => {
            let digits = Digits(Some(DecimalType { precision, scale }), value_type.digits.1);
            _with_digits(value_type, digits)
        }
        // An `Int` constant has the digits of any `Int`, whatever its value.
        Some(origin) if origin.is_declared() => _with_digits(value_type, Digits::default()),
        _ => value_type,
    }
}

/// The type of `Decimal(...)` over a number literal under signs, the form of a Decimal constant;
/// None for any other cast, and for digits that the literal does not fit.
#[must_use]
pub fn decimal_constant_type(ast: &Ast, expression: Id<CastExpr>) -> Option<Arc<ValueType>> {
    let node = ast.get(expression);
    let number = constant_value(ast, node.value)?;
    let target = ast.get(node.target);
    if target.name != "Decimal" || target.nullability != Nullability::Implicit {
        return None;
    }
    let digits = match _decimal_precision_scale_fact(ast, node.target).0 {
        Some(declared) if number.misfit(declared.precision, declared.scale).is_some() => {
            return None;
        }
        Some(declared) => DecimalType {
            precision: declared.precision,
            scale: declared.scale,
        },
        None if target.arguments.is_empty() => constant_digits(ast, node.value)?,
        None => return None,
    };
    Some(_with_digits(
        _builtin_value_type("Decimal", EffectiveNullability::NonNull),
        Digits(Some(digits), false),
    ))
}

/// Rule L4: beside a Float a number constant is a Float, the binary64 nearest its digits; beside
/// a Decimal an `Int` literal that no `Int` holds is the Decimal of its digits. `value_types`
/// says so of each node, and every reader takes a literal's value by that type.
pub fn constants_follow(
    ast: &Ast,
    operands: &[Expr],
    operand_types: &mut [Arc<ValueType>],
    value_types: &mut TypeMap,
    type_expansions: Option<&TypeExpansions>,
) {
    let beside = |name| {
        (operand_types.iter())
            .any(|operand_type| _is_canonical_builtin(ast, operand_type, name, type_expansions))
    };
    let (float, decimal) = (beside("Float"), beside("Decimal"));
    if !float && !decimal {
        return;
    }
    for (operand, operand_type) in operands.iter().zip(operand_types) {
        let Some(nodes) = free_constant(ast, *operand) else {
            continue;
        };
        if !float {
            // A literal under signs only: no digits past 65 make a value.
            let literal = matches!(nodes.last(), Some(Expr::LiteralExpr(_)))
                && (nodes.iter())
                    .all(|node| matches!(node, Expr::LiteralExpr(_) | Expr::UnaryExpr(_)));
            let held = || {
                constant_value(ast, *operand).is_some_and(|value| value.integer::<i64>().is_some())
            };
            if !literal || !_is_builtin(operand_type, "Int") || held() {
                continue;
            }
        }
        for node in nodes.into_iter().rev() {
            let known = value_types
                .get(&node)
                .or_else(|| (node == *operand).then_some(&*operand_type));
            let Some(node_type) = known.cloned() else {
                continue;
            };
            let typed = _builtin_value_type(
                if float { "Float" } else { "Decimal" },
                node_type.nullability,
            );
            let typed = if float {
                typed
            } else {
                _with_digits(typed, node_type.digits)
            };
            if node == *operand {
                *operand_type = typed.clone();
            }
            value_types.insert(node, typed);
        }
    }
}

/// [`constants_follow`] for the value and the two bounds of a chain, which compares each pair by
/// itself: two exact numbers of it that do not compare as Floats do keep their digits.
fn chain_constants_follow(
    ast: &Ast,
    operands: &[Expr; 3],
    operand_types: &mut [Arc<ValueType>; 3],
    value_types: &mut TypeMap,
    type_expansions: Option<&TypeExpansions>,
) {
    let is =
        |at: usize, name| _is_canonical_builtin(ast, &operand_types[at], name, type_expansions);
    let exact = |at| is(at, "Int") || is(at, "Decimal");
    let digits = |at: usize| _operand_digits(ast, &operand_types[at], type_expansions);
    let apart = |bound| {
        !matches!((digits(0), digits(bound)), (Some(value), Some(bound))
            if decimal_types::compare_as_floats(value, bound))
    };
    let kept = [(1, 2), (2, 1)]
        .into_iter()
        .find(|&(bound, float)| exact(0) && exact(bound) && is(float, "Float") && apart(bound));
    let [value, lower, upper] = operand_types;
    if let Some((bound, _)) = kept {
        let other = if bound == 1 { lower } else { upper };
        let mut pair = [Arc::clone(value), Arc::clone(other)];
        let both = [operands[0], operands[bound]];
        constants_follow(ast, &both, &mut pair, value_types, type_expansions);
        [*value, *other] = pair;
    } else {
        constants_follow(ast, operands, operand_types, value_types, type_expansions);
    }
}

/// Rule L4 for the fraction of a `quantile`: beside Decimals it keeps its digits, as a position
/// among them is exact, and beside any other value it is a Float.
pub fn type_quantile_fraction(
    ast: &Ast,
    fraction: Expr,
    argument_type: &ValueType,
    value_types: &mut TypeMap,
) {
    let Some(written) = value_types.get(&fraction).cloned() else {
        return;
    };
    if !_is_builtin(argument_type, "Decimal") {
        let float = _builtin_value_type("Float", EffectiveNullability::NonNull);
        constants_follow(ast, &[fraction], &mut [written, float], value_types, None);
    }
}

/// Rule T1: a read of an `Int` constant that a Decimal operation takes counts as any `Int`, so
/// that no value of the constant changes the type of the result.
fn count_declared_ints(
    ast: &Ast,
    operands: &[Expr],
    operand_types: &mut [Arc<ValueType>],
    value_types: &mut TypeMap,
    type_expansions: Option<&TypeExpansions>,
) {
    if !(operand_types.iter())
        .any(|operand_type| _is_canonical_builtin(ast, operand_type, "Decimal", type_expansions))
    {
        return;
    }
    for (operand, operand_type) in operands.iter().zip(operand_types) {
        if let Some(counted) = note_declared_int(ast, *operand, value_types) {
            *operand_type = counted;
        }
    }
}

/// `value_types` with the digits of any `Int` for `expression` and what stands under its signs,
/// where it reads an `Int` constant; its type then.
fn note_declared_int(
    ast: &Ast,
    expression: Expr,
    value_types: &mut TypeMap,
) -> Option<Arc<ValueType>> {
    let mut nodes = vec![expression];
    let literal = loop {
        match *nodes.last()? {
            Expr::UnaryExpr(id) => nodes.push(ast.get(id).operand),
            Expr::LiteralExpr(id) => break id,
            _ => return None,
        }
    };
    if !ast
        .literal_origin(literal.raw())
        .is_some_and(LiteralOrigin::is_declared)
        || !matches!(ast.get(literal).value, LiteralValue::Int(_))
        || !nodes
            .iter()
            .all(|node| (value_types.get(node)).is_some_and(|known| _is_builtin(known, "Int")))
    {
        return None;
    }
    let counted = _with_digits(
        _builtin_value_type("Int", EffectiveNullability::NonNull),
        Digits(Some(decimal_types::INT), false),
    );
    for node in nodes {
        value_types.insert(node, Arc::clone(&counted));
    }
    Some(counted)
}

/// Whether the `Int` literal `written`, of the type `value_type`, counts as any `Int` beside a
/// Decimal, not as the digits that it writes.
#[must_use]
pub fn counts_as_any_int(value_type: &ValueType, written: &str) -> bool {
    value_type.digits.0 == Some(decimal_types::INT)
        && decimal_types::int_literal(written) != decimal_types::INT
}

/// py: `semantic/expressions.py:6217`
#[must_use]
pub fn resolved_literal_value_type(value: &LiteralValue) -> Arc<ValueType> {
    let name = match value {
        LiteralValue::Bool(_) => "Bool",
        LiteralValue::Str(_) => "Text",
        LiteralValue::Int(_) => "Int",
        LiteralValue::Float(_) => "Float",
        LiteralValue::Decimal(_) => "Decimal",
        LiteralValue::DateTime(_) => "Timestamp", // a read of a Timestamp constant
        LiteralValue::Date(_) => "Date",          // a read of a Date constant
        LiteralValue::None => return unknown(),
    };
    let digits = match value {
        LiteralValue::Int(value) => Some(decimal_types::int_literal(&value.decimal_unlimited())),
        LiteralValue::Decimal(_) => ConstantNumber::literal(value).and_then(|number| {
            let (precision, scale) = number.precision_scale();
            Some(DecimalType {
                precision: i64::try_from(precision).ok()?,
                scale: i64::try_from(scale).ok()?,
            })
        }),
        _ => None,
    };
    _with_digits(
        _builtin_value_type(name, EffectiveNullability::NonNull),
        Digits(digits, ConstantNumber::rounded_by(value).is_some()),
    )
}

/// `value_type` with other digits.
#[must_use]
pub fn _with_digits(value_type: Arc<ValueType>, digits: Digits) -> Arc<ValueType> {
    let mut value_type = value_type;
    Arc::make_mut(&mut value_type).digits = digits;
    value_type
}

/// The digits `value_type` has beside a Decimal: a Decimal's own, where they are known, and an
/// `Int`'s.
#[must_use]
pub fn _operand_digits(
    ast: &Ast,
    value_type: &ValueType,
    type_expansions: Option<&TypeExpansions>,
) -> Option<DecimalType> {
    let int = _is_canonical_builtin(ast, value_type, "Int", type_expansions);
    (value_type.digits.0).or_else(|| int.then_some(decimal_types::INT))
}

/// The digits of one value of `branches`, whose common type is `resolved_type`.
#[must_use]
pub fn _branch_digits(
    ast: &Ast,
    resolved_type: &ResolvedType,
    branches: &[Arc<ValueType>],
    type_expansions: Option<&TypeExpansions>,
) -> Digits {
    let decimal = resolved_type.kind != TypeKind::Unknown
        && branches
            .iter()
            .any(|branch| _is_canonical_builtin(ast, branch, "Decimal", type_expansions));
    let digits = || -> Option<Vec<_>> {
        (branches.iter())
            .map(|branch| _operand_digits(ast, branch, type_expansions))
            .collect()
    };
    if !decimal {
        return Digits::default();
    }
    let digits = digits().map(|digits| decimal_types::branches(&digits).digits);
    let parts: Vec<_> = branches.iter().map(|branch| branch.digits).collect();
    Digits::of(digits, &parts, false)
}

/// PIE-S2116: a product whose exact value has more decimal places than a value can hold, as one of
/// four quotients of 12 places has, or a median or a quantile of `value`, at the fraction. No other
/// operation has more places than an operand. In a project, whose analysis expands no type, the
/// emission refuses the value.
fn _too_fine_diagnostic(
    ast: &Ast,
    expression: Expr,
    fine: TooFine,
    value: Option<&ValueType>,
    type_expansions: Option<&TypeExpansions>,
) -> Option<Arc<Diagnostic>> {
    type_expansions?;
    let (way, more) = match value.and_then(|value| value.digits.0) {
        None => (
            "round an operand first, round(x, n)".to_owned(),
            ", such as round(a * b, 12) * c",
        ),
        Some(value) => {
            let holds = |value, places| decimal_types::quantile(value, places).is_ok();
            let places = fine.scale - value.scale;
            let written = matches!(expression, Expr::LiteralExpr(_));
            (fewer_digits(value, places, written, holds), "")
        }
    };
    Some(Arc::new(Diagnostic::new(
        "PIE-S2116",
        Severity::Error,
        format!(
            "Invalid Decimal scale: the exact result needs {} decimal places; at most {}: {way}{more}",
            fine.scale, fine.most
        ),
        _span_location(span_of(ast, expression)),
        Some(way.into()),
    )))
}

/// py: `semantic/expressions.py:6236`
pub fn _name_value_type(
    ast: &Ast,
    expression: Id<NameExpr>,
    row_schema: &RowSchema,
    diagnostics: &mut Diags,
    report_unknown: bool,
    bare_value_types: Option<&NameTypes>,
    suppressed_unknown_names: Option<&BTreeSet<String>>,
) -> Arc<ValueType> {
    let name = &ast.get(expression).name;
    if row_schema.is_unknown {
        return bare_value_types
            .and_then(|types| types.get(name))
            .cloned()
            .unwrap_or_else(unknown);
    }
    if let Some(field) = bare_field(row_schema, name) {
        if field.resolved_type.kind == TypeKind::Unknown {
            return unknown();
        }
        return Arc::new(ValueType {
            resolved_type: field.resolved_type.clone(),
            nullability: field.nullability,
            kind: ValueTypeKind::Known,
            digits: field.digits,
        });
    }
    if let Some(value_type) = bare_value_types.and_then(|types| types.get(name)) {
        return value_type.clone();
    }
    if report_unknown && !suppressed_unknown_names.is_some_and(|names| names.contains(name)) {
        diagnostics.push(_unknown_field_near_diagnostic(
            ast,
            Expr::NameExpr(expression),
            row_schema,
            "",
        ));
    }
    unknown()
}

/// py: `semantic/expressions.py:6274`
pub fn _list_operation_value_type(
    ast: &mut Ast,
    shadows: &ShadowScope,
    expression: Id<CallExpr>,
    row_schema: &RowSchema,
    value_types: &mut ValueTypes,
    diagnostics: &mut Diags,
    field_qualifier: Option<&str>,
    type_expansions: Option<&TypeExpansions>,
) -> Option<Arc<ValueType>> {
    let whole = Expr::CallExpr(expression);
    let generator = list_generator_of(ast, whole).map(|id| (id, ast.get(id).clone()));
    let call = ast.get(expression).clone();
    let read: Expr = if let Some((_, generator)) = &generator {
        Expr::DottedNameExpr(
            generator
                .source_read
                .expect("a list generator reads its source"),
        )
    } else if _callee_name(ast, expression) == "len"
        && call.arguments.len() == 1
        && call.aggregate_order_by.is_empty()
    {
        call.arguments[0]
    } else {
        return None;
    };
    let mut field: Option<Arc<RowField>> = None;
    if !row_schema.is_unknown {
        match read {
            Expr::NameExpr(id) => field = row_schema.fields.get(&ast.get(id).name).cloned(),
            Expr::DottedNameExpr(id) => {
                if let Some(qualifier) = field_qualifier {
                    field = qualified_field(row_schema, &ast.get(id).parts, qualifier);
                }
            }
            _ => {}
        }
    }
    let elements = field.as_ref().and_then(|field| field.elements.clone());
    let (Some(field), Some(elements)) = (field, elements) else {
        let (_, generator) = generator?;
        let reported = diagnostics.len();
        let mut cx = Infer::new(shadows, row_schema, true);
        cx.field_qualifier = field_qualifier;
        let read_type = _infer(ast, read, &cx, value_types, diagnostics, None);
        // A field of unknown type, a nested one read where its child fields
        // are not known included, is the reference checks' to report.
        if diagnostics.len() == reported && read_type.kind == ValueTypeKind::Known {
            let source = generator.source.join(".");
            diagnostics.push(_call_diagnostic(
                ast,
                expression,
                "PIE-S2334",
                &format!(
                    "Generator source {source} is not a collected list; a generator over a row's field \
                     reads a field that a `collect` SELECT item outputs"
                ),
            ));
        }
        return Some(unknown());
    };
    let Some((_, generator)) = generator else {
        return Some(_builtin_value_type("Int", field.nullability));
    };
    let reported = diagnostics.len();
    for operand in generator.operands() {
        let mut cx = Infer::new(shadows, &elements, true);
        cx.field_qualifier = Some(&generator.binding_name);
        cx.type_expansions = type_expansions;
        _infer(ast, operand, &cx, value_types, diagnostics, None);
    }
    let is_any = _callee_name(ast, expression) == "any";
    let test = if is_any {
        Some(generator.body)
    } else {
        generator.condition
    };
    if let Some(test) = test {
        let explained = diagnostics.len() > reported;
        _append_condition_diagnostic(
            ast,
            shadows,
            test,
            if is_any { "any test" } else { "generator test" },
            value_types,
            diagnostics,
            type_expansions,
            explained,
            None,
            None,
        );
    }
    let body = value_types.get(&generator.body).cloned();
    if !is_any
        && let Expr::DottedNameExpr(body_read) = generator.body
        && let Some(body) = body.filter(|body| body.kind == ValueTypeKind::Known)
        && !_is_canonical_builtin(ast, &body, "Int", type_expansions)
        && diagnostics.len() == reported
    {
        let binder = &generator.binding_name;
        let name = ast.get(body_read).parts.last().cloned().unwrap_or_default();
        let actual = &body.resolved_type.name;
        let hint = if _is_canonical_builtin(ast, &body, "Bool", type_expansions) {
            counting_way(ast, &generator, &name)
        } else {
            "a list sum adds Int values".to_owned()
        };
        let diagnostic = _call_diagnostic(
            ast,
            expression,
            "PIE-S2314",
            &format!("sum of a list adds an Int field of {binder}, got {actual}"),
        );
        diagnostics.push(with_way(diagnostic, Some(hint)));
    }
    if diagnostics.len() > reported {
        return Some(unknown());
    }
    Some(_builtin_value_type(
        if is_any { "Bool" } else { "Int" },
        field.nullability,
    ))
}

/// py: `semantic/expressions.py:6390`
pub fn _qualified_name_value_type(
    ast: &Ast,
    expression: Id<pietto_ast::ast_nodes::DottedNameExpr>,
    row_schema: &RowSchema,
    diagnostics: &mut Diags,
    field_qualifier: &str,
    report_unknown: bool,
) -> Arc<ValueType> {
    let parts = &ast.get(expression).parts;
    let whole = Expr::DottedNameExpr(expression);
    if parts.len() != 2
        || (!row_schema.joined && parts[0] != field_qualifier)
        || (row_schema.joined && field_qualifier.is_empty())
    {
        if report_unknown {
            diagnostics.push(_unknown_field_near_diagnostic(
                ast,
                whole,
                row_schema,
                field_qualifier,
            ));
        }
        return unknown();
    }
    if row_schema.is_unknown {
        return unknown();
    }
    let Some(field) = qualified_field(row_schema, parts, field_qualifier) else {
        if report_unknown {
            diagnostics.push(_unknown_field_near_diagnostic(
                ast,
                whole,
                row_schema,
                field_qualifier,
            ));
        }
        return unknown();
    };
    if field.resolved_type.kind == TypeKind::Unknown {
        return unknown();
    }
    Arc::new(ValueType {
        resolved_type: field.resolved_type.clone(),
        nullability: field.nullability,
        kind: ValueTypeKind::Known,
        digits: field.digits,
    })
}

/// py: `semantic/expressions.py:6428`
#[must_use]
pub fn _is_numeric(value_type: &ValueType) -> bool {
    _is_builtin(value_type, "Int") || _is_builtin(value_type, "Float")
}

/// py: `semantic/expressions.py:6434`
#[must_use]
pub fn _binary_arithmetic_result_type(
    operator: &str,
    left_type: &ValueType,
    right_type: &ValueType,
) -> Option<&'static str> {
    if _is_numeric(left_type) && _is_numeric(right_type) {
        return Some(
            if _is_builtin(left_type, "Float") || _is_builtin(right_type, "Float") {
                "Float"
            } else {
                "Int"
            },
        );
    }
    let additive = matches!(operator, "+" | "-" | "*");
    if additive && _is_builtin(left_type, "Decimal") && _is_builtin(right_type, "Decimal") {
        return Some("Decimal");
    }
    if additive && _is_decimal_int_pair(left_type, right_type) {
        return Some("Decimal");
    }
    None
}

/// py: `semantic/expressions.py:6458`
#[must_use]
pub fn _is_decimal_int_pair(left_type: &ValueType, right_type: &ValueType) -> bool {
    (_is_builtin(left_type, "Decimal") && _is_builtin(right_type, "Int"))
        || (_is_builtin(left_type, "Int") && _is_builtin(right_type, "Decimal"))
}

/// py: `semantic/expressions.py:6464`
#[must_use]
pub fn _is_decimal_float_pair(left_type: &ValueType, right_type: &ValueType) -> bool {
    (_is_builtin(left_type, "Decimal") && _is_builtin(right_type, "Float"))
        || (_is_builtin(left_type, "Float") && _is_builtin(right_type, "Decimal"))
}

/// py: `semantic/expressions.py:6470`
#[must_use]
pub fn _is_builtin(value_type: &ValueType, name: &str) -> bool {
    value_type.resolved_type.kind == TypeKind::Builtin && value_type.resolved_type.name == name
}

/// The name of `value_type` where it is a builtin type.
fn builtin_name(value_type: &ValueType) -> Option<&str> {
    let resolved = &value_type.resolved_type;
    (resolved.kind == TypeKind::Builtin).then_some(resolved.name.as_str())
}

/// py: `semantic/expressions.py:6479`
#[must_use]
pub fn _is_canonical_builtin(
    ast: &Ast,
    value_type: &ValueType,
    name: &str,
    type_expansions: Option<&TypeExpansions>,
) -> bool {
    _canonical_resolved_type(ast, value_type, type_expansions)
        .is_some_and(|resolved| resolved.kind == TypeKind::Builtin && resolved.name == name)
}

/// py: `semantic/expressions.py:6492`
#[must_use]
pub fn _builtin_value_type(name: &str, nullability: EffectiveNullability) -> Arc<ValueType> {
    Arc::new(ValueType {
        resolved_type: Arc::new(ResolvedType {
            name: name.to_owned(),
            kind: TypeKind::Builtin,
            definition: None,
        }),
        nullability,
        kind: ValueTypeKind::Known,
        digits: Default::default(),
    })
}

/// py: `semantic/expressions.py:6504`
#[must_use]
pub fn _invalid_operator_operands_diagnostic(
    ast: &Ast,
    expression: Expr,
    expected: &str,
) -> Arc<Diagnostic> {
    _operator_operands_diagnostic(ast, expression, &format!("expected {expected}"), None)
}

/// PIE-S2105 that states its `rule`, then the way: `hint`, after `; ` and as the suggestion.
#[must_use]
pub fn _ruled_operands_diagnostic(
    ast: &Ast,
    expression: Expr,
    rule: &str,
    hint: &str,
) -> Arc<Diagnostic> {
    _operator_operands_diagnostic(ast, expression, &format!("{rule}; {hint}"), Some(hint))
}

/// py: `semantic/expressions.py:6524`
#[must_use]
pub fn _null_comparison_diagnostic(
    ast: &Ast,
    expression: Expr,
    remedy: Option<&str>,
) -> Arc<Diagnostic> {
    let mut detail = "comparison with null is never true".to_owned();
    if let Some(remedy) = remedy {
        detail.push_str(&format!("; write `{remedy}` instead"));
    }
    _operator_operands_diagnostic(ast, expression, &detail, None)
}

/// The part of `operand`, an operand of `parent`, that [`expression_text`] converts, and what it is
/// an operand of.
fn converted_part(ast: &Ast, parent: Expr, operand: Expr) -> (Expr, Expr) {
    let free = |operand| free_constant(ast, operand).is_some();
    let (mut parent, mut part) = (parent, operand);
    while let Expr::BinaryExpr(id) = part {
        let node = ast.get(id);
        let next = match (free(node.left), free(node.right)) {
            (true, false) => node.right,
            (false, true) => node.left,
            _ => break,
        };
        (parent, part) = (part, next);
    }
    (parent, part)
}

/// `diagnostic` with the quick fix `title`, which writes `text` for `part`, an operand of `parent`.
pub(crate) fn with_operand_fix(
    ast: &Ast,
    diagnostic: Arc<Diagnostic>,
    title: String,
    (parent, part): (Expr, Expr),
    text: String,
) -> Arc<Diagnostic> {
    let Some(read) = expression_text(ast, part, None) else {
        return diagnostic;
    };
    let span = span_of(ast, part);
    let mut location = _span_location(span);
    // Every operator of a chain has the place of the chain, in each copy of it: the left one ends
    // with its right operand. A constant folded there ends where the tree does not say, so its
    // place does not hold what is `read`.
    let last = match part {
        Expr::BinaryExpr(id) if _text(span) == _text(span_of(ast, parent)) => {
            Some(ast.get(id).right)
        }
        _ => None,
    };
    if let Some(last) = last {
        let last = span_of(ast, last);
        let location = Arc::make_mut(&mut location);
        location.end_line = Some(last.end_line.into());
        location.end_column = Some(last.end_column.into());
    }
    let open = last.is_some();
    diagnostic.fixed(Fix {
        title,
        location,
        text,
        open,
        read: Some(read),
        also: Vec::new(),
    })
}

/// `diagnostic` with `way`, if there is one, after its message and, where nothing is left open in
/// it, as its suggestion.
#[must_use]
pub fn with_way(diagnostic: Arc<Diagnostic>, way: Option<String>) -> Arc<Diagnostic> {
    match way {
        Some(way) => {
            let mut diagnostic = Arc::unwrap_or_clone(hinted(&diagnostic, way));
            let way = diagnostic.suggestion.take();
            let whole = |way: &PyStr| way.as_str().and_then(python_words::suggestion).is_some();
            diagnostic.suggestion = way.filter(whole);
            Arc::new(diagnostic)
        }
        None => diagnostic,
    }
}

/// `diagnostic` with `hint` after its message and as its suggestion.
fn hinted(diagnostic: &Diagnostic, hint: String) -> Arc<Diagnostic> {
    Arc::new(Diagnostic {
        message: pyvalue::pycat!(diagnostic.message, "; ", hint),
        suggestion: Some(PyStr::from(hint)),
        ..diagnostic.clone()
    })
}

/// Whether the source writes the literal `expression` in its place. A constant's literal stands
/// where its name does, and a `let` name is no literal: a quick fix there would replace the name
/// and leave the text that is wrong.
pub(crate) fn stands_there(ast: &Ast, expression: Expr) -> bool {
    matches!(expression, Expr::LiteralExpr(id) if ast.declared_places(id).is_empty())
}

/// `diagnostic` with `suggestion`, which its message already names.
pub(crate) fn with_suggestion(
    diagnostic: Arc<Diagnostic>,
    suggestion: impl Into<PyStr>,
) -> Arc<Diagnostic> {
    let mut diagnostic = Arc::unwrap_or_clone(diagnostic);
    diagnostic.suggestion = Some(suggestion.into());
    Arc::new(diagnostic)
}

/// The `refusal` of a number that the digits of `declared` do not hold, with the type that `needs`
/// names (`ConstantNumber::misfit`) as its suggestion and its quick fix.
#[must_use]
pub fn declaring_digits(
    ast: &Ast,
    refusal: Arc<Diagnostic>,
    needs: &str,
    declared: Id<TypeExpr>,
) -> Arc<Diagnostic> {
    let Some((_, digits)) = needs.split_once("; declare ") else {
        return refusal;
    };
    let declared = ast.get(declared);
    let nullable = declared.nullability == Nullability::Nullable;
    let text = format!("{digits}{}", if nullable { " | None" } else { "" });
    with_suggestion(refusal, format!("declare {digits}")).with_fix(
        format!("Declare {digits}"),
        _span_location(&declared.span),
        text,
    )
}

/// py: `semantic/expressions.py:6537`
#[must_use]
pub fn _operator_operands_diagnostic(
    ast: &Ast,
    expression: Expr,
    detail: &str,
    suggestion: Option<&str>,
) -> Arc<Diagnostic> {
    let operator = match expression {
        Expr::BetweenExpr(_) => "between".to_owned(),
        Expr::ConditionalExpr(id) => {
            written_extremum(ast, id).map_or_else(|| "conditional".to_owned(), |written| written.0)
        }
        Expr::MembershipExpr(id) => if ast.get(id).negated { "not in" } else { "in" }.to_owned(),
        Expr::RelationMembershipExpr(id) => {
            if ast.get(id).negated { "not in" } else { "in" }.to_owned()
        }
        Expr::UnaryExpr(id) => ast.get(id).operator.clone(),
        Expr::BinaryExpr(id) => ast.get(id).operator.clone(),
        Expr::ComparisonExpr(id) => ast.get(id).operator.clone(),
        Expr::CallExpr(id) => _callee_name(ast, id),
        _ => unreachable!("an operator expression"),
    };
    let kind = match expression {
        Expr::CallExpr(_) => "function",
        Expr::ConditionalExpr(_) if operator != "conditional" => "function",
        _ => "operator",
    };
    Arc::new(Diagnostic::new(
        "PIE-S2105",
        Severity::Error,
        format!("Invalid operands for {kind} {operator}: {detail}"),
        _span_location(span_of(ast, expression)),
        suggestion.map(PyStr::from),
    ))
}

/// py: `semantic/expressions.py:6575`
#[must_use]
pub fn _invalid_cast_diagnostic(
    ast: &Ast,
    expression: Id<CastExpr>,
    value_type: &ValueType,
    type_expansions: Option<&TypeExpansions>,
    null_operand: bool,
) -> Arc<Diagnostic> {
    let source = if value_type.kind == ValueTypeKind::Unknown {
        if null_operand { "null" } else { "unknown" }.to_owned()
    } else {
        _canonical_resolved_type(ast, value_type, type_expansions).map_or_else(
            || value_type.resolved_type.name.clone(),
            |canonical| canonical.name.clone(),
        )
    };
    let node = ast.get(expression);
    let target_node = ast.get(node.target);
    let target = _type_expression_text(ast, node.target);
    let plain =
        target_node.arguments.is_empty() && target_node.nullability == Nullability::Implicit;
    let decimal = target_node.name == "Decimal" && target_node.nullability == Nullability::Implicit;
    // A constructor is the form its hint would name, so it names only the rule.
    let hint = match (target_node.name.as_str(), source.as_str()) {
        ("Decimal", "Float") if decimal => {
            "a Float is no exact decimal, and no conversion from Float to Decimal exists"
        }
        ("Decimal", "Text") if decimal => {
            "Decimal takes an Int, a Decimal or the text of a number, such as Decimal(\"0.0001\"), \
             and no Text value"
        }
        ("Decimal", _) if decimal => "Decimal takes an Int or a Decimal",
        ("Text", _) if plain => "only Int-to-Text conversion is supported",
        ("Float", _) if plain => "Float takes an Int or a Decimal",
        _ => "write Decimal(expression), Float(expression) or Text(expression)",
    };
    let refusal = Arc::new(Diagnostic::new(
        if decimal && !matches!(source.as_str(), "Float" | "null" | "unknown") {
            "PIE-S2104"
        } else {
            "PIE-S2105"
        },
        Severity::Error,
        format!("Invalid cast from {source} to {target}: {hint}"),
        _span_location(&node.span),
        None,
    ));
    // Python's `str(x)`.
    let way = (plain && target_node.name == "Text" && value_type.kind == ValueTypeKind::Known)
        .then(|| python_words::way(Kind::Call, "str", &source, &[written_name(ast, node.value)]))
        .flatten();
    with_way(refusal, way.map(|way| way.text))
}

/// The one candidate close to a misspelled `name`, if exactly one is: at most one edit
/// (an insertion, deletion, substitution or swap of two neighbours) for a name of up to five
/// characters, two for a longer one. Candidates are compared in any order; a `name` that is
/// itself a candidate is no misspelling and gets none.
pub fn near_name<'a>(name: &str, candidates: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    let word: Vec<char> = name.chars().collect();
    let limit = if word.len() <= 5 { 1 } else { 2 };
    let mut found: Option<&'a str> = None;
    let mut seen = BTreeSet::new();
    for candidate in candidates {
        if candidate == name {
            return None;
        }
        if !seen.insert(candidate) {
            continue;
        }
        let other: Vec<char> = candidate.chars().collect();
        if word.len().abs_diff(other.len()) > limit || edit_distance(&word, &other) > limit {
            continue;
        }
        if found.is_some() {
            return None;
        }
        found = Some(candidate);
    }
    found
}

/// The hint that `near_name` gives a misspelled read or call.
#[must_use]
pub fn near_name_hint(name: &str) -> String {
    format!("did you mean `{name}`?")
}

/// `diagnostic`'s message without the `near_name_hint` it ends with, if it ends with one; a
/// later, more specific hint takes its place.
#[must_use]
pub fn without_near_name_hint(diagnostic: &Diagnostic) -> Option<PyStr> {
    let hint = diagnostic.suggestion.as_ref()?.as_str()?;
    if !(hint.starts_with("did you mean `") && hint.ends_with("`?")) {
        return None;
    }
    without_hint(diagnostic)
}

/// `diagnostic`'s message without the hint that is its suggestion, if it ends with one: a
/// declaration of the program that has the name takes the hint's place.
#[must_use]
pub fn without_hint(diagnostic: &Diagnostic) -> Option<PyStr> {
    let message = diagnostic.message.as_str()?;
    let Some(hint) = diagnostic.suggestion.as_ref() else {
        // A way that leaves something open is in the message alone.
        let (head, way) = message.split_once("; ")?;
        return way.contains("...").then(|| PyStr::from(head));
    };
    let hint = hint.as_str()?;
    message
        .strip_suffix(hint)
        .and_then(|head| head.strip_suffix("; "))
        .map(PyStr::from)
}

/// `diagnostic` of the unknown type `name` with the built-in type that it means: the one of an SQL
/// type, else the one of a near name.
#[must_use]
pub fn with_type_hint(diagnostic: Arc<Diagnostic>, name: &str) -> Arc<Diagnostic> {
    let meant = match name.to_ascii_lowercase().as_str() {
        "varchar" | "char" | "character" | "nvarchar" | "string" | "str" => Some("Text"),
        "integer" | "bigint" | "smallint" | "tinyint" | "int2" | "int4" | "int8" | "int64" => {
            Some("Int")
        }
        "numeric" => Some("Decimal"),
        "double" | "real" | "float4" | "float8" => Some("Float"),
        "boolean" => Some("Bool"),
        "datetime" => Some("Timestamp"),
        "timestamptz" => Some("Instant"),
        "interval" | "timedelta" => Some("Duration"),
        "bytea" | "blob" | "varbinary" => Some("Bytes"),
        "jsonb" => Some("Json"),
        lower => {
            let known = crate::semantic::catalog::BUILTIN_TYPE_NAMES;
            // SQL writes a type in any case.
            let same = |known: &&&str| known.eq_ignore_ascii_case(lower);
            (known.iter().find(same).copied()).or_else(|| near_name(name, known.iter().copied()))
        }
    };
    match meant {
        Some(meant) => with_near_name_hint(&diagnostic, meant),
        None => diagnostic,
    }
}

/// Optimal string alignment distance: insertions, deletions, substitutions and adjacent swaps.
fn edit_distance(a: &[char], b: &[char]) -> usize {
    let mut rows = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for (i, row) in rows.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in rows[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut best = (rows[i - 1][j] + 1)
                .min(rows[i][j - 1] + 1)
                .min(rows[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(rows[i - 2][j - 2] + 1);
            }
            rows[i][j] = best;
        }
    }
    rows[a.len()][b.len()]
}

/// The type a message names: a type alias with the type it stands for, such as
/// `Money (Decimal(15, 2))`; any other type by its name.
#[must_use]
pub fn shown_type_name(ast: &Ast, value_type: &ValueType) -> String {
    let resolved = &value_type.resolved_type;
    match resolved
        .definition
        .filter(|_| resolved.kind == TypeKind::TypeAlias)
        .and_then(|definition| ast.cast::<TypeDef>(definition))
    {
        Some(definition) => format!(
            "{} ({})",
            resolved.name,
            _type_expression_text(ast, ast.get(definition).base)
        ),
        None => resolved.name.clone(),
    }
}

/// py: `semantic/expressions.py:6614`
#[must_use]
pub fn _type_expression_text(ast: &Ast, type_expr: Id<TypeExpr>) -> String {
    let node = ast.get(type_expr);
    let mut text = node.name.clone();
    if !node.arguments.is_empty() {
        let arguments: Vec<String> = node
            .arguments
            .iter()
            .map(|&argument| _type_argument_text(ast, argument))
            .collect();
        text.push_str(&format!("({})", arguments.join(", ")));
    }
    if node.nullability == Nullability::Nullable {
        return format!("{text} | None");
    }
    text
}

/// py: `semantic/expressions.py:6625`
#[must_use]
pub fn _type_argument_text(ast: &Ast, argument: Id<TypeArgument>) -> String {
    let node = ast.get(argument);
    let text = match node.value {
        Expr::LiteralExpr(id) => match &ast.get(id).value {
            LiteralValue::Int(value) => value.decimal_unlimited(),
            LiteralValue::Float(value) => pyvalue::float::repr(*value),
            LiteralValue::Decimal(value) => value.format_f(),
            _ => "...".to_owned(),
        },
        _ => "...".to_owned(),
    };
    match &node.name {
        None => text,
        Some(name) => format!("{name} = {text}"),
    }
}

/// py: `semantic/expressions.py:6637`
#[must_use]
pub fn _unknown_field_diagnostic(ast: &Ast, expression: Expr) -> Arc<Diagnostic> {
    let name = match expression {
        Expr::NameExpr(id) => ast.get(id).name.clone(),
        Expr::DottedNameExpr(id) => ast.get(id).parts.join("."),
        _ => unreachable!("a name or dotted name"),
    };
    Arc::new(Diagnostic::new(
        "PIE-S2102",
        Severity::Error,
        format!("Unknown field: {name}"),
        _span_location(span_of(ast, expression)),
        None,
    ))
}

/// `_unknown_field_diagnostic` with the field of `row_schema` that the read may mean
/// (`row_lookup::near_read`) as its hint.
#[must_use]
pub fn _unknown_field_near_diagnostic(
    ast: &Ast,
    expression: Expr,
    row_schema: &RowSchema,
    qualifier: &str,
) -> Arc<Diagnostic> {
    let diagnostic = _unknown_field_diagnostic(ast, expression);
    let parts = match expression {
        Expr::NameExpr(id) => vec![ast.get(id).name.clone()],
        Expr::DottedNameExpr(id) => ast.get(id).parts.clone(),
        _ => return diagnostic,
    };
    let way = row_read_way(ast, &parts, row_schema);
    if way.is_some() {
        return with_way(diagnostic, way);
    }
    match crate::semantic::row_lookup::near_read(row_schema, &parts, qualifier) {
        None => diagnostic,
        Some(read) => with_near_read_hint(ast, expression, &diagnostic, &read),
    }
}

mod hints;
pub use hints::{
    _AGGREGATE_NAMES, _GROUP_TEST_HABITS, _SQL_ONLY_NAMES, _names_window_output,
    _unknown_function_diagnostic, condition_way, encloses, junction_way, order_output_ambiguity,
    order_output_ambiguity_diagnostic, qualify_output_ambiguity, read_way, row_read_way,
    unique_key, with_near_name_hint, with_near_read_hint,
};
use hints::{operand_condition_way, repeated_text_way, rounding_way};
pub(crate) use hints::{written_comparison, written_name, written_operand};

/// py: `semantic/expressions.py:6929` under the open `_builtin_shadows` scope.
#[must_use]
pub fn is_unknown_function_call(ast: &Ast, expression: Id<CallExpr>) -> bool {
    is_unknown_function_call_in(ast, &ShadowScope::current(), expression)
}

/// py: `semantic/expressions.py:6929`
#[must_use]
pub fn is_unknown_function_call_in(
    ast: &Ast,
    shadows: &ShadowScope,
    expression: Id<CallExpr>,
) -> bool {
    let name = _callee_name(ast, expression);
    // A file that is checked alone does not see the body of a def that it imports.
    let imported = || {
        let path = &ast.get(expression).span.path;
        (shadows.imports(ast).iter()).any(|(file, kind, bound)| {
            (file, kind, bound) == (path, &ModuleDeclarationKind::Def, &name)
        })
    };
    (name == "concat" && in_concat_file(shadows, ast, expression.raw()))
        || (GROUPING_FLAG_NAMES.contains(&name.as_str()) && imported())
        || !(is_builtin_function_name(&name)
            || is_semantic_aggregate_call(ast, Expr::CallExpr(expression))
            || crate::semantic::window_semantics::WINDOW_FUNCTION_NAMES.contains(&name.as_str()))
}

/// py: `semantic/expressions.py:6943`
#[must_use]
pub fn builtin_call_signature(
    ast: &Ast,
    shadows: &ShadowScope,
    call: Id<CallExpr>,
) -> Option<Arc<BuiltinFunction>> {
    let name = _callee_name(ast, call);
    if name == "concat" && in_concat_file(shadows, ast, call.raw()) {
        return None;
    }
    builtin_signature(
        &name,
        i64::try_from(ast.get(call).arguments.len()).unwrap_or(i64::MAX),
    )
}

/// py: `semantic/expressions.py:7025`
#[must_use]
pub fn _window_without_spec_diagnostic(
    ast: &Ast,
    expression: Id<CallExpr>,
    function_name: &str,
) -> Arc<Diagnostic> {
    let arguments = if ast.get(expression).arguments.is_empty() {
        ""
    } else {
        "..."
    };
    let call = format!("{function_name}({arguments})");
    _call_diagnostic(
        ast,
        expression,
        "PIE-S2103",
        &format!(
            "Window function needs a `window` specification: {function_name} (write `{call} window(order by ...)` in a SELECT item)"
        ),
    )
}

/// Why a call of `grouping` or `grouping_id` with another number of keys is refused.
fn _grouping_flag_diagnostic(ast: &Ast, call: Id<CallExpr>, name: &str) -> Arc<Diagnostic> {
    let message = match (name, ast.get(call).arguments.len()) {
        ("grouping_id", 0) => {
            "Invalid arguments for function grouping_id: expected at least 1, got 0".to_owned()
        }
        ("grouping_id", count) => format!(
            "Invalid arguments for function grouping_id: expected at most {MOST_FLAGS}, got {count}"
        ),
        (_, 0) => "Invalid arguments for function grouping: expected 1, got 0".to_owned(),
        (_, count) => format!(
            "Invalid arguments for function grouping: expected 1, got {count}; write \
             grouping_id(...) for the flags of several keys"
        ),
    };
    _call_diagnostic(ast, call, "PIE-S2104", &message)
}

/// py: `semantic/expressions.py:7042`
#[must_use]
pub fn _wrong_arity_diagnostic(
    ast: &Ast,
    expression: Id<CallExpr>,
    signature: &BuiltinFunction,
) -> Arc<Diagnostic> {
    let arguments = ast.get(expression).arguments.len();
    // A missing `lpad` fill has no default, unlike Python's and SQL's.
    let fill = if signature.name == "lpad" && arguments == 2 {
        format!("; {_LPAD_FILL_HINT}")
    } else {
        String::new()
    };
    // Python's `replace` takes the number of times.
    let way = (signature.name == "replace" && arguments == 4)
        .then(|| {
            let written = ast.get(expression).arguments[..3].iter();
            let operands: Vec<_> = written.map(|&part| written_operand(ast, part)).collect();
            python_words::way(Kind::Operator, "replace count", "", &operands).map(|way| way.text)
        })
        .flatten();
    let refusal = _call_diagnostic(
        ast,
        expression,
        "PIE-S2104",
        &format!(
            "Invalid arguments for function {}: expected {}, got {arguments}{fill}",
            signature.name,
            match signature.name.as_str() {
                "instant" | "date_bin" => "2 or 3".to_owned(),
                _ => signature.parameter_types.len().to_string(),
            }
        ),
    );
    with_way(refusal, way)
}

/// py: `semantic/expressions.py:7064`
#[must_use]
pub fn _wrong_argument_type_diagnostic(
    ast: &Ast,
    expression: Id<CallExpr>,
    signature: &BuiltinFunction,
    position: usize,
    expected_name: &str,
    actual_name: &str,
) -> Arc<Diagnostic> {
    _call_diagnostic(
        ast,
        expression,
        "PIE-S2104",
        &format!(
            "Invalid argument type for function {} at position {position}: expected {expected_name}, got {actual_name}",
            signature.name
        ),
    )
}

/// py: `semantic/expressions.py:7084`
#[must_use]
pub fn _call_diagnostic(
    ast: &Ast,
    expression: Id<CallExpr>,
    code: &str,
    message: &str,
) -> Arc<Diagnostic> {
    Arc::new(Diagnostic::new(
        code,
        Severity::Error,
        message,
        _span_location(&ast.get(expression).span),
        None,
    ))
}
