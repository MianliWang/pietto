//! Mirror of `pietto._project.package_load_plan` (`src/pietto/_project/package_load_plan.py`, 775 lines; Pietto 191f0eed).
//!
//! Private exact dependency validation and deterministic local package load plan. Python's
//! exact-type guards and `__new__` refusals are the Rust types; `is` on packages is
//! [`same_package`]. `frames` counts Python frames as in [`crate::_project::config`].

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use pietto_diag::errors::Diagnostic;
use pietto_project_base::_project::path_trust::{
    _capture_pinned_directory_state, PathTrustError, ProjectFilesystemState,
    ProjectPhysicalIdentity, ProjectPinnedRoot,
};
use pietto_project_core::_project::model::{ProjectDiscoveryError, ProjectDiscoveryErrorKind};

use crate::_project::package_loader::{
    _LoadedPackageContent, _PackageModuleContent, _error, _load_package_content,
    _verify_package_root, LoadedRootPackage, ManifestValidation, PackageContentMode,
    VerifiedRootPackage,
};
use crate::_project::package_manifest::{
    _PACKAGE_MANIFEST_FILENAME, _is_strict_semver, _is_valid_content_digest_pin,
    _is_valid_dependency_path, _normalize_package_manifest_at_path, PackageCoordinate,
    PackageIdentity, PackageManifestDependency, TypedRootPackageAssetCatalog, ValidatedRootPackage,
};
use crate::py::LoadedRootPackageOrVerifiedRootPackage;

type Error = Arc<ProjectDiscoveryError>;

/// py: `_project/package_load_plan.py:47`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum DependencyLocatorKind {
    /// `LOCAL_DIRECTORY`
    LocalDirectory,
}
impl DependencyLocatorKind {
    pub const ALL: &'static [Self] = &[Self::LocalDirectory];
    #[must_use]
    pub fn value(self) -> &'static str {
        match self {
            Self::LocalDirectory => "local_directory",
        }
    }
}

