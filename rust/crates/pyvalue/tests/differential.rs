//! A/B differential test against the oracle CPython (`tools/oracle_eval.py`).
//!
//! Every suite's cases and Rust results are pinned by `tests/oracle.sha256`,
//! the digest of the lines last found equal to the oracle's, so every run
//! witnesses parity without an interpreter. Set `PYVALUE_ORACLE_PYTHON` to the
//! oracle (CPython 3.13.13; `oracle_eval.py` refuses any other) to compare
//! field by field: every divergence is written to
//! `$CARGO_TARGET_TMPDIR/divergences-<suite>.txt` and fails the test. Recapture
//! a digest only from such a run that reports 0 divergences.
//! `PYVALUE_CASES_SCALE` multiplies the random case counts (default 1); the
//! digests cover scale 1, so another scale needs the oracle.

#![allow(missing_docs)]

mod support;

use std::fmt::Write as _;
use std::path::PathBuf;
use std::process::Command;

use pyvalue::codec::{self, Errors};
use pyvalue::json::{self, DumpsOptions, Key, Value};
use pyvalue::{PyInt, PyStr, float, repr, unicode};
use support::*;

fn oracle() -> Option<String> {
    let py = std::env::var("PYVALUE_ORACLE_PYTHON").ok().filter(|p| !p.is_empty());
    assert!(py.is_some() || scale() == 1, "PYVALUE_CASES_SCALE needs PYVALUE_ORACLE_PYTHON: the digests cover scale 1");
    py
}

/// Asserts the suite's lines are the ones pinned in `tests/oracle.sha256`
/// (`<sha256>  <suite>`); another scale is witnessed by the oracle alone.
fn pinned(name: &str, lines: &str) {
    if scale() != 1 {
        return;
    }
    let got = pyvalue::hashlib::sha256_hexdigest(lines.as_bytes());
    let want = include_str!("oracle.sha256").lines().find_map(|l| l.strip_suffix(&format!("  {name}")));
    assert_eq!(
        Some(got.as_str()),
        want,
        "{name}: lines sha256 {got} differ from the oracle-validated digest; PYVALUE_ORACLE_PYTHON=<CPython 3.13.13> lists the divergences"
    );
}

/// Runs `f` on a 256 MiB stack: unoptimised builds recurse past the test
/// thread's 2 MiB at `json::MAX_DEPTH`.
fn deep(f: fn()) {
    let thread = std::thread::Builder::new().stack_size(256 << 20).spawn(f).expect("spawn");
    if let Err(panic) = thread.join() {
        std::panic::resume_unwind(panic);
    }
}

fn scale() -> usize {
    std::env::var("PYVALUE_CASES_SCALE").ok().and_then(|s| s.parse().ok()).unwrap_or(1)
}

fn tmp(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name)
}

fn run_oracle(py: &str, args: &[&str]) {
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/tools/oracle_eval.py");
    let status = Command::new(py)
        .arg("-I")
        .arg(script)
        .args(args)
        .env_clear()
        .env("LANG", "C.UTF-8")
        .env("TZ", "UTC")
        .status()
        .expect("spawn the oracle");
    assert!(status.success(), "oracle_eval.py failed: {status}");
}

fn str_of(fields: &[String]) -> String {
    fields.join("\t")
}

fn findall(s: &PyStr, start: fn(u32) -> bool, cont: fn(u32) -> bool) -> Vec<PyStr> {
    let cps: Vec<u32> = s.code_points().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < cps.len() {
        if start(cps[i]) {
            let j = i;
            i += 1;
            while i < cps.len() && cont(cps[i]) {
                i += 1;
            }
            out.push(cps[j..i].iter().copied().collect());
        } else {
            i += 1;
        }
    }
    out
}

fn dumps(v: &Value, ensure_ascii: bool, sort_keys: bool, allow_nan: bool, compact: bool) -> String {
    let opts = DumpsOptions { ensure_ascii, sort_keys, allow_nan, compact };
    res(json::dumps(v, &opts), |s| ok_str(&s))
}

fn eval_float(x: f64) -> Vec<String> {
    let v = Value::Float(x);
    vec![
        ok_text(&float::repr(x)),
        ok_text(&float::hex(x)),
        dumps(&v, true, false, true, false),
        dumps(&v, true, false, false, false),
        res(float::fromhex(&PyStr::from(float::hex(x))), ok_bits),
    ]
}

fn eval_str(s: &PyStr) -> Vec<String> {
    let v = Value::Str(s.clone());
    vec![
        ok_text(&repr::repr_str(s)),
        ok_text(&repr::ascii_str(s)),
        dumps(&v, true, false, true, false),
        dumps(&v, false, false, true, false),
        res(codec::encode_utf8(s, Errors::Strict), |b| ok_bytes(&b)),
        res(codec::encode_utf8(s, Errors::SurrogateEscape), |b| ok_bytes(&b)),
        res(codec::encode_utf8(s, Errors::BackslashReplace), |b| ok_bytes(&b)),
        res(codec::encode_utf8(s, Errors::SurrogatePass), |b| ok_bytes(&b)),
        res(codec::utf16_len(s), |n| format!("={n}")),
        ok_str(&unicode::lower(s)),
        ok_str(&unicode::upper(s)),
        ok_str(&unicode::casefold(s)),
        ok_bool(unicode::is_identifier(s)),
        ok_bool(unicode::str_is_printable(s)),
        ok_bool(unicode::str_is_space(s)),
        ok_list(&unicode::split_whitespace(s)),
        ok_str(&unicode::strip(s)),
        ok_list(&unicode::splitlines(s)),
        ok_list(&findall(s, |c| unicode::is_re_word(c) && !unicode::is_re_digit(c), unicode::is_re_word)),
        ok_list(&findall(s, unicode::is_re_digit, unicode::is_re_digit)),
        ok_list(&findall(s, unicode::is_re_space, unicode::is_re_space)),
    ]
}

