//! Mirror of `pietto.semantic.aggregates` (`src/pietto/semantic/aggregates.py`, 1635 lines; Pietto 191f0eed).

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::{Arc, LazyLock};

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, BetweenExpr, BinaryExpr, CallExpr, CastExpr, ComparisonExpr, ConditionalExpr, Expr,
    GeneratorExpr, Id, IsNullExpr, LiteralValue, MembershipExpr, NameOrDotted, Nullability,
    OrderItem, RelationMembershipExpr, UnaryExpr,
};
use pietto_diag::errors::{Diagnostic, Severity};
use pyvalue::decimal::PyDecimal;

use crate::semantic::catalog::GROUPING_FLAG_NAMES;
use crate::semantic::constant_expressions::constant_value;
use crate::semantic::decimal_quotients::{Core, Fraction, unrounded};
use crate::semantic::decimal_rounding::Rounding;
use crate::semantic::decimal_types::{self, Computed, DecimalType, TooFine};
use crate::semantic::expressions::{
    _fits_parameters, as_written, expression_text, unique_key, with_suggestion, with_way,
    written_comparison, written_name, written_operand,
};
use crate::semantic::grouping_sets::{is_flag, name_of};
use crate::semantic::model::{
    EffectiveNullability, ResolvedType, RowSchema, TypeKind, ValueType, ValueTypeKind,
};
use crate::semantic::type_aliases::DepthExceeded;
use crate::semantic::window_semantics::WINDOW_FUNCTION_NAMES;
use pietto_diag::python_words::{self, Kind, Order, ordered_way};

/// py: `semantic/aggregates.py:37`
pub const COUNT_AGGREGATE_NAME: &str = "count";
/// py: `semantic/aggregates.py:38`
pub const COUNT_DISTINCT_AGGREGATE_NAME: &str = "count_distinct";
/// py: `semantic/aggregates.py:39`
pub const SUM_AGGREGATE_NAME: &str = "sum";
/// py: `semantic/aggregates.py:40`
pub const AVG_AGGREGATE_NAME: &str = "avg";
/// py: `semantic/aggregates.py:41`
pub const STRING_AGGREGATE_NAME: &str = "string_agg";
/// py: `semantic/aggregates.py:44` (a frozenset: membership only)
pub const AGGREGATE_NAMES: &[&str] = &[
    COUNT_AGGREGATE_NAME,
    SUM_AGGREGATE_NAME,
    AVG_AGGREGATE_NAME,
    STRING_AGGREGATE_NAME,
];
/// py: `semantic/aggregates.py:53`
pub const MIN_AGGREGATE_NAME: &str = "min";
/// py: `semantic/aggregates.py:54`
pub const MAX_AGGREGATE_NAME: &str = "max";
/// The aggregates that take a conditional as their argument.
pub const CONDITIONAL_AGGREGATE_NAMES: &[&str] = &[
    COUNT_AGGREGATE_NAME,
    COUNT_DISTINCT_AGGREGATE_NAME,
    SUM_AGGREGATE_NAME,
    AVG_AGGREGATE_NAME,
    MIN_AGGREGATE_NAME,
    MAX_AGGREGATE_NAME,
];
/// py: `semantic/aggregates.py:57`
pub const STDDEV_AGGREGATE_NAME: &str = "stddev";
/// py: `semantic/aggregates.py:61`
pub const VARIANCE_AGGREGATE_NAME: &str = "variance";
/// py: `semantic/aggregates.py:62`
pub const PVARIANCE_AGGREGATE_NAME: &str = "pvariance";
/// py: `semantic/aggregates.py:63`
pub const PSTDEV_AGGREGATE_NAME: &str = "pstdev";
/// py: `semantic/aggregates.py:68`
pub const MEDIAN_AGGREGATE_NAME: &str = "median";
/// py: `semantic/aggregates.py:69`
pub const QUANTILE_AGGREGATE_NAME: &str = "quantile";
/// py: `semantic/aggregates.py:71`
pub const FLOAT_STATISTIC_AGGREGATE_NAMES: &[&str] = &[
    STDDEV_AGGREGATE_NAME,
    VARIANCE_AGGREGATE_NAME,
    PVARIANCE_AGGREGATE_NAME,
    PSTDEV_AGGREGATE_NAME,
    MEDIAN_AGGREGATE_NAME,
    QUANTILE_AGGREGATE_NAME,
];
/// py: `semantic/aggregates.py:83`
pub const GROUP_TEST_AGGREGATE_NAMES: &[&str] = &["any", "all"];
/// py: `semantic/aggregates.py:87`
pub const FIRST_AGGREGATE_NAME: &str = "first";
/// py: `semantic/aggregates.py:88`
pub const LAST_AGGREGATE_NAME: &str = "last";
/// py: `semantic/aggregates.py:89`
pub const ORDERED_VALUE_AGGREGATE_NAMES: &[&str] = &[FIRST_AGGREGATE_NAME, LAST_AGGREGATE_NAME];
/// Whether a row that a JOIN repeats changes an aggregate of a value: `min`, `max`,
/// `count_distinct`, `any` and `all` read a set of values, `first` and `last` prove their order, and a
/// flag of a grouping set reads no row. A compiled query has a name of its own for a `count_distinct` of
/// several values.
#[must_use]
pub fn counts_each_row(function_name: &str) -> bool {
    ![
        MIN_AGGREGATE_NAME,
        MAX_AGGREGATE_NAME,
        COUNT_DISTINCT_AGGREGATE_NAME,
        "count_distinct_tuple",
    ]
    .contains(&function_name)
        && !GROUP_TEST_AGGREGATE_NAMES.contains(&function_name)
        && !ORDERED_VALUE_AGGREGATE_NAMES.contains(&function_name)
        && !GROUPING_FLAG_NAMES.contains(&function_name)
}
/// py: `semantic/aggregates.py:91`
pub const ORDERED_AGGREGATE_NAMES: &[&str] = &[
    STRING_AGGREGATE_NAME,
    FIRST_AGGREGATE_NAME,
    LAST_AGGREGATE_NAME,
];
/// py: `semantic/aggregates.py:94`
pub const INTERNAL_ORDER_ONLY: &str =
    "Internal ORDER BY is only supported by string_agg, first and last";
/// py: `semantic/aggregates.py:97`
pub const SEMANTIC_AGGREGATE_NAMES: &[&str] = &[
    COUNT_AGGREGATE_NAME,
    SUM_AGGREGATE_NAME,
    AVG_AGGREGATE_NAME,
    STRING_AGGREGATE_NAME,
    COUNT_DISTINCT_AGGREGATE_NAME,
    MIN_AGGREGATE_NAME,
    MAX_AGGREGATE_NAME,
    STDDEV_AGGREGATE_NAME,
    VARIANCE_AGGREGATE_NAME,
    PVARIANCE_AGGREGATE_NAME,
    PSTDEV_AGGREGATE_NAME,
    MEDIAN_AGGREGATE_NAME,
    QUANTILE_AGGREGATE_NAME,
    FIRST_AGGREGATE_NAME,
    LAST_AGGREGATE_NAME,
];
/// py: `semantic/aggregates.py:106`
pub const LET_EXPANDABLE_AGGREGATE_ARGUMENT_NAMES: &[&str] = &[
    COUNT_AGGREGATE_NAME,
    COUNT_DISTINCT_AGGREGATE_NAME,
    SUM_AGGREGATE_NAME,
    AVG_AGGREGATE_NAME,
    STRING_AGGREGATE_NAME,
    FIRST_AGGREGATE_NAME,
    LAST_AGGREGATE_NAME,
    "grouping",
    "grouping_id",
];

fn builtin(name: &str, nullability: EffectiveNullability) -> Arc<ValueType> {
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

/// py: `semantic/aggregates.py:117`
pub static COUNT_VALUE_TYPE: LazyLock<Arc<ValueType>> =
    LazyLock::new(|| builtin("Int", EffectiveNullability::NonNull));
/// py: `semantic/aggregates.py:121`
pub static INT_NULLABLE_VALUE_TYPE: LazyLock<Arc<ValueType>> =
    LazyLock::new(|| builtin("Int", EffectiveNullability::Nullable));
/// py: `semantic/aggregates.py:125`
pub static BOOL_VALUE_TYPE: LazyLock<Arc<ValueType>> =
    LazyLock::new(|| builtin("Bool", EffectiveNullability::NonNull));
/// py: `semantic/aggregates.py:129`
pub static FLOAT_NULLABLE_VALUE_TYPE: LazyLock<Arc<ValueType>> =
    LazyLock::new(|| builtin("Float", EffectiveNullability::Nullable));
/// py: `semantic/aggregates.py:133`
pub static DECIMAL_NULLABLE_VALUE_TYPE: LazyLock<Arc<ValueType>> =
    LazyLock::new(|| builtin("Decimal", EffectiveNullability::Nullable));
/// py: `semantic/aggregates.py:137`
pub static _TEXT_VALUE_TYPE: LazyLock<Arc<ValueType>> =
    LazyLock::new(|| builtin("Text", EffectiveNullability::Nullable));

/// py: `semantic/aggregates.py:143` (`_KNOWN_EXPRESSIONS`): every `Expression` class but `CollectRelationExpr`.
pub fn _known_expression(expression: Expr) -> bool {
    !matches!(expression, Expr::CollectRelationExpr(_))
}

fn call_of(expression: Expr) -> Option<Id<CallExpr>> {
    match expression {
        Expr::CallExpr(id) => Some(id),
        _ => None,
    }
}

pub(crate) fn simple_callee(ast: &Ast, call: Id<CallExpr>) -> Option<&str> {
    match ast.get(call).callee {
        NameOrDotted::NameExpr(name) => Some(&ast.get(name).name),
        NameOrDotted::DottedNameExpr(_) => None,
    }
}

/// py: `semantic/aggregates.py:169` — a source-level name for a simple or dotted call target.
pub fn callee_name(ast: &Ast, expression: Id<CallExpr>) -> String {
    match ast.get(expression).callee {
        NameOrDotted::NameExpr(name) => ast.get(name).name.clone(),
        NameOrDotted::DottedNameExpr(dotted) => ast.get(dotted).parts.join("."),
    }
}

/// py: `semantic/aggregates.py:177`
pub fn is_count_aggregate_call(ast: &Ast, expression: Expr) -> bool {
    aggregate_call_name(ast, expression).as_deref() == Some(COUNT_AGGREGATE_NAME)
}

/// py: `semantic/aggregates.py:183`
pub fn aggregate_call_name(ast: &Ast, expression: Expr) -> Option<String> {
    let call = call_of(expression)?;
    let name = simple_callee(ast, call)?;
    (AGGREGATE_NAMES.contains(&name) && list_generator_of(ast, expression).is_none())
        .then(|| name.to_owned())
}

/// py: `semantic/aggregates.py:196`. A flag of a key is a value of a group as an aggregate is.
pub fn semantic_aggregate_call_name(ast: &Ast, expression: Expr) -> Option<String> {
    let call = call_of(expression)?;
    let name = simple_callee(ast, call)?;
    if list_generator_of(ast, expression).is_some() {
        return None;
    }
    (SEMANTIC_AGGREGATE_NAMES.contains(&name)
        || (GROUP_TEST_AGGREGATE_NAMES.contains(&name) && _generator_argument(ast, call).is_some())
        || is_flag(ast, expression))
    .then(|| name.to_owned())
}

/// py: `semantic/aggregates.py:213` — the generator of a `sum` or `any` call
/// over a row's collected field (`c.xs`); else None.
pub fn list_generator_of(ast: &Ast, expression: Expr) -> Option<Id<GeneratorExpr>> {
    let call = call_of(expression)?;
    if !matches!(simple_callee(ast, call), Some(SUM_AGGREGATE_NAME | "any")) {
        return None;
    }
    let generator = _generator_argument(ast, call)?;
    ast.get(generator)
        .source_read
        .is_some()
        .then_some(generator)
}

/// py: `semantic/aggregates.py:229`
pub fn is_aggregate_call(ast: &Ast, expression: Expr) -> bool {
    aggregate_call_name(ast, expression).is_some()
}

/// py: `semantic/aggregates.py:235`
pub fn is_semantic_aggregate_call(ast: &Ast, expression: Expr) -> bool {
    semantic_aggregate_call_name(ast, expression).is_some()
}

/// Whether a call aggregates rows. `max(a, b)` and `min(a, b)`, which later stand as the
/// conditionals that they mean, name an aggregate and are none.
pub fn aggregates_rows(ast: &Ast, expression: Expr) -> bool {
    let compares = call_of(expression).is_some_and(|call| {
        let node = ast.get(call);
        node.arguments.len() == 2
            && node.aggregate_order_by.is_empty()
            && matches!(
                simple_callee(ast, call),
                Some(MAX_AGGREGATE_NAME | MIN_AGGREGATE_NAME)
            )
    });
    !compares && is_semantic_aggregate_call(ast, expression)
}

/// `expression` and the expressions below it in source order, what is below each once: a `let`
/// written in place is one node for all its readers, so a chain of them that each read the last
/// twice has few nodes, but a path to the first for each of 2^n readings.
pub fn expressions_below(ast: &Ast, expression: Expr) -> impl Iterator<Item = Expr> + '_ {
    let (mut pending, mut seen) = (vec![expression], HashSet::new());
    std::iter::from_fn(move || {
        let node = pending.pop()?;
        let children = child_expressions(ast, node);
        if !children.is_empty() && seen.insert(node) {
            pending.extend(children.into_iter().rev());
        }
        Some(node)
    })
}

