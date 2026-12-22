//! `tests/test_results_text.py`: Text authority and Unicode bounds without Arrow.

use std::sync::Arc;

use pietto_results::_project::project_arrow_result::{
    _base_charge, _text_bytes, _text_widths, _value, BatchLimits, IntegerWidthRequest,
    TextOffsetWidthRequest, Value,
};
use pietto_results::_project::project_result_binding::verify_producer_binding;

use crate::forge::{
    Fixture, Policy, TARGETS, TEXT_LABELS, code_points, int, s, text_fixture, text_observation,
};

/// `TEXT_VALUES`, `TEXT_HEX`, `TEXT_LENGTHS`.
const TEXT: [(&str, &str, usize); 13] = [
    ("", "", 0),
    ("a", "61", 1),
    ("A", "41", 1),
    ("中", "e4b8ad", 1),
    ("😀", "f09f9880", 1),
    ("é", "c3a9", 1),
    ("e\u{301}", "65cc81", 2),
    ("x", "78", 1),
    ("x ", "7820", 2),
    (" \t", "2009", 2),
    ("repeat", "726570656174", 6),
    ("repeat", "726570656174", 6),
    ("abcdef中😀", "616263646566e4b8adf09f9880", 8),
];

fn requests(fixture: &Fixture, bits: i64) -> Vec<Option<Arc<TextOffsetWidthRequest>>> {
    (fixture.producer.fields.iter().enumerate())
        .map(|(i, b)| {
            (i < 2).then(|| {
                Arc::new(TextOffsetWidthRequest {
                    field: b.field().clone(),
                    bits,
                })
            })
        })
        .collect()
}

/// tests/test_results_text.py::test_real_text_source_projection_and_independent_descriptors
#[test]
fn test_real_text_source_projection_and_independent_descriptors() {
    for target in TARGETS {
        let f = text_fixture("text_real", target, true, 8);
        verify_producer_binding(&f.producer, &f.contract, &f.artifact).expect("verified");
        let labels: Vec<&str> = (f.producer.fields.iter())
            .map(|b| b.field().label.as_str())
            .collect();
        assert_eq!(labels, TEXT_LABELS);
        let kinds: Vec<&str> = (0..5)
            .map(|i| f.field(i).field.canonical().expect("scalar").name.as_str())
            .collect();
        assert_eq!(kinds, ["Text", "Text", "Int", "Bool", "Float"]);
        for i in 0..2 {
            let o = &f.field(i).observation;
            assert!(o.lower.is_none() && o.upper.is_none());
            assert_eq!((o.domain.as_str(), o.carrier.as_str()), ("text", "str"));
            assert_eq!(o.text, Some(text_observation(target, 8, 8)));
        }
        let widths = _text_widths(&f.producer, &None).expect("widths");
        assert_eq!(widths, [Some(32), Some(32), None, None, None]);
        let widths = _text_widths(&f.producer, &Some(requests(&f, 64))).expect("widths");
        assert_eq!(widths, [Some(64), Some(64), None, None, None]);
        Policy::default()
            .bind(&f.producer)
            .expect("arrow-rs is linked");
    }
}

/// tests/test_results_text.py::test_complete_text_observation_checked_before_arrow
///
/// `max_characters=True`, `max_characters=8.0` and `storage_length=True` are type-enforced:
/// `TextObservation::max_characters` and `storage_length` are `Option<i64>`.
#[test]
fn test_complete_text_observation_checked_before_arrow() {
    type Change = fn(&mut pietto_results::_project::project_result_binding::TextObservation);
    let changes: [Change; 6] = [
        |t| t.max_characters = Some(7),
        |t| t.max_characters = None,
        |t| t.encoding = "ASCII".to_owned(),
        |t| t.collation = "other".to_owned(),
        |t| t.padding = "PAD SPACE".to_owned(),
        |t| t.storage_length = Some(7),
    ];
    for target in TARGETS {
        let f = text_fixture("text_observation", target, true, 8);
        for change in changes {
            let mut observed = f.observations();
            change(observed[0].text.as_mut().expect("text"));
            assert_py_err!(f.bind(&observed), ResultError, "PRODUCER_OBSERVATION");
        }
        verify_producer_binding(&f.producer, &f.contract, &f.artifact).expect("verified");
    }
}

/// tests/test_results_text.py::test_text_requires_exact_str_and_codepoint_domain
///
/// `bytearray`, `memoryview`, a `str` subclass and a coercible object are `Value::Other`.
#[test]
fn test_text_requires_exact_str_and_codepoint_domain() {
    for target in TARGETS {
        let f = text_fixture("text_exact", target, true, 8);
        let leaf = f.field(0).leaf();
        for value in [
            Value::Bytes(b"a".to_vec()),
            Value::Other,
            int(1),
            Value::Bool(true),
            Value::Float(1.0),
            s("abcdef中😀x"),
        ] {
            assert_py_err!(_value(&value, &leaf, false), ResultError, "VALUE_DOMAIN");
        }
    }
}

