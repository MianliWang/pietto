//! Mirror of `pietto._project.project_sqlite_sql` (`src/pietto/_project/project_sqlite_sql.py`, 696 lines; Pietto 191f0eed).
//!
//! The SQLite adapter's own SQL AST and renderer (AD78.03, PL.47). Python's `type(x) is C`
//! checks of the validators hold by construction here (the fields are typed); the value checks
//! remain. A node's `subject`, the plan object it renders, is a [`Subject`]: an index into the
//! emitter's own table of those objects, so the AST and its tokens stay plain data.
#![allow(clippy::upper_case_acronyms)] // Python names kept (RS-6)

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::Arc;

use pietto_ast::ast_nodes::{LiteralValue, SetOperationKind};
use pietto_semantic::semantic::catalog::DURATION_UNITS;
use pietto_semantic::semantic::times::MAX_DURATION;
use pietto_sql::sql::failures::DURATION_OVERFLOW;
use pietto_sql::sql::latest_rows::EIGHT_ROWS;
use pietto_sql::sql::null_order::{NullOrderDialect, null_order_sql};
use pietto_sql::sql::render::ONE_ZERO;
use pietto_sql::sql::sqlite_calendar::{
    calendar_form, calendar_levels, civil_literal, counted_name, counts_on, duration_form,
    gives_time, is_counted, joins, leaves_range, time_text,
};
use pietto_sql::sql::sqlite_relations::{OVERFLOW, guard_column};
use pietto_sql::sql::sqlite_render::{self, EARLY, HIDDEN, moves_null};

use crate::_project::project_sql_emission_contract::MAX_SQL_BYTES;
use crate::_project::project_sqlite_decimals::{
    DECIMAL_OVERFLOW, DIGITS, LIMB, Storage, canonical, power, total_text,
};
use crate::_project::project_sqlite_first::{asof_tests, settled, tests_first};
use crate::_project::project_sqlite_quotients::{
    self as quotients, Gives, Held, Read, Recipe, To, mark, marked, padded, shown_text, zeros,
};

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
    ("filtered_split_sum", "SUM"),
    ("string_agg", "STRING_AGG"),
    ("group_any", "COUNT"),
    ("group_all", "COUNT"),
    ("min", "MIN"),
    ("max", "MAX"),
    ("avg", "AVG"),
    ("sum", "SUM"),
    ("split_sum", "SUM"),
    ("decimal_split_sum", "SUM"),
    ("duration_split_sum", "SUM"),
    ("decimal_mean", "SUM"),
    ("decimal_pairs", "SUM"),
    ("decimal_sorted", "STRING_AGG"),
    ("float_sum", "SUM"),
    ("float_avg", "AVG"),
    ("median", "PERCENTILE_CONT"),
    ("quantile", "PERCENTILE_CONT"),
    ("halved_median", "PERCENTILE_CONT"),
    ("halved_quantile", "PERCENTILE_CONT"),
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
        | "date_of" | "timestamp_of" | "second" | "microsecond" | "quarter" | "weekday"
        | "day_of_year" | "iso_year" | "iso_week" => count == 1,
        name if DURATION_UNITS.iter().any(|(unit, _)| *unit == name)
            || name.starts_with("checked_") && !name.starts_with("checked_date_bin") =>
        {
            count == 1
        }
        "date_bin" | "date_bin_seconds" | "checked_date_bin" | "checked_date_bin_seconds" => {
            count == 3
        }
        name if joins(name) => count == 2,
        "add_months"
        | "add_months_timestamp"
        | "months_between"
        | "date_trunc"
        | "date_trunc_timestamp"
        | "week"
        | "week_timestamp" => count == 2,
        // The `Float` operations. An `Int` one is a `SQLiteArithmetic` where its ranges prove
        // that it cannot fail.
        "+" | "-" | "*" | "/" => count == 2,
        "int_+" | "int_-" | "int_*" | "int_/" | "int_%" => count == 2,
        "decimal_+" | "decimal_-" | "decimal_*" => count == 2,
        "negative_int" | "abs_int" | "negative_decimal" | "abs_decimal" => count == 1,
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
    ("split_sum", "SUM"),
    ("decimal_split_sum", "SUM"),
    ("duration_split_sum", "SUM"),
    ("decimal_mean", "SUM"),
    ("decimal_pairs", "SUM"),
    ("avg", "AVG"),
    ("float_sum", "SUM"),
    ("float_avg", "AVG"),
];

/// The `Int` operations that the SQL checks as it runs, by the operation that they check.
pub const CHECKED_INT: &[(&str, &str)] = &[
    ("+", "int_+"),
    ("-", "int_-"),
    ("*", "int_*"),
    ("/", "int_/"),
    ("%", "int_%"),
    ("negative", "negative_int"),
    ("abs", "abs_int"),
];

/// The same for the units of a `Decimal`.
pub const CHECKED_DECIMAL: &[(&str, &str)] = &[
    ("+", "decimal_+"),
    ("-", "decimal_-"),
    ("*", "decimal_*"),
    ("negative", "negative_decimal"),
    ("abs", "abs_decimal"),
];

/// The JSON paths that a checked result evaluates when it fails. SQLite quotes such a path in
/// its error, by which the `sqlite_file` route tells the cause.
pub const FLOAT_OVERFLOW: &str = "Pietto Float overflow";
pub const FLOAT_UNDERFLOW: &str = "Pietto Float underflow";
pub const FLOAT_ZERO_DIVISOR: &str = "Pietto Float division by zero";
pub const INT_ZERO_DIVISOR: &str = "Pietto Int division by zero";
/// The function that refuses the path. It is no part of the language.
pub const FLOAT_FAILURE: &str = "json_extract";

/// How many levels of SQL one AST level writes: a checked `Float` operation nests its
/// operands in `CASE`, a sum and a NULL test, a checked `Int` one in `CASE`, `TYPEOF` and the
/// operation, and a calendar call its in what it computes.
pub(super) fn levels(function: Option<&str>) -> i64 {
    match function {
        Some("+" | "-" | "*" | "/" | "negative_int" | "negative_decimal" | "abs_decimal") => 3,
        Some(name) if name.starts_with("int_") || name.starts_with("decimal_") => 3,
        Some("abs_int") => 2,
        _ => (function.and_then(calendar_levels)).map_or(1, i64::from),
    }
}

/// The levels around an exact number that stands at more decimal places than its own: the
/// product, and where it is `limited` also a `CASE` and its test.
pub(super) fn scaled_levels(power: i64, limited: bool) -> i64 {
    match (limited, power) {
        (true, _) => 3,
        (false, 0) => 0,
        (false, _) => 1,
    }
}

/// Whether the SQL of a call can fail the statement: a `Float` operation, an `Int` or `Decimal`
/// one without a range proof, or a civil value that leaves its range.
pub(super) fn fails(function: &str) -> bool {
    matches!(function, "+" | "-" | "*" | "/")
        || [CHECKED_INT, CHECKED_DECIMAL]
            .iter()
            .any(|table| table.iter().any(|(_, name)| *name == function))
        || leaves_range(function)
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
    /// How the file keeps a `Decimal` that this read turns into its units, and its decimal
    /// places; None where the stored value itself is read.
    pub units: Option<(Storage, u32)>,
    /// The decimal places of an average whose totals stand behind it in the column
    /// ([`Recipe::Handed`]), and which this read takes alone; None where the read takes what the
    /// column holds.
    pub average: Option<u32>,
    /// Whether the file keeps an `Instant` as its microseconds from 1970, which this read turns into
    /// the text that the SQL holds one as.
    pub epoch: bool,
    /// Whether the column holds a date or a time as text, for which a table can declare a type of
    /// `NUMERIC` affinity, such as `DATE`.
    pub time: bool,
}

impl SQLiteColumn {
    /// Whether the read computes the units of a `Decimal` or the text of an `Instant`, which no
    /// index of the table holds, or takes an average alone.
    fn converts(&self) -> bool {
        self.average.is_some() || self.epoch || self.cast()
    }

    /// Whether the read is a CAST.
    fn cast(&self) -> bool {
        matches!(self.units, Some((Storage::Text | Storage::Real, _)))
    }

    /// Whether the column holds the text of a `Decimal`: in a table, or of a total that only
    /// results show.
    fn keeps_text(&self) -> bool {
        matches!(self.units, Some((Storage::Text, _)))
    }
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

/// The bytes of the UUID that a `Text` literal beside one spells.
#[derive(Debug, Clone, PartialEq)]
pub struct SQLiteUuid {
    pub value: u128,
    pub subject: Subject,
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

/// `operand` * 10^`power`: the units of an exact number at more decimal places, those of what
/// stands beside it. It is no node of the plan, and [`size`] does not count it. With no `power` and
/// no `limit` it is a constant `order by` key, which SQLite must not read as an [`ordinal`].
#[derive(Debug, Clone, PartialEq)]
pub struct SQLiteScaled {
    pub operand: SQLiteExpression,
    pub power: u32,
    /// The largest units of the result that the SQL lets pass; None where the declared digits
    /// prove them or where what stands around it finds a REAL.
    pub limit: Option<i64>,
    pub subject: Subject,
}

/// The operands of a recipe of `project_sqlite_quotients`, in the order in which it reads them.
#[derive(Debug, Clone, PartialEq)]
pub struct SQLiteDecimal {
    pub recipe: Recipe,
    pub operands: Vec<SQLiteExpression>,
    /// Whether it is a node of the plan, which [`size`] counts: not one that only brings a value
    /// to what its reader takes, nor the recipe around the calls of an aggregate or a window.
    pub counted: bool,
    pub subject: Subject,
}

/// A column of the SELECT in which an operation names its operands. Only the renderer makes one.
#[derive(Debug, Clone, PartialEq)]
pub struct SQLiteName {
    pub position: usize,
    /// Whether it holds the microseconds of a moved `Timestamp` ([`count_on`]).
    pub counted: bool,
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
    /// Whether a sum can find nothing to add: its SQL gives 0 there.
    pub or_zero: bool,
    pub subject: Subject,
}

impl SQLiteAggregate {
    /// Whether it computes what `other` does, whatever reads each of them.
    fn same(&self, other: &Self) -> bool {
        let own = Self {
            subject: other.subject,
            ..self.clone()
        };
        own == *other
    }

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
    pub collate: bool,
    /// As [`SQLiteAggregate::or_zero`].
    pub or_zero: bool,
    pub subject: Subject,
}

/// `EXISTS (SELECT 1 FROM <nested input> [WHERE predicate])`: the input `input` is one of the
/// statement's nested inputs, which only this node reads.
#[derive(Debug, Clone, PartialEq)]
pub struct SQLiteExists {
    pub input: i64,
    pub predicate: Option<SQLiteExpression>,
    pub subject: Subject,
}

/// `value [NOT] IN (SELECT column FROM <nested input>)`, whose input only this node reads.
#[derive(Debug, Clone, PartialEq)]
pub struct SQLiteRelationMembership {
    pub value: SQLiteExpression,
    pub column: Arc<SQLiteColumn>,
    /// The decimal places that the units of the column take to stand at those of the value.
    pub power: u32,
    /// How the column stands and what the value compares with, where not its units.
    pub lift: Option<(Held, To)>,
    pub negated: bool,
    pub collate: bool,
    /// Take the `REAL` affinity off the column. SQLite otherwise applies it to the value in place,
    /// where a `HAVING` or a sorter can then read a whole number as an INTEGER.
    pub real: bool,
    pub subject: Subject,
}

/// `(SELECT column FROM <nested input>)`, whose input has at most one row and only this node
/// reads.
#[derive(Debug, Clone, PartialEq)]
pub struct SQLiteRelationScalar {
    pub column: Arc<SQLiteColumn>,
    pub subject: Subject,
}

/// A table that one subquery reads, numbered after the FROM and JOIN inputs.
#[derive(Debug, Clone, PartialEq)]
pub struct SQLiteNested {
    pub table: String,
    pub columns: Vec<String>,
    pub source: Subject,
}

/// The flags of keys that a set of `SQLiteSelect::grouping_sets` leaves out, by their places in `group_by`,
/// as one number: the first is its highest bit.
#[derive(Debug, Clone, PartialEq)]
pub struct SQLiteFlag {
    pub keys: Vec<usize>,
    pub subject: Subject,
}

/// py: `_project/project_sqlite_sql.py:176`
#[derive(Debug, Clone, PartialEq)]
pub enum SQLiteExpression {
    SQLiteColumn(Arc<SQLiteColumn>),
    SQLiteLiteral(Arc<SQLiteLiteral>),
    SQLiteUuid(Arc<SQLiteUuid>),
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
    SQLiteScaled(Arc<SQLiteScaled>),
    SQLiteDecimal(Arc<SQLiteDecimal>),
    SQLiteName(Arc<SQLiteName>),
    SQLiteFlag(Arc<SQLiteFlag>),
    SQLiteAggregate(Arc<SQLiteAggregate>),
    SQLiteWindow(Arc<SQLiteWindow>),
    SQLiteExists(Arc<SQLiteExists>),
    SQLiteRelationMembership(Arc<SQLiteRelationMembership>),
    SQLiteRelationScalar(Arc<SQLiteRelationScalar>),
}

use SQLiteExpression as E;

impl SQLiteExpression {
    /// The node's `subject`.
    #[must_use]
    pub fn subject(&self) -> Subject {
        match self {
            E::SQLiteColumn(n) => n.subject,
            E::SQLiteLiteral(n) => n.subject,
            E::SQLiteUuid(n) => n.subject,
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
            E::SQLiteScaled(n) => n.subject,
            E::SQLiteDecimal(n) => n.subject,
            E::SQLiteName(n) => n.subject,
            E::SQLiteFlag(n) => n.subject,
            E::SQLiteAggregate(n) => n.subject,
            E::SQLiteWindow(n) => n.subject,
            E::SQLiteExists(n) => n.subject,
            E::SQLiteRelationMembership(n) => n.subject,
            E::SQLiteRelationScalar(n) => n.subject,
        }
    }

    /// py: `_ATOMS` (`_project/project_sqlite_sql.py:190`): written without parentheses.
    #[must_use]
    pub fn atom(&self) -> bool {
        matches!(
            self,
            E::SQLiteColumn(_)
                | E::SQLiteLiteral(_)
                | E::SQLiteUuid(_)
                | E::SQLiteParameter(_)
                | E::SQLiteAbs(_)
                | E::SQLiteDecimal(_)
                | E::SQLiteName(_)
                | E::SQLiteFlag(_)
                | E::SQLiteAggregate(_)
                | E::SQLiteWindow(_)
                | E::SQLiteExists(_)
                | E::SQLiteRelationScalar(_)
        )
    }

    /// The aggregate or the window whose calls a recipe reads, else the value itself.
    #[must_use]
    pub fn unwrapped(&self) -> &Self {
        match self {
            E::SQLiteDecimal(n) if !n.counted => n.operands.first().unwrap_or(self),
            _ => self,
        }
    }
}

/// A `Decimal` whose SQL writes its text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shown {
    pub held: Held,
    /// The decimal places of its type, at least those that it stands at.
    pub shown: u32,
}

/// py: `_project/project_sqlite_sql.py:201`
#[derive(Debug, Clone, PartialEq)]
pub struct SQLiteResult {
    pub collate: bool,
    /// How a `Decimal` column that the statement returns stands and shows: its SQL writes the
    /// text of the value. A relation inside the statement returns the value as it stands, but the
    /// text of a total that only a result column shows ([`show_totals`]).
    pub decimal: Option<Shown>,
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
    pub nulls_first: bool,
    /// Whether a row can hold NULL there.
    pub nullable: bool,
    pub subject: Subject,
}

impl SQLiteKey {
    /// Whether it sorts descending, and whether it puts NULL first.
    fn way(&self) -> (bool, bool) {
        (self.descending).map_or((false, true), |descending| (descending, self.nulls_first))
    }

    /// Whether it can hold NULL and puts it where no index has it.
    fn moves_null(&self) -> bool {
        self.nullable && moves_null(self.way())
    }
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
    /// A backward asof JOIN's equality keys, then its times, in place of `on`; empty for
    /// every other JOIN.
    pub latest: Vec<SQLiteMatch>,
    pub subject: Subject,
    pub source: Subject,
}

impl SQLiteJoin {
    pub(super) fn asof(&self) -> bool {
        !self.latest.is_empty()
    }
}

/// Two fields that one test of a backward asof JOIN compares.
#[derive(Debug, Clone, PartialEq)]
pub struct SQLiteMatch {
    pub earlier: Arc<SQLiteColumn>,
    pub joined: Arc<SQLiteColumn>,
    pub collate: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SQLiteQualify {
    pub position: usize,
    pub reference: Subject,
    pub operator: String,
    pub bound: SQLiteExpression,
    pub subject: Subject,
}

/// py: `_project/project_sqlite_sql.py:243`
#[derive(Debug, Clone, PartialEq)]
pub struct SQLiteSelect {
    pub qualify: Option<SQLiteQualify>,
    /// Literal rows by input position. Only physical inputs have a table name.
    pub values: BTreeMap<usize, Vec<Vec<SQLiteLiteral>>>,
    /// The set operation whose rows the FROM input is. Its operands read the nested inputs, one
    /// each, and the SELECT has no other clause.
    pub set: Option<SQLiteSet>,
    pub distinct: Option<Subject>,
    pub table: String,
    pub columns: Vec<String>,
    pub results: Vec<Arc<SQLiteResult>>,
    pub r#where: Option<SQLiteExpression>,
    pub group_by: Vec<Arc<SQLiteKey>>,
    /// The grouping sets as places in `group_by`; none for a plain GROUP BY. SQLite has no form for
    /// them: a SELECT for each stands in one UNION ALL, and a key that its set leaves out is NULL.
    pub grouping_sets: Vec<Vec<usize>>,
    /// The `Float` columns of `group_by`, by input and field, which the outputs read with
    /// [`ONE_ZERO`].
    pub float_keys: BTreeSet<(i64, i64)>,
    /// The `Float` `min` and `max` calls and the `Float` results of a DISTINCT, which an output
    /// ends with [`ONE_ZERO`].
    pub float_picks: BTreeSet<Subject>,
    /// The fields of its inputs that hold no NULL, by input and field.
    pub known: BTreeSet<(i64, i64)>,
    /// The fields of its tables that hold no NULL and are a key by themselves, by input and field.
    pub unique: BTreeSet<(i64, i64)>,
    pub having: Option<SQLiteExpression>,
    /// The HAVING of the plan, where `having` has tests of the reader too ([`test_groups`]).
    pub planned_having: Option<Option<SQLiteExpression>>,
    /// Whether it reads groups that have none of its tests, though something can fail there
    /// ([`test_groups`]).
    pub alone: bool,
    pub order_by: Vec<Arc<SQLiteKey>>,
    /// The first column alone orders the page. Keep all the keys for planning.
    pub page_by_key: bool,
    pub limit: Option<Arc<SQLiteLimit>>,
    pub subject: Subject,
    pub source: Subject,
    pub joins: Vec<Arc<SQLiteJoin>>,
    pub nested: Vec<Arc<SQLiteNested>>,
    /// The relations of the statement, each of which reads only those before it. A relation's
    /// own SELECT has none.
    pub relations: Vec<SQLiteRelation>,
    /// The position in `relations` of the one that an input reads, by input position. Such an
    /// input has no table name.
    pub reads: BTreeMap<usize, usize>,
}

/// The most SELECTs that SQLite takes in one compound (SQLITE_MAX_COMPOUND_SELECT).
pub const COMPOUND: usize = 500;

/// A set operation, folded from the left, whose columns are named by their places.
#[derive(Debug, Clone, PartialEq)]
pub struct SQLiteSet {
    pub operation: SetOperationKind,
    /// Whether it keeps as many copies of a row as its law says, not one.
    pub all: bool,
    pub columns: Vec<SQLiteSetColumn>,
    pub operands: Vec<SQLiteOperand>,
    pub subject: Subject,
}

/// A column that a set operation writes.
#[derive(Debug, Clone, PartialEq)]
pub struct SQLiteSetColumn {
    pub position: usize,
    /// Whether the operation compares it as `Text`, or as a `Float`, whose zeros are one.
    pub collate: bool,
    pub zero: bool,
}

/// What one operand gives each column, from the nested input at its place.
#[derive(Debug, Clone, PartialEq)]
pub struct SQLiteOperand {
    pub values: Vec<SQLiteExpression>,
    pub subject: Subject,
}

impl SQLiteSet {
    /// Whether it compares its rows, which only UNION ALL does not.
    #[must_use]
    pub fn compares(&self) -> bool {
        self.operation != SetOperationKind::Union || !self.all
    }

    fn values(&self) -> impl Iterator<Item = &SQLiteExpression> {
        self.operands.iter().flat_map(|operand| &operand.values)
    }

    /// What `operand` gives the column `field` of the SELECT that reads the set operation.
    fn given<'a>(&self, operand: &'a SQLiteOperand, field: i64) -> Option<&'a SQLiteExpression> {
        let at = (self.columns.iter()).position(|column| count(column.position) == field)?;
        operand.values.get(at)
    }

    /// Whether the rows of its operands carry the numbers of their copies.
    fn numbers(&self) -> bool {
        self.all && self.operation != SetOperationKind::Union
    }
}

/// A common table expression, whose columns are named by position.
#[derive(Debug, Clone, PartialEq)]
pub struct SQLiteRelation {
    /// SQLite computes the rows once, before anything reads them.
    pub materialized: bool,
    /// The SQL type of each column.
    pub types: Vec<&'static str>,
    /// The computed columns that rows are found by. They are written with a CAST to their type,
    /// which changes no value. SQLite gives a computed column no type affinity, and uses no index
    /// of it for a column that has one.
    pub cast: BTreeSet<usize>,
    pub select: SQLiteSelect,
    pub definition: Subject,
}

/// The name of the column at `position` of a relation or of a derived SELECT.
#[must_use]
pub fn positional(position: usize) -> String {
    format!("c{position}")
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

    /// The physical tables the statement reads, relation by relation, in alias order.
    #[must_use]
    pub fn tables(&self) -> Vec<&str> {
        (self.relations.iter())
            .flat_map(|relation| relation.select.tables())
            .chain(std::iter::once(self.table.as_str()))
            .chain(self.joins.iter().map(|join| join.table.as_str()))
            .chain(self.nested.iter().map(|nested| nested.table.as_str()))
            .collect()
    }

    /// Each SELECT of the statement in rendering order, the statement's own last.
    pub fn selects(&self) -> impl Iterator<Item = &Self> {
        (self.relations.iter())
            .map(|relation| &relation.select)
            .chain([self])
    }

    /// The UNION ALL that the SELECT reads. SQLite writes a reader into each of its operands, if it
    /// joins or sorts the rows and computes nothing over several.
    fn union_all(&self) -> Option<&SQLiteSet> {
        self.set.as_ref().filter(|set| !set.compares())
    }

    /// What each operand of the set operation gives `column`, if it is one that this returns.
    fn given(&self, column: &SQLiteColumn) -> Vec<&SQLiteExpression> {
        (self.set.iter().filter(|_| column.input == 0))
            .flat_map(|set| {
                (set.operands.iter()).filter_map(|operand| set.given(operand, column.field))
            })
            .collect()
    }

    /// How many SELECTs the SQL has for this one.
    fn arms(&self) -> usize {
        self.grouping_sets.len().max(1)
    }

    /// The place in `group_by` of the key that the result `value` shows.
    fn key_place(&self, value: &SQLiteExpression) -> Option<usize> {
        let E::SQLiteColumn(column) = value else {
            return None;
        };
        self.key_at(column)
    }

    /// The place in `group_by` of the key that `column` shows. What an aggregate reads has another
    /// subject, also where it is the field of a key.
    fn key_at(&self, column: &SQLiteColumn) -> Option<usize> {
        // Two keys can be one column, and a set can have one of them.
        let place = |column: &SQLiteColumn| (column.input, column.field, column.subject);
        self.group_by.iter().position(
            |key| matches!(&key.value, E::SQLiteColumn(key) if place(key) == place(column)),
        )
    }

    /// Whether each row is a row of the inputs, with values computed from it alone.
    pub(super) fn row_wise(&self) -> bool {
        self.distinct.is_none() && self.unlimited()
    }

    /// Whether SQLite runs a test of its reader on the rows of the inputs.
    fn unlimited(&self) -> bool {
        self.limit.is_none() && self.per_row()
    }

    /// Whether a LIMIT can stop it in the order of a key before it reads most of its rows, if it
    /// tests none. One of more than `EARLY` rows seldom does.
    fn early(&self) -> bool {
        (self.limit.iter()).any(|limit| !matches!(limit.value, Count::Static(n) if n > EARLY))
    }

    /// The table keys that make the first ORDER BY column sufficient for a page
    /// ending in an inner lookup of one group. Return them in FROM order so the
    /// caller can check each against the statement's actual premises.
    #[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
    pub(super) fn page_keys(&self, int: impl Fn(&SQLiteColumn) -> bool) -> Option<Vec<usize>> {
        fn plain(node: &SQLiteExpression) -> bool {
            !matches!(
                node,
                E::SQLiteWindow(_)
                    | E::SQLiteExists(_)
                    | E::SQLiteRelationMembership(_)
                    | E::SQLiteRelationScalar(_)
            ) && !checks(node)
                && _children(node).iter().all(plain)
        }
        let [first, _, ..] = self.order_by.as_slice() else {
            return None;
        };
        if !self.early()
            || !matches!(self.limit.as_ref()?.value, Count::Static(_))
            || self.distinct.is_some()
            || wrapped(self)
            || !self.per_row()
            || self.joins.is_empty()
            || self
                .order_by
                .iter()
                .skip(1)
                .any(|key| !matches!(self.key(key), E::SQLiteColumn(c) if !c.converts()))
        {
            return None;
        }
        let E::SQLiteColumn(key) = self.key(first) else {
            return None;
        };
        let unique = |c: &SQLiteColumn| self.unique.contains(&(c.input, c.field));
        if key.input != 0 || !int(key) || !unique(key) {
            return None;
        }
        let mut keys = vec![usize::try_from(key.field).ok()?];
        for (alias, join) in (1..).zip(&self.joins) {
            let E::SQLiteComparison(test) = join.on.as_ref()? else {
                return None;
            };
            let (E::SQLiteColumn(a), E::SQLiteColumn(b)) = (&test.left, &test.right) else {
                return None;
            };
            let (from, other) = if a.input == 0 { (a, b) } else { (b, a) };
            if join.kind != "INNER"
                || test.operator != "="
                || from.input != 0
                || other.input != count(alias)
                || !int(from)
                || !int(other)
            {
                return None;
            }
            if alias < self.joins.len() {
                if !unique(other) {
                    return None;
                }
                keys.push(usize::try_from(other.field).ok()?);
                continue;
            }
            let (at, output) = self.relation_column(other)?;
            let group = &self.relations.get(at)?.select;
            if !group.reads.is_empty()
                || !group.joins.is_empty()
                || group.set.is_some()
                || !group.grouping_sets.is_empty()
                || group.group_by.len() != 1
                || group.key_place(&group.results.get(output)?.value) != Some(0)
                || !group.roots().iter().all(plain)
            {
                return None;
            }
        }
        self.roots().iter().all(plain).then_some(keys)
    }

    /// Whether the values of each of its rows come from one row of the inputs.
    pub(super) fn per_row(&self) -> bool {
        self.set.is_none()
            && self.group_by.is_empty()
            && self.qualify.is_none()
            && !self.results.iter().any(|result| aggregated(&result.value))
    }

    /// The relations that its FROM reads, or the operands of its set operation.
    fn below(&self) -> impl Iterator<Item = &usize> {
        (self.reads.iter())
            .filter(|(input, _)| self.set.is_some() || **input <= self.joins.len())
            .map(|(_, relation)| relation)
    }

    /// Whether SQLite can test values of several inputs in its rows: it joins, or reads a relation
    /// of `ast` that does and that SQLite does not compute by itself.
    fn joined(&self, ast: &Self) -> bool {
        !self.joins.is_empty()
            || (self.reads.values().map(|below| &ast.relations[*below]))
                .any(|below| !below.materialized && below.select.joined(ast))
    }

    /// Whether it groups, totals or compares every row of its one input. SQLite moves a term of the
    /// HAVING that reads no total into the WHERE, and stops early for a LIMIT in the order of a key.
    fn groups_all(&self) -> bool {
        fn filters(node: &SQLiteExpression) -> bool {
            match node {
                E::SQLiteLogical(n) if n.operator == "AND" => filters(&n.left) || filters(&n.right),
                _ => !totals(node),
            }
        }
        self.joins.is_empty()
            && self.nested.is_empty()
            && self.r#where.is_none()
            && !self.having.iter().any(filters)
            && (self.limit.is_none() || self.order_by.iter().any(|key| totals(&key.value)))
            && (!self.group_by.is_empty()
                || self.distinct.is_some()
                || self.results.iter().any(|result| totals(&result.value)))
    }

    /// The columns that its tests read, by input and field. SQLite can run them before the tests of
    /// a relation that it takes in, and computes its outputs only for the rows that pass both.
    fn tested(&self) -> BTreeSet<(i64, i64)> {
        let mut open: Vec<_> = (self.r#where.iter().chain(&self.having).cloned())
            .chain(self.joins.iter().filter_map(|join| join.on.clone()))
            .chain(
                (self.joins.iter().flat_map(|join| &join.latest))
                    .flat_map(|test| [&test.earlier, &test.joined])
                    .map(|column| E::SQLiteColumn(column.clone())),
            )
            .collect();
        let mut nodes = self.roots();
        while let Some(node) = nodes.pop() {
            let below = _children(&node);
            if matches!(
                node,
                E::SQLiteExists(_) | E::SQLiteRelationMembership(_) | E::SQLiteRelationScalar(_)
            ) {
                open.extend(below.iter().cloned());
            }
            nodes.extend(below);
        }
        let mut found = BTreeSet::new();
        while let Some(node) = open.pop() {
            match &node {
                E::SQLiteColumn(column) => {
                    found.insert((column.input, column.field));
                }
                _ => open.extend(_children(&node)),
            }
        }
        found
    }

    /// The columns of its one input that the SELECT reads for each row.
    fn always(&self) -> BTreeSet<i64> {
        // SQLite runs every aggregate of a group, whatever branch of an output reads it.
        let mut nodes = self.roots();
        let mut open = nodes.clone();
        while let Some(node) = nodes.pop() {
            nodes.extend(_children(&node));
            if matches!(node, E::SQLiteAggregate(_)) {
                open.push(node);
            }
        }
        let mut found = BTreeSet::new();
        while let Some(node) = open.pop() {
            if let E::SQLiteColumn(column) = &node {
                found.insert(column.field);
            }
            open.extend(run(&node));
        }
        found
    }

    /// Whether an aggregate reads one of `columns`, those of its one input, that holds a test.
    fn totals_test(&self, columns: &[Cost]) -> bool {
        let mut open: Vec<_> = self.roots().into_iter().map(|root| (root, false)).collect();
        while let Some((node, inside)) = open.pop() {
            if let E::SQLiteColumn(column) = &node
                && inside
                && columns[index(column.field, columns.len())].finds
            {
                return true;
            }
            let inside = inside || matches!(node, E::SQLiteAggregate(_));
            open.extend(_children(&node).into_iter().map(|child| (child, inside)));
        }
        false
    }

    /// Whether a term of the HAVING over the group keys alone holds a check. SQLite would move the
    /// term into the WHERE, where it can run on a row that another term leaves out.
    fn held(&self) -> bool {
        fn moves(node: &SQLiteExpression) -> bool {
            match node {
                E::SQLiteLogical(n) if n.operator == "AND" && !checked(&n.right) => moves(&n.left),
                _ => checked(node) && !aggregated(node),
            }
        }
        !self.group_by.is_empty() && self.having.iter().any(moves)
    }

    /// Whether an asof JOIN reads the input `alias` more than once: it reads each input before
    /// its own four times.
    fn read_again(&self, alias: usize) -> bool {
        self.joins.iter().skip(alias).any(|join| join.asof())
    }

    /// The inputs of one row that its asof JOIN adds (`latest_rows::asof_rows`).
    fn asof_rows(&self) -> usize {
        let asof = self.joins.iter().position(|join| join.asof());
        asof.map_or(0, |at| 1 + usize::from(at + 1 < self.joins.len()))
    }

    /// The fields of the asof JOIN `join` at `alias` that the SELECT reads, its tests included.
    fn joined_fields(&self, alias: usize, join: &SQLiteJoin) -> BTreeSet<i64> {
        let mut fields: BTreeSet<_> = join.latest.iter().map(|test| test.joined.field).collect();
        let mut open = self.roots();
        while let Some(node) = open.pop() {
            match &node {
                E::SQLiteColumn(column) if column.input == count(alias) => {
                    fields.insert(column.field);
                }
                _ => open.extend(_children(&node)),
            }
        }
        fields
    }

    /// The results that a `first` or a `last` picks, each with the column of its ranks, whose name
    /// cannot shadow a physical column under SQLite's ASCII case folding.
    fn picks(&self) -> BTreeMap<usize, (&Arc<SQLiteAggregate>, String)> {
        let results = self.results.iter().enumerate();
        let picks = results.filter_map(|(i, result)| {
            let E::SQLiteAggregate(n) = &result.value else {
                return None;
            };
            if !matches!(n.function.as_str(), "first" | "last") {
                return None;
            }
            let mut name = format!("__pietto_rank_{i}");
            while self.columns.iter().any(|c| c.eq_ignore_ascii_case(&name)) {
                name.push('_');
            }
            Some((i, (n, quoted(&name))))
        });
        picks.collect()
    }

    /// The fields of the FROM table that the clauses around the ranked rows of `first` and
    /// `last` name. WHERE and the ranking's own keys stand inside, with the table.
    fn outer_fields(&self) -> BTreeSet<i64> {
        let keys = self.group_by.iter().chain(&self.order_by);
        let mut open: Vec<SQLiteExpression> = (self.results.iter())
            .map(|result| result.value.clone())
            .chain(self.having.clone())
            .chain(keys.map(|key| key.value.clone()))
            .collect();
        let mut fields = BTreeSet::new();
        while let Some(node) = open.pop() {
            match &node {
                E::SQLiteColumn(column) => {
                    if column.input == 0 {
                        fields.insert(column.field);
                    }
                }
                _ => open.extend(outer_children(&node)),
            }
        }
        fields
    }

    /// The relation of the statement and its column that `column` reads; None for one of a table.
    pub(super) fn relation_column(&self, column: &SQLiteColumn) -> Option<(usize, usize)> {
        let relation = self.reads.get(&usize::try_from(column.input).ok()?)?;
        Some((*relation, usize::try_from(column.field).ok()?))
    }

    /// Whether the result at `position` is only a result: no `order by` key and no `qualify`
    /// reads it.
    fn shown(&self, position: usize) -> bool {
        self.qualify.as_ref().is_none_or(|q| q.position != position) && !self.ordered(position)
    }

    /// The `order by` keys of a `distinct` over rows that [move NULL](SQLiteKey::moves_null), each
    /// with the output that is the same column. Not one whose output computes the value to show or to
    /// compare: SQLite reads no index in the order of that one.
    fn null_keys(&self) -> impl Iterator<Item = (usize, Option<usize>)> {
        (self.order_by.iter().enumerate())
            .filter(|(_, key)| self.per_row() && key.moves_null())
            .filter_map(|(position, key)| {
                let E::SQLiteColumn(key) = &key.value else {
                    return Some((position, None));
                };
                let output = (self.results.iter()).position(|result| {
                    matches!(&result.value,
                        E::SQLiteColumn(own) if (own.input, own.field) == (key.input, key.field))
                })?;
                let result = &self.results[output];
                let plain = result.decimal.is_none() && !self.float_picks.contains(&result.subject);
                plain.then_some((position, Some(output)))
            })
    }

    /// Whether an `order by` key reads the result at `position`.
    fn ordered(&self, position: usize) -> bool {
        self.order_by.iter().any(|key| {
            matches!(&key.value, E::SQLiteLiteral(place) if matches!(&place.value,
                LiteralValue::Int(n) if n.decimal_unlimited() == (position + 1).to_string()))
        })
    }

    /// The value of a key, also of an `order by` key that names the place of an output.
    fn key<'b>(&'b self, key: &'b Arc<SQLiteKey>) -> &'b SQLiteExpression {
        let own = self.order_by.iter().any(|own| Arc::ptr_eq(own, key));
        let place = match &key.value {
            E::SQLiteLiteral(place) if own => match &place.value {
                LiteralValue::Int(place) => place.decimal_unlimited().parse::<usize>().ok(),
                _ => None,
            },
            _ => None,
        };
        (place.and_then(|place| self.results.get(place.checked_sub(1)?)))
            .map_or(&key.value, |result| &result.value)
    }

    /// The expression roots in rendering order: results, ONs, WHERE, HAVING, keys, a LIMIT that
    /// a parameter gives.
    pub(super) fn roots(&self) -> Vec<SQLiteExpression> {
        self.roots_with(&self.having)
    }

    fn roots_with(&self, having: &Option<SQLiteExpression>) -> Vec<SQLiteExpression> {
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
            .chain(having.clone())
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

/// The children of `node` but for the order keys of a `first` or a `last`, which only the ranking
/// inside its SELECT reads.
fn outer_children(node: &SQLiteExpression) -> Vec<SQLiteExpression> {
    match node {
        E::SQLiteAggregate(n) if matches!(n.function.as_str(), "first" | "last") => {
            n.arguments().cloned().collect()
        }
        _ => _children(node),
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
        E::SQLiteScaled(n) => vec![n.operand.clone()],
        E::SQLiteDecimal(n) => n.operands.clone(),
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
        E::SQLiteExists(n) => n.predicate.iter().cloned().collect(),
        E::SQLiteRelationMembership(n) => {
            vec![n.value.clone(), E::SQLiteColumn(n.column.clone())]
        }
        E::SQLiteRelationScalar(n) => vec![E::SQLiteColumn(n.column.clone())],
        _ => vec![],
    }
}

/// The parts of `node` that SQLite runs whenever it runs `node`: not a branch, and not what stands
/// behind a test that can decide alone.
fn run(node: &SQLiteExpression) -> Vec<SQLiteExpression> {
    let mut parts = _children(node);
    let first = match node {
        E::SQLiteAggregate(n) => match (n.function.as_str(), &n.second_argument) {
            ("filtered_sum" | "filtered_split_sum", Some(filter)) => return vec![filter.clone()],
            // The first NULL field leaves the row out.
            ("count_distinct", Some(_)) => 0,
            _ => parts.len(),
        },
        E::SQLiteLogical(_) | E::SQLiteMembership(_) => 1,
        E::SQLiteBetween(_) => 2,
        E::SQLiteScalar(n) if matches!(n.function.as_str(), "conditional" | "coalesce") => 1,
        _ => parts.len(),
    };
    parts.truncate(first);
    parts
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

/// The nodes of the statement and its depth, with one level for each relation that a relation or
/// the statement is nested in.
#[must_use]
pub fn size(ast: &SQLiteSelect) -> (i64, i64) {
    let mut levels: Vec<i64> = Vec::new();
    let (mut nodes, mut depth) = (count(ast.relations.len()), 0);
    for select in ast.selects() {
        let level = nesting(select.reads.values().copied(), &levels);
        let (own, deep) = select_size(select);
        nodes += own;
        depth = depth.max(level + deep);
        levels.push(level);
    }
    (nodes, depth)
}

/// The levels of relations below a SELECT that reads `relations`, where `levels` holds theirs.
pub(super) fn nesting(relations: impl Iterator<Item = usize>, levels: &[i64]) -> i64 {
    relations
        .map(|n| levels.get(n).map_or(1, |level| level + 1))
        .max()
        .unwrap_or(0)
}

fn count(n: usize) -> i64 {
    i64::try_from(n).expect("a node count")
}

/// py: `_project/project_sqlite_sql.py:277`
fn select_size(ast: &SQLiteSelect) -> (i64, i64) {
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
    // An asof JOIN counts as the plan's `on`, whatever form writes it: its n tests AND NOT
    // ANY of n + 1 tests.
    for join in ast.joins.iter().filter(|join| join.asof()) {
        nodes += 5 + 8 * count(join.latest.len());
        depth = depth.max(5 + count(join.latest.len()));
    }
    nodes += ast
        .set
        .iter()
        .map(|set| count(set.operands.len()))
        .sum::<i64>();
    let operands = ast.set.iter().flat_map(SQLiteSet::values).cloned();
    let having = ast.planned_having.as_ref().unwrap_or(&ast.having);
    let (expressions, deepest) =
        expression_size(ast.roots_with(having).into_iter().chain(operands));
    (
        (nodes + expressions).saturating_mul(count(ast.arms())),
        depth.max(deepest),
    )
}

/// The nodes of the expressions and the levels of the deepest.
fn expression_size(roots: impl IntoIterator<Item = SQLiteExpression>) -> (i64, i64) {
    let (mut nodes, mut depth) = (0, 0);
    let mut pending: Vec<(SQLiteExpression, i64)> =
        roots.into_iter().map(|root| (root, 1)).collect();
    while let Some((mut node, mut level)) = pending.pop() {
        loop {
            node = match &node {
                E::SQLiteScaled(n) => {
                    level += scaled_levels(n.power.into(), n.limit.is_some());
                    n.operand.clone()
                }
                E::SQLiteDecimal(n) if !n.counted && !n.operands.is_empty() => {
                    level += n.recipe.levels();
                    n.operands[0].clone()
                }
                _ => break,
            };
        }
        nodes += 1;
        depth = depth.max(level);
        let below = level
            + match &node {
                E::SQLiteScalar(n) => levels(Some(&n.function)),
                E::SQLiteDecimal(n) => n.recipe.levels(),
                E::SQLiteLogical(n) if checked(&n.right) => GUARDED as i64,
                E::SQLiteBetween(n) if checked(&n.upper) => GUARDED as i64,
                _ => 1,
            };
        pending.extend(_children(&node).into_iter().map(|child| (child, below)));
    }
    (nodes, depth)
}

/// How often a checked value or a `Float` total repeats what it reads, at most.
const REPEATS: i64 = 8;
/// The same for the text of a `Decimal` total, which reads its two halves.
const DECIMAL_READS: i64 = 32;
/// The nodes of a recipe, about.
const RECIPE: i64 = 150;
/// The nodes and levels up to which SQLite may write a relation into its reader.
const INLINED: i64 = 32_768;
const INLINED_DEPTH: i64 = 500;
/// The nodes above which a SELECT that groups all rows of a relation takes longer with the values
/// of the relation written into each total than with a relation computed once.
const REPEATED: i64 = 800;
/// The tables of a relation up to which SQLite joins them in the same order with that rule and
/// without it. For seven, 3.53 took an order up to 34 times as slow for the relation alone, where a
/// repeated value costs up to 3 times.
const ORDERED: i64 = 6;
/// The tests that ANDs and ORs may join again where SQLite writes a relation into its reader. It
/// combines each two equal ones of the sides of an OR, and with 90 of them 3.53 takes gigabytes
/// before it runs.
const TESTS: i64 = 40;
/// SQLite joins at most 64 tables, with those of the relations that it takes in.
const JOINED: i64 = 64;

/// What an expression costs where SQLite writes a relation into its reader: the nodes with and
/// without the repeats of a checked value, the depth, whether it holds a check, and whether an
/// `any(...)` in it finds its rows by a value of the row.
#[derive(Clone, Copy)]
struct Cost {
    plain: i64,
    written: i64,
    depth: i64,
    checks: bool,
    finds: bool,
    /// The tests that its ANDs and ORs join, those of the columns that they read, and the most of
    /// one such column.
    tests: [i64; 3],
}

impl Cost {
    const COLUMN: Self = Self {
        plain: 1,
        written: 1,
        depth: 1,
        checks: false,
        finds: false,
        tests: [1, 0, 0],
    };

    /// As in `CAST(REPLACE(x, '.', '') AS INTEGER)`.
    const CONVERTED: Self = Self {
        plain: 5,
        written: 5,
        depth: 3,
        checks: false,
        finds: false,
        tests: [1, 0, 0],
    };

    /// What costs at least as much as both.
    fn most(self, other: Self) -> Self {
        let mut tests = self.tests;
        for (own, more) in tests.iter_mut().zip(other.tests) {
            *own = (*own).max(more);
        }
        Self {
            plain: self.plain.max(other.plain),
            written: self.written.max(other.written),
            depth: self.depth.max(other.depth),
            checks: self.checks || other.checks,
            finds: self.finds || other.finds,
            tests,
        }
    }

    fn sum(costs: impl IntoIterator<Item = Self>) -> Self {
        let none = Self {
            plain: 0,
            written: 0,
            depth: 0,
            checks: false,
            finds: false,
            tests: [0; 3],
        };
        costs.into_iter().fold(none, |a, b| Self {
            plain: a.plain.saturating_add(b.plain),
            written: a.written.saturating_add(b.written),
            depth: a.depth.max(b.depth),
            checks: a.checks || b.checks,
            finds: a.finds || b.finds,
            tests: [
                a.tests[0].saturating_add(b.tests[0]),
                a.tests[1].saturating_add(b.tests[1]),
                a.tests[2].max(b.tests[2]),
            ],
        })
    }

    fn of(node: &SQLiteExpression, column: &dyn Fn(&SQLiteColumn) -> Self) -> Self {
        if let E::SQLiteColumn(n) = node {
            // A column of a relation is the expression that it names there.
            let [tests, ..] = column(n).tests;
            let read = if tests > 1 { tests } else { 0 };
            return Self {
                plain: column(n).written,
                tests: [tests, read, read],
                ..column(n)
            };
        }
        let children: Vec<_> = (_children(node).iter())
            .map(|child| Self::of(child, column))
            .collect();
        let below = Self::sum(children.iter().copied());
        // A call that stands over its operands ([`staged`]) computes each once.
        let staged = writes_again(node, &|read| !read.converts() && column(read).plain > 1);
        let written = match staged {
            true => vec![Self::COLUMN; children.len()],
            false => children,
        };
        // Some calls write one operand several times.
        let read = match node {
            E::SQLiteScalar(n) => match n.function.as_str() {
                "lpad" => Some(vec![0, 0, 1, 2]),
                "replace_null" => Some(vec![0, 1, 2, 2]),
                name => time_form(name, &n.arguments, false)
                    .map(|(reads, _)| reads.iter().map(|(_, at)| *at).collect()),
            },
            _ => None,
        }
        .map(|reads| Self::sum(reads.iter().filter_map(|at| written.get(*at)).copied()));
        if let E::SQLiteDecimal(n) = node {
            // Each read of an aggregate computes its argument again.
            let plain =
                (below.plain.saturating_mul(count(n.recipe.reads().len()))).saturating_add(RECIPE);
            return Self {
                plain,
                written: plain.saturating_add(below.written),
                depth: below.depth + n.recipe.levels(),
                checks: below.checks || n.recipe.fails(),
                finds: below.finds,
                tests: Self::COLUMN.tests,
            };
        }
        let own = checked(node);
        // Charge a repeat before a last operand to which a column brings a check, also
        // where a nested guard can use a list instead.
        let guard = !own
            && matches!(node, E::SQLiteLogical(_) | E::SQLiteBetween(_))
            && written.last().is_some_and(|last| last.checks);
        let repeats = if guard {
            below.plain
        } else if own || matches!(node, E::SQLiteAggregate(_) | E::SQLiteWindow(_)) {
            REPEATS.saturating_mul(Self::sum(written).plain)
        } else {
            read.map_or(0, |read| read.plain)
        };
        let once = if staged { below.plain } else { 0 };
        Self {
            plain: (read.unwrap_or(below).plain.saturating_add(once)).saturating_add(1),
            written: below.written.saturating_add(repeats).saturating_add(1),
            depth: below.depth
                + 3 * i64::from(staged)
                + match node {
                    E::SQLiteScalar(n) => levels(Some(&n.function)),
                    _ if guard => GUARDED as i64 + 1,
                    _ => 1,
                },
            checks: own || below.checks,
            finds: below.finds || matches!(node, E::SQLiteExists(n) if finds(n)),
            tests: match node {
                E::SQLiteLogical(_) => below.tests,
                _ => Self::COLUMN.tests,
            },
        }
    }
}

/// The relations that the statement reads more than once.
fn shared(ast: &SQLiteSelect) -> Vec<bool> {
    let mut times = vec![0; ast.relations.len()];
    for select in ast.selects() {
        for (alias, relation) in &select.reads {
            times[*relation] += select.arms() + usize::from(select.read_again(*alias));
        }
    }
    times.into_iter().map(|times| times > 1).collect()
}

/// The relations that SQLite must compute once, before anything reads them. It otherwise writes a
/// relation into its reader, or runs it again for each row that an `EXISTS` tests.
fn fences(ast: &SQLiteSelect) -> Vec<bool> {
    /// What a reader gets that takes the relation in.
    struct Inlined {
        columns: Vec<Cost>,
        /// Its clauses, which SQLite joins to those of the reader by ANDs, and their number.
        clauses: (Cost, i64),
        tables: i64,
        /// The SELECTs of its UNION ALL, into each of which SQLite writes a reader.
        arms: i64,
        /// Each of its rows is a row of its inputs, so SQLite can write it into a reader that
        /// groups them.
        row_wise: bool,
        /// Its rows need more than one pass over one table.
        work: bool,
        /// How SQLite reads the relations that it joins, which it would pair with those of the
        /// reader. As if one groups where its FROM input is found by a value that no index holds,
        /// so that SQLite can start from it alone, and where it holds an asof JOIN, before which
        /// SQLite would put the other inputs of the reader, and pair them with the earlier rows.
        pairs: Rows,
        /// It leaves out rows for which a reader's check could fail.
        drops: bool,
        /// An `EXISTS` of one of its values finds the rows of a relation by a value of the row.
        tests: bool,
        /// A set operation of few rows: its operands are literal rows, one total or up to [`EARLY`]
        /// rows each. One is enough for an INTERSECT.
        small: bool,
    }
    let mut fenced = shared(ast);
    let expected = expected(ast, &fenced);
    let Expected {
        rows,
        few,
        narrow,
        origins,
    } = &expected;
    let mut below: Vec<Inlined> = Vec::new();
    for (at, select) in ast.selects().enumerate() {
        let outer = 1 + select.joins.len();
        let reads = || {
            (select.reads.iter())
                .filter_map(|(alias, n)| below.get(*n).map(|relation| (*alias, *n, relation)))
        };
        let costs = |fenced: &[bool], nodes: &[SQLiteExpression]| -> Vec<Cost> {
            let column = |column: &SQLiteColumn| {
                usize::try_from(column.input)
                    .ok()
                    .and_then(|alias| select.reads.get(&alias))
                    .filter(|n| !fenced[**n])
                    .and_then(|n| {
                        below
                            .get(*n)?
                            .columns
                            .get(usize::try_from(column.field).ok()?)
                    })
                    .copied()
                    .unwrap_or(if column.converts() {
                        Cost::CONVERTED
                    } else {
                        Cost::COLUMN
                    })
            };
            nodes.iter().map(|node| Cost::of(node, &column)).collect()
        };
        if !select.grouping_sets.is_empty() {
            // Computed once, a relation that the grouping sets alone read would run its checks also
            // for a row that an aggregate leaves out.
            let always = select.always();
            for (_, n, relation) in reads() {
                let readers = ast.selects().flat_map(|select| select.reads.values());
                fenced[n] &= readers.filter(|read| **read == n).count() > 1
                    || ((0..).zip(&relation.columns))
                        .all(|(at, column)| !column.checks || always.contains(&at));
            }
        }
        // SQLite may run a test of the reader before one that the relation makes.
        let on = select.joins.iter().filter_map(|join| join.on.as_ref());
        let own = select.r#where.iter().chain(on).any(checked)
            || (!select.nested.is_empty() && select.roots().iter().any(checked));
        let tested = select.tested();
        // The inputs that an EXISTS tests for each row, and by which columns it finds their rows.
        // A subquery that reads nothing of its row runs once.
        let mut repeated = BTreeMap::new();
        let mut pending = select.roots();
        while let Some(node) = pending.pop() {
            if let E::SQLiteExists(n) = &node
                && n.predicate.is_some()
            {
                repeated.insert(n.input, finds(n));
            }
            pending.extend(_children(&node));
        }
        let narrow = &narrow[at];
        if !select.joins.is_empty() {
            let taken = taken(&ast.relations, &fenced);
            for (n, _) in Order::of(ast, &taken, &expected, at).elsewhere() {
                // Computed once it would run its checks also for a row that the reader leaves out.
                fenced[n] |= !below[n].columns.iter().any(|column| column.checks);
            }
        }
        let taken = taken(&ast.relations, &fenced);
        let behind = if select.joins.is_empty() {
            Vec::new()
        } else {
            let steps = ast.selects().map(authored).collect();
            let mut order = Order::with(ast, &taken, &expected, at, steps);
            order.walk(at, true);
            order.written.behind
        };
        // SQLite adds the first of the `parts` to the HAVING of the groups, behind their own tests
        // but for one with a subquery, where it reads an aggregate. So it does through a SELECT
        // that computes with their values ([`test_groups`]).
        let last = |alias: usize, mut n: usize| {
            let alone = select.alone && alias == 0;
            let Some(tests) = select.r#where.as_ref().filter(|_| alone) else {
                return false;
            };
            let [mut taken, _] = parts(tests, ast, n);
            loop {
                let from = &ast.relations[n].select;
                let read: Reads = taken.into_iter().flat_map(columns).collect();
                let read = read.into_iter().filter(|(input, _)| *input == 0);
                taken = read
                    .map(|(_, at)| &from.results[index(at, from.results.len())].value)
                    .collect();
                match from.reads.get(&0) {
                    Some(below) if from.group_by.is_empty() => n = *below,
                    _ => {
                        let own = from
                            .having
                            .iter()
                            .any(|own| subquery(own, &|column| recomputed(ast, from, column)));
                        return !own && taken.into_iter().any(totals);
                    }
                }
            }
        };
        for (alias, n, relation) in reads() {
            let checks = own
                || ((0..).zip(&relation.columns))
                    .any(|(at, column)| column.checks && tested.contains(&(count(alias), at)));
            // No index holds the values that a relation computes for each row, until SQLite
            // computes the relation by itself.
            let computed = |(column, _): &(&SQLiteColumn, &SQLiteExpression)| {
                let column = usize::try_from(column.field).map(|at| relation.columns.get(at));
                matches!(column, Ok(Some(cost)) if cost.plain > 1)
            };
            // SQLite indexes no relation for a RIGHT or FULL JOIN.
            let join = (alias.checked_sub(1).and_then(|at| select.joins.get(at)))
                .filter(|join| join.kind == "LEFT" || narrow.contains(&alias));
            let joined = (join.and_then(|join| join.on.as_ref()))
                .map_or_else(Vec::new, |on| sought(on, count(alias)));
            // Where a test compares two calculations no index finds the rows of either input, so
            // SQLite has to start from the other one, unless the same `on` finds a row of one of them
            // by its key. In the statement's own SELECT a test with nothing beside it runs for each
            // row of the relation, and so does the check in the column that it reads. A reader could
            // leave out rows of any other SELECT, before SQLite runs the test.
            let union = ast.relations[n].select.union_all().is_some();
            let by_key = |input: usize, on| {
                (sought(on, count(input)).into_iter())
                    .any(|(own, _)| keyed(ast, &fenced, select, own))
            };
            let started: Vec<_> = (narrow.iter())
                .filter_map(|joined| Some((*joined, select.joins[*joined - 1].on.as_ref()?)))
                .filter(|(joined, on)| !by_key(alias, on) && !by_key(*joined, on))
                .flat_map(|(_, on)| sought(on, count(alias)))
                .filter(|(_, value)| union || matches!(value, E::SQLiteDecimal(_)))
                .filter(|(own, value)| {
                    let own = E::SQLiteColumn(Arc::new((*own).clone()));
                    calculated(ast, &fenced, select, &own)
                        && calculated(ast, &fenced, select, value)
                })
                .collect();
            let every = at == ast.relations.len()
                && select.r#where.is_none()
                && matches!(&select.joins[..], [join] if !matches!(join.on, Some(E::SQLiteLogical(_))));
            let runs = |field: i64| every && started.iter().any(|(own, _)| own.field == field);
            let starts = !started.is_empty()
                && ((0..).zip(&relation.columns)).all(|(at, column)| !column.checks || runs(at));
            let fixed = behind.get(at).is_some_and(|behind| behind.contains(&alias));
            let late = |(column, _): &(&SQLiteColumn, &SQLiteExpression)| {
                late(
                    &ast.relations,
                    &taken,
                    &behind,
                    select,
                    column,
                    false,
                    fixed,
                )
            };
            let beside = few[at].iter().any(|other| *other != alias);
            // In the first operand of a UNION ALL that it writes into the reader, SQLite forgets
            // that the JOIN is a CROSS JOIN. Computed once it would run its checks also for a row
            // that the reader leaves out.
            let guarded = relation.columns.iter().any(|column| column.checks);
            let mut first = (fixed && !guarded).then_some(n);
            let mut forgets = false;
            while let Some(at) = first.filter(|at| taken[*at]) {
                let select = &ast.relations[at].select;
                forgets |= select.union_all().is_some();
                first = select.reads.get(&0).copied();
            }
            // SQLite may read such a set for each row of another input, and then computes it again.
            let small = relation.small && !guarded && !select.joins.is_empty();
            let again = forgets
                || small
                || (repeated.get(&count(alias))).is_some_and(|sought| relation.work || *sought)
                || starts
                || joined.iter().any(computed)
                || (!joined.is_empty() && joined.iter().all(late) && narrow.contains(&alias))
                || match relation.pairs {
                    Rows::Joined => false,
                    Rows::Whole => beside,
                    Rows::Few => !select.joins.is_empty(),
                };
            fenced[n] |= (relation.drops && checks && !last(alias, n)) || again;
        }
        let tables = |fenced: &[bool]| {
            if select.set.is_some() {
                let taken = reads().filter(|(_, n, _)| !fenced[*n]);
                return taken.map(|(_, _, below)| below.tables).max().unwrap_or(1);
            }
            count(outer + select.nested.len() + select.asof_rows())
                + (reads().filter(|(_, n, _)| !fenced[*n]))
                    .map(|(_, _, relation)| relation.tables - 1)
                    .sum::<i64>()
        };
        let roots = select.roots();
        let (values, rest) = roots.split_at(select.results.len());
        // A column of a set operation costs what the most costly operand gives it.
        let outputs = |fenced: &[bool]| match &select.set {
            None => costs(fenced, values),
            Some(set) => {
                let operands: Vec<_> = (set.operands.iter())
                    .map(|operand| costs(fenced, &operand.values))
                    .collect();
                let field = |value: &SQLiteExpression| match value {
                    E::SQLiteColumn(column) => {
                        (set.columns.iter()).position(|own| count(own.position) == column.field)
                    }
                    _ => None,
                };
                let most = |at: usize| {
                    (operands.iter().filter_map(|costs| costs.get(at).copied()))
                        .fold(Cost::COLUMN, Cost::most)
                };
                (values.iter())
                    .map(|value| field(value).map_or(Cost::COLUMN, most))
                    .collect()
            }
        };
        let written = |mut costs: Vec<Cost>| {
            for (cost, result) in costs.iter_mut().zip(&select.results) {
                if result.decimal.is_some() {
                    cost.written = (cost.plain.saturating_mul(DECIMAL_READS)).max(cost.written);
                }
            }
            costs
        };
        // A relation that SQLite computes once runs its checks for each row, also for one that a
        // test of the reader leaves out.
        let runs = |relation: &Inlined| {
            let always = select.always();
            (0..)
                .zip(&relation.columns)
                .all(|(at, cost)| !cost.checks || always.contains(&at))
        };
        if let Some((_, n, relation)) = reads().next()
            && relation.row_wise
            && runs(relation)
        {
            let nodes = |fenced: &[bool]| Cost::sum(costs(fenced, &roots)).written;
            let mut once = fenced.clone();
            once[n] = true;
            // SQLite builds no index for a test that an aggregate runs. With a LIMIT or a HAVING
            // it can leave out rows, whose checks would run.
            let every = select.groups_all();
            let alone = select.inputs().len() == 1 && select.r#where.is_none();
            let checks = || relation.columns.iter().any(|column| column.checks);
            fenced[n] |= (relation.tests && alone && (every || !checks()))
                && select.totals_test(&relation.columns)
                || every && relation.tables <= ORDERED && nodes(&fenced) - nodes(&once) > REPEATED;
        }
        // A limit of SQLite like those below, so also for a relation whose checks the reader guards.
        let again = |cost: &Cost| cost.tests[1] - cost.tests[2] > TESTS;
        if costs(&fenced, &roots).iter().any(again) {
            for (_, n, relation) in reads() {
                fenced[n] |= relation.columns.iter().any(|column| column.tests[0] > 1);
            }
        }
        let clauses = |fenced: &[bool]| {
            let taken = reads().filter(|(_, n, _)| !fenced[*n]);
            let own = (Cost::sum(costs(fenced, rest)), count(rest.len()));
            taken.fold(own, |(all, n), (_, _, relation)| {
                let (more, ands) = relation.clauses;
                (Cost::sum([all, more]), n + ands)
            })
        };
        let (tests, ands) = clauses(&fenced);
        let values_costs = written(outputs(&fenced));
        let all = Cost::sum(values_costs.into_iter().chain([tests]));
        let depth = all.depth.max(tests.depth + ands);
        // SQLite may still take in a value whose check the reader guards. The count is high, since
        // it repeats what each operation over a checked value reads.
        let every = outer == 1
            && select.nested.is_empty()
            && select.r#where.is_none()
            && select.limit.is_none();
        let guards = reads().any(|(_, n, relation)| {
            !fenced[n]
                && relation.columns.iter().any(|column| column.checks)
                && !(every && runs(relation))
        });
        let most = if guards { INLINED * REPEATS } else { INLINED };
        let arms = |fenced: &[bool]| {
            let taken = reads()
                .filter(|(_, n, _)| !fenced[*n])
                .map(|(_, _, below)| below.arms);
            match &select.set {
                None => taken.fold(count(select.arms()), i64::saturating_mul),
                Some(set) if set.compares() => 1,
                Some(set) => count(set.operands.len()) + taken.map(|arms| arms - 1).sum::<i64>(),
            }
        };
        let repeats = if select.set.is_none() {
            arms(&fenced)
        } else {
            1
        };
        if all.written.saturating_mul(repeats) > most
            || depth > INLINED_DEPTH
            || tables(&fenced) > JOINED
        {
            for (_, n, _) in reads() {
                fenced[n] = true;
            }
        }
        let inherited = |f: &dyn Fn(&Inlined) -> bool| {
            reads().any(|(_, n, relation)| !fenced[n] && f(relation))
        };
        let inlined = Inlined {
            columns: outputs(&fenced),
            clauses: clauses(&fenced),
            tables: tables(&fenced),
            arms: arms(&fenced),
            row_wise: select.row_wise(),
            work: !select.row_wise()
                || !select.joins.is_empty()
                || !select.nested.is_empty()
                || inherited(&|relation| relation.work),
            pairs: if select.union_all().is_some() {
                // SQLite writes each operand into the reader, with its JOINs.
                (reads().filter(|(_, n, _)| !fenced[*n]))
                    .map(|(_, _, relation)| {
                        let guarded = relation.columns.iter().any(|column| column.checks);
                        match relation.tables {
                            2.. if !guarded => relation.pairs.max(Rows::Whole),
                            _ => relation.pairs,
                        }
                    })
                    .fold(Rows::Joined, Ord::max)
            } else if !select.row_wise() {
                Rows::Joined
            } else if select.joins.iter().any(|join| join.asof())
                || (!select.joins.is_empty() && unindexed(origins, select, 0))
            {
                Rows::Few
            } else {
                let own = (select.reads.range(..=select.joins.len()))
                    .filter(|_| !select.joins.is_empty())
                    .map(|(_, relation)| rows[*relation]);
                let taken = reads().filter(|(_, n, _)| !fenced[*n]);
                own.chain(taken.map(|(_, _, relation)| relation.pairs))
                    .fold(Rows::Joined, Ord::max)
            },
            drops: select.r#where.is_some()
                || select.having.is_some()
                || select.qualify.is_some()
                || select.limit.is_some()
                || !select.joins.is_empty()
                || (select.set.iter()).any(|set| set.operation != SetOperationKind::Union)
                || inherited(&|relation| relation.drops),
            tests: (reads()).any(|(alias, ..)| repeated.get(&count(alias)) == Some(&true))
                || inherited(&|relation| relation.tests),
            small: match &select.set {
                Some(set) => {
                    let few = |at: &usize| below[*at].small || limited(&ast.relations[*at].select);
                    let few = |alias| {
                        select.values.contains_key(&alias)
                            || select.reads.get(&alias).is_some_and(few)
                    };
                    let mut operands = 1..=set.operands.len();
                    match set.operation {
                        SetOperationKind::Intersect => operands.any(few),
                        _ => operands.all(few),
                    }
                }
                None => {
                    select.row_wise()
                        && select.joins.is_empty()
                        && (select.reads.get(&0)).is_some_and(|at| below[*at].small)
                }
            },
        };
        below.push(inlined);
    }
    fenced
}

/// Whether SQLite has a calculation in the place of `value`, which `select` reads, once it has
/// written the relations below into the SELECT. An index holds only a column.
fn calculated(
    ast: &SQLiteSelect,
    fenced: &[bool],
    select: &SQLiteSelect,
    value: &SQLiteExpression,
) -> bool {
    let E::SQLiteColumn(column) = value else {
        return true;
    };
    if column.converts() {
        return true;
    }
    let Some((at, field)) = select
        .relation_column(column)
        .filter(|(at, _)| !fenced[*at])
    else {
        return false;
    };
    let below = &ast.relations[at].select;
    let value = &below.results[field].value;
    match value {
        E::SQLiteColumn(own) if below.union_all().is_some() => {
            (below.given(own).into_iter()).any(|value| calculated(ast, fenced, below, value))
        }
        _ => below.row_wise() && calculated(ast, fenced, below, value),
    }
}

/// Whether at most one row of a table, or of each operand of a UNION ALL, holds a value of `column`,
/// which `select` reads: a unique field of the table, also through relations that SQLite writes
/// into the SELECT.
fn keyed(
    ast: &SQLiteSelect,
    fenced: &[bool],
    select: &SQLiteSelect,
    column: &SQLiteColumn,
) -> bool {
    if column.converts() {
        return false;
    }
    let Some((at, field)) = select.relation_column(column) else {
        return select.unique.contains(&(column.input, column.field));
    };
    let below = &ast.relations[at].select;
    let own = |value: &SQLiteExpression| matches!(value, E::SQLiteColumn(own) if keyed(ast, fenced, below, own));
    match &below.results[field].value {
        _ if fenced[at] => false,
        E::SQLiteColumn(column) if below.union_all().is_some() => {
            below.given(column).into_iter().all(own)
        }
        value => below.row_wise() && below.joins.is_empty() && own(value),
    }
}

/// Whether a relation has literal rows, one total or up to [`EARLY`] rows.
fn limited(select: &SQLiteSelect) -> bool {
    let total = select.group_by.is_empty() && select.results.iter().any(|r| totals(&r.value));
    let literal = select.joins.is_empty() && select.values.contains_key(&0);
    total || literal || select.early()
}

/// Write each relation and each JOIN the way that its reads need.
pub fn fence(ast: &mut SQLiteSelect) {
    // SQLite builds no index for a RIGHT or FULL JOIN. It takes one that adds no row for an INNER
    // JOIN by a test in the WHERE of its SELECT, but not by one in the `on` of a later JOIN, and it
    // writes no relation with one into the reader whose test it is.
    let inner = narrow(ast, &open(ast, &shared(ast)));
    for (at, inner) in inner.into_iter().enumerate() {
        let joins = match ast.relations.get_mut(at) {
            Some(relation) => &mut relation.select.joins,
            None => &mut ast.joins,
        };
        for alias in inner {
            let join = &mut joins[alias - 1];
            if matches!(join.kind.as_str(), "RIGHT" | "FULL") {
                Arc::make_mut(join).kind = "INNER".to_owned();
            }
        }
    }
    let fences = fences(ast);
    for (relation, fenced) in ast.relations.iter_mut().zip(fences) {
        relation.materialized = fenced;
    }
    let casts = casts(ast, &stored(ast));
    for (relation, cast) in ast.relations.iter_mut().zip(casts) {
        relation.cast = cast;
    }
}

/// The decimal places of each column of a relation that holds a total as its text, by the relation
/// and the column: nothing reads it but result columns, which show it. The text is exact past
/// signed 64 bits, where the one integer that anything else reads fails.
fn texts(ast: &SQLiteSelect) -> BTreeMap<(usize, usize), Shown> {
    let mut held = BTreeMap::new();
    let mut results = ast.relations.iter().flat_map(|r| &r.select.results);
    if !results.any(|result| total(&result.value)) {
        return held;
    }
    // How often the statement reads each column of a relation, and the results that are one.
    let mut reads: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    let mut results: BTreeMap<(usize, usize), Vec<(usize, usize)>> = BTreeMap::new();
    for (n, select) in ast.selects().enumerate() {
        let tests = select.joins.iter().flat_map(|join| &join.latest);
        let mut read: Vec<_> = (tests.flat_map(|test| [&test.earlier, &test.joined]))
            .filter_map(|column| select.relation_column(column))
            .collect();
        let mut open = select.roots();
        open.extend(select.set.iter().flat_map(SQLiteSet::values).cloned());
        while let Some(node) = open.pop() {
            if let E::SQLiteColumn(column) = &node {
                read.extend(select.relation_column(column));
            }
            open.extend(_children(&node));
        }
        for column in read {
            *reads.entry(column).or_default() += 1;
        }
        for (i, result) in select.results.iter().enumerate() {
            let column = shows(&result.value).and_then(|column| select.relation_column(column));
            if let Some(column) = column {
                results.entry(column).or_default().push((n, i));
            }
        }
    }
    // Each reader before what it reads.
    let mut shown: BTreeMap<(usize, usize), Shown> = BTreeMap::new();
    for (column, results) in results.iter().rev() {
        let mut scales = results.iter().map(|(n, i)| match ast.relations.get(*n) {
            Some(_) => shown.get(&(*n, *i)).copied(),
            None => ast.results[*i].decimal.filter(|_| ast.shown(*i)),
        });
        let scale = scales.next().flatten();
        if let Some(scale) = scale.filter(|_| reads.get(column) == Some(&results.len()))
            && scales.all(|other| other == Some(scale))
        {
            shown.insert(*column, scale);
        }
    }
    for (n, relation) in ast.relations.iter().enumerate() {
        for (i, result) in relation.select.results.iter().enumerate() {
            let carried = match shows(&result.value) {
                Some(column) => (relation.select.relation_column(column))
                    .is_some_and(|column| held.contains_key(&column)),
                None => total(&result.value),
            };
            if let Some(scale) = shown.get(&(n, i)).filter(|_| carried) {
                held.insert((n, i), *scale);
            }
        }
    }
    held
}

/// A test of the rows of a relation over what the relation computes its columns from. None where it
/// reads anything else, or a parameter, whose numbers follow the text.
fn over_groups(test: &SQLiteExpression, relation: &SQLiteSelect) -> Option<SQLiteExpression> {
    over_columns(test, relation, None)
}

/// A test of one SELECT in terms of the values of the one that it reads.
pub(super) fn over_columns(
    test: &SQLiteExpression,
    relation: &SQLiteSelect,
    nested: Option<&dyn Fn(i64) -> Option<i64>>,
) -> Option<SQLiteExpression> {
    let of = |value: &SQLiteExpression| over_columns(value, relation, nested);
    let remap = |column: &Arc<SQLiteColumn>| {
        Some(Arc::new(SQLiteColumn {
            input: nested?(column.input)?,
            ..(**column).clone()
        }))
    };
    let all = |values: &[SQLiteExpression]| values.iter().map(of).collect::<Option<Vec<_>>>();
    Some(match test {
        E::SQLiteColumn(n) if n.input > 0 => E::SQLiteColumn(remap(n)?),
        E::SQLiteColumn(n) => {
            let result = relation.results.get(usize::try_from(n.field).ok()?)?;
            // A moved test carries its own subqueries, never those of a substituted column.
            if nested.is_some() && asks(&result.value) {
                return None;
            }
            let whole = n.input == 0 && n.units.is_none() && n.average.is_none();
            return whole.then(|| result.value.clone());
        }
        E::SQLiteLiteral(_) => test.clone(),
        E::SQLiteParameter(_) if nested.is_some() => test.clone(),
        E::SQLiteExists(n) => E::SQLiteExists(Arc::new(SQLiteExists {
            input: nested?(n.input)?,
            predicate: match &n.predicate {
                Some(predicate) => Some(of(predicate)?),
                None => None,
            },
            subject: n.subject,
        })),
        E::SQLiteRelationScalar(n) => E::SQLiteRelationScalar(Arc::new(SQLiteRelationScalar {
            column: remap(&n.column)?,
            subject: n.subject,
        })),
        E::SQLiteRelationMembership(n) => {
            E::SQLiteRelationMembership(Arc::new(SQLiteRelationMembership {
                value: of(&n.value)?,
                column: remap(&n.column)?,
                ..(**n).clone()
            }))
        }
        E::SQLiteComparison(n) => E::SQLiteComparison(Arc::new(SQLiteComparison {
            left: of(&n.left)?,
            right: of(&n.right)?,
            ..(**n).clone()
        })),
        E::SQLiteBetween(n) => E::SQLiteBetween(Arc::new(SQLiteBetween {
            value: of(&n.value)?,
            lower: of(&n.lower)?,
            upper: of(&n.upper)?,
            ..(**n).clone()
        })),
        E::SQLiteMembership(n) => E::SQLiteMembership(Arc::new(SQLiteMembership {
            value: of(&n.value)?,
            options: all(&n.options)?,
            ..(**n).clone()
        })),
        E::SQLiteScalar(n) => {
            let arguments = all(&n.arguments)?;
            // The adapter admits an lpad only over a field, literal or parameter.
            if nested.is_some()
                && n.function == "lpad"
                && !matches!(
                    arguments.first(),
                    Some(E::SQLiteColumn(_) | E::SQLiteLiteral(_) | E::SQLiteParameter(_))
                )
            {
                return None;
            }
            E::SQLiteScalar(Arc::new(SQLiteScalar {
                arguments,
                ..(**n).clone()
            }))
        }
        E::SQLiteLogical(n) => E::SQLiteLogical(Arc::new(SQLiteLogical {
            left: of(&n.left)?,
            right: of(&n.right)?,
            ..(**n).clone()
        })),
        E::SQLiteNot(n) => E::SQLiteNot(Arc::new(SQLiteNot {
            operand: of(&n.operand)?,
            ..(**n).clone()
        })),
        E::SQLiteIsNull(n) => E::SQLiteIsNull(Arc::new(SQLiteIsNull {
            operand: of(&n.operand)?,
            ..(**n).clone()
        })),
        E::SQLiteArithmetic(n) => E::SQLiteArithmetic(Arc::new(SQLiteArithmetic {
            left: of(&n.left)?,
            right: of(&n.right)?,
            ..(**n).clone()
        })),
        E::SQLiteNegative(n) => E::SQLiteNegative(Arc::new(SQLiteNegative {
            operand: of(&n.operand)?,
            ..(**n).clone()
        })),
        E::SQLiteAbs(n) => E::SQLiteAbs(Arc::new(SQLiteAbs {
            operand: of(&n.operand)?,
            ..(**n).clone()
        })),
        E::SQLiteScaled(n) => E::SQLiteScaled(Arc::new(SQLiteScaled {
            operand: of(&n.operand)?,
            ..(**n).clone()
        })),
        E::SQLiteDecimal(n) => {
            let operand = |operand: &SQLiteExpression| match operand {
                // What rounds an average reads its aggregate, which the groups hand on.
                E::SQLiteColumn(n) if n.input == 0 && n.average.is_some() => {
                    let result = relation.results.get(usize::try_from(n.field).ok()?)?;
                    Some(result.value.unwrapped().clone())
                }
                _ => of(operand),
            };
            E::SQLiteDecimal(Arc::new(SQLiteDecimal {
                operands: n.operands.iter().map(operand).collect::<Option<_>>()?,
                ..(**n).clone()
            }))
        }
        _ => return None,
    })
}

/// The same over what the groups below the relation `at` of `tree` compute, through a SELECT that
/// computes with their values.
fn over_all(
    test: &SQLiteExpression,
    tree: &SQLiteSelect,
    mut at: usize,
) -> Option<SQLiteExpression> {
    let mut test = test.clone();
    loop {
        let from = &tree.relations[at].select;
        test = over_groups(&test, from)?;
        match from.reads.get(&0) {
            Some(below) if from.group_by.is_empty() => at = *below,
            _ => return Some(test),
        }
    }
}

/// Whether a relation takes a copy of `tests`: they hold at most 200 names and operations and 2,000
/// literals, as in a single file (`mysql_filters`), and SQLite reads so many levels.
pub(super) fn small(tests: &[SQLiteExpression]) -> bool {
    let mut left = [200, 2_000_usize];
    let mut open = tests.to_vec();
    while let Some(node) = open.pop() {
        let left = &mut left[usize::from(matches!(node, E::SQLiteLiteral(_)))];
        if *left == 0 {
            return false;
        }
        *left -= 1;
        open.extend(_children(&node));
    }
    expression_size(tests.to_vec()).1 <= INLINED_DEPTH
}

/// Give those of the relations `stages` that hold the groups of a query the tests of its `having`
/// that stand above them (`window_stages`), all or none, if a column can fail: SQLite may compute it
/// before them, and computes each of groups with a HAVING before those that stay above. They come
/// after the groups' own, but each with a check after all others, which may protect it.
pub fn test_groups(ast: &mut SQLiteSelect, stages: &BTreeSet<usize>) {
    for &stage in stages {
        let mut selects = ast.selects().enumerate();
        let reader = selects
            .find(|(_, select)| select.joins.is_empty() && select.reads.get(&0) == Some(&stage));
        let reader = reader.and_then(|(n, reader)| Some((n, reader.r#where.clone()?)));
        drop(selects);
        let Some((reader, filter)) = reader else {
            continue;
        };
        let asked = conjuncts(&filter);
        // The value of a single test protects nothing.
        let fails = asked.len() > 1 && asked.iter().any(|test| checked(test));
        let mut protects = false;
        let mut copies = Some(asked.into_iter().cloned().collect::<Vec<_>>());
        let mut at = stage;
        while let Some(select) = ast.relations.get(at).map(|relation| &relation.select) {
            let over = |test: &SQLiteExpression| over_groups(test, select);
            copies = copies
                .and_then(|copies| copies.iter().map(over).collect())
                .filter(|copies: &Vec<_>| small(copies));
            protects |= select.results.iter().any(|result| checked(&result.value));
            // What computes with a `first` or a `last` is a SELECT of its own above the groups.
            let alone = select.row_wise() && select.joins.is_empty() && select.r#where.is_none();
            match select.reads.get(&0) {
                Some(below) if alone && stages.contains(below) => at = *below,
                _ => break,
            }
        }
        let Some(groups) = ast.relations.get_mut(at) else {
            continue;
        };
        let groups = &mut groups.select;
        let mut values = groups.results.iter().map(|result| &result.value);
        if !(protects || fails)
            || groups.group_by.is_empty()
            || values.any(|value| matches!(value.unwrapped(), E::SQLiteWindow(_)))
        {
            continue;
        }
        let Some(copies) = copies.filter(|_| protects) else {
            // The last of the SELECTs is the statement's own.
            match ast.relations.get_mut(reader) {
                Some(reader) => reader.select.alone = true,
                None => ast.alone = true,
            }
            continue;
        };
        let own = groups.having.take();
        let tests = own.iter().flat_map(conjuncts).cloned().chain(copies);
        let (last, first): (Vec<_>, Vec<_>) = tests.partition(checked);
        groups.planned_having = Some(own);
        let subject = filter.subject();
        groups.having = first.into_iter().chain(last).reduce(|left, right| {
            E::SQLiteLogical(Arc::new(SQLiteLogical {
                operator: "AND".to_owned(),
                left,
                right,
                subject,
            }))
        });
    }
}

/// Write each total of a relation that only result columns show as its text ([`texts`]).
pub fn show_totals(ast: &mut SQLiteSelect) {
    let texts = texts(ast);
    let write = |select: &mut SQLiteSelect, own: Option<usize>| {
        for i in 0..select.results.len() {
            let text = own.and_then(|n| texts.get(&(n, i)));
            let read = shows(&select.results[i].value)
                .and_then(|column| texts.get(&select.relation_column(column)?));
            if text.is_none() && read.is_none() {
                continue;
            }
            let result = Arc::make_mut(&mut select.results[i]);
            result.decimal = result.decimal.or(text.copied());
            let units = read.map(|text| (Storage::Text, text.shown));
            match &mut result.value {
                E::SQLiteColumn(column) if units.is_some() => Arc::make_mut(column).units = units,
                E::SQLiteRelationScalar(n) if units.is_some() => {
                    Arc::make_mut(&mut Arc::make_mut(n).column).units = units;
                }
                _ => {}
            }
        }
    };
    for (n, relation) in ast.relations.iter_mut().enumerate() {
        write(&mut relation.select, Some(n));
    }
    write(ast, None);
}

/// The conditions that SQLite joins to one WHERE, and the levels that their ANDs add: with an AND
/// each, it adds every `on` and each part of the HAVING that reads no aggregate to the written one.
fn merged(ast: &SQLiteSelect) -> (i64, Vec<SQLiteExpression>) {
    let mut moved = Vec::new();
    let mut parts: Vec<SQLiteExpression> = ast.having.iter().cloned().collect();
    while let Some(part) = parts.pop() {
        match &part {
            E::SQLiteLogical(n) if n.operator == "AND" => {
                parts.extend([n.left.clone(), n.right.clone()]);
            }
            _ if totals(&part) => {}
            _ => moved.push(part),
        }
    }
    let added = i64::try_from(ast.joins.len() + moved.len()).expect("a node count");
    let on = ast.joins.iter().filter_map(|join| join.on.clone());
    (
        added,
        ast.r#where.iter().cloned().chain(on).chain(moved).collect(),
    )
}

/// The levels of the WHERE condition that SQLite makes ([`merged`]).
#[must_use]
pub fn merged_depth(ast: &SQLiteSelect) -> i64 {
    let (added, conditions) = merged(ast);
    added + expression_size(conditions).1
}

/// The levels that the SQL of an aggregate or a window function writes above its argument.
fn total_levels(function: &str) -> i64 {
    match function {
        "duration_split_sum" => 9,
        _ if function.ends_with("split_sum") => 7,
        _ if function.starts_with("float_") => 5,
        "median" | "quantile" => 4,
        "avg" => 3,
        _ => 1,
    }
}

/// The levels that SQLite counts for a recipe above its operands, at most: of a subquery it counts
/// the outermost SELECT alone.
const RECIPE_LEVELS: i64 = 6;

/// The levels that SQLite counts for the SQL of `node`, where [`expression_size`] has one for a
/// column and those of the operands alone for a check: a column stands below its table, or below a
/// CAST too, and a check repeats its operation on `plain` operands deeper than it runs theirs.
fn height(node: &SQLiteExpression, plain: bool) -> i64 {
    let below = |plain| (_children(node).iter().map(|n| height(n, plain)).max()).unwrap_or(0);
    let check = |levels: i64, repeated: i64| match plain {
        true => 1 + below(true),
        false => (levels + below(false)).max(repeated + below(true)),
    };
    match node {
        E::SQLiteColumn(n) => {
            if n.epoch {
                9 // `time_text` and its bracket
            } else if n.converts() {
                4
            } else {
                2
            }
        }
        E::SQLiteScalar(n) => match n.function.as_str() {
            "*" => check(3, 6),
            "+" | "-" | "/" | "int_/" | "int_%" => check(3, 5),
            "lpad" => 4 + below(plain),
            "abs_float" | "starts_with" | "contains" | "ends_with" => 2 + below(plain),
            // `-1.0 * x`
            "negative_float" => 1 + below(plain).max(2),
            name => levels(Some(name)) + below(plain),
        },
        E::SQLiteScaled(n) => scaled_levels(n.power.into(), n.limit.is_some()) + below(plain),
        // The totals behind an average are joined by up to four levels more.
        E::SQLiteDecimal(n) if matches!(n.recipe, Recipe::Handed(_)) => {
            RECIPE_LEVELS + 4 + below(plain)
        }
        E::SQLiteDecimal(_) => RECIPE_LEVELS + below(plain),
        E::SQLiteLogical(n) if checked(&n.right) => GUARDED as i64 + below(plain),
        E::SQLiteBetween(n) if checked(&n.upper) => GUARDED as i64 + below(plain),
        // A test in the argument, or one of the total, adds up to two.
        E::SQLiteAggregate(n) => {
            total_levels(&n.function).max(3) + i64::from(n.or_zero) + below(plain)
        }
        _ => 1 + below(plain),
    }
}

/// The levels of the `EXISTS` tests inside one another in `node`. SQLite counts those of each on top
/// of the levels of the expression that holds it.
fn stacked(node: &SQLiteExpression) -> i64 {
    match node {
        E::SQLiteExists(n) => {
            (n.predicate.as_ref()).map_or(0, |test| height(test, false) + stacked(test))
        }
        _ => (_children(node).iter().map(stacked).max()).unwrap_or(0),
    }
}

/// The levels that SQLite counts for the deepest expression of `select` that holds an `EXISTS`; 0
/// without one.
#[must_use]
pub fn nested_depth(select: &SQLiteSelect) -> i64 {
    (select.roots().iter())
        .map(|root| (stacked(root), root))
        .filter(|(below, _)| *below > 0)
        .map(|(below, root)| below + height(root, false))
        .max()
        .unwrap_or(0)
}

/// Columns, each by its input and its field.
type Reads = BTreeSet<(i64, i64)>;

/// The columns that `node` reads.
fn columns(node: &SQLiteExpression) -> Reads {
    match node {
        E::SQLiteColumn(column) => [(column.input, column.field)].into(),
        _ => _children(node).iter().flat_map(columns).collect(),
    }
}

/// What each test of the WHERE that SQLite makes of `select` reads ([`merged`]).
fn conditions(select: &SQLiteSelect) -> BTreeSet<Reads> {
    let (mut open, mut found) = (merged(select).1, BTreeSet::new());
    while let Some(test) = open.pop() {
        match &test {
            E::SQLiteLogical(n) if n.operator == "AND" => {
                open.extend([n.left.clone(), n.right.clone()]);
            }
            _ => {
                found.insert(columns(&test));
            }
        }
    }
    found
}

/// Those of `tests`, the [`conditions`] of a reader, that SQLite can copy into the relation `read`,
/// its input `alias`, each by what it reads there: they read this relation alone, and in it only
/// what each window is partitioned by, not a window.
fn moves(tests: &BTreeSet<Reads>, alias: usize, read: &SQLiteSelect) -> BTreeSet<Reads> {
    let windows: Vec<_> = (read.results.iter())
        .filter_map(|result| match result.value.unwrapped() {
            E::SQLiteWindow(n) => Some(&n.partition_by),
            _ => None,
        })
        .collect();
    let key = |column: &(i64, i64)| {
        windows.iter().all(|keys| {
            keys.iter().any(|key| match &key.value {
                E::SQLiteColumn(key) => (key.input, key.field) == *column,
                _ => true,
            })
        })
    };
    let value = |field: i64| &read.results[index(field, read.results.len())].value;
    (tests.iter())
        .filter(|test| {
            test.iter().all(|(input, field)| {
                *input == count(alias) && !matches!(value(*field).unwrapped(), E::SQLiteWindow(_))
            })
        })
        .map(|test| (test.iter().flat_map(|(_, field)| columns(value(*field)))).collect::<Reads>())
        .filter(|test| test.iter().all(key))
        .collect()
}

/// An estimate of the levels that SQLite counts for the windows of a statement; 0 without one. It
/// writes a SELECT with windows as several, one inside the other: the outermost computes and sorts
/// the outputs, each window has one that reads its keys, and the innermost also tests the rows. At
/// a window it adds the deepest expressions of the SELECTs around it, but for the nearest. Of a
/// relation that it writes into its reader it counts the tests alone, and it copies tests of a
/// reader into a relation that it computes by itself. Which ones is not modelled in full, so the
/// count can be too high for a long chain.
#[must_use]
pub fn chained_depth(ast: &SQLiteSelect) -> i64 {
    let deepest = |nodes: &[SQLiteExpression]| {
        (nodes.iter().map(|node| height(node, false)).max()).unwrap_or(0)
    };
    let tested = |select: &SQLiteSelect| {
        let (added, conditions) = merged(select);
        added + deepest(&conditions)
    };
    let selects: Vec<&SQLiteSelect> = ast.selects().collect();
    // The levels around each SELECT and those of the tests that it gets, from its readers.
    let mut readers = vec![(0, 0); selects.len()];
    let mut most = 0;
    for (at, select) in selects.iter().enumerate().rev() {
        let (around, moved) = readers[at];
        let keys = select.group_by.iter().chain(&select.order_by);
        let keys = keys
            .map(|key| key.value.clone())
            .chain(select.having.clone());
        let mut values = deepest(&keys.collect::<Vec<_>>());
        let windowed =
            (select.results.iter()).any(|r| matches!(r.value.unwrapped(), E::SQLiteWindow(_)));
        let zeros = !(select.float_keys.is_empty() && select.float_picks.is_empty());
        let mut windows: Vec<(Vec<u8>, i64)> = Vec::new();
        let mut again = Vec::new();
        for (at, result) in select.results.iter().enumerate() {
            // The levels of the text of a `Decimal`, and of a recipe around a window.
            let text = (result.decimal).map_or(0, |_| if total(&result.value) { 14 } else { 5 });
            let text = match &result.value {
                E::SQLiteDecimal(n) if !n.counted => text + RECIPE_LEVELS,
                _ => text,
            };
            let n = match result.value.unwrapped() {
                E::SQLiteWindow(n) => n,
                // The innermost SELECT returns the columns of the rows.
                E::SQLiteColumn(n) if windowed && !n.converts() && text == 0 => continue,
                value => {
                    values = values.max(height(value, false) + text + i64::from(zeros));
                    continue;
                }
            };
            let function = n.function.as_str();
            let argument = n.argument.iter().cloned().map(E::SQLiteColumn);
            let argument: Vec<_> = argument.collect();
            let count = i64::from(n.count.is_some());
            // The `+ 0e0` of a `Float`, which stands around it.
            let zero = i64::from(select.float_picks.contains(&result.value.subject()));
            let zero = zero + i64::from(n.or_zero);
            let inside = deepest(&argument).max(count);
            values = values.max(total_levels(function) + inside + text + zero);
            // SQLite computes windows with the same keys and frame together. These functions have
            // a frame of their own.
            let mut rows = match function {
                "row_number" | "lag" => b"row_number".to_vec(),
                "ntile" | "lead" | "percent_rank" | "cume_dist" => function.into(),
                _ => Vec::new(),
            };
            let mut r = Renderer::new(ast);
            (r.ast, r.inputs) = (select, select.inputs());
            r.window_rows(n);
            rows.extend(r.chunks);
            let keys = n.partition_by.iter().chain(&n.order_by);
            // A split sum reads the halves of its argument, one level more.
            let half = i64::from(function.ends_with("split_sum"));
            let keys = deepest(&keys.map(|key| key.value.clone()).collect::<Vec<_>>());
            let keys = keys.max(deepest(&argument) + half);
            // It computes one that an `order by` reads a second time, after the others.
            if select.qualify.is_none() && select.ordered(at) {
                again.push((Vec::new(), keys));
            }
            if windows.iter().all(|(other, _)| *other != rows) {
                windows.push((rows, keys));
            }
        }
        windows.extend(again);
        // The relations that SQLite writes into the SELECT, with their tests, and the others.
        let (mut tests, mut others) = (tested(select).max(moved) + i64::from(moved > 0), vec![]);
        let mut open = vec![(*select, conditions(select))];
        while let Some((reader, held)) = open.pop() {
            for (alias, n) in &reader.reads {
                let relation = &ast.relations[*n];
                let read = &relation.select;
                let copied = moves(&held, *alias, read);
                let joined = match alias.checked_sub(1) {
                    None => read.joins.is_empty() || reader.joins.is_empty(),
                    Some(at) => {
                        let join = reader.joins.get(at);
                        read.joins.is_empty() && join.is_some_and(|join| join.kind == "INNER")
                    }
                };
                if joined && !relation.materialized && read.row_wise() {
                    tests = tests.max(tested(read)) + i64::from(read.r#where.is_some());
                    open.push((read, &copied | &conditions(read)));
                } else {
                    let whole = |result: &Arc<SQLiteResult>| matches!(result.value.unwrapped(), E::SQLiteWindow(n) if n.partition_by.is_empty());
                    let alone = relation.materialized
                        || read.limit.is_some()
                        || read.results.iter().any(whole)
                        || (moved == 0 && copied.is_empty());
                    others.push((*n, alone));
                }
            }
        }
        let mut levels = vec![values];
        levels.extend(windows.into_iter().map(|(_, keys)| keys));
        // A SELECT of its own ranks the rows of `first` and `last` by their keys.
        if (select.results.iter()).any(|result| {
            matches!(&result.value, E::SQLiteAggregate(n) if matches!(&*n.function, "first" | "last"))
        }) {
            levels.extend([1, 2]);
        }
        if let Some(last) = levels.last_mut() {
            *last = tests.max(*last);
        }
        // The SELECT around one with a `qualify` compares the window.
        let mut above = around + if select.qualify.is_some() { 2 } else { 0 };
        for pair in levels.windows(2) {
            most = most.max(above + pair[1]);
            above += pair[0];
        }
        above += levels.last().unwrap_or(&0);
        for (n, alone) in others {
            let (around, moved) = &mut readers[n];
            *around = above.max(*around);
            *moved = if alone { 0 } else { tests }.max(*moved);
        }
    }
    most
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
        // The units of a number that no units equal, a half or one past signed 64 bits.
        LiteralValue::Decimal(number) => {
            let text = number.format_f();
            (!text.starts_with('-')).then_some(text)
        }
        // A Rust `String` always encodes to UTF-8.
        LiteralValue::Str(text) if !text.contains('\0') => {
            Some(format!("'{}'", text.replace('\'', "''")))
        }
        _ => civil_literal(value),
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

pub(super) fn glob_pattern(value: &LiteralValue) -> Option<String> {
    let LiteralValue::Str(text) = value else {
        return None;
    };
    sqlite_render::glob_pattern(text)
}

pub(super) fn padding(width: &LiteralValue, fill: &LiteralValue) -> Option<String> {
    let (LiteralValue::Int(width), LiteralValue::Str(fill)) = (width, fill) else {
        return None;
    };
    sqlite_render::padding(width.decimal_unlimited().parse().ok()?, fill)
}

/// The function of a value that the SQL writes in a SELECT of its own ([`Renderer::condition`]).
const ALONE: &str = "alone";
/// The same without [`HIDDEN`], where SQLite has to see the subquery ([`Holds::unseen`]).
const SEEN: &str = "seen";

/// Whether the next node is a test by which SQLite jumps: it runs no right side of an `and` or `or`,
/// and no upper end of a range, where what stands before it decides.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Jumps {
    #[default]
    No,
    Yes,
    /// It is an `or` that [`Renderer::kept`] guards.
    Kept,
}

impl Jumps {
    /// That of what stands inside the `or`.
    fn inside(self) -> Self {
        match self {
            Self::No => Self::No,
            Self::Yes | Self::Kept => Self::Yes,
        }
    }
}

struct Renderer<'a> {
    /// The SELECT being written, and its inputs' columns.
    ast: &'a SQLiteSelect,
    inputs: Vec<&'a [String]>,
    /// The statement, and the FROM clauses of its SELECTs.
    tree: &'a SQLiteSelect,
    written: Written<'a>,
    /// The JOINs of each SELECT that stand for an INNER one.
    narrow: Vec<BTreeSet<usize>>,
    /// What the columns of the relations hold, and where they come from.
    held: Vec<Contents>,
    origins: Vec<Vec<Origin>>,
    /// The SELECTs whose rows a JOIN or an `EXISTS` looks for.
    sought: BTreeSet<usize>,
    /// The input of the `EXISTS` whose predicate is being written.
    exists: Option<i64>,
    /// The `on` of a JOIN is being written, outside such a predicate, and whether that JOIN keeps
    /// rows for which it does not hold.
    on: Option<bool>,
    /// The input of the outer JOIN whose condition is being written, if SQLite can find its rows by a
    /// list ([`listed`]).
    looped: Option<i64>,
    /// The same where the next comparison is a part of that condition ([`Self::side`]).
    filled: Option<i64>,
    /// The relations of which SQLite writes a list into an outer JOIN that finds rows by another too.
    listed: BTreeSet<usize>,
    /// Whether the condition being written has such lists, and whether the next one is one of them.
    lists: bool,
    list: bool,
    /// A part with a stage stands before the next part of a condition.
    behind: bool,
    /// And one with a check.
    failing: bool,
    /// The inputs that each part before the next one reads, in the `on` of a JOIN that keeps rows
    /// only the parts of this `on`. The flag marks a guard of the outer row that SQLite can
    /// defer until it has found a row of the EXISTS.
    before: BTreeSet<(BTreeSet<i64>, bool)>,
    /// The next condition can compare values of several inputs.
    joined: bool,
    /// The outputs of relations that stand for tests ([`jumped`]).
    jumped: BTreeSet<(usize, usize)>,
    /// The `or`s that SQLite can meet with those of each SELECT ([`ors`]), and of the one being
    /// written.
    ors: Vec<usize>,
    met: usize,
    /// The next keys that stand with a `+`.
    apart: BTreeSet<usize>,
    /// Write the tests of the rows before an asof JOIN again in each read of these.
    early: bool,
    /// The types of the columns of the SELECT that need a CAST, by position.
    casts: BTreeMap<usize, &'static str>,
    chunks: Vec<u8>,
    tokens: Vec<Token>,
    /// Write operations without their checks, in the repeats of a checked value.
    plain: bool,
    /// The grouping set of the SELECT being written.
    set: Option<&'a [usize]>,
    jumps: Jumps,
    /// The next `and` or `or` repeats a chain of which a test before it says that no operand decides.
    settled: bool,
    /// Write an output, outside the calls that read rows.
    output: bool,
    /// Write inside a SELECT without a table, to which SQLite gives an aggregate that reads no
    /// column.
    inner: bool,
}

/// The SQL that fails a statement for an `Int` or a `Decimal` past signed 64 bits.
fn overflow(decimal: bool) -> String {
    match decimal {
        true => format!("{FLOAT_FAILURE}('{{}}', '{DECIMAL_OVERFLOW}')"),
        false => OVERFLOW.to_owned(),
    }
}

/// The text before each read of an argument of a calendar call or of an operation with a
/// `Duration`, and the closing text ([`calendar_form`]).
fn time_form(
    name: &str,
    arguments: &[SQLiteExpression],
    guarded: bool,
) -> Option<(Vec<(String, usize)>, String)> {
    let counted = |at: usize| arguments.get(at).is_some_and(counted);
    duration_form(name, counted, guarded).or_else(|| calendar_form(name, unit(arguments), guarded))
}

/// Whether the SQL of `node` gives a `Timestamp` as its microseconds.
fn counted(node: &SQLiteExpression) -> bool {
    match node {
        E::SQLiteScalar(n) => is_counted(&n.function),
        E::SQLiteName(n) => n.counted,
        _ => false,
    }
}

/// Whether `node` is a time call that writes an operand several times, in which one of the columns
/// stands that `recomputed` finds.
fn writes_again(node: &SQLiteExpression, recomputed: &impl Fn(&SQLiteColumn) -> bool) -> bool {
    let E::SQLiteScalar(n) = node else {
        return false;
    };
    calendar_levels(&n.function).is_some()
        && n.arguments
            .iter()
            .any(|argument| reads(argument, recomputed))
        && time_form(&n.function, &n.arguments, true).is_some_and(|(written, _)| {
            (n.arguments.iter().enumerate()).any(|(at, argument)| {
                written.iter().filter(|(_, read)| *read == at).count() > 1
                    && reads(argument, recomputed)
            })
        })
}

/// Whether SQLite computes again what `column` reads at each place where `select`, a SELECT of
/// `ast`, writes it: a value of a relation that it writes into its reader. It writes each operand of
/// a UNION ALL there.
pub(super) fn recomputed(ast: &SQLiteSelect, select: &SQLiteSelect, column: &SQLiteColumn) -> bool {
    let (mut select, mut column) = (select, column);
    while let Some((relation, field)) = select.relation_column(column) {
        let relation = &ast.relations[relation];
        if relation.select.union_all().is_some() {
            let E::SQLiteColumn(own) = &relation.select.results[field].value else {
                return false;
            };
            return !relation.materialized
                && (relation.select.given(own).into_iter()).any(|value| match value {
                    E::SQLiteColumn(below) if !below.converts() => {
                        recomputed(ast, &relation.select, below)
                    }
                    value => !bare(value),
                });
        }
        if relation.materialized || !relation.select.row_wise() {
            return false;
        }
        match &relation.select.results[field].value {
            E::SQLiteColumn(below) if !below.converts() => {
                (select, column) = (&relation.select, below);
            }
            value => return !bare(value),
        }
    }
    false
}

/// `arguments` of the call `function`, where a moved `Timestamp` that it counts on from is its
/// microseconds.
pub(super) fn count_on(function: &str, arguments: &mut [SQLiteExpression]) {
    for argument in arguments.iter_mut().filter(|_| counts_on(function)) {
        if let E::SQLiteScalar(moved) = argument
            && let Some(name) = counted_name(&moved.function)
        {
            let moved = Arc::make_mut(moved);
            (moved.function, moved.text) = (name.to_owned(), false);
        }
    }
}

/// The unit of a `date_trunc`.
fn unit(arguments: &[SQLiteExpression]) -> Option<&str> {
    match arguments {
        [E::SQLiteLiteral(unit), _] => match &unit.value {
            LiteralValue::Str(unit) => Some(unit),
            _ => None,
        },
        _ => None,
    }
}

/// Whether `node` holds a checked operation. One in an aggregate's argument runs with the
/// rows, before the value that holds the aggregate.
pub(super) fn checked(node: &SQLiteExpression) -> bool {
    checks(node) || !matches!(node, E::SQLiteAggregate(_)) && _children(node).iter().any(checked)
}

/// Whether `node` itself is a checked operation.
fn checks(node: &SQLiteExpression) -> bool {
    match node {
        E::SQLiteScalar(n) => fails(&n.function),
        E::SQLiteScaled(n) => n.limit.is_some(),
        E::SQLiteDecimal(n) => n.recipe.fails(),
        _ => false,
    }
}

/// What the SQL of a value holds, with that of the relations that SQLite writes into its SELECT and
/// without the rows that a subquery reads.
#[derive(Clone, Copy, Default)]
struct Holds {
    /// A SELECT without a table ([`staged`]) that reads the row. SQLite runs a part of a condition
    /// with a subquery of the row after all others.
    stage: bool,
    /// A checked operation.
    check: bool,
    /// A column of a relation that SQLite computes by itself, or of a set operation. SQLite copies
    /// the tests of a reader into it, for a set operation into each operand, the last one first.
    taken: bool,
    /// A read of a whole relation whose own SQL holds a subquery of its rows: SQLite runs a part
    /// with one after all others too.
    late: bool,
    /// Any subquery of the row, an `EXISTS` included.
    subquery: bool,
    /// One that SQLite does not see in the text of its reader: it stands behind [`HIDDEN`], or comes
    /// in with a column. Where SQLite finds an `OR` by several indexes, it writes the other parts
    /// that an index could serve into each branch, but no part in which it sees a subquery: it
    /// writes a subquery once, and reads the row there in the index of the first branch.
    unseen: bool,
    /// It is an `or`, also one that a column brings.
    or: bool,
    /// The `or`s in it, a chain as one and more than two as two.
    ors: usize,
}

struct Contents {
    /// What the columns of a relation hold.
    columns: Vec<Holds>,
    /// Its SQL holds a subquery of its rows.
    late: bool,
    /// SQLite writes a part of its conditions into the reader that runs after all others.
    behind: bool,
    /// SQLite joins the parts of its conditions with those of the reader, and one holds a check.
    fails: bool,
}

impl Holds {
    /// Whether SQLite can run a part of a condition with it after a part that stands behind that.
    fn waits(self) -> bool {
        self.stage || self.taken || self.late || self.subquery || self.unseen
    }

    /// `held` are those of the relations before `select`.
    fn of(
        ast: &SQLiteSelect,
        select: &SQLiteSelect,
        held: &[Contents],
        node: &SQLiteExpression,
    ) -> Self {
        let late = |column: &SQLiteColumn| {
            (select.relation_column(column))
                .and_then(|(relation, _)| held.get(relation))
                .is_some_and(|relation| relation.late)
        };
        let children = match node {
            E::SQLiteColumn(column) if select.set.is_none() || column.input > 0 => {
                return (select.relation_column(column))
                    .and_then(|(relation, field)| held.get(relation)?.columns.get(field).copied())
                    .unwrap_or_default();
            }
            // SQLite runs a test of the reader in each operand.
            E::SQLiteColumn(column) => select.given(column).into_iter().cloned().collect(),
            E::SQLiteExists(n) => {
                let ors = |test| Self::of(ast, select, held, test).ors;
                return Self {
                    subquery: true,
                    ors: n.predicate.as_ref().map_or(0, ors),
                    ..Self::default()
                };
            }
            E::SQLiteRelationScalar(n) => {
                return Self {
                    late: late(&n.column),
                    ..Self::default()
                };
            }
            E::SQLiteRelationMembership(n) => vec![n.value.clone()],
            _ => _children(node),
        };
        let again = |column: &SQLiteColumn| recomputed(ast, select, column);
        let stage = staged(node, &again).is_some()
            || matches!(node, E::SQLiteDecimal(n) if n.recipe.text(Gives::Value).contains("(SELECT "));
        let or = matches!(node, E::SQLiteLogical(n) if n.operator == "OR");
        let own = Self {
            stage,
            check: checks(node),
            taken: false,
            late: matches!(node, E::SQLiteRelationMembership(n) if late(&n.column)),
            subquery: stage,
            unseen: writes_again(node, &again),
            or,
            ors: usize::from(or),
        };
        (children.iter())
            .map(|child| Self::of(ast, select, held, child))
            .fold(own, |a, b| Self {
                stage: a.stage || b.stage,
                check: a.check || b.check,
                taken: a.taken || b.taken,
                late: a.late || b.late,
                subquery: a.subquery || b.subquery,
                unseen: a.unseen || b.unseen,
                or: a.or,
                ors: (a.ors + b.ors - usize::from(a.or && b.or)).min(2),
            })
    }

    /// Those of each relation. SQLite writes a part of the reader also into the SELECT of one that is
    /// `distinct`, and into that of one with windows if it reads only the keys of all of them. A
    /// column of any other that SQLite computes by itself holds nothing but its `or`s: a part over
    /// the keys of groups goes into the HAVING, and SQLite moves none with a subquery on from there.
    /// Each column of a relation that SQLite computes by itself, also once, is `taken`, as that of a
    /// set operation: SQLite copies the tests of a reader below a group too, and writes the constant
    /// that one part of a condition gives the column into the comparisons of the others, where a
    /// guard leaves out no row any more.
    fn relations(ast: &SQLiteSelect) -> Vec<Contents> {
        let mut held: Vec<Contents> = Vec::new();
        for relation in &ast.relations {
            let select = &relation.select;
            let set = select.set.is_some();
            let grouped = !select.group_by.is_empty()
                || select.results.iter().any(|result| totals(&result.value));
            let open = !relation.materialized && (select.limit.is_none() && !grouped || set);
            let apart = relation.materialized || !select.row_wise();
            let columns = (select.results.iter())
                .map(|result| match relation.materialized {
                    true => Self::default(),
                    false => Self::of(ast, select, &held, &result.value),
                })
                .map(|value| Self {
                    taken: apart || value.taken,
                    // Even hidden behind an output, an EXISTS can run after an index lookup.
                    subquery: open && value.subquery,
                    unseen: open && (value.subquery || value.unseen),
                    or: value.or,
                    ors: value.ors,
                    ..if select.row_wise() || set {
                        value
                    } else {
                        Self::default()
                    }
                })
                .collect();
            let late = (select.roots().iter())
                .map(|root| Self::of(ast, select, &held, root))
                .any(|root| root.subquery || root.unseen || root.late)
                || select.reads.values().any(|below| held[*below].late);
            let on = select.joins.iter().filter_map(|join| join.on.as_ref());
            let tests: Vec<_> = (select.r#where.iter().chain(on))
                .map(|test| Self::of(ast, select, &held, test))
                .collect();
            let behind = open
                && (tests.iter().any(|test| test.waits())
                    || select.below().any(|below| held[*below].behind));
            let fails = open
                && (tests.iter().any(|test| test.check)
                    || select.below().any(|below| held[*below].fails));
            held.push(Contents {
                columns,
                late,
                behind,
                fails,
            });
        }
        held
    }
}

/// The outputs of the relations that their one reader reads only as a whole part of its `where`, by
/// which SQLite jumps ([`Renderer::jumps`]), itself or through others. Any other read of such a
/// column computes both sides of its `and` or `or`, also in a test, behind a `+` and in a SELECT of
/// its own ([`Renderer::condition`]).
fn jumped(
    ast: &SQLiteSelect,
    stored: &[bool],
    held: &[Contents],
    ors: &[usize],
) -> BTreeSet<(usize, usize)> {
    let (mut jumped, mut other) = (BTreeSet::new(), BTreeSet::new());
    let selects: Vec<_> = ast.selects().collect();
    // A reader stands behind what it reads.
    for (at, select) in selects.iter().enumerate().rev() {
        let place = |(input, field): (i64, i64)| {
            let relation = select.reads.get(&usize::try_from(input).ok()?)?;
            Some((*relation, usize::try_from(field).ok()?))
        };
        let tests: Vec<_> = select.r#where.iter().flat_map(conjuncts).collect();
        let waits = (tests.iter()).any(|test| Holds::of(ast, select, held, test).waits());
        let plain = |(relation, field): (usize, usize)| {
            let column = held[relation].columns[field];
            let written = select.joins.is_empty()
                && select.set.is_none()
                && !stored[relation]
                && ast.relations[relation].select.row_wise();
            let apart = (waits || held[relation].behind) && column.check && !column.stage;
            let copied = column.unseen && ors[at] > usize::from(column.or);
            written && !apart && !copied
        };
        let mut parts: Vec<_> = (tests.into_iter())
            .map(|test| (test.clone(), true))
            .collect();
        for (field, root) in select.roots().into_iter().enumerate() {
            let place = &(at, field);
            let whole =
                field < select.results.len() && jumped.contains(place) && !other.contains(place);
            if Some(&root) != select.r#where.as_ref() {
                parts.push((root, whole));
            }
        }
        for (part, whole) in parts {
            let whole = whole && matches!(part, E::SQLiteColumn(_));
            for place in columns(&part).into_iter().filter_map(place) {
                match whole && plain(place) {
                    true => jumped.insert(place),
                    false => other.insert(place),
                };
            }
        }
    }
    &jumped - &other
}

/// The `or`s among the conditions that SQLite can join with those of each SELECT of `ast`: its own,
/// those of the relations that it writes in, and those of the readers of these. More than two count
/// as two, and a relation counts for each read. An operand of a set operation meets those of no
/// other, and an `any(...)` in an output only its own.
fn ors(ast: &SQLiteSelect, held: &[Contents]) -> Vec<usize> {
    /// The `any(...)`s in `node`, those in the test of another included.
    fn asked(node: &SQLiteExpression, found: &mut Vec<Arc<SQLiteExists>>) {
        if let E::SQLiteExists(n) = node {
            found.push(n.clone());
        }
        for child in _children(node) {
            asked(&child, found);
        }
    }
    // The relation that an input reads, if SQLite can move a test into it.
    let below = |select: &SQLiteSelect, input: usize| {
        (select.reads.get(&input).copied()).filter(|relation| {
            let relation = &ast.relations[*relation];
            !relation.materialized && relation.select.limit.is_none()
        })
    };
    let mut ors: Vec<usize> = Vec::new();
    let mut reads: Vec<Vec<usize>> = Vec::new();
    for select in ast.selects() {
        let keys = select.group_by.iter().chain(&select.order_by);
        let values =
            (select.results.iter().map(|result| &result.value)).chain(keys.map(|key| &key.value));
        let tests: Vec<_> = (select.joins.iter().filter_map(|join| join.on.clone()))
            .chain(select.r#where.clone())
            .chain(select.having.clone())
            .collect();
        let of = |test: &SQLiteExpression| Holds::of(ast, select, held, test).ors;
        let (mut tested, mut shown) = (Vec::new(), Vec::new());
        tests.iter().for_each(|test| asked(test, &mut tested));
        values.for_each(|value| asked(value, &mut shown));
        let source = |n: &Arc<SQLiteExists>| below(select, usize::try_from(n.input).ok()?);
        let from: Vec<usize> = (select.reads.keys().copied())
            .filter(|input| select.set.is_some() || *input <= select.joins.len())
            .filter_map(|input| below(select, input))
            .collect();
        let found = if select.set.is_some() {
            from.iter().map(|at| ors[*at]).max().unwrap_or(0)
        } else {
            let own: usize = (tests.iter().map(of))
                .chain(
                    from.iter()
                        .copied()
                        .chain(tested.iter().filter_map(source))
                        .map(|at| ors[at]),
                )
                .sum();
            let any: usize = (shown.iter())
                .map(|n| n.predicate.as_ref().map_or(0, of) + source(n).map_or(0, |at| ors[at]))
                .sum();
            own.max(any)
        };
        let all = from
            .into_iter()
            .chain(tested.iter().chain(&shown).filter_map(source))
            .collect();
        ors.push(found.min(2));
        reads.push(all);
    }
    for (at, below) in reads.iter().enumerate().rev() {
        for relation in below {
            ors[*relation] = ors[*relation].max(ors[at]);
        }
    }
    ors
}

/// Whether `node` holds a parameter.
fn bound(node: &SQLiteExpression) -> bool {
    matches!(node, E::SQLiteParameter(_)) || _children(node).iter().any(bound)
}

/// Whether `node` holds an aggregate.
pub(super) fn totals(node: &SQLiteExpression) -> bool {
    matches!(node, E::SQLiteAggregate(_)) || _children(node).iter().any(totals)
}

/// Whether `node` holds an aggregate or a window.
pub(super) fn aggregated(node: &SQLiteExpression) -> bool {
    matches!(node, E::SQLiteAggregate(_) | E::SQLiteWindow(_))
        || _children(node).iter().any(aggregated)
}

/// Whether `node` holds an `any(...)`.
fn exists(node: &SQLiteExpression) -> bool {
    matches!(node, E::SQLiteExists(_)) || _children(node).iter().any(exists)
}

/// Whether `node` reads the rows of a relation, in a subquery that SQLite sees.
fn asks(node: &SQLiteExpression) -> bool {
    matches!(
        node,
        E::SQLiteExists(_) | E::SQLiteRelationMembership(_) | E::SQLiteRelationScalar(_)
    ) || _children(node).iter().any(asks)
}

/// The most parts of an `or` that [`Renderer::kept`] writes: it repeats those before a check.
const GUARDED_PARTS: usize = 8;

/// The parts of an `or`, or `node` alone, also where [`Renderer::logical`] guards a check of its own.
fn branches(node: &SQLiteExpression) -> Vec<&SQLiteExpression> {
    match node {
        E::SQLiteLogical(n) if n.operator == "OR" && !checked(&n.right) && !computes(&n.left) => {
            let mut parts = branches(&n.left);
            parts.push(&n.right);
            parts
        }
        _ => vec![node],
    }
}

/// The parts of `test` that SQLite reads by themselves ([`Renderer::condition`]).
fn conjuncts(test: &SQLiteExpression) -> Vec<&SQLiteExpression> {
    match test {
        E::SQLiteLogical(n) if n.operator == "AND" && staged(test, &|_| false).is_none() => {
            [conjuncts(&n.left), conjuncts(&n.right)].concat()
        }
        _ => vec![test],
    }
}

/// The tests of a WHERE over `groups` that have none of them ([`test_groups`]), in the order of
/// their copies and in two parts. SQLite moves the parts of an AND into the groups, the last one
/// first, but none with a subquery. So the second has such tests, and those behind them that can
/// fail. Those that read a parameter keep their order, since its number follows the text.
fn parts<'a>(
    r#where: &'a SQLiteExpression,
    tree: &SQLiteSelect,
    groups: usize,
) -> [Vec<&'a SQLiteExpression>; 2] {
    let (last, first): (Vec<_>, Vec<_>) = conjuncts(r#where)
        .into_iter()
        .partition(|test| over_all(test, tree, groups).is_none_or(|test| checked(&test)));
    let mut behind = false;
    // SQLite computes the groups by themselves, so it writes no column of theirs again.
    let asks = |test| subquery(test, &|_| false);
    let (stay, taken) = first.into_iter().chain(last).partition(|test| {
        behind |= asks(test);
        behind && (asks(test) || checked(test) || bound(test))
    });
    [taken, stay]
}

/// Whether SQLite can find rows by `test` for one value after another: by a list, an `in` over a
/// relation, or an `or`, of which it makes a list.
fn listed(test: &SQLiteExpression) -> bool {
    match test {
        E::SQLiteMembership(n) => !n.negated,
        E::SQLiteRelationMembership(n) => !n.negated,
        E::SQLiteLogical(n) => n.operator == "OR",
        _ => false,
    }
}

/// A value that no `text`, or no number and no bytes, equals.
const fn empty(text: bool) -> &'static str {
    if text { "x''" } else { "''" }
}

/// The columns that `test` equates with a value in each row that it passes, and those values.
fn equated(test: &SQLiteExpression) -> Vec<(&SQLiteColumn, &SQLiteExpression)> {
    let (left, right) = match test {
        E::SQLiteLogical(n) if n.operator == "AND" => {
            let mut found = equated(&n.left);
            found.extend(equated(&n.right));
            return found;
        }
        E::SQLiteComparison(n) if n.operator == "=" => (&n.left, &n.right),
        E::SQLiteScalar(n) if n.function == "same_value" => (&n.arguments[0], &n.arguments[1]),
        // SQLite reads a list of one constant as `=`.
        E::SQLiteMembership(n) if !n.negated => match &n.options[..] {
            [option] if !reads(option, &|_| true) => (&n.value, option),
            _ => return Vec::new(),
        },
        _ => return Vec::new(),
    };
    [(left, right), (right, left)]
        .into_iter()
        .filter_map(|(own, value)| match own {
            E::SQLiteColumn(n) => Some((&**n, value)),
            _ => None,
        })
        .collect()
}

/// The column that `test` compares with a value that reads no row, that value, and whether the
/// column needs a COLLATE. SQLite reads a list of one as `=`, and a left side with its COLLATE is no
/// column to it.
fn constant(test: &SQLiteExpression) -> Option<(&SQLiteExpression, &SQLiteExpression, bool)> {
    let (left, right, collate) = match test {
        E::SQLiteComparison(n) if n.operator == "=" => (&n.left, &n.right, n.collate),
        E::SQLiteMembership(n) if !n.negated && !n.collate => match &n.options[..] {
            [option] => (&n.value, option, false),
            _ => return None,
        },
        _ => return None,
    };
    let column = |node: &SQLiteExpression| matches!(node, E::SQLiteColumn(n) if !n.converts());
    [(left, right), (right, left)]
        .into_iter()
        .skip(usize::from(collate))
        .find(|(own, value)| column(own) && !reads(value, &|_| true))
        .map(|(own, value)| (own, value, collate))
}

/// Whether `node` reads a column that `found` finds.
fn reads(node: &SQLiteExpression, found: &impl Fn(&SQLiteColumn) -> bool) -> bool {
    match node {
        E::SQLiteColumn(column) => found(column),
        _ => _children(node).iter().any(|child| reads(child, found)),
    }
}

/// The inputs that `node` reads.
fn inputs(node: &SQLiteExpression) -> BTreeSet<i64> {
    (columns(node).into_iter())
        .map(|(input, _)| input)
        .collect()
}

/// The columns of `input` that `predicate` compares with a value of another input, and those
/// values. SQLite finds rows by them in an index, for a relation that it computed in one that it
/// builds.
fn sought(predicate: &SQLiteExpression, input: i64) -> Vec<(&SQLiteColumn, &SQLiteExpression)> {
    let mut found = equated(predicate);
    found.retain(|(column, value)| {
        column.input == input && reads(value, &|column| column.input != input)
    });
    found
}

/// Whether `test` equates a column with a `Decimal` of another input that stands in the form of the
/// column. SQLite finds the rows of the column by an index where it stands by itself, not in a
/// SELECT of the comparison ([`staged`]). None of these forms can fail.
fn meets(test: &SQLiteExpression) -> bool {
    equated(test).iter().any(|(column, value)| {
        matches!(value, E::SQLiteDecimal(n) if matches!(n.recipe, Recipe::Lift(..)) && !n.recipe.fails())
            && reads(value, &|_| true)
            && !reads(value, &|other| other.input == column.input)
    })
}

/// Whether an `EXISTS` finds its rows by a value of the row that it tests.
fn finds(test: &SQLiteExists) -> bool {
    (test.predicate.as_ref()).is_some_and(|predicate| !sought(predicate, test.input).is_empty())
}

/// The inputs of the INNER JOINs.
fn inner(select: &SQLiteSelect) -> BTreeSet<usize> {
    ((1..).zip(&select.joins))
        .filter_map(|(alias, join)| (join.kind == "INNER").then_some(alias))
        .collect()
}

/// What `of` gives for the columns without which `test` is not true, or, for `null`, without which it
/// is NULL. It gets each column with what the test asks of it: to be true, or not NULL.
fn needed<T: Ord + Clone>(
    test: &SQLiteExpression,
    null: bool,
    of: &mut dyn FnMut(&SQLiteColumn, bool) -> BTreeSet<T>,
) -> BTreeSet<T> {
    let mut both = |left, right, null| (needed(left, null, of), needed(right, null, of));
    match test {
        E::SQLiteColumn(n) => of(n, null),
        // NULL AND false is false, NULL OR true is true.
        E::SQLiteLogical(n) => {
            let (left, right) = both(&n.left, &n.right, null);
            if n.operator == "AND" && !null {
                &left | &right
            } else {
                &left & &right
            }
        }
        E::SQLiteComparison(n) => {
            let (left, right) = both(&n.left, &n.right, true);
            &left | &right
        }
        E::SQLiteArithmetic(n) => {
            let (left, right) = both(&n.left, &n.right, true);
            &left | &right
        }
        E::SQLiteNot(n) => needed(&n.operand, true, of),
        E::SQLiteNegative(n) => needed(&n.operand, true, of),
        E::SQLiteScaled(n) => needed(&n.operand, true, of),
        E::SQLiteBetween(n) => needed(&n.value, true, of),
        E::SQLiteMembership(n) if !n.options.is_empty() => needed(&n.value, true, of),
        E::SQLiteIsNull(n) if n.negated && !null => needed(&n.operand, true, of),
        _ => BTreeSet::new(),
    }
}

/// What the tests in the JOINs `inner` of `select` and in its `where` need, so that no row passes
/// where it is NULL.
fn strict<T: Ord + Clone>(
    select: &SQLiteSelect,
    inner: &BTreeSet<usize>,
    of: impl Fn(&SQLiteColumn) -> T,
) -> BTreeSet<T> {
    (inner.iter())
        .filter_map(|alias| select.joins.get(alias - 1)?.on.as_ref())
        .chain(&select.r#where)
        .flat_map(|test| needed(test, false, &mut |column, _| BTreeSet::from([of(column)])))
        .collect()
}

/// The inputs of outer JOINs, by their SELECT, that the tests need: where such an input is NULL, no
/// row passes them all.
struct Needs<'a> {
    selects: Vec<&'a SQLiteSelect>,
    open: &'a [bool],
    /// The answers for the columns of the relations, so that each is looked at once.
    seen: BTreeMap<(usize, usize, bool), BTreeSet<(usize, i64)>>,
    found: BTreeSet<(usize, i64)>,
}

impl<'a> Needs<'a> {
    /// Adds what `test` needs, which the SELECT `at` runs.
    fn test(&mut self, at: usize, test: Option<&SQLiteExpression>) {
        let of = &mut |column: &SQLiteColumn, null| self.column(at, column, null);
        let found = test.map(|test| needed(test, false, of));
        self.found.extend(found.into_iter().flatten());
    }

    /// The inputs without which `column` is not true, or, for `null`, without which it is NULL:
    /// its own, and those in the relations that compute it and are `open`.
    fn column(&mut self, at: usize, column: &SQLiteColumn, null: bool) -> BTreeSet<(usize, i64)> {
        let select: &'a SQLiteSelect = self.selects[at];
        let mut found = BTreeSet::new();
        for value in select.given(column) {
            if let E::SQLiteColumn(column) = value {
                found.extend(self.column(at, column, null));
            }
        }
        if select.joins.iter().any(|join| join.kind != "INNER") {
            found.insert((at, column.input));
        }
        let relation = select.relation_column(column);
        if let Some((relation, field)) = relation.filter(|(relation, _)| self.open[*relation]) {
            let key = (relation, field, null);
            if !self.seen.contains_key(&key) {
                let value = &self.selects[relation].results[field].value;
                let below = needed(value, null, &mut |column, null| {
                    self.column(relation, column, null)
                });
                self.seen.insert(key, below);
            }
            found.extend(&self.seen[&key]);
        }
        found
    }
}

/// The JOINs of each SELECT that add no row with NULL for one side, or whose NULL rows a later test
/// leaves out: one in the `where`, in the `on` of a later JOIN of these, or, for a relation that is
/// `open`, in its reader. Each stands for an INNER one, also for SQLite.
fn narrow(ast: &SQLiteSelect, open: &[bool]) -> Vec<BTreeSet<usize>> {
    let selects: Vec<_> = ast.selects().collect();
    let mut narrow = vec![BTreeSet::new(); selects.len()];
    let mut needs = Needs {
        selects,
        open,
        seen: BTreeMap::new(),
        found: BTreeSet::new(),
    };
    // A relation stands before its reader.
    for (at, narrow) in narrow.iter_mut().enumerate().rev() {
        let select = needs.selects[at];
        needs.test(at, select.r#where.as_ref());
        for (last, join) in select.joins.iter().enumerate().rev() {
            let needed = |input| needs.found.contains(&(at, count(input)));
            let found = match join.kind.as_str() {
                "INNER" => true,
                "LEFT" => needed(last + 1),
                "RIGHT" => (0..=last).any(needed),
                "FULL" => needed(last + 1) && (0..=last).any(needed),
                _ => false,
            };
            if found {
                narrow.insert(last + 1);
                needs.test(at, join.on.as_ref());
            }
        }
    }
    narrow
}

/// The relations in which a test of their one reader leaves out rows as in the reader itself, and
/// SQLite runs it there: those not `stored` whose rows no other one of their rows changes. It runs
/// it in each operand of a set operation that numbers no copies.
fn open(ast: &SQLiteSelect, stored: &[bool]) -> Vec<bool> {
    (ast.relations.iter().zip(stored))
        .map(|(SQLiteRelation { select, .. }, stored)| {
            !stored
                && (select.set.as_ref()).map_or_else(|| select.unlimited(), |set| !set.numbers())
        })
        .collect()
}

/// The SELECTs whose rows a JOIN or an `EXISTS` looks for, also in what reads them.
fn looked_for(ast: &SQLiteSelect) -> BTreeSet<usize> {
    let mut found = BTreeSet::new();
    let selects: Vec<_> = ast.selects().collect();
    // A reader stands behind what it reads.
    for (at, select) in selects.iter().enumerate().rev() {
        let tests = select.set.is_none() && !select.nested.is_empty();
        if found.contains(&at) || !select.joins.is_empty() || tests {
            found.extend(select.reads.values());
        }
    }
    found
}

/// Up to [`COMPOUND`] of the tables whose rows the first operand of the set operation that `select`
/// reads is made of.
fn first_tables<'a>(ast: &'a SQLiteSelect, select: &'a SQLiteSelect) -> BTreeSet<&'a str> {
    let mut tables: BTreeSet<_> = (select.nested.iter().take(1))
        .map(|input| input.table.as_str())
        .collect();
    let mut open: Vec<_> = select.reads.get(&1).into_iter().collect();
    let mut seen = BTreeSet::new();
    while let Some(at) = open.pop() {
        if seen.insert(at) {
            let below = &ast.relations[*at].select;
            tables.insert(&below.table);
            tables.extend(below.joins.iter().map(|join| join.table.as_str()));
            // The operands of a set that are sources are inputs of its own.
            let operands = below.nested.iter().filter(|_| below.set.is_some());
            tables.extend(operands.map(|operand| operand.table.as_str()));
            open.extend(below.below());
        }
    }
    tables.remove("");
    tables.into_iter().take(COMPOUND).collect()
}

/// Which relations SQLite writes into their readers and then moves the inputs of: those not `stored`
/// whose rows are rows of their inputs, or of the operands of a UNION ALL. It can write one with a
/// RIGHT or FULL JOIN in too.
fn taken(relations: &[SQLiteRelation], stored: &[bool]) -> Vec<bool> {
    let outer = |join: &Arc<SQLiteJoin>| matches!(join.kind.as_str(), "RIGHT" | "FULL");
    (relations.iter().zip(stored))
        .map(|(SQLiteRelation { select, .. }, stored)| {
            !stored
                && (select.row_wise() && !select.joins.iter().any(outer)
                    || select.union_all().is_some())
        })
        .collect()
}

/// Whether SQLite, which writes a relation with LEFT JOINs into its reader, must read the FROM
/// input of the relation before the rows of `column`. A reader that finds the relation by it alone
/// takes the product of both. SQLite reads no right side of a LEFT JOIN before the left one, but
/// where a comparison that no NULL passes makes it an INNER JOIN. `found` says that a reader of
/// this SELECT compares the column so, and `fixed` that the SQL writes the JOIN of the relation as
/// CROSS JOIN. SQLite then reads no input after an outer JOIN in the relation before the FROM one.
fn late(
    relations: &[SQLiteRelation],
    taken: &[bool],
    behind: &[BTreeSet<usize>],
    select: &SQLiteSelect,
    column: &SQLiteColumn,
    found: bool,
    fixed: bool,
) -> bool {
    let input = index(column.input, select.inputs().len());
    let Some(at) = select.reads.get(&input).filter(|at| taken[**at]) else {
        return false;
    };
    let below = &relations[*at].select;
    let result = &below.results[index(column.field, below.results.len())];
    let E::SQLiteColumn(own) = &result.value else {
        return false;
    };
    let field = |column: &SQLiteColumn| (column.input, column.field);
    let found = found || strict(select, &inner(select), field).contains(&field(column));
    if below.set.is_some() {
        return (below.given(own).into_iter()).any(|value| {
            matches!(value, E::SQLiteColumn(own)
                if late(relations, taken, behind, below, own, found, fixed))
        });
    }
    let own_input = index(own.input, below.joins.len() + 1);
    // SQLite looks at the inputs in their order: it makes a LEFT JOIN an INNER one, or takes a
    // relation in and starts again. The `on` of the first can so change the JOINs before it.
    let mut inner = inner(below);
    let mut open: BTreeSet<_> = (1..=below.joins.len())
        .filter(|alias| below.reads.get(alias).is_some_and(|at| taken[*at]))
        .collect();
    let mut again = true;
    while again {
        again = false;
        for alias in 1..=below.joins.len() {
            if (found && alias == own_input)
                || strict(below, &inner, |column| column.input).contains(&count(alias))
            {
                inner.insert(alias);
            }
            if open.remove(&alias) {
                again = true;
                break;
            }
        }
    }
    // Whether SQLite can go from each input to the FROM input by the tests alone: by an `==` on a
    // field, and over no CROSS JOIN, also none that `behind` makes.
    let mut free = vec![true];
    for (alias, join) in (1..=own_input).zip(&below.joins) {
        let linked = (join.on.as_ref()).is_some_and(|on| {
            (0..alias).any(|other| free[other] && !sought(on, count(other)).is_empty())
        });
        let moves = |alias| inner.contains(&alias) && !behind[*at].contains(&alias);
        free.push(linked && moves(alias) && (!fixed || (1..alias).all(moves)));
    }
    !free[own_input] || late(relations, taken, behind, below, own, found, fixed)
}

/// Where the values of a column come from.
#[derive(Clone, Copy, PartialEq)]
enum Origin {
    /// A column of a table, also of one that relations pass on.
    Table,
    /// The same of literal rows, whose columns have no type affinity.
    Values,
    /// The relation that computes it, and its position there.
    Computed(usize, usize),
}

impl Origin {
    /// That of a column which `select` reads. `origins` are those of the relations before it.
    fn of(origins: &[Vec<Self>], select: &SQLiteSelect, column: &SQLiteColumn) -> Self {
        let input = usize::try_from(column.input).unwrap_or(usize::MAX);
        match select.reads.get(&input).and_then(|at| origins.get(*at)) {
            Some(columns) => columns[index(column.field, columns.len())],
            None if select.values.contains_key(&input) => Self::Values,
            None => Self::Table,
        }
    }

    /// Those of the columns of each relation.
    fn relations(ast: &SQLiteSelect) -> Vec<Vec<Self>> {
        let mut origins: Vec<Vec<Self>> = Vec::new();
        for (at, SQLiteRelation { select, .. }) in ast.relations.iter().enumerate() {
            let columns = (select.results.iter().enumerate()).map(|(field, result)| {
                let computed = Self::Computed(at, field);
                match (&result.value, &select.set) {
                    // SQLite gives the column of a set operation an affinity if each operand has it.
                    (E::SQLiteColumn(own), Some(set)) => {
                        let zero = (set.columns.iter())
                            .any(|column| column.zero && count(column.position) == own.field);
                        let given = select.given(own);
                        let passes = |value: &&SQLiteExpression| passed(&origins, select, value);
                        match !zero && given.iter().all(passes) {
                            true => Self::Table,
                            false => computed,
                        }
                    }
                    (E::SQLiteColumn(below), None)
                        if !below.converts()
                            && select.grouping_sets.is_empty()
                            && !select.float_keys.contains(&(below.input, below.field))
                            && !select.float_picks.contains(&result.subject) =>
                    {
                        Self::of(&origins, select, below)
                    }
                    _ => computed,
                }
            });
            let columns = columns.collect();
            origins.push(columns);
        }
        origins
    }

    fn computed(self) -> bool {
        matches!(self, Self::Computed(..))
    }
}

/// Whether `value`, which `select` reads, is a column of a table as it stands.
fn passed(origins: &[Vec<Origin>], select: &SQLiteSelect, value: &SQLiteExpression) -> bool {
    matches!(value, E::SQLiteColumn(column)
        if !column.converts() && Origin::of(origins, select, column) == Origin::Table)
}

/// The `keys` by which the SELECT `at` sorts, groups or compares its rows that SQLite must not take
/// from the order of a table. Where a unique field of a table is one and another key reads another
/// input or a subquery, it sorts less for a product of the inputs, which keeps the order of that field, than for
/// rows that it finds by an index of its own. The product looks cheap where it expects few rows of
/// one input. Not a key by which a reader's `where` picks rows of a relation: an index of the
/// table finds them. None where an [`early`](SQLiteSelect::early) end keeps the order of the first
/// and SQLite needs no product for it ([`Order::keeps`]).
fn mixed(
    ast: &SQLiteSelect,
    stored: &[bool],
    at: usize,
    keys: &[&SQLiteExpression],
    early: bool,
) -> BTreeSet<usize> {
    let select = ast.selects().nth(at).unwrap_or(ast);
    let columns: Vec<_> = (keys.iter().enumerate())
        .filter_map(|(position, key)| match key {
            E::SQLiteColumn(key) if !key.converts() => Some((position, key)),
            _ => None,
        })
        .collect();
    if keys.len() < 2 || columns.is_empty() {
        return BTreeSet::new();
    }
    let picks = picked(ast);
    let picked = |key: &SQLiteColumn| {
        (select.results.iter().enumerate()).any(|(field, result)| {
            matches!(&result.value,
                E::SQLiteColumn(own) if (own.input, own.field) == (key.input, key.field))
                && picks.contains(&(at, field))
        })
    };
    let expected = expected(ast, stored);
    let taken = taken(&ast.relations, stored);
    let mut order = Order::of(ast, &taken, &expected, at);
    let read: BTreeSet<_> = keys.iter().flat_map(|key| order.read(at, key)).collect();
    // It stops late where a test leaves out rows before the last that it returns, but for a test that
    // reads the input of the first key alone, beside a subquery's own: SQLite runs it before it reads
    // the others. In a UNION ALL it reads the few rows for each row of every operand.
    let mut first = order.read(at, keys[0]);
    first.insert(usize::MAX);
    let parts: BTreeSet<_> = order.places.keys().map(|(part, _)| *part).collect();
    let stops = early
        && parts.into_iter().all(|part| {
            order.selects[part].set.is_none()
                && (order.selects[part].r#where.iter())
                    .all(|test| order.read(part, test).is_subset(&first))
        });
    let ties = if stops { order.unique() } else { Vec::new() };
    let sorts = |key: &SQLiteColumn| {
        order.place(at, key).is_some_and(|(place, unique)| {
            order.tables[place] && !(stops && order.keeps(place, unique, &ties))
        })
    };
    // The order of a table gives no value of a subquery either.
    let other = read.len() > 1
        || (keys.iter()).any(|key| subquery(key, &|column| recomputed(ast, select, column)));
    let mixed = order.small.contains(&true) && other;
    let mut found: BTreeSet<_> = (columns.into_iter())
        .filter(|(_, key)| mixed && sorts(key) && !picked(key))
        .map(|(position, _)| position)
        .collect();
    let sorts = select.group_by.is_empty() && select.distinct.is_none();
    if sorts && ast.selects().any(|select| select.union_all().is_some()) {
        for alias in select.reads.range(..=select.joins.len()) {
            found.extend(mixed_below(ast, stored, select, *alias.0, keys, early));
        }
    }
    found
}

/// The [`mixed`] ones of `keys`, by which `select` sorts its rows, in the relation that it reads as
/// `alias`: SQLite sorts each operand of a set operation that compares its rows, and writes the sort
/// of a reader into each operand of a UNION ALL.
fn mixed_below(
    ast: &SQLiteSelect,
    stored: &[bool],
    select: &SQLiteSelect,
    alias: usize,
    keys: &[&SQLiteExpression],
    early: bool,
) -> BTreeSet<usize> {
    let Some(at) = select.reads.get(&alias).copied().filter(|at| !stored[*at]) else {
        return BTreeSet::new();
    };
    let below = &ast.relations[at].select;
    let none = E::SQLiteLiteral(Arc::new(SQLiteLiteral {
        value: LiteralValue::None,
        subject: below.subject,
    }));
    let values: Vec<_> = (keys.iter())
        .map(|key| match key {
            E::SQLiteColumn(key) if key.input == count(alias) => {
                &below.results[index(key.field, below.results.len())].value
            }
            _ => &none,
        })
        .collect();
    if let Some(set) = below.union_all() {
        return ((1..).zip(&set.operands))
            .flat_map(|(alias, operand)| {
                let given = |value: &&SQLiteExpression| match value {
                    E::SQLiteColumn(own) => set.given(operand, own.field).map(lifted),
                    _ => None,
                };
                let values: Vec<_> = (values.iter())
                    .map(|value| given(value).unwrap_or(&none))
                    .collect();
                mixed_below(ast, stored, below, alias, &values, false)
            })
            .collect();
    }
    if !below.row_wise() || below.joins.is_empty() && below.reads.is_empty() {
        return BTreeSet::new();
    }
    mixed(ast, stored, at, &values, early)
}

/// The column behind `value`, which an operand of a set operation gives in the form of the others.
fn lifted(value: &SQLiteExpression) -> &SQLiteExpression {
    match value {
        E::SQLiteScaled(n) => &n.operand,
        E::SQLiteDecimal(n) => n.operands.first().unwrap_or(value),
        _ => value,
    }
}

/// The columns of the relations, each by its position there, by which the `where` of a reader picks
/// rows, also through a set operation, into whose operands SQLite copies the test where they number
/// no copies.
fn picked(ast: &SQLiteSelect) -> BTreeSet<(usize, usize)> {
    let mut found = BTreeSet::new();
    let selects: Vec<_> = ast.selects().collect();
    // A reader stands behind what it reads.
    for (at, select) in selects.iter().enumerate().rev() {
        if let Some(test) = &select.r#where {
            found.extend((columns(test).into_iter()).filter_map(|(input, field)| {
                let relation = select.reads.get(&usize::try_from(input).ok()?)?;
                Some((*relation, usize::try_from(field).ok()?))
            }));
        }
        if (select.set.as_ref()).is_some_and(|set| !set.numbers()) {
            for (field, result) in select.results.iter().enumerate() {
                if let E::SQLiteColumn(own) = &result.value
                    && found.contains(&(at, field))
                {
                    found.extend(
                        (select.given(own).into_iter()).filter_map(|value| match value {
                            E::SQLiteColumn(column) => select.relation_column(column),
                            _ => None,
                        }),
                    );
                }
            }
        }
    }
    found
}

/// The position of the first ORDER BY key of `select` of which SQLite 3.53.1 would lose the direction or
/// the place of NULL. Where the ORDER BY has the keys of the GROUP BY, and SQLite reads the rows of a
/// relation in the order of one of them, it returns the groups as they come and does not look which way
/// the relation sorts. With a `+` before one key the two lists differ, and SQLite sorts the groups. So
/// it does where they differ already, but two columns can be one of a relation further down.
fn turned(ast: &SQLiteSelect, stored: &[bool], select: &SQLiteSelect) -> Option<usize> {
    let keys = &select.order_by;
    // A NULLS word that moves NULL from SQLite's own place is another list too.
    let moved = |key: &Arc<SQLiteKey>| moves_null(key.way());
    if keys.len() != select.group_by.len() || keys.iter().any(moved) {
        return None;
    }
    let mut nodes = select.roots();
    let mut ordered = false;
    while let Some(node) = nodes.pop() {
        ordered |= matches!(&node, E::SQLiteAggregate(n)
            if !matches!(lookup(FUNCTIONS, &n.function), Some("COUNT" | "MIN" | "MAX")));
        nodes.extend(_children(&node));
    }
    keys.iter().position(|key| {
        let mut select = select;
        let mut value = select.key(key);
        // SQLite writes a relation into its reader, also one with a FULL JOIN, and drops an ORDER BY
        // without a LIMIT, but not that of one that groups, nor for an aggregate for which the order
        // can matter.
        while let E::SQLiteColumn(column) = value
            && !column.converts()
            && let Some((at, field)) = select.relation_column(column)
        {
            select = &ast.relations[at].select;
            value = &select.results[index(count(field), select.results.len())].value;
            let kept =
                ordered || stored[at] || select.limit.is_some() || !select.group_by.is_empty();
            if kept && !select.order_by.is_empty() {
                return select.order_by.iter().any(|below| {
                    let same = match (select.key(below), value) {
                        (E::SQLiteColumn(a), E::SQLiteColumn(b)) => {
                            (a.input, a.field) == (b.input, b.field)
                        }
                        (E::SQLiteColumn(_), _) | (_, E::SQLiteColumn(_)) => false,
                        _ => true,
                    };
                    same && below.way() != key.way()
                });
            }
            // It sorts the rows that a set operation compares by each column, NULL first.
            if select.set.as_ref().is_some_and(SQLiteSet::compares) {
                return key.way().0;
            }
            if stored[at] || !select.row_wise() {
                return false;
            }
        }
        false
    })
}

/// The outputs of a `distinct` that SQLite must not take from the order of a table: the [`mixed`]
/// ones, and those of the [`null_keys`](SQLiteSelect::null_keys) before an `early` end ([`skipped`]).
fn compared(
    ast: &SQLiteSelect,
    select: &SQLiteSelect,
    stored: &[bool],
    at: usize,
) -> BTreeSet<usize> {
    if select.distinct.is_none() {
        return BTreeSet::new();
    }
    let outputs: Vec<_> = select.results.iter().map(|result| &result.value).collect();
    let mut found = mixed(ast, stored, at, &outputs, select.early());
    if select.early() {
        found.extend(select.null_keys().filter_map(|(_, output)| output));
    }
    found
}

/// The `order by` keys of the SELECT `at` that stand with a `+`, without which SQLite 3.53.1 can lose
/// rows of a `distinct`. For a key that [moves NULL](SQLiteKey::moves_null) it reads an index in two
/// passes, one over the values and one over the NULLs. If the index sorts the outputs too, and
/// ANALYZE counted 12 rows or more for each of them, it jumps from value to value, and the jump that
/// finds no further one ends the read, also before the second pass. With the `+` SQLite sorts the
/// values that it finds. An `early` end needs the order of the index: there the output has the `+`
/// ([`compared`]), and nothing jumps. A `distinct` without an `order by` takes that of the relation
/// that SQLite writes into it.
fn skipped(ast: &SQLiteSelect, at: usize) -> BTreeSet<usize> {
    let select = ast.selects().nth(at).unwrap_or(ast);
    if select.distinct.is_some() {
        return (select.null_keys())
            .filter(|(_, output)| output.is_none() || !select.early())
            .map(|(position, _)| position)
            .collect();
    }
    let taken = (ast.selects().filter(|select| select.distinct.is_some())).any(|mut reader| {
        while reader.order_by.is_empty()
            && reader.joins.is_empty()
            && let Some(below) = reader.reads.get(&0)
            && ast.relations[*below].select.row_wise()
        {
            if *below == at {
                return true;
            }
            reader = &ast.relations[*below].select;
        }
        false
    });
    (select.order_by.iter().enumerate())
        .filter(|(_, key)| taken && key.moves_null())
        .map(|(position, _)| position)
        .collect()
}

/// The columns that each relation computes and by which SQLite can find rows: those that an `on`,
/// a WHERE or an `EXISTS` compares, and the keys of the rows before an asof JOIN, which joins a
/// source. It can start from either side of an INNER JOIN, and it makes one of an outer JOIN whose
/// NULL rows another test leaves out. One without a CAST would lose its index to a column that
/// another reader gives one. A relation that passes such a column on passes its affinity on. The
/// CAST of a column of a `distinct` keeps SQLite from the order of a table ([`mixed`]). For a column
/// of a set operation the relation that computes it in an operand writes the CAST, where there is
/// one: SQLite writes a reader into the operands of a UNION ALL, and an index holds only a column.
fn casts(ast: &SQLiteSelect, stored: &[bool]) -> Vec<BTreeSet<usize>> {
    let mut casts: Vec<_> = (ast.relations.iter().enumerate())
        .map(|(at, SQLiteRelation { select, .. })| compared(ast, select, stored, at))
        .collect();
    let origins = Origin::relations(ast);
    for select in ast.selects() {
        let mut found = |column: &SQLiteColumn| {
            let mut open = vec![Origin::of(&origins, select, column)];
            while let Some(origin) = open.pop() {
                let Origin::Computed(relation, field) = origin else {
                    continue;
                };
                let select = &ast.relations[relation].select;
                let value = &select.results[field].value;
                // The read of a `Decimal` is a CAST already.
                if matches!(value, E::SQLiteColumn(n) if n.cast()) || !casts[relation].insert(field)
                {
                    continue;
                }
                if let E::SQLiteColumn(own) = value {
                    open.extend(
                        (select.given(own).into_iter()).filter_map(|value| match value {
                            E::SQLiteColumn(n) if !n.converts() => {
                                Some(Origin::of(&origins, select, n))
                            }
                            _ => None,
                        }),
                    );
                }
            }
        };
        let on = select.joins.iter().filter_map(|join| join.on.as_ref());
        for test in on.chain(&select.r#where) {
            (0..=select.joins.len())
                .flat_map(|input| sought(test, count(input)))
                .for_each(|(column, _)| found(column));
        }
        for (_, keys) in select
            .joins
            .iter()
            .filter_map(|join| join.latest.split_last())
        {
            keys.iter().for_each(|key| found(&key.earlier));
        }
        let mut open = select.roots();
        while let Some(node) = open.pop() {
            if let E::SQLiteExists(n) = &node
                && let Some(predicate) = &n.predicate
            {
                (sought(predicate, n.input).into_iter()).for_each(|(column, _)| found(column));
            }
            open.extend(_children(&node));
        }
    }
    casts
}

/// How SQLite reads a relation.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Rows {
    /// Its rows are rows of its tables.
    Joined,
    /// SQLite computes it by itself.
    Whole,
    /// It groups, of which SQLite expects at most 100 rows, or a test keeps those with one value
    /// of a window, of which it expects 20.
    Few,
}

/// How a test asks for one value of a column.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Asks {
    /// It is the test, a `Bool`.
    True,
    /// It equals a value that reads no input.
    Value,
    /// It equals a `Bool` constant, as at least half of the rows of one of its two values do.
    Bool,
}

/// The inputs of which a test keeps the rows with one value of a window, or with one `Bool` of a
/// relation that SQLite computes by itself. SQLite takes both for few rows.
struct Picks<'a> {
    selects: Vec<&'a SQLiteSelect>,
    /// The relations in which SQLite runs a test of the reader.
    open: Vec<bool>,
    /// The answers for the columns of the relations, so that each is looked at once.
    seen: BTreeMap<(usize, usize, Asks, bool), bool>,
    /// These inputs of each SELECT.
    found: Vec<BTreeSet<usize>>,
}

impl Picks<'_> {
    /// Whether `test` keeps such rows of an input of the SELECT `at`, which runs it where `runs`.
    fn test(&mut self, at: usize, test: &SQLiteExpression, runs: bool) -> bool {
        match test {
            E::SQLiteLogical(n) if n.operator == "AND" => {
                let left = self.test(at, &n.left, runs);
                self.test(at, &n.right, runs) || left
            }
            E::SQLiteColumn(n) => self.column(at, n, Asks::True, runs),
            _ => (equated(test).into_iter())
                .filter(|(_, value)| !reads(value, &|_| true))
                .fold(false, |found, (column, value)| {
                    let asks = match value {
                        E::SQLiteLiteral(n) if matches!(n.value, LiteralValue::Bool(_)) => {
                            Asks::Bool
                        }
                        _ => Asks::Value,
                    };
                    self.column(at, column, asks, runs) || found
                }),
        }
    }

    /// The same for a test of one column. Each SELECT on the way to the window has such an input:
    /// SQLite writes the relations between into their readers.
    fn column(&mut self, at: usize, column: &SQLiteColumn, asks: Asks, runs: bool) -> bool {
        fn windowed(node: &SQLiteExpression) -> bool {
            matches!(node, E::SQLiteWindow(_)) || _children(node).iter().any(windowed)
        }
        let Some((relation, field)) = self.selects[at].relation_column(column) else {
            return false;
        };
        let below = runs && self.open[relation];
        let key = (relation, field, asks, below);
        let found = self.seen.get(&key).copied().unwrap_or_else(|| {
            let select = self.selects[relation];
            let found = match &select.results[field].value {
                E::SQLiteColumn(own) if select.set.is_some() => (select.given(own).into_iter())
                    .fold(false, |found, value| match value {
                        E::SQLiteColumn(n) => self.column(relation, n, asks, below) || found,
                        _ => found,
                    }),
                value if asks == Asks::True => self.test(relation, value, below),
                E::SQLiteColumn(n) => self.column(relation, n, asks, below),
                value => windowed(value),
            };
            found || (asks == Asks::Bool && !select.row_wise())
        });
        self.seen.insert(key, found);
        if found && runs {
            self.found[at].extend(usize::try_from(column.input));
        }
        found
    }
}

/// What SQLite expects of the relations and the inputs that it reads.
struct Expected {
    rows: Vec<Rows>,
    /// The inputs of each SELECT of which it expects few rows, however many they have.
    few: Vec<BTreeSet<usize>>,
    /// The JOINs of each SELECT that stand for an INNER one ([`narrow`]).
    narrow: Vec<BTreeSet<usize>>,
    origins: Vec<Vec<Origin>>,
}

/// `stored` says which relations SQLite computes once, before anything reads them.
fn expected(ast: &SQLiteSelect, stored: &[bool]) -> Expected {
    let open = open(ast, stored);
    let narrow = narrow(ast, &open);
    let selects: Vec<_> = ast.selects().collect();
    let found = vec![BTreeSet::new(); selects.len()];
    let seen = BTreeMap::new();
    let mut picks = Picks {
        selects,
        open,
        seen,
        found,
    };
    let mut rows: Vec<Rows> = Vec::new();
    for (at, select) in ast.selects().enumerate() {
        let on = (narrow[at].iter()).filter_map(|alias| select.joins[*alias - 1].on.as_ref());
        let picked = (on.chain(&select.r#where))
            .filter(|test| picks.test(at, test, true))
            .count();
        let own = match select {
            _ if !select.group_by.is_empty()
                || (select.qualify.as_ref()).is_some_and(|test| test.operator == "=")
                || picked > 0 =>
            {
                Rows::Few
            }
            _ if !select.row_wise() => Rows::Whole,
            _ => Rows::Joined,
        };
        let below = select.reads.values().map(|below| rows[*below]);
        rows.push(below.fold(own, Ord::max));
    }
    let mut few = picks.found;
    for (select, few) in ast.selects().zip(&mut few) {
        few.extend(
            (select.reads.range(..=select.joins.len()))
                .filter(|(_, relation)| rows[**relation] == Rows::Few)
                .map(|(input, _)| *input),
        );
        // The rows of a set operation are those of its operands.
        if select.set.is_some()
            && (!few.is_empty() || (select.reads.values()).any(|below| rows[*below] == Rows::Few))
        {
            few.insert(0);
        }
    }
    Expected {
        rows,
        few,
        narrow,
        origins: Origin::relations(ast),
    }
}

/// Whether no index of a table holds the values that the rows of `input` are joined by.
fn unindexed(origins: &[Vec<Origin>], select: &SQLiteSelect, input: usize) -> bool {
    (select.joins.iter().filter_map(|join| join.on.as_ref()))
        .flat_map(|on| sought(on, count(input)))
        .any(|(column, _)| Origin::of(origins, select, column).computed())
}

/// An input in a FROM clause.
#[derive(Clone)]
struct Step<'a> {
    input: usize,
    /// The kind of the JOIN. Empty for the first input.
    kind: &'a str,
    /// Its `on`, in parts where the inputs stand in another order than in the source, each with the
    /// JOIN that has it there.
    tests: Vec<(usize, &'a SQLiteExpression)>,
}

impl Step<'_> {
    /// Whether it gives a row of the inputs before it that has no partner.
    fn outer(&self) -> bool {
        matches!(self.kind, "LEFT" | "FULL")
    }

    /// Whether SQLite takes the JOIN for an INNER one, where those of the source in `narrow` are.
    fn inner(&self, narrow: &BTreeSet<usize>) -> bool {
        !self.tests.is_empty() && (self.kind == "INNER" || narrow.contains(&self.input))
    }
}

/// How the SQL writes the FROM clause of each SELECT.
struct Written<'a> {
    /// The inputs that must stand behind those before them.
    behind: Vec<BTreeSet<usize>>,
    steps: Vec<Vec<Step<'a>>>,
}

/// An `==` that finds the rows of an input by a value of others.
struct Tie {
    /// The input with which it stands.
    on: (usize, usize),
    /// The input, as its place in the list of [`Order`].
    place: usize,
    /// The inputs that the value reads.
    from: BTreeSet<usize>,
    /// Whether a relation computes the column, and the other one.
    computed: (bool, bool),
}

/// The inputs of one SELECT as SQLite sees them, in their order: those of a relation that it writes
/// into its reader stand in the place of the relation. It moves an INNER JOIN before others, and
/// starts from an input of which it expects few rows. It then pairs these with the rows of another
/// input that no test ties to them. So it can start from one of these inputs alone, where each other
/// that it can move is found by the values of that one. The JOINs that `behind` names must stand
/// behind the inputs before them, where SQLite keeps a CROSS JOIN. SQLite would also pair the few
/// rows with the inputs of a relation before the one by which its reader finds it, so beside few
/// rows the relation begins with that input.
struct Order<'a, 'b> {
    selects: Vec<&'a SQLiteSelect>,
    taken: &'b [bool],
    expected: &'b Expected,
    /// The places of each input of a SELECT, and its relation if SQLite writes it into the reader.
    places: BTreeMap<(usize, usize), (Range<usize>, Option<usize>)>,
    /// Whether SQLite expects few rows of the input at a place, and whether it is a table.
    small: Vec<bool>,
    tables: Vec<bool>,
    ties: Vec<Tie>,
    /// The inputs that a column of a relation reads, so that each is looked at once.
    seen: BTreeMap<(usize, usize), BTreeSet<usize>>,
    /// The inputs that must stand behind those before them, and their places.
    written: Written<'a>,
    after: BTreeSet<usize>,
    /// The inputs before the next one that SQLite can move, and the one of few rows among them.
    free: Vec<usize>,
    start: Option<Range<usize>>,
    /// The place of the last `cross join`. What follows that stays behind the inputs before it, by
    /// itself, and can stand before it.
    crossed: usize,
    /// The JOINs of the relations around the next input, but for one that SQLite starts from.
    around: Vec<(usize, usize)>,
}

/// The inputs of `select` as the source has them.
fn authored(select: &SQLiteSelect) -> Vec<Step<'_>> {
    let from = Step {
        input: 0,
        kind: "",
        tests: Vec::new(),
    };
    let joins = (1..).zip(&select.joins).map(|(input, join)| Step {
        input,
        kind: &join.kind,
        tests: join.on.iter().map(|on| (input, on)).collect(),
    });
    std::iter::once(from).chain(joins).collect()
}

impl<'a, 'b> Order<'a, 'b> {
    /// The inputs of the SELECT `at` in order.
    fn of(ast: &'a SQLiteSelect, taken: &'b [bool], expected: &'b Expected, at: usize) -> Self {
        let mut steps = ast.selects().map(authored).collect();
        loop {
            let mut order = Self::with(ast, taken, expected, at, steps);
            let next = (order.elsewhere()).find_map(|(at, steps)| Some((at, steps?)));
            let Some((relation, sequence)) = next else {
                order.walk(at, true);
                return order;
            };
            steps = order.written.steps;
            steps[relation] = sequence;
        }
    }

    fn with(
        ast: &'a SQLiteSelect,
        taken: &'b [bool],
        expected: &'b Expected,
        at: usize,
        steps: Vec<Vec<Step<'a>>>,
    ) -> Self {
        let mut order = Self {
            selects: ast.selects().collect(),
            taken,
            expected,
            places: BTreeMap::new(),
            small: Vec::new(),
            tables: Vec::new(),
            ties: Vec::new(),
            seen: BTreeMap::new(),
            written: Written {
                behind: vec![BTreeSet::new(); ast.relations.len() + 1],
                steps,
            },
            after: BTreeSet::new(),
            free: Vec::new(),
            start: None,
            crossed: 0,
            around: Vec::new(),
        };
        order.list(at);
        let parts: BTreeSet<_> = order.places.keys().map(|(at, _)| *at).collect();
        for at in parts {
            order.tie(at);
        }
        order
    }

    fn list(&mut self, at: usize) {
        let select = self.selects[at];
        let narrow = &self.expected.narrow[at];
        for (n, step) in self.written.steps[at].clone().into_iter().enumerate() {
            let (input, first) = (step.input, self.small.len());
            let moves = n == 0 || step.inner(narrow);
            let relation = (select.reads.get(&input).copied())
                .filter(|relation| moves && self.taken[*relation]);
            if let Some(relation) = relation {
                self.list(relation);
            } else {
                self.small.push(self.expected.few[at].contains(&input));
                self.tables.push(!select.reads.contains_key(&input));
            }
            let places = first..self.small.len();
            self.places.insert((at, input), (places, relation));
        }
    }

    fn tie(&mut self, at: usize) {
        let select = self.selects[at];
        let origins = &self.expected.origins;
        let computes = |column: &SQLiteColumn| Origin::of(origins, select, column).computed();
        let mut ties = Vec::new();
        let steps =
            (self.written.steps[at].iter()).filter(|step| step.inner(&self.expected.narrow[at]));
        for step in steps {
            for (column, value) in step.tests.iter().flat_map(|(_, on)| equated(on)) {
                let other = matches!(value, E::SQLiteColumn(other) if computes(other));
                ties.push((step.input, column, value, (computes(column), other)));
            }
        }
        for (input, column, value, computed) in ties {
            let from = self.read(at, value);
            if let Some((place, _)) = self.place(at, column)
                && !from.is_empty()
                && !from.contains(&place)
            {
                self.ties.push(Tie {
                    on: (at, input),
                    place,
                    from,
                    computed,
                });
            }
        }
    }

    /// The place of the input whose column `column` is, and whether it is a unique field of a table.
    /// None for one that a relation computes.
    fn place(&self, at: usize, column: &SQLiteColumn) -> Option<(usize, bool)> {
        let input = usize::try_from(column.input).ok()?;
        let (places, relation) = self.places.get(&(at, input))?;
        let Some(relation) = relation else {
            let unique = &self.selects[at].unique;
            return Some((places.start, unique.contains(&(column.input, column.field))));
        };
        let results = &self.selects[*relation].results;
        match &results[index(column.field, results.len())].value {
            E::SQLiteColumn(below) if !below.converts() => self.place(*relation, below),
            _ => None,
        }
    }

    /// The places of the inputs that `node` reads.
    fn read(&mut self, at: usize, node: &SQLiteExpression) -> BTreeSet<usize> {
        let E::SQLiteColumn(column) = node else {
            return (_children(node).iter())
                .flat_map(|child| self.read(at, child))
                .collect();
        };
        let input = index(column.input, self.selects[at].inputs().len());
        match self.places.get(&(at, input)).cloned() {
            Some((_, Some(relation))) => {
                let results = &self.selects[relation].results;
                let field = index(column.field, results.len());
                if let Some(found) = self.seen.get(&(relation, field)) {
                    return found.clone();
                }
                let found = self.read(relation, &results[field].value);
                self.seen.insert((relation, field), found.clone());
                found
            }
            Some((places, None)) => places.collect(),
            // An input of an EXISTS.
            None => BTreeSet::from([usize::MAX]),
        }
    }

    /// The tables of which the `on` of a JOIN finds one row by a unique field, and the inputs that
    /// it reads for that.
    fn unique(&mut self) -> Vec<(usize, BTreeSet<usize>)> {
        let parts: BTreeSet<_> = self.places.keys().map(|(part, _)| *part).collect();
        let mut ties = Vec::new();
        for part in parts {
            let select = self.selects[part];
            for on in select.joins.iter().filter_map(|join| join.on.as_ref()) {
                for (column, value) in equated(on) {
                    if let Some((place, true)) = self.place(part, column) {
                        ties.push((place, self.read(part, value)));
                    }
                }
            }
        }
        ties
    }

    /// Whether SQLite can keep the order of a field of the table at `place` while it finds the rows
    /// of a relation by an index that it builds. It cannot where the field is `unique` and each row
    /// finds one row of each other table: it then keeps that order for a product alone.
    fn keeps(&self, place: usize, unique: bool, ties: &[(usize, BTreeSet<usize>)]) -> bool {
        let mut one: BTreeSet<_> = (0..self.tables.len())
            .filter(|other| *other == place || !self.tables[*other])
            .collect();
        while let Some((next, _)) =
            (ties.iter()).find(|(found, from)| !one.contains(found) && from.is_subset(&one))
        {
            one.insert(*next);
        }
        !unique || one.len() < self.tables.len()
    }

    /// The ties of a JOIN that find the rows of its input by those before it.
    fn own(&self, on: (usize, usize)) -> Vec<&Tie> {
        let places = &self.places[&on].0;
        let before = |tie: &Tie| tie.from.iter().all(|from| *from < places.start);
        (self.ties.iter())
            .filter(|tie| tie.on == on && places.contains(&tie.place) && before(tie))
            .collect()
    }

    /// Whether SQLite finds the rows of the inputs `found` by an index over values of `from` alone.
    fn finds(&self, found: &Range<usize>, from: &Range<usize>) -> bool {
        (self.ties.iter()).any(|tie| {
            found.contains(&tie.place) && tie.from.iter().all(|place| from.contains(place))
        })
    }

    /// The relations beside an input of few rows that begin before the first input by which their
    /// reader finds them, the outermost first, whose readers stand last. Each with its inputs from
    /// that one on, if they can stand so.
    fn elsewhere(&self) -> impl Iterator<Item = (usize, Option<Vec<Step<'a>>>)> {
        let few = self.small.contains(&true);
        (self.places.keys().rev().filter(move |_| few)).filter_map(|on| {
            let place = self.own(*on).iter().map(|tie| tie.place).min()?;
            let mut at = self.places[on].1?;
            loop {
                let input = (0..=self.selects[at].joins.len())
                    .find(|input| self.places[&(at, *input)].0.contains(&place))?;
                if self.written.steps[at][0].input != input {
                    return Some((at, self.sequence(at, input)));
                }
                at = self.places[&(at, input)].1?;
            }
        })
    }

    /// The inputs of the SELECT `at` from `first` on: each is the next one in the source of which an
    /// index finds the rows by those before it, or else one that a test ties to them. A JOIN that can
    /// add a row for those before it keeps its place, and so do the ones after it. None where a test
    /// could stand nowhere, as those of an outer JOIN that came first, and for a SELECT that has such
    /// steps already.
    fn sequence(&self, at: usize, first: usize) -> Option<Vec<Step<'a>>> {
        let narrow = &self.expected.narrow[at];
        let steps = &self.written.steps[at];
        let end = (steps.iter().skip(1))
            .take_while(|step| step.inner(narrow) || step.kind == "LEFT" && !step.tests.is_empty())
            .count();
        if steps[0].input != 0 || first > end || !steps[first].inner(narrow) {
            return None;
        }
        let inputs = |on: &SQLiteExpression| -> BTreeSet<usize> {
            let input = |input: &usize| reads(on, &|column| column.input == count(*input));
            (0..=end).filter(input).collect()
        };
        let mut open: Vec<_> = (steps[1..=end].iter())
            .filter(|step| step.inner(narrow))
            .flat_map(|step| step.tests.iter().map(|(join, on)| (*join, *on)))
            .flat_map(|(join, on)| conjuncts(on).into_iter().map(move |part| (join, part)))
            .map(|(join, part)| (inputs(part), (join, part)))
            .collect();
        let mut before = BTreeSet::from([first]);
        let mut found = vec![Step {
            input: first,
            kind: "",
            tests: Vec::new(),
        }];
        while found.len() <= end {
            // The next steps that can stand here, and whether an index finds the rows of each.
            let step = |input: usize| {
                let stands = |inputs: &BTreeSet<usize>| {
                    (inputs.iter()).all(|other| *other == input || before.contains(other))
                };
                let own = &steps[input];
                if input > 0 && !own.inner(narrow) {
                    let holds = own.tests.iter().all(|(_, on)| stands(&inputs(on)));
                    return holds.then(|| (true, own.clone()));
                }
                let here = || open.iter().filter(|(inputs, _)| stands(inputs));
                let tests: Vec<_> = here().map(|(_, test)| *test).collect();
                let sought = (tests.iter())
                    .flat_map(|(_, on)| sought(on, count(input)))
                    .any(|(column, _)| self.place(at, column).is_some());
                let step = Step {
                    input,
                    kind: "INNER",
                    tests,
                };
                (here().any(|(inputs, _)| inputs.contains(&input))).then_some((sought, step))
            };
            let (_, next) = (0..=end)
                .filter(|input| !before.contains(input))
                .filter_map(step)
                .min_by_key(|(found, _)| !found)?;
            before.insert(next.input);
            if next.kind == "INNER" {
                open.retain(|(inputs, _)| !inputs.is_subset(&before));
            }
            found.push(next);
        }
        found.extend_from_slice(&steps[end + 1..]);
        open.is_empty().then_some(found)
    }

    /// Whether the JOIN `on` must stand behind the inputs before it.
    fn waits(&self, on: (usize, usize), small: bool) -> bool {
        let places = &self.places[&on].0;
        let own = self.own(on);
        // SQLite would find the rows by an index of a table over the plain columns alone.
        let ways: BTreeSet<_> = own.iter().map(|tie| tie.computed).collect();
        // So it would by the values of one input before it reads another that keeps fewer rows: the
        // last one that stands behind, or the one that it starts from.
        let last = |tie: &&Tie| tie.from.intersection(&self.after).max().copied();
        let last = own.iter().filter_map(last).max().map(|last| last..last + 1);
        let split = (last.iter().chain(&self.start)).any(|input| {
            let reads = |tie: &&Tie| tie.from.iter().any(|from| input.contains(from));
            own.iter().any(reads) && !own.iter().all(reads)
        });
        // No index of a table holds the values of a column that a relation computes.
        let loose =
            |place: usize| (self.ties.iter()).any(|tie| tie.place == place && tie.computed.0);
        let start = self
            .start
            .iter()
            .filter(|start| small || !self.finds(places, start));
        let free = (self.free.iter()).filter(|place| {
            small && (loose(**place) || !self.finds(&(**place..**place + 1), places))
        });
        // A relation around the JOIN and not around the other input must be found by an input before
        // the JOIN, or the inputs before it would pair with those outside.
        let apart = |other: usize| {
            self.around.iter().all(|around| {
                self.places[around].0.start <= other
                    || (self.own(*around).iter()).any(|tie| tie.place < places.start)
            })
        };
        let paired = (start.map(|start| start.start))
            .chain(free.copied())
            .any(apart);
        (ways.len() > 1 || split || (paired && !own.is_empty()))
            && !(own.iter()).any(|tie| tie.from.range(..self.crossed).next().is_some())
    }

    /// Goes through the inputs of the SELECT `at`. `free` says whether SQLite can move its first.
    fn walk(&mut self, at: usize, free: bool) {
        let narrow = &self.expected.narrow[at];
        for (place, step) in self.written.steps[at].clone().into_iter().enumerate() {
            let input = step.input;
            let on = (at, input);
            let (places, relation) = self.places[&on].clone();
            let small = self.small[places.clone()].contains(&true);
            let mut free = free;
            if place > 0 {
                if !step.inner(narrow) {
                    if step.kind == "CROSS" {
                        (self.free, self.start, self.crossed) = (Vec::new(), None, places.start);
                    }
                    continue;
                }
                free = !self.waits(on, small);
                if !free {
                    self.written.behind[at].insert(input);
                }
            }
            match relation {
                // SQLite starts from the relation, whatever stands before it.
                Some(relation) if place > 0 && small && free => {
                    let around = std::mem::take(&mut self.around);
                    let before = std::mem::take(&mut self.free);
                    self.walk(relation, true);
                    self.free.extend(before);
                    self.around = around;
                }
                Some(relation) => {
                    let around = self.around.len();
                    self.around.extend((place > 0).then_some(on));
                    self.walk(relation, free);
                    self.around.truncate(around);
                }
                None if free => self.free.push(places.start),
                None => {}
            }
            if place > 0 && !free {
                self.after.extend(places);
            } else if small && free {
                self.start = Some(places);
            }
        }
    }
}

/// Which relations SQLite computes once, before anything reads them.
fn stored(ast: &SQLiteSelect) -> Vec<bool> {
    (ast.relations.iter())
        .map(|relation| relation.materialized)
        .collect()
}

/// The FROM clause of each SELECT, and its JOINs that stand for an INNER one ([`narrow`]).
fn written(ast: &SQLiteSelect) -> (Written<'_>, Vec<BTreeSet<usize>>) {
    let stored = stored(ast);
    let taken = taken(&ast.relations, &stored);
    let expected = expected(ast, &stored);
    let selects = ast.relations.len() + 1;
    let mut written = Written {
        behind: vec![BTreeSet::new(); selects],
        steps: vec![Vec::new(); selects],
    };
    for at in (0..selects).rev() {
        // One that SQLite writes into its reader stands in the order of that.
        if written.steps[at].is_empty() {
            let order = Order::of(ast, &taken, &expected, at);
            for (part, _) in order.places.keys() {
                written.behind[*part].clone_from(&order.written.behind[*part]);
                written.steps[*part].clone_from(&order.written.steps[*part]);
            }
        }
    }
    (written, expected.narrow)
}

/// Whether `node` holds a check, also one in an aggregate, which its repeats leave out.
fn repeats(node: &SQLiteExpression) -> bool {
    match node {
        _ if checks(node) => true,
        E::SQLiteAggregate(n)
            if n.function.starts_with("float_") || n.function.ends_with("split_sum") =>
        {
            true
        }
        _ => _children(node).iter().any(repeats),
    }
}

/// Whether SQLite reads the SQL of `node`, as a key of a SELECT, as the number of a column.
pub(super) fn ordinal(node: &SQLiteExpression) -> bool {
    folded(node).is_some()
}

/// `node` without the signs before it.
fn unsigned(node: &SQLiteExpression) -> &SQLiteExpression {
    match node {
        E::SQLiteNegative(n) => unsigned(&n.operand),
        E::SQLiteScalar(n) if n.function == "positive" => {
            n.arguments.first().map_or(node, unsigned)
        }
        _ => node,
    }
}

/// What SQLite's parser makes of the SQL of `node` where that is an integer under any signs:
/// whether it is not 0. So it reads a `Bool`, the NULL test of a literal, and an `AND` beside a 0.
fn folded(node: &SQLiteExpression) -> Option<bool> {
    match unsigned(node) {
        E::SQLiteLiteral(n) => match &n.value {
            LiteralValue::Int(value) => Some(value.decimal_unlimited() != "0"),
            LiteralValue::Bool(flag) => Some(*flag),
            _ => None,
        },
        E::SQLiteIsNull(n) => {
            let operand = unsigned(&n.operand);
            let literal = bare(operand) && !is_null(operand);
            (literal || folded(operand).is_some()).then_some(n.negated)
        }
        // A check in the right operand makes the SQL a CASE.
        E::SQLiteLogical(n) if n.operator == "AND" => {
            let mut sides = [&n.left, &n.right].into_iter();
            (sides.any(|side| folded(side) == Some(false)) && !checked(&n.right)).then_some(false)
        }
        _ => None,
    }
}

/// The column that `result`, the value of a result, shows as it stands, also through a `scalar`
/// read.
fn shows(result: &SQLiteExpression) -> Option<&Arc<SQLiteColumn>> {
    match result {
        E::SQLiteColumn(column) => Some(column),
        E::SQLiteRelationScalar(n) => Some(&n.column),
        _ => None,
    }
}

/// The function of a sum or a window `sum` of a `Decimal` that can leave signed 64 bits.
fn total(node: &SQLiteExpression) -> bool {
    let function = match node {
        E::SQLiteAggregate(n) => &n.function,
        E::SQLiteWindow(n) => &n.function,
        _ => return false,
    };
    function == "decimal_split_sum"
}

/// Whether the inner SELECT of a [`wrapped`] one writes the text of the result at `position`, which
/// is then exact past signed 64 bits: a total that no `qualify` reads, or a column that holds a text.
fn inside(ast: &SQLiteSelect, position: usize) -> bool {
    let value = &ast.results[position].value;
    if total(value) {
        return ast.qualify.as_ref().is_none_or(|q| q.position != position);
    }
    shows(value).is_some_and(|column| column.keeps_text()) && ast.shown(position)
}

/// Whether the SQL of `node` holds a subquery.
pub(super) fn subquery(
    node: &SQLiteExpression,
    recomputed: &impl Fn(&SQLiteColumn) -> bool,
) -> bool {
    matches!(
        node,
        E::SQLiteExists(_) | E::SQLiteRelationMembership(_) | E::SQLiteRelationScalar(_)
    ) || recipe(node)
        || writes_again(node, recomputed)
        || (_children(node).iter()).any(|child| subquery(child, recomputed))
}

/// Whether the SQL of `node` itself is one of a recipe, which a repeat would compute again.
fn recipe(node: &SQLiteExpression) -> bool {
    matches!(node, E::SQLiteDecimal(n) if !matches!(n.recipe, Recipe::Constant(_)))
}

/// Whether `node` holds one.
fn computes(node: &SQLiteExpression) -> bool {
    recipe(node) || _children(node).iter().any(computes)
}

/// Whether `node` is a literal.
fn bare(node: &SQLiteExpression) -> bool {
    match node {
        E::SQLiteLiteral(_) => true,
        E::SQLiteDecimal(n) => matches!(n.recipe, Recipe::Constant(_)),
        E::SQLiteNegative(n) => bare(&n.operand),
        _ => false,
    }
}

/// `node`, an operation that repeats its operands or that SQLite can decide by one of them alone,
/// over `operands` in place of its own; None for any other node, and one whose operands hold no
/// recipe. So each recipe runs once for each row, and fails beside a NULL too. A range and a list
/// keep what stands after their value, since what comes first can decide them. A time call that
/// [writes](writes_again) a [`recomputed`] column several times stands so as well: a chain of
/// relations that each move the time of the one before would else take six times as long with each.
fn staged(
    node: &SQLiteExpression,
    recomputed: &impl Fn(&SQLiteColumn) -> bool,
) -> Option<(SQLiteExpression, Vec<SQLiteExpression>)> {
    let children = _children(node);
    let alone = |value: &SQLiteExpression| children.iter().any(|c| c != value && !bare(c));
    let stages = match node {
        E::SQLiteComparison(n) => alone(&n.left) && alone(&n.right),
        E::SQLiteBetween(n) => computes(&n.value) && alone(&n.value),
        E::SQLiteMembership(n) => computes(&n.value) && alone(&n.value),
        E::SQLiteScalar(n) => fails(&n.function) || n.function == "same_value",
        E::SQLiteScaled(n) => n.limit.is_some(),
        E::SQLiteArithmetic(_) => true,
        _ => false,
    };
    if !(stages && children.iter().any(computes) || writes_again(node, recomputed)) {
        return None;
    }
    let mut operands = Vec::new();
    let mut named = |value: &SQLiteExpression| {
        if bare(value) {
            return value.clone();
        }
        let (position, subject) = (operands.len(), value.subject());
        operands.push(value.clone());
        E::SQLiteName(Arc::new(SQLiteName {
            position,
            counted: counted(value),
            subject,
        }))
    };
    let node = match node {
        E::SQLiteComparison(n) => E::SQLiteComparison(Arc::new(SQLiteComparison {
            left: named(&n.left),
            right: named(&n.right),
            ..(**n).clone()
        })),
        E::SQLiteBetween(n) => E::SQLiteBetween(Arc::new(SQLiteBetween {
            value: named(&n.value),
            ..(**n).clone()
        })),
        E::SQLiteMembership(n) => E::SQLiteMembership(Arc::new(SQLiteMembership {
            value: named(&n.value),
            ..(**n).clone()
        })),
        E::SQLiteScalar(n) => E::SQLiteScalar(Arc::new(SQLiteScalar {
            arguments: n.arguments.iter().map(named).collect(),
            ..(**n).clone()
        })),
        E::SQLiteScaled(n) => E::SQLiteScaled(Arc::new(SQLiteScaled {
            operand: named(&n.operand),
            ..(**n).clone()
        })),
        E::SQLiteArithmetic(n) => E::SQLiteArithmetic(Arc::new(SQLiteArithmetic {
            left: named(&n.left),
            right: named(&n.right),
            ..(**n).clone()
        })),
        _ => return None,
    };
    Some((node, operands))
}

/// The window whose calls a recipe reads. A subquery cannot hold them, so they are columns of a
/// SELECT below the one with the recipe.
fn parted(value: &SQLiteExpression) -> Option<(&SQLiteDecimal, &SQLiteWindow)> {
    match value {
        E::SQLiteDecimal(n) => match n.operands.as_slice() {
            [E::SQLiteWindow(window)] => Some((n, window)),
            _ => None,
        },
        _ => None,
    }
}

/// Whether a subquery reads the window of a result, to compute its value or, as
/// [`Renderer::decimal`] writes it, to show it. A window inside the subquery would see its one row
/// alone.
fn outside(result: &SQLiteResult) -> bool {
    let value = &result.value;
    parted(value).is_some()
        || matches!(value, E::SQLiteWindow(_))
            && !total(value)
            && (result.decimal).is_some_and(|text| text.held.pair() || computes(value))
}

/// Whether the SELECT returns its results through one more SELECT.
fn wrapped(ast: &SQLiteSelect) -> bool {
    ast.qualify.is_some() || ast.results.iter().any(|r| outside(r))
}

/// The most columns of an inner SELECT that a [`wrapped`] one of the statement reads: the results,
/// each part of an average, and the `order by` keys that are none.
#[must_use]
pub fn inner_columns(ast: &SQLiteSelect) -> i64 {
    let mut r = Renderer::new(ast);
    let columns = ast
        .selects()
        .filter(|select| wrapped(select))
        .map(|select| {
            r.ast = select;
            let results = select.results.iter();
            let results = results
                .map(|result| parted(&result.value).map_or(1, |(n, _)| n.recipe.reads().len()));
            let keys = select.order_by.iter().map(|key| r.hidden(&key.value));
            count(results.chain(keys).sum())
        });
    columns.max().unwrap_or(0)
}

/// The name of the column that holds the read numbered `at` of the result at `position`.
fn part_name(position: usize, at: usize) -> String {
    format!("{}_{at}", positional(position))
}

/// The names of the columns that hold the `order by` key at `position`, the second one for the low
/// bits of a total.
fn key_names(position: usize) -> [String; 2] {
    [format!("k{position}"), format!("k{position}_1")]
}

/// `text`, a number literal, as one that no INTEGER equals where it is units past 2^63: under a
/// sign, binary64 rounds those just past it to -2^63, which an INTEGER can be.
fn apart(text: String) -> String {
    match text.parse::<u64>() {
        Ok(units) if (1 << 63 | 1..(1 << 63) + 2048).contains(&units) => {
            "9223372036854777856".to_owned()
        }
        _ => text,
    }
}

/// The places of the values in a form that [`Renderer::filled`] writes.
const HOLE_CHAR: char = '\u{1}';
const SECOND_CHAR: char = '\u{2}';
const HOLE: &str = "\u{1}";
const SECOND: &str = "\u{2}";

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
        if let Some(set) = self.set
            && (self.ast.key_at(node)).is_some_and(|place| !set.contains(&place))
        {
            return self.emit("NULL", "syntax", "total", node.subject);
        }
        if let Some(scale) = node.average {
            let form = quotients::average(HOLE, scale);
            return self.filled(&form, "function", node.subject, &|r, _| r.stored(node));
        }
        if node.epoch {
            let form = format!("({})", time_text(HOLE));
            return self.filled(&form, "function", node.subject, &|r, _| r.stored(node));
        }
        let Some((storage, scale)) = node.units else {
            return self.stored(node);
        };
        let form = storage.units(HOLE, scale);
        self.filled(&form, "cast", node.subject, &|r, _| r.stored(node));
    }

    /// Writes `form`, where each [`HOLE`] and [`SECOND`] stands for the value that `value`
    /// writes, given which of the two it is. Only the first read of all runs the checks inside.
    fn filled(
        &mut self,
        form: &str,
        role: &'static str,
        subject: Subject,
        value: &dyn Fn(&mut Self, bool),
    ) {
        let plain = self.plain;
        for piece in form.split_inclusive([HOLE_CHAR, SECOND_CHAR]) {
            let text = piece.trim_end_matches([HOLE_CHAR, SECOND_CHAR]);
            if !text.is_empty() {
                self.emit(text, "syntax", role, subject);
            }
            if text.len() < piece.len() {
                value(self, piece.ends_with(SECOND_CHAR));
                self.plain = true;
            }
        }
        self.plain = plain;
    }

    /// Writes `form`, where `read` writes what stands at each [`mark`].
    fn marks(
        &mut self,
        form: &str,
        role: &'static str,
        subject: Subject,
        read: &mut dyn FnMut(&mut Self, usize),
    ) {
        let inner = self.inner;
        self.inner |= form.contains("(SELECT ");
        for piece in form.split_inclusive(|c| marked(c).is_some()) {
            let at = piece.chars().next_back().and_then(marked);
            let text = piece.trim_end_matches(|c| marked(c).is_some());
            if !text.is_empty() {
                self.emit(text, "syntax", role, subject);
            }
            if let Some(at) = at {
                read(self, at);
            }
        }
        self.inner = inner;
    }

    /// The SQL of a recipe over its operands.
    fn recipe(&mut self, n: &SQLiteDecimal, gives: Gives) {
        let reads = n.recipe.reads();
        let plain = self.plain;
        self.marks(
            &n.recipe.text(gives),
            "function",
            n.subject,
            &mut |r, at| {
                match &reads[at] {
                    Read::Operand(at) => {
                        r.plain = plain;
                        r.value(&n.operands[*at], true);
                    }
                    // Each part reads the same values, so the first one runs their checks.
                    read => match &n.operands[0] {
                        E::SQLiteColumn(column) => {
                            let form = quotients::handed(HOLE, column.average.unwrap_or(0), at);
                            r.filled(&form, "function", n.subject, &|r, _| r.stored(column));
                        }
                        node => r.part(node, read),
                    },
                }
            },
        );
        self.plain = plain;
    }

    /// One call that a recipe reads of an aggregate or a window.
    fn part(&mut self, node: &SQLiteExpression, read: &Read) {
        let (sql, form) = match read {
            Read::Sum(form) => ("SUM", form.clone()),
            Read::Count => ("COUNT", mark(0).to_string()),
            Read::Sorted(form) => ("STRING_AGG", form.clone()),
            Read::Operand(_) => unreachable!("an operand"),
        };
        self.or_zero(node, |r| match node {
            E::SQLiteAggregate(n) => r.call(n, sql, &form),
            E::SQLiteWindow(n) => r.over(n, sql, &form),
            _ => unreachable!("an aggregate or a window"),
        });
        self.plain = true;
    }

    /// The value of an aggregate or a window, with `half` around it at its [`mark`] or after it.
    fn halved(&mut self, half: &str, subject: Subject, value: impl Fn(&mut Self)) {
        let (before, after) = half.split_once(mark(0)).unwrap_or(("", half));
        if !before.is_empty() {
            self.emit(before, "syntax", "guard", subject);
        }
        value(self);
        if !after.is_empty() {
            self.emit(after, "syntax", "guard", subject);
        }
    }

    /// A column that each row of the SELECT has, by which an aggregate belongs to it.
    fn anchor(&self) -> SQLiteColumn {
        let outer = self.inputs.len() - self.ast.nested.len();
        // The table of a `first` or a `last` has the columns of the results, but no others.
        let mut open: Vec<_> = self.ast.results.iter().map(|r| r.value.clone()).collect();
        while let Some(node) = open.pop() {
            match node {
                E::SQLiteColumn(n) if usize::try_from(n.input).is_ok_and(|at| at < outer) => {
                    return SQLiteColumn {
                        units: None,
                        average: None,
                        epoch: false,
                        time: false,
                        ..(*n).clone()
                    };
                }
                node => open.extend(outer_children(&node)),
            }
        }
        SQLiteColumn {
            field: 0,
            subject: self.ast.source,
            input: 0,
            units: None,
            average: None,
            epoch: false,
            time: false,
        }
    }

    /// The column that a call without one tests, for every row alike, to be one of the SELECT around
    /// a recipe.
    fn anchored(&self, n: &SQLiteAggregate) -> Option<SQLiteColumn> {
        fn column(node: &SQLiteExpression) -> bool {
            matches!(node, E::SQLiteColumn(_)) || _children(node).iter().any(column)
        }
        let reads = n.arguments().any(column);
        (self.inner && !reads).then(|| self.anchor())
    }

    /// The column as the file or the relation holds it.
    fn stored(&mut self, node: &SQLiteColumn) {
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

    /// A value that a SELECT returns, which is NULL alone only in an operand of a set operation.
    fn returned_value(&mut self, value: &SQLiteExpression) {
        if is_null(value) {
            self.option(value);
        } else {
            self.value(value, false);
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
        if args.iter().any(repeats) {
            self.operands(left, right, subject);
            self.emit(" WHEN ", "syntax", "guard", subject);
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

    /// Runs the checks inside each operand once, left to right. The text after it repeats plain
    /// values. `l + r IS NULL` would not do: beside a NULL, SQLite skips an operand that holds a
    /// subquery. The sum of two tests is never NULL.
    fn operands(&mut self, left: &SQLiteExpression, right: &SQLiteExpression, subject: Subject) {
        self.emit("(", "syntax", "open", subject);
        self.value(left, true);
        self.emit(" IS NULL) + (", "syntax", "guard", subject);
        self.value(right, true);
        self.emit(" IS NULL) THEN NULL", "syntax", "guard", subject);
    }

    fn recomputed(&self, column: &SQLiteColumn) -> bool {
        recomputed(self.tree, self.ast, column)
    }

    fn staged(&self, node: &SQLiteExpression) -> Option<(SQLiteExpression, Vec<SQLiteExpression>)> {
        staged(node, &|column| self.recomputed(column))
    }

    fn writes_again(&self, node: &SQLiteExpression) -> bool {
        writes_again(node, &|column| self.recomputed(column))
    }

    /// Begins a CASE that runs the checks of both operands of an `Int` operation, where SQLite
    /// could skip one of them. The operation then repeats plain values and ends the CASE.
    fn skipped(&mut self, left: &SQLiteExpression, right: &SQLiteExpression, subject: Subject) {
        let skipped = |arg: &SQLiteExpression| {
            repeats(arg) && subquery(arg, &|column| self.recomputed(column))
        };
        if !self.plain && (skipped(left) || skipped(right)) {
            self.emit("CASE WHEN ", "syntax", "guard", subject);
            self.operands(left, right, subject);
            self.emit(" ELSE ", "syntax", "guard", subject);
            self.plain = true;
        }
    }

    /// An `Int` operation without a range proof, or one of `Decimal` units. SQLite turns a
    /// result outside signed 64 bits into a REAL without an error and returns NULL for a zero
    /// divisor. A REAL operand, as a product that aligns the decimal places can be, gives a REAL
    /// too. The operands run their own checks in the first read of the result.
    fn int(&mut self, function: &str, args: &[SQLiteExpression], subject: Subject) {
        let plain = self.plain;
        let decimal = CHECKED_DECIMAL.iter().any(|(_, name)| *name == function);
        if let ("abs_int", [value]) = (function, args) {
            // ABS of the least integer fails with SQLite's own `integer overflow`. A plain repeat
            // must not fail, as SQLite computes it for a row that takes another branch.
            self.emit("ABS(", "syntax", "function", subject);
            if plain {
                self.emit("NULLIF(", "syntax", "guard", subject);
            }
            self.value(value, false);
            if plain {
                self.emit(", -9223372036854775807 - 1)", "syntax", "guard", subject);
            }
            return self.emit(")", "syntax", "close", subject);
        }
        if let ("abs_decimal", [value]) = (function, args) {
            // ABS of the least integer fails with a word of `Int`, and its negation is a REAL.
            let least = format!("ABS(NULLIF({HOLE}, -9223372036854775807 - 1))");
            let form = match plain {
                true => least,
                false => format!(
                    "COALESCE({least}, CASE WHEN {HOLE} IS NOT NULL THEN {} END)",
                    overflow(true)
                ),
            };
            return self.filled(&form, "function", subject, &|r, _| r.value(value, true));
        }
        let operation = |r: &mut Self| match args {
            [left, right] => {
                let (_, operator) = function.split_once('_').expect("a checked operation");
                r.binary(left, operator, right, subject);
            }
            _ => {
                r.emit("-", "syntax", "operator", subject);
                r.value(&args[0], true);
            }
        };
        if plain {
            return operation(self);
        }
        if let [left, right] = args {
            self.skipped(left, right, subject);
        }
        self.emit("CASE TYPEOF(", "syntax", "guard", subject);
        operation(self);
        self.emit(")", "syntax", "guard", subject);
        let nested = std::mem::replace(&mut self.plain, true);
        if function != "int_%" {
            let text = format!(" WHEN 'real' THEN {}", overflow(decimal));
            self.emit(&text, "syntax", "guard", subject);
        }
        if let ("int_/" | "int_%", [left, right]) = (function, args) {
            let text = format!(" WHEN 'null' THEN {FLOAT_FAILURE}('{{}}', CASE WHEN ");
            self.emit(&text, "syntax", "guard", subject);
            self.value(right, true);
            self.emit(" = 0 AND ", "syntax", "guard", subject);
            self.value(left, true);
            self.emit(" IS NOT NULL", "syntax", "guard", subject);
            self.failure(INT_ZERO_DIVISOR, subject);
            self.emit(" END)", "syntax", "guard", subject);
        }
        self.emit(" ELSE ", "syntax", "guard", subject);
        operation(self);
        self.emit(" END", "syntax", "guard", subject);
        if nested {
            self.emit(" END", "syntax", "guard", subject);
        }
        self.plain = false;
    }

    /// An `Int` sum without a range proof, of a group or a window. SQLite's own fails as soon as
    /// a partial sum leaves signed 64 bits. The sums of the high and the low 32 bits hold every
    /// partial sum, so this one is exact or, where the total itself leaves 64 bits, `integer
    /// overflow`. `half` writes the sum of one half, given what follows the value in its argument.
    fn split(&mut self, function: &str, subject: Subject, half: impl Fn(&mut Self, &str)) {
        let duration = function.starts_with("duration");
        let failure = match duration {
            true => format!("{FLOAT_FAILURE}('{{}}', '{DURATION_OVERFLOW}')"),
            false => overflow(function.contains("decimal")),
        };
        let plain = self.plain;
        let high = |r: &mut Self| half(r, " >> 32");
        // Both sums read every row, so one of them runs the checks of the value.
        let low = |r: &mut Self, close: &str| {
            r.emit("(", "syntax", "guard", subject);
            r.plain = true;
            half(r, " & 4294967295");
            r.plain = plain;
            r.emit(close, "syntax", "guard", subject);
        };
        let top = |r: &mut Self| {
            high(r);
            r.emit(" + ", "syntax", "guard", subject);
            low(r, " >> 32)");
        };
        if !plain {
            self.emit("CASE WHEN ", "syntax", "guard", subject);
            top(self);
            let text = match duration {
                true => " BETWEEN -2147483648 AND 2147483647 AND ",
                false => " BETWEEN -2147483648 AND 2147483647 THEN ",
            };
            self.emit(text, "syntax", "guard", subject);
        }
        let total = |r: &mut Self| {
            r.emit("(((", "syntax", "guard", subject);
            top(r);
            r.emit(") << 32) | ", "syntax", "guard", subject);
            low(r, " & 4294967295))");
        };
        if !plain && duration {
            total(self);
            let text = format!(" BETWEEN -{MAX_DURATION} AND {MAX_DURATION} THEN ");
            self.emit(&text, "syntax", "guard", subject);
        }
        total(self);
        if !plain {
            self.emit(" WHEN ", "syntax", "guard", subject);
            high(self);
            let text = format!(" IS NOT NULL THEN {failure} END");
            self.emit(&text, "syntax", "guard", subject);
        }
    }

    /// The units of an exact number at more decimal places. Past signed 64 bits the product is a
    /// REAL, which no limit lets pass.
    fn scaled(&mut self, n: &SQLiteScaled) {
        let product = match (n.power, n.limit) {
            (0, None) => format!("0 + {HOLE}"),
            (0, _) => HOLE.to_owned(),
            (places, _) => format!("{HOLE} * {}", power(places)),
        };
        let form = match n.limit.filter(|_| !self.plain) {
            None => product,
            Some(limit) => format!(
                "CASE WHEN {product} BETWEEN -{limit} AND {limit} THEN {product} \
                 WHEN {HOLE} IS NOT NULL THEN {} END",
                overflow(true)
            ),
        };
        self.filled(&form, "operator", n.subject, &|r, _| {
            r.value(&n.operand, true);
        });
    }

    /// One half of a `Decimal` total, as `half` follows the value in its argument.
    fn half(&mut self, node: &SQLiteExpression, half: &str) {
        self.or_zero(node, |r| match node {
            E::SQLiteAggregate(n) => r.call(n, "SUM", half),
            E::SQLiteWindow(n) => r.over(n, "SUM", half),
            _ => unreachable!("a sum"),
        });
    }

    /// What `sum` writes of the total `node`, 0 where that finds nothing to add.
    fn or_zero(&mut self, node: &SQLiteExpression, sum: impl FnOnce(&mut Self)) {
        let (or_zero, function) = match node {
            E::SQLiteAggregate(n) => (n.or_zero, &*n.function),
            E::SQLiteWindow(n) => (n.or_zero, &*n.function),
            _ => (false, ""),
        };
        if or_zero {
            self.emit("COALESCE(", "syntax", "function", node.subject());
        }
        sum(self);
        if or_zero {
            let float = function.starts_with("float_");
            let zero = if float { ", 0.0)" } else { ", 0)" };
            self.emit(zero, "syntax", "close", node.subject());
        }
    }

    /// The text of a `Decimal` result.
    fn decimal(&mut self, node: &SQLiteExpression, text: Shown) {
        let (subject, scale) = (node.subject(), text.held.scale());
        match node {
            E::SQLiteColumn(n) if n.keeps_text() => self.stored(n),
            E::SQLiteRelationScalar(n) if n.column.keeps_text() => {
                self.read(n.column.input, n.subject, |r| r.stored(&n.column));
            }
            E::SQLiteLiteral(n) if let LiteralValue::Int(units) = &n.value => {
                let units = units.decimal_unlimited().parse().expect("verified units");
                let more = zeros(scale, text.shown);
                let text = format!("'{}{more}'", canonical(units, scale));
                self.emit(&text, "literal", "literal", subject);
            }
            _ if total(node) => {
                let form = padded(total_text(HOLE, SECOND, scale), scale, text.shown);
                self.filled(&form, "function", subject, &|r, second| {
                    r.half(node, &format!(" {} {LIMB}", if second { "%" } else { "/" }));
                });
            }
            E::SQLiteDecimal(n) if !matches!(n.recipe, Recipe::Constant(_)) => {
                self.recipe(n, Gives::Text(text.shown));
            }
            _ => self.shown(text, subject, computes(node), &|r| r.value(node, true)),
        }
    }

    /// The text of the `Decimal` that `value` writes, `once` where it is long.
    fn shown(&mut self, text: Shown, subject: Subject, once: bool, value: &dyn Fn(&mut Self)) {
        let form = shown_text(text.held, text.shown, once);
        let plain = self.plain;
        self.marks(&form, "function", subject, &mut |r, _| {
            value(r);
            r.plain = true;
        });
        self.plain = plain;
    }

    /// The high and the low 32 bits of the units of `node`, each by itself. A total past signed
    /// 64 bits has both, and equal totals have equal ones, so they compare and order it.
    fn bits(&mut self, node: &SQLiteExpression) -> [String; 2] {
        if total(node) {
            [
                format!("{HOLE} + ({SECOND} >> 32)"),
                format!("{SECOND} & 4294967295"),
            ]
        } else {
            [format!("{HOLE} >> 32"), format!("{HOLE} & 4294967295")]
        }
    }

    fn write_bits(&mut self, node: &SQLiteExpression, form: &str) {
        let units = total(node);
        self.filled(
            form,
            "guard",
            node.subject(),
            &|r, second| match (units, second) {
                (false, _) => r.value(node, true),
                (_, false) => r.half(node, " >> 32"),
                (_, true) => r.half(node, " & 4294967295"),
            },
        );
    }

    /// One side of a comparison of a total: its high and low bits as a row value.
    fn pair(&mut self, node: &SQLiteExpression) {
        let written = match node {
            E::SQLiteLiteral(n) => literal_text(&n.value, false),
            E::SQLiteNegative(n) => match &n.operand {
                E::SQLiteLiteral(n) => literal_text(&n.value, true).map(|text| format!("-{text}")),
                _ => None,
            },
            _ => None,
        };
        let form = match &written {
            Some(text) => {
                let (whole, half) = text
                    .split_once('.')
                    .map_or((&**text, ""), |(w, _)| (w, ".5"));
                // No total reaches 2^127.
                let units: i128 = whole.parse().unwrap_or(i128::MAX);
                let (high, low) = (units >> 32, units & 0xffff_ffff);
                format!("({high}, {low}{half})")
            }
            None => {
                let [high, low] = self.bits(node);
                format!("({high}, {low})")
            }
        };
        self.write_bits(node, &form);
    }

    /// An `and` or `or`. SQLite runs both operands where it needs the value, and 3.53.1 runs the
    /// right one first where only the left holds a subquery, as that of a recipe. So a `CASE` keeps
    /// a check in the right operand from a row for which the left one decides the result. One `CASE`
    /// tests each operand of a chain that stands before a check. That of a `test`, which asks only
    /// whether the result is true, tests all, and repeats none for the NULLs.
    fn logical(&mut self, n: &SQLiteLogical, test: bool) {
        let jumps = std::mem::take(&mut self.jumps);
        let settled = std::mem::take(&mut self.settled);
        // SQLite runs a right side without a subquery before a left one with one.
        let brings = |r: &Self, n: &SQLiteLogical| {
            let turned = || {
                computes(&n.left)
                    || jumps == Jumps::Yes
                        && (asks(&n.left) || r.holds(&n.left).unseen && !r.holds(&n.right).stage)
            };
            (jumps == Jumps::No || turned()) && r.brings(&n.right)
        };
        let plain = self.plain;
        let guarded = |n: &SQLiteLogical| test || !plain && checked(&n.right) || brings(self, n);
        let chained = |n: &SQLiteLogical| matches!(&n.left, E::SQLiteLogical(left) if left.operator == n.operator);
        if settled || !guarded(n) {
            self.jumps = if chained(n) { jumps } else { jumps.inside() };
            self.settled = settled && chained(n);
            self.value(&n.left, true);
            self.emit(
                &format!(" {} ", n.operator),
                "syntax",
                "operator",
                n.subject,
            );
            self.jumps = jumps.inside();
            return self.value(&n.right, true);
        }
        if !test && self.brings(&n.left) {
            // A check that comes in with a column has no plain text for the repeat below.
            // Repeating its guard would double the SQL at each change from AND to OR.
            // SQLite tries a pair in order up to the first match. On 0, 1 and NULL this
            // gives the same three values and the same short circuit as the connective.
            let list = if n.operator == "AND" {
                "0 NOT IN ("
            } else {
                "1 IN ("
            };
            self.emit(list, "syntax", "guard", n.subject);
            self.value(&n.left, false);
            self.emit(", ", "syntax", "separator", n.subject);
            self.value(&n.right, false);
            return self.emit(")", "syntax", "guard", n.subject);
        }
        let mut chain = vec![n];
        while let Some(E::SQLiteLogical(left)) = chain.last().map(|n| &n.left)
            && left.operator == n.operator
        {
            chain.push(left);
        }
        let first = chain.iter().rposition(|n| guarded(n)).unwrap_or_default();
        let decided = match n.operator.as_str() {
            "AND" => " = 0 THEN 0",
            _ => " <> 0 THEN 1",
        };
        self.emit("CASE WHEN ", "syntax", "guard", n.subject);
        self.value(&chain[first].left, true);
        for n in chain[1..=first].iter().rev() {
            self.emit(&format!("{decided} WHEN "), "syntax", "guard", n.subject);
            self.value(&n.right, true);
        }
        self.emit(&format!("{decided} ELSE "), "syntax", "guard", n.subject);
        if !test {
            self.plain = true;
            self.settled = chained(n);
            self.value(&n.left, true);
            self.plain = plain;
            let operator = format!(" {} ", n.operator);
            self.emit(&operator, "syntax", "operator", n.subject);
        }
        self.value(&n.right, true);
        self.emit(" END", "syntax", "guard", n.subject);
    }

    /// A range. SQLite runs both bounds where it needs the value, so a `CASE` keeps a check in
    /// the upper bound of a `guarded` one from a row for which the lower bound decides. Its test
    /// is a range to NULL, which is 0 below the lower bound and NULL elsewhere: beside a NULL,
    /// 3.53.1 skips an operand of `<` that holds a subquery.
    fn between(&mut self, n: &SQLiteBetween, guarded: bool) {
        let plain = self.plain;
        let jumps = std::mem::take(&mut self.jumps);
        let brings = jumps == Jumps::No && self.brings(&n.upper);
        let guarded = guarded && (!plain && checked(&n.upper) || brings);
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

    /// The condition of a `WHERE` or an `ON`. Its top `AND`s and ranges stay plain: SQLite reads each
    /// part and each bound by itself, through an index where one fits, in an order of its own. It
    /// runs the parts in the order of the SQL, those of the `WHERE` before an `ON`, but each that
    /// holds a subquery of the row after all others. So a part with a check gets one too where a
    /// part with a stage stands before it: that can leave out the row for which the check fails.
    /// SQLite writes the constant that an `=` gives a column into the other parts, where a guard of a
    /// check before it would leave out no row any more. It does not for an `IS`, by which it finds
    /// rows in an index too, nor for a column behind a `+`, beside a parameter, which can be NULL,
    /// nor for one on the left with its COLLATE.
    /// No part that SQLite writes into the branches of an `OR` holds an [unseen](Holds::unseen)
    /// subquery: an `or` stands as a CASE, a column behind a `+`, and what a comparison of two
    /// inputs computes in a SELECT that SQLite sees. All of them stay plain where SQLite meets no
    /// `or` but the part itself, which then still finds its rows by an index.
    fn condition(&mut self, node: &SQLiteExpression, nested: bool) {
        self.conjunction(node, nested, false, false, None);
    }

    /// In an EXISTS, keep a nested EXISTS before a check from becoming a JOIN. SQLite
    /// could otherwise find a row by another key and run the check before joining it.
    fn conjunction(
        &mut self,
        node: &SQLiteExpression,
        nested: bool,
        guarded: bool,
        later: bool,
        sibling: Option<&SQLiteExpression>,
    ) {
        match node {
            E::SQLiteLogical(n) if n.operator == "AND" => {
                if nested {
                    self.emit("(", "syntax", "open", n.subject);
                }
                let guard = self.exists.is_some() && exists(&n.left);
                // Holds stops at EXISTS. A later check can itself be inside one.
                let follows = later || guard && (checked(&n.right) || self.holds(&n.right).check);
                self.conjunction(&n.left, true, guarded, follows, Some(&n.right));
                self.emit(" AND ", "syntax", "operator", n.subject);
                self.conjunction(&n.right, true, guarded || guard, later, Some(&n.left));
                if nested {
                    self.emit(")", "syntax", "close", n.subject);
                }
            }
            _ => {
                let read = inputs(node);
                let holds = self.holds(node);
                // A projected quotient keeps its stage when the column hides the subquery.
                let delayed = self.exists.is_some_and(|inner| !read.contains(&inner))
                    && (holds.stage || holds.subquery || holds.late || self.behind && holds.check);
                if guarded && (holds.check || checked(node)) {
                    // Delay the whole comparison, including a side usable as an index key.
                    self.failing = true;
                    self.emit("(SELECT ", "syntax", "guard", node.subject());
                    self.value(node, false);
                    self.emit(")", "syntax", "guard", node.subject());
                } else {
                    self.conjunct(node, nested, holds, sibling);
                }
                if later && matches!(node, E::SQLiteExists(_)) {
                    self.emit(" <> 0", "syntax", "guard", node.subject());
                }
                self.behind |= delayed;
                self.before.insert((read, delayed));
            }
        }
    }

    /// One part of a condition.
    fn conjunct(
        &mut self,
        node: &SQLiteExpression,
        nested: bool,
        holds: Holds,
        sibling: Option<&SQLiteExpression>,
    ) {
        // Within a `not` or an `or` a comparison gives its NULL on.
        let equal = matches!(node, E::SQLiteComparison(n) if n.operator == "=");
        self.filled = self.looped.filter(|_| equal);
        self.list = self.lists && listed(node);
        let failing = self.failing && !holds.check && !holds.stage;
        self.failing |= holds.check;
        if let Some((column, value, collate)) = constant(node).filter(|_| failing)
            && self.guards(column)
        {
            let (literal, subject) = (bare(value), node.subject());
            let open = if nested { "(" } else { "" };
            let sign = if literal || collate { "" } else { "+" };
            self.emit(&format!("{open}{sign}"), "syntax", "guard", subject);
            self.compared(column, collate, subject);
            let operator = if literal && !collate { " IS " } else { " = " };
            self.emit(operator, "syntax", "operator", subject);
            self.value(value, true);
            self.emit(if nested { ")" } else { "" }, "syntax", "guard", subject);
            return;
        }
        let check = self.behind && holds.check && !holds.stage;
        let copied = holds.unseen && self.met > usize::from(holds.or);
        self.behind |= holds.waits();
        let branches = branches(node);
        let long = branches.len() > GUARDED_PARTS;
        let kept = (holds.check && !long)
            .then(|| self.kept(node, &branches, check || copied))
            .flatten();
        match node {
            _ if kept.is_some() => {}
            E::SQLiteLogical(n) if !check && (copied || long && holds.check && asks(node)) => {
                return self.logical(n, true);
            }
            E::SQLiteColumn(_) if copied && !check => {
                self.emit("+", "syntax", "operator", node.subject());
            }
            _ => {}
        }
        let node = kept.as_ref().unwrap_or(node);
        let alone = (check || copied && self.joined).then(|| self.alone(node, check));
        let plain = !holds.check && !holds.stage;
        let found = plain.then(|| self.found(node, sibling)).flatten();
        match alone.as_ref().or(found.as_ref()).unwrap_or(node) {
            E::SQLiteComparison(n) if n.operator == "=" && meets(node) => {
                self.sides(n);
            }
            node if self.staged(node).is_some() => self.value(node, nested),
            E::SQLiteBetween(n) if nested => {
                self.emit("(", "syntax", "open", n.subject);
                self.between(n, false);
                self.emit(")", "syntax", "close", n.subject);
            }
            E::SQLiteBetween(n) => self.between(n, false),
            node => {
                self.jumps = match kept {
                    Some(_) => Jumps::Kept,
                    None => Jumps::Yes,
                };
                self.value(node, nested);
            }
        }
    }

    /// The `or` of the `parts` of a condition with a test of those before it around each check that
    /// comes in with a column of a later one. SQLite runs the right side of an `and` or `or` first
    /// where only the left one holds a subquery, both where it needs the value, and each part of an
    /// `or` by itself where indexes find the rows of all. The other tests of a part stay plain, for
    /// its index, or nothing does (`whole`). None where nothing changes.
    fn kept(
        &self,
        node: &SQLiteExpression,
        parts: &[&SQLiteExpression],
        whole: bool,
    ) -> Option<SQLiteExpression> {
        // `logical` guards a check of the part itself.
        let check = |part: &SQLiteExpression| !checked(part) && self.holds(part).check;
        let (last, before) = parts
            .split_last()
            .filter(|(_, before)| !before.is_empty())?;
        let subject = node.subject();
        let flag = |value| {
            E::SQLiteLiteral(Arc::new(SQLiteLiteral {
                value: LiteralValue::Bool(value),
                subject,
            }))
        };
        let choice = |test: SQLiteExpression, yes, no| {
            E::SQLiteScalar(Arc::new(SQLiteScalar {
                function: "conditional".to_owned(),
                arguments: vec![test, yes, no],
                text: false,
                subject,
            }))
        };
        let join = |operator: &str, parts: Vec<SQLiteExpression>| {
            parts.into_iter().reduce(|left, right| {
                E::SQLiteLogical(Arc::new(SQLiteLogical {
                    operator: operator.to_owned(),
                    left,
                    right,
                    subject,
                }))
            })
        };
        // Tests that `and` joins, each run only where the ones before it hold.
        let all = |tests: Vec<SQLiteExpression>| {
            (tests.into_iter())
                .rev()
                .reduce(|after, test| choice(test, after, flag(false)))
        };
        let apart = |part: &SQLiteExpression| match check(part) {
            true => all(conjuncts(part).into_iter().cloned().collect()),
            false => Some(part.clone()),
        };
        let behind = |before: &[&SQLiteExpression], value: SQLiteExpression| {
            before.iter().try_rfold(value, |value, part| {
                let test = if asks(part) {
                    apart(part)?
                } else {
                    (*part).clone()
                };
                Some(choice(test, flag(true), value))
            })
        };
        // The tests of a part that stay plain, and those that a check of it needs before itself.
        let split = |part: &SQLiteExpression| -> (Vec<_>, Vec<_>) {
            let tests = || conjuncts(part).into_iter().cloned();
            let plain = |test: &SQLiteExpression| !check(test) && !exists(test);
            let inner = |test: &SQLiteExpression| check(test) || asks(test);
            (
                tests().filter(plain).collect(),
                tests().filter(inner).collect(),
            )
        };
        let mut written = Vec::new();
        for (at, part) in parts.iter().enumerate() {
            let (before, asked) = (&parts[..at], parts[..=at].iter().any(|part| asks(part)));
            if !check(part) || !asked && (at == 0 || split(part).0.is_empty()) {
                written.push((*part).clone());
                continue;
            }
            let (mut plain, inner) = split(part);
            if at > 0 && plain.is_empty() {
                written.clear();
                break;
            }
            plain.push(behind(before, all(inner)?)?);
            written.push(join("AND", plain)?);
        }
        if whole && parts.iter().any(|part| check(part)) || written.is_empty() {
            return behind(before, apart(last)?);
        }
        (written.iter().zip(parts).any(|(own, part)| own != *part)).then(|| join("OR", written))?
    }

    /// The relations that SQLite writes into the JOIN `step` of `select`, and how many lists it can find
    /// the rows of that input by, those in the `where` of these relations included.
    fn lists(&self, select: &SQLiteSelect, step: &Step) -> (Vec<usize>, usize) {
        let listed = |test: &SQLiteExpression| {
            (conjuncts(test).into_iter())
                .filter(|test| listed(test))
                .count()
        };
        let mut found = (step.tests.iter()).map(|(_, on)| listed(on)).sum();
        let mut written = Vec::new();
        let mut below = select.reads.get(&step.input);
        while let Some(at) = below
            && let relation = &self.tree.relations[*at]
            && !relation.materialized
            && relation.select.row_wise()
            && relation.select.joins.is_empty()
        {
            written.push(*at);
            found += relation.select.r#where.as_ref().map_or(0, listed);
            below = relation.select.reads.get(&0);
        }
        (written, found)
    }

    /// Whether `value` is a column that holds no NULL, also where the other JOINs than that of `own`
    /// give their rows without a partner.
    fn known(&self, value: &SQLiteExpression, own: Option<i64>) -> bool {
        matches!(value, E::SQLiteColumn(n) if self.ast.known.contains(&(n.input, n.field)))
            && (1..)
                .zip(&self.ast.joins)
                .all(|(at, join)| Some(at) == own || join.kind == "INNER")
    }

    /// The value that `value` writes, or for a NULL an [`empty`] one.
    fn fill(&mut self, text: bool, subject: Subject, value: impl FnOnce(&mut Self)) {
        self.emit("COALESCE(", "syntax", "guard", subject);
        value(self);
        self.emit(&format!(", {})", empty(text)), "syntax", "guard", subject);
    }

    /// The two sides of a comparison.
    fn sides(&mut self, n: &SQLiteComparison) {
        let filled = self.filled.take();
        self.side(n, &n.left, &n.right, filled);
        if n.collate {
            self.emit(" COLLATE BINARY", "syntax", "collate", n.subject);
        }
        let operator = format!(" {} ", n.operator);
        self.emit(&operator, "syntax", "operator", n.subject);
        self.side(n, &n.right, &n.left, filled);
    }

    /// The side `value` of a comparison. Where an outer JOIN finds rows by an index over the `other`
    /// one and a list, and the value is NULL, SQLite 3.53.1 leaves the search before the list, gives
    /// the row without a partner, and goes on with the value of the list at which an earlier row
    /// stopped. It so finds the rows with NULL in the column. A list with a NULL does so for another
    /// list behind it.
    fn side(
        &mut self,
        n: &SQLiteComparison,
        value: &SQLiteExpression,
        other: &SQLiteExpression,
        filled: Option<i64>,
    ) {
        let fills = filled.is_some_and(|own| {
            !self.known(value, filled)
                && reads(other, &|column| column.input == own)
                && reads(value, &|_| true)
                && !reads(value, &|column| column.input == own)
        });
        if fills {
            self.fill(n.collate, n.subject, |r| r.value(value, false));
        } else {
            self.value(value, true);
        }
    }

    /// Whether another test reads the column that this one compares with a constant.
    fn guards(&self, column: &SQLiteExpression) -> bool {
        fn field(node: &SQLiteExpression) -> Option<(i64, i64)> {
            match node {
                E::SQLiteColumn(n) => Some((n.input, n.field)),
                _ => None,
            }
        }
        let Some(column) = field(column) else {
            return true;
        };
        guard_column(
            self.ast,
            column,
            |select| merged(select).1,
            |select, input| {
                let at = select.reads.get(&usize::try_from(input).ok()?)?;
                let relation = &self.tree.relations[*at];
                (!relation.materialized).then_some(&relation.select)
            },
            |select, name| {
                let result = select.results.get(usize::try_from(name).ok()?)?;
                select.set.is_none().then(|| result.value.clone())
            },
            field,
            _children,
        )
    }

    /// The `==` of two columns of two inputs that hold dates or times, as SQLite finds rows by it in
    /// an index. Beside a column of `NUMERIC` affinity, such as a `DATE`, it uses no index of a
    /// text, and the contract does not say how a table declares its columns. A `+` takes the
    /// affinity off a column, so it stands before the one whose rows SQLite reads first, and in an
    /// INNER JOIN, which can begin with either, before the one without a CAST, which needs none. It
    /// takes the column's own index too, by which SQLite finds the first rows where another test
    /// compares the later column with a constant. So the test stands there without the `+` as well,
    /// but in the `on` of a JOIN that keeps rows without a match: that finds no rows of an input
    /// before it.
    fn found(
        &self,
        node: &SQLiteExpression,
        sibling: Option<&SQLiteExpression>,
    ) -> Option<SQLiteExpression> {
        let (left, right) = match node {
            E::SQLiteComparison(n) if n.operator == "=" => (&n.left, &n.right),
            E::SQLiteScalar(n) if n.function == "same_value" => (&n.arguments[0], &n.arguments[1]),
            _ => return None,
        };
        let (E::SQLiteColumn(first), E::SQLiteColumn(second)) = (left, right) else {
            return None;
        };
        if !first.time || !second.time || first.input == second.input {
            return None;
        }
        let [cast, other] =
            [first, second].map(|n| Origin::of(&self.origins, self.ast, n).computed());
        let bare = |value: &SQLiteExpression| {
            E::SQLiteScalar(Arc::new(SQLiteScalar {
                function: "positive".to_owned(),
                arguments: vec![value.clone()],
                text: true,
                subject: value.subject(),
            }))
        };
        let test = |before: bool, after: bool| {
            let left = if before { bare(left) } else { left.clone() };
            let right = if after { bare(right) } else { right.clone() };
            match node {
                E::SQLiteScalar(n) => E::SQLiteScalar(Arc::new(SQLiteScalar {
                    arguments: vec![left, right],
                    ..(**n).clone()
                })),
                _ => E::SQLiteComparison(Arc::new(SQLiteComparison {
                    operator: "=".to_owned(),
                    left,
                    right,
                    collate: true,
                    subject: node.subject(),
                })),
            }
        };
        let (before, after) = if self.follows(second.input, first.input) {
            (!cast, false)
        } else if self.follows(first.input, second.input) {
            (false, !other)
        } else if self.on.is_some() && cast != other {
            (!cast, !other)
        } else {
            return None;
        };
        if !before && !after {
            return None;
        }
        // With both tests on the same two time columns, only = can skip every
        // pair of NULLs in the index. Keep both tests in their written order.
        if self.on == Some(true)
            && self.exists.is_none()
            && self.looped.is_none()
            && !cast
            && !other
            && matches!(node, E::SQLiteScalar(_))
            && let Some(strict @ E::SQLiteComparison(eq)) = sibling
            && eq.operator == "="
            && eq.collate
            && [&eq.left, &eq.right, left, right]
                .iter()
                .all(|v| matches!(v, E::SQLiteColumn(c) if c.time && !c.converts()))
            && columns(strict) == columns(node)
        {
            return Some(test(true, true));
        }
        let signed = test(before, after);
        if self.on == Some(true) {
            return Some(signed);
        }
        Some(E::SQLiteLogical(Arc::new(SQLiteLogical {
            operator: "AND".to_owned(),
            left: node.clone(),
            right: signed,
            subject: node.subject(),
        })))
    }

    /// Whether SQLite reads the rows of the input `later` for each row of `earlier`: it is that of
    /// the `EXISTS` being written, or a JOIN keeps one of the two behind the inputs before it.
    fn follows(&self, later: i64, earlier: i64) -> bool {
        if self.exists == Some(later) {
            return true;
        }
        let at = self.at();
        let Some(steps) = self.written.steps.get(at) else {
            return false;
        };
        let place = |input| steps.iter().position(|step| count(step.input) == input);
        let kept = |place: usize| {
            let step = &steps[place];
            let moves = step.inner(&self.narrow[at]);
            place > 0 && !(moves && !self.written.behind[at].contains(&step.input))
        };
        (place(earlier).zip(place(later)))
            .is_some_and(|(earlier, later)| earlier < later && (kept(earlier) || kept(later)))
    }

    fn holds(&self, node: &SQLiteExpression) -> Holds {
        Holds::of(self.tree, self.ast, &self.held, node)
    }

    /// Whether a column in `node` brings a check, which has no text without it, but for one that an
    /// aggregate reads.
    fn brings(&self, node: &SQLiteExpression) -> bool {
        match node {
            E::SQLiteColumn(_) => self.holds(node).check,
            E::SQLiteAggregate(_) => false,
            _ => _children(node).iter().any(|child| self.brings(child)),
        }
    }

    /// `test` with a `check` in a SELECT of its own ([`ALONE`]), and what it compares with a value
    /// of another input, by which SQLite can find rows, in one that SQLite sees ([`SEEN`]): a table
    /// can have an index on an expression too. The other operands of a comparison or a range stay as
    /// they are.
    fn alone(&self, test: &SQLiteExpression, check: bool) -> SQLiteExpression {
        let alone = |value: &SQLiteExpression, function: &str| {
            E::SQLiteScalar(Arc::new(SQLiteScalar {
                function: function.to_owned(),
                arguments: vec![value.clone()],
                text: false,
                subject: value.subject(),
            }))
        };
        let finds = |value: &SQLiteExpression| self.joined && self.met > 0 && !bare(value);
        let moved = |value: &SQLiteExpression, seen: bool, stays: bool| {
            let holds = self.holds(value);
            match check && holds.check && !stays || seen && holds.unseen {
                true => alone(value, if seen { SEEN } else { ALONE }),
                false => value.clone(),
            }
        };
        let sees =
            |value: &SQLiteExpression| matches!(value, E::SQLiteScalar(n) if n.function == SEEN);
        // Whether a check in `value` could run before a part that stands before it. SQLite computes
        // the value by which it finds the rows of an input before it reads one of them, so a part
        // that compares the inputs of `value` with others does not hold the check back, nor does any
        // in the `on` of a JOIN that keeps rows. One that reads none of them leaves out no row of
        // theirs.
        // Inside an EXISTS even a guard over the outer row alone can hold a SELECT. SQLite
        // tests it after the lookup, unlike a guard over a plain field of that row.
        let runs_first = |value: &SQLiteExpression, delayed_only: bool| {
            let own = inputs(value);
            check
                && self.holds(value).check
                && self.before.iter().any(|(part, delayed)| {
                    let joined = self.on == Some(true) || !part.is_subset(&own);
                    !part.is_disjoint(&own) && (*delayed || !delayed_only && joined)
                })
        };
        // SQLite finds the rows of a set operation in FROM by an index that it builds over them, and
        // a SELECT around the column would hide it. The other side in one is enough, if it reads
        // another input and no part before compares the two. A set that a JOIN finds so is stored, and
        // its columns hold no check.
        let stays = |own: &SQLiteExpression, other: &SQLiteExpression| {
            matches!(own, E::SQLiteColumn(n) if n.input == 0)
                && self.holds(own).taken
                && self.holds(other).check
                && reads(other, &|_| true)
                && !reads(other, &|column| column.input == 0)
                && !runs_first(other, false)
        };
        // Whether the test has to wait as a whole: a side without a check stays bare, and SQLite
        // could find its rows by the other one.
        let waits = |left: &SQLiteExpression, right: &SQLiteExpression, delayed_only: bool| {
            let found = |own: &SQLiteExpression, other| {
                !self.holds(own).check && runs_first(other, delayed_only)
            };
            found(left, right) || found(right, left)
        };
        // The two, and whether they change sides: a COLLATE stands after the left one, and would
        // hide its subquery.
        let pair = |left: &SQLiteExpression, right: &SQLiteExpression| {
            let (left, right) = (
                moved(left, finds(right), stays(left, right)),
                moved(right, finds(left), stays(right, left)),
            );
            match sees(&left) && !sees(&right) {
                true => (right, left, true),
                false => (left, right, false),
            }
        };
        match test {
            E::SQLiteComparison(n) if self.exists.is_some() && waits(&n.left, &n.right, true) => {
                alone(test, ALONE)
            }
            E::SQLiteComparison(n) => {
                let (left, right, turned) = pair(&n.left, &n.right);
                let operator = match n.operator.as_str() {
                    "<" if turned => ">",
                    "<=" if turned => ">=",
                    ">" if turned => "<",
                    ">=" if turned => "<=",
                    same => same,
                };
                E::SQLiteComparison(Arc::new(SQLiteComparison {
                    operator: operator.to_owned(),
                    left,
                    right,
                    ..(**n).clone()
                }))
            }
            E::SQLiteBetween(n) => {
                let mut n = (**n).clone();
                for value in [&mut n.value, &mut n.lower, &mut n.upper] {
                    *value = moved(value, false, false);
                }
                E::SQLiteBetween(Arc::new(n))
            }
            E::SQLiteScalar(n)
                if n.function == "same_value"
                    && !waits(&n.arguments[0], &n.arguments[1], false) =>
            {
                let (left, right, _) = pair(&n.arguments[0], &n.arguments[1]);
                E::SQLiteScalar(Arc::new(SQLiteScalar {
                    arguments: vec![left, right],
                    ..(**n).clone()
                }))
            }
            _ if check => alone(test, ALONE),
            E::SQLiteMembership(n) if finds(&n.value) => {
                let mut n = (**n).clone();
                for value in &mut n.options {
                    *value = moved(value, true, false);
                }
                E::SQLiteMembership(Arc::new(n))
            }
            _ => test.clone(),
        }
    }

    /// The tests of a HAVING, in their order. One that is not true ends them, also a NULL, beside
    /// which an AND that is a value computes its other side, and one that holds a subquery, behind
    /// which SQLite puts a side that holds none.
    fn tests(&mut self, having: &SQLiteExpression, nested: bool) {
        let tests = conjuncts(having);
        let later = tests.iter().skip(1).any(|test| checked(test));
        match tests.split_last().filter(|_| later) {
            Some((last, before)) => self.one_by_one(before, last, having.subject()),
            None => self.value(having, nested),
        }
    }

    /// Writes those of `tests` that read group keys alone and cannot fail before a CASE that has
    /// them too: SQLite moves each to the rows, through an index where one fits, and computes no key
    /// for a row that it leaves out. Whether there is one. The numbers of the parameters follow the
    /// text.
    fn early(
        &mut self,
        tests: &SQLiteExpression,
        of_keys: &dyn Fn(&SQLiteExpression) -> bool,
    ) -> bool {
        let early = conjuncts(tests);
        let more = early.len() > 1;
        let early = early.into_iter().filter(|_| more);
        let early = early.filter(|test| {
            !checked(test) && !subquery(test, &|column| self.recomputed(column)) && !bound(test)
        });
        let early: Vec<_> = early.filter(|test| of_keys(test)).collect();
        for &test in &early {
            let constant = |value: &SQLiteExpression| !reads(value, &|_| true);
            let range = match test {
                E::SQLiteComparison(n) if n.operator == "=" => {
                    sqlite_render::early_range(&n.left, std::slice::from_ref(&n.right), constant)
                        .map(|pair| (pair, n.collate))
                }
                E::SQLiteMembership(n) if !n.negated => {
                    sqlite_render::early_range(&n.value, &n.options, constant)
                        .map(|pair| (pair, n.collate))
                }
                _ => None,
            };
            if let Some(((value, bound), collate)) = range {
                self.compared(value, collate, test.subject());
                self.emit(" BETWEEN ", "syntax", "operator", test.subject());
                self.option(bound);
                self.emit(" AND ", "syntax", "operator", test.subject());
                self.option(bound);
            } else {
                self.condition(test, true);
            }
            self.emit(" AND ", "syntax", "operator", tests.subject());
        }
        !early.is_empty()
    }

    /// The tests of a WHERE over groups that have none of them, those of each of its [`parts`] one
    /// by one.
    fn in_order(&mut self, r#where: &SQLiteExpression, nested: bool) {
        let (tree, groups) = (self.tree, self.ast.reads[&0]);
        let of_keys = |test: &SQLiteExpression| {
            let test = over_all(test, tree, groups);
            test.is_some_and(|test| !aggregated(&test) && !checked(&test))
        };
        let early = self.early(r#where, &of_keys);
        let parts = parts(r#where, tree, groups).into_iter();
        let parts = parts.filter(|part| !part.is_empty());
        let parts: Vec<_> = parts.collect();
        for (n, part) in parts.iter().enumerate() {
            if n > 0 {
                self.emit(" AND ", "syntax", "operator", r#where.subject());
            }
            match part.split_last() {
                Some((last, before)) if !before.is_empty() => {
                    self.one_by_one(before, last, r#where.subject());
                }
                _ => self.condition(part[0], nested || early || parts.len() > 1),
            }
        }
    }

    /// The test `last` behind those `before` it, of which one that is not true ends them.
    fn one_by_one(
        &mut self,
        before: &[&SQLiteExpression],
        last: &SQLiteExpression,
        subject: Subject,
    ) {
        self.emit("CASE", "syntax", "guard", subject);
        for test in before {
            self.emit(" WHEN ", "syntax", "guard", subject);
            self.value(test, true);
            self.emit(" IS NOT TRUE THEN 0", "syntax", "guard", subject);
        }
        self.emit(" ELSE ", "syntax", "guard", subject);
        self.value(last, false);
        self.emit(" END", "syntax", "guard", subject);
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

    /// The text before each read of a value, the value, and the closing text. Only the first
    /// read of a value runs the checks inside it.
    fn reads(&mut self, reads: &[(&str, &SQLiteExpression)], close: &str, subject: Subject) {
        let plain = self.plain;
        for (i, (text, value)) in reads.iter().enumerate() {
            self.emit(text, "syntax", "function", subject);
            let seen = (reads[..i].iter()).any(|(_, read)| std::ptr::eq(*read, *value));
            self.plain = plain || seen;
            self.option(value);
        }
        self.plain = plain;
        self.emit(close, "syntax", "function", subject);
    }

    fn scalar(&mut self, scalar: &SQLiteScalar) {
        let subject = scalar.subject;
        let args = &scalar.arguments;
        let name = scalar.function.as_str();
        match name {
            "+" | "-" | "*" | "/" => self.float(name, args, subject),
            ALONE | SEEN => {
                let inner = std::mem::replace(&mut self.inner, true);
                self.emit("(SELECT ", "syntax", "guard", subject);
                self.value(&args[0], false);
                self.emit(")", "syntax", "guard", subject);
                if name == ALONE {
                    self.emit(HIDDEN, "syntax", "guard", subject);
                }
                self.inner = inner;
            }
            _ if (CHECKED_INT.iter().chain(CHECKED_DECIMAL)).any(|(_, f)| *f == name) => {
                self.int(name, args, subject);
            }
            _ if calendar_levels(name).is_some() => {
                let guarded = !self.plain;
                let (reads, close) = time_form(name, args, guarded).expect("a verified call");
                let reads: Vec<_> = (reads.iter())
                    .map(|(text, at)| (text.as_str(), &args[*at]))
                    .collect();
                if let [left, right] = args.as_slice()
                    && joins(name)
                {
                    self.skipped(left, right, subject);
                }
                self.reads(&reads, &close, subject);
                if self.plain && guarded {
                    self.emit(" END", "syntax", "guard", subject);
                    self.plain = false;
                }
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
                self.jumps = Jumps::Yes;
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
                self.option(&args[0]);
                self.emit(")) || ", "syntax", "operator", subject);
                self.option(&args[0]);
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

    /// Whether an output that is `node` ends with [`ONE_ZERO`].
    fn one_zero(&self, node: &SQLiteExpression) -> bool {
        match node {
            E::SQLiteColumn(n) => self.ast.float_keys.contains(&(n.input, n.field)),
            E::SQLiteAggregate(_) | E::SQLiteWindow(_) => {
                self.ast.float_picks.contains(&node.subject())
            }
            _ => false,
        }
    }

    fn value(&mut self, node: &SQLiteExpression, nested: bool) {
        let jumps = std::mem::take(&mut self.jumps);
        // The emitter refuses SQL past this limit, and nested calls can double theirs at a level.
        if self.chunks.len() as i64 > MAX_SQL_BYTES {
            return;
        }
        if let Some((operation, operands)) = self.staged(node) {
            let inner = std::mem::replace(&mut self.inner, true);
            self.emit("(SELECT ", "syntax", "guard", node.subject());
            self.value(&operation, false);
            for (at, operand) in operands.iter().enumerate() {
                let text = if at == 0 { " FROM (SELECT " } else { ", " };
                self.emit(text, "syntax", "guard", operand.subject());
                self.value(operand, false);
                self.emit(&format!(" AS o{at}"), "syntax", "guard", operand.subject());
            }
            self.inner = inner;
            self.emit("))", "syntax", "guard", node.subject());
            if self.writes_again(node) {
                self.emit(HIDDEN, "syntax", "guard", node.subject());
            }
            return;
        }
        let one_zero = self.output && self.one_zero(node);
        if nested && (one_zero || !node.atom()) {
            self.emit("(", "syntax", "open", node.subject());
            self.jumps = jumps;
            self.value(node, false);
            self.emit(")", "syntax", "close", node.subject());
            return;
        }
        let output = self.output;
        // An aggregate, a window and an EXISTS read rows, whose values keep their bits.
        self.output &= !matches!(
            node,
            E::SQLiteAggregate(_) | E::SQLiteWindow(_) | E::SQLiteExists(_)
        );
        match node {
            E::SQLiteColumn(n) => self.column(n),
            E::SQLiteScalar(n) => self.scalar(n),
            E::SQLiteLiteral(n) => {
                let text = apart(literal_text(&n.value, false).expect("AssertionError"));
                self.emit(&text, "literal", "literal", n.subject);
            }
            E::SQLiteUuid(n) => {
                let text = format!("X'{:032X}'", n.value);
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
            E::SQLiteComparison(n) if total(&n.left) || total(&n.right) => {
                self.pair(&n.left);
                let text = format!(" {} ", n.operator);
                self.emit(&text, "syntax", "operator", n.subject);
                self.pair(&n.right);
            }
            E::SQLiteComparison(n) => self.sides(n),
            E::SQLiteBetween(n) => {
                self.jumps = jumps;
                self.between(n, true);
            }
            E::SQLiteMembership(n) => {
                let list = std::mem::take(&mut self.list);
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
                    if list && !matches!(option, E::SQLiteLiteral(_)) && !self.known(option, None) {
                        self.fill(n.collate, n.subject, |r| r.value(option, false));
                    } else if list && is_null(option) {
                        self.emit(empty(n.collate), "literal", "literal", option.subject());
                    } else {
                        self.option(option);
                    }
                }
                self.emit(")", "syntax", "close", n.subject);
            }
            E::SQLiteLogical(n) => {
                self.jumps = jumps;
                self.logical(n, false);
            }
            E::SQLiteArithmetic(n) => {
                let plain = self.plain;
                self.skipped(&n.left, &n.right, n.subject);
                self.binary(&n.left, &n.operator, &n.right, n.subject);
                if self.plain && !plain {
                    self.emit(" END", "syntax", "guard", n.subject);
                    self.plain = false;
                }
            }
            E::SQLiteNot(n) => {
                self.emit("NOT ", "syntax", "operator", n.subject);
                self.jumps = jumps.inside();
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
                    let text = apart(literal_text(&operand.value, true).expect("AssertionError"));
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
            E::SQLiteScaled(n) => self.scaled(n),
            E::SQLiteDecimal(n) => self.recipe(n, Gives::Value),
            E::SQLiteName(n) => {
                self.emit(&format!("o{}", n.position), "syntax", "guard", n.subject);
            }
            E::SQLiteFlag(n) => {
                let bits = n.keys.iter().fold(0_i64, |bits, key| {
                    2 * bits + i64::from(self.set.is_some_and(|set| !set.contains(key)))
                });
                self.emit(&bits.to_string(), "literal", "literal", n.subject);
            }
            E::SQLiteAggregate(n) => self.or_zero(node, |r| r.aggregate(n)),
            E::SQLiteWindow(n) => self.or_zero(node, |r| r.window(n)),
            E::SQLiteExists(n) => {
                self.emit("EXISTS (SELECT 1 FROM ", "syntax", "exists", n.subject);
                self.nested(n.input);
                if let Some(predicate) = &n.predicate {
                    self.emit(" WHERE ", "syntax", "clause", n.subject);
                    // SQLite can join the parts of this one to those around the EXISTS.
                    let state = (self.behind, self.joined, self.failing);
                    let around = (self.exists.replace(n.input), std::mem::take(&mut self.on));
                    let before = self.before.clone();
                    self.joined = true;
                    let below = usize::try_from(n.input).ok();
                    let below = below.and_then(|input| self.ast.reads.get(&input));
                    self.failing |= below.is_some_and(|below| self.held[*below].fails);
                    self.condition(predicate, false);
                    (self.behind, self.joined, self.failing) = state;
                    (self.exists, self.on) = around;
                    self.before = before;
                }
                self.emit(")", "syntax", "close", n.subject);
            }
            E::SQLiteRelationMembership(n) => {
                let list = std::mem::take(&mut self.list);
                self.compared(&n.value, n.collate, n.subject);
                self.emit(
                    if n.negated { " NOT IN " } else { " IN " },
                    "syntax",
                    "operator",
                    n.subject,
                );
                let known = self.known(&E::SQLiteColumn(n.column.clone()), None);
                let fill = (list && !known).then_some(n.collate);
                self.subquery(&n.column, n.power, n.lift, n.real, fill, n.subject);
            }
            E::SQLiteRelationScalar(n) => {
                self.subquery(&n.column, 0, None, false, None, n.subject);
            }
        }
        self.output = output;
        if one_zero {
            self.emit(ONE_ZERO, "syntax", "guard", node.subject());
        }
    }

    fn subquery(
        &mut self,
        column: &Arc<SQLiteColumn>,
        places: u32,
        lift: Option<(Held, To)>,
        real: bool,
        fill: Option<bool>,
        subject: Subject,
    ) {
        self.read(column.input, subject, |r| {
            if fill.is_some() {
                r.emit("COALESCE(", "syntax", "guard", subject);
            }
            if real {
                r.emit("+", "syntax", "open", subject);
            }
            let value = E::SQLiteColumn(column.clone());
            match lift {
                None => r.value(&value, false),
                Some((from, to)) => {
                    let lifted = SQLiteDecimal {
                        recipe: Recipe::Lift(from, to),
                        operands: vec![value],
                        counted: false,
                        subject,
                    };
                    r.recipe(&lifted, Gives::Value);
                }
            }
            if places > 0 {
                let factor = format!(" * {}", power(places));
                r.emit(&factor, "syntax", "operator", subject);
            }
            if let Some(text) = fill {
                r.emit(&format!(", {})", empty(text)), "syntax", "guard", subject);
            }
        });
    }

    /// The subquery of the nested `input` whose result `value` writes.
    fn read(&mut self, input: i64, subject: Subject, value: impl FnOnce(&mut Self)) {
        self.emit("(SELECT ", "syntax", "open", subject);
        value(self);
        self.emit(" FROM ", "syntax", "clause", subject);
        self.nested(input);
        self.emit(")", "syntax", "close", subject);
    }

    /// The table of a nested input, which `ast_rules_hold` requires of a subquery.
    fn nested(&mut self, input: i64) {
        let nested = &self.ast.nested;
        let outer = (self.inputs.len() - nested.len()) as i64;
        let nested = &nested[index(input - outer, nested.len())];
        self.table(
            &nested.table,
            index(input, self.inputs.len()),
            nested.source,
        );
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

    /// The value of the row that a `first` or a `last` ranks as 1, also a NULL.
    fn pick(&mut self, n: &SQLiteAggregate, rank: &str) {
        self.emit("MAX(CASE WHEN ", "syntax", "function", n.subject);
        self.emit(rank, "identifier", "column", n.subject);
        self.emit(" = 1 THEN ", "syntax", "operator", n.subject);
        self.value(n.argument.as_ref().expect("ordered argument"), false);
        self.emit(" END)", "syntax", "close", n.subject);
    }

    fn aggregate(&mut self, n: &SQLiteAggregate) {
        let function = n.function.as_str();
        if matches!(function, "first" | "last") {
            // The HAVING tests a pick too.
            let picks = self.ast.picks();
            let own = picks.values().find(|(pick, _)| pick.same(n));
            return self.pick(n, &own.expect("a verified pick").1);
        }
        let sql = lookup(FUNCTIONS, function).unwrap_or_else(|| panic!("KeyError: {function:?}"));
        if function.starts_with("float_") && !self.plain {
            self.accumulated(sql, n.subject, |r, sql| r.call(n, sql, ""));
        } else if function.ends_with("split_sum") {
            if n.second_argument.is_some() {
                self.emit("COALESCE(", "syntax", "function", n.subject);
            }
            self.split(function, n.subject, |r, half| r.call(n, sql, half));
            if n.second_argument.is_some() {
                self.emit(", 0)", "syntax", "close", n.subject);
            }
        } else if function.starts_with("halved_") {
            // PERCENTILE_CONT adds a part of the difference of two values to the first, and the
            // difference of two Floats can pass binary64 where that of their halves does not.
            self.emit("(", "syntax", "open", n.subject);
            self.call(n, sql, " * 0.5");
            self.emit(" * 2.0)", "syntax", "close", n.subject);
        } else {
            self.call(n, sql, "");
        }
    }

    /// The call of `n`, where `half` follows the value in the argument of a split sum or of a
    /// quantile of Floats.
    fn call(&mut self, n: &SQLiteAggregate, sql: &str, half: &str) {
        let function = n.function.trim_start_matches("halved_");
        let image = half.is_empty() && matches!(function, "avg" | "median" | "quantile");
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
                } else if image {
                    // The language casts an Int to the target's binary64 first.
                    self.emit("CAST(", "syntax", "cast", n.subject);
                }
                self.halved(half, n.subject, |r| r.value(argument, !half.is_empty()));
                if n.collate {
                    self.emit(" COLLATE BINARY", "syntax", "collate", n.subject);
                }
                if image {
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
        } else if sql == "STRING_AGG"
            && let Some(argument) = &n.argument
        {
            self.emit(", '' ORDER BY ", "syntax", "separator", n.subject);
            let plain = std::mem::replace(&mut self.plain, true);
            self.value(argument, true);
            self.plain = plain;
        }
        self.emit(")", "syntax", "close", n.subject);
        let anchor = self.anchored(n);
        let always = |r: &mut Self, column: &SQLiteColumn| {
            r.emit("(", "syntax", "guard", n.subject);
            r.stored(column);
            r.emit(" IS NULL) IS NOT NULL", "syntax", "guard", n.subject);
        };
        if matches!(function, "filtered_sum" | "filtered_split_sum") {
            let filter = n.second_argument.as_ref().expect("filter");
            // FILTER keeps the value and predicate in their source order.
            self.emit(" FILTER (WHERE ", "syntax", "operator", n.subject);
            self.value(filter, anchor.is_some());
            if let Some(column) = &anchor {
                self.emit(" AND ", "syntax", "guard", n.subject);
                always(self, column);
            }
            let close = if half.is_empty() { "), 0)" } else { ")" };
            self.emit(close, "syntax", "close", n.subject);
        } else if let Some(column) = &anchor {
            self.emit(" FILTER (WHERE ", "syntax", "guard", n.subject);
            always(self, column);
            self.emit(")", "syntax", "guard", n.subject);
        }
        if function == "group_any" {
            self.emit(" > 0)", "syntax", "operator", n.subject);
        } else if function == "group_all" {
            self.emit(" = 0)", "syntax", "operator", n.subject);
        }
    }

    fn window(&mut self, n: &SQLiteWindow) {
        let function = n.function.as_str();
        let sql = lookup(WINDOWS, function).unwrap_or_else(|| panic!("KeyError: {function:?}"));
        if function.starts_with("float_") {
            self.accumulated(sql, n.subject, |r, sql| r.over(n, sql, ""));
        } else if function.ends_with("split_sum") {
            self.split(function, n.subject, |r, half| r.over(n, sql, half));
        } else {
            self.over(n, sql, "");
        }
    }

    /// The call of `n`, where `half` follows the value in the argument of a split sum.
    fn over(&mut self, n: &SQLiteWindow, sql: &str, half: &str) {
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
            Some(argument) => {
                self.halved(half, n.subject, |r| r.column(argument));
                if n.collate {
                    self.emit(" COLLATE BINARY", "syntax", "collate", n.subject);
                }
            }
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
        self.window_rows(n);
        self.emit(")", "syntax", "close", n.subject);
    }

    /// The keys and the frame of a window.
    fn window_rows(&mut self, n: &SQLiteWindow) {
        // SQLite sorts once for the calls of one text, so a repeat keeps the checks of its keys.
        let plain = std::mem::replace(&mut self.plain, false);
        // A sort takes the order of its first key alone.
        let keys: Vec<_> = n.partition_by.iter().chain(&n.order_by).collect();
        self.apart = self
            .apart(&keys, false)
            .into_iter()
            .filter(|at| *at == 0)
            .collect();
        self.keys("PARTITION BY", &n.partition_by, n.subject, "");
        let lead = if n.partition_by.is_empty() { "" } else { " " };
        self.keys("ORDER BY", &n.order_by, n.subject, lead);
        self.plain = plain;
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
    }

    fn count(&mut self, count: &Count, role: &'static str, subject: Subject) {
        match count {
            Count::Static(value) => self.emit(&value.to_string(), "literal", role, subject),
            Count::Parameter(p) => self.value(&E::SQLiteParameter(p.clone()), false),
        }
    }

    /// The value of a key, also of an `order by` key that names the place of an output.
    fn key<'b>(&'b self, key: &'b Arc<SQLiteKey>) -> &'b SQLiteExpression {
        self.ast.key(key)
    }

    /// Which of the keys `all`, the first ones of a sort of the rows of the FROM, stand with a `+`,
    /// which changes no value and which no order of a table gives ([`mixed`]).
    fn apart(&self, all: &[&Arc<SQLiteKey>], early: bool) -> BTreeSet<usize> {
        let keys: Vec<_> = all.iter().map(|key| self.key(key)).collect();
        mixed(self.tree, &stored(self.tree), self.at(), &keys, early)
    }

    fn keys(&mut self, clause: &str, items: &[Arc<SQLiteKey>], owner: Subject, lead: &str) {
        for (position, key) in items.iter().enumerate() {
            if position == 0 {
                self.emit(&format!("{lead}{clause} "), "syntax", "clause", owner);
            } else {
                self.emit(", ", "syntax", "separator", key.subject);
            }
            let direction = key.descending.map(|descending| {
                let place =
                    null_order_sql(NullOrderDialect::Written, descending, key.nulls_first, true);
                let word = if descending { " DESC" } else { " ASC" };
                format!("{word}{}", place.place)
            });
            if std::ptr::eq(items, self.ast.order_by.as_slice()) && wrapped(self.ast) {
                self.outer_key(position, key);
                if key.collate {
                    self.emit(" COLLATE BINARY", "syntax", "collate", key.subject);
                }
                if self.halves(&key.value).is_some() {
                    if let Some(direction) = &direction {
                        self.emit(direction, "syntax", "direction", key.subject);
                    }
                    self.emit(", ", "syntax", "separator", key.subject);
                    self.key_column(&key_names(position)[1], key.subject);
                }
                if let Some(direction) = &direction {
                    self.emit(direction, "syntax", "direction", key.subject);
                }
                continue;
            }
            // The text of a `Decimal` output does not order as its value: write its units again.
            let mut output = self.returned(&key.value).map(|(_, value)| value);
            if self.apart.remove(&position) {
                output = Some(self.key(key).clone());
                self.emit("+", "syntax", "operator", key.subject);
            }
            let value = output.as_ref().unwrap_or(&key.value);
            if total(value) {
                let [high, low] = self.bits(value);
                self.write_bits(value, &high);
                if let Some(direction) = &direction {
                    self.emit(direction, "syntax", "direction", key.subject);
                }
                self.emit(", ", "syntax", "separator", key.subject);
                self.write_bits(value, &low);
            } else {
                self.value(value, false);
            }
            if key.collate {
                self.emit(" COLLATE BINARY", "syntax", "collate", key.subject);
            }
            if let Some(direction) = &direction {
                self.emit(direction, "syntax", "direction", key.subject);
            }
        }
    }

    /// A key of the SELECT around the one that reads the rows.
    fn outer_key(&mut self, position: usize, key: &SQLiteKey) {
        let place = match &key.value {
            E::SQLiteLiteral(place) => match &place.value {
                LiteralValue::Int(place) => place.decimal_unlimited().parse::<usize>().ok(),
                _ => None,
            },
            _ => None,
        };
        let place = place.filter(|_| self.halves(&key.value).is_none());
        let Some(place) = place else {
            return self.key_column(&key_names(position)[0], key.subject);
        };
        let at = place.saturating_sub(1);
        if let Some((n, _)) = parted(&self.ast.results[at].value) {
            return self.parts(n, at, Gives::Value);
        }
        if self.returned(&key.value).is_some() {
            return self.key_column(&positional(at), key.subject);
        }
        self.value(&key.value, false);
    }

    /// The column `name` of the inner SELECT as an `order by` key. The `+` keeps SQLite from reading
    /// an output that is so named.
    fn key_column(&mut self, name: &str, subject: Subject) {
        let column = format!("+{}", quoted(name));
        self.emit(&column, "identifier", "column", subject);
    }

    /// The total that `key` of a [`wrapped`] SELECT orders by in two columns; None for one that the
    /// inner SELECT writes as one integer.
    fn halves(&self, key: &SQLiteExpression) -> Option<SQLiteExpression> {
        let value = match self.returned(key) {
            Some((at, value)) => inside(self.ast, at).then_some(value)?,
            None => key.clone(),
        };
        total(&value).then_some(value)
    }

    /// How many columns of the inner SELECT of a [`wrapped`] one hold `key`: none where it is the
    /// place of a result.
    fn hidden(&self, key: &SQLiteExpression) -> usize {
        match key {
            _ if self.halves(key).is_some() => 2,
            E::SQLiteLiteral(n) if matches!(n.value, LiteralValue::Int(_)) => 0,
            _ => 1,
        }
    }

    /// The recipe of the result at `position` over the columns that hold its parts.
    fn parts(&mut self, n: &SQLiteDecimal, position: usize, gives: Gives) {
        self.marks(
            &n.recipe.text(gives),
            "function",
            n.subject,
            &mut |r, at| {
                let name = quoted(&part_name(position, at));
                r.emit(&name, "identifier", "column", n.subject);
            },
        );
    }

    /// The position and the value of the `Decimal` output whose place `key` names; None for a
    /// constant one, which the key must not write again as an [`ordinal`].
    fn returned(&self, key: &SQLiteExpression) -> Option<(usize, SQLiteExpression)> {
        let E::SQLiteLiteral(place) = key else {
            return None;
        };
        let LiteralValue::Int(place) = &place.value else {
            return None;
        };
        let position = (place.decimal_unlimited().parse::<usize>().ok()?).checked_sub(1)?;
        let result = self.ast.results.get(position)?;
        (result.decimal.is_some() && !ordinal(&result.value))
            .then(|| (position, result.value.clone()))
    }

    /// The compound SELECT of a set operation. INTERSECT and EXCEPT keep one row of each, so for
    /// their ALL forms each operand numbers its copies of a row: the n-th copy of one stands
    /// for the n-th of another. EXCEPT ALL takes away the copies of all operands but the first,
    /// which one number counts.
    fn compound(&mut self, set: &SQLiteSet) {
        let recursive = set.operation == SetOperationKind::RecursiveUnion;
        if recursive {
            self.emit("WITH RECURSIVE ", "syntax", "clause", set.subject);
            self.emit(&quoted("visited"), "identifier", "relation", set.subject);
            self.emit(" AS (", "syntax", "clause", set.subject);
        }
        let word = match set.operation {
            SetOperationKind::Union | SetOperationKind::RecursiveUnion => " UNION ",
            SetOperationKind::Intersect => " INTERSECT ",
            SetOperationKind::Except => " EXCEPT ",
        };
        let apart = set.operation == SetOperationKind::Except && set.operands.len() > 2;
        for (at, operand) in set.operands.iter().enumerate() {
            let together = apart && set.all && at > 0;
            if at > 0 {
                let word = match together && at > 1 || !set.compares() {
                    true => " UNION ALL ",
                    false => word,
                };
                self.emit(word, "syntax", "set_operation", set.subject);
            }
            if together && at == 1 {
                self.emit("SELECT ", "syntax", "clause", set.subject);
                for (n, column) in set.columns.iter().enumerate() {
                    if n > 0 {
                        self.emit(", ", "syntax", "separator", set.subject);
                    }
                    let name = quoted(&positional(column.position));
                    self.emit(&name, "identifier", "column", set.subject);
                }
                self.copies(set, set.subject, |r, at| {
                    let name = quoted(&positional(set.columns[at].position));
                    r.emit(&name, "identifier", "column", set.subject);
                });
                self.emit(" FROM (", "syntax", "clause", set.subject);
            }
            self.operand(set, operand, at + 1, set.numbers() && !together);
        }
        if recursive {
            self.emit(") SELECT ", "syntax", "clause", set.subject);
            for (i, column) in set.columns.iter().enumerate() {
                if i > 0 {
                    self.emit(", ", "syntax", "separator", set.subject);
                }
                self.emit(
                    &quoted(&positional(column.position)),
                    "identifier",
                    "column",
                    set.subject,
                );
            }
            self.emit(" FROM ", "syntax", "clause", set.subject);
            self.emit(&quoted("visited"), "identifier", "relation", set.subject);
            return;
        }
        if apart && set.all {
            self.emit(")", "syntax", "close", set.subject);
        }
        // SQLite expects as many rows of an EXCEPT as of its last SELECT, and reads all rows of one
        // that it takes for small for each row that a JOIN looks for. So the last one takes nothing
        // away and reads the tables of the first. It joins none: SQLite joins at most 64, and counts
        // those of a view, which the compiler does not know.
        let ends = set.operation == SetOperationKind::Except
            && set.operands.len() < COMPOUND
            && self.sought.contains(&self.at());
        let tables = match ends {
            true => first_tables(self.tree, self.ast),
            false => BTreeSet::new(),
        };
        if !tables.is_empty() {
            self.emit(" EXCEPT SELECT ", "syntax", "set_operation", set.subject);
            let columns = set.columns.len() + usize::from(set.all);
            self.emit(
                &vec!["NULL"; columns].join(", "),
                "literal",
                "literal",
                set.subject,
            );
            self.emit(" FROM ", "syntax", "clause", set.subject);
            let several = tables.len() > 1;
            for (at, table) in tables.into_iter().enumerate() {
                match at {
                    _ if !several => {}
                    0 => self.emit("(SELECT 1 FROM ", "syntax", "open", set.subject),
                    _ => {
                        let next = " UNION ALL SELECT 1 FROM ";
                        self.emit(next, "syntax", "set_operation", set.subject);
                    }
                }
                self.physical(table, set.subject);
            }
            if several {
                self.emit(")", "syntax", "close", set.subject);
            }
            self.emit(" WHERE 0", "syntax", "clause", set.subject);
        }
    }

    /// The name of a table of the file.
    fn physical(&mut self, name: &str, source: Subject) {
        self.emit(&(quoted("main") + "."), "identifier", "schema", source);
        self.emit(&quoted(name), "identifier", "table", source);
    }

    fn operand(&mut self, set: &SQLiteSet, operand: &SQLiteOperand, alias: usize, numbered: bool) {
        // SQLite sorts the rows of an operand to compare them.
        let apart = if set.compares() {
            let keys: Vec<_> = operand.values.iter().map(lifted).collect();
            let stored = stored(self.tree);
            mixed_below(self.tree, &stored, self.ast, alias, &keys, false)
        } else {
            BTreeSet::new()
        };
        self.emit("SELECT ", "syntax", "clause", operand.subject);
        for (at, (value, column)) in operand.values.iter().zip(&set.columns).enumerate() {
            if at > 0 {
                self.emit(", ", "syntax", "separator", operand.subject);
            }
            if set.operation == SetOperationKind::RecursiveUnion && at == 1 {
                // Consume the edge key below. Its value must never distinguish visited rows.
                self.emit("NULL", "literal", "literal", value.subject());
            } else {
                self.compared_value(value, column, operand.subject, apart.contains(&at));
            }
            let name = positional(column.position);
            self.named(&name, value.subject());
        }
        if numbered {
            self.copies(set, operand.subject, |r, at| {
                let (value, column) = (&operand.values[at], &set.columns[at]);
                r.compared_value(value, column, operand.subject, apart.contains(&at));
            });
        }
        self.emit(" FROM ", "syntax", "clause", operand.subject);
        if let Some(input) = self.ast.nested.get(alias - 1) {
            let input = input.clone();
            self.table(&input.table, alias, input.source);
        }
        if set.operation == SetOperationKind::RecursiveUnion
            && alias == 2
            && let Some(E::SQLiteColumn(key)) = operand.values.get(1)
            && let Some(vertex) = set.columns.first()
        {
            self.emit(" INNER JOIN ", "syntax", "clause", operand.subject);
            self.emit(
                &quoted("visited"),
                "identifier",
                "relation",
                operand.subject,
            );
            self.emit(" ON ", "syntax", "clause", operand.subject);
            self.derived("visited", &positional(vertex.position), operand.subject);
            self.emit(" = ", "syntax", "operator", operand.subject);
            self.column(key);
        }
    }

    /// A value as the set operation compares it, `apart` from the order of a table ([`mixed`]).
    fn compared_value(
        &mut self,
        value: &SQLiteExpression,
        column: &SQLiteSetColumn,
        subject: Subject,
        apart: bool,
    ) {
        let shown = self.ast.results.iter().position(|result| {
            matches!(&result.value, E::SQLiteColumn(n) if n.field == count(column.position))
        });
        let tree = self.tree;
        let cast = match tree.relations.get(self.at()) {
            // It keeps the type by which a reader finds rows.
            Some(relation) if apart => shown.and_then(|at| relation.types.get(at).copied()),
            _ if !column.zero && self.typed(value) => None,
            _ => shown.and_then(|at| self.casts.get(&at).copied()),
        };
        if cast.is_some() {
            self.emit("CAST(", "syntax", "cast", subject);
        } else if apart {
            self.emit("+", "syntax", "operator", subject);
        }
        self.returned_value(value);
        if column.zero {
            self.emit(ONE_ZERO, "syntax", "guard", subject);
        }
        if let Some(name) = cast {
            self.emit(&format!(" AS {name})"), "syntax", "cast", subject);
        }
        if column.collate {
            self.emit(" COLLATE BINARY", "syntax", "collate", subject);
        }
    }

    /// Whether `value`, which an operand gives, is a column with a type affinity: one of a table, or
    /// one that a relation computes and writes with a CAST ([`casts`]).
    fn typed(&self, value: &SQLiteExpression) -> bool {
        matches!(value, E::SQLiteColumn(column)
            if !column.converts()
                && Origin::of(&self.origins, self.ast, column) != Origin::Values)
    }

    /// The number of each row among its copies.
    fn copies(&mut self, set: &SQLiteSet, subject: Subject, column: impl Fn(&mut Self, usize)) {
        self.emit(
            ", ROW_NUMBER() OVER (PARTITION BY ",
            "syntax",
            "function",
            subject,
        );
        for at in 0..set.columns.len() {
            if at > 0 {
                self.emit(", ", "syntax", "separator", subject);
            }
            column(self, at);
        }
        self.emit(")", "syntax", "close", subject);
        self.named("copy", subject);
    }

    fn table(&mut self, name: &str, alias: usize, source: Subject) {
        if let Some(set) = self.ast.set.as_ref().filter(|_| alias == 0) {
            self.emit("(", "syntax", "open", source);
            self.compound(set);
            self.emit(")", "syntax", "close", source);
        } else if let Some(rows) = self.ast.values.get(&alias) {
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
        } else if let Some(n) = self.ast.reads.get(&alias) {
            self.emit(&quoted(&format!("q{n}")), "identifier", "relation", source);
        } else {
            self.physical(name, source);
        }
        self.emit(" AS ", "syntax", "alias", source);
        self.emit(&quoted(&format!("s{alias}")), "identifier", "alias", source);
    }

    /// The first `inputs` of the FROM clause.
    fn earlier(&mut self, inputs: usize) {
        let (ast, at) = (self.ast, self.at());
        let steps = self.written.steps[at].clone();
        for (place, step) in steps.iter().take(inputs).enumerate() {
            let subject = |test: usize| ast.joins[test - 1].subject;
            let join = step.input.checked_sub(1).map(|input| &ast.joins[input]);
            if let Some(join) = join
                && let Some((time, keys)) = join.latest.split_last()
            {
                self.latest(step.input, join, time, keys);
                continue;
            }
            let lists = if step.outer() {
                self.lists(ast, step).1
            } else {
                0
            };
            let inner = lists > 0 && step.inner(&self.narrow[at]);
            let lists = if inner { 0 } else { lists };
            if place > 0 {
                let behind = self.written.behind[at].contains(&step.input);
                let kind = match step.kind {
                    _ if behind => "CROSS",
                    _ if inner => "INNER",
                    kind => kind,
                };
                let own = step.tests.first().map_or(step.input, |(test, _)| *test);
                self.emit(&format!(" {kind} JOIN "), "syntax", "join", subject(own));
            }
            match join {
                None => self.table(&ast.table, 0, ast.source),
                Some(join) => self.table(&join.table, step.input, join.source),
            }
            for (n, (test, on)) in step.tests.iter().enumerate() {
                let word = if n == 0 { " ON " } else { " AND " };
                self.emit(word, "syntax", "clause", subject(*test));
                let outer = !step.inner(&self.narrow[at]);
                let before = outer.then(|| std::mem::take(&mut self.before));
                self.on = Some(outer);
                self.looped = (lists > 0).then(|| count(step.input));
                self.lists = lists > 1;
                self.condition(on, step.tests.len() > 1);
                (self.looped, self.lists) = (None, false);
                self.on = None;
                if let Some(before) = before {
                    self.before = before;
                }
            }
        }
    }

    /// The joined rows of each earlier key and time, with these, as one derived table. `w` finds
    /// the latest joined time by a window over the earlier rows' distinct keys and times, which
    /// are `side` 1, and the joined rows that `reached` gives, `side` 0 and first at an equal
    /// time. These rows again, after `w`, give every joined row of that time, tied ones included.
    /// None of them holds a NULL key or time, so an earlier NULL matches nothing.
    ///
    /// Any plan that pairs the earlier and the joined rows by their keys alone takes the product
    /// of both, so none may follow from the indexes or the statistics of the tables. A LIMIT
    /// keeps a derived table apart: SQLite searches the rows after `w` by an index that it builds
    /// for them, and no test or table of the reader comes into the whole. CROSS JOIN keeps the
    /// written order. A LEFT JOIN of the derived table would not, since SQLite turns it into an
    /// INNER one where a WHERE tests a joined field, so the unmatched keys and times are rows of
    /// the derived table. A WITH would write the joined rows once, but an execution's authorizer
    /// denies each name that SQLite gives it for one, except those of the statement's relations.
    fn latest(
        &mut self,
        alias: usize,
        join: &SQLiteJoin,
        time: &SQLiteMatch,
        keys: &[SQLiteMatch],
    ) {
        let (ast, id) = (self.ast, join.subject);
        let kind = if join.kind == "INNER" {
            "CROSS"
        } else {
            &join.kind
        };
        let scope = format!("s{alias}");
        let names: Vec<String> = (0..keys.len()).map(|n| format!("k{n}")).collect();
        let keyed = || names.iter().map(String::as_str);
        let fields: Vec<_> = (ast.joined_fields(alias, join).into_iter())
            .map(|field| SQLiteColumn {
                input: count(alias),
                field,
                units: None, // the table's own value, which the reader converts
                average: None,
                epoch: false,
                time: false,
                subject: id,
            })
            .collect();
        // The names of the earlier keys and time beside the joined fields, which none of these has.
        let mut own: Vec<String> = keyed().chain(["t"]).map(str::to_owned).collect();
        while (own.iter()).any(|own| {
            join.columns
                .iter()
                .any(|name| name.eq_ignore_ascii_case(own))
        }) {
            own.iter_mut().for_each(|name| name.push('_'));
        }
        self.emit(&format!(" {EIGHT_ROWS}"), "syntax", "join", id);
        self.emit(" CROSS JOIN ", "syntax", "join", id);
        self.emit("(SELECT ", "syntax", "clause", id);
        self.listed(&fields, id);
        for (name, own) in keyed().chain(["t"]).zip(&own) {
            self.emit(", ", "syntax", "separator", id);
            self.derived("w", name, id);
            self.named(own, id);
        }
        self.emit(" FROM (SELECT ", "syntax", "clause", id);
        for name in keyed().chain(["t", "side"]) {
            self.derived("u", name, id);
            self.named(name, id);
            self.emit(", ", "syntax", "separator", id);
        }
        self.emit("MAX(", "syntax", "function", id);
        self.derived("u", "rt", id);
        self.collated(time.collate, id);
        self.emit(") OVER (", "syntax", "function", id);
        for (n, (name, key)) in keyed().zip(keys).enumerate() {
            let intro = if n == 0 { "PARTITION BY " } else { ", " };
            self.emit(intro, "syntax", "clause", id);
            self.derived("u", name, id);
            self.collated(key.collate, id);
        }
        let intro = if keys.is_empty() { "" } else { " " };
        self.emit(&format!("{intro}ORDER BY "), "syntax", "clause", id);
        self.derived("u", "t", id);
        self.collated(time.collate, id);
        self.emit(", ", "syntax", "separator", id);
        self.derived("u", "side", id);
        let frame = " ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW)";
        self.emit(frame, "syntax", "clause", id);
        self.named("best", id);
        self.emit(" FROM (SELECT DISTINCT ", "syntax", "clause", id);
        for (name, key) in keyed().zip(keys) {
            self.column(&key.earlier);
            self.collated(key.collate, id);
            self.named(name, id);
            self.emit(", ", "syntax", "separator", id);
        }
        self.moment(join, time, keys);
        self.collated(time.collate, id);
        self.named("t", id);
        self.emit(", ", "syntax", "separator", id);
        self.emit("NULL", "literal", "literal", id);
        self.named("rt", id);
        self.emit(", ", "syntax", "separator", id);
        self.emit("1", "literal", "literal", id);
        self.named("side", id);
        self.prefix(alias, join, join.kind == "INNER");
        self.emit(" UNION ALL SELECT ", "syntax", "clause", id);
        for test in join.latest.iter().chain([time]) {
            self.column(&test.joined);
            self.emit(", ", "syntax", "separator", id);
        }
        self.emit("0", "literal", "literal", id);
        self.emit(" FROM ", "syntax", "clause", id);
        self.reached(alias, join, time, keys);
        self.emit(")", "syntax", "close", id);
        self.named("u", id);
        self.emit(")", "syntax", "close", id);
        self.named("w", id);
        self.emit(&format!(" {kind} JOIN "), "syntax", "join", id);
        self.emit("(SELECT ", "syntax", "clause", id);
        self.listed(&fields, id);
        self.emit(" FROM ", "syntax", "clause", id);
        self.reached(alias, join, time, keys);
        self.emit(" LIMIT -1)", "syntax", "clause", id);
        self.named(&scope, id);
        for (n, (name, test)) in keyed().chain(["best"]).zip(&join.latest).enumerate() {
            let intro = if n == 0 { " ON " } else { " AND " };
            self.emit(intro, "syntax", "clause", id);
            self.matched(test, &test.joined, " = ");
            self.derived("w", name, id);
        }
        self.emit(" WHERE ", "syntax", "clause", id);
        self.derived("w", "side", id);
        self.emit(" <> ", "syntax", "operator", id);
        self.emit("0", "literal", "literal", id);
        self.emit(" LIMIT -1)", "syntax", "clause", id);
        self.named(&scope, id);
        for (n, (own, test)) in own.iter().zip(&join.latest).enumerate() {
            let intro = if n == 0 { " ON " } else { " AND " };
            self.emit(intro, "syntax", "clause", id);
            self.derived(&scope, own, id);
            self.collated(test.collate, id);
            self.emit(" IS ", "syntax", "operator", id);
            match keys.get(n) {
                Some(key) => self.column(&key.earlier),
                None => self.moment(join, time, keys),
            }
        }
        // SQLite keeps an input after a CROSS JOIN behind those before it, but not behind the one
        // that it joins. It would so pair each earlier row with the rows of a later input that a
        // test of the reader finds. One row more, by a CROSS JOIN of its own, ends that.
        if alias < ast.joins.len() {
            self.emit(" CROSS JOIN (SELECT 1)", "syntax", "join", id);
        }
    }

    /// The time of an earlier row, NULL for `asof left join` where a key is NULL. Such rows match
    /// nothing, and so share the few keys of the derived table that hold a NULL.
    fn moment(&mut self, join: &SQLiteJoin, time: &SQLiteMatch, keys: &[SQLiteMatch]) {
        if join.kind == "INNER" || keys.is_empty() {
            return self.column(&time.earlier);
        }
        self.present("CASE WHEN ", keys, join.subject);
        self.emit(" THEN ", "syntax", "guard", join.subject);
        self.column(&time.earlier);
        self.emit(" END", "syntax", "guard", join.subject);
    }

    /// Each of `fields` under its own name.
    fn listed(&mut self, fields: &[SQLiteColumn], subject: Subject) {
        for (n, field) in fields.iter().enumerate() {
            if n != 0 {
                self.emit(", ", "syntax", "separator", subject);
            }
            self.column(field);
            let columns = self.inputs[index(field.input, self.inputs.len())];
            self.named(&columns[index(field.field, columns.len())], subject);
        }
    }

    /// The joined rows of the earlier keys, up to the latest earlier time of each.
    fn reached(
        &mut self,
        alias: usize,
        join: &SQLiteJoin,
        time: &SQLiteMatch,
        keys: &[SQLiteMatch],
    ) {
        let id = join.subject;
        self.table(&join.table, alias, join.source);
        self.emit(" INNER JOIN ", "syntax", "join", id);
        self.emit("(SELECT ", "syntax", "clause", id);
        for (n, key) in keys.iter().enumerate() {
            self.column(&key.earlier);
            self.named(&format!("k{n}"), id);
            self.emit(", ", "syntax", "separator", id);
        }
        self.emit("MAX(", "syntax", "function", id);
        self.column(&time.earlier);
        self.collated(time.collate, id);
        self.emit(")", "syntax", "close", id);
        self.named("hi", id);
        self.prefix(alias, join, true);
        for (n, key) in keys.iter().enumerate() {
            let intro = if n == 0 { " GROUP BY " } else { ", " };
            self.emit(intro, "syntax", "clause", id);
            self.column(&key.earlier);
            self.collated(key.collate, id);
        }
        self.emit(")", "syntax", "close", id);
        self.named("lb", id);
        self.emit(" ON ", "syntax", "clause", id);
        for (n, key) in keys.iter().enumerate() {
            self.matched(key, &key.joined, " = ");
            self.derived("lb", &format!("k{n}"), id);
            self.emit(" AND ", "syntax", "operator", id);
        }
        self.matched(time, &time.joined, " <= ");
        self.derived("lb", "hi", id);
    }

    /// Each copy of the inputs before an asof JOIN has its own ON and WHERE conditions.
    fn prefix(&mut self, alias: usize, join: &SQLiteJoin, begun: bool) {
        let subject = join.subject;
        self.emit(" FROM ", "syntax", "clause", subject);
        let behind = std::mem::take(&mut self.behind);
        let failing = std::mem::take(&mut self.failing);
        let before = std::mem::take(&mut self.before);
        self.earlier(alias);
        if begun {
            self.present(" WHERE ", &join.latest, subject);
        }
        self.behind = false;
        self.failing = false;
        self.before.clear();
        let tests = self.early.then(|| asof_tests(self.ast, alias));
        for (n, test) in tests.iter().flatten().enumerate() {
            let intro = if n == 0 && !begun { " WHERE " } else { " AND " };
            self.emit(intro, "syntax", "clause", subject);
            self.condition(test, true);
        }
        (self.behind, self.failing, self.before) = (behind, failing, before);
    }

    /// After `clause`, that every earlier field of `tests` is present.
    fn present(&mut self, clause: &str, tests: &[SQLiteMatch], subject: Subject) {
        for (n, test) in tests.iter().enumerate() {
            let intro = if n == 0 { clause } else { " AND " };
            self.emit(intro, "syntax", "clause", subject);
            self.column(&test.earlier);
            self.emit(" IS NOT NULL", "syntax", "operator", subject);
        }
    }

    /// The left operand of a comparison and its operator.
    fn matched(&mut self, test: &SQLiteMatch, left: &SQLiteColumn, operator: &str) {
        self.column(left);
        self.collated(test.collate, left.subject);
        self.emit(operator, "syntax", "operator", left.subject);
    }

    fn collated(&mut self, collate: bool, subject: Subject) {
        if collate {
            self.emit(" COLLATE BINARY", "syntax", "collate", subject);
        }
    }

    /// A column of an asof JOIN's derived table.
    fn derived(&mut self, scope: &str, name: &str, subject: Subject) {
        self.emit(&(quoted(scope) + "."), "identifier", "alias", subject);
        self.emit(&quoted(name), "identifier", "column", subject);
    }

    fn named(&mut self, name: &str, subject: Subject) {
        self.emit(" AS ", "syntax", "alias", subject);
        self.emit(&quoted(name), "identifier", "alias", subject);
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

/// The SQL of a condition of `select`, a SELECT of `ast`.
pub(super) fn condition_text(
    ast: &SQLiteSelect,
    select: &SQLiteSelect,
    test: &SQLiteExpression,
) -> Vec<u8> {
    let mut r = Renderer::new(ast);
    (r.ast, r.inputs) = (select, select.inputs());
    r.condition(test, true);
    r.chunks
}

/// py: `_project/project_sqlite_sql.py:340`: `early`: with the tests that SQLite runs earlier than
/// the query (`project_sqlite_first`), some of which stand there again.
#[must_use]
pub fn render(ast: &SQLiteSelect, early: bool) -> (Vec<u8>, Vec<Token>) {
    let early = early && settled(ast);
    let first = early.then(|| tests_first(ast)).flatten();
    let ast = first.as_ref().unwrap_or(ast);
    let mut r = Renderer::new(ast);
    r.early = early;
    (r.written, r.narrow) = written(ast);
    for (at, select) in ast.selects().enumerate() {
        for step in &r.written.steps[at] {
            let (written, lists) = r.lists(select, step);
            if lists > 1 && step.outer() && !step.inner(&r.narrow[at]) {
                r.listed.extend(written);
            }
        }
    }
    r.held = Holds::relations(ast);
    r.ors = ors(ast, &r.held);
    r.jumped = jumped(ast, &stored(ast), &r.held, &r.ors);
    r.origins = Origin::relations(ast);
    r.sought = looked_for(ast);
    for (n, relation) in ast.relations.iter().enumerate() {
        let owner = relation.definition;
        r.emit(
            if n == 0 { "WITH " } else { ", " },
            "syntax",
            "clause",
            owner,
        );
        r.emit(&quoted(&format!("q{n}")), "identifier", "relation", owner);
        let fence = if relation.materialized {
            " AS MATERIALIZED ("
        } else {
            " AS ("
        };
        r.emit(fence, "syntax", "clause", owner);
        r.casts = (relation.cast.iter())
            .map(|at| (*at, relation.types[*at]))
            .collect();
        r.select(&relation.select);
        r.casts.clear();
        r.emit(")", "syntax", "close", owner);
    }
    if !ast.relations.is_empty() {
        r.emit(" ", "syntax", "separator", ast.subject);
    }
    r.select(ast);
    (r.chunks, r.tokens)
}

impl<'a> Renderer<'a> {
    fn new(ast: &'a SQLiteSelect) -> Self {
        Self {
            ast,
            inputs: Vec::new(),
            tree: ast,
            written: Written {
                behind: Vec::new(),
                steps: Vec::new(),
            },
            narrow: Vec::new(),
            held: Vec::new(),
            origins: Vec::new(),
            sought: BTreeSet::new(),
            exists: None,
            on: None,
            looped: None,
            filled: None,
            listed: BTreeSet::new(),
            lists: false,
            list: false,
            behind: false,
            before: BTreeSet::new(),
            failing: false,
            joined: false,
            jumped: BTreeSet::new(),
            ors: Vec::new(),
            met: 0,
            apart: BTreeSet::new(),
            early: false,
            casts: BTreeMap::new(),
            chunks: Vec::new(),
            tokens: Vec::new(),
            plain: false,
            set: None,
            jumps: Jumps::No,
            settled: false,
            output: false,
            inner: false,
        }
    }

    /// The position in the statement of the SELECT being written.
    fn at(&self) -> usize {
        let mut selects = self.tree.selects();
        (selects.position(|select| std::ptr::eq(select, self.ast)))
            .unwrap_or(self.tree.relations.len())
    }

    fn select(&mut self, ast: &'a SQLiteSelect) {
        self.ast = ast;
        self.inputs = ast.inputs();
        self.joined = ast.joined(self.tree);
        self.met = self.ors.get(self.at()).copied().unwrap_or_default();
        if ast.grouping_sets.is_empty() {
            return self.arm(ast, None);
        }
        for (at, set) in ast.grouping_sets.iter().enumerate() {
            if at > 0 {
                self.emit(" UNION ALL ", "syntax", "clause", ast.subject);
            }
            self.arm(ast, Some(set));
        }
    }

    /// The SELECT, or the one of its grouping set `set`.
    fn arm(&mut self, ast: &'a SQLiteSelect, set: Option<&'a [usize]>) {
        let r = self;
        r.set = set;
        let left_out = |place: usize| set.is_some_and(|set| !set.contains(&place));
        let group_by: Vec<_> = (ast.group_by.iter().enumerate())
            .filter(|(place, _)| !left_out(*place))
            .map(|(_, key)| key.clone())
            .collect();
        r.emit("SELECT ", "syntax", "clause", ast.subject);
        let wrapped = wrapped(ast);
        if wrapped {
            let owner = ast.qualify.as_ref().map_or(ast.subject, |q| q.subject);
            if let Some(subject) = ast.distinct {
                r.emit("DISTINCT ", "syntax", "distinct", subject);
            }
            for (i, result) in ast.results.iter().enumerate() {
                if i > 0 {
                    r.emit(", ", "syntax", "separator", owner);
                }
                let column = |r: &mut Self| {
                    let name = quoted(&positional(i));
                    r.emit(&name, "identifier", "column", result.subject);
                };
                match (parted(&result.value), result.decimal) {
                    (Some((n, _)), text) => {
                        let gives = text.map_or(Gives::Value, |text| Gives::Text(text.shown));
                        let cast = r.casts.get(&i).copied();
                        if cast.is_some() {
                            r.emit("CAST(", "syntax", "cast", result.subject);
                        }
                        r.parts(n, i, gives);
                        if let Some(name) = cast {
                            r.emit(&format!(" AS {name})"), "syntax", "cast", result.subject);
                        }
                    }
                    (None, Some(text)) if !inside(ast, i) => {
                        r.shown(text, result.subject, false, &column);
                    }
                    _ => column(r),
                }
                r.emit(" AS ", "syntax", "alias", result.subject);
                r.emit(&quoted(&result.label), "identifier", "label", result.export);
            }
            r.emit(" FROM (SELECT ", "syntax", "clause", owner);
        }
        // SQLite has no COUNT(DISTINCT x, y). Compare the fields separately
        // and exclude every tuple with a NULL before counting the distinct rows.
        let tuple = ast.results.first().and_then(|result| match &result.value {
            E::SQLiteAggregate(n)
                if n.function == "count_distinct" && n.second_argument.is_some() =>
            {
                Some(n)
            }
            _ => None,
        });
        let picks = ast.picks();
        if let Some(subject) = ast.distinct.filter(|_| !wrapped) {
            r.emit("DISTINCT ", "syntax", "distinct", subject);
        }
        let compared = compared(r.tree, ast, &stored(r.tree), r.at());
        for (position, result) in ast.results.iter().enumerate() {
            if position > 0 {
                r.emit(", ", "syntax", "separator", ast.subject);
            }
            if let Some((n, window)) = parted(&result.value) {
                for (at, read) in n.recipe.reads().iter().enumerate() {
                    if at > 0 {
                        r.emit(", ", "syntax", "separator", ast.subject);
                    }
                    r.part(&E::SQLiteWindow(Arc::new(window.clone())), read);
                    r.plain = false;
                    r.emit(" AS ", "syntax", "alias", result.subject);
                    let name = quoted(&part_name(position, at));
                    r.emit(&name, "identifier", "alias", result.export);
                }
                continue;
            }
            let left_out = ast.key_place(&result.value).is_some_and(left_out);
            // The operands of a set operation write the CAST: SQLite takes this SELECT into its
            // reader and builds an index of the rows of the compound alone.
            let cast = (r.casts.get(&position).copied()).filter(|_| ast.set.is_none() && !left_out);
            if cast.is_some() {
                r.emit("CAST(", "syntax", "cast", result.subject);
            } else if compared.contains(&position) {
                r.emit("+", "syntax", "operator", result.subject);
            }
            if left_out {
                r.emit("NULL", "syntax", "total", result.subject);
            } else if let Some(n) = tuple {
                r.emit("COUNT(*)", "syntax", "function", n.subject);
            } else if let Some((n, name)) = picks.get(&position) {
                match result.decimal {
                    Some(text) => r.shown(text, n.subject, false, &|r: &mut Self| r.pick(n, name)),
                    None => r.pick(n, name),
                }
            } else {
                r.output = true;
                if r.jumped.contains(&(r.at(), position)) {
                    r.jumps = Jumps::Yes;
                }
                match result.decimal {
                    Some(text) if !wrapped || inside(ast, position) => {
                        r.decimal(&result.value, text);
                    }
                    _ => r.returned_value(&result.value),
                }
                r.output = false;
                r.jumps = Jumps::No;
            }
            if ast.float_picks.contains(&result.subject) && !r.one_zero(&result.value) {
                r.emit(ONE_ZERO, "syntax", "guard", result.subject);
            }
            if let Some(name) = cast {
                r.emit(&format!(" AS {name})"), "syntax", "cast", result.subject);
            }
            if result.collate {
                r.emit(" COLLATE BINARY", "syntax", "collate", result.subject);
            }
            r.emit(" AS ", "syntax", "alias", result.subject);
            if wrapped {
                r.emit(
                    &quoted(&positional(position)),
                    "identifier",
                    "alias",
                    result.export,
                );
            } else {
                r.emit(&quoted(&result.label), "identifier", "label", result.export);
            }
        }
        for (position, key) in ast.order_by.iter().enumerate().filter(|_| wrapped) {
            let named = |r: &mut Self, name: &str| {
                r.emit(" AS ", "syntax", "alias", key.subject);
                r.emit(&quoted(name), "identifier", "alias", key.subject);
            };
            let names = key_names(position);
            if let Some(value) = r.halves(&key.value) {
                for (form, name) in r.bits(&value).iter().zip(&names) {
                    r.emit(", ", "syntax", "separator", ast.subject);
                    r.write_bits(&value, form);
                    named(r, name);
                }
                continue;
            }
            if r.hidden(&key.value) == 0 {
                continue;
            }
            r.emit(", ", "syntax", "separator", ast.subject);
            r.value(&key.value, false);
            named(r, &names[0]);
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
            let named = ast.outer_fields();
            let columns = (0..).zip(&ast.columns).filter(|(at, _)| named.contains(at));
            for (i, (_, column)) in columns.enumerate() {
                if i > 0 {
                    r.emit(", ", "syntax", "separator", ast.subject);
                }
                r.emit(&quoted(column), "identifier", "column", ast.source);
            }
            for (n, name) in picks.values() {
                r.emit(", ROW_NUMBER() OVER (", "syntax", "function", n.subject);
                r.keys("PARTITION BY", &group_by, n.subject, "");
                let mut keys = n.order_by.clone();
                if n.function == "last" {
                    for key in &mut keys {
                        let key = Arc::make_mut(key);
                        key.descending = key.descending.map(|d| !d);
                        key.nulls_first = !key.nulls_first;
                    }
                }
                r.keys(
                    "ORDER BY",
                    &keys,
                    n.subject,
                    if group_by.is_empty() { "" } else { " " },
                );
                r.emit(") AS ", "syntax", "alias", n.subject);
                r.emit(name, "identifier", "alias", n.subject);
            }
        }
        r.emit(" FROM ", "syntax", "clause", ast.subject);
        // The conditions of a relation that SQLite writes in stand before those of its reader.
        let below = ast.below().any(|below| r.held[*below].behind);
        let staged = below || (ast.r#where.as_ref()).is_some_and(|test| r.holds(test).waits());
        let fails = ast.below().any(|below| r.held[*below].fails);
        r.behind = staged;
        r.before = (ast.r#where.iter())
            .flat_map(conjuncts)
            .map(|test| (inputs(test), false))
            .collect();
        r.failing = fails || (ast.r#where.as_ref()).is_some_and(|test| r.holds(test).check);
        r.earlier(ast.joins.len() + 1);
        r.behind = below;
        r.failing = fails;
        r.before.clear();
        if let Some(r#where) = &ast.r#where {
            r.emit(" WHERE ", "syntax", "clause", ast.subject);
            r.lists = r.listed.contains(&r.at());
            if ast.alone {
                r.in_order(r#where, tuple.is_some());
            } else {
                r.condition(r#where, tuple.is_some());
            }
            r.lists = false;
        }
        if let Some(n) = tuple {
            for (i, v) in n.arguments().enumerate() {
                let intro = if i == 0 && ast.r#where.is_none() {
                    " WHERE "
                } else {
                    " AND "
                };
                r.emit(intro, "syntax", "clause", n.subject);
                let test = E::SQLiteIsNull(Arc::new(SQLiteIsNull {
                    operand: v.clone(),
                    negated: true,
                    subject: v.subject(),
                }));
                r.condition(&test, false);
            }
            r.emit(")", "syntax", "close", n.subject);
        }
        r.behind = false;
        r.failing = false;
        if !picks.is_empty() {
            r.emit(") AS ", "syntax", "alias", ast.subject);
            r.emit(&quoted("s0"), "identifier", "alias", ast.source);
        }
        r.apart = r.apart(&group_by.iter().collect::<Vec<_>>(), false);
        r.keys("GROUP BY", &group_by, ast.subject, " ");
        if let Some(having) = &ast.having {
            r.emit(" HAVING ", "syntax", "clause", ast.subject);
            // SQLite moves no term with an aggregate, and each group has a row. A key can hold a
            // check of a relation, which would run before a stage in the WHERE.
            let key =
                |column: &SQLiteColumn| r.holds(&E::SQLiteColumn(Arc::new(column.clone()))).check;
            let checks = staged && reads(having, &key);
            if !checks && conjuncts(having).iter().skip(1).any(|test| checked(test)) {
                r.early(having, &|test| !aggregated(test));
            }
            // The one group of no key can have no row, and stays a group.
            let held = (ast.held() || checks) && set != Some(&[]);
            if held {
                r.emit("CASE WHEN COUNT(*) THEN ", "syntax", "guard", ast.subject);
            }
            r.tests(having, held);
            if held {
                r.emit(" END", "syntax", "guard", ast.subject);
            }
        }
        if let Some(q) = &ast.qualify {
            r.emit(") WHERE ", "syntax", "clause", q.subject);
            r.emit(
                &quoted(&positional(q.position)),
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
        } else if wrapped {
            r.emit(")", "syntax", "clause", ast.subject);
        }
        if ast.per_row() {
            let apart = r.apart(&ast.order_by.iter().collect::<Vec<_>>(), ast.early());
            r.apart = apart.into_iter().filter(|at| *at == 0).collect();
            r.apart.extend(skipped(r.tree, r.at()));
        } else {
            r.apart.extend(turned(r.tree, &stored(r.tree), ast));
        }
        let mut order = ast.order_by.as_slice();
        if ast.page_by_key
            && let [first, ..] = order
        {
            // Keep the original + when SQLite can start from a few groups
            // and seek their matches instead of scanning the first table.
            let behind = &r.written.behind[r.at()];
            if (1..=ast.joins.len()).all(|alias| behind.contains(&alias)) {
                r.apart.remove(&0);
            }
            order = std::slice::from_ref(first);
        }
        r.keys("ORDER BY", order, ast.subject, " ");
        if let Some(limit) = &ast.limit {
            r.emit(" LIMIT ", "syntax", "clause", limit.subject);
            r.count(&limit.value, "limit", limit.subject);
        }
    }
}

/// The test of a JOIN reads rows of the inputs that it joins, up to `alias`, and what its own
/// subqueries read, the inputs from `outer` on, which `nested_hold` keeps to them.
#[must_use]
pub fn _on_holds(on: &SQLiteExpression, alias: i64, outer: i64) -> bool {
    match on {
        E::SQLiteColumn(n) => n.input <= alias || n.input >= outer,
        E::SQLiteAggregate(_) | E::SQLiteWindow(_) => false,
        _ => (_children(on).iter()).all(|child| _on_holds(child, alias, outer)),
    }
}

/// A test of an asof JOIN compares a field of an earlier input with one of the input `alias`,
/// and compares bytes where the field is text.
fn latest_holds(
    ast: &SQLiteSelect,
    test: &SQLiteMatch,
    alias: i64,
    text_fields: &BTreeSet<(i64, i64)>,
) -> bool {
    let inputs = ast.inputs();
    let reads = |column: &SQLiteColumn| {
        let columns = usize::try_from(column.input)
            .ok()
            .and_then(|n| inputs.get(n));
        columns.is_some_and(|c| usize::try_from(column.field).is_ok_and(|n| n < c.len()))
            && test.collate == text_fields.contains(&(column.input, column.field))
    };
    (0..alias).contains(&test.earlier.input)
        && test.joined.input == alias
        && reads(&test.earlier)
        && reads(&test.joined)
}

/// Whether the statement keeps the rules of its tree, where `text_fields` holds the text columns
/// of each SELECT in rendering order.
///
/// py: `_project/project_sqlite_sql.py:528`
#[must_use]
pub fn ast_rules_hold(
    ast: &SQLiteSelect,
    labels: &[String],
    text_fields: &[BTreeSet<(i64, i64)>],
    text_parameters: &BTreeSet<i64>,
) -> bool {
    let names = |select: &SQLiteSelect| -> Vec<String> {
        (0..select.results.len()).map(positional).collect()
    };
    let mut read = BTreeSet::new();
    let mut numbers: Vec<i64> = Vec::new();
    let holds = ast
        .selects()
        .zip(text_fields)
        .enumerate()
        .all(|(n, (select, fields))| {
            let nested = n < ast.relations.len();
            let inputs = select.inputs();
            // A SELECT reads only the relations before it, under the names of their columns.
            // Only an operand of a set operation has a column of NULL alone.
            (!nested || select.relations.is_empty())
                && (nested || !select.results.iter().any(|result| is_null(&result.value)))
                && select.reads.iter().all(|(alias, relation)| {
                    read.insert(*relation);
                    *relation < n
                        && !select.values.contains_key(alias)
                        && inputs.get(*alias).is_some_and(|columns| {
                            *columns == names(&ast.relations[*relation].select).as_slice()
                        })
                })
                && if nested {
                    select_holds(
                        select,
                        &names(select),
                        fields,
                        text_parameters,
                        &mut numbers,
                    )
                } else {
                    select_holds(select, labels, fields, text_parameters, &mut numbers)
                }
        });
    let mut first: Vec<i64> = Vec::new();
    for number in numbers {
        if !first.contains(&number) {
            first.push(number);
        }
    }
    holds
        && text_fields.len() == ast.relations.len() + 1
        && read.len() == ast.relations.len()
        && stored(ast) == fences(ast)
        && totals_hold(ast)
        && (ast.relations.iter().map(|relation| &relation.cast)).eq(&casts(ast, &stored(ast)))
        && first
            .iter()
            .zip(1..)
            .all(|(number, expected)| *number == expected)
}

/// Whether each relation writes the text of the totals that only result columns show and of
/// nothing else, and each column that reads such a text, and no other, is known as one.
fn totals_hold(ast: &SQLiteSelect) -> bool {
    let texts = texts(ast);
    let written = ast.relations.iter().enumerate().all(|(n, relation)| {
        (relation.select.results.iter().enumerate())
            .all(|(i, result)| result.decimal == texts.get(&(n, i)).copied())
    });
    written
        && ast.selects().all(|select| {
            let mut open = select.roots();
            open.extend(select.set.iter().flat_map(SQLiteSet::values).cloned());
            while let Some(node) = open.pop() {
                if let E::SQLiteColumn(column) = &node
                    && let Some(read) = select.relation_column(column)
                    && column.units != texts.get(&read).map(|text| (Storage::Text, text.shown))
                {
                    return false;
                }
                open.extend(_children(&node));
            }
            true
        })
}

/// `ast_rules_hold` for a SELECT that reads a set operation: it has no other clause, each operand
/// gives every column a value of its own input, and the operation compares text by its bytes.
fn set_holds(ast: &SQLiteSelect, set: &SQLiteSet, text_fields: &BTreeSet<(i64, i64)>) -> bool {
    if set.operation == SetOperationKind::RecursiveUnion {
        let [seed, edges] = set.operands.as_slice() else {
            return false;
        };
        if set.all
            || set.columns.len() != 2
            || set
                .columns
                .iter()
                .any(|column| column.collate || column.zero)
            || !matches!(seed.values.as_slice(), [E::SQLiteColumn(_), key] if is_null(key))
            || !matches!(
                edges.values.as_slice(),
                [E::SQLiteColumn(_), E::SQLiteColumn(_)]
            )
        {
            return false;
        }
    }
    let inputs = ast.inputs();
    let bare = ast.table.is_empty()
        && !ast.values.contains_key(&0)
        && !ast.reads.contains_key(&0)
        && ast.joins.is_empty()
        && ast.r#where.is_none()
        && ast.group_by.is_empty()
        && ast.having.is_none()
        && ast.qualify.is_none()
        && ast.distinct.is_none()
        && ast.order_by.is_empty()
        && ast.limit.is_none()
        && ast.float_keys.is_empty()
        && ast.float_picks.is_empty();
    let one = |value: &SQLiteExpression| {
        matches!(value, E::SQLiteLiteral(n)
            if matches!(&n.value, LiteralValue::Int(n) if n.decimal_unlimited() == "1"))
    };
    let written = |field: i64| (set.columns.iter()).any(|own| count(own.position) == field);
    let shown = ast.results.iter().all(|result| {
        !result.collate
            && match &result.value {
                E::SQLiteColumn(n) => n.input == 0 && n.units.is_none() && written(n.field),
                value => ast.results.len() == 1 && one(value),
            }
    });
    let named = inputs[0].iter().enumerate();
    bare && shown
        && named.clone().all(|(at, name)| *name == positional(at))
        && (2..=COMPOUND).contains(&set.operands.len())
        && set.operands.len() == ast.nested.len()
        && !set.columns.is_empty()
        && set.columns.is_sorted_by(|a, b| a.position < b.position)
        && set.columns.iter().all(|own| own.position < inputs[0].len())
        && (set.operands.iter().zip(1..)).all(|(operand, alias)| {
            operand.values.len() == set.columns.len()
                && (operand.values.iter().zip(&set.columns)).all(|(value, own)| {
                    let column = match value {
                        E::SQLiteDecimal(n) if !n.counted && recipe_holds(n) => &n.operands[0],
                        E::SQLiteScaled(n) => &n.operand,
                        value => value,
                    };
                    match column {
                        E::SQLiteColumn(n) => {
                            let text = text_fields.contains(&(n.input, n.field));
                            n.input == count(alias)
                                && usize::try_from(n.field)
                                    .is_ok_and(|field| field < inputs[alias].len())
                                && own.collate == (set.compares() && text)
                                && (!own.zero || set.compares() && !text)
                        }
                        value if is_null(value) => own.collate <= set.compares(),
                        value => !set.compares() && set.columns.len() == 1 && one(value),
                    }
                })
        })
}

/// `ast_rules_hold` for one SELECT, which adds its parameters to `numbers` in rendering order.
fn select_holds(
    ast: &SQLiteSelect,
    labels: &[String],
    text_fields: &BTreeSet<(i64, i64)>,
    text_parameters: &BTreeSet<i64>,
    numbers: &mut Vec<i64>,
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
    let outer = count(1 + ast.joins.len());
    if !ast
        .joins
        .iter()
        .zip(1..)
        .all(
            |(join, alias)| match (join.kind.as_str(), &join.on, &join.latest[..]) {
                ("CROSS", None, []) => true,
                ("INNER" | "LEFT" | "RIGHT" | "FULL", Some(on), []) => _on_holds(on, alias, outer),
                ("INNER" | "LEFT", None, [_, ..]) => join
                    .latest
                    .iter()
                    .all(|test| latest_holds(ast, test, alias, text_fields)),
                _ => false,
            },
        )
        // Each form reads the JOINs before it four times.
        || ast.joins.iter().filter(|join| join.asof()).count() > 1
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
    if !sets_hold(ast) {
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
    if let Some(set) = &ast.set {
        return set_holds(ast, set, text_fields);
    }
    let text = |node: &SQLiteExpression| match node {
        E::SQLiteColumn(n) => text_fields.contains(&(n.input, n.field)),
        E::SQLiteRelationScalar(n) => text_fields.contains(&(n.column.input, n.column.field)),
        E::SQLiteParameter(n) => text_parameters.contains(&n.number),
        E::SQLiteAggregate(n) => {
            let first = matches!(n.function.as_str(), "first" | "last");
            n.function == "string_agg"
                || (matches!(n.function.as_str(), "min" | "max") && n.collate)
                || matches!(&n.argument, Some(E::SQLiteColumn(a))
                    if first && text_fields.contains(&(a.input, a.field)))
        }
        E::SQLiteLiteral(n) => matches!(
            n.value,
            LiteralValue::Str(_) | LiteralValue::Date(_) | LiteralValue::DateTime(_)
        ),
        E::SQLiteScalar(n) => n.text && n.function != "same_value",
        E::SQLiteWindow(n) => {
            let picks = matches!(
                n.function.as_str(),
                "first_value" | "last_value" | "nth_value" | "lag" | "lead" | "min" | "max"
            );
            let argument = n.argument.as_ref().filter(|_| picks);
            argument.is_some_and(|a| text_fields.contains(&(a.input, a.field)))
        }
        _ => false,
    };
    if !nested_hold(ast) {
        return false;
    }
    // DISTINCT compares the outputs, never an auxiliary ORDER BY value.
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
        if ast.order_by.iter().any(|key| match &key.value {
            E::SQLiteColumn(field) => !fields.contains(&(field.input, field.field)),
            value => !matches!(value, E::SQLiteLiteral(_)),
        }) {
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
    // Only a key, an extreme, a quantile and a row of a DISTINCT stand for equal rows.
    let mut merged: BTreeSet<Subject> = BTreeSet::new();
    let mut nodes = ast.roots();
    while let Some(node) = nodes.pop() {
        nodes.extend(_children(&node));
        let function = match &node {
            E::SQLiteAggregate(n) => n.function.as_str(),
            E::SQLiteWindow(n) => n.function.as_str(),
            _ => continue,
        };
        if matches!(
            function,
            "min" | "max" | "halved_median" | "halved_quantile"
        ) {
            merged.insert(node.subject());
        }
    }
    if ast.distinct.is_some() {
        merged.extend(ast.results.iter().map(|result| result.subject));
    }
    if !ast.float_keys.is_subset(&grouped) || !ast.float_picks.is_subset(&merged) {
        return false;
    }
    let mut having: Vec<SQLiteExpression> = ast.having.iter().cloned().collect();
    while let Some(node) = having.pop() {
        match &node {
            E::SQLiteColumn(n) if !grouped.contains(&(n.input, n.field)) => return false,
            E::SQLiteAggregate(_) => {}
            _ => having.extend(_children(&node)),
        }
    }
    // A window is a whole result field of a statement without grouping.
    let windows: Vec<*const SQLiteWindow> = ast
        .results
        .iter()
        .filter_map(|r| match r.value.unwrapped() {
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
    if ast.roots().iter().any(is_parts) {
        return false;
    }
    let mut aggregated = !ast.group_by.is_empty() || ast.having.is_some();
    let inputs = ast.inputs();
    // `ast_rules_hold` says where a result can be NULL.
    let mut pending = ast.roots();
    let mut position = 0;
    pending.retain(|root| {
        position += 1;
        position > ast.results.len() || !is_null(root)
    });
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
            E::SQLiteUuid(_) => {}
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
                        if (text(arg) || is_null(arg)) && padding(&w.value, &f.value).is_some())
                {
                    return false;
                }
                if calendar_levels(name).is_some() && time_form(name, &n.arguments, true).is_none()
                {
                    return false;
                }
                let expected = match name {
                    "conditional" => n.arguments[1..].iter().any(text),
                    "coalesce" | "nullif" | "same_value" => n.arguments.iter().any(text),
                    "concat" | "replace" | "replace_null" | "trim" | "lower" | "upper"
                    | "substr" | "cast_text" | "lpad" => true,
                    name => gives_time(name),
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
            E::SQLiteRelationMembership(n) => {
                if n.collate != text(&n.value)
                    || n.collate != text(&E::SQLiteColumn(n.column.clone()))
                    || (n.collate && n.real)
                {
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
                                E::SQLiteColumn(_)
                                | E::SQLiteParameter(_)
                                | E::SQLiteScalar(_)
                                | E::SQLiteAggregate(_)
                                | E::SQLiteRelationScalar(_)
                                    if !text(value) =>
                                {
                                    break;
                                }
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
                let halved = function.starts_with("halved_");
                if lookup(FUNCTIONS, function).is_none()
                    || (n.argument.is_none() && function != "count")
                    || (function != "count_distinct"
                        && (!n.remaining_arguments.is_empty()
                            || function != "decimal_sorted" && n.second_argument.is_some()
                            != matches!(
                                function,
                                "filtered_sum"
                                    | "filtered_split_sum"
                                    | "string_agg"
                                    | "quantile"
                                    | "halved_quantile"
                            )))
                    || ((halved || matches!(function, "median" | "quantile"))
                        && (!(halved || matches!(&n.argument, Some(E::SQLiteColumn(_))))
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
                        && (!ast.joins.is_empty() || !ast.values.is_empty()
                            || !ast.results.iter().any(|r| matches!(&r.value, E::SQLiteAggregate(a) if a.same(n)))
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
                        && n.second_argument.is_some()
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
            | E::SQLiteFlag(_)
            | E::SQLiteExists(_)
            | E::SQLiteRelationScalar(_) => {}
            E::SQLiteScaled(n) => {
                if i64::from(n.power) > DIGITS || text(&n.operand) || is_null(&n.operand) {
                    return false;
                }
            }
            E::SQLiteDecimal(n) => {
                if !recipe_holds(n) || n.operands.iter().any(|x| text(x) || is_null(x)) {
                    return false;
                }
            }
            E::SQLiteName(_) => return false,
        }
        // Only a recipe reads the parts of an aggregate or a window.
        if !matches!(node, E::SQLiteDecimal(_)) && _children(&node).iter().any(is_parts) {
            return false;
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
    if !windows.is_empty() && aggregated {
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
            return (ast.distinct.is_some()
                || !(aggregated
                    && matches!(result.value, E::SQLiteColumn(_) | E::SQLiteAggregate(_))))
                && k.descending.is_some()
                && k.collate == text(&result.value);
        }
        k.collate == text(&k.value) && !ordinal(&k.value)
    })
}

/// Whether `node` is an aggregate or a window whose calls a recipe reads.
fn is_parts(node: &SQLiteExpression) -> bool {
    let function = match node {
        E::SQLiteAggregate(n) => n.function.as_str(),
        E::SQLiteWindow(n) => n.function.as_str(),
        _ => return false,
    };
    matches!(
        function,
        "decimal_mean" | "decimal_pairs" | "decimal_sorted"
    )
}

/// Whether the recipe has the operands that it reads, and an aggregate or a window reads as its
/// parts only in one that takes them.
fn recipe_holds(n: &SQLiteDecimal) -> bool {
    let reads = n.recipe.reads();
    let last = reads.iter().filter_map(|read| match read {
        Read::Operand(at) => Some(at + 1),
        _ => None,
    });
    let parts = n.recipe.parts();
    let count = last.max().unwrap_or(0).max(usize::from(parts.is_some()));
    let function = |node: &SQLiteExpression| match node {
        E::SQLiteAggregate(n) => Some(n.function.clone()),
        E::SQLiteWindow(n) => Some(n.function.clone()),
        _ => None,
    };
    n.recipe.fits()
        && n.operands.len() == count
        && (n.counted || count == 1)
        && parts.is_none_or(|parts| match n.operands.first() {
            Some(E::SQLiteColumn(column)) => {
                matches!(n.recipe, Recipe::Mean { .. }) && column.average.is_some()
            }
            operand => operand.and_then(function).as_deref() == Some(parts),
        })
}

/// Each grouping set occurs once. The SELECT computes with just its keys,
/// flags and aggregates before any later clause. A flag cannot be an aggregate input.
fn sets_hold(ast: &SQLiteSelect) -> bool {
    fn flagged(node: &SQLiteExpression) -> bool {
        matches!(node, E::SQLiteFlag(_)) || _children(node).iter().any(flagged)
    }
    fn grouped(ast: &SQLiteSelect, node: &SQLiteExpression) -> bool {
        match node {
            E::SQLiteColumn(_) => ast.key_place(node).is_some(),
            E::SQLiteFlag(n) => {
                !n.keys.is_empty() && n.keys.iter().all(|key| *key < ast.group_by.len())
            }
            E::SQLiteAggregate(_) => !flagged(node),
            _ => _children(node).iter().all(|child| grouped(ast, child)),
        }
    }
    let keys = ast.group_by.len();
    if ast.grouping_sets.is_empty() {
        return !ast.roots().iter().any(flagged);
    }
    let ascending = |set: &[usize]| {
        set.windows(2).all(|pair| pair[0] < pair[1]) && set.last().is_none_or(|last| *last < keys)
    };
    ast.grouping_sets.len() > 1
        && (ast.grouping_sets.iter().enumerate())
            .all(|(at, set)| ascending(set) && !ast.grouping_sets[..at].contains(set))
        && (0..keys).all(|key| ast.grouping_sets.iter().any(|set| set.contains(&key)))
        && (!ast.grouping_sets.iter().any(Vec::is_empty)
            || ast.results.iter().any(|result| totals(&result.value)))
        && ast.qualify.is_none()
        && ast.distinct.is_none()
        && ast.order_by.is_empty()
        && ast.limit.is_none()
        && ast.results.iter().all(|result| grouped(ast, &result.value))
}

/// Each nested input belongs to one subquery in a result of an ungrouped statement or in the WHERE,
/// and only that subquery reads its columns, also through one nested in it.
fn nested_hold(ast: &SQLiteSelect) -> bool {
    fn walk(
        node: &SQLiteExpression,
        visible: &mut Vec<i64>,
        seen: &mut BTreeSet<i64>,
        inputs: (i64, i64),
        allowed: bool,
    ) -> bool {
        let mut own =
            |input: i64| allowed && (inputs.0..inputs.1).contains(&input) && seen.insert(input);
        match node {
            E::SQLiteColumn(n) => n.input < inputs.0 || visible.contains(&n.input),
            E::SQLiteRelationScalar(n) => own(n.column.input),
            E::SQLiteRelationMembership(n) => {
                own(n.column.input) && walk(&n.value, visible, seen, inputs, allowed)
            }
            E::SQLiteExists(n) => {
                if !own(n.input) {
                    return false;
                }
                visible.push(n.input);
                let holds = (n.predicate.iter())
                    .all(|predicate| walk(predicate, visible, seen, inputs, allowed));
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
            .any(|r| matches!(r.value.unwrapped(), E::SQLiteAggregate(_)));
    let mut seen = BTreeSet::new();
    let open = (ast.results.iter().map(|r| (&r.value, !grouped))).chain(
        (ast.r#where.iter())
            .chain(ast.joins.iter().filter_map(|j| j.on.as_ref()))
            .map(|w| (w, true)),
    );
    let closed = (ast.having.iter())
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
    let argument = node.argument.iter().cloned().map(E::SQLiteColumn).next();
    if lookup(WINDOWS, function).is_none()
        || node.collate
            != (matches!(function, "min" | "max") && argument.as_ref().is_some_and(text))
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
            E::SQLiteDecimal(n) if matches!(n.recipe, Recipe::Constant(_)) => None,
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
        let admitted = match &key.value {
            E::SQLiteColumn(_)
            | E::SQLiteArithmetic(_)
            | E::SQLiteNegative(_)
            | E::SQLiteAbs(_) => true,
            E::SQLiteDecimal(n) => n.counted,
            E::SQLiteScalar(n) => [CHECKED_INT, CHECKED_DECIMAL]
                .iter()
                .any(|table| table.iter().any(|(_, name)| *name == n.function)),
            _ => false,
        };
        if !admitted || key.collate != text(&key.value) {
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
    // An `Int` sum over any frame has a range proof or is split in two.
    !matches!(function, "avg" | "float_sum" | "float_avg")
        || (frame.start.0 == "unbounded_preceding"
            && matches!(frame.end.0.as_str(), "current_row" | "unbounded_following"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pietto_sql::sql::sqlite_calendar::CHECKED_DURATION;

    const CENTS: Shown = Shown {
        held: Held::Units(2),
        shown: 2,
    };

    fn literal(value: LiteralValue) -> E {
        E::SQLiteLiteral(Arc::new(SQLiteLiteral { value, subject: 0 }))
    }

    fn column(field: i64) -> SQLiteExpression {
        E::SQLiteColumn(Arc::new(SQLiteColumn {
            units: None,
            average: None,
            epoch: false,
            time: false,
            input: 0,
            field,
            subject: 0,
        }))
    }

    /// A SELECT of `results` over the columns of `table`.
    fn select(table: &str, columns: &[&str], results: Vec<SQLiteExpression>) -> SQLiteSelect {
        let results = (results.into_iter().enumerate()).map(|(i, value)| {
            Arc::new(SQLiteResult {
                collate: false,
                decimal: None,
                value,
                label: positional(i),
                subject: 0,
                export: 0,
            })
        });
        SQLiteSelect {
            qualify: None,
            values: BTreeMap::new(),
            set: None,
            distinct: None,
            table: table.to_owned(),
            columns: columns.iter().map(|&name| name.to_owned()).collect(),
            results: results.collect(),
            r#where: None,
            group_by: Vec::new(),
            grouping_sets: Vec::new(),
            float_keys: BTreeSet::new(),
            known: BTreeSet::new(),
            unique: BTreeSet::new(),
            float_picks: BTreeSet::new(),
            having: None,
            planned_having: None,
            alone: false,
            order_by: Vec::new(),
            page_by_key: false,
            limit: None,
            subject: 0,
            source: 0,
            joins: Vec::new(),
            nested: Vec::new(),
            relations: Vec::new(),
            reads: BTreeMap::new(),
        }
    }

    fn holds(ast: &SQLiteSelect) -> bool {
        let labels: Vec<_> = (ast.results.iter().map(|r| r.label.clone())).collect();
        let fields = vec![BTreeSet::new(); ast.relations.len() + 1];
        ast_rules_hold(ast, &labels, &fields, &BTreeSet::new())
    }

    /// SQLite reads an integer key as the number of a result, whatever its signs, and its parser
    /// makes one of the NULL test of a literal and of an AND beside a 0.
    #[test]
    fn no_key_is_an_integer_but_a_place() {
        let one = |power: Option<u32>| {
            let node = literal(LiteralValue::Int(1.into()));
            match power {
                None => node,
                Some(power) => E::SQLiteScaled(Arc::new(SQLiteScaled {
                    operand: node,
                    power,
                    limit: None,
                    subject: 0,
                })),
            }
        };
        let negative = E::SQLiteNegative(Arc::new(SQLiteNegative {
            operand: one(None),
            subject: 0,
        }));
        let negative_one = negative.clone();
        let flag = literal(LiteralValue::Bool(true));
        let no = literal(LiteralValue::Bool(false));
        let test = |operand: E, negated| {
            E::SQLiteIsNull(Arc::new(SQLiteIsNull {
                operand,
                negated,
                subject: 0,
            }))
        };
        let both = |left: E, right: E| {
            E::SQLiteLogical(Arc::new(SQLiteLogical {
                operator: "AND".to_owned(),
                left,
                right,
                subject: 0,
            }))
        };
        let none = test(literal(LiteralValue::Str("a".into())), false);
        for (value, admitted) in [
            (one(None), true), // the place of the first result
            (one(Some(0)), true),
            (one(Some(2)), true),
            (negative, false),
            (test(column(0), false), true),
            (test(flag.clone(), true), false),
            (test(negative_one, true), false),
            (test(both(column(0), no.clone()), false), false),
            (both(column(0), flag.clone()), true),
            (both(column(0), test(flag.clone(), true)), true),
            (both(column(0), none.clone()), false),
            (both(no.clone(), test(column(0), false)), false),
            (both(both(column(0), no), column(0)), false),
            (none, false),
            (flag, false),
        ] {
            let mut ast = select("t", &["a"], vec![column(0)]);
            let shown = format!("{value:?}");
            ast.order_by = vec![Arc::new(SQLiteKey {
                value,
                collate: false,
                descending: Some(false),
                nulls_first: true,
                nullable: true,
                subject: 0,
            })];
            assert_eq!(holds(&ast), admitted, "{shown}");
        }
    }

    /// A relation writes the text of a total that only results show, and of no other.
    #[test]
    fn a_total_is_a_text_only_where_results_alone_read_it() {
        let sum = E::SQLiteAggregate(Arc::new(SQLiteAggregate {
            function: "decimal_split_sum".to_owned(),
            argument: Some(column(0)),
            second_argument: None,
            remaining_arguments: Vec::new(),
            order_by: Vec::new(),
            collate: false,
            or_zero: false,
            subject: 0,
        }));
        let mut ast = select("r0", &["c0"], vec![column(0)]);
        Arc::make_mut(&mut ast.results[0]).decimal = Some(CENTS);
        ast.relations = vec![SQLiteRelation {
            materialized: false,
            types: vec!["INTEGER"],
            cast: BTreeSet::new(),
            select: select("t", &["a"], vec![sum]),
            definition: 0,
        }];
        ast.reads = BTreeMap::from([(0, 0)]);
        assert!(!holds(&ast));
        show_totals(&mut ast);
        assert!(holds(&ast));
        assert_eq!(ast.relations[0].select.results[0].decimal, Some(CENTS));
        let mut other = ast.clone();
        Arc::make_mut(&mut other.relations[0].select.results[0]).decimal = None;
        assert!(!holds(&other));
        let mut other = ast.clone();
        Arc::make_mut(&mut other.results[0]).value = column(0);
        assert!(!holds(&other));
        // The key reads the total as one integer.
        ast.order_by = vec![Arc::new(SQLiteKey {
            value: literal(LiteralValue::Int(1.into())),
            collate: false,
            descending: Some(false),
            nulls_first: true,
            nullable: true,
            subject: 0,
        })];
        assert!(!holds(&ast));
    }

    /// `SELECT c0 FROM (SELECT a AS c0 FROM t <operation> SELECT a AS c0 FROM u) AS s0`.
    fn united(operation: SetOperationKind, all: bool) -> SQLiteSelect {
        let read = |input: i64| {
            E::SQLiteColumn(Arc::new(SQLiteColumn {
                units: None,
                average: None,
                epoch: false,
                time: false,
                input,
                field: 0,
                subject: 0,
            }))
        };
        let mut ast = select("", &["c0"], vec![column(0)]);
        ast.nested = ["t", "u"]
            .map(|table| {
                Arc::new(SQLiteNested {
                    table: table.to_owned(),
                    columns: vec!["a".to_owned()],
                    source: 0,
                })
            })
            .into();
        ast.set = Some(SQLiteSet {
            operation,
            all,
            columns: vec![SQLiteSetColumn {
                position: 0,
                collate: false,
                zero: false,
            }],
            operands: [1, 2]
                .map(|input| SQLiteOperand {
                    values: vec![read(input)],
                    subject: 0,
                })
                .into(),
            subject: 0,
        });
        ast
    }

    fn set(ast: &mut SQLiteSelect) -> &mut SQLiteSet {
        ast.set.as_mut().expect("a set operation")
    }

    /// Every operand gives a column a value of its own input, a set that compares rows compares
    /// text by its bytes, and no other clause stands in the SELECT.
    #[test]
    fn a_set_operation_reads_each_operand_and_compares_text_by_its_bytes() {
        use SetOperationKind::{Except, Intersect, Union};
        let holds = |ast: &SQLiteSelect, text: &[(i64, i64)]| {
            let labels = vec!["c0".to_owned()];
            let mut fields = vec![BTreeSet::new(); ast.relations.len() + 1];
            fields[ast.relations.len()] = text.iter().copied().collect();
            ast_rules_hold(ast, &labels, &fields, &BTreeSet::new())
        };
        let text = [(0, 0), (1, 0), (2, 0)];
        for (operation, all) in [
            (Union, false),
            (Intersect, true),
            (Intersect, false),
            (Except, true),
            (Except, false),
        ] {
            let mut ast = united(operation, all);
            assert!(holds(&ast, &[]));
            assert!(!holds(&ast, &text), "{operation:?} {all}");
            set(&mut ast).columns[0].collate = true;
            assert!(holds(&ast, &text), "{operation:?} {all}");
            assert!(!holds(&ast, &[]));
        }
        assert!(holds(&united(Union, true), &text));
        type Break = (&'static str, fn(&mut SQLiteSelect));
        let breaks: [Break; 10] = [
            ("one operand", |ast| {
                set(ast).operands.pop();
            }),
            ("an input that no operand reads", |ast| {
                let input = ast.nested[0].clone();
                ast.nested.push(input);
            }),
            ("the input of another operand", |ast| {
                set(ast).operands.swap(0, 1);
            }),
            ("a missing value", |ast| {
                set(ast).operands[1].values.clear();
            }),
            ("a field that the input lacks", |ast| {
                Arc::make_mut(&mut ast.nested[1]).columns.clear();
            }),
            ("a constant", |ast| {
                set(ast).operands[1].values = vec![literal(LiteralValue::Int(2.into()))];
            }),
            ("a column of no operand", |ast| {
                set(ast).columns[0].position = 1;
            }),
            ("a result that reads an operand", |ast| {
                let value = set(ast).operands[0].values[0].clone();
                Arc::make_mut(&mut ast.results[0]).value = value;
            }),
            ("a table beside it", |ast| ast.table = "t".to_owned()),
            ("a clause beside it", |ast| ast.distinct = Some(0)),
        ];
        for (broken, change) in breaks {
            let mut ast = united(Union, true);
            change(&mut ast);
            assert!(!holds(&ast, &[]), "{broken}");
        }
        // An operand can give NULL alone, and the statement cannot.
        let none = || literal(LiteralValue::None);
        let mut ast = united(Union, true);
        set(&mut ast).operands[1].values = vec![none()];
        assert!(holds(&ast, &[]));
        assert!(!holds(&select("t", &["a"], vec![none()]), &[]));
    }

    /// SQLite writes a reader into each SELECT of a UNION ALL, whose sum has a limit too.
    #[test]
    fn a_reader_of_a_wide_union_all_reads_it_computed_once() {
        let fenced = |operands: usize, operation, all| {
            let mut below = united(operation, all);
            let own = below.nested[0].clone();
            below.nested = vec![own; operands];
            set(&mut below).operands = (1..=count(operands))
                .map(|input| SQLiteOperand {
                    values: vec![E::SQLiteColumn(Arc::new(SQLiteColumn {
                        units: None,
                        average: None,
                        epoch: false,
                        time: false,
                        input,
                        field: 0,
                        subject: 0,
                    }))],
                    subject: 0,
                })
                .collect();
            let square = E::SQLiteArithmetic(Arc::new(SQLiteArithmetic {
                operator: "+".to_owned(),
                left: column(0),
                right: column(0),
                subject: 0,
            }));
            let mut ast = select("r0", &["c0"], vec![square; 40]);
            ast.relations = vec![SQLiteRelation {
                materialized: false,
                types: vec!["INTEGER"],
                cast: BTreeSet::new(),
                select: below,
                definition: 0,
            }];
            ast.reads = BTreeMap::from([(0, 0)]);
            fence(&mut ast);
            ast.relations[0].materialized
        };
        assert!(!fenced(20, SetOperationKind::Union, true));
        assert!(fenced(400, SetOperationKind::Union, true));
        assert!(!fenced(400, SetOperationKind::Union, false));
    }

    /// Two keys of `t` under `sets`, as the relation that the statement reads.
    fn grouped(results: Vec<SQLiteExpression>, sets: &[&[usize]]) -> SQLiteSelect {
        let shown: Vec<_> = (0..results.len()).map(|at| column(at as i64)).collect();
        let names: Vec<_> = (0..results.len()).map(positional).collect();
        let columns: Vec<_> = names.iter().map(String::as_str).collect();
        let mut below = select("t", &["a", "b", "x"], results);
        below.group_by = (0..2)
            .map(|field| {
                Arc::new(SQLiteKey {
                    value: column(field),
                    collate: false,
                    descending: None,
                    nulls_first: false,
                    nullable: true,
                    subject: 0,
                })
            })
            .collect();
        below.grouping_sets = sets.iter().map(|set| set.to_vec()).collect();
        let mut ast = select("", &columns, shown);
        ast.relations = vec![SQLiteRelation {
            materialized: false,
            types: vec!["INTEGER"; names.len()],
            cast: BTreeSet::new(),
            select: below,
            definition: 0,
        }];
        ast.reads = BTreeMap::from([(0, 0)]);
        fence(&mut ast);
        ast
    }

    fn flag(keys: &[usize]) -> SQLiteExpression {
        E::SQLiteFlag(Arc::new(SQLiteFlag {
            keys: keys.to_vec(),
            subject: 0,
        }))
    }

    /// SQLite has no grouping sets: each is a SELECT of its own over the keys that it has.
    #[test]
    fn each_grouping_set_is_a_select_of_one_union() {
        let count = E::SQLiteAggregate(Arc::new(SQLiteAggregate {
            function: "count".to_owned(),
            argument: None,
            second_argument: None,
            remaining_arguments: Vec::new(),
            order_by: Vec::new(),
            collate: false,
            or_zero: false,
            subject: 0,
        }));
        let sql = |ast: &SQLiteSelect| String::from_utf8(render(ast, true).0).expect("UTF-8");
        let ast = grouped(
            vec![column(0), column(1), flag(&[0, 1]), count.clone()],
            &[&[0, 1], &[1], &[]],
        );
        assert!(holds(&ast));
        assert_eq!(
            sql(&ast),
            "WITH `q0` AS (\
             SELECT `s0`.`a` AS `c0`, `s0`.`b` AS `c1`, 0 AS `c2`, COUNT(*) AS `c3` \
             FROM `main`.`t` AS `s0` GROUP BY `s0`.`a`, `s0`.`b` UNION ALL \
             SELECT NULL AS `c0`, `s0`.`b` AS `c1`, 2 AS `c2`, COUNT(*) AS `c3` \
             FROM `main`.`t` AS `s0` GROUP BY `s0`.`b` UNION ALL \
             SELECT NULL AS `c0`, NULL AS `c1`, 3 AS `c2`, COUNT(*) AS `c3` \
             FROM `main`.`t` AS `s0`) \
             SELECT `s0`.`c0` AS `c0`, `s0`.`c1` AS `c1`, `s0`.`c2` AS `c2`, `s0`.`c3` AS `c3` \
             FROM `q0` AS `s0`"
        );
        // Without a total the set of no key would return each row.
        assert!(!holds(&grouped(
            vec![column(1), flag(&[0])],
            &[&[0, 1], &[]]
        )));
        assert!(holds(&grouped(
            vec![column(1), flag(&[0])],
            &[&[0, 1], &[1]]
        )));
        for sets in [
            &[&[0, 1][..]][..],     // one set is a plain GROUP BY
            &[&[0, 1], &[1], &[1]], // twice
            &[&[1, 0], &[]],        // not in the order of the keys
            &[&[0], &[]],           // a key of no set
            &[&[0, 1], &[2]],       // no such key
        ] {
            assert!(
                !holds(&grouped(vec![column(0), count.clone()], sets)),
                "{sets:?}"
            );
        }
        // A field that is no key, a flag of no key and a flag without sets.
        let sets: &[&[usize]] = &[&[0, 1], &[]];
        assert!(!holds(&grouped(vec![column(2), count.clone()], sets)));
        assert!(!holds(&grouped(vec![flag(&[2]), count.clone()], sets)));
        let test = |operand| {
            E::SQLiteIsNull(Arc::new(SQLiteIsNull {
                operand,
                negated: false,
                subject: 0,
            }))
        };
        assert!(holds(&grouped(vec![test(column(0)), count.clone()], sets)));
        assert!(!holds(&grouped(vec![test(column(2)), count.clone()], sets)));
        assert!(!holds(&grouped(
            vec![test(flag(&[2])), count.clone()],
            sets
        )));
        assert!(!holds(&grouped(vec![flag(&[0]), count], &[])));
    }

    /// A chain of relations grows inside SQLite by each read of an operand that `Cost` leaves out.
    #[test]
    fn a_call_costs_each_read_of_an_operand() {
        let calendar = [
            "year",
            "month",
            "day",
            "hour",
            "minute",
            "date_of",
            "timestamp_of",
            "second",
            "microsecond",
            "quarter",
            "weekday",
            "day_of_year",
            "iso_year",
            "iso_week",
            "add_months",
            "add_months_timestamp",
            "months_between",
            "date_trunc",
            "date_trunc_timestamp",
            "week",
            "week_timestamp",
            "timestamps_apart",
            "dates_apart",
            "timestamp_plus",
            "timestamp_minus",
            "plus_timestamp",
            "counted_plus",
            "counted_minus",
            "plus_counted",
            "instant_plus",
            "instant_minus",
            "plus_instant",
            "counted_instant_plus",
            "counted_instant_minus",
            "plus_counted_instant",
            "date_plus",
            "date_minus",
            "plus_date",
            "date_bin",
            "date_bin_seconds",
            "checked_date_bin",
            "checked_date_bin_seconds",
            "minutes",
        ];
        let others = [
            "+",
            "-",
            "*",
            "/",
            "cast_text",
            "cast_float",
            "positive",
            "negative_float",
            "abs_float",
            "conditional",
            "same_value",
            "concat",
            "ends_with",
            "not like",
            "lpad",
        ];
        let names = (SCALARS.iter().map(|(name, _)| *name))
            .chain(CHECKED_INT.iter().map(|(_, name)| *name))
            .chain(CHECKED_DURATION.iter().map(|(_, name)| *name))
            .chain(calendar)
            .chain(others);
        let units = [
            "year", "quarter", "month", "week", "day", "hour", "minute", "second",
        ];
        for (name, unit) in names.flat_map(|name| units.map(|unit| (name, unit))) {
            let count = (1..=3)
                .find(|count| scalar_arity(name, *count))
                .expect(name);
            let mut arguments: Vec<_> = (0..count as i64).map(column).collect();
            let text = |text: &str| literal(LiteralValue::Str(text.into()));
            match name {
                "date_trunc" | "date_trunc_timestamp" => arguments[0] = text(unit),
                "like" | "not like" => arguments[1] = text("a%"),
                "lpad" => arguments[1..]
                    .clone_from_slice(&[literal(LiteralValue::Int(3.into())), text("x")]),
                _ => {}
            }
            if matches!(
                name,
                "date_trunc" | "date_trunc_timestamp" | "week" | "week_timestamp"
            ) && calendar_form(name, super::unit(&arguments), true).is_none()
            {
                continue;
            }
            let node = E::SQLiteScalar(Arc::new(SQLiteScalar {
                function: name.to_owned(),
                arguments,
                text: false,
                subject: 0,
            }));
            // A relation computes the columns, so a time call that repeats one names it once.
            let mut reader = select("r0", &["c0", "c1", "c2"], Vec::new());
            reader.r#where = Some(node.clone());
            let computed = (0..3).map(|field| {
                E::SQLiteNegative(Arc::new(SQLiteNegative {
                    operand: column(field),
                    subject: 0,
                }))
            });
            let below = select("t", &["a", "b", "c"], computed.collect());
            reader.relations = vec![SQLiteRelation {
                materialized: false,
                types: vec!["INTEGER"; 3],
                cast: BTreeSet::new(),
                select: below,
                definition: 0,
            }];
            reader.reads = BTreeMap::from([(0, 0)]);
            let (_, tokens) = render(&reader, true);
            let reads = tokens.iter().filter(|token| token.role == "column").count() as i64 - 3;
            let wide = Cost {
                plain: 1000,
                written: 1000,
                ..Cost::COLUMN
            };
            let written = Cost::of(&node, &|_| wide).written;
            assert!(
                reads * 1000 <= written,
                "{name} {unit}: {reads} reads, {written}"
            );
        }
    }
}