fn eval_int(n: &PyInt) -> Vec<String> {
    vec![
        res(n.repr(), |t| ok_text(&t)),
        dumps(&Value::Array(vec![Value::Int(n.clone())]), true, false, true, false),
        dumps(&Value::Object(vec![(Key::Int(n.clone()), Value::Int(PyInt::from(1)))]), true, false, true, false),
    ]
}

fn eval_tree(v: &Value) -> Vec<String> {
    let mut out = Vec::new();
    for a in [true, false] {
        for s in [false, true] {
            for n in [true, false] {
                for c in [false, true] {
                    out.push(dumps(v, a, s, n, c));
                }
            }
        }
    }
    out
}

fn nested(depth: usize, dict: bool) -> Value {
    let mut v = if dict { Value::Object(vec![]) } else { Value::Array(vec![]) };
    for _ in 1..depth {
        v = if dict { Value::Object(vec![(Key::Str(PyStr::from("k")), v)]) } else { Value::Array(vec![v]) };
    }
    v
}

struct Suite {
    lines: String,
    expected: Vec<Vec<String>>,
}

impl Suite {
    fn new() -> Self {
        Self { lines: String::new(), expected: Vec::new() }
    }
    fn add(&mut self, tag: &str, payload: &str, rust: Vec<String>) {
        let _ = writeln!(self.lines, "{tag} {payload}");
        self.expected.push(rust);
    }
}

/// Check a suite's pinned digest and, given the oracle, run it there; return
/// (cases, fields compared, divergences, unsupported).
fn compare(py: Option<&str>, name: &str, suite: &Suite) -> (usize, usize, usize, usize) {
    let mut lines = suite.lines.clone();
    for rust in &suite.expected {
        let _ = writeln!(lines, "{}", rust.join("\t"));
    }
    let Some(py) = py else {
        pinned(name, &lines);
        return (suite.expected.len(), 0, 0, 0);
    };
    let cases = tmp(&format!("cases-{name}.txt"));
    let out = tmp(&format!("oracle-{name}.txt"));
    std::fs::write(&cases, &suite.lines).unwrap();
    run_oracle(py, &["cases", cases.to_str().unwrap(), out.to_str().unwrap()]);
    let oracle = std::fs::read_to_string(&out).unwrap();
    let inputs: Vec<&str> = suite.lines.lines().collect();
    let (mut fields, mut diverged, mut unsupported) = (0, 0, 0);
    let mut report = String::new();
    let got: Vec<&str> = oracle.lines().collect();
    assert_eq!(got.len(), suite.expected.len(), "{name}: oracle line count");
    for (k, (line, rust)) in got.iter().zip(&suite.expected).enumerate() {
        let py_fields: Vec<&str> = line.split('\t').collect();
        assert_eq!(py_fields.len(), rust.len(), "{name}: field count on case {k}");
        for (f, (p, r)) in py_fields.iter().zip(rust).enumerate() {
            fields += 1;
            if r.starts_with("!KitUnsupported:") {
                unsupported += 1;
            } else if p != r {
                diverged += 1;
                if diverged <= 200 {
                    let _ = writeln!(report, "case {k} field {f}\n  input  {}\n  oracle {p}\n  rust   {r}", inputs[k]);
                }
            }
        }
    }
    std::fs::write(tmp(&format!("divergences-{name}.txt")), &report).unwrap();
    eprintln!(
        "{name}: {} cases, {fields} fields, {diverged} divergent, {unsupported} kit-unsupported; first lines:\n{}",
        suite.expected.len(),
        report.lines().take(12).collect::<Vec<_>>().join("\n")
    );
    if diverged == 0 {
        pinned(name, &lines);
    }
    (suite.expected.len(), fields, diverged, unsupported)
}

fn str_payload(s: &PyStr) -> String {
    hex(s.as_surrogatepass_bytes())
}

#[test]
fn scalars_match_oracle() {
    let py = oracle();
    let mut rng = Rng::new(0x5059_5641_4C55_4531);
    let k = scale();
    let mut suite = Suite::new();
    for x in floats(&mut rng, 200_000 * k) {
        suite.add("F", &format!("{:016x}", x.to_bits()), eval_float(x));
    }
    for s in hex_strings(&mut rng, 60_000 * k) {
        suite.add("X", &str_payload(&s), vec![res(float::fromhex(&s), ok_bits)]);
    }
    for (neg, d) in ints(&mut rng, 3_000 * k) {
        let n = PyInt::from_decimal(neg, &d).unwrap();
        suite.add("I", &format!("{}{d}", if neg { "-" } else { "" }), eval_int(&n));
    }
    let (_, _, diverged, _) = compare(py.as_deref(), "scalars", &suite);
    assert_eq!(diverged, 0, "scalar divergences; see divergences-scalars.txt");
}

