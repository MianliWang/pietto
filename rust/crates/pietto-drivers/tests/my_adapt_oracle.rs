//! mysql-connector-python 26.10.0 adaptation against `tools/drivers/my_adapt_dump.py`.

use pietto_drivers::mysql::conversion::{Field, to_python};
use pietto_drivers::mysql::errors::exception_class;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value as Json};
use pyvalue::json_read::{Hooks, loads};

fn fixture() -> Json {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/my_adapt.json"
    ))
    .expect("fixture");
    loads(&PyStr::from(text.as_str()), &mut Hooks::default()).expect("json")
}

fn field<'v>(value: &'v Json, name: &str) -> Option<&'v Json> {
    let Json::Object(pairs) = value else {
        panic!("not an object")
    };
    pairs
        .iter()
        .find(|(k, _)| *k == Key::Str(PyStr::from(name)))
        .map(|(_, v)| v)
}

fn text(value: &Json) -> String {
    match value {
        Json::Str(s) => s.as_str().expect("utf-8").to_owned(),
        other => panic!("not a string: {other:?}"),
    }
}

fn int(value: &Json) -> i64 {
    match value {
        Json::Int(i) => i.decimal_unlimited().parse().expect("i64"),
        other => panic!("not an int: {other:?}"),
    }
}

fn list(value: &Json) -> &[Json] {
    match value {
        Json::Array(items) => items,
        other => panic!("not a list: {other:?}"),
    }
}

fn hex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("hex"))
        .collect()
}

#[test]
fn exception_class_matches_connector() {
    let doc = fixture();
    let cases = list(field(&doc, "error").expect("error"));
    let mut bad = Vec::new();
    for case in cases {
        let errno = int(field(case, "errno").expect("errno")) as i32;
        let state = match field(case, "sqlstate").expect("sqlstate") {
            Json::Null => None,
            s => Some(text(s)),
        };
        let want = text(field(case, "class").expect("class"));
        let got = exception_class(errno, state.as_deref());
        if got != want {
            bad.push(format!("{errno} {state:?}: got {got}, want {want}"));
        }
    }
    assert!(
        bad.is_empty(),
        "{} of {} differ:\n{}",
        bad.len(),
        cases.len(),
        bad.join("\n")
    );
    eprintln!("error: {}/{} equal", cases.len(), cases.len());
}

#[test]
fn text_conversion_matches_connector() {
    let doc = fixture();
    let cases = list(field(&doc, "text").expect("text"));
    let mut bad = Vec::new();
    for case in cases {
        let f = Field {
            name: "c".to_owned(),
            type_code: int(field(case, "type").expect("type")) as u8,
            null_ok: 1,
            flags: int(field(case, "flags").expect("flags")) as u16,
            column_length: 0,
            decimals: 0,
            charset: int(field(case, "charset").expect("charset")) as u16,
        };
        let data = hex(&text(field(case, "data").expect("data")));
        let got = match to_python(&data, &f) {
            Ok(v) => format!("repr {}", v.repr()),
            Err(e) => format!("error {}", e.class),
        };
        let want = match (field(case, "repr"), field(case, "error")) {
            (Some(r), _) => format!("repr {}", text(r)),
            (_, Some(e)) => format!("error {}", text(e)),
            _ => panic!("case"),
        };
        if got != want {
            bad.push(format!("{f:?} {data:?}: got {got}, want {want}"));
        }
    }
    assert!(
        bad.is_empty(),
        "{} of {} differ:\n{}",
        bad.len(),
        cases.len(),
        bad.join("\n")
    );
    eprintln!("text: {}/{} equal", cases.len(), cases.len());
}

#[test]
fn binary_values_match_connector() {
    use pietto_drivers::mysql::protocol::parse_binary_values;
    let doc = fixture();
    let cases = list(field(&doc, "binary").expect("binary"));
    let mut bad = Vec::new();
    for case in cases {
        let fields: Vec<Field> = list(field(case, "fields").expect("fields"))
            .iter()
            .map(|f| {
                let f = list(f);
                Field {
                    name: "c".to_owned(),
                    type_code: int(&f[0]) as u8,
                    null_ok: 1,
                    flags: int(&f[1]) as u16,
                    column_length: 0,
                    decimals: 0,
                    charset: int(&f[2]) as u16,
                }
            })
            .collect();
        let payload = hex(&text(field(case, "payload").expect("payload")));
        let got = match parse_binary_values(&fields, &payload) {
            Ok(values) => format!(
                "reprs {:?}",
                values.iter().map(|v| v.repr()).collect::<Vec<_>>()
            ),
            Err(e) => format!("error {}", e.class),
        };
        let want = match (field(case, "reprs"), field(case, "error")) {
            (Some(r), _) => format!("reprs {:?}", list(r).iter().map(text).collect::<Vec<_>>()),
            (_, Some(e)) => format!("error {}", text(e)),
            _ => panic!("case"),
        };
        if got != want {
            bad.push(format!("{fields:?}: got {got}, want {want}"));
        }
    }
    assert!(
        bad.is_empty(),
        "{} of {} differ:\n{}",
        bad.len(),
        cases.len(),
        bad.join("\n")
    );
    eprintln!("binary: {}/{} equal", cases.len(), cases.len());
}
