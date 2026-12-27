//! `_asof_join` against the oracle's calls recorded while Pietto's asof tests run:
//!
//! ```text
//! PIETTO_ASOF_CALLS=<tools/semantic/dump_asof.py OUT.jsonl> \
//!     cargo test -p pietto-semantic --test integration asof_join:: -- --nocapture
//! ```
//!
//! `lower_latest_rows` compares the rebuilt script's document bytes; `asof_form` its form
//! (nodes as preorder ids of the clause's document) or refusal; the others their values.

use crate::vectors;

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, DottedNameExpr, FieldValue, Id, NodeId, Span};
use pietto_ast::codec::{decode_document, encode_document};
use pietto_semantic::_asof_join::{self as asof, AsofForm};
use pietto_semantic::py::AsofFormOrAsofRefusal;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};

fn get<'v>(value: &'v Value, name: &str) -> &'v Value {
    let Value::Object(pairs) = value else {
        panic!("not an object: {value:?}")
    };
    pairs
        .iter()
        .find(|(key, _)| matches!(key, Key::Str(key) if key.as_str() == Some(name)))
        .map(|(_, value)| value)
        .unwrap_or_else(|| panic!("no key {name:?}"))
}

fn text(value: &Value) -> String {
    match value {
        Value::Str(value) => value.as_str().expect("UTF-8").to_owned(),
        other => panic!("not a str: {other:?}"),
    }
}

fn opt_text(value: &Value) -> Option<String> {
    (!matches!(value, Value::Null)).then(|| text(value))
}

fn items(value: &Value) -> &[Value] {
    match value {
        Value::Array(items) => items,
        other => panic!("not an array: {other:?}"),
    }
}

fn strings(value: &Value) -> Vec<String> {
    items(value).iter().map(text).collect()
}

fn int(value: &Value) -> i64 {
    match value {
        Value::Int(value) => value.decimal_unlimited().parse().expect("an i64"),
        other => panic!("not an int: {other:?}"),
    }
}

/// The encoder's preorder of first visits.
fn preorder(ast: &Ast, root: NodeId) -> Vec<NodeId> {
    let (mut order, mut seen, mut stack) =
        (Vec::new(), HashSet::new(), vec![FieldValue::Node(root)]);
    while let Some(item) = stack.pop() {
        match item {
            FieldValue::Leaf => {}
            FieldValue::Tuple(items) => stack.extend(items.into_iter().rev()),
            FieldValue::Node(raw) => {
                if seen.insert(raw) {
                    order.push(raw);
                    stack.extend(ast.fields(raw).into_iter().rev().map(|(_, value)| value));
                }
            }
        }
    }
    order
}

fn span_text(span: &Span) -> String {
    format!(
        "{:?}:{}:{}:{}:{}:{}",
        span.path
            .as_deref()
            .map(|path| path.as_str().expect("UTF-8")),
        span.line,
        span.column,
        span.end_line,
        span.end_column,
        span.occurrence
    )
}

fn recorded_span(value: &Value) -> String {
    let parts = items(value);
    let path: Option<Arc<str>> = opt_text(&parts[0]).map(Arc::from);
    format!(
        "{path:?}:{}:{}:{}:{}:{}",
        int(&parts[1]),
        int(&parts[2]),
        int(&parts[3]),
        int(&parts[4]),
        int(&parts[5])
    )
}

fn dotted(ast: &mut Ast, parts: &Value) -> Id<DottedNameExpr> {
    ast.push(DottedNameExpr {
        span: Span {
            path: None,
            line: 1,
            column: 1,
            end_line: 1,
            end_column: 1,
            occurrence: 0,
        },
        parts: strings(parts),
    })
}

fn pairs(value: &Value) -> Vec<(String, Vec<String>)> {
    items(value)
        .iter()
        .map(|item| (text(&items(item)[0]), strings(&items(item)[1])))
        .collect()
}

