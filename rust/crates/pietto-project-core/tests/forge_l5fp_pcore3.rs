//! Forged-input and internal-object tests of the pcore group (lane l5fp-pcore3), ported from Pietto
//! 0.2.3's Python tests (base tree `c32efdd`), one submodule per Python file. Each test's first doc
//! line names its Python function; `stage2/prep/l5fp-pcore3/ported.tsv` maps every function.
#![allow(clippy::arc_with_non_send_sync)] // the arena-backed records are not `Send`/`Sync`

mod forge_l5fp_pcore3 {
    mod common;
    mod test_ir_project_integrity;
    mod test_ir_project_operator_properties;
    mod test_ir_project_row_properties;
    mod test_ir_query_block_outputs;
    mod test_project_aggregate_only_project_row_schema;
    mod test_project_cross_module_type_alias_enum_shape_source_resolution;
    mod test_project_group_key_project_row_schema;
    mod test_project_grouped_aggregate_project_row_schema;
    mod test_project_module_qualified_nominal_declaration_catalogs;
    mod test_project_nested_relation_unnest;
    mod test_project_row_expression_type_nullability_adapter;
    mod test_project_row_lineage;
    mod test_semantic_aggregate_facts;
    mod test_semantic_aggregate_grouped_finalization;
    mod test_semantic_join_authored;
    mod test_semantic_join_existence;
    mod test_semantic_join_properties;
    mod test_semantic_key_null_policy;
    mod test_semantic_key_transfer;
    mod test_semantic_selected_let_accepted_expression_aggregate;
}
