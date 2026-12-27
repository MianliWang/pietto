//! `pietto-cli-core`: `pietto.cli` and `pietto.compiler` (Pietto 191f0eed), and the `pietto`
//! console script.
#![forbid(unsafe_code)]
#![forbid(clippy::disallowed_types, clippy::disallowed_methods)]
#![recursion_limit = "1024"] // auto-trait checks walk deep, recursive type graphs

pub mod cli;
pub mod compiler;

// Fetch and batch output use the same creation proof for directories that
// will be opened again to add files later.
#[cfg(target_os = "linux")]
pub use pietto_cli_text::_batch_output::{_creation_watch, _creation_watches, _verify_creation};

#[cfg(test)]
mod forge_tests;

/// Static witnesses of the front group's forge ports (L5 ruling Q1), as doctests.
///
/// `tests/test_cli_mysql_cli_enablement.py::test_mysql_remains_private_and_check_is_unchanged`:
/// `pietto.sql` re-exports neither `emit_mysql_sql` nor an `emit_sql`; the backend stays in its
/// own module.
///
/// ```
/// use pietto_sql::sql::mysql::emit_mysql_sql;
/// ```
///
/// ```compile_fail
/// use pietto_sql::sql::emit_mysql_sql;
/// ```
///
/// ```compile_fail
/// use pietto_sql::sql::emit_sql;
/// ```
///
/// `tests/test_ir_satisfying_ir.py::test_result_predicate_ir_is_frozen_and_frontend_independent`:
/// a relation holds its predicate as an `Arc<ResultPredicateIR>`, which no assignment reaches.
///
/// ```
/// use std::sync::Arc;
/// use pietto_ir::ir::model::{RelationIR, SourceSpan};
/// fn span(relation: &RelationIR) -> Option<Arc<SourceSpan>> {
///     relation.result_predicate.as_ref().map(|predicate| predicate.span.clone())
/// }
/// ```
///
/// ```compile_fail
/// use std::sync::Arc;
/// use pietto_ir::ir::model::{RelationIR, SourceSpan};
/// fn forge(relation: &mut RelationIR, span: Arc<SourceSpan>) {
///     if let Some(predicate) = &mut relation.result_predicate {
///         predicate.span = span;
///     }
/// }
/// ```
#[cfg(doctest)]
pub struct ForgeWitnesses;
