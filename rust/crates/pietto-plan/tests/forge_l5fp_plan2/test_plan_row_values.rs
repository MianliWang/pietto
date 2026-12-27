//! `tests/test_plan_row_values.py`: contextual row planning through real completion, IR and
//! runtime inspection. Every source is the test's own text (`_pietto_plan_row._source` and
//! `ROW_BODY` for the row plans).

use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, CollectRelationExpr, Expr, Id, LetBinding, Span};
use pietto_plan::_project::project_sql_plan::{
    ProjectSQLDemand as D, ProjectSQLExpressionBlockUse, ProjectSQLPlan,
};
use pietto_plan::_project::project_sql_plan_expressions::{
    ProjectSQLExpression as X, ProjectSQLExpressionRole, ProjectSQLSite, ProjectSQLStagePortKind,
    scalar_children, scalar_nodes,
};
use pietto_plan::_project::project_sql_plan_inspection::inspect_project_sql_plan;
use pietto_plan::py::LetBindingOrWhereClauseOrSelectItemOrOrderItem as Occurrence;
use pietto_plan::py::ProjectIRLogicalOperatorOccurrenceOrProjectIRQueryBlockOperatorOccurrenceEtcacc49c as Op;
use pietto_plan::py::ProjectRowFieldOrLetBindingEtc4210bf as PortKey;
use pietto_plan::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSite as LetSite;
use pietto_plan::py::ProjectSQLPlanOrProjectSQLPlanUnavailable as Plan;
use pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleSelectExpressionFact;
use pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry as Entry;
use pietto_semantic::semantic::model::{EffectiveNullability, ValueType};

use crate::forge::{self, Roots};
use crate::forge_l5fp_plan2::common::{PRESERVE, changed, plan_product, with_facts};

/// `_pietto_plan_row.ROW_BODY`.
const ROW_BODY: &str = "    let a = rows.id + 1\n    let b = a * 2\n    where b > 0 and flag\n    select:\n        first = b + a\n        again = b\n        third = b\n        literal = 5\n";

/// `_pietto_plan_row._source(body)` (kind `query`, family `postgres`).
fn source(body: &str) -> String {
    format!(
        "shape Row:\n    id: Int\n    key: Int | None\n    id_key = unique(id)\n    flag: Bool | None\nsource rows: Row = postgres.table(\"rows\")\nquery result:\n    from rows\n{body}"
    )
}

/// The module fixture `row_plans`: two `_source(ROW_BODY)` products (one arena); the roots and
/// plan of the first and the plan of the second.
fn row_plans() -> (Roots, Arc<ProjectSQLPlan>, Arc<ProjectSQLPlan>) {
    let source = source(ROW_BODY);
    let mut roots = forge::many("row_plans", &[&source, &source], false);
    let foreign = plan_product(&roots.remove(1)).0;
    let roots = roots.remove(0);
    let plan = plan_product(&roots).0;
    (roots, plan, foreign)
}

/// `_product(path, source)`: the roots and the verified plan.
fn product(name: &str, source: &str) -> (Roots, Arc<ProjectSQLPlan>) {
    let roots = forge::roots(name, source);
    let plan = plan_product(&roots).0;
    (roots, plan)
}

/// `_graft(e, field=value)` of an expression of one of the listed variants (`v` is the record).
macro_rules! graft_x {
    ($e:expr, |$v:ident| $field:ident = $value:expr; $($variant:ident),+) => {
        match $e {
            $(X::$variant($v) => X::$variant(graft_arc!($v, $field = $value)),)+
            _ => panic!("an expression this port does not forge"),
        }
    };
}

