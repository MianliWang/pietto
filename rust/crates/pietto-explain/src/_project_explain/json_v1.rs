//! Mirror of `pietto._project_explain.json_v1` (`src/pietto/_project_explain/json_v1.py`, 940 lines; Pietto 191f0eed).
//!
//! Each `_x_to_json_value` reruns the value's `__post_init__` as Python does; the exact-type
//! checks are the Rust types.

use pyvalue::json::{DumpsOptions, Key, Value};
use pyvalue::{PyError, PyInt, PyStr};

use crate::_project_explain::compatibility_matrix_projection::{
    ProjectExplainAvailabilityOccurrence, ProjectExplainCapabilityProfile,
    ProjectExplainCheckedEvidence, ProjectExplainEvaluatedTarget, ProjectExplainLookupSummary,
    ProjectExplainMatrixBlocker, ProjectExplainMatrixCell, ProjectExplainMatrixRow,
    ProjectExplainPackageTargetEvaluation, ProjectExplainRequirementTargetMatrix,
};
use crate::_project_explain::composition::{
    _compose_project_explain_payload, ProjectExplainArtifactReference, ProjectExplainPayload,
    ProjectExplainRequirementExplanation, ProjectExplainRequirementTargetExplanation,
};
use crate::_project_explain::extension_catalog_evidence_projection::{
    ProjectExplainExtensionCatalogAvailabilityDeclaration,
    ProjectExplainExtensionCatalogCallableIdentity, ProjectExplainExtensionCatalogCastIdentity,
    ProjectExplainExtensionCatalogCompletenessClaim,
    ProjectExplainExtensionCatalogCompletenessEvidence,
    ProjectExplainExtensionCatalogContextEvidence, ProjectExplainExtensionCatalogEntryEvidence,
    ProjectExplainExtensionCatalogEvidenceProjection,
    ProjectExplainExtensionCatalogExactGroupEvidence,
    ProjectExplainExtensionCatalogOperatorIdentity, ProjectExplainExtensionCatalogReference,
    ProjectExplainExtensionCatalogSelection, ProjectExplainExtensionCatalogSelectionCandidate,
    ProjectExplainExtensionCatalogSelector, ProjectExplainExtensionCatalogSelectorIdentity,
    ProjectExplainExtensionCatalogSourceOccurrence, ProjectExplainExtensionCatalogSummary,
    ProjectExplainExtensionCatalogTarget, ProjectExplainExtensionCatalogTypeReference,
    ProjectExplainExtensionRequirementEvidence,
};
use crate::_project_explain::model::{
    ProjectExplainDiagnostic, ProjectExplainEnvelope, ProjectExplainLocation,
    ProjectExplainLogicalPath, require, value_error,
};
use crate::_project_explain::package_requirement_projection::{
    ProjectExplainCapabilityKey, ProjectExplainDirectDependency, ProjectExplainPackage,
    ProjectExplainPackageAsset, ProjectExplainPackageCoordinate,
    ProjectExplainPackageRequirementProjection, ProjectExplainRequirementCollection,
    ProjectExplainRequirementCollectionIdentity, ProjectExplainRequirementRequest,
};
use crate::_project_explain::portability_projection::{
    ProjectExplainDefiniteGap, ProjectExplainProjectPortability,
    ProjectExplainRequirementPortability,
};

type R = Result<Value, PyError>;

fn obj(pairs: Vec<(&str, Value)>) -> Value {
    Value::Object(
        pairs
            .into_iter()
            .map(|(key, value)| (Key::Str(PyStr::from(key)), value))
            .collect(),
    )
}

fn s(value: &str) -> Value {
    Value::Str(PyStr::from(value))
}

fn opt_s(value: Option<&str>) -> Value {
    value.map_or(Value::Null, s)
}

fn int(value: i64) -> Value {
    Value::Int(PyInt::from(value))
}

fn opt_int(value: Option<i64>) -> Value {
    value.map_or(Value::Null, int)
}

fn ints(values: &[i64]) -> Value {
    Value::Array(values.iter().copied().map(int).collect())
}

fn list<T>(values: &[T], f: impl Fn(&T) -> R) -> R {
    Ok(Value::Array(
        values.iter().map(f).collect::<Result<_, _>>()?,
    ))
}

fn opt<T>(value: Option<&T>, f: impl Fn(&T) -> R) -> R {
    value.map_or(Ok(Value::Null), f)
}

