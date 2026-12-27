//! Native only (Q16c, T11 and T12): what the `pietto package` commands compute. `pack` gives the
//! stream of one package directory and its pin; `repin` gives the bytes of every manifest, and of
//! `pietto.toml`, that new pins of the named packages change; `update` gives them for one package
//! that another version replaces. All read under the trusted loader's rules and write nothing:
//! the command writes, checks and restores.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use pietto_project_base::_project::path_trust::{
    _capture_pinned_directory_state, _lstat_state, _pin_project_root, ProjectFilesystemState,
    ProjectPinnedRoot,
};
use pietto_project_core::_project::model::{
    ProjectConfigLoadResult, ProjectDiscoveryError, ProjectDiscoveryErrorKind,
};
use pietto_project_core::_project::module_carrier::ProjectCompilationMode;
use pietto_toml::_project::toml_text::load_toml_text;
use pietto_toml::value::{Table, Value};

use crate::_project::config::{
    _PACKAGE_TABLE_HEADER, _ReadError, _read_project_config_bytes, _toml_tables_equivalent,
    HeaderPattern,
};
use crate::_project::discovery::PROJECT_CONFIG_FILENAME;
use crate::_project::package_compilation::{_load_package_plan, package_files, rebase};
use crate::_project::package_load_plan::{
    _coordinate_text, _dependency_pin_errors, _package_canonical_path, _package_catalog,
    _package_content_digest, _package_coordinate, _package_directory_state, _package_project_path,
    LoadedPackage, PackageDependencyEdge, PackageDependencyOccurrence, PackageLoadPlan,
    same_package,
};
use crate::_project::package_loader::{
    _compute_package_content_sha256, _error, _load_package_content,
};
use crate::_project::package_manifest::{
    _DEPENDENCY_HEADER, _PACKAGE_MANIFEST_FILENAME, _is_strict_semver,
    _normalize_package_manifest_at_path, PackageCoordinate, PackageIdentity,
    PackageManifestDependency, ValidatedRootPackage,
};
use crate::_project::package_stream::{_PACKAGE_STREAM_BYTE_LIMIT, _encode_package_stream};

type Error = Arc<ProjectDiscoveryError>;

/// Why a package command stops before it writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PackageCommandError {
    /// The command's own refusal: its kind and text.
    Refused { kind: &'static str, text: String },
    /// The loader's errors, which the command prints as `check --project` does.
    Loader(Vec<Error>),
}

fn refused(kind: &'static str, text: String) -> PackageCommandError {
    PackageCommandError::Refused { kind, text }
}

/// One package directory's stream and its pin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackedPackage {
    /// The directory's canonical path.
    pub canonical_path: PathBuf,
    pub pin: String,
    pub stream: Vec<u8>,
}