/// py: `semantic/aggregates.py:241`
pub fn contains_aggregate(ast: &Ast, expression: Expr) -> bool {
    expressions_below(ast, expression).any(|node| is_aggregate_call(ast, node))
}

/// py: `semantic/aggregates.py:249`
pub fn contains_semantic_aggregate(ast: &Ast, expression: Expr) -> bool {
    expressions_below(ast, expression).any(|node| is_semantic_aggregate_call(ast, node))
}

/// [`contains_semantic_aggregate`] counting Python's frames as CPython 3.13.13 pushes them, with
/// `frames` left (its own included): `Err` where Python raises RecursionError. A level is 2
/// frames (the call and its `any` genexpr). Below a node, `is_semantic_aggregate_call` calls
/// `semantic_aggregate_call_name`, which for a call of a simple name calls `list_generator_of`,
/// which for `sum` or `any` calls `_generator_argument`; a call's `child_expressions` runs that
/// name test once more, inside `aggregate_order_expressions`.
pub fn contains_semantic_aggregate_within(
    ast: &Ast,
    expression: Expr,
    frames: u32,
) -> Result<bool, DepthExceeded> {
    let call = call_of(expression);
    let name_frames = match call.and_then(|call| simple_callee(ast, call)) {
        Some(SUM_AGGREGATE_NAME | "any") => 3,
        Some(_) => 2,
        None => 1,
    };
    if frames < 2 + name_frames {
        return Err(DepthExceeded);
    }
    if is_semantic_aggregate_call(ast, expression) {
        return Ok(true);
    }
    if call.is_some() && frames < 3 + name_frames {
        return Err(DepthExceeded);
    }
    for child in child_expressions(ast, expression) {
        if contains_semantic_aggregate_within(ast, child, frames - 2)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// py: `semantic/aggregates.py:259` — the first aggregate call in source traversal order.
pub fn first_aggregate_call(ast: &Ast, expression: Expr) -> Option<Id<CallExpr>> {
    first_call(ast, expression, is_aggregate_call)
}

/// py: `semantic/aggregates.py:272`
pub fn first_semantic_aggregate_call(ast: &Ast, expression: Expr) -> Option<Id<CallExpr>> {
    first_call(ast, expression, is_semantic_aggregate_call)
}

fn first_call(ast: &Ast, expression: Expr, found: fn(&Ast, Expr) -> bool) -> Option<Id<CallExpr>> {
    expressions_below(ast, expression)
        .find(|node| found(ast, *node))
        .and_then(call_of)
}

/// py: `semantic/aggregates.py:285`
pub fn nested_aggregate(ast: &Ast, expression: Expr) -> Option<Id<CallExpr>> {
    _nested_aggregate(ast, expression, false)
}

/// py: `semantic/aggregates.py:291`
pub fn _nested_aggregate(
    ast: &Ast,
    expression: Expr,
    inside_aggregate: bool,
) -> Option<Id<CallExpr>> {
    let is_aggregate = is_aggregate_call(ast, expression);
    if is_aggregate && inside_aggregate {
        return call_of(expression);
    }
    child_expressions(ast, expression)
        .into_iter()
        .find_map(|child| _nested_aggregate(ast, child, inside_aggregate || is_aggregate))
}

/// py: `semantic/aggregates.py:310`
pub fn nested_semantic_aggregate(ast: &Ast, expression: Expr) -> Option<Id<CallExpr>> {
    _nested_semantic_aggregate(ast, expression, false)
}

/// py: `semantic/aggregates.py:316`
pub fn _nested_semantic_aggregate(
    ast: &Ast,
    expression: Expr,
    inside_aggregate: bool,
) -> Option<Id<CallExpr>> {
    let is_aggregate = aggregates_rows(ast, expression);
    if is_aggregate && inside_aggregate {
        return call_of(expression);
    }
    child_expressions(ast, expression)
        .into_iter()
        .find_map(|child| _nested_semantic_aggregate(ast, child, inside_aggregate || is_aggregate))
}

/// py: `semantic/aggregates.py:335` — the direct aggregate, key and literal leaves of a scalar composition.
pub fn aggregate_composition_leaves(ast: &Ast, expression: Expr) -> Option<Vec<Expr>> {
    if aggregates_rows(ast, expression)
        || matches!(
            expression,
            Expr::NameExpr(_)
                | Expr::DottedNameExpr(_)
                | Expr::LiteralExpr(_)
                | Expr::ParameterRefExpr(_)
        )
    {
        return Some(vec![expression]);
    }
    let composes = match expression {
        Expr::CallExpr(id) => ast.get(id).aggregate_order_by.is_empty(),
        Expr::BinaryExpr(_)
        | Expr::UnaryExpr(_)
        | Expr::CastExpr(_)
        | Expr::ConditionalExpr(_)
        | Expr::ComparisonExpr(_)
        | Expr::BetweenExpr(_)
        | Expr::IsNullExpr(_)
        | Expr::MembershipExpr(_) => true,
        _ => false,
    };
    if !composes {
        return None;
    }
    let mut leaves = Vec::new();
    for child in child_expressions(ast, expression) {
        leaves.extend(aggregate_composition_leaves(ast, child)?);
    }
    Some(leaves)
}

/// The first form of an output that `aggregate_composition_leaves` does not take, as a message
/// names it.
pub fn refused_output_form(ast: &Ast, expression: Expr) -> Option<&'static str> {
    if aggregates_rows(ast, expression) {
        return None;
    }
    match expression {
        Expr::AnyExpr(_) => Some("`any(...)` over a relation"),
        Expr::RelationExistsExpr(_) => Some("`exists`"),
        Expr::RelationMembershipExpr(_) => Some("`in` over a relation"),
        Expr::RelationScalarExpr(_) => Some("`scalar`"),
        Expr::CollectRelationExpr(_) => Some("`collect`"),
        Expr::WindowExpr(_) => Some("a window"),
        Expr::CapturedFieldExpr(_) => Some("a field of the query around it"),
        Expr::GeneratorExpr(_) => Some("a generator"),
        Expr::CallExpr(id) if !ast.get(id).aggregate_order_by.is_empty() => {
            Some("a call with `order by`")
        }
        _ => (child_expressions(ast, expression).into_iter())
            .find_map(|child| refused_output_form(ast, child)),
    }
}

/// Whether an output is the same value for every row: literals and parameters, and what scalar
/// operations make of them.
pub fn is_constant_output(ast: &Ast, expression: Expr) -> bool {
    aggregate_composition_leaves(ast, expression).is_some_and(|leaves| {
        (leaves.iter()).all(|leaf| matches!(leaf, Expr::LiteralExpr(_) | Expr::ParameterRefExpr(_)))
    })
}

/// Whether each aggregate of a composition has a type. Its own value can have none: a quotient of
/// a Decimal aggregate does not.
pub fn composes_typed_aggregates(
    ast: &Ast,
    expression: Expr,
    value_types: &IndexMap<Expr, Arc<ValueType>>,
) -> bool {
    let typed = |leaf: &Expr| {
        !is_semantic_aggregate_call(ast, *leaf)
            || (value_types.get(leaf)).is_some_and(|found| found.kind == ValueTypeKind::Known)
    };
    contains_semantic_aggregate(ast, expression)
        && aggregate_composition_leaves(ast, expression)
            .is_some_and(|leaves| leaves.iter().all(typed))
}

/// py: `semantic/aggregates.py:361` — immediate expression children for supported AST nodes.
pub fn child_expressions(ast: &Ast, expression: Expr) -> Vec<Expr> {
    match expression {
        Expr::CallExpr(id) => {
            let mut children = ast.get(id).arguments.clone();
            children.extend(aggregate_order_expressions(ast, id));
            children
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
        Expr::RelationMembershipExpr(id) => vec![ast.get(id).value],
        Expr::CastExpr(id) => vec![ast.get(id).value],
        Expr::BinaryExpr(id) => vec![ast.get(id).left, ast.get(id).right],
        Expr::ComparisonExpr(id) => vec![ast.get(id).left, ast.get(id).right],
        Expr::BetweenExpr(id) => {
            let node = ast.get(id);
            vec![node.value, node.lower, node.upper]
        }
        Expr::IsNullExpr(id) => vec![ast.get(id).value],
        Expr::GeneratorExpr(id) => {
            // A list generator's body and test read its element, not the row:
            // its one row read is the collected field.
            let node = ast.get(id);
            match node.source_read {
                Some(read) => vec![Expr::DottedNameExpr(read)],
                None => node.operands(),
            }
        }
        Expr::LiteralExpr(_)
        | Expr::NameExpr(_)
        | Expr::DottedNameExpr(_)
        | Expr::WindowExpr(_)
        | Expr::ParameterRefExpr(_)
        | Expr::RelationExistsExpr(_)
        | Expr::CollectRelationExpr(_)
        | Expr::AnyExpr(_)
        | Expr::RelationScalarExpr(_)
        | Expr::CapturedFieldExpr(_) => vec![],
    }
}

/// py: `semantic/aggregates.py:409`
///
/// # Panics
/// `AssertionError` for an unsupported aggregate function, as Python.
pub fn expected_aggregate_arity(function_name: &str) -> i64 {
    match function_name {
        COUNT_AGGREGATE_NAME => 0,
        SUM_AGGREGATE_NAME | AVG_AGGREGATE_NAME => 1,
        _ => panic!("Unsupported aggregate function: {function_name}"),
    }
}

/// py: `semantic/aggregates.py:419`
///
/// # Panics
/// `AssertionError` for an unsupported aggregate function, as Python.
pub fn expected_semantic_aggregate_arity(function_name: &str) -> i64 {
    if matches!(
        function_name,
        STRING_AGGREGATE_NAME | QUANTILE_AGGREGATE_NAME
    ) {
        return 2;
    }
    if AGGREGATE_NAMES.contains(&function_name) {
        return expected_aggregate_arity(function_name);
    }
    if [
        COUNT_DISTINCT_AGGREGATE_NAME,
        MIN_AGGREGATE_NAME,
        MAX_AGGREGATE_NAME,
    ]
    .contains(&function_name)
        || FLOAT_STATISTIC_AGGREGATE_NAMES.contains(&function_name)
        || GROUP_TEST_AGGREGATE_NAMES.contains(&function_name)
        || ORDERED_VALUE_AGGREGATE_NAMES.contains(&function_name)
        || GROUPING_FLAG_NAMES.contains(&function_name)
    {
        return 1;
    }
    panic!("Unsupported aggregate function: {function_name}")
}

/// py: `semantic/aggregates.py:442`
pub fn expected_semantic_aggregate_arities(function_name: &str) -> Vec<i64> {
    if function_name == COUNT_AGGREGATE_NAME {
        return vec![0, 1];
    }
    vec![expected_semantic_aggregate_arity(function_name)]
}

/// py: `semantic/aggregates.py:450` — ordered keys only for the aggregate that owns that syntax.
pub fn aggregate_order_expressions(ast: &Ast, expression: Id<CallExpr>) -> Vec<Expr> {
    let name = semantic_aggregate_call_name(ast, Expr::CallExpr(expression));
    if !name.is_some_and(|name| ORDERED_AGGREGATE_NAMES.contains(&name.as_str())) {
        return vec![];
    }
    ast.get(expression)
        .aggregate_order_by
        .iter()
        .map(|&item| ast.get(item).expression)
        .collect()
}

/// py: `semantic/aggregates.py:458`
pub fn is_supported_semantic_aggregate_arity(function_name: &str, arity: i64) -> bool {
    if matches!(function_name, COUNT_DISTINCT_AGGREGATE_NAME | "grouping_id") {
        return arity >= 1;
    }
    expected_semantic_aggregate_arities(function_name).contains(&arity)
}

/// py: `semantic/aggregates.py:470`
pub fn is_count_distinct_tuple(ast: &Ast, expression: Expr) -> bool {
    semantic_aggregate_call_name(ast, expression).as_deref() == Some(COUNT_DISTINCT_AGGREGATE_NAME)
        && call_of(expression).is_some_and(|call| ast.get(call).arguments.len() > 1)
}

fn field_parts(ast: &Ast, field: Expr) -> Vec<String> {
    match field {
        Expr::NameExpr(id) => vec![ast.get(id).name.clone()],
        Expr::DottedNameExpr(id) => ast.get(id).parts.clone(),
        _ => unreachable!("a direct field argument"),
    }
}

/// py: `semantic/aggregates.py:480` — the first refused argument of `count_distinct(a, b, ...)`.
///
/// # Panics
/// When `argument_types` and the arguments differ in length (`zip(strict=True)`).
pub fn count_distinct_tuple_diagnostic(
    ast: &mut Ast,
    expression: Id<CallExpr>,
    argument_types: &[Option<Arc<ValueType>>],
    let_expansions: Option<&IndexMap<String, Expr>>,
) -> Option<Arc<Diagnostic>> {
    let arguments = ast.get(expression).arguments.clone();
    assert_eq!(
        arguments.len(),
        argument_types.len(),
        "zip() arguments differ in length"
    );
    let mut written: Vec<(Vec<String>, bool)> = Vec::new();
    for (&argument, argument_type) in arguments.iter().zip(argument_types) {
        let field = effective_semantic_aggregate_argument_expression(
            ast,
            COUNT_DISTINCT_AGGREGATE_NAME,
            argument,
            let_expansions,
        );
        if !is_direct_field_argument(field) {
            return Some(_diagnostic(
                ast,
                argument,
                "PIE-S2315",
                "Aggregate function count_distinct of several columns requires a direct field for each argument; \
                 expression arguments are not supported",
                None,
            ));
        }
        let parts = field_parts(ast, field);
        // A bare name that reads a field reads the one input field so named,
        // which a read qualified by its binding (`sales.pot` beside `pot`)
        // names too; an unknown or ambiguous read is its own error alone.
        let read = argument_type
            .as_ref()
            .is_none_or(|t| t.kind == ValueTypeKind::Known);
        let first = written.iter().find(|(key, key_read)| {
            *key == parts
                || (read
                    && *key_read
                    && BTreeSet::from([key.len(), parts.len()]) == BTreeSet::from([1, 2])
                    && key.last() == parts.last())
        });
        if let Some((first, _)) = first {
            let first = first.join(".");
            let hint = if arguments.len() == 2 {
                format!("write `count_distinct({first})`")
            } else {
                "write each column once".to_owned()
            };
            return Some(_diagnostic(
                ast,
                argument,
                "PIE-S2104",
                &format!(
                    "Invalid arguments for aggregate count_distinct: {first} is written twice"
                ),
                Some(&hint),
            ));
        }
        written.push((parts, read));
    }
    for (&argument, argument_type) in arguments.iter().zip(argument_types) {
        if let Some(argument_type) = argument_type
            && argument_type.kind == ValueTypeKind::Known
            && !is_supported_count_distinct_argument(argument_type)
        {
            return Some(_diagnostic(
                ast,
                argument,
                "PIE-S2314",
                &format!(
                    "Aggregate function count_distinct expects Bool, Int, Float, Decimal, Text, Date, Timestamp, \
                     Duration, Instant, or UUID field argument, got {}",
                    argument_type.resolved_type.name
                ),
                None,
            ));
        }
    }
    None
}

/// py: `semantic/aggregates.py:558`
pub fn is_direct_field_argument(expression: Expr) -> bool {
    matches!(expression, Expr::NameExpr(_) | Expr::DottedNameExpr(_))
}

/// Only a checked, single-input aggregate projection may take an arithmetic
/// extremum. JOINs, windows and open rows keep their own argument rules.
pub fn accepts_projection_argument(
    ast: &mut Ast,
    function_name: &str,
    expression: Expr,
    value_type: &ValueType,
    let_expansions: Option<&IndexMap<String, Expr>>,
    single_known_input: bool,
) -> bool {
    if single_known_input
        && matches!(function_name, MIN_AGGREGATE_NAME | MAX_AGGREGATE_NAME)
        && !is_direct_field_argument(expression)
    {
        let value = effective_semantic_aggregate_argument_expression(
            ast,
            function_name,
            expression,
            let_expansions,
        );
        if !matches!(value, Expr::ConditionalExpr(_)) {
            return is_supported_extrema_argument(value_type) && is_field_arithmetic(ast, value);
        }
    }
    is_supported_semantic_aggregate_argument_expression(
        ast,
        function_name,
        expression,
        value_type,
        let_expansions,
        false,
    )
}

/// py: `semantic/aggregates.py:564` — whether an aggregate accepts this
/// argument expression; with `form_only`, whether it accepts its form.
pub fn is_supported_semantic_aggregate_argument_expression(
    ast: &mut Ast,
    function_name: &str,
    expression: Expr,
    value_type: &ValueType,
    let_expansions: Option<&IndexMap<String, Expr>>,
    form_only: bool,
) -> bool {
    if GROUPING_FLAG_NAMES.contains(&function_name) {
        // It names a key, computed or not, and reads no value.
        return value_type.kind == ValueTypeKind::Known;
    }
    let expression = effective_semantic_aggregate_argument_expression(
        ast,
        function_name,
        expression,
        let_expansions,
    );
    if is_direct_field_argument(expression) {
        return is_supported_semantic_aggregate_argument(function_name, value_type);
    }
    if matches!(expression, Expr::GeneratorExpr(_)) {
        // The conditional count and sum of a group add Int values (D73.04);
        // the test of a group reads a Bool.
        return generator_aggregate_result_value_type(function_name, value_type).is_some();
    }
    if matches!(expression, Expr::ConditionalExpr(_))
        && CONDITIONAL_AGGREGATE_NAMES.contains(&function_name)
    {
        return takes_conditional(ast, function_name, expression)
            && is_supported_semantic_aggregate_argument(function_name, value_type);
    }
    match function_name {
        COUNT_AGGREGATE_NAME => {
            _is_supported_count_expression_shape(ast, expression, value_type, form_only)
        }
        COUNT_DISTINCT_AGGREGATE_NAME => {
            _is_builtin(value_type, "Text") && _is_lower_trim_text_transform_chain(ast, expression)
        }
        STRING_AGGREGATE_NAME => _is_builtin(value_type, "Text"),
        SUM_AGGREGATE_NAME | AVG_AGGREGATE_NAME => {
            _is_supported_sum_avg_numeric_expression_shape(ast, expression, value_type)
        }
        _ if FLOAT_STATISTIC_AGGREGATE_NAMES.contains(&function_name) => {
            converts_to_float(ast, expression)
                && _is_supported_sum_avg_numeric_expression_shape(ast, expression, value_type)
        }
        _ => false,
    }
}

/// Whether one of [`CONDITIONAL_AGGREGATE_NAMES`] takes this conditional: each value of it is one
/// that the aggregate takes itself, a constant or None, and it reads a field, in a value or in a
/// test.
fn takes_conditional(ast: &Ast, function_name: &str, expression: Expr) -> bool {
    branch_values(ast, expression, |_| None).is_some_and(|values| {
        values.into_iter().all(|value| match function_name {
            _ if is_direct_field_argument(value) => true,
            // A header parameter stands where a constant does.
            _ if matches!(value, Expr::LiteralExpr(_) | Expr::ParameterRefExpr(_)) => true,
            COUNT_AGGREGATE_NAME => _count_expression_shape(ast, value, false).0,
            COUNT_DISTINCT_AGGREGATE_NAME => {
                let (constant, field, _) = _numeric_literal_argument_shape(ast, value);
                constant && !field || _is_lower_trim_text_transform_chain(ast, value)
            }
            _ => _numeric_literal_argument_shape(ast, value).0,
        })
    }) && reads_field(ast, expression)
}

/// The values that a conditional can be: each branch of it, of one in a branch too, but for None;
/// None for another expression. `lets` holds the value of each name that is no field.
pub fn branch_values(
    ast: &Ast,
    expression: Expr,
    lets: impl Fn(Expr) -> Option<Expr>,
) -> Option<Vec<Expr>> {
    let mut conditional = false;
    let mut values = Vec::new();
    let (mut followed, mut split) = (HashSet::new(), HashSet::new());
    let mut pending = vec![expression];
    while let Some(value) = pending.pop() {
        if let Expr::ConditionalExpr(id) = value {
            conditional = true;
            // One that lets share adds its values once.
            if split.insert(id) {
                let node = ast.get(id);
                pending.extend([node.when_false, node.when_true]);
            }
        } else if let Some(bound) = lets(value) {
            // A name read again adds no value; one that reads itself is reported at its binding.
            if followed.insert(bound) {
                pending.push(bound);
            }
        } else if !is_null_literal(ast, value) {
            values.push(value);
        }
    }
    conditional.then_some(values)
}

/// Whether a row decides this value: it reads a field, or an `any(...)`.
fn reads_field(ast: &Ast, expression: Expr) -> bool {
    expressions_below(ast, expression)
        .any(|node| is_direct_field_argument(node) || matches!(node, Expr::AnyExpr(_)))
}

/// py: `semantic/aggregates.py:606`
pub fn accepts_argument_form(
    ast: &mut Ast,
    function_name: &str,
    expression: Expr,
    let_expansions: Option<&IndexMap<String, Expr>>,
) -> bool {
    let value_type = if function_name == COUNT_DISTINCT_AGGREGATE_NAME {
        _TEXT_VALUE_TYPE.clone()
    } else {
        INT_NULLABLE_VALUE_TYPE.clone()
    };
    is_supported_semantic_aggregate_argument_expression(
        ast,
        function_name,
        expression,
        &value_type,
        let_expansions,
        true,
    )
}

/// Whether `expression` is a `Float(...)` call.
fn converts_to_float(ast: &Ast, expression: Expr) -> bool {
    matches!(expression, Expr::CastExpr(id) if {
        let target = ast.get(ast.get(id).target);
        target.name == "Float" && target.arguments.is_empty()
    })
}

/// Whether an extremum computes `expression` for each row, its `let` names read as their values.
fn computes_number(ast: &Ast, expression: Expr) -> bool {
    matches!(expression, Expr::BinaryExpr(_) | Expr::UnaryExpr(_))
        || converts_to_float(ast, expression)
}

/// Whether a statistic reads `Float(...)`, also under a `let` name, whose value it computes as a
/// `sum` does.
fn reads_float_conversion(
    ast: &Ast,
    function_name: &str,
    expression: Expr,
    lets: Option<&IndexMap<String, Expr>>,
) -> bool {
    let mut value = expression;
    for _ in 0..lets.map_or(0, IndexMap::len) {
        match value {
            Expr::NameExpr(id) if ast.own_inlined_arguments(value).is_empty() => {
                match lets.and_then(|lets| lets.get(&ast.get(id).name)) {
                    Some(next) => value = *next,
                    None => break,
                }
            }
            _ => break,
        }
    }
    FLOAT_STATISTIC_AGGREGATE_NAMES.contains(&function_name) && converts_to_float(ast, value)
}

/// Percentiles accept a field under another name. Follow only a chain of
/// names, without expanding arbitrary expressions or revisiting a cycle.
fn percentile_rename(
    ast: &Ast,
    function_name: &str,
    expression: Expr,
    lets: Option<&IndexMap<String, Expr>>,
) -> Option<Expr> {
    if !matches!(
        function_name,
        MEDIAN_AGGREGATE_NAME | QUANTILE_AGGREGATE_NAME
    ) {
        return None;
    }
    renamed_field(ast, expression, lets)
}

/// The field that `expression` names through one or more `let` names.
pub fn renamed_field(
    ast: &Ast,
    expression: Expr,
    lets: Option<&IndexMap<String, Expr>>,
) -> Option<Expr> {
    let lets = lets?;
    let mut field = expression;
    for _ in 0..=lets.len() {
        if !ast.own_inlined_arguments(field).is_empty() {
            return None;
        }
        if let Expr::NameExpr(id) = field
            && let Some(&next) = lets.get(&ast.get(id).name)
        {
            field = next;
        } else {
            return (field != expression && is_direct_field_argument(field)).then_some(field);
        }
    }
    None
}

/// py: `semantic/aggregates.py:627` — the argument with each `let:` name it
/// reads by value written in place.
pub fn effective_semantic_aggregate_argument_expression(
    ast: &mut Ast,
    function_name: &str,
    expression: Expr,
    let_expansions: Option<&IndexMap<String, Expr>>,
) -> Expr {
    if let Some(field) = percentile_rename(ast, function_name, expression, let_expansions) {
        return field;
    }
    match let_expansions {
        Some(let_expansions)
            if aggregate_reads_let_values(ast, function_name, expression, Some(let_expansions)) =>
        {
            _expand_let_references(ast, expression, let_expansions, &mut HashMap::new())
        }
        _ => expression,
    }
}

/// py: `semantic/aggregates.py:645`
pub fn aggregate_reads_let_values(
    ast: &Ast,
    function_name: &str,
    expression: Expr,
    let_expansions: Option<&IndexMap<String, Expr>>,
) -> bool {
    // Preserve the whole-name rule for extrema, including a bound constant.
    let computed_extremum = matches!(function_name, MIN_AGGREGATE_NAME | MAX_AGGREGATE_NAME)
        && (computes_number(ast, expression) || matches!(expression, Expr::ConditionalExpr(_)));
    if !computed_extremum
        && !LET_EXPANDABLE_AGGREGATE_ARGUMENT_NAMES.contains(&function_name)
        && !reads_float_conversion(ast, function_name, expression, let_expansions)
    {
        return percentile_rename(ast, function_name, expression, let_expansions).is_some();
    }
    let Some(let_expansions) = let_expansions.filter(|m| !m.is_empty()) else {
        return false;
    };
    let mut pending = vec![expression];
    while let Some(node) = pending.pop() {
        if let Expr::NameExpr(id) = node
            && let_expansions.contains_key(&ast.get(id).name)
        {
            return true;
        }
        if !matches!(node, Expr::GeneratorExpr(_)) {
            pending.extend(child_expressions(ast, node));
        }
    }
    false
}

/// py: `semantic/aggregates.py:669`
pub fn aggregate_argument_can_use_let_scope(
    ast: &Ast,
    function_name: &str,
    expression: Expr,
    let_expansions: Option<&IndexMap<String, Expr>>,
) -> bool {
    LET_EXPANDABLE_AGGREGATE_ARGUMENT_NAMES.contains(&function_name)
        && matches!(expression, Expr::NameExpr(id)
            if let_expansions.is_some_and(|m| m.contains_key(&ast.get(id).name)))
}

/// py: `semantic/aggregates.py:684`
pub fn extremum_reads_let(
    ast: &Ast,
    function_name: &str,
    expression: Expr,
    let_expansions: Option<&IndexMap<String, Expr>>,
    input_schema: &RowSchema,
) -> bool {
    if ![MIN_AGGREGATE_NAME, MAX_AGGREGATE_NAME].contains(&function_name)
        && !FLOAT_STATISTIC_AGGREGATE_NAMES.contains(&function_name)
    {
        return false;
    }
    let Some(let_expansions) = let_expansions.filter(|m| !m.is_empty()) else {
        return false;
    };
    if input_schema.is_unknown {
        return false;
    }
    expressions_below(ast, expression).any(
        |node| matches!(node, Expr::NameExpr(id) if let_expansions.contains_key(&ast.get(id).name)),
    )
}

/// py: `semantic/aggregates.py:713`
pub fn extremum_refuses_let(
    ast: &Ast,
    function_name: &str,
    expression: Expr,
    let_expansions: Option<&IndexMap<String, Expr>>,
    input_schema: &RowSchema,
) -> bool {
    extremum_reads_let(ast, function_name, expression, let_expansions, input_schema)
        && percentile_rename(ast, function_name, expression, let_expansions).is_none()
        && !reads_float_conversion(ast, function_name, expression, let_expansions)
        && !([MIN_AGGREGATE_NAME, MAX_AGGREGATE_NAME].contains(&function_name)
            && (matches!(expression, Expr::NameExpr(_) | Expr::ConditionalExpr(_))
                || (!input_schema.joined && computes_number(ast, expression))))
}

/// The memo of `_expand_let_references`: the expansion of each name, None while it is written. A
/// `let` that reads itself, or one that reads it, keeps the name there.
pub type LetExpansionMemo = HashMap<String, Option<Expr>>;

/// py: `semantic/aggregates.py:735`
///
/// # Panics
/// `AssertionError` on a `CollectRelationExpr`, as Python.
pub fn _expand_let_references(
    ast: &mut Ast,
    expression: Expr,
    let_expansions: &IndexMap<String, Expr>,
    memo: &mut LetExpansionMemo,
) -> Expr {
    assert!(
        _known_expression(expression),
        "Unsupported aggregate expression: CollectRelationExpr"
    );
    let mut expand =
        |ast: &mut Ast, child: Expr| _expand_let_references(ast, child, let_expansions, memo);
    match expression {
        Expr::NameExpr(id) => {
            let name = ast.get(id).name.clone();
            let Some(&value) = let_expansions.get(&name) else {
                return expression;
            };
            // A let read again expands to the same value; reuse it, so a chain
            // of lets that each read the ones before twice stays linear.
            if let Some(&known) = memo.get(&name) {
                return known.unwrap_or(expression);
            }
            memo.insert(name.clone(), None);
            let expanded = _expand_let_references(ast, value, let_expansions, memo);
            memo.insert(name, Some(expanded));
            expanded
        }
        Expr::UnaryExpr(id) => {
            let operand = expand(ast, ast.get(id).operand);
            let mut node: UnaryExpr = ast.get(id).clone();
            node.operand = operand;
            Expr::UnaryExpr(ast.push(node))
        }
        Expr::BinaryExpr(id) => {
            let left = expand(ast, ast.get(id).left);
            let right = expand(ast, ast.get(id).right);
            let mut node: BinaryExpr = ast.get(id).clone();
            (node.left, node.right) = (left, right);
            Expr::BinaryExpr(ast.push(node))
        }
        Expr::CallExpr(id) => {
            let arguments: Vec<Expr> = ast
                .get(id)
                .arguments
                .clone()
                .into_iter()
                .map(|a| expand(ast, a))
                .collect();
            let mut order = Vec::new();
            for item in ast.get(id).aggregate_order_by.clone() {
                let expression = expand(ast, ast.get(item).expression);
                let mut node: OrderItem = ast.get(item).clone();
                node.expression = expression;
                order.push(ast.push(node));
            }
            let mut node: CallExpr = ast.get(id).clone();
            (node.arguments, node.aggregate_order_by) = (arguments, order);
            Expr::CallExpr(ast.push(node))
        }
        Expr::ComparisonExpr(id) => {
            let left = expand(ast, ast.get(id).left);
            let right = expand(ast, ast.get(id).right);
            let mut node: ComparisonExpr = ast.get(id).clone();
            (node.left, node.right) = (left, right);
            Expr::ComparisonExpr(ast.push(node))
        }
        Expr::BetweenExpr(id) => {
            let value = expand(ast, ast.get(id).value);
            let lower = expand(ast, ast.get(id).lower);
            let upper = expand(ast, ast.get(id).upper);
            let mut node: BetweenExpr = ast.get(id).clone();
            (node.value, node.lower, node.upper) = (value, lower, upper);
            Expr::BetweenExpr(ast.push(node))
        }
        Expr::IsNullExpr(id) => {
            let value = expand(ast, ast.get(id).value);
            let mut node: IsNullExpr = ast.get(id).clone();
            node.value = value;
            Expr::IsNullExpr(ast.push(node))
        }
        // `_EXPANDED_CHILDREN`: the other nodes whose children `child_expressions` reads, but a generator's.
        Expr::ConditionalExpr(id) => {
            let when_true = expand(ast, ast.get(id).when_true);
            let condition = expand(ast, ast.get(id).condition);
            let when_false = expand(ast, ast.get(id).when_false);
            let mut node: ConditionalExpr = ast.get(id).clone();
            (node.when_true, node.condition, node.when_false) = (when_true, condition, when_false);
            Expr::ConditionalExpr(ast.push(node))
        }
        Expr::MembershipExpr(id) => {
            let value = expand(ast, ast.get(id).value);
            let options: Vec<Expr> = ast
                .get(id)
                .options
                .clone()
                .into_iter()
                .map(|o| expand(ast, o))
                .collect();
            let mut node: MembershipExpr = ast.get(id).clone();
            (node.value, node.options) = (value, options);
            Expr::MembershipExpr(ast.push(node))
        }
        Expr::RelationMembershipExpr(id) => {
            let value = expand(ast, ast.get(id).value);
            let mut node: RelationMembershipExpr = ast.get(id).clone();
            node.value = value;
            Expr::RelationMembershipExpr(ast.push(node))
        }
        Expr::CastExpr(id) => {
            let value = expand(ast, ast.get(id).value);
            let mut node: CastExpr = ast.get(id).clone();
            node.value = value;
            Expr::CastExpr(ast.push(node))
        }
        _ => expression,
    }
}

/// py: `semantic/aggregates.py:896` — whether a field leaf in this expression is semantically unknown.
pub fn has_unknown_field_reference(
    ast: &Ast,
    expression: Expr,
    expression_value_types: Option<&IndexMap<Expr, Arc<ValueType>>>,
) -> bool {
    let Some(expression_value_types) = expression_value_types else {
        return false;
    };
    // A loop, not recursion: an argument with its let bindings inlined may nest
    // up to the PIE-S2328 limit, deeper than the interpreter's recursion limit.
    expressions_below(ast, expression).any(|node| {
        is_direct_field_argument(node)
            && (expression_value_types.get(&node)).is_none_or(|t| t.kind == ValueTypeKind::Unknown)
    })
}

/// py: `semantic/aggregates.py:918`
pub fn is_supported_numeric_argument(value_type: &ValueType) -> bool {
    ["Int", "Float", "Decimal"]
        .iter()
        .any(|name| _is_builtin(value_type, name))
}

/// py: `semantic/aggregates.py:924`
pub fn is_supported_extrema_argument(value_type: &ValueType) -> bool {
    [
        "Int",
        "Float",
        "Decimal",
        "Date",
        "Timestamp",
        "Duration",
        "Instant",
    ]
    .iter()
    .any(|name| _is_builtin(value_type, name))
}

/// Whether `sum` and `avg` take a value of this type.
pub fn is_supported_sum_argument(value_type: &ValueType) -> bool {
    is_supported_numeric_argument(value_type) || _is_builtin(value_type, "Duration")
}

/// py: `semantic/aggregates.py:933`
pub fn is_supported_count_argument(value_type: &ValueType) -> bool {
    !matches!(
        value_type.resolved_type.kind,
        TypeKind::Enum | TypeKind::Unknown
    ) && !_is_builtin(value_type, "Any")
}

/// py: `semantic/aggregates.py:942`
pub fn is_supported_count_distinct_argument(value_type: &ValueType) -> bool {
    [
        "Bool",
        "Int",
        "Float",
        "Decimal",
        "Text",
        "Date",
        "Timestamp",
        "Duration",
        "Instant",
        "UUID",
    ]
    .iter()
    .any(|name| _is_builtin(value_type, name))
}

/// py: `semantic/aggregates.py:960`
pub fn _is_supported_count_expression_shape(
    ast: &Ast,
    expression: Expr,
    value_type: &ValueType,
    null_operands: bool,
) -> bool {
    if !is_supported_count_argument(value_type) {
        return false;
    }
    let (is_valid, has_field) = _count_expression_shape(ast, expression, null_operands);
    is_valid && has_field
}

pub(crate) fn is_null_literal(ast: &Ast, expression: Expr) -> bool {
    matches!(expression, Expr::LiteralExpr(id) if matches!(ast.get(id).value, LiteralValue::None))
}

/// py: `semantic/aggregates.py:975` — (valid shape, has direct field leaf) for count expressions.
pub fn _count_expression_shape(ast: &Ast, expression: Expr, null_operands: bool) -> (bool, bool) {
    count_shape(ast, expression, null_operands, &mut HashMap::new())
}

/// The shapes that a walk has found. A `let` written in place is one node for all its readers: a
/// chain of them that each read the last twice has few nodes, but twice the paths at each step.
type Shapes<S> = HashMap<Id<BinaryExpr>, S>;

fn count_shape(
    ast: &Ast,
    expression: Expr,
    null_operands: bool,
    known: &mut Shapes<(bool, bool)>,
) -> (bool, bool) {
    match expression {
        Expr::NameExpr(_) | Expr::DottedNameExpr(_) => (true, true),
        Expr::LiteralExpr(_) | Expr::ParameterRefExpr(_) => (true, false),
        Expr::UnaryExpr(id) => {
            let node = ast.get(id);
            if !matches!(node.operator.as_str(), "+" | "-") {
                return (false, false);
            }
            count_shape(ast, node.operand, null_operands, known)
        }
        Expr::BinaryExpr(id) => {
            if let Some(&found) = known.get(&id) {
                return found;
            }
            let node = ast.get(id);
            let operator = node.operator.as_str();
            if !matches!(operator, "+" | "-" | "*" | "%" | "and" | "or") {
                return (false, false);
            }
            if !null_operands
                && matches!(operator, "+" | "-" | "*" | "%")
                && (is_null_literal(ast, node.left) || is_null_literal(ast, node.right))
            {
                return (false, false);
            }
            let left = count_shape(ast, node.left, null_operands, known);
            let right = count_shape(ast, node.right, null_operands, known);
            let found = (left.0 && right.0, left.1 || right.1);
            known.insert(id, found);
            found
        }
        // `count` takes what `sum` does, so that a test of it can stand beside the sum.
        Expr::CastExpr(id) if converts_to_float(ast, expression) => {
            count_shape(ast, ast.get(id).value, null_operands, known)
        }
        Expr::CastExpr(_) => {
            let (constant, field, _) = _numeric_literal_argument_shape(ast, expression);
            (constant, field)
        }
        Expr::CallExpr(id) => {
            let node = ast.get(id);
            match simple_callee(ast, id) {
                Some("lower" | "trim" | "len") if node.arguments.len() == 1 => {
                    count_shape(ast, node.arguments[0], null_operands, known)
                }
                _ => (false, false),
            }
        }
        _ => (false, false),
    }
}

/// py: `semantic/aggregates.py:1024`
pub fn _is_field_only_numeric_shape(ast: &Ast, expression: Expr) -> bool {
    field_only(ast, expression, &mut HashMap::new())
}

fn field_only(ast: &Ast, expression: Expr, known: &mut Shapes<bool>) -> bool {
    match expression {
        Expr::NameExpr(_) | Expr::DottedNameExpr(_) => true,
        Expr::UnaryExpr(id) => {
            let node = ast.get(id);
            matches!(node.operator.as_str(), "+" | "-") && field_only(ast, node.operand, known)
        }
        Expr::BinaryExpr(id) => {
            if let Some(&found) = known.get(&id) {
                return found;
            }
            let node = ast.get(id);
            let found = matches!(node.operator.as_str(), "+" | "-" | "*")
                && field_only(ast, node.left, known)
                && field_only(ast, node.right, known);
            known.insert(id, found);
            found
        }
        Expr::CastExpr(id) if converts_to_float(ast, expression) => {
            field_only(ast, ast.get(id).value, known)
        }
        _ => false,
    }
}

/// py: `semantic/aggregates.py:1040`
pub fn _is_supported_sum_avg_numeric_expression_shape(
    ast: &Ast,
    expression: Expr,
    value_type: &ValueType,
) -> bool {
    is_supported_sum_argument(value_type) && is_field_arithmetic(ast, expression)
}

/// Whether the argument is arithmetic of fields, or of fields and number literals.
pub(super) fn is_field_arithmetic(ast: &Ast, expression: Expr) -> bool {
    if _is_field_only_numeric_shape(ast, expression) {
        return true;
    }
    let (is_valid, has_field, has_literal) = _numeric_literal_argument_shape(ast, expression);
    is_valid && has_field && has_literal
}

/// Check the expression a numeric aggregate suggestion would read under a let name.
/// A deviation or variance adds Float around an exact number, but not around a Float.
pub(super) fn numeric_way(
    ast: &Ast,
    expression: Expr,
    lets: Option<&IndexMap<String, Expr>>,
    name: &str,
    of: &str,
) -> bool {
    if !_known_expression(expression) {
        return false;
    }
    if matches!(name, "sum" | "avg") {
        return accepts_argument_form(&mut ast.clone(), name, expression, lets);
    }
    (of != "Float" || reads_float_conversion(ast, "stddev", expression, lets))
        && takes_form(ast, expression, lets, None)
}

/// Whether `sum` takes the form of this argument, its `let` names read as their values, and the
/// aggregate `conditional_of` that of a conditional: a refusal names a way with this form.
fn takes_form(
    ast: &Ast,
    expression: Expr,
    lets: Option<&IndexMap<String, Expr>>,
    conditional_of: Option<&str>,
) -> bool {
    let mut ast = ast.clone();
    let read = lets.map_or(expression, |lets| {
        _expand_let_references(&mut ast, expression, lets, &mut HashMap::new())
    });
    if let Some(name) = conditional_of {
        return takes_conditional(&ast, name, read);
    }
    let (valid, field, _) = _numeric_literal_argument_shape(&ast, read);
    valid && field
}

/// py: `semantic/aggregates.py:1056` — (valid, has direct field leaf, has number constant leaf).
pub fn _numeric_literal_argument_shape(ast: &Ast, expression: Expr) -> (bool, bool, bool) {
    literal_shape(ast, expression, &mut HashMap::new())
}

fn literal_shape(
    ast: &Ast,
    expression: Expr,
    known: &mut Shapes<(bool, bool, bool)>,
) -> (bool, bool, bool) {
    match expression {
        Expr::NameExpr(_) | Expr::DottedNameExpr(_) => (true, true, false),
        // `type(value) in {int, float}`: a bool is no int here.
        Expr::LiteralExpr(id) => (
            matches!(
                ast.get(id).value,
                LiteralValue::Int(_) | LiteralValue::Float(_) | LiteralValue::Decimal(_)
            ),
            false,
            true,
        ),
        Expr::CastExpr(id) if converts_to_float(ast, expression) => {
            literal_shape(ast, ast.get(id).value, known)
        }
        // A Decimal constant, whose type is declared.
        Expr::CastExpr(id) => {
            let node = ast.get(id);
            let decimal = ast.get(node.target).name == "Decimal";
            (
                decimal && constant_value(ast, node.value).is_some(),
                false,
                true,
            )
        }
        Expr::ParameterRefExpr(id) => (
            matches!(ast.get(id).type_name.as_str(), "Int" | "Float"),
            false,
            true,
        ),
        Expr::UnaryExpr(id) => {
            let node = ast.get(id);
            if !matches!(node.operator.as_str(), "+" | "-") {
                return (false, false, false);
            }
            literal_shape(ast, node.operand, known)
        }
        Expr::BinaryExpr(id) => {
            if let Some(&found) = known.get(&id) {
                return found;
            }
            let node = ast.get(id);
            if !matches!(node.operator.as_str(), "+" | "-" | "*") {
                return (false, false, false);
            }
            let left = literal_shape(ast, node.left, known);
            let right = literal_shape(ast, node.right, known);
            let found = (left.0 && right.0, left.1 || right.1, left.2 || right.2);
            known.insert(id, found);
            found
        }
        _ => (false, false, false),
    }
}

/// py: `semantic/aggregates.py:1092`
pub fn _is_lower_trim_text_transform_chain(ast: &Ast, expression: Expr) -> bool {
    match expression {
        Expr::NameExpr(_) | Expr::DottedNameExpr(_) => true,
        Expr::CallExpr(id) => {
            let node = ast.get(id);
            matches!(simple_callee(ast, id), Some("lower" | "trim"))
                && node.arguments.len() == 1
                && _is_lower_trim_text_transform_chain(ast, node.arguments[0])
        }
        _ => false,
    }
}

/// py: `semantic/aggregates.py:1106` — whether an aggregate accepts this direct field argument type.
pub fn is_supported_semantic_aggregate_argument(
    function_name: &str,
    value_type: &ValueType,
) -> bool {
    match function_name {
        COUNT_AGGREGATE_NAME => is_supported_count_argument(value_type),
        COUNT_DISTINCT_AGGREGATE_NAME => is_supported_count_distinct_argument(value_type),
        _ if GROUPING_FLAG_NAMES.contains(&function_name) => {
            value_type.kind == ValueTypeKind::Known
        }
        SUM_AGGREGATE_NAME | AVG_AGGREGATE_NAME => is_supported_sum_argument(value_type),
        MIN_AGGREGATE_NAME | MAX_AGGREGATE_NAME => is_supported_extrema_argument(value_type),
        STRING_AGGREGATE_NAME => _is_builtin(value_type, "Text"),
        _ if FLOAT_STATISTIC_AGGREGATE_NAMES.contains(&function_name) => {
            is_supported_stddev_argument(value_type)
                || interpolates(function_name) && _is_builtin(value_type, "Decimal")
        }
        _ if GROUP_TEST_AGGREGATE_NAMES.contains(&function_name) => _is_builtin(value_type, "Bool"),
        _ if ORDERED_VALUE_AGGREGATE_NAMES.contains(&function_name) => {
            is_supported_count_distinct_argument(value_type)
        }
        _ => false,
    }
}

/// py: `semantic/aggregates.py:1131`
pub fn is_supported_stddev_argument(value_type: &ValueType) -> bool {
    _is_builtin(value_type, "Int") || _is_builtin(value_type, "Float")
}

/// Whether an aggregate interpolates between two values: `median` and `quantile`.
#[must_use]
pub fn interpolates(function_name: &str) -> bool {
    matches!(
        function_name,
        MEDIAN_AGGREGATE_NAME | QUANTILE_AGGREGATE_NAME
    )
}

/// The decimal places of a fraction, a number with a dot from 0.0 to 1.0, without the zeros at
/// its end; None for any other literal.
#[must_use]
pub fn fraction_places(value: &LiteralValue) -> Option<i64> {
    let LiteralValue::Decimal(number) = value else {
        return None;
    };
    let (negative, digits, exponent) = number.as_tuple();
    let one = PyDecimal::from_literal("1")?;
    if negative == 1 || number.num_cmp(&one).is_gt() {
        return None;
    }
    let zeros = digits.iter().rev().take_while(|digit| **digit == 0).count();
    Some((-exponent - i64::try_from(zeros).ok()?).max(0))
}

/// The exact type of the call `expression`, a `median` or `quantile` of a Decimal of known digits;
/// None for any other.
#[must_use]
pub fn quantile_digits(
    ast: &Ast,
    expression: Id<CallExpr>,
    argument_type: &ValueType,
) -> Option<Result<Computed, TooFine>> {
    let digits = (argument_type.digits.0).filter(|_| _is_builtin(argument_type, "Decimal"))?;
    Some(decimal_types::quantile(
        digits,
        quantile_places(ast, expression)?,
    ))
}

pub(crate) fn quantile_places(ast: &Ast, expression: Id<CallExpr>) -> Option<i64> {
    match semantic_aggregate_call_name(ast, Expr::CallExpr(expression))?.as_str() {
        MEDIAN_AGGREGATE_NAME => Some(1),
        QUANTILE_AGGREGATE_NAME => match ast.get(expression).arguments.get(1)? {
            Expr::LiteralExpr(id) => fraction_places(&ast.get(*id).value),
            _ => None,
        },
        _ => None,
    }
}

/// The ways out of a `median` or a `quantile` of a Decimal whose digits its target does not hold,
/// at a fraction of `places` decimal places, `written` in the source or that of a median: those
/// after which the target `holds` the value at the fraction.
pub fn fewer_digits(
    value: DecimalType,
    places: i64,
    written: bool,
    holds: impl Fn(DecimalType, i64) -> bool,
) -> String {
    let narrowed = DecimalType {
        precision: value.scale + 1,
        ..value
    };
    let rounded = Fraction {
        core: Core::Value(value),
        steps: Vec::new(),
    };
    let rounded = rounded.at(0, Rounding::HalfAwayFromZero);
    let ways = [
        (written && holds(value, 1)).then_some("write fewer digits in q"),
        Some("convert the argument with Float(...)"),
        (narrowed.precision < value.precision && holds(narrowed, places))
            .then_some("select Decimal(x, p, s) with a smaller p in an earlier query"),
        (rounded.is_ok_and(|rounded| holds(rounded.digits, places)))
            .then_some("select round(x, n) with fewer decimal places in an earlier query"),
    ];
    let mut ways: Vec<_> = ways.into_iter().flatten().collect();
    match ways.pop() {
        Some(last) if !ways.is_empty() => format!("{}, or {last}", ways.join(", ")),
        last => last.unwrap_or_default().to_owned(),
    }
}

/// PIE-S2104 at the fraction of a `quantile` of a Decimal that a header parameter gives: the type
/// of its result has the decimal places of the fraction.
pub fn unknown_places_diagnostic(
    ast: &Ast,
    expression: Id<CallExpr>,
    argument_type: &ValueType,
) -> Option<Arc<Diagnostic>> {
    let name = semantic_aggregate_call_name(ast, Expr::CallExpr(expression))?;
    let fraction = *ast.get(expression).arguments.get(1)?;
    (name == QUANTILE_AGGREGATE_NAME
        && _is_builtin(argument_type, "Decimal")
        && matches!(fraction, Expr::ParameterRefExpr(_)))
    .then(|| {
        _diagnostic(
            ast,
            fraction,
            "PIE-S2104",
            "Invalid arguments for aggregate quantile: no parameter gives q for a Decimal, whose result has the \
             decimal places of q; write a literal",
            None,
        )
    })
}

/// `result`, the type of the aggregate `expression`, with the digits of a `quantile` of a Decimal,
/// which its fraction tells.
#[must_use]
pub fn with_quantile_digits(
    ast: &Ast,
    expression: Id<CallExpr>,
    argument_type: Option<&ValueType>,
    result: Arc<ValueType>,
) -> Arc<ValueType> {
    let Some(digits) = argument_type.and_then(|value| quantile_digits(ast, expression, value))
    else {
        return result;
    };
    // A result of more places than a value holds is refused where it is typed
    // (`aggregate_too_fine`).
    let digits = digits.map_or(decimal_types::NULL, |computed| computed.digits);
    let flag = argument_type.is_some_and(|value| value.digits.1);
    crate::semantic::expressions::_with_digits(result, decimal_types::Digits(Some(digits), flag))
}

/// py: `semantic/aggregates.py:1138` — PIE-S2104 at the fraction of a
/// two-argument `quantile` that is not a Float literal from 0.0 to 1.0 or a `Float` header
/// parameter, whose range the database checks.
pub fn quantile_fraction_diagnostic(
    ast: &Ast,
    expression: Id<CallExpr>,
) -> Option<Arc<Diagnostic>> {
    let arguments = &ast.get(expression).arguments;
    if semantic_aggregate_call_name(ast, Expr::CallExpr(expression)).as_deref()
        != Some(QUANTILE_AGGREGATE_NAME)
        || arguments.len() != 2
    {
        return None;
    }
    let fraction = arguments[1];
    let value = match fraction {
        Expr::LiteralExpr(id) => Some(&ast.get(id).value),
        Expr::ParameterRefExpr(id)
            if ast.get(id).type_name == "Float"
                && ast.get(id).nullability == Nullability::NotNull =>
        {
            return None;
        }
        _ => None,
    };
    let parameter = matches!(fraction, Expr::ParameterRefExpr(_));
    let admitted = match value {
        Some(LiteralValue::Float(value)) => (0.0..=1.0).contains(value),
        value => value.is_some_and(|value| fraction_places(value).is_some()),
    };
    if admitted {
        return None;
    }
    let message = match value.and_then(LiteralValue::binary64) {
        Some(value) => format!(
            "Invalid arguments for aggregate quantile: q {} is outside 0.0 to 1.0; write a fraction such as 0.9 for \
             the 90th percentile",
            pyvalue::float::repr(value)
        ),
        None if parameter => {
            "Invalid arguments for aggregate quantile: a parameter gives q only where it is declared `Float`".to_owned()
        }
        None => "Invalid arguments for aggregate quantile: q must be a number with a dot from 0.0 to 1.0, or a \
                 `let` of one, such as quantile(x, 0.9)"
            .to_owned(),
    };
    Some(_diagnostic(ast, fraction, "PIE-S2104", &message, None))
}

/// py: `semantic/aggregates.py:1164` — the logical no-GROUP aggregate result type when supported.
pub fn aggregate_result_value_type(
    function_name: &str,
    argument_type: Option<&ValueType>,
) -> Option<Arc<ValueType>> {
    if function_name == COUNT_AGGREGATE_NAME {
        return match argument_type {
            None => Some(COUNT_VALUE_TYPE.clone()),
            Some(t) => is_supported_count_argument(t).then(|| COUNT_VALUE_TYPE.clone()),
        };
    }
    let argument_type = argument_type.filter(|t| is_supported_sum_argument(t))?;
    // A sum over no rows is 0 (`sum_over_nothing`), and an average over none is None.
    let nullability = match function_name {
        SUM_AGGREGATE_NAME => EffectiveNullability::NonNull,
        _ => EffectiveNullability::Nullable,
    };
    match function_name {
        SUM_AGGREGATE_NAME | AVG_AGGREGATE_NAME if _is_builtin(argument_type, "Duration") => {
            Some(builtin("Duration", nullability))
        }
        SUM_AGGREGATE_NAME if _is_builtin(argument_type, "Int") => {
            Some(builtin("Int", nullability))
        }
        SUM_AGGREGATE_NAME | AVG_AGGREGATE_NAME if _is_builtin(argument_type, "Decimal") => {
            let average = function_name == AVG_AGGREGATE_NAME;
            let digits = argument_type.digits.0.and_then(|value| {
                if average {
                    Some(unrounded(Core::Average(value)).ok()?.digits)
                } else {
                    Some(decimal_types::sum(value).digits)
                }
            });
            // A total of rounded quotients is exact.
            Some(crate::semantic::expressions::_with_digits(
                builtin("Decimal", nullability),
                decimal_types::Digits(digits, average),
            ))
        }
        SUM_AGGREGATE_NAME | AVG_AGGREGATE_NAME => Some(builtin("Float", nullability)),
        _ => None,
    }
}

/// py: `semantic/aggregates.py:1189` — the semantic aggregate result type when supported.
pub fn semantic_aggregate_result_value_type(
    function_name: &str,
    argument_type: Option<&ValueType>,
) -> Option<Arc<ValueType>> {
    if function_name == STRING_AGGREGATE_NAME {
        return argument_type
            .filter(|t| _is_builtin(t, "Text"))
            .map(|_| _TEXT_VALUE_TYPE.clone());
    }
    if GROUPING_FLAG_NAMES.contains(&function_name) {
        let flag = if function_name == "grouping" {
            &BOOL_VALUE_TYPE
        } else {
            &COUNT_VALUE_TYPE
        };
        return Some(Arc::clone(flag));
    }
    if AGGREGATE_NAMES.contains(&function_name) {
        return aggregate_result_value_type(function_name, argument_type);
    }
    if function_name == COUNT_DISTINCT_AGGREGATE_NAME {
        return argument_type
            .filter(|t| is_supported_count_distinct_argument(t))
            .map(|_| COUNT_VALUE_TYPE.clone());
    }
    if FLOAT_STATISTIC_AGGREGATE_NAMES.contains(&function_name) {
        return argument_type
            .filter(|t| is_supported_semantic_aggregate_argument(function_name, t))
            .map(|t| {
                if _is_builtin(t, "Decimal") {
                    // Its digits are `with_quantile_digits`'s.
                    DECIMAL_NULLABLE_VALUE_TYPE.clone()
                } else {
                    FLOAT_NULLABLE_VALUE_TYPE.clone()
                }
            });
    }
    if ORDERED_VALUE_AGGREGATE_NAMES.contains(&function_name) {
        // The value at one member row: of a grouped query, whose groups each
        // have a row, None only where that value is; `ordered_value_result`
        // widens it for a query without GROUP BY, whose input may be empty.
        let argument_type = argument_type.filter(|t| is_supported_count_distinct_argument(t))?;
        return Some(Arc::new(ValueType {
            resolved_type: argument_type.resolved_type.clone(),
            nullability: argument_type.nullability,
            kind: ValueTypeKind::Known,
            digits: argument_type.digits,
        }));
    }
    if ![MIN_AGGREGATE_NAME, MAX_AGGREGATE_NAME].contains(&function_name) {
        return None;
    }
    let argument_type = argument_type.filter(|t| is_supported_extrema_argument(t))?;
    Some(Arc::new(ValueType {
        resolved_type: argument_type.resolved_type.clone(),
        nullability: EffectiveNullability::Nullable,
        kind: ValueTypeKind::Known,
        digits: argument_type.digits,
    }))
}

/// py: `semantic/aggregates.py:1239`
pub fn ordered_value_result(value_type: &Arc<ValueType>, grouped: bool) -> Arc<ValueType> {
    if grouped {
        return value_type.clone();
    }
    Arc::new(ValueType {
        resolved_type: value_type.resolved_type.clone(),
        nullability: EffectiveNullability::Nullable,
        kind: ValueTypeKind::Known,
        digits: value_type.digits,
    })
}

/// py: `semantic/aggregates.py:1252`
pub fn generator_aggregate_result_value_type(
    function_name: &str,
    argument_type: &ValueType,
) -> Option<Arc<ValueType>> {
    if function_name == SUM_AGGREGATE_NAME && _is_builtin(argument_type, "Int") {
        return Some(COUNT_VALUE_TYPE.clone());
    }
    if GROUP_TEST_AGGREGATE_NAMES.contains(&function_name) && _is_builtin(argument_type, "Bool") {
        return Some(BOOL_VALUE_TYPE.clone());
    }
    None
}

/// Whether a `sum` can find nothing to add.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SumOverNothing {
    /// It always has a value to add.
    Bare,
    /// It can find none, and is 0 of its type then (V5-27).
    OrZero,
}

/// The one rule for a `sum` in a query, a group, a window, a measure and a subtotal: `never_none`
/// says that its argument is None in no row, and `has_row` that there is always a row, as in a group
/// of a `group by` with a key and in a window frame that holds its current row.
#[must_use]
pub fn sum_over_nothing(never_none: bool, has_row: bool) -> SumOverNothing {
    if never_none && has_row {
        SumOverNothing::Bare
    } else {
        SumOverNothing::OrZero
    }
}

/// What an aggregate of a measure is where no row gives it a value, `None` for None: a sum of no
/// rows is 0, as in Python.
#[must_use]
pub fn value_over_no_rows(function_name: &str) -> Option<&'static str> {
    match function_name {
        COUNT_AGGREGATE_NAME | COUNT_DISTINCT_AGGREGATE_NAME | SUM_AGGREGATE_NAME => Some("0"),
        "any" => Some("false"),
        "all" => Some("true"),
        _ => None,
    }
}

