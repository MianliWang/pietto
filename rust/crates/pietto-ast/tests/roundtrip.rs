//! pietto-ast-1 round trips: every document the oracle wrote reads back and
//! writes the same bytes.
//!
//! `tests/fixtures/` holds corpus dumps that together use every class the
//! parser builds, and the `handmade_ast.py` documents for the rest. The whole
//! corpus runs with
//! `PIETTO_AST_DUMPS=<dump_ast.py OUT_DIR> cargo test -p pietto-ast`; without it, the in-tree
//! 0.2.3 recording (`tests/vectors/`).

use crate::vectors;

use std::collections::BTreeSet;
use std::path::Path;

use pietto_ast::ast_nodes::{Expr, FieldValue, NodeKind, Script};
use pietto_ast::codec::{decode_document, encode_document};

fn round_trip(name: &str, text: &str) -> Result<(), String> {
    let (ast, root) = decode_document(text).map_err(|error| format!("{name}: {error}"))?;
    let again = encode_document(&ast, root).map_err(|error| format!("{name}: {error}"))?;
    if again == text {
        return Ok(());
    }
    let at = again
        .bytes()
        .zip(text.bytes())
        .take_while(|(a, b)| a == b)
        .count();
    Err(format!("{name}: first difference at byte {at}"))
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
    assert_eq!(paths.len(), 15);
    let failures: Vec<String> = paths
        .iter()
        .filter_map(|path| {
            let text = std::fs::read_to_string(path).expect("read");
            round_trip(&path.display().to_string(), &text).err()
        })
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
    // ast_nodes.py at 10d55d6c has 90 dataclasses besides Span, Node and Expression; the
    // check block (Q16a) adds CheckRuleDef, and models (Q15) add ModelDef, ModelPathDef,
    // ModelMemberDef and CallKeys; subtotals (Q20) add GroupingSets and GroupingSet.
    assert_eq!(NodeKind::ALL.len(), 97);
    let missing: Vec<_> = NodeKind::ALL
        .iter()
        .filter(|kind| !seen.contains(*kind))
        .collect();
    assert!(missing.is_empty(), "{missing:?}");
}

