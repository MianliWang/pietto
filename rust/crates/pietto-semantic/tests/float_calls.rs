//! `constructor_calls.normalize_float_calls` against the oracle's recorded calls over the corpus:
//!
//! ```text
//! PIETTO_FLOAT_CALLS=<tools/semantic/dump_float_calls.py OUT.jsonl> \
//!     cargo test -p pietto-semantic --test float_calls -- --ignored --nocapture
//! ```
//!
//! Each call is replayed on its script document; the normalized script's document bytes and
//! the diagnostics' `repr`s are compared.

use pietto_ast::codec::{decode_document, encode_document};
use pietto_semantic::semantic::constructor_calls::normalize_float_calls;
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

fn items(value: &Value) -> &[Value] {
    match value {
        Value::Array(items) => items,
        other => panic!("not an array: {other:?}"),
    }
}

#[test]
#[ignore = "needs PIETTO_FLOAT_CALLS from tools/semantic/dump_float_calls.py"]
fn normalize_float_calls_match_the_oracle() {
    let path = std::env::var_os("PIETTO_FLOAT_CALLS").expect("PIETTO_FLOAT_CALLS");
    let lines = std::fs::read_to_string(path).expect("calls");
    let (mut equal, mut changed, mut with_diagnostics, mut failures) = (0, 0, 0, Vec::new());
    for line in lines.lines() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("JSON");
        let docs = items(get(&record, "docs"));
        for call in items(get(&record, "calls")) {
            let input = text(
                &docs[usize::try_from(match get(call, "doc") {
                    Value::Int(index) => {
                        index.decimal_unlimited().parse::<i64>().expect("an index")
                    }
                    other => panic!("not an index: {other:?}"),
                })
                .expect("an index")],
            );
            let (mut ast, root) = decode_document(&input).expect("a document");
            let script = ast.cast(root.expect("a script")).expect("a Script");
            let (normalized, diagnostics) = normalize_float_calls(&mut ast, script, None);
            let got = encode_document(&ast, Some(normalized.raw())).expect("encodable");
            let out = get(call, "out");
            let want = text(get(out, "doc"));
            let got_diags: Vec<String> = diagnostics.iter().map(|item| item.repr()).collect();
            let want_diags: Vec<String> = items(get(out, "diags")).iter().map(text).collect();
            if got == want && got_diags == want_diags {
                equal += 1;
                changed += usize::from(want != input);
                with_diagnostics += usize::from(!want_diags.is_empty());
            } else if failures.len() < 5 {
                let at = got
                    .bytes()
                    .zip(want.bytes())
                    .position(|(g, w)| g != w)
                    .unwrap_or(0);
                let from = at.saturating_sub(100);
                failures.push(format!(
                    "{}: at byte {at}\n got  {}\n want {}\n diags {got_diags:?} vs {want_diags:?}",
                    text(get(&record, "source")),
                    got.get(from..(at + 150).min(got.len())).unwrap_or(&got),
                    want.get(from..(at + 150).min(want.len())).unwrap_or(&want)
                ));
            } else {
                failures.push(String::new());
            }
        }
    }
    println!(
        "normalize_float_calls: {equal} equal ({changed} rewritten, {with_diagnostics} with diagnostics), {} differ",
        failures.len()
    );
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}
