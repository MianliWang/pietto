//! Placeholders of this crate's generated skeleton (tools/skeleton): Python types with no Rust
//! mapping yet (`Any`, `object`, third-party types), the anonymous unions, and names from crates
//! that are not ported yet (`unported::<module>::<Name>`: swap the path for the real crate once it
//! lands; the name is the same) or that sit above this crate (`upward`: crate-dag section 4).
#![allow(
    non_camel_case_types,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)]

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ConstraintIROrDeriveIR {
    ConstraintIR(std::sync::Arc<crate::ir::model::ConstraintIR>),
    DeriveIR(std::sync::Arc<crate::ir::model::DeriveIR>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum FieldDefOrCheckDefOrUniqueDefOrIndexDef {
    FieldDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::FieldDef>),
    CheckDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::CheckDef>),
    UniqueDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::UniqueDef>),
    IndexDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::IndexDef>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum FieldRefIROrAnyFieldIR {
    FieldRefIR(std::sync::Arc<crate::ir::model::FieldRefIR>),
    AnyFieldIR(std::sync::Arc<crate::ir::model::AnyFieldIR>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JoinReadsOrAnyReads {
    JoinReads(std::sync::Arc<crate::ir::joins::JoinReads>),
    AnyReads(std::sync::Arc<crate::ir::lowering::_AnyReads>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum NameExprOrDottedNameExpr {
    NameExpr(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::NameExpr>),
    DottedNameExpr(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::DottedNameExpr>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum SpanOrSourceSpan {
    Span(pietto_ast::ast_nodes::Span),
    SourceSpan(std::sync::Arc<crate::ir::model::SourceSpan>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TableDefOrQueryDef {
    TableDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TableDef>),
    QueryDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::QueryDef>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum WindowCallIROrAggregateWindowCallIR {
    WindowCallIR(std::sync::Arc<crate::ir::model::WindowCallIR>),
    AggregateWindowCallIR(std::sync::Arc<crate::ir::model::AggregateWindowCallIR>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum WindowExpressionAnalysisOrAggregateWindowAnalysis {
    WindowExpressionAnalysis(
        std::sync::Arc<pietto_semantic::semantic::window_semantics::WindowExpressionAnalysis>,
    ),
    AggregateWindowAnalysis(
        std::sync::Arc<pietto_semantic::semantic::window_semantics::AggregateWindowAnalysis>,
    ),
}

/// Python `Any`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Any;

/// Python `Object`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Object;

pub mod unported {
    pub mod errors {
        #[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Copy, Default)]
        pub struct Diagnostic;
    }
}
