//! Mirror of `pietto.sql.expressions` (`src/pietto/sql/expressions.py`, 1721 lines; Pietto 191f0eed).
//! Errors: a Python `raise ValueError(...)` is `Err(value_error(...))` (`sql::render`).

use std::sync::Arc;

use pietto_ir::ir::model::{
    AggregateCallIR, AggregateWindowCallIR, CallIR, ExpressionIR, FILTERED_AGGREGATE_ARITIES,
    GROUP_TEST_AGGREGATE_FUNCTIONS, GROUPING_FLAG_FUNCTIONS, NullabilityIR,
    ORDERED_VALUE_FUNCTIONS, OrderDirectionIR, StaticValue, SymbolId, SymbolNamespace, TypeKindIR,
    TypeRefIR, WindowCallIR, WindowFrameBoundIR, WindowFrameBoundKindIR, WindowFrameIR,
    WindowFrameUnitIR, WindowFunctionRoleIR, WindowOrderItemIR, aggregate_call_contract,
    literal_is, quantile_places,
};

use crate::sql::failures::{DATE_OUT_OF_RANGE, TIMESTAMP_OUT_OF_RANGE};
use crate::sql::null_order::{NullOrderDialect, order_key_sql};
use pietto_semantic::semantic::decimal_types::DecimalType;

use crate::sql::decimal_recipes::{Engine, remainder};
use crate::sql::decimals;
use crate::sql::postgres_durations;
use crate::sql::quantiles::{self, Between};
use crate::sql::relations::{_render_group_key, is_window};
use crate::sql::render::{
    self, EXPRESSION_OVER_LIMIT, FILE_ONE_ZERO, SqlError, SqlResultOf, decimal_literal,
    literal_precision, quote_identifier, quote_qualified_identifier, render_literal, value_error,
};
use crate::sql::window_strategy::{
    WindowTargetDialect, decide_inline_window_target, range_offset_refusal,
};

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

pub const _BINARY_OPERATORS: &[(&str, &str)] = &[
    ("and", "AND"),
    ("or", "OR"),
    ("+", "+"),
    ("-", "-"),
    ("*", "*"),
    ("/", "/"),
    ("%", "%"),
];

pub const _UNARY_OPERATORS: &[(&str, &str)] = &[("+", "+"), ("-", "-"), ("not", "NOT ")];

pub const _FUNCTION_NAMES: &[(&str, &str)] = &[
    ("lower", "lower"),
    ("upper", "upper"),
    ("trim", "trim"),
    ("replace", "replace"),
    ("abs", "abs"),
];

pub const _FUNCTION_ARITIES: &[(&str, i64)] = &[
    ("lower", 1),
    ("upper", 1),
    ("trim", 1),
    ("len", 1),
    ("matches", 2),
    ("nullif", 2),
    ("substr", 3),
    ("replace", 3),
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
    ("second", 1),
    ("microsecond", 1),
    ("quarter", 1),
    ("weekday", 1),
    ("day_of_year", 1),
    ("iso_year", 1),
    ("iso_week", 1),
    ("lpad", 3),
    ("add_months", 2),
    ("months_between", 2),
];

/// Functions whose PostgreSQL form takes no text argument.
pub const _NON_TEXT_FUNCTIONS: &[&str] = &[
    "abs",
    "sign",
    "year",
    "month",
    "day",
    "hour",
    "minute",
    "add_months",
    "second",
    "microsecond",
    "quarter",
    "weekday",
    "day_of_year",
    "iso_year",
    "iso_week",
    "months_between",
];

pub const _NUMERIC_AGGREGATE_NAMES: &[(&str, &str)] = &[("sum", "SUM"), ("avg", "AVG")];

pub const _SUPPORTED_NUMERIC_AGGREGATE_ARGUMENT_TYPES: &[&str] = &["Int", "Float", "Decimal"];

pub const _EXTREMA_AGGREGATE_NAMES: &[(&str, &str)] = &[("min", "MIN"), ("max", "MAX")];

pub const _SUPPORTED_EXTREMA_AGGREGATE_ARGUMENT_TYPES: &[&str] = &[
    "Int",
    "Float",
    "Decimal",
    "Date",
    "Timestamp",
    "Instant",
    "Duration",
];

pub const _SUPPORTED_COUNT_DISTINCT_ARGUMENT_TYPES: &[&str] = &[
    "Bool",
    "Int",
    "Float",
    "Decimal",
    "Text",
    "Date",
    "Timestamp",
    "Instant",
    "UUID",
    "Duration",
];

pub const _COUNT_DISTINCT_TRANSFORM_NAMES: &[&str] = &["lower", "trim"];

pub const _COUNT_EXPRESSION_CALL_NAMES: &[&str] = &["lower", "trim", "len"];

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

pub const _ZERO_ARGUMENT_WINDOW_FUNCTIONS: &[&str] = &[
    "row_number",
    "rank",
    "dense_rank",
    "percent_rank",
    "cume_dist",
];

/// The number each calendar part reads: the text before its value and after it. `date_part` gives
/// a double precision, which holds each whole field exactly and reads in half the time of the
/// numeric of EXTRACT; the two parts of a second keep EXTRACT.
pub const _DATE_PARTS: &[(&str, (&str, &str))] = &[
    ("year", ("date_part('year', ", ")")),
    ("month", ("date_part('month', ", ")")),
    ("day", ("date_part('day', ", ")")),
    ("hour", ("date_part('hour', ", ")")),
    ("minute", ("date_part('minute', ", ")")),
    // PostgreSQL's SECOND holds the fraction, and its MICROSECONDS the seconds.
    ("second", ("floor(EXTRACT(SECOND FROM ", "))")),
    ("microsecond", ("EXTRACT(MICROSECONDS FROM ", ") % 1000000")),
    ("quarter", ("date_part('quarter', ", ")")),
    ("weekday", ("date_part('isodow', ", ") - 1")),
    ("day_of_year", ("date_part('doy', ", ")")),
    ("iso_year", ("date_part('isoyear', ", ")")),
    ("iso_week", ("date_part('week', ", ")")),
];

pub const _COMPOUND_CALLS: &[&str] = &["matches", "contains", "starts_with", "ends_with"];

/// `table[key]` of a Python dict literal kept as pairs.
pub fn lookup<V: Copy>(table: &[(&str, V)], key: &str) -> Option<V> {
    table
        .iter()
        .find(|(name, _)| *name == key)
        .map(|(_, value)| *value)
}

pub(crate) fn int_value(expression: &ExpressionIR) -> Option<i128> {
    match expression {
        ExpressionIR::LiteralIR(literal) => match literal.value {
            StaticValue::Int(value) => Some(value),
            _ => None,
        },
        _ => None,
    }
}

pub(crate) fn str_value(expression: &ExpressionIR) -> Option<&str> {
    match expression {
        ExpressionIR::LiteralIR(literal) => match &literal.value {
            StaticValue::Str(value) => Some(value),
            _ => None,
        },
        _ => None,
    }
}

fn callable(callee: &str) -> SymbolId {
    SymbolId {
        namespace: SymbolNamespace::Callable,
        name: callee.to_owned(),
    }
}

fn has_callable_identity(expression: &CallIR) -> bool {
    expression.callee_symbol.as_deref() == Some(&callable(&expression.callee))
}

/// py: `sql/expressions.py:153`
pub fn render_expression_sql(expression: &ExpressionIR) -> SqlResultOf<String> {
    _render_expression_sql(expression, false)
}

/// py: `sql/expressions.py:159`
pub fn expression_uses_qualified_field(expression: &ExpressionIR) -> bool {
    match expression {
        ExpressionIR::FieldRefIR(reference) => !reference.qualifier.is_empty(),
        ExpressionIR::ExistsIR(exists) => expression_uses_qualified_field(&exists.predicate),
        ExpressionIR::WindowCallIR(_) | ExpressionIR::AggregateWindowCallIR(_) => {
            let (arguments, spec) = match expression {
                ExpressionIR::WindowCallIR(call) => (&call.arguments, &call.spec),
                ExpressionIR::AggregateWindowCallIR(call) => (&call.arguments, &call.spec),
                _ => unreachable!(),
            };
            arguments.iter().any(expression_uses_qualified_field)
                || spec
                    .partition_by
                    .iter()
                    .any(expression_uses_qualified_field)
                || spec
                    .order_by
                    .iter()
                    .any(|item| expression_uses_qualified_field(&item.expression))
        }
        ExpressionIR::AggregateCallIR(call) => {
            call.arguments.iter().any(expression_uses_qualified_field)
                || call
                    .order_by
                    .iter()
                    .any(|item| expression_uses_qualified_field(&item.expression))
        }
        ExpressionIR::CallIR(call) => call.arguments.iter().any(expression_uses_qualified_field),
        ExpressionIR::ConditionalIR(node) => [&node.when_true, &node.condition, &node.when_false]
            .into_iter()
            .any(expression_uses_qualified_field),
        ExpressionIR::MembershipIR(node) => {
            expression_uses_qualified_field(&node.value)
                || node.options.iter().any(expression_uses_qualified_field)
        }
        ExpressionIR::CastIR(node) => expression_uses_qualified_field(&node.value),
        ExpressionIR::ComparisonIR(node) => {
            expression_uses_qualified_field(&node.left)
                || expression_uses_qualified_field(&node.right)
        }
        ExpressionIR::BinaryIR(node) => {
            expression_uses_qualified_field(&node.left)
                || expression_uses_qualified_field(&node.right)
        }
        ExpressionIR::IsNullIR(node) => expression_uses_qualified_field(&node.value),
        ExpressionIR::BetweenIR(node) => {
            expression_uses_qualified_field(&node.value)
                || expression_uses_qualified_field(&node.lower)
                || expression_uses_qualified_field(&node.upper)
        }
        ExpressionIR::UnaryIR(node) => expression_uses_qualified_field(&node.operand),
        _ => false,
    }
}

/// py: `sql/expressions.py:240`
pub fn _render_expression_sql(expression: &ExpressionIR, nested: bool) -> SqlResultOf<String> {
    render::expression(over_limit, || match decimals::checked(expression) {
        // numeric arithmetic is exact, and this CAST fails where the value does not fit.
        Some(digits) if !is_window(expression) => {
            Ok(numeric_cast(&expression_sql(expression, false)?, digits))
        }
        _ => expression_sql(expression, nested),
    })
}

fn over_limit() -> SqlError {
    value_error(EXPRESSION_OVER_LIMIT)
}

fn numeric_cast(sql: &str, digits: DecimalType) -> String {
    let DecimalType { precision, scale } = digits;
    format!("CAST({sql} AS pg_catalog.numeric({precision}, {scale}))")
}

/// The SQL of an output column: a computed Decimal has its Pietto type, which the arithmetic,
/// the CASE and the SUM that PostgreSQL computes it with do not give it.
pub(crate) fn output_sql(expression: &ExpressionIR, sql: String) -> String {
    match decimals::output_type(expression) {
        Some(digits) if !converted(expression) => numeric_cast(&sql, digits),
        _ => sql,
    }
}

/// Whether `_render_expression_sql` already converts a value: a window call is an output column
/// alone, which `output_sql` converts.
fn converted(expression: &ExpressionIR) -> bool {
    !is_window(expression) && decimals::checked(expression).is_some()
        || matches!(expression, ExpressionIR::CallIR(call) if call.callee == "total_seconds")
}

