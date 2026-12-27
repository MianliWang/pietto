//! The pre-Arrow laws of `project_arrow_result` (`_value`, `_text_bytes`, `_decimal_value`,
//! `_container`, `_child_charge`, `_dimensions`) and `project_result_reader._limits_values`
//! against the oracle: the records of `tools/results/dump_arrow_values.py` (oracle 191f0eed),
//! `{"f", "a", "r"}` per call with tagged values. `PIETTO_ARROW_VALUES=<file>` replays another
//! dump instead of the fixture. Every record is compared, raises included (by class).

use pietto_plan::_project::project_sql_emission_parameters::{Date, Datetime, DecimalValue};
use pietto_results::_project::project_arrow_result::{
    _child_charge, _container, _decimal_value, _dimensions, _text_bytes, _value, BatchLimits,
    Value as V,
};
use pietto_results::_project::project_result_binding::{
    DecimalObservation, Leaf, ProducerObservation, TextObservation,
};
use pietto_results::_project::project_result_contract::Raise;
use pietto_results::_project::project_result_reader::{_limits_values, FiniteReaderLimits};
use pyvalue::decimal::PyDecimal;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};
use pyvalue::{PyInt, PyStr};

fn field<'a>(value: &'a Value, name: &str) -> &'a Value {
    let Value::Object(pairs) = value else {
        panic!("not an object: {value:?}")
    };
    &pairs
        .iter()
        .find(|(key, _)| *key == Key::Str(PyStr::from(name)))
        .unwrap_or_else(|| panic!("no {name}"))
        .1
}

fn text(value: &Value) -> &str {
    match value {
        Value::Str(s) => s.as_str().expect("UTF-8"),
        _ => panic!("not a str: {value:?}"),
    }
}

fn int(value: &Value) -> i64 {
    match value {
        Value::Int(i) => i.decimal_unlimited().parse().expect("an i64"),
        _ => panic!("not an int: {value:?}"),
    }
}

fn opt_int(value: &Value) -> Option<i64> {
    match value {
        Value::Null => None,
        _ => Some(int(value)),
    }
}

fn items(value: &Value) -> &[Value] {
    match value {
        Value::Array(items) => items,
        _ => panic!("not a list: {value:?}"),
    }
}

fn obj(pairs: Vec<(&str, Value)>) -> Value {
    let mut pairs: Vec<(Key, Value)> = pairs
        .into_iter()
        .map(|(k, v)| (Key::Str(PyStr::from(k)), v))
        .collect();
    pairs.sort_by(|a, b| match (&a.0, &b.0) {
        (Key::Str(x), Key::Str(y)) => x.as_str().cmp(&y.as_str()),
        _ => unreachable!(),
    });
    Value::Object(pairs)
}

fn s(text: &str) -> Value {
    Value::Str(PyStr::from(text))
}

