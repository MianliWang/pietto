#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]
//! Mirror of `pietto.sql.mysql_expressions` (`src/pietto/sql/mysql_expressions.py`, 1407 lines; Pietto 191f0eed).
#![allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::new_without_default
)] // Python signatures kept (RS-6)
#![allow(
    clippy::should_implement_trait,
    clippy::wrong_self_convention,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)] // Python names kept (RS-6)

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use pietto_ir::ir::model::{
    AggregateCallIR, AggregateWindowCallIR, BetweenIR, CallIR, ConditionalIR, ExpressionIR,
    LiteralIR, NullabilityIR, OrderDirectionIR, RelationIR, StaticValue, SymbolId, SymbolNamespace,
    TypeKindIR, UnaryIR, WindowCallIR, WindowFrameBoundIR, WindowFrameBoundKindIR,
    WindowFrameExclusionIR, WindowFrameIR, WindowFrameUnitIR, WindowFunctionRoleIR,
    WindowOrderItemIR, WindowSpecIR, aggregate_call_contract,
};
use pietto_semantic::semantic::model::DeclaredDigits;
use pietto_semantic::semantic::window_semantics::FrameSide;

use pietto_semantic::semantic::decimal_types::DecimalType;

use crate::sql::decimals;
use crate::sql::expressions::{
    _approved_round_scale, _builtin_type_name, _has_builtin_type, _is_always_null,
    _same_value_type, _signed_int_literal, int_value, null_number_operand_sql,
    one_character_text_literal, render_group_test, totals_float,
};
use crate::sql::failures::{
    MYSQL_DATE_RAISE, MYSQL_FLOAT_DIVISION_BY_ZERO, MYSQL_FLOAT_UNDERFLOW,
    MYSQL_INT_DIVISION_BY_ZERO, MYSQL_LPAD_RESULT_LIMIT, mysql_raise,
};
use crate::sql::joins::{ConditionOf, compared_existence};
use crate::sql::mysql_pairs::{Operand, PairTest, again, bounded, pair_test};
use crate::sql::mysql_relations::{Counted, WideInts, column_digits, digits_written};
use crate::sql::mysql_render::{
    MYSQL_ROW_AFTER, MYSQL_ROW_BEFORE, mysql_error, quote, quote_qualified_identifier,
    render_literal,
};
use crate::sql::mysql_times::{Spellings, needs_types, read_time, spellings};
use crate::sql::relations::{Relations, is_window, relation_expressions, source_order};
use crate::sql::render::{self, EXPRESSION_OVER_LIMIT, SqlError, SqlResultOf, dropped};
use crate::sql::window_strategy::{
    MYSQL_EXCLUDE_REFUSAL, MYSQL_GROUPS_OFFSET_REFUSAL, WindowTargetDialect,
    decide_inline_window_target, guarded_side, range_offset_refusal,
};

/// py: `sql/mysql_expressions.py:65`
pub const _COMPARISON_OPERATORS: &[(&str, &str)] = &[
    ("==", "="),
    ("!=", "<>"),
    ("<", "<"),
    ("<=", "<="),
    (">", ">"),
    (">=", ">="),
    ("like", "LIKE"),
    ("not like", "NOT LIKE"),
];

/// py: `sql/mysql_expressions.py:75`
pub const _BINARY_OPERATORS: &[(&str, &str)] = &[
    ("and", "AND"),
    ("or", "OR"),
    ("+", "+"),
    ("-", "-"),
    ("*", "*"),
    ("/", "/"),
    ("%", "%"),
];

/// py: `sql/mysql_expressions.py:84`
pub const _UNARY_OPERATORS: &[(&str, &str)] = &[("+", "+"), ("-", "-"), ("not", "NOT ")];

/// py: `sql/mysql_expressions.py:89`
pub const _FUNCTION_NAMES: &[(&str, &str)] = &[
    ("lower", "LOWER"),
    ("upper", "UPPER"),
    ("trim", "TRIM"),
    ("len", "CHAR_LENGTH"),
    ("replace", "REPLACE"),
    ("abs", "ABS"),
    ("sign", "SIGN"),
];

/// py: `sql/mysql_expressions.py:98`
pub const _FUNCTION_ARITIES: &[(&str, i64)] = &[
    ("lower", 1),
    ("upper", 1),
    ("trim", 1),
    ("len", 1),
    ("nullif", 2),
    ("substr", 3),
    ("replace", 3),
    ("matches", 2),
    ("contains", 2),
    ("starts_with", 2),
    ("ends_with", 2),
    ("abs", 1),
    ("sign", 1),
    ("date_of", 1),
    ("year", 1),
    ("month", 1),
    ("day", 1),
    ("hour", 1),
    ("minute", 1),
    ("lpad", 3),
    ("add_months", 2),
];

/// py: `sql/mysql_expressions.py:120`
pub const _NUMERIC_AGGREGATE_NAMES: &[(&str, &str)] = &[("sum", "SUM"), ("avg", "AVG")];

/// py: `sql/mysql_expressions.py:124`
pub const _SUPPORTED_NUMERIC_AGGREGATE_ARGUMENT_TYPES: &[&str] = &["Int", "Float", "Decimal"];

/// py: `sql/mysql_expressions.py:125`
pub const _EXTREMA_AGGREGATE_NAMES: &[(&str, &str)] = &[("min", "MIN"), ("max", "MAX")];

/// py: `sql/mysql_expressions.py:129`
pub const _SUPPORTED_EXTREMA_AGGREGATE_ARGUMENT_TYPES: &[&str] =
    &["Int", "Float", "Decimal", "Date", "Timestamp"];

/// py: `sql/mysql_expressions.py:132`
pub const _SUPPORTED_COUNT_DISTINCT_ARGUMENT_TYPES: &[&str] = &[
    "Bool",
    "Int",
    "Float",
    "Decimal",
    "Text",
    "Date",
    "Timestamp",
    "UUID",
];

/// py: `sql/mysql_expressions.py:135`
pub const _COUNT_DISTINCT_TRANSFORM_NAMES: &[&str] = &["lower", "trim"];

/// py: `sql/mysql_expressions.py:136`
pub const _COUNT_EXPRESSION_CALL_NAMES: &[&str] = &["lower", "trim", "len"];

/// py: `sql/mysql_expressions.py:137`
pub const _WINDOW_FUNCTION_NAMES: &[(&str, &str)] = &[
    ("row_number", "ROW_NUMBER"),
    ("rank", "RANK"),
    ("dense_rank", "DENSE_RANK"),
    ("percent_rank", "PERCENT_RANK"),
    ("cume_dist", "CUME_DIST"),
    ("ntile", "NTILE"),
    ("lag", "LAG"),
    ("lead", "LEAD"),
    ("first_value", "FIRST_VALUE"),
    ("last_value", "LAST_VALUE"),
    ("nth_value", "NTH_VALUE"),
];

/// py: `sql/mysql_expressions.py:150`
pub const _ZERO_ARGUMENT_WINDOW_FUNCTIONS: &[&str] = &[
    "row_number",
    "rank",
    "dense_rank",
    "percent_rank",
    "cume_dist",
];

/// py: `sql/mysql_expressions.py:153`
pub const _SIGNED_WINDOW_FUNCTIONS: &[&str] = &["row_number", "rank", "dense_rank", "ntile"];

/// py: `sql/mysql_expressions.py:154`
pub const _DATE_PARTS: &[&str] = &["year", "month", "day", "hour", "minute"];

/// py: `sql/mysql_expressions.py:155`
pub const _COMPOUND_CALLS: &[&str] = &["contains", "starts_with", "ends_with"];

/// py: `sql/mysql_expressions.py:303`
pub const _NUMBER_SQL_TYPES: &[(&str, &str)] = &[
    ("Int", "SIGNED"),
    ("Decimal", "DECIMAL"),
    ("Float", "DOUBLE"),
];

fn lookup<T: Copy>(table: &[(&str, T)], key: &str) -> Option<T> {
    table
        .iter()
        .find(|(name, _)| *name == key)
        .map(|(_, value)| *value)
}

fn int_literal(expression: &ExpressionIR) -> Option<i128> {
    match expression {
        ExpressionIR::LiteralIR(literal) => match literal.value {
            StaticValue::Int(value) => Some(value),
            _ => None,
        },
        _ => None,
    }
}

fn callable_symbol(callee: &str) -> SymbolId {
    SymbolId {
        namespace: SymbolNamespace::Callable,
        name: callee.to_owned(),
    }
}

fn is_builtin(expression: &ExpressionIR, name: &str) -> bool {
    _builtin_type_name(expression) == Some(name)
}

/// The outputs of a file's relations that MySQL may know as constants, as it merges the CTE
/// that writes one.
pub type Constants = HashMap<Arc<SymbolId>, HashSet<String>>;

/// What an expression that names a field or an output does not hold, for the file being emitted.
#[derive(Default)]
pub struct Facts {
    constants: Constants,
    /// What MySQL compares the Decimal and Float columns as, by the relation that owns them: a
    /// Decimal field has its declared digits, and a Float that an output computes from exact
    /// numbers is a DECIMAL.
    numbers: HashMap<(String, String), Operand>,
    /// The digits of the Int and Decimal columns, in a file that `computes_ints`.
    digits: HashMap<(String, String), Counted>,
    computes_ints: bool,
    /// How each relation writes its texts beside times, and whether those of the statement being
    /// written need their types.
    times: HashMap<Arc<SymbolId>, Spellings>,
    types_times: bool,
    has_outer_join: bool,
    /// The columns of the statement being written that have a value without Pietto's failures, by
    /// the relation that owns them, with the name of that one.
    unshown: Unshown,
    /// The relation being written, whose outputs its own clauses read by name alone.
    reader: String,
}

thread_local! {
    static FACTS: RefCell<Facts> = RefCell::default();
    /// Whether MySQL may answer a test that stands here from a key or a hash (`reads_keys`).
    static READS_KEYS: Cell<bool> = const { Cell::new(true) };
    /// Whether the condition being written can be one of a semijoin.
    static SEMIJOIN: Cell<bool> = const { Cell::new(false) };
}

/// `render` with `facts` at hand.
pub fn with_facts<T>(facts: &mut Facts, render: impl FnOnce() -> T) -> T {
    let mut swap = || FACTS.with_borrow_mut(|held| std::mem::swap(held, facts));
    swap();
    let rendered = render();
    swap();
    rendered
}

/// `render` in the condition of an existence test.
pub fn with_semijoin<T>(render: impl FnOnce() -> T) -> T {
    let before = SEMIJOIN.replace(true);
    let rendered = render();
    SEMIJOIN.set(before);
    rendered
}

/// `render` with the outputs of `relation` at hand by name alone.
pub fn with_reader<T>(relation: &str, render: impl FnOnce() -> T) -> T {
    let swap = |name| FACTS.with_borrow_mut(|facts| std::mem::replace(&mut facts.reader, name));
    let before = swap(relation.to_owned());
    let rendered = render();
    swap(before);
    rendered
}

/// Holds what MySQL compares the columns of `owner` as, each of them the value of an expression;
/// whether that is new.
pub fn hold_numbers<'a>(
    owner: &str,
    columns: impl IntoIterator<Item = (&'a str, &'a ExpressionIR)>,
) -> bool {
    let (mut numbers, mut digits) = (Vec::new(), Vec::new());
    for (name, value) in columns {
        let column = || (owner.to_owned(), name.to_owned());
        if matches!(_builtin_type_name(value), Some("Decimal" | "Float")) {
            numbers.push((column(), number(value)));
        }
        if computes_ints() && (is_builtin(value, "Int") || is_builtin(value, "Decimal")) {
            digits.push((column(), column_digits(value)));
        }
    }
    FACTS.with_borrow_mut(|facts| {
        let new = (numbers.into_iter()).fold(false, |new, (column, operand)| {
            facts.numbers.insert(column, operand) != Some(operand) || new
        });
        (digits.into_iter()).fold(new, |new, (column, digits)| {
            facts.digits.insert(column, digits) != Some(digits) || new
        })
    })
}

/// `declared` are the digits of the source fields, where the caller has them.
pub fn file_facts(relations: &Relations, declared: Option<&DeclaredDigits>) -> Facts {
    let mut facts = Facts {
        constants: constant_outputs(relations),
        numbers: (declared.into_iter().flatten())
            .map(|(field, held)| {
                let digits = Some((held.precision, held.scale));
                (field.clone(), Operand::Decimal(digits))
            })
            .collect(),
        digits: (declared.into_iter().flatten())
            .map(|(field, held)| {
                let digits = (held.precision, held.scale, WideInts::Columns);
                (field.clone(), Ok(digits))
            })
            .collect(),
        computes_ints: (relations.values())
            .flat_map(|relation| source_order(relation_expressions(relation)))
            .any(|item| is_builtin(&item, "Int") && computes_int(&item)),
        times: (relations.iter())
            .map(|(symbol, relation)| (symbol.clone(), spellings(relation)))
            .collect(),
        ..Facts::default()
    };
    with_facts(&mut facts, || {
        // A relation may read one that the file writes after it.
        while relations.values().fold(false, |new, relation| {
            let outputs = (relation.projections.iter())
                .filter_map(|output| Some((output.name.as_deref()?, &output.expression)));
            hold_numbers(&relation.name, outputs) || new
        }) {}
    });
    facts
}

/// Holds whether the statement that `relations` make gives its texts beside times their types.
pub fn hold_times(relations: &[&Arc<RelationIR>]) {
    FACTS.with_borrow_mut(|facts| {
        let found = (relations.iter()).filter_map(|relation| facts.times.get(&relation.symbol));
        facts.types_times = needs_types(&found.flatten().copied().collect());
    });
}

/// Whether the statement being written gives its texts beside times their types.
pub fn types_times() -> bool {
    FACTS.with_borrow(|facts| facts.types_times)
}

/// A text beside a `Date` or a `Timestamp` as the value that it spells, where the statement gives
/// it that type.
fn typed_time(operand: &ExpressionIR, beside: &ExpressionIR) -> Option<ExpressionIR> {
    let kind = _builtin_type_name(beside).filter(|kind| matches!(*kind, "Date" | "Timestamp"))?;
    let ExpressionIR::LiteralIR(literal) = operand else {
        return None;
    };
    let StaticValue::Str(text) = &literal.value else {
        return None;
    };
    let value = types_times().then(|| read_time(kind, text))??;
    Some(ExpressionIR::LiteralIR(Arc::new(LiteralIR {
        value,
        ..(**literal).clone()
    })))
}

fn constant_outputs(relations: &Relations) -> Constants {
    let mut found = Constants::new();
    let mut count = 0;
    loop {
        for (symbol, relation) in relations {
            for output in &relation.projections {
                if let Some(name) = &output.name
                    && may_be_constant(&output.expression, &found)
                {
                    found
                        .entry(symbol.clone())
                        .or_default()
                        .insert(name.clone());
                }
            }
        }
        // A relation may read one that the file writes after it.
        let now = found.values().map(HashSet::len).sum();
        if now == count {
            return found;
        }
        count = now;
    }
}