/// The exact SQL of a Decimal `/`, `%`, `avg` or `round`, which PostgreSQL's own operators round
/// before Pietto does; None for any other value. `over` is the window of an average.
fn exact_fraction(expression: &ExpressionIR, over: &str) -> SqlResultOf<Option<String>> {
    let write = |value: &ExpressionIR| _render_expression_sql(value, true);
    if let Some(([left, right], digits)) = decimals::remainder(expression) {
        let zero = decimals::can_be_zero(right);
        let [left, right] = [left, right].map(|value| decimals::leaf(value, write(value)?));
        return Ok(Some(remainder(
            Engine::Postgres,
            &left?,
            &right?,
            digits,
            zero,
        )));
    }
    // A window that is a column of its own comes back with its OVER text.
    let direct = is_window(expression) && over.is_empty();
    let Some(rounded) = decimals::postgres_rounding(expression).filter(|_| !direct) else {
        return Ok(None);
    };
    let recipe = rounded.recipe(write, |average| {
        let window = is_window(average);
        if window && over.is_empty() {
            return Err(value_error(
                "PostgreSQL aggregate windows are direct projections",
            ));
        }
        let sum = decimals::sum_of(average).ok_or_else(decimals::uncounted)?;
        let count = format!("COUNT({}){over}", write(&sum.arguments[0])?);
        let sum = _render_aggregate_call(&sum, window, true)?;
        Ok([format!("{sum}{over}"), count])
    })?;
    let sql = recipe.rounded(Engine::Postgres, rounded.places, rounded.rounding);
    Ok(Some(sql))
}

/// One operand of a comparison of `operands`.
fn compared_sql(operand: &ExpressionIR, operands: &[&ExpressionIR]) -> SqlResultOf<String> {
    let float = decimals::compares_as_float(operand, operands);
    let sql = _render_expression_sql(operand, !float)?;
    Ok(if float {
        format!("CAST({sql} AS double precision)")
    } else {
        sql
    })
}

