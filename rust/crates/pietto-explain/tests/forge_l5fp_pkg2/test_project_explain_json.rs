//! `tests/test_project_explain_json.py`: the Project Explain JSON v1 serializer over the
//! source-rich Slice 7 payload (`common::source_rich_sections`).

use std::sync::Arc;

use pietto_diag::errors::Severity;
use pietto_explain::_project_explain::compatibility_matrix_projection::{
    ProjectExplainCheckedStatus, ProjectExplainMatrixBlocker, ProjectExplainMatrixBlockerKind,
    ProjectExplainProfileKind,
};
use pietto_explain::_project_explain::composition::ProjectExplainPayload;
use pietto_explain::_project_explain::extension_catalog_evidence_projection::{
    ProjectExplainCatalogAvailabilityOwnerKind, ProjectExplainCatalogCompletenessClaimKind,
    ProjectExplainCatalogCompletenessState, ProjectExplainCatalogEntryFamily,
    ProjectExplainCatalogExactGroupState, ProjectExplainCatalogExposure,
    ProjectExplainCatalogMatchability, ProjectExplainCatalogSelectionOutcome,
    ProjectExplainCatalogTypeReferenceKind, ProjectExplainCatalogUnmodeledReason,
    ProjectExplainExtensionCatalogCastIdentity, ProjectExplainExtensionCatalogCompletenessClaim,
    ProjectExplainExtensionCatalogCompletenessEvidence,
    ProjectExplainExtensionCatalogEntryEvidence, ProjectExplainExtensionCatalogExactGroupEvidence,
    ProjectExplainExtensionCatalogOperatorIdentity, ProjectExplainExtensionCatalogSelectorIdentity,
    ProjectExplainExtensionCatalogTypeReference, ProjectExplainPostgreSQLOperatorArity,
};
use pietto_explain::_project_explain::json_v1::{self as json_v1, *};
use pietto_explain::_project_explain::model::{
    ProjectExplainDiagnostic, ProjectExplainEnvelope, ProjectExplainEvidencePosture,
    ProjectExplainFormat, ProjectExplainLocation, ProjectExplainLogicalPath,
    ProjectExplainLogicalPathKind,
};
use pietto_explain::_project_explain::portability_projection::{
    ProjectExplainDefiniteGap, ProjectExplainPortabilityClassification,
    ProjectExplainPortabilityReason, ProjectExplainRequirementPortability,
};
use pietto_semantic::semantic::model::TypeKind;
use pyvalue::json::{Key, Value};
use pyvalue::{PyError, PyInt, PyStr};

use crate::forge::{assert_py_err, forged, replace};
use crate::forge_l5fp_pkg2::common;

const SUCCESS_GOLDEN: &[u8] = include_bytes!("../fixtures/project_explain_v1_success.json");
const FAILURE_GOLDEN: &[u8] = include_bytes!("../fixtures/project_explain_v1_failure.json");
/// The six carrier modules (`_CARRIER_MODULES`).
const CARRIER_SOURCES: [&str; 6] = [
    include_str!("../../src/_project_explain/model.rs"),
    include_str!("../../src/_project_explain/package_requirement_projection.rs"),
    include_str!("../../src/_project_explain/compatibility_matrix_projection.rs"),
    include_str!("../../src/_project_explain/extension_catalog_evidence_projection.rs"),
    include_str!("../../src/_project_explain/portability_projection.rs"),
    include_str!("../../src/_project_explain/composition.rs"),
];

fn get<'a>(value: &'a Value, key: &str) -> &'a Value {
    let Value::Object(pairs) = value else {
        panic!("not an object: {value:?}")
    };
    &pairs
        .iter()
        .find(|(name, _)| matches!(name, Key::Str(text) if text.as_str() == Some(key)))
        .unwrap_or_else(|| panic!("no {key}"))
        .1
}

fn keys(value: &Value) -> Vec<String> {
    let Value::Object(pairs) = value else {
        panic!("not an object: {value:?}")
    };
    pairs
        .iter()
        .map(|(name, _)| match name {
            Key::Str(text) => text.as_str().unwrap().to_owned(),
            other => panic!("{other:?}"),
        })
        .collect()
}

fn items(value: &Value) -> &[Value] {
    let Value::Array(items) = value else {
        panic!("not a list: {value:?}")
    };
    items
}

fn int(value: i64) -> Value {
    Value::Int(PyInt::from(value))
}

fn s(value: &str) -> Value {
    Value::Str(PyStr::from(value))
}

fn positions(values: &[Value], key: &str) -> Vec<Value> {
    values.iter().map(|value| get(value, key).clone()).collect()
}

fn ints(values: impl IntoIterator<Item = i64>) -> Vec<Value> {
    values.into_iter().map(int).collect()
}

fn path(kind: ProjectExplainLogicalPathKind, value: &str) -> Arc<ProjectExplainLogicalPath> {
    let path = ProjectExplainLogicalPath {
        kind,
        value: value.to_owned(),
    };
    path.__post_init__().unwrap();
    Arc::new(path)
}

fn diagnostic(
    code: &str,
    severity: Severity,
    message: &str,
    location: ProjectExplainLocation,
    suggestion: Option<&str>,
) -> Arc<ProjectExplainDiagnostic> {
    location.__post_init__().unwrap();
    let diagnostic = ProjectExplainDiagnostic {
        code: code.to_owned(),
        severity,
        message: message.to_owned(),
        location: Some(Arc::new(location)),
        suggestion: suggestion.map(str::to_owned),
    };
    diagnostic.__post_init__().unwrap();
    Arc::new(diagnostic)
}

fn envelope(
    ok: bool,
    diagnostics: Vec<Arc<ProjectExplainDiagnostic>>,
    payload: Option<Arc<ProjectExplainPayload>>,
) -> ProjectExplainEnvelope {
    let envelope = ProjectExplainEnvelope {
        format: ProjectExplainFormat::ProjectExplainV1,
        ok,
        diagnostics,
        payload,
    };
    envelope.__post_init__().unwrap();
    envelope
}