/// Whether MySQL may know the value when it resolves the statement: it reads no column, or only
/// in a null test, which MySQL folds for a NOT NULL column.
fn may_be_constant(expression: &ExpressionIR, constants: &Constants) -> bool {
    let output = |relation, name| {
        (constants.get(relation)).is_some_and(|names: &HashSet<String>| names.contains(name))
    };
    match expression {
        ExpressionIR::FieldRefIR(read) => (read.field.as_ref())
            .and_then(|field| Some(output(field.owner.as_ref()?, &field.name)))
            .unwrap_or(false),
        ExpressionIR::AnyFieldIR(read) => output(&read.relation, &read.name),
        ExpressionIR::IsNullIR(_) => true,
        ExpressionIR::AggregateCallIR(_)
        | ExpressionIR::WindowCallIR(_)
        | ExpressionIR::AggregateWindowCallIR(_)
        | ExpressionIR::ExistsIR(_) => false,
        _ => (expression.expression_fields().into_iter())
            .all(|part| may_be_constant(part, constants)),
    }
}

/// Whether `-` of the operand is written `0 - x`: MySQL types `-x` of a constant below zero as a
/// DECIMAL, which passes the end of a signed 64-bit Int without an error. Another operand keeps
/// `-`, since `0 - x` of an UNSIGNED column fails.
fn negates_constant(operand: &ExpressionIR) -> bool {
    is_builtin(operand, "Int")
        && int_value(operand).is_none_or(|value| value < 0)
        && FACTS.with_borrow(|facts| may_be_constant(operand, &facts.constants))
}

/// py: `sql/mysql_expressions.py:158`: one supported Semantic IR expression as MySQL SQL.
pub fn render_mysql_expression(expression: &ExpressionIR) -> SqlResultOf<String> {
    _render_mysql_expression(expression, false)
}

/// py: `sql/mysql_expressions.py:164`
pub fn _render_mysql_expression(expression: &ExpressionIR, nested: bool) -> SqlResultOf<String> {
    let before = READS_KEYS.get();
    READS_KEYS.set(reads_keys(expression, before));
    let sql = render::expression(over_limit, || match mysql_checked(expression) {
        // A window call is an output column alone, so `output_sql` guards it.
        Some(digits) if !is_window(expression) => {
            let sql = expression_sql(expression, false)?;
            Ok(if UNSHOWN.get() {
                // CAST warns of a value outside the type.
                decimal_cast(&format!("({sql}) * 0"), digits)
            } else {
                guarded_decimal(&sql, digits)
            })
        }
        _ => expression_sql(expression, nested),
    });
    READS_KEYS.set(before);
    sql
}

/// Whether MySQL may answer a test in `expression`, or `expression` itself, from a key or a hash,
/// where it may do so in the place of `expression`. It looks into AND, OR and NOT only: a test in a
/// CASE, in an argument or beside another operator is computed as it stands.
fn reads_keys(expression: &ExpressionIR, before: bool) -> bool {
    match expression {
        ExpressionIR::ExistsIR(_) => true,
        ExpressionIR::BinaryIR(binary) => before && matches!(&*binary.operator, "and" | "or"),
        ExpressionIR::UnaryIR(unary) => before && unary.operator == "not",
        ExpressionIR::CallIR(call) => before && call.callee == "same_value",
        // `tested` clears it for the operands.
        ExpressionIR::ComparisonIR(_)
        | ExpressionIR::MembershipIR(_)
        | ExpressionIR::BetweenIR(_) => before,
        _ => false,
    }
}

fn over_limit() -> SqlError {
    mysql_error(EXPRESSION_OVER_LIMIT)
}

/// A Decimal value that may not fit `digits`, in that type: MySQL's CAST gives the largest value of
/// the type instead, with a warning, and JSON_VALUE fails (1690). It reads the value once, so that
/// the SQL of nested operations does not multiply.
fn guarded_decimal(value: &str, DecimalType { precision, scale }: DecimalType) -> String {
    format!(
        "JSON_VALUE(CAST({value} AS JSON), '$' RETURNING DECIMAL({precision}, {scale}) ERROR ON ERROR)"
    )
}

/// The digits of values that MySQL adds up within the 65 that it stores, fewer than 10^8 of them,
/// as the running total of an AVG does, which no type tests.
const ADDED_DIGITS: i64 = 57;

/// `decimals::checked`, and the type of an operation whose digits pass what MySQL computes, past
/// which it drops decimal places, or `ADDED_DIGITS`.
fn mysql_checked(expression: &ExpressionIR) -> Option<DecimalType> {
    if matches!(expression, ExpressionIR::UnaryIR(unary) if unary.operator == TESTED) {
        return expression.value_type().digits.0;
    }
    decimals::checked(expression).or_else(|| {
        let digits = decimals::operation_type(expression).filter(|_| computes_ints())?;
        let count = |value: &ExpressionIR| {
            let (precision, scale, _) = digits_written(value).ok()?;
            Some(DecimalType { precision, scale })
        };
        let fits = count(expression).is_some_and(|digits| digits.precision <= ADDED_DIGITS)
            && match expression {
                ExpressionIR::BinaryIR(node) => {
                    decimals::mysql_words(&node.operator, &node.left, &node.right, count, |_| false)
                        .is_some_and(|words| words <= 9)
                }
                _ => true,
            };
        (!fits).then_some(digits)
    })
}

/// The type to which a CAST converts an output column of the type `digits` and clamps no value. A
/// Decimal type counts 19 digits for an Int, and MySQL computes a `sum` of Ints, and may compute a
/// product of source columns, as a DECIMAL that passes them. None where the value reads such a sum,
/// or needs more digits than MySQL stores: its conversion must be tested.
pub(crate) fn cast_type(expression: &ExpressionIR, digits: DecimalType) -> Option<DecimalType> {
    if !computes_ints() {
        return Some(digits);
    }
    let (precision, scale, ints) = digits_written(expression).ok()?;
    let whole = precision - scale;
    if whole <= digits.precision - digits.scale {
        return Some(digits);
    }
    let precision = whole + digits.scale;
    (ints == WideInts::Columns && precision <= 65).then_some(DecimalType {
        precision,
        ..digits
    })
}

/// Whether the conversion of an output column can fail.
fn output_raises(expression: &ExpressionIR) -> bool {
    mysql_checked(expression).is_none()
        && decimals::output_type(expression)
            .is_some_and(|digits| cast_type(expression, digits).is_none())
}

/// The relation with the operator `TESTED` on each output whose conversion can fail, so that
/// `mysql_guards` guards it. MySQL computes an aggregate and a window after every condition of the
/// relation, and `output_sql` tests them.
pub fn test_outputs(relation: &mut Arc<RelationIR>) {
    let raises = |value: &ExpressionIR| {
        output_raises(value)
            && !source_order(vec![value.clone()])
                .any(|item| matches!(item, ExpressionIR::AggregateCallIR(_)) || is_window(&item))
    };
    if !(relation.projections.iter()).any(|item| raises(&item.expression)) {
        return;
    }
    for item in &mut Arc::make_mut(relation).projections {
        if raises(&item.expression) {
            let tested = marked(TESTED, &item.expression);
            Arc::make_mut(item).expression = tested;
        }
    }
}

/// The relation without what `test_outputs` adds to it.
pub fn authored(relation: &RelationIR) -> RelationIR {
    let mut relation = relation.clone();
    for item in &mut relation.projections {
        if let ExpressionIR::UnaryIR(unary) = &item.expression
            && unary.operator == TESTED
        {
            let output = unary.operand.clone();
            Arc::make_mut(item).expression = output;
        }
    }
    relation
}

/// The SQL of an output column: a computed Decimal has its Pietto type, not MySQL's own of the
/// arithmetic, the CASE and the SUM.
pub(crate) fn output_sql(expression: &ExpressionIR, sql: String) -> String {
    match (decimals::output_type(expression), mysql_checked(expression)) {
        (None, _) => sql,
        (Some(digits), Some(_)) if is_window(expression) => guarded_decimal(&sql, digits),
        (Some(_), Some(_)) => sql,
        (Some(digits), None) => match cast_type(expression, digits) {
            Some(cast) => decimal_cast(&sql, cast),
            None => guarded_decimal(&sql, digits),
        },
    }
}

fn decimal_cast(value: &str, DecimalType { precision, scale }: DecimalType) -> String {
    format!("CAST({value} AS DECIMAL({precision}, {scale}))")
}

fn expression_sql(expression: &ExpressionIR, nested: bool) -> SqlResultOf<String> {
    let sql = match expression {
        ExpressionIR::AnyFieldIR(field) => {
            let name = read_name(expression, &field.name);
            return quote_qualified_identifier(&[field.binding.clone(), name]);
        }
        // It is not NULL for a missing row either.
        ExpressionIR::ExistsIR(_) if UNSHOWN.get() => return Ok("NULL".to_owned()),
        ExpressionIR::ExistsIR(exists) => {
            let parts = match &exists.connector {
                None => vec![exists.target.name.clone()],
                Some(connector) => {
                    let table = match connector.arguments.as_slice() {
                        [StaticValue::Str(table)]
                            if connector.name == "mysql.table" && !table.is_empty() =>
                        {
                            table
                        }
                        _ => return Err(mysql_error("Scalar ANY requires mysql.table(Text)")),
                    };
                    let parts: Vec<String> = table.split('.').map(str::to_owned).collect();
                    if parts.len() > 2 || parts.iter().any(String::is_empty) {
                        return Err(mysql_error(
                            "Scalar ANY table name must be <table> or <schema>.<table>",
                        ));
                    }
                    parts
                }
            };
            let predicate = compared_existence(&exists.predicate, false, ConditionOf::Any);
            let predicate = with_semijoin(|| _render_mysql_expression(&predicate, false))?;
            return Ok(format!(
                "EXISTS (SELECT 1 FROM {} AS {} WHERE {predicate})",
                quote_qualified_identifier(&parts)?,
                quote(&exists.binding, "relation identifier")?
            ));
        }
        ExpressionIR::LiteralIR(literal) => return render_literal(&literal.value),
        ExpressionIR::FieldRefIR(field) => {
            let name = read_name(expression, &field.name);
            if field.qualifier.is_empty() {
                return quote(&name, "column identifier");
            }
            let mut parts = field.qualifier.clone();
            parts.push(name);
            return quote_qualified_identifier(&parts);
        }
        ExpressionIR::AggregateCallIR(call) => {
            let sql = _render_aggregate_call(call, false)?;
            return Ok(if nested && totals_float(&call.function, &call.arguments) {
                format!("({sql})")
            } else {
                sql
            });
        }
        ExpressionIR::AggregateWindowCallIR(call) => {
            if nested {
                return Err(mysql_error(
                    "MySQL aggregate windows are direct projections",
                ));
            }
            return render_mysql_aggregate_window_call(call, None);
        }
        ExpressionIR::WindowCallIR(call) => {
            if nested {
                return Err(mysql_error(
                    "MySQL window calls are supported only as direct projections",
                ));
            }
            return render_mysql_window_call(call, None);
        }
        ExpressionIR::CallIR(call) => {
            let sql = _render_call(call)?;
            return Ok(
                if nested && _COMPOUND_CALLS.contains(&call.callee.as_str()) {
                    format!("({sql})")
                } else {
                    sql
                },
            );
        }
        ExpressionIR::ConditionalIR(guard) if is_guard(guard) => {
            let part = |part| _render_mysql_expression(part, false);
            let (value, bare) = (part(&guard.when_true)?, part(&guard.when_false)?);
            return Ok(format!("IF({}, {value}, {bare})", part(&guard.condition)?));
        }
        ExpressionIR::ConditionalIR(conditional) => {
            let condition = _render_mysql_expression(&conditional.condition, true)?;
            // The values that the test has computed where each branch is read, as those of
            // `max(a, b)`. MySQL may know that `b` is not NULL without computing it, and reads the
            // second value of a comparison only where the first is not NULL.
            let (met, unmet): (Vec<&ExpressionIR>, Vec<&ExpressionIR>) =
                match &conditional.condition {
                    ExpressionIR::ComparisonIR(test) => {
                        (vec![&test.left, &test.right], vec![&test.left])
                    }
                    ExpressionIR::IsNullIR(test) if test.negated => (vec![], vec![&test.value]),
                    _ => (vec![], vec![]),
                };
            let when_true = branch_sql(&conditional.when_true, &met)?;
            let when_false = branch_sql(&conditional.when_false, &unmet)?;
            format!(
                "CASE WHEN {condition} THEN {} ELSE {} END",
                _number_operand(expression, &conditional.when_true, when_true),
                _number_operand(expression, &conditional.when_false, when_false)
            )
        }
        ExpressionIR::MembershipIR(membership) => {
            if membership.options.is_empty() {
                _render_mysql_expression(&membership.value, true)?;
                return Ok(if membership.negated { "TRUE" } else { "FALSE" }.to_owned());
            }
            let operator = if membership.negated { "NOT IN" } else { "IN" };
            let operands: Vec<_> = std::iter::once(&membership.value)
                .chain(&membership.options)
                .collect();
            // MySQL reads IN of one option as `=`. A longer list has one type but for a Decimal
            // beside an Int, and MySQL compares each option exactly.
            let test = match (membership.options.len(), membership.negated) {
                (1, false) => "==",
                (1, true) => "!=",
                _ => "in",
            };
            tested(test, &operands, |sql| {
                format!("{} {operator} ({})", sql[0], sql[1..].join(", "))
            })?
        }
        ExpressionIR::CastIR(cast) => {
            let from_int = is_builtin(&cast.value, "Int");
            let target = &cast.target;
            let to = |name: &str| {
                target.canonical_kind == TypeKindIR::Builtin && target.canonical_name == name
            };
            if from_int && to("Float") {
                format!(
                    "CAST({} AS DOUBLE)",
                    _render_mysql_expression(&cast.value, true)?
                )
            } else if from_int && to("Text") {
                format!(
                    "CAST({} AS CHAR)",
                    _render_mysql_expression(&cast.value, true)?
                )
            } else {
                return Err(mysql_error(
                    "MySQL supports only explicit Int to Float or Text casts",
                ));
            }
        }
        ExpressionIR::ComparisonIR(comparison) => {
            let operator =
                _supported_operator(_COMPARISON_OPERATORS, &comparison.operator, "comparison")?;
            let mut sql = tested(
                &comparison.operator,
                &[&comparison.left, &comparison.right],
                |sql| format!("{} {operator} {}", sql[0], sql[1]),
            )?;
            if matches!(comparison.operator.as_str(), "like" | "not like") {
                sql.push_str(" ESCAPE '!'");
            }
            sql
        }
        ExpressionIR::IsNullIR(test) => {
            let operator = if test.negated {
                "IS NOT NULL"
            } else {
                "IS NULL"
            };
            format!(
                "{} {operator}",
                _render_mysql_expression(&test.value, true)?
            )
        }
        ExpressionIR::BetweenIR(between) => {
            let (value, lower, upper) = (&between.value, &between.lower, &between.upper);
            if is_split(between) {
                let one = |test: &str, bound: &ExpressionIR| {
                    tested(test, &[value, bound], |sql| {
                        format!("{} {test} {}", sql[0], sql[1])
                    })
                };
                format!("{} AND {}", one(">=", lower)?, one("<=", upper)?)
            } else {
                tested("between", &[value, lower, upper], |sql| {
                    format!("{} BETWEEN {} AND {}", sql[0], sql[1], sql[2])
                })?
            }
        }
        ExpressionIR::UnaryIR(unary) if unary.operator == TESTED => {
            return _render_mysql_expression(&unary.operand, false);
        }
        ExpressionIR::UnaryIR(unary) if unary.operator == NOT_SHOWN => {
            let outer = UNSHOWN.replace(true);
            let sql = repeated(|| _render_mysql_expression(&unary.operand, nested));
            UNSHOWN.set(outer);
            return sql;
        }
        ExpressionIR::UnaryIR(unary) => {
            let mut operator = _supported_operator(_UNARY_OPERATORS, &unary.operator, "unary")?;
            if operator == "-" && negates_constant(&unary.operand) {
                operator = "CAST(0 AS SIGNED) - ";
            }
            let mut operand = _render_mysql_expression(&unary.operand, true)?;
            // A negative literal gets parentheses: `--` may start a comment.
            if operand.starts_with(['-', '+']) {
                operand = format!("({operand})");
            }
            if UNSHOWN.get() && operator != "NOT " && is_builtin(expression, "Int") {
                format!("{operand} * 0")
            } else {
                format!("{operator}{operand}")
            }
        }
        ExpressionIR::BinaryIR(binary) => {
            if binary.operator == "%" && is_builtin(expression, "Float") {
                return Err(mysql_error("MySQL Float remainder is not qualified"));
            }
            let mut operator = _supported_operator(_BINARY_OPERATORS, &binary.operator, "binary")?;
            if _is_integer_division(expression) {
                // MySQL `/` of integers is DECIMAL; DIV truncates toward zero as
                // PostgreSQL's integer `/` does.
                operator = "DIV";
            }
            // `bare` operands stand where the guard has computed them.
            let operand = |operand: &ExpressionIR| -> SqlResultOf<String> {
                let sql = _render_mysql_expression(operand, true)?;
                Ok(_number_operand(expression, operand, sql))
            };
            let bare = |part: &ExpressionIR| repeated(|| operand(part));
            let (left, right) = (operand(&binary.left)?, operand(&binary.right)?);
            if UNSHOWN.get() && is_builtin(expression, "Int") | is_builtin(expression, "Float") {
                let sql = format!("{left} * 0 + {right} * 0");
                return Ok(if nested { format!("({sql})") } else { sql });
            }
            let guarded = divides_guarded(expression);
            let divided = |divisor: &str| {
                if guarded && operator == "DIV" {
                    // A BIGINT `DIV 1` fails the smallest Int.
                    format!("{left} DIV CAST({divisor} AS DECIMAL(65, 0))")
                } else {
                    format!("{left} {operator} {divisor}")
                }
            };
            if REPEATING.get() {
                divided(&right)
            } else if guarded {
                // MySQL does not read the divisor of a NULL dividend as a DECIMAL: the test holds
                // the guards of the divisor.
                let failure = format!("{right} = 0 AND {} IS NOT NULL", bare(&binary.left)?);
                checked(
                    &[(failure, MYSQL_INT_DIVISION_BY_ZERO)],
                    &divided(&bare(&binary.right)?),
                )
            } else if operator == "/" && is_builtin(expression, "Float") {
                let (x, y) = (bare(&binary.left)?, bare(&binary.right)?);
                let copies = left.len() + right.len() + 3 * x.len() + 2 * y.len();
                render::fits(copies, over_limit)?;
                guarded_quotient([&left, &right], [&x, &y])
            } else if multiplies_guarded(expression) {
                let (x, y) = (bare(&binary.left)?, bare(&binary.right)?);
                let copies = left.len() + right.len() + 2 * (x.len() + y.len());
                render::fits(copies, over_limit)?;
                let failure = format!("({}) = 0 AND {x} <> 0 AND {y} <> 0", divided(&right));
                checked(&[(failure, MYSQL_FLOAT_UNDERFLOW)], &format!("{x} * {y}"))
            } else {
                divided(&right)
            }
        }
        ExpressionIR::ExpressionIRBase(_) => {
            return Err(mysql_error(format!(
                "Unsupported MySQL expression IR node: {}",
                expression.class_name()
            )));
        }
    };
    Ok(if nested { format!("({sql})") } else { sql })
}

