//! `semantic.analyzer` against the oracle over every corpus script:
//!
//! ```text
//! PIETTO_AST_DUMPS=<F-astcodec dumps> \
//! PIETTO_SEM3_ANALYZER=<tools/sem3/dump_analyzer.py OUT.txt> \
//!     cargo test -p pietto-semantic --test analyzer -- --ignored --nocapture
//! ```
//!
//! Each source has four cells, compared as sorted lines: the helper facts (`L Q M S T TD P X R W
//! U`), `check_module_declarations` (`C`), `_analyze` alone on the parsed script (`A z`), `analyze`
//! (`A a`) and `analyze_project_namespace` (`A p`). A cell that reaches a `todo!()` of another lane waits and is counted.

mod common;

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Ast, Definition, Id, NodeKind, Script, Span};
use pietto_ast::codec::decode_document;
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};
use pietto_semantic::_builtin_shadows::{ShadowScope, builtin_shadows};
use pietto_semantic::py::TableDefOrQueryDef as D;
use pietto_semantic::semantic::analyzer as z;
use pietto_semantic::semantic::model::{CheckMode, ResolvedType};

fn opt(value: Option<i64>) -> String {
    value.map_or_else(|| "None".to_owned(), |value| value.to_string())
}

fn dg(d: &Diagnostic) -> String {
    let l = &d.location;
    format!(
        "{}|{}|{}|{}|{}:{}:{}:{}|{}",
        d.code,
        d.severity.value(),
        d.message.as_str().unwrap(),
        l.path.as_ref().map_or("None", |p| p.as_str().unwrap()),
        l.line,
        l.column,
        opt(l.end_line),
        opt(l.end_column),
        d.suggestion
            .as_ref()
            .map_or("None", |p| p.as_str().unwrap())
    )
}

fn rt(ast: &Ast, resolved: &ResolvedType) -> String {
    let definition = resolved
        .definition
        .map_or_else(|| "-".to_owned(), |raw| common::sp(ast, raw));
    format!("{}/{}/{definition}", resolved.name, resolved.kind.value())
}

fn dec(fact: Option<&Arc<pietto_semantic::semantic::model::DecimalPrecisionScale>>) -> String {
    fact.map_or_else(
        || "-".to_owned(),
        |fact| format!("{},{}", fact.precision, fact.scale),
    )
}

fn name(ast: &Ast, definition: Definition) -> String {
    match definition {
        Definition::TypeDef(id) => ast.get(id).name.clone(),
        Definition::EnumDef(id) => ast.get(id).name.clone(),
        Definition::ConstraintDef(id) => ast.get(id).name.clone(),
        Definition::DeriveDef(id) => ast.get(id).name.clone(),
        Definition::ShapeDef(id) => ast.get(id).name.clone(),
        Definition::SourceDef(id) => ast.get(id).name.clone(),
        Definition::TableDef(id) => ast.get(id).name.clone(),
        Definition::QueryDef(id) => ast.get(id).name.clone(),
        Definition::SetRelationDef(id) => ast.get(id).name.clone(),
        Definition::BlockRelationDef(id) => ast.get(id).name.clone(),
        Definition::FunctionDef(id) => ast.get(id).name.clone(),
    }
}

fn location(span: &Span) -> Arc<SourceLocation> {
    Arc::new(SourceLocation::new(
        span.path.as_deref().cloned(),
        i64::from(span.line),
        i64::from(span.column),
        Some(i64::from(span.end_line)),
        Some(i64::from(span.end_column)),
    ))
}