/// py: `_project_explain/json_v1.py:75`
pub fn project_explain_envelope_to_json_value(envelope: &ProjectExplainEnvelope) -> R {
    envelope.__post_init__()?;
    let mut payload_value = Value::Null;
    if envelope.ok {
        let Some(payload) = &envelope.payload else {
            return Err(crate::_project_explain::model::type_error(
                "Successful Project Explain JSON requires an exact payload.",
            ));
        };
        let canonical = _compose_project_explain_payload(
            &payload.package_requirements,
            &payload.compatibility,
            &payload.extension_catalog_evidence,
            &payload.portability,
        )?;
        require(
            **payload == *canonical,
            "Project Explain JSON requires the canonical Slice 7 payload.",
        )?;
        payload_value = _payload_to_json_value(payload)?;
    }
    Ok(obj(vec![
        ("format", s(envelope.format.value())),
        ("ok", Value::Bool(envelope.ok)),
        (
            "diagnostics",
            list(&envelope.diagnostics, |d| _diagnostic_to_json_value(d))?,
        ),
        ("payload", payload_value),
    ]))
}

/// py: `_project_explain/json_v1.py:113`
pub fn serialize_project_explain_json_document(
    envelope: &ProjectExplainEnvelope,
) -> Result<Vec<u8>, PyError> {
    let options = DumpsOptions {
        ensure_ascii: false,
        sort_keys: false,
        allow_nan: false,
        compact: true,
    };
    let document =
        pyvalue::json::dumps(&project_explain_envelope_to_json_value(envelope)?, &options)?;
    // A Rust `String` holds no lone surrogate, so the UTF-8 encode cannot fail.
    let mut bytes = document
        .as_str()
        .ok_or_else(|| value_error("surrogates not allowed"))?
        .as_bytes()
        .to_vec();
    bytes.push(b'\n');
    Ok(bytes)
}

/// py: `_project_explain/json_v1.py:128`
pub fn _logical_path_to_json_value(value: &ProjectExplainLogicalPath) -> R {
    value.__post_init__()?;
    Ok(obj(vec![
        ("kind", s(value.kind.value())),
        ("value", s(&value.value)),
    ]))
}

/// py: `_project_explain/json_v1.py:138`
pub fn _location_to_json_value(value: Option<&ProjectExplainLocation>) -> R {
    let Some(value) = value else {
        return Ok(Value::Null);
    };
    value.__post_init__()?;
    Ok(obj(vec![
        (
            "path",
            opt(value.path.as_deref(), _logical_path_to_json_value)?,
        ),
        ("line", opt_int(value.line)),
        ("column", opt_int(value.column)),
        ("end_line", opt_int(value.end_line)),
        ("end_column", opt_int(value.end_column)),
    ]))
}

/// py: `_project_explain/json_v1.py:155`
pub fn _diagnostic_to_json_value(value: &ProjectExplainDiagnostic) -> R {
    value.__post_init__()?;
    Ok(obj(vec![
        ("code", s(&value.code)),
        ("severity", s(value.severity.value())),
        ("message", s(&value.message)),
        (
            "location",
            _location_to_json_value(value.location.as_deref())?,
        ),
        ("suggestion", opt_s(value.suggestion.as_deref())),
    ]))
}

/// py: `_project_explain/json_v1.py:170`
pub fn _package_coordinate_to_json_value(value: &ProjectExplainPackageCoordinate) -> R {
    value.__post_init__()?;
    Ok(obj(vec![
        ("namespace", s(&value.namespace)),
        ("name", s(&value.name)),
        ("release", s(&value.release)),
    ]))
}

/// py: `_project_explain/json_v1.py:183`
pub fn _package_asset_to_json_value(value: &ProjectExplainPackageAsset) -> R {
    value.__post_init__()?;
    Ok(obj(vec![
        ("position", int(value.position)),
        ("kind", s(value.kind.value())),
        ("path", _logical_path_to_json_value(&value.path)?),
    ]))
}

/// py: `_project_explain/json_v1.py:196`
pub fn _direct_dependency_to_json_value(value: &ProjectExplainDirectDependency) -> R {
    value.__post_init__()?;
    Ok(obj(vec![
        ("position", int(value.position)),
        (
            "target_package_position",
            int(value.target_package_position),
        ),
        (
            "coordinate",
            _package_coordinate_to_json_value(&value.coordinate)?,
        ),
        ("content_digest_pin", s(&value.content_digest_pin)),
        ("locator_kind", s(value.locator_kind.value())),
        (
            "project_path",
            _logical_path_to_json_value(&value.project_path)?,
        ),
    ]))
}

