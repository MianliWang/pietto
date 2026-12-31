//! Mirror of `pietto.sql.mysql_relations` (`src/pietto/sql/mysql_relations.py`, 1116 lines;
//! Pietto 191f0eed): MySQL rendering for minimal relation SELECT statements.
//!
//! The grouped, window-boundary, GROUP BY key, LIMIT and ORDER BY item checks are the
//! PostgreSQL module's with the MySQL target (`relations::validate_grouped_relation` and
//! siblings), as the two Python modules differ only in the target they name.

use std::cell::LazyCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::syntax_admission::EDGE_KEY;
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};
use pietto_ir::ir::model::{
    _field_refs, AggregateCallIR, AggregateWindowCallIR, ExpressionIR, FieldId, FieldRefIR,
    FileRelationsIR, JoinIR, JoinKindIR, NamedWindowDeclarationIR, NamedWindowLocalSpecIR,
    NullabilityIR, OrderDirectionIR, OrderItemIR, ProjectionIR, RelationIR, RelationInputIR,
    RelationInputRoleIR, RelationSourceIR, RowFieldIR, SetKindIR, SourceIR, SourceSpan,
    StaticValue, SymbolId, SymbolNamespace, TypeKindIR, WindowCallIR, WindowFrameBoundKindIR,
    WindowFrameUnitIR, WindowFunctionIdentityIR, WindowFunctionRoleIR, WindowOrderItemIR,
    WindowUseKindIR, quantile_places,
};
use pietto_semantic::_generated_names::generated_name;
use pietto_semantic::semantic::decimal_types::DecimalType;
use pietto_semantic::semantic::grouping_sets::{Chain, chains};
use pietto_semantic::semantic::model::DeclaredDigits;
use pietto_semantic::semantic::source_connectors::{FILE_SET, FILE_VALUES};

use crate::sql::decimals;
use crate::sql::expressions::{_builtin_type_name, _signed_int_literal};
use crate::sql::filter_guards::{
    has_outer_join, is_grouped, is_truth, keep_groups, reads_aggregates_alone,
};
use crate::sql::grouping_sets::{
    AND_THE_ROWS_OF, branches, is_flag, is_totalled, of_no_row, replace_key, rollup, set_column,
    set_name, told_apart, without_constant_keys, without_equal_keys,
};
use crate::sql::joins::{
    ConditionOf, JoinTarget, MYSQL, compared_existence, full_join_key, render_conjunction_sql,
    render_join_sql,
};
use crate::sql::latest_rows::{EVERY_EARLIER_ROW, LatestRows, hashed_rows, latest_stage};
use crate::sql::mysql_ctes::{
    Ctes, alone, coalesce, coalesced, map_expressions, map_fields, merges, null_without_row,
    nulls_apart, placeless,
};
use crate::sql::mysql_edges::{MORE_WINDOWS, Part};
use crate::sql::mysql_expressions::{
    _ir_nodes, _is_integer_division, _render_mysql_expression, BINARY_COLLATE, NOT_SHOWN, TESTED,
    authored, canonical_key, cast_type, gives_collated, has_canonical_key, held_digits, hold_alone,
    hold_numbers, hold_outer_join, hold_times, holds_order, holds_outer_join, int_literal, is_enum,
    is_mysql_double, is_text, output_sql, output_type, render_mysql_aggregate_window_call,
    render_mysql_expression, render_mysql_output, render_mysql_value, render_mysql_window_call,
    render_mysql_window_components, running_extreme, runs_again, runs_alone, sorted_extreme,
    text_columns, types_times, whole_partition, wide_integer, window_extreme, window_text,
    with_reader, with_select, without_plus,
};
use crate::sql::mysql_filters::reads_relation;
use crate::sql::mysql_lookups::{hidden_key, with_plain_keys};
use crate::sql::mysql_render::{
    MYSQL_ALIAS_MAX_CHARACTERS, MYSQL_IDENTIFIER_MAX_CHARACTERS, mysql_error, quote,
    quote_identifier, render_literal,
};
use crate::sql::null_order::{NullOrderDialect, order_key_test, settle_tested_keys};
use crate::sql::postgres::OUTPUT_LIMIT_BYTES;
use crate::sql::quantiles::{mysql_limit, mysql_refusal};
use crate::sql::relations::{
    _exists_reads, _qualify_outer_stage, _relation_dependencies, _relation_uses_qualified_fields,
    _validate_exists_targets, OuterStage, Relations, Sources, alias_cte_outputs, casefold,
    generated, has_untyped_result_predicate, hidden_table_read, int_type, is_key, is_window,
    one_zero, order_output_positions, qualify_alias_captured_order_fields, relation_expressions,
    render_group_key, render_limit, render_order_item, select_keyword, source_order, static_str,
    unnamed_output_read, validate_grouped_relation, validate_window_clause_boundaries,
};
use crate::sql::render::{SqlError, SqlErrorKind, SqlResultOf, dropped, from_py_error, hold};
use crate::sql::server_limits::{
    MAX_COPIES, MAX_NESTING, MAX_PARSED, MAX_WINDOWS, cuts, file_limits, parsed_again, size,
};
use crate::sql::sets::{
    in_place, is_indexed, is_operand, mysql_columns, mysql_having, mysql_rows, mysql_union,
};
use crate::sql::window_strategy::{
    NamedWindowLoweringDecision, NamedWindowLoweringStrategy, WindowTargetDialect,
    decide_named_window_lowering, named_use_of, window_spec_of,
};

/// py: `sql/mysql_relations.py:81`: MySQL's largest LIMIT, which keeps every row.
pub const _EVERY_ROW: &str = "\nLIMIT 18446744073709551615";

/// py: `sql/mysql_relations.py:84`: each emulated FULL JOIN repeats the inputs before it in
/// both UNION ALL branches, so the SQL doubles with each one.
pub const _MAX_FULL_JOINS: usize = 8;

/// The keys of a GROUP BY or an ORDER BY, in which MySQL makes no `any` a semijoin either.
pub(crate) const KEYS: JoinTarget = JoinTarget {
    render: &render_mysql_value,
    ..MYSQL
};

/// A relation output: its relation and name.
pub type OutputKey = (Arc<SymbolId>, String);

/// The identity of a relation that a CTE writes, `nullable`, `types_times`, `runs_alone`, `runs_again`,
/// whether its statement has an outer JOIN, whether it reads in an order, and `text_columns`.
type CteKey = (usize, bool, bool, bool, bool, bool, bool, u64);

/// py: `sql/mysql_relations.py:87`: what one MySQL emission decides once, for each statement
/// it renders.
#[derive(Debug, Default)]
pub struct MySqlEmission {
    /// Each relation rendered as a CTE, with its SQL or refusal and whether it refused;
    /// holding the relation keeps its identity unique.
    pub ctes: HashMap<CteKey, (Arc<RelationIR>, String, bool)>,
    /// The bytes of SQL in `ctes`, which no statement's count holds once it is refused.
    cached: usize,
    /// Whether the CTE being rendered is one of `Ctes::nullable`.
    pub nullable: bool,
    /// native: what MySQL makes of the CTEs.
    pub facts: Ctes,
    /// `joins.ASOF_BESIDE_FULL`, which `mysql_paired.emit_paired` sets for its emission.
    pub asof_beside_full: bool,
    /// The relation of which one chain of its several grouping sets is rendered, or one of the sets.
    of_sets: Option<Arc<SymbolId>>,
    /// Whether no SELECT stands around several MIN and MAX calls of one window (`last_of_ties`).
    pub flat: bool,
}

impl MySqlEmission {
    pub fn new(asof_beside_full: bool) -> Self {
        Self {
            asof_beside_full,
            ..Self::default()
        }
    }
}

/// `except ValueError as error: raise MySqlRenderError(str(error))`.
pub(crate) fn as_mysql(error: SqlError) -> SqlError {
    match error.kind {
        SqlErrorKind::ValueError | SqlErrorKind::IdentifierTooLongError => {
            mysql_error(error.message)
        }
        _ => error,
    }
}

/// native: MySQL 8.4.12 keeps a DECIMAL that it stores in at most 65 digits and clamps a larger
/// one without an error: the running total of a grouped SUM or AVG in its temporary table, a
/// window SUM, and a SUM that a CTE, a derived table or a UNION ALL holds. Fewer than 2^63 values
/// of at most 46 digits always sum within 65, so the SQL of `relation` and of the relations it
/// reads refuses a sum or an average of wider values, and of values that `value_digits` does not
/// count. A bare `Decimal` declares no digits and adds none, so a value that reads one keeps its
/// SQL (T14) unless the rest of it already passes the limit.
// server fault: decimal-total-cut-at-65-digits
pub fn refuse_clamped_sums(
    relation: &Arc<RelationIR>,
    relations: &Relations,
    declared: &DeclaredDigits,
) -> SqlResultOf<()> {
    let mut outputs = HashMap::new();
    let read = _relation_dependencies(relation, relations).map_err(as_mysql)?;
    for item in read.iter().chain([relation]) {
        for expression in source_order(relation_expressions(item)) {
            let (function, arguments, window) = match &expression {
                ExpressionIR::AggregateCallIR(call) => (&call.function, &call.arguments, false),
                ExpressionIR::AggregateWindowCallIR(call) => {
                    (&call.function, &call.arguments, true)
                }
                _ => continue,
            };
            let [argument] = arguments.as_slice() else {
                continue;
            };
            if !matches!(function.as_str(), "sum" | "avg")
                || _builtin_type_name(argument) != Some("Decimal")
            {
                continue;
            }
            let mut count =
                |value: &ExpressionIR| value_digits(value, declared, relations, &mut outputs);
            let counted = match argument {
                // A window over grouped rows adds up group totals, whose sum is one of rows.
                ExpressionIR::AggregateCallIR(inner)
                    if window && function == "sum" && inner.function == "sum" =>
                {
                    inner.arguments.first().map_or(Err(()), &mut count)
                }
                _ => count(argument),
            };
            let values = match counted {
                Ok((precision, ..)) if precision > 46 => {
                    format!("values of up to {precision} digits")
                }
                Ok(_) => continue,
                Err(()) => "values whose digits Pietto does not count".to_owned(),
            };
            let call = if function == "avg" { "an AVG" } else { "a SUM" };
            let way = match argument.value_type().digits.0 {
                Some(DecimalType { scale, .. }) => {
                    narrower_values(most_digits(function, scale), scale)
                }
                None => {
                    "declare the digits of each field that a value reads, Decimal(p, s)".to_owned()
                }
            };
            return Err(mysql_error(format!(
                "MySQL stores a Decimal sum in at most 65 digits and clamps a larger total without an error: {call} in its SQL adds {values}, and only values of at most 46 digits keep every total within 65; {way}"
            )));
        }
    }
    Ok(())
}

/// The most digits that a SUM or an AVG takes of values of `scale` decimal places.
pub(crate) fn most_digits(function: &str, scale: i64) -> i64 {
    // The average of values with more than 43 digits before the point has no room for its 12
    // decimal places (`decimals::mysql_limit`).
    if function == "avg" {
        (43 + scale).min(46)
    } else {
        46
    }
}

/// The way past a SUM or an AVG of values that are too wide.
pub(crate) fn narrower_values(precision: i64, scale: i64) -> String {
    format!(
        "select each value as Decimal(x, {precision}, {scale}) in an earlier query, which fails for one of more digits"
    )
}

/// Whether the SQL of `relation` has a window that adds up DOUBLE values (`MysqlNeeds::windows`).
pub fn adds_window_doubles(relation: &Arc<RelationIR>, relations: &Relations) -> SqlResultOf<bool> {
    let read = _relation_dependencies(relation, relations).map_err(as_mysql)?;
    Ok(read.iter().chain([relation]).any(|item| {
        source_order(relation_expressions(item)).any(|item| {
            matches!(&item, ExpressionIR::AggregateWindowCallIR(call)
                if matches!(call.function.as_str(), "sum" | "avg"))
                && _builtin_type_name(&item) == Some("Float")
        })
    }))
}

/// MySQL computes a Decimal `+`, `-` or `*` in nine words of nine digits, past which it loses
/// decimal places without an error, and holds at most 30 decimal places: it refuses a type with
/// more. A quotient, an average and a `round` have limits of their own (`exact_fraction`).
pub fn refuse_inexact_decimals(
    relation: &Arc<RelationIR>,
    relations: &Relations,
) -> SqlResultOf<()> {
    const ROUND: &str = "round an operand first, round(x, n), such as round(a * b, 12) * c";
    let read = _relation_dependencies(relation, relations).map_err(as_mysql)?;
    for item in read.iter().chain([relation]) {
        for expression in source_order(relation_expressions(item)) {
            if _builtin_type_name(&expression) != Some("Decimal") {
                continue;
            }
            let digits = expression.value_type().digits.0;
            let scale = digits.map_or(0, |digits| digits.scale);
            if scale > 30
                && let Some((form, way)) = match &expression {
                    ExpressionIR::BinaryIR(node) => {
                        matches!(node.operator.as_str(), "+" | "-" | "*")
                            .then(|| (format!("`{}`", node.operator), ROUND))
                    }
                    ExpressionIR::CastIR(_) => {
                        Some(("`Decimal(...)`".to_owned(), "write at most 30"))
                    }
                    ExpressionIR::CallIR(call) => (call.callee != "round").then(|| {
                        (
                            format!("`{}`", call.callee),
                            "round a value first, round(x, n)",
                        )
                    }),
                    ExpressionIR::ConditionalIR(_) => Some((
                        "conditional, `max` or `min`".to_owned(),
                        "round a value first, round(x, n)",
                    )),
                    _ => None,
                }
            {
                return Err(mysql_error(format!(
                    "MySQL holds at most 30 decimal places: this {form} needs {scale}; {way}"
                )));
            }
            let ExpressionIR::BinaryIR(node) = &expression else {
                continue;
            };
            let operator = &node.operator;
            if !matches!(operator.as_str(), "+" | "-" | "*") {
                continue;
            }
            let source_column = |value: &ExpressionIR| {
                matches!(value, ExpressionIR::FieldRefIR(read)
                    if (read.field.as_ref().and_then(|field| field.owner.as_ref()))
                        .is_some_and(|owner| !relations.contains_key(owner)))
            };
            let words = decimals::mysql_words(
                operator,
                &node.left,
                &node.right,
                decimals::operand,
                source_column,
            );
            if let Some(words @ 10..) = words {
                return Err(mysql_error(format!(
                    "MySQL computes Decimals in nine words of nine digits and loses decimal places without an error past them: this `{operator}` needs {words}; {ROUND}"
                )));
            }
        }
        // The type that the SQL gives an output of another form, such as a window.
        let outputs = (item.projections.iter()).filter_map(|item| output_type(&item.expression));
        if let Some(places @ 31..) = outputs.map(|digits| digits.scale).max() {
            return Err(mysql_error(format!(
                "MySQL holds at most 30 decimal places: a value of this relation has {places}"
            )));
        }
    }
    Ok(())
}

/// The digits that the fraction of a `median` or `quantile` adds to its value and that MySQL can
/// not hold (the 2026-12-21 decision Q4 in `docs/decisions.md`), at that fraction.
pub fn refuse_wide_quantiles(
    relation: &Arc<RelationIR>,
    relations: &Relations,
) -> SqlResultOf<Option<Arc<Diagnostic>>> {
    let read = _relation_dependencies(relation, relations).map_err(as_mysql)?;
    let calls = (read.iter().chain([relation]))
        .flat_map(|item| source_order(relation_expressions(item)))
        .filter_map(|item| unranked_quantile(&item).cloned());
    for call in calls {
        let (Some(value), Some(places)) =
            (call.arguments.first(), quantile_places(&call.arguments))
        else {
            continue;
        };
        let Some(digits) = value.value_type().digits.0 else {
            continue;
        };
        let Some(limit) = mysql_limit(digits, places) else {
            continue;
        };
        let fraction = call.arguments.get(1);
        let written = match fraction {
            Some(ExpressionIR::LiteralIR(fraction)) => Some(static_str(&fraction.value)),
            _ => None,
        };
        let span = fraction.map_or(&call.span, |fraction| fraction.span());
        return Ok(Some(Arc::new(Diagnostic {
            code: "PIE-S2104".to_owned(),
            severity: Severity::Error,
            message: format!(
                "Invalid arguments for aggregate {}: {}",
                call.function,
                mysql_refusal(written.as_deref(), places, digits, &limit)
            )
            .into(),
            location: Arc::new(SourceLocation {
                path: span.path.clone(),
                line: span.line,
                column: span.column,
                end_line: Some(span.end_line),
                end_column: Some(span.end_column),
            }),
            suggestion: None,
            fixes: Vec::new(),
            related: Vec::new(),
        })));
    }
    Ok(None)
}

/// The Ints in a value that MySQL may compute as a DECIMAL, which can pass 64 bits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum WideInts {
    None,
    /// Source columns: a view can hold one as a DECIMAL, a table as a BIGINT UNSIGNED.
    Columns,
    /// A `sum` of Ints.
    Sums,
}

/// What `value_digits` finds: (p, s) and the Ints that MySQL may compute as a DECIMAL; Err for a
/// value that it does not count.
pub(crate) type Counted = Result<(i64, i64, WideInts), ()>;

/// `value_digits` of an expression that is being written, whose columns `held_digits` holds.
pub(crate) fn digits_written(expression: &ExpressionIR) -> Counted {
    let (declared, relations) = (DeclaredDigits::new(), Relations::new());
    value_digits(expression, &declared, &relations, &mut HashMap::new())
}

/// `digits_written` of an output column, which has its Pietto type or fails, or has the digits
/// that `cast_type` gives it.
pub(crate) fn column_digits(expression: &ExpressionIR) -> Counted {
    let typed = decimals::output_type(expression);
    match typed.and_then(|typed| Some((typed, cast_type(expression, typed)?))) {
        Some((typed, cast)) if cast != typed => Ok((cast.precision, cast.scale, WideInts::Columns)),
        _ => held(typed, digits_written(expression)),
    }
}

