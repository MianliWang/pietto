//! Mirror of `pietto._project.package_inspection` (`src/pietto/_project/package_inspection.py`, 960 lines; Pietto 191f0eed).
//!
//! Private deterministic package inspection and canonical serialization. Python's exact-type
//! guards (`_require_tuple`, `type(..) is not ..`) and `__new__` refusals are the Rust types; the
//! guards a Rust type cannot express (a verified root where a loaded package is required) and
//! every value guard keep their exception text. Python's `is` on packages is
//! [`same_package`]; on manifests, declarations, assets and roots it is `Arc::ptr_eq`.

use std::sync::Arc;

use pietto_diag::errors::{Diagnostic, Severity};
use pietto_observe::_project::package_pure_boundary::{
    PACKAGE_PURE_ABSENT, PackagePureDocument, PackagePureField, PackagePureRecord,
    PackagePureStatus, PackagePureValue, evaluate_package_document, package_pure_enumeration,
    package_pure_integer, package_pure_text,
};
use pietto_project_core::_project::model::{ProjectDiscoveryError, ProjectDiscoveryErrorKind};
use pyvalue::{PyError, PyErrorKind, PyStr};

use crate::_project::package_load_plan::{
    _normalize_dependency_path, _package_catalog, _package_content_digest, _package_coordinate,
    _package_pinned_root, _package_project_path, DeclaringPackage, DependencyLocatorKind,
    LoadedPackage, PackageDependencyEdge, PackageDependencyOccurrence, PackageLoadPlan,
    PackageLoadPlanBlocker, PackageLoadPlanBlockerKind, PackageLoadPlanEntry,
    PackageLoadPlanResult, same_package,
};
use crate::_project::package_manifest::{
    _is_valid_content_digest_pin, PackageCoordinate, PackageModuleSourceAsset,
};
use crate::_project::package_rejection::{
    _diagnose_package_load_result, PackageConflictReason, PackageRejectionDiagnostic,
    PackageRejectionProduct,
};

/// py: `_project/package_inspection.py:58`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PackageInspectionFormat {
    /// `PACKAGE_INSPECTION_V1`
    PackageInspectionV1,
}
impl PackageInspectionFormat {
    pub const ALL: &'static [Self] = &[Self::PackageInspectionV1];
    #[must_use]
    pub fn value(self) -> &'static str {
        match self {
            Self::PackageInspectionV1 => "pietto.package-inspection.v1",
        }
    }
}
impl PartialOrd for PackageInspectionFormat {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for PackageInspectionFormat {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/package_inspection.py:62`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PackageInspectionOutcome {
    /// `SUCCESS`
    Success,
    /// `REJECTED`
    Rejected,
    /// `ERROR`
    Error,
}
impl PackageInspectionOutcome {
    pub const ALL: &'static [Self] = &[Self::Success, Self::Rejected, Self::Error];
    #[must_use]
    pub fn value(self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::Rejected => "rejected",
            Self::Error => "error",
        }
    }
}
impl PartialOrd for PackageInspectionOutcome {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for PackageInspectionOutcome {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/package_inspection.py:68`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PackageInspectionPackageRole {
    /// `DEPENDENCY`
    Dependency,
    /// `ROOT`
    Root,
}
impl PackageInspectionPackageRole {
    pub const ALL: &'static [Self] = &[Self::Dependency, Self::Root];
    #[must_use]
    pub fn value(self) -> &'static str {
        match self {
            Self::Dependency => "dependency",
            Self::Root => "root",
        }
    }
}
impl PartialOrd for PackageInspectionPackageRole {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for PackageInspectionPackageRole {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/package_inspection.py:73`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PackageInspectionAssetKind {
    /// `MODULE_SOURCE`
    ModuleSource,
}
impl PackageInspectionAssetKind {
    pub const ALL: &'static [Self] = &[Self::ModuleSource];
    #[must_use]
    pub fn value(self) -> &'static str {
        match self {
            Self::ModuleSource => "module_source",
        }
    }
}
impl PartialOrd for PackageInspectionAssetKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for PackageInspectionAssetKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/package_inspection.py:78`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PackageInspectionAsset {
    pub position: i64,
    pub kind: PackageInspectionAssetKind,
    pub path: String,
    pub asset: Arc<PackageModuleSourceAsset>,
}

/// py: `_project/package_inspection.py:89`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PackageInspectionDependency {
    pub position: i64,
    pub coordinate: Arc<PackageCoordinate>,
    pub content_digest_pin: String,
    pub locator_kind: DependencyLocatorKind,
    pub authored_path: String,
    pub resolved_project_path: String,
    pub target_package_position: i64,
    pub edge: Arc<PackageDependencyEdge>,
}

/// py: `_project/package_inspection.py:106`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PackageInspectionPackage {
    pub position: i64,
    pub role: PackageInspectionPackageRole,
    pub coordinate: Arc<PackageCoordinate>,
    pub project_path: String,
    pub content_digest: String,
    pub assets: Vec<Arc<PackageInspectionAsset>>,
    pub dependencies: Vec<Arc<PackageInspectionDependency>>,
    pub entry: Arc<PackageLoadPlanEntry>,
}

/// py: `_project/package_inspection.py:121`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PackageInspectionError {
    pub position: i64,
    pub kind: ProjectDiscoveryErrorKind,
    pub message: String,
    pub path: Option<pyvalue::PyStr>,
    pub error: Arc<ProjectDiscoveryError>,
}

