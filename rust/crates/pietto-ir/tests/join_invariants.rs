//! The `RelationIR` JOIN invariants, ported from 0.2.3's `tests/test_ir_join_lowering.py`: each
//! violation that test constructs (`tests/fixtures/join_invariants.jsonl`, written by
//! `stage2/prep/l5tir/dump_join_invariants.py` on the oracle) fails the Rust validator with the
//! oracle's `ValueError` text, and `report_join_invariants` turns it into the oracle's PIE-I1000
//! diagnostic at `customer_orders`' first JOIN of the test source (`join_lowering.ast.json`).
#![forbid(clippy::disallowed_types, clippy::disallowed_methods)]

use std::sync::Arc;

use pietto_ast::ast_nodes::{
    Ast, AuthoredJoinKind, ComparisonExpr, Definition, DottedNameExpr, Id, NodeId, QueryDef, Script,
};
use pietto_diag::errors::Diagnostic;
use pietto_ir::ir::diagnostics::{join_explain_diagnostics, missing_semantic_fact_diagnostic};
use pietto_ir::ir::joins::{
    JoinReads, join_relation_facts, lower_join_inputs, report_join_invariants,
};
use pietto_ir::ir::lowering::{LoweringError, lower_span};
use pietto_ir::ir::model::RelationIR;
use pietto_ir::oracle_codec::{
    dec_FieldRefIR, dec_RelationIR, dec_RelationInputIR, dec_ScriptIR, dec_SourceSpan,
    dec_TypeRefIR, get, int, list, lookup, opt, parse, py_s, s_ref,
};
use pietto_semantic::py::{SourceDefOrTableDefOrQueryDef, TableDefOrQueryDef};
use pietto_semantic::semantic::model::{
    JoinEqualityInfo, JoinFieldRef, RelationJoinsInfo, SemanticModel,
};
use pyvalue::{PyError, PyErrorKind};

fn fixture(name: &str) -> String {
    std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name),
    )
    .unwrap()
}

fn records() -> Vec<pyvalue::json::Value> {
    fixture("join_invariants.jsonl")
        .lines()
        .map(parse)
        .collect()
}

fn violations() -> Vec<(String, RelationIR, pyvalue::json::Value)> {
    let cases: Vec<_> = records()
        .into_iter()
        .filter(|record| lookup(record, "case").is_some())
        .map(|record| {
            (
                s_ref(get(&record, "case")).to_owned(),
                dec_RelationIR(get(&record, "relation")),
                record,
            )
        })
        .collect();
    assert_eq!(
        cases.len(),
        52,
        "50 VIOLATIONS and the two first-violated cases"
    );
    cases
}

fn diagnostics_text(diagnostics: &[Arc<Diagnostic>]) -> String {
    diagnostics
        .iter()
        .map(|diagnostic| {
            let location = &diagnostic.location;
            format!(
                "{} {} {:?} {} {} {:?} {:?} {:?} {:?}\n",
                diagnostic.code,
                diagnostic.severity.value(),
                location.path,
                location.line,
                location.column,
                location.end_line,
                location.end_column,
                diagnostic.suggestion,
                diagnostic.message
            )
        })
        .collect()
}

fn oracle_diagnostics_text(value: &pyvalue::json::Value) -> String {
    list(value, Clone::clone)
        .iter()
        .map(|diagnostic| {
            let location = get(diagnostic, "location");
            format!(
                "{} {} {:?} {} {} {:?} {:?} {:?} {:?}\n",
                s_ref(get(diagnostic, "code")),
                s_ref(get(diagnostic, "severity")),
                opt(get(location, "path"), py_s),
                int(get(location, "line")),
                int(get(location, "column")),
                opt(get(location, "end_line"), int),
                opt(get(location, "end_column"), int),
                opt(get(diagnostic, "suggestion"), py_s),
                py_s(get(diagnostic, "message"))
            )
        })
        .collect()
}

