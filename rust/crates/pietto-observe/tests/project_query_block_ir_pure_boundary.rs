//! Differential test of `project_query_block_ir_pure_boundary` against the
//! oracle dump written by `tools/observe2/dump_qbir.py`.
//!
//! The committed `tests/fixtures/qbir.vectors` holds a slice of the dump;
//! set `PIETTO_OBSERVE_FIXTURES` to a directory holding a fuller
//! `qbir.vectors` to check that too.

use std::collections::HashMap;
use std::path::PathBuf;

use pietto_observe::_project::project_query_block_ir_pure_boundary::{
    ProjectQueryBlockIRPortableRef as Ref, ProjectQueryBlockIRPortableRefDomain as Domain,
    ProjectQueryBlockIRPureDocument as Document, ProjectQueryBlockIRPureField as Field,
    ProjectQueryBlockIRPureRecord as Record, ProjectQueryBlockIRPureTag as Tag, ProjectQueryBlockIRPureValue as Value,
    ProjectQueryBlockIRRecordKind as Kind, evaluate_project_query_block_ir_document,
};
use pyvalue::PyStr;

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("hex")).collect()
}

fn text(token: &str) -> PyStr {
    PyStr::from_surrogatepass_bytes(&unhex(token)).expect("generalized UTF-8")
}

fn opt<T>(token: &str, parse: impl Fn(&str) -> T) -> Option<T> {
    (token != "-").then(|| parse(token))
}

fn list<T>(token: &str, parse: impl Fn(&str) -> T) -> Vec<T> {
    if token == "-" { Vec::new() } else { token.split(',').map(parse).collect() }
}

fn reference(token: &str) -> Ref {
    let (domain, position) = token.split_once(':').expect("domain:position");
    Ref { domain: Domain::from_value(domain).expect("domain"), position: position.parse().expect("position") }
}

fn field(columns: &[&str]) -> Field {
    Field {
        key: text(columns[0]),
        value: Value {
            tag: Tag::from_value(columns[1]).expect("tag"),
            text: opt(columns[2], text),
            integer: opt(columns[3], |n| n.parse().expect("integer")),
            boolean: opt(columns[4], |b| b == "1"),
            enumeration: opt(columns[5], text),
            r#ref: opt(columns[6], reference),
            refs: list(columns[7], reference),
            texts: list(columns[8], |t| text(&t[1..])),
            integers: list(columns[9], |n| n.parse().expect("integer")),
            enumerations: list(columns[10], |t| text(&t[1..])),
        },
    }
}

fn fnv64(bytes: &[u8]) -> String {
    let mut value: u64 = 0xCBF2_9CE4_8422_2325;
    for byte in bytes {
        value = (value ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01B3);
    }
    format!("#{}:{value:016x}", bytes.len())
}

fn patch(document: &mut Document, tokens: &[&str]) {
    let n = |i: usize| -> usize { tokens[i].parse().expect("position") };
    let records = &mut document.records;
    match tokens[0] {
        "marker" => document.format_marker = text(tokens[1]),
        "drop" => {
            records.remove(n(1));
        }
        "dup" => {
            let copy = records[n(1)].clone();
            records.insert(n(1) + 1, copy);
        }
        "swap" => records.swap(n(1), n(2)),
        "kind" => records[n(1)].kind = Kind::from_value(tokens[2]).expect("kind"),
        "fdrop" => {
            records[n(1)].fields.remove(n(2));
        }
        "fswap" => records[n(1)].fields.swap(n(2), n(3)),
        "fset" => records[n(1)].fields[n(2)] = field(&tokens[3..]),
        other => panic!("unknown patch {other:?}"),
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Expected(String);

fn outcome_line(document: &Document, full: bool) -> Expected {
    let outcome = evaluate_project_query_block_ir_document(document);
    let position = |p: Option<usize>| p.map_or_else(|| "-".to_owned(), |p| p.to_string());
    let bytes = match &outcome.canonical_bytes {
        None => "-".to_owned(),
        Some(bytes) if full => bytes.iter().map(|b| format!("{b:02x}")).collect(),
        Some(bytes) => fnv64(bytes),
    };
    Expected(format!(
        "O\t{}\t{}\t{}\t{}",
        outcome.status.value(),
        position(outcome.record_position),
        position(outcome.field_position),
        bytes
    ))
}

fn check(path: &PathBuf) -> (usize, usize, Vec<String>) {
    let dump = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut documents: HashMap<String, Document> = HashMap::new();
    let mut building: Option<(String, Document)> = None;
    let mut case: Option<(String, Document, bool)> = None;
    let (mut cases, mut escapes, mut divergent) = (0, 0, Vec::new());
    for line in dump.lines() {
        let tokens: Vec<&str> = line.split('\t').collect();
        match tokens[0] {
            "D" => {
                building = Some((tokens[1].to_owned(), Document { format_marker: PyStr::new(), records: Vec::new() }));
            }
            "M" => building.as_mut().expect("document").1.format_marker = text(tokens[1]),
            "R" => building
                .as_mut()
                .expect("document")
                .1
                .records
                .push(Record { kind: Kind::from_value(tokens[1]).expect("kind"), fields: Vec::new() }),
            "F" => building
                .as_mut()
                .expect("document")
                .1
                .records
                .last_mut()
                .expect("record")
                .fields
                .push(field(&tokens[1..])),
            "C" => {
                if let Some((id, document)) = building.take() {
                    documents.insert(id, document);
                }
                let base = documents.get(tokens[2]).expect("base document").clone();
                case = Some((tokens[1].to_owned(), base, tokens[1] == tokens[2]));
            }
            "P" => patch(&mut case.as_mut().expect("case").1, &tokens[1..]),
            "O" | "X" => {
                let (id, document, full) = case.take().expect("case");
                cases += 1;
                let actual = outcome_line(&document, full);
                // The oracle's `tuple(range(end))` for a header end near
                // 2**63 raises an uncaught MemoryError; see the evaluator.
                if line.starts_with("X\tMemoryError") {
                    escapes += 1;
                    continue;
                }
                if actual.0 != line {
                    let short = |s: &str| s.chars().take(160).collect::<String>();
                    divergent.push(format!("{id}: oracle {:?}, rust {:?}", short(line), short(&actual.0)));
                }
            }
            other => panic!("unknown dump line kind {other:?}"),
        }
    }
    (cases, escapes, divergent)
}

#[test]
fn matches_the_oracle_dump() {
    let mut paths = vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/qbir.vectors")];
    if let Some(dir) = std::env::var_os("PIETTO_OBSERVE_FIXTURES") {
        paths.push(PathBuf::from(dir).join("qbir.vectors"));
    }
    for path in &paths {
        let (cases, escapes, divergent) = check(path);
        assert!(cases > 0, "{}: no cases", path.display());
        eprintln!(
            "{}: {cases} cases, {escapes} oracle MemoryError escapes, {} divergent",
            path.display(),
            divergent.len()
        );
        assert!(
            divergent.is_empty(),
            "{}:\n{}",
            path.display(),
            divergent.iter().take(25).cloned().collect::<Vec<_>>().join("\n")
        );
    }
}
