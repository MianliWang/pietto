//! Mirror of `pietto.sql.sqlite_relations` (`src/pietto/sql/sqlite_relations.py`, 402 lines;
//! Pietto 191f0eed): SQLite rendering of one single-file table or query (D78.01, PL.47) with those
//! that it reads as CTEs, every field qualified with the table name, or after a JOIN with its
//! input's name; each other form raises `SqliteRenderError`.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use pietto_ir::ir::model::{
    AggregateCallIR, AggregateWindowCallIR, BetweenIR, BinaryIR, CallIR, ComparisonIR,
    ExpressionIR, FieldId, FieldRefIR, FileRelationsIR, JoinIR, JoinKindIR, NullabilityIR,
    OrderDirectionIR, OrderItemIR, ProjectionIR, RelationIR, SourceIR, StaticValue, SymbolId,
    TypeKindIR, TypeRefIR, UnaryIR, WindowCallIR, WindowFrameBoundIR, WindowFrameBoundKindIR,
    WindowFrameExclusionIR, WindowFrameUnitIR, WindowNthDirectionIR, WindowNullTreatmentIR,
    WindowSpecIR, aggregate_call_contract,
};
use pietto_semantic::semantic::times::MAX_DURATION;

use crate::sql::decimals;
use crate::sql::expressions::{is_untyped_null, or_zero};
use crate::sql::failures::DURATION_OVERFLOW;
use crate::sql::filter_guards::columns;
use crate::sql::grouping_sets::{AND_THE_ROWS_OF, TOTALLED, branches};
use crate::sql::joins::{JoinTarget, render_conjunction_sql, render_join_sql};
use crate::sql::latest_rows::asof_rows;
use crate::sql::mysql_relations::_caseless_duplicate_outputs;
use crate::sql::null_order::{NullOrderDialect, null_order_sql};
use crate::sql::relations::{
    _exists_reads, _qualify_outer_stage, _relation_dependencies, _validate_exists_targets,
    Relations, Sources, casefold, generated, group_key_fields, is_key, one_zero,
    relation_expressions, render_group_key, render_order_item, select_keyword, set_reads,
    source_order,
};
use crate::sql::render::{self, FILE_ONE_ZERO, SqlError, SqlResultOf, from_py_error};
use crate::sql::sets::render_sqlite_set;
use crate::sql::sqlite_calendar::{
    calendar_form, calendar_levels, calendar_name, calendar_range, duration_form, is_counted,
    joins, leaves_range, spelled_literal,
};
use crate::sql::sqlite_ctes::{
    Ctes, Place, Way, early, fields_read, last_input, null_keys, order_value, read_outputs,
    same_key, way,
};
use crate::sql::sqlite_order::{JoinOrder, Lookup, Unique, fixed, is_column, sides};
use crate::sql::sqlite_parser::{MAX_PARSER_DEPTH, MAX_TABLE_READS, parser_depth, table_reads};
use crate::sql::sqlite_range::{self as range, Bounds};
use crate::sql::sqlite_render::{
    HIDDEN, check_derived_name, early_range, glob_pattern, moves_null, padding, quote_identifier,
    render_literal, sqlite_error,
};
use crate::sql::sqlite_stages::{Alone, holds_window, staged, with_group_tests};
use crate::sql::sqlite_times::{is_time_call, time_call, time_calls};

/// py: `sql/sqlite_relations.py:52`
pub const _VALUE_TYPES: &[&str] = &[
    "Int",
    "Text",
    "Bool",
    "Float",
    "Date",
    "Timestamp",
    "Duration",
];
/// py: `sql/sqlite_relations.py:53`
pub const _EXTREMA_TYPES: &[&str] = &["Int", "Float", "Date", "Timestamp", "Duration"];
/// py: `sql/sqlite_relations.py:55`
pub const _COMPARISONS: &[(&str, &str)] = &[
    ("==", "="),
    ("!=", "<>"),
    ("<", "<"),
    ("<=", "<="),
    (">", ">"),
    (">=", ">="),
    // Of [`_Statement::carried`] alone.
    ("is", "IS"),
];
/// py: `sql/sqlite_relations.py:56`
pub const _CONNECTIVES: &[(&str, &str)] = &[("and", "AND"), ("or", "OR")];
/// py: `sql/sqlite_relations.py:57`
pub const _EXTREMA: &[(&str, &str)] = &[("min", "MIN"), ("max", "MAX")];

/// py: `sql/sqlite_relations.py:66`: what each expression outside the subset is called in its
/// refusal.
pub fn _forms(expression: &ExpressionIR) -> String {
    match expression {
        ExpressionIR::WindowCallIR(call) => format!("window {}", call.identity.name),
        other => other.class_name().to_owned(),
    }
}

fn lookup(table: &[(&str, &'static str)], key: &str) -> Option<&'static str> {
    table
        .iter()
        .find(|(name, _)| *name == key)
        .map(|(_, value)| *value)
}

/// SQLite puts NULL first in ascending order, so each key states the place of NULL.
fn order_words(direction: OrderDirectionIR, nulls_first: bool) -> String {
    let descending = direction == OrderDirectionIR::Desc;
    let order = null_order_sql(NullOrderDialect::Written, descending, nulls_first, true);
    format!("{}{}", direction.value(), order.suffix())
}

fn null_literal(expression: &ExpressionIR) -> bool {
    matches!(expression, ExpressionIR::LiteralIR(literal) if matches!(literal.value, StaticValue::None))
}

fn typed_or_null(expression: &ExpressionIR, expected: &str) -> bool {
    null_literal(expression) || expression.value_type().canonical_name == expected
}

/// The type among the operands of a test as which it reads another: `Date` or `Timestamp`, where a
/// Text literal spells such a value, or `Float`, where an Int is the nearest one.
pub(crate) fn read_as<'e>(operands: impl IntoIterator<Item = &'e ExpressionIR>) -> Option<&'e str> {
    (operands.into_iter())
        .map(|operand| operand.value_type().canonical_name.as_str())
        .find(|tag| matches!(*tag, "Date" | "Timestamp" | "Float"))
}

fn text_literal(expression: &ExpressionIR) -> Option<&str> {
    match expression {
        ExpressionIR::LiteralIR(literal) => match &literal.value {
            StaticValue::Str(text) => Some(text),
            _ => None,
        },
        _ => None,
    }
}

/// Whether a test beside the `tag` of [`read_as`] reads `operand`, an Int, as a Float. SQLite's own
/// comparison of the two is exact, which no other target's is.
pub(crate) fn floated(operand: &ExpressionIR, tag: Option<&str>) -> bool {
    tag == Some("Float") && operand.value_type().canonical_name == "Int"
}

/// Whether `node` compares its operands, and so reads them by the tag of [`read_as`].
pub(crate) fn is_test(node: &ExpressionIR) -> bool {
    match node {
        ExpressionIR::ComparisonIR(_)
        | ExpressionIR::BetweenIR(_)
        | ExpressionIR::MembershipIR(_) => true,
        ExpressionIR::CallIR(call) => matches!(&*call.callee, "nullif" | "same_value"),
        _ => false,
    }
}

/// The type that a test beside the `tag` of [`read_as`] reads `operand` as.
fn kind<'e>(operand: &'e ExpressionIR, tag: Option<&'e str>) -> &'e str {
    match tag {
        Some(tag) if floated(operand, Some(tag)) => tag,
        Some(tag @ ("Date" | "Timestamp")) if text_literal(operand).is_some() => tag,
        _ => &operand.value_type().canonical_name,
    }
}

/// The two tests of a range whose pairs compare by themselves (`decimals::two_tests`).
fn split(range: &BetweenIR) -> Option<ExpressionIR> {
    let test = |operator: &str, bound: &ExpressionIR| {
        ExpressionIR::ComparisonIR(Arc::new(ComparisonIR {
            span: range.span.clone(),
            value_type: range.value_type.clone(),
            left: range.value.clone(),
            operator: operator.to_owned(),
            right: bound.clone(),
        }))
    };
    decimals::two_tests(range).then(|| {
        ExpressionIR::BinaryIR(Arc::new(BinaryIR {
            span: range.span.clone(),
            value_type: range.value_type.clone(),
            left: test(">=", &range.lower),
            operator: "and".to_owned(),
            right: test("<=", &range.upper),
        }))
    })
}

/// The calendar name of `call` and the unit of a `date_trunc`.
pub(crate) fn calendar(call: &CallIR) -> (&str, Option<&str>) {
    let unit = call.arguments.first().and_then(text_literal);
    let result = &call.value_type.canonical_name;
    (calendar_name(&call.callee, result, unit), unit)
}

/// The SQL of a calendar call or of an operation with a `Duration` ([`calendar_form`]).
pub(crate) fn call_form(call: &CallIR, guarded: bool) -> Option<(Vec<(String, usize)>, String)> {
    let (name, unit) = calendar(call);
    let counted = |at: usize| matches!(call.arguments.get(at), Some(ExpressionIR::CallIR(moved)) if is_counted(&moved.callee));
    duration_form(name, counted, guarded).or_else(|| calendar_form(name, unit, guarded))
}

/// The two operands that `+`, `-` or `*` joins in the SQL of `call`.
pub(crate) fn joined(call: &CallIR) -> Option<[&ExpressionIR; 2]> {
    match &call.arguments[..] {
        [left, right] if joins(calendar(call).0) => Some([left, right]),
        _ => None,
    }
}

/// The most tables that SQLite joins, and the most levels that it reads in one expression.
pub(crate) const TABLES: usize = 64;
const LEVELS: usize = 1000;
/// One row more, beside those of a CTE. SQLite keeps the order of a CROSS JOIN, not of this one.
const ONE_ROW: &str = "INNER JOIN (SELECT 1)";
/// `abs` of the least integer: SQLite's own `integer overflow`.
pub const OVERFLOW: &str = "ABS(-9223372036854775807 - 1)";
/// The call that stands for a value in a subquery of its own ([`_Statement::alone`]).
const ALONE: &str = "alone";
const FINITE: &str = "BETWEEN -1.7976931348623157e308 AND 1.7976931348623157e308";

/// The levels of the SQL of `expression`, or a few more.
fn levels(expression: &ExpressionIR) -> usize {
    let nested = expression.nested_expressions();
    own_levels(expression) + nested.into_iter().map(levels).max().unwrap_or(0)
}

/// The levels of the `any(...)` tests inside one another in `expression`. SQLite counts those of each
/// on top of the levels of the expression that holds it.
fn stacked(expression: &ExpressionIR) -> usize {
    match expression {
        ExpressionIR::ExistsIR(test) => levels(&test.predicate) + stacked(&test.predicate),
        _ => (expression.nested_expressions().into_iter().map(stacked))
            .max()
            .unwrap_or(0),
    }
}

/// Those of the operation of `expression` itself.
pub(crate) fn own_levels(expression: &ExpressionIR) -> usize {
    match expression {
        ExpressionIR::BinaryIR(node) if lookup(_CONNECTIVES, &node.operator).is_none() => {
            3 + usize::from(holds_exists(expression))
        }
        ExpressionIR::BinaryIR(node) if checked(&node.right) => 2,
        ExpressionIR::BetweenIR(range) => {
            1 + usize::from(checked(&range.upper)) + usize::from(decimals::two_tests(range))
        }
        ExpressionIR::UnaryIR(node)
            if node.operator == "-" && node.value_type.canonical_name == "Int" =>
        {
            3
        }
        ExpressionIR::CallIR(call) if call.callee == "concat" => {
            let n = call.arguments.len();
            n.min(n.max(1).ilog2() as usize + 2)
        }
        ExpressionIR::CallIR(call) => {
            calendar_levels(calendar(call).0).map_or(2, usize::from)
                + usize::from(joined(call).is_some() && holds_exists(expression))
        }
        ExpressionIR::ExistsIR(_) => 2,
        _ => 1,
    }
}

/// The tests that `and` joins at the top of `condition`.
pub(crate) fn tests(condition: &ExpressionIR) -> Vec<&ExpressionIR> {
    match condition {
        ExpressionIR::BinaryIR(node) if node.operator == "and" => {
            [tests(&node.left), tests(&node.right)].concat()
        }
        _ => vec![condition],
    }
}

/// Can SQLite write a constant of one test into another when it takes a SELECT into its
/// reader? Follow the tested column through plain projections. At each SELECT, expand only the
/// other tests' reads of that same input, including expressions that hide the tested column.
/// An output without a single definition (a set operation) keeps the guard.
pub fn guard_column<S: Copy, I: Ord + Copy, F: Ord + Copy, E>(
    mut select: S,
    mut column: (I, F),
    tests: impl Fn(S) -> Vec<E>,
    input: impl Fn(S, I) -> Option<S>,
    output: impl Fn(S, F) -> Option<E>,
    field: impl Fn(&E) -> Option<(I, F)>,
    children: impl Fn(&E) -> Vec<E>,
) -> bool {
    let reads = |mut open: Vec<E>| {
        let mut found = Vec::new();
        while let Some(node) = open.pop() {
            if let Some(read) = field(&node) {
                found.push(read);
            } else {
                open.extend(children(&node));
            }
        }
        found
    };
    // The equality itself reads the column once. A test outside these clauses, such as
    // an EXISTS in an output, needs the guard unless we can account for its other reads.
    let mut all = reads(tests(select));
    let Some(own) = all.iter().position(|read| *read == column) else {
        return true;
    };
    all.swap_remove(own);
    let mut others: BTreeSet<_> = all.into_iter().collect();
    loop {
        if others.contains(&column) {
            return true;
        }
        let Some(next) = input(select, column.0) else {
            return false;
        };
        let Some(value) = output(next, column.1) else {
            return true;
        };
        let Some(alias) = field(&value) else {
            return false;
        };
        let mut below: BTreeSet<_> = reads(tests(next)).into_iter().collect();
        for (source, name) in others {
            if source == column.0 {
                let Some(value) = output(next, name) else {
                    return true;
                };
                below.extend(reads(vec![value]));
            }
        }
        others = below;
        select = next;
        column = alias;
    }
}

pub(crate) fn holds_aggregate(expression: &ExpressionIR) -> bool {
    matches!(expression, ExpressionIR::AggregateCallIR(_))
        || (expression.nested_expressions().into_iter()).any(holds_aggregate)
}

pub(crate) fn holds_exists(expression: &ExpressionIR) -> bool {
    matches!(expression, ExpressionIR::ExistsIR(_))
        || (expression.nested_expressions().into_iter()).any(holds_exists)
}

/// Whether the SQL of `expression` is 0, 1 or NULL. A column of a table can hold another number, which
/// SQLite takes for true.
fn is_truth(expression: &ExpressionIR) -> bool {
    match expression {
        ExpressionIR::ComparisonIR(_)
        | ExpressionIR::BetweenIR(_)
        | ExpressionIR::MembershipIR(_)
        | ExpressionIR::IsNullIR(_)
        | ExpressionIR::ExistsIR(_) => true,
        ExpressionIR::BinaryIR(node) => lookup(_CONNECTIVES, &node.operator).is_some(),
        ExpressionIR::UnaryIR(node) => node.operator == "not",
        _ => false,
    }
}

/// Whether [`_Statement::alone`] has put an operand of `expression` into a subquery.
fn stands_alone(expression: &ExpressionIR) -> bool {
    matches!(expression, ExpressionIR::CallIR(call) if call.callee == ALONE)
        || (expression.nested_expressions().into_iter()).any(stands_alone)
}

/// Whether the SQL of `expression` holds a check, so that it can fail the statement.
pub(crate) fn checked(expression: &ExpressionIR) -> bool {
    checked_with(expression, None)
}

fn checked_with(expression: &ExpressionIR, values: Option<&ValueRanges>) -> bool {
    fails_with(expression, values)
        || (expression.nested_expressions().into_iter()).any(|part| checked_with(part, values))
}

/// Whether the operation of `expression` itself writes none.
pub(crate) fn holds(expression: &ExpressionIR) -> bool {
    !fails(expression)
}

/// Whether the operation of `expression` itself writes a check.
pub(crate) fn fails(expression: &ExpressionIR) -> bool {
    fails_with(expression, None)
}

fn fails_with(expression: &ExpressionIR, values: Option<&ValueRanges>) -> bool {
    let int = expression.value_type().canonical_name == "Int";
    let proved = || range::inside(&bounds_with(expression, 32, values));
    match expression {
        // A `Duration` operation that can leave the range is a call (`sqlite_times`).
        ExpressionIR::BinaryIR(node) => {
            lookup(_CONNECTIVES, &node.operator).is_none()
                && expression.value_type().canonical_name != "Duration"
                && !(int && proved())
        }
        ExpressionIR::UnaryIR(node) => int && node.operator == "-" && !proved(),
        ExpressionIR::CallIR(call) => {
            int && call.callee == "abs" && !proved() || leaves_range(calendar(call).0)
        }
        ExpressionIR::AggregateCallIR(call) => match call.function.as_str() {
            "sum" | "filtered_sum" => true,
            "avg" => (call.arguments.iter()).any(|x| x.value_type().canonical_name == "Float"),
            _ => false,
        },
        _ => false,
    }
}

/// Whether an operand of an arithmetic operation holds a check that SQLite would skip beside a
/// NULL, as it does an operand with a subquery. Its SQL then reads both operands first.
pub(crate) fn skips_beside_null(operands: [&ExpressionIR; 2]) -> bool {
    (operands.iter()).any(|operand| checked(operand) && holds_exists(operand))
}

/// Whether SQLite can leave out `operand`, one of two that the SQL joins, beside a NULL in the `other`:
/// it does so with one that holds a subquery.
pub(crate) fn can_skip(operand: &ExpressionIR, other: &ExpressionIR) -> bool {
    holds_exists(operand) && !known(other, false)
}

/// The start of a CASE whose test runs the checks of both operands.
fn null_beside(left: &str, right: &str) -> String {
    format!("({left} IS NULL) + ({right} IS NULL) THEN NULL")
}

/// Only columns read directly from a VALUES body have these bounds. A computed
/// column with the same name or a different owner cannot borrow them.
type ValueRanges = HashMap<Arc<SymbolId>, HashMap<String, Bounds>>;

fn value_ranges(statement: &[Arc<RelationIR>], blocks: &FileRelationsIR) -> ValueRanges {
    let mut ranges = ValueRanges::new();
    if blocks.values.is_empty() {
        return ranges;
    }
    for relation in statement {
        let Some(rows) = blocks.values.get(&relation.name) else {
            continue;
        };
        'column: for (at, field) in relation.row_schema.fields.iter().enumerate() {
            if field.type_ref.canonical_name != "Int" {
                continue;
            }
            let mut extent: Option<Bounds> = None;
            for row in rows {
                match row.get(at) {
                    Some(StaticValue::Int(n)) => {
                        extent = Some(extent.map_or((*n, *n), |(a, b)| (a.min(*n), b.max(*n))));
                    }
                    Some(StaticValue::None) => {}
                    _ => continue 'column,
                }
            }
            if let Some(pair) = extent {
                ranges
                    .entry(relation.symbol.clone())
                    .or_default()
                    .insert(field.name.clone(), pair);
            }
        }
    }
    ranges
}

