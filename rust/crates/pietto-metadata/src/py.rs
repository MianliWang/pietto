//! The anonymous unions of this crate's Python signatures.

/// `Span | SourceSpan`: an AST span or an IR span.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SpanOrSourceSpan<'a> {
    Span(&'a pietto_ast::ast_nodes::Span),
    SourceSpan(&'a pietto_ir::ir::model::SourceSpan),
}
