//! Native only, no Python twin: the package compilation of a schema-4 root (PC.02 in
//! docs/decisions.md).
//!
//! A package tree compiles as one EXPLICIT_MODULES project keyed by K, the project-relative path
//! `normalize(mount + "/" + asset)` (`asset` when the mount is `.`), which is the
//! [`ProjectModuleIdentity`] path every module fact keys by. A package is recovered from K only
//! through [`ProjectPackageCompilation::module_package`], never from a path prefix.

use std::path::PathBuf;
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_project_base::_project::path_trust::ProjectFilesystemState;

use crate::_project::module_carrier::ProjectModuleIdentity;

/// One package of the compiled tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectCompiledPackage {
    pub namespace: String,
    pub name: String,
    pub version: String,
    /// The package directory, project-relative; `.` allowed.
    pub mount: String,
    /// K of the package's `pietto-package.toml`.
    pub manifest_path: String,
    pub manifest_canonical_path: PathBuf,
    pub manifest_state: Arc<ProjectFilesystemState>,
    pub root: bool,
    /// Each `module_source` asset (package-relative) to its K, in manifest order.
    pub assets: IndexMap<String, Arc<ProjectModuleIdentity>>,
    /// Direct dependency edges as indexes into [`ProjectPackageCompilation::packages`], in
    /// declaration order, duplicates kept.
    pub dependencies: Vec<usize>,
}

/// The package tree of a schema-4 root, compiled as one project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectPackageCompilation {
    /// The load plan's postorder, root last.
    pub packages: Vec<ProjectCompiledPackage>,
    /// Each module's K to the index of its package, in K order.
    pub module_package: IndexMap<Arc<ProjectModuleIdentity>, usize>,
}

/// The resolution of an import statement's authored target T in a module of the compilation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TargetResolution {
    Resolved(Arc<ProjectModuleIdentity>),
    Unresolved(UnresolvedTarget),
}

/// Why a target did not resolve; each becomes PIE-S2701 at the target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnresolvedTarget {
    /// A package-relative target that is not an asset of the importing package.
    NotOwnModule,
    /// A `package:` target that names no module of a direct dependency.
    NotADirectDependency,
    /// A `package:` target that more than one direct dependency spells: every candidate
    /// coordinate, none chosen.
    Ambiguous(Vec<String>),
}
