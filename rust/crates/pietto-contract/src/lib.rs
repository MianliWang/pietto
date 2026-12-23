//! `pietto-contract`: emission contracts written and checked offline (Q13). Pietto never
//! connects: `catalog` prints the read-only query a user runs with their own client, `snapshot`
//! reads its output, `draft` proposes a contract from it and `check` compares a contract with it.
#![forbid(unsafe_code)]
#![forbid(clippy::disallowed_types, clippy::disallowed_methods)]
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

pub mod catalog;
pub mod check;
pub mod draft;
pub mod project;
pub mod snapshot;
pub mod types;
