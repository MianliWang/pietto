//! Pietto's abstract syntax tree and its S-P codec (crate-dag 3.1, row 3).
//!
//! | Python (191f0eed) | Rust |
//! |---|---|
//! | `pietto/ast_nodes.py` | [`ast_nodes`] |
//! | `pietto/_window_identity.py` | [`window_identity`] |
//! | `pietto/_inline_argument.py` | [`inline_argument`] |
//! | `pietto/_syntax_admission.py` | [`syntax_admission`] |
//! | the `pietto-ast-1` dump (`tools/oracle-dumps/dump_ast.py`) | [`codec`] |

#![forbid(unsafe_code)]
#![forbid(clippy::disallowed_types, clippy::disallowed_methods)]

pub mod ast_nodes;
pub mod codec;
pub mod inline_argument;
pub mod syntax_admission;
pub mod window_identity;
