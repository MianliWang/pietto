//! `check --project` on a schema-4 root (PC4): under `PackageRoot` admission the parse-only check
//! compiles the package tree as explicit modules at their project-relative paths, reading the
//! bytes the front half verified; Default admission still refuses the root.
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

    // Default admission refuses a package root.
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
fn a_package_modules_collect_parses_and_every_module_reports_at_its_key() {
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
    // Parse errors of two dependencies, both at their keys, none prefixed; the module with
    // `collect` and `unnest` parses with no diagnostic, as in an explicit-module project.
    assert_eq!(
        paths,
        BTreeSet::from(
            ["deps/a/bad.pietto", "deps/b/bad.pietto", "main.pietto"].map(str::to_owned)
        )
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
fn a_dependencys_collect_no_longer_hides_the_roots_own_error() {
    // Batch integration (lesson 78-11): the root imports a source and a def across its
    // package edge and calls the def, beside a bad import or a semantic error, while a module of
    // the dependency uses `collect`. That module checks as an explicit module does, so the
    // root's own error is the one diagnostic, at its K, as in the control without `collect`.
    let cross = "from \"package:example/model/model.pietto\" import (\n    source rows,\n    \
                 def large,\n";
    let query = ")\n\nquery big:\n    from rows\n    where large(amount)";
    let bad_import = format!("{cross}    def nope,\n{query}\n    select:\n        id\n");
    let semantic = format!("{cross}{query} and missing > 0\n    select:\n        id\n");
    let nested = format!(
        "{ITEMS}query q:\n    let children:\n        from items\n        select:\n            id\n        \
         order by id\n{READ_ITEMS}        nested = collect children\n"
    );
    let plain = format!("{ITEMS}query q:\n{READ_ITEMS}");
    let at =
        |code: &str, path: &str, line, column| (code.to_owned(), path.to_owned(), line, column);
    for (name, main, without) in [
        (
            "collect-import",
            &bad_import,
            at("PIE-S2705", "main.pietto", 4, 9),
        ),
        (
            "collect-semantic",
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
            assert_eq!(
                reported,
                std::slice::from_ref(&without),
                "{name} collect={collect}"
            );
        }
    }
}

#[test]
fn a_root_that_does_not_parse_reports_only_its_own_error_over_a_shared_dependency() {
    // The corpus's tree harvest-project/120f92471068713e, the planner vector `verified_cycle`'s
    // shared twin: a and b both declare c and the root's module does not parse. The package step
    // shares c (Phase85; a diamond refusal before), so the root's parse error is all (exit 1).
    let project = scratch("shared-parse");
    let c = package(&project, "deps/c", "c", &[("c.pietto", MODEL)], &[]);
    let declares_c = [("c", c.as_str(), "../c")];
    let a = package(&project, "deps/a", "a", &[("a.pietto", MODEL)], &declares_c);
    let b = package(&project, "deps/b", "b", &[("b.pietto", MODEL)], &declares_c);
    let pin = package(
        &project,
        ".",
        "root",
        &[("main.pietto", b"shape :\n    id Int\n")],
        &[("a", &a, "deps/a"), ("b", &b, "deps/b")],
    );
    activate(&project, ".", &pin);
    let result = check(&mut Ast::new(), &project, ProjectAdmission::PackageRoot);
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    assert_eq!(
        located(&result),
        [("PIE-P1000".to_owned(), "main.pietto".to_owned(), 1, 7)]
    );
    let compilation = result.package_compilation.as_ref().expect("a compilation");
    let dependencies: Vec<_> = compilation
        .packages
        .iter()
        .map(|package| package.dependencies.clone())
        .collect();
    assert_eq!(dependencies, [vec![], vec![0], vec![0], vec![1, 2]]);
}

// Relation columns on a schema-4 root (PC2): admitted as its package tree, the root package's
// tables and queries are listed, a dependency package's are left out.

use pietto_project::_project_explain::relation_columns::{
    ProjectRelationColumnsResult, build_project_relation_columns,
    serialize_project_relation_columns,
};

/// PC's split README quick start: the model package's types, and its sources and relationship,
/// in two modules; the root's queries import them across the package edge.
const QUICK_TYPES: &str = "shape Customer:\n    id: Int\n    name: Text\n    email: Text | None\n    \
customer_key = unique(id)\n\nshape Order:\n    id: Int\n    customer_id: Int\n    amount: Int\n\n\
export (\n    shape Customer,\n    shape Order,\n)\n";
const QUICK_SHOP: &str = "from \"types.pietto\" import (\n    shape Customer,\n    shape Order,\n)\n\n\
source customers: Customer = postgres.table(\"shop.customers\")\n\n\
source orders: Order = postgres.table(\"shop.orders\")\n\n\
relationship PlacedBy(order: Order, customer: Customer):\n    order.customer_id == customer.id\n\n\
export (\n    source customers,\n    source orders,\n    relationship PlacedBy,\n)\n";
const QUICK_QUERIES: &str = "from \"package:example/model/shop.pietto\" import (\n    \
source customers,\n    source orders,\n    relationship PlacedBy,\n)\n\n\
query customer_totals:\n    from customers\n    let order = orders\n    \
left join order on PlacedBy(order, customers)\n    group by customers.id, customers.name\n    \
select:\n        customer_id = customers.id\n        name = customers.name\n        \
order_count = count(order.id)\n        total_amount = sum(order.amount)\n\n\
query customers_to_invite:\n    from customers\n    where:\n        email is not None\n        \
not any(PlacedBy(order, customers) for order in orders)\n    select:\n        id\n        name\n        \
email\n\n\
query order_customers:\n    from orders\n    inner join customers on orders.customer_id == customers.id\n    \
select:\n        order_id = orders.id\n        name = customers.name\n        amount = orders.amount\n";
/// A dependency that declares an enum, the source the root reads and a table of its own.
const ENUM_MODEL: &str = "enum Status:\n    open\n    closed\n\nshape Order:\n    id: Int\n    \
note: Text | None\n    status: Status\n\nsource orders: Order = postgres.table(\"orders\")\n\n\
table closed_orders:\n    from orders\n    where status == \"closed\"\n    select:\n        id\n\n\
export (\n    enum Status,\n    shape Order,\n    source orders,\n)\n";
const ENUM_MAIN: &str = "from \"package:example/model/model.pietto\" import (\n    enum Status,\n    \
source orders,\n)\n\nshape Ticket:\n    id: Int\n    status: Status\n\n\
source tickets: Ticket = postgres.table(\"tickets\")\n\n\
query open_orders:\n    from orders\n    where status == \"open\"\n    select:\n        id\n        \
note\n        status\n\n\
table tickets_by_status:\n    from tickets\n    select:\n        id\n        status\n";

/// The schema-2 twin of `tree(project, main, [("model", model)])`: every module at its key,
/// each import target spelled project-relative.
fn twin(project: &Path, main: &str, model: &[(&str, &str)]) {
    std::fs::write(
        project.join("pietto.toml"),
        "schema_version = 2\n\n[sources]\ninclude = [\"*.pietto\", \"deps/model/*.pietto\"]\n",
    )
    .unwrap();
    let main = main.replace("\"package:example/model/", "\"deps/model/");
    std::fs::write(project.join("main.pietto"), main).unwrap();
    std::fs::create_dir_all(project.join("deps/model")).unwrap();
    for (asset, text) in model {
        let text = text.replace("from \"", "from \"deps/model/");
        std::fs::write(project.join("deps/model").join(asset), text).unwrap();
    }
}

fn listing(result: &ProjectRelationColumnsResult) -> String {
    String::from_utf8(serialize_project_relation_columns(result)).unwrap()
}

#[test]
fn a_package_root_lists_the_relation_columns_of_its_root_modules() {
    let id = r#"{"name":"id","nullability":"non_null","type":{"kind":"builtin","name":"Int"}}"#;
    let note =
        r#"{"name":"note","nullability":"nullable","type":{"kind":"builtin","name":"Text"}}"#;
    let status = r#"{"name":"status","nullability":"non_null","type":{"kind":"enum","module":"deps/model/model.pietto","name":"Status"}}"#;
    // Root owners only, each at its key, and the enum at its dependency module's key.
    let enum_bytes = format!(
        "{{\"cli_errors\":[],\"diagnostics\":[],\"format\":\"pietto.project-relation-columns.v1\",\
         \"ok\":true,\"relations\":[{{\"columns\":[{id},{note},{status}],\"kind\":\"query\",\
         \"module\":\"main.pietto\",\"name\":\"open_orders\"}},{{\"columns\":[{id},{status}],\
         \"kind\":\"table\",\"module\":\"main.pietto\",\"name\":\"tickets_by_status\"}}]}}\n"
    );
    let quick_start: &[(&str, &str)] =
        &[("types.pietto", QUICK_TYPES), ("shop.pietto", QUICK_SHOP)];
    let enums: &[(&str, &str)] = &[("model.pietto", ENUM_MODEL)];
    for (name, main, model, owners, bytes) in [
        (
            "quick",
            QUICK_QUERIES,
            quick_start,
            &["customer_totals", "customers_to_invite", "order_customers"][..],
            None,
        ),
        (
            "enum",
            ENUM_MAIN,
            enums,
            &["open_orders", "tickets_by_status"][..],
            Some(&enum_bytes),
        ),
    ] {
        let project = scratch(&format!("columns-{name}"));
        let assets: Vec<(&str, &[u8])> = model.iter().map(|(a, t)| (*a, t.as_bytes())).collect();
        tree(&project, main.as_bytes(), &[("model", &assets)]);
        let listed = build_project_relation_columns(&project, &[]);
        assert_eq!(listed.exit_code, 0, "{name}: {}", listing(&listed));
        let relations = listed.relations.as_ref().expect("a listing");
        let found: Vec<(&str, &str)> = relations
            .iter()
            .map(|r| (r.module.as_str().unwrap(), r.name.as_str()))
            .collect();
        let expected: Vec<(&str, &str)> = owners.iter().map(|o| ("main.pietto", *o)).collect();
        assert_eq!(found, expected, "{name}");
        if let Some(bytes) = bytes {
            assert_eq!(&listing(&listed), bytes);
        }
        // The schema-2 twin lists the same columns in the same order, and the dependency's own
        // owners besides.
        let schema2 = scratch(&format!("columns-{name}-twin"));
        twin(&schema2, main, model);
        let all = build_project_relation_columns(&schema2, &[]);
        assert_eq!(all.exit_code, 0, "{name}: {}", listing(&all));
        let (root, dependency): (Vec<_>, Vec<_>) = (all.relations.iter().flatten().cloned())
            .partition(|r| r.module.as_str() == Some("main.pietto"));
        assert_eq!(relations, &root, "{name}");
        assert_eq!(dependency.len(), usize::from(name == "enum"), "{name}");
    }
}

#[test]
fn a_package_root_lists_no_relation_columns_when_check_refuses_it() {
    let refused = |project: &Path| {
        let listed = build_project_relation_columns(project, &[]);
        assert!(listed.relations.is_none(), "{}", listing(&listed));
        let errors: Vec<_> = (listed.cli_errors.iter())
            .map(|e| {
                (
                    e.kind,
                    e.path.as_ref().and_then(PyStr::as_str).map(str::to_owned),
                )
            })
            .collect();
        let diagnostics: Vec<_> = (listed.diagnostics.iter())
            .map(|d| {
                let path = d.location.path.as_ref().and_then(PyStr::as_str);
                (
                    d.code.clone(),
                    path.unwrap_or_default().to_owned(),
                    d.location.line,
                    d.location.column,
                )
            })
            .collect();
        (listed.exit_code, errors, diagnostics)
    };
    // A stale dependency pin: the front half's error, at the dependency's manifest.
    let stale = scratch("columns-stale");
    tree(&stale, MAIN, &[("model", &[("model.pietto", MODEL)])]);
    std::fs::write(
        stale.join("deps/model/model.pietto"),
        b"shape Row:\n    id: Int\n",
    )
    .unwrap();
    let manifest = Some("deps/model/pietto-package.toml".to_owned());
    assert_eq!(
        refused(&stale),
        (
            2,
            vec![(ProjectDiscoveryErrorKind::ProjectResource, manifest)],
            vec![]
        )
    );
    // Schema 3 is refused as check --project refuses it.
    let schema3 = scratch("columns-schema3");
    tree(&schema3, MAIN, &[("model", &[("model.pietto", MODEL)])]);
    let config = std::fs::read_to_string(schema3.join("pietto.toml")).unwrap();
    let config = config
        .replace("schema_version = 4", "schema_version = 3")
        .replace("\n\n[capability_environment]\n", "\n");
    std::fs::write(schema3.join("pietto.toml"), config).unwrap();
    assert_eq!(
        listing(&build_project_relation_columns(&schema3, &[])),
        "{\"cli_errors\":[{\"kind\":\"config_schema\",\"message\":\"check --project reads \
         schema_version 1, 2 or 4 projects and emit-sql --project schema_version 2 or 4 ones; \
         this schema_version 3 package-root project is read by check --project, emit-sql \
         --project and explain --project once converted to schema_version 4.\",\"path\":\
         \"pietto.toml\"}],\"diagnostics\":[],\"format\":\"pietto.project-relation-columns.v1\",\
         \"ok\":false,\"relations\":null}\n"
    );
}

// PC2.08: a root without its own `[package] sha256` is read under every trusted-read rule but
// compared with no pin, so it checks as its pinned twin does, also after a root module changes.

#[test]
fn an_unpinned_package_root_checks_as_its_pinned_twin() {
    let project = scratch("unpinned");
    tree(&project, MAIN, &[("model", &[("model.pietto", MODEL)])]);
    let checked = |project: &Path| {
        let mut ast = Ast::new();
        let result = check(&mut ast, project, ProjectAdmission::PackageRoot);
        assert!(result.ok(), "{:?} {:?}", result.errors, result.diagnostics);
        let (diagnostics, ok, _) = check_project_semantics(&mut ast, &result);
        assert!(ok && diagnostics.is_empty(), "{diagnostics:?}");
        let inputs = result.inputs.iter().map(|i| i.path.as_str().unwrap());
        inputs.map(str::to_owned).collect::<Vec<_>>()
    };
    let pinned = checked(&project);
    let config = std::fs::read_to_string(project.join("pietto.toml")).unwrap();
    let unpinned: String = (config.lines())
        .filter(|line| !line.starts_with("sha256 = "))
        .map(|line| format!("{line}\n"))
        .collect();
    assert_ne!(unpinned, config);
    std::fs::write(project.join("pietto.toml"), unpinned).unwrap();
    assert_eq!(checked(&project), pinned);
    std::fs::write(project.join("main.pietto"), [MAIN, b"\n"].concat()).unwrap();
    assert_eq!(checked(&project), pinned);
}

// `collect` and `unnest` in package modules (PC2 S4): a root or dependency module checks them,
// and lists their columns, as an explicit module of the schema-2 twin does.

/// The model's source of orders.
const ORDERS: &str = "shape Order:\n    id: Int\n    customer_id: Int\n\n\
source orders: Order = postgres.table(\"orders\")\n\nexport (\n    shape Order,\n    source orders,\n)\n";

/// The language page's `collect` and `unnest` example over `orders`, imported from `target`.
fn nested(target: &str) -> String {
    format!(
        "from \"{target}\" import (\n    source orders,\n)\n\n\
         query customers_with_orders:\n    let recent:\n        from orders\n        select:\n            \
         id\n        order by id\n    from orders\n    select:\n        customer_id\n        \
         recent_orders = collect recent\n\n\
         query expanded:\n    from customers_with_orders\n    \
         let o = unnest(customers_with_orders.recent_orders)\n    cross join o\n    select:\n        \
         customer_id\n"
    )
}

/// Every diagnostic of `project`'s check, the semantic pass's after the parse-only check's.
fn checked(project: &Path) -> Vec<(String, String, i64, i64)> {
    let mut ast = Ast::new();
    let result = check(&mut ast, project, ProjectAdmission::PackageRoot);
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    let mut reported = located(&result);
    if result.ok() {
        let (diagnostics, _, _) = check_project_semantics(&mut ast, &result);
        reported.extend(diagnostics.iter().map(|d| {
            let path = d.location.path.as_ref().and_then(PyStr::as_str);
            (
                d.code.clone(),
                path.unwrap_or_default().to_owned(),
                d.location.line,
                d.location.column,
            )
        }));
    }
    reported
}

#[test]
fn collect_and_unnest_in_root_and_dependency_modules_check_as_in_schema_2() {
    let root = nested("package:example/model/orders.pietto");
    let dependency = nested("orders.pietto");
    // The same dependency module with a collected let that has no `order by`: PIE-S2804 there.
    let unordered = dependency.replace("        order by id\n", "");
    let collection = r#"{"name":"recent_orders","nullability":"non_null","type":{"element":[{"name":"id","nullability":"non_null","type":{"kind":"builtin","name":"Int"}}],"kind":"collection","name":null}}"#;
    for (name, module, expected) in [
        ("nested", &dependency, vec![]),
        (
            "unordered",
            &unordered,
            vec![(
                "PIE-S2804".to_owned(),
                "deps/model/nested.pietto".to_owned(),
                13,
                25,
            )],
        ),
    ] {
        let model: &[(&str, &str)] = &[("orders.pietto", ORDERS), ("nested.pietto", module)];
        let project = scratch(&format!("collect-{name}"));
        let assets: Vec<(&str, &[u8])> = model.iter().map(|(a, t)| (*a, t.as_bytes())).collect();
        tree(&project, root.as_bytes(), &[("model", &assets)]);
        let schema2 = scratch(&format!("collect-{name}-twin"));
        twin(&schema2, &root, model);
        let reported = checked(&project);
        assert_eq!(reported, expected, "{name}");
        assert_eq!(checked(&schema2), reported, "{name}");
        if !expected.is_empty() {
            continue;
        }
        // The root's queries list their columns, the collection column too, as in the twin.
        let listed = build_project_relation_columns(&project, &[]);
        let text = listing(&listed);
        assert!(listed.exit_code == 0 && text.contains(collection), "{text}");
        let all = build_project_relation_columns(&schema2, &[]);
        let (twin_root, _): (Vec<_>, Vec<_>) = (all.relations.iter().flatten().cloned())
            .partition(|r| r.module.as_str() == Some("main.pietto"));
        assert_eq!(listed.relations.as_ref(), Some(&twin_root));
        assert_eq!(twin_root.len(), 2);
    }
}

// PC2 S1 (D6): `fmt --project` on a schema-4 root reads the root package's own modules only, in K
// order, from the bytes the front half verified; a refused front half reads nothing.

use pietto_project::_project::check::{DirectoryIdentities, read_explicit_module_sources};
use pietto_project_core::py::ProjectTrustedSourceSnapshotOrDiagnostic as FmtSource;

#[test]
fn fmt_reads_only_the_root_packages_modules_of_a_package_root() {
    let other: &[u8] = b"shape Other:\n    id: Int\n";
    for mount in [".", "pkg"] {
        let project = scratch(&format!("fmt-{}", mount.replace('.', "dot")));
        let dependency = package(
            &project,
            "deps/model",
            "model",
            &[("model.pietto", MODEL)],
            &[],
        );
        let authored = if mount == "." {
            "deps/model"
        } else {
            "../deps/model"
        };
        let declared = [("model", dependency.as_str(), authored)];
        // Not in K order: with the root at ".", the dependency's K sorts between the root's two.
        let pin_root = |main: &[u8]| {
            let assets = [("main.pietto", main), ("a/b.pietto", other)];
            let pin = package(&project, mount, "root", &assets, &declared);
            activate(&project, mount, &pin);
        };
        pin_root(MAIN);
        let key = |path: &str| {
            if mount == "." {
                path.to_owned()
            } else {
                format!("{mount}/{path}")
            }
        };
        let read = || {
            let mut identities = DirectoryIdentities::new();
            let root = pietto_package::py::StrOrPath::Path(project.clone());
            let (errors, sources) =
                read_explicit_module_sources(&root, "fmt --project", Some(&mut identities), 995);
            let sources: Vec<(String, String)> = sources
                .iter()
                .map(|(entry, source)| {
                    let FmtSource::ProjectTrustedSourceSnapshot(snapshot) = source else {
                        panic!("a package module is never a PIE-P1006 diagnostic")
                    };
                    assert!(std::sync::Arc::ptr_eq(entry, &snapshot.selected_input));
                    (
                        entry.identity.path.as_str().unwrap().to_owned(),
                        snapshot.source_text.clone(),
                    )
                })
                .collect();
            let parents: Vec<PathBuf> = identities
                .keys()
                .map(|parent| parent.strip_prefix(&project).unwrap().to_path_buf())
                .collect();
            (errors, sources, parents)
        };
        let checked = || {
            check(&mut Ast::new(), &project, ProjectAdmission::PackageRoot)
                .errors
                .clone()
        };

        let (errors, sources, parents) = read();
        assert!(errors.is_empty(), "{mount}: {errors:?}");
        let text = |bytes: &[u8]| String::from_utf8(bytes.to_vec()).unwrap();
        assert_eq!(
            sources,
            [
                (key("a/b.pietto"), text(other)),
                (key("main.pietto"), text(MAIN))
            ],
            "{mount}"
        );
        let root = PathBuf::from(if mount == "." { "" } else { mount });
        assert_eq!(parents, [root.join("a"), root], "{mount}");

        // A stale dependency pin, then a stale root pin: the front half's errors, as check reports
        // them, and nothing read.
        for (stale, edited) in [
            ("deps/model/model.pietto", MODEL),
            (&*key("main.pietto"), MAIN),
        ] {
            std::fs::write(project.join(stale), [edited, b"\n"].concat()).unwrap();
            let (errors, sources, parents) = read();
            assert!(
                !errors.is_empty() && errors == checked(),
                "{mount} {stale}: {errors:?}"
            );
            assert!(sources.is_empty() && parents.is_empty(), "{mount} {stale}");
            std::fs::write(project.join(stale), edited).unwrap();
        }
        assert!(checked().is_empty(), "{mount}");

        // A root module over the size limit: the loader's error, not PIE-P1006.
        pin_root(&vec![b'#'; 1_048_577]);
        let (errors, sources, _) = read();
        let found: Vec<_> = (errors.iter())
            .map(|e| {
                (
                    e.kind,
                    e.message.as_str(),
                    e.path.as_ref().and_then(PyStr::as_str),
                )
            })
            .collect();
        let main = key("main.pietto");
        assert_eq!(
            found,
            [(
                ProjectDiscoveryErrorKind::SourceRead,
                "Package asset exceeds the maximum supported size of 1048576 bytes.",
                Some(main.as_str()),
            )],
            "{mount}"
        );
        assert!(errors == checked() && sources.is_empty(), "{mount}");
        pin_root(MAIN);

        // Schema 3 keeps its refusal and hint.
        let config = std::fs::read_to_string(project.join("pietto.toml")).unwrap();
        let schema_3 = config.replace("schema_version = 4", "schema_version = 3");
        std::fs::write(
            project.join("pietto.toml"),
            schema_3.replace("[capability_environment]\n", ""),
        )
        .unwrap();
        let (errors, sources, parents) = read();
        let found: Vec<_> = (errors.iter())
            .map(|e| {
                (
                    e.kind,
                    e.message.as_str(),
                    e.path.as_ref().and_then(PyStr::as_str),
                )
            })
            .collect();
        assert_eq!(
            found,
            [(
                ProjectDiscoveryErrorKind::ConfigSchema,
                "fmt --project needs schema_version = 2 (explicit modules); this project uses \
                 schema_version 3. Format each package module with pietto fmt FILE.",
                Some("pietto.toml"),
            )],
            "{mount}"
        );
        assert!(sources.is_empty() && parents.is_empty(), "{mount}");
    }
}

// PC2 S3: the editor checks a schema-4 root as `check --project` does, as its package tree, past
// each stop in at most `_PARTIAL_PASSES` passes. D7: an unsaved buffer stands in for a root
// package's module only, after the front half verified the disk bytes.

use indexmap::IndexMap;
use pietto_project::_project::check::{
    ProjectEditorDiagnostics, check_project_editor_diagnostics, selected_project_paths,
};
use std::sync::Arc;

fn editor(project: &Path, overlays: &[(&str, &str)]) -> Arc<ProjectEditorDiagnostics> {
    let overlays: IndexMap<PyStr, String> = (overlays.iter())
        .map(|(path, text)| (PyStr::from(*path), (*text).to_owned()))
        .collect();
    check_project_editor_diagnostics(&StrOrPath::Path(project.to_path_buf()), &overlays)
}

/// `tree`, with the root package's modules `assets` and one dependency `model`.
fn rooted(project: &Path, assets: Assets, model: Assets) {
    let pin = package(project, "deps/model", "model", model, &[]);
    let root = package(
        project,
        ".",
        "root",
        assets,
        &[("model", &pin, "deps/model")],
    );
    activate(project, ".", &root);
}

fn at(path: &Option<PyStr>) -> &str {
    path.as_ref().and_then(PyStr::as_str).unwrap_or_default()
}

const NOPE: &str = "from \"package:example/model/model.pietto\" import (\n    source rows,\n)\n\n\
query ids:\n    from rows\n    select:\n        nope\n";
const BROKEN: &str = "shape Row:\n    id Int\n";

#[test]
fn an_editor_check_of_a_package_root_overlays_root_modules_only() {
    let project = scratch("editor-overlays");
    tree(&project, MAIN, &[("model", &[("model.pietto", MODEL)])]);
    let disk = editor(&project, &[]);
    let keys = ["deps/model/model.pietto", "main.pietto"].map(PyStr::from);
    assert_eq!(disk.report.paths, keys);
    assert!(disk.report.errors.is_empty() && disk.report.diagnostics.is_empty());
    assert_eq!(disk.facts.keys().cloned().collect::<Vec<_>>(), keys);
    // An unsaved root buffer is checked in place of the file.
    let root = editor(&project, &[("main.pietto", NOPE)]);
    let found: Vec<&str> = (root.report.diagnostics.iter())
        .map(|d| at(&d.location.path))
        .collect();
    assert!(!found.is_empty() && found.iter().all(|path| *path == "main.pietto"));
    assert_eq!(root.report.texts[&PyStr::from("main.pietto")], NOPE);
    // An unsaved dependency buffer is not: its module is read from the verified bytes.
    let broken = [("deps/model/model.pietto", BROKEN)];
    assert_eq!(editor(&project, &broken), disk);
    let both = editor(&project, &[("main.pietto", NOPE), broken[0]]);
    assert_eq!(both, root);
    let model = String::from_utf8(MODEL.to_vec()).unwrap();
    assert_eq!(
        both.report.texts[&PyStr::from("deps/model/model.pietto")],
        model
    );
}

/// pietto-cli-core's partial-check case "def import": a module per stage that stops a pass.
const MODELS: &str = "shape User:\n    id: UUID\n    email: Text | None\n\n\
source users: User = postgres.table(\"public.users\")\n\n\
def pos(x: Int) -> Bool:\n    return x > 0\n\n\
export (\n    shape User,\n    source users,\n    def pos,\n)\n";
const USES: &str = "from \"models.pietto\" import (\n    source users,\n)\n\n";

fn stages() -> Vec<(&'static str, String)> {
    let plain = |name: &str| format!("table {name}:\n    from users\n    select:\n        id\n");
    let bad_import = |item: &str, name: &str| {
        let head = "from \"models.pietto\" import (\n    source users,\n";
        format!("{head}    {item},\n)\n\n{}", plain(name))
    };
    vec![
        ("models.pietto", MODELS.to_owned()),
        (
            "a.pietto",
            format!(
                "{USES}table active:\n    from users\n    where nope is None\n    select:\n        id\n"
            ),
        ),
        ("b.pietto", bad_import("def nope", "b_rows")),
        (
            "c.pietto",
            "table broken:\n    from users\n    select\n        id\n".to_owned(),
        ),
        (
            "d.pietto",
            format!(
                "{USES}query emails:\n    from users\n    let n = 1\n    let n = 2\n    select:\n        email\n"
            ),
        ),
        (
            "e.pietto",
            format!(
                "{USES}query lagged(p: Int):\n    from users\n    let held = p + 1\n    select:\n        n = lag(id, 1) window(order by held)\n"
            ),
        ),
        ("g.pietto", bad_import("shape Nope", "g_rows")),
    ]
}

#[test]
fn an_editor_check_of_a_package_root_leaves_out_a_failed_module_and_its_importers() {
    // A dependency module that does not parse, a module of its package that imports it under
    // the mount `deps/model`, and a root module that imports that one through `package:`: both
    // importers are left out and say why at their imports; a root module that imports neither is
    // checked past the stop, with its facts.
    let project = scratch("editor-partial");
    let shop = "from \"types.pietto\" import (\n    shape Row,\n)\n\n\
                source rows: Row = postgres.table(\"rows\")\n\nexport (\n    source rows,\n)\n";
    let main = String::from_utf8(MAIN.to_vec()).unwrap();
    let main = main.replace("model/model.pietto", "model/shop.pietto");
    let own = "shape Item:\n    id: Int\n\nsource items: Item = postgres.table(\"items\")\n\n\
               query item_ids:\n    from items\n    select:\n        id\n";
    rooted(
        &project,
        &[
            ("main.pietto", main.as_bytes()),
            ("own.pietto", own.as_bytes()),
        ],
        &[
            ("shop.pietto", shop.as_bytes()),
            ("types.pietto", BROKEN.as_bytes()),
        ],
    );
    let checked = editor(&project, &[]);
    let report = &checked.report;
    let keys = [
        "deps/model/shop.pietto",
        "deps/model/types.pietto",
        "main.pietto",
        "own.pietto",
    ];
    assert_eq!(report.paths, keys.map(PyStr::from));
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    let erring: BTreeSet<&str> = (report.diagnostics.iter())
        .map(|d| at(&d.location.path))
        .collect();
    assert_eq!(erring, BTreeSet::from(["deps/model/types.pietto"]));
    let message = "Not checked: this module imports deps/model/types.pietto, which has errors.";
    let not_checked: Vec<(&str, i64, i64, &str)> = (report.not_checked.iter())
        .map(|(location, text)| {
            let text = text.as_str().unwrap();
            (at(&location.path), location.line, location.column, text)
        })
        .collect();
    assert_eq!(
        not_checked,
        [
            ("deps/model/shop.pietto", 1, 6, message),
            ("main.pietto", 1, 6, message)
        ]
    );
    let facts: Vec<&str> = checked.facts.keys().map(|k| k.as_str().unwrap()).collect();
    assert_eq!(facts, ["own.pietto"]);

    // The same modules as the root package's own at "." report as their schema-2 twin, whose
    // passes stop at most `_PARTIAL_PASSES` times (five here: pietto-cli-core pins them).
    let (tree_root, twin) = (scratch("editor-stages"), scratch("editor-stages-twin"));
    let modules = stages();
    let assets: Vec<(&str, &[u8])> = (modules.iter())
        .map(|(path, text)| (*path, text.as_bytes()))
        .collect();
    let pin = package(&tree_root, ".", "root", &assets, &[]);
    activate(&tree_root, ".", &pin);
    for (path, text) in &modules {
        std::fs::write(twin.join(path), text).unwrap();
    }
    let config = "schema_version = 2\n\n[sources]\ninclude = [\"*.pietto\"]\n";
    std::fs::write(twin.join("pietto.toml"), config).unwrap();
    let staged = editor(&tree_root, &[]);
    let mut bare = staged.as_ref().clone();
    for facts in bare.facts.values_mut() {
        // Only a source field's identity names the package.
        let facts = Arc::make_mut(facts);
        let fields = facts.fields.iter_mut().flat_map(|item| &mut item.fields);
        for field in fields.chain(facts.readers.iter_mut().map(|item| &mut item.field)) {
            assert!(Arc::make_mut(field).place.package.take().is_some());
        }
    }
    assert_eq!(bare, *editor(&twin, &[]));
    let codes: BTreeSet<(&str, &str)> = (staged.report.diagnostics.iter())
        .map(|d| (at(&d.location.path), d.code.as_str()))
        .collect();
    assert!(codes.contains(&("g.pietto", "PIE-S2705")), "{codes:?}");
}

#[test]
fn a_changed_pin_refuses_the_whole_tree_in_the_editor() {
    // The front half refuses the disk bytes before any overlay is read: the editor shows the
    // errors check --project shows, selects nothing, and never writes a pin.
    let refused = |project: &Path| {
        let checked = check(&mut Ast::new(), project, ProjectAdmission::PackageRoot);
        let config = std::fs::read(project.join("pietto.toml")).unwrap();
        let shown = editor(project, &[]);
        let unsaved = [("main.pietto", NOPE), ("deps/model/model.pietto", BROKEN)];
        assert_eq!(editor(project, &unsaved), shown);
        assert_eq!(std::fs::read(project.join("pietto.toml")).unwrap(), config);
        let root = pietto_package::py::StrOrPath::Path(project.to_path_buf());
        assert!(selected_project_paths(&root, 900).is_empty());
        let report = &shown.report;
        assert!(report.paths.is_empty() && report.diagnostics.is_empty());
        assert!(report.not_checked.is_empty() && shown.facts.is_empty());
        assert_eq!(report.errors, checked.errors);
        let errors = report.errors.iter().map(|e| {
            let path = at(&e.path).to_owned();
            (e.kind, path, e.message.clone())
        });
        errors.collect::<Vec<_>>()
    };
    let saved = [MAIN, b"\n"].concat();
    // A dependency module saved after pinning: the stale pin at the dependency's manifest.
    let dependency = scratch("editor-stale-dependency");
    tree(&dependency, MAIN, &[("model", &[("model.pietto", MODEL)])]);
    std::fs::write(dependency.join("deps/model/model.pietto"), BROKEN).unwrap();
    let errors = refused(&dependency);
    let [(kind, path, message)] = &errors[..] else {
        panic!("{errors:?}")
    };
    assert_eq!(
        (*kind, path.as_str()),
        (
            ProjectDiscoveryErrorKind::ProjectResource,
            "deps/model/pietto-package.toml"
        )
    );
    assert!(
        message.contains("Package content digest does not match the sha256 pinned by")
            && !message.contains("found"),
        "{message}"
    );
    // A root module saved under a root pin (O2): the stale root pin, with the digest found.
    let pinned = scratch("editor-stale-root");
    tree(&pinned, MAIN, &[("model", &[("model.pietto", MODEL)])]);
    std::fs::write(pinned.join("main.pietto"), &saved).unwrap();
    let manifest = std::fs::read(pinned.join("pietto-package.toml")).unwrap();
    let found = _compute_package_content_sha256(&manifest, &[("main.pietto", saved.as_slice())]);
    let text =
        format!("Package content digest does not match the declared root sha256 (found {found}).");
    let root_errors = refused(&pinned);
    assert_eq!(
        root_errors,
        [(
            ProjectDiscoveryErrorKind::ProjectResource,
            "pietto-package.toml".to_owned(),
            text
        )]
    );
    // Without a root pin (O2) the saved root module is checked: the editor never re-pins.
    let unpinned = scratch("editor-unpinned-root");
    tree(&unpinned, MAIN, &[("model", &[("model.pietto", MODEL)])]);
    let config = std::fs::read_to_string(unpinned.join("pietto.toml")).unwrap();
    let config: String = (config.lines())
        .filter(|line| !line.starts_with("sha256 = "))
        .map(|line| format!("{line}\n"))
        .collect();
    std::fs::write(unpinned.join("pietto.toml"), &config).unwrap();
    std::fs::write(unpinned.join("main.pietto"), &saved).unwrap();
    let shown = editor(&unpinned, &[]);
    assert!(shown.report.errors.is_empty() && shown.report.diagnostics.is_empty());
    let saved = String::from_utf8(saved).unwrap();
    assert_eq!(shown.report.texts[&PyStr::from("main.pietto")], saved);
    assert_eq!(
        std::fs::read_to_string(unpinned.join("pietto.toml")).unwrap(),
        config
    );
}

#[test]
fn selected_project_paths_lists_every_module_of_a_package_tree_at_k() {
    let project = scratch("editor-paths");
    let extra: &[u8] = b"shape Extra:\n    id: Int\n";
    rooted(
        &project,
        &[("main.pietto", MAIN), ("sub/extra.pietto", extra)],
        &[("model.pietto", MODEL), ("more/types.pietto", extra)],
    );
    let root = pietto_package::py::StrOrPath::Path(project.clone());
    let listed = selected_project_paths(&root, 900);
    let keys = [
        "deps/model/model.pietto",
        "deps/model/more/types.pietto",
        "main.pietto",
        "sub/extra.pietto",
    ];
    assert_eq!(listed, keys.map(PyStr::from));
    // The paths check --project reads and the editor reports, in that order.
    let checked = check(&mut Ast::new(), &project, ProjectAdmission::PackageRoot);
    let inputs: Vec<PyStr> = checked.inputs.iter().map(|i| i.path.clone()).collect();
    assert_eq!(inputs, listed);
    assert_eq!(editor(&project, &[]).report.paths, listed);
}
