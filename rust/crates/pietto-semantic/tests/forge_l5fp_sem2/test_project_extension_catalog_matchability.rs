//! `tests/test_project_extension_catalog_matchability.py`: catalog entry
//! families' matchability refusals. A `bool` source position, a set of
//! positions and frozen assignment are type-enforced (Q1): `Vec<i64>`, `Arc`.

use std::sync::Arc;

use pietto_semantic::semantic::extension_catalog::{
    ExtensionAggregateCatalogEntry, ExtensionCatalogDeclarationTypeUse as TypeUse,
    ExtensionCatalogDeclarationTypeUseKind as UseKind, ExtensionCatalogEntryEvidence as Evidence,
    ExtensionCatalogExposure as Exposure, ExtensionCatalogMatchability as Matchability,
    ExtensionCatalogTypeReference as TypeRef, ExtensionCatalogTypeReferenceKind as RefKind,
    ExtensionCatalogUnmodeledReason as Reason, ExtensionNativeTypeCatalogEntry,
    ExtensionScalarFunctionCatalogEntry, PostgreSQLAggregateKind as AggregateKind,
    PostgreSQLCallableDeclaration, PostgreSQLCallableIdentity,
    PostgreSQLNullCallBehavior as NullCall, PostgreSQLParallelSafety as Parallel,
    PostgreSQLVolatility as Volatility,
};
use pyvalue::PyError;

use super::common::{assert_extension_signature_predecessor_posture, synthetic_extension_key};
use super::test_project_extension_catalog_types::{builtin, logical, native};
use crate::assert_py_err;

fn b(name: &str) -> Arc<TypeRef> {
    Arc::new(builtin(name).unwrap())
}

fn n(name: &str) -> Arc<TypeRef> {
    Arc::new(native(name, "example_extension").unwrap())
}

fn exact(reference: Arc<TypeRef>) -> Arc<TypeUse> {
    Arc::new(TypeUse::new(UseKind::Exact, Some(reference), None, vec![]).unwrap())
}

fn unmodeled(spelling: &str, reasons: &[Reason]) -> Arc<TypeUse> {
    Arc::new(TypeUse::new(UseKind::Unmodeled, None, Some(spelling), reasons.to_vec()).unwrap())
}

fn evidence(
    matchability: Matchability,
    exposure: Exposure,
    reasons: &[Reason],
    positions: &[i64],
) -> Result<Evidence, PyError> {
    Evidence::new(matchability, exposure, reasons.to_vec(), positions.to_vec())
}

fn exact_evidence() -> Arc<Evidence> {
    Arc::new(
        evidence(
            Matchability::ExactMatchable,
            Exposure::DirectSqlSurface,
            &[],
            &[0],
        )
        .unwrap(),
    )
}

fn unmodeled_evidence(reasons: &[Reason]) -> Arc<Evidence> {
    Arc::new(
        evidence(
            Matchability::CatalogedUnmodeled,
            Exposure::DirectSqlSurface,
            reasons,
            &[0],
        )
        .unwrap(),
    )
}

/// `_callable_declaration(name, input_types)`: an identity only when every input is exact.
fn declaration(name: &str, input_types: &[Arc<TypeUse>]) -> Arc<PostgreSQLCallableDeclaration> {
    let references: Vec<_> = input_types
        .iter()
        .filter_map(|type_use| type_use.exact_type.clone())
        .collect();
    let identity = (references.len() == input_types.len())
        .then(|| Arc::new(PostgreSQLCallableIdentity::new(name, references).unwrap()));
    Arc::new(PostgreSQLCallableDeclaration::new(name, input_types.to_vec(), identity).unwrap())
}

