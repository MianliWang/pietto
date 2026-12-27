//! `tests/test_results_decimal.py`: retained Decimal authority and context-free fixed-scale
//! ingress.

use std::sync::Arc;

use pietto_emit::_project::project_sql_emission::emit_project_sql;
use pietto_emit::_project::project_sql_emission_inspection::InspectionArtifact;
use pietto_plan::_project::project_sql_emission_parameters::DecimalValue;
use pietto_results::_project::project_arrow_result::{
    _base_charge, _decimal_widths, _value, BatchLimits, DecimalWidthRequest, Value,
};
use pietto_results::_project::project_result_binding::{
    DecimalObservation, Observed, bind_producer, verify_producer_binding,
};
use pietto_results::_project::project_result_output::prepare_output;

use crate::forge::{
    DECIMAL_PAIRS, Fixture, Policy, TARGETS, build_neutral, decimal, decimal_column,
    decimal_fixture, decimal_literal, decimal_tuple, emission_input, int, nines, numbered, power,
    s, table_source,
};

fn requests(f: &Fixture, bits: i64) -> Vec<Option<Arc<DecimalWidthRequest>>> {
    (f.producer.fields.iter())
        .map(|b| {
            Some(Arc::new(DecimalWidthRequest {
                field: b.field().clone(),
                bits,
            }))
        })
        .collect()
}

/// `±(10**n - 1)`, `±10**n` and the like as signed coefficient text.
fn signed(negative: bool, digits: &str) -> String {
    if negative {
        format!("-{digits}")
    } else {
        digits.to_owned()
    }
}

/// tests/test_results_decimal.py::test_real_retained_parameters_defaults_exact_edges_and_codec
#[test]
fn test_real_retained_parameters_defaults_exact_edges_and_codec() {
    for target in TARGETS {
        for (precision, scale) in DECIMAL_PAIRS {
            let f = decimal_fixture("decimal_real", target, precision, scale);
            verify_producer_binding(&f.producer, &f.contract, &f.artifact).expect("verified");
            let width = if precision <= 38 { 128 } else { 256 };
            assert_eq!(
                _decimal_widths(&f.producer, &None).expect("w"),
                [Some(width); 2]
            );
            for i in 0..2 {
                let bound = f.field(i);
                let fact = bound.column.source_field().expect("source").decimal.clone();
                let fact = fact.expect("decimal");
                assert_eq!((fact.precision, fact.scale), (precision, scale));
                let o = &bound.observation;
                assert_eq!(o.decimal, Some(DecimalObservation { precision, scale }));
                assert!(o.lower.is_none() && o.upper.is_none() && o.text.is_none());
            }
            let leaf = f.field(0).leaf();
            let p = precision as usize;
            // `10**p - 1`, `1 - 10**p`, 0, 1, -1.
            for k in [
                nines(p),
                signed(true, &nines(p)),
                "0".to_owned(),
                "1".to_owned(),
                "-1".to_owned(),
            ] {
                let value = decimal_literal(&k, scale, 4, k == "0");
                let exact = _value(&value, &leaf, false).expect("exact");
                assert_eq!(
                    decimal_tuple(&exact),
                    decimal_tuple(&decimal_literal(&k, scale, 0, false))
                );
            }
            for k in [power(p), signed(true, &power(p))] {
                let value = decimal_literal(&k, scale, 0, false);
                assert_py_err!(_value(&value, &leaf, false), ResultError, "VALUE_DOMAIN");
            }
        }
    }
}

/// tests/test_results_decimal.py::test_observation_parameters_are_exact_and_source_bound
///
/// `precision=True`, `scale=False`, `precision=9.0` and `scale="2"` are type-enforced:
/// `DecimalObservation::precision`, `scale: i64`.
#[test]
fn test_observation_parameters_are_exact_and_source_bound() {
    let f = decimal_fixture("decimal_observation", "postgres", 9, 2);
    type Change = fn(&mut DecimalObservation);
    let changes: [Change; 2] = [|d| d.precision = 8, |d| d.scale = 1];
    for change in changes {
        let mut observed = f.observations();
        change(observed[0].decimal.as_mut().expect("decimal"));
        assert_py_err!(f.bind(&observed), ResultError, "PRODUCER_OBSERVATION");
    }
}

