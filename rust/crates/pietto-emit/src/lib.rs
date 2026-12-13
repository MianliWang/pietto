//! `pietto-emit`: generated skeleton (tools/skeleton, Pietto 191f0eed).
#![forbid(unsafe_code)]
#![forbid(clippy::disallowed_types, clippy::disallowed_methods)]
#![recursion_limit = "1024"] // auto-trait checks walk deep, recursive type graphs

/// `Debug` that names the type only, for nodes holding plan objects (the plan's types have
/// none); declared before the modules so every one of them can use it.
macro_rules! name_debug {
    ($($t:ty),* $(,)?) => {
        $(impl std::fmt::Debug for $t {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(stringify!($t))
            }
        })*
    };
}

pub mod _project;
pub mod frames;
pub mod moved;
pub mod ports;
pub mod py;

/// Forged-input rows the Rust types exclude (L5 forge index Q1): each block must not compile.
///
/// `tests/test_sql_source_scan.py::test_malformed_root_is_handled_without_traceback`
/// (`emit_project_sql(graft(checked, completed=None), ...)` is `INPUT_REJECTED`): the checked
/// plan's root is never absent.
/// ```compile_fail,E0308
/// use pietto_plan::_project::project_sql_plan_verification::ProjectSQLPlanVerification;
/// fn graft(mut checked: ProjectSQLPlanVerification) {
///     checked.completed = None;
/// }
/// ```
#[cfg(doctest)]
pub struct TypeEnforcedForges;

// The emit group's forge builders (tests/forge/mod.rs) and the in-crate ports that need the
// crate's test-only `_project::seam` (L5 forge ports, ruling Q2); test builds only.
#[cfg(test)]
extern crate self as pietto_emit;
#[cfg(test)]
#[allow(clippy::arc_with_non_send_sync)]
#[path = "../tests/forge/mod.rs"]
mod forge;
#[cfg(test)]
#[allow(clippy::arc_with_non_send_sync)]
mod forge_tests;
