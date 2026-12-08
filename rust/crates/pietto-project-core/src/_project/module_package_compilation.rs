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

/// Native only (package compilation, PC6): the dependency package `module` (a K) belongs to;
/// `None` for a root package module, an unknown path and every project without packages.
pub fn _dependency_package<'a>(
    compilation: Option<&'a ProjectPackageCompilation>,
    module: &pyvalue::PyStr,
) -> Option<&'a ProjectCompiledPackage> {
    let compilation = compilation?;
    let key = ProjectModuleIdentity {
        path: module.clone(),
    };
    Some(&compilation.packages[*compilation.module_package.get(&key)?]).filter(|p| !p.root)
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

/// The scheme of a target that names a module of a direct dependency (PC5); no asset path starts
/// with it (`package_manifest.rs` `_URI_SCHEME`).
const PACKAGE_SCHEME: &str = "package:";

impl ProjectPackageCompilation {
    /// PC3: the resolution of the target T written in the module whose K is `importer`. A
    /// `package:` target names a module of a direct dependency; any other target is an asset path
    /// of the importer's own package, never a project-relative spelling. A module outside the
    /// compilation resolves nothing.
    pub fn resolve(&self, importer: &str, target: &str) -> TargetResolution {
        let Some(package) = self.package_of(importer) else {
            return TargetResolution::Unresolved(UnresolvedTarget::NotOwnModule);
        };
        match target.strip_prefix(PACKAGE_SCHEME) {
            Some(rest) => self.resolve_package(package, rest),
            None => self.resolve_own(package, target),
        }
    }

    /// PC3: how the module whose K is `importer` writes the module whose K is `exporter` as an
    /// import target, or `None` when it cannot import it.
    pub fn spell(&self, importer: &str, exporter: &str) -> Option<String> {
        let (from, to) = (self.package_of(importer)?, self.package_of(exporter)?);
        if from == to {
            self.spell_own(to, exporter)
        } else {
            self.spell_dependency(from, to, exporter)
        }
    }

    fn package_of(&self, module: &str) -> Option<usize> {
        let key = ProjectModuleIdentity {
            path: module.into(),
        };
        self.module_package.get(&key).copied()
    }

    fn resolve_own(&self, package: usize, target: &str) -> TargetResolution {
        match self.packages[package].assets.get(target) {
            Some(module) => TargetResolution::Resolved(Arc::clone(module)),
            None => TargetResolution::Unresolved(UnresolvedTarget::NotOwnModule),
        }
    }

    fn spell_own(&self, package: usize, exporter: &str) -> Option<String> {
        self.packages[package]
            .assets
            .iter()
            .find(|(_, module)| module.path == exporter)
            .map(|(asset, _)| asset.clone())
    }

    /// PC5 (PC.02 (1)): `rest` is `NAMESPACE/NAME/R` for a direct dependency D of the importer's
    /// package and R an asset of D. Each dependency counts once however many edges declare it;
    /// the only candidate resolves, several are ambiguous (a namespace or name with `/`), and
    /// none (a transitive or unknown package, the importer's own, or R no asset) is no direct
    /// dependency.
    fn resolve_package(&self, importer_package: usize, rest: &str) -> TargetResolution {
        let mut found: Vec<(usize, &Arc<ProjectModuleIdentity>)> = Vec::new();
        for &dependency in &self.packages[importer_package].dependencies {
            if found.iter().any(|(seen, _)| *seen == dependency) {
                continue;
            }
            let package = &self.packages[dependency];
            let module = rest
                .strip_prefix(&format!("{}/{}/", package.namespace, package.name))
                .and_then(|asset| package.assets.get(asset));
            if let Some(module) = module {
                found.push((dependency, module));
            }
        }
        match found.as_slice() {
            [] => TargetResolution::Unresolved(UnresolvedTarget::NotADirectDependency),
            [(_, module)] => TargetResolution::Resolved(Arc::clone(module)),
            _ => TargetResolution::Unresolved(UnresolvedTarget::Ambiguous(
                found
                    .iter()
                    .map(|(dependency, _)| self.packages[*dependency].coordinate_text())
                    .collect(),
            )),
        }
    }

    /// PC5: `package:NAMESPACE/NAME/R` for a module of a direct dependency, unless that spelling
    /// is ambiguous; nothing for any other package.
    fn spell_dependency(
        &self,
        importer_package: usize,
        exporter_package: usize,
        exporter: &str,
    ) -> Option<String> {
        if !self.packages[importer_package]
            .dependencies
            .contains(&exporter_package)
        {
            return None;
        }
        let package = &self.packages[exporter_package];
        let asset = self.spell_own(exporter_package, exporter)?;
        let rest = format!("{}/{}/{asset}", package.namespace, package.name);
        matches!(
            self.resolve_package(importer_package, &rest),
            TargetResolution::Resolved(_)
        )
        .then(|| format!("{PACKAGE_SCHEME}{rest}"))
    }
}

impl ProjectCompiledPackage {
    /// The coordinate as an ambiguity names it: each part quoted, since a namespace or name may
    /// hold `/`.
    fn coordinate_text(&self) -> String {
        let repr = |text: &str| pyvalue::repr::repr_str(&pyvalue::PyStr::from(text));
        format!(
            "namespace={}, name={}, version={}",
            repr(&self.namespace),
            repr(&self.name),
            repr(&self.version)
        )
    }
}