/// py: `_project_explain/json_v1.py:212`
pub fn _package_to_json_value(value: &ProjectExplainPackage) -> R {
    value.__post_init__()?;
    Ok(obj(vec![
        ("position", int(value.position)),
        ("role", s(value.role.value())),
        (
            "coordinate",
            _package_coordinate_to_json_value(&value.coordinate)?,
        ),
        (
            "project_path",
            _logical_path_to_json_value(&value.project_path)?,
        ),
        ("content_digest", s(&value.content_digest)),
        (
            "assets",
            list(&value.assets, |a| _package_asset_to_json_value(a))?,
        ),
        (
            "dependencies",
            list(&value.dependencies, |d| _direct_dependency_to_json_value(d))?,
        ),
    ]))
}

/// py: `_project_explain/json_v1.py:229`
pub fn _requirement_collection_identity_to_json_value(
    value: &ProjectExplainRequirementCollectionIdentity,
) -> R {
    value.__post_init__()?;
    Ok(obj(vec![
        ("namespace", s(&value.namespace)),
        ("name", s(&value.name)),
    ]))
}

/// py: `_project_explain/json_v1.py:243`
pub fn _capability_key_to_json_value(value: &ProjectExplainCapabilityKey) -> R {
    value.__post_init__()?;
    Ok(obj(vec![
        ("domain", s(value.domain.value())),
        ("subject", opt_s(value.subject.as_deref())),
        ("operation", opt_s(value.operation.as_deref())),
        (
            "operands",
            Value::Array(value.operands.iter().map(|o| s(o)).collect()),
        ),
        ("context", opt_s(value.context.as_deref())),
        ("dialect", opt_s(value.dialect.as_deref())),
        ("extension", opt_s(value.extension.as_deref())),
    ]))
}

/// py: `_project_explain/json_v1.py:260`
pub fn _requirement_collection_to_json_value(value: &ProjectExplainRequirementCollection) -> R {
    value.__post_init__()?;
    Ok(obj(vec![
        ("declared_by", int(value.declared_by)),
        ("requested_by", int(value.requested_by)),
        ("package_role", s(value.package_role.value())),
        (
            "identity",
            _requirement_collection_identity_to_json_value(&value.identity)?,
        ),
        ("requirement_positions", ints(&value.requirement_positions)),
    ]))
}

/// py: `_project_explain/json_v1.py:277`
pub fn _requirement_request_to_json_value(value: &ProjectExplainRequirementRequest) -> R {
    value.__post_init__()?;
    Ok(obj(vec![
        ("position", int(value.position)),
        ("stage", s(value.stage.value())),
        ("declared_by", int(value.declared_by)),
        ("requested_by", int(value.requested_by)),
        ("package_role", s(value.package_role.value())),
        (
            "collection",
            _requirement_collection_identity_to_json_value(&value.collection)?,
        ),
        ("occurrence_position", int(value.occurrence_position)),
        ("key", _capability_key_to_json_value(&value.key)?),
    ]))
}

/// py: `_project_explain/json_v1.py:295`
pub fn _package_requirement_projection_to_json_value(
    value: &ProjectExplainPackageRequirementProjection,
) -> R {
    value.__post_init__()?;
    Ok(obj(vec![
        ("root_package_position", int(value.root_package_position)),
        (
            "packages",
            list(&value.packages, |p| _package_to_json_value(p))?,
        ),
        (
            "requirement_collections",
            list(&value.requirement_collections, |c| {
                _requirement_collection_to_json_value(c)
            })?,
        ),
        (
            "requirements",
            list(&value.requirements, |r| {
                _requirement_request_to_json_value(r)
            })?,
        ),
    ]))
}

/// py: `_project_explain/json_v1.py:317`
pub fn _capability_profile_to_json_value(value: &ProjectExplainCapabilityProfile) -> R {
    value.__post_init__()?;
    Ok(obj(vec![
        ("namespace", s(&value.namespace)),
        ("name", s(&value.name)),
        ("profile_release", s(&value.profile_release)),
        ("kind", s(value.kind.value())),
        ("target_kind", s(value.target_kind.value())),
        ("database_family", s(&value.database_family)),
        ("target_release", s(&value.target_release)),
        (
            "extension_identity",
            opt_s(value.extension_identity.as_deref()),
        ),
        (
            "extension_release",
            opt_s(value.extension_release.as_deref()),
        ),
    ]))
}

