use pietto_observe::_project::capability_pure_boundary::{
    CAPABILITY_PURE_ABSENT, CapabilityPureOutcome, CapabilityPureStatus, CapabilityPureTag, CapabilityPureValue,
    capability_pure_text, encode_capability_pure_value,
};
use pyvalue::PyStr;

use crate::forge_l5fp_front1::common;

const EXPECTED_CORPUS_DIGEST: &str = "8453c3babda888b105f37f667f5fadf3a12aa68ca9a561bda98e5f6b6604a69e";

/// tests/test_harness_capability_differential.py::test_portable_carriers_tags_and_outcomes_are_exact
///
/// `__slots__`, the field order and `integer=True` (TypeError) are type-enforced: the carriers are
/// plain structs whose `integer` is `Option<i128>`; the tag order is `CapabilityPureTag`'s declaration
/// order (Text, Enumeration, Integer, Boolean, Absent).
#[test]
fn test_portable_carriers_tags_and_outcomes_are_exact() {
    assert_eq!(encode_capability_pure_value(&capability_pure_text(PyStr::from(""))).unwrap(), "s:");
    assert_eq!(encode_capability_pure_value(&CAPABILITY_PURE_ABSENT).unwrap(), "n:");
    assert_eq!(
        encode_capability_pure_value(&capability_pure_text(PyStr::from("a\\\tb\nc\rd\x01\x7f雪"))).unwrap(),
        "s:a\\\\\\tb\\nc\\rd\\x01\\x7f雪"
    );
    let boolean =
        CapabilityPureValue { tag: CapabilityPureTag::Boolean, boolean: Some(true), ..CAPABILITY_PURE_ABSENT };
    assert_eq!(encode_capability_pure_value(&boolean).unwrap(), "b:true");
    let ok = CapabilityPureOutcome {
        status: CapabilityPureStatus::Ok,
        canonical_bytes: None,
        record_position: None,
        field_position: None,
    };
    let error = ok.__post_init__().unwrap_err();
    assert_eq!(
        (error.kind.name(), error.message.as_str()),
        ("ValueError", "Accepted capability outcomes require canonical bytes")
    );
    let forged = CapabilityPureOutcome {
        status: CapabilityPureStatus::UnknownRecordKind,
        canonical_bytes: Some(b"forged\n".to_vec()),
        ..ok
    };
    let error = forged.__post_init__().unwrap_err();
    assert_eq!(
        (error.kind.name(), error.message.as_str()),
        ("ValueError", "Rejected capability outcomes carry no canonical bytes")
    );
}

/// tests/test_harness_capability_differential.py::test_frozen_corpus_matches_literal_oracles_and_digest
#[test]
fn test_frozen_corpus_matches_literal_oracles_and_digest() {
    let rows = common::capability_rows();
    common::check_vector_shape(&rows);
    assert_eq!(rows.len(), 125);
    assert!(rows.iter().all(|row| row.matched));
    let accepted = rows.iter().filter(|row| row.status() == "ok").count();
    assert_eq!((accepted, rows.len() - accepted), (16, 109));
    for row in &rows {
        let evaluation = row.status() == "ok";
        assert_eq!(
            row.vector.classification,
            if evaluation { "portable_evaluation" } else { "portable_rejection" },
            "{}",
            row.vector.id
        );
    }
    assert_eq!(common::capability_digest(&rows), EXPECTED_CORPUS_DIGEST);
}

/// tests/test_harness_capability_differential.py::test_corpus_covers_required_capability_matrix_and_rejections
#[test]
fn test_corpus_covers_required_capability_matrix_and_rejections() {
    let purposes: std::collections::HashSet<String> =
        common::vectors("capability").into_iter().flat_map(|vector| vector.purposes).collect();
    let required = [
        "undeclared",
        "declared_empty",
        "root_package",
        "dependency_package",
        "satisfied",
        "unsupported",
        "absent",
        "unknown",
        "conflict",
        "blocked",
        "multiple_requirements",
        "multiple_targets",
        "rectangular_matrix",
        "sibling_overlays",
        "overlay_dependency_chain",
        "compiler_availability",
        "project_availability",
        "unicode",
        "control_characters",
        "escaping",
        "optional_absence",
        "ordered_target_conflict",
        "ordered_provider_conflict",
        "empty_document",
        "missing_inspection_header",
        "unknown_record_kind",
        "wrong_format_marker",
        "missing_field",
        "extra_field",
        "wrong_field_order",
        "wrong_scalar_tag",
        "malformed_absent_payload",
        "malformed_boolean_payload",
        "negative_integer",
        "integer_out_of_range",
        "unknown_enumeration",
        "trailing_record",
        "target_count_mismatch",
        "requirement_count_mismatch",
        "operand_count_mismatch",
        "cell_count_mismatch",
        "missing_base_projection",
        "supplied_overlay_count_mismatch",
        "dependency_profile_count_mismatch",
        "availability_count_mismatch",
        "availability_owner_path_relation",
        "duplicate_availability_owner_position",
        "sparse_availability_owner_position",
        "availability_owner_partition_order",
        "blocker_count_mismatch",
        "blocker_bucket_state",
        "blocker_availability_owner_position",
        "blocked_cell_fake_check",
        "checked_cell_requires_check",
        "target_occurrence_count_mismatch",
        "found_lookup_posture",
        "absent_lookup_posture",
        "unknown_lookup_posture",
        "conflict_lookup_posture",
        "provider_completeness_posture",
        "fact_operand_count_mismatch",
        "evidence_count_mismatch",
        "disposition_posture",
        "invalid_evidence_source",
        "malformed_optional_scope",
    ];
    let missing: Vec<&str> = required.into_iter().filter(|purpose| !purposes.contains(*purpose)).collect();
    assert!(missing.is_empty(), "uncovered purposes: {missing:?}");
}

/// tests/test_harness_capability_differential.py::test_rejections_are_normalized_and_never_echo_or_carry_bytes
#[test]
fn test_rejections_are_normalized_and_never_echo_or_carry_bytes() {
    for row in common::capability_rows() {
        if row.status() == "ok" {
            continue;
        }
        assert!(row.bytes().is_none(), "{}", row.vector.id);
        let (record, field) = row.coordinates();
        let rendered = format!("{}|{record}|{field}", row.status());
        for echo in ["pietto.capability", "winner", "/"] {
            assert!(!rendered.contains(echo), "{rendered}");
        }
    }
}

/// tests/test_harness_capability_differential.py::test_pure_evaluator_has_no_ambient_dependency
#[test]
fn test_pure_evaluator_has_no_ambient_dependency() {
    common::assert_no_ambient_api(include_str!("../../src/_project/capability_pure_boundary.rs"));
    assert!(common::capability_rows().iter().all(|row| row.matched));
}
