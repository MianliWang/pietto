//! Mirror of `pietto.semantic.aggregates` (`src/pietto/semantic/aggregates.py`, 1635 lines; Pietto 191f0eed).

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, LazyLock};

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, BetweenExpr, BinaryExpr, CallExpr, CastExpr, ComparisonExpr, ConditionalExpr, Expr,
    GeneratorExpr, Id, IsNullExpr, LiteralValue, MembershipExpr, NameOrDotted, Nullability,
    OrderItem, RelationMembershipExpr, UnaryExpr,
};
use pietto_diag::errors::{Diagnostic, Severity};

use crate::semantic::model::{
    EffectiveNullability, ResolvedType, RowSchema, TypeKind, ValueType, ValueTypeKind,
};
use crate::semantic::type_aliases::DepthExceeded;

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

fn simple_callee(ast: &Ast, call: Id<CallExpr>) -> Option<&str> {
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

/// py: `semantic/aggregates.py:196`
pub fn semantic_aggregate_call_name(ast: &Ast, expression: Expr) -> Option<String> {
    let call = call_of(expression)?;
    let name = simple_callee(ast, call)?;
    if list_generator_of(ast, expression).is_some() {
        return None;
    }
    (SEMANTIC_AGGREGATE_NAMES.contains(&name)
        || (GROUP_TEST_AGGREGATE_NAMES.contains(&name) && _generator_argument(ast, call).is_some()))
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

/// py: `semantic/aggregates.py:241`
pub fn contains_aggregate(ast: &Ast, expression: Expr) -> bool {
    is_aggregate_call(ast, expression)
        || child_expressions(ast, expression)
            .into_iter()
            .any(|child| contains_aggregate(ast, child))
}

/// py: `semantic/aggregates.py:249`
pub fn contains_semantic_aggregate(ast: &Ast, expression: Expr) -> bool {
    is_semantic_aggregate_call(ast, expression)
        || child_expressions(ast, expression)
            .into_iter()
            .any(|child| contains_semantic_aggregate(ast, child))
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
    if is_aggregate_call(ast, expression) {
        return call_of(expression);
    }
    child_expressions(ast, expression)
        .into_iter()
        .find_map(|child| first_aggregate_call(ast, child))
}

/// py: `semantic/aggregates.py:272`
pub fn first_semantic_aggregate_call(ast: &Ast, expression: Expr) -> Option<Id<CallExpr>> {
    if is_semantic_aggregate_call(ast, expression) {
        return call_of(expression);
    }
    child_expressions(ast, expression)
        .into_iter()
        .find_map(|child| first_semantic_aggregate_call(ast, child))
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
    let is_aggregate = is_semantic_aggregate_call(ast, expression);
    if is_aggregate && inside_aggregate {
        return call_of(expression);
    }
    child_expressions(ast, expression)
        .into_iter()
        .find_map(|child| _nested_semantic_aggregate(ast, child, inside_aggregate || is_aggregate))
}

/// py: `semantic/aggregates.py:335` — the direct aggregate, key and literal leaves of a scalar composition.
pub fn aggregate_composition_leaves(ast: &Ast, expression: Expr) -> Option<Vec<Expr>> {
    if is_semantic_aggregate_call(ast, expression)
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
        Expr::BinaryExpr(id) => {
            matches!(ast.get(id).operator.as_str(), "+" | "-" | "*" | "/" | "%")
        }
        Expr::UnaryExpr(id) => matches!(ast.get(id).operator.as_str(), "+" | "-"),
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
    if function_name == COUNT_DISTINCT_AGGREGATE_NAME {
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
                     or UUID field argument, got {}",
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
        return _is_supported_sum_avg_numeric_expression_shape(ast, value, value_type);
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
        _ => false,
    }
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
    let lets = lets?;
    let mut field = expression;
    for _ in 0..=lets.len() {
        if !ast.inlined_arguments(field).is_empty() {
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
            _expand_let_references(
                ast,
                expression,
                let_expansions,
                &BTreeSet::new(),
                &mut HashMap::new(),
            )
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
        && matches!(expression, Expr::BinaryExpr(_) | Expr::UnaryExpr(_));
    if !computed_extremum && !LET_EXPANDABLE_AGGREGATE_ARGUMENT_NAMES.contains(&function_name) {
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
    let mut pending = vec![expression];
    while let Some(node) = pending.pop() {
        if let Expr::NameExpr(id) = node
            && let_expansions.contains_key(&ast.get(id).name)
        {
            return true;
        }
        pending.extend(child_expressions(ast, node));
    }
    false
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
        && !([MIN_AGGREGATE_NAME, MAX_AGGREGATE_NAME].contains(&function_name)
            && (matches!(expression, Expr::NameExpr(_))
                || (!input_schema.joined
                    && matches!(expression, Expr::BinaryExpr(_) | Expr::UnaryExpr(_)))))
}

/// The memo of `_expand_let_references`: `(name, let_stack) -> expansion`.
pub type LetExpansionMemo = HashMap<(String, BTreeSet<String>), Expr>;

/// py: `semantic/aggregates.py:735`
///
/// # Panics
/// `AssertionError` on a `CollectRelationExpr`, as Python.
pub fn _expand_let_references(
    ast: &mut Ast,
    expression: Expr,
    let_expansions: &IndexMap<String, Expr>,
    let_stack: &BTreeSet<String>,
    memo: &mut LetExpansionMemo,
) -> Expr {
    assert!(
        _known_expression(expression),
        "Unsupported aggregate expression: CollectRelationExpr"
    );
    let mut expand = |ast: &mut Ast, child: Expr| {
        _expand_let_references(ast, child, let_expansions, let_stack, memo)
    };
    match expression {
        Expr::NameExpr(id) => {
            let name = ast.get(id).name.clone();
            let Some(&value) = let_expansions.get(&name) else {
                return expression;
            };
            if let_stack.contains(&name) {
                return expression;
            }
            // A let read again on the same path expands to the same value; reuse
            // it, so a chain of lets that each read the last twice stays linear.
            let key = (name.clone(), let_stack.clone());
            if let Some(&known) = memo.get(&key) {
                return known;
            }
            let mut stack = let_stack.clone();
            stack.insert(name);
            let expanded = _expand_let_references(ast, value, let_expansions, &stack, memo);
            memo.insert(key, expanded);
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
    let mut pending = vec![expression];
    while let Some(current) = pending.pop() {
        if is_direct_field_argument(current) {
            if expression_value_types
                .get(&current)
                .is_none_or(|t| t.kind == ValueTypeKind::Unknown)
            {
                return true;
            }
        } else {
            pending.extend(child_expressions(ast, current).into_iter().rev());
        }
    }
    false
}

/// py: `semantic/aggregates.py:918`
pub fn is_supported_numeric_argument(value_type: &ValueType) -> bool {
    ["Int", "Float", "Decimal"]
        .iter()
        .any(|name| _is_builtin(value_type, name))
}

/// py: `semantic/aggregates.py:924`
pub fn is_supported_extrema_argument(value_type: &ValueType) -> bool {
    ["Int", "Float", "Decimal", "Date", "Timestamp"]
        .iter()
        .any(|name| _is_builtin(value_type, name))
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

fn is_null_literal(ast: &Ast, expression: Expr) -> bool {
    matches!(expression, Expr::LiteralExpr(id) if matches!(ast.get(id).value, LiteralValue::None))
}

/// py: `semantic/aggregates.py:975` — (valid shape, has direct field leaf) for count expressions.
pub fn _count_expression_shape(ast: &Ast, expression: Expr, null_operands: bool) -> (bool, bool) {
    match expression {
        Expr::NameExpr(_) | Expr::DottedNameExpr(_) => (true, true),
        Expr::LiteralExpr(_) | Expr::ParameterRefExpr(_) => (true, false),
        Expr::UnaryExpr(id) => {
            let node = ast.get(id);
            if !matches!(node.operator.as_str(), "+" | "-") {
                return (false, false);
            }
            _count_expression_shape(ast, node.operand, null_operands)
        }
        Expr::BinaryExpr(id) => {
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
            let (left_valid, left_has_field) =
                _count_expression_shape(ast, node.left, null_operands);
            let (right_valid, right_has_field) =
                _count_expression_shape(ast, node.right, null_operands);
            (left_valid && right_valid, left_has_field || right_has_field)
        }
        Expr::CallExpr(id) => {
            let node = ast.get(id);
            match simple_callee(ast, id) {
                Some("lower" | "trim" | "len") if node.arguments.len() == 1 => {
                    _count_expression_shape(ast, node.arguments[0], null_operands)
                }
                _ => (false, false),
            }
        }
        _ => (false, false),
    }
}

/// py: `semantic/aggregates.py:1024`
pub fn _is_field_only_numeric_shape(ast: &Ast, expression: Expr) -> bool {
    match expression {
        Expr::NameExpr(_) | Expr::DottedNameExpr(_) => true,
        Expr::UnaryExpr(id) => {
            let node = ast.get(id);
            matches!(node.operator.as_str(), "+" | "-")
                && _is_field_only_numeric_shape(ast, node.operand)
        }
        Expr::BinaryExpr(id) => {
            let node = ast.get(id);
            matches!(node.operator.as_str(), "+" | "-" | "*")
                && _is_field_only_numeric_shape(ast, node.left)
                && _is_field_only_numeric_shape(ast, node.right)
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
    if _is_field_only_numeric_shape(ast, expression) {
        return is_supported_numeric_argument(value_type);
    }
    let (is_valid, has_field, has_literal) = _numeric_literal_argument_shape(ast, expression);
    is_valid
        && has_field
        && has_literal
        && (_is_builtin(value_type, "Int") || _is_builtin(value_type, "Float"))
}

/// py: `semantic/aggregates.py:1056` — (valid, has direct field leaf, has Int/Float literal leaf).
pub fn _numeric_literal_argument_shape(ast: &Ast, expression: Expr) -> (bool, bool, bool) {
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
            _numeric_literal_argument_shape(ast, node.operand)
        }
        Expr::BinaryExpr(id) => {
            let node = ast.get(id);
            if !matches!(node.operator.as_str(), "+" | "-" | "*") {
                return (false, false, false);
            }
            let left = _numeric_literal_argument_shape(ast, node.left);
            let right = _numeric_literal_argument_shape(ast, node.right);
            (left.0 && right.0, left.1 || right.1, left.2 || right.2)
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
        SUM_AGGREGATE_NAME | AVG_AGGREGATE_NAME => is_supported_numeric_argument(value_type),
        MIN_AGGREGATE_NAME | MAX_AGGREGATE_NAME => is_supported_extrema_argument(value_type),
        STRING_AGGREGATE_NAME => _is_builtin(value_type, "Text"),
        _ if FLOAT_STATISTIC_AGGREGATE_NAMES.contains(&function_name) => {
            is_supported_stddev_argument(value_type)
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
    let float = match fraction {
        Expr::LiteralExpr(id) => ast.get(id).value.binary64(),
        Expr::ParameterRefExpr(id)
            if ast.get(id).type_name == "Float"
                && ast.get(id).nullability == Nullability::NotNull =>
        {
            return None;
        }
        _ => None,
    };
    let parameter = matches!(fraction, Expr::ParameterRefExpr(_));
    let message = match float {
        Some(value) if (0.0..=1.0).contains(&value) => return None,
        Some(value) => format!(
            "Invalid arguments for aggregate quantile: q {} is outside 0.0 to 1.0; write a fraction such as 0.9 for \
             the 90th percentile",
            pyvalue::float::repr(value)
        ),
        None if parameter => {
            "Invalid arguments for aggregate quantile: a parameter gives q only where it is declared `Float`".to_owned()
        }
        None => "Invalid arguments for aggregate quantile: q must be a Float literal from 0.0 to 1.0, written in \
                 the call, such as quantile(x, 0.9)"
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
    let argument_type = argument_type.filter(|t| is_supported_numeric_argument(t))?;
    match function_name {
        SUM_AGGREGATE_NAME if _is_builtin(argument_type, "Int") => {
            Some(INT_NULLABLE_VALUE_TYPE.clone())
        }
        SUM_AGGREGATE_NAME if _is_builtin(argument_type, "Decimal") => {
            let digits = argument_type
                .digits
                .0
                .map(|value| crate::semantic::decimal_types::sum(value).digits);
            Some(crate::semantic::expressions::_with_digits(
                DECIMAL_NULLABLE_VALUE_TYPE.clone(),
                crate::semantic::decimal_types::Digits(digits),
            ))
        }
        AVG_AGGREGATE_NAME if _is_builtin(argument_type, "Decimal") => {
            Some(DECIMAL_NULLABLE_VALUE_TYPE.clone())
        }
        SUM_AGGREGATE_NAME | AVG_AGGREGATE_NAME => Some(FLOAT_NULLABLE_VALUE_TYPE.clone()),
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
            .filter(|t| is_supported_stddev_argument(t))
            .map(|_| FLOAT_NULLABLE_VALUE_TYPE.clone());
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
    _diagnostic(
        ast,
        Expr::CallExpr(expression),
        "PIE-S2309",
        &format!("Aggregate function {name} expects {expected} arguments, got {count}{hint}"),
        None,
    )
}

/// py: `semantic/aggregates.py:1353`
pub fn deferred_composition_diagnostic(ast: &Ast, expression: Expr) -> Arc<Diagnostic> {
    let name = first_aggregate_name(ast, expression);
    _diagnostic(
        ast,
        expression,
        "PIE-S2310",
        &format!(
            "Aggregate composition requires scalar calls or arithmetic over direct aggregates, group keys and \
             literals; invalid composition around {name}()"
        ),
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
            "group by the other fields, or select only aggregates here and add the other columns, such as a \
             constant, in another query that reads this one with `from`",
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

fn with_suggestion(diagnostic: Arc<Diagnostic>, suggestion: String) -> Arc<Diagnostic> {
    let mut diagnostic = Arc::unwrap_or_clone(diagnostic);
    diagnostic.suggestion = Some(suggestion.into());
    Arc::new(diagnostic)
}

/// py: `semantic/aggregates.py:1410` — a direct aggregate field argument with an unsupported type.
pub fn wrong_argument_type_diagnostic(
    ast: &Ast,
    expression: Id<CallExpr>,
    actual_name: &str,
    hint: bool,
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
                _group_test_body_hint(ast, generator, Some(actual_name)),
            );
        }
        let binder = &node.binding_name;
        let suggestion = match node.body {
            Expr::NameExpr(body) if actual_name == "Bool" => Some(format!(
                "count with `sum(1 for {binder} in group if {binder}.{})`",
                ast.get(body).name
            )),
            _ => None,
        };
        return _diagnostic(
            ast,
            call,
            "PIE-S2314",
            &format!(
                "Aggregate function {name} of a generator adds an Int field of {binder}, got {actual_name}"
            ),
            suggestion.as_deref(),
        );
    }
    let expected = if name == COUNT_AGGREGATE_NAME {
        "concrete non-Any"
    } else if name == COUNT_DISTINCT_AGGREGATE_NAME
        || ORDERED_VALUE_AGGREGATE_NAMES.contains(&name.as_str())
    {
        "Bool, Int, Float, Decimal, Text, Date, Timestamp, or UUID"
    } else if [MIN_AGGREGATE_NAME, MAX_AGGREGATE_NAME].contains(&name.as_str()) {
        "Int, Float, Decimal, Date, or Timestamp"
    } else if FLOAT_STATISTIC_AGGREGATE_NAMES.contains(&name.as_str()) {
        "Int or Float"
    } else {
        "Int, Float, or Decimal"
    };
    // The field a direct argument reads, bare or qualified (`sales.paid`).
    let field = match ast.get(expression).arguments.first() {
        Some(Expr::NameExpr(id)) => Some(ast.get(*id).name.clone()),
        Some(Expr::DottedNameExpr(id)) => ast.get(*id).parts.last().cloned(),
        _ => None,
    };
    let mut suggestion = None;
    if let Some(field) = field.filter(|_| hint && actual_name == "Bool") {
        if name == SUM_AGGREGATE_NAME {
            suggestion = Some(format!("count with `sum(1 for o in group if o.{field})`"));
        } else if [MAX_AGGREGATE_NAME, MIN_AGGREGATE_NAME].contains(&name.as_str()) {
            let test = if name == MAX_AGGREGATE_NAME {
                "any"
            } else {
                "all"
            };
            suggestion = Some(format!(
                "for a test of the group write `{test}(o.{field} for o in group)`"
            ));
        }
    }
    _diagnostic(
        ast,
        call,
        "PIE-S2314",
        &format!("Aggregate function {name} expects {expected} field argument, got {actual_name}"),
        suggestion.as_deref(),
    )
}

/// What PIE-S2315 knows of the argument it refuses, which decides the way it names: a value
/// staged in another query keeps the argument's type, so that way needs one.
#[derive(Clone, Copy, Debug)]
pub enum RefusedArgument<'a> {
    /// The argument has this canonical type.
    Typed(&'a ValueType),
    /// The argument has no result type, such as a `/` that reads a Decimal; the types of its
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
/// names (PL.48 (1)), so that the way it names is the same for every spelling.
pub fn deferred_argument_expression_diagnostic(
    ast: &Ast,
    expression: Id<CallExpr>,
    hint: bool,
    argument: RefusedArgument<'_>,
    lets: Option<&IndexMap<String, Expr>>,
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
                "select `{field} = {field} if <test> else None` in one query, then `{name}({field})` in another that \
                 reads it with `from`"
            )),
        );
    }
    let arguments = &ast.get(expression).arguments;
    let conditional = arguments.len() == 1 && matches!(arguments[0], Expr::ConditionalExpr(_));
    let mut suggestion = (hint && conditional && name == COUNT_AGGREGATE_NAME)
        .then(|| "write `sum(1 for o in group if ...)`".to_owned());
    let message = if [SUM_AGGREGATE_NAME, AVG_AGGREGATE_NAME].contains(&name.as_str()) {
        // The rule of `_is_supported_sum_avg_numeric_expression_shape`, as written, and the
        // ways past it that the argument can take: fields alone (also in a def) only for
        // fields joined by `+`, `-` and `*`, a staged column only for a typed value. A
        // generator sums only an Int field, and a MySQL single file no field, so a conditional
        // is staged too, and the sum of its staged `x if test else None` skips the None rows;
        // a None alone has no way.
        let hops = lets.map_or(0, IndexMap::len);
        if let [value] = arguments.as_slice()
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
                        _ if _fields_joined(ast, *value, lets, hops) == (true, true) => format!(
                            "write it as fields joined by `+`, `-` and `*` alone, such as `{name}(p - p * d)` \
                             for `{name}(p * (1 - d))`, also in a def over the fields, or {staged}"
                        ),
                        _ => staged,
                    })
                }
                RefusedArgument::Untyped(types, type_expansions) => {
                    let cause = types.and_then(|types| {
                        _untyped_cause(ast, *value, types, type_expansions, lets, hops)
                    });
                    Some(format!(
                        "{}, and no {name} of it exists yet",
                        cause.as_deref().unwrap_or("the argument has no type")
                    ))
                }
            };
        }
        format!(
            "Aggregate function {name} takes a field, or fields joined by `+`, `-` and `*`, of an Int, Float or Decimal \
             type; a number literal may join them only in an Int or Float result"
        )
    } else {
        format!(
            "Aggregate function {name} requires a direct field argument; expression arguments are not supported yet"
        )
    };
    _diagnostic(ast, call, "PIE-S2315", &message, suggestion.as_deref())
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

/// Whether `expression` is fields joined by `+`, `-`, `*` and signs with number literals, each
/// `let` name read as its value (`_numeric_literal_argument_shape`): whether it is, and whether
/// it reads a field.
fn _fields_joined(
    ast: &Ast,
    expression: Expr,
    lets: Option<&IndexMap<String, Expr>>,
    hops: usize,
) -> (bool, bool) {
    let (expression, hops) = _let_read(ast, expression, lets, hops);
    match expression {
        Expr::NameExpr(_) | Expr::DottedNameExpr(_) => (true, true),
        Expr::LiteralExpr(id) => (
            matches!(
                ast.get(id).value,
                LiteralValue::Int(_) | LiteralValue::Float(_) | LiteralValue::Decimal(_)
            ),
            false,
        ),
        Expr::ParameterRefExpr(id) => (
            matches!(ast.get(id).type_name.as_str(), "Int" | "Float"),
            false,
        ),
        Expr::UnaryExpr(id) if matches!(ast.get(id).operator.as_str(), "+" | "-") => {
            _fields_joined(ast, ast.get(id).operand, lets, hops)
        }
        Expr::BinaryExpr(id) if matches!(ast.get(id).operator.as_str(), "+" | "-" | "*") => {
            let node = ast.get(id);
            let (left, right) = (
                _fields_joined(ast, node.left, lets, hops),
                _fields_joined(ast, node.right, lets, hops),
            );
            (left.0 && right.0, left.1 || right.1)
        }
        _ => (false, false),
    }
}

/// Why an argument without a type has none, as PIE-S2105 says it outside an aggregate: the
/// first part without a type whose operands have types that do not join, each `let` name
/// without a type read as its value.
fn _untyped_cause(
    ast: &Ast,
    expression: Expr,
    types: &IndexMap<Expr, Arc<ValueType>>,
    type_expansions: Option<&crate::semantic::expressions::TypeExpansions>,
    lets: Option<&IndexMap<String, Expr>>,
    hops: usize,
) -> Option<String> {
    let typed = |part: Expr| {
        types
            .get(&part)
            .filter(|value_type| value_type.kind == ValueTypeKind::Known)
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
        && hops > 0
        && let Some(value) = lets.and_then(|lets| lets.get(&ast.get(id).name))
    {
        return _untyped_cause(ast, *value, types, type_expansions, lets, hops - 1);
    }
    if let Some(cause) = child_expressions(ast, expression)
        .into_iter()
        .find_map(|child| _untyped_cause(ast, child, types, type_expansions, lets, hops))
    {
        return Some(cause);
    }
    match expression {
        Expr::BinaryExpr(id) => {
            let node = ast.get(id);
            let (left, right) = (typed(node.left)?, typed(node.right)?);
            let pair = [left.as_str(), right.as_str()];
            let temporal = pair
                .into_iter()
                .find(|name| matches!(*name, "Date" | "Timestamp"));
            Some(if node.operator == "/" && pair.contains(&"Decimal") {
                "a `/` that reads a Decimal has no result type".to_owned()
            } else if matches!(node.operator.as_str(), "+" | "-" | "*")
                && pair.contains(&"Decimal")
                && pair.contains(&"Float")
            {
                // The rule of `+`, `-` and `*`; `%`, `and` and `or` have rules of their own.
                format!(
                    "{}, here {left} and {right}",
                    crate::semantic::expressions::_DECIMAL_FLOAT
                )
            } else if let Some(temporal) =
                temporal.filter(|_| matches!(node.operator.as_str(), "+" | "-" | "*" | "/" | "%"))
            {
                format!("a {temporal} takes no arithmetic (no {temporal} interval exists)")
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
                return Some(format!("the test of a conditional is {test}, not Bool"));
            }
            let (left, right) = (typed(node.when_true)?, typed(node.when_false)?);
            (left != right)
                .then(|| format!("the branches of a conditional differ, here {left} and {right}"))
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
    }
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
