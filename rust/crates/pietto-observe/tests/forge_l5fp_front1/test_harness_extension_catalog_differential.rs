use std::collections::{BTreeMap, BTreeSet};

use pietto_observe::_project::extension_catalog_inspection_pure_boundary::{
    ExtensionCatalogInspectionPureOutcome, ExtensionCatalogInspectionPureStatus,
};
use pietto_observe::semantic::extension_catalog_pure_boundary::{
    ExtensionCatalogPureOutcome, ExtensionCatalogPureStatus, evaluate_extension_catalog_document,
    extension_catalog_pure_text,
};
use pyvalue::PyStr;

use crate::forge_l5fp_front1::common;

pub const EXPECTED_CORPUS_DIGEST: &str = "2cad48b2f2a1e8d55ae4b685408ffcf909fd01abe233068a5c5643d486976244";

/// Every `ExtensionCatalogPureStatus` value; the match keeps the list exhaustive.
pub fn catalog_statuses() -> BTreeSet<&'static str> {
    use ExtensionCatalogPureStatus as S;
    let all = [
        S::Ok,
        S::MissingRoot,
        S::UnknownFormatMarker,
        S::UnknownValueTag,
        S::ValueShapeMismatch,
        S::IntegerOutOfRange,
        S::UnknownEnumeration,
        S::RecordSchemaMismatch,
        S::MissingRequiredSection,
        S::SectionOrderViolation,
        S::OrdinalSequenceViolation,
        S::ChildCountMismatch,
        S::InconsistentFamilyIdentity,
        S::InconsistentEntryGroup,
        S::InconsistentCompletenessLink,
        S::TrailingItem,
    ];
    for status in all {
        match status {
            S::Ok
            | S::MissingRoot
            | S::UnknownFormatMarker
            | S::UnknownValueTag
            | S::ValueShapeMismatch
            | S::IntegerOutOfRange
            | S::UnknownEnumeration
            | S::RecordSchemaMismatch
            | S::MissingRequiredSection
            | S::SectionOrderViolation
            | S::OrdinalSequenceViolation
            | S::ChildCountMismatch
            | S::InconsistentFamilyIdentity
            | S::InconsistentEntryGroup
            | S::InconsistentCompletenessLink
            | S::TrailingItem => (),
        }
    }
    all.into_iter().map(S::value).collect()
}

/// Every `ExtensionCatalogInspectionPureStatus` value; the match keeps the list exhaustive.
pub fn inspection_statuses() -> BTreeSet<&'static str> {
    use ExtensionCatalogInspectionPureStatus as S;
    let all = [
        S::Ok,
        S::MissingRoot,
        S::UnknownFormatMarker,
        S::UnknownValueTag,
        S::ValueShapeMismatch,
        S::IntegerOutOfRange,
        S::UnknownEnumeration,
        S::TupleSchemaMismatch,
        S::SectionOrderViolation,
        S::OrdinalSequenceViolation,
        S::ChildCountMismatch,
        S::InvalidSha256,
        S::DanglingPositionalLink,
        S::InconsistentFamilyIdentity,
        S::InconsistentEntryGroup,
        S::InconsistentCompletenessLink,
        S::InconsistentSelectionLink,
        S::InconsistentProviderResult,
        S::TrailingItem,
    ];
    for status in all {
        match status {
            S::Ok
            | S::MissingRoot
            | S::UnknownFormatMarker
            | S::UnknownValueTag
            | S::ValueShapeMismatch
            | S::IntegerOutOfRange
            | S::UnknownEnumeration
            | S::TupleSchemaMismatch
            | S::SectionOrderViolation
            | S::OrdinalSequenceViolation
            | S::ChildCountMismatch
            | S::InvalidSha256
            | S::DanglingPositionalLink
            | S::InconsistentFamilyIdentity
            | S::InconsistentEntryGroup
            | S::InconsistentCompletenessLink
            | S::InconsistentSelectionLink
            | S::InconsistentProviderResult
            | S::TrailingItem => (),
        }
    }
    all.into_iter().map(S::value).collect()
}

/// tests/test_harness_extension_catalog_differential.py::test_portable_carriers_and_outcome_invariants_are_exact
///
/// The field orders are type-enforced (plain structs, fields in Python's order).
#[test]
fn test_portable_carriers_and_outcome_invariants_are_exact() {
    let ok = ExtensionCatalogPureOutcome {
        status: ExtensionCatalogPureStatus::Ok,
        canonical_bytes: None,
        item_position: None,
        field_position: None,
    };
    let error = ok.__post_init__().unwrap_err();
    assert_eq!(
        (error.kind.name(), error.message.as_str()),
        ("ValueError", "Accepted catalog outcomes require canonical bytes")
    );
    let forged = ExtensionCatalogInspectionPureOutcome {
        status: ExtensionCatalogInspectionPureStatus::MissingRoot,
        canonical_bytes: Some(b"forged".to_vec()),
        item_position: None,
        field_position: None,
    };
    let error = forged.__post_init__().unwrap_err();
    assert_eq!(
        (error.kind.name(), error.message.as_str()),
        ("ValueError", "Rejected inspection outcomes carry no canonical bytes")
    );
}

