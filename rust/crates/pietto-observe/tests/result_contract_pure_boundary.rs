//! Differential test of `project_result_contract_pure_boundary` against the
//! oracle's dump (`tools/observe3/dump_result_contract.py`). The committed
//! `tests/fixtures/result_contract.vectors` is checked always; set
//! `PIETTO_OBSERVE_FIXTURES` to a directory holding a fuller
//! `result_contract.vectors` to check that too.

use std::collections::HashMap;
use std::path::PathBuf;

use pietto_observe::_project::project_result_contract_pure_boundary::{
    Checked, DocumentLimits, decode_contract, encode_document, reencode_contract,
};
use pyvalue::json::{Key, Value, dumps_canonical};
use pyvalue::json_read::{Hooks, loads};
use pyvalue::{PyInt, PyStr};

fn read_json(text: &str) -> Value {
    let mut hooks = Hooks {
        parse_int: Box::new(|t| {
            let (negative, digits) = t.strip_prefix('-').map_or((false, t), |d| (true, d));
            Ok(Value::Int(PyInt::from_decimal(negative, digits).expect("digits")))
        }),
        ..Hooks::default()
    };
    loads(&PyStr::from(text), &mut hooks).expect("dump json")
}

fn key_of(step: &Value) -> Result<&str, usize> {
    match step {
        Value::Str(key) => Ok(key.as_str().expect("utf-8 key")),
        Value::Int(position) => Err(position.decimal_unlimited().parse().expect("index")),
        other => panic!("path step {other:?}"),
    }
}

fn child<'a>(value: &'a mut Value, step: &Value) -> &'a mut Value {
    match (value, key_of(step)) {
        (Value::Object(items), Ok(key)) => {
            &mut items.iter_mut().find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key))).expect("key").1
        }
        (Value::Array(items), Err(position)) => &mut items[position],
        _ => panic!("path does not match the document"),
    }
}

/// `apply(doc, op)` of the dump tool: Python dict and list assignment.
fn apply(mut doc: Value, op: &Value) -> Value {
    let Value::Array(op) = op else { panic!("op") };
    let (Value::Array(path), Value::Str(kind)) = (&op[0], &op[1]) else { panic!("op shape") };
    let value = op.get(2).cloned();
    let Some((last, parents)) = path.split_last() else { return value.expect("root value") };
    let parent = parents.iter().fold(&mut doc, |node, step| child(node, step));
    match (parent, key_of(last), kind.as_str().expect("kind")) {
        (Value::Array(items), Err(position), "del") => drop(items.remove(position)),
        (Value::Array(items), Err(position), "add") => items.insert(position, value.expect("value")),
        (Value::Array(items), Err(position), _) => items[position] = value.expect("value"),
        (Value::Object(items), Ok(key), "del") => {
            items.retain(|(k, _)| !matches!(k, Key::Str(s) if s.as_str() == Some(key)));
        }
        (Value::Object(items), Ok(key), _) => {
            let value = value.expect("value");
            match items.iter_mut().find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key))) {
                Some(slot) => slot.1 = value,
                None => items.push((Key::Str(PyStr::from(key)), value)),
            }
        }
        _ => panic!("op does not match the document"),
    }
    doc
}

fn fnv(data: &[u8]) -> String {
    let hash = data.iter().fold(0xCBF2_9CE4_8422_2325_u64, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01B3));
    format!("={}:{hash:016x}", data.len())
}

/// The recorded documents say `unspecified` of None in every order; today each says `last`.
const RECORDED: &str = r#""nulls":"unspecified""#;
const PLACED: &str = r#""nulls":"last""#;

fn replaced(data: &[u8], from: &str, to: &str) -> Vec<u8> {
    std::str::from_utf8(data).map_or_else(|_| data.to_vec(), |text| text.replace(from, to).into_bytes())
}

fn placed(value: &mut Value) {
    match value {
        Value::Array(items) => items.iter_mut().for_each(placed),
        Value::Object(items) => {
            for (key, value) in items {
                let nulls = matches!(key, Key::Str(k) if k.as_str() == Some("nulls"));
                if nulls && *value == Value::Str(PyStr::from("unspecified")) {
                    *value = Value::Str(PyStr::from("last"));
                }
                placed(value);
            }
        }
        _ => {}
    }
}