/// `_graft(plan, expressions=tuple(changed.get(id(e), e) for e in plan.expressions))`: each
/// changed expression replaces the one with its `ref`.
fn with_expressions(plan: &ProjectSQLPlan, changed: &[X]) -> ProjectSQLPlan {
    let expressions = (plan.expressions.iter())
        .map(|e| {
            let forged = changed.iter().find(|c| Arc::ptr_eq(c.r#ref(), e.r#ref()));
            forged.unwrap_or(e).clone()
        })
        .collect();
    graft!(plan, expressions = expressions)
}

/// The expressions of one variant, in plan order.
macro_rules! of_variant {
    ($plan:expr, $variant:ident) => {
        ($plan.expressions.iter())
            .filter_map(|e| match e {
                X::$variant(v) => Some(v.clone()),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
}

/// The expression site behind `site` (a row site of the row plans).
fn row_site(
    site: &ProjectSQLSite,
) -> Arc<pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpressionSite> {
    match site {
        ProjectSQLSite::ProjectSQLExpressionSite(s) => s.clone(),
        _ => panic!("not a row expression site"),
    }
}

/// `let_value.site.occurrence` (a LET binding).
fn let_binding(site: &LetSite) -> Id<LetBinding> {
    match site {
        LetSite::ProjectSQLExpressionSite(s) => match &s.occurrence {
            Occurrence::LetBinding(binding) => *binding,
            _ => panic!("not a LET site"),
        },
        _ => panic!("not a row expression site"),
    }
}

/// tests/test_plan_row_values.py::test_complete_row_inventory_mutations
#[test]
fn test_complete_row_inventory_mutations() {
    let (roots, plan, foreign) = row_plans();
    let checked = (roots.verify(&Plan::ProjectSQLPlan(plan.clone()), PRESERVE)).expect("verify");
    macro_rules! inventories {
        ($($section:ident),*) => {$(
            for change in ["empty", "omit", "duplicate", "reverse", "foreign"] {
                let values = &plan.$section;
                let altered = match change {
                    "empty" => vec![],
                    "omit" => forge::drop_first(values),
                    "duplicate" => forge::dup_first(values),
                    "reverse" if values.len() > 1 => forge::reversed(values),
                    "reverse" => forge::dup_first(values),
                    _ => foreign.$section.clone(),
                };
                let at = format!("{} {change}", stringify!($section));
                let candidate = Arc::new(graft!(plan, $section = altered));
                let result = (roots.verify(&Plan::ProjectSQLPlan(candidate.clone()), PRESERVE))
                    .unwrap_or_else(|error| panic!("{at}: verification raised {error:?}"));
                assert!(!result.verified(), "{at}: still verifies");
                let grafted = Arc::new(graft!(checked, plan = Plan::ProjectSQLPlan(candidate)));
                assert_py_err!(
                    inspect_project_sql_plan(&roots.ast, &grafted),
                    ValueError,
                    "VERIFIED"
                );
            }
        )*};
    }
    inventories!(
        expression_sites,
        expressions,
        operands,
        stage_ports,
        let_values,
        filters
    );
}

/// tests/test_plan_row_values.py::test_context_and_field_level_corruptions
///
/// `helper_visible` (a stage port appended to `exports`) is type-enforced: `exports` holds
/// `Arc<ProjectSQLPort>`, never a `ProjectSQLStagePort`.
#[test]
fn test_context_and_field_level_corruptions() {
    let (roots, plan, foreign) = row_plans();
    macro_rules! changed {
        ($section:ident, $index:expr, |$v:tt| $value:expr) => {
            graft!(
                plan,
                $section = forge::with_entry(&plan.$section, $index, |$v| $value)
            )
        };
    }
    macro_rules! site {
        ($field:ident = $value:expr) => {
            changed!(expression_sites, 0, |s| {
                ProjectSQLSite::ProjectSQLExpressionSite(graft_arc!(row_site(s), $field = $value))
            })
        };
    }
    let reference_index = (plan.expressions.iter())
        .position(|e| {
            matches!(e, X::ProjectSQLReference(_))
                && e.site().role() == ProjectSQLExpressionRole::Select
        })
        .expect("reference");
    let (X::ProjectSQLReference(reference), X::ProjectSQLReference(foreign_reference)) = (
        &plan.expressions[reference_index],
        &foreign.expressions[reference_index],
    ) else {
        panic!("not references")
    };
    macro_rules! reference {
        ($field:ident = $value:expr) => {
            changed!(expressions, reference_index, |_| {
                X::ProjectSQLReference(graft_arc!(reference, $field = $value))
            })
        };
    }
    let helper_index = (plan.stage_ports.iter())
        .position(|p| Arc::ptr_eq(&p.r#ref, &plan.let_values[0].port))
        .expect("helper");
    let foreign_site = row_site(&foreign.expression_sites[0]);
    let last = plan.blocks.last().expect("blocks").r#ref.clone();
    let mutations = [
        (
            "site_owner",
            site!(owner = foreign.scope.selected_owner.clone()),
        ),
        ("site_scope", site!(block = last)),
        (
            "site_input",
            site!(input_schema = foreign_site.input_schema.clone()),
        ),
        (
            "site_evidence",
            site!(evidence = foreign_site.evidence.clone()),
        ),
        (
            "site_prefix",
            site!(let_prefix = row_site(&plan.expression_sites[2]).let_prefix.clone()),
        ),
        ("site_role", site!(role = ProjectSQLExpressionRole::Select)),
        (
            "foreign_type",
            // `replace(value_type)`: an equal value type with a new identity.
            changed!(expressions, 0, |e| graft_x!(
                e,
                |v| value_type = Arc::new((*v.value_type).clone());
                ProjectSQLBinary,
                ProjectSQLReference
            )),
        ),
        (
            "other_expression",
            changed!(expressions, 0, |e| match &foreign.expressions[0] {
                X::ProjectSQLBinary(f) =>
                    graft_x!(e, |v| expression = f.expression; ProjectSQLBinary),
                _ => panic!("not a binary"),
            }),
        ),
        (
            "operand_child",
            changed!(operands, 0, |o| graft_arc!(
                o,
                child = plan
                    .expressions
                    .last()
                    .expect("expressions")
                    .r#ref()
                    .clone()
            )),
        ),
        (
            "operand_order",
            changed!(operands, 0, |o| graft_arc!(o, position = 1)),
        ),
        (
            "reference_fact",
            reference!(reference = foreign_reference.reference.clone()),
        ),
        (
            "old_scope_capture",
            reference!(port = plan.let_values[1].port.clone()),
        ),
        (
            "raw_input_capture",
            reference!(port = plan.input_ports[0].r#ref.clone()),
        ),
        (
            "reference_symbol",
            reference!(symbol = plan.symbols[0].clone()),
        ),
        (
            "helper_source",
            changed!(stage_ports, helper_index, |p| graft_arc!(
                p,
                source = plan.input_ports[0].r#ref.clone()
            )),
        ),
        (
            "helper_key",
            changed!(stage_ports, helper_index, |p| graft_arc!(
                p,
                key = PortKey::LetBinding(let_binding(&plan.let_values[1].site))
            )),
        ),
        (
            "helper_type",
            changed!(stage_ports, helper_index, |p| graft_arc!(
                p,
                type_evidence = foreign.stage_ports[helper_index].type_evidence.clone()
            )),
        ),
        (
            "helper_kind",
            changed!(stage_ports, helper_index, |p| graft_arc!(
                p,
                kind = ProjectSQLStagePortKind::Input
            )),
        ),
        (
            "block_predecessor",
            changed!(blocks, 2, |b| graft_arc!(
                b,
                predecessor = plan.input_uses[0].r#ref.clone()
            )),
        ),
        (
            "block_exports",
            changed!(blocks, 1, |b| graft_arc!(
                b,
                exports = plan.blocks[0].exports.clone()
            )),
        ),
        (
            "duplicate_definition",
            changed!(let_values, 1, |l| graft_arc!(
                l,
                expression = plan.let_values[0].expression.clone()
            )),
        ),
        (
            "filter_retention",
            changed!(filters, 0, |f| graft_arc!(f, retention_effects = vec![])),
        ),
        (
            "filter_predicate",
            changed!(filters, 0, |f| graft_arc!(
                f,
                predicate = plan.let_values[0].expression.clone()
            )),
        ),
    ];
    for (mutation, candidate) in mutations {
        assert!(!roots.verified(candidate, PRESERVE), "{mutation}");
    }
}

/// tests/test_plan_row_values.py::test_every_new_origin_and_demand_is_mandatory
#[test]
fn test_every_new_origin_and_demand_is_mandatory() {
    let (roots, plan, _) = row_plans();
    let without = |len: usize, i: usize| (0..len).filter(move |j| *j != i);
    for i in plan.bindings.origins.len()..plan.origins.len() {
        let kept = without(plan.origins.len(), i).map(|j| plan.origins[j].clone());
        let omitted = graft!(plan, origins = kept.collect());
        assert!(!roots.verified(omitted, PRESERVE), "origins {i} omitted");
        let wrong = forge::with_entry(&plan.origins, i, |o| {
            graft_arc!(o, role = plan.origins[0].role)
        });
        assert!(
            !roots.verified(graft!(plan, origins = wrong), PRESERVE),
            "origins {i} role"
        );
    }
    let subject = plan.sources[0].r#ref.clone();
    for i in plan.bindings.demands.len()..plan.demands.len() {
        let kept = without(plan.demands.len(), i).map(|j| plan.demands[j].clone());
        let omitted = graft!(plan, demands = kept.collect());
        assert!(!roots.verified(omitted, PRESERVE), "demands {i} omitted");
        macro_rules! subject {
            ($($variant:ident),+) => {
                match &plan.demands[i] {
                    $(D::$variant(d) => D::$variant(graft_arc!(d, subject = subject.clone())),)+
                }
            };
        }
        let wrong = subject!(
            ProjectSQLLiteralDemand,
            ProjectSQLSetDemand,
            ProjectSQLValuesDemand,
            ProjectSQLResultDemand,
            ProjectSQLSourceRealizationDemand,
            ProjectSQLExportRepresentationDemand,
            ProjectSQLExpressionDemand,
            ProjectSQLStageValueDemand,
            ProjectSQLFilterDemand,
            ProjectSQLScopeDemand,
            ProjectSQLJoinDemand,
            ProjectSQLAggregateDemand,
            ProjectSQLWindowDemand,
            ProjectSQLCollectionDemand
        );
        let wrong = forge::with_entry(&plan.demands, i, |_| wrong.clone());
        assert!(
            !roots.verified(graft!(plan, demands = wrong), PRESERVE),
            "demands {i} subject"
        );
    }
}

/// `operator.kind.value`.
fn operator_kind(operator: &Op) -> &'static str {
    match operator {
        Op::ProjectIRLogicalOperatorOccurrence(o) => o.kind.value(),
        _ => panic!("the row plans hold only logical operators"),
    }
}

/// tests/test_plan_row_values.py::test_generated_blocks_partition_the_logical_operator_ledger
#[test]
fn test_generated_blocks_partition_the_logical_operator_ledger() {
    let (roots, plan, _) = row_plans();
    let kinds: Vec<Vec<_>> = (plan.blocks.iter())
        .map(|b| b.operators.iter().map(operator_kind).collect())
        .collect();
    let expected: [&[&str]; 4] = [
        &["relation_input"],
        &[],
        &["row_filter"],
        &["final_projection"],
    ];
    assert_eq!(kinds, expected);
    let Entry::ProjectIRReusedEffectiveOutput(entry) = &plan.blocks[0].selected else {
        panic!("not a reused effective output")
    };
    let original = &entry.semantic_entry.fragment.logical_stage.operators;
    let actual: Vec<_> = plan.blocks.iter().flat_map(|b| &b.operators).collect();
    assert_eq!(actual.len(), original.len());
    for (a, b) in actual.iter().zip(original) {
        assert!(matches!(a, Op::ProjectIRLogicalOperatorOccurrence(a) if Arc::ptr_eq(a, b)));
    }
    let operators = (original.iter())
        .map(|o| Op::ProjectIRLogicalOperatorOccurrence(o.clone()))
        .collect();
    let wrong = graft_arc!(plan.blocks[1], operators = operators);
    let blocks = forge::with_entry(&plan.blocks, 1, |_| wrong.clone());
    assert!(!roots.verified(graft!(plan, blocks = blocks), PRESERVE));
}

/// tests/test_plan_row_values.py::test_unknown_scalar_child_fails_closed
///
/// Python's `UnknownExpression` subclass cannot exist in Rust (`Expr` is a closed enum): the
/// unknown kind here is `CollectRelationExpr`, an expression outside `_KNOWN_EXPRESSIONS`.
#[test]
fn test_unknown_scalar_child_fails_closed() {
    let (ast, unknown) = unknown_expression();
    assert_py_err!(
        scalar_children(&ast, unknown, &|_| false),
        ValueError,
        "Unsupported scalar expression"
    );
}

/// tests/test_plan_row_values.py::test_unknown_scalar_terminal_fails_closed
///
/// As `test_unknown_scalar_child_fails_closed`: the unknown kind is `CollectRelationExpr`.
#[test]
fn test_unknown_scalar_terminal_fails_closed() {
    let (ast, unknown) = unknown_expression();
    assert_py_err!(
        scalar_nodes(&ast, unknown, &[unknown], &|_| false),
        ValueError,
        "Unsupported scalar expression"
    );
}

/// `UnknownExpression(span=Span(path=None, line=1, column=1, end_line=1, end_column=2))`.
fn unknown_expression() -> (Ast, Expr) {
    let mut ast = Ast::new();
    let unknown = ast.push(CollectRelationExpr {
        span: Span {
            path: None,
            line: 1,
            column: 1,
            end_line: 1,
            end_column: 2,
            occurrence: 0,
        },
        relation_name: "rows".into(),
    });
    (ast, Expr::CollectRelationExpr(unknown))
}

/// tests/test_plan_row_values.py::test_exact_stage_queries_and_no_construction_in_readers
///
/// The stage queries are here; the forbid half (no plan, binding or scalar construction while
/// verifying and inspecting) is the in-crate test of the same name in
/// `src/_project/forge_tests_l5fp_plan2.rs`.
#[test]
fn test_exact_stage_queries_and_no_construction_in_readers() {
    let (roots, plan, foreign) = row_plans();
    let checked = (roots.verify(&Plan::ProjectSQLPlan(plan.clone()), PRESERVE)).expect("verify");
    let view = inspect_project_sql_plan(&roots.ast, &checked).expect("view");
    let last = plan.blocks.last().expect("blocks");
    let first = view.stage_context(&plan.blocks[0].r#ref).expect("first");
    for symbol in &view.stage_context(&last.r#ref).expect("last").symbols {
        assert_py_err!(first.lookup(&symbol.r#ref), ValueError, "scope");
    }
    assert_py_err!(
        view.expression(foreign.expressions[0].r#ref()),
        ValueError,
        "belong"
    );
    assert_py_err!(
        view.stage_context(&foreign.blocks[0].r#ref),
        ValueError,
        "belong"
    );
}

const EXISTS_SOURCE: &str = "shape Row:\n    id: Int\n    key: Int | None\n    id_key = unique(id)\nsource rows: Row = postgres.table(\"rows\")\nsource tags: Row = postgres.table(\"tags\")\nquery flagged:\n    from tags\n    select:\n        id\nquery result:\n    let picked:\n        from tags\n        where id > 0\n        select:\n            id\n    from rows\n    where exists picked and not exists flagged\n    select:\n        id\n";

/// `_block_reads(plan, uses)`.
fn block_reads(
    plan: &ProjectSQLPlan,
    uses: Vec<Arc<ProjectSQLExpressionBlockUse>>,
) -> ProjectSQLPlan {
    let bindings = graft_arc!(plan.bindings, expression_block_uses = uses.clone());
    graft!(plan, bindings = bindings, expression_block_uses = uses)
}

/// tests/test_plan_row_values.py::test_expression_block_uses_cannot_be_dropped_forged_or_swapped
#[test]
fn test_expression_block_uses_cannot_be_dropped_forged_or_swapped() {
    let (roots, plan) = product("exists_plan", EXISTS_SOURCE);
    let reads = &plan.expression_block_uses;
    let exists = of_variant!(plan, ProjectSQLRelationExists);
    assert_eq!(exists.len(), 2);
    assert!((exists.iter().zip(reads)).all(|(e, r)| Arc::ptr_eq(&e.r#use, &r.r#ref)));
    for mutation in [
        "deleted",
        "inner_source",
        "forged_producer",
        "swapped_reads",
        "edge_swap",
    ] {
        let candidate = match mutation {
            "deleted" => block_reads(&plan, vec![]),
            "inner_source" => {
                let kept = plan.sources[..1].to_vec();
                let bindings = graft_arc!(plan.bindings, sources = kept.clone());
                graft!(plan, bindings = bindings, sources = kept)
            }
            "forged_producer" => {
                let other = (plan.bindings.definitions.iter())
                    .find(|d| d.entry.owner().identity.declared_name == "rows")
                    .expect("rows")
                    .r#ref
                    .clone();
                let forged = graft_arc!(reads[0], producer = other);
                block_reads(&plan, vec![forged, reads[1].clone()])
            }
            "swapped_reads" => with_expressions(
                &plan,
                &[
                    X::ProjectSQLRelationExists(graft_arc!(
                        exists[0],
                        r#use = exists[1].r#use.clone()
                    )),
                    X::ProjectSQLRelationExists(graft_arc!(
                        exists[1],
                        r#use = exists[0].r#use.clone()
                    )),
                ],
            ),
            _ => block_reads(
                &plan,
                vec![
                    graft_arc!(reads[0], edge = reads[1].edge.clone()),
                    graft_arc!(reads[1], edge = reads[0].edge.clone()),
                ],
            ),
        };
        assert!(!roots.verified(candidate, PRESERVE), "{mutation}");
    }
}

const SCALAR_SOURCE: &str = "shape Row:\n    id: Int\n    key: Int | None\n    id_key = unique(id)\nsource rows: Row = postgres.table(\"rows\")\nsource tags: Row = postgres.table(\"tags\")\nquery result:\n    let picked:\n        from tags\n        select:\n            id\n            key\n    from rows\n    where id == scalar picked.id\n    select:\n        id\n        k = scalar tags.key\n";

/// tests/test_plan_row_values.py::test_a_scalar_read_leaf_keeps_its_column_type_and_block_use
#[test]
fn test_a_scalar_read_leaf_keeps_its_column_type_and_block_use() {
    let (roots, plan) = product("scalar_read", SCALAR_SOURCE);
    let reads = &plan.expression_block_uses;
    let scalars = of_variant!(plan, ProjectSQLRelationScalar);
    assert_eq!(scalars.len(), reads.len());
    assert!((scalars.iter().zip(reads)).all(|(e, r)| Arc::ptr_eq(&e.r#use, &r.r#ref)));
    let columns: Vec<_> = reads.iter().map(|r| r.edge.column).collect();
    assert_eq!(columns, [Some(0), Some(1)]);
    assert!((scalars.iter()).all(|e| e.value_type.nullability == EffectiveNullability::Nullable));
    let first = &scalars[0];
    for mutation in ["non_null", "other_type", "swapped_reads"] {
        let changed = match mutation {
            "non_null" => vec![graft_arc!(
                first,
                value_type = Arc::new(ValueType {
                    nullability: EffectiveNullability::NonNull,
                    ..(*first.value_type).clone()
                })
            )],
            "other_type" => {
                let bool_type = (plan.expressions.iter())
                    .find_map(|e| match e {
                        X::ProjectSQLComparison(c) => Some(c.value_type.clone()),
                        _ => None,
                    })
                    .expect("comparison");
                vec![graft_arc!(first, value_type = bool_type)]
            }
            _ => vec![
                graft_arc!(scalars[0], r#use = scalars[1].r#use.clone()),
                graft_arc!(scalars[1], r#use = scalars[0].r#use.clone()),
            ],
        };
        let changed: Vec<_> = changed
            .into_iter()
            .map(X::ProjectSQLRelationScalar)
            .collect();
        let candidate = with_expressions(&plan, &changed);
        assert!(!roots.verified(candidate, PRESERVE), "{mutation}");
    }
}

const MEMBERSHIP_SOURCE: &str = "shape Row:\n    id: Int\n    key: Int | None\n    id_key = unique(id)\nsource rows: Row = postgres.table(\"rows\")\nsource tags: Row = postgres.table(\"tags\")\nquery keys:\n    from tags\n    select:\n        key\nquery result:\n    let picked:\n        from tags\n        where id > 0\n        select:\n            id\n    from rows\n    where id in picked\n    select:\n        id\n        f = key not in keys\n";

/// tests/test_plan_row_values.py::test_membership_leaves_cannot_be_swapped_or_retyped
///
/// `existence` (a `ProjectSQLRelationExists` holding the membership's `RelationMembershipExpr`)
/// is type-enforced: `ProjectSQLRelationExists.expression` is `Id<RelationExistsExpr>`.
#[test]
fn test_membership_leaves_cannot_be_swapped_or_retyped() {
    let (roots, plan) = product("membership_leaves", MEMBERSHIP_SOURCE);
    let reads = of_variant!(plan, ProjectSQLRelationMembership);
    let negated: Vec<_> = (reads.iter())
        .map(|e| roots.ast.get(e.expression).negated)
        .collect();
    assert_eq!(negated, [false, true]);
    let uses = &plan.expression_block_uses;
    assert!((reads.iter().zip(uses)).all(|(e, u)| Arc::ptr_eq(&e.r#use, &u.r#ref)));
    let [first, second] = &reads[..] else {
        panic!("two membership reads")
    };
    for mutation in ["swapped_reads", "nullability", "left_value"] {
        let changed = match mutation {
            "swapped_reads" => vec![
                graft_arc!(first, r#use = second.r#use.clone()),
                graft_arc!(second, r#use = first.r#use.clone()),
            ],
            // A well-formed Bool type, but three-valued membership is never non-NULL.
            "nullability" => vec![graft_arc!(
                first,
                value_type = Arc::new(ValueType {
                    nullability: EffectiveNullability::NonNull,
                    ..(*first.value_type).clone()
                })
            )],
            _ => vec![graft_arc!(first, value = second.value.clone())],
        };
        let changed: Vec<_> = (changed.into_iter())
            .map(X::ProjectSQLRelationMembership)
            .collect();
        let candidate = with_expressions(&plan, &changed);
        assert!(!roots.verified(candidate, PRESERVE), "{mutation}");
    }
    assert!(roots.verified(graft!(plan), PRESERVE));
}

const CAPTURE_SOURCE: &str = "shape Row:\n    id: Int\n    key: Int | None\n    id_key = unique(id)\nsource rows: Row = postgres.table(\"rows\")\nsource tags: Row = postgres.table(\"tags\")\nquery result:\n    let matched:\n        capture r\n        capture rows\n        from tags\n        where tags.key == r.key and tags.id == rows.id\n        select:\n            id\n    from rows\n    let r = tags\n    left join r on rows.id == r.id\n    where exists matched\n    select:\n        id = rows.id\n";

/// tests/test_plan_row_values.py::test_capture_records_and_captured_reads_cannot_be_forged
#[test]
fn test_capture_records_and_captured_reads_cannot_be_forged() {
    let (roots, plan) = product("capture_records", CAPTURE_SOURCE);
    let [right, left] = &plan.captures[..] else {
        panic!("two captures")
    };
    let reads = of_variant!(plan, ProjectSQLCapturedField);
    let fields: Vec<_> = (reads.iter())
        .map(|e| (roots.ast.get(e.expression).capture.as_str(), e.position))
        .collect();
    assert_eq!(fields, [("r", 3), ("rows", 0)]);
    for mutation in [
        "deleted",
        "swapped_ports",
        "other_field_position",
        "other_capture",
        "forged_block",
    ] {
        let candidate = match mutation {
            "deleted" => graft!(plan, captures = vec![left.clone()]),
            "swapped_ports" => graft!(
                plan,
                captures = vec![
                    graft_arc!(right, ports = left.ports.clone()),
                    graft_arc!(left, ports = right.ports.clone()),
                ]
            ),
            "other_field_position" => with_expressions(
                &plan,
                &[X::ProjectSQLCapturedField(graft_arc!(
                    reads[0],
                    position = 2
                ))],
            ),
            "other_capture" => with_expressions(
                &plan,
                &[X::ProjectSQLCapturedField(graft_arc!(
                    reads[1],
                    capture = right.r#ref.clone()
                ))],
            ),
            _ => {
                let other = (plan.blocks.iter())
                    .find(|b| !Arc::ptr_eq(&b.r#ref, &right.block))
                    .expect("other block")
                    .r#ref
                    .clone();
                graft!(
                    plan,
                    captures = vec![graft_arc!(right, block = other), left.clone()]
                )
            }
        };
        assert!(!roots.verified(candidate, PRESERVE), "{mutation}");
    }
}

/// Phase70 S14: a scalar read in SELECT and a NOT IN read in WHERE of two capturing lets.
const SCALAR_IN_CAPTURE_SOURCE: &str = "shape Row:\n    id: Int\n    key: Int | None\n    id_key = unique(id)\nsource rows: Row = postgres.table(\"rows\")\nsource tags: Row = postgres.table(\"tags\")\nquery result:\n    let matched:\n        capture rows\n        from tags\n        where tags.key == rows.key\n        select:\n            id\n            key\n    let other:\n        capture rows\n        from tags\n        where tags.id == rows.id\n        select:\n            id\n    from rows\n    where rows.id not in other\n    select:\n        id = rows.id\n        k = scalar matched.key\n";

/// tests/test_plan_row_values.py::test_scalar_and_in_capture_records_cannot_be_swapped
#[test]
fn test_scalar_and_in_capture_records_cannot_be_swapped() {
    let (roots, plan) = product("scalar_in_capture", SCALAR_IN_CAPTURE_SOURCE);
    let [scalar, membership] = &plan.captures[..] else {
        panic!("two captures")
    };
    let read = |r| (plan.expressions.iter()).find(|e| Arc::ptr_eq(e.r#ref(), r));
    assert!(matches!(
        read(&scalar.read),
        Some(X::ProjectSQLRelationScalar(_))
    ));
    assert!(matches!(
        read(&membership.read),
        Some(X::ProjectSQLRelationMembership(_))
    ));
    assert!(!Arc::ptr_eq(&scalar.block, &membership.block));
    for mutation in ["swapped_reads", "swapped_blocks", "swapped_ports"] {
        let captures = match mutation {
            "swapped_reads" => vec![
                graft_arc!(scalar, read = membership.read.clone()),
                graft_arc!(membership, read = scalar.read.clone()),
            ],
            "swapped_blocks" => vec![
                graft_arc!(scalar, block = membership.block.clone()),
                graft_arc!(membership, block = scalar.block.clone()),
            ],
            _ => vec![
                graft_arc!(scalar, ports = membership.ports.clone()),
                graft_arc!(membership, ports = scalar.ports.clone()),
            ],
        };
        assert!(
            !roots.verified(graft!(plan, captures = captures), PRESERVE),
            "{mutation}"
        );
    }
    assert!(roots.verified(graft!(plan), PRESERVE));
}

/// tests/test_plan_row_values.py::test_an_ordered_capturing_let_keeps_its_result_bounds_in_the_plan
///
/// Owner decision 2026-10-15 (D70.05): the let read by `scalar` ends in ORDER BY and LIMIT.
#[test]
fn test_an_ordered_capturing_let_keeps_its_result_bounds_in_the_plan() {
    let source = SCALAR_IN_CAPTURE_SOURCE.replace(
        "            key\n    let other:",
        "            key\n        order by:\n            id desc\n        limit 1\n    let other:",
    );
    let (roots, plan) = product("ordered_capture", &source);
    let [scalar, membership] = &plan.captures[..] else {
        panic!("two captures")
    };
    let kinds = |inner| -> Vec<_> {
        (plan.result_boundaries.iter())
            .filter(|b| Arc::ptr_eq(&b.definition, inner))
            .map(|b| b.kind.value())
            .collect()
    };
    assert_eq!(kinds(&scalar.inner), ["relation_ordering", "limit"]);
    assert!(kinds(&membership.inner).is_empty());
    let [limit] = &plan.result_limits[..] else {
        panic!("one limit")
    };
    assert_eq!(limit.value, Some(1));
    for mutation in ["limit_value", "limit_bound", "other_let"] {
        let candidate = match mutation {
            // The ORDER BY and LIMIT moved to the other capturing let.
            "other_let" => {
                let moved = (plan.result_boundaries.iter())
                    .map(|b| graft_arc!(b, definition = membership.inner.clone()))
                    .collect();
                graft!(plan, result_boundaries = moved)
            }
            "limit_value" => graft!(
                plan,
                result_limits = vec![graft_arc!(limit, value = Some(2))]
            ),
            _ => graft!(
                plan,
                result_limits = vec![graft_arc!(limit, row_count_upper_bound = 2)]
            ),
        };
        assert!(!roots.verified(candidate, PRESERVE), "{mutation}");
    }
    assert!(roots.verified(graft!(plan), PRESERVE));
}

/// tests/test_plan_row_values.py::test_lateral_capture_records_cannot_be_forged
///
/// Phase70 S12: the JOIN's right input reads the let LATERAL.
#[test]
fn test_lateral_capture_records_cannot_be_forged() {
    let source = CAPTURE_SOURCE.replace(
        "    where exists matched\n",
        "    let m = matched\n    cross join m\n",
    );
    let (roots, plan) = product("lateral_capture", &source);
    let [right, left] = &plan.captures[..] else {
        panic!("two captures")
    };
    let (lateral, first) = (&plan.joins[1], &plan.joins[0]);
    let input = |r: &Arc<_>| {
        (plan.join_inputs.iter())
            .find(|i| Arc::ptr_eq(&i.r#ref, r))
            .expect("input")
    };
    assert!(Arc::ptr_eq(&right.read, &lateral.inputs.1) && Arc::ptr_eq(&left.read, &right.read));
    assert!(Arc::ptr_eq(&right.block, &lateral.r#ref) && Arc::ptr_eq(&left.block, &right.block));
    let ports = &input(&lateral.inputs.0).ports;
    assert!(
        (right.ports.iter().chain(&left.ports)).all(|p| ports.iter().any(|q| Arc::ptr_eq(p, q)))
    );
    assert!(
        (ports.iter()).all(|q| (right.ports.iter().chain(&left.ports)).any(|p| Arc::ptr_eq(p, q)))
    );
    for mutation in [
        "deleted",
        "swapped_ports",
        "left_input_read",
        "other_join",
        "right_input_ports",
    ] {
        let captures = match mutation {
            "deleted" => vec![left.clone()],
            "swapped_ports" => vec![
                graft_arc!(right, ports = left.ports.clone()),
                graft_arc!(left, ports = right.ports.clone()),
            ],
            "left_input_read" => vec![
                graft_arc!(right, read = lateral.inputs.0.clone()),
                left.clone(),
            ],
            "other_join" => vec![graft_arc!(right, block = first.r#ref.clone()), left.clone()],
            _ => vec![
                graft_arc!(
                    right,
                    ports = input(&lateral.inputs.1)
                        .ports
                        .iter()
                        .take(2)
                        .cloned()
                        .collect()
                ),
                left.clone(),
            ],
        };
        assert!(
            !roots.verified(graft!(plan, captures = captures), PRESERVE),
            "{mutation}"
        );
    }
}

/// The select-expression fact a row site carries as its evidence.
fn select_evidence(
    site: &pietto_plan::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtce96421,
) -> Arc<ProjectModuleSelectExpressionFact> {
    use pietto_plan::_project::project_sql_plan_expressions::{
        ProjectSQLOrdinaryEvidence as O, ProjectSQLScalarEvidence as E,
    };
    use pietto_plan::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtce96421 as Site;
    match site {
        Site::ProjectSQLExpressionSite(s) => match &s.evidence {
            E::ProjectSQLOrdinaryEvidence(O::ProjectModuleSelectExpressionFact(fact)) => {
                fact.clone()
            }
            _ => panic!("not select-expression evidence"),
        },
        _ => panic!("not a row expression site"),
    }
}

/// Python's in-place forgery reached both halves: planning from the roots is unavailable and the
/// plan built before no longer verifies against them (`with_facts`: the roots carry the forged
/// copy, the plan the original). The copied fragment is a new object, so an unforged copy fails
/// planning later, at the historical cross edge (the control below): the forged roots' earlier
/// `Unavailable` comes from the forged facts.
fn assert_facts_refused(roots: &Roots, plan: &ProjectSQLPlan, forged: &Roots, at: &str) {
    let control = with_facts(roots, |facts| facts.clone());
    assert_py_err!(
        control.build(PRESERVE),
        ValueError,
        "Historical consumer requires one exact cross edge"
    );
    let built = forged
        .build(PRESERVE)
        .unwrap_or_else(|e| panic!("{at}: build raised {e:?}"));
    assert!(
        matches!(built, Plan::ProjectSQLPlanUnavailable(_)),
        "{at}: planned"
    );
    assert!(
        !forged.verified(graft!(plan), PRESERVE),
        "{at}: still verifies"
    );
    assert!(
        roots.verified(graft!(plan), PRESERVE),
        "{at}: the original roots changed"
    );
}

/// tests/test_plan_row_values.py::test_missing_or_foreign_contextual_evidence_cannot_remain_positive
///
/// Python set a field of the first projection's evidence (a select-expression fact the plan and
/// the roots share) in place; here the roots carry the forged copy (`with_facts`).
#[test]
fn test_missing_or_foreign_contextual_evidence_cannot_remain_positive() {
    let (roots, plan, foreign) = row_plans();
    let evidence = select_evidence(&plan.projections[0].site);
    let other = select_evidence(&foreign.projections[0].site);
    let replacements = [
        (
            "expression_value_types",
            graft_arc!(evidence, expression_value_types = Default::default()),
        ),
        (
            "expression_value_types",
            graft_arc!(
                evidence,
                expression_value_types = other.expression_value_types.clone()
            ),
        ),
        (
            "input_schema",
            graft_arc!(evidence, input_schema = other.input_schema.clone()),
        ),
        (
            "let_scope",
            graft_arc!(evidence, let_scope = other.let_scope.clone()),
        ),
    ];
    for (field, replacement) in replacements {
        let forged = with_facts(&roots, |facts| {
            let mut facts = facts.clone();
            facts.select_expressions = changed(&facts.select_expressions, &evidence, &replacement);
            facts
        });
        assert_facts_refused(&roots, &plan, &forged, field);
    }
}

/// tests/test_plan_row_values.py::test_contextual_admission_rejects_inconsistent_retained_evidence
///
/// Python set a field of the shared LET scope (or the first projection's select fact) in place;
/// here the roots carry the forged copy (`with_facts`).
#[test]
fn test_contextual_admission_rejects_inconsistent_retained_evidence() {
    let (roots, plan, foreign) = row_plans();
    let scope = row_site(&plan.expression_sites[0]).let_scope.clone();
    let other = row_site(&foreign.expression_sites[0]).let_scope.clone();
    for mutation in [
        "let_type_disagreement",
        "missing_reference",
        "wrong_input_state",
    ] {
        let forged = with_facts(&roots, |facts| {
            let mut facts = facts.clone();
            let mut forged_scope = (*scope).clone();
            match mutation {
                "let_type_disagreement" => {
                    // `replace(scope.value_types["a"])`: an equal value type, a new identity.
                    let a = Arc::new((*forged_scope.value_types["a"]).clone());
                    forged_scope.value_types.insert("a".into(), a);
                }
                "wrong_input_state" => forged_scope.input_state = other.input_state.clone(),
                _ => {
                    let semantic = &plan.projections[0].semantic;
                    let mut fact = (**semantic).clone();
                    fact.references = vec![];
                    facts.select_facts = changed(&facts.select_facts, semantic, &Arc::new(fact));
                    return facts;
                }
            }
            assert!(Arc::ptr_eq(
                facts.let_scope_facts.as_ref().expect("scope"),
                &scope
            ));
            facts.let_scope_facts = Some(Arc::new(forged_scope));
            facts
        });
        assert_facts_refused(&roots, &plan, &forged, mutation);
    }
}
