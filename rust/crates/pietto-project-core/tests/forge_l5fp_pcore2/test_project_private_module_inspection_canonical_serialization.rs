//! `tests/test_project_private_module_inspection_canonical_serialization.py`: the private module
//! inspection sidecar, its ten shared roots, its derived products and its carriers.

use std::sync::Arc;

use pietto_project_core::_project::model::{ProjectResolvedTypeKind, ProjectSemanticResult};
use pietto_project_core::_project::module_carrier::{ProjectLogicalModule, ProjectModuleIdentity};
use pietto_project_core::_project::module_graph::_build_project_module_graph;
use pietto_project_core::_project::module_inspection::{
    _build_project_module_inspection_fact_set, _derive_inspection, _serialize_inspection,
    ProjectInspectionDeclaration, ProjectInspectionModuleCycle, ProjectModuleInspection,
    ProjectModuleInspectionFactSet, ProjectModuleInspectionRecord,
};
use pietto_project_core::_project::module_package_neutral_identity::ProjectLayeredLoaderReadiness;
use pyvalue::PyStr;

use crate::forge::{Project, py_panic};

const SHAPE_PREFIX: &str = "shape Row:\n    id: Int\n    amount: Int\n    category: Text | None\nsource rows: Row = postgres.table(\"rows\")\n";

/// `_configured_project` + `_semantic_project` (`include = ["**/*.pietto"]`).
fn semantic_project(
    name: &str,
    sources: &[(&str, String)],
    schema_version: u32,
) -> Arc<ProjectSemanticResult> {
    let config =
        format!("schema_version = {schema_version}\n\n[sources]\ninclude = [\"**/*.pietto\"]\n");
    let mut files: Vec<(&str, &str)> = vec![("pietto.toml", config.as_str())];
    files.extend(sources.iter().map(|(path, text)| (*path, text.as_str())));
    Project::new(name, &files).semantic().1
}

fn facade_sources() -> Vec<(&'static str, String)> {
    vec![
        ("base.pietto", format!("{SHAPE_PREFIX}export shape Row, source rows\n")),
        (
            "main.pietto",
            "from \"base.pietto\" import (\n    shape Row,\n    source rows as r,\n)\nquery result:\n    from r\n    select:\n        id\n        amount\n".to_owned(),
        ),
    ]
}

fn blocked_importer_sources() -> Vec<(&'static str, String)> {
    vec![
        ("a.pietto", "from \"b.pietto\" import table Public as Local\nquery result:\n    from Local\n    select:\n        id\n".to_owned()),
        ("b.pietto", "from \"c.pietto\" import table projected as Public\nfrom \"d.pietto\" import query D\nexport table Public\n".to_owned()),
        ("c.pietto", format!("{SHAPE_PREFIX}table projected:\n    from rows\n    select:\n        id\nexport table projected\n")),
        ("d.pietto", "query D:\n    from missing\n    select:\n        id\nexport query D\nfrom \"b.pietto\" import table Public\n".to_owned()),
    ]
}

fn inspection(semantic: &ProjectSemanticResult) -> Arc<ProjectModuleInspectionFactSet> {
    semantic
        .module_inspection_facts
        .clone()
        .expect("the inspection sidecar")
}

fn identity(path: &str) -> ProjectModuleIdentity {
    ProjectModuleIdentity::new(&PyStr::from(path)).expect("a module path")
}

fn record(semantic: &ProjectSemanticResult, path: &str) -> Arc<ProjectModuleInspectionRecord> {
    let matches = inspection(semantic).find_module(&identity(path));
    assert_eq!(matches.len(), 1);
    matches[0].clone()
}

fn declaration(
    semantic: &ProjectSemanticResult,
    path: &str,
    name: &str,
) -> Arc<ProjectInspectionDeclaration> {
    let record = record(semantic, path);
    let matches: Vec<_> = (record.declarations.iter())
        .filter(|declaration| declaration.identity.declared_name == name)
        .cloned()
        .collect();
    assert_eq!(matches.len(), 1);
    matches[0].clone()
}