/// tests/test_project_extension_catalog_matchability.py::test_declaration_type_use_preserves_exact_or_unmodeled_shape_without_forgery
#[test]
fn test_declaration_type_use_preserves_exact_or_unmodeled_shape_without_forgery() {
    let exact_use = exact(b("text"));
    let array = unmodeled(" text[] ", &[Reason::UnsupportedTypeForm]);
    let modified = unmodeled(" vector(3) ", &[Reason::UnsupportedTypeForm]);
    let polymorphic = unmodeled(" anycompatiblearray ", &[Reason::PolymorphicOrPseudoType]);
    assert_eq!(UseKind::ALL, [UseKind::Exact, UseKind::Unmodeled]);
    let TypeUse {
        kind: _,
        exact_type: _,
        source_spelling: _,
        unmodeled_reasons: _,
    } = &*exact_use;
    assert_eq!(exact_use.exact_type, Some(b("text")));
    assert_eq!(exact_use.source_spelling, None);
    assert_eq!(array.source_spelling.as_deref(), Some(" text[] "));
    assert_eq!(modified.source_spelling.as_deref(), Some(" vector(3) "));
    assert_eq!(
        polymorphic.source_spelling.as_deref(),
        Some(" anycompatiblearray ")
    );
    assert!(
        array.exact_type.is_none()
            && modified.exact_type.is_none()
            && polymorphic.exact_type.is_none()
    );
    assert_ne!(
        unmodeled("t\u{fd}pe[]", &[Reason::UnsupportedTypeForm]),
        unmodeled("ty\u{301}pe[]", &[Reason::UnsupportedTypeForm])
    );
    assert_py_err!(
        TypeUse::new(UseKind::Exact, None, None, vec![]),
        ValueError,
        "requires an exact type"
    );
    assert_py_err!(
        TypeUse::new(UseKind::Exact, Some(b("text")), Some("text"), vec![]),
        ValueError,
        "forbids unmodeled data"
    );
    assert_py_err!(
        TypeUse::new(UseKind::Unmodeled, None, Some("text[]"), vec![]),
        ValueError,
        "requires reasons"
    );
}

/// tests/test_project_extension_catalog_matchability.py::test_matchability_exposure_and_source_evidence_are_orthogonal_and_fail_closed
///
/// `(True,)` and `{1, 2}` are type-enforced (`Vec<i64>`).
#[test]
fn test_matchability_exposure_and_source_evidence_are_orthogonal_and_fail_closed() {
    assert_eq!(
        Matchability::ALL,
        [
            Matchability::ExactMatchable,
            Matchability::CatalogedUnmodeled
        ]
    );
    assert_eq!(
        Exposure::ALL,
        [
            Exposure::DirectSqlSurface,
            Exposure::ImplementationSupport,
            Exposure::Unclassified
        ]
    );
    let exact_support = evidence(
        Matchability::ExactMatchable,
        Exposure::ImplementationSupport,
        &[],
        &[0],
    )
    .unwrap();
    let unmodeled_direct = evidence(
        Matchability::CatalogedUnmodeled,
        Exposure::DirectSqlSurface,
        &[Reason::UnsupportedTypeForm],
        &[2, 1, 2],
    )
    .unwrap();
    let unclassified = evidence(
        Matchability::ExactMatchable,
        Exposure::Unclassified,
        &[],
        &[0],
    )
    .unwrap();
    assert_eq!(exact_support.matchability, Matchability::ExactMatchable);
    assert_eq!(unmodeled_direct.exposure, Exposure::DirectSqlSurface);
    assert_eq!(unmodeled_direct.source_positions, [2, 1, 2]);
    assert_eq!(unclassified.exposure, Exposure::Unclassified);
    let exact = (Matchability::ExactMatchable, Exposure::DirectSqlSurface);
    assert_py_err!(
        evidence(exact.0, exact.1, &[Reason::DefaultArguments], &[0]),
        ValueError,
        "forbids unmodeled reasons"
    );
    assert_py_err!(
        evidence(Matchability::CatalogedUnmodeled, exact.1, &[], &[0]),
        ValueError,
        "requires reasons"
    );
    assert_py_err!(
        evidence(exact.0, exact.1, &[], &[-1]),
        ValueError,
        "non-negative exact integers"
    );
    assert_py_err!(
        evidence(exact.0, exact.1, &[], &[]),
        ValueError,
        "at least one source position"
    );
}

