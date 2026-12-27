//! The parse depth bound (blueprint 3.5, PIE-P1000 "Parser recursion limit
//! exceeded"): for nests in each syntactic context, the deepest one the Rust
//! parse accepts is the largest 0.2.3 accepts on CPython 3.13.13 in a cold
//! process (`stage2/prep/syntaxdepth/diff.py`), or, in an R-CPY row, less; a
//! refusal is the oracle's PIE-P1000 at the declaration's start, and a
//! 99,000-term flat chain, which the oracle accepts, parses on the parse
//! thread's stack (release builds; 10,000 terms in a debug build).

use pietto_diag::errors::StrOrPath;
use pietto_syntax::parser_api::{on_parse_stack, parse_source};

const RECURSION: &str = "Parser recursion limit exceeded while processing source.";

const HEAD: &str = "shape Row:\n    id: Int\n    flag: Bool | None\n\n";

/// `stage2/prep/syntaxdepth/shapes.py`'s sites: where the nest stands.
fn site(site: &str, e: &str) -> String {
    let t = "table result:\n    from rows\n";
    let q = "query result:\n    from rows\n";
    let body = match site {
        "sel" => format!("{t}    select:\n        v = {e}\n"),
        "agg" => format!("{q}    select:\n        s = sum({e})\n"),
        "order" => format!("{q}    select:\n        id\n    order by:\n        {e}\n"),
        "part" => format!(
            "{q}    select:\n        id\n        r = row_number() window(partition by {e} order by id)\n"
        ),
        "word" => {
            format!("{q}    select:\n        id\n        r = row_number() window(order by {e})\n")
        }
        "where" => format!("{t}    where {e}\n    select:\n        id\n"),
        "on" => format!(
            "{q}    let r = rows\n    inner join r on rows.id == r.id and {e}\n    select:\n        a = rows.id\n"
        ),
        "letv" => format!("{q}    let k = {e}\n    select:\n        v = k\n"),
        "having" => format!(
            "{q}    group by:\n        id\n    select:\n        id\n        c = count()\n    having:\n        {e}\n"
        ),
        "qualify" => format!(
            "{t}    select:\n        id\n        r = row_number() window(order by id)\n    qualify:\n        {e}\n"
        ),
        "fensure" => format!("shape S:\n    a: Int ensure {e}\n"),
        "def" => format!("def f(p: Decimal({e})) -> Int: return 1\n"),
        "type" => format!("type Money = Decimal({e})\n"),
        _ => unreachable!("{site}"),
    };
    format!("{HEAD}{body}")
}

/// `shapes.py`'s kinds: a construct nested n times; `w-` wraps it in a
/// call, `a-` in `any(...)`, `c-` in `abs(...)`, `w-` in a window call.
fn nest(kind: &str, n: usize) -> String {
    let r = |s: &str, k: usize| s.repeat(k);
    if let Some((wrap, inner)) = kind.split_once('-') {
        let e = nest(inner, n);
        return match wrap {
            "a" => format!("any({e} for c in rows)"),
            "c" => format!("abs({e})"),
            "w" => format!("sum({e}) window(order by id)"),
            _ => unreachable!("{wrap}"),
        };
    }
    match kind {
        "neg" => format!("{}id", r("- ", n)),
        "not" => format!("{}id == 1", r("not ", n)),
        "cond" => format!("{}id", r("id if id == 1 else ", n)),
        "abs" => format!("{}id{}", r("abs(", n), r(")", n)),
        "coalesce" => format!("{}id{}", r("coalesce(", n), r(", 1)", n)),
        "paren" => format!("{}id{}", r("(", n), r(")", n)),
        "rplus" => format!("{}id{}", r("id + (", n - 1), r(")", n - 1)),
        "inl" => format!("{}id{}", r("id in (", n), r(")", n)),
        "negany" => format!("{}any(id for c in rows)", r("- ", n)),
        "negord" => format!("{}first(id, order by id, id)", r("- ", n)),
        "ordneg" => format!("first(id, order by id, {}id)", r("- ", n)),
        "negfb" => format!(
            "{}first_value(id) window(order by id rows between current row and current row) > 0",
            r("- ", n)
        ),
        _ => unreachable!("{kind}"),
    }
}

