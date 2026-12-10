//! `pietto-exec`: generated skeleton (tools/skeleton, Pietto 191f0eed).
#![forbid(unsafe_code)]
#![recursion_limit = "1024"] // auto-trait checks walk deep, recursive type graphs

pub mod _project;
// The in-crate L5 forge ports share `tests/forge/mod.rs`, whose paths name this crate.
#[cfg(test)]
extern crate self as pietto_exec;
pub mod ports;
pub mod py;