/// py: `semantic/aggregates.py:1268`
pub fn filtered_aggregate_result_value_type(
    function_name: &str,
    argument_types: &[Arc<ValueType>],
) -> Option<Arc<ValueType>> {
    if matches!(function_name, "group_any" | "group_all") {
        // The test of a group over its Bool test: a Bool, never None.
        return (argument_types.len() == 1 && _is_builtin(&argument_types[0], "Bool"))
            .then(|| BOOL_VALUE_TYPE.clone());
    }
    let arity = match function_name {
        "filtered_count" => 1,
        "filtered_sum" => 2,
        _ => return None,
    };
    if argument_types.len() != arity || !_is_builtin(&argument_types[arity - 1], "Bool") {
        return None;
    }
    if arity == 1 {
        return Some(COUNT_VALUE_TYPE.clone());
    }
    generator_aggregate_result_value_type(SUM_AGGREGATE_NAME, &argument_types[0])
}

/// py: `semantic/aggregates.py:1294`
pub fn semantic_projection_aggregate_result_value_type(
    function_name: &str,
    argument_type: Option<&ValueType>,
) -> Option<Arc<ValueType>> {
    semantic_aggregate_result_value_type(function_name, argument_type)
}

fn first_aggregate_name(ast: &Ast, expression: Expr) -> String {
    first_semantic_aggregate_call(ast, expression).map_or_else(
        || COUNT_AGGREGATE_NAME.to_owned(),
        |aggregate| callee_name(ast, aggregate),
    )
}

