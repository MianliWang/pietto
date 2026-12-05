//! The `postgres_rows` route's driver: psycopg 3.3.9 over libpq 18.6, as
//! Pietto uses it (`RawCursor`, autocommit, text results).

pub mod adapt;
pub mod conn;
pub mod errors;
pub mod preparing;
#[rustfmt::skip]
#[allow(clippy::all)]
pub mod tables;
pub mod tls;

/// A `psycopg._typemod` type-modifier class.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TypeMod {
    /// `TypeModifier`.
    Plain,
    /// `NumericTypeModifier`.
    Numeric,
    /// `CharTypeModifier`.
    Char,
    /// `BitTypeModifier`.
    Bit,
    /// `TimeTypeModifier`.
    Time,
    /// `IntervalTypeModifier`.
    Interval,
}
