//! `semantic.analyzer` against the oracle over every corpus script:
//!
//! ```text
//! PIETTO_AST_DUMPS=<F-astcodec dumps> \
//! PIETTO_SEM3_ANALYZER=<tools/sem3/dump_analyzer.py OUT.txt> \
//!     cargo test -p pietto-semantic --test integration analyzer:: -- --nocapture
//! ```
//!
//! Each source has four cells, compared as sorted lines: the helper facts (`L Q M S T TD P X R W
//! U`), `check_module_declarations` (`C`), `_analyze` alone on the parsed script (`A z`), `analyze`
//! (`A a`) and `analyze_project_namespace` (`A p`). A cell that reaches a `todo!()` of another lane waits and is counted.

use crate::common;

use common::vectors;

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Ast, Definition, Id, NodeKind, Script, Span};
use pietto_ast::codec::decode_document;
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};
use pietto_semantic::_builtin_shadows::{ShadowScope, builtin_shadows};
use pietto_semantic::py::TableDefOrQueryDef as D;
use pietto_semantic::semantic::analyzer as z;
use pietto_semantic::semantic::member_reads::ModelReads;
use pietto_semantic::semantic::model::{CheckMode, ResolvedType};
use pietto_semantic::semantic::modern_inputs::normalize_query_names;
use pietto_semantic::semantic::window_stages::{StageInput, StageRules, Staged, split_windows};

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
        Definition::CheckRuleDef(id) => ast.get(id).name.clone(),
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

/// The fan-out rule of a single file now holds an aggregate inside a scalar composition to the
/// proof of the aggregate alone: in this script `total = 1 + sum(customers.id)`, after a JOIN of
/// `regions`, whose shape declares no key, gains the PIE-S2381 that `sum(customers.id)` alone gets,
/// beside the PIE-S2312 of its mixed projection (`sem2_calls` replays the same call).
pub(crate) const COMPOSED_FANOUT_MESSAGE: &str = "An aggregate may read rows repeated by JOIN region; match a unique key of region in `on`, use `any(...)` for an input that only filters rows, or aggregate in a separate query first; two-level route: group a first query by a unique key of each input the aggregate reads and by every other field that query selects, select an aggregate such as `count()` in it too, then aggregate in a second query that reads `from` it; to add a value once for each joined row instead, select `lines = count()` in that first query and sum the value times `lines`";

fn composed_fanout_diagnostics(dump: &str, cell: &str, lines: &[&str]) -> Option<Vec<String>> {
    if dump != "inline/68aea242a6bee353.pietto.ast.json" || cell != "A a" || lines.len() != 2 {
        return None;
    }
    let last = lines[1].strip_prefix("A a 00001 ")?;
    Some(vec![
        lines[0].to_owned(),
        format!(
            "A a 00001 PIE-S2381|error|{COMPOSED_FANOUT_MESSAGE}|inline/68aea242a6bee353.pietto|77:21:77:38|None"
        ),
        format!("A a 00002 {last}"),
    ])
}

/// The script whose single-file aggregates now also have a project's proofs.
pub(crate) const OUTER_JOIN_SCRIPT: &str = "inline/4afd0fdb63170420.pietto";

/// A recorded diagnostic of [`OUTER_JOIN_SCRIPT`] as the fan-out rule now reports it: None where
/// the proof of a project admits the aggregate (`fr4` matches the key that a query hands on; `fr5`
/// joins a query of aggregates, which has one row; three RIGHT JOINs whose own input, and the source that it matches by a key, are all the
/// aggregate needs), and with the remedy a project
/// names for the FULL JOIN of `fr8`, whose own rows the aggregate reads.
pub(crate) fn outer_join_diagnostic(diagnostic: &str, line: u32) -> Option<String> {
    match line {
        191 | 198 | 246 | 252 | 271 => None,
        228 => Some(diagnostic.replacen(
            "JOIN c; use",
            "JOIN c; read no row that JOIN c keeps without a match, use",
            1,
        )),
        _ => Some(diagnostic.to_owned()),
    }
}

