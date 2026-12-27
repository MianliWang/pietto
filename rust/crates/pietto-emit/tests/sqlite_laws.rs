//! `_project.project_sqlite_emission`'s pure laws against the oracle: the cases of
//! `tools/emit3/dump_sqlite_laws.py` (oracle 191f0eed): `_fits`, `_domain` and the failure
//! document of `serialize_sqlite_emission`. `PIETTO_SQLITE_LAWS=<file>` runs another dump.
#![allow(clippy::arc_with_non_send_sync)] // plan objects hold non-Sync values; the test is single-threaded

use std::path::PathBuf;
use std::sync::Arc;

use pietto_ast::ast_nodes::Span;
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};
use pietto_emit::_project::project_sql_emission_contract::{
    Blocker, BlockerSubject, InputError, Premise, PremiseScope, canonical_bytes,
};
use pietto_emit::_project::project_sqlite_emission::{_domain, _fits, serialize_sqlite_failure};
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};

fn get<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
    let Value::Object(pairs) = value else {
        panic!("not an object")
    };
    pairs
        .iter()
        .find(|(key, _)| *key == Key::Str(PyStr::from(name)))
        .map(|(_, value)| value)
}

fn arr(value: &Value) -> &[Value] {
    let Value::Array(items) = value else {
        panic!("not an array: {value:?}")
    };
    items
}

fn s(value: &Value) -> Option<String> {
    match value {
        Value::Str(text) => Some(text.as_str().expect("UTF-8").to_owned()),
        Value::Null => None,
        _ => panic!("not a string: {value:?}"),
    }
}

fn int(value: &Value) -> Option<i64> {
    match value {
        Value::Int(found) => Some(found.decimal_unlimited().parse().expect("an i64")),
        Value::Null => None,
        _ => panic!("not an int: {value:?}"),
    }
}

fn parse(text: &str) -> Value {
    loads(&PyStr::from(text), &mut Hooks::default()).expect("JSON")
}

fn span(value: &Value) -> Option<Span> {
    let parts = match value {
        Value::Null => return None,
        found => arr(found),
    };
    let at = |k: usize| u32::try_from(int(&parts[k]).expect("int")).expect("u32");
    Some(Span {
        path: s(&parts[0]).map(|p| Arc::new(p.into())),
        line: at(1),
        column: at(2),
        end_line: at(3),
        end_column: at(4),
        occurrence: 0,
    })
}

fn failure(record: &Value) -> (String, Vec<u8>) {
    let status = s(get(record, "status").expect("status")).expect("status");
    let blockers: Vec<Arc<Blocker>> = arr(get(record, "blockers").expect("blockers"))
        .iter()
        .map(|b| {
            let b = arr(b);
            let subject = match int(&b[2]) {
                None => BlockerSubject::Other,
                Some(position) => BlockerSubject::Premise(Arc::new(Premise {
                    position,
                    key: "client_encoding".into(),
                    scope: PremiseScope::Statement,
                    value: b"\"UTF-8\"".to_vec(),
                })),
            };
            // Not `Blocker::new`: the records pair codes and details at random.
            Arc::new(Blocker {
                code: s(&b[0]).expect("code"),
                detail: s(&b[1]).expect("detail"),
                subject,
                location: span(&b[3]),
                related: arr(&b[4]).iter().map(span).collect(),
                suggestion: None,
            })
        })
        .collect();
    let cli_errors: Vec<Arc<InputError>> = arr(get(record, "cli_errors").expect("cli_errors"))
        .iter()
        .map(|e| {
            let e = arr(e);
            Arc::new(InputError {
                kind: s(&e[0]).expect("kind"),
                message: s(&e[1]).expect("message").into(),
                path: s(&e[2]).map(Into::into),
            })
        })
        .collect();
    let diagnostics: Vec<Arc<Diagnostic>> = arr(get(record, "diagnostics").expect("diagnostics"))
        .iter()
        .map(|d| {
            let d = arr(d);
            let l = arr(&d[3]);
            let severity = match s(&d[1]).as_deref() {
                Some("error") => Severity::Error,
                _ => Severity::Warning,
            };
            Arc::new(Diagnostic::new(
                s(&d[0]).expect("code"),
                severity,
                s(&d[2]).expect("message"),
                Arc::new(SourceLocation::new(
                    s(&l[0]).map(Into::into),
                    int(&l[1]).expect("line"),
                    int(&l[2]).expect("column"),
                    int(&l[3]),
                    int(&l[4]),
                )),
                s(&d[4]).map(Into::into),
            ))
        })
        .collect();
    let found = serialize_sqlite_failure(&status, &diagnostics, false, &blockers, &cli_errors);
    (
        s(get(record, "document").expect("document")).expect("doc"),
        found,
    )
}

#[test]
fn sqlite_laws_match_the_oracle() {
    let path = std::env::var("PIETTO_SQLITE_LAWS").map_or_else(
        |_| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sqlite_laws.jsonl"),
        PathBuf::from,
    );
    let data = std::fs::read_to_string(path).expect("fixture");
    let (mut fits, mut domains, mut failures) = (0, 0, 0);
    for line in data.lines() {
        let record = parse(line);
        if let Some(case) = get(&record, "fits") {
            let case = arr(case);
            let name = s(&case[0]);
            let expected = matches!(case[2], Value::Bool(true));
            assert_eq!(_fits(name.as_deref(), &case[1], None), expected, "{line}");
            fits += 1;
        } else if let Some(case) = get(&record, "domain") {
            let case = arr(case);
            let tag = s(&case[0]).expect("tag");
            let found = _domain(&tag, int(&case[1]).map(i128::from), int(&case[2]));
            // The capture predates civil dates and used the fallback Float
            // domain for Date. Check the explicit calendar domain instead.
            let expected = if tag == "Date" {
                parse(r#"{"kind":"date"}"#)
            } else {
                parse(&s(&case[3]).expect("json"))
            };
            assert_eq!(
                canonical_bytes(&found),
                canonical_bytes(&expected),
                "{line}"
            );
            domains += 1;
        } else {
            let (expected, found) = failure(get(&record, "failure").expect("failure"));
            assert_eq!(
                String::from_utf8(found).expect("UTF-8"),
                super::sqlite_emission::current_suggestions(&expected),
                "{line}"
            );
            failures += 1;
        }
    }
    eprintln!("sqlite_laws: {fits} fits, {domains} domains, {failures} failure documents equal");
    assert!(fits > 0 && domains > 0 && failures > 0);
}