/// `_success_envelope(root)`: the source-rich payload and one Unicode warning.
fn success_envelope(tag: &str) -> ProjectExplainEnvelope {
    let payload = common::compose(&common::source_rich_sections(tag));
    let warning = diagnostic(
        "PIE-T5808-W",
        Severity::Warning,
        "Unicode witness: 雪 / é / e\u{301}",
        ProjectExplainLocation {
            path: Some(path(
                ProjectExplainLogicalPathKind::ProjectRelative,
                "models/雪-é-e\u{301}.pietto",
            )),
            line: Some(1),
            column: Some(2),
            end_line: Some(1),
            end_column: Some(3),
        },
        Some("Review exact source spelling."),
    );
    envelope(true, vec![warning], Some(payload))
}

/// `_failure_envelope()`.
fn failure_envelope() -> ProjectExplainEnvelope {
    let error = diagnostic(
        "PIE-T5808-E",
        Severity::Error,
        "Test-owned Project Explain failure witness.",
        ProjectExplainLocation {
            path: Some(path(
                ProjectExplainLogicalPathKind::PackageRelative,
                "models/failure.pietto",
            )),
            line: None,
            column: None,
            end_line: None,
            end_column: None,
        },
        None,
    );
    envelope(false, vec![error], None)
}

/// `_type_references()`: the logical, builtin and native type references.
fn type_references() -> [ProjectExplainExtensionCatalogTypeReference; 3] {
    let reference = |kind,
                     logical_name: Option<&str>,
                     logical_kind,
                     physical: Option<&str>,
                     owner: Option<&str>| {
        let reference = ProjectExplainExtensionCatalogTypeReference {
            kind,
            logical_name: logical_name.map(str::to_owned),
            logical_kind,
            physical_name: physical.map(str::to_owned),
            extension_identity: owner.map(str::to_owned),
        };
        reference.__post_init__().unwrap();
        reference
    };
    [
        reference(
            ProjectExplainCatalogTypeReferenceKind::PiettoLogical,
            Some("Int"),
            Some(TypeKind::Builtin),
            None,
            None,
        ),
        reference(
            ProjectExplainCatalogTypeReferenceKind::PostgresBuiltin,
            None,
            None,
            Some("int4"),
            None,
        ),
        reference(
            ProjectExplainCatalogTypeReferenceKind::ExtensionNative,
            None,
            None,
            Some("vector"),
            Some("pgvector"),
        ),
    ]
}

fn payload(envelope: &ProjectExplainEnvelope) -> &Arc<ProjectExplainPayload> {
    envelope.payload.as_ref().expect("a payload")
}

/// tests/test_project_explain_json.py::test_exact_four_field_success_and_failure_envelopes
#[test]
fn test_exact_four_field_success_and_failure_envelopes() {
    let success = success_envelope("four-field");
    let value = project_explain_envelope_to_json_value(&success).unwrap();
    assert_eq!(keys(&value), ["format", "ok", "diagnostics", "payload"]);
    assert_eq!(get(&value, "format"), &s("pietto.project-explain.v1"));
    assert_eq!(get(&value, "ok"), &Value::Bool(true));
    assert_ne!(get(&value, "payload"), &Value::Null);
    assert_eq!(items(get(&value, "diagnostics")).len(), 1);

    let empty_diagnostics = replace!(success, diagnostics = Vec::new()).unwrap();
    let empty = project_explain_envelope_to_json_value(&empty_diagnostics).unwrap();
    assert!(items(get(&empty, "diagnostics")).is_empty());

    let failure = project_explain_envelope_to_json_value(&failure_envelope()).unwrap();
    assert_eq!(keys(&failure), ["format", "ok", "diagnostics", "payload"]);
    assert_eq!(get(&failure, "ok"), &Value::Bool(false));
    assert_eq!(get(&failure, "payload"), &Value::Null);
}

