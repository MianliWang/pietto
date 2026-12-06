//! `pietto-cli-core`: `pietto.cli` and `pietto.compiler` (Pietto 191f0eed), and the `pietto`
//! console script.
#![forbid(unsafe_code)]
#![recursion_limit = "1024"] // auto-trait checks walk deep, recursive type graphs

pub mod cli;
pub mod compiler;
