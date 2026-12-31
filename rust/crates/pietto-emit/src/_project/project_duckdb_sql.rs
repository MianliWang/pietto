//! Mirror of `pietto._project.project_duckdb_sql` (`src/pietto/_project/project_duckdb_sql.py`, 687 lines; Pietto 191f0eed).
//!
//! The DuckDB adapter's own SQL AST and renderer (AD78.03). Python's `type(x) is C` checks of
//! the validators hold by construction here (the fields are typed); the value checks remain.
#![allow(clippy::upper_case_acronyms)] // Python names kept (RS-6)

use std::sync::Arc;

use pietto_plan::_project::project_sql_emission_parameters::{
    Date, Datetime, DecimalValue, PyValue,
};
use pietto_sql::sql::null_order::{NullOrderDialect, null_order_sql};
use pietto_sql::sql::render::ONE_ZERO;

use pietto_sql::sql::failures::{DATE_OUT_OF_RANGE, TIMESTAMP_OUT_OF_RANGE};

use pietto_semantic::semantic::decimal_quotients::{Core, Fraction};
use pietto_semantic::semantic::decimal_rounding::Rounding;
use pietto_semantic::semantic::decimal_types::{self, DecimalType};

use crate::_project::project_duckdb_times::DAY;
use crate::_project::project_scalar_meaning::MIN_TIMESTAMP_TICKS;
use crate::_project::project_sql_emission_contract::MAX_SQL_BYTES;
use crate::py::DuckDBReadOrDuckDBLiteralOrDuckDBParameter as Term;

/// py: `_project/project_duckdb_sql.py:24`
pub const RELATION: &str = "pietto_arrow_0";

/// py: `_project/project_duckdb_sql.py:25`
pub const JOINS: &[&str] = &["INNER", "LEFT", "RIGHT", "FULL", "CROSS"];

/// py: `_project/project_duckdb_sql.py:26`
pub const OPERATORS: &[(&str, &str)] = &[
    ("==", "="),
    ("!=", "<>"),
    ("<", "<"),
    ("<=", "<="),
    (">", ">"),
    (">=", ">="),
];

/// py: `_project/project_duckdb_sql.py:29`
pub const CASTS: &[(&str, &str)] = &[
    ("Int", "BIGINT"),
    ("Float", "DOUBLE"),
    ("Text", "VARCHAR"),
    ("Bool", "BOOLEAN"),
    ("Date", "DATE"),
    ("Timestamp", "TIMESTAMP"),
    ("Instant", "TIMESTAMPTZ"),
    ("Decimal", "DECIMAL"),
    ("UUID", "BLOB"),
    // Microseconds.
    ("Duration", "BIGINT"),
];

/// py: `_project/project_duckdb_sql.py:40`
pub const MAX_PRECISION: i64 = 38;

/// The digits of an Int beside a Decimal.
pub(super) const INT_DIGITS: (i64, i64) = (decimal_types::INT.precision, decimal_types::INT.scale);

const fn civil(year: i32, month: u32, day: u32, time: (u32, u32, u32, u32)) -> Datetime {
    Datetime {
        date: Date { year, month, day },
        hour: time.0,
        minute: time.1,
        second: time.2,
        microsecond: time.3,
        utcoffset: None,
    }
}

/// py: `_project/project_duckdb_sql.py:41`
pub const CIVIL: (Datetime, Datetime) = (
    civil(1000, 1, 1, (0, 0, 0, 0)),
    civil(9999, 12, 31, (23, 59, 59, 499_999)),
);

/// py: `_project/project_duckdb_sql.py:42`
pub const LOGIC: &[&str] = &["AND", "OR", "NOT"];

/// py: `_project/project_duckdb_sql.py:44` (`_VALUE`): the literal value an arithmetic of `tag`
/// admits (`KeyError` outside `Int` and `Float`).
pub fn _value(tag: &str, value: &PyValue) -> bool {
    match tag {
        "Int" => matches!(value, PyValue::Int(_)),
        "Float" => matches!(value, PyValue::Float(_)),
        _ => panic!("KeyError: {tag:?}"),
    }
}

/// What follows an ORDER BY key: its direction and the place of None, which DuckDB SQL always
/// writes, as `default_null_order` is a setting.
pub fn sort_order(descending: bool, nulls_first: bool) -> String {
    let direction = if descending { " DESC" } else { " ASC" };
    let order = null_order_sql(NullOrderDialect::Written, descending, nulls_first, true);
    format!("{direction}{}", order.suffix())
}

/// py: `_project/project_duckdb_sql.py:51`
pub const AGGREGATES: &[(&str, &[&str])] = &[
    ("count", &["count(", ")"]),
    ("count_distinct", &["count(DISTINCT ", ")"]),
    ("sum", &["CAST(sum(", ") AS BIGINT)"]),
    ("min", &["min(", ")"]),
    ("max", &["max(", ")"]),
];

// The verified plan marks the exact calls returning binary64. An Int
// average casts each input, before any rounding or cancellation in the sum.
const FLOAT_AGGREGATES: &[(&str, &[&str])] = &[
    ("sum", &["sum(", ")"]),
    ("avg", &["avg(CAST(", " AS DOUBLE))"]),
    ("variance", &["var_samp(", ")"]),
    ("pvariance", &["var_pop(", ")"]),
    ("stddev", &["stddev_samp(", ")"]),
    ("pstdev", &["stddev_pop(", ")"]),
];

/// py: `_project/project_duckdb_sql.py:59`
pub const FLOAT_OVERFLOW: &str = "Pietto Float overflow: the result is outside binary64";

/// What closes the `coalesce(` around a sum of the type `tag`, or of a Decimal of these digits: its
/// zero, which DuckDB would give ten digits of its own.
pub(super) fn zero_close(tag: &str, decimal: Option<(i64, i64)>) -> String {
    match decimal {
        Some((precision, scale)) => format!(", CAST(0 AS DECIMAL({precision},{scale})))"),
        None if tag == "Float" => ", 0.0)".to_owned(),
        None => ", 0)".to_owned(),
    }
}

/// The total of [`SumForm::Halves`] past the 38 digits that DuckDB holds.
pub const DECIMAL_OVERFLOW: &str = "Pietto Decimal overflow: the sum has more than 38 digits";

/// py: `_project/project_duckdb_sql.py:60`
pub const FLOAT_UNDERFLOW: &str = "Pietto Float underflow: a product of two non-zero Float values rounded to 0; use Int or scale the values";

/// A staged `Float` `/` fails where PostgreSQL's float8 division does: a zero divisor
/// (22012) and a non-zero dividend whose quotient rounds to 0 (22003).
pub const FLOAT_ZERO_DIVISOR: &str = "Pietto Float division by zero: a divisor was 0; test it first, as in y / z if z != 0.0 else None";

pub const FLOAT_QUOTIENT_UNDERFLOW: &str = "Pietto Float underflow: a quotient of a non-zero Float value rounded to 0; use Int or scale the values";

/// py: `_project/project_duckdb_sql.py:64`
pub const SIGNED64: (i64, i64) = (i64::MIN, i64::MAX);

fn lookup<'a, K: PartialEq + ?Sized, V: ?Sized>(
    table: &'a [(&K, &'a V)],
    key: &K,
) -> Option<&'a V> {
    table.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

fn aggregate(function: &str) -> Option<&'static [&'static str]> {
    AGGREGATES
        .iter()
        .find(|(name, _)| *name == function)
        .map(|(_, texts)| *texts)
}

/// py: `_project/project_duckdb_sql.py:68`
#[derive(Debug, Clone)]
pub struct DuckDBColumn {
    pub field: Option<i64>,
    pub label: String,
    pub function: Option<String>,
    pub extra_fields: Vec<i64>,
    pub value: Option<std::sync::Arc<crate::_project::project_duckdb_sql::DuckDBComputed>>,
}

/// py: `_project/project_duckdb_sql.py:80`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DuckDBRead {
    pub field: Option<i64>,
    pub function: Option<String>,
    pub extra_fields: Vec<i64>,
}

/// py: `_project/project_duckdb_sql.py:90`
#[derive(Debug, Clone)]
pub struct DuckDBLiteral {
    pub value: PyValue,
}

/// py: `_project/project_duckdb_sql.py:99`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DuckDBParameter {
    pub placeholder: i64,
    pub tag: String,
    pub decimal: Option<(i64, i64)>,
    pub nullable: bool,
}
impl DuckDBParameter {
    /// The placeholder in the cast to its type, as (text, token kind, token role).
    pub(super) fn fragments(&self) -> [(String, &'static str, &'static str); 3] {
        let cast = lookup(CASTS, self.tag.as_str())
            .unwrap_or_else(|| panic!("KeyError: {:?}", self.tag))
            .to_owned()
            + &self.decimal.as_ref().map(_pair).unwrap_or_default();
        [
            ("CAST(".to_owned(), "syntax", "anchor_open"),
            (format!("${}", self.placeholder), "parameter", "parameter"),
            (format!(" AS {cast})"), "syntax", "anchor_close"),
        ]
    }
}

/// A LIMIT: a literal, or a header parameter that every binding checks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DuckDBLimit {
    Static(i64),
    Parameter(Arc<DuckDBParameter>),
}

/// py: `_project/project_duckdb_sql.py:109`
#[derive(Debug, Clone)]
pub struct DuckDBComputed {
    /// Populated only for exact arithmetic and a Decimal `round`. An Int contributes (19, 0), and
    /// a literal one the digits it writes.
    pub decimal_inputs: Vec<(i64, i64)>,
    /// The type of that Decimal result, by the `DecimalRules` it was built with.
    pub digits: Option<(i64, i64)>,
    pub operator: String,
    pub operands: Vec<crate::py::DuckDBReadOrDuckDBLiteralOrDuckDBParameter>,
    pub tag: String,
}

pub fn null(term: &Term) -> bool {
    matches!(term, Term::DuckDBLiteral(l) if matches!(l.value, PyValue::None))
}

/// The NULL that a scalar call takes. DuckDB reads an untyped one beside `||` as a list.
pub(super) fn null_argument(operator: &str) -> &'static str {
    if operator == "concat" {
        "CAST(NULL AS VARCHAR)"
    } else {
        "NULL"
    }
}

fn uuid_parameter(term: &Term) -> bool {
    matches!(term, Term::DuckDBParameter(p) if p.tag == "UUID")
}

// The Arrow route runs one statement in its own auto-commit transaction.
// Converting through epoch microseconds avoids the host's local time zone.
const UTC_NOW: &str = "make_timestamp(epoch_us(now()))";

/// Precision and scale.
type Digits = (i64, i64);

/// The types of computed Decimals. `verify_artifact` builds the statement again with
/// the verifier's own formulas, so that a wrong one of emission cannot agree with itself.
#[derive(Clone, Copy)]
pub struct DecimalRules {
    /// `+`, `-` or `*`; None where the exact result has too many decimal places.
    pub(super) arithmetic: fn(&str, [Digits; 2]) -> Option<Digits>,
    /// The common type of a conditional's, a `coalesce`'s or a `nullif`'s values.
    pub(super) branches: fn(&[Digits]) -> Option<Digits>,
    pub(super) rounded: fn(Digits, i64) -> Option<Digits>,
}

