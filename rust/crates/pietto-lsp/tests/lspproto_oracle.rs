//! Differential test of the `_lsp` protocol layer against `tools/lspproto/dump_lspproto.py`
//! (`LSPPROTO_VECTORS`, or else the subset `tests/fixtures/lspproto.vectors`,
//! `tools/l2tests/pick_subsets.py`): every vector equal.

use std::path::PathBuf;
use std::sync::Arc;

use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};
use pietto_lsp::_lsp::{
    _Lines, _absolute_uri_path, _alert, _ascii_lower, _editor_diagnostic, _end, _lsp_diagnostic, _matches,
    _message_bytes, _position, _read_frames, _replace_lone_surrogates, Inbound, Position, Range, uri_to_posix_path,
    uri_to_windows_path,
};
use pyvalue::PyStr;
use pyvalue::json::{DumpsOptions, Value, dumps};
use pyvalue::json_read::{Hooks, loads};

fn vectors() -> String {
    vectors_at("LSPPROTO_VECTORS", "lspproto.vectors")
}

/// The vectors at `$env`, or else at `tests/fixtures/<default>`.
fn vectors_at(env: &str, default: &str) -> String {
    let path = std::env::var_os(env)
        .map_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(default), PathBuf::from);
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn load(text: &str) -> Value {
    loads(&PyStr::from(text), &mut Hooks::default()).unwrap()
}

fn compact(value: &Value) -> PyStr {
    dumps(value, &DumpsOptions { compact: true, ..DumpsOptions::default() }).unwrap()
}

fn items(value: &Value) -> &[Value] {
    match value {
        Value::Array(items) => items,
        other => panic!("not a list: {other:?}"),
    }
}

fn text(value: &Value) -> &PyStr {
    match value {
        Value::Str(text) => text,
        other => panic!("not a str: {other:?}"),
    }
}

fn int(value: &Value) -> Option<i64> {
    match value {
        Value::Int(number) => Some(number.decimal_unlimited().parse().unwrap()),
        Value::Null => None,
        other => panic!("not an int: {other:?}"),
    }
}

fn hex(text: &str) -> Vec<u8> {
    (0..text.len()).step_by(2).map(|at| u8::from_str_radix(&text[at..at + 2], 16).unwrap()).collect()
}

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn optional_path(value: Option<PyStr>) -> Value {
    value.map_or(Value::Null, Value::Str)
}

fn error_or<T>(result: Result<T, pyvalue::PyError>, ok: impl FnOnce(T) -> Value) -> Value {
    result.map_or_else(|error| Value::Str(PyStr::from(format!("!{}", error.kind.name()))), ok)
}

fn position_value(position: Position) -> Value {
    position.to_value()
}