/// py: `_project/package_inspection.py:133`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PackageInspectionDiagnostic {
    pub position: i64,
    pub code: String,
    pub severity: Severity,
    pub message: pyvalue::PyStr,
    pub path: Option<pyvalue::PyStr>,
    pub line: i64,
    pub column: i64,
    pub end_line: Option<i64>,
    pub end_column: Option<i64>,
    pub suggestion: Option<pyvalue::PyStr>,
    pub diagnostic: Arc<Diagnostic>,
}

/// py: `_project/package_inspection.py:153`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PackageInspectionRejectionOccurrence {
    pub position: i64,
    pub dependency_position: i64,
    pub declaring_coordinate: Arc<PackageCoordinate>,
    pub declaring_project_path: String,
    pub declaring_content_digest: String,
    pub coordinate: Arc<PackageCoordinate>,
    pub content_digest_pin: String,
    pub locator_kind: DependencyLocatorKind,
    pub authored_path: String,
    pub resolved_project_path: String,
    pub occurrence: Arc<PackageDependencyOccurrence>,
}

/// py: `_project/package_inspection.py:175`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PackageInspectionRejection {
    pub position: i64,
    pub kind: PackageLoadPlanBlockerKind,
    pub conflict_reasons: Vec<PackageConflictReason>,
    pub occurrences: Vec<Arc<PackageInspectionRejectionOccurrence>>,
    pub message: String,
    pub diagnostic: Arc<PackageRejectionDiagnostic>,
}

/// py: `_project/package_inspection.py:192`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PackageInspection {
    pub format: PackageInspectionFormat,
    pub outcome: PackageInspectionOutcome,
    pub root_coordinate: Option<Arc<PackageCoordinate>>,
    pub package_count: i64,
    pub packages: Vec<Arc<PackageInspectionPackage>>,
    pub errors: Vec<Arc<PackageInspectionError>>,
    pub diagnostics: Vec<Arc<PackageInspectionDiagnostic>>,
    pub rejections: Vec<Arc<PackageInspectionRejection>>,
    pub plan_result: Arc<PackageLoadPlanResult>,
}

/// py: `_project/package_inspection.py:212`: one exact plan-result authority and all products
/// derived from it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct _PackageInspectionAuthority {
    pub plan_result: Arc<PackageLoadPlanResult>,
    pub rejection_product: Arc<PackageRejectionProduct>,
    pub inspection: Arc<PackageInspection>,
    pub canonical_bytes: Arc<[u8]>,
}
impl _PackageInspectionAuthority {
    /// py: line 235 (`__post_init__`). The rejection product always retains the exact plan
    /// result (`_diagnose_package_load_result` clones the `Arc`).
    pub fn new(plan_result: &Arc<PackageLoadPlanResult>) -> Result<Self, PyError> {
        _validate_plan_result(plan_result)?;
        let rejection_product = Arc::new(_diagnose_package_load_result(plan_result)?);
        let inspection = _derive_package_inspection(plan_result, &rejection_product);
        let canonical_bytes = _serialize_package_inspection(&inspection)?.into();
        Ok(Self {
            plan_result: Arc::clone(plan_result),
            rejection_product,
            inspection,
            canonical_bytes,
        })
    }
}

/// py: `_project/package_inspection.py:254`: one exact private package inspection and its
/// canonical bytes. [`_build_package_inspection_fact_set`] satisfies `__post_init__` by
/// construction; a hand-built fact set runs it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PackageInspectionFactSet {
    pub inspection: Arc<PackageInspection>,
    pub canonical_bytes: Arc<[u8]>,
    pub authority: Arc<_PackageInspectionAuthority>,
}
impl PackageInspectionFactSet {
    /// py: line 265 (the exact-type check is the Rust type; L5, INDEX Q3)
    pub fn __post_init__(&self) -> Result<(), PyError> {
        require(
            Arc::ptr_eq(&self.inspection, &self.authority.inspection),
            "Package inspection facts require the exact derived inspection.",
        )?;
        require(
            Arc::ptr_eq(&self.canonical_bytes, &self.authority.canonical_bytes),
            "Package inspection facts require the exact derived canonical bytes.",
        )
    }
}

