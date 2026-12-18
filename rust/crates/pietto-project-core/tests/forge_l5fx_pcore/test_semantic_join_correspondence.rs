//! `tests/test_semantic_join_correspondence.py`: the unique-key evidence scope.

use std::sync::Arc;

use pietto_project_core::_project::project_row_keys::{
    ProjectRelationshipConstraintScopeKind, ProjectRowUniquenessSubject, build_project_row_keys,
};

use crate::forge::Project;

/// tests/test_semantic_join_correspondence.py::test_source_unique_scope_rejects_nonunconditional_kind
///
/// `type(scope) is ProjectExactRowOutputConstraintScope` is type-enforced (the evidence's
/// `scope` field type).
#[test]
fn test_source_unique_scope_rejects_nonunconditional_kind() {
    let mut stages = Project::new(
        "join_unique_scope",
        &[(
            "main.pietto",
            "shape Row:\n    id: Int\n    row_key = unique(id)\n\
             source rows: Row = postgres.table(\"rows\")\n",
        )],
    )
    .parse();
    assert!(stages.parsed.ok(), "{:?}", stages.parsed.diagnostics);
    let semantic = stages.semantic().expect("semantic");
    let keys = build_project_row_keys(&stages.ast, &semantic).expect("bind row keys");
    let [ProjectRowUniquenessSubject::ProjectRowUniquenessEvidence(evidence)] = &keys.subjects[..]
    else {
        panic!("one evidence subject")
    };
    assert_eq!(evidence.determinants.len(), 1);
    let scope = &evidence.scope;
    assert_eq!(scope.owner, evidence.identity.source);
    assert!(Arc::ptr_eq(&scope.relation, &evidence.source_semantic));
    assert_py_err!(
        replace!(&**scope; kind = ProjectRelationshipConstraintScopeKind::UnderPredicate),
        ValueError,
        "only exact-row-output"
    );
}