/// tests/test_results_decimal.py::test_exact_finite_carrier_and_no_lossy_scale
///
/// `DecimalSubclass("1")` and the coercible object are `Value::Other`.
#[test]
fn test_exact_finite_carrier_and_no_lossy_scale() {
    let f = decimal_fixture("decimal_carrier", "postgres", 9, 2);
    let leaf = f.field(0).leaf();
    let nan = |signaling| {
        Value::Decimal(DecimalValue::NaN {
            negative: false,
            signaling,
            payload: String::new(),
        })
    };
    let infinite = |negative| Value::Decimal(DecimalValue::Infinite { negative });
    for value in [
        int(1),
        Value::Bool(true),
        Value::Float(1.0),
        s("1"),
        Value::Bytes(b"1".to_vec()),
        Value::Other,
        nan(false),
        nan(true),
        infinite(false),
        infinite(true),
        decimal(false, "1", 1_000_000),
        decimal(false, "1", -1_000_000),
        decimal(false, "1234", -3),
    ] {
        assert_py_err!(_value(&value, &leaf, false), ResultError, "VALUE_DOMAIN");
    }
}

/// tests/test_results_decimal.py::test_context_flags_extreme_exponents_and_zero_do_not_change
///
/// No decimal context exists to change (`PyDecimal` is context-free), so both roundings are
/// the one case: exact values, signed zeros at extreme exponents, and refusals.
#[test]
fn test_context_flags_extreme_exponents_and_zero_do_not_change() {
    let f = decimal_fixture("decimal_context", "postgres", 65, 30);
    let leaf = f.field(0).leaf();
    let value = decimal_literal(&nines(65), 30, 6, false);
    let expected = decimal_tuple(&decimal_literal(&nines(65), 30, 0, false));
    assert_eq!(
        decimal_tuple(&_value(&value, &leaf, false).expect("exact")),
        expected
    );
    for zero in [
        decimal(false, "0", 1_000_000),
        decimal(true, "0", -1_000_000),
    ] {
        let exact = _value(&zero, &leaf, false).expect("zero");
        assert_eq!(decimal_tuple(&exact), (0, vec![0], -30));
    }
    let snan = Value::Decimal(DecimalValue::NaN {
        negative: false,
        signaling: true,
        payload: String::new(),
    });
    for bad in [
        decimal(false, "1", 1_000_000),
        decimal(false, "1", -1_000_000),
        snan,
    ] {
        assert_py_err!(_value(&bad, &leaf, false), ResultError, "VALUE_DOMAIN");
    }
}

/// tests/test_results_decimal.py::test_explicit_width_identity_and_no_sample_cures_128_at_39
///
/// `[]` is the same `Vec` as `()`; `DecimalWidthRequest(field, True)` is forged as `bits = 1`;
/// an `IntegerWidthRequest` among the decimal requests is type-enforced:
/// `Requests<DecimalWidthRequest>`.
#[test]
fn test_explicit_width_identity_and_no_sample_cures_128_at_39() {
    for target in TARGETS {
        let f = decimal_fixture("decimal_widths", target, 39, 4);
        let field = f.field(0).field.clone();
        let request = |field: &Arc<_>, bits| {
            Some(Arc::new(DecimalWidthRequest {
                field: Arc::clone(field),
                bits,
            }))
        };
        let all = requests(&f, 256);
        let (r0, r1) = (all[0].clone(), all[1].clone());
        let copy = Arc::new(graft!(field));
        for bad in [
            vec![],
            vec![r0.clone()],
            vec![r0.clone(), r1.clone(), None],
            vec![r0.clone(), r0.clone()],
            vec![r1.clone(), r0.clone()],
            vec![request(&copy, 256), r1.clone()],
            vec![request(&field, 1), r1.clone()],
            vec![request(&field, 64), r1.clone()],
            vec![request(&field, 128), r1.clone()],
        ] {
            let policy = Policy {
                decimal_widths: Some(bad),
                ..Policy::default()
            };
            assert_py_err!(policy.bind(&f.producer), ResultError, "ARROW_ADAPTATION");
        }
        let low = decimal_fixture("decimal_widths_low", target, 9, 2);
        let widths = _decimal_widths(&low.producer, &Some(requests(&low, 256))).expect("w");
        assert_eq!(widths, [Some(256), Some(256)]);
    }
}

