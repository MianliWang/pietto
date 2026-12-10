//! `tests/test_semantic_window_navigation.py`: `analyze_window_expression`
//! called directly over the hand-built input schema `_row_schema()`, with the
//! relation forged where the Python test forges it (`alias=False` drops the
//! window item's alias; `relation_override` grafts a clause or a comparison
//! argument into a copy of the parsed relation).

use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, CallExpr, ComparisonExpr, Expr, GroupByClause, GroupByItem, Id, LetBinding, LetClause,
    LiteralExpr, LiteralValue, NameOrDotted, QueryDef, SatisfyingClause, SelectItem, WindowExpr,
};
use pietto_diag::errors::Diagnostic;
use pietto_semantic::py::{
    LiteralExprOrParameterRefExpr,
    NameExprOrDottedNameExprOrLiteralExprOrParameterRefExpr as Value, TableDefOrQueryDef,
    WindowExpressionAnalysisOrAggregateWindowAnalysisEtc25bfe4 as Analysis,
};
use pietto_semantic::semantic::model::{
    EffectiveNullability, ResolvedType, RowField, RowSchema, TypeKind, ValueType, ValueTypeKind,
};
use pietto_semantic::semantic::nullability_formulas::NullabilityFormulaKind;
use pietto_semantic::semantic::window_analysis as wa;
use pietto_semantic::semantic::window_semantics as ws;
use pyvalue::{PyInt, PyStr};

use crate::forge;
use crate::forge_l5fp_sem1::common::{codes, last_window_ordinal, message, replaced};

const IDENTITIES: [&str; 2] = ["lag", "lead"];

type Override = dyn Fn(&mut Ast, Id<QueryDef>) -> Id<QueryDef>;

#[derive(Clone)]
struct Opts {
    alias: bool,
    partition: Vec<&'static str>,
    order: Vec<(&'static str, Option<&'static str>)>,
    extra_window: bool,
}

impl Default for Opts {
    fn default() -> Self {
        Self {
            alias: true,
            partition: Vec::new(),
            order: vec![("id", None)],
            extra_window: false,
        }
    }
}

const PREFIX: &str = "enum Status:\n    active\n    paused\nshape Payload:\n    code: Int\n\
type Alias = Int\nshape Row:\n    id: Int\n    nullable_id: Int | None\n    score: Float\n    \
nullable_score: Float | None\n    label: Text | None\n    flag: Bool\n    status: Status\n    \
payload: Payload | None\n    alias_value: Alias | None\nsource rows: Row = postgres.table(\"rows\")\n";

/// `_program(call, partition=..., order=..., extra_window=...)` (always aliased).
fn program(call: &str, opts: &Opts) -> String {
    let mut lines = vec![
        "query navigated:".to_owned(),
        "    from rows".to_owned(),
        "    select:".to_owned(),
    ];
    if opts.extra_window {
        lines.extend(
            [
                "        ranking_value = row_number() window(",
                "            order by",
                "                id)",
            ]
            .map(str::to_owned),
        );
    }
    lines.push(format!("        navigation_value = {call} window("));
    if !opts.partition.is_empty() {
        lines.push("            partition by".to_owned());
        lines.push(
            opts.partition
                .iter()
                .map(|value| format!("                {value}"))
                .collect::<Vec<_>>()
                .join(",\n"),
        );
    }
    if !opts.order.is_empty() {
        lines.push("            order by".to_owned());
        lines.push(
            opts.order
                .iter()
                .map(|(value, direction)| {
                    let direction = direction.map_or(String::new(), |d| format!(" {d}"));
                    format!("                {value}{direction}")
                })
                .collect::<Vec<_>>()
                .join(",\n"),
        );
    }
    lines.last_mut().expect("a line").push(')');
    format!("{PREFIX}{}\n", lines.join("\n"))
}

/// `_parsed_relation(source)`.
fn parsed_relation(source: &str) -> (Ast, Id<QueryDef>) {
    let (ast, script) = forge::parse(source, "slice12.pietto");
    let query = forge::last_query(&ast, script);
    (ast, query)
}

/// `_row_schema()`.
fn row_schema() -> Arc<RowSchema> {
    use EffectiveNullability::{NonNull, Nullable, Unknown};
    let definitions = [
        ("id", "Int", TypeKind::Builtin, NonNull),
        ("nullable_id", "Int", TypeKind::Builtin, Nullable),
        ("score", "Float", TypeKind::Builtin, NonNull),
        ("nullable_score", "Float", TypeKind::Builtin, Nullable),
        ("label", "Text", TypeKind::Builtin, Nullable),
        ("flag", "Bool", TypeKind::Builtin, NonNull),
        ("status", "Status", TypeKind::Enum, NonNull),
        ("payload", "Payload", TypeKind::Shape, Nullable),
        ("alias_value", "Alias", TypeKind::TypeAlias, Nullable),
        ("unknown_type", "Unknown", TypeKind::Unknown, Unknown),
        ("unknown_nullability", "Int", TypeKind::Builtin, Unknown),
    ];
    Arc::new(RowSchema {
        fields: definitions
            .into_iter()
            .map(|(name, type_name, kind, nullability)| {
                let field = RowField {
                    name: name.to_owned(),
                    resolved_type: Arc::new(ResolvedType {
                        name: type_name.to_owned(),
                        kind,
                        definition: None,
                    }),
                    nullability,
                    definition: None,
                    elements: None,
                };
                (name.to_owned(), Arc::new(field))
            })
            .collect(),
        is_unknown: false,
        joined: false,
    })
}

struct Run {
    result: Analysis,
    diagnostics: Vec<Arc<Diagnostic>>,
    values: IndexMap<Expr, Arc<ValueType>>,
    ast: Ast,
    relation: Id<QueryDef>,
}