/// Two written texts in a range or a list take the server type of the other operand.
/// COALESCE types the first text. Bind a computed operand once, or each enclosing test
/// would double its SQL. Spaces keep the binding out of the author's names.
fn text_test(
    operands: &[&ExpressionIR],
    sql: &mut [String],
    write: impl FnOnce(&[String]) -> String,
) -> String {
    let text = |operand: &ExpressionIR| {
        matches!(operand, ExpressionIR::LiteralIR(literal)
            if matches!(literal.value, StaticValue::Str(_)))
    };
    if !text(operands[0]) || !operands[1..].iter().any(|other| text(other)) {
        return write(sql);
    }
    let Some(at) = operands.iter().position(|operand| {
        !operand.is_null_literal() && !matches!(_builtin_type_name(operand), Some("Text" | "Any"))
    }) else {
        return write(sql);
    };
    let bound = match operands[at] {
        ExpressionIR::FieldRefIR(_) | ExpressionIR::AnyFieldIR(_) | ExpressionIR::LiteralIR(_) => {
            None
        }
        _ => Some(std::mem::replace(
            &mut sql[at],
            r#""typed value""#.to_owned(),
        )),
    };
    sql[0] = format!("COALESCE({}, {})", sql[0], sql[at]);
    let test = write(sql);
    match bound {
        Some(value) => {
            format!(r#"(SELECT {test} FROM (VALUES ({value})) AS "one row"("typed value"))"#)
        }
        None => test,
    }
}

fn expression_sql(expression: &ExpressionIR, nested: bool) -> SqlResultOf<String> {
    if let Some(sql) = exact_fraction(expression, "")? {
        return Ok(if nested { format!("({sql})") } else { sql });
    }
    let sql = match expression {
        ExpressionIR::AnyFieldIR(field) => {
            return quote_qualified_identifier(&[field.binding.clone(), field.name.clone()]);
        }
        ExpressionIR::ExistsIR(exists) => {
            let parts: Vec<String> = match &exists.connector {
                None => vec![exists.target.name.clone()],
                Some(connector) => {
                    let table = match connector.arguments.as_slice() {
                        [StaticValue::Str(table)]
                            if connector.name == "postgres.table" && !table.is_empty() =>
                        {
                            table
                        }
                        _ => return Err(value_error("Scalar ANY requires postgres.table(Text)")),
                    };
                    let parts: Vec<String> = table.split('.').map(str::to_owned).collect();
                    if parts.len() > 2 || parts.iter().any(String::is_empty) {
                        return Err(value_error(
                            "Scalar ANY table name must be <table> or <schema>.<table>",
                        ));
                    }
                    parts
                }
            };
            let predicate = _render_expression_sql(&exists.predicate, false)?;
            return Ok(format!(
                "EXISTS (SELECT 1 FROM {} AS {} WHERE {predicate})",
                quote_qualified_identifier(&parts)?,
                quote_identifier(&exists.binding)?
            ));
        }
        ExpressionIR::LiteralIR(literal) => {
            return match &literal.value {
                StaticValue::Decimal(value) => Ok(decimal_literal(
                    value,
                    literal_precision(literal),
                    "pg_catalog.numeric",
                )),
                value => render_literal(value),
            };
        }
        ExpressionIR::FieldRefIR(reference) => {
            if !reference.qualifier.is_empty() {
                let mut parts = reference.qualifier.clone();
                parts.push(reference.name.clone());
                return quote_qualified_identifier(&parts);
            }
            return quote_identifier(&reference.name);
        }
        ExpressionIR::AggregateCallIR(call) => {
            let sql = _render_aggregate_call(call, false, false)?;
            let sum = call.function == "one_zero"
                || call.function == "avg" && totals_float(&call.function, &call.arguments);
            return Ok(if nested && sum {
                format!("({sql})")
            } else {
                sql
            });
        }
        ExpressionIR::AggregateWindowCallIR(call) => {
            if nested {
                return Err(value_error(
                    "PostgreSQL aggregate windows are direct projections",
                ));
            }
            return render_aggregate_window_call_sql(call, None);
        }
        ExpressionIR::WindowCallIR(call) => {
            if nested {
                return Err(value_error(
                    "PostgreSQL window calls are supported only as direct projections",
                ));
            }
            return render_window_call_sql(call, None);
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
        ExpressionIR::ConditionalIR(node) => {
            refuse_text_null_condition(&node.condition)?;
            _refuse_text_null_beside_typed("a conditional", &[&node.when_true, &node.when_false])?;
            let condition = _render_expression_sql(&node.condition, true)?;
            let when_true = _render_expression_sql(&node.when_true, true)?;
            let when_false = _render_expression_sql(&node.when_false, true)?;
            format!(
                "CASE WHEN {condition} THEN {} ELSE {} END",
                _number_operand(expression, &node.when_true, when_true),
                _number_operand(expression, &node.when_false, when_false)
            )
        }
        ExpressionIR::MembershipIR(node) => {
            let value_sql = _render_expression_sql(&node.value, true)?;
            if node.options.is_empty() {
                return Ok(if node.negated { "TRUE" } else { "FALSE" }.to_owned());
            }
            let operator = if node.negated { "NOT IN" } else { "IN" };
            let mut operands = vec![&node.value];
            operands.extend(node.options.iter());
            _refuse_text_null_beside_typed(
                if node.negated {
                    "operator not in"
                } else {
                    "operator in"
                },
                &operands,
            )?;
            let mut sql = Vec::with_capacity(operands.len());
            sql.push(value_sql);
            for option in &node.options {
                sql.push(_render_expression_sql(option, true)?);
            }
            text_test(&operands, &mut sql, |sql| {
                format!("{} {operator} ({})", sql[0], sql[1..].join(", "))
            })
        }
        ExpressionIR::CastIR(node) => {
            let source = node.value.value_type();
            let from = |name: &str| {
                source.canonical_kind == TypeKindIR::Builtin && source.canonical_name == name
            };
            let target_is = |name: &str| {
                node.target.canonical_kind == TypeKindIR::Builtin
                    && node.target.canonical_name == name
            };
            if (from("Int") || from("Decimal")) && target_is("Decimal") {
                let Some(digits) = decimals::conversion(node).map_err(value_error)? else {
                    return _render_expression_sql(&node.value, nested);
                };
                return Ok(numeric_cast(
                    &_render_expression_sql(&node.value, false)?,
                    digits,
                ));
            } else if (from("Int") || from("Decimal")) && target_is("Float") {
                format!(
                    "CAST({} AS double precision)",
                    _render_expression_sql(&node.value, true)?
                )
            } else if from("Int") && target_is("Text") {
                format!(
                    "CAST({} AS text)",
                    _render_expression_sql(&node.value, true)?
                )
            } else {
                return Err(value_error("PostgreSQL SQL has no such conversion yet"));
            }
        }
        ExpressionIR::ComparisonIR(node) => {
            let operator =
                _supported_operator(_COMPARISON_OPERATORS, &node.operator, "comparison")?;
            let like = node.operator == "like" || node.operator == "not like";
            if !like {
                _refuse_text_null_beside_typed(
                    &format!("operator {}", node.operator),
                    &[&node.left, &node.right],
                )?;
            }
            let operands = [&node.left, &node.right];
            let mut sql = format!(
                "{} {operator} {}",
                compared_sql(&node.left, &operands)?,
                compared_sql(&node.right, &operands)?
            );
            if like {
                sql.push_str(" ESCAPE '!'");
            }
            sql
        }
        ExpressionIR::IsNullIR(node) => {
            let operator = if node.negated {
                "IS NOT NULL"
            } else {
                "IS NULL"
            };
            format!("{} {operator}", _render_expression_sql(&node.value, true)?)
        }
        ExpressionIR::BetweenIR(node) => {
            _refuse_text_null_beside_typed(
                "operator between",
                &[&node.value, &node.lower, &node.upper],
            )?;
            let operands = [&node.value, &node.lower, &node.upper];
            // PostgreSQL's BETWEEN is a test for each bound, whose operator converts a numeric
            // beside a double precision.
            let beside = if decimals::two_tests(node) {
                &[]
            } else {
                &operands[..]
            };
            let mut sql = [
                compared_sql(&node.value, beside)?,
                compared_sql(&node.lower, beside)?,
                compared_sql(&node.upper, beside)?,
            ];
            text_test(&operands, &mut sql, |sql| {
                format!("{} BETWEEN {} AND {}", sql[0], sql[1], sql[2])
            })
        }
        ExpressionIR::UnaryIR(node) => {
            let operator = _supported_operator(_UNARY_OPERATORS, &node.operator, "unary")?;
            if node.operator == "-" {
                _refuse_untyped_null_arithmetic(&node.operator, &[&node.operand])?;
            }
            _refuse_text_null_operand(&format!("operator {}", node.operator), &[&node.operand])?;
            let mut operand = _render_expression_sql(&node.operand, true)?;
            if node.operator == "-"
                && _builtin_type_name(expression) == Some("Int")
                && narrow_int(&node.operand) == Some(NarrowInt::Input)
            {
                operand = format!("CAST({operand} AS bigint)");
            } else if operand.starts_with('-') || operand.starts_with('+') {
                // A negative literal gets parentheses: `--` may start a comment.
                operand = format!("({operand})");
            }
            let sql = format!("{operator}{operand}");
            if sql == "-2147483648" {
                // PostgreSQL folds this sign into the literal: integer's minimum.
                return Ok(format!("CAST({sql} AS bigint)"));
            }
            sql
        }
        ExpressionIR::BinaryIR(node) => {
            if let Some(sql) = postgres_durations::binary(node)? {
                return Ok(sql);
            }
            if node.operator == "%" && _builtin_type_name(expression) == Some("Float") {
                // E5's exact binary64 lowering is a PostgreSQL project feature;
                // single-file emitters must never output unsupported float8 `%`.
                return Err(value_error(
                    "PostgreSQL Float remainder requires project emission",
                ));
            }
            let operator = _supported_operator(_BINARY_OPERATORS, &node.operator, "binary")?;
            if node.operator != "and" && node.operator != "or" {
                _refuse_untyped_null_arithmetic(&node.operator, &[&node.left, &node.right])?;
            }
            _refuse_text_null_operand(
                &format!("operator {}", node.operator),
                &[&node.left, &node.right],
            )?;
            // One bigint operand selects a checked 64-bit operation. Widening
            // the result would be too late, even inside an aggregate.
            let widen = _builtin_type_name(expression) == Some("Int")
                && _ARITHMETIC_OPERATORS.contains(&node.operator.as_str())
                && matches!((narrow_int(&node.left), narrow_int(&node.right)),
                    (Some(left), Some(right)) if node.operator != "/"
                        || left == NarrowInt::Input || right == NarrowInt::Input);
            let mut left = _render_expression_sql(&node.left, !widen)?;
            if widen {
                left = format!("CAST({left} AS bigint)");
            }
            let right = _render_expression_sql(&node.right, true)?;
            format!(
                "{} {operator} {}",
                _number_operand(expression, &node.left, left),
                _number_operand(expression, &node.right, right)
            )
        }
        ExpressionIR::ExpressionIRBase(_) => {
            return Err(value_error(format!(
                "Unsupported PostgreSQL expression IR node: {}",
                expression.class_name()
            )));
        }
    };
    Ok(if nested { format!("({sql})") } else { sql })
}

pub const _NUMBER_SQL_TYPES: &[(&str, &str)] = &[
    ("Int", "bigint"),
    ("Decimal", "numeric"),
    ("Float", "double precision"),
    ("Duration", "bigint"),
];

pub const _ARITHMETIC_OPERATORS: &[&str] = &["+", "-", "*", "/", "%"];

/// py: `sql/expressions.py:423`: `range(-(1 << 31), 1 << 31)`.
pub const _INT4: std::ops::Range<i128> = -(1 << 31)..(1 << 31);

/// A single file has no storage contract. An Int read from a column
/// (including an upstream projection) may still be smallint or integer.
/// Literal-only values here exclude the already widened -2147483648, so
/// negation, abs and division on them cannot overflow an integer.
#[derive(PartialEq, Eq)]
enum NarrowInt {
    Literal,
    Input,
}

fn narrow_int(expression: &ExpressionIR) -> Option<NarrowInt> {
    if _builtin_type_name(expression) != Some("Int") {
        return None;
    }
    let literal = |e| narrow_int(e) == Some(NarrowInt::Literal);
    match expression {
        ExpressionIR::LiteralIR(_) => _INT4
            .contains(&int_value(expression)?)
            .then_some(NarrowInt::Literal),
        ExpressionIR::FieldRefIR(_) | ExpressionIR::AnyFieldIR(_) => Some(NarrowInt::Input),
        ExpressionIR::UnaryIR(node) if node.operator == "+" => narrow_int(&node.operand),
        ExpressionIR::UnaryIR(node) if node.operator == "-" && literal(&node.operand) => {
            Some(NarrowInt::Literal)
        }
        ExpressionIR::BinaryIR(node)
            if node.operator == "/" && literal(&node.left) && literal(&node.right) =>
        {
            Some(NarrowInt::Literal)
        }
        ExpressionIR::ConditionalIR(node) => narrow_choice([&node.when_true, &node.when_false]),
        ExpressionIR::CallIR(call) if call.callee == "abs" && literal(call.arguments.first()?) => {
            Some(NarrowInt::Literal)
        }
        ExpressionIR::CallIR(call) if call.callee == "coalesce" => narrow_choice(&call.arguments),
        ExpressionIR::CallIR(call) if call.callee == "nullif" => {
            narrow_choice(call.arguments.iter().take(1))
        }
        ExpressionIR::AggregateCallIR(call)
            if ORDERED_VALUE_FUNCTIONS.contains(&call.function.as_str())
                || matches!(call.function.as_str(), "min" | "max") =>
        {
            // MIN, MAX and an element of ARRAY_AGG retain the field's width.
            narrow_int(call.arguments.first()?).filter(|kind| *kind == NarrowInt::Input)
        }
        _ => None,
    }
}

fn narrow_choice<'a>(values: impl IntoIterator<Item = &'a ExpressionIR>) -> Option<NarrowInt> {
    let mut result = NarrowInt::Literal;
    for value in values {
        if !value.is_null_literal() && narrow_int(value)? == NarrowInt::Input {
            result = NarrowInt::Input;
        }
    }
    Some(result)
}

/// py: `sql/expressions.py:459`
pub fn _number_operand(parent: &ExpressionIR, operand: &ExpressionIR, rendered: String) -> String {
    null_number_operand_sql(parent, operand, rendered, _NUMBER_SQL_TYPES)
}

/// py: `sql/expressions.py:467`
pub fn null_number_operand_sql(
    parent: &ExpressionIR,
    operand: &ExpressionIR,
    rendered: String,
    sql_types: &[(&str, &str)],
) -> String {
    let Some(name) = _builtin_type_name(operand) else {
        return rendered;
    };
    let Some(sql_type) = lookup(sql_types, name) else {
        return rendered;
    };
    let mut rendered = rendered;
    if matches!(parent, ExpressionIR::BinaryIR(binary) if _ARITHMETIC_OPERATORS.contains(&binary.operator.as_str()))
        && operand.is_null_literal()
    {
        rendered = format!("CAST(NULL AS {sql_type})");
    }
    if name != "Float" && _builtin_type_name(parent) == Some("Float") && _is_always_null(operand) {
        rendered = format!(
            "CAST({rendered} AS {})",
            lookup(sql_types, "Float").unwrap_or_default()
        );
    }
    rendered
}

/// py: `sql/expressions.py:499`
// shortcut: recursive where Python walks an explicit stack; the renderer above recurses as deep.
pub fn _is_always_null(expression: &ExpressionIR) -> bool {
    match expression {
        ExpressionIR::UnaryIR(node) if node.operator == "+" || node.operator == "-" => {
            _is_always_null(&node.operand)
        }
        ExpressionIR::BinaryIR(node) if _ARITHMETIC_OPERATORS.contains(&node.operator.as_str()) => {
            _is_always_null(&node.left) || _is_always_null(&node.right)
        }
        ExpressionIR::ConditionalIR(node) => {
            _is_always_null(&node.when_true) && _is_always_null(&node.when_false)
        }
        ExpressionIR::CallIR(call) if call.callee == "coalesce" => {
            call.arguments.iter().all(_is_always_null)
        }
        // A GROUP BY key (`mysql_relations::read_group_keys` and `relations::one_zero`).
        ExpressionIR::AggregateCallIR(call)
            if matches!(
                call.function.as_str(),
                "group_key" | "any_value" | "one_zero"
            ) =>
        {
            call.arguments.iter().all(_is_always_null)
        }
        _ => expression.is_null_literal(),
    }
}

/// py: `sql/expressions.py:531`
pub fn _refuse_untyped_null_arithmetic(
    operator: &str,
    operands: &[&ExpressionIR],
) -> SqlResultOf<()> {
    if operands.iter().all(|item| item.is_null_literal()) {
        return Err(value_error(format!(
            "PostgreSQL cannot type operator {operator} when every operand is NULL"
        )));
    }
    Ok(())
}

/// py: `sql/expressions.py:542`
pub fn is_untyped_null(expression: &ExpressionIR) -> bool {
    let mut pending = vec![expression];
    while let Some(node) = pending.pop() {
        match node {
            ExpressionIR::ConditionalIR(conditional) => {
                pending.extend([&conditional.when_true, &conditional.when_false]);
            }
            ExpressionIR::CallIR(call) if call.callee == "coalesce" || call.callee == "nullif" => {
                pending.extend(call.arguments.iter());
            }
            _ if node.is_null_literal() => {}
            _ => return false,
        }
    }
    true
}

/// py: `sql/expressions.py:559`
pub fn _is_text_null(expression: &ExpressionIR) -> bool {
    !matches!(expression, ExpressionIR::LiteralIR(_)) && is_untyped_null(expression)
}

pub const _TEXT_NULL: &str =
    "PostgreSQL types a CASE, COALESCE or NULLIF of only NULL values as text";

/// py: `sql/expressions.py:570`
pub fn _refuse_text_null_operand(taker: &str, operands: &[&ExpressionIR]) -> SqlResultOf<()> {
    if operands.iter().any(|operand| _is_text_null(operand)) {
        return Err(value_error(format!(
            "{_TEXT_NULL}, which {taker} does not take"
        )));
    }
    Ok(())
}

/// py: `sql/expressions.py:578`
pub fn refuse_text_null_condition(expression: &ExpressionIR) -> SqlResultOf<()> {
    _refuse_text_null_operand("a condition", &[expression])
}

/// py: `sql/expressions.py:584`
pub fn _refuse_text_null_beside_typed(
    construct: &str,
    operands: &[&ExpressionIR],
) -> SqlResultOf<()> {
    if !operands.iter().any(|operand| _is_text_null(operand)) {
        return Ok(());
    }
    for operand in operands {
        let value_type = operand.value_type();
        if !operand.is_null_literal()
            && !matches!(
                value_type.canonical_kind,
                TypeKindIR::Unknown | TypeKindIR::Enum
            )
            && !(value_type.canonical_kind == TypeKindIR::Builtin
                && (value_type.canonical_name == "Text" || value_type.canonical_name == "Any"))
        {
            return Err(value_error(format!(
                "{_TEXT_NULL}, and {construct} has no common type for text and {}",
                value_type.canonical_name
            )));
        }
    }
    Ok(())
}

/// py: `sql/expressions.py:608`
pub fn render_window_call_sql(
    expression: &Arc<WindowCallIR>,
    over_sql: Option<&str>,
) -> SqlResultOf<String> {
    let identity = &expression.identity;
    if !identity.namespace.is_empty() {
        return Err(value_error(
            "PostgreSQL window identity requires an empty namespace",
        ));
    }
    let name = identity.name.as_str();
    let Some(function_sql) = lookup(_WINDOW_FUNCTION_NAMES, name) else {
        return Err(value_error("PostgreSQL window identity is unsupported"));
    };
    if identity.role != WindowFunctionRoleIR::WindowFunction {
        return Err(value_error(
            "PostgreSQL window identity requires the window role",
        ));
    }
    let arguments = &expression.arguments;
    let valid_arity = if _ZERO_ARGUMENT_WINDOW_FUNCTIONS.contains(&name) {
        arguments.is_empty()
    } else if name == "ntile" || name == "first_value" || name == "last_value" {
        arguments.len() == 1
    } else if name == "nth_value" {
        arguments.len() == 2
    } else {
        (1..=3).contains(&arguments.len())
    };
    if !valid_arity {
        return Err(value_error(format!(
            "PostgreSQL window function {name} has invalid arity"
        )));
    }
    if arguments
        .iter()
        .any(|argument| matches!(argument, ExpressionIR::WindowCallIR(_)))
    {
        return Err(value_error(
            "PostgreSQL window arguments contain an invalid expression",
        ));
    }
    let spec = &expression.spec;
    if spec.order_by.is_empty() {
        return Err(value_error(
            "PostgreSQL window specification requires local ORDER BY",
        ));
    }
    if spec
        .partition_by
        .iter()
        .any(|partition| matches!(partition, ExpressionIR::WindowCallIR(_)))
    {
        return Err(value_error(
            "PostgreSQL window partition contains an invalid expression",
        ));
    }
    _validate_window_order_items(&spec.order_by)?;
    let decision = decide_inline_window_target(expression, WindowTargetDialect::Postgresql)?;
    if !decision.supported() {
        return Err(value_error(decision.failure_reason().unwrap_or_default()));
    }
    let value_window = ["lag", "lead", "first_value", "last_value", "nth_value"].contains(&name);
    if value_window {
        if expression.null_treatment.is_none() {
            return Err(value_error(
                "PostgreSQL value window requires NULL treatment",
            ));
        }
    } else if expression.null_treatment.is_some() {
        return Err(value_error("PostgreSQL function forbids NULL treatment"));
    }
    if name == "nth_value" {
        if expression.nth_direction.is_none() {
            return Err(value_error("PostgreSQL nth_value requires a direction"));
        }
    } else if expression.nth_direction.is_some() {
        return Err(value_error(
            "PostgreSQL non-nth function forbids FROM direction",
        ));
    }
    let count_position = usize::from(name != "ntile");
    if ["ntile", "lag", "lead", "nth_value"].contains(&name)
        && let Some(value) = arguments.get(count_position).and_then(int_value)
        && !(0..=(1 << 31) - 1).contains(&value)
    {
        return Err(value_error(format!(
            "PostgreSQL {name} integer argument is outside signed int32 range"
        )));
    }
    let mut rendered = arguments
        .iter()
        .map(|argument| _render_expression_sql(argument, true))
        .collect::<SqlResultOf<Vec<_>>>()?;
    if value_window && arguments.len() < 3 && arguments.first().and_then(str_value).is_some() {
        // Without a default, PostgreSQL types the value from itself alone and
        // cannot type a string literal there.
        rendered[0] = format!("CAST({} AS text)", rendered[0]);
    }
    let argument_sql = rendered.join(", ");
    let over_sql = match over_sql {
        Some(over_sql) => over_sql.to_owned(),
        None => {
            let components = render_window_components_sql(
                &spec.partition_by,
                &spec.order_by,
                spec.frame.as_ref(),
                None,
            )?;
            format!("({})", components.join(" "))
        }
    };
    if over_sql.is_empty() {
        return Err(value_error("PostgreSQL window OVER SQL must be nonempty"));
    }
    Ok(format!("{function_sql}({argument_sql}) OVER {over_sql}"))
}

/// py: `sql/expressions.py:724`
pub fn render_aggregate_window_call_sql(
    expression: &Arc<AggregateWindowCallIR>,
    over_sql: Option<&str>,
) -> SqlResultOf<String> {
    let aggregate = Arc::new(AggregateCallIR {
        span: expression.span.clone(),
        value_type: expression.value_type.clone(),
        function: expression.function.clone(),
        arguments: expression.arguments.clone(),
        order_by: Vec::new(),
        or_zero: false,
    });
    if let Some(refusal) = range_offset_refusal(&expression.spec, WindowTargetDialect::Postgresql) {
        return Err(value_error(refusal));
    }
    let aggregate_sql = _render_aggregate_call(&aggregate, true, true)?;
    let over_sql = match over_sql {
        Some(over_sql) => over_sql.to_owned(),
        None => {
            let spec = &expression.spec;
            let components = render_window_components_sql(
                &spec.partition_by,
                &spec.order_by,
                spec.frame.as_ref(),
                None,
            )?;
            format!("({})", components.join(" "))
        }
    };
    if over_sql.is_empty() {
        return Err(value_error(
            "PostgreSQL aggregate window OVER SQL must be nonempty",
        ));
    }
    let window = ExpressionIR::AggregateWindowCallIR(expression.clone());
    if let Some(sql) = exact_fraction(&window, &format!(" OVER {over_sql}"))? {
        return Ok(sql);
    }
    let filled = |sum| or_zero(sum, expression.or_zero, &expression.arguments, "0.0");
    if totals_float(&expression.function, &expression.arguments) {
        return Ok(filled(float_total(
            &expression.function,
            &_render_expression_sql(&expression.arguments[0], true)?,
            &format!(" OVER {over_sql}"),
        )));
    }
    let sql = format!("{aggregate_sql} OVER {over_sql}");
    if _is_checked_int_sum(expression) {
        return Ok(filled(format!("CAST({sql} AS pg_catalog.int8)")));
    }
    let argument = expression.arguments.first();
    if let Some(value) = argument.filter(|a| _builtin_type_name(a) == Some("Duration")) {
        match &*expression.function {
            "sum" => return Ok(filled(postgres_durations::total(&sql))),
            "avg" => {
                let value = _render_expression_sql(value, true)?;
                let over = format!(" OVER {over_sql}");
                return Ok(postgres_durations::average(&value, &over));
            }
            _ => {}
        }
    }
    Ok(filled(sql) + extreme_zero(&expression.function, &expression.arguments))
}

/// `sum`, the SQL of a `sum` of `arguments`, that gives 0 where it finds nothing to add. `float` is
/// the zero of a Float.
pub(crate) fn or_zero(
    sum: String,
    or_zero: bool,
    arguments: &[ExpressionIR],
    float: &str,
) -> String {
    if !or_zero {
        return sum;
    }
    let of_float =
        (arguments.first()).is_some_and(|value| _builtin_type_name(value) == Some("Float"));
    format!("COALESCE({sum}, {})", if of_float { float } else { "0" })
}

/// The end of a window that is a MIN or MAX: `FILE_ONE_ZERO` for `Float`s.
pub(crate) fn extreme_zero(function: &str, arguments: &[ExpressionIR]) -> &'static str {
    let float = (arguments.first()).is_some_and(|value| _builtin_type_name(value) == Some("Float"));
    if float && matches!(function, "min" | "max") {
        FILE_ONE_ZERO
    } else {
        ""
    }
}

