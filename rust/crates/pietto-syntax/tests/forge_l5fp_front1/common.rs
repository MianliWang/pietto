//! Helpers of lane l5fp-front1's parser ports beyond the front kit (`forge/mod.rs`).

use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, AstError, AstErrorKind, NodeId, Script, Span};
use pietto_diag::errors::StrOrPath;
use pietto_syntax::parser_api::{ParseResult, parse_source};
use pyvalue::PyStr;

/// `parse_source(source, path=path)`, which must parse without a diagnostic.
pub fn parsed(source: &str, path: Option<&str>) -> ParseResult {
    let path = path.map(PyStr::from);
    let result = parse_source(source, path.as_ref().map(StrOrPath::Str));
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    assert!(result.ast.is_some());
    result
}

/// `result.ast`.
pub fn script(result: &ParseResult) -> &Script {
    result.nodes.get(result.ast.expect("an AST"))
}

/// A node and everything under it as `pietto-ast-1` text: equal exactly when the Python
/// dataclasses compare equal (spans included).
pub fn value(ast: &Ast, raw: NodeId) -> String {
    pietto_ast::codec::encode_document(ast, Some(raw)).expect("an encodable node")
}

fn spans() -> regex::Regex {
    regex::Regex::new(r#"\[(null|"(?:[^"\\]|\\.)*"),(\d+),(\d+),(\d+),(\d+),\d+\]"#)
        .expect("a pattern")
}

/// `_pietto_parser_layout.layout_free(result.ast)`: the tree with every span removed.
pub fn layout_free(result: &ParseResult) -> String {
    let text = value(&result.nodes, result.ast.expect("an AST").raw());
    spans().replace_all(&text, "null").into_owned()
}

/// The node with every span at its written occurrence 0 (`_as_written`).
pub fn as_written(ast: &Ast, raw: NodeId) -> String {
    spans()
        .replace_all(&value(ast, raw), "[$1,$2,$3,$4,$5,0]")
        .into_owned()
}

/// `Span(path=path, line=..., column=..., end_line=..., end_column=...)`.
pub fn span(path: &str, line: u32, column: u32, end_line: u32, end_column: u32) -> Span {
    Span {
        path: Some(Arc::new(PyStr::from(path))),
        line,
        column,
        end_line,
        end_column,
        occurrence: 0,
    }
}

/// `pytest.raises(Kind, match=pattern)` around a node constructor.
pub fn assert_ast_err<T: std::fmt::Debug>(
    result: Result<T, AstError>,
    kind: AstErrorKind,
    pattern: &str,
) {
    let error = result.expect_err("no exception raised");
    assert_eq!(error.kind, kind, "{error:?}");
    assert!(
        regex::Regex::new(pattern)
            .expect("a pattern")
            .is_match(error.message),
        "{error:?} does not match {pattern:?}"
    );
}

/// `hash(value)`.
pub fn hash_of(value: &impl std::hash::Hash) -> u64 {
    use std::hash::{DefaultHasher, Hasher};
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}