/// Whether the SQL of a range is a test for each bound: MySQL compares the three values of a
/// BETWEEN as one type, and here each pair has its own.
pub fn is_split(range: &BetweenIR) -> bool {
    let (value, lower, upper) = (&range.value, &range.lower, &range.upper);
    let double = |operand| compared(operand) == Some(Operand::Double);
    !double(value) && double(lower) != double(upper)
        || typed_time(value, lower) != typed_time(value, upper)
}

/// The test `test` of the first two `operands`, which `write` places in it, in the form that their
/// two MySQL types need.
pub(crate) fn tested(
    test: &str,
    operands: &[&ExpressionIR],
    write: impl Fn(&[String]) -> String,
) -> SqlResultOf<String> {
    let reads_keys = READS_KEYS.replace(false);
    let operands: Vec<_> = (operands.iter().enumerate())
        .map(|(at, operand)| {
            let mut others = if at == 0 {
                &operands[1..]
            } else {
                &operands[..1]
            }
            .iter();
            (others.find_map(|beside| typed_time(operand, beside)))
                .map_or(Cow::Borrowed(*operand), Cow::Owned)
        })
        .collect();
    let operands: Vec<&ExpressionIR> = operands.iter().map(AsRef::as_ref).collect();
    let sql = (operands.iter())
        .map(|operand| _render_mysql_expression(operand, true))
        .collect::<SqlResultOf<Vec<_>>>();
    READS_KEYS.set(reads_keys);
    let mut sql = sql?;
    let test = match test {
        // MySQL reads two equal bounds as `=`.
        "between" if sql[1] == sql[2] => "==",
        test => test,
    };
    for (at, operand) in operands.iter().enumerate() {
        if sql[at].contains('e')
            && let Some(digits) = number_literal(operand).and_then(exact_digits)
            && (operands.iter()).any(|other| {
                use Operand::{Any, Decimal, Int};
                !is_literal(other) && matches!(compared(other), Some(Any | Int | Decimal(_)))
            })
        {
            sql[at] = if digits.starts_with('-') {
                format!("({digits})")
            } else {
                digits
            };
        }
    }
    let cast = |target: &str, needed: &dyn Fn(&ExpressionIR) -> bool| {
        let operands: Vec<_> = (operands.iter().zip(&sql))
            .map(|(operand, sql)| {
                if !is_literal(operand) && needed(operand) {
                    format!("CAST({sql} AS {target})")
                } else {
                    sql.clone()
                }
            })
            .collect();
        write(&operands)
    };
    let form = (operands[1..].iter())
        .map(|beside| pair(test, operands[0], beside))
        .find(|form| *form != PairTest::Plain);
    // MySQL stores the rows of a semijoin by what an equality compares, computed in place too, and
    // finds no DECIMAL by a DOUBLE that equals it past 2^53. `NOT (a <> b)` is an equality to it.
    let is_row =
        |operand: &&ExpressionIR| !is_literal(operand) && !is_computed_once(operand, &|_| false);
    let is_double = |operand: &&ExpressionIR| compared(operand) == Some(Operand::Double);
    let mixed = || operands.iter().any(is_double) && !operands.iter().all(is_double);
    let form = form.or_else(|| {
        let stored = reads_keys && SEMIJOIN.get() && matches!(test, "==" | "!=");
        (stored && operands.iter().all(is_row) && mixed()).then_some(PairTest::Double)
    });
    // The copies of the operands that the forms below write.
    let copies = match form {
        Some(PairTest::Bounds) if reads_keys => 3 - usize::from(test == "!="),
        Some(PairTest::Again | PairTest::Stamps) if reads_keys => 2 - usize::from(test == "!="),
        _ => 1,
    };
    render::fits(
        copies * sql.iter().map(String::len).sum::<usize>(),
        over_limit,
    )?;
    Ok(match form {
        // MySQL also puts a constant that a Float equals into a test that reads no key.
        Some(form) if !reads_keys && form != PairTest::Double => write(&sql),
        None | Some(PairTest::Plain) => write(&sql),
        Some(PairTest::Bounds) => bounded(test, &write(&sql), &sql[0], &sql[1]),
        Some(PairTest::Again) => again(test, &write(&sql), holds_outer_join()),
        Some(PairTest::Stamps) => {
            let day = |operand: &ExpressionIR| is_builtin(operand, "Date");
            let days = operands.iter().any(|operand| day(operand));
            let second = cast("DATETIME(6)", &|operand| day(operand) || !days);
            if test == "!=" {
                second
            } else {
                format!("{} AND {second}", write(&sql))
            }
        }
        Some(PairTest::Double) => cast("DOUBLE", &|operand| {
            compared(operand) != Some(Operand::Double)
        }),
    })
}

/// How the test `test` of two expressions is written.
fn pair(test: &str, left: &ExpressionIR, right: &ExpressionIR) -> PairTest {
    let (operand, beside) = if is_literal(left) {
        (right, left)
    } else {
        (left, right)
    };
    let one_column = column(operand).is_some() && column(operand) == column(beside);
    // Two Floats are one DOUBLE test, but where MySQL may read a key of a DECIMAL output.
    let keyed = |side| column(side).is_some() && compared(side) != Some(Operand::Double);
    let floats = [operand, beside]
        .iter()
        .all(|side| is_builtin(side, "Float"));
    let unkeyed = floats && (test == "in" || !keyed(operand) && !keyed(beside));
    if one_column || is_literal(operand) || holds(operand, beside) {
        return PairTest::Plain;
    }
    match (compared(operand), compared(beside)) {
        (Some(operand), Some(beside)) => match pair_test(test, operand, beside) {
            PairTest::Double if unkeyed => PairTest::Plain,
            form => form,
        },
        _ => PairTest::Plain,
    }
}

/// Whether the type of `operand` has the value of a literal, or MySQL compares both exactly.
pub(super) fn holds(operand: &ExpressionIR, literal: &ExpressionIR) -> bool {
    let any = is_builtin(operand, "Any");
    if let Some(value) = number_literal(literal) {
        return exact_digits(value).is_some()
            && (value.fract() == 0.0 || !any && !is_builtin(operand, "Int"));
    }
    match literal_value(literal) {
        // A number or a time in a text, such as `1.5` or `2024-01-31 10:00:00`: more than the
        // digits of an Int or a Date.
        Some(StaticValue::Str(text)) if any => {
            let digits = |c: char| c.is_ascii_digit() || c == '-';
            !text.starts_with(|c| digits(c) || matches!(c, ' ' | '+' | '.'))
                || text.chars().all(digits)
        }
        // A Date and a Timestamp of any digits have it.
        Some(StaticValue::Str(text)) => !text.contains('.'),
        Some(StaticValue::DateTime(at)) => {
            at.microsecond == 0
                && (is_builtin(operand, "Timestamp")
                    || (at.hour, at.minute, at.second) == (0, 0, 0))
        }
        value => value.is_some(),
    }
}

/// What MySQL compares an expression as, where it may go wrong.
fn compared(expression: &ExpressionIR) -> Option<Operand> {
    if let Some(value) = number_literal(expression) {
        // One beside an exact number, in digits or as a DOUBLE.
        return Some(exact_digits(value).map_or(Operand::Double, |_| Operand::Decimal(None)));
    }
    if literal_value(expression).is_some() {
        return Some(Operand::Timestamp);
    }
    Some(match _builtin_type_name(expression)? {
        "Any" => Operand::Any,
        "Int" => Operand::Int,
        "Decimal" | "Float" => number(expression),
        "Date" => Operand::Date,
        "Timestamp" => Operand::Timestamp,
        _ => return None,
    })
}

/// What MySQL computes a Decimal or a Float as.
fn number(expression: &ExpressionIR) -> Operand {
    if _is_mysql_double(expression, false, &mut HashMap::new()) {
        return Operand::Double;
    }
    // A column with the digits of a `cast_type` has more than its type.
    let holds = |(precision, scale)| {
        !computes_ints()
            || digits_written(expression).is_ok_and(|(most, at, _)| most - at <= precision - scale)
    };
    match decimals::exact(expression) {
        Some(Operand::Decimal(Some(digits))) if holds(digits) => Operand::Decimal(Some(digits)),
        _ => held_number(expression).unwrap_or(Operand::Decimal(None)),
    }
}

/// Whether MySQL has to read this argument of a `nullif` as a DOUBLE: PostgreSQL compares a
/// `numeric` with a DOUBLE as two of the latter, and gives the first one as that. A constant stays
/// as it is written: MySQL keeps no key of it.
fn compares_as_double(arguments: &[ExpressionIR], argument: &ExpressionIR) -> bool {
    let [first, second] = arguments else {
        return false;
    };
    let is_first = node_id(argument) == node_id(first);
    !is_literal(argument)
        && !is_computed_once(argument, &|_| false)
        && compared(argument) != Some(Operand::Double)
        && is_mysql_double(if is_first { second } else { first })
        && (is_first || pair("==", first, second) == PairTest::Double)
}

/// What MySQL compares a Decimal or Float column as, where its type alone does not say it.
fn held_number(expression: &ExpressionIR) -> Option<Operand> {
    held(expression, |facts| &facts.numbers)
}

/// The digits of a column, where `hold_numbers` holds them.
pub(crate) fn held_digits(expression: &ExpressionIR) -> Option<Counted> {
    held(expression, |facts| &facts.digits)
}

fn held<T: Copy>(
    expression: &ExpressionIR,
    of: impl Fn(&Facts) -> &HashMap<(String, String), T>,
) -> Option<T> {
    let (owner, name) = column(expression)?;
    FACTS.with_borrow(|facts| {
        let owner = owner.map_or(&facts.reader, |owner| &owner.name);
        of(facts).get(&(owner.clone(), name.to_owned())).copied()
    })
}

fn computes_ints() -> bool {
    FACTS.with_borrow(|facts| facts.computes_ints)
}

/// Whether MySQL may compute an Int as a DECIMAL that passes 64 bits (`WideInts`).
fn computes_int(expression: &ExpressionIR) -> bool {
    decimals::summand(expression).is_some()
        || matches!(expression, ExpressionIR::BinaryIR(node)
            if matches!(node.operator.as_str(), "+" | "-" | "*"))
}

/// The name of a column and the relation that owns it, None for the one being written.
fn column(expression: &ExpressionIR) -> Option<(Option<&SymbolId>, &str)> {
    match expression {
        ExpressionIR::FieldRefIR(read) => Some(match &read.field {
            Some(field) => (Some(field.owner.as_deref()?), &field.name),
            None => (None, &read.name),
        }),
        ExpressionIR::AnyFieldIR(read) => Some((Some(&read.relation), &read.name)),
        _ => None,
    }
}

pub fn is_literal(expression: &ExpressionIR) -> bool {
    literal_value(expression).is_some() || number_literal(expression).is_some()
}

