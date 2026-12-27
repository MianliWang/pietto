//! `tests/test_semantic_window_ordering.py`: every test runs
//! `_exercise_contract_case(group, case)`; [`exercise`] is that dispatcher
//! and each Rust test runs its Python twin's case list. Python built forged
//! relations from a second parse of the same program; here they are forged
//! in the one arena (an `Id` names a node of one arena only). Group 69 (IR
//! lowering) is in `pietto-ir/tests/forge_l5fp_sem2.rs`.

use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, Definition, DottedNameExpr, Expr, Id, OrderItem, QueryDef, Script, SelectItem,
};
use pietto_diag::errors::{Diagnostic, SourceLocation};
use pietto_project_core::_project::model::{
    ProjectResolvedType, ProjectResolvedTypeKind, ProjectRowField, ProjectRowFieldNullability,
    ProjectRowFieldProvenanceKind, ProjectRowResultRole, ProjectRowSchema, ProjectSymbol,
    ProjectSymbolKind, ProjectSymbolNamespace,
};
use pietto_project_core::_project::row_dependency_graph::ProjectRowDependencyNodeKind;
use pietto_project_core::_project::window_semantics::{
    WindowDependencyRole as Role, WindowResultProjectFact, build_window_result_project_fact,
};
use pietto_project_core::py::{
    DefinitionOrValuesRelationDefEtcab6652 as SymbolDefinition,
    WindowResultProjectFactOrWindowExpressionUnsupported as ProjectOutcome,
};
use pietto_semantic::py::{
    SourceDefOrTableDefOrQueryDef, TableDefOrQueryDef,
    WindowExpressionAnalysisOrAggregateWindowAnalysisEtc25bfe4 as Analysis,
};
use pietto_semantic::semantic::analyzer::analyze;
use pietto_semantic::semantic::model::{EffectiveNullability, RowSchema, ValueType, ValueTypeKind};
use pietto_semantic::semantic::window_analysis::analyze_window_expression;
use pietto_semantic::semantic::window_semantics::{
    WindowExpressionAnalysis, WindowOrderBindingFact,
};
use pyvalue::PyStr;

use crate::forge::{self, hash_of};
use crate::{assert_py_err, replace};

const IDENTITIES: [&str; 6] = [
    "row_number",
    "rank",
    "dense_rank",
    "percent_rank",
    "cume_dist",
    "ntile",
];
const PATH: &str = "slice11.pietto";

type Order<'a> = &'a [(&'a str, Option<&'a str>)];

/// `_call(function_name, bucket_count)`.
fn call(function_name: &str) -> String {
    if function_name == "ntile" {
        "ntile(4)".to_owned()
    } else {
        format!("{function_name}()")
    }
}

/// `_program(...)`'s keyword arguments the tests use.
#[derive(Clone, Copy)]
struct Program<'a> {
    call: &'a str,
    partition: &'a [&'a str],
    order: Order<'a>,
    upstream: bool,
    where_: bool,
    final_order: Option<&'a str>,
    limit: bool,
}

const DEFAULT: Program<'static> = Program {
    call: "rank()",
    partition: &[],
    order: &[("observed_at", None)],
    upstream: false,
    where_: false,
    final_order: None,
    limit: false,
};

/// The `query <name>:` block of `_program(...)` over `input`.
fn relation_text(name: &str, input: &str, program: &Program) -> String {
    let mut lines = vec![format!("query {name}:"), format!("    from {input}")];
    if program.where_ {
        lines.push("    where id > 0".to_owned());
    }
    lines.push("    select:".to_owned());
    lines.push(format!("        ranking_value = {} window(", program.call));
    let partition: Vec<String> = program
        .partition
        .iter()
        .map(|value| value.to_string())
        .collect();
    let order: Vec<String> = (program.order.iter())
        .map(|(value, direction)| match direction {
            Some(direction) => format!("{value} {direction}"),
            None => value.to_string(),
        })
        .collect();
    for (head, values) in [("partition by", partition), ("order by", order)] {
        if !values.is_empty() {
            lines.push(format!("            {head}"));
            let last = values.len() - 1;
            for (index, value) in values.iter().enumerate() {
                let comma = if index < last { "," } else { "" };
                lines.push(format!("                {value}{comma}"));
            }
        }
    }
    lines.last_mut().expect("a line").push(')');
    if let Some(final_order) = program.final_order {
        lines.push("    order by:".to_owned());
        lines.push(format!("        {final_order}"));
    }
    if program.limit {
        lines.push("    limit 10".to_owned());
    }
    lines.join("\n") + "\n"
}

/// `_program(...)`.
fn program(program: &Program) -> String {
    let mut prefix = concat!(
        "shape Row:\n",
        "    id: Int\n",
        "    observed_at: Timestamp\n",
        "    label: Text | None\n",
        "    nullable_id: Int | None\n",
        "source rows: Row = postgres.table(\"rows\")\n",
    )
    .to_owned();
    let mut input = "rows";
    if program.upstream {
        prefix += concat!(
            "table intermediate:\n",
            "    from rows\n",
            "    select:\n",
            "        id\n",
            "        observed_at\n",
            "        label\n",
            "        nullable_id\n",
        );
        input = "intermediate";
    }
    prefix + &relation_text("ranked", input, program)
}