/// py: `_project/package_inspection.py:278`: derive one private inspection without reloading or
/// replanning.
pub fn _build_package_inspection_fact_set(
    plan_result: &Arc<PackageLoadPlanResult>,
) -> Result<Arc<PackageInspectionFactSet>, PyError> {
    let authority = Arc::new(_PackageInspectionAuthority::new(plan_result)?);
    Ok(Arc::new(PackageInspectionFactSet {
        inspection: Arc::clone(&authority.inspection),
        canonical_bytes: Arc::clone(&authority.canonical_bytes),
        authority,
    }))
}

fn type_error(message: &str) -> PyError {
    PyError {
        kind: PyErrorKind::TypeError,
        message: message.to_owned(),
    }
}

fn value_error(message: impl Into<String>) -> PyError {
    PyError {
        kind: PyErrorKind::ValueError,
        message: message.into(),
    }
}

fn require(condition: bool, message: &str) -> Result<(), PyError> {
    if condition {
        Ok(())
    } else {
        Err(value_error(message))
    }
}

fn declaring(package: &LoadedPackage) -> DeclaringPackage {
    DeclaringPackage::LoadedPackage(package.clone())
}

fn same_loaded(left: &LoadedPackage, right: &LoadedPackage) -> bool {
    same_package(&declaring(left), &declaring(right))
}

/// py: `_project/package_inspection.py:291`
pub fn _validate_plan_result(plan_result: &PackageLoadPlanResult) -> Result<(), PyError> {
    for diagnostic in &plan_result.diagnostics {
        _validate_diagnostic(diagnostic)?;
    }
    let has_error_diagnostic = plan_result
        .diagnostics
        .iter()
        .any(|diagnostic| diagnostic.severity == Severity::Error);
    let (errors, blockers) = (
        !plan_result.errors.is_empty(),
        !plan_result.blockers.is_empty(),
    );
    if let Some(plan) = &plan_result.plan {
        require(
            !(errors || blockers || has_error_diagnostic),
            "Successful package plans forbid failure evidence.",
        )?;
        return _validate_plan(plan);
    }
    require(
        errors || blockers || has_error_diagnostic,
        "Failed package plans require exact failure evidence.",
    )?;
    require(
        !(errors && blockers),
        "Package errors and blockers are mutually exclusive.",
    )?;
    require(
        !(blockers && has_error_diagnostic),
        "Package blockers forbid parser error diagnostics.",
    )?;
    plan_result
        .blockers
        .iter()
        .try_for_each(|blocker| _validate_blocker(blocker))
}

/// py: `_project/package_inspection.py:320`
pub fn _validate_plan(plan: &PackageLoadPlan) -> Result<(), PyError> {
    let root = LoadedPackage::LoadedRootPackage(Arc::clone(&plan.root_package));
    require(
        plan.entries
            .last()
            .is_some_and(|last| same_loaded(&last.package, &root)),
        "Package plans require the root as their final entry.",
    )?;
    // ponytail: identity scans suit small local plans; index only if size matters.
    for (position, entry) in plan.entries.iter().enumerate() {
        require(
            entry.position == position as i64,
            "Package plan entry positions must be dense and ordered.",
        )?;
        require(
            plan.entries
                .iter()
                .filter(|candidate| same_loaded(&candidate.package, &entry.package))
                .count()
                == 1,
            "Package plans require one entry per exact package.",
        )?;
        require(
            position + 1 == plan.entries.len() || !same_loaded(&entry.package, &root),
            "Package plan roots may appear only as the final entry.",
        )?;
        let package = declaring(&entry.package);
        _validate_loaded_package(&package)?;
        let declarations = &_package_catalog(&package)
            .root_package
            .manifest
            .dependencies;
        require(
            entry.dependencies.len() == declarations.len(),
            "Package plan entries must retain every dependency.",
        )?;
        for (dependency_position, edge) in entry.dependencies.iter().enumerate() {
            let occurrence = &edge.occurrence;
            _validate_occurrence(occurrence)?;
            require(
                same_package(&occurrence.declaring_package, &package),
                "Package dependency authority must match its entry.",
            )?;
            require(
                occurrence.position == dependency_position as i64
                    && Arc::ptr_eq(&occurrence.declaration, &declarations[dependency_position]),
                "Package dependencies must retain declaration order.",
            )?;
            let target_positions: Vec<i64> = plan
                .entries
                .iter()
                .filter(|candidate| same_loaded(&candidate.package, &edge.package))
                .map(|candidate| candidate.position)
                .collect();
            require(
                target_positions.len() == 1,
                "Package dependencies require one exact plan target.",
            )?;
            require(
                target_positions[0] < entry.position,
                "Package plans require dependency-first postorder.",
            )?;
            let target = declaring(&edge.package);
            require(
                *occurrence.coordinate == **_package_coordinate(&target)
                    && occurrence.content_digest_pin == _package_content_digest(&target),
                "Package dependency pins must match their exact target.",
            )?;
        }
    }
    Ok(())
}