/// The value of a literal, of an Int without its sign.
fn literal_value(expression: &ExpressionIR) -> Option<&StaticValue> {
    match expression {
        ExpressionIR::LiteralIR(literal) => Some(&literal.value),
        ExpressionIR::UnaryIR(unary) if is_builtin(&unary.operand, "Int") => {
            literal_value(&unary.operand)
        }
        _ => None,
    }
}

/// The value of a number written with a dot or an exponent, with its sign.
fn number_literal(expression: &ExpressionIR) -> Option<f64> {
    match expression {
        ExpressionIR::LiteralIR(literal) => match &literal.value {
            StaticValue::Float(value) => Some(*value),
            StaticValue::Decimal(value) => Some(value.to_f64()),
            _ => None,
        },
        ExpressionIR::UnaryIR(unary) if unary.operator == "-" => {
            number_literal(&unary.operand).map(|value| -value)
        }
        _ => None,
    }
}

/// The digits of a number that a DECIMAL holds, without the exponent that makes a DOUBLE of it.
fn exact_digits(value: f64) -> Option<String> {
    let text = value.to_string();
    let (whole, fraction) = text.split_once('.').unwrap_or((&text, ""));
    (whole.len() + fraction.len() <= 65 && fraction.len() <= 30).then_some(text)
}

/// Whether an Int `/` or `%` needs a guard: MySQL gives NULL for a zero divisor. A literal divisor
/// shows that it is not 0, nor, for `/`, 1.
fn divides_guarded(expression: &ExpressionIR) -> bool {
    let ExpressionIR::BinaryIR(binary) = expression else {
        return false;
    };
    let least = match binary.operator.as_str() {
        "/" => 2,
        "%" => 1,
        _ => return false,
    };
    is_builtin(expression, "Int")
        && !_signed_int_literal(&binary.right).is_some_and(|value| value < 0 || value >= least)
}

/// The operator of a value for a row that no reader shows (`unshown`).
pub const NOT_SHOWN: &str = "not_shown";

/// Columns by the relation that owns them, each with the name of the one that takes its place.
pub type Unshown = HashMap<(Arc<SymbolId>, String), String>;

/// The operator of an output that its type may not hold (`test_outputs`).
pub const TESTED: &str = "tested";

thread_local! {
    /// Whether SQL repeats an operand, whose own operations then stand without their guards.
    static REPEATING: Cell<bool> = const { Cell::new(false) };
    /// Whether an expression under `NOT_SHOWN` is being written.
    static UNSHOWN: Cell<bool> = const { Cell::new(false) };
}

/// Holds `Facts::unshown` for the statement being written.
pub fn hold_unshown(columns: Unshown) {
    FACTS.with_borrow_mut(|facts| facts.unshown = columns);
}

/// The name by which the value being written reads a column. The expression keeps the column's own,
/// by which everything else finds its type and its digits.
fn read_name(expression: &ExpressionIR, name: &str) -> String {
    let owner = match expression {
        ExpressionIR::FieldRefIR(read) => read.field.as_ref().and_then(|field| field.owner.clone()),
        ExpressionIR::AnyFieldIR(read) => Some(read.relation.clone()),
        _ => None,
    };
    let owner = owner.filter(|_| UNSHOWN.get());
    let found = owner.and_then(|owner| {
        FACTS.with_borrow(|facts| facts.unshown.get(&(owner, name.to_owned())).cloned())
    });
    found.unwrap_or_else(|| name.to_owned())
}

/// `render` for the later copies of an operand that the SQL computes with its guards first.
fn repeated<T>(render: impl FnOnce() -> T) -> T {
    let outer = REPEATING.replace(true);
    let sql = render();
    REPEATING.set(outer);
    sql
}

/// A branch of a conditional, without guards where it is one of the values that the test has
/// `computed`: the same SQL over the same row.
fn branch_sql(branch: &ExpressionIR, computed: &[&ExpressionIR]) -> SqlResultOf<String> {
    let kind = std::mem::discriminant(branch);
    let bare = |value: &ExpressionIR| repeated(|| _render_mysql_expression(value, true));
    for value in computed {
        if !REPEATING.get()
            && std::mem::discriminant(*value) == kind
            && dropped(|| Ok(bare(value)? == bare(branch)?))?
        {
            return bare(branch);
        }
    }
    _render_mysql_expression(branch, true)
}

/// Whether a Float `*` needs a guard: MySQL's DOUBLE product of values that are not zero may round
/// to 0, where PostgreSQL's fails. A factor that is written as a number of 1 or more cannot do so,
/// and a DECIMAL product keeps the digits MySQL computes.
fn multiplies_guarded(expression: &ExpressionIR) -> bool {
    let ExpressionIR::BinaryIR(binary) = expression else {
        return false;
    };
    let scales = |factor: &ExpressionIR| {
        matches!(factor, ExpressionIR::LiteralIR(_))
            && _render_mysql_expression(factor, true)
                .is_ok_and(|sql| sql.parse::<f64>().is_ok_and(|value| value >= 1.0))
    };
    binary.operator == "*"
        && is_builtin(expression, "Float")
        && is_mysql_double(expression)
        && !scales(&binary.left)
        && !scales(&binary.right)
}

/// Whether MySQL can fail to compute the expression from its operands: by a failure of Pietto's
/// (`raises_itself`), or by a number outside its type.
pub fn fails_itself(expression: &ExpressionIR) -> bool {
    let number = |name| is_builtin(expression, name);
    raises_itself(expression)
        || match expression {
            ExpressionIR::BinaryIR(binary) => match binary.operator.as_str() {
                // The least Int has no quotient by -1.
                "/" if number("Int") => _signed_int_literal(&binary.right) == Some(-1),
                "+" | "-" | "*" => number("Int") || number("Float"),
                _ => false,
            },
            ExpressionIR::UnaryIR(unary) => unary.operator == "-" && number("Int"),
            ExpressionIR::CallIR(call) => call.callee == "abs" && number("Int"),
            _ => false,
        }
}

/// Whether the SQL of the expression holds a failure of Pietto's, where MySQL alone gives another
/// value. One of `lower` and `upper` fails only past max_allowed_packet.
pub fn raises_itself(expression: &ExpressionIR) -> bool {
    let is = |name| is_builtin(expression, name);
    mysql_checked(expression).is_some()
        || match expression {
            ExpressionIR::BinaryIR(binary) => match binary.operator.as_str() {
                "/" | "%" if is("Int") => {
                    _signed_int_literal(&binary.right).is_none_or(|divisor| divisor == 0)
                }
                "/" => is("Float"),
                _ => multiplies_guarded(expression),
            },
            ExpressionIR::CallIR(call) => match call.callee.as_str() {
                "lpad" => may_pass_packet(&call.arguments),
                "add_months" => true,
                _ => false,
            },
            _ => false,
        }
}

/// Whether an `lpad` may be longer than the 256 characters that each max_allowed_packet holds.
fn may_pass_packet(arguments: &[ExpressionIR]) -> bool {
    let width = arguments.get(1).and_then(_signed_int_literal);
    width.is_none_or(|width| width > 256)
}

/// Whether a conditional is a guard of `mysql_guards` in a statement with an outer JOIN.
pub fn is_guard(node: &ConditionalIR) -> bool {
    matches!(&node.when_false, ExpressionIR::UnaryIR(other) if other.operator == NOT_SHOWN)
}

/// Holds whether the statement being written has an outer JOIN.
pub fn hold_outer_join(has_outer_join: bool) {
    FACTS.with_borrow_mut(|facts| facts.has_outer_join = has_outer_join);
}

/// Whether the statement being written has one.
pub fn holds_outer_join() -> bool {
    FACTS.with_borrow(|facts| facts.has_outer_join)
}

/// `value` where none of the `failures` is true, each with its number. MySQL joins a LEFT JOIN as an
/// inner one where a condition is NULL without its row, and a CASE hides that from it: in a
/// statement with an outer JOIN the failures stand in a factor of 1. It comes first, as MySQL
/// computes no factor after a NULL that is a DECIMAL.
fn checked(failures: &[(String, u8)], value: &str) -> String {
    if holds_outer_join() {
        let factor = failures
            .iter()
            .rfold("1".to_owned(), |other, (test, number)| {
                format!("IF({test}, {}, {other})", mysql_raise(*number))
            });
        return format!("{factor} * ({value})");
    }
    let failures = failures
        .iter()
        .map(|(test, number)| format!("WHEN {test} THEN {} ", mysql_raise(*number)));
    format!("CASE {}ELSE {value} END", failures.collect::<String>())
}

/// A Float `/` that fails where PostgreSQL's does: MySQL's own gives NULL for a zero divisor and
/// 0 for a DOUBLE quotient of a non-zero value that rounds to zero. `* 1e0` tests the quotient in
/// DOUBLE: a column's type may be DECIMAL, whose quotient keeps the digits that MySQL computes.
/// That test comes first and alone holds the operands' own guards; `x` and `y` are the operands
/// without them, so a chain of operations does not multiply its SQL.
fn guarded_quotient([left, right]: [&str; 2], [x, y]: [&str; 2]) -> String {
    let underflow = format!("({left} * 1e0 / {right}) = 0 AND {x} <> 0");
    let by_zero = format!("{x} IS NOT NULL AND {y} = 0");
    checked(
        &[
            (underflow, MYSQL_FLOAT_UNDERFLOW),
            (by_zero, MYSQL_FLOAT_DIVISION_BY_ZERO),
        ],
        &format!("{x} / {y}"),
    )
}

/// What stands for a value where the tests of its guard remove the row: of the same type and NULL
/// where the value is NULL for a missing row, by which MySQL joins a LEFT JOIN as an inner one. It
/// neither fails nor warns, since the MySQL route refuses a warning: what could computes with zeros.
pub fn unshown(value: &ExpressionIR) -> ExpressionIR {
    marked(NOT_SHOWN, value)
}

fn marked(operator: &str, operand: &ExpressionIR) -> ExpressionIR {
    ExpressionIR::UnaryIR(Arc::new(UnaryIR {
        span: operand.span().clone(),
        value_type: operand.value_type().clone(),
        operator: operator.to_owned(),
        operand: operand.clone(),
    }))
}

/// py: `sql/mysql_expressions.py:306`: `rendered` with an always-null number typed as Pietto
/// types it (D-12).
pub fn _number_operand(parent: &ExpressionIR, operand: &ExpressionIR, rendered: String) -> String {
    null_number_operand_sql(parent, operand, rendered, _NUMBER_SQL_TYPES)
}

/// py: `sql/mysql_expressions.py:314`: whether `/` divides an Int by an Int into an Int.
pub fn _is_integer_division(expression: &ExpressionIR) -> bool {
    let ExpressionIR::BinaryIR(binary) = expression else {
        return false;
    };
    binary.operator == "/"
        && [expression, &binary.left, &binary.right]
            .iter()
            .all(|part| is_builtin(part, "Int"))
}

/// py: `sql/mysql_expressions.py:324`: one independently validated private-MySQL window call
/// (the exact-type checks are the Rust types').
pub fn render_mysql_window_call(
    expression: &Arc<WindowCallIR>,
    over_sql: Option<&str>,
) -> SqlResultOf<String> {
    let identity = &expression.identity;
    if !identity.namespace.is_empty() {
        return Err(mysql_error(
            "MySQL window identity requires an empty namespace",
        ));
    }
    let name = identity.name.as_str();
    let Some(function) = lookup(_WINDOW_FUNCTION_NAMES, name) else {
        return Err(mysql_error("MySQL window identity is unsupported"));
    };
    if identity.role != WindowFunctionRoleIR::WindowFunction {
        return Err(mysql_error(
            "MySQL window identity requires the window role",
        ));
    }
    let arguments = &expression.arguments;
    let valid_arity = if _ZERO_ARGUMENT_WINDOW_FUNCTIONS.contains(&name) {
        arguments.is_empty()
    } else if matches!(name, "ntile" | "first_value" | "last_value") {
        arguments.len() == 1
    } else if name == "nth_value" {
        arguments.len() == 2
    } else {
        (1..=3).contains(&arguments.len())
    };
    if !valid_arity {
        return Err(mysql_error(format!(
            "MySQL window function {name} has invalid arity"
        )));
    }
    if arguments
        .iter()
        .any(|argument| matches!(argument, ExpressionIR::WindowCallIR(_)))
    {
        return Err(mysql_error(
            "MySQL window arguments contain an invalid expression",
        ));
    }
    let spec = &expression.spec;
    if spec.order_by.is_empty() {
        return Err(mysql_error(
            "MySQL window specification requires local ORDER BY",
        ));
    }
    if spec
        .partition_by
        .iter()
        .any(|partition| matches!(partition, ExpressionIR::WindowCallIR(_)))
    {
        return Err(mysql_error(
            "MySQL window partition contains an invalid expression",
        ));
    }
    _validate_mysql_window_order_items(&spec.order_by)?;
    let decision = decide_inline_window_target(expression, WindowTargetDialect::Mysql)?;
    if !decision.supported() {
        return Err(mysql_error(decision.failure_reason().unwrap_or_default()));
    }
    let null_treatment = expression.null_treatment;
    let nth_direction = expression.nth_direction;
    if matches!(
        name,
        "lag" | "lead" | "first_value" | "last_value" | "nth_value"
    ) {
        if null_treatment.is_none() {
            return Err(mysql_error("MySQL value window requires NULL treatment"));
        }
    } else if null_treatment.is_some() {
        return Err(mysql_error("MySQL function forbids NULL treatment"));
    }
    if name == "nth_value" {
        if nth_direction.is_none() {
            return Err(mysql_error("MySQL nth_value requires a direction"));
        }
    } else if nth_direction.is_some() {
        return Err(mysql_error("MySQL non-nth function forbids FROM direction"));
    }
    let argument_sql = arguments
        .iter()
        .map(|argument| _render_mysql_expression(argument, true))
        .collect::<SqlResultOf<Vec<_>>>()?
        .join(", ");
    let over_sql = match over_sql {
        Some(over_sql) => over_sql.to_owned(),
        None => format!(
            "({})",
            render_mysql_window_components(
                &spec.partition_by,
                &spec.order_by,
                spec.frame.as_ref()
            )?
            .join(" ")
        ),
    };
    if over_sql.is_empty() {
        return Err(mysql_error("MySQL window OVER SQL must be nonempty"));
    }
    let mut modifiers = Vec::new();
    if name == "nth_value" && expression.nth_direction_is_explicit {
        modifiers.push("FROM FIRST");
    }
    if null_treatment.is_some() && expression.null_treatment_is_explicit {
        modifiers.push("RESPECT NULLS");
    }
    let suffix = if modifiers.is_empty() {
        String::new()
    } else {
        format!(" {}", modifiers.join(" "))
    };
    let sql = format!("{function}({argument_sql}){suffix} OVER {over_sql}");
    if _SIGNED_WINDOW_FUNCTIONS.contains(&name) {
        // MySQL returns a rank or bucket as BIGINT UNSIGNED, which a binary operation over it
        // keeps (error 1690 below zero) and a set beside a signed operand makes DECIMAL;
        // project SQL casts it the same way.
        return Ok(format!("CAST({sql} AS SIGNED)"));
    }
    Ok(frame_guarded(name, spec, &over_sql, sql))
}