/// Reads the package in `directory` as a load reads a root package without a pin, and frames it.
/// `frames` counts Python frames as in [`crate::_project::config`].
///
/// # Errors
/// A directory that cannot be pinned, the loader's errors, or a stream that fetch would refuse.
pub fn pack_package(directory: &Path, frames: u32) -> Result<PackedPackage, PackageCommandError> {
    let unreadable = || {
        refused(
            "package_input",
            format!("{} is not a readable directory.", directory.display()),
        )
    };
    let pinned = _pin_project_root(directory).map_err(|_| unreadable())?;
    let state = _capture_pinned_directory_state(&pinned, &pinned.canonical_path)
        .map_err(|_| unreadable())?;
    let validate = |bytes: &[u8]| {
        let normalized =
            _normalize_package_manifest_at_path(_PACKAGE_MANIFEST_FILENAME, bytes, frames);
        let Some(manifest) = normalized.manifest else {
            return (None, normalized.errors);
        };
        let mut errors = Vec::new();
        if !_is_strict_semver(&manifest.version) {
            errors.push(_error(
                ProjectDiscoveryErrorKind::ConfigSchema,
                "Loaded package manifest version must be strict SemVer 2.0.0.",
                Some(_PACKAGE_MANIFEST_FILENAME),
            ));
        }
        for declaration in &manifest.dependencies {
            errors.extend(_dependency_pin_errors(declaration));
        }
        if !errors.is_empty() {
            return (None, errors);
        }
        let package = ValidatedRootPackage {
            manifest_path: _PACKAGE_MANIFEST_FILENAME.to_owned(),
            coordinate: Arc::new(PackageCoordinate {
                identity: Arc::new(PackageIdentity {
                    namespace: manifest.namespace.clone(),
                    name: manifest.name.clone(),
                }),
                exact_version: manifest.version.clone(),
            }),
            content_digest_pin: None,
            manifest,
        };
        (Some(Arc::new(package)), Vec::new())
    };
    let loaded = _load_package_content(
        &pinned,
        &pinned.canonical_path,
        &state,
        &validate,
        // Nothing is compared: the package has no pin yet.
        &|_| String::new(),
    );
    let Some(content) = loaded.content else {
        return Err(PackageCommandError::Loader(loaded.errors));
    };
    let assets: Vec<(&str, &[u8])> = content
        .asset_snapshots
        .iter()
        .map(|asset| (asset.logical_path.as_str(), asset.content.as_slice()))
        .collect();
    let errors: Vec<Error> = assets
        .iter()
        .filter(|(_, bytes)| std::str::from_utf8(bytes).is_err())
        .map(|(path, _)| {
            _error(
                ProjectDiscoveryErrorKind::SourceRead,
                "Package module source must be valid UTF-8.",
                Some(path),
            )
        })
        .collect();
    if !errors.is_empty() {
        return Err(PackageCommandError::Loader(errors));
    }
    let stream = _encode_package_stream(&content.manifest_snapshot.content, &assets);
    if stream.len() > _PACKAGE_STREAM_BYTE_LIMIT {
        return Err(refused(
            "package_input",
            format!(
                "The stream of {} exceeds the stream size limit.",
                directory.display()
            ),
        ));
    }
    Ok(PackedPackage {
        canonical_path: pinned.canonical_path,
        pin: content.content_digest.clone(),
        stream,
    })
}

/// One package that `repin` names, or whose manifest a command rewrites, and that a pin covers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepinnedPackage {
    pub namespace: String,
    pub name: String,
    pub version: String,
    /// The package directory, project-relative.
    pub path: String,
    /// The distinct pins its declarers hold, in walk order.
    pub old_pins: Vec<String>,
    pub new_pin: String,
}

/// One file with new pins: what was read, and what replaces it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RewrittenFile {
    /// Project-relative.
    pub path: String,
    pub canonical_path: PathBuf,
    /// The state of the directory that holds it.
    pub directory: ProjectFilesystemState,
    pub opened: ProjectFilesystemState,
    pub old: Vec<u8>,
    pub new: Vec<u8>,
}

/// What `repin` and `update` write, and the packages they re-pin, each after its dependencies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepinPlan {
    pub pinned_root: Arc<ProjectPinnedRoot>,
    pub packages: Vec<RepinnedPackage>,
    pub files: Vec<RewrittenFile>,
}

/// A project's package tree, loaded without comparing a pin.
#[derive(Debug, Clone)]
struct PackageTree {
    pinned_root: Arc<ProjectPinnedRoot>,
    /// The root's own pin in `pietto.toml`.
    root_pin: Option<String>,
    plan: Arc<PackageLoadPlan>,
}

/// One package that `update` puts in another's place.
struct Replacement<'a> {
    index: usize,
    version: &'a str,
    pin: &'a str,
}

/// The new pins of the packages `named` (`NS/NAME`) in the tree of `config_result`, and of every
/// package above them, up to the root's own pin in `pietto.toml`. A package that is not named must
/// match every pin it has, so no byte that the user did not name is pinned.
/// `frames` counts Python frames as in [`crate::_project::config`].
///
/// # Errors
/// The loader's errors but a stale pin, or the command's refusal.
pub fn plan_repin(
    config_result: &ProjectConfigLoadResult,
    named: &[String],
    frames: u32,
) -> Result<RepinPlan, PackageCommandError> {
    let tree = PackageTree::load(config_result, frames)?;
    let mut selected = BTreeSet::new();
    for name in named {
        let index = tree.find(name)?;
        if tree.is_root(index) && tree.root_pin.is_none() {
            return Err(refused(
                "package_selection",
                format!(
                    "{name} is the root package, and {PROJECT_CONFIG_FILENAME} holds no sha256 for it."
                ),
            ));
        }
        selected.insert(index);
    }
    tree.new_pins(&selected, None, "name it to re-pin it", frames)
}