/// py: `semantic/aggregates.py:1303` — an aggregate used outside direct aliased select projection.
pub fn invalid_context_diagnostic(ast: &Ast, expression: Expr, context: &str) -> Arc<Diagnostic> {
    let name = first_aggregate_name(ast, expression);
    let message = invalid_context_message(ast, expression, context);
    match context {
        // `where` tests rows before they are grouped; `having` tests the groups.
        "where clause" => _diagnostic(
            ast,
            expression,
            "PIE-S2308",
            &message,
            Some(&format!(
                "to test each group, select it under a name after `group by`, such as `total = {name}(x)`, and \
                 write `having total > 0`"
            )),
        ),
        // A having item reads the aggregate by its output name; a matching output, when
        // there is one, is still named as the suggestion (`suggest_grouped_outputs`).
        "having clause" => _diagnostic(
            ast,
            expression,
            "PIE-S2308",
            &format!(
                "{message}; `having` reads it by the name its select item gives it in a query with `group by`, \
                 such as `having total > 0` after `total = {name}(x)`"
            ),
            None,
        ),
        _ => _diagnostic(ast, expression, "PIE-S2308", &message, None),
    }
}

/// PIE-S2308's message without a hint, which a group generator follows with its own.
pub fn invalid_context_message(ast: &Ast, expression: Expr, context: &str) -> String {
    let name = first_aggregate_name(ast, expression);
    format!(
        "Aggregate {name}() is not allowed in {context}; use it only as a direct aliased select projection"
    )
}

