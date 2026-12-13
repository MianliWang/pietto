//! Differential test against the oracle parser, the parser ANTLR generates
//! from `grammar/Pietto.g4` for development only (`tools/parser_oracle`): for
//! every source in `PIETTO_PARSE_ORACLE` (`scripts/dump_parse.py` output: the
//! repository's sources and their mutants, under each reading), it writes each
//! tree the parse keeps, with the types of the tokens the parser read, to
//! `PIETTO_PARSE_TREES`, where `scripts/dump_parse.py --check` requires the
//! oracle's tree of the same tokens to equal it. CI runs it with `-- --ignored`.
#![forbid(clippy::disallowed_types, clippy::disallowed_methods)]

use pietto_diag::errors::StrOrPath;
use pietto_syntax::cst::Ch;
use pietto_syntax::lexer::Tok;
use pietto_syntax::parser_api::{_parse_contained, ParseTree, Reading};
use pietto_syntax::tokens::EOF;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value, dumps_canonical};
use pyvalue::json_read::{Hooks, loads};

fn get<'v>(value: &'v Value, name: &str) -> Option<&'v Value> {
    let Value::Object(pairs) = value else {
        panic!("an object")
    };
    pairs
        .iter()
        .find(|(key, _)| matches!(key, Key::Str(text) if text.as_str() == Some(name)))
        .map(|(_, item)| item)
}

fn field<'v>(value: &'v Value, name: &str) -> &'v Value {
    get(value, name).unwrap_or_else(|| panic!("no field {name}"))
}

fn text(value: &Value) -> String {
    let Value::Str(text) = value else {
        panic!("a string")
    };
    text.as_str().expect("UTF-8").to_owned()
}

/// The tree in `dump_parse.py`'s preorder form.
fn tree(tree: &ParseTree) -> String {
    let c = tree.cst();
    let mut out: Vec<String> = Vec::new();
    let mut pending = vec![Some(Ch::N(ParseTree::ROOT))];
    while let Some(item) = pending.pop() {
        match item {
            None => out.push(")".into()),
            Some(Ch::T(k)) => out.push(format!("t{k}")),
            Some(Ch::N(n)) => {
                out.push(format!("r{}", c.rule_of(n)));
                pending.push(None);
                pending.extend(c.n(n).kids.iter().rev().map(|&k| Some(k)));
            }
        }
    }
    out.join(" ")
}

/// The parser's token types, ANTLR's `-1` for EOF.
fn tokens(tree: &ParseTree) -> String {
    let ty = |t: &Tok| if t.ty == EOF { -1 } else { i32::from(t.ty) };
    let types: Vec<String> = tree.tokens.iter().map(|t| ty(t).to_string()).collect();
    types.join(" ")
}

fn reading(name: Option<String>) -> Reading {
    match name.as_deref() {
        None => Reading::MODERN,
        Some("legacy") => Reading::LEGACY,
        Some("unadmitted") => Reading {
            admit: false,
            ..Reading::MODERN
        },
        Some("header") => Reading {
            header: true,
            ..Reading::MODERN
        },
        Some(other) => panic!("unknown reading {other}"),
    }
}

fn run(oracle: &str) -> (usize, Vec<u8>) {
    let mut out = Vec::new();
    let mut count = 0;
    for line in std::fs::read_to_string(oracle)
        .expect("the oracle file")
        .lines()
    {
        let entry = loads(&PyStr::from(line), &mut Hooks::default()).expect("a JSON line");
        let path = text(field(&entry, "path"));
        let mut trees = Vec::new();
        _parse_contained(
            &text(field(&entry, "text")),
            Some(StrOrPath::Path(&PyStr::from(&path))),
            reading(get(&entry, "reading").map(text)),
            Some(&mut trees),
        );
        count += 1;
        if let Some(kept) = trees.first() {
            let key = |name: &str| Key::Str(PyStr::from(name));
            let record = Value::Object(vec![
                (key("source"), field(&entry, "source").clone()),
                (key("tokens"), Value::Str(PyStr::from(tokens(kept)))),
                (key("tree"), Value::Str(PyStr::from(tree(kept)))),
            ]);
            out.extend(dumps_canonical(&record).expect("a JSON record"));
            out.push(b'\n');
        }
    }
    (count, out)
}

#[test]
#[ignore = "needs PIETTO_PARSE_ORACLE and PIETTO_PARSE_TREES, scripts/dump_parse.py's files"]
fn corpus_trees_for_the_oracle() {
    let oracle = std::env::var("PIETTO_PARSE_ORACLE").expect("PIETTO_PARSE_ORACLE");
    let target = std::env::var("PIETTO_PARSE_TREES").expect("PIETTO_PARSE_TREES");
    // Deep expressions recurse; the oracle parses on a 512 MiB stack too.
    let (count, out) = std::thread::Builder::new()
        .stack_size(512 << 20)
        .spawn(move || run(&oracle))
        .expect("a thread")
        .join()
        .expect("no panic");
    assert!(count > 0, "an empty oracle");
    let kept = out.iter().filter(|&&b| b == b'\n').count();
    std::fs::write(&target, out).expect("the trees file");
    eprintln!("{kept} trees of {count} sources in {target}");
}