fn type_facts(
    ast: &Ast,
    script: Id<Script>,
    lines: &mut Vec<String>,
) -> IndexMap<String, Definition> {
    let mut symbols: IndexMap<&str, IndexMap<String, Definition>> =
        ["type", "callable", "relation"]
            .into_iter()
            .map(|ns| (ns, IndexMap::new()))
            .collect();
    let mut diagnostics = Vec::new();
    for &definition in &ast.get(script).definitions {
        if matches!(
            definition,
            Definition::FunctionDef(_) | Definition::BlockRelationDef(_)
        ) {
            continue;
        }
        let ns = z::_namespace_for(ast, definition);
        if let Definition::EnumDef(id) = definition {
            diagnostics.extend(z::_duplicate_enum_member_diagnostics(ast, id));
        }
        let table = symbols.get_mut(ns).expect("a namespace");
        let key = name(ast, definition);
        if table.contains_key(&key) {
            diagnostics.push(z::_duplicate_diagnostic(ast, definition, ns));
            continue;
        }
        table.insert(key, definition);
    }
    for (ns, table) in &symbols {
        for (i, (key, definition)) in table.iter().enumerate() {
            lines.push(format!(
                "S {ns} {i} {key} {}",
                common::sp(ast, definition.raw())
            ));
        }
    }
    let type_symbols = symbols["type"].clone();
    let exprs = catch_unwind(AssertUnwindSafe(|| {
        let mut exprs = z::_iter_type_expressions(ast, script);
        exprs.extend(z::_iter_cast_target_type_expressions(ast, script));
        exprs
    }));
    let Ok(exprs) = exprs else {
        lines.push("T !".to_owned());
        return type_symbols;
    };
    let (mut resolutions, mut nullability, mut decimals) =
        (IndexMap::new(), IndexMap::new(), IndexMap::new());
    for (i, type_expr) in exprs.into_iter().enumerate() {
        z::_record_type_expression(
            ast,
            type_expr,
            &type_symbols,
            &mut resolutions,
            &mut nullability,
            &mut decimals,
            &mut diagnostics,
        );
        lines.push(format!(
            "T {i:05} {} {} {} {}",
            common::sp(ast, type_expr.raw()),
            rt(ast, &resolutions[&type_expr]),
            nullability[&type_expr].value(),
            dec(decimals.get(&type_expr))
        ));
    }
    for (i, d) in diagnostics.iter().enumerate() {
        lines.push(format!("TD {i:05} {}", dg(d)));
    }
    for (type_expr, fact) in
        z::_propagate_decimal_precision_scale_aliases(ast, &resolutions, &decimals)
    {
        lines.push(format!(
            "P {} {}",
            common::sp(ast, type_expr.raw()),
            dec(Some(&fact))
        ));
    }
    for (type_expr, direct) in &resolutions {
        let expanded = catch_unwind(AssertUnwindSafe(|| {
            z::_expanded_type(ast, direct, &resolutions)
        }))
        .map_or_else(|_| "!".to_owned(), |expanded| rt(ast, &expanded));
        lines.push(format!("X {} {expanded}", common::sp(ast, type_expr.raw())));
    }
    type_symbols
}