/// py: `semantic/aggregates.py:1323`
pub fn wrong_arity_diagnostic(ast: &Ast, expression: Id<CallExpr>) -> Arc<Diagnostic> {
    let name = callee_name(ast, expression);
    let count = ast.get(expression).arguments.len();
    if name == COUNT_DISTINCT_AGGREGATE_NAME {
        return _diagnostic(
            ast,
            Expr::CallExpr(expression),
            "PIE-S2309",
            &format!("Aggregate function count_distinct expects at least 1 argument, got {count}"),
            None,
        );
    }
    let expected = _expected_arity_text(&name);
    // Two arguments are the larger or smaller of two values, which nest.
    let hint = if [MIN_AGGREGATE_NAME, MAX_AGGREGATE_NAME].contains(&name.as_str()) && count > 2 {
        format!("; for more values, nest two-argument calls: {name}(a, {name}(b, c))")
    } else {
        String::new()
    };
    let refusal = _diagnostic(
        ast,
        Expr::CallExpr(expression),
        "PIE-S2309",
        &format!("Aggregate function {name} expects {expected} arguments, got {count}{hint}"),
        None,
    );
    // Python's `sum(xs, 0)`.
    let from_zero = || {
        let start = ast.get(expression).arguments[1];
        written_operand(ast, start).is_some_and(|start| start == "0" || start == "0.0")
    };
    let way = (name == SUM_AGGREGATE_NAME && count == 2 && from_zero())
        .then(|| {
            let written = written_name(ast, ast.get(expression).arguments[0]);
            python_words::way(Kind::Operator, "sum start", "", &[written]).map(|way| way.text)
        })
        .flatten();
    with_way(refusal, way)
}

