//! `tests/test_parser_format.py` (base `c32efdd`): the corpus row. `CORPUS` is the base tree's
//! `examples/**/*.pietto` and `tests/fixtures/**/*.pietto`, frozen under
//! `tests/fixtures/format_corpus/` at the same relative paths; `_observed` runs the `pietto` bin.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use pietto_syntax::parser_api::{ParseResult, parse_source};
use pietto_syntax::source_format::{_tokens, format_source};
use serde_json::Value;

fn corpus() -> Vec<(String, Vec<u8>)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/format_corpus");
    let mut found = Vec::new();
    let mut pending = vec![root.clone()];
    while let Some(folder) = pending.pop() {
        for entry in std::fs::read_dir(&folder).expect("a corpus folder") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                pending.push(path);
            } else if path.extension().is_some_and(|ext| ext == "pietto") {
                let name = path.strip_prefix(&root).expect("under the corpus");
                let name = name.to_str().expect("UTF-8").replace('\\', "/");
                found.push((name, std::fs::read(&path).expect("a corpus file")));
            }
        }
    }
    found.sort();
    found
}

/// `_formatted(source)`.
fn formatted(source: &str) -> String {
    let result = format_source(source, None).expect("not refused");
    result
        .source
        .unwrap_or_else(|| panic!("{:?}", result.diagnostics))
}

/// `_non_blank(source)`.
fn non_blank(source: &str) -> String {
    source
        .chars()
        .filter(|c| !matches!(c, ' ' | '\t' | '\r' | '\n'))
        .collect()
}

/// The lexer tokens' code point ranges and texts (`source_format._tokens(source)[0]`).
fn tokens(source: &str) -> Vec<(usize, usize, String)> {
    let index = |offset: i64| usize::try_from(offset).expect("an offset");
    _tokens(source)
        .0
        .iter()
        .map(|token| {
            (
                index(token.start),
                index(token.stop + 1),
                token.text(source).to_owned(),
            )
        })
        .collect()
}

/// `_comments(source)`: the comment texts, read from the gaps between the lexer's tokens.
fn comments(source: &str) -> Vec<String> {
    let chars: Vec<char> = source.chars().collect();
    let mut found = Vec::new();
    let mut cursor = 0;
    for (start, after, _) in tokens(source) {
        let gap: String = chars[cursor.min(start)..start].iter().collect();
        if let Some(at) = gap.find('#') {
            found.push(gap[at..].trim_end_matches([' ', '\t']).to_owned());
        }
        cursor = after;
    }
    found
}

/// The lines of `source` split at `\r\n`, `\r` or `\n` (`re.split(r"\r\n|\r|\n", source)`).
fn lines(source: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = source;
    while let Some(at) = rest.find(['\r', '\n']) {
        out.push(&rest[..at]);
        let width = if rest[at..].starts_with("\r\n") { 2 } else { 1 };
        rest = &rest[at + width..];
    }
    out.push(rest);
    out
}