/// The package that `pietto package update` replaces.
#[derive(Debug, Clone)]
pub struct UpdateTarget {
    tree: PackageTree,
    index: usize,
}

/// The package `name` (`NS/NAME`) of the tree of `config_result`, every pin of which must match,
/// so `update` neither discards nor pins a change that nobody looked at.
///
/// # Errors
/// The loader's errors but a stale pin, or the command's refusal.
pub fn find_update(
    config_result: &ProjectConfigLoadResult,
    name: &str,
    frames: u32,
) -> Result<UpdateTarget, PackageCommandError> {
    let tree = PackageTree::load(config_result, frames)?;
    let index = tree.find(name)?;
    if tree.is_root(index) {
        return Err(refused(
            "package_selection",
            format!("{name} is the root package; update replaces a dependency."),
        ));
    }
    let target = UpdateTarget { tree, index };
    if target.mount() == "." {
        return Err(refused(
            "package_selection",
            format!("{name} is in the project's own directory, which update does not replace."),
        ));
    }
    target.new_pins(None, frames)?;
    Ok(target)
}

/// One package of the tree beside a new version of the target.
#[derive(Debug, Clone, Copy)]
pub struct TreePackage<'a> {
    /// The package directory, project-relative.
    pub mount: &'a str,
    pub coordinate: &'a PackageCoordinate,
    pub pin: &'a str,
    /// Whether the project still declares it with the new version in place.
    pub reached: bool,
    /// Whether it is the target or depends on it.
    pub above: bool,
    /// Whether the root declares it.
    pub direct: bool,
    /// Whether it is the target or the old version leads to it.
    pub before: bool,
}

/// One dependency that a new version of the target, or a package that comes with it, declares.
#[derive(Debug, Clone)]
pub struct Declared {
    /// The coordinate of the package that declares it, as text.
    pub by: String,
    /// The place it declares, project-relative.
    pub mount: String,
    pub dependency: Arc<PackageManifestDependency>,
}

impl TreePackage<'_> {
    /// Whether `dependency` names this package, whatever its version.
    #[must_use]
    pub fn is(&self, dependency: &PackageManifestDependency) -> bool {
        let identity = &self.coordinate.identity;
        identity.namespace == dependency.namespace && identity.name == dependency.name
    }
}

/// Which packages `edges` lead to from the package `from`, itself included.
fn led(edges: &[Vec<usize>], from: usize) -> Vec<bool> {
    let mut led = vec![false; edges.len()];
    let mut pending = vec![from];
    while let Some(index) = pending.pop() {
        if !std::mem::replace(&mut led[index], true) {
            pending.extend(&edges[index]);
        }
    }
    led
}

impl UpdateTarget {
    fn package(&self) -> &LoadedPackage {
        &self.tree.plan.entries[self.index].package
    }

    fn new_pins(
        &self,
        replaced: Option<&Replacement<'_>>,
        frames: u32,
    ) -> Result<RepinPlan, PackageCommandError> {
        let remedy = "restore it, or re-pin it with pietto package repin";
        self.tree
            .new_pins(&BTreeSet::new(), replaced, remedy, frames)
    }

    /// The package directory, project-relative.
    #[must_use]
    pub fn mount(&self) -> &str {
        _package_project_path(self.package())
    }

    #[must_use]
    pub fn coordinate(&self) -> &PackageCoordinate {
        _package_coordinate(self.package())
    }

    #[must_use]
    pub fn pin(&self) -> &str {
        _package_content_digest(self.package())
    }

    /// The state of the package directory.
    #[must_use]
    pub fn directory(&self) -> ProjectFilesystemState {
        _package_directory_state(self.package())
    }

    /// Each file of the package, relative to its directory, in the state it was read in.
    #[must_use]
    pub fn files(&self) -> Vec<(String, ProjectFilesystemState)> {
        let (manifest, assets) = package_files(self.package());
        let catalog = _package_catalog(self.package());
        std::iter::once((_PACKAGE_MANIFEST_FILENAME.to_owned(), manifest))
            .chain(
                (catalog.assets.iter().zip(assets))
                    .map(|(asset, (_, state))| (asset.path.clone(), state)),
            )
            .collect()
    }

