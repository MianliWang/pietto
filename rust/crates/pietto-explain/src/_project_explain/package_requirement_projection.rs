//! Mirror of `pietto._project_explain.package_requirement_projection` (`src/pietto/_project_explain/package_requirement_projection.py`, 793 lines; Pietto 191f0eed).
//!
//! The exact-type and tuple checks are the Rust types; every value and identity check (`is`, here
//! `Arc::ptr_eq` or [`same_package`]) keeps its exception text.

use std::sync::Arc;

use pietto_capability::_project::capability_availability::PackageCapabilityRequirementBinding;
use pietto_capability::_project::capability_inspection::{
    CapabilityInspectionFactSet, CapabilityInspectionFormat, CapabilityInspectionKey,
    CapabilityInspectionPackageRole, CapabilityInspectionRequirement,
    CapabilityInspectionRequirementDeclaration,
};
use pietto_diag::errors::Severity;
use pietto_package::_project::package_inspection::{
    PackageInspection, PackageInspectionAsset, PackageInspectionAssetKind,
    PackageInspectionDependency, PackageInspectionFactSet, PackageInspectionFormat,
    PackageInspectionOutcome, PackageInspectionPackage, PackageInspectionPackageRole,
};
use pietto_package::_project::package_load_plan::{
    DeclaringPackage, DependencyLocatorKind, LoadedPackage, same_package,
};
use pietto_package::_project::package_manifest::PackageCoordinate;
use pietto_semantic::semantic::capability_facts::{CapabilityDomain, CapabilityKey};
use pietto_semantic::semantic::capability_profiles::CapabilityRequirementOccurrence;
use pyvalue::PyError;

use crate::_project_explain::model::{
    ProjectExplainLogicalPath, ProjectExplainLogicalPathKind, ProjectExplainRequirementStage, post,
    require, str_enum, value_error,
};

/// py: `_project_explain/package_requirement_projection.py:50`
pub const _LOWER_HEX: &str = "0123456789abcdef";

str_enum!(
    /// py: `_project_explain/package_requirement_projection.py:53`
    ProjectExplainPackageRole { Root = "root", Dependency = "dependency" }
);

str_enum!(
    /// py: `_project_explain/package_requirement_projection.py:58`
    ProjectExplainPackageAssetKind { ModuleSource = "module_source" }
);

str_enum!(
    /// py: `_project_explain/package_requirement_projection.py:62`
    ProjectExplainDependencyLocatorKind { LocalDirectory = "local_directory" }
);

/// py: `_project_explain/package_requirement_projection.py:67`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectExplainPackageCoordinate {
    pub namespace: String,
    pub name: String,
    pub release: String,
}
impl ProjectExplainPackageCoordinate {
    /// py: line 72
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_non_empty_text(&self.namespace, "package coordinate namespace")?;
        _require_non_empty_text(&self.name, "package coordinate name")?;
        _require_non_empty_text(&self.release, "package coordinate release")
    }
}

/// py: `_project_explain/package_requirement_projection.py:79`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectExplainPackageAsset {
    pub position: i64,
    pub kind: ProjectExplainPackageAssetKind,
    pub path: Arc<ProjectExplainLogicalPath>,
}
impl ProjectExplainPackageAsset {
    /// py: line 85
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_position(self.position, "package asset position")?;
        _require_logical_path(
            &self.path,
            ProjectExplainLogicalPathKind::PackageRelative,
            "package asset path",
        )
    }
}

/// py: `_project_explain/package_requirement_projection.py:96`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectExplainDirectDependency {
    pub position: i64,
    pub target_package_position: i64,
    pub coordinate: Arc<ProjectExplainPackageCoordinate>,
    pub content_digest_pin: String,
    pub locator_kind: ProjectExplainDependencyLocatorKind,
    pub project_path: Arc<ProjectExplainLogicalPath>,
}
impl ProjectExplainDirectDependency {
    /// py: line 105
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_position(self.position, "dependency position")?;
        _require_position(self.target_package_position, "dependency target position")?;
        _require_sha256(&self.content_digest_pin, "dependency content digest pin")?;
        _require_logical_path(
            &self.project_path,
            ProjectExplainLogicalPathKind::ProjectRelative,
            "dependency project path",
        )
    }
}

