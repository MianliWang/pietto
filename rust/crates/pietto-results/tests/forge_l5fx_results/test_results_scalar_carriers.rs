//! `tests/test_results_scalar_carriers.py`: real source identities and request validation.

use std::sync::Arc;

use pietto_emit::_project::project_sql_emission::emit_project_sql;
use pietto_emit::_project::project_sql_emission_inspection::InspectionArtifact;
use pietto_results::_project::project_arrow_result::{
    _base_charge, _field_labels, ArrowFieldLabelRequest, BatchLimits,
};
use pietto_results::_project::project_result_binding::verify_producer_binding;
use pietto_results::_project::project_result_contract::verify_result_contract;
use pyvalue::PyStr;

use crate::forge::{
    FINITE_NAMES, Fixture, Policy, TARGETS, code_points, finite_fixture, finite_label,
    finite_policy, reversed, with_observation,
};

fn label_requests(f: &Fixture, label: &str) -> Vec<Option<Arc<ArrowFieldLabelRequest>>> {
    (f.producer.fields.iter())
        .map(|b| {
            Some(Arc::new(ArrowFieldLabelRequest {
                field: b.field().clone(),
                label: PyStr::from(label),
            }))
        })
        .collect()
}

fn first_label(f: &Fixture, label: PyStr) -> Vec<Option<Arc<ArrowFieldLabelRequest>>> {
    let mut requests = vec![None; 13];
    requests[0] = Some(Arc::new(ArrowFieldLabelRequest {
        field: f.field(0).field.clone(),
        label,
    }));
    requests
}

fn labels(requests: Vec<Option<Arc<ArrowFieldLabelRequest>>>) -> Policy {
    Policy {
        field_labels: Some(requests),
        ..Policy::default()
    }
}

/// tests/test_results_scalar_carriers.py::test_real_finite_root_identity_and_policy_before_optional_arrow
#[test]
fn test_real_finite_root_identity_and_policy_before_optional_arrow() {
    let kinds = [
        "Int",
        "Int",
        "Int",
        "Bool",
        "Float",
        "Text",
        "Text",
        "Decimal",
        "Decimal",
        "Timestamp",
        "UUID",
        "UUID",
        "Int",
    ];
    for target in TARGETS {
        for nullable in [false, true] {
            let f = finite_fixture("finite_real", target, nullable);
            verify_result_contract(&f.ast, &f.contract, &f.verification()).expect("contract");
            verify_producer_binding(&f.producer, &f.contract, &f.artifact).expect("binding");
            let meaning = f.meaning.as_ref().expect("meaning");
            let InspectionArtifact::Project(artifact) = &f.artifact else {
                panic!("project")
            };
            let request_meaning = artifact
                .base()
                .expect("base")
                .request
                .scalar_meaning
                .as_ref();
            assert!(Arc::ptr_eq(
                f.contract
                    .scalar_meaning
                    .as_ref()
                    .expect("contract meaning"),
                meaning
            ));
            assert!(Arc::ptr_eq(
                request_meaning.expect("request meaning"),
                meaning
            ));
            let fields = &f.contract.shape.fields;
            assert_eq!(fields.len(), 13);
            for (i, field) in fields.iter().enumerate() {
                assert_eq!(field.ordinal, i as i64);
                assert_eq!(field.label, finite_label(i));
                assert_eq!(field.canonical().expect("scalar").name, kinds[i]);
            }
            let policy = finite_policy(&f.producer, true, false);
            let expected: Vec<String> = (0..13)
                .map(|i| {
                    if [0, 5, 12].contains(&i) {
                        "repeated".to_owned()
                    } else {
                        finite_label(i)
                    }
                })
                .collect();
            let actual = _field_labels(&f.producer, &policy.field_labels).expect("labels");
            assert_eq!(
                actual
                    .iter()
                    .map(|l| l.as_str().expect("UTF-8"))
                    .collect::<Vec<_>>(),
                expected
            );
            let plain = _field_labels(&f.producer, &None).expect("labels");
            let names: Vec<String> = (0..FINITE_NAMES.len()).map(finite_label).collect();
            assert_eq!(
                plain
                    .iter()
                    .map(|l| l.as_str().expect("UTF-8"))
                    .collect::<Vec<_>>(),
                names
            );
            policy.bind(&f.producer).expect("arrow-rs is linked");
        }
    }
}

