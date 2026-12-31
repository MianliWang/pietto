//! `tests/test_project_package_manifest.py`: manifest normalization, the root package's
//! coordinate and digest pin, and the private carriers.

use std::sync::Arc;

use pietto_package::_project::package_manifest::{
    _normalize_package_manifest, _validate_root_package_manifest, PackageCoordinate,
    PackageIdentity, PackageManifest, PackageManifestAsset, PackageManifestDependency,
    PackageManifestNormalizationResult, PackageRootValidationResult, ValidatedRootPackage,
};
use pietto_project_core::_project::model::{
    ProjectDiscoveryErrorKind, ProjectRootPackageActivation,
};
use pietto_toml::_project::toml_text::load_toml_text;

use crate::forge::{self, FRAMES, Manifest, assert_py_err, hash_of, messages};

/// `_activation(path)`: every other field `expected`.
fn activation(path: &str) -> Arc<ProjectRootPackageActivation> {
    forge::activation(path, "expected", "expected", "expected", "expected")
}

fn normalize(
    activation: &ProjectRootPackageActivation,
    manifest: &[u8],
) -> PackageManifestNormalizationResult {
    _normalize_package_manifest(activation, manifest, FRAMES)
}

/// `_slice4_activation(...)`.
fn slice4_activation(
    path: &str,
    namespace: &str,
    name: &str,
    version: &str,
    sha256: &str,
) -> Arc<ProjectRootPackageActivation> {
    forge::activation(path, namespace, name, version, sha256)
}

/// `_slice4_activation()`.
fn default_slice4_activation() -> Arc<ProjectRootPackageActivation> {
    slice4_activation(".", "example", "demo", "1.2.3", &"a".repeat(64))
}

/// `_slice4_manifest(namespace=..., name=..., version=...)`: no dependencies.
fn slice4_manifest(namespace: &str, name: &str, version: &str) -> Vec<u8> {
    Manifest::valid()
        .with_coordinate(namespace, name, version)
        .with_dependencies(&[])
        .bytes()
}

fn validate(
    activation: &ProjectRootPackageActivation,
    manifest: &[u8],
) -> PackageRootValidationResult {
    _validate_root_package_manifest(activation, manifest, FRAMES)
}

fn identity(namespace: &str, name: &str) -> PackageIdentity {
    let identity = PackageIdentity {
        namespace: namespace.to_owned(),
        name: name.to_owned(),
    };
    identity.__post_init__().expect("a valid identity");
    identity
}

/// tests/test_project_package_manifest.py::test_normalizes_exact_v1_root_aots_and_logical_manifest_path
///
/// Field names: the exhaustive patterns below (a renamed, added or removed field does not
/// compile); their order is type-enforced (Rust constructs and matches by name). `type(...) is
/// tuple`: type-enforced (`Vec`).
#[test]
fn test_normalizes_exact_v1_root_aots_and_logical_manifest_path() {
    let root_result = normalize(&activation("."), &Manifest::valid().bytes());
    let nested_result = normalize(&activation("packages/demo"), &Manifest::valid().bytes());

    assert!(root_result.manifest.is_some() && nested_result.manifest.is_some());
    assert_eq!(root_result.manifest_path, "pietto-package.toml");
    assert_eq!(
        nested_result.manifest_path,
        "packages/demo/pietto-package.toml"
    );
    let manifest = root_result.manifest.as_ref().unwrap();
    let PackageManifest {
        schema_version: _,
        namespace: _,
        name: _,
        version: _,
        assets,
        dependencies,
        capability_requirements: _,
    } = &**manifest;
    let PackageManifestAsset { kind: _, path: _ } = &*assets[0];
    let PackageManifestDependency {
        namespace: _,
        name: _,
        version: _,
        sha256: _,
        path: _,
        source: _,
    } = &*dependencies[0];
    // `#[non_exhaustive]` outside the crate: the three fields by name.
    let _ = (
        &root_result.manifest_path,
        &root_result.manifest,
        &root_result.errors,
    );
    assert_eq!(
        **manifest,
        PackageManifest {
            schema_version: 1,
            namespace: "example".to_owned(),
            name: "demo".to_owned(),
            version: "not-yet-semver".to_owned(),
            assets: vec![Arc::new(PackageManifestAsset {
                kind: "unknown-kind".to_owned(),
                path: "src/main.pietto".to_owned(),
            })],
            dependencies: vec![Arc::new(PackageManifestDependency {
                namespace: "dep-ns".to_owned(),
                name: "dep-name".to_owned(),
                version: "not-yet-semver".to_owned(),
                sha256: "not-yet-sha256".to_owned(),
                path: "../dependencies/demo".to_owned(),
                source: None,
            })],
            capability_requirements: None,
        }
    );
    hash_of(manifest);
}

