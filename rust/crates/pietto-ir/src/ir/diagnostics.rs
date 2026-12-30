//! Mirror of `pietto.ir.diagnostics` (`src/pietto/ir/diagnostics.py`, 46 lines; Pietto 191f0eed).
#![allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::new_without_default
)] // Python signatures kept (RS-6)
#![allow(
    clippy::should_implement_trait,
    clippy::wrong_self_convention,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)] // Python names kept (RS-6)

/// py: `ir/diagnostics.py:9`
pub const _JOIN_EXPLAIN_MESSAGE: &str = "Single-file explain does not describe JOIN relations yet: Semantic Metadata Artifact v1 has one input per relation; use explain --lineage to see their column lineage or emit-sql to see their SQL";

/// py: `ir/diagnostics.py:15`
pub fn missing_semantic_fact_diagnostic(
    ast: &pietto_ast::ast_nodes::Ast,
    node: pietto_ast::ast_nodes::NodeId,
    fact: &str,
) -> std::sync::Arc<pietto_diag::errors::Diagnostic> {
    _diagnostic(
        &format!("Missing semantic fact required for IR lowering: {fact}"),
        &crate::py::SpanOrSourceSpan::Span(pietto_semantic::py::span(ast, node).clone()),
    )
}

/// Its `group_keys` have no place for the sets.
const SETS_EXPLAIN_MESSAGE: &str = "Semantic Metadata Artifact v1 does not say which keys a \
                                    grouping set has; use `explain --lineage` or `emit-sql` for \
                                    a query with subtotals.";

/// py: `ir/diagnostics.py:23`
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
pub fn join_explain_diagnostics(
    script: &std::sync::Arc<crate::ir::model::ScriptIR>,
    walk_layers: &std::collections::BTreeSet<String>,
) -> Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>> {
    let mut found: Vec<_> = script
        .definitions
        .iter()
        .filter_map(|definition| match definition {
            crate::ir::model::DefinitionIR::RelationIR(relation)
                if !relation.joins.is_empty() && !walk_layers.contains(&relation.name) =>
            {
                Some(_diagnostic(
                    _JOIN_EXPLAIN_MESSAGE,
                    &crate::py::SpanOrSourceSpan::SourceSpan(relation.span.clone()),
                ))
            }
            crate::ir::model::DefinitionIR::RelationIR(relation)
                if !relation.grouping_sets.is_empty() =>
            {
                Some(_diagnostic(
                    SETS_EXPLAIN_MESSAGE,
                    &crate::py::SpanOrSourceSpan::SourceSpan(relation.span.clone()),
                ))
            }
            _ => None,
        })
        .collect();
    // The private relations of a measure plan stand at their query.
    found.dedup();
    found
}

/// py: `ir/diagnostics.py:34`
pub fn _diagnostic(
    message: &str,
    span: &crate::py::SpanOrSourceSpan,
) -> std::sync::Arc<pietto_diag::errors::Diagnostic> {
    let location = match span {
        crate::py::SpanOrSourceSpan::Span(span) => pietto_semantic::py::location(span),
        crate::py::SpanOrSourceSpan::SourceSpan(span) => {
            std::sync::Arc::new(pietto_diag::errors::SourceLocation::new(
                span.path.clone(),
                span.line,
                span.column,
                Some(span.end_line),
                Some(span.end_column),
            ))
        }
    };
    std::sync::Arc::new(pietto_diag::errors::Diagnostic::new(
        "PIE-I1000",
        pietto_diag::errors::Severity::Error,
        message,
        location,
        None,
    ))
}