fn decode(value: &Value) -> V {
    let tag = text(field(value, "t"));
    let v = || field(value, "v");
    match tag {
        "none" => V::None,
        "bool" => V::Bool(matches!(v(), Value::Bool(true))),
        "int" => {
            let digits = text(v());
            let (negative, digits) = digits
                .strip_prefix('-')
                .map_or((false, digits), |d| (true, d));
            V::Int(PyInt::from_decimal(negative, digits).expect("digits"))
        }
        "float" => {
            let Value::Str(hex) = v() else { panic!() };
            V::Float(pyvalue::float::fromhex(hex).expect("float.hex()"))
        }
        "str" => V::Str(
            PyStr::from_code_points(items(v()).iter().map(|c| int(c) as u32)).expect("code points"),
        ),
        "bytes" => V::Bytes(hex_bytes(text(v()))),
        "dec" => {
            let parts = items(v());
            V::Decimal(DecimalValue::Finite(
                PyDecimal::from_tuple(int(&parts[0]) == 1, text(&parts[1]), int(&parts[2]))
                    .expect("digits"),
            ))
        }
        "decx" => {
            let spelled = text(v());
            let negative = spelled.starts_with('-');
            V::Decimal(if spelled.ends_with("Infinity") {
                DecimalValue::Infinite { negative }
            } else {
                DecimalValue::NaN {
                    negative,
                    signaling: spelled.contains("sNaN"),
                    payload: String::new(),
                }
            })
        }
        "date" => {
            let p = items(v());
            V::Date(date(p))
        }
        "dt" => {
            let p = items(v());
            V::Datetime {
                value: Datetime {
                    date: date(p),
                    hour: int(&p[3]) as u32,
                    minute: int(&p[4]) as u32,
                    second: int(&p[5]) as u32,
                    microsecond: int(&p[6]) as u32,
                    utcoffset: opt_int(field(value, "off")),
                },
                fold: int(field(value, "fold")) as u8,
            }
        }
        "uuid" => V::Uuid(u128::from_str_radix(text(v()), 16).expect("hex")),
        "tuple" => V::Tuple(items(v()).iter().map(decode).collect()),
        "list" => V::List(items(v()).iter().map(decode).collect()),
        "other" => V::Other,
        _ => panic!("tag {tag}"),
    }
}

fn date(p: &[Value]) -> Date {
    Date {
        year: int(&p[0]) as i32,
        month: int(&p[1]) as u32,
        day: int(&p[2]) as u32,
    }
}

fn hex_bytes(hex: &str) -> Vec<u8> {
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).expect("hex"))
        .collect()
}

fn encode(value: &V) -> Value {
    let tagged = |t: &str, v: Value| obj(vec![("t", s(t)), ("v", v)]);
    let int_of = |i: i64| Value::Int(PyInt::from(i));
    match value {
        V::None => obj(vec![("t", s("none"))]),
        V::Bool(b) => tagged("bool", Value::Bool(*b)),
        V::Int(i) => tagged("int", Value::Str(PyStr::from(i.decimal_unlimited()))),
        V::Float(f) => tagged("float", s(&pyvalue::float::hex(*f))),
        V::Str(text) => tagged(
            "str",
            Value::Array(text.code_points().map(|c| int_of(i64::from(c))).collect()),
        ),
        V::Bytes(bytes) => tagged(
            "bytes",
            s(&bytes.iter().map(|b| format!("{b:02x}")).collect::<String>()),
        ),
        V::Decimal(DecimalValue::Finite(d)) => {
            let (sign, digits, exponent) = d.as_tuple();
            let digits: String = digits.iter().map(|d| char::from(b'0' + d)).collect();
            tagged(
                "dec",
                Value::Array(vec![int_of(i64::from(sign)), s(&digits), int_of(exponent)]),
            )
        }
        V::Date(d) => tagged(
            "date",
            Value::Array(vec![
                int_of(i64::from(d.year)),
                int_of(i64::from(d.month)),
                int_of(i64::from(d.day)),
            ]),
        ),
        V::Decimal(DecimalValue::Infinite { negative }) => {
            tagged("decx", s(if *negative { "-Infinity" } else { "Infinity" }))
        }
        V::Decimal(DecimalValue::NaN {
            negative,
            signaling,
            ..
        }) => tagged(
            "decx",
            s(&format!(
                "{}{}NaN",
                if *negative { "-" } else { "" },
                if *signaling { "s" } else { "" }
            )),
        ),
        V::Datetime { value, fold } => obj(vec![
            ("t", s("dt")),
            (
                "v",
                Value::Array(
                    [
                        i64::from(value.date.year),
                        i64::from(value.date.month),
                        i64::from(value.date.day),
                        i64::from(value.hour),
                        i64::from(value.minute),
                        i64::from(value.second),
                        i64::from(value.microsecond),
                    ]
                    .into_iter()
                    .map(int_of)
                    .collect(),
                ),
            ),
            ("off", value.utcoffset.map_or(Value::Null, int_of)),
            ("fold", int_of(i64::from(*fold))),
        ]),
        V::Uuid(uuid) => tagged("uuid", s(&format!("{uuid:032x}"))),
        V::Tuple(values) => tagged("tuple", Value::Array(values.iter().map(encode).collect())),
        V::List(values) => tagged("list", Value::Array(values.iter().map(encode).collect())),
        V::Other => obj(vec![("t", s("other"))]),
    }
}

