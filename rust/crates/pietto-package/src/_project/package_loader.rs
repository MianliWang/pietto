//! Mirror of `pietto._project.package_loader` (`src/pietto/_project/package_loader.py`, 830 lines; Pietto 191f0eed).
//!
//! Private trusted loading of one located root package. Python's exact-type guards and the
//! `__new__` refusals of the result classes are the Rust types. Each package module is parsed on
//! its own, so a parsed module keeps the arena its `script` indexes ([`ModuleArena`]).

use std::collections::HashSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[cfg(feature = "forge-hooks")]
use crate::seam::parser_api;
use pietto_ast::ast_nodes::{Ast, Id, Script};
use pietto_ast::syntax_admission::nested_relation_syntax_diagnostics;
use pietto_diag::errors::{Diagnostic, Severity, StrOrPath};
use pietto_project_base::_project::path_trust::{
    _capture_pinned_directory_state, _fstat_state, _lstat_state, _open_pinned_file,
};
use pietto_project_base::_project::path_trust::{
    PathTrustError, ProjectFilesystemState, ProjectPhysicalIdentity, ProjectPinnedRoot, S_IFLNK,
    S_IFREG,
};
use pietto_project_core::_project::model::{ProjectDiscoveryError, ProjectDiscoveryErrorKind};
use pietto_project_core::_project::module_carrier::ProjectModuleIdentity;
#[cfg(not(feature = "forge-hooks"))]
use pietto_syntax::parser_api;
use sha2::{Digest, Sha256};

use crate::_project::package_locator::LocatedRootPackage;
use crate::_project::package_manifest::{
    _PACKAGE_MANIFEST_BYTE_LIMIT, _PACKAGE_MANIFEST_FILENAME, _validate_root_package_manifest,
    _validate_typed_root_package_assets, PackageModuleSourceAsset, TypedRootPackageAssetCatalog,
    ValidatedRootPackage,
};

/// Native only: whether a package load parses its modules (explain) or stops after verifying
/// its bytes (package compilation, whose check parses each module itself).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PackageContentMode {
    Parse,
    VerifyOnly,
}

/// py: `_project/package_loader.py:44`
pub const PACKAGE_CONTENT_DOMAIN: &[u8] = b"pietto-package-content-v1\0";

type Error = Arc<ProjectDiscoveryError>;

/// `_validate_root_package_manifest`'s package and errors, as `validate_manifest` returns them.
pub type ManifestValidation = (Option<Arc<ValidatedRootPackage>>, Vec<Error>);

/// Rust only: the arena a package module's `script` indexes. Equality, hashing and order are by
/// identity, as for the Python `Script` object the field stands beside.
#[derive(Debug, Clone)]
pub struct ModuleArena(pub Arc<Ast>);

impl PartialEq for ModuleArena {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}
impl Eq for ModuleArena {}
impl std::hash::Hash for ModuleArena {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        Arc::as_ptr(&self.0).hash(state);
    }
}
impl PartialOrd for ModuleArena {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ModuleArena {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        Arc::as_ptr(&self.0).cmp(&Arc::as_ptr(&other.0))
    }
}

/// py: `_project/package_loader.py:48`: exact trusted bytes and filesystem facts for one
/// package-local file.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PackageFileSnapshot {
    pub located_root: Arc<LocatedRootPackage>,
    pub logical_path: String,
    pub content: Vec<u8>,
    pub opened_state: ProjectFilesystemState,
}

/// py: `_project/package_loader.py:61`: one package-owned parsed module in typed-manifest source
/// order.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PackageParsedModule {
    pub catalog: Arc<TypedRootPackageAssetCatalog>,
    pub asset: Arc<PackageModuleSourceAsset>,
    pub identity: Arc<ProjectModuleIdentity>,
    pub position: i64,
    pub source: Arc<PackageFileSnapshot>,
    pub script: Id<Script>,
    /// Rust only: the arena `script` indexes.
    pub nodes: ModuleArena,
}

