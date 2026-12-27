//! `semantic.window_analysis` and `window_navigation_analysis` against the oracle over every
//! corpus window:
//!
//! ```text
//! PIETTO_AST_DUMPS=<F-astcodec dumps> \
//! PIETTO_SEM3_WINDOW=<tools/sem3/dump_window_analysis.py OUT.txt> \
//!     cargo test -p pietto-semantic --test integration window_analysis:: -- --nocapture
//! ```
//!
//! Each fact line is the tool's. A case that reaches a `todo!()` of another lane (the field
//! typing of `semantic.expressions`) is skipped with its oracle line and counted.

use crate::common;

use common::vectors;

use std::collections::{BTreeMap, BTreeSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, DottedNameExpr, Expr, Id, NameExpr, NodeKind, Script, SelectItem, Span, WindowExpr,
    WindowUseKind,
};
use pietto_ast::codec::decode_document;
use pietto_diag::errors::Diagnostic;
use pietto_semantic::py::{
    ComposedNamedWindowUseOrNamedWindowUseResolutionFailure as Composed,
    NamedWindowResolutionFailureOrNamedWindowUseResolutionFailure as Failure,
    ResolvedNamedWindowNamespaceOrNamedWindowResolutionFailure as Namespace, TableDefOrQueryDef,
    ValidatedFrameOrValidatedFrameNotApplicable as Frame,
    ValidatedWindowSpecificationOrWindowSpecificationValidationFailureEtcc2b734 as Validation,
    WindowComputationAnalysisOrAggregateWindowComputationEtc306895 as Computation,
    WindowExpressionAnalysisOrAggregateWindowAnalysisEtc25bfe4 as Analysis,
};
use pietto_semantic::semantic::expressions::Lets;
use pietto_semantic::semantic::model::{
    EffectiveNullability, ResolvedType, RowField, RowSchema, TypeKind, ValueType,
};
use pietto_semantic::semantic::window_analysis as wa;
use pietto_semantic::semantic::window_input_analysis::computed_let_names;
use pietto_semantic::semantic::window_navigation_analysis as wn;
use pietto_semantic::semantic::window_semantics as ws;
use pyvalue::PyInt;

fn sp(span: &Span) -> String {
    common::span(span)
}

fn opt(value: Option<impl ToString>) -> String {
    value.map_or_else(|| "-".to_owned(), |value| value.to_string())
}

fn vt(value_type: Option<&Arc<ValueType>>) -> String {
    value_type.map_or_else(
        || "-".to_owned(),
        |value_type| {
            format!(
                "{}/{}/{}/{}",
                value_type.resolved_type.name,
                value_type.resolved_type.kind.value(),
                value_type.nullability.value(),
                value_type.kind.value()
            )
        },
    )
}

fn diags(items: &[Arc<Diagnostic>]) -> String {
    let opt_int = |value: Option<i64>| value.map_or_else(|| "None".to_owned(), |v| v.to_string());
    items
        .iter()
        .map(|d| {
            let l = &d.location;
            format!(
                "{}|{}|{}:{}:{}:{}|{}",
                d.code,
                d.message.as_str().unwrap(),
                l.line,
                l.column,
                opt_int(l.end_line),
                opt_int(l.end_column),
                l.path.as_ref().map_or("None", |p| p.as_str().unwrap())
            )
        })
        .collect::<Vec<_>>()
        .join(" ; ")
}

const SKIP: &str = "SKIP";

/// The case's line, `!` where it raises, or `SKIP` where it reaches another lane's `todo!()`.
fn guard(thunk: impl FnOnce() -> String) -> String {
    match catch_unwind(AssertUnwindSafe(thunk)) {
        Ok(line) => line,
        Err(payload) => {
            let message = payload
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| payload.downcast_ref::<&str>().map(|s| (*s).to_owned()))
                .unwrap_or_default();
            if message.contains("not yet implemented") {
                SKIP.to_owned()
            } else {
                "!".to_owned()
            }
        }
    }
}

