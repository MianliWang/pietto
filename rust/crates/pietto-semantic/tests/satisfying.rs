//! `semantic.satisfying.check_satisfying_clauses` against the oracle over every corpus script
//! with a `having` clause:
//!
//! ```text
//! PIETTO_AST_DUMPS=<F-astcodec dumps> \
//! PIETTO_SEM3_SATISFYING=<tools/sem3/dump_satisfying.py OUT.txt> \
//!     cargo test -p pietto-semantic --test satisfying -- --ignored --nocapture
//! ```
//!
//! A configuration that reaches a `todo!()` of another lane (sem2's `group_by`) is skipped
//! with its oracle line and counted.

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, DottedNameExpr, Expr, Id, NameExpr, NodeKind, Script, SelectItem,
};
use pietto_ast::codec::decode_document;
use pietto_semantic::py::TableDefOrQueryDef;
use pietto_semantic::semantic::model::{
    EffectiveNullability, ResolvedType, RowField, RowSchema, TypeKind, ValueType, ValueTypeKind,
};
use pietto_semantic::semantic::satisfying::check_satisfying_clauses;

fn field(name: &str) -> Arc<RowField> {
    let even = name.chars().count().is_multiple_of(2);
    Arc::new(RowField {
        name: name.to_owned(),
        resolved_type: Arc::new(ResolvedType {
            name: if even { "Int" } else { "Bool" }.to_owned(),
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
    })
}

fn schema(names: impl IntoIterator<Item = String>) -> Arc<RowSchema> {
    let mut fields = IndexMap::new();
    for name in names {
        fields.entry(name.clone()).or_insert_with(|| field(&name));
    }
    Arc::new(RowSchema {
        fields,
        is_unknown: false,
        joined: false,
    })
}

fn synthetic_input(ast: &Ast, definition: TableDefOrQueryDef) -> Arc<RowSchema> {
    let mut names = BTreeSet::new();
    for raw in common::walk(ast, definition.raw()) {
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
    schema(names)
}

fn select_items(ast: &Ast, definition: TableDefOrQueryDef) -> Vec<Id<SelectItem>> {
    match definition {
        TableDefOrQueryDef::TableDef(id) => ast.get(id).select_items.clone(),
        TableDefOrQueryDef::QueryDef(id) => ast.get(id).select_items.clone(),
    }
}

fn synthetic_output(ast: &Ast, definition: TableDefOrQueryDef) -> Arc<RowSchema> {
    schema(
        select_items(ast, definition)
            .into_iter()
            .filter_map(|item| {
                let item = ast.get(item);
                item.alias.clone().or_else(|| match item.expression {
                    Expr::NameExpr(id) => Some(ast.get(id).name.clone()),
                    Expr::DottedNameExpr(id) => ast.get(id).parts.last().cloned(),
                    _ => None,
                })
            }),
    )
}

fn vt(value_type: &ValueType) -> String {
    format!(
        "{}/{}/{}/{}",
        value_type.resolved_type.name,
        value_type.resolved_type.kind.value(),
        value_type.nullability.value(),
        value_type.kind.value()
    )
}

fn run(ast: &mut Ast, script: Id<Script>, cfg: usize) -> String {
    let relations: Vec<TableDefOrQueryDef> = ast
        .get(script)
        .definitions
        .iter()
        .filter_map(|d| TableDefOrQueryDef::of(*d))
        .collect();
    let mut outputs = IndexMap::new();
    let mut inputs = IndexMap::new();
    let mut lets = IndexMap::new();
    let mut projection = IndexMap::new();
    if cfg == 1 {
        for &d in &relations {
            outputs.insert(d, synthetic_output(ast, d));
            inputs.insert(d, synthetic_input(ast, d));
            let clause = match d {
                TableDefOrQueryDef::TableDef(id) => ast.get(id).let_clause,
                TableDefOrQueryDef::QueryDef(id) => ast.get(id).let_clause,
            };
            if let Some(clause) = clause {
                let map: IndexMap<String, Expr> = ast
                    .get(clause)
                    .bindings
                    .iter()
                    .map(|b| (ast.get(*b).name.clone(), ast.get(*b).expression))
                    .collect();
                lets.insert(d, map);
            }
        }
    } else if cfg == 2 {
        let int = Arc::new(ValueType {
            resolved_type: Arc::new(ResolvedType {
                name: "Int".to_owned(),
                kind: TypeKind::Builtin,
                definition: None,
            }),
            nullability: EffectiveNullability::NonNull,
            kind: ValueTypeKind::Known,
        });
        for &d in &relations {
            for item in select_items(ast, d) {
                projection.insert(ast.get(item).expression, Arc::clone(&int));
            }
        }
    }
    let (predicates, diagnostics) = check_satisfying_clauses(
        ast,
        script,
        &IndexMap::new(),
        &IndexMap::new(),
        &outputs,
        (cfg == 1).then_some(&lets),
        None,
        None,
        cfg > 0,
        (cfg == 2).then_some(&projection),
        (cfg == 1).then_some(&inputs),
    );
    let facts: Vec<String> = predicates
        .iter()
        .map(|(d, info)| {
            let name = match *d {
                TableDefOrQueryDef::TableDef(id) => ast.get(id).name.clone(),
                TableDefOrQueryDef::QueryDef(id) => ast.get(id).name.clone(),
            };
            let outputs: Vec<&str> = info.output_expressions.keys().map(String::as_str).collect();
            let types: Vec<String> = info
                .expression_value_types
                .iter()
                .map(|(e, t)| format!("{}={}", common::sp(ast, e.raw()), vt(t)))
                .collect();
            format!("{name} outputs={} {}", outputs.join(","), types.join(","))
        })
        .collect();
    let opt = |v: Option<i64>| v.map_or_else(|| "None".to_owned(), |v| v.to_string());
    let diags: Vec<String> = diagnostics
        .iter()
        .map(|d| {
            let l = &d.location;
            format!(
                "{}|{}|{}:{}:{}:{}",
                d.code,
                d.message.as_str().unwrap(),
                l.line,
                l.column,
                opt(l.end_line),
                opt(l.end_column)
            )
        })
        .collect();
    format!("{} | {}", facts.join(" ; "), diags.join(" ; "))
}

#[test]
#[ignore = "needs PIETTO_AST_DUMPS and PIETTO_SEM3_SATISFYING from tools/sem3/dump_satisfying.py"]
fn satisfying_matches_the_oracle() {
    std::panic::set_hook(Box::new(|_| {}));
    let dumps = std::env::var_os("PIETTO_AST_DUMPS").expect("PIETTO_AST_DUMPS");
    let oracle = std::fs::read_to_string(
        std::env::var_os("PIETTO_SEM3_SATISFYING").expect("PIETTO_SEM3_SATISFYING"),
    )
    .expect("facts");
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
    let (mut total, mut skipped, mut matched, mut failures) = (0, 0, 0, Vec::new());
    for (dump, want) in &expected {
        let text = std::fs::read_to_string(Path::new(&dumps).join(dump)).expect("dump");
        for (cfg, line) in want.iter().enumerate() {
            total += 1;
            let (mut ast, root) = decode_document(&text).expect("decode");
            let script = ast.cast(root.expect("an AST")).expect("a Script");
            let got = match catch_unwind(AssertUnwindSafe(|| run(&mut ast, script, cfg))) {
                Ok(got) => format!("C {cfg} {got}"),
                Err(payload) => {
                    let message = payload
                        .downcast_ref::<String>()
                        .cloned()
                        .or_else(|| payload.downcast_ref::<&str>().map(|s| (*s).to_owned()))
                        .unwrap_or_default();
                    if message.contains("not yet implemented") {
                        skipped += 1;
                        continue;
                    }
                    format!("C {cfg} !")
                }
            };
            if got == *line {
                matched += 1;
            } else {
                failures.push(format!("{dump}\n  oracle: {line}\n  rust:   {got}"));
            }
        }
    }
    println!(
        "satisfying: {matched}/{} reachable cases equal ({skipped} skipped, {total} in all, {} sources)",
        total - skipped,
        expected.len()
    );
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures[..failures.len().min(8)].join("\n")
    );
}