/// Whether no two values of an `Int` have different signs.
pub(crate) fn one_sided(value: &ExpressionIR) -> bool {
    let (low, high) = bounds(value, 32);
    low >= 0 || high <= 0
}

/// Bounds of an `Int`, those of any `Int` for a field and past `depth` operations. They leave
/// 64 bits where the operation itself can; its operands end the statement there.
pub(crate) fn bounds(value: &ExpressionIR, depth: u8) -> Bounds {
    bounds_with(value, depth, None)
}

fn bounds_with(value: &ExpressionIR, depth: u8, values: Option<&ValueRanges>) -> Bounds {
    const ANY: Bounds = (range::MIN_INT, range::MAX_INT);
    if depth == 0 || value.value_type().canonical_name != "Int" {
        return ANY;
    }
    let operand = |value: &ExpressionIR| {
        let (low, high) = bounds_with(value, depth - 1, values);
        match value {
            // The digits of the least integer, which stand only under its minus.
            ExpressionIR::LiteralIR(_) => (low, high),
            _ => (low.max(ANY.0), high.min(ANY.1)),
        }
    };
    let either = |a: Bounds, b: Bounds| (a.0.min(b.0), a.1.max(b.1));
    match value {
        ExpressionIR::FieldRefIR(read) => values
            .and_then(|ranges| {
                let field = read.field.as_ref()?;
                ranges.get(field.owner.as_ref()?)?.get(&field.name)
            })
            .copied()
            .unwrap_or(ANY),
        ExpressionIR::LiteralIR(literal) => match literal.value {
            StaticValue::Int(n) => (n, n),
            _ => ANY,
        },
        ExpressionIR::BinaryIR(node) => {
            range::combine(&node.operator, &[operand(&node.left), operand(&node.right)])
        }
        ExpressionIR::UnaryIR(node) if node.operator == "-" => {
            range::combine("-", &[operand(&node.operand)])
        }
        ExpressionIR::ConditionalIR(node) => {
            either(operand(&node.when_true), operand(&node.when_false))
        }
        ExpressionIR::CallIR(call) => match (calendar(call).0, call.arguments.as_slice()) {
            ("abs", [arg]) => range::combine("abs", &[operand(arg)]),
            ("coalesce", args) => args.iter().map(operand).reduce(either).unwrap_or(ANY),
            // SQLite limits text to at most 2^31 - 1 bytes.
            ("len", _) => (0, i32::MAX.into()),
            (name, _) => calendar_range(name).map_or(ANY, |(low, high)| (low.into(), high.into())),
        },
        _ => ANY,
    }
}

fn is_bytes(value_type: &TypeRefIR) -> bool {
    value_type.canonical_kind == TypeKindIR::Builtin && value_type.canonical_name == "Bytes"
}

/// The longest prefix of an `lpad` to a literal width with a literal character.
fn padded(width: &ExpressionIR, fill: &ExpressionIR) -> Option<String> {
    let ExpressionIR::LiteralIR(width) = width else {
        return None;
    };
    let StaticValue::Int(width) = width.value else {
        return None;
    };
    padding(usize::try_from(width).ok()?, text_literal(fill)?)
}

/// The definitions of a file that its statements read.
#[derive(Clone, Copy)]
pub(crate) struct File<'a> {
    pub sources: &'a Sources,
    pub relations: &'a Relations,
    pub blocks: &'a FileRelationsIR,
    /// The unique keys that the shapes declare.
    pub unique: &'a Unique,
    /// Whether an asof JOIN has the tests of its rows once more (`JoinTarget::early`).
    pub early: bool,
}

/// py: `sql/sqlite_relations.py:78`: one relation as a statement: a CTE for each table and query
/// of the file that it reads, then its own SELECT.
pub(crate) fn render_sqlite_relation(
    relation: &Arc<RelationIR>,
    file: File<'_>,
) -> SqlResultOf<String> {
    render_statement(relation, file, false)
}

/// The rows of a check (`check_shapes`): each field that a relation of the statement only selects is
/// as the source stores it, whatever its type.
pub(crate) fn render_check_rows(rows: &Arc<RelationIR>, file: File<'_>) -> SqlResultOf<String> {
    render_statement(rows, file, true)
}

/// `error` as the class that the SQLite emitter raises.
fn as_sqlite(error: SqlError) -> SqlError {
    sqlite_error(error.message)
}

/// A reader names the outputs of `inner`, and of two equal names SQLite takes the first.
fn check_output_names(inner: &RelationIR) -> SqlResultOf<()> {
    let Some((one, other)) = _caseless_duplicate_outputs(inner) else {
        return Ok(());
    };
    Err(sqlite_error(format!(
        "SQLite reads the outputs {one} and {other} of a derived table as one name; rename one of them"
    )))
}

fn render_statement(
    relation: &Arc<RelationIR>,
    file: File<'_>,
    stored: bool,
) -> SqlResultOf<String> {
    let mut statement = _relation_dependencies(relation, file.relations).map_err(as_sqlite)?;
    for cte in &statement {
        check_output_names(cte)?;
    }
    statement.push(relation.clone());
    let statement = (statement.iter()).map(time_calls);
    let statement = statement.collect::<SqlResultOf<Vec<_>>>()?;
    let (statement, alone) = with_group_tests(read_outputs(statement, file));
    let (statement, stages) = staged(statement, file)?;
    let own = statement.len() - 1;
    let ctes: BTreeSet<_> = statement[..own].iter().map(|cte| &cte.symbol).collect();
    for (owner, name) in statement.iter().flat_map(|reader| fields_read(reader)) {
        if owner.is_some_and(|owner| ctes.contains(&owner)) {
            check_derived_name(&name)?;
        }
    }
    let values = value_ranges(&statement, file.blocks);
    let scope = Scope {
        file,
        values: &values,
        names: cte_names(&statement, file)?,
        ctes: Ctes::of(&statement, file, &stages, &alone),
        alone,
    };
    let mut definitions = Vec::new();
    for (at, cte) in statement[..own].iter().enumerate() {
        let casts = |name: &str| scope.ctes.casts(at, name);
        let sql = scope.select(cte, at, stored, &casts)?;
        let once = if scope.ctes.is_materialized(at) {
            "MATERIALIZED "
        } else {
            ""
        };
        let name = &scope.names[&cte.symbol];
        definitions.push(format!("{name} AS {once}(\n{sql}\n)"));
    }
    let mut sql = scope.select(&statement[own], own, stored, &|_| false)?;
    if !definitions.is_empty() {
        sql = format!("WITH {}\n{sql}", definitions.join(",\n"));
    }
    if table_reads(sql.as_bytes()) > MAX_TABLE_READS {
        return Err(sqlite_error(format!(
            "SQLite reads a relation again for each read of it, which makes more than {MAX_TABLE_READS} reads of one table; read each relation once at each step, or split the query"
        )));
    }
    if parser_depth(sql.as_bytes()) > MAX_PARSER_DEPTH {
        return Err(sqlite_error(format!(
            "SQLite's parser has {MAX_PARSER_DEPTH} places for the open parts of a statement, and each check, call or test inside another takes several; write a shorter expression"
        )));
    }
    Ok(sql)
}

/// The quoted name of each CTE of a statement, whose own relation is the last. It is the name of
/// its relation, but where that is the name of another CTE or of a table that the statement reads,
/// which the CTE would hide. SQLite compares names without regard to ASCII case.
fn cte_names(
    statement: &[Arc<RelationIR>],
    file: File<'_>,
) -> SqlResultOf<HashMap<Arc<SymbolId>, String>> {
    let Some((_, ctes)) = statement.split_last().filter(|(_, ctes)| !ctes.is_empty()) else {
        return Ok(HashMap::new());
    };
    let mut taken = BTreeSet::new();
    for relation in statement {
        let tests = _exists_reads(relation);
        let inputs = (relation.inputs.iter().map(|input| &input.target))
            .chain([&relation.source.target])
            .chain(set_reads(relation))
            .chain(tests.iter().map(|test| &test.target));
        for source in inputs.filter_map(|target| file.sources.get(target)) {
            if let [StaticValue::Str(name)] = source.connector.arguments.as_slice() {
                taken.insert(casefold(name));
            }
        }
    }
    let tables = taken.clone();
    taken.extend(ctes.iter().map(|cte| casefold(&cte.name)));
    let mut names = BTreeSet::new();
    (ctes.iter())
        .map(|cte| {
            let plain = casefold(&cte.name);
            let name = if !tables.contains(&plain) && names.insert(plain) {
                cte.name.clone()
            } else {
                generated((2..).map(|n| format!("{}_{n}", cte.name)), &mut taken)
            };
            let name = quote_identifier(&name, "relation identifier")?;
            Ok((cte.symbol.clone(), name))
        })
        .collect()
}

/// What the SELECTs of one statement read.
struct Scope<'a> {
    file: File<'a>,
    values: &'a ValueRanges,
    names: HashMap<Arc<SymbolId>, String>,
    ctes: Ctes<'a>,
    /// The queries over groups that have none of their tests (`with_group_tests`).
    alone: Alone,
}