/// py: `_project_explain/json_v1.py:336`
pub fn _evaluated_target_to_json_value(value: &ProjectExplainEvaluatedTarget) -> R {
    value.__post_init__()?;
    Ok(obj(vec![
        ("position", int(value.position)),
        ("database_family", s(&value.database_family)),
        ("database_release", s(&value.database_release)),
        (
            "base_profile",
            _capability_profile_to_json_value(&value.base_profile)?,
        ),
        (
            "supplied_overlays",
            list(&value.supplied_overlays, |p| {
                _capability_profile_to_json_value(p)
            })?,
        ),
        (
            "dependency_order",
            list(&value.dependency_order, |p| {
                _capability_profile_to_json_value(p)
            })?,
        ),
    ]))
}

/// py: `_project_explain/json_v1.py:356`
pub fn _availability_occurrence_to_json_value(value: &ProjectExplainAvailabilityOccurrence) -> R {
    value.__post_init__()?;
    Ok(obj(vec![
        ("owner_kind", s(value.owner_kind.value())),
        ("owner_position", int(value.owner_position)),
        (
            "project_path",
            opt(value.project_path.as_deref(), _logical_path_to_json_value)?,
        ),
        (
            "profile",
            _capability_profile_to_json_value(&value.profile)?,
        ),
    ]))
}

/// py: `_project_explain/json_v1.py:377`
pub fn _matrix_blocker_to_json_value(value: &ProjectExplainMatrixBlocker) -> R {
    value.__post_init__()?;
    Ok(obj(vec![
        ("kind", s(value.kind.value())),
        (
            "selected_profile",
            _capability_profile_to_json_value(&value.selected_profile)?,
        ),
        (
            "bucket_profile",
            opt(
                value.bucket_profile.as_deref(),
                _capability_profile_to_json_value,
            )?,
        ),
        (
            "bucket_occurrences",
            list(&value.bucket_occurrences, |o| {
                _availability_occurrence_to_json_value(o)
            })?,
        ),
    ]))
}

/// py: `_project_explain/json_v1.py:398`
pub fn _package_target_evaluation_to_json_value(
    value: &ProjectExplainPackageTargetEvaluation,
) -> R {
    value.__post_init__()?;
    Ok(obj(vec![
        ("package_position", int(value.package_position)),
        ("target_position", int(value.target_position)),
        ("state", s(value.state.value())),
        ("evidence_posture", s(value.evidence_posture.value())),
        (
            "availability",
            list(&value.availability, |o| {
                _availability_occurrence_to_json_value(o)
            })?,
        ),
        (
            "blockers",
            list(&value.blockers, |b| _matrix_blocker_to_json_value(b))?,
        ),
    ]))
}

/// py: `_project_explain/json_v1.py:418`
pub fn _lookup_summary_to_json_value(value: &ProjectExplainLookupSummary) -> R {
    value.__post_init__()?;
    Ok(obj(vec![
        ("variant", s(value.variant.value())),
        ("reason", opt_s(value.reason.as_deref())),
        (
            "supports",
            Value::Array(value.supports.iter().map(|x| s(x.value())).collect()),
        ),
    ]))
}

/// py: `_project_explain/json_v1.py:431`
pub fn _checked_evidence_to_json_value(value: &ProjectExplainCheckedEvidence) -> R {
    value.__post_init__()?;
    Ok(obj(vec![
        (
            "target_lookup",
            _lookup_summary_to_json_value(&value.target_lookup)?,
        ),
        (
            "provider_domain_complete",
            Value::Bool(value.provider_domain_complete),
        ),
        (
            "provider_unknown_reason",
            opt_s(value.provider_unknown_reason.as_deref()),
        ),
        (
            "provider_lookup",
            _lookup_summary_to_json_value(&value.provider_lookup)?,
        ),
    ]))
}

