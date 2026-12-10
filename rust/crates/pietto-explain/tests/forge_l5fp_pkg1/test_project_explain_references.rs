use std::sync::Arc;

use pietto_explain::_project_explain::composition::{
    _reference_arity, _resolve_project_explain_reference, ProjectExplainArtifactReference,
    ProjectExplainArtifactReferenceKind as K, ProjectExplainPayload,
    ProjectExplainRequirementExplanation, ProjectExplainRequirementTargetExplanation,
};
use pietto_explain::_project_explain::extension_catalog_evidence_projection::{
    ProjectExplainCatalogCompletenessClaimKind, ProjectExplainCatalogCompletenessState,
    ProjectExplainCatalogEntryFamily, ProjectExplainCatalogExposure,
    ProjectExplainCatalogMatchability, ProjectExplainCatalogUnmodeledReason,
    ProjectExplainExtensionCatalogCompletenessClaim,
    ProjectExplainExtensionCatalogCompletenessEvidence,
    ProjectExplainExtensionCatalogContextEvidence, ProjectExplainExtensionCatalogEntryEvidence,
    ProjectExplainExtensionCatalogEvidenceProjection,
};
use pietto_semantic::semantic::extension_catalog::ExtensionCatalogExposure;

use crate::forge::{assert_py_err, forged, replace, reversed, temp_dir, with_entry};
use crate::forge_l5fp_pkg1::catalog;
use crate::forge_l5fp_pkg1::common::{exact_fields, pairs, vocab};
use crate::forge_l5fp_pkg1::explain::{
    Sections, blocked_sections, empty_sections, extension_key, nonextension_sections,
    package_projection, provider_catalog, provider_context, requirements, scalar_entry, sections,
    selected_sections,
};

/// tests/test_project_explain_references.py::test_exact_reference_vocabulary_arities_models_and_private_surface
///
/// Type-enforced (Q1): frozen assignment, `__slots__`, keyword-only construction,
/// `positions=(True,)` (`Vec<i64>`) and `positions=[0]` (no tuple/list distinction in Rust);
/// the private surface is the `_project_explain` module path.
#[test]
fn test_exact_reference_vocabulary_arities_models_and_private_surface() {
    assert_eq!(
        pairs(&vocab(K::ALL, K::value)),
        [
            ("PACKAGE", "package"),
            ("REQUIREMENT", "requirement"),
            ("TARGET", "target"),
            ("PACKAGE_TARGET_EVALUATION", "package_target_evaluation"),
            ("MATRIX_CELL", "matrix_cell"),
            ("EXTENSION_CATALOG_CONTEXT", "extension_catalog_context"),
            ("EXTENSION_CATALOG", "extension_catalog"),
            ("EXTENSION_CATALOG_SOURCE", "extension_catalog_source"),
            (
                "EXTENSION_REQUIREMENT_EVIDENCE",
                "extension_requirement_evidence"
            ),
            ("REQUIREMENT_PORTABILITY", "requirement_portability"),
            ("PROJECT_PORTABILITY", "project_portability"),
        ]
    );
    assert_eq!(
        K::ALL
            .iter()
            .map(|&kind| _reference_arity(kind))
            .collect::<Vec<_>>(),
        [1, 1, 1, 2, 2, 2, 3, 4, 3, 1, 0]
    );
    exact_fields!(
        ProjectExplainArtifactReference { kind, positions },
        ProjectExplainRequirementTargetExplanation {
            target,
            evaluation,
            matrix_cell,
            extension_evidence,
            source_evidence,
        },
        ProjectExplainRequirementExplanation {
            request,
            declared_by,
            requested_by,
            targets,
            portability,
        },
        ProjectExplainPayload {
            package_requirements,
            compatibility,
            extension_catalog_evidence,
            portability,
            requirement_explanations,
        },
    );
    ProjectExplainArtifactReference {
        kind: K::Package,
        positions: vec![0],
    }
    .__post_init__()
    .unwrap();
}

