//! Package compilation's front half (PC2): `load_package_compilation` mounts a verified,
//! unparsed package tree in K order, or returns its step's errors with project-relative paths.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use pietto_package::_project::config::load_project_config;
use pietto_package::_project::package_compilation::load_package_compilation;
use pietto_package::_project::package_load_plan::{
    _build_package_load_plan_with, _package_coordinate, LoadedPackage,
};
use pietto_package::_project::package_loader::{
    _compute_package_content_sha256, _load_root_package_with, LoadedRootPackage,
};
use pietto_package::_project::package_locator::_locate_root_package;
use pietto_package::_project::package_rejection::_diagnose_blocker;
use pietto_package::py::StrOrPath;
use pietto_project_core::_project::model::ProjectDiscoveryErrorKind as Kind;
use pietto_project_core::_project::selected_input_index::ProjectSelectedInputIndex;

const FRAMES: u32 = 990;
const ROW: (&str, &[u8]) = ("main.pietto", b"shape Row:\n    id: Int\n");
const PIN: &str = "0000000000000000000000000000000000000000000000000000000000000000";

fn scratch(name: &str) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("pc2-{name}"));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    std::fs::canonicalize(path).unwrap()
}

/// Write one package (each asset after the manifest) and return its content digest.
/// `dependencies` are (name, sha256, authored path) in namespace `example`, version 1.0.0.
fn package(
    project: &Path,
    path: &str,
    name: &str,
    assets: &[(&str, &[u8])],
    dependencies: &[(&str, &str, &str)],
) -> String {
    let entries: Vec<String> = dependencies
        .iter()
        .map(|(dependency, sha256, authored)| entry(dependency, sha256, authored))
        .collect();
    package_with(project, path, name, assets, &entries)
}

/// One `[[dependencies]]` entry of namespace `example`, version 1.0.0.
fn entry(name: &str, sha256: &str, authored: &str) -> String {
    format!(
        "\n[[dependencies]]\nnamespace = \"example\"\nname = \"{name}\"\n\
         version = \"1.0.0\"\nsha256 = \"{sha256}\"\npath = \"{authored}\"\n"
    )
}

/// [`package`] with its `[[dependencies]]` entries written as given.
fn package_with(
    project: &Path,
    path: &str,
    name: &str,
    assets: &[(&str, &[u8])],
    entries: &[String],
) -> String {
    let mut manifest = format!(
        "schema_version = 1\nnamespace = \"example\"\nname = \"{name}\"\nversion = \"1.0.0\"\n"
    );
    for (asset, _) in assets {
        manifest.push_str(&format!(
            "\n[[assets]]\nkind = \"module_source\"\npath = \"{asset}\"\n"
        ));
    }
    for entry in entries {
        manifest.push_str(entry);
    }
    let directory = project.join(path);
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(directory.join("pietto-package.toml"), &manifest).unwrap();
    for (asset, content) in assets {
        let file = directory.join(asset);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, content).unwrap();
    }
    _compute_package_content_sha256(manifest.as_bytes(), assets)
}

/// The schema-4 `pietto.toml` that activates root package `name` at `path`.
fn activate(project: &Path, path: &str, name: &str, sha256: &str) {
    let config = format!(
        "schema_version = 4\n\n[package]\npath = \"{path}\"\nnamespace = \"example\"\n\
         name = \"{name}\"\nversion = \"1.0.0\"\nsha256 = \"{sha256}\"\n\n\
         [capability_environment]\n"
    );
    std::fs::write(project.join("pietto.toml"), config).unwrap();
}

type Compiled = Result<
    (
        Arc<pietto_project_core::_project::module_package_compilation::ProjectPackageCompilation>,
        Vec<Arc<pietto_project_core::_project::trusted_source::ProjectTrustedSourceSnapshot>>,
    ),
    Vec<Arc<pietto_project_core::_project::model::ProjectDiscoveryError>>,
>;

fn compile(project: &Path) -> Compiled {
    let config = load_project_config(&StrOrPath::Path(project.to_path_buf()), FRAMES);
    assert!(config.ok(), "{:?}", config.errors);
    load_package_compilation(&config, FRAMES)
}

fn errors(project: &Path) -> Vec<(Kind, String, Option<String>)> {
    let Err(errors) = compile(project) else {
        panic!("the front half failed to refuse")
    };
    errors
        .iter()
        .map(|e| {
            (
                e.kind,
                e.message.clone(),
                e.path.as_ref().and_then(|p| p.as_str()).map(str::to_owned),
            )
        })
        .collect()
}

fn error(kind: Kind, message: &str, path: Option<&str>) -> (Kind, String, Option<String>) {
    (kind, message.to_owned(), path.map(str::to_owned))
}

/// The root of `project`'s activation, loaded.
fn root(project: &Path) -> Arc<LoadedRootPackage> {
    let config = load_project_config(&StrOrPath::Path(project.to_path_buf()), FRAMES);
    let activation = config
        .config
        .as_ref()
        .unwrap()
        .root_package
        .clone()
        .unwrap();
    let location = _locate_root_package(config.pinned_root.as_ref().unwrap(), &activation);
    let load = _load_root_package_with(location.located_root.as_ref().unwrap(), FRAMES);
    load.loaded_package.unwrap()
}

/// util <- geo <- root (".", geo declared twice); geo and util nested under the root's
/// directory; util's module does not parse, which the front half never notices.
fn nested_tree(project: &Path) {
    let util = package(
        project,
        "deps/util",
        "util",
        &[("u.pietto", b"this is ( not pietto\n")],
        &[],
    );
    let geo = package(
        project,
        "deps/geo",
        "geo",
        &[("model.pietto", b"shape Station:\n    id: Int\n")],
        &[("util", &util, "../util")],
    );
    let root = package(
        project,
        ".",
        "root",
        &[
            ("main.pietto", b"shape Row:\n    id: Int\n"),
            ("a/b.pietto", b"shape Other:\n    id: Int\n"),
        ],
        &[("geo", &geo, "deps/geo"), ("geo", &geo, "deps/geo")],
    );
    activate(project, ".", "root", &root);
}