/// `value`, the calls of `function` over the window `over`, where a row lies on the side that a
/// frame without the current row looks at, and what an empty frame gives elsewhere.
fn frame_guarded(function: &str, spec: &WindowSpecIR, over: &str, value: String) -> String {
    let [call, test] = match guarded_side(function, spec) {
        None => return value,
        Some(FrameSide::Before) => MYSQL_ROW_BEFORE,
        Some(FrameSide::After) => MYSQL_ROW_AFTER,
    };
    let empty = if function == "count" { " ELSE 0" } else { "" };
    format!("CASE WHEN {call} OVER {over}{test} THEN {value}{empty} END")
}

/// py: `sql/mysql_expressions.py:429`: the five admitted aggregate windows.
pub fn render_mysql_aggregate_window_call(
    expression: &Arc<AggregateWindowCallIR>,
    over_sql: Option<&str>,
) -> SqlResultOf<String> {
    let aggregate = Arc::new(AggregateCallIR {
        span: expression.span.clone(),
        value_type: expression.value_type.clone(),
        function: expression.function.clone(),
        arguments: expression.arguments.clone(),
        order_by: Vec::new(),
    });
    let mut aggregate_sql = _render_aggregate_call(&aggregate, true)?;
    let spec = &expression.spec;
    if matches!(expression.function.as_str(), "min" | "max")
        && !spec.order_by.is_empty()
        && (spec.frame.as_ref()).is_some_and(|frame| frame.unit == WindowFrameUnitIR::Rows)
    {
        // MySQL takes the MIN or MAX of a window's first ORDER BY key from the edge of a ROWS
        // frame alone and gives NULL where a NULL or no row stands there. It knows the key
        // through a merged CTE, under any name. COALESCE of the one argument keeps its type and
        // stops that.
        aggregate_sql = format!(
            "{}(COALESCE({}))",
            expression.function.to_ascii_uppercase(),
            _render_mysql_expression(&expression.arguments[0], true)?
        );
    }
    let over_sql = match over_sql {
        Some(over_sql) => over_sql.to_owned(),
        None => format!(
            "({})",
            render_mysql_window_components(
                &spec.partition_by,
                &spec.order_by,
                spec.frame.as_ref()
            )?
            .join(" ")
        ),
    };
    if over_sql.is_empty() {
        return Err(mysql_error(
            "MySQL aggregate window OVER SQL must be nonempty",
        ));
    }
    let sql = if totals_float(&expression.function, &expression.arguments) {
        float_total(
            &expression.function,
            &_render_mysql_expression(&expression.arguments[0], true)?,
            &format!(" OVER {over_sql}"),
        )
    } else {
        format!("{aggregate_sql} OVER {over_sql}")
    };
    Ok(frame_guarded(&expression.function, spec, &over_sql, sql))
}

/// py: `sql/mysql_expressions.py:459`
pub fn render_mysql_window_components(
    partition_by: &[ExpressionIR],
    order_by: &[Arc<WindowOrderItemIR>],
    frame: Option<&Arc<WindowFrameIR>>,
) -> SqlResultOf<Vec<String>> {
    _validate_mysql_window_order_items(order_by)?;
    // A computed Text key (a `let` key) may take the connection collation, not a column's;
    // no differential has witnessed one yet.
    if partition_by
        .iter()
        .chain(order_by.iter().map(|item| &item.expression))
        .any(|key| !matches!(key, ExpressionIR::FieldRefIR(_)) && is_builtin(key, "Text"))
    {
        return Err(mysql_error(
            "MySQL does not support a computed Text window key",
        ));
    }
    let mut clauses = Vec::new();
    if !partition_by.is_empty() {
        let partitions = partition_by
            .iter()
            .map(|key| Ok(canonical_key(key, _render_mysql_expression(key, true)?)));
        clauses.push(format!(
            "PARTITION BY {}",
            partitions.collect::<SqlResultOf<Vec<_>>>()?.join(", ")
        ));
    }
    if !order_by.is_empty() {
        let items = order_by
            .iter()
            .map(|item| _render_mysql_window_order_item(item));
        clauses.push(format!(
            "ORDER BY {}",
            items.collect::<SqlResultOf<Vec<_>>>()?.join(", ")
        ));
    }
    if let Some(frame) = frame {
        clauses.push(_render_mysql_window_frame(frame)?);
    }
    Ok(clauses)
}

/// py: `sql/mysql_expressions.py:497`
pub fn _render_mysql_window_frame(frame: &WindowFrameIR) -> SqlResultOf<String> {
    let offset_bounds: Vec<&Arc<WindowFrameBoundIR>> = [&frame.start, &frame.end]
        .into_iter()
        .filter(|bound| {
            matches!(
                bound.kind,
                WindowFrameBoundKindIR::OffsetPreceding | WindowFrameBoundKindIR::OffsetFollowing
            )
        })
        .collect();
    if frame.unit == WindowFrameUnitIR::Groups && !offset_bounds.is_empty() {
        return Err(mysql_error(MYSQL_GROUPS_OFFSET_REFUSAL));
    }
    if frame.unit == WindowFrameUnitIR::Range && !offset_bounds.is_empty() {
        return Err(mysql_error(range_offset_refusal("MySQL")));
    }
    if offset_bounds.iter().any(|bound| {
        bound
            .offset
            .as_ref()
            .and_then(int_literal)
            .is_none_or(|value| value < 0)
    }) {
        return Err(mysql_error(
            "MySQL frame offsets require nonnegative Int literals",
        ));
    }
    // MySQL frames never exclude a row, which is EXCLUDE NO OTHERS, and MySQL refuses an
    // EXCLUDE clause, so the clause is left out.
    if frame.exclusion != WindowFrameExclusionIR::NoOthers {
        return Err(mysql_error(MYSQL_EXCLUDE_REFUSAL));
    }
    let start = _render_mysql_window_frame_bound(&frame.start)?;
    let end = _render_mysql_window_frame_bound(&frame.end)?;
    // Without an offset a GROUPS bound is the current row's peer group or a partition end, as
    // the same RANGE bound is; MySQL refuses GROUPS.
    let unit = if frame.unit == WindowFrameUnitIR::Groups {
        "RANGE"
    } else {
        frame.unit.value()
    };
    if frame.frame_is_explicit && !frame.end_is_explicit {
        return Ok(format!("{unit} {start}"));
    }
    Ok(format!("{unit} BETWEEN {start} AND {end}"))
}

/// py: `sql/mysql_expressions.py:536`
pub fn _render_mysql_window_frame_bound(bound: &WindowFrameBoundIR) -> SqlResultOf<String> {
    let suffix = match bound.kind {
        WindowFrameBoundKindIR::OffsetPreceding => "PRECEDING",
        WindowFrameBoundKindIR::OffsetFollowing => "FOLLOWING",
        kind => return Ok(kind.value().to_owned()),
    };
    let offset = bound
        .offset
        .as_ref()
        .ok_or_else(|| mysql_error("MySQL window offset bound requires an offset"))?;
    Ok(format!(
        "{} {suffix}",
        _render_mysql_expression(offset, true)?
    ))
}

/// py: `sql/mysql_expressions.py:548` (the exact-type checks are the Rust types').
pub fn _validate_mysql_window_order_items(order_by: &[Arc<WindowOrderItemIR>]) -> SqlResultOf<()> {
    for item in order_by {
        if matches!(item.expression, ExpressionIR::WindowCallIR(_)) {
            return Err(mysql_error(
                "MySQL window order contains an invalid expression",
            ));
        }
        if !item.direction_is_explicit && item.direction != OrderDirectionIR::Asc {
            return Err(mysql_error(
                "MySQL omitted window order direction must resolve to ASC",
            ));
        }
    }
    Ok(())
}

/// py: `sql/mysql_expressions.py:575`
pub fn _render_mysql_window_order_item(item: &WindowOrderItemIR) -> SqlResultOf<String> {
    Ok(format!(
        "{} {}",
        _render_mysql_expression(&item.expression, true)?,
        item.direction.value()
    ))
}

/// The value whose COALESCE alone `mysql_ctes` writes, for an index that MySQL may read wrong.
fn uncoalesced(argument: &ExpressionIR) -> &ExpressionIR {
    match argument {
        ExpressionIR::CallIR(call) if call.callee == "coalesce" && call.arguments.len() == 1 => {
            &call.arguments[0]
        }
        _ => argument,
    }
}

fn uncoalesced_arguments(call: &AggregateCallIR) -> Vec<ExpressionIR> {
    call.arguments.iter().map(uncoalesced).cloned().collect()
}

fn contract(expression: &AggregateCallIR) -> bool {
    aggregate_call_contract(
        &expression.function,
        &uncoalesced_arguments(expression),
        &expression.value_type,
        &[],
        false,
    )
}

/// py: `sql/mysql_expressions.py:582`
pub fn _render_aggregate_call(
    expression: &Arc<AggregateCallIR>,
    allow_grouped_aggregate: bool,
) -> SqlResultOf<String> {
    let function = expression.function.as_str();
    match function {
        "string_agg" => return Err(mysql_error("MySQL aggregate string_agg is not supported")),
        // MySQL SUM of an integer is DECIMAL, not a checked bigint; a later MySQL catch-up
        // owns it.
        "filtered_sum" => {
            return Err(mysql_error(
                "MySQL conditional sum of an Int argument is not supported",
            ));
        }
        "filtered_count" => {
            // COUNT is a BIGINT on MySQL too; a NULL test takes no branch, so it matches no
            // row (Phase73 differential on both targets).
            if !contract(expression) {
                return Err(mysql_error(
                    "MySQL conditional count violates its IR contract",
                ));
            }
            return Ok(format!(
                "COUNT(CASE WHEN {} THEN 1 END)",
                _render_mysql_expression(&expression.arguments[0], false)?
            ));
        }
        "group_any" | "group_all" => {
            // The PostgreSQL form, which a two-engine differential matched: an integer 0/1,
            // the computed-Bool wire type; a NULL test takes no `WHEN` branch.
            if !contract(expression) {
                return Err(mysql_error(
                    "MySQL test of a group violates its IR contract",
                ));
            }
            return Ok(render_group_test(
                function,
                &_render_mysql_expression(&expression.arguments[0], false)?,
            ));
        }
        // A computed GROUP BY key (`mysql_relations::read_group_keys`).
        "group_key" => {
            let key = &expression.arguments[0];
            let sql = _render_mysql_expression(key, false)?;
            // MySQL's MIN reads a Text such as CONCAT(name, CAST(n AS CHAR)) as latin1;
            // ANY_VALUE, which returns its argument, keeps the characters.
            return Ok(if is_builtin(key, "Text") {
                format!("MIN(ANY_VALUE({sql}))")
            } else {
                format!("MIN({sql})")
            });
        }
        // A Float GROUP BY key as an output shows it (`mysql_relations::read_group_keys`): the
        // statement groups by another value (`canonical_key`).
        "any_value" => {
            return Ok(format!(
                "ANY_VALUE({})",
                _render_mysql_expression(&expression.arguments[0], false)?
            ));
        }
        // A window in a derived table is the planned MySQL route.
        "first" | "last" => {
            return Err(mysql_error(
                "MySQL has no ordered first or last yet; emit with --dialect postgres",
            ));
        }
        // MySQL 8.4 has no PERCENTILE_CONT or other interpolated percentile.
        "median" | "quantile" => {
            return Err(mysql_error(format!(
                "MySQL aggregate {function} is not supported: MySQL has no interpolated percentile; emit this relation for PostgreSQL"
            )));
        }
        _ => {}
    }
    let sql = if function == "count_distinct_tuple" {
        _render_count_distinct_tuple_aggregate(expression)?
    } else if function == "count" {
        _render_count_aggregate(expression, allow_grouped_aggregate)?
    } else if function == "count_distinct" {
        _render_count_distinct_aggregate(expression)?
    } else if lookup(_SPREAD_AGGREGATES, function).is_some() {
        _render_spread_aggregate(expression)?
    } else if let Some(function_name) = lookup(_EXTREMA_AGGREGATE_NAMES, function) {
        _render_extrema_aggregate(expression, function_name, allow_grouped_aggregate)?
    } else {
        let Some(function_name) = lookup(_NUMERIC_AGGREGATE_NAMES, function) else {
            return Err(mysql_error(format!(
                "Unsupported MySQL aggregate call: {function}"
            )));
        };
        _render_numeric_aggregate(expression, function_name, allow_grouped_aggregate)?
    };
    if !aggregate_call_contract(
        function,
        &uncoalesced_arguments(expression),
        &expression.value_type,
        &expression.order_by,
        allow_grouped_aggregate,
    ) {
        return Err(mysql_error("MySQL aggregate call violates its IR contract"));
    }
    Ok(sql)
}

/// py: `sql/mysql_expressions.py:670`
pub fn _render_count_aggregate(
    expression: &AggregateCallIR,
    allow_grouped_aggregate: bool,
) -> SqlResultOf<String> {
    if !_has_builtin_type(&expression.value_type, "Int", NullabilityIR::NonNull) {
        return Err(mysql_error(
            "MySQL aggregate count expects Int non-null result",
        ));
    }
    if expression.arguments.is_empty() {
        return Ok("COUNT(*)".to_owned());
    }
    if expression.arguments.len() != 1 {
        return Err(mysql_error(
            "MySQL aggregate count expects 0 or 1 argument(s)",
        ));
    }
    let argument = &expression.arguments[0];
    if let ExpressionIR::FieldRefIR(field) = argument
        && field.field.is_some()
        && !(field.value_type.canonical_kind == TypeKindIR::Builtin
            && field.value_type.canonical_name != "Any")
    {
        return Err(mysql_error(
            "MySQL aggregate count supports only concrete non-Any field arguments",
        ));
    }
    if !_is_count_argument_expression(argument, allow_grouped_aggregate) {
        return Err(mysql_error(
            "MySQL aggregate count expects a direct field argument or approved field-bearing expression argument",
        ));
    }
    Ok(format!(
        "COUNT({})",
        _render_mysql_expression(argument, true)?
    ))
}

/// py: `sql/mysql_expressions.py:703`
pub fn _render_count_distinct_aggregate(expression: &AggregateCallIR) -> SqlResultOf<String> {
    if !_has_builtin_type(&expression.value_type, "Int", NullabilityIR::NonNull) {
        return Err(mysql_error(
            "MySQL aggregate count_distinct expects Int non-null result",
        ));
    }
    if expression.arguments.len() != 1 {
        return Err(mysql_error(
            "MySQL aggregate count_distinct expects 1 argument(s)",
        ));
    }
    let argument = &expression.arguments[0];
    if let ExpressionIR::FieldRefIR(field) = uncoalesced(argument) {
        if field.field.is_none() {
            return Err(mysql_error(
                "MySQL aggregate count_distinct expects a resolved field argument",
            ));
        }
        if field.value_type.canonical_kind != TypeKindIR::Builtin
            || !_SUPPORTED_COUNT_DISTINCT_ARGUMENT_TYPES
                .contains(&field.value_type.canonical_name.as_str())
        {
            return Err(mysql_error(
                "MySQL aggregate count_distinct supports only Bool, Int, Float, Decimal, Text, Date, Timestamp, or UUID field arguments",
            ));
        }
    } else if !_is_count_distinct_text_transform_argument(argument) {
        return Err(mysql_error(
            "MySQL aggregate count_distinct expects a direct field or lower/trim Text transform argument",
        ));
    }
    Ok(format!(
        "COUNT(DISTINCT {})",
        _render_mysql_expression(argument, true)?
    ))
}

