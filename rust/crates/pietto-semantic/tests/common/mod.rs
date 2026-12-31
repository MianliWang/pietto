//! Shared by the corpus fact tests: the `@ <dump>` fact files the
//! `tools/semantic/dump_*.py` oracle tools write, and span text.
#![allow(dead_code)]

use std::collections::BTreeMap;

use pietto_ast::ast_nodes::{Ast, FieldValue, NodeId, Span};
use pietto_ast::codec::decode_document;

#[path = "../../../pietto-ast/tests/vectors/mod.rs"]
pub mod vectors;

pub fn span(span: &Span) -> String {
    format!(
        "{}:{}:{}:{}:{}",
        span.line, span.column, span.end_line, span.end_column, span.occurrence
    )
}

pub fn sp(ast: &Ast, raw: NodeId) -> String {
    span(ast.node(raw).span().expect("a Node"))
}

/// Every node under `root`, as the oracle tools' `nodes()` lists them (order irrelevant: facts are sorted).
pub fn walk(ast: &Ast, root: NodeId) -> Vec<NodeId> {
    fn visit(ast: &Ast, value: &FieldValue, found: &mut Vec<NodeId>) {
        match value {
            FieldValue::Leaf => {}
            FieldValue::Node(raw) => {
                found.push(*raw);
                for (_, field) in ast.fields(*raw) {
                    visit(ast, &field, found);
                }
            }
            FieldValue::Tuple(items) => items.iter().for_each(|item| visit(ast, item, found)),
        }
    }
    let mut found = Vec::new();
    visit(ast, &FieldValue::Node(root), &mut found);
    found
}

/// Compare `facts(ast, root)` with the oracle's lines for every source the fact file lists
/// (`facts_var`, else the in-tree recording `vector`).
pub fn check_corpus(
    facts_var: &str,
    vector: &str,
    facts: impl Fn(&mut Ast, NodeId) -> Vec<String>,
) {
    let oracle = vectors::oracle_text(facts_var, vector);
    let mut expected: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut current = "";
    for line in oracle.lines() {
        if let Some(dump) = line.strip_prefix("@ ") {
            current = dump;
            expected.entry(dump).or_default();
        } else {
            expected
                .get_mut(current)
                .expect("a source line first")
                .push(line);
        }
    }
    let (mut lines, mut failures) = (0, Vec::new());
    for (dump, want) in &expected {
        let (mut ast, root) = decode_document(&vectors::ast_dump(dump)).expect("decode");
        let mut got = facts(&mut ast, root.expect("an AST"));
        got.sort();
        lines += want.len();
        if got != *want {
            let first = got.iter().zip(want.iter()).find(|(g, w)| g != w);
            failures.push(format!(
                "{dump}: {} vs {} lines; first difference {first:?}",
                got.len(),
                want.len()
            ));
        }
    }
    println!(
        "{} of {} sources agree ({lines} fact lines)",
        expected.len() - failures.len(),
        expected.len()
    );
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures[..failures.len().min(8)].join("\n")
    );
}

/// Whether a script divides a Decimal, whose quotient the oracle gave no type, or rounds an average
/// twice, of which it did not warn: its answers are in `tests/test_semantic_decimal_*.py`.
pub fn divides_a_decimal(script: &str) -> bool {
    [
        "examples/queries/aggregate_composition.pietto",
        "inline/18b68b4af540dd31",
        "inline/1e22449d04f46ede",
        "inline/2cca41ebd5eaa4ca",
        "inline/2fb77029c2146694",
        "inline/6428a08f5891e943",
        "inline/8e9b02cc381f337a",
        "docs/f15afc8c9b21f5a9",
    ]
    .iter()
    .any(|known| script.starts_with(known))
}

/// Whether a script's `having`, window over a computed value or a `let`, or RANGE offset is one that
/// the oracle refused, or refused in other words: the answers since then are in
/// `tests/test_semantic_window_stages.py`.
pub fn windows_over_computed_values(script: &str) -> bool {
    [
        "inline/10b9009b2db8cc4c",
        "inline/218b8d87a07b6b96",
        "inline/21d458c82d97bb4f",
        "inline/29961190f931d1c6",
        "inline/330f8a057bd0c0e4",
        "inline/46e6a3f903fd7f0e",
        "inline/548efecb133a0f01",
        "inline/5703a36beb8fd843",
        "inline/5b91f473d07a4051",
        "inline/5d79029583787e2b",
        "inline/617ce1c6d80fec00",
        "inline/72bc73fceec651d9",
        "inline/7fed701c6a6499c2",
        "inline/89cb0d080a397e9e",
        "inline/8a9f5ce1a89cf920",
        "inline/99765bbcd7be51bd",
        "inline/9cd1ea876cabb761",
        "inline/a028e1d9a3dd87b9",
        "inline/a1cfbea16db65045",
        "inline/b137ccf4497043e3",
        "inline/d2c2f8ac5c186111",
        "inline/d7d27a1c069d6d64",
        "inline/db764b06695e94ae",
        "inline/e1fc02364ea4beeb",
        "inline/e44afe248f5e200d",
        "inline/e481e629f7d33ef2",
        "inline/f3c996dcfe750195",
        "inline/f93dac4f9de07411",
        "project/A_window_frame/range/",
        "project/G_scan_row_domains/partitioned_root/",
        "project/V_window_blocked/offset_range_keys/",
    ]
    .iter()
    .any(|known| script.starts_with(known))
}