/// `_inspection_roots(result)`: the ten roots, overridable field by field.
#[derive(Clone)]
struct Roots {
    modules: Vec<Arc<ProjectLogicalModule>>,
    catalogs: Arc<pietto_project_core::_project::module_catalog::ProjectModuleCatalogSet>,
    exports: Arc<pietto_project_core::_project::module_exports::ProjectModuleExportSurfaceSet>,
    bindings: Arc<pietto_project_core::_project::module_bindings::ProjectModuleBindingEnvironmentSet>,
    graph: Arc<pietto_project_core::_project::module_graph::ProjectModuleGraph>,
    type_source_resolutions: Arc<pietto_project_core::_project::module_resolution::ProjectTypeSourceResolutionSet>,
    relation_resolutions: Arc<pietto_project_core::_project::module_relation_resolution::ProjectModuleRelationResolutionSet>,
    attribution: Arc<pietto_project_core::_project::module_attribution::ProjectModuleAttributionFactSet>,
    semantic: Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleSemanticFactSet>,
    package_identity: Arc<pietto_project_core::_project::module_package_neutral_identity::ProjectModulePackageNeutralIdentityFactSet>,
}

impl Roots {
    fn of(result: &ProjectSemanticResult) -> Self {
        Self {
            modules: result.modules.clone(),
            catalogs: result.module_catalogs.clone().unwrap(),
            exports: result.module_exports.clone().unwrap(),
            bindings: result.module_bindings.clone().unwrap(),
            graph: result.module_graph.clone().unwrap(),
            type_source_resolutions: result.module_type_source_resolutions.clone().unwrap(),
            relation_resolutions: result.module_relation_resolutions.clone().unwrap(),
            attribution: result.module_attribution_facts.clone().unwrap(),
            semantic: result.module_semantic_facts.clone().unwrap(),
            package_identity: result.module_package_identity_facts.clone().unwrap(),
        }
    }
    /// `_build_inspection(result, **overrides)`.
    fn build(&self) -> Result<Arc<ProjectModuleInspectionFactSet>, pyvalue::PyError> {
        py_panic(|| {
            _build_project_module_inspection_fact_set(
                &self.modules,
                &self.catalogs,
                &self.exports,
                &self.bindings,
                &self.graph,
                &self.type_source_resolutions,
                &self.relation_resolutions,
                &self.attribution,
                &self.semantic,
                &self.package_identity,
            )
        })
    }
    /// `_derive_inspection(*_inspection_roots(result, **overrides))`.
    fn derive(&self) -> Result<Arc<ProjectModuleInspection>, pyvalue::PyError> {
        py_panic(|| {
            _derive_inspection(
                &self.modules,
                &self.exports,
                &self.bindings,
                &self.graph,
                &self.type_source_resolutions,
                &self.relation_resolutions,
                &self.attribution,
                &self.semantic,
                &self.package_identity,
            )
        })
    }
}

/// tests/test_project_private_module_inspection_canonical_serialization.py::test_schema_v1_has_no_inspection_sidecar_and_public_bytes_remain_exact
///
/// `object()` as the sidecar is type-enforced; the forged value here is a real schema 2 inspection
/// fact set. The public JSON bytes are the schema 1 cells of the CLI corpus (`golden-0.2.3`).
#[test]
fn test_schema_v1_has_no_inspection_sidecar_and_public_bytes_remain_exact() {
    let legacy = semantic_project("schema_v1", &[("main.pietto", SHAPE_PREFIX.to_owned())], 1);
    assert!(legacy.module_inspection_facts.is_none());
    assert!(legacy.model.is_some());
    let other = inspection(&semantic_project(
        "schema_v2",
        &[("main.pietto", SHAPE_PREFIX.to_owned())],
        2,
    ));
    assert_py_err!(
        replace!(&*legacy; module_inspection_facts = Some(other)),
        ValueError,
        "forbid module sidecars"
    );
}