/// py: `_project_explain/json_v1.py:445`
pub fn _matrix_cell_to_json_value(value: &ProjectExplainMatrixCell) -> R {
    value.__post_init__()?;
    Ok(obj(vec![
        ("target_position", int(value.target_position)),
        ("state", s(value.state.value())),
        (
            "checked_status",
            opt_s(value.checked_status.map(|status| status.value())),
        ),
        ("evidence_posture", s(value.evidence_posture.value())),
        (
            "checked_evidence",
            opt(
                value.checked_evidence.as_deref(),
                _checked_evidence_to_json_value,
            )?,
        ),
    ]))
}

/// py: `_project_explain/json_v1.py:466`
pub fn _matrix_row_to_json_value(value: &ProjectExplainMatrixRow) -> R {
    value.__post_init__()?;
    Ok(obj(vec![
        ("requirement_position", int(value.requirement_position)),
        (
            "cells",
            list(&value.cells, |c| _matrix_cell_to_json_value(c))?,
        ),
    ]))
}

/// py: `_project_explain/json_v1.py:476`
pub fn _requirement_target_matrix_to_json_value(
    value: &ProjectExplainRequirementTargetMatrix,
) -> R {
    value.__post_init__()?;
    Ok(obj(vec![
        (
            "targets",
            list(&value.targets, |t| _evaluated_target_to_json_value(t))?,
        ),
        (
            "package_target_evaluations",
            list(&value.package_target_evaluations, |e| {
                _package_target_evaluation_to_json_value(e)
            })?,
        ),
        ("rows", list(&value.rows, |r| _matrix_row_to_json_value(r))?),
    ]))
}

/// py: `_project_explain/json_v1.py:493`
pub fn _catalog_reference_to_json_value(value: &ProjectExplainExtensionCatalogReference) -> R {
    value.__post_init__()?;
    Ok(obj(vec![
        ("namespace", s(&value.namespace)),
        ("name", s(&value.name)),
        ("release", s(&value.release)),
    ]))
}

/// py: `_project_explain/json_v1.py:506`
pub fn _catalog_target_to_json_value(value: &ProjectExplainExtensionCatalogTarget) -> R {
    value.__post_init__()?;
    Ok(obj(vec![
        ("database_family", s(&value.database_family)),
        ("database_release", s(&value.database_release)),
        ("extension_identity", s(&value.extension_identity)),
        ("extension_release", s(&value.extension_release)),
    ]))
}

/// py: `_project_explain/json_v1.py:520`
pub fn _catalog_source_occurrence_to_json_value(
    value: &ProjectExplainExtensionCatalogSourceOccurrence,
) -> R {
    value.__post_init__()?;
    Ok(obj(vec![
        ("position", int(value.position)),
        ("source_authority", s(&value.source_authority)),
        ("source_revision", s(&value.source_revision)),
        (
            "source_locator",
            _logical_path_to_json_value(&value.source_locator)?,
        ),
        ("curation", s(&value.curation)),
    ]))
}

/// py: `_project_explain/json_v1.py:538`
pub fn _catalog_summary_to_json_value(value: &ProjectExplainExtensionCatalogSummary) -> R {
    value.__post_init__()?;
    Ok(obj(vec![
        ("position", int(value.position)),
        (
            "reference",
            _catalog_reference_to_json_value(&value.reference)?,
        ),
        ("target", _catalog_target_to_json_value(&value.target)?),
        ("content_sha256", s(&value.content_sha256)),
        ("canonical_byte_length", int(value.canonical_byte_length)),
        (
            "source_occurrences",
            list(&value.source_occurrences, |o| {
                _catalog_source_occurrence_to_json_value(o)
            })?,
        ),
    ]))
}

/// py: `_project_explain/json_v1.py:558`
pub fn _catalog_type_reference_to_json_value(
    value: &ProjectExplainExtensionCatalogTypeReference,
) -> R {
    value.__post_init__()?;
    Ok(obj(vec![
        ("kind", s(value.kind.value())),
        ("logical_name", opt_s(value.logical_name.as_deref())),
        (
            "logical_kind",
            opt_s(value.logical_kind.map(|kind| kind.value())),
        ),
        ("physical_name", opt_s(value.physical_name.as_deref())),
        (
            "extension_identity",
            opt_s(value.extension_identity.as_deref()),
        ),
    ]))
}