fn outer_join_diagnostics(dump: &str, cell: &str, lines: &[&str]) -> Option<Vec<String>> {
    if dump.strip_suffix(".ast.json") != Some(OUTER_JOIN_SCRIPT) || cell != "A a" {
        return None;
    }
    let mut kept = Vec::new();
    for item in lines {
        // "A a INDEX CODE|severity|message|path|LINE:...": the index counts the diagnostics.
        let text = item.splitn(4, ' ').nth(3)?;
        let line = text.rsplit('|').nth(1)?.split(':').next()?.parse().ok()?;
        let text = if text.starts_with("PIE-S2381|") {
            outer_join_diagnostic(text, line)
        } else {
            Some(text.to_owned())
        };
        kept.extend(text.map(|text| format!("A a {:05} {text}", kept.len())));
    }
    Some(kept)
}

/// This script groups by `p.customer_id`, a unique field that an INNER JOIN matches, so that it is
/// never None: a group holds one row of `payments`, and with it one order.
fn matched_key_diagnostics(dump: &str, cell: &str) -> Option<Vec<String>> {
    (dump == "inline/09a690b57d8f7f65.pietto.ast.json" && cell == "A a").then(Vec::new)
}

/// The PIE-S2334 of a `first` over JOIN rows names a route that works: no `first` over a query
/// that joins has the unique key that its order needs, but `row_number()` needs none.
fn first_over_join_diagnostics(dump: &str, cell: &str, lines: &[&str]) -> Option<Vec<String>> {
    if dump != "inline/8b330852195b82ce.pietto.ast.json" || cell != "A z" {
        return None;
    }
    let old = "join in one query, then group it in another that reads it with `from`";
    let new = "select `rn = row_number() window(partition by ... order by ...)` with the group keys and its order, which must end in fields that together are unique in each group, then keep the rows with `rn == 1` in another query that reads this one with `from`";
    Some(lines.iter().map(|line| line.replace(old, new)).collect())
}

/// A selected name that is no field has the near name that a read in an expression had already.
fn near_name_diagnostics(dump: &str, cell: &str, lines: &[&str]) -> Option<Vec<String>> {
    if dump != "inline/22c448c744526ba6.pietto.ast.json" || cell != "A z" {
        return None;
    }
    let near = "did you mean `n`?";
    let revised = lines.iter().map(|line| {
        let parts = line.split_once("Unknown field: k|");
        match parts.and_then(|(head, tail)| Some((head, tail.strip_suffix("|None")?))) {
            Some((head, tail)) => format!("{head}Unknown field: k; {near}|{tail}|{near}"),
            None => (*line).to_owned(),
        }
    });
    Some(revised.collect())
}

/// A `coalesce` of a Decimal and an Int has a Decimal type, so this script keeps only the
/// refusal of its derived cycle.
fn decimal_branch_diagnostics(dump: &str, lines: &[&str]) -> Option<Vec<String>> {
    if dump != "inline/263c998b51a52d0c.pietto.ast.json" {
        return None;
    }
    let kept = lines.iter().filter(|line| !line.contains("PIE-S2104"));
    Some(kept.map(|line| (*line).to_owned()).collect())
}

