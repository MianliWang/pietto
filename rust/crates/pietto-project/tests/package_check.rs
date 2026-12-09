//! `check --project` on a schema-4 root (PC4): under `PackageRoot` admission the parse-only check
//! compiles the package tree as explicit modules at their project-relative paths, reading the
//! bytes the front half verified; every other caller still refuses the root.
#![cfg(unix)]

use pyvalue::PyStr;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use pietto_ast::ast_nodes::Ast;
use pietto_package::_project::config::load_project_config;
use pietto_package::_project::package_compilation::load_package_compilation;
use pietto_package::_project::package_loader::_compute_package_content_sha256;
use pietto_project::_project::check::{
    _InputSource, _Read, _read_selected_input, ProjectAdmission, check_project_parse_only,
    check_project_parse_only_admitted, check_project_semantics,
};
use pietto_project::py::StrOrPath;
use pietto_project_core::_project::model::{ProjectDiscoveryErrorKind, ProjectParseCheckResult};
use pietto_project_core::_project::module_carrier::ProjectCompilationMode;
use pietto_project_core::_project::trusted_source::ProjectSource;

fn scratch(name: &str) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("pc4-{name}"));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    std::fs::canonicalize(path).unwrap()
}

/// Write one package of namespace `example`, version 1.0.0, and return its content digest;
/// `dependencies` are (name, sha256, authored path).
fn package(
    project: &Path,
    path: &str,
    name: &str,
    assets: &[(&str, &[u8])],
    dependencies: &[(&str, &str, &str)],
) -> String {
    let mut manifest = format!(
        "schema_version = 1\nnamespace = \"example\"\nname = \"{name}\"\nversion = \"1.0.0\"\n"
    );
    for (asset, _) in assets {
        manifest.push_str(&format!(
            "\n[[assets]]\nkind = \"module_source\"\npath = \"{asset}\"\n"
        ));
    }
    for (dependency, sha256, authored) in dependencies {
        manifest.push_str(&format!(
            "\n[[dependencies]]\nnamespace = \"example\"\nname = \"{dependency}\"\n\
             version = \"1.0.0\"\nsha256 = \"{sha256}\"\npath = \"{authored}\"\n"
        ));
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

/// Root package `root` at "." with `main.pietto`, depending on each of `dependencies`, each
/// (name, assets) at `deps/<name>`.
/// A package's (asset path, bytes) pairs.
type Assets<'a> = &'a [(&'a str, &'a [u8])];

fn tree(project: &Path, main: &[u8], dependencies: &[(&str, Assets)]) {
    let pins: Vec<(String, String, String)> = dependencies
        .iter()
        .map(|(name, assets)| {
            let path = format!("deps/{name}");
            let pin = package(project, &path, name, assets, &[]);
            ((*name).to_owned(), pin, path)
        })
        .collect();
    let declared: Vec<(&str, &str, &str)> = pins
        .iter()
        .map(|(name, pin, path)| (name.as_str(), pin.as_str(), path.as_str()))
        .collect();
    let pin = package(project, ".", "root", &[("main.pietto", main)], &declared);
    activate(project, ".", &pin);
}

/// The schema-4 `pietto.toml` that activates root package `root` at `path`.
fn activate(project: &Path, path: &str, pin: &str) {
    std::fs::write(
        project.join("pietto.toml"),
        format!(
            "schema_version = 4\n\n[package]\npath = \"{path}\"\nnamespace = \"example\"\n\
             name = \"root\"\nversion = \"1.0.0\"\nsha256 = \"{pin}\"\n\n\
             [capability_environment]\n"
        ),
    )
    .unwrap();
}

fn check(
    ast: &mut Ast,
    project: &Path,
    admission: ProjectAdmission,
) -> std::sync::Arc<ProjectParseCheckResult> {
    let root = StrOrPath::Path(project.to_path_buf());
    check_project_parse_only_admitted(ast, &root, None, &BTreeSet::new(), admission)
}

fn located(result: &ProjectParseCheckResult) -> Vec<(String, String, i64, i64)> {
    result
        .diagnostics
        .iter()
        .map(|d| {
            (
                d.code.clone(),
                d.location
                    .path
                    .as_ref()
                    .and_then(PyStr::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                d.location.line,
                d.location.column,
            )
        })
        .collect()
}

const MODEL: &[u8] = b"shape Row:\n    id: Int\n\nsource rows: Row = postgres.table(\"rows\")\n\n\
export (\n    shape Row,\n    source rows,\n)\n";
const MAIN: &[u8] =
    b"from \"package:example/model/model.pietto\" import (\n    source rows,\n)\n\n\
query ids:\n    from rows\n    select:\n        id\n";

#[test]
fn a_package_root_checks_as_its_package_tree_only_when_admitted() {
    let project = scratch("tree");
    tree(&project, MAIN, &[("model", &[("model.pietto", MODEL)])]);
    let mut ast = Ast::new();
    let result = check(&mut ast, &project, ProjectAdmission::PackageRoot);
    assert!(result.ok(), "{:?} {:?}", result.errors, result.diagnostics);
    assert_eq!(
        result.compilation_mode,
        ProjectCompilationMode::ExplicitModules
    );
    let inputs: Vec<(&str, &str)> = result
        .inputs
        .iter()
        .map(|i| (i.path.as_str().unwrap(), i.status.as_str()))
        .collect();
    assert_eq!(
        inputs,
        [
            ("deps/model/model.pietto", "parsed"),
            ("main.pietto", "parsed")
        ]
    );
    let compilation = result.package_compilation.as_ref().expect("a compilation");
    assert_eq!(compilation.packages.len(), 2);
    assert_eq!(result.trusted_source_snapshots.len(), 2);
    let (diagnostics, ok, _) = check_project_semantics(&mut ast, &result);
    assert!(ok && diagnostics.is_empty(), "{diagnostics:?}");

    // Every caller that does not admit the root (the editor, relation columns) refuses it.
    let root = StrOrPath::Path(project.clone());
    let refused = check_project_parse_only(&mut Ast::new(), &root, None, &BTreeSet::new());
    let errors: Vec<_> = refused
        .errors
        .iter()
        .map(|e| {
            (
                e.kind,
                e.message.as_str(),
                e.path.as_ref().and_then(PyStr::as_str),
            )
        })
        .collect();
    assert_eq!(
        errors,
        [(
            ProjectDiscoveryErrorKind::ConfigSchema,
            "check --project reads schema_version 1, 2 or 4 projects and emit-sql --project \
             schema_version 2 or 4 ones; this schema_version 4 package-root project is read by \
             check --project, emit-sql --project and explain --project.",
            Some("pietto.toml"),
        )]
    );
    assert!(refused.package_compilation.is_none() && refused.inputs.is_empty());
}

#[test]
fn a_package_module_keeps_pie_s2801_and_every_module_reports_at_its_key() {
    let project = scratch("modules");
    let nested: &[u8] = concat!(
        "shape Row:\n    id: Int\n    note: Text | None\n",
        "source rows: Row = postgres.table(\"rows\")\n",
        "query q:\n    let children:\n        from rows\n        select:\n",
        "            id\n    from rows\n    let child = unnest(rows.note)\n",
        "    cross join child\n    select:\n        id\n",
        "        nested = collect children\n",
    )
    .as_bytes();
    tree(
        &project,
        b"query broken:\n    from\n",
        &[
            ("a", &[("bad.pietto", b"shape A:\n    id Int\n")]),
            ("b", &[("bad.pietto", b"shape B:\n    id Int\n")]),
            ("c", &[("nested.pietto", nested)]),
        ],
    );
    let mut ast = Ast::new();
    let result = check(&mut ast, &project, ProjectAdmission::PackageRoot);
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    let paths: BTreeSet<String> = located(&result).into_iter().map(|d| d.1).collect();
    // Parse errors of two dependencies, both at their keys, none prefixed.
    assert_eq!(
        paths,
        BTreeSet::from(
            [
                "deps/a/bad.pietto",
                "deps/b/bad.pietto",
                "deps/c/nested.pietto",
                "main.pietto"
            ]
            .map(str::to_owned)
        )
    );
    let nested: Vec<_> = located(&result)
        .into_iter()
        .filter(|d| d.1 == "deps/c/nested.pietto")
        .collect();
    assert_eq!(
        nested,
        [
            (
                "PIE-S2801".to_owned(),
                "deps/c/nested.pietto".to_owned(),
                11,
                5
            ),
            (
                "PIE-S2801".to_owned(),
                "deps/c/nested.pietto".to_owned(),
                15,
                18
            ),
        ]
    );
    let statuses: Vec<&str> = result.inputs.iter().map(|i| i.status.as_str()).collect();
    assert_eq!(statuses, ["error", "error", "parsed", "error"]);
}

#[test]
fn a_refused_front_half_selects_nothing() {
    let project = scratch("stale");
    tree(&project, MAIN, &[("model", &[("model.pietto", MODEL)])]);
    // An edit after pinning: the dependency's pin is stale.
    std::fs::write(
        project.join("deps/model/model.pietto"),
        b"shape Row:\n    id: Int\n",
    )
    .unwrap();
    let result = check(&mut Ast::new(), &project, ProjectAdmission::PackageRoot);
    assert!(result.inputs.is_empty() && result.parsed_inputs.is_empty());
    assert!(result.diagnostics.is_empty() && result.package_compilation.is_none());
    assert_eq!(result.errors.len(), 1, "{:?}", result.errors);
    assert_eq!(
        result.errors[0].path.as_ref().and_then(PyStr::as_str),
        Some("deps/model/pietto-package.toml")
    );
}

#[test]
fn a_package_module_is_parsed_from_the_bytes_the_front_half_verified() {
    let project = scratch("verified");
    let verified = "shape Row:\n    id: Int\n";
    tree(&project, verified.as_bytes(), &[]);
    let config = load_project_config(&pietto_package::py::StrOrPath::Path(project.clone()), 900);
    let (_, snapshots) = load_package_compilation(&config, 900).expect("the tree loads");
    // The file changes after the front half verified it; a second read would not parse.
    std::fs::write(project.join("main.pietto"), b"shape Row:\n    id Int\n\n").unwrap();
    let read = _read_selected_input(
        &mut Ast::new(),
        config.pinned_root.as_ref().unwrap(),
        &snapshots[0].selected_input,
        _InputSource::Verified(&snapshots[0]),
        true,
    );
    let _Read::Input(input) = read else {
        panic!("not an input")
    };
    let ProjectSource::ProjectTrustedSourceSnapshot(source) = &input.trusted_source else {
        panic!("not a verified snapshot")
    };
    assert_eq!(source.source_text, verified);
}

/// A query of `own` that joins `name` through a let, which the parse-only check reports unknown.
fn joined(query: &str, name: &str) -> String {
    format!(
        "query {query}:\n    from own\n    let x = {name}\n    inner join x on own.id == x.id\n    \
         select:\n        id = own.id\n"
    )
}

#[test]
fn a_parse_stage_hint_spells_an_exporter_as_the_importer_writes_it_and_omits_a_transitive_one() {
    let project = scratch("hints");
    let source = |shape: &str, name: &str| {
        format!(
            "shape {shape}:\n    id: Int\n\nsource {name}: {shape} = postgres.table(\"{name}\")\n\n\
             export (\n    source {name},\n)\n"
        )
    };
    let leaf = package(
        &project,
        "deps/leaf",
        "leaf",
        &[("leaf.pietto", source("Leaf", "leaves").as_bytes())],
        &[],
    );
    let geo = package(
        &project,
        "deps/geo",
        "geo",
        &[("model.pietto", source("Place", "places").as_bytes())],
        &[("leaf", &leaf, "../leaf")],
    );
    let importer = format!(
        "shape Own:\n    id: Int\n\nsource own: Own = postgres.table(\"own\")\n\n{}\n{}\n{}",
        joined("q1", "rows"),
        joined("q2", "places"),
        joined("q3", "leaves")
    );
    let pin = package(
        &project,
        "pkg",
        "root",
        &[("b.pietto", MODEL), ("sub/c.pietto", importer.as_bytes())],
        &[("geo", &geo, "../deps/geo")],
    );
    activate(&project, "pkg", &pin);
    let result = check(&mut Ast::new(), &project, ProjectAdmission::PackageRoot);
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    let found: Vec<(&str, Option<&str>, &str)> = result
        .diagnostics
        .iter()
        .map(|d| {
            (
                d.code.as_str(),
                d.location.path.as_ref().and_then(PyStr::as_str),
                d.message.as_str().unwrap(),
            )
        })
        .collect();
    let unknown = |message: &'static str| ("PIE-S2301", Some("pkg/sub/c.pietto"), message);
    // The root's own module package-relative, the direct dependency's `package:`; the transitive
    // dependency's module is no import of the root's, so it gets no hint.
    assert_eq!(
        found,
        [
            unknown(
                "Unknown relation: rows; rows is a source exported by b.pietto: import it with \
                 from \"b.pietto\" import (source rows)"
            ),
            unknown(
                "Unknown relation: places; places is a source exported by \
                 package:example/geo/model.pietto: import it with from \
                 \"package:example/geo/model.pietto\" import (source places)"
            ),
            unknown("Unknown relation: leaves"),
        ]
    );
}

/// The model package's exporting module, beside a module of its own that the root never imports.
const MODEL_DEFS: &[u8] = b"shape Row:\n    id: Int\n    amount: Int\n\n\
source rows: Row = postgres.table(\"rows\")\n\n\
def large(x: Int) -> Bool:\n    return x > 10\n\n\
export (\n    shape Row,\n    source rows,\n    def large,\n)\n";
const ITEMS: &str = "shape Item:\n    id: Int\nsource items: Item = postgres.table(\"items\")\n";
const READ_ITEMS: &str = "    from items\n    select:\n        id\n";

#[test]
fn pie_s2801_beside_a_cross_package_import_is_the_only_diagnostic() {
    // Batch integration (lesson 78-11): the root imports a source and a def across its
    // package edge and calls the def, beside a bad import or a semantic error, while a module of
    // the dependency uses `collect`. PIE-S2801 sits in that module's read gate, so no import
    // binds and the semantic pass never runs (the CLI's exit 1): one diagnostic, at its K.
    let cross = "from \"package:example/model/model.pietto\" import (\n    source rows,\n    \
                 def large,\n";
    let query = ")\n\nquery big:\n    from rows\n    where large(amount)";
    let bad_import = format!("{cross}    def nope,\n{query}\n    select:\n        id\n");
    let semantic = format!("{cross}{query} and missing > 0\n    select:\n        id\n");
    let nested = format!(
        "{ITEMS}query q:\n    let children:\n        from items\n        select:\n            id\n\
         {READ_ITEMS}        nested = collect children\n"
    );
    let plain = format!("{ITEMS}query q:\n{READ_ITEMS}");
    let at =
        |code: &str, path: &str, line, column| (code.to_owned(), path.to_owned(), line, column);
    for (name, main, without) in [
        (
            "s2801-import",
            &bad_import,
            at("PIE-S2705", "main.pietto", 4, 9),
        ),
        (
            "s2801-semantic",
            &semantic,
            at("PIE-S2102", "main.pietto", 8, 29),
        ),
    ] {
        for (module, collect) in [(&nested, true), (&plain, false)] {
            let project = scratch(&format!("{name}-{collect}"));
            tree(
                &project,
                main.as_bytes(),
                &[(
                    "model",
                    &[
                        ("model.pietto", MODEL_DEFS),
                        ("nested.pietto", module.as_bytes()),
                    ],
                )],
            );
            let mut ast = Ast::new();
            let result = check(&mut ast, &project, ProjectAdmission::PackageRoot);
            assert!(result.errors.is_empty(), "{name}: {:?}", result.errors);
            let mut reported = located(&result);
            if result.ok() {
                let (diagnostics, ok, _) = check_project_semantics(&mut ast, &result);
                assert!(!ok, "{name}");
                reported.extend(diagnostics.iter().map(|d| {
                    let path = d
                        .location
                        .path
                        .as_ref()
                        .and_then(PyStr::as_str)
                        .unwrap_or_default();
                    at(&d.code, path, d.location.line, d.location.column)
                }));
            }
            let expected = if collect {
                at("PIE-S2801", "deps/model/nested.pietto", 12, 18)
            } else {
                // The same root without `collect` in the dependency: its own error.
                without.clone()
            };
            assert_eq!(reported, [expected], "{name} collect={collect}");
        }
    }
}