/// The 49 carriers and their exact fields (`_CARRIER_FIELDS`).
const CARRIER_FIELDS: [(&str, &[&str]); 49] = [
    ("ProjectExplainLogicalPath", &["kind", "value"]),
    (
        "ProjectExplainLocation",
        &["path", "line", "column", "end_line", "end_column"],
    ),
    (
        "ProjectExplainDiagnostic",
        &["code", "severity", "message", "location", "suggestion"],
    ),
    (
        "ProjectExplainEnvelope",
        &["format", "ok", "diagnostics", "payload"],
    ),
    (
        "ProjectExplainPackageCoordinate",
        &["namespace", "name", "release"],
    ),
    ("ProjectExplainPackageAsset", &["position", "kind", "path"]),
    (
        "ProjectExplainDirectDependency",
        &[
            "position",
            "target_package_position",
            "coordinate",
            "content_digest_pin",
            "locator_kind",
            "project_path",
        ],
    ),
    (
        "ProjectExplainPackage",
        &[
            "position",
            "role",
            "coordinate",
            "project_path",
            "content_digest",
            "assets",
            "dependencies",
        ],
    ),
    (
        "ProjectExplainRequirementCollectionIdentity",
        &["namespace", "name"],
    ),
    (
        "ProjectExplainCapabilityKey",
        &[
            "domain",
            "subject",
            "operation",
            "operands",
            "context",
            "dialect",
            "extension",
        ],
    ),
    (
        "ProjectExplainRequirementCollection",
        &[
            "declared_by",
            "requested_by",
            "package_role",
            "identity",
            "requirement_positions",
        ],
    ),
    (
        "ProjectExplainRequirementRequest",
        &[
            "position",
            "stage",
            "declared_by",
            "requested_by",
            "package_role",
            "collection",
            "occurrence_position",
            "key",
        ],
    ),
    (
        "ProjectExplainPackageRequirementProjection",
        &[
            "root_package_position",
            "packages",
            "requirement_collections",
            "requirements",
        ],
    ),
    (
        "ProjectExplainCapabilityProfile",
        &[
            "namespace",
            "name",
            "profile_release",
            "kind",
            "target_kind",
            "database_family",
            "target_release",
            "extension_identity",
            "extension_release",
        ],
    ),
    (
        "ProjectExplainEvaluatedTarget",
        &[
            "position",
            "database_family",
            "database_release",
            "base_profile",
            "supplied_overlays",
            "dependency_order",
        ],
    ),
    (
        "ProjectExplainAvailabilityOccurrence",
        &["owner_kind", "owner_position", "project_path", "profile"],
    ),
    (
        "ProjectExplainMatrixBlocker",
        &[
            "kind",
            "selected_profile",
            "bucket_profile",
            "bucket_occurrences",
        ],
    ),
    (
        "ProjectExplainPackageTargetEvaluation",
        &[
            "package_position",
            "target_position",
            "state",
            "evidence_posture",
            "availability",
            "blockers",
        ],
    ),
    (
        "ProjectExplainLookupSummary",
        &["variant", "reason", "supports"],
    ),
    (
        "ProjectExplainCheckedEvidence",
        &[
            "target_lookup",
            "provider_domain_complete",
            "provider_unknown_reason",
            "provider_lookup",
        ],
    ),
    (
        "ProjectExplainMatrixCell",
        &[
            "target_position",
            "state",
            "checked_status",
            "evidence_posture",
            "checked_evidence",
        ],
    ),
    (
        "ProjectExplainMatrixRow",
        &["requirement_position", "cells"],
    ),
    (
        "ProjectExplainRequirementTargetMatrix",
        &["targets", "package_target_evaluations", "rows"],
    ),
    (
        "ProjectExplainExtensionCatalogReference",
        &["namespace", "name", "release"],
    ),
    (
        "ProjectExplainExtensionCatalogTarget",
        &[
            "database_family",
            "database_release",
            "extension_identity",
            "extension_release",
        ],
    ),
    (
        "ProjectExplainExtensionCatalogSourceOccurrence",
        &[
            "position",
            "source_authority",
            "source_revision",
            "source_locator",
            "curation",
        ],
    ),
    (
        "ProjectExplainExtensionCatalogSummary",
        &[
            "position",
            "reference",
            "target",
            "content_sha256",
            "canonical_byte_length",
            "source_occurrences",
        ],
    ),
    (
        "ProjectExplainExtensionCatalogTypeReference",
        &[
            "kind",
            "logical_name",
            "logical_kind",
            "physical_name",
            "extension_identity",
        ],
    ),
    (
        "ProjectExplainExtensionCatalogCallableIdentity",
        &["sql_name", "input_types"],
    ),
    (
        "ProjectExplainExtensionCatalogOperatorIdentity",
        &["operator_name", "arity", "operand_types"],
    ),
    (
        "ProjectExplainExtensionCatalogCastIdentity",
        &["source_type", "target_type"],
    ),
    (
        "ProjectExplainExtensionCatalogSelector",
        &["family", "identity"],
    ),
    (
        "ProjectExplainExtensionCatalogAvailabilityDeclaration",
        &[
            "position",
            "owner_kind",
            "project_path",
            "catalog_position",
            "reference",
            "target",
            "content_sha256",
        ],
    ),
    (
        "ProjectExplainExtensionCatalogSelectionCandidate",
        &[
            "catalog_position",
            "reference",
            "target",
            "content_sha256",
            "declaration_positions",
        ],
    ),
    (
        "ProjectExplainExtensionCatalogSelection",
        &[
            "requested_target",
            "active_project_path",
            "outcome",
            "evidence_posture",
            "availability",
            "applicable_declaration_positions",
            "excluded_project_declaration_positions",
            "target_declaration_positions",
            "candidates",
            "selected_catalog_position",
        ],
    ),
    (
        "ProjectExplainExtensionCatalogEntryEvidence",
        &[
            "entry_position",
            "entry_family",
            "matchability",
            "exposure",
            "unmodeled_reasons",
            "source_positions",
        ],
    ),
    (
        "ProjectExplainExtensionCatalogExactGroupEvidence",
        &["position", "state", "entries"],
    ),
    (
        "ProjectExplainExtensionCatalogCompletenessClaim",
        &["position", "kind", "source_positions"],
    ),
    (
        "ProjectExplainExtensionCatalogCompletenessEvidence",
        &["position", "state", "claims"],
    ),
    (
        "ProjectExplainExtensionRequirementEvidence",
        &[
            "requirement_position",
            "selector",
            "bridged_database_family",
            "selection",
            "selected_catalog_position",
            "exact_group",
            "unmodeled_blockers",
            "completeness",
        ],
    ),
    (
        "ProjectExplainExtensionCatalogContextEvidence",
        &[
            "package_position",
            "target_position",
            "collection",
            "catalogs",
            "requirements",
        ],
    ),
    (
        "ProjectExplainExtensionCatalogEvidenceProjection",
        &["contexts"],
    ),
    ("ProjectExplainDefiniteGap", &["target_position", "status"]),
    (
        "ProjectExplainRequirementPortability",
        &[
            "requirement_position",
            "classification",
            "reason",
            "definite_gaps",
        ],
    ),
    (
        "ProjectExplainProjectPortability",
        &[
            "classification",
            "reason",
            "requirements_evaluated",
            "requirements",
        ],
    ),
    ("ProjectExplainArtifactReference", &["kind", "positions"]),
    (
        "ProjectExplainRequirementTargetExplanation",
        &[
            "target",
            "evaluation",
            "matrix_cell",
            "extension_evidence",
            "source_evidence",
        ],
    ),
    (
        "ProjectExplainRequirementExplanation",
        &[
            "request",
            "declared_by",
            "requested_by",
            "targets",
            "portability",
        ],
    ),
    (
        "ProjectExplainPayload",
        &[
            "package_requirements",
            "compatibility",
            "extension_catalog_evidence",
            "portability",
            "requirement_explanations",
        ],
    ),
];