/// native: an upper bound (p, s) of a Decimal or Int value, at most p - s integer digits at a
/// MySQL scale of at most s, by MySQL's own typing of each kind: a declared source field's, or
/// the bound of the expression that writes a relation's output (each counted once in
/// `outputs`, Err while it is counted). A bare `Decimal` field counts (0, 0), so the bound of a
/// value that reads one is a lower bound of MySQL's.
fn value_digits(
    expression: &ExpressionIR,
    declared: &DeclaredDigits,
    relations: &Relations,
    outputs: &mut HashMap<OutputKey, Counted>,
) -> Counted {
    if let Some(held) = held_digits(expression) {
        return held;
    }
    // Its SQL converts a rounded value to its type.
    if decimals::rounding(expression).is_some() {
        let digits = expression.value_type().digits.0.ok_or(())?;
        return Ok((digits.precision, digits.scale, WideInts::None));
    }
    let counted = operation_digits(expression, declared, relations, outputs);
    // Its SQL fails for a value that a checked type does not hold.
    held(decimals::checked(expression), counted)
}

/// `counted` in the type, if any, to which the SQL converts the value.
fn held(digits: Option<DecimalType>, counted: Counted) -> Counted {
    let Some(digits) = digits else {
        return counted;
    };
    let integer = digits.precision - digits.scale;
    let (integer, ints) = counted.map_or((integer, WideInts::None), |(precision, scale, ints)| {
        (integer.min(precision - scale), ints)
    });
    Ok((integer + digits.scale, digits.scale, ints))
}

/// The digits of a value by its operation, before a test of its type.
fn operation_digits(
    expression: &ExpressionIR,
    declared: &DeclaredDigits,
    relations: &Relations,
    outputs: &mut HashMap<OutputKey, Counted>,
) -> Counted {
    if decimals::between(expression).is_some() {
        let digits = expression.value_type().digits.0.ok_or(())?;
        return Ok((digits.precision, digits.scale, WideInts::None));
    }
    let mut count = |item: &ExpressionIR| value_digits(item, declared, relations, outputs);
    match expression {
        // A number with a dot, and `Decimal(x)` and `Decimal(x, p, s)`, which convert to their type.
        ExpressionIR::LiteralIR(_) | ExpressionIR::CastIR(_)
            if let Some(digits) = expression.value_type().digits.0
                && _builtin_type_name(expression) == Some("Decimal") =>
        {
            Ok((digits.precision, digits.scale, WideInts::None))
        }
        // `Decimal(x)` of a bare `Decimal` is `x`.
        ExpressionIR::CastIR(cast) if _builtin_type_name(expression) == Some("Decimal") => {
            count(&cast.value)
        }
        ExpressionIR::FieldRefIR(read) => {
            let field = read.field.as_ref().ok_or(())?;
            let owner = field.owner.as_ref().ok_or(())?;
            if let Some(found) = declared.get(&(owner.name.clone(), field.name.clone())) {
                return Ok((found.precision, found.scale, WideInts::None));
            }
            let set = || {
                let mut sets = relations.values().filter(|item| item.set.is_some());
                sets.find(|item| item.source.target == *owner)
                    .and_then(|item| mysql_columns(item))
            };
            let Some(relation) = relations.get(owner).cloned().or_else(set) else {
                // A source field that declares no digits, a bare `Decimal`.
                return match _builtin_type_name(expression) {
                    Some("Decimal") => Ok((0, 0, WideInts::None)),
                    _ => Err(()),
                };
            };
            let key = (owner.clone(), field.name.clone());
            if let Some(known) = outputs.get(&key) {
                return *known;
            }
            outputs.insert(key.clone(), Err(()));
            let output = (relation.projections.iter())
                .find(|item| item.name.as_deref() == Some(&field.name))
                .ok_or(())?;
            // The column of a computed Decimal is converted to its type.
            let found = held(
                decimals::output_type(&output.expression),
                value_digits(&output.expression, declared, relations, outputs),
            );
            outputs.insert(key, found);
            found
        }
        ExpressionIR::LiteralIR(literal) => match literal.value {
            StaticValue::Int(value) => Ok((
                value.unsigned_abs().to_string().len() as i64,
                0,
                WideInts::None,
            )),
            StaticValue::None => Ok((0, 0, WideInts::None)),
            _ => Err(()),
        },
        ExpressionIR::UnaryIR(unary)
            if matches!(unary.operator.as_str(), "+" | "-" | NOT_SHOWN) =>
        {
            count(&unary.operand)
        }
        ExpressionIR::UnaryIR(unary) if unary.operator == TESTED => {
            let digits = expression.value_type().digits.0.ok_or(())?;
            Ok((digits.precision, digits.scale, WideInts::None))
        }
        // MySQL's DIV gives a BIGINT or fails, whatever its operands: of a BIGINT UNSIGNED, which
        // a source column can be, one of up to 20 digits, but no more than its dividend has.
        ExpressionIR::BinaryIR(binary) if _is_integer_division(expression) => {
            let (dividend, divisor) = (count(&binary.left), count(&binary.right));
            let is_wide = |side| matches!(side, Ok((_, _, WideInts::Columns)));
            Ok(if is_wide(dividend) || is_wide(divisor) {
                let digits = dividend.map_or(20, |(precision, ..)| precision.min(20));
                (digits, 0, WideInts::Columns)
            } else {
                (19, 0, WideInts::None)
            })
        }
        // An operation on None is None.
        ExpressionIR::BinaryIR(binary)
            if binary.left.is_null_literal() || binary.right.is_null_literal() =>
        {
            Ok((0, 0, WideInts::None))
        }
        ExpressionIR::BinaryIR(binary) => {
            let ((p1, s1, i1), (p2, s2, i2)) = (count(&binary.left)?, count(&binary.right)?);
            let (scale, ints) = (s1.max(s2), i1.max(i2));
            let (precision, scale) = match binary.operator.as_str() {
                // Relations that each square a value double its digits; a bound far past every
                // limit stands for a larger one.
                "*" => {
                    let sum = |a: i64, b: i64| (a + b).min(1 << 60);
                    let scale = sum(s1, s2);
                    (sum(p1 - s1, p2 - s2) + scale, scale)
                }
                "+" | "-" => ((p1 - s1).max(p2 - s2) + 1 + scale, scale),
                // A remainder is below its divisor and at most its dividend (T8), so an Int sum,
                // a MySQL DECIMAL(41, 0), can give one of more than 19 digits.
                "%" => ((p1 - s1).min(p2 - s2) + scale, scale),
                _ => return Err(()),
            };
            // Of two BIGINTs MySQL gives a BIGINT or fails.
            let bigint = ints == WideInts::None && _builtin_type_name(expression) == Some("Int");
            let precision = if bigint { precision.min(19) } else { precision };
            Ok((precision, scale, ints))
        }
        ExpressionIR::ConditionalIR(branches) => {
            widest([&branches.when_true, &branches.when_false].map(count))
        }
        ExpressionIR::CallIR(call) => match (call.callee.as_str(), call.arguments.as_slice()) {
            ("coalesce", values) => widest(values.iter().map(count)),
            // An Int is written as a DECIMAL there, with a place if the Decimal beside it has one.
            ("nullif", [value, ..]) if _builtin_type_name(expression) == Some("Decimal") => {
                let places = expression
                    .value_type()
                    .digits
                    .0
                    .map_or(1, |digits| digits.scale);
                let (p, s, ints) = count(value)?;
                let scale = s.max(places.min(1));
                Ok((p - s + scale, scale, ints))
            }
            ("abs" | "nullif", [value, ..]) => count(value),
            ("total_seconds", _) => Ok((18, 6, WideInts::None)),
            ("round", [value, places @ ..]) => {
                let places = match places {
                    [] => 0,
                    [places] => _signed_int_literal(places)
                        .and_then(|places| i64::try_from(places).ok())
                        .ok_or(())?,
                    _ => return Err(()),
                };
                // Rounding to fewer places may carry into one more integer digit.
                let (p, s, ints) = count(value)?;
                Ok(if places >= s {
                    // One without places is written with one where the result has some.
                    let scale = s.max(places.min(1));
                    (p - s + scale, scale, ints)
                } else {
                    let places = places.max(0);
                    (p - s + 1 + places, places, ints)
                })
            }
            // Every other call of an Int, such as `len` or `year`, is a BIGINT or narrower.
            _ if _builtin_type_name(expression) == Some("Int") => Ok((19, 0, WideInts::None)),
            _ => Err(()),
        },
        ExpressionIR::WindowCallIR(call) => {
            match (call.identity.name.as_str(), &call.arguments[..]) {
                // The value, and the default of `lag` or `lead`.
                ("lag" | "lead", [value, rest @ ..]) => {
                    widest([Some(value), rest.get(1)].into_iter().flatten().map(count))
                }
                ("first_value" | "last_value" | "nth_value", [value, ..]) => count(value),
                // A rank or bucket is cast to a BIGINT.
                _ if _builtin_type_name(expression) == Some("Int") => Ok((19, 0, WideInts::None)),
                _ => Err(()),
            }
        }
        ExpressionIR::AggregateCallIR(_) | ExpressionIR::AggregateWindowCallIR(_) => {
            let (function, arguments) = match expression {
                ExpressionIR::AggregateCallIR(call) => (&call.function, &call.arguments),
                ExpressionIR::AggregateWindowCallIR(call) => (&call.function, &call.arguments),
                _ => return Err(()),
            };
            // A COUNT is a BIGINT: also `count_distinct(a, b)` and `sum(1 for o in group if t)`.
            if matches!(
                function.as_str(),
                "count" | "count_distinct" | "count_distinct_tuple" | "filtered_count"
            ) {
                return Ok((19, 0, WideInts::None));
            }
            let [argument] = arguments.as_slice() else {
                return Err(());
            };
            let (p, s, ints) = count(argument)?;
            match function.as_str() {
                // Fewer than 2^63 rows add at most 19 digits. A SUM of Ints is a DECIMAL.
                "sum" => Ok((p + 19, s, WideInts::Sums)),
                "min" | "max" | "group_key" => Ok((p, s, ints)),
                // shortcut: the scale of MySQL's own AVG of a bare Decimal at the default
                // div_precision_increment of 4; a session with a larger one can clamp a sum of
                // such averages, as docs/language.md says, until every Decimal declares its digits.
                "avg" => Ok((p + 4, s + 4, WideInts::None)),
                _ => Err(()),
            }
        }
        _ => Err(()),
    }
}

/// MySQL types a CASE, a COALESCE and the value and default of a LAG or LEAD by the most integer
/// digits and the largest scale of their values; a None adds neither.
fn widest(values: impl IntoIterator<Item = Counted>) -> Counted {
    let (mut digits, mut scale, mut ints) = (0, 0, WideInts::None);
    for value in values {
        let (p, s, wide) = value?;
        ints = ints.max(wide);
        digits = digits.max(p - s);
        scale = scale.max(s);
    }
    Ok((digits + scale, scale, ints))
}

/// The statement of `relation`, written again from `facts`.
fn render_again(
    relation: &Arc<RelationIR>,
    sources: &Sources,
    relations: &Relations,
    emission: &mut MySqlEmission,
    facts: Ctes,
) -> SqlResultOf<String> {
    let mut again = MySqlEmission::new(emission.asof_beside_full);
    again.flat = emission.flat;
    again.facts = facts;
    again.facts.declared = emission.facts.declared.clone();
    dropped(|| render_mysql_relation(relation, sources, relations, &mut again, true, None))
}

/// `render_cut`. Each SELECT of `last_of_ties` nests the statement deeper and is copied with its
/// relation: where MySQL takes the statement only without them, it is written so.
pub fn render_mysql_statement(
    relation: &Arc<RelationIR>,
    sources: &Sources,
    relations: &Relations,
    emission: &mut MySqlEmission,
) -> SqlResultOf<String> {
    let sql = render_cut(relation, sources, relations, emission)?;
    let fits = |sql: &String| file_limits(sql.as_bytes(), true) == (None, false);
    if !sql.contains(TIES) || fits(&sql) {
        return Ok(sql);
    }
    let mut again = MySqlEmission::new(emission.asof_beside_full);
    again.flat = true;
    again.facts.declared = emission.facts.declared.clone();
    let flat = dropped(|| render_cut(relation, sources, relations, &mut again));
    Ok(flat.ok().filter(fits).unwrap_or(sql))
}

/// `render_mysql_relation` with the relations that it reads, stored where MySQL would merge too
/// much into one SELECT (`server_limits::cuts`).
fn render_cut(
    relation: &Arc<RelationIR>,
    sources: &Sources,
    relations: &Relations,
    emission: &mut MySqlEmission,
) -> SqlResultOf<String> {
    let dependencies = _relation_dependencies(relation, relations).map_err(as_mysql)?;
    hold_alone(alone(relation, &dependencies));
    // A statement that was refused in one of its CTEs leaves that CTE's flag.
    emission.nullable = false;
    let mut sql = render_mysql_relation(relation, sources, relations, emission, true, None)?;
    let asof: Vec<_> = (dependencies.iter().chain([relation]))
        .filter(|item| item.joins.iter().any(|join| join.latest.is_some()))
        .collect();
    // How many more asof JOINs have to find their latest rows in the ON, where MySQL cannot take the
    // SELECTs of all: that nests three fewer than a window, and one fewer than a derived table
    // without one.
    let excess = |sql: &str, without: usize| {
        let size = size(sql.as_bytes(), true);
        let fewer = if sql.contains(EVERY_EARLIER_ROW) {
            3
        } else {
            1
        };
        match size.nesting.saturating_sub(MAX_NESTING) {
            0 if size.copies <= MAX_COPIES => 0,
            0 => without.max(1),
            over => over.div_ceil(fewer),
        }
    };
    let (mut forms, mut without) = (HashMap::new(), 0);
    let mut more = if asof.is_empty() { 0 } else { excess(&sql, 0) };
    // The bound of each window doubles the reads of a chain. No form has fewer than a window
    // without one, so past that only the other limits count.
    if !asof.is_empty() && parsed_again(sql.as_bytes()) > MAX_PARSED {
        more = more.max(1);
    }
    while more > 0 {
        // The first ones do, as the others read those.
        let form = |at| {
            if at < without {
                LatestRows::InOn
            } else {
                LatestRows::WholeWindow
            }
        };
        let latest: HashMap<_, _> = (asof.iter().enumerate())
            .map(|(at, item)| (item.symbol.clone(), form(at)))
            .collect();
        let facts = Ctes::keeping(HashSet::new(), latest.clone());
        let written = render_again(relation, sources, relations, emission, facts);
        more = (written.as_ref()).map_or(without.max(1), |sql| excess(sql, without));
        match written {
            Ok(written) if more == 0 => (sql, forms) = (written, latest),
            _ => {
                if without == asof.len() {
                    break;
                }
                without = asof.len().min(without + more);
            }
        }
    }
    let whole = LazyCell::new(|| stored_whole(dependencies.iter(), sources));
    // The SQL of an operand stands in that of its set, and is no CTE.
    let ctes: Vec<usize> = (dependencies.iter().enumerate())
        .filter(|(_, item)| !is_operand(&item.symbol))
        .map(|(at, _)| at)
        .collect();
    let cte = |at: usize| ctes.get(at).copied();
    let mut kept = HashSet::new();
    loop {
        let whole = |at, _| cte(at).and_then(|at| whole.get(at)) == Some(&true);
        let stored = cuts(sql.as_bytes(), true, false, whole, |_| false).stored;
        let before = kept.len();
        let stored = stored.iter().filter_map(|at| dependencies.get(cte(*at)?));
        kept.extend(stored.map(|item| item.symbol.clone()));
        if kept.len() == before {
            return Ok(sql);
        }
        let facts = Ctes::keeping(kept.clone(), forms.clone());
        let Ok(cut) = render_again(relation, sources, relations, emission, facts) else {
            // What it stores can pass a limit that the statement held.
            return Ok(sql);
        };
        sql = cut;
    }
}

/// Whether MySQL stores every output of a relation as its reader would compute it, for each of
/// `dependencies`, where a relation follows those that it reads. It does not store the DECIMAL that
/// its own `/` makes with all the digits that it computes, and a stored Text of literals alone no
/// longer yields to the collation of a column beside it. Other types than these stay as they are.
pub(super) fn stored_whole<'a>(
    dependencies: impl Iterator<Item = &'a Arc<RelationIR>>,
    sources: &Sources,
) -> Vec<bool> {
    let mut whole: HashSet<OutputKey> = HashSet::new();
    let each = dependencies.map(|relation| {
        let mut all = true;
        for item in &relation.projections {
            let Some(name) = item.name.as_deref() else {
                continue;
            };
            let read = |field: &ExpressionIR| {
                output_key(field)
                    .is_some_and(|key| sources.contains_key(&key.0) || whole.contains(&key))
            };
            let value = &item.expression;
            let kept = match _builtin_type_name(value) {
                _ if is_field(value) => read(value),
                Some("Int" | "Bool" | "Date" | "Timestamp" | "Instant" | "Duration" | "Float") => {
                    true
                }
                Some("Text") => collated(value, &read),
                Some("Decimal") => _ir_nodes(vec![value.clone()])
                    .iter()
                    .all(|part| match part {
                        ExpressionIR::BinaryIR(binary) => {
                            binary.operator != "/" || decimals::rounding(part).is_some()
                        }
                        _ => {
                            !is_field(part)
                                || _builtin_type_name(part) != Some("Decimal")
                                || read(part)
                        }
                    }),
                _ => false,
            };
            if kept {
                whole.insert((relation.symbol.clone(), name.to_owned()));
            }
            all &= kept;
        }
        all
    });
    each.collect()
}

