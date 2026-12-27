//! The `pietto` binary against the oracle (0.2.3) on paths that are not UTF-8 (lane nonutf8,
//! D-L2N-1): `tests/fixtures/nonutf8.jsonl` from `stage2/prep/nonutf8/ab.py --dump` holds the
//! input trees and one run per line, every name, argument and stream decoded with
//! surrogateescape. Each tree is written under the test's temporary directory (the file names
//! hold the byte `\xff` or `\x80`, so no such file is checked in), then each run is compared
//! byte for byte: a file argument (`check`, `explain`, `emit-sql FILE`), a project's listed
//! name (`check --project`, `explain --project`), and the cells of the Python tests
//! `test_a_typed_mysql_projection_chain_reports_as_its_where_twin_in_every_cell` and the three
//! non-UTF-8 functions of `tests/test_cli_project_emit_sql.py`.
//!
//! `tests/fixtures/nonutf8_cells.jsonl` from `stage2/prep/carryfix/cells.py --dump` (lane
//! carryfix) holds w85's cells: each run builds its own fresh tree (files, directories and
//! symlinks), and the tree after the run is compared too, so a write to the wrong file shows.
//! The fixtures' MySQL texts carry the statement's optimizer hint and the collation of a Text
//! comparison, added by hand, and their refused parameter is a `Decimal(40, 31)`, by hand too:
//! MySQL admits the `Date` of the dump now.

#![cfg(unix)]

use std::ffi::OsString;
use std::os::unix::ffi::{OsStrExt as _, OsStringExt as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use pyvalue::PyStr;
use pyvalue::codec::{Errors, encode_utf8};
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};
use pyvalue::os::fsdecode;

fn field<'v>(value: &'v Value, name: &str) -> &'v Value {
    let Value::Object(pairs) = value else {
        panic!("an object")
    };
    pairs
        .iter()
        .find(|(key, _)| matches!(key, Key::Str(s) if s.as_str() == Some(name)))
        .map_or_else(|| panic!("no field {name}"), |(_, value)| value)
}

/// `os.fsencode` of a str field.
fn bytes(value: &Value) -> Vec<u8> {
    let Value::Str(s) = value else {
        panic!("a str")
    };
    encode_utf8(s, Errors::SurrogateEscape).expect("a surrogateescape str")
}

fn os(value: &Value) -> OsString {
    OsString::from_vec(bytes(value))
}

#[test]
fn non_utf8_paths_match_the_oracle() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/nonutf8.jsonl");
    let work = Path::new(env!("CARGO_TARGET_TMPDIR")).join("nonutf8");
    let _ = std::fs::remove_dir_all(&work);
    let lines = std::fs::read_to_string(fixture).expect("the oracle dump");
    let mut lines = lines.lines();
    let head = loads(
        &PyStr::from(lines.next().expect("the trees")),
        &mut Hooks::default(),
    )
    .expect("json");
    let Value::Object(trees) = field(&head, "trees") else {
        panic!("trees")
    };
    for (key, entries) in trees {
        let Key::Str(key) = key else {
            panic!("a tree id")
        };
        let root = work
            .join("in")
            .join(key.as_str().expect("an ASCII tree id"));
        std::fs::create_dir_all(&root).expect("a tree root");
        let Value::Array(entries) = entries else {
            panic!("entries")
        };
        for entry in entries {
            let Value::Array(pair) = entry else {
                panic!("a pair")
            };
            let path = root.join(os(&pair[0]));
            let made = match &pair[1] {
                Value::Null => std::fs::create_dir_all(&path),
                text => std::fs::write(&path, bytes(text)),
            };
            if made.is_err() {
                // As the Python tests skip: this file system refuses a name that is not UTF-8.
                eprintln!("skipped: {} cannot be created", path.display());
                return;
            }
        }
    }
    let home = work.join("home");
    let mut failures = Vec::new();
    let mut runs = 0;
    for line in lines.map(crate::with_the_hint_of_today) {
        let entry = loads(&PyStr::from(line.as_str()), &mut Hooks::default()).expect("json");
        let Value::Array(argv) = field(&entry, "argv") else {
            panic!("an argv")
        };
        let Value::Int(exit) = field(&entry, "exit") else {
            panic!("an exit code")
        };
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).expect("an empty home");
        let tree = field(&entry, "tree");
        let done = Command::new(env!("CARGO_BIN_EXE_pietto"))
            .args(argv.iter().map(os))
            .current_dir(work.join("in").join(os(tree)))
            .env_clear()
            .envs([
                ("COLUMNS", "80"),
                ("LANG", "C.UTF-8"),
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
            done.stdout,
            done.stderr,
        );
        let want = (
            Some(exit.decimal_unlimited()),
            bytes(field(&entry, "stdout")),
            bytes(field(&entry, "stderr")),
        );
        if got != want {
            failures.push(format!(
                "{:?}\n  got  {:?} {:?} {:?}\n  want {:?} {:?} {:?}",
                field(&entry, "case"),
                got.0,
                String::from_utf8_lossy(&got.1),
                String::from_utf8_lossy(&got.2),
                want.0,
                String::from_utf8_lossy(&want.1),
                String::from_utf8_lossy(&want.2),
            ));
        }
    }
    assert_eq!(runs, 131, "every oracle run is replayed");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// One tree entry: a file's bytes, a directory, or a symlink's target.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Entry {
    File(Vec<u8>),
    Dir,
    Link(Vec<u8>),
}