/// tests/test_project_explain_json.py::test_all_49_reachable_carriers_have_exact_explicit_field_serializers
///
/// Each carrier's witness is reached in the source-rich envelope (the blocker, operator, cast
/// and gap witnesses are built, as in Python) and its own serializer's keys are its fields in
/// order. The declared-carrier inventory is the `pub struct ProjectExplain*` items of the six
/// carrier modules. The spec-table comparison reads `docs/spec`, which the Rust tree does not
/// carry; the Python golden/spec audit keeps it.
#[test]
fn test_all_49_reachable_carriers_have_exact_explicit_field_serializers() {
    let envelope = success_envelope("carriers");
    let payload = payload(&envelope);
    let diagnostic = &envelope.diagnostics[0];
    let location = diagnostic.location.as_ref().unwrap();
    let packages = &payload.package_requirements;
    let root = &packages.packages[packages.root_package_position as usize];
    let matrix = &payload.compatibility;
    let cell = &matrix.rows[0].cells[0];
    let evidence = cell.checked_evidence.as_ref().unwrap();
    let context = &payload.extension_catalog_evidence.contexts[0];
    let catalog = &context.catalogs[0];
    let requirement = &context.requirements[0];
    let ProjectExplainExtensionCatalogSelectorIdentity::Callable(callable) =
        &requirement.selector.identity
    else {
        panic!("a callable selector")
    };
    let completeness = requirement.completeness.as_ref().unwrap();
    let explanation = &payload.requirement_explanations[0];
    let [logical, builtin, _native] = type_references();
    let profile = Arc::new(common::simple_profile(
        "base",
        ProjectExplainProfileKind::Base,
    ));
    let blocker = ProjectExplainMatrixBlocker {
        kind: ProjectExplainMatrixBlockerKind::ProfileNotDeclaredAvailable,
        selected_profile: profile,
        bucket_profile: None,
        bucket_occurrences: Vec::new(),
    };
    let operator = ProjectExplainExtensionCatalogOperatorIdentity {
        operator_name: "-".to_owned(),
        arity: ProjectExplainPostgreSQLOperatorArity::Unary,
        operand_types: vec![Arc::new(builtin.clone())],
    };
    let cast = ProjectExplainExtensionCatalogCastIdentity {
        source_type: Arc::new(logical),
        target_type: Arc::new(builtin),
    };
    let gap = ProjectExplainDefiniteGap {
        target_position: 0,
        status: ProjectExplainCheckedStatus::Absent,
    };

    let serialized: [(&str, Result<Value, PyError>); 49] = [
        (
            "ProjectExplainLogicalPath",
            _logical_path_to_json_value(location.path.as_ref().unwrap()),
        ),
        (
            "ProjectExplainLocation",
            _location_to_json_value(Some(location)),
        ),
        (
            "ProjectExplainDiagnostic",
            _diagnostic_to_json_value(diagnostic),
        ),
        (
            "ProjectExplainEnvelope",
            project_explain_envelope_to_json_value(&envelope),
        ),
        (
            "ProjectExplainPackageCoordinate",
            _package_coordinate_to_json_value(&root.coordinate),
        ),
        (
            "ProjectExplainPackageAsset",
            _package_asset_to_json_value(&root.assets[0]),
        ),
        (
            "ProjectExplainDirectDependency",
            _direct_dependency_to_json_value(&root.dependencies[0]),
        ),
        ("ProjectExplainPackage", _package_to_json_value(root)),
        (
            "ProjectExplainRequirementCollectionIdentity",
            _requirement_collection_identity_to_json_value(
                &packages.requirement_collections[0].identity,
            ),
        ),
        (
            "ProjectExplainCapabilityKey",
            _capability_key_to_json_value(&packages.requirements[0].key),
        ),
        (
            "ProjectExplainRequirementCollection",
            _requirement_collection_to_json_value(&packages.requirement_collections[0]),
        ),
        (
            "ProjectExplainRequirementRequest",
            _requirement_request_to_json_value(&packages.requirements[0]),
        ),
        (
            "ProjectExplainPackageRequirementProjection",
            _package_requirement_projection_to_json_value(packages),
        ),
        (
            "ProjectExplainCapabilityProfile",
            _capability_profile_to_json_value(&matrix.targets[0].base_profile),
        ),
        (
            "ProjectExplainEvaluatedTarget",
            _evaluated_target_to_json_value(&matrix.targets[0]),
        ),
        (
            "ProjectExplainAvailabilityOccurrence",
            _availability_occurrence_to_json_value(
                &matrix.package_target_evaluations[0].availability[0],
            ),
        ),
        (
            "ProjectExplainMatrixBlocker",
            _matrix_blocker_to_json_value(&blocker),
        ),
        (
            "ProjectExplainPackageTargetEvaluation",
            _package_target_evaluation_to_json_value(&matrix.package_target_evaluations[0]),
        ),
        (
            "ProjectExplainLookupSummary",
            _lookup_summary_to_json_value(&evidence.target_lookup),
        ),
        (
            "ProjectExplainCheckedEvidence",
            _checked_evidence_to_json_value(evidence),
        ),
        ("ProjectExplainMatrixCell", _matrix_cell_to_json_value(cell)),
        (
            "ProjectExplainMatrixRow",
            _matrix_row_to_json_value(&matrix.rows[0]),
        ),
        (
            "ProjectExplainRequirementTargetMatrix",
            _requirement_target_matrix_to_json_value(matrix),
        ),
        (
            "ProjectExplainExtensionCatalogReference",
            _catalog_reference_to_json_value(&catalog.reference),
        ),
        (
            "ProjectExplainExtensionCatalogTarget",
            _catalog_target_to_json_value(&catalog.target),
        ),
        (
            "ProjectExplainExtensionCatalogSourceOccurrence",
            _catalog_source_occurrence_to_json_value(&catalog.source_occurrences[0]),
        ),
        (
            "ProjectExplainExtensionCatalogSummary",
            _catalog_summary_to_json_value(catalog),
        ),
        (
            "ProjectExplainExtensionCatalogTypeReference",
            _catalog_type_reference_to_json_value(&callable.input_types[0]),
        ),
        (
            "ProjectExplainExtensionCatalogCallableIdentity",
            _catalog_callable_identity_to_json_value(callable),
        ),
        (
            "ProjectExplainExtensionCatalogOperatorIdentity",
            _catalog_operator_identity_to_json_value(&operator),
        ),
        (
            "ProjectExplainExtensionCatalogCastIdentity",
            _catalog_cast_identity_to_json_value(&cast),
        ),
        (
            "ProjectExplainExtensionCatalogSelector",
            _catalog_selector_to_json_value(&requirement.selector),
        ),
        (
            "ProjectExplainExtensionCatalogAvailabilityDeclaration",
            _catalog_availability_to_json_value(&requirement.selection.availability[0]),
        ),
        (
            "ProjectExplainExtensionCatalogSelectionCandidate",
            _catalog_selection_candidate_to_json_value(&requirement.selection.candidates[0]),
        ),
        (
            "ProjectExplainExtensionCatalogSelection",
            _catalog_selection_to_json_value(&requirement.selection),
        ),
        (
            "ProjectExplainExtensionCatalogEntryEvidence",
            _catalog_entry_evidence_to_json_value(&requirement.unmodeled_blockers[0]),
        ),
        (
            "ProjectExplainExtensionCatalogExactGroupEvidence",
            _catalog_exact_group_to_json_value(requirement.exact_group.as_ref().unwrap()),
        ),
        (
            "ProjectExplainExtensionCatalogCompletenessClaim",
            _catalog_completeness_claim_to_json_value(&completeness.claims[0]),
        ),
        (
            "ProjectExplainExtensionCatalogCompletenessEvidence",
            _catalog_completeness_to_json_value(completeness),
        ),
        (
            "ProjectExplainExtensionRequirementEvidence",
            _extension_requirement_evidence_to_json_value(requirement),
        ),
        (
            "ProjectExplainExtensionCatalogContextEvidence",
            _catalog_context_to_json_value(context),
        ),
        (
            "ProjectExplainExtensionCatalogEvidenceProjection",
            _catalog_evidence_projection_to_json_value(&payload.extension_catalog_evidence),
        ),
        (
            "ProjectExplainDefiniteGap",
            _definite_gap_to_json_value(&gap),
        ),
        (
            "ProjectExplainRequirementPortability",
            _requirement_portability_to_json_value(&payload.portability.requirements[0]),
        ),
        (
            "ProjectExplainProjectPortability",
            _project_portability_to_json_value(&payload.portability),
        ),
        (
            "ProjectExplainArtifactReference",
            _artifact_reference_to_json_value(&explanation.request),
        ),
        (
            "ProjectExplainRequirementTargetExplanation",
            _requirement_target_explanation_to_json_value(&explanation.targets[0]),
        ),
        (
            "ProjectExplainRequirementExplanation",
            _requirement_explanation_to_json_value(explanation),
        ),
        ("ProjectExplainPayload", _payload_to_json_value(payload)),
    ];
    for ((carrier, expected), (witness, value)) in CARRIER_FIELDS.iter().zip(serialized) {
        assert_eq!(*carrier, witness);
        assert_eq!(keys(&value.unwrap()), *expected, "{carrier}");
    }

    let mut declared: Vec<&str> = CARRIER_SOURCES
        .iter()
        .flat_map(|source| source.lines())
        .filter_map(|line| line.strip_prefix("pub struct ProjectExplain"))
        .map(|rest| rest.split([' ', '<', '{']).next().unwrap())
        .collect();
    declared.sort_unstable();
    let mut expected: Vec<&str> = CARRIER_FIELDS
        .iter()
        .map(|(carrier, _)| carrier.strip_prefix("ProjectExplain").unwrap())
        .collect();
    expected.sort_unstable();
    assert_eq!(declared, expected);
}