/// py: `sql/expressions.py:758`
pub fn render_window_components_sql(
    partition_by: &[ExpressionIR],
    order_by: &[Arc<WindowOrderItemIR>],
    frame: Option<&Arc<WindowFrameIR>>,
    effective_order_by: Option<&[Arc<WindowOrderItemIR>]>,
) -> SqlResultOf<Vec<String>> {
    _validate_window_order_items(order_by)?;
    if let Some(effective_order_by) = effective_order_by {
        _validate_window_order_items(effective_order_by)?;
    }
    let mut clauses = Vec::new();
    if !partition_by.is_empty() {
        let partitions = partition_by
            .iter()
            .map(|partition| _render_expression_sql(partition, true));
        clauses.push(format!(
            "PARTITION BY {}",
            partitions.collect::<SqlResultOf<Vec<_>>>()?.join(", ")
        ));
    }
    if !order_by.is_empty() {
        let items = order_by.iter().map(_render_window_order_item);
        clauses.push(format!(
            "ORDER BY {}",
            items.collect::<SqlResultOf<Vec<_>>>()?.join(", ")
        ));
    }
    if let Some(frame) = frame {
        if frame.unit == WindowFrameUnitIR::Groups
            && effective_order_by.unwrap_or(order_by).is_empty()
        {
            return Err(value_error("PostgreSQL GROUPS frames require ORDER BY"));
        }
        clauses.push(_render_window_frame(frame)?);
    }
    Ok(clauses)
}

fn is_offset_bound(bound: &WindowFrameBoundIR) -> bool {
    matches!(
        bound.kind,
        WindowFrameBoundKindIR::OffsetPreceding | WindowFrameBoundKindIR::OffsetFollowing
    )
}

/// py: `sql/expressions.py:805`
pub fn _render_window_frame(frame: &Arc<WindowFrameIR>) -> SqlResultOf<String> {
    let offset_bounds: Vec<&Arc<WindowFrameBoundIR>> = [&frame.start, &frame.end]
        .into_iter()
        .filter(|bound| is_offset_bound(bound))
        .collect();
    if offset_bounds.iter().any(|bound| {
        !bound
            .offset
            .as_ref()
            .and_then(int_value)
            .is_some_and(|value| value >= 0)
    }) {
        return Err(value_error(
            "PostgreSQL frame offsets require nonnegative Int literals",
        ));
    }
    let start = _render_window_frame_bound(&frame.start)?;
    let end = _render_window_frame_bound(&frame.end)?;
    let result = if frame.frame_is_explicit && !frame.end_is_explicit {
        format!("{} {start}", frame.unit.value())
    } else {
        format!("{} BETWEEN {start} AND {end}", frame.unit.value())
    };
    Ok(format!("{result} EXCLUDE {}", frame.exclusion.value()))
}

/// py: `sql/expressions.py:839`
pub fn _render_window_frame_bound(bound: &Arc<WindowFrameBoundIR>) -> SqlResultOf<String> {
    let suffix = match bound.kind {
        WindowFrameBoundKindIR::OffsetPreceding => "PRECEDING",
        WindowFrameBoundKindIR::OffsetFollowing => "FOLLOWING",
        _ => return Ok(bound.kind.value().to_owned()),
    };
    let offset = bound
        .offset
        .as_ref()
        .expect("offset frame bounds hold an offset");
    Ok(format!(
        "{} {suffix}",
        _render_expression_sql(offset, true)?
    ))
}

/// py: `sql/expressions.py:851`
pub fn _validate_window_order_items(order_by: &[Arc<WindowOrderItemIR>]) -> SqlResultOf<()> {
    for item in order_by {
        if matches!(item.expression, ExpressionIR::WindowCallIR(_)) {
            return Err(value_error(
                "PostgreSQL window order contains an invalid expression",
            ));
        }
        if !item.direction_is_explicit && item.direction != OrderDirectionIR::Asc {
            return Err(value_error(
                "PostgreSQL omitted window order direction must resolve to ASC",
            ));
        }
    }
    Ok(())
}

/// py: `sql/expressions.py:876`
pub fn _render_window_order_item(item: &Arc<WindowOrderItemIR>) -> SqlResultOf<String> {
    order_key_sql(
        NullOrderDialect::PostgreSql,
        &item.expression,
        &_render_expression_sql(&item.expression, true)?,
        true,
        item.direction,
        item.nulls_first,
    )
}

