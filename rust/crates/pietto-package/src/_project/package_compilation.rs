//! Native only, no Python twin: the front half of package compilation (PC0 signature, PC2 body;
//! PC.02 (3) in docs/decisions.md).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_project_base::_project::path_trust::{ProjectFilesystemState, ProjectPhysicalIdentity};
use pietto_project_core::_project::model::{
    ProjectConfigLoadResult, ProjectDiscoveryError, ProjectDiscoveryErrorKind, ProjectInput,
    ProjectRootPackageActivation,
};
use pietto_project_core::_project::module_carrier::ProjectModuleIdentity;
use pietto_project_core::_project::module_package_compilation::{
    ProjectCompiledPackage, ProjectPackageCompilation,
};
use pietto_project_core::_project::selected_input_index::ProjectSelectedInputEntry;
use pietto_project_core::_project::trusted_source::ProjectTrustedSourceSnapshot;
use pyvalue::PyStr;
use pyvalue::repr::repr_str;
use sha2::{Digest, Sha256};

use crate::_project::discovery::{_SELECTED_STATUS, PROJECT_CONFIG_FILENAME};
use crate::_project::package_load_plan::{
    _build_package_load_plan_with, _build_unpinned_package_load_plan, _dependency_prefix,
    _package_canonical_path, _package_catalog, _package_coordinate, _package_project_path,
    LoadedPackage, PackageLoadPlan, same_package,
};
use crate::_project::package_loader::{_error, _load_root_package_with};
use crate::_project::package_locator::_locate_root_package;
use crate::_project::package_manifest::_PACKAGE_MANIFEST_FILENAME;
use crate::_project::package_rejection::{_coordinate_text, _diagnose_blocker, _occurrence_text};

type Error = Arc<ProjectDiscoveryError>;

/// `mount/path`, or `path` when the mount is `.`: a package-relative path made project-relative.
/// Mounts and typed asset paths are normalized, so an asset's rebased path is its K.
pub(crate) fn rebase(mount: &str, path: &str) -> String {
    if mount == "." {
        path.to_owned()
    } else {
        format!("{mount}/{path}")
    }
}

/// `error` with its package-relative path made project-relative beneath `mount`, as this load
/// reports a dependency's errors (`pietto fetch` reports a decoded stream's the same way).
#[must_use]
pub fn rebased(error: &Error, mount: &str) -> Error {
    match &error.path {
        Some(path) if mount != "." => Arc::new(ProjectDiscoveryError {
            path: Some(pyvalue::pycat!(mount, "/", path)),
            ..ProjectDiscoveryError::clone(error)
        }),
        _ => Arc::clone(error),
    }
}

/// `package_root.joinpath(*path.split("/"))`, as the loader opens a package file.
fn join(package_root: &Path, path: &str) -> PathBuf {
    path.split('/')
        .fold(package_root.to_path_buf(), |joined, part| {
            pyvalue::path::joinpath(joined, &PyStr::from(part)).expect("manifest text encodes")
        })
}

/// The manifest's opened state and each asset's verified bytes and opened state, in manifest
/// order.
pub(crate) fn package_files(
    package: &LoadedPackage,
) -> (ProjectFilesystemState, Vec<(&[u8], ProjectFilesystemState)>) {
    match package {
        LoadedPackage::LoadedRootPackage(p) => (
            p.manifest_snapshot.opened_state,
            p.asset_snapshots
                .iter()
                .map(|s| (s.content.as_slice(), s.opened_state))
                .collect(),
        ),
        LoadedPackage::LoadedDependencyPackage(p) => (
            p.content.manifest_snapshot.opened_state,
            p.content
                .asset_snapshots
                .iter()
                .map(|s| (s.content.as_slice(), s.opened_state))
                .collect(),
        ),
    }
}

/// One package module while the tree is mounted.
struct Module<'a> {
    key: Arc<ProjectModuleIdentity>,
    package: usize,
    asset: String,
    canonical_path: PathBuf,
    content: &'a [u8],
    state: ProjectFilesystemState,
}