/// py: `test_each_join_invariant_rejects_a_constructed_violation` and
/// `test_the_first_violated_join_invariant_is_reported`.
#[test]
fn each_join_invariant_rejects_a_constructed_violation() {
    for (case, relation, record) in violations() {
        let error = relation.__post_init__().unwrap_err();
        assert_eq!(
            (case.as_str(), error.kind, error.message.as_str()),
            (
                case.as_str(),
                PyErrorKind::ValueError,
                s_ref(get(&record, "message"))
            )
        );
    }
}

/// The analyzed test source (`_named_script(SOURCE)` and its semantic model).
struct Source {
    ast: Ast,
    script: Id<Script>,
    model: SemanticModel,
}

impl Source {
    fn new() -> Self {
        let text = fixture("join_lowering.ast.json");
        let (mut ast, root) = pietto_ast::codec::decode_document(&text).unwrap();
        let parsed = ast.cast::<Script>(root.unwrap()).unwrap();
        let semantic = pietto_semantic::semantic::analyzer::analyze(&mut ast, parsed, None);
        let script = semantic.script.unwrap_or(parsed);
        let model = SemanticModel::clone(&semantic.model);
        Self { ast, script, model }
    }

    fn query_id(&self, name: &str) -> Id<QueryDef> {
        self.ast
            .get(self.script)
            .definitions
            .iter()
            .find_map(|definition| match *definition {
                Definition::QueryDef(id) if self.ast.get(id).name == name => Some(id),
                _ => None,
            })
            .unwrap()
    }

    fn query(&self, name: &str) -> TableDefOrQueryDef {
        TableDefOrQueryDef::QueryDef(self.query_id(name))
    }

    fn first_join(&self, name: &str) -> NodeId {
        self.ast.get(self.query_id(name)).join_clauses[0].raw()
    }

    /// `join_relation_facts` of `name` with its facts replaced by `facts` (None: left out).
    fn facts_of(
        &self,
        name: &str,
        facts: Option<RelationJoinsInfo>,
    ) -> Result<Option<Arc<RelationJoinsInfo>>, LoweringError> {
        let mut model = self.model.clone();
        let query = self.query(name);
        match facts {
            Some(facts) => model.relation_joins.insert(query, Arc::new(facts)),
            None => model.relation_joins.shift_remove(&query),
        };
        join_relation_facts(&self.ast, query, &model)
    }

    fn assert_missing_facts(&self, name: &str, facts: Option<RelationJoinsInfo>, case: &str) {
        let Err(LoweringError::Join(error)) = self.facts_of(name, facts) else {
            panic!("{case}: the facts were accepted");
        };
        assert_eq!(
            (error.node, error.message.as_str()),
            (self.first_join(name), "resolved JOIN facts"),
            "{case}"
        );
    }
}

/// py: `test_a_broken_relation_invariant_fails_at_the_first_join`.
#[test]
fn a_broken_relation_invariant_fails_at_the_first_join() {
    let source = Source::new();
    let (ast, orders) = (&source.ast, source.query("customer_orders"));
    let first = source.first_join("customer_orders");
    for (case, relation, record) in violations() {
        let Err(LoweringError::Join(error)) =
            report_join_invariants(ast, orders, relation.__post_init__())
        else {
            panic!("{case}: not a JOIN lowering error");
        };
        assert_eq!(error.node, first, "{case}");
        assert_eq!(
            diagnostics_text(&[missing_semantic_fact_diagnostic(
                ast,
                error.node,
                &error.message
            )]),
            oracle_diagnostics_text(&pyvalue::json::Value::Array(vec![
                get(&record, "first_join").clone()
            ])),
            "{case}"
        );
    }
}