/// py: `sql/expressions.py:882`
pub fn _render_aggregate_call(
    expression: &Arc<AggregateCallIR>,
    allow_grouped_aggregate: bool,
    defer_int_sum_result_cast: bool,
) -> SqlResultOf<String> {
    let function = expression.function.as_str();
    if function == "group_key" {
        // A GROUP BY key that a call reads (`relations::read_group_keys`).
        return _render_expression_sql(&expression.arguments[0], true);
    }
    if function == "one_zero" {
        // A Float of an output (`relations::one_zero`).
        let sql = _render_expression_sql(&expression.arguments[0], true)?;
        return Ok(format!("{sql}{FILE_ONE_ZERO}"));
    }
    let sql = if GROUPING_FLAG_FUNCTIONS.contains(&function) {
        let keys = (expression.arguments.iter().map(_render_group_key))
            .collect::<SqlResultOf<Vec<_>>>()?;
        let flags = format!("GROUPING({})", keys.join(", "));
        if function == "grouping" {
            format!("({flags} = 1)")
        } else {
            // GROUPING is an integer; Pietto's Int is bigint.
            format!("CAST({flags} AS bigint)")
        }
    } else if function == "string_agg" {
        _render_string_agg(expression)?
    } else if function == "count" {
        _render_count_aggregate(expression, allow_grouped_aggregate)?
    } else if function == "count_distinct" {
        _render_count_distinct_aggregate(expression)?
    } else if function == "count_distinct_tuple" {
        _render_count_distinct_tuple_aggregate(expression)?
    } else if lookup(_SPREAD_AGGREGATES, function).is_some() {
        _render_spread_aggregate(expression)?
    } else if lookup(FILTERED_AGGREGATE_ARITIES, function).is_some() {
        _render_filtered_aggregate(expression)?
    } else if GROUP_TEST_AGGREGATE_FUNCTIONS.contains(&function) {
        render_group_test(
            function,
            &_render_expression_sql(&expression.arguments[0], false)?,
        )
    } else if function == "median" || function == "quantile" {
        _render_quantile_aggregate(expression)?
    } else if ORDERED_VALUE_FUNCTIONS.contains(&function) {
        _render_ordered_value_aggregate(expression)?
    } else if let Some(function_name) = lookup(_EXTREMA_AGGREGATE_NAMES, function) {
        _render_extrema_aggregate(expression, function_name, allow_grouped_aggregate)?
    } else {
        let Some(function_name) = lookup(_NUMERIC_AGGREGATE_NAMES, function) else {
            return Err(value_error(format!(
                "Unsupported PostgreSQL aggregate call: {function}"
            )));
        };
        _render_numeric_aggregate(
            expression,
            function_name,
            allow_grouped_aggregate,
            defer_int_sum_result_cast,
        )?
    };
    if !aggregate_call_contract(
        function,
        &expression.arguments,
        &expression.value_type,
        &expression.order_by,
        allow_grouped_aggregate,
    ) {
        return Err(value_error(
            "PostgreSQL aggregate call violates its IR contract",
        ));
    }
    Ok(or_zero(
        sql,
        expression.or_zero,
        &expression.arguments,
        "0.0",
    ))
}

fn order_sql(expression: &AggregateCallIR, flip: bool) -> SqlResultOf<String> {
    let items = (expression.order_by.iter().map(|item| {
        let direction = match (item.direction, flip) {
            (OrderDirectionIR::Asc, false) | (OrderDirectionIR::Desc, true) => {
                OrderDirectionIR::Asc
            }
            _ => OrderDirectionIR::Desc,
        };
        order_key_sql(
            NullOrderDialect::PostgreSql,
            &item.expression,
            &_render_expression_sql(&item.expression, true)?,
            true,
            direction,
            item.nulls_first != flip,
        )
    }))
    .collect::<SqlResultOf<Vec<_>>>()?;
    Ok(items.join(", "))
}

/// py: `sql/expressions.py:942`
pub fn _render_string_agg(expression: &Arc<AggregateCallIR>) -> SqlResultOf<String> {
    if expression.arguments.len() != 2 {
        return Err(value_error(
            "PostgreSQL aggregate string_agg expects 2 argument(s)",
        ));
    }
    if expression.order_by.is_empty() {
        return Err(value_error(
            "PostgreSQL aggregate string_agg requires ORDER BY",
        ));
    }
    if !_has_builtin_type(&expression.value_type, "Text", NullabilityIR::Nullable) {
        return Err(value_error(
            "PostgreSQL aggregate string_agg expects Text nullable result",
        ));
    }
    let (value, delimiter) = (&expression.arguments[0], &expression.arguments[1]);
    if [value, delimiter]
        .iter()
        .any(|argument| _builtin_type_name(argument) != Some("Text"))
    {
        return Err(value_error(
            "PostgreSQL aggregate string_agg expects Text arguments",
        ));
    }
    let order_sql = order_sql(expression, false)?;
    Ok(format!(
        "string_agg({}, {} ORDER BY {order_sql})",
        _render_string_agg_text_argument(value)?,
        _render_string_agg_text_argument(delimiter)?
    ))
}

/// py: `sql/expressions.py:970`
pub fn _render_ordered_value_aggregate(expression: &Arc<AggregateCallIR>) -> SqlResultOf<String> {
    // ARRAY_AGG keeps a NULL value and is NULL for no row; its first element
    // is the value at the first row of the total order, which `last` reverses
    // by flipping every key and its place of NULL.
    let order_sql = order_sql(expression, expression.function == "last")?;
    let value = _render_expression_sql(&expression.arguments[0], true)?;
    Ok(format!("(ARRAY_AGG({value} ORDER BY {order_sql}))[1]"))
}

/// py: `sql/expressions.py:988`
pub fn _render_string_agg_text_argument(expression: &ExpressionIR) -> SqlResultOf<String> {
    if expression.is_null_literal() {
        return Ok("CAST(NULL AS text)".to_owned());
    }
    _render_expression_sql(expression, true)
}

/// py: `sql/expressions.py:994`
pub fn _render_count_aggregate(
    expression: &Arc<AggregateCallIR>,
    allow_grouped_aggregate: bool,
) -> SqlResultOf<String> {
    if !_has_builtin_type(&expression.value_type, "Int", NullabilityIR::NonNull) {
        return Err(value_error(
            "PostgreSQL aggregate count expects Int non-null result",
        ));
    }
    if expression.arguments.is_empty() {
        return Ok("COUNT(*)".to_owned());
    }
    if expression.arguments.len() != 1 {
        return Err(value_error(
            "PostgreSQL aggregate count expects 0 or 1 argument(s)",
        ));
    }
    let argument = &expression.arguments[0];
    if let ExpressionIR::FieldRefIR(reference) = argument
        && reference.field.is_some()
        && !(reference.value_type.canonical_kind == TypeKindIR::Builtin
            && reference.value_type.canonical_name != "Any")
    {
        return Err(value_error(
            "PostgreSQL aggregate count supports only concrete non-Any field arguments",
        ));
    }
    if !_is_count_argument_expression(argument, allow_grouped_aggregate) {
        return Err(value_error(
            "PostgreSQL aggregate count expects a direct field argument or approved field-bearing expression argument",
        ));
    }
    Ok(format!(
        "COUNT({})",
        _render_expression_sql(argument, true)?
    ))
}

/// py: `sql/expressions.py:1027`
pub fn _render_count_distinct_aggregate(expression: &Arc<AggregateCallIR>) -> SqlResultOf<String> {
    if !_has_builtin_type(&expression.value_type, "Int", NullabilityIR::NonNull) {
        return Err(value_error(
            "PostgreSQL aggregate count_distinct expects Int non-null result",
        ));
    }
    if expression.arguments.len() != 1 {
        return Err(value_error(
            "PostgreSQL aggregate count_distinct expects 1 argument(s)",
        ));
    }
    let argument = &expression.arguments[0];
    if let ExpressionIR::FieldRefIR(reference) = argument {
        if reference.field.is_none() {
            return Err(value_error(
                "PostgreSQL aggregate count_distinct expects a resolved field argument",
            ));
        }
        if reference.value_type.canonical_kind != TypeKindIR::Builtin
            || !_SUPPORTED_COUNT_DISTINCT_ARGUMENT_TYPES
                .contains(&reference.value_type.canonical_name.as_str())
        {
            return Err(value_error(
                "PostgreSQL aggregate count_distinct supports only Bool, Int, Float, Decimal, Text, Date, Timestamp, or UUID field arguments",
            ));
        }
    } else if !matches!(argument, ExpressionIR::ConditionalIR(_))
        && !_is_count_distinct_text_transform_argument(argument)
    {
        return Err(value_error(
            "PostgreSQL aggregate count_distinct expects a direct field or lower/trim Text transform argument",
        ));
    }
    Ok(format!(
        "COUNT(DISTINCT {})",
        _render_expression_sql(argument, true)?
    ))
}

/// py: `sql/expressions.py:1059`
pub fn _render_count_distinct_tuple_aggregate(
    expression: &Arc<AggregateCallIR>,
) -> SqlResultOf<String> {
    // A row with any NULL field counts nothing, as in MySQL COUNT(DISTINCT a,
    // b); PostgreSQL compares the anonymous records field by field.
    if !aggregate_call_contract(
        &expression.function,
        &expression.arguments,
        &expression.value_type,
        &[],
        false,
    ) {
        return Err(value_error(
            "PostgreSQL aggregate count_distinct_tuple violates its IR contract",
        ));
    }
    let fields = (expression
        .arguments
        .iter()
        .map(|argument| _render_expression_sql(argument, true)))
    .collect::<SqlResultOf<Vec<_>>>()?;
    let tests = fields
        .iter()
        .map(|field| format!("{field} IS NOT NULL"))
        .collect::<Vec<_>>()
        .join(" AND ");
    Ok(format!(
        "COUNT(DISTINCT CASE WHEN {tests} THEN ROW({}) END)",
        fields.join(", ")
    ))
}

/// py: `sql/expressions.py:1077`
pub fn _render_numeric_aggregate(
    expression: &Arc<AggregateCallIR>,
    function_name: &str,
    allow_grouped_aggregate: bool,
    defer_int_sum_result_cast: bool,
) -> SqlResultOf<String> {
    let function = expression.function.as_str();
    if expression.arguments.len() != 1 {
        return Err(value_error(format!(
            "PostgreSQL aggregate {function} expects 1 argument(s)"
        )));
    }
    let argument = &expression.arguments[0];
    if _builtin_type_name(argument) == Some("Duration") {
        let argument_sql = _render_expression_sql(argument, true)?;
        if function == "avg" {
            return Ok(postgres_durations::average(&argument_sql, ""));
        }
        let sum = format!("{function_name}({argument_sql})");
        return Ok(if defer_int_sum_result_cast {
            sum
        } else {
            postgres_durations::total(&sum)
        });
    }
    let Some(argument_type) = _numeric_aggregate_argument_type(argument, allow_grouped_aggregate)
    else {
        return Err(value_error(format!(
            "PostgreSQL aggregate {function} expects a field-only Int, Float, or Decimal expression argument"
        )));
    };
    let expected_result_type = if argument_type == "Decimal" {
        "Decimal"
    } else if function == "sum" && argument_type == "Int" {
        "Int"
    } else {
        "Float"
    };
    let result = &expression.value_type;
    if !_has_builtin_type(result, expected_result_type, NullabilityIR::Nullable)
        && !(function == "sum"
            && _has_builtin_type(result, expected_result_type, NullabilityIR::NonNull))
    {
        return Err(value_error(format!(
            "PostgreSQL aggregate {function} result type does not match approved logical shape"
        )));
    }
    let mut argument_sql = _render_expression_sql(argument, true)?;
    if function == "avg" && argument_type == "Int" {
        // PostgreSQL AVG of an integer is an exact decimal; Pietto says Float.
        argument_sql = format!("CAST({argument_sql} AS double precision)");
    }
    if function == "sum" && argument_type == "Int" {
        let sql = format!("{function_name}(CAST({argument_sql} AS pg_catalog.int8))");
        if !defer_int_sum_result_cast {
            return Ok(format!("CAST({sql} AS pg_catalog.int8)"));
        }
        return Ok(sql);
    }
    if argument_type == "Float" {
        return Ok(float_total(function, &argument_sql, ""));
    }
    Ok(format!("{function_name}({argument_sql})"))
}