#[test]
fn a_nested_package_tree_mounts_every_module_once_in_k_order() {
    let project = scratch("nested");
    nested_tree(&project);
    let (compilation, snapshots) = compile(&project).unwrap();

    let packages: Vec<_> = compilation
        .packages
        .iter()
        .map(|p| {
            (
                p.name.as_str(),
                p.mount.as_str(),
                p.manifest_path.as_str(),
                p.root,
                p.dependencies.clone(),
                p.assets
                    .iter()
                    .map(|(asset, key)| (asset.clone(), key.path.as_str().unwrap().to_owned()))
                    .collect::<Vec<_>>(),
            )
        })
        .collect();
    let asset = |asset: &str, key: &str| (asset.to_owned(), key.to_owned());
    assert_eq!(
        packages,
        [
            (
                "util",
                "deps/util",
                "deps/util/pietto-package.toml",
                false,
                vec![],
                vec![asset("u.pietto", "deps/util/u.pietto")]
            ),
            (
                "geo",
                "deps/geo",
                "deps/geo/pietto-package.toml",
                false,
                vec![0],
                vec![asset("model.pietto", "deps/geo/model.pietto")]
            ),
            (
                "root",
                ".",
                "pietto-package.toml",
                true,
                vec![1, 1],
                vec![
                    asset("main.pietto", "main.pietto"),
                    asset("a/b.pietto", "a/b.pietto")
                ]
            ),
        ]
    );
    for package in &compilation.packages {
        assert_eq!(
            package.manifest_canonical_path,
            project.join(&package.manifest_path)
        );
        assert_eq!(
            std::fs::read(&package.manifest_canonical_path)
                .unwrap()
                .len() as i64,
            package.manifest_state.size
        );
    }

    let order = [
        ("a/b.pietto", 2),
        ("deps/geo/model.pietto", 1),
        ("deps/util/u.pietto", 0),
        ("main.pietto", 2),
    ];
    let module_package: Vec<_> = compilation
        .module_package
        .iter()
        .map(|(key, package)| (key.path.as_str().unwrap(), *package))
        .collect();
    assert_eq!(module_package, order);
    for (position, (snapshot, (key, _))) in snapshots.iter().zip(order).enumerate() {
        let entry = &snapshot.selected_input;
        let bytes = std::fs::read(project.join(key)).unwrap();
        assert_eq!(entry.identity.path, key);
        assert_eq!(entry.position, position as i64);
        assert_eq!(entry.project_input.status, "selected");
        assert_eq!(entry.canonical_path, project.join(key));
        assert_eq!(snapshot.source_text.as_bytes(), bytes);
        assert_eq!(snapshot.byte_count, bytes.len() as i64);
        entry.__post_init__().unwrap();
        snapshot.__post_init__().unwrap();
        // The keys the compilation hands out are the ones the snapshots carry.
        assert!(Arc::ptr_eq(
            &entry.identity,
            compilation.module_package.get_index(position).unwrap().0
        ));
    }
    assert_eq!(snapshots.len(), order.len());
    let config = load_project_config(&StrOrPath::Path(project.clone()), FRAMES);
    ProjectSelectedInputIndex::new(
        Arc::clone(config.pinned_root.as_ref().unwrap()),
        snapshots
            .iter()
            .map(|snapshot| Arc::clone(&snapshot.selected_input))
            .collect(),
    )
    .unwrap();
    std::fs::remove_dir_all(&project).unwrap();
}

#[test]
fn root_load_errors_are_rebased_onto_the_root_mount() {
    let project = scratch("root-errors");
    let digest = package(
        &project,
        "pkg",
        "root",
        &[("a.pietto", b"shape A:\n    id: Int\n")],
        &[],
    );
    // A manifest error already names the manifest by its K.
    activate(&project, "pkg", "other", &digest);
    assert_eq!(
        errors(&project),
        [error(
            Kind::ConfigSchema,
            "Project package activation name must exactly match package manifest name.",
            Some("pkg/pietto-package.toml")
        )]
    );
    // A malformed root pin stands in pietto.toml, which lies outside the mount.
    activate(&project, "pkg", "root", "PIN");
    assert_eq!(
        errors(&project),
        [error(
            Kind::ConfigSchema,
            "Project package activation sha256 must be exactly 64 lowercase hexadecimal characters.",
            Some("pietto.toml")
        )]
    );
    // A stale root pin names the digest found (PC2.08).
    activate(&project, "pkg", "root", &digest);
    let found = package(
        &project,
        "pkg",
        "root",
        &[("a.pietto", b"shape A:\n    id: Text\n")],
        &[],
    );
    assert_eq!(
        errors(&project),
        [error(
            Kind::ProjectResource,
            &format!(
                "Package content digest does not match the declared root sha256 (found {found})."
            ),
            Some("pkg/pietto-package.toml")
        )]
    );
    // A missing asset, package-relative in the loader.
    std::fs::remove_file(project.join("pkg/a.pietto")).unwrap();
    assert_eq!(
        errors(&project),
        [error(
            Kind::SourceRead,
            "Package asset file does not exist or is not accessible.",
            Some("pkg/a.pietto")
        )]
    );
    std::fs::remove_dir_all(&project).unwrap();
}

