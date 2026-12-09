use pietto_explain::_project_explain::package_requirement_projection::{
    ProjectExplainCapabilityKey, ProjectExplainDependencyLocatorKind,
    ProjectExplainDirectDependency, ProjectExplainPackage, ProjectExplainPackageAsset,
    ProjectExplainPackageAssetKind, ProjectExplainPackageCoordinate,
    ProjectExplainPackageRequirementProjection, ProjectExplainPackageRole,
    ProjectExplainRequirementCollection, ProjectExplainRequirementCollectionIdentity,
    ProjectExplainRequirementRequest,
};

use std::sync::Arc;

use pietto_capability::_project::capability_inspection::{
    CapabilityInspectionPackage, CapabilityInspectionPackageRole,
};
use pietto_explain::_project_explain::package_requirement_projection::_project_package_requirement_provenance;
use pietto_package::_project::package_inspection::{
    _build_package_inspection_fact_set, PackageInspectionDependency, PackageInspectionOutcome,
};
use pietto_package::_project::package_load_plan::PackageLoadPlanResult;
use pietto_package::_project::package_manifest::{PackageCoordinate, PackageIdentity};
use pietto_project_core::_project::model::ProjectDiscoveryErrorKind;

use crate::forge::{self, assert_py_err, replace, reversed, temp_dir};
use crate::forge_l5fp_pkg1::common::{exact_fields, pairs, vocab};
use crate::forge_l5fp_pkg1::explain::{
    int_key, projection, requirements, simple_authority, text_key, with_capability_inspection,
    with_package_inspection,
};

/// tests/test_project_explain_provenance.py::test_exact_enum_vocabularies_and_immutable_model_shapes
///
/// Type-enforced (Q1): `frozen`, `__slots__` and keyword-only construction (Rust structs).
#[test]
fn test_exact_enum_vocabularies_and_immutable_model_shapes() {
    assert_eq!(
        pairs(&vocab(
            ProjectExplainPackageRole::ALL,
            ProjectExplainPackageRole::value
        )),
        [("ROOT", "root"), ("DEPENDENCY", "dependency")]
    );
    assert_eq!(
        pairs(&vocab(
            ProjectExplainPackageAssetKind::ALL,
            ProjectExplainPackageAssetKind::value
        )),
        [("MODULE_SOURCE", "module_source")]
    );
    assert_eq!(
        pairs(&vocab(
            ProjectExplainDependencyLocatorKind::ALL,
            ProjectExplainDependencyLocatorKind::value
        )),
        [("LOCAL_DIRECTORY", "local_directory")]
    );
    exact_fields!(
        ProjectExplainPackageCoordinate {
            namespace,
            name,
            release
        },
        ProjectExplainPackageAsset {
            position,
            kind,
            path
        },
        ProjectExplainDirectDependency {
            position,
            target_package_position,
            coordinate,
            content_digest_pin,
            locator_kind,
            project_path,
        },
        ProjectExplainPackage {
            position,
            role,
            coordinate,
            project_path,
            content_digest,
            assets,
            dependencies,
        },
        ProjectExplainRequirementCollectionIdentity { namespace, name },
        ProjectExplainCapabilityKey {
            domain,
            subject,
            operation,
            operands,
            context,
            dialect,
            extension,
        },
        ProjectExplainRequirementCollection {
            declared_by,
            requested_by,
            package_role,
            identity,
            requirement_positions,
        },
        ProjectExplainRequirementRequest {
            position,
            stage,
            declared_by,
            requested_by,
            package_role,
            collection,
            occurrence_position,
            key,
        },
        ProjectExplainPackageRequirementProjection {
            root_package_position,
            packages,
            requirement_collections,
            requirements,
        },
    );
}

/// tests/test_project_explain_provenance.py::test_model_rejects_wrong_exact_types_bool_positions_and_mutation
///
/// Type-enforced (Q1): mutating the projection (immutable `Arc`), `position=True` (`i64`),
/// `namespace=1` (`String`), `domain="logical_type"` (the `CapabilityDomain` enum). The one
/// runtime refusal, the empty namespace, is checked on a valid coordinate.
#[test]
fn test_model_rejects_wrong_exact_types_bool_positions_and_mutation() {
    let coordinate = ProjectExplainPackageCoordinate {
        namespace: "namespace".to_owned(),
        name: "name".to_owned(),
        release: "1.0.0".to_owned(),
    };
    coordinate.__post_init__().unwrap();
    assert_py_err!(
        replace!(coordinate, namespace = String::new()),
        ValueError,
        "namespace"
    );
}

