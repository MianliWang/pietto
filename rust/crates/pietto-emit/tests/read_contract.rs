//! `_project.project_sql_emission_cli._read_contract` against the oracle: the contract
//! arguments of `tools/emit3/dump_read_contract.py` (oracle 191f0eed) over the same tree,
//! built here, and the InputError or the read each gives.
#![cfg(unix)] // the oracle fixtures are Linux layouts with symbolic links

use std::path::{Path, PathBuf};

use pietto_emit::_project::project_sql_emission_cli::_read_contract;
use pietto_emit::_project::project_sql_emission_contract::MAX_INPUT_BYTES;
use pietto_project_base::_project::path_trust::_pin_project_root;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};
use sha2::{Digest, Sha256};

fn get<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
    let Value::Object(pairs) = value else {
        panic!("not an object")
    };
    pairs
        .iter()
        .find(|(key, _)| *key == Key::Str(PyStr::from(name)))
        .map(|(_, value)| value)
}

fn s(value: &Value) -> Option<String> {
    match value {
        Value::Str(text) => Some(text.as_str().expect("UTF-8").to_owned()),
        Value::Null => None,
        _ => panic!("not a string: {value:?}"),
    }
}

fn int(value: &Value) -> i64 {
    let Value::Int(found) = value else {
        panic!("not an int: {value:?}")
    };
    found.decimal_unlimited().parse().expect("an i64")
}

/// The tree `dump_read_contract.py` lays out.
fn layout(base: &Path) -> PathBuf {
    let root = base.join("root");
    let max = usize::try_from(MAX_INPUT_BYTES).expect("size");
    let files: [(&str, Vec<u8>); 8] = [
        ("contract.json", b"{\"a\":1}".to_vec()),
        ("sub/c.json", b"{}".to_vec()),
        ("sub/deeper/x.json", b"[1]".to_vec()),
        ("big.json", vec![b'x'; max + 1]),
        ("exact.json", vec![b'y'; max]),
        ("empty.json", Vec::new()),
        ("a\\b.json", b"1".to_vec()),
        ("\u{e9}.json", b"2".to_vec()),
    ];
    for (name, data) in files {
        let path = root.join(name);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        std::fs::write(path, data).expect("write");
    }
    std::fs::create_dir(root.join("dir")).expect("dir");
    for (name, target) in [
        ("link.json", "contract.json"),
        ("sublink", "sub"),
        ("escape.json", "../outside.json"),
        ("dangling.json", "missing.json"),
    ] {
        std::os::unix::fs::symlink(target, root.join(name)).expect("symlink");
    }
    std::fs::write(base.join("outside.json"), b"{}").expect("outside");
    root
}

#[test]
fn read_contract_matches_the_oracle() {
    let fixture =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/read_contract.jsonl");
    let data = std::fs::read_to_string(fixture).expect("fixture");
    let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("read_contract");
    let _ = std::fs::remove_dir_all(&base);
    let pinned = _pin_project_root(&layout(&base)).expect("pinned");
    let mut count = 0;
    for line in data.lines() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("record");
        let argument = s(get(&record, "argument").expect("argument")).expect("argument");
        let found = _read_contract(&pinned, &PyStr::from(&argument), None);
        match get(&record, "error") {
            Some(Value::Array(error)) => {
                let error: Vec<Option<String>> = error.iter().map(s).collect();
                let found = found.err().unwrap_or_else(|| panic!("{argument:?}: read"));
                assert_eq!(
                    vec![
                        Some(found.kind.clone()),
                        Some(found.message.as_str().unwrap().to_owned()),
                        found.path.as_ref().map(|p| p.as_str().unwrap().to_owned())
                    ],
                    error,
                    "{argument:?}"
                );
            }
            _ => {
                let (bytes, path, opened) = found.unwrap_or_else(|e| panic!("{argument:?}: {e:?}"));
                let field = |name| get(&record, name).expect(name);
                assert_eq!(
                    Sha256::digest(&bytes)
                        .iter()
                        .map(|b| format!("{b:02x}"))
                        .collect::<String>(),
                    s(field("sha256")).expect("sha"),
                    "{argument:?}"
                );
                assert_eq!(bytes.len() as i64, int(field("length")));
                let relative = path.strip_prefix(&pinned.canonical_path).expect("inside");
                assert_eq!(relative.to_str(), s(field("path")).as_deref());
                assert_eq!(opened.file_type, int(field("file_type")));
                assert_eq!(opened.size, int(field("size")));
            }
        }
        count += 1;
    }
    assert_eq!(count, 30);
}
