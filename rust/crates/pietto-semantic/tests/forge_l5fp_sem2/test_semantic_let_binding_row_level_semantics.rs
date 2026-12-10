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