fn asset_rows(manifest: &PackageManifest) -> Vec<(&str, &str)> {
    manifest
        .assets
        .iter()
        .map(|asset| (asset.kind.as_str(), asset.path.as_str()))
        .collect()
}

fn dependency_rows(manifest: &PackageManifest) -> Vec<[&str; 5]> {
    manifest
        .dependencies
        .iter()
        .map(|d| [&*d.namespace, &*d.name, &*d.version, &*d.sha256, &*d.path])
        .collect()
}

/// tests/test_project_package_manifest.py::test_occurrence_order_multiplicity_and_nonsemantic_text_are_preserved
#[test]
fn test_occurrence_order_multiplicity_and_nonsemantic_text_are_preserved() {
    let assets = [
        ("future-kind", "a.pietto"),
        ("other-kind", "b.pietto"),
        ("future-kind", "a.pietto"),
    ];
    let dependencies = [
        ["not slug!", "first", "v?", "pin?", "../one"],
        ["other", "second", "release", "digest", "./two"],
        ["not slug!", "first", "v?", "pin?", "../one"],
    ];
    let base = Manifest::valid()
        .with_assets(&assets)
        .with_dependencies(&dependencies);
    let first = normalize(&activation("."), &base.bytes());
    let mut equivalent_text = base.clone();
    equivalent_text.root_order = ["version", "name", "namespace", "schema_version"];
    equivalent_text.reverse_entry_fields = true;
    equivalent_text.comment = Some("same normalized value".to_owned());
    let equivalent = normalize(&activation("."), &equivalent_text.bytes());
    let rotated: Vec<_> = assets[1..].iter().chain(&assets[..1]).copied().collect();
    let reordered = normalize(
        &activation("."),
        &base.clone().with_assets(&rotated).bytes(),
    );

    assert!(
        first.manifest.is_some() && equivalent.manifest.is_some() && reordered.manifest.is_some()
    );
    assert_eq!(first.manifest, equivalent.manifest);
    assert_eq!(hash_of(&first.manifest), hash_of(&equivalent.manifest));
    assert_ne!(first.manifest, reordered.manifest);
    let manifest = first.manifest.as_ref().unwrap();
    assert_eq!(asset_rows(manifest), assets);
    assert_eq!(dependency_rows(manifest), dependencies);
}

/// tests/test_project_package_manifest.py::test_a_manifest_nested_too_deeply_is_a_resource_failure
///
/// `parse`: a 5,000-deep array exhausts the parse. `header_probe` (an injected `RecursionError`
/// in `_has_exact_array_of_tables`, INDEX §4 fault): the Rust seam is the frame budget. At the
/// largest budget that still fails, the first parse alone succeeds, so validation's header
/// probe (which parses the same value with fewer frames) is what runs out.
#[test]
fn test_a_manifest_nested_too_deeply_is_a_resource_failure() {
    forge::on_big_stack(|| {
        let too_deep = vec![forge::error(
            ProjectDiscoveryErrorKind::ProjectResource,
            "Package manifest TOML is nested too deeply.",
            Some("packages/demo/pietto-package.toml"),
        )];
        let nested = |depth: usize| {
            let mut manifest = format!("x = {}{}\n", "[".repeat(depth), "]".repeat(depth));
            manifest.push_str(std::str::from_utf8(&Manifest::valid().bytes()).unwrap());
            manifest
        };
        let activation = activation("packages/demo");

        // parse
        let result = normalize(&activation, nested(5000).as_bytes());
        assert!(result.manifest.is_none());
        assert_eq!(result.errors, too_deep);

        // header_probe
        // (`x` is an unknown key: the full budget ends in a schema error, not a resource one.)
        let manifest = nested(40);
        let outcome =
            |frames| _normalize_package_manifest(&activation, manifest.as_bytes(), frames);
        let enough = (0..FRAMES)
            .find(|&frames| outcome(frames).errors != too_deep)
            .expect("the full budget reads a 40-deep value");
        let frames = enough - 1;
        let result = outcome(frames);
        assert!(result.manifest.is_none());
        assert_eq!(result.errors, too_deep);
        // `_normalize_package_manifest` -> `_at_path` -> the parse: two frames down.
        assert!(load_toml_text(&manifest, frames - 2).is_ok());
    });
}