/// tests/test_project_explain_references.py::test_reference_kind_rejects_wrong_arity
#[test]
fn test_reference_kind_rejects_wrong_arity() {
    for &kind in K::ALL {
        let positions = (0..=_reference_arity(kind) as i64).collect();
        assert_py_err!(
            ProjectExplainArtifactReference { kind, positions }.__post_init__(),
            ValueError,
            "arity"
        );
    }
}

fn resolve(
    payload: &ProjectExplainPayload,
    kind: K,
    positions: &[i64],
) -> Result<(), pyvalue::PyError> {
    let reference = ProjectExplainArtifactReference {
        kind,
        positions: positions.to_vec(),
    };
    _resolve_project_explain_reference(payload, &reference).map(|_| ())
}

fn compose(sections: &Sections) -> Result<Arc<ProjectExplainPayload>, pyvalue::PyError> {
    sections.payload()
}

/// tests/test_project_explain_references.py::test_resolver_rejects_out_of_range_coordinates
#[test]
fn test_resolver_rejects_out_of_range_coordinates() {
    let payload = selected_sections(&temp_dir("references-range"), 1, "selected")
        .payload()
        .unwrap();
    let cases: [(K, &[i64]); 12] = [
        (K::Package, &[99]),
        (K::Requirement, &[99]),
        (K::Target, &[99]),
        (K::PackageTargetEvaluation, &[99, 0]),
        (K::PackageTargetEvaluation, &[0, 99]),
        (K::MatrixCell, &[99, 0]),
        (K::MatrixCell, &[0, 99]),
        (K::ExtensionCatalogContext, &[99, 0]),
        (K::ExtensionCatalog, &[0, 0, 99]),
        (K::ExtensionCatalogSource, &[0, 0, 0, 99]),
        (K::ExtensionRequirementEvidence, &[0, 0, 99]),
        (K::RequirementPortability, &[99]),
    ];
    for (kind, positions) in cases {
        assert_py_err!(resolve(&payload, kind, positions), ValueError);
    }
}

/// tests/test_project_explain_references.py::test_resolver_rejects_missing_and_duplicate_context_or_evidence
#[test]
fn test_resolver_rejects_missing_and_duplicate_context_or_evidence() {
    let root = temp_dir("references-missing");
    let missing = nonextension_sections(&root.join("missing"), "nonextension")
        .payload()
        .unwrap();
    assert_py_err!(
        resolve(&missing, K::ExtensionCatalogContext, &[0, 0]),
        ValueError,
        "one exact context"
    );

    let payload = selected_sections(&root.join("selected"), 1, "selected")
        .payload()
        .unwrap();
    let projection = &payload.extension_catalog_evidence;
    let with_contexts = |contexts| {
        forged!(
            *payload,
            extension_catalog_evidence = Arc::new(forged!(**projection, contexts = contexts))
        )
    };
    let duplicated = with_contexts(dup_first_front(&projection.contexts));
    assert_py_err!(
        resolve(&duplicated, K::ExtensionCatalogContext, &[0, 0]),
        ValueError,
        "one exact context"
    );
    let emptied = with_contexts(with_entry(&projection.contexts, 0, |context| {
        Arc::new(forged!(**context, requirements = Vec::new()))
    }));
    assert_py_err!(
        resolve(&emptied, K::ExtensionRequirementEvidence, &[0, 0, 0]),
        ValueError,
        "one exact evidence"
    );
}

/// `(items[0], *items)`.
fn dup_first_front<T: Clone>(items: &[T]) -> Vec<T> {
    std::iter::once(items[0].clone())
        .chain(items.iter().cloned())
        .collect()
}

