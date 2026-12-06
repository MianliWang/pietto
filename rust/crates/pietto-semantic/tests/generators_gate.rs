//! `semantic.generators.generator_diagnostics` against the oracle in the
//! three caller modes `tools/oracle-dumps/dump_gate.py` records
//! (`generators.file`, `generators.flat`, `generators.modules`):
//!
//! ```text
//! PIETTO_AST_DUMPS=<dump_ast.py OUT_DIR> PIETTO_GATE_DUMP=<dump_gate.py OUT.jsonl> \
//!     cargo test -p pietto-semantic --test generators_gate -- --ignored --nocapture
//! ```

use std::path::Path;

use pietto_ast::ast_nodes::Script;
use pietto_ast::codec::decode_document;
use pietto_diag::errors::Diagnostic;
use pietto_semantic::semantic::generators::generator_diagnostics;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};
use pyvalue::{PyInt, PyStr};

/// `(mode, single_file, explicit_modules)`.
const MODES: [(&str, bool, bool); 3] = [
    ("file", true, false),
    ("flat", false, false),
    ("modules", false, true),
];

fn field<'v>(value: &'v Value, name: &str) -> Option<&'v Value> {
    let Value::Object(pairs) = value else {
        panic!("expected an object")
    };
    pairs
        .iter()
        .find(|(key, _)| matches!(key, Key::Str(key) if key.as_str() == Some(name)))
        .map(|(_, value)| value)
}

/// A diagnostic as `dump_gate.py` writes it.
fn row(item: &Diagnostic) -> Value {
    let string = |text: &str| Value::Str(PyStr::from(text));
    let optional =
        |value: Option<i64>| value.map_or(Value::Null, |value| Value::Int(PyInt::from(value)));
    Value::Array(vec![
        string(&item.code),
        string(item.severity.value()),
        Value::Str(item.message.clone()),
        item.location.path.clone().map_or(Value::Null, Value::Str),
        Value::Int(PyInt::from(item.location.line)),
        Value::Int(PyInt::from(item.location.column)),
        optional(item.location.end_line),
        optional(item.location.end_column),
        item.suggestion.clone().map_or(Value::Null, Value::Str),
    ])
}

#[test]
#[ignore = "needs PIETTO_AST_DUMPS and PIETTO_GATE_DUMP"]
fn generator_diagnostics_match_the_gate_dump() {
    let dumps = std::env::var_os("PIETTO_AST_DUMPS").expect("PIETTO_AST_DUMPS");
    let oracle =
        std::fs::read_to_string(std::env::var_os("PIETTO_GATE_DUMP").expect("PIETTO_GATE_DUMP"))
            .expect("gate dump");
    let (mut cells, mut nonempty, mut failures) = (0, 0, Vec::new());
    for line in oracle.lines() {
        let entry = loads(&PyStr::from(line), &mut Hooks::default()).expect("json");
        if field(&entry, "generators.file").is_none() {
            continue;
        }
        let Some(Value::Str(dump)) = field(&entry, "dump") else {
            panic!("dump")
        };
        let dump = dump.as_str().expect("utf-8").to_owned();
        let path = Path::new(&dumps).join(&dump);
        let (ast, root) = decode_document(&std::fs::read_to_string(&path).expect("dump"))
            .unwrap_or_else(|error| panic!("{path:?}: {error}"));
        let script = ast.cast::<Script>(root.expect("root")).expect("a Script");
        for (mode, single_file, explicit_modules) in MODES {
            let found: Vec<Value> =
                generator_diagnostics(&ast, script, single_file, explicit_modules)
                    .iter()
                    .map(|item| row(item))
                    .collect();
            let Some(Value::Array(expected)) = field(&entry, &format!("generators.{mode}")) else {
                panic!("generators.{mode}")
            };
            cells += 1;
            if found != *expected {
                failures.push(format!("{dump} {mode}: {found:?}"));
            } else if !found.is_empty() {
                nonempty += 1;
            }
        }
    }
    println!(
        "{} of {cells} source-mode cells agree ({nonempty} non-empty)",
        cells - failures.len()
    );
    assert!(
        failures.is_empty(),
        "{:#?}",
        &failures[..failures.len().min(5)]
    );
    assert_eq!(cells, 16_908);
}
