//! `relation_captures` against the oracle, over the corpus and
//! `tools/pcore2/handmade-captures`:
//!
//! ```text
//! PIETTO_AST_DUMPS=<dump_ast.py OUT_DIR> PIETTO_CAPTURES_HANDMADE=<HANDMADE_OUT> \
//! PIETTO_CAPTURES_FACTS=<dump_captures.py OUT.jsonl> \
//!     cargo test -p pietto-project-core --test captures
//! ```

use crate::common;

use common::{py_bool, py_list, span};
use pietto_ast::ast_nodes::{Ast, Definition, NodeId, Script};
use pietto_project_core::_project::relation_captures as rc;

fn structural(ast: &Ast, script: pietto_ast::ast_nodes::Id<Script>) -> Vec<String> {
    let mut lines = Vec::new();
    for definition in &ast.get(script).definitions {
        let Definition::BlockRelationDef(block) = *definition else {
            continue;
        };
        let head = format!("B {}", span(&ast.get(block).span));
        let outer: Vec<String> = rc::outer_row_bindings(ast, block)
            .into_iter()
            .map(|(name, position)| format!("{name}:{position}"))
            .collect();
        lines.push(format!("{head} O {}", outer.join(" ")));
        lines.push(format!(
            "{head} N {}",
            py_list(rc::null_extended_bindings(ast, block, None), false)
        ));
        for r#let in &ast.get(block).let_relations {
            let reads: Vec<String> = rc::captured_field_reads(ast, *r#let)
                .into_iter()
                .map(|read| span(&ast.get(read).span))
                .collect();
            lines.push(format!(
                "{head} L {} J {} N {} I {} T {} R {}",
                span(&ast.get(*r#let).span),
                rc::lateral_join(ast, block, *r#let).map_or("None".to_owned(), |j| j.to_string()),
                py_list(rc::null_extended_bindings(ast, block, Some(*r#let)), false),
                py_list(rc::_inner_bindings(ast, *r#let), true),
                py_bool(rc::takes_order_and_limit(ast, block, *r#let)),
                reads.join(" ")
            ));
        }
    }
    lines
}

/// Python's recursion limit: the dump's corpus nests far less deep.
const FRAMES: u32 = 1000;

fn semantic(ast: &Ast, script: pietto_ast::ast_nodes::Id<Script>) -> Vec<String> {
    let mut lines = Vec::new();
    for definition in &ast.get(script).definitions {
        let Definition::BlockRelationDef(block) = *definition else {
            continue;
        };
        let head = format!("B {}", span(&ast.get(block).span));
        for r#let in &ast.get(block).let_relations {
            lines.push(format!(
                "Z {head} L {} A {} {}",
                span(&ast.get(*r#let).span),
                py_bool(rc::admitted_capture_body(ast, *r#let, false, FRAMES).expect("in bounds")),
                py_bool(rc::admitted_capture_body(ast, *r#let, true, FRAMES).expect("in bounds")),
            ));
        }
    }
    let found = rc::capture_diagnostics(ast, script, FRAMES).expect("in bounds");
    for (index, diagnostic) in found.iter().enumerate() {
        // Python's message names no way out.
        let known = diagnostic.repr().replace(rc::_OWN_QUERY_HINT, "");
        lines.push(format!("Z D{index:04} {known}"));
    }
    lines
}

/// The sources with an ordered let that a JOIN reads by an alias. Changed since the oracle: such a
/// let is no longer refused, as one that a JOIN reads by its name is not.
const JOINED_BY_ALIAS: [&str; 7] = [
    "docs/69c804bd87079852.pietto.ast.json",
    "inline/0d94ff2616ebeb17.pietto.ast.json",
    "inline/3b60c88cad70aa30.pietto.ast.json",
    "inline/4f03e567819764b7.pietto.ast.json",
    "inline/9c3656a07a61ec75.pietto.ast.json",
    "inline/dd35b0d358fd1cc6.pietto.ast.json",
    "inline/f95dc3b7e23b644b.pietto.ast.json",
];

#[test]
fn corpus_capture_facts() {
    let expected = common::expected("PIETTO_CAPTURES_FACTS", "captures.jsonl.zst");
    let (mut total, mut lines, mut failures) = (0, 0, Vec::new());
    let mut with_facts = 0;
    for (name, ast, root) in common::sources(
        "PIETTO_CAPTURES_HANDMADE",
        "captures-handmade.pack.zst",
        &["\"BlockRelationDef\""],
    ) {
        let Some(script) = root.and_then(|root: NodeId| ast.cast::<Script>(root)) else {
            continue;
        };
        total += 1;
        let mut found = structural(&ast, script);
        found.extend(semantic(&ast, script));
        let mut want = expected.get(&name).cloned().unwrap_or_default();
        if JOINED_BY_ALIAS.contains(&&*name) {
            want.retain(|line| !line.contains(rc::_ORDER_HINT));
        }
        found.sort();
        with_facts += usize::from(!found.is_empty());
        lines += found.len();
        if found != want {
            failures.push(format!(
                "{name}:\n{}",
                common::first_difference(&found, &want)
            ));
        }
    }
    println!(
        "{} of {total} sources agree ({with_facts} with facts, {lines} lines)",
        total - failures.len()
    );
    assert_eq!(with_facts, expected.len());
    assert!(failures.is_empty(), "{failures:#?}");
}
