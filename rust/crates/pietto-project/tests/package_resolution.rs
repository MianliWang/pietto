//! The package compilation's resolution seam (PC3): a module's import target resolves only
//! against its own package's assets, never by its project-relative spelling; messages print the
//! authored target; suggestions and hints spell a module as the importer writes it and omit one
//! it cannot. Without a compilation every fact is the schema-2 one. The compilation is built by
//! hand over a schema-2 project whose selected paths are the compilation keys (K).

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::Ast;
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};
use pietto_project::_project::check::{_module_facts, check_project_parse_only};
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

fn unresolved(target: &str, suggestion: Option<&str>) -> (String, String, i64, String) {
    let line = IMPORTER
        .lines()
        .position(|line| line.contains(&format!("\"{target}\"")))
        .expect("an import line") as i64
        + 1;
    let mut message = format!("Unresolved module import target: \"{target}\"");
    if let Some(suggestion) = suggestion {
        message += &format!(
            "; did you mean \"{suggestion}\"? An import path is the project-root-relative path \
             of a selected source, with / separators"
        );
    }
    (
        "PIE-S2701".to_owned(),
        "pkg/a.pietto".to_owned(),
        line,
        message,
    )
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
    // Until PC5 no `package:` target resolves; a module outside the compilation resolves none.
    assert_eq!(
        compilation.resolve("pkg/a.pietto", "package:example/p0/model.pietto"),
        TargetResolution::Unresolved(UnresolvedTarget::NotADirectDependency)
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
    for (importer, exporter) in [
        ("pkg/a.pietto", "deps/geo/model.pietto"),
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
            unresolved("b.pietto", Some("pkg/b.pietto")),
            unresolved("B.pietto", Some("pkg/b.pietto")),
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
    // The compilation: the own package's module is spelled package-relative; the dependency's is
    // not spellable before PC5; `pkg/d.pietto` imports `pkg/c.pietto` (a cycle), so no hint.
    assert_eq!(
        hinted(Some(&compilation)),
        [hint("b.pietto", "b.pietto", "rows"), None, None]
    );
}
