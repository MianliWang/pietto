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
pub enum FromClauseOrTableFunctionFromClause {
    FromClause(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::FromClause>),
    TableFunctionFromClause(
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TableFunctionFromClause>,
    ),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ImportStatementOrExportStatement {
    ImportStatement(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::ImportStatement>),
    ExportStatement(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::ExportStatement>),
}

#[derive(Debug, Clone, PartialEq, PartialOrd)]
pub enum IntOrFloat {
    Int(i64),
    Float(f64),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum NameExprOrDottedNameExpr {
    NameExpr(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::NameExpr>),
    DottedNameExpr(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::DottedNameExpr>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum NameExprOrDottedNameExprOrParameterRefExprOrCapturedFieldExpr {
    NameExpr(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::NameExpr>),
    DottedNameExpr(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::DottedNameExpr>),
    ParameterRefExpr(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::ParameterRefExpr>),
    CapturedFieldExpr(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::CapturedFieldExpr>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum RelationExistsExprOrRelationScalarExpr {
    RelationExistsExpr(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::RelationExistsExpr>),
    RelationScalarExpr(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::RelationScalarExpr>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum StrOrPath {
    Str(String),
    Path(std::path::PathBuf),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TableDefOrQueryDefOrSetRelationDefOrBlockRelationDef {
    TableDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TableDef>),
    QueryDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::QueryDef>),
    SetRelationDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SetRelationDef>),
    BlockRelationDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::BlockRelationDef>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TypeDefOrEnumDefEtc6575fd {
    TypeDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TypeDef>),
    EnumDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::EnumDef>),
    ConstraintDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::ConstraintDef>),
    DeriveDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::DeriveDef>),
    ShapeDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::ShapeDef>),
    SourceDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SourceDef>),
    TableDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TableDef>),
    QueryDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::QueryDef>),
    SetRelationDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SetRelationDef>),
    BlockRelationDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::BlockRelationDef>),
    FunctionDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::FunctionDef>),
}

/// Python `Antlr4InputStream`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Antlr4InputStream;

/// Python `Antlr4IntervalSetIntervalSet`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Antlr4IntervalSetIntervalSet;

/// Python `Antlr4ListTokenSourceListTokenSource`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Antlr4ListTokenSourceListTokenSource;

/// Python `Antlr4ParserRuleContext`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Antlr4ParserRuleContext;

/// Python `Antlr4TokenCommonToken`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Antlr4TokenCommonToken;

/// Python `Antlr4TokenStream`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Antlr4TokenStream;

/// Python `Antlr4TokenToken`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Antlr4TokenToken;

/// Python `Any`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Any;

/// Python `ThreadingEvent`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ThreadingEvent;

pub mod unported {
    pub mod ast_nodes {
        #[derive(Debug, Clone, PartialEq, Eq, Hash, Copy, Default)]
        pub struct DistinctClause;
    }
    pub mod errors {
        #[derive(Debug, Clone, Copy, Default)]
        pub struct AstBuildError;
        #[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Copy, Default)]
        pub struct Diagnostic;
        #[derive(Debug, Clone, PartialEq, Eq, Hash, Copy, Default)]
        pub struct SyntaxErrorReporter;
    }
}