/// py: `sql/mysql_expressions.py:735`: native COUNT(DISTINCT a, b), which a two-engine
/// differential matched to PostgreSQL's record count.
pub fn _render_count_distinct_tuple_aggregate(expression: &AggregateCallIR) -> SqlResultOf<String> {
    if !contract(expression) {
        return Err(mysql_error(
            "MySQL aggregate count_distinct_tuple violates its IR contract",
        ));
    }
    let arguments = expression
        .arguments
        .iter()
        .map(|argument| {
            let sql = _render_mysql_expression(argument, true)?;
            Ok(canonical_key(argument, sql))
        })
        .collect::<SqlResultOf<Vec<_>>>()?;
    Ok(format!("COUNT(DISTINCT {})", arguments.join(", ")))
}

/// py: `sql/mysql_expressions.py:755`
pub fn _render_numeric_aggregate(
    expression: &AggregateCallIR,
    function_name: &str,
    allow_grouped_aggregate: bool,
) -> SqlResultOf<String> {
    let function = &expression.function;
    if expression.arguments.len() != 1 {
        return Err(mysql_error(format!(
            "MySQL aggregate {function} expects 1 argument(s)"
        )));
    }
    let argument = &expression.arguments[0];
    let Some(argument_type) = _numeric_aggregate_argument_type(argument, allow_grouped_aggregate)
    else {
        return Err(mysql_error(format!(
            "MySQL aggregate {function} expects a field-only Int, Float, or Decimal expression argument"
        )));
    };
    let expected_result_type = if argument_type == "Decimal" {
        "Decimal"
    } else if function == "sum" && argument_type == "Int" {
        "Int"
    } else {
        "Float"
    };
    if !_has_builtin_type(
        &expression.value_type,
        expected_result_type,
        NullabilityIR::Nullable,
    ) {
        return Err(mysql_error(format!(
            "MySQL aggregate {function} result type does not match approved logical shape"
        )));
    }
    let mut argument_sql = _render_mysql_expression(argument, true)?;
    if function == "avg" && argument_type == "Int" {
        // MySQL AVG of an integer is an exact decimal; Pietto says Float.
        argument_sql = format!("CAST({argument_sql} AS DOUBLE)");
    }
    if argument_type == "Float" {
        return Ok(float_total(function, &argument_sql, ""));
    }
    Ok(format!("{function_name}({argument_sql})"))
}

/// A Float total that fails instead of being wrong. MySQL 8.4.12 raises no error when a DOUBLE
/// SUM overflows: it gives the client 0.0, and a temporary table or a window keeps the largest
/// DOUBLE. The sum of the halves is in range when the sum is; doubled, it is that sum, or error
/// 1690 past the largest DOUBLE, whatever stored it. A sum below 1e300, which no DOUBLE
/// overflow gives, is read as it is: halves lose the last bit of a subnormal value, and a file's
/// column may hold DECIMAL or BIGINT values, whose own sum is exact within 65 digits (a grouped
/// or window DECIMAL sum past them is cut to 65 nines in silence). `+ 0e0` drops the sign that a
/// temporary table keeps of a sum of negative zeros. A window's sums read one named window,
/// as MySQL computes each OVER clause that repeats a window's text apart.
fn float_total(function: &str, argument: &str, over: &str) -> String {
    let sum = format!("SUM({argument}){over}");
    let total = format!(
        "CASE WHEN ABS({sum}) < 1e300 THEN {sum} + 0e0 ELSE SUM({argument} * 0.5e0){over} * 2e0 END"
    );
    if function == "sum" {
        return total;
    }
    format!("{total} / COUNT({argument}){over}")
}

/// py: `sql/mysql_expressions.py:797`
pub fn _numeric_aggregate_argument_type(
    expression: &ExpressionIR,
    allow_grouped_aggregate: bool,
) -> Option<String> {
    let (expression_type, has_field, has_literal) =
        _numeric_aggregate_argument_shape(expression, allow_grouped_aggregate);
    let expression_type = expression_type?;
    if has_literal && (!has_field || !matches!(expression_type.as_str(), "Int" | "Float")) {
        return None;
    }
    Some(expression_type)
}

/// py: `sql/mysql_expressions.py:812`: (builtin type, has resolved field, has Int/Float literal).
pub fn _numeric_aggregate_argument_shape(
    expression: &ExpressionIR,
    allow_grouped_aggregate: bool,
) -> (Option<String>, bool, bool) {
    const NONE: (Option<String>, bool, bool) = (None, false, false);
    let Some(expression_type) = _builtin_type_name(expression)
        .filter(|name| _SUPPORTED_NUMERIC_AGGREGATE_ARGUMENT_TYPES.contains(name))
    else {
        return NONE;
    };
    let typed = Some(expression_type.to_owned());
    match expression {
        ExpressionIR::FieldRefIR(field) => {
            if field.field.is_none() {
                return NONE;
            }
            (typed, true, false)
        }
        ExpressionIR::AggregateCallIR(_) if allow_grouped_aggregate => (typed, true, false),
        ExpressionIR::LiteralIR(literal) => match literal.value {
            StaticValue::Int(_) if expression_type == "Int" => (typed, false, true),
            StaticValue::Float(_) | StaticValue::Decimal(_) if expression_type == "Float" => {
                (typed, false, true)
            }
            _ => NONE,
        },
        ExpressionIR::UnaryIR(unary) => {
            if lookup(_UNARY_OPERATORS, &unary.operator).is_none() {
                return NONE;
            }
            let (operand_type, has_field, has_literal) =
                _numeric_aggregate_argument_shape(&unary.operand, allow_grouped_aggregate);
            if operand_type.as_deref() != Some(expression_type) {
                return NONE;
            }
            (typed, has_field, has_literal)
        }
        ExpressionIR::BinaryIR(binary) => {
            if !matches!(binary.operator.as_str(), "+" | "-" | "*") {
                return NONE;
            }
            let (left_type, left_has_field, left_has_literal) =
                _numeric_aggregate_argument_shape(&binary.left, allow_grouped_aggregate);
            let (right_type, right_has_field, right_has_literal) =
                _numeric_aggregate_argument_shape(&binary.right, allow_grouped_aggregate);
            let (Some(left_type), Some(right_type)) = (left_type, right_type) else {
                return NONE;
            };
            let combined = (
                typed,
                left_has_field || right_has_field,
                left_has_literal || right_has_literal,
            );
            let operands = [left_type.as_str(), right_type.as_str()];
            match expression_type {
                "Decimal" => {
                    if operands
                        .iter()
                        .any(|item| !matches!(*item, "Decimal" | "Int"))
                        || !operands.contains(&"Decimal")
                    {
                        return NONE;
                    }
                    combined
                }
                "Int" if operands == ["Int", "Int"] => combined,
                "Float" if operands.iter().all(|item| matches!(*item, "Int" | "Float")) => combined,
                _ => NONE,
            }
        }
        _ => NONE,
    }
}

/// py: `sql/mysql_expressions.py:892`
pub fn _is_count_distinct_text_transform_argument(expression: &ExpressionIR) -> bool {
    let ExpressionIR::CallIR(call) = expression else {
        return false;
    };
    if !is_builtin(expression, "Text")
        || !_COUNT_DISTINCT_TRANSFORM_NAMES.contains(&call.callee.as_str())
        || call.callee_symbol.as_deref() != Some(&callable_symbol(&call.callee))
        || call.arguments.len() != 1
    {
        return false;
    }
    let argument = &call.arguments[0];
    if let ExpressionIR::FieldRefIR(field) = argument {
        return field.field.is_some() && is_builtin(argument, "Text");
    }
    _is_count_distinct_text_transform_argument(argument)
}

/// py: `sql/mysql_expressions.py:910`
pub fn _is_count_argument_expression(
    expression: &ExpressionIR,
    allow_grouped_aggregate: bool,
) -> bool {
    let (is_valid, has_field) =
        _count_argument_expression_shape(expression, allow_grouped_aggregate);
    is_valid && has_field
}

/// py: `sql/mysql_expressions.py:921`: (valid shape, has resolved field leaf).
pub fn _count_argument_expression_shape(
    expression: &ExpressionIR,
    allow_grouped_aggregate: bool,
) -> (bool, bool) {
    if matches!(_builtin_type_name(expression), None | Some("Any")) {
        return (false, false);
    }
    match expression {
        ExpressionIR::FieldRefIR(field) => (field.field.is_some(), field.field.is_some()),
        ExpressionIR::AggregateCallIR(_) if allow_grouped_aggregate => (true, true),
        ExpressionIR::LiteralIR(_) => (true, false),
        ExpressionIR::UnaryIR(unary) => {
            if lookup(_UNARY_OPERATORS, &unary.operator).is_none() {
                return (false, false);
            }
            _count_argument_expression_shape(&unary.operand, allow_grouped_aggregate)
        }
        ExpressionIR::BinaryIR(binary) => {
            if !matches!(
                binary.operator.as_str(),
                "+" | "-" | "*" | "%" | "and" | "or"
            ) {
                return (false, false);
            }
            let (left_valid, left_has_field) =
                _count_argument_expression_shape(&binary.left, allow_grouped_aggregate);
            let (right_valid, right_has_field) =
                _count_argument_expression_shape(&binary.right, allow_grouped_aggregate);
            (left_valid && right_valid, left_has_field || right_has_field)
        }
        ExpressionIR::CallIR(call) => {
            if !_COUNT_EXPRESSION_CALL_NAMES.contains(&call.callee.as_str())
                || call.callee_symbol.as_deref() != Some(&callable_symbol(&call.callee))
                || call.arguments.len() != 1
            {
                return (false, false);
            }
            _count_argument_expression_shape(&call.arguments[0], allow_grouped_aggregate)
        }
        _ => (false, false),
    }
}

/// py: `sql/mysql_expressions.py:973`
pub fn _render_extrema_aggregate(
    expression: &AggregateCallIR,
    function_name: &str,
    allow_grouped_aggregate: bool,
) -> SqlResultOf<String> {
    let function = &expression.function;
    if expression.arguments.len() != 1 {
        return Err(mysql_error(format!(
            "MySQL aggregate {function} expects 1 argument(s)"
        )));
    }
    let argument = &expression.arguments[0];
    // An ordinary call also reads the value of a whole `let:` name written in (PL.48 (3)),
    // which its IR contract checks; a window reads a field.
    if allow_grouped_aggregate
        && !(matches!(argument, ExpressionIR::FieldRefIR(field) if field.field.is_some())
            || matches!(argument, ExpressionIR::AggregateCallIR(_)))
    {
        return Err(mysql_error(format!(
            "MySQL aggregate {function} expects a direct field argument"
        )));
    }
    let argument_type = argument.value_type();
    if argument_type.canonical_kind != TypeKindIR::Builtin
        || !_SUPPORTED_EXTREMA_AGGREGATE_ARGUMENT_TYPES
            .contains(&argument_type.canonical_name.as_str())
    {
        return Err(mysql_error(format!(
            "MySQL aggregate {function} supports only Int, Float, Decimal, Date, or Timestamp field arguments"
        )));
    }
    if !_has_builtin_type(
        &expression.value_type,
        &argument_type.canonical_name,
        NullabilityIR::Nullable,
    ) {
        return Err(mysql_error(format!(
            "MySQL aggregate {function} result type does not match approved logical shape"
        )));
    }
    Ok(format!(
        "{function_name}({})",
        _render_mysql_expression(argument, true)?
    ))
}

/// py: `sql/mysql_expressions.py:1015`: the sample (SAMP) and population (POP) forms of the
/// variance aggregates; MySQL's STD, STDDEV and VARIANCE are never emitted.
pub const _SPREAD_AGGREGATES: &[(&str, &str)] = &[
    ("stddev", "STDDEV_SAMP"),
    ("variance", "VAR_SAMP"),
    ("pvariance", "VAR_POP"),
    ("pstdev", "STDDEV_POP"),
];

/// py: `sql/mysql_expressions.py:1023`
pub fn _render_spread_aggregate(expression: &AggregateCallIR) -> SqlResultOf<String> {
    let function = expression.function.as_str();
    let invalid = || {
        mysql_error(format!(
            "MySQL aggregate {function} violates its IR contract"
        ))
    };
    let [argument] = expression.arguments.as_slice() else {
        return Err(invalid());
    };
    if !contract(expression) {
        return Err(invalid());
    }
    if argument.value_type().canonical_name != "Float" {
        // MySQL computes BIGINT input in DOUBLE, which loses Int accuracy. `stddev` keeps its
        // earlier text.
        return Err(mysql_error(format!(
            "MySQL aggregate {function} of an Int argument is not supported{}",
            if function == "stddev" {
                ""
            } else {
                "; emit with --dialect postgres"
            }
        )));
    }
    Ok(format!(
        "{}({})",
        lookup(_SPREAD_AGGREGATES, function).ok_or_else(invalid)?,
        _render_mysql_expression(argument, true)?
    ))
}

