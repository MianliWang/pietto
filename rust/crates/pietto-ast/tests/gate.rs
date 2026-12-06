//! `unadmitted_syntax_diagnostics` against the oracle, in the three caller
//! modes of `tools/oracle-dumps/dump_gate.py` (`file`, `flat`, `modules`).
//!
//! The hook returns what the oracle recorded (`generators.<mode>`,
//! `now_called`); the gate must then return `gate.<mode>` exactly, order
//! included. `tests/gate-fixtures/` (written by
//! `tools/oracle-dumps/gate_fixtures.py`) holds the shapes the corpus lacks;
//! the whole corpus runs with
//!
//! ```text
//! PIETTO_AST_DUMPS=<dump_ast.py OUT_DIR> PIETTO_GATE_DUMP=<dump_gate.py OUT.jsonl> \
//!     cargo test -p pietto-ast --test gate -- --ignored
//! ```

use std::path::Path;
use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, Id, Script};
use pietto_ast::codec::decode_document;
use pietto_ast::syntax_admission::{SemanticHooks, unadmitted_syntax_diagnostics};
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};
use pyvalue::{PyInt, PyStr};

/// `(mode, explicit_modules, single_file)`.
const MODES: [(&str, bool, bool); 3] = [
    ("file", false, true),
    ("flat", false, false),
    ("modules", true, false),
];

struct Recorded {
    now_called: bool,
    generators: Vec<Arc<Diagnostic>>,
}

impl SemanticHooks for Recorded {
    fn now_called(&self, _: &Ast, _: Id<Script>) -> bool {
        self.now_called
    }

    fn generator_diagnostics(
        &self,
        _: &Ast,
        _: Id<Script>,
        _: bool,
        _: bool,
    ) -> Vec<Arc<Diagnostic>> {
        self.generators.clone()
    }
}

fn field<'v>(value: &'v Value, name: &str) -> Option<&'v Value> {
    let Value::Object(pairs) = value else {
        panic!("expected an object")
    };
    pairs
        .iter()
        .find(|(key, _)| matches!(key, Key::Str(key) if key.as_str() == Some(name)))
        .map(|(_, value)| value)
}

fn text(value: &Value) -> Option<String> {
    match value {
        Value::Str(text) => Some(text.as_str().expect("utf-8").to_owned()),
        Value::Null => None,
        _ => panic!("expected a string or null"),
    }
}

fn py_text(value: &Value) -> Option<PyStr> {
    match value {
        Value::Str(text) => Some(text.clone()),
        Value::Null => None,
        _ => panic!("expected a string or null"),
    }
}

fn int(value: &Value) -> Option<i64> {
    match value {
        Value::Int(value) => Some(value.decimal_unlimited().parse().expect("i64")),
        Value::Null => None,
        _ => panic!("expected an int or null"),
    }
}

fn rows(value: &Value) -> &[Value] {
    let Value::Array(rows) = value else {
        panic!("expected an array")
    };
    rows
}

/// `[code, severity, message, path, line, column, end_line, end_column,
/// suggestion]` as `dump_gate.py` writes it.
fn diagnostic(row: &Value) -> Arc<Diagnostic> {
    let [
        code,
        severity,
        message,
        path,
        line,
        column,
        end_line,
        end_column,
        suggestion,
    ] = rows(row)
    else {
        panic!("expected a nine-item row")
    };
    let severity = match text(severity).as_deref() {
        Some("error") => Severity::Error,
        Some("warning") => Severity::Warning,
        other => panic!("severity {other:?}"),
    };
    Arc::new(Diagnostic::new(
        text(code).expect("code"),
        severity,
        text(message).expect("message"),
        Arc::new(SourceLocation::new(
            py_text(path),
            int(line).expect("line"),
            int(column).expect("column"),
            int(end_line),
            int(end_column),
        )),
        py_text(suggestion),
    ))
}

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

