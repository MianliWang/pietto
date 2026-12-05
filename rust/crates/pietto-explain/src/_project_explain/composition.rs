//! Mirror of `pietto._project_explain.composition` (`src/pietto/_project_explain/composition.py`, 652 lines; Pietto 191f0eed).

use std::collections::HashSet;
use std::sync::Arc;

use pietto_semantic::semantic::capability_facts::CapabilityDomain;
use pyvalue::PyError;

use crate::_project_explain::compatibility_matrix_projection::{
    ProjectExplainEvaluatedTarget, ProjectExplainEvaluationState, ProjectExplainMatrixCell,
    ProjectExplainPackageTargetEvaluation, ProjectExplainRequirementTargetMatrix,
};
use crate::_project_explain::extension_catalog_evidence_projection::{
    ProjectExplainExtensionCatalogContextEvidence,
    ProjectExplainExtensionCatalogEvidenceProjection,
    ProjectExplainExtensionCatalogSourceOccurrence, ProjectExplainExtensionCatalogSummary,
    ProjectExplainExtensionRequirementEvidence,
};
use crate::_project_explain::model::{post, require, str_enum, value_error};
use crate::_project_explain::package_requirement_projection::{
    _require_position, ProjectExplainPackage, ProjectExplainPackageRequirementProjection,
    ProjectExplainRequirementRequest,
};
use crate::_project_explain::portability_projection::{
    _derive_project_portability, _require_projection_alignment, ProjectExplainProjectPortability,
    ProjectExplainRequirementPortability,
};

str_enum!(
    /// py: `_project_explain/composition.py:31`
    ProjectExplainArtifactReferenceKind {
        Package = "package",
        Requirement = "requirement",
        Target = "target",
        PackageTargetEvaluation = "package_target_evaluation",
        MatrixCell = "matrix_cell",
        ExtensionCatalogContext = "extension_catalog_context",
        ExtensionCatalog = "extension_catalog",
        ExtensionCatalogSource = "extension_catalog_source",
        ExtensionRequirementEvidence = "extension_requirement_evidence",
        RequirementPortability = "requirement_portability",
        ProjectPortability = "project_portability",
    }
);

/// py: `_project_explain/composition.py:45` (`_REFERENCE_ARITIES`)
pub fn _reference_arity(kind: ProjectExplainArtifactReferenceKind) -> usize {
    use ProjectExplainArtifactReferenceKind as K;
    match kind {
        K::Package | K::Requirement | K::Target | K::RequirementPortability => 1,
        K::PackageTargetEvaluation | K::MatrixCell | K::ExtensionCatalogContext => 2,
        K::ExtensionCatalog | K::ExtensionRequirementEvidence => 3,
        K::ExtensionCatalogSource => 4,
        K::ProjectPortability => 0,
    }
}

/// py: `_project_explain/composition.py:60`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectExplainArtifactReference {
    pub kind: ProjectExplainArtifactReferenceKind,
    pub positions: Vec<i64>,
}
impl ProjectExplainArtifactReference {
    /// py: line 65
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_reference_shape(self)
    }
}

fn reference(
    kind: ProjectExplainArtifactReferenceKind,
    positions: &[i64],
) -> Result<Arc<ProjectExplainArtifactReference>, PyError> {
    Ok(post!(ProjectExplainArtifactReference {
        kind,
        positions: positions.to_vec(),
    }))
}