fn outcome(result: Checked<Vec<u8>>) -> String {
    match result {
        Ok(bytes) => fnv(&replaced(&bytes, PLACED, RECORDED)),
        Err(error) => format!("!{}", error.category),
    }
}

fn limits(text: &str) -> DocumentLimits {
    if text == "-" {
        return DocumentLimits::default();
    }
    let v: Vec<usize> = text.split(',').map(|n| n.parse().expect("limit")).collect();
    DocumentLimits {
        bytes: v[0],
        depth: v[1],
        values: v[2],
        records: v[3],
        references: v[4],
        text: v[5],
        total_text: v[6],
        fields: v[7],
    }
}

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("hex")).collect()
}

fn run(case: &[&str], seeds: &HashMap<String, Value>) -> String {
    let [_, _, seed, limit, ops, mode, edit, _] = case else { panic!("case fields") };
    let Value::Array(ops) = read_json(ops) else { panic!("ops") };
    let mut doc = ops.iter().fold(seeds[*seed].clone(), apply);
    let limit = limits(limit);
    if *mode == "doc" {
        placed(&mut doc);
        return outcome(encode_document(&doc, limit));
    }
    let mut data = dumps_canonical(&doc).expect("the oracle encoded this document");
    data.push(b'\n');
    if *edit != "-" {
        let Value::Array(edit) = read_json(edit) else { panic!("edit") };
        let number = |v: &Value| -> usize {
            let Value::Int(n) = v else { panic!("edit number") };
            n.decimal_unlimited().parse().expect("edit number")
        };
        let (offset, count) = (number(&edit[0]), number(&edit[1]));
        let Value::Str(insert) = &edit[2] else { panic!("edit insert") };
        let end = (offset + count).min(data.len());
        data.splice(offset..end, unhex(insert.as_str().expect("hex")));
    }
    let data = replaced(&data, RECORDED, PLACED);
    outcome(decode_contract(&data, limit).and_then(|view| reencode_contract(&view, limit)))
}

fn check(path: &PathBuf) {
    let dump = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut seeds = HashMap::new();
    let (mut cases, mut divergent) = (0, Vec::new());
    for line in dump.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        match fields[0] {
            "S" => drop(seeds.insert(fields[1].to_owned(), read_json(fields[2]))),
            "C" => {
                cases += 1;
                let actual = run(&fields, &seeds);
                if actual != fields[7] {
                    divergent.push(format!(
                        "case {} ({} {}): oracle {}, rust {actual}",
                        fields[1], fields[2], fields[5], fields[7]
                    ));
                }
            }
            other => panic!("unknown dump line {other:?}"),
        }
    }
    eprintln!("{}: {cases} cases, {} divergent", path.display(), divergent.len());
    assert!(
        cases > 0 && divergent.is_empty(),
        "{} divergent:\n{}",
        divergent.len(),
        divergent[..divergent.len().min(25)].join("\n")
    );
}

#[test]
fn result_contract_pure_boundary_matches_the_oracle() {
    check(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/result_contract.vectors"));
    if let Some(dir) = std::env::var_os("PIETTO_OBSERVE_FIXTURES") {
        let fuller = PathBuf::from(dir).join("result_contract.vectors");
        if fuller.exists() {
            check(&fuller);
        }
    }
}

/// Each `Int` column of a recorded contract as a column of `name`.
fn renamed(name: &str) -> Checked<Vec<u8>> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/result_contract.vectors");
    let dump = std::fs::read_to_string(path).expect("the vectors");
    let seed = dump.lines().find_map(|line| line.strip_prefix("S\tbase\t")).expect("a seed");
    let mut doc = read_json(&seed.replace(r#"name": "Int""#, &format!(r#"name": "{name}""#)));
    placed(&mut doc);
    encode_document(&doc, DocumentLimits::default())
}

#[test]
fn a_contract_may_name_durations_and_instants() {
    for name in ["Int", "Duration", "Instant"] {
        let data = renamed(name).unwrap_or_else(|error| panic!("{name}: {}", error.category));
        assert!(decode_contract(&data, DocumentLimits::default()).is_ok(), "{name}");
    }
    assert_eq!(renamed("Interval").map_err(|error| error.category), Err("TAG"));
}