/// tests/test_project_explain_references.py::test_source_reference_dedup_uses_catalog_then_occurrence_order_only
#[test]
fn test_source_reference_dedup_uses_catalog_then_occurrence_order_only() {
    let catalog = provider_catalog(
        &[scalar_entry(
            &[0, 2],
            "text",
            ExtensionCatalogExposure::DirectSqlSurface,
        )],
        3,
    );
    let requirements = requirements("consumer", "sources", &[extension_key("sources")]);
    let context = provider_context(
        &requirements,
        &[(
            0,
            Arc::clone(&catalog.exact_entry_groups[0].scope),
            catalog::selection(&catalog),
        )],
    );
    let mut sections = sections(
        &temp_dir("references-sources"),
        &[Some(context)],
        &requirements,
        &[],
    );
    let first_context = &sections.evidence.contexts[0];
    let blocker = ProjectExplainExtensionCatalogEntryEvidence {
        entry_position: 0,
        entry_family: ProjectExplainCatalogEntryFamily::ScalarFunction,
        matchability: ProjectExplainCatalogMatchability::CatalogedUnmodeled,
        exposure: ProjectExplainCatalogExposure::DirectSqlSurface,
        unmodeled_reasons: vec![ProjectExplainCatalogUnmodeledReason::UnsupportedTypeForm],
        source_positions: vec![0],
    };
    blocker.__post_init__().unwrap();
    let claim = ProjectExplainExtensionCatalogCompletenessClaim {
        position: 0,
        kind: ProjectExplainCatalogCompletenessClaimKind::Complete,
        source_positions: vec![1, 2],
    };
    claim.__post_init__().unwrap();
    let completeness = ProjectExplainExtensionCatalogCompletenessEvidence {
        position: 0,
        state: ProjectExplainCatalogCompletenessState::Complete,
        claims: vec![Arc::new(claim)],
    };
    completeness.__post_init__().unwrap();
    let enriched_requirement = replace!(
        *first_context.requirements[0],
        unmodeled_blockers = vec![Arc::new(blocker)],
        completeness = Some(Arc::new(completeness)),
    )
    .unwrap();
    let enriched_context = replace!(
        **first_context,
        requirements = vec![Arc::new(enriched_requirement)]
    )
    .unwrap();
    let contexts = with_entry(&sections.evidence.contexts, 0, |_| {
        Arc::new(enriched_context.clone())
    });
    sections.evidence = Arc::new(replace!(*sections.evidence, contexts = contexts).unwrap());

    let payload = compose(&sections).unwrap();
    let first_context = &payload.extension_catalog_evidence.contexts[0];
    let first_target = &payload.requirement_explanations[0].targets[0];
    let sources: Vec<&[i64]> = first_target
        .source_evidence
        .iter()
        .map(|reference| reference.positions.as_slice())
        .collect();
    assert_eq!(sources, [[0, 0, 0, 0], [0, 0, 0, 1], [0, 0, 0, 2]]);
    assert_eq!(first_context.catalogs[0].source_occurrences.len(), 3);
    assert!(Arc::ptr_eq(first_context, &sections.evidence.contexts[0]));
    let positions: Vec<i64> = first_context.catalogs[0]
        .source_occurrences
        .iter()
        .map(|source| source.position)
        .collect();
    assert_eq!(positions, [0, 1, 2]);
}

/// tests/test_project_explain_references.py::test_cross_section_root_and_portability_mismatches_fail_closed
///
/// Type-enforced (Q1): `object()` as any of the four sections (`&Arc<...>` parameters).
#[test]
fn test_cross_section_root_and_portability_mismatches_fail_closed() {
    let root = temp_dir("references-cross");
    let sections = selected_sections(&root.join("selected"), 1, "selected");
    let empty_package = Sections {
        package: package_projection(&root.join("empty-package"), 0),
        ..sections.clone()
    };
    assert_py_err!(compose(&empty_package), ValueError, "one matrix row");
    let empty_portability = Sections {
        portability: empty_sections(&root.join("empty-portability")).portability,
        ..sections.clone()
    };
    assert_py_err!(compose(&empty_portability), ValueError, "canonical Slice 6");
    let moved = Sections {
        portability: Arc::new(forged!(
            *sections.portability,
            requirements = with_entry(&sections.portability.requirements, 0, |requirement| {
                Arc::new(forged!(**requirement, requirement_position = 99))
            })
        )),
        ..sections.clone()
    };
    assert_py_err!(compose(&moved), ValueError, "canonical Slice 6");
}

