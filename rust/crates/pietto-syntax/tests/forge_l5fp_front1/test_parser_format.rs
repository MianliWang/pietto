use pietto_syntax::parser_api::{ParseResult, parse_source};
use pietto_syntax::source_format::format_source;

use crate::forge_l5fp_front1::common::layout_free;
use crate::forge_l5fp_front1::format_cases::{ONE_SPELLING, WHITESPACE_ONLY};

fn codes(result: &ParseResult) -> Vec<String> {
    result
        .diagnostics
        .iter()
        .map(|item| item.code.to_string())
        .collect()
}

/// `layout_free(result.ast, ascending=True)`: an explicit `asc` reads as the omitted direction.
fn ascending(result: &ParseResult) -> String {
    layout_free(result).replace(r#""direction":"asc""#, r#""direction":null"#)
}

/// `before` formats to `after` (and `after` to itself), and both build one layout-free AST
/// with the same diagnostic codes.
fn assert_formats(id: &str, before: &str, after: &str, layout: fn(&ParseResult) -> String) {
    let result = format_source(before, None).expect("not refused");
    assert_eq!(result.source.as_deref(), Some(after), "{id}");
    assert_eq!(result.changed(), after != before, "{id}");
    let again = format_source(after, None).expect("not refused");
    assert_eq!(again.source.as_deref(), Some(after), "{id}");
    let (parsed, reparsed) = (parse_source(before, None), parse_source(after, None));
    assert_eq!(layout_free(&reparsed), layout(&parsed), "{id}");
    assert_eq!(codes(&reparsed), codes(&parsed), "{id}");
}

/// tests/test_parser_format.py::test_formatting_changes_only_the_whitespace_between_tokens
#[test]
fn test_formatting_changes_only_the_whitespace_between_tokens() {
    assert_formats(
        "grouped relationship roles",
        "relationship same(a,b:Order,c:Order): a.id==b.id\n",
        "relationship same(a, b: Order, c: Order): a.id == b.id\n",
        layout_free,
    );
    for (id, before, after) in WHITESPACE_ONLY {
        assert_formats(id, before, after, layout_free);
    }
}

/// tests/test_parser_format.py::test_formatting_writes_one_spelling_of_strings_lists_and_order
#[test]
fn test_formatting_writes_one_spelling_of_strings_lists_and_order() {
    for (id, before, after) in ONE_SPELLING {
        assert_formats(id, before, after, ascending);
    }
}