impl Scope<'_> {
    /// The table or the CTE `target` as a SELECT reads it.
    fn input(&self, target: &Arc<SymbolId>, alias: Option<&str>) -> SqlResultOf<(String, String)> {
        let table = match (self.names.get(target), self.file.sources.get(target)) {
            (Some(name), _) => name.clone(),
            (None, Some(source)) => table_name(source)?,
            (None, None) => {
                return Err(sqlite_error(
                    "SQLite relation input does not resolve to SourceIR or RelationIR",
                ));
            }
        };
        let Some(alias) = alias else {
            return Ok((table.clone(), table));
        };
        let alias = quote_identifier(alias, "input identifier")?;
        Ok((format!("{table} AS {alias}"), alias))
    }

    /// The tables that `relation` reads in its FROM and its JOINs.
    fn inputs(&self, relation: &RelationIR) -> SqlResultOf<Vec<Input>> {
        if relation.inputs.len() + asof_rows(relation) > TABLES {
            return Err(sqlite_error(format!(
                "SQLite joins at most {TABLES} tables in one SELECT"
            )));
        }
        let input = |target: &Arc<SymbolId>, binding: &String, alias: Option<&str>| {
            let (table, name) = self.input(target, alias)?;
            Ok(Input {
                symbol: target.clone(),
                binding: binding.clone(),
                table,
                name,
            })
        };
        if relation.joins.is_empty() {
            let source = &relation.source;
            let table = input(&source.target, &source.name, None)?;
            // An `any(...)` whose binding has the name of the table would hide it.
            let hidden = _exists_reads(relation).iter().any(|test| {
                quote_identifier(&test.binding, "input identifier")
                    .is_ok_and(|binding| binding.eq_ignore_ascii_case(&table.name))
            });
            return Ok(vec![if hidden {
                input(&source.target, &source.name, Some(&source.name))?
            } else {
                table
            }]);
        }
        // SQLite compares names without regard to ASCII case.
        let mut names: BTreeSet<String> = relation
            .inputs
            .iter()
            .map(|i| casefold(&i.binding))
            .collect();
        let mut taken = BTreeSet::new();
        (relation.inputs.iter())
            .map(|item| {
                let binding = &item.binding;
                let name = if taken.insert(casefold(binding)) {
                    binding.clone()
                } else {
                    generated((2..).map(|n| format!("{binding}_{n}")), &mut names)
                };
                input(&item.target, binding, Some(&name))
            })
            .collect()
    }

    /// The SELECT of `relation`, the one at `position` of the statement, with a CAST on each
    /// output that `casts` names. `stored`: an output that is a field alone passes it as the input
    /// stores it, whatever its type.
    fn select(
        &self,
        relation: &Arc<RelationIR>,
        position: usize,
        stored: bool,
        casts: &dyn Fn(&str) -> bool,
    ) -> SqlResultOf<String> {
        if let Some(rows) = self.file.blocks.values.get(&relation.name) {
            return render_values(relation, rows, casts);
        }
        if let Some(set) = &relation.set {
            check_output_names(relation)?;
            let tables = set_reads(relation).map(|target| Ok(self.input(target, None)?.0));
            let tables = tables.collect::<SqlResultOf<Vec<_>>>()?;
            return render_sqlite_set(relation, set, &tables, stored, casts);
        }
        _validate_exists_targets(relation, self.file.sources, self.file.relations)
            .map_err(as_sqlite)?;
        if relation.projections.is_empty() {
            return Err(sqlite_error(
                "SQLite relation emission requires projections",
            ));
        }
        if relation.qualify.is_some() {
            return self.qualified(relation, position, stored, casts);
        }
        let inputs = self.inputs(relation)?;
        let statement = _Statement {
            scope: self,
            inputs: &inputs,
            plain: false,
            behind: false,
            failing: self.ctes.failing(position).0,
            left: false,
            test: false,
            column: self.ctes.is_merged(position),
            stored,
            sorted: self.ctes.sorted(position),
            looped: None,
            lists: None,
            position: Some(position),
            enclosing: None,
            place: (position, Place::Own),
            plus: false,
        };
        let behind = self.ctes.join_order(position);
        let looped = (self.ctes.looped(position), self.ctes.is_listed(position));
        if relation.grouping_sets.is_empty() {
            return statement.select(relation, behind, looped, casts);
        }
        let selects = branches(relation)
            .iter()
            .map(|branch| statement.select(branch, behind, looped, casts))
            .collect::<SqlResultOf<Vec<_>>>()?;
        Ok(selects.join(AND_THE_ROWS_OF))
    }

    /// A QUALIFY as the WHERE of a SELECT over the relation without it, which carries each other
    /// value that the condition and the order read.
    fn qualified(
        &self,
        relation: &RelationIR,
        position: usize,
        stored: bool,
        casts: &dyn Fn(&str) -> bool,
    ) -> SqlResultOf<String> {
        check_output_names(relation)?;
        for output in &relation.projections {
            check_derived_name(output.name.as_deref().unwrap_or_default())?;
        }
        let (derived, hidden, predicate, order_by) =
            _qualify_outer_stage(relation).map_err(as_sqlite)?;
        let mut inner = RelationIR {
            qualify: None,
            order_by: Vec::new(),
            limit: None,
            ..relation.clone()
        };
        inner.projections.extend(hidden);
        inner.__post_init__().map_err(from_py_error)?;
        let inner = Arc::new(inner);
        // The outer SELECT reads its columns without a look at their types.
        let tested =
            std::iter::once(&predicate).chain(order_by.iter().map(|item| &item.expression));
        let stored = stored
            && source_order(tested.cloned().collect()).all(|node| match node {
                ExpressionIR::FieldRefIR(read) => {
                    is_bytes(&read.value_type) || _value_type(&read.value_type, "").is_ok()
                }
                _ => true,
            });
        let rows = self.select(&inner, position, stored, casts)?;
        let table = quote_identifier(&derived, "derived table identifier")?;
        let scope = Scope {
            file: self.file,
            values: self.values,
            names: self.names.clone(),
            ctes: self.ctes.qualified(position, &inner),
            alone: Alone::new(),
        };
        let outer = _Statement {
            scope: &scope,
            inputs: &[],
            plain: false,
            behind: false,
            failing: self.ctes.failing(position).1,
            left: false,
            test: false,
            column: false,
            stored: false,
            sorted: &[],
            looped: None,
            lists: None,
            position: None,
            enclosing: None,
            place: (position, Place::Derived),
            plus: false,
        };
        // A bare name is an output of the derived table.
        let of_derived = |value: &ExpressionIR| {
            value.rewrite_field_refs(&mut |read: &Arc<FieldRefIR>| {
                (read.field.is_none() && read.qualifier.is_empty()).then(|| {
                    Arc::new(FieldRefIR {
                        qualifier: vec![derived.clone()],
                        ..(**read).clone()
                    })
                })
            })
        };
        let outputs = relation.projections.iter().map(|output| {
            let name = output.name.as_deref().unwrap_or_default();
            let name = quote_identifier(name, "output identifier")?;
            Ok(format!("    {table}.{name} AS {name}"))
        });
        let mut lines = vec![
            "SELECT".to_owned(),
            outputs.collect::<SqlResultOf<Vec<_>>>()?.join(",\n"),
            format!("FROM (\n{rows}\n) AS {table}"),
        ];
        if self.ctes.joins_one(position, true) {
            lines.push(ONE_ROW.to_owned());
        }
        lines.push(format!(
            "WHERE {}",
            outer.condition(&of_derived(&predicate), false, None)?
        ));
        if !order_by.is_empty() {
            let items = order_by.iter().map(|item| {
                let item = OrderItemIR {
                    expression: of_derived(&item.expression),
                    ..(**item).clone()
                };
                Ok(format!("    {}", outer.order_item(&item, None)?))
            });
            lines.extend([
                "ORDER BY".to_owned(),
                items.collect::<SqlResultOf<Vec<_>>>()?.join(",\n"),
            ]);
        }
        lines.extend(limit_line(relation)?);
        Ok(lines.join("\n"))
    }
}

/// A typed VALUES body, whose columns SQLite names `column1`, `column2` and so on.
fn render_values(
    relation: &RelationIR,
    rows: &[Vec<StaticValue>],
    casts: &dyn Fn(&str) -> bool,
) -> SqlResultOf<String> {
    let fields = &relation.row_schema.fields;
    if fields.is_empty() || relation.row_schema.is_unknown {
        return Err(sqlite_error("VALUES requires a known row schema"));
    }
    let mut columns = Vec::with_capacity(fields.len());
    for (n, field) in fields.iter().enumerate() {
        _value_type(&field.type_ref, &format!("field {}", field.name))?;
        let name = quote_identifier(&field.name, "output identifier")?;
        let value = match rows {
            [] => "NULL".to_owned(),
            _ if casts(&field.name) => cast(&format!("`column{}`", n + 1), &field.type_ref),
            _ => format!("`column{}`", n + 1),
        };
        columns.push(format!("    {value} AS {name}"));
    }
    let columns = columns.join(",\n");
    if rows.is_empty() {
        return Ok(format!("SELECT\n{columns}\nWHERE 0"));
    }
    let rows = rows.iter().map(|row| {
        if row.len() != fields.len() {
            return Err(sqlite_error("VALUES row does not match the declared width"));
        }
        let cells = row
            .iter()
            .map(render_cell)
            .collect::<SqlResultOf<Vec<_>>>()?;
        Ok(format!("({})", cells.join(", ")))
    });
    let rows = rows.collect::<SqlResultOf<Vec<_>>>()?.join(", ");
    Ok(format!("SELECT\n{columns}\nFROM (VALUES {rows})"))
}

/// One cell of a VALUES body, whose number carries its own sign.
fn render_cell(value: &StaticValue) -> SqlResultOf<String> {
    match value {
        StaticValue::None => Ok("NULL".to_owned()),
        StaticValue::Int(value) if i64::try_from(*value).is_ok() => Ok(value.to_string()),
        StaticValue::Float(value) if value.is_finite() => Ok(pyvalue::float::repr(*value)),
        _ => render_literal(value),
    }
}

/// `sql` with the type affinity of a column of `value_type`, by which SQLite finds rows in an index.
pub(crate) fn cast(sql: &str, value_type: &TypeRefIR) -> String {
    let affinity = match value_type.canonical_name.as_str() {
        "Int" | "Bool" | "Duration" => "INTEGER",
        "Float" => "REAL",
        "Bytes" => "BLOB",
        _ => "TEXT",
    };
    format!("CAST({sql} AS {affinity})")
}

/// What SQLite's parser makes of the SQL of `expression` where that is an integer: whether it is not
/// 0. So it reads the NULL test of a literal, and an `AND` beside a 0.
pub(crate) fn folded(expression: &ExpressionIR) -> Option<bool> {
    match expression {
        ExpressionIR::LiteralIR(literal) => match literal.value {
            StaticValue::Int(value) => Some(value != 0),
            StaticValue::Bool(flag) => Some(flag),
            _ => None,
        },
        // A test of no option is written as its value.
        ExpressionIR::MembershipIR(test) => test.options.is_empty().then_some(test.negated),
        ExpressionIR::IsNullIR(test) => {
            let mut value = &test.value;
            while let ExpressionIR::UnaryIR(sign) = value
                && sign.operator != "not"
            {
                value = &sign.operand;
            }
            let literal = match value {
                ExpressionIR::LiteralIR(_) => !null_literal(value),
                // `Float(0.5)` is a literal.
                ExpressionIR::CastIR(cast) => matches!(cast.value, ExpressionIR::LiteralIR(_)),
                _ => folded(value).is_some(),
            };
            literal.then_some(test.negated)
        }
        // A check in the right operand makes the SQL a CASE.
        ExpressionIR::BinaryIR(both) if both.operator == "and" => {
            let mut sides = [&both.left, &both.right].into_iter();
            (sides.any(|side| folded(side) == Some(false)) && !checked(&both.right))
                .then_some(false)
        }
        _ => None,
    }
}

/// What the shared writers of JOINs, group keys and order keys need of SQLite.
fn target<'a>(
    render: &'a dyn Fn(&ExpressionIR) -> SqlResultOf<String>,
    behind: &'a [i64],
    early: bool,
) -> JoinTarget<'a> {
    JoinTarget {
        name: "SQLite",
        render,
        equality: None,
        search: None,
        null_order: NullOrderDialect::Written,
        error: |message| sqlite_error(message),
        // SQLite takes a NULL where it takes a Boolean.
        refuse_condition: |_| Ok(()),
        native_full: true,
        quote: |name| quote_identifier(name, "input identifier"),
        behind,
        early,
    }
}

/// Whether `value` reads a field of an input that `found` finds. A relation without a JOIN has the
/// input 0 alone.
fn reads(value: &ExpressionIR, found: &impl Fn(i64) -> bool) -> bool {
    match value {
        ExpressionIR::FieldRefIR(read) => {
            (read.field.as_ref()).is_some_and(|field| found(field.input.unwrap_or(0)))
        }
        _ => (value.nested_expressions().into_iter()).any(|value| reads(value, found)),
    }
}

/// Whether the WHERE of `relation` leaves out each row in which the fields of `input` are NULL.
fn partnered(relation: &RelationIR, input: i64) -> bool {
    let field = |value: &ExpressionIR| {
        matches!(value, ExpressionIR::FieldRefIR(_)) && reads(value, &|read| read == input)
    };
    let filter = relation.filter.iter().map(|filter| &filter.expression);
    filter.flat_map(tests).any(|test| match test {
        ExpressionIR::ComparisonIR(test) => field(&test.left) || field(&test.right),
        ExpressionIR::MembershipIR(test) => field(&test.value),
        _ => false,
    })
}

/// Whether `test` is an `or` of `==` alone: SQLite makes a list of one over one column. It reads a list
/// of one constant as `==`.
fn equates(test: &ExpressionIR) -> bool {
    match test {
        ExpressionIR::ComparisonIR(node) => node.operator == "==",
        ExpressionIR::MembershipIR(node) => !node.negated && node.options.len() == 1,
        ExpressionIR::BinaryIR(node) => {
            node.operator == "or" && equates(&node.left) && equates(&node.right)
        }
        _ => false,
    }
}

/// A value that is not NULL and that no value of the type of `value` equals.
fn empty(value: &ExpressionIR) -> &'static str {
    match value.value_type().canonical_name.as_str() {
        "Text" | "Date" | "Timestamp" => "x''",
        _ => "''",
    }
}

/// Whether `value` is never NULL, where an outer JOIN has or has not `filled` its row with NULL.
fn known(value: &ExpressionIR, filled: bool) -> bool {
    !filled && value.value_type().nullability == NullabilityIR::NonNull
}

/// `sql` of the `value` with which an outer JOIN compares a column of `own` input, if SQLite can find
/// the rows of that by a list too (`project_sqlite_sql`: `side`).
fn filled(value: &ExpressionIR, own: Option<(i64, bool)>, sql: String) -> String {
    match fills(value, own) {
        true => format!("COALESCE({sql}, {})", empty(value)),
        false => sql,
    }
}

fn fills(value: &ExpressionIR, own: Option<(i64, bool)>) -> bool {
    own.is_some_and(|(own, filled)| {
        !known(value, filled)
            // A constant that can be NULL stands in a list that SQLite makes of an `or`.
            && (reads(value, &|_| true) || !known(value, false))
            && !reads(value, &|input| input == own)
    })
}

fn limit_line(relation: &RelationIR) -> SqlResultOf<Option<String>> {
    match &relation.limit {
        // A Rust limit is an i64, so only a negative one leaves 0 to 2**63 - 1.
        Some(limit) if limit.value < 0 => Err(sqlite_error(
            "SQLite relation limit is outside the supported range",
        )),
        limit => Ok(limit.as_ref().map(|limit| format!("LIMIT {}", limit.value))),
    }
}

/// The physical table of `source`.
pub(crate) fn table_name(source: &SourceIR) -> SqlResultOf<String> {
    let connector = &source.connector;
    let name = match connector.arguments.as_slice() {
        [StaticValue::Str(name)] if connector.name == "sqlite.table" => name,
        _ => {
            return Err(sqlite_error(
                "SQLite relation emission requires sqlite.table(Text)",
            ));
        }
    };
    if name.contains('.') {
        return Err(sqlite_error("SQLite table name must be one bare <table>"));
    }
    quote_identifier(name, "table identifier")
}

/// One table that a statement reads.
struct Input {
    symbol: Arc<SymbolId>,
    binding: String,
    /// The table as FROM or a JOIN writes it, and the name that qualifies its fields.
    table: String,
    name: String,
}

impl Input {
    fn column(&self, field: &FieldId) -> SqlResultOf<String> {
        let column = quote_identifier(&field.name, "column identifier")?;
        Ok(format!("{}.{column}", self.name))
    }
}

/// py: `sql/sqlite_relations.py:174`: the tables a statement reads, and how it renders
/// expressions.
#[derive(Clone, Copy)]
struct _Statement<'a> {
    scope: &'a Scope<'a>,
    inputs: &'a [Input],
    /// Write arithmetic without its checks, in the repeats of a checked value.
    plain: bool,
    /// A part of the condition that SQLite would run later stands before this one ([`Self::moves`]).
    behind: bool,
    /// And one with a check.
    failing: bool,
    /// The condition is the `on` of a JOIN beside a LEFT JOIN, or of that one.
    left: bool,
    /// The expression is a condition, or a side of its ANDs and ORs. SQLite runs the right side of
    /// those only where the left one does not decide, but of a value both.
    test: bool,
    /// The expression is an output of a CTE of `Ctes::is_merged`, or a side of the ANDs and ORs of one, by
    /// which a condition of its reader finds rows.
    column: bool,
    stored: bool,
    /// The group keys in whose order SQLite can read the rows of a CTE (`Ctes::sorted`).
    sorted: &'a [(ExpressionIR, Way)],
    /// The input of the outer JOIN whose condition is being written, if SQLite can find its rows by a
    /// list (`Ctes::looped`), and whether another outer JOIN can fill a value with NULL.
    looped: Option<(i64, bool)>,
    /// If it finds them by two lists of the condition being written, the same of a value of a list.
    lists: Option<bool>,
    /// The place of the SELECT in the statement. None around a QUALIFY or inside EXISTS.
    position: Option<usize>,
    /// The SELECT whose columns a test inside EXISTS can read.
    enclosing: Option<usize>,
    /// The SELECT whose condition is being written, and where that stands.
    place: (usize, Place),
    /// This part of a condition stands behind a `+` ([`Ctes::forgets`]).
    plus: bool,
}