/// py: `_project_explain/json_v1.py:577`
pub fn _catalog_callable_identity_to_json_value(
    value: &ProjectExplainExtensionCatalogCallableIdentity,
) -> R {
    value.__post_init__()?;
    Ok(obj(vec![
        ("sql_name", s(&value.sql_name)),
        (
            "input_types",
            list(&value.input_types, |t| {
                _catalog_type_reference_to_json_value(t)
            })?,
        ),
    ]))
}

/// py: `_project_explain/json_v1.py:592`
pub fn _catalog_operator_identity_to_json_value(
    value: &ProjectExplainExtensionCatalogOperatorIdentity,
) -> R {
    value.__post_init__()?;
    Ok(obj(vec![
        ("operator_name", s(&value.operator_name)),
        ("arity", s(value.arity.value())),
        (
            "operand_types",
            list(&value.operand_types, |t| {
                _catalog_type_reference_to_json_value(t)
            })?,
        ),
    ]))
}

/// py: `_project_explain/json_v1.py:608`
pub fn _catalog_cast_identity_to_json_value(
    value: &ProjectExplainExtensionCatalogCastIdentity,
) -> R {
    value.__post_init__()?;
    Ok(obj(vec![
        (
            "source_type",
            _catalog_type_reference_to_json_value(&value.source_type)?,
        ),
        (
            "target_type",
            _catalog_type_reference_to_json_value(&value.target_type)?,
        ),
    ]))
}

/// py: `_project_explain/json_v1.py:621`: the identity follows the family, as Python's casts do.
pub fn _catalog_selector_to_json_value(value: &ProjectExplainExtensionCatalogSelector) -> R {
    use ProjectExplainExtensionCatalogSelectorIdentity as I;
    value.__post_init__()?;
    let identity = match &value.identity {
        I::TypeReference(identity) => _catalog_type_reference_to_json_value(identity)?,
        I::Callable(identity) => _catalog_callable_identity_to_json_value(identity)?,
        I::Operator(identity) => _catalog_operator_identity_to_json_value(identity)?,
        I::Cast(identity) => _catalog_cast_identity_to_json_value(identity)?,
    };
    Ok(obj(vec![
        ("family", s(value.family.value())),
        ("identity", identity),
    ]))
}

/// py: `_project_explain/json_v1.py:654`
pub fn _catalog_availability_to_json_value(
    value: &ProjectExplainExtensionCatalogAvailabilityDeclaration,
) -> R {
    value.__post_init__()?;
    Ok(obj(vec![
        ("position", int(value.position)),
        ("owner_kind", s(value.owner_kind.value())),
        (
            "project_path",
            opt(value.project_path.as_deref(), _logical_path_to_json_value)?,
        ),
        ("catalog_position", int(value.catalog_position)),
        (
            "reference",
            _catalog_reference_to_json_value(&value.reference)?,
        ),
        ("target", _catalog_target_to_json_value(&value.target)?),
        ("content_sha256", s(&value.content_sha256)),
    ]))
}

/// py: `_project_explain/json_v1.py:678`
pub fn _catalog_selection_candidate_to_json_value(
    value: &ProjectExplainExtensionCatalogSelectionCandidate,
) -> R {
    value.__post_init__()?;
    Ok(obj(vec![
        ("catalog_position", int(value.catalog_position)),
        (
            "reference",
            _catalog_reference_to_json_value(&value.reference)?,
        ),
        ("target", _catalog_target_to_json_value(&value.target)?),
        ("content_sha256", s(&value.content_sha256)),
        ("declaration_positions", ints(&value.declaration_positions)),
    ]))
}

/// py: `_project_explain/json_v1.py:696`
pub fn _catalog_selection_to_json_value(value: &ProjectExplainExtensionCatalogSelection) -> R {
    value.__post_init__()?;
    Ok(obj(vec![
        (
            "requested_target",
            _catalog_target_to_json_value(&value.requested_target)?,
        ),
        (
            "active_project_path",
            opt(
                value.active_project_path.as_deref(),
                _logical_path_to_json_value,
            )?,
        ),
        ("outcome", s(value.outcome.value())),
        ("evidence_posture", s(value.evidence_posture.value())),
        (
            "availability",
            list(&value.availability, |a| {
                _catalog_availability_to_json_value(a)
            })?,
        ),
        (
            "applicable_declaration_positions",
            ints(&value.applicable_declaration_positions),
        ),
        (
            "excluded_project_declaration_positions",
            ints(&value.excluded_project_declaration_positions),
        ),
        (
            "target_declaration_positions",
            ints(&value.target_declaration_positions),
        ),
        (
            "candidates",
            list(&value.candidates, |c| {
                _catalog_selection_candidate_to_json_value(c)
            })?,
        ),
        (
            "selected_catalog_position",
            opt_int(value.selected_catalog_position),
        ),
    ]))
}

