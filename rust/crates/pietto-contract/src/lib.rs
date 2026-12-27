//! `pietto-contract`: emission contracts written and checked offline (Q13). Pietto never
//! connects: `catalog` prints the read-only query a user runs with their own client, `snapshot`
//! reads its output, `draft` proposes a contract from it and `check` compares a contract with it.
//! `dump`, `dbt` and `columnar` read files that state a part of a snapshot, and `inventory` the
//! queries that limit a draft.
#![forbid(unsafe_code)]
#![forbid(clippy::disallowed_types, clippy::disallowed_methods)]
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

pub mod catalog;
pub mod check;
pub mod columnar;
pub mod dbt;
pub mod draft;
pub mod dump;
pub mod editor;
pub mod inventory;
mod lex;
pub mod project;
pub mod snapshot;
pub mod types;
