//! In-crate port of lane l5fp-plan2 (L5-FORGE-INDEX §4, Q2 (b)): the `_bounded_scan` call count
//! ([`super::project_compiled_schema::BOUNDED_SCANS`], `cfg(test)` only) that Python observes by
//! replacing the function with `monkeypatch`.
use super::project_compiled_schema::{
    _bounded, BOUNDED_SCANS, MAX_DEPTH, Value, content_pin, decode, encode, json_value,
};

fn scans() -> usize {
    BOUNDED_SCANS.with(std::cell::Cell::get)
}

/// tests/test_project_verification_scope.py::test_canonical_encodings_never_reach_the_byte_loop
///
/// `ordinary.payload.json` is the fixture's `build_compiled(...).payload`, recorded from the
/// 0.2.3 oracle (`stage2/prep/l5fp-plan2/dump_payload.py`). Python's `_load(built).verify()`
/// and `content_pin(built.payload)` pass these canonical encodings through `_bounded`: the
/// payload (load and pin), the description's encoding (the handoff pin) and every embedded JSON
/// text the description check reads; none reaches the byte loop. The two crafted rejects do, and
/// keep their codes.
#[test]
fn test_canonical_encodings_never_reach_the_byte_loop() {
    let payload: &[u8] =
        include_bytes!("../../tests/fixtures/forge_l5fp_plan2/ordinary.payload.json");
    let before = scans();
    content_pin(payload).expect("pin");
    let description = decode(payload).expect("decode");
    let encoded = encode(&description).expect("encode");
    assert_eq!(encoded, payload);
    content_pin(&encoded).expect("pin");
    for record in description.records() {
        for value in &record.values {
            if let Value::Str(text) = value
                && (text.starts_with('{') || text.starts_with('['))
            {
                json_value(text.as_bytes()).expect("embedded JSON");
            }
        }
    }
    assert_eq!(scans(), before);
    for (raw, code) in [
        (vec![b'['; MAX_DEPTH + 1], "COMPILED_DEPTH_LIMIT"),
        (b"]".to_vec(), "COMPILED_JSON"),
    ] {
        assert_eq!(
            _bounded(&raw).map_err(|error| error.0),
            Err(code.to_owned())
        );
    }
    assert_eq!(scans(), before + 2);
}
