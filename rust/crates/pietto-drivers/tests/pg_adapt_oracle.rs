//! psycopg 3.3.9 adaptation, case by case against `tools/drivers/pg_adapt_dump.py`.

use pietto_drivers::postgres::adapt::{self, Param, Tz};
use pietto_drivers::postgres::errors::class_for_state;
use pyvalue::datetime::{Date, Datetime};
use pyvalue::decimal::DecimalValue;
use pyvalue::json::{Key, Value as Json};
use pyvalue::json_read::{Hooks, loads};
use pyvalue::{PyInt, PyStr};

#[test]
fn both_bytea_outputs_preserve_binary_values() {
    for (data, bytes) in [
        (b"".as_slice(), b"".as_slice()),
        (br"\x", b""),
        (br"\\x", br"\x"),
        (br"\x00205c7eff", b"\0 \\~\xff"),
        (br"\000 \\~\377", b"\0 \\~\xff"),
    ] {
        assert_eq!(
            adapt::load(17, data, &Tz::Utc).unwrap(),
            adapt::Value::Bytes(bytes.to_vec())
        );
    }
    for bad in [
        br"\".as_slice(),
        br"\40",
        br"\400",
        br"\008",
        br"\x+1",
        br"\x1",
        b"\xff",
    ] {
        assert!(adapt::load(17, bad, &Tz::Utc).is_err(), "{bad:?}");
    }
}

fn fixture() -> Json {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/pg_adapt.json"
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

fn param(spec: &Json) -> Param {
    let v = field(spec, "v");
    match text(field(spec, "t").expect("t")).as_str() {
        "none" => Param::None,
        "bool" => Param::Bool(matches!(v, Some(Json::Bool(true)))),
        "int" => Param::Int(PyInt::parse(&PyStr::from(text(v.expect("v")).as_str())).expect("int")),
        "float" => Param::Float(
            pyvalue::float::fromhex(&PyStr::from(text(v.expect("v")).as_str())).expect("hex"),
        ),
        "str" => match v.expect("v") {
            Json::Str(s) => Param::Str(s.clone()),
            other => panic!("{other:?}"),
        },
        "decimal" => Param::Decimal(
            DecimalValue::parse(&PyStr::from(text(v.expect("v")).as_str())).expect("decimal"),
        ),
        "date" => {
            let f: Vec<i64> = list(v.expect("v")).iter().map(int).collect();
            Param::Date(Date::new(f[0], f[1], f[2]).expect("date"))
        }
        "datetime" => {
            let f = list(v.expect("v"));
            let n: Vec<i64> = f[..7].iter().map(int).collect();
            let offset = match &f[7] {
                Json::Null => None,
                o => Some(int(o)),
            };
            Param::Datetime(Datetime {
                date: Date::new(n[0], n[1], n[2]).expect("date"),
                hour: n[3] as u32,
                minute: n[4] as u32,
                second: n[5] as u32,
                microsecond: n[6] as u32,
                utcoffset: offset,
            })
        }
        "uuid" => Param::Uuid(
            pyvalue::uuid::parse(&PyStr::from(text(v.expect("v")).as_str())).expect("uuid"),
        ),
        "bytes" => Param::Bytes(hex(&text(v.expect("v")))),
        other => panic!("kind {other}"),
    }
}

#[test]
fn dump_matches_psycopg() {
    let doc = fixture();
    let cases = list(field(&doc, "dump").expect("dump"));
    let mut bad = Vec::new();
    for case in cases {
        let p = param(field(case, "value").expect("value"));
        let got = adapt::dump(&p).expect("dump");
        let want_data = match field(case, "data").expect("data") {
            Json::Null => None,
            d => Some(hex(&text(d))),
        };
        if i64::from(got.oid) != int(field(case, "oid").expect("oid"))
            || i64::from(got.format) != int(field(case, "format").expect("format"))
            || got.data != want_data
        {
            bad.push(format!("{p:?}: got {got:?}, want data {want_data:?}"));
        }
    }
    assert!(
        bad.is_empty(),
        "{} of {} differ:\n{}",
        bad.len(),
        cases.len(),
        bad.join("\n")
    );
    eprintln!("dump: {}/{} equal", cases.len(), cases.len());
}

#[test]
fn load_matches_psycopg() {
    let doc = fixture();
    let cases = list(field(&doc, "load").expect("load"));
    let mut bad = Vec::new();
    for case in cases {
        let oid = int(field(case, "oid").expect("oid")) as u32;
        let data = hex(&text(field(case, "data").expect("data")));
        let got = match adapt::load(oid, &data, &Tz::Utc) {
            Ok(v) => format!("repr {}", v.repr()),
            Err(e) => format!("error {}", e.class),
        };
        let want = match (field(case, "repr"), field(case, "error")) {
            (Some(r), _) => format!("repr {}", text(r)),
            (_, Some(e)) => format!("error {}", text(e)),
            _ => panic!("case"),
        };
        if got != want {
            bad.push(format!(
                "oid {oid} {:?}: got {got}, want {want}",
                String::from_utf8_lossy(&data)
            ));
        }
    }
    assert!(
        bad.is_empty(),
        "{} of {} differ:\n{}",
        bad.len(),
        cases.len(),
        bad.join("\n")
    );
    eprintln!("load: {}/{} equal", cases.len(), cases.len());
}

#[test]
fn sqlstate_class_matches_psycopg() {
    let doc = fixture();
    let cases = list(field(&doc, "sqlstate").expect("sqlstate"));
    let mut bad = Vec::new();
    for case in cases {
        let code = text(field(case, "code").expect("code"));
        let want = text(field(case, "class").expect("class"));
        let got = class_for_state(&code);
        if got != want {
            bad.push(format!("{code:?}: got {got}, want {want}"));
        }
    }
    assert!(
        bad.is_empty(),
        "{} of {} differ:\n{}",
        bad.len(),
        cases.len(),
        bad.join("\n")
    );
    eprintln!("sqlstate: {}/{} equal", cases.len(), cases.len());
}
