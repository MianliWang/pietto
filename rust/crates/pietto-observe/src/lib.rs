//! Pietto's pure-boundary evaluators (crate-dag 3.1 row 0).
//!
//! Each module mirrors one Python module (RS-6) that imports no Pietto
//! module: a portable document goes in, canonical bytes or one rejection
//! with its coordinates comes out. Python `str` values are [`pyvalue::PyStr`]
//! (lone surrogates included). Python `int` payloads are `i128`: the caller
//! saturates a wider Python int, which every evaluator only compares against
//! zero and `2**63 - 1` before using it.

#![forbid(unsafe_code)]

pub mod _project {
    //! Mirror of `pietto._project`.
    pub mod capability_pure_boundary;
    pub mod extension_catalog_inspection_pure_boundary;
    pub mod module_pure_boundary;
    pub mod package_pure_boundary;
    pub mod project_query_block_ir_pure_boundary;
    pub mod project_result_contract_pure_boundary;
    pub mod project_sql_emission_portable_schema;
    pub mod project_sql_plan_portable_schema;
    pub mod project_sql_plan_pure_boundary;
}

pub mod semantic {
    //! Mirror of `pietto.semantic`.
    pub mod extension_catalog_pure_boundary;
}

pub(crate) mod pyobj;
pub(crate) mod text;
