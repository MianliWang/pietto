use std::collections::{BTreeMap, BTreeSet};

use pietto_observe::semantic::extension_catalog_pure_boundary::{
    ExtensionCatalogPureOutcome, ExtensionCatalogPureStatus, evaluate_extension_catalog_document,
    extension_catalog_pure_text,
};
use pyvalue::PyStr;

use crate::forge_l5fp_front1::common;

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

/// tests/test_harness_extension_catalog_differential.py::test_portable_carriers_and_outcome_invariants_are_exact
///
/// The field orders are type-enforced (plain structs, fields in Python's order). The inspection
/// outcome's half retired with that boundary (PC2.09).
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
}

/// tests/test_harness_extension_catalog_differential.py::test_differential_corpus_counts_histogram_oracles_and_digest_are_frozen
///
/// The catalog boundary's 19 vectors; the inspection boundary's 28 and the digest over both
/// boundaries retired with the inspection boundary (PC2.09).
#[test]
fn test_differential_corpus_counts_histogram_oracles_and_digest_are_frozen() {
    let rows = common::extension_rows();
    common::check_vector_shape(&rows);
    assert_eq!(rows.len(), 19);
    assert!(rows.iter().all(|row| row.matched));
    let accepted = rows.iter().filter(|row| row.status() == "ok").count();
    assert_eq!((accepted, rows.len() - accepted), (4, 15));
    let mut boundaries = BTreeMap::new();
    let mut statuses = BTreeMap::new();
    for row in &rows {
        *boundaries.entry(row.vector.boundary.as_str()).or_insert(0) += 1;
        *statuses.entry(row.status()).or_insert(0) += 1;
    }
    assert_eq!(boundaries, BTreeMap::from([("catalog", 19)]));
    assert_eq!(
        statuses,
        BTreeMap::from([
            ("ok", 4),
            ("missing_root", 1),
            ("unknown_format_marker", 1),
            ("unknown_value_tag", 1),
            ("value_shape_mismatch", 1),
            ("integer_out_of_range", 1),
            ("unknown_enumeration", 1),
            ("section_order_violation", 1),
            ("ordinal_sequence_violation", 1),
            ("child_count_mismatch", 1),
            ("inconsistent_family_identity", 1),
            ("inconsistent_entry_group", 1),
            ("inconsistent_completeness_link", 1),
            ("trailing_item", 1),
            ("record_schema_mismatch", 1),
            ("missing_required_section", 1),
        ])
    );
    let covered: BTreeSet<&str> = rows.iter().map(common::Row::status).collect();
    assert_eq!(covered, catalog_statuses());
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