/// py: `semantic/aggregates.py:1353`
pub fn deferred_composition_diagnostic(ast: &Ast, expression: Expr) -> Arc<Diagnostic> {
    let name = first_call(ast, expression, aggregates_rows).map_or_else(
        || first_aggregate_name(ast, expression),
        |aggregate| callee_name(ast, aggregate),
    );
    let Some(form) = refused_output_form(ast, expression) else {
        // A later query has no type for it either.
        let message = format!("Pietto finds no type for an output that computes over {name}()");
        return _diagnostic(ast, expression, "PIE-S2310", &message, None);
    };
    _diagnostic(
        ast,
        expression,
        "PIE-S2310",
        &format!("An output that computes over {name}() cannot hold {form}"),
        Some(&format!(
            "select the {name}() under a name in one query, then compute with that name in another that reads it \
             with `from`"
        )),
    )
}

/// py: `semantic/aggregates.py:1373`
pub fn nested_aggregate_diagnostic(ast: &Ast, expression: Id<CallExpr>) -> Arc<Diagnostic> {
    let name = callee_name(ast, expression);
    _diagnostic(
        ast,
        Expr::CallExpr(expression),
        "PIE-S2311",
        &format!("Nested aggregate {name}() is not supported"),
        None,
    )
}

/// py: `semantic/aggregates.py:1385`
pub fn mixed_projection_diagnostic(ast: &Ast, expression: Expr) -> Arc<Diagnostic> {
    _diagnostic(
        ast,
        expression,
        "PIE-S2312",
        "Aggregate projections cannot be mixed with non-aggregate projections without GROUP BY",
        Some(
            "group by the other fields, or select only aggregates here and add the other columns in another \
             query that reads this one with `from`",
        ),
    )
}

/// py: `semantic/aggregates.py:1398`
pub fn aggregate_alias_required_diagnostic(ast: &Ast, expression: Id<CallExpr>) -> Arc<Diagnostic> {
    let name = callee_name(ast, expression);
    _diagnostic(
        ast,
        Expr::CallExpr(expression),
        "PIE-S2313",
        &format!("Aggregate {name}() projection requires an explicit alias"),
        None,
    )
}