fn base(ast: &Ast, script: Id<Script>) -> (Vec<String>, IndexMap<String, Definition>) {
    let mut lines = vec![
        format!(
            "L {} {}",
            z::_expression_levels(ast, script),
            z::_nesting_depth(ast, script)
        ),
        format!("Q {}", dg(&z::recursion_limit_diagnostic(ast, &[script]))),
    ];
    for flat in [false, true] {
        for (i, d) in z::module_statement_diagnostics(ast, script, flat)
            .iter()
            .enumerate()
        {
            lines.push(format!("M {} {i:05} {}", u8::from(flat), dg(d)));
        }
    }
    let type_symbols = type_facts(ast, script, &mut lines);
    let definitions = ast.get(script).definitions.clone();
    for relation in definitions.iter().filter_map(|item| D::of(*item)) {
        let extrema: Vec<String> = z::_let_extrema(ast, &relation)
            .iter()
            .map(common::span)
            .collect();
        lines.push(format!(
            "R {} {} {} {} {}",
            name(
                ast,
                *definitions
                    .iter()
                    .find(|d| d.raw() == relation.raw())
                    .expect("listed")
            ),
            common::sp(ast, relation.raw()),
            u8::from(z::_reads_join_binding(ast, &relation)),
            u8::from(z::_groups_by_let(ast, &relation)),
            extrema.join(",")
        ));
    }
    let synthetic: Vec<Arc<Diagnostic>> = common::walk(ast, script.raw())
        .into_iter()
        .filter(|raw| ast.node(*raw).span().is_some())
        .map(|raw| {
            let kind = ast.kind(raw);
            Arc::new(Diagnostic::new(
                if kind == NodeKind::CallExpr {
                    "PIE-S2315"
                } else {
                    "PIE-S9999"
                },
                Severity::Error,
                format!("{kind:?}"),
                location(ast.node(raw).span().expect("a Node")),
                None,
            ))
        })
        .collect();
    for d in z::_without_relations_only_projects_type(ast, script, &synthetic) {
        lines.push(format!("W {}", dg(&d)));
    }
    let mut called: Vec<(String, Option<pyvalue::PyStr>)> = definitions
        .iter()
        .filter(|d| matches!(d, Definition::ConstraintDef(_) | Definition::DeriveDef(_)))
        .map(|d| {
            let path = ast
                .node(d.raw())
                .span()
                .and_then(|s| s.path.as_deref().cloned());
            (name(ast, *d), path)
        })
        .collect();
    called.push((
        "absent".to_owned(),
        ast.get(script).span.path.as_deref().cloned(),
    ));
    let calls: Vec<Arc<Diagnostic>> = called
        .into_iter()
        .map(|(called, path)| {
            Arc::new(Diagnostic::new(
                "PIE-S2103",
                Severity::Error,
                format!("{}{called}; did you mean x?", z::_UNKNOWN_FUNCTION),
                Arc::new(SourceLocation::new(path, 1, 1, Some(1), Some(2))),
                None,
            ))
        })
        .collect();
    for shared in [false, true] {
        for (i, d) in z::name_uncallable_calls(ast, &calls, shared, &[script])
            .iter()
            .enumerate()
        {
            lines.push(format!("U {} {i:05} {}", u8::from(shared), dg(d)));
        }
    }
    (lines, type_symbols)
}

thread_local! {
    /// Where the last panic was raised (`file:line`).
    static PANIC_AT: RefCell<String> = const { RefCell::new(String::new()) };
}

/// `Ok(lines)`, or `Err(Some(where))` when a `todo!()` was reached, `Err(None)` for another panic.
fn guarded(run: impl FnOnce() -> Vec<String>) -> Result<Vec<String>, Option<String>> {
    catch_unwind(AssertUnwindSafe(run)).map_err(|payload| {
        let message = payload
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| payload.downcast_ref::<&str>().map(|s| (*s).to_owned()))
            .unwrap_or_default();
        message
            .contains("not yet implemented")
            .then(|| PANIC_AT.with(|cell| cell.borrow().clone()))
    })
}

type Run<'a> = (&'a str, Result<Vec<String>, Option<String>>);