/// The texts before, between and after the operands of a Decimal `+`, `-` or `*` of these digits,
/// where an Int literal is marked, so that DuckDB computes it exactly in the type `result`.
pub(super) fn decimal_operation(
    operator: &str,
    inputs: [(i64, i64); 2],
    literals: [bool; 2],
    result: (i64, i64),
) -> [String; 3] {
    // DuckDB's own type has the digits of `EMISSION`, but it multiplies two factors of at
    // most 18 digits in 64 bits and fails past 18 digits. One of 19 takes it to 128 bits. It
    // reads a BIGINT as DECIMAL(19,0), so only a literal of fewer digits needs a cast to them.
    let mut casts = [0, 1].map(|i| (literals[i] && inputs[i].0 < 19).then_some(inputs[i]));
    if operator == "*" && result.0 > 18 && inputs.iter().all(|(digits, _)| *digits <= 18) {
        casts[0] = Some((19, inputs[0].1));
    }
    let own = (EMISSION.arithmetic)(operator, [casts[0].unwrap_or(inputs[0]), inputs[1]]);
    let before = casts.map(|cast| if cast.is_some() { "CAST(" } else { "" });
    let [left, right] = casts.map(|cast| {
        cast.map_or(String::new(), |digits| {
            format!(" AS DECIMAL{})", _pair(&digits))
        })
    });
    let (open, close) = if own == Some(result) {
        ("(", ")".to_owned())
    } else {
        ("CAST(", format!(" AS DECIMAL{})", _pair(&result)))
    };
    [
        format!("{open}{}", before[0]),
        format!("{left} {operator} {}", before[1]),
        format!("{right}{close}"),
    ]
}

/// The rules of emission. A result of more than 38 digits has 38, and DuckDB fails the statement
/// for a value past them.
pub(super) const EMISSION: DecimalRules = DecimalRules {
    arithmetic: |operator, [left, right]| {
        let computed = decimal_types::arithmetic(operator, digits(left), digits(right))?;
        computed.ok().map(|computed| pair(computed.digits))
    },
    branches: |values| {
        let values: Vec<_> = values.iter().copied().map(digits).collect();
        Some(pair(decimal_types::branches(&values).digits))
    },
    rounded: |value, places| {
        let value = Fraction {
            core: Core::Value(digits(value)),
            steps: Vec::new(),
        };
        let rounded = value.at(places, Rounding::HalfAwayFromZero).ok()?;
        Some(pair(rounded.digits))
    },
};

pub(super) fn digits((precision, scale): (i64, i64)) -> DecimalType {
    DecimalType { precision, scale }
}

pub(super) fn pair(digits: DecimalType) -> (i64, i64) {
    (digits.precision, digits.scale)
}

/// What ends a LIMIT where relations meet other than by an inner or cross JOIN or a set operation.
/// DuckDB 2.0.1 takes a JOIN that keeps rows without a partner, as each `not any` and scalar read
/// becomes one, for one of 0 rows at most where a side has none by the statistics, as under
/// `k = 9` over a column that ends at 5, or is a stored CTE over an empty table, and the groups of
/// several grouping sets for no more than the rows of their input. It then drops a
/// LIMIT without an OFFSET, that of its own in an `EXISTS` too, and takes a sum for 0: it decides
/// the conditions on it, cuts it to a byte in an ORDER BY and adds without a check of the overflow.
/// `LIMIT 3 OFFSET 0` takes the time of `LIMIT 3`, but not in a list whose rows read the
/// outer row, where `Builder::collect` leaves the plain form.
pub(super) const NO_BOUND: &str = " OFFSET 0";

/// The texts around the two reads of a summed value whose bounds DuckDB is not to know. It has none
/// for a CASE that can give NULL; those of a function it computes where the value is a constant.
pub(super) const UNBOUNDED: [&str; 3] = ["CASE WHEN ", " IS NOT NULL THEN ", " END"];

/// How DuckDB sums a Decimal: the type of the total, and its form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DecimalSum {
    pub precision: i64,
    pub scale: i64,
    pub form: SumForm,
}
/// DuckDB's own `sum` fails where a running total leaves 128 bits, also where the total does not,
/// so on values of both signs its order of the rows decides.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SumForm {
    /// DuckDB's `sum`, where no running total can leave 128 bits before the total has 39 digits.
    Own,
    /// The sum of the positive values and that of the negative ones, of this many digits each.
    /// The running totals of one sign only grow, so whether one fails depends on no order.
    Signs(i64),
    /// The sums of the upper and of the lower 64 bits of each value, for a window that DuckDB
    /// computes from rows that no frame holds together. Outside a window it is far slower.
    Halves,
}
/// One part of a sum's SQL.
pub(super) enum SumPart {
    Open(String),
    Argument,
    /// The argument where the sum adds it up.
    Summed,
    /// The aggregate's `)`, or a window's `) OVER (...)`.
    Close,
    Text(String),
}
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
impl DecimalSum {
    /// The sum of values of these digits that all lie in `units` (of the last place), of at
    /// most `rows` of them, or of any number. With `parts` DuckDB also adds rows that no total
    /// of the result holds together, as in a moving window.
    pub(super) fn new(
        value: (i64, i64),
        units: (i128, i128),
        rows: Option<i128>,
        parts: bool,
    ) -> Self {
        let sum = pair(decimal_types::sum(digits(value)).digits);
        let most = units.0.saturating_abs().max(units.1.saturating_abs());
        let rows = rows.unwrap_or_else(|| i64::MAX.into());
        // Of values of one sign, every running total lies between 0 and the total, which
        // DuckDB checks against 38 digits.
        let one_sign = units.0 >= 0 || units.1 <= 0;
        let form = if most.checked_mul(rows).is_some() || one_sign && !parts {
            SumForm::Own
        } else if parts {
            SumForm::Halves
        } else {
            SumForm::Signs(value.0)
        };
        Self {
            precision: sum.0,
            scale: sum.1,
            form,
        }
    }

    /// The type that every sum of this form has: past 19 digits DuckDB holds the total in all 38.
    fn holds(&self) -> bool {
        (1..=MAX_PRECISION).contains(&self.precision)
            && (0..=self.precision).contains(&self.scale)
            && match self.form {
                SumForm::Own => self.precision > 19,
                SumForm::Signs(digits) => {
                    self.precision == MAX_PRECISION
                        && (self.scale.max(20)..=MAX_PRECISION).contains(&digits)
                }
                SumForm::Halves => self.precision == MAX_PRECISION,
            }
    }

    pub(super) fn parts(&self) -> Vec<SumPart> {
        use SumPart::{Argument, Close, Open, Summed, Text};
        match self.form {
            SumForm::Own if self.precision == MAX_PRECISION => {
                return vec![Open("sum(".to_owned()), Summed, Close];
            }
            SumForm::Own => {
                let cast = format!(" AS DECIMAL({},{}))", self.precision, self.scale);
                return vec![
                    Text("CAST(".to_owned()),
                    Open("sum(".to_owned()),
                    Summed,
                    Close,
                    Text(cast),
                ];
            }
            SumForm::Signs(digits) => {
                // A NULL stands in both sums, so a group without a value has no total. DuckDB
                // gives a bare 0 ten digits, and the CASE with it.
                let zero = format!("CAST(0 AS DECIMAL({digits},{}))", self.scale);
                let mut parts = vec![Text("(".to_owned())];
                for (other, after) in [("<", " + "), (">", ")")] {
                    parts.extend([
                        Open("sum(CASE WHEN ".to_owned()),
                        Argument,
                        Text(format!(" {other} {zero} THEN {zero} ELSE ")),
                        Summed,
                        Text(" END".to_owned()),
                        Close,
                        Text(after.to_owned()),
                    ]);
                }
                return parts;
            }
            SumForm::Halves => {}
        }
        // `{upper}` and `{lower}` are the sums of the halves of the value's digits, read as one
        // integer; `{total}` is `{high} * 2^64 + {low}`. The first test keeps it in 128 bits.
        let high = "({upper} + ({lower} >> 64))";
        let total = format!("({high} * 18446744073709551616 + ({{lower}} & 18446744073709551615))");
        let place = match self.scale {
            0 => String::new(),
            scale => {
                let zeros = "0".repeat(usize::try_from(scale - 1).unwrap_or(0));
                format!(" * CAST('0.{zeros}1' AS DECIMAL({scale},{scale}))")
            }
        };
        let text = format!(
            "CASE WHEN {{upper}} IS NULL THEN NULL WHEN {high} BETWEEN -5421010862427522171 AND \
             5421010862427522170 AND abs({total}) <= 99999999999999999999999999999999999999 THEN \
             CAST(CAST({total} AS VARCHAR) AS DECIMAL(38,0)){place} ELSE error({}) END",
            _text(DECIMAL_OVERFLOW)
        );
        let mut parts = Vec::new();
        for piece in text.split_inclusive('}') {
            let (before, half) = match piece.rsplit_once('{') {
                Some((before, "upper}")) => (before, " >> 64"),
                Some((before, _)) => (before, " & 18446744073709551615"),
                None => {
                    parts.push(Text(piece.to_owned()));
                    break;
                }
            };
            parts.extend([
                Text(before.to_owned()),
                Open("sum(CAST(replace(CAST(".to_owned()),
                Summed,
                Text(format!(" AS VARCHAR), '.', '') AS HUGEINT){half}")),
                Close,
            ]);
        }
        parts
    }
}

/// The (precision, scale) of `Decimal(value)`, or of `Decimal(value, p, s)` whose digits
/// `declared` names; None where a decimal place of the value would be lost.
pub(super) fn decimal_converted(
    value: (i64, i64),
    declared: Option<(i64, i64)>,
) -> Option<(i64, i64)> {
    let computed = decimal_types::converted(digits(value), declared.map(digits)).ok()?;
    Some(pair(computed.digits)).filter(|(precision, _)| *precision <= MAX_PRECISION)
}

/// A calendar call as the flat and the staged path write it: the text before each read of an
/// operand, with the operand's position, and the closing text.
pub(super) struct CalendarForm {
    pub(super) reads: Vec<(String, usize)>,
    pub(super) close: String,
}

/// How a form tests its result.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Guard {
    /// Not at all: this is a second read of a value that the first one tests.
    Read,
    Plain,
    /// Out of DuckDB's sight, since the test alone reads an operand with the guards inside it.
    /// DuckDB takes a test away where the range that it knows of the value decides it, as that of
    /// `CASE WHEN .. THEN 1 ELSE 2 END`, and it knows none of an `xor`, which changes no value.
    Nested,
    /// The same, where no operand reads a column. DuckDB knows such a value before the query runs.
    Known,
}
impl Guard {
    /// Whether the test alone reads an operand with the guards inside it.
    pub(super) fn hidden(self) -> bool {
        matches!(self, Self::Nested | Self::Known)
    }
    /// The text on both sides of the tested number.
    pub(super) fn around(self) -> [&'static str; 2] {
        if self.hidden() {
            ["xor(", ", 0)"]
        } else {
            ["", ""]
        }
    }
}