/// py: `_project_explain/composition.py:69`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectExplainRequirementTargetExplanation {
    pub target: Arc<ProjectExplainArtifactReference>,
    pub evaluation: Arc<ProjectExplainArtifactReference>,
    pub matrix_cell: Arc<ProjectExplainArtifactReference>,
    pub extension_evidence: Option<Arc<ProjectExplainArtifactReference>>,
    pub source_evidence: Vec<Arc<ProjectExplainArtifactReference>>,
}
impl ProjectExplainRequirementTargetExplanation {
    /// py: line 76
    pub fn __post_init__(&self) -> Result<(), PyError> {
        use ProjectExplainArtifactReferenceKind as K;
        _require_reference_kind(&self.target, K::Target, "target explanation target")?;
        _require_reference_kind(
            &self.evaluation,
            K::PackageTargetEvaluation,
            "target explanation evaluation",
        )?;
        _require_reference_kind(
            &self.matrix_cell,
            K::MatrixCell,
            "target explanation matrix cell",
        )?;
        if let Some(evidence) = &self.extension_evidence {
            _require_reference_kind(
                evidence,
                K::ExtensionRequirementEvidence,
                "target explanation extension evidence",
            )?;
        }
        for source in &self.source_evidence {
            _require_reference_kind(
                source,
                K::ExtensionCatalogSource,
                "target explanation source evidence",
            )?;
        }
        Ok(())
    }
}

/// py: `_project_explain/composition.py:110`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectExplainRequirementExplanation {
    pub request: Arc<ProjectExplainArtifactReference>,
    pub declared_by: Arc<ProjectExplainArtifactReference>,
    pub requested_by: Arc<ProjectExplainArtifactReference>,
    pub targets: Vec<Arc<ProjectExplainRequirementTargetExplanation>>,
    pub portability: Arc<ProjectExplainArtifactReference>,
}
impl ProjectExplainRequirementExplanation {
    /// py: line 117
    pub fn __post_init__(&self) -> Result<(), PyError> {
        use ProjectExplainArtifactReferenceKind as K;
        _require_reference_kind(
            &self.request,
            K::Requirement,
            "requirement explanation request",
        )?;
        _require_reference_kind(
            &self.declared_by,
            K::Package,
            "requirement explanation declaring package",
        )?;
        _require_reference_kind(
            &self.requested_by,
            K::Package,
            "requirement explanation requesting package",
        )?;
        _require_reference_kind(
            &self.portability,
            K::RequirementPortability,
            "requirement explanation portability",
        )
    }
}

/// py: `_project_explain/composition.py:145`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectExplainPayload {
    pub package_requirements: Arc<ProjectExplainPackageRequirementProjection>,
    pub compatibility: Arc<ProjectExplainRequirementTargetMatrix>,
    pub extension_catalog_evidence: Arc<ProjectExplainExtensionCatalogEvidenceProjection>,
    pub portability: Arc<ProjectExplainProjectPortability>,
    pub requirement_explanations: Vec<Arc<ProjectExplainRequirementExplanation>>,
}
impl ProjectExplainPayload {
    /// py: line 152: every check is an exact-type check, the Rust types.
    pub fn __post_init__(&self) -> Result<(), PyError> {
        Ok(())
    }
}