#[test]
fn field_visitor_keeps_an_absent_offset_without_adding_a_span() {
    use pietto_ast::ast_nodes::{Node, WindowFrameBound, WindowFrameBoundKind};

    let bound = Node::WindowFrameBound(WindowFrameBound {
        kind: WindowFrameBoundKind::CurrentRow,
        offset: None,
    });
    let mut fields = Vec::new();
    bound.visit_fields(&mut |name, value| fields.push((name, value)));
    assert_eq!(
        fields,
        [("kind", FieldValue::Leaf), ("offset", FieldValue::Leaf)]
    );
    assert_eq!(fields, bound.fields());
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
fn corpus_round_trip() {
    let index = vectors::ast_dump("index.jsonl");
    let mut count = 0;
    let mut failures = Vec::new();
    for line in index.lines() {
        let start = line.find("\"dump\": \"").expect("dump key") + 9;
        let end = start + line[start..].find('"').expect("dump end");
        count += 1;
        let name = &line[start..end];
        if let Err(error) = round_trip(name, &vectors::ast_dump(name)) {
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
fn a_number_with_a_dot_is_its_digits() {
    let document = |digits: &str| {
        format!(
            "{{\"pietto-ast\":1,\"root\":{{\"$\":\"LiteralExpr\",\"span\":[null,1,1,1,2,0],\"value\":{{\"decimal\":{digits}}}}}}}\n"
        )
    };
    for digits in [
        "0.10",
        "0.1",
        "1000.0001",
        "0.00000000000000000000000000001",
    ] {
        let text = document(&format!("\"{digits}\""));
        assert_eq!(round_trip(digits, &text), Ok(()));
    }
    // Digits that no literal writes back, and a number in place of the digits.
    for digits in ["\"00.1\"", "\"1e2\"", "\".5\"", "\"nan\"", "\"\"", "0.1"] {
        assert!(decode_document(&document(digits)).is_err(), "{digits}");
    }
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
    let mut staged = ast.clone();
    staged.share_argument(name, copy);
    let staged_copy = staged
        .replace_children(name.raw(), &mut |_, id| id)
        .expect("copy");
    let bare = Expr::of(&staged, staged_copy).expect("expression");
    assert!(staged.inlined_arguments(bare).is_empty());
    let offset = ast.append(staged);
    let shared = Expr::of(&ast, name.raw().rebased(offset)).expect("expression");
    assert_eq!(ast.inlined_arguments(shared), ast.inlined_arguments(copy));
    assert!(ast.inlined_arguments(name).is_empty());
    assert_eq!(
        encode_document(&ast, Some(script.raw())).expect("encode"),
        before
    );
}

#[test]
fn replacement_source_survives_copy_and_append() {
    use pietto_ast::ast_nodes::{Ast, LiteralExpr, LiteralValue, Span};

    let mut ast = Ast::new();
    let literal = LiteralExpr {
        span: Span {
            path: None,
            line: 1,
            column: 1,
            end_line: 1,
            end_column: 2,
            occurrence: 0,
        },
        value: LiteralValue::Int(1_i64.into()),
    };
    let source = ast.push_checked(literal.clone()).expect("source");
    let same = ast.push_checked(literal).expect("same spelling and span");
    let mut image = ast.clone();
    let bound = image
        .replace_literal(source, LiteralValue::Int(i64::MIN.into()))
        .expect("replace");
    assert_eq!(image.replaced_literal(bound.raw()), Some(source));
    assert_eq!(image.replaced_literal(same.raw()), None);
    let copy = image
        .replace_children(bound.raw(), &mut |_, id| id)
        .expect("copy");
    assert_eq!(image.replaced_literal(copy), Some(source));
    let offset = ast.append(image);
    assert_eq!(
        ast.replaced_literal(copy.rebased(offset)),
        Some(source.rebased(offset))
    );
    assert_eq!(ast.replaced_literal(source.raw()), None);
    assert_eq!(ast.replaced_literal(same.raw().rebased(offset)), None);
}

#[test]
fn a_literal_keeps_the_place_it_is_declared_at() {
    use pietto_ast::ast_nodes::{Ast, Id, LiteralExpr, LiteralValue, Span};

    let at = |line, occurrence| Span {
        path: None,
        line,
        column: 1,
        end_line: line,
        end_column: 2,
        occurrence,
    };
    let mut ast = Ast::new();
    let body = ast.push(LiteralExpr {
        span: at(1, 0),
        value: LiteralValue::Int(1_i64.into()),
    });
    let mut moved = |literal: Id<LiteralExpr>, span| {
        let copy = ast.replace_span(literal.raw(), span).expect("a copy");
        ast.cast::<LiteralExpr>(copy).expect("a literal")
    };
    let copy = moved(body, at(1, 1));
    let call = moved(copy, at(5, 2));
    let nested = moved(call, at(9, 3));
    let bound = ast
        .replace_literal(nested, LiteralValue::Int(7_i64.into()))
        .expect("replace");
    let mut merged = Ast::new();
    let offset = merged.append(ast.clone());
    for literal in [call, nested, bound] {
        assert_eq!(ast.declared_places(literal), [at(1, 0)]);
        assert_eq!(merged.declared_places(literal.rebased(offset)), [at(1, 0)]);
    }
    // A copy of the text at its own place has moved nowhere.
    assert!(ast.declared_places(body).is_empty());
}

#[test]
fn a_member_survives_copy_and_append() {
    use pietto_ast::ast_nodes::{Ast, DottedNameExpr, NameExpr, Span};

    let span = Span {
        path: None,
        line: 1,
        column: 1,
        end_line: 1,
        end_column: 4,
        occurrence: 0,
    };
    let mut ast = Ast::new();
    let member = ast.push(DottedNameExpr {
        span: span.clone(),
        parts: vec!["o".to_owned(), "f".to_owned()],
    });
    let name = "f".to_owned();
    let field = ast.push(NameExpr { span, name });
    assert_eq!(ast.member(field.raw()), None);
    ast.note_member(field.raw(), member.raw());
    let copy = (ast.replace_children(field.raw(), &mut |_, id| id)).expect("copy");
    let mut merged = ast.clone();
    let offset = merged.append(ast);
    for read in [field.raw(), copy] {
        assert_eq!(merged.member(read), Some(member.raw()));
        assert_eq!(
            merged.member(read.rebased(offset)),
            Some(member.raw().rebased(offset))
        );
    }
    assert_eq!(merged.member(member.raw()), None);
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