/// Whether the SQL of an aggregate is a `float_total`.
pub(crate) fn totals_float(function: &str, arguments: &[ExpressionIR]) -> bool {
    matches!(function, "sum" | "avg")
        && arguments
            .first()
            .is_some_and(|argument| _builtin_type_name(argument) == Some("Float"))
}

/// A Float total: PostgreSQL keeps the sign of a sum of negative zeros, which `+ 0.0`
/// drops, and its AVG fails once a sum of squares passes the largest double. The zero is
/// added to each value, as a file cannot see the type of its column: SUM of a `real` adds in
/// `real`, which stops growing at 2^24 rows of 1, while `real + 0.0` is a double precision
/// value and `numeric + 0.0` stays exact.
// server fault: average-fails-by-its-squares
fn float_total(function: &str, argument: &str, over: &str) -> String {
    let sum = format!("SUM({argument} + 0.0){over}");
    if function == "sum" {
        return sum;
    }
    format!("{sum} / COUNT({argument}){over}")
}

/// py: `sql/expressions.py:1126`
pub fn _is_checked_int_sum(expression: &Arc<AggregateWindowCallIR>) -> bool {
    expression.function == "sum"
        && expression.arguments.len() == 1
        && _builtin_type_name(&expression.arguments[0]) == Some("Int")
}

/// py: `sql/expressions.py:1134`
pub fn _numeric_aggregate_argument_type(
    expression: &ExpressionIR,
    allow_grouped_aggregate: bool,
) -> Option<&str> {
    let (expression_type, has_field, has_literal) =
        _numeric_aggregate_argument_shape(expression, allow_grouped_aggregate);
    expression_type.filter(|_| has_field || !has_literal)
}

/// py: `sql/expressions.py:1149`: (builtin type, has resolved field, has number literal).
pub fn _numeric_aggregate_argument_shape(
    expression: &ExpressionIR,
    allow_grouped_aggregate: bool,
) -> (Option<&str>, bool, bool) {
    let none = (None, false, false);
    let Some(expression_type) = _builtin_type_name(expression) else {
        return none;
    };
    if !_SUPPORTED_NUMERIC_AGGREGATE_ARGUMENT_TYPES.contains(&expression_type) {
        return none;
    }
    match expression {
        ExpressionIR::FieldRefIR(reference) => {
            if reference.field.is_none() {
                return none;
            }
            (Some(expression_type), true, false)
        }
        ExpressionIR::AggregateCallIR(_) if allow_grouped_aggregate => {
            (Some(expression_type), true, false)
        }
        // The IR contract of the call checks each branch.
        ExpressionIR::ConditionalIR(_) if !allow_grouped_aggregate => {
            (Some(expression_type), true, false)
        }
        ExpressionIR::LiteralIR(literal) if literal_is(&literal.value, expression_type) => {
            (Some(expression_type), false, true)
        }
        // `Float(...)` of what a total reads.
        ExpressionIR::CastIR(cast) if expression_type == "Float" => {
            let (operand_type, has_field, has_literal) =
                _numeric_aggregate_argument_shape(&cast.value, allow_grouped_aggregate);
            if operand_type.is_none() {
                return none;
            }
            (Some(expression_type), has_field, has_literal)
        }
        ExpressionIR::UnaryIR(unary) => {
            if lookup(_UNARY_OPERATORS, &unary.operator).is_none() {
                return none;
            }
            let (operand_type, has_field, has_literal) =
                _numeric_aggregate_argument_shape(&unary.operand, allow_grouped_aggregate);
            if operand_type != Some(expression_type) {
                return none;
            }
            (Some(expression_type), has_field, has_literal)
        }
        ExpressionIR::BinaryIR(binary) => {
            if !["+", "-", "*"].contains(&binary.operator.as_str()) {
                return none;
            }
            let (left_type, left_field, left_literal) =
                _numeric_aggregate_argument_shape(&binary.left, allow_grouped_aggregate);
            let (right_type, right_field, right_literal) =
                _numeric_aggregate_argument_shape(&binary.right, allow_grouped_aggregate);
            let (Some(left_type), Some(right_type)) = (left_type, right_type) else {
                return none;
            };
            let merged = (
                Some(expression_type),
                left_field || right_field,
                left_literal || right_literal,
            );
            match expression_type {
                "Decimal" => {
                    let allowed = |name: &str| name == "Decimal" || name == "Int";
                    if !allowed(left_type)
                        || !allowed(right_type)
                        || (left_type != "Decimal" && right_type != "Decimal")
                    {
                        return none;
                    }
                    merged
                }
                "Int" => {
                    if left_type == "Int" && right_type == "Int" {
                        return merged;
                    }
                    none
                }
                "Float"
                    if [left_type, right_type]
                        .iter()
                        .all(|name| *name == "Int" || *name == "Float") =>
                {
                    merged
                }
                _ => none,
            }
        }
        _ => none,
    }
}

/// py: `sql/expressions.py:1229`
pub fn _is_count_distinct_text_transform_argument(expression: &ExpressionIR) -> bool {
    let ExpressionIR::CallIR(call) = expression else {
        return false;
    };
    if _builtin_type_name(expression) != Some("Text") {
        return false;
    }
    if !_COUNT_DISTINCT_TRANSFORM_NAMES.contains(&call.callee.as_str())
        || !has_callable_identity(call)
    {
        return false;
    }
    if call.arguments.len() != 1 {
        return false;
    }
    let argument = &call.arguments[0];
    if let ExpressionIR::FieldRefIR(reference) = argument {
        return reference.field.is_some() && _builtin_type_name(argument) == Some("Text");
    }
    _is_count_distinct_text_transform_argument(argument)
}

/// py: `sql/expressions.py:1247`
pub fn _is_count_argument_expression(
    expression: &ExpressionIR,
    allow_grouped_aggregate: bool,
) -> bool {
    let (is_valid, has_field) =
        _count_argument_expression_shape(expression, allow_grouped_aggregate);
    is_valid && has_field
}

/// py: `sql/expressions.py:1258`: (valid shape, has resolved field leaf).
pub fn _count_argument_expression_shape(
    expression: &ExpressionIR,
    allow_grouped_aggregate: bool,
) -> (bool, bool) {
    if matches!(_builtin_type_name(expression), None | Some("Any")) {
        return (false, false);
    }
    match expression {
        ExpressionIR::FieldRefIR(reference) => {
            (reference.field.is_some(), reference.field.is_some())
        }
        ExpressionIR::AggregateCallIR(_) if allow_grouped_aggregate => (true, true),
        // The IR contract of the call checks each branch.
        ExpressionIR::ConditionalIR(_) if !allow_grouped_aggregate => (true, true),
        ExpressionIR::LiteralIR(_) => (true, false),
        ExpressionIR::CastIR(cast) if _builtin_type_name(expression) == Some("Float") => {
            _count_argument_expression_shape(&cast.value, allow_grouped_aggregate)
        }
        ExpressionIR::UnaryIR(unary) => {
            if lookup(_UNARY_OPERATORS, &unary.operator).is_none() {
                return (false, false);
            }
            _count_argument_expression_shape(&unary.operand, allow_grouped_aggregate)
        }
        ExpressionIR::BinaryIR(binary) => {
            if !["+", "-", "*", "%", "and", "or"].contains(&binary.operator.as_str()) {
                return (false, false);
            }
            let (left_valid, left_field) =
                _count_argument_expression_shape(&binary.left, allow_grouped_aggregate);
            let (right_valid, right_field) =
                _count_argument_expression_shape(&binary.right, allow_grouped_aggregate);
            (left_valid && right_valid, left_field || right_field)
        }
        ExpressionIR::CallIR(call) => {
            if !_COUNT_EXPRESSION_CALL_NAMES.contains(&call.callee.as_str())
                || !has_callable_identity(call)
                || call.arguments.len() != 1
            {
                return (false, false);
            }
            _count_argument_expression_shape(&call.arguments[0], allow_grouped_aggregate)
        }
        _ => (false, false),
    }
}

/// py: `sql/expressions.py:1304`
pub fn _builtin_type_name(expression: &ExpressionIR) -> Option<&str> {
    let value_type = expression.value_type();
    if value_type.canonical_kind != TypeKindIR::Builtin {
        return None;
    }
    Some(value_type.canonical_name.as_str())
}

/// py: `sql/expressions.py:1310`
pub fn _render_extrema_aggregate(
    expression: &Arc<AggregateCallIR>,
    function_name: &str,
    allow_grouped_aggregate: bool,
) -> SqlResultOf<String> {
    let function = expression.function.as_str();
    if expression.arguments.len() != 1 {
        return Err(value_error(format!(
            "PostgreSQL aggregate {function} expects 1 argument(s)"
        )));
    }
    let argument = &expression.arguments[0];
    // An ordinary call also reads the value of a whole `let:` name written in
    // (PL.48 (3)), which its IR contract checks; a window reads a field.
    if allow_grouped_aggregate
        && !(matches!(argument, ExpressionIR::FieldRefIR(reference) if reference.field.is_some())
            || matches!(argument, ExpressionIR::AggregateCallIR(_)))
    {
        return Err(value_error(format!(
            "PostgreSQL aggregate {function} expects a direct field argument"
        )));
    }
    let argument_type = argument.value_type().canonical_name.as_str();
    if argument.value_type().canonical_kind != TypeKindIR::Builtin
        || !_SUPPORTED_EXTREMA_AGGREGATE_ARGUMENT_TYPES.contains(&argument_type)
    {
        return Err(value_error(format!(
            "PostgreSQL aggregate {function} supports only Int, Float, Decimal, Date, or Timestamp field arguments"
        )));
    }
    if !_has_builtin_type(
        &expression.value_type,
        argument_type,
        NullabilityIR::Nullable,
    ) {
        return Err(value_error(format!(
            "PostgreSQL aggregate {function} result type does not match approved logical shape"
        )));
    }
    if narrow_int(argument) == Some(NarrowInt::Literal) {
        // MIN and MAX of an integer are integer; Pietto's Int is bigint.
        return Ok(format!(
            "{function_name}(CAST({} AS bigint))",
            _render_expression_sql(argument, false)?
        ));
    }
    Ok(format!(
        "{function_name}({})",
        _render_expression_sql(argument, true)?
    ))
}

/// py: `sql/expressions.py:1359`: the variance aggregates and whether each takes the square root.
pub const _SPREAD_AGGREGATES: &[(&str, (&str, bool))] = &[
    ("stddev", ("VAR_SAMP", true)),
    ("variance", ("VAR_SAMP", false)),
    ("pvariance", ("VAR_POP", false)),
    ("pstdev", ("VAR_POP", true)),
];

