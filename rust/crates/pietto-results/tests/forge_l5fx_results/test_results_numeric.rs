//! `tests/test_results_numeric.py`: real scalar roots, lossless-domain requests and exact
//! ingress predicates.

use std::sync::Arc;

use pietto_results::_project::project_arrow_result::{
    _value, _widths, BatchLimits, IntegerWidthRequest, Value, build_owned_batch,
};
use pietto_results::_project::project_result_binding::{
    ProducerObservation, verify_producer_binding,
};
use pietto_results::_project::project_result_contract::Raise;

use crate::forge::{
    Fixture, Policy, TARGETS, decimal, int, s, scalar_fixture, width_fixture, width_storage,
    with_observation,
};

fn int_requests(f: &Fixture, bits: i64) -> Vec<Option<Arc<IntegerWidthRequest>>> {
    (f.producer.fields.iter())
        .map(|b| {
            Some(Arc::new(IntegerWidthRequest {
                field: b.field().clone(),
                bits,
            }))
        })
        .collect()
}

fn widths(requests: Vec<Option<Arc<IntegerWidthRequest>>>) -> Policy {
    Policy {
        integer_widths: Some(requests),
        ..Policy::default()
    }
}

fn request(
    field: &Arc<pietto_results::_project::project_result_contract::ResultField>,
    bits: i64,
) -> Option<Arc<IntegerWidthRequest>> {
    Some(Arc::new(IntegerWidthRequest {
        field: field.clone(),
        bits,
    }))
}

/// tests/test_results_numeric.py::test_verified_storage_widths_and_integer_endpoints
#[test]
fn test_verified_storage_widths_and_integer_endpoints() {
    for target in TARGETS {
        for bits in [16, 32, 64] {
            let f = width_fixture("numeric_width", target, bits, None);
            verify_producer_binding(&f.producer, &f.contract, &f.artifact).expect("verified");
            assert_eq!(
                _widths(&f.producer, &None).expect("w"),
                [Some(bits), Some(bits)]
            );
            let wide = Some(int_requests(&f, 64));
            assert_eq!(
                _widths(&f.producer, &wide).expect("w"),
                [Some(64), Some(64)]
            );
            let (low, high) = (-(1i128 << (bits - 1)), (1i128 << (bits - 1)) - 1);
            let leaf = f.field(0).leaf();
            for value in [low, high, 0, -1, low] {
                assert!(
                    matches!(_value(&int(value), &leaf, false), Ok(Value::Int(v)) if v == pyvalue::PyInt::from(value))
                );
            }
            for value in [low - 1, high + 1] {
                assert_py_err!(
                    _value(&int(value), &leaf, false),
                    ResultError,
                    "VALUE_DOMAIN"
                );
            }
        }
    }
}

/// tests/test_results_numeric.py::test_domain_total_narrowing_is_independent_of_payload
///
/// `IntegerWidthRequest(field, True)` is forged as `bits = 1`; `[]` is the same `Vec` as `()`.
#[test]
fn test_domain_total_narrowing_is_independent_of_payload() {
    for target in TARGETS {
        let contained = width_fixture("numeric_contained", target, 64, Some((-100, 100)));
        let requests = int_requests(&contained, 16);
        let narrowed = _widths(&contained.producer, &Some(requests.clone())).expect("w");
        assert_eq!(narrowed, [Some(16), Some(16)]);
        let full = width_fixture("numeric_full", target, 64, None);
        let f0 = full.field(0).field.clone();
        for rows in [
            Value::List(vec![]),
            Value::List(vec![Value::List(vec![int(0), Value::None])]),
        ] {
            let result = widths(vec![request(&f0, 16), None])
                .bind(&full.producer)
                .and_then(|binding| build_owned_batch(&binding, &rows, &BatchLimits::default()));
            assert_py_err!(result, ResultError, "ARROW_ADAPTATION");
        }
        for bad in [
            vec![],
            requests,
            vec![request(&f0, 1), None],
            vec![request(&f0, 128), None],
        ] {
            assert_py_err!(
                widths(bad).bind(&full.producer),
                ResultError,
                "ARROW_ADAPTATION"
            );
        }
    }
}