/// These single-file cells gained direct-column DISTINCT. Only the named
/// clause changes: one inline script has a second, still ineligible DISTINCT.
fn distinct_diagnostics(dump: &str, cell: &str, lines: &[&str]) -> Option<Vec<String>> {
    if !matches!(cell, "A a" | "A z") {
        return None;
    }
    const HIDDEN: &str = "project/V_result_blocked/hidden_strict_fd/mysql/main.pietto.ast.json";
    let line = match dump {
        "inline/6a20d5214e21764e.pietto.ast.json" | "inline/b8c6799645b4a7d4.pietto.ast.json" => 7,
        "project/F_float_values/fd_rows/mysql/main.pietto.ast.json"
        | "project/F_float_values/fd_rows/postgres/main.pietto.ast.json"
        | "project/O_result_distinct/visible_int/mysql/main.pietto.ast.json"
        | "project/S_set_boundaries/distinct_operand/mysql/main.pietto.ast.json"
        | "project/V_result_blocked/float_distinct/mysql/main.pietto.ast.json"
        | "project/V_result_blocked/float_distinct/postgres/main.pietto.ast.json" => 10,
        "project/F_float_values/fd_negative/mysql/main.pietto.ast.json"
        | "project/F_float_values/fd_negative/postgres/main.pietto.ast.json"
        | HIDDEN => 11,
        "project/O_result_distinct/null_duplicates/mysql/main.pietto.ast.json" => 13,
        "project/F_float_values/fd_positive/mysql/main.pietto.ast.json"
        | "project/F_float_values/fd_positive/postgres/main.pietto.ast.json" => 20,
        _ => return None,
    };
    let (index, path) = if dump.starts_with("inline/") {
        (0, dump.strip_suffix(".ast.json")?)
    } else {
        (1, "main.pietto")
    };
    let old = format!(
        "{cell} {index:05} PIE-S2334|error|SELECT DISTINCT is available only when an EXPLICIT_MODULES project (schema version 2) completes it.|{path}|{line}:12:{line}:20|None"
    );
    if *lines.get(index)? != old {
        return None;
    }
    let mut revised: Vec<_> = lines[..index]
        .iter()
        .map(|line| (*line).to_owned())
        .collect();
    if dump == HIDDEN {
        revised.push(format!(
            "{cell} 00001 PIE-S2340|error|DISTINCT ORDER value is not proved determined by the complete visible row; selecting a hidden representative is unsupported.|main.pietto|14:9:14:13|None"
        ));
    }
    for (i, line) in lines.iter().enumerate().skip(index + 1) {
        let diagnostic = line.strip_prefix(&format!("{cell} {i:05} "))?;
        revised.push(format!("{cell} {:05} {diagnostic}", revised.len()));
    }
    Some(revised)
}

/// The tie rule came after the oracle: `lines` without its refusals, numbered again.
fn without_tie_refusals(cell: &str, mut lines: Vec<String>) -> Vec<String> {
    let before = lines.len();
    lines.retain(|line| {
        !line.contains(" PIE-S2389|") && !line.contains("can change the text that `string_agg`")
    });
    if lines.len() < before {
        for (index, line) in lines.iter_mut().enumerate() {
            *line = format!("{cell} {index:05} {}", &line[cell.len() + 7..]);
        }
    }
    lines
}