    /// The package of the tree in the directory `path`, project-relative.
    #[must_use]
    pub fn member(&self, path: &str) -> Option<&PackageCoordinate> {
        let mut packages = self.tree.plan.entries.iter().map(|entry| &entry.package);
        packages
            .find(|package| _package_project_path(package) == path)
            .map(|package| &**_package_coordinate(package))
    }

    /// The package of the tree that lists the file `path`, project-relative.
    #[must_use]
    pub fn owner(&self, path: &str) -> Option<&PackageCoordinate> {
        self.listed()
            .find(|(_, file)| file == path)
            .map(|(package, _)| &**_package_coordinate(package))
    }

    /// The directories, project-relative, of the other packages of the tree that list a file in
    /// the directory `path`.
    #[must_use]
    pub fn neighbours(&self, path: &str) -> BTreeSet<&str> {
        let inside = |file: &str| {
            file.strip_prefix(path)
                .is_some_and(|rest| rest.starts_with('/'))
        };
        self.listed()
            .filter(|(package, file)| inside(file) && !same_package(package, self.package()))
            .map(|(package, _)| _package_project_path(package))
            .collect()
    }

    /// Every file of the tree, project-relative, with the package that lists it.
    fn listed(&self) -> impl Iterator<Item = (&LoadedPackage, String)> {
        self.tree.plan.entries.iter().flat_map(|entry| {
            let package = &entry.package;
            let mount = _package_project_path(package);
            let assets = _package_catalog(package).assets.iter();
            std::iter::once(_PACKAGE_MANIFEST_FILENAME)
                .chain(assets.map(|asset| asset.path.as_str()))
                .map(move |file| (package, rebase(mount, file)))
        })
    }

    /// The stream of the package that `pin` pins, when the directory `path`, project-relative,
    /// holds it.
    #[must_use]
    pub fn held(&self, path: &str, pin: &str, frames: u32) -> Option<Vec<u8>> {
        let directory = self.tree.pinned_root.canonical_path.join(path);
        let packed = pack_package(&directory, frames).ok()?;
        (packed.pin == pin).then_some(packed.stream)
    }

