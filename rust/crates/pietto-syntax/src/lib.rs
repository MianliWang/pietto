//! `pietto-syntax`: the lexer, indentation, parser, AST builder and parser API
//! (crate-dag 3.1, row 4; Pietto 191f0eed).
//!
//! | Python | Rust |
//! |---|---|
//! | `pietto/generated/PiettoLexer.py` | [`lexer`] (hand-written), [`tokens`] (generated table) |
//! | `pietto/generated/PiettoParser.py` | [`parser`], [`cst`], [`sets`], [`follow`] (hand-written route, `probes/h1`) |
//! | `pietto/indentation.py` | [`indentation`] |
//! | `pietto/ast_builder.py` | [`ast_builder`] |
//! | `pietto/parser_api.py` | [`parser_api`] |
//! | `pietto/source_format.py` | [`source_format`] |
//! | `pietto/source_migration.py` | [`source_migration`] |
#![forbid(unsafe_code)]
#![forbid(clippy::disallowed_types, clippy::disallowed_methods)]
#![allow(non_upper_case_globals)] // token and rule constants keep ANTLR's names (`RULE_selectClause`)
#![recursion_limit = "1024"] // auto-trait checks walk deep, recursive type graphs

pub mod ast_builder;
pub mod change;
pub mod cst;
pub mod follow;
#[cfg(feature = "forge-float-literals")]
pub mod forge_float_literals;
pub mod frames;
mod frames_bases;
mod frames_table;
pub mod indentation;
mod json;
pub mod lexer;
pub mod parser;
pub mod parser_api;
pub mod py;
pub mod sets;
pub mod source_format;
pub mod source_migration;
pub mod tokens;