/// `_messy(source)`: the same tokens with doubled indentation, trailing blanks and blank runs.
fn messy(source: &str) -> String {
    lines(source)
        .iter()
        .map(|line| {
            let indent = line.len() - line.trim_start_matches(' ').len();
            let runs = if line.is_empty() { "\n\n" } else { "" };
            format!("{}{line}  {runs}", " ".repeat(indent))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// `_single_quoted(text)`: a string literal with single quotes and the same value.
fn single_quoted(text: &str) -> String {
    let body: Vec<char> = text.chars().collect();
    let body = &body[1..body.len() - 1];
    let mut written = String::from("'");
    let mut index = 0;
    while index < body.len() {
        let width = if body[index] == '\\' { 2 } else { 1 };
        let item: String = body[index..(index + width).min(body.len())]
            .iter()
            .collect();
        written.push_str(match item.as_str() {
            "\\\"" => "\"",
            "'" => "\\'",
            other => other,
        });
        index += width;
    }
    written.push('\'');
    written
}

/// The pietto-ast-1 document of `result`'s tree.
fn document(result: &ParseResult) -> String {
    pietto_ast::codec::encode_document(&result.nodes, result.ast.map(|script| script.raw()))
        .expect("an encodable tree")
}

/// Each `OrderItem` without a direction's span `(end_line, end_column)`, from the tree.
fn undirected_order_items(node: &Value, out: &mut Vec<(usize, usize)>) {
    match node {
        Value::Array(items) => items
            .iter()
            .for_each(|item| undirected_order_items(item, out)),
        Value::Object(fields) => {
            if fields.get("$").and_then(Value::as_str) == Some("OrderItem")
                && fields.get("direction") == Some(&Value::Null)
            {
                let span = fields["span"].as_array().expect("a span");
                let number = |at: usize| usize::try_from(span[at].as_u64().expect("int")).unwrap();
                out.push((number(3), number(4)));
            }
            fields
                .values()
                .for_each(|item| undirected_order_items(item, out));
        }
        _ => {}
    }
}

/// `_other_spellings(source)`: each string in single quotes and `asc` after each order item that
/// has no direction.
fn other_spellings(source: &str) -> String {
    let mut edits: BTreeMap<usize, (usize, String)> = BTreeMap::new();
    for (start, after, text) in tokens(source) {
        if text.starts_with('"') {
            edits.insert(start, (after, single_quoted(&text)));
        }
    }
    let chars: Vec<char> = source.chars().collect();
    let mut starts = vec![0];
    let mut index = 0;
    while index < chars.len() {
        match chars[index] {
            '\r' if chars.get(index + 1) == Some(&'\n') => {
                index += 1;
                starts.push(index + 1);
            }
            '\r' | '\n' => starts.push(index + 1),
            _ => {}
        }
        index += 1;
    }
    let tree: Value = serde_json::from_str(&document(&parse_source(source, None))).expect("JSON");
    let mut items = Vec::new();
    undirected_order_items(&tree["root"], &mut items);
    for (end_line, end_column) in items {
        let end = starts[end_line - 1] + end_column - 1;
        edits.insert(end, (end, " asc".to_owned()));
    }
    let mut chars = chars;
    for (start, (stop, text)) in edits.into_iter().rev() {
        let text: Vec<char> = text.chars().collect();
        chars = [&chars[..start], &text, &chars[stop..]].concat();
    }
    chars.into_iter().collect()
}

fn spans() -> regex::Regex {
    regex::Regex::new(r#"\[(null|"(?:[^"\\]|\\.)*"),(\d+),(\d+),(\d+),(\d+),\d+\]"#)
        .expect("a pattern")
}

/// `layout_free(result.ast)`: the tree with every span removed.
fn layout_free(result: &ParseResult) -> String {
    spans().replace_all(&document(result), "null").into_owned()
}

/// `layout_free(result.ast, ascending=True)`: an explicit `asc` reads as the omitted direction.
fn ascending(result: &ParseResult) -> String {
    layout_free(result).replace(r#""direction":"asc""#, r#""direction":null"#)
}

fn codes(result: &ParseResult) -> Vec<String> {
    (result.diagnostics.iter())
        .map(|item| item.code.clone())
        .collect()
}

type Observed = (i32, Vec<String>, Vec<(i32, String)>);

fn run(arguments: &[&str], path: &Path) -> (i32, String) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_pietto"));
    command.arg(arguments[0]).arg(path).args(&arguments[1..]);
    let out = command.output().expect("pietto runs");
    (
        out.status.code().expect("an exit code"),
        String::from_utf8(out.stdout).expect("UTF-8"),
    )
}

/// `_observed(path)`: the check exit code and codes and each dialect's exit code and SQL.
fn observed(path: &Path) -> Observed {
    let (checked, out) = run(&["check", "--format", "json"], path);
    let document: Value = serde_json::from_str(&out).expect("a JSON document");
    let codes = (document["diagnostics"].as_array().expect("a list").iter())
        .map(|item| item["code"].as_str().expect("a code").to_owned())
        .collect();
    let emitted = ["postgres", "mysql"]
        .iter()
        .map(|dialect| run(&["emit-sql", "--dialect", dialect], path))
        .collect();
    (checked, codes, emitted)
}

fn scratch(name: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("forge_l5fp_front1_format")
        .join(format!("{}-{}", std::process::id(), name.replace('/', "_")));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("a scratch dir");
    folder.join(Path::new(name).file_name().expect("a file name"))
}

/// tests/test_parser_format.py::test_corpus_formatting_is_idempotent_and_keeps_comments_ast_and_output
///
/// Parametrized over `CORPUS`; a file that is not UTF-8 or that fmt does not format is skipped,
/// as `_parseable` skips it.
#[test]
fn test_corpus_formatting_is_idempotent_and_keeps_comments_ast_and_output() {
    let corpus = corpus();
    assert_eq!(corpus.len(), 45);
    let mut checked = 0;
    for (name, bytes) in corpus {
        let Ok(source) = String::from_utf8(bytes) else {
            continue;
        };
        let Some(formatted_source) = format_source(&source, None).expect("not refused").source
        else {
            continue;
        };
        checked += 1;
        assert_eq!(formatted(&formatted_source), formatted_source, "{name}");
        // Indentation, trailing blanks and blank runs added to either give one result, and so do
        // the other spellings of strings and order directions.
        let messy_source = formatted(&messy(&source));
        assert_eq!(messy_source, formatted(&messy(&formatted_source)), "{name}");
        let other = other_spellings(&source);
        assert_eq!(formatted(&other), formatted_source, "{name}");
        assert_eq!(comments(&formatted_source), comments(&source), "{name}");
        assert_eq!(non_blank(&formatted_source), non_blank(&source), "{name}");
        let (before, after) = (
            parse_source(&source, None),
            parse_source(&formatted_source, None),
        );
        assert_eq!(layout_free(&after), layout_free(&before), "{name}");
        assert_eq!(
            ascending(&parse_source(&other, None)),
            layout_free(&before),
            "{name}"
        );
        assert_eq!(codes(&after), codes(&before), "{name}");
        // `check` and both dialects' `emit-sql`, observed fresh before formatting.
        let copy = scratch(&name);
        std::fs::write(&copy, &source).expect("a copy");
        let expected = observed(&copy);
        std::fs::write(&copy, &other).expect("a copy");
        assert_eq!(observed(&copy), expected, "{name}");
        for candidate in [&formatted_source, &messy_source] {
            std::fs::write(&copy, candidate).expect("a copy");
            assert_eq!(observed(&copy), expected, "{name}");
        }
    }
    assert!(checked > 0);
}
