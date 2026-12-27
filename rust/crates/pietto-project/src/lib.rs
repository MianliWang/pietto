//! `pietto-project`: generated skeleton (tools/skeleton, Pietto 191f0eed).
#![forbid(unsafe_code)]
#![forbid(clippy::disallowed_types, clippy::disallowed_methods)]
#![recursion_limit = "1024"] // auto-trait checks walk deep, recursive type graphs

pub mod _editor_facts;
pub mod _editor_models;
pub mod _editor_names;
pub mod _project;
pub mod _project_explain;
#[cfg(feature = "forge-counters")]
pub mod forge_counters;
pub mod py;
