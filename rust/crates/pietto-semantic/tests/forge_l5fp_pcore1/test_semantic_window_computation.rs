//! `tests/test_semantic_window_computation.py`: the common window kernel
//! (`semantic.window_analysis.analyze_window_computation`) against the historical single-file
//! analysis (`analyze_window_expression`) over a hand-built input schema. Rows of this lane only.

use std::collections::BTreeSet;
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Ast, Expr, Id, QueryDef, SelectItem, WindowExpr, WindowFrameBound};
use pietto_semantic::py::{
    TableDefOrQueryDef, ValidatedFrameOrValidatedFrameNotApplicable as Frame,
    WindowComputationAnalysisOrAggregateWindowComputationEtc306895 as Common,
    WindowExpressionAnalysisOrAggregateWindowAnalysisEtc25bfe4 as Historical,
};
use pietto_semantic::semantic::model::{
    EffectiveNullability, ResolvedType, RowField, RowSchema, TypeKind,
};
use pietto_semantic::semantic::window_analysis::{
    analyze_window_computation, analyze_window_expression,
};
use pietto_semantic::semantic::window_semantics::{
    ResolvedWindowFrame, ResolvedWindowSpecification, ValidatedFrame, ValidatedWindowSpecification,
    WindowComputationAnalysis, WindowExpressionAnalysis,
};
use pyvalue::PyStr;

use crate::forge;

const HEADER: &str = "shape Row:\n    id: Int\n    value: Int | None\nsource rows: Row = postgres.table(\"rows\")\nquery result:\n    from rows\n    select:\n";

/// The test's `RowSchema(fields={"id": NON_NULL Int, "value": NULLABLE Int})`.
fn schema() -> Arc<RowSchema> {
    let field = |name: &str, nullability| {
        Arc::new(RowField {
            name: name.to_owned(),
            resolved_type: Arc::new(ResolvedType {
                name: "Int".to_owned(),
                kind: TypeKind::Builtin,
                definition: None,
            }),
            nullability,
            definition: None,
            elements: None,
            digits: Default::default(),
        })
    };
    Arc::new(RowSchema {
        fields: IndexMap::from([
            ("id".to_owned(), field("id", EffectiveNullability::NonNull)),
            (
                "value".to_owned(),
                field("value", EffectiveNullability::Nullable),
            ),
        ]),
        ..RowSchema::default()
    })
}

/// The parsed file's last query and its first select item.
fn parsed(source: &str, path: &str) -> (Ast, Id<QueryDef>, Id<SelectItem>) {
    let (ast, script) = forge::parse(source, path);
    let query = forge::last_query(&ast, script);
    let item = ast.get(query).select_items[0];
    (ast, query, item)
}

/// `analyze_window_expression(definition=..., item=..., selected_output_ordinal=0, source_id=path,
/// input_schema=schema, field_qualifier="rows", value_types=..., diagnostics=...)`.
fn historical(
    ast: &mut Ast,
    query: Id<QueryDef>,
    item: Id<SelectItem>,
    path: &str,
    diagnostics: &mut Vec<Arc<pietto_diag::errors::Diagnostic>>,
) -> Historical {
    analyze_window_expression(
        ast,
        &TableDefOrQueryDef::QueryDef(query),
        item,
        0,
        &PyStr::from(path),
        &schema(),
        "rows",
        &mut IndexMap::new(),
        diagnostics,
        None,
        None,
        None,
        None,
        true,
        false,
        false,
        false,
    )
}

/// `b`'s frame with `a`'s bound ids where the bounds are equal by value. Python compares the
/// frozen `WindowFrameBound` dataclasses by value; the arena gives each analysis its own
/// synthesized default bounds.
fn frame_by_value(
    ast: &Ast,
    a: &ResolvedWindowFrame,
    b: &ResolvedWindowFrame,
) -> Arc<ResolvedWindowFrame> {
    let same = |x: Option<Id<WindowFrameBound>>, y: Option<Id<WindowFrameBound>>| match (x, y) {
        (Some(x), Some(y)) => forge::bound_value(ast, x) == forge::bound_value(ast, y),
        (x, y) => x == y,
    };
    if !(same(a.start, b.start) && same(a.end, b.end)) {
        return Arc::new(b.clone());
    }
    Arc::new(ResolvedWindowFrame {
        start: a.start,
        end: a.end,
        ..b.clone()
    })
}

/// `a == b` with Python's dataclass equality of the frame bounds ([`frame_by_value`]).
fn specification_eq(
    ast: &Ast,
    a: &ValidatedWindowSpecification,
    b: &ValidatedWindowSpecification,
) -> bool {
    let frame = match (&a.frame, &b.frame) {
        (Frame::ValidatedFrame(x), Frame::ValidatedFrame(y)) => {
            Frame::ValidatedFrame(Arc::new(ValidatedFrame {
                resolved: frame_by_value(ast, &x.resolved, &y.resolved),
                classification: y.classification,
            }))
        }
        (_, other) => other.clone(),
    };
    let b = ValidatedWindowSpecification {
        resolved: Arc::new(ResolvedWindowSpecification {
            frame: frame_by_value(ast, &a.resolved.frame, &b.resolved.frame),
            ..(*b.resolved).clone()
        }),
        frame,
        ..b.clone()
    };
    *a == b
}

