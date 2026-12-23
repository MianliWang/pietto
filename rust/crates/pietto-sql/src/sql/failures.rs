//! The failures that Pietto's own SQL raises: the text or MySQL number of each. The renderers
//! write them, the emission verifier expects them and the routes read them back from the
//! server's error.
//!
//! PostgreSQL casts the text to a type that cannot read it. It computes a cast of a literal while
//! it plans, so the text comes from a subquery, `(SELECT 'text')`, or is joined to a part of the
//! operands. DuckDB has `error()`. MySQL has
//! no error of its own text outside a routine: [`mysql_raise`] and [`MYSQL_DATE_RAISE`].

#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

/// `date_out_of_range`.
pub const DATE_OUT_OF_RANGE: &str = "Pietto Date out of range: the result is outside 1000-01-01 to 9999-12-31; filter the rows first";

/// `lpad_result_limit_exceeded`, of a text that a PostgreSQL database cannot hold.
pub const LPAD_RESULT_LIMIT: &str = "Pietto lpad result limit exceeded: the width is above 268435454 characters; use a smaller width";

/// A Float product or quotient that rounds to zero, and an Int sum outside signed 64 bits.
pub const MYSQL_FLOAT_UNDERFLOW: u8 = 1;
pub const MYSQL_FLOAT_DIVISION_BY_ZERO: u8 = 4;
pub const MYSQL_INT_DIVISION_BY_ZERO: u8 = 5;
/// An `lpad` past the server's packet.
pub const MYSQL_LPAD_RESULT_LIMIT: u8 = 6;

/// `date_out_of_range`: a sum of days and 6 to 9223372036854775807 less 6, which fails
/// for more than 0 days and else keeps them, so that the guard reads its date once.
pub const MYSQL_DATE_RAISE: &str = "9223372036854775801 + (DATEDIFF";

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

/// Whether error 1690 quotes a failed [`MYSQL_DATE_RAISE`]. MySQL writes the days as a difference of
/// two `to_days()`, either of which it can have computed before.
pub fn mysql_date_raised(error: &str) -> bool {
    error
        .strip_prefix("BIGINT value is out of range in '(9223372036854775801 + ((")
        .is_some_and(|days| days.trim_start_matches("<cache>(").starts_with("to_days("))
}
