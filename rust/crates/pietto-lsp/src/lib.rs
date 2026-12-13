//! `pietto lsp` (crate-dag 3.1, row 25).
//!
//! | Python (191f0eed) | Rust |
//! |---|---|
//! | `pietto/_lsp.py`, its protocol layer (lane lspproto) | [`_lsp`] |
//! | `pietto/_editor_completion.py` | [`_editor_completion`] |

#![forbid(unsafe_code)]
#![forbid(clippy::disallowed_types, clippy::disallowed_methods)]

pub mod _editor_completion;
pub mod _lsp;
