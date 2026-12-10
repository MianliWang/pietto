//! Forged-input and internal-object ports of lane l5fp-sem1 (L5 forge index):
//! one submodule per Python test file, each test's first doc line naming it.

#[path = "forge_l5fp_sem1/common.rs"]
mod common;

#[path = "forge_l5fp_sem1/test_semantic_window_navigation.rs"]
mod test_semantic_window_navigation;

#[path = "forge_l5fp_sem1/test_semantic_window_row_number.rs"]
mod test_semantic_window_row_number;

#[path = "forge_l5fp_sem1/test_semantic_window_ranking.rs"]
mod test_semantic_window_ranking;

#[path = "forge_l5fp_sem1/test_semantic_window_distribution.rs"]
mod test_semantic_window_distribution;

#[path = "forge_l5fp_sem1/test_semantic_window_partition_binding.rs"]
mod test_semantic_window_partition_binding;

#[path = "forge_l5fp_sem1/test_semantic_window_nullability_formulas.rs"]
mod test_semantic_window_nullability_formulas;

#[path = "forge_l5fp_sem1/test_semantic_relationship_declarations.rs"]
mod test_semantic_relationship_declarations;

#[path = "forge_l5fp_sem1/test_project_capability_profile_composition.rs"]
mod test_project_capability_profile_composition;

#[path = "forge_l5fp_sem1/test_project_capability_providers.rs"]
mod test_project_capability_providers;

#[path = "forge_l5fp_sem1/test_project_extension_selectors.rs"]
mod test_project_extension_selectors;

#[path = "forge_l5fp_sem1/test_semantic_expressions.rs"]
mod test_semantic_expressions;

#[path = "forge_l5fp_sem1/test_semantic_core_scalar_expression_semantics.rs"]
mod test_semantic_core_scalar_expression_semantics;

#[path = "forge_l5fp_sem1/test_semantic_aggregate_expression_argument_semantics.rs"]
mod test_semantic_aggregate_expression_argument_semantics;

#[path = "forge_l5fp_sem1/test_semantic_relation_schemas.rs"]
mod test_semantic_relation_schemas;
