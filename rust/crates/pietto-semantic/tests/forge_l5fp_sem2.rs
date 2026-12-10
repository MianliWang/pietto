//! Forged-input and internal-object ports of lane l5fp-sem2 (L5 forge index):
//! one submodule per Python test file, each test's first doc line naming it.
#![allow(clippy::type_complexity)] // case tables keep the Python tests' parametrize tuples

#[path = "forge_l5fp_sem2/test_semantic_capability_facts.rs"]
mod test_semantic_capability_facts;

#[path = "forge_l5fp_sem2/test_semantic_fail_closed_capability_lookup.rs"]
mod test_semantic_fail_closed_capability_lookup;

#[path = "forge_l5fp_sem2/common.rs"]
mod common;

#[path = "forge_l5fp_sem2/test_project_capability_profile_contract.rs"]
mod test_project_capability_profile_contract;

#[path = "forge_l5fp_sem2/test_project_capability_profile_schema.rs"]
mod test_project_capability_profile_schema;

#[path = "forge_l5fp_sem2/test_semantic_generic_type_compatibility.rs"]
mod test_semantic_generic_type_compatibility;

#[path = "forge_l5fp_sem2/test_project_extension_catalog_types.rs"]
mod test_project_extension_catalog_types;

#[path = "forge_l5fp_sem2/test_project_extension_catalog_schema.rs"]
mod test_project_extension_catalog_schema;

#[path = "forge_l5fp_sem2/test_project_extension_catalog_matchability.rs"]
mod test_project_extension_catalog_matchability;

#[path = "forge_l5fp_sem2/test_project_extension_catalog_construction.rs"]
mod test_project_extension_catalog_construction;

#[path = "forge_l5fp_sem2/test_project_extension_pgvector.rs"]
mod test_project_extension_pgvector;

#[path = "forge_l5fp_sem2/test_semantic_extension_signature.rs"]
mod test_semantic_extension_signature;

#[path = "forge_l5fp_sem2/test_semantic_aggregate_signature_algebra_facts.rs"]
mod test_semantic_aggregate_signature_algebra_facts;

#[path = "forge_l5fp_sem2/test_semantic_expression_stage_clause_capability_facts.rs"]
mod test_semantic_expression_stage_clause_capability_facts;

#[path = "forge_l5fp_sem2/test_semantic_logical_type_literal_parameter_nullability_inventory.rs"]
mod test_semantic_logical_type_literal_parameter_nullability_inventory;

#[path = "forge_l5fp_sem2/test_semantic_capability_fact_parity.rs"]
mod test_semantic_capability_fact_parity;

#[path = "forge_l5fp_sem2/test_semantic_scalar_function_operator_signature_facts.rs"]
mod test_semantic_scalar_function_operator_signature_facts;

#[path = "forge_l5fp_sem2/test_semantic_let_binding_row_level_semantics.rs"]
mod test_semantic_let_binding_row_level_semantics;

#[path = "forge_l5fp_sem2/test_semantic_sources.rs"]
mod test_semantic_sources;

#[path = "forge_l5fp_sem2/test_semantic_window_named.rs"]
mod test_semantic_window_named;

#[path = "forge_l5fp_sem2/test_semantic_window_ordering.rs"]
mod test_semantic_window_ordering;
