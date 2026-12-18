//! Project row keys (`build_project_row_keys`) over one two-module project: UNIQUE
//! declarations and their source applications, the NULL policy and strict/lax strength,
//! non-concrete subjects, and the candidate-key frontier. Ported from the Python
//! `tests/test_semantic_key_null_policy.py`, whose subject (`pietto._project`) the native
//! wheel removes.

use crate::common;

use std::collections::BTreeSet;
use std::sync::Arc;

use pietto_ast::ast_nodes::Ast;
use pietto_project_core::_project::model::{ProjectRowFieldNullability, ProjectSymbolKind};
use pietto_project_core::_project::project_row_keys::*;

const A: &str = "from \"b.pietto\" import shape RemoteRow as ImportedRow
shape UserRow:
    id: Int
    tenant_id: Int | None
    bare_id: Int
    alt_id: Int
    id_key = unique(id)
    id_key_again = unique(id)
    alt_key = unique(alt_id)
    tenant_key = unique(tenant_id)
    tenant_id_key = unique(tenant_id, id)
    strict_composite = unique(alt_id, id)
    bare_key = unique(bare_id)
    missing_key = unique(missing)
    repeated_key = unique(id, id)
    collision = unique(id)
    collision = index(id)
source users_one: UserRow = postgres.table(\"users_one\")
source users_two: UserRow = postgres.table(\"users_two\")
source imported_rows: ImportedRow = postgres.table(\"imported\")
source missing_rows: MissingShape = postgres.table(\"missing\")
shape BrokenRow:
    broken_id: MissingType
    broken_key = unique(broken_id)
source broken_rows: BrokenRow = postgres.table(\"broken\")
shape AmbiguousRow:
    id: Int
shape AmbiguousRow:
    id: Int
source ambiguous_rows: AmbiguousRow = postgres.table(\"ambiguous\")
table projected_users:
    from users_one
    select:
        id
        tenant_id
";

const B: &str = "shape RemoteRow:
    remote_id: Int
    remote_key = unique(remote_id)
export shape RemoteRow
";

fn row_keys(name: &str) -> (Ast, Arc<ProjectRowKeySet>) {
    let project = common::Project::new(
        &format!("row_keys_{name}"),
        2,
        &[("a.pietto", A), ("b.pietto", B)],
    );
    let keys = build_project_row_keys(&project.ast, &project.result).expect("bind row keys");
    (project.ast, keys)
}

fn unique_name<'a>(ast: &'a Ast, declaration: &ProjectUniqueDeclarationOccurrence) -> &'a str {
    &ast.get(declaration.unique).name
}

fn evidence_source(evidence: &ProjectRowUniquenessEvidence) -> &str {
    &evidence.identity.source.identity.declared_name
}

fn subject_source(subject: &ProjectRowUniquenessSubject) -> String {
    _subject_source(subject).identity.declared_name.clone()
}

fn evidence(
    ast: &Ast,
    keys: &ProjectRowKeySet,
    source: &str,
    unique: &str,
) -> Vec<Arc<ProjectRowUniquenessEvidence>> {
    keys.evidence()
        .into_iter()
        .filter(|e| evidence_source(e) == source && unique_name(ast, &e.declaration) == unique)
        .collect()
}

#[test]
fn declaration_and_source_application_identities_remain_distinct() {
    let (ast, keys) = row_keys("identities");
    let declarations: Vec<_> = keys
        .declarations
        .iter()
        .filter(|d| unique_name(&ast, d) == "id_key")
        .collect();
    let [declaration] = declarations.as_slice() else {
        panic!("one id_key declaration")
    };
    assert!(declaration.diagnostics.is_empty());
    assert_eq!(declaration.identity.shape_item_position, 4);

    let applications: Vec<_> = keys
        .evidence()
        .into_iter()
        .filter(|e| Arc::ptr_eq(&e.declaration, declaration))
        .collect();
    let [one, two] = applications.as_slice() else {
        panic!("two applications")
    };
    assert_eq!(
        (evidence_source(one), evidence_source(two)),
        ("users_one", "users_two")
    );
    assert_eq!(one.identity.declaration, two.identity.declaration);
    assert_ne!(one.identity.source, two.identity.source);
    assert_ne!(one.scope.owner, two.scope.owner);

    let applications = evidence(&ast, &keys, "imported_rows", "remote_key");
    let [imported] = applications.as_slice() else {
        panic!("one imported application")
    };
    let module = |path: &pyvalue::PyStr| path.as_str().expect("utf-8").to_owned();
    assert_eq!(
        module(&imported.declaration.shape_occurrence.identity.module_path),
        "b.pietto"
    );
    assert_eq!(
        module(&imported.identity.source.identity.module_path),
        "a.pietto"
    );
    assert!(
        imported
            .source_shape_resolution
            .target_symbol
            .imported_binding
            .is_some()
    );
    let origin = &imported.determinants[0].source_origin;
    assert_eq!(
        module(&origin.shape_field.owner.identity.module_path),
        "b.pietto"
    );
    assert_eq!(
        module(&origin.source_field.owner.identity.module_path),
        "a.pietto"
    );
}

#[test]
fn null_policy_strength_trust_and_enforcement_are_exact() {
    let (ast, keys) = row_keys("strength");
    let one = |unique| evidence(&ast, &keys, "users_one", unique)[0].clone();
    let (strict, nullable, bare) = (one("id_key"), one("tenant_key"), one("bare_key"));
    assert_eq!(strict.null_policy, ProjectUniqueNullPolicy::NullsDistinct);
    assert_eq!(strict.strength, ProjectRowUniquenessStrength::Strict);
    assert_eq!(nullable.strength, ProjectRowUniquenessStrength::Lax);
    // A bare declared type is never None, so its key is as strict as `id_key`.
    assert_eq!(bare.strength, ProjectRowUniquenessStrength::Strict);
    let nullability =
        |e: &ProjectRowUniquenessEvidence| e.determinants[0].semantic_field.nullability;
    assert_eq!(nullability(&strict), ProjectRowFieldNullability::NonNull);
    assert_eq!(nullability(&nullable), ProjectRowFieldNullability::Nullable);
    assert_eq!(nullability(&bare), ProjectRowFieldNullability::NonNull);
    assert!(keys.evidence().iter().all(|e| {
        e.origin == ProjectConstraintEvidenceOrigin::AuthoredContract
            && e.trust == ProjectConstraintEvidenceTrust::Trusted
            && e.enforcement == ProjectConstraintEnforcementPosture::ModelContract
    }));
}

#[test]
fn invalid_unique_and_unavailable_sources_retain_non_concrete_subjects() {
    let (ast, keys) = row_keys("non_concrete");
    let invalid_names = ["missing_key", "repeated_key", "collision"];
    let invalid: Vec<_> = keys
        .declarations
        .iter()
        .filter(|d| invalid_names.contains(&unique_name(&ast, d)))
        .collect();
    assert_eq!(invalid.len(), 3);
    assert!(invalid.iter().all(|d| !d.diagnostics.is_empty()));
    let codes: BTreeSet<&str> = invalid
        .iter()
        .flat_map(|d| d.diagnostics.iter().map(|x| x.code.as_str()))
        .collect();
    assert_eq!(
        codes,
        BTreeSet::from(["PIE-S2501", "PIE-S2502", "PIE-S2503"])
    );
    // Each declaration diagnostic is one the shape-structure check reported.
    assert!(
        invalid
            .iter()
            .flat_map(|d| &d.diagnostics)
            .all(|x| { keys.shape_diagnostics.iter().any(|shape| shape == x) })
    );
    assert!(
        !keys
            .evidence()
            .iter()
            .any(|e| invalid_names.contains(&unique_name(&ast, &e.declaration)))
    );
    let non_concrete = keys.non_concrete();
    assert_eq!(
        non_concrete
            .iter()
            .filter(|s| s.reason == ProjectRowKeyFailureReason::InvalidUniqueDeclaration)
            .count(),
        6
    );
    let only = |name: &str| {
        let found: Vec<_> = non_concrete
            .iter()
            .filter(|s| s.source.identity.declared_name == name)
            .collect();
        assert_eq!(found.len(), 1, "{name}");
        (*found[0]).clone()
    };
    let missing = only("missing_rows");
    assert!(missing.identity.is_none());
    assert_eq!(
        (missing.reason, missing.state),
        (
            ProjectRowKeyFailureReason::UnresolvedSourceShape,
            ProjectRowKeyConstructionState::Unknown
        )
    );
    let ambiguous = only("ambiguous_rows");
    assert_eq!(
        (ambiguous.reason, ambiguous.state),
        (
            ProjectRowKeyFailureReason::AmbiguousSourceShape,
            ProjectRowKeyConstructionState::Ambiguous
        )
    );
    let broken = only("broken_rows");
    assert_eq!(
        (broken.reason, broken.state),
        (
            ProjectRowKeyFailureReason::UnknownSourceRow,
            ProjectRowKeyConstructionState::Unknown
        )
    );
    assert!(!evidence(&ast, &keys, "users_one", "id_key").is_empty());
    assert!(!evidence(&ast, &keys, "users_two", "alt_key").is_empty());
}

#[test]
fn candidate_frontier_is_complete_non_dominated_and_support_preserving() {
    use ProjectRowUniquenessStrength::{Lax, Strict};
    let (ast, keys) = row_keys("frontier");
    let users_one: Vec<_> = keys
        .candidate_keys
        .iter()
        .filter(|c| c.identity.owner.identity.declared_name == "users_one")
        .collect();
    let names = |c: &ProjectCandidateKeyFact| -> Vec<String> {
        c.identity
            .determinants
            .iter()
            .map(|f| f.name.clone())
            .collect()
    };
    let observed: Vec<_> = users_one
        .iter()
        .map(|c| {
            (
                names(c),
                c.identity.strength,
                c.supports
                    .iter()
                    .map(|s| unique_name(&ast, &s.declaration).to_owned())
                    .collect::<Vec<_>>(),
            )
        })
        .collect();
    let row = |fields: &[&str], strength, supports: &[&str]| {
        (
            fields.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>(),
            strength,
            supports.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>(),
        )
    };
    assert_eq!(
        observed,
        vec![
            row(&["id"], Strict, &["id_key", "id_key_again"]),
            row(&["alt_id"], Strict, &["alt_key"]),
            row(&["tenant_id"], Lax, &["tenant_key"]),
            row(&["bare_id"], Strict, &["bare_key"]),
        ]
    );
    assert!(
        keys.candidate_keys
            .iter()
            .all(|c| !c.identity.determinants.is_empty())
    );

    let id = users_one[0].identity.determinants[0].clone();
    let alt = users_one[1].identity.determinants[0].clone();
    let just_id = BTreeSet::from([id.clone()]);
    let both = BTreeSet::from([id, alt]);
    assert!(_dominates(&just_id, Strict, &both, Strict));
    assert!(_dominates(&just_id, Strict, &both, Lax));
    assert!(_dominates(&just_id, Lax, &both, Lax));
    assert!(!_dominates(&just_id, Lax, &both, Strict));

    let composite = evidence(&ast, &keys, "users_one", "tenant_id_key")[0].clone();
    let authored: Vec<_> = composite
        .determinants
        .iter()
        .map(|d| ast.get(d.field_def).name.clone())
        .collect();
    assert_eq!(authored, ["tenant_id", "id"]);
    let normalized: Vec<_> = _normalized_determinants(&composite)
        .expect("ordered determinants")
        .iter()
        .map(|f| f.name.clone())
        .collect();
    assert_eq!(normalized, ["id", "tenant_id"]);
}

#[test]
fn shape_unique_does_not_transfer_to_table_or_query_outputs() {
    let (_, keys) = row_keys("no_transfer");
    assert!(
        !keys
            .subjects
            .iter()
            .any(|s| subject_source(s) == "projected_users")
    );
    assert!(
        keys.evidence()
            .iter()
            .all(|e| e.identity.source.identity.declaration_kind == ProjectSymbolKind::Source)
    );
    assert!(
        keys.candidate_keys
            .iter()
            .all(|c| c.identity.owner.identity.declaration_kind == ProjectSymbolKind::Source)
    );
}

#[test]
fn row_key_construction_is_deterministic() {
    let observe = |name| {
        let (_, keys) = row_keys(name);
        (
            keys.declarations
                .iter()
                .map(|d| d.identity.clone())
                .collect::<Vec<_>>(),
            keys.subjects
                .iter()
                .map(|s| (s.identity().cloned(), subject_source(s)))
                .collect::<Vec<_>>(),
            keys.candidate_keys
                .iter()
                .map(|c| c.identity.clone())
                .collect::<Vec<_>>(),
        )
    };
    let (first, second) = (observe("determinism_a"), observe("determinism_b"));
    assert_eq!(first.0, second.0);
    assert_eq!(first.2, second.2);
    assert_eq!(first.1, second.1);
}