/// Whether an output of a script over groups is one that the oracle refused: a conditional or a
/// test over keys and aggregates, a constant beside an aggregate without GROUP BY, or a conditional
/// sum over JOIN rows. The answers since then are in `tests/test_semantic_aggregate_results.py` and
/// `tests/test_semantic_conditional_aggregates.py`.
pub fn computes_over_groups(script: &str) -> bool {
    [
        "inline/1e1fa705ea260bbe",
        "inline/2336b9125b9d542c",
        "inline/24f38ca54acd0c89",
        "inline/2768850c4b9c711e",
        "inline/363ce7f383f9b4fd",
        "inline/701b1867ca06b8e8",
        "inline/7af36c3723a21c27",
        "inline/7e41cdf3b165401f",
        "inline/84ba7a4a3609cbf6",
        "inline/8e568dce6bf33467",
        "inline/a22c91f1d7e8e2a5",
        "inline/b34baead23333e3a",
        "inline/c5e5b401bc275fcc",
        "inline/c786b77361754ab5",
        "inline/c84a4bce51ef7504",
        "inline/cd380030853ec481",
        "inline/d06fb0597f2bf21a",
        "inline/d8328b8446cec6a7",
        "inline/d922d26463f4b525",
        "inline/da06af78186e3982",
        "inline/e2d0ed76ddba3351",
        "inline/ef2ff8cb4725f1b9",
        "inline/fcb0445192c7ee5b",
        "inline/ffd791ceccab8944",
    ]
    .iter()
    .any(|known| script.starts_with(known))
}

/// Whether a script has a `nullif` of three arguments, one of unknown type, which the oracle let
/// pass: the answer since then is in `tests/test_semantic_expressions.py`.
pub fn miscounts_unknown_arguments(script: &str) -> bool {
    script.starts_with("inline/2e5ec1a4a5b297da")
}

/// Whether a script has a `def` body that the oracle did not prove to be never None, or refused in
/// other words: the answers since then are in `tests/test_semantic_inline_functions.py`.
pub fn proves_def_bodies(script: &str) -> bool {
    [
        "inline/0c04661b20bb7044",
        "inline/51e60bd2cec50e43",
        "inline/6df6f48e9d1fbd64",
        "inline/7edba396229ff6c6",
        "inline/c8d609ad72debaf8",
        "inline/df8652c5c7020383",
    ]
    .iter()
    .any(|known| script.starts_with(known))
}

/// `text` with the oracle's words for the test of a value beside an operator, which now names the
/// value too: the error stands at the operator.
pub fn in_old_condition_words(text: &str) -> String {
    let start = "a condition is a test: write `";
    let mut parts = text.split(start);
    let mut old = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        old.push_str(start);
        match part.splitn(4, '`').collect::<Vec<_>>()[..] {
            [test, " for ", value, rest] if test.starts_with(value) => {
                old.push_str(&format!("{test}`{rest}"));
            }
            _ => old.push_str(part),
        }
    }
    old
}

/// `text` with the oracle's words for a refused argument of `count`, which now says what it takes
/// and names a way.
fn in_old_count_words(text: &str) -> String {
    let rule = "Aggregate function count takes a field, fields and constants joined by `+`, `-`, `*`, \
                `%`, `and` and `or`, `lower(...)`, `trim(...)` or `len(...)` of these, or a \
                conditional of these";
    let conditional = "Aggregate function count takes a conditional that reads a field and whose \
                       values are fields, arithmetic of them, constants or None";
    let direct = "Aggregate function count requires a direct field argument; expression arguments are \
               not supported yet";
    let mut text = text.to_owned();
    while let Some(at) = text.find(rule) {
        let rest = &text[at + rule.len()..];
        let ends = ["', location=", "\", location=", "|"];
        let end = (ends.iter().filter_map(|end| rest.find(end)).min()).expect("the message's end");
        let (way, mut rest) = (rest[..end].to_owned(), rest[end..].to_owned());
        // A conditional had its own words, with this way.
        if way.starts_with("; select `v = ") {
            text = format!("{}{conditional}{way}{rest}", &text[..at]);
            continue;
        }
        if let Some(way) = way.strip_prefix("; ") {
            rest = (rest.replacen(&format!("suggestion='{way}'"), "suggestion=None", 1)).replacen(
                &format!("|{way}"),
                "|None",
                1,
            );
        }
        text = format!("{}{direct}{rest}", &text[..at]);
    }
    text
}

/// `text` with the oracle's words for an output over groups that stays refused.
pub fn in_old_group_words(text: &str) -> String {
    let text = in_old_count_words(text);
    let mut text = text.replace(
        "add the other columns in another query",
        "add the other columns, such as a constant, in another query",
    );
    for (start, old) in [
        (
            "A grouped output cannot hold ",
            "Grouped scalar projection expressions are not supported yet",
        ),
        (
            "An output that computes over ",
            "Aggregate composition requires scalar calls or arithmetic over direct aggregates, \
             group keys and literals; invalid composition around ",
        ),
    ] {
        while let Some(at) = text.find(start) {
            let end = at + text[at..].find("; select").expect("the way after the form");
            let name = text[at + start.len()..end].split(" cannot hold ").next();
            let name = name.filter(|name| name.ends_with("()")).unwrap_or_default();
            text = format!("{}{old}{name}{}", &text[..at], &text[end..]);
        }
    }
    // This one has no way out any more.
    let start = "Pietto finds no type for an output that computes over ";
    while let Some(at) = text.find(start) {
        let end = at + text[at..].find("()").expect("the aggregate") + 2;
        let name = &text[at + start.len()..end];
        let way = format!(
            "select the {name} under a name in one query, then compute with that name in another \
             that reads it with `from`"
        );
        let rest = text[end..].replacen("suggestion=None", &format!("suggestion='{way}'"), 1);
        text = format!(
            "{}Aggregate composition requires scalar calls or arithmetic over direct aggregates, \
             group keys and literals; invalid composition around {name}; {way}{rest}",
            &text[..at]
        );
    }
    text
}