#[test]
fn strings_match_oracle() {
    let py = oracle();
    let mut rng = Rng::new(0x5059_5354_5249_4E47);
    let k = scale();
    let mut suite = Suite::new();
    for s in strings(&mut rng, 40_000 * k) {
        suite.add("S", &str_payload(&s), eval_str(&s));
    }
    for b in byte_strings(&mut rng, 20_000 * k) {
        let rust = vec![
            res(codec::decode_utf8(&b, Errors::Strict), |s| ok_str(&s)),
            res(codec::decode_utf8(&b, Errors::SurrogateEscape), |s| ok_str(&s)),
            res(codec::decode_utf8(&b, Errors::SurrogatePass), |s| ok_str(&s)),
        ];
        suite.add("B", &hex(&b), rust);
    }
    let (_, _, diverged, _) = compare(py.as_deref(), "strings", &suite);
    assert_eq!(diverged, 0, "string divergences; see divergences-strings.txt");
}

#[test]
fn json_documents_match_oracle() {
    deep(json_documents_suite);
}

#[test]
fn json_sort_checks_all_keys_before_encoding_values() {
    let doc = Value::Object(vec![(Key::Str(PyStr::from("a")), Value::Float(f64::NAN)), (Key::Null, Value::Null)]);
    let mut opts = DumpsOptions { sort_keys: true, allow_nan: false, ..Default::default() };
    let err = json::dumps(&doc, &opts).unwrap_err();
    assert_eq!(err.kind, pyvalue::PyErrorKind::KitUnsupported);
    assert_eq!(err.message, "sort_keys over a non-str key");
    opts.sort_keys = false;
    assert_eq!(json::dumps(&doc, &opts).unwrap_err().kind, pyvalue::PyErrorKind::ValueError);
}

