//! Every path under `rust/` must check out on Windows, macOS and Linux: no reserved device
//! name (CON, CONIN$, CONOUT$, PRN, AUX, NUL, COM1-9, COM¹²³, LPT1-9, LPT¹²³, any case, any
//! extension), no `<>:"|?*\` or control character, no trailing dot or space, and no two names in
//! one directory that differ only by case. Git for Windows (`is_valid_win32_path`) refuses the
//! whole checkout on one such path. The guard walks `rust/` only: the rest of a candidate tree
//! the lead pushes lies outside this crate's reach and needs its own scan.
#![forbid(clippy::disallowed_types, clippy::disallowed_methods)]

use std::collections::BTreeMap;
use std::path::Path;

const RESERVED: [&str; 6] = ["CON", "CONIN$", "CONOUT$", "PRN", "AUX", "NUL"];

fn problem(name: &str) -> Option<&'static str> {
    let stem = name.split('.').next().unwrap_or(name).trim_end_matches(' ');
    let upper = stem.to_ascii_uppercase();
    // By characters, not bytes: `COM¹` is four characters but five UTF-8 bytes.
    let chars: Vec<char> = upper.chars().collect();
    let numbered = (upper.starts_with("COM") || upper.starts_with("LPT"))
        && chars.len() == 4
        && matches!(chars[3], '1'..='9' | '¹' | '²' | '³');
    if RESERVED.contains(&upper.as_str()) || numbered {
        Some("a reserved device name")
    } else if name
        .chars()
        .any(|c| "<>:\"|?*\\".contains(c) || c.is_control())
    {
        Some("a character Windows forbids")
    } else if name.ends_with('.') || name.ends_with(' ') {
        Some("a trailing dot or space")
    } else {
        None
    }
}

fn walk(dir: &Path, skip: &Path, bad: &mut Vec<String>) {
    let mut folded: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for entry in std::fs::read_dir(dir).expect("a readable dir") {
        let path = entry.expect("a dir entry").path();
        if path == skip {
            continue;
        }
        let name = path
            .file_name()
            .expect("a name")
            .to_string_lossy()
            .into_owned();
        if let Some(why) = problem(&name) {
            bad.push(format!("{}: {why}", path.display()));
        }
        folded.entry(name.to_lowercase()).or_default().push(name);
        if path.is_dir() && !path.is_symlink() {
            walk(&path, skip, bad);
        }
    }
    for names in folded.into_values().filter(|names| names.len() > 1) {
        bad.push(format!(
            "{}: names differ only by case: {names:?}",
            dir.display()
        ));
    }
}

#[test]
fn every_path_under_rust_is_portable() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut bad = Vec::new();
    walk(&root, &root.join("target"), &mut bad);
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn the_rules_catch_each_kind() {
    for name in [
        "con.pietto",
        "CON",
        "Nul.txt",
        "com1.rs",
        "lpt9",
        "conin$",
        "CONOUT$.log",
        "Conin$ .txt",
        "COM¹",
        "lpt³.rs",
        "com².x",
        "aux .x",
        "a:b",
        "a?",
        "x.",
        "x ",
    ] {
        assert!(problem(name).is_some(), "{name}");
    }
    for name in [
        "cn.pietto",
        "console.rs",
        "com0",
        "com10",
        "lpt",
        "conin",
        "conout$x",
        "com⁴",
        "lpt¹¹",
        "main.pietto",
        ".cargo",
    ] {
        assert!(problem(name).is_none(), "{name}");
    }
}