/// py: `test_invariant_reporting_keeps_join_free_relations_and_other_errors`.
#[test]
fn invariant_reporting_keeps_join_free_relations_and_other_errors() {
    let source = Source::new();
    let (ast, query) = (&source.ast, |name| source.query(name));
    let broken = PyError {
        kind: PyErrorKind::ValueError,
        message: "relation named window names must be unique".to_owned(),
    };
    let other = PyError {
        kind: PyErrorKind::TypeError,
        message: "relation named windows must be an exact tuple".to_owned(),
    };
    let unchanged = report_join_invariants::<()>(ast, query("customer_names"), Err(broken.clone()));
    assert!(matches!(unchanged, Err(LoweringError::Py(error)) if error == broken));
    let passed = report_join_invariants::<()>(ast, query("customer_orders"), Err(other.clone()));
    assert!(matches!(passed, Err(LoweringError::Py(error)) if error == other));
    assert!(matches!(
        report_join_invariants(ast, query("customer_orders"), Ok(1)),
        Ok(1)
    ));
}

#[test]
fn explain_needs_a_written_clause_for_every_join() {
    let record = records()
        .into_iter()
        .find(|record| lookup(record, "explain").is_some())
        .unwrap();
    let script = Arc::new(dec_ScriptIR(get(&record, "explain")));
    let mut written = std::collections::BTreeSet::new();
    let mut locations = Vec::new();
    let mut targets = std::collections::BTreeSet::new();
    for definition in &script.definitions {
        if let pietto_ir::ir::model::DefinitionIR::RelationIR(relation) = definition
            && !relation.joins.is_empty()
        {
            locations.push((relation.span.line, relation.span.column));
            targets.extend(relation.joins.iter().filter_map(|join| {
                let mut inputs = relation.inputs.iter();
                let input = inputs.find(|input| input.ordinal == join.target_input)?;
                Some(input.target.name.clone())
            }));
            written.extend(
                relation
                    .joins
                    .iter()
                    .map(|join| (join.span.line, join.span.column)),
            );
        }
    }
    assert!(!written.is_empty());
    let rejected = join_explain_diagnostics(&script, &Default::default(), &Default::default());
    assert_eq!(
        rejected
            .iter()
            .map(|d| (d.location.line, d.location.column))
            .collect::<Vec<_>>(),
        locations
    );
    assert!(join_explain_diagnostics(&script, &Default::default(), &written).is_empty());
    // The compiler joins a walk with its private relations. A JOIN with another one is refused.
    let mut private = targets;
    assert!(join_explain_diagnostics(&script, &private, &Default::default()).is_empty());
    assert!(private.pop_first().is_some());
    assert!(!join_explain_diagnostics(&script, &private, &Default::default()).is_empty());
}