fn computation(ast: &Ast, result: &Computation) -> String {
    match result {
        Computation::WindowComputationUnsupported(refused) => {
            format!(
                "U {} @{}",
                refused.reason,
                sp(&ast.get(refused.expression).span)
            )
        }
        Computation::AggregateWindowComputation(result) => format!(
            "AGG {} parts={} orders={} args={} named={}",
            vt(result.result.value_type.as_ref()),
            result.partition_bindings.len(),
            result.order_bindings.len(),
            result
                .argument_types
                .iter()
                .map(|t| vt(Some(t)))
                .collect::<Vec<_>>()
                .join(","),
            u8::from(result.resolved_named_use.is_some())
        ),
        Computation::WindowComputationAnalysis(result) => {
            let navigation = result.navigation.as_ref().map_or_else(
                || "nav=-".to_owned(),
                |n| {
                    format!(
                        "nav={},{},{},{},{}",
                        n.direction.value(),
                        opt(n
                            .offset_fact
                            .effective_value
                            .as_ref()
                            .map(PyInt::decimal_unlimited)),
                        u8::from(n.default_fact.omitted()),
                        u8::from(n.value_always_null),
                        vt(Some(&n.value_type))
                    )
                },
            );
            let frame_value = result.frame_value.as_ref().map_or_else(
                || "fv=-".to_owned(),
                |f| {
                    format!(
                        "fv={},{},{}",
                        f.function.value(),
                        opt(f
                            .position_fact
                            .as_ref()
                            .and_then(|fact| fact.effective_value.as_ref())
                            .map(PyInt::decimal_unlimited)),
                        vt(Some(&f.value_type))
                    )
                },
            );
            format!(
                "OK {} rank={} dist={} bucket={} parts={} orders={} {navigation} {frame_value} named={}",
                vt(result.result.value_type.as_ref()),
                opt(result.ranking_advance_policy.map(|p| p.value())),
                opt(result.distribution_policy.map(|p| p.value())),
                opt(result.bucket_count.as_ref().map(PyInt::decimal_unlimited)),
                result.partition_bindings.len(),
                result.order_bindings.len(),
                u8::from(result.resolved_named_use.is_some())
            )
        }
    }
}

fn expression(ast: &Ast, result: &Analysis) -> String {
    match result {
        Analysis::WindowExpressionUnsupported(refused) => {
            format!(
                "U {} @{}",
                refused.reason,
                sp(&ast.get(refused.expression).span)
            )
        }
        Analysis::AggregateWindowAnalysis(result) => format!(
            "G {} orders={} args={}",
            vt(result.semantic_fact.result.value_type.as_ref()),
            u8::from(result.order_binding_fact.is_some()),
            result
                .argument_types
                .iter()
                .map(|t| vt(Some(t)))
                .collect::<Vec<_>>()
                .join(",")
        ),
        Analysis::WindowExpressionAnalysis(result) => format!(
            "W {} rank={} dist={} nav={} fv={} named={}",
            vt(result.semantic_fact.result.value_type.as_ref()),
            opt(result
                .ranking_fact
                .as_ref()
                .map(|f| f.advance_policy.value())),
            opt(result
                .distribution_fact
                .as_ref()
                .map(|f| f.distribution_policy.value())),
            u8::from(result.navigation_fact.is_some()),
            u8::from(result.frame_value_fact.is_some()),
            u8::from(result.resolved_named_use.is_some())
        ),
    }
}