fn contract_or(expression: &AggregateCallIR) -> SqlResultOf<()> {
    if !aggregate_call_contract(
        &expression.function,
        &expression.arguments,
        &expression.value_type,
        &[],
        false,
    ) {
        return Err(value_error(format!(
            "PostgreSQL aggregate {} violates its IR contract",
            expression.function
        )));
    }
    Ok(())
}

/// py: `sql/expressions.py:1367`
pub fn _render_spread_aggregate(expression: &Arc<AggregateCallIR>) -> SqlResultOf<String> {
    contract_or(expression)?;
    let (function_name, root) =
        lookup(_SPREAD_AGGREGATES, &expression.function).expect("a spread aggregate");
    let argument_sql = _render_expression_sql(&expression.arguments[0], true)?;
    let sql = format!("CAST({function_name}({argument_sql}) AS double precision)");
    Ok(if root { format!("SQRT({sql})") } else { sql })
}

/// py: `sql/expressions.py:1380`
pub fn _render_filtered_aggregate(expression: &Arc<AggregateCallIR>) -> SqlResultOf<String> {
    contract_or(expression)?;
    let (test, value) = expression
        .arguments
        .split_last()
        .expect("a filtered aggregate test");
    let test_sql = _render_expression_sql(test, false)?;
    let Some(value) = value.first() else {
        return Ok(format!("COUNT(CASE WHEN {test_sql} THEN 1 END)"));
    };
    let value_sql = _render_expression_sql(value, false)?;
    Ok(format!(
        "COALESCE(CAST(SUM(CASE WHEN {test_sql} THEN CAST({value_sql} AS pg_catalog.int8) END) AS pg_catalog.int8), 0)"
    ))
}

/// py: `sql/expressions.py:1402`
pub fn render_group_test(function: &str, test_sql: &str) -> String {
    if function == "group_any" {
        return format!("(COUNT(CASE WHEN {test_sql} THEN 1 END) > 0)");
    }
    format!("(COUNT(CASE WHEN {test_sql} THEN NULL ELSE 1 END) = 0)")
}

/// py: `sql/expressions.py:1412`
pub fn _render_quantile_aggregate(expression: &Arc<AggregateCallIR>) -> SqlResultOf<String> {
    contract_or(expression)?;
    let argument = &expression.arguments[0];
    let mut argument_sql = _render_expression_sql(argument, true)?;
    let fraction_sql = match expression.arguments.get(1) {
        Some(fraction) => _render_expression_sql(fraction, true)?,
        None => "0.5".to_owned(),
    };
    match _builtin_type_name(argument) {
        Some("Decimal") => {
            let places = quantile_places(&expression.arguments)
                .ok_or_else(|| value_error("PostgreSQL quantile of an unknown fraction"))?;
            let between = Between::Exact(places);
            return Ok(quantiles::postgres(
                between,
                &argument_sql,
                &fraction_sql,
                "",
            ));
        }
        Some("Int") => argument_sql = format!("CAST({argument_sql} AS double precision)"),
        _ => {}
    }
    Ok(format!(
        "PERCENTILE_CONT({fraction_sql}) WITHIN GROUP (ORDER BY {argument_sql})"
    ))
}

/// py: `sql/expressions.py:1432` (takes the expression's `value_type`).
pub fn _has_builtin_type(
    value_type: &TypeRefIR,
    canonical_name: &str,
    nullability: NullabilityIR,
) -> bool {
    value_type.canonical_kind == TypeKindIR::Builtin
        && value_type.canonical_name == canonical_name
        && value_type.nullability == nullability
}

/// A time as a second read of it stands: the calls in it that read a value twice have
/// no guards, which the first read holds, so nested calls do not multiply their SQL at each step.
/// A GROUP BY key stands whole (`relations::read_group_keys`). A shifted Date reads its date once and stands whole. PostgreSQL computes a call of literals
/// while it plans, so months that no result has wrap here instead of failing.
pub(crate) fn unguarded(expression: &ExpressionIR) -> SqlResultOf<String> {
    if let Some(sql) = postgres_durations::read_again(expression)? {
        return Ok(sql);
    }
    let timestamp = _builtin_type_name(expression) == Some("Timestamp");
    match expression {
        ExpressionIR::CallIR(call) if timestamp && call.callee == "add_months" => {
            let months = _render_expression_sql(&call.arguments[1], true)?;
            Ok(format!(
                "({} + make_interval(months => CAST({months} % 108000 AS integer)))",
                unguarded(&call.arguments[0])?
            ))
        }
        ExpressionIR::CallIR(call) if call.callee == "date_trunc" => {
            _render_date_trunc_call(call, false)
        }
        ExpressionIR::CallIR(call) if call.callee == "date_of" => {
            Ok(format!("CAST({} AS date)", unguarded(&call.arguments[0])?))
        }
        _ if expression.is_null_literal() => Ok(format!(
            "CAST(NULL AS {})",
            if timestamp { "timestamp" } else { "date" }
        )),
        _ => _render_expression_sql(expression, true),
    }
}

/// py: `sql/expressions.py:1444`
pub fn _render_call(expression: &Arc<CallIR>) -> SqlResultOf<String> {
    let callee = expression.callee.as_str();
    let arguments_ir = &expression.arguments;
    if !has_callable_identity(expression) {
        return Err(value_error(format!(
            "Unsupported PostgreSQL function identity: {callee}"
        )));
    }
    let parent = ExpressionIR::CallIR(expression.clone());
    let all_arguments: Vec<&ExpressionIR> = arguments_ir.iter().collect();
    match callee {
        "coalesce" => {
            if arguments_ir.len() < 2 {
                return Err(value_error(
                    "PostgreSQL function coalesce expects at least 2 argument(s)",
                ));
            }
            _refuse_text_null_beside_typed("coalesce", &all_arguments)?;
            let parts = (arguments_ir.iter().map(|argument| {
                Ok(_number_operand(
                    &parent,
                    argument,
                    _render_expression_sql(argument, true)?,
                ))
            }))
            .collect::<SqlResultOf<Vec<_>>>()?;
            return Ok(format!("COALESCE({})", parts.join(", ")));
        }
        "concat" => {
            if arguments_ir.len() < 2 {
                return Err(value_error(
                    "PostgreSQL function concat expects at least 2 argument(s)",
                ));
            }
            // PostgreSQL concat() skips NULL; `||` is NULL when any argument is.
            let parts = (arguments_ir.iter().map(|argument| {
                let sql = _render_expression_sql(argument, true)?;
                let value_type = argument.value_type();
                Ok(
                    if value_type.canonical_kind == TypeKindIR::Builtin
                        && value_type.canonical_name == "Text"
                    {
                        sql
                    } else {
                        format!("CAST({sql} AS text)")
                    },
                )
            }))
            .collect::<SqlResultOf<Vec<_>>>()?;
            return Ok(format!("({})", parts.join(" || ")));
        }
        "round" => return _render_round_call(expression),
        "date_trunc" => return _render_date_trunc_call(expression, true),
        "same_value" => {
            if arguments_ir.len() != 2 {
                return Err(value_error(
                    "PostgreSQL function same_value expects 2 argument(s)",
                ));
            }
            _refuse_text_null_beside_typed("same_value", &all_arguments)?;
            let operands = [&arguments_ir[0], &arguments_ir[1]];
            let left = compared_sql(operands[0], &operands)?;
            let right = compared_sql(operands[1], &operands)?;
            return Ok(format!("({left} IS NOT DISTINCT FROM {right})"));
        }
        "now" => {
            if !arguments_ir.is_empty() {
                return Err(value_error("PostgreSQL function now expects 0 argument(s)"));
            }
            // The statement's start as a UTC civil Timestamp in every session time zone.
            return Ok("(statement_timestamp() AT TIME ZONE 'UTC')".to_owned());
        }
        _ => {}
    }
    if let Some(sql) = postgres_durations::call(expression)? {
        return Ok(sql);
    }
    let Some(expected_arity) = lookup(_FUNCTION_ARITIES, callee) else {
        return Err(value_error(format!(
            "Unsupported PostgreSQL function call: {callee}"
        )));
    };
    if arguments_ir.len() as i64 != expected_arity {
        return Err(value_error(format!(
            "PostgreSQL function {callee} expects {expected_arity} argument(s)"
        )));
    }
    if _NON_TEXT_FUNCTIONS.contains(&callee) {
        _refuse_text_null_operand(&format!("function {callee}"), &all_arguments)?;
    }
    let arguments = arguments_ir
        .iter()
        .map(|argument| _render_expression_sql(argument, true))
        .collect::<SqlResultOf<Vec<_>>>()?;
    Ok(match callee {
        "abs"
            if _builtin_type_name(&parent) == Some("Int")
                && narrow_int(&arguments_ir[0]) == Some(NarrowInt::Input) =>
        {
            format!("abs(CAST({} AS bigint))", arguments[0])
        }
        // PostgreSQL computes the abs of a bare NULL in binary64.
        "abs" if arguments_ir[0].is_null_literal() => "abs(CAST(NULL AS numeric))".to_owned(),
        "matches" => format!("{} ~ {}", arguments[0], arguments[1]),
        "nullif" => {
            _refuse_text_null_beside_typed("nullif", &all_arguments)?;
            let first = _number_operand(&parent, &arguments_ir[0], arguments[0].clone());
            let second = _number_operand(&parent, &arguments_ir[1], arguments[1].clone());
            format!("NULLIF({first}, {second})")
        }
        "substr" => {
            if arguments_ir[1..]
                .iter()
                .filter_map(int_value)
                .any(|index| !(-(1i128 << 31)..=(1i128 << 31) - 1).contains(&index))
            {
                return Err(value_error(
                    "PostgreSQL substring index is outside signed int32 range",
                ));
            }
            format!(
                "substring({} FROM {} FOR {})",
                arguments[0], arguments[1], arguments[2]
            )
        }
        "replace" => format!(
            "replace({}, {}, {})",
            arguments[0], arguments[1], arguments[2]
        ),
        "contains" => format!("position({} IN {}) > 0", arguments[1], arguments[0]),
        "starts_with" => format!("left({0}, length({1})) = {1}", arguments[0], arguments[1]),
        "ends_with" => format!("right({0}, length({1})) = {1}", arguments[0], arguments[1]),
        "date_of" => format!("CAST({} AS date)", arguments[0]),
        "lpad" => {
            let (text, width, fill) = (&arguments[0], &arguments[1], &arguments[2]);
            _refuse_text_null_operand("function lpad", &[&arguments_ir[1]])?;
            if !one_character_text_literal(&arguments_ir[2]) {
                return Err(value_error(
                    "PostgreSQL function lpad needs a one-character Text literal fill",
                ));
            }
            if let Some(literal) = _signed_int_literal(&arguments_ir[1])
                && !(-(1i128 << 31)..=(1i128 << 31) - 1).contains(&literal)
            {
                return Err(value_error(
                    "PostgreSQL lpad width is outside signed int32 range",
                ));
            }
            // PostgreSQL lpad() truncates a longer text; Pietto's never does.
            render::fits(3 * text.len() + 2 * width.len(), over_limit)?;
            format!(
                "CASE WHEN length({text}) >= {width} THEN {text} ELSE lpad({text}, CAST({width} AS integer), {fill}) END"
            )
        }
        "add_months" => {
            let [timestamp, other] = [&arguments_ir[0], &parent]
                .map(|value| _builtin_type_name(value) == Some("Timestamp"));
            if timestamp != other {
                return Err(value_error(
                    "PostgreSQL function add_months has an invalid typed shape",
                ));
            }
            // A date plus months is a timestamp that PostgreSQL clamps to the end of a shorter month.
            // PostgreSQL merges the tables that a query reads, so a guard that read its date twice
            // would double at each table that shifts the one before. This one reads it once: 8000
            // years later, where no month that it can meet is before PostgreSQL's first, a date
            // outside the range moves to one of two days next to it, and NULLIF and COALESCE put
            // the failing cast in their place. A noon stands for NULL, which LEAST would skip. The
            // subquery holds only the text: PostgreSQL would compute a cast of a literal while it
            // plans, and one inside the subquery before its parallel workers start. A value that
            // costs over ten operators is computed after the sort of a LIMIT, for the rows that
            // it (or each parallel worker) keeps: `|| ''`, which only a failure runs, is the
            // guard's eleventh.
            let (date, months) = (&arguments[0], &arguments[1]);
            let date = match arguments_ir[0].is_null_literal() {
                true if timestamp => "CAST(NULL AS timestamp)",
                true => "CAST(NULL AS date)",
                false => date,
            };
            if timestamp {
                let again = unguarded(&arguments_ir[0])?;
                // The last timestamp moved back is no bound: it would refuse the last half
                // second of a shorter month. The result itself, which PostgreSQL has, is one.
                return Ok(format!(
                    "({date} + make_interval(months => CASE WHEN {months} NOT BETWEEN -107999 AND 107999 OR {again} + make_interval(months => CAST(GREATEST({months}, 0) AS integer)) NOT BETWEEN TIMESTAMP '1000-01-01' - make_interval(months => CAST(LEAST({months}, 0) AS integer)) AND TIMESTAMP '9999-12-31 23:59:59.499999' THEN CAST('{TIMESTAMP_OUT_OF_RANGE}' || substr(CAST({again} AS text) || CAST({months} AS text), 1, 0) AS integer) ELSE CAST({months} AS integer) END))"
                ));
            }
            format!(
                "(CAST(NULLIF(COALESCE(NULLIF(NULLIF(GREATEST(LEAST(COALESCE({date} + make_interval(years => 8000, months => CASE WHEN {months} NOT BETWEEN -108000 AND 108000 THEN 1200000 ELSE CAST({months} AS integer) END), TIMESTAMP '9000-01-01 12:00:00'), TIMESTAMP '18000-01-01'), TIMESTAMP '8999-12-31'), TIMESTAMP '18000-01-01'), TIMESTAMP '8999-12-31'), CAST((SELECT '{DATE_OUT_OF_RANGE}') || '' AS timestamp)), TIMESTAMP '9000-01-01 12:00:00') AS date) - 2921940)"
            )
        }
        "months_between" => {
            if arguments_ir.iter().any(ExpressionIR::is_null_literal) {
                return Ok("CAST(NULL AS bigint)".to_owned());
            }
            // The months between the two calendar months, less one where so many months put the
            // first value after the second. date_part() is exact here, and half the time of
            // EXTRACT, whose numeric arithmetic the statement does not need.
            let (a, b) = (&arguments[0], &arguments[1]);
            let (c, d) = (unguarded(&arguments_ir[0])?, unguarded(&arguments_ir[1])?);
            format!(
                "CAST(12 * (date_part('year', {b}) - date_part('year', {a})) + date_part('month', {d}) - date_part('month', {c}) - CASE WHEN {c} + make_interval(years => CAST(date_part('year', {d}) - date_part('year', {c}) AS integer), months => CAST(date_part('month', {d}) - date_part('month', {c}) AS integer)) > {d} THEN 1 ELSE 0 END AS bigint)"
            )
        }
        part if let Some((open, close)) = lookup(_DATE_PARTS, part) => {
            if arguments_ir[0].is_null_literal() {
                // PostgreSQL resolves no date_part() of an untyped NULL; the part is NULL.
                return Ok("CAST(NULL AS bigint)".to_owned());
            }
            format!("CAST({open}{}{close} AS bigint)", arguments[0])
        }
        // PostgreSQL sign() returns double precision or numeric; Pietto says Int.
        "sign" => format!("CAST(sign({}) AS bigint)", arguments[0]),
        // PostgreSQL length() returns integer; Pietto says Int.
        "len" => format!("CAST(length({}) AS bigint)", arguments[0]),
        _ => format!(
            "{}({})",
            lookup(_FUNCTION_NAMES, callee).expect("a named function"),
            arguments[0]
        ),
    })
}