/// py: `_project/package_inspection.py:375`: a verified root that did not load never reaches
/// inspection.
pub fn _validate_loaded_package(package: &DeclaringPackage) -> Result<(), PyError> {
    // A package loaded verify-only (native only) is unparsed, so not an exact loaded package.
    let modules: Option<Vec<(i64, &Arc<PackageModuleSourceAsset>, &pyvalue::PyStr)>> = match package
    {
        DeclaringPackage::VerifiedRootPackage(_) => None,
        DeclaringPackage::LoadedPackage(LoadedPackage::LoadedRootPackage(p)) => {
            p.modules.as_ref().map(|modules| {
                modules
                    .iter()
                    .map(|m| (m.position, &m.asset, &m.identity.path))
                    .collect()
            })
        }
        DeclaringPackage::LoadedPackage(LoadedPackage::LoadedDependencyPackage(p)) => {
            p.modules().map(|modules| {
                modules
                    .iter()
                    .map(|m| (m.position, &m.asset, &m.identity.path))
                    .collect()
            })
        }
    };
    let Some(modules) = modules else {
        return Err(type_error(
            "Package inspection requires exact loaded packages.",
        ));
    };
    let catalog = _package_catalog(package);
    let manifest_assets = &catalog.root_package.manifest.assets;
    require(
        catalog.assets.len() == manifest_assets.len(),
        "Typed package assets must cover the manifest catalog.",
    )?;
    for (position, (asset, manifest_asset)) in
        catalog.assets.iter().zip(manifest_assets).enumerate()
    {
        if manifest_asset.kind != PackageInspectionAssetKind::ModuleSource.value()
            || asset.path != manifest_asset.path
        {
            return Err(value_error(format!(
                "Typed package asset {position} must mirror its manifest entry."
            )));
        }
    }
    require(
        modules.len() == catalog.assets.len(),
        "Loaded packages must retain every typed module asset.",
    )?;
    for (position, ((module_position, module_asset, path), asset)) in
        modules.iter().zip(&catalog.assets).enumerate()
    {
        require(
            *module_position == position as i64
                && Arc::ptr_eq(module_asset, asset)
                && **path == asset.path,
            "Loaded package modules must retain asset order.",
        )?;
    }
    require(
        _is_valid_content_digest_pin(_package_content_digest(package)),
        "Loaded package content digests must be exact SHA-256 text.",
    )
}

/// py: `_project/package_inspection.py:414`
pub fn _validate_occurrence(occurrence: &PackageDependencyOccurrence) -> Result<(), PyError> {
    let declaring = &occurrence.declaring_package;
    _validate_loaded_package(declaring)?;
    let declarations = &_package_catalog(declaring)
        .root_package
        .manifest
        .dependencies;
    let position = usize::try_from(occurrence.position)
        .ok()
        .filter(|&position| position < declarations.len());
    let Some(position) = position else {
        return Err(value_error(
            "Dependency occurrence positions must name a declaration.",
        ));
    };
    let declaration = &declarations[position];
    require(
        Arc::ptr_eq(&occurrence.declaration, declaration),
        "Dependency occurrences must retain exact declarations.",
    )?;
    let coordinate = &occurrence.coordinate;
    require(
        coordinate.identity.namespace == declaration.namespace
            && coordinate.identity.name == declaration.name
            && coordinate.exact_version == declaration.version
            && occurrence.content_digest_pin == declaration.sha256
            && occurrence.locator_kind == DependencyLocatorKind::LocalDirectory,
        "Dependency occurrences must mirror their declarations.",
    )?;
    let resolved = _normalize_dependency_path(_package_project_path(declaring), &declaration.path);
    require(
        resolved.as_deref() == Some(occurrence.resolved_project_path.as_str()),
        "Dependency occurrences require their exact resolved path.",
    )
}

