//! Debugging aid: the H1 pass's failures for one source, to set beside
//! `probes/h1/scripts/trace_antlr.py` on the oracle.
//! `PIETTO_H1_TREE=1` also prints the recovered tree.
//! `PIETTO_H1_SOURCE=<file> cargo test -p pietto-syntax --test integration h1_trace:: -- --ignored --nocapture`

use pietto_syntax::cst::Ch;
use pietto_syntax::parser::parse_h1;
use pietto_syntax::parser_api::_parse_source;
use pietto_syntax::tokens::{RULES, SYMBOLIC};

#[test]
#[ignore = "a debugging aid: needs PIETTO_H1_SOURCE"]
fn trace() {
    let file = std::env::var("PIETTO_H1_SOURCE").expect("PIETTO_H1_SOURCE");
    let source = std::fs::read_to_string(&file).expect("a UTF-8 source");
    let outcome = _parse_source(
        None,
        source.clone(),
        false,
        pietto_syntax::parser_api::Reading::MODERN,
    );
    for d in pietto_syntax::parser_api::parse_source(&source, None)
        .diagnostics
        .iter()
    {
        println!("FINAL {}", d.repr());
    }
    let tokens = outcome.ptoks.expect("the source reaches the parser");
    let name = |i: usize| {
        let t = &tokens[i];
        let ty = SYMBOLIC.get(usize::from(t.ty)).copied().unwrap_or("EOF");
        format!("#{i}:{ty}'{}'@{}:{}", t.text(&outcome.src), t.line, t.col)
    };
    let rule = |r: u16| RULES.get(usize::from(r)).copied().unwrap_or("-");
    let (nodes, fails, _) = parse_h1(&tokens);
    if std::env::var_os("PIETTO_H1_TREE").is_some() {
        // The recovered tree: each rule with the tokens it holds directly.
        let mut pending = vec![(0usize, 0usize)];
        while let Some((n, depth)) = pending.pop() {
            let node = &nodes[n];
            let mut line = format!("{}{}", "  ".repeat(depth), rule(node.rule));
            for kid in &node.kids {
                if let Ch::T(k) = kid {
                    line.push(' ');
                    line.push_str(&name(*k as usize));
                }
            }
            println!("{line}");
            for kid in node.kids.iter().rev() {
                if let Ch::N(k) = kid {
                    pending.push((*k as usize, depth + 1));
                }
            }
        }
    }
    for f in fails {
        println!(
            "{:?} at {} start {} rule {} parent {} expected {:?}",
            f.kind,
            name(f.at),
            name(f.start),
            rule(f.ctx),
            rule(f.parent_ctx),
            f.expected
                .members()
                .iter()
                .map(|t| SYMBOLIC.get(usize::from(*t)).copied().unwrap_or("EOF"))
                .collect::<Vec<_>>()
        );
    }
}