/// py: `_project/package_load_plan.py:51`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PackageLoadPlanBlockerKind {
    /// `CYCLE`
    Cycle,
    /// `CONFLICT`
    Conflict,
    /// `DIAMOND`
    Diamond,
}
impl PackageLoadPlanBlockerKind {
    pub const ALL: &'static [Self] = &[Self::Cycle, Self::Conflict, Self::Diamond];
    #[must_use]
    pub fn value(self) -> &'static str {
        match self {
            Self::Cycle => "cycle",
            Self::Conflict => "conflict",
            Self::Diamond => "diamond",
        }
    }
}
impl PartialOrd for PackageLoadPlanBlockerKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for PackageLoadPlanBlockerKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/package_load_plan.py:58`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PackageDependencyOccurrence {
    pub declaring_package: DeclaringPackage,
    pub declaration: Arc<PackageManifestDependency>,
    pub position: i64,
    pub coordinate: Arc<PackageCoordinate>,
    pub content_digest_pin: String,
    pub locator_kind: DependencyLocatorKind,
    pub resolved_project_path: String,
}

/// py: `_project/package_load_plan.py:74`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PackageDependencyValidationResult {
    pub occurrences: Vec<Arc<PackageDependencyOccurrence>>,
    pub errors: Vec<Error>,
}
impl PackageDependencyValidationResult {
    /// py: line 84
    #[must_use]
    pub fn ok(&self) -> bool {
        self.errors.is_empty()
    }
}

/// py: `_project/package_load_plan.py:89`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct LocatedDependencyPackage {
    pub occurrence: Arc<PackageDependencyOccurrence>,
    pub pinned_root: Arc<ProjectPinnedRoot>,
    pub canonical_path: PathBuf,
    pub directory_state: ProjectFilesystemState,
}

/// py: `_project/package_load_plan.py:102`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct LoadedDependencyPackage {
    pub location: Arc<LocatedDependencyPackage>,
    pub content: Arc<_LoadedPackageContent>,
}
impl LoadedDependencyPackage {
    /// py: line 112
    #[must_use]
    pub fn catalog(&self) -> &Arc<TypedRootPackageAssetCatalog> {
        &self.content.catalog
    }
    /// py: line 116
    #[must_use]
    pub fn content_digest(&self) -> &str {
        &self.content.content_digest
    }
    /// py: line 120 (`None`: loaded verify-only, unparsed)
    #[must_use]
    pub fn modules(&self) -> Option<&[Arc<_PackageModuleContent>]> {
        self.content.modules.as_deref()
    }
}

/// py: `_project/package_load_plan.py:124`: `LoadedRootPackage | LoadedDependencyPackage`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum LoadedPackage {
    LoadedRootPackage(Arc<LoadedRootPackage>),
    LoadedDependencyPackage(Arc<LoadedDependencyPackage>),
}

/// py: `_project/package_load_plan.py:126`: a verified root that did not load still declares
/// its dependencies.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum DeclaringPackage {
    LoadedPackage(LoadedPackage),
    VerifiedRootPackage(Arc<VerifiedRootPackage>),
}

/// Python's `a is b` on two packages.
#[must_use]
pub fn same_package(left: &DeclaringPackage, right: &DeclaringPackage) -> bool {
    use DeclaringPackage::{LoadedPackage as L, VerifiedRootPackage as V};
    use LoadedPackage::{LoadedDependencyPackage as D, LoadedRootPackage as R};
    match (left, right) {
        (L(R(l)), L(R(r))) => Arc::ptr_eq(l, r),
        (L(D(l)), L(D(r))) => Arc::ptr_eq(l, r),
        (V(l), V(r)) => Arc::ptr_eq(l, r),
        _ => false,
    }
}

/// py: `_project/package_load_plan.py:130`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PackageDependencyEdge {
    pub occurrence: Arc<PackageDependencyOccurrence>,
    pub package: LoadedPackage,
}

/// py: `_project/package_load_plan.py:139`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PackageLoadPlanEntry {
    pub package: LoadedPackage,
    pub dependencies: Vec<Arc<PackageDependencyEdge>>,
    pub position: i64,
}

/// py: `_project/package_load_plan.py:149`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PackageLoadPlan {
    pub root_package: Arc<LoadedRootPackage>,
    pub entries: Vec<Arc<PackageLoadPlanEntry>>,
}

/// py: `_project/package_load_plan.py:158`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PackageLoadPlanBlocker {
    pub kind: PackageLoadPlanBlockerKind,
    pub occurrences: Vec<Arc<PackageDependencyOccurrence>>,
    pub location: Arc<LocatedDependencyPackage>,
    pub packages: Vec<DeclaringPackage>,
}

/// py: `_project/package_load_plan.py:169`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PackageLoadPlanResult {
    pub plan: Option<Arc<PackageLoadPlan>>,
    pub errors: Vec<Error>,
    pub blockers: Vec<Arc<PackageLoadPlanBlocker>>,
    pub diagnostics: Vec<Arc<Diagnostic>>,
    /// Native only: the located dependency package whose step failed (its load, one of its
    /// declarations, or locating a package it declares), so the package-relative paths of
    /// `errors` are relative to its directory; `None` when the root's step failed or none did.
    /// Explain ignores it.
    pub failed: Option<Arc<LocatedDependencyPackage>>,
}
impl PackageLoadPlanResult {
    /// py: line 179
    #[must_use]
    pub fn ok(&self) -> bool {
        self.plan.is_some()
    }
}

/// py: `_project/package_load_plan.py:184`
#[derive(Debug, Clone)]
pub struct _Frame {
    pub package: DeclaringPackage,
    pub key: ProjectPhysicalIdentity,
    pub occurrences: Vec<Arc<PackageDependencyOccurrence>>,
    pub incoming: Option<Arc<PackageDependencyOccurrence>>,
    pub next_position: usize,
    pub dependencies: Vec<Arc<PackageDependencyEdge>>,
}

/// py: `_project/package_load_plan.py:193`: semantically validate every exact dependency
/// occurrence in source order.
#[must_use]
pub fn _validate_dependency_occurrences(
    declaring_package: &DeclaringPackage,
) -> PackageDependencyValidationResult {
    let catalog = _package_catalog(declaring_package);
    let declarations = &catalog.root_package.manifest.dependencies;
    let declaring_path = _package_project_path(declaring_package);
    let mut occurrences = Vec::new();
    let mut errors = Vec::new();

    for (position, declaration) in declarations.iter().enumerate() {
        let mut occurrence_errors = Vec::new();
        let path = Some(declaration.path.as_str());
        if !_is_strict_semver(&declaration.version) {
            occurrence_errors.push(_error(
                ProjectDiscoveryErrorKind::ConfigSchema,
                "Package dependency version must be strict SemVer 2.0.0.",
                path,
            ));
        }
        if !_is_valid_content_digest_pin(&declaration.sha256) {
            occurrence_errors.push(_error(
                ProjectDiscoveryErrorKind::ConfigSchema,
                "Package dependency sha256 must be exactly 64 lowercase hexadecimal characters.",
                path,
            ));
        }
        let resolved_path = _normalize_dependency_path(declaring_path, &declaration.path);
        if resolved_path.is_none() {
            occurrence_errors.push(_error(
                ProjectDiscoveryErrorKind::ProjectPath,
                "Package dependency path escapes the pinned project root.",
                path,
            ));
        }
        let Some(resolved_path) = resolved_path.filter(|_| occurrence_errors.is_empty()) else {
            errors.extend(occurrence_errors);
            continue;
        };

        let identity = PackageIdentity {
            namespace: declaration.namespace.clone(),
            name: declaration.name.clone(),
        };
        identity.__post_init__().expect("non-empty manifest fields");
        let coordinate = PackageCoordinate {
            identity: Arc::new(identity),
            exact_version: declaration.version.clone(),
        };
        coordinate.__post_init__().expect("checked SemVer");
        occurrences.push(Arc::new(PackageDependencyOccurrence {
            declaring_package: declaring_package.clone(),
            declaration: Arc::clone(declaration),
            position: position as i64,
            coordinate: Arc::new(coordinate),
            content_digest_pin: declaration.sha256.clone(),
            locator_kind: DependencyLocatorKind::LocalDirectory,
            resolved_project_path: resolved_path,
        }));
    }
    PackageDependencyValidationResult {
        occurrences: if errors.is_empty() {
            occurrences
        } else {
            Vec::new()
        },
        errors,
    }
}

/// `posixpath.normpath` of a path without leading slashes.
fn normpath(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." if parts.last().is_some_and(|last| *last != "..") => {
                parts.pop();
            }
            _ => parts.push(part),
        }
    }
    if parts.is_empty() {
        ".".to_owned()
    } else {
        parts.join("/")
    }
}

/// py: `_project/package_load_plan.py:267`
#[must_use]
pub fn _normalize_dependency_path(
    declaring_project_path: &str,
    authored_path: &str,
) -> Option<String> {
    if !_is_valid_dependency_path(authored_path) {
        return None;
    }
    // A valid dependency path is relative, so `posixpath.join` appends it.
    let joined = if declaring_project_path.is_empty() || declaring_project_path.ends_with('/') {
        format!("{declaring_project_path}{authored_path}")
    } else {
        format!("{declaring_project_path}/{authored_path}")
    };
    let normalized = if joined.starts_with('/') {
        return None; // `posixpath.isabs`
    } else {
        normpath(&joined)
    };
    if normalized == ".." || normalized.starts_with("../") {
        return None;
    }
    Some(normalized)
}

/// py: `_project/package_load_plan.py:285`
///
/// # Errors
/// The `ProjectDiscoveryError` Python returns in place of the location.
pub fn _locate_dependency_package(
    occurrence: &Arc<PackageDependencyOccurrence>,
) -> Result<Arc<LocatedDependencyPackage>, Error> {
    let pinned_root = _package_pinned_root(&occurrence.declaring_package);
    let mut canonical_path = pinned_root.canonical_path.clone();
    if occurrence.resolved_project_path != "." {
        // pathlib drops "" and "." parts; `relative_to` is lexical.
        let parts: Vec<&str> = occurrence
            .resolved_project_path
            .split('/')
            .filter(|part| !part.is_empty() && *part != ".")
            .collect();
        if parts.contains(&"..") {
            return Err(_dependency_path_error(occurrence));
        }
        canonical_path = parts.into_iter().fold(canonical_path, |path, part| {
            pyvalue::path::joinpath(&path, &pyvalue::PyStr::from(part))
                .expect("manifest text encodes")
        });
    }
    let path = Some(occurrence.declaration.path.as_str());
    let directory_state = match _capture_pinned_directory_state(pinned_root, &canonical_path) {
        Ok(state) => state,
        Err(PathTrustError::RootChanged) => {
            return Err(_error(
                ProjectDiscoveryErrorKind::ProjectRoot,
                "Project root identity changed during dependency loading.",
                None,
            ));
        }
        Err(PathTrustError::IdentityUnavailable) => {
            return Err(_error(
                ProjectDiscoveryErrorKind::ProjectResource,
                "Project filesystem identity is unavailable.",
                None,
            ));
        }
        Err(PathTrustError::SymbolicLinkTraversal) => {
            return Err(_error(
                ProjectDiscoveryErrorKind::ProjectPath,
                "Package dependency path must not traverse symbolic links.",
                path,
            ));
        }
        // `OSError` or `RuntimeError`
        Err(_) => {
            return Err(_error(
                ProjectDiscoveryErrorKind::ProjectResource,
                "Package dependency directory is missing, inaccessible, or changed.",
                path,
            ));
        }
    };
    Ok(Arc::new(LocatedDependencyPackage {
        occurrence: Arc::clone(occurrence),
        pinned_root: Arc::clone(pinned_root),
        canonical_path,
        directory_state,
    }))
}

/// py: `_project/package_load_plan.py:341`
#[must_use]
pub fn _load_dependency_package(
    location: &Arc<LocatedDependencyPackage>,
    mode: PackageContentMode,
    frames: u32,
) -> (
    Option<Arc<LoadedDependencyPackage>>,
    Vec<Error>,
    Vec<Arc<Diagnostic>>,
) {
    let occurrence = &location.occurrence;
    // `_load_package_content` calls the lambda, which calls `_validate_dependency_manifest`.
    let content_result = _load_package_content(
        &location.pinned_root,
        &location.canonical_path,
        &location.directory_state,
        &|manifest_bytes| {
            _validate_dependency_manifest(occurrence, manifest_bytes, frames.saturating_sub(3))
        },
        // No found digest here, so nobody pastes another package's digest as its pin (PC2.08).
        &|_found| {
            format!(
                "Package content digest does not match the sha256 pinned by [[dependencies]] \
                 in {}.",
                _coordinate_text(_package_coordinate(&occurrence.declaring_package))
            )
        },
        mode,
    );
    // A package-relative location names no package, so each error and diagnostic of a
    // dependency names it.
    let prefix = _dependency_prefix(&occurrence.coordinate);
    let diagnostics = content_result
        .diagnostics
        .iter()
        .map(|diagnostic| {
            let mut renamed = Diagnostic::clone(diagnostic);
            renamed.message = pyvalue::pycat!(prefix, diagnostic.message);
            Arc::new(renamed)
        })
        .collect();
    let Some(content) = content_result.content else {
        let errors = content_result
            .errors
            .iter()
            .map(|error| {
                let mut renamed = ProjectDiscoveryError::clone(error);
                renamed.message = format!("{prefix}{}", error.message);
                Arc::new(renamed)
            })
            .collect();
        return (None, errors, diagnostics);
    };
    let loaded = LoadedDependencyPackage {
        location: Arc::clone(location),
        content,
    };
    (Some(Arc::new(loaded)), Vec::new(), diagnostics)
}

/// The prefix of each error and diagnostic of a dependency (py: `_project/package_load_plan.py:363`,
/// inline there), shared with package compilation so its texts and explain's cannot drift.
#[must_use]
pub fn _dependency_prefix(coordinate: &PackageCoordinate) -> String {
    format!("In dependency package {}: ", _coordinate_text(coordinate))
}

/// py: `_project/package_load_plan.py:385`
#[must_use]
pub fn _coordinate_text(coordinate: &PackageCoordinate) -> String {
    let identity = &coordinate.identity;
    format!(
        "{}/{}@{}",
        identity.namespace, identity.name, coordinate.exact_version
    )
}

/// py: `_project/package_load_plan.py:390`
#[must_use]
pub fn _validate_dependency_manifest(
    occurrence: &PackageDependencyOccurrence,
    manifest_bytes: &[u8],
    frames: u32,
) -> ManifestValidation {
    let normalized = _normalize_package_manifest_at_path(
        _PACKAGE_MANIFEST_FILENAME,
        manifest_bytes,
        frames.saturating_sub(1),
    );
    let Some(manifest) = normalized.manifest else {
        return (None, normalized.errors);
    };
    let mut errors = Vec::new();
    let mut add_error = |message: &str| {
        errors.push(_error(
            ProjectDiscoveryErrorKind::ConfigSchema,
            message,
            Some(_PACKAGE_MANIFEST_FILENAME),
        ));
    };
    if manifest.namespace != occurrence.coordinate.identity.namespace {
        add_error("Package dependency namespace must exactly match the loaded manifest namespace.");
    }
    if manifest.name != occurrence.coordinate.identity.name {
        add_error("Package dependency name must exactly match the loaded manifest name.");
    }
    if !_is_strict_semver(&manifest.version) {
        add_error("Loaded package manifest version must be strict SemVer 2.0.0.");
    } else if manifest.version != occurrence.coordinate.exact_version {
        add_error("Package dependency version must exactly match the loaded manifest version.");
    }
    if !errors.is_empty() {
        return (None, errors);
    }
    let package = ValidatedRootPackage {
        manifest_path: _PACKAGE_MANIFEST_FILENAME.to_owned(),
        coordinate: Arc::clone(&occurrence.coordinate),
        content_digest_pin: Some(occurrence.content_digest_pin.clone()),
        manifest,
    };
    package
        .__post_init__()
        .expect("checked dependency manifest");
    (Some(Arc::new(package)), Vec::new())
}

fn finish(
    plan: Option<Arc<PackageLoadPlan>>,
    errors: Vec<Error>,
    blockers: Vec<Arc<PackageLoadPlanBlocker>>,
    diagnostics: Vec<Arc<Diagnostic>>,
) -> PackageLoadPlanResult {
    PackageLoadPlanResult {
        plan,
        errors,
        blockers,
        diagnostics,
        failed: None,
    }
}

/// The dependency location of `package`, `None` for the root.
fn dependency_location(package: &DeclaringPackage) -> Option<Arc<LocatedDependencyPackage>> {
    match package {
        DeclaringPackage::LoadedPackage(LoadedPackage::LoadedDependencyPackage(p)) => {
            Some(Arc::clone(&p.location))
        }
        _ => None,
    }
}

/// `finish(None, errors, (), diagnostics)` whose step `failed` names.
fn failed(
    errors: Vec<Error>,
    diagnostics: Vec<Arc<Diagnostic>>,
    failed: Option<Arc<LocatedDependencyPackage>>,
) -> PackageLoadPlanResult {
    PackageLoadPlanResult {
        failed,
        ..finish(None, errors, Vec::new(), diagnostics)
    }
}

/// py: `_project/package_load_plan.py:439`: iteratively build declaration-order DFS postorder or
/// fail closed. A verified root that did not load yields no plan, only the failures of the
/// dependencies it declares.
#[must_use]
pub fn _build_package_load_plan(
    root_package: &LoadedRootPackageOrVerifiedRootPackage,
    frames: u32,
) -> PackageLoadPlanResult {
    _build_package_load_plan_with(root_package, PackageContentMode::Parse, frames)
}

/// Native only: [`_build_package_load_plan`] loading each dependency in `mode`.
#[must_use]
pub fn _build_package_load_plan_with(
    root_package: &LoadedRootPackageOrVerifiedRootPackage,
    mode: PackageContentMode,
    frames: u32,
) -> PackageLoadPlanResult {
    let root = match root_package {
        LoadedRootPackageOrVerifiedRootPackage::LoadedRootPackage(package) => {
            DeclaringPackage::LoadedPackage(LoadedPackage::LoadedRootPackage(Arc::clone(package)))
        }
        LoadedRootPackageOrVerifiedRootPackage::VerifiedRootPackage(package) => {
            DeclaringPackage::VerifiedRootPackage(Arc::clone(package))
        }
    };
    let blocked = |blocker, diagnostics: &[Arc<Diagnostic>]| {
        finish(None, Vec::new(), vec![blocker], diagnostics.to_vec())
    };
    if let Some(root_error) = _verify_loaded_package(&root) {
        return finish(None, vec![root_error], Vec::new(), Vec::new());
    }
    let validated = _validate_dependency_occurrences(&root);
    if !validated.ok() {
        return finish(None, validated.errors, Vec::new(), Vec::new());
    }

    let root_key = _package_physical_identity(&root);
    let mut stack = vec![_Frame {
        package: root.clone(),
        key: root_key,
        occurrences: validated.occurrences,
        incoming: None,
        next_position: 0,
        dependencies: Vec::new(),
    }];
    let mut packages_by_key: HashMap<ProjectPhysicalIdentity, DeclaringPackage> =
        HashMap::from([(root_key, root.clone())]);
    let mut identity_to_key: HashMap<PackageIdentity, ProjectPhysicalIdentity> = HashMap::from([(
        PackageIdentity::clone(&_package_coordinate(&root).identity),
        root_key,
    )]);
    let mut incoming_by_key: HashMap<
        ProjectPhysicalIdentity,
        Option<Arc<PackageDependencyOccurrence>>,
    > = HashMap::from([(root_key, None)]);
    let mut visiting_index: HashMap<ProjectPhysicalIdentity, usize> =
        HashMap::from([(root_key, 0)]);
    let mut entries: Vec<Arc<PackageLoadPlanEntry>> = Vec::new();
    let mut diagnostics: Vec<Arc<Diagnostic>> = Vec::new();

    while let Some(frame) = stack.last_mut() {
        if frame.next_position == frame.occurrences.len() {
            let DeclaringPackage::LoadedPackage(package) = &frame.package else {
                // A verified root is never planned; it is checked last below.
                break;
            };
            entries.push(Arc::new(PackageLoadPlanEntry {
                package: package.clone(),
                dependencies: std::mem::take(&mut frame.dependencies),
                position: entries.len() as i64,
            }));
            visiting_index.remove(&frame.key);
            stack.pop();
            continue;
        }

        let occurrence = Arc::clone(&frame.occurrences[frame.next_position]);
        frame.next_position += 1;
        let location = match _locate_dependency_package(&occurrence) {
            Ok(location) => location,
            Err(error) => {
                let declaring = dependency_location(&occurrence.declaring_package);
                return failed(vec![error], diagnostics, declaring);
            }
        };
        let key = location.directory_state.physical_identity;

        if let Some(existing) = packages_by_key.get(&key) {
            if let Some(&cycle_index) = visiting_index.get(&key) {
                let blocker = _cycle_blocker(&stack, cycle_index, &occurrence, &location);
                return blocked(blocker, &diagnostics);
            }
            let first_occurrence = incoming_by_key[&key].as_ref();
            if !_occurrence_matches_package(&occurrence, existing) {
                let blocker = _conflict_blocker(first_occurrence, &occurrence, &location, existing);
                return blocked(blocker, &diagnostics);
            }
            if let Some(first) = first_occurrence
                && same_package(&first.declaring_package, &occurrence.declaring_package)
                && first.declaration == occurrence.declaration
                && first.resolved_project_path == occurrence.resolved_project_path
            {
                // Only the root has no incoming occurrence (and it stays visiting, so a repeat
                // of it returned a cycle above): this target is a loaded dependency.
                let DeclaringPackage::LoadedPackage(package) = existing else {
                    unreachable!("a repeated target is a loaded dependency");
                };
                let edge = _edge(&occurrence, package);
                stack.last_mut().expect("a frame").dependencies.push(edge);
                continue;
            }
            let blocker_kind = match first_occurrence {
                Some(first)
                    if !same_package(&first.declaring_package, &occurrence.declaring_package) =>
                {
                    PackageLoadPlanBlockerKind::Diamond
                }
                _ => PackageLoadPlanBlockerKind::Conflict,
            };
            let occurrences: Vec<_> = first_occurrence
                .into_iter()
                .cloned()
                .chain([Arc::clone(&occurrence)])
                .collect();
            let blocker = _blocker(
                blocker_kind,
                &occurrences,
                &location,
                std::slice::from_ref(existing),
            );
            return blocked(blocker, &diagnostics);
        }

        if let Some(&conflicting_key) = identity_to_key.get(&occurrence.coordinate.identity)
            && conflicting_key != key
        {
            let existing_package = &packages_by_key[&conflicting_key];
            let blocker = _conflict_blocker(
                incoming_by_key[&conflicting_key].as_ref(),
                &occurrence,
                &location,
                existing_package,
            );
            return blocked(blocker, &diagnostics);
        }

        // `_build_package_load_plan` calls `_load_dependency_package`.
        let (loaded, load_errors, load_diagnostics) =
            _load_dependency_package(&location, mode, frames.saturating_sub(1));
        diagnostics.extend(load_diagnostics);
        let Some(child) = loaded else {
            return failed(load_errors, diagnostics, Some(location));
        };
        let child = DeclaringPackage::LoadedPackage(LoadedPackage::LoadedDependencyPackage(child));
        let child_validation = _validate_dependency_occurrences(&child);
        if !child_validation.ok() {
            return failed(child_validation.errors, diagnostics, Some(location));
        }

        packages_by_key.insert(key, child.clone());
        identity_to_key.insert(PackageIdentity::clone(&occurrence.coordinate.identity), key);
        incoming_by_key.insert(key, Some(Arc::clone(&occurrence)));
        visiting_index.insert(key, stack.len());
        let DeclaringPackage::LoadedPackage(child_package) = &child else {
            unreachable!("a loaded dependency");
        };
        let edge = _edge(&occurrence, child_package);
        stack.last_mut().expect("a frame").dependencies.push(edge);
        stack.push(_Frame {
            package: child,
            key,
            occurrences: child_validation.occurrences,
            incoming: Some(occurrence),
            next_position: 0,
            dependencies: Vec::new(),
        });
    }

    let verified_root = matches!(root, DeclaringPackage::VerifiedRootPackage(_));
    let checked = entries
        .iter()
        .map(|entry| DeclaringPackage::LoadedPackage(entry.package.clone()))
        .chain(verified_root.then(|| root.clone()));
    for package in checked {
        if let Some(root_error) = _verify_loaded_package(&package) {
            return failed(vec![root_error], diagnostics, dependency_location(&package));
        }
    }
    let DeclaringPackage::LoadedPackage(LoadedPackage::LoadedRootPackage(root_package)) = root
    else {
        return finish(None, Vec::new(), Vec::new(), diagnostics);
    };
    let plan = PackageLoadPlan {
        root_package,
        entries,
    };
    finish(Some(Arc::new(plan)), Vec::new(), Vec::new(), diagnostics)
}

/// py: `_project/package_load_plan.py:645`
#[must_use]
pub fn _edge(
    occurrence: &Arc<PackageDependencyOccurrence>,
    package: &LoadedPackage,
) -> Arc<PackageDependencyEdge> {
    Arc::new(PackageDependencyEdge {
        occurrence: Arc::clone(occurrence),
        package: package.clone(),
    })
}

/// py: `_project/package_load_plan.py:655`
#[must_use]
pub fn _cycle_blocker(
    frames: &[_Frame],
    cycle_index: usize,
    occurrence: &Arc<PackageDependencyOccurrence>,
    location: &Arc<LocatedDependencyPackage>,
) -> Arc<PackageLoadPlanBlocker> {
    let cycle_occurrences: Vec<_> = frames[cycle_index + 1..]
        .iter()
        .filter_map(|frame| frame.incoming.clone())
        .chain([Arc::clone(occurrence)])
        .collect();
    let packages: Vec<_> = frames[cycle_index..]
        .iter()
        .map(|frame| frame.package.clone())
        .collect();
    _blocker(
        PackageLoadPlanBlockerKind::Cycle,
        &cycle_occurrences,
        location,
        &packages,
    )
}

/// py: `_project/package_load_plan.py:674`
#[must_use]
pub fn _conflict_blocker(
    first: Option<&Arc<PackageDependencyOccurrence>>,
    current: &Arc<PackageDependencyOccurrence>,
    location: &Arc<LocatedDependencyPackage>,
    existing: &DeclaringPackage,
) -> Arc<PackageLoadPlanBlocker> {
    let occurrences: Vec<_> = first
        .into_iter()
        .cloned()
        .chain([Arc::clone(current)])
        .collect();
    _blocker(
        PackageLoadPlanBlockerKind::Conflict,
        &occurrences,
        location,
        std::slice::from_ref(existing),
    )
}

/// py: `_project/package_load_plan.py:689`
#[must_use]
pub fn _blocker(
    kind: PackageLoadPlanBlockerKind,
    occurrences: &[Arc<PackageDependencyOccurrence>],
    location: &Arc<LocatedDependencyPackage>,
    packages: &[DeclaringPackage],
) -> Arc<PackageLoadPlanBlocker> {
    Arc::new(PackageLoadPlanBlocker {
        kind,
        occurrences: occurrences.to_vec(),
        location: Arc::clone(location),
        packages: packages.to_vec(),
    })
}

/// py: `_project/package_load_plan.py:703`
#[must_use]
pub fn _occurrence_matches_package(
    occurrence: &PackageDependencyOccurrence,
    package: &DeclaringPackage,
) -> bool {
    *occurrence.coordinate == **_package_coordinate(package)
        && occurrence.content_digest_pin == _package_content_digest(package)
}

/// py: `_project/package_load_plan.py:712`
#[must_use]
pub fn _verify_loaded_package(package: &DeclaringPackage) -> Option<Error> {
    _verify_package_root(
        _package_pinned_root(package),
        _package_canonical_path(package),
        &_package_directory_state(package),
    )
}

/// py: `_project/package_load_plan.py:720`
#[must_use]
pub fn _package_catalog(package: &DeclaringPackage) -> &Arc<TypedRootPackageAssetCatalog> {
    match package {
        DeclaringPackage::LoadedPackage(LoadedPackage::LoadedRootPackage(p)) => &p.catalog,
        DeclaringPackage::LoadedPackage(LoadedPackage::LoadedDependencyPackage(p)) => p.catalog(),
        DeclaringPackage::VerifiedRootPackage(p) => &p.catalog,
    }
}

/// py: `_project/package_load_plan.py:724`
#[must_use]
pub fn _package_coordinate(package: &DeclaringPackage) -> &Arc<PackageCoordinate> {
    &_package_catalog(package).root_package.coordinate
}

/// py: `_project/package_load_plan.py:728`
#[must_use]
pub fn _package_content_digest(package: &DeclaringPackage) -> &str {
    match package {
        DeclaringPackage::LoadedPackage(LoadedPackage::LoadedRootPackage(p)) => &p.content_digest,
        DeclaringPackage::LoadedPackage(LoadedPackage::LoadedDependencyPackage(p)) => {
            p.content_digest()
        }
        DeclaringPackage::VerifiedRootPackage(p) => &p.content_digest,
    }
}

/// py: `_project/package_load_plan.py:732`
#[must_use]
pub fn _package_project_path(package: &DeclaringPackage) -> &str {
    match package {
        DeclaringPackage::LoadedPackage(LoadedPackage::LoadedRootPackage(p)) => {
            &p.located_root.activation.path
        }
        DeclaringPackage::LoadedPackage(LoadedPackage::LoadedDependencyPackage(p)) => {
            &p.location.occurrence.resolved_project_path
        }
        DeclaringPackage::VerifiedRootPackage(p) => &p.located_root.activation.path,
    }
}

/// py: `_project/package_load_plan.py:740`
#[must_use]
pub fn _package_pinned_root(package: &DeclaringPackage) -> &Arc<ProjectPinnedRoot> {
    match package {
        DeclaringPackage::LoadedPackage(LoadedPackage::LoadedRootPackage(p)) => {
            &p.located_root.pinned_root
        }
        DeclaringPackage::LoadedPackage(LoadedPackage::LoadedDependencyPackage(p)) => {
            &p.location.pinned_root
        }
        DeclaringPackage::VerifiedRootPackage(p) => &p.located_root.pinned_root,
    }
}

/// py: `_project/package_load_plan.py:748`
#[must_use]
pub fn _package_canonical_path(package: &DeclaringPackage) -> &std::path::Path {
    match package {
        DeclaringPackage::LoadedPackage(LoadedPackage::LoadedRootPackage(p)) => {
            &p.located_root.canonical_path
        }
        DeclaringPackage::LoadedPackage(LoadedPackage::LoadedDependencyPackage(p)) => {
            &p.location.canonical_path
        }
        DeclaringPackage::VerifiedRootPackage(p) => &p.located_root.canonical_path,
    }
}

/// py: `_project/package_load_plan.py:756`
#[must_use]
pub fn _package_directory_state(package: &DeclaringPackage) -> ProjectFilesystemState {
    match package {
        DeclaringPackage::LoadedPackage(LoadedPackage::LoadedRootPackage(p)) => {
            p.located_root.directory_state
        }
        DeclaringPackage::LoadedPackage(LoadedPackage::LoadedDependencyPackage(p)) => {
            p.location.directory_state
        }
        DeclaringPackage::VerifiedRootPackage(p) => p.located_root.directory_state,
    }
}

/// py: `_project/package_load_plan.py:764`
#[must_use]
pub fn _package_physical_identity(package: &DeclaringPackage) -> ProjectPhysicalIdentity {
    _package_directory_state(package).physical_identity
}

/// py: `_project/package_load_plan.py:768`
#[must_use]
pub fn _dependency_path_error(occurrence: &PackageDependencyOccurrence) -> Error {
    _error(
        ProjectDiscoveryErrorKind::ProjectPath,
        "Package dependency path escapes the pinned project root.",
        Some(&occurrence.declaration.path),
    )
}