/// tests/test_project_explain_json.py::test_catalog_and_portability_enum_variants_emit_values
#[test]
fn test_catalog_and_portability_enum_variants_emit_values() {
    let envelope = success_envelope("enum-variants");
    let selected =
        &payload(&envelope).extension_catalog_evidence.contexts[0].requirements[0].selection;
    let candidate = &selected.candidates[0];
    let second_candidate = Arc::new(
        replace!(
            **candidate,
            catalog_position = candidate.catalog_position + 1
        )
        .unwrap(),
    );
    use ProjectExplainCatalogSelectionOutcome as Outcome;
    let selections = [
        (**selected).clone(),
        replace!(
            **selected,
            outcome = Outcome::Undeclared,
            evidence_posture = ProjectExplainEvidencePosture::Unavailable,
            candidates = Vec::new(),
            selected_catalog_position = None,
        )
        .unwrap(),
        replace!(
            **selected,
            outcome = Outcome::Ambiguous,
            evidence_posture = ProjectExplainEvidencePosture::Conflicting,
            candidates = vec![Arc::clone(candidate), Arc::clone(&second_candidate)],
            selected_catalog_position = None,
        )
        .unwrap(),
        replace!(
            **selected,
            outcome = Outcome::Conflict,
            evidence_posture = ProjectExplainEvidencePosture::Conflicting,
            candidates = vec![Arc::clone(candidate), Arc::clone(&second_candidate)],
            selected_catalog_position = None,
        )
        .unwrap(),
    ];
    for item in &selections {
        let value = _catalog_selection_to_json_value(item).unwrap();
        assert_eq!(get(&value, "outcome"), &s(item.outcome.value()));
    }

    let [logical, builtin, native] = type_references();
    for item in [&logical, &builtin, &native] {
        let value = _catalog_type_reference_to_json_value(item).unwrap();
        assert_eq!(get(&value, "kind"), &s(item.kind.value()));
    }
    for logical_kind in TypeKind::ALL {
        let logical_value = replace!(logical, logical_kind = Some(*logical_kind)).unwrap();
        let value = _catalog_type_reference_to_json_value(&logical_value).unwrap();
        assert_eq!(get(&value, "logical_kind"), &s(logical_kind.value()));
    }

    let native = Arc::new(native);
    for (arity, operands) in [
        (
            ProjectExplainPostgreSQLOperatorArity::Unary,
            vec![Arc::clone(&native)],
        ),
        (
            ProjectExplainPostgreSQLOperatorArity::Binary,
            vec![Arc::clone(&native), Arc::clone(&native)],
        ),
    ] {
        let operator = ProjectExplainExtensionCatalogOperatorIdentity {
            operator_name: "<->".to_owned(),
            arity,
            operand_types: operands,
        };
        let value = _catalog_operator_identity_to_json_value(&operator).unwrap();
        assert_eq!(get(&value, "arity"), &s(arity.value()));
    }

    let available = &selected.availability[0];
    let project_available = replace!(
        **available,
        owner_kind = ProjectExplainCatalogAvailabilityOwnerKind::Project,
        project_path = Some(path(
            ProjectExplainLogicalPathKind::ProjectRelative,
            "pietto.toml"
        )),
    )
    .unwrap();
    for item in [&**available, &project_available] {
        let value = _catalog_availability_to_json_value(item).unwrap();
        assert_eq!(get(&value, "owner_kind"), &s(item.owner_kind.value()));
    }

    let exact_entry = ProjectExplainExtensionCatalogEntryEvidence {
        entry_position: 0,
        entry_family: ProjectExplainCatalogEntryFamily::NativeType,
        matchability: ProjectExplainCatalogMatchability::ExactMatchable,
        exposure: ProjectExplainCatalogExposure::ImplementationSupport,
        unmodeled_reasons: Vec::new(),
        source_positions: vec![0],
    };
    exact_entry.__post_init__().unwrap();
    for exposure in ProjectExplainCatalogExposure::ALL {
        let entry = replace!(exact_entry, exposure = *exposure).unwrap();
        let value = _catalog_entry_evidence_to_json_value(&entry).unwrap();
        assert_eq!(get(&value, "exposure"), &s(exposure.value()));
    }
    for reason in ProjectExplainCatalogUnmodeledReason::ALL {
        let entry = replace!(
            exact_entry,
            matchability = ProjectExplainCatalogMatchability::CatalogedUnmodeled,
            unmodeled_reasons = vec![*reason],
        )
        .unwrap();
        let value = _catalog_entry_evidence_to_json_value(&entry).unwrap();
        assert_eq!(get(&value, "matchability"), &s("cataloged_unmodeled"));
        assert_eq!(
            get(&value, "unmodeled_reasons"),
            &Value::Array(vec![s(reason.value())])
        );
    }
    for family in ProjectExplainCatalogEntryFamily::ALL {
        let entry = replace!(exact_entry, entry_family = *family).unwrap();
        let value = _catalog_entry_evidence_to_json_value(&entry).unwrap();
        assert_eq!(get(&value, "entry_family"), &s(family.value()));
    }

    let exact_entry = Arc::new(exact_entry);
    let second_entry = Arc::new(replace!(*exact_entry, entry_position = 1).unwrap());
    use ProjectExplainCatalogExactGroupState as Group;
    for (state, entries) in [
        (Group::Unique, vec![Arc::clone(&exact_entry)]),
        (
            Group::ConsistentDuplicate,
            vec![Arc::clone(&exact_entry), Arc::clone(&second_entry)],
        ),
        (
            Group::EvidenceConflict,
            vec![Arc::clone(&exact_entry), Arc::clone(&second_entry)],
        ),
    ] {
        let group = ProjectExplainExtensionCatalogExactGroupEvidence {
            position: 0,
            state,
            entries,
        };
        let value = _catalog_exact_group_to_json_value(&group).unwrap();
        assert_eq!(get(&value, "state"), &s(state.value()));
    }

    let claim = |position, kind| {
        Arc::new(ProjectExplainExtensionCatalogCompletenessClaim {
            position,
            kind,
            source_positions: vec![0],
        })
    };
    use ProjectExplainCatalogCompletenessClaimKind as Claim;
    use ProjectExplainCatalogCompletenessState as Completeness;
    let mut claim_kinds = Vec::new();
    for (state, claims) in [
        (Completeness::Complete, vec![claim(0, Claim::Complete)]),
        (Completeness::Incomplete, vec![claim(0, Claim::Incomplete)]),
        (
            Completeness::Conflict,
            vec![claim(0, Claim::Complete), claim(1, Claim::Incomplete)],
        ),
    ] {
        let completeness = ProjectExplainExtensionCatalogCompletenessEvidence {
            position: 0,
            state,
            claims,
        };
        let value = _catalog_completeness_to_json_value(&completeness).unwrap();
        assert_eq!(get(&value, "state"), &s(state.value()));
        claim_kinds.extend(
            items(get(&value, "claims"))
                .iter()
                .map(|claim| get(claim, "kind").clone()),
        );
    }
    for kind in Claim::ALL {
        assert!(claim_kinds.contains(&s(kind.value())));
    }
    assert!(
        claim_kinds
            .iter()
            .all(|kind| Claim::ALL.iter().any(|claim| *kind == s(claim.value())))
    );

    let gap = Arc::new(ProjectExplainDefiniteGap {
        target_position: 0,
        status: ProjectExplainCheckedStatus::Unsupported,
    });
    use ProjectExplainPortabilityClassification as Class;
    for (classification, reason, gaps) in [
        (Class::Portable, None, Vec::new()),
        (Class::NotPortable, None, vec![gap]),
        (
            Class::Indeterminate,
            Some(ProjectExplainPortabilityReason::NoEvaluatedTargets),
            Vec::new(),
        ),
    ] {
        let portability = ProjectExplainRequirementPortability {
            requirement_position: 0,
            classification,
            reason,
            definite_gaps: gaps,
        };
        let value = _requirement_portability_to_json_value(&portability).unwrap();
        assert_eq!(get(&value, "classification"), &s(classification.value()));
    }
}

