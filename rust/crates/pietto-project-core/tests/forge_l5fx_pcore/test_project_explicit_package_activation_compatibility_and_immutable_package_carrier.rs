//! `tests/test_project_explicit_package_activation_compatibility_and_immutable_package_carrier.py`:
//! the root-package activation, the schema-tagged project config and the package-root guard.
//!
//! `test_invalid_mode_rejects_before_legacy_or_explicit_builder_work` forges `compilation_mode`
//! to a `str`, a foreign `StrEnum`, `None` and `object()`: type-enforced
//! (`ProjectCompilationMode`), no Rust test.

use std::sync::Arc;

use pietto_ast::ast_nodes::Ast;
use pietto_project_core::_project::model::{
    ProjectConfig, ProjectConfigPath, ProjectDiscoveryError, ProjectDiscoveryErrorKind,
    ProjectParseCheckResult, ProjectRoot, ProjectRootPackageActivation, ProjectSemanticResult,
    ProjectSourceConfig,
};
use pietto_project_core::_project::module_carrier::ProjectCompilationMode;
use pyvalue::PyStr;

use crate::forge::{Project, semantic_result};

/// One field graft onto a package-root semantic result.
type Graft<'a> = Box<dyn Fn(&mut ProjectSemanticResult) + 'a>;

fn activation(values: [&str; 5]) -> ProjectRootPackageActivation {
    let [path, namespace, name, version, sha256] = values.map(str::to_owned);
    ProjectRootPackageActivation {
        path,
        namespace,
        name,
        version,
        sha256: Some(sha256),
    }
}

/// `_project_with_source(path, schema_version)`: `row.pietto` under a schema-v1/v2 config.
fn project_with_source(name: &str, schema_version: i64) -> Project {
    Project::new(
        name,
        &[
            (
                "pietto.toml",
                &format!(
                    "schema_version = {schema_version}\n\n[sources]\ninclude = [\"*.pietto\"]\n"
                ),
            ),
            ("row.pietto", "shape Row:\n    id: Int\n"),
        ],
    )
}

/// tests/test_project_explicit_package_activation_compatibility_and_immutable_package_carrier.py::test_root_package_activation_rejects_finite_direct_invalid_constructor_axes
///
/// The `None`, `True` and `1` cases are type-enforced (`String` fields).
#[test]
fn test_root_package_activation_rejects_finite_direct_invalid_constructor_axes() {
    let fields = ["path", "namespace", "name", "version", "sha256"];
    let cases = [
        ("path", ""),
        ("path", "/pkg"),
        ("path", "pkg\\child"),
        ("path", "a/../b"),
        ("namespace", ""),
        ("name", ""),
        ("version", ""),
        ("sha256", ""),
    ];
    assert!(
        activation(["pkg", "example", "demo", "release", "pin"])
            .__post_init__()
            .is_ok()
    );
    for (field, value) in cases {
        let mut values = ["pkg", "example", "demo", "release", "pin"];
        values[fields.iter().position(|f| *f == field).expect("a field")] = value;
        assert_py_err!(activation(values).__post_init__(), TypeError | ValueError);
    }
}

/// tests/test_project_explicit_package_activation_compatibility_and_immutable_package_carrier.py::test_root_package_carrier_and_project_config_are_exact_private_tagged_union
///
/// Fields, `__slots__`, frozen assignment, the `ForeignActivation` subclass, `__all__` and the
/// carriers without `root_package` are type-enforced (`ProjectRootPackageActivation`,
/// `ProjectConfig`, `ProjectDiscoveryResult`, `ProjectParseCheckResult`, `ProjectSemanticResult`).
#[test]
fn test_root_package_carrier_and_project_config_are_exact_private_tagged_union() {
    use ProjectCompilationMode::{ExplicitModules, LegacyFlat, PackageRoot};
    let activation = Arc::new(activation(["pkg", "example", "demo", "release", "pin"]));
    activation.__post_init__().expect("activation");
    let source = Arc::new(ProjectSourceConfig {
        include_patterns: vec!["*.pietto".to_owned()],
        exclude_patterns: Vec::new(),
    });
    let config = |schema_version, sources: Option<&Arc<_>>, compilation_mode, root_package| {
        let config = ProjectConfig {
            schema_version,
            sources: sources.cloned(),
            compilation_mode,
            root_package,
            capability_environment: None,
            contracts: Default::default(),
        };
        config.__post_init__().map(|()| config)
    };
    for (version, mode, sources, root_package) in [
        (1, LegacyFlat, Some(&source), None),
        (2, ExplicitModules, Some(&source), None),
        (3, PackageRoot, None, Some(activation.clone())),
    ] {
        let built = config(version, sources, mode, root_package).expect("a config");
        assert_eq!(built.schema_version, version);
        assert!(built.capability_environment.is_none());
    }
    for (version, sources, mode, root_package) in [
        (1, None, LegacyFlat, None),
        (2, Some(&source), LegacyFlat, None),
        (3, Some(&source), PackageRoot, Some(activation.clone())),
        (3, None, PackageRoot, None),
        (1, Some(&source), LegacyFlat, Some(activation.clone())),
    ] {
        assert_py_err!(
            config(version, sources, mode, root_package),
            TypeError | ValueError
        );
    }
}

