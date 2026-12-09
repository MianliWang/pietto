//! Native only (package compilation, PC6): which modules of a package tree own emitted tables
//! and queries. Only the root package's do; a dependency module is named for its refusal.

use std::path::PathBuf;
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_emit::_project::project_sql_emission_cli::_dependency_package;
use pietto_project_base::_project::path_trust::{ProjectFilesystemState, ProjectPhysicalIdentity};
use pietto_project_core::_project::module_carrier::ProjectModuleIdentity;
use pietto_project_core::_project::module_package_compilation::{
    ProjectCompiledPackage, ProjectPackageCompilation,
};

fn package(name: &str, mount: &str, root: bool, assets: &[&str]) -> ProjectCompiledPackage {
    let key = |asset: &str| match mount {
        "." => asset.to_owned(),
        _ => format!("{mount}/{asset}"),
    };
    ProjectCompiledPackage {
        namespace: "example".to_owned(),
        name: name.to_owned(),
        version: "1.0.0".to_owned(),
        mount: mount.to_owned(),
        manifest_path: key("pietto-package.toml"),
        manifest_canonical_path: PathBuf::from("/project").join(key("pietto-package.toml")),
        manifest_state: Arc::new(ProjectFilesystemState {
            physical_identity: ProjectPhysicalIdentity::new(1, 2).expect("an identity"),
            file_type: 0o100_000,
            size: 1,
            mtime_ns: 0,
            ctime_ns: 0,
        }),
        root,
        assets: assets
            .iter()
            .map(|asset| {
                let k = ProjectModuleIdentity::new(&key(asset).into()).expect("a module path");
                ((*asset).to_owned(), Arc::new(k))
            })
            .collect(),
        dependencies: Vec::new(),
    }
}

#[test]
fn only_root_package_modules_own_emissions() {
    let model = package("model", "deps/model", false, &["shop.pietto"]);
    let root = package("shop", ".", true, &["shop.pietto", "queries.pietto"]);
    let mut module_package = IndexMap::new();
    for (index, current) in [&model, &root].into_iter().enumerate() {
        for k in current.assets.values() {
            module_package.insert(Arc::clone(k), index);
        }
    }
    module_package.sort_keys();
    let compilation = ProjectPackageCompilation {
        packages: vec![model, root],
        module_package,
    };
    let found = |module: &str| {
        _dependency_package(Some(&compilation), &module.into()).map(|current| current.name.as_str())
    };
    assert_eq!(found("deps/model/shop.pietto"), Some("model"));
    // Two packages' shop.pietto never share a key: the root's is its own.
    assert_eq!(found("shop.pietto"), None);
    assert_eq!(found("queries.pietto"), None);
    // A path that is no module, and the package-relative spelling of a dependency module.
    assert_eq!(found("model/shop.pietto"), None);
    assert_eq!(found("deps/model/pietto-package.toml"), None);
    // Without a package tree every module is the project's own.
    assert!(_dependency_package(None, &"deps/model/shop.pietto".into()).is_none());
}