/// py: `_project_explain/package_requirement_projection.py:121`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectExplainPackage {
    pub position: i64,
    pub role: ProjectExplainPackageRole,
    pub coordinate: Arc<ProjectExplainPackageCoordinate>,
    pub project_path: Arc<ProjectExplainLogicalPath>,
    pub content_digest: String,
    pub assets: Vec<Arc<ProjectExplainPackageAsset>>,
    pub dependencies: Vec<Arc<ProjectExplainDirectDependency>>,
}
impl ProjectExplainPackage {
    /// py: line 131
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_position(self.position, "package position")?;
        _require_logical_path(
            &self.project_path,
            ProjectExplainLogicalPathKind::ProjectRelative,
            "package project path",
        )?;
        _require_sha256(&self.content_digest, "package content digest")?;
        _require_dense_tuple(self.assets.iter().map(|a| a.position), "package assets")?;
        _require_dense_tuple(
            self.dependencies.iter().map(|d| d.position),
            "package dependencies",
        )
    }
}

/// py: `_project_explain/package_requirement_projection.py:156`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectExplainRequirementCollectionIdentity {
    pub namespace: String,
    pub name: String,
}
impl ProjectExplainRequirementCollectionIdentity {
    /// py: line 160
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_non_empty_text(&self.namespace, "requirement namespace")?;
        _require_non_empty_text(&self.name, "requirement name")
    }
}

/// py: `_project_explain/package_requirement_projection.py:166`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectExplainCapabilityKey {
    pub domain: CapabilityDomain,
    pub subject: Option<String>,
    pub operation: Option<String>,
    pub operands: Vec<String>,
    pub context: Option<String>,
    pub dialect: Option<String>,
    pub extension: Option<String>,
}
impl ProjectExplainCapabilityKey {
    /// py: line 175
    pub fn __post_init__(&self) -> Result<(), PyError> {
        let subject =
            _require_optional_nonblank_text(self.subject.as_deref(), "capability subject")?;
        let operation =
            _require_optional_nonblank_text(self.operation.as_deref(), "capability operation")?;
        require(
            subject.is_some() || operation.is_some(),
            "Project Explain capability keys require a subject or operation.",
        )?;
        for operand in &self.operands {
            _require_nonblank_text(operand, "capability operand")?;
        }
        _require_optional_nonblank_text(self.context.as_deref(), "capability context")?;
        let dialect =
            _require_optional_nonblank_text(self.dialect.as_deref(), "capability dialect")?;
        let extension =
            _require_optional_nonblank_text(self.extension.as_deref(), "capability extension")?;
        require(
            extension.is_none() || dialect.is_some(),
            "Project Explain capability extensions require a dialect.",
        )
    }
}

/// py: `_project_explain/package_requirement_projection.py:204`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectExplainRequirementCollection {
    pub declared_by: i64,
    pub requested_by: i64,
    pub package_role: ProjectExplainPackageRole,
    pub identity: Arc<ProjectExplainRequirementCollectionIdentity>,
    pub requirement_positions: Vec<i64>,
}
impl ProjectExplainRequirementCollection {
    /// py: line 212
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_position(self.declared_by, "collection declaring package")?;
        _require_position(self.requested_by, "collection requesting package")?;
        _require_ordered_positions(
            &self.requirement_positions,
            "collection requirement positions",
        )
    }
}

/// py: `_project_explain/package_requirement_projection.py:226`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectExplainRequirementRequest {
    pub position: i64,
    pub stage: ProjectExplainRequirementStage,
    pub declared_by: i64,
    pub requested_by: i64,
    pub package_role: ProjectExplainPackageRole,
    pub collection: Arc<ProjectExplainRequirementCollectionIdentity>,
    pub occurrence_position: i64,
    pub key: Arc<ProjectExplainCapabilityKey>,
}
impl ProjectExplainRequirementRequest {
    /// py: line 237
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_position(self.position, "requirement position")?;
        require(
            self.stage == ProjectExplainRequirementStage::Request,
            "Slice 3 requirements must be REQUEST records.",
        )?;
        _require_position(self.declared_by, "requirement declaring package")?;
        _require_position(self.requested_by, "requirement requesting package")?;
        _require_position(self.occurrence_position, "requirement occurrence position")
    }
}

