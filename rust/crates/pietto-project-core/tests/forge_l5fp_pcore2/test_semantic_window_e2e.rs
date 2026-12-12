//! `tests/test_semantic_window_e2e.py`: the window provenance of a real project (lane
//! l5winlineage). Literal values are the 0.2.3 oracle's
//! (`stage2/prep/l5winlineage/dump-0.2.3.txt`); the package-graph half of the Python test retired
//! with its graph model.

use std::sync::Arc;

use pietto_ast::ast_nodes::{Definition, Expr, Span, WindowFrameUnit, WindowUseKind};
use pietto_diag::errors::SourceLocation;
use pietto_project_core::_project::model::{ProjectRowResultRole, ProjectSemanticResult};
use pietto_project_core::_project::module_semantic_fact_preservation::{
    _WindowAnalysis, ProjectModuleCandidateBucketStatus, ProjectModuleRelationSemanticFacts,
};
use pietto_project_core::_project::row_dependency_graph::ProjectRowDependencyNodeKind as Node;
use pietto_project_core::_project::window_semantics::{
    WindowAnalysis, WindowDependencyRole as Role, WindowResultProjectFact, WindowSemanticProvenance,
};
use pietto_project_core::py::{
    DefinitionOrValuesRelationDefEtcab6652 as OccDef,
    ResolvedNamedWindowNamespaceOrNamedWindowResolutionFailure as Namespace,
};
use pietto_semantic::semantic::window_semantics::{
    WindowComponentOrigin as Origin, WindowFrameApplicability as Applicability,
    WindowFrameExclusion, WindowNthDirection, WindowNullTreatment,
};

use crate::forge::Project;

/// `POSTGRES_NATIVE`.
const POSTGRES_NATIVE: &str = "shape Row:\n    id: Int\n    value: Int | None\n    category: Text | None\n\
source rows: Row = postgres.table(\"rows\")\n\
query result:\n    from rows\n    let child = window base\n    let unused = window(order by id)\n    let base = window(partition by group_name order by total desc)\n    group by:\n        category\n    select:\n        group_name = category\n        total = sum(value)\n        ranking = row_number() window child\n        first = first_value(group_name) respect nulls window child\n        nth = nth_value(group_name, 2) from first respect nulls window child\n        previous = lag(group_name, 1, group_name) respect nulls window child\n    having:\n        total > 0\n    order by:\n        ranking\n    limit 5\n";

/// A `main.pietto` location (line, column, end line, end column).
fn at((line, column, end_line, end_column): (i64, i64, i64, i64)) -> SourceLocation {
    SourceLocation::new(
        Some("main.pietto".into()),
        line,
        column,
        Some(end_line),
        Some(end_column),
    )
}

/// `_source_location(span)`.
fn span_at(span: &Span) -> SourceLocation {
    SourceLocation::new(
        span.path.as_deref().cloned(),
        i64::from(span.line),
        i64::from(span.column),
        Some(i64::from(span.end_line)),
        Some(i64::from(span.end_column)),
    )
}

/// `_relation(project, "main.pietto", name)`.
fn relation(
    semantic: &ProjectSemanticResult,
    name: &str,
) -> Arc<ProjectModuleRelationSemanticFacts> {
    let facts = semantic.module_semantic_facts.as_ref().expect("facts");
    let matches: Vec<_> = (facts.environments.iter())
        .flat_map(|environment| environment.relation_facts.iter())
        .filter(|fact| {
            fact.owner.identity.module_path.as_str() == Some("main.pietto")
                && fact.owner.identity.declared_name == name
        })
        .cloned()
        .collect();
    assert_eq!(matches.len(), 1, "{name}");
    matches[0].clone()
}

/// The frame, null-treatment and nth fields of one provenance.
type Frame = (
    Origin,
    Applicability,
    Option<WindowFrameUnit>,
    bool,
    bool,
    Option<WindowFrameExclusion>,
    Option<WindowNullTreatment>,
    bool,
    Option<WindowNthDirection>,
    bool,
);

fn frame(p: &WindowSemanticProvenance) -> Frame {
    (
        p.frame_origin,
        p.frame_applicability,
        p.frame_unit,
        p.frame_start.is_some(),
        p.frame_end.is_some(),
        p.frame_exclusion,
        p.null_treatment,
        p.null_treatment_is_explicit,
        p.nth_direction,
        p.nth_direction_is_explicit,
    )
}

/// One dependency occurrence: global and role ordinals, role, target kind and name, location,
/// target result role.
type Dependency = (
    i64,
    i64,
    Role,
    Node,
    String,
    SourceLocation,
    Option<ProjectRowResultRole>,
);

fn dependencies(fact: &WindowResultProjectFact) -> Vec<Dependency> {
    (fact.dependency_occurrences.iter())
        .map(|item| {
            (
                item.global_ordinal,
                item.role_ordinal,
                item.role,
                item.target.kind,
                item.target.name.clone(),
                (*item.location).clone(),
                item.target_result_role,
            )
        })
        .collect()
}