struct Outcome {
    result: Analysis,
    diagnostics: Vec<Arc<Diagnostic>>,
    values: IndexMap<Expr, Arc<ValueType>>,
}

impl Outcome {
    /// `type(result) is WindowExpressionAnalysis` with no diagnostics.
    fn analysis(&self) -> Arc<WindowExpressionAnalysis> {
        assert!(
            self.diagnostics.is_empty(),
            "{:?}",
            codes(&self.diagnostics)
        );
        match &self.result {
            Analysis::WindowExpressionAnalysis(result) => result.clone(),
            other => panic!("{other:?}"),
        }
    }

    /// `type(result) is WindowExpressionUnsupported` with these codes.
    fn assert_unsupported(&self, code: &str) {
        assert!(
            matches!(self.result, Analysis::WindowExpressionUnsupported(_)),
            "{:?}",
            self.result
        );
        assert_eq!(codes(&self.diagnostics), [code]);
    }
}

fn codes(diagnostics: &[Arc<Diagnostic>]) -> Vec<String> {
    diagnostics.iter().map(|item| item.code.clone()).collect()
}

/// One parsed file (`_parsed_relation`) whose relations are analyzed in its arena.
struct Parsed {
    ast: Ast,
    script: Id<Script>,
}

impl Parsed {
    fn new(source: &str) -> Self {
        let (ast, script) = forge::parse(source, PATH);
        Self { ast, script }
    }

    fn query(&self, name: &str) -> Id<QueryDef> {
        (self.ast.get(self.script).definitions.iter())
            .find_map(|definition| match definition {
                Definition::QueryDef(query) if self.ast.get(*query).name == name => Some(*query),
                _ => None,
            })
            .expect(name)
    }

    /// `_input_schema(script, relation)`.
    fn input_schema(&mut self, relation: Id<QueryDef>) -> Arc<RowSchema> {
        let from = self.ast.get(relation).from_clause;
        let semantic = analyze(&mut self.ast, self.script, None);
        match semantic.model.from_resolutions[&from] {
            SourceDefOrTableDefOrQueryDef::SourceDef(source) => {
                semantic.model.source_row_schemas[&source].clone()
            }
            SourceDefOrTableDefOrQueryDef::TableDef(table) => {
                semantic.model.relation_row_schemas[&TableDefOrQueryDef::TableDef(table)].clone()
            }
            SourceDefOrTableDefOrQueryDef::QueryDef(query) => {
                semantic.model.relation_row_schemas[&TableDefOrQueryDef::QueryDef(query)].clone()
            }
        }
    }

    /// `_analysis(...)` of `relation`: its first window item (or `item`),
    /// over `schema` (or the relation's input schema).
    fn analyze(
        &mut self,
        relation: Id<QueryDef>,
        item: Option<Id<SelectItem>>,
        schema: Option<Arc<RowSchema>>,
    ) -> Outcome {
        let schema = schema.unwrap_or_else(|| self.input_schema(relation));
        let items = self.ast.get(relation).select_items.clone();
        let ordinal = (items.iter())
            .position(|item| matches!(self.ast.get(*item).expression, Expr::WindowExpr(_)))
            .expect("a window item");
        let qualifier = self
            .ast
            .get(self.ast.get(relation).from_clause)
            .source_name
            .clone();
        let (mut values, mut diagnostics) = (IndexMap::new(), Vec::new());
        let result = analyze_window_expression(
            &mut self.ast,
            &TableDefOrQueryDef::QueryDef(relation),
            item.unwrap_or(items[ordinal]),
            ordinal as i64,
            &PyStr::from(PATH),
            &schema,
            &qualifier,
            &mut values,
            &mut diagnostics,
            None,
            None,
            None,
            None,
            true,
            false,
            false,
            false,
        );
        Outcome {
            result,
            diagnostics,
            values,
        }
    }

    /// `_analysis(source)` of the file's `ranked` relation.
    fn ranked(&mut self) -> Outcome {
        let relation = self.query("ranked");
        self.analyze(relation, None, None)
    }
}

/// `_analysis(_program(...))`.
fn analysis(program_: &Program) -> (Parsed, Outcome) {
    let mut parsed = Parsed::new(&program(program_));
    let outcome = parsed.ranked();
    (parsed, outcome)
}

/// `_canonical_analysis(function_name, order=, partition=, upstream=)`.
fn canonical(
    function_name: &str,
    order: Order,
    partition: &[&str],
    upstream: bool,
) -> (Parsed, Arc<WindowExpressionAnalysis>) {
    let call = call(function_name);
    let (parsed, outcome) = analysis(&Program {
        call: &call,
        partition,
        order,
        upstream,
        ..DEFAULT
    });
    let result = outcome.analysis();
    (parsed, result)
}