/// The Rust answer for one vector, as the oracle wrote its own: (actual, expected).
fn check(kind: &str, case: &Value) -> (PyStr, PyStr) {
    let parts: &[Value] = match case {
        Value::Array(parts) => parts,
        _ => &[],
    };
    match kind {
        "frames" => {
            let mut got = Vec::new();
            _read_frames(&hex(text(&parts[0]).as_str().unwrap())[..], |item| {
                got.push(Value::Str(match item {
                    Inbound::Message(message) => compact(&pietto_lsp::_lsp::_object(vec![("message", message)])),
                    Inbound::Eof => PyStr::from("EOF"),
                    Inbound::FramingError => PyStr::from("FRAMING_ERROR"),
                    Inbound::InvalidJson => PyStr::from("INVALID_JSON"),
                }));
            });
            (compact(&Value::Array(got)), compact(&parts[1]))
        }
        "send" => {
            let Value::Object(fields) = case else { panic!("send case") };
            let input = load(text(&fields[0].1).as_str().unwrap());
            let bytes =
                _message_bytes(&input).map_or_else(|error| format!("!{}", error.kind.name()), |bytes| to_hex(&bytes));
            (PyStr::from(bytes), text(&fields[1].1).clone())
        }
        "lines" => {
            let Value::Object(fields) = case else { panic!("lines case") };
            let source = match &fields[0].1 {
                Value::Null => None,
                other => Some(text(other).clone()),
            };
            let open_buffer = matches!(fields[1].1, Value::Bool(true));
            let table = _Lines::new(source.as_ref(), open_buffer);
            let got: Vec<Value> = items(&fields[2].1)
                .iter()
                .map(|result| {
                    let spec = items(&items(result)[0]);
                    let location = SourceLocation {
                        path: None,
                        line: int(&spec[0]).unwrap(),
                        column: int(&spec[1]).unwrap(),
                        end_line: int(&spec[2]),
                        end_column: int(&spec[3]),
                    };
                    Value::Array(vec![
                        items(result)[0].clone(),
                        error_or(table.range(&location), |range| range.to_value()),
                    ])
                })
                .collect();
            (compact(&Value::Array(got)), compact(&fields[2].1))
        }
        "end" => (compact(&error_or(_end(text(&parts[0])), position_value)), compact(&parts[1])),
        "surrogates" => (_replace_lone_surrogates(text(&parts[0])), text(&parts[1]).clone()),
        "uris" => {
            let uri = text(&parts[0]);
            let got = Value::Array(vec![
                parts[0].clone(),
                optional_path(uri_to_posix_path(uri).map(|path| path.to_pystr())),
                optional_path(_absolute_uri_path(uri).map(|path| path.to_pystr())),
            ]);
            (compact(&got), compact(case))
        }
        "uris_windows" => {
            let path = uri_to_windows_path(text(&parts[0]));
            let got = Value::Array(vec![
                parts[0].clone(),
                optional_path(path.as_ref().map(pyvalue::path::PureWindowsPath::to_pystr)),
                path.map_or(Value::Null, |path| Value::Bool(path.is_absolute())),
            ]);
            (compact(&got), compact(case))
        }
        "matches" => {
            let got = _matches(&_ascii_lower(text(&parts[0])), text(&parts[1]));
            (PyStr::from(got.to_string()), PyStr::from((parts[2] == Value::Bool(true)).to_string()))
        }
        "position" => {
            let got = _position(&load(text(&parts[0]).as_str().unwrap())).map_or(Value::Null, |p| {
                Value::Str(PyStr::from(format!("{{'line': {}, 'character': {}}}", p.line, p.character)))
            });
            // Rust saturates a position past i64 (any text's positions compare the same).
            let expected = compact(&parts[1]).as_str().unwrap().replace(&"9".repeat(30), &i64::MAX.to_string());
            (compact(&got), PyStr::from(expected))
        }
        "alerts" if parts.len() == 3 => {
            let names: Vec<PyStr> = items(&parts[1]).iter().map(|name| text(name).clone()).collect();
            let template = text(&parts[0]).as_str().unwrap();
            (compact(&_alert(template, &names)), compact(&parts[2]))
        }
        "alerts" => (compact(&_editor_diagnostic(text(&parts[0]).clone())), compact(&parts[1])),
        "lsp_diag" => {
            let spec = items(&parts[0]);
            let diagnostic = Diagnostic {
                code: text(&spec[0]).as_str().unwrap().to_owned(),
                severity: if text(&spec[1]).as_str() == Some("error") { Severity::Error } else { Severity::Warning },
                message: text(&spec[2]).clone(),
                location: Arc::new(SourceLocation { path: None, line: 1, column: 1, end_line: None, end_column: None }),
                suggestion: match &spec[3] {
                    Value::Null => None,
                    other => Some(text(other).clone()),
                },
                fixes: Vec::new(),
                related: Vec::new(),
            };
            let range = Range { start: Position { line: 0, character: 1 }, end: Position { line: 2, character: 3 } };
            let related = match &spec[4] {
                Value::Null => Vec::new(),
                other => items(other).to_vec(),
            };
            (compact(&_lsp_diagnostic(&diagnostic, &range, &related)), compact(&parts[1]))
        }
        other => panic!("unknown vector kind {other}"),
    }
}

#[test]
#[cfg_attr(windows, ignore = "a POSIX-recorded oracle: Windows spells these paths with \\")]
fn every_vector_equals_the_oracle() {
    every_vector_equals(&vectors());
}

/// `uri_to_path(uri, windows=True)` from `tools/lspproto/dump_uri_windows.py`.
#[test]
fn windows_uris_equal_the_oracle() {
    every_vector_equals(&vectors_at("WINPORT_URI_VECTORS", "uris_windows.vectors"));
}

fn every_vector_equals(vectors: &str) {
    let (mut total, mut failed) = (0, Vec::new());
    for line in vectors.lines().filter(|line| !line.starts_with('#')) {
        let (kind, rest) = line.split_once(' ').unwrap();
        let (actual, expected) = check(kind, &load(rest));
        total += 1;
        if actual != expected {
            failed.push(format!(
                "{kind}: {}\n  rust:   {actual:?}\n  oracle: {expected:?}",
                &rest[..rest.len().min(300)]
            ));
        }
    }
    eprintln!("lspproto oracle: {}/{total} vectors equal", total - failed.len());
    assert!(total > 0, "no vectors");
    assert!(failed.is_empty(), "{} of {total} differ:\n{}", failed.len(), failed[..failed.len().min(20)].join("\n"));
}