/// py: `_project_explain/package_requirement_projection.py:257`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectExplainPackageRequirementProjection {
    pub root_package_position: i64,
    pub packages: Vec<Arc<ProjectExplainPackage>>,
    pub requirement_collections: Vec<Arc<ProjectExplainRequirementCollection>>,
    pub requirements: Vec<Arc<ProjectExplainRequirementRequest>>,
}
impl ProjectExplainPackageRequirementProjection {
    /// py: line 264
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_position(self.root_package_position, "root package position")?;
        _require_dense_tuple(self.packages.iter().map(|p| p.position), "packages")?;
        require(
            !self.packages.is_empty(),
            "Project Explain projections require packages.",
        )?;
        require(
            (self.root_package_position as usize) < self.packages.len(),
            "The root package position must name a package.",
        )?;
        let roots: Vec<_> = self
            .packages
            .iter()
            .filter(|package| package.role == ProjectExplainPackageRole::Root)
            .collect();
        require(
            roots.len() == 1 && roots[0].position == self.root_package_position,
            "Project Explain projections require one exact root.",
        )?;
        _validate_dependency_references(&self.packages)?;
        _require_dense_tuple(self.requirements.iter().map(|r| r.position), "requirements")?;
        _validate_requirement_references(
            self.root_package_position,
            &self.packages,
            &self.requirement_collections,
            &self.requirements,
        )
    }
}

/// py: `_project_explain/package_requirement_projection.py:296`
pub fn _project_package_requirement_provenance(
    package_facts: &Arc<PackageInspectionFactSet>,
    capability_facts: &[Arc<CapabilityInspectionFactSet>],
) -> Result<Arc<ProjectExplainPackageRequirementProjection>, PyError> {
    let inspection = _require_package_authority(package_facts)?;
    require(
        capability_facts.len() == inspection.packages.len(),
        "Slice 3 requires one capability fact set per package.",
    )?;
    let bindings = inspection
        .packages
        .iter()
        .zip(capability_facts)
        .map(|(package, facts)| _require_capability_authority(facts, package))
        .collect::<Result<Vec<_>, _>>()?;
    let packages = inspection
        .packages
        .iter()
        .map(|package| _project_package(package))
        .collect::<Result<Vec<_>, _>>()?;
    let root_package_position = packages
        .iter()
        .find(|package| package.role == ProjectExplainPackageRole::Root)
        .map(|package| package.position)
        .expect("StopIteration: Slice 3 found no root package");
    let mut collections = Vec::new();
    let mut requirements: Vec<Arc<ProjectExplainRequirementRequest>> = Vec::new();
    for ((package, facts), binding) in packages.iter().zip(capability_facts).zip(&bindings) {
        let Some(binding) = binding else { continue };
        let identity = post!(ProjectExplainRequirementCollectionIdentity {
            namespace: binding.requirements.identity.namespace.clone(),
            name: binding.requirements.identity.name.clone(),
        });
        let first_position = requirements.len() as i64;
        for private_requirement in &facts.inspection.requirements {
            requirements.push(post!(ProjectExplainRequirementRequest {
                position: requirements.len() as i64,
                stage: ProjectExplainRequirementStage::Request,
                declared_by: package.position,
                requested_by: root_package_position,
                package_role: package.role,
                collection: Arc::clone(&identity),
                occurrence_position: private_requirement.position,
                key: _project_capability_key(&private_requirement.key)?,
            }));
        }
        collections.push(post!(ProjectExplainRequirementCollection {
            declared_by: package.position,
            requested_by: root_package_position,
            package_role: package.role,
            identity,
            requirement_positions: (first_position..requirements.len() as i64).collect(),
        }));
    }
    Ok(post!(ProjectExplainPackageRequirementProjection {
        root_package_position,
        packages,
        requirement_collections: collections,
        requirements,
    }))
}

