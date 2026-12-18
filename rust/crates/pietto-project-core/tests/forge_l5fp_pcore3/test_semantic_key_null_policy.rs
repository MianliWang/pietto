//! `tests/test_semantic_key_null_policy.py`: forged row-key subjects and sets
//! (`project_row_keys`) over the file's two-module project.

use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, Definition};
use pietto_project_core::_project::project_row_keys::{
    ProjectNonConcreteRowUniquenessSubject, ProjectRowKeyConstructionState as State,
    ProjectRowKeySet, ProjectRowUniquenessEvidence, ProjectRowUniquenessSubject as Subject,
    build_project_row_keys,
};
use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as OccDef;

use crate::forge::Project;

/// `_project_files()["a.pietto"]`.
const A: &str = "from \"b.pietto\" import shape RemoteRow as ImportedRow\nshape UserRow:\n    id: Int\n    tenant_id: Int | None\n    bare_id: Int\n    alt_id: Int\n    id_key = unique(id)\n    id_key_again = unique(id)\n    alt_key = unique(alt_id)\n    tenant_key = unique(tenant_id)\n    tenant_id_key = unique(tenant_id, id)\n    strict_composite = unique(alt_id, id)\n    bare_key = unique(bare_id)\n    missing_key = unique(missing)\n    repeated_key = unique(id, id)\n    collision = unique(id)\n    collision = index(id)\nsource users_one: UserRow = postgres.table(\"users_one\")\nsource users_two: UserRow = postgres.table(\"users_two\")\nsource imported_rows: ImportedRow = postgres.table(\"imported\")\nsource missing_rows: MissingShape = postgres.table(\"missing\")\nshape BrokenRow:\n    broken_id: MissingType\n    broken_key = unique(broken_id)\nsource broken_rows: BrokenRow = postgres.table(\"broken\")\nshape AmbiguousRow:\n    id: Int\nshape AmbiguousRow:\n    id: Int\nsource ambiguous_rows: AmbiguousRow = postgres.table(\"ambiguous\")\ntable projected_users:\n    from users_one\n    select:\n        id\n        tenant_id\n";

/// `_project_files()["b.pietto"]`.
const B: &str = "shape RemoteRow:\n    remote_id: Int\n    remote_key = unique(remote_id)\nexport shape RemoteRow\n";

/// `_row_keys(tmp_path)`: `build_project_row_keys(_semantic_project(root))`.
fn row_keys(name: &str) -> (Ast, Arc<ProjectRowKeySet>) {
    let project = Project::new(
        name,
        &[
            (
                "pietto.toml",
                "schema_version = 2\n\n[sources]\ninclude = [\"*.pietto\"]\n",
            ),
            ("a.pietto", A),
            ("b.pietto", B),
        ],
    );
    let (stages, semantic) = project.semantic();
    let keys = build_project_row_keys(&stages.ast, &semantic).expect("bind row keys");
    (stages.ast, keys)
}

/// `_evidence(result, source_name, unique_name)`.
fn evidence(
    ast: &Ast,
    keys: &ProjectRowKeySet,
    source: &str,
    unique: &str,
) -> Vec<Arc<ProjectRowUniquenessEvidence>> {
    (keys.evidence().into_iter())
        .filter(|evidence| {
            ast.get(evidence.source_shape_resolution.reference.source)
                .name
                == source
                && ast.get(evidence.declaration.unique).name == unique
        })
        .collect()
}

/// `_source_name(subject)` of a non-concrete subject.
fn source_name<'a>(ast: &'a Ast, subject: &ProjectNonConcreteRowUniquenessSubject) -> &'a str {
    let OccDef::Definition(Definition::SourceDef(definition)) = subject.source.definition else {
        panic!("AssertionError");
    };
    &ast.get(definition).name
}

/// `tuple(replacement if subject is target else subject for subject in result.subjects)`.
fn subjects_with(keys: &ProjectRowKeySet, target: &Subject, replacement: Subject) -> Vec<Subject> {
    let same = |subject: &Subject| match (subject, target) {
        (Subject::ProjectRowUniquenessEvidence(a), Subject::ProjectRowUniquenessEvidence(b)) => {
            Arc::ptr_eq(a, b)
        }
        (
            Subject::ProjectNonConcreteRowUniquenessSubject(a),
            Subject::ProjectNonConcreteRowUniquenessSubject(b),
        ) => Arc::ptr_eq(a, b),
        _ => false,
    };
    let subjects: Vec<_> = (keys.subjects.iter())
        .map(|subject| {
            if same(subject) {
                replacement.clone()
            } else {
                subject.clone()
            }
        })
        .collect();
    assert_eq!(keys.subjects.iter().filter(|s| same(s)).count(), 1);
    subjects
}