/// py: `_project/package_inspection.py:441`
pub fn _validate_blocker(blocker: &PackageLoadPlanBlocker) -> Result<(), PyError> {
    require(
        !blocker.occurrences.is_empty(),
        "Package blockers require occurrence evidence.",
    )?;
    for occurrence in &blocker.occurrences {
        _validate_occurrence(occurrence)?;
    }
    let location = &blocker.location;
    require(
        blocker
            .occurrences
            .last()
            .is_some_and(|last| Arc::ptr_eq(&location.occurrence, last)),
        "Package blockers require the exact closing location.",
    )?;
    require(
        Arc::ptr_eq(
            &location.pinned_root,
            _package_pinned_root(&location.occurrence.declaring_package),
        ),
        "Package blocker locations require exact root authority.",
    )?;
    if blocker
        .packages
        .iter()
        .any(|package| matches!(package, DeclaringPackage::VerifiedRootPackage(_)))
    {
        return Err(type_error(
            "Package blockers require exact loaded packages.",
        ));
    }
    for package in &blocker.packages {
        _validate_loaded_package(package)?;
    }
    let (packages, occurrences) = (blocker.packages.len(), blocker.occurrences.len());
    match blocker.kind {
        PackageLoadPlanBlockerKind::Cycle => require(
            packages == occurrences,
            "Cycle blockers require the complete occurrence chain.",
        ),
        PackageLoadPlanBlockerKind::Conflict => require(
            packages == 1 && (occurrences == 1 || occurrences == 2),
            "Conflict blockers require exact conflicting evidence.",
        ),
        PackageLoadPlanBlockerKind::Diamond => require(
            packages == 1 && occurrences == 2,
            "Diamond blockers require both incoming authorities.",
        ),
    }
}

/// py: `_project/package_inspection.py:490`: only the value guards; the field types are Rust's.
pub fn _validate_diagnostic(diagnostic: &Diagnostic) -> Result<(), PyError> {
    let location = &diagnostic.location;
    require(
        location.line >= 0 && location.column >= 0,
        "Package diagnostic positions must be non-negative.",
    )?;
    require(
        location.end_line.is_none_or(|v| v >= 0) && location.end_column.is_none_or(|v| v >= 0),
        "Package diagnostic end positions must be non-negative.",
    )
}

/// py: `_project/package_inspection.py:512`
#[must_use]
pub fn _derive_package_inspection(
    plan_result: &Arc<PackageLoadPlanResult>,
    rejection_product: &PackageRejectionProduct,
) -> Arc<PackageInspection> {
    let plan = plan_result.plan.as_ref();
    let packages = plan.map_or_else(Vec::new, |plan| _derive_packages(plan));
    let errors = enumerate(&plan_result.errors, _derive_error);
    let diagnostics = enumerate(&plan_result.diagnostics, _derive_diagnostic);
    let rejections = enumerate(&rejection_product.diagnostics, |p, d| {
        _derive_rejection(p, d)
    });
    let (outcome, root_coordinate) = match plan {
        Some(plan) => (
            PackageInspectionOutcome::Success,
            Some(Arc::clone(
                &plan.root_package.catalog.root_package.coordinate,
            )),
        ),
        None if !rejections.is_empty() => (PackageInspectionOutcome::Rejected, None),
        None => (PackageInspectionOutcome::Error, None),
    };
    Arc::new(PackageInspection {
        format: PackageInspectionFormat::PackageInspectionV1,
        outcome,
        root_coordinate,
        package_count: packages.len() as i64,
        packages,
        errors,
        diagnostics,
        rejections,
        plan_result: Arc::clone(plan_result),
    })
}

fn enumerate<T, U>(values: &[T], derive: impl Fn(i64, &T) -> U) -> Vec<U> {
    values
        .iter()
        .enumerate()
        .map(|(position, value)| derive(position as i64, value))
        .collect()
}

/// py: `_project/package_inspection.py:557`
#[must_use]
pub fn _derive_packages(plan: &PackageLoadPlan) -> Vec<Arc<PackageInspectionPackage>> {
    let root = LoadedPackage::LoadedRootPackage(Arc::clone(&plan.root_package));
    plan.entries
        .iter()
        .map(|entry| {
            let package = declaring(&entry.package);
            let assets = enumerate(&_package_catalog(&package).assets, |p, a| {
                _derive_asset(p, a)
            });
            let dependencies = entry
                .dependencies
                .iter()
                .map(|edge| {
                    let target_position = plan
                        .entries
                        .iter()
                        .find(|candidate| same_loaded(&candidate.package, &edge.package))
                        .expect("validated plan targets")
                        .position;
                    _derive_dependency(edge, target_position)
                })
                .collect();
            Arc::new(PackageInspectionPackage {
                position: entry.position,
                role: if same_loaded(&entry.package, &root) {
                    PackageInspectionPackageRole::Root
                } else {
                    PackageInspectionPackageRole::Dependency
                },
                coordinate: Arc::clone(_package_coordinate(&package)),
                project_path: _package_project_path(&package).to_owned(),
                content_digest: _package_content_digest(&package).to_owned(),
                assets,
                dependencies,
                entry: Arc::clone(entry),
            })
        })
        .collect()
}