/// py: `sql/expressions.py:1589`
pub fn _render_round_call(expression: &Arc<CallIR>) -> SqlResultOf<String> {
    let arguments = &expression.arguments;
    if !(1..=2).contains(&arguments.len()) {
        return Err(value_error(
            "PostgreSQL function round expects 1 or 2 argument(s)",
        ));
    }
    let value = &arguments[0];
    let value_kind = _builtin_type_name(value);
    let parent = ExpressionIR::CallIR(expression.clone());
    if !matches!(value_kind, Some("Decimal" | "Float")) || !_same_value_type(&parent, value) {
        return Err(value_error(
            "PostgreSQL function round has an invalid typed shape",
        ));
    }
    if value_kind == Some("Decimal") {
        let value_sql = _render_typed_null(value, "numeric")?;
        let Some(scale) = arguments.get(1) else {
            return Ok(format!("round({value_sql})"));
        };
        if !_approved_round_scale(scale) {
            return Err(value_error(
                "PostgreSQL function round scale must be an Int literal from -30 to 30",
            ));
        }
        return Ok(format!(
            "round({value_sql}, {})",
            _render_expression_sql(scale, true)?
        ));
    }
    if arguments.len() != 1 {
        return Err(value_error(
            "PostgreSQL function round(Float) expects 1 argument",
        ));
    }
    let value_sql = _render_typed_null(value, "double precision")?;
    render::fits(5 * value_sql.len(), over_limit)?;
    let trunc_sql = format!("trunc({value_sql})");
    let residual_sql = format!("({value_sql} - {trunc_sql})");
    Ok(format!(
        "CASE WHEN abs({residual_sql}) >= 0.5 THEN {trunc_sql} + CASE WHEN {value_sql} < 0 THEN -1.0 ELSE 1.0 END ELSE {trunc_sql} END"
    ))
}

/// py: `sql/expressions.py:1621`
pub fn _approved_round_scale(expression: &ExpressionIR) -> bool {
    if let Some(value) = int_value(expression)
        && _builtin_type_name(expression) == Some("Int")
    {
        return (-30..=30).contains(&value);
    }
    matches!(expression, ExpressionIR::UnaryIR(unary)
        if unary.operator == "-"
            && _builtin_type_name(expression) == Some("Int")
            && int_value(&unary.operand).is_some_and(|value| (0..=30).contains(&value))
            && _builtin_type_name(&unary.operand) == Some("Int"))
}

/// py: `sql/expressions.py:1639`
pub fn _same_value_type(left: &ExpressionIR, right: &ExpressionIR) -> bool {
    let (left, right) = (left.value_type(), right.value_type());
    left.canonical_kind == TypeKindIR::Builtin
        && right.canonical_kind == TypeKindIR::Builtin
        && left.canonical_name == right.canonical_name
        && left.nullability == right.nullability
}

/// py: `sql/expressions.py:1648`: the value of an Int literal under unary signs.
pub fn _signed_int_literal(expression: &ExpressionIR) -> Option<i128> {
    let mut sign = 1i128;
    let mut expression = expression;
    while let ExpressionIR::UnaryIR(unary) = expression {
        if unary.operator != "+" && unary.operator != "-" {
            break;
        }
        if unary.operator == "-" {
            sign = -sign;
        }
        expression = &unary.operand;
    }
    int_value(expression).map(|value| sign * value)
}

/// py: `sql/expressions.py:1661`
pub fn one_character_text_literal(expression: &ExpressionIR) -> bool {
    str_value(expression).is_some_and(|value| value.chars().count() == 1)
}

/// py: `sql/expressions.py:1672`
pub fn _render_typed_null(expression: &ExpressionIR, sql_type: &str) -> SqlResultOf<String> {
    if expression.is_null_literal() {
        return Ok(format!("CAST(NULL AS {sql_type})"));
    }
    _render_expression_sql(expression, true)
}

/// py: `sql/expressions.py:1678`. `guarded`: the call fails where its week starts before the
/// first date; else it is a second read of the value, as [`unguarded`] says.
pub fn _render_date_trunc_call(expression: &Arc<CallIR>, guarded: bool) -> SqlResultOf<String> {
    if expression.arguments.len() != 2 {
        return Err(value_error(
            "PostgreSQL function date_trunc expects 2 argument(s)",
        ));
    }
    let (unit, value) = (&expression.arguments[0], &expression.arguments[1]);
    let Some(unit_value) = str_value(unit).filter(|_| _builtin_type_name(unit) == Some("Text"))
    else {
        return Err(value_error(
            "PostgreSQL function date_trunc unit must be a Text literal",
        ));
    };
    let value_kind = _builtin_type_name(value);
    let parent = ExpressionIR::CallIR(expression.clone());
    if !matches!(value_kind, Some("Date" | "Timestamp")) || !_same_value_type(&parent, value) {
        return Err(value_error(
            "PostgreSQL function date_trunc has an invalid typed shape",
        ));
    }
    let mut units = vec!["year", "quarter", "month", "week", "day"];
    if value_kind == Some("Timestamp") {
        units.extend(["hour", "minute", "second"]);
    }
    if !units.contains(&unit_value) {
        return Err(value_error(
            "PostgreSQL function date_trunc unit is unsupported",
        ));
    }
    let unit_sql = _render_expression_sql(unit, true)?;
    let date = value_kind == Some("Date");
    let truncated = |value_sql: &str| {
        if date {
            format!("CAST(date_trunc({unit_sql}, CAST({value_sql} AS timestamp)) AS date)")
        } else {
            format!("date_trunc({unit_sql}, {value_sql})")
        }
    };
    if value.is_null_literal() {
        return Ok(if date {
            truncated("NULL")
        } else {
            truncated("CAST(NULL AS timestamp)")
        });
    }
    if !guarded {
        return Ok(truncated(&unguarded(value)?));
    }
    let value_sql = _render_expression_sql(value, true)?;
    if unit_value != "week" {
        return Ok(truncated(&value_sql));
    }
    // Only the week of 1000-01-01 starts before the first date.
    let (kind, failure) = if date {
        ("date", DATE_OUT_OF_RANGE)
    } else {
        ("timestamp", TIMESTAMP_OUT_OF_RANGE)
    };
    let again = unguarded(value)?;
    Ok(format!(
        "CASE WHEN {value_sql} < {} '1000-01-06' THEN CAST('{failure}' || substr(CAST({again} AS text), 1, 0) AS {kind}) ELSE {} END",
        kind.to_uppercase(),
        truncated(&again)
    ))
}

/// py: `sql/expressions.py:1711`
pub fn _supported_operator(
    supported: &[(&str, &'static str)],
    operator: &str,
    kind: &str,
) -> SqlResultOf<&'static str> {
    lookup(supported, operator).ok_or_else(|| {
        value_error(format!(
            "Unsupported PostgreSQL {kind} operator: {operator}"
        ))
    })
}