/// py: `test_facts_that_do_not_describe_the_join_clauses_fail_at_the_first_join`, over the
/// analyzer's facts for `customer_orders` (the oracle's equal the test's hand-built
/// `_customer_orders_facts()` but for `row_schema`, which `_facts_describe` does not read).
#[test]
fn facts_that_do_not_describe_the_join_clauses_fail_at_the_first_join() {
    let source = Source::new();
    let ast = &source.ast;
    let query = source.query_id("customer_orders");
    let clauses = &ast.get(query).join_clauses;
    let facts = || {
        (**source
            .model
            .relation_joins
            .get(&source.query("customer_orders"))
            .unwrap())
        .clone()
    };
    assert_eq!(
        source
            .facts_of("customer_orders", Some(facts()))
            .unwrap()
            .map(|info| (*info).clone()),
        Some(facts())
    );
    let with_join =
        |index: usize, change: &dyn Fn(&mut pietto_semantic::semantic::model::JoinInfo)| {
            let mut info = facts();
            change(Arc::make_mut(&mut info.joins[index]));
            info
        };
    let with_input =
        |index: usize, change: &dyn Fn(&mut pietto_semantic::semantic::model::JoinInputInfo)| {
            let mut info = facts();
            change(Arc::make_mut(&mut info.inputs[index]));
            info
        };
    let with_read = |input: i64| {
        let mut info = facts();
        let read = ast.get(ast.get(query).select_items[1]).expression;
        info.field_reads.insert(
            read,
            Arc::new(JoinFieldRef {
                input,
                field: "amount".to_owned(),
            }),
        );
        info
    };
    let without_last_join = || {
        let mut info = facts();
        let last = info.joins.len() as i64;
        info.inputs.pop();
        info.joins.pop();
        info.field_reads
            .retain(|_, reference| reference.input != last);
        info
    };
    let orders = ast
        .get(source.script)
        .definitions
        .iter()
        .find_map(|definition| match *definition {
            Definition::SourceDef(id) if ast.get(id).name == "orders" => Some(id),
            _ => None,
        })
        .unwrap();
    // The INNER JOIN's `on` equality, as a pair from customers to region.
    let on_equality = || {
        let on = ast.get(clauses[2]).on_clause.unwrap();
        let comparison = ast
            .cast::<ComparisonExpr>(ast.get(on).expression.raw())
            .unwrap();
        let (left, right) = (ast.get(comparison).left, ast.get(comparison).right);
        let value_type = |operand| {
            source
                .model
                .expression_value_types
                .get(&operand)
                .unwrap()
                .clone()
        };
        Arc::new(JoinEqualityInfo {
            left: Arc::new(JoinFieldRef {
                input: 0,
                field: "region_id".to_owned(),
            }),
            right: Arc::new(JoinFieldRef {
                input: 3,
                field: "id".to_owned(),
            }),
            left_type: value_type(left),
            right_type: value_type(right),
            comparison,
            left_operand: ast.cast::<DottedNameExpr>(left.raw()).unwrap(),
            right_operand: ast.cast::<DottedNameExpr>(right.raw()).unwrap(),
        })
    };
    let cases: Vec<(&str, Option<RelationJoinsInfo>)> = vec![
        ("no-facts", None),
        ("last-join-left-out", Some(without_last_join())),
        (
            "one-join-short",
            Some({
                let mut info = facts();
                info.joins.pop();
                info
            }),
        ),
        (
            "one-input-short",
            Some({
                let mut info = facts();
                info.inputs.pop();
                info
            }),
        ),
        (
            "join-names-another-clause",
            Some(with_join(1, &|join| join.clause = clauses[2])),
        ),
        (
            "input-names-another-clause",
            Some(with_input(2, &|item| item.clause = Some(clauses[0]))),
        ),
        (
            "target-reads-another-relation",
            Some(with_input(3, &|item| {
                item.relation = SourceDefOrTableDefOrQueryDef::SourceDef(orders)
            })),
        ),
        (
            "target-has-another-binding",
            Some(with_input(4, &|item| item.binding = "slots".to_owned())),
        ),
        (
            "join-has-another-kind",
            Some(with_join(1, &|join| join.kind = AuthoredJoinKind::Inner)),
        ),
        (
            "on-left-out",
            Some(with_join(1, &|join| join.condition = None)),
        ),
        (
            "foreign-on-added",
            Some(with_join(3, &|join| {
                join.condition = facts().joins[1].condition
            })),
        ),
        (
            "hop-on-a-cross-join",
            Some(with_join(3, &|join| {
                join.relationship = Some("customer_region".to_owned());
                join.equalities = vec![on_equality()];
            })),
        ),
        ("read-names-a-missing-input", Some(with_read(5))),
        ("read-names-a-negative-input", Some(with_read(-1))),
    ];
    assert_eq!(cases.len(), 14);
    for (case, info) in cases {
        source.assert_missing_facts("customer_orders", info, case);
    }
}

/// py: `test_windows_over_join_rows_require_join_facts_but_do_not_refuse_them`,
/// `test_grouping_reaches_join_facts_in_mvp2` and
/// `test_join_relation_facts_are_none_without_joins_and_checked_with_them`.
#[test]
fn join_facts_are_required_and_kept_for_windows_and_grouping() {
    let source = Source::new();
    for name in [
        "windowed",
        "named_window",
        "grouped_window",
        "grouped",
        "aggregated",
        "customer_orders",
    ] {
        let facts = source
            .model
            .relation_joins
            .get(&source.query(name))
            .unwrap()
            .clone();
        let kept = join_relation_facts(&source.ast, source.query(name), &source.model)
            .unwrap()
            .unwrap();
        assert!(Arc::ptr_eq(&kept, &facts), "{name}");
        if name != "grouped" && name != "aggregated" && name != "customer_orders" {
            source.assert_missing_facts(name, None, name);
        }
    }
    assert!(
        join_relation_facts(&source.ast, source.query("customer_names"), &source.model)
            .unwrap()
            .is_none()
    );
}