/// tests/test_project_explain_provenance.py::test_undeclared_and_declared_empty_collections_remain_distinct
#[test]
fn test_undeclared_and_declared_empty_collections_remain_distinct() {
    let root = temp_dir("provenance-empty");
    let projection = projection(&root, None, Some(requirements("consumer", "empty", &[])));
    assert!(projection.requirements.is_empty());
    assert_eq!(projection.requirement_collections.len(), 1);
    let collection = &projection.requirement_collections[0];
    assert_eq!(collection.declared_by, projection.root_package_position);
    assert!(collection.requirement_positions.is_empty());

    let (package_facts, capability_facts) = simple_authority(&root.join("undeclared"), None, None);
    let undeclared =
        _project_package_requirement_provenance(&package_facts, &capability_facts).unwrap();
    assert!(undeclared.requirement_collections.is_empty());
    assert!(undeclared.requirements.is_empty());
}

/// tests/test_project_explain_provenance.py::test_non_success_package_inspection_fails_before_projection
///
/// `_error_result((error,))` (`object.__new__` past the plan's checks) is the plain struct.
#[test]
fn test_non_success_package_inspection_fails_before_projection() {
    let plan_result = Arc::new(PackageLoadPlanResult {
        plan: None,
        errors: vec![forge::error(
            ProjectDiscoveryErrorKind::ProjectRoot,
            "missing",
            None,
        )],
        blockers: Vec::new(),
        diagnostics: Vec::new(),
        failed: None,
    });
    let failed = _build_package_inspection_fact_set(&plan_result).unwrap();
    assert_eq!(failed.inspection.outcome, PackageInspectionOutcome::Error);
    assert_py_err!(
        _project_package_requirement_provenance(&failed, &[]),
        ValueError,
        "one successful package inspection"
    );
}

/// tests/test_project_explain_provenance.py::test_capability_fact_tuple_count_order_duplicates_and_foreign_authority_fail
///
/// Type-enforced (Q1): a `list` in place of the tuple (`&[Arc<CapabilityInspectionFactSet>]`).
#[test]
fn test_capability_fact_tuple_count_order_duplicates_and_foreign_authority_fail() {
    let root = temp_dir("provenance-count");
    let (package_facts, capability_facts) = simple_authority(&root.join("main"), None, None);
    assert_py_err!(
        _project_package_requirement_provenance(&package_facts, &capability_facts[..1]),
        ValueError,
        "one capability fact set per package"
    );
    assert_py_err!(
        _project_package_requirement_provenance(&package_facts, &reversed(&capability_facts)),
        ValueError,
        "exact package authority order"
    );
    assert_py_err!(
        _project_package_requirement_provenance(
            &package_facts,
            &[
                Arc::clone(&capability_facts[0]),
                Arc::clone(&capability_facts[0])
            ]
        ),
        ValueError,
        "exact package authority order"
    );
    let (_, foreign) = simple_authority(&root.join("foreign"), None, None);
    assert_py_err!(
        _project_package_requirement_provenance(
            &package_facts,
            &[Arc::clone(&foreign[0]), Arc::clone(&capability_facts[1])]
        ),
        ValueError,
        "exact package authority order"
    );
}

/// One forged field of a parametrized case.
type PackageChange = fn(&mut CapabilityInspectionPackage);
type DependencyChange = fn(&mut PackageInspectionDependency);