#[test]
fn dependency_errors_keep_their_prefix_at_the_failing_package_mount() {
    let project = scratch("dependency-errors");
    let geo = package(
        &project,
        "deps/geo",
        "geo",
        &[("model.pietto", b"shape Station:\n    id: Int\n")],
        &[],
    );
    let write_root = |geo_digest: &str, geo_name: &str| {
        let digest = package(
            &project,
            "app",
            "root",
            &[("main.pietto", b"shape Row:\n    id: Int\n")],
            &[(geo_name, geo_digest, "../deps/geo")],
        );
        activate(&project, "app", "root", &digest);
    };
    // A stale dependency pin.
    write_root(PIN, "geo");
    assert_eq!(
        errors(&project),
        [error(
            Kind::ProjectResource,
            "In dependency package example/geo@1.0.0: Package content digest does not match the \
             sha256 pinned by [[dependencies]] in example/root@1.0.0.",
            Some("deps/geo/pietto-package.toml")
        )]
    );
    // A dependency manifest error, package-relative in the loader.
    write_root(&geo, "atlas");
    assert_eq!(
        errors(&project),
        [error(
            Kind::ConfigSchema,
            "In dependency package example/atlas@1.0.0: Package dependency name must exactly \
             match the loaded manifest name.",
            Some("deps/geo/pietto-package.toml")
        )]
    );
    // A declaration of the dependency that cannot be located is at the declaring mount.
    let geo = package(
        &project,
        "deps/geo",
        "geo",
        &[("model.pietto", b"shape Station:\n    id: Int\n")],
        &[("util", PIN, "../util")],
    );
    write_root(&geo, "geo");
    assert_eq!(
        errors(&project),
        [error(
            Kind::ProjectResource,
            "Package dependency directory is missing, inaccessible, or changed.",
            Some("deps/geo/../util")
        )]
    );
    // So is one of its declarations that does not validate.
    let geo = package(
        &project,
        "deps/geo",
        "geo",
        &[("model.pietto", b"shape Station:\n    id: Int\n")],
        &[("util", PIN, "../../../outside")],
    );
    write_root(&geo, "geo");
    assert_eq!(
        errors(&project),
        [error(
            Kind::ProjectPath,
            "Package dependency path escapes the pinned project root.",
            Some("deps/geo/../../../outside")
        )]
    );
    // A root declaration that does not locate is at the root's mount.
    let digest = package(
        &project,
        "app",
        "root",
        &[("main.pietto", b"shape Row:\n    id: Int\n")],
        &[("geo", &geo, "../nowhere")],
    );
    activate(&project, "app", "root", &digest);
    assert_eq!(
        errors(&project),
        [error(
            Kind::ProjectResource,
            "Package dependency directory is missing, inaccessible, or changed.",
            Some("app/../nowhere")
        )]
    );
    std::fs::remove_dir_all(&project).unwrap();
}

/// The blocker error of `project`, checked against the planner's rejection text of the same tree.
fn blocker(project: &Path) -> (Kind, String, Option<String>) {
    let planned = _build_package_load_plan_with(&root(project), FRAMES);
    let [blocker] = planned.blockers.as_slice() else {
        panic!("one blocker: {planned:?}")
    };
    let [refused] = errors(project).try_into().unwrap();
    assert_eq!(refused.1, _diagnose_blocker(blocker).message);
    refused
}

#[test]
fn cycle_and_conflict_blockers_name_the_declaring_manifest() {
    let project = scratch("cycle");
    let geo = package(
        &project,
        "deps/geo",
        "geo",
        &[("model.pietto", b"shape Station:\n    id: Int\n")],
        &[("root", PIN, "../..")],
    );
    let root_digest = package(
        &project,
        ".",
        "root",
        &[("main.pietto", b"shape Row:\n    id: Int\n")],
        &[("geo", &geo, "deps/geo")],
    );
    activate(&project, ".", "root", &root_digest);
    assert_eq!(
        blocker(&project),
        error(
            Kind::ProjectPath,
            "Dependency cycle: namespace='example', name='root', version='1.0.0' \
             --dependency[0] path='deps/geo' resolved='deps/geo'--> namespace='example', \
             name='geo', version='1.0.0' | namespace='example', name='geo', version='1.0.0' \
             --dependency[0] path='../..' resolved='.'--> namespace='example', name='root', \
             version='1.0.0'",
            Some("deps/geo/pietto-package.toml")
        )
    );
    std::fs::remove_dir_all(&project).unwrap();

    let project = scratch("conflict");
    let one = package(&project, "one", "geo", &[ROW], &[]);
    let two = package(
        &project,
        "two",
        "geo",
        &[("x.pietto", b"shape X:\n    id: Int\n")],
        &[],
    );
    let root_digest = package(
        &project,
        "app",
        "root",
        &[ROW],
        &[("geo", &one, "../one"), ("geo", &two, "../two")],
    );
    activate(&project, "app", "root", &root_digest);
    let (kind, message, path) = blocker(&project);
    assert_eq!(
        (kind, path.as_deref()),
        (Kind::ProjectPath, Some("app/pietto-package.toml"))
    );
    assert!(message.starts_with("Dependency conflict ("), "{message}");
    std::fs::remove_dir_all(&project).unwrap();
}

// Phase85: packages share a dependency that they declare at one coordinate, pin and resolved path.

/// The layout of the plan vector `diamond` (retired with its generator): c, a -> c and b at their
/// names, and the root at `root` declaring `root_entries` (names among a, b and c) in order; b's
/// entries are `b_entries(project, c's pin)`.
fn diamond(project: &Path, root_entries: &[&str], b_entries: impl Fn(&Path, &str) -> Vec<String>) {
    let c = package(project, "c", "c", &[ROW], &[]);
    let a = package(project, "a", "a", &[ROW], &[("c", &c, "../c")]);
    let b = package_with(project, "b", "b", &[ROW], &b_entries(project, &c));
    let entries: Vec<String> = root_entries
        .iter()
        .map(|name| {
            let pin = match *name {
                "a" => &a,
                "b" => &b,
                _ => &c,
            };
            entry(name, pin, &format!("../{name}"))
        })
        .collect();
    let root = package_with(project, "root", "root", &[ROW], &entries);
    activate(project, "root", "root", &root);
}

/// b's one entry for c, as a's.
fn shares(_: &Path, c: &str) -> Vec<String> {
    vec![entry("c", c, "../c")]
}