/// `_positive_case(group, case)`'s function, order, partition and upstream.
fn positive_inputs(
    group: u32,
    case: usize,
) -> (
    &'static str,
    Vec<(String, Option<&'static str>)>,
    &'static [&'static str],
    bool,
) {
    let function_name = if group == 34 {
        ["rank", "dense_rank", "percent_rank", "cume_dist"][case % 4]
    } else {
        IDENTITIES[case % 6]
    };
    let owned = |order: &[(&str, Option<&'static str>)]| -> Vec<(String, Option<&'static str>)> {
        order
            .iter()
            .map(|(value, direction)| (value.to_string(), *direction))
            .collect()
    };
    let order = match group {
        22 => owned(&[("rows.observed_at", None)]),
        23 => owned(&[("observed_at", Some("asc"))]),
        24 => owned(&[("observed_at", Some("desc"))]),
        25 if case < 6 => owned(&[("id", None), ("observed_at", Some("desc"))]),
        25 => owned(&[("id", Some("asc")), ("label", Some("desc"))]),
        26 => owned(&[
            ("id", None),
            ("observed_at", Some("desc")),
            ("label", Some("asc")),
        ]),
        27 => owned(&[("id", None), ("id", Some("desc")), ("label", Some("asc"))]),
        28 if case < 6 => owned(&[("id", None), ("label", Some("desc"))]),
        28 => owned(&[("label", Some("desc")), ("id", None)]),
        29 => {
            let upstream = case % 2 == 1;
            let qualifier = if upstream { "intermediate" } else { "rows" };
            let field = if case % 4 >= 2 {
                format!("{qualifier}.observed_at")
            } else {
                "observed_at".to_owned()
            };
            return (function_name, vec![(field, Some("desc"))], &[], upstream);
        }
        30 => owned(&[("nullable_id", None), ("label", Some("desc"))]),
        _ => owned(&[("observed_at", None)]),
    };
    let partition: &[&str] = if group == 31 { &["id", "label"] } else { &[] };
    (function_name, order, partition, false)
}

/// `_positive_case(group, case)`.
fn positive(group: u32, case: usize) -> (Parsed, Arc<WindowExpressionAnalysis>) {
    let (function_name, order, partition, upstream) = positive_inputs(group, case);
    let order: Vec<(&str, Option<&str>)> = order
        .iter()
        .map(|(value, direction)| (value.as_str(), *direction))
        .collect();
    canonical(function_name, &order, partition, upstream)
}

/// `_positive_case(25, case)` and `_positive_case(28, case + 6)` in one arena:
/// the second as a `query other` after the first.
fn positive_and_other(
    case: usize,
) -> (
    Parsed,
    Arc<WindowExpressionAnalysis>,
    Arc<WindowExpressionAnalysis>,
) {
    let (function_name, order, ..) = positive_inputs(25, case);
    let (_, other_order, ..) = positive_inputs(28, case + 6);
    let as_order = |order: &[(String, Option<&'static str>)]| -> Vec<(String, Option<&str>)> {
        order.to_vec()
    };
    let call = call(function_name);
    let first: Vec<(&str, Option<&str>)> = order
        .iter()
        .map(|(value, direction)| (value.as_str(), *direction))
        .collect();
    let second_owned = as_order(&other_order);
    let second: Vec<(&str, Option<&str>)> = (second_owned.iter())
        .map(|(value, direction)| (value.as_str(), *direction))
        .collect();
    let base = Program {
        call: &call,
        order: &first,
        ..DEFAULT
    };
    let source = program(&base)
        + &relation_text(
            "other",
            "rows",
            &Program {
                order: &second,
                ..base
            },
        );
    let mut parsed = Parsed::new(&source);
    let result = parsed.ranked().analysis();
    let other_relation = parsed.query("other");
    let other = parsed.analyze(other_relation, None, None).analysis();
    (parsed, result, other)
}

fn order_names(ast: &Ast, result: &WindowExpressionAnalysis) -> Vec<String> {
    (result.order_binding_fact.bindings.iter())
        .map(|binding| match ast.get(binding.order_item).expression {
            Expr::NameExpr(name) => ast.get(name).name.clone(),
            Expr::DottedNameExpr(dotted) => ast.get(dotted).parts.join("."),
            other => panic!("{other:?}"),
        })
        .collect()
}

/// `_assert_diagnostic(source, code)`.
fn assert_diagnostic(program_: &Program, code: &str) {
    analysis(program_).1.assert_unsupported(code);
}

/// `replace(item, ...)` pushed as a new node.
fn replaced<T: pietto_ast::ast_nodes::AstNode + Clone>(
    ast: &mut Ast,
    id: Id<T>,
    change: impl FnOnce(&mut T),
) -> Id<T> {
    let mut node = ast.get(id).clone();
    change(&mut node);
    forge::push(ast, node).unwrap()
}

/// `replace(relation, select_items=(*select_items[:-1], item))`.
fn with_last_item(ast: &mut Ast, relation: Id<QueryDef>, item: Id<SelectItem>) -> Id<QueryDef> {
    replaced(ast, relation, |query| {
        *query.select_items.last_mut().expect("an item") = item
    })
}

/// `_project_schema()`.
fn project_schema() -> Arc<ProjectRowSchema> {
    let field = |name: &str, type_name: &str, nullability| {
        let field = ProjectRowField {
            name: name.to_owned(),
            resolved_type: Arc::new(ProjectResolvedType {
                name: type_name.to_owned(),
                kind: ProjectResolvedTypeKind::Builtin,
                symbol: None,
                nested: None,
                digits: Default::default(),
            }),
            nullability,
            field_def: None,
            provenance: None,
            result_role: ProjectRowResultRole::OrdinaryRowValue,
        };
        (name.to_owned(), Arc::new(field))
    };
    Arc::new(ProjectRowSchema {
        fields: IndexMap::from([
            field("id", "Int", ProjectRowFieldNullability::NonNull),
            field(
                "observed_at",
                "Timestamp",
                ProjectRowFieldNullability::NonNull,
            ),
            field("label", "Text", ProjectRowFieldNullability::Nullable),
            field("nullable_id", "Int", ProjectRowFieldNullability::Nullable),
        ]),
        is_unknown: false,
    })
}

/// `_project_fact(function_name, partition=, order=)` (over `rows`).
fn project_fact(
    function_name: &str,
    partition: &[&str],
    order: Order,
) -> (Ast, Arc<WindowResultProjectFact>) {
    let call = call(function_name);
    let Parsed { mut ast, script } = Parsed::new(&program(&Program {
        call: &call,
        partition,
        order,
        ..DEFAULT
    }));
    let relation = forge::last_query(&ast, script);
    let source = (ast.get(script).definitions.iter())
        .find(|definition| matches!(definition, Definition::SourceDef(source) if ast.get(*source).name == "rows"))
        .copied()
        .expect("the rows source");
    let symbol = Arc::new(ProjectSymbol {
        namespace: ProjectSymbolNamespace::Relation,
        kind: ProjectSymbolKind::Source,
        name: "rows".to_owned(),
        path: PyStr::from(PATH),
        location: Arc::new(SourceLocation {
            path: Some(PyStr::from(PATH)),
            line: 1,
            column: 1,
            end_line: None,
            end_column: None,
        }),
        definition: SymbolDefinition::Definition(source),
    });
    let items = ast.get(relation).select_items.clone();
    let result = build_window_result_project_fact(
        &mut ast,
        &pietto_project_core::py::TableDefOrQueryDef::QueryDef(relation),
        *items.last().expect("an item"),
        items.len() as i64 - 1,
        &PyStr::from(PATH),
        &project_schema(),
        &symbol,
        None,
        None,
    );
    match result {
        ProjectOutcome::WindowResultProjectFact(fact) => (ast, fact),
        other => panic!("{other:?}"),
    }
}

/// `_exercise_contract_case(group, case)`.
fn exercise(group: u32, case: usize) {
    match group {
        15 => {
            // Variants 0, 3 and 5 (`object()` for order_item, value_type,
            // effective_direction: TypeError) are type-enforced:
            // `Id<OrderItem>`, `Arc<ValueType>`, `String`.
            let (mut parsed, result) = positive(25, case);
            let ast = &mut parsed.ast;
            let binding = result.order_binding_fact.bindings[0].clone();
            let known = binding.value_type.clone();
            let span = ast
                .node(ast.get(binding.order_item).expression.raw())
                .span()
                .expect("a span")
                .clone();
            let order_item = |ast: &mut Ast, expression: Expr| {
                forge::push(
                    ast,
                    OrderItem {
                        span: span.clone(),
                        expression,
                        direction: None,
                        nulls: None,
                    },
                )
                .unwrap()
            };
            match case % 8 {
                1 => {
                    let literal = Expr::LiteralExpr(forge::literal(ast, span.clone(), 1));
                    let item = order_item(ast, literal);
                    assert_py_err!(replace!(*binding, order_item = item; ast), TypeError);
                }
                2 => {
                    let parts = ["a", "b", "c"].map(str::to_owned).to_vec();
                    let dotted = forge::push(
                        ast,
                        DottedNameExpr {
                            span: span.clone(),
                            parts,
                        },
                    )
                    .unwrap();
                    let item = order_item(ast, Expr::DottedNameExpr(dotted));
                    assert_py_err!(replace!(*binding, order_item = item; ast), ValueError);
                }
                4 => {
                    let unknown = Arc::new(ValueType {
                        resolved_type: known.resolved_type.clone(),
                        nullability: known.nullability,
                        kind: ValueTypeKind::Unknown,
                        digits: Default::default(),
                    });
                    assert_py_err!(replace!(*binding, value_type = unknown; ast), ValueError);
                }
                6 => {
                    assert_py_err!(
                        replace!(*binding, effective_direction = "sideways".to_owned(); ast),
                        ValueError
                    );
                }
                7 => {
                    let opposite = if binding.effective_direction == "asc" {
                        "desc"
                    } else {
                        "asc"
                    };
                    assert_py_err!(
                        replace!(*binding, effective_direction = opposite.to_owned(); ast),
                        ValueError
                    );
                }
                _ => {}
            }
        }
        17 => {
            // Variants 0, 1 and 3 (`object()` fact, a list, an `object()`
            // member: TypeError) are type-enforced: `Arc<WindowExpressionSemanticFact>`,
            // `Vec<Arc<WindowOrderFieldBinding>>`.
            let (parsed, result, other) = positive_and_other(case);
            let fact: &WindowOrderBindingFact = &result.order_binding_fact;
            match case % 6 {
                2 => {
                    assert_py_err!(replace!(*fact, bindings = vec![]; &parsed.ast), ValueError);
                }
                4 => {
                    assert_py_err!(
                        replace!(*fact, bindings = other.order_binding_fact.bindings.clone(); &parsed.ast),
                        ValueError
                    );
                }
                _ => {}
            }
        }
        18 => {
            let (first_parsed, first) = positive(27, case);
            let (_, second) = positive(27, case);
            assert_eq!(first.order_binding_fact, second.order_binding_fact);
            assert_eq!(
                hash_of(&first.order_binding_fact),
                hash_of(&second.order_binding_fact)
            );
            assert_eq!(
                order_names(&first_parsed.ast, &first),
                ["id", "id", "label"]
            );
            assert_eq!(
                first.order_binding_fact.effective_directions(),
                ["asc", "desc", "asc"]
            );
        }
        20 => {
            // Variant 0 (`object()`: TypeError) is type-enforced:
            // `Arc<WindowOrderBindingFact>`.
            let (parsed, result, other) = positive_and_other(case);
            if case % 3 == 1 {
                assert_py_err!(
                    replace!(*result, order_binding_fact = other.order_binding_fact.clone(); &parsed.ast),
                    ValueError
                );
            }
        }
        21..=34 => {
            let (parsed, result) = positive(group, case);
            let ast = &parsed.ast;
            let fact = &result.order_binding_fact;
            assert!(Arc::ptr_eq(&fact.semantic_fact, &result.semantic_fact));
            assert_eq!(
                fact.order_items(),
                ast.get(ast.get(result.semantic_fact.expression).spec)
                    .order_by
            );
            assert!(!fact.bindings.is_empty());
            if group == 30 {
                assert!(
                    fact.bindings
                        .iter()
                        .all(|item| item.value_type.nullability == EffectiveNullability::Nullable)
                );
            }
            if group == 31 {
                assert_eq!(result.partition_binding_fact.bindings.len(), 2);
            }
            if group == 33 {
                assert_eq!(positive(group, case).1.order_binding_fact, *fact);
            }
            if group == 34 {
                let peer_key = match (&result.ranking_fact, &result.distribution_fact) {
                    (Some(ranking), _) => ranking.peer_key(ast),
                    (None, Some(distribution)) => distribution.peer_key(ast),
                    (None, None) => panic!("no peer fact"),
                };
                assert!(!peer_key.is_empty());
            }
        }
        40 => {
            let expression = ["id + 1", "1", "lower(label)"][(case / 6) % 3];
            let call = call(IDENTITIES[case % 6]);
            assert_diagnostic(
                &Program {
                    call: &call,
                    order: &[(expression, None)],
                    ..DEFAULT
                },
                "PIE-S2103",
            );
        }
        42 => {
            let call = call(IDENTITIES[case % 6]);
            assert_diagnostic(
                &Program {
                    call: &call,
                    order: &[("missing_name", None)],
                    ..DEFAULT
                },
                "PIE-S2102",
            );
        }
        43 => {
            let qualifier = ["wrong", "rows.original", "a.b"][(case / 6) % 3];
            let field = format!("{qualifier}.observed_at");
            let call = call(IDENTITIES[case % 6]);
            assert_diagnostic(
                &Program {
                    call: &call,
                    order: &[(&field, None)],
                    upstream: true,
                    ..DEFAULT
                },
                "PIE-S2102",
            );
        }
        44 => {
            let call = call(IDENTITIES[case % 6]);
            let mut parsed = Parsed::new(&program(&Program {
                call: &call,
                ..DEFAULT
            }));
            let relation = parsed.query("ranked");
            let unknown = Arc::new(RowSchema {
                fields: IndexMap::new(),
                is_unknown: true,
                joined: false,
            });
            parsed
                .analyze(relation, None, Some(unknown))
                .assert_unsupported("PIE-S2103");
        }
        45 => {
            let call = call(IDENTITIES[case % 6]);
            let (_, outcome) = analysis(&Program {
                call: &call,
                order: &[("missing_first", None), ("missing_second", None)],
                ..DEFAULT
            });
            outcome.assert_unsupported("PIE-S2102");
            assert!(
                outcome.diagnostics[0]
                    .message
                    .as_str()
                    .unwrap()
                    .contains("missing_first")
            );
        }
        46 => {
            // `_analysis_with_order_items(name, invalid)` (partition `id`) in
            // one arena: the canonical `(id, observed_at)` items, the last
            // with direction "sideways", replace the window's order.
            let call = call(IDENTITIES[case % 6]);
            let mut parsed = Parsed::new(&program(&Program {
                call: &call,
                partition: &["id"],
                order: &[("id", None), ("observed_at", None)],
                ..DEFAULT
            }));
            let relation = parsed.query("ranked");
            let ast = &mut parsed.ast;
            let item = *ast.get(relation).select_items.last().expect("an item");
            let Expr::WindowExpr(window) = ast.get(item).expression else {
                panic!("a window")
            };
            let mut invalid = ast.get(ast.get(window).spec).order_by.clone();
            let last = invalid.pop().expect("an order item");
            invalid.push(replaced(ast, last, |order| {
                order.direction = Some("sideways".to_owned())
            }));
            let spec = replaced(ast, ast.get(window).spec, |spec| {
                spec.order_by = invalid.clone()
            });
            let window = replaced(ast, window, |window| window.spec = spec);
            let item = replaced(ast, item, |item| item.expression = Expr::WindowExpr(window));
            let forged = with_last_item(ast, relation, item);
            let schema = parsed.input_schema(relation);
            let outcome = parsed.analyze(forged, Some(item), Some(schema));
            outcome.assert_unsupported("PIE-S2103");
            assert!(invalid.iter().all(|order| {
                outcome
                    .values
                    .contains_key(&parsed.ast.get(*order).expression)
            }));
        }
        48 => {
            let function_name = IDENTITIES[case % 6];
            let (mut parsed, canonical) =
                canonical(function_name, &[("observed_at", None)], &[], false);
            let relation = parsed.query("ranked");
            let item = *parsed
                .ast
                .get(relation)
                .select_items
                .last()
                .expect("an item");
            let missing_alias = replaced(&mut parsed.ast, item, |item| item.alias = None);
            let forged = with_last_item(&mut parsed.ast, relation, missing_alias);
            let schema = parsed.input_schema(relation);
            let outcome = parsed.analyze(forged, Some(missing_alias), Some(schema));
            assert_eq!(canonical.semantic_fact.identity.name, function_name);
            outcome.assert_unsupported("PIE-S2103");
        }
        49 => assert_diagnostic(
            &Program {
                call: "ntile(0)",
                order: &[("id", None), ("observed_at", Some("desc"))],
                ..DEFAULT
            },
            "PIE-S2104",
        ),
        54 => {
            let source = program(&Program {
                order: &[("observed_at collate locale_name", None)],
                ..DEFAULT
            });
            let path = PyStr::from("slice11-invalid.pietto");
            let parsed = pietto_syntax::parser_api::parse_source(
                &source,
                Some(pietto_diag::errors::StrOrPath::Str(&path)),
            );
            assert!(!parsed.diagnostics.is_empty());
        }
        55 => {
            let call = call(IDENTITIES[case % 6]);
            let (_, outcome) = analysis(&Program {
                call: &call,
                order: &[("id", None), ("observed_at", Some("desc"))],
                where_: true,
                final_order: Some("observed_at"),
                limit: true,
                ..DEFAULT
            });
            outcome.analysis();
        }
        57..=65 => {
            let function_name = IDENTITIES[case % 6];
            let order: Order = if group == 58 {
                &[("id", None), ("id", Some("desc")), ("label", Some("asc"))]
            } else {
                &[("id", None), ("observed_at", Some("desc"))]
            };
            let partition: &[&str] = if matches!(group, 57 | 60) {
                &["id"]
            } else {
                &[]
            };
            let (_, fact) = project_fact(function_name, partition, order);
            let order_occurrences: Vec<_> = (fact.dependency_occurrences.iter())
                .filter(|item| item.role == Role::WindowOrder)
                .collect();
            assert_eq!(order_occurrences.len(), order.len());
            assert_eq!(
                order_occurrences
                    .iter()
                    .map(|item| item.role_ordinal)
                    .collect::<Vec<_>>(),
                (0..order.len() as i64).collect::<Vec<_>>()
            );
            match group {
                57 => assert_eq!(
                    fact.dependency_occurrences
                        .iter()
                        .map(|item| item.role)
                        .collect::<Vec<_>>(),
                    [
                        Role::RelationInput,
                        Role::WindowPartition,
                        Role::WindowOrder,
                        Role::WindowOrder
                    ]
                ),
                58 => assert_eq!(
                    fact.dependency_edges
                        .iter()
                        .filter(|item| item.role == Role::WindowOrder)
                        .count(),
                    2
                ),
                59 => {
                    let (_, reversed_fact) = project_fact(
                        function_name,
                        &[],
                        &[("observed_at", Some("desc")), ("id", None)],
                    );
                    let names: Vec<&str> = order_occurrences
                        .iter()
                        .map(|item| item.target.name.as_str())
                        .collect();
                    let mut reversed: Vec<&str> = (reversed_fact.dependency_occurrences.iter())
                        .filter(|item| item.role == Role::WindowOrder)
                        .map(|item| item.target.name.as_str())
                        .collect();
                    reversed.reverse();
                    assert_eq!(names, reversed);
                }
                60 => {
                    let roles: std::collections::HashSet<Role> = (fact.dependency_edges.iter())
                        .filter(|edge| {
                            edge.target.kind == ProjectRowDependencyNodeKind::UpstreamField
                                && edge.target.field_name.as_deref() == Some("id")
                        })
                        .map(|edge| edge.role)
                        .collect();
                    assert_eq!(
                        roles,
                        [Role::WindowPartition, Role::WindowOrder]
                            .into_iter()
                            .collect()
                    );
                }
                61 => assert!(
                    (order_occurrences.iter())
                        .all(|item| item.target.kind == ProjectRowDependencyNodeKind::UpstreamField)
                ),
                // `type(item.location) is SourceLocation` is type-enforced
                // (`Arc<SourceLocation>`); the occurrences above exist.
                62 => {}
                64 => assert_eq!(fact.dependency_occurrences[0].role, Role::RelationInput),
                65 => {
                    assert_eq!(
                        fact.result_identity.role,
                        ProjectRowResultRole::WindowResult
                    );
                    assert_eq!(
                        fact.provenance.kind,
                        ProjectRowFieldProvenanceKind::DerivedExpression
                    );
                }
                _ => {}
            }
        }
        68 => {
            let function_name = IDENTITIES[case % 6];
            let (_, result) = canonical(function_name, &[("observed_at", None)], &[], false);
            let call = call(function_name);
            let mut parsed = Parsed::new(&program(&Program {
                call: &call,
                ..DEFAULT
            }));
            let relation = parsed.query("ranked");
            let model = analyze(&mut parsed.ast, parsed.script, None).model.clone();
            let item = *parsed
                .ast
                .get(relation)
                .select_items
                .last()
                .expect("an item");
            let expression = parsed.ast.get(item).expression;
            assert_eq!(
                Some(&model.expression_value_types[&expression]),
                result.semantic_fact.result.value_type.as_ref()
            );
            assert!(
                model.relation_row_schemas[&TableDefOrQueryDef::QueryDef(relation)]
                    .fields
                    .contains_key("ranking_value")
            );
            assert_eq!(result.semantic_fact.occurrence.relation_name, "ranked");
        }
        _ => panic!("unhandled contract group: {group}"),
    }
}

fn exercise_all(group: u32, cases: impl IntoIterator<Item = usize>) {
    for case in cases {
        exercise(group, case);
    }
}

/// tests/test_semantic_window_ordering.py::test_window_order_field_binding_malformed_matrix_fails_closed
#[test]
fn test_window_order_field_binding_malformed_matrix_fails_closed() {
    exercise_all(15, 0..8);
}

/// tests/test_semantic_window_ordering.py::test_window_order_binding_fact_malformed_matrix_fails_closed
#[test]
fn test_window_order_binding_fact_malformed_matrix_fails_closed() {
    exercise_all(17, 0..5);
}

/// tests/test_semantic_window_ordering.py::test_order_binding_source_order_duplicate_direction_equality_and_hashing_are_exact
#[test]
fn test_order_binding_source_order_duplicate_direction_equality_and_hashing_are_exact() {
    exercise_all(18, 0..6);
}

/// tests/test_semantic_window_ordering.py::test_window_expression_analysis_family_partition_order_invariants_fail_closed
#[test]
fn test_window_expression_analysis_family_partition_order_invariants_fail_closed() {
    exercise_all(20, 0..2);
}

/// tests/test_semantic_window_ordering.py::test_all_six_accept_one_bare_order_field_with_omitted_direction
#[test]
fn test_all_six_accept_one_bare_order_field_with_omitted_direction() {
    exercise_all(21, 0..6);
}

/// tests/test_semantic_window_ordering.py::test_all_six_accept_one_immediate_qualified_order_field_with_omitted_direction
#[test]
fn test_all_six_accept_one_immediate_qualified_order_field_with_omitted_direction() {
    exercise_all(22, 0..6);
}

/// tests/test_semantic_window_ordering.py::test_all_six_accept_one_bare_order_field_with_explicit_asc
#[test]
fn test_all_six_accept_one_bare_order_field_with_explicit_asc() {
    exercise_all(23, 0..6);
}

/// tests/test_semantic_window_ordering.py::test_all_six_accept_one_bare_order_field_with_explicit_desc
#[test]
fn test_all_six_accept_one_bare_order_field_with_explicit_desc() {
    exercise_all(24, 0..6);
}

/// tests/test_semantic_window_ordering.py::test_all_six_accept_two_order_fields_with_mixed_directions
#[test]
fn test_all_six_accept_two_order_fields_with_mixed_directions() {
    exercise_all(25, 0..12);
}

/// tests/test_semantic_window_ordering.py::test_all_six_accept_three_source_ordered_order_fields
#[test]
fn test_all_six_accept_three_source_ordered_order_fields() {
    exercise_all(26, 0..6);
}

/// tests/test_semantic_window_ordering.py::test_all_six_preserve_duplicate_order_bindings_and_directions
#[test]
fn test_all_six_preserve_duplicate_order_bindings_and_directions() {
    exercise_all(27, 0..6);
}

/// tests/test_semantic_window_ordering.py::test_all_six_preserve_reversed_order_key_source_order
#[test]
fn test_all_six_preserve_reversed_order_key_source_order() {
    exercise_all(28, 0..12);
}

/// tests/test_semantic_window_ordering.py::test_order_binding_supports_direct_source_and_immediate_upstream_matrix
#[test]
fn test_order_binding_supports_direct_source_and_immediate_upstream_matrix() {
    exercise_all(29, [1, 2, 3, 5, 6, 7, 9, 10, 11]);
}

/// tests/test_semantic_window_ordering.py::test_nullable_order_fields_are_structurally_accepted
#[test]
fn test_nullable_order_fields_are_structurally_accepted() {
    exercise_all(30, 0..6);
}

/// tests/test_semantic_window_ordering.py::test_partition_plus_multiple_local_order_keys_is_exact
#[test]
fn test_partition_plus_multiple_local_order_keys_is_exact() {
    exercise_all(31, 0..6);
}

/// tests/test_semantic_window_ordering.py::test_multi_key_order_analysis_is_structurally_repeatable
#[test]
fn test_multi_key_order_analysis_is_structurally_repeatable() {
    exercise_all(33, 0..6);
}

/// tests/test_semantic_window_ordering.py::test_rank_dense_rank_percent_rank_cume_dist_peer_keys_use_every_order_expression
#[test]
fn test_rank_dense_rank_percent_rank_cume_dist_peer_keys_use_every_order_expression() {
    exercise_all(34, 0..4);
}

/// tests/test_semantic_window_ordering.py::test_computed_literal_call_and_nested_local_order_shapes_use_pie_s2103
#[test]
fn test_computed_literal_call_and_nested_local_order_shapes_use_pie_s2103() {
    exercise_all(40, 0..18);
}

/// tests/test_semantic_window_ordering.py::test_unknown_local_order_fields_use_pie_s2102_without_cascade
#[test]
fn test_unknown_local_order_fields_use_pie_s2102_without_cascade() {
    exercise_all(42, 0..6);
}

/// tests/test_semantic_window_ordering.py::test_invalid_immediate_original_and_three_part_order_qualifiers_use_pie_s2102
#[test]
fn test_invalid_immediate_original_and_three_part_order_qualifiers_use_pie_s2102() {
    exercise_all(43, 0..18);
}

/// tests/test_semantic_window_ordering.py::test_nonconcrete_local_order_schema_uses_pie_s2103
#[test]
fn test_nonconcrete_local_order_schema_uses_pie_s2103() {
    exercise_all(44, 0..6);
}

/// tests/test_semantic_window_ordering.py::test_multi_key_local_order_diagnostics_stop_at_first_source_error
#[test]
fn test_multi_key_local_order_diagnostics_stop_at_first_source_error() {
    exercise_all(45, 0..6);
}

/// tests/test_semantic_window_ordering.py::test_all_field_bindings_precede_direction_validation
#[test]
fn test_all_field_bindings_precede_direction_validation() {
    exercise_all(46, 0..6);
}

/// tests/test_semantic_window_ordering.py::test_identity_arity_and_context_precede_local_order_validation
#[test]
fn test_identity_arity_and_context_precede_local_order_validation() {
    exercise_all(48, 0..6);
}

/// tests/test_semantic_window_ordering.py::test_ntile_literal_validation_follows_all_local_order_bindings
#[test]
fn test_ntile_literal_validation_follows_all_local_order_bindings() {
    exercise(49, 0);
}

/// tests/test_semantic_window_ordering.py::test_explicit_collation_syntax_remains_unsupported
#[test]
fn test_explicit_collation_syntax_remains_unsupported() {
    exercise(54, 0);
}

/// tests/test_semantic_window_ordering.py::test_ordered_windows_coexist_with_ordinary_where_final_order_and_limit
#[test]
fn test_ordered_windows_coexist_with_ordinary_where_final_order_and_limit() {
    exercise_all(55, 0..6);
}

/// tests/test_semantic_window_ordering.py::test_project_relation_partition_and_order_role_blocks_and_ordinals_are_exact
#[test]
fn test_project_relation_partition_and_order_role_blocks_and_ordinals_are_exact() {
    exercise_all(57, 0..6);
}

/// tests/test_semantic_window_ordering.py::test_project_duplicate_order_occurrences_preserve_source_order
#[test]
fn test_project_duplicate_order_occurrences_preserve_source_order() {
    exercise_all(58, 0..6);
}

/// tests/test_semantic_window_ordering.py::test_project_order_dependency_order_tracks_source_reversal
#[test]
fn test_project_order_dependency_order_tracks_source_reversal() {
    exercise_all(59, 0..6);
}

/// tests/test_semantic_window_ordering.py::test_partition_and_order_same_target_remain_role_distinct
#[test]
fn test_partition_and_order_same_target_remain_role_distinct() {
    exercise_all(60, 0..6);
}

/// tests/test_semantic_window_ordering.py::test_direction_does_not_create_project_dependency_nodes
#[test]
fn test_direction_does_not_create_project_dependency_nodes() {
    exercise_all(61, 0..6);
}

/// tests/test_semantic_window_ordering.py::test_order_dependency_targets_locations_and_nullable_fields_are_exact
#[test]
fn test_order_dependency_targets_locations_and_nullable_fields_are_exact() {
    exercise_all(62, 0..6);
}

/// tests/test_semantic_window_ordering.py::test_relation_input_and_ntile_dependency_free_argument_invariants_are_exact
#[test]
fn test_relation_input_and_ntile_dependency_free_argument_invariants_are_exact() {
    exercise_all(64, 0..6);
}

/// tests/test_semantic_window_ordering.py::test_project_result_identity_and_derived_provenance_remain_exact
#[test]
fn test_project_result_identity_and_derived_provenance_remain_exact() {
    exercise_all(65, 0..6);
}

/// tests/test_semantic_window_ordering.py::test_window_alias_row_schema_downstream_and_final_order_visibility_remains_absent
#[test]
fn test_window_alias_row_schema_downstream_and_final_order_visibility_remains_absent() {
    exercise_all(68, 0..6);
}