/// py: `sql/mysql_expressions.py:1055`
pub fn _render_call(expression: &Arc<CallIR>) -> SqlResultOf<String> {
    let callee = expression.callee.as_str();
    let whole = ExpressionIR::CallIR(expression.clone());
    if callee == "matches"
        && (expression.value_type.canonical_kind != TypeKindIR::Builtin
            || expression.value_type.canonical_name != "Bool"
            || expression.arguments.iter().any(|argument| {
                let tag = argument.value_type();
                tag.canonical_kind != TypeKindIR::Builtin || tag.canonical_name != "Text"
            }))
    {
        return Err(mysql_error("Unsupported MySQL function call: matches"));
    }
    if expression.callee_symbol.as_deref() != Some(&callable_symbol(callee)) {
        return Err(mysql_error(format!(
            "Unsupported MySQL function identity: {callee}"
        )));
    }
    if matches!(callee, "coalesce" | "concat") {
        // `Ctes` reads a `nullif` through a COALESCE of it alone.
        if expression.arguments.len() < 1 + usize::from(callee == "concat") {
            return Err(mysql_error(format!(
                "MySQL function {callee} expects at least 2 argument(s)"
            )));
        }
        let arguments = expression
            .arguments
            .iter()
            .map(|argument| {
                Ok(_number_operand(
                    &whole,
                    argument,
                    _render_mysql_expression(argument, true)?,
                ))
            })
            .collect::<SqlResultOf<Vec<_>>>()?;
        return Ok(format!(
            "{}({})",
            callee.to_ascii_uppercase(),
            arguments.join(", ")
        ));
    }
    match callee {
        "round" => return _render_round_call(expression),
        "date_trunc" => return _render_date_trunc_call(expression),
        "same_value" => {
            if expression.arguments.len() != 2 {
                return Err(mysql_error(
                    "MySQL function same_value expects 2 argument(s)",
                ));
            }
            let operands = [&expression.arguments[0], &expression.arguments[1]];
            let sql = tested(callee, &operands, |sql| {
                format!("{} <=> {}", sql[0], sql[1])
            })?;
            return Ok(format!("({sql})"));
        }
        "now" => {
            if !expression.arguments.is_empty() {
                return Err(mysql_error("MySQL function now expects 0 argument(s)"));
            }
            // The statement's start as a UTC civil Timestamp with microseconds in every
            // session time zone, as PostgreSQL's form is.
            return Ok("UTC_TIMESTAMP(6)".to_owned());
        }
        _ => {}
    }
    let unsupported = || mysql_error(format!("Unsupported MySQL function call: {callee}"));
    let expected_arity = lookup(_FUNCTION_ARITIES, callee).ok_or_else(unsupported)?;
    if expression.arguments.len() as i64 != expected_arity {
        return Err(mysql_error(format!(
            "MySQL function {callee} expects {expected_arity} argument(s)"
        )));
    }
    let arguments = expression
        .arguments
        .iter()
        .map(|argument| {
            let sql = _render_mysql_expression(argument, true)?;
            Ok(if callee == "nullif" {
                let sql = _number_operand(&whole, argument, sql);
                if compares_as_double(&expression.arguments, argument) {
                    format!("CAST({sql} AS DOUBLE)")
                } else {
                    sql
                }
            } else {
                sql
            })
        })
        .collect::<SqlResultOf<Vec<_>>>()?;
    Ok(match (callee, arguments.as_slice()) {
        ("nullif", [first, second]) => {
            // MySQL types a temporal NULLIF as VARCHAR, and reads it as a number,
            // losing digits, where a temporal is needed; cast its text instead.
            match _builtin_type_name(&whole) {
                Some("Timestamp") => {
                    format!("CAST(CAST(NULLIF({first}, {second}) AS CHAR) AS DATETIME(6))")
                }
                Some("Date") => format!("CAST(CAST(NULLIF({first}, {second}) AS CHAR) AS DATE)"),
                // Where the numbers have two MySQL types, `IS NULL` of this NULLIF takes a constant
                // that MySQL computes once for NULL. COALESCE reads the value instead.
                Some("Int" | "Float") if is_computed_once(&expression.arguments[0], &|_| false) => {
                    format!("COALESCE(NULLIF({first}, {second}))")
                }
                _ => format!("NULLIF({first}, {second})"),
            }
        }
        ("substr", [text, start, count]) => format!("SUBSTRING({text}, {start}, {count})"),
        ("replace", [text, from, to]) => format!("REPLACE({text}, {from}, {to})"),
        ("matches", [text, pattern]) => format!("REGEXP_LIKE({text}, {pattern}, 'c')"),
        // INSTR compares under its first argument's collation, which for a literal or a cast is
        // not the column's. REPLACE keeps its first argument's too: here '#' with the column's.
        ("contains", [text, needle])
            if !has_column_collation(&expression.arguments[0])
                && has_column_collation(&expression.arguments[1]) =>
        {
            format!("INSTR(REPLACE(COALESCE('#', {needle}), '#', {text}), {needle}) > 0")
        }
        ("contains", [text, needle]) => format!("INSTR({text}, {needle}) > 0"),
        ("starts_with", [text, prefix]) => {
            format!("LEFT({text}, CHAR_LENGTH({prefix})) = {prefix}")
        }
        ("ends_with", [text, suffix]) => format!("RIGHT({text}, CHAR_LENGTH({suffix})) = {suffix}"),
        ("date_of", [value]) => format!("DATE({value})"),
        ("lpad", [text, width, _]) if UNSHOWN.get() && may_pass_packet(&expression.arguments) => {
            format!("LEFT({text}, {width} * 0)")
        }
        ("lpad", [text, width, fill]) => {
            if !expression
                .arguments
                .last()
                .is_some_and(one_character_text_literal)
            {
                return Err(mysql_error(
                    "MySQL function lpad needs a one-character Text literal fill",
                ));
            }
            // MySQL LPAD truncates a longer text and is NULL for a negative width; Pietto's
            // lpad keeps the text. It is NULL past max_allowed_packet as well, which holds 256
            // characters at least.
            let checked = may_pass_packet(&expression.arguments);
            let copies = if checked { (4, 3) } else { (3, 2) };
            render::fits(copies.0 * text.len() + copies.1 * width.len(), over_limit)?;
            let mut padded = format!("LPAD({text}, {width}, {fill})");
            if checked {
                padded = format!(
                    "COALESCE({padded}, CASE WHEN {text} IS NOT NULL AND {width} IS NOT NULL THEN {} END)",
                    mysql_raise(MYSQL_LPAD_RESULT_LIMIT)
                );
            }
            format!("CASE WHEN CHAR_LENGTH({text}) >= {width} THEN {text} ELSE {padded} END")
        }
        // A Timestamp's month arithmetic has no form here yet.
        ("add_months", _)
            if [&whole, &expression.arguments[0]]
                .into_iter()
                .any(|value| _builtin_type_name(value) == Some("Timestamp")) =>
        {
            return Err(mysql_error(
                "MySQL function add_months has an invalid typed shape",
            ));
        }
        ("add_months", [date, months]) if UNSHOWN.get() => {
            format!("DATE_ADD({date}, INTERVAL {months} * 0 MONTH)")
        }
        // MySQL clamps the day to the end of a shorter month. Its own result after 9999-12-31 is
        // NULL, and one before 1000-01-01 is a date. The guard reads the date once, as MySQL merges
        // the tables that a query reads: the date is the last one that the months can take, plus
        // the days from it, a sum that fails for more than 0 days, then the same from the day
        // before the first.
        ("add_months", [date, months]) => {
            let last = format!(
                "DATE_SUB(DATE '9999-12-31', INTERVAL LEAST(GREATEST({months}, 0), 108000) MONTH)"
            );
            let before = format!(
                "DATE_SUB(DATE '0999-12-31', INTERVAL GREATEST(LEAST({months}, 0), -108000) MONTH)"
            );
            format!(
                "DATE_ADD(DATE_SUB({before}, INTERVAL {MYSQL_DATE_RAISE}({before}, DATE_ADD({last}, INTERVAL {MYSQL_DATE_RAISE}({date}, {last}) + 6) - 9223372036854775807 DAY)) + 7) - 9223372036854775807 - 1 DAY), INTERVAL {months} MONTH)"
            )
        }
        // MySQL types YEAR(x) as its unsigned YEAR (1901-2155), which a table
        // cannot store for other years; project SQL casts it the same way.
        ("year", [value]) => format!("CAST(YEAR({value}) AS SIGNED)"),
        (_, [value]) if _DATE_PARTS.contains(&callee) => {
            format!("{}({value})", callee.to_ascii_uppercase())
        }
        ("lower" | "upper", [text]) if may_be_cut(callee, &expression.arguments[0], true) => {
            render::fits(7 * text.len(), over_limit)?;
            whole_case_sql(callee, text)
        }
        ("abs", [value]) if UNSHOWN.get() && is_builtin(&whole, "Int") => {
            format!("ABS({value} * 0)")
        }
        (_, [value]) => format!(
            "{}({value})",
            lookup(_FUNCTION_NAMES, callee).ok_or_else(unsupported)?
        ),
        _ => return Err(unsupported()),
    })
}

/// Letters whose pair is one byte longer in UTF-8. MySQL's LOWER and UPPER write each pair over the
/// text that they read, so under a `utf8mb4_0900` or `unicode_520` collation such a letter ends the
/// text, unless pairs that are shorter came before it.
const LONGER_LOWER: &[char] = &['Ⱥ', 'Ⱦ'];
const LONGER_UPPER: &[char] = &[
    'ȿ', 'ɀ', 'ɐ', 'ɑ', 'ɒ', 'ɜ', 'ɡ', 'ɥ', 'ɦ', 'ɪ', 'ɫ', 'ɬ', 'ɱ', 'ɽ', 'ʇ', 'ʝ', 'ʞ',
];

/// Whether MySQL's `function` (`lower` or `upper`) can cut the Text value `expression`: whether the
/// value may hold a letter whose pair is longer. `alone`: no other text can give the whole value a
/// collation that is not this one's.
fn may_be_cut(function: &str, expression: &ExpressionIR, alone: bool) -> bool {
    let any = |parts: &[ExpressionIR]| {
        let texts = || parts.iter().filter(|part| !is_builtin(part, "Int"));
        let literal = |part: &&ExpressionIR| matches!(part, ExpressionIR::LiteralIR(_));
        let alone = alone && texts().filter(|part| !literal(part)).count() < 2;
        texts().any(|part| may_be_cut(function, part, alone))
    };
    match expression {
        ExpressionIR::LiteralIR(literal) => match &literal.value {
            StaticValue::Str(text) => text.contains(if function == "lower" {
                LONGER_LOWER
            } else {
                LONGER_UPPER
            }),
            _ => false,
        },
        ExpressionIR::ConditionalIR(node) => {
            any(&[node.when_true.clone(), node.when_false.clone()])
        }
        ExpressionIR::CastIR(node) => !is_builtin(&node.value, "Int"),
        ExpressionIR::CallIR(call) => match call.callee.as_str() {
            // Its value is whole and holds no letter that it changes under its own collation.
            // Another collation's function may change more, so a text beside it ends that.
            callee if callee == function => !alone,
            "trim" | "substr" | "nullif" => any(call.arguments.get(..1).unwrap_or_default()),
            "concat" | "coalesce" | "replace" | "lpad" => any(&call.arguments),
            _ => true,
        },
        _ => true,
    }
}

/// MySQL's LOWER or UPPER of the whole of `text`, in every character set and collation. Where the
/// plain function returns fewer characters than it read, the other branch first makes room.
///
/// The last branch reads a copy, which REVERSE makes in every character set, without the packet
/// limit of CONCAT and without a literal, whose collation would follow the connection: the function
/// writes over the text that it reads, and the reads of a column that MySQL merged into its reader
/// share one text, so `UPPER(y) = y` was true for every `y`. The test needs no copy, as its second
/// half reads `text` anew.
fn whole_case_sql(function: &str, text: &str) -> String {
    let name = function.to_ascii_uppercase();
    let whole = if function == "lower" {
        // Two letters: replace each by its pair, which LOWER gives behind an `İ`, whose own pair
        // is one byte. LPAD makes the letters in the text's character set, and the type stays
        // that of the text, which an index on this expression needs.
        let mut whole = text.to_owned();
        for letter in LONGER_LOWER {
            let hex: String = letter
                .encode_utf8(&mut [0; 4])
                .bytes()
                .map(|byte| format!("{byte:02x}"))
                .collect();
            whole = format!(
                "REPLACE({whole}, X'{hex}', RIGHT(LOWER(LPAD(LPAD(LEFT({text}, 0), 1, X'{hex}'), 2, X'c4b0')), 1))"
            );
        }
        format!("LOWER({whole})")
    } else {
        // Seventeen letters: an `ı`, whose pair is one byte, before the text for each character.
        format!("RIGHT(UPPER(LPAD({text}, CHAR_LENGTH({text}) * 2, X'c4b1')), CHAR_LENGTH({text}))")
    };
    // The first branch is NULL only past max_allowed_packet. ELT keeps the type and the collation,
    // and UUID_TO_BIN fails with its argument in the message, where MySQL reaches it.
    let test = format!("CHAR_LENGTH({name}({text})) < CHAR_LENGTH({text})");
    let whole = format!(
        "COALESCE({whole}, ELT(UUID_TO_BIN(_utf8mb4 'Pietto: {function}() of a text too long for max_allowed_packet'), {text}))"
    );
    let copy = format!("{name}(REVERSE(REVERSE({text})))");
    if holds_outer_join() {
        // An IF is NULL to MySQL where both of its values are (`checked`).
        return format!("IF({test}, CONCAT({whole}, LEFT({text}, 0)), {copy})");
    }
    format!("CASE WHEN {test} THEN {whole} ELSE {copy} END")
}

/// Whether MySQL's SQL of `expression` chooses among values, a CASE, COALESCE or NULLIF, in a
/// statement with an outer JOIN: another one leaves out no row.
pub fn is_choice(expression: &ExpressionIR) -> bool {
    match expression {
        ExpressionIR::ConditionalIR(node) => !is_guard(node),
        ExpressionIR::CallIR(call) => match call.callee.as_str() {
            "coalesce" | "nullif" | "lpad" => true,
            "round" => is_builtin(expression, "Float"),
            _ => false,
        },
        _ => false,
    }
}

/// Whether MySQL computes an expression once for all rows: it reads only columns that are
/// `constant` and is no bare literal.
pub fn is_computed_once(
    expression: &ExpressionIR,
    constant: &dyn Fn(&ExpressionIR) -> bool,
) -> bool {
    let mut own = Vec::new();
    !matches!(expression, ExpressionIR::LiteralIR(_))
        && (_ir_nodes(vec![expression.clone()]).iter()).all(|node| match node {
            // An `any` reads its own rows once: only a column outside it can change its answer.
            ExpressionIR::ExistsIR(any) => {
                own.push(any.binding.clone());
                true
            }
            ExpressionIR::AnyFieldIR(field) if own.contains(&field.binding) => true,
            ExpressionIR::FieldRefIR(_) | ExpressionIR::AnyFieldIR(_) => constant(node),
            ExpressionIR::AggregateCallIR(_)
            | ExpressionIR::AggregateWindowCallIR(_)
            | ExpressionIR::WindowCallIR(_) => false,
            _ => true,
        })
}

/// Whether a Text value has a column's collation on MySQL.
fn has_column_collation(expression: &ExpressionIR) -> bool {
    match expression {
        ExpressionIR::FieldRefIR(_) | ExpressionIR::AnyFieldIR(_) => true,
        ExpressionIR::ConditionalIR(conditional) => {
            has_column_collation(&conditional.when_true)
                || has_column_collation(&conditional.when_false)
        }
        ExpressionIR::CallIR(call) => match call.callee.as_str() {
            "concat" | "coalesce" => call.arguments.iter().any(has_column_collation),
            // Also REPLACE and NULLIF keep their first argument's collation.
            _ => call.arguments.first().is_some_and(has_column_collation),
        },
        _ => false,
    }
}