/// A fixture tree or snapshot: `[[name, text | null | {"link": target}], ...]`.
fn entries(value: &Value) -> Vec<(PyStr, Entry)> {
    let Value::Array(items) = value else {
        panic!("entries")
    };
    let mut out: Vec<(PyStr, Entry)> = items
        .iter()
        .map(|item| {
            let Value::Array(pair) = item else {
                panic!("a pair")
            };
            let Value::Str(name) = &pair[0] else {
                panic!("a name")
            };
            let entry = match &pair[1] {
                Value::Null => Entry::Dir,
                Value::Object(_) => Entry::Link(bytes(field(&pair[1], "link"))),
                text => Entry::File(bytes(text)),
            };
            (name.clone(), entry)
        })
        .collect();
    out.sort();
    out
}

/// Every entry under `root`, named relative to it with `os.fsdecode`, links not followed.
fn snapshot(root: &Path) -> Vec<(PyStr, Entry)> {
    let mut out = Vec::new();
    let mut pending = vec![PathBuf::new()];
    while let Some(relative) = pending.pop() {
        for item in std::fs::read_dir(root.join(&relative)).expect("a directory") {
            let item = item.expect("an entry");
            let name = relative.join(item.file_name());
            let path = root.join(&name);
            let kind = std::fs::symlink_metadata(&path)
                .expect("metadata")
                .file_type();
            let entry = if kind.is_symlink() {
                Entry::Link(
                    std::fs::read_link(&path)
                        .expect("a link")
                        .into_os_string()
                        .into_vec(),
                )
            } else if kind.is_dir() {
                pending.push(name.clone());
                Entry::Dir
            } else {
                Entry::File(std::fs::read(&path).expect("a file"))
            };
            out.push((fsdecode(name.as_os_str()), entry));
        }
    }
    out.sort();
    out
}