/// tests/test_semantic_key_null_policy.py::test_set_rejects_detached_resolution_and_support_authority
///
/// `replace(evidence.source_shape_resolution)` is an equal copy behind a new `Arc`; the evidence
/// over it is valid alone and the set refuses it (Q3: `ProjectRowKeySet::__post_init__`).
#[test]
fn test_set_rejects_detached_resolution_and_support_authority() {
    let (ast, result) = row_keys("key_null_detached");
    result.__post_init__(&ast).expect("valid row keys"); // the built set is the accepted control
    let evidence = &evidence(&ast, &result, "users_one", "id_key")[0];
    let detached_resolution = Arc::new((*evidence.source_shape_resolution).clone());
    let detached_evidence =
        replace!(&**evidence => &ast; source_shape_resolution = detached_resolution)
            .expect("a valid evidence");
    let subjects = subjects_with(
        &result,
        &Subject::ProjectRowUniquenessEvidence(Arc::clone(evidence)),
        Subject::ProjectRowUniquenessEvidence(Arc::new(detached_evidence)),
    );
    let mut detached = (*result).clone();
    detached.subjects = subjects;
    assert_py_err!(
        detached.__post_init__(&ast),
        ValueError,
        "Project root authority"
    );
}

#[test]
fn incomplete_key_evidence_cannot_become_a_functional_dependency() {
    use pietto_project_core::_project::project_row_keys::resolved_uniqueness_strength;
    use pietto_project_core::_project::project_value_fds::build_project_value_fds;

    let (ast, keys) = row_keys("incomplete_key_evidence");
    assert_py_err!(
        resolved_uniqueness_strength(&[]),
        ValueError,
        "nullabilities"
    );
    let mut detached = (*keys).clone();
    Arc::make_mut(&mut detached.candidate_keys[0])
        .supports
        .clear();
    assert_py_err!(
        detached.__post_init__(&ast),
        ValueError,
        "complete direct frontier"
    );
    assert_py_err!(
        build_project_value_fds(&Arc::new(detached)),
        ValueError,
        "supporting UNIQUE"
    );
    let mut semantic = (*keys.semantic_result).clone();
    semantic.module_attribution_facts = None;
    assert_py_err!(
        build_project_row_keys(&ast, &Arc::new(semantic)),
        ValueError,
        "sidecars"
    );
}

/// tests/test_semantic_key_null_policy.py::test_non_concrete_terminals_reject_mixed_state_and_payload
#[test]
fn test_non_concrete_terminals_reject_mixed_state_and_payload() {
    let (ast, result) = row_keys("key_null_terminals");
    let non_concrete = result.non_concrete();
    let missing = (non_concrete.iter())
        .find(|subject| source_name(&ast, subject) == "missing_rows")
        .expect("missing_rows");
    assert_py_err!(
        replace!(&**missing; state = State::Blocked),
        ValueError,
        "resolution roots"
    );
    let issue = Arc::clone(&missing.resolution_issues[0]);
    let duplicated_issue =
        replace!(&**missing; resolution_issues = vec![Arc::clone(&issue), issue])
            .expect("a valid terminal");
    let subjects = subjects_with(
        &result,
        &Subject::ProjectNonConcreteRowUniquenessSubject(Arc::clone(missing)),
        Subject::ProjectNonConcreteRowUniquenessSubject(Arc::new(duplicated_issue)),
    );
    assert_py_err!(
        replace!(&*result => &ast; subjects = subjects),
        ValueError,
        "complete exact issue roots"
    );

    let invalid = (non_concrete.iter())
        .find(|subject| {
            subject
                .declaration
                .as_ref()
                .is_some_and(|declaration| ast.get(declaration.unique).name == "missing_key")
                && source_name(&ast, subject) == "users_one"
        })
        .expect("missing_key on users_one");
    let semantic = Arc::clone(&evidence(&ast, &result, "users_one", "id_key")[0].source_semantic);
    assert_py_err!(
        replace!(&**invalid; source_semantic = Some(semantic)),
        ValueError,
        "exact diagnostics"
    );

    let broken = (non_concrete.iter())
        .find(|subject| source_name(&ast, subject) == "broken_rows")
        .expect("broken_rows");
    assert_py_err!(
        replace!(&**broken; state = State::Blocked),
        ValueError,
        "construction state"
    );
}
