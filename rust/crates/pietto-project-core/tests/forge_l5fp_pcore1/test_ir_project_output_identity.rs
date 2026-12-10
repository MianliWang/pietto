//! `tests/test_ir_project_output_identity.py`: the semantic output-field attribution of the
//! attribution fact set. Rows of this lane only.

use pietto_project_core::_project::module_attribution::_declaration_identity;

use super::test_project_module_attribution_dependency_origin_provenance_lineage::{
    facts, semantic_project,
};

/// `_source()`.
const SOURCE: &str = "shape Row:\n    id: Int\n    amount: Int | None\n    category: Text | None\nsource rows: Row = postgres.table(\"rows\")\nquery direct:\n    from rows\n    select:\n        id\n        amount\nquery renamed:\n    from rows\n    select:\n        key = id\n        amount\nquery grouped:\n    from rows\n    group by:\n        category\n    select:\n        category\n        total = sum(amount)\nquery aggregate_only:\n    from rows\n    select:\n        total = sum(amount)\nquery windowed:\n    from rows\n    select:\n        id\n        ranking = row_number() window(order by id)\nquery mixed:\n    from rows\n    group by:\n        category\n    select:\n        category\n        total = sum(amount)\n        ranking = row_number() window(order by total desc)\nquery same_a:\n    from rows\n    select:\n        id\nquery same_b:\n    from rows\n    select:\n        id\nquery broken:\n    from rows\n    select:\n        missing\n";

/// tests/test_ir_project_output_identity.py::test_fact_set_lookup_integrity_is_tuple_backed_complete_and_no_winner
///
/// Type-enforced: the `MappingProxyType` indexes and tuple results, item assignment on them and
/// frozen assignment of `relation_output_fields` (fields of a fact set shared behind `Arc`, never
/// handed out mutably).
#[test]
fn test_fact_set_lookup_integrity_is_tuple_backed_complete_and_no_winner() {
    let (_stages, semantic) = semantic_project("output_identity", &[("main.pietto", SOURCE)]);
    let facts = facts(&semantic);
    let semantic_facts = semantic
        .module_semantic_facts
        .clone()
        .expect("semantic facts");
    let relations: Vec<_> = (semantic_facts.environments.iter())
        .flat_map(|environment| environment.relation_facts.iter())
        .filter(|relation| relation.owner.identity.declared_name == "mixed")
        .collect();
    assert_eq!(relations.len(), 1);
    let outputs = facts.find_relation_output_fields(&_declaration_identity(&relations[0].owner));
    assert!(!outputs.is_empty());
    for item in &outputs {
        let found = facts.find_relation_output_field(&item.identity);
        assert!(found.len() == 1 && std::sync::Arc::ptr_eq(&found[0], item));
    }
    assert_py_err!(
        replace!(&*facts; relation_output_fields = vec![outputs[0].clone(), outputs[0].clone()]),
        ValueError,
        "must not repeat exact facts"
    );
    assert_py_err!(
        replace!(&*facts; relation_output_fields = Vec::new()),
        ValueError,
        "canonical authority facts"
    );
}