/// tests/test_results_numeric.py::test_producer_precedes_even_legal_widening
#[test]
fn test_producer_precedes_even_legal_widening() {
    for target in TARGETS {
        let f = scalar_fixture("numeric_widening", target);
        let bad = with_observation(&f.producer, 0, |o| {
            o.storage = width_storage(target, 16).to_owned()
        });
        let mut requests = vec![None; 6];
        requests[0] = request(&f.contract.shape.fields[0], 64);
        assert_py_err!(
            widths(requests).bind(&bad),
            ResultError,
            "PRODUCER_OBSERVATION"
        );
        verify_producer_binding(&f.producer, &f.contract, &f.artifact).expect("verified");
    }
}

/// tests/test_results_numeric.py::test_physical_domain_and_carrier_are_explicit
#[test]
fn test_physical_domain_and_carrier_are_explicit() {
    type Change = fn(&mut ProducerObservation);
    let cases: [(usize, Change); 6] = [
        (2, |o| o.domain = "int_range".to_owned()),
        (2, |o| o.carrier = "int".to_owned()),
        (2, |o| o.lower = Some(0)),
        (4, |o| o.domain = "bool01".to_owned()),
        (4, |o| o.carrier = "int".to_owned()),
        (4, |o| o.upper = Some(1)),
    ];
    for target in TARGETS {
        let f = scalar_fixture("numeric_physical", target);
        for (position, change) in cases {
            let mut observed = f.observations();
            change(&mut observed[position]);
            assert_py_err!(f.bind(&observed), ResultError, "PRODUCER_OBSERVATION");
        }
    }
}

/// tests/test_results_numeric.py::test_bool_physical_rows_and_logical_arrow_scalars_are_distinct
///
/// `object()` is `Value::Other`.
#[test]
fn test_bool_physical_rows_and_logical_arrow_scalars_are_distinct() {
    for target in TARGETS {
        let f = scalar_fixture("numeric_bool", target);
        let leaf = f.field(2).leaf();
        let postgres = target == "postgres";
        for flag in [false, true] {
            let raw = if postgres {
                Value::Bool(flag)
            } else {
                int(flag.into())
            };
            assert!(matches!(_value(&raw, &leaf, false), Ok(Value::Bool(v)) if v == flag));
            assert!(
                matches!(_value(&Value::Bool(flag), &leaf, true), Ok(Value::Bool(v)) if v == flag)
            );
        }
        let bad = if postgres {
            [int(0), int(1)]
        } else {
            [Value::Bool(false), Value::Bool(true)]
        };
        let others = [
            int(2),
            int(-1),
            Value::Float(0.0),
            s("1"),
            decimal(false, "1", 0),
            Value::Other,
        ];
        for value in bad.iter().chain(&others) {
            assert_py_err!(_value(value, &leaf, false), ResultError, "VALUE_DOMAIN");
        }
        assert_py_err!(_value(&int(1), &leaf, true), ResultError, "VALUE_DOMAIN");
    }
}

/// tests/test_results_numeric.py::test_float_requires_exact_finite_binary64
#[test]
fn test_float_requires_exact_finite_binary64() {
    let f = scalar_fixture("numeric_float", "postgres");
    let leaf = f.field(4).leaf();
    for value in [
        Value::Bool(true),
        int(0),
        decimal(false, "125", -3),
        s("0.125"),
        Value::Float(f64::NAN),
        Value::Float(f64::INFINITY),
        Value::Float(f64::NEG_INFINITY),
    ] {
        assert_py_err!(_value(&value, &leaf, false), ResultError, "VALUE_DOMAIN");
    }
}