/// py: `_project_explain/package_requirement_projection.py:378`
pub fn _require_package_authority(
    facts: &PackageInspectionFactSet,
) -> Result<Arc<PackageInspection>, PyError> {
    require(
        Arc::ptr_eq(&facts.inspection, &facts.authority.inspection)
            && Arc::ptr_eq(&facts.canonical_bytes, &facts.authority.canonical_bytes),
        "Slice 3 rejects grafted package inspection authority.",
    )?;
    let inspection = &facts.inspection;
    let plan_result = &inspection.plan_result;
    require(
        inspection.format == PackageInspectionFormat::PackageInspectionV1
            && inspection.outcome == PackageInspectionOutcome::Success
            && Arc::ptr_eq(plan_result, &facts.authority.plan_result)
            && plan_result.plan.is_some()
            && inspection.errors.is_empty()
            && inspection.rejections.is_empty()
            && plan_result.errors.is_empty()
            && plan_result.blockers.is_empty()
            && !plan_result
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.severity == Severity::Error),
        "Slice 3 requires one successful package inspection.",
    )?;
    require(
        inspection.package_count == inspection.packages.len() as i64
            && !inspection.packages.is_empty(),
        "Slice 3 requires exact ordered inspected packages.",
    )?;
    let plan = plan_result.plan.as_ref().expect("asserted above");
    require(
        plan.entries.len() == inspection.packages.len(),
        "Package inspection and load-plan counts must agree.",
    )?;
    for (position, (package, entry)) in inspection.packages.iter().zip(&plan.entries).enumerate() {
        let position = position as i64;
        require(
            package.position == position
                && Arc::ptr_eq(&package.entry, entry)
                && entry.position == position
                && dense(package.assets.iter().map(|asset| asset.position))
                && dense(
                    package
                        .dependencies
                        .iter()
                        .map(|dependency| dependency.position),
                ),
            "Package inspection order must retain exact plan entries.",
        )?;
    }
    let roots: Vec<_> = inspection
        .packages
        .iter()
        .filter(|package| package.role == PackageInspectionPackageRole::Root)
        .collect();
    require(
        roots.len() == 1
            && inspection
                .root_coordinate
                .as_ref()
                .is_some_and(|root| roots[0].coordinate == *root),
        "Package inspection must retain one exact root.",
    )?;
    Ok(Arc::clone(inspection))
}

fn dense(positions: impl Iterator<Item = i64>) -> bool {
    positions
        .enumerate()
        .all(|(index, position)| position == index as i64)
}

pub(crate) fn same_loaded(left: &LoadedPackage, right: &LoadedPackage) -> bool {
    same_package(
        &DeclaringPackage::LoadedPackage(left.clone()),
        &DeclaringPackage::LoadedPackage(right.clone()),
    )
}

