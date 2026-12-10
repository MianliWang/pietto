//! Forged-input and internal-object ports of lane l5fx-sem (L5 forge index):
//! one submodule per Python test file, each test's first doc line naming it.

#[path = "forge_l5fx_sem/test_semantic_window_frame_model.rs"]
mod test_semantic_window_frame_model;

#[path = "forge_l5fx_sem/test_semantic_window_frame_validation.rs"]
mod test_semantic_window_frame_validation;

#[path = "forge_l5fx_sem/test_semantic_window_peer_groups.rs"]
mod test_semantic_window_peer_groups;

#[path = "forge_l5fx_sem/test_semantic_window_exclusion.rs"]
mod test_semantic_window_exclusion;

#[path = "forge_l5fx_sem/test_ir_window_rows.rs"]
mod test_ir_window_rows;

#[path = "forge_l5fx_sem/test_project_window_semantic_carrier.rs"]
mod test_project_window_semantic_carrier;