/// The relation or source whose output a field reads, and the output's name.
fn output_key(field: &ExpressionIR) -> Option<OutputKey> {
    let (owner, name) = match field {
        ExpressionIR::AnyFieldIR(field) => (Some(field.relation.clone()), &field.name),
        ExpressionIR::FieldRefIR(field) => {
            let owner = field.field.as_ref().and_then(|field| field.owner.clone());
            (owner, &field.name)
        }
        _ => return None,
    };
    Some((owner?, name.to_string()))
}

fn is_field(value: &ExpressionIR) -> bool {
    matches!(
        value,
        ExpressionIR::FieldRefIR(_) | ExpressionIR::AnyFieldIR(_)
    )
}

/// Whether a Text has the collation of a column among its values.
fn collated(value: &ExpressionIR, read: &impl Fn(&ExpressionIR) -> bool) -> bool {
    match value {
        ExpressionIR::ConditionalIR(node) => {
            collated(&node.when_true, read) || collated(&node.when_false, read)
        }
        ExpressionIR::CallIR(call) => {
            let values = if call.callee == "nullif" {
                1
            } else {
                usize::MAX
            };
            (call.arguments.iter().take(values)).any(|part| collated(part, read))
        }
        field if is_field(field) => _builtin_type_name(field) == Some("Text") && read(field),
        _ => false,
    }
}

/// py: `sql/mysql_relations.py:99`: a minimal relation, defining the relations it reads as
/// CTEs. `_derived` is the SQL of the derived table that a FULL JOIN emulation reads in place
/// of the relation's first input.
pub fn render_mysql_relation(
    relation: &Arc<RelationIR>,
    sources: &Sources,
    relations: &Relations,
    emission: &mut MySqlEmission,
    _include_dependencies: bool,
    _derived: Option<&str>,
) -> SqlResultOf<String> {
    // Its JOINs stand in the SELECT written here, and what follows a FULL JOIN in one of its own.
    let single = relation.joins.is_empty() && runs_alone(&relation.name);
    let render = || {
        relation_sql(
            relation,
            sources,
            relations,
            emission,
            _include_dependencies,
            _derived,
        )
    };
    with_reader(&relation.name, || {
        with_select(single, !relation.group_keys.is_empty(), render)
    })
}

fn relation_sql(
    relation: &Arc<RelationIR>,
    sources: &Sources,
    relations: &Relations,
    emission: &mut MySqlEmission,
    _include_dependencies: bool,
    _derived: Option<&str>,
) -> SqlResultOf<String> {
    // From the whole relation: a QUALIFY outer stage keeps its `any` reads.
    let mut dependencies = Vec::new();
    let mut written = relation.clone();
    if _include_dependencies {
        let found = _relation_dependencies(relation, relations).map_err(as_mysql)?;
        let statement: Vec<_> = found.iter().chain([relation]).collect();
        hold_times(&statement);
        hold_outer_join(false);
        match emission.facts.statement(&statement, sources, relations) {
            Ok(relations) => dependencies = relations,
            Err(facts) => return render_again(relation, sources, relations, emission, *facts),
        }
        hold_outer_join(has_outer_join(&dependencies));
        written = dependencies.pop().unwrap_or(written);
    }
    if let Some(sql) = mysql_union(&written, !_include_dependencies)? {
        return _with_dependencies(&sql, &written, &dependencies, sources, relations, emission);
    }
    let relation = &settle_tested_keys(NullOrderDialect::MySql, &written);
    _validate_exists_targets(relation, sources, relations).map_err(as_mysql)?;
    if relation.qualify.is_some() {
        let sql = _render_mysql_qualify_relation(relation, sources, relations, _derived, emission)?;
        return _with_dependencies(&sql, relation, &dependencies, sources, relations, emission);
    }
    let relation = &order_by_shown_text(relation);
    let ties = if _derived.is_none() && !emission.flat {
        last_of_ties(relation)?
    } else {
        None
    };
    let mut unordered = None;
    if _derived.is_none()
        && (needs_outer_order(relation) || ties.is_some() && !relation.order_by.is_empty())
    {
        if _include_dependencies || relation.limit.is_some() {
            let sql = render_outer_order(relation, sources, relations, emission, false)?;
            return _with_dependencies(&sql, relation, &dependencies, sources, relations, emission);
        }
        // The order of a CTE without a LIMIT orders no reader: its keys stay plain.
        let mut plain = (**relation).clone();
        (plain.order_by).retain(|item| !is_text(&item.expression) && !is_enum(&item.expression));
        for item in &mut plain.order_by {
            Arc::make_mut(item).nulls_first = item.direction == OrderDirectionIR::Asc;
        }
        unordered = Some(Arc::new(plain));
    }
    let relation = unordered.as_ref().unwrap_or(relation);
    if let Some(LastOfTies { inner, open, close }) = ties {
        let inner = render_mysql_relation(&inner, sources, relations, emission, false, None)?;
        let sql = open + &inner + &close;
        return _with_dependencies(&sql, relation, &dependencies, sources, relations, emission);
    }
    // MySQL may read DISTINCT rows in the order of an index, drop the equal ones in a temporary table
    // and sort no more; once that table is on disk (`tmp_table_size`, 16 MiB) it gives them in the
    // order of its own key (8.4.13.1, b-mydist/REPORT.md). A view with a JOIN is enough for it. An
    // outer SELECT sorts them. MySQL always sorts the groups of a GROUP BY too, but reads every row
    // for them, where a DISTINCT can skip through an index; only rows with a key have none to skip.
    // server fault: distinct-rows-in-the-order-of-a-table
    let sorted = _include_dependencies
        && relation.distinct.is_some()
        && relation.group_keys.is_empty()
        && !relation.order_by.is_empty();
    let mut groups = None;
    if sorted {
        let mut whole = (**relation).clone();
        for item in &mut whole.order_by {
            if let Some(output) = ordered_output(relation, &item.expression) {
                Arc::make_mut(item).expression = output;
            }
        }
        if whole.limit.is_some() || !emission.facts.keyed_rows(relation) {
            let whole = Arc::new(whole);
            let sql = render_outer_order(&whole, sources, relations, emission, true)?;
            return _with_dependencies(&sql, relation, &dependencies, sources, relations, emission);
        }
        // Those that the rows are sorted by first, so that MySQL still groups along an index that
        // begins with them.
        let order = whole.order_by.iter().map(|item| &item.expression);
        let outputs = whole.projections.iter().map(|item| &item.expression);
        let mut keys: Vec<ExpressionIR> = Vec::new();
        for key in order.chain(outputs) {
            if !keys.contains(key) {
                keys.push(key.clone());
            }
        }
        whole.group_keys = keys;
        groups = Some(Arc::new(whole));
    }
    let relation = groups.as_ref().unwrap_or(relation);
    if !relation.joins.is_empty() && _derived.is_none() {
        _refuse_join_aliases(relation)?;
    }
    let of_sets = emission.of_sets.as_ref() == Some(&relation.symbol);
    // The place of the key that each output is, before the passes below write how it is read.
    let set_keys: Vec<Option<usize>> = (relation.projections.iter())
        .map(|item| {
            let mut keys = relation.group_keys.iter().filter(|_| of_sets);
            keys.position(|key| is_key(key, &item.expression))
        })
        .collect();
    if !relation.grouping_sets.is_empty() && !of_sets {
        let sql = render_grouping_sets(relation, sources, relations, emission)?;
        return _with_dependencies(&sql, relation, &dependencies, sources, relations, emission);
    }
    // Before a derived table below takes the columns that a witness names.
    let asked = (emission.nullable && _derived.is_none()).then(|| {
        let mut asked = (**relation).clone();
        for output in &mut asked.projections {
            let witness = (emission.facts).witness(&relation.symbol, output.name.as_ref());
            let expression = null_without_row(&output.expression, witness);
            Arc::make_mut(output).expression = expression;
        }
        Arc::new(asked)
    });
    let relation = asked.as_ref().unwrap_or(relation);
    let full = relation
        .joins
        .iter()
        .position(|join| join.kind == JoinKindIR::Full);
    if full.is_some() && _derived.is_none() {
        // PostgreSQL's checks of each FULL JOIN, in JOIN order, come before the refusals of
        // the emulation.
        let inputs = _join_inputs(relation, sources, relations, None)?;
        dropped(|| {
            render_join_sql(
                relation,
                &inputs,
                &MYSQL,
                Some(JoinKindIR::Left),
                emission.asof_beside_full,
                false,
            )
        })?;
        if relation
            .joins
            .iter()
            .filter(|join| join.kind == JoinKindIR::Full)
            .count()
            > _MAX_FULL_JOINS
        {
            return Err(mysql_error(format!(
                "MySQL emulates at most {_MAX_FULL_JOINS} FULL JOINs in one relation, as each repeats the inputs before it"
            )));
        }
    }
    if let Some(chain) = emission.facts.chain(relation)
        && full.is_none_or(|full| chain <= full)
    {
        let render = if relation.joins[chain].latest.is_some() {
            render_mysql_latest
        } else {
            render_mysql_chain
        };
        let sql = render(relation, chain, sources, relations, _derived, emission)?;
        return _with_dependencies(&sql, relation, &dependencies, sources, relations, emission);
    }
    if let Some(full) = full {
        let full = &relation.joins[full];
        let sql =
            _render_mysql_full_relation(relation, full, sources, relations, _derived, emission)?;
        return _with_dependencies(&sql, relation, &dependencies, sources, relations, emission);
    }
    if has_quantile(relation) {
        let sql = render_mysql_ranked(relation, sources, relations, _derived, emission)?;
        return _with_dependencies(&sql, relation, &dependencies, sources, relations, emission);
    }
    quote(&relation.name, "relation identifier")?;
    if relation.set.is_some()
        && let Some((first, second)) = _caseless_duplicate_outputs(relation)
    {
        return Err(mysql_error(format!(
            "The columns {first} and {second} of a set operation have names that MySQL compares without case; rename one of them"
        )));
    }
    let (input_sql, input_reference) = match _derived {
        None => _relation_input_sql(&relation.source.target, sources, relations)?,
        Some(derived) => (format!("(\n{derived}\n)"), relation.source.name.clone()),
    };
    let (join_lines, mut conjuncts) = if relation.joins.is_empty() {
        (Vec::new(), Vec::new())
    } else {
        render_join_sql(
            relation,
            &_join_inputs(relation, sources, relations, _derived)?,
            &MYSQL,
            None,
            emission.asof_beside_full,
            emission.nullable,
        )?
    };
    if relation.projections.is_empty() {
        return Err(mysql_error("MySQL relation emission requires projections"));
    }
    if has_untyped_result_predicate(relation) {
        return Err(mysql_error(
            "MySQL result predicate requires a known Bool type",
        ));
    }
    // The one group of no key can have the test of its reader (`filter_stored`).
    if relation.result_predicate.is_some()
        && relation.group_keys.is_empty()
        && !(is_grouped(relation) && reads_aggregates_alone(relation))
    {
        return Err(mysql_error("MySQL result predicate requires GROUP BY"));
    }
    validate_window_clause_boundaries(relation, &MYSQL)?;
    let grouped = !relation.group_keys.is_empty();
    // The keys of a DISTINCT are `mysql_ctes`'s own.
    if grouped && relation.distinct.is_none() {
        validate_grouped_relation(&with_plain_keys(&authored(relation)), &MYSQL)?;
    }
    let mut relation = read_group_keys(&keep_groups(relation), emission);
    let named_decision = decide_named_window_lowering(&relation, WindowTargetDialect::Mysql)?;
    if let Some(decision) = &named_decision
        && decision.strategy == NamedWindowLoweringStrategy::NotLowerable
    {
        return Err(mysql_error(decision.reason.clone().unwrap_or_default()));
    }
    let mut alias = None;
    if relation.joins.is_empty() {
        // A qualified field already aliases the input with its Pietto name; else a captured
        // key is qualified with the table's own name and FROM is kept. A derived table always
        // takes its alias.
        alias = (_derived.is_some() || _relation_uses_qualified_fields(&relation))
            .then(|| relation.source.name.clone());
        let qualifier = match &alias {
            Some(alias) if !alias.is_empty() => alias.clone(),
            _ => input_reference.clone(),
        };
        relation = qualify_alias_captured_order_fields(&relation, &qualifier, true)?;
    }
    let rollup = !relation.grouping_sets.is_empty();
    let positions = order_output_positions(&relation, true);
    let mut windows = SharedWindows::new(&relation, named_decision.as_deref());
    // Only a final projection without a temporary table can return a wider native DECIMAL.
    let direct = _include_dependencies
        && !grouped
        && relation.distinct.is_none()
        && relation.joins.is_empty()
        && windows.calls.is_empty();
    // Only repeated windows can get a name. Release the rest before building
    // the projection list, which can itself approach the statement limit.
    windows
        .calls
        .retain(|window, calls| *calls > 1 && !window.0.starts_with('`'));
    let ordered = LazyCell::new(|| {
        relation
            .order_by
            .iter()
            .filter_map(|item| ordered_output(&relation, &item.expression))
            .collect::<HashSet<_>>()
    });
    let projections = relation
        .projections
        .iter()
        .enumerate()
        .map(|(position, projection)| {
            let output = one_zero(&projection.expression, &relation, false);
            let name = projection.name.as_deref();
            let decision = named_decision.as_deref();
            // A total shows a bare NULL, which has no collation.
            let collated = name.is_some_and(|name| {
                !is_totalled(&projection.expression) && gives_collated(&relation.symbol, name)
            });
            let key = set_keys.get(position).copied().flatten();
            if let Some(key) = key.and_then(|key| relation.group_keys.get(key)) {
                let item = canonical_key(key, render_group_key(key, &KEYS)?);
                let value =
                    _render_projection(&output, None, false, collated, decision, &mut windows)?;
                let shown = set_key(&output, item, value, rollup);
                let name = quote(name.unwrap_or_default(), "output")?;
                return Ok(format!("    {shown} AS {name}"));
            }
            if let Some(name) = name.filter(|_| is_operand(&relation.symbol)) {
                let name = quote(name, "column identifier")?;
                if is_window(&output) {
                    // The numbers of equal rows have no order (`sets::row_number`).
                    let window = whole_window(&output)?;
                    return Ok(format!("    ROW_NUMBER() OVER {window} AS {name}"));
                }
                // An edge key stands in no column of the UNION, and an index serves it alone.
                let served = is_indexed(&relation.symbol)
                    && (projection.name.as_deref()).is_some_and(|name| name.starts_with(EDGE_KEY));
                if served {
                    let sql =
                        _render_projection(&output, None, false, false, decision, &mut windows)?;
                    return Ok(format!("    {sql} AS {name}"));
                }
                if is_field(&output) && _builtin_type_name(&output) == Some("Int") {
                    // Widen YEAR before a TINYINT can cut it. A file can also read an unsigned
                    // integer or a wide DECIMAL sum, which CAST AS SIGNED would change.
                    // server fault: year-cut-in-a-union
                    let value =
                        _render_projection(&output, None, false, false, decision, &mut windows)?;
                    return Ok(format!("    {value} + 0 AS {name}"));
                }
                if is_text(&output) || is_enum(&output) {
                    // MySQL gives texts of two collations no common column (error 1271).
                    let value =
                        _render_projection(&output, None, false, false, decision, &mut windows)?;
                    return Ok(format!("    {} AS {name}", canonical_key(&output, value)));
                }
            }
            let direct = direct && wide_integer(&output) && !ordered.contains(&output);
            let sql = _render_projection(&output, name, direct, collated, decision, &mut windows)?;
            Ok(format!("    {sql}"))
        });
    let projection_sql = projections.collect::<SqlResultOf<Vec<_>>>()?.join(",\n");
    let select = if grouped {
        "SELECT"
    } else {
        select_keyword(&relation)
    };
    let mut lines = vec![select.to_owned(), projection_sql];
    if join_lines.is_empty() {
        lines.push(format!(
            "FROM {}",
            _render_input(&input_sql, alias.as_deref())?
        ));
    } else {
        lines.extend(join_lines);
    }
    if let Some(filter) = &relation.filter {
        let filter = compared_existence(
            &filter.expression,
            emission.nullable,
            ConditionOf::Statement,
        );
        conjuncts.push(render_mysql_expression(&filter)?);
    }
    if !conjuncts.is_empty() {
        lines.push(format!("WHERE {}", render_conjunction_sql(&conjuncts)));
    }
    if grouped {
        let keys = (relation.group_keys.iter().map(|key| {
            let sql = render_group_key(key, &KEYS)?;
            // The ORDER BY reads an enum's own column, which MySQL knows by this key.
            let plain = if is_enum(key) {
                format!(", {sql}")
            } else {
                String::new()
            };
            let key = if is_collated(key, &relation) {
                match key {
                    // Beside an output of its name with a COLLATE, a bare one is ambiguous to MySQL
                    // (warning 1052).
                    ExpressionIR::FieldRefIR(field)
                        if gives_collated(&relation.symbol, &field.name) =>
                    {
                        format!("{}.{sql}", quote(&input_reference, "relation identifier")?)
                    }
                    _ => sql,
                }
            } else {
                canonical_key(key, sql)
            };
            Ok(format!("    {key}{plain}"))
        }))
        .collect::<SqlResultOf<Vec<_>>>()?;
        told_apart(&relation, &keys, &MYSQL)?;
        lines.extend(["GROUP BY".to_owned(), keys.join(",\n")]);
        if rollup {
            lines.push("WITH ROLLUP".to_owned());
        }
        // A DISTINCT that MySQL must not take from keys of an index (`Ctes::extremes_apart`): it
        // reads the rows to count them. A key of another value is no column, which does the same.
        let having = match &relation.set {
            Some(set) => mysql_having(&relation, set)?,
            None => (relation.distinct.is_some()
                && !sorted
                && !relation.group_keys.iter().any(has_canonical_key))
            .then(|| "COUNT(*) > 0".to_owned()),
        };
        if let Some(having) = having {
            lines.extend(["HAVING".to_owned(), format!("    {having}")]);
        }
    }
    if let Some(predicate) = &relation.result_predicate {
        let having = match &predicate.expression {
            // An IF ends its AND at a NULL as a WHERE does, a CASE does not.
            ExpressionIR::ConditionalIR(node) if is_truth(node) => {
                let condition = render_mysql_expression(&node.condition)?;
                format!("IF({condition}, TRUE, FALSE)")
            }
            having => render_mysql_expression(having)?,
        };
        lines.extend(["HAVING".to_owned(), format!("    {having}")]);
    }
    let authored = (named_decision.iter())
        .filter(|decision| {
            matches!(
                decision.strategy,
                NamedWindowLoweringStrategy::NativePreserve
                    | NamedWindowLoweringStrategy::NativeReorder
            )
        })
        .flat_map(|decision| &decision.emission_declarations)
        .map(|declaration| Ok(format!("    {}", _render_named_declaration(declaration)?)));
    let declared =
        (windows.declared.iter()).map(|(name, window)| Ok(format!("    `{name}` AS {}", window.0)));
    let declarations = (authored.chain(declared)).collect::<SqlResultOf<Vec<_>>>()?;
    if !declarations.is_empty() {
        lines.extend(["WINDOW".to_owned(), declarations.join(",\n")]);
    }
    if !relation.order_by.is_empty() {
        let items = relation.order_by.iter().enumerate().map(|(index, item)| {
            Ok(format!(
                "    {}",
                render_order_item(item, positions.get(&index).copied(), &KEYS)?
            ))
        });
        lines.extend([
            "ORDER BY".to_owned(),
            items.collect::<SqlResultOf<Vec<_>>>()?.join(",\n"),
        ]);
    }
    if let Some(limit) = &relation.limit {
        lines.push(format!("LIMIT {}", render_limit(limit.value, &MYSQL)?));
    }
    _with_dependencies(
        &lines.join("\n"),
        &relation,
        &dependencies,
        sources,
        relations,
        emission,
    )
}