/// py: `_project_explain/package_requirement_projection.py:445`
pub fn _require_capability_authority(
    facts: &CapabilityInspectionFactSet,
    package: &PackageInspectionPackage,
) -> Result<Option<Arc<PackageCapabilityRequirementBinding>>, PyError> {
    require(
        Arc::ptr_eq(&facts.inspection, &facts.authority.inspection)
            && Arc::ptr_eq(&facts.canonical_bytes, &facts.authority.canonical_bytes),
        "Slice 3 rejects grafted capability inspection authority.",
    )?;
    let inspection = &facts.inspection;
    require(
        inspection.format == CapabilityInspectionFormat::CapabilityInspectionV1
            && Arc::ptr_eq(&inspection.matrix, &facts.authority.matrix)
            && same_loaded(&inspection.package.package, &package.entry.package)
            && same_loaded(&inspection.matrix.package, &package.entry.package),
        "Capability facts must retain exact package authority order.",
    )?;
    let expected_role = if package.role == PackageInspectionPackageRole::Root {
        CapabilityInspectionPackageRole::Root
    } else {
        CapabilityInspectionPackageRole::Dependency
    };
    let coordinate = &package.coordinate;
    require(
        inspection.package.role == expected_role
            && inspection.package.namespace == coordinate.identity.namespace
            && inspection.package.name == coordinate.identity.name
            && inspection.package.release == coordinate.exact_version
            && inspection.package.content_digest == package.content_digest,
        "Capability and package detached identity must agree exactly.",
    )?;
    let binding = &inspection.matrix.binding;
    if inspection.requirement_declaration == CapabilityInspectionRequirementDeclaration::Undeclared
    {
        require(
            binding.is_none()
                && inspection.requirement_namespace.is_none()
                && inspection.requirement_name.is_none()
                && inspection.requirement_count == 0
                && inspection.requirements.is_empty(),
            "Undeclared capability facts must contain no requirements.",
        )?;
        return Ok(None);
    }
    let valid = inspection.requirement_declaration
        == CapabilityInspectionRequirementDeclaration::Declared
        && binding.as_ref().is_some_and(|binding| {
            same_loaded(&binding.package, &package.entry.package)
                && inspection.requirement_namespace.as_deref()
                    == Some(binding.requirements.identity.namespace.as_str())
                && inspection.requirement_name.as_deref()
                    == Some(binding.requirements.identity.name.as_str())
                && inspection.requirement_count == binding.requirements.occurrences.len() as i64
                && inspection.requirements.len() == binding.requirements.occurrences.len()
        });
    require(
        valid,
        "Declared capability facts require one exact binding.",
    )?;
    let binding = binding.as_ref().expect("checked above");
    for (position, (projected, occurrence)) in inspection
        .requirements
        .iter()
        .zip(&binding.requirements.occurrences)
        .enumerate()
    {
        _require_private_requirement(projected, occurrence, position as i64)?;
    }
    Ok(Some(Arc::clone(binding)))
}

/// py: `_project_explain/package_requirement_projection.py:521`
pub fn _require_private_requirement(
    projected: &CapabilityInspectionRequirement,
    occurrence: &Arc<CapabilityRequirementOccurrence>,
    position: i64,
) -> Result<(), PyError> {
    require(
        projected.position == position
            && occurrence.position == position
            && Arc::ptr_eq(&projected.row.occurrence, occurrence)
            && Arc::ptr_eq(&projected.key.key, &occurrence.key)
            && _inspection_key_matches(&projected.key, &occurrence.key),
        "Capability requirements must retain exact source authority.",
    )
}

/// py: `_project_explain/package_requirement_projection.py:540`
pub fn _inspection_key_matches(projected: &CapabilityInspectionKey, key: &CapabilityKey) -> bool {
    projected.domain == key.domain
        && projected.subject == key.subject
        && projected.operation == key.operation
        && projected.operands == key.operands
        && projected.context == key.context
        && projected.dialect == key.dialect
        && projected.extension == key.extension
}

/// py: `_project_explain/package_requirement_projection.py:554`
pub fn _project_package(
    package: &PackageInspectionPackage,
) -> Result<Arc<ProjectExplainPackage>, PyError> {
    Ok(post!(ProjectExplainPackage {
        position: package.position,
        role: if package.role == PackageInspectionPackageRole::Root {
            ProjectExplainPackageRole::Root
        } else {
            ProjectExplainPackageRole::Dependency
        },
        coordinate: _project_coordinate(&package.coordinate)?,
        project_path: ProjectExplainLogicalPath::new(
            ProjectExplainLogicalPathKind::ProjectRelative,
            &package.project_path,
        )?,
        content_digest: package.content_digest.clone(),
        assets: package
            .assets
            .iter()
            .map(|asset| _project_asset(asset))
            .collect::<Result<_, _>>()?,
        dependencies: package
            .dependencies
            .iter()
            .map(|dependency| _project_dependency(dependency))
            .collect::<Result<_, _>>()?,
    }))
}