/// tests/test_project_explain_provenance.py::test_capability_detached_role_coordinate_and_digest_mismatch_fail
#[test]
fn test_capability_detached_role_coordinate_and_digest_mismatch_fail() {
    let cases: [(&str, PackageChange); 5] = [
        ("role", |package| {
            package.role = CapabilityInspectionPackageRole::Root;
        }),
        ("namespace", |package| {
            "foreign".clone_into(&mut package.namespace)
        }),
        ("name", |package| "foreign".clone_into(&mut package.name)),
        ("release", |package| {
            "9.9.9".clone_into(&mut package.release)
        }),
        ("content_digest", |package| {
            package.content_digest = "f".repeat(64);
        }),
    ];
    let (package_facts, capability_facts) =
        simple_authority(&temp_dir("provenance-detached"), None, None);
    for (field, change) in cases {
        let mut forged = capability_facts.clone();
        forged[0] = with_capability_inspection(&capability_facts[0], |inspection| {
            let mut package = (*inspection.package).clone();
            change(&mut package);
            inspection.package = Arc::new(package);
        });
        let error = assert_py_err!(
            _project_package_requirement_provenance(&package_facts, &forged),
            ValueError,
            "detached identity must agree exactly"
        );
        assert!(!error.message.is_empty(), "{field}");
    }
}

/// tests/test_project_explain_provenance.py::test_malformed_dependency_target_pin_coordinate_and_path_fail
#[test]
fn test_malformed_dependency_target_pin_coordinate_and_path_fail() {
    let cases: [(DependencyChange, &str); 4] = [
        (
            |dependency| dependency.target_package_position = 99,
            "must name a target package",
        ),
        (
            |dependency| dependency.content_digest_pin = "f".repeat(64),
            "identity and digest must match its target",
        ),
        (
            |dependency| {
                dependency.coordinate = Arc::new(PackageCoordinate {
                    identity: Arc::new(PackageIdentity {
                        namespace: "foreign".to_owned(),
                        name: "dep".to_owned(),
                    }),
                    exact_version: "1.0.0".to_owned(),
                });
            },
            "identity and digest must match its target",
        ),
        (
            |dependency| "/host/dep".clone_into(&mut dependency.resolved_project_path),
            "",
        ),
    ];
    let (package_facts, capability_facts) =
        simple_authority(&temp_dir("provenance-dependency"), None, None);
    for (change, pattern) in cases {
        let forged = with_package_inspection(&package_facts, |inspection| {
            let last = inspection.packages.len() - 1;
            let mut root = (*inspection.packages[last]).clone();
            let mut dependency = (*root.dependencies[0]).clone();
            change(&mut dependency);
            root.dependencies[0] = Arc::new(dependency);
            inspection.packages[last] = Arc::new(root);
        });
        assert_py_err!(
            _project_package_requirement_provenance(&forged, &capability_facts),
            ValueError,
            pattern
        );
    }
}

/// tests/test_project_explain_provenance.py::test_grafted_requirement_order_fails_closed
#[test]
fn test_grafted_requirement_order_fails_closed() {
    let collection = requirements("consumer", "ordered", &[int_key(), text_key()]);
    let (package_facts, mut capability_facts) =
        simple_authority(&temp_dir("provenance-order"), None, Some(collection));
    let root = capability_facts.len() - 1;
    capability_facts[root] = with_capability_inspection(&capability_facts[root], |inspection| {
        inspection.requirements.reverse();
    });
    assert_py_err!(
        _project_package_requirement_provenance(&package_facts, &capability_facts),
        ValueError,
        "exact source authority"
    );
}

/// tests/test_project_explain_provenance.py::test_projection_root_rejects_invalid_internal_references
#[test]
fn test_projection_root_rejects_invalid_internal_references() {
    let collection = requirements("consumer", "root", &[int_key()]);
    let projection = projection(&temp_dir("provenance-root"), None, Some(collection));
    assert_py_err!(
        replace!(*projection, root_package_position = 0),
        ValueError,
        "one exact root"
    );
    let bad_collection = replace!(
        *projection.requirement_collections[0],
        requirement_positions = vec![99]
    )
    .unwrap();
    assert_py_err!(
        replace!(
            *projection,
            requirement_collections = vec![Arc::new(bad_collection)]
        ),
        ValueError,
        "exact occurrence positions"
    );
    let root = &projection.packages[projection.root_package_position as usize];
    let bad_dependency = replace!(*root.dependencies[0], target_package_position = 99).unwrap();
    let bad_root = replace!(**root, dependencies = vec![Arc::new(bad_dependency)]).unwrap();
    assert_py_err!(
        replace!(
            *projection,
            packages = vec![Arc::clone(&projection.packages[0]), Arc::new(bad_root)]
        ),
        ValueError,
        "must name a target package"
    );
}
