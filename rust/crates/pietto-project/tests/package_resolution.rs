//! The package compilation's resolution seam (PC3, PC5): a module's import target resolves only
//! against its own package's assets, never by its project-relative spelling, or, written
//! `package:NAMESPACE/NAME/PATH`, against the assets of its package's direct dependencies, never
//! choosing among several; messages print the authored target; suggestions and hints spell a
//! module as the importer writes it and omit one it cannot. Without a compilation every fact is
//! the schema-2 one. The compilation is built by hand over a schema-2 project whose selected
//! paths are the compilation keys (K).

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::Ast;
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};
use pietto_project::_project::check::{
    _module_facts, check_project_parse_only, check_project_semantics,
};
use pietto_project::py::StrOrPath;
use pietto_project_base::_project::path_trust::{ProjectFilesystemState, ProjectPhysicalIdentity};
use pietto_project_core::_project::model::{
    ProjectParseCheckResult, build_empty_project_semantic_result,
};
use pietto_project_core::_project::module_bindings::ProjectModuleBindingIssueStatus;
use pietto_project_core::_project::module_carrier::ProjectModuleIdentity;
use pietto_project_core::_project::module_graph::import_hints;
use pietto_project_core::_project::module_package_compilation::{
    ProjectCompiledPackage, ProjectPackageCompilation, TargetResolution, UnresolvedTarget,
};
use pyvalue::PyStr;

/// A schema-2 project selecting `files` (path, text), parsed.
fn project(name: &str, files: &[(&str, &str)]) -> (Ast, Arc<ProjectParseCheckResult>) {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("package-resolution")
        .join(name);
    let _ = std::fs::remove_dir_all(&root);
    let include: Vec<String> = files.iter().map(|(path, _)| format!("{path:?}")).collect();
    for (path, text) in files {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("a directory");
        std::fs::write(path, text).expect("a source");
    }
    std::fs::write(
        root.join("pietto.toml"),
        format!(
            "schema_version = 2\n\n[sources]\ninclude = [{}]\n",
            include.join(", ")
        ),
    )
    .expect("a config");
    let mut ast = Ast::new();
    let result = check_project_parse_only(&mut ast, &StrOrPath::Path(root), None, &BTreeSet::new());
    assert!(result.ok(), "{:?}", result.errors);
    (ast, result)
}

/// A compilation of `packages` (mount, assets, direct dependencies), the last one the root.
fn compilation(packages: &[(&str, &[&str], &[usize])]) -> Arc<ProjectPackageCompilation> {
    let mut module_package = Vec::new();
    let packages = packages
        .iter()
        .enumerate()
        .map(|(position, (mount, assets, dependencies))| {
            let key = |path: &str| match *mount {
                "." => path.to_owned(),
                mount => format!("{mount}/{path}"),
            };
            let assets: IndexMap<String, Arc<ProjectModuleIdentity>> = assets
                .iter()
                .map(|asset| {
                    let module =
                        Arc::new(ProjectModuleIdentity::new(&key(asset).into()).expect("a K"));
                    module_package.push((Arc::clone(&module), position));
                    ((*asset).to_owned(), module)
                })
                .collect();
            ProjectCompiledPackage {
                namespace: "example".to_owned(),
                name: format!("p{position}"),
                version: "1.0.0".to_owned(),
                mount: (*mount).to_owned(),
                manifest_path: key("pietto-package.toml"),
                manifest_canonical_path: PathBuf::from("/project").join(key("pietto-package.toml")),
                manifest_state: Arc::new(ProjectFilesystemState {
                    physical_identity: ProjectPhysicalIdentity::new(1, position as u128 + 1)
                        .expect("an identity"),
                    file_type: 0o100_000,
                    size: 1,
                    mtime_ns: 0,
                    ctime_ns: 0,
                }),
                root: position + 1 == packages.len(),
                assets,
                dependencies: dependencies.to_vec(),
            }
        })
        .collect();
    module_package.sort_by(|left, right| left.0.cmp(&right.0));
    Arc::new(ProjectPackageCompilation {
        packages,
        module_package: module_package.into_iter().collect(),
    })
}