/// py: `_project_explain/package_requirement_projection.py:577`
pub fn _project_coordinate(
    coordinate: &PackageCoordinate,
) -> Result<Arc<ProjectExplainPackageCoordinate>, PyError> {
    Ok(post!(ProjectExplainPackageCoordinate {
        namespace: coordinate.identity.namespace.clone(),
        name: coordinate.identity.name.clone(),
        release: coordinate.exact_version.clone(),
    }))
}

/// py: `_project_explain/package_requirement_projection.py:589`
pub fn _project_asset(
    asset: &PackageInspectionAsset,
) -> Result<Arc<ProjectExplainPackageAsset>, PyError> {
    if asset.kind != PackageInspectionAssetKind::ModuleSource {
        return Err(crate::_project_explain::model::type_error(
            "Slice 3 requires exact module-source assets.",
        ));
    }
    Ok(post!(ProjectExplainPackageAsset {
        position: asset.position,
        kind: ProjectExplainPackageAssetKind::ModuleSource,
        path: ProjectExplainLogicalPath::new(
            ProjectExplainLogicalPathKind::PackageRelative,
            &asset.path,
        )?,
    }))
}

/// py: `_project_explain/package_requirement_projection.py:605`
pub fn _project_dependency(
    dependency: &PackageInspectionDependency,
) -> Result<Arc<ProjectExplainDirectDependency>, PyError> {
    if dependency.locator_kind != DependencyLocatorKind::LocalDirectory {
        return Err(crate::_project_explain::model::type_error(
            "Slice 3 requires exact local-directory dependencies.",
        ));
    }
    Ok(post!(ProjectExplainDirectDependency {
        position: dependency.position,
        target_package_position: dependency.target_package_position,
        coordinate: _project_coordinate(&dependency.coordinate)?,
        content_digest_pin: dependency.content_digest_pin.clone(),
        locator_kind: ProjectExplainDependencyLocatorKind::LocalDirectory,
        project_path: ProjectExplainLogicalPath::new(
            ProjectExplainLogicalPathKind::ProjectRelative,
            &dependency.resolved_project_path,
        )?,
    }))
}

/// py: `_project_explain/package_requirement_projection.py:627`
pub fn _project_capability_key(
    key: &CapabilityInspectionKey,
) -> Result<Arc<ProjectExplainCapabilityKey>, PyError> {
    Ok(post!(ProjectExplainCapabilityKey {
        domain: key.domain,
        subject: key.subject.clone(),
        operation: key.operation.clone(),
        operands: key.operands.clone(),
        context: key.context.clone(),
        dialect: key.dialect.clone(),
        extension: key.extension.clone(),
    }))
}

/// py: `_project_explain/package_requirement_projection.py:643`
pub fn _validate_dependency_references(
    packages: &[Arc<ProjectExplainPackage>],
) -> Result<(), PyError> {
    for package in packages {
        for dependency in &package.dependencies {
            require(
                (dependency.target_package_position as usize) < packages.len(),
                "Direct dependencies must name a target package.",
            )?;
            require(
                dependency.target_package_position < package.position,
                "Direct dependencies must preserve dependency-first package order.",
            )?;
            let target = &packages[dependency.target_package_position as usize];
            require(
                dependency.coordinate == target.coordinate
                    && dependency.content_digest_pin == target.content_digest,
                "Direct dependency identity and digest must match its target.",
            )?;
        }
    }
    Ok(())
}