/// py: `_project_explain/json_v1.py:733`
pub fn _catalog_entry_evidence_to_json_value(
    value: &ProjectExplainExtensionCatalogEntryEvidence,
) -> R {
    value.__post_init__()?;
    Ok(obj(vec![
        ("entry_position", int(value.entry_position)),
        ("entry_family", s(value.entry_family.value())),
        ("matchability", s(value.matchability.value())),
        ("exposure", s(value.exposure.value())),
        (
            "unmodeled_reasons",
            Value::Array(
                value
                    .unmodeled_reasons
                    .iter()
                    .map(|r| s(r.value()))
                    .collect(),
            ),
        ),
        ("source_positions", ints(&value.source_positions)),
    ]))
}

/// py: `_project_explain/json_v1.py:752`
pub fn _catalog_exact_group_to_json_value(
    value: &ProjectExplainExtensionCatalogExactGroupEvidence,
) -> R {
    value.__post_init__()?;
    Ok(obj(vec![
        ("position", int(value.position)),
        ("state", s(value.state.value())),
        (
            "entries",
            list(&value.entries, |e| _catalog_entry_evidence_to_json_value(e))?,
        ),
    ]))
}

/// py: `_project_explain/json_v1.py:768`
pub fn _catalog_completeness_claim_to_json_value(
    value: &ProjectExplainExtensionCatalogCompletenessClaim,
) -> R {
    value.__post_init__()?;
    Ok(obj(vec![
        ("position", int(value.position)),
        ("kind", s(value.kind.value())),
        ("source_positions", ints(&value.source_positions)),
    ]))
}

/// py: `_project_explain/json_v1.py:782`
pub fn _catalog_completeness_to_json_value(
    value: &ProjectExplainExtensionCatalogCompletenessEvidence,
) -> R {
    value.__post_init__()?;
    Ok(obj(vec![
        ("position", int(value.position)),
        ("state", s(value.state.value())),
        (
            "claims",
            list(&value.claims, |c| {
                _catalog_completeness_claim_to_json_value(c)
            })?,
        ),
    ]))
}

/// py: `_project_explain/json_v1.py:798`
pub fn _extension_requirement_evidence_to_json_value(
    value: &ProjectExplainExtensionRequirementEvidence,
) -> R {
    value.__post_init__()?;
    Ok(obj(vec![
        ("requirement_position", int(value.requirement_position)),
        (
            "selector",
            _catalog_selector_to_json_value(&value.selector)?,
        ),
        ("bridged_database_family", s(&value.bridged_database_family)),
        (
            "selection",
            _catalog_selection_to_json_value(&value.selection)?,
        ),
        (
            "selected_catalog_position",
            opt_int(value.selected_catalog_position),
        ),
        (
            "exact_group",
            opt(
                value.exact_group.as_deref(),
                _catalog_exact_group_to_json_value,
            )?,
        ),
        (
            "unmodeled_blockers",
            list(&value.unmodeled_blockers, |b| {
                _catalog_entry_evidence_to_json_value(b)
            })?,
        ),
        (
            "completeness",
            opt(
                value.completeness.as_deref(),
                _catalog_completeness_to_json_value,
            )?,
        ),
    ]))
}

/// py: `_project_explain/json_v1.py:830`
pub fn _catalog_context_to_json_value(value: &ProjectExplainExtensionCatalogContextEvidence) -> R {
    value.__post_init__()?;
    Ok(obj(vec![
        ("package_position", int(value.package_position)),
        ("target_position", int(value.target_position)),
        (
            "collection",
            _requirement_collection_identity_to_json_value(&value.collection)?,
        ),
        (
            "catalogs",
            list(&value.catalogs, |c| _catalog_summary_to_json_value(c))?,
        ),
        (
            "requirements",
            list(&value.requirements, |r| {
                _extension_requirement_evidence_to_json_value(r)
            })?,
        ),
    ]))
}