/// py: `_project/package_loader.py:76`: one integrity-verified local root package and parsed
/// module bundle.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct LoadedRootPackage {
    pub located_root: Arc<LocatedRootPackage>,
    pub manifest_snapshot: Arc<PackageFileSnapshot>,
    pub catalog: Arc<TypedRootPackageAssetCatalog>,
    pub asset_snapshots: Vec<Arc<PackageFileSnapshot>>,
    pub content_digest: String,
    /// `None`: loaded verify-only, so unparsed ([`PackageContentMode::VerifyOnly`]).
    pub modules: Option<Vec<Arc<PackageParsedModule>>>,
}

/// py: `_project/package_loader.py:91`: one integrity-verified root package whose modules did not
/// all load. Its verified manifest still declares the dependencies; it is never planned.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct VerifiedRootPackage {
    pub located_root: Arc<LocatedRootPackage>,
    pub catalog: Arc<TypedRootPackageAssetCatalog>,
    pub content_digest: String,
}

/// py: `_project/package_loader.py:106`: one complete loaded package or private error and
/// diagnostic facts.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PackageLoadResult {
    pub loaded_package: Option<Arc<LoadedRootPackage>>,
    pub errors: Vec<Error>,
    pub diagnostics: Vec<Arc<Diagnostic>>,
    /// Present only when loading failed after the content digest verified.
    pub verified_package: Option<Arc<VerifiedRootPackage>>,
}
impl PackageLoadResult {
    /// py: line 119: whether one complete integrity-verified package was loaded.
    #[must_use]
    pub fn ok(&self) -> bool {
        self.loaded_package.is_some()
    }
}

/// py: `_project/package_loader.py:126`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct _PackageFileContent {
    pub logical_path: String,
    pub content: Vec<u8>,
    pub opened_state: ProjectFilesystemState,
}

/// py: `_project/package_loader.py:136`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct _PackageModuleContent {
    pub asset: Arc<PackageModuleSourceAsset>,
    pub identity: Arc<ProjectModuleIdentity>,
    pub position: i64,
    pub source: Arc<_PackageFileContent>,
    pub script: Id<Script>,
    /// Rust only: the arena `script` indexes.
    pub nodes: ModuleArena,
}

/// py: `_project/package_loader.py:148`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct _LoadedPackageContent {
    pub manifest_snapshot: Arc<_PackageFileContent>,
    pub catalog: Arc<TypedRootPackageAssetCatalog>,
    pub asset_snapshots: Vec<Arc<_PackageFileContent>>,
    pub content_digest: String,
    /// `None`: verified only, unparsed ([`PackageContentMode::VerifyOnly`]).
    pub modules: Option<Vec<Arc<_PackageModuleContent>>>,
}

/// py: `_project/package_loader.py:160`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct _PackageContentLoadResult {
    pub content: Option<Arc<_LoadedPackageContent>>,
    pub errors: Vec<Error>,
    pub diagnostics: Vec<Arc<Diagnostic>>,
    /// The catalog and digest of content that verified but did not parse.
    pub verified: Option<(Arc<TypedRootPackageAssetCatalog>, String)>,
}
impl _PackageContentLoadResult {
    /// py: line 171
    #[must_use]
    pub fn ok(&self) -> bool {
        self.content.is_some()
    }
}