/// What `_resolve_project_explain_reference` returns (Python `object`).
#[derive(Debug, Clone, Copy)]
pub enum ResolvedReference<'a> {
    Package(&'a ProjectExplainPackage),
    Requirement(&'a ProjectExplainRequirementRequest),
    Target(&'a ProjectExplainEvaluatedTarget),
    PackageTargetEvaluation(&'a ProjectExplainPackageTargetEvaluation),
    MatrixCell(&'a ProjectExplainMatrixCell),
    ExtensionCatalogContext(&'a ProjectExplainExtensionCatalogContextEvidence),
    ExtensionCatalog(&'a ProjectExplainExtensionCatalogSummary),
    ExtensionCatalogSource(&'a ProjectExplainExtensionCatalogSourceOccurrence),
    ExtensionRequirementEvidence(&'a ProjectExplainExtensionRequirementEvidence),
    RequirementPortability(&'a ProjectExplainRequirementPortability),
    ProjectPortability(&'a ProjectExplainProjectPortability),
}

/// py: `_project_explain/composition.py:187`
pub fn _resolve_project_explain_reference<'a>(
    payload: &'a ProjectExplainPayload,
    reference: &ProjectExplainArtifactReference,
) -> Result<ResolvedReference<'a>, PyError> {
    use ProjectExplainArtifactReferenceKind as K;
    use ResolvedReference as R;
    _require_reference_shape(reference)?;
    let p = &reference.positions;
    let packages = &payload.package_requirements.packages;
    let compatibility = &payload.compatibility;
    Ok(match reference.kind {
        K::Package => {
            let package = _at(packages, p[0], "package")?;
            require(
                package.position == p[0],
                "Package references require exact position authority.",
            )?;
            R::Package(package)
        }
        K::Requirement => {
            let requirement = _at(
                &payload.package_requirements.requirements,
                p[0],
                "requirement",
            )?;
            require(
                requirement.position == p[0],
                "Requirement references require exact position authority.",
            )?;
            R::Requirement(requirement)
        }
        K::Target => {
            let target = _at(&compatibility.targets, p[0], "target")?;
            require(
                target.position == p[0],
                "Target references require exact position authority.",
            )?;
            R::Target(target)
        }
        K::PackageTargetEvaluation => {
            let (package_position, target_position) = (p[0], p[1]);
            _at(packages, package_position, "package")?;
            _at(&compatibility.targets, target_position, "target")?;
            let target_count = compatibility.targets.len() as i64;
            let evaluation = _at(
                &compatibility.package_target_evaluations,
                package_position * target_count + target_position,
                "package-target evaluation",
            )?;
            require(
                evaluation.package_position == package_position
                    && evaluation.target_position == target_position,
                "Package-target evaluation references require exact matrix order.",
            )?;
            R::PackageTargetEvaluation(evaluation)
        }
        K::MatrixCell => {
            let row = _at(&compatibility.rows, p[0], "matrix row")?;
            let cell = _at(&row.cells, p[1], "matrix cell")?;
            require(
                row.requirement_position == p[0] && cell.target_position == p[1],
                "Matrix-cell references require exact matrix order.",
            )?;
            R::MatrixCell(cell)
        }
        K::ExtensionCatalogContext => {
            R::ExtensionCatalogContext(_extension_context(payload, p[0], p[1])?)
        }
        K::ExtensionCatalog => {
            let context = _extension_context(payload, p[0], p[1])?;
            let catalog = _at(&context.catalogs, p[2], "extension catalog")?;
            require(
                catalog.position == p[2],
                "Extension catalog references require exact order.",
            )?;
            R::ExtensionCatalog(catalog)
        }
        K::ExtensionCatalogSource => {
            let context = _extension_context(payload, p[0], p[1])?;
            let catalog = _at(&context.catalogs, p[2], "extension catalog")?;
            let source = _at(
                &catalog.source_occurrences,
                p[3],
                "extension catalog source",
            )?;
            require(
                catalog.position == p[2] && source.position == p[3],
                "Extension catalog source references require exact order.",
            )?;
            R::ExtensionCatalogSource(source)
        }
        K::ExtensionRequirementEvidence => {
            let context = _extension_context(payload, p[0], p[1])?;
            let matches: Vec<_> = context
                .requirements
                .iter()
                .filter(|requirement| requirement.requirement_position == p[2])
                .collect();
            require(
                matches.len() == 1,
                "Extension requirement references require one exact evidence record.",
            )?;
            R::ExtensionRequirementEvidence(matches[0])
        }
        K::RequirementPortability => {
            let portability = _at(
                &payload.portability.requirements,
                p[0],
                "requirement portability",
            )?;
            require(
                portability.requirement_position == p[0],
                "Requirement portability references require exact order.",
            )?;
            R::RequirementPortability(portability)
        }
        K::ProjectPortability => R::ProjectPortability(&payload.portability),
    })
}

/// py: `_project_explain/composition.py:299`
pub fn _compose_project_explain_payload(
    package_requirements: &Arc<ProjectExplainPackageRequirementProjection>,
    compatibility: &Arc<ProjectExplainRequirementTargetMatrix>,
    extension_catalog_evidence: &Arc<ProjectExplainExtensionCatalogEvidenceProjection>,
    portability: &Arc<ProjectExplainProjectPortability>,
) -> Result<Arc<ProjectExplainPayload>, PyError> {
    _require_projection_alignment(package_requirements, compatibility)?;
    require(
        **portability == *_derive_project_portability(package_requirements, compatibility)?,
        "Slice 7 requires the canonical Slice 6 portability result.",
    )?;
    _validate_extension_cross_section(
        package_requirements,
        compatibility,
        extension_catalog_evidence,
    )?;
    let explanations = package_requirements
        .requirements
        .iter()
        .map(|request| {
            _build_requirement_explanation(request, compatibility, extension_catalog_evidence)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let payload = post!(ProjectExplainPayload {
        package_requirements: Arc::clone(package_requirements),
        compatibility: Arc::clone(compatibility),
        extension_catalog_evidence: Arc::clone(extension_catalog_evidence),
        portability: Arc::clone(portability),
        requirement_explanations: explanations,
    });
    _validate_generated_references(&payload)?;
    Ok(payload)
}

/// py: `_project_explain/composition.py:340`
pub fn _build_requirement_explanation(
    request: &ProjectExplainRequirementRequest,
    compatibility: &ProjectExplainRequirementTargetMatrix,
    extension_catalog_evidence: &ProjectExplainExtensionCatalogEvidenceProjection,
) -> Result<Arc<ProjectExplainRequirementExplanation>, PyError> {
    use ProjectExplainArtifactReferenceKind as K;
    let mut target_explanations = Vec::new();
    for target in &compatibility.targets {
        let cell = &compatibility.rows[request.position as usize].cells[target.position as usize];
        let mut extension_reference = None;
        let mut source_references = Vec::new();
        if request.key.domain == CapabilityDomain::ExtensionSignature
            && cell.state == ProjectExplainEvaluationState::Checked
        {
            let matches = _matching_extension_evidence(
                extension_catalog_evidence,
                request.declared_by,
                target.position,
                request.position,
            );
            require(
                matches.len() == 1,
                "Checked extension cells require one exact evidence record.",
            )?;
            let (context, evidence) = matches[0];
            extension_reference = Some(reference(
                K::ExtensionRequirementEvidence,
                &[request.declared_by, target.position, request.position],
            )?);
            source_references = _source_references(context, evidence)?;
        }
        target_explanations.push(post!(ProjectExplainRequirementTargetExplanation {
            target: reference(K::Target, &[target.position])?,
            evaluation: reference(
                K::PackageTargetEvaluation,
                &[request.declared_by, target.position]
            )?,
            matrix_cell: reference(K::MatrixCell, &[request.position, target.position])?,
            extension_evidence: extension_reference,
            source_evidence: source_references,
        }));
    }
    Ok(post!(ProjectExplainRequirementExplanation {
        request: reference(K::Requirement, &[request.position])?,
        declared_by: reference(K::Package, &[request.declared_by])?,
        requested_by: reference(K::Package, &[request.requested_by])?,
        targets: target_explanations,
        portability: reference(K::RequirementPortability, &[request.position])?,
    }))
}

/// py: `_project_explain/composition.py:411`
pub fn _validate_extension_cross_section(
    package_requirements: &ProjectExplainPackageRequirementProjection,
    compatibility: &ProjectExplainRequirementTargetMatrix,
    projection: &ProjectExplainExtensionCatalogEvidenceProjection,
) -> Result<(), PyError> {
    let mut previous: Option<(i64, i64)> = None;
    for context in &projection.contexts {
        let coordinate = (context.package_position, context.target_position);
        require(
            previous.is_none_or(|previous| coordinate > previous),
            "Extension catalog contexts must retain package by target order.",
        )?;
        previous = Some(coordinate);
        _at(
            &package_requirements.packages,
            context.package_position,
            "catalog context package",
        )?;
        _at(
            &compatibility.targets,
            context.target_position,
            "catalog context target",
        )?;
        let collections = package_requirements
            .requirement_collections
            .iter()
            .filter(|collection| {
                collection.declared_by == context.package_position
                    && collection.identity == context.collection
            })
            .count();
        require(
            collections == 1,
            "Extension catalog contexts require one exact Slice 3 collection.",
        )?;
        let dense = |positions: &mut dyn Iterator<Item = i64>| {
            positions
                .enumerate()
                .all(|(index, position)| position == index as i64)
        };
        require(
            dense(&mut context.catalogs.iter().map(|c| c.position)),
            "Extension catalogs must retain dense context order.",
        )?;
        for catalog in &context.catalogs {
            require(
                dense(&mut catalog.source_occurrences.iter().map(|s| s.position)),
                "Extension catalog sources must retain dense occurrence order.",
            )?;
        }
        for evidence in &context.requirements {
            let request = _at(
                &package_requirements.requirements,
                evidence.requirement_position,
                "extension requirement",
            )?;
            require(
                request.key.domain == CapabilityDomain::ExtensionSignature
                    && request.declared_by == context.package_position
                    && request.collection == context.collection,
                "Extension evidence must name its exact Slice 3 request context.",
            )?;
            let cell = &compatibility.rows[request.position as usize].cells
                [context.target_position as usize];
            require(
                cell.state == ProjectExplainEvaluationState::Checked,
                "Non-checked cells forbid extension evidence.",
            )?;
            if let Some(selected) = evidence.selected_catalog_position {
                let catalog = _at(&context.catalogs, selected, "selected extension catalog")?;
                require(
                    catalog.position == selected,
                    "Selected catalog positions must retain order.",
                )?;
            }
        }
    }
    for request in &package_requirements.requirements {
        for target in &compatibility.targets {
            let matches = _matching_extension_evidence(
                projection,
                request.declared_by,
                target.position,
                request.position,
            );
            let cell =
                &compatibility.rows[request.position as usize].cells[target.position as usize];
            let expected = request.key.domain == CapabilityDomain::ExtensionSignature
                && cell.state == ProjectExplainEvaluationState::Checked;
            require(
                !expected || matches.len() == 1,
                "Checked extension cells require complete Slice 5 evidence.",
            )?;
            require(
                expected || matches.is_empty(),
                "Blocked or non-extension cells forbid Slice 5 evidence.",
            )?;
        }
    }
    Ok(())
}

/// py: `_project_explain/composition.py:508`
pub fn _matching_extension_evidence(
    projection: &ProjectExplainExtensionCatalogEvidenceProjection,
    package_position: i64,
    target_position: i64,
    requirement_position: i64,
) -> Vec<(
    &ProjectExplainExtensionCatalogContextEvidence,
    &ProjectExplainExtensionRequirementEvidence,
)> {
    // ponytail: linear scans suit local artifacts; index if projection scale matters.
    projection
        .contexts
        .iter()
        .filter(|context| {
            context.package_position == package_position
                && context.target_position == target_position
        })
        .flat_map(|context| {
            context
                .requirements
                .iter()
                .filter(|evidence| evidence.requirement_position == requirement_position)
                .map(move |evidence| (&**context, &**evidence))
        })
        .collect()
}

/// py: `_project_explain/composition.py:530`
pub fn _source_references(
    context: &ProjectExplainExtensionCatalogContextEvidence,
    evidence: &ProjectExplainExtensionRequirementEvidence,
) -> Result<Vec<Arc<ProjectExplainArtifactReference>>, PyError> {
    let source_positions: Vec<i64> = evidence
        .exact_group
        .iter()
        .flat_map(|group| group.entries.iter())
        .chain(&evidence.unmodeled_blockers)
        .flat_map(|entry| entry.source_positions.iter().copied())
        .chain(
            evidence
                .completeness
                .iter()
                .flat_map(|completeness| completeness.claims.iter())
                .flat_map(|claim| claim.source_positions.iter().copied()),
        )
        .collect();
    if source_positions.is_empty() {
        return Ok(Vec::new());
    }
    let Some(selected) = evidence.selected_catalog_position else {
        return Err(value_error(
            "Source evidence requires a selected extension catalog.",
        ));
    };
    let referenced: HashSet<(i64, i64)> = source_positions
        .iter()
        .map(|position| (selected, *position))
        .collect();
    let mut references = Vec::new();
    for catalog in &context.catalogs {
        for source in &catalog.source_occurrences {
            if referenced.contains(&(catalog.position, source.position)) {
                references.push(reference(
                    ProjectExplainArtifactReferenceKind::ExtensionCatalogSource,
                    &[
                        context.package_position,
                        context.target_position,
                        catalog.position,
                        source.position,
                    ],
                )?);
            }
        }
    }
    require(
        references.len() == referenced.len(),
        "Source evidence must resolve to exact catalog occurrences.",
    )?;
    Ok(references)
}

/// py: `_project_explain/composition.py:574`
pub fn _validate_generated_references(payload: &ProjectExplainPayload) -> Result<(), PyError> {
    for explanation in &payload.requirement_explanations {
        for reference in [
            &explanation.request,
            &explanation.declared_by,
            &explanation.requested_by,
            &explanation.portability,
        ] {
            _resolve_project_explain_reference(payload, reference)?;
        }
        for target in &explanation.targets {
            for reference in [&target.target, &target.evaluation, &target.matrix_cell]
                .into_iter()
                .chain(&target.extension_evidence)
                .chain(&target.source_evidence)
            {
                _resolve_project_explain_reference(payload, reference)?;
            }
        }
    }
    _resolve_project_explain_reference(
        payload,
        &ProjectExplainArtifactReference {
            kind: ProjectExplainArtifactReferenceKind::ProjectPortability,
            positions: Vec::new(),
        },
    )?;
    Ok(())
}

/// py: `_project_explain/composition.py:603`
pub fn _extension_context(
    payload: &ProjectExplainPayload,
    package_position: i64,
    target_position: i64,
) -> Result<&ProjectExplainExtensionCatalogContextEvidence, PyError> {
    let matches: Vec<_> = payload
        .extension_catalog_evidence
        .contexts
        .iter()
        .filter(|context| {
            context.package_position == package_position
                && context.target_position == target_position
        })
        .collect();
    require(
        matches.len() == 1,
        "Extension context references require one exact context.",
    )?;
    Ok(matches[0])
}

/// py: `_project_explain/composition.py:618` (the exact-type check is the Rust type)
pub fn _require_reference_kind(
    reference: &ProjectExplainArtifactReference,
    kind: ProjectExplainArtifactReferenceKind,
    label: &str,
) -> Result<(), PyError> {
    require(
        reference.kind == kind,
        &format!("Project Explain {label} has the wrong reference kind."),
    )
}

/// py: `_project_explain/composition.py:629`
pub fn _require_reference_shape(
    reference: &ProjectExplainArtifactReference,
) -> Result<(), PyError> {
    for position in &reference.positions {
        _require_position(*position, "artifact reference position")?;
    }
    require(
        reference.positions.len() == _reference_arity(reference.kind),
        "Artifact reference arity disagrees with its kind.",
    )
}

/// py: `_project_explain/composition.py:640`
pub fn _at<'a, T>(values: &'a [Arc<T>], position: i64, label: &str) -> Result<&'a T, PyError> {
    _require_position(position, label)?;
    values
        .get(position as usize)
        .map(|value| &**value)
        .ok_or_else(|| value_error(format!("Project Explain {label} position is out of range.")))
}
