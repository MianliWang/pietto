//! Ports of the positive tests of Pietto's
//! `tests/test_semantic_rust_ready_pure_boundaries_differential_vectors.py`: real
//! projects' inspection documents and identity buckets (`fixtures/module_ports.vectors`,
//! dumped from 0.2.3 by the sandbox's `stage2/prep/l5tsem3/module_ports.py`),
//! record-level corruption, payload framing, tokens, escaping and integers.

use crate::support;

use pietto_observe::_project::module_pure_boundary::{
    PURE_ABSENT, ProjectPureDocument, ProjectPureField, ProjectPureOutcome, ProjectPureRecord, ProjectPureStatus,
    ProjectPureTag, ProjectPureValue, encode_pure_value, escape_pure_text, evaluate_pure_document, pure_boolean,
    pure_enumeration, pure_integer, pure_text,
};
use pyvalue::PyStr;
use support::{Case, Expected, RawRecord};

fn tag(value: &str) -> ProjectPureTag {
    match value {
        "s" => ProjectPureTag::Text,
        "i" => ProjectPureTag::Integer,
        "e" => ProjectPureTag::Enumeration,
        "b" => ProjectPureTag::Boolean,
        "n" => ProjectPureTag::Absent,
        other => panic!("unknown module tag {other:?}"),
    }
}

fn records(raw: &[RawRecord]) -> Vec<ProjectPureRecord> {
    raw.iter()
        .map(|record| ProjectPureRecord {
            kind: record.kind.clone(),
            fields: record
                .fields
                .iter()
                .map(|field| ProjectPureField {
                    key: field.key.clone(),
                    value: ProjectPureValue {
                        tag: tag(&field.tag),
                        text: field.text.clone(),
                        integer: field.integer,
                        boolean: field.boolean,
                    },
                })
                .collect(),
        })
        .collect()
}

fn evaluate(records: Vec<ProjectPureRecord>) -> ProjectPureOutcome {
    evaluate_pure_document(&ProjectPureDocument { records }).expect("a typed document never raises")
}

fn expected(case: &Case) -> Expected {
    let outcome = evaluate(records(&case.records));
    Expected::Outcome {
        status: outcome.status.value().to_owned(),
        record: outcome.record_position,
        field: outcome.field_position,
        bytes: outcome.canonical_bytes,
    }
}

fn ports() -> Vec<Case> {
    support::dumps("module_ports").remove(0).1
}

/// `test_canonical_bytes_of_real_projects_reproduce_through_the_pure_boundary`,
/// `test_declared_key_orders_match_the_real_canonical_payload_exactly`,
/// `test_declared_section_order_matches_the_canonical_projection_order`.
#[test]
fn real_projects_and_identity_buckets_match_the_oracle() {
    support::check("module_ports", expected);
}

/// `test_record_level_corruption_fails_closed_and_content_only_moves_bytes`.
#[test]
fn record_level_corruption_fails_closed_and_content_only_moves_bytes() {
    let mut accepted_drops = 0;
    for case in ports().iter().filter(|case| case.id.starts_with("real_")) {
        let records = records(&case.records);
        let published = evaluate(records.clone()).canonical_bytes.expect("a real document is accepted");
        for position in 0..records.len() {
            let mut duplicated = records.clone();
            duplicated.insert(position, records[position].clone());
            assert_ne!(evaluate(duplicated).status, ProjectPureStatus::Ok, "{} dup {position}", case.id);
            if position + 1 < records.len() {
                let mut swapped = records.clone();
                swapped.swap(position, position + 1);
                assert_ne!(evaluate(swapped).status, ProjectPureStatus::Ok, "{} swap {position}", case.id);
            }
            let mut dropped = records.clone();
            dropped.remove(position);
            let outcome = evaluate(dropped);
            if outcome.status == ProjectPureStatus::Ok {
                // The tail of a section without a declared count is a different valid document.
                accepted_drops += 1;
                assert_ne!(outcome.canonical_bytes.as_ref(), Some(&published), "{} drop {position}", case.id);
            }
        }
    }
    assert!(accepted_drops > 0);
}