#[test]
fn json_preserves_lone_surrogates_until_strict_encoding() {
    let value = Value::Str(PyStr::from_code_points([0xE9, 0xD800]).unwrap());
    let opts = DumpsOptions { ensure_ascii: false, ..Default::default() };
    assert_eq!(json::dumps(&value, &opts).unwrap().as_surrogatepass_bytes(), b"\"\xc3\xa9\xed\xa0\x80\"");
    assert_eq!(json::dumps(&value, &DumpsOptions::default()).unwrap(), r#""\u00e9\ud800""#);
    assert_eq!(json::dumps_canonical(&value).unwrap_err().kind, pyvalue::PyErrorKind::UnicodeEncodeError);
    let doc = Value::Array(vec![value, Value::Float(f64::NAN)]);
    assert_eq!(json::dumps_canonical(&doc).unwrap_err().kind, pyvalue::PyErrorKind::ValueError);
}

fn json_documents_suite() {
    let py = oracle();
    let mut rng = Rng::new(0x5059_4A53_4F4E_3133);
    let pool = floats(&mut rng, 2_000);
    let k = scale();
    let mut suite = Suite::new();
    let mut trees: Vec<Value> = (0..4_000 * k)
        .map(|i| {
            let mut budget = 40;
            random_value(&mut rng, &pool, 0, &mut budget, i % 4 != 0)
        })
        .collect();
    for d in [json::MAX_DEPTH, json::MAX_DEPTH + 1] {
        trees.push(nested(d, false));
        trees.push(nested(d, true));
    }
    for v in &trees {
        let mut t = String::new();
        write_tree(v, &mut t);
        suite.add("J", &t, eval_tree(v));
    }
    let (_, _, diverged, _) = compare(py.as_deref(), "json", &suite);
    assert_eq!(diverged, 0, "json divergences; see divergences-json.txt");
}

#[test]
fn unicode_tables_match_oracle() {
    let mapping = |s: PyStr, cp: u32| -> String {
        let cps: Vec<u32> = s.code_points().collect();
        if cps == [cp] { "-".to_owned() } else { cps.iter().map(|c| format!("{c:x}")).collect::<Vec<_>>().join(".") }
    };
    let rust_lines: Vec<String> = (0..0x11_0000u32)
        .map(|cp| {
            let one = PyStr::from_code_points([cp]).unwrap();
            let flags = [
                unicode::is_printable(cp),
                unicode::is_xid_start(cp),
                unicode::is_xid_continue(cp),
                unicode::is_space(cp),
                unicode::is_decimal(cp),
                unicode::is_digit(cp),
                unicode::is_numeric(cp),
                unicode::is_alpha(cp),
                unicode::is_alnum(cp),
                unicode::is_linebreak(cp),
                unicode::is_re_word(cp),
                unicode::is_re_digit(cp),
                unicode::is_re_space(cp),
            ];
            let mask: u32 = flags.iter().enumerate().map(|(k, &f)| u32::from(f) << k).sum();
            format!(
                "{}\t{mask:x}\t{}\t{}\t{}",
                unicode::category(cp),
                mapping(unicode::lower(&one), cp),
                mapping(unicode::upper(&one), cp),
                mapping(unicode::casefold(&one), cp)
            )
        })
        .collect();
    if let Some(py) = oracle() {
        let out = tmp("oracle-unicode.txt");
        run_oracle(&py, &["unicode", out.to_str().unwrap()]);
        let text = std::fs::read_to_string(&out).unwrap();
        let mut diverged = 0;
        let mut report = String::new();
        for (cp, (line, rust)) in (0u32..).zip(text.lines().zip(&rust_lines)) {
            if rust != line {
                diverged += 1;
                if diverged <= 200 {
                    let _ = writeln!(report, "U+{cp:04X}\n  oracle {line}\n  rust   {rust}");
                }
            }
        }
        std::fs::write(tmp("divergences-unicode.txt"), &report).unwrap();
        eprintln!(
            "unicode: {} code points, {diverged} divergent\n{}",
            text.lines().count(),
            report.lines().take(12).collect::<Vec<_>>().join("\n")
        );
        assert_eq!(text.lines().count(), 0x110000);
        assert_eq!(diverged, 0, "unicode divergences; see divergences-unicode.txt");
    }
    pinned("unicode", &(rust_lines.join("\n") + "\n"));
}

fn eval_decimal(d: &pyvalue::decimal::PyDecimal) -> Vec<String> {
    let tup = |d: &pyvalue::decimal::PyDecimal| {
        let (s, digits, e) = d.as_tuple();
        format!("{s}:{}:{e}", digits.iter().map(u8::to_string).collect::<String>())
    };
    vec![
        ok_text(&d.format_f()),
        ok_text(&d.to_sci_string()),
        ok_text(&tup(d)),
        res(d.normalize(66), |n| ok_text(&format!("{} {}", n.format_f(), tup(&n)))),
        ok_bits(d.to_f64()),
    ]
}

#[test]
fn decimals_match_oracle() {
    use pyvalue::decimal::PyDecimal;
    let py = oracle();
    let mut rng = Rng::new(0x5059_4445_4349_4D41);
    let mut suite = Suite::new();
    for (neg, digits, exp) in decimal_tuples(&mut rng, 30_000 * scale()) {
        let d = PyDecimal::from_tuple(neg, &digits, exp).unwrap();
        suite.add("D", &format!("{}:{digits}:{exp}", u8::from(neg)), eval_decimal(&d));
    }
    for text in decimal_literals(&mut rng, 20_000 * scale()) {
        let d = PyDecimal::from_literal(&text).unwrap();
        suite.add("L", &text, eval_decimal(&d));
    }
    let (_, _, diverged, _) = compare(py.as_deref(), "decimals", &suite);
    assert_eq!(diverged, 0, "decimal divergences; see divergences-decimals.txt");
}

fn eval_loads(s: &PyStr) -> Vec<String> {
    use pyvalue::json_read::{HookCost, Hooks, loads};
    let tree = |v: Value| {
        let mut t = String::new();
        write_tree(&v, &mut t);
        ok_text(&t)
    };
    // The oracle passes `object_pairs_hook=Pairs`, a class: a C callable.
    let mut pairs = Hooks {
        object_pairs_hook: Some(Box::new(|p: Vec<(PyStr, Value)>| {
            Ok(Value::Object(p.into_iter().map(|(k, v)| (Key::Str(k), v)).collect()))
        })),
        costs: [HookCost::Free, HookCost::Free, HookCost::CCallable, HookCost::CCallable],
        ..Hooks::default()
    };
    vec![res(loads(s, &mut Hooks::default()), tree), res(loads(s, &mut pairs), tree)]
}

fn nested_text(depth: usize, dict: bool) -> PyStr {
    let (open, leaf, close) = if dict { ("{\"k\":", "1", "}") } else { ("[", "", "]") };
    PyStr::from(format!("{}{leaf}{}", open.repeat(depth), close.repeat(depth)))
}

#[test]
fn json_reads_match_oracle() {
    deep(json_reads_suite);
}

fn json_reads_suite() {
    let py = oracle();
    let mut rng = Rng::new(0x5059_4C4F_4144_5331);
    let pool = floats(&mut rng, 2_000);
    let mut docs = json_documents(&mut rng, &pool, 20_000 * scale());
    for d in [json::MAX_DEPTH - 2, json::MAX_DEPTH - 1, json::MAX_DEPTH, json::MAX_DEPTH + 1] {
        docs.push(nested_text(d, false));
        docs.push(nested_text(d, true));
        let leaf = |t: &str| PyStr::from(format!("{}{t}{}", "[".repeat(d), "]".repeat(d)));
        docs.extend([leaf("NaN"), leaf("1.5"), leaf("7"), leaf("{}")]);
    }
    let mut suite = Suite::new();
    for s in &docs {
        suite.add("R", &str_payload(s), eval_loads(s));
    }
    // the same documents as bytes, with BOMs, broken and encoded-surrogate sequences, and NUL-led (UTF-16/32) input
    let tree = |v: Value| {
        let mut t = String::new();
        write_tree(&v, &mut t);
        ok_text(&t)
    };
    for (k, s) in docs.iter().enumerate().take(5_000 * scale()) {
        let mut b = s.as_surrogatepass_bytes().to_vec();
        match k % 6 {
            0 => b.splice(0..0, [0xEF, 0xBB, 0xBF]).for_each(drop),
            1 => b.splice(0..0, [0xEF, 0xBB, 0xBF, 0xEF, 0xBB, 0xBF]).for_each(drop),
            2 => b.insert(rng.below(b.len() as u64 + 1) as usize, *rng.pick(&[0xFF, 0xC3, 0xED, 0xE0, 0x80])),
            3 => b
                .splice(
                    0..0,
                    rng.pick(&[&[0u8, 0x5B][..], &[0x5B, 0], &[0xFF, 0xFE], &[0x31, 0x20, 0]]).iter().copied(),
                )
                .for_each(drop),
            _ => {}
        }
        suite.add("RB", &hex(&b), vec![res(pyvalue::json_read::loads_bytes(&b, &mut Default::default()), tree)]);
    }
    let (_, _, diverged, _) = compare(py.as_deref(), "loads", &suite);
    assert_eq!(diverged, 0, "json.loads divergences; see divergences-loads.txt");
}

#[test]
fn surrogate_order_is_code_point_order() {
    let a = PyStr::from_code_points([0xD83D, 0xDE00]).unwrap();
    let b = PyStr::from("\u{1F600}");
    assert_ne!(a, b);
    assert!(a < b);
    let last_bmp = PyStr::from("\u{FFFF}");
    assert!(last_bmp < b);
    let _ = str_of(&[]);
}

#[test]
fn sha256_matches_oracle() {
    let py = oracle();
    let mut rng = Rng::new(0x5059_5348_4132_3536);
    let mut suite = Suite::new();
    let mut inputs: Vec<Vec<u8>> = (0..=300).map(|n| (0..n).map(|_| rng.below(256) as u8).collect()).collect();
    inputs.extend((0..2_000 * scale()).map(|_| {
        let n = rng.below(4_000) as usize;
        (0..n).map(|_| rng.below(256) as u8).collect()
    }));
    for b in &inputs {
        suite.add("H", &hex(b), vec![ok_text(&pyvalue::hashlib::sha256_hexdigest(b))]);
    }
    let (_, _, diverged, _) = compare(py.as_deref(), "sha256", &suite);
    assert_eq!(diverged, 0, "sha256 divergences; see divergences-sha256.txt");
}

#[test]
fn int_parse_matches_oracle() {
    let py = oracle();
    let mut rng = Rng::new(0x5059_494E_5450_4152);
    let mut suite = Suite::new();
    for s in int_texts(&mut rng, 30_000 * scale()) {
        let rust = res(PyInt::parse(&s), |n| ok_text(&n.repr().unwrap()));
        suite.add("P", &str_payload(&s), vec![rust]);
    }
    let (_, _, diverged, _) = compare(py.as_deref(), "intparse", &suite);
    assert_eq!(diverged, 0, "int() divergences; see divergences-intparse.txt");
}

#[test]
fn int_formats_match_oracle() {
    let py = oracle();
    let mut rng = Rng::new(0x5059_464F_524D_4154);
    let specs = [
        "06d", "08d", "02x", "04x", "04X", "03o", "02d", "d", "x", "X", "o", "0d", "10d", "1x", "5o", "20X", "000x",
        "005d",
    ];
    let mut suite = Suite::new();
    for k in 0..20_000 * scale() {
        let v: i128 = match k % 4 {
            0 => rng.below(70_000) as i128 - 35_000,
            1 => rng.next_u64() as i64 as i128,
            2 => (i128::from(rng.next_u64()) << 40) * if rng.chance(1, 2) { -1 } else { 1 },
            _ => rng.below(300) as i128,
        };
        let spec = *rng.pick(&specs);
        suite.add("M", &format!("{v} {spec}"), vec![res(pyvalue::format::format_int(v, spec), |t| ok_text(&t))]);
    }
    let (_, _, diverged, _) = compare(py.as_deref(), "intformat", &suite);
    assert_eq!(diverged, 0, "format() divergences; see divergences-intformat.txt");
}

fn obj_tree(o: &pyvalue::repr::Obj) -> Value {
    use pyvalue::repr::Obj;
    let s = |t: &str| Value::Str(PyStr::from(t));
    let arr = Value::Array;
    match o {
        Obj::None => arr(vec![s("N")]),
        Obj::Bool(b) => arr(vec![s("B"), Value::Int(PyInt::from(u8::from(*b)))]),
        Obj::Int(n) => arr(vec![s("I"), s(&n.decimal_unlimited())]),
        Obj::Float(x) => arr(vec![s("F"), s(&format!("{:016x}", x.to_bits()))]),
        // hex of the surrogatepass bytes: json.loads would join an escaped surrogate pair
        Obj::Str(t) => arr(vec![s("S"), s(&str_payload(t))]),
        Obj::Tuple(v) => arr(vec![s("T"), arr(v.iter().map(obj_tree).collect())]),
        Obj::List(v) => arr(vec![s("L"), arr(v.iter().map(obj_tree).collect())]),
        Obj::Dict(p) => arr(vec![s("D"), arr(p.iter().map(|(k, v)| arr(vec![obj_tree(k), obj_tree(v)])).collect())]),
        Obj::Dataclass { name, fields } => {
            arr(vec![s("C"), s(name), arr(fields.iter().map(|(f, v)| arr(vec![s(f), obj_tree(v)])).collect())])
        }
        Obj::Enum { class, name, value } => arr(vec![s("E"), s(class), s(name), obj_tree(value)]),
    }
}

fn random_obj(rng: &mut Rng, pool: &[f64], depth: u32) -> pyvalue::repr::Obj {
    use pyvalue::repr::Obj;
    let children =
        |rng: &mut Rng| -> Vec<Obj> { (0..rng.below(4)).map(|_| random_obj(rng, pool, depth + 1)).collect() };
    if depth >= 3 || rng.chance(1, 2) {
        return match rng.below(6) {
            0 => Obj::None,
            1 => Obj::Bool(rng.chance(1, 2)),
            2 if rng.chance(1, 200) => Obj::Int(PyInt::from_decimal(true, &"3".repeat(4301)).unwrap()),
            2 => Obj::Int(PyInt::from(rng.next_u64() as i64 >> rng.below(64))),
            3 => Obj::Float(*rng.pick(pool)),
            _ => Obj::Str(random_str(rng, 8)),
        };
    }
    match rng.below(5) {
        0 => Obj::Tuple(children(rng)),
        1 => Obj::List(children(rng)),
        2 => {
            let ints = rng.chance(1, 2);
            let pairs = (0..rng.below(4))
                .map(|i| {
                    let key = if ints {
                        Obj::Int(PyInt::from(i as i64 * 7 - 3))
                    } else {
                        let mut k = PyStr::from(i.to_string());
                        k.push_pystr(&random_str(rng, 4));
                        Obj::Str(k)
                    };
                    (key, random_obj(rng, pool, depth + 1))
                })
                .collect();
            Obj::Dict(pairs)
        }
        3 => {
            let names = ["a", "b", "kind", "name_2", "\u{df}", "\u{e9}t\u{e9}"];
            let n = rng.below(names.len() as u64 + 1) as usize;
            let fields = names[..n].iter().map(|f| ((*f).to_owned(), random_obj(rng, pool, depth + 1))).collect();
            Obj::Dataclass { name: (*rng.pick(&["P", "Point", "\u{dc}n\u{ef}", "_X", "a1"])).to_owned(), fields }
        }
        _ => Obj::Enum {
            class: (*rng.pick(&["Kind", "Color", "\u{395}"])).to_owned(),
            name: (*rng.pick(&["A", "RED", "x_1", "\u{3a9}"])).to_owned(),
            value: Box::new(random_obj(rng, pool, 3)),
        },
    }
}

#[test]
fn composite_reprs_match_oracle() {
    let py = oracle();
    let mut rng = Rng::new(0x5059_5245_5052_4F42);
    let pool = floats(&mut rng, 500);
    let mut suite = Suite::new();
    for _ in 0..10_000 * scale() {
        let obj = random_obj(&mut rng, &pool, 0);
        let payload = json::dumps(&obj_tree(&obj), &DumpsOptions { compact: true, ..DumpsOptions::default() }).unwrap();
        let rust = res(pyvalue::repr::repr_obj(&obj), |t| ok_text(&t));
        suite.add("O", payload.as_str().unwrap(), vec![rust]);
    }
    let (_, _, diverged, _) = compare(py.as_deref(), "repr", &suite);
    assert_eq!(diverged, 0, "repr divergences; see divergences-repr.txt");
}

fn decimal_tuple_text(v: &pyvalue::decimal::DecimalValue) -> String {
    use pyvalue::decimal::DecimalValue;
    match v {
        DecimalValue::Finite(d) => {
            let (s, digits, e) = d.as_tuple();
            format!("{s}:{}:{e}", digits.iter().map(u8::to_string).collect::<String>())
        }
        DecimalValue::Infinite { negative } => format!("{}:0:F", u8::from(*negative)),
        DecimalValue::NaN { negative, signaling, payload } => {
            format!("{}:{payload}:{}", u8::from(*negative), if *signaling { "N" } else { "n" })
        }
    }
}

fn eval_decimal_text(s: &PyStr, other: &PyStr, exps: &[i64]) -> Vec<String> {
    use pyvalue::decimal::DecimalValue;
    let shown = |v: &DecimalValue| ok_text(&format!("{} {}", v.to_sci_string(), decimal_tuple_text(v)));
    let parsed = DecimalValue::parse(s);
    let mut out = vec![res(parsed.clone(), |v| shown(&v))];
    for &e in exps {
        out.push(match &parsed {
            Err(error) => err(error),
            Ok(DecimalValue::Finite(d)) => res(d.quantize(e, 66), |q| shown(&DecimalValue::Finite(q))),
            Ok(_) => ok_text("-"),
        });
    }
    out.push(match (parsed, DecimalValue::parse(other)) {
        (Err(error), _) | (_, Err(error)) => err(&error),
        (Ok(DecimalValue::Finite(a)), Ok(DecimalValue::Finite(b))) => ok_text(&(a.num_cmp(&b) as i8).to_string()),
        _ => ok_text("-"),
    });
    out
}

#[test]
fn decimal_texts_match_oracle() {
    let py = oracle();
    let mut rng = Rng::new(0x5059_4445_4354_5854);
    let exps = [0, -2, -5, 2, -64, -65, -66, 999_999, 1_000_000, -1_000_064, -1_000_065, -1_000_000];
    let others = ["0", "-0", "1", "1.0", "-2.50", "1e3", "nan", "0.001", "-1E+70"];
    let mut suite = Suite::new();
    for s in decimal_texts(&mut rng, 30_000 * scale()) {
        let other = if rng.chance(1, 4) { s.clone() } else { PyStr::from(*rng.pick(&others)) };
        let chosen: Vec<i64> =
            (0..3).map(|_| if rng.chance(1, 3) { rng.below(161) as i64 - 80 } else { *rng.pick(&exps) }).collect();
        let list = chosen.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
        let payload = format!("{} {} {list}", str_payload(&s), str_payload(&other));
        suite.add("Q", &payload, eval_decimal_text(&s, &other, &chosen));
    }
    let (_, _, diverged, _) = compare(py.as_deref(), "dectext", &suite);
    assert_eq!(diverged, 0, "Decimal(str) divergences; see divergences-dectext.txt");
}

#[test]
fn isoformat_texts_match_oracle() {
    use pyvalue::datetime::{Date, Datetime, Timespec};
    let py = oracle();
    let mut rng = Rng::new(0x5059_4953_4F46_4D54);
    let mut texts: Vec<PyStr> = [
        "2024-01-01",
        "20240101xx",
        "2024W011xx",
        "2024-W01",
        "2024W01",
        "2024W011",
        "2024-W01-1",
        "2024-W53-1",
        "2020-W53-7",
        "0000-01-01",
        "2024-02-30",
        "2024-13-01",
        "2024-01-01 24:00:00",
        "2024-01-01T1",
        "2024-01-01T",
        "2024-01-01T10:00:00+25:00",
        "2024-01-01T10:00:00-24:00",
        "2024-01-01T10:00:00.1234567Z",
        "2024-01",
        "2024",
        "2024-W01-",
        "9999-W52-7",
        "0001-W01-1",
        "2024-01-01T10:00:00+00:00:00.5",
        "2024-01-01T10Z",
        "2024-01-01T10Z1",
        "2024-01-01T1000",
        "2024-01-01T100000,5",
        "2024-01-01T10:00:00.",
        "2024-01-01T10:00:00-00:00",
        "2024-01-01T10:00\0Z",
        "2024W0110:00",
    ]
    .iter()
    .map(|s| PyStr::from(*s))
    .collect();
    texts.extend(iso_texts(&mut rng, 30_000 * scale()));
    let mut suite = Suite::new();
    for s in &texts {
        let dt = Datetime::fromisoformat(s);
        let rust = vec![
            res(Date::fromisoformat(s), |d| ok_text(&d.isoformat())),
            res(dt.clone(), |d| ok_text(&d.isoformat('T', Timespec::Auto))),
            res(dt, |d| ok_text(&d.isoformat(' ', Timespec::Microseconds))),
        ];
        suite.add("T", &str_payload(s), rust);
    }
    let (_, _, diverged, _) = compare(py.as_deref(), "isoformat", &suite);
    assert_eq!(diverged, 0, "fromisoformat divergences; see divergences-isoformat.txt");
}

#[test]
fn uuid_texts_match_oracle() {
    let py = oracle();
    let mut rng = Rng::new(0x5059_5555_4944_5331);
    let mut texts: Vec<PyStr> = ["+0000000000000000000000000000000", "-0000000000000000000000000000001", "12", ""]
        .iter()
        .map(|s| PyStr::from(*s))
        .collect();
    texts.extend(uuid_texts(&mut rng, 20_000 * scale()));
    let mut suite = Suite::new();
    for s in &texts {
        suite.add("U", &str_payload(s), vec![res(pyvalue::uuid::parse(s), |v| ok_text(&pyvalue::uuid::to_text(v)))]);
    }
    let (_, _, diverged, _) = compare(py.as_deref(), "uuid", &suite);
    assert_eq!(diverged, 0, "UUID divergences; see divergences-uuid.txt");
}

#[test]
fn paths_and_titles_match_oracle() {
    use pyvalue::path::PurePosixPath;
    let py = oracle();
    let mut rng = Rng::new(0x5059_5041_5448_5331);
    let mut texts = path_texts(&mut rng, 20_000 * scale());
    texts.extend(strings(&mut rng, 2_000));
    let mut suite = Suite::new();
    for k in 0..texts.len() {
        let (a, b) = (&texts[k], &texts[(k * 7 + 3) % texts.len()]);
        let (pa, pb) = (PurePosixPath::new(a), PurePosixPath::new(b));
        let title = if a.as_str().is_some_and(str::is_ascii) {
            res(pyvalue::unicode::title_ascii(a), |t| ok_str(&t))
        } else {
            ok_text("-")
        };
        let rust = vec![
            ok_str(&pa.to_pystr()),
            ok_list(&pa.parts()),
            ok_bool(pa.is_absolute()),
            ok_text(&(pa.cmp(&pb) as i8).to_string()),
            ok_text(&(a.cmp(b) as i8).to_string()),
            title,
            ok_str(&pa.join(b).to_pystr()),
            ok_bool(pa.is_relative_to(&pb)),
            pa.relative_to(&pb).map_or_else(|| ok_text("-"), |p| ok_str(&p.to_pystr())),
            uri(pa.as_uri(), &pa.to_pystr(), |c| (0xD800..0xE000).contains(&c) && !(0xDC80..0xDD00).contains(&c)),
        ];
        suite.add("W", &format!("{} {}", str_payload(a), str_payload(b)), rust);
    }
    let (_, _, diverged, _) = compare(py.as_deref(), "paths", &suite);
    assert_eq!(diverged, 0, "path divergences; see divergences-paths.txt");
}

/// `as_uri()` as the oracle reports it: `-` for a relative path or one holding a code point
/// `os.fsencode` treats differently here than on the path's platform.
fn uri(uri: Result<PyStr, pyvalue::PyError>, text: &PyStr, skip: fn(u32) -> bool) -> String {
    match uri {
        Ok(uri) if !text.code_points().any(skip) => ok_str(&uri),
        _ => ok_text("-"),
    }
}

#[test]
fn windows_paths_match_oracle() {
    use pyvalue::path::PureWindowsPath;
    let py = oracle();
    let mut rng = Rng::new(0x5759_4E50_4154_4831);
    let mut texts = path_texts(&mut rng, 20_000 * scale());
    let anchors = [
        "",
        "c:",
        "C:/",
        "c:\\",
        "\\",
        "//",
        "///",
        "//server",
        "//server/",
        "//server/share",
        "//server/share/",
        "\\\\?\\",
        "//?/c:/",
        "//?/UNC/s/h/",
        "//?/unc/s/h",
        "//./pipe/x",
        "//?./a/b",
        "/x/",
        "\u{e9}:",
        "\u{e9}:/",
        "./c:",
        "a:b",
        "\\\\.\\",
        "//a/b/c/d/e",
    ];
    for k in 0..texts.len() {
        let mut text = PyStr::from(anchors[k % anchors.len()]);
        text.push_pystr(&texts[k]);
        texts[k] = text;
    }
    let mut suite = Suite::new();
    for (k, a) in texts.iter().enumerate() {
        let pa = PureWindowsPath::new(a);
        let other = &texts[(k * 7 + 3) % texts.len()];
        // A random path, a parent spelled in upper case, or a segment to join.
        let b = if k % 3 == 1 {
            let text: Vec<u32> = pa.to_pystr().code_points().collect();
            let cuts: Vec<usize> = (0..=text.len()).filter(|&i| i == text.len() || text[i] == 0x5C).collect();
            let cut = cuts[(k / 3) % cuts.len()];
            pyvalue::unicode::upper(&PyStr::from_code_points(text[..cut].iter().copied()).unwrap())
        } else {
            other.clone()
        };
        let pb = PureWindowsPath::new(&b);
        let rust = vec![
            ok_str(&pa.to_pystr()),
            ok_list(&pa.parts()),
            ok_bool(pa.is_absolute()),
            ok_bool(pa == pb),
            ok_text(&(pa.cmp(&pb) as i8).to_string()),
            ok_str(&pa.join(&b).to_pystr()),
            ok_bool(pa.is_relative_to(&pb)),
            pa.relative_to(&pb).map_or_else(|| ok_text("-"), |p| ok_str(&p.to_pystr())),
            uri(pa.as_uri(), &pa.to_pystr(), |c| (0xD800..0xE000).contains(&c)),
            ok_bool(pyvalue::path::ntpath_isabs(a)),
            ok_str(&pyvalue::path::ntpath_normpath(a)),
            ok_str(&pyvalue::path::ntpath_join(a, &b)),
            ok_list(&<[PyStr; 2]>::from(pyvalue::path::ntpath_split(a))),
        ];
        suite.add("WP", &format!("{} {}", str_payload(a), str_payload(&b)), rust);
    }
    let (_, _, diverged, _) = compare(py.as_deref(), "windows-paths", &suite);
    assert_eq!(diverged, 0, "Windows path divergences; see divergences-windows-paths.txt");
}

/// The filesystem codecs (lane fscodec): every byte decoded and every code point below U+0200
/// and in the surrogate range encoded alone, then random runs (CPython's error ranges).
#[test]
fn fs_codecs_match_oracle() {
    use pyvalue::os::FsCodec;
    let py = oracle();
    let mut rng = Rng::new(0x5059_4653_434F_4445);
    let cps: Vec<u32> = (0..0x200).chain(0xD800..0xE000).chain([0x1_0000, 0x1_F600, 0x10_DC80, 0x10_FFFF]).collect();
    let pool = [0x41, 0x7F, 0x80, 0xE9, 0xFF, 0x100, 0xD800, 0xDC00, 0xDC7F, 0xDC80, 0xDCFF, 0xDD00, 0x1_0000];
    let bytes_pool = [0x41, 0x7F, 0x80, 0xA9, 0xC3, 0xED, 0xB2, 0xFF];
    let mut suite = Suite::new();
    for (codec, name) in [(FsCodec::Utf8, "utf-8"), (FsCodec::Ascii, "ascii"), (FsCodec::Latin1, "iso8859-1")] {
        let mut add = |data: &[u8], text: &PyStr| {
            let rust = vec![ok_str(&codec.decode(data)), res(codec.encode(text), |b| ok_bytes(&b))];
            suite.add("FS", &format!("{name} {} {}", hex(data), str_payload(text)), rust);
        };
        for b in 0..=255_u8 {
            add(&[b], &PyStr::new());
        }
        for &cp in &cps {
            add(&[], &PyStr::from_code_points([cp]).unwrap());
        }
        for _ in 0..2_000 * scale() {
            let data: Vec<u8> = (0..rng.below(7)).map(|_| *rng.pick(&bytes_pool)).collect();
            let text = PyStr::from_code_points((0..rng.below(7)).map(|_| *rng.pick(&pool))).unwrap();
            add(&data, &text);
        }
    }
    let (_, _, diverged, _) = compare(py.as_deref(), "fscodec", &suite);
    assert_eq!(diverged, 0, "filesystem codec divergences; see divergences-fscodec.txt");
}