/// py: `_project/package_loader.py:175`: compute frozen D1 framing over exact package-local bytes
/// and paths.
#[must_use]
pub fn _compute_package_content_sha256(manifest_bytes: &[u8], assets: &[(&str, &[u8])]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(PACKAGE_CONTENT_DOMAIN);
    let mut update_record = |logical_path: &str, content: &[u8]| {
        hasher.update((logical_path.len() as u64).to_be_bytes());
        hasher.update(logical_path.as_bytes());
        hasher.update((content.len() as u64).to_be_bytes());
        hasher.update(content);
    };
    update_record(_PACKAGE_MANIFEST_FILENAME, manifest_bytes);
    for (logical_path, content) in assets {
        update_record(logical_path, content);
    }
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// py: `_project/package_loader.py:210`: load, verify, and parse one exact located root package.
/// `frames` counts Python frames as in [`crate::_project::config`].
#[must_use]
pub fn _load_root_package(
    located_root: &Arc<LocatedRootPackage>,
    frames: u32,
) -> PackageLoadResult {
    _load_root_package_with(located_root, PackageContentMode::Parse, frames)
}

/// Native only: [`_load_root_package`] in either content mode.
#[must_use]
pub fn _load_root_package_with(
    located_root: &Arc<LocatedRootPackage>,
    mode: PackageContentMode,
    frames: u32,
) -> PackageLoadResult {
    // `_load_package_content` calls the lambda, which calls `_validate_root_manifest`.
    let content_result = _load_package_content(
        &located_root.pinned_root,
        &located_root.canonical_path,
        &located_root.directory_state,
        &|manifest_bytes| {
            _validate_root_manifest(located_root, manifest_bytes, frames.saturating_sub(3))
        },
        &|found| {
            format!(
                "Package content digest does not match the declared root sha256 (found {found})."
            )
        },
        mode,
    );
    let Some(content) = content_result.content else {
        let verified_package = content_result.verified.map(|(catalog, content_digest)| {
            Arc::new(VerifiedRootPackage {
                located_root: Arc::clone(located_root),
                catalog,
                content_digest,
            })
        });
        return PackageLoadResult {
            loaded_package: None,
            errors: content_result.errors,
            diagnostics: content_result.diagnostics,
            verified_package,
        };
    };

    let manifest_snapshot = _root_file_snapshot(located_root, &content.manifest_snapshot);
    let asset_snapshots: Vec<_> = content
        .asset_snapshots
        .iter()
        .map(|snapshot| _root_file_snapshot(located_root, snapshot))
        .collect();
    let modules = content.modules.as_ref().map(|modules| {
        modules
            .iter()
            .zip(&asset_snapshots)
            .map(|(module_content, source)| {
                Arc::new(PackageParsedModule {
                    catalog: Arc::clone(&content.catalog),
                    asset: Arc::clone(&module_content.asset),
                    identity: Arc::clone(&module_content.identity),
                    position: module_content.position,
                    source: Arc::clone(source),
                    script: module_content.script,
                    nodes: module_content.nodes.clone(),
                })
            })
            .collect()
    });
    PackageLoadResult {
        loaded_package: Some(Arc::new(LoadedRootPackage {
            located_root: Arc::clone(located_root),
            manifest_snapshot,
            catalog: Arc::clone(&content.catalog),
            asset_snapshots,
            content_digest: content.content_digest.clone(),
            modules,
        })),
        errors: Vec::new(),
        diagnostics: content_result.diagnostics,
        verified_package: None,
    }
}

/// py: `_project/package_loader.py:322`
#[must_use]
pub fn _validate_root_manifest(
    located_root: &LocatedRootPackage,
    manifest_bytes: &[u8],
    frames: u32,
) -> ManifestValidation {
    let result = _validate_root_package_manifest(
        &located_root.activation,
        manifest_bytes,
        frames.saturating_sub(1),
    );
    (result.package, result.errors)
}

/// py: `_project/package_loader.py:333`
#[must_use]
pub fn _root_file_snapshot(
    located_root: &Arc<LocatedRootPackage>,
    content: &_PackageFileContent,
) -> Arc<PackageFileSnapshot> {
    Arc::new(PackageFileSnapshot {
        located_root: Arc::clone(located_root),
        logical_path: content.logical_path.clone(),
        content: content.content.clone(),
        opened_state: content.opened_state,
    })
}

fn content_result(
    content: Option<Arc<_LoadedPackageContent>>,
    errors: Vec<Error>,
    diagnostics: Vec<Arc<Diagnostic>>,
    verified: Option<(Arc<TypedRootPackageAssetCatalog>, String)>,
) -> _PackageContentLoadResult {
    _PackageContentLoadResult {
        content,
        errors,
        diagnostics,
        verified,
    }
}

/// py: `_project/package_loader.py:345`: trusted-load one package island for an exact expected
/// manifest authority; `digest_mismatch` gives, from the digest found, the message that names
/// the pin its content digest is checked against.
/// Verifies ([`_verify_package_content`]), parses in [`PackageContentMode::Parse`]
/// ([`_parse_package_content`]), then re-verifies the package root, as Python does.
#[must_use]
pub fn _load_package_content(
    pinned_root: &ProjectPinnedRoot,
    package_root_path: &Path,
    package_root_state: &ProjectFilesystemState,
    validate_manifest: &dyn Fn(&[u8]) -> ManifestValidation,
    digest_mismatch: &dyn Fn(&str) -> String,
    mode: PackageContentMode,
) -> _PackageContentLoadResult {
    let verified = match _verify_package_content(
        pinned_root,
        package_root_path,
        package_root_state,
        validate_manifest,
        digest_mismatch,
    ) {
        Ok(verified) => verified,
        Err(errors) => return content_result(None, errors, Vec::new(), None),
    };

    let (modules, diagnostics) = match mode {
        PackageContentMode::VerifyOnly => (None, Vec::new()),
        PackageContentMode::Parse => {
            let (modules, parse_errors, diagnostics) =
                _parse_package_content(&verified.catalog, &verified.asset_snapshots);
            if !parse_errors.is_empty()
                || diagnostics
                    .iter()
                    .any(|diagnostic| diagnostic.severity == Severity::Error)
            {
                return content_result(
                    None,
                    parse_errors,
                    diagnostics,
                    Some((verified.catalog, verified.content_digest)),
                );
            }
            (Some(modules), diagnostics)
        }
    };

    if let Some(root_error) =
        _verify_package_root(pinned_root, package_root_path, package_root_state)
    {
        return content_result(None, vec![root_error], diagnostics, None);
    }

    content_result(
        Some(Arc::new(_LoadedPackageContent {
            modules,
            ..verified
        })),
        Vec::new(),
        diagnostics,
        None,
    )
}

/// The verify half of `_load_package_content` (py: lines 345-440): the manifest, the typed
/// assets, every trusted read, the in-package physical alias refusal and the content digest,
/// which an unpinned root (PC2.08) is not compared against.
/// The content it returns is unparsed (`modules` is `None`).
///
/// # Errors
/// The errors Python returns before it parses.
pub fn _verify_package_content(
    pinned_root: &ProjectPinnedRoot,
    package_root_path: &Path,
    package_root_state: &ProjectFilesystemState,
    validate_manifest: &dyn Fn(&[u8]) -> ManifestValidation,
    digest_mismatch: &dyn Fn(&str) -> String,
) -> Result<_LoadedPackageContent, Vec<Error>> {
    let manifest_snapshot = Arc::new(
        _read_trusted_package_file_at(
            pinned_root,
            package_root_path,
            package_root_state,
            _PACKAGE_MANIFEST_FILENAME,
            _PACKAGE_MANIFEST_BYTE_LIMIT,
            ProjectDiscoveryErrorKind::ConfigRead,
            "Package manifest",
        )
        .map_err(|error| vec![error])?,
    );

    let (root_package, validation_errors) = validate_manifest(&manifest_snapshot.content);
    if !validation_errors.is_empty() {
        return Err(validation_errors);
    }
    let root_package = root_package.expect("a validated package without errors");

    let typed = _validate_typed_root_package_assets(&root_package);
    let Some(catalog) = typed.catalog else {
        return Err(typed.errors);
    };

    let mut asset_snapshots: Vec<Arc<_PackageFileContent>> = Vec::new();
    let mut asset_errors = Vec::new();
    let mut physical_identities: HashSet<ProjectPhysicalIdentity> = HashSet::new();
    for asset in &catalog.assets {
        let snapshot = match _read_trusted_package_file_at(
            pinned_root,
            package_root_path,
            package_root_state,
            &asset.path,
            parser_api::_MAX_SOURCE_UTF8_BYTES,
            ProjectDiscoveryErrorKind::SourceRead,
            "Package asset",
        ) {
            Ok(snapshot) => snapshot,
            Err(error) if error.path.is_none() => return Err(vec![error]),
            Err(error) => {
                asset_errors.push(error);
                continue;
            }
        };
        if !physical_identities.insert(snapshot.opened_state.physical_identity) {
            asset_errors.push(_error(
                ProjectDiscoveryErrorKind::ProjectPath,
                "Package asset path aliases an earlier declared physical file.",
                Some(&asset.path),
            ));
        }
        asset_snapshots.push(Arc::new(snapshot));
    }
    if !asset_errors.is_empty() {
        return Err(asset_errors);
    }

    let records: Vec<(&str, &[u8])> = catalog
        .assets
        .iter()
        .zip(&asset_snapshots)
        .map(|(asset, snapshot)| (asset.path.as_str(), snapshot.content.as_slice()))
        .collect();
    let content_digest = _compute_package_content_sha256(&manifest_snapshot.content, &records);
    if root_package
        .content_digest_pin
        .as_ref()
        .is_some_and(|pin| *pin != content_digest)
    {
        return Err(vec![_error(
            ProjectDiscoveryErrorKind::ProjectResource,
            &digest_mismatch(&content_digest),
            Some(_PACKAGE_MANIFEST_FILENAME),
        )]);
    }
    Ok(_LoadedPackageContent {
        manifest_snapshot,
        catalog,
        asset_snapshots,
        content_digest,
        modules: None,
    })
}

/// The parse half of `_load_package_content` (py: lines 441-505): every verified asset parsed
/// in manifest order, with its errors and diagnostics.
#[must_use]
pub fn _parse_package_content(
    catalog: &TypedRootPackageAssetCatalog,
    asset_snapshots: &[Arc<_PackageFileContent>],
) -> (
    Vec<Arc<_PackageModuleContent>>,
    Vec<Error>,
    Vec<Arc<Diagnostic>>,
) {
    let mut module_contents = Vec::new();
    let mut parse_errors = Vec::new();
    let mut diagnostics: Vec<Arc<Diagnostic>> = Vec::new();
    for (position, (asset, snapshot)) in catalog.assets.iter().zip(asset_snapshots).enumerate() {
        let Ok(source_text) = std::str::from_utf8(&snapshot.content) else {
            parse_errors.push(_error(
                ProjectDiscoveryErrorKind::SourceRead,
                "Package module source must be valid UTF-8.",
                Some(&asset.path),
            ));
            continue;
        };
        let parse_result = parser_api::parse_source(
            source_text,
            Some(StrOrPath::Str(&pyvalue::PyStr::from(&asset.path))),
        );
        let has_error = parse_result
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.severity == Severity::Error);
        diagnostics.extend(parse_result.diagnostics);
        if has_error {
            continue;
        }
        let Some(script) = parse_result.ast else {
            parse_errors.push(_error(
                ProjectDiscoveryErrorKind::ProjectResource,
                "Package parser produced no AST.",
                Some(&asset.path),
            ));
            continue;
        };
        // A package reads no relation body, yet its nested-relation spellings are refused as
        // outside any EXPLICIT_MODULES project (D71.05).
        let nodes = parse_result.nodes;
        diagnostics.extend(nested_relation_syntax_diagnostics(&nodes, script));
        module_contents.push(Arc::new(_PackageModuleContent {
            asset: Arc::clone(asset),
            identity: Arc::new(
                ProjectModuleIdentity::new(&pyvalue::PyStr::from(&asset.path))
                    .expect("a typed module-source path"),
            ),
            position: position as i64,
            source: Arc::clone(snapshot),
            script,
            nodes: ModuleArena(Arc::new(nodes)),
        }));
    }
    (module_contents, parse_errors, diagnostics)
}