/// tests/test_semantic_window_e2e.py::test_real_project_lineage_and_private_inspection_retain_authorship
#[test]
fn test_real_project_lineage_and_private_inspection_retain_authorship() {
    let (stages, semantic) =
        Project::new("window-e2e", &[("main.pietto", POSTGRES_NATIVE)]).semantic();
    let ast = &stages.ast;
    let relation = relation(&semantic, "result");
    let Some(Namespace::ResolvedNamedWindowNamespace(namespace)) = &relation.named_window_namespace
    else {
        panic!("a resolved named-window namespace")
    };
    let templates: Vec<_> = (namespace.templates.iter())
        .map(|template| {
            (
                ast.get(template.declaration).name.as_str(),
                template.occurrence.declaration_position,
                span_at(&template.occurrence.span),
            )
        })
        .collect();
    assert_eq!(
        templates,
        [
            ("child", 0, at((8, 5, 8, 28))),
            ("unused", 1, at((9, 5, 9, 37))),
            ("base", 2, at((10, 5, 10, 67))),
        ]
    );
    let child = &namespace.templates[0];
    let OccDef::Definition(Definition::QueryDef(definition)) = relation.owner.definition else {
        panic!("a query")
    };
    let base = (ast.get(definition).named_windows.iter())
        .map(|item| ast.get(*item))
        .find(|item| item.name == "base")
        .expect("base");
    let spec = ast.get(base.spec.expect("a spec"));
    let span = |expression: &Expr| span_at(ast.node(expression.raw()).span().expect("a span"));
    let partition_location = span(&spec.partition_by[0]);
    let order_location = span(&ast.get(spec.order_by[0]).expression);
    assert_eq!(partition_location, at((10, 36, 10, 46)));
    assert_eq!(order_location, at((10, 56, 10, 61)));

    let names: Vec<_> = (relation.window_outputs.iter())
        .map(|output| output.output_name.as_deref().expect("a name"))
        .collect();
    assert_eq!(names, ["ranking", "first", "nth", "previous"]);
    for output in &relation.window_outputs {
        assert_eq!(output.status, ProjectModuleCandidateBucketStatus::Concrete);
        let Some(_WindowAnalysis::WindowExpressionAnalysis(analysis)) = &output.analysis else {
            panic!("a window expression analysis")
        };
        let Expr::WindowExpr(authored) = ast.get(output.item).expression else {
            panic!("a window expression")
        };
        assert_eq!(analysis.authored_expression(), authored);
        let named_use = analysis.resolved_named_use.as_ref().expect("a named use");
        assert!(Arc::ptr_eq(&named_use.composed.namespace, namespace));
        let fact = output.project_fact.as_ref().expect("a project fact");
        let WindowAnalysis::WindowExpressionAnalysis(fact_analysis) = &fact.analysis else {
            panic!("a window expression analysis")
        };
        assert!(Arc::ptr_eq(fact_analysis, analysis));
        let provenance = &fact.semantic_provenance;
        let WindowAnalysis::WindowExpressionAnalysis(provenance_analysis) = &provenance.analysis
        else {
            panic!("a window expression analysis")
        };
        assert!(Arc::ptr_eq(provenance_analysis, analysis));
        assert_eq!(provenance.use_kind, WindowUseKind::NamedDirect);
        let target = provenance.named_target.as_ref().expect("a named target");
        assert!(Arc::ptr_eq(target, &child.occurrence));
        assert_eq!(provenance.partition_origin, Origin::Inherited);
        assert_eq!(provenance.order_origin, Origin::Inherited);
        let location_of = |role: Role| {
            (fact.dependency_occurrences.iter())
                .find(|item| item.role == role)
                .map(|item| (*item.location).clone())
        };
        assert_eq!(
            location_of(Role::WindowPartition),
            Some(partition_location.clone())
        );
        assert_eq!(location_of(Role::WindowOrder), Some(order_location.clone()));
    }

    let fact = |index: usize| {
        let output = &relation.window_outputs[index];
        output.project_fact.clone().expect("a project fact")
    };
    let (ranking, first, nth, previous) = (fact(0), fact(1), fact(2), fact(3));
    let functions: Vec<_> = [&ranking, &first, &nth, &previous]
        .map(|fact| fact.semantic_provenance.function_identity.name.clone())
        .to_vec();
    assert_eq!(functions, ["row_number", "first_value", "nth_value", "lag"]);

    let group = |position| {
        (
            Node::OutputField,
            "group_name".to_owned(),
            at(position),
            Some(ProjectRowResultRole::GroupKey),
        )
    };
    let dependency = |ordinal, role, (kind, name, location, result_role)| {
        (ordinal, 0, role, kind, name, location, result_role)
    };
    let partition = |ordinal| dependency(ordinal, Role::WindowPartition, group((10, 36, 10, 46)));
    let order = |ordinal| {
        dependency(
            ordinal,
            Role::WindowOrder,
            (
                Node::OutputField,
                "total".to_owned(),
                at((10, 56, 10, 61)),
                Some(ProjectRowResultRole::AggregateResult),
            ),
        )
    };
    assert_eq!(
        dependencies(&ranking),
        [
            dependency(
                0,
                Role::RelationInput,
                (
                    Node::RelationInput,
                    "rows".to_owned(),
                    at((16, 19, 16, 31)),
                    None
                )
            ),
            partition(1),
            order(2),
        ]
    );
    assert_eq!(
        dependencies(&first),
        [
            dependency(0, Role::WindowArgument, group((17, 29, 17, 39))),
            partition(1),
            order(2),
        ]
    );
    assert_eq!(
        dependencies(&nth),
        [
            dependency(0, Role::WindowArgument, group((18, 25, 18, 35))),
            partition(1),
            order(2),
        ]
    );
    assert_eq!(
        dependencies(&previous),
        [
            dependency(0, Role::WindowArgument, group((19, 24, 19, 34))),
            dependency(1, Role::WindowDefault, group((19, 39, 19, 49))),
            partition(2),
            order(3),
        ]
    );

    let not_applicable: Frame = (
        Origin::NotApplicable,
        Applicability::NotApplicable,
        None,
        false,
        false,
        None,
        None,
        false,
        None,
        false,
    );
    let range = |nth: Option<WindowNthDirection>| -> Frame {
        (
            Origin::EffectiveDefault,
            Applicability::Applicable,
            Some(WindowFrameUnit::Range),
            true,
            true,
            Some(WindowFrameExclusion::NoOthers),
            Some(WindowNullTreatment::RespectNulls),
            true,
            nth,
            nth.is_some(),
        )
    };
    assert_eq!(frame(&ranking.semantic_provenance), not_applicable);
    assert_eq!(frame(&first.semantic_provenance), range(None));
    assert_eq!(
        frame(&nth.semantic_provenance),
        range(Some(WindowNthDirection::FromFirst))
    );
    assert_eq!(
        frame(&previous.semantic_provenance),
        (
            Origin::NotApplicable,
            Applicability::NotApplicable,
            None,
            false,
            false,
            None,
            Some(WindowNullTreatment::RespectNulls),
            true,
            None,
            false,
        )
    );
}