/// py: `semantic/aggregates.py:1410` — an aggregate argument of an unsupported type `actual`, which
/// the message names as `shown`, over the rows of `row`, None for those of a project's JOIN. A call
/// `in_having` has no generator in its place.
pub fn wrong_argument_type_diagnostic(
    ast: &Ast,
    expression: Id<CallExpr>,
    shown: &str,
    actual: &ValueType,
    lets: Option<&IndexMap<String, Expr>>,
    row: Option<&RowSchema>,
    in_having: bool,
) -> Arc<Diagnostic> {
    let name = callee_name(ast, expression);
    let call = Expr::CallExpr(expression);
    if let Some(generator) = _generator_argument(ast, expression) {
        let node = ast.get(generator);
        if GROUP_TEST_AGGREGATE_NAMES.contains(&name.as_str()) {
            return with_suggestion(
                _diagnostic(
                    ast,
                    node.body,
                    "PIE-S2202",
                    &format!(
                        "Expected Bool expression in {} predicate",
                        name.to_uppercase()
                    ),
                    None,
                ),
                _group_test_body_hint(ast, generator, Some(&actual.resolved_type.name)),
            );
        }
        let binder = &node.binding_name;
        let suggestion = match node.body {
            Expr::NameExpr(body) if _is_builtin(actual, "Bool") => {
                Some(counting_way(ast, node, &ast.get(body).name))
            }
            _ => None,
        };
        let refusal = _diagnostic(
            ast,
            call,
            "PIE-S2314",
            &format!(
                "Aggregate function {name} of a generator adds an Int field of {binder}, got {shown}"
            ),
            None,
        );
        return with_way(refusal, suggestion);
    }
    let expected = if name == COUNT_AGGREGATE_NAME {
        "concrete non-Any"
    } else if name == COUNT_DISTINCT_AGGREGATE_NAME
        || ORDERED_VALUE_AGGREGATE_NAMES.contains(&name.as_str())
    {
        "Bool, Int, Float, Decimal, Text, Date, Timestamp, Duration, Instant, or UUID"
    } else if [MIN_AGGREGATE_NAME, MAX_AGGREGATE_NAME].contains(&name.as_str()) {
        "Int, Float, Decimal, Date, Timestamp, Duration, or Instant"
    } else if interpolates(&name) {
        "Int, Float or Decimal"
    } else if FLOAT_STATISTIC_AGGREGATE_NAMES.contains(&name.as_str()) {
        "Int or Float"
    } else {
        "Int, Float, Decimal, or Duration"
    };
    let argument = ast.get(expression).arguments.first().copied();
    // The field or `let` that a direct argument reads, bare or qualified (`sales.paid`), and bare
    // where the generator of a `sum` over JOIN rows reads it.
    let read = (argument.map(|argument| name_of(ast, as_written(ast, argument))))
        .filter(|name| !name.is_empty());
    let joined = row.is_none_or(|row| row.joined);
    let counted = joined || in_having;
    let argument_way = |word: &str| {
        let (key, source) = row
            .and_then(|row| unique_key(ast, expression, row, read.as_deref()))
            .unwrap_or_default();
        let operands = [read.clone()];
        let computed = computed_lets(ast, &operands, lets);
        let order = Order {
            key: &key,
            source,
            joined,
            computed: &computed,
        };
        ordered_way(Kind::Operator, word, "", &operands, order).map(|way| way.text)
    };
    let suggestion = match (name.as_str(), &read) {
        (SUM_AGGREGATE_NAME, Some(read)) if _is_builtin(actual, "Bool") => {
            Some(match member_field(read, lets, counted) {
                Some(field) => format!("count with `sum(1 for o in group if o.{field})`"),
                None => format!("count with `sum(1 if {read} else 0)`"),
            })
        }
        (MAX_AGGREGATE_NAME | MIN_AGGREGATE_NAME, Some(read)) if _is_builtin(actual, "Bool") => {
            let test = if name == MAX_AGGREGATE_NAME {
                "any"
            } else {
                "all"
            };
            let test = group_test(test, read, lets, counted);
            Some(format!("for a test of the group write `{test}`"))
        }
        // `first` reads one source.
        (MAX_AGGREGATE_NAME | MIN_AGGREGATE_NAME, _)
            if _is_builtin(actual, "Text") && row.is_some_and(|row| !row.joined) =>
        {
            argument_way(&format!("{name} Text"))
        }
        ("avg", _) if _is_builtin(actual, "Bool") => argument_way("avg Bool"),
        // The argument as written: after a JOIN its bare name can be of two inputs.
        _ if expected == "Int or Float" && _is_builtin(actual, "Decimal") => argument
            .filter(|argument| takes_form(ast, *argument, lets, None))
            .and_then(|argument| expression_text(ast, argument, None))
            .map(|written| format!("compute it in Float with `{name}(Float({written}))`")),
        _ => None,
    };
    let refusal = _diagnostic(
        ast,
        call,
        "PIE-S2314",
        &format!("Aggregate function {name} expects {expected} field argument, got {shown}"),
        None,
    );
    with_way(refusal, suggestion)
}

/// The way for the `sum` of the Bool `field` of the members of `generator`, whose own test still leaves
/// out the same ones.
pub(crate) fn counting_way(ast: &Ast, generator: &GeneratorExpr, field: &str) -> String {
    let (binder, source) = (&generator.binding_name, generator.source.join("."));
    let read = format!("{binder}.{field}");
    let written = |test| written_name(ast, test).or_else(|| written_comparison(ast, test));
    let test = match generator.condition.map(written) {
        Some(Some(test)) if test != read => format!("{test} and {read}"),
        Some(None) => format!("{read} and (...)"),
        _ => read,
    };
    format!("count with `sum(1 for {binder} in {source} if {test})`")
}

/// The field of a group's row that a generator can test in place of `read`: it reads the fields of
/// one input and no `let`. None where the rows are `counted`: those of a JOIN, and in `having`.
fn member_field<'a>(
    read: &'a str,
    lets: Option<&IndexMap<String, Expr>>,
    counted: bool,
) -> Option<&'a str> {
    let is_let = lets.is_some_and(|lets| lets.contains_key(read));
    (!counted && !is_let).then(|| read.rsplit('.').next().unwrap_or(read))
}

/// The `test` of a group, `any` or `all`, over the Bool `read` of its rows.
pub(crate) fn group_test(
    test: &str,
    read: &str,
    lets: Option<&IndexMap<String, Expr>>,
    counted: bool,
) -> String {
    match member_field(read, lets, counted) {
        Some(field) => format!("{test}(o.{field} for o in group)"),
        None if test == "any" => format!("sum(1 if {read} else 0) > 0"),
        None => format!("sum(0 if {read} else 1) == 0"),
    }
}

/// The names among `operands` that are a `let` of a computed value.
pub(crate) fn computed_lets(
    ast: &Ast,
    operands: &[Option<String>],
    lets: Option<&IndexMap<String, Expr>>,
) -> Vec<String> {
    let hops = lets.map_or(0, IndexMap::len);
    let computed = |name: &&String| {
        let value = lets.and_then(|lets| lets.get(*name));
        value.is_some_and(|value| written_name(ast, _let_read(ast, *value, lets, hops).0).is_none())
    };
    let names = operands.iter().flatten();
    names.filter(computed).cloned().collect()
}

/// What PIE-S2315 knows of the argument it refuses, which decides the way it names: a value
/// staged in another query keeps the argument's type, so that way needs one.
#[derive(Clone, Copy, Debug)]
pub enum RefusedArgument<'a> {
    /// The argument has this canonical type.
    Typed(&'a ValueType),
    /// The argument has no result type, such as a `Decimal` times a `Float`; the types of its
    /// parts, where known, with the expansions of the aliases they name, tell why.
    Untyped(
        Option<&'a IndexMap<Expr, Arc<ValueType>>>,
        Option<&'a crate::semantic::expressions::TypeExpansions>,
    ),
    /// The argument reads a row of unknown type, whose staged columns are of unknown type too.
    OfUnknownRow,
}

/// py: `semantic/aggregates.py:1490` — an aggregate argument expression deferred beyond the MVP.
/// `lets` are the query's `let` values, which a `sum` or `avg` argument reads in place of their
/// names (PL.48 (1)), so that the way it names is the same for every spelling; with
/// `single_known_input`, `min` and `max` take what a `sum` does (`accepts_projection_argument`).
pub fn deferred_argument_expression_diagnostic(
    ast: &Ast,
    expression: Id<CallExpr>,
    argument: RefusedArgument<'_>,
    lets: Option<&IndexMap<String, Expr>>,
    single_known_input: bool,
) -> Arc<Diagnostic> {
    let name = callee_name(ast, expression);
    let call = Expr::CallExpr(expression);
    if let Some(generator) = _generator_argument(ast, expression) {
        let node = ast.get(generator);
        if GROUP_TEST_AGGREGATE_NAMES.contains(&name.as_str()) {
            return with_suggestion(
                _diagnostic(
                    ast,
                    node.body,
                    "PIE-S2202",
                    &format!(
                        "{} predicate requires a known Bool expression.",
                        name.to_uppercase()
                    ),
                    None,
                ),
                _group_test_body_hint(ast, generator, None),
            );
        }
        // The body's field, such as `price` of `o.price`, names the staged column.
        let field = match node.body {
            Expr::DottedNameExpr(id) => ast.get(id).parts.last().cloned(),
            Expr::NameExpr(id) => Some(ast.get(id).name.clone()),
            _ => None,
        }
        .unwrap_or_else(|| "v".to_owned());
        return _diagnostic(
            ast,
            call,
            "PIE-S2314",
            &format!(
                "Aggregate function {name} of a generator adds an Int field of {}; a Float or Decimal sum is not \
                 available yet",
                node.binding_name
            ),
            Some(&format!(
                "write the test in the argument: `{name}({field} if test else None)`, which leaves the other rows out"
            )),
        );
    }
    let arguments = &ast.get(expression).arguments;
    let hops = lets.map_or(0, IndexMap::len);
    let conditional = arguments.len() == 1
        && CONDITIONAL_AGGREGATE_NAMES.contains(&name.as_str())
        && matches!(
            _let_read(ast, arguments[0], lets, hops).0,
            Expr::ConditionalExpr(_)
        );
    let mut suggestion = None;
    let extremum = [MIN_AGGREGATE_NAME, MAX_AGGREGATE_NAME].contains(&name.as_str());
    let sums = [SUM_AGGREGATE_NAME, AVG_AGGREGATE_NAME].contains(&name.as_str())
        || extremum && single_known_input && !conditional;
    let statistic = FLOAT_STATISTIC_AGGREGATE_NAMES.contains(&name.as_str());
    let counts = name == COUNT_AGGREGATE_NAME;
    let message = if sums || conditional || statistic || counts {
        // The rule of `_is_supported_sum_avg_numeric_expression_shape`, as written, and the
        // ways past it that the argument can take: a staged column only for a typed value, and
        // that of `x if test else None` skips the None rows; a None alone has no way.
        if let [value, rest @ ..] = arguments.as_slice()
            && (rest.is_empty() || interpolates(&name))
            && !is_null_literal(ast, _let_read(ast, *value, lets, hops).0)
        {
            let staged = format!(
                "select the expression under a name in one query and `{name}` that name in another that reads \
                 it with `from`"
            );
            suggestion = match argument {
                RefusedArgument::Typed(value_type) if value_type.kind != ValueTypeKind::Known => {
                    None
                }
                RefusedArgument::Typed(_) | RefusedArgument::OfUnknownRow => {
                    Some(match _let_read(ast, *value, lets, hops).0 {
                        // Only `else None` skips the rows; `else 0` stages as written.
                        Expr::ConditionalExpr(id)
                            if is_null_literal(
                                ast,
                                _let_read(ast, ast.get(id).when_false, lets, hops).0,
                            ) =>
                        {
                            format!(
                                "select `v = x if test else None` in one query, then `{name}(v)` in another \
                                 that reads it with `from`, which skips the None rows"
                            )
                        }
                        _ => staged,
                    })
                }
                RefusedArgument::Untyped(types, type_expansions) => {
                    let cause = types.and_then(|types| {
                        let followed = &mut HashSet::new();
                        _untyped_cause(ast, &name, *value, types, type_expansions, lets, followed)
                    });
                    // `count_distinct` takes no `Float(...)` in a conditional.
                    let direct = || {
                        let conditional_of = conditional.then_some(name.as_str());
                        (sums || conditional && name != COUNT_DISTINCT_AGGREGATE_NAME)
                            && takes_form(ast, *value, lets, conditional_of)
                    };
                    Some(match cause {
                        None if always_none_branch(ast, *value, lets).is_some() => {
                            ALWAYS_NONE.to_owned()
                        }
                        None if expressions_below(ast, _let_read(ast, *value, lets, hops).0)
                            .filter_map(call_of)
                            .filter_map(|call| simple_callee(ast, call))
                            .any(|callee| WINDOW_FUNCTION_NAMES.contains(&callee)) =>
                        {
                            format!(
                                "a window function cannot stand in an aggregate; select it with its `window` \
                                 specification under a name in one query and `{name}` that name in another \
                                 that reads it with `from`"
                            )
                        }
                        Some((cause, Some((way, true)))) if direct() => {
                            format!("{cause}; write {way}")
                        }
                        Some((cause, Some((way, _)))) => {
                            format!("{cause}; write {way} and {staged}")
                        }
                        cause => format!(
                            "{}, and no {name} of it exists yet",
                            cause.map_or("the argument has no type".to_owned(), |(cause, _)| cause)
                        ),
                    })
                }
            };
        }
        if sums {
            let types = if extremum {
                "Int, Float, Decimal, Date, Timestamp, Duration or Instant"
            } else {
                "Int, Float, Decimal or Duration"
            };
            format!(
                "Aggregate function {name} takes a field, fields and number literals joined by `+`, `-` and `*`, \
                 `Float(...)` of these, or a conditional of these, of an {types} type"
            )
        } else if statistic {
            format!("Aggregate function {name} takes a field or `Float(...)`")
        } else if counts {
            // The rule of `_count_expression_shape`.
            "Aggregate function count takes a field, fields and constants joined by `+`, `-`, `*`, `%`, `and` \
             and `or`, `lower(...)`, `trim(...)` or `len(...)` of these, or a conditional of these"
                .to_owned()
        } else {
            let arithmetic = if name == COUNT_DISTINCT_AGGREGATE_NAME {
                ""
            } else {
                "arithmetic of them, "
            };
            format!(
                "Aggregate function {name} takes a conditional that reads a field and whose values are fields, \
                 {arithmetic}constants or None"
            )
        }
    } else {
        format!(
            "Aggregate function {name} requires a direct field argument; expression arguments are not supported yet"
        )
    };
    _diagnostic(ast, call, "PIE-S2315", &message, suggestion.as_deref())
}