/// The plan of `project`: each entry's package name and its edges' target names, in order.
fn planned(project: &Path) -> Vec<(String, Vec<String>)> {
    let result = _build_package_load_plan_with(&root(project), FRAMES);
    let plan = result
        .plan
        .unwrap_or_else(|| panic!("a plan: {:?}", result.blockers));
    let name = |package: &LoadedPackage| _package_coordinate(package).identity.name.clone();
    plan.entries
        .iter()
        .map(|entry| {
            let edges = entry.dependencies.iter().map(|edge| name(&edge.package));
            (name(&entry.package), edges.collect())
        })
        .collect()
}

fn plan(entries: &[(&str, &[&str])]) -> Vec<(String, Vec<String>)> {
    entries
        .iter()
        .map(|(name, edges)| {
            let edges = edges.iter().map(|edge| (*edge).to_owned());
            ((*name).to_owned(), edges.collect())
        })
        .collect()
}

#[test]
fn a_dependency_two_or_three_packages_declare_is_one_package_with_every_edge() {
    // The plan vector `diamond`'s tree: one entry for c, an edge to it from a and from b.
    let project = scratch("shared");
    diamond(&project, &["a", "b"], shares);
    assert_eq!(
        planned(&project),
        plan(&[
            ("c", &[]),
            ("a", &["c"]),
            ("b", &["c"]),
            ("root", &["a", "b"])
        ])
    );
    // Each declarer's `dependencies` holds the compiled package's index.
    let (compilation, _) = compile(&project).unwrap();
    let dependencies: Vec<_> = compilation
        .packages
        .iter()
        .map(|p| (p.name.as_str(), p.mount.as_str(), p.dependencies.clone()))
        .collect();
    assert_eq!(
        dependencies,
        [
            ("c", "c", vec![]),
            ("a", "a", vec![0]),
            ("b", "b", vec![0]),
            ("root", "root", vec![1, 2])
        ]
    );
    // A third declarer, the root itself, under two orders; b's identical repeat under both.
    diamond(&project, &["a", "b", "c"], shares);
    assert_eq!(
        planned(&project),
        plan(&[
            ("c", &[]),
            ("a", &["c"]),
            ("b", &["c"]),
            ("root", &["a", "b", "c"])
        ])
    );
    diamond(&project, &["c", "b", "a"], shares);
    assert_eq!(
        planned(&project),
        plan(&[
            ("c", &[]),
            ("b", &["c"]),
            ("a", &["c"]),
            ("root", &["c", "b", "a"])
        ])
    );
    // b may supply its own source even though a supplies none. Its two entries must agree.
    let repeats = |_: &Path, c: &str| {
        let sourced = entry("c", c, "../c") + "source = \"https://b.example/packages\"\n";
        vec![sourced.clone(), sourced]
    };
    diamond(&project, &["a", "b"], repeats);
    assert_eq!(
        planned(&project),
        plan(&[
            ("c", &[]),
            ("a", &["c"]),
            ("b", &["c", "c"]),
            ("root", &["a", "b"])
        ])
    );
    diamond(&project, &["b", "a"], repeats);
    assert_eq!(
        planned(&project),
        plan(&[
            ("c", &[]),
            ("b", &["c", "c"]),
            ("a", &["c"]),
            ("root", &["b", "a"])
        ])
    );
    std::fs::remove_dir_all(&project).unwrap();
}

/// `declaring`'s entry `position` for `name`, as a refusal names it.
fn edge_text(declaring: &str, position: u32, path: &str, resolved: &str, name: &str) -> String {
    format!(
        "namespace='example', name='{declaring}', version='1.0.0' --dependency[{position}] \
         path='{path}' resolved='{resolved}'--> namespace='example', name='{name}', \
         version='1.0.0'"
    )
}

/// The conflict refusal at `declaring`'s manifest: `reasons`, then each occurrence.
fn conflict(
    reasons: &str,
    occurrences: &[String],
    declaring: &str,
) -> (Kind, String, Option<String>) {
    let message = format!(
        "Dependency conflict ({reasons}): {}. No package winner was selected.",
        occurrences.join(" | ")
    );
    let path = format!("{declaring}/pietto-package.toml");
    error(Kind::ProjectPath, &message, Some(&path))
}

const OCCURRENCES: &str = "non-identical dependency occurrences converge on one authority";

