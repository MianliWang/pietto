//! `tests/test_project_explain_target_matrix.py`: the Project Explain requirement-target matrix
//! projection (Slice 4) over the exact Slice 6/8 capability inspection authority.

use std::sync::Arc;

use pietto_capability::_project::capability_inspection::{
    _CapabilityInspectionAuthority, CapabilityInspection, CapabilityInspectionFactSet,
};
use pietto_explain::_project_explain::compatibility_matrix_projection::{
    _project_empty_requirement_target_matrix, _project_requirement_target_matrix,
    ProjectExplainAvailabilityOccurrence, ProjectExplainAvailabilityOwnerKind,
    ProjectExplainCapabilityProfile, ProjectExplainCapabilitySupport,
    ProjectExplainCheckedEvidence, ProjectExplainCheckedStatus, ProjectExplainEvaluatedTarget,
    ProjectExplainEvaluationState, ProjectExplainLookupSummary, ProjectExplainLookupVariant,
    ProjectExplainMatrixBlocker, ProjectExplainMatrixBlockerKind, ProjectExplainMatrixCell,
    ProjectExplainMatrixRow, ProjectExplainPackageTargetEvaluation, ProjectExplainProfileKind,
    ProjectExplainProfileTargetKind, ProjectExplainRequirementTargetMatrix,
};
use pietto_explain::_project_explain::model::{
    ProjectExplainEvidencePosture, ProjectExplainLogicalPath, ProjectExplainLogicalPathKind,
};
use pietto_semantic::semantic::capability_facts::CapabilityDomain;
use pyvalue::PyError;

use crate::forge::{assert_py_err, replace};
use crate::forge_l5fp_pkg2::capability;
use crate::forge_l5fp_pkg2::common::{self, Authority};

const SOURCE: &str = include_str!("../../src/_project_explain/compatibility_matrix_projection.rs");

fn matrix(authority: &Authority) -> Result<Arc<ProjectExplainRequirementTargetMatrix>, PyError> {
    _project_requirement_target_matrix(
        &authority.projection,
        &authority.package_facts,
        &authority.capability_facts,
    )
}

/// `object.__setattr__` somewhere inside one package's inspection: the inspection is changed in
/// place, so the fact set and its authority keep naming the same (forged) inspection.
fn grafted(
    facts: &Arc<CapabilityInspectionFactSet>,
    forge: impl FnOnce(&mut CapabilityInspection),
) -> Arc<CapabilityInspectionFactSet> {
    let mut inspection = (*facts.inspection).clone();
    forge(&mut inspection);
    let inspection = Arc::new(inspection);
    Arc::new(CapabilityInspectionFactSet {
        inspection: Arc::clone(&inspection),
        canonical_bytes: Arc::clone(&facts.canonical_bytes),
        authority: Arc::new(_CapabilityInspectionAuthority {
            inspection,
            ..(*facts.authority).clone()
        }),
    })
}

fn with_facts(
    authority: &Authority,
    position: usize,
    facts: Arc<CapabilityInspectionFactSet>,
) -> Authority {
    let mut capability_facts = authority.capability_facts.clone();
    capability_facts[position] = facts;
    Authority {
        projection: Arc::clone(&authority.projection),
        package_facts: Arc::clone(&authority.package_facts),
        capability_facts,
    }
}

/// `MemberName` -> `MEMBER_NAME`.
fn screaming(member: impl std::fmt::Debug) -> String {
    let mut name = String::new();
    for (index, character) in format!("{member:?}").chars().enumerate() {
        if character.is_uppercase() && index > 0 {
            name.push('_');
        }
        name.push(character.to_ascii_uppercase());
    }
    name
}

