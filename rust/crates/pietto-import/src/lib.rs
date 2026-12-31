//! `pietto-import`: existing SQL read into Pietto text, from texts that its caller has read.
//! It opens no file and runs no query, and it never calls the compiler: the caller checks each
//! candidate and emits its SQL. A refusal of a SQL text has a word, a construct and a place
//! ([`refusal::Refusal`]); one of another document is a word.
#![forbid(unsafe_code)]
#![forbid(clippy::disallowed_types, clippy::disallowed_methods)]
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

pub mod bind;
mod certify;
pub mod contracts;
pub mod convert;
pub mod dbt;
pub mod inventory;
pub mod json;
pub mod map;
pub mod parse;
pub mod refusal;
pub mod report;
pub mod reuse;
pub mod review;
pub mod tsql;

/// A result, or the one word of a refusal.
pub type R<T> = Result<T, &'static str>;