#[test]
fn an_entry_that_cannot_share_is_refused_under_either_root_order() {
    let project = scratch("unshared");
    let a = edge_text("a", 0, "../c", "c", "c");
    let b = |position, path: &str| edge_text("b", position, path, "c", "c");
    // Another version of c's directory, or another pin: a conflict, or that entry's own
    // load failure when it comes first. Each names b.
    let version = |_: &Path, c: &str| vec![entry("c", c, "../c").replace("1.0.0", "1.0.1")];
    diamond(&project, &["a", "b"], version);
    let newer = b(0, "../c").replace("name='c', version='1.0.0'", "name='c', version='1.0.1'");
    assert_eq!(
        blocker(&project),
        conflict(
            "one local package authority has incompatible coordinates",
            &[a.clone(), newer],
            "b"
        )
    );
    diamond(&project, &["b", "a"], version);
    assert_eq!(
        errors(&project),
        [error(
            Kind::ConfigSchema,
            "In dependency package example/c@1.0.1: Package dependency version must exactly \
             match the loaded manifest version.",
            Some("c/pietto-package.toml")
        )]
    );
    let pin = |_: &Path, _: &str| vec![entry("c", PIN, "../c")];
    diamond(&project, &["a", "b"], pin);
    assert_eq!(
        blocker(&project),
        conflict(
            "incompatible content digest pins",
            &[a.clone(), b(0, "../c")],
            "b"
        )
    );
    diamond(&project, &["b", "a"], pin);
    assert_eq!(
        errors(&project),
        [error(
            Kind::ProjectResource,
            "In dependency package example/c@1.0.0: Package content digest does not match the \
             sha256 pinned by [[dependencies]] in example/b@1.0.0.",
            Some("c/pietto-package.toml")
        )]
    );
    // One identity in two directories (c2 holds c's bytes).
    let copy = |project: &Path, c: &str| {
        package(project, "c2", "c", &[ROW], &[]);
        vec![entry("c", c, "../c2")]
    };
    let identity = "one identity resolves to incompatible local package authorities";
    let b_copy = edge_text("b", 0, "../c2", "c2", "c");
    diamond(&project, &["a", "b"], copy);
    assert_eq!(
        blocker(&project),
        conflict(identity, &[a.clone(), b_copy.clone()], "b")
    );
    diamond(&project, &["b", "a"], copy);
    assert_eq!(
        blocker(&project),
        conflict(identity, &[b_copy, a.clone()], "a")
    );
    // A declarer's second entry is judged against its first (plan.vectors' `repeat_spelling`,
    // and Phase84's entries that differ only in `source`); the conflict lists every occurrence
    // the package accepted, then the conflicting one.
    let source = " source='https://pkgs.example/streams'";
    for (second, text) in [
        (entry("c", "{c}", "../x/../c"), b(1, "../x/../c")),
        (
            entry("c", "{c}", "../c") + "source = \"https://pkgs.example/streams\"\n",
            b(1, "../c").replace("resolved='c'", &format!("resolved='c'{source}")),
        ),
        (entry("c", PIN, "../c"), b(1, "../c")),
    ] {
        let reasons = if second.contains(PIN) {
            "incompatible content digest pins"
        } else {
            OCCURRENCES
        };
        let entries = |_: &Path, c: &str| vec![entry("c", c, "../c"), second.replace("{c}", c)];
        diamond(&project, &["a", "b"], entries);
        assert_eq!(
            blocker(&project),
            conflict(reasons, &[a.clone(), b(0, "../c"), text.clone()], "b")
        );
        diamond(&project, &["b", "a"], entries);
        assert_eq!(
            blocker(&project),
            conflict(reasons, &[b(0, "../c"), text], "b")
        );
    }
    std::fs::remove_dir_all(&project).unwrap();
}

#[test]
fn one_directory_at_two_project_paths_is_refused_under_either_root_order() {
    use pietto_project_base::_project::path_trust::{_lstat_state, ProjectFilesystemState, seam};
    // A forged alias, as a bind mount gives: every state of directory c2 (c's bytes) reads as
    // c's, so both paths are one physical package directory.
    let project = scratch("alias");
    let alias = |project: &Path, c: &str| {
        package(project, "c2", "c", &[ROW], &[]);
        vec![entry("c", c, "../c2")]
    };
    let a = edge_text("a", 0, "../c", "c", "c");
    let b = edge_text("b", 0, "../c2", "c2", "c");
    for (order, occurrences, declaring) in [
        (["a", "b"], [a.clone(), b.clone()], "b"),
        (["b", "a"], [b.clone(), a.clone()], "a"),
    ] {
        diamond(&project, &order, alias);
        let c = _lstat_state(&project.join("c")).unwrap();
        let c2 = _lstat_state(&project.join("c2")).unwrap().physical_identity;
        let forge = move |state: ProjectFilesystemState| {
            if state.physical_identity == c2 {
                c
            } else {
                state
            }
        };
        seam::LSTAT.set(Some(Box::new(move |_: &Path, state| Ok(forge(state)))));
        seam::FSTAT.set(Some(Box::new(move |state| Ok(forge(state)))));
        let refused = blocker(&project);
        seam::reset();
        assert_eq!(refused, conflict(OCCURRENCES, &occurrences, declaring));
    }
    std::fs::remove_dir_all(&project).unwrap();
}

/// Every order of `items`.
fn permutations(items: &[usize]) -> Vec<Vec<usize>> {
    if items.is_empty() {
        return vec![Vec::new()];
    }
    let mut orders = Vec::new();
    for (at, &first) in items.iter().enumerate() {
        let mut rest = items.to_vec();
        rest.remove(at);
        for tail in permutations(&rest) {
            orders.push([vec![first], tail].concat());
        }
    }
    orders
}

#[test]
fn every_acyclic_shape_under_every_declaration_order_plans_as_its_model() {
    // J1: each of the 64 sets of edges over root < a < b < c, under every order of each
    // manifest's entries, plans as a declaration-order DFS that loads each package once: one
    // entry per package the root reaches, in postorder, with every edge it declares. Every shape
    // is accepted, so no order changes a verdict.
    const NAMES: [&str; 4] = ["root", "a", "b", "c"];
    fn model(
        declared: &[Vec<usize>],
        package: usize,
        seen: &mut [bool; 4],
    ) -> Vec<(String, Vec<String>)> {
        let mut entries = Vec::new();
        for &next in &declared[package] {
            if !std::mem::replace(&mut seen[next], true) {
                entries.extend(model(declared, next, seen));
            }
        }
        let edges = declared[package].iter().map(|&next| NAMES[next].to_owned());
        entries.push((NAMES[package].to_owned(), edges.collect()));
        entries
    }
    let mut trees = 0;
    for shape in 0..64_u32 {
        let mut declared: Vec<Vec<usize>> = vec![Vec::new(); 4];
        let pairs = (0..4).flat_map(|from| (from + 1..4).map(move |to| (from, to)));
        for (bit, (from, to)) in pairs.enumerate() {
            if shape >> bit & 1 == 1 {
                declared[from].push(to);
            }
        }
        let orders = declared.iter().fold(vec![Vec::new()], |orders, entries| {
            let mut longer = Vec::new();
            for prefix in &orders {
                for order in permutations(entries) {
                    longer.push([prefix.clone(), vec![order]].concat());
                }
            }
            longer
        });
        for order in orders {
            trees += 1;
            let project = scratch(&format!("shape-{shape}-{trees}"));
            let mut pins: Vec<String> = vec![String::new(); 4];
            for package in (0..4).rev() {
                let (path, up) = match package {
                    0 => (".".to_owned(), "deps"),
                    _ => (format!("deps/{}", NAMES[package]), ".."),
                };
                let entries: Vec<String> = order[package]
                    .iter()
                    .map(|&next| entry(NAMES[next], &pins[next], &format!("{up}/{}", NAMES[next])))
                    .collect();
                pins[package] = package_with(&project, &path, NAMES[package], &[ROW], &entries);
            }
            activate(&project, ".", "root", &pins[0]);
            let mut seen = [true, false, false, false];
            assert_eq!(
                planned(&project),
                model(&order, 0, &mut seen),
                "shape {shape:06b}, order {order:?}"
            );
            std::fs::remove_dir_all(&project).unwrap();
        }
    }
    assert_eq!(trees, 160);
}

