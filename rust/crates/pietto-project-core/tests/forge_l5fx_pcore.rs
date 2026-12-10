//! Forged-input and internal-object tests of the pcore group (lane l5fx-pcore), ported from Pietto
//! 0.2.3's Python tests (base tree `c32efdd`), one submodule per Python file. Each test's first doc
//! line names its Python function; `stage2/prep/l5fx-pcore/ported.tsv` maps every function.
#![allow(clippy::arc_with_non_send_sync)] // the arena-backed records are not `Send`/`Sync`

mod forge_l5fx_pcore {
    mod ir;
    mod sources;
    mod test_ir_project_composition;
    mod test_ir_project_construction;
    mod test_ir_project_evaluation;
    mod test_project_capability_environment;
    mod test_project_direct_bare_field_row_schema;
    mod test_project_direct_field_rename_row_schema;
    mod test_project_explicit_package_activation_compatibility_and_immutable_package_carrier;
    mod test_project_parse_only_check;
    mod test_project_private_project_discovery_model;
    mod test_project_relation_cycle_detection;
    mod test_project_relation_namespace_semantics;
    mod test_project_semantic_input_units;
    mod test_project_semantic_model;
    mod test_project_table_function;
    mod test_semantic_grain;
    mod test_semantic_join_correspondence;
    mod test_semantic_private_result_role_output_identity;
}
