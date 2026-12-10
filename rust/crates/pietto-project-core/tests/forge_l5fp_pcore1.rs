//! Forged-input and internal-object tests of the pcore group, part 1 (lane l5fp-pcore1), ported
//! from Pietto 0.2.3's Python tests (base tree `c32efdd`), one submodule per Python file. Each
//! test's first doc line names its Python function; `stage2/prep/l5fp-pcore1/ported.tsv` maps
//! every function.
#![allow(clippy::arc_with_non_send_sync)] // the arena-backed records are not `Send`/`Sync`

/// `definition.<field>` of a table or query definition.
macro_rules! rel {
    ($ast:expr, $definition:expr, $field:ident) => {
        match $definition {
            ::pietto_project_core::py::TableDefOrQueryDef::TableDef(id) => &$ast.get(*id).$field,
            ::pietto_project_core::py::TableDefOrQueryDef::QueryDef(id) => &$ast.get(*id).$field,
        }
    };
}

mod forge_l5fp_pcore1 {
    mod common;
    mod sm;
    mod test_ir_join_null_extensions;
    mod test_ir_join_outputs;
    mod test_ir_project_dataflow;
    mod test_ir_project_output_identity;
    mod test_ir_project_scope;
    mod test_ir_row_equivalence;
    mod test_ir_set_composition;
    mod test_project_local_export_visibility_module_facades;
    mod test_project_module_attribution_dependency_origin_provenance_lineage;
    mod test_project_query_result;
    mod test_project_schema_v2_explicit_module_carrier;
    mod test_semantic_clause_dependency_fail_closed;
    mod test_semantic_join_conditions;
    mod test_semantic_join_grouping;
    mod test_semantic_join_single_match;
    mod test_semantic_scalar_references;
    mod test_semantic_source_connectors;
    mod test_semantic_window_computation;
}