impl _Statement<'_> {
    /// `relation` as a SELECT from the inputs. SQLite keeps the INNER JOINs of `behind` in place, can
    /// find the rows of the `looped` ones by a list, and `listed` ones of the WHERE too (`Ctes`).
    fn select(
        &self,
        relation: &RelationIR,
        JoinOrder {
            behind,
            lookup,
            hidden,
            page_by_key,
        }: &JoinOrder,
        (looped, listed): (&[(i64, bool)], bool),
        casts: &dyn Fn(&str) -> bool,
    ) -> SqlResultOf<String> {
        // As SQLite takes such a JOIN by itself, so no value of its condition is filled.
        let narrow = |join: &JoinIR| {
            looped.iter().any(|(input, _)| *input == join.target_input)
                && join.kind == JoinKindIR::Left
                && partnered(relation, join.target_input)
        };
        let page = matches!(lookup, Some(Lookup::Page));
        let group_first = matches!(lookup, Some(Lookup::GroupFirst));
        let inner =
            (group_first || page || relation.joins.iter().any(|join| narrow(join))).then(|| {
                let mut inner = relation.clone();
                if group_first {
                    inner.joins.reverse();
                }
                for join in inner.joins.iter_mut().filter(|join| narrow(join)) {
                    Arc::make_mut(join).kind = JoinKindIR::Inner;
                }
                if page
                    && let [first, last] = inner.joins.as_mut_slice()
                    && let (Some(one), Some(two)) = (&first.condition, &last.condition)
                {
                    let both = crate::sql::latest_rows::both(two.clone(), one.clone());
                    let first = Arc::make_mut(first);
                    first.kind = JoinKindIR::Cross;
                    first.condition = None;
                    Arc::make_mut(last).condition = Some(both);
                }
                inner
            });
        let relation = inner.as_ref().unwrap_or(relation);
        // SQLite joins each `on`, and each test of a HAVING that reads only keys, to the WHERE
        // condition with an AND.
        let filter = relation.filter.iter().map(|filter| &filter.expression);
        let on = (relation.joins.iter()).map(|join| join.condition.as_ref());
        let having =
            (relation.result_predicate.iter()).flat_map(|having| tests(&having.expression));
        let joined = (filter.map(Some).chain(on))
            .chain(having.filter(|test| !holds_aggregate(test)).map(Some))
            .map(|condition| condition.map_or(1, levels))
            .reduce(|joined, levels| 1 + joined.max(levels));
        // An aggregate with its checks takes fewer than 20 levels.
        if (relation_expressions(relation).iter().map(levels))
            .chain(joined)
            .any(|levels| levels > LEVELS - 20)
        {
            return Err(sqlite_error(format!(
                "SQLite reads at most {LEVELS} levels in one expression, and each checked operation takes three; write a shorter expression"
            )));
        }
        if (relation_expressions(relation).iter())
            .any(|root| levels(root) + stacked(root) > LEVELS - 20)
        {
            return Err(sqlite_error(format!(
                "SQLite reads at most {LEVELS} levels in one expression, and counts those of each any(...) again for the one that holds it; write a shorter test or nest fewer of them"
            )));
        }
        // SQLite runs the parts of the WHERE before those of each `on`, in the order of the JOINs.
        let after = |joins: &[Arc<JoinIR>]| {
            let on = joins.iter().filter_map(|join| join.condition.as_ref());
            let parts = (relation.filter.iter().map(|filter| &filter.expression)).chain(on);
            let parts: Vec<_> = parts.map(|part| self.scope.ctes.holds(part)).collect();
            Self {
                behind: parts.iter().any(|part| part.overtaken(false)),
                failing: self.failing || parts.iter().any(|part| part.check),
                left: (relation.joins.iter()).any(|join| join.kind == JoinKindIR::Left),
                ..*self
            }
        };
        let on = after(&relation.joins);
        let row = |expression: &ExpressionIR| match expression {
            test if let Some(at) = (relation.joins.iter())
                .position(|join| (join.condition.iter()).any(|own| std::ptr::eq(own, test))) =>
            {
                let own = relation.joins[at].target_input;
                let mut others = relation
                    .joins
                    .iter()
                    .filter(|join| join.target_input != own);
                let filled = others.any(|join| join.kind != JoinKindIR::Inner);
                let found = (looped.iter())
                    .filter(|_| relation.joins[at].kind != JoinKindIR::Inner)
                    .find(|(input, _)| *input == own);
                // The `on` of a RIGHT JOIN takes the tests of the semi JOINs before it.
                let right = |join: &Arc<JoinIR>| join.kind == JoinKindIR::Right;
                let place = match relation.joins[at].kind {
                    JoinKindIR::Semi if !relation.joins[at..].iter().any(right) => Place::Semi(own),
                    _ => Place::On,
                };
                let on = Self {
                    looped: found.map(|_| (own, filled)),
                    lists: found.filter(|(_, lists)| *lists).map(|_| filled),
                    place: (self.place.0, place),
                    ..after(&relation.joins[..at])
                };
                let condition = on.condition(test, false, None)?;
                if at + 1 == relation.joins.len()
                    && let Some(Lookup::Link((left, right))) = lookup
                {
                    let left = on.render_value(left, false, None, true)?;
                    let right = on.render_value(right, false, None, true)?;
                    Ok(format!("{condition} AND {left} = {right}"))
                } else {
                    Ok(condition)
                }
            }
            // A key, or the time of an asof JOIN.
            ExpressionIR::FieldRefIR(_) => {
                let moved = on.moves(expression).then(|| on.alone(expression));
                on.render_value(moved.as_ref().unwrap_or(expression), false, None, true)
            }
            _ => on.condition(expression, false, None),
        };
        let group = &relation.group_keys[..];
        let key = |key: &ExpressionIR| self.key(key, None);
        let key = target(&key, &[], false);
        group_key_fields(group, &key)?;
        let mixed = self.mixed(&group.iter().collect::<Vec<_>>(), false);
        let key_first = matches!(lookup, Some(Lookup::KeyFirst));
        let mut group_sql = (group.iter().enumerate())
            .map(|(at, item)| {
                let sort = if !key_first && mixed.contains(&at) {
                    "+"
                } else {
                    ""
                };
                Ok(format!("{sort}{}", render_group_key(item, &key)?))
            })
            .collect::<SqlResultOf<Vec<_>>>()?;
        if key_first {
            group_sql.reverse();
        }
        let first = if let Some(Lookup::FirstRow(partition)) = lookup {
            group_sql.push(self.key(partition, None)?);
            true
        } else {
            false
        };
        // The keys of an aggregated relation, whose values are keys, aggregates and what these
        // make: SQLite takes any other field from a row of the group that it chooses.
        let keys = (!group.is_empty()
            || (relation.projections.iter()).any(|item| holds_aggregate(&item.expression)))
        .then_some(group);
        if relation.distinct.is_some()
            && relation
                .projections
                .iter()
                .any(|p| p.expression.value_type().canonical_name == "Bytes")
        {
            return Err(_unsupported("Bytes DISTINCT"));
        }
        let (null_keys, early) = (null_keys(relation), early(relation));
        let walk = self.scope.file.blocks.walk_layers.contains(&relation.name);
        let projection_sql = relation
            .projections
            .iter()
            .chain(hidden)
            .map(|projection| {
                let shown = one_zero(&projection.expression, relation, true);
                let key = |key: &&ExpressionIR| is_key(key, &projection.expression);
                // SQLite knows no type of a value behind a `+`, also not that of a CAST.
                let plus = early
                    && null_keys.iter().any(key)
                    && !projection.name.as_deref().is_some_and(casts);
                let sort = if plus { "+" } else { "" };
                Ok(format!(
                    "    {sort}{}",
                    self.projection(projection, &shown, keys, casts, walk, first)?
                ))
            })
            .collect::<SqlResultOf<Vec<_>>>()?;
        let mut lines = vec![
            select_keyword(relation).to_owned(),
            projection_sql.join(",\n"),
        ];
        let tables: Vec<String> = (self.inputs.iter())
            .map(|input| input.table.clone())
            .collect();
        let (mut joins, mut conditions) = render_join_sql(
            relation,
            &tables,
            &target(&row, behind, self.scope.file.early),
            None,
            false,
            false,
        )?;
        // The first table drives both lookups of such a page, so SQLite can stop in the order of
        // its key. By declaration no two rows share a key, but the table can break that, and then
        // the later sort keys decide. If one of them reads another input, SQLite forgets the order
        // at an input that it indexes itself, such as the group, unless it scans another input
        // before that: then it sorts only the rows of one key. One row is enough. Further back
        // than here, SQLite could scan a whole looked-up table for each row to keep the order.
        let paged = *page_by_key && behind.len() == relation.joins.len();
        let by_first = (relation.order_by.iter())
            .all(|item| last_input(order_value(relation, &item.expression)) == Some(0));
        if paged && !by_first {
            joins.insert(1, "CROSS JOIN (SELECT 1)".to_owned());
        }
        if (self.position).is_some_and(|cte| self.scope.ctes.joins_one(cte, false)) {
            joins.push(ONE_ROW.to_owned());
        }
        lines.extend(joins);
        if matches!(lookup, Some(Lookup::EmptyGroup)) {
            // Keep the table, column reads and JOIN for authorization.
            // A column named FALSE could mask the SQL boolean literal.
            conditions.push("0".to_owned());
        }
        if let Some(Lookup::Point {
            source,
            column,
            number,
            probe,
            key,
        }) = lookup
        {
            let source = self.scope.input(source, None)?.0;
            let column = quote_identifier(column, "lookup key")?;
            let probe = quote_identifier(probe, "lookup value")?;
            let key = on.render_value(key, false, None, true)?;
            conditions.push(format!(
                "{key} IN (SELECT {probe} FROM {source} WHERE {column} = {number})"
            ));
        }
        if let Some(Lookup::Range {
            first,
            summary,
            key,
            value,
        }) = lookup
        {
            let first = self.scope.input(first, None)?.0;
            let summary = self.scope.input(summary, None)?.0;
            let key = quote_identifier(key, "group key")?;
            let probe = on.render_value(value, false, None, true)?;
            // Empty inputs cannot produce an inner match. In particular,
            // do not walk all probe values when the first input is empty.
            conditions.push(format!("EXISTS (SELECT 1 FROM {first})"));
            // A second bound would rescan the entire stored group.
            conditions.push(format!("{probe} <= (SELECT MAX({key}) FROM {summary})"));
        }
        if let Some(filter) = &relation.filter {
            let own = Self {
                looped: listed.then_some((0, false)),
                lists: listed.then_some(false),
                ..*self
            };
            conditions.push(match self.scope.alone.get(&relation.symbol) {
                Some(of_keys) => {
                    let early = self.early(of_keys.iter(), None)?;
                    early + &self.one_by_one(&filter.expression)?
                }
                None => own.condition(&filter.expression, false, None)?,
            });
        }
        if !conditions.is_empty() {
            lines.push(format!("WHERE {}", render_conjunction_sql(&conditions)));
        }
        if !group_sql.is_empty() {
            lines.push("GROUP BY".to_owned());
            let keys: Vec<_> = group_sql.iter().map(|sql| format!("    {sql}")).collect();
            lines.push(keys.join(",\n"));
        }
        if let Some(predicate) = &relation.result_predicate {
            let condition = &predicate.expression;
            let condition_type = condition.value_type();
            if group.is_empty()
                || condition_type.canonical_kind != TypeKindIR::Builtin
                || condition_type.canonical_name != "Bool"
            {
                return Err(_unsupported("having")); // `check` requires GROUP BY and a Bool
            }
            // SQLite would move a test of keys alone into the WHERE, where its check can run on a
            // row that the WHERE leaves out, and so can that of a key before a call over its
            // operands. It moves no test with an aggregate.
            let fails = |test| checked(test) || on.behind && self.scope.ctes.holds(test).check;
            let moves =
                (tests(condition).into_iter()).any(|test| fails(test) && !holds_aggregate(test));
            // A NULL ends an AND that is a condition. One that is a value computes the next test.
            let protects = (tests(condition).into_iter().skip(1)).any(fails);
            lines.push(if moves && protects {
                let of_keys = |test: &&ExpressionIR| !checked(test) && !holds_aggregate(test);
                format!(
                    "HAVING {}CASE WHEN COUNT(*) AND {} THEN 1 END",
                    self.early(tests(condition).into_iter().filter(of_keys), keys)?,
                    self.condition(condition, true, keys)?
                )
            } else if moves {
                format!(
                    "HAVING CASE WHEN COUNT(*) THEN {} END",
                    self.expression(condition, true, keys)?
                )
            } else {
                format!("HAVING {}", self.condition(condition, false, keys)?)
            });
        }
        if !relation.order_by.is_empty() {
            // The ORDER BY beside a window sorts what the window returns.
            let order: Vec<_> = (relation.order_by.iter())
                .filter(|_| !(relation.projections.iter()).any(|p| holds_window(&p.expression)))
                .map(|item| {
                    let key = order_value(relation, &item.expression);
                    (key, way(item.direction, item.nulls_first))
                })
                .collect();
            let turned = self.turned(group, &order);
            // Only remove the + if the first table already drives every lookup.
            // A small group can otherwise find a few matches by index much
            // sooner than a scan of the first table in page order.
            let first = !paged && group.is_empty() && self.takes_product(&order, early);
            let turned = turned.or(first.then_some(0));
            let items = relation.order_by.iter().enumerate().map(|(at, item)| {
                let value = order_value(relation, &item.expression);
                let moved = null_keys.iter().any(|key| std::ptr::eq(*key, value));
                let sort = turned == Some(at) || moved && !early;
                // Use the output position for an alias, of a DISTINCT or a window, so a
                // case-insensitive SQLite lookup cannot bind it to another spelling.
                if let ExpressionIR::FieldRefIR(key) = &item.expression
                    && key.field.is_none()
                    && key.qualifier.is_empty()
                    && let Some(index) = relation
                        .projections
                        .iter()
                        .position(|p| p.name.as_deref() == Some(key.name.as_str()))
                {
                    let words = order_words(item.direction, item.nulls_first);
                    let key = match (sort, moved) {
                        (true, _) => format!("+{}", self.key(value, keys)?),
                        // The output has the `+`.
                        (false, true) => self.key(value, keys)?,
                        (false, false) => (index + 1).to_string(),
                    };
                    return Ok(format!("    {key} {words}"));
                }
                let selected = |output: &Arc<ProjectionIR>| {
                    is_key(&output.expression, &item.expression)
                };
                if keys.is_some() && !relation.projections.iter().any(selected) {
                    return Err(sqlite_error(
                        "SQLite ORDER BY key of an aggregated relation must be a selected GROUP BY key or aggregate",
                    ));
                }
                let sort = if sort { "+" } else { "" };
                Ok(format!("    {sort}{}", self.order_item(item, keys)?))
            });
            lines.extend([
                "ORDER BY".to_owned(),
                items.collect::<SqlResultOf<Vec<_>>>()?.join(",\n"),
            ]);
        }
        // SQLite counts on a cheap sort of all rows where it knows the LIMIT. It then leaves the
        // order of the key if two more keys follow, or for a range test of another index. It does
        // not know `n + 0`.
        let hide = paged && (!by_first || relation.order_by.len() > 2);
        lines.extend(limit_line(relation)?.map(|limit| if hide { limit + " + 0" } else { limit }));
        Ok(lines.join("\n"))
    }

    /// The position in `order` of the first key of which SQLite 3.53.1 would lose the direction or the
    /// place of NULL. They are the ORDER BY of a SELECT that groups by `group`, or what a window of its
    /// groups sorts by. Where these are the keys of the GROUP BY too, and it reads the rows of a CTE in
    /// the order of one of them, it takes the groups as they come and does not look which way the CTE
    /// sorts. With a `+` before one key the two lists differ, and SQLite sorts the groups. So it does
    /// where they differ already, but two names can be one field of a CTE further down.
    fn turned(&self, group: &[ExpressionIR], order: &[(&ExpressionIR, Way)]) -> Option<usize> {
        // A NULLS word that moves NULL from SQLite's own place is another list too.
        let moved = |(_, way): &(_, Way)| moves_null(*way);
        if order.len() != group.len() || order.iter().any(moved) {
            return None;
        }
        order.iter().position(|(key, way)| {
            (self.sorted.iter()).any(|(sorted, below)| same_key(key, sorted) && below != way)
        })
    }

    /// The `keys` of a sort or a GROUP BY by which SQLite must not take a product ([`Ctes::mixed`]).
    fn mixed(&self, keys: &[&ExpressionIR], early: bool) -> BTreeSet<usize> {
        let ctes = &self.scope.ctes;
        self.position.map_or_else(BTreeSet::new, |at| {
            ctes.mixed(at, keys, early, self.scope.file.unique)
        })
    }

    /// Whether SQLite would take one for the order of the first key alone, by which a sort begins.
    fn takes_product(&self, order: &[(&ExpressionIR, Way)], early: bool) -> bool {
        let keys: Vec<_> = order.iter().map(|(key, _)| *key).collect();
        self.mixed(&keys, early).contains(&0)
    }

    /// The field that `reference` reads, and its input: the only one, or after a JOIN the one
    /// it names.
    fn field<'r>(&self, reference: &'r FieldRefIR) -> SqlResultOf<(&'r Arc<FieldId>, &Input)> {
        let joined = self.inputs.len() > 1;
        (reference.field.as_ref())
            .filter(|field| field.input.is_some() == joined)
            .and_then(|field| {
                let ordinal = usize::try_from(field.input.unwrap_or(0)).ok()?;
                Some((field, self.inputs.get(ordinal)?))
            })
            .filter(|(field, input)| {
                field.owner.as_ref() == Some(&input.symbol)
                    && (reference.qualifier.is_empty() && !joined
                        || reference.qualifier == [input.binding.clone()])
            })
            .ok_or_else(|| sqlite_error("SQLite single-file SQL reads only fields of its source"))
    }

    /// One SELECT item, whose value is written as `shown`; `keys` holds the GROUP BY keys of an
    /// aggregated relation.
    fn projection(
        &self,
        projection: &ProjectionIR,
        shown: &ExpressionIR,
        keys: Option<&[ExpressionIR]>,
        casts: &dyn Fn(&str) -> bool,
        walk: bool,
        first: bool,
    ) -> SqlResultOf<String> {
        let Some(name) = &projection.name else {
            return Err(sqlite_error(
                "SQLite single-file SQL needs a name for each output",
            ));
        };
        let sql = match shown {
            ExpressionIR::FieldRefIR(field) if self.stored && keys.is_none() => {
                let (field, input) = self.field(field)?;
                input.column(field)?
            }
            ExpressionIR::WindowCallIR(call) => self.window(call, keys, first)?,
            ExpressionIR::AggregateWindowCallIR(call) => self.aggregate_window(call, keys)?,
            // SQLite types no column, so a None output has a type nowhere.
            _ if is_untyped_null(shown) => "NULL".to_owned(),
            _ => self.render_value(shown, false, keys, keys.is_none())?,
        };
        let mut sql = if casts(name) {
            cast(&sql, projection.expression.value_type())
        } else {
            sql
        };
        // Both the next step's left-hand join key and the final GROUP BY
        // inherit this collation, even for a source declared NOCASE.
        if walk && shown.value_type().canonical_name == "Text" {
            sql.push_str(" COLLATE BINARY");
        }
        Ok(format!(
            "{sql} AS {}",
            quote_identifier(name, "output identifier")?
        ))
    }

    /// One ORDER BY key.
    fn order_item(&self, item: &OrderItemIR, keys: Option<&[ExpressionIR]>) -> SqlResultOf<String> {
        let key = |key: &ExpressionIR| self.key(key, keys);
        render_order_item(item, None, &target(&key, &[], false))
    }

    /// One GROUP BY or ORDER BY key, which SQLite must not read as the number of a column.
    /// `render_group_key` sees to the constants themselves.
    fn key(&self, key: &ExpressionIR, keys: Option<&[ExpressionIR]>) -> SqlResultOf<String> {
        let sql = self.expression(key, false, keys)?;
        let test = matches!(key, ExpressionIR::IsNullIR(_) | ExpressionIR::BinaryIR(_));
        Ok(if test && folded(key).is_some() {
            format!("0 + ({sql})")
        } else {
            sql
        })
    }

    /// One expression of the subset; `keys` holds the GROUP BY keys of a value of a group, which
    /// reads those keys and aggregates and never an output alias or another field.
    fn expression(
        &self,
        expression: &ExpressionIR,
        nested: bool,
        keys: Option<&[ExpressionIR]>,
    ) -> SqlResultOf<String> {
        self.render_value(expression, nested, keys, false)
    }

    /// An inclusive range. SQLite computes both bounds of a BETWEEN that is a value. In a
    /// `guarded` one the CASE keeps the checks of the upper bound from a row below the lower one:
    /// a range to NULL is 0 there and NULL elsewhere.
    fn between(
        &self,
        range: &BetweenIR,
        guarded: bool,
        keys: Option<&[ExpressionIR]>,
    ) -> SqlResultOf<String> {
        let tag = read_as([&range.value, &range.lower, &range.upper]);
        let above = |statement: &Self| {
            let value = statement.operand(&range.value, tag, keys)?;
            let lower = statement.comparison_operand(&range.value, &range.lower, tag, keys)?;
            Ok(format!("{value} BETWEEN {lower} AND"))
        };
        let checks = above(self)?;
        let upper = self.comparison_operand(&range.value, &range.upper, tag, keys)?;
        let own = !self.plain && checked(&range.upper);
        let read = !self.test && keys.is_none() && self.scope.ctes.fails(&range.upper);
        if !guarded || !own && !read {
            return Ok(format!("{checks} {upper}"));
        }
        let plain = above(&self.unchecked())?;
        Ok(format!(
            "CASE {checks} NULL WHEN 0 THEN 0 ELSE {plain} {upper} END"
        ))
    }

    /// The condition of a WHERE, ON or HAVING. Its top ANDs and ranges stay plain: SQLite reads
    /// each part by itself, through an index where one fits, in an order of its own ([`Self::moves`]).
    fn condition(
        &self,
        expression: &ExpressionIR,
        nested: bool,
        keys: Option<&[ExpressionIR]>,
    ) -> SqlResultOf<String> {
        self.conjunction(expression, nested, keys, None, false)
    }

    /// An EXISTS that guards a check must stay a test. As a JOIN it could run after
    /// the check, even when another equality already found the row by an index.
    /// Only the predicate of an EXISTS tracks an earlier guard and a later check.
    fn conjunction(
        &self,
        expression: &ExpressionIR,
        nested: bool,
        keys: Option<&[ExpressionIR]>,
        guarded: Option<bool>,
        later: bool,
    ) -> SqlResultOf<String> {
        // As in `value_sql`.
        let keys = keys.filter(|keys| !keys.iter().any(|key| is_key(key, expression)));
        render::expression(over_limit, || match expression {
            ExpressionIR::BinaryIR(node) if node.operator == "and" => {
                // SQLite moves no part of a HAVING behind the others.
                let held = keys.is_none().then(|| self.scope.ctes.holds(&node.left));
                // A projected EXISTS is visible here only through its column.
                let guard = guarded.is_some()
                    && (held.is_some_and(|held| held.unseen) || holds_exists(&node.left));
                let follows = later || guard && self.scope.ctes.holds(&node.right).check;
                let left = self.conjunction(&node.left, true, keys, guarded, follows)?;
                let next = Self {
                    behind: self.behind || held.is_some_and(|held| held.overtaken(self.left)),
                    failing: self.failing || held.is_some_and(|held| held.check),
                    ..*self
                };
                let guarded = guarded.map(|before| before || guard);
                let right = next.conjunction(&node.right, true, keys, guarded, later)?;
                Ok(finished(format!("{left} AND {right}"), nested))
            }
            _ if !self.plus
                && (self.scope.ctes).forgets(self.place.0, self.place.1, expression) =>
            {
                // SQLite uses no index for a value behind a `+`, and so copies no such test.
                let test = Self {
                    plus: true,
                    ..*self
                };
                let test = test.conjunction(expression, false, keys, guarded, later)?;
                Ok(format!("+({test})"))
            }
            _ if guarded == Some(true) && self.scope.ctes.holds(expression).check => {
                let test = self.expression(expression, false, keys)?;
                Ok(format!("(SELECT {test})"))
            }
            _ if later
                && (matches!(expression, ExpressionIR::ExistsIR(_))
                    || matches!(expression, ExpressionIR::FieldRefIR(_))
                        && self.scope.ctes.holds(expression).unseen) =>
            {
                let test = self.expression(expression, false, keys)?;
                Ok(format!("{test} <> 0"))
            }
            ExpressionIR::BetweenIR(range) if let Some(tests) = split(range) => {
                self.condition(&tests, nested, keys)
            }
            _ if let Some(carried) = self.carried(expression).filter(|_| keys.is_none()) => {
                self.expression(&carried, nested, keys)
            }
            _ if let Some((column, value)) = self.apart(expression).filter(|_| keys.is_none()) => {
                let (tag, value_type) = (read_as([column, value]), column.value_type());
                let own = self.operand(column, tag, keys)?;
                let sql = self.comparison_operand(column, value, tag, keys)?;
                let looped = self.looped_by(column);
                let test = match value_type.canonical_name.as_str() {
                    // In a CAST the value for a NULL would be an empty text. SQLite carries none by an IS.
                    _ if fills(value, looped) => {
                        format!("{own} IS {}", filled(value, looped, sql))
                    }
                    "Text" | "Date" | "Timestamp" => format!("{own} = {}", cast(&sql, value_type)),
                    _ => format!("{own} COLLATE BINARY = {sql}"),
                };
                Ok(finished(test, nested))
            }
            _ => {
                let moved = keys.is_none() && self.moves(expression);
                let moved = moved.then(|| self.alone(expression));
                match moved.as_ref().unwrap_or(expression) {
                    ExpressionIR::BetweenIR(range) => {
                        Ok(finished(self.between(range, false, keys)?, nested))
                    }
                    test => Self {
                        test: true,
                        column: false,
                        // Within a `not` or another `or` a comparison or a list gives its NULL on.
                        looped: (self.looped).filter(|_| {
                            matches!(test, ExpressionIR::ComparisonIR(_))
                                || self.lists.is_some() && equates(test)
                        }),
                        lists: (self.lists).filter(|_| {
                            matches!(test, ExpressionIR::MembershipIR(_)) || equates(test)
                        }),
                        ..*self
                    }
                    .expression(test, nested, keys),
                }
            }
        })
    }

    /// `test`, a part of a condition that compares a column with a constant, behind a check as an
    /// `IS`. SQLite writes the constant that an `=` gives a column into the other parts, where a
    /// guard of the check would leave out no row any more. An index finds the rows of an `IS` too. An
    /// `IS` is true for two NULLs, so beside a value that can be NULL the column has a `+` instead.
    fn carried(&self, test: &ExpressionIR) -> Option<ExpressionIR> {
        let (column, value) = fixed(test).filter(|_| self.failing)?;
        let same = matches!(test, ExpressionIR::CallIR(_));
        let guards = || {
            self.position
                .or(self.enclosing)
                .is_none_or(|at| self.scope.ctes.guards(at, column))
        };
        let null = value.value_type().nullability != NullabilityIR::NonNull || fails(value);
        (!same && is_column(column) && guards()).then(|| {
            let (left, operator) = if null {
                let bare = ExpressionIR::UnaryIR(Arc::new(UnaryIR {
                    span: column.span().clone(),
                    value_type: column.value_type().clone(),
                    operator: "+".to_owned(),
                    operand: column.clone(),
                }));
                (bare, "==")
            } else {
                (column.clone(), "is")
            };
            ExpressionIR::ComparisonIR(Arc::new(ComparisonIR {
                span: test.span().clone(),
                value_type: test.value_type().clone(),
                left,
                operator: operator.to_owned(),
                right: value.clone(),
            }))
        })
    }

    /// The column and the constant that `test`, a part of a condition, compares, if SQLite must carry the
    /// constant nowhere ([`Ctes::calls`]). A CTE can give this. SQLite carries none in a CAST, nor by an IS or
    /// beside a COLLATE at the column. A text keeps the collation of its column, by which a file compares it.
    fn apart<'e>(&self, test: &'e ExpressionIR) -> Option<(&'e ExpressionIR, &'e ExpressionIR)> {
        let [left, right] = sides(test).filter(|_| !matches!(test, ExpressionIR::CallIR(_)))?;
        let (ctes, at) = (&self.scope.ctes, self.place.0);
        ([(left, right), (right, left)].into_iter())
            .filter(|(own, value)| ctes.calls(at, own) && ctes.gives(at, value))
            // A column in a COALESCE takes no constant.
            .find(|(own, value)| !fills(own, self.looped_by(value)))
            .filter(|_| !self.moves(test))
    }

    /// The `looped` input, if `value` reads it.
    fn looped_by(&self, value: &ExpressionIR) -> Option<(i64, bool)> {
        (self.looped).filter(|(own, _)| reads(value, &|input| input == *own))
    }

    /// Whether `test`, a part of a condition, needs a subquery that SQLite sees. SQLite 3.53.1 runs the
    /// parts that hold a subquery of the row after all others, in the order of the SQL, and takes
    /// none of them into a CTE. So it would run a check before such a part that stands before it,
    /// for a row that this one leaves out. Beside an `OR` that it finds by several indexes, it
    /// [loses](Ctes::loses) rows by a part whose subquery it does not see.
    fn moves(&self, test: &ExpressionIR) -> bool {
        let found = self.scope.ctes.holds(test);
        // SQLite evaluates a correlated NOT EXISTS first if both tests are
        // subqueries. Keep the join searchable when no operation can fail on
        // the actual VALUES rows. Checks inherited from a CTE still count.
        self.behind
            && found.check
            && !found.stage
            && (self.scope.values.is_empty()
                || self.scope.ctes.fails(test)
                || checked_with(test, Some(self.scope.values)))
            || self.scope.ctes.loses(test)
    }

    /// `test` with a subquery in each operand of its ANDs and ORs that holds a check or a subquery
    /// that SQLite does not see. In a subquery of its own, SQLite would run both sides of an `OR`,
    /// and find no rows by them. Beside a side with a subquery it runs one without first.
    fn alone(&self, test: &ExpressionIR) -> ExpressionIR {
        let ctes = &self.scope.ctes;
        let alone = |value: &ExpressionIR| time_call(value, ALONE, vec![value.clone()]);
        let operands = |change: &dyn Fn(&ExpressionIR) -> ExpressionIR| {
            let mut own = true;
            test.rewrite(&mut |part| (!std::mem::take(&mut own)).then(|| change(part)))
        };
        let compared = || {
            let chosen = ctes.unsearched(test, self.left);
            operands(
                &|side| match chosen.is_some_and(|chosen| std::ptr::eq(chosen, side)) {
                    true => alone(side),
                    false => side.clone(),
                },
            )
        };
        let held = ctes.holds(test);
        match test {
            // The condition of an `any(...)` has parts of its own.
            ExpressionIR::ExistsIR(_) => test.clone(),
            _ if !held.check && !held.unseen => test.clone(),
            ExpressionIR::BinaryIR(_) => operands(&|side| self.alone(side)),
            ExpressionIR::UnaryIR(node) if node.operator == "not" => {
                operands(&|side| self.alone(side))
            }
            ExpressionIR::BetweenIR(range) if let Some(tests) = split(range) => self.alone(&tests),
            ExpressionIR::ComparisonIR(_)
            | ExpressionIR::BetweenIR(_)
            | ExpressionIR::MembershipIR(_) => compared(),
            ExpressionIR::CallIR(call) if call.callee == "same_value" => compared(),
            _ => alone(test),
        }
    }

    /// Tests of group keys that cannot fail, before a CASE that has them too: SQLite moves each to
    /// the rows, through an index where one fits, and computes no key for a row that it leaves out.
    fn early<'e>(
        &self,
        of_keys: impl Iterator<Item = &'e ExpressionIR>,
        keys: Option<&[ExpressionIR]>,
    ) -> SqlResultOf<String> {
        let mut sql = String::new();
        for test in of_keys {
            let constant = |value: &ExpressionIR| columns(value).is_empty() && !holds_exists(value);
            let range = match test {
                ExpressionIR::ComparisonIR(n) if n.operator == "==" => {
                    early_range(&n.left, std::slice::from_ref(&n.right), constant)
                }
                ExpressionIR::MembershipIR(n) if !n.negated => {
                    early_range(&n.value, &n.options, constant)
                }
                _ => None,
            };
            if let Some((value, bound)) = range {
                let tag = read_as([value, bound]);
                let key = self.operand(value, tag, keys)?;
                let bound = self.comparison_operand(value, bound, tag, keys)?;
                sql += &format!("({key} BETWEEN {bound} AND {bound})");
            } else {
                sql += &self.condition(test, true, keys)?;
            }
            sql += " AND ";
        }
        Ok(sql)
    }

    /// The tests of a WHERE over groups that have none of them, as one part that ends at the first
    /// that is not true: SQLite moves the parts of an AND into the groups, the last one first.
    fn one_by_one(&self, condition: &ExpressionIR) -> SqlResultOf<String> {
        let tests = tests(condition);
        let Some((last, before)) = tests.split_last().filter(|(_, before)| !before.is_empty())
        else {
            return self.condition(condition, false, None);
        };
        let mut sql = "CASE".to_owned();
        for test in before {
            let test = self.expression(test, false, None)?;
            // `IS NOT TRUE` would compare with a column or an output of the name TRUE.
            sql += &format!(" WHEN NOT COALESCE({test}, 0) THEN 0");
        }
        let last = self.expression(last, false, None)?;
        Ok(format!("{sql} ELSE {last} END"))
    }

    fn render_value(
        &self,
        expression: &ExpressionIR,
        nested: bool,
        keys: Option<&[ExpressionIR]>,
        bytes_field: bool,
    ) -> SqlResultOf<String> {
        let part = match expression {
            ExpressionIR::BinaryIR(_) | ExpressionIR::BetweenIR(_) => true,
            ExpressionIR::UnaryIR(node) => node.operator == "not",
            _ => false,
        };
        let (test, column) = (self.test && part, self.column && part);
        render::expression(over_limit, || {
            Self {
                test,
                column,
                ..*self
            }
            .value_sql(expression, nested, keys, bytes_field)
        })
    }

    fn value_sql(
        &self,
        expression: &ExpressionIR,
        nested: bool,
        keys: Option<&[ExpressionIR]>,
        bytes_field: bool,
    ) -> SqlResultOf<String> {
        // A key is a value of each row, as the GROUP BY writes it.
        let keys = keys.filter(|keys| !keys.iter().any(|key| is_key(key, expression)));
        let sql = match expression {
            // The value of rows that compare equal (`relations::one_zero`).
            ExpressionIR::AggregateCallIR(call) if call.function == "one_zero" => {
                let value = self.expression(&call.arguments[0], false, keys)?;
                format!("{value}{FILE_ONE_ZERO}")
            }
            ExpressionIR::AggregateCallIR(call) if call.function == TOTALLED => "NULL".to_owned(),
            ExpressionIR::AggregateCallIR(call) if keys.is_some() => {
                return self._aggregate(call);
            }
            ExpressionIR::FieldRefIR(reference) => {
                // A column of the derived tables of an asof JOIN (`latest_rows`).
                if let (None, [table]) = (&reference.field, &reference.qualifier[..]) {
                    let table = quote_identifier(table, "input identifier")?;
                    let column = quote_identifier(&reference.name, "column identifier")?;
                    return Ok(format!("{table}.{column}"));
                }
                let (field, input) = self.field(reference)?;
                if !(bytes_field && is_bytes(&reference.value_type)) {
                    _value_type(&reference.value_type, &format!("field {}", field.name))?;
                }
                if keys.is_some() {
                    return Err(sqlite_error(
                        "SQLite output of an aggregated relation must be a GROUP BY key, an aggregate or a literal",
                    ));
                }
                return input.column(field);
            }
            ExpressionIR::AnyFieldIR(field) => {
                if !(bytes_field && is_bytes(&field.value_type)) {
                    _value_type(&field.value_type, &format!("field {}", field.name))?;
                }
                let binding = quote_identifier(&field.binding, "input identifier")?;
                let column = quote_identifier(&field.name, "column identifier")?;
                return Ok(format!("{binding}.{column}"));
            }
            ExpressionIR::ExistsIR(exists) => {
                let (table, _) = self.scope.input(&exists.target, Some(&exists.binding))?;
                let below = Self {
                    position: None,
                    enclosing: self.position.or(self.enclosing),
                    place: (self.place.0, Place::Any),
                    plus: false,
                    failing: self.failing || self.scope.ctes.fails_in(&exists.target),
                    ..*self
                };
                let test = below.conjunction(&exists.predicate, false, keys, Some(false), false)?;
                return Ok(format!("EXISTS (SELECT 1 FROM {table} WHERE {test})"));
            }
            ExpressionIR::LiteralIR(literal) => {
                if !matches!(literal.value, StaticValue::None) {
                    _value_type(&literal.value_type, "a literal")?;
                }
                return render_literal(&literal.value);
            }
            ExpressionIR::ComparisonIR(comparison)
                if matches!(comparison.operator.as_str(), "like" | "not like") =>
            {
                let value = self.expression(&comparison.left, true, keys)?;
                let pattern = text_literal(&comparison.right).and_then(glob_pattern);
                let pattern = pattern.ok_or_else(|| sqlite_error("SQLite single-file SQL has `like` only with a literal pattern of at most 50,000 bytes, without U+FFFD, U+FFFE and U+FFFF, which GLOB cannot tell apart"))?;
                let pattern = render_literal(&StaticValue::Str(pattern.as_str().into()))?;
                let operator = match comparison.operator.as_str() {
                    "like" => "GLOB",
                    _ => "NOT GLOB",
                };
                format!("{value} {operator} {pattern}")
            }
            ExpressionIR::ComparisonIR(comparison) => {
                let Some(operator) = lookup(_COMPARISONS, &comparison.operator) else {
                    return Err(_unsupported(&format!("operator {}", comparison.operator)));
                };
                let bytes = matches!(operator, "=" | "<>")
                    && comparison.left.value_type().canonical_name == "Bytes"
                    && comparison.right.value_type().canonical_name == "Bytes";
                let (left, right) = (&comparison.left, &comparison.right);
                let sides = Self {
                    looped: None,
                    ..*self
                };
                let (value, other) = if bytes {
                    let side = |side| sides.render_value(side, true, keys, true);
                    (side(left)?, side(right)?)
                } else {
                    let tag = read_as([left, right]);
                    let value = sides.operand(left, tag, keys)?;
                    (value, sides.comparison_operand(left, right, tag, keys)?)
                };
                let own = self.looped_by(left).or(self.looped_by(right));
                let own = own.filter(|_| operator == "=");
                let (value, other) = (filled(left, own, value), filled(right, own, other));
                format!("{value} {operator} {other}")
            }
            ExpressionIR::BetweenIR(range) => match split(range) {
                Some(tests) => return self.value_sql(&tests, nested, keys, bytes_field),
                None => self.between(range, true, keys)?,
            },
            ExpressionIR::MembershipIR(test) => {
                let tag = read_as(std::iter::once(&test.value).chain(&test.options));
                let own = Self {
                    looped: None,
                    lists: None,
                    ..*self
                };
                let value = own.operand(&test.value, tag, keys)?;
                if test.options.is_empty() {
                    return Ok(if test.negated { "1" } else { "0" }.to_owned());
                }
                let options = (test.options.iter()).map(|item| {
                    let sql = own.comparison_operand(&test.value, item, tag, keys)?;
                    let list = self.lists.filter(|_| !test.negated);
                    Ok(match (list, empty(&test.value)) {
                        (Some(_), empty) if null_literal(item) => empty.to_owned(),
                        (Some(filled), empty) if !known(item, filled) => {
                            format!("COALESCE({sql}, {empty})")
                        }
                        _ => sql,
                    })
                });
                let options = options.collect::<SqlResultOf<Vec<_>>>()?;
                let operator = if test.negated { "NOT IN" } else { "IN" };
                format!("{value} {operator} ({})", options.join(", "))
            }
            ExpressionIR::BinaryIR(binary) => match lookup(_CONNECTIVES, &binary.operator) {
                Some(operator) => {
                    let own = !self.plain && checked(&binary.right);
                    let test = self.test && !own;
                    let column = self.column && !own;
                    let sides = Self {
                        test,
                        column,
                        ..*self
                    };
                    // The CASE below keeps its right side from the row, but a check that comes in
                    // with a column has no second text without it. SQLite computes the items of an
                    // IN list in their order, up to the first that matches, and both sides of an
                    // AND or OR that is a value. A list holds no subquery, beside which SQLite
                    // would compute an ordered CTE by itself, for every row. But it finds rows by the
                    // sides of an AND or OR alone. So one that is a condition of a reader too has a
                    // subquery in the right side instead, which SQLite does not run where the left one
                    // decides. In a condition only a left side with a subquery runs after the right.
                    let right = &binary.right;
                    let ctes = &self.scope.ctes;
                    let guarded = !own && keys.is_none() && ctes.fails(right);
                    let listed = guarded && !self.test && !self.column;
                    let late = || ctes.holds(&binary.left).stage;
                    let alone =
                        guarded && (self.column || self.test && late()) && !stands_alone(right);
                    let alone = alone.then(|| self.alone(right));
                    let right = alone.as_ref().unwrap_or(right);
                    let side = |side| {
                        let nested = !(listed && is_truth(side));
                        let sql = sides.expression(side, nested, keys)?;
                        Ok(match listed && nested {
                            true => format!("{sql} <> 0"),
                            false => sql,
                        })
                    };
                    let (left, right) = (side(&binary.left)?, side(right)?);
                    if listed {
                        match operator {
                            "AND" => format!("0 NOT IN ({left}, {right})"),
                            _ => format!("1 IN ({left}, {right})"),
                        }
                    } else if !own {
                        format!("{left} {operator} {right}")
                    } else {
                        // SQLite computes both sides of an AND or OR that is a value. The CASE
                        // keeps the checks of the right one from a row that the left one decides.
                        let plain = sides.unchecked().expression(&binary.left, true, keys)?;
                        let decided = match operator {
                            "AND" => "= 0 THEN 0",
                            _ => "<> 0 THEN 1",
                        };
                        format!("CASE WHEN {left} {decided} ELSE {plain} {operator} {right} END")
                    }
                }
                None => self.arithmetic(binary, fails(expression), keys)?,
            },
            ExpressionIR::UnaryIR(unary) => {
                let arg = &unary.operand;
                match (
                    unary.operator.as_str(),
                    arg.value_type().canonical_name.as_str(),
                ) {
                    ("not", _) => format!("NOT {}", self.expression(arg, true, keys)?),
                    // Of a type that has no other sign only `latest_rows::unsought` writes one.
                    ("+", _) => format!("+{}", self.expression(arg, true, keys)?),
                    ("-", "Duration") => format!("-{}", self.expression(arg, true, keys)?),
                    ("-", "Float") => format!("-1.0 * {}", self.expression(arg, true, keys)?),
                    ("-", "Int")
                        if let ExpressionIR::LiteralIR(literal) = arg
                            && let StaticValue::Int(n) = literal.value
                            && (0..=i128::from(i64::MAX) + 1).contains(&n) =>
                    {
                        format!("-{n}")
                    }
                    ("-", "Int") => self.int(fails(expression), |statement| {
                        Ok(format!("-{}", statement.option(arg, keys)?))
                    })?,
                    (operator, tag) => return Err(_unsupported(&format!("{operator} {tag}"))),
                }
            }
            // A dotted literal is a Decimal, which SQLite does not hold; `Float(0.5)` is a REAL.
            ExpressionIR::CastIR(cast)
                if cast.value_type.canonical_name == "Float"
                    && let ExpressionIR::LiteralIR(literal) = &cast.value
                    && matches!(literal.value, StaticValue::Decimal(_)) =>
            {
                return render_literal(&literal.value);
            }
            ExpressionIR::CastIR(cast) => {
                let target = match (
                    cast.value.value_type().canonical_name.as_str(),
                    cast.value_type.canonical_name.as_str(),
                ) {
                    ("Int", "Float") => "REAL",
                    ("Int", "Text") => "TEXT",
                    _ => return Err(_unsupported("cast")),
                };
                format!(
                    "CAST({} AS {target})",
                    self.expression(&cast.value, true, keys)?
                )
            }
            ExpressionIR::IsNullIR(test) => {
                let operator = if test.negated {
                    "IS NOT NULL"
                } else {
                    "IS NULL"
                };
                format!(
                    "{} {operator}",
                    self.render_value(&test.value, true, keys, true)?
                )
            }
            ExpressionIR::AggregateCallIR(_) => {
                return Err(_unsupported("aggregate inside an expression"));
            }
            ExpressionIR::ConditionalIR(conditional) => {
                // Keep the same guidance for the form written by migrate.
                if conditional.value_type.canonical_name == "Decimal"
                    && matches!(&conditional.when_true, ExpressionIR::AggregateCallIR(call) if call.function == "sum")
                {
                    return Err(decimal_sum_error());
                }
                _value_type(&conditional.value_type, "a conditional")?;
                let tag = &conditional.value_type.canonical_name;
                if !typed_or_null(&conditional.condition, "Bool")
                    || !typed_or_null(&conditional.when_true, tag)
                    || !typed_or_null(&conditional.when_false, tag)
                {
                    return Err(_unsupported("conditional expression"));
                }
                let test = Self {
                    test: true,
                    ..*self
                };
                let condition = test.option(&conditional.condition, keys)?;
                let yes = self.option(&conditional.when_true, keys)?;
                let no = self.option(&conditional.when_false, keys)?;
                format!("CASE WHEN {condition} THEN {yes} ELSE {no} END")
            }
            // A value of a group reads keys and aggregates, which SQLite has computed.
            ExpressionIR::CallIR(call)
                if keys.is_none() && self.scope.ctes.recomputes(call, !self.plain) =>
            {
                return self.over_operands(call);
            }
            ExpressionIR::CallIR(call) if call.callee == ALONE => {
                let value = self.render_value(&call.arguments[0], false, keys, true)?;
                return Ok(format!("(SELECT {value})"));
            }
            ExpressionIR::CallIR(call) => self.scalar(call, keys)?,
            other => return Err(_unsupported(&_forms(other))),
        };
        Ok(finished(sql, nested))
    }

    /// Only allow a bare NULL where its enclosing expression supplies the type.
    fn option(&self, arg: &ExpressionIR, keys: Option<&[ExpressionIR]>) -> SqlResultOf<String> {
        if null_literal(arg) {
            return Ok("NULL".to_owned());
        }
        self.expression(arg, true, keys)
    }

    /// An `Int` operation. SQLite turns a result outside signed 64 bits into a REAL without an
    /// error. The operands run their own checks in the first read of `value`.
    fn int(
        &self,
        fails: bool,
        value: impl Fn(&Self) -> SqlResultOf<String>,
    ) -> SqlResultOf<String> {
        let checked = value(self)?;
        if self.plain || !fails {
            return Ok(checked);
        }
        let plain = value(&self.unchecked())?;
        Ok(format!(
            "CASE TYPEOF({checked}) WHEN 'real' THEN {OVERFLOW} ELSE {plain} END"
        ))
    }

    /// The call `call` over its operands, which a SELECT without a table computes once.
    fn over_operands(&self, call: &CallIR) -> SqlResultOf<String> {
        _value_type(&call.value_type, "a function result")?;
        let form = call_form(call, !self.plain);
        let (reads, close) =
            form.ok_or_else(|| _unsupported(&format!("function {}", call.callee)))?;
        let arguments = &call.arguments;
        let mut operands = BTreeMap::new();
        for (_, at) in &reads {
            let operand = (arguments.get(*at)).ok_or_else(|| _unsupported("operand"))?;
            if let (false, Entry::Vacant(place)) = (
                matches!(operand, ExpressionIR::LiteralIR(_)),
                operands.entry(*at),
            ) {
                place.insert(self.expression(operand, false, None)?);
            }
        }
        let mut value = String::new();
        for (text, at) in &reads {
            value.push_str(text);
            value.push_str(&match operands.contains_key(at) {
                true => format!("`o{at}`"),
                false => self.option(&arguments[*at], None)?,
            });
        }
        let operands = (operands.iter()).map(|(at, operand)| format!("{operand} AS `o{at}`"));
        let operands = operands.collect::<Vec<_>>().join(", ");
        Ok(format!(
            "(SELECT {value}{close} FROM (SELECT {operands})){HIDDEN}"
        ))
    }

    fn unchecked(&self) -> Self {
        Self {
            plain: true,
            ..*self
        }
    }

    /// Whether SQLite [would skip](skips_beside_null) a check in one of `operands`, also one that comes in
    /// with a column. It computes what a value of a group reads before that value.
    fn skips(&self, operands: [&ExpressionIR; 2], keys: Option<&[ExpressionIR]>) -> bool {
        let [left, right] = operands;
        let brings = |operand: &ExpressionIR, other: &ExpressionIR| {
            keys.is_none() && can_skip(operand, other) && self.scope.ctes.holds(operand).check
        };
        !self.plain && (skips_beside_null(operands) || brings(left, right) || brings(right, left))
    }

    /// Arithmetic of two numbers with the checks of PostgreSQL's operators. For a `Float` result
    /// SQLite returns an infinity past the finite range, a zero for a product or quotient that
    /// underflows and NULL for a zero divisor.
    fn arithmetic(
        &self,
        binary: &BinaryIR,
        fails: bool,
        keys: Option<&[ExpressionIR]>,
    ) -> SqlResultOf<String> {
        let operator = binary.operator.as_str();
        let operands = [&binary.left, &binary.right];
        let of = |names: &[&str]| {
            operands
                .iter()
                .all(|operand| names.iter().any(|name| typed_or_null(operand, name)))
        };
        let sides = |statement: &Self| -> SqlResultOf<_> {
            let [left, right] = operands.map(|operand| statement.option(operand, keys));
            Ok((left?, right?))
        };
        let null = |(left, right): &(String, String)| null_beside(left, right);
        let skipped = self.skips(operands, keys);
        let first = if skipped { self.unchecked() } else { *self };
        let whole = |sql: String| -> SqlResultOf<String> {
            Ok(match skipped {
                true => format!("CASE WHEN {} ELSE {sql} END", null(&sides(self)?)),
                false => sql,
            })
        };
        match (binary.value_type.canonical_name.as_str(), operator) {
            ("Int", "+" | "-" | "*") if of(&["Int"]) => {
                return whole(self.int(fails, |statement| {
                    let (left, right) = sides(if statement.plain { statement } else { &first })?;
                    Ok(format!("{left} {operator} {right}"))
                })?);
            }
            ("Int", "/" | "%") if of(&["Int"]) => {
                let (left, right) = sides(&first)?;
                if self.plain || !fails {
                    return whole(format!("{left} {operator} {right}"));
                }
                // SQLite returns NULL for a zero divisor. Only the quotient of the least
                // integer and -1 leaves 64 bits.
                let (l, r) = sides(&self.unchecked())?;
                let overflow = match operator {
                    "/" => format!(" WHEN 'real' THEN {OVERFLOW}"),
                    _ => String::new(),
                };
                return whole(format!(
                    "CASE TYPEOF({left} {operator} {right}){overflow} WHEN 'null' THEN JSON_EXTRACT('{{}}', CASE WHEN {r} = 0 AND {l} IS NOT NULL THEN 'Pietto Int division by zero' END) ELSE {l} {operator} {r} END"
                ));
            }
            // Any that can leave the range is a call (`sqlite_times`).
            ("Duration", "+" | "-" | "*") if of(&["Duration", "Int"]) => {
                let (left, right) = sides(&first)?;
                return whole(format!("{left} {operator} {right}"));
            }
            ("Float", "+" | "-" | "*" | "/") if of(&["Int", "Float"]) => {}
            _ => {
                let [left, right] = operands.map(|operand| &operand.value_type().canonical_name);
                return Err(_unsupported(&format!("{left} {operator} {right}")));
            }
        }
        let checked = sides(self)?;
        if self.plain {
            return Ok(format!("{} {operator} {}", checked.0, checked.1));
        }
        let plain = sides(&self.unchecked())?;
        let (left, right) = &plain;
        let copies = if matches!(operator, "*" | "/") { 6 } else { 3 };
        render::fits(copies * (left.len() + right.len()), over_limit)?;
        let value = format!("({left} {operator} {right})");
        // The first test runs the checks inside each operand once, left to right. The rest
        // repeats plain values.
        let operands = if checked == plain && !skipped {
            String::new()
        } else {
            null(&checked) + " WHEN "
        };
        let underflow = format!("{value} = 0 THEN 'Pietto Float underflow' WHEN ");
        let (kept, causes) = match operator {
            "*" => (
                format!(" AND ({value} <> 0 OR {left} = 0 OR {right} = 0)"),
                underflow,
            ),
            "/" => (
                format!(" AND ({value} <> 0 OR {left} = 0)"),
                format!(
                    "{right} = 0 AND {left} IS NOT NULL THEN 'Pietto Float division by zero' WHEN {underflow}"
                ),
            ),
            _ => (String::new(), String::new()),
        };
        Ok(format!(
            "CASE WHEN {operands}{value} {FINITE}{kept} THEN {left} {operator} {right} ELSE JSON_EXTRACT('{{}}', CASE WHEN {causes}{value} IS NOT NULL THEN 'Pietto Float overflow' END) END"
        ))
    }

    fn scalar(&self, call: &CallIR, keys: Option<&[ExpressionIR]>) -> SqlResultOf<String> {
        let name = call.callee.as_str();
        let refused = || _unsupported(&format!("function {name}"));
        let args = call.arguments.as_slice();
        if let Some((reads, close)) = call_form(call, !self.plain) {
            _value_type(&call.value_type, "a function result")?;
            let skipped = joined(call).filter(|sides| self.skips(*sides, keys));
            let parts = reads.iter().enumerate().map(|(i, (text, at))| {
                let arg = args.get(*at).ok_or_else(refused)?;
                // Only the first read of a value runs its checks.
                let again = skipped.is_some() || reads[..i].iter().any(|(_, read)| read == at);
                let read = if again {
                    self.unchecked().option(arg, keys)?
                } else {
                    self.option(arg, keys)?
                };
                Ok(format!("{text}{read}"))
            });
            let sql = parts.collect::<SqlResultOf<Vec<_>>>()?.concat() + &close;
            return Ok(match skipped {
                Some([left, right]) => {
                    let null = null_beside(&self.option(left, keys)?, &self.option(right, keys)?);
                    format!("CASE WHEN {null} ELSE {sql} END")
                }
                None => sql,
            });
        }
        let tag = match name {
            "same_value" | "nullif" => read_as(args),
            _ => None,
        };
        let admitted = match (name, args) {
            ("abs", [arg]) => matches!(
                arg.value_type().canonical_name.as_str(),
                "Float" | "Int" | "Duration"
            ),
            ("sign", [arg]) => arg.value_type().canonical_name == "Int",
            ("coalesce", [_, _, ..]) => {
                args.len() <= 1000
                    && args
                        .iter()
                        .all(|arg| typed_or_null(arg, &call.value_type.canonical_name))
            }
            ("concat", [_, _, ..]) => args.len() <= 500,
            ("same_value" | "nullif", [lhs, rhs]) => {
                (name == "nullif" && args.iter().any(null_literal))
                    || kind(lhs, tag) == kind(rhs, tag)
            }
            ("lpad", [_, width, fill]) if padded(width, fill).is_none() => {
                return Err(sqlite_error(
                    "SQLite single-file SQL has `lpad` only with a literal width from 0 to 256 and a literal fill character",
                ));
            }
            ("trim" | "lower" | "upper" | "len", [_])
            | ("contains" | "starts_with" | "ends_with", [_, _])
            | ("substr" | "replace" | "lpad", [_, _, _]) => true,
            _ => false,
        };
        if !admitted {
            return Err(refused());
        }
        _value_type(&call.value_type, "a function result")?;
        let bytes = name == "same_value" && args[0].value_type().canonical_name == "Bytes";
        let sql = args.iter().map(|arg| match arg {
            _ if bytes => self.render_value(arg, true, keys, true),
            _ if tag.is_none() || null_literal(arg) => self.option(arg, keys),
            _ => self.operand(arg, tag, keys),
        });
        let sql = sql.collect::<SqlResultOf<Vec<_>>>()?;
        Ok(match name {
            "sign" => format!("SIGN({})", sql[0]),
            // ABS of the least integer fails with SQLite's own `integer overflow`. A plain repeat
            // must not fail, as SQLite computes it for a row that takes another branch.
            "abs" if call.value_type.canonical_name == "Int" && self.plain => {
                format!("ABS(NULLIF({}, -9223372036854775807 - 1))", sql[0])
            }
            "abs" if call.value_type.canonical_name != "Float" => format!("ABS({})", sql[0]),
            "abs" => format!("ABS({}) + 0.0", sql[0]),
            "coalesce" => format!("COALESCE({})", sql.join(", ")),
            "nullif" => format!("NULLIF({}, {})", sql[0], sql[1]),
            "same_value" => format!("{} IS NOT DISTINCT FROM {}", sql[0], sql[1]),
            "concat" => concat(&sql),
            "trim" => format!("TRIM({})", sql[0]),
            "lower" => format!("LOWER({})", sql[0]),
            "upper" => format!("UPPER({})", sql[0]),
            "len" => format!("LENGTH({})", sql[0]),
            "substr" => format!("SUBSTR({})", sql.join(", ")),
            // SQLite's REPLACE of an empty text returns its first argument and reads no NULL
            // replacement.
            "replace"
                if matches!(&args[1], ExpressionIR::LiteralIR(search)
                    if matches!(&search.value, StaticValue::Str(text) if text.is_empty()))
                    && args[2].value_type().nullability != NullabilityIR::NonNull =>
            {
                format!("CASE WHEN {} IS NOT NULL THEN {} END", sql[2], sql[0])
            }
            // The search text may be empty, or not: the empty part of the replacement is NULL with
            // it.
            "replace"
                if text_literal(&args[1]).is_none()
                    && args[2].value_type().nullability != NullabilityIR::NonNull =>
            {
                let again = self.unchecked().option(&args[2], keys)?;
                format!("REPLACE({}) || SUBSTR({again}, 1, 0)", sql.join(", "))
            }
            "replace" => format!("REPLACE({})", sql.join(", ")),
            // At position 1 a negative length yields an empty prefix.
            "lpad" => {
                let pad = padded(&args[1], &args[2]).ok_or_else(refused)?;
                let pad = render_literal(&StaticValue::Str(pad.into()))?;
                let again = self.unchecked().option(&args[0], keys)?;
                format!(
                    "SUBSTR({pad}, 1, {} - LENGTH({})) || {again}",
                    sql[1], sql[0]
                )
            }
            "contains" => format!("INSTR({}, {}) > 0", sql[0], sql[1]),
            "starts_with" => format!("INSTR({}, {}) = 1", sql[0], sql[1]),
            // Compare the last bytes with those of the suffix. Prefix a NUL
            // because SQLite returns NULL for substr of a zero-length blob.
            "ends_with" if text_literal(&args[1]).is_some() => format!(
                "SUBSTR(CAST(X'0000' || {0} AS BLOB), -LENGTH(CAST({1} AS BLOB)), LENGTH(CAST({1} AS BLOB))) = CAST({1} AS BLOB)",
                sql[0], sql[1]
            ),
            // No text holds a NUL, so only a suffix can match with one after both.
            "ends_with" => format!(
                "INSTR(CAST({} || X'00' AS BLOB), CAST({} || X'00' AS BLOB)) > 0",
                sql[0], sql[1]
            ),
            _ => return Err(refused()),
        })
    }

    /// An operand of a test. Beside a `tag` value an Int is a Float, and a Text literal spells a
    /// Date or Timestamp, in more than the one way that the column stores it.
    fn operand(
        &self,
        operand: &ExpressionIR,
        tag: Option<&str>,
        keys: Option<&[ExpressionIR]>,
    ) -> SqlResultOf<String> {
        if floated(operand, tag) {
            let value = self.expression(operand, false, keys)?;
            return Ok(format!("CAST({value} AS REAL)"));
        }
        if let (Some(tag @ ("Date" | "Timestamp")), Some(text)) = (tag, text_literal(operand)) {
            return spelled_literal(tag, text).ok_or_else(|| {
                let form = match tag {
                    "Date" => "YYYY-MM-DD",
                    _ => "YYYY-MM-DD HH:MM:SS[.ffffff]",
                };
                let (shown, more) = render::shown_prefix(text);
                let more = if more { "..." } else { "" };
                sqlite_error(format!(
                    "SQLite single-file SQL compares a {tag} with a Text literal only in the form {form}, from the year 1000 to 9999; \"{shown}{more}\" spells no such {tag}"
                ))
            });
        }
        self.expression(operand, true, keys)
    }

    fn comparison_operand(
        &self,
        value: &ExpressionIR,
        operand: &ExpressionIR,
        tag: Option<&str>,
        keys: Option<&[ExpressionIR]>,
    ) -> SqlResultOf<String> {
        if null_literal(operand) {
            return Ok("NULL".to_owned());
        }
        let sql = self.operand(operand, tag, keys)?;
        let (left, right) = (kind(value, tag), kind(operand, tag));
        if left != right {
            return Err(sqlite_error(format!(
                "SQLite single-file SQL compares only values of one type; this comparison has {left} and {right}"
            )));
        }
        Ok(sql)
    }

    /// A group test, count or numeric aggregate over a checked row expression.
    fn _aggregate(&self, expression: &AggregateCallIR) -> SqlResultOf<String> {
        render::expression(over_limit, || self.aggregate_sql(expression))
    }

    fn aggregate_sql(&self, expression: &AggregateCallIR) -> SqlResultOf<String> {
        let function = expression.function.as_str();
        let arguments = &expression.arguments;
        // `time_calls` asks for that of arguments that it writes anew.
        let contract = || {
            arguments.iter().any(is_time_call)
                || aggregate_call_contract(function, arguments, &expression.value_type, &[], false)
        };
        if function == "string_agg" {
            if !matches!(arguments.as_slice(),[ExpressionIR::FieldRefIR(_),ExpressionIR::LiteralIR(delimiter)] if matches!(delimiter.value,StaticValue::Str(_)))
                || !aggregate_call_contract(
                    function,
                    arguments,
                    &expression.value_type,
                    &expression.order_by,
                    false,
                )
            {
                return Err(_unsupported("aggregate string_agg"));
            }
            let order = expression
                .order_by
                .iter()
                .map(|item| self.order_item(item, None))
                .collect::<SqlResultOf<Vec<_>>>()?
                .join(", ");
            return Ok(format!(
                "STRING_AGG({}, {} ORDER BY {order})",
                self.expression(&arguments[0], false, None)?,
                self.expression(&arguments[1], false, None)?
            ));
        }
        if expression.order_by.is_empty()
            && matches!(
                function,
                "sum" | "filtered_sum" | "filtered_count" | "group_any" | "group_all"
            )
        {
            if !contract() {
                return Err(sqlite_error(format!(
                    "SQLite aggregate {function} violates its IR contract"
                )));
            }
            if expression.value_type.canonical_name == "Decimal"
                && matches!(function, "sum" | "filtered_sum")
            {
                return Err(decimal_sum_error());
            }
            if function == "sum" {
                // Over values on one side of zero SQLite's own sum fails only where the total does.
                let sum = if one_sided(&arguments[0]) {
                    format!("SUM({})", self.expression(&arguments[0], false, None)?)
                } else {
                    self.sum(&expression.value_type, "", |statement| {
                        statement.expression(&arguments[0], true, None)
                    })?
                };
                return Ok(or_zero(sum, expression.or_zero, arguments, "0.0"));
            }
            if function == "filtered_sum" {
                let sum = self.sum(&expression.value_type, "", |statement| {
                    Ok(format!(
                        "CASE WHEN {} THEN {} END",
                        statement.expression(&arguments[1], false, None)?,
                        statement.expression(&arguments[0], false, None)?
                    ))
                })?;
                return Ok(format!("COALESCE({sum}, 0)"));
            }
            let test = self.expression(&arguments[0], false, None)?;
            return Ok(if function == "filtered_count" {
                format!("COUNT(CASE WHEN {test} THEN 1 END)")
            } else {
                crate::sql::expressions::render_group_test(function, &test)
            });
        }
        let extremum = lookup(_EXTREMA, function);
        if !expression.order_by.is_empty()
            || !(matches!(function, "count" | "count_distinct" | "avg") || extremum.is_some())
        {
            let written = match function {
                "count_distinct_tuple" => "count_distinct of several values",
                _ => function,
            };
            return Err(_unsupported(&format!("aggregate {written}")));
        }
        if arguments
            .iter()
            .any(|arg| !matches!(arg, ExpressionIR::FieldRefIR(_)))
            && !contract()
        {
            return Err(sqlite_error(format!(
                "SQLite aggregate {function} reads a field of the source directly"
            )));
        }
        let builtin =
            |name: &str, nullability| _is_builtin(&expression.value_type, name, nullability);
        if function == "count" {
            if arguments.len() > 1 || !builtin("Int", NullabilityIR::NonNull) {
                return Err(sqlite_error(
                    "SQLite aggregate count violates its IR contract",
                ));
            }
            return match arguments.first() {
                None => Ok("COUNT(*)".to_owned()),
                Some(argument) => Ok(format!(
                    "COUNT({})",
                    self.expression(argument, false, None)?
                )),
            };
        }
        if arguments.len() != 1 {
            return Err(sqlite_error(format!(
                "SQLite aggregate {function} expects 1 argument"
            )));
        }
        let argument = &arguments[0];
        let argument_sql = self.expression(argument, false, None)?;
        let argument_type = argument.value_type().canonical_name.as_str();
        if function == "count_distinct" {
            if !builtin("Int", NullabilityIR::NonNull) {
                return Err(sqlite_error(
                    "SQLite aggregate count_distinct violates its IR contract",
                ));
            }
            return Ok(format!("COUNT(DISTINCT {argument_sql})"));
        }
        if function == "avg" {
            if argument_type == "Duration" {
                return Err(_unsupported("avg of a Duration"));
            }
            if !builtin("Float", NullabilityIR::Nullable) {
                return Err(sqlite_error(
                    "SQLite aggregate avg violates its IR contract",
                ));
            }
            if argument_type == "Float" {
                return self.accumulated("AVG", "", |statement| {
                    statement.expression(argument, false, None)
                });
            }
            if argument_type != "Int" {
                return Err(sqlite_error(
                    "SQLite aggregate avg supports only Int and Float fields",
                ));
            }
            // The language casts an Int to the target's binary64 before averaging.
            return Ok(format!("AVG(CAST({argument_sql} AS REAL))"));
        }
        if !_EXTREMA_TYPES.contains(&argument_type) {
            return Err(sqlite_error(format!(
                "SQLite aggregate {function} supports only Int, Float, Date, Timestamp and Duration fields"
            )));
        }
        if !builtin(argument_type, NullabilityIR::Nullable) {
            return Err(sqlite_error(format!(
                "SQLite aggregate {function} violates its IR contract"
            )));
        }
        let extremum = extremum.ok_or_else(|| _unsupported(&format!("aggregate {function}")))?;
        Ok(format!("{extremum}({argument_sql})"))
    }

    /// A `sum` of the row values that `value` writes, of a group or `over` a window, NULL where
    /// there is none. SQLite's own
    /// integer sum fails as soon as a partial sum leaves signed 64 bits. The sums of the high
    /// and the low 32 bits hold every partial sum, so this one is exact or, where the total
    /// itself leaves 64 bits, `integer overflow`.
    fn sum(
        &self,
        value_type: &TypeRefIR,
        over: &str,
        value: impl Fn(&Self) -> SqlResultOf<String>,
    ) -> SqlResultOf<String> {
        if value_type.canonical_name == "Float" {
            return self.accumulated("SUM", over, value);
        }
        // Both sums read every row, so one of them runs the checks of the value.
        let high = format!("SUM({} >> 32){over}", value(self)?);
        let low = format!("SUM({} & 4294967295){over}", value(&self.unchecked())?);
        let top = format!("{high} + ({low} >> 32)");
        let total = format!("((({top}) << 32) | ({low} & 4294967295))");
        if self.plain {
            return Ok(total);
        }
        if value_type.canonical_name == "Duration" {
            return Ok(format!(
                "CASE WHEN {top} BETWEEN -2147483648 AND 2147483647 AND {total} BETWEEN -{MAX_DURATION} AND {MAX_DURATION} THEN {total} WHEN {high} IS NOT NULL THEN json_extract('{{}}', '{DURATION_OVERFLOW}') END"
            ));
        }
        Ok(format!(
            "CASE WHEN {top} BETWEEN -2147483648 AND 2147483647 THEN (({top}) << 32) | ({low} & 4294967295) WHEN {high} IS NOT NULL THEN {OVERFLOW} END"
        ))
    }

    /// A `Float` `sum` or `avg`, of a group or `over` a window. Its input is finite, so an
    /// infinity, or NULL where there was a value to add, is an overflow.
    fn accumulated(
        &self,
        function: &str,
        over: &str,
        value: impl Fn(&Self) -> SqlResultOf<String>,
    ) -> SqlResultOf<String> {
        let total = format!("{function}({}){over}", value(self)?);
        if self.plain {
            return Ok(total);
        }
        let counted = value(&self.unchecked())?;
        Ok(format!(
            "CASE WHEN {total} {FINITE} THEN {total} ELSE JSON_EXTRACT('{{}}', CASE WHEN COUNT({counted}){over} > 0 THEN 'Pietto Float overflow' END) END"
        ))
    }

    /// A window `count`, `sum`, `avg`, `min` or `max`.
    fn aggregate_window(
        &self,
        call: &AggregateWindowCallIR,
        keys: Option<&[ExpressionIR]>,
    ) -> SqlResultOf<String> {
        let function = call.function.as_str();
        let value = call.arguments.first();
        let of = value.map_or("", |value| value.value_type().canonical_name.as_str());
        let over = self.over(&call.spec, keys)?;
        let read = |statement: &Self| match value {
            Some(value) => statement.expression(value, false, keys),
            None => Ok("*".to_owned()),
        };
        let total = |function: &str| Ok(format!("{function}({}){over}", read(self)?));
        // SQLite runs the calls of one expression that have one OVER in one pass, so a test and
        // its result read the same frame, also where rows tie in its order.
        render::expression(over_limit, || match (function, of) {
            ("count", _) => total("COUNT"),
            ("min" | "max", of) if _EXTREMA_TYPES.contains(&of) => {
                let pick = lookup(_EXTREMA, function)
                    .ok_or_else(|| _unsupported(&format!("window {function} of {of}")))?;
                let extreme = total(pick)?;
                let zero = if of == "Float" { FILE_ONE_ZERO } else { "" };
                Ok(format!("{extreme}{zero}"))
            }
            ("sum", "Decimal") => Err(decimal_sum_error()),
            ("sum", "Int" | "Duration") => {
                let sum = self.sum(&call.value_type, &over, |statement| {
                    value.map_or(Err(_unsupported("window sum")), |value| {
                        statement.expression(value, true, keys)
                    })
                })?;
                Ok(or_zero(sum, call.or_zero, &call.arguments, "0.0"))
            }
            ("sum", "Float") | ("avg", "Float" | "Int") => {
                refuse_moving_frame(&call.spec)?;
                match (function, of) {
                    ("avg", "Int") => Ok(format!("AVG(CAST({} AS REAL)){over}", read(self)?)),
                    ("avg", _) => self.accumulated("AVG", &over, read),
                    _ => {
                        let sum = self.sum(&call.value_type, &over, read)?;
                        Ok(or_zero(sum, call.or_zero, &call.arguments, "0.0"))
                    }
                }
            }
            _ => Err(_unsupported(&format!("window {function} of {of}"))),
        })
    }

    /// A window that numbers rows or takes the value of another row.
    fn window(
        &self,
        call: &WindowCallIR,
        keys: Option<&[ExpressionIR]>,
        first: bool,
    ) -> SqlResultOf<String> {
        let name = call.identity.name.as_str();
        let refused = || _unsupported(&format!("window {name}"));
        // The language names each function as SQLite does.
        let function = name.to_ascii_uppercase();
        let count = |value: &ExpressionIR, least: i128| match value {
            ExpressionIR::LiteralIR(literal) => match literal.value {
                StaticValue::Int(n) if (least..=i128::from(i64::MAX)).contains(&n) => {
                    Ok(n.to_string())
                }
                _ => Err(refused()),
            },
            _ => Err(refused()),
        };
        let value = |value: &ExpressionIR| {
            _value_type(value.value_type(), "a window argument")?;
            self.expression(value, false, keys)
        };
        let arguments = match (name, call.arguments.as_slice()) {
            ("row_number" | "rank" | "dense_rank" | "percent_rank" | "cume_dist", []) => Vec::new(),
            ("ntile", [buckets]) => vec![count(buckets, 1)?],
            ("first_value" | "last_value", [of]) => vec![value(of)?],
            ("nth_value", [of, place]) => vec![value(of)?, count(place, 1)?],
            ("lag" | "lead", [of]) => vec![value(of)?],
            ("lag" | "lead", [of, offset]) => vec![value(of)?, count(offset, 0)?],
            ("lag" | "lead", [of, offset, default]) => {
                let tag = read_as([of]);
                let default = self.comparison_operand(of, default, tag, keys)?;
                vec![value(of)?, count(offset, 0)?, default]
            }
            _ => return Err(refused()),
        };
        if call.null_treatment == Some(WindowNullTreatmentIR::IgnoreNulls)
            || call.nth_direction == Some(WindowNthDirectionIR::FromLast)
        {
            return Err(_unsupported(&format!(
                "window {name} with `ignore nulls` or `from last`"
            )));
        }
        let over = self.over(&call.spec, keys)?;
        if first {
            // With exactly one plain MIN or MAX, SQLite takes every bare
            // column from the extremal row, or from one of the rows if the
            // table breaks the key and has only NULL there. Each group has
            // a first row. Keep the read of the order key and the original
            // rank predicate.
            let [order] = call.spec.order_by.as_slice() else {
                return Err(refused());
            };
            let pick = match order.direction {
                OrderDirectionIR::Asc => "MIN",
                OrderDirectionIR::Desc => "MAX",
            };
            let key = self.key(&order.expression, keys)?;
            return Ok(format!(
                "CASE WHEN {pick}({key}) IS NOT NULL THEN 1 ELSE 1 END"
            ));
        }
        Ok(format!("{function}({}){over}", arguments.join(", ")))
    }

    fn over(&self, spec: &WindowSpecIR, keys: Option<&[ExpressionIR]>) -> SqlResultOf<String> {
        let mut clauses = Vec::new();
        let partition = (spec.partition_by.iter()).map(|key| (key, (false, true)));
        let order = (spec.order_by.iter())
            .map(|item| (&item.expression, way(item.direction, item.nulls_first)));
        let order: Vec<_> = partition.chain(order).collect();
        let turned = self.turned(keys.unwrap_or_default(), &order);
        let first = keys.is_none() && self.takes_product(&order, false);
        let turned = turned.or(first.then_some(0));
        let sort = |at| if turned == Some(at) { "+" } else { "" };
        if !spec.partition_by.is_empty() {
            let items = (spec.partition_by.iter().enumerate()).map(|(at, key)| {
                Ok(format!(
                    "{}{}",
                    sort(at),
                    self.expression(key, false, keys)?
                ))
            });
            let items = items.collect::<SqlResultOf<Vec<_>>>()?;
            clauses.push(format!("PARTITION BY {}", items.join(", ")));
        }
        if !spec.order_by.is_empty() {
            let items = (spec.order_by.iter().enumerate()).map(|(at, item)| {
                let key = self.expression(&item.expression, false, keys)?;
                let order = order_words(item.direction, item.nulls_first);
                Ok(format!(
                    "{}{key} {order}",
                    sort(spec.partition_by.len() + at)
                ))
            });
            let items = items.collect::<SqlResultOf<Vec<_>>>()?;
            clauses.push(format!("ORDER BY {}", items.join(", ")));
        }
        if let Some(frame) = &spec.frame {
            // SQLite computes a frame with an exclusion anew for each row.
            if frame.exclusion != WindowFrameExclusionIR::NoOthers {
                return Err(_unsupported("window frame with an `exclude`"));
            }
            let bound = |bound: &WindowFrameBoundIR| match (&bound.offset, frame.unit) {
                (None, _) => Ok(bound.kind.value().to_owned()),
                (Some(ExpressionIR::LiteralIR(offset)), unit)
                    if unit != WindowFrameUnitIR::Range
                        && let StaticValue::Int(n) = offset.value
                        && (0..=i128::from(i64::MAX)).contains(&n) =>
                {
                    let side = match bound.kind {
                        WindowFrameBoundKindIR::OffsetPreceding => "PRECEDING",
                        _ => "FOLLOWING",
                    };
                    Ok(format!("{n} {side}"))
                }
                _ => Err(_unsupported("window frame of `range` with an offset")),
            };
            clauses.push(format!(
                "{} BETWEEN {} AND {}",
                frame.unit.value(),
                bound(&frame.start)?,
                bound(&frame.end)?
            ));
        }
        Ok(format!(" OVER ({})", clauses.join(" ")))
    }
}

