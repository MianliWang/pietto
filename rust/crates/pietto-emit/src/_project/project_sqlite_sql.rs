//! Mirror of `pietto._project.project_sqlite_sql` (`src/pietto/_project/project_sqlite_sql.py`, 696 lines; Pietto 191f0eed).
//!
//! The SQLite adapter's own SQL AST and renderer (AD78.03, PL.47). Python's `type(x) is C`
//! checks of the validators hold by construction here (the fields are typed); the value checks
//! remain. A node's `subject`, the plan object it renders, is a [`Subject`]: an index into the
//! emitter's own table of those objects, so the AST and its tokens stay plain data.
#![allow(clippy::upper_case_acronyms)] // Python names kept (RS-6)

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use pietto_ast::ast_nodes::LiteralValue;

use crate::_project::project_sql_emission_contract::MAX_SQL_BYTES;

/// The plan object a node renders, as the emitter numbers them.
pub type Subject = usize;

/// py: `_project/project_sqlite_sql.py:19`
pub const OPERATORS: &[(&str, &str)] = &[
    ("==", "="),
    ("!=", "<>"),
    ("<", "<"),
    ("<=", "<="),
    (">", ">"),
    (">=", ">="),
];

/// py: `_project/project_sqlite_sql.py:20`
pub const LOGICAL: &[(&str, &str)] = &[("and", "AND"), ("or", "OR")];

/// py: `_project/project_sqlite_sql.py:21`
pub const ARITHMETIC: &[&str] = &["+", "-", "*", "/", "%"];

/// py: `_project/project_sqlite_sql.py:23`
pub const FUNCTIONS: &[(&str, &str)] = &[
    ("count", "COUNT"),
    ("count_distinct", "COUNT"),
    ("filtered_count", "COUNT"),
    ("filtered_sum", "SUM"),
    ("string_agg", "STRING_AGG"),
    ("group_any", "COUNT"),
    ("group_all", "COUNT"),
    ("min", "MIN"),
    ("max", "MAX"),
    ("avg", "AVG"),
    ("sum", "SUM"),
    ("float_sum", "SUM"),
    ("float_avg", "AVG"),
    ("median", "PERCENTILE_CONT"),
    ("quantile", "PERCENTILE_CONT"),
    ("first", "MAX"),
    ("last", "MAX"),
];

/// Only fixed SQLite builtins. The file route uses the same names in its
/// authorizer, so CASE, concatenation and null-safe comparison stay operators.
pub const SCALARS: &[(&str, &str)] = &[
    ("coalesce", "COALESCE"),
    ("nullif", "NULLIF"),
    ("len", "LENGTH"),
    ("lower", "LOWER"),
    ("upper", "UPPER"),
    ("trim", "TRIM"),
    ("replace", "REPLACE"),
    ("replace_null", "REPLACE"),
    ("substr", "SUBSTR"),
    ("contains", "INSTR"),
    ("starts_with", "INSTR"),
    ("like", "GLOB"),
    ("sign", "SIGN"),
];

pub(super) fn scalar_arity(function: &str, count: usize) -> bool {
    match function {
        "len" | "trim" | "lower" | "upper" | "sign" | "cast_text" | "cast_float" | "positive"
        | "negative_float" | "abs_float" | "year" | "month" | "day" | "hour" | "minute"
        | "date_of" => count == 1,
        // The `Float` operations. An `Int` one is a `SQLiteArithmetic`.
        "+" | "-" | "*" | "/" => count == 2,
        "nullif" | "same_value" | "contains" | "starts_with" | "ends_with" | "like"
        | "not like" => count == 2,
        "conditional" | "replace" | "replace_null" | "substr" | "lpad" => count == 3,
        "coalesce" => (2..=1000).contains(&count),
        "concat" => (2..=500).contains(&count),
        _ => false,
    }
}

/// py: `_project/project_sqlite_sql.py:31`
pub const MAX_INT: i64 = i64::MAX;

/// py: `_project/project_sqlite_sql.py:34`
pub const WINDOWS: &[(&str, &str)] = &[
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
    ("count", "COUNT"),
    ("min", "MIN"),
    ("max", "MAX"),
    ("sum", "SUM"),
    ("avg", "AVG"),
    ("float_sum", "SUM"),
    ("float_avg", "AVG"),
];

/// The JSON paths that a checked `Float` result evaluates when it fails. SQLite quotes such
/// a path in its error, by which the `sqlite_file` route tells the cause.
pub const FLOAT_OVERFLOW: &str = "Pietto Float overflow";
pub const FLOAT_UNDERFLOW: &str = "Pietto Float underflow";
pub const FLOAT_ZERO_DIVISOR: &str = "Pietto Float division by zero";
/// The function that refuses the path. It is no part of the language.
pub const FLOAT_FAILURE: &str = "json_extract";

/// How many levels of SQL one AST level writes: a checked `Float` operation nests its
/// operands in `CASE`, a sum and a NULL test.
pub(super) fn levels(function: Option<&str>) -> i64 {
    match function {
        Some("+" | "-" | "*" | "/") => 3,
        _ => 1,
    }
}

/// The same for an `and` or `or` whose right operand holds a check, and for a range whose upper
/// bound does: a `CASE` and its test. The top of a `WHERE` writes neither and counts them.
pub(super) const GUARDED: usize = 2;

/// py: `_project/project_sqlite_sql.py:43`
pub const RANKING: &[&str] = &[
    "row_number",
    "rank",
    "dense_rank",
    "percent_rank",
    "cume_dist",
];

pub(super) fn unframed(function: &str) -> bool {
    RANKING.contains(&function) || matches!(function, "lag" | "lead" | "ntile")
}

/// The structural argument is a count of at least 0 or 1. SQLite coerces some invalid
/// counts at runtime, so each binding checks a parameter's (`counts`).
pub(super) fn window_signature(function: &str, field: bool, count: Option<i64>) -> bool {
    match function {
        "ntile" => !field && count.is_some_and(|n| n > 0),
        "nth_value" => field && count.is_some_and(|n| n > 0),
        "lag" | "lead" => field && count.is_none_or(|n| n >= 0),
        "count" => count.is_none(),
        _ if RANKING.contains(&function) => !field && count.is_none(),
        _ => field && count.is_none(),
    }
}

/// py: `_project/project_sqlite_sql.py:44`
pub const UNITS: &[(&str, &str)] = &[("rows", "ROWS"), ("range", "RANGE"), ("groups", "GROUPS")];

/// py: `_project/project_sqlite_sql.py:45`
pub const BOUNDS: &[(&str, &str)] = &[
    ("unbounded_preceding", "UNBOUNDED PRECEDING"),
    ("offset_preceding", "PRECEDING"),
    ("current_row", "CURRENT ROW"),
    ("offset_following", "FOLLOWING"),
    ("unbounded_following", "UNBOUNDED FOLLOWING"),
];

/// A window's count, a frame's offset or a LIMIT: its value, or a header parameter (`P`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Count<P = Arc<SQLiteParameter>> {
    Static(i64),
    Parameter(P),
}

impl<P> Count<P> {
    /// The value; for a parameter 1, which each of its places admits.
    pub(super) fn sample(&self) -> i64 {
        match self {
            Self::Static(value) => *value,
            Self::Parameter(_) => 1,
        }
    }
    pub(super) fn parameter(&self) -> Option<&P> {
        match self {
            Self::Static(_) => None,
            Self::Parameter(parameter) => Some(parameter),
        }
    }
}

/// A frame bound: a key of [`BOUNDS`] and its offset.
pub type Bound<P = Arc<SQLiteParameter>> = (String, Option<Count<P>>);

/// py: `_project/project_sqlite_sql.py:55`: a frame's unit and the kinds of its bounds, which
/// have no offset.
pub const WHOLE: (&str, &str, &str) = ("range", "unbounded_preceding", "current_row");