/// tests/test_project_explain_json.py::test_arrays_preserve_composed_semantic_order_without_new_dedup
#[test]
fn test_arrays_preserve_composed_semantic_order_without_new_dedup() {
    let envelope = success_envelope("source-rich");
    let payload = payload(&envelope);
    let document = project_explain_envelope_to_json_value(&envelope).unwrap();
    let value = get(&document, "payload");
    let package_value = get(value, "package_requirements");
    let packages = &payload.package_requirements;
    assert_eq!(
        positions(items(get(package_value, "packages")), "position"),
        ints(packages.packages.iter().map(|item| item.position))
    );
    assert_eq!(
        positions(items(get(package_value, "requirements")), "position"),
        ints(packages.requirements.iter().map(|item| item.position))
    );

    let compatibility_value = get(value, "compatibility");
    let matrix = &payload.compatibility;
    assert_eq!(
        positions(items(get(compatibility_value, "targets")), "position"),
        ints(matrix.targets.iter().map(|item| item.position))
    );
    let evaluations = items(get(compatibility_value, "package_target_evaluations"));
    assert_eq!(
        evaluations
            .iter()
            .map(|item| (
                get(item, "package_position").clone(),
                get(item, "target_position").clone()
            ))
            .collect::<Vec<_>>(),
        matrix
            .package_target_evaluations
            .iter()
            .map(|item| (int(item.package_position), int(item.target_position)))
            .collect::<Vec<_>>()
    );
    let rows = items(get(compatibility_value, "rows"));
    assert_eq!(
        positions(rows, "requirement_position"),
        ints(matrix.rows.iter().map(|item| item.requirement_position))
    );
    assert_eq!(
        rows.iter()
            .map(|row| positions(items(get(row, "cells")), "target_position"))
            .collect::<Vec<_>>(),
        matrix
            .rows
            .iter()
            .map(|row| ints(row.cells.iter().map(|cell| cell.target_position)))
            .collect::<Vec<_>>()
    );

    let context_value = &items(get(get(value, "extension_catalog_evidence"), "contexts"))[0];
    let context = &payload.extension_catalog_evidence.contexts[0];
    let catalogs = items(get(context_value, "catalogs"));
    assert_eq!(
        positions(catalogs, "position"),
        ints(context.catalogs.iter().map(|item| item.position))
    );
    assert_eq!(
        positions(items(get(&catalogs[0], "source_occurrences")), "position"),
        ints(
            context.catalogs[0]
                .source_occurrences
                .iter()
                .map(|item| item.position)
        )
    );
    let explanations = items(get(value, "requirement_explanations"));
    assert_eq!(
        explanations
            .iter()
            .map(|item| get(get(item, "request"), "positions").clone())
            .collect::<Vec<_>>(),
        payload
            .requirement_explanations
            .iter()
            .map(|item| Value::Array(ints(item.request.positions.iter().copied())))
            .collect::<Vec<_>>()
    );
    let target_value = &items(get(&explanations[0], "targets"))[0];
    assert_eq!(
        get(target_value, "source_evidence"),
        &Value::Array(
            payload.requirement_explanations[0].targets[0]
                .source_evidence
                .iter()
                .map(|item| {
                    Value::Object(vec![
                        (Key::Str(PyStr::from("kind")), s(item.kind.value())),
                        (
                            Key::Str(PyStr::from("positions")),
                            Value::Array(ints(item.positions.iter().copied())),
                        ),
                    ])
                })
                .collect()
        )
    );

    let two_target_payload =
        common::compose(&common::selected_sections("two-targets", 2, "selected"));
    let two_target_envelope = replace!(envelope, payload = Some(two_target_payload)).unwrap();
    let two_target = project_explain_envelope_to_json_value(&two_target_envelope).unwrap();
    assert_eq!(
        positions(
            items(get(
                get(get(&two_target, "payload"), "compatibility"),
                "targets"
            )),
            "position"
        ),
        ints([0, 1])
    );
}