/// tests/test_results_scalar_carriers.py::test_label_policy_exact_occurrences_and_deleted_slots
///
/// Type-enforced: `list` (a `Vec` is the one sequence), `wrong_kind` (an
/// `IntegerWidthRequest` among `Requests<ArrowFieldLabelRequest>`) and the deleted `label` or
/// `field` slot (`ArrowFieldLabelRequest`'s fields always exist).
#[test]
fn test_label_policy_exact_occurrences_and_deleted_slots() {
    let f = finite_fixture("labels_policy", "postgres", false);
    let other = finite_fixture("labels_policy_other", "postgres", true);
    let requests = label_requests(&f, "x");
    labels(requests.clone())
        .bind(&f.producer)
        .expect("the valid policy");
    let mut foreign = requests.clone();
    foreign[0] = Some(Arc::new(ArrowFieldLabelRequest {
        field: other.field(0).field.clone(),
        label: PyStr::from("x"),
    }));
    let mut reused = requests.clone();
    reused[1] = reused[0].clone();
    let mut extra = requests.clone();
    extra.push(None);
    for (damage, bad) in [
        ("arity", requests[..12].to_vec()),
        ("extra", extra),
        ("foreign", foreign),
        ("reordered", reversed(&requests)),
        ("reused", reused),
    ] {
        let result = labels(bad).bind(&f.producer);
        assert!(result.is_err(), "{damage}");
        assert_py_err!(result, ResultError, "ARROW_LABELS");
    }
}

/// tests/test_results_scalar_carriers.py::test_explicit_label_validation_precedes_arrow
///
/// Type-enforced: `b"x"`, `True` and a `str` subclass (`ArrowFieldLabelRequest::label: PyStr`).
#[test]
fn test_explicit_label_validation_precedes_arrow() {
    let f = finite_fixture("labels_validation", "postgres", false);
    for label in [
        PyStr::from(""),
        PyStr::from("a\0b"),
        code_points(&[0xD800]),
        code_points(&[0xDFFF]),
        PyStr::from("a".repeat(1025).as_str()),
        PyStr::from("😀".repeat(257).as_str()),
        PyStr::from("é".repeat(513).as_str()),
    ] {
        let result = labels(first_label(&f, label)).bind(&f.producer);
        assert_py_err!(result, ResultError, "ARROW_LABELS");
    }
}

/// tests/test_results_scalar_carriers.py::test_label_exact_utf8_boundary_and_no_normalization
#[test]
fn test_label_exact_utf8_boundary_and_no_normalization() {
    let f = finite_fixture("labels_boundary", "postgres", false);
    for label in [
        "a".repeat(1024),
        "😀".repeat(256),
        "é".repeat(512),
        "e\u{301}".to_owned(),
        " ".to_owned(),
    ] {
        let requests = Some(first_label(&f, PyStr::from(label.as_str())));
        let actual = _field_labels(&f.producer, &requests).expect("labels");
        assert_eq!(actual[0], label);
    }
}

/// tests/test_results_scalar_carriers.py::test_appended_storage_preserves_positional_binding_and_deleted_policy_is_typed
///
/// The deleted `field_labels` slot is type-enforced: `ArrowResultBinding::field_labels` always
/// exists. The default binding's policy is checked here.
#[test]
fn test_appended_storage_preserves_positional_binding_and_deleted_policy_is_typed() {
    let f = finite_fixture("labels_appended", "postgres", false);
    let value = Policy::default().binding(&f.producer);
    assert!(value.field_labels.is_none());
}

/// tests/test_results_scalar_carriers.py::test_labels_cannot_repair_producer_observation_or_missing_meaning
#[test]
fn test_labels_cannot_repair_producer_observation_or_missing_meaning() {
    for target in TARGETS {
        let f = finite_fixture("labels_repair", target, false);
        let automatic = emit_project_sql(&f.ast, &f.checked, &f.encoded, None, None);
        assert_eq!(automatic.status, "VERIFIED");
        let artifact = automatic.artifact.as_ref().expect("artifact");
        assert!(
            artifact
                .base()
                .expect("base")
                .request
                .scalar_meaning
                .is_some()
        );
        let broken = with_observation(&f.producer, 0, |o| o.label = "repeated".to_owned());
        let result = finite_policy(&broken, true, false).bind(&broken);
        assert_py_err!(result, ResultError, "PRODUCER_OBSERVATION");
    }
}

/// tests/test_results_scalar_carriers.py::test_combined_resource_allowance_is_independent
#[test]
fn test_combined_resource_allowance_is_independent() {
    let f = finite_fixture("labels_resources", "postgres", true);
    for (state, wide, expected) in [
        ("empty", false, 12),
        ("empty", true, 16),
        ("null", false, 321),
        ("null", true, 365),
    ] {
        let value = finite_policy(&f.producer, true, wide).binding(&f.producer);
        let rows = if state == "empty" { 0 } else { 2 };
        let limits = |bytes| BatchLimits {
            bytes,
            ..BatchLimits::default()
        };
        assert_eq!(
            _base_charge(&value, rows, &limits(expected)).expect("fits"),
            expected
        );
        assert_py_err!(
            _base_charge(&value, rows, &limits(expected - 1)),
            ResultError,
            "LIMIT"
        );
    }
}