/// tests/test_project_extension_catalog_matchability.py::test_native_type_entry_preserves_physical_identity_and_optional_logical_mapping
///
/// The forbidden attributes are the exhaustive pattern.
#[test]
fn test_native_type_entry_preserves_physical_identity_and_optional_logical_mapping() {
    let unclassified = Arc::new(
        evidence(
            Matchability::ExactMatchable,
            Exposure::Unclassified,
            &[],
            &[0],
        )
        .unwrap(),
    );
    let entry = ExtensionNativeTypeCatalogEntry::new(
        n("native_vector"),
        Some(logical("Text")),
        unclassified,
    )
    .unwrap();
    let ExtensionNativeTypeCatalogEntry {
        type_identity: _,
        logical_mapping: _,
        evidence: _,
    } = &entry;
    assert_eq!(entry.type_identity.kind, RefKind::ExtensionNative);
    assert_eq!(
        entry.logical_mapping.as_ref().map(|mapping| mapping.kind),
        Some(RefKind::PiettoLogical)
    );
    assert_py_err!(
        ExtensionNativeTypeCatalogEntry::new(b("text"), None, exact_evidence()),
        ValueError,
        "EXTENSION_NATIVE"
    );
    assert_py_err!(
        ExtensionNativeTypeCatalogEntry::new(n("native_type"), Some(b("text")), exact_evidence()),
        ValueError,
        "PIETTO_LOGICAL"
    );
}

/// tests/test_project_extension_catalog_matchability.py::test_scalar_function_entry_preserves_semantic_metadata_and_conservative_shape
#[test]
fn test_scalar_function_entry_preserves_semantic_metadata_and_conservative_shape() {
    let text_use = exact(b("text"));
    let scalar =
        |declaration, result, null_call, volatility, parallel, flags: [bool; 4], evidence| {
            ExtensionScalarFunctionCatalogEntry::new(
                declaration,
                result,
                null_call,
                volatility,
                parallel,
                flags[0],
                flags[1],
                flags[2],
                flags[3],
                evidence,
            )
        };
    let exact_entry = scalar(
        declaration("normalize", std::slice::from_ref(&text_use)),
        text_use.clone(),
        NullCall::Strict,
        Volatility::Immutable,
        Parallel::Safe,
        [false; 4],
        exact_evidence(),
    )
    .unwrap();
    let ExtensionScalarFunctionCatalogEntry {
        declaration: _,
        result_type: _,
        null_call_behavior: _,
        volatility: _,
        parallel_safety: _,
        has_default_arguments: _,
        is_variadic: _,
        returns_set: _,
        has_polymorphic_or_pseudo_types: _,
        evidence: _,
    } = &exact_entry;
    assert_eq!(
        exact_entry.declaration.identity,
        Some(Arc::new(
            PostgreSQLCallableIdentity::new("normalize", vec![b("text")]).unwrap()
        ))
    );
    assert_eq!(
        NullCall::ALL,
        [
            NullCall::Unknown,
            NullCall::CalledOnNullInput,
            NullCall::Strict
        ]
    );
    assert_eq!(
        Volatility::ALL,
        [
            Volatility::Unknown,
            Volatility::Immutable,
            Volatility::Stable,
            Volatility::Volatile
        ]
    );
    assert_eq!(
        Parallel::ALL,
        [
            Parallel::Unknown,
            Parallel::Unsafe,
            Parallel::Restricted,
            Parallel::Safe
        ]
    );
    let reasons = [
        Reason::UnsupportedTypeForm,
        Reason::TableOrCompositeReturn,
        Reason::DefaultArguments,
        Reason::VariadicArguments,
        Reason::SetReturning,
        Reason::PolymorphicOrPseudoType,
    ];
    let complex = scalar(
        declaration(
            "complex",
            &[unmodeled("text[]", &[Reason::UnsupportedTypeForm])],
        ),
        unmodeled("record", &[Reason::TableOrCompositeReturn]),
        NullCall::Unknown,
        Volatility::Unknown,
        Parallel::Unknown,
        [true; 4],
        unmodeled_evidence(&reasons),
    )
    .unwrap();
    assert_eq!(complex.declaration.identity, None);
    assert_eq!(complex.evidence.unmodeled_reasons, reasons);
    assert_py_err!(
        scalar(
            declaration("defaulted", std::slice::from_ref(&text_use)),
            text_use.clone(),
            NullCall::Unknown,
            Volatility::Unknown,
            Parallel::Unknown,
            [true, false, false, false],
            exact_evidence(),
        ),
        ValueError,
        "cannot be exact-matchable"
    );
}