/// tests/test_project_package_manifest.py::test_dependency_order_and_multiplicity_change_value_equality_and_hash
#[test]
fn test_dependency_order_and_multiplicity_change_value_equality_and_hash() {
    let first = ["ns-1", "name-1", "v-1", "sha-1", "../one"];
    let second = ["ns-2", "name-2", "v-2", "sha-2", "../two"];
    let with = |dependencies: &[[&str; 5]]| {
        normalize(
            &activation("."),
            &Manifest::valid().with_dependencies(dependencies).bytes(),
        )
    };
    let original = with(&[first, second, first]);
    let reordered = with(&forge::swapped(&[first, second, first], 0, 1));
    let dropped = with(&forge::drop_last(&[first, second, first]));

    assert!(
        original.manifest.is_some() && reordered.manifest.is_some() && dropped.manifest.is_some()
    );
    assert_ne!(original.manifest, reordered.manifest);
    assert_ne!(original.manifest, dropped.manifest);
    assert_ne!(hash_of(&original.manifest), hash_of(&reordered.manifest));
    assert_ne!(hash_of(&original.manifest), hash_of(&dropped.manifest));
}

/// tests/test_project_package_manifest.py::test_private_carriers_reject_unsupported_inputs_and_construct_fresh_values
///
/// Type-enforced parts (INDEX Q1): `__slots__`/no `__dict__`; the subclasses (Rust has no
/// inheritance); a `list` or tuple subclass for `assets` (`Vec<Arc<PackageManifestAsset>>` is
/// the one sequence form); an activation subclass (`&ProjectRootPackageActivation`); foreign
/// manifest bytes (`&[u8]`; `str` is E0308); `PackageManifestNormalizationResult(...)` outside
/// canonical normalization (`#[non_exhaustive]`: E0639); frozen fields (E0594). The
/// `compile_fail` witnesses are in `src/type_witnesses.rs`.
#[test]
fn test_private_carriers_reject_unsupported_inputs_and_construct_fresh_values() {
    let asset = PackageManifestAsset {
        kind: "kind".to_owned(),
        path: "a.pietto".to_owned(),
    };
    asset.__post_init__().unwrap();
    let dependency = PackageManifestDependency {
        namespace: "ns".to_owned(),
        name: "name".to_owned(),
        version: "version".to_owned(),
        sha256: "sha".to_owned(),
        path: ".".to_owned(),
        source: None,
    };
    dependency.__post_init__().unwrap();
    let manifest = PackageManifest {
        schema_version: 1,
        namespace: "ns".to_owned(),
        name: "name".to_owned(),
        version: "version".to_owned(),
        assets: vec![Arc::new(asset.clone())],
        dependencies: vec![Arc::new(dependency.clone())],
        capability_requirements: None,
    };
    manifest.__post_init__().unwrap();
    let success = normalize(&activation("."), &Manifest::valid().bytes());
    let repeated_success = normalize(&activation("."), &Manifest::valid().bytes());
    let other = forge::activation(".", "other", "pins", "remain", "separate");
    let equal_from_other_activation = normalize(&other, &Manifest::valid().bytes());
    let failure = normalize(&activation("."), b"\x80");
    let repeated_failure = normalize(&activation("."), b"\x80");

    assert_eq!(success, equal_from_other_activation);
    let fresh = |left: &PackageManifestNormalizationResult,
                 right: &PackageManifestNormalizationResult| {
        !Arc::ptr_eq(
            left.manifest.as_ref().unwrap(),
            right.manifest.as_ref().unwrap(),
        )
    };
    assert!(fresh(&success, &equal_from_other_activation));
    assert_eq!(success, repeated_success);
    assert_eq!(hash_of(&success), hash_of(&repeated_success));
    assert!(fresh(&success, &repeated_success));
    assert_eq!(failure, repeated_failure);
    assert_eq!(hash_of(&failure), hash_of(&repeated_failure));
    assert!(!Arc::ptr_eq(
        &failure.errors[0],
        &repeated_failure.errors[0]
    ));
    hash_of(&(asset, dependency, manifest));
}