/// `_standalone_pair(call, frame=frame)`, with the arena.
fn standalone_pair(
    call: &str,
    frame: Option<&str>,
) -> (
    Ast,
    Arc<WindowExpressionAnalysis>,
    Arc<WindowComputationAnalysis>,
) {
    let path = "slice10-differential.pietto";
    let frame = frame.map(|frame| format!(" {frame}")).unwrap_or_default();
    let source = format!(
        "{HEADER}        result = {call} window(partition by id order by value desc{frame})\n"
    );
    let (mut ast, query, item) = parsed(&source, path);
    let Expr::WindowExpr(expression) = ast.get(item).expression else {
        panic!("not a window")
    };
    let expression: Id<WindowExpr> = expression;
    let mut historical_diagnostics = Vec::new();
    let historical = historical(&mut ast, query, item, path, &mut historical_diagnostics);
    let mut common_diagnostics = Vec::new();
    let common = analyze_window_computation(
        &mut ast,
        expression,
        Some(&schema()),
        "rows",
        &mut IndexMap::new(),
        &mut common_diagnostics,
        None,
        true,
        None,
        None,
        None,
        None,
        &BTreeSet::new(),
        None,
        false,
        None,
        None,
        &BTreeSet::new(),
    );
    assert!(historical_diagnostics.is_empty() && common_diagnostics.is_empty());
    let Historical::WindowExpressionAnalysis(historical) = historical else {
        panic!("historical is not a WindowExpressionAnalysis")
    };
    let Common::WindowComputationAnalysis(common) = common else {
        panic!("common is not a WindowComputationAnalysis")
    };
    (ast, historical, common)
}

/// tests/test_semantic_window_computation.py::test_common_kernel_is_differentially_compatible_for_all_builtin_families
#[test]
fn test_common_kernel_is_differentially_compatible_for_all_builtin_families() {
    for call in [
        "row_number()",
        "rank()",
        "dense_rank()",
        "percent_rank()",
        "cume_dist()",
        "ntile(4)",
        "lag(value)",
        "lead(value, 0, value)",
        "first_value(value)",
        "last_value(value) ignore nulls",
        "nth_value(value, 2) from last",
    ] {
        let (ast, historical, common) = standalone_pair(call, None);
        assert_eq!(historical.semantic_fact.result, common.result, "{call}");
        assert!(
            specification_eq(
                &ast,
                &historical.validated_specification,
                &common.validated_specification
            ),
            "{call}"
        );
        assert_eq!(
            historical.partition_binding_fact.bindings, common.partition_bindings,
            "{call}"
        );
        assert_eq!(
            historical.order_binding_fact.bindings, common.order_bindings,
            "{call}"
        );
        assert_eq!(
            historical.ranking_fact.is_none(),
            common.ranking_advance_policy.is_none(),
            "{call}"
        );
        assert_eq!(
            historical.distribution_fact.is_none(),
            common.distribution_policy.is_none(),
            "{call}"
        );
        assert_eq!(
            historical.navigation_fact.is_none(),
            common.navigation.is_none(),
            "{call}"
        );
        assert_eq!(
            historical.frame_value_fact.is_none(),
            common.frame_value.is_none(),
            "{call}"
        );
    }
}

/// tests/test_semantic_window_computation.py::test_common_kernel_projects_rows_range_groups_exclude_and_modifiers
#[test]
fn test_common_kernel_projects_rows_range_groups_exclude_and_modifiers() {
    for (call, frame, unit, exclusion) in [
        (
            "first_value(value)",
            "rows between unbounded preceding and current row exclude ties",
            "rows",
            "ties",
        ),
        (
            "last_value(value) ignore nulls",
            "range current row exclude current row",
            "range",
            "current_row",
        ),
        (
            "nth_value(value, 2) from last",
            "groups current row exclude group",
            "groups",
            "group",
        ),
    ] {
        let (ast, historical, common) = standalone_pair(call, Some(frame));
        let resolved = &common.validated_specification.resolved.frame;
        assert_eq!(resolved.unit.map(|unit| unit.value()), Some(unit), "{call}");
        assert_eq!(
            resolved.exclusion.map(|exclusion| exclusion.value()),
            Some(exclusion),
            "{call}"
        );
        assert!(
            specification_eq(
                &ast,
                &historical.validated_specification,
                &common.validated_specification
            ),
            "{call}"
        );
    }
}

const ORDER: &str = "order by id";
const COMPUTED_ORDER: &str = "order by id + 1";
const UNSUPPORTED: &str = "Unsupported window computation for function";
const AGGREGATE: &str = "Aggregate window functions are not implemented:";
const LET_HINT: &str = "; compute it in a `let` and name that `let` in the window";

