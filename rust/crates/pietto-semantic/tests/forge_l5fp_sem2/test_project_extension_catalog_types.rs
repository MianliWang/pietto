//! `tests/test_project_extension_catalog_types.py`: the PostgreSQL-side type
//! and identity carriers' refusals. Non-`str` texts (`None`, `1`, `b"text"`,
//! a `str` subclass), a `str` kind, a set for an ordered tuple and frozen
//! assignment are type-enforced (Q1): `Option<String>`/`String`,
//! `ExtensionCatalogTypeReferenceKind`, `Vec<Arc<_>>`, `Arc`.

use std::sync::Arc;

use pietto_semantic::semantic::extension_catalog::{
    ExtensionCatalogIdentity, ExtensionCatalogMetadata, ExtensionCatalogReference,
    ExtensionCatalogSchemaVersion::ExtensionCatalogV1, ExtensionCatalogSourceOccurrence,
    ExtensionCatalogSourceProvenance, ExtensionCatalogTarget,
    ExtensionCatalogTypeReference as TypeRef, ExtensionCatalogTypeReferenceKind as RefKind,
    PostgreSQLCallableIdentity, PostgreSQLCastIdentity, PostgreSQLOperatorArity as Arity,
    PostgreSQLOperatorIdentity,
};
use pietto_semantic::semantic::generic_compatibility::LogicalTypeIdentity;
use pietto_semantic::semantic::model::TypeKind;
use pyvalue::PyError;

use super::common::{assert_extension_signature_predecessor_posture, synthetic_extension_key};
use crate::assert_py_err;

pub fn logical(name: &str) -> Arc<TypeRef> {
    let authority = LogicalTypeIdentity::new(name, TypeKind::Builtin).unwrap();
    Arc::new(TypeRef::new(RefKind::PiettoLogical, Some(authority), None, None).unwrap())
}

pub fn builtin(name: &str) -> Result<TypeRef, PyError> {
    TypeRef::new(RefKind::PostgresBuiltin, None, Some(name), None)
}

pub fn native(name: &str, extension_identity: &str) -> Result<TypeRef, PyError> {
    TypeRef::new(
        RefKind::ExtensionNative,
        None,
        Some(name),
        Some(extension_identity),
    )
}

fn b(name: &str) -> Arc<TypeRef> {
    Arc::new(builtin(name).unwrap())
}

fn n(name: &str) -> Arc<TypeRef> {
    Arc::new(native(name, "example_extension").unwrap())
}

/// tests/test_project_extension_catalog_types.py::test_three_type_domains_are_exact_distinct_and_reuse_logical_authority
///
/// The `"postgres_builtin"` kind is type-enforced (`ExtensionCatalogTypeReferenceKind`).
#[test]
fn test_three_type_domains_are_exact_distinct_and_reuse_logical_authority() {
    assert_eq!(
        RefKind::ALL,
        [
            RefKind::PiettoLogical,
            RefKind::PostgresBuiltin,
            RefKind::ExtensionNative
        ]
    );
    let TypeRef {
        kind: _,
        logical_type: _,
        physical_name: _,
        extension_identity: _,
    } = &*b("text");
    let authority = LogicalTypeIdentity::new("Text", TypeKind::Builtin).unwrap();
    let logical =
        TypeRef::new(RefKind::PiettoLogical, Some(authority.clone()), None, None).unwrap();
    let (builtin_ref, native_ref) = (b("Text"), n("Text"));
    assert!(Arc::ptr_eq(
        logical.logical_type.as_ref().unwrap(),
        &authority
    ));
    assert!(logical != *builtin_ref && *builtin_ref != *native_ref && logical != *native_ref);
    let cases: [(
        RefKind,
        Option<Arc<LogicalTypeIdentity>>,
        Option<&str>,
        Option<&str>,
        &str,
    ); 5] = [
        (RefKind::PiettoLogical, None, None, None, "exact authority"),
        (
            RefKind::PiettoLogical,
            Some(authority.clone()),
            Some("Text"),
            None,
            "forbids physical identity",
        ),
        (
            RefKind::PostgresBuiltin,
            Some(authority),
            Some("text"),
            None,
            "forbids logical authority",
        ),
        (
            RefKind::PostgresBuiltin,
            None,
            Some("text"),
            Some("extension"),
            "forbids extension owner",
        ),
        (
            RefKind::ExtensionNative,
            None,
            Some("native_type"),
            None,
            "extension identity",
        ),
    ];
    for (kind, logical_type, physical_name, extension_identity, pattern) in cases {
        assert_py_err!(
            TypeRef::new(kind, logical_type, physical_name, extension_identity),
            ValueError,
            pattern
        );
    }
}