/// The form of a calendar call; `unit` is the one of a `date_trunc`. DuckDB's own dates go past
/// 9999-12-31 and before 1000-01-01, so an `add_months` and a week hold a guard, which a second
/// read of their value leaves to the first. DuckDB computes an expression that it reads twice
/// before the CASE around it, so months that no result has wrap instead of failing.
pub(super) fn calendar_form(
    operator: &str,
    count: usize,
    tag: &str,
    unit: Option<&str>,
    guard: Guard,
) -> Option<CalendarForm> {
    let guarded = guard != Guard::Read;
    let [open, end] = guard.around();
    let year = format!(" + to_months(CAST(CASE WHEN {open}year(");
    let form = |reads: &[(&str, usize)], close: &'static str| {
        let reads = reads.iter().map(|(text, at)| ((*text).to_owned(), *at));
        Some(CalendarForm {
            reads: reads.collect(),
            close: close.to_owned(),
        })
    };
    let raise = |text: &str| format!(" THEN error({}) ELSE ", _text(text));
    match (operator, count, tag) {
        ("add_months", 2, "Date") if guarded => {
            let raise = format!(
                " AS HUGEINT){end} NOT BETWEEN 12001 AND 120000{}",
                raise(DATE_OUT_OF_RANGE)
            );
            form(
                &[
                    ("CAST((", 0),
                    (&year, 0),
                    (") * 12 + month(", 0),
                    (") + CAST(", 1),
                    (&raise, 1),
                ],
                " % 108000 END AS INTEGER))) AS DATE)",
            )
        }
        ("add_months", 2, "Date") => form(
            &[("CAST((", 0), (" + to_months(CAST(", 1)],
            " % 108000 AS INTEGER))) AS DATE)",
        ),
        ("add_months", 2, "Timestamp") if guarded => {
            // The last day of the range ends half a second early.
            let raise = format!(
                " % 108000 AS INTEGER)) > TIMESTAMP '9999-12-31 23:59:59.499999'{}",
                raise(TIMESTAMP_OUT_OF_RANGE)
            );
            let range = format!(" AS HUGEINT){end} NOT BETWEEN 12001 AND 120000 OR ");
            form(
                &[
                    ("(", 0),
                    (&year, 0),
                    (") * 12 + month(", 0),
                    (") + CAST(", 1),
                    (&range, 0),
                    (" + to_months(CAST(", 1),
                    (&raise, 1),
                ],
                " % 108000 END AS INTEGER)))",
            )
        }
        ("add_months", 2, "Timestamp") => form(
            &[("(", 0), (" + to_months(CAST(", 1)],
            " % 108000 AS INTEGER)))",
        ),
        // Only the week of the first five days starts before the range.
        ("date_trunc", 2, "Date") if guarded && unit == Some("week") => {
            let raise = raise(DATE_OUT_OF_RANGE);
            let (test, raise) = if guard.hidden() {
                let days = format!(" - DATE '1000-01-01'{end} < 5{raise}CAST(date_trunc(");
                (format!("CASE WHEN {open}"), days)
            } else {
                let day = format!(" < DATE '1000-01-06'{raise}CAST(date_trunc(");
                ("CASE WHEN ".to_owned(), day)
            };
            form(&[(&test, 1), (&raise, 0), (", ", 1)], ") AS DATE) END")
        }
        ("date_trunc", 2, "Timestamp") if guarded && unit == Some("week") => {
            let raise = raise(TIMESTAMP_OUT_OF_RANGE);
            let (test, raise) = if guard.hidden() {
                let first = MIN_TIMESTAMP_TICKS + 5 * DAY;
                let ticks = format!("){end} < {first}{raise}date_trunc(");
                (format!("CASE WHEN {open}epoch_us("), ticks)
            } else {
                let day = format!(" < TIMESTAMP '1000-01-06 00:00:00'{raise}date_trunc(");
                ("CASE WHEN ".to_owned(), day)
            };
            form(&[(&test, 1), (&raise, 0), (", ", 1)], ") END")
        }
        ("date_trunc", 2, "Date") => form(&[("CAST(date_trunc(", 0), (", ", 1)], ") AS DATE)"),
        ("date_trunc", 2, "Timestamp") => form(&[("date_trunc(", 0), (", ", 1)], ")"),
        // The difference of the two calendar months, less one where the first value moved by it
        // is after the second.
        ("months_between", 2, "Int") => form(
            &[
                ("(datediff('month', ", 0),
                (", ", 1),
                (") - CASE WHEN ", 0),
                (" + to_months(CAST(datediff('month', ", 0),
                (", ", 1),
                (") AS INTEGER)) > ", 1),
            ],
            " THEN 1 ELSE 0 END)",
        ),
        ("date_of", 1, "Date") => form(&[("CAST(", 0)], " AS DATE)"),
        ("year", 1, "Int") => form(&[("year(", 0)], ")"),
        ("month", 1, "Int") => form(&[("month(", 0)], ")"),
        ("day", 1, "Int") => form(&[("day(", 0)], ")"),
        ("hour", 1, "Int") => form(&[("hour(", 0)], ")"),
        ("minute", 1, "Int") => form(&[("minute(", 0)], ")"),
        ("second", 1, "Int") => form(&[("second(", 0)], ")"),
        // DuckDB's holds the seconds.
        ("microsecond", 1, "Int") => form(&[("(microsecond(", 0)], ") % 1000000)"),
        ("quarter", 1, "Int") => form(&[("quarter(", 0)], ")"),
        ("weekday", 1, "Int") => form(&[("(isodow(", 0)], ") - 1)"),
        ("day_of_year", 1, "Int") => form(&[("dayofyear(", 0)], ")"),
        ("iso_year", 1, "Int") => form(&[("isoyear(", 0)], ")"),
        ("iso_week", 1, "Int") => form(&[("weekofyear(", 0)], ")"),
        _ => None,
    }
}

impl DuckDBComputed {
    /// Whether the node reads a value. A conversion, and `coalesce` and `nullif` of an `Int`, may
    /// have only the numbers that stand for the `let` names of constants.
    pub(super) fn has_input(&self) -> bool {
        matches!(self.operator.as_str(), "now" | "parameter" | "cast")
            || matches!(self.operator.as_str(), "coalesce" | "nullif") && self.tag == "Int"
            || matches!(self.operator.as_str(), "is_null" | "is_not_null")
                && matches!(self.operands.as_slice(), [arg] if uuid_parameter(arg))
            || self
                .operands
                .iter()
                .any(|o| matches!(o, Term::DuckDBRead(_) | Term::StatementTime))
    }

    /// The decimal places of a `round`.
    fn places(&self) -> Option<i64> {
        match self.operands.as_slice() {
            [Term::DuckDBRead(_)] => Some(0),
            [Term::DuckDBRead(_), Term::DuckDBLiteral(literal)] => match &literal.value {
                PyValue::Int(n) => n.decimal_unlimited().parse().ok(),
                _ => None,
            },
            _ => None,
        }
    }

    /// This node with the type of its Decimal arithmetic or `round` by `rules`; None in it for any
    /// other node, and for a shape or a rounding that DuckDB does not hold.
    pub(super) fn typed(mut self, rules: &DecimalRules) -> Self {
        let held = |&(p, s): &(i64, i64)| (1..=MAX_PRECISION).contains(&p) && (0..=p).contains(&s);
        if self.tag != "Decimal" || !self.decimal_inputs.iter().all(held) {
            return self;
        }
        self.digits = match (self.operator.as_str(), self.decimal_inputs.as_slice()) {
            // Rounding 38 integer digits to tens can carry past what DuckDB holds, without an
            // error.
            ("round", &[value]) => (self.places())
                .filter(|places| {
                    (-30..=30).contains(places) && (value != (MAX_PRECISION, 0) || *places >= 0)
                })
                .and_then(|places| (rules.rounded)(value, places)),
            ("+" | "-", &[value]) if self.operands.len() == 1 => Some(value),
            (operator, &[left, right]) => (rules.arithmetic)(operator, [left, right]),
            _ => None,
        };
        self
    }

    pub(super) fn rounded_decimal(&self) -> Option<(i64, i64)> {
        self.digits.filter(|_| self.operator == "round")
    }

    /// `scalar_form`, and around a Decimal `round` the CAST to its type: DuckDB's own result
    /// keeps the precision of the value, which a carry to tens can pass.
    pub(super) fn form(&self) -> Option<(String, &'static str, String)> {
        let (mut open, mut separator, close) = self.scalar_form()?;
        let Some(rounded) = self.rounded_decimal() else {
            return Some((open.to_owned(), separator, close.to_owned()));
        };
        if self.places().is_some_and(|places| places < 0) && self.decimal_inputs[0].1 == 0 {
            (open, separator) = ("round(CAST(", " AS DECIMAL(38,0)), CAST(");
        }
        Some((
            format!("CAST({open}"),
            separator,
            format!("{close} AS DECIMAL{})", _pair(&rounded)),
        ))
    }

    /// The result fits a Decimal128 even at the extremes of both input domains.
    pub fn decimal_shape(&self) -> Option<(i64, i64)> {
        self.digits.filter(|_| self.operator != "round")
    }

    pub fn needs_int_bounds(&self) -> bool {
        self.tag == "Int"
            && (self.is_arithmetic()
                || matches!(self.operator.as_str(), "abs" | "negate" | "positive"))
    }

    fn is_arithmetic(&self) -> bool {
        matches!(self.operator.as_str(), "+" | "-" | "*" | "//" | "%")
    }

    /// The form of a calendar call, whose operands are fields, literals and parameters.
    pub(super) fn calendar(&self) -> Option<CalendarForm> {
        let unit = match self.operands.first() {
            Some(Term::DuckDBLiteral(literal)) => match &literal.value {
                PyValue::Str(text) => text.as_str(),
                _ => None,
            },
            _ => None,
        };
        let uuid = self.operands.iter().any(uuid_parameter);
        (self.decimal_inputs.is_empty() && !uuid)
            .then(|| {
                calendar_form(
                    &self.operator,
                    self.operands.len(),
                    &self.tag,
                    unit,
                    Guard::Plain,
                )
            })
            .flatten()
    }

    /// Whether the node is a scalar call or test that has a form.
    pub fn is_scalar(&self) -> bool {
        self.scalar_form().is_some() || self.calendar().is_some()
    }

    /// DuckDB's LIKE has no escape character of its own. With the clause it is the function
    /// `like_escape`, which DuckDB neither moves below a JOIN nor runs with its fast search.
    fn like_close(&self) -> &'static str {
        match self.operands.get(1) {
            Some(Term::DuckDBLiteral(pattern)) if matches!(&pattern.value, PyValue::Str(text) if text.as_str().is_some_and(|text| !text.contains('!'))) => {
                ")"
            }
            _ => " ESCAPE '!')",
        }
    }

    /// SQL punctuation belongs to the renderer. A plan name never becomes SQL.
    pub fn scalar_form(&self) -> Option<(&'static str, &'static str, &'static str)> {
        let result = self.tag.as_str();
        if self.rounded_decimal().is_some() {
            return Some(if self.operands.len() == 1 {
                ("round(", "", ")")
            } else {
                ("round(", ", CAST(", " AS INTEGER))")
            });
        }
        if !self.decimal_inputs.is_empty() || lookup(CASTS, result).is_none() {
            return None;
        }
        // The BLOB cast represents a UUID only in these positions.
        // The plan separately checks the domain of every field read.
        let admitted = match (result, self.operator.as_str()) {
            ("UUID", operator) => matches!(operator, "parameter" | "coalesce" | "nullif"),
            (_, "==" | "!=" | "same_value" | "is_null" | "is_not_null") => true,
            _ => !self.operands.iter().any(uuid_parameter),
        };
        if !admitted {
            return None;
        }
        Some(
            match (self.operator.as_str(), self.operands.len(), result) {
                ("now", 0, "Timestamp") => (UTC_NOW, "", ""),
                ("parameter", 1, _) if matches!(&self.operands[0], Term::DuckDBParameter(p) if p.tag == result) => {
                    ("", "", "")
                }
                ("round", 1, "Float") => ("round(", "", ")"),
                ("len", 1, "Int") => ("length(", "", ")"),
                ("lower", 1, "Text") => ("lower(", "", ")"),
                ("upper", 1, "Text") => ("upper(", "", ")"),
                ("trim", 1, "Text") => ("trim(", "", ", ' ')"),
                ("substr", 3, "Text") => ("substr(", ", ", ")"),
                ("lpad", 3, "Text") if matches!(self.operands[0], Term::DuckDBRead(_)) => {
                    ("lpad(", ", ", ")")
                }
                ("replace", 3, "Text") => ("replace(", ", ", ")"),
                ("concat", 2.., "Text") => ("(", " || ", ")"),
                ("contains", 2, "Bool") => ("contains(", ", ", ")"),
                ("matches", 2, "Bool") => ("regexp_matches(", ", ", ")"),
                ("like", 2, "Bool") => ("(", " LIKE ", self.like_close()),
                ("not like", 2, "Bool") => ("(", " NOT LIKE ", self.like_close()),
                ("starts_with", 2, "Bool") => ("starts_with(", ", ", ")"),
                ("ends_with", 2, "Bool") => ("ends_with(", ", ", ")"),
                ("==", 2, "Bool") => ("(", " = ", ")"),
                ("!=", 2, "Bool") => ("(", " <> ", ")"),
                ("<", 2, "Bool") => ("(", " < ", ")"),
                ("<=", 2, "Bool") => ("(", " <= ", ")"),
                (">", 2, "Bool") => ("(", " > ", ")"),
                (">=", 2, "Bool") => ("(", " >= ", ")"),
                ("same_value", 2, "Bool") => ("(", " IS NOT DISTINCT FROM ", ")"),
                ("is_null", 1, "Bool") => ("(", "", " IS NULL)"),
                ("is_not_null", 1, "Bool") => ("(", "", " IS NOT NULL)"),
                ("coalesce", 2.., _) => ("coalesce(", ", ", ")"),
                ("nullif", 2, _) => ("nullif(", ", ", ")"),
                ("if", 3, _) => ("CASE WHEN ", " THEN ", " END"),
                ("cast", 1, "Float") => ("CAST(", "", " AS DOUBLE)"),
                ("cast", 1, "Text") => ("CAST(", "", " AS VARCHAR)"),
                ("negate", 1, "Int") => ("-(", "", ")"),
                ("positive", 1, "Int") => ("(", "", ")"),
                ("abs", 1, "Int" | "Float" | "Decimal") => ("abs(", "", ")"),
                ("sign", 1, "Int") => ("CAST(sign(", "", ") AS BIGINT)"),
                _ => return None,
            },
        )
    }
}