/// SQLite takes the rows that leave a frame back out of a `Float` total, which keeps their rounding
/// and an infinity.
fn refuse_moving_frame(spec: &WindowSpecIR) -> SqlResultOf<()> {
    let grows = spec.frame.as_ref().is_none_or(|frame| {
        frame.start.kind == WindowFrameBoundKindIR::UnboundedPreceding
            && matches!(
                frame.end.kind,
                WindowFrameBoundKindIR::CurrentRow | WindowFrameBoundKindIR::UnboundedFollowing
            )
    });
    if grows {
        return Ok(());
    }
    Err(sqlite_error(
        "SQLite single-file SQL has a window sum of a Float, and an avg, only over the frame from unbounded preceding to current row or unbounded following, without an exclude",
    ))
}

fn over_limit() -> SqlError {
    sqlite_error(
        "One expression exceeds the 64 MiB output limit, as each checked operation repeats its operands; write a shorter expression",
    )
}

fn finished(sql: String, nested: bool) -> String {
    if nested { format!("({sql})") } else { sql }
}

// Keep nested calls logarithmic in arity for SQLite's expression-depth limit.
fn concat(args: &[String]) -> String {
    if args.len() <= 4 {
        return args.join(" || ");
    }
    let (left, right) = args.split_at(args.len() / 2);
    format!("({}) || ({})", concat(left), concat(right))
}