/// py: `_project/package_inspection.py:600`
#[must_use]
pub fn _derive_asset(
    position: i64,
    asset: &Arc<PackageModuleSourceAsset>,
) -> Arc<PackageInspectionAsset> {
    Arc::new(PackageInspectionAsset {
        position,
        kind: PackageInspectionAssetKind::ModuleSource,
        path: asset.path.clone(),
        asset: Arc::clone(asset),
    })
}

/// py: `_project/package_inspection.py:616`
#[must_use]
pub fn _derive_dependency(
    edge: &Arc<PackageDependencyEdge>,
    target_position: i64,
) -> Arc<PackageInspectionDependency> {
    let occurrence = &edge.occurrence;
    Arc::new(PackageInspectionDependency {
        position: occurrence.position,
        coordinate: Arc::clone(&occurrence.coordinate),
        content_digest_pin: occurrence.content_digest_pin.clone(),
        locator_kind: occurrence.locator_kind,
        authored_path: occurrence.declaration.path.clone(),
        resolved_project_path: occurrence.resolved_project_path.clone(),
        target_package_position: target_position,
        edge: Arc::clone(edge),
    })
}

/// py: `_project/package_inspection.py:641`
#[must_use]
pub fn _derive_error(
    position: i64,
    error: &Arc<ProjectDiscoveryError>,
) -> Arc<PackageInspectionError> {
    Arc::new(PackageInspectionError {
        position,
        kind: error.kind,
        message: error.message.clone(),
        path: error.path.clone(),
        error: Arc::clone(error),
    })
}

/// py: `_project/package_inspection.py:654`
#[must_use]
pub fn _derive_diagnostic(
    position: i64,
    diagnostic: &Arc<Diagnostic>,
) -> Arc<PackageInspectionDiagnostic> {
    let location = &diagnostic.location;
    Arc::new(PackageInspectionDiagnostic {
        position,
        code: diagnostic.code.clone(),
        severity: diagnostic.severity,
        message: diagnostic.message.clone(),
        path: location.path.clone(),
        line: location.line,
        column: location.column,
        end_line: location.end_line,
        end_column: location.end_column,
        suggestion: diagnostic.suggestion.clone(),
        diagnostic: Arc::clone(diagnostic),
    })
}

/// py: `_project/package_inspection.py:674`
#[must_use]
pub fn _derive_rejection(
    position: i64,
    diagnostic: &Arc<PackageRejectionDiagnostic>,
) -> Arc<PackageInspectionRejection> {
    Arc::new(PackageInspectionRejection {
        position,
        kind: diagnostic.kind(),
        conflict_reasons: diagnostic.conflict_reasons.clone(),
        occurrences: enumerate(diagnostic.occurrences(), |p, o| {
            _derive_rejection_occurrence(p, o)
        }),
        message: diagnostic.message.clone(),
        diagnostic: Arc::clone(diagnostic),
    })
}

/// py: `_project/package_inspection.py:692`
#[must_use]
pub fn _derive_rejection_occurrence(
    position: i64,
    occurrence: &Arc<PackageDependencyOccurrence>,
) -> Arc<PackageInspectionRejectionOccurrence> {
    let declaring = &occurrence.declaring_package;
    Arc::new(PackageInspectionRejectionOccurrence {
        position,
        dependency_position: occurrence.position,
        declaring_coordinate: Arc::clone(_package_coordinate(declaring)),
        declaring_project_path: _package_project_path(declaring).to_owned(),
        declaring_content_digest: _package_content_digest(declaring).to_owned(),
        coordinate: Arc::clone(&occurrence.coordinate),
        content_digest_pin: occurrence.content_digest_pin.clone(),
        locator_kind: occurrence.locator_kind,
        authored_path: occurrence.declaration.path.clone(),
        resolved_project_path: occurrence.resolved_project_path.clone(),
        occurrence: Arc::clone(occurrence),
    })
}