/// tests/test_results_decimal.py::test_decimal_charge_uses_checked_width
#[test]
fn test_decimal_charge_uses_checked_width() {
    let f = decimal_fixture("decimal_charge", "postgres", 9, 2);
    for (bits, expected) in [(128, 34), (256, 66)] {
        let bound = Policy {
            decimal_widths: Some(requests(&f, bits)),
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
        assert_eq!(_base_charge(&bound, 0, &limits(0)).expect("fits"), 0);
        assert_py_err!(
            _base_charge(&bound, 1, &limits(expected - 1)),
            ResultError,
            "LIMIT"
        );
    }
}

/// tests/test_results_decimal.py::test_decimal_product_and_sign_bind_exact_result_readers
#[test]
fn test_decimal_product_and_sign_bind_exact_result_readers() {
    // `amount * 2` has one integer digit more, and no more digits than 38 or its widest operand.
    for (precision, scale, product) in [(9, 2, 10), (46, 30, 46)] {
        let columns = numbered(
            vec![
                decimal_column("postgres", "amount", "renamed", precision, scale),
                decimal_column("postgres", "optional", "optional", precision, scale),
            ],
            |i| i == 1,
        );
        let text = table_source("postgres", &columns);
        let text = text
            .split("table result:")
            .next()
            .expect("shape")
            .to_owned()
            + "table result:\n    from rows\n    select:\n        renamed = amount * 2\n        optional = -optional\n";
        let (ast, checked) = build_neutral("decimal_product", &text);
        let outcome = emit_project_sql(
            &ast,
            &checked,
            &emission_input("postgres", &columns),
            None,
            None,
        );
        assert_eq!(outcome.status, "VERIFIED", "{:?}", outcome.blockers);
        let artifact = InspectionArtifact::Project(outcome.artifact.clone().expect("artifact"));
        let output = prepare_output(&artifact, None).expect("output");
        let mut observed: Vec<_> = columns.iter().map(|c| c.observation.clone()).collect();
        let wide = DecimalObservation {
            precision: product,
            scale,
        };
        observed[0].decimal = Some(wide);
        let observed: Vec<Observed> = observed.into_iter().map(Observed::Scalar).collect();
        let producer = bind_producer(
            &output.contract,
            &artifact,
            &observed,
            None,
            Some(output.clone()),
        )
        .expect("bind");
        let bound = crate::forge::scalar(&producer.fields[0]);
        assert_eq!(bound.observation.decimal, Some(wide));
        let digits = product as usize;
        let value = decimal_literal(&nines(digits), scale, 0, false);
        let exact = _value(&value, &bound.leaf(), false).expect("exact");
        assert_eq!(decimal_tuple(&exact), decimal_tuple(&value));
        let bad = decimal_literal(&power(digits), scale, 0, false);
        assert_py_err!(
            _value(&bad, &bound.leaf(), false),
            ResultError,
            "VALUE_DOMAIN"
        );
    }
}

/// tests/test_results_decimal.py::test_existing_row_equivalence_uses_exact_high_precision_facts
///
/// `replace(first, decimal=wider.decimal)` (`TypeError`: `decimal` is `init=False`) is
/// type-enforced: Rust has no `dataclasses.replace`, and `ProjectRowEquivalenceField`'s
/// `decimal` is derived where the field is built. The exact high-precision facts are checked.
#[test]
fn test_existing_row_equivalence_uses_exact_high_precision_facts() {
    use pietto_project_core::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry as Entry;
    use pietto_project_core::_project::project_row_equivalence::column_type;

    let source = "shape Row:\n    value: Decimal(39, 4) | None\n    same: Decimal(39, 4)\n    wider: Decimal(65, 4) | None\n    scale: Decimal(39, 5) | None\nsource rows: Row = postgres.table(\"rows\")\nquery result:\n    from rows\n    select distinct:\n        value\n        same\n        wider\n        scale\n";
    let (_ast, completed) = crate::forge::completed("row_equivalence", source);
    assert!(
        completed.ok && completed.diagnostics.is_empty(),
        "{:?}",
        completed.diagnostics
    );
    let entries: Vec<_> = (completed.effective_outputs.entries.iter())
        .filter_map(|entry| match entry {
            Entry::ProjectCompletedEffectiveOutput(entry)
                if entry.owner.identity.declared_name == "result" =>
            {
                Some(entry.clone())
            }
            _ => None,
        })
        .collect();
    let [entry] = entries.as_slice() else {
        panic!("one result entry")
    };
    let distinct = entry.row_domain.distinct.as_ref().expect("distinct");
    assert!(distinct.equivalence.supported());
    let evidence = &distinct.equivalence.evidence;
    let facts: Vec<_> = (evidence.iter())
        .filter_map(|f| f.decimal.as_ref().map(|d| (d.precision, d.scale)))
        .collect();
    assert_eq!(facts, [(39, 4), (39, 4), (65, 4), (39, 5)]);
    let [first, same, wider, scale] = evidence.as_slice() else {
        panic!("four fields")
    };
    // Two sizes join in the most places and the most digits before the point.
    let joined = |other| {
        let column = column_type(&[Arc::clone(first), Arc::clone(other)]).ok()?;
        column.digits.0.map(|own| (own.precision, own.scale))
    };
    assert_eq!(joined(same), Some((39, 4)));
    assert_eq!(joined(wider), Some((65, 4)));
    assert_eq!(joined(scale), Some((39, 5)));
    assert_eq!(evidence.len(), entry.fields.len());
}