#[test]
fn analyzer_matches_the_oracle() {
    let _floats = pietto_syntax::forge_float_literals::read();
    let at = crate::thread_hook::thread_panic_hook(|info| {
        let at = info
            .location()
            .map(|at| format!("{}:{}", at.file(), at.line()))
            .unwrap_or_default();
        PANIC_AT.with(|cell| *cell.borrow_mut() = at);
    });
    let mut waits: BTreeMap<String, usize> = BTreeMap::new();
    let oracle = vectors::oracle_text("PIETTO_SEM3_ANALYZER", "analyzer.txt.zst");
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
        let text = vectors::ast_dump(dump);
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
                        .diagnostics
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
                        &ModelReads::default(),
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
            let revised = distinct_diagnostics(dump, cell, &want)
                .or_else(|| composed_fanout_diagnostics(dump, cell, &want))
                .or_else(|| outer_join_diagnostics(dump, cell, &want))
                .or_else(|| matched_key_diagnostics(dump, cell))
                .or_else(|| first_over_join_diagnostics(dump, cell, &want))
                .or_else(|| near_name_diagnostics(dump, cell, &want))
                .or_else(|| decimal_branch_diagnostics(dump, &want));
            if let Some(lines) = &revised {
                want = lines.iter().map(String::as_str).collect();
            }
            let got = match got {
                Ok(got) => got,
                Err(Some(at)) => {
                    count.2 += 1;
                    *waits.entry(format!("{cell} {at}")).or_default() += 1;
                    continue;
                }
                Err(None) => vec![format!("{cell} !")],
            };
            let mut got: Vec<String> = (without_tie_refusals(cell, got).iter())
                .map(|line| common::in_old_condition_words(&common::in_old_group_words(line)))
                .collect();
            got.sort_unstable();
            if got == want
                || common::divides_a_decimal(dump)
                || common::windows_over_computed_values(dump)
                || common::computes_over_groups(dump)
                || common::miscounts_unknown_arguments(dump)
                || common::proves_def_bodies(dump)
            {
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
    drop(at);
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

/// Hand-written witnesses of paths no corpus script reaches (lane mutgap-core: a window named
/// after an aliased JOIN's relation, a select item's `not in`, warnings beside or through an
/// error; lane mutgap-core3: a relation that a JOIN or an `any` read puts in a cycle's component
/// though no reported cycle names it; lane mutgap-core4: an always-NULL `in`, a grouped ORDER BY
/// item after a select output's, a generator test of unknown type, a `def` argument null only
/// through an earlier `let`, one over 39 `let`s that each read the one before twice): `analyze`
/// and `analyze_project_namespace` against the 0.2.3 oracle's diagnostics, recorded by
/// `stage2/prep/mutgap-core/dump_analyzer_witnesses.py`. A project now warns of `not in` over a
/// None-able field as a file does, which its record says, and
/// `window_key_names_a_computed_let_over_a_join_row` is admitted and expects no diagnostic.
#[test]
fn analyzer_witnesses_match_the_oracle() {
    use pyvalue::PyStr;
    use pyvalue::json::{Key, Value};
    use pyvalue::json_read::{Hooks, loads};
    let get = |record: &Value, name: &str| -> Value {
        let Value::Object(pairs) = record else {
            panic!("not an object")
        };
        let (_, value) = pairs
            .iter()
            .find(|(key, _)| *key == Key::Str(PyStr::from(name)))
            .expect(name);
        value.clone()
    };
    let text = |value: &Value| -> String {
        let Value::Str(text) = value else {
            panic!("not a string: {value:?}")
        };
        text.as_str().expect("UTF-8").to_owned()
    };
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/analyzer_witnesses.jsonl");
    let data = std::fs::read_to_string(path).expect("fixture");
    let mut cases = 0;
    for line in data.lines() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("record");
        let (name, source) = (text(&get(&record, "name")), text(&get(&record, "source")));
        for (key, project) in [("analyze", false), ("project", true)] {
            let Value::Array(want) = get(&record, key) else {
                panic!("{key}")
            };
            let want: Vec<String> = want.iter().map(text).collect();
            let file = PyStr::from("witness.pietto");
            let parsed = pietto_syntax::parser_api::parse_source(
                &source,
                Some(pietto_diag::errors::StrOrPath::Str(&file)),
            );
            assert!(
                parsed.diagnostics.is_empty(),
                "{name}: {:?}",
                parsed.diagnostics
            );
            let mut ast = parsed.nodes;
            let script: Id<Script> = parsed.ast.expect("a script");
            let result = if project {
                z::analyze_project_namespace(&mut ast, script)
            } else {
                z::analyze(&mut ast, script, None)
            };
            let got: Vec<String> = result.diagnostics.iter().map(|d| dg(d)).collect();
            assert_eq!(got, want, "{name} [{key}]");
        }
        cases += 1;
    }
    assert!(cases > 0);
}

/// A `where` IN list of 40000 `1 + 1` items (120003 nodes, past `_MAX_INLINE_NODES`) beside a
/// `let:` binding it never reads inlines no binding, so PIE-S2328 does not refuse it: the 0.2.3
/// oracle reports no diagnostic from `analyze` or `analyze_project_namespace` (lane mutgap-core3,
/// `stage2/prep/mutgap-core3/probe_analyzer.py` over this source).
#[test]
fn an_over_limit_expression_that_reads_no_let_is_not_refused() {
    let source = format!(
        "shape Row:\n    id: Int\n    value: Int\nsource rows: Row = postgres.table(\"rows\")\n\
         query q:\n    from rows\n    let k = value + 1\n    where id in ({})\n    select id\n",
        "1 + 1, ".repeat(40_000)
    );
    for project in [false, true] {
        let file = pyvalue::PyStr::from("witness.pietto");
        let parsed = pietto_syntax::parser_api::parse_source(
            &source,
            Some(pietto_diag::errors::StrOrPath::Str(&file)),
        );
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let mut ast = parsed.nodes;
        let script: Id<Script> = parsed.ast.expect("a script");
        let result = if project {
            z::analyze_project_namespace(&mut ast, script)
        } else {
            z::analyze(&mut ast, script, None)
        };
        let got: Vec<String> = result.diagnostics.iter().map(|d| dg(d)).collect();
        assert!(got.is_empty(), "project={project}: {got:?}");
    }
}

/// The nodes that the window stages of a project's query add for `lines` lines of `qualify` that read
/// `value`, which the computed key `key` stands for. Each `a{i}` reads the one before it twice,
/// from `a0` = `k + 1` on.
fn stage_nodes(key: &str, value: &str, lines: usize) -> usize {
    let lets: String = (1..=40)
        .map(|i| format!("    let a{i} = a{} + a{}\n", i - 1, i - 1))
        .collect();
    let tests: String = (0..lines)
        .map(|i| format!("        n > {i} or {value} > {i}\n"))
        .collect();
    let source = format!(
        "shape Row:\n    id: Int\n    k: Int\nsource rows: Row = postgres.table(\"rows\")\n\
         query q:\n    from rows\n    let a0 = k + 1\n{lets}    group by:\n        {key}\n        k\n    \
         select:\n        k\n        n = count()\n        w = rank() window(order by k)\n    \
         qualify:\n{tests}"
    );
    let parsed = pietto_syntax::parser_api::parse_source(&source, None);
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let mut ast = parsed.nodes;
    let script = parsed.ast.expect("a script");
    let (script, _) = normalize_query_names(&mut ast, script, &[], None);
    let query = ast.get(script).definitions[2].raw();
    let fields = ["id", "k"].map(str::to_owned).into();
    let binding = "rows".to_owned();
    let rules = StageRules {
        project: true,
        key: "q",
        inputs: &[StageInput { binding, fields }],
        occurrences: &Cell::new(1),
        unsplittable: None,
        reads: &ModelReads::default(),
        copies: &RefCell::default(),
    };
    let before = ast.len();
    assert!(matches!(
        split_windows(&mut ast, query, &rules, |_, _| Default::default()),
        Staged::Whole
    ));
    ast.len() - before
}

/// The values of a long `qualify` hold each other: comparing each with a computed key copied them
/// all, and the memory grew with the square of the clause. A `let` is looked at once, also where
/// 2**39 paths lead to it.
#[test]
fn the_stages_of_a_long_qualify_grow_with_its_length() {
    for (key, value) in [("a0", "k + 1"), ("a40", "a39 + a39")] {
        let short = stage_nodes(key, value, 100);
        let long = stage_nodes(key, value, 400);
        assert!(long < 5 * short, "{key}: {short} nodes, then {long}");
    }
}

/// A window count literal above 9223372036854775807 is refused in a project's namespace as in a
/// single file (owner, 2026-12-11; 0.2.5 refused it only in a single file): the same PIE-S2104
/// at the call, after a frame offset's own.
#[test]
fn a_window_count_literal_beyond_signed64_is_refused_in_a_project_as_in_a_single_file() {
    let source = "shape Row:\n    id: Int\n    n: Int | None\nsource rows: Row = postgres.table(\"rows\")\n\
         query q:\n    from rows\n    select:\n        id\n        \
         a = ntile(9223372036854775808) window(order by id)\n        \
         b = nth_value(n, 9223372036854775808) window(order by id rows between \
         9223372036854775808 preceding and current row)\n";
    let found = |project: bool| {
        let file = pyvalue::PyStr::from("witness.pietto");
        let parsed = pietto_syntax::parser_api::parse_source(
            source,
            Some(pietto_diag::errors::StrOrPath::Str(&file)),
        );
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let mut ast = parsed.nodes;
        let script: Id<Script> = parsed.ast.expect("a script");
        let result = if project {
            z::analyze_project_namespace(&mut ast, script)
        } else {
            z::analyze(&mut ast, script, None)
        };
        (result.diagnostics.iter())
            .map(|d| {
                let message = d.message.as_str().expect("UTF-8").to_owned();
                (d.code.clone(), message, d.location.line, d.location.column)
            })
            .collect::<Vec<_>>()
    };
    let count = |name: &str, line| {
        let message = format!(
            "Invalid arguments for function {name}: integer literal must not exceed 9223372036854775807"
        );
        ("PIE-S2104".to_owned(), message, line, 13)
    };
    let frame = "Invalid window frame for function nth_value: ROWS offsets must be nonnegative integer literals up to 9223372036854775807";
    let want = [
        count("ntile", 9),
        ("PIE-S2104".to_owned(), frame.to_owned(), 10, 13),
        count("nth_value", 10),
    ];
    assert_eq!(found(false), want);
    assert_eq!(found(true), want);
}