/// `(got, want)` for one recorded call.
fn replay(record: &Value) -> (String, String) {
    let function = text(get(record, "fn"));
    match function.as_str() {
        "lower_latest_rows" => {
            let (mut ast, root) = decode_document(&text(get(record, "in"))).expect("a document");
            let script = ast.cast(root.expect("a script")).expect("a Script");
            let rebuilt = asof::lower_latest_rows(&mut ast, script);
            let got = encode_document(&ast, Some(rebuilt.raw())).expect("encodable");
            (got, text(get(record, "out")))
        }
        "latest_row_ranges" => {
            let (ast, root) = decode_document(&text(get(record, "in"))).expect("a document");
            let script = ast.cast(root.expect("a script")).expect("a Script");
            let got: Vec<String> = asof::latest_row_ranges(&ast, script)
                .into_iter()
                .map(|(path, line, column, end_line, end_column)| {
                    let path = path.as_deref().map(|path| path.as_str().expect("UTF-8"));
                    format!("{path:?}:{line}:{column}:{end_line}:{end_column}")
                })
                .collect();
            let mut want: Vec<String> = items(get(record, "out"))
                .iter()
                .map(|item| {
                    let parts = items(item);
                    let path: Option<Arc<str>> = opt_text(&parts[0]).map(Arc::from);
                    format!(
                        "{path:?}:{}:{}:{}:{}",
                        int(&parts[1]),
                        int(&parts[2]),
                        int(&parts[3]),
                        int(&parts[4])
                    )
                })
                .collect();
            want.sort();
            (got.join("\n"), want.join("\n"))
        }
        "asof_form" => {
            let (ast, root) = decode_document(&text(get(record, "clause"))).expect("a document");
            let root = root.expect("a clause");
            let order = preorder(&ast, root);
            let id = |raw: NodeId| {
                order
                    .iter()
                    .position(|item| *item == raw)
                    .expect("in the document")
            };
            let clause = ast.cast(root).expect("a JoinClause");
            let earlier = strings(get(record, "earlier"));
            let got = match asof::asof_form(&ast, clause, &earlier, &text(get(record, "first"))) {
                AsofFormOrAsofRefusal::AsofForm(form) => {
                    let keys: Vec<String> = form
                        .keys
                        .iter()
                        .map(|(left, right)| format!("{}-{}", id(left.raw()), id(right.raw())))
                        .collect();
                    format!(
                        "form {keys:?} {}-{}",
                        id(form.time.0.raw()),
                        id(form.time.1.raw())
                    )
                }
                AsofFormOrAsofRefusal::AsofRefusal(refusal) => {
                    format!("refusal {} {}", span_text(&refusal.span), refusal.message)
                }
            };
            let out = get(record, "out");
            let want = if let Value::Object(pairs) = out
                && pairs
                    .iter()
                    .any(|(key, _)| matches!(key, Key::Str(key) if key.as_str() == Some("keys")))
            {
                let keys: Vec<String> = items(get(out, "keys"))
                    .iter()
                    .map(|pair| format!("{}-{}", int(&items(pair)[0]), int(&items(pair)[1])))
                    .collect();
                let time = items(get(out, "time"));
                format!("form {keys:?} {}-{}", int(&time[0]), int(&time[1]))
            } else {
                format!(
                    "refusal {} {}",
                    recorded_span(get(out, "span")),
                    text(get(out, "message"))
                )
            };
            (got, want)
        }
        "collects_or_unnests" => {
            let (ast, root) =
                decode_document(&text(get(record, "definition"))).expect("a document");
            let got = asof::collects_or_unnests(&ast, root.expect("a definition"));
            (
                got.to_string(),
                matches!(get(record, "out"), Value::Bool(true)).to_string(),
            )
        }
        "unique_message" => {
            let mut ast = Ast::new();
            let keys = items(get(record, "keys"))
                .iter()
                .map(|pair| {
                    (
                        dotted(&mut ast, &items(pair)[0]),
                        dotted(&mut ast, &items(pair)[1]),
                    )
                })
                .collect();
            let time = items(get(record, "time"));
            let time = (dotted(&mut ast, &time[0]), dotted(&mut ast, &time[1]));
            let form = Arc::new(AsofForm { keys, time });
            let got = asof::unique_key(
                &ast,
                &form,
                &text(get(record, "first")),
                &text(get(record, "target")),
                &text(get(record, "shape")),
                &pairs(get(record, "uniques")),
                &pairs(get(record, "earlier_fields")),
                &strings(get(record, "items")),
            );
            (
                format!("{:?}", got.err()),
                format!("{:?}", opt_text(get(record, "out"))),
            )
        }
        "time_type_message" => {
            let args = items(get(record, "args"));
            let got = asof::time_type_message(
                opt_text(&args[0]).as_deref(),
                opt_text(&args[1]).as_deref(),
            );
            // The recorded messages are older than `Instant`.
            let want = opt_text(get(record, "out")).map(|text| {
                text.replace(
                    "needs Date on both sides or Timestamp on both sides",
                    "needs two values of one type, Date, Timestamp or Instant",
                )
            });
            (format!("{got:?}"), format!("{want:?}"))
        }
        "key_type_message" => {
            let args = items(get(record, "args"));
            let got = asof::key_type_message(opt_text(&args[0]).as_deref());
            (
                format!("{got:?}"),
                format!("{:?}", opt_text(get(record, "out"))),
            )
        }
        other => panic!("unknown function {other}"),
    }
}

#[test]
fn asof_join_calls_match_the_oracle() {
    let calls = vectors::oracle_text("PIETTO_ASOF_CALLS", "asof.jsonl.zst");
    let mut tally: BTreeMap<String, (usize, usize, usize)> = BTreeMap::new();
    let mut failures = Vec::new();
    for line in calls.lines() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("JSON");
        let function = text(get(&record, "fn"));
        let entry = tally.entry(function.clone()).or_default();
        if let Value::Object(pairs) = &record
            && pairs
                .iter()
                .any(|(key, _)| matches!(key, Key::Str(key) if key.as_str() == Some("unencodable")))
        {
            entry.2 += 1;
            continue;
        }
        let (got, want) = replay(&record);
        if got == want {
            entry.0 += 1;
        } else {
            entry.1 += 1;
            if failures.len() < 5 {
                let at = got
                    .bytes()
                    .zip(want.bytes())
                    .position(|(g, w)| g != w)
                    .unwrap_or(0);
                let from = at.saturating_sub(80);
                failures.push(format!(
                    "{function}: at byte {at}\n got  {}\n want {}",
                    got.get(from..(at + 120).min(got.len())).unwrap_or(&got),
                    want.get(from..(at + 120).min(want.len())).unwrap_or(&want)
                ));
            }
        }
    }
    for (function, (equal, divergent, unencodable)) in &tally {
        println!("{function}: {equal} equal, {divergent} divergent, {unencodable} not recorded");
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}
