//! The 0.2.3 oracle's recorded vectors (lane l5vectors). A test that compares with an oracle
//! dump reads the file its environment variable names when that is set, else the zstd recording
//! checked in under `tests/vectors/` (`stage2/prep/l5vectors/record-*.sh` recorded each twice,
//! byte-equal; `vectors.py` packed and compressed it).
//! Other crates' tests include this file with `#[path = "../../pietto-ast/tests/vectors/mod.rs"]`.
#![allow(dead_code)]

use std::collections::{BTreeMap, HashMap};
use std::io::Read;
use std::sync::Mutex;

mod typed_since;
#[allow(unused_imports)] // not every crate that includes this file compares types
pub use typed_since::typed_since;

fn unzstd(path: &str) -> String {
    let file = std::fs::File::open(path).unwrap_or_else(|error| panic!("{path}: {error}"));
    let mut text = String::new();
    ruzstd::decoding::StreamingDecoder::new(std::io::BufReader::new(file))
        .unwrap_or_else(|error| panic!("{path}: {error}"))
        .read_to_string(&mut text)
        .unwrap_or_else(|error| panic!("{path}: {error}"));
    text
}

/// The file `var` names, else the including crate's `tests/vectors/<name>` (zstd).
pub fn oracle_text(var: &str, name: &str) -> String {
    match std::env::var_os(var) {
        Some(path) => {
            std::fs::read_to_string(path).unwrap_or_else(|error| panic!("{var}: {error}"))
        }
        None => stored(name),
    }
}

/// The in-tree recording, also used when a test has no external override.
pub fn stored(name: &str) -> String {
    unzstd(&format!(
        "{}/tests/vectors/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
}

/// The file `name` of the directory `var` names, else of the in-tree pack `tests/vectors/<pack>`
/// (`pack` may climb to another crate's): per file a header line `<byte length> <name>`, then its bytes.
pub fn pack_file(var: &str, pack: &str, name: &str) -> String {
    if let Some(dir) = std::env::var_os(var) {
        let path = std::path::Path::new(&dir).join(name);
        return std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path:?}: {error}"));
    }
    pack_files(pack)
        .get(name)
        .unwrap_or_else(|| panic!("{name}: not in {pack}"))
        .clone()
}

/// Every file of the in-tree pack `tests/vectors/<pack>`, by name.
pub fn pack_files(pack: &str) -> &'static HashMap<String, String> {
    static PACKS: Mutex<BTreeMap<String, &'static HashMap<String, String>>> =
        Mutex::new(BTreeMap::new());
    let mut packs = PACKS.lock().expect("the pack cache");
    packs.entry(pack.to_owned()).or_insert_with(|| {
        let text = unzstd(&format!(
            "{}/tests/vectors/{pack}",
            env!("CARGO_MANIFEST_DIR")
        ));
        let (mut files, mut rest) = (HashMap::new(), text.as_str());
        while let Some((header, tail)) = rest.split_once('\n') {
            let (length, name) = header.split_once(' ').expect("a pack header");
            let (body, tail) = tail.split_at(length.parse().expect("a byte length"));
            files.insert(name.to_owned(), body.to_owned());
            rest = tail;
        }
        Box::leak(Box::new(files))
    });
    packs[pack]
}

/// The corpus AST dump `name` (or `index.jsonl`): `PIETTO_AST_DUMPS`, else the shared pack.
pub fn ast_dump(name: &str) -> String {
    pack_file(
        "PIETTO_AST_DUMPS",
        "../../../pietto-ast/tests/vectors/ast-dumps.pack.zst",
        name,
    )
}