/// (site, kind, the largest n 0.2.3 accepts, the largest Rust accepts: less
/// only in an R-CPY row). One row per mechanism that refuses: the builder's
/// visits per context, ANTLR's long predictions (a window item, a qualify call,
/// `any(...)`, arguments after ORDER BY, a function or type signature) and the
/// parser's nesting.
const CONTEXTS: &[(&str, &str, usize, usize)] = &[
    ("sel", "neg", 323, 323),
    ("sel", "cond", 241, 241),
    ("order", "cond", 240, 240),
    ("order", "c-cond", 239, 239),
    // 0.2.3 accepts 239: a window on one line stood one rule deeper there than in an expression.
    ("part", "cond", 240, 240),
    ("word", "cond", 240, 240),
    ("where", "not", 242, 242),
    ("on", "not", 241, 241),
    ("letv", "neg", 324, 324),
    ("having", "neg", 323, 323),
    ("qualify", "neg", 324, 324),
    ("qualify", "not", 241, 241),
    ("qualify", "negfb", 318, 318),
    ("agg", "neg", 304, 304),
    ("agg", "cond", 182, 182),
    ("sel", "w-neg", 304, 304),
    ("qualify", "c-neg", 301, 301),
    ("sel", "a-neg", 301, 301),
    ("sel", "negany", 224, 224),
    ("fensure", "negany", 221, 221),
    ("sel", "ordneg", 294, 294),
    ("sel", "negord", 227, 227),
    ("agg", "negord", 225, 225),
    ("def", "neg", 304, 304),
    ("type", "neg", 304, 304),
    // R-CPY: the parser's nesting bound keeps room for ANTLR's other predictions.
    ("sel", "paren", 91, 85),
    ("sel", "abs", 83, 77),
    ("sel", "coalesce", 83, 77),
    ("sel", "rplus", 92, 86),
    ("sel", "inl", 161, 141),
    // R-CPY: a full-context climb out of `any(...)` counted two frames high.
    ("type", "negany", 225, 224),
];

