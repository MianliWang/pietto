//! Pietto's diagnostics (crate-dag 3.1, row 1).
//!
//! | Python (191f0eed) | Rust |
//! |---|---|
//! | `pietto/errors.py` | [`errors`] |
//! | the name tables and rule FIRST sets of `pietto/generated/PiettoParser.py` (`scripts/gen_parser_tables.py`) | [`generated::pietto_parser`] |

#![forbid(unsafe_code)]
#![forbid(clippy::disallowed_types, clippy::disallowed_methods)]

pub mod details;
pub mod errors;
pub mod generated;
pub mod python_words;