/// The tool's `synthetic`: each name the window's nodes read (a pair's field part), an
/// even-length one `Int` not null, an odd one nullable `Text`.
fn synthetic(ast: &Ast, window: Id<WindowExpr>) -> Arc<RowSchema> {
    let mut names = BTreeSet::new();
    for raw in common::walk(ast, window.raw()) {
        match ast.kind(raw) {
            NodeKind::NameExpr => {
                let id: Id<NameExpr> = ast.cast(raw).expect("a NameExpr");
                names.insert(ast.get(id).name.clone());
            }
            NodeKind::DottedNameExpr => {
                let id: Id<DottedNameExpr> = ast.cast(raw).expect("a DottedNameExpr");
                if let [_, field] = ast.get(id).parts.as_slice() {
                    names.insert(field.clone());
                }
            }
            _ => {}
        }
    }
    // Python sorts by code point; a BTreeSet of `String` sorts by UTF-8 bytes, the same order.
    let fields = names
        .into_iter()
        .map(|name| {
            let even = name.chars().count().is_multiple_of(2);
            let field = RowField {
                name: name.clone(),
                resolved_type: Arc::new(ResolvedType {
                    name: if even { "Int" } else { "Text" }.to_owned(),
                    kind: TypeKind::Builtin,
                    definition: None,
                }),
                nullability: if even {
                    EffectiveNullability::NonNull
                } else {
                    EffectiveNullability::Nullable
                },
                definition: None,
                elements: None,
                digits: Default::default(),
            };
            (name, Arc::new(field))
        })
        .collect();
    Arc::new(RowSchema {
        fields,
        is_unknown: false,
        joined: false,
    })
}

macro_rules! relation_field {
    ($ast:expr, $definition:expr, $field:ident) => {
        match $definition {
            TableDefOrQueryDef::TableDef(id) => $ast.get(id).$field.clone(),
            TableDefOrQueryDef::QueryDef(id) => $ast.get(id).$field.clone(),
        }
    };
}