#[test]
fn one_project_path_in_two_packages_is_refused_naming_both() {
    let project = scratch("lexical");
    let model: &[u8] = b"shape Station:\n    id: Int\n";
    let geo = package(&project, "deps/geo", "geo", &[("model.pietto", model)], &[]);
    let root_digest = package(
        &project,
        ".",
        "root",
        &[("deps/geo/model.pietto", model)],
        &[("geo", &geo, "deps/geo")],
    );
    activate(&project, ".", "root", &root_digest);
    // The nested file is one physical file too; the path collision alone is reported.
    assert_eq!(
        errors(&project),
        [error(
            Kind::ProjectPath,
            "Package modules of two packages share one project path: namespace='example', \
             name='geo', version='1.0.0' asset='model.pietto' | namespace='example', \
             name='root', version='1.0.0' asset='deps/geo/model.pietto'. No package winner was \
             selected.",
            Some("deps/geo/model.pietto")
        )]
    );
    std::fs::remove_dir_all(&project).unwrap();
}

#[test]
fn a_hard_link_across_packages_is_refused_naming_both() {
    let project = scratch("hard-link");
    let model: &[u8] = b"shape Station:\n    id: Int\n";
    let geo = package(&project, "deps/geo", "geo", &[("model.pietto", model)], &[]);
    std::fs::hard_link(
        project.join("deps/geo/model.pietto"),
        project.join("main.pietto"),
    )
    .unwrap();
    let root_digest = package(
        &project,
        ".",
        "root",
        &[("main.pietto", model)],
        &[("geo", &geo, "deps/geo")],
    );
    activate(&project, ".", "root", &root_digest);
    assert_eq!(
        errors(&project),
        [error(
            Kind::ProjectPath,
            "Package assets of two packages are one physical file: namespace='example', \
             name='geo', version='1.0.0' asset='model.pietto' | namespace='example', \
             name='root', version='1.0.0' asset='main.pietto'. No package winner was selected.",
            Some("main.pietto")
        )]
    );
    std::fs::remove_dir_all(&project).unwrap();
}

/// The `project_path` refusal of `later`'s module at `path`, naming `first`'s; each is
/// (package name, asset).
fn collision(
    what: &str,
    first: (&str, &str),
    later: (&str, &str),
    path: &str,
) -> (Kind, String, Option<String>) {
    let occurrence = |(name, asset): (&str, &str)| {
        format!("namespace='example', name='{name}', version='1.0.0' asset='{asset}'")
    };
    let message = format!(
        "{what}: {} | {}. No package winner was selected.",
        occurrence(first),
        occurrence(later)
    );
    error(Kind::ProjectPath, &message, Some(path))
}

const SHARED_PATH: &str = "Package modules of two packages share one project path";
const SHARED_FILE: &str = "Package assets of two packages are one physical file";

#[test]
fn every_project_path_two_packages_share_is_refused_in_plan_order() {
    let project = scratch("lexical-two");
    let (a, b): (&[u8], &[u8]) = (b"shape A:\n    id: Int\n", b"shape B:\n    id: Int\n");
    let geo = package(
        &project,
        "deps/geo",
        "geo",
        &[("a.pietto", a), ("b.pietto", b)],
        &[],
    );
    let root_digest = package(
        &project,
        ".",
        "root",
        &[("deps/geo/a.pietto", a), ("deps/geo/b.pietto", b)],
        &[("geo", &geo, "deps/geo")],
    );
    activate(&project, ".", "root", &root_digest);
    assert_eq!(
        errors(&project),
        [
            collision(
                SHARED_PATH,
                ("geo", "a.pietto"),
                ("root", "deps/geo/a.pietto"),
                "deps/geo/a.pietto"
            ),
            collision(
                SHARED_PATH,
                ("geo", "b.pietto"),
                ("root", "deps/geo/b.pietto"),
                "deps/geo/b.pietto"
            ),
        ]
    );
    std::fs::remove_dir_all(&project).unwrap();
}

/// root (".") -> outer ("deps") -> geo ("deps/geo"), each listing one asset.
fn chain(project: &Path, [geo, outer, root]: [(&str, &[u8]); 3]) {
    let geo = package(project, "deps/geo", "geo", &[geo], &[]);
    let outer = package(project, "deps", "outer", &[outer], &[("geo", &geo, "geo")]);
    let root = package(project, ".", "root", &[root], &[("outer", &outer, "deps")]);
    activate(project, ".", "root", &root);
}

#[test]
fn every_later_module_at_a_project_path_names_its_first_occurrence() {
    let project = scratch("lexical-three");
    let model: &[u8] = b"shape Station:\n    id: Int\n";
    chain(
        &project,
        [
            ("a.pietto", model),
            ("geo/a.pietto", model),
            ("deps/geo/a.pietto", model),
        ],
    );
    let geo = ("geo", "a.pietto");
    assert_eq!(
        errors(&project),
        [
            collision(
                SHARED_PATH,
                geo,
                ("outer", "geo/a.pietto"),
                "deps/geo/a.pietto"
            ),
            collision(
                SHARED_PATH,
                geo,
                ("root", "deps/geo/a.pietto"),
                "deps/geo/a.pietto"
            ),
        ]
    );
    std::fs::remove_dir_all(&project).unwrap();
}