/// tests/test_project_extension_catalog_types.py::test_physical_type_text_and_extension_ownership_are_exact
///
/// Of the invalid texts, `""` and `" \t\n"` run here; `None`, `1`,
/// `b"text"` and the `str` subclass are type-enforced (`Option<&str>`, `&str`).
#[test]
fn test_physical_type_text_and_extension_ownership_are_exact() {
    let (composed, decomposed) = ("t\u{e9}xt", "te\u{301}xt");
    assert_eq!(b(" int4 ").physical_name.as_deref(), Some(" int4 "));
    for (left, right) in [
        ("integer", "int4"),
        ("character varying", "varchar"),
        ("Text", "text"),
        (composed, decomposed),
    ] {
        assert_ne!(b(left), b(right));
    }
    assert_ne!(
        native("vector", "extension-A").unwrap(),
        native("vector", "extension-B").unwrap()
    );
    let target =
        ExtensionCatalogTarget::new("PostgreSQL", "17", "extension-A", "release-1").unwrap();
    let native_ref = native("vector", &target.extension_identity).unwrap();
    assert_eq!(
        native_ref.extension_identity.as_deref(),
        Some(target.extension_identity.as_str())
    );
    assert_eq!(native_ref.physical_name.as_deref(), Some("vector"));
    for invalid in ["", " \t\n"] {
        assert_py_err!(builtin(invalid), ValueError, "exact nonblank text");
        assert_py_err!(
            native("native_type", invalid),
            ValueError,
            "exact nonblank text"
        );
    }
}

/// tests/test_project_extension_catalog_types.py::test_callable_identity_is_name_plus_ordered_physical_inputs_only
///
/// The forbidden attributes are the exhaustive pattern; the unordered `set`
/// input is type-enforced (`Vec<Arc<ExtensionCatalogTypeReference>>`).
#[test]
fn test_callable_identity_is_name_plus_ordered_physical_inputs_only() {
    let (text, native_ref) = (
        b("text"),
        Arc::new(native("vector", "example_extension").unwrap()),
    );
    let identity =
        PostgreSQLCallableIdentity::new(" distance ", vec![native_ref.clone(), text.clone()])
            .unwrap();
    let PostgreSQLCallableIdentity {
        sql_name: _,
        input_types: _,
    } = &identity;
    assert_eq!(identity.sql_name, " distance ");
    assert_eq!(identity.input_types, [native_ref.clone(), text.clone()]);
    assert_ne!(
        identity,
        PostgreSQLCallableIdentity::new(" distance ", vec![text.clone(), native_ref.clone()])
            .unwrap()
    );
    assert_eq!(
        identity,
        PostgreSQLCallableIdentity::new(" distance ", vec![native_ref, text]).unwrap()
    );
    assert!(
        PostgreSQLCallableIdentity::new("zero", vec![])
            .unwrap()
            .input_types
            .is_empty()
    );
    assert_py_err!(
        PostgreSQLCallableIdentity::new("logical", vec![logical("Text")]),
        ValueError,
        "PostgreSQL-side"
    );
}