/// py: `_project/project_duckdb_sql.py:124`
#[derive(Debug, Clone)]
pub struct DuckDBComparison {
    pub left: crate::py::DuckDBReadOrDuckDBLiteralOrDuckDBParameter,
    pub operator: String,
    pub right: crate::py::DuckDBReadOrDuckDBLiteralOrDuckDBParameter,
}

/// py: `_project/project_duckdb_sql.py:133`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DuckDBNullTest {
    pub read: std::sync::Arc<crate::_project::project_duckdb_sql::DuckDBRead>,
    pub negated: bool,
}

/// py: `_project/project_duckdb_sql.py:141`
#[derive(Debug, Clone)]
pub struct DuckDBLogic {
    pub operator: String,
    pub operands: Vec<crate::_project::project_duckdb_sql::Predicate>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Test {
    Boolean,
    Between,
    In,
    NotIn,
}

/// py: `_project/project_duckdb_sql.py:149`
#[derive(Debug, Clone)]
pub enum Predicate {
    Scalar(Arc<DuckDBComputed>),
    FieldTest {
        test: Test,
        read: Arc<DuckDBRead>,
        // A missing operand is an authored NULL in a bound or list.
        options: Vec<Option<Term>>,
    },
    DuckDBComparison(std::sync::Arc<crate::_project::project_duckdb_sql::DuckDBComparison>),
    DuckDBNullTest(std::sync::Arc<crate::_project::project_duckdb_sql::DuckDBNullTest>),
    DuckDBLogic(std::sync::Arc<crate::_project::project_duckdb_sql::DuckDBLogic>),
}

/// The computed value that an ORDER BY key reads.
#[derive(Debug, Clone)]
pub enum DuckDBOrderValue {
    /// Of the output at this position.
    Output(usize),
    /// Of no output.
    Hidden(Arc<DuckDBComputed>),
}

/// py: `_project/project_duckdb_sql.py:153`
#[derive(Debug, Clone)]
pub struct DuckDBOrderKey {
    pub field: Option<i64>,
    pub function: Option<String>,
    pub extra_fields: Vec<i64>,
    pub computed: Option<DuckDBOrderValue>,
    pub descending: bool,
    pub nulls_first: bool,
}

/// py: `_project/project_duckdb_sql.py:163`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DuckDBJoin {
    pub kind: String,
    pub start: i64,
    /// The two fields of each test in their written order, and whether it is `same_value`.
    pub on: Vec<(i64, i64, bool)>,
    /// The final authored test is the backward time comparison.
    pub asof: bool,
}

/// py: `_project/project_duckdb_sql.py:174`
#[derive(Debug, Clone)]
pub struct DuckDBSelect {
    /// Whether it may have tests earlier than the query, some of which stand there again.
    pub early: bool,
    pub stages: Option<Arc<super::project_duckdb_emission::DuckDBStages>>,
    pub distinct: bool,
    pub relation: String,
    pub columns: Vec<std::sync::Arc<crate::_project::project_duckdb_sql::DuckDBColumn>>,
    /// Each source ordinal whose Decimal sum is an output, including order-key restatements.
    pub decimal_sums: std::collections::BTreeMap<i64, DecimalSum>,
    /// Each source ordinal whose sum can find nothing to add: its SQL gives 0 there.
    pub zero_sums: std::collections::BTreeSet<i64>,
    pub float_aggregates: std::collections::BTreeSet<(i64, String)>,
    /// The `Float` keys of `group_by`, which computed outputs read with [`ONE_ZERO`].
    pub float_keys: std::collections::BTreeSet<i64>,
    /// The positions of the outputs that end with [`ONE_ZERO`].
    pub float_picks: std::collections::BTreeSet<usize>,
    pub r#where: Option<crate::_project::project_duckdb_sql::Predicate>,
    pub group_by: Vec<i64>,
    pub having: Option<crate::_project::project_duckdb_sql::Predicate>,
    pub order_by: Vec<std::sync::Arc<crate::_project::project_duckdb_sql::DuckDBOrderKey>>,
    pub limit: Option<DuckDBLimit>,
    /// The ordinal of the header parameter that each placeholder reads, `$1`'s first.
    pub parameters: Vec<i64>,
    pub joins: Vec<std::sync::Arc<crate::_project::project_duckdb_sql::DuckDBJoin>>,
}
impl DuckDBSelect {
    /// The values that ORDER BY computes, in order.
    fn hidden(&self) -> impl Iterator<Item = &Arc<DuckDBComputed>> {
        self.order_by.iter().filter_map(|key| match &key.computed {
            Some(DuckDBOrderValue::Hidden(value)) => Some(value),
            _ => None,
        })
    }

    /// py: line 185
    pub fn nodes(&self) -> i64 {
        if let Some(stages) = &self.stages {
            return stages.nodes();
        }
        let arguments = self
            .columns
            .iter()
            .filter(|c| c.function.is_some() && c.field.is_some())
            .map(|c| 1 + c.extra_fields.len())
            .sum::<usize>()
            + self
                .columns
                .iter()
                .filter_map(|c| c.value.as_ref())
                .chain(self.hidden())
                .map(|v| v.operands.len())
                .sum::<usize>();
        i64::from(self.distinct)
            + node_count(
                self.columns.len() as i64,
                arguments as i64,
                self.group_by.len() as i64,
                [&self.r#where, &self.having]
                    .into_iter()
                    .flatten()
                    .map(_size)
                    .sum(),
                self.order_by.len() as i64,
                i64::from(self.limit.is_some()),
                self.joins
                    .iter()
                    .map(|j| {
                        let n = j.on.len() as i64;
                        if j.kind == "CROSS" && j.on.is_empty() {
                            2
                        } else if j.asof {
                            // Rule 16 counts the plan's `on`, whatever form writes it: the
                            // authored tests with AND NOT ANY, then one more comparison in
                            // the nested predicate.
                            7 + 8 * n
                        } else {
                            1 + 4 * n
                        }
                    })
                    .sum(),
            )
    }
}

/// py: `_project/project_duckdb_sql.py:198`
pub fn _size(node: &crate::_project::project_duckdb_sql::Predicate) -> i64 {
    match node {
        Predicate::DuckDBLogic(logic) => 1 + logic.operands.iter().map(_size).sum::<i64>(),
        Predicate::Scalar(node) => 1 + node.operands.len() as i64,
        Predicate::DuckDBNullTest(_) => 2,
        Predicate::DuckDBComparison(comparison) => {
            // A single UTC date token represents both date_of and now.
            3 + i64::from(matches!(comparison.left, Term::StatementDate))
                + i64::from(matches!(comparison.right, Term::StatementDate))
        }
        Predicate::FieldTest { test, options, .. } => {
            if *test == Test::Boolean {
                1
            } else {
                2 + options.len() as i64
            }
        }
    }
}

/// py: `_project/project_duckdb_sql.py:204`
pub fn node_count(
    columns: i64,
    arguments: i64,
    keys: i64,
    predicates: i64,
    orders: i64,
    limits: i64,
    joins: i64,
) -> i64 {
    2 + 2 * columns + arguments + keys + predicates + 2 * orders + limits + joins
}

/// One element of a token's symbolic `subject` tuple: a name or a position.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SubjectPart {
    Name(&'static str),
    Index(i64),
}

/// py: `_project/project_duckdb_sql.py:224`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Token {
    pub start: i64,
    pub end: i64,
    pub kind: String,
    pub role: String,
    pub subject: Vec<SubjectPart>,
}

/// py: `_project/project_duckdb_sql.py:242`
pub fn _quoted(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// py: `_project/project_duckdb_sql.py:246`
pub fn relation(position: i64) -> String {
    format!("pietto_arrow_{position}")
}

use SubjectPart::{Index as I, Name as N};

fn with(subject: &[SubjectPart], part: SubjectPart) -> Vec<SubjectPart> {
    let mut inner = subject.to_vec();
    inner.push(part);
    inner
}

struct Renderer<'a> {
    ast: &'a DuckDBSelect,
    chunks: Vec<u8>,
    tokens: Vec<Arc<Token>>,
    /// Inside a computed output.
    computing: bool,
    /// Inside a computed key of ORDER BY, where a bare name is an output's first.
    ordering: bool,
}