/// tests/test_harness_extension_catalog_differential.py::test_differential_corpus_counts_histogram_oracles_and_digest_are_frozen
#[test]
fn test_differential_corpus_counts_histogram_oracles_and_digest_are_frozen() {
    let rows = common::extension_rows();
    common::check_vector_shape(&rows);
    assert_eq!(rows.len(), 47);
    assert!(rows.iter().all(|row| row.matched));
    let accepted = rows.iter().filter(|row| row.status() == "ok").count();
    assert_eq!((accepted, rows.len() - accepted), (14, 33));
    let mut boundaries = BTreeMap::new();
    let mut statuses = BTreeMap::new();
    for row in &rows {
        *boundaries.entry(row.vector.boundary.as_str()).or_insert(0) += 1;
        *statuses.entry(row.status()).or_insert(0) += 1;
    }
    assert_eq!(boundaries, BTreeMap::from([("catalog", 19), ("inspection", 28)]));
    assert_eq!(
        statuses,
        BTreeMap::from([
            ("ok", 14),
            ("missing_root", 2),
            ("unknown_format_marker", 2),
            ("unknown_value_tag", 2),
            ("value_shape_mismatch", 2),
            ("integer_out_of_range", 2),
            ("unknown_enumeration", 2),
            ("section_order_violation", 2),
            ("ordinal_sequence_violation", 2),
            ("child_count_mismatch", 2),
            ("inconsistent_family_identity", 2),
            ("inconsistent_entry_group", 2),
            ("inconsistent_completeness_link", 2),
            ("trailing_item", 2),
            ("record_schema_mismatch", 1),
            ("missing_required_section", 1),
            ("tuple_schema_mismatch", 1),
            ("invalid_sha256", 1),
            ("dangling_positional_link", 1),
            ("inconsistent_selection_link", 1),
            ("inconsistent_provider_result", 1),
        ])
    );
    assert_eq!(common::extension_digest(&rows), EXPECTED_CORPUS_DIGEST);
    let covered = |boundary: &str| -> BTreeSet<&str> {
        rows.iter().filter(|row| row.vector.boundary == boundary).map(common::Row::status).collect()
    };
    assert_eq!(covered("catalog"), catalog_statuses());
    assert_eq!(covered("inspection"), inspection_statuses());
}

/// tests/test_harness_extension_catalog_differential.py::test_rejections_are_bounded_and_carry_no_bytes
#[test]
fn test_rejections_are_bounded_and_carry_no_bytes() {
    for row in common::extension_rows() {
        if row.status() == "ok" {
            continue;
        }
        assert!(row.bytes().is_none(), "{}", row.vector.id);
        let (item, field) = row.coordinates();
        let rendered = format!("{}|{item}|{field}", row.status());
        assert!(!rendered.contains("pietto.") && !rendered.contains('/'), "{rendered}");
    }
}

/// tests/test_harness_extension_catalog_differential.py::test_pure_evaluators_use_no_ambient_state
#[test]
fn test_pure_evaluators_use_no_ambient_state() {
    common::assert_no_ambient_api(include_str!("../../src/semantic/extension_catalog_pure_boundary.rs"));
    common::assert_no_ambient_api(include_str!("../../src/_project/extension_catalog_inspection_pure_boundary.rs"));
    assert!(common::extension_rows().iter().all(|row| row.matched));
}

/// tests/test_harness_extension_catalog_differential.py::test_nested_catalog_schema_errors_are_bounded_not_exceptions
#[test]
fn test_nested_catalog_schema_errors_are_bounded_not_exceptions() {
    // `vectors._accepted_catalog_documents()[0]` is the corpus vector `catalog_minimal`.
    let (_, mut document) =
        common::catalog_documents().into_iter().find(|(id, _)| id == "catalog_minimal").expect("catalog_minimal");
    let metadata = &mut document.root.as_mut().expect("root").items[1];
    let mut forged = 0;
    for field in &mut metadata.fields {
        if field.key.as_str() == Some("catalog") {
            field.value = extension_catalog_pure_text(PyStr::from("not-a-reference"));
            forged += 1;
        }
    }
    assert_eq!(forged, 1);
    let outcome = evaluate_extension_catalog_document(&document).expect("a bounded outcome, not an exception");
    assert_eq!(outcome.status, ExtensionCatalogPureStatus::RecordSchemaMismatch);
    assert!(outcome.canonical_bytes.is_none());
}
