//! `tests/test_project_capability_environment.py`: the schema-tagged config carriers.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use pietto_project_core::_project::model::{
    ProjectCapabilityEnvironmentConfig, ProjectCapabilityProfileDeclaration,
    ProjectCapabilityProfileFactDeclaration, ProjectCapabilityTargetSelection, ProjectConfig,
    ProjectRootPackageActivation, ProjectSourceConfig,
};
use pietto_project_core::_project::module_carrier::ProjectCompilationMode;
use pietto_semantic::semantic::capability_facts::{
    CapabilityDomain, CapabilityKey, CapabilitySupport,
};
use pietto_semantic::semantic::capability_profiles::{
    CapabilityProfileIdentity, CapabilityProfileKind, CapabilityProfileReference,
    CapabilityProfileTarget, CapabilityProfileTargetKind,
};

fn hashed<T: Hash>(value: &T) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

/// `ProjectConfig(version, sources, mode, root_package, capability_environment)`, validated.
pub(crate) fn config(
    schema_version: i64,
    sources: Option<&Arc<ProjectSourceConfig>>,
    compilation_mode: ProjectCompilationMode,
    root_package: Option<&Arc<ProjectRootPackageActivation>>,
    capability_environment: Option<&Arc<ProjectCapabilityEnvironmentConfig>>,
) -> Result<ProjectConfig, pyvalue::PyError> {
    let config = ProjectConfig {
        schema_version,
        sources: sources.cloned(),
        compilation_mode,
        root_package: root_package.cloned(),
        capability_environment: capability_environment.cloned(),
        contracts: Default::default(),
    };
    config.__post_init__().map(|()| config)
}

/// tests/test_project_capability_environment.py::test_project_model_carriers_and_schema_tagged_union_are_exact
///
/// Field names and order, `__slots__`, no `__dict__` and frozen assignment are type-enforced (the
/// Rust structs' declared fields; no setter); a `bool` position is type-enforced (`i64`).
#[test]
fn test_project_model_carriers_and_schema_tagged_union_are_exact() {
    use ProjectCompilationMode::{ExplicitModules, PackageRoot};
    let identity = Arc::new(CapabilityProfileIdentity::new("profiles", "base").expect("identity"));
    let reference = Arc::new(CapabilityProfileReference::new(identity, "r1").expect("reference"));
    let key = CapabilityKey::new(
        CapabilityDomain::LogicalType,
        Some("Int"),
        None,
        &[],
        None,
        None,
        None,
    )
    .expect("key");
    let fact = Arc::new(ProjectCapabilityProfileFactDeclaration {
        position: 0,
        support: CapabilitySupport::Supported,
        key: Arc::new(key),
    });
    fact.__post_init__().expect("fact");
    let target = CapabilityProfileTarget::new(
        CapabilityProfileTargetKind::Database,
        "PostgreSQL",
        "18",
        None,
        None,
    )
    .expect("target");
    let profile = Arc::new(ProjectCapabilityProfileDeclaration {
        position: 0,
        reference: reference.clone(),
        kind: CapabilityProfileKind::Base,
        target: Arc::new(target),
        base: None,
        facts: vec![fact.clone()],
    });
    profile.__post_init__().expect("profile");
    let selection = Arc::new(ProjectCapabilityTargetSelection {
        position: 0,
        database_family: "PostgreSQL".to_owned(),
        database_release: "18".to_owned(),
        base_profile: reference,
        overlay_profiles: Vec::new(),
    });
    selection.__post_init__().expect("selection");
    let environment = Arc::new(ProjectCapabilityEnvironmentConfig {
        profiles: vec![profile.clone()],
        targets: vec![selection.clone()],
    });
    environment.__post_init__().expect("environment");
    let activation = Arc::new(ProjectRootPackageActivation {
        path: ".".to_owned(),
        namespace: "example".to_owned(),
        name: "root".to_owned(),
        version: "1.0.0".to_owned(),
        sha256: Some("pin".to_owned()),
    });
    let source = Arc::new(ProjectSourceConfig {
        include_patterns: vec!["*.pietto".to_owned()],
        exclude_patterns: Vec::new(),
    });

    let v1 = config(
        1,
        Some(&source),
        ProjectCompilationMode::LegacyFlat,
        None,
        None,
    );
    assert!(v1.expect("v1").capability_environment.is_none());
    let v2 = config(2, Some(&source), ExplicitModules, None, None);
    assert!(v2.expect("v2").capability_environment.is_none());
    let v3 = config(3, None, PackageRoot, Some(&activation), None);
    assert!(v3.expect("v3").capability_environment.is_none());
    let schema4 =
        config(4, None, PackageRoot, Some(&activation), Some(&environment)).expect("schema 4");
    assert!(Arc::ptr_eq(
        schema4
            .capability_environment
            .as_ref()
            .expect("environment"),
        &environment
    ));
    // `isinstance(hash(value), int)`: each carrier hashes, equal values alike.
    assert_eq!(hashed(&*fact), hashed(&(*fact).clone()));
    assert_eq!(hashed(&*profile), hashed(&(*profile).clone()));
    assert_eq!(hashed(&*selection), hashed(&(*selection).clone()));
    assert_eq!(hashed(&*environment), hashed(&(*environment).clone()));
    assert_eq!(hashed(&schema4), hashed(&schema4.clone()));

    assert_py_err!(
        config(3, None, PackageRoot, Some(&activation), Some(&environment)),
        ValueError
    );
    assert_py_err!(
        config(3, None, PackageRoot, None, None),
        ValueError,
        "Schema-v3 project configuration requires only a root package activation"
    );
    assert_py_err!(
        config(4, None, PackageRoot, Some(&activation), None),
        ValueError
    );
}