#[test]
fn non_utf8_cells_match_the_oracle() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/nonutf8_cells.jsonl");
    let work = Path::new(env!("CARGO_TARGET_TMPDIR")).join("nonutf8_cells");
    let _ = std::fs::remove_dir_all(&work);
    let lines = std::fs::read_to_string(fixture).expect("the oracle dump");
    let mut lines = lines.lines();
    let head = loads(
        &PyStr::from(lines.next().expect("the trees")),
        &mut Hooks::default(),
    )
    .expect("json");
    let trees = field(&head, "trees");
    let mut failures = Vec::new();
    let mut runs = 0;
    for line in lines.map(crate::with_the_hint_of_today) {
        let entry = loads(&PyStr::from(line), &mut Hooks::default()).expect("json");
        let Value::Str(case) = field(&entry, "case") else {
            panic!("a case id")
        };
        let case = case.as_str().expect("an ASCII case id");
        let Value::Str(tree) = field(&entry, "tree") else {
            panic!("a tree id")
        };
        let root = work.join(case).join("t");
        std::fs::create_dir_all(&root).expect("a tree root");
        let made = entries(field(trees, tree.as_str().expect("an ASCII tree id")));
        // Parents sort before their children (a name is a prefix of its children's).
        for (name, value) in &made {
            let path = root.join(os(&Value::Str(name.clone())));
            let done = match value {
                Entry::Dir => std::fs::create_dir_all(&path),
                Entry::File(data) => std::fs::write(&path, data),
                Entry::Link(target) => {
                    std::os::unix::fs::symlink(OsString::from_vec(target.clone()), &path)
                }
            };
            if done.is_err() {
                // As the Python tests skip: this file system refuses a name that is not UTF-8.
                eprintln!("skipped: {} cannot be created", path.display());
                return;
            }
        }
        let Value::Array(argv) = field(&entry, "argv") else {
            panic!("an argv")
        };
        let Value::Int(exit) = field(&entry, "exit") else {
            panic!("an exit code")
        };
        let home = work.join(case).join("home");
        std::fs::create_dir_all(&home).expect("an empty home");
        let done = Command::new(env!("CARGO_BIN_EXE_pietto"))
            .args(argv.iter().map(os))
            .current_dir(&root)
            .env_clear()
            .envs([
                ("COLUMNS", "80"),
                ("LANG", "C.UTF-8"),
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
            done.stdout,
            done.stderr,
        );
        let want = (
            Some(exit.decimal_unlimited()),
            bytes(field(&entry, "stdout")),
            bytes(field(&entry, "stderr")),
        );
        let after = (snapshot(&root), entries(field(&entry, "after")));
        if got != want || after.0 != after.1 {
            failures.push(format!(
                "{case}\n  got  {:?} {:?} {:?}\n  want {:?} {:?} {:?}\n  tree {}",
                got.0,
                String::from_utf8_lossy(&got.1),
                String::from_utf8_lossy(&got.2),
                want.0,
                String::from_utf8_lossy(&want.1),
                String::from_utf8_lossy(&want.2),
                if after.0 == after.1 {
                    "same"
                } else {
                    "DIFFERS"
                },
            ));
        }
    }
    assert_eq!(runs, 181, "every oracle run is replayed");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// F7: `compiler.compile_sql` and `compile_all_sql` take the `str` Python's `os.fsdecode` gives a
/// root that is not UTF-8 (and a module selector holding U+DCFF), and print the document the
/// binary prints for the same `--project=` argv.
#[test]
fn compile_sql_takes_a_root_that_is_not_utf8() {
    use pietto_cli_core::compiler::{compile_all_sql, compile_sql};
    let base = Path::new(env!("CARGO_TARGET_TMPDIR")).join("compile_sql");
    let _ = std::fs::remove_dir_all(&base);
    let root = base.join(OsString::from_vec(b"p\xff".to_vec()));
    if std::fs::create_dir_all(&root).is_err() {
        // As the Python tests skip: this file system refuses a name that is not UTF-8.
        eprintln!("skipped: {} cannot be created", root.display());
        return;
    }
    std::fs::write(
        root.join("pietto.toml"),
        "schema_version = 2\n\n[sources]\ninclude = [\"*.pietto\"]\n",
    )
    .expect("a config");
    std::fs::write(
        root.join(OsString::from_vec(b"\xff.pietto".to_vec())),
        "shape Row:\n    id: Int\nsource rows: Row = postgres.table(\"t\")\nquery q:\n    from rows\n    select:\n        id\n",
    )
    .expect("a module");
    let project = fsdecode(root.as_os_str());
    let module = fsdecode(OsString::from_vec(b"\xff.pietto".to_vec()).as_os_str());
    let text = PyStr::from;
    let single = compile_sql(
        &project,
        &module,
        &text("query"),
        &text("q"),
        &text("postgres"),
        &text("c.json"),
        &text("preserve"),
        &text("off"),
    )
    .expect("a document");
    let batch = compile_all_sql(
        &project,
        &text("postgres"),
        &text("c.json"),
        Some(&module),
        None,
        None,
        &text("preserve"),
        &text("off"),
    )
    .expect("a document");
    let run = |extra: &[&[u8]]| {
        let mut argv: Vec<OsString> = vec![
            "emit-sql".into(),
            OsString::from_vec([b"--project=".as_slice(), root.as_os_str().as_bytes()].concat()),
        ];
        argv.extend(extra.iter().map(|a| OsString::from_vec(a.to_vec())));
        Command::new(env!("CARGO_BIN_EXE_pietto"))
            .args(argv)
            .current_dir(&base)
            .env_clear()
            .envs([("LANG", "C.UTF-8"), ("PATH", "/usr/bin:/bin")])
            .stdin(Stdio::null())
            .output()
            .expect("the pietto binary runs")
            .stdout
    };
    let tail: [&[u8]; 3] = [
        b"--dialect=postgres",
        b"--emission-contract=c.json",
        b"--literal-policy=preserve",
    ];
    let module_flag: &[u8] = b"--module=\xff.pietto";
    let json: &[u8] = b"--format=json";
    let one = run(&[
        module_flag,
        b"--kind=query",
        b"--name=q",
        tail[0],
        tail[1],
        tail[2],
        json,
    ]);
    let all = run(&[b"--all", module_flag, tail[0], tail[1], tail[2], json]);
    assert_eq!(
        String::from_utf8_lossy(&single.document),
        String::from_utf8_lossy(&one)
    );
    assert_eq!(
        String::from_utf8_lossy(&batch.document),
        String::from_utf8_lossy(&all)
    );
    assert!(single.status != "VERIFIED", "{}", single.status);
}