/// What a project says where [`always_none_branch`] finds a value.
pub const ALWAYS_NONE: &str = "a value that is None in every row has no type here: write `None` itself in the \
     conditional that takes it";

/// The first value of a conditional within `expression` that is None in every row without being
/// the word `None`: a `let` name of it, or another conditional of nothing else.
#[must_use]
pub fn always_none_branch(
    ast: &Ast,
    expression: Expr,
    lets: Option<&IndexMap<String, Expr>>,
) -> Option<Expr> {
    let empty = IndexMap::new();
    let lets = lets.unwrap_or(&empty);
    let mut followed = HashSet::new();
    let mut pending = vec![expression];
    while let Some(node) = pending.pop() {
        if let Expr::ConditionalExpr(id) = node {
            let node = ast.get(id);
            let none = |value: &Expr| {
                !is_null_literal(ast, *value)
                    && crate::semantic::expressions::_reads_only_null(ast, *value, lets)
            };
            if let Some(found) = [node.when_true, node.when_false].into_iter().find(none) {
                return Some(found);
            }
        }
        if let Expr::NameExpr(id) = node
            && let Some(value) = lets.get(&ast.get(id).name)
            && followed.insert(*value)
        {
            pending.push(*value);
        }
        pending.extend(child_expressions(ast, node).into_iter().rev());
    }
    None
}

/// The refusal of an argument over the rows of a JOIN, or of one relation.
#[must_use]
pub fn deferred_argument(joined: bool) -> DeferredArgument {
    if joined {
        deferred_joined_argument_diagnostic
    } else {
        deferred_argument_expression_diagnostic
    }
}

pub type DeferredArgument = fn(
    &Ast,
    Id<CallExpr>,
    RefusedArgument<'_>,
    Option<&IndexMap<String, Expr>>,
    bool,
) -> Arc<Diagnostic>;

/// The same over the rows of a JOIN, which can repeat the row that the second query would add.
fn deferred_joined_argument_diagnostic(
    ast: &Ast,
    expression: Id<CallExpr>,
    argument: RefusedArgument<'_>,
    lets: Option<&IndexMap<String, Expr>>,
    single_known_input: bool,
) -> Arc<Diagnostic> {
    let refusal = deferred_argument_expression_diagnostic(
        ast,
        expression,
        argument,
        lets,
        single_known_input,
    );
    let staged = (refusal.suggestion.as_ref())
        .and_then(|hint| hint.as_str())
        .is_some_and(|hint| hint.contains("in one query"));
    if !staged {
        return refusal;
    }
    let mut refusal = Arc::unwrap_or_clone(refusal);
    let more = "; where a JOIN repeats the row, a query between the two groups by its key";
    refusal.message.push_str(more);
    if let Some(hint) = &mut refusal.suggestion {
        hint.push_str(more);
    }
    Arc::new(refusal)
}

/// `expression`, a `let` name read as its value, `hops` reads deep at most (a binding that reads
/// itself is reported where it is bound), with the reads left.
fn _let_read(
    ast: &Ast,
    expression: Expr,
    lets: Option<&IndexMap<String, Expr>>,
    hops: usize,
) -> (Expr, usize) {
    match expression {
        Expr::NameExpr(id) if hops > 0 => lets
            .and_then(|lets| lets.get(&ast.get(id).name))
            .map_or((expression, hops), |value| {
                _let_read(ast, *value, lets, hops - 1)
            }),
        _ => (expression, hops),
    }
}

/// Why an argument of the aggregate `name` without a type has none, as PIE-S2105 says it outside an
/// aggregate: the first part without a type whose operands have types that do not join, each `let`
/// name without a type read as its value; and what to write there: `Float(...)`, which may stand in
/// an aggregate (true), or the calls of `times::refusal`, which may not, where the aggregate takes
/// what they give.
fn _untyped_cause(
    ast: &Ast,
    name: &str,
    expression: Expr,
    types: &IndexMap<Expr, Arc<ValueType>>,
    type_expansions: Option<&crate::semantic::expressions::TypeExpansions>,
    lets: Option<&IndexMap<String, Expr>>,
    followed: &mut HashSet<Expr>,
) -> Option<(String, Option<(String, bool)>)> {
    let typed = |part: Expr| {
        types
            .get(&part)
            // The argument of a def that does not fit its parameter has no type in the body.
            .filter(|value_type| {
                value_type.kind == ValueTypeKind::Known
                    && _fits_parameters(
                        ast,
                        part,
                        value_type,
                        &mut Vec::new(),
                        type_expansions,
                        false,
                        None,
                        None,
                    )
            })
            .map(|value_type| {
                crate::semantic::expressions::_canonical_value_type(
                    ast,
                    value_type,
                    type_expansions,
                    true,
                )
                .resolved_type
                .name
                .clone()
            })
    };
    if typed(expression).is_some() {
        return None;
    }
    if let Expr::NameExpr(id) = expression
        && let Some(value) = lets.and_then(|lets| lets.get(&ast.get(id).name))
    {
        // A value read again has no cause, or the walk had ended.
        return (followed.insert(*value))
            .then(|| _untyped_cause(ast, name, *value, types, type_expansions, lets, followed))
            .flatten();
    }
    if let Some(cause) = child_expressions(ast, expression)
        .into_iter()
        .find_map(|child| _untyped_cause(ast, name, child, types, type_expansions, lets, followed))
    {
        return Some(cause);
    }
    let floated = |left: Expr, right: Expr| {
        let names = [left, right].map(typed);
        let exact = match names.each_ref().map(Option::as_deref) {
            [Some("Decimal" | "Int"), Some("Float")] => left,
            [Some("Float"), Some("Decimal" | "Int")] => right,
            _ => return None,
        };
        if let Expr::BinaryExpr(_) = expression {
            return expression_text(ast, expression, Some(exact))
                .map(|form| (format!("`{form}`"), true));
        }
        let [converted, written] =
            [Some(exact), None].map(|floated| expression_text(ast, exact, floated));
        Some((format!("`{}` for `{}`", converted?, written?), true))
    };
    let cause = match expression {
        Expr::BinaryExpr(id) => {
            let node = ast.get(id);
            let (left, right) = (typed(node.left)?, typed(node.right)?);
            let pair = [left.as_str(), right.as_str()];
            let temporal = crate::semantic::times::refusal(&node.operator, &left, &right);
            let mixed = pair.contains(&"Decimal") && pair.contains(&"Float");
            let rule = match node.operator.as_str() {
                "+" | "-" | "*" => Some(crate::semantic::expressions::_DECIMAL_FLOAT),
                "/" | "%" => Some(crate::semantic::expressions::_DECIMAL_FLOAT_QUOTIENT),
                _ => None,
            };
            Some(if let Some(rule) = rule.filter(|_| mixed) {
                let cause = format!("{rule}, here {left} and {right}");
                return Some((cause, floated(node.left, node.right)));
            } else if let Some((rule, hint)) =
                temporal.filter(|_| matches!(node.operator.as_str(), "+" | "-" | "*" | "/" | "%"))
            {
                // The way gives a time, but for `-` of two times, one of which may be a Text.
                let time = |name: &&str| matches!(*name, "Date" | "Timestamp" | "Instant");
                let apart = |name: &&str| time(name) || *name == "Text";
                let gives_time =
                    pair.iter().any(time) && !(node.operator == "-" && pair.iter().all(apart));
                let takes = match name {
                    "min" | "max" => true,
                    "sum" | "avg" => !gives_time,
                    _ => false,
                };
                let way = hint.strip_prefix("write ").filter(|_| takes);
                return Some((rule, way.map(|way| (way.to_owned(), false))));
            } else {
                format!("`{}` of {left} and {right} has no type", node.operator)
            })
        }
        Expr::UnaryExpr(id) => {
            let node = ast.get(id);
            Some(format!(
                "`{}` of {} has no type",
                node.operator,
                typed(node.operand)?
            ))
        }
        Expr::ComparisonExpr(id) => {
            let node = ast.get(id);
            let (left, right) = (typed(node.left)?, typed(node.right)?);
            (left != right)
                .then(|| format!("`{}` does not compare {left} and {right}", node.operator))
        }
        Expr::ConditionalExpr(id) => {
            let node = ast.get(id);
            let test = typed(node.condition)?;
            if test != "Bool" {
                let cause = format!("the test of a conditional is {test}, not Bool");
                return Some((cause, None));
            }
            let (left, right) = (typed(node.when_true)?, typed(node.when_false)?);
            return (left != right).then(|| {
                let cause =
                    format!("the branches of a conditional differ, here {left} and {right}");
                (cause, floated(node.when_true, node.when_false))
            });
        }
        Expr::CastExpr(id) => {
            let node = ast.get(id);
            let source = typed(node.value)?;
            Some(format!(
                "no conversion from {source} to {} exists",
                ast.get(node.target).name
            ))
        }
        _ => None,
    };
    cause.map(|cause| (cause, None))
}

/// py: `semantic/aggregates.py:1541` — PIE-S2334 for a generator over an input row whose fields are not known.
pub fn unknown_row_generator_diagnostic(
    ast: &Ast,
    expression: Id<CallExpr>,
) -> Option<Arc<Diagnostic>> {
    let generator = _generator_argument(ast, expression)?;
    Some(_diagnostic(
        ast,
        Expr::CallExpr(expression),
        "PIE-S2334",
        &format!(
            "{}(... for {} in group ...) reads an input whose fields are not known; give its source a shape",
            callee_name(ast, expression),
            ast.get(generator).binding_name
        ),
        None,
    ))
}

/// py: `semantic/aggregates.py:1559`
pub fn _generator_argument(ast: &Ast, expression: Id<CallExpr>) -> Option<Id<GeneratorExpr>> {
    match ast.get(expression).arguments.as_slice() {
        [Expr::GeneratorExpr(generator)] => Some(*generator),
        _ => None,
    }
}

/// py: `semantic/aggregates.py:1566`
pub fn _group_test_body_hint(
    ast: &Ast,
    generator: Id<GeneratorExpr>,
    actual_name: Option<&str>,
) -> String {
    let node = ast.get(generator);
    match node.body {
        Expr::NameExpr(body) if matches!(actual_name, Some("Int" | "Float" | "Decimal")) => {
            format!(
                "write the body as a test, such as `{}.{} > 0`",
                node.binding_name,
                ast.get(body).name
            )
        }
        _ => "write the body as a test, such as a comparison".to_owned(),
    }
}

/// py: `semantic/aggregates.py:1579`
pub fn _is_builtin(value_type: &ValueType, name: &str) -> bool {
    value_type.resolved_type.kind == TypeKind::Builtin && value_type.resolved_type.name == name
}

/// py: `semantic/aggregates.py:1586`
pub fn _expected_arity_text(function_name: &str) -> String {
    expected_semantic_aggregate_arities(function_name)
        .iter()
        .map(i64::to_string)
        .collect::<Vec<_>>()
        .join(" or ")
}

/// py: `semantic/aggregates.py:1593` — a `hint` follows the message after `; ` and is the JSON suggestion.
pub fn _diagnostic(
    ast: &Ast,
    expression: Expr,
    code: &str,
    message: &str,
    hint: Option<&str>,
) -> Arc<Diagnostic> {
    let message = match hint {
        None => message.to_owned(),
        Some(hint) => format!("{message}; {hint}"),
    };
    Arc::new(crate::py::diagnostic(
        crate::py::span(ast, expression.raw()),
        code,
        Severity::Error,
        message,
        hint.map(str::to_owned),
    ))
}

/// py: `semantic/aggregates.py:1618` — PIE-S2104 for a string_agg, first or last without its internal ORDER BY.
pub fn internal_order_diagnostic(ast: &Ast, expression: Id<CallExpr>) -> Option<Arc<Diagnostic>> {
    let name = callee_name(ast, expression);
    if !ORDERED_AGGREGATE_NAMES.contains(&name.as_str())
        || !ast.get(expression).aggregate_order_by.is_empty()
    {
        return None;
    }
    let hint = ORDERED_VALUE_AGGREGATE_NAMES
        .contains(&name.as_str())
        .then(|| format!("a group's rows have no order: write `{name}(x, order by k, id)`"));
    Some(_diagnostic(
        ast,
        Expr::CallExpr(expression),
        "PIE-S2104",
        &format!("Invalid arguments for aggregate {name}: expected ORDER BY key"),
        hint.as_deref(),
    ))
}