/// tests/test_results_text.py::test_unicode_exact_sequence_and_strict_bounded_utf8
#[test]
fn test_unicode_exact_sequence_and_strict_bounded_utf8() {
    for target in TARGETS {
        let f = text_fixture("text_unicode", target, true, 8);
        let leaf = f.field(0).leaf();
        for (text, hex, characters) in TEXT {
            let value = s(text);
            assert!(matches!(_value(&value, &leaf, false), Ok(Value::Str(v)) if v == text));
            assert_eq!(text.chars().count(), characters);
            let size = hex.len() as i64 / 2;
            let Value::Str(py) = &value else {
                unreachable!()
            };
            assert_eq!(_text_bytes(py, size).expect("fits"), size);
            if !text.is_empty() {
                assert_py_err!(_text_bytes(py, size - 1), ResultError, "LIMIT");
            }
        }
        for bad in [&[0xD800][..], &[0xDFFF], &[0x61, 0xD800, 0x7A]] {
            assert_py_err!(
                _text_bytes(&code_points(bad), 64),
                ResultError,
                "VALUE_DOMAIN"
            );
        }
        assert_py_err!(_value(&Value::None, &leaf, false), ResultError, "NULL");
        let optional = f.field(1).leaf();
        assert!(matches!(
            _value(&Value::None, &optional, false),
            Ok(Value::None)
        ));
        let nul = s("a\0b");
        if target == "postgres" {
            assert_py_err!(_value(&nul, &leaf, false), ResultError, "VALUE_DOMAIN");
        } else {
            assert!(matches!(_value(&nul, &leaf, false), Ok(Value::Str(v)) if v == "a\0b"));
        }
    }
}

/// tests/test_results_text.py::test_zero_and_one_character_domain_are_not_byte_or_grapheme_counts
#[test]
fn test_zero_and_one_character_domain_are_not_byte_or_grapheme_counts() {
    for target in TARGETS {
        for maximum in [0, 1] {
            let f = text_fixture("text_zero_one", target, false, maximum);
            let leaf = f.field(0).leaf();
            assert!(_value(&s(""), &leaf, false).is_ok());
            for value in ["é", "中", "😀"] {
                if maximum == 1 {
                    assert!(_value(&s(value), &leaf, false).is_ok(), "{value}");
                } else {
                    assert_py_err!(_value(&s(value), &leaf, false), ResultError, "VALUE_DOMAIN");
                }
            }
            assert_py_err!(
                _value(&s("e\u{301}"), &leaf, false),
                ResultError,
                "VALUE_DOMAIN"
            );
        }
    }
}

/// tests/test_results_text.py::test_positional_requests_precede_dependency_and_cannot_impersonate_int
///
/// `[]` is the same `Vec` as `()`; `TextOffsetWidthRequest(f0, True)` is forged as `bits = 1`;
/// an `IntegerWidthRequest` among the text requests is type-enforced:
/// `Requests<TextOffsetWidthRequest>`.
#[test]
fn test_positional_requests_precede_dependency_and_cannot_impersonate_int() {
    for target in TARGETS {
        let f = text_fixture("text_requests", target, true, 8);
        let (f0, f1) = (f.field(0).field.clone(), f.field(1).field.clone());
        let request = |field: &Arc<_>, bits| {
            Some(Arc::new(TextOffsetWidthRequest {
                field: Arc::clone(field),
                bits,
            }))
        };
        let (r0, r1) = (request(&f0, 64), request(&f1, 64));
        let copy = Arc::new(graft!(f0));
        let int_field = f.field(2).field.clone();
        let cases = [
            vec![],
            vec![r0.clone()],
            vec![r0.clone(), r1.clone(), None, None, None, None],
            vec![r0.clone(), r0.clone(), None, None, None],
            vec![r1.clone(), r0.clone(), None, None, None],
            vec![request(&copy, 64), r1.clone(), None, None, None],
            vec![r0.clone(), r1.clone(), request(&int_field, 64), None, None],
            vec![request(&f0, 1), r1.clone(), None, None, None],
            vec![request(&f0, 128), r1.clone(), None, None, None],
        ];
        for requests in cases {
            let policy = Policy {
                text_offset_widths: Some(requests),
                ..Policy::default()
            };
            assert_py_err!(policy.bind(&f.producer), ResultError, "ARROW_ADAPTATION");
        }
        let policy = Policy {
            integer_widths: Some(vec![
                Some(Arc::new(IntegerWidthRequest {
                    field: f0,
                    bits: 32,
                })),
                None,
                None,
                None,
                None,
            ]),
            ..Policy::default()
        };
        assert_py_err!(policy.bind(&f.producer), ResultError, "ARROW_ADAPTATION");
    }
}

/// tests/test_results_text.py::test_resource_arithmetic_preserves_numeric_allowance
#[test]
fn test_resource_arithmetic_preserves_numeric_allowance() {
    let f = text_fixture("text_resources", "postgres", true, 8);
    for (bits, expected) in [(32, 45), (64, 61)] {
        let bound = Policy {
            text_offset_widths: Some(requests(&f, bits)),
            ..Policy::default()
        }
        .binding(&f.producer);
        let limits = |bytes| BatchLimits {
            bytes,
            ..BatchLimits::default()
        };
        assert_eq!(
            _base_charge(&bound, 1, &limits(expected)).expect("fits"),
            expected
        );
        assert_py_err!(
            _base_charge(&bound, 1, &limits(expected - 1)),
            ResultError,
            "LIMIT"
        );
        assert_eq!(
            _base_charge(&bound, 0, &BatchLimits::default()).expect("fits"),
            bits / 4
        );
    }
}