fn observation(value: &Value) -> ProducerObservation {
    let mut o = ProducerObservation::new(0, "f", "postgres", text(field(value, "storage")));
    o.lower = opt_int(field(value, "lower"));
    o.upper = opt_int(field(value, "upper"));
    o.domain = "d".into();
    o.carrier = text(field(value, "carrier")).into();
    o.text = match field(value, "text") {
        Value::Null => None,
        t => Some(TextObservation {
            max_characters: Some(int(&items(t)[0])),
            encoding: "UTF8".into(),
            collation: "C".into(),
            padding: "NO PAD".into(),
            storage_length: opt_int(&items(t)[1]),
            labels: None,
        }),
    };
    o.decimal = decimal(field(value, "decimal"));
    o
}

fn decimal(value: &Value) -> Option<DecimalObservation> {
    match value {
        Value::Null => None,
        d => Some(DecimalObservation {
            precision: int(&items(d)[0]),
            scale: int(&items(d)[1]),
        }),
    }
}

fn outcome(result: Result<Value, Raise>) -> Value {
    match result {
        Ok(value) => obj(vec![("ok", value)]),
        Err(Raise::Result(e)) => obj(vec![("err", s(&e.category))]),
        Err(Raise::Meaning(e)) => obj(vec![("err", s(&e.category))]),
        Err(Raise::Other(e)) => obj(vec![("raise", s(e.class))]),
    }
}

#[test]
fn arrow_value_laws_match_oracle() {
    let path = std::env::var("PIETTO_ARROW_VALUES").unwrap_or_else(|_| {
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/arrow_values.jsonl"
        )
        .into()
    });
    let dump = std::fs::read_to_string(&path).expect("the dump");
    let (mut equal, mut total) = (0, 0);
    let mut failures = Vec::new();
    for line in dump.lines() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("JSON");
        let name = text(field(&record, "f"));
        let a = items(field(&record, "a"));
        let actual = match name {
            "_value" => {
                let leaf = &a[1];
                let o = observation(field(leaf, "obs"));
                let bound = Leaf {
                    kind: text(field(leaf, "kind")),
                    nullable: matches!(field(leaf, "nullable"), Value::Bool(true)),
                    observation: &o,
                };
                let logical = matches!(a[2], Value::Bool(true));
                outcome(_value(&decode(&a[0]), &bound, logical).map(|v| encode(&v)))
            }
            "_text_bytes" => {
                let V::Str(value) = decode(&a[0]) else {
                    panic!()
                };
                outcome(_text_bytes(&value, int(&a[1])).map(|n| Value::Int(PyInt::from(n))))
            }
            "_decimal_value" => {
                let d = decimal(&a[1]);
                outcome(_decimal_value(&decode(&a[0]), d.as_ref()).map(|v| encode(&v)))
            }
            "_container" => {
                let nullable = matches!(a[1], Value::Bool(true));
                outcome(
                    _container(&decode(&a[0]), nullable, int(&a[2]) as usize).map(|c| match c {
                        None => encode(&V::None),
                        Some(seqs) => encode(&V::Tuple(seqs.into_iter().map(V::Tuple).collect())),
                    }),
                )
            }
            "_child_charge" => {
                let children: Vec<_> = items(&a[0])
                    .iter()
                    .map(|leaf| {
                        (
                            text(field(leaf, "kind")),
                            matches!(field(leaf, "nullable"), Value::Bool(true)),
                            observation(field(leaf, "obs")),
                        )
                    })
                    .collect();
                let leaves: Vec<_> = children
                    .iter()
                    .map(|(kind, nullable, o)| Leaf {
                        kind,
                        nullable: *nullable,
                        observation: o,
                    })
                    .collect();
                outcome(_child_charge(&leaves, int(&a[1])).map(|n| Value::Int(PyInt::from(n))))
            }
            "_dimensions" => {
                let l = items(&a[2]);
                let limits = BatchLimits {
                    fields: int(&l[0]),
                    rows: int(&l[1]),
                    bytes: int(&l[2]),
                };
                outcome(_dimensions(int(&a[0]), int(&a[1]), &limits).map(|()| Value::Null))
            }
            "_limits_values" => {
                let v: Vec<i64> = items(&a[0]).iter().map(int).collect();
                let limits = FiniteReaderLimits {
                    batch: BatchLimits {
                        fields: v[3],
                        rows: v[4],
                        bytes: v[5],
                    },
                    max_batches: v[0],
                    max_total_rows: v[1],
                    max_total_bytes: v[2],
                };
                outcome(_limits_values(&limits).map(|values| {
                    Value::Array(values.iter().map(|n| Value::Int(PyInt::from(*n))).collect())
                }))
            }
            _ => panic!("unknown function {name}"),
        };
        total += 1;
        if actual == *field(&record, "r") {
            equal += 1;
        } else if failures.len() < 10 {
            failures.push(format!("{line}\n  rust: {actual:?}"));
        }
    }
    eprintln!("arrow value laws: {equal} / {total} equal");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(total > 0);
}

