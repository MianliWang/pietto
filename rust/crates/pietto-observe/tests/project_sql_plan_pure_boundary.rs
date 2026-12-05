//! Differential test of `project_sql_plan_pure_boundary` against the oracle
//! dump written by `tools/observe2/dump_plan.py`.
//!
//! The committed `tests/fixtures/plan.vectors` holds a slice of the dump;
//! set `PIETTO_OBSERVE_FIXTURES` to a directory holding a fuller
//! `plan.vectors` to check that too. The dump is read line by line.
//! `plan_deep.vectors` (`tools/observe2/dump_plan_deep.py`) holds
//! shape-preserving patches of base documents, which reach the relationship
//! checks; the test applies each patch and rewrites the JSON as Python does.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

use pietto_observe::_project::project_sql_plan_pure_boundary::{Outcome, parse_project_sql_plan_document};
use pyvalue::PyStr;
use pyvalue::json::{DumpsOptions, Key, Value, dumps};
use pyvalue::json_read::{Hooks, loads};

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("hex")).collect()
}

fn fnv64(bytes: &[u8]) -> String {
    let mut value: u64 = 0xCBF2_9CE4_8422_2325;
    for byte in bytes {
        value = (value ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01B3);
    }
    format!("#{}:{value:016x}", bytes.len())
}

fn outcome_line(outcome: &Outcome, full: bool) -> String {
    let position = |p: Option<usize>| p.map_or("-".to_owned(), |p| p.to_string());
    let bytes = outcome
        .canonical_bytes
        .as_ref()
        .map_or("-".to_owned(), |b| if full { b.iter().map(|byte| format!("{byte:02x}")).collect() } else { fnv64(b) });
    format!(
        "O\t{}\t{}\t{}\t{bytes}",
        outcome.status.value(),
        position(outcome.record_position),
        position(outcome.field_position)
    )
}

struct Tally {
    cases: usize,
    statuses: BTreeMap<String, usize>,
    divergent: Vec<String>,
}

fn load(text: &str) -> Value {
    loads(&PyStr::from(text), &mut Hooks::default()).expect("json")
}

fn index(key: &Value) -> usize {
    match key {
        Value::Int(i) => i.decimal_unlimited().parse().expect("index"),
        _ => panic!("index {key:?}"),
    }
}

fn step<'a>(value: &'a mut Value, key: &Value) -> &'a mut Value {
    match (value, key) {
        (Value::Array(items), _) => &mut items[index(key)],
        (Value::Object(pairs), Value::Str(name)) => {
            &mut pairs.iter_mut().find(|(k, _)| matches!(k, Key::Str(s) if s == name)).expect("key").1
        }
        _ => panic!("path step {key:?}"),
    }
}

/// The patched document's raw bytes, as `dump_plan_deep.py` wrote them.
fn patched(base: &Value, op: &str, path: &str, argument: &str) -> Vec<u8> {
    let mut document = base.clone();
    let Value::Array(path) = load(path) else { panic!("path") };
    let argument = load(argument);
    let (last, parents) = path.split_last().expect("path");
    let mut parent = &mut document;
    for key in parents {
        parent = step(parent, key);
    }
    match (op, parent) {
        ("set", parent) => *step(parent, last) = argument,
        ("del", Value::Array(items)) => {
            items.remove(index(last));
        }
        ("dup", Value::Array(items)) => {
            let copy = items[index(last)].clone();
            items.insert(index(last), copy);
        }
        ("swap", Value::Array(items)) => items.swap(index(last), index(&argument)),
        _ => panic!("patch {op}"),
    }
    let options = DumpsOptions { ensure_ascii: false, sort_keys: false, allow_nan: true, compact: true };
    let mut text = dumps(&document, &options).expect("dumps");
    text.push_str("\n");
    text.as_surrogatepass_bytes().to_vec()
}

fn check(path: &Path) -> Tally {
    let reader = BufReader::new(File::open(path).unwrap_or_else(|e| panic!("{}: {e}", path.display())));
    let mut tally = Tally { cases: 0, statuses: BTreeMap::new(), divergent: Vec::new() };
    let mut id = String::new();
    let mut raw: Vec<u8> = Vec::new();
    let mut base = Value::Null;
    let mut reader = reader;
    let mut buffer: Vec<u8> = Vec::new();
    loop {
        buffer.clear();
        reader.read_until(b'\n', &mut buffer).expect("read");
        // A dump still being written ends in a partial line: stop before it.
        if buffer.pop() != Some(b'\n') {
            break;
        }
        let line = std::str::from_utf8(&buffer).expect("ascii line");
        let (kind, rest) = line.split_once('\t').expect("tab");
        match kind {
            "C" => rest.clone_into(&mut id),
            "I" => raw = unhex(rest),
            "B" => {
                let (_, hex) = rest.split_once('\t').expect("base");
                base = load(std::str::from_utf8(&unhex(hex)).expect("utf-8"));
            }
            "P" => {
                let parts: Vec<&str> = rest.split('\t').collect();
                raw = patched(&base, parts[0], parts[1], parts[2]);
            }
            "O" | "X" => {
                tally.cases += 1;
                let full = !id.contains('m') && !id.contains('k');
                let actual = outcome_line(&parse_project_sql_plan_document(&raw), full);
                let status = actual.split('\t').nth(1).unwrap_or("").to_owned();
                *tally.statuses.entry(status).or_default() += 1;
                if actual != line {
                    let short = |s: &str| s.chars().take(160).collect::<String>();
                    tally.divergent.push(format!("{id}: oracle {:?}, rust {:?}", short(line), short(&actual)));
                }
            }
            other => panic!("unknown dump line kind {other:?}"),
        }
    }
    tally
}

fn run(name: &str) {
    let mut paths = vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)];
    if let Some(dir) = std::env::var_os("PIETTO_OBSERVE_FIXTURES") {
        let fuller = PathBuf::from(dir).join(name);
        if fuller.exists() {
            paths.push(fuller);
        }
    }
    for path in &paths {
        let tally = check(path);
        assert!(tally.cases > 0, "{}: no cases", path.display());
        eprintln!(
            "{}: {} cases, {} divergent, {:?}",
            path.display(),
            tally.cases,
            tally.divergent.len(),
            tally.statuses
        );
        assert!(
            tally.divergent.is_empty(),
            "{}:\n{}",
            path.display(),
            tally.divergent.iter().take(25).cloned().collect::<Vec<_>>().join("\n")
        );
    }
}

#[test]
fn matches_the_oracle_dump() {
    run("plan.vectors");
}

#[test]
fn matches_the_oracle_deep_dump() {
    run("plan_deep.vectors");
}