    /// Every package of the tree, the root last, when a new version of this one declares
    /// `declared`, itself and through the packages that come with it.
    #[must_use]
    pub fn with(&self, declared: &[Declared]) -> Vec<TreePackage<'_>> {
        let entries = &self.tree.plan.entries;
        let mut packages: Vec<TreePackage<'_>> = Vec::with_capacity(entries.len());
        let mut edges: Vec<Vec<usize>> = Vec::with_capacity(entries.len());
        // The plan lists each package after its dependencies.
        for (index, entry) in entries.iter().enumerate() {
            let position = |edge: &Arc<PackageDependencyEdge>| {
                entries[..index]
                    .iter()
                    .position(|entry| same_package(&entry.package, &edge.package))
            };
            let targets: Vec<usize> = entry.dependencies.iter().filter_map(position).collect();
            packages.push(TreePackage {
                mount: _package_project_path(&entry.package),
                coordinate: _package_coordinate(&entry.package),
                pin: _package_content_digest(&entry.package),
                reached: false,
                above: index == self.index || targets.iter().any(|&target| packages[target].above),
                direct: false,
                before: false,
            });
            edges.push(targets);
        }
        for &target in edges.last().into_iter().flatten() {
            packages[target].direct = true;
        }
        let before = led(&edges, self.index);
        edges[self.index] = declared
            .iter()
            .filter_map(|entry| {
                let mut found = packages.iter();
                found.position(|package| {
                    package.mount == entry.mount && package.is(&entry.dependency)
                })
            })
            .collect();
        let reached = led(&edges, entries.len() - 1);
        for (package, (before, reached)) in packages.iter_mut().zip(before.into_iter().zip(reached))
        {
            (package.before, package.reached) = (before, reached);
        }
        packages
    }

    /// `declared`, then what the packages of the tree declare that it leads to.
    #[must_use]
    pub fn leads_to(&self, declared: &[Declared]) -> Vec<Declared> {
        let tree = self.with(declared);
        let mut all = declared.to_vec();
        let mut seen = BTreeSet::new();
        let mut next = 0;
        while let Some(entry) = all.get(next).cloned() {
            next += 1;
            // One above the target makes a cycle, which the check names.
            let held = tree.iter().position(|package| {
                package.mount == entry.mount && package.is(&entry.dependency) && !package.above
            });
            let Some(index) = held.filter(|&index| seen.insert(index)) else {
                continue;
            };
            let by = _coordinate_text(tree[index].coordinate);
            let edges = self.tree.plan.entries[index].dependencies.iter();
            all.extend(edges.map(|edge| Declared {
                by: by.clone(),
                mount: edge.occurrence.resolved_project_path.clone(),
                dependency: Arc::clone(&edge.occurrence.declaration),
            }));
        }
        all
    }

    /// The packages of the tree, by coordinate and directory, that the tree of `config_result`
    /// does not hold.
    ///
    /// # Errors
    /// The loader's errors.
    pub fn undeclared(
        &self,
        config_result: &ProjectConfigLoadResult,
        frames: u32,
    ) -> Result<Vec<(&PackageCoordinate, &str)>, PackageCommandError> {
        let now = PackageTree::load(config_result, frames)?;
        let now: BTreeSet<&str> = (now.plan.entries.iter())
            .map(|entry| _package_project_path(&entry.package))
            .collect();
        let packages = self.tree.plan.entries.iter().map(|entry| &entry.package);
        Ok(packages
            .map(|package| {
                let coordinate: &PackageCoordinate = _package_coordinate(package);
                (coordinate, _package_project_path(package))
            })
            .filter(|(_, mount)| !now.contains(mount))
            .collect())
    }

    /// The occurrence that a declarer of `version` with `pin` at this place has: what the stream
    /// is decoded for. It has no `source`, which `update` never reads.
    #[must_use]
    pub fn occurrence(&self, version: &str, pin: &str) -> Option<PackageDependencyOccurrence> {
        let old = &self.declarer()?.declaration;
        let declaration = PackageManifestDependency {
            version: version.to_owned(),
            sha256: pin.to_owned(),
            ..PackageManifestDependency::clone(old)
        };
        self.occurrence_of(self.mount(), &declaration)
    }

    /// The occurrence that a stream is decoded for: `declaration`, whose package stands at
    /// `mount`. The declaring package is one that declares this package: the one that comes with
    /// `declaration` is not loaded.
    #[must_use]
    pub fn occurrence_of(
        &self,
        mount: &str,
        declaration: &PackageManifestDependency,
    ) -> Option<PackageDependencyOccurrence> {
        Some(PackageDependencyOccurrence {
            declaration: Arc::new(PackageManifestDependency {
                source: None,
                ..declaration.clone()
            }),
            coordinate: Arc::new(PackageCoordinate {
                identity: Arc::new(PackageIdentity {
                    namespace: declaration.namespace.clone(),
                    name: declaration.name.clone(),
                }),
                exact_version: declaration.version.clone(),
            }),
            content_digest_pin: declaration.sha256.clone(),
            resolved_project_path: mount.to_owned(),
            ..self.declarer()?.clone()
        })
    }

    fn declarer(&self) -> Option<&PackageDependencyOccurrence> {
        let entries = self.tree.plan.entries.iter();
        let mut edges = entries.flat_map(|entry| &entry.dependencies);
        let edge = edges.find(|edge| same_package(&edge.package, self.package()))?;
        Some(&edge.occurrence)
    }

    /// The new version and pin in every manifest that declares the package, and the new pins of
    /// every package above it, up to the root's own.
    ///
    /// # Errors
    /// A manifest that cannot be rewritten in place.
    pub fn plan(
        &self,
        version: &str,
        pin: &str,
        frames: u32,
    ) -> Result<RepinPlan, PackageCommandError> {
        let replaced = Replacement {
            index: self.index,
            version,
            pin,
        };
        self.new_pins(Some(&replaced), frames)
    }
}