/// tests/test_project_private_module_inspection_canonical_serialization.py::test_shared_root_predicate_rejects_coordinated_mixed_slice_roots
#[test]
fn test_shared_root_predicate_rejects_coordinated_mixed_slice_roots() {
    let semantic = semantic_project("mixed_one", &facade_sources(), 2);
    let foreign = semantic_project("mixed_two", &facade_sources(), 2);
    let (local, other) = (Roots::of(&semantic), Roots::of(&foreign));

    let mut roots = local.clone();
    roots.attribution = other.attribution.clone();
    roots.semantic = other.semantic.clone();
    assert_py_err!(roots.build(), ValueError, "exact Slice 13 module, catalog");

    let mut roots = local.clone();
    roots.modules = other.modules.clone();
    roots.catalogs = other.catalogs.clone();
    roots.attribution = other.attribution.clone();
    roots.semantic = other.semantic.clone();
    roots.package_identity = other.package_identity.clone();
    assert_py_err!(roots.build(), ValueError, "exact Slice 11 roots");

    let mut roots = other.clone();
    roots.semantic = local.semantic.clone();
    assert_py_err!(roots.build(), ValueError, "exact Slice 13 module, catalog");

    let every_foreign = other.build().expect("every foreign root");
    assert!(
        every_foreign
            .authority
            .modules
            .iter()
            .zip(&foreign.modules)
            .all(|(a, b)| Arc::ptr_eq(a, b))
    );
    assert_eq!(
        every_foreign.canonical_bytes(),
        inspection(&semantic).canonical_bytes()
    );
    assert_py_err!(
        replace!(&*semantic; module_inspection_facts = Some(every_foreign.clone())),
        ValueError,
        "exact ten sidecar roots"
    );
    let accepted = replace!(&*foreign; module_inspection_facts = Some(every_foreign.clone()))
        .expect("its own roots");
    assert!(Arc::ptr_eq(
        accepted.module_inspection_facts.as_ref().unwrap(),
        &every_foreign
    ));
}

/// tests/test_project_private_module_inspection_canonical_serialization.py::test_inspection_authority_derives_products_and_rejects_grafted_projections
///
/// `authority=None` and the authority's `init=False` products are type-enforced: the fact set's
/// `authority` is an `Arc`, and the products are fields the builder alone fills.
#[test]
fn test_inspection_authority_derives_products_and_rejects_grafted_projections() {
    let facts = inspection(&semantic_project("authority_one", &facade_sources(), 2));
    let foreign_facts = inspection(&semantic_project("authority_two", &facade_sources(), 2));
    assert!(facts.inspection == foreign_facts.inspection);
    assert!(!Arc::ptr_eq(&facts.inspection, &foreign_facts.inspection));
    assert_eq!(facts.canonical_bytes(), foreign_facts.canonical_bytes());
    assert_py_err!(
        replace!(&*facts; inspection = foreign_facts.inspection.clone()),
        ValueError,
        "exact derived projection"
    );
    assert_py_err!(
        replace!(&*facts; canonical_bytes = Arc::new((*facts.canonical_bytes).clone())),
        ValueError,
        "exact derived canonical bytes"
    );
}

/// tests/test_project_private_module_inspection_canonical_serialization.py::test_inspection_indexes_are_derived_and_return_complete_buckets
///
/// The `TypeError` lookups by a bare string are type-enforced (`find_module(&ProjectModuleIdentity)`,
/// `find_declaration(&ProjectNominalDeclarationIdentity)`).
#[test]
fn test_inspection_indexes_are_derived_and_return_complete_buckets() {
    let semantic = semantic_project(
        "indexes",
        &[
            ("a.pietto", SHAPE_PREFIX.to_owned()),
            ("b.pietto", SHAPE_PREFIX.to_owned()),
        ],
        2,
    );
    let facts = inspection(&semantic);
    assert_eq!(facts.find_module(&identity("a.pietto")).len(), 1);
    assert!(facts.find_module(&identity("missing.pietto")).is_empty());
    let declaration = declaration(&semantic, "a.pietto", "Row");
    let found = facts.find_declaration(&declaration.identity);
    assert!(found.len() == 1 && Arc::ptr_eq(&found[0], &declaration));
    let other = self::declaration(&semantic, "b.pietto", "Row");
    let found = facts.find_declaration(&other.identity);
    assert!(found.len() == 1 && Arc::ptr_eq(&found[0], &other));
    assert!(declaration.identity != other.identity);
}

/// tests/test_project_private_module_inspection_canonical_serialization.py::test_an_inspected_type_resolution_never_names_a_nested_relation
#[test]
fn test_an_inspected_type_resolution_never_names_a_nested_relation() {
    let semantic = semantic_project("nested_kind", &facade_sources(), 2);
    let resolution = record(&semantic, "base.pietto").type_resolutions[0].clone();
    let nested = ProjectResolvedTypeKind::NestedRelation;
    assert_py_err!(
        replace!(&*resolution; direct_kind = nested),
        ValueError,
        "never names a nested type"
    );
    assert_py_err!(
        replace!(&*resolution; canonical_kind = nested),
        ValueError,
        "never names a nested type"
    );
}