/// Native (owner, 2026-12-11): an explicit-module project refuses an `ntile` count, a `lag` or
/// `lead` offset or an `nth_value` position literal above 9223372036854775807 as a single file
/// does, with the file's PIE-S2104 at the call after a frame offset's own, in a selected, named,
/// QUALIFY and joined window; 9223372036854775807 itself passes. These are the file's diagnostics
/// of the source; 0.2.5's project check passed them.
#[test]
fn a_window_count_literal_beyond_signed64_is_refused_as_in_a_single_file() {
    let source = [
        "shape Row:",
        "    id: Int",
        "    n: Int | None",
        "source rows: Row = postgres.table(\"rows\")",
        "query q:",
        "    from rows",
        "    let ordered = window(order by id)",
        "    select:",
        "        id",
        "        a = ntile(BIG) window ordered",
        "        b = lag(n, BIG) window(order by id)",
        "        c = lead(n, BIG, 0) window(order by id)",
        "        d = nth_value(n, BIG) window(order by id rows between BIG preceding and current row)",
        "        e = ntile(9223372036854775807) window(order by id)",
        "query r:",
        "    from rows",
        "    select:",
        "        id",
        "    qualify coalesce(lag(n, BIG) window(order by id), 0) > 1",
        "query pairs:",
        "    from rows",
        "    select:",
        "        id",
        "        n",
        "query j:",
        "    from rows",
        "    let x = pairs",
        "    inner join x on rows.id == x.id",
        "    select:",
        "        id = rows.id",
        "        f = ntile(BIG) window(order by rows.id)",
        "query k:",
        "    from rows",
        "    let x = pairs",
        "    inner join x on rows.id == x.id",
        "    select:",
        "        id = rows.id",
        "    qualify lag(x.n, BIG) window(order by rows.id) == 1",
        "",
    ]
    .join("\n")
    .replace("BIG", "9223372036854775808");
    let count = |name: &str, line: i64, column: i64, end_column: i64| {
        let message = format!(
            "Invalid arguments for function {name}: integer literal must not exceed 9223372036854775807"
        );
        (message, at((line, column, line, end_column)))
    };
    let frame = "Invalid window frame for function nth_value: ROWS offsets must be nonnegative integer literals up to 9223372036854775807";
    let (_, completed) = Project::new("window-counts", &[("main.pietto", &source)]).completed();
    assert!(!completed.ok);
    let found: Vec<_> = (completed.diagnostics.iter())
        .map(|item| {
            assert_eq!(item.code, "PIE-S2104");
            let message = item.message.as_str().expect("UTF-8").to_owned();
            (message, (*item.location).clone())
        })
        .collect();
    assert_eq!(
        found,
        [
            count("ntile", 10, 13, 39),
            count("lag", 11, 13, 40),
            count("lead", 12, 13, 44),
            (frame.to_owned(), at((13, 13, 13, 46))),
            count("nth_value", 13, 13, 46),
            count("lag", 19, 22, 49),
            count("ntile", 31, 13, 39),
            count("lag", 38, 13, 42),
        ]
    );
}