/// tests/test_semantic_window_computation.py::test_refused_window_computations_name_their_reason
#[test]
fn test_refused_window_computations_name_their_reason() {
    let cases: Vec<(&str, String, String)> = vec![
        (
            "result = sum(value)",
            ORDER.into(),
            format!("{AGGREGATE} sum"),
        ),
        (
            "result = count()",
            ORDER.into(),
            format!("{AGGREGATE} count"),
        ),
        (
            "result = avg(value)",
            ORDER.into(),
            format!("{AGGREGATE} avg"),
        ),
        (
            "result = min(value)",
            ORDER.into(),
            format!("{AGGREGATE} min"),
        ),
        (
            "result = max(value)",
            ORDER.into(),
            format!("{AGGREGATE} max"),
        ),
        (
            "result = count_distinct(value)",
            ORDER.into(),
            format!("{AGGREGATE} count_distinct"),
        ),
        (
            "result = count_distinct(value, id)",
            ORDER.into(),
            format!("{AGGREGATE} count_distinct"),
        ),
        (
            "result = stddev(value)",
            ORDER.into(),
            format!("{AGGREGATE} stddev"),
        ),
        (
            "result = median(value)",
            ORDER.into(),
            format!("{AGGREGATE} median"),
        ),
        (
            "result = variance(value)",
            ORDER.into(),
            format!("{AGGREGATE} variance"),
        ),
        (
            "result = kurtosis(value)",
            ORDER.into(),
            "Unknown function: kurtosis".into(),
        ),
        (
            "result = row_numbr()",
            ORDER.into(),
            "Unknown function: row_numbr".into(),
        ),
        (
            "result = SUM(value)",
            ORDER.into(),
            "Unknown function: SUM".into(),
        ),
        (
            "result = row_number()",
            "partition by id".into(),
            format!("{UNSUPPORTED} row_number: requires at least one window order field"),
        ),
        (
            "result = rank()",
            COMPUTED_ORDER.into(),
            format!("{UNSUPPORTED} rank: window order expression must be a direct field{LET_HINT}"),
        ),
        (
            "result = lag(value)",
            COMPUTED_ORDER.into(),
            format!("{UNSUPPORTED} lag: window order expression must be a direct field{LET_HINT}"),
        ),
        (
            "result = first_value(value)",
            format!("partition by value + 1 {ORDER}"),
            format!(
                "{UNSUPPORTED} first_value: window partition expression must be a direct field{LET_HINT}"
            ),
        ),
    ];
    for (item, spec, message) in cases {
        let path = "window-refusal.pietto";
        let source = format!("{HEADER}        {item} window({spec})\n");
        let (mut ast, query, first) = parsed(&source, path);
        let mut diagnostics = Vec::new();
        let result = historical(&mut ast, query, first, path, &mut diagnostics);
        assert!(
            matches!(result, Historical::WindowExpressionUnsupported(_)),
            "{item}"
        );
        let seen: Vec<_> = (diagnostics.iter())
            .map(|d| {
                (
                    d.code.clone(),
                    d.message.as_str().expect("utf-8").to_owned(),
                    d.location.column,
                )
            })
            .collect();
        assert_eq!(seen, vec![("PIE-S2103".to_owned(), message, 18)], "{item}");
    }
}

/// fzp2-l5: `ntile`'s buckets, `lag`'s offset and `nth_value`'s position keep the literal's exact
/// Python int beyond i64 in both analyses (they saturated at i64::MAX before).
#[test]
fn window_structural_literals_beyond_i64_keep_their_exact_int() {
    for literal in [
        "9223372036854775807",
        "9223372036854775808",
        "123456789012345678901234567890",
    ] {
        let exact = Some(pyvalue::PyInt::from_decimal(false, literal).expect("digits"));
        let (_, historical, common) = standalone_pair(&format!("ntile({literal})"), None);
        let distribution = historical.distribution_fact.as_ref().expect("ntile");
        assert_eq!(
            (&distribution.bucket_count, &common.bucket_count),
            (&exact, &exact)
        );
        let (_, historical, common) = standalone_pair(&format!("lag(value, {literal})"), None);
        let offset = &historical
            .navigation_fact
            .as_ref()
            .expect("lag")
            .offset_fact;
        assert_eq!(offset.effective_value, exact);
        let offset = &common.navigation.as_ref().expect("lag").offset_fact;
        assert_eq!(offset.effective_value, exact);
        let (_, historical, common) =
            standalone_pair(&format!("nth_value(value, {literal})"), None);
        let frame_value = historical.frame_value_fact.as_ref().expect("nth_value");
        let position = frame_value.position_fact.as_ref().expect("a position");
        assert_eq!(position.effective_value, exact);
        let frame_value = common.frame_value.as_ref().expect("nth_value");
        let position = frame_value.position_fact.as_ref().expect("a position");
        assert_eq!(position.effective_value, exact);
    }
}
