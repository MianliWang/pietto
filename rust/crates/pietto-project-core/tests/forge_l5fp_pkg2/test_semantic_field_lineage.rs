//! `tests/test_semantic_field_lineage.py` (base `c32efdd`): its `port-crate` row (l5tsem2,
//! `stage2/prep/l5tsem2/notes.tsv`). Python reads the window facts through the test-side package
//! graph model (`tests/_pietto_project_graph_model.py`): each `PackageGraphCurrentWindowLineage`
//! is one `dependency_occurrences` entry of a concrete window output (its role, global and role
//! ordinals, the occurrence itself as witness) and each `PackageGraphWindowSemanticProvenance` is
//! that output's `semantic_provenance`. The port reads the same facts from the module semantic
//! facts of the same source.

use std::sync::Arc;

use pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleCandidateBucketStatus as Status;
use pietto_project_core::_project::window_semantics::{
    WindowDependencyOccurrence, WindowDependencyRole as Role,
};
use pietto_semantic::semantic::window_semantics::WindowFrameApplicability;

use crate::forge::Project;

/// `_configured_project(root, {"main.pietto": source})` (schema 2).
const CONFIG: &str = "schema_version = 2\n\n[sources]\ninclude = [\"*.pietto\"]\n";

const SOURCE: &str = "shape Row:\n    id: Int\n    amount: Int\n    category: Text | None\n\
                      source rows: Row = postgres.table(\"rows\")\n\
                      query result:\n    from rows\n    select:\n        id\n        \
                      previous = lag(amount, 2, amount) window(partition by category order by id desc)\n";

/// tests/test_semantic_field_lineage.py::test_current_window_lineage_retains_roles_order_multiplicity_without_frames
///
/// The model's last assertion (no field named `frame*` on the lineage carriers) is
/// type-enforced here: the exhaustive pattern below names every field of
/// `WindowDependencyOccurrence`, the lineage's witness, and none is a frame fact.
#[test]
fn test_current_window_lineage_retains_roles_order_multiplicity_without_frames() {
    let project = Project::new(
        "l5fp_pkg2_window_lineage",
        &[("pietto.toml", CONFIG), ("main.pietto", SOURCE)],
    );
    let (_stages, semantic) = project.semantic();
    let facts = (semantic.module_semantic_facts.as_ref()).expect("module semantic facts");
    let outputs: Vec<_> = (facts.environments.iter())
        .flat_map(|environment| environment.relation_facts.iter())
        .flat_map(|relation| relation.window_outputs.iter())
        .collect();
    // `len(snapshot.window_semantic_provenance) == 1`: one concrete window output in the package.
    assert_eq!(outputs.len(), 1);
    let output = outputs[0];
    assert_eq!(output.status, Status::Concrete);
    assert_eq!(output.owner.identity.declared_name, "result");
    assert_eq!(output.selected_output_ordinal, 1);
    let fact = (output.project_fact.as_ref()).expect("a concrete window fact");

    let window = &fact.dependency_occurrences;
    assert_eq!(window.len(), 4);
    let roles: Vec<Role> = window.iter().map(|item| item.role).collect();
    assert_eq!(
        roles,
        [
            Role::WindowArgument,
            Role::WindowDefault,
            Role::WindowPartition,
            Role::WindowOrder,
        ]
    );
    let global: Vec<i64> = window.iter().map(|item| item.global_ordinal).collect();
    assert_eq!(global, [0, 1, 2, 3]);
    let role: Vec<i64> = window.iter().map(|item| item.role_ordinal).collect();
    assert_eq!(role, [0, 0, 0, 0]);
    // `window[0].upstream == window[1].upstream`: lag's argument and default read one field,
    // `window[0].witness is not window[1].witness`: as two occurrences (multiplicity kept).
    assert_eq!(window[0].target, window[1].target);
    assert_eq!(window[0].target.field_name.as_deref(), Some("amount"));
    assert!(!Arc::ptr_eq(&window[0], &window[1]));

    let provenance = &fact.semantic_provenance;
    assert!(provenance.named_target.is_none());
    assert_eq!(
        provenance.frame_applicability,
        WindowFrameApplicability::NotApplicable
    );
    let WindowDependencyOccurrence {
        global_ordinal: _,
        role_ordinal: _,
        role: _,
        target: _,
        location: _,
        target_result_role: _,
        computation: _,
        expression: _,
        binding: _,
    } = &*window[0];
}