/// tests/test_project_package_manifest.py::test_slice4_package_identity_excludes_release_pin_and_logical_path
#[test]
fn test_slice4_package_identity_excludes_release_pin_and_logical_path() {
    let exact = identity("Exact Namespace", "snow 雪");
    let same_identity = identity("Exact Namespace", "snow 雪");

    assert_eq!(exact, same_identity);
    assert_eq!(hash_of(&exact), hash_of(&same_identity));
    assert_ne!(exact, identity("exact Namespace", "snow 雪"));
    assert_ne!(identity("ns", "é"), identity("ns", "e\u{301}"));
    assert_eq!(identity(" ns ", " name ").namespace, " ns ");
    let PackageIdentity {
        namespace: _,
        name: _,
    } = &exact;

    let first = validate(
        &slice4_activation(
            ".",
            &exact.namespace,
            &exact.name,
            "1.2.3+linux",
            &"a".repeat(64),
        ),
        &slice4_manifest(&exact.namespace, &exact.name, "1.2.3+linux"),
    );
    let second = validate(
        &slice4_activation(
            "packages/demo",
            &exact.namespace,
            &exact.name,
            "1.2.3+mac",
            &"b".repeat(64),
        ),
        &slice4_manifest(&exact.namespace, &exact.name, "1.2.3+mac"),
    );

    let (first, second) = (first.package.unwrap(), second.package.unwrap());
    assert_eq!(first.coordinate.identity, second.coordinate.identity);
    assert_ne!(first.coordinate, second.coordinate);
    assert_ne!(first.content_digest_pin, second.content_digest_pin);
    assert_ne!(first.manifest_path, second.manifest_path);
}

/// tests/test_project_package_manifest.py::test_slice4_exact_semver_rejects_non_strict_forms
#[test]
fn test_slice4_exact_semver_rejects_non_strict_forms() {
    for version in [
        "1",
        "1.2",
        "1.2.3.4",
        "+1.2.3",
        "-1.2.3",
        "01.2.3",
        "1.02.3",
        "1.2.03",
        "1.2.3-01",
        "1.2.3-",
        "1.2.3+",
        "1.2.3-alpha..1",
        "1.2.3+build..1",
        " 1.2.3",
        "1.2.3 ",
        "1.2.3-雪",
        "v1.2.3",
        "^1.2.3",
        ">=1.2.3",
    ] {
        let coordinate = PackageCoordinate {
            identity: Arc::new(identity("ns", "name")),
            exact_version: version.to_owned(),
        };
        assert_py_err!(
            coordinate.__post_init__(),
            ValueError,
            "strict SemVer 2.0.0"
        );
    }
}

/// tests/test_project_package_manifest.py::test_slice4_accepts_matching_root_coordinate_and_declared_digest_pin
///
/// `not hasattr(result.package, "verified_digest")`: the exhaustive pattern below.
#[test]
fn test_slice4_accepts_matching_root_coordinate_and_declared_digest_pin() {
    let result = validate(
        &default_slice4_activation(),
        &slice4_manifest("example", "demo", "1.2.3"),
    );

    assert!(result.package.is_some());
    assert!(result.errors.is_empty());
    let package = result.package.as_ref().unwrap();
    let ValidatedRootPackage {
        manifest_path,
        coordinate,
        content_digest_pin,
        manifest: _,
    } = &**package;
    assert_eq!(manifest_path, "pietto-package.toml");
    assert_eq!(
        **coordinate,
        PackageCoordinate {
            identity: Arc::new(identity("example", "demo")),
            exact_version: "1.2.3".to_owned(),
        }
    );
    assert_eq!(*content_digest_pin, Some("a".repeat(64)));
}

/// tests/test_project_package_manifest.py::test_slice4_rejects_each_root_coordinate_mismatch
#[test]
fn test_slice4_rejects_each_root_coordinate_mismatch() {
    for field in ["namespace", "name", "version"] {
        let pick = |name: &str, mismatched: &'static str, matched: &'static str| {
            if field == name { mismatched } else { matched }
        };
        let activation = slice4_activation(
            ".",
            pick("namespace", "activation", "example"),
            pick("name", "activation", "demo"),
            pick("version", "1.2.3+activation", "1.2.3"),
            &"a".repeat(64),
        );
        let manifest = slice4_manifest(
            pick("namespace", "manifest", "example"),
            pick("name", "manifest", "demo"),
            pick("version", "1.2.3+manifest", "1.2.3"),
        );

        let result = validate(&activation, &manifest);

        assert!(result.package.is_none());
        let kinds: Vec<_> = result.errors.iter().map(|error| error.kind).collect();
        assert_eq!(kinds, [ProjectDiscoveryErrorKind::ConfigSchema]);
        assert_eq!(
            messages(&result.errors),
            [format!(
                "Project package activation {field} must exactly match package manifest {field}."
            )]
        );
    }
}

