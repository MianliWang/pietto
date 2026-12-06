//! `semantic.shapes.check_shape_structures`, `semantic.source_connectors.check_table_names` and
//! `identifier_valid` against the oracle, over the corpus ASTs:
//!
//! ```text
//! PIETTO_AST_DUMPS=<dump_ast.py OUT_DIR> PIETTO_SEM3_SHAPES=<tools/sem3/dump_shapes_connectors.py OUT.jsonl> \
//!     cargo test -p pietto-semantic --test shapes_connectors -- --include-ignored
//! ```

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, Script};
use pietto_ast::codec::decode_document;
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};
use pietto_semantic::semantic::shapes::check_shape_structures;
use pietto_semantic::semantic::source_connectors::{check_table_names, identifier_valid};
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};

fn field<'v>(value: &'v Value, name: &str) -> Option<&'v Value> {
    let Value::Object(pairs) = value else {
        panic!("expected an object")
    };
    pairs
        .iter()
        .find(|(key, _)| matches!(key, Key::Str(key) if key.as_str() == Some(name)))
        .map(|p| &p.1)
}

fn text(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::Str(text) => Some(text.as_str().expect("utf-8").to_owned()),
        other => Some(format!("{}", int(other))),
    }
}

fn int(value: &Value) -> i64 {
    match value {
        Value::Int(i) => i.decimal_unlimited().parse().expect("i64"),
        Value::Bool(b) => i64::from(*b),
        _ => panic!("expected an int"),
    }
}

fn items(value: Option<&Value>) -> &[Value] {
    match value {
        Some(Value::Array(items)) => items,
        None => &[],
        _ => panic!("expected a list"),
    }
}

/// `[code, severity, message, path, line, column, end_line, end_column]`, as one line.
fn line_of(d: &Diagnostic) -> String {
    let l = &d.location;
    format!(
        "{}|{}|{}|{:?}|{}|{}|{:?}|{:?}",
        d.code,
        d.severity.value(),
        d.message.as_str().unwrap(),
        l.path,
        l.line,
        l.column,
        l.end_line,
        l.end_column
    )
}

fn oracle_line(v: &Value) -> String {
    let a = items(Some(v));
    let opt_int = |v: &Value| {
        if matches!(v, Value::Null) {
            None
        } else {
            Some(int(v))
        }
    };
    format!(
        "{}|{}|{}|{:?}|{}|{}|{:?}|{:?}",
        text(&a[0]).unwrap(),
        text(&a[1]).unwrap(),
        text(&a[2]).unwrap(),
        text(&a[3]),
        int(&a[4]),
        int(&a[5]),
        opt_int(&a[6]),
        opt_int(&a[7])
    )
}

fn lines(found: &[Arc<Diagnostic>]) -> Vec<String> {
    found.iter().map(|d| line_of(d)).collect()
}

#[test]
#[ignore = "needs PIETTO_AST_DUMPS and PIETTO_SEM3_SHAPES"]
fn corpus_shapes_and_table_names() {
    let dumps = std::env::var_os("PIETTO_AST_DUMPS").expect("PIETTO_AST_DUMPS");
    let dumps = Path::new(&dumps);
    let oracle = std::fs::read_to_string(
        std::env::var_os("PIETTO_SEM3_SHAPES").expect("PIETTO_SEM3_SHAPES"),
    )
    .expect("oracle");
    let mut expected: BTreeMap<String, Value> = BTreeMap::new();
    let mut identifier_cases = Vec::new();
    for line in oracle.lines() {
        let entry = loads(&PyStr::from(line), &mut Hooks::default()).expect("json");
        if let Some(cases) = field(&entry, "identifier_valid") {
            identifier_cases = items(Some(cases)).to_vec();
        } else {
            expected.insert(text(field(&entry, "dump").unwrap()).unwrap(), entry);
        }
    }
    let empty = Value::Object(Vec::new());
    let index = std::fs::read_to_string(dumps.join("index.jsonl")).expect("index.jsonl");
    let (mut scripts, mut cells, mut failures) = (0, 0, Vec::new());
    for line in index.lines() {
        let entry = loads(&PyStr::from(line), &mut Hooks::default()).expect("json");
        let dump = text(field(&entry, "dump").unwrap()).unwrap();
        let (ast, root): (Ast, _) =
            decode_document(&std::fs::read_to_string(dumps.join(&dump)).expect("dump"))
                .expect("decode");
        let Some(script) = root.and_then(|raw| ast.cast::<Script>(raw)) else {
            continue;
        };
        scripts += 1;
        let want = expected.get(&dump).unwrap_or(&empty);
        let reported: Vec<Arc<Diagnostic>> = items(field(want, "reported"))
            .iter()
            .map(|r| {
                let r = items(Some(r));
                let location = SourceLocation::new(
                    text(&r[0]).map(PyStr::from),
                    int(&r[1]),
                    int(&r[2]),
                    None,
                    None,
                );
                Arc::new(Diagnostic::new(
                    "PIE-X",
                    Severity::Error,
                    "x",
                    Arc::new(location),
                    None,
                ))
            })
            .collect();
        for (name, got) in [
            ("shapes", lines(&check_shape_structures(&ast, script))),
            ("tables", lines(&check_table_names(&ast, script, &[]))),
            (
                "tables_reported",
                lines(&check_table_names(&ast, script, &reported)),
            ),
        ] {
            cells += 1;
            let want: Vec<String> = items(field(want, name)).iter().map(oracle_line).collect();
            if got != want {
                failures.push(format!("{dump} {name}\n  want {want:?}\n  got  {got:?}"));
            }
        }
    }
    let mut identifier_failures = 0;
    for case in &identifier_cases {
        let c = items(Some(case));
        let name = text(&c[0]).unwrap();
        let family = text(&c[1]).unwrap();
        let got = identifier_valid(&name, &family, int(&c[2]) == 1, int(&c[3]) == 1);
        identifier_failures += usize::from(got != (int(&c[4]) == 1));
    }
    eprintln!(
        "{scripts} scripts, {} of {cells} cells equal; identifier_valid {} of {} equal",
        cells - failures.len(),
        identifier_cases.len() - identifier_failures,
        identifier_cases.len()
    );
    assert!(identifier_failures == 0 && !identifier_cases.is_empty());
    assert!(
        failures.is_empty(),
        "{:#?}",
        &failures[..failures.len().min(10)]
    );
}