/// py: `sql/mysql_expressions.py:1148`
pub fn _render_round_call(expression: &Arc<CallIR>) -> SqlResultOf<String> {
    if !matches!(expression.arguments.len(), 1 | 2) {
        return Err(mysql_error(
            "MySQL function round expects 1 or 2 argument(s)",
        ));
    }
    let whole = ExpressionIR::CallIR(expression.clone());
    let value = &expression.arguments[0];
    let value_kind = _builtin_type_name(value);
    if !matches!(value_kind, Some("Decimal" | "Float")) || !_same_value_type(&whole, value) {
        return Err(mysql_error(
            "MySQL supports round only for Decimal and Float",
        ));
    }
    if value_kind == Some("Float") {
        if expression.arguments.len() != 1 {
            return Err(mysql_error(
                "MySQL function round(Float) expects 1 argument",
            ));
        }
        if has_inexact_float_arithmetic(value) {
            return Err(mysql_error(
                "MySQL function round(Float) supports Float arithmetic only with a DOUBLE operand",
            ));
        }
        // MySQL ROUND of a DOUBLE follows the C library, which may round half to even; this is
        // PostgreSQL's half away from zero, on the same value. The first copy is computed first.
        let value_sql = _render_mysql_expression(value, true)?;
        let again = repeated(|| _render_mysql_expression(value, true))?;
        render::fits(value_sql.len() + 4 * again.len(), over_limit)?;
        let trunc_sql = format!("TRUNCATE({again}, 0)");
        return Ok(format!(
            "CASE WHEN ABS({value_sql} - {trunc_sql}) >= 0.5 THEN {trunc_sql} + CASE WHEN {again} < 0 THEN -1.0 ELSE 1.0 END ELSE {trunc_sql} END"
        ));
    }
    if expression.arguments.len() == 1 {
        return Ok(format!("ROUND({})", _render_mysql_expression(value, true)?));
    }
    let scale = &expression.arguments[1];
    if !_approved_round_scale(scale) {
        return Err(mysql_error(
            "MySQL function round scale must be an Int literal from -30 to 30",
        ));
    }
    Ok(format!(
        "ROUND({}, {})",
        _render_mysql_expression(value, true)?,
        _render_mysql_expression(scale, true)?
    ))
}

/// The address of an expression node, Python's `id()` of it.
fn node_id(expression: &ExpressionIR) -> usize {
    match expression {
        ExpressionIR::AggregateCallIR(node) => Arc::as_ptr(node).addr(),
        ExpressionIR::LiteralIR(node) => Arc::as_ptr(node).addr(),
        ExpressionIR::FieldRefIR(node) => Arc::as_ptr(node).addr(),
        ExpressionIR::AnyFieldIR(node) => Arc::as_ptr(node).addr(),
        ExpressionIR::ExistsIR(node) => Arc::as_ptr(node).addr(),
        ExpressionIR::CallIR(node) => Arc::as_ptr(node).addr(),
        ExpressionIR::UnaryIR(node) => Arc::as_ptr(node).addr(),
        ExpressionIR::ConditionalIR(node) => Arc::as_ptr(node).addr(),
        ExpressionIR::MembershipIR(node) => Arc::as_ptr(node).addr(),
        ExpressionIR::CastIR(node) => Arc::as_ptr(node).addr(),
        ExpressionIR::BinaryIR(node) => Arc::as_ptr(node).addr(),
        ExpressionIR::ComparisonIR(node) => Arc::as_ptr(node).addr(),
        ExpressionIR::BetweenIR(node) => Arc::as_ptr(node).addr(),
        ExpressionIR::IsNullIR(node) => Arc::as_ptr(node).addr(),
        ExpressionIR::WindowCallIR(node) => Arc::as_ptr(node).addr(),
        ExpressionIR::AggregateWindowCallIR(node) => Arc::as_ptr(node).addr(),
        ExpressionIR::ExpressionIRBase(node) => Arc::as_ptr(node).addr(),
    }
}

/// py: `sql/mysql_expressions.py:1187`: whether a Float `+`, `-`, `*` or `/` in an expression
/// has no DOUBLE operand (PostgreSQL computes it as an exact `numeric`, MySQL as a DECIMAL).
pub fn has_inexact_float_arithmetic(expression: &ExpressionIR) -> bool {
    let mut decided: HashMap<usize, bool> = HashMap::new();
    _ir_nodes(vec![expression.clone()]).iter().any(|node| {
        let ExpressionIR::BinaryIR(binary) = node else {
            return false;
        };
        is_builtin(node, "Float")
            && !(_is_mysql_double(&binary.left, true, &mut decided)
                || _is_mysql_double(&binary.right, true, &mut decided))
    })
}

/// py: `sql/mysql_expressions.py:1209`: whether PostgreSQL and MySQL both hold a Float value as
/// a DOUBLE.
pub fn is_mysql_double(expression: &ExpressionIR) -> bool {
    _is_mysql_double(expression, true, &mut HashMap::new())
}

/// native: a key of GROUP BY, PARTITION BY or a COUNT(DISTINCT a, b) as MySQL compares it. MySQL
/// 8.4 keeps -0.0 apart from 0.0 in some of its temporary tables, beside a wide key and in the
/// MEMORY engine; the sum is 0.0 for both. A COUNT(DISTINCT a) alone never told them apart.
pub fn canonical_key(key: &ExpressionIR, sql: String) -> String {
    if is_double_key(key) {
        format!("{sql} + 0e0")
    } else {
        sql
    }
}

/// native: whether MySQL holds a Float key as a DOUBLE, which it also does over a literal that is
/// written with an exponent. PostgreSQL reads that literal as numeric, so `is_mysql_double`, which
/// `round` asks about both targets, does not count it.
pub fn is_double_key(key: &ExpressionIR) -> bool {
    _is_mysql_double(key, false, &mut HashMap::new())
}

/// py: `sql/mysql_expressions.py:1220`: `is_mysql_double`, recording each node it decides in
/// `decided` by identity, on an explicit stack. Without `both`, whether the comparison of MySQL SQL
/// has to read it as a DOUBLE.
fn _is_mysql_double(
    expression: &ExpressionIR,
    both: bool,
    decided: &mut HashMap<usize, bool>,
) -> bool {
    let mut pending = vec![expression.clone()];
    while let Some(node) = pending.last().cloned() {
        if decided.contains_key(&node_id(&node)) {
            pending.pop();
            continue;
        }
        let parts = match _mysql_double_parts(&node, both) {
            Ok(value) => {
                decided.insert(node_id(&node), value);
                pending.pop();
                continue;
            }
            Err(parts) => parts,
        };
        let undecided: Vec<ExpressionIR> = parts
            .iter()
            .filter(|part| !decided.contains_key(&node_id(part)))
            .cloned()
            .collect();
        if !undecided.is_empty() {
            pending.extend(undecided);
            continue;
        }
        pending.pop();
        let value = parts.iter().any(|part| decided[&node_id(part)]);
        decided.insert(node_id(&node), value);
    }
    decided[&node_id(expression)]
}

/// py: `sql/mysql_expressions.py:1248`: whether a node is a DOUBLE (`Ok`), or the parts of
/// which any one makes it one (`Err`).
fn _mysql_double_parts(expression: &ExpressionIR, both: bool) -> Result<bool, Vec<ExpressionIR>> {
    if !is_builtin(expression, "Float") {
        return Ok(false);
    }
    // A NULL of another type that `_number_operand` casts, beside a Float.
    let cast = |part: &ExpressionIR| {
        !both
            && matches!(_builtin_type_name(part), Some("Int" | "Decimal"))
            && _is_always_null(part)
    };
    match expression {
        // Numeric in PostgreSQL only: MySQL reads an exponent as a DOUBLE.
        ExpressionIR::LiteralIR(literal) if !both => {
            Ok(render_literal(&literal.value).is_ok_and(|sql| sql.contains('e')))
        }
        // An output that a relation computes from exact numbers is a DECIMAL.
        ExpressionIR::FieldRefIR(_) | ExpressionIR::AnyFieldIR(_) => Ok(!matches!(
            held_number(expression),
            Some(Operand::Decimal(_))
        )),
        ExpressionIR::CastIR(_) => Ok(true),
        ExpressionIR::UnaryIR(_) | ExpressionIR::BinaryIR(_) => {
            // MySQL computes arithmetic on a NULL as a DOUBLE, whether `_number_operand` casts the
            // NULL or not.
            let null = |operand: &&ExpressionIR| match operand {
                // A part that finds its own NULL.
                ExpressionIR::UnaryIR(_) | ExpressionIR::BinaryIR(_)
                    if is_builtin(operand, "Float") =>
                {
                    false
                }
                _ => _is_always_null(operand),
            };
            let operands = expression.expression_fields();
            if !both && operands.iter().any(null) {
                return Ok(true);
            }
            Err(operands.into_iter().cloned().collect())
        }
        ExpressionIR::ConditionalIR(conditional) => {
            let branches = [&conditional.when_true, &conditional.when_false];
            if branches.into_iter().any(cast) {
                return Ok(true);
            }
            Err(branches.map(Clone::clone).to_vec())
        }
        ExpressionIR::CallIR(call)
            if matches!(call.callee.as_str(), "abs" | "coalesce" | "round") =>
        {
            if call.arguments.iter().any(cast) {
                return Ok(true);
            }
            Err(call.arguments.clone())
        }
        ExpressionIR::CallIR(call) if call.callee == "nullif" => {
            // MySQL gives the type of the first one, as it is written (`compares_as_double`).
            let first = call.arguments.first();
            if first.is_some_and(cast) {
                return Ok(true);
            }
            let kept =
                first.is_some_and(|first| is_literal(first) || is_computed_once(first, &|_| false));
            if both {
                return Err(call.arguments.clone());
            }
            if !kept && call.arguments.get(1).is_some_and(is_mysql_double) {
                return Ok(true);
            }
            Err(first.into_iter().cloned().collect())
        }
        ExpressionIR::AggregateCallIR(_) | ExpressionIR::AggregateWindowCallIR(_) => {
            let (function, arguments) = match expression {
                ExpressionIR::AggregateCallIR(call) => (&call.function, &call.arguments),
                ExpressionIR::AggregateWindowCallIR(call) => (&call.function, &call.arguments),
                _ => unreachable!(),
            };
            // Numeric in PostgreSQL only: MySQL computes a total or a spread as a DOUBLE.
            let computed =
                totals_float(function, arguments) || lookup(_SPREAD_AGGREGATES, function).is_some();
            // Both targets read the Int of an avg as a DOUBLE.
            if !both && computed || arguments.iter().any(|part| is_builtin(part, "Int")) {
                return Ok(true);
            }
            Err(arguments.clone())
        }
        ExpressionIR::WindowCallIR(call) => {
            if matches!(call.identity.name.as_str(), "percent_rank" | "cume_dist") {
                return Ok(true);
            }
            // The default of a lag or lead is one of its values.
            Err(call.arguments.clone())
        }
        _ => Ok(false),
    }
}

/// py: `sql/mysql_expressions.py:1281`: each Float field that a round(Float) call in the IR
/// values `roots` reads.
pub fn mysql_rounded_float_fields(roots: Vec<ExpressionIR>) -> Vec<ExpressionIR> {
    let mut found = Vec::new();
    for node in source_order(roots) {
        if let ExpressionIR::CallIR(call) = &node
            && call.callee == "round"
            && is_builtin(&node, "Float")
            && let Some(first) = call.arguments.first()
        {
            found.extend(mysql_float_fields(first));
        }
    }
    found
}

/// py: `sql/mysql_expressions.py:1294`: each Float field in an IR value, in pre-order.
pub fn mysql_float_fields(value: &ExpressionIR) -> Vec<ExpressionIR> {
    _ir_nodes(vec![value.clone()])
        .into_iter()
        .filter(|node| {
            matches!(
                node,
                ExpressionIR::FieldRefIR(_) | ExpressionIR::AnyFieldIR(_)
            ) && is_builtin(node, "Float")
        })
        .collect()
}

/// py: `sql/mysql_expressions.py:1305`: the IR values `roots` and each expression inside them,
/// in pre-order.
pub fn _ir_nodes(roots: Vec<ExpressionIR>) -> Vec<ExpressionIR> {
    source_order(roots).collect()
}

/// py: `sql/mysql_expressions.py:1320`: truncate a civil Date or Timestamp to the start of its
/// unit, rebuilding the value from its parts (MySQL has no date_trunc).
pub fn _render_date_trunc_call(expression: &Arc<CallIR>) -> SqlResultOf<String> {
    if expression.arguments.len() != 2 {
        return Err(mysql_error(
            "MySQL function date_trunc expects 2 argument(s)",
        ));
    }
    let (unit, value) = (&expression.arguments[0], &expression.arguments[1]);
    let unit = match unit {
        ExpressionIR::LiteralIR(literal) if is_builtin(unit, "Text") => match &literal.value {
            StaticValue::Str(unit) => &**unit,
            _ => {
                return Err(mysql_error(
                    "MySQL function date_trunc unit must be a Text literal",
                ));
            }
        },
        _ => {
            return Err(mysql_error(
                "MySQL function date_trunc unit must be a Text literal",
            ));
        }
    };
    let whole = ExpressionIR::CallIR(expression.clone());
    let value_kind = _builtin_type_name(value);
    if !matches!(value_kind, Some("Date" | "Timestamp")) || !_same_value_type(&whole, value) {
        return Err(mysql_error(
            "MySQL function date_trunc has an invalid typed shape",
        ));
    }
    let date = value_kind == Some("Date");
    let units: &[&str] = if date {
        &["year", "month", "day"]
    } else {
        &["year", "month", "day", "hour", "minute"]
    };
    if !units.contains(&unit) {
        return Err(mysql_error("MySQL function date_trunc unit is unsupported"));
    }
    // Each unit but day repeats the value, so a date_trunc inside it would grow the SQL
    // exponentially with nesting.
    if unit != "day"
        && _ir_nodes(vec![value.clone()])
            .iter()
            .any(|node| matches!(node, ExpressionIR::CallIR(call) if call.callee == "date_trunc"))
    {
        return Err(mysql_error(format!(
            "MySQL function date_trunc with unit {unit} repeats its value, which must not hold another date_trunc"
        )));
    }
    let x = _render_mysql_expression(value, true)?;
    let day = if date {
        x.clone()
    } else {
        format!("DATE({x})")
    };
    let date_sql = match unit {
        "year" => format!("DATE_SUB({day}, INTERVAL (DAYOFYEAR({x}) - 1) DAY)"),
        "month" => format!("DATE_SUB({day}, INTERVAL (DAYOFMONTH({x}) - 1) DAY)"),
        "day" => day,
        "hour" => format!("{day}, MAKETIME(HOUR({x}), 0, 0)"),
        _ => format!("{day}, MAKETIME(HOUR({x}), MINUTE({x}), 0)"),
    };
    Ok(if date {
        date_sql
    } else {
        // TIMESTAMP() alone has no fractional digits; a Timestamp is DATETIME(6).
        format!("CAST(TIMESTAMP({date_sql}) AS DATETIME(6))")
    })
}

// py: `sql/mysql_expressions.py:1373` `_approved_round_scale`, `:1391` `_same_value_type` and
// `:967` `_builtin_type_name` are the PostgreSQL module's, line for line; this module uses those.

/// py: `sql/mysql_expressions.py:1400`
pub fn _supported_operator(
    supported: &[(&str, &'static str)],
    operator: &str,
    kind: &str,
) -> SqlResultOf<&'static str> {
    lookup(supported, operator)
        .ok_or_else(|| mysql_error(format!("Unsupported MySQL {kind} operator: {operator}")))
}