/// `test_repeated_identity_buckets_remain_bounded_and_linear`.
#[test]
fn identity_buckets_grow_linearly() {
    let measurements: Vec<(usize, usize)> = ports()
        .iter()
        .filter(|case| case.id.starts_with("bucket_"))
        .map(|case| {
            let outcome = evaluate(records(&case.records));
            assert_eq!(outcome.status, ProjectPureStatus::Ok, "{}", case.id);
            (case.records.len(), outcome.canonical_bytes.expect("bytes").len())
        })
        .collect();
    assert_eq!(measurements.len(), 5);
    for pair in measurements.windows(2) {
        let ((records, payload), (next_records, next_payload)) = (pair[0], pair[1]);
        assert!(next_records < 2 * records + 2);
        assert!(next_payload < 2 * payload + 512);
    }
}

/// `test_canonical_payload_always_ends_with_exactly_one_newline`.
#[test]
fn accepted_payloads_end_with_exactly_one_newline() {
    let cases = support::dumps("module").remove(0).1.into_iter().chain(ports());
    let mut accepted = 0;
    for case in cases {
        let outcome = evaluate(records(&case.records));
        if outcome.status != ProjectPureStatus::Ok {
            continue;
        }
        accepted += 1;
        let payload = outcome.canonical_bytes.expect("bytes");
        assert!(payload.ends_with(b"\n") && !payload.ends_with(b"\n\n"), "{}", case.id);
        assert_eq!(payload.iter().filter(|&&b| b == b'\n').count(), case.records.len(), "{}", case.id);
    }
    assert!(accepted > 0);
}

fn text(value: &str) -> PyStr {
    PyStr::from(value)
}

fn code_point(value: u32) -> PyStr {
    PyStr::from_code_points([value]).expect("a code point")
}

/// `test_token_encoding_covers_every_declared_tag_exactly`,
/// `test_integer_payloads_are_canonical_non_negative_decimal`.
#[test]
fn tokens_and_integers_are_canonical() {
    assert_eq!(encode_pure_value(&pure_text(text("value"))).unwrap(), "s:value");
    assert_eq!(encode_pure_value(&pure_enumeration(text("concrete"))).unwrap(), "e:concrete");
    assert_eq!(encode_pure_value(&pure_integer(0)).unwrap(), "i:0");
    assert_eq!(encode_pure_value(&pure_integer(1024)).unwrap(), "i:1024");
    assert_eq!(encode_pure_value(&pure_boolean(true)).unwrap(), "b:true");
    assert_eq!(encode_pure_value(&pure_boolean(false)).unwrap(), "b:false");
    assert_eq!(encode_pure_value(&PURE_ABSENT).unwrap(), "n:");
    let tags = [
        ProjectPureTag::Text,
        ProjectPureTag::Integer,
        ProjectPureTag::Boolean,
        ProjectPureTag::Enumeration,
        ProjectPureTag::Absent,
    ];
    assert_eq!(tags.map(ProjectPureTag::value), ["s", "i", "b", "e", "n"]);
    for value in [0, 1, 9, 10, 4_294_967_295] {
        assert_eq!(encode_pure_value(&pure_integer(value)).unwrap(), format!("i:{value}"));
    }
    assert!(encode_pure_value(&pure_integer(-1)).unwrap_err().contains("non-negative"));
}

/// `test_escaping_covers_control_characters_delete_and_backslash`,
/// `test_escaping_covers_the_complete_surrogate_range_and_stays_utf8`.
#[test]
fn escaping_is_total_over_controls_delete_backslash_and_surrogates() {
    for (raw, escaped) in [
        ("plain", "plain"),
        ("a\\b", "a\\\\b"),
        ("a\tb", "a\\tb"),
        ("a\nb", "a\\nb"),
        ("a\rb", "a\\rb"),
        ("a\x00b", "a\\x00b"),
        ("a\x1fb", "a\\x1fb"),
        ("a\x7fb", "a\\x7fb"),
        ("é模", "é模"),
    ] {
        assert_eq!(escape_pure_text(&text(raw)), escaped, "{raw:?}");
    }
    for value in 0..0x20 {
        let rendered = escape_pure_text(&code_point(value));
        assert_ne!(rendered, char::from_u32(value).unwrap().to_string());
        assert!(!rendered.contains('\t') && !rendered.contains('\n'));
    }
    for value in [0xD800, 0xDC00, 0xDCFF, 0xDFFF] {
        assert_eq!(escape_pure_text(&code_point(value)), format!("\\u{value:04x}"));
    }
}
