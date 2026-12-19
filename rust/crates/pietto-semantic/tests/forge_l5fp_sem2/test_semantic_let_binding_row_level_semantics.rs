//! `tests/test_semantic_let_binding_row_level_semantics.py`: the let inline
//! expansion limit names the binding that passes it by itself.

use pietto_semantic::semantic::analyzer::analyze;
use pietto_semantic::semantic::modern_inputs::normalize_query_names;

use crate::forge::parse;

const SOURCE_PREFIX: &str = "shape Order:\n    id: Int\n    amount: Int\n    tax: Int | None\n    status: Text\n\
source orders: Order = postgres.table(\"orders\")\n";

/// tests/test_semantic_let_binding_row_level_semantics.py::test_let_inline_expansion_names_a_binding_past_the_limit_by_itself
///
/// inject (stub): Python lowers `_MAX_INLINE_LEVELS` to 8 with
/// `monkeypatch`; Rust's limits are consts with no seam, so the port takes
/// the public route l5tsem3 took for the Python test: one binding past the
/// real 100000-node limit by itself (5264 `coalesce` arguments of 19 nodes),
/// read by a second binding, and the diagnostic names the first.
#[test]
fn test_let_inline_expansion_names_a_binding_past_the_limit_by_itself() {
    let chain = ["amount"; 10].join(" + ");
    let source = format!(
        "{SOURCE_PREFIX}query chained:\n    from orders\n    let c = coalesce({})\n    let d = c + 1\n    select:\n        y = d\n",
        vec![chain; 5264].join(", ")
    );
    let (mut ast, script) = parse(&source, "let_semantics.pietto");
    let (script, naming) = normalize_query_names(&mut ast, script, &[], None);
    assert!(naming.is_empty(), "{naming:?}");
    let result = analyze(&mut ast, script, None);
    let found: Vec<_> = result
        .diagnostics
        .iter()
        .map(|d| (d.code.as_str(), d.message.as_str()))
        .collect();
    assert_eq!(
        found,
        [(
            "PIE-S2328",
            Some(
                "Expression exceeds the single-file let inline expansion limit of 100000 expression nodes after \
                 inlining the let bindings it reads (first at let binding c)",
            ),
        )]
    );
}

/// tests/test_semantic_let_binding_row_level_semantics.py::test_let_inline_expansion_count_does_not_wrap_in_a_def_argument
///
/// When a def argument reads a binding, a second walk writes every binding and adds up the
/// counts of its reads. Each binding here reads the one before twice, so the count of v62 is
/// 2**63: with overflow checks, as this test is built, that sum panicked, also when the
/// argument read only the first binding.
#[test]
fn test_let_inline_expansion_count_does_not_wrap_in_a_def_argument() {
    let lets: String = (1..=62)
        .map(|k| format!("    let v{k} = v{} and v{}\n", k - 1, k - 1))
        .collect();
    for (read, expected) in [
        ("v0", None),
        (
            "v62",
            Some(
                "Expression exceeds the single-file let inline expansion limit of 100000 expression nodes after \
                 inlining the let bindings it reads (first at let binding v15)",
            ),
        ),
    ] {
        let source = format!(
            "{SOURCE_PREFIX}def keep(flag: Bool | None) -> Bool | None:\n    return flag\n\n\
             query chained:\n    from orders\n    let v0 = amount > 0\n{lets}    where keep({read})\n    select:\n        id\n"
        );
        let (mut ast, script) = parse(&source, "let_semantics.pietto");
        let (script, naming) = normalize_query_names(&mut ast, script, &[], None);
        assert!(naming.is_empty(), "{naming:?}");
        let result = analyze(&mut ast, script, None);
        let found: Vec<_> = result
            .diagnostics
            .iter()
            .map(|d| (d.code.as_str(), d.message.as_str()))
            .collect();
        let wanted: Vec<_> = expected
            .into_iter()
            .map(|message| ("PIE-S2328", Some(message)))
            .collect();
        assert_eq!(found, wanted, "{read}");
    }
}