/// Locate, load and plan the package tree of the schema-4 root `config_result` loaded: the first
/// step of [`load_package_compilation`], with its errors. Without `pinned` no pin is compared
/// ([`_build_unpinned_package_load_plan`]), the root's own included.
///
/// # Errors
/// The step's errors, each package-relative `path` rebased onto the failing package's mount.
pub(crate) fn _load_package_plan(
    config_result: &ProjectConfigLoadResult,
    pinned: bool,
    frames: u32,
) -> Result<Arc<PackageLoadPlan>, Vec<Error>> {
    if !config_result.ok() {
        return Err(config_result.errors.clone());
    }
    let pinned_root = config_result
        .pinned_root
        .as_ref()
        .expect("AssertionError: pinned root");
    let activation = config_result
        .config
        .as_ref()
        .and_then(|config| config.root_package.as_ref())
        .expect("AssertionError: root package activation");
    let activation = if pinned {
        Arc::clone(activation)
    } else {
        Arc::new(ProjectRootPackageActivation {
            sha256: None,
            ..ProjectRootPackageActivation::clone(activation)
        })
    };
    let location = _locate_root_package(pinned_root, &activation);
    let Some(located_root) = &location.located_root else {
        return Err(location.errors);
    };

    // Root manifest validation names the manifest by its K already, and pietto.toml for a value
    // that stands there; every other root-load path is package-relative, as the loader reports
    // them, and none of those is pietto.toml.
    let root_mount = activation.path.as_str();
    let root_manifest = rebase(root_mount, _PACKAGE_MANIFEST_FILENAME);
    let load = _load_root_package_with(located_root, frames.saturating_sub(1));
    let Some(root) = &load.loaded_package else {
        return Err(load
            .errors
            .iter()
            .map(|error| {
                if error
                    .path
                    .as_ref()
                    .is_some_and(|path| *path == root_manifest || *path == PROJECT_CONFIG_FILENAME)
                {
                    Arc::clone(error)
                } else {
                    rebased(error, root_mount)
                }
            })
            .collect());
    };

    let build = if pinned {
        _build_package_load_plan_with
    } else {
        _build_unpinned_package_load_plan
    };
    let plan_result = build(root, frames.saturating_sub(1));
    let Some(plan) = plan_result.plan else {
        let mount = plan_result.failed.as_ref().map_or(root_mount, |failed| {
            failed.occurrence.resolved_project_path.as_str()
        });
        let mut errors: Vec<Error> = plan_result
            .errors
            .iter()
            .map(|error| rebased(error, mount))
            .collect();
        errors.extend(plan_result.blockers.iter().map(|blocker| {
            let declaring = _package_project_path(&blocker.location.occurrence.declaring_package);
            _error(
                ProjectDiscoveryErrorKind::ProjectPath,
                &_diagnose_blocker(blocker).message,
                Some(&rebase(declaring, _PACKAGE_MANIFEST_FILENAME)),
            )
        }));
        return Err(errors);
    };
    Ok(plan)
}

/// Locate, verify and plan the package tree of the schema-4 root `config_result` loaded, then
/// mount it: the compilation and every module's verified snapshot, in K order. Every byte is
/// read and verified once; nothing is parsed. Any failure stops the front half and returns
/// every error of its step: the loader's kinds and texts (a dependency's prefixed), each
/// package-relative `path` rebased onto the failing package's mount; a plan blocker as
/// `project_path` with its rejection text at the declaring manifest's K; a dependency whose
/// mount gives an asset no valid K (`../c:dep`) as `project_path` naming its occurrence, at the
/// declaring package's directory joined to the path as written; two modules with one K, or one
/// physical file that is an asset of two packages, as `project_path` naming both occurrences; a
/// module that is not UTF-8 as the loader's `source_read` (a dependency's prefixed) at its K.
/// `frames` counts Python frames as in [`crate::_project::config`].
///
/// # Errors
/// The front half's errors.
#[allow(clippy::type_complexity)] // the frozen signature (PC0)
pub fn load_package_compilation(
    config_result: &ProjectConfigLoadResult,
    frames: u32,
) -> Result<
    (
        Arc<ProjectPackageCompilation>,
        Vec<Arc<ProjectTrustedSourceSnapshot>>,
    ),
    Vec<Arc<ProjectDiscoveryError>>,
