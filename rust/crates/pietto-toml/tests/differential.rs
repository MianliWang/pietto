//! Differential test of `load_toml_text` against the oracle's dump
//! (`tools/toml/dump_toml.py`): each text's outcome with the frames it needs,
//! and `RecursionError` with one frame fewer.
//!
//! The committed `tests/fixtures/toml.vectors` is the frozen corpus; set
//! `PIETTO_TOML_VECTORS` to a fuller dump to check that too.

use std::fmt::Write as _;

use pietto_toml::_project::toml_text::{Error, load_toml_text};
use pietto_toml::tomllib::cached_tz_cache_clear;
use pietto_toml::value::Value;
use pyvalue::PyStr;
use pyvalue::json::{self, DumpsOptions};
use pyvalue::json_read::{Hooks, loads};

fn json_str(s: &str) -> String {
    let dumped = json::dumps(&json::Value::Str(PyStr::from(s)), &DumpsOptions::default()).unwrap();
    dumped.as_str().unwrap().to_owned()
}

fn render(value: &Value, out: &mut String) {
    match value {
        Value::Str(s) => out.push_str(&json_str(s)),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Int(i) => write!(out, "i{}", i.hex()).unwrap(),
        Value::Float(f) => write!(out, "f{:016x}", f.to_bits()).unwrap(),
        Value::Date(d) => write!(out, "d{:04}-{:02}-{:02}", d.year, d.month, d.day).unwrap(),
        Value::Time(t) => {
            write!(
                out,
                "t{:02}:{:02}:{:02}.{:06}",
                t.hour, t.minute, t.second, t.microsecond
            )
            .unwrap();
        }
        Value::Datetime(dt) => {
            let (d, t) = (dt.date, dt.time);
            write!(
                out,
                "T{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:06}@",
                d.year, d.month, d.day, t.hour, t.minute, t.second, t.microsecond
            )
            .unwrap();
            match dt.offset_minutes {
                Some(minutes) => write!(out, "{minutes}").unwrap(),
                None => out.push('n'),
            }
        }
        Value::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                render(item, out);
            }
            out.push(']');
        }
        Value::Table(table) => {
            out.push('{');
            for (i, (key, item)) in table.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&json_str(key));
                out.push(':');
                render(item, out);
            }
            out.push('}');
        }
    }
}

fn outcome(text: &str, frames: u32) -> String {
    cached_tz_cache_clear();
    match load_toml_text(text, frames) {
        Ok(table) => {
            let mut out = "ok ".to_owned();
            render(&Value::Table(table), &mut out);
            out
        }
        Err(Error::TomlText(message)) => format!("text {}", json_str(&message)),
        Err(Error::Recursion) => "rec".to_owned(),
    }
}

/// Check one dump; returns (cases, failures as text).
fn check(vectors: &str) -> (usize, Vec<String>) {
    let mut failures = Vec::new();
    let mut cases = 0;
    for line in vectors.lines() {
        cases += 1;
        let Ok(json::Value::Array(fields)) = loads(&PyStr::from(line), &mut Hooks::default())
        else {
            panic!("bad vector line {line:?}");
        };
        let [json::Value::Str(text), needed, json::Value::Str(expected)] = &fields[..] else {
            panic!("bad vector fields {line:?}");
        };
        let (text, expected) = (text.as_str().unwrap(), expected.as_str().unwrap());
        let mut fail = |what: String| failures.push(format!("{what}\n  text {text:?}"));
        match needed {
            json::Value::Int(n) => {
                let n: u32 = n.repr().unwrap().parse().unwrap();
                let got = outcome(text, n);
                if got != expected {
                    fail(format!("with {n} frames: got {got}\n  want {expected}"));
                }
                let short = outcome(text, n - 1);
                if short != "rec" {
                    fail(format!("with {} frames: got {short}, want rec", n - 1));
                }
            }
            json::Value::Str(over) => {
                let top: u32 = over
                    .as_str()
                    .unwrap()
                    .trim_start_matches('>')
                    .parse()
                    .unwrap();
                let got = outcome(text, top);
                if got != "rec" || expected != "rec" {
                    fail(format!("with {top} frames: got {got}, want rec"));
                }
            }
            other => panic!("bad needed {other:?}"),
        }
    }
    (cases, failures)
}

#[test]
fn oracle_vectors() {
    // Deep cases recurse about a thousand Rust frames on the parse's own
    // thread: a caller with a Windows main thread's 1 MiB stack must do.
    std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(|| {
            // The oracle dump measures with every NestedDict()/Flags() site
            // already specialized.
            load_toml_text("a = {}", 1000).unwrap();
            let mut paths = vec![
                concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/toml.vectors").to_owned(),
            ];
            paths.extend(std::env::var("PIETTO_TOML_VECTORS").ok());
            for path in paths {
                let vectors = std::fs::read_to_string(&path).unwrap();
                let (cases, failures) = check(&vectors);
                for failure in failures.iter().take(20) {
                    eprintln!("{failure}");
                }
                assert!(
                    failures.is_empty(),
                    "{path}: {} of {cases} checks differ",
                    failures.len()
                );
                eprintln!("{path}: {cases} cases byte-equal");
            }
        })
        .unwrap()
        .join()
        .unwrap();
}
