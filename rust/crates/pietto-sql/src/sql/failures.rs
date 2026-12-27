//! The failures that Pietto's own SQL raises: the text or MySQL number of each. The renderers
//! write them, the emission verifier expects them and the routes read them back from the
//! server's error.
//!
//! PostgreSQL casts the text to a type that cannot read it. It computes a cast of a literal while
//! it plans, so the text comes from a subquery, `(SELECT 'text')`, or is joined to a part of the
//! operands. DuckDB has `error()`. MySQL has
//! no error of its own text outside a routine: [`mysql_raise`] and [`MYSQL_DATE_RAISE`].

#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

/// What PostgreSQL says of a value or a total of a `numeric` column without declared digits that the
/// `Decimal` of its field does not hold, before the column's name: `decimal_overflow`.
pub const DECIMAL_MISFIT: &str = "Pietto Decimal misfit: ";

/// `date_out_of_range`.
pub const DATE_OUT_OF_RANGE: &str = "Pietto Date out of range: the result is outside 1000-01-01 to 9999-12-31; filter the rows first";

/// `timestamp_out_of_range`.
pub const TIMESTAMP_OUT_OF_RANGE: &str = "Pietto Timestamp out of range: the result is outside 1000-01-01 to 9999-12-31 23:59:59.499999; filter the rows first";

/// `duration_overflow`.
pub const DURATION_OVERFLOW: &str = "Pietto Duration overflow: the result is outside -999999999999.999999 to 999999999999.999999 seconds; filter the rows first";

/// `duration_division_by_zero`.
pub const DURATION_DIVISION_BY_ZERO: &str =
    "Pietto Duration division by zero: a divisor was 0; divide by nullif(n, 0) to get None";

/// `instant_out_of_range`.
pub const INSTANT_OUT_OF_RANGE: &str = "Pietto Instant out of range: the result is outside 1000-01-01 to 9999-12-31 23:59:59.499999 in UTC; filter the rows first";

/// `local_time_missing` and `local_time_duplicate`, of an `instant(.., "raise")`.
pub const LOCAL_TIME_MISSING: &str =
    "Pietto local time missing: the zone skips this time; pass \"earlier\" or \"later\"";
pub const LOCAL_TIME_DUPLICATE: &str =
    "Pietto local time duplicate: the zone shows this time twice; pass \"earlier\" or \"later\"";

/// `lpad_result_limit_exceeded`, of a text that a PostgreSQL database cannot hold.
pub const LPAD_RESULT_LIMIT: &str = "Pietto lpad result limit exceeded: the width is above 268435454 characters; use a smaller width";

/// `decimal_division_by_zero`, of DuckDB.
pub const DUCKDB_DECIMAL_DIVISION_BY_ZERO: &str =
    "Pietto Decimal division by zero: a divisor was 0; divide by nullif(y, 0) to get None";

/// A Float product or quotient that rounds to zero, and an Int sum outside signed 64 bits.
pub const MYSQL_FLOAT_UNDERFLOW: u8 = 1;
pub const MYSQL_DECIMAL_DIVISION_BY_ZERO: u8 = 2;
/// A Decimal result with more integer digits than its type.
pub const MYSQL_DECIMAL_OVERFLOW: u8 = 3;
pub const MYSQL_FLOAT_DIVISION_BY_ZERO: u8 = 4;
pub const MYSQL_INT_DIVISION_BY_ZERO: u8 = 5;
/// The week of a Date; a shifted Date fails by `MYSQL_DATE_RAISE`.
pub const MYSQL_DATE_OUT_OF_RANGE: u8 = 6;
pub const MYSQL_TIMESTAMP_OUT_OF_RANGE: u8 = 7;
/// An `lpad` past the server's packet.
pub const MYSQL_LPAD_RESULT_LIMIT: u8 = 8;
/// A zone that the server has no rules for, and the two failures of an `instant(.., "raise")`.
pub const MYSQL_TIME_ZONE_MISSING: u8 = 9;
pub const MYSQL_LOCAL_TIME_MISSING: u8 = 10;
pub const MYSQL_LOCAL_TIME_DUPLICATE: u8 = 11;