/// tests/test_project_private_module_inspection_canonical_serialization.py::test_forged_canonical_payload_and_grafted_inspection_are_rejected
///
/// `format=None` is type-enforced: `ProjectInspectionFormat` has the one variant
/// `ModuleInspectionV1`.
#[test]
fn test_forged_canonical_payload_and_grafted_inspection_are_rejected() {
    let facts = inspection(&semantic_project("forged_one", &facade_sources(), 2));
    let foreign = inspection(&semantic_project("forged_two", &facade_sources(), 2));
    let forged = Arc::new(facts.canonical_bytes().clone().into());
    assert!(forged == facts.canonical_bytes && !Arc::ptr_eq(&forged, &facts.canonical_bytes));
    assert_py_err!(
        replace!(&*facts; canonical_bytes = forged),
        ValueError,
        "exact derived canonical bytes"
    );
    assert_py_err!(
        replace!(&*facts; canonical_bytes = foreign.canonical_bytes.clone()),
        ValueError,
        "exact derived canonical bytes"
    );
    assert_py_err!(
        replace!(&*facts; inspection = foreign.inspection.clone()),
        ValueError,
        "exact derived projection"
    );
    let projection = &facts.inspection;
    assert_py_err!(
        replace!(&*facts; inspection = Arc::new((**projection).clone())),
        ValueError,
        "exact derived projection"
    );
    assert_py_err!(
        replace!(&**projection; modules = crate::forge::reversed(&projection.modules)),
        ValueError,
        "selected-input order"
    );
}

/// tests/test_project_private_module_inspection_canonical_serialization.py::test_eleventh_sidecar_all_or_none_boundary_is_exact_and_fail_closed
///
/// `object()` as the inspection sidecar (`TypeError`) is type-enforced
/// (`Option<Arc<ProjectModuleInspectionFactSet>>`).
#[test]
fn test_eleventh_sidecar_all_or_none_boundary_is_exact_and_fail_closed() {
    let semantic = semantic_project("eleventh", &[("main.pietto", SHAPE_PREFIX.to_owned())], 2);
    let s = &*semantic;
    assert!(
        s.module_catalogs.is_some()
            && s.module_exports.is_some()
            && s.module_bindings.is_some()
            && s.module_graph.is_some()
            && s.module_diagnostic_facts.is_some()
            && s.module_type_source_resolutions.is_some()
            && s.module_relation_resolutions.is_some()
            && s.module_semantic_facts.is_some()
            && s.module_attribution_facts.is_some()
            && s.module_package_identity_facts.is_some()
            && s.module_inspection_facts.is_some()
            && s.nested_relation_facts.is_some()
    );
    let results = [
        replace!(s; module_catalogs = None).map(drop),
        replace!(s; module_exports = None).map(drop),
        replace!(s; module_bindings = None).map(drop),
        replace!(s; module_graph = None).map(drop),
        replace!(s; module_diagnostic_facts = None).map(drop),
        replace!(s; module_type_source_resolutions = None).map(drop),
        replace!(s; module_relation_resolutions = None).map(drop),
        replace!(s; module_semantic_facts = None).map(drop),
        replace!(s; module_attribution_facts = None).map(drop),
        replace!(s; module_package_identity_facts = None).map(drop),
        replace!(s; module_inspection_facts = None).map(drop),
        replace!(s; nested_relation_facts = None).map(drop),
    ];
    assert_eq!(results.len(), 12);
    for result in results {
        assert_py_err!(result, ValueError, "require all module sidecars");
    }
    let empty = replace!(s;
        module_catalogs = None, module_exports = None, module_bindings = None, module_graph = None,
        module_diagnostic_facts = None, module_type_source_resolutions = None,
        module_relation_resolutions = None, module_semantic_facts = None,
        module_attribution_facts = None, module_package_identity_facts = None,
        module_inspection_facts = None, nested_relation_facts = None, diagnostics = Vec::new())
    .expect("no sidecar at all");
    assert!(empty.module_inspection_facts.is_none());
}

