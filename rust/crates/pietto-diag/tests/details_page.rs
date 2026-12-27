//! The table "Detail words" of `docs/spec/diagnostics.md` equals the registry
//! ([`pietto_diag::details`]): one row for each word, in the same order, with its layers and
//! codes, and a word stands nowhere else on the page.
#![forbid(clippy::disallowed_types, clippy::disallowed_methods)]

use std::collections::HashMap;

use pietto_diag::details::{WORDS, Word};

/// The first three cells of the word's row.
fn cells(entry: &Word) -> [String; 3] {
    let mut word = entry.word.to_owned();
    for name in entry.params {
        word += &format!(":<{name}>");
    }
    let mut layers = Vec::new();
    if !entry.compile.is_empty() {
        layers.push("compile");
    }
    if !entry.run.is_empty() {
        layers.push("run");
    }
    if !entry.import.is_empty() {
        layers.push("import");
    }
    layers.extend(entry.reports);
    let codes: Vec<String> = (entry.compile.iter().chain(entry.run).chain(entry.import))
        .map(|code| format!("`{code}`"))
        .collect();
    let codes = if codes.is_empty() {
        "none".to_owned()
    } else {
        codes.join(", ")
    };
    [format!("`{word}`"), layers.join(", "), codes]
}

/// The table's rows as cells; `\|` stays inside its cell.
fn rows(page: &str) -> Vec<Vec<String>> {
    let (_, section) = page
        .split_once("\n## Detail words\n")
        .expect("the section Detail words");
    let section = section
        .split_once("\n## ")
        .map_or(section, |(section, _)| section);
    (section.lines())
        .filter(|line| line.starts_with("| `"))
        .map(|line| {
            let line = line.replace("\\|", "\0");
            let line = line.trim_matches('|');
            line.split('|').map(|cell| cell.trim().to_owned()).collect()
        })
        .collect()
}

#[test]
fn the_page_has_one_row_for_each_word() {
    // The sandbox and Teach uploads carry no `docs/`, so this skips there, but never under CI.
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../docs/spec/diagnostics.md"
    );
    let page = match std::fs::read_to_string(path) {
        Ok(page) => page,
        Err(error) => {
            assert!(std::env::var_os("CI").is_none(), "CI needs {path}: {error}");
            return;
        }
    };
    let rows = rows(&page);
    for row in &rows {
        assert!(
            row.len() == 6 && row.iter().all(|cell| !cell.is_empty()),
            "a row states word, layer, codes, meaning, location and fix: {row:?}"
        );
    }
    let (family, words): (Vec<_>, Vec<_>) =
        (rows.iter()).partition(|row| row[0] == "`internal_<label>`");
    assert_eq!(family.len(), 1, "one row for the internal family");
    let documented: Vec<&[String]> = words.iter().map(|row| &row[..3]).collect();
    let registered: Vec<[String; 3]> = WORDS.iter().map(cells).collect();
    for (row, entry) in documented.iter().zip(&registered) {
        assert_eq!(
            *row, entry,
            "the page's row and the registry's entry differ"
        );
    }
    assert_eq!(documented.len(), registered.len(), "rows and words");

    let mut seen = HashMap::new();
    for token in page.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
        *seen.entry(token).or_insert(0) += 1;
    }
    for entry in WORDS {
        assert_eq!(
            seen.get(entry.word),
            Some(&1),
            "{} stands once on the page, in its row",
            entry.word
        );
    }
}