/// `time_zone_out_of_range`: the first number of the sums that fail outside the times that MySQL
/// converts, for `local` and for `instant` (`time_zones`).
pub const MYSQL_ZONED_LOCAL_RAISE: &str = "9221226120055775808";
pub const MYSQL_ZONED_INSTANT_RAISE: &str = "9221226292855775808";

/// `date_out_of_range`: a sum of days and 6 to 9223372036854775807 less 6, which fails
/// for more than 0 days and else keeps them, so that the guard reads its date once.
pub const MYSQL_DATE_RAISE: &str = "9223372036854775801 + (DATEDIFF";

/// The first number of the sums that fail for a `Duration`, a moved `Timestamp` and a moved `Date`
/// outside its range (`mysql_durations`): 9223372036854775807 less the largest value.
pub const MYSQL_DURATION_RAISE: &str = "8223372036854775808";
pub const MYSQL_MOVED_TIMESTAMP_RAISE: &str = "8939359512055275808";
/// The same of a moved `Instant`, which has the range of a `Timestamp`: its sums hold one more.
pub const MYSQL_MOVED_INSTANT_RAISE: &str = "8939359512055275807";
pub const MYSQL_MOVED_DATE_RAISE: &str = "9223372036851488626";

/// Before the divisor of a `Duration`: a sum of BIGINT UNSIGNEDs that fails for 0 alone and is the
/// opposite of any other Int. No other SQL of Pietto has a `~`.
pub const MYSQL_ZERO_DIVISOR_RAISE: &str = "1 + ~";

/// The detail word of the failed sum of `mysql_durations` that error 1690 quotes, None for any
/// other error. The message may be cut after 512 bytes, but the sum begins with its number.
pub fn mysql_time_raised(error: &str) -> Option<&'static str> {
    if let Some(sum) = error.strip_prefix("BIGINT UNSIGNED value is out of range in '(1 + ") {
        let divisor = sum.trim_start_matches("<cache>(");
        return divisor
            .starts_with("~(")
            .then_some("duration_division_by_zero");
    }
    let sum = error.strip_prefix("BIGINT value is out of range in '(")?;
    let (first, rest) = sum.split_once(' ')?;
    match first {
        MYSQL_DURATION_RAISE => Some("duration_overflow"),
        MYSQL_MOVED_TIMESTAMP_RAISE => Some("timestamp_out_of_range"),
        MYSQL_MOVED_INSTANT_RAISE => Some("instant_out_of_range"),
        MYSQL_MOVED_DATE_RAISE => Some("date_out_of_range"),
        MYSQL_ZONED_LOCAL_RAISE | MYSQL_ZONED_INSTANT_RAISE => Some("time_zone_out_of_range"),
        _ => None,
    }
    .filter(|_| rest.starts_with(['+', '-']))
}

/// A sum that fails, and whose error 1690 quotes the failure's number.
pub fn mysql_raise(number: u8) -> String {
    format!("CAST(9223372036854775807 AS SIGNED) + CAST({number} AS SIGNED)")
}

/// What error 1690 says of [`mysql_raise`]'s sum.
pub fn mysql_raised(number: u8) -> String {
    format!(
        "BIGINT value is out of range in '(cast(9223372036854775807 as signed) + cast({number} as signed))'"
    )
}

/// What error 1690 says first of a `BIGINT UNSIGNED` value above 2^63 - 1 in `-(-x)`: no other
/// negation of the SQL can fail.
pub const MYSQL_UNSIGNED_RAISED: &str = "BIGINT value is out of range in '-(";

/// Whether error 1690 quotes a failed [`MYSQL_DATE_RAISE`]. MySQL writes the days as a difference of
/// two `to_days()`, either of which it can have computed before.
pub fn mysql_date_raised(error: &str) -> bool {
    error
        .strip_prefix("BIGINT value is out of range in '(9223372036854775801 + ((")
        .is_some_and(|days| days.trim_start_matches("<cache>(").starts_with("to_days("))
}
