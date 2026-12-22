//! `tests/test_semantic_rust_ready_pure_boundaries_differential_vectors.py` (base `c32efdd`).

use std::sync::Arc;

use pietto_project_core::_project::module_inspection::{
    _ProjectModuleInspectionAuthority, _build_project_module_inspection_fact_set,
};

use crate::forge::{Project, py_panic};

const SHAPE_PREFIX: &str = "shape Row:\n    id: Int\n    amount: Int\n    category: Text | None\n\
                            source rows: Row = postgres.table(\"rows\")\n";

/// `_configured_project(root, sources, schema_version=version)`.
fn configured(name: &str, sources: &[(&str, &str)], schema_version: u8) -> Project {
    let config =
        format!("schema_version = {schema_version}\n\n[sources]\ninclude = [\"**/*.pietto\"]\n");
    let mut files = vec![("pietto.toml", config.as_str())];
    files.extend(sources);
    Project::new(name, &files)
}

/// `_facade_sources()`.
fn facade_sources() -> [(&'static str, String); 2] {
    [
        (
            "base.pietto",
            format!("{SHAPE_PREFIX}export shape Row, source rows\n"),
        ),
        (
            "main.pietto",
            "from \"base.pietto\" import (\n    shape Row,\n    source rows as r,\n)\n\
             query result:\n    from r\n    select:\n        id\n        amount\n"
                .to_owned(),
        ),
    ]
}

fn facade(name: &str) -> Project {
    let sources = facade_sources();
    let borrowed: Vec<(&str, &str)> = sources.iter().map(|(p, t)| (*p, t.as_str())).collect();
    configured(name, &borrowed, 2)
}

/// tests/test_semantic_rust_ready_pure_boundaries_differential_vectors.py::test_forged_payload_and_grafted_projection_remain_rejected
#[test]
fn test_forged_payload_and_grafted_projection_remain_rejected() {
    let (_stages, semantic) = facade("facade").semantic();
    let facts = semantic
        .module_inspection_facts
        .clone()
        .expect("inspection facts");
    let forged = Arc::new(facts.canonical_bytes().clone().into());
    assert_eq!(forged, facts.canonical_bytes);
    assert!(!Arc::ptr_eq(&forged, &facts.canonical_bytes));
    assert_py_err!(
        replace!(&*facts; canonical_bytes = forged),
        ValueError,
        "exact derived canonical bytes"
    );
    let (_other_stages, other) = facade("other").semantic();
    let other = other
        .module_inspection_facts
        .clone()
        .expect("inspection facts");
    assert_py_err!(
        replace!(&*facts; inspection = Arc::clone(&other.inspection)),
        ValueError,
        "exact derived projection"
    );
    replace!(&*facts;).expect("the derived fact set");
}

/// tests/test_semantic_rust_ready_pure_boundaries_differential_vectors.py::test_all_or_none_sidecar_boundary_and_schema_v1_remain_exact
#[test]
fn test_all_or_none_sidecar_boundary_and_schema_v1_remain_exact() {
    let (_stages, semantic) = facade("v2").semantic();
    let sidecars = [
        semantic.module_catalogs.is_some(),
        semantic.module_exports.is_some(),
        semantic.module_bindings.is_some(),
        semantic.module_graph.is_some(),
        semantic.module_diagnostic_facts.is_some(),
        semantic.module_type_source_resolutions.is_some(),
        semantic.module_relation_resolutions.is_some(),
        semantic.module_semantic_facts.is_some(),
        semantic.module_attribution_facts.is_some(),
        semantic.module_package_identity_facts.is_some(),
        semantic.module_inspection_facts.is_some(),
    ];
    assert_eq!(sidecars.len(), 11);
    assert!(sidecars.iter().all(|present| *present));
    assert!(semantic.model.is_none());
    assert_py_err!(
        replace!(&*semantic; module_inspection_facts = None),
        ValueError
    );

    let (_legacy_stages, legacy) = configured("v1", &[("main.pietto", SHAPE_PREFIX)], 1).semantic();
    assert!(legacy.module_inspection_facts.is_none());
    assert!(legacy.module_package_identity_facts.is_none());
    let legacy_parse = configured("v1_json", &[("main.pietto", SHAPE_PREFIX)], 1).parse();
    let document = pietto_project::_project::json_v2::project_check_result_to_json_dict(
        &legacy_parse.parsed,
        &[],
        &Default::default(),
    );
    let legacy_json = pietto_project::_project::json_v2::render_project_json_document(&document);
    for forbidden in ["inspection", "canonical_bytes", "pure", "vector"] {
        assert!(
            !legacy_json.contains(forbidden),
            "{forbidden}: {legacy_json}"
        );
    }
}

/// Replaces one root of the first authority with the second's.
type Graft = fn(&mut _ProjectModuleInspectionAuthority, &_ProjectModuleInspectionAuthority);

/// tests/test_semantic_rust_ready_pure_boundaries_differential_vectors.py::test_end_to_end_root_integrity_fails_closed_before_the_portable_boundary
///
/// Each of the ten roots taken from a value-equal foreign project, then the
/// modules reversed: the builder refuses (Python's `TypeError`/`ValueError`).
/// The exact roots, which Python does not rebuild here, build as a control.
#[test]
fn test_end_to_end_root_integrity_fails_closed_before_the_portable_boundary() {
    let (_stages, semantic) = facade("one").semantic();
    let (_foreign_stages, foreign) = facade("two").semantic();
    let authority = &semantic
        .module_inspection_facts
        .as_ref()
        .expect("inspection facts")
        .authority;
    let foreign = &foreign
        .module_inspection_facts
        .as_ref()
        .expect("inspection facts")
        .authority;
    let build = |roots: &_ProjectModuleInspectionAuthority| {
        py_panic(|| {
            _build_project_module_inspection_fact_set(
                &roots.modules,
                &roots.catalogs,
                &roots.exports,
                &roots.bindings,
                &roots.graph,
                &roots.type_source_resolutions,
                &roots.relation_resolutions,
                &roots.attribution,
                &roots.semantic,
                &roots.package_identity,
            )
        })
    };
    build(authority).expect("the exact roots");
    let grafts: [(&str, Graft); 10] = [
        ("modules", |a, f| a.modules = f.modules.clone()),
        ("catalogs", |a, f| a.catalogs = f.catalogs.clone()),
        ("exports", |a, f| a.exports = f.exports.clone()),
        ("bindings", |a, f| a.bindings = f.bindings.clone()),
        ("graph", |a, f| a.graph = f.graph.clone()),
        ("type_source_resolutions", |a, f| {
            a.type_source_resolutions = f.type_source_resolutions.clone()
        }),
        ("relation_resolutions", |a, f| {
            a.relation_resolutions = f.relation_resolutions.clone()
        }),
        ("attribution", |a, f| a.attribution = f.attribution.clone()),
        ("semantic", |a, f| a.semantic = f.semantic.clone()),
        ("package_identity", |a, f| {
            a.package_identity = f.package_identity.clone()
        }),
    ];
    for (field, graft) in grafts {
        let mut roots = (**authority).clone();
        graft(&mut roots, foreign);
        let error = build(&roots)
            .err()
            .unwrap_or_else(|| panic!("{field} accepted"));
        assert!(
            matches!(
                error.kind,
                pyvalue::PyErrorKind::TypeError | pyvalue::PyErrorKind::ValueError
            ),
            "{field}: {error:?}"
        );
    }
    let mut reversed = (**authority).clone();
    reversed.modules.reverse();
    assert_py_err!(build(&reversed), ValueError);
}