/// `(member.name, member.value)` pairs.
type Members = Vec<(String, &'static str)>;

macro_rules! members {
    ($enumeration:ty) => {
        <$enumeration>::ALL
            .iter()
            .map(|member| (screaming(member), member.value()))
            .collect::<Vec<_>>()
    };
}

/// tests/test_project_explain_target_matrix.py::test_exact_vocabularies_fields_immutability_and_private_surface
///
/// Member names and values: `ALL` in declaration order. Field names and their order: the
/// exhaustive patterns below (a renamed, added or dropped field does not compile). Frozen,
/// slotted, keyword-only and the `replace(profile_release=1)` / `requirement_position=True` /
/// `cells=[]` `TypeError`s are type-enforced (INDEX Q1): values are built by field name, shared
/// as `Arc<T>` (no `&mut`), `profile_release` is `String`, `requirement_position` is `i64` and
/// `cells` is `Vec<Arc<ProjectExplainMatrixCell>>`. No public surface: the Rust crates export no
/// Python names; `pietto-semantic` sits below `pietto-explain` and cannot name these types.
#[test]
fn test_exact_vocabularies_fields_immutability_and_private_surface() {
    let expected: [(Members, &[(&str, &str)]); 8] = [
        (
            members!(ProjectExplainEvaluationState),
            &[
                ("UNDECLARED", "undeclared"),
                ("BLOCKED", "blocked"),
                ("CHECKED", "checked"),
            ],
        ),
        (
            members!(ProjectExplainCheckedStatus),
            &[
                ("SATISFIED", "satisfied"),
                ("UNSUPPORTED", "unsupported"),
                ("ABSENT", "absent"),
                ("UNKNOWN", "unknown"),
                ("CONFLICT", "conflict"),
            ],
        ),
        (
            members!(ProjectExplainProfileKind),
            &[("BASE", "base"), ("OVERLAY", "overlay")],
        ),
        (
            members!(ProjectExplainProfileTargetKind),
            &[("DATABASE", "database"), ("EXTENSION", "extension")],
        ),
        (
            members!(ProjectExplainAvailabilityOwnerKind),
            &[("COMPILER", "compiler"), ("PROJECT", "project")],
        ),
        (
            members!(ProjectExplainMatrixBlockerKind),
            &[
                (
                    "PROFILE_NOT_DECLARED_AVAILABLE",
                    "profile_not_declared_available",
                ),
                ("PROFILE_AUTHORITY_MISMATCH", "profile_authority_mismatch"),
            ],
        ),
        (
            members!(ProjectExplainLookupVariant),
            &[
                ("FOUND", "found"),
                ("ABSENT", "absent"),
                ("UNKNOWN", "unknown"),
                ("CONFLICT", "conflict"),
            ],
        ),
        (
            members!(ProjectExplainCapabilitySupport),
            &[
                ("SUPPORTED", "supported"),
                ("EXPLICITLY_UNSUPPORTED", "explicitly_unsupported"),
            ],
        ),
    ];
    for (actual, expected) in expected {
        let expected: Vec<(String, &str)> = expected
            .iter()
            .map(|(name, value)| ((*name).to_owned(), *value))
            .collect();
        assert_eq!(actual, expected);
    }

    let profile = common::simple_profile("base", ProjectExplainProfileKind::Base);
    let ProjectExplainCapabilityProfile {
        namespace: _,
        name: _,
        profile_release: _,
        kind: _,
        target_kind: _,
        database_family: _,
        target_release: _,
        extension_identity: _,
        extension_release: _,
    } = &profile;
    let authority = common::five_status_authority("vocabularies");
    let matrix = matrix(&authority).unwrap();
    let ProjectExplainRequirementTargetMatrix {
        targets,
        package_target_evaluations,
        rows,
    } = &*matrix;
    let ProjectExplainEvaluatedTarget {
        position: _,
        database_family: _,
        database_release: _,
        base_profile: _,
        supplied_overlays: _,
        dependency_order: _,
    } = &*targets[0];
    let ProjectExplainPackageTargetEvaluation {
        package_position: _,
        target_position: _,
        state: _,
        evidence_posture: _,
        availability,
        blockers: _,
    } = &*package_target_evaluations[0];
    let ProjectExplainAvailabilityOccurrence {
        owner_kind: _,
        owner_position: _,
        project_path: _,
        profile: _,
    } = &*availability[0];
    let ProjectExplainMatrixRow {
        requirement_position: _,
        cells,
    } = &*rows[0];
    let ProjectExplainMatrixCell {
        target_position: _,
        state: _,
        checked_status: _,
        evidence_posture: _,
        checked_evidence,
    } = &*cells[0];
    let ProjectExplainCheckedEvidence {
        target_lookup,
        provider_domain_complete: _,
        provider_unknown_reason: _,
        provider_lookup: _,
    } = &**checked_evidence.as_ref().unwrap();
    let ProjectExplainLookupSummary {
        variant: _,
        reason: _,
        supports: _,
    } = &**target_lookup;
    let blocker = ProjectExplainMatrixBlocker {
        kind: ProjectExplainMatrixBlockerKind::ProfileNotDeclaredAvailable,
        selected_profile: Arc::new(profile),
        bucket_profile: None,
        bucket_occurrences: Vec::new(),
    };
    blocker.__post_init__().unwrap();
    let ProjectExplainMatrixBlocker {
        kind: _,
        selected_profile: _,
        bucket_profile: _,
        bucket_occurrences: _,
    } = &blocker;
}

fn cell(
    state: ProjectExplainEvaluationState,
    checked_status: Option<ProjectExplainCheckedStatus>,
    evidence_posture: ProjectExplainEvidencePosture,
    checked_evidence: Option<Arc<ProjectExplainCheckedEvidence>>,
) -> Result<ProjectExplainMatrixCell, PyError> {
    let cell = ProjectExplainMatrixCell {
        target_position: 0,
        state,
        checked_status,
        evidence_posture,
        checked_evidence,
    };
    cell.__post_init__().map(|()| cell)
}

/// tests/test_project_explain_target_matrix.py::test_checked_status_algebra_and_posture_are_exact
#[test]
fn test_checked_status_algebra_and_posture_are_exact() {
    use ProjectExplainCheckedStatus as S;
    use ProjectExplainEvidencePosture as P;
    for (status, posture) in [
        (S::Satisfied, P::DeterministicDerivation),
        (S::Unsupported, P::DeterministicDerivation),
        (S::Absent, P::DeterministicDerivation),
        (S::Unknown, P::Unavailable),
        (S::Conflict, P::Conflicting),
    ] {
        let checked = cell(
            ProjectExplainEvaluationState::Checked,
            Some(status),
            posture,
            Some(common::evidence_for(status)),
        )
        .unwrap();
        assert_eq!(checked.checked_status, Some(status));
        assert_py_err!(
            replace!(checked, evidence_posture = P::SourceFact),
            ValueError,
            "posture"
        );
        let (other_status, other_posture) = if status == S::Unknown {
            (S::Satisfied, P::DeterministicDerivation)
        } else {
            (S::Unknown, P::Unavailable)
        };
        assert_py_err!(
            replace!(
                checked,
                checked_status = Some(other_status),
                evidence_posture = other_posture,
            ),
            ValueError,
            "disagrees"
        );
    }
}

/// tests/test_project_explain_target_matrix.py::test_state_status_separation_and_malformed_evidence_fail_closed
///
/// `replace(evidence, provider_domain_complete=1)` (`TypeError`, "exact bool") is type-enforced
/// (INDEX Q1): `ProjectExplainCheckedEvidence::provider_domain_complete` is `bool`.
#[test]
fn test_state_status_separation_and_malformed_evidence_fail_closed() {
    use ProjectExplainCapabilitySupport::Supported;
    use ProjectExplainEvaluationState as State;
    assert_py_err!(
        cell(
            State::Undeclared,
            None,
            ProjectExplainEvidencePosture::Unavailable,
            None
        ),
        ValueError,
        "UNDECLARED"
    );
    let blocked = cell(
        State::Blocked,
        None,
        ProjectExplainEvidencePosture::Unavailable,
        None,
    )
    .unwrap();
    assert_py_err!(
        replace!(
            blocked,
            checked_status = Some(ProjectExplainCheckedStatus::Unknown),
            checked_evidence = Some(common::evidence_for(ProjectExplainCheckedStatus::Unknown)),
        ),
        ValueError,
        "forbid"
    );
    let summary = |variant, reason: &str, supports| {
        let summary = ProjectExplainLookupSummary {
            variant,
            reason: Some(reason.to_owned()),
            supports,
        };
        summary.__post_init__().map(|()| summary)
    };
    assert_py_err!(
        summary(
            ProjectExplainLookupVariant::Found,
            "not_evidenced",
            vec![Supported]
        ),
        ValueError,
        "FOUND"
    );
    assert_py_err!(
        summary(
            ProjectExplainLookupVariant::Absent,
            "not_evidenced",
            Vec::new()
        ),
        ValueError,
        "ABSENT"
    );
    assert_py_err!(
        summary(
            ProjectExplainLookupVariant::Conflict,
            "conflicting_evidence",
            vec![Supported]
        ),
        ValueError,
        "CONFLICT"
    );
    let profile = Arc::new(common::simple_profile(
        "base",
        ProjectExplainProfileKind::Base,
    ));
    let occurrence = ProjectExplainAvailabilityOccurrence {
        owner_kind: ProjectExplainAvailabilityOwnerKind::Compiler,
        owner_position: 0,
        project_path: None,
        profile: Arc::clone(&profile),
    };
    occurrence.__post_init__().unwrap();
    let blocker = |kind, bucket_profile, bucket_occurrences| {
        let blocker = ProjectExplainMatrixBlocker {
            kind,
            selected_profile: Arc::clone(&profile),
            bucket_profile,
            bucket_occurrences,
        };
        blocker.__post_init__().map(|()| blocker)
    };
    assert_py_err!(
        blocker(
            ProjectExplainMatrixBlockerKind::ProfileNotDeclaredAvailable,
            Some(Arc::clone(&profile)),
            vec![Arc::new(occurrence)],
        ),
        ValueError,
        "forbid bucket"
    );
    assert_py_err!(
        blocker(
            ProjectExplainMatrixBlockerKind::ProfileAuthorityMismatch,
            None,
            Vec::new()
        ),
        ValueError,
        "require bucket"
    );
}

/// tests/test_project_explain_target_matrix.py::test_target_order_profile_order_availability_and_multiplicity_are_exact
#[test]
fn test_target_order_profile_order_availability_and_multiplicity_are_exact() {
    use pietto_capability::_project::capability_availability::{
        DeclaredCapabilityProfileAvailabilityResult as Result_,
        build_declared_capability_profile_availability,
    };
    let context = |position| {
        let base = common::base("z-base", "base release", "17", &[]);
        let parent = common::overlay("parent", &base.profile, "17", &[]);
        let child = common::overlay("child", &parent.profile, "17", &[]);
        let composition = capability::success(&base, &[Arc::clone(&child), Arc::clone(&parent)]);
        let availability = build_declared_capability_profile_availability(
            &capability::compiler_ledger(&[&base]),
            Some(&capability::project_ledger(
                &capability::project_root("logical/project"),
                &[&parent, &child],
            )),
        );
        let Result_::DeclaredCapabilityProfileAvailabilityReady(availability) = availability else {
            panic!("expected ready availability, got {availability:?}");
        };
        capability::context(position, &composition, Some(&availability))
    };
    let (first, second) = (context(0), context(1));
    let authority = common::authority(
        "target-order",
        &[None, Some(common::requirements("root", "empty", &[]))],
        &[first, second],
    );
    let matrix = matrix(&authority).unwrap();

    assert_eq!(
        matrix
            .targets
            .iter()
            .map(|target| target.position)
            .collect::<Vec<_>>(),
        [0, 1]
    );
    assert_eq!(
        matrix.targets[0].base_profile,
        matrix.targets[1].base_profile
    );
    let names = |profiles: &[Arc<ProjectExplainCapabilityProfile>]| {
        profiles
            .iter()
            .map(|profile| profile.name.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        names(&matrix.targets[0].supplied_overlays),
        ["child", "parent"]
    );
    assert_eq!(
        names(&matrix.targets[0].dependency_order),
        ["z-base", "parent", "child"]
    );
    let availability = &matrix.package_target_evaluations[0].availability;
    assert_eq!(
        availability
            .iter()
            .map(|occurrence| (occurrence.owner_kind, occurrence.owner_position))
            .collect::<Vec<_>>(),
        [
            (ProjectExplainAvailabilityOwnerKind::Compiler, 0),
            (ProjectExplainAvailabilityOwnerKind::Project, 0),
            (ProjectExplainAvailabilityOwnerKind::Project, 1),
        ]
    );
    let logical = Arc::new(ProjectExplainLogicalPath {
        kind: ProjectExplainLogicalPathKind::ProjectRelative,
        value: "logical/project".to_owned(),
    });
    assert_eq!(
        availability
            .iter()
            .map(|occurrence| occurrence.project_path.clone())
            .collect::<Vec<_>>(),
        [None, Some(Arc::clone(&logical)), Some(logical)]
    );
    use ProjectExplainEvaluationState::{Checked, Undeclared};
    assert_eq!(
        matrix
            .package_target_evaluations
            .iter()
            .map(|evaluation| evaluation.state)
            .collect::<Vec<_>>(),
        [Undeclared, Undeclared, Checked, Checked]
    );
    assert!(matrix.rows.is_empty());
}

/// tests/test_project_explain_target_matrix.py::test_blockers_and_declared_empty_remain_distinct_from_undeclared
#[test]
fn test_blockers_and_declared_empty_remain_distinct_from_undeclared() {
    let base = common::base("base", "profile release", "16", &[]);
    let overlay = common::overlay("overlay", &base.profile, "16", &[]);
    let composition = capability::success(&base, &[overlay]);
    let foreign_base = common::base("base", "profile release", "16", &[]);
    let blocked = capability::context(
        1,
        &composition,
        Some(&capability::availability(
            &composition,
            Some(&[&foreign_base][..]),
        )),
    );
    let checked = capability::context(0, &capability::composition(&[]), None);
    let authority = common::authority(
        "blockers",
        &[None, Some(common::requirements("root", "empty", &[]))],
        &[checked, blocked],
    );
    let matrix = matrix(&authority).unwrap();

    use ProjectExplainEvaluationState::{Blocked, Checked, Undeclared};
    assert_eq!(
        matrix
            .package_target_evaluations
            .iter()
            .map(|evaluation| evaluation.state)
            .collect::<Vec<_>>(),
        [Undeclared, Undeclared, Checked, Blocked]
    );
    let blocked = matrix.package_target_evaluations.last().unwrap();
    assert_eq!(
        blocked.evidence_posture,
        ProjectExplainEvidencePosture::Conflicting
    );
    assert_eq!(
        blocked
            .blockers
            .iter()
            .map(|blocker| blocker.kind)
            .collect::<Vec<_>>(),
        [
            ProjectExplainMatrixBlockerKind::ProfileAuthorityMismatch,
            ProjectExplainMatrixBlockerKind::ProfileNotDeclaredAvailable,
        ]
    );
    assert!(blocked.blockers[0].bucket_profile.is_some());
    assert_eq!(blocked.blockers[0].bucket_occurrences.len(), 1);
    assert!(blocked.blockers[1].bucket_profile.is_none());
    assert!(blocked.blockers[1].bucket_occurrences.is_empty());
    assert!(matrix.rows.is_empty());
}

/// tests/test_project_explain_target_matrix.py::test_empty_denominator_has_rows_without_synthetic_results
#[test]
fn test_empty_denominator_has_rows_without_synthetic_results() {
    let logical = |subject| {
        common::key(
            CapabilityDomain::LogicalType,
            subject,
            None,
            None,
            None,
            None,
        )
    };
    let requirements = common::requirements(
        "dependency",
        "requirements",
        &[logical("Int"), logical("Text")],
    );
    let context = capability::context(0, &capability::composition(&[]), None);
    let authority = common::authority("empty-denominator", &[Some(requirements), None], &[context]);
    let matrix = _project_empty_requirement_target_matrix(&authority.projection).unwrap();

    assert!(matrix.targets.is_empty());
    assert!(matrix.package_target_evaluations.is_empty());
    assert_eq!(
        matrix
            .rows
            .iter()
            .map(|row| row.requirement_position)
            .collect::<Vec<_>>(),
        [0, 1]
    );
    assert!(matrix.rows.iter().all(|row| row.cells.is_empty()));
}

/// tests/test_project_explain_target_matrix.py::test_common_context_identity_count_and_package_authority_fail_closed
#[test]
fn test_common_context_identity_count_and_package_authority_fail_closed() {
    use pietto_explain::_project_explain::package_requirement_projection::_project_package_requirement_provenance;
    let package_facts = common::simple_inspection("common-context");
    let packages = common::loaded(&package_facts);
    let first_context = capability::context(0, &capability::composition(&[]), None);
    let foreign_equal_context = capability::context(0, &capability::composition(&[]), None);
    let run = |capability_facts: Vec<Arc<CapabilityInspectionFactSet>>,
               projection_facts: Option<&[Arc<CapabilityInspectionFactSet>]>| {
        let projection = _project_package_requirement_provenance(
            &package_facts,
            projection_facts.unwrap_or(&capability_facts),
        )
        .unwrap();
        _project_requirement_target_matrix(&projection, &package_facts, &capability_facts)
    };
    let foreign = packages
        .iter()
        .zip([&first_context, &foreign_equal_context])
        .map(|(package, context)| common::inspect(package, None, &[Arc::clone(context)]))
        .collect();
    assert_py_err!(
        run(foreign, None),
        ValueError,
        "same exact target authority"
    );

    let shared = capability::context(0, &capability::composition(&[]), None);
    let extra = capability::context(1, &capability::composition(&[]), None);
    let mismatched = packages
        .iter()
        .enumerate()
        .map(|(position, package)| {
            let contexts = if position == 0 {
                vec![Arc::clone(&shared), Arc::clone(&extra)]
            } else {
                vec![Arc::clone(&shared)]
            };
            common::inspect(package, None, &contexts)
        })
        .collect();
    assert_py_err!(run(mismatched, None), ValueError, "same target count");

    let shared = [shared];
    let valid_facts = common::capability_facts(&package_facts, &[None, None], &shared);
    let foreign_facts = common::capability_facts(
        &package_facts,
        &[None, Some(common::requirements("root", "empty", &[]))],
        &shared,
    );
    assert_py_err!(
        run(valid_facts.clone(), Some(&foreign_facts)),
        ValueError,
        "same exact Slice 3 projection"
    );
    let valid_projection =
        _project_package_requirement_provenance(&package_facts, &valid_facts).unwrap();
    let reversed: Vec<_> = valid_facts.iter().rev().cloned().collect();
    assert_py_err!(
        _project_requirement_target_matrix(&valid_projection, &package_facts, &reversed),
        ValueError,
        "package authority order"
    );
}

/// tests/test_project_explain_target_matrix.py::test_private_cell_graft_and_public_internal_references_fail_closed
///
/// Python's `object.__setattr__` changes the inspection in place (and restores it): here each
/// forgery is a copy of the package's inspection with the one field changed, named by both the
/// fact set and its authority (`grafted`), and the original stays untouched.
#[test]
fn test_private_cell_graft_and_public_internal_references_fail_closed() {
    let authority = common::five_status_authority("private-cell");
    let foreign_context = capability::context(0, &capability::composition(&[]), None);
    let foreign_facts =
        common::capability_facts(&authority.package_facts, &[None, None], &[foreign_context]);

    let foreign_profile = Arc::clone(&foreign_facts[1].inspection.targets[0].base_profile);
    let forged = grafted(&authority.capability_facts[1], |inspection| {
        let mut target = (*inspection.targets[0]).clone();
        target.base_profile = foreign_profile;
        inspection.targets[0] = Arc::new(target);
    });
    assert_py_err!(
        matrix(&with_facts(&authority, 1, forged)),
        ValueError,
        "foreign inspected base profile"
    );

    let forge_cell = |forge: &dyn Fn(
        &mut pietto_capability::_project::capability_inspection::CapabilityInspectionCell,
    )| {
        grafted(&authority.capability_facts[0], |inspection| {
            let mut requirement = (*inspection.requirements[0]).clone();
            let mut cell = (*requirement.cells[0]).clone();
            forge(&mut cell);
            requirement.cells[0] = Arc::new(cell);
            inspection.requirements[0] = Arc::new(requirement);
        })
    };
    let incomplete = forge_cell(&|cell| {
        let mut check = (**cell.check.as_ref().unwrap()).clone();
        assert!(check.provider_domain_complete);
        check.provider_domain_complete = false;
        cell.check = Some(Arc::new(check));
    });
    assert_py_err!(
        matrix(&with_facts(&authority, 0, incomplete)),
        ValueError,
        "checked authority"
    );
    let unchecked = forge_cell(&|cell| cell.check = None);
    assert_py_err!(
        matrix(&with_facts(&authority, 0, unchecked)),
        ValueError,
        "foreign inspected check"
    );

    let matrix = matrix(&authority).unwrap();
    let first_row = replace!(*matrix.rows[0], cells = Vec::new()).unwrap();
    let mut rows = matrix.rows.clone();
    rows[0] = Arc::new(first_row);
    assert_py_err!(
        replace!(*matrix, rows = rows),
        ValueError,
        "one cell per target"
    );
    let reversed = matrix
        .package_target_evaluations
        .iter()
        .rev()
        .cloned()
        .collect();
    assert_py_err!(
        replace!(*matrix, package_target_evaluations = reversed),
        ValueError,
        "package by target order"
    );
    let moved = replace!(*matrix.rows[0], requirement_position = 1).unwrap();
    let mut rows = matrix.rows.clone();
    rows[0] = Arc::new(moved);
    assert_py_err!(
        replace!(*matrix, rows = rows),
        ValueError,
        "dense and ordered"
    );
}

/// tests/test_project_explain_target_matrix.py::test_output_is_detached_private_and_has_no_retained_later_surface
///
/// The walk over the output's types is type-enforced (INDEX Q1): every field of the matrix and
/// of each carrier below it is a `ProjectExplain*` type, an enum, `String`, `i64` or `bool`
/// (the exhaustive patterns of the vocabulary test name them), so no `CapabilityInspection*`,
/// matrix, profile, fact, lookup result or `Path` can be retained. The source scan is the
/// Python test's, on the Rust module, with Rust's spelling of the I/O and JSON imports.
#[test]
fn test_output_is_detached_private_and_has_no_retained_later_surface() {
    let authority = common::five_status_authority("detached");
    let matrix = matrix(&authority).unwrap();
    assert_eq!(matrix.rows.len(), 5);
    for forbidden in [
        "lookup_capability(",
        "check_package_capability_requirements(",
        "build_package_capability_checking_matrix(",
        "compose_capability_profiles(",
        "extension_catalog",
        "catalog_coordinate",
        "content_digest",
        "ProjectExplainPortability",
        "ProjectExplainPayload",
        "CrossSectionReference",
        "serde_json",
        "json",
        "serialize",
        "render_",
        "argparse",
        "std::path",
        "std::env",
        "std::fs",
        "open(",
        "std::net",
        "socket",
        "ProjectExplainCatalogCoordinate",
        "project_explain_to_json",
        "render_project_explain",
    ] {
        assert!(!SOURCE.contains(forbidden), "{forbidden}");
    }
}