impl PackageTree {
    fn load(
        config_result: &ProjectConfigLoadResult,
        frames: u32,
    ) -> Result<Self, PackageCommandError> {
        if !config_result.ok() {
            return Err(PackageCommandError::Loader(config_result.errors.clone()));
        }
        let package_tree = config_result
            .config
            .as_ref()
            .filter(|config| config.compilation_mode == ProjectCompilationMode::PackageRoot);
        if package_tree.is_some_and(|config| config.schema_version != 4) {
            return Err(refused(
                "package_selection",
                format!(
                    "{PROJECT_CONFIG_FILENAME} is of schema_version 3; pietto package reads the \
                     project once it is converted to schema_version 4."
                ),
            ));
        }
        let (Some(activation), Some(pinned_root)) = (
            package_tree.and_then(|config| config.root_package.as_ref()),
            config_result.pinned_root.as_ref(),
        ) else {
            return Err(refused(
                "package_selection",
                "The project names no root package, so it has no pins.".to_owned(),
            ));
        };
        let plan = _load_package_plan(config_result, false, frames)
            .map_err(PackageCommandError::Loader)?;
        Ok(Self {
            pinned_root: Arc::clone(pinned_root),
            root_pin: activation.sha256.clone(),
            plan,
        })
    }

    fn is_root(&self, index: usize) -> bool {
        matches!(
            self.plan.entries[index].package,
            LoadedPackage::LoadedRootPackage(_)
        )
    }

    /// The one package `name` (`NS/NAME`).
    fn find(&self, name: &str) -> Result<usize, PackageCommandError> {
        let entries = self.plan.entries.iter().enumerate();
        let found: Vec<usize> = entries
            .filter(|(_, entry)| {
                let identity = &_package_coordinate(&entry.package).identity;
                format!("{}/{}", identity.namespace, identity.name) == *name
            })
            .map(|(index, _)| index)
            .collect();
        match found[..] {
            [index] => Ok(index),
            [] if !name.contains('/') || name.starts_with('/') || name.ends_with('/') => {
                Err(refused("package_input", format!("{name} is not NS/NAME.")))
            }
            [] => Err(refused(
                "package_selection",
                format!("{name} is no package of this project."),
            )),
            // A namespace and a name can hold a slash.
            _ => Err(refused(
                "package_selection",
                format!(
                    "{name} names {} packages of this project; write their versions and pins by \
                     hand, as pietto package pack prints them.",
                    found.len()
                ),
            )),
        }
    }