#[test]
fn every_later_asset_of_a_physical_file_names_its_first_occurrence() {
    let project = scratch("hard-link-three");
    let model: &[u8] = b"shape Station:\n    id: Int\n";
    std::fs::create_dir_all(project.join("deps/geo")).unwrap();
    std::fs::write(project.join("deps/geo/model.pietto"), model).unwrap();
    for link in ["deps/o.pietto", "main.pietto"] {
        std::fs::hard_link(project.join("deps/geo/model.pietto"), project.join(link)).unwrap();
    }
    chain(
        &project,
        [
            ("model.pietto", model),
            ("o.pietto", model),
            ("main.pietto", model),
        ],
    );
    let geo = ("geo", "model.pietto");
    assert_eq!(
        errors(&project),
        [
            collision(SHARED_FILE, geo, ("outer", "o.pietto"), "deps/o.pietto"),
            collision(SHARED_FILE, geo, ("root", "main.pietto"), "main.pietto"),
        ]
    );
    std::fs::remove_dir_all(&project).unwrap();
}

#[test]
fn case_folded_names_across_packages_are_one_physical_file() {
    let project = scratch("case-fold");
    std::fs::write(project.join("probe"), b"").unwrap();
    // Default APFS and NTFS fold case; a passing test's stderr is captured, so assert it there.
    #[cfg(any(windows, target_os = "macos"))]
    assert!(project.join("PROBE").exists(), "the probe did not fold");
    if !project.join("PROBE").exists() {
        eprintln!("case-sensitive filesystem: nothing to fold");
        std::fs::remove_dir_all(&project).unwrap();
        return;
    }
    std::fs::remove_file(project.join("probe")).unwrap();
    let model: &[u8] = b"shape Station:\n    id: Int\n";
    let geo = package(&project, "deps/geo", "geo", &[("model.pietto", model)], &[]);
    let root_digest = package(
        &project,
        ".",
        "root",
        &[("deps/geo/MODEL.pietto", model)],
        &[("geo", &geo, "deps/geo")],
    );
    activate(&project, ".", "root", &root_digest);
    let refused = errors(&project);
    assert_eq!(refused.len(), 1, "{refused:?}");
    assert_eq!(refused[0].0, Kind::ProjectPath);
    assert!(
        refused[0]
            .1
            .starts_with("Package assets of two packages are one physical file: ")
    );
    std::fs::remove_dir_all(&project).unwrap();
}

#[test]
fn a_module_that_is_not_utf8_is_the_loaders_source_read_at_its_k() {
    let project = scratch("utf8");
    let geo = package(
        &project,
        "deps/geo",
        "geo",
        &[("model.pietto", b"\xff\xfe")],
        &[],
    );
    let root_digest = package(
        &project,
        ".",
        "root",
        &[("main.pietto", b"\xc3")],
        &[("geo", &geo, "deps/geo")],
    );
    activate(&project, ".", "root", &root_digest);
    assert_eq!(
        errors(&project),
        [
            error(
                Kind::SourceRead,
                "In dependency package example/geo@1.0.0: Package module source must be valid \
                 UTF-8.",
                Some("deps/geo/model.pietto")
            ),
            error(
                Kind::SourceRead,
                "Package module source must be valid UTF-8.",
                Some("main.pietto")
            ),
        ]
    );
    std::fs::remove_dir_all(&project).unwrap();
}

#[test]
fn modules_that_are_not_utf8_are_listed_in_k_order_across_packages() {
    let project = scratch("utf8-order");
    let z = package(&project, "deps/z", "z", &[("z.pietto", b"\xff")], &[]);
    let root_digest = package(
        &project,
        ".",
        "root",
        &[("a.pietto", b"\xfe")],
        &[("z", &z, "deps/z")],
    );
    activate(&project, ".", "root", &root_digest);
    // The plan visits the dependency first; K order puts the root's module first.
    assert_eq!(
        errors(&project),
        [
            error(
                Kind::SourceRead,
                "Package module source must be valid UTF-8.",
                Some("a.pietto")
            ),
            error(
                Kind::SourceRead,
                "In dependency package example/z@1.0.0: Package module source must be valid \
                 UTF-8.",
                Some("deps/z/z.pietto")
            ),
        ]
    );
    std::fs::remove_dir_all(&project).unwrap();
}

#[test]
fn a_dependency_module_over_the_size_limit_is_the_loaders_source_read_at_its_k() {
    let project = scratch("oversize");
    let model = vec![b' '; 1_048_577];
    let geo = package(
        &project,
        "deps/geo",
        "geo",
        &[("model.pietto", &model)],
        &[],
    );
    let root_digest = package(&project, ".", "root", &[ROW], &[("geo", &geo, "deps/geo")]);
    activate(&project, ".", "root", &root_digest);
    assert_eq!(
        errors(&project),
        [error(
            Kind::SourceRead,
            "In dependency package example/geo@1.0.0: Package asset exceeds the maximum \
             supported size of 1048576 bytes.",
            Some("deps/geo/model.pietto")
        )]
    );
    std::fs::remove_dir_all(&project).unwrap();
}

/// The occurrence text of `declaring`'s dependency `name` at `position`, authored as `path`.
fn occurrence(declaring: &str, position: u32, path: &str, resolved: &str, name: &str) -> String {
    format!(
        "Package dependency path does not resolve to a valid project path: {}.",
        edge_text(declaring, position, path, resolved, name)
    )
}

