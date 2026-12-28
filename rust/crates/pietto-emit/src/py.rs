//! Placeholders of this crate's generated skeleton (tools/skeleton): Python types with no Rust
//! mapping yet (`Any`, `object`, third-party types), the anonymous unions, and names from crates
//! that are not ported yet (`unported::<module>::<Name>`: swap the path for the real crate once it
//! lands; the name is the same) or that sit above this crate (`upward`: crate-dag section 4).
#![allow(
    non_camel_case_types,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)]

#[derive(Debug, Clone, PartialEq, PartialOrd)]
pub enum BoolOrIntOrFloatOrStr {
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
}

/// The same enum as project-core's (a `Realization.nullable` crosses the completion port).
pub use pietto_project_core::py::BoolOrStr;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum DuckDBContractOrList {
    DuckDBContract(std::sync::Arc<crate::_project::project_duckdb_contract::DuckDBContract>),
    List(Vec<std::sync::Arc<crate::_project::project_sql_emission_contract::InputError>>),
}

#[derive(Debug, Clone)]
pub enum DuckDBLiteralOrDuckDBParameter {
    DuckDBLiteral(std::sync::Arc<crate::_project::project_duckdb_sql::DuckDBLiteral>),
    DuckDBParameter(std::sync::Arc<crate::_project::project_duckdb_sql::DuckDBParameter>),
}

#[derive(Debug, Clone)]
pub enum DuckDBReadOrDuckDBLiteralOrDuckDBParameter {
    StatementTime,
    StatementDate,
    DuckDBRead(std::sync::Arc<crate::_project::project_duckdb_sql::DuckDBRead>),
    DuckDBLiteral(std::sync::Arc<crate::_project::project_duckdb_sql::DuckDBLiteral>),
    DuckDBParameter(std::sync::Arc<crate::_project::project_duckdb_sql::DuckDBParameter>),
}

#[derive(Clone)]
pub enum EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission {
    EmissionOutcome(std::sync::Arc<crate::_project::project_sql_emission::EmissionOutcome>),
    /// With the arena its artifact's nodes live in (`serialize_duckdb_emission` verifies them).
    DuckDBEmission(
        std::sync::Arc<crate::_project::project_duckdb_emission::DuckDBEmission>,
        std::sync::Arc<pietto_ast::ast_nodes::Ast>,
    ),
    SQLiteEmission(std::sync::Arc<crate::_project::project_sqlite_emission::SQLiteEmission>),
    /// A read-only warehouse statement has no live template.
    Warehouse(std::sync::Arc<crate::_project::project_warehouse::Emission>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum IntOrStr {
    Int(i64),
    Str(String),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectSQLPlanVerificationOrCompiledSQLPlanVerification {
    ProjectSQLPlanVerification(
        std::sync::Arc<
            pietto_plan::_project::project_sql_plan_verification::ProjectSQLPlanVerification,
        >,
    ),
    CompiledSQLPlanVerification(
        std::sync::Arc<
            pietto_plan::_project::project_sql_plan_verification::CompiledSQLPlanVerification,
        >,
    ),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ResultColumnOrResultGroupColumn {
    ResultColumn(std::sync::Arc<crate::_project::project_sql_emission_results::ResultColumn>),
    ResultGroupColumn(
        std::sync::Arc<crate::_project::project_sql_emission_results::ResultGroupColumn>,
    ),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum SQLColumnOrSQLLiteralColumn {
    SQLColumn(std::sync::Arc<crate::_project::project_sql_emission_ast::SQLColumn>),
    SQLLiteralColumn(std::sync::Arc<crate::_project::project_sql_emission_ast::SQLLiteralColumn>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum SQLNullOrSQLAnchorOrSQLUnary {
    SQLNull(std::sync::Arc<pietto_plan::_project::project_sql_emission_parameters::SQLNull>),
    SQLAnchor(std::sync::Arc<pietto_plan::_project::project_sql_emission_parameters::SQLAnchor>),
    SQLUnary(std::sync::Arc<pietto_plan::_project::project_sql_emission_parameters::SQLUnary>),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum SQLRowQueryOrCompiledSQLQuery {
    SQLRowQuery(std::sync::Arc<crate::_project::project_sql_emission_ast::SQLRowQuery>),
    CompiledSQLQuery(std::sync::Arc<crate::_project::project_sql_emission_ast::CompiledSQLQuery>),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum SQLScanOrSQLNamedUse {
    SQLScan(std::sync::Arc<crate::_project::project_sql_emission_ast::SQLScan>),
    SQLNamedUse(std::sync::Arc<crate::_project::project_sql_emission_ast::SQLNamedUse>),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum SQLSelectOrSQLRowQueryOrSQLJoinQuery {
    SQLSelect(std::sync::Arc<crate::_project::project_sql_emission_ast::SQLSelect>),
    SQLRowQuery(std::sync::Arc<crate::_project::project_sql_emission_ast::SQLRowQuery>),
    SQLJoinQuery(std::sync::Arc<crate::_project::project_sql_emission_ast::SQLJoinQuery>),
    CompiledSQLQuery(std::sync::Arc<crate::_project::project_sql_emission_ast::CompiledSQLQuery>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum SQLiteContractOrList {
    SQLiteContract(std::sync::Arc<crate::_project::project_sqlite_contract::SQLiteContract>),
    List(Vec<std::sync::Arc<crate::_project::project_sql_emission_contract::InputError>>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum StageColumnOrNestedRead {
    StageColumn(std::sync::Arc<crate::_project::project_sql_emission_rows::StageColumn>),
    NestedRead(std::sync::Arc<crate::_project::project_sql_emission_unnest::NestedRead>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum StrOrInt {
    Str(String),
    Int(i64),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum StrOrOsPathLike {
    Str(String),
    OsPathLike(crate::py::OsPathLike),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TimestampMeaningOrUUIDMeaning {
    TimestampMeaning(std::sync::Arc<crate::_project::project_scalar_meaning::TimestampMeaning>),
    UUIDMeaning(std::sync::Arc<crate::_project::project_scalar_meaning::UUIDMeaning>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TupleOrTuple2 {
    Tuple((crate::py::Any, ())),
    Tuple2(((), (String, String))),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TupleOrTuple26b2c9e {
    Tuple((Vec<crate::py::Any>, ())),
    Tuple2(((), (String, String))),
}

/// Python `Any`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Any;

/// Python `DatetimeDate`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DatetimeDate;

/// Python `DatetimeDatetime`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DatetimeDatetime;

/// Python `DecimalDecimal`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DecimalDecimal;

/// Python `Object`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Object;

/// Python `OsPathLike`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct OsPathLike;

/// Python `Type`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Type;
