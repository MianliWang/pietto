//! Reader for the oracle dumps written by `tools/observe/dump_flat.py`.
//!
//! The committed `tests/fixtures/<name>.vectors` holds the frozen Pietto
//! vectors with the oracle's outcomes. Set `PIETTO_OBSERVE_FIXTURES` to a
//! directory holding a fuller dump (frozen vectors plus mutations) to check
//! that too.

#![allow(dead_code, reason = "each test binary uses part of the reader")]

use std::path::PathBuf;

use pyvalue::PyStr;

pub struct RawField {
    pub key: PyStr,
    pub tag: String,
    pub text: Option<PyStr>,
    pub integer: Option<i128>,
    pub boolean: Option<bool>,
}

pub struct RawRecord {
    pub kind: PyStr,
    pub fields: Vec<RawField>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Expected {
    Outcome { status: String, record: Option<usize>, field: Option<usize>, bytes: Option<Vec<u8>> },
    Exception(String),
}

pub struct Case {
    pub id: String,
    pub records: Vec<RawRecord>,
    pub expected: Expected,
}

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("hex")).collect()
}

fn opt<T>(token: &str, parse: impl Fn(&str) -> T) -> Option<T> {
    (token != "-").then(|| parse(token))
}

fn text(token: &str) -> PyStr {
    match token.strip_prefix('~') {
        Some(hex) => PyStr::from_surrogatepass_bytes(&unhex(hex)).expect("generalized UTF-8"),
        None => PyStr::from(token),
    }
}

/// A Python int saturated into `i128`, as the native shell passes it.
fn integer(token: &str) -> i128 {
    token.parse().unwrap_or(if token.starts_with('-') { i128::MIN } else { i128::MAX })
}

pub fn parse(dump: &str) -> Vec<Case> {
    let mut cases: Vec<Case> = Vec::new();
    for line in dump.lines() {
        let tokens: Vec<&str> = line.split('\t').collect();
        match tokens[0] {
            "C" => cases.push(Case {
                id: tokens[1].to_owned(),
                records: Vec::new(),
                expected: Expected::Exception("missing outcome".to_owned()),
            }),
            "R" => {
                let case = cases.last_mut().expect("case");
                case.records.push(RawRecord { kind: text(tokens[1]), fields: Vec::new() });
            }
            "F" => {
                let case = cases.last_mut().expect("case");
                case.records.last_mut().expect("record").fields.push(RawField {
                    key: text(tokens[1]),
                    tag: tokens[2].to_owned(),
                    text: opt(tokens[3], text),
                    integer: opt(tokens[4], integer),
                    boolean: opt(tokens[5], |b| b == "1"),
                });
            }
            "O" => {
                cases.last_mut().expect("case").expected = Expected::Outcome {
                    status: tokens[1].to_owned(),
                    record: opt(tokens[2], |n| n.parse().expect("position")),
                    field: opt(tokens[3], |n| n.parse().expect("position")),
                    bytes: opt(tokens[4], unhex),
                };
            }
            "X" => cases.last_mut().expect("case").expected = Expected::Exception(tokens[1..].join("\t")),
            other => panic!("unknown dump line kind {other:?}"),
        }
    }
    cases
}

/// The committed dump, plus the fuller one when `PIETTO_OBSERVE_FIXTURES` is set.
pub fn dumps(name: &str) -> Vec<(PathBuf, Vec<Case>)> {
    let mut paths =
        vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(format!("{name}.vectors"))];
    if let Some(dir) = std::env::var_os("PIETTO_OBSERVE_FIXTURES") {
        paths.push(PathBuf::from(dir).join(format!("{name}.vectors")));
    }
    paths
        .into_iter()
        .map(|path| {
            let dump = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            let cases = parse(&dump);
            assert!(!cases.is_empty(), "{}: no cases", path.display());
            (path, cases)
        })
        .collect()
}