/// tests/test_project_extension_catalog_types.py::test_operator_identity_retains_arity_order_and_physical_overload_shape
#[test]
fn test_operator_identity_retains_arity_order_and_physical_overload_shape() {
    let (text, native_ref) = (
        b("text"),
        Arc::new(native("vector", "example_extension").unwrap()),
    );
    let unary =
        PostgreSQLOperatorIdentity::new(" - ", Arity::Unary, vec![native_ref.clone()]).unwrap();
    let binary = PostgreSQLOperatorIdentity::new(
        " <-> ",
        Arity::Binary,
        vec![native_ref.clone(), text.clone()],
    )
    .unwrap();
    assert_eq!(Arity::ALL, [Arity::Unary, Arity::Binary]);
    let PostgreSQLOperatorIdentity {
        operator_name: _,
        arity: _,
        operand_types: _,
    } = &binary;
    assert_eq!(unary.operand_types, std::slice::from_ref(&native_ref));
    assert_eq!(binary.operand_types, [native_ref.clone(), text.clone()]);
    assert_ne!(
        binary,
        PostgreSQLOperatorIdentity::new(
            " <-> ",
            Arity::Binary,
            vec![text.clone(), native_ref.clone()]
        )
        .unwrap()
    );
    assert_py_err!(
        PostgreSQLOperatorIdentity::new("+", Arity::Unary, vec![text, native_ref]),
        ValueError,
        "arity must match"
    );
    assert_py_err!(
        PostgreSQLOperatorIdentity::new("+", Arity::Unary, vec![logical("Text")]),
        ValueError,
        "PostgreSQL-side"
    );
}

/// tests/test_project_extension_catalog_types.py::test_cast_identity_is_directional_and_postgresql_side_only
#[test]
fn test_cast_identity_is_directional_and_postgresql_side_only() {
    let (source, target) = (
        b("text"),
        Arc::new(native("vector", "example_extension").unwrap()),
    );
    let forward = PostgreSQLCastIdentity::new(source.clone(), target.clone()).unwrap();
    let reverse = PostgreSQLCastIdentity::new(target.clone(), source.clone()).unwrap();
    let PostgreSQLCastIdentity {
        source_type: _,
        target_type: _,
    } = &forward;
    assert!(
        Arc::ptr_eq(&forward.source_type, &source) && Arc::ptr_eq(&forward.target_type, &target)
    );
    assert_ne!(forward, reverse);
    assert_py_err!(
        PostgreSQLCastIdentity::new(logical("Text"), target),
        ValueError,
        "PostgreSQL-side"
    );
    assert_py_err!(
        PostgreSQLCastIdentity::new(source, logical("Text")),
        ValueError,
        "PostgreSQL-side"
    );
}

/// tests/test_project_extension_catalog_types.py::test_new_identity_carriers_are_private_immutable_and_atomic_only
///
/// Type-enforced (Q1): dataclass/frozen/slots and `physical_name = "other"`
/// through `Arc`; the forbidden attributes and the module-surface absence
/// pins are the exhaustive pattern / Python surface.
#[test]
fn test_new_identity_carriers_are_private_immutable_and_atomic_only() {
    let TypeRef {
        kind: _,
        logical_type: _,
        physical_name: _,
        extension_identity: _,
    } = &*b("text");
}

/// tests/test_project_extension_catalog_types.py::test_slice2_and_phase56_predecessor_contracts_remain_exact
#[test]
fn test_slice2_and_phase56_predecessor_contracts_remain_exact() {
    assert_eq!(ExtensionCatalogV1.value(), "pietto.extension-catalog.v1");
    let owner = Arc::new(
        ExtensionCatalogReference::new(
            Arc::new(ExtensionCatalogIdentity::new("namespace", "name").unwrap()),
            "release",
        )
        .unwrap(),
    );
    let provenance = Arc::new(
        ExtensionCatalogSourceProvenance::new(
            "authority",
            "revision",
            "path/source.sql:1",
            "curated",
        )
        .unwrap(),
    );
    let occurrence =
        Arc::new(ExtensionCatalogSourceOccurrence::new(owner.clone(), 0, provenance).unwrap());
    let metadata = ExtensionCatalogMetadata::new(
        ExtensionCatalogV1,
        owner,
        Arc::new(ExtensionCatalogTarget::new("PostgreSQL", "17", "extension", "1").unwrap()),
        vec![occurrence.clone()],
    )
    .unwrap();
    let ExtensionCatalogMetadata {
        schema_version: _,
        catalog: _,
        target: _,
        source_occurrences: _,
    } = &metadata;
    assert_eq!(metadata.source_occurrences, [occurrence]);
    assert_extension_signature_predecessor_posture(&synthetic_extension_key(None, None));
}