fn decimal_sum_error() -> SqlError {
    sqlite_error(
        "SQLite single-file SQL cannot sum Decimal values without a storage contract. \
         Use a SQLite project and declare how the Decimal column is stored",
    )
}

/// py: `sql/sqlite_relations.py:368`
pub fn _value_type(type_ref: &TypeRefIR, subject: &str) -> SqlResultOf<()> {
    if type_ref.canonical_kind != TypeKindIR::Builtin
        || !_VALUE_TYPES.contains(&type_ref.canonical_name.as_str())
    {
        return Err(sqlite_error(format!(
            "SQLite single-file SQL cannot use {subject} of type {} here. Use Int, Text, Bool, Float, Date or Timestamp for general expressions{}",
            type_ref.declared_name,
            if type_ref.canonical_name == "Decimal" {
                ", and write a number such as 1.5 as Float(1.5)"
            } else {
                ""
            }
        )));
    }
    Ok(())
}

/// py: `sql/sqlite_relations.py:379`
pub fn _is_builtin(type_ref: &TypeRefIR, name: &str, nullability: NullabilityIR) -> bool {
    type_ref.canonical_kind == TypeKindIR::Builtin
        && type_ref.canonical_name == name
        && type_ref.nullability == nullability
}

/// py: `sql/sqlite_relations.py:387`
pub fn _unsupported(form: &str) -> SqlError {
    let way = if form.contains("Decimal") {
        "; convert to Float, such as Float(1.5)"
    } else if form.contains("avg of") && form.ends_with("Duration") {
        "; write sum(d) / count(d) if count(d) > 0 else None, which fails where the sum passes 999999999999.999999 seconds"
    } else {
        ""
    };
    sqlite_error(format!("SQLite single-file SQL has no {form} yet{way}"))
}