/// tests/test_project_explain_json.py::test_logical_path_kinds_locations_and_host_privacy
#[test]
fn test_logical_path_kinds_locations_and_host_privacy() {
    for (kind, path_value) in [
        (
            ProjectExplainLogicalPathKind::ProjectRelative,
            "models/雪.pietto",
        ),
        (
            ProjectExplainLogicalPathKind::PackageRelative,
            "src/types.pietto",
        ),
        (
            ProjectExplainLogicalPathKind::UpstreamSourceLocator,
            "https://example.test/source#é",
        ),
    ] {
        let logical = path(kind, path_value);
        let path_object = Value::Object(vec![
            (Key::Str(PyStr::from("kind")), s(kind.value())),
            (Key::Str(PyStr::from("value")), s(path_value)),
        ]);
        assert_eq!(_logical_path_to_json_value(&logical).unwrap(), path_object);
        let path_only = ProjectExplainLocation {
            path: Some(logical),
            line: None,
            column: None,
            end_line: None,
            end_column: None,
        };
        let location = _location_to_json_value(Some(&path_only)).unwrap();
        assert_eq!(
            keys(&location),
            ["path", "line", "column", "end_line", "end_column"]
        );
        assert_eq!(get(&location, "path"), &path_object);
        for key in ["line", "column", "end_line", "end_column"] {
            assert_eq!(get(&location, key), &Value::Null);
        }
        assert_eq!(_location_to_json_value(None).unwrap(), Value::Null);

        let private = ProjectExplainLogicalPath {
            kind: ProjectExplainLogicalPathKind::ProjectRelative,
            // No home directory (/home/<name>, C:\Users\<name>): scripts/privacy_scan.py refuses one.
            value: "/srv/data/private.pietto".to_owned(),
        };
        assert_py_err!(private.__post_init__(), ValueError);
    }
}