/// native: a relation with several grouping sets: the SELECTs of its chains under UNION ALL. MySQL
/// 8.4.13 gives no total of an empty input, so the chain with the set of no key stands beside one
/// row (compete/v3/grouping, `rollup_empty_flags`), where each value is that of an aggregate over no
/// row. And it reads one row of a derived table whose input it knows to be one row, as `id = 2` of a
/// PRIMARY KEY gives, so a `WITH ROLLUP` stands there under UNION ALL alone, if need be with a SELECT
/// of no row that MySQL counts as one.
fn render_grouping_sets(
    relation: &Arc<RelationIR>,
    sources: &Sources,
    relations: &Relations,
    emission: &mut MySqlEmission,
) -> SqlResultOf<String> {
    // An output has the column of a key that `mysql_lookups` hides.
    let mut relation = without_constant_keys(relation);
    for (at, key) in relation.group_keys.clone().iter().enumerate() {
        if let Some(column) = hidden_key(key, &relation.group_keys).cloned() {
            replace_key(&mut relation, at, &column, key);
        }
    }
    let chains = set_chains(&relation);
    hide_columns(&mut relation, &chains, emission);
    // MySQL takes a key for an output that has its text, so each of these has a text of its own.
    for (count, at) in (2..).zip(taken_keys(&relation, emission)) {
        let key = relation.group_keys[at].clone();
        replace_key(&mut relation, at, &key, &coalesce(vec![key.clone(); count]));
    }
    emission.of_sets = Some(relation.symbol.clone());
    let selects = chain_selects(&relation, &chains, sources, relations, emission);
    emission.of_sets = None;
    Ok(selects?.join(AND_THE_ROWS_OF))
}

/// The places of the keys, of a relation with several grouping sets, whose output MySQL can take from
/// another key: both are computed, as `x + 0` is of a Float `x`, with one text once MySQL has merged
/// the relation of the first. Of two such keys of two sources, which can be views, one is enough.
// server fault: key-of-a-merged-table-taken-for-another
fn taken_keys(relation: &RelationIR, emission: &MySqlEmission) -> Vec<usize> {
    let reader = emission.facts.reader(relation, "");
    let computed: Vec<_> = (relation.group_keys.iter().enumerate())
        .filter(|(_, key)| !is_field(key) || is_mysql_double(key))
        .collect();
    let mut taken = Vec::new();
    for (at, key) in computed.iter().filter(|(_, key)| shows(relation, key)) {
        let mut others =
            (computed.iter()).filter(|(other, _)| other != at && !taken.contains(other));
        if others.any(|(_, other)| reader.is_taken_for(key, other)) {
            taken.push(*at);
        }
    }
    taken
}

/// Whether an output of a relation is its key `key`.
fn shows(relation: &RelationIR, key: &ExpressionIR) -> bool {
    let mut outputs = relation.projections.iter();
    outputs.any(|item| is_key(key, &item.expression))
}

/// Writes COALESCE(c, c) for the columns `c` that a key of a `WITH ROLLUP` of `chains` must hide
/// (`Reader::hides`). MySQL takes each equal literal of the SELECT for a key that is one, and has NULL there
/// in a total over it: for the 1 of a flag, and for the 0 of `COUNT(x) > 0` or `SUM(x) + 0.0`. And it loses
/// the connection where a HAVING reads a key with a COLLATE or a CAST of a value that MySQL computes while it
/// plans, behind an outer JOIN. A time stays as it is: MySQL computes a COALESCE of one also for a row that
/// such a JOIN lacks.
// server fault: literal-taken-for-a-key-under-rollup, computed-value-in-a-key-under-rollup
fn hide_columns(relation: &mut RelationIR, chains: &[Chain], emission: &MySqlEmission) {
    let rollups: Vec<_> = chains.iter().filter(|chain| chain.rolls_up()).collect();
    let tested = rollups.iter().any(|chain| chain.numbers().is_some());
    let reader = emission.facts.reader(relation, "");
    let hidden = |key: &ExpressionIR| {
        key.rewrite(&mut |part| {
            let ExpressionIR::FieldRefIR(field) = part else {
                return None;
            };
            let typed = matches!(_builtin_type_name(part), Some("Int" | "Decimal" | "Text"));
            let hides = typed && reader.hides(field, is_field(without_plus(key)), tested);
            hides.then(|| coalesced(part))
        })
    };
    let keys = relation.group_keys.clone();
    let hidden: Vec<_> = (keys.iter().enumerate())
        .filter(|(at, _)| rollups.iter().any(|chain| chain.keys.contains(at)))
        .map(|(at, key)| (at, key, hidden(key)))
        .collect();
    for (at, key, hidden) in hidden {
        replace_key(relation, at, key, &hidden);
    }
}

/// The keys of a `WITH ROLLUP` of `relation` that a GROUPING names, each with its place. For a column that
/// is NOT NULL, MySQL knows an `x IS NULL` as a constant. If such a key is one, it loses the connection
/// beside a JOIN, or drops a test of the key by a column of another table. It computes the
/// `x <=> NULL` of such a key for each row (`mysql_ctes::null_tests_of_keys`).
pub(super) fn flagged_keys(relation: &RelationIR) -> Vec<(usize, ExpressionIR)> {
    if relation.grouping_sets.is_empty() {
        return Vec::new();
    }
    let chains = set_chains(relation);
    let rollups: Vec<_> = chains.iter().filter(|chain| chain.rolls_up()).collect();
    let numbered = rollups.iter().any(|chain| chain.numbers().is_some());
    let named = |key: &ExpressionIR| {
        let mut outputs = relation.projections.iter();
        numbered
            || outputs.any(|item| {
                matches!(&item.expression, ExpressionIR::AggregateCallIR(call)
                    if is_flag(call) && call.arguments.iter().any(|named| is_key(key, named)))
            })
    };
    let rolled = |at: &usize| rollups.iter().any(|chain| chain.keys.contains(at));
    (relation.group_keys.iter().enumerate())
        .filter(|(at, key)| rolled(at) && named(key))
        .map(|(at, key)| (at, key.clone()))
        .collect()
}

/// The chains of the grouping sets of `relation`.
fn set_chains(relation: &RelationIR) -> Vec<Chain> {
    let sets = &relation.grouping_sets;
    // The ranks of a quantile are those of one set, and a GROUP BY has the key of an enum twice, which
    // `WITH ROLLUP` would take for two.
    if has_quantile(relation) || relation.group_keys.iter().any(is_enum) {
        return sets.iter().cloned().map(Chain::alone).collect();
    }
    // MySQL finds a key that holds an `any` in no GROUPING, so there each set with one stands alone.
    let holds_any =
        |set: &Vec<usize>| (set.iter()).any(|key| reads_relation(&relation.group_keys[*key]));
    let rolls_any_up = |chain: &Chain| chain.rolls_up() && holds_any(&chain.keys);
    let all = chains(sets);
    if !all.iter().any(rolls_any_up) {
        return all;
    }
    let (own, rest): (Vec<_>, Vec<_>) = sets.iter().cloned().partition(holds_any);
    let alone = own.into_iter().map(Chain::alone);
    chains(&rest).into_iter().chain(alone).collect()
}

/// `relation` with the keys of each grouping set that has a SELECT over its rows without `WITH ROLLUP`.
/// That of a quantile reads their ranks.
pub(crate) fn sets_alone(relation: &RelationIR) -> Vec<RelationIR> {
    if relation.grouping_sets.is_empty() || has_quantile(relation) {
        return Vec::new();
    }
    let of_set = |set: &[usize]| RelationIR {
        group_keys: (set.iter())
            .map(|at| relation.group_keys[*at].clone())
            .collect(),
        grouping_sets: Vec::new(),
        ..relation.clone()
    };
    (set_chains(relation).iter())
        .filter(|chain| !chain.rolls_up())
        .flat_map(|chain| (chain.lengths.iter()).map(|length| of_set(&chain.keys[..*length])))
        .collect()
}

/// The SELECTs of `render_grouping_sets`.
fn chain_selects(
    relation: &RelationIR,
    chains: &[Chain],
    sources: &Sources,
    relations: &Relations,
    emission: &mut MySqlEmission,
) -> SqlResultOf<Vec<String>> {
    let apart = LazyCell::new(|| {
        let mut own = without_equal_keys(relation, relations);
        // server fault: rollup-by-a-null-test-without-its-column, tested-key-known-under-rollup
        for (at, key) in flagged_keys(&own) {
            replace_key(&mut own, at, &key, &nulls_apart(&key));
        }
        own
    });
    // MySQL knows a computed key in no HAVING, but the column of an output: the SELECTs under one
    // UNION ALL have it all.
    let name = set_name(relation);
    let set = (chains.iter())
        .any(|chain| chain.rolls_up() && chain.numbers().is_some() && !chain.lengths.contains(&0));
    let mut selects = Vec::new();
    for chain in chains {
        if !chain.rolls_up() {
            let mut own = relation.clone();
            own.grouping_sets = (chain.lengths.iter())
                .map(|length| chain.keys[..*length].to_vec())
                .collect();
            for mut branch in branches(&own) {
                if set {
                    let column = set_column(&branch, Vec::new(), &name);
                    Arc::make_mut(&mut branch).projections.extend(column);
                }
                selects.push(relation_sql(
                    &branch, sources, relations, emission, false, None,
                )?);
            }
            continue;
        }
        let numbers = chain.numbers();
        let numbered = set || numbers.is_some();
        let own = Arc::new(rollup(&apart, chain, numbered.then_some(&*name)));
        let sql = relation_sql(&own, sources, relations, emission, false, None);
        let mut sql = match numbers {
            Some(numbers) => {
                let numbers: Vec<String> = numbers.iter().map(u64::to_string).collect();
                format!("{}\nHAVING\n    `{name}` IN ({})", sql?, numbers.join(", "))
            }
            None => sql?,
        };
        let totals = chain.lengths.contains(&0);
        if totals || chains.len() == 1 {
            // server fault: rollup-of-one-row-in-a-derived-table
            let none = vec!["NULL"; own.projections.len()].join(", ");
            sql = format!("{sql}{AND_THE_ROWS_OF}SELECT {none}\nHAVING COUNT(*) = 0");
        }
        selects.push(if totals {
            beside_one_row(&own, &sql, (!set).then_some(&*name))?
        } else {
            sql
        });
    }
    Ok(selects)
}

/// The rows of `sql`, a `WITH ROLLUP` with the total over all, or that total over no row, without
/// the column `hidden`.
fn beside_one_row(relation: &RelationIR, sql: &str, hidden: Option<&str>) -> SqlResultOf<String> {
    let shown =
        |item: &&Arc<ProjectionIR>| hidden.is_none_or(|name| item.name.as_deref() != Some(name));
    let outputs = (relation.projections.iter().filter(shown)).map(|item| {
        let name = quote(item.name.as_deref().unwrap_or_default(), "output")?;
        let column = format!("`__pietto_totals`.{name}");
        if is_totalled(&item.expression) {
            // Two SELECTs under UNION ALL make a VARCHAR of a column that is NULL in both, which
            // would be the type of the key in the other chains as well.
            return Ok(format!("    NULL AS {name}"));
        }
        let empty = match &item.expression {
            ExpressionIR::AggregateCallIR(call) => of_no_row(call),
            // `filter_guards` says by it that a row is there, and so is this one.
            ExpressionIR::LiteralIR(_) => Some(1),
            _ => None,
        };
        Ok(match empty {
            Some(value) => format!("    COALESCE({column}, {value}) AS {name}"),
            None => format!("    {column} AS {name}"),
        })
    });
    let outputs = outputs.collect::<SqlResultOf<Vec<_>>>()?.join(",\n");
    Ok(format!(
        "SELECT\n{outputs}\nFROM (SELECT 1 AS `one`) AS `__pietto_one`\nLEFT JOIN (\n{sql}\n) AS `__pietto_totals` ON TRUE"
    ))
}

/// The SQL of an output that is the GROUP BY key `item`, whose own text is `value`: None in a total
/// over it. MySQL knows a key there as the whole item alone, so that any other text, as a MIN of the
/// key in a CAST, stands in a test of the flag. And over JOIN rows MySQL 8.4.13 gives in ANY_VALUE
/// the row of a later group, so that the item stands for it. MySQL knows a key that holds an `any` by
/// no text, but no `WITH ROLLUP` has it: the ANY_VALUE stays. No `WITH ROLLUP` has an enum key either.
/// Both take the COLLATE of the item, as the SELECTs of the sets give a text of two collations no
/// common column (error 1271).
// server fault: any-value-of-a-later-group-under-rollup
fn set_key(output: &ExpressionIR, item: String, value: String, rollup: bool) -> String {
    let mut shown = output;
    while let ExpressionIR::AggregateCallIR(call) = shown
        && call.function == "one_zero"
    {
        // The key of a Float has one zero already.
        shown = &call.arguments[0];
    }
    let of_a_row =
        matches!(shown, ExpressionIR::AggregateCallIR(call) if call.function == "any_value");
    if of_a_row && !reads_relation(shown) {
        item
    } else if is_enum(shown) || of_a_row && is_text(shown) {
        value + BINARY_COLLATE
    } else if of_a_row {
        value
    } else if rollup && value != item {
        format!("CASE WHEN GROUPING({item}) = 0 THEN {value} END")
    } else {
        value
    }
}

/// native: whether the ORDER BY and LIMIT of `relation` go in an outer SELECT.
/// MySQL 8.4.12 can return groups that a window reads in the order of the GROUP BY keys and not of
/// an ORDER BY with expression keys, and a LIMIT then keeps other groups. And inside a sort key it
/// reads a column before an output of the same name, so `p IS NULL` may not test the output `p`,
/// nor `p COLLATE ...` sort by it.
fn needs_outer_order(relation: &RelationIR) -> bool {
    let reads_output = |item: &Arc<OrderItemIR>| {
        matches!(&item.expression, ExpressionIR::FieldRefIR(key)
        if key.field.is_none()
            && key.qualifier.is_empty()
            && relation.projections.iter().any(|output| {
                output.name.as_ref() == Some(&key.name)
                    && !matches!(&output.expression, ExpressionIR::FieldRefIR(read)
                        if read.name == key.name)
            }))
            && (is_text(&item.expression)
                || is_enum(&item.expression)
                || order_key_test(NullOrderDialect::MySql, item))
    };
    !relation.order_by.is_empty()
        && (!relation.group_keys.is_empty()
            && source_order(relation_expressions(relation)).any(|item| is_window(&item))
            || relation.order_by.iter().any(reads_output))
}

/// native: `relation` with the expression of the output that a Text or enum sort key reads in place of
/// its name, as the key's COLLATE or FIELD makes it an expression (`needs_outer_order`). An output with a
/// window, an aggregate or a subquery keeps the name, and with it the outer SELECT.
fn order_by_shown_text(relation: &Arc<RelationIR>) -> Arc<RelationIR> {
    let shown = |item: &OrderItemIR| {
        let ExpressionIR::FieldRefIR(key) = &item.expression else {
            return None;
        };
        let by_expression = is_text(&item.expression) || is_enum(&item.expression);
        if key.field.is_some() || !key.qualifier.is_empty() || !by_expression {
            return None;
        }
        let output =
            (relation.projections.iter()).find(|output| output.name.as_ref() == Some(&key.name))?;
        let of_row = |item: &ExpressionIR| {
            !is_window(item)
                && !matches!(
                    item,
                    ExpressionIR::AggregateCallIR(_) | ExpressionIR::ExistsIR(_)
                )
        };
        source_order(vec![output.expression.clone()])
            .all(|item| of_row(&item))
            .then(|| output.expression.clone())
    };
    let mut ordered = relation.clone();
    for (position, item) in relation.order_by.iter().enumerate() {
        if let Some(expression) = shown(item) {
            let item = &mut Arc::make_mut(&mut ordered).order_by[position];
            Arc::make_mut(item).expression = expression;
        }
    }
    ordered
}

