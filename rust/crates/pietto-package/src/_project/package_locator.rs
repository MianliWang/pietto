//! Mirror of `pietto._project.package_locator` (`src/pietto/_project/package_locator.py`, 192 lines; Pietto 191f0eed).
//!
//! Private trusted local root-package location and containment. Python's exact-type guards and
//! `__new__` refusals are the Rust types themselves: only [`_locate_root_package`] builds a result.

use std::path::PathBuf;
use std::sync::Arc;

use pietto_project_base::_project::path_trust::_capture_pinned_directory_state;
use pietto_project_base::_project::path_trust::{
    PathTrustError, ProjectFilesystemState, ProjectPinnedRoot,
};
use pietto_project_core::_project::model::{
    ProjectDiscoveryError, ProjectDiscoveryErrorKind, ProjectRootPackageActivation,
};

/// py: `_project/package_locator.py:24`
pub type _ErrorSpec = (ProjectDiscoveryErrorKind, &'static str, Option<String>);

/// py: `_project/package_locator.py:28`: one exact activation bound to one trusted local
/// directory identity.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct LocatedRootPackage {
    pub pinned_root: Arc<ProjectPinnedRoot>,
    pub activation: Arc<ProjectRootPackageActivation>,
    pub canonical_path: PathBuf,
    pub directory_state: ProjectFilesystemState,
}

/// py: `_project/package_locator.py:41`: one complete trusted root location or deterministic
/// error tuple.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PackageRootLocationResult {
    pub located_root: Option<Arc<LocatedRootPackage>>,
    pub errors: Vec<Arc<ProjectDiscoveryError>>,
}

impl PackageRootLocationResult {
    /// py: line 51: whether one trusted located root was produced.
    #[must_use]
    pub fn ok(&self) -> bool {
        self.located_root.is_some()
    }
}

fn failed(spec: _ErrorSpec) -> PackageRootLocationResult {
    let (kind, message, path) = spec;
    PackageRootLocationResult {
        located_root: None,
        errors: vec![Arc::new(ProjectDiscoveryError {
            kind,
            message: message.to_owned(),
            path: path.map(pyvalue::PyStr::from),
        })],
    }
}

/// py: `_project/package_locator.py:57`: locate one explicit package directory beneath an exact
/// pinned root.
#[must_use]
pub fn _locate_root_package(
    pinned_root: &Arc<ProjectPinnedRoot>,
    activation: &Arc<ProjectRootPackageActivation>,
) -> PackageRootLocationResult {
    let mut canonical_path = pinned_root.canonical_path.clone();
    if activation.path != "." {
        canonical_path = activation
            .path
            .split('/')
            .fold(canonical_path, |path, part| {
                pyvalue::path::joinpath(&path, &pyvalue::PyStr::from(part))
                    .expect("manifest text encodes")
            });
    }
    let path = || Some(activation.path.clone());
    let escapes = canonical_path
        .strip_prefix(&pinned_root.canonical_path)
        .map_or(true, |relative| {
            relative
                .components()
                .any(|c| c == std::path::Component::ParentDir)
        });
    if escapes {
        return failed((
            ProjectDiscoveryErrorKind::ProjectPath,
            "Project package root path escapes the pinned project root.",
            path(),
        ));
    }
    match _capture_pinned_directory_state(pinned_root, &canonical_path) {
        Ok(directory_state) => PackageRootLocationResult {
            located_root: Some(Arc::new(LocatedRootPackage {
                pinned_root: Arc::clone(pinned_root),
                activation: Arc::clone(activation),
                canonical_path,
                directory_state,
            })),
            errors: Vec::new(),
        },
        Err(PathTrustError::RootChanged) => failed((
            ProjectDiscoveryErrorKind::ProjectRoot,
            "Project root identity changed during project loading.",
            None,
        )),
        Err(PathTrustError::IdentityUnavailable) => failed((
            ProjectDiscoveryErrorKind::ProjectResource,
            "Project filesystem identity is unavailable.",
            None,
        )),
        Err(PathTrustError::SymbolicLinkTraversal) => failed((
            ProjectDiscoveryErrorKind::ProjectPath,
            "Project package root path must not traverse symbolic links.",
            path(),
        )),
        // `except (OSError, RuntimeError)`; the capture turns its own `ValueError` into an OSError.
        Err(_) => failed((
            ProjectDiscoveryErrorKind::ProjectResource,
            "Project package root must be an accessible existing directory and remain unchanged during location.",
            path(),
        )),
    }
}
