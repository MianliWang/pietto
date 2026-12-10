//! Ports of `tests/test_harness_plan_portability.py`'s raw-boundary and numeric-transport rows
//! (lane l5orphans; l5harness returned them with no in-tree witness). `_integer` and `_float`
//! are this module's private `integer` and `float_hex` checks, read here in-crate.

use pyvalue::PyStr;

use super::{Status, float_hex, integer, parse_project_sql_plan_document, schema};
use crate::_project::project_sql_plan_portable_schema::Data;

fn text(value: &str) -> Data {
    Data::Text(PyStr::from(value))
}

/// tests/test_harness_plan_portability.py::test_raw_duplicate_object_keys_reject_at_every_depth
#[test]
fn test_raw_duplicate_object_keys_reject_at_every_depth() {
    for raw in [
        &b"{\"format\":\"x\",\"format\":\"x\"}"[..],
        b"{\"outer\":{\"value\":1,\"value\":1}}",
        b"{\"outer\":[{\"value\":true,\"value\":false}]}",
    ] {
        let outcome = parse_project_sql_plan_document(raw);
        assert_eq!(outcome.status, Status::DuplicateKey);
        assert!(outcome.canonical_bytes.is_none() && outcome.document.is_none());
    }
}

/// tests/test_harness_plan_portability.py::test_raw_boundary_has_closed_rejections_without_bytes
#[test]
fn test_raw_boundary_has_closed_rejections_without_bytes() {
    let nested = [vec![b'['; 65], vec![b']'; 65]].concat();
    for (raw, status) in [
        (&b"\xff"[..], Status::InvalidUtf8),
        (b"{} {}", Status::InvalidJson),
        (b"{\"x\":NaN}", Status::InvalidValue),
        (b"{\"x\":Infinity}", Status::InvalidValue),
        (b"{\"x\":-Infinity}", Status::InvalidValue),
        (b"{\"x\":1e99999}", Status::InvalidValue),
        (b"{\"format\":", Status::InvalidJson),
        (&nested, Status::ResourceLimit),
    ] {
        let outcome = parse_project_sql_plan_document(raw);
        assert_eq!(outcome.status, status, "{raw:?}");
        assert!(outcome.canonical_bytes.is_none());
    }
}

/// tests/test_harness_plan_portability.py::test_raw_resource_limit_precedes_json_conversion
#[test]
fn test_raw_resource_limit_precedes_json_conversion() {
    let outcome = parse_project_sql_plan_document(&vec![b' '; schema::MAX_BYTES + 1]);
    assert_eq!(outcome.status, Status::ResourceLimit);
    assert!(outcome.canonical_bytes.is_none());
}

/// tests/test_harness_plan_portability.py::test_integer_lexical_transport_is_exact
#[test]
fn test_integer_lexical_transport_is_exact() {
    for value in ["+1", "01", "-0", "1.0", "\u{661}", " 1", "1e3"] {
        assert!(integer(&text(value)).is_err(), "{value:?}");
    }
}

/// tests/test_harness_plan_portability.py::test_numeric_transport_preserves_large_int_and_signed_zero
///
/// Rust's checks validate and return nothing; `str(_integer(value)) == value` and
/// `_float(text).hex() == text` are their acceptance (each re-renders the text it accepts).
#[test]
fn test_numeric_transport_preserves_large_int_and_signed_zero() {
    assert!(integer(&text(&"9".repeat(schema::MAX_DIGITS))).is_ok());
    assert!(float_hex(&text("-0x0.0p+0")).is_ok());
    assert!(float_hex(&text("0x0.0p+0")).is_ok());
    for value in ["NaN", "inf", "-inf", "0x1p+999999", "1.0"] {
        assert!(float_hex(&text(value)).is_err(), "{value:?}");
    }
}
