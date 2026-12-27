//! The `pietto` binary against the oracle on the harvest inputs of the fix lanes, each set
//! `tests/fixtures/<set>/` with `tests/fixtures/<set>.jsonl` from `tools/<set>/dump_cli.py`
//! over the oracle: one line per run with its argv, exit code, stdout and stderr, all compared
//! byte for byte.
//!
//! - semfix: a builtin `concat` shadowed per module across imports, a project `let:` bound to
//!   `None` passed to a def, and a window count literal above i64.
//! - emitfix: a capture of a JOIN input holding a collected column, a plan blocker's
//!   `selected_plan` reference, and a window distribution Float as a PostgreSQL group key.
//! - rrepair3 (oracle 10d55d6c): a MySQL `date_trunc` of a Timestamp cast to DATETIME(6), and
//!   fmt's gaps inside a line and the blank line under a head comment.
//! - unnestspan (oracle 0.2.3): `check --project` of an Unnest beside QUALIFY or a window (one
//!   PIE-S2807; the project scan once read a span of every node and panicked).
//! - fuzzi64 (oracle 0.2.3): emit-sql and explain of an Int literal of magnitude 2**63 under a
//!   minus sign (i64::MIN), which IR lowering once parsed into i64 and panicked on (fuzzdiff F1).
//!   The files that also negate the minimum now fail semantic analysis before emission.
//! - fuzzf3 (oracle 0.2.3 with the same fix; `oracle_equal` marks the runs 0.2.3 itself gives):
//!   check, explain and emit-sql --project of a relation whose WHERE `in` or `scalar` read names
//!   a relation cycle member report the cycle's PIE-S2302 (and the `scalar` read's PIE-S2348, as
//!   for a read of any failing relation). The semantic fact builder once built that relation
//!   without its input (0.2.3: a ValueError; native: a panic; fuzzdiff2 F3).
//!
//! The fixtures' MySQL texts carry the statement's optimizer hint, added by hand.

use std::path::Path;
use std::process::{Command, Stdio};

use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};

fn field<'v>(value: &'v Value, name: &str) -> &'v Value {
    let Value::Object(pairs) = value else {
        panic!("an object")
    };
    pairs
        .iter()
        .find(|(key, _)| matches!(key, Key::Str(s) if s.as_str() == Some(name)))
        .map_or_else(|| panic!("no field {name}"), |(_, value)| value)
}

fn text(value: &Value) -> String {
    let Value::Str(s) = value else {
        panic!("a str")
    };
    s.as_str().expect("utf-8").to_owned()
}

#[test]
fn semfix_cells_match_the_oracle() {
    replay("semfix", 32);
}

#[test]
fn emitfix_cells_match_the_oracle() {
    replay("emitfix", 4);
}

#[test]
fn rrepair3_cells_match_the_oracle() {
    replay("rrepair3", 6);
}

#[test]
fn unnestspan_cells_match_the_oracle() {
    replay("unnestspan", 4);
}

#[test]
fn fuzzi64_cells_match_the_oracle() {
    replay("fuzzi64", 9);
}