/// py: `_project/package_loader.py:538`: read one bounded regular non-symlink package file with
/// identity checks.
///
/// # Errors
/// The `ProjectDiscoveryError` Python returns in place of the content.
pub fn _read_trusted_package_file_at(
    pinned_root: &ProjectPinnedRoot,
    package_root_path: &Path,
    package_root_state: &ProjectFilesystemState,
    logical_path: &str,
    byte_limit: usize,
    kind: ProjectDiscoveryErrorKind,
    label: &str,
) -> Result<_PackageFileContent, Error> {
    debug_assert!(package_root_path.is_absolute() && !logical_path.is_empty() && byte_limit > 0);
    let verify_root = || _verify_package_root(pinned_root, package_root_path, package_root_state);
    let failed = |message: String| -> Error {
        verify_root().unwrap_or_else(|| _error(kind, &message, Some(logical_path)))
    };
    if let Some(root_error) = verify_root() {
        return Err(root_error);
    }

    // `package_root_path.joinpath(*logical_path.split("/"))`: pathlib drops "" and "." parts,
    // and `relative_to` is lexical, so the relative parts are what is left.
    let parts: Vec<&str> = logical_path
        .split('/')
        .filter(|part| !part.is_empty() && *part != ".")
        .collect();
    if parts.is_empty() || parts.contains(&"..") {
        return Err(_error(
            ProjectDiscoveryErrorKind::ProjectPath,
            "Package file path escapes the located package root.",
            Some(logical_path),
        ));
    }
    let canonical_path: PathBuf =
        parts
            .iter()
            .fold(package_root_path.to_path_buf(), |path, part| {
                pyvalue::path::joinpath(&path, &pyvalue::PyStr::from(*part))
                    .expect("manifest text encodes")
            });
    let parent_path = canonical_path.parent().unwrap_or(package_root_path);

    let parent_state = _capture_package_parent(
        pinned_root,
        package_root_path,
        package_root_state,
        parent_path,
        logical_path,
    )?;

    let inspected_state = match _lstat_state(&canonical_path) {
        Ok(state) => state,
        Err(PathTrustError::IdentityUnavailable) => return Err(_identity_unavailable_error()),
        Err(_) => {
            return Err(failed(format!(
                "{label} file does not exist or is not accessible."
            )));
        }
    };
    if inspected_state.file_type == S_IFLNK {
        return Err(failed(format!("{label} path must not be a symbolic link.")));
    }
    if inspected_state.file_type != S_IFREG {
        return Err(failed(format!("{label} path must be a regular file.")));
    }

    let changed = || failed(format!("{label} file changed while being read."));
    let file = match _open_pinned_file(pinned_root, &canonical_path) {
        Ok(file) => file,
        Err(PathTrustError::RootChanged) => return Err(_project_root_changed_error()),
        Err(PathTrustError::IdentityUnavailable) => return Err(_identity_unavailable_error()),
        // The path is inside the pinned root, so `relative_to`'s `ValueError` cannot reach here.
        Err(error) => {
            let message = if error.is_permission_error() {
                "file does not exist or is not accessible."
            } else if matches!(
                error,
                PathTrustError::OpenedFileChanged {
                    identity_changed: false
                }
            ) {
                "file changed while being read."
            } else {
                "opened identity does not match the inspected file."
            };
            return Err(failed(format!("{label} {message}")));
        }
    };
    let read =
        || -> Result<(ProjectFilesystemState, Vec<u8>, ProjectFilesystemState), PathTrustError> {
            let opened_state = _fstat_state(&file)?;
            if opened_state.file_type != S_IFREG || opened_state != inspected_state {
                return Ok((opened_state, Vec::new(), opened_state));
            }
            let mut content = Vec::new();
            (&file)
                .take(byte_limit as u64 + 1)
                .read_to_end(&mut content)?;
            Ok((opened_state, content, _fstat_state(&file)?))
        };
    let (opened_state, content, final_opened_state) = match read() {
        Ok(read) => read,
        Err(PathTrustError::IdentityUnavailable) => return Err(_identity_unavailable_error()),
        Err(_) => return Err(changed()),
    };
    drop(file);
    if opened_state.file_type != S_IFREG || opened_state != inspected_state {
        return Err(failed(format!(
            "{label} opened identity does not match the inspected file."
        )));
    }
    if final_opened_state != opened_state {
        return Err(changed());
    }
    let final_inspected_state = match _lstat_state(&canonical_path) {
        Ok(state) => state,
        Err(PathTrustError::IdentityUnavailable) => return Err(_identity_unavailable_error()),
        Err(_) => return Err(changed()),
    };
    if final_inspected_state.file_type == S_IFLNK || final_inspected_state != inspected_state {
        return Err(changed());
    }

    let final_parent_state = _capture_package_parent(
        pinned_root,
        package_root_path,
        package_root_state,
        parent_path,
        logical_path,
    )?;
    if final_parent_state != parent_state {
        return Err(_error(
            kind,
            &format!("{label} parent directory changed while being read."),
            Some(logical_path),
        ));
    }
    if let Some(root_error) = verify_root() {
        return Err(root_error);
    }
    if content.len() > byte_limit {
        return Err(_error(
            kind,
            &format!("{label} exceeds the maximum supported size of {byte_limit} bytes."),
            Some(logical_path),
        ));
    }
    Ok(_PackageFileContent {
        logical_path: logical_path.to_owned(),
        content,
        opened_state,
    })
}

