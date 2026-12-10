//! `pietto-package`: generated skeleton (tools/skeleton, Pietto 191f0eed).
#![forbid(unsafe_code)]
#![recursion_limit = "1024"] // auto-trait checks walk deep, recursive type graphs

pub mod _project;
pub mod py;
#[cfg(feature = "forge-hooks")]
pub mod seam;
#[cfg(doctest)]
mod type_witnesses;