/// Each mode's gate on one source; `Err` names the first mode that differs.
/// `Ok` counts the gate's diagnostics.
fn check(ast: &Ast, script: Id<Script>, entry: &Value) -> Result<usize, String> {
    let now_called = matches!(field(entry, "now_called"), Some(Value::Bool(true)));
    let mut count = 0;
    for (mode, explicit_modules, single_file) in MODES {
        let hooks = Recorded {
            now_called,
            generators: rows(field(entry, &format!("generators.{mode}")).expect("generators"))
                .iter()
                .map(diagnostic)
                .collect(),
        };
        let found: Vec<Value> =
            unadmitted_syntax_diagnostics(ast, script, explicit_modules, single_file, &hooks)
                .iter()
                .map(|item| row(item))
                .collect();
        let expected = rows(field(entry, &format!("gate.{mode}")).expect("gate"));
        if found != expected {
            return Err(format!("{mode}: {found:?}"));
        }
        count += found.len();
    }
    Ok(count)
}

fn load(path: &Path) -> Value {
    let text = std::fs::read_to_string(path).unwrap_or_else(|error| panic!("{path:?}: {error}"));
    loads(&PyStr::from(text.trim_end()), &mut Hooks::default()).expect("json")
}

fn script_of(path: &Path) -> (Ast, Id<Script>) {
    let (ast, root) = decode_document(&std::fs::read_to_string(path).expect("dump"))
        .unwrap_or_else(|error| panic!("{path:?}: {error}"));
    let script = ast.cast::<Script>(root.expect("root")).expect("a Script");
    (ast, script)
}

#[test]
fn fixtures_match_the_oracle() {
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let gate = tests.join("gate-fixtures");
    let mut stems: Vec<String> = std::fs::read_dir(&gate)
        .expect("gate-fixtures")
        .filter_map(|entry| {
            let name = entry
                .expect("entry")
                .file_name()
                .into_string()
                .expect("utf-8");
            name.strip_suffix(".gate.json").map(str::to_owned)
        })
        .collect();
    stems.sort();
    assert_eq!(stems.len(), 6);
    let mut total = 0;
    for stem in stems {
        let dump = if stem == "handmade-script" {
            tests.join("fixtures/handmade-script.ast.json")
        } else {
            gate.join(format!("{stem}.ast.json"))
        };
        let (ast, script) = script_of(&dump);
        total += check(&ast, script, &load(&gate.join(format!("{stem}.gate.json"))))
            .unwrap_or_else(|error| panic!("{stem}: {error}"));
    }
    assert_eq!(total, 201);
}

#[test]
#[ignore = "needs PIETTO_AST_DUMPS and PIETTO_GATE_DUMP"]
fn corpus_gate() {
    let dumps = std::env::var_os("PIETTO_AST_DUMPS").expect("PIETTO_AST_DUMPS");
    let dumps = Path::new(&dumps);
    let oracle =
        std::fs::read_to_string(std::env::var_os("PIETTO_GATE_DUMP").expect("PIETTO_GATE_DUMP"))
            .expect("gate dump");
    let (mut sources, mut diagnostics, mut failures) = (0, 0, Vec::new());
    for line in oracle.lines() {
        let entry = loads(&PyStr::from(line), &mut Hooks::default()).expect("json");
        if field(&entry, "gate.file").is_none() {
            continue;
        }
        let dump = text(field(&entry, "dump").expect("dump")).expect("dump");
        let (ast, script) = script_of(&dumps.join(&dump));
        sources += 1;
        match check(&ast, script, &entry) {
            Ok(count) => diagnostics += count,
            Err(error) => failures.push(format!("{dump}: {error}")),
        }
    }
    println!(
        "{} of {sources} sources agree ({diagnostics} gate diagnostics)",
        sources - failures.len()
    );
    assert!(
        failures.is_empty(),
        "{:#?}",
        &failures[..failures.len().min(5)]
    );
    assert_eq!((sources, diagnostics), (5_636, 4_540));
}
