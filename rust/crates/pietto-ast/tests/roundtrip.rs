//! pietto-ast-1 round trips: every document the oracle wrote reads back and
//! writes the same bytes.
//!
//! `tests/fixtures/` holds corpus dumps that together use every class the
//! parser builds, and the `handmade_ast.py` documents for the rest. The whole
//! corpus runs with
//! `PIETTO_AST_DUMPS=<dump_ast.py OUT_DIR> cargo test -p pietto-ast -- --ignored`.

use std::path::Path;

use std::collections::BTreeSet;

use pietto_ast::ast_nodes::{Expr, FieldValue, NodeKind, Script};
use pietto_ast::codec::{decode_document, encode_document};

fn round_trip(path: &Path) -> Result<(), String> {
    let text =
        std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let (ast, root) =
        decode_document(&text).map_err(|error| format!("{}: {error}", path.display()))?;
    let again =
        encode_document(&ast, root).map_err(|error| format!("{}: {error}", path.display()))?;
    if again == text {
        return Ok(());
    }
    let at = again
        .bytes()
        .zip(text.bytes())
        .take_while(|(a, b)| a == b)
        .count();
    Err(format!("{}: first difference at byte {at}", path.display()))
}

fn fixtures() -> Vec<std::path::PathBuf> {
    let mut paths: Vec<_> =
        std::fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures"))
            .expect("fixtures")
            .map(|entry| entry.expect("entry").path())
            .collect();
    paths.sort();
    paths
}

#[test]
fn fixtures_round_trip() {
    let paths = fixtures();
    assert_eq!(paths.len(), 12);
    let failures: Vec<String> = paths
        .iter()
        .filter_map(|path| round_trip(path).err())
        .collect();
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn fixtures_use_every_class() {
    let mut seen = BTreeSet::new();
    for path in fixtures() {
        let (ast, _) =
            decode_document(&std::fs::read_to_string(&path).expect("read")).expect("decode");
        seen.extend(ast.ids().map(|raw| ast.kind(raw)));
    }
    // ast_nodes.py at 10d55d6c has 90 dataclasses besides Span, Node and Expression.
    assert_eq!(NodeKind::ALL.len(), 90);
    let missing: Vec<_> = NodeKind::ALL
        .iter()
        .filter(|kind| !seen.contains(*kind))
        .collect();
    assert!(missing.is_empty(), "{missing:?}");
}

#[test]
fn walker_reaches_every_node_once_from_a_tree_root() {
    // A parsed tree shares nothing: from the root, `fields()` reaches every
    // arena node exactly once.
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/corpus-03.ast.json");
    let (ast, root) =
        decode_document(&std::fs::read_to_string(path).expect("read")).expect("decode");
    let mut reached = Vec::new();
    let mut pending = vec![FieldValue::Node(root.expect("root"))];
    while let Some(value) = pending.pop() {
        match value {
            FieldValue::Node(raw) => {
                reached.push(raw);
                pending.extend(ast.fields(raw).into_iter().map(|(_, value)| value));
            }
            FieldValue::Tuple(items) => pending.extend(items),
            FieldValue::Leaf => {}
        }
    }
    reached.sort();
    assert_eq!(reached, ast.ids().collect::<Vec<_>>());
}

#[test]
#[ignore = "needs PIETTO_AST_DUMPS"]
fn corpus_round_trip() {
    let dumps = std::env::var_os("PIETTO_AST_DUMPS").expect("PIETTO_AST_DUMPS");
    let dumps = Path::new(&dumps);
    let index = std::fs::read_to_string(dumps.join("index.jsonl")).expect("index.jsonl");
    let mut count = 0;
    let mut failures = Vec::new();
    for line in index.lines() {
        let start = line.find("\"dump\": \"").expect("dump key") + 9;
        let end = start + line[start..].find('"').expect("dump end");
        count += 1;
        if let Err(error) = round_trip(&dumps.join(&line[start..end])) {
            failures.push(error);
        }
    }
    println!(
        "{} of {count} dumps round-trip byte for byte",
        count - failures.len()
    );
    assert!(
        failures.is_empty(),
        "{:#?}",
        &failures[..failures.len().min(20)]
    );
}

#[test]
fn reading_is_strict() {
    let good = r#"{"pietto-ast":1,"root":{"$":"NameExpr","span":[null,1,1,1,2,0],"name":"x"}}"#
        .to_owned()
        + "\n";
    let (ast, root) = decode_document(&good).expect("good");
    assert_eq!(encode_document(&ast, root).expect("encode"), good);
    for bad in [
        // a reordered field
        r#"{"pietto-ast":1,"root":{"$":"NameExpr","name":"x","span":[null,1,1,1,2,0]}}"#,
        // an extra key
        r#"{"pietto-ast":1,"root":{"$":"NameExpr","span":[null,1,1,1,2,0],"name":"x","y":1}}"#,
        // a ref to nothing
        r#"{"pietto-ast":1,"root":{"$":"ValuesRow","span":[null,1,1,1,2,0],"values":[{"$ref":0}]}}"#,
        // an unknown version
        r#"{"pietto-ast":2,"root":null}"#,
        // a check the Python constructor makes
        r#"{"pietto-ast":1,"root":{"$":"NamedWindowReference","span":[null,1,1,1,2,0],"name":""}}"#,
        // a node of the wrong class for its field
        r#"{"pietto-ast":1,"root":{"$":"GroupByItem","span":[null,1,1,1,2,0],"key":{"$":"LiteralExpr","span":[null,1,1,1,2,0],"value":1}}}"#,
    ] {
        assert!(decode_document(&(bad.to_owned() + "\n")).is_err(), "{bad}");
    }
    assert!(
        decode_document(good.trim_end()).is_err(),
        "the newline is part of the document"
    );
}

#[test]
fn inlined_arguments_and_sharing() {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/handmade-script.ast.json");
    let (mut ast, root) =
        decode_document(&std::fs::read_to_string(path).expect("read")).expect("decode");
    let script = ast.cast::<Script>(root.expect("root")).expect("a script");
    let before = encode_document(&ast, Some(script.raw())).expect("encode");
    // with_inlined_argument copies the node; the original keeps no argument.
    let name = ast
        .ids()
        .find_map(|raw| Expr::of(&ast, raw).filter(|expr| ast.inlined_arguments(*expr).is_empty()))
        .expect("an expression");
    let argument = pietto_ast::inline_argument::InlinedArgument {
        call: ast.node(name.raw()).span().expect("span").clone(),
        function: "f".into(),
        position: 0,
        parameter: "p".into(),
        type_name: "Int".into(),
        nullable: false,
    };
    let copy = ast.with_inlined_argument(name, argument.clone());
    assert_ne!(copy, name);
    assert_eq!(ast.inlined_arguments(copy), [argument]);
    assert!(ast.inlined_arguments(name).is_empty());
    assert_eq!(
        encode_document(&ast, Some(script.raw())).expect("encode"),
        before
    );
}

#[test]
fn append_keeps_each_document() {
    // One project arena holds every module's parse: each rebased root writes
    // the bytes its own arena wrote.
    let mut merged = pietto_ast::ast_nodes::Ast::new();
    let mut written = Vec::new();
    for path in fixtures() {
        let text = std::fs::read_to_string(&path).expect("read");
        let (ast, root) = decode_document(&text).expect("decode");
        let offset = merged.append(ast);
        written.push((text, root.map(|raw| raw.rebased(offset))));
    }
    for (text, root) in written {
        assert_eq!(encode_document(&merged, root).expect("encode"), text);
    }
}