/// py: `test_join_inputs_are_the_from_input_then_each_join_target`,
/// `test_a_bare_or_dotted_read_lowers_to_its_input_field_qualified_by_binding`,
/// `test_a_read_without_a_resolution_fails_closed_at_the_read`, and the relations
/// `test_a_join_relation_keeps_its_inputs_and_joins`,
/// `test_a_hop_may_match_on_several_equalities_from_source_to_target` and
/// `test_join_free_relations_have_no_inputs_joins_or_input_ordinals` build, which must validate.
#[test]
fn join_inputs_and_reads_lower_from_the_facts() {
    let source = Source::new();
    let ast = &source.ast;
    let record = records()
        .into_iter()
        .find(|record| lookup(record, "reads").is_some())
        .unwrap();
    let facts = |name| {
        source
            .model
            .relation_joins
            .get(&source.query(name))
            .unwrap()
            .clone()
    };
    for name in ["customer_orders", "customer_peers"] {
        let expected = list(get(get(&record, "inputs"), name), |v| {
            Arc::new(dec_RelationInputIR(v))
        });
        assert_eq!(
            lower_join_inputs(ast, source.query(name), &facts(name)),
            expected,
            "{name}"
        );
    }
    let orders = facts("customer_orders");
    let reads = JoinReads {
        inputs: lower_join_inputs(ast, source.query("customer_orders"), &orders),
        field_reads: orders.field_reads.clone(),
        output_aliases: None,
    };
    let items = &ast.get(source.query_id("customer_orders")).select_items;
    let (bare, dotted) = (ast.get(items[0]).expression, ast.get(items[1]).expression);
    for (read, case) in [bare, dotted]
        .into_iter()
        .zip(list(get(&record, "reads"), Clone::clone))
    {
        let case = list(&case, Clone::clone);
        let span = Arc::new(dec_SourceSpan(&case[0]));
        let value_type = Arc::new(dec_TypeRefIR(&case[1]));
        assert_eq!(
            *reads.field_ref(ast, read, &span, &value_type).unwrap(),
            dec_FieldRefIR(&case[2])
        );
    }
    let mut partial = reads.clone();
    partial.field_reads.shift_remove(&dotted);
    let other = ast
        .get(ast.get(source.query_id("customer_names")).select_items[0])
        .expression;
    let int_type = Arc::new(dec_TypeRefIR(get(&record, "int")));
    let failures: Vec<String> = [dotted, other]
        .into_iter()
        .map(|expression| {
            let span = lower_span(pietto_semantic::py::span(ast, expression.raw()));
            let Err(LoweringError::Join(error)) =
                partial.field_ref(ast, expression, &span, &int_type)
            else {
                panic!("an unresolved read was lowered");
            };
            assert_eq!(error.node, expression.raw());
            let diagnostic = missing_semantic_fact_diagnostic(ast, error.node, &error.message);
            format!(
                "{} {:?} {} {}",
                diagnostic.code,
                diagnostic.message,
                diagnostic.location.line,
                diagnostic.location.column
            )
        })
        .collect();
    let expected: Vec<String> = list(get(&record, "unresolved"), |failure| {
        let failure = list(failure, Clone::clone);
        format!(
            "{} {:?} {} {}",
            s_ref(&failure[0]),
            py_s(&failure[1]),
            int(&failure[2]),
            int(&failure[3])
        )
    });
    assert_eq!(failures, expected);
    for relation in list(get(&record, "valid"), dec_RelationIR) {
        relation.__post_init__().unwrap();
    }
}