#[cfg(not(windows))] // NTFS forbids ':' in names
#[test]
fn a_dependency_path_that_resolves_to_no_valid_project_path_is_refused_at_its_declaration() {
    let project = scratch("drive-dep");
    let dep = package(&project, "c:dep", "dep", &[ROW], &[]);
    let root_digest = package(
        &project,
        "app",
        "root",
        &[ROW],
        &[("dep", &dep, "../c:dep")],
    );
    activate(&project, "app", "root", &root_digest);
    assert_eq!(
        errors(&project),
        [error(
            Kind::ProjectPath,
            &occurrence("root", 0, "../c:dep", "c:dep", "dep"),
            Some("app/../c:dep")
        )]
    );
    std::fs::remove_dir_all(&project).unwrap();
}

#[cfg(not(windows))] // NTFS forbids ':' in names
#[test]
fn every_dependency_without_a_valid_project_path_is_refused_in_plan_order() {
    let project = scratch("drive-deps");
    let x = package(&project, "c:dep/x", "x", &[ROW], &[]);
    let a = package(&project, "c:dep", "a", &[ROW], &[("x", &x, "x")]);
    let root_digest = package(&project, ".", "root", &[ROW], &[("a", &a, "./c:dep")]);
    activate(&project, ".", "root", &root_digest);
    assert_eq!(
        errors(&project),
        [
            error(
                Kind::ProjectPath,
                &occurrence("a", 0, "x", "c:dep/x", "x"),
                Some("c:dep/x")
            ),
            error(
                Kind::ProjectPath,
                &occurrence("root", 0, "./c:dep", "c:dep", "a"),
                Some("./c:dep")
            ),
        ]
    );
    std::fs::remove_dir_all(&project).unwrap();
}

#[cfg(not(windows))] // NTFS forbids ':' in names
#[test]
fn a_dependency_without_a_valid_project_path_is_refused_once_before_the_collision_step() {
    let project = scratch("drive-collision");
    let model: &[u8] = b"shape Station:\n    id: Int\n";
    let geo = package(&project, "deps/geo", "geo", &[("model.pietto", model)], &[]);
    let dep = package(
        &project,
        "c:dep",
        "dep",
        &[ROW, ("other.pietto", b"shape Other:\n    id: Int\n")],
        &[],
    );
    let declared = [
        ("geo", geo.as_str(), "deps/geo"),
        ("dep", dep.as_str(), "./c:dep"),
    ];
    for (position, declared) in [(1, declared), (0, [declared[1], declared[0]])] {
        // The root's own `deps/geo/model.pietto` shares a K with geo's module; the refusal, once
        // for the whole package, ends the front half before that collision is looked for.
        let root_digest = package(
            &project,
            ".",
            "root",
            &[("deps/geo/model.pietto", model)],
            &declared,
        );
        activate(&project, ".", "root", &root_digest);
        assert_eq!(
            errors(&project),
            [error(
                Kind::ProjectPath,
                &occurrence("root", position, "./c:dep", "c:dep", "dep"),
                Some("./c:dep")
            )]
        );
    }
    std::fs::remove_dir_all(&project).unwrap();
}

// PC2.08: the root's own `[package] sha256` is optional. Without it the root is read under every
// trusted-read rule but not compared; a present root pin is checked as before; every dependency
// pin stays mandatory and checked, and its mismatch names no digest.

/// The schema-4 `pietto.toml` that activates root package `root` at `app` with `package` lines.
fn activate_with(project: &Path, package: &str) {
    let config = format!(
        "schema_version = 4\n\n[package]\npath = \"app\"\nnamespace = \"example\"\n\
         name = \"root\"\nversion = \"1.0.0\"\n{package}\n[capability_environment]\n"
    );
    std::fs::write(project.join("pietto.toml"), config).unwrap();
}

#[test]
fn an_unpinned_root_loads_and_its_dependency_pins_stay_mandatory() {
    let project = scratch("unpinned-root");
    let geo = package(
        &project,
        "deps/geo",
        "geo",
        &[("model.pietto", b"shape Station:\n    id: Int\n")],
        &[],
    );
    let root = |geo_pin: &str| {
        package(
            &project,
            "app",
            "root",
            &[ROW],
            &[("geo", geo_pin, "../deps/geo")],
        )
    };
    root(&geo);
    activate_with(&project, "");
    let (compilation, _) = compile(&project).expect("an unpinned root loads");
    assert_eq!(compilation.packages.len(), 2);
    // Its modules may change: no pin compares them.
    std::fs::write(
        project.join("app/main.pietto"),
        b"shape Row:\n    id: Text\n",
    )
    .unwrap();
    assert!(compile(&project).is_ok());

    // A stale dependency pin still refuses the tree and names no digest.
    root(PIN);
    assert_eq!(
        errors(&project),
        [error(
            Kind::ProjectResource,
            "In dependency package example/geo@1.0.0: Package content digest does not match the \
             sha256 pinned by [[dependencies]] in example/root@1.0.0.",
            Some("deps/geo/pietto-package.toml")
        )]
    );
    // So does a dependency declared without its pin.
    let manifest = project.join("app/pietto-package.toml");
    let unpinned = std::fs::read_to_string(&manifest)
        .unwrap()
        .replace(&format!("sha256 = \"{PIN}\"\n"), "");
    std::fs::write(&manifest, unpinned).unwrap();
    assert_eq!(
        errors(&project),
        [error(
            Kind::ConfigSchema,
            "Package manifest dependencies[0].sha256 must be a non-empty string.",
            Some("app/pietto-package.toml")
        )]
    );

    // A root pin that is present is as strict as before: an empty one is a schema error.
    activate_with(&project, "sha256 = \"\"\n");
    let config = load_project_config(&StrOrPath::Path(project.clone()), FRAMES);
    let refused: Vec<_> = config
        .errors
        .iter()
        .map(|e| (e.kind, e.message.as_str()))
        .collect();
    assert_eq!(
        refused,
        [(
            Kind::ConfigSchema,
            "Project [package].sha256 must be a non-empty string."
        )]
    );
    std::fs::remove_dir_all(&project).unwrap();
}