/// py: `_project/package_inspection.py:732`: evaluate one explicit portable document into the
/// frozen Slice 10 bytes.
pub fn _serialize_package_inspection(inspection: &PackageInspection) -> Result<Vec<u8>, PyError> {
    let outcome = evaluate_package_document(&_package_pure_document(inspection));
    match outcome.canonical_bytes {
        Some(bytes) if outcome.status == PackagePureStatus::Ok => Ok(bytes),
        _ => {
            let position =
                |p: Option<usize>| p.map_or_else(|| "None".to_owned(), |p| p.to_string());
            Err(value_error(format!(
                "Canonical package payload must evaluate exactly: {} at record {} field {}.",
                outcome.status.value(),
                position(outcome.record_position),
                position(outcome.field_position),
            )))
        }
    }
}

/// py: `_project/package_inspection.py:747`: project one authority-derived inspection into
/// explicit portable values.
#[must_use]
pub fn _package_pure_document(inspection: &PackageInspection) -> PackagePureDocument {
    let mut emitted = Vec::new();
    _pure_record(
        &mut emitted,
        "inspection",
        vec![
            ("format", _pure_enumeration(inspection.format.value())),
            ("outcome", _pure_enumeration(inspection.outcome.value())),
            ("packages", _pure_integer(inspection.package_count)),
            ("errors", _pure_len(&inspection.errors)),
            ("diagnostics", _pure_len(&inspection.diagnostics)),
            ("rejections", _pure_len(&inspection.rejections)),
        ],
    );
    if let Some(coordinate) = &inspection.root_coordinate {
        _pure_record(
            &mut emitted,
            "root",
            vec![
                ("namespace", _pure_text(&coordinate.identity.namespace)),
                ("name", _pure_text(&coordinate.identity.name)),
                ("version", _pure_text(&coordinate.exact_version)),
            ],
        );
    }
    for package in &inspection.packages {
        _project_package(&mut emitted, package);
    }
    for error in &inspection.errors {
        _pure_record(
            &mut emitted,
            "error",
            vec![
                ("error", _pure_integer(error.position)),
                ("kind", _pure_enumeration(error.kind.value())),
                ("message", _pure_text(&error.message)),
                ("path", _pure_optional_text(error.path.as_ref())),
            ],
        );
    }
    for diagnostic in &inspection.diagnostics {
        _pure_record(
            &mut emitted,
            "diagnostic",
            vec![
                ("diagnostic", _pure_integer(diagnostic.position)),
                ("code", _pure_text(&diagnostic.code)),
                ("severity", _pure_enumeration(diagnostic.severity.value())),
                ("message", _pure_text(&diagnostic.message)),
                ("path", _pure_optional_text(diagnostic.path.as_ref())),
                ("line", _pure_integer(diagnostic.line)),
                ("column", _pure_integer(diagnostic.column)),
                ("end_line", _pure_optional_integer(diagnostic.end_line)),
                ("end_column", _pure_optional_integer(diagnostic.end_column)),
                (
                    "suggestion",
                    _pure_optional_text(diagnostic.suggestion.as_ref()),
                ),
            ],
        );
    }
    for rejection in &inspection.rejections {
        _project_rejection(&mut emitted, rejection);
    }
    PackagePureDocument { records: emitted }
}

/// py: `_project/package_inspection.py:801`
pub fn _project_package(emitted: &mut Vec<PackagePureRecord>, package: &PackageInspectionPackage) {
    let coordinate = &package.coordinate;
    _pure_record(
        emitted,
        "package",
        vec![
            ("package", _pure_integer(package.position)),
            ("role", _pure_enumeration(package.role.value())),
            ("namespace", _pure_text(&coordinate.identity.namespace)),
            ("name", _pure_text(&coordinate.identity.name)),
            ("version", _pure_text(&coordinate.exact_version)),
            ("project_path", _pure_text(&package.project_path)),
            ("content_digest", _pure_text(&package.content_digest)),
            ("assets", _pure_len(&package.assets)),
            ("dependencies", _pure_len(&package.dependencies)),
        ],
    );
    for asset in &package.assets {
        _pure_record(
            emitted,
            "asset",
            vec![
                ("package", _pure_integer(package.position)),
                ("asset", _pure_integer(asset.position)),
                ("kind", _pure_enumeration(asset.kind.value())),
                ("path", _pure_text(&asset.path)),
            ],
        );
    }
    for dependency in &package.dependencies {
        let coordinate = &dependency.coordinate;
        _pure_record(
            emitted,
            "dependency",
            vec![
                ("package", _pure_integer(package.position)),
                ("dependency", _pure_integer(dependency.position)),
                ("namespace", _pure_text(&coordinate.identity.namespace)),
                ("name", _pure_text(&coordinate.identity.name)),
                ("version", _pure_text(&coordinate.exact_version)),
                (
                    "content_digest_pin",
                    _pure_text(&dependency.content_digest_pin),
                ),
                (
                    "locator_kind",
                    _pure_enumeration(dependency.locator_kind.value()),
                ),
                ("authored_path", _pure_text(&dependency.authored_path)),
                (
                    "resolved_project_path",
                    _pure_text(&dependency.resolved_project_path),
                ),
                (
                    "target_package",
                    _pure_integer(dependency.target_package_position),
                ),
            ],
        );
    }
}