#[test]
#[ignore = "needs PIETTO_AST_DUMPS and PIETTO_SEM3_ANALYZER from tools/sem3/dump_analyzer.py"]
fn analyzer_matches_the_oracle() {
    std::panic::set_hook(Box::new(|info| {
        let at = info
            .location()
            .map(|at| format!("{}:{}", at.file(), at.line()))
            .unwrap_or_default();
        PANIC_AT.with(|cell| *cell.borrow_mut() = at);
    }));
    let mut waits: BTreeMap<String, usize> = BTreeMap::new();
    let dumps = std::env::var_os("PIETTO_AST_DUMPS").expect("PIETTO_AST_DUMPS");
    let oracle = std::fs::read_to_string(
        std::env::var_os("PIETTO_SEM3_ANALYZER").expect("PIETTO_SEM3_ANALYZER"),
    )
    .expect("facts");
    let mut expected: BTreeMap<&str, BTreeMap<&str, Vec<&str>>> = BTreeMap::new();
    let mut current = "";
    for line in oracle.lines() {
        if let Some(dump) = line.strip_prefix("@ ") {
            current = dump;
            expected.entry(dump).or_default();
            continue;
        }
        let cell = if line.starts_with("C ") {
            "C"
        } else if line.starts_with("A a ") {
            "A a"
        } else if line.starts_with("A p ") {
            "A p"
        } else if line.starts_with("A z ") {
            "A z"
        } else {
            "base"
        };
        let cells = expected.get_mut(current).expect("a source first");
        cells.entry(cell).or_default().push(line);
    }
    let mut counts: BTreeMap<&str, (usize, usize, usize)> = BTreeMap::new();
    let mut failures = Vec::new();
    for (dump, cells) in &expected {
        let text = std::fs::read_to_string(Path::new(&dumps).join(dump)).expect("dump");
        let (mut ast, root) = decode_document(&text).expect("decode");
        let script: Id<Script> = ast.cast(root.expect("an AST")).expect("a Script");
        let (base_lines, type_symbols) = base(&ast, script);
        let runs: [Run<'_>; 5] = [
            ("base", Ok(base_lines)),
            (
                "C",
                guarded(|| {
                    let modules = [(script, type_symbols, BTreeSet::new())];
                    z::check_module_declarations(&mut ast, &ShadowScope::default(), &modules)
                        .iter()
                        .enumerate()
                        .map(|(i, d)| format!("C {i:05} {}", dg(d)))
                        .collect()
                })
                .or_else(|todo| {
                    todo.map_or_else(|| Ok(vec!["C !".to_owned()]), |at| Err(Some(at)))
                }),
            ),
            (
                "A z",
                guarded(|| {
                    let shadows = builtin_shadows(&ast, &[], [], &[script]);
                    // The dump writes `A z !` where Python's `_analyze` raises RecursionError.
                    let Ok(result) = z::_analyze(
                        &mut ast,
                        &shadows,
                        script,
                        CheckMode::Checked,
                        true,
                        &BTreeSet::new(),
                        &[],
                        &[],
                        None,
                        None,
                    ) else {
                        return vec!["A z !".to_owned()];
                    };
                    result
                        .diagnostics
                        .iter()
                        .enumerate()
                        .map(|(i, d)| format!("A z {i:05} {}", dg(d)))
                        .collect()
                })
                .or_else(|todo| {
                    todo.map_or_else(|| Ok(vec!["A z !".to_owned()]), |at| Err(Some(at)))
                }),
            ),
            (
                "A a",
                guarded(|| {
                    z::analyze(&mut ast, script, None)
                        .diagnostics
                        .iter()
                        .enumerate()
                        .map(|(i, d)| format!("A a {i:05} {}", dg(d)))
                        .collect()
                }),
            ),
            (
                "A p",
                guarded(|| {
                    z::analyze_project_namespace(&mut ast, script)
                        .diagnostics
                        .iter()
                        .enumerate()
                        .map(|(i, d)| format!("A p {i:05} {}", dg(d)))
                        .collect()
                }),
            ),
        ];
        for (cell, got) in runs {
            let count = counts.entry(cell).or_default();
            count.0 += 1;
            let mut want: Vec<&str> = cells.get(cell).cloned().unwrap_or_default();
            want.sort_unstable();
            let got = match got {
                Ok(got) => got,
                Err(Some(at)) => {
                    count.2 += 1;
                    *waits.entry(format!("{cell} {at}")).or_default() += 1;
                    continue;
                }
                Err(None) => vec![format!("{cell} !")],
            };
            let mut got = got;
            got.sort_unstable();
            if got == want {
                count.1 += 1;
            } else {
                let first = got
                    .iter()
                    .map(String::as_str)
                    .zip(want.iter().copied())
                    .find(|(g, w)| g != w);
                failures.push(format!(
                    "{dump} [{cell}]: {} vs {} lines; first difference {first:?}",
                    got.len(),
                    want.len()
                ));
            }
        }
    }
    for (cell, (total, matched, waiting)) in &counts {
        println!(
            "analyzer {cell}: {matched}/{} reachable cells equal ({waiting} wait on a todo!(), {total} in all)",
            total - waiting
        );
    }
    let mut waits: Vec<_> = waits.into_iter().collect();
    waits.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    for (at, count) in waits.iter().take(12) {
        println!("  waiting at {at}: {count}");
    }
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures[..failures.len().min(12)].join("\n")
    );
}