fn lookup(table: &[(&str, &'static str)], key: &str) -> Option<&'static str> {
    table
        .iter()
        .find(|(name, _)| *name == key)
        .map(|(_, sql)| *sql)
}

fn has_value(table: &[(&str, &str)], value: &str) -> bool {
    table.iter().any(|(_, sql)| *sql == value)
}

/// py: `_project/project_sqlite_sql.py:58`
#[derive(Debug, Clone, PartialEq)]
pub struct SQLiteColumn {
    pub field: i64,
    pub subject: Subject,
    pub input: i64,
}

/// py: `_project/project_sqlite_sql.py:68`
#[derive(Debug, Clone)]
pub struct SQLiteLiteral {
    pub value: LiteralValue,
    pub subject: Subject,
}

impl PartialEq for SQLiteLiteral {
    /// The dataclass `==`; literal values compare as their written form (`Debug`), which two
    /// builds of one plan share.
    fn eq(&self, other: &Self) -> bool {
        self.subject == other.subject && format!("{:?}", self.value) == format!("{:?}", other.value)
    }
}

/// py: `_project/project_sqlite_sql.py:74`
#[derive(Debug, Clone, PartialEq)]
pub struct SQLiteParameter {
    pub number: i64,
    /// Its position in the header.
    pub parameter: i64,
    pub subject: Subject,
}

/// py: `_project/project_sqlite_sql.py:82`
#[derive(Debug, Clone, PartialEq)]
pub struct SQLiteComparison {
    pub operator: String,
    pub left: SQLiteExpression,
    pub right: SQLiteExpression,
    pub collate: bool,
    pub subject: Subject,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SQLiteScalar {
    pub function: String,
    /// In SQL order, including the condition first in CASE.
    pub arguments: Vec<SQLiteExpression>,
    /// The operand type for same_value, the result type for other expressions.
    pub text: bool,
    pub subject: Subject,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SQLiteBetween {
    pub value: SQLiteExpression,
    pub lower: SQLiteExpression,
    pub upper: SQLiteExpression,
    pub collate: bool,
    pub subject: Subject,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SQLiteMembership {
    pub value: SQLiteExpression,
    pub options: Vec<SQLiteExpression>,
    pub negated: bool,
    pub collate: bool,
    pub subject: Subject,
}

/// py: `_project/project_sqlite_sql.py:93`
#[derive(Debug, Clone, PartialEq)]
pub struct SQLiteLogical {
    pub operator: String,
    pub left: SQLiteExpression,
    pub right: SQLiteExpression,
    pub subject: Subject,
}

/// py: `_project/project_sqlite_sql.py:101`
#[derive(Debug, Clone, PartialEq)]
pub struct SQLiteNot {
    pub operand: SQLiteExpression,
    pub subject: Subject,
}

/// py: `_project/project_sqlite_sql.py:107`
#[derive(Debug, Clone, PartialEq)]
pub struct SQLiteIsNull {
    pub operand: SQLiteExpression,
    pub negated: bool,
    pub subject: Subject,
}

/// py: `_project/project_sqlite_sql.py:114`
#[derive(Debug, Clone, PartialEq)]
pub struct SQLiteArithmetic {
    pub operator: String,
    pub left: SQLiteExpression,
    pub right: SQLiteExpression,
    pub subject: Subject,
}

/// py: `_project/project_sqlite_sql.py:124`
#[derive(Debug, Clone, PartialEq)]
pub struct SQLiteNegative {
    pub operand: SQLiteExpression,
    pub subject: Subject,
}

/// py: `_project/project_sqlite_sql.py:132`
#[derive(Debug, Clone, PartialEq)]
pub struct SQLiteAbs {
    pub operand: SQLiteExpression,
    pub subject: Subject,
}

/// py: `_project/project_sqlite_sql.py:138`
#[derive(Debug, Clone, PartialEq)]
pub struct SQLiteAggregate {
    pub function: String,
    pub argument: Option<SQLiteExpression>,
    pub second_argument: Option<SQLiteExpression>,
    pub remaining_arguments: Vec<SQLiteExpression>,
    pub order_by: Vec<Arc<SQLiteKey>>,
    pub collate: bool,
    pub subject: Subject,
}

impl SQLiteAggregate {
    fn arguments(&self) -> impl Iterator<Item = &SQLiteExpression> {
        self.argument
            .iter()
            .chain(&self.second_argument)
            .chain(&self.remaining_arguments)
    }
}

/// py: `_project/project_sqlite_sql.py:151`
#[derive(Debug, Clone, PartialEq)]
pub struct SQLiteFrame {
    pub unit: String,
    pub start: Bound,
    pub end: Bound,
    pub subject: Subject,
}

/// py: `_project/project_sqlite_sql.py:162`
#[derive(Debug, Clone, PartialEq)]
pub struct SQLiteWindow {
    pub function: String,
    pub argument: Option<Arc<SQLiteColumn>>,
    pub count: Option<(Count, Subject)>,
    /// A literal or a parameter.
    pub default: Option<SQLiteExpression>,
    pub partition_by: Vec<Arc<SQLiteKey>>,
    pub order_by: Vec<Arc<SQLiteKey>>,
    pub frame: Option<Arc<SQLiteFrame>>,
    pub subject: Subject,
}

/// `EXISTS (SELECT 1 FROM <nested input> WHERE predicate)`: the input `input` is one of the
/// statement's nested inputs, which only this predicate reads.
#[derive(Debug, Clone, PartialEq)]
pub struct SQLiteExists {
    pub input: i64,
    pub predicate: SQLiteExpression,
    pub subject: Subject,
}

/// A table that one EXISTS reads, numbered after the FROM and JOIN inputs.
#[derive(Debug, Clone, PartialEq)]
pub struct SQLiteNested {
    pub table: String,
    pub columns: Vec<String>,
    pub source: Subject,
}

/// py: `_project/project_sqlite_sql.py:176`
#[derive(Debug, Clone, PartialEq)]
pub enum SQLiteExpression {
    SQLiteColumn(Arc<SQLiteColumn>),
    SQLiteLiteral(Arc<SQLiteLiteral>),
    SQLiteParameter(Arc<SQLiteParameter>),
    SQLiteComparison(Arc<SQLiteComparison>),
    SQLiteBetween(Arc<SQLiteBetween>),
    SQLiteMembership(Arc<SQLiteMembership>),
    SQLiteScalar(Arc<SQLiteScalar>),
    SQLiteLogical(Arc<SQLiteLogical>),
    SQLiteNot(Arc<SQLiteNot>),
    SQLiteIsNull(Arc<SQLiteIsNull>),
    SQLiteArithmetic(Arc<SQLiteArithmetic>),
    SQLiteNegative(Arc<SQLiteNegative>),
    SQLiteAbs(Arc<SQLiteAbs>),
    SQLiteAggregate(Arc<SQLiteAggregate>),
    SQLiteWindow(Arc<SQLiteWindow>),
    SQLiteExists(Arc<SQLiteExists>),
}

use SQLiteExpression as E;

impl SQLiteExpression {
    /// The node's `subject`.
    #[must_use]
    pub fn subject(&self) -> Subject {
        match self {
            E::SQLiteColumn(n) => n.subject,
            E::SQLiteLiteral(n) => n.subject,
            E::SQLiteParameter(n) => n.subject,
            E::SQLiteComparison(n) => n.subject,
            E::SQLiteBetween(n) => n.subject,
            E::SQLiteMembership(n) => n.subject,
            E::SQLiteScalar(n) => n.subject,
            E::SQLiteLogical(n) => n.subject,
            E::SQLiteNot(n) => n.subject,
            E::SQLiteIsNull(n) => n.subject,
            E::SQLiteArithmetic(n) => n.subject,
            E::SQLiteNegative(n) => n.subject,
            E::SQLiteAbs(n) => n.subject,
            E::SQLiteAggregate(n) => n.subject,
            E::SQLiteWindow(n) => n.subject,
            E::SQLiteExists(n) => n.subject,
        }
    }

    /// py: `_ATOMS` (`_project/project_sqlite_sql.py:190`): written without parentheses.
    #[must_use]
    pub fn atom(&self) -> bool {
        matches!(
            self,
            E::SQLiteColumn(_)
                | E::SQLiteLiteral(_)
                | E::SQLiteParameter(_)
                | E::SQLiteAbs(_)
                | E::SQLiteAggregate(_)
                | E::SQLiteWindow(_)
                | E::SQLiteExists(_)
        )
    }
}

/// py: `_project/project_sqlite_sql.py:201`
#[derive(Debug, Clone, PartialEq)]
pub struct SQLiteResult {
    pub collate: bool,
    pub value: SQLiteExpression,
    pub label: String,
    pub subject: Subject,
    pub export: Subject,
}

/// py: `_project/project_sqlite_sql.py:211`; the value is a column or an aggregate as the
/// emitter builds it, any expression as a validator meets it.
#[derive(Debug, Clone, PartialEq)]
pub struct SQLiteKey {
    pub value: SQLiteExpression,
    pub collate: bool,
    pub descending: Option<bool>,
    pub subject: Subject,
}

/// py: `_project/project_sqlite_sql.py:221`
#[derive(Debug, Clone, PartialEq)]
pub struct SQLiteLimit {
    pub value: Count,
    pub subject: Subject,
}

/// py: `_project/project_sqlite_sql.py:227`
#[derive(Debug, Clone, PartialEq)]
pub struct SQLiteJoin {
    pub kind: String,
    pub table: String,
    pub columns: Vec<String>,
    pub on: Option<SQLiteExpression>,
    pub subject: Subject,
    pub source: Subject,
}

/// py: `_project/project_sqlite_sql.py:243`
#[derive(Debug, Clone, PartialEq)]
pub struct SQLiteQualify {
    pub position: usize,
    pub reference: Subject,
    pub operator: String,
    pub bound: SQLiteExpression,
    pub subject: Subject,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SQLiteSelect {
    pub qualify: Option<SQLiteQualify>,
    /// Literal rows by input position. Only physical inputs have a table name.
    pub values: BTreeMap<usize, Vec<Vec<SQLiteLiteral>>>,
    pub distinct: Option<Subject>,
    pub table: String,
    pub columns: Vec<String>,
    pub results: Vec<Arc<SQLiteResult>>,
    pub r#where: Option<SQLiteExpression>,
    pub group_by: Vec<Arc<SQLiteKey>>,
    pub having: Option<SQLiteExpression>,
    pub order_by: Vec<Arc<SQLiteKey>>,
    pub limit: Option<Arc<SQLiteLimit>>,
    pub subject: Subject,
    pub source: Subject,
    pub joins: Vec<Arc<SQLiteJoin>>,
    pub nested: Vec<Arc<SQLiteNested>>,
}

impl SQLiteSelect {
    /// py: `_project/project_sqlite_sql.py:259`
    #[must_use]
    pub fn inputs(&self) -> Vec<&[String]> {
        std::iter::once(&self.columns[..])
            .chain(self.joins.iter().map(|join| &join.columns[..]))
            .chain(self.nested.iter().map(|nested| &nested.columns[..]))
            .collect()
    }

    /// The physical tables the statement reads, in alias order.
    #[must_use]
    pub fn tables(&self) -> Vec<&str> {
        std::iter::once(self.table.as_str())
            .chain(self.joins.iter().map(|join| join.table.as_str()))
            .chain(self.nested.iter().map(|nested| nested.table.as_str()))
            .collect()
    }

    /// The expression roots in rendering order: results, ONs, WHERE, HAVING, keys, a LIMIT that
    /// a parameter gives.
    fn roots(&self) -> Vec<SQLiteExpression> {
        let keys = self
            .group_by
            .iter()
            .chain(&self.order_by)
            .map(|key| key.value.clone());
        self.results
            .iter()
            .map(|result| result.value.clone())
            .chain(self.joins.iter().filter_map(|join| join.on.clone()))
            .chain(self.r#where.clone())
            .chain(self.having.clone())
            .chain(self.qualify.iter().map(|q| q.bound.clone()))
            .chain(keys)
            .chain(
                (self.limit.iter())
                    .filter_map(|limit| limit.value.parameter().cloned())
                    .map(E::SQLiteParameter),
            )
            .collect()
    }
}

/// py: `_project/project_sqlite_sql.py:264`
#[must_use]
pub fn _children(node: &SQLiteExpression) -> Vec<SQLiteExpression> {
    match node {
        E::SQLiteComparison(n) => vec![n.left.clone(), n.right.clone()],
        E::SQLiteBetween(n) => vec![n.value.clone(), n.lower.clone(), n.upper.clone()],
        E::SQLiteScalar(n) => n.arguments.clone(),
        E::SQLiteMembership(n) => std::iter::once(n.value.clone())
            .chain(n.options.iter().cloned())
            .collect(),
        E::SQLiteLogical(n) => vec![n.left.clone(), n.right.clone()],
        E::SQLiteArithmetic(n) => vec![n.left.clone(), n.right.clone()],
        E::SQLiteNot(n) => vec![n.operand.clone()],
        E::SQLiteIsNull(n) => vec![n.operand.clone()],
        E::SQLiteNegative(n) => vec![n.operand.clone()],
        E::SQLiteAbs(n) => vec![n.operand.clone()],
        E::SQLiteAggregate(n) => n
            .arguments()
            .cloned()
            .chain(n.order_by.iter().map(|k| k.value.clone()))
            .collect(),
        E::SQLiteWindow(n) => {
            let parameter = |count: &Count| count.parameter().cloned().map(E::SQLiteParameter);
            let bounds = n.frame.iter().flat_map(|frame| [&frame.start, &frame.end]);
            n.argument
                .iter()
                .map(|column| E::SQLiteColumn(column.clone()))
                .chain(n.count.iter().filter_map(|(count, _)| parameter(count)))
                .chain((n.default.clone()).filter(|d| matches!(d, E::SQLiteParameter(_))))
                .chain(
                    n.partition_by
                        .iter()
                        .chain(&n.order_by)
                        .map(|key| key.value.clone()),
                )
                .chain(bounds.filter_map(|(_, offset)| offset.as_ref().and_then(parameter)))
                .collect()
        }
        E::SQLiteExists(n) => vec![n.predicate.clone()],
        _ => vec![],
    }
}

/// The argument that the SQL of `node` writes a second time, after all of its arguments.
#[must_use]
pub(super) fn repeated(node: &SQLiteExpression) -> Option<&SQLiteExpression> {
    match node {
        E::SQLiteScalar(n) if n.function == "lpad" => n.arguments.first(),
        E::SQLiteScalar(n) if n.function == "replace_null" => n.arguments.last(),
        _ => None,
    }
}

/// py: `_project/project_sqlite_sql.py:277`
#[must_use]
pub fn size(ast: &SQLiteSelect) -> (i64, i64) {
    let count = |n: usize| i64::try_from(n).expect("a node count");
    let mut nodes = 2 + count(ast.joins.len() + ast.results.len() + ast.group_by.len());
    nodes += count(ast.values.values().flatten().map(|row| row.len() + 1).sum());
    nodes += count(ast.nested.len());
    nodes += count(ast.order_by.len())
        + i64::from(ast.limit.is_some())
        + i64::from(ast.distinct.is_some());
    let mut depth = 0;
    if ast.qualify.is_some() {
        // The comparison and its result reference, plus the outer projection.
        nodes += 2 + count(ast.results.len()) + 1;
        depth = 2;
    }
    let (expressions, deepest) = expression_size(ast.roots());
    (nodes + expressions, depth.max(deepest))
}

/// The nodes of the expressions and the levels of the deepest.
fn expression_size(roots: impl IntoIterator<Item = SQLiteExpression>) -> (i64, i64) {
    let (mut nodes, mut depth) = (0, 0);
    let mut pending: Vec<(SQLiteExpression, i64)> =
        roots.into_iter().map(|root| (root, 1)).collect();
    while let Some((node, level)) = pending.pop() {
        nodes += 1;
        depth = depth.max(level);
        let below = level
            + match &node {
                E::SQLiteScalar(n) => levels(Some(&n.function)),
                E::SQLiteLogical(n) if checked(&n.right) => GUARDED as i64,
                E::SQLiteBetween(n) if checked(&n.upper) => GUARDED as i64,
                _ => 1,
            };
        pending.extend(_children(&node).into_iter().map(|child| (child, below)));
    }
    (nodes, depth)
}

/// The levels of the WHERE condition that SQLite makes: with an AND each, it adds every `on` and
/// each part of the HAVING that reads no aggregate to the written condition.
#[must_use]
pub fn merged_depth(ast: &SQLiteSelect) -> i64 {
    fn aggregates(node: &SQLiteExpression) -> bool {
        matches!(node, E::SQLiteAggregate(_)) || _children(node).iter().any(aggregates)
    }
    let mut moved = Vec::new();
    let mut parts: Vec<SQLiteExpression> = ast.having.iter().cloned().collect();
    while let Some(part) = parts.pop() {
        match &part {
            E::SQLiteLogical(n) if n.operator == "AND" => {
                parts.extend([n.left.clone(), n.right.clone()]);
            }
            _ if aggregates(&part) => {}
            _ => moved.push(part),
        }
    }
    let added = i64::try_from(ast.joins.len() + moved.len()).expect("a node count");
    let on = ast.joins.iter().filter_map(|join| join.on.clone());
    added + expression_size(ast.r#where.iter().cloned().chain(on).chain(moved)).1
}

/// py: `_project/project_sqlite_sql.py:302`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Token {
    pub start: i64,
    pub end: i64,
    pub kind: &'static str,
    pub role: &'static str,
    pub subject: Subject,
}

/// py: `_project/project_sqlite_sql.py:312`
#[must_use]
pub fn quoted(name: &str) -> String {
    format!("`{}`", name.replace('`', "``"))
}

/// py: `_project/project_sqlite_sql.py:316`
#[must_use]
pub fn literal_text(value: &LiteralValue, negated: bool) -> Option<String> {
    match value {
        // SQLite reads TRUE and FALSE as a column or result alias so named.
        LiteralValue::Bool(flag) => Some(if *flag { "1" } else { "0" }.to_owned()),
        LiteralValue::Int(int) => {
            // Only right after a `-` does SQLite read 9223372036854775808 as the
            // INTEGER minimum; anywhere else it reads a REAL.
            let text = int.decimal_unlimited();
            let magnitude: u128 = text.parse().ok()?; // a sign or 40 digits: out of range
            (magnitude <= MAX_INT as u128 + u128::from(negated)).then_some(text)
        }
        LiteralValue::Float(float) => {
            (float.is_finite() && float.is_sign_positive()).then(|| pyvalue::float::repr(*float))
        }
        LiteralValue::Decimal(number) => {
            literal_text(&LiteralValue::Float(number.to_f64()), negated)
        }
        // A Rust `String` always encodes to UTF-8.
        LiteralValue::Str(text) if !text.contains('\0') => {
            Some(format!("'{}'", text.replace('\'', "''")))
        }
        // A civil value has the fixed-width spelling of the stored values.
        LiteralValue::Date(d) => Some(format!("'{:04}-{:02}-{:02}'", d.year, d.month, d.day)),
        LiteralValue::DateTime(t) => Some(format!(
            "'{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:06}'",
            t.date.year, t.date.month, t.date.day, t.hour, t.minute, t.second, t.microsecond
        )),
        _ => None,
    }
}

fn is_null(node: &SQLiteExpression) -> bool {
    matches!(node, E::SQLiteLiteral(n) if matches!(n.value, LiteralValue::None))
}

fn cell(value: &LiteralValue) -> Option<String> {
    match value {
        LiteralValue::Int(n) => Some(n.decimal_unlimited().parse::<i64>().ok()?.to_string()),
        LiteralValue::Float(f) if f.is_finite() => Some(pyvalue::float::repr(*f)),
        LiteralValue::None => Some("NULL".into()),
        _ => literal_text(value, false),
    }
}

/// GLOB is case-sensitive. Escape its own metacharacters after consuming
/// Pietto's ! escape. SQLite folds the last two BMP code points to U+FFFD
/// while matching, so none of those three can appear as a literal here.
pub(super) fn glob_pattern(value: &LiteralValue) -> Option<String> {
    let LiteralValue::Str(text) = value else {
        return None;
    };
    let mut pattern = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        let literal = match c {
            '!' => chars.next()?,
            '%' => {
                pattern.push('*');
                continue;
            }
            '_' => {
                pattern.push('?');
                continue;
            }
            c => c,
        };
        match literal {
            '\0' | '\u{fffd}'..='\u{ffff}' => return None,
            '[' | '*' | '?' => {
                pattern.push('[');
                pattern.push(literal);
                pattern.push(']');
            }
            _ => pattern.push(literal),
        }
    }
    // SQLITE_LIMIT_LIKE_PATTERN_LENGTH counts UTF-8 bytes before SQL quoting.
    (pattern.len() <= 50_000).then_some(pattern)
}

pub(super) fn padding(width: &LiteralValue, fill: &LiteralValue) -> Option<String> {
    let (LiteralValue::Int(width), LiteralValue::Str(fill)) = (width, fill) else {
        return None;
    };
    let width = width.decimal_unlimited().parse::<usize>().ok()?;
    // At most four UTF-8 bytes per character. The 32,768-node budget
    // permits 8,192 four-node calls, or 8 MiB of padding at this bound.
    (width <= 256 && fill.chars().count() == 1 && !fill.contains('\0')).then(|| fill.repeat(width))
}

struct Renderer<'a> {
    inputs: Vec<&'a [String]>,
    /// The nested inputs, whose aliases follow the FROM and JOIN inputs.
    nested: &'a [Arc<SQLiteNested>],
    chunks: Vec<u8>,
    tokens: Vec<Token>,
    /// Write `Float` operations without their checks, in the repeats of a checked value.
    plain: bool,
}

/// Whether `node` holds a `Float` operation. One in an aggregate's argument runs with the
/// rows, before the value that holds the aggregate.
fn checked(node: &SQLiteExpression) -> bool {
    match node {
        E::SQLiteScalar(n) if levels(Some(&n.function)) > 1 => true,
        E::SQLiteAggregate(_) => false,
        _ => _children(node).iter().any(checked),
    }
}

impl Renderer<'_> {
    fn emit(&mut self, text: &str, kind: &'static str, role: &'static str, subject: Subject) {
        let start = self.chunks.len();
        // A checked `Float` value repeats its operands. The emitter refuses longer SQL.
        if start as i64 > MAX_SQL_BYTES {
            return;
        }
        self.chunks.extend_from_slice(text.as_bytes());
        let offset = |n: usize| i64::try_from(n).expect("an offset");
        self.tokens.push(Token {
            start: offset(start),
            end: offset(self.chunks.len()),
            kind,
            role,
            subject,
        });
    }

    fn column(&mut self, node: &SQLiteColumn) {
        self.emit(
            &(quoted(&format!("s{}", node.input)) + "."),
            "identifier",
            "alias",
            node.subject,
        );
        let columns = self.inputs[index(node.input, self.inputs.len())];
        let name = &columns[index(node.field, columns.len())];
        self.emit(&quoted(name), "identifier", "column", node.subject);
    }

    fn compared(&mut self, value: &SQLiteExpression, collate: bool, subject: Subject) {
        self.value(value, true);
        if collate {
            self.emit(" COLLATE BINARY", "syntax", "collate", subject);
        }
    }

    fn option(&mut self, value: &SQLiteExpression) {
        if is_null(value) {
            self.emit("NULL", "literal", "literal", value.subject());
        } else {
            self.value(value, true);
        }
    }

    // A flat || chain costs SQLite one level of expression depth per term.
    // Balance long calls while retaining the SQL of short ones.
    fn concat(&mut self, args: &[SQLiteExpression], subject: Subject) {
        if args.len() > 4 {
            let (left, right) = args.split_at(args.len() / 2);
            self.emit("(", "syntax", "open", subject);
            self.concat(left, subject);
            self.emit(")", "syntax", "close", subject);
            self.emit(" || ", "syntax", "operator", subject);
            self.emit("(", "syntax", "open", subject);
            self.concat(right, subject);
            self.emit(")", "syntax", "close", subject);
        } else {
            for (i, argument) in args.iter().enumerate() {
                if i > 0 {
                    self.emit(" || ", "syntax", "operator", subject);
                }
                self.option(argument);
            }
        }
    }

    /// ` BETWEEN` the finite bounds, which an infinity and NULL fail.
    fn finite(&mut self, subject: Subject) {
        let text = " BETWEEN -1.7976931348623157e308 AND 1.7976931348623157e308";
        self.emit(text, "syntax", "guard", subject);
    }

    /// The branch of a value that is not finite: a path that fails, or NULL for a NULL value.
    fn otherwise(&mut self, subject: Subject) {
        let text = format!(" ELSE {FLOAT_FAILURE}('{{}}', CASE WHEN ");
        self.emit(&text, "syntax", "guard", subject);
    }

    fn failure(&mut self, text: &str, subject: Subject) {
        self.emit(&format!(" THEN '{text}'"), "syntax", "guard", subject);
    }

    /// A `Float` operation with the checks of PostgreSQL's float8 operators. SQLite returns an
    /// infinity past the finite range, a zero for a product or quotient that underflows and
    /// NULL for a zero divisor.
    fn float(&mut self, operator: &str, args: &[SQLiteExpression], subject: Subject) {
        let (left, right) = (&args[0], &args[1]);
        if self.plain {
            return self.binary(left, operator, right, subject);
        }
        self.emit("CASE WHEN ", "syntax", "guard", subject);
        if args.iter().any(checked) {
            // Runs the checks inside each operand once, left to right. The rest repeats plain
            // values. `l + r IS NULL` would not do: beside a NULL, SQLite skips an operand
            // that holds a subquery. The sum of two tests is never NULL.
            self.emit("(", "syntax", "open", subject);
            self.value(left, true);
            self.emit(" IS NULL) + (", "syntax", "guard", subject);
            self.value(right, true);
            self.emit(" IS NULL) THEN NULL WHEN ", "syntax", "guard", subject);
        }
        self.plain = true;
        let value = |r: &mut Self| {
            r.emit("(", "syntax", "open", subject);
            r.binary(left, operator, right, subject);
            r.emit(")", "syntax", "close", subject);
        };
        value(self);
        self.finite(subject);
        if matches!(operator, "*" | "/") {
            self.emit(" AND (", "syntax", "guard", subject);
            value(self);
            self.emit(" <> 0 OR ", "syntax", "guard", subject);
            self.value(left, true);
            if operator == "*" {
                self.emit(" = 0 OR ", "syntax", "guard", subject);
                self.value(right, true);
            }
            self.emit(" = 0)", "syntax", "guard", subject);
        }
        self.emit(" THEN ", "syntax", "guard", subject);
        self.binary(left, operator, right, subject);
        self.otherwise(subject);
        if operator == "/" {
            self.value(right, true);
            self.emit(" = 0 AND ", "syntax", "guard", subject);
            self.value(left, true);
            self.emit(" IS NOT NULL", "syntax", "guard", subject);
            self.failure(FLOAT_ZERO_DIVISOR, subject);
            self.emit(" WHEN ", "syntax", "guard", subject);
        }
        if matches!(operator, "*" | "/") {
            value(self);
            self.emit(" = 0", "syntax", "guard", subject);
            self.failure(FLOAT_UNDERFLOW, subject);
            self.emit(" WHEN ", "syntax", "guard", subject);
        }
        value(self);
        self.emit(" IS NOT NULL", "syntax", "guard", subject);
        self.failure(FLOAT_OVERFLOW, subject);
        self.emit(" END) END", "syntax", "guard", subject);
        self.plain = false;
    }

    /// An `and` or `or`. SQLite runs both operands where it needs the value, and 3.53.1 runs the
    /// right one first where only the left holds a subquery. So a `CASE` keeps a check in the
    /// right operand from a row for which the left one decides the result.
    fn logical(&mut self, n: &SQLiteLogical) {
        if self.plain || !checked(&n.right) {
            return self.binary(&n.left, &n.operator, &n.right, n.subject);
        }
        self.emit("CASE WHEN ", "syntax", "guard", n.subject);
        self.value(&n.left, true);
        let decided = match n.operator.as_str() {
            "AND" => " = 0 THEN 0 ELSE ",
            _ => " <> 0 THEN 1 ELSE ",
        };
        self.emit(decided, "syntax", "guard", n.subject);
        self.plain = true;
        self.value(&n.left, true);
        self.plain = false;
        self.emit(
            &format!(" {} ", n.operator),
            "syntax",
            "operator",
            n.subject,
        );
        self.value(&n.right, true);
        self.emit(" END", "syntax", "guard", n.subject);
    }

    /// A range. SQLite runs both bounds where it needs the value, so a `CASE` keeps a check in
    /// the upper bound of a `guarded` one from a row for which the lower bound decides. Its test
    /// is a range to NULL, which is 0 below the lower bound and NULL elsewhere: beside a NULL,
    /// 3.53.1 skips an operand of `<` that holds a subquery.
    fn between(&mut self, n: &SQLiteBetween, guarded: bool) {
        let plain = self.plain;
        let guarded = guarded && !plain && checked(&n.upper);
        if guarded {
            self.emit("CASE ", "syntax", "guard", n.subject);
            self.compared(&n.value, n.collate, n.subject);
            self.emit(" BETWEEN ", "syntax", "guard", n.subject);
            self.option(&n.lower);
            let decided = " AND NULL WHEN 0 THEN 0 ELSE ";
            self.emit(decided, "syntax", "guard", n.subject);
            self.plain = true;
        }
        self.compared(&n.value, n.collate, n.subject);
        self.emit(" BETWEEN ", "syntax", "operator", n.subject);
        self.option(&n.lower);
        self.plain = plain;
        self.emit(" AND ", "syntax", "operator", n.subject);
        self.option(&n.upper);
        if guarded {
            self.emit(" END", "syntax", "guard", n.subject);
        }
    }

    /// The condition of a `WHERE`. Its top `AND`s and ranges stay plain: SQLite reads each part
    /// and each bound by itself, through an index where one fits, in an order of its own.
    fn condition(&mut self, node: &SQLiteExpression, nested: bool) {
        match node {
            E::SQLiteLogical(n) if n.operator == "AND" => {
                if nested {
                    self.emit("(", "syntax", "open", n.subject);
                }
                self.condition(&n.left, true);
                self.emit(" AND ", "syntax", "operator", n.subject);
                self.condition(&n.right, true);
                if nested {
                    self.emit(")", "syntax", "close", n.subject);
                }
            }
            E::SQLiteBetween(n) if nested => {
                self.emit("(", "syntax", "open", n.subject);
                self.between(n, false);
                self.emit(")", "syntax", "close", n.subject);
            }
            E::SQLiteBetween(n) => self.between(n, false),
            _ => self.value(node, nested),
        }
    }

    /// A `Float` `sum` or `avg`, over a group or a window. Its input is finite, so an
    /// infinity, or NULL where there was a value to add, is an overflow.
    fn accumulated(&mut self, sql: &str, subject: Subject, call: impl Fn(&mut Self, &str)) {
        self.emit("CASE WHEN ", "syntax", "guard", subject);
        call(self, sql);
        self.finite(subject);
        self.emit(" THEN ", "syntax", "guard", subject);
        call(self, sql);
        self.otherwise(subject);
        self.plain = true;
        call(self, "COUNT");
        self.plain = false;
        self.emit(" > 0", "syntax", "guard", subject);
        self.failure(FLOAT_OVERFLOW, subject);
        self.emit(" END) END", "syntax", "guard", subject);
    }

    fn scalar(&mut self, scalar: &SQLiteScalar) {
        let subject = scalar.subject;
        let args = &scalar.arguments;
        let name = scalar.function.as_str();
        match name {
            "+" | "-" | "*" | "/" => self.float(name, args, subject),
            // Read civil fields by position. SQLite calendar conversions can
            // round 23:59:59.999999 into the next day.
            "date_of" | "year" | "month" | "day" | "hour" | "minute" => {
                let (prefix, suffix) = match name {
                    "date_of" => ("SUBSTR(", ", 1, 10)"),
                    "year" => ("CAST(SUBSTR(", ", 1, 4) AS INTEGER)"),
                    "month" => ("CAST(SUBSTR(", ", 6, 2) AS INTEGER)"),
                    "day" => ("CAST(SUBSTR(", ", 9, 2) AS INTEGER)"),
                    "hour" => ("CAST(SUBSTR(", ", 12, 2) AS INTEGER)"),
                    _ => ("CAST(SUBSTR(", ", 15, 2) AS INTEGER)"),
                };
                self.emit(prefix, "syntax", "function", subject);
                self.value(&args[0], true);
                self.emit(suffix, "syntax", "function", subject);
            }
            "cast_text" | "cast_float" => {
                self.emit("CAST(", "syntax", "cast", subject);
                self.value(&args[0], true);
                self.emit(
                    if scalar.text {
                        " AS TEXT)"
                    } else {
                        " AS REAL)"
                    },
                    "syntax",
                    "cast",
                    subject,
                );
            }
            "positive" | "negative_float" | "abs_float" => {
                // Unary minus in SQLite loses the minus on +0.0. ABS(-0.0)
                // keeps it. Multiplication and addition restore IEEE signs.
                let lead = match name {
                    "positive" => "+",
                    "negative_float" => "-1.0 * ",
                    _ => "ABS(",
                };
                self.emit(lead, "syntax", "operator", subject);
                self.value(&args[0], true);
                if name == "abs_float" {
                    self.emit(") + 0.0", "syntax", "operator", subject);
                }
            }
            "conditional" => {
                self.emit("CASE WHEN ", "syntax", "operator", subject);
                self.option(&args[0]);
                self.emit(" THEN ", "syntax", "operator", subject);
                self.option(&args[1]);
                self.emit(" ELSE ", "syntax", "operator", subject);
                self.option(&args[2]);
                self.emit(" END", "syntax", "operator", subject);
            }
            "same_value" => {
                self.compared(&args[0], scalar.text, subject);
                self.emit(" IS NOT DISTINCT FROM ", "syntax", "operator", subject);
                self.value(&args[1], true);
            }
            "concat" => self.concat(args, subject),
            "ends_with" => {
                // Project text is NUL-free UTF-8. Terminate both operands and
                // search bytes so only a suffix can match, including "".
                self.emit("INSTR(CAST(", "syntax", "function", subject);
                self.option(&args[0]);
                self.emit(" || X'00' AS BLOB), CAST(", "syntax", "separator", subject);
                self.option(&args[1]);
                self.emit(" || X'00' AS BLOB)) > 0", "syntax", "operator", subject);
            }
            "like" | "not like" => {
                let E::SQLiteLiteral(pattern) = &args[1] else {
                    unreachable!()
                };
                let glob = glob_pattern(&pattern.value).expect("verified pattern");
                self.compared(&args[0], true, subject);
                self.emit(
                    if name == "like" {
                        " GLOB "
                    } else {
                        " NOT GLOB "
                    },
                    "syntax",
                    "operator",
                    subject,
                );
                self.emit(
                    &format!("'{}'", glob.replace('\'', "''")),
                    "literal",
                    "literal",
                    pattern.subject,
                );
            }
            "lpad" => {
                let (E::SQLiteLiteral(width), E::SQLiteLiteral(fill)) = (&args[1], &args[2]) else {
                    unreachable!()
                };
                let pad = padding(&width.value, &fill.value).expect("verified padding");
                // At position 1 a negative length yields an empty prefix.
                self.emit("SUBSTR(", "syntax", "function", subject);
                self.emit(
                    &format!("'{}'", pad.replace('\'', "''")),
                    "literal",
                    "literal",
                    fill.subject,
                );
                self.emit(", 1, ", "syntax", "separator", subject);
                self.value(&args[1], false);
                self.emit(" - LENGTH(", "syntax", "operator", subject);
                self.value(&args[0], false);
                self.emit(")) || ", "syntax", "operator", subject);
                self.value(&args[0], false);
            }
            _ => {
                let function = lookup(SCALARS, name).expect("a verified SQLite builtin");
                self.emit(function, "syntax", "function", subject);
                self.emit("(", "syntax", "open", subject);
                for (i, argument) in args.iter().enumerate() {
                    if i > 0 {
                        self.emit(", ", "syntax", "separator", subject);
                    }
                    self.option(argument);
                    if i == 0 && name == "nullif" && scalar.text {
                        self.emit(" COLLATE BINARY", "syntax", "collate", subject);
                    }
                }
                self.emit(")", "syntax", "close", subject);
                match name {
                    "contains" => self.emit(" > 0", "syntax", "operator", subject),
                    "starts_with" => self.emit(" = 1", "syntax", "operator", subject),
                    // For an empty search text SQLite returns the text and reads no
                    // replacement. The empty part of the replacement is NULL with it.
                    "replace_null" => {
                        self.emit(" || SUBSTR(", "syntax", "operator", subject);
                        self.option(&args[2]);
                        self.emit(", 1, 0)", "syntax", "operator", subject);
                    }
                    _ => {}
                }
            }
        }
    }

    fn value(&mut self, node: &SQLiteExpression, nested: bool) {
        if nested && !node.atom() {
            self.emit("(", "syntax", "open", node.subject());
            self.value(node, false);
            self.emit(")", "syntax", "close", node.subject());
            return;
        }
        match node {
            E::SQLiteColumn(n) => self.column(n),
            E::SQLiteScalar(n) => self.scalar(n),
            E::SQLiteLiteral(n) => {
                let text = literal_text(&n.value, false).expect("AssertionError");
                self.emit(&text, "literal", "literal", n.subject);
            }
            E::SQLiteParameter(n) => {
                self.emit(
                    &format!("?{}", n.number),
                    "parameter",
                    "parameter",
                    n.subject,
                );
            }
            E::SQLiteComparison(n) => {
                self.compared(&n.left, n.collate, n.subject);
                self.emit(
                    &format!(" {} ", n.operator),
                    "syntax",
                    "operator",
                    n.subject,
                );
                self.value(&n.right, true);
            }
            E::SQLiteBetween(n) => self.between(n, true),
            E::SQLiteMembership(n) => {
                self.compared(&n.value, n.collate, n.subject);
                self.emit(
                    if n.negated { " NOT IN " } else { " IN " },
                    "syntax",
                    "operator",
                    n.subject,
                );
                self.emit("(", "syntax", "open", n.subject);
                for (index, option) in n.options.iter().enumerate() {
                    if index != 0 {
                        self.emit(", ", "syntax", "separator", n.subject);
                    }
                    self.option(option);
                }
                self.emit(")", "syntax", "close", n.subject);
            }
            E::SQLiteLogical(n) => self.logical(n),
            E::SQLiteArithmetic(n) => self.binary(&n.left, &n.operator, &n.right, n.subject),
            E::SQLiteNot(n) => {
                self.emit("NOT ", "syntax", "operator", n.subject);
                self.value(&n.operand, true);
            }
            E::SQLiteIsNull(n) => {
                self.value(&n.operand, true);
                let text = if n.negated {
                    " IS NOT NULL"
                } else {
                    " IS NULL"
                };
                self.emit(text, "syntax", "operator", n.subject);
            }
            E::SQLiteNegative(n) => {
                self.emit("-", "syntax", "operator", n.subject);
                if let E::SQLiteLiteral(operand) = &n.operand {
                    // One signed literal; any other operand that is no column or
                    // call is in parentheses, so no `--` starts a comment.
                    let text = literal_text(&operand.value, true).expect("AssertionError");
                    self.emit(&text, "literal", "literal", operand.subject);
                } else {
                    self.value(&n.operand, true);
                }
            }
            E::SQLiteAbs(n) => {
                self.emit("ABS(", "syntax", "function", n.subject);
                self.value(&n.operand, false);
                self.emit(")", "syntax", "close", n.subject);
            }
            E::SQLiteAggregate(n) => self.aggregate(n),
            E::SQLiteWindow(n) => self.window(n),
            E::SQLiteExists(n) => {
                let outer = (self.inputs.len() - self.nested.len()) as i64;
                // `ast_rules_hold` admits an EXISTS only over one of the nested inputs.
                let nested = &self.nested[index(n.input - outer, self.nested.len())];
                self.emit("EXISTS (SELECT 1 FROM ", "syntax", "exists", n.subject);
                self.physical(
                    &nested.table,
                    index(n.input, self.inputs.len()),
                    nested.source,
                );
                self.emit(" WHERE ", "syntax", "clause", n.subject);
                self.condition(&n.predicate, false);
                self.emit(")", "syntax", "close", n.subject);
            }
        }
    }

    fn binary(
        &mut self,
        left: &SQLiteExpression,
        operator: &str,
        right: &SQLiteExpression,
        subject: Subject,
    ) {
        self.value(left, true);
        self.emit(&format!(" {operator} "), "syntax", "operator", subject);
        self.value(right, true);
    }

    fn aggregate(&mut self, n: &SQLiteAggregate) {
        let function = n.function.as_str();
        let sql = lookup(FUNCTIONS, function).unwrap_or_else(|| panic!("KeyError: {function:?}"));
        if function.starts_with("float_") {
            self.accumulated(sql, n.subject, |r, sql| r.call(n, sql));
        } else {
            self.call(n, sql);
        }
    }

    fn call(&mut self, n: &SQLiteAggregate, sql: &str) {
        let function = n.function.as_str();
        let test = matches!(function, "filtered_count" | "group_any" | "group_all");
        if function == "filtered_sum" {
            self.emit("COALESCE(", "syntax", "function", n.subject);
        } else if matches!(function, "group_any" | "group_all") {
            self.emit("(", "syntax", "open", n.subject);
        }
        self.emit(&format!("{sql}("), "syntax", "function", n.subject);
        match &n.argument {
            None => self.emit("*", "syntax", "star", n.subject),
            Some(argument) => {
                if test {
                    self.emit("CASE WHEN ", "syntax", "operator", n.subject);
                } else if function == "count_distinct" {
                    self.emit("DISTINCT ", "syntax", "distinct", n.subject);
                } else if matches!(function, "avg" | "median" | "quantile") {
                    // The language casts an Int to the target's binary64 first.
                    self.emit("CAST(", "syntax", "cast", n.subject);
                }
                self.value(argument, false);
                if n.collate {
                    self.emit(" COLLATE BINARY", "syntax", "collate", n.subject);
                }
                if matches!(function, "avg" | "median" | "quantile") {
                    self.emit(" AS REAL)", "syntax", "cast", n.subject);
                } else if test {
                    self.emit(
                        if function == "group_all" {
                            " THEN NULL ELSE 1 END"
                        } else {
                            " THEN 1 END"
                        },
                        "syntax",
                        "operator",
                        n.subject,
                    );
                }
            }
        }
        if function == "median" {
            self.emit(", 0.5", "syntax", "function", n.subject);
        } else if function == "quantile" {
            self.emit(", ", "syntax", "separator", n.subject);
            self.value(n.second_argument.as_ref().expect("fraction"), false);
        } else if function == "string_agg" {
            self.emit(", ", "syntax", "separator", n.subject);
            self.value(n.second_argument.as_ref().expect("delimiter"), false);
            self.keys("ORDER BY", &n.order_by, n.subject, " ");
        }
        self.emit(")", "syntax", "close", n.subject);
        if function == "filtered_sum" {
            let filter = n.second_argument.as_ref().expect("filter");
            // FILTER keeps the value and predicate in their source order.
            self.emit(" FILTER (WHERE ", "syntax", "operator", n.subject);
            self.value(filter, false);
            self.emit("), 0)", "syntax", "close", n.subject);
        } else if function == "group_any" {
            self.emit(" > 0)", "syntax", "operator", n.subject);
        } else if function == "group_all" {
            self.emit(" = 0)", "syntax", "operator", n.subject);
        }
    }

    fn window(&mut self, n: &SQLiteWindow) {
        let function = n.function.as_str();
        let sql = lookup(WINDOWS, function).unwrap_or_else(|| panic!("KeyError: {function:?}"));
        if function.starts_with("float_") {
            self.accumulated(sql, n.subject, |r, sql| r.over(n, sql));
        } else {
            self.over(n, sql);
        }
    }

    fn over(&mut self, n: &SQLiteWindow, sql: &str) {
        let function = n.function.as_str();
        self.emit(&format!("{sql}("), "syntax", "function", n.subject);
        match &n.argument {
            None if !RANKING.contains(&function) && function != "ntile" => {
                self.emit("*", "syntax", "star", n.subject)
            }
            None => {}
            Some(argument) if function == "avg" => {
                self.emit("CAST(", "syntax", "cast", n.subject);
                self.column(argument);
                self.emit(" AS REAL)", "syntax", "cast", n.subject);
            }
            Some(argument) => self.column(argument),
        }
        if let Some((count, subject)) = &n.count {
            if n.argument.is_some() {
                self.emit(", ", "syntax", "separator", *subject);
            }
            self.count(count, "literal", *subject);
        }
        if let Some(default) = &n.default {
            self.emit(", ", "syntax", "separator", default.subject());
            self.option(default);
        }
        self.emit(") OVER (", "syntax", "over", n.subject);
        self.keys("PARTITION BY", &n.partition_by, n.subject, "");
        let lead = if n.partition_by.is_empty() { "" } else { " " };
        self.keys("ORDER BY", &n.order_by, n.subject, lead);
        let lead = if n.partition_by.is_empty() && n.order_by.is_empty() {
            ""
        } else {
            " "
        };
        if let Some(frame) = &n.frame {
            let unit =
                lookup(UNITS, &frame.unit).unwrap_or_else(|| panic!("KeyError: {:?}", frame.unit));
            // One token but for the placeholders of its offsets.
            let mut text = format!("{lead}{unit} BETWEEN ");
            for (position, (kind, offset)) in [&frame.start, &frame.end].into_iter().enumerate() {
                let sql = lookup(BOUNDS, kind).unwrap_or_else(|| panic!("KeyError: {kind:?}"));
                if position == 1 {
                    text.push_str(" AND ");
                }
                match offset {
                    None => {}
                    Some(Count::Static(offset)) => text.push_str(&format!("{offset} ")),
                    Some(Count::Parameter(parameter)) => {
                        let before = std::mem::replace(&mut text, " ".to_owned());
                        self.emit(&before, "syntax", "frame", frame.subject);
                        self.value(&E::SQLiteParameter(parameter.clone()), false);
                    }
                }
                text.push_str(sql);
            }
            self.emit(&text, "syntax", "frame", frame.subject);
        }
        self.emit(")", "syntax", "close", n.subject);
    }

    fn count(&mut self, count: &Count, role: &'static str, subject: Subject) {
        match count {
            Count::Static(value) => self.emit(&value.to_string(), "literal", role, subject),
            Count::Parameter(p) => self.value(&E::SQLiteParameter(p.clone()), false),
        }
    }

    fn keys(&mut self, clause: &str, items: &[Arc<SQLiteKey>], owner: Subject, lead: &str) {
        for (position, key) in items.iter().enumerate() {
            if position == 0 {
                self.emit(&format!("{lead}{clause} "), "syntax", "clause", owner);
            } else {
                self.emit(", ", "syntax", "separator", key.subject);
            }
            self.value(&key.value, false);
            if key.collate {
                self.emit(" COLLATE BINARY", "syntax", "collate", key.subject);
            }
            if let Some(descending) = key.descending {
                let text = if descending {
                    " DESC NULLS FIRST"
                } else {
                    " ASC NULLS LAST"
                };
                self.emit(text, "syntax", "direction", key.subject);
            }
        }
    }

    fn table(&mut self, ast: &SQLiteSelect, name: &str, alias: usize, source: Subject) {
        if let Some(rows) = ast.values.get(&alias) {
            self.emit("(VALUES ", "syntax", "clause", source);
            for (i, row) in rows.iter().enumerate() {
                if i != 0 {
                    self.emit(", ", "syntax", "separator", source);
                }
                self.emit("(", "syntax", "open", source);
                for (j, literal) in row.iter().enumerate() {
                    if j != 0 {
                        self.emit(", ", "syntax", "separator", source);
                    }
                    self.emit(
                        &cell(&literal.value).expect("verified VALUES literal"),
                        "literal",
                        "literal",
                        literal.subject,
                    );
                }
                self.emit(")", "syntax", "close", source);
            }
            self.emit(")", "syntax", "close", source);
            self.emit(" AS ", "syntax", "alias", source);
            self.emit(&quoted(&format!("s{alias}")), "identifier", "alias", source);
        } else {
            self.physical(name, alias, source);
        }
    }

    fn physical(&mut self, name: &str, alias: usize, source: Subject) {
        self.emit(&(quoted("main") + "."), "identifier", "schema", source);
        self.emit(&quoted(name), "identifier", "table", source);
        self.emit(" AS ", "syntax", "alias", source);
        self.emit(&quoted(&format!("s{alias}")), "identifier", "alias", source);
    }
}

/// A Python index into a sequence of `len` items: a negative one counts from the end.
fn index(position: i64, len: usize) -> usize {
    let len = i64::try_from(len).expect("a length");
    let found = if position < 0 {
        position + len
    } else {
        position
    };
    assert!((0..len).contains(&found), "IndexError: {position}");
    usize::try_from(found).expect("in range")
}

/// py: `_project/project_sqlite_sql.py:340`
#[must_use]
pub fn render(ast: &SQLiteSelect) -> (Vec<u8>, Vec<Token>) {
    let mut r = Renderer {
        inputs: ast.inputs(),
        nested: &ast.nested,
        chunks: Vec::new(),
        tokens: Vec::new(),
        plain: false,
    };
    r.emit("SELECT ", "syntax", "clause", ast.subject);
    if let Some(q) = &ast.qualify {
        for (i, result) in ast.results.iter().enumerate() {
            if i > 0 {
                r.emit(", ", "syntax", "separator", q.subject);
            }
            r.emit(
                &quoted(&format!("c{i}")),
                "identifier",
                "column",
                result.subject,
            );
            r.emit(" AS ", "syntax", "alias", result.subject);
            r.emit(&quoted(&result.label), "identifier", "label", result.export);
        }
        r.emit(" FROM (SELECT ", "syntax", "clause", q.subject);
    }
    // SQLite has no COUNT(DISTINCT x, y). Compare the fields separately
    // and exclude every tuple with a NULL before counting the distinct rows.
    let tuple = ast.results.first().and_then(|result| match &result.value {
        E::SQLiteAggregate(n) if n.function == "count_distinct" && n.second_argument.is_some() => {
            Some(n)
        }
        _ => None,
    });
    // Keep the ranked row even when its value is NULL. The carrier names
    // cannot shadow a physical column under SQLite's ASCII case folding.
    let picks: BTreeMap<_, _> = ast
        .results
        .iter()
        .enumerate()
        .filter_map(|(i, result)| {
            let E::SQLiteAggregate(n) = &result.value else {
                return None;
            };
            if !matches!(n.function.as_str(), "first" | "last") {
                return None;
            }
            let mut name = format!("__pietto_rank_{i}");
            while ast.columns.iter().any(|c| c.eq_ignore_ascii_case(&name)) {
                name.push('_');
            }
            Some((i, (n, quoted(&name))))
        })
        .collect();
    if let Some(subject) = ast.distinct {
        r.emit("DISTINCT ", "syntax", "distinct", subject);
    }
    for (position, result) in ast.results.iter().enumerate() {
        if position > 0 {
            r.emit(", ", "syntax", "separator", ast.subject);
        }
        if let Some(n) = tuple {
            r.emit("COUNT(*)", "syntax", "function", n.subject);
        } else if let Some((n, name)) = picks.get(&position) {
            r.emit("MAX(CASE WHEN ", "syntax", "function", n.subject);
            r.emit(name, "identifier", "column", n.subject);
            r.emit(" = 1 THEN ", "syntax", "operator", n.subject);
            r.value(n.argument.as_ref().expect("ordered argument"), false);
            r.emit(" END)", "syntax", "close", n.subject);
        } else {
            r.value(&result.value, false);
        }
        if result.collate {
            r.emit(" COLLATE BINARY", "syntax", "collate", result.subject);
        }
        r.emit(" AS ", "syntax", "alias", result.subject);
        if ast.qualify.is_some() {
            r.emit(
                &quoted(&format!("c{position}")),
                "identifier",
                "alias",
                result.export,
            );
        } else {
            r.emit(&quoted(&result.label), "identifier", "label", result.export);
        }
    }
    if let Some(n) = tuple {
        r.emit(" FROM (SELECT DISTINCT ", "syntax", "clause", n.subject);
        for (i, v) in n.arguments().enumerate() {
            if i != 0 {
                r.emit(", ", "syntax", "separator", n.subject);
            }
            r.value(v, false);
            r.emit(" COLLATE BINARY", "syntax", "collate", v.subject());
        }
    }
    if !picks.is_empty() {
        r.emit(" FROM (SELECT ", "syntax", "clause", ast.subject);
        for (i, column) in ast.columns.iter().enumerate() {
            if i > 0 {
                r.emit(", ", "syntax", "separator", ast.subject);
            }
            r.emit(&quoted(column), "identifier", "column", ast.source);
        }
        for (n, name) in picks.values() {
            r.emit(", ROW_NUMBER() OVER (", "syntax", "function", n.subject);
            r.keys("PARTITION BY", &ast.group_by, n.subject, "");
            let mut keys = n.order_by.clone();
            if n.function == "last" {
                for key in &mut keys {
                    Arc::make_mut(key).descending = key.descending.map(|d| !d);
                }
            }
            r.keys(
                "ORDER BY",
                &keys,
                n.subject,
                if ast.group_by.is_empty() { "" } else { " " },
            );
            r.emit(") AS ", "syntax", "alias", n.subject);
            r.emit(name, "identifier", "alias", n.subject);
        }
    }
    r.emit(" FROM ", "syntax", "clause", ast.subject);
    r.table(ast, &ast.table, 0, ast.source);
    for (alias, join) in ast.joins.iter().enumerate() {
        r.emit(
            &format!(" {} JOIN ", join.kind),
            "syntax",
            "join",
            join.subject,
        );
        r.table(ast, &join.table, alias + 1, join.source);
        if let Some(on) = &join.on {
            r.emit(" ON ", "syntax", "clause", join.subject);
            r.value(on, false);
        }
    }
    if let Some(r#where) = &ast.r#where {
        r.emit(" WHERE ", "syntax", "clause", ast.subject);
        r.condition(r#where, tuple.is_some());
    }
    if let Some(n) = tuple {
        for (i, v) in n.arguments().enumerate() {
            let intro = if i == 0 && ast.r#where.is_none() {
                " WHERE "
            } else {
                " AND "
            };
            r.emit(intro, "syntax", "clause", n.subject);
            r.value(v, false);
            r.emit(" IS NOT NULL", "syntax", "operator", v.subject());
        }
        r.emit(")", "syntax", "close", n.subject);
    }
    if !picks.is_empty() {
        r.emit(") AS ", "syntax", "alias", ast.subject);
        r.emit(&quoted("s0"), "identifier", "alias", ast.source);
    }
    r.keys("GROUP BY", &ast.group_by, ast.subject, " ");
    if let Some(having) = &ast.having {
        r.emit(" HAVING ", "syntax", "clause", ast.subject);
        r.value(having, false);
    }
    if let Some(q) = &ast.qualify {
        r.emit(") WHERE ", "syntax", "clause", q.subject);
        r.emit(
            &quoted(&format!("c{}", q.position)),
            "identifier",
            "column",
            q.reference,
        );
        r.emit(
            &format!(" {} ", q.operator),
            "syntax",
            "operator",
            q.subject,
        );
        r.value(&q.bound, false);
    }
    r.keys("ORDER BY", &ast.order_by, ast.subject, " ");
    if let Some(limit) = &ast.limit {
        r.emit(" LIMIT ", "syntax", "clause", limit.subject);
        r.count(&limit.value, "limit", limit.subject);
    }
    (r.chunks, r.tokens)
}

/// py: `_project/project_sqlite_sql.py:509`
#[must_use]
pub fn _on_holds(on: &SQLiteExpression, alias: i64) -> bool {
    let connects = |left: &SQLiteExpression, right: &SQLiteExpression| match (left, right) {
        (E::SQLiteColumn(left), E::SQLiteColumn(right)) => {
            (left.input == alias) != (right.input == alias) && left.input.min(right.input) < alias
        }
        _ => false,
    };
    match on {
        E::SQLiteLogical(n) => {
            has_value(LOGICAL, &n.operator)
                && _on_holds(&n.left, alias)
                && _on_holds(&n.right, alias)
        }
        E::SQLiteComparison(n) if has_value(OPERATORS, &n.operator) => connects(&n.left, &n.right),
        E::SQLiteScalar(n) if n.function == "same_value" => {
            matches!(n.arguments.as_slice(), [left, right] if connects(left, right))
        }
        _ => false,
    }
}

/// py: `_project/project_sqlite_sql.py:528`
#[must_use]
pub fn ast_rules_hold(
    ast: &SQLiteSelect,
    labels: &[String],
    text_fields: &BTreeSet<(i64, i64)>,
    text_parameters: &BTreeSet<i64>,
) -> bool {
    for (alias, rows) in &ast.values {
        let inputs = ast.inputs();
        let Some(columns) = inputs.get(*alias) else {
            return false;
        };
        if rows.is_empty()
            || columns.is_empty()
            || columns
                .iter()
                .enumerate()
                .any(|(i, c)| *c != format!("column{}", i + 1))
            || rows.iter().any(|row| {
                row.len() != columns.len() || row.iter().any(|lit| cell(&lit.value).is_none())
            })
        {
            return false;
        }
    }
    if !ast
        .joins
        .iter()
        .zip(1..)
        .all(|(join, alias)| match (join.kind.as_str(), &join.on) {
            ("CROSS", None) => true,
            ("INNER" | "LEFT" | "RIGHT" | "FULL", Some(on)) => _on_holds(on, alias),
            _ => false,
        })
    {
        return false;
    }
    if ast.results.is_empty()
        || ast.results.len() != labels.len()
        || ast
            .results
            .iter()
            .zip(labels)
            .any(|(result, label)| result.label != *label)
    {
        return false;
    }
    if ast.group_by.iter().any(|k| k.descending.is_some())
        || ast.order_by.iter().any(|k| k.descending.is_none())
    {
        return false;
    }
    if ast.having.is_some() && ast.group_by.is_empty() {
        return false; // SQLite runs a HAVING with no GROUP BY; Pietto has none
    }
    if ast
        .limit
        .as_ref()
        .is_some_and(|limit| limit.value.sample() < 0)
    {
        return false;
    }
    let text = |node: &SQLiteExpression| match node {
        E::SQLiteColumn(n) => text_fields.contains(&(n.input, n.field)),
        E::SQLiteParameter(n) => text_parameters.contains(&n.number),
        E::SQLiteAggregate(n) => {
            n.function == "string_agg"
                || (matches!(n.function.as_str(), "min" | "max") && n.collate)
        }
        E::SQLiteLiteral(n) => matches!(
            n.value,
            LiteralValue::Str(_) | LiteralValue::Date(_) | LiteralValue::DateTime(_)
        ),
        E::SQLiteScalar(n) => n.text && n.function != "same_value",
        _ => false,
    };
    if !nested_hold(ast) {
        return false;
    }
    // DISTINCT compares the visible source fields, never an auxiliary ORDER BY value.
    if ast
        .results
        .iter()
        .any(|result| result.collate != (ast.distinct.is_some() && text(&result.value)))
    {
        return false;
    }
    if ast.distinct.is_some() {
        let fields: BTreeSet<_> = ast
            .results
            .iter()
            .filter_map(|result| match &result.value {
                E::SQLiteColumn(field) => Some((field.input, field.field)),
                _ => None,
            })
            .collect();
        if !ast.group_by.is_empty()
            || ast
                .results
                .iter()
                .any(|r| !matches!(r.value, E::SQLiteColumn(_)))
            || ast.order_by.iter().any(|key| {
                !matches!(&key.value,
                E::SQLiteColumn(field) if fields.contains(&(field.input, field.field)))
            })
        {
            return false;
        }
    }
    // HAVING reads only GROUP BY keys and aggregates, never an output alias or
    // a column outside the keys, which SQLite would read from any row, and no
    // NOT or null test, which `check` refuses there.
    let grouped: BTreeSet<(i64, i64)> = ast
        .group_by
        .iter()
        .filter_map(|k| match &k.value {
            E::SQLiteColumn(n) => Some((n.input, n.field)),
            _ => None,
        })
        .collect();
    let mut having: Vec<SQLiteExpression> = ast.having.iter().cloned().collect();
    while let Some(node) = having.pop() {
        match &node {
            E::SQLiteColumn(n) if !grouped.contains(&(n.input, n.field)) => return false,
            E::SQLiteNot(_) | E::SQLiteIsNull(_) => return false,
            E::SQLiteAggregate(_) => {}
            _ => having.extend(_children(&node)),
        }
    }
    // A window is a whole result field of a statement without grouping.
    let windows: Vec<*const SQLiteWindow> = ast
        .results
        .iter()
        .filter_map(|r| match &r.value {
            E::SQLiteWindow(n) => Some(Arc::as_ptr(n)),
            _ => None,
        })
        .collect();
    if let Some(q) = &ast.qualify
        && (!matches!(
            ast.results.get(q.position).map(|r| &r.value),
            Some(E::SQLiteWindow(_))
        ) || !has_value(OPERATORS, &q.operator)
            || !(matches!(&q.bound, E::SQLiteLiteral(l) if matches!(l.value, LiteralValue::Int(_)))
                || matches!(q.bound, E::SQLiteParameter(_)))
            || ast
                .order_by
                .iter()
                .any(|k| !matches!(k.value, E::SQLiteLiteral(_))))
    {
        return false;
    }
    let mut aggregated = !ast.group_by.is_empty() || ast.having.is_some();
    let inputs = ast.inputs();
    let mut numbers: Vec<i64> = Vec::new();
    let mut pending = ast.roots();
    pending.reverse();
    while let Some(node) = pending.pop() {
        // in rendering order
        match &node {
            E::SQLiteColumn(n) => {
                let fits = |value: i64, len: usize| usize::try_from(value).is_ok_and(|v| v < len);
                if !(fits(n.input, inputs.len())
                    && fits(n.field, inputs[index(n.input, inputs.len())].len()))
                {
                    return false;
                }
            }
            E::SQLiteLiteral(n) => {
                if literal_text(&n.value, false).is_none() {
                    return false;
                }
            }
            E::SQLiteParameter(n) => numbers.push(n.number),
            E::SQLiteComparison(n) => {
                if !has_value(OPERATORS, &n.operator) || n.collate != text(&n.left) {
                    return false;
                }
            }
            E::SQLiteBetween(n) => {
                if n.collate != text(&n.value) || (is_null(&n.lower) && is_null(&n.upper)) {
                    return false;
                }
            }
            E::SQLiteScalar(n) => {
                let name = n.function.as_str();
                if !scalar_arity(name, n.arguments.len()) {
                    return false;
                }
                if matches!(name, "like" | "not like")
                    && (!text(&n.arguments[0])
                        || !matches!(&n.arguments[1], E::SQLiteLiteral(p) if glob_pattern(&p.value).is_some()))
                {
                    return false;
                }
                if name == "lpad"
                    && !matches!(n.arguments.as_slice(), [arg @ (E::SQLiteColumn(_) | E::SQLiteLiteral(_) | E::SQLiteParameter(_)), E::SQLiteLiteral(w), E::SQLiteLiteral(f)]
                        if text(arg) && padding(&w.value, &f.value).is_some())
                {
                    return false;
                }
                let expected = match name {
                    "conditional" => n.arguments[1..].iter().any(text),
                    "coalesce" | "nullif" | "same_value" => n.arguments.iter().any(text),
                    "concat" | "replace" | "replace_null" | "trim" | "lower" | "upper"
                    | "substr" | "cast_text" | "lpad" | "date_of" => true,
                    _ => false,
                };
                if n.text != expected || (name == "same_value" && n.arguments.iter().any(is_null)) {
                    return false;
                }
            }
            E::SQLiteMembership(n) => {
                if n.collate != text(&n.value) || n.options.iter().all(is_null) {
                    return false;
                }
            }
            E::SQLiteLogical(n) => {
                if !has_value(LOGICAL, &n.operator) {
                    return false;
                }
            }
            E::SQLiteArithmetic(n) => {
                if !ARITHMETIC.contains(&n.operator.as_str()) {
                    return false;
                }
                // A quotient or remainder requires integer operands. The
                // plan proves their ranges, including a nonzero divisor.
                if matches!(n.operator.as_str(), "/" | "%") {
                    for (mut value, divisor) in [(&n.left, false), (&n.right, true)] {
                        loop {
                            match value {
                                E::SQLiteNegative(x) => value = &x.operand,
                                E::SQLiteAbs(x) => value = &x.operand,
                                E::SQLiteArithmetic(_) => break,
                                E::SQLiteColumn(_) | E::SQLiteScalar(_) if !text(value) => break,
                                E::SQLiteLiteral(lit)
                                    if matches!(&lit.value, LiteralValue::Int(i)
                                    if !divisor || i.decimal_unlimited() != "0") =>
                                {
                                    break;
                                }
                                _ => return false,
                            }
                        }
                    }
                }
            }
            E::SQLiteNegative(n) if matches!(n.operand, E::SQLiteLiteral(_)) => {
                let E::SQLiteLiteral(operand) = &n.operand else {
                    unreachable!()
                };
                if literal_text(&operand.value, true).is_none() {
                    return false;
                }
                continue;
            }
            E::SQLiteWindow(n) => {
                if !windows.contains(&Arc::as_ptr(n)) || aggregated || !_window_holds(n, &text) {
                    return false;
                }
            }
            E::SQLiteAggregate(n) => {
                aggregated = true;
                let function = n.function.as_str();
                if lookup(FUNCTIONS, function).is_none()
                    || (n.argument.is_none() && function != "count")
                    || (function != "count_distinct"
                        && (!n.remaining_arguments.is_empty()
                            || n.second_argument.is_some()
                            != matches!(function, "filtered_sum" | "string_agg" | "quantile")))
                    || (matches!(function, "median" | "quantile")
                        && (!matches!(&n.argument, Some(E::SQLiteColumn(_)))
                            || n.second_argument.as_ref().is_some_and(|q| {
                                !matches!(q, E::SQLiteParameter(_) if !text(q))
                                    && !matches!(q, E::SQLiteLiteral(l) if l.value.binary64().is_some_and(|x| (0.0..=1.0).contains(&x)))
                            })))
                    || (function == "count_distinct"
                        && n.second_argument.is_some()
                        && (ast.results.len() != 1
                            || !ast.group_by.is_empty()
                            || !ast.order_by.is_empty()
                            || ast.having.is_some()
                            || !matches!(&ast.results[0].value, E::SQLiteAggregate(a) if Arc::ptr_eq(a,n))))
                    || (!n.remaining_arguments.is_empty() && n.second_argument.is_none())
                    || n.order_by.is_empty() == matches!(function, "string_agg" | "first" | "last")
                    || (matches!(function, "first" | "last")
                        && (!ast.joins.is_empty() || !ast.values.is_empty() || ast.having.is_some()
                            || !ast.results.iter().any(|r| matches!(&r.value, E::SQLiteAggregate(a) if Arc::ptr_eq(a,n)))
                            || !matches!(n.argument, Some(E::SQLiteColumn(_)))
                            || n.order_by.iter().any(|k| {
                                k.descending.is_none()
                                    || !matches!(k.value, E::SQLiteColumn(_))
                                    || k.collate != text(&k.value)
                            })))
                    || (function == "string_agg"
                        && (!matches!(&n.argument,Some(arg @ E::SQLiteColumn(_)) if text(arg))
                            || !n.second_argument.as_ref().is_some_and(|arg| {
                                matches!(arg, E::SQLiteParameter(_) if text(arg))
                                    || matches!(arg, E::SQLiteLiteral(l) if matches!(l.value, LiteralValue::Str(_)))
                            })
                            || n.order_by.iter().any(|k| {
                                k.descending.is_none()
                                    || !matches!(k.value, E::SQLiteColumn(_))
                                    || k.collate != text(&k.value)
                            })))
                    || (function == "count_distinct"
                        && n.arguments().any(|x| !matches!(x, E::SQLiteColumn(_))))
                    || n.argument
                        .iter()
                        .chain(&n.second_argument)
                        .any(|a| matches!(a, E::SQLiteAggregate(_) | E::SQLiteWindow(_)))
                    || n.collate
                        != (matches!(function, "count_distinct" | "min" | "max")
                            && n.argument.as_ref().is_some_and(text))
                {
                    return false;
                }
            }
            E::SQLiteIsNull(_)
            | E::SQLiteNot(_)
            | E::SQLiteNegative(_)
            | E::SQLiteAbs(_)
            | E::SQLiteExists(_) => {}
        }
        // Standalone untyped NULL has no SQLite result representation.
        let options = matches!(node, E::SQLiteBetween(_) | E::SQLiteMembership(_));
        let scalar = matches!(node, E::SQLiteScalar(_));
        pending.extend(_children(&node).into_iter().enumerate().rev().filter_map(
            |(index, child)| {
                (!((scalar || (options && index > 0)) && is_null(&child))).then_some(child)
            },
        ));
    }
    let mut first: Vec<i64> = Vec::new();
    for number in numbers {
        if !first.contains(&number) {
            first.push(number);
        }
    }
    if first
        .iter()
        .zip(1..)
        .any(|(number, expected)| *number != expected)
        || (!windows.is_empty() && aggregated)
    {
        return false;
    }
    ast.group_by.iter().chain(&ast.order_by).all(|k| {
        if let E::SQLiteLiteral(literal) = &k.value
            && let LiteralValue::Int(n) = &literal.value
        {
            let Some(result) = n
                .decimal_unlimited()
                .parse::<usize>()
                .ok()
                .and_then(|p| p.checked_sub(1))
                .and_then(|p| ast.results.get(p))
            else {
                return false;
            };
            let E::SQLiteWindow(w) = &result.value else {
                return ((ast.qualify.is_some() && matches!(result.value, E::SQLiteColumn(_)))
                    || (ast.qualify.is_none()
                        && matches!(result.value, E::SQLiteArithmetic(_) | E::SQLiteNegative(_))))
                    && k.descending.is_some()
                    && k.collate == text(&result.value);
            };
            let is_text = matches!(
                w.function.as_str(),
                "first_value" | "last_value" | "nth_value" | "lag" | "lead"
            ) && w
                .argument
                .as_ref()
                .is_some_and(|a| text_fields.contains(&(a.input, a.field)));
            return k.descending.is_some() && k.collate == is_text;
        }
        k.collate == text(&k.value)
    })
}

/// Each nested input belongs to one EXISTS in a result of an ungrouped statement or in the WHERE,
/// and only that EXISTS reads its columns, also through an EXISTS nested in it.
fn nested_hold(ast: &SQLiteSelect) -> bool {
    fn walk(
        node: &SQLiteExpression,
        visible: &mut Vec<i64>,
        seen: &mut BTreeSet<i64>,
        inputs: (i64, i64),
        allowed: bool,
    ) -> bool {
        match node {
            E::SQLiteColumn(n) => n.input < inputs.0 || visible.contains(&n.input),
            E::SQLiteExists(n) => {
                if !allowed || !(inputs.0..inputs.1).contains(&n.input) || !seen.insert(n.input) {
                    return false;
                }
                visible.push(n.input);
                let holds = walk(&n.predicate, visible, seen, inputs, allowed);
                visible.pop();
                holds
            }
            _ => {
                let allowed =
                    allowed && !matches!(node, E::SQLiteAggregate(_) | E::SQLiteWindow(_));
                _children(node)
                    .iter()
                    .all(|child| walk(child, visible, seen, inputs, allowed))
            }
        }
    }
    let count = |n: usize| i64::try_from(n).unwrap_or(i64::MAX);
    let outer = count(1 + ast.joins.len());
    let inputs = (outer, outer.saturating_add(count(ast.nested.len())));
    let grouped = !ast.group_by.is_empty()
        || ast
            .results
            .iter()
            .any(|r| matches!(r.value, E::SQLiteAggregate(_)));
    let mut seen = BTreeSet::new();
    let open = (ast.results.iter().map(|r| (&r.value, !grouped)))
        .chain(ast.r#where.iter().map(|w| (w, true)));
    let closed = (ast.joins.iter().filter_map(|j| j.on.as_ref()))
        .chain(&ast.having)
        .chain(ast.qualify.iter().map(|q| &q.bound))
        .chain(ast.group_by.iter().chain(&ast.order_by).map(|k| &k.value))
        .map(|node| (node, false));
    open.chain(closed)
        .all(|(node, allowed)| walk(node, &mut Vec::new(), &mut seen, inputs, allowed))
        && seen.len() == ast.nested.len()
}

/// py: `_project/project_sqlite_sql.py:658`
#[must_use]
pub fn _window_holds(node: &SQLiteWindow, text: &dyn Fn(&SQLiteExpression) -> bool) -> bool {
    let (function, frame) = (node.function.as_str(), &node.frame);
    if lookup(WINDOWS, function).is_none()
        || !window_signature(
            function,
            node.argument.is_some(),
            node.count.as_ref().map(|(n, _)| n.sample()),
        )
    {
        return false;
    }
    if let Some(default) = &node.default {
        if !matches!(function, "lag" | "lead") || node.count.is_none() {
            return false;
        }
        let of_text = match default {
            E::SQLiteLiteral(n) if matches!(n.value, LiteralValue::None) => None,
            E::SQLiteLiteral(n) if literal_text(&n.value, false).is_none() => return false,
            E::SQLiteLiteral(n) => Some(matches!(n.value, LiteralValue::Str(_))),
            E::SQLiteParameter(_) => Some(text(default)),
            _ => return false,
        };
        if let Some(of_text) = of_text {
            let Some(field) = &node.argument else {
                return false;
            };
            if of_text != text(&E::SQLiteColumn(field.clone())) {
                return false;
            }
        }
    }
    for key in node.partition_by.iter().chain(&node.order_by) {
        if !matches!(
            key.value,
            E::SQLiteColumn(_) | E::SQLiteArithmetic(_) | E::SQLiteNegative(_) | E::SQLiteAbs(_)
        ) || key.collate != text(&key.value)
        {
            return false;
        }
    }
    if node.partition_by.iter().any(|k| k.descending.is_some())
        || node.order_by.iter().any(|k| k.descending.is_none())
    {
        return false;
    }
    if unframed(function) {
        return frame.is_none();
    }
    let Some(frame) = frame else { return false };
    if lookup(UNITS, &frame.unit).is_none() {
        return false;
    }
    for (kind, offset) in [&frame.start, &frame.end] {
        if lookup(BOUNDS, kind).is_none() || offset.is_none() == kind.starts_with("offset_") {
            return false;
        }
        if (offset.as_ref()).is_some_and(|offset| offset.sample() < 0 || frame.unit == "range") {
            return false;
        }
    }
    if node.argument.is_none() && node.partition_by.is_empty() && node.order_by.is_empty() {
        let (unit, start, end) = WHOLE;
        return frame.unit == unit
            && frame.start == (start.to_owned(), None)
            && frame.end == (end.to_owned(), None);
    }
    (function == "sum"
        && frame.unit == "rows"
        && !frame.start.0.starts_with("unbounded")
        && !frame.end.0.starts_with("unbounded"))
        || !matches!(function, "sum" | "avg" | "float_sum" | "float_avg")
        || (frame.start.0 == "unbounded_preceding"
            && matches!(frame.end.0.as_str(), "current_row" | "unbounded_following"))
}