impl Renderer<'_> {
    fn emit(&mut self, text: &str, kind: &str, role: &str, subject: &[SubjectPart]) {
        let start = self.chunks.len() as i64;
        // Each call of a `def` writes its texts again. The emitter refuses longer SQL.
        if start > MAX_SQL_BYTES {
            return;
        }
        self.chunks.extend_from_slice(text.as_bytes());
        self.tokens.push(Arc::new(Token {
            start,
            end: self.chunks.len() as i64,
            kind: kind.to_owned(),
            role: role.to_owned(),
            subject: subject.to_vec(),
        }));
    }

    /// One JOIN line, each side of each equality in its written position.
    fn join(&mut self, position: i64, join: &DuckDBJoin) {
        let text = format!(" {} JOIN temp.main.", join.kind);
        self.emit(&text, "syntax", "join", &[N("join"), I(position)]);
        let name = _quoted(&relation(position + 1));
        let source = [N("join_source"), I(position)];
        self.emit(&name, "identifier", "relation", &source);
        if join.kind == "CROSS" && join.on.is_empty() {
            return;
        }
        self.emit(" ON ", "syntax", "on", &[N("join"), I(position)]);
        for (pair, sides) in join.on.iter().enumerate() {
            let equality = [N("join_on"), I(position), I(pair as i64)];
            if pair > 0 {
                let and = [N("join"), I(position)];
                self.emit(" AND ", "syntax", "logical_operator", &and);
            }
            for (side, field) in [sides.0, sides.1].into_iter().enumerate() {
                if side > 0 {
                    let operator = if sides.2 {
                        " IS NOT DISTINCT FROM "
                    } else {
                        " = "
                    };
                    self.emit(operator, "syntax", "operator", &equality);
                }
                let subject = with(&equality, I(side as i64));
                self.value(Some(field), None, &[], false, &[], &subject);
            }
        }
    }

    /// A backward asof JOIN keeps every tied latest row (`latest` of the plan's `on`), which
    /// DuckDB's ASOF alone would not: its ASOF picks the latest (keys, time) of `"m"`, the
    /// distinct (keys, time) of the joined rows that some earlier row can choose (`"lb"`: each
    /// key's latest earlier time), and a JOIN back returns every joined row of those (keys,
    /// time). No `"m"` or `"lb"` row has a NULL, so a NULL key or time matches nothing. The
    /// earlier rows are the FROM relation and the JOINs before this one, written again in `"lb"`.
    fn asof(&mut self, position: i64, join: &DuckDBJoin) {
        let (this, any) = ([N("join"), I(position)], [N("latest"), I(position)]);
        let later = |pair: usize| [N("later_on"), I(position), I(pair as i64)];
        let last = join.on.len().saturating_sub(1);
        // Each test's earlier and joined fields and its column in "m" and "lb".
        let sides: Vec<(i64, i64, String)> = (join.on.iter().enumerate())
            .map(|(pair, &(a, b, _))| {
                let (earlier, joined) = if a < join.start { (a, b) } else { (b, a) };
                let name = if pair == last {
                    "t".into()
                } else {
                    format!("k{pair}")
                };
                (earlier, joined, name)
            })
            .collect();
        let text = format!(" ASOF {} JOIN (SELECT DISTINCT ", join.kind);
        self.emit(&text, "syntax", "join", &this);
        for (pair, (_, joined, name)) in sides.iter().enumerate() {
            if pair > 0 {
                self.emit(", ", "syntax", "separator", &any);
            }
            let read = with(&later(pair), I(1));
            self.value(Some(*joined), None, &[], false, &[], &read);
            self.emit(&format!(" AS \"{name}\""), "syntax", "alias", &any);
        }
        self.emit(" FROM temp.main.", "syntax", "from", &any);
        let name = _quoted(&relation(position + 1));
        let source = [N("join_source"), I(position)];
        self.emit(&name, "identifier", "relation", &source);
        self.emit(" INNER JOIN (SELECT ", "syntax", "join", &any);
        for (pair, (earlier, _, name)) in sides.iter().enumerate() {
            let read = with(&later(pair), I(0));
            if pair == last {
                self.emit("max(", "syntax", "aggregate_open", &any);
                self.value(Some(*earlier), None, &[], false, &[], &read);
                self.emit(")", "syntax", "aggregate_close", &any);
                self.emit(" AS \"hi\"", "syntax", "alias", &any);
            } else {
                self.value(Some(*earlier), None, &[], false, &[], &read);
                self.emit(&format!(" AS \"{name}\", "), "syntax", "alias", &any);
            }
        }
        self.emit(" FROM temp.main.", "syntax", "from", &any);
        let first = _quoted(RELATION);
        self.emit(&first, "identifier", "relation", &[N("source")]);
        let ast = self.ast;
        for (before, earlier) in ast.joins.iter().take(position as usize).enumerate() {
            self.join(before as i64, earlier);
        }
        self.emit(" WHERE ", "syntax", "where", &any);
        for (pair, (earlier, _, _)) in sides.iter().enumerate() {
            if pair > 0 {
                self.emit(" AND ", "syntax", "logical_operator", &any);
            }
            let read = with(&later(pair), I(0));
            self.value(Some(*earlier), None, &[], false, &[], &read);
            self.emit(" IS NOT NULL", "syntax", "null_test", &any);
        }
        // DuckDB takes a test of the WHERE to the earlier rows, but not to this second read of them. A
        // RIGHT or FULL JOIN after this one also returns rows without them.
        let extends = |join: &Arc<DuckDBJoin>| matches!(join.kind.as_str(), "RIGHT" | "FULL");
        let extended = ast.joins.iter().skip(position as usize + 1).any(extends);
        let tests: Vec<(&Predicate, Vec<SubjectPart>)> = match &ast.r#where {
            Some(Predicate::DuckDBLogic(logic)) if logic.operator == "AND" => {
                let at = |n| vec![N("predicate"), I(n as i64)];
                (logic.operands.iter().enumerate())
                    .map(|(n, test)| (test, at(n)))
                    .collect()
            }
            Some(test) => vec![(test, vec![N("predicate")])],
            None => Vec::new(),
        };
        // None beside one that can fail, which DuckDB could then run for other rows.
        let certain = tests.iter().all(|(test, _)| reads_before(test, i64::MAX));
        for (test, subject) in &tests {
            if ast.early && !extended && certain && reads_before(test, join.start) {
                self.emit(" AND (", "syntax", "logical_operator", &any);
                self.predicate(test, false, subject);
                self.emit(")", "syntax", "group_close", &any);
            }
        }
        if last > 0 {
            self.emit(" GROUP BY ", "syntax", "group_by", &any);
            for (pair, (earlier, _, _)) in sides[..last].iter().enumerate() {
                if pair > 0 {
                    self.emit(", ", "syntax", "separator", &any);
                }
                let read = with(&later(pair), I(0));
                self.value(Some(*earlier), None, &[], false, &[], &read);
            }
        }
        self.emit(") AS \"lb\" ON ", "syntax", "on", &any);
        for (pair, (_, joined, name)) in sides.iter().enumerate() {
            if pair > 0 {
                self.emit(" AND ", "syntax", "logical_operator", &any);
            }
            let read = with(&later(pair), I(1));
            self.value(Some(*joined), None, &[], false, &[], &read);
            let (operator, bound) = if pair == last {
                (" <= ", "\"lb\".\"hi\"".to_owned())
            } else {
                (" = ", format!("\"lb\".\"{name}\""))
            };
            self.emit(operator, "syntax", "operator", &later(pair));
            self.emit(&bound, "identifier", "column", &with(&later(pair), I(0)));
        }
        self.emit(") AS \"m\" ON ", "syntax", "on", &this);
        self.tests(position, join, &sides, true);
        let text = format!(" {} JOIN temp.main.", join.kind);
        self.emit(&text, "syntax", "join", &this);
        self.emit(&name, "identifier", "relation", &source);
        self.emit(" ON ", "syntax", "on", &this);
        self.tests(position, join, &sides, false);
    }

    /// The asof JOIN's tests in written order, against `"m"`: in its ASOF (`asof`), each earlier
    /// field, `>=` or `<=` for the time as written; in the JOIN back, each joined field, `=`.
    fn tests(
        &mut self,
        position: i64,
        join: &DuckDBJoin,
        sides: &[(i64, i64, String)],
        asof: bool,
    ) {
        for (pair, (&written, (_, _, name))) in join.on.iter().zip(sides).enumerate() {
            let equality = [N("join_on"), I(position), I(pair as i64)];
            if pair > 0 {
                let and = [N("join"), I(position)];
                self.emit(" AND ", "syntax", "logical_operator", &and);
            }
            for (side, field) in [written.0, written.1].into_iter().enumerate() {
                if side > 0 {
                    let operator = match (asof && pair + 1 == join.on.len(), written.0 < join.start)
                    {
                        (false, _) => " = ",
                        (true, true) => " >= ",
                        (true, false) => " <= ",
                    };
                    self.emit(operator, "syntax", "operator", &equality);
                }
                let subject = with(&equality, I(side as i64));
                if (field < join.start) == asof {
                    self.value(Some(field), None, &[], false, &[], &subject);
                } else {
                    let column = format!("\"m\".\"{name}\"");
                    self.emit(&column, "identifier", "column", &subject);
                }
            }
        }
    }

    fn qualifier(&self, field: i64) -> String {
        let position = self.ast.joins.iter().filter(|j| j.start <= field).count();
        _quoted(&relation(position as i64)) + "."
    }

    fn value(
        &mut self,
        field: Option<i64>,
        function: Option<&str>,
        extra: &[i64],
        qualified: bool,
        outer: &[SubjectPart],
        inner: &[SubjectPart],
    ) {
        let Some(field) = field else {
            self.emit("count(*)", "syntax", "aggregate", outer);
            return;
        };
        let prefix = if qualified || self.ordering {
            self.qualifier(field)
        } else {
            String::new()
        };
        let column = prefix + &_quoted(&format!("c{field}"));
        let zero = function == Some("sum") && self.ast.zero_sums.contains(&field);
        if zero {
            self.emit("coalesce(", "syntax", "guard", outer);
        }
        match function {
            None if self.computing && self.ast.float_keys.contains(&field) => {
                self.emit("(", "syntax", "guard", inner);
                self.emit(&column, "identifier", "column", inner);
                self.emit(&format!("{ONE_ZERO})"), "syntax", "guard", inner);
            }
            None => self.emit(&column, "identifier", "column", inner),
            Some("count_distinct") if !extra.is_empty() => {
                // A DuckDB row with a NULL component is itself non-null.
                self.emit("count(DISTINCT row(", "syntax", "aggregate_open", outer);
                for pass in 0..2 {
                    for (i, f) in std::iter::once(field)
                        .chain(extra.iter().copied())
                        .enumerate()
                    {
                        if i > 0 {
                            self.emit(
                                if pass == 0 { ", " } else { " AND " },
                                "syntax",
                                "separator",
                                outer,
                            );
                        }
                        let path = if matches!(inner.first(), Some(N("argument"))) {
                            with(inner, I(i as i64))
                        } else {
                            inner.to_vec()
                        };
                        self.value(Some(f), None, &[], qualified, outer, &path);
                        if pass == 1 {
                            self.emit(" IS NOT NULL", "syntax", "null_test", &path);
                        }
                    }
                    if pass == 0 {
                        self.emit(")) FILTER (WHERE ", "syntax", "aggregate_filter", outer);
                    }
                }
                self.emit(")", "syntax", "aggregate_close", outer);
            }
            Some(function)
                if self
                    .ast
                    .float_aggregates
                    .contains(&(field, function.to_owned())) =>
            {
                let texts = lookup(FLOAT_AGGREGATES, function).expect("verified Float aggregate");
                // DuckDB may yield either infinity or NaN for finite inputs.
                // An empty group stays NULL through both isfinite and CASE.
                self.emit("CASE WHEN NOT isfinite(", "syntax", "guard", outer);
                for occurrence in 0..2 {
                    if occurrence == 1 {
                        self.emit(
                            &format!(") THEN error({}) ELSE ", _text(FLOAT_OVERFLOW)),
                            "syntax",
                            "guard",
                            outer,
                        );
                    }
                    self.emit(texts[0], "syntax", "aggregate_open", outer);
                    self.emit(&column, "identifier", "column", inner);
                    self.emit(texts[1], "syntax", "aggregate_close", outer);
                }
                self.emit(" END", "syntax", "guard", outer);
            }
            Some("sum") if self.ast.decimal_sums.contains_key(&field) => {
                for part in self.ast.decimal_sums[&field].parts() {
                    match part {
                        SumPart::Open(text) => {
                            self.emit(&text, "syntax", "aggregate_open", outer);
                        }
                        SumPart::Argument => self.emit(&column, "identifier", "column", inner),
                        SumPart::Summed => self.summed(&column, outer, inner),
                        SumPart::Close => self.emit(")", "syntax", "aggregate_close", outer),
                        SumPart::Text(text) => self.emit(&text, "syntax", "guard", outer),
                    }
                }
            }
            Some(function) => {
                let texts = aggregate(function).unwrap_or_else(|| panic!("KeyError: {function:?}"));
                self.emit(texts[0], "syntax", "aggregate_open", outer);
                if function == "sum" {
                    self.summed(&column, outer, inner);
                } else {
                    self.emit(&column, "identifier", "column", inner);
                }
                self.emit(texts[1], "syntax", "aggregate_close", outer);
            }
        }
        if zero {
            let sum = self.ast.decimal_sums.get(&field);
            let float = (self.ast.float_aggregates).contains(&(field, "sum".to_owned()));
            let tag = if float { "Float" } else { "Int" };
            let close = zero_close(tag, sum.map(|sum| (sum.precision, sum.scale)));
            self.emit(&close, "syntax", "guard", outer);
        }
    }

    /// Whether DuckDB can take the rows of a JOIN for none: see [`NO_BOUND`].
    fn miscounted(&self) -> bool {
        (self.ast.joins.iter()).any(|join| !matches!(join.kind.as_str(), "INNER" | "CROSS"))
    }

    /// The column that a sum adds up.
    fn summed(&mut self, column: &str, outer: &[SubjectPart], inner: &[SubjectPart]) {
        if !self.miscounted() {
            return self.emit(column, "identifier", "column", inner);
        }
        for (position, text) in UNBOUNDED.iter().enumerate() {
            if position > 0 {
                self.emit(column, "identifier", "column", inner);
            }
            self.emit(text, "syntax", "guard", outer);
        }
    }

    fn term(&mut self, node: &Term, qualified: bool, subject: &[SubjectPart]) {
        match node {
            Term::StatementTime => self.emit(UTC_NOW, "syntax", "scalar_open", subject),
            Term::StatementDate => self.emit(
                &format!("CAST({UTC_NOW} AS DATE)"),
                "syntax",
                "scalar_open",
                subject,
            ),
            Term::DuckDBRead(read) => self.value(
                read.field,
                read.function.as_deref(),
                &read.extra_fields,
                qualified,
                subject,
                subject,
            ),
            Term::DuckDBParameter(parameter) => {
                for (text, kind, role) in parameter.fragments() {
                    self.emit(&text, kind, role, subject);
                }
            }
            Term::DuckDBLiteral(literal) => {
                let (before, text, after) = _literal(&literal.value);
                if !before.is_empty() {
                    self.emit(&before, "syntax", "anchor_open", subject);
                }
                self.emit(&text, "literal", "literal", subject);
                if !after.is_empty() {
                    self.emit(&after, "syntax", "anchor_close", subject);
                }
            }
        }
    }

    fn operation(&mut self, node: &DuckDBComputed, subject: &[SubjectPart]) {
        if node.operands.len() == 1 {
            if node.operator == "-" {
                self.emit("-", "syntax", "operator", subject);
            }
            self.term(&node.operands[0], false, &with(subject, I(0)));
            return;
        }
        self.term(&node.operands[0], false, &with(subject, I(0)));
        self.emit(
            &format!(" {} ", node.operator),
            "syntax",
            "operator",
            subject,
        );
        self.term(&node.operands[1], false, &with(subject, I(1)));
    }

    fn computed(&mut self, node: &DuckDBComputed, subject: &[SubjectPart]) {
        if let Some(result) = node.decimal_shape() {
            if node.operands.len() == 1 {
                self.operation(node, subject);
            } else {
                let [left, right] = [&node.operands[0], &node.operands[1]];
                let texts = decimal_operation(
                    &node.operator,
                    [node.decimal_inputs[0], node.decimal_inputs[1]],
                    [left, right].map(|operand| {
                        matches!(operand, Term::DuckDBLiteral(l) if matches!(l.value, PyValue::Int(_)))
                    }),
                    result,
                );
                self.emit(&texts[0], "syntax", "anchor_open", subject);
                self.term(left, false, &with(subject, I(0)));
                self.emit(&texts[1], "syntax", "operator", subject);
                self.term(right, false, &with(subject, I(1)));
                self.emit(&texts[2], "syntax", "anchor_close", subject);
            }
            return;
        }
        if let Some(CalendarForm { reads, close }) = node.calendar() {
            let once = reads.len() == node.operands.len();
            for (i, (text, position)) in reads.iter().enumerate() {
                let role = match i {
                    _ if !once => "guard",
                    0 => "scalar_open",
                    _ => "separator",
                };
                self.emit(text, "syntax", role, subject);
                let key = with(subject, I(*position as i64));
                self.term(&node.operands[*position], false, &key);
            }
            let role = if once { "scalar_close" } else { "guard" };
            self.emit(&close, "syntax", role, subject);
            return;
        }
        if let Some((open, separator, close)) = node.form() {
            if !open.is_empty() {
                self.emit(&open, "syntax", "scalar_open", subject);
            }
            for (position, term) in node.operands.iter().enumerate() {
                let key = with(subject, I(position as i64));
                if position > 0 {
                    let sep = match (node.operator.as_str(), position) {
                        ("if", 2) => " ELSE ",
                        _ => separator,
                    };
                    self.emit(sep, "syntax", "separator", subject);
                }
                if node.operator == "lpad" && position == 1 {
                    // SQL lpad shortens a longer value. Repeat only a direct read.
                    self.emit("CAST(greatest(length(", "syntax", "guard", subject);
                    self.term(&node.operands[0], false, &with(subject, I(0)));
                    self.emit("), ", "syntax", "separator", subject);
                    self.term(term, false, &key);
                    self.emit(") AS INTEGER)", "syntax", "guard", subject);
                } else if null(term) {
                    self.emit(null_argument(&node.operator), "literal", "literal", &key);
                } else {
                    self.term(term, false, &key);
                }
            }
            if !close.is_empty() {
                self.emit(&close, "syntax", "scalar_close", subject);
            }
            return;
        }
        if node.tag != "Float" || node.operands.len() == 1 {
            self.operation(node, subject);
            return;
        }
        self.emit("CASE WHEN isinf(", "syntax", "guard", subject);
        self.operation(node, subject);
        let overflow = format!(") THEN error({})", _text(FLOAT_OVERFLOW));
        self.emit(&overflow, "syntax", "guard", subject);
        if node.operator == "*" {
            self.emit(" WHEN (", "syntax", "guard", subject);
            self.operation(node, subject);
            self.emit(") = 0 AND ", "syntax", "guard", subject);
            self.term(&node.operands[0], false, &with(subject, I(0)));
            self.emit(" <> 0 AND ", "syntax", "guard", subject);
            self.term(&node.operands[1], false, &with(subject, I(1)));
            let text = format!(" <> 0 THEN error({})", _text(FLOAT_UNDERFLOW));
            self.emit(&text, "syntax", "guard", subject);
        }
        self.emit(" ELSE (", "syntax", "guard", subject);
        self.operation(node, subject);
        self.emit(") END", "syntax", "guard", subject);
    }

    fn predicate(&mut self, node: &Predicate, qualified: bool, subject: &[SubjectPart]) {
        match node {
            Predicate::DuckDBLogic(logic) => {
                for (position, operand) in logic.operands.iter().enumerate() {
                    if logic.operator == "NOT" {
                        self.emit("NOT ", "syntax", "not", subject);
                    } else if position > 0 {
                        let text = format!(" {} ", logic.operator);
                        self.emit(&text, "syntax", "logical_operator", subject);
                    }
                    let inner = with(subject, I(position as i64));
                    let grouped = matches!(operand, Predicate::DuckDBLogic(_));
                    if grouped {
                        self.emit("(", "syntax", "group_open", &inner);
                    }
                    self.predicate(operand, qualified, &inner);
                    if grouped {
                        self.emit(")", "syntax", "group_close", &inner);
                    }
                }
            }
            Predicate::Scalar(c) => self.computed(c, subject),
            Predicate::FieldTest {
                test,
                read,
                options,
            } => {
                if *test == Test::Boolean {
                    self.term(&Term::DuckDBRead(read.clone()), qualified, subject);
                    return;
                }
                if options.is_empty() {
                    let truth = if *test == Test::NotIn {
                        "TRUE"
                    } else {
                        "FALSE"
                    };
                    self.emit(truth, "literal", "literal", subject);
                    return;
                }
                self.term(
                    &Term::DuckDBRead(read.clone()),
                    qualified,
                    &with(subject, I(0)),
                );
                let operator = match test {
                    Test::Between => " BETWEEN ",
                    Test::In => " IN (",
                    Test::NotIn => " NOT IN (",
                    Test::Boolean => unreachable!(),
                };
                self.emit(operator, "syntax", "operator", subject);
                for (i, option) in options.iter().enumerate() {
                    if i > 0 {
                        self.emit(
                            if *test == Test::Between {
                                " AND "
                            } else {
                                ", "
                            },
                            "syntax",
                            "separator",
                            subject,
                        );
                    }
                    let item = with(subject, I(i as i64 + 1));
                    if let Some(term) = option {
                        self.term(term, qualified, &item);
                    } else {
                        self.emit("NULL", "literal", "literal", &item);
                    }
                }
                if *test != Test::Between {
                    self.emit(")", "syntax", "group_close", subject);
                }
            }
            Predicate::DuckDBNullTest(test) => {
                let read = Term::DuckDBRead(test.read.clone());
                self.term(&read, qualified, &with(subject, I(0)));
                let text = if test.negated {
                    " IS NOT NULL"
                } else {
                    " IS NULL"
                };
                self.emit(text, "syntax", "null_test", subject);
            }
            Predicate::DuckDBComparison(comparison) => {
                self.term(&comparison.left, qualified, &with(subject, I(0)));
                let text = format!(" {} ", comparison.operator);
                self.emit(&text, "syntax", "operator", subject);
                self.term(&comparison.right, qualified, &with(subject, I(1)));
            }
        }
    }
}

