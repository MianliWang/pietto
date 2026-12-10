//! Forged-input and internal-object tests of the pcore group, part 2 (lane l5fp-pcore2), ported
//! from Pietto 0.2.3's Python tests (base tree `c32efdd`), one submodule per Python file. Each
//! test's first doc line names its Python function; `stage2/prep/l5fp-pcore2/ported.tsv` maps
//! every function.
#![allow(clippy::arc_with_non_send_sync)] // the arena-backed records are not `Send`/`Sync`

mod forge_l5fp_pcore2 {
    mod common;
    mod test_project_module_graph_cycles_diagnostics_deterministic_ordering;
    mod test_project_nested_relation_facts;
    mod test_project_package_neutral_identity_layering;
    mod test_project_private_module_inspection_canonical_serialization;
    mod test_project_relation_resolution;
    mod test_project_row_schema_propagation;
    mod test_project_type_namespace_semantics;
    mod test_project_window_grouped_result_inputs;
    mod test_project_window_output_lineage;
    mod test_semantic_aggregate_grouped_origin_dependency_lineage;
    mod test_semantic_fact_preservation;
    mod test_semantic_functional_dependencies;
    mod test_semantic_join_bindings;
    mod test_semantic_join_filtering;
    mod test_semantic_named_import_alias_binding_environments_collision_rules;
    mod test_semantic_window_e2e;
}