    /// The new pins when the packages `selected` have changed and `replaced` takes a place. Any
    /// other package must match every pin it has; `remedy` ends the refusal of one that does not.
    fn new_pins(
        &self,
        selected: &BTreeSet<usize>,
        replaced: Option<&Replacement<'_>>,
        remedy: &str,
        frames: u32,
    ) -> Result<RepinPlan, PackageCommandError> {
        let plan = &self.plan;
        let mut new_pins: Vec<String> = Vec::with_capacity(plan.entries.len());
        let mut packages = Vec::new();
        let mut files = Vec::new();
        for (index, entry) in plan.entries.iter().enumerate() {
            let package = &entry.package;
            let coordinate = _package_coordinate(package);
            let mount = _package_project_path(package);
            // Each declarer's pin of this package; the root's declarer is pietto.toml.
            let declared = if self.is_root(index) {
                self.root_pin.iter().collect::<Vec<_>>()
            } else {
                plan.entries
                    .iter()
                    .flat_map(|declarer| &declarer.dependencies)
                    .filter(|edge| same_package(&edge.package, package))
                    .map(|edge| &edge.occurrence.content_digest_pin)
                    .collect()
            };
            let mut old_pins: Vec<String> = Vec::new();
            for pin in declared {
                if !old_pins.contains(pin) {
                    old_pins.push(pin.clone());
                }
            }
            let named = selected.contains(&index);
            let found = _package_content_digest(package);
            if !named && old_pins.iter().any(|pin| pin != found) {
                let stale = if old_pins.iter().any(|pin| pin == found) {
                    "does not match every pin that the project has for it"
                } else {
                    "has changes that its pin does not cover"
                };
                return Err(refused(
                    "package_manifest",
                    format!("{} {stale}; {remedy}.", _coordinate_text(coordinate)),
                ));
            }

            if let Some(replaced) = replaced.filter(|replaced| replaced.index == index) {
                new_pins.push(replaced.pin.to_owned());
                continue;
            }

            let mut edits = Vec::new();
            // One edge for each `[[dependencies]]` entry, in the manifest's order.
            for (position, edge) in entry.dependencies.iter().enumerate() {
                // The plan lists each package after its dependencies.
                let target = plan.entries[..index]
                    .iter()
                    .position(|target| same_package(&target.package, &edge.package));
                let Some(target) = target else { continue };
                if let Some(replaced) = replaced.filter(|replaced| replaced.index == target)
                    && replaced.version != edge.occurrence.coordinate.exact_version
                {
                    edits.push((position, "version", replaced.version));
                }
                if new_pins[target] != edge.occurrence.content_digest_pin {
                    edits.push((position, "sha256", new_pins[target].as_str()));
                }
            }
            let old = manifest_bytes(package);
            let new_pin = if edits.is_empty() {
                found.to_owned()
            } else {
                let path = rebase(mount, _PACKAGE_MANIFEST_FILENAME);
                let new =
                    _rewrite_entries(old, &_DEPENDENCY_HEADER, &edits, frames).map_err(|entry| {
                        refused(
                            "package_manifest",
                            format!(
                                "dependencies[{entry}] of {path} cannot be rewritten in place; write \
                                 version and sha256 as key = \"value\" lines."
                            ),
                        )
                    })?;
                let (opened, contents) = package_files(package);
                let assets: Vec<(&str, &[u8])> = _package_catalog(package)
                    .assets
                    .iter()
                    .zip(contents)
                    .map(|(asset, (content, _))| (asset.path.as_str(), content))
                    .collect();
                let pin = _compute_package_content_sha256(&new, &assets);
                files.push(RewrittenFile {
                    path,
                    canonical_path: _package_canonical_path(package)
                        .join(_PACKAGE_MANIFEST_FILENAME),
                    directory: _package_directory_state(package),
                    opened,
                    old: old.to_vec(),
                    new,
                });
                pin
            };
            if !old_pins.is_empty() && (named || old_pins.iter().any(|pin| *pin != new_pin)) {
                packages.push(RepinnedPackage {
                    namespace: coordinate.identity.namespace.clone(),
                    name: coordinate.identity.name.clone(),
                    version: coordinate.exact_version.clone(),
                    path: mount.to_owned(),
                    old_pins,
                    new_pin: new_pin.clone(),
                });
            }
            new_pins.push(new_pin);
        }

        // The root is the plan's last entry.
        if let (Some(old_pin), Some(new_pin)) = (&self.root_pin, new_pins.last())
            && old_pin != new_pin
        {
            files.push(config_file(&self.pinned_root, new_pin, frames)?);
        }
        Ok(RepinPlan {
            pinned_root: Arc::clone(&self.pinned_root),
            packages,
            files,
        })
    }
}

fn manifest_bytes(package: &LoadedPackage) -> &[u8] {
    match package {
        LoadedPackage::LoadedRootPackage(p) => &p.manifest_snapshot.content,
        LoadedPackage::LoadedDependencyPackage(p) => &p.content.manifest_snapshot.content,
    }
}

/// `pietto.toml` with the root's `new_pin`.
fn config_file(
    pinned_root: &Arc<ProjectPinnedRoot>,
    new_pin: &str,
    frames: u32,
) -> Result<RewrittenFile, PackageCommandError> {
    let unreadable = |message: String| {
        PackageCommandError::Loader(vec![_error(
            ProjectDiscoveryErrorKind::ConfigRead,
            &message,
            Some(PROJECT_CONFIG_FILENAME),
        )])
    };
    let changed = || unreadable("Project configuration file is not readable.".to_owned());
    let canonical_path = pinned_root.canonical_path.join(PROJECT_CONFIG_FILENAME);
    let old =
        _read_project_config_bytes(pinned_root, &canonical_path).map_err(|error| match error {
            _ReadError::Trust(error) => unreadable(error.message),
            _ReadError::Os(_) => changed(),
        })?;
    // The writer compares the file with these bytes again, so a state read after them is safe.
    let opened = _lstat_state(&canonical_path).map_err(|_| changed())?;
    let directory = _capture_pinned_directory_state(pinned_root, &pinned_root.canonical_path)
        .map_err(|_| changed())?;
    let new = _rewrite_entries(
        &old,
        &_PACKAGE_TABLE_HEADER,
        &[(0, "sha256", new_pin)],
        frames,
    )
    .map_err(|_| {
        refused(
            "package_manifest",
            format!(
                "[package] of {PROJECT_CONFIG_FILENAME} cannot be rewritten in place; write \
                 sha256 as a key = \"value\" line."
            ),
        )
    })?;
    Ok(RewrittenFile {
        path: PROJECT_CONFIG_FILENAME.to_owned(),
        canonical_path,
        directory,
        opened,
        old,
        new,
    })
}