/// The value of the output that a sort key reads by its name or repeats.
fn ordered_output(relation: &RelationIR, key: &ExpressionIR) -> Option<ExpressionIR> {
    let mut outputs = relation.projections.iter();
    let output = match key {
        ExpressionIR::FieldRefIR(read) if read.field.is_none() && read.qualifier.is_empty() => {
            outputs.find(|output| output.name.as_ref() == Some(&read.name))
        }
        _ => {
            let key = placeless(key);
            outputs.find(|output| placeless(&output.expression) == key)
        }
    };
    output.map(|output| output.expression.clone())
}

/// native: `relation` without its ORDER BY and LIMIT, as the derived table of a SELECT with them, or
/// the `whole` of it, as that of a SELECT that sorts its rows again.
fn render_outer_order(
    relation: &Arc<RelationIR>,
    sources: &Sources,
    relations: &Relations,
    emission: &mut MySqlEmission,
    whole: bool,
) -> SqlResultOf<String> {
    // A window of the derived table must not find a new output in place of a column that it reads.
    let mut used: BTreeSet<String> = (relation.projections.iter())
        .filter_map(|output| output.name.as_deref().map(casefold))
        .collect();
    map_fields(relation, &mut |field| {
        used.insert(casefold(&field.name));
        None
    });
    let mut name = || {
        Some(generated(
            (0..).map(|n| format!("__pietto_order_{n}")),
            &mut used,
        ))
    };
    let mut inner = (**relation).clone();
    // A SELECT may have two names that differ only in case, and longer ones than a derived table. A
    // DISTINCT, which has this one only for its order, keeps them.
    let long = |name: &String| name.chars().count() > MYSQL_IDENTIFIER_MAX_CHARACTERS;
    let apart = relation.distinct.is_some()
        && (_caseless_duplicate_outputs(relation).is_some()
            || (relation.projections.iter()).any(|output| output.name.as_ref().is_some_and(long)));
    let mut selected = Vec::new();
    for output in &mut inner.projections {
        let shown = output.name.clone().filter(|name| !name.is_empty());
        if apart || shown.is_none() {
            Arc::make_mut(output).name = name();
        }
        let column = quote(output.name.as_deref().unwrap_or(""), "select-list alias")?;
        selected.push(match shown.filter(|_| apart) {
            Some(shown) => format!(
                "    {column} AS {}",
                quote_identifier(&shown, MYSQL_ALIAS_MAX_CHARACTERS, "select-list alias")?
            ),
            None => format!("    {column}"),
        });
    }
    let selected = selected.join(",\n");
    let mut order_by = inner.order_by.clone();
    for item in &mut order_by {
        let key = &item.expression;
        let output = match key {
            ExpressionIR::FieldRefIR(read) if read.field.is_none() && read.qualifier.is_empty() => {
                (relation.projections.iter())
                    .position(|output| output.name.as_ref() == Some(&read.name))
            }
            _ => (inner.projections.iter()).position(|output| output.expression == *key),
        };
        let column = match output {
            Some(output) => inner.projections[output].name.clone(),
            None => {
                let column = name();
                inner.projections.push(Arc::new(ProjectionIR {
                    name: column.clone(),
                    expression: key.clone(),
                    type_ref: None,
                    span: item.span.clone(),
                }));
                column
            }
        };
        let read = ExpressionIR::FieldRefIR(Arc::new(FieldRefIR {
            span: key.span().clone(),
            value_type: key.value_type().clone(),
            name: column.unwrap_or_default(),
            qualifier: Vec::new(),
            field: None,
        }));
        Arc::make_mut(item).expression = read;
    }
    let mut limit = None;
    if !whole {
        inner.order_by.clear();
        limit = inner.limit.take();
    }
    // MySQL compares column names without case; a derived table's must be unique.
    if let Some((first, second)) = _caseless_duplicate_outputs(&inner) {
        return Err(mysql_error(format!(
            "Its SQL orders a derived table with outputs {first} and {second}, whose names MySQL compares without case; rename one of them"
        )));
    }
    let inner = render_mysql_relation(&Arc::new(inner), sources, relations, emission, false, None)?;
    let keys = ((order_by.iter())
        .map(|item| Ok(format!("    {}", render_order_item(item, None, &KEYS)?))))
    .collect::<SqlResultOf<Vec<_>>>()?
    .join(",\n");
    let mut sql =
        format!("SELECT\n{selected}\nFROM (\n{inner}\n) AS `__pietto_order`\nORDER BY\n{keys}");
    if let Some(limit) = limit {
        sql.push_str(&format!("\nLIMIT {}", render_limit(limit.value, &MYSQL)?));
    }
    Ok(sql)
}

/// Whether a key of a set is a Text: each operand gives the set that column with its COLLATE, and
/// MySQL pushes a condition of a reader into the operands on a bare key alone.
fn is_collated(key: &ExpressionIR, relation: &RelationIR) -> bool {
    relation.set.is_some() && is_text(key)
}

/// native: the relation with each GROUP BY key read by a function where MySQL does not know it.
/// MySQL knows a computed key only as a whole SELECT, window or ORDER BY item, and one with
/// `any(...)` not even there: else it misses the fields that the key reads (errors 1055 and 1054),
/// unless each is a key too. Every row of a group has the same key, so MIN is that key. A Float or
/// Text key is another value in the GROUP BY (`canonical_key`), which MySQL knows nowhere: ANY_VALUE
/// shows the key of a row of the group, but a HAVING reads only a selected column so, and has MIN
/// too. A key that `mysql_lookups` hides is a column that the GROUP BY does not name, and is read so.
// server fault: group-key-unknown-in-having, text-key-read-as-latin1
fn read_group_keys(relation: &Arc<RelationIR>, emission: &MySqlEmission) -> Arc<RelationIR> {
    let other = |key: &ExpressionIR| has_canonical_key(key) && !is_collated(key, relation);
    let is_key = |field: &Arc<FieldRefIR>| {
        (relation.group_keys.iter()).any(|key| {
            matches!(key, ExpressionIR::FieldRefIR(known) if known.field == field.field)
                && !other(key)
        })
    };
    let of = &relation.group_keys;
    let hidden = of.iter().filter_map(|key| hidden_key(key, of));
    let keys: Vec<&ExpressionIR> = (relation.group_keys.iter())
        .filter(|key| other(key) || !_field_refs(&[key]).iter().all(is_key))
        .chain(hidden)
        .collect();
    let having = (relation.result_predicate.as_ref())
        .map(|item| read_keys(&item.expression, &keys, true))
        .map(|item| {
            if emission.facts.reader(relation, "").misreads(&item) {
                read_keys(&item, &relation.group_keys.iter().collect::<Vec<_>>(), true)
            } else {
                item
            }
        });
    if keys.is_empty()
        && having.as_ref()
            == relation
                .result_predicate
                .as_ref()
                .map(|item| &item.expression)
    {
        return relation.clone();
    }
    let item = |expression: &ExpressionIR| {
        let known = !has_canonical_key(expression) && !is_field(expression);
        if keys.contains(&expression) && !reads_relation(expression) && known {
            expression.clone()
        } else {
            read_keys(expression, &keys, false)
        }
    };
    let window_keys = |keys: &mut [ExpressionIR], order: &mut [Arc<WindowOrderItemIR>]| {
        keys.iter_mut().for_each(|key| *key = item(key));
        for key in order {
            let read = item(&key.expression);
            Arc::make_mut(key).expression = read;
        }
    };
    let named_keys = |spec: &mut Arc<NamedWindowLocalSpecIR>| {
        let spec = Arc::make_mut(spec);
        window_keys(&mut spec.partition_by, &mut spec.order_by);
    };
    let mut read = (**relation).clone();
    for projection in &mut read.projections {
        let expression = &mut Arc::make_mut(projection).expression;
        // An output that is converted is no longer the whole key.
        *expression = match output_type(expression) {
            Some(_) => read_keys(expression, &keys, false),
            None => item(expression),
        };
        let (spec, named) = match expression {
            ExpressionIR::WindowCallIR(call) => {
                let call = Arc::make_mut(call);
                (&mut call.spec, &mut call.named_use)
            }
            ExpressionIR::AggregateWindowCallIR(call) => {
                let call = Arc::make_mut(call);
                (&mut call.spec, &mut call.named_use)
            }
            _ => continue,
        };
        let spec = Arc::make_mut(spec);
        window_keys(&mut spec.partition_by, &mut spec.order_by);
        if let Some(named) = named {
            named_keys(&mut Arc::make_mut(named).local_spec);
        }
    }
    for window in &mut read.named_windows {
        named_keys(&mut Arc::make_mut(window).local_spec);
    }
    if let (Some(predicate), Some(having)) = (&mut read.result_predicate, having) {
        Arc::make_mut(predicate).expression = having;
    }
    for order in &mut read.order_by {
        // MySQL does not know the key inside a test for NULL either.
        Arc::make_mut(order).expression = if order_key_test(NullOrderDialect::MySql, order) {
            read_keys(&order.expression, &keys, false)
        } else {
            item(&order.expression)
        };
    }
    Arc::new(read)
}

/// An expression over groups with each of `keys` in it read by MIN, or a Float, a Text or a column
/// outside a HAVING by ANY_VALUE.
pub fn read_keys(expression: &ExpressionIR, keys: &[&ExpressionIR], having: bool) -> ExpressionIR {
    if keys.iter().any(|key| is_key(key, expression)) {
        let shown = !having && (has_canonical_key(expression) || is_field(expression));
        return ExpressionIR::AggregateCallIR(Arc::new(AggregateCallIR {
            span: expression.span().clone(),
            value_type: expression.value_type().clone(),
            function: if shown { "any_value" } else { "group_key" }.to_owned(),
            arguments: vec![expression.clone()],
            order_by: Vec::new(),
            or_zero: false,
        }));
    }
    match expression {
        ExpressionIR::AggregateCallIR(_) => expression.clone(),
        _ => expression.map_expression_fields(|item| read_keys(item, keys, having)),
    }
}

/// py: `sql/mysql_relations.py:305`: define each relation the statement reads as a CTE before
/// its SQL.
pub fn _with_dependencies(
    sql: &str,
    relation: &Arc<RelationIR>,
    dependencies: &[Arc<RelationIR>],
    sources: &Sources,
    relations: &Relations,
    emission: &mut MySqlEmission,
) -> SqlResultOf<String> {
    if dependencies.is_empty() {
        return Ok(sql.to_owned());
    }
    // A QUALIFY runs its windows in a derived table, so MySQL may merge its CTE into each read
    // and run them once per read, and ties may pick different rows each time. MySQL's largest
    // LIMIT keeps every row and stops the merge, so the CTE is materialized once.
    // Other CTEs need it too (`Ctes::limited`).
    let statement: Vec<_> = dependencies.iter().chain([relation]).cloned().collect();
    let limited = emission.facts.limited(&statement);
    let nullable = emission.facts.nullable(&statement);
    let mut stored = Vec::new();
    let mut bodies = Vec::new();
    for (item, cte) in dependencies
        .iter()
        .zip(alias_cte_outputs(dependencies, relation)?)
    {
        emission.nullable = nullable.contains(&item.symbol);
        // A relation that refuses an output without an alias refuses here.
        let mut sql_text;
        if Arc::ptr_eq(&cte, item) {
            sql_text = _cte_sql(item, sources, relations, emission)?;
        } else {
            dropped(|| _cte_sql(item, sources, relations, emission))?;
            sql_text = render_mysql_relation(&cte, sources, relations, emission, false, None)?;
        }
        // MySQL would merge the SELECT around the table of a walk, in which a lookup finds no NULL.
        // server fault: null-missed-in-a-distinct-union
        let walk = (item.set.as_ref()).is_some_and(|set| set.kind == SetKindIR::RecursiveUnion);
        let stored_apart = item.qualify.is_some() || limited.contains(&item.symbol) || walk;
        if stored_apart && item.limit.is_none() {
            sql_text.push_str(_EVERY_ROW);
        }
        quote(&item.name, "relation identifier")?;
        stored.push(sql_text.ends_with(_EVERY_ROW) || !emission.facts.merges(&item.symbol));
        bodies.push(sql_text);
    }
    emission.nullable = false;
    let mut sql = sql.to_owned();
    in_place(&statement, &mut bodies, &mut sql)?;
    if let Some((cte, table)) = hidden_table_read(relation, dependencies, sources, relations, true)
    {
        return Err(mysql_error(format!(
            "Its SQL defines relation {cte} as a CTE, which would hide table {table} read in the same SQL; rename the relation or read the table with its schema"
        )));
    }
    // MySQL may compare CTE names without case: one WITH cannot hold both.
    let mut names: HashMap<String, &str> = HashMap::new();
    for item in dependencies {
        let other = *names.entry(casefold(&item.name)).or_insert(&item.name);
        if other != item.name {
            return Err(mysql_error(format!(
                "Its SQL defines relations {other} and {} as CTEs, whose names MySQL may compare without case; rename one of them",
                item.name
            )));
        }
    }
    // MySQL compares column names without case; a CTE's must be unique.
    for item in (dependencies.iter()).filter(|item| !is_operand(&item.symbol)) {
        if let Some((first, second)) = _caseless_duplicate_outputs(item) {
            return Err(mysql_error(format!(
                "Its SQL defines relation {} as a CTE with outputs {first} and {second}, whose names MySQL compares without case; rename one of them",
                item.name
            )));
        }
    }
    if let Some(unnamed) = unnamed_output_read(relation, dependencies, true) {
        return Err(mysql_error(unnamed));
    }
    let mut each = dependencies.iter().zip(stored).zip(bodies);
    let (kept, mut bodies): (Vec<_>, Vec<_>) = (each.by_ref())
        .filter(|((item, _), _)| !is_operand(&item.symbol))
        .unzip();
    let (dependencies, stored): (Vec<_>, Vec<_>) = (kept.into_iter())
        .map(|(item, stored)| (item.clone(), stored))
        .unzip();
    if dependencies.is_empty() {
        return Ok(sql);
    }
    repeat_reads(&dependencies, &stored, &mut bodies, &mut sql)?;
    Ok(with_bodies(&dependencies, &bodies, &sql))
}

/// A statement with the relations that it reads as CTEs.
fn with_bodies(dependencies: &[Arc<RelationIR>], bodies: &[String], sql: &str) -> String {
    let definitions = (quoted_names(dependencies).iter().zip(bodies))
        .map(|(name, body)| format!("{name} AS (\n{body}\n)"))
        .collect::<Vec<_>>();
    format!("WITH {}\n{sql}", definitions.join(",\n"))
}

/// native: where MySQL text reads a CTE or a table: the byte range of each `FROM `name`` or
/// `JOIN `name`` name outside a string literal, and whether ` AS ` follows it. A name before a `.` is
/// a schema.
fn relation_reads(text: &str) -> Vec<(usize, usize, bool)> {
    let (bytes, mut found, mut at) = (text.as_bytes(), Vec::new(), 0);
    while at < bytes.len() {
        let quote = bytes[at];
        if quote != b'\'' && quote != b'`' {
            at += 1;
            continue;
        }
        // A literal or an identifier ends at a quote that is not doubled.
        let mut end = at + 1;
        while end < bytes.len() && !(bytes[end] == quote && bytes.get(end + 1) != Some(&quote)) {
            end += if bytes[end] == quote { 2 } else { 1 };
        }
        let end = (end + 1).min(bytes.len());
        let before = &text[..at];
        let read = before.ends_with("FROM ") || before.ends_with("JOIN ");
        if quote == b'`' && read && !text[end..].starts_with('.') {
            found.push((at, end, text[end..].starts_with(" AS ")));
        }
        at = end;
    }
    found
}

/// The names of `dependencies` as MySQL text reads them.
fn quoted_names(dependencies: &[Arc<RelationIR>]) -> Vec<String> {
    (dependencies.iter())
        .map(|item| format!("`{}`", item.name.replace('`', "``")))
        .collect()
}

/// Which relations of `quoted` each of `bodies` reads, and `sql` last, once for each read. A body
/// reads only earlier ones.
fn cte_reads(quoted: &[String], bodies: &[String], sql: &str) -> Vec<Vec<usize>> {
    let named: HashMap<&str, usize> = (quoted.iter().map(String::as_str)).zip(0..).collect();
    let texts = bodies.iter().map(String::as_str).chain([sql]);
    let each = texts.enumerate().map(|(body, text)| {
        (relation_reads(text).into_iter())
            .filter_map(|(start, end, _)| named.get(&text[start..end]).copied())
            .filter(|&read| read < body)
            .collect()
    });
    each.collect()
}