/// tests/test_project_private_module_inspection_canonical_serialization.py::test_blocked_readiness_lists_its_component_once_and_counts_every_issue
///
/// The readiness facts and the own-component refusal; the canonical lines of the same records
/// are the CLI corpus's (`inspect` cells of `golden-0.2.3`).
#[test]
fn test_blocked_readiness_lists_its_component_once_and_counts_every_issue() {
    let semantic = semantic_project("blocked", &blocked_importer_sources(), 2);
    for path in ["b.pietto", "d.pietto"] {
        let record = record(&semantic, path);
        let cycles = &record.readiness.cycles;
        assert_eq!(cycles.len(), 3);
        assert_eq!(record.readiness.fact.blocking_issues.len(), 3);
        assert!(cycles.iter().all(|cycle| Arc::ptr_eq(cycle, &cycles[0])));
        let component = &record.graph.component_members;
        let with_cycles = |cycles: Vec<Arc<ProjectInspectionModuleCycle>>| {
            let mut readiness = (*record.readiness).clone();
            readiness.cycles = cycles;
            replace!(&*record; readiness = Arc::new(readiness))
        };
        let equal = ProjectInspectionModuleCycle::new(
            component
                .iter()
                .map(|member| Arc::new(identity(member.path.as_str().unwrap())))
                .collect(),
        );
        with_cycles(vec![equal.clone(), equal.clone(), equal]).expect("a value-equal component");
        for members in [
            vec![Arc::new(identity("a.pietto"))],
            vec![component[1].clone(), component[0].clone()],
            vec![
                Arc::new(identity("b.pietto")),
                Arc::new(identity("c.pietto")),
            ],
        ] {
            let foreign = ProjectInspectionModuleCycle::new(members);
            assert_py_err!(
                with_cycles(vec![cycles[0].clone(), cycles[0].clone(), foreign]),
                ValueError,
                "own graph component"
            );
        }
    }
    let importer = record(&semantic, "a.pietto");
    assert_eq!(
        importer.readiness.status,
        ProjectLayeredLoaderReadiness::Ready
    );
    assert!(importer.readiness.fact.blocking_issues.is_empty());
    assert!(importer.readiness.cycles.is_empty());
}

/// tests/test_project_private_module_inspection_canonical_serialization.py::test_readiness_cycles_over_another_component_object_are_copied_and_checked
#[test]
fn test_readiness_cycles_over_another_component_object_are_copied_and_checked() {
    let semantic = semantic_project("cyclic", &blocked_importer_sources(), 2);
    let roots = Roots::of(&semantic);
    let selected = semantic.selected_input_index.clone().expect("an index");
    let rebuilt = _build_project_module_graph(&selected, &semantic.modules, &roots.bindings)
        .expect("a graph");
    assert!(*rebuilt == *roots.graph);
    assert!(!Arc::ptr_eq(
        &rebuilt.components[0],
        &roots.graph.components[0]
    ));
    let mut over_rebuilt = roots.clone();
    over_rebuilt.graph = rebuilt;
    let derived = over_rebuilt.derive().expect("a value-equal graph");
    assert_eq!(
        _serialize_inspection(&derived),
        *inspection(&semantic).canonical_bytes()
    );
    for (ordinal, path) in [(1, "b.pietto"), (3, "d.pietto")] {
        let record = &derived.modules[ordinal];
        let cycles = &record.readiness.cycles;
        assert!(*cycles == self::record(&semantic, path).readiness.cycles);
        assert_eq!(cycles.len(), 3);
        assert!(!Arc::ptr_eq(&cycles[0], &cycles[1]) && !Arc::ptr_eq(&cycles[1], &cycles[2]));
    }
    let mut sources = blocked_importer_sources();
    sources[3].1 = sources[3]
        .1
        .replace("from \"b.pietto\" import table Public\n", "");
    let acyclic = semantic_project("acyclic", &sources, 2);
    let acyclic_graph = acyclic.module_graph.clone().expect("a graph");
    assert!(acyclic_graph.cycles.is_empty());
    let mut over_acyclic = roots;
    over_acyclic.graph = acyclic_graph;
    assert_py_err!(over_acyclic.derive(), ValueError, "own graph component");
}
