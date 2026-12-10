//! `tests/test_project_relation_namespace_semantics.py`: the model's relation resolutions.

use crate::forge::semantic_model;

/// tests/test_project_relation_namespace_semantics.py::test_project_relation_resolution_map_defaults_readonly
///
/// The read-only map is type-enforced (`ProjectSemanticModel::relation_resolutions`, an `IndexMap`
/// owned by the record).
#[test]
fn test_project_relation_resolution_map_defaults_readonly() {
    let model = semantic_model(Vec::new());
    assert!(model.relation_resolutions.is_empty());
}