/// py: `_project/package_loader.py:739`: capture one package file parent without following
/// directory symlinks.
///
/// # Errors
/// The `ProjectDiscoveryError` Python returns in place of the state.
pub fn _capture_package_parent(
    pinned_root: &ProjectPinnedRoot,
    package_root_path: &Path,
    package_root_state: &ProjectFilesystemState,
    parent_path: &Path,
    logical_path: &str,
) -> Result<ProjectFilesystemState, Error> {
    let failed = |kind, message: &str| {
        _verify_package_root(pinned_root, package_root_path, package_root_state)
            .unwrap_or_else(|| _error(kind, message, Some(logical_path)))
    };
    match _capture_pinned_directory_state(pinned_root, parent_path) {
        Ok(state) => Ok(state),
        Err(PathTrustError::RootChanged) => Err(_project_root_changed_error()),
        Err(PathTrustError::IdentityUnavailable) => Err(_identity_unavailable_error()),
        Err(PathTrustError::SymbolicLinkTraversal) => Err(failed(
            ProjectDiscoveryErrorKind::ProjectPath,
            "Package file path must not traverse symbolic links.",
        )),
        // `OSError` or `RuntimeError`
        Err(_) => Err(failed(
            ProjectDiscoveryErrorKind::ProjectResource,
            "Package file parent directory is not accessible or changed.",
        )),
    }
}