/// native: each relation that a statement reads more than once while MySQL keeps it in one
/// temporary table with more than one row is read by its name in a SELECT of all its rows (lane
/// marker, round 4: MySQL 8.4.12 loses rows of a second read of the bare name once that table
/// leaves memory). No condition of a reader reaches the name there: with keys for two different
/// ones on one shared table, MySQL 8.4.12 failed once that table left memory (b-en7/REPORT.md).
/// A read through a relation that MySQL merges counts once for each read of that one.
// server fault: hash-key-read-as-an-index
fn repeat_reads(
    dependencies: &[Arc<RelationIR>],
    stored: &[bool],
    bodies: &mut [String],
    sql: &mut String,
) -> SqlResultOf<()> {
    let quoted = quoted_names(dependencies);
    let reads = cte_reads(&quoted, bodies, sql);
    let count = dependencies.len();
    let mut times = vec![0usize; count];
    reads[count].iter().for_each(|&read| times[read] += 1);
    for i in (0..count).rev() {
        let each = if stored[i] { times[i].min(1) } else { times[i] };
        // Reads can double at each relation, so their number stops at the largest one.
        for &read in &reads[i] {
            times[read] = times[read].saturating_add(each);
        }
    }
    let shared = |&i: &usize| times[i] > 1 && stored[i] && !one_row(&dependencies[i]);
    for i in (0..count).filter(shared) {
        let read = format!("SELECT *\nFROM {}{_EVERY_ROW}", quoted[i]);
        let write = |text: &mut String| {
            let mut reads = relation_reads(text);
            reads.retain(|&(start, end, _)| text[start..end] == quoted[i]);
            hold(read.len().saturating_mul(reads.len()))?;
            for (start, end, aliased) in reads.into_iter().rev() {
                let alias = if aliased {
                    String::new()
                } else {
                    format!(" AS {}", quoted[i])
                };
                text.replace_range(start..end, &format!("(\n{read}\n){alias}"));
            }
            Ok(())
        };
        (bodies.iter_mut().chain([&mut *sql]).zip(&reads))
            .filter(|(_, reads)| reads.contains(&i))
            .try_for_each(|(text, _)| write(text))?;
    }
    Ok(())
}

/// A global aggregate: one row (lane marker, round 4: right throughout).
fn one_row(relation: &RelationIR) -> bool {
    relation.group_keys.is_empty()
        && (relation.projections.iter())
            .any(|item| matches!(item.expression, ExpressionIR::AggregateCallIR(_)))
}

/// py: `sql/mysql_relations.py:369`: a relation as a CTE, or its refusal, once per emission.
pub fn _cte_sql(
    relation: &Arc<RelationIR>,
    sources: &Sources,
    relations: &Relations,
    emission: &mut MySqlEmission,
) -> SqlResultOf<String> {
    let key = (
        Arc::as_ptr(relation).addr(),
        emission.nullable,
        types_times(),
        runs_alone(&relation.name),
        runs_again(&relation.name),
        holds_outer_join(),
        holds_order(),
        text_columns(relation),
    );
    let (sql, refused) = match emission.ctes.get(&key) {
        Some((_, sql, refused)) => {
            hold(sql.len())?;
            (sql.clone(), *refused)
        }
        None => {
            let (sql, refused) =
                match render_mysql_relation(relation, sources, relations, emission, false, None) {
                    Ok(sql) => (sql, false),
                    Err(error) if error.kind == SqlErrorKind::MySqlRenderError => {
                        (error.message, true)
                    }
                    Err(error) => return Err(error),
                };
            emission.cached += sql.len();
            if emission.cached > OUTPUT_LIMIT_BYTES {
                emission.ctes.clear();
                emission.cached = sql.len();
            }
            emission
                .ctes
                .insert(key, (relation.clone(), sql.clone(), refused));
            (sql, refused)
        }
    };
    if refused {
        return Err(mysql_error(sql));
    }
    Ok(sql)
}

/// py: `sql/mysql_relations.py:495`: the first two output names that differ only in case.
pub fn _caseless_duplicate_outputs(relation: &RelationIR) -> Option<(String, String)> {
    let names = (relation.projections.iter()).filter_map(|projection| projection.name.as_deref());
    caseless_duplicate(names.filter(|name| !name.is_empty()))
}

fn caseless_duplicate<'a>(names: impl Iterator<Item = &'a str>) -> Option<(String, String)> {
    let mut seen: HashMap<String, &str> = HashMap::new();
    for name in names {
        let other = *seen.entry(casefold(name)).or_insert(name);
        if other != name {
            return Some((other.to_owned(), name.to_owned()));
        }
    }
    None
}

/// py: `sql/mysql_relations.py:508`
pub fn _render_mysql_qualify_relation(
    relation: &Arc<RelationIR>,
    sources: &Sources,
    relations: &Relations,
    derived: Option<&str>,
    emission: &mut MySqlEmission,
) -> SqlResultOf<String> {
    if relation.qualify.is_none() {
        return Err(mysql_error("MySQL QUALIFY requires an exact predicate"));
    }
    let names: Vec<&str> = relation
        .projections
        .iter()
        .filter_map(|projection| projection.name.as_deref())
        .collect();
    if names.len() != relation.projections.len() || names.iter().any(|name| name.is_empty()) {
        return Err(mysql_error("MySQL QUALIFY requires named selected outputs"));
    }
    let (table, hidden, predicate, order_by) = _qualify_outer_stage(relation).map_err(as_mysql)?;
    let columns =
        (hidden.iter()).filter_map(|port| Some((port.name.as_deref()?, &port.expression)));
    hold_numbers(&relation.name, columns);
    let mut projections = relation.projections.clone();
    projections.extend(hidden);
    let inner = RelationIR {
        qualify: None,
        projections,
        order_by: Vec::new(),
        limit: None,
        ..(**relation).clone()
    };
    inner.__post_init__().map_err(from_py_error)?;
    // A JOIN's alias refusal comes first, as without QUALIFY.
    if !inner.joins.is_empty() && derived.is_none() {
        _refuse_join_aliases(&inner)?;
    }
    // MySQL compares column names without case; a derived table's must be unique.
    if let Some((first, second)) = _caseless_duplicate_outputs(&inner) {
        return Err(mysql_error(format!(
            "Its QUALIFY derived table has outputs {first} and {second}, whose names MySQL compares without case; rename one of them"
        )));
    }
    // The statement defines the relations both stages read, once, at its top.
    let inner = Arc::new(inner);
    let inner_sql = render_mysql_relation(&inner, sources, relations, emission, false, derived)?;
    let limited = emission.facts.reader(relation, "").limits_qualify();
    let selected = names
        .iter()
        .map(|name| Ok(format!("    {}", quote(name, "select-list alias")?)))
        .collect::<SqlResultOf<Vec<_>>>()?
        .join(",\n");
    // MySQL stores the rows for the test alone, or merges their SELECT into this one.
    let stored = limited || !merges(&inner, &|_| false);
    let test = with_select(stored || runs_alone(&relation.name), false, || {
        render_mysql_expression(&predicate)
    })?;
    let mut lines = vec![
        "SELECT".to_owned(),
        selected,
        "FROM (".to_owned(),
        if limited {
            inner_sql + _EVERY_ROW
        } else {
            inner_sql
        },
        format!(") AS {}", quote(&table, "derived table alias")?),
        "WHERE".to_owned(),
        format!("    {test}"),
    ];
    if !order_by.is_empty() {
        let items = order_by
            .iter()
            .map(|item| Ok(format!("    {}", render_order_item(item, None, &KEYS)?)));
        lines.extend([
            "ORDER BY".to_owned(),
            items.collect::<SqlResultOf<Vec<_>>>()?.join(",\n"),
        ]);
    }
    if let Some(limit) = &relation.limit {
        lines.push(format!("LIMIT {}", render_limit(limit.value, &MYSQL)?));
    }
    Ok(lines.join("\n"))
}

/// py: `sql/mysql_relations.py:582`: alias an input only when qualified field SQL needs its
/// logical name.
pub fn _render_input(input_sql: &str, alias: Option<&str>) -> SqlResultOf<String> {
    match alias {
        None => Ok(input_sql.to_owned()),
        Some(alias) => Ok(format!(
            "{input_sql} AS {}",
            quote(alias, "relation identifier")?
        )),
    }
}

// py: `sql/mysql_relations.py:590` `_relation_uses_qualified_fields` is the PostgreSQL
// module's, line for line.

/// py: `sql/mysql_relations.py:603`: each input's `<table> AS <binding>` SQL, in input order.
pub fn _join_inputs(
    relation: &RelationIR,
    sources: &Sources,
    relations: &Relations,
    derived: Option<&str>,
) -> SqlResultOf<Vec<String>> {
    let tables = relation
        .inputs
        .iter()
        .enumerate()
        .map(|(ordinal, item)| match derived {
            Some(derived) if ordinal == 0 => Ok(format!("(\n{derived}\n)")),
            _ => Ok(_relation_input_sql(&item.target, sources, relations)?.0),
        })
        .collect::<SqlResultOf<Vec<_>>>()?;
    relation
        .inputs
        .iter()
        .zip(tables)
        .map(|(item, table)| {
            Ok(format!(
                "{table} AS {}",
                quote(&item.binding, "relation identifier")?
            ))
        })
        .collect()
}

/// py: `sql/mysql_relations.py:623`: the aliases of a JOIN statement's inputs and `any` reads.
pub fn _join_aliases(relation: &RelationIR) -> Vec<String> {
    relation
        .inputs
        .iter()
        .map(|item| item.binding.clone())
        .chain(
            _exists_reads(relation)
                .iter()
                .map(|item| item.binding.clone()),
        )
        .collect()
}

/// py: `sql/mysql_relations.py:632`: refuse an alias of a JOIN statement that MySQL may
/// confuse with another (lower_case_table_names compares aliases without case).
pub fn _refuse_join_aliases(relation: &RelationIR) -> SqlResultOf<()> {
    let mut names: HashMap<String, String> = HashMap::new();
    for binding in _join_aliases(relation) {
        let other = names
            .entry(casefold(&binding))
            .or_insert_with(|| binding.clone())
            .clone();
        if other != binding {
            return Err(mysql_error(format!(
                "Its SQL aliases inputs {other} and {binding}, whose names MySQL may compare without case; rename one of them"
            )));
        }
    }
    Ok(())
}

/// py: `sql/mysql_relations.py:653`: emulate the relation's first FULL JOIN, which MySQL lacks:
/// the LEFT JOIN of the inputs through it UNION ALL the RIGHT JOIN rows whose first
/// earlier-input key is NULL, as one derived table the rest of the relation reads.
pub fn _render_mysql_full_relation(
    relation: &Arc<RelationIR>,
    full: &JoinIR,
    sources: &Sources,
    relations: &Relations,
    derived: Option<&str>,
    emission: &mut MySqlEmission,
) -> SqlResultOf<String> {
    let asof_beside_full = emission.asof_beside_full;
    let ordinal = usize::try_from(full.target_input).expect("an input ordinal");
    let prefix = joined_prefix(relation, ordinal)?;
    // Both branches hold every earlier one, so the SQL doubles at each FULL JOIN.
    hold(derived.map_or(0, str::len))?;
    let inputs = _join_inputs(&prefix, sources, relations, derived)?;
    let (left, _) = render_join_sql(
        &prefix,
        &inputs,
        &MYSQL,
        Some(JoinKindIR::Left),
        asof_beside_full,
        false,
    )?;
    let (mut right, _) = render_join_sql(
        &prefix,
        &inputs,
        &MYSQL,
        Some(JoinKindIR::Right),
        asof_beside_full,
        false,
    )?;
    let (key, null_safe) = full_join_key(full).expect("a FULL JOIN has a key");
    // The rows of the second arm that match no earlier row. A `same_value` matches NULL with NULL,
    // so its key does not tell: a column that is 1 in every earlier row does.
    let unmatched = if null_safe {
        let mut used: BTreeSet<String> = _join_aliases(relation)
            .iter()
            .map(|alias| casefold(alias))
            .collect();
        let alias = generated_name(
            std::iter::once("__pietto_left".to_owned())
                .chain((2..).map(|n| format!("__pietto_left{n}"))),
            &mut used,
        )
        .expect("an endless candidate list always has a free name");
        right.insert(
            right.len() - 1,
            format!("CROSS JOIN (SELECT 1 AS `m`) AS `{alias}`"),
        );
        format!("`{alias}`.`m`")
    } else {
        render_mysql_expression(&ExpressionIR::FieldRefIR(key.clone()))?
    };
    let binding = &relation.inputs[ordinal].binding;
    let name = derived_name(relation, relations, derived, "__pietto_full");
    let (outer, ports) = _full_outer_stage(relation, ordinal, &name).map_err(as_mysql)?;
    for field in ports.values() {
        let value_type = &field.value_type;
        if value_type.canonical_kind != TypeKindIR::Builtin || value_type.canonical_name == "Any" {
            return Err(mysql_error(format!(
                "MySQL emulates FULL JOIN {binding} with UNION ALL, which keeps the column types of builtin types other than Any only; {}.{} has type {}",
                field.qualifier[0], field.name, value_type.declared_name
            )));
        }
    }
    let ports = if ports.is_empty() {
        IndexMap::from([(format!("{name}_0"), key)])
    } else {
        ports
    };
    let select = select_ports(&ports)?;
    let mut parts = vec![select.clone()];
    parts.extend(left);
    parts.extend(["UNION ALL".to_owned(), select]);
    parts.extend(right);
    parts.push(format!("WHERE {unmatched} IS NULL"));
    let mut full_sql = parts.join("\n");
    // MySQL pushes a condition of the rest into both branches (`Column::limited`).
    let conditions = (outer.filter.iter().map(|item| &item.expression)).chain(
        outer
            .joins
            .iter()
            .filter_map(|join| join.condition.as_ref()),
    );
    let reader = emission.facts.reader(relation, "");
    if _field_refs(&conditions.collect::<Vec<_>>())
        .iter()
        .any(|field| {
            ports.get(&field.name).is_some_and(|read| {
                let column = reader.column(read, ordinal);
                field.qualifier == [name.as_str()] && !column.limited.is_empty()
            })
        })
    {
        full_sql.push_str(_EVERY_ROW);
    }
    hold_ports(&name, ports);
    render_mysql_relation(
        &Arc::new(outer),
        sources,
        relations,
        emission,
        false,
        Some(&full_sql),
    )
}

/// The first inputs of a relation, through `ordinal`, and the JOINs between them.
pub fn joined_prefix(relation: &RelationIR, ordinal: usize) -> SqlResultOf<RelationIR> {
    let prefix = RelationIR {
        projections: Vec::new(),
        filter: None,
        group_keys: Vec::new(),
        grouping_sets: Vec::new(),
        result_predicate: None,
        distinct: None,
        qualify: None,
        named_windows: Vec::new(),
        order_by: Vec::new(),
        limit: None,
        inputs: relation.inputs[..=ordinal].to_vec(),
        joins: relation.joins[..ordinal].to_vec(),
        ..relation.clone()
    };
    // The fields of a relation without JOINs name no input; those of its first input here do.
    if ordinal > 0 {
        prefix.__post_init__().map_err(from_py_error)?;
    }
    Ok(prefix)
}

/// The derived table's name avoids each alias of the statement, without case, and each relation of
/// the file, as the rest of `relation` reads it by a symbol of that name; a later derived table of
/// the same `base` that reads this one reuses it.
pub fn derived_name(
    relation: &RelationIR,
    relations: &Relations,
    derived: Option<&str>,
    base: &str,
) -> String {
    if derived.is_some() && relation.source.name.starts_with(base) {
        return relation.source.name.clone();
    }
    // Only a name that begins with `base` can take one, and a file can have thousands of others.
    let near = |name: &&String| {
        !name.is_ascii()
            || (name.get(..base.len())).is_some_and(|start| start.eq_ignore_ascii_case(base))
    };
    let mut used: BTreeSet<String> = _join_aliases(relation)
        .iter()
        .chain(relations.keys().map(|symbol| &symbol.name))
        .filter(near)
        .map(|name| casefold(name))
        .collect();
    generated_name(
        std::iter::once(base.to_owned()).chain((2..).map(|n| format!("{base}{n}"))),
        &mut used,
    )
    .expect("an endless candidate list always has a free name")
}

/// The SELECT of a derived table's ports.
fn select_ports(ports: &IndexMap<String, Arc<FieldRefIR>>) -> SqlResultOf<String> {
    let ports = (ports.iter())
        .map(|(port, field)| {
            Ok(format!(
                "    {} AS {}",
                render_mysql_expression(&ExpressionIR::FieldRefIR(field.clone()))?,
                quote_identifier(port, MYSQL_IDENTIFIER_MAX_CHARACTERS, "identifier")?
            ))
        })
        .collect::<SqlResultOf<Vec<_>>>()?;
    Ok(format!("SELECT\n{}", ports.join(",\n")))
}

/// Holds what MySQL compares the ports of the derived table `name` as.
fn hold_ports(name: &str, ports: IndexMap<String, Arc<FieldRefIR>>) {
    let fields: Vec<_> = (ports.into_iter())
        .map(|(port, field)| (port, ExpressionIR::FieldRefIR(field)))
        .collect();
    crate::sql::mysql_expressions::hold_text_ports(name, &fields);
    hold_numbers(name, fields.iter().map(|(port, field)| (&**port, field)));
}

/// native: the inputs before the RIGHT or FULL JOIN at `position` as one derived table that ends
/// in a LIMIT, which the rest of the relation reads. MySQL would run them once per row of the
/// joined input, with wrong rows (`Ctes::chains`).
fn render_mysql_chain(
    relation: &Arc<RelationIR>,
    position: usize,
    sources: &Sources,
    relations: &Relations,
    derived: Option<&str>,
    emission: &mut MySqlEmission,
) -> SqlResultOf<String> {
    let prefix = joined_prefix(relation, position)?;
    let (from, tests) = render_join_sql(
        &prefix,
        &_join_inputs(&prefix, sources, relations, derived)?,
        &MYSQL,
        None,
        emission.asof_beside_full,
        false,
    )?;
    let name = derived_name(relation, relations, derived, "__pietto_chain");
    let (outer, ports) = _full_outer_stage(relation, position, &name).map_err(as_mysql)?;
    let mut parts = vec![if ports.is_empty() {
        "SELECT 1".to_owned()
    } else {
        select_ports(&ports)?
    }];
    parts.extend(from);
    if !tests.is_empty() {
        parts.push(format!("WHERE {}", render_conjunction_sql(&tests)));
    }
    hold_ports(&name, ports);
    render_mysql_relation(
        &Arc::new(outer),
        sources,
        relations,
        emission,
        false,
        Some(&(parts.join("\n") + _EVERY_ROW)),
    )
}