/// py: `_project_explain/package_requirement_projection.py:665`
pub fn _validate_requirement_references(
    root_package_position: i64,
    packages: &[Arc<ProjectExplainPackage>],
    collections: &[Arc<ProjectExplainRequirementCollection>],
    requirements: &[Arc<ProjectExplainRequirementRequest>],
) -> Result<(), PyError> {
    // ponytail: linear scans suit local projections; index if package scale matters.
    for collection in collections {
        require(
            (collection.declared_by as usize) < packages.len(),
            "Requirement collections must name a package.",
        )?;
        let package = &packages[collection.declared_by as usize];
        require(
            collection.requested_by == root_package_position
                && collection.package_role == package.role
                && collections
                    .iter()
                    .filter(|candidate| candidate.declared_by == collection.declared_by)
                    .count()
                    == 1,
            "Requirement collection package references are invalid.",
        )?;
        let owned: Vec<_> = requirements
            .iter()
            .filter(|requirement| {
                requirement.declared_by == collection.declared_by
                    && requirement.collection == collection.identity
            })
            .collect();
        require(
            owned
                .iter()
                .map(|r| r.position)
                .eq(collection.requirement_positions.iter().copied())
                && dense(owned.iter().map(|r| r.occurrence_position)),
            "Requirement collections must retain exact occurrence positions.",
        )?;
    }
    for requirement in requirements {
        require(
            (requirement.declared_by as usize) < packages.len(),
            "Requirements must name a declaring package.",
        )?;
        let package = &packages[requirement.declared_by as usize];
        let matching: Vec<_> = collections
            .iter()
            .filter(|collection| {
                collection.declared_by == requirement.declared_by
                    && collection.identity == requirement.collection
            })
            .collect();
        require(
            requirement.requested_by == root_package_position
                && requirement.package_role == package.role
                && matching.len() == 1
                && matching[0]
                    .requirement_positions
                    .contains(&requirement.position),
            "Requirement package and collection references are invalid.",
        )?;
    }
    Ok(())
}

/// py: `_project_explain/package_requirement_projection.py:726`
pub fn _require_non_empty_text(value: &str, label: &str) -> Result<(), PyError> {
    crate::_project_explain::model::_require_non_empty_text(value, label)
}

/// py: `_project_explain/package_requirement_projection.py:733`: `str.strip()` strips Unicode
/// whitespace, as `char::is_whitespace` (Python's `str.isspace` adds U+001C..U+001F).
pub fn _require_nonblank_text(value: &str, label: &str) -> Result<(), PyError> {
    require(
        value.chars().any(|c| !py_space(c)),
        &format!("Project Explain {label} must be nonblank."),
    )
}

/// Python `str.isspace` for one character.
fn py_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

/// py: `_project_explain/package_requirement_projection.py:740`
pub fn _require_optional_nonblank_text<'a>(
    value: Option<&'a str>,
    label: &str,
) -> Result<Option<&'a str>, PyError> {
    if let Some(value) = value {
        _require_nonblank_text(value, label)?;
    }
    Ok(value)
}

/// py: `_project_explain/package_requirement_projection.py:748`
pub fn _require_position(value: i64, label: &str) -> Result<(), PyError> {
    require(
        value >= 0,
        &format!("Project Explain {label} must be non-negative."),
    )
}

/// py: `_project_explain/package_requirement_projection.py:755`
pub fn _require_sha256(value: &str, label: &str) -> Result<(), PyError> {
    require(
        value.chars().count() == 64 && value.chars().all(|c| _LOWER_HEX.contains(c)),
        &format!("Project Explain {label} must be lowercase SHA-256 text."),
    )
}

/// py: `_project_explain/package_requirement_projection.py:762`
pub fn _require_logical_path(
    value: &ProjectExplainLogicalPath,
    kind: ProjectExplainLogicalPathKind,
    label: &str,
) -> Result<(), PyError> {
    require(
        value.kind == kind,
        &format!("Project Explain {label} has the wrong logical path kind."),
    )
}

/// py: `_project_explain/package_requirement_projection.py:782` (`_require_exact_tuple` is the
/// Rust type): the positions must be `0..len`.
pub fn _require_dense_tuple(
    positions: impl Iterator<Item = i64>,
    label: &str,
) -> Result<(), PyError> {
    require(
        dense(positions),
        &format!("Project Explain {label} positions must be dense and ordered."),
    )
}

/// py: `_project_explain/package_requirement_projection.py:788`
pub fn _require_ordered_positions(values: &[i64], label: &str) -> Result<(), PyError> {
    for value in values {
        _require_position(*value, label)?;
    }
    if values.windows(2).any(|pair| pair[0] >= pair[1]) {
        return Err(value_error(format!(
            "Project Explain {label} must be strictly source ordered."
        )));
    }
    Ok(())
}