/// tests/test_project_extension_catalog_matchability.py::test_aggregate_entry_distinguishes_ordinary_ordered_and_hypothetical_forms
///
/// The forbidden attributes are the exhaustive pattern.
#[test]
fn test_aggregate_entry_distinguishes_ordinary_ordered_and_hypothetical_forms() {
    let value = exact(b("int8"));
    let aggregate = |kind, name, parallel, direct, evidence| {
        ExtensionAggregateCatalogEntry::new(
            kind,
            declaration(name, std::slice::from_ref(&value)),
            value.clone(),
            parallel,
            direct,
            false,
            evidence,
        )
    };
    let ordinary = aggregate(
        AggregateKind::Ordinary,
        "sum",
        Parallel::Safe,
        false,
        exact_evidence(),
    )
    .unwrap();
    assert_eq!(
        AggregateKind::ALL,
        [
            AggregateKind::Ordinary,
            AggregateKind::OrderedSet,
            AggregateKind::HypotheticalSet
        ]
    );
    assert_eq!(ordinary.evidence.matchability, Matchability::ExactMatchable);
    let ExtensionAggregateCatalogEntry {
        kind: _,
        declaration: _,
        result_type: _,
        parallel_safety: _,
        has_direct_arguments: _,
        is_variadic: _,
        evidence: _,
    } = &ordinary;
    for kind in [AggregateKind::OrderedSet, AggregateKind::HypotheticalSet] {
        let reasons = [
            Reason::OrderedSetOrHypotheticalSetAggregate,
            Reason::DirectArguments,
        ];
        let entry = aggregate(
            kind,
            "rank_like",
            Parallel::Unknown,
            true,
            unmodeled_evidence(&reasons),
        )
        .unwrap();
        assert_eq!(entry.kind, kind);
    }
    assert_py_err!(
        aggregate(
            AggregateKind::OrderedSet,
            "ordered",
            Parallel::Unknown,
            false,
            exact_evidence()
        ),
        ValueError,
        "cannot be exact-matchable"
    );
}

/// tests/test_project_extension_catalog_matchability.py::test_five_entry_families_are_private_frozen_typed_and_non_executable
///
/// Type-enforced (Q1): dataclass/frozen/slots and `evidence.exposure = ...`
/// through `Arc`; the module-surface absence pins are Python surface.
#[test]
fn test_five_entry_families_are_private_frozen_typed_and_non_executable() {
    let Evidence {
        matchability: _,
        exposure: _,
        unmodeled_reasons: _,
        source_positions: _,
    } = &*exact_evidence();
}

/// tests/test_project_extension_catalog_matchability.py::test_slice2_slice3_and_phase56_predecessors_remain_exact
#[test]
fn test_slice2_slice3_and_phase56_predecessors_remain_exact() {
    assert_extension_signature_predecessor_posture(&synthetic_extension_key(None, None));
}