/// `text` with new strings for keys of its `header` tables: each edit is a table's position, the
/// key and its new value, which needs no escape. Only the characters between the quotes change.
/// The result is parsed again and must equal the old document in every other value.
///
/// # Errors
/// The position of an edit whose table or key has no line of its own, or of the first edit when
/// the result does not hold.
pub fn _rewrite_entries(
    text: &[u8],
    header: &HeaderPattern,
    edits: &[(usize, &str, &str)],
    frames: u32,
) -> Result<Vec<u8>, usize> {
    let first = edits.first().map_or(0, |edit| edit.0);
    let text = std::str::from_utf8(text).map_err(|_| first)?;
    let mut expected = load_toml_text(text, frames).map_err(|_| first)?;
    let headers = header.finditer(text);
    let mut spans: Vec<(Range<usize>, &str)> = Vec::with_capacity(edits.len());
    for &(position, key, value) in edits {
        let entry = headers
            .get(position)
            .and_then(|found| value_span(text, found.end, key))
            .zip(entry_table(&mut expected, header, position, headers.len()));
        let Some((span, table)) = entry else {
            return Err(position);
        };
        table.insert(key.to_owned(), Value::Str(value.to_owned()));
        spans.push((span, value));
    }
    spans.sort_by_key(|(span, _)| span.start);
    let mut rewritten = text.to_owned();
    for (span, value) in spans.into_iter().rev() {
        rewritten.replace_range(span, value);
    }
    let holds = load_toml_text(&rewritten, frames)
        .is_ok_and(|parsed| _toml_tables_equivalent(&parsed, &expected, frames) == Ok(true));
    if holds {
        Ok(rewritten.into_bytes())
    } else {
        Err(first)
    }
}

/// The table that the header at `position` opens, when `document` has one for each header.
fn entry_table<'a>(
    document: &'a mut Table,
    header: &HeaderPattern,
    position: usize,
    headers: usize,
) -> Option<&'a mut Table> {
    match document.get_mut(*header.path.first()?)? {
        Value::Table(table) if headers == 1 => Some(table),
        Value::Array(entries) if headers == entries.len() => match entries.get_mut(position)? {
            Value::Table(table) => Some(table),
            _ => None,
        },
        _ => None,
    }
}

/// Where the characters of `key`'s basic string are in the table whose lines start at `start`:
/// `None` unless exactly one line is `key = "value"`, without an escape.
fn value_span(text: &str, start: usize, key: &str) -> Option<Range<usize>> {
    let blank = |c| matches!(c, ' ' | '\t');
    let mut found = None;
    let mut line_start = start;
    for line in text[start..].split_inclusive('\n') {
        let offset = line_start;
        line_start += line.len();
        let line = line.trim_end_matches('\n');
        let line = line.strip_suffix('\r').unwrap_or(line);
        if line.trim_start_matches(blank).starts_with('[') {
            break;
        }
        let value = line
            .trim_start_matches(blank)
            .strip_prefix(key)
            .and_then(|rest| rest.trim_start_matches(blank).strip_prefix('='))
            .and_then(|rest| rest.trim_start_matches(blank).strip_prefix('"'));
        let Some((value, rest)) = value.and_then(|rest| rest.split_once('"')) else {
            continue;
        };
        let rest = rest.trim_start_matches(blank);
        if value.contains('\\') || !(rest.is_empty() || rest.starts_with('#')) {
            continue;
        }
        if found.is_some() {
            return None;
        }
        let begin = offset + (value.as_ptr() as usize - line.as_ptr() as usize);
        found = Some(begin..begin + value.len());
    }
    found
}