/// tests/test_results_numeric.py::test_nullability_is_logical_and_no_sample_is_required
#[test]
fn test_nullability_is_logical_and_no_sample_is_required() {
    for target in TARGETS {
        let f = scalar_fixture("numeric_nullability", target);
        for i in 0..6 {
            let result = _value(&Value::None, &f.field(i).leaf(), false);
            if i % 2 == 1 {
                assert!(matches!(result, Ok(Value::None)));
            } else {
                assert_py_err!(result, ResultError, "NULL");
            }
        }
        let expected = [Some(64), Some(64), None, None, None, None];
        assert_eq!(_widths(&f.producer, &None).expect("w"), expected);
        let binding = Policy::default()
            .bind(&f.producer)
            .expect("arrow-rs is linked");
        // The batch's refusal names the first such column, whatever is wrong with its value.
        for (value, category) in [(Value::None, "NULL"), (s("0.5"), "VALUE_DOMAIN")] {
            let rows = Value::List(vec![Value::List(vec![value; f.producer.fields.len()])]);
            let Err(Raise::Result(error)) =
                build_owned_batch(&binding, &rows, &BatchLimits::default())
            else {
                panic!("the row was admitted")
            };
            let label = f.field(0).field.label.as_str();
            assert_eq!(
                (error.category.as_str(), error.column.as_deref()),
                (category, Some(label))
            );
        }
    }
}

/// tests/test_results_numeric.py::test_mixed_descriptors_use_unchanged_codec_and_live_authority
///
/// `bind_arrow(view)` (a decoded contract view as the producer) is type-enforced: `bind_arrow`
/// takes `&Arc<ProducerResultBinding>`.
#[test]
fn test_mixed_descriptors_use_unchanged_codec_and_live_authority() {
    for target in TARGETS {
        let f = scalar_fixture("numeric_mixed", target);
        let mut requests = vec![None; 6];
        requests[2] = request(&f.contract.shape.fields[2], 16);
        assert_py_err!(
            widths(requests).bind(&f.producer),
            ResultError,
            "ARROW_ADAPTATION"
        );
    }
}

/// tests/test_results_numeric.py::test_explicit_narrowing_checks_both_complete_domain_endpoints
///
/// `(object(), None)` is type-enforced: `Requests<IntegerWidthRequest>`.
#[test]
fn test_explicit_narrowing_checks_both_complete_domain_endpoints() {
    for target in TARGETS {
        for (lower, upper, accepted) in [
            (-32768, 32767, true),
            (-32769, 32767, false),
            (-32768, 32768, false),
        ] {
            let f = width_fixture("numeric_edges", target, 64, Some((lower, upper)));
            let requests = int_requests(&f, 16);
            if accepted {
                let narrowed = _widths(&f.producer, &Some(requests.clone())).expect("w");
                assert_eq!(narrowed, [Some(16), Some(16)]);
            } else {
                let result = widths(requests.clone()).bind(&f.producer);
                assert_py_err!(result, ResultError, "ARROW_ADAPTATION");
            }
            let reversed: Vec<_> = requests.iter().rev().cloned().collect();
            for bad in [vec![requests[0].clone(), requests[0].clone()], reversed] {
                assert_py_err!(
                    widths(bad).bind(&f.producer),
                    ResultError,
                    "ARROW_ADAPTATION"
                );
            }
        }
    }
}

/// tests/test_results_numeric.py::test_scalar_coercion_methods_are_never_called
///
/// `CoercibleScalar()` is `Value::Other`: no conversion method exists to call.
#[test]
fn test_scalar_coercion_methods_are_never_called() {
    for target in TARGETS {
        let f = scalar_fixture("numeric_coercion", target);
        for position in [0, 2, 4] {
            let result = _value(&Value::Other, &f.field(position).leaf(), false);
            assert_py_err!(result, ResultError, "VALUE_DOMAIN");
        }
    }
}