/// py: `_project/package_loader.py:778`: require the project and package roots to retain their
/// located identities.
#[must_use]
pub fn _verify_package_root(
    pinned_root: &ProjectPinnedRoot,
    package_root_path: &Path,
    package_root_state: &ProjectFilesystemState,
) -> Option<Error> {
    let changed = || {
        _error(
            ProjectDiscoveryErrorKind::ProjectResource,
            "Located package root changed after location.",
            None,
        )
    };
    match _capture_pinned_directory_state(pinned_root, package_root_path) {
        Ok(current_state) if current_state == *package_root_state => None,
        Ok(_) => Some(changed()),
        Err(PathTrustError::RootChanged) => Some(_project_root_changed_error()),
        Err(PathTrustError::IdentityUnavailable) => Some(_identity_unavailable_error()),
        // `OSError` or `RuntimeError`
        Err(_) => Some(changed()),
    }
}

/// py: `_project/package_loader.py:809`
#[must_use]
pub fn _project_root_changed_error() -> Error {
    _error(
        ProjectDiscoveryErrorKind::ProjectRoot,
        "Project root identity changed during project loading.",
        None,
    )
}

/// py: `_project/package_loader.py:817`
#[must_use]
pub fn _identity_unavailable_error() -> Error {
    _error(
        ProjectDiscoveryErrorKind::ProjectResource,
        "Project filesystem identity is unavailable.",
        None,
    )
}

/// py: `_project/package_loader.py:825`
#[must_use]
pub fn _error(kind: ProjectDiscoveryErrorKind, message: &str, path: Option<&str>) -> Error {
    Arc::new(ProjectDiscoveryError {
        kind,
        message: message.to_owned(),
        path: path.map(pyvalue::PyStr::from),
    })
}
