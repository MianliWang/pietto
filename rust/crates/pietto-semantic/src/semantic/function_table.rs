//! The functions of the language as an editor shows them: each call form and one sentence. The
//! table of `docs/language.md#function-table` says the same, which a test here checks.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

/// One function: its name, its call forms with their types, and what it gives.
#[derive(Clone, Copy, Debug)]
pub struct FunctionDoc {
    pub name: &'static str,
    pub forms: &'static [&'static str],
    pub gives: &'static str,
}

const fn doc(
    name: &'static str,
    forms: &'static [&'static str],
    gives: &'static str,
) -> FunctionDoc {
    FunctionDoc { name, forms, gives }
}

/// Every built-in scalar function, conversion, aggregate, group test, window function and source
/// connector, by name.
pub const FUNCTIONS: &[FunctionDoc] = &[
    doc(
        "Decimal",
        &[
            "Decimal(x: Int) -> Decimal(19, 0)",
            "Decimal(x: Decimal) -> Decimal",
            "Decimal(digits: Text) -> Decimal",
            "Decimal(x: Int, p: Int, s: Int) -> Decimal(p, s)",
            "Decimal(x: Decimal, p: Int, s: Int) -> Decimal(p, s)",
        ],
        "The exact number, never rounded; digits is a Text literal that writes one.",
    ),
    doc(
        "Float",
        &["Float(x: Int) -> Float", "Float(x: Decimal) -> Float"],
        "The nearest Float, which is exact for an Int up to 2 to the power of 53.",
    ),
    doc(
        "Text",
        &["Text(x: Int) -> Text"],
        "The decimal digits of the Int, after a minus sign where it is negative.",
    ),
    doc(
        "abs",
        &[
            "abs(x: Int) -> Int",
            "abs(x: Float) -> Float",
            "abs(x: Decimal) -> Decimal",
            "abs(x: Duration) -> Duration",
        ],
        "The value of x without its sign.",
    ),
    doc(
        "add_months",
        &[
            "add_months(x: Date, months: Int) -> Date",
            "add_months(x: Timestamp, months: Int) -> Timestamp",
        ],
        "The same day of the month, months later, or that month's last day where it has no such day.",
    ),
    doc(
        "all",
        &["all(condition for row in relation) -> Bool"],
        "True when the condition holds for every row of the relation.",
    ),
    doc(
        "any",
        &["any(condition for row in relation) -> Bool"],
        "True when the condition holds for at least one row of the relation.",
    ),
    doc(
        "avg",
        &[
            "avg(x: Int | Float) -> Float | None",
            "avg(x: Decimal) -> Decimal | None",
            "avg(x: Duration) -> Duration | None",
        ],
        "The mean of the values of x that are not None.",
    ),
    doc(
        "bigquery.table",
        &["bigquery.table(name: Text)"],
        "The BigQuery table with that name for offline SQL compilation.",
    ),
    doc(
        "coalesce",
        &["coalesce(x: T, y: T, ...) -> T"],
        "The first argument that is not None.",
    ),
    doc(
        "concat",
        &["concat(x: Text, y: Text, ...) -> Text"],
        "The texts joined in order, or None where one of them is None.",
    ),
    doc(
        "contains",
        &["contains(text: Text, part: Text) -> Bool"],
        "True when part occurs in text.",
    ),
    doc(
        "count",
        &["count() -> Int", "count(x: T) -> Int"],
        "The number of rows, or of those whose x is not None.",
    ),
    doc(
        "count_distinct",
        &["count_distinct(x: T, ...) -> Int"],
        "The number of different values of x that are not None.",
    ),
    doc(
        "cume_dist",
        &["cume_dist() -> Float"],
        "The share of the window's rows that come before the current row or tie with it.",
    ),
    doc(
        "date_bin",
        &[
            "date_bin(width: Duration, ts: Timestamp) -> Timestamp",
            "date_bin(width: Duration, ts: Timestamp, origin: Timestamp) -> Timestamp",
        ],
        "The start of the bucket of that width that holds ts, counted from origin or else from Monday 2000-01-03.",
    ),
    doc(
        "date_of",
        &["date_of(x: Timestamp) -> Date"],
        "The day of x.",
    ),
    doc(
        "date_trunc",
        &[
            "date_trunc(unit: Text, x: Date) -> Date",
            "date_trunc(unit: Text, x: Timestamp) -> Timestamp",
        ],
        "The start of the unit that holds x, such as \"month\"; a \"week\" starts on Monday.",
    ),
    doc(
        "day",
        &["day(x: Date | Timestamp) -> Int"],
        "The day of the month, 1 to 31.",
    ),
    doc(
        "day_of_year",
        &["day_of_year(x: Date | Timestamp) -> Int"],
        "The day of the year, 1 to 366.",
    ),
    doc(
        "days",
        &["days(n: Int) -> Duration"],
        "The Duration of n days, which may be negative. A number that the query writes may have decimal places, as in days(1.5).",
    ),
    doc(
        "dense_rank",
        &["dense_rank() -> Int"],
        "The rank of the current row, with no gap after rows that tie.",
    ),
    doc(
        "duckdb.arrow",
        &["duckdb.arrow(name: Text)"],
        "The Arrow table that a DuckDB run registers under name.",
    ),
    doc(
        "ends_with",
        &["ends_with(text: Text, part: Text) -> Bool"],
        "True when text ends with part.",
    ),
    doc(
        "first",
        &["first(x: T, order by key, ...) -> T"],
        "The value of x in the group's first row in that order.",
    ),
    doc(
        "first_value",
        &["first_value(x: T) -> T | None"],
        "The value of x in the first row of the frame.",
    ),
    doc(
        "generate_series",
        &["generate_series(start: Int, stop: Int, step: Int) as name"],
        "One row for each Int from start to stop in steps of step, in the one column called name.",
    ),
    doc(
        "grouping",
        &["grouping(key) -> Bool"],
        "True where the row is a total over the GROUP BY key, whose value is then None, else False; never None.",
    ),
    doc(
        "grouping_id",
        &["grouping_id(key, ...) -> Int"],
        "The flags grouping(key) of its keys as one number, the first key in the highest bit; never None.",
    ),
    doc("hour", &["hour(x: Timestamp) -> Int"], "The hour, 0 to 23."),
    doc(
        "hours",
        &["hours(n: Int) -> Duration"],
        "The Duration of n hours, which may be negative. A number that the query writes may have decimal places, as in hours(1.5).",
    ),
    doc(
        "instant",
        &[
            "instant(ts: Timestamp, zone: Text) -> Instant",
            "instant(ts: Timestamp, zone: Text, policy: Text) -> Instant",
        ],
        "The time at which clocks in the time zone show ts; policy is `earlier`, `later` or `raise`, for a ts that they show twice or skip.",
    ),
    doc(
        "iso_week",
        &["iso_week(x: Date | Timestamp) -> Int"],
        "The ISO week, 1 to 53, whose year is iso_year(x).",
    ),
    doc(
        "iso_year",
        &["iso_year(x: Date | Timestamp) -> Int"],
        "The year of the ISO week that holds x.",
    ),
    doc(
        "lag",
        &["lag(x: T, offset: Int = 1, default: T = None) -> T | None"],
        "The value of x offset rows before the current row, or default where there is no such row.",
    ),
    doc(
        "last",
        &["last(x: T, order by key, ...) -> T"],
        "The value of x in the group's last row in that order.",
    ),
    doc(
        "last_value",
        &["last_value(x: T) -> T | None"],
        "The value of x in the last row of the frame.",
    ),
    doc(
        "lead",
        &["lead(x: T, offset: Int = 1, default: T = None) -> T | None"],
        "The value of x offset rows after the current row, or default where there is no such row.",
    ),
    doc(
        "len",
        &["len(text: Text) -> Int"],
        "The number of characters, or of the rows of a collected list.",
    ),
    doc(
        "local",
        &["local(x: Instant, zone: Text) -> Timestamp"],
        "The date and time that clocks in the time zone show at x; zone is a Text literal.",
    ),
    doc(
        "lower",
        &["lower(text: Text) -> Text"],
        "The text in lower case.",
    ),
    doc(
        "lpad",
        &["lpad(text: Text, width: Int, fill: Text) -> Text"],
        "The text with fill before it until it has width characters; a longer text stays whole.",
    ),
    doc(
        "matches",
        &["matches(text: Text, pattern: Text) -> Bool"],
        "True when the regular expression pattern matches a part of text.",
    ),
    doc(
        "max",
        &["max(x: T) -> T | None", "max(x: T, y: T) -> T"],
        "The largest value of x that is not None, or the larger of two values in one row.",
    ),
    doc(
        "median",
        &[
            "median(x: Int | Float) -> Float | None",
            "median(x: Decimal(p, s)) -> Decimal(p + 1, s + 1) | None",
        ],
        "The middle of the values of x that are not None, halfway between the two middle ones where they are even in number.",
    ),
    doc(
        "microsecond",
        &["microsecond(x: Timestamp) -> Int"],
        "The fraction of the second in microseconds, 0 to 999999.",
    ),
    doc(
        "microseconds",
        &["microseconds(n: Int) -> Duration"],
        "The Duration of n microseconds, which may be negative.",
    ),
    doc(
        "milliseconds",
        &["milliseconds(n: Int) -> Duration"],
        "The Duration of n milliseconds, which may be negative. A number that the query writes may have decimal places, as in milliseconds(0.5).",
    ),
    doc(
        "min",
        &["min(x: T) -> T | None", "min(x: T, y: T) -> T"],
        "The smallest value of x that is not None, or the smaller of two values in one row.",
    ),
    doc(
        "minute",
        &["minute(x: Timestamp) -> Int"],
        "The minute, 0 to 59.",
    ),
    doc(
        "minutes",
        &["minutes(n: Int) -> Duration"],
        "The Duration of n minutes, which may be negative. A number that the query writes may have decimal places, as in minutes(1.5).",
    ),
    doc(
        "month",
        &["month(x: Date | Timestamp) -> Int"],
        "The month, 1 to 12.",
    ),
    doc(
        "months_between",
        &[
            "months_between(start: Date, end: Date) -> Int",
            "months_between(start: Timestamp, end: Timestamp) -> Int",
        ],
        "The whole months from start to end, rounded down.",
    ),
    doc(
        "mysql.table",
        &["mysql.table(name: Text)"],
        "The MySQL table with that name.",
    ),
    doc(
        "now",
        &["now() -> Timestamp"],
        "The time in UTC at which the statement starts.",
    ),
    doc(
        "nth_value",
        &["nth_value(x: T, n: Int) -> T | None"],
        "The value of x in row n of the frame, counted from 1.",
    ),
    doc(
        "ntile",
        &["ntile(buckets: Int) -> Int"],
        "The number, from 1, of the bucket that holds the current row when the rows are split evenly.",
    ),
    doc(
        "nullif",
        &["nullif(x: T, y: T) -> T | None"],
        "None where x equals y, and x otherwise.",
    ),
    doc(
        "percent_rank",
        &["percent_rank() -> Float"],
        "The rank of the current row from 0.0, the first, to 1.0.",
    ),
    doc(
        "postgres.table",
        &["postgres.table(name: Text)"],
        "The PostgreSQL table with that name.",
    ),
    doc(
        "pstdev",
        &["pstdev(x: Int | Float) -> Float | None"],
        "The population standard deviation of the values of x that are not None.",
    ),
    doc(
        "pvariance",
        &["pvariance(x: Int | Float) -> Float | None"],
        "The population variance of the values of x that are not None.",
    ),
    doc(
        "quantile",
        &[
            "quantile(x: Int | Float, q: Float) -> Float | None",
            "quantile(x: Decimal(p, s), q: Float) -> Decimal(p + k, s + k) | None",
        ],
        "The value below which the share q of the values of x lies, interpolated between two values; k is the number of decimal places of q.",
    ),
    doc(
        "quarter",
        &["quarter(x: Date | Timestamp) -> Int"],
        "The quarter of the year, 1 to 4.",
    ),
    doc(
        "rank",
        &["rank() -> Int"],
        "The rank of the current row, with a gap after rows that tie.",
    ),
    doc(
        "redshift.table",
        &["redshift.table(name: Text)"],
        "The Redshift table with that name for offline SQL compilation.",
    ),
    doc(
        "replace",
        &["replace(text: Text, old: Text, new: Text) -> Text"],
        "The text with new in place of each old.",
    ),
    doc(
        "round",
        &[
            "round(x: Float) -> Float",
            "round(x: Decimal, digits: Int = 0, mode: Text = \"half_away_from_zero\") -> Decimal",
        ],
        "The nearest value with digits decimal places; a tie rounds away from zero.",
    ),
    doc(
        "row_number",
        &["row_number() -> Int"],
        "The number of the current row in the window's order, from 1.",
    ),
    doc(
        "same_value",
        &["same_value(x: T, y: T) -> Bool"],
        "True when x equals y or both are None.",
    ),
    doc(
        "second",
        &["second(x: Timestamp) -> Int"],
        "The whole second, 0 to 59.",
    ),
    doc(
        "seconds",
        &["seconds(n: Int) -> Duration"],
        "The Duration of n seconds, which may be negative. A number that the query writes may have decimal places, as in seconds(1.5).",
    ),
    doc(
        "sign",
        &["sign(x: Int | Decimal) -> Int"],
        "-1, 0 or 1, as x is below, at or above zero.",
    ),
    doc(
        "snowflake.table",
        &["snowflake.table(name: Text)"],
        "The Snowflake table with that name for offline SQL compilation.",
    ),
    doc(
        "sqlite.table",
        &["sqlite.table(name: Text)"],
        "The SQLite table with that name.",
    ),
    doc(
        "starts_with",
        &["starts_with(text: Text, part: Text) -> Bool"],
        "True when text starts with part.",
    ),
    doc(
        "stddev",
        &["stddev(x: Int | Float) -> Float | None"],
        "The sample standard deviation of the values of x that are not None.",
    ),
    doc(
        "string_agg",
        &["string_agg(text: Text, separator: Text, order by key, ...) -> Text | None"],
        "The texts of the group that are not None, joined in that order.",
    ),
    doc(
        "substr",
        &["substr(text: Text, start: Int, count: Int) -> Text"],
        "At most count characters of text from the one at start, counted from 1.",
    ),
    doc(
        "sum",
        &[
            "sum(x: Int) -> Int",
            "sum(x: Float) -> Float",
            "sum(x: Decimal) -> Decimal",
            "sum(x: Duration) -> Duration",
        ],
        "The total of the values of x that are not None, 0 where there is none.",
    ),
    doc(
        "total",
        &["total(m: T) -> T"],
        "The measure m over all rows of the query, whatever its group by.",
    ),
    doc(
        "total_seconds",
        &["total_seconds(x: Duration) -> Decimal(18, 6)"],
        "The seconds of x, exact to the microsecond.",
    ),
    doc(
        "trim",
        &["trim(text: Text) -> Text"],
        "The text without the spaces at its ends.",
    ),
    doc(
        "trino.table",
        &["trino.table(name: Text)"],
        "The Trino table with that name for offline SQL compilation.",
    ),
    doc(
        "unnest",
        &["unnest(row.field)"],
        "One row for each row that a collected field holds, for the JOIN that names it.",
    ),
    doc(
        "upper",
        &["upper(text: Text) -> Text"],
        "The text in upper case.",
    ),
    doc(
        "variance",
        &["variance(x: Int | Float) -> Float | None"],
        "The sample variance of the values of x that are not None.",
    ),
    doc(
        "weekday",
        &["weekday(x: Date | Timestamp) -> Int"],
        "The day of the week, Monday 0 to Sunday 6.",
    ),
    doc(
        "weeks",
        &["weeks(n: Int) -> Duration"],
        "The Duration of n weeks, which may be negative. A number that the query writes may have decimal places, as in weeks(1.5).",
    ),
    doc("year", &["year(x: Date | Timestamp) -> Int"], "The year."),
];

