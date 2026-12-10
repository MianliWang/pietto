//! Replays `tools/argparse/dump_argparse.py` records (CPython 3.13.13 argparse
//! on Pietto's five parsers) on the emulation: every help and usage text at
//! every width, and every argv outcome, byte for byte.
//!
//! The committed fixture always runs; `PIETTO_ARGPARSE_DUMP=<file>` replays a
//! full dump instead, and `PIETTO_ARGPARSE_PYTHON=3.14.5` replays one taken on
//! that interpreter (R-W9-45).

use crate::support;

use pietto_argparse::Version;
use pietto_argparse::argparse::{ArgumentParser, Exit, Namespace, Value};
use pietto_argparse::shutil::py_int;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value as Json};
use pyvalue::json_read::{Hooks, loads};

fn field<'v>(value: &'v Json, name: &str) -> &'v Json {
    let Json::Object(pairs) = value else { panic!("not an object: {value:?}") };
    pairs.iter().find(|(k, _)| *k == Key::Str(PyStr::from(name))).map(|(_, v)| v).unwrap_or_else(|| panic!("no {name}"))
}

fn string(value: &Json) -> PyStr {
    match value {
        Json::Str(s) => s.clone(),
        other => panic!("not a string: {other:?}"),
    }
}

fn int(value: &Json) -> i64 {
    match value {
        Json::Int(i) => i.repr().unwrap().parse().unwrap(),
        other => panic!("not an int: {other:?}"),
    }
}

fn object(pairs: Vec<(&str, Json)>) -> Json {
    Json::Object(pairs.into_iter().map(|(k, v)| (Key::Str(PyStr::from(k)), v)).collect())
}

fn encode(value: &Value) -> Json {
    match value {
        Value::None => Json::Null,
        Value::Bool(b) => Json::Bool(*b),
        Value::Str(s) => object(vec![("s", Json::Str(s.clone()))]),
        Value::List(items) => object(vec![("list", Json::Array(items.iter().map(encode).collect()))]),
        Value::Tuple(items) => object(vec![("tuple", Json::Array(items.iter().map(encode).collect()))]),
    }
}

fn namespace(ns: &Namespace) -> Json {
    Json::Array(ns.0.iter().map(|(k, v)| Json::Array(vec![Json::Str(PyStr::from(k.as_str())), encode(v)])).collect())
}

/// The emulation's outcome in the dump's shape.
fn outcome(parser: &ArgumentParser, known: bool, argv: &[PyStr], columns: i64) -> Json {
    let result = if known {
        parser.parse_known_args(argv, columns).map(|(ns, extras)| (ns, Some(extras)))
    } else {
        parser.parse_args(argv, columns).map(|ns| (ns, None))
    };
    match result {
        Ok((ns, None)) => object(vec![("ns", namespace(&ns))]),
        Ok((ns, Some(extras))) => {
            object(vec![("ns", namespace(&ns)), ("extras", Json::Array(extras.into_iter().map(Json::Str).collect()))])
        }
        Err(Exit::Error { prog, usage, message }) => object(vec![(
            "error",
            object(vec![
                ("prog", Json::Str(PyStr::from(prog))),
                ("usage", Json::Str(PyStr::from(usage))),
                ("message", Json::Str(message)),
            ]),
        )]),
        Err(Exit::Print(text)) => object(vec![
            ("print", Json::Array(vec![Json::Array(vec![Json::Str(PyStr::from(text)), Json::Bool(true)])])),
            ("exit", Json::Int(pyvalue::PyInt::from_decimal(false, "0").unwrap())),
            ("message", Json::Null),
        ]),
    }
}

#[test]
fn replays_the_oracle_dump() {
    let path = std::env::var("PIETTO_ARGPARSE_DUMP")
        .unwrap_or_else(|_| concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/argparse.jsonl").to_owned());
    let data = std::fs::read_to_string(&path).expect("dump");
    let python = std::env::var("PIETTO_ARGPARSE_PYTHON").map_or(Version::ANCHOR, |text| {
        let n: Vec<u8> = text.split('.').map(|part| part.parse().expect("X.Y.Z")).collect();
        Version(n[0], n[1], n[2])
    });
    let parsers: Vec<(&str, (ArgumentParser, bool))> = ["main", "check-json", "emit-json", "project", "project-batch"]
        .into_iter()
        .map(|name| {
            let (mut parser, known) = support::parser_named(name);
            parser.set_python(python);
            (name, (parser, known))
        })
        .collect();
    let (mut help_records, mut parse_records, mut int_records, mut mismatches) = (0, 0, 0, 0);
    let mut by_parser = std::collections::BTreeMap::<String, usize>::new();
    for line in data.lines() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("json");
        if string(field(&record, "t")).as_str() == Some("int") {
            int_records += 1;
            let text = string(field(&record, "s"));
            let want = match field(&record, "v") {
                Json::Null => None,
                value => Some(int(value)),
            };
            if py_int(&text) != want {
                mismatches += 1;
                eprintln!("MISMATCH int({text:?}): got {:?}, want {want:?}", py_int(&text));
            }
            continue;
        }
        let name = string(field(&record, "parser"));
        let (parser, known) = &parsers.iter().find(|(n, _)| Some(*n) == name.as_str()).expect("parser").1;
        let columns = int(field(&record, "cols"));
        let (got, want, what) = if string(field(&record, "t")).as_str() == Some("help") {
            help_records += 1;
            let prog = string(field(&record, "prog"));
            let target = support::by_prog(parser, prog.as_str().unwrap()).expect("prog");
            let got = object(vec![
                ("help", Json::Str(PyStr::from(target.format_help(columns)))),
                ("usage", Json::Str(PyStr::from(target.format_usage(columns)))),
            ]);
            let want =
                object(vec![("help", field(&record, "help").clone()), ("usage", field(&record, "usage").clone())]);
            (got, want, format!("help {prog:?} cols {columns}"))
        } else {
            parse_records += 1;
            let Json::Array(argv) = field(&record, "argv") else { panic!("argv") };
            let argv: Vec<PyStr> = argv.iter().map(string).collect();
            let got = outcome(parser, *known, &argv, columns);
            (got, field(&record, "out").clone(), format!("parse {name:?} {argv:?} cols {columns}"))
        };
        if got != want {
            mismatches += 1;
            *by_parser.entry(name.as_str().unwrap().to_owned()).or_default() += 1;
            if mismatches <= 5 {
                eprintln!("MISMATCH {what}\n  got:  {got:?}\n  want: {want:?}");
            }
        }
    }
    eprintln!(
        "{path}: {help_records} help, {parse_records} parse, {int_records} int records, {mismatches} mismatches {by_parser:?}"
    );
    assert!(help_records > 0 && parse_records > 0 && int_records > 0);
    assert_eq!(mismatches, 0);
}
