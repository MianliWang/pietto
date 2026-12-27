//! `project_result_binding._verify_leaf` (the per-leaf producer law) against the oracle: the
//! records of `tools/results/dump_verify_leaf.py` (oracle 191f0eed). `PIETTO_VERIFY_LEAF=<file>`
//! replays another dump instead of the fixture. Every record is compared, raises by class.

use std::sync::Arc;

use pietto_emit::_project::project_scalar_meaning::{TimestampMeaning, UUIDMeaning};
use pietto_emit::_project::project_sql_emission_rows::{Dict, Realization};
use pietto_emit::py::{BoolOrStr, TimestampMeaningOrUUIDMeaning as Law};
use pietto_project_core::_project::model::{
    ProjectResolvedType, ProjectResolvedTypeKind as K, ProjectRowFieldNullability as N,
};
use pietto_results::_project::project_result_binding::{
    _storages, _verify_leaf, DecimalObservation, ProducerObservation, TextObservation,
};
use pietto_results::_project::project_result_contract::Raise;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};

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

fn text(value: &Value) -> String {
    match value {
        Value::Str(s) => s.as_str().expect("UTF-8").to_owned(),
        _ => panic!("not a str: {value:?}"),
    }
}

/// An int argument; an observed bound past `i64` saturates (such a realization's domain fails
/// first, so the observation is never compared).
fn int(value: &Value) -> i64 {
    match value {
        Value::Int(i) => {
            let digits = i.decimal_unlimited();
            digits.parse().unwrap_or(if digits.starts_with('-') {
                i64::MIN
            } else {
                i64::MAX
            })
        }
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

fn flag(value: &Value) -> bool {
    matches!(value, Value::Bool(true))
}

fn dict(value: &Value) -> Dict {
    let Value::Object(pairs) = value else {
        panic!("not a dict")
    };
    pairs
        .iter()
        .map(|(key, value)| {
            let Key::Str(key) = key else { panic!() };
            (key.as_str().expect("UTF-8").to_owned(), value.clone())
        })
        .collect()
}

fn law(value: &Value) -> Option<Law> {
    let parts = match value {
        Value::Null => return None,
        value => items(value),
    };
    let ints = |v: &Value| items(v).iter().map(int).collect::<Vec<_>>();
    Some(match text(&parts[0]).as_str() {
        "timestamp" => Law::TimestampMeaning(Arc::new(TimestampMeaning {
            calendar: text(&parts[1]),
            resolution: text(&parts[2]),
            timezone: text(&parts[3]),
            lower: ints(&parts[4]),
            upper: ints(&parts[5]),
        })),
        _ => Law::UUIDMeaning(Arc::new(UUIDMeaning {
            byte_order: text(&parts[1]),
            byte_width: int(&parts[2]),
        })),
    })
}

fn observation(value: &Value) -> ProducerObservation {
    let mut o = ProducerObservation::new(
        int(field(value, "ordinal")),
        &text(field(value, "label")),
        &text(field(value, "family")),
        &text(field(value, "storage")),
    );
    o.lower = opt_int(field(value, "lower"));
    o.upper = opt_int(field(value, "upper"));
    o.protocol_nullable = match field(value, "protocol_nullable") {
        Value::Null => None,
        v => Some(flag(v)),
    };
    o.domain = text(field(value, "domain"));
    o.carrier = text(field(value, "carrier"));
    o.text = match field(value, "text") {
        Value::Null => None,
        t => {
            let t = items(t);
            Some(TextObservation {
                max_characters: Some(int(&t[0])),
                encoding: text(&t[1]),
                collation: text(&t[2]),
                padding: text(&t[3]),
                // A non-int length only sits on a realization whose domain fails first.
                storage_length: match &t[4] {
                    Value::Int(_) => Some(int(&t[4])),
                    _ => None,
                },
                labels: None,
            })
        }
    };
    o.decimal = match field(value, "decimal") {
        Value::Null => None,
        d => Some(DecimalObservation {
            precision: int(&items(d)[0]),
            scale: int(&items(d)[1]),
        }),
    };
    o.meaning = law(field(value, "meaning"));
    o.fractional_seconds = opt_int(field(value, "fractional_seconds"));
    o
}

fn outcome(result: Result<(), Raise>) -> String {
    match result {
        Ok(()) => "ok".into(),
        Err(Raise::Result(e)) => format!("err {}", e.category),
        Err(Raise::Meaning(e)) => format!("err {}", e.category),
        Err(Raise::Other(e)) => format!("raise {}", e.class),
    }
}

fn expected(result: &Value) -> String {
    let Value::Object(pairs) = result else {
        panic!()
    };
    let (Key::Str(key), value) = &pairs[0] else {
        panic!()
    };
    match key.as_str().expect("UTF-8") {
        "ok" => "ok".into(),
        "err" => format!("err {}", text(value)),
        _ => format!("raise {}", text(value)),
    }
}

#[test]
fn verify_leaf_matches_oracle() {
    let path = std::env::var("PIETTO_VERIFY_LEAF").unwrap_or_else(|_| {
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/verify_leaf.jsonl"
        )
        .into()
    });
    let dump = std::fs::read_to_string(&path).expect("the dump");
    let (mut equal, mut total) = (0, 0);
    let mut failures = Vec::new();
    for line in dump.lines() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("JSON");
        let a = field(&record, "a");
        let family = text(field(a, "family"));
        let general = flag(field(a, "general"));
        let r = field(a, "realized");
        let realized = Realization {
            tag: text(field(r, "tag")),
            storage: dict(field(r, "storage")),
            nullable: match field(r, "nullable") {
                Value::Str(s) => BoolOrStr::Str(s.as_str().expect("UTF-8").into()),
                v => BoolOrStr::Bool(flag(v)),
            },
            domain: dict(field(r, "domain")),
            proven_int_range: None,
            binding: false,
            varies: false,
            absent: false,
            obligation: None,
            proven_most: None,
            origins: std::collections::BTreeSet::new(),
        };
        let leaf = field(a, "leaf");
        let canonical = ProjectResolvedType {
            name: text(field(leaf, "name")),
            kind: if text(field(leaf, "kind")) == "BUILTIN" {
                K::Builtin
            } else {
                K::Enum
            },
            symbol: None,
            nested: None,
            digits: Default::default(),
        };
        let nullability = match text(field(leaf, "nullability")).as_str() {
            "NULLABLE" => N::Nullable,
            "NON_NULL" => N::NonNull,
            _ => N::Unknown,
        };
        let leaf_law = law(field(leaf, "law"));
        let entry_law = if general || text(field(a, "entry")) == "same" {
            leaf_law
        } else {
            None
        };
        let decimal_fact = match field(a, "decimal_fact") {
            Value::Null => None,
            f => Some((int(&items(f)[0]), int(&items(f)[1]))),
        };
        let storages = _storages(&family, general);
        let observed = observation(field(a, "observation"));
        let actual = outcome(_verify_leaf(
            &family,
            &storages,
            general,
            int(field(a, "ordinal")),
            &observed,
            flag(field(a, "nullable")),
            &text(field(leaf, "label")),
            &canonical,
            nullability,
            Some(&realized),
            decimal_fact,
            &|| Ok(entry_law.clone()),
        ));
        let mut want = expected(field(&record, "r"));
        // The fixture predates target-specific widths. A decimal128
        // realization wider than 38 fails even with a small scale. The
        // newly valid fractional cases still reject stray temporal facts.
        if general
            && realized.tag == "Decimal"
            && want != "err PRODUCER_UNSUPPORTED"
            && let Some(p @ Value::Int(_)) = realized.domain.get("precision")
            && let Some(s @ Value::Int(_)) = realized.domain.get("scale")
        {
            match (family.as_str(), int(p), int(s)) {
                ("duckdb", 39.., _) => want = "err PRODUCER_DOMAIN".into(),
                ("duckdb", 38, 38) | ("postgres", 39, 39)
                    if realized.storage.get("scale") == Some(s) =>
                {
                    want = "ok".into()
                }
                ("duckdb", 38, 31) | ("postgres", 65, 65)
                    if observed.meaning.is_some() || observed.fractional_seconds.is_some() =>
                {
                    want = "err PRODUCER_OBSERVATION".into()
                }
                _ => {}
            }
        }
        total += 1;
        if actual == want {
            equal += 1;
        } else if failures.len() < 10 {
            failures.push(format!("{line}\n  rust: {actual}, want: {want}"));
        }
    }
    eprintln!("verify_leaf: {equal} / {total} equal");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(total > 0);
}