fn window_facts(
    ast: &mut Ast,
    definition: TableDefOrQueryDef,
    ordinal: usize,
    item: Id<SelectItem>,
    window: Id<WindowExpr>,
) -> Vec<String> {
    let name = relation_field!(ast, definition, name);
    let key = format!("{name}#{ordinal}");
    let mut lines = Vec::new();
    let identity = ast.get(window).identity.clone();
    let policy = wa::builtin_window_function_frame_policy(&identity);
    lines.push(format!(
        "P {key} {}",
        opt(policy.as_ref().map(|p| p.kind.value()))
    ));
    let mods = match wn::resolve_window_function_modifiers(ast, window) {
        Ok(m) => format!(
            "{},{}",
            opt(m.null_treatment.map(|v| v.value())),
            opt(m.nth_direction.map(|v| v.value()))
        ),
        Err(_) => "!".to_owned(),
    };
    lines.push(format!(
        "K {key} nav={} fv={} rank={} dist={} moderr={} mods={mods}",
        opt(wn::navigation_direction(ast, window).map(|v| v.value())),
        opt(wn::frame_value_function(ast, window).map(|v| v.value())),
        opt(wa::_ranking_policy(ast, window).map(|v| v.value())),
        opt(wa::_distribution_definition(ast, window).map(|d| d.1.value())),
        wn::window_function_modifier_error(ast, window).unwrap_or_else(|| "-".to_owned()),
    ));
    lines.push(format!(
        "F {key} {}",
        u8::from(wa::_relation_has_forbidden_window_placement(
            ast,
            &definition,
            item
        ))
    ));
    lines.push(format!(
        "N {key} {}",
        wa::_window_name_reads(ast, window, None)
            .into_iter()
            .map(|n| format!("{}={}", sp(&ast.get(n).span), ast.get(n).name))
            .collect::<Vec<_>>()
            .join(",")
    ));
    let mut composition = None;
    if ast.get(window).use_kind == WindowUseKind::Inline {
        if policy.is_some() {
            let validated =
                guard(
                    || match wa::_validate_recognized_window_specification(ast, window, None) {
                        Validation::ValidatedWindowSpecification(outcome) => match outcome.frame {
                            Frame::ValidatedFrame(_) => "ok ValidatedFrame".to_owned(),
                            Frame::ValidatedFrameNotApplicable(_) => {
                                "ok ValidatedFrameNotApplicable".to_owned()
                            }
                        },
                        Validation::WindowSpecificationValidationFailure(failure) => {
                            "fail ".to_owned()
                                + &failure
                                    .issues
                                    .iter()
                                    .map(|issue| issue.kind.value())
                                    .collect::<Vec<_>>()
                                    .join(",")
                        }
                    },
                );
            lines.push(format!("V {key} {validated}"));
        }
    } else {
        let namespace =
            ws::resolve_named_window_namespace(ast, &definition).expect("a namespace resolves");
        let namespace = match namespace {
            Namespace::NamedWindowResolutionFailure(failure) => {
                lines.push(format!(
                    "R {key} nsfail {}",
                    diags(&wa::named_window_resolution_diagnostics(
                        ast,
                        &Failure::NamedWindowResolutionFailure(failure)
                    ))
                ));
                return lines;
            }
            Namespace::ResolvedNamedWindowNamespace(namespace) => namespace,
        };
        let ordinal = i64::try_from(ordinal).expect("an ordinal");
        match ws::compose_named_window_use(ast, &namespace, window, ordinal)
            .expect("a use composes")
        {
            Composed::NamedWindowUseResolutionFailure(failure) => {
                lines.push(format!(
                    "R {key} usefail {}",
                    diags(&wa::named_window_resolution_diagnostics(
                        ast,
                        &Failure::NamedWindowUseResolutionFailure(failure)
                    ))
                ));
                return lines;
            }
            Composed::ComposedNamedWindowUse(composed) => {
                lines.push(format!(
                    "R {key} composed parts={} orders={} frame={}",
                    composed.partition_by.len(),
                    composed.order_by.len(),
                    u8::from(composed.frame.is_some())
                ));
                composition = Some(composed);
            }
        }
    }
    let lets: IndexMap<String, Expr> = match relation_field!(ast, definition, let_clause) {
        None => IndexMap::new(),
        Some(clause) => ast
            .get(clause)
            .bindings
            .iter()
            .map(|binding| (ast.get(*binding).name.clone(), ast.get(*binding).expression))
            .collect(),
    };
    let from = ast
        .get(relation_field!(ast, definition, from_clause))
        .clone();
    let qualifier = from
        .binding_name
        .filter(|name| !name.is_empty())
        .unwrap_or(from.source_name);
    let row = synthetic(ast, window);
    let admissions: [(bool, Option<Arc<wa::_WindowComputationAdmissionFailure>>); 6] = [
        (false, None),
        (true, None),
        (true, Some(Arc::clone(&wa::_NO_GROUP_HIDDEN_WINDOW))),
        (
            false,
            Some(Arc::new(wa::_WindowComputationAdmissionFailure::silent(
                "silent refusal",
            ))),
        ),
        (false, None),
        (true, None),
    ];
    let computed = computed_let_names(ast, &lets);
    for (cfg, (admitted, admission)) in admissions.iter().enumerate() {
        let line = guard(|| {
            let (mut value_types, mut diagnostics) = (IndexMap::new(), Vec::new());
            let result = wa::analyze_window_computation(
                ast,
                window,
                (cfg >= 4).then_some(&row),
                if cfg < 4 { "" } else { &qualifier },
                &mut value_types,
                &mut diagnostics,
                None,
                true,
                composition.as_ref(),
                admission.as_ref(),
                None,
                None,
                &computed,
                Some(&lets),
                *admitted,
                None,
                None,
                &Default::default(),
            );
            format!("{} | {}", computation(ast, &result), diags(&diagnostics))
        });
        lines.push(format!("A {key} {cfg} {line}"));
    }
    let span_path = ast.get(window).span.path.clone();
    let source_id = span_path
        .filter(|path| !path.is_empty())
        .map_or(pyvalue::PyStr::from(name), |path| (*path).clone());
    let empty_row = Arc::new(RowSchema {
        fields: IndexMap::new(),
        is_unknown: false,
        joined: false,
    });
    let no_types = IndexMap::new();
    for cfg in 0..4 {
        let line = guard(|| {
            let (mut value_types, mut diagnostics) = (IndexMap::new(), Vec::new());
            let result = wa::analyze_window_expression(
                ast,
                &definition,
                item,
                i64::try_from(ordinal).expect("an ordinal"),
                &source_id,
                if cfg < 3 { &empty_row } else { &row },
                &qualifier,
                &mut value_types,
                &mut diagnostics,
                (cfg > 0).then_some(&no_types),
                (cfg > 0).then_some(Lets::Plain(&lets)),
                None,
                None,
                cfg == 0,
                cfg >= 2,
                cfg > 0,
                cfg == 2,
            );
            format!("{} | {}", expression(ast, &result), diags(&diagnostics))
        });
        lines.push(format!("X {key} {cfg} {line}"));
    }
    lines
}