/// tests/test_project_explicit_package_activation_compatibility_and_immutable_package_carrier.py::test_package_semantic_guard_precedes_error_short_circuit_and_rejects_grafts
///
/// Parametrized over `has_error` (False, True). `model=object()` is grafted as a real model (a
/// non-model value is type-enforced: `Option<Arc<ProjectSemanticModel>>`).
#[test]
fn test_package_semantic_guard_precedes_error_short_circuit_and_rejects_grafts() {
    use ProjectCompilationMode::PackageRoot;
    for has_error in [false, true] {
        let error = Arc::new(ProjectDiscoveryError {
            kind: ProjectDiscoveryErrorKind::ConfigSchema,
            message: "injected".to_owned(),
            path: None,
        });
        let base = ProjectParseCheckResult {
            root: Some(Arc::new(ProjectRoot {
                path: PyStr::from("."),
            })),
            config_path: Some(Arc::new(ProjectConfigPath {
                path: "pietto.toml".to_owned(),
            })),
            inputs: Vec::new(),
            errors: if has_error { vec![error] } else { Vec::new() },
            diagnostics: Vec::new(),
            parsed_inputs: Vec::new(),
            compilation_mode: PackageRoot,
            modules: Vec::new(),
            pinned_root: None,
            selected_input_index: None,
            trusted_source_snapshots: Vec::new(),
            module_diagnostic_facts: None,
            package_compilation: None,
        };
        let mut ast = Ast::new();
        let semantic = pietto_project_core::_project::model::build_empty_project_semantic_result(
            &mut ast,
            &Arc::new(base.clone()),
        )
        .expect("package-root semantics");
        assert!(semantic.model.is_none() && semantic.compilation_mode == PackageRoot);
        assert!(
            semantic.modules.is_empty()
                && semantic.selected_input_index.is_none()
                && semantic.trusted_source_snapshots.is_empty()
        );
        assert!(
            *semantic == semantic_result(base.root.clone(), base.config_path.clone(), PackageRoot),
            "every module sidecar is None"
        );
        let legacy = project_with_source("package_guard_legacy", 1).parse_into(&mut ast);
        let explicit = project_with_source("package_guard_explicit", 2).parse_into(&mut ast);
        let refused = |ast: &mut Ast, forged: ProjectParseCheckResult| {
            let result = pietto_project_core::_project::model::build_empty_project_semantic_result(
                ast,
                &Arc::new(forged),
            );
            assert_py_err!(result, TypeError | ValueError);
        };
        for source in [&legacy, &explicit] {
            let grafts: [&dyn Fn(&mut ProjectParseCheckResult); 5] = [
                &|f| f.inputs = source.inputs.clone(),
                &|f| f.parsed_inputs = source.parsed_inputs.clone(),
                &|f| f.modules = source.modules.clone(),
                &|f| f.selected_input_index = source.selected_input_index.clone(),
                &|f| f.trusted_source_snapshots = source.trusted_source_snapshots.clone(),
            ];
            for graft in grafts {
                let mut forged = base.clone();
                graft(&mut forged);
                refused(&mut ast, forged);
            }
        }
        for (inputs, modules) in [(&legacy, &explicit), (&explicit, &legacy)] {
            let mut forged = base.clone();
            forged.inputs = inputs.inputs.clone();
            forged.modules = modules.modules.clone();
            refused(&mut ast, forged);
        }
        let mut forged = base.clone();
        forged.inputs = legacy.inputs.clone();
        forged.parsed_inputs = legacy.parsed_inputs.clone();
        forged.modules = legacy.modules.clone();
        forged.selected_input_index = legacy.selected_input_index.clone();
        forged.trusted_source_snapshots = legacy.trusted_source_snapshots.clone();
        refused(&mut ast, forged);

        let legacy_semantic =
            pietto_project_core::_project::model::build_empty_project_semantic_result(
                &mut ast, &legacy,
            )
            .expect("legacy semantics");
        let explicit_semantic =
            pietto_project_core::_project::model::build_empty_project_semantic_result(
                &mut ast, &explicit,
            )
            .expect("explicit semantics");
        let e = &explicit_semantic;
        let grafts: Vec<Graft<'_>> = vec![
            Box::new(|r| r.model = legacy_semantic.model.clone()),
            Box::new(|r| r.modules = explicit.modules.clone()),
            Box::new(|r| r.selected_input_index = explicit.selected_input_index.clone()),
            Box::new(|r| r.trusted_source_snapshots = explicit.trusted_source_snapshots.clone()),
            Box::new(|r| r.module_catalogs = e.module_catalogs.clone()),
            Box::new(|r| r.module_exports = e.module_exports.clone()),
            Box::new(|r| r.module_bindings = e.module_bindings.clone()),
            Box::new(|r| r.module_graph = e.module_graph.clone()),
            Box::new(|r| r.module_diagnostic_facts = e.module_diagnostic_facts.clone()),
            Box::new(|r| {
                r.module_type_source_resolutions = e.module_type_source_resolutions.clone()
            }),
            Box::new(|r| r.module_relation_resolutions = e.module_relation_resolutions.clone()),
            Box::new(|r| r.module_semantic_facts = e.module_semantic_facts.clone()),
            Box::new(|r| r.module_attribution_facts = e.module_attribution_facts.clone()),
            Box::new(|r| r.module_package_identity_facts = e.module_package_identity_facts.clone()),
            Box::new(|r| r.module_inspection_facts = e.module_inspection_facts.clone()),
        ];
        let fresh = || semantic_result(base.root.clone(), base.config_path.clone(), PackageRoot);
        for graft in &grafts {
            let mut forged = fresh();
            graft(&mut forged);
            assert!(forged != fresh(), "the graft changes a field");
            assert_py_err!(forged.__post_init__(), TypeError | ValueError);
        }
        let mut combined = fresh();
        for graft in &grafts[..2] {
            graft(&mut combined);
        }
        for graft in &grafts[4..] {
            graft(&mut combined);
        }
        assert_py_err!(combined.__post_init__(), TypeError | ValueError);
    }
}
