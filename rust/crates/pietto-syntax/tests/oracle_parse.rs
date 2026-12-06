//! Differential test against the oracle parser, the parser ANTLR generates
//! from `grammar/Pietto.g4`: for every source in `PIETTO_PARSE_ORACLE`
//! (`scripts/dump_parse.py` output: the repository's sources and their
//! mutants, under each reading), the AST's pietto-ast-1 bytes, the
//! diagnostics' `repr`s and, when dumped, the retained tree equal the oracle's.
//! CI runs it with `-- --ignored`.

use pietto_diag::errors::StrOrPath;
use pietto_syntax::cst::Ch;
use pietto_syntax::parser_api::{_parse_contained, ParseTree, Reading};
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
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

fn run(oracle: &str) -> (usize, Vec<String>) {
    let mut failures = Vec::new();
    let mut count = 0;
    for line in std::fs::read_to_string(oracle)
        .expect("the oracle file")
        .lines()
    {
        let entry = loads(&PyStr::from(line), &mut Hooks::default()).expect("a JSON line");
        let source = text(field(&entry, "source"));
        let path = text(field(&entry, "path"));
        let code = match get(&entry, "text") {
            Some(mutant) => text(mutant),
            None => {
                let bytes = std::fs::read(text(field(&entry, "file"))).expect("the source file");
                String::from_utf8(bytes).expect("the oracle decoded it")
            }
        };
        let mut trees = Vec::new();
        let result = _parse_contained(
            &code,
            Some(StrOrPath::Path(&PyStr::from(&path))),
            reading(get(&entry, "reading").map(text)),
            Some(&mut trees),
        );
        let ast = pietto_ast::codec::encode_document(&result.nodes, result.ast.map(|id| id.raw()))
            .expect("the AST encodes");
        let Value::Array(expected) = field(&entry, "diagnostics") else {
            panic!("a list")
        };
        let expected: Vec<String> = expected.iter().map(text).collect();
        let actual: Vec<String> = result.diagnostics.iter().map(|d| d.repr()).collect();
        count += 1;
        if actual != expected {
            failures.push(format!(
                "{source}: diagnostics\n  oracle {expected:?}\n  rust   {actual:?}"
            ));
        } else if ast != text(field(&entry, "ast")) {
            failures.push(format!("{source}: AST bytes differ"));
        } else if let Some(expected) = get(&entry, "tree") {
            let expected = match expected {
                Value::Null => None,
                other => Some(text(other)),
            };
            if trees.first().map(tree) != expected {
                failures.push(format!("{source}: tree differs"));
            }
        }
    }
    (count, failures)
}

#[test]
#[ignore = "needs PIETTO_PARSE_ORACLE, the output of scripts/dump_parse.py"]
fn corpus_matches_the_oracle() {
    let oracle = std::env::var("PIETTO_PARSE_ORACLE").expect("PIETTO_PARSE_ORACLE");
    // Deep expressions recurse; the oracle parses on a 512 MiB stack too.
    let (count, failures) = std::thread::Builder::new()
        .stack_size(512 << 20)
        .spawn(move || run(&oracle))
        .expect("a thread")
        .join()
        .expect("no panic");
    let shown = std::env::var("PIETTO_PARSE_SHOW").map_or(20, |n| n.parse().expect("a count"));
    for failure in failures.iter().take(shown) {
        eprintln!("{failure}");
    }
    eprintln!("{} / {count} sources equal", count - failures.len());
    assert!(count > 0, "an empty oracle");
    assert!(failures.is_empty());
}
