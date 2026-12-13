//! `pietto-ir`: generated skeleton (tools/skeleton, Pietto 191f0eed).
#![forbid(unsafe_code)]
#![forbid(clippy::disallowed_types, clippy::disallowed_methods)]
#![recursion_limit = "1024"] // auto-trait checks walk deep, recursive type graphs

pub mod ir;
#[cfg(feature = "oracle-codec")]
pub mod oracle_codec;
pub mod py;
