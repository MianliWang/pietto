//! `tests/test_execution_compiled_bundle.py` (base `c32efdd`): the compiled envelope's decoder
//! is data only, closed and bounded.

use pietto_compiled::_project::project_compiled_verification::verify_description;
use pietto_project_base::_project::project_compiled_schema::{
    Address, Description, MAX_DEPTH, MEMBERS, VERSIONS, Value, content_pin, decode, encode,
};
use pyvalue::PyStr;
use pyvalue::json::{DumpsOptions, Key, Value as Json};

use super::assert_compiled;
use super::common::Exec;

/// `data_only()`: a decoder fixture, deliberately not a valid executable graph or trusted
/// build. An internally consistent envelope must not confer authority.
fn data_only() -> Description {
    Description {
        compatibility: (VERSIONS.iter().map(|v| Value::Int(*v)))
            .chain([Value::Str("a".repeat(64))])
            .collect(),
        producer: "a".repeat(64),
        query: Address::new("entry", 0),
        members: MEMBERS.iter().map(|m| ((*m).to_owned(), vec![])).collect(),
    }
}

fn encoded() -> Vec<u8> {
    encode(&data_only()).unwrap_or_else(|e| panic!("encode: {}", e.0))
}

/// tests/test_execution_compiled_bundle.py::test_decoder_is_not_an_authority_constructor
#[test]
fn test_decoder_is_not_an_authority_constructor() {
    let raw = encoded();
    let decoded = decode(&raw).unwrap_or_else(|e| panic!("decode: {}", e.0));
    assert_eq!(decoded, data_only());
    let refused = verify_description(&decoded, &Exec);
    assert!(
        matches!(&refused, Err(pietto_project_base::_project::project_compiled_schema::SchemaError::Compiled(e)) if e.0.contains("COMPILED_QUERY")),
        "{refused:?}"
    );
    let mut spaced = raw.clone();
    spaced.push(b' ');
    let pin = |raw: &[u8]| content_pin(raw).unwrap_or_else(|e| panic!("pin: {}", e.0));
    assert_ne!(pin(&raw), pin(&spaced));
}

fn key(name: &str) -> Key {
    Key::Str(PyStr::from(name))
}

fn field<'a>(value: &'a mut Json, name: &str) -> &'a mut Json {
    let Json::Object(pairs) = value else {
        panic!("not an object")
    };
    &mut (pairs.iter_mut())
        .find(|(k, _)| *k == key(name))
        .unwrap_or_else(|| panic!("no {name}"))
        .1
}

fn items(value: &mut Json) -> &mut Vec<Json> {
    let Json::Array(items) = value else {
        panic!("not an array")
    };
    items
}

/// `dict.update(name=value)`: replaces an existing key in place, else appends it.
fn update(value: &mut Json, name: &str, new: Json) {
    let Json::Object(pairs) = value else {
        panic!("not an object")
    };
    match pairs.iter_mut().find(|(k, _)| *k == key(name)) {
        Some(pair) => pair.1 = new,
        None => pairs.push((key(name), new)),
    }
}

/// tests/test_execution_compiled_bundle.py::test_closed_envelope_corruption
#[test]
fn test_closed_envelope_corruption() {
    type Change = fn(&mut Json);
    let cases: [(Change, &str); 6] = [
        (
            |v| {
                update(
                    v,
                    "format",
                    Json::Str(PyStr::from("pietto.sql-emission-observation.v1")),
                )
            },
            "FORMAT",
        ),
        (
            |v| update(v, "extra", Json::Str(PyStr::from("unrecognized"))),
            "HEADER",
        ),
        (|v| items(field(v, "members")).reverse(), "MEMBERS"),
        (
            |v| {
                items(field(v, "members")).pop();
            },
            "MEMBERS",
        ),
        (
            |v| {
                let members = items(field(v, "members"));
                members.push(members[0].clone());
            },
            "MEMBERS",
        ),
        (
            |v| {
                update(
                    v,
                    "query",
                    Json::Array(vec![Json::Str(PyStr::from("entry")), Json::Bool(true)]),
                );
            },
            "ADDRESS",
        ),
    ];
    let text = String::from_utf8(encoded()).expect("UTF-8");
    for (change, category) in cases {
        let mut value =
            pyvalue::json_read::loads(&PyStr::from(text.as_str()), &mut Default::default())
                .expect("JSON");
        change(&mut value);
        // `json.dumps(value, ensure_ascii=False, separators=(",", ":"))`.
        let options = DumpsOptions {
            ensure_ascii: false,
            sort_keys: false,
            allow_nan: true,
            compact: true,
        };
        let dumped = pyvalue::json::dumps(&value, &options).expect("dumps");
        let raw = dumped.as_str().expect("UTF-8").as_bytes().to_vec();
        assert_compiled(decode(&raw), &format!("COMPILED_{category}"));
    }
}

/// tests/test_execution_compiled_bundle.py::test_duplicate_trailing_unicode_and_depth_refuse
#[test]
fn test_duplicate_trailing_unicode_and_depth_refuse() {
    let raw = encoded();
    let text = String::from_utf8(raw.clone()).expect("UTF-8");
    let duplicated = text.replacen(r#"{"format":"#, r#"{"format":"wrong","format":"#, 1);
    assert_compiled(decode(duplicated.as_bytes()), "DUPLICATE_KEY");
    let with = |tail: &[u8]| [raw.as_slice(), tail].concat();
    for invalid in [with(b"{}"), b"\"\xff\"".to_vec(), with(b"\n")] {
        assert_compiled(decode(&invalid), "");
    }
    let deep = [
        "[".repeat(MAX_DEPTH + 1),
        "0".to_owned(),
        "]".repeat(MAX_DEPTH + 1),
    ]
    .concat();
    assert_compiled(decode(deep.as_bytes()), "DEPTH_LIMIT");
}