/// native: the relation from its asof JOIN at `position` on, over the derived table of the rows
/// before it with their latest times (`latest_stage`).
fn render_mysql_latest(
    relation: &Arc<RelationIR>,
    position: usize,
    sources: &Sources,
    relations: &Relations,
    derived: Option<&str>,
    emission: &mut MySqlEmission,
) -> SqlResultOf<String> {
    let name = derived_name(relation, relations, derived, "__pietto_asof");
    let unique = &emission.facts.declared.unique;
    let mut form = emission.facts.latest_rows(relation);
    if form == LatestRows::EachRow
        && hashed_rows(relation, position, relations, unique, &MYSQL).map_err(as_mysql)?
    {
        form = LatestRows::HashedRows;
    }
    let stage = latest_stage(
        relation,
        relations,
        form,
        &name,
        &_join_inputs(relation, sources, relations, derived)?,
        emission.asof_beside_full,
        &MYSQL,
    )
    .map_err(as_mysql)?;
    hold_ports(&name, stage.ports);
    render_mysql_relation(
        &Arc::new(stage.rest),
        sources,
        relations,
        emission,
        false,
        Some(&stage.earlier),
    )
}

/// A `median` or `quantile` whose values have no rank yet.
fn unranked_quantile(expression: &ExpressionIR) -> Option<&Arc<AggregateCallIR>> {
    match expression {
        ExpressionIR::AggregateCallIR(call)
            if matches!(call.function.as_str(), "median" | "quantile")
                && call.arguments.len() < 3 =>
        {
            Some(call)
        }
        _ => None,
    }
}

fn has_quantile(relation: &RelationIR) -> bool {
    source_order(relation_expressions(relation)).any(|item| unranked_quantile(&item).is_some())
}

/// The Int column `port` of the derived table `name`.
fn int_port(
    name: &str,
    symbol: &Arc<SymbolId>,
    port: String,
    span: &Arc<SourceSpan>,
) -> ExpressionIR {
    ExpressionIR::FieldRefIR(Arc::new(FieldRefIR {
        span: span.clone(),
        value_type: int_type(),
        name: port.clone(),
        qualifier: vec![name.to_owned()],
        field: Some(Arc::new(FieldId {
            owner: Some(symbol.clone()),
            name: port,
            input: None,
        })),
    }))
}

/// native: the rows of a relation with a `median` or `quantile` as one derived table, which gives
/// each value its rank among those of its group and their count; the rest of the relation reads
/// the two values of each quantile by them. MySQL has no percentile.
fn render_mysql_ranked(
    relation: &Arc<RelationIR>,
    sources: &Sources,
    relations: &Relations,
    derived: Option<&str>,
    emission: &mut MySqlEmission,
) -> SqlResultOf<String> {
    let name = derived_name(relation, relations, derived, "__pietto_ranked");
    let symbol = Arc::new(SymbolId {
        namespace: SymbolNamespace::Relation,
        name: name.clone(),
    });
    let mut state = FullPorts {
        ordinal: i64::MAX,
        name: &name,
        symbol: symbol.clone(),
        later: false,
        ports: IndexMap::new(),
        fields_by_port: IndexMap::new(),
    };
    let rest = RelationIR {
        joins: Vec::new(),
        inputs: Vec::new(),
        filter: None,
        source: Arc::new(RelationSourceIR {
            target: symbol.clone(),
            name: name.clone(),
            span: relation.source.span.clone(),
        }),
        ..(**relation).clone()
    };
    let mut ranked: Vec<(String, bool)> = Vec::new();
    let mut failed = None;
    let outer = map_expressions(&rest, &mut |item| match item {
        ExpressionIR::FieldRefIR(read) => state.field(read).map(ExpressionIR::FieldRefIR),
        _ => {
            let call = unranked_quantile(item)?;
            let value = call.arguments.first()?;
            let sql = match _render_mysql_expression(value, true) {
                Ok(sql) => sql,
                Err(error) => {
                    failed.get_or_insert(error);
                    return None;
                }
            };
            let at = (ranked.iter().position(|(known, _)| *known == sql)).unwrap_or_else(|| {
                let nullable = value.value_type().nullability != NullabilityIR::NonNull;
                ranked.push((sql, nullable));
                ranked.len() - 1
            });
            let mut call = (**call).clone();
            call.arguments[0] = value.rewrite_field_refs(&mut |read| state.field(read));
            let ports = ["rank", "count"].map(|port| format!("{name}_{port}_{at}"));
            call.arguments
                .extend(ports.map(|port| int_port(&name, &symbol, port, &call.span)));
            Some(ExpressionIR::AggregateCallIR(Arc::new(call)))
        }
    });
    if let Some(error) = failed {
        return Err(error);
    }
    outer.__post_init__().map_err(from_py_error)?;
    let ports = state.fields_by_port;
    let keys = (relation.group_keys.iter())
        .map(|key| Ok(canonical_key(key, render_group_key(key, &KEYS)?)))
        .collect::<SqlResultOf<Vec<_>>>()?;
    let mut columns = select_ports(&ports)?;
    let mut windows = Vec::new();
    for (at, (sql, nullable)) in ranked.iter().enumerate() {
        // The rows of the values and the rows of None are ranked and counted apart. The two
        // functions share a window: MySQL then evaluates its keys once, which took a fifth of the
        // time from a statement with a Text key.
        let mut keys = keys.clone();
        if *nullable {
            keys.push(format!("{sql} IS NULL"));
        }
        let partition = if keys.is_empty() {
            String::new()
        } else {
            format!("PARTITION BY {} ", keys.join(", "))
        };
        let port = |port: &str| quote(&format!("{name}_{port}_{at}"), "identifier");
        let (rank, count, window) = (port("rank")?, port("count")?, port("window")?);
        columns.push_str(&format!(
            ",\n    ROW_NUMBER() OVER {window} AS {rank},\n    COUNT(*) OVER ({window} ROWS BETWEEN UNBOUNDED PRECEDING AND UNBOUNDED FOLLOWING) AS {count}"
        ));
        windows.push(format!("    {window} AS ({partition}ORDER BY {sql})"));
    }
    let mut parts = vec![columns];
    let (from, mut tests) = if relation.joins.is_empty() {
        let input = match derived {
            Some(derived) => format!("(\n{derived}\n)"),
            None => _relation_input_sql(&relation.source.target, sources, relations)?.0,
        };
        let alias = (derived.is_some() || _relation_uses_qualified_fields(relation))
            .then_some(&*relation.source.name);
        let from = format!("FROM {}", _render_input(&input, alias)?);
        (vec![from], Vec::new())
    } else {
        render_join_sql(
            relation,
            &_join_inputs(relation, sources, relations, derived)?,
            &MYSQL,
            None,
            emission.asof_beside_full,
            emission.nullable,
        )?
    };
    parts.extend(from);
    if let Some(filter) = &relation.filter {
        let place = ConditionOf::Statement;
        let filter = compared_existence(&filter.expression, emission.nullable, place);
        tests.push(render_mysql_expression(&filter)?);
    }
    if !tests.is_empty() {
        parts.push(format!("WHERE {}", render_conjunction_sql(&tests)));
    }
    parts.extend(["WINDOW".to_owned(), windows.join(",\n")]);
    hold_ports(&name, ports);
    render_mysql_relation(
        &Arc::new(outer),
        sources,
        relations,
        emission,
        false,
        Some(&parts.join("\n")),
    )
}

/// The ports of a FULL JOIN outer stage (`_full_outer_stage`'s `rewrite` closure state).
struct FullPorts<'a> {
    ordinal: i64,
    name: &'a str,
    symbol: Arc<SymbolId>,
    later: bool,
    ports: IndexMap<Arc<FieldId>, String>,
    fields_by_port: IndexMap<String, Arc<FieldRefIR>>,
}

impl FullPorts<'_> {
    /// `rewrite` of one field reference: a field of an input through the FULL JOIN becomes a
    /// port of the derived table; a field of a later input is renumbered.
    fn field(&mut self, value: &Arc<FieldRefIR>) -> Option<Arc<FieldRefIR>> {
        let field = value.field.as_ref()?;
        let input = field.input.unwrap_or_default();
        if input > self.ordinal {
            return Some(Arc::new(FieldRefIR {
                field: Some(Arc::new(FieldId {
                    input: Some(input - self.ordinal),
                    ..(**field).clone()
                })),
                ..(**value).clone()
            }));
        }
        let count = self.ports.len();
        let port = self
            .ports
            .entry(field.clone())
            .or_insert_with(|| format!("{}_{count}", self.name))
            .clone();
        self.fields_by_port
            .entry(port.clone())
            .or_insert_with(|| value.clone());
        Some(Arc::new(FieldRefIR {
            span: value.span.clone(),
            value_type: value.value_type.clone(),
            name: port.clone(),
            qualifier: vec![self.name.to_owned()],
            field: Some(Arc::new(FieldId {
                owner: Some(self.symbol.clone()),
                name: port,
                input: self.later.then_some(0),
            })),
        }))
    }

    fn renumber(&self, item: i64) -> i64 {
        if item <= self.ordinal {
            0
        } else {
            item - self.ordinal
        }
    }
}

/// py: `sql/mysql_relations.py:735`: the relation after its FULL JOIN `ordinal`, or from the JOIN
/// that follows the input `ordinal`, over its derived table `name`, and each port's field. Ports
/// number in Python's evaluation order: projections, the JOINs from the FULL JOIN on, then
/// filter, GROUP BY keys, HAVING, named windows and ORDER BY.
pub fn _full_outer_stage(
    relation: &RelationIR,
    ordinal: usize,
    name: &str,
) -> SqlResultOf<(RelationIR, IndexMap<String, Arc<FieldRefIR>>)> {
    let symbol = Arc::new(SymbolId {
        namespace: SymbolNamespace::Relation,
        name: name.to_owned(),
    });
    let later = &relation.inputs[ordinal + 1..];
    let offset = ordinal as i64;
    let mut state = FullPorts {
        ordinal: offset,
        name,
        symbol: symbol.clone(),
        later: !later.is_empty(),
        ports: IndexMap::new(),
        fields_by_port: IndexMap::new(),
    };
    let rest = RelationIR {
        joins: relation.joins[ordinal..].to_vec(),
        ..relation.clone()
    };
    let mut outer = map_fields(&rest, &mut |reference| state.field(reference));
    for join in &mut outer.joins {
        let join = Arc::make_mut(join);
        let mut null_extends: Vec<i64> = Vec::new();
        for item in join.null_extends.iter().map(|item| state.renumber(*item)) {
            if !null_extends.contains(&item) {
                null_extends.push(item);
            }
        }
        for hop in &mut join.hops {
            let hop = Arc::make_mut(hop);
            hop.left_input = state.renumber(hop.left_input);
            hop.right_input -= offset;
        }
        join.ordinal -= offset;
        join.source_input = state.renumber(join.source_input);
        join.target_input -= offset;
        join.null_extends = null_extends;
    }
    outer.source = Arc::new(RelationSourceIR {
        target: symbol.clone(),
        name: name.to_owned(),
        span: relation.source.span.clone(),
    });
    outer.inputs = if later.is_empty() {
        Vec::new()
    } else {
        std::iter::once(Arc::new(RelationInputIR {
            ordinal: 0,
            role: RelationInputRoleIR::From,
            target: symbol,
            binding: name.to_owned(),
            visible: true,
            span: relation.source.span.clone(),
        }))
        .chain(later.iter().map(|item| {
            Arc::new(RelationInputIR {
                ordinal: item.ordinal - offset,
                ..(**item).clone()
            })
        }))
        .collect()
    };
    outer.__post_init__().map_err(from_py_error)?;
    Ok((outer, state.fields_by_port))
}

/// py: `sql/mysql_relations.py:833`: the input's FROM SQL and the name that references it
/// unaliased.
pub fn _relation_input_sql(
    target: &Arc<SymbolId>,
    sources: &Sources,
    relations: &Relations,
) -> SqlResultOf<(String, String)> {
    if let Some(source) = sources.get(target) {
        match source.connector.name.as_str() {
            FILE_VALUES => return Ok((values_sql(source)?, "v".to_owned())),
            FILE_SET => return Ok(mysql_rows()),
            _ => {}
        }
        let parts = _mysql_table_name(source)?;
        let sql = parts
            .iter()
            .map(|part| quote(part, "physical table identifier"))
            .collect::<SqlResultOf<Vec<_>>>()?
            .join(".");
        return Ok((sql, parts.last().cloned().unwrap_or_default()));
    }
    if let Some(upstream) = relations.get(target) {
        return Ok((
            quote(&upstream.name, "relation identifier")?,
            upstream.name.clone(),
        ));
    }
    Err(mysql_error(
        "MySQL relation input does not resolve to SourceIR or RelationIR",
    ))
}

/// Give the source that each VALUES relation projects its rows, one cell after the other, as its
/// connector's arguments.
pub fn hold_values(sources: &mut Sources, relations: &Relations, blocks: &FileRelationsIR) {
    for relation in relations.values() {
        let source = sources.get_mut(&relation.source.target);
        if let Some((rows, source)) = blocks.values.get(&relation.name).zip(source) {
            Arc::make_mut(&mut Arc::make_mut(source).connector).arguments = rows.concat();
        }
    }
}

/// A VALUES body as a derived table. Each cell, NULL too, has the declared type, as in a project.
fn values_sql(source: &SourceIR) -> SqlResultOf<String> {
    let fields = &source.row_schema.fields;
    let cell = |field: &RowFieldIR, value: &StaticValue| -> SqlResultOf<String> {
        let literal = render_literal(value)?;
        let digits = field.type_ref.digits.0;
        Ok(match (field.type_ref.canonical_name.as_str(), digits) {
            ("Int" | "Bool", _) => format!("CAST({literal} AS SIGNED)"),
            ("Float", _) => format!("CAST({literal} AS DOUBLE)"),
            ("Text", _) => {
                format!("CAST({literal} AS CHAR CHARACTER SET utf8mb4){BINARY_COLLATE}")
            }
            ("Decimal", Some(DecimalType { precision, scale })) => {
                if scale > 30 {
                    return Err(mysql_error(format!(
                        "MySQL holds at most 30 decimal places: the VALUES column {} has {scale}",
                        field.name
                    )));
                }
                format!("CAST({literal} AS DECIMAL({precision}, {scale}))")
            }
            _ => return Err(mysql_error("Unsupported MySQL VALUES column type")),
        })
    };
    if let Some((first, second)) =
        caseless_duplicate(fields.iter().map(|field| field.name.as_str()))
    {
        return Err(mysql_error(format!(
            "The VALUES columns {first} and {second} have names that MySQL compares without case; rename one of them"
        )));
    }
    let names = (fields.iter())
        .map(|field| quote(&field.name, "column identifier"))
        .collect::<SqlResultOf<Vec<_>>>()?;
    let cells = &source.connector.arguments;
    if cells.is_empty() {
        let columns = (fields.iter().zip(&names))
            .map(|(field, name)| Ok(format!("{} AS {name}", cell(field, &StaticValue::None)?)))
            .collect::<SqlResultOf<Vec<_>>>()?;
        return Ok(format!(
            "(SELECT {} WHERE FALSE) AS `v`",
            columns.join(", ")
        ));
    }
    let rows = cells.chunks(fields.len().max(1)).map(|row| {
        let row = (fields.iter().zip(row))
            .map(|(field, value)| cell(field, value))
            .collect::<SqlResultOf<Vec<_>>>()?;
        let row = format!("ROW({})", row.join(", "));
        hold(row.len())?;
        Ok(row)
    });
    Ok(format!(
        "(VALUES {}) AS `v` ({})",
        rows.collect::<SqlResultOf<Vec<_>>>()?.join(", "),
        names.join(", ")
    ))
}

/// py: `sql/mysql_relations.py:858`: the static `<table>` or `<schema>.<table>` name parts.
pub fn _mysql_table_name(source: &SourceIR) -> SqlResultOf<Vec<String>> {
    let connector = &source.connector;
    let table = match connector.arguments.as_slice() {
        [StaticValue::Str(table)] if connector.name == "mysql.table" && !table.is_empty() => table,
        _ => {
            return Err(mysql_error(
                "MySQL relation emission requires mysql.table(Text)",
            ));
        }
    };
    let parts: Vec<String> = table.split('.').map(str::to_owned).collect();
    if parts.len() > 2 || parts.iter().any(String::is_empty) {
        return Err(mysql_error(
            "MySQL table name must be <table> or <schema>.<table>",
        ));
    }
    Ok(parts)
}

/// An OVER text, and whether it is the window of a FIRST_VALUE that may not meet a LAST_VALUE's.
type WindowText = (String, bool);

/// The windows that several calls of one SELECT read, each declared once under a generated name:
/// MySQL computes each OVER clause that repeats a window's text apart.
pub struct SharedWindows {
    used: BTreeSet<String>,
    /// The OVER texts of the LAST_VALUE calls that `reads_edge` finds.
    last: HashSet<String>,
    /// How many calls read each window.
    calls: HashMap<Arc<WindowText>, usize>,
    declared: Vec<(String, Arc<WindowText>)>,
    /// Whether each MIN and MAX has the form and the window that MySQL reads once, not its own
    /// window alone.
    once: bool,
}

impl SharedWindows {
    fn new(relation: &RelationIR, decision: Option<&NamedWindowLoweringDecision>) -> Self {
        let own = Self::with(relation, decision, false);
        // Both analyses contribute to the statement's rendering budget,
        // even when the window strategies produce identical SQL.
        let found = Self::with(relation, decision, true);
        if found.fits(decision, &own) {
            found
        } else {
            own
        }
    }