/// A `Duration` arrives as a count of microseconds no longer than the longest one, either way.
#[test]
fn a_duration_is_held_to_its_range() {
    let mut observation = ProducerObservation::new(0, "v", "postgres", "pg_int8");
    observation.domain = "duration".to_owned();
    let bound = Leaf {
        kind: "Duration",
        nullable: true,
        observation: &observation,
    };
    let most = 999_999_999_999_999_999_i64;
    for (value, held) in [
        (V::Int(PyInt::from(most)), true),
        (V::Int(PyInt::from(-most)), true),
        (V::Int(PyInt::from(most + 1)), false),
        (V::Int(PyInt::from(-most - 1)), false),
        (V::Bool(true), false),
        (V::None, true),
    ] {
        for logical in [false, true] {
            match _value(&value, &bound, logical) {
                Ok(given) => assert!(held && encode(&given) == encode(&value)),
                Err(Raise::Result(error)) => {
                    assert_eq!((held, &*error.category), (false, "VALUE_DOMAIN"))
                }
                Err(_) => panic!("another error"),
            }
        }
    }
}

/// The text of an `enum` is one of its labels: MySQL stores `''` for a text that is none of them.
#[test]
fn a_text_that_is_no_label_is_refused() {
    let mut observation = ProducerObservation::new(0, "v", "mysql", "my_utf8mb4_text");
    observation.domain = "text".to_owned();
    observation.text = Some(TextObservation {
        max_characters: Some(5),
        encoding: "utf8mb4".into(),
        collation: "utf8mb4_0900_bin".into(),
        padding: "NO PAD".into(),
        storage_length: None,
        labels: Some(vec!["sad".to_owned(), "ok".to_owned()]),
    });
    let bound = Leaf {
        kind: "Text",
        nullable: true,
        observation: &observation,
    };
    for (text, held) in [("ok", true), ("", false), ("OK", false), ("happy", false)] {
        let value = V::Str(PyStr::from(text));
        match _value(&value, &bound, false) {
            Ok(given) => assert!(held && encode(&given) == encode(&value), "{text}"),
            Err(Raise::Result(error)) => {
                assert_eq!((held, &*error.category), (false, "VALUE_DOMAIN"), "{text}")
            }
            Err(_) => panic!("another error"),
        }
    }
}