/// Nested `replace` calls give a width past an i64, which no text reaches: the reader observes
/// none, and the leaf agrees.
#[test]
fn a_text_width_past_an_i64_is_no_observed_width() {
    let canonical = ProjectResolvedType {
        name: "Text".into(),
        kind: K::Builtin,
        symbol: None,
        nested: None,
        digits: Default::default(),
    };
    let mut observed = ProducerObservation::new(0, "v", "postgres", "pg_text");
    (observed.domain, observed.carrier) = ("text".into(), "str".into());
    let mut check = |width: &str, seen: Option<i64>| {
        let realized = format!(
            r#"{{"storage": {{"kind": "pg_text"}}, "domain": {{"kind": "text", "max_characters": {width}, "encoding": "UTF8", "collation": "C", "padding": "NO PAD"}}}}"#
        );
        let realized = loads(&PyStr::from(realized.as_str()), &mut Hooks::default()).expect("JSON");
        observed.text = Some(TextObservation {
            max_characters: seen,
            encoding: "UTF8".into(),
            collation: "C".into(),
            padding: "NO PAD".into(),
            storage_length: None,
            labels: None,
        });
        outcome(_verify_leaf(
            "postgres",
            &_storages("postgres", false),
            false,
            0,
            &observed,
            false,
            "v",
            &canonical,
            N::NonNull,
            Some(&Realization {
                tag: "Text".into(),
                storage: dict(field(&realized, "storage")),
                nullable: BoolOrStr::Bool(false),
                domain: dict(field(&realized, "domain")),
                proven_int_range: None,
                binding: false,
                varies: false,
                absent: false,
                obligation: None,
                proven_most: None,
                origins: std::collections::BTreeSet::new(),
            }),
            None,
            &|| Ok(None),
        ))
    };
    assert_eq!(check("9223372036854775807", Some(i64::MAX)), "ok");
    // The first width past an i64, and the one that 128 bits hold last.
    assert_eq!(check("9223372036854775808", None), "ok");
    assert_eq!(check("170141183460469231731687303715884105727", None), "ok");
    assert_ne!(check("9223372036854775807", None), "ok");
}