/// Whether a condition tests only fields before the field `start`, and cannot fail.
fn reads_before(test: &Predicate, start: i64) -> bool {
    let read = |read: &DuckDBRead| {
        read.function.is_none()
            && read.extra_fields.is_empty()
            && read.field.is_some_and(|field| field < start)
    };
    let term = |term: &Term| match term {
        Term::DuckDBRead(item) => read(item),
        _ => true,
    };
    match test {
        Predicate::Scalar(_) => false,
        Predicate::FieldTest {
            read: item,
            options,
            ..
        } => read(item) && options.iter().flatten().all(term),
        Predicate::DuckDBNullTest(test) => read(&test.read),
        Predicate::DuckDBComparison(test) => {
            let reads = |term: &Term| matches!(term, Term::DuckDBRead(_));
            term(&test.left) && term(&test.right) && (reads(&test.left) || reads(&test.right))
        }
        Predicate::DuckDBLogic(logic) => {
            (logic.operands.iter()).all(|operand| reads_before(operand, start))
        }
    }
}

/// py: `_project/project_duckdb_sql.py:251`
pub fn render(
    ast: &DuckDBSelect,
) -> (
    Vec<u8>,
    Vec<std::sync::Arc<crate::_project::project_duckdb_sql::Token>>,
) {
    let mut r = Renderer {
        ast,
        chunks: Vec::new(),
        tokens: Vec::new(),
        computing: false,
        ordering: false,
    };
    if let Some(stages) = &ast.stages {
        for (i, (text, kind, role)) in stages.tokens().enumerate() {
            r.emit(text, kind, role, &[N("stage"), I(i as i64)]);
        }
        return (r.chunks, r.tokens);
    }
    r.emit("SELECT ", "syntax", "select", &[N("statement")]);
    if ast.distinct {
        r.emit("DISTINCT ", "syntax", "distinct", &[N("distinct")]);
    }
    for (position, column) in ast.columns.iter().enumerate() {
        let pick = ast.float_picks.contains(&position);
        let position = position as i64;
        if position > 0 {
            r.emit(", ", "syntax", "separator", &[N("statement")]);
        }
        if let Some(value) = &column.value {
            r.computing = true;
            r.computed(value, &[N("computed"), I(position)]);
            r.computing = false;
        } else {
            let read = if column.function.is_none() {
                "projection"
            } else {
                "argument"
            };
            r.value(
                column.field,
                column.function.as_deref(),
                &column.extra_fields,
                false,
                &[N("aggregate"), I(position)],
                &[N(read), I(position)],
            );
        }
        if pick {
            r.emit(ONE_ZERO, "syntax", "guard", &[N("projection"), I(position)]);
        }
        r.emit(" AS ", "syntax", "alias", &[N("projection"), I(position)]);
        let label = _quoted(&column.label);
        r.emit(&label, "identifier", "label", &[N("export"), I(position)]);
    }
    r.emit(" FROM temp.main.", "syntax", "from", &[N("statement")]);
    r.emit(
        &_quoted(&ast.relation),
        "identifier",
        "relation",
        &[N("source")],
    );
    for (position, join) in ast.joins.iter().enumerate() {
        if join.asof {
            r.asof(position as i64, join);
        } else {
            r.join(position as i64, join);
        }
    }
    if let Some(predicate) = &ast.r#where {
        r.emit(" WHERE ", "syntax", "where", &[N("filter")]);
        r.predicate(predicate, false, &[N("predicate")]);
    }
    if !ast.group_by.is_empty() {
        r.emit(" GROUP BY ", "syntax", "group_by", &[N("aggregation")]);
        for (position, field) in ast.group_by.iter().enumerate() {
            if position > 0 {
                r.emit(", ", "syntax", "separator", &[N("aggregation")]);
            }
            r.value(
                Some(*field),
                None,
                &[],
                true,
                &[],
                &[N("group_key"), I(position as i64)],
            );
        }
    }
    if let Some(predicate) = &ast.having {
        r.emit(" HAVING ", "syntax", "having", &[N("having")]);
        r.predicate(predicate, true, &[N("having_predicate")]);
    }
    if !ast.order_by.is_empty() {
        r.emit(" ORDER BY ", "syntax", "order_by", &[N("order")]);
        for (position, key) in ast.order_by.iter().enumerate() {
            let item = [N("order_key"), I(position as i64)];
            if position > 0 {
                r.emit(", ", "syntax", "order_separator", &item);
            }
            match &key.computed {
                Some(DuckDBOrderValue::Output(n)) => {
                    r.emit(&(n + 1).to_string(), "literal", "order_key", &item);
                }
                Some(DuckDBOrderValue::Hidden(value)) => {
                    r.ordering = true;
                    r.computed(value, &[N("order_value"), I(position as i64)]);
                    r.ordering = false;
                }
                None => r.value(
                    key.field,
                    key.function.as_deref(),
                    &key.extra_fields,
                    true,
                    &item,
                    &item,
                ),
            }
            let direction = sort_order(key.descending, key.nulls_first);
            r.emit(&direction, "syntax", "order_direction", &item);
        }
    }
    if let Some(limit) = &ast.limit {
        let subject = [N("limit")];
        r.emit(" LIMIT ", "syntax", "limit", &subject);
        match limit {
            DuckDBLimit::Static(limit) => {
                r.emit(&limit.to_string(), "literal", "limit_value", &subject);
            }
            DuckDBLimit::Parameter(p) => {
                r.term(&Term::DuckDBParameter(p.clone()), false, &subject);
            }
        }
        if r.miscounted() {
            r.emit(NO_BOUND, "syntax", "limit", &subject);
        }
    }
    (r.chunks, r.tokens)
}

