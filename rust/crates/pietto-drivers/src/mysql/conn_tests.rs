//! The wire helpers against `tools/drivers/my_wire_dump.py`
//! (mysql-connector-python 26.10.0): statement-execute packets, format
//! parameters, scrambles, ERR packets, length-coded string lists.

use pyvalue::datetime::{Date, Datetime};
use pyvalue::decimal::DecimalValue;
use pyvalue::json::{Key, Value as Json};
use pyvalue::json_read::{Hooks, loads};
use pyvalue::{PyInt, PyStr};

use super::*;

fn fixture() -> Json {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/my_wire.json"
    ))
    .expect("fixture");
    loads(&PyStr::from(text.as_str()), &mut Hooks::default()).expect("json")
}

fn get<'v>(value: &'v Json, name: &str) -> &'v Json {
    let Json::Object(pairs) = value else {
        panic!("not an object")
    };
    pairs
        .iter()
        .find(|(k, _)| *k == Key::Str(PyStr::from(name)))
        .map(|(_, v)| v)
        .expect("key")
}

fn list(value: &Json) -> &[Json] {
    match value {
        Json::Array(items) => items,
        other => panic!("not a list: {other:?}"),
    }
}

fn text(value: &Json) -> String {
    match value {
        Json::Str(s) => s.as_str().expect("utf-8").to_owned(),
        other => panic!("not a string: {other:?}"),
    }
}

fn opt_text(value: &Json) -> Option<String> {
    match value {
        Json::Null => None,
        other => Some(text(other)),
    }
}

fn hex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("hex"))
        .collect()
}

fn to_hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn date(s: &str) -> Date {
    let p: Vec<u32> = s.split('-').map(|x| x.parse().expect("date")).collect();
    Date {
        year: i32::try_from(p[0]).expect("year"),
        month: p[1],
        day: p[2],
    }
}

fn value(spec: &Json) -> Value {
    let [kind, v] = list(spec) else {
        panic!("param")
    };
    let v = text(v);
    match text(kind).as_str() {
        "none" => Value::None,
        "bool" => Value::Bool(v == "True"),
        "int" => Value::Int(PyInt::parse(&PyStr::from(v.as_str())).expect("int")),
        "float" => Value::Float(v.parse().expect("float")),
        "str" => Value::Str(PyStr::from(v.as_str())),
        "bytes" => Value::Bytes(hex(&v)),
        "decimal" => {
            Value::Decimal(DecimalValue::parse(&PyStr::from(v.as_str())).expect("decimal"))
        }
        "date" => Value::Date(date(&v)),
        "datetime" => {
            let (d, t) = v.split_once('T').expect("T");
            let (hms, micro) = t.split_once('.').unwrap_or((t, "0"));
            let h: Vec<u32> = hms.split(':').map(|x| x.parse().expect("time")).collect();
            let dt = Datetime {
                date: date(d),
                hour: h[0],
                minute: h[1],
                second: h[2],
                microsecond: micro.parse().expect("us"),
                utcoffset: None,
            };
            Value::Datetime(dt, None)
        }
        "timedelta" => {
            let p: Vec<i64> = v.split(' ').map(|x| x.parse().expect("td")).collect();
            Value::Timedelta {
                days: p[0],
                seconds: p[1],
                microseconds: p[2],
            }
        }
        other => panic!("kind {other}"),
    }
}

/// `["ok", hex]` or `["raise", class]` against a result.
fn check(expected: &Json, got: Result<Vec<u8>, MyError>) -> bool {
    let [kind, v] = list(expected) else {
        panic!("outcome")
    };
    match (text(kind).as_str(), got) {
        ("ok", Ok(bytes)) => to_hex(&bytes) == text(v),
        ("raise", Err(e)) => e.class == text(v),
        _ => false,
    }
}

#[test]
fn make_stmt_execute_matches_the_connector() {
    let fx = fixture();
    let cases = list(get(&fx, "execute"));
    let mut bad = Vec::new();
    for (i, case) in cases.iter().enumerate() {
        let [params, attrs, expected] = list(case) else {
            panic!("case")
        };
        let params: Vec<Value> = list(params).iter().map(value).collect();
        let attrs = matches!(attrs, Json::Bool(true));
        if !check(
            expected,
            make_stmt_execute(7, &params, params.len(), 0, attrs),
        ) {
            bad.push(i);
        }
    }
    assert!(
        bad.is_empty(),
        "{} of {} execute cases differ, first {:?}",
        bad.len(),
        cases.len(),
        &bad[..bad.len().min(5)]
    );
}

#[test]
fn format_parameters_match_the_connector() {
    let fx = fixture();
    let cases = list(get(&fx, "text"));
    let mut bad = Vec::new();
    for (i, case) in cases.iter().enumerate() {
        let [param, mode, expected] = list(case) else {
            panic!("case")
        };
        if !check(expected, text_param(&value(param), &text(mode))) {
            bad.push(i);
        }
    }
    assert!(
        bad.is_empty(),
        "{} of {} text cases differ, first {:?}",
        bad.len(),
        cases.len(),
        &bad[..bad.len().min(5)]
    );
}

#[test]
fn scrambles_match_the_plugin() {
    let fx = fixture();
    for case in list(get(&fx, "scramble")) {
        let [pw, nonce, expected] = list(case) else {
            panic!("case")
        };
        assert_eq!(
            to_hex(&scramble(&text(pw), &hex(&text(nonce)))),
            text(expected)
        );
    }
}

#[test]
fn err_packets_match_get_exception() {
    let fx = fixture();
    for case in list(get(&fx, "err")) {
        let [pkt, expected] = list(case) else {
            panic!("case")
        };
        let [class, errno, state, msg] = list(expected) else {
            panic!("expected")
        };
        let e = get_exception(&hex(&text(pkt)));
        let Json::Int(errno) = errno else {
            panic!("errno")
        };
        assert_eq!(
            (
                e.class.to_owned(),
                e.errno.map(i64::from),
                e.sqlstate,
                e.message
            ),
            (
                text(class),
                errno.decimal_unlimited().parse().ok(),
                opt_text(state),
                text(msg)
            ),
            "packet {}",
            text(pkt)
        );
    }
}

#[test]
fn lc_string_lists_match_utils() {
    let fx = fixture();
    for case in list(get(&fx, "lcl")) {
        let [buf, expected] = list(case) else {
            panic!("case")
        };
        let got = read_lc_string_list(&hex(&text(buf))).map(|cells| {
            cells
                .iter()
                .map(|c| c.as_deref().map(to_hex))
                .collect::<Vec<_>>()
        });
        let expected = match expected {
            Json::Null => None,
            other => Some(list(other).iter().map(opt_text).collect::<Vec<_>>()),
        };
        assert_eq!(got, expected, "buffer {}", text(buf));
    }
}