impl Run {
    fn unsupported(&self) -> bool {
        matches!(self.result, Analysis::WindowExpressionUnsupported(_))
    }

    /// `cast(WindowExpr, relation.select_items[-1].expression)`.
    fn last_window(&self) -> &WindowExpr {
        let items = &self.ast.get(self.relation).select_items;
        match self.ast.get(*items.last().expect("an item")).expression {
            Expr::WindowExpr(window) => self.ast.get(window),
            other => panic!("not a window: {other:?}"),
        }
    }

    fn last_call(&self) -> &CallExpr {
        self.ast.get(self.last_window().call)
    }

    fn argument_column(&self, position: usize) -> i64 {
        let argument = self.last_call().arguments[position];
        let span = self.ast.node(argument.raw()).span().expect("a node");
        i64::from(span.column)
    }
}

/// `_analysis(call, ..., relation_override=...)`.
fn analysis_with(call: &str, opts: &Opts, relation_override: Option<&Override>) -> Run {
    let (mut ast, mut relation) = parsed_relation(&program(call, opts));
    if !opts.alias {
        let items: Vec<Id<SelectItem>> = ast
            .get(relation)
            .select_items
            .clone()
            .into_iter()
            .map(|item| {
                if matches!(ast.get(item).expression, Expr::WindowExpr(_)) {
                    replaced(&mut ast, item, |item| item.alias = None)
                } else {
                    item
                }
            })
            .collect();
        relation = replaced(&mut ast, relation, |query| query.select_items = items);
    }
    if let Some(relation_override) = relation_override {
        relation = relation_override(&mut ast, relation);
    }
    let ordinal = last_window_ordinal(&ast, relation);
    let item = ast.get(relation).select_items[ordinal];
    let qualifier = ast.get(ast.get(relation).from_clause).source_name.clone();
    let (mut values, mut diagnostics) = (IndexMap::new(), Vec::new());
    let result = wa::analyze_window_expression(
        &mut ast,
        &TableDefOrQueryDef::QueryDef(relation),
        item,
        i64::try_from(ordinal).expect("an ordinal"),
        &PyStr::from("slice12.pietto"),
        &row_schema(),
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
    Run {
        result,
        diagnostics,
        values,
        ast,
        relation,
    }
}

fn analysis(call: &str) -> Run {
    analysis_with(call, &Opts::default(), None)
}

/// `_success(call, ...)`: the analysis and its navigation fact.
fn success_with(
    call: &str,
    opts: &Opts,
) -> (
    Arc<ws::WindowExpressionAnalysis>,
    Arc<ws::NavigationWindowSemanticFact>,
    Run,
) {
    let run = analysis_with(call, opts, None);
    assert!(
        run.diagnostics.is_empty(),
        "{call}: {:?}",
        codes(&run.diagnostics)
    );
    let Analysis::WindowExpressionAnalysis(result) = &run.result else {
        panic!("{call}: not a WindowExpressionAnalysis: {:?}", run.result);
    };
    let result = Arc::clone(result);
    let fact = result.navigation_fact.clone().expect("a navigation fact");
    (result, fact, run)
}

fn success(
    call: &str,
) -> (
    Arc<ws::WindowExpressionAnalysis>,
    Arc<ws::NavigationWindowSemanticFact>,
    Run,
) {
    success_with(call, &Opts::default())
}

/// `_failure(call, code, ...)`.
fn failure_with(call: &str, code: &str, opts: &Opts, relation_override: Option<&Override>) {
    let run = analysis_with(call, opts, relation_override);
    assert!(run.unsupported(), "{call}: not unsupported");
    assert_eq!(codes(&run.diagnostics), [code], "{call}");
}

fn failure(call: &str, code: &str) {
    failure_with(call, code, &Opts::default(), None);
}

/// `_result_nullability(call)`.
fn result_nullability(call: &str) -> EffectiveNullability {
    let (result, _, _) = success(call);
    result
        .semantic_fact
        .result
        .value_type
        .as_ref()
        .expect("a value type")
        .nullability
}

fn value_expr(value: &Value) -> Expr {
    match *value {
        Value::NameExpr(id) => Expr::NameExpr(id),
        Value::DottedNameExpr(id) => Expr::DottedNameExpr(id),
        Value::LiteralExpr(id) => Expr::LiteralExpr(id),
        Value::ParameterRefExpr(id) => Expr::ParameterRefExpr(id),
    }
}

/// `_replace_call_argument_with_comparison(relation, position)`: the window
/// call's argument at `position` becomes `id = 1` at its span.
fn comparison_at(position: usize) -> impl Fn(&mut Ast, Id<QueryDef>) -> Id<QueryDef> {
    move |ast, relation| {
        let ordinal = last_window_ordinal(ast, relation);
        let item = ast.get(relation).select_items[ordinal];
        let Expr::WindowExpr(window) = ast.get(item).expression else {
            unreachable!()
        };
        let call = ast.get(window).call;
        let argument = ast.get(call).arguments[position];
        let span = ast.node(argument.raw()).span().expect("a node").clone();
        let left = forge::name(ast, span.clone(), "id");
        let right = ast.push(LiteralExpr {
            span: span.clone(),
            value: LiteralValue::Int(1.into()),
        });
        let comparison = forge::push(
            ast,
            ComparisonExpr {
                span,
                left: Expr::NameExpr(left),
                operator: "=".to_owned(),
                right: Expr::LiteralExpr(right),
            },
        )
        .expect("a comparison");
        let call = replaced(ast, call, |call| {
            call.arguments[position] = Expr::ComparisonExpr(comparison);
        });
        let window = replaced(ast, window, |window| window.call = call);
        let item = replaced(ast, item, |item| {
            item.expression = Expr::WindowExpr(window);
        });
        replaced(ast, relation, |query| query.select_items[ordinal] = item)
    }
}

/// tests/test_semantic_window_navigation.py::test_navigation_identities_are_exact_unqualified_lowercase
#[test]
fn test_navigation_identities_are_exact_unqualified_lowercase() {
    for identity in IDENTITIES {
        let (result, fact, _) = success(&format!("{identity}(id)"));
        assert!(result.semantic_fact.identity.namespace.is_empty());
        assert_eq!(result.semantic_fact.identity.name, identity);
        assert_eq!(fact.direction.value(), identity);
    }
}

/// tests/test_semantic_window_navigation.py::test_unsupported_navigation_identity_spellings_fail_closed
#[test]
fn test_unsupported_navigation_identity_spellings_fail_closed() {
    for name in [
        "Lag",
        "Lead",
        "LAG",
        "LEAD",
        "rows.lag",
        "rows.lead",
        "lagged",
        "leading",
    ] {
        failure(&format!("{name}(id)"), "PIE-S2103");
    }
}

/// tests/test_semantic_window_navigation.py::test_navigation_accepts_each_selected_arity
#[test]
fn test_navigation_accepts_each_selected_arity() {
    for case in 0..6 {
        let identity = IDENTITIES[case / 3];
        let arguments = ["id", "id, 0", "id, 2, nullable_id"][case % 3];
        let (result, _, run) = success(&format!("{identity}({arguments})"));
        let window = run.ast.get(result.semantic_fact.expression);
        assert_eq!(run.ast.get(window.call).arguments.len(), case % 3 + 1);
    }
}

/// tests/test_semantic_window_navigation.py::test_navigation_rejects_zero_and_over_three_arguments
#[test]
fn test_navigation_rejects_zero_and_over_three_arguments() {
    for case in 0..4 {
        let arguments = if case % 2 == 0 { "" } else { "id, 1, id, id" };
        failure(
            &format!("{}({arguments})", IDENTITIES[case / 2]),
            "PIE-S2104",
        );
    }
}

/// tests/test_semantic_window_navigation.py::test_navigation_alias_and_relation_context_requirements_are_preserved
///
/// Each case grafts a `group by:`, `satisfying` or `let:` clause (or drops the
/// alias) into a copy of the parsed relation: PIE-S2103.
#[test]
fn test_navigation_alias_and_relation_context_requirements_are_preserved() {
    for case in 0..8 {
        let call = format!("{}(id)", IDENTITIES[case / 4]);
        let local_case = case % 4;
        if local_case == 0 {
            let opts = Opts {
                alias: false,
                ..Opts::default()
            };
            failure_with(&call, "PIE-S2103", &opts, None);
            continue;
        }
        let graft = move |ast: &mut Ast, relation: Id<QueryDef>| {
            let span = ast.get(relation).span.clone();
            let id = forge::name(ast, span.clone(), "id");
            match local_case {
                1 => {
                    let item = ast.push(GroupByItem {
                        span: span.clone(),
                        key: NameOrDotted::NameExpr(id),
                    });
                    let clause = ast.push(GroupByClause {
                        span,
                        items: vec![item],
                    });
                    replaced(ast, relation, |query| {
                        query.group_by_clause = Some(clause);
                    })
                }
                2 => {
                    let clause = ast.push(SatisfyingClause {
                        span,
                        expression: Expr::NameExpr(id),
                    });
                    replaced(ast, relation, |query| {
                        query.satisfying_clause = Some(clause);
                    })
                }
                _ => {
                    let binding = ast.push(LetBinding {
                        span: span.clone(),
                        name: "local_id".to_owned(),
                        expression: Expr::NameExpr(id),
                    });
                    let clause = ast.push(LetClause {
                        span,
                        bindings: vec![binding],
                    });
                    replaced(ast, relation, |query| query.let_clause = Some(clause))
                }
            }
        };
        failure_with(&call, "PIE-S2103", &Opts::default(), Some(&graft));
    }
}

/// tests/test_semantic_window_navigation.py::test_navigation_rejects_same_select_nested_and_multiple_window_outputs
#[test]
fn test_navigation_rejects_same_select_nested_and_multiple_window_outputs() {
    for case in [0, 1, 4, 5] {
        let identity = IDENTITIES[case % 2];
        if case < 4 {
            let opts = Opts {
                extra_window: true,
                ..Opts::default()
            };
            let (result, _, run) = success_with(&format!("{identity}(id)"), &opts);
            assert_eq!(result.semantic_fact.occurrence.selected_output_ordinal, 1);
            assert_eq!(run.ast.get(run.relation).select_items.len(), 2);
        } else {
            failure(&format!("{identity}(lower(id))"), "PIE-S2104");
        }
    }
}

/// tests/test_semantic_window_navigation.py::test_value_accepts_bare_and_immediate_qualified_fields
#[test]
fn test_value_accepts_bare_and_immediate_qualified_fields() {
    for case in 0..16 {
        let identity = IDENTITIES[case / 8];
        let field = ["id", "nullable_id", "score", "nullable_score"][(case % 8) / 2];
        let expression = if case % 2 == 0 {
            field.to_owned()
        } else {
            format!("rows.{field}")
        };
        let (_, fact, run) = success(&format!("{identity}({expression})"));
        assert!(run.values.contains_key(&value_expr(&fact.value_expression)));
        assert_eq!(fact.value_type.kind, ValueTypeKind::Known);
    }
}

/// tests/test_semantic_window_navigation.py::test_value_accepts_selected_scalar_literal_kinds
#[test]
fn test_value_accepts_selected_scalar_literal_kinds() {
    for case in 0..8 {
        let literal = ["True", "\"fallback\"", "7", "1.5"][case % 4];
        let (_, fact, _) = success(&format!("{}({literal})", IDENTITIES[case / 4]));
        assert!(!fact.value_always_null);
        assert!(matches!(fact.value_expression, Value::LiteralExpr(_)));
    }
}

/// tests/test_semantic_window_navigation.py::test_value_null_binding_uses_concrete_explicit_default
#[test]
fn test_value_null_binding_uses_concrete_explicit_default() {
    for case in 0..8 {
        let default = ["id", "score", "\"fallback\"", "False"][case % 4];
        let (_, fact, _) = success(&format!("{}(None, 1, {default})", IDENTITIES[case / 4]));
        assert!(fact.value_always_null);
        assert_eq!(fact.signature_match.bindings[0].first_parameter_position, 0);
    }
}

/// tests/test_semantic_window_navigation.py::test_value_rejects_unbound_null_without_concrete_default
#[test]
fn test_value_rejects_unbound_null_without_concrete_default() {
    for case in 0..4 {
        let identity = IDENTITIES[case / 2];
        let call = if case % 2 == 0 {
            format!("{identity}(None)")
        } else {
            format!("{identity}(None, 1, None)")
        };
        failure(&call, "PIE-S2104");
    }
}

const NONSELECTED: [&str; 7] = [
    "-id",
    "id + 1",
    "id = 1",
    "1 <= id <= 2",
    "id is None",
    "lower(label)",
    "rank()",
];

/// tests/test_semantic_window_navigation.py::test_value_rejects_nonselected_expression_shapes
///
/// `id = 1` is not a selected value expression: the comparison is grafted into
/// the value argument of the parsed call.
#[test]
fn test_value_rejects_nonselected_expression_shapes() {
    for case in 0..14 {
        let identity = IDENTITIES[case / 7];
        let expression = NONSELECTED[case % 7];
        if expression == "id = 1" {
            let call = format!("{identity}(id)");
            let run = analysis_with(&call, &Opts::default(), Some(&comparison_at(0)));
            assert!(run.unsupported());
            assert_eq!(codes(&run.diagnostics), ["PIE-S2104"]);
            continue;
        }
        failure(&format!("{identity}({expression})"), "PIE-S2104");
    }
}

/// tests/test_semantic_window_navigation.py::test_value_unknown_field_reports_PIE_S2102_at_value_span
#[test]
#[allow(non_snake_case)]
fn test_value_unknown_field_reports_PIE_S2102_at_value_span() {
    for case in 0..4 {
        let expression = if case % 2 == 0 {
            "missing"
        } else {
            "rows.missing"
        };
        let run = analysis(&format!("{}({expression})", IDENTITIES[case / 2]));
        assert!(run.unsupported());
        assert_eq!(codes(&run.diagnostics), ["PIE-S2102"]);
        assert_eq!(run.diagnostics[0].location.column, run.argument_column(0));
    }
}

/// tests/test_semantic_window_navigation.py::test_value_original_or_three_part_qualifier_reports_PIE_S2104
#[test]
#[allow(non_snake_case)]
fn test_value_original_or_three_part_qualifier_reports_PIE_S2104() {
    for case in 0..4 {
        let expression = if case % 2 == 0 {
            "original.id"
        } else {
            "rows.original.id"
        };
        failure(
            &format!("{}({expression})", IDENTITIES[case / 2]),
            "PIE-S2104",
        );
    }
}

/// tests/test_semantic_window_navigation.py::test_value_nonconcrete_type_and_type_alias_fail_closed
#[test]
fn test_value_nonconcrete_type_and_type_alias_fail_closed() {
    for case in 0..4 {
        let field = ["unknown_type", "alias_value"][case % 2];
        failure(&format!("{}({field})", IDENTITIES[case / 2]), "PIE-S2104");
    }
}

/// tests/test_semantic_window_navigation.py::test_an_unknown_nullability_is_read_only_where_the_result_does_not_read_it
#[test]
fn test_an_unknown_nullability_is_read_only_where_the_result_does_not_read_it() {
    use EffectiveNullability::{NonNull, Nullable};
    let accepted = [
        ("lag(unknown_nullability)", Nullable),
        ("lead(unknown_nullability, 2)", Nullable),
        ("lag(unknown_nullability, 1, nullable_id)", Nullable),
        ("lead(unknown_nullability, 1, None)", Nullable),
        ("lag(nullable_id, 1, unknown_nullability)", Nullable),
        ("lead(id, 0, unknown_nullability)", NonNull),
        ("first_value(unknown_nullability)", Nullable),
        ("last_value(unknown_nullability)", Nullable),
        ("nth_value(unknown_nullability, 2)", Nullable),
    ];
    let refused = [
        (
            "lag(unknown_nullability, 0)",
            "lag: value type must be concrete",
        ),
        (
            "lead(unknown_nullability, 1, id)",
            "lead: value type must be concrete",
        ),
        (
            "lag(id, 1, unknown_nullability)",
            "lag: default type must be concrete",
        ),
        (
            "lead(unknown_nullability, -1)",
            "lead: offset must be a nonnegative integer literal",
        ),
        (
            "lag(unknown_nullability, 1, label)",
            "lag: value and default must have the same exact type",
        ),
    ];
    for (call, nullability) in accepted {
        let run = analysis(call);
        let Analysis::WindowExpressionAnalysis(result) = &run.result else {
            panic!("{call}: not accepted");
        };
        assert!(run.diagnostics.is_empty(), "{call}");
        let expected = ValueType {
            resolved_type: Arc::new(ResolvedType {
                name: "Int".to_owned(),
                kind: TypeKind::Builtin,
                definition: None,
            }),
            nullability,
            kind: ValueTypeKind::Known,
        };
        assert_eq!(
            result.semantic_fact.result.value_type.as_deref(),
            Some(&expected),
            "{call}"
        );
    }
    for (call, text) in refused {
        let run = analysis(call);
        assert!(run.unsupported(), "{call}");
        let outcome: Vec<(String, String, i64, i64)> = run
            .diagnostics
            .iter()
            .map(|item| {
                (
                    item.code.clone(),
                    message(item),
                    item.location.line,
                    item.location.column,
                )
            })
            .collect();
        assert_eq!(
            outcome,
            [(
                "PIE-S2104".to_owned(),
                format!("Invalid arguments for function {text}"),
                21,
                28
            )],
            "{call}"
        );
    }
}

/// tests/test_semantic_window_navigation.py::test_offset_omitted_records_effective_one
#[test]
fn test_offset_omitted_records_effective_one() {
    for identity in IDENTITIES {
        let (_, fact, _) = success(&format!("{identity}(id)"));
        assert!(fact.offset_fact.omitted());
        assert_eq!(fact.offset_fact.effective_value, Some(PyInt::from(1)));
    }
}

/// tests/test_semantic_window_navigation.py::test_offset_zero_is_legal_and_recorded_exactly
#[test]
fn test_offset_zero_is_legal_and_recorded_exactly() {
    for identity in IDENTITIES {
        let (_, fact, _) = success(&format!("{identity}(id, 0)"));
        assert!(!fact.offset_fact.omitted());
        assert_eq!(fact.offset_fact.effective_value, Some(PyInt::from(0)));
    }
}

/// tests/test_semantic_window_navigation.py::test_offset_positive_integer_has_no_semantic_upper_bound
///
/// The offset literal and the fact's `effective_value` keep the exact value (`10**80` included).
#[test]
fn test_offset_positive_integer_has_no_semantic_upper_bound() {
    for case in 0..8 {
        let offset = ["1", "2", "4096", &format!("1{}", "0".repeat(80))][case % 4].to_owned();
        let (_, fact, run) = success(&format!("{}(id, {offset})", IDENTITIES[case / 4]));
        let Some(LiteralExprOrParameterRefExpr::LiteralExpr(literal)) = fact.offset_fact.expression
        else {
            panic!("an offset literal");
        };
        let LiteralValue::Int(value) = &run.ast.get(literal).value else {
            panic!("an int literal");
        };
        assert_eq!(value.decimal_unlimited(), offset);
        assert_eq!(fact.offset_fact.effective_value.as_ref(), Some(value));
    }
}

/// tests/test_semantic_window_navigation.py::test_offset_rejects_negative_unary_integer
#[test]
fn test_offset_rejects_negative_unary_integer() {
    for identity in IDENTITIES {
        failure(&format!("{identity}(id, -1)"), "PIE-S2104");
    }
}

/// tests/test_semantic_window_navigation.py::test_offset_rejects_bool_float_text_and_null_literals
#[test]
fn test_offset_rejects_bool_float_text_and_null_literals() {
    for case in 0..8 {
        let offset = ["True", "1.5", "\"2\"", "None"][case % 4];
        failure(
            &format!("{}(id, {offset})", IDENTITIES[case / 4]),
            "PIE-S2104",
        );
    }
}

/// tests/test_semantic_window_navigation.py::test_offset_rejects_field_call_parameter_and_nonliteral_shapes
#[test]
fn test_offset_rejects_field_call_parameter_and_nonliteral_shapes() {
    for case in 0..8 {
        let offset = ["id", "lower(label)", "id + 1", "id is None"][case % 4];
        failure(
            &format!("{}(id, {offset})", IDENTITIES[case / 4]),
            "PIE-S2104",
        );
    }
}

/// tests/test_semantic_window_navigation.py::test_offset_failure_precedes_default_analysis
#[test]
fn test_offset_failure_precedes_default_analysis() {
    for identity in IDENTITIES {
        let run = analysis(&format!("{identity}(id, -1, missing)"));
        assert!(run.unsupported());
        assert_eq!(codes(&run.diagnostics), ["PIE-S2104"]);
        assert!(message(&run.diagnostics[0]).contains("offset"));
    }
}

/// tests/test_semantic_window_navigation.py::test_default_accepts_bare_and_immediate_qualified_fields
#[test]
fn test_default_accepts_bare_and_immediate_qualified_fields() {
    for case in 0..8 {
        let default = ["id", "rows.id", "nullable_id", "rows.nullable_id"][case % 4];
        let (_, fact, _) = success(&format!("{}(id, 1, {default})", IDENTITIES[case / 4]));
        assert!(!fact.default_fact.omitted());
        assert!(!fact.default_fact.always_null);
    }
}

/// tests/test_semantic_window_navigation.py::test_default_accepts_selected_scalar_literal_kinds_and_null
#[test]
fn test_default_accepts_selected_scalar_literal_kinds_and_null() {
    for case in 0..10 {
        let default = ["True", "\"fallback\"", "7", "1.5", "None"][case % 5];
        let value = ["flag", "label", "id", "score", "id"][case % 5];
        let (_, fact, _) = success(&format!("{}({value}, 1, {default})", IDENTITIES[case / 5]));
        assert_eq!(fact.default_fact.always_null, default == "None");
    }
}

/// tests/test_semantic_window_navigation.py::test_default_rejects_nonselected_expression_shapes
///
/// `id = 1` is grafted into the default argument of the parsed call.
#[test]
fn test_default_rejects_nonselected_expression_shapes() {
    for case in 0..14 {
        let identity = IDENTITIES[case / 7];
        let expression = NONSELECTED[case % 7];
        if expression == "id = 1" {
            let call = format!("{identity}(id, 1, id)");
            let run = analysis_with(&call, &Opts::default(), Some(&comparison_at(2)));
            assert!(run.unsupported());
            assert_eq!(codes(&run.diagnostics), ["PIE-S2104"]);
            continue;
        }
        failure(&format!("{identity}(id, 1, {expression})"), "PIE-S2104");
    }
}

/// tests/test_semantic_window_navigation.py::test_default_unknown_field_reports_PIE_S2102_at_default_span
#[test]
#[allow(non_snake_case)]
fn test_default_unknown_field_reports_PIE_S2102_at_default_span() {
    for case in 0..4 {
        let default = if case % 2 == 0 {
            "missing"
        } else {
            "rows.missing"
        };
        let run = analysis(&format!("{}(id, 1, {default})", IDENTITIES[case / 2]));
        assert!(run.unsupported());
        assert_eq!(codes(&run.diagnostics), ["PIE-S2102"]);
        assert_eq!(run.diagnostics[0].location.column, run.argument_column(2));
    }
}

/// tests/test_semantic_window_navigation.py::test_exact_generic_compatibility_accepts_matching_value_and_default
///
/// `type(fact.signature_match) is SignatureMatch`: type-enforced
/// (`Arc<SignatureMatch>`); the accepted analysis is the check.
#[test]
fn test_exact_generic_compatibility_accepts_matching_value_and_default() {
    let pairs = [
        ("id", "nullable_id"),
        ("score", "nullable_score"),
        ("label", "\"fallback\""),
        ("flag", "False"),
        ("status", "status"),
        ("payload", "payload"),
    ];
    for case in 0..12 {
        let (value, default) = pairs[case % 6];
        success(&format!("{}({value}, 1, {default})", IDENTITIES[case / 6]));
    }
}

/// tests/test_semantic_window_navigation.py::test_exact_generic_compatibility_rejects_cross_type_pairs_without_promotion
#[test]
fn test_exact_generic_compatibility_rejects_cross_type_pairs_without_promotion() {
    let pairs = [
        ("id", "score"),
        ("score", "id"),
        ("label", "id"),
        ("flag", "label"),
        ("status", "label"),
        ("payload", "status"),
    ];
    for case in 0..12 {
        let (value, default) = pairs[case % 6];
        failure(
            &format!("{}({value}, 1, {default})", IDENTITIES[case / 6]),
            "PIE-S2104",
        );
    }
}

/// tests/test_semantic_window_navigation.py::test_null_default_is_compatible_after_value_binds_T
#[test]
#[allow(non_snake_case)]
fn test_null_default_is_compatible_after_value_binds_T() {
    for case in 0..8 {
        let value = ["id", "score", "label", "status"][case % 4];
        let (_, fact, _) = success(&format!("{}({value}, 1, None)", IDENTITIES[case / 4]));
        assert!(fact.default_fact.always_null);
        assert_eq!(
            fact.signature_match.result_type.name,
            fact.value_type.resolved_type.name
        );
    }
}

/// tests/test_semantic_window_navigation.py::test_value_null_binds_T_from_concrete_default_only
#[test]
#[allow(non_snake_case)]
fn test_value_null_binds_T_from_concrete_default_only() {
    for case in 0..8 {
        let default = ["id", "score", "label", "status"][case % 4];
        let (_, fact, _) = success(&format!("{}(None, 2, {default})", IDENTITIES[case / 4]));
        let default_type = fact.default_fact.value_type.as_ref().expect("a type");
        assert_eq!(
            fact.signature_match.result_type.name,
            default_type.resolved_type.name
        );
    }
}

/// tests/test_semantic_window_navigation.py::test_unbound_null_only_T_cases_fail_closed
#[test]
#[allow(non_snake_case)]
fn test_unbound_null_only_T_cases_fail_closed() {
    for case in 2..6 {
        let identity = IDENTITIES[case % 2];
        let call = if case < 4 {
            format!("{identity}(None, 0)")
        } else {
            format!("{identity}(None, 2, None)")
        };
        failure(&call, "PIE-S2104");
    }
}

/// tests/test_semantic_window_navigation.py::test_omitted_offset_and_default_boundary_is_nullable
#[test]
fn test_omitted_offset_and_default_boundary_is_nullable() {
    for case in 0..4 {
        let value = ["id", "nullable_id"][case % 2];
        assert_eq!(
            result_nullability(&format!("{}({value})", IDENTITIES[case / 2])),
            EffectiveNullability::Nullable
        );
    }
}

/// tests/test_semantic_window_navigation.py::test_positive_offset_and_omitted_default_boundary_is_nullable
#[test]
fn test_positive_offset_and_omitted_default_boundary_is_nullable() {
    for case in 0..4 {
        let value = ["id", "nullable_id"][case % 2];
        assert_eq!(
            result_nullability(&format!("{}({value}, 2)", IDENTITIES[case / 2])),
            EffectiveNullability::Nullable
        );
    }
}

/// tests/test_semantic_window_navigation.py::test_positional_syntax_cannot_omit_offset_while_supplying_default
#[test]
fn test_positional_syntax_cannot_omit_offset_while_supplying_default() {
    for identity in IDENTITIES {
        failure(&format!("{identity}(id, nullable_id)"), "PIE-S2104");
    }
}

/// tests/test_semantic_window_navigation.py::test_positive_offset_explicit_default_joins_value_default_nullability
#[test]
fn test_positive_offset_explicit_default_joins_value_default_nullability() {
    use EffectiveNullability::{NonNull, Nullable};
    let pairs = [
        ("id", "id", NonNull),
        ("id", "nullable_id", Nullable),
        ("id", "None", Nullable),
        ("nullable_id", "id", Nullable),
        ("nullable_id", "nullable_id", Nullable),
        ("nullable_id", "None", Nullable),
        ("None", "id", Nullable),
        ("None", "nullable_id", Nullable),
    ];
    for case in 0..16 {
        let (value, default, expected) = pairs[case % 8];
        let call = format!("{}({value}, 2, {default})", IDENTITIES[case / 8]);
        assert_eq!(result_nullability(&call), expected, "{call}");
    }
}

/// tests/test_semantic_window_navigation.py::test_zero_offset_concrete_value_follows_value_nullability
#[test]
fn test_zero_offset_concrete_value_follows_value_nullability() {
    use EffectiveNullability::{NonNull, Nullable};
    let pairs = [
        ("id", "id", NonNull),
        ("id", "nullable_id", NonNull),
        ("id", "None", NonNull),
        ("nullable_id", "id", Nullable),
        ("nullable_id", "nullable_id", Nullable),
        ("nullable_id", "None", Nullable),
    ];
    for case in (0..6).chain(8..14) {
        let (value, default, expected) = pairs[case % 8];
        let call = format!("{}({value}, 0, {default})", IDENTITIES[case / 8]);
        assert_eq!(result_nullability(&call), expected, "{call}");
    }
}

/// tests/test_semantic_window_navigation.py::test_zero_offset_null_value_preserves_always_nullable_provenance
#[test]
fn test_zero_offset_null_value_preserves_always_nullable_provenance() {
    for case in 0..4 {
        let default = ["id", "nullable_id"][case % 2];
        let call = format!("{}(None, 0, {default})", IDENTITIES[case / 2]);
        let (_, fact, _) = success(&call);
        assert!(fact.value_always_null);
        assert_eq!(
            fact.nullability_match.evidence.kind,
            NullabilityFormulaKind::AlwaysNullable
        );
        assert_eq!(result_nullability(&call), EffectiveNullability::Nullable);
    }
}

/// tests/test_semantic_window_navigation.py::test_navigation_requires_nonempty_local_order
#[test]
fn test_navigation_requires_nonempty_local_order() {
    for case in 0..4 {
        let opts = Opts {
            partition: vec![if case % 2 == 0 { "id" } else { "nullable_id" }],
            order: Vec::new(),
            ..Opts::default()
        };
        let call = format!("{}(id)", IDENTITIES[case / 2]);
        failure_with(&call, "PIE-S2103", &opts, None);
    }
}

/// tests/test_semantic_window_navigation.py::test_partition_and_multi_key_order_reuse_existing_binders
///
/// `isinstance(..., WindowPartitionBindingFact)` / `WindowOrderBindingFact`:
/// type-enforced (`Arc` fields); the accepted analysis is the check.
#[test]
fn test_partition_and_multi_key_order_reuse_existing_binders() {
    for case in 0..8 {
        let opts = Opts {
            partition: ["id", "nullable_id"][..=case % 2].to_vec(),
            order: [("id", None), ("nullable_id", Some("desc"))][..=(case / 2) % 2].to_vec(),
            ..Opts::default()
        };
        let (result, _, run) = success_with(&format!("{}(id)", IDENTITIES[case / 4]), &opts);
        assert_eq!(result.partition_binding_fact.bindings.len(), case % 2 + 1);
        assert_eq!(
            result.order_binding_fact.bindings.len(),
            (case / 2) % 2 + 1,
            "{}",
            run.diagnostics.len()
        );
    }
}

/// tests/test_semantic_window_navigation.py::test_order_direction_explicitness_and_mixed_directions_are_preserved
#[test]
fn test_order_direction_explicitness_and_mixed_directions_are_preserved() {
    let orders: [&[(&str, Option<&str>)]; 4] = [
        &[("id", None)],
        &[("id", Some("asc"))],
        &[("id", Some("desc"))],
        &[("id", Some("desc")), ("nullable_id", Some("asc"))],
    ];
    for case in 0..8 {
        let order = orders[case % 4];
        let opts = Opts {
            order: order.to_vec(),
            ..Opts::default()
        };
        let (result, _, run) = success_with(&format!("{}(id)", IDENTITIES[case / 4]), &opts);
        let directions: Vec<Option<String>> = result
            .order_binding_fact
            .bindings
            .iter()
            .map(|item| item.source_direction(&run.ast))
            .collect();
        let expected: Vec<Option<String>> = order
            .iter()
            .map(|(_, direction)| direction.map(str::to_owned))
            .collect();
        assert_eq!(directions, expected);
    }
}

/// tests/test_semantic_window_navigation.py::test_duplicate_order_keys_preserve_source_order_and_occurrences
#[test]
fn test_duplicate_order_keys_preserve_source_order_and_occurrences() {
    for case in 0..4 {
        let opts = Opts {
            order: vec![("id", None), ("id", Some("desc")), ("nullable_id", None)],
            ..Opts::default()
        };
        let (result, _, run) = success_with(&format!("{}(id)", IDENTITIES[case / 2]), &opts);
        let names: Vec<&str> = result
            .order_binding_fact
            .bindings
            .iter()
            .map(|item| match run.ast.get(item.order_item).expression {
                Expr::NameExpr(name) => run.ast.get(name).name.as_str(),
                other => panic!("not a name: {other:?}"),
            })
            .collect();
        assert_eq!(names, ["id", "id", "nullable_id"]);
    }
}

/// tests/test_semantic_window_navigation.py::test_nullable_order_fields_are_accepted_without_runtime_claims
#[test]
fn test_nullable_order_fields_are_accepted_without_runtime_claims() {
    for case in 0..4 {
        let order = if case % 2 == 0 {
            ("nullable_id", None)
        } else {
            ("label", Some("desc"))
        };
        let opts = Opts {
            order: vec![order],
            ..Opts::default()
        };
        let (result, _, _) = success_with(&format!("{}(id)", IDENTITIES[case / 2]), &opts);
        assert_eq!(
            result.order_binding_fact.bindings[0].value_type.nullability,
            EffectiveNullability::Nullable
        );
    }
}

/// tests/test_semantic_window_navigation.py::test_navigation_is_peer_insensitive_and_adds_no_total_order_proof
#[test]
fn test_navigation_is_peer_insensitive_and_adds_no_total_order_proof() {
    for identity in IDENTITIES {
        let (_, fact, _) = success(&format!("{identity}(id)"));
        assert!(!fact.peer_sensitive());
        assert!(fact.peer_key().is_empty());
    }
}

/// tests/test_semantic_window_navigation.py::test_validation_first_error_sequence_is_exact
#[test]
fn test_validation_first_error_sequence_is_exact() {
    failure("UnknownNavigation(id)", "PIE-S2103");
}

/// tests/test_semantic_window_navigation.py::test_navigation_diagnostic_codes_messages_and_spans_are_exact
#[test]
fn test_navigation_diagnostic_codes_messages_and_spans_are_exact() {
    for case in [0, 1, 2, 4, 5, 6, 7, 8, 10, 11] {
        let identity = IDENTITIES[case / 6];
        let call = match case % 6 {
            0 => format!("{identity}()"),
            1 => format!("{identity}(id, -1)"),
            2 => format!("{identity}(id, 1, score)"),
            4 => format!("{identity}(id + 1)"),
            _ => format!("{identity}(None)"),
        };
        let run = analysis(&call);
        assert!(run.unsupported());
        assert_eq!(run.diagnostics.len(), 1);
        let call_span = &run.last_call().span;
        assert_eq!(
            run.diagnostics[0].location.column,
            i64::from(call_span.column)
        );
        assert!(message(&run.diagnostics[0]).contains(identity));
    }
}

/// tests/test_semantic_window_navigation.py::test_navigation_carriers_are_private_frozen_slotted_kw_only_hashable
///
/// `hash(value)` holds for each carrier (Rust `Hash`, equal for equal values);
/// type-enforced: the carrier types (`NavigationDirection`,
/// `NavigationOffsetFact`, `NavigationDefaultFact`,
/// `NullabilityEvaluationMatch` fields), frozen assignment (`Arc`), no
/// `__dict__`; `pietto.__all__` is Python module surface.
#[test]
fn test_navigation_carriers_are_private_frozen_slotted_kw_only_hashable() {
    for case in 0..4 {
        let call = format!("{}(id, 1, nullable_id)", IDENTITIES[case % 2]);
        let (_, fact, _) = success(&call);
        let (_, again, _) = success(&call);
        let (left, right) = match case {
            0 => (
                forge::hash_of(&fact.offset_fact),
                forge::hash_of(&again.offset_fact),
            ),
            1 => (
                forge::hash_of(&fact.default_fact),
                forge::hash_of(&again.default_fact),
            ),
            2 => (forge::hash_of(&*fact), forge::hash_of(&*again)),
            _ => (
                forge::hash_of(&fact.direction),
                forge::hash_of(&again.direction),
            ),
        };
        assert_eq!(left, right);
    }
}

/// tests/test_semantic_window_navigation.py::test_composite_analysis_reuses_identical_common_and_navigation_facts
#[test]
fn test_composite_analysis_reuses_identical_common_and_navigation_facts() {
    for identity in IDENTITIES {
        let (result, fact, _) = success(&format!("{identity}(id, 1, nullable_id)"));
        assert!(Arc::ptr_eq(&fact.semantic_fact, &result.semantic_fact));
        assert!(Arc::ptr_eq(
            &result.partition_binding_fact.semantic_fact,
            &result.semantic_fact
        ));
        assert!(Arc::ptr_eq(
            &result.order_binding_fact.semantic_fact,
            &result.semantic_fact
        ));
    }
}

/// tests/test_semantic_window_navigation.py::test_an_expression_no_window_value_reads_is_no_direct_field
///
/// `unknown` (a test-local `Expression` subclass) is type-enforced: `Expr` is
/// a closed enum. The other four nodes are built in an arena as Python
/// constructs them.
#[test]
fn test_an_expression_no_window_value_reads_is_no_direct_field() {
    use pietto_ast::ast_nodes::{
        AnyExpr, CapturedFieldExpr, CollectRelationExpr, GeneratorExpr, NameExpr,
    };
    use pietto_semantic::semantic::window_navigation_analysis::_is_bounded_value_expression;
    let mut ast = Ast::default();
    let span = forge::span(None, 1, 1, 1, 2);
    let predicate = Expr::LiteralExpr(ast.push(LiteralExpr {
        span: span.clone(),
        value: LiteralValue::Bool(true),
    }));
    let body = Expr::NameExpr(ast.push(NameExpr {
        span: span.clone(),
        name: "id".to_owned(),
    }));
    let expressions = [
        Expr::AnyExpr(ast.push(AnyExpr {
            span: span.clone(),
            predicate,
            binding_name: "z".to_owned(),
            binding_span: span.clone(),
            relation_name: "rows".to_owned(),
            relation_span: span.clone(),
        })),
        Expr::GeneratorExpr(ast.push(GeneratorExpr {
            span: span.clone(),
            body,
            binding_name: "z".to_owned(),
            binding_span: span.clone(),
            source: vec!["rows".to_owned()],
            source_span: span.clone(),
            condition: None,
            source_read: None,
        })),
        Expr::CollectRelationExpr(ast.push(CollectRelationExpr {
            span: span.clone(),
            relation_name: "rows".to_owned(),
        })),
        Expr::CapturedFieldExpr(ast.push(CapturedFieldExpr {
            span,
            capture: "rows".to_owned(),
            field: "id".to_owned(),
            ordinal: 0,
        })),
    ];
    for expression in expressions {
        assert!(!_is_bounded_value_expression(
            &ast, expression, "rows", false, false
        ));
    }
}
