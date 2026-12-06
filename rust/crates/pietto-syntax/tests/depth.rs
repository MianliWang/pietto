//! The parse depth bound (blueprint 3.5): for each construct of
//! `tools/syntax/depth_probe.py`, the deepest nesting the Rust parse accepts is
//! at most the oracle's (it only over-refuses; the band is R-CPY), a refusal
//! is the oracle's PIE-P1000 at the declaration's start, and a 99,000-term
//! flat chain, which the oracle accepts, parses on the parse thread's stack
//! (release builds; 10,000 terms in a debug build).

use pietto_diag::errors::StrOrPath;
use pietto_syntax::parser_api::parse_source;

const RECURSION: &str = "Parser recursion limit exceeded while processing source.";

type Nest = fn(usize) -> String;

/// (construct, nesting, the largest n the oracle accepts: depth_probe.py on 191f0eed).
const CONSTRUCTS: &[(&str, Nest, usize)] = &[
    (
        "parens",
        |n| format!("{}x{}", "(".repeat(n), ")".repeat(n)),
        97,
    ),
    ("minus", |n| format!("{}x", "- ".repeat(n)), 323),
    ("not", |n| format!("{}x", "not ".repeat(n)), 242),
    (
        "call",
        |n| format!("{}x{}", "abs(".repeat(n), ")".repeat(n)),
        88,
    ),
    (
        "conditional",
        |n| format!("{}x", "x if x else ".repeat(n)),
        242,
    ),
    (
        "in-list",
        |n| format!("{}x{}", "x in (".repeat(n), ")".repeat(n)),
        161,
    ),
    (
        "paren-plus",
        |n| format!("{}x{}", "(x + ".repeat(n), ")".repeat(n)),
        97,
    ),
];

fn source(expression: &str) -> String {
    format!("shape s:\n    a: Int\n\nquery q:\n    from t\n    select:\n        y = {expression}\n")
}

fn refused(expression: &str) -> bool {
    let result = parse_source(
        &source(expression),
        Some(StrOrPath::Str(&pyvalue::PyStr::from("probe.pietto"))),
    );
    match result.diagnostics.as_slice() {
        [only] if only.message == RECURSION => {
            assert_eq!((only.location.line, only.location.column), (4, 1));
            assert!(result.ast.is_none());
            true
        }
        diagnostics => {
            assert!(result.ast.is_some(), "{diagnostics:?}");
            false
        }
    }
}

#[test]
fn rust_accepts_no_deeper_than_the_oracle() {
    let mut report = Vec::new();
    let mut deeper = Vec::new();
    for (name, nest, oracle) in CONSTRUCTS {
        let (mut low, mut high) = (0, 4 * oracle);
        assert!(!refused(&nest(low)), "{name}: refused at 0");
        assert!(refused(&nest(high)), "{name}: accepted {high}");
        while high - low > 1 {
            let middle = (low + high) / 2;
            if refused(&nest(middle)) {
                high = middle;
            } else {
                low = middle;
            }
        }
        report.push(format!("{name}: rust {low}, oracle {oracle}"));
        if low > *oracle {
            deeper.push(*name);
        }
    }
    eprintln!("{}", report.join("\n"));
    assert!(
        deeper.is_empty(),
        "accepted deeper than the oracle: {deeper:?}"
    );
}

#[test]
fn a_long_flat_chain_parses() {
    // The AST value and codec recurse with the chain; a debug build's frames
    // are larger than the parse thread holds at 99,000 levels.
    let terms = if cfg!(debug_assertions) {
        10_000
    } else {
        99_000
    };
    let chain = format!("{}x", "x + ".repeat(terms));
    let result = parse_source(
        &source(&chain),
        Some(StrOrPath::Str(&pyvalue::PyStr::from("probe.pietto"))),
    );
    assert!(result.ast.is_some(), "{:?}", result.diagnostics);
}

/// The deepest rule nesting of each construct's source at the oracle's last
/// accepted n and first refused n (a calibration aid for `MAX_RULE_DEPTH`).
#[test]
#[ignore = "a calibration aid"]
fn rule_depths() {
    use pietto_syntax::cst::NO_PARENT;
    use pietto_syntax::parser::parse;
    use pietto_syntax::parser_api::{_parse_source, Reading};
    for (name, nest, oracle) in CONSTRUCTS {
        let depths: Vec<usize> = [*oracle, oracle + 1]
            .iter()
            .map(|&n| {
                let outcome = _parse_source(None, source(&nest(n)), false, Reading::MODERN);
                let tokens = outcome.ptoks.expect("tokens");
                let (nodes, _, _) = parse(&tokens, 0, true);
                (0..nodes.len())
                    .map(|mut i| {
                        let mut depth = 0;
                        while nodes[i].parent != NO_PARENT {
                            i = nodes[i].parent as usize;
                            depth += 1;
                        }
                        depth
                    })
                    .max()
                    .unwrap_or(0)
            })
            .collect();
        eprintln!("{name}: oracle {oracle}, rule depth {depths:?}");
    }
}