/// py: `_project_explain/json_v1.py:850`
pub fn _catalog_evidence_projection_to_json_value(
    value: &ProjectExplainExtensionCatalogEvidenceProjection,
) -> R {
    value.__post_init__()?;
    Ok(obj(vec![(
        "contexts",
        list(&value.contexts, |c| _catalog_context_to_json_value(c))?,
    )]))
}

/// py: `_project_explain/json_v1.py:861`
pub fn _definite_gap_to_json_value(value: &ProjectExplainDefiniteGap) -> R {
    value.__post_init__()?;
    Ok(obj(vec![
        ("target_position", int(value.target_position)),
        ("status", s(value.status.value())),
    ]))
}

/// py: `_project_explain/json_v1.py:873`
pub fn _requirement_portability_to_json_value(value: &ProjectExplainRequirementPortability) -> R {
    value.__post_init__()?;
    Ok(obj(vec![
        ("requirement_position", int(value.requirement_position)),
        ("classification", s(value.classification.value())),
        ("reason", opt_s(value.reason.map(|reason| reason.value()))),
        (
            "definite_gaps",
            list(&value.definite_gaps, |g| _definite_gap_to_json_value(g))?,
        ),
    ]))
}

/// py: `_project_explain/json_v1.py:888`
pub fn _project_portability_to_json_value(value: &ProjectExplainProjectPortability) -> R {
    value.__post_init__()?;
    Ok(obj(vec![
        ("classification", s(value.classification.value())),
        ("reason", opt_s(value.reason.map(|reason| reason.value()))),
        ("requirements_evaluated", int(value.requirements_evaluated)),
        (
            "requirements",
            list(&value.requirements, |r| {
                _requirement_portability_to_json_value(r)
            })?,
        ),
    ]))
}

/// py: `_project_explain/json_v1.py:903`
pub fn _artifact_reference_to_json_value(value: &ProjectExplainArtifactReference) -> R {
    value.__post_init__()?;
    Ok(obj(vec![
        ("kind", s(value.kind.value())),
        ("positions", ints(&value.positions)),
    ]))
}

/// py: `_project_explain/json_v1.py:914`
pub fn _requirement_target_explanation_to_json_value(
    value: &ProjectExplainRequirementTargetExplanation,
) -> R {
    value.__post_init__()?;
    Ok(obj(vec![
        ("target", _artifact_reference_to_json_value(&value.target)?),
        (
            "evaluation",
            _artifact_reference_to_json_value(&value.evaluation)?,
        ),
        (
            "matrix_cell",
            _artifact_reference_to_json_value(&value.matrix_cell)?,
        ),
        (
            "extension_evidence",
            opt(
                value.extension_evidence.as_deref(),
                _artifact_reference_to_json_value,
            )?,
        ),
        (
            "source_evidence",
            list(&value.source_evidence, |r| {
                _artifact_reference_to_json_value(r)
            })?,
        ),
    ]))
}

/// py: `_project_explain/json_v1.py:937`
pub fn _requirement_explanation_to_json_value(value: &ProjectExplainRequirementExplanation) -> R {
    value.__post_init__()?;
    Ok(obj(vec![
        (
            "request",
            _artifact_reference_to_json_value(&value.request)?,
        ),
        (
            "declared_by",
            _artifact_reference_to_json_value(&value.declared_by)?,
        ),
        (
            "requested_by",
            _artifact_reference_to_json_value(&value.requested_by)?,
        ),
        (
            "targets",
            list(&value.targets, |t| {
                _requirement_target_explanation_to_json_value(t)
            })?,
        ),
        (
            "portability",
            _artifact_reference_to_json_value(&value.portability)?,
        ),
    ]))
}

/// py: `_project_explain/json_v1.py:956`
pub fn _payload_to_json_value(value: &ProjectExplainPayload) -> R {
    value.__post_init__()?;
    Ok(obj(vec![
        (
            "package_requirements",
            _package_requirement_projection_to_json_value(&value.package_requirements)?,
        ),
        (
            "compatibility",
            _requirement_target_matrix_to_json_value(&value.compatibility)?,
        ),
        (
            "extension_catalog_evidence",
            _catalog_evidence_projection_to_json_value(&value.extension_catalog_evidence)?,
        ),
        (
            "portability",
            _project_portability_to_json_value(&value.portability)?,
        ),
        (
            "requirement_explanations",
            list(&value.requirement_explanations, |e| {
                _requirement_explanation_to_json_value(e)
            })?,
        ),
    ]))
}
