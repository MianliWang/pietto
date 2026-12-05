//! Pietto's diagnostics (crate-dag 3.1, row 1).
//!
//! | Python (191f0eed) | Rust |
//! |---|---|
//! | `pietto/errors.py` | [`errors`] |
//! | the name tables and rule FIRST sets of `pietto/generated/PiettoParser.py` (`tools/diag/gen_parser_tables.py`) | [`generated::pietto_parser`] |

#![forbid(unsafe_code)]

pub mod errors;
pub mod generated;