/// tests/test_project_explain_references.py::test_missing_or_extra_extension_evidence_fails_closed
#[test]
fn test_missing_or_extra_extension_evidence_fails_closed() {
    let root = temp_dir("references-evidence");
    let checked = selected_sections(&root.join("checked"), 1, "shared");
    let no_evidence = Sections {
        evidence: Arc::new(ProjectExplainExtensionCatalogEvidenceProjection {
            contexts: Vec::new(),
        }),
        ..checked.clone()
    };
    assert_py_err!(
        compose(&no_evidence),
        ValueError,
        "complete Slice 5 evidence"
    );
    let blocked = Sections {
        evidence: Arc::clone(&checked.evidence),
        ..blocked_sections(&root.join("blocked"), "shared")
    };
    assert_py_err!(compose(&blocked), ValueError, "Non-checked|forbid");
    let nonextension = Sections {
        evidence: Arc::clone(&checked.evidence),
        ..nonextension_sections(&root.join("nonextension"), "shared")
    };
    assert_py_err!(
        compose(&nonextension),
        ValueError,
        "exact Slice 3 request context"
    );
}

/// tests/test_project_explain_references.py::test_context_request_target_catalog_and_source_grafts_fail_closed
#[test]
fn test_context_request_target_catalog_and_source_grafts_fail_closed() {
    let sections = selected_sections(&temp_dir("references-grafts"), 1, "selected");
    let projection = &sections.evidence;
    let first_context = &projection.contexts[0];
    let with_evidence = |evidence: ProjectExplainExtensionCatalogEvidenceProjection| {
        compose(&Sections {
            evidence: Arc::new(evidence),
            ..sections.clone()
        })
    };
    let with_first = |context: ProjectExplainExtensionCatalogContextEvidence| {
        with_entry(&projection.contexts, 0, |_| Arc::new(context.clone()))
    };

    let wrong_requirement =
        replace!(*first_context.requirements[0], requirement_position = 1).unwrap();
    let wrong_request_context = replace!(
        **first_context,
        requirements = vec![Arc::new(wrong_requirement)]
    )
    .unwrap();
    assert_py_err!(
        with_evidence(
            replace!(**projection, contexts = with_first(wrong_request_context)).unwrap()
        ),
        ValueError,
        "exact Slice 3 request context"
    );
    let wrong_target_context = replace!(**first_context, target_position = 99).unwrap();
    assert_py_err!(
        with_evidence(replace!(**projection, contexts = with_first(wrong_target_context)).unwrap()),
        ValueError,
        "out of range"
    );

    assert_py_err!(
        with_evidence(forged!(
            **projection,
            contexts = reversed(&projection.contexts)
        )),
        ValueError,
        "package by target order"
    );
    assert_py_err!(
        with_evidence(forged!(
            **projection,
            contexts = vec![Arc::clone(first_context), Arc::clone(first_context)]
        )),
        ValueError,
        "package by target order"
    );

    let moved_catalog = forged!(
        **first_context,
        catalogs = with_entry(&first_context.catalogs, 0, |catalog| {
            Arc::new(forged!(**catalog, position = 1))
        })
    );
    assert_py_err!(
        with_evidence(forged!(**projection, contexts = with_first(moved_catalog))),
        ValueError,
        "dense context order"
    );
    let moved_source = forged!(
        **first_context,
        catalogs = with_entry(&first_context.catalogs, 0, |catalog| {
            Arc::new(forged!(
                **catalog,
                source_occurrences = with_entry(&catalog.source_occurrences, 0, |source| {
                    Arc::new(forged!(**source, position = 1))
                })
            ))
        })
    );
    assert_py_err!(
        with_evidence(forged!(**projection, contexts = with_first(moved_source))),
        ValueError,
        "dense occurrence order"
    );
}