/// Compare every case and fail with the first divergences.
pub fn check(name: &str, evaluate: impl Fn(&Case) -> Expected) {
    for (path, cases) in dumps(name) {
        let mut divergent = Vec::new();
        for case in &cases {
            let actual = evaluate(case);
            if actual != case.expected {
                divergent.push(format!("{}: oracle {:?}, rust {:?}", case.id, case.expected, actual));
            }
        }
        eprintln!("{}: {} cases, {} divergent", path.display(), cases.len(), divergent.len());
        assert!(
            divergent.is_empty(),
            "{} divergent:\n{}",
            divergent.len(),
            divergent[..divergent.len().min(20)].join("\n")
        );
    }
}

/// One value of a tree dump (`tools/observe/dump_tree.py`), preorder.
pub struct RawNode {
    pub tag: String,
    pub text: Option<PyStr>,
    pub integer: Option<i128>,
    pub boolean: Option<bool>,
    pub enum_type: Option<PyStr>,
    pub enum_value: Option<PyStr>,
    pub record_kind: Option<PyStr>,
    pub items: Vec<RawNode>,
    pub fields: Vec<(PyStr, RawNode)>,
}

pub struct TreeCase {
    pub id: String,
    pub root: Option<RawNode>,
    pub expected: Expected,
}

fn node<'a>(lines: &mut impl Iterator<Item = &'a str>) -> RawNode {
    let line = lines.next().expect("a value line");
    let t: Vec<&str> = line.split('\t').collect();
    assert_eq!(t[0], "V", "{line}");
    let item_count: usize = t[8].parse().expect("item count");
    let field_count: usize = t[9].parse().expect("field count");
    let items = (0..item_count).map(|_| node(lines)).collect();
    let fields = (0..field_count)
        .map(|_| {
            let key = lines.next().expect("a key line");
            let key = text(key.strip_prefix("K\t").expect("K line"));
            (key, node(lines))
        })
        .collect();
    RawNode {
        tag: t[1].to_owned(),
        text: opt(t[2], text),
        integer: opt(t[3], integer),
        boolean: opt(t[4], |b| b == "1"),
        enum_type: opt(t[5], text),
        enum_value: opt(t[6], text),
        record_kind: opt(t[7], text),
        items,
        fields,
    }
}

fn outcome(line: &str) -> Expected {
    let tokens: Vec<&str> = line.split('\t').collect();
    match tokens[0] {
        "O" => Expected::Outcome {
            status: tokens[1].to_owned(),
            record: opt(tokens[2], |n| n.parse().expect("position")),
            field: opt(tokens[3], |n| n.parse().expect("position")),
            bytes: opt(tokens[4], unhex),
        },
        "X" => Expected::Exception(tokens[1..].join("\t")),
        other => panic!("unknown outcome line {other:?}"),
    }
}

pub fn parse_tree(dump: &str) -> Vec<TreeCase> {
    let mut lines = dump.lines();
    let mut cases = Vec::new();
    while let Some(line) = lines.next() {
        let id = line.strip_prefix("C\t").expect("C line").to_owned();
        let root = match lines.next() {
            Some("D\t0") => None,
            Some("D\t1") => Some(node(&mut lines)),
            other => panic!("bad D line {other:?}"),
        };
        cases.push(TreeCase { id, root, expected: outcome(lines.next().expect("outcome")) });
    }
    cases
}

/// [`check`] for tree dumps.
pub fn check_tree(name: &str, evaluate: impl Fn(Option<&RawNode>) -> Expected) {
    let mut paths =
        vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(format!("{name}.vectors"))];
    if let Some(dir) = std::env::var_os("PIETTO_OBSERVE_FIXTURES") {
        paths.push(PathBuf::from(dir).join(format!("{name}.vectors")));
    }
    for path in paths {
        let dump = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let cases = parse_tree(&dump);
        assert!(!cases.is_empty(), "{}: no cases", path.display());
        let divergent: Vec<String> = cases
            .iter()
            .filter_map(|case| {
                let actual = evaluate(case.root.as_ref());
                (actual != case.expected).then(|| format!("{}: oracle {:?}, rust {:?}", case.id, case.expected, actual))
            })
            .collect();
        eprintln!("{}: {} cases, {} divergent", path.display(), cases.len(), divergent.len());
        assert!(
            divergent.is_empty(),
            "{} divergent:\n{}",
            divergent.len(),
            divergent[..divergent.len().min(10)].join("\n")
        );
    }
}