/// py: `_project/project_duckdb_sql.py:419`
pub fn _pair(decimal: &(i64, i64)) -> String {
    format!("({},{})", decimal.0, decimal.1)
}

/// py: `_project/project_duckdb_sql.py:423`: `as_tuple()` of a non-finite Decimal has a str
/// exponent (scale 0) and its payload digits (`Infinity`: one 0).
pub fn literal_decimal(value: &DecimalValue) -> (i64, i64) {
    match value {
        DecimalValue::Finite(decimal) => {
            let (_sign, digits, exponent) = decimal.as_tuple();
            let scale = if exponent < 0 { -exponent } else { 0 };
            ((digits.len() as i64).max(scale), scale)
        }
        DecimalValue::Infinite { .. } => (1, 0),
        DecimalValue::NaN { payload, .. } => (payload.len() as i64, 0),
    }
}

/// The digits that an Int literal writes.
pub(super) fn written_digits(value: &PyValue) -> (i64, i64) {
    match value {
        PyValue::Int(n) => pair(decimal_types::int_literal(&n.decimal_unlimited())),
        _ => INT_DIGITS,
    }
}

/// `format(Decimal, "f")`.
fn decimal_f(value: &DecimalValue) -> String {
    let sign = |negative: bool| if negative { "-" } else { "" };
    match value {
        DecimalValue::Finite(decimal) => decimal.format_f(),
        DecimalValue::Infinite { negative } => format!("{}Infinity", sign(*negative)),
        DecimalValue::NaN {
            negative,
            signaling,
            payload,
        } => {
            let s = if *signaling { "s" } else { "" };
            format!("{}{s}NaN{payload}", sign(*negative))
        }
    }
}

/// py: `_project/project_duckdb_sql.py:430`
pub fn _literal(value: &PyValue) -> (String, String, String) {
    let cast = |text: String, sql: &str| ("CAST(".to_owned(), text, format!(" AS {sql})"));
    let quoted = |text: &str| (String::new(), _text(text), String::new());
    match value {
        PyValue::Bool(flag) => {
            let text = if *flag { "TRUE" } else { "FALSE" };
            (String::new(), text.to_owned(), String::new())
        }
        PyValue::Int(int) => cast(int.decimal_unlimited(), "BIGINT"),
        PyValue::Float(float) => cast(format!("'{}'", pyvalue::float::repr(*float)), "DOUBLE"),
        PyValue::Datetime(datetime) => {
            cast(format!("'{}'", datetime.isoformat_micro()), "TIMESTAMP")
        }
        PyValue::Date(date) => cast(format!("'{}'", date.isoformat()), "DATE"),
        PyValue::Decimal(decimal) => {
            let pair = _pair(&literal_decimal(decimal));
            cast(
                format!("'{}'", decimal_f(decimal)),
                &format!("DECIMAL{pair}"),
            )
        }
        // Python encodes the SQL text as UTF-8, which fails on a lone surrogate.
        PyValue::Str(text) => quoted(text.as_str().expect("UTF-8 SQL text")),
        PyValue::None => quoted("None"),
        PyValue::Uuid(uuid) => {
            let bytes = uuid.to_be_bytes().map(|byte| format!("\\x{byte:02X}"));
            cast(format!("'{}'", bytes.concat()), "BLOB")
        }
        PyValue::Other => unreachable!("not a literal value"),
    }
}