/// tests/test_project_package_manifest.py::test_slice4_reports_all_root_coordinate_mismatches_in_field_order
#[test]
fn test_slice4_reports_all_root_coordinate_mismatches_in_field_order() {
    let result = validate(
        &slice4_activation(
            ".",
            "activation-ns",
            "activation-name",
            "1.2.3+activation",
            &"a".repeat(64),
        ),
        &slice4_manifest("manifest-ns", "manifest-name", "1.2.3+manifest"),
    );

    assert!(result.package.is_none());
    assert_eq!(
        messages(&result.errors),
        [
            "Project package activation namespace must exactly match package manifest namespace.",
            "Project package activation name must exactly match package manifest name.",
            "Project package activation version must exactly match package manifest version.",
        ]
    );
}

/// tests/test_project_package_manifest.py::test_slice4_semantics_run_only_after_structural_normalization_succeeds
#[test]
fn test_slice4_semantics_run_only_after_structural_normalization_succeeds() {
    let activation = slice4_activation(".", "example", "demo", "not-semver", "not-a-pin");
    let normalized = normalize(&activation, b"\x80");

    let result = validate(&activation, b"\x80");

    assert!(normalized.manifest.is_none() && result.package.is_none());
    assert!(result.package.is_none());
    assert_eq!(result.errors, normalized.errors);
}

/// tests/test_project_package_manifest.py::test_slice4_reports_complete_independent_root_semantic_errors
#[test]
fn test_slice4_reports_complete_independent_root_semantic_errors() {
    let result = validate(
        &slice4_activation(
            ".",
            "activation-ns",
            "activation-name",
            "01.2.3",
            &"A".repeat(64),
        ),
        &slice4_manifest("manifest-ns", "manifest-name", "1.2.3-01"),
    );

    assert!(result.package.is_none());
    assert_eq!(
        messages(&result.errors),
        [
            "Project package activation namespace must exactly match package manifest namespace.",
            "Project package activation name must exactly match package manifest name.",
            "Project package activation version must be strict SemVer 2.0.0.",
            "Package manifest version must be strict SemVer 2.0.0.",
            "Project package activation sha256 must be exactly 64 lowercase hexadecimal characters.",
        ]
    );
    // Each value lies at its own file, and one on which the two files differ at the manifest.
    let paths: Vec<_> = (result.errors.iter())
        .filter_map(|error| error.path.as_ref())
        .collect();
    assert_eq!(
        paths,
        [
            "pietto-package.toml",
            "pietto-package.toml",
            "pietto.toml",
            "pietto-package.toml",
            "pietto.toml",
        ]
    );
}

/// tests/test_project_package_manifest.py::test_slice4_declared_digest_pin_requires_exact_lowercase_hex
#[test]
fn test_slice4_declared_digest_pin_requires_exact_lowercase_hex() {
    for sha256 in [
        "a".repeat(63),
        "a".repeat(65),
        "A".repeat(64),
        "g".repeat(64),
        "a".repeat(63) + " ",
    ] {
        let result = validate(
            &slice4_activation(".", "example", "demo", "1.2.3", &sha256),
            &slice4_manifest("example", "demo", "1.2.3"),
        );

        assert!(result.package.is_none());
        assert_eq!(
            messages(&result.errors),
            [
                "Project package activation sha256 must be exactly 64 lowercase hexadecimal characters."
            ]
        );
    }
}

/// tests/test_project_package_manifest.py::test_slice4_boundary_is_private_pure_and_does_not_hash_package_content
///
/// `hashlib` is `sha2` here. The `pietto`/`pietto._project` export checks are Python namespace
/// properties, not Rust ones. `PackageRootValidationResult()` outside canonical validation:
/// `#[non_exhaustive]` (E0639, `src/type_witnesses.rs`).
#[test]
fn test_slice4_boundary_is_private_pure_and_does_not_hash_package_content() {
    let source = include_str!("../../src/_project/package_manifest.rs");

    for hashing in ["sha2::", "Sha256", "Digest"] {
        assert!(!source.contains(hashing), "{hashing}");
    }
}