/// The function called `name`.
#[must_use]
pub fn function(name: &str) -> Option<&'static FunctionDoc> {
    let found = FUNCTIONS.binary_search_by_key(&name, |function| function.name);
    found.ok().and_then(|index| FUNCTIONS.get(index))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::semantic::aggregates::{GROUP_TEST_AGGREGATE_NAMES, SEMANTIC_AGGREGATE_NAMES};
    use crate::semantic::catalog::{BUILTIN_FUNCTIONS, SPECIAL_BUILTIN_FUNCTION_NAMES};
    use crate::semantic::models::MEASURE_FUNCTION_NAMES;
    use crate::semantic::source_connectors::EXPLICIT_MODULE_CONNECTORS;
    use crate::semantic::window_semantics::WINDOW_FUNCTION_NAMES;

    /// The table is sorted, for the search, and holds each function that a catalog names.
    #[test]
    fn the_table_holds_every_function() {
        assert!(FUNCTIONS.is_sorted_by_key(|function| function.name));
        let names = BUILTIN_FUNCTIONS.keys().map(String::as_str);
        let names = (names.chain(SPECIAL_BUILTIN_FUNCTION_NAMES.iter().copied()))
            .chain(SEMANTIC_AGGREGATE_NAMES.iter().copied())
            .chain(GROUP_TEST_AGGREGATE_NAMES.iter().copied())
            .chain(WINDOW_FUNCTION_NAMES.iter().copied())
            .chain(MEASURE_FUNCTION_NAMES.iter().copied())
            .chain(EXPLICIT_MODULE_CONNECTORS.iter().copied())
            .chain(["Decimal", "Float", "Text", "generate_series", "unnest"]);
        let missing: Vec<_> = names.filter(|name| function(name).is_none()).collect();
        assert!(missing.is_empty(), "{missing:?}");
    }

    /// `docs/language.md#function-table` has the same forms and sentences.
    #[test]
    fn the_page_shows_the_table() {
        let docs = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../docs");
        if !docs.exists() {
            eprintln!("a copy of rust/ alone: the page is not checked");
            return;
        }
        let page = std::fs::read_to_string(docs.join("language.md")).unwrap_or_default();
        let section = page
            .split("### Function table\n")
            .nth(1)
            .unwrap_or_default();
        let shown: Vec<&str> = (section.lines())
            .take_while(|line| !line.starts_with("## "))
            .filter(|line| line.starts_with("| `"))
            .collect();
        let row = |function: &FunctionDoc| {
            let forms = (function.forms.iter()).map(|form| format!("`{form}`"));
            let forms = forms.collect::<Vec<_>>().join("<br>").replace('|', "\\|");
            format!("| {forms} | {} |", function.gives.replace('|', "\\|"))
        };
        assert_eq!(shown, FUNCTIONS.iter().map(row).collect::<Vec<_>>());
    }
}