// The two original crash inputs still use the oracle unchanged. Only the
// commands whose second projection is b=-(-9223372036854775808) differ.
fn fuzzi64_refusal(argv: &[String], original: &str) -> Option<(String, String)> {
    const MESSAGE: &str = "Negating -9223372036854775808 exceeds the signed 64-bit Int range.";
    let args: Vec<_> = argv.iter().map(String::as_str).collect();
    let tail = match args.as_slice() {
        ["check" | "explain", "postgres.pietto"]
        | ["emit-sql", "postgres.pietto", "--dialect", "postgres"]
        | ["emit-sql", "mysql.pietto", "--dialect", "mysql"]
        | ["emit-sql", "sqlite.pietto", "--dialect", "sqlite"] => {
            return Some((
                String::new(),
                format!("{}:8:11 PIE-S2364 error: {MESSAGE}\n", args[1]),
            ));
        }
        [
            "emit-sql",
            "postgres.pietto",
            "--dialect",
            "postgres",
            "--format",
            "json",
        ] => r#""cli_errors": [], "artifacts": [], "output": null}"#,
        ["explain", "mysql.pietto", "--format", "json"] => concat!(
            r#""error": {"stage": "semantic", "message": "Semantic Metadata Artifact v1 "#,
            r#"metadata is unavailable because semantic analysis failed."}}"#,
        ),
        _ => return None,
    };
    // Keep the oracle's exact envelope, including the path and dialect.
    let (header, _) = original
        .split_once(r#""diagnostics": []"#)
        .expect("the original successful JSON");
    let header = header.replace(r#""ok": true"#, r#""ok": false"#);
    let diagnostic = format!(
        concat!(
            r#"{{"code": "PIE-S2364", "severity": "error", "message": "{}", "#,
            r#""location": {{"path": "{}", "line": 8, "column": 11, "#,
            r#""end_line": 8, "end_column": 34}}, "suggestion": null}}"#,
        ),
        MESSAGE, args[1]
    );
    Some((
        format!("{header}\"diagnostics\": [{diagnostic}], {tail}\n"),
        String::new(),
    ))
}

#[test]
fn fuzzf3_cells_match_the_fixed_oracle() {
    replay("fuzzf3", 17);
}

fn replay(set: &str, expected_runs: usize) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let home = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{set}-home"));
    std::fs::create_dir_all(&home).expect("a home dir");
    let lines =
        std::fs::read_to_string(root.join(format!("{set}.jsonl"))).expect("the oracle dump");
    let mut failures = Vec::new();
    let mut runs = 0;
    for line in lines.lines().map(crate::with_the_hint_of_today) {
        let entry = loads(&PyStr::from(line.as_str()), &mut Hooks::default()).expect("json");
        let Value::Array(argv) = field(&entry, "argv") else {
            panic!("an argv")
        };
        let argv: Vec<String> = argv.iter().map(text).collect();
        let Value::Int(exit) = field(&entry, "exit") else {
            panic!("an exit code")
        };
        let done = Command::new(env!("CARGO_BIN_EXE_pietto"))
            .args(&argv)
            .current_dir(root.join(set))
            .env_clear()
            .envs([
                ("COLUMNS", "80"),
                ("LANG", "C.UTF-8"),
                ("LC_ALL", "C.UTF-8"),
                ("TZ", "UTC"),
                ("PATH", "/usr/bin:/bin"),
            ])
            .env("HOME", &home)
            .stdin(Stdio::null())
            .output()
            .expect("the pietto binary runs");
        runs += 1;
        let got = (
            done.status.code().map(|code| code.to_string()),
            String::from_utf8_lossy(&done.stdout).into_owned(),
            String::from_utf8_lossy(&done.stderr).into_owned(),
        );
        let mut want = (
            Some(exit.decimal_unlimited()),
            text(field(&entry, "stdout")),
            text(field(&entry, "stderr")),
        );
        if set == "fuzzi64"
            && let Some((stdout, stderr)) = fuzzi64_refusal(&argv, &want.1)
        {
            let source = std::fs::read_to_string(root.join(set).join(&argv[1])).expect("source");
            assert!(
                source
                    .lines()
                    .any(|line| line == "        b=-(-9223372036854775808)")
            );
            if argv[1] == "sqlite.pietto" {
                assert_eq!(want.0.as_deref(), Some("1"));
                assert!(want.1.is_empty() && want.2.starts_with("sqlite.pietto:4:1 PIE-B1000 "));
            } else {
                assert_eq!(want.0.as_deref(), Some("0"));
                assert!(!want.1.is_empty() && want.2.is_empty());
            }
            want = (Some("1".into()), stdout, stderr);
        }
        if got != want {
            failures.push(format!("{argv:?}\n  got  {got:?}\n  want {want:?}"));
        }
    }
    assert_eq!(runs, expected_runs, "every oracle run is replayed");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