> {
    let plan = _load_package_plan(config_result, true, frames)?;

    let mut packages = Vec::new();
    let mut coordinates = Vec::new();
    let mut modules: Vec<Module> = Vec::new();
    let mut refusals = Vec::new();
    for (position, entry) in plan.entries.iter().enumerate() {
        let declaring = &entry.package;
        let coordinate = Arc::clone(_package_coordinate(declaring));
        let mount = _package_project_path(declaring);
        let canonical = _package_canonical_path(declaring);
        let catalog = _package_catalog(declaring);
        // ProjectModuleIdentity is the authority on K; a mount that gives an asset no K refuses
        // its whole package.
        let keys = catalog
            .assets
            .iter()
            .map(|asset| ProjectModuleIdentity::new(&PyStr::from(rebase(mount, &asset.path))))
            .collect::<Result<Vec<_>, _>>();
        let keys = match &entry.package {
            LoadedPackage::LoadedRootPackage(_) => keys.expect(
                "a root K is valid: config refuses a drive-letter [package].path, the loader a \
                 drive-shaped asset path, and Windows cannot locate a root whose second \
                 character is ':'",
            ),
            LoadedPackage::LoadedDependencyPackage(dependency) => {
                let Ok(keys) = keys else {
                    let occurrence = &dependency.location.occurrence;
                    refusals.push(_error(
                        ProjectDiscoveryErrorKind::ProjectPath,
                        &format!(
                            "Package dependency path does not resolve to a valid project path: \
                             {}.",
                            _occurrence_text(occurrence)
                        ),
                        Some(&rebase(
                            _package_project_path(&occurrence.declaring_package),
                            &occurrence.declaration.path,
                        )),
                    ));
                    continue;
                };
                keys
            }
        };
        let (manifest_state, files) = package_files(&entry.package);
        let mut assets = IndexMap::new();
        for ((asset, key), (content, state)) in catalog.assets.iter().zip(keys).zip(files) {
            let key = Arc::new(key);
            assets.insert(asset.path.clone(), Arc::clone(&key));
            modules.push(Module {
                key,
                package: position,
                asset: asset.path.clone(),
                canonical_path: join(canonical, &asset.path),
                content,
                state,
            });
        }
        let dependencies = entry
            .dependencies
            .iter()
            .map(|edge| {
                plan.entries
                    .iter()
                    .position(|target| same_package(&target.package, &edge.package))
                    .expect("a planned dependency")
            })
            .collect();
        packages.push(ProjectCompiledPackage {
            namespace: coordinate.identity.namespace.clone(),
            name: coordinate.identity.name.clone(),
            version: coordinate.exact_version.clone(),
            mount: mount.to_owned(),
            manifest_path: rebase(mount, _PACKAGE_MANIFEST_FILENAME),
            manifest_canonical_path: join(canonical, _PACKAGE_MANIFEST_FILENAME),
            manifest_state: Arc::new(manifest_state),
            root: matches!(entry.package, LoadedPackage::LoadedRootPackage(_)),
            assets,
            dependencies,
        });
        coordinates.push(coordinate);
    }
    if !refusals.is_empty() {
        return Err(refusals);
    }

    // Each module has one K and one physical file across the tree; the loader already refused
    // both within one package. No winner: every later occurrence names the first.
    let occurrence = |module: &Module| {
        format!(
            "{} asset={}",
            _coordinate_text(&coordinates[module.package]),
            repr_str(&PyStr::from(module.asset.as_str()))
        )
    };
    let collision = |what: &str, first: &Module, module: &Module| {
        _error(
            ProjectDiscoveryErrorKind::ProjectPath,
            &format!(
                "{what}: {} | {}. No package winner was selected.",
                occurrence(first),
                occurrence(module)
            ),
            module.key.path.as_str(),
        )
    };
    let mut errors = Vec::new();
    let mut by_key: HashMap<&PyStr, &Module> = HashMap::new();
    let mut by_file: HashMap<ProjectPhysicalIdentity, &Module> = HashMap::new();
    for module in &modules {
        if let Some(first) = by_key.get(&module.key.path) {
            errors.push(collision(
                "Package modules of two packages share one project path",
                first,
                module,
            ));
            continue;
        }
        by_key.insert(&module.key.path, module);
        if let Some(first) = by_file.get(&module.state.physical_identity) {
            errors.push(collision(
                "Package assets of two packages are one physical file",
                first,
                module,
            ));
            continue;
        }
        by_file.insert(module.state.physical_identity, module);
    }
    if !errors.is_empty() {
        return Err(errors);
    }

    modules.sort_by(|a, b| a.key.path.cmp(&b.key.path));
    let mut module_package = IndexMap::new();
    let mut snapshots = Vec::new();
    for (position, module) in modules.iter().enumerate() {
        module_package.insert(Arc::clone(&module.key), module.package);
        let Ok(source_text) = std::str::from_utf8(module.content) else {
            let prefix = if packages[module.package].root {
                String::new()
            } else {
                _dependency_prefix(&coordinates[module.package])
            };
            errors.push(_error(
                ProjectDiscoveryErrorKind::SourceRead,
                &format!("{prefix}Package module source must be valid UTF-8."),
                module.key.path.as_str(),
            ));
            continue;
        };
        let state = Arc::new(module.state);
        let selected_input = Arc::new(ProjectSelectedInputEntry {
            identity: Arc::clone(&module.key),
            position: position as i64,
            project_input: Arc::new(ProjectInput {
                path: module.key.path.clone(),
                status: _SELECTED_STATUS.to_owned(),
            }),
            canonical_path: module.canonical_path.clone(),
            logical_leaf_state: Arc::clone(&state),
            final_target_state: Arc::clone(&state),
            final_leaf_is_symlink: false,
            symlink_target: None,
        });
        snapshots.push(Arc::new(ProjectTrustedSourceSnapshot {
            selected_input,
            byte_count: module.content.len() as i64,
            sha256: Sha256::digest(module.content)
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect(),
            source_text: source_text.to_owned(),
            constants: Vec::new(),
            opened_target_state: state,
        }));
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    Ok((
        Arc::new(ProjectPackageCompilation {
            packages,
            module_package,
        }),
        snapshots,
    ))
}