/// tests/test_project_explain_json.py::test_compact_utf8_bytes_are_deterministic_and_not_normalized
///
/// The lone-surrogate message (`UnicodeEncodeError`) is type-enforced (INDEX Q1): a Rust
/// `String` cannot hold one.
#[test]
fn test_compact_utf8_bytes_are_deterministic_and_not_normalized() {
    let envelope = success_envelope("compact");
    let first = serialize_project_explain_json_document(&envelope).unwrap();
    let second = serialize_project_explain_json_document(&envelope).unwrap();
    assert_eq!(first, second);
    assert!(first.ends_with(b"\n") && !first.ends_with(b"\n\n"));
    assert_eq!(first.iter().filter(|byte| **byte == b'\n').count(), 1);
    assert!(!first.starts_with(b"\xef\xbb\xbf"));
    let text = std::str::from_utf8(&first).unwrap();
    assert!(!text.contains("\": ") && !text.contains(", \""));
    assert!(text.contains('雪') && text.contains('é') && text.contains("e\u{301}"));
    assert!(!text.contains("\\u96ea"));
    assert!(text.starts_with("{\"format\":\"pietto.project-explain.v1\","));
    assert_ne!("é".as_bytes(), "e\u{301}".as_bytes());
    assert!(!text.contains(env!("CARGO_TARGET_TMPDIR")));
    assert!(!text.contains("/home/") && !text.contains("/tmp/"));
}

/// tests/test_project_explain_json.py::test_canonical_payload_subclasses_private_grafts_and_partial_failures_reject
///
/// The subclass cases (`exact payload`, `exact envelope`, `exact callable identity`) and the
/// string format marker (`v1 format marker`) are type-enforced (INDEX Q1): Rust structs have no
/// subclasses and `format` is the one-member enum `ProjectExplainFormat`.
#[test]
fn test_canonical_payload_subclasses_private_grafts_and_partial_failures_reject() {
    let success = success_envelope("canonical");
    let payload = payload(&success);
    let grafted = replace!(**payload, requirement_explanations = Vec::new()).unwrap();
    assert_py_err!(
        project_explain_envelope_to_json_value(&forged!(
            success,
            payload = Some(Arc::new(grafted))
        )),
        ValueError,
        "canonical Slice 7"
    );

    let missing_payload = forged!(success, payload = None);
    assert_py_err!(
        project_explain_envelope_to_json_value(&missing_payload),
        ValueError,
        "need a payload"
    );
    let error_success = forged!(success, diagnostics = failure_envelope().diagnostics);
    assert_py_err!(
        project_explain_envelope_to_json_value(&error_success),
        ValueError,
        "forbid error diagnostics"
    );
    let error_free_failure = forged!(
        failure_envelope(),
        diagnostics = success.diagnostics.clone()
    );
    assert_py_err!(
        project_explain_envelope_to_json_value(&error_free_failure),
        ValueError,
        "require an error diagnostic"
    );

    let selector = &payload.extension_catalog_evidence.contexts[0].requirements[0].selector;
    assert!(matches!(
        selector.identity,
        ProjectExplainExtensionCatalogSelectorIdentity::Callable(_)
    ));
    let mismatched_selector = forged!(
        **selector,
        family = ProjectExplainCatalogEntryFamily::Operator
    );
    assert_py_err!(
        json_v1::_catalog_selector_to_json_value(&mismatched_selector),
        TypeError,
        "family and typed identity disagree"
    );

    let altered = replace!(*payload.extension_catalog_evidence, contexts = Vec::new());
    let result = altered
        .and_then(|evidence| replace!(**payload, extension_catalog_evidence = Arc::new(evidence)))
        .and_then(|payload| replace!(success, payload = Some(Arc::new(payload))))
        .and_then(|envelope| project_explain_envelope_to_json_value(&envelope));
    assert_py_err!(result, ValueError);

    let failure = forged!(failure_envelope(), payload = Some(Arc::clone(payload)));
    assert_py_err!(
        project_explain_envelope_to_json_value(&failure),
        ValueError,
        "forbid a payload"
    );
}

/// tests/test_project_explain_json.py::test_success_and_failure_goldens_are_byte_exact_and_strictly_registered
///
/// The golden registry (`scripts/check_goldens.py`'s `MODEL_JSON_FIXTURES`, `REFERENCE_TESTS`
/// and `audit`) is Python repository tooling, not a Rust surface; the goldens are copied
/// byte-for-byte from `tests/fixtures/golden/` into `tests/fixtures/`.
#[test]
fn test_success_and_failure_goldens_are_byte_exact_and_strictly_registered() {
    let success = serialize_project_explain_json_document(&success_envelope("goldens")).unwrap();
    let failure = serialize_project_explain_json_document(&failure_envelope()).unwrap();
    assert_eq!(
        String::from_utf8_lossy(&success),
        String::from_utf8_lossy(SUCCESS_GOLDEN)
    );
    assert_eq!(failure, FAILURE_GOLDEN);
    assert!(success.starts_with(b"{\"format\":\"pietto.project-explain.v1\",\"ok\":true,"));
    assert_eq!(
        failure,
        "{\"format\":\"pietto.project-explain.v1\",\"ok\":false,\"diagnostics\":[{\"code\":\
         \"PIE-T5808-E\",\"severity\":\"error\",\"message\":\"Test-owned Project Explain failure \
         witness.\",\"location\":{\"path\":{\"kind\":\"package_relative\",\"value\":\
         \"models/failure.pietto\"},\"line\":null,\"column\":null,\"end_line\":null,\
         \"end_column\":null},\"suggestion\":null}],\"payload\":null}\n"
            .as_bytes()
    );
}
