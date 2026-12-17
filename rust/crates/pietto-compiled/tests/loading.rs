//! Differential test of `load_compiled` against the oracle dump (`tools/compiled/dump_loading.py`):
//! each golden payload's exact handoff and a refusal of each check (pin text and value,
//! producer, compatibility, a flipped payload byte), loaded with the oracle's
//! `supported_compatibility()` as the context value and the ported `verify_description`.
//! `PIETTO_COMPILED_LOADING=<file>` runs a fuller dump. A paired-form payload's exact handoff is
//! not compared here: it is counted as pending, and a pending cell fails the test.

use crate::common;

use std::sync::Arc;

use common::Exec;
use pietto_compiled::_project::project_compiled_loading::load_compiled;
use pietto_compiled::_project::project_compiled_lowering::emit_compiled;
use pietto_compiled::ports::DescriptionCheckImpl;
use pietto_project_base::_project::project_compiled_schema::{
    ScalarValue, SchemaError, Value, content_pin, decode, encode,
};
use pietto_project_core::ports::PyValue;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value as Json};
use pyvalue::json_read::{Hooks, loads};

fn get<'a>(line: &'a Json, key: &str) -> &'a Json {
    let Json::Object(pairs) = line else {
        panic!("object")
    };
    &pairs
        .iter()
        .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key)))
        .expect(key)
        .1
}

fn text(json: &Json) -> String {
    match json {
        Json::Str(s) => s.as_str().expect("utf-8").to_owned(),
        other => panic!("not text: {other:?}"),
    }
}

/// The payload bytes the dump wrote with `surrogateescape` (a flipped byte may break UTF-8).
fn surrogateescape(json: &Json) -> Vec<u8> {
    let Json::Str(s) = json else {
        panic!("not text")
    };
    let mut bytes = Vec::new();
    for point in s.code_points() {
        if (0xDC80..=0xDCFF).contains(&point) {
            bytes.push((point - 0xDC00) as u8);
        } else {
            let c = char::from_u32(point).expect("scalar value");
            bytes.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
        }
    }
    bytes
}

/// A compatibility tuple: ints and strings.
fn compatibility(json: &Json) -> Vec<Value> {
    let Json::Array(items) = json else {
        panic!("array")
    };
    (items.iter())
        .map(|item| match item {
            Json::Int(i) => Value::Int(i.decimal_unlimited().parse().expect("i64")),
            other => Value::Str(text(other)),
        })
        .collect()
}

fn rendered(result: &Result<impl Sized, SchemaError>) -> String {
    match result {
        Ok(_) => "ok".into(),
        Err(SchemaError::Compiled(e)) => format!("CompiledError:{}", e.0),
        Err(SchemaError::Python(name) | SchemaError::Raised(name, _)) => (*name).to_owned(),
    }
}

#[test]
fn signed_minimum_can_replace_an_int_slot_but_cannot_create_one() {
    // PostgreSQL and MySQL comparisons with ordinary Int slots.
    for raw in [
        include_bytes!("fixtures/cases/1/vpure.bundle").as_slice(),
        include_bytes!("fixtures/cases/9/vpure.bundle").as_slice(),
    ] {
        let mut description = decode(raw).expect("bundle");
        let load = |bytes: &[u8]| {
            load_compiled(
                bytes,
                &content_pin(bytes).expect("pin"),
                &description.producer,
                &description.compatibility,
                &description.compatibility,
                Arc::new(DescriptionCheckImpl(Exec)),
                &Exec,
            )
        };
        let root = load(raw).expect("ordinary slots");
        let slots: Vec<_> = root
            .description
            .records()
            .filter(|r| r.address.kind == "slot")
            .collect();
        let values = vec![PyValue::Int(i64::MIN.into()); slots.len()];
        let (artifact, _) = emit_compiled(&root, &values, None, &Exec).expect("rebind to minimum");
        assert_eq!(artifact.fixed_values.len(), slots.len());
        assert!(
            artifact
                .fixed_values
                .iter()
                .all(|f| matches!(&f.value, PyValue::Int(i) if *i == i64::MIN.into()))
        );

        let literal = slots[0]
            .get("literal")
            .expect("literal")
            .address()
            .expect("address");
        let record = description
            .members
            .iter_mut()
            .flat_map(|(_, group)| group)
            .find(|r| &r.address == literal)
            .expect("slot literal");
        let [_, Value::Scalar(scalar), _] = record.values.as_mut_slice() else {
            panic!("literal record")
        };
        scalar.value = ScalarValue::Int(i64::MIN);
        let changed = encode(&description).expect("encode");
        assert_eq!(
            rendered(&load(&changed)),
            "CompiledError:COMPILED_SLOT_ELIGIBILITY"
        );
    }
}

#[test]
fn load_compiled_matches_the_oracle() {
    let path = std::env::var("PIETTO_COMPILED_LOADING").unwrap_or_else(|_| {
        concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/loading.jsonl").to_owned()
    });
    let data = std::fs::read_to_string(&path).expect("vectors");
    let mut lines = data
        .lines()
        .map(|line| loads(&PyStr::from(line), &mut Hooks::default()).expect("line"));
    let supported = compatibility(get(&lines.next().expect("header"), "supported"));
    let check = Arc::new(DescriptionCheckImpl(Exec));
    let (mut cells, mut equal, mut pending, mut failures) = (0, 0, 0, Vec::new());
    for line in lines {
        cells += 1;
        let variant = text(get(&line, "variant"));
        if variant == "exact" && matches!(get(&line, "paired"), Json::Bool(true)) {
            pending += 1;
            continue;
        }
        let raw = surrogateescape(get(&line, "raw"));
        let result = load_compiled(
            &raw,
            &text(get(&line, "pin")),
            &text(get(&line, "producer")),
            &compatibility(get(&line, "compatibility")),
            &supported,
            check.clone(),
            &Exec,
        );
        let (want, got) = (text(get(&line, "outcome")), rendered(&result));
        if want == got {
            equal += 1;
        } else {
            failures.push(format!("{variant}: expected {want} got {got}"));
        }
    }
    eprintln!("load_compiled: {equal} / {cells} cells equal, {pending} pending (paired form)");
    for failure in failures.iter().take(40) {
        eprintln!("{failure}");
    }
    assert!(failures.is_empty(), "{} cells differ", failures.len());
    assert_eq!(pending, 0, "pending cells");
}