fn rows(diagnostics: &[Arc<Diagnostic>]) -> Vec<(String, String, i64, String)> {
    diagnostics
        .iter()
        .map(|item| {
            (
                item.code.clone(),
                item.location
                    .path
                    .as_ref()
                    .and_then(PyStr::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                item.location.line,
                item.message.as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

const ROWS: &str = "export source rows, shape Row\n\
                    shape Row:\n    id: Int\n\
                    source rows: Row = postgres.table(\"rows\")\n";
const PLACES: &str = "export source places, shape Place\n\
                      shape Place:\n    id: Int\n\
                      source places: Place = postgres.table(\"places\")\n";
const IMPORTER: &str = "from \"b.pietto\" import source rows\n\
                        from \"pkg/b.pietto\" import shape Row\n\
                        from \"deps/geo/model.pietto\" import shape Place\n\
                        from \"B.pietto\" import shape Row as Again\n";

/// The root package is mounted at `pkg` and depends on `geo` at `deps/geo`.
fn graft_project(
    name: &str,
) -> (
    Ast,
    Arc<ProjectParseCheckResult>,
    Arc<ProjectPackageCompilation>,
) {
    let (ast, parsed) = project(
        name,
        &[
            ("deps/geo/model.pietto", PLACES),
            ("pkg/a.pietto", IMPORTER),
            ("pkg/b.pietto", ROWS),
        ],
    );
    let compilation = compilation(&[
        ("deps/geo", &["model.pietto"], &[]),
        ("pkg", &["a.pietto", "b.pietto"], &[0]),
    ]);
    (ast, parsed, compilation)
}

const SCHEMA_2_TAIL: &str =
    "An import path is the project-root-relative path of a selected source, with / separators";
const PACKAGE_TAIL: &str = "An import path is the path of a module in the importing package, or \
                            package:NAMESPACE/NAME/PATH for a module of a direct dependency, with \
                            / separators";

/// PIE-S2701 at `target` in `IMPORTER` (`pkg/a.pietto`), suggesting `suggestion` with `tail`.
fn unresolved_with(
    target: &str,
    suggestion: Option<&str>,
    tail: &str,
) -> (String, String, i64, String) {
    let line = IMPORTER
        .lines()
        .position(|line| line.contains(&format!("\"{target}\"")))
        .expect("an import line") as i64
        + 1;
    let mut message = format!("Unresolved module import target: \"{target}\"");
    if let Some(suggestion) = suggestion {
        message += &format!("; did you mean \"{suggestion}\"? {tail}");
    }
    (
        "PIE-S2701".to_owned(),
        "pkg/a.pietto".to_owned(),
        line,
        message,
    )
}

fn unresolved(target: &str, suggestion: Option<&str>) -> (String, String, i64, String) {
    unresolved_with(target, suggestion, PACKAGE_TAIL)
}

#[test]
fn a_target_resolves_only_to_an_asset_of_the_importers_package() {
    let compilation = compilation(&[
        ("deps/geo", &["model.pietto"], &[]),
        ("pkg", &["a.pietto", "b.pietto"], &[0]),
    ]);
    let resolved = |path: &str| {
        TargetResolution::Resolved(Arc::new(
            ProjectModuleIdentity::new(&path.into()).expect("a K"),
        ))
    };
    let not_own = TargetResolution::Unresolved(UnresolvedTarget::NotOwnModule);
    assert_eq!(
        compilation.resolve("pkg/a.pietto", "b.pietto"),
        resolved("pkg/b.pietto")
    );
    assert_eq!(
        compilation.resolve("pkg/a.pietto", "a.pietto"),
        resolved("pkg/a.pietto")
    );
    // The K itself, another package's K, a package-relative path of another package and an
    // unnormalized spelling are no assets of the importer's package.
    for target in [
        "pkg/b.pietto",
        "deps/geo/model.pietto",
        "model.pietto",
        "./b.pietto",
    ] {
        assert_eq!(
            compilation.resolve("pkg/a.pietto", target),
            not_own,
            "{target}"
        );
    }
    assert_eq!(
        compilation.resolve("deps/geo/model.pietto", "model.pietto"),
        resolved("deps/geo/model.pietto")
    );
    assert_eq!(
        compilation.resolve("deps/geo/model.pietto", "a.pietto"),
        not_own
    );
    // A `package:` target names a module of a direct dependency (PC5); a module outside the
    // compilation resolves none.
    assert_eq!(
        compilation.resolve("pkg/a.pietto", "package:example/p0/model.pietto"),
        resolved("deps/geo/model.pietto")
    );
    assert_eq!(compilation.resolve("other.pietto", "b.pietto"), not_own);

    assert_eq!(
        compilation.spell("pkg/a.pietto", "pkg/b.pietto").as_deref(),
        Some("b.pietto")
    );
    assert_eq!(
        compilation.spell("pkg/a.pietto", "pkg/a.pietto").as_deref(),
        Some("a.pietto")
    );
    assert_eq!(
        compilation
            .spell("deps/geo/model.pietto", "deps/geo/model.pietto")
            .as_deref(),
        Some("model.pietto")
    );
    assert_eq!(
        compilation
            .spell("pkg/a.pietto", "deps/geo/model.pietto")
            .as_deref(),
        Some("package:example/p0/model.pietto")
    );
    for (importer, exporter) in [
        ("deps/geo/model.pietto", "pkg/a.pietto"),
        ("pkg/a.pietto", "other.pietto"),
        ("other.pietto", "pkg/a.pietto"),
    ] {
        assert_eq!(
            compilation.spell(importer, exporter),
            None,
            "{importer} {exporter}"
        );
    }
}

#[test]
fn own_targets_bind_and_a_project_relative_graft_is_unresolved() {
    let (mut ast, parsed, compilation) = graft_project("graft");
    let index = parsed.selected_input_index.clone().expect("an index");

    // Schema 2: targets are project-relative.
    let (_, _, _, facts) = _module_facts(&mut ast, &index, &parsed.modules, None);
    assert_eq!(
        rows(&facts.diagnostics),
        [
            unresolved_with("b.pietto", Some("pkg/b.pietto"), SCHEMA_2_TAIL),
            unresolved_with("B.pietto", Some("pkg/b.pietto"), SCHEMA_2_TAIL),
        ]
    );

    // The package compilation: only the importer's own asset paths resolve.
    let (bindings, _, graph, facts) =
        _module_facts(&mut ast, &index, &parsed.modules, Some(&compilation));
    assert_eq!(
        rows(&facts.diagnostics),
        [
            unresolved("pkg/b.pietto", None),
            unresolved("deps/geo/model.pietto", None),
            unresolved("B.pietto", Some("b.pietto")),
        ]
    );
    let importer = &bindings.find_module_path(&"pkg/a.pietto".into())[0];
    let targets: Vec<&str> = importer
        .requests
        .iter()
        .map(|request| request.target_module_path.as_str())
        .collect();
    assert_eq!(
        targets,
        [
            "pkg/b.pietto",
            "/pkg/b.pietto",
            "/deps/geo/model.pietto",
            "/B.pietto"
        ]
    );
    assert_eq!(importer.bindings.len(), 1);
    assert_eq!(importer.bindings[0].target_module_path, "pkg/b.pietto");
    assert!(
        importer
            .issues
            .iter()
            .all(|issue| issue.status == ProjectModuleBindingIssueStatus::UnresolvedTargetModule)
    );
    let edges: Vec<(&str, &str)> = graph
        .edges
        .iter()
        .map(|edge| {
            (
                edge.origin.identity.path.as_str().unwrap(),
                edge.target.identity.path.as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(edges, [("pkg/a.pietto", "pkg/b.pietto")]);
}

#[test]
fn a_nested_importers_suggestion_is_relative_to_its_package_spelling() {
    // Mounted at pkg, sub/c.pietto's "../b.pietto" joins its package-relative directory `sub`,
    // never its K's `pkg/sub`, and suggests b.pietto as the importer writes it.
    let (mut ast, parsed) = project(
        "nested-importer",
        &[
            ("pkg/b.pietto", ROWS),
            (
                "pkg/sub/c.pietto",
                "from \"../b.pietto\" import source rows\n",
            ),
        ],
    );
    let index = parsed.selected_input_index.clone().expect("an index");
    let compilation = compilation(&[("pkg", &["b.pietto", "sub/c.pietto"], &[])]);
    let (_, _, _, facts) = _module_facts(&mut ast, &index, &parsed.modules, Some(&compilation));
    assert_eq!(
        rows(&facts.diagnostics),
        [(
            "PIE-S2701".to_owned(),
            "pkg/sub/c.pietto".to_owned(),
            1,
            format!(
                "Unresolved module import target: \"../b.pietto\"; did you mean \"b.pietto\"? \
                 {PACKAGE_TAIL}"
            ),
        )]
    );
}

#[test]
fn the_semantic_result_carries_the_resolution_through_every_module_fact() {
    let (mut ast, parsed, compilation) = graft_project("semantic");
    let admitted = Arc::new(ProjectParseCheckResult {
        package_compilation: Some(Arc::clone(&compilation)),
        ..(*parsed).clone()
    });
    admitted.__post_init__().expect("an admitted parse result");
    // Inspection evaluates its pure boundary here: an unresolved import names no module even
    // when its authored target equals another package's K.
    let semantic = build_empty_project_semantic_result(&mut ast, &admitted).expect("semantics");
    let bindings = semantic.module_bindings.as_ref().expect("bindings");
    assert_eq!(bindings.package_compilation.as_ref(), Some(&compilation));
    let found: Vec<_> = rows(&semantic.diagnostics)
        .into_iter()
        .filter(|row| row.0 == "PIE-S2701")
        .collect();
    assert_eq!(
        found,
        [
            unresolved("pkg/b.pietto", None),
            unresolved("deps/geo/model.pietto", None),
            unresolved("B.pietto", Some("b.pietto")),
        ]
    );
}

#[test]
fn hints_spell_a_module_as_the_importer_writes_it_and_omit_one_it_cannot() {
    let (mut ast, parsed) = project(
        "hints",
        &[
            ("deps/geo/model.pietto", PLACES),
            ("pkg/b.pietto", ROWS),
            (
                "pkg/c.pietto",
                "export shape Thing\nshape Thing:\n    id: Int\n",
            ),
            (
                "pkg/d.pietto",
                "from \"c.pietto\" import shape Thing\nexport source more\n\
                 source more: Thing = postgres.table(\"more\")\n",
            ),
        ],
    );
    let compilation = compilation(&[
        ("deps/geo", &["model.pietto"], &[]),
        ("pkg", &["b.pietto", "c.pietto", "d.pietto"], &[0]),
    ]);
    let index = parsed.selected_input_index.clone().expect("an index");
    let unknown = |name: &str| {
        Arc::new(Diagnostic::new(
            "PIE-S2301",
            Severity::Error,
            format!("Unknown relation: {name}"),
            Arc::new(SourceLocation::new(
                Some("pkg/c.pietto".into()),
                3,
                1,
                None,
                None,
            )),
            None,
        ))
    };
    let diagnostics = [unknown("rows"), unknown("places"), unknown("more")];
    let mut hinted = |compilation: Option<&Arc<ProjectPackageCompilation>>| {
        let exports = _module_facts(&mut ast, &index, &parsed.modules, compilation).1;
        let surfaces = || Arc::clone(&exports);
        import_hints(
            &ast,
            &diagnostics,
            &parsed.parsed_inputs,
            &surfaces,
            compilation.map(|c| &**c),
        )
        .iter()
        .map(|item| item.suggestion.clone())
        .collect::<Vec<_>>()
    };
    let hint = |head: &str, path: &str, name: &str| {
        Some(PyStr::from(format!(
            "{name} is a source exported by {head}: import it with from \"{path}\" import (source \
             {name})"
        )))
    };
    // Schema 2: project-relative paths; `pkg/d.pietto` imports "c.pietto", which is no module
    // there, so it is no importer of `pkg/c.pietto`.
    assert_eq!(
        hinted(None),
        [
            hint("pkg/b.pietto", "pkg/b.pietto", "rows"),
            hint("deps/geo/model.pietto", "deps/geo/model.pietto", "places"),
            hint("pkg/d.pietto", "pkg/d.pietto", "more"),
        ]
    );
    // The compilation: the own package's module is spelled package-relative, the dependency's
    // `package:`; `pkg/d.pietto` imports `pkg/c.pietto` (a cycle), so no hint.
    assert_eq!(
        hinted(Some(&compilation)),
        [
            hint("b.pietto", "b.pietto", "rows"),
            hint(
                "package:example/p0/model.pietto",
                "package:example/p0/model.pietto",
                "places"
            ),
            None
        ]
    );
}

fn row(code: &str, path: &str, line: i64, message: &str) -> (String, String, i64, String) {
    (code.to_owned(), path.to_owned(), line, message.to_owned())
}

const ORDER: &str = "shape Order:\n    id: Int\n    amount: Int\n\nexport (\n    shape Order,\n)\n";
const LARGE: &str = "shape Order:\n    id: Int\n    amount: Int\n\n\
                     def large(amount: Int) -> Bool:\n    return amount >= 100\n\n\
                     export (\n    shape Order,\n    def large,\n)\n";
/// Calls `large` at line 11 without importing it.
const CALLER: &str = "from \"b.pietto\" import shape Order\n\n\
                      source orders: Order = postgres.table(\"shop.orders\")\n\n\
                      export (\n    source orders,\n)\n\n\
                      query q:\n    from orders\n    where large(amount)\n    select:\n        id\n";
/// Imports the caller and declares `large`.
const CYCLIC_LARGE: &str = "from \"a.pietto\" import source orders\n\n\
                            def large(amount: Int) -> Bool:\n    return amount >= 100\n\n\
                            export (\n    def large,\n)\n";

#[test]
fn a_callable_hint_spells_an_own_def_and_skips_a_cyclic_declarer_unless_it_is_alone() {
    let package = |assets: &[&str]| compilation(&[("pkg", assets, &[])]);
    let large = |hint: &str| {
        row(
            "PIE-S2103",
            "pkg/a.pietto",
            11,
            &format!("Unknown function: large; {hint}"),
        )
    };
    let exported =
        "large is a def exported by b.pietto: import it with from \"b.pietto\" import def large";
    assert_eq!(
        checked(
            "callable",
            &[("pkg/a.pietto", CALLER), ("pkg/b.pietto", LARGE)],
            &package(&["a.pietto", "b.pietto"]),
        ),
        [large(exported)]
    );
    // `c.pietto` imports the caller, so only `b.pietto` is suggested.
    let cyclic = package(&["a.pietto", "b.pietto", "c.pietto"]);
    assert_eq!(
        checked(
            "callable-cyclic",
            &[
                ("pkg/a.pietto", CALLER),
                ("pkg/b.pietto", LARGE),
                ("pkg/c.pietto", CYCLIC_LARGE),
            ],
            &cyclic,
        ),
        [large(exported)]
    );
    // The cyclic module as the only declarer is still named, as the importer spells it.
    assert_eq!(
        checked(
            "callable-cyclic-only",
            &[
                ("pkg/a.pietto", CALLER),
                ("pkg/b.pietto", ORDER),
                ("pkg/c.pietto", CYCLIC_LARGE),
            ],
            &cyclic,
        ),
        [large(
            "large is a def of c.pietto, which imports this module: move it to a module that both \
             import"
        )]
    );
}

#[test]
fn a_hint_spells_a_declaration_the_own_package_does_not_export_package_relative() {
    let declaring = "shape Order:\n    id: Int\n    amount: Int\n\n\
                     shape Hidden:\n    id: Int\n\n\
                     def small(amount: Int) -> Bool:\n    return amount < 10\n\n\
                     export (\n    shape Order,\n)\n";
    let using = "from \"b.pietto\" import shape Order\n\n\
                 shape Use:\n    hidden: Hidden\n\n\
                 source orders: Order = postgres.table(\"shop.orders\")\n\n\
                 query q:\n    from orders\n    where small(amount)\n    select:\n        id\n";
    assert_eq!(
        checked(
            "not-exported",
            &[("pkg/a.pietto", using), ("pkg/b.pietto", declaring)],
            &compilation(&[("pkg", &["a.pietto", "b.pietto"], &[])]),
        ),
        [
            row(
                "PIE-S2002",
                "pkg/a.pietto",
                4,
                "Unknown type: Hidden; Hidden is a shape declared but not exported by b.pietto: \
                 export it there with export (shape Hidden), then import it with from \
                 \"b.pietto\" import (shape Hidden)"
            ),
            row(
                "PIE-S2103",
                "pkg/a.pietto",
                10,
                "Unknown function: small; small is a def declared but not exported by b.pietto: \
                 export it there with export def small, then import it with from \"b.pietto\" \
                 import def small"
            ),
        ]
    );
}

/// leaf at deps/leaf; mid at deps/mid depends on leaf; the root at `root_mount` depends on mid.
fn chain(root_mount: &str, root_assets: &[&str]) -> Arc<ProjectPackageCompilation> {
    named(
        &compilation(&[
            ("deps/leaf", &["main.pietto"], &[]),
            ("deps/mid", &["main.pietto"], &[0]),
            (root_mount, root_assets, &[1]),
        ]),
        &[("example", "leaf"), ("example", "mid"), ("example", "root")],
    )
}

#[test]
fn a_callable_hint_spells_a_direct_dependencys_def_and_never_a_transitive_one() {
    let tiny =
        "def tiny(amount: Int) -> Bool:\n    return amount < 1\n\nexport (\n    def tiny,\n)\n";
    let caller = "from \"package:example/mid/main.pietto\" import shape Order\n\n\
                  source orders: Order = postgres.table(\"shop.orders\")\n\n\
                  query q:\n    from orders\n    where large(amount) and tiny(amount)\n    \
                  select:\n        id\n";
    assert_eq!(
        checked(
            "callable-dep",
            &[
                ("deps/leaf/main.pietto", tiny),
                ("deps/mid/main.pietto", LARGE),
                ("main.pietto", caller),
            ],
            &chain(".", &["main.pietto"]),
        ),
        [
            row(
                "PIE-S2103",
                "main.pietto",
                7,
                "Unknown function: large; large is a def exported by \
                 package:example/mid/main.pietto: import it with from \
                 \"package:example/mid/main.pietto\" import def large"
            ),
            row("PIE-S2103", "main.pietto", 7, "Unknown function: tiny"),
        ]
    );
}

#[test]
fn a_type_hint_spells_an_own_or_direct_dependency_shape_and_never_a_transitive_one() {
    // A transitive declarer gets no hint (and no panic).
    let a = |line: i64, message: &str| row("PIE-S2002", "pkg/sub/a.pietto", line, message);
    assert_eq!(
        checked(
            "type-dep",
            &[
                (
                    "deps/leaf/main.pietto",
                    "export shape Leaf\nshape Leaf:\n    id: Int\n"
                ),
                (
                    "deps/mid/main.pietto",
                    "export shape Mid\nshape Mid:\n    id: Int\n"
                ),
                ("pkg/b.pietto", ROWS),
                (
                    "pkg/sub/a.pietto",
                    "shape Use:\n    a: Row\n    b: Mid\n    c: Leaf\n",
                ),
            ],
            &chain("pkg", &["b.pietto", "sub/a.pietto"]),
        ),
        [
            a(
                2,
                "Unknown type: Row; Row is a shape exported by b.pietto: import it with from \
                 \"b.pietto\" import (shape Row)"
            ),
            a(
                3,
                "Unknown type: Mid; Mid is a shape exported by package:example/mid/main.pietto: \
                 import it with from \"package:example/mid/main.pietto\" import (shape Mid)"
            ),
            a(4, "Unknown type: Leaf"),
        ]
    );
}

/// `compilation` with each package's (namespace, name) replaced, in package order.
fn named(
    compilation: &ProjectPackageCompilation,
    names: &[(&str, &str)],
) -> Arc<ProjectPackageCompilation> {
    let mut named = compilation.clone();
    for (package, (namespace, name)) in named.packages.iter_mut().zip(names) {
        package.namespace = (*namespace).to_owned();
        package.name = (*name).to_owned();
    }
    Arc::new(named)
}

fn module(path: &str) -> TargetResolution {
    TargetResolution::Resolved(Arc::new(
        ProjectModuleIdentity::new(&path.into()).expect("a K"),
    ))
}

#[test]
fn a_package_target_names_a_module_of_a_direct_dependency_only() {
    // geo at deps/geo; mid at deps/mid depends on geo; the root at "." declares mid twice.
    let compilation = named(
        &compilation(&[
            ("deps/geo", &["model.pietto", "sub/x.pietto"], &[]),
            ("deps/mid", &["mid.pietto"], &[0]),
            (".", &["a.pietto"], &[1, 1]),
        ]),
        &[("example", "geo"), ("example", "mid"), ("example", "app")],
    );
    let none = TargetResolution::Unresolved(UnresolvedTarget::NotADirectDependency);
    let not_own = TargetResolution::Unresolved(UnresolvedTarget::NotOwnModule);
    // A duplicate edge is one candidate.
    assert_eq!(
        compilation.resolve("a.pietto", "package:example/mid/mid.pietto"),
        module("deps/mid/mid.pietto")
    );
    assert_eq!(
        compilation.resolve("deps/mid/mid.pietto", "package:example/geo/model.pietto"),
        module("deps/geo/model.pietto")
    );
    assert_eq!(
        compilation.resolve("deps/mid/mid.pietto", "package:example/geo/sub/x.pietto"),
        module("deps/geo/sub/x.pietto")
    );
    // Transitive, the importer's own package, a dependent, an unknown package.
    for (importer, target) in [
        ("a.pietto", "package:example/geo/model.pietto"),
        ("a.pietto", "package:example/app/a.pietto"),
        ("deps/mid/mid.pietto", "package:example/mid/mid.pietto"),
        ("deps/geo/model.pietto", "package:example/mid/mid.pietto"),
        ("a.pietto", "package:other/mid/mid.pietto"),
    ] {
        assert_eq!(compilation.resolve(importer, target), none, "{target}");
    }
    // Every other spelling of a direct dependency's module names none: no part is normalized,
    // case-folded or completed.
    for target in [
        "package:",
        "package:/",
        "package:example",
        "package:example/geo",
        "package:example/geo/",
        "package:/example/geo/model.pietto",
        "package:example//geo/model.pietto",
        "package://model.pietto",
        "package:example/geo//model.pietto",
        "package:example/geo/./model.pietto",
        "package:example/geo/../geo/model.pietto",
        "package:./example/geo/model.pietto",
        "package:example\\geo\\model.pietto",
        "package:example/geo/sub\\x.pietto",
        "package:Example/geo/model.pietto",
        "package:example/GEO/model.pietto",
        "package:example/geo/Model.pietto",
        "package:example/geo/model.pietto/",
        "package:example/geo/model",
        "package:example/geo/sub",
        "package:example/geo/deps/geo/model.pietto",
        "package:example/geo/model.pietto ",
    ] {
        assert_eq!(
            compilation.resolve("deps/mid/mid.pietto", target),
            none,
            "{target}"
        );
    }
    // Without the exact scheme a target is a package-relative path.
    for target in [
        "PACKAGE:example/geo/model.pietto",
        " package:example/geo/model.pietto",
        "package/example/geo/model.pietto",
    ] {
        assert_eq!(
            compilation.resolve("deps/mid/mid.pietto", target),
            not_own,
            "{target}"
        );
    }
    // Spellings: a direct dependency's module only.
    assert_eq!(
        compilation
            .spell("deps/mid/mid.pietto", "deps/geo/sub/x.pietto")
            .as_deref(),
        Some("package:example/geo/sub/x.pietto")
    );
    assert_eq!(
        compilation
            .spell("a.pietto", "deps/mid/mid.pietto")
            .as_deref(),
        Some("package:example/mid/mid.pietto")
    );
    for (importer, exporter) in [
        ("a.pietto", "deps/geo/model.pietto"),
        ("deps/geo/model.pietto", "deps/mid/mid.pietto"),
        ("deps/mid/mid.pietto", "a.pietto"),
    ] {
        assert_eq!(
            compilation.spell(importer, exporter),
            None,
            "{importer} {exporter}"
        );
    }
}

#[test]
fn a_dependency_two_packages_declare_resolves_and_spells_alike_for_each() {
    // Phase85: model at deps/model is one package that queries and the root both declare.
    let compilation = named(
        &compilation(&[
            ("deps/model", &["shop.pietto"], &[]),
            ("deps/queries", &["q.pietto"], &[0]),
            (".", &["report.pietto"], &[0, 1]),
        ]),
        &[
            ("example", "model"),
            ("example", "queries"),
            ("example", "shop"),
        ],
    );
    for importer in ["deps/queries/q.pietto", "report.pietto"] {
        assert_eq!(
            compilation.resolve(importer, "package:example/model/shop.pietto"),
            module("deps/model/shop.pietto"),
            "{importer}"
        );
        assert_eq!(
            compilation
                .spell(importer, "deps/model/shop.pietto")
                .as_deref(),
            Some("package:example/model/shop.pietto"),
            "{importer}"
        );
    }
}

#[test]
fn a_package_target_two_dependencies_spell_is_ambiguous_and_names_both() {
    let compilation = named(
        &compilation(&[
            ("deps/one", &["x.pietto", "y.pietto"], &[]),
            ("deps/two", &["x.pietto"], &[]),
            (".", &["a.pietto"], &[0, 1, 0]),
        ]),
        &[("a/b", "c"), ("a", "b/c"), ("example", "app")],
    );
    assert_eq!(
        compilation.resolve("a.pietto", "package:a/b/c/x.pietto"),
        TargetResolution::Unresolved(UnresolvedTarget::Ambiguous(vec![
            "namespace='a/b', name='c', version='1.0.0'".to_owned(),
            "namespace='a', name='b/c', version='1.0.0'".to_owned(),
        ]))
    );
    assert_eq!(compilation.spell("a.pietto", "deps/one/x.pietto"), None);
    assert_eq!(compilation.spell("a.pietto", "deps/two/x.pietto"), None);
    // One candidate resolves, a `/` in its namespace or name notwithstanding.
    assert_eq!(
        compilation.resolve("a.pietto", "package:a/b/c/y.pietto"),
        module("deps/one/y.pietto")
    );
    assert_eq!(
        compilation
            .spell("a.pietto", "deps/one/y.pietto")
            .as_deref(),
        Some("package:a/b/c/y.pietto")
    );
}

/// The semantic check of a schema-2 project selecting `files` at their K, admitted with
/// `compilation`: its parse diagnostics (the schema-2 reading of the targets) are dropped.
fn checked(
    name: &str,
    files: &[(&str, &str)],
    compilation: &Arc<ProjectPackageCompilation>,
) -> Vec<(String, String, i64, String)> {
    let (mut ast, parsed) = project(name, files);
    let admitted = Arc::new(ProjectParseCheckResult {
        package_compilation: Some(Arc::clone(compilation)),
        diagnostics: Vec::new(),
        ..(*parsed).clone()
    });
    admitted.__post_init__().expect("an admitted parse result");
    rows(&check_project_semantics(&mut ast, &admitted).0)
}

const GEO: &str = "export source places, shape Place\n\
                   shape Place:\n    id: Int\n    name: Text\n\
                   source places: Place = postgres.table(\"places\")\n\
                   shape Secret:\n    id: Int\n";
const MID_API: &str = "from \"package:example/geo/model.pietto\" import source places, shape Place\n\
                       export source places, shape Place\n";
const MID_SHOP: &str = "export source orders, shape Order\n\
                        shape Order:\n    id: Int\n\
                        source orders: Order = postgres.table(\"mid_orders\")\n";
const APP_SHOP: &str = "export source orders, shape Order\n\
                        shape Order:\n    id: Int\n    total: Int\n\
                        source orders: Order = postgres.table(\"orders\")\n";
const APP_QUERIES: &str = "from \"package:example/mid/api.pietto\" import source places\n\
                           from \"shop.pietto\" import source orders\n\
                           from \"package:example/mid/shop.pietto\" import source orders as mid_orders\n\
                           query by_place:\n    from places\n    select:\n        name\n\
                           query by_total:\n    from orders\n    select:\n        total\n\
                           query by_mid:\n    from mid_orders\n    select:\n        id\n";

/// geo at deps/geo; mid at deps/mid re-exports geo's source and has its own `shop.pietto`; the
/// root at "." has a `shop.pietto` too and declares mid twice.
fn shop_compilation() -> Arc<ProjectPackageCompilation> {
    named(
        &compilation(&[
            ("deps/geo", &["model.pietto"], &[]),
            ("deps/mid", &["api.pietto", "shop.pietto"], &[0]),
            (".", &["q.pietto", "shop.pietto"], &[1, 1]),
        ]),
        &[("example", "geo"), ("example", "mid"), ("example", "app")],
    )
}

fn shop_files(queries: &str) -> Vec<(&'static str, String)> {
    vec![
        ("deps/geo/model.pietto", GEO.to_owned()),
        ("deps/mid/api.pietto", MID_API.to_owned()),
        ("deps/mid/shop.pietto", MID_SHOP.to_owned()),
        ("q.pietto", queries.to_owned()),
        ("shop.pietto", APP_SHOP.to_owned()),
    ]
}

#[test]
fn declarations_cross_packages_by_their_declaring_module_through_a_re_export() {
    let files = shop_files(APP_QUERIES);
    let files: Vec<(&str, &str)> = files.iter().map(|(p, t)| (*p, t.as_str())).collect();
    assert_eq!(checked("cross", &files, &shop_compilation()), []);
    // Each `shop.pietto` keeps its own declarations: the root's has no `name`, mid's no `total`.
    let swapped = APP_QUERIES
        .replace("        total\n", "        name\n")
        .replace(
            "from mid_orders\n    select:\n        id",
            "from mid_orders\n    select:\n        total",
        );
    let files = shop_files(&swapped);
    let files: Vec<(&str, &str)> = files.iter().map(|(p, t)| (*p, t.as_str())).collect();
    let unknown = |line: i64, field: &str| {
        (
            "PIE-S2102".to_owned(),
            "q.pietto".to_owned(),
            line,
            format!("Unknown field: {field}"),
        )
    };
    assert_eq!(
        checked("swapped", &files, &shop_compilation()),
        [unknown(11, "name"), unknown(15, "total")]
    );
}

#[test]
fn failed_package_imports_are_reported_at_their_items_and_none_falls_back() {
    let queries = "from \"package:example/geo/model.pietto\" import source places\n\
                   from \"package:example/app/shop.pietto\" import source orders\n\
                   from \"package:example/mid/API.pietto\" import shape Place\n\
                   from \"api.pietto\" import shape Place as Again\n\
                   from \"package:example/mid/api.pietto\" import shape Secret\n\
                   from \"package:example/mid/shop.pietto\" import source orders as twice\n\
                   from \"package:example/mid/api.pietto\" import source places as twice\n";
    let files = shop_files(queries);
    let files: Vec<(&str, &str)> = files.iter().map(|(p, t)| (*p, t.as_str())).collect();
    let row = |line: i64, code: &str, message: &str| {
        (
            code.to_owned(),
            "q.pietto".to_owned(),
            line,
            message.to_owned(),
        )
    };
    let unresolved = |line: i64, target: &str, suggestion: Option<&str>| {
        let mut message = format!("Unresolved module import target: \"{target}\"");
        if let Some(suggestion) = suggestion {
            message += &format!("; did you mean \"{suggestion}\"? {PACKAGE_TAIL}");
        }
        row(line, "PIE-S2701", &message)
    };
    // A transitive package and the importer's own are no direct dependencies; a wrong case or a
    // missing `package:` prefix suggests the spelling; a declaration the dependency does not
    // export and two bindings of one name fail as they do inside a package.
    assert_eq!(
        checked("failed", &files, &shop_compilation()),
        [
            unresolved(1, "package:example/geo/model.pietto", None),
            unresolved(2, "package:example/app/shop.pietto", None),
            unresolved(
                3,
                "package:example/mid/API.pietto",
                Some("package:example/mid/api.pietto")
            ),
            unresolved(4, "api.pietto", Some("package:example/mid/api.pietto")),
            row(
                5,
                "PIE-S2705",
                "Unknown imported declaration: shape Secret from \"package:example/mid/api.pietto\""
            ),
            row(6, "PIE-S2706", "Import binding name is ambiguous: twice"),
        ]
    );
}

#[test]
fn an_ambiguous_package_target_names_every_candidate_and_binds_none() {
    let compilation = named(
        &compilation(&[
            ("deps/one", &["x.pietto"], &[]),
            ("deps/two", &["x.pietto"], &[]),
            (".", &["a.pietto"], &[1, 0]),
        ]),
        &[("a/b", "c"), ("a", "b/c"), ("example", "app")],
    );
    let found = checked(
        "ambiguous",
        &[
            ("deps/one/x.pietto", ROWS),
            ("deps/two/x.pietto", ROWS),
            (
                "a.pietto",
                "from \"package:a/b/c/x.pietto\" import source rows\n\
                 from \"package:a/b/c/X.pietto\" import shape Row\n",
            ),
        ],
        &compilation,
    );
    // Candidates follow the declared edges, not package index or K order.
    let message = |target: &str| {
        format!(
            "Unresolved module import target: \"{target}\"; more than one direct dependency has \
             that module: namespace='a', name='b/c', version='1.0.0' and namespace='a/b', \
             name='c', version='1.0.0'"
        )
    };
    // The wrong case is no candidate either: neither module is spellable.
    assert_eq!(
        found,
        [
            (
                "PIE-S2701".to_owned(),
                "a.pietto".to_owned(),
                1,
                message("package:a/b/c/x.pietto")
            ),
            (
                "PIE-S2701".to_owned(),
                "a.pietto".to_owned(),
                2,
                "Unresolved module import target: \"package:a/b/c/X.pietto\"".to_owned()
            ),
        ]
    );
}

#[test]
fn an_import_cycle_lies_inside_one_package() {
    let compilation = named(
        &compilation(&[
            ("deps/geo", &["c1.pietto", "c2.pietto"], &[]),
            (".", &["a.pietto"], &[0]),
        ]),
        &[("example", "geo"), ("example", "app")],
    );
    let found = checked(
        "cycle",
        &[
            (
                "deps/geo/c1.pietto",
                "from \"c2.pietto\" import shape B\nexport shape A\nshape A:\n    id: Int\n",
            ),
            (
                "deps/geo/c2.pietto",
                "from \"c1.pietto\" import shape A\nexport shape B\nshape B:\n    id: Int\n",
            ),
            (
                "a.pietto",
                "from \"package:example/geo/c1.pietto\" import shape A\n",
            ),
        ],
        &compilation,
    );
    // Cross-package edges follow the acyclic package plan, so a cycle stays inside a package
    // and names its modules by K.
    assert_eq!(
        found,
        [(
            "PIE-S2703".to_owned(),
            "deps/geo/c2.pietto".to_owned(),
            1,
            "Module import cycle detected: deps/geo/c1.pietto -> deps/geo/c2.pietto -> \
             deps/geo/c1.pietto"
                .to_owned()
        )]
    );
}