/// py: `_project/project_duckdb_sql.py:454`
pub fn _text(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

/// py: `_project/project_duckdb_sql.py:459`
pub fn arithmetic_holds(node: &DuckDBComputed) -> bool {
    if !node
        .operands
        .iter()
        .any(|o| matches!(o, Term::DuckDBRead(_)))
    {
        return false;
    }
    if !node.decimal_inputs.is_empty() {
        return node.decimal_shape().is_some();
    }
    if node.operands.len() == 2 {
        return ["+", "-", "*"].contains(&node.operator.as_str())
            && ["Int", "Float"].contains(&node.tag.as_str())
            || matches!(node.operator.as_str(), "//" | "%") && node.tag == "Int";
    }
    let unary = node.operands.len() == 1 && ["-", "+"].contains(&node.operator.as_str());
    unary && node.tag == "Float"
}

fn int_operands(
    node: &DuckDBComputed,
    bounds: &indexmap::IndexMap<i64, (i64, i64)>,
) -> Option<Vec<(i128, i128)>> {
    // shortcut: an Int literal beyond i128 counts as out of range; ast_rules_hold admits only
    // signed-64 literals, the only ones the emitter builds.
    let full = (i128::from(SIGNED64.0), i128::from(SIGNED64.1));
    let mut ranges: Vec<(i128, i128)> = Vec::new();
    for operand in &node.operands {
        let range = match operand {
            Term::DuckDBLiteral(literal) => match &literal.value {
                PyValue::Int(int) => {
                    let value: i128 = int.decimal_unlimited().parse().ok()?;
                    (value, value)
                }
                _ => full,
            },
            Term::DuckDBRead(read) if read.field.is_some() => {
                let (low, high) = bounds[&read.field.expect("checked")];
                (i128::from(low), i128::from(high))
            }
            _ => full,
        };
        ranges.push(range);
    }
    Some(ranges)
}

pub fn int_bounds(
    node: &DuckDBComputed,
    bounds: &indexmap::IndexMap<i64, (i64, i64)>,
) -> Option<(i64, i64)> {
    checked_bounds(&node.operator, &int_operands(node, bounds)?)
}

pub(super) fn checked_bounds(operator: &str, ranges: &[(i128, i128)]) -> Option<(i64, i64)> {
    let full = (i128::from(SIGNED64.0), i128::from(SIGNED64.1));
    if let [(low, high)] = *ranges {
        if operator == "positive" {
            return Some((low as i64, high as i64));
        }
        if operator == "negate" {
            return (-low <= full.1).then_some((-high as i64, -low as i64));
        }
    }
    if let [(low, high)] = *ranges
        && operator == "abs"
    {
        let lower = if low <= 0 && high >= 0 {
            0
        } else {
            low.abs().min(high.abs())
        };
        let upper = low.abs().max(high.abs());
        return (upper <= full.1).then_some((lower as i64, upper as i64));
    }
    let [(a, b), (c, d)] = *ranges else {
        panic!("ValueError: too many or not enough values to unpack")
    };
    let (low, high) = match operator {
        "+" => (a.checked_add(c)?, b.checked_add(d)?),
        "-" => (a.checked_sub(d)?, b.checked_sub(c)?),
        // A zero divisor fails, so the bounds leave it out.
        "//" => {
            // Truncation is monotone on each side of zero, so the extrema are at the
            // corners of the divisor's two sides, including i64::MIN / -1 in i128.
            let divisors = [c, d, -1, 1]
                .into_iter()
                .filter(|v| *v != 0 && c <= *v && *v <= d);
            let values: Vec<i128> = divisors.flat_map(|v| [a / v, b / v]).collect();
            (*values.iter().min()?, *values.iter().max()?)
        }
        "%" => {
            let bound = (c.abs().max(d.abs()) - 1).max(0);
            (a.min(0).max(-bound), b.max(0).min(bound))
        }
        _ => {
            let products = [
                a.checked_mul(c)?,
                a.checked_mul(d)?,
                b.checked_mul(c)?,
                b.checked_mul(d)?,
            ];
            (*products.iter().min()?, *products.iter().max()?)
        }
    };
    (full.0 <= low && high <= full.1).then_some((low as i64, high as i64))
}

/// py: `_project/project_duckdb_sql.py:500`
pub fn written(node: &std::sync::Arc<crate::_project::project_duckdb_sql::DuckDBComputed>) -> i64 {
    if node.is_scalar() || node.tag != "Float" || node.operands.len() == 1 {
        return 1;
    }
    if node.operator == "*" { 4 } else { 2 }
}

/// py: `_project/project_duckdb_sql.py:508`
pub fn literal_holds(value: &PyValue) -> bool {
    match value {
        PyValue::Int(int) => int.decimal_unlimited().parse::<i64>().is_ok(),
        PyValue::Float(float) => float.is_finite(),
        PyValue::Datetime(datetime) => {
            let key = |d: &Datetime| (d.date, d.hour, d.minute, d.second, d.microsecond);
            datetime.utcoffset.is_none()
                && key(&CIVIL.0) <= key(datetime)
                && key(datetime) <= key(&CIVIL.1)
        }
        PyValue::Date(date) => CIVIL.0.date <= *date,
        PyValue::Decimal(decimal) => {
            decimal.is_finite() && literal_decimal(decimal).0 <= MAX_PRECISION
        }
        PyValue::Str(text) => !text.has_surrogates() && !text.code_points().any(|c| c == 0),
        PyValue::Bool(_) | PyValue::Uuid(_) => true,
        _ => false,
    }
}

/// py: `_project/project_duckdb_sql.py:529`
pub fn _joins_hold(joins: &[Arc<DuckDBJoin>], fields: i64) -> bool {
    if joins.is_empty() {
        return true;
    }
    let mut starts = vec![0];
    let mut asof = false;
    for join in joins {
        if join.asof {
            if asof || !matches!(join.kind.as_str(), "INNER" | "LEFT") {
                return false;
            }
            asof = true;
        }
        let previous = *starts.last().expect("non-empty");
        if !JOINS.contains(&join.kind.as_str())
            || !(previous < join.start && join.start < fields)
            || (join.kind == "CROSS") != join.on.is_empty()
        {
            return false;
        }
        starts.push(join.start);
    }
    let ends = starts[2..].iter().copied().chain([fields]);
    for (join, end) in joins.iter().zip(ends) {
        for &(a, b, same_value) in &join.on {
            let inside = |field: i64| join.start <= field && field < end;
            if join.asof && same_value
                || inside(a) == inside(b)
                || !(0..end).contains(&a)
                || !(0..end).contains(&b)
            {
                return false;
            }
        }
    }
    true
}

/// py: `_project/project_duckdb_sql.py:561`
pub fn ast_rules_hold(ast: &DuckDBSelect, fields: i64, labels: &[String]) -> bool {
    if ast.relation != RELATION || !_joins_hold(&ast.joins, fields) || ast.columns.is_empty() {
        return false;
    }
    if !ast.columns.iter().map(|c| &c.label).eq(labels.iter()) {
        return false;
    }
    if let Some(stages) = &ast.stages {
        return stages.holds(ast, fields);
    }
    let picks = |k: &usize| *k < ast.columns.len();
    let keys = |k: &i64| ast.group_by.contains(k);
    if !ast.float_picks.iter().all(picks) || !ast.float_keys.iter().all(keys) {
        return false;
    }
    if !ast.float_aggregates.is_empty() {
        let selected: std::collections::BTreeSet<_> = ast
            .columns
            .iter()
            .filter_map(|c| Some((c.field?, c.function.as_deref()?)))
            .collect();
        if ast.float_aggregates.iter().any(|(k, f)| {
            lookup(FLOAT_AGGREGATES, f.as_str()).is_none()
                || !selected.contains(&(*k, f.as_str()))
                || ast.decimal_sums.contains_key(k)
        }) {
            return false;
        }
    }
    if !ast.decimal_sums.is_empty() || !ast.zero_sums.is_empty() {
        let sums: std::collections::BTreeSet<_> = ast
            .columns
            .iter()
            .filter(|column| column.function.as_deref() == Some("sum"))
            .filter_map(|column| column.field)
            .collect();
        if (ast.decimal_sums.iter()).any(|(field, sum)| !sums.contains(field) || !sum.holds())
            || !ast.zero_sums.is_subset(&sums)
        {
            return false;
        }
    }
    let computed = |v: &DuckDBComputed| arithmetic_holds(v) || (v.has_input() && v.is_scalar());
    if ast.columns.iter().any(|c| {
        c.value.as_ref().is_some_and(|v| {
            !computed(v)
                || ast.distinct && v.tag == "UUID"
                || c.field.is_some()
                || c.function.is_some()
        })
    }) {
        return false;
    }
    match &ast.limit {
        Some(DuckDBLimit::Static(limit)) if *limit < 0 => return false,
        Some(DuckDBLimit::Parameter(p)) if p.tag != "Int" || p.nullable => return false,
        _ => {}
    }
    if ast
        .columns
        .iter()
        .any(|c| !valid_args(c.field, c.function.as_deref(), &c.extra_fields, fields))
        || ast.order_by.iter().any(|key| {
            if let Some(read) = &key.computed {
                return key.field.is_some()
                    || key.function.is_some()
                    || !match read {
                        DuckDBOrderValue::Output(n) => (ast.columns.get(*n))
                            .and_then(|c| c.value.as_ref())
                            .is_some_and(|v| v.tag != "UUID"),
                        DuckDBOrderValue::Hidden(v) => {
                            !ast.distinct && computed(v) && v.tag != "UUID"
                        }
                    };
            }
            !valid_args(
                key.field,
                key.function.as_deref(),
                &key.extra_fields,
                fields,
            ) || ast.distinct
                && !ast.columns.iter().any(|c| {
                    c.value.is_none()
                        && (c.field, &c.function, &c.extra_fields)
                            == (key.field, &key.function, &key.extra_fields)
                })
        })
    {
        return false;
    }
    let mut rules = Rules {
        fields,
        reads: ast.group_by.iter().map(|&k| Some(k)).collect(),
        values: ast
            .columns
            .iter()
            .filter(|c| c.value.is_none())
            .map(|c| (c.field, c.function.clone()))
            .collect(),
        placeholders: Vec::new(),
    };
    let grouped = !ast.group_by.is_empty() || ast.columns.iter().any(|c| c.function.is_some());
    if !(ast.columns.iter())
        .filter_map(|c| c.value.as_ref())
        .all(|value| rules.computed(value))
    {
        return false;
    }
    if let Some(r#where) = &ast.r#where
        && !rules.holds(r#where, false)
    {
        return false;
    }
    if let Some(having) = &ast.having
        && (!grouped || !rules.holds(having, true))
    {
        return false;
    }
    if !ast.hidden().all(|value| rules.computed(value)) {
        return false;
    }
    if let Some(DuckDBLimit::Parameter(p)) = &ast.limit
        && rules
            .term(&Term::DuckDBParameter(p.clone()), false)
            .is_none()
    {
        return false;
    }
    // Placeholders are numbered from 1 in the order of their first use, and each keeps one type.
    let mut numbered: indexmap::IndexMap<i64, &PlaceholderType> = indexmap::IndexMap::new();
    for (number, tag) in &rules.placeholders {
        if !numbered.contains_key(number) && *number != numbered.len() as i64 + 1 {
            return false;
        }
        if *numbered.entry(*number).or_insert(tag) != tag {
            return false;
        }
    }
    let mut values = rules.values;
    values.extend(
        (ast.order_by.iter())
            .filter(|k| k.computed.is_none())
            .map(|k| (k.field, k.function.clone())),
    );
    let mut reads = rules.reads;
    for (field, function) in values {
        match function {
            None => {
                // A grouped statement reads a field only through its group key.
                if grouped && !field.is_some_and(|f| ast.group_by.contains(&f)) {
                    return false;
                }
                reads.push(field);
            }
            Some(function) => {
                if !grouped
                    || aggregate(&function).is_none()
                        && !field
                            .is_some_and(|k| ast.float_aggregates.contains(&(k, function.clone())))
                {
                    return false;
                }
                if field.is_some() || function != "count" {
                    reads.push(field);
                }
            }
        }
    }
    reads
        .iter()
        .all(|k| k.is_some_and(|k| 0 <= k && k < fields))
}

/// A placeholder's cast: its tag and Decimal (precision, scale).
type PlaceholderType = (String, Option<(i64, i64)>);
type Placeholder = (i64, PlaceholderType);

fn valid_args(field: Option<i64>, function: Option<&str>, extra: &[i64], fields: i64) -> bool {
    if extra.is_empty() {
        return true;
    }
    let mut seen = std::collections::BTreeSet::new();
    function == Some("count_distinct")
        && field.is_some_and(|f| seen.insert(f))
        && extra
            .iter()
            .all(|&f| (0..fields).contains(&f) && seen.insert(f))
}

struct Rules {
    fields: i64,
    reads: Vec<Option<i64>>,
    values: Vec<(Option<i64>, Option<String>)>,
    placeholders: Vec<Placeholder>,
}

impl Rules {
    /// Whether each operand of a computed value fits its operation.
    fn computed(&mut self, node: &DuckDBComputed) -> bool {
        node.operands.iter().all(|operand| match operand {
            Term::StatementTime => !node.is_arithmetic(),
            Term::StatementDate => false,
            Term::DuckDBRead(read) => {
                self.values.push((read.field, None));
                read.function.is_none() && read.extra_fields.is_empty()
            }
            Term::DuckDBLiteral(literal) => {
                let number = |value: &PyValue| match value {
                    PyValue::Decimal(_) => node.tag == "Decimal",
                    value if node.tag == "Decimal" => _value("Int", value),
                    value => _value(&node.tag, value),
                };
                (!node.is_arithmetic() || number(&literal.value))
                    && (literal_holds(&literal.value) || !node.is_arithmetic() && null(operand))
            }
            Term::DuckDBParameter(parameter) => {
                (!node.is_arithmetic()
                    || parameter.tag == node.tag
                    || node.tag == "Decimal" && parameter.tag == "Int")
                    && self.term(operand, false).is_some()
            }
        })
    }

    /// One comparison side: "read", "constant", or None for no term.
    fn term(&mut self, node: &Term, having: bool) -> Option<&'static str> {
        match node {
            Term::DuckDBRead(read) => {
                if !valid_args(
                    read.field,
                    read.function.as_deref(),
                    &read.extra_fields,
                    self.fields,
                ) {
                    return None;
                }
                if having {
                    self.values.push((read.field, read.function.clone()));
                } else if read.function.is_some() {
                    return None;
                } else {
                    self.reads.push(read.field);
                }
                Some("read")
            }
            Term::DuckDBParameter(parameter) => {
                let typed = lookup(CASTS, parameter.tag.as_str()).is_some()
                    && if parameter.tag != "Decimal" {
                        parameter.decimal.is_none()
                    } else {
                        parameter.decimal.is_some_and(|(p, s)| {
                            0 <= s && s <= p && (1..=MAX_PRECISION).contains(&p)
                        })
                    };
                if !typed {
                    return None;
                }
                let tag = (parameter.tag.clone(), parameter.decimal);
                self.placeholders.push((parameter.placeholder, tag));
                Some("constant")
            }
            Term::DuckDBLiteral(literal) => literal_holds(&literal.value).then_some("constant"),
            Term::StatementTime | Term::StatementDate => (!having).then_some("constant"),
        }
    }

    fn holds(&mut self, node: &Predicate, having: bool) -> bool {
        match node {
            Predicate::DuckDBLogic(logic) => {
                let arity = if logic.operator == "NOT" { 1 } else { 2 };
                LOGIC.contains(&logic.operator.as_str())
                    && logic.operands.len() == arity
                    && logic.operands.iter().all(|o| self.holds(o, having))
            }
            Predicate::Scalar(c) => {
                !having
                    && c.tag == "Bool"
                    && c.is_scalar()
                    && c.has_input()
                    && c.operands
                        .iter()
                        .all(|term| null(term) || self.term(term, false).is_some())
            }
            Predicate::FieldTest {
                test,
                read,
                options,
            } => {
                let arity = match test {
                    Test::Boolean => options.is_empty(),
                    Test::Between => options.len() == 2,
                    Test::In | Test::NotIn => true,
                };
                arity
                    && (options.is_empty() || options.iter().any(Option::is_some))
                    && self.term(&Term::DuckDBRead(read.clone()), having) == Some("read")
                    && options
                        .iter()
                        .flatten()
                        .all(|term| !uuid_parameter(term) && self.term(term, having).is_some())
            }
            Predicate::DuckDBNullTest(test) => {
                self.term(&Term::DuckDBRead(test.read.clone()), having) == Some("read")
            }
            Predicate::DuckDBComparison(comparison) => {
                if !OPERATORS.iter().any(|(_, sql)| *sql == comparison.operator)
                    || (having || !matches!(comparison.operator.as_str(), "=" | "<>"))
                        && (uuid_parameter(&comparison.left) || uuid_parameter(&comparison.right))
                {
                    return false;
                }
                let left = self.term(&comparison.left, having);
                let right = self.term(&comparison.right, having);
                matches!(
                    (left, right),
                    (Some("constant"), Some("read")) | (Some("read"), Some("constant" | "read"))
                )
            }
        }
    }
}