/// py: `_project/package_inspection.py:852`
pub fn _project_rejection(
    emitted: &mut Vec<PackagePureRecord>,
    rejection: &PackageInspectionRejection,
) {
    _pure_record(
        emitted,
        "rejection",
        vec![
            ("rejection", _pure_integer(rejection.position)),
            ("kind", _pure_enumeration(rejection.kind.value())),
            ("conflict_reasons", _pure_len(&rejection.conflict_reasons)),
            ("occurrences", _pure_len(&rejection.occurrences)),
            ("message", _pure_text(&rejection.message)),
        ],
    );
    for (position, reason) in rejection.conflict_reasons.iter().enumerate() {
        _pure_record(
            emitted,
            "rejection_reason",
            vec![
                ("rejection", _pure_integer(rejection.position)),
                ("reason", _pure_integer(position as i64)),
                ("value", _pure_enumeration(reason.value())),
            ],
        );
    }
    for occurrence in &rejection.occurrences {
        let declaring = &occurrence.declaring_coordinate;
        let coordinate = &occurrence.coordinate;
        _pure_record(
            emitted,
            "rejection_occurrence",
            vec![
                ("rejection", _pure_integer(rejection.position)),
                ("occurrence", _pure_integer(occurrence.position)),
                (
                    "dependency_position",
                    _pure_integer(occurrence.dependency_position),
                ),
                (
                    "declaring_namespace",
                    _pure_text(&declaring.identity.namespace),
                ),
                ("declaring_name", _pure_text(&declaring.identity.name)),
                ("declaring_version", _pure_text(&declaring.exact_version)),
                (
                    "declaring_project_path",
                    _pure_text(&occurrence.declaring_project_path),
                ),
                (
                    "declaring_content_digest",
                    _pure_text(&occurrence.declaring_content_digest),
                ),
                ("namespace", _pure_text(&coordinate.identity.namespace)),
                ("name", _pure_text(&coordinate.identity.name)),
                ("version", _pure_text(&coordinate.exact_version)),
                (
                    "content_digest_pin",
                    _pure_text(&occurrence.content_digest_pin),
                ),
                (
                    "locator_kind",
                    _pure_enumeration(occurrence.locator_kind.value()),
                ),
                ("authored_path", _pure_text(&occurrence.authored_path)),
                (
                    "resolved_project_path",
                    _pure_text(&occurrence.resolved_project_path),
                ),
            ],
        );
    }
}

/// py: `_project/package_inspection.py:915`
pub fn _pure_record(
    emitted: &mut Vec<PackagePureRecord>,
    kind: &str,
    fields: Vec<(&str, PackagePureValue)>,
) {
    emitted.push(PackagePureRecord {
        kind: PyStr::from(kind),
        fields: fields
            .into_iter()
            .map(|(key, value)| PackagePureField {
                key: PyStr::from(key),
                value,
            })
            .collect(),
    });
}

/// py: `_project/package_inspection.py:930`
#[must_use]
pub fn _pure_text(value: impl Into<PyStr>) -> PackagePureValue {
    package_pure_text(value.into())
}

/// py: `_project/package_inspection.py:936`: the enum's `.value`.
#[must_use]
pub fn _pure_enumeration(value: &str) -> PackagePureValue {
    package_pure_enumeration(PyStr::from(value))
}

/// py: `_project/package_inspection.py:942`. Every integer here is a position, a count or a
/// diagnostic position that `_validate_diagnostic` already proved non-negative, so Python's
/// `ValueError` cannot occur.
#[must_use]
pub fn _pure_integer(value: i64) -> PackagePureValue {
    debug_assert!(
        value >= 0,
        "Portable package integers must be non-negative."
    );
    package_pure_integer(i128::from(value))
}

fn _pure_len<T>(values: &[T]) -> PackagePureValue {
    _pure_integer(values.len() as i64)
}

/// py: `_project/package_inspection.py:948`
#[must_use]
pub fn _pure_optional_text(value: Option<&PyStr>) -> PackagePureValue {
    value.map_or(PACKAGE_PURE_ABSENT, _pure_text)
}

/// py: `_project/package_inspection.py:952`
#[must_use]
pub fn _pure_optional_integer(value: Option<i64>) -> PackagePureValue {
    value.map_or(PACKAGE_PURE_ABSENT, _pure_integer)
}