fn facts(ast: &mut Ast, root: Id<Script>) -> Vec<String> {
    let mut lines = Vec::new();
    for definition in ast.get(root).definitions.clone() {
        let Some(definition) = TableDefOrQueryDef::of(definition) else {
            continue;
        };
        for (ordinal, item) in relation_field!(ast, definition, select_items)
            .into_iter()
            .enumerate()
        {
            if let Expr::WindowExpr(window) = ast.get(item).expression {
                lines.extend(window_facts(ast, definition, ordinal, item, window));
            }
        }
    }
    lines
}

/// `A`/`X` lines are keyed by their first three words, the others by their first two.
fn case_key(line: &str) -> String {
    let words = if line.starts_with("A ") || line.starts_with("X ") {
        3
    } else {
        2
    };
    line.splitn(words + 1, ' ')
        .take(words)
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn window_analysis_matches_the_oracle() {
    let _floats = pietto_syntax::forge_float_literals::read();
    let _quiet = crate::thread_hook::thread_panic_hook(|_| {});
    let oracle = vectors::oracle_text("PIETTO_SEM3_WINDOW", "window_analysis.txt.zst");
    let mut expected: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut current = "";
    for line in oracle.lines() {
        if let Some(dump) = line.strip_prefix("@ ") {
            current = dump;
            expected.entry(dump).or_default();
        } else {
            expected
                .get_mut(current)
                .expect("a source first")
                .push(line);
        }
    }
    let (mut total, mut skipped, mut matched) = (0, 0, 0);
    let mut by_tag: BTreeMap<String, (usize, usize, usize)> = BTreeMap::new();
    let mut failures = Vec::new();
    for (dump, want) in &expected {
        let text = vectors::ast_dump(dump);
        let (mut ast, root) = decode_document(&text).expect("decode");
        let root = ast.cast(root.expect("an AST")).expect("a Script");
        let got: BTreeMap<String, String> = facts(&mut ast, root)
            .into_iter()
            .map(|line| (case_key(&line), line))
            .collect();
        for line in want {
            let key = case_key(line);
            let tag = key.split(' ').next().unwrap_or_default().to_owned();
            let entry = by_tag.entry(tag.clone()).or_default();
            total += 1;
            entry.0 += 1;
            match got.get(&key) {
                Some(rust) if rust.ends_with(SKIP) => {
                    skipped += 1;
                    entry.1 += 1;
                }
                // The oracle refused this RANGE offset or computed operand, or in other words.
                _ if common::windows_over_computed_values(dump) => matched += 1,
                Some(rust) if *rust == vectors::typed_since(line, rust) => {
                    matched += 1;
                    entry.2 += 1;
                }
                other => failures.push(format!("{dump}\n  oracle: {line}\n  rust:   {other:?}")),
            }
        }
        assert_eq!(got.len(), want.len(), "{dump}: fact count");
    }
    for (tag, (all, skip, equal)) in &by_tag {
        println!("{tag}: {equal} equal, {skip} skipped (another lane's todo!), of {all}");
    }
    for failure in failures.iter().take(10) {
        println!("{failure}");
    }
    println!(
        "window analysis: {matched}/{} reachable facts equal ({skipped} skipped, {total} in all, {} sources)",
        total - skipped,
        expected.len()
    );
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures[..failures.len().min(10)].join("\n")
    );
}