fn refused(source: &str) -> bool {
    let result = parse_source(
        source,
        Some(StrOrPath::Str(&pyvalue::PyStr::from("probe.pietto"))),
    );
    match result.diagnostics.as_slice() {
        [only] if only.message == RECURSION => {
            assert_eq!((only.location.line, only.location.column), (5, 1));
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
fn rust_refuses_where_the_oracle_does() {
    let mut wrong = Vec::new();
    for &(at, kind, oracle, rust) in CONTEXTS {
        let source = |n| site(at, &nest(kind, n));
        if refused(&source(rust)) || !refused(&source(rust + 1)) || !refused(&source(oracle + 1)) {
            wrong.push(format!("{at}.{kind}"));
        }
    }
    assert!(wrong.is_empty(), "edges moved: {wrong:?}");
}

/// The parses of one run share its thread, whose stack takes what that of a parse alone does.
#[test]
fn a_run_of_parses_goes_as_deep_as_each_alone() {
    let terms = if cfg!(debug_assertions) {
        10_000
    } else {
        99_000
    };
    let chain = format!(
        "table t:\n    from r\n    select:\n        v = id{}\n",
        " + 1".repeat(terms)
    );
    let sources = [chain.as_str(), "table t:\n    from\n", chain.as_str()];
    let found = on_parse_stack(|| sources.map(|source| parse_source(source, None)));
    for (source, found) in sources.iter().zip(&found) {
        let alone = parse_source(source, None);
        assert_eq!(found.ast.is_some(), alone.ast.is_some());
        assert_eq!(found.diagnostics, alone.diagnostics);
    }
    assert!(found[0].ast.is_some() && found[1].ast.is_none());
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
    let chain = format!("{}id", "id + ".repeat(terms));
    let result = parse_source(
        &site("sel", &chain),
        Some(StrOrPath::Str(&pyvalue::PyStr::from("probe.pietto"))),
    );
    assert!(result.ast.is_some(), "{:?}", result.diagnostics);
}

/// The deepest rule nesting of each row's source at the oracle's last
/// accepted n and first refused n (a calibration aid for `MAX_RULE_DEPTH`).
#[test]
#[ignore = "a calibration aid"]
fn rule_depths() {
    use pietto_syntax::cst::NO_PARENT;
    use pietto_syntax::parser::parse;
    use pietto_syntax::parser_api::{_parse_source, Reading};
    for &(at, kind, oracle, _) in CONTEXTS {
        let depths: Vec<usize> = [oracle, oracle + 1]
            .iter()
            .map(|&n| {
                let outcome = _parse_source(None, site(at, &nest(kind, n)), None, Reading::MODERN);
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
        eprintln!("{at}.{kind}: oracle {oracle}, rule depth {depths:?}");
    }
}

/// Calibration aid: prints `<file> accepted|refused` for every source in
/// `PIETTO_DEPTH_DIR` (stage2/prep/syntaxdepth writes `<shape>-<n>.pietto`).
#[test]
#[ignore = "a calibration aid"]
fn outcomes_of_dir() {
    let dir = std::env::var("PIETTO_DEPTH_DIR").expect("PIETTO_DEPTH_DIR");
    let mut paths: Vec<_> = std::fs::read_dir(dir)
        .expect("a directory")
        .map(|entry| entry.expect("an entry").path())
        .collect();
    paths.sort();
    for path in paths {
        let text = std::fs::read_to_string(&path).expect("UTF-8 source");
        let result = parse_source(
            &text,
            Some(StrOrPath::Str(&pyvalue::PyStr::from("probe.pietto"))),
        );
        let refused = result.diagnostics.iter().any(|d| d.message == RECURSION);
        assert!(
            refused || result.ast.is_some(),
            "{path:?}: {:?}",
            result.diagnostics
        );
        println!(
            "OUTCOME {} {}",
            path.file_stem().unwrap().to_string_lossy(),
            if refused { "refused" } else { "accepted" }
        );
    }
}

/// Calibration aid (stage2/prep/syntaxdepth/vcompare.py): the builder's frames at every
/// visit of each source listed in `PIETTO_VISIT_LIST`, as JSON lines in
/// `PIETTO_VISIT_OUT` (compare with stage2/prep/syntaxdepth/bvisit.py).
#[test]
#[ignore = "a calibration aid"]
fn visit_frames() {
    use pietto_syntax::ast_builder::{TRACE, TRACING};
    use pietto_syntax::tokens::RULES;
    use std::fmt::Write as _;
    let list = std::fs::read_to_string(std::env::var("PIETTO_VISIT_LIST").unwrap()).unwrap();
    let mut out = String::new();
    TRACING.store(true, std::sync::atomic::Ordering::Relaxed);
    for path in list.lines() {
        let bytes = std::fs::read(path).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        TRACE.lock().unwrap().clear();
        let _ = parse_source(
            &text,
            Some(StrOrPath::Str(&pyvalue::PyStr::from("probe.pietto"))),
        );
        let visits: Vec<String> = TRACE
            .lock()
            .unwrap()
            .iter()
            .map(|(start, rule, frames)| {
                format!("[{start},\"{}\",{frames}]", RULES[*rule as usize])
            })
            .collect();
        writeln!(
            out,
            "{{\"path\":{path:?},\"visits\":[{}]}}",
            visits.join(",")
        )
        .unwrap();
    }
    std::fs::write(std::env::var("PIETTO_VISIT_OUT").unwrap(), out).unwrap();
}

/// Calibration aid (stage2/prep/syntaxdepth/kcal.py): every long prediction's frames for each source in
/// `PIETTO_DEPTH_DIR` (`FRAMES <file> <rule> <start> <frames>`).
#[test]
#[ignore = "a calibration aid"]
fn prediction_frames_of_dir() {
    use pietto_syntax::frames::prediction_frames;
    use pietto_syntax::parser::parse;
    use pietto_syntax::parser_api::{_parse_source, Reading};
    use pietto_syntax::tokens::RULES;
    let dir = std::env::var("PIETTO_DEPTH_DIR").expect("PIETTO_DEPTH_DIR");
    let mut paths: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    paths.sort();
    for path in paths {
        let text = std::fs::read_to_string(&path).unwrap();
        let outcome = _parse_source(None, text, None, Reading::MODERN);
        let tokens = outcome.ptoks.expect("tokens");
        let (nodes, _, ok) = parse(&tokens, 0, true);
        for (rule, start, frames, past) in prediction_frames(&nodes, &tokens, ok) {
            println!(
                "FRAMES {} {} {start} {frames} {past}",
                path.file_stem().unwrap().to_string_lossy(),
                RULES[rule as usize]
            );
        }
    }
}
