//! `pietto-cli-text`: the CLI's JSON v1 serializers and terminal-text, output-file, batch-output and
//! argparse helpers (Pietto 191f0eed).
#![forbid(unsafe_code)]
#![forbid(clippy::disallowed_types, clippy::disallowed_methods)]
#![recursion_limit = "1024"] // auto-trait checks walk deep, recursive type graphs

pub mod _batch_output;
pub mod _output_file;
pub mod _plain_argparse;
pub mod _terminal_text;
pub mod cli_json;
// Test seam: dev-dependencies only (L5 forge ports).
#[cfg(feature = "forge-hooks")]
pub mod forge_hooks;