    /// Whether MySQL takes so many windows in one SELECT, and they are few or not more than its `own`.
    fn fits(&self, decision: Option<&NamedWindowLoweringDecision>, own: &Self) -> bool {
        let named = decision.map_or(0, |decision| decision.emission_declarations.len());
        let others = (self.calls.keys()).filter(|window| !window.0.starts_with('`'));
        named + others.count() <= MAX_WINDOWS
            && self.calls.len() <= own.calls.len().max(MORE_WINDOWS)
    }

    fn with(
        relation: &RelationIR,
        decision: Option<&NamedWindowLoweringDecision>,
        once: bool,
    ) -> Self {
        let named = decision.map_or(&[][..], |decision| &decision.emission_declarations);
        let calls = || {
            (relation.projections.iter())
                .map(|projection| &projection.expression)
                .filter(|expression| is_window(expression))
        };
        let mut windows = Self {
            used: named.iter().map(|item| casefold(&item.name)).collect(),
            last: HashSet::new(),
            calls: HashMap::new(),
            declared: Vec::new(),
            once,
        };
        let last = calls().map(|call| windows.read(call));
        windows.last = (last.filter(|call| call.reads_edge("last_value")))
            .filter_map(|call| window_over(&call.call, decision).ok())
            .collect();
        let mut held = 0;
        for call in calls() {
            // One value can hold several calls. What fails here fails again where the projection
            // is written, and so does a SELECT whose windows alone pass the limit.
            let call = &windows.read(call);
            let written = windows.over(call, decision).and_then(|window| {
                let whole = call.whole()?;
                let beside = whole.as_ref().map_or("", |whole| &whole.0);
                let sql = output_sql(&call.call, call.sql(&window.0, beside)?);
                Ok((sql, [Some(window), whole]))
            });
            let Ok((sql, read)) = written else {
                continue;
            };
            for window in read.into_iter().flatten() {
                let found = sql.matches(&format!(" OVER {}", window.0)).count();
                if !windows.calls.contains_key(&window) {
                    held += window.0.len();
                }
                if held > OUTPUT_LIMIT_BYTES {
                    return windows;
                }
                *windows.calls.entry(Arc::new(window)).or_default() += found;
            }
        }
        windows
    }

    /// The window of a call. Where a FIRST_VALUE and a LAST_VALUE read one name over a ROWS frame
    /// that starts at the current row, MySQL 8.4.12 gives the frame's last row as its first: the
    /// FIRST_VALUE has its whole window apart, also from an authored one.
    fn over(
        &self,
        read: &WindowRead,
        decision: Option<&NamedWindowLoweringDecision>,
    ) -> SqlResultOf<WindowText> {
        let over = window_over(&read.call, decision)?;
        if read.reads_edge("first_value") && self.last.contains(&over) {
            return Ok((whole_window(&read.call)?, true));
        }
        Ok((over, false))
    }

    /// What the SQL of a window call reads.
    fn read(&self, expression: &ExpressionIR) -> WindowRead {
        let running = match expression {
            ExpressionIR::AggregateWindowCallIR(call) if self.once => sorted_extreme(call),
            _ => None,
        };
        let running = running.map(|call| ExpressionIR::AggregateWindowCallIR(Arc::new(call)));
        WindowRead {
            call: running.unwrap_or_else(|| expression.clone()),
            once: self.once,
        }
    }

    /// The name by which several calls read a window; None for the name of an authored window and
    /// for a window that one call reads.
    fn name(&mut self, window: &WindowText) -> SqlResultOf<Option<String>> {
        let Some((window, _)) = self.calls.get_key_value(window) else {
            return Ok(None);
        };
        let name = match self
            .declared
            .iter()
            .find(|(_, declared)| declared == window)
        {
            Some((name, _)) => name.clone(),
            None => {
                let name = generated(
                    std::iter::once("__pietto_window".to_owned())
                        .chain((2..).map(|n| format!("__pietto_window{n}"))),
                    &mut self.used,
                );
                self.declared.push((name.clone(), window.clone()));
                name
            }
        };
        Ok(Some(format!("`{name}`")))
    }
}

/// A window call as its SQL reads it: a MIN or MAX as `SharedWindows::once` says.
struct WindowRead {
    call: ExpressionIR,
    once: bool,
}

impl WindowRead {
    /// The parts of a MIN or MAX.
    fn parts(&self) -> SqlResultOf<Option<Vec<Part>>> {
        match &self.call {
            ExpressionIR::AggregateWindowCallIR(call) => window_extreme(call, self.once),
            _ => Ok(None),
        }
    }

    /// The window of the whole partition that a MIN or MAX reads beside its own or for it.
    fn whole(&self) -> SqlResultOf<Option<WindowText>> {
        let whole = (self.parts()?).is_some_and(|parts| parts.contains(&Part::Whole));
        let text = || Ok((whole_partition(window_spec_of(&self.call))?, false));
        whole.then(text).transpose()
    }

    /// Whether the call is `function` over a ROWS frame that starts at the current row, or a MIN or
    /// MAX whose SQL calls a LAST_VALUE there.
    // server fault: first-value-beside-last-value
    fn reads_edge(&self, function: &str) -> bool {
        let last = || matches!(self.parts(), Ok(Some(parts)) if parts.contains(&Part::Last));
        let calls = match &self.call {
            ExpressionIR::WindowCallIR(call) => call.identity.name == function,
            _ => function == "last_value" && last(),
        };
        calls
            && (window_spec_of(&self.call).frame.as_ref()).is_some_and(|frame| {
                frame.unit == WindowFrameUnitIR::Rows
                    && (frame.start.kind == WindowFrameBoundKindIR::CurrentRow
                        || frame.start.offset.as_ref().and_then(int_literal) == Some(0))
            })
    }

    /// The SQL of the call over `over`, and of a MIN or MAX over `whole` too.
    fn sql(&self, over: &str, whole: &str) -> SqlResultOf<String> {
        match &self.call {
            ExpressionIR::WindowCallIR(call) => render_mysql_window_call(call, Some(over)),
            ExpressionIR::AggregateWindowCallIR(call) => {
                let parts = self.parts()?;
                let extreme = parts.as_ref().map(|parts| (&parts[..], whole));
                render_mysql_aggregate_window_call(call, Some(over), extreme)
            }
            _ => unreachable!("only window calls have an OVER clause"),
        }
    }
}

/// The OVER text of a window call: its use of an authored window that the statement declares, or
/// its whole window.
fn window_over(
    expression: &ExpressionIR,
    decision: Option<&NamedWindowLoweringDecision>,
) -> SqlResultOf<String> {
    if named_use_of(expression).is_some() {
        let Some(decision) = decision else {
            return Err(mysql_error(
                "named window call requires one relation strategy",
            ));
        };
        if matches!(
            decision.strategy,
            NamedWindowLoweringStrategy::NativePreserve
                | NamedWindowLoweringStrategy::NativeReorder
        ) {
            return _render_named_over(expression);
        }
    }
    whole_window(expression)
}

fn whole_window(expression: &ExpressionIR) -> SqlResultOf<String> {
    window_text(window_spec_of(expression))
}

/// A relation without its order and its LIMIT whose MIN and MAX calls are read in two SELECTs.
struct LastOfTies {
    /// It with the values over the rows up to each, beside the place of the row in its partition.
    inner: Arc<RelationIR>,
    /// The SELECT that takes those of the last of the rows that tie, before and after the SQL of
    /// `inner`.
    open: String,
    close: String,
}

/// The derived table of `last_of_ties`.
const TIES: &str = "__pietto_ties";

/// native: `relation` where several MIN and MAX calls read one window that MySQL reads once
/// (`mysql_edges::running`) but for the rows that tie. None without one, where the outputs are no
/// columns of a derived table or where the inner SELECT would have too many windows (`fits`).
fn last_of_ties(relation: &Arc<RelationIR>) -> SqlResultOf<Option<LastOfTies>> {
    #[derive(Default)]
    struct Window<'r> {
        calls: HashSet<(&'r str, String)>,
        tied: Vec<(usize, Arc<AggregateWindowCallIR>)>,
    }
    let mut windows: IndexMap<String, Window<'_>> = IndexMap::new();
    for (place, item) in relation.projections.iter().enumerate() {
        let ExpressionIR::AggregateWindowCallIR(call) = &item.expression else {
            continue;
        };
        let Some((running, tied)) = running_extreme(call) else {
            continue;
        };
        // What fails here fails where the call is written.
        if let (Ok(over), Ok(value)) = (
            window_text(&running.spec),
            render_mysql_expression(&call.arguments[0]),
        ) {
            let window = windows.entry(over).or_default();
            window.calls.insert((&call.function, value));
            window.tied.extend(tied.then(|| (place, Arc::new(running))));
        }
    }
    windows.retain(|_, window| window.calls.len() > 1 && !window.tied.is_empty());
    let named = (relation.projections.iter()).all(|output| {
        let characters = (output.name.as_ref()).map_or(0, |name| name.chars().count());
        (1..=MYSQL_IDENTIFIER_MAX_CHARACTERS).contains(&characters)
    });
    if windows.is_empty()
        || !named
        || relation.distinct.is_some()
        || _caseless_duplicate_outputs(relation).is_some()
    {
        return Ok(None);
    }
    let mut inner = (**relation).clone();
    inner.order_by.clear();
    let limit = inner.limit.take();
    let mut stage = OuterStage::new(relation, TIES);
    let mut read = HashMap::new();
    let mut declared = Vec::new();
    for (number, window) in windows.into_values().enumerate() {
        let name = match number {
            0 => "`__pietto_window`".to_owned(),
            _ => format!("`__pietto_window{}`", number + 1),
        };
        let spec = &window.tied[0].1.spec;
        let mut place = |function: &str| {
            let identity = WindowFunctionIdentityIR {
                namespace: Vec::new(),
                name: function.to_owned(),
                role: WindowFunctionRoleIR::WindowFunction,
            };
            stage.port(&ExpressionIR::WindowCallIR(Arc::new(WindowCallIR {
                span: spec.span.clone(),
                value_type: int_type(),
                identity: Arc::new(identity),
                arguments: Vec::new(),
                spec: spec.clone(),
                null_treatment: None,
                null_treatment_is_explicit: false,
                nth_direction: None,
                nth_direction_is_explicit: false,
                named_use: None,
            })))
        };
        let [rank, row] = ["rank", "row_number"].map(&mut place);
        // By an output that is the key MySQL takes a condition of a reader into the derived table.
        let of = |key: &ExpressionIR, stage: &mut OuterStage| {
            let mut outputs = relation.projections.iter();
            match outputs.find(|output| is_key(key, &output.expression)) {
                Some(output) => ExpressionIR::FieldRefIR(Arc::new(FieldRefIR {
                    span: key.span().clone(),
                    value_type: key.value_type().clone(),
                    name: output.name.clone().unwrap_or_default(),
                    qualifier: Vec::new(),
                    field: None,
                })),
                None => stage.outer(key, false),
            }
        };
        let keys = spec.partition_by.iter();
        let mut keys: Vec<_> = keys.map(|key| of(key, &mut stage)).collect();
        keys.push(ExpressionIR::FieldRefIR(rank));
        declared.push((name.clone(), keys, row));
        for (place, call) in window.tied {
            let output = Arc::make_mut(&mut inner.projections[place]);
            output.expression = ExpressionIR::AggregateWindowCallIR(call);
            read.insert(place, name.clone());
        }
    }
    let selected = relation.projections.iter().enumerate();
    let selected = selected.map(|(place, output)| {
        let column = quote(output.name.as_deref().unwrap_or(""), "select-list alias")?;
        Ok(match read.get(&place) {
            Some(name) => format!("    FIRST_VALUE({column}) OVER {name} AS {column}"),
            None => format!("    {column}"),
        })
    });
    let selected = selected.collect::<SqlResultOf<Vec<_>>>()?.join(",\n");
    let columns = (stage.hidden.iter()).filter_map(|p| Some((p.name.as_deref()?, &p.expression)));
    hold_numbers(&relation.name, columns);
    let declared = declared.iter().map(|(name, keys, row)| {
        let partition = render_mysql_window_components(keys, &[], None)?.concat();
        let row = quote(&row.name, "select-list alias")?;
        Ok(format!(
            "    {name} AS ({partition} ORDER BY {row} DESC ROWS UNBOUNDED PRECEDING)"
        ))
    });
    let declared = declared.collect::<SqlResultOf<Vec<_>>>()?.join(",\n");
    inner.projections.append(&mut stage.hidden);
    let inner = Arc::new(inner);
    let [own, found] = [relation, &inner].map(|relation| {
        let decision = decide_named_window_lowering(relation, WindowTargetDialect::Mysql)?;
        let windows = SharedWindows::with(relation, decision.as_deref(), false);
        Ok((windows, decision))
    });
    let ((own, _), (found, decision)) = (own?, found?);
    if !found.fits(decision.as_deref(), &own) {
        return Ok(None);
    }
    let table = quote(&stage.derived, "derived table alias")?;
    let mut close = format!("\n) AS {table}\nWINDOW\n{declared}");
    if let Some(limit) = limit {
        close.push_str(&format!("\nLIMIT {}", render_limit(limit.value, &MYSQL)?));
    }
    Ok(Some(LastOfTies {
        inner,
        open: format!("SELECT\n{selected}\nFROM (\n"),
        close,
    }))
}

/// py: `sql/mysql_relations.py:875`
pub fn _render_projection(
    expression: &ExpressionIR,
    name: Option<&str>,
    direct: bool,
    collated: bool,
    named_decision: Option<&NamedWindowLoweringDecision>,
    windows: &mut SharedWindows,
) -> SqlResultOf<String> {
    if is_window(expression) && name.is_none() {
        return Err(mysql_error(
            "MySQL window projections require an explicit alias",
        ));
    }
    let sql = if is_window(expression) {
        let read = windows.read(expression);
        let window = windows.over(&read, named_decision)?;
        let name = windows.name(&window)?.unwrap_or(window.0);
        let whole = match read.whole()? {
            Some(whole) => windows.name(&whole)?.unwrap_or(whole.0),
            None => String::new(),
        };
        read.sql(&name, &whole)?
    } else {
        render_mysql_output(expression, direct)?
    };
    let sql = output_sql(expression, sql) + if collated { BINARY_COLLATE } else { "" };
    match name {
        None => Ok(sql),
        Some(name) => Ok(format!(
            "{sql} AS {}",
            quote_identifier(name, MYSQL_ALIAS_MAX_CHARACTERS, "select-list alias")?
        )),
    }
}

/// py: `sql/mysql_relations.py:912`
pub fn _render_named_over(expression: &ExpressionIR) -> SqlResultOf<String> {
    let Some(named) = named_use_of(expression) else {
        return Err(mysql_error("native named OVER requires named use evidence"));
    };
    let spec = window_spec_of(expression);
    let local = &named.local_spec;
    let mut frame = local.frame.as_ref();
    if frame.is_none()
        && let Some(effective) = &spec.frame
        && !effective.frame_is_explicit
    {
        frame = Some(effective);
    }
    let components = render_mysql_window_components(&local.partition_by, &local.order_by, frame)?;
    let reference = quote(&named.reference_spelling, "named window identifier")?;
    if components.is_empty() {
        return Ok(if named.occurrence.kind == WindowUseKindIR::NamedExtended {
            format!("({reference})")
        } else {
            reference
        });
    }
    Ok(format!("({reference} {})", components.join(" ")))
}

/// py: `sql/mysql_relations.py:942`
pub fn _render_named_declaration(declaration: &NamedWindowDeclarationIR) -> SqlResultOf<String> {
    let components = render_mysql_window_components(
        &declaration.local_spec.partition_by,
        &declaration.local_spec.order_by,
        declaration.local_spec.frame.as_ref(),
    )?;
    let mut parts = Vec::new();
    if let Some(base) = &declaration.base {
        parts.push(quote(&base.spelling, "named window identifier")?);
    }
    parts.extend(components);
    let name = quote(&declaration.name, "named window identifier")?;
    Ok(format!("{name} AS ({})", parts.join(" ")))
}

// py: `sql/mysql_relations.py:967`-`1116` `_validate_grouped_relation`,
// `_validate_grouped_order_by`, `_validate_window_clause_boundaries`, `_group_key_fields`,
// `_render_group_key`, `_render_limit` and `_render_order_item` are the PostgreSQL module's
// with the MySQL target: `relations::validate_grouped_relation` and siblings with `MYSQL`.

#[cfg(test)]
mod tests {
    use std::slice::from_ref;

    use pietto_ir::ir::model::DefinitionIR;
    use pietto_ir::oracle_codec::{dec_ScriptIR, get, parse};

    use super::*;
    use crate::sql::render::statement;

    /// The reads of a relation stop at the output limit before one of them is written.
    #[test]
    fn the_reads_of_a_relation_stop_at_the_output_limit() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/ir.jsonl");
        let scripts = std::fs::read_to_string(path).unwrap();
        let item = (scripts.lines())
            .flat_map(|line| dec_ScriptIR(get(&parse(line), "ir")).definitions)
            .find_map(|definition| match definition {
                DefinitionIR::RelationIR(item) => Some(item),
                _ => None,
            })
            .unwrap();
        let body = "SELECT 1 AS `v`".to_owned();
        let read = format!("SELECT 1 FROM `{}`", item.name);
        let once = vec![read.as_str(); 100].join(" UNION ALL ");
        for (limit, written) in [(200_000, true), (4_000, false)] {
            let (mut bodies, mut sql) = (vec![body.clone()], once.clone());
            let refused = statement(0, limit, || {
                repeat_reads(from_ref(&item), &[true], &mut bodies, &mut sql)?;
                Ok(String::new())
            });
            let kind = refused.err().map(|error| error.kind);
            assert_eq!(kind, (!written).then_some(SqlErrorKind::OutputLimit));
            assert_eq!(sql.matches("LIMIT").count(), if written { 100 } else { 0 });
        }
    }
}
