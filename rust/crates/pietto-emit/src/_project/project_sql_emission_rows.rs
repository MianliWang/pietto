//! Mirror of `pietto._project.project_sql_emission_rows` (`src/pietto/_project/project_sql_emission_rows.py`, 10251 lines; Pietto 191f0eed).
#![allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::new_without_default
)] // Python signatures kept (RS-6)
#![allow(
    clippy::should_implement_trait,
    clippy::wrong_self_convention,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)] // Python names kept (RS-6)

use crate::_project::project_sql_emission_contract::{get_member as object_get, retained_json};

/// py: `_project/project_sql_emission_rows.py:28`
pub const ARITHMETIC: &[&str] = &["+", "-", "*", "/", "%"];

/// py: `_project/project_sql_emission_rows.py:29`
pub const LOGICAL: &[&str] = &["and", "or"];

/// py: `_project/project_sql_emission_rows.py:30`
pub const COMPARISONS: &[(&str, &str)] = &[
    ("==", " = "),
    ("!=", " <> "),
    ("<", " < "),
    ("<=", " <= "),
    (">", " > "),
    (">=", " >= "),
    ("like", " LIKE "),
    ("not like", " NOT LIKE "),
];

/// py: `_project/project_sql_emission_rows.py:40`
pub const COMPARABLE: &[&str] = &["Int", "Text", "Decimal", "Timestamp", "Date", "Float"];

/// py: `_project/project_sql_emission_rows.py:42`
pub const TEMPORAL: &[&str] = &["Timestamp", "Date"];

// py: `_project/project_sql_emission_rows.py:49`
thread_local! {
    /// The `AS_MAIN` ContextVar: while set, emission derives as main does.
    pub static AS_MAIN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// py: `_project/project_sql_emission_rows.py:52`
/// `derive()`; when `refused` holds of it for a MySQL statement or a null-safe JOIN cell,
/// `derive()` once more as main (AS_MAIN), unless it already is. When main does not refuse it
/// and its plan holds an R01 Float membership (mysql_float_memberships), the first derivation
/// stands: that refusal. So does one that is `limited`, a limit of the contract, where main
/// refuses too: main's words would name a form that Pietto does emit.
pub fn as_main_if_refused<T>(
    ast: &Ast,
    request: &PreparedEmission,
    derive: impl Fn() -> T,
    refused: impl Fn(&T) -> bool,
    limited: impl Fn(&T) -> bool,
) -> T {
    let _frame = crate::frames::enter("as_main_if_refused");
    // Test seam: installed, the rule answers its own derivation (Python's
    // `lambda request, derive, refused: derive()`).
    #[cfg(feature = "forge-hooks")]
    if crate::_project::forge_hooks::hook::<fn()>("rows.as_main_if_refused").is_some() {
        return crate::frames::genexpr(&derive);
    }
    let result = crate::frames::genexpr(&derive);
    if AS_MAIN.get()
        || !refused(&result)
        || request.family != "mysql" && nullsafe_join_cell(ast, request, false).is_none()
    {
        return result;
    }
    // The ContextVar token: reset even when `derive` unwinds.
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            AS_MAIN.set(false);
        }
    }
    let main = {
        AS_MAIN.set(true);
        let _reset = Reset;
        crate::frames::genexpr(&derive)
    };
    let plan = request.plan().unwrap_or_else(|error| raise(error));
    let stands = if refused(&main) {
        limited(&result)
    } else {
        !mysql_float_memberships(&plan).is_empty()
    };
    if stands { result } else { main }
}

thread_local! {
    /// Only the recovery qualification pass uses the old expression
    /// profile. Diagnostic retries still check physical precision and types.
    pub(super) static RECOVERY_PROFILE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(super) fn extended_expressions(family: &str) -> bool {
    family == "postgres" || family == "mysql" && !RECOVERY_PROFILE.get()
}

/// py: `_project/project_sql_emission_rows.py:77`
pub const FINITE_FLOAT: &[(&str, &str)] = &[("kind", "finite_float"), ("format", "binary64")];

/// py: `_project/project_sql_emission_rows.py:79`
pub const DISTRIBUTION_FLOAT: &[(&str, &str)] = &[("kind", "float64")];

/// py: `_project/project_sql_emission_rows.py:82`
pub fn float_carrier(realization: &Realization, family: Option<&str>, distribution: bool) -> bool {
    let storages = match family {
        None => vec![
            dict(&[("kind", "pg_float8")]),
            dict(&[("kind", "my_double")]),
        ],
        Some(family) => vec![dict(&[(
            "kind",
            if family == "postgres" {
                "pg_float8"
            } else {
                "my_double"
            },
        )])],
    };
    let domains = if distribution {
        vec![dict(FINITE_FLOAT), dict(DISTRIBUTION_FLOAT)]
    } else {
        vec![dict(FINITE_FLOAT)]
    };
    realization.tag == "Float"
        && storages.contains(&realization.storage)
        && domains.contains(&realization.domain)
}

/// py: `_project/project_sql_emission_rows.py:105`
pub const MEMBERSHIP_TYPES: &[&str] = &[
    "Bool",
    "Int",
    "Float",
    "Decimal",
    "Text",
    "Timestamp",
    "UUID",
];

/// py: `_project/project_sql_emission_rows.py:106`
pub const INT_WIDTHS: &[(&str, i64)] = &[
    ("pg_int2", 16),
    ("pg_int4", 32),
    ("pg_int8", 64),
    ("my_smallint", 16),
    ("my_int", 32),
    ("my_bigint", 64),
    ("my_signed_int", 64),
];

/// py: `_project/project_sql_emission_rows.py:115`
pub const BOOL_RESULT: &[(&str, &str)] = &[("postgres", "pg_bool"), ("mysql", "my_signed_bool")];

/// py: `_project/project_sql_emission_rows.py:116`
/// `NULLABILITY[nullability]`.
pub fn nullability(
    value: pietto_semantic::semantic::model::EffectiveNullability,
) -> crate::py::BoolOrStr {
    use pietto_semantic::semantic::model::EffectiveNullability as N;
    match value {
        N::NonNull => crate::py::BoolOrStr::Bool(false),
        N::Nullable => crate::py::BoolOrStr::Bool(true),
        N::Unknown => crate::py::BoolOrStr::Str("unknown".to_owned()),
    }
}

/// py: `_project/project_sql_emission_rows.py:124`: moved down to `pietto-project-core` (the
/// completion port's value type; crate-dag 4.2), re-exported here.
pub use pietto_project_core::ports::Realization;

/// py: `_project/project_sql_emission_rows.py:142`
pub const INT_RANGE_OBLIGATION: &str = "int_range_representable";

/// py: `_project/project_sql_emission_rows.py:151`
pub const _MYSQL_CELL_PLAN_TABLES: &[&str] = &[
    "aggregate_projections",
    "aggregates",
    "aggregations",
    "all_exports",
    "blocks",
    "boundaries",
    "demands",
    "exports",
    "expression_sites",
    "expressions",
    "filters",
    "group_keys",
    "input_ports",
    "input_uses",
    "literal_sites",
    "operands",
    "origins",
    "projections",
    "result_exports",
    "result_ports",
    "source_ports",
    "sources",
    "stage_ports",
    "symbols",
];

/// py: `_project/project_sql_emission_rows.py:181`
pub const _MYSQL_SLOT_PLAN_TABLES: &[&str] = &["literal_slots", "bind_uses"];

/// py: `_project/project_sql_emission_rows.py:187`
pub const _MYSQL_CELL_AUTHORED: &[&str] = &[
    "span",
    "name",
    "from_clause",
    "where_clause",
    "group_by_clause",
    "select_items",
];

/// py: `_project/project_sql_emission_rows.py:192`
pub const MYSQL_SUM_STAGE_FUNCTIONS: &[&str] = &["sum", "filtered_sum", "count", "min"];

/// py: `_project/project_sql_emission_rows.py:194`
pub const MYSQL_SUM_CARRIERS: &[&[(&str, &str)]] =
    &[&[("kind", "my_bigint")], &[("kind", "my_int")]];

/// py: `_project/project_sql_emission_rows.py:197`
pub const MYSQL_SUM_KEY_KINDS: &[&str] = &["my_bigint", "my_int", "my_varchar"];

/// py: `_project/project_sql_emission_rows.py:198`
pub const MYSQL_SUM_BESIDE: &[(&str, &[&str])] = &[
    ("count_distinct", MYSQL_SUM_KEY_KINDS),
    ("max", &["my_bigint", "my_int"]),
    ("avg", &["my_bigint", "my_int"]),
];

/// py: `_project/project_sql_emission_rows.py:206`
pub const _MYSQL_CLAUSE_PLAN_TABLES: &[&str] = &[
    "distincts",
    "order_expressions",
    "order_items",
    "order_uses",
    "orders",
    "quotient_fields",
    "result_boundaries",
    "result_limits",
];

/// py: `_project/project_sql_emission_rows.py:218`
pub const _MYSQL_CLAUSE_AUTHORED: &[&str] = &[
    "satisfying_clause",
    "order_by_clause",
    "limit_clause",
    "distinct_clause",
];

/// py: `_project/project_sql_emission_rows.py:221`
pub const MYSQL_SUM_HAVING_KEY_KINDS: &[&str] = &["my_bigint", "my_int"];

/// py: `_project/project_sql_emission_rows.py:225`
pub const MYSQL_SUM_HAVING_PARAMETER_COMPARISONS: &[&str] = &[">", ">="];

/// py: `_project/project_sql_emission_rows.py:230`
pub const _MYSQL_UPSTREAM_CARRIERS: &[(&str, &str)] = &[
    ("sum", "my_signed_int"),
    ("count", "my_bigint"),
    ("count_distinct", "my_bigint"),
    ("avg", "my_double"),
];

/// py: `_project/project_sql_emission_rows.py:238`
pub fn mysql_checked_operands(values: &[std::sync::Arc<Realization>]) -> bool {
    !values.is_empty()
        && values.iter().all(|value| {
            value.tag == "Int"
                && dict_eq(&value.storage, &dict(&[("kind", "my_bigint")]))
                && value.nullable_true()
                && !value.binding
        })
}

/// py: `_project/project_sql_emission_rows.py:251`
pub fn mysql_sum_operand(value: &Realization) -> bool {
    mysql_s03_operand(value)
}

/// py: `_project/project_sql_emission_rows.py:263`
pub fn mysql_s03_operand(value: &Realization) -> bool {
    value.tag == "Int"
        && (MYSQL_SUM_CARRIERS
            .iter()
            .any(|carrier| value.storage == dict(carrier))
            || value.storage == dict(&[("kind", "my_signed_int")]))
        && !value.binding
}

use crate::_project::project_sql_emission_contract::{BoundSource, PreparedEmission};
use pietto_ast::ast_nodes::{
    Ast, Expr, FromClause, Id, JoinClause, LiteralValue, Node, NodeId, QueryLetDeclaration, Span,
};
use pietto_plan::_project::project_sql_emission_parameters::Uses;
use pietto_plan::_project::project_sql_plan::{
    ProjectSQLBoundaryReason, ProjectSQLCapture, ProjectSQLExpressionBlockUse, ProjectSQLPlan,
    ProjectSQLPlanRef, ProjectSQLPlanRefKind, ProjectSQLSelectBlock, ProjectSQLSourceBinding,
};
use pietto_plan::_project::project_sql_plan_aggregation::{
    ProjectSQLAggregate, ProjectSQLAggregation, ProjectSQLGroupKey,
};
use pietto_plan::_project::project_sql_plan_expressions::{
    ProjectSQLExpression as PlanExpr, ProjectSQLExpressionRole as Role, ProjectSQLSite,
    ProjectSQLStageKind as Stage, ProjectSQLStagePort,
};
use pietto_project_core::_project::module_carrier::ProjectLogicalModule;
use pietto_project_core::_project::module_catalog::{
    ProjectDeclarationOccurrence, authored_definitions,
};

/// The realized input columns of a stage, by the port they realize (`available`).
pub type StageColumns = indexmap::IndexMap<PlanRef, std::sync::Arc<StageColumn>>;

/// `columns.get(port)` for a plan port.
fn column_at<'a>(
    columns: &'a StageColumns,
    port: &std::sync::Arc<ProjectSQLPlanRef>,
) -> Option<&'a std::sync::Arc<StageColumn>> {
    columns.get(&PlanRef::Project(port.clone()))
}

/// py: `_project/project_sql_emission_rows.py:275`
/// A cell's query, from the plan and its authored `query` or `table` (MC G1-G6; see the Python
/// docstring). No query is one while emission derives as main (AS_MAIN).
pub fn mysql_checked_query(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    aggregate: bool,
    slots: bool,
    lets: bool,
    clauses: bool,
    organized: bool,
    parameters: bool,
    joins: bool,
) -> bool {
    use pietto_plan::py::ProjectSQLBoundaryOrProjectSQLJoinTail as Boundary;
    let middle: &[Stage] = if aggregate { &[Stage::Aggregate] } else { &[] };
    // MC G6: JOIN rows take no G3 clause, G4 organization or G5 placeholder.
    let joined = joins && !plan.joins.is_empty();
    let (slots, clauses, organized, parameters) = if joined {
        (false, false, false, false)
    } else {
        (slots, clauses, organized, parameters)
    };
    let levels = if AS_MAIN.get() || plan.blocks.len() > plan.let_values.len() + 7 {
        None
    } else {
        _mysql_levels(plan)
    };
    let selected = &plan.scope.selected_owner;
    let modules = &plan.scope.completed.semantic_result.modules;
    let module = &modules[selected.module_position as usize];
    if joined
        && (levels.is_none()
            || !mysql_join_law(
                ast,
                plan,
                authored_definitions(ast, module)[selected.declaration_position as usize],
                module,
            ))
    {
        return false;
    }
    let Some(levels) = levels else {
        return false;
    };
    // One definition's blocks and authored body: the selected query's last, an upstream's
    // (MC G4) first.
    let level = |position: usize,
                 blocks: &[&std::sync::Arc<ProjectSQLSelectBlock>],
                 owner: &ProjectDeclarationOccurrence|
     -> bool {
        let upstream = position + 1 < levels.len();
        let inners: Vec<Vec<Stage>> = if upstream {
            vec![vec![], vec![Stage::Aggregate]]
        } else if clauses {
            vec![middle.to_vec(), [middle, &[Stage::Satisfying][..]].concat()]
        } else {
            vec![middle.to_vec()]
        };
        let refs: std::collections::HashSet<At> =
            blocks.iter().map(|block| _at(&block.r#ref)).collect();
        let named = if lets {
            plan.let_values
                .iter()
                .filter(|value| refs.contains(&_at(let_block(&value.site))))
                .count()
        } else {
            0
        };
        let reason = if position > 0 {
            ProjectSQLBoundaryReason::NamedInput
        } else {
            ProjectSQLBoundaryReason::SourceInput
        };
        let owner_module = &modules[owner.module_position as usize];
        let authored = authored_definitions(ast, owner_module)[owner.declaration_position as usize];
        let kinds: Vec<Stage> = blocks.iter().map(|block| block.kind).collect();
        let shaped = inners.iter().any(|inner| {
            let lets = vec![Stage::Let; named];
            kinds == [&lets[..], inner.as_slice(), &[Stage::Projection]].concat()
                || kinds
                    == [
                        &lets[..],
                        &[Stage::Where],
                        inner.as_slice(),
                        &[Stage::Projection],
                    ]
                    .concat()
        });
        // D77.24: the project folds a relation alias into the plan's FROM and drops an unread
        // alias or window, so only the authored body still shows them.
        let closed = match authored_body(ast, authored) {
            None => true,
            Some(body) => body.set.iter().any(|name| {
                !_MYSQL_CELL_AUTHORED.contains(name)
                    && !(clauses && !upstream && _MYSQL_CLAUSE_AUTHORED.contains(name))
                    && !(parameters && !upstream && *name == "parameters")
                    && !(organized && *name == "named_windows")
                    // MC G6: each JOIN's binding `let x = S` is a naming declaration beside the
                    // value `let`s.
                    && !(joined && *name == "join_clauses")
                    && !(lets
                        && *name == "naming_declarations"
                        && if organized {
                            _mysql_aliases(ast, plan, &body, &refs)
                        } else {
                            body.naming_declarations.len() == named + body.join_clauses.len()
                        })
            }),
        };
        !(upstream && owner.block_local()
            || !shaped
            || blocks.iter().any(|block| {
                if joined {
                    // MC G6: every block reads the JOIN chain's one tail.
                    !matches!(&block.boundary, Boundary::ProjectSQLJoinTail(tail) if std::sync::Arc::ptr_eq(tail, &plan.join_tails[0]))
                } else {
                    match &block.boundary {
                        Boundary::ProjectSQLBoundary(boundary) => {
                            boundary.reason != reason
                                || position > 0 && !_same(&boundary.r#use.producer, levels[0].0)
                        }
                        Boundary::ProjectSQLJoinTail(_) => true,
                    }
                }
            })
            || closed)
    };
    let last = levels
        .last()
        .expect("_mysql_levels keeps one level at least");
    !(levels.len() > if organized { 2 } else { 1 }
        || !std::sync::Arc::ptr_eq(&last.1, selected)
        || plan_tables(plan).iter().any(|(name, held)| {
            *held
                && !_MYSQL_CELL_PLAN_TABLES.contains(name)
                && !(slots && _MYSQL_SLOT_PLAN_TABLES.contains(name))
                && !(parameters && *name == "parameters")
                && !(lets && *name == "let_values")
                && !(clauses && _MYSQL_CLAUSE_PLAN_TABLES.contains(name))
                && !(joined && _MYSQL_JOIN_PLAN_TABLES.contains(name))
        })
        // A source imported, under its own name or another, reads as the same records as one
        // declared here.
        || !organized
            && plan
                .sources
                .iter()
                .any(|binding| !std::sync::Arc::ptr_eq(&binding.module, module))
        || !levels
            .iter()
            .enumerate()
            .all(|(position, (_, owner, blocks))| level(position, blocks, owner)))
}

/// `plan.__dataclass_fields__` whose value is a tuple, as (name, non-empty), in field order.
pub fn plan_tables(plan: &ProjectSQLPlan) -> [(&'static str, bool); 60] {
    macro_rules! tables {
        ($($name:ident),*) => { [$((stringify!($name), !plan.$name.is_empty())),*] };
    }
    tables!(
        parameters,
        literal_sites,
        literal_slots,
        bind_uses,
        sources,
        blocks,
        input_uses,
        source_ports,
        input_ports,
        all_exports,
        exports,
        projections,
        boundaries,
        expression_block_uses,
        captures,
        symbols,
        origins,
        demands,
        expression_sites,
        expressions,
        operands,
        stage_ports,
        let_values,
        filters,
        joins,
        join_inputs,
        join_ports,
        relationship_matches,
        join_tails,
        single_matches,
        single_match_proofs,
        aggregations,
        group_keys,
        aggregates,
        aggregate_projections,
        aggregate_risks,
        windows,
        window_uses,
        window_arguments,
        window_policies,
        window_projections,
        result_boundaries,
        result_ports,
        distincts,
        quotient_fields,
        orders,
        order_items,
        order_expressions,
        order_uses,
        hidden_order_requirements,
        result_limits,
        result_exports,
        set_bodies,
        set_operands,
        set_inputs,
        set_columns,
        values_bodies,
        values_columns,
        collects,
        unnests
    )
}

/// The fields of an authored `query` or `table` the MySQL cell laws read.
pub struct AuthoredBody<'a> {
    pub from_clause: &'a FromClause,
    pub naming_declarations: &'a [Id<QueryLetDeclaration>],
    pub join_clauses: &'a [Id<JoinClause>],
    /// Its set fields (`getattr(authored, name) not in (None, ())`) but `span`, `name` and
    /// `from_clause`, which are always set and which every law excuses.
    pub set: Vec<&'static str>,
}

/// An authored `QueryDef` or `TableDef`; None for another definition, each of which sets a
/// field that no law excuses (`kind`, `body`, `connector`, ...).
pub fn authored_body(ast: &Ast, authored: NodeId) -> Option<AuthoredBody<'_>> {
    macro_rules! body {
        ($d:expr $(, $extra:expr)*) => {{
            let d = $d;
            let fields = [
                ("where_clause", d.where_clause.is_some()),
                ("group_by_clause", d.group_by_clause.is_some()),
                ("select_items", !d.select_items.is_empty()),
                ("order_by_clause", d.order_by_clause.is_some()),
                ("limit_clause", d.limit_clause.is_some()),
                ("satisfying_clause", d.satisfying_clause.is_some()),
                ("qualify_clause", d.qualify_clause.is_some()),
                ("let_clause", d.let_clause.is_some()),
                ("named_windows", !d.named_windows.is_empty()),
                ("join_clauses", !d.join_clauses.is_empty()),
                ("distinct_clause", d.distinct_clause.is_some()),
                ("naming_declarations", !d.naming_declarations.is_empty()),
                ("join_filters", !d.join_filters.is_empty()),
                $($extra,)*
            ];
            AuthoredBody {
                from_clause: ast.get(d.from_clause),
                naming_declarations: &d.naming_declarations,
                join_clauses: &d.join_clauses,
                set: fields.into_iter().filter(|(_, set)| *set).map(|(name, _)| name).collect(),
            }
        }};
    }
    match ast.node(authored) {
        Node::QueryDef(d) => Some(body!(d, ("parameters", !d.parameters.is_empty()))),
        Node::TableDef(d) => Some(body!(d)),
        _ => None,
    }
}

/// py: `_project/project_sql_emission_rows.py:510`
pub const _MYSQL_JOIN_PLAN_TABLES: &[&str] = &[
    "aggregate_risks",
    "join_inputs",
    "join_ports",
    "join_tails",
    "joins",
];

/// py: `_project/project_sql_emission_rows.py:513`
pub const MYSQL_JOIN_KINDS: &[&str] = &["inner", "left", "right"];

/// `value.site.block` of a let value.
fn let_block(
    site: &pietto_plan::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSite,
) -> &std::sync::Arc<ProjectSQLPlanRef> {
    use pietto_plan::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSite as S;
    match site {
        S::ProjectSQLExpressionSite(site) => &site.block,
        S::ProjectSQLJoinedSite(site) => &site.block,
    }
}

/// `item.site.role` of a plan filter.
fn filter_role(
    filter: &pietto_plan::_project::project_sql_plan_expressions::ProjectSQLFilter,
) -> Role {
    use pietto_plan::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtceee0e2 as S;
    match &filter.site {
        S::ProjectSQLExpressionSite(site) => site.role,
        S::ProjectSQLJoinedSite(site) => site.role,
        S::ProjectSQLAggregateSite(site) => site.role,
        S::ProjectSQLQualifySite(site) => site.role,
    }
}

/// `_at(ref)`: a plan reference's identity, its kind and position.
pub type At = (ProjectSQLPlanRefKind, i64);

/// py: `_project/project_sql_emission_rows.py:450`
pub fn _at(r#ref: &ProjectSQLPlanRef) -> At {
    (r#ref.kind, r#ref.position)
}

/// `_at` of a realized column's port: a compiled reference (compiled replay's) has no plan
/// identity here, as no plan-reading law meets one.
fn port_at(port: &PlanRef) -> Option<At> {
    port.project().map(|r| _at(r))
}

/// py: `_project/project_sql_emission_rows.py:456`
pub fn _same(left: &ProjectSQLPlanRef, right: &ProjectSQLPlanRef) -> bool {
    _at(left) == _at(right)
}

/// The `forge-hooks` spy type of `mysql_sum_query` (its arguments).
#[cfg(feature = "forge-hooks")]
pub type MysqlSumQuery = fn(
    &Ast,
    &ProjectSQLPlan,
    &ProjectSQLAggregation,
    &[Option<std::sync::Arc<StageColumn>>],
    &StageColumns,
);

/// One of `_mysql_levels`: (definition, its declaration, blocks).
pub type Level<'a> = (
    &'a std::sync::Arc<ProjectSQLPlanRef>,
    std::sync::Arc<ProjectDeclarationOccurrence>,
    Vec<&'a std::sync::Arc<ProjectSQLSelectBlock>>,
);

/// py: `_project/project_sql_emission_rows.py:462`
/// MC G4, item 5: the plan's blocks by the definition that holds them, in plan order; None
/// when a definition's blocks are not contiguous. Linear in the blocks.
pub fn _mysql_levels(plan: &ProjectSQLPlan) -> Option<Vec<Level<'_>>> {
    let owners: std::collections::HashMap<At, std::sync::Arc<ProjectDeclarationOccurrence>> = plan
        .bindings
        .definitions
        .iter()
        .map(|item| (_at(&item.r#ref), item.entry.owner()))
        .collect();
    let mut levels: Vec<(_, Option<_>, Vec<_>)> = Vec::new();
    for block in &plan.blocks {
        if levels
            .last()
            .is_none_or(|last: &(&std::sync::Arc<ProjectSQLPlanRef>, _, _)| {
                !_same(last.0, &block.definition)
            })
        {
            if levels.iter().any(|item| _same(item.0, &block.definition)) {
                return None;
            }
            levels.push((
                &block.definition,
                owners.get(&_at(&block.definition)).cloned(),
                Vec::new(),
            ));
        }
        levels.last_mut().expect("pushed").2.push(block);
    }
    if levels.is_empty() || levels.iter().any(|(_, owner, _)| owner.is_none()) {
        return None;
    }
    Some(
        levels
            .into_iter()
            .map(|(definition, owner, blocks)| (definition, owner.expect("checked"), blocks))
            .collect(),
    )
}

/// py: `_project/project_sql_emission_rows.py:480`
/// MC G4, item 1: each naming declaration that no value `let` of the definition's blocks
/// (`refs`) names is a relation alias of the relation FROM reads; no alias names another one.
pub fn _mysql_aliases(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    authored: &AuthoredBody<'_>,
    refs: &std::collections::HashSet<At>,
) -> bool {
    use pietto_plan::py::ProjectRowFieldOrLetBindingEtc4210bf as Key;
    let ports: std::collections::HashMap<
        &std::sync::Arc<ProjectSQLPlanRef>,
        &std::sync::Arc<ProjectSQLStagePort>,
    > = plan
        .stage_ports
        .iter()
        .map(|port| (&port.r#ref, port))
        .collect();
    // `getattr(port.key, "name", None)`: a let port's key is its `LetBinding`.
    let values: std::collections::HashSet<Option<&str>> = plan
        .let_values
        .iter()
        .filter(|value| refs.contains(&_at(let_block(&value.site))))
        .map(|value| match ports.get(&value.port).map(|port| &port.key) {
            Some(&Key::LetBinding(id)) => Some(ast.get(id).name.as_str()),
            Some(Key::ProjectRowField(field)) => Some(field.name.as_str()),
            _ => None,
        })
        .collect();
    let mut aliases: indexmap::IndexMap<&str, Expr> = indexmap::IndexMap::new();
    for item in authored.naming_declarations {
        let item = ast.get(*item);
        if !values.contains(&Some(item.name.as_str())) {
            aliases.insert(item.name.as_str(), item.expression);
        }
    }
    let read = authored.from_clause.source_name.as_str();
    let base = match aliases.get(read) {
        Some(Expr::NameExpr(name)) => ast.get(*name).name.as_str(),
        _ => read,
    };
    authored.naming_declarations.len() - aliases.len() == values.len()
        && !aliases.contains_key(base)
        && aliases
            .values()
            .all(|value| matches!(value, Expr::NameExpr(name) if ast.get(*name).name == base))
}

/// `site.occurrence.expression` of a plan expression's site.
fn occurrence_expression(
    ast: &Ast,
    occurrence: &pietto_plan::py::LetBindingOrWhereClauseOrSelectItem,
) -> Expr {
    use pietto_plan::py::LetBindingOrWhereClauseOrSelectItem as O;
    match *occurrence {
        O::LetBinding(id) => ast.get(id).expression,
        O::WhereClause(id) => ast.get(id).expression,
        O::SelectItem(id) => ast.get(id).expression,
    }
}

/// The AST node of a name read (`expression.expression` of a reference).
fn name_node(expression: &pietto_plan::py::NameExprOrDottedNameExpr) -> Expr {
    use pietto_plan::py::NameExprOrDottedNameExpr as N;
    match *expression {
        N::NameExpr(id) => Expr::NameExpr(id),
        N::DottedNameExpr(id) => Expr::DottedNameExpr(id),
    }
}

/// The port a read of a stage port as written reads: of one input or (MC G6) of a JOIN's
/// (`type(expression) in _MYSQL_READS`).
pub fn _mysql_reads(expression: &PlanExpr) -> Option<&std::sync::Arc<ProjectSQLPlanRef>> {
    match expression {
        PlanExpr::ProjectSQLReference(e) => Some(&e.port),
        PlanExpr::ProjectSQLJoinedReference(e) => Some(&e.port),
        _ => None,
    }
}

/// py: `_project/project_sql_emission_rows.py:518`
/// MC G6: the selected `query` or `table` reads a source of its own module, then one or more
/// JOINs in source order under the laws of the Python docstring. Linear in the JOINs and their
/// `on` operations.
pub fn mysql_join_law(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    authored: NodeId,
    module: &ProjectLogicalModule,
) -> bool {
    use crate::_project::project_sql_emission_joins::{EXPECTED_ROWS, joined_definitions};
    let Some(authored) = authored_body(ast, authored) else {
        return false;
    };
    let sources: std::collections::HashSet<&str> = authored_definitions(ast, module)
        .into_iter()
        .filter_map(|definition| match ast.node(definition) {
            Node::SourceDef(source) => Some(source.name.as_str()),
            _ => None,
        })
        .collect();
    let lets: std::collections::HashMap<&str, &QueryLetDeclaration> = authored
        .naming_declarations
        .iter()
        .map(|id| {
            let item = ast.get(*id);
            (item.name.as_str(), item)
        })
        .collect();
    let clauses: Vec<&JoinClause> = authored
        .join_clauses
        .iter()
        .map(|id| ast.get(*id))
        .collect();
    if authored.from_clause.binding_name.is_some()
        || !sources.contains(authored.from_clause.source_name.as_str())
        || plan.bindings.definitions.len() != plan.sources.len() + 1
        || plan.join_tails.len() != 1
        || clauses.iter().any(|clause| {
            !MYSQL_JOIN_KINDS.contains(&clause.kind.value())
                || !clause.uses_named_input
                || clause.asof
                || !clause.traversal_steps.is_empty()
                || clause.source_binding_name.is_some()
                || clause.target_relation_name != clause.target_binding_name
                || !matches!(
                    lets.get(clause.target_binding_name.as_str()).map(|item| item.expression),
                    Some(Expr::NameExpr(name)) if sources.contains(ast.get(name).name.as_str())
                )
        })
    {
        return false;
    }
    let grouped = joined_definitions(plan);
    let joins = match grouped.values().next() {
        Some(joins) if grouped.len() == 1 => joins.as_slice(),
        _ => &[],
    };
    if joins.is_empty()
        || joins.len() != clauses.len()
        || !std::sync::Arc::ptr_eq(&plan.join_tails[0].join, &joins[joins.len() - 1].r#ref)
    {
        return false;
    }
    let inputs: std::collections::HashMap<&std::sync::Arc<ProjectSQLPlanRef>, _> = plan
        .join_inputs
        .iter()
        .map(|item| (&item.r#ref, item))
        .collect();
    let ports: std::collections::HashMap<&std::sync::Arc<ProjectSQLPlanRef>, _> = plan
        .join_ports
        .iter()
        .map(|port| (&port.r#ref, port))
        .collect();
    let written = _mysql_number_token(plan);
    let same =
        |left: Option<&std::sync::Arc<ProjectSQLPlanRef>>,
         right: Option<&std::sync::Arc<ProjectSQLPlanRef>>| match (left, right) {
            (None, None) => true,
            (Some(left), Some(right)) => std::sync::Arc::ptr_eq(left, right),
            _ => false,
        };
    for (index, join) in joins.iter().enumerate() {
        let pair: Vec<_> = [&join.inputs.0, &join.inputs.1]
            .into_iter()
            .filter_map(|r| inputs.get(r))
            .collect();
        if !MYSQL_JOIN_KINDS.contains(&join.kind.value())
            || join.rows != EXPECTED_ROWS(join.kind)
            || !join.equalities.is_empty()
            || join.on.is_none()
            || pair.len() != 2
            || (pair[0].ordinal, pair[1].ordinal) != (0, 1)
            || !same(
                pair[0].predecessor.as_ref(),
                (index > 0).then(|| &joins[index - 1].r#ref),
            )
            || pair[0].producer.is_none() != (index > 0)
            || pair[1].producer.is_none()
            || pair[1].predecessor.is_some()
        {
            return false;
        }
        // (side, nullable) of an Int field read of one input as written, side 1 the joined
        // input; or None.
        let read = |reference: &std::sync::Arc<ProjectSQLPlanRef>| -> Option<(usize, Option<crate::py::BoolOrStr>)> {
            let expression = _planned(plan, reference)?;
            let PlanExpr::ProjectSQLMatchReference(matched) = expression else {
                return None;
            };
            let input = ports.get(&matched.port)?.input.as_ref()?;
            let side = if std::sync::Arc::ptr_eq(input, &join.inputs.0) {
                0
            } else if std::sync::Arc::ptr_eq(input, &join.inputs.1) {
                1
            } else {
                return None;
            };
            if !ast.inlined_arguments(name_node(&matched.expression)).is_empty()
                || value_tag(expression).as_deref() != Some("Int")
            {
                return None;
            }
            Some((side, value_nullable(expression)))
        };
        let on = join.on.as_ref().expect("checked");
        let (mut linked, mut pending) = (false, vec![on]);
        while let Some(reference) = pending.pop() {
            let expression = _planned(plan, reference);
            if let Some(PlanExpr::ProjectSQLBinary(binary)) = expression
                && ast.get(binary.expression).operator == "and"
            {
                pending.push(&binary.left);
                pending.push(&binary.right);
                continue;
            }
            let Some(PlanExpr::ProjectSQLComparison(comparison)) = expression else {
                return false;
            };
            let operator = ast.get(comparison.expression).operator.as_str();
            let (left, right) = (read(&comparison.left), read(&comparison.right));
            let literal = _planned(plan, &comparison.right);
            if operator == "=="
                && let (Some(left), Some(right)) = (&left, &right)
                && (left.0, right.0) != (0, 0)
                && (left.0, right.0) != (1, 1)
            {
                linked = true;
            } else if !((operator == ">" || operator == ">=")
                && join.kind.value() != "right"
                && matches!(&left, Some((1, Some(crate::py::BoolOrStr::Bool(false)))))
                && matches!(literal, Some(literal @ PlanExpr::ProjectSQLLiteral(l))
                    if value_tag(literal).as_deref() == Some("Int")
                        && unsigned_literal(&ast.get(l.expression).value)
                        && ast.inlined_arguments(Expr::LiteralExpr(l.expression)).is_empty()
                        && written(&ast.get(l.expression).span)))
            {
                return false;
            }
        }
        if !linked {
            return false;
        }
    }
    true
}

/// py: `_project/project_sql_emission_rows.py:647`
/// A source field column, read directly or carried by the query's own stages, never a
/// literal, aggregate or window result.
pub fn mysql_field_column(column: &StageColumn) -> bool {
    let _frame = crate::frames::enter("mysql_field_column");
    column.field.is_some()
        && column.source_port.is_some()
        && column.literal.is_none()
        && column.aggregate.is_none()
        && column.window.is_none()
}

/// py: `_project/project_sql_emission_rows.py:662`
pub fn mysql_field(value: &RowValue) -> bool {
    let _frame = crate::frames::enter("mysql_field");
    matches!(value, RowValue::SQLStageReference(r) if mysql_field_column(&r.column))
}

/// py: `_project/project_sql_emission_rows.py:668`
/// S01: a MySQL Int sign, arithmetic or `abs` is in its cell when it is the whole value of a
/// SELECT item of the emitted query, its operands source fields, the query
/// mysql_checked_query's.
pub fn mysql_checked_cell(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    expression: &PlanExpr,
    values: &[RowValue],
) -> bool {
    let _frame = crate::frames::enter("mysql_checked_cell");
    #[cfg(feature = "forge-hooks")]
    if let Some(spy) = crate::_project::forge_hooks::hook::<
        fn(&Ast, &ProjectSQLPlan, &PlanExpr, &[RowValue]),
    >("rows.mysql_checked_cell")
    {
        spy(ast, plan, expression, values);
    }
    let ProjectSQLSite::ProjectSQLExpressionSite(site) = expression.site() else {
        return false;
    };
    let occurrence = occurrence_expression(ast, &site.occurrence);
    site.role == Role::Select
        && occurrence.raw() == expression.node()
        && !values.is_empty()
        && crate::frames::genexpr(|| values.iter().all(mysql_field))
        && mysql_checked_query(ast, plan, false, false, false, false, false, false, false)
}

/// py: `_project/project_sql_emission_rows.py:684`
/// MC G4, item 5: a mysql_field_column, or a key or aggregate result of an upstream's
/// aggregation read through it.
pub fn mysql_carried_column(column: &StageColumn) -> bool {
    mysql_field_column(column)
        || column.literal.is_none()
            && column.window.is_none()
            && column
                .aggregate
                .as_ref()
                .is_some_and(|a| a.kind == "group_key" || a.kind == "aggregate_result")
}

/// py: `_project/project_sql_emission_rows.py:698`
/// G4's witnessed two-level reads of an upstream extreme or average (`storage` the read
/// column's storage, whose `kind` is compared).
pub fn _mysql_upstream_read(function: Option<&str>, origin: Option<&str>, storage: &Dict) -> bool {
    if matches!(origin, Some("min" | "max")) {
        return !matches!(function, Some("count" | "count_distinct"))
            && (function != Some("min") || kind_is(storage, "my_bigint"));
    }
    origin != Some("avg") || !matches!(function, Some("min" | "count"))
}

/// The realized column that an aggregate's one argument reads (a read as written, MC G6
/// included), or None.
fn argument_column<'a>(
    plan: &ProjectSQLPlan,
    columns: &'a StageColumns,
    value: &ProjectSQLAggregate,
) -> Option<&'a std::sync::Arc<StageColumn>> {
    let [argument] = value.arguments.as_slice() else {
        return None;
    };
    column_at(columns, _mysql_reads(_planned(plan, argument)?)?)
}

/// py: `_project/project_sql_emission_rows.py:707`
/// S02: an aggregation that can hold a MySQL sum(Int) cell, asked once per aggregation
/// `stage` (S02, MC G1-G7; see the Python docstring). `keys` are the stage's key columns
/// (`available.get(key.input)`), `columns` its realized inputs.
pub fn mysql_sum_query(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    stage: &ProjectSQLAggregation,
    keys: &[Option<std::sync::Arc<StageColumn>>],
    columns: &StageColumns,
) -> bool {
    use crate::_project::project_sql_emission_aggregation::function_name;
    use pietto_plan::py::ProjectRowFieldOrLetBindingEtc4210bf as Key;
    let name = |value: &ProjectSQLAggregate| function_name(ast, &value.source);
    #[cfg(feature = "forge-hooks")]
    if let Some(spy) = crate::_project::forge_hooks::hook::<MysqlSumQuery>("rows.mysql_sum_query") {
        spy(ast, plan, stage, keys, columns);
    }
    if !mysql_checked_query(ast, plan, true, true, true, true, true, true, true) {
        return false;
    }
    // MC G7: a statement with a conditional sum takes none of G3's clauses, G4's organization,
    // G5's placeholders or G6's JOINs.
    if plan
        .aggregates
        .iter()
        .any(|value| name(value).as_deref() == Some("filtered_sum"))
        && !mysql_checked_query(ast, plan, true, false, true, false, false, false, false)
    {
        return false;
    }
    let levels = _mysql_levels(plan).expect("mysql_checked_query found the levels");
    if !mysql_sum_placeholders(plan, &levels) {
        return false;
    }
    let Some(position) = levels
        .iter()
        .position(|(definition, _, _)| _same(definition, &stage.definition))
    else {
        return false;
    };
    let refs: Vec<std::collections::HashSet<At>> = levels
        .iter()
        .map(|(_, _, blocks)| blocks.iter().map(|block| _at(&block.r#ref)).collect())
        .collect();
    let aggregations: Vec<Option<&std::sync::Arc<ProjectSQLAggregation>>> = refs
        .iter()
        .map(|mine| {
            plan.aggregations
                .iter()
                .find(|item| mine.contains(&_at(&item.block)))
        })
        .collect();
    let has_sum = |aggregation: Option<&ProjectSQLAggregation>| {
        aggregation.is_some_and(|aggregation| {
            plan.aggregates.iter().any(|value| {
                _same(&value.aggregation, &aggregation.r#ref)
                    && name(value).as_deref() == Some("sum")
            })
        })
    };
    let beside = |value: &ProjectSQLAggregate| {
        let function = name(value);
        let kinds = MYSQL_SUM_BESIDE
            .iter()
            .find(|(f, _)| *f == function.as_deref().unwrap_or(""))
            .map_or(&[][..], |(_, kinds)| *kinds);
        argument_column(plan, columns, value).is_some_and(|column| {
            mysql_carried_column(column)
                && !column.realization().binding
                && kinds
                    .iter()
                    .any(|kind| kind_is(&column.realization().storage, kind))
        })
    };
    let own: Vec<&std::sync::Arc<ProjectSQLAggregate>> = plan
        .aggregates
        .iter()
        .filter(|value| _same(&value.aggregation, &stage.r#ref))
        .collect();
    let stage_function = |value: &ProjectSQLAggregate| {
        name(value).is_some_and(|f| MYSQL_SUM_STAGE_FUNCTIONS.contains(&f.as_str()))
    };
    let s02 = || {
        keys.len() <= 1
            && keys.iter().all(|key| {
                key.as_ref().is_some_and(|key| {
                    mysql_carried_column(key)
                        && key.realization().tag == "Int"
                        && matches!(
                            key.realization().nullable,
                            crate::py::BoolOrStr::Bool(false)
                        )
                })
            })
            && own.iter().all(|value| stage_function(value))
    };
    let g2 = || {
        keys.iter().all(|key| {
            key.as_ref().is_some_and(|key| {
                mysql_carried_column(key)
                    && !key.realization().binding
                    && MYSQL_SUM_KEY_KINDS
                        .iter()
                        .any(|kind| kind_is(&key.realization().storage, kind))
            })
        }) && own
            .iter()
            .all(|value| stage_function(value) || beside(value))
    };
    // MC G4, item 5, at this stage of a two-level query.
    let upstream = || {
        if levels.len() == 1 {
            return true;
        }
        if position == 0 {
            return !keys.is_empty()
                && has_sum(Some(stage))
                && has_sum(aggregations[1].map(|a| &**a));
        }
        let ports: std::collections::HashMap<
            &std::sync::Arc<ProjectSQLPlanRef>,
            &std::sync::Arc<ProjectSQLStagePort>,
        > = plan
            .stage_ports
            .iter()
            .map(|port| (&port.r#ref, port))
            .collect();
        if !columns.iter().all(|(port, column)| {
            mysql_carried_column(column)
                || matches!(
                    port.project()
                        .and_then(|port| ports.get(port))
                        .map(|port| &port.key),
                    Some(Key::LetBinding(_))
                )
        }) {
            return false;
        }
        let Some(upper) = aggregations[0] else {
            return true;
        };
        if own.iter().any(|value| {
            argument_column(plan, columns, value).is_some_and(|operand| {
                !_mysql_upstream_read(
                    name(value).as_deref(),
                    operand
                        .aggregate
                        .as_ref()
                        .and_then(|a| a.function.as_deref()),
                    &operand.realization().storage,
                )
            })
        }) {
            return false;
        }
        let expressions: std::collections::HashMap<At, &PlanExpr> = plan
            .expressions
            .iter()
            .map(|item| (_at(item.r#ref()), item))
            .collect();
        let carries: std::collections::HashMap<At, &std::sync::Arc<ProjectSQLPlanRef>> = plan
            .stage_ports
            .iter()
            .map(|port| (_at(&port.r#ref), &port.source))
            .collect();
        // The query's first port that `port` carries, down its `let` blocks (each block
        // carries a port at most twice).
        let first = |mut port: Option<At>| -> Option<At> {
            for _ in 0..2 * levels[1].2.len() {
                let source = port.and_then(|p| carries.get(&p)).map(|s| _at(s));
                if !source.is_some_and(|s| carries.contains_key(&s)) {
                    break;
                }
                port = source;
            }
            port
        };
        let references = own.iter().flat_map(|value| value.arguments.iter()).chain(
            plan.let_values
                .iter()
                .filter(|value| refs[1].contains(&_at(let_block(&value.site))))
                .map(|value| &value.expression),
        );
        let read: std::collections::HashSet<Option<At>> = references
            .map(|reference| {
                first(
                    expressions
                        .get(&_at(reference))
                        .and_then(|expression| {
                            crate::_project::project_sql_emission_scopes::expression_port(
                                expression,
                            )
                        })
                        .map(|port| _at(port)),
                )
            })
            .collect();
        !upper.keys.is_empty()
            && has_sum(Some(&**upper))
            && columns.iter().all(|(port, column)| {
                column
                    .aggregate
                    .as_ref()
                    .and_then(|a| a.function.as_deref())
                    != Some("sum")
                    || read.contains(&first(port_at(port)))
            })
            && !levels[1]
                .2
                .iter()
                .any(|block| matches!(block.kind, Stage::Where | Stage::Satisfying))
            && plan.orders.is_empty()
            && plan.result_limits.is_empty()
            && plan.distincts.is_empty()
    };
    mysql_sum_lets(ast, plan)
        && {
            // MC G6: over JOINs, G2's law alone.
            let s02_law = plan.joins.is_empty() && s02();
            (s02_law || g2()) && mysql_sum_smallint(ast, plan, keys, columns, s02_law)
        }
        && upstream()
        && (position < levels.len() - 1 || mysql_sum_clauses(ast, plan, columns))
        && !plan.expressions.iter().any(|item| {
            let site = item.site();
            site.role() == Role::Select
                && refs[position].contains(&_at(
                    &crate::_project::project_sql_emission_contract::site_block(&site),
                ))
        })
}

/// py: `_project/project_sql_emission_rows.py:921`
/// MC G1-G3 (S02-SMALLINT): an aggregation with a `my_smallint` key, or a `count` or `min` of
/// a field read of that storage, stays in S02's own cell as main takes it (`own`).
pub fn mysql_sum_smallint(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    keys: &[Option<std::sync::Arc<StageColumn>>],
    columns: &StageColumns,
    own: bool,
) -> bool {
    use crate::_project::project_sql_emission_aggregation::function_name;
    let smallint = |column: Option<&std::sync::Arc<StageColumn>>| {
        column.is_some_and(|column| kind_is(&column.realization().storage, "my_smallint"))
    };
    if !(keys.iter().any(|key| smallint(key.as_ref()))
        || plan.aggregates.iter().any(|value| {
            matches!(
                function_name(ast, &value.source).as_deref(),
                Some("count" | "min")
            ) && smallint(argument_column(plan, columns, value))
        }))
    {
        return true;
    }
    own && mysql_checked_query(ast, plan, true, false, false, false, false, false, false)
        && plan.aggregates.iter().all(|value| {
            !matches!(
                function_name(ast, &value.source).as_deref(),
                Some("sum" | "filtered_sum")
            ) || argument_column(plan, columns, value).is_some_and(|column| {
                mysql_field_column(column)
                    && mysql_checked_operands(std::slice::from_ref(column.realization()))
            })
        })
}

/// py: `_project/project_sql_emission_rows.py:974`
/// MC G5: the header parameters and bind-safe slots of an S02 query (see the Python
/// docstring). Linear in the plan.
pub fn mysql_sum_placeholders(plan: &ProjectSQLPlan, levels: &[Level<'_>]) -> bool {
    #[cfg(feature = "forge-hooks")]
    if let Some(spy) = crate::_project::forge_hooks::hook::<fn(&ProjectSQLPlan, &[Level<'_>])>(
        "rows.mysql_sum_placeholders",
    ) {
        spy(plan, levels);
    }
    if plan.parameters.is_empty() && plan.literal_slots.is_empty() {
        return true;
    }
    let parents: std::collections::HashMap<At, &std::sync::Arc<ProjectSQLPlanRef>> = plan
        .operands
        .iter()
        .map(|item| (_at(&item.child), &item.parent))
        .collect();
    let r#where: std::collections::HashSet<At> = plan
        .filters
        .iter()
        .filter(|item| filter_role(item) == Role::Where)
        .map(|item| _at(&item.predicate))
        .collect();
    let blocks_of = |level: &Level<'_>| -> std::collections::HashSet<At> {
        level.2.iter().map(|block| _at(&block.r#ref)).collect()
    };
    let selected = blocks_of(levels.last().expect("levels"));
    let plain = if levels.len() == 2
        && !levels[0]
            .2
            .iter()
            .any(|block| block.kind == Stage::Aggregate)
    {
        blocks_of(&levels[0])
    } else {
        std::collections::HashSet::new()
    };
    let placed = |expression: &PlanExpr, blocks: &std::collections::HashSet<At>| {
        matches!(expression.site(), ProjectSQLSite::ProjectSQLExpressionSite(site)
            if site.role == Role::Where && blocks.contains(&_at(&site.block)))
    };
    // Every operation above `expression` has a Bool result, up to a WHERE predicate.
    let guarded = |expression: &PlanExpr| {
        let mut reference = expression.r#ref();
        for _ in 0..plan.expressions.len() {
            let Some(parent) = parents.get(&_at(reference)) else {
                return r#where.contains(&_at(reference));
            };
            match _planned(plan, parent) {
                Some(above) if value_tag(above).as_deref() == Some("Bool") => {}
                _ => return false,
            }
            reference = parent;
        }
        false
    };
    for expression in &plan.expressions {
        if let PlanExpr::ProjectSQLParameterRead(read) = expression
            && !(read.parameter.tag != "Float"
                && (read.site.role() == Role::Satisfying
                    || placed(expression, &selected) && guarded(expression)))
        {
            return false;
        }
    }
    let uses: std::collections::HashSet<At> = plan
        .bind_uses
        .iter()
        .map(|item| _at(&item.slot.r#ref))
        .collect();
    let both: std::collections::HashSet<At> = selected.union(&plain).copied().collect();
    plan.parameters
        .iter()
        .all(|parameter| matches!(parameter.tag.as_str(), "Bool" | "Int" | "Float" | "Text"))
        && uses == plan.literal_slots.iter().map(|slot| _at(&slot.r#ref)).collect()
        && plan.bind_uses.iter().all(|item| {
            matches!(_planned(plan, &item.expression), Some(expression @ PlanExpr::ProjectSQLBoundLiteral(_))
                if placed(expression, &both))
        })
}

/// What a HAVING or ORDER BY output carries in mysql_sum_clauses: a key or an aggregate.
#[derive(Clone, Copy)]
enum SumTarget<'a> {
    Key(&'a ProjectSQLGroupKey),
    Aggregate(&'a ProjectSQLAggregate),
}

/// py: `_project/project_sql_emission_rows.py:1051`
/// MC G3: the HAVING, ORDER BY, LIMIT and DISTINCT of an S02 query, which need a GROUP BY key
/// (MC G5's parameter lines included; see the Python docstring).
pub fn mysql_sum_clauses(ast: &Ast, plan: &ProjectSQLPlan, columns: &StageColumns) -> bool {
    use crate::_project::project_sql_emission_aggregation::function_name;
    let satisfying: Vec<_> = plan
        .filters
        .iter()
        .filter(|item| filter_role(item) == Role::Satisfying)
        .collect();
    if satisfying.is_empty()
        && plan.orders.is_empty()
        && plan.result_limits.is_empty()
        && plan.distincts.is_empty()
    {
        return true;
    }
    let is = |value: &ProjectSQLAggregate, function: &str| {
        function_name(ast, &value.source).as_deref() == Some(function)
    };
    let mut steps: std::collections::HashMap<At, &std::sync::Arc<ProjectSQLPlanRef>> = plan
        .stage_ports
        .iter()
        .map(|item| (_at(&item.r#ref), &item.source))
        .chain(
            plan.result_ports
                .iter()
                .map(|item| (_at(&item.r#ref), &item.source)),
        )
        .collect();
    steps.extend(
        plan.aggregate_projections
            .iter()
            .map(|item| (_at(&item.r#ref), &item.input)),
    );
    let mut targets: std::collections::HashMap<At, SumTarget<'_>> =
        std::collections::HashMap::new();
    targets.extend(
        plan.group_keys
            .iter()
            .map(|item| (_at(&item.result), SumTarget::Key(item))),
    );
    targets.extend(
        plan.aggregates
            .iter()
            .map(|item| (_at(&item.result), SumTarget::Aggregate(item))),
    );
    // The key of `kinds` storage or the aggregate other than `avg` that a read of `ref`
    // carries, or None.
    let value = |r#ref: &ProjectSQLPlanRef, kinds: &[&str]| {
        let mut at = _at(r#ref);
        for _ in 0..=steps.len() {
            if let Some(target) = targets.get(&at) {
                return match *target {
                    SumTarget::Aggregate(aggregate) => (!is(aggregate, "avg")).then_some(*target),
                    SumTarget::Key(key) => column_at(columns, &key.input)
                        .filter(|column| {
                            kinds
                                .iter()
                                .any(|kind| kind_is(&column.realization().storage, kind))
                        })
                        .map(|_| *target),
                };
            }
            at = _at(steps.get(&at)?);
        }
        None
    };
    let mut pending: Vec<Option<&PlanExpr>> = satisfying
        .iter()
        .map(|item| _planned(plan, &item.predicate))
        .collect();
    let mut read = Vec::new();
    while let Some(line) = pending.pop() {
        if let Some(PlanExpr::ProjectSQLBinary(binary)) = line
            && ast.get(binary.expression).operator == "and"
        {
            pending.push(_planned(plan, &binary.left));
            pending.push(_planned(plan, &binary.right));
            continue;
        }
        let Some(PlanExpr::ProjectSQLComparison(comparison)) = line else {
            return false;
        };
        let operator = ast.get(comparison.expression).operator.as_str();
        let left = _planned(plan, &comparison.left);
        let right = _planned(plan, &comparison.right);
        let Some(PlanExpr::ProjectSQLResultReference(left)) = left else {
            return false;
        };
        let held = match right {
            Some(PlanExpr::ProjectSQLLiteral(literal)) => matches!(
                &ast.get(literal.expression).value,
                LiteralValue::Int(value) if !value.decimal_unlimited().starts_with('-')
            ),
            // MC G5: a non-null Int header parameter, by `>` or `>=`.
            Some(PlanExpr::ProjectSQLParameterRead(parameter)) => {
                parameter.parameter.tag == "Int"
                    && matches!(
                        nullability(parameter.parameter.value_type.nullability),
                        crate::py::BoolOrStr::Bool(false)
                    )
                    && MYSQL_SUM_HAVING_PARAMETER_COMPARISONS.contains(&operator)
            }
            _ => false,
        };
        if !(MYSQL_TYPED_COMPARISONS.contains(&operator)
            && matches!(left.expression, Expr::NameExpr(_))
            && held)
        {
            return false;
        }
        read.push(value(&left.port, MYSQL_SUM_HAVING_KEY_KINDS));
    }
    let expressions: std::collections::HashMap<At, _> = plan
        .order_expressions
        .iter()
        .map(|item| (_at(&item.r#ref), item))
        .collect();
    let uses: std::collections::HashMap<At, _> = plan
        .order_uses
        .iter()
        .map(|item| (_at(&item.r#ref), item))
        .collect();
    let mut items: Vec<_> = plan.order_items.iter().collect();
    items.sort_by_key(|item| item.position);
    let mut keys = Vec::new();
    for item in items {
        let expression = expressions.get(&_at(&item.expression));
        let r#use = expression
            .and_then(|expression| expression.r#use.as_ref())
            .and_then(|r#use| uses.get(&_at(r#use)));
        let (Some(expression), Some(r#use)) = (expression, r#use) else {
            return false;
        };
        if _at(&item.value) != _at(&item.expression)
            || !matches!(expression.expression, Expr::NameExpr(_))
            || !expression.operands.is_empty()
            || r#use.ports.len() != 1
        {
            return false;
        }
        keys.push(value(&r#use.ports[0], MYSQL_SUM_KEY_KINDS));
    }
    let sums = read
        .iter()
        .filter(|target| matches!(target, Some(SumTarget::Aggregate(a)) if is(a, "sum")))
        .count();
    !plan.group_keys.is_empty()
        && satisfying.len() <= 1
        && read.iter().all(Option::is_some)
        && (sums == 0 || read.len() == 1)
        // MC G5: beside a placeholder, HAVING's one line reads a sum.
        && !(!read.is_empty()
            && sums == 0
            && (!plan.literal_slots.is_empty()
                || plan
                    .expressions
                    .iter()
                    .any(|item| matches!(item, PlanExpr::ProjectSQLParameterRead(_)))))
        && plan.orders.len() <= 1
        && keys.iter().all(Option::is_some)
        && plan.result_limits.len() <= 1
        && plan.result_limits.iter().all(|limit| {
            limit.value >= 1 && matches!(keys.first(), Some(Some(SumTarget::Aggregate(_))))
        })
        && !(!plan.distincts.is_empty() && plan.aggregates.iter().any(|item| is(item, "avg")))
}

/// py: `_project/project_sql_emission_rows.py:1192`
/// MC G1: each value `let` of an S02 query is read at least once, and every read of its name
/// is the whole argument of a `sum` of the query. Linear in the plan.
pub fn mysql_sum_lets(ast: &Ast, plan: &ProjectSQLPlan) -> bool {
    use crate::_project::project_sql_emission_aggregation::function_name;
    use pietto_plan::py::ProjectRowFieldOrLetBindingEtc4210bf as Key;
    /// `id(key)` of a `let` port's key; over JOINs (MC G6) its joined occurrence.
    #[derive(PartialEq, Eq, Hash)]
    enum Named {
        Binding(NodeId),
        Joined(usize),
    }
    if plan.let_values.is_empty() {
        return true;
    }
    let ports: std::collections::HashMap<
        &std::sync::Arc<ProjectSQLPlanRef>,
        &std::sync::Arc<ProjectSQLStagePort>,
    > = plan
        .stage_ports
        .iter()
        .map(|port| (&port.r#ref, port))
        .collect();
    let named = |port: Option<&std::sync::Arc<ProjectSQLPlanRef>>| match port
        .and_then(|port| ports.get(port))
        .map(|port| &port.key)
    {
        Some(Key::LetBinding(id)) => Some(Named::Binding(id.raw())),
        Some(Key::ProjectJoinedLetOccurrence(o)) => {
            Some(Named::Joined(std::sync::Arc::as_ptr(&o.clone()) as usize))
        }
        _ => None,
    };
    if plan
        .group_keys
        .iter()
        .any(|key| named(Some(&key.input)).is_some())
    {
        return false;
    }
    let summed: std::collections::HashSet<*const ProjectSQLPlanRef> = plan
        .aggregates
        .iter()
        .filter(|value| function_name(ast, &value.source).as_deref() == Some("sum"))
        .flat_map(|value| value.arguments.iter().map(std::sync::Arc::as_ptr))
        .collect();
    let mut read = std::collections::HashSet::new();
    for expression in &plan.expressions {
        if let Some(port) = _mysql_reads(expression)
            && let Some(key) = named(Some(port))
        {
            if !summed.contains(&std::sync::Arc::as_ptr(expression.r#ref())) {
                return false;
            }
            read.insert(key);
        }
    }
    plan.let_values
        .iter()
        .all(|value| named(Some(&value.port)).is_some_and(|key| read.contains(&key)))
}

/// py: `_project/project_sql_emission_rows.py:1233`
/// S02: a sum(Int) of a mysql_sum_query stage is in its cell when it is the whole value of a
/// SELECT item over a source field or, MC G4, a column read from an upstream.
pub fn mysql_sum_cell(ast: &Ast, aggregate: &ProjectSQLAggregate, argument: &RowValue) -> bool {
    use pietto_plan::_project::project_sql_plan_aggregation::Aggregate;
    use pietto_project_core::py::ProjectAggregateResultFactOrProjectAggregateLeafFact as Fact;
    #[cfg(feature = "forge-hooks")]
    if let Some(spy) = crate::_project::forge_hooks::hook::<fn(&Ast, &ProjectSQLAggregate, &RowValue)>(
        "rows.mysql_sum_cell",
    ) {
        spy(ast, aggregate, argument);
    }
    match &aggregate.source {
        Aggregate::ProjectJoinedAggregateOccurrence(source) => {
            ast.get(source.item).expression.raw() == source.call.raw() && mysql_field(argument)
        }
        Aggregate::ProjectAggregateExpressionAnalysis(source) => {
            matches!(source.fact, Fact::ProjectAggregateResultFact(_))
                && matches!(argument, RowValue::SQLStageReference(r) if mysql_carried_column(&r.column))
        }
    }
}

/// py: `_project/project_sql_emission_rows.py:1256`
pub fn mysql_filtered_sum_cell(
    ast: &Ast,
    aggregate: &ProjectSQLAggregate,
    argument: &RowValue,
    test: &RowValue,
) -> bool {
    mysql_sum_cell(ast, aggregate, argument) && mysql_sum_test(ast, test)
}

/// py: `_project/project_sql_emission_rows.py:1263`
/// MC G7: a conditional sum's test as realized: `not`, `and` and `or` over source-field Bool
/// reads, their `is None`, and BIGINT or INT field reads `>` an Int literal (`N` or `-N`).
pub fn mysql_sum_test(ast: &Ast, value: &RowValue) -> bool {
    let operation = match value {
        RowValue::SQLStageReference(r) => {
            return mysql_field(value)
                && dict_eq(&r.realization.storage, &dict(&[("kind", "my_bool01")]));
        }
        RowValue::SQLOperation(operation) => operation,
        _ => return false,
    };
    let operands = &operation.operands;
    match operation.kind.as_str() {
        "logical" => {
            return operation
                .original
                .operator(ast)
                .is_some_and(|o| LOGICAL.contains(&o))
                && operands.iter().all(|operand| mysql_sum_test(ast, operand));
        }
        "not" => return mysql_sum_test(ast, &operands[0]),
        "null_test" => {
            let PlanExpr::ProjectSQLIsNull(test) = &*operation.original else {
                panic!("a null test's original is a ProjectSQLIsNull");
            };
            return !ast.get(test.expression).negated
                && matches!(operands[0], RowValue::SQLStageReference(_))
                && mysql_sum_test(ast, &operands[0]);
        }
        _ => {}
    }
    let PlanExpr::ProjectSQLComparison(comparison) = &*operation.original else {
        return false;
    };
    if operation.kind != "comparison" || ast.get(comparison.expression).operator != ">" {
        return false;
    }
    let [left, right] = operands.as_slice() else {
        panic!("a comparison has two operands");
    };
    use pietto_plan::_project::project_sql_emission_parameters::PyValue;
    use pietto_plan::py::{SQLAnchorOrSQLUnary, SQLLiteralOrSQLParameter as Leaf};
    // `if type(right) is SQLUnary and right.original.expression.operator == "-": right =
    // right.operand`, then `type(right) is SQLAnchor`.
    let anchor = match right {
        RowValue::SQLAnchor(anchor) => Some(anchor),
        RowValue::SQLUnary(unary) if unary.original.operator(ast) == Some("-") => {
            match &unary.operand {
                SQLAnchorOrSQLUnary::SQLAnchor(anchor) => Some(anchor),
                SQLAnchorOrSQLUnary::SQLUnary(_) => None,
            }
        }
        _ => None,
    };
    mysql_field(left)
        && matches!(left, RowValue::SQLStageReference(r)
            if MYSQL_SUM_CARRIERS.iter().any(|carrier| dict_eq(&r.realization.storage, &dict(carrier))))
        && anchor.is_some_and(|anchor| {
            matches!(&anchor.operand, Leaf::SQLLiteral(literal)
                if matches!(&literal.value, PyValue::Int(v) if !v.decimal_unlimited().starts_with('-')))
        })
}

/// py: `_project/project_sql_emission_rows.py:1322`
/// The plan expression `reference` names, or None.
pub fn _planned<'a>(
    plan: &'a ProjectSQLPlan,
    reference: &std::sync::Arc<ProjectSQLPlanRef>,
) -> Option<&'a PlanExpr> {
    let expression = usize::try_from(reference.position)
        .ok()
        .and_then(|position| plan.expressions.get(position))?;
    std::sync::Arc::ptr_eq(expression.r#ref(), reference).then_some(expression)
}

/// py: `_project/project_sql_emission_rows.py:1477`
/// Whether a span covers, in the trusted source text of the selected definition's module, one
/// number token on one line, or the name of the top-level constant that an Int literal is a
/// read of: a read is that literal. The text is split once, at the first question, into the lines
/// the parser reads: after a leading BOM, each ended by LF, CRLF or a lone CR.
pub fn _mysql_number_token(plan: &ProjectSQLPlan) -> impl Fn(&Span) -> bool + '_ {
    use pietto_project_core::_project::trusted_source::ProjectSource;
    let result = &plan.scope.completed.semantic_result;
    let path = &result.modules[plan.scope.selected_owner.module_position as usize].path;
    let lines: std::cell::OnceCell<Vec<Vec<char>>> = std::cell::OnceCell::new();
    move |span: &Span| {
        let text = lines.get_or_init(|| {
            for snapshot in &result.trusted_source_snapshots {
                let (snapshot_path, source) = match snapshot {
                    ProjectSource::ProjectTrustedSourceSnapshot(s) => (s.path(), &s.source_text),
                    ProjectSource::ProjectOverlaySource(s) => (s.path(), &s.source_text),
                };
                if snapshot_path == *path {
                    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
                    return split_lines(source)
                        .into_iter()
                        .map(|line| line.chars().collect())
                        .collect();
                }
            }
            Vec::new()
        });
        let line = span.line as usize;
        if span.path.as_deref() != Some(path)
            || span.line != span.end_line
            || line == 0
            || line > text.len()
        {
            return false;
        }
        // `text[line - 1][column - 1 : end_column - 1]`; a parsed span's columns are 1 at least.
        let chars = &text[line - 1];
        let start = (span.column as usize).saturating_sub(1).min(chars.len());
        let end = (span.end_column as usize)
            .saturating_sub(1)
            .min(chars.len());
        let token = if start < end { &chars[start..end] } else { &[] };
        number_token(token)
            || token
                .first()
                .is_some_and(|c| *c == '_' || c.is_alphabetic())
    }
}

/// An Int literal without a sign: only a read of a constant that holds the least Int has one.
fn unsigned_literal(value: &LiteralValue) -> bool {
    matches!(value, LiteralValue::Int(n) if !n.decimal_unlimited().starts_with('-'))
}

/// `re.split(r"\r\n|\r|\n", text)`.
fn split_lines(text: &str) -> Vec<&str> {
    let bytes = text.as_bytes();
    let (mut lines, mut start, mut i) = (Vec::new(), 0, 0);
    while i < bytes.len() {
        match bytes[i] {
            b'\r' | b'\n' => {
                lines.push(&text[start..i]);
                i += if bytes[i] == b'\r' && bytes.get(i + 1) == Some(&b'\n') {
                    2
                } else {
                    1
                };
                start = i;
            }
            _ => i += 1,
        }
    }
    lines.push(&text[start..]);
    lines
}

/// `re.fullmatch("[0-9](?:_?[0-9])*", text)`.
fn number_token(chars: &[char]) -> bool {
    chars.first().is_some_and(char::is_ascii_digit)
        && chars.last().is_some_and(char::is_ascii_digit)
        && chars.iter().all(|c| c.is_ascii_digit() || *c == '_')
        && !chars.windows(2).any(|pair| pair == ['_', '_'])
}

/// py: `_project/project_sql_emission_rows.py:1304`
pub const MYSQL_REMAINDER_CARRIERS: &[(&str, &[(&str, &str)])] = &[
    ("Int", &[("kind", "my_bigint")]),
    ("Float", &[("kind", "my_double")]),
];

/// py: `_project/project_sql_emission_rows.py:1310`
pub fn mysql_remainder_operands(tag: &str, values: &[std::sync::Arc<Realization>]) -> bool {
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) = crate::_project::forge_hooks::hook::<
        fn(&str, &[std::sync::Arc<Realization>]) -> bool,
    >("rows.mysql_remainder_operands")
    {
        return replaced(tag, values);
    }
    let Some((_, carrier)) = MYSQL_REMAINDER_CARRIERS.iter().find(|(t, _)| *t == tag) else {
        return false;
    };
    values.len() == 2
        && values.iter().all(|value| {
            value.tag == tag && dict_eq(&value.storage, &dict(carrier)) && !value.binding
        })
}

/// py: `_project/project_sql_emission_rows.py:1332`
/// The realization of a direct read, as written, of a source field whose realized column
/// (`columns`) is not per binding, or None.
pub fn _mysql_read_realization<'a>(
    ast: &Ast,
    columns: &'a StageColumns,
    expression: Option<&PlanExpr>,
) -> Option<&'a std::sync::Arc<Realization>> {
    let Some(PlanExpr::ProjectSQLReference(read)) = expression else {
        return None;
    };
    // A `def` argument reads as the field it inlines (D77.24, T15-1).
    if !ast
        .inlined_arguments(name_node(&read.expression))
        .is_empty()
    {
        return None;
    }
    let column = column_at(columns, &read.port)?;
    (mysql_field_column(column) && !column.realization().binding).then(|| column.realization())
}

/// py: `_project/project_sql_emission_rows.py:1350`
/// The tag of a direct read of a source field whose storage is its tag's
/// MYSQL_REMAINDER_CARRIERS one.
pub fn _mysql_remainder_read<'a>(
    ast: &Ast,
    columns: &'a StageColumns,
    expression: Option<&PlanExpr>,
) -> Option<&'a str> {
    let realization = _mysql_read_realization(ast, columns, expression)?;
    MYSQL_REMAINDER_CARRIERS
        .iter()
        .any(|(tag, carrier)| {
            *tag == realization.tag && dict_eq(&realization.storage, &dict(carrier))
        })
        .then_some(realization.tag.as_str())
}

/// The plan expressions of a statement's cells, by their refs (Python's frozenset of plan
/// expressions, which compare by identity).
pub type PlanCells = std::collections::HashSet<std::sync::Arc<ProjectSQLPlanRef>>;

/// py: `_project/project_sql_emission_rows.py:1363`
/// The plan expression that is, as written, the whole value of a SELECT item (`item`, its
/// `expression` reference) and no `def` argument, or None.
pub fn _mysql_item_value<'a>(
    ast: &Ast,
    plan: &'a ProjectSQLPlan,
    item: Option<&std::sync::Arc<ProjectSQLPlanRef>>,
) -> Option<&'a PlanExpr> {
    let expression = _planned(plan, item?)?;
    let ProjectSQLSite::ProjectSQLExpressionSite(site) = expression.site() else {
        return None;
    };
    let occurrence = occurrence_expression(ast, &site.occurrence);
    (site.role == Role::Select
        && occurrence.raw() == expression.node()
        && ast.inlined_arguments(occurrence).is_empty())
    .then_some(expression)
}

/// py: `_project/project_sql_emission_rows.py:1381`
/// S15: the `%` cells of a MySQL projection stage, asked once per stage; `items` are its
/// SELECT items' `expression` references. Linear in the items.
pub fn mysql_remainder_cells(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    items: &[Option<&std::sync::Arc<ProjectSQLPlanRef>>],
    columns: &StageColumns,
) -> PlanCells {
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) = crate::_project::forge_hooks::hook::<
        fn(
            &Ast,
            &ProjectSQLPlan,
            &[Option<&std::sync::Arc<ProjectSQLPlanRef>>],
            &StageColumns,
        ) -> PlanCells,
    >("rows.mysql_remainder_cells")
    {
        return replaced(ast, plan, items, columns);
    }
    let mut cells = PlanCells::new();
    if !mysql_checked_query(ast, plan, false, false, false, false, false, false, false)
        || plan.blocks[0].kind != Stage::Projection
    {
        return cells;
    }
    for item in items {
        let Some(expression) = _mysql_item_value(ast, plan, *item) else {
            return PlanCells::new();
        };
        if let PlanExpr::ProjectSQLBinary(binary) = expression {
            let tag = value_tag(expression);
            let read = |operand| _mysql_remainder_read(ast, columns, _planned(plan, operand));
            // `{read(left), read(right)} != {value_tag(expression)}`.
            if ast.get(binary.expression).operator != "%"
                || read(&binary.left) != tag.as_deref()
                || read(&binary.right) != tag.as_deref()
            {
                return PlanCells::new();
            }
            cells.insert(binary.r#ref.clone());
        } else if _mysql_remainder_read(ast, columns, Some(expression)).is_none() {
            return PlanCells::new();
        }
    }
    cells
}

/// py: `_project/project_sql_emission_rows.py:1563`
pub const E4_OPERATORS: &[(&str, &[&str])] = &[("binary", &["+", "-", "*"]), ("unary", &["-"])];

/// py: `_project/project_sql_emission_rows.py:1566`
/// An E4 literal operand: a finite Float literal token, or one `-` over one; never a slot, a
/// header parameter, a field or another sign.
pub fn mysql_float_literal(ast: &Ast, value: &RowValue) -> bool {
    let _frame = crate::frames::enter("mysql_float_literal");
    use pietto_plan::_project::project_sql_emission_parameters::{ValueNode, tag_of, value_nodes};
    // `parameters.value_nodes` raises ValueError for any other node.
    let Some(constant) = constant_of(value) else {
        return false;
    };
    let nodes = value_nodes(&constant);
    let signs = &nodes[..nodes.len().saturating_sub(2)];
    let literal = matches!(nodes.last(), Some(leaf @ ValueNode::SQLLiteral(_))
        if tag_of(ast, leaf.original()) == Some("Float"));
    // `sign.original.expression.operator` raises AttributeError for an original without one.
    let Some(signed) = signs
        .iter()
        .map(|sign| {
            sign.original()
                .operator(ast)
                .map(|operator| operator == "-")
        })
        .collect::<Option<Vec<bool>>>()
    else {
        return false;
    };
    literal
        && signed.iter().all(|minus| *minus)
        && signs.len() <= 1
        && _float_literal_value(ast, value).is_some()
}

/// py: `_project/project_sql_emission_rows.py:1587`
pub fn mysql_float_operands(values: &[std::sync::Arc<Realization>]) -> bool {
    !values.is_empty()
        && values
            .iter()
            .all(|value| float_carrier(value, Some("mysql"), false) && !value.binding)
}

/// py: `_project/project_sql_emission_rows.py:1595`
/// E4: a MySQL Float `+`, `-` or `*` of a source field and a Float literal, or a unary `-`
/// of a field, as the whole value of a SELECT item of a mysql_checked_query with
/// mysql_float_select's items; E4B: an operation of mysql_float_statement's over such
/// operands or its own operations.
pub fn mysql_float_arithmetic_cell(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    expression: &PlanExpr,
    values: &[RowValue],
) -> bool {
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) = crate::_project::forge_hooks::hook::<
        fn(&Ast, &ProjectSQLPlan, &PlanExpr, &[RowValue]) -> bool,
    >("rows.mysql_float_arithmetic_cell")
    {
        return replaced(ast, plan, expression, values);
    }
    let _frame = crate::frames::enter("mysql_float_arithmetic_cell");
    let Some(kind) = e4_kind(Some(expression)) else {
        return false;
    };
    if !e4_operator(ast, expression, kind) || values.len() != if kind == "binary" { 2 } else { 1 } {
        return false;
    }
    let selected = match expression.site() {
        ProjectSQLSite::ProjectSQLExpressionSite(site) => {
            site.role == Role::Select
                && occurrence_expression(ast, &site.occurrence).raw() == expression.node()
        }
        _ => false,
    };
    if crate::frames::genexpr(|| values.iter().filter(|value| mysql_field(value)).count()) == 1
        && crate::frames::genexpr(|| {
            values
                .iter()
                .all(|value| mysql_field(value) || mysql_float_literal(ast, value))
        })
        && selected
        && mysql_checked_query(ast, plan, false, false, false, false, false, false, false)
        && mysql_float_select(ast, plan)
    {
        return true;
    }
    let cells = mysql_float_statement(ast, plan);
    cells.contains(expression.r#ref())
        && crate::frames::genexpr(|| {
            values.iter().all(|value| {
                mysql_field(value)
                    || mysql_float_literal(ast, value)
                    || matches!(value, RowValue::SQLOperation(operation) if cells.contains(operation.original.r#ref()))
                    || matches!(value, RowValue::SQLParameterRead(read) if read.realization.tag == "Float")
            })
        })
}

/// `plan.stage_ports[position].key` of a direct read whose port is that stage port (the E4
/// laws' `key`), or None.
fn read_key<'a>(
    plan: &'a ProjectSQLPlan,
    expression: Option<&PlanExpr>,
) -> Option<&'a pietto_plan::py::ProjectRowFieldOrLetBindingEtc4210bf> {
    let Some(PlanExpr::ProjectSQLReference(read)) = expression else {
        return None;
    };
    let port = usize::try_from(read.port.position)
        .ok()
        .and_then(|position| plan.stage_ports.get(position))?;
    std::sync::Arc::ptr_eq(&port.r#ref, &read.port).then_some(&port.key)
}

/// A read of a source field as its own stage port (`type(key) is ProjectRowField`).
fn read_field(plan: &ProjectSQLPlan, expression: Option<&PlanExpr>) -> bool {
    matches!(
        read_key(plan, expression),
        Some(pietto_plan::py::ProjectRowFieldOrLetBindingEtc4210bf::ProjectRowField(_))
    )
}

/// `expression.expression.operator` of a plan unary or binary (None for another kind).
fn plan_operator<'a>(ast: &'a Ast, expression: Option<&PlanExpr>) -> Option<&'a str> {
    original_operator(ast, expression?)
}

/// A Float literal token, or one `-` over one.
fn float_literal(ast: &Ast, plan: &ProjectSQLPlan, expression: Option<&PlanExpr>) -> bool {
    let expression = match expression {
        Some(PlanExpr::ProjectSQLUnary(unary)) if ast.get(unary.expression).operator == "-" => {
            _planned(plan, &unary.operand)
        }
        other => other,
    };
    matches!(expression, Some(e @ PlanExpr::ProjectSQLLiteral(_)) if value_tag(e).as_deref() == Some("Float"))
}

/// The E4 kind of a plan expression: "binary", "unary" or None.
fn e4_kind(expression: Option<&PlanExpr>) -> Option<&'static str> {
    match expression? {
        PlanExpr::ProjectSQLBinary(_) => Some("binary"),
        PlanExpr::ProjectSQLUnary(_) => Some("unary"),
        _ => None,
    }
}

/// `expression.expression.operator in E4_OPERATORS[kind]`.
fn e4_operator(ast: &Ast, expression: &PlanExpr, kind: &str) -> bool {
    let operators = E4_OPERATORS
        .iter()
        .find(|(k, _)| *k == kind)
        .map_or(&[][..], |(_, operators)| *operators);
    plan_operator(ast, Some(expression)).is_some_and(|operator| operators.contains(&operator))
}

/// The operands of a plan unary or binary, planned.
fn e4_operands<'a>(plan: &'a ProjectSQLPlan, expression: &PlanExpr) -> Vec<Option<&'a PlanExpr>> {
    match expression {
        PlanExpr::ProjectSQLBinary(binary) => {
            vec![_planned(plan, &binary.left), _planned(plan, &binary.right)]
        }
        PlanExpr::ProjectSQLUnary(unary) => vec![_planned(plan, &unary.operand)],
        _ => panic!("E4 operands of a plan expression that is no unary or binary"),
    }
}

/// E4B's `operands`: the operands of a unary or binary, each through its `node`.
fn e4b_operands<'a>(plan: &'a ProjectSQLPlan, expression: &PlanExpr) -> Vec<Option<&'a PlanExpr>> {
    let _frame = crate::frames::enter("operands");
    crate::frames::peak(&["node", "_planned"]);
    e4_operands(plan, expression)
}

/// Two planned expressions are one (`is`).
fn same_expression(left: Option<&PlanExpr>, right: Option<&PlanExpr>) -> bool {
    match (left, right) {
        (Some(left), Some(right)) => std::sync::Arc::ptr_eq(left.r#ref(), right.r#ref()),
        (None, None) => true,
        _ => false,
    }
}

/// py: `_project/project_sql_emission_rows.py:1638`
/// MC E4 (lead ruling C13-R1): every SELECT item of a cell's query is a direct read of a
/// source field or a Float operation of the cell's form. (Python keeps the last plan's
/// answer in an `lru_cache`; it is recomputed here.)
pub fn mysql_float_select(ast: &Ast, plan: &ProjectSQLPlan) -> bool {
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) = crate::_project::forge_hooks::hook::<fn(&Ast, &ProjectSQLPlan) -> bool>(
        "rows.mysql_float_select",
    ) {
        return replaced(ast, plan);
    }
    let field = |expression: Option<&PlanExpr>| read_field(plan, expression);
    let operation = |expression: &PlanExpr| -> bool {
        if value_tag(expression).as_deref() != Some("Float") {
            return false;
        }
        match expression {
            PlanExpr::ProjectSQLUnary(unary) => {
                ast.get(unary.expression).operator == "-" && field(_planned(plan, &unary.operand))
            }
            PlanExpr::ProjectSQLBinary(binary) if e4_operator(ast, expression, "binary") => {
                let pair = [_planned(plan, &binary.left), _planned(plan, &binary.right)];
                pair.iter().filter(|o| field(**o)).count() == 1
                    && pair
                        .iter()
                        .all(|o| field(*o) || float_literal(ast, plan, *o))
            }
            _ => false,
        }
    };
    plan.projections.iter().all(|item| {
        let expression = _planned(plan, &item.expression);
        field(expression) || operation(expression.expect("a projection's value is planned"))
    })
}

/// py: `_project/project_sql_emission_rows.py:1711`
#[allow(non_snake_case)] // the Python set, as its membership test
pub fn E4B_PLAN_TABLES(name: &str) -> bool {
    _MYSQL_CELL_PLAN_TABLES.contains(&name)
        || [
            "parameters",
            "let_values",
            "orders",
            "order_expressions",
            "order_items",
            "order_uses",
            "result_boundaries",
        ]
        .contains(&name)
}

/// py: `_project/project_sql_emission_rows.py:1720`
pub const E4B_AUTHORED: &[&str] = &[
    "span",
    "name",
    "from_clause",
    "where_clause",
    "group_by_clause",
    "select_items",
    "order_by_clause",
    "naming_declarations",
    "parameters",
];

/// py: `_project/project_sql_emission_rows.py:1736`
/// `E4B_SHAPES.get((lets, where, operation item, ORDER BY keys))`.
#[allow(non_snake_case)] // the Python dict, as its lookup
pub fn E4B_SHAPES(key: (usize, Option<&str>, bool, usize)) -> Option<&'static str> {
    Some(match key {
        (0, None, true, 0) => "item",
        (1, None, false, 0) => "let",
        (2, None, false, 0) => "let2",
        (0, Some("operation"), false, 0) => "where",
        (1, Some("let"), false, 0) => "where-let",
        (0, Some("operation"), true, 0) => "where-item",
        (1, None, false, 1) => "order",
        (1, Some("let"), false, 1) => "order-where",
        (2, None, false, 2) => "order2",
        _ => return None,
    })
}

/// py: `_project/project_sql_emission_rows.py:1747`
pub const E4B_WIDE_SHAPES: &[&str] = &["item", "let", "where", "order"];

/// py: `_project/project_sql_emission_rows.py:1748`
pub const E4B_COMPARISONS: &[&str] = &["<", "<=", ">", ">=", "==", "!="];

/// py: `_project/project_sql_emission_rows.py:1751`
/// E4B: the plan expressions of the statement's operations in their cells, inner ones
/// included, or none; never while emission derives as main (AS_MAIN).
pub fn mysql_float_statement(ast: &Ast, plan: &ProjectSQLPlan) -> PlanCells {
    let _frame = crate::frames::enter("mysql_float_statement");
    if AS_MAIN.get() {
        PlanCells::new()
    } else {
        _mysql_float_statement(ast, plan)
    }
}

/// MC E4B's law (1) over one plan: the operation kinds and their leaves.
struct E4bLaw<'a> {
    ast: &'a Ast,
    plan: &'a ProjectSQLPlan,
}

impl<'a> E4bLaw<'a> {
    fn field(&self, expression: Option<&PlanExpr>) -> bool {
        let _frame = crate::frames::enter("field");
        crate::frames::peak(&["key"]);
        read_field(self.plan, expression)
    }

    fn literal(&self, expression: Option<&PlanExpr>) -> bool {
        let _frame = crate::frames::enter("literal");
        let resolved = match expression {
            Some(PlanExpr::ProjectSQLUnary(unary))
                if self.ast.get(unary.expression).operator == "-" =>
            {
                crate::frames::peak(&["node", "_planned"]);
                _planned(self.plan, &unary.operand)
            }
            other => other,
        };
        if matches!(resolved, Some(PlanExpr::ProjectSQLLiteral(_))) {
            crate::frames::peak(&["value_tag"]);
        }
        float_literal(self.ast, self.plan, expression)
    }

    fn parameter(&self, expression: Option<&PlanExpr>) -> bool {
        let _frame = crate::frames::enter("parameter");
        matches!(expression, Some(e @ PlanExpr::ProjectSQLParameterRead(_))
            if { crate::frames::peak(&["value_tag"]); value_tag(e).as_deref() == Some("Float") })
    }

    fn operands(&self, expression: &PlanExpr) -> Vec<Option<&'a PlanExpr>> {
        e4b_operands(self.plan, expression)
    }

    /// "narrow", "fields" (two fields), "parameter" or "nested" for an operation, else None.
    fn operation(&self, expression: Option<&PlanExpr>, inner: bool) -> Option<&'static str> {
        let _frame = crate::frames::enter("operation");
        let kind = e4_kind(expression)?;
        let expression = expression.expect("kinded");
        if !e4_operator(self.ast, expression, kind) || {
            crate::frames::peak(&["value_tag"]);
            value_tag(expression).as_deref() != Some("Float")
        } {
            return None;
        }
        let items = self.operands(expression);
        let nested: Vec<&PlanExpr> = items
            .iter()
            .filter(|o| !inner && self.operation(**o, true).is_some())
            .map(|o| o.expect("an operation is planned"))
            .collect();
        let fields = items.iter().filter(|o| self.field(**o)).count();
        if nested.len() > 1
            || fields == 0 && nested.is_empty()
            || crate::frames::genexpr(|| {
                items.iter().any(|o| {
                    !self.field(*o)
                        && crate::frames::genexpr(|| {
                            nested.iter().all(|n| !same_expression(*o, Some(n)))
                        })
                        && (!self.literal(*o) && !self.parameter(*o) || kind == "unary")
                })
            })
        {
            return None;
        }
        if items.iter().any(|o| self.parameter(*o)) {
            // P7: a parameter stands beside a field only. shortcut: MC.05's guard renders each
            // operand three times, and a MySQL parameter read is one `?` per rendered read, so
            // `*` beside a parameter stays refused until reads may repeat.
            if !nested.is_empty() || plan_operator(self.ast, Some(expression)) == Some("*") {
                return None;
            }
            return Some("parameter");
        }
        if let Some(first) = nested.first() {
            // P7: an operation beside a parameter nests under a `-` only.
            if kind == "binary" && self.operation(Some(first), true) == Some("parameter") {
                return None;
            }
            return Some("nested");
        }
        Some(if fields == 2 { "fields" } else { "narrow" })
    }

    /// The field and parameter operands, depth first in written order.
    fn leaves(&self, expression: &PlanExpr, out: &mut Vec<&'a PlanExpr>) {
        let _frame = crate::frames::enter("leaves");
        for o in self.operands(expression) {
            if self.operation(o, true).is_some() {
                self.leaves(o.expect("an operation is planned"), out);
            } else if self.field(o) || self.parameter(o) {
                out.push(o.expect("a field or parameter is planned"));
            }
        }
    }

    fn leaves_of(&self, expression: &PlanExpr) -> Vec<&'a PlanExpr> {
        let mut out = Vec::new();
        self.leaves(expression, &mut out);
        out
    }

    /// Some field or parameter operand is nullable (law (4)).
    fn nullable(&self, expression: &PlanExpr) -> bool {
        let _frame = crate::frames::enter("nullable");
        crate::frames::genexpr(|| {
            self.leaves_of(expression)
                .into_iter()
                .any(|o| matches!(value_nullable(o), Some(crate::py::BoolOrStr::Bool(true))))
        })
    }

    /// A field operand has the value's nullability (law (4)).
    fn substitutable(&self, expression: &PlanExpr) -> bool {
        let _frame = crate::frames::enter("substitutable");
        crate::frames::genexpr(|| {
            self.leaves_of(expression).into_iter().any(|o| {
                self.field(Some(o))
                    && matches!(value_nullable(o), Some(crate::py::BoolOrStr::Bool(true)))
                        == self.nullable(expression)
            })
        })
    }
}

/// py: `_project/project_sql_emission_rows.py:1760`
/// MC E4B's four conditions (the Python comment above E4B_PLAN_TABLES) over one plan, or
/// P9's JOIN statement. (Python keeps the last plan's answer in an `lru_cache`; it is
/// recomputed here, without the frames Python's cache hit never enters.)
pub fn _mysql_float_statement(ast: &Ast, plan: &ProjectSQLPlan) -> PlanCells {
    if crate::frames::cached("_mysql_float_statement", std::ptr::from_ref(plan).addr()) {
        return crate::frames::hidden(|| mysql_float_statement_cells(ast, plan));
    }
    let _frame = crate::frames::enter("_mysql_float_statement");
    mysql_float_statement_cells(ast, plan)
}

/// The clauses of a definition (dataclasses: comparing one with `None` or `()` runs its
/// generated `__eq__`) that E4B_AUTHORED leaves out.
const E4B_OTHER_CLAUSES: &[&str] = &[
    "limit_clause",
    "satisfying_clause",
    "qualify_clause",
    "let_clause",
    "distinct_clause",
];

fn mysql_float_statement_cells<'p>(ast: &Ast, plan: &'p ProjectSQLPlan) -> PlanCells {
    use crate::_project::project_sql_emission_aggregation::function_name;
    use pietto_plan::_project::project_sql_plan_results::ProjectSQLResultPortKey as ResultKey;
    use pietto_plan::py::ProjectRowFieldOrLetBindingEtc4210bf as Key;
    use pietto_plan::py::ProjectSQLBoundaryOrProjectSQLJoinTail as Boundary;
    let owner = &plan.scope.selected_owner;
    let module = &plan.scope.completed.semantic_result.modules[owner.module_position as usize];
    crate::frames::peak(&["authored_definitions"]);
    let authored = authored_definitions(ast, module)[owner.declaration_position as usize];
    if !plan.joins.is_empty() {
        return _mysql_float_join_statement(ast, plan, authored, module);
    }
    let lets = &plan.let_values;
    let Some(body) = authored_body(ast, authored) else {
        return PlanCells::new();
    };
    // Python's generator expressions over the plan's and the definition's fields; the first
    // field the latter stops at, a clause, compares through its `__eq__`.
    crate::frames::peak(&["<genexpr>"]);
    let tables = plan_tables(plan)
        .iter()
        .any(|(name, held)| *held && !E4B_PLAN_TABLES(name));
    if !tables
        && body
            .set
            .iter()
            .find(|name| !E4B_AUTHORED.contains(name))
            .is_some_and(|name| E4B_OTHER_CLAUSES.contains(name))
    {
        crate::frames::peak(&["<genexpr>", "__eq__"]);
    }
    let kinds: Vec<Stage> = plan.blocks.iter().map(|block| block.kind).collect();
    let expected: Vec<Stage> = std::iter::repeat_n(Stage::Let, lets.len())
        .chain(std::iter::repeat_n(Stage::Where, plan.filters.len()))
        .chain(std::iter::repeat_n(
            Stage::Aggregate,
            plan.aggregations.len(),
        ))
        .chain([Stage::Projection])
        .collect();
    if tables
        || body.set.iter().any(|name| !E4B_AUTHORED.contains(name))
        || body.naming_declarations.len() != lets.len()
        || kinds != expected
        || plan.blocks.iter().any(|block| {
            !matches!(&block.boundary, Boundary::ProjectSQLBoundary(b)
                if b.reason == ProjectSQLBoundaryReason::SourceInput)
        })
        || plan
            .sources
            .iter()
            .any(|binding| !std::sync::Arc::ptr_eq(&binding.module, module))
    {
        return PlanCells::new();
    }
    let law = E4bLaw { ast, plan };
    let node = |reference: &std::sync::Arc<ProjectSQLPlanRef>| {
        let _frame = crate::frames::enter("node");
        crate::frames::peak(&["_planned"]);
        _planned(plan, reference)
    };
    // The `let` a direct read reads (`key(expression) in carried` reads only `let` keys).
    let let_key = |key: Option<&Key>| match key {
        Some(Key::LetBinding(id)) => Some(id.raw()),
        _ => None,
    };
    let key = |expression: Option<&PlanExpr>| {
        let _frame = crate::frames::enter("key");
        let_key(read_key(plan, expression))
    };
    let mut cells: indexmap::IndexMap<*const ProjectSQLPlanRef, &'p PlanExpr> =
        indexmap::IndexMap::new();
    let mut operations: std::collections::HashSet<&'static str> = std::collections::HashSet::new();
    let mut admit = |expression: Option<&'p PlanExpr>, counted: bool| -> Option<&'static str> {
        let _frame = crate::frames::enter("admit");
        let kind = law
            .operation(expression, false)
            .filter(|_| law.substitutable(expression.expect("an operation is planned")))?;
        let expression = expression.expect("an operation is planned");
        cells.insert(std::sync::Arc::as_ptr(expression.r#ref()), expression);
        // `cells.update(o for o in operands(expression) if operation(o, True))`: the operands
        // are read before the generator runs.
        let operands = e4b_operands(plan, expression);
        crate::frames::genexpr(|| {
            for o in operands {
                if law.operation(o, true).is_some() {
                    let o = o.expect("an operation is planned");
                    cells.insert(std::sync::Arc::as_ptr(o.r#ref()), o);
                }
            }
        });
        // (3): a `count` argument of any kind stands in either P6 shape.
        if !counted {
            operations.insert(kind);
        }
        Some(kind)
    };
    let mut carried: indexmap::IndexMap<NodeId, &PlanExpr> = indexmap::IndexMap::new();
    for value in lets {
        let expression = node(&value.expression);
        let port = &plan.stage_ports[value.port.position as usize];
        if admit(expression, false).is_none() || !std::sync::Arc::ptr_eq(&port.r#ref, &value.port) {
            return PlanCells::new();
        }
        let Key::LetBinding(binding) = &port.key else {
            panic!("a value `let`'s port key is its LetBinding");
        };
        carried.insert(binding.raw(), expression.expect("admitted"));
    }
    let names = body
        .naming_declarations
        .iter()
        .map(|item| ast.get(*item).name.as_str());
    if !carried
        .keys()
        .map(|binding| match ast.node(*binding) {
            Node::LetBinding(binding) => binding.name.as_str(),
            _ => unreachable!("a let key is a LetBinding"),
        })
        .eq(names)
    {
        return PlanCells::new();
    }
    let in_carried = |key: Option<NodeId>| key.is_some_and(|key| carried.contains_key(&key));
    let (mut read, mut filtered) = (
        std::collections::HashSet::new(),
        std::collections::HashSet::new(),
    );
    let mut r#where: Option<&str> = None;
    for filter in &plan.filters {
        let mut predicate = node(&filter.predicate);
        if let Some(PlanExpr::ProjectSQLUnary(unary)) = predicate
            && ast.get(unary.expression).operator == "not"
        {
            predicate = node(&unary.operand);
        }
        let Some(PlanExpr::ProjectSQLComparison(comparison)) = predicate else {
            return PlanCells::new();
        };
        if !E4B_COMPARISONS.contains(&ast.get(comparison.expression).operator.as_str()) {
            return PlanCells::new();
        }
        let others: Vec<Option<&PlanExpr>> = [node(&comparison.left), node(&comparison.right)]
            .into_iter()
            .filter(|side| !law.literal(*side))
            .collect();
        let [other] = others.as_slice() else {
            return PlanCells::new();
        };
        if in_carried(key(*other)) {
            filtered.insert(key(*other).expect("carried"));
            r#where = Some("let");
        } else if admit(*other, false).is_some() {
            r#where = Some("operation");
        } else {
            return PlanCells::new();
        }
    }
    let mut items = false;
    for projection in &plan.projections {
        let expression = node(&projection.expression);
        if in_carried(key(expression)) {
            read.insert(key(expression).expect("carried"));
        } else if admit(expression, false).is_some() {
            items = true;
        } else if !law.field(expression) {
            return PlanCells::new();
        }
    }
    if !plan.aggregations.is_empty()
        && !(plan.projections.is_empty() && plan.order_items.is_empty())
    {
        return PlanCells::new();
    }
    // Python runs this loop after P8's; the two exclude each other (a `let` or none), and every
    // exit between them returns nothing, so it runs here, while `admit` still borrows `cells`.
    for aggregate in if lets.is_empty() {
        &plan.aggregates[..]
    } else {
        &[]
    } {
        // P6: `count` of such an operation, of a nullable value or not. Its argument renders
        // under MYSQL_COUNTED_OPERATION, so MySQL computes it on every counted row whatever a
        // column's nullability, as PostgreSQL does; a parameter beside it stays refused (P7,
        // below).
        let arguments: Vec<Option<&PlanExpr>> = aggregate.arguments.iter().map(&node).collect();
        if function_name(ast, &aggregate.source).as_deref() != Some("count")
            || arguments.len() != 1
            || admit(arguments[0], true).is_none()
        {
            return PlanCells::new();
        }
        items = true;
    }
    let mut keyed = std::collections::HashSet::new();
    for group in &plan.group_keys {
        let port = &plan.stage_ports[group.input.position as usize];
        let carried_key = let_key(Some(&port.key)).filter(|key| carried.contains_key(key));
        if !std::sync::Arc::ptr_eq(&port.r#ref, &group.input)
            || !matches!(port.key, Key::ProjectRowField(_)) && carried_key.is_none()
        {
            return PlanCells::new();
        }
        if let Some(key) = carried_key {
            keyed.insert(key);
        }
    }
    let all_carried: std::collections::HashSet<NodeId> = carried.keys().copied().collect();
    if !lets.is_empty() && !plan.aggregations.is_empty() {
        // P8: computed `let` keys of narrow operations in S07's shape, every `let` a key,
        // `count()` alone and no WHERE (mysql_float_key_cell).
        if !plan.filters.is_empty()
            || keyed != all_carried
            || operations.iter().any(|kind| *kind != "narrow")
            || crate::frames::genexpr(|| {
                plan.aggregates.iter().any(|aggregate| {
                    function_name(ast, &aggregate.source).as_deref() != Some("count")
                        || !aggregate.arguments.is_empty()
                })
            })
        {
            return PlanCells::new();
        }
        read.extend(keyed.iter().copied());
    }
    if plan.order_items.len() != plan.order_uses.len()
        || !plan
            .order_expressions
            .iter()
            .all(|item| matches!(item.expression, Expr::NameExpr(_)))
    {
        return PlanCells::new();
    }
    for r#use in &plan.order_uses {
        let ports: Vec<_> = r#use
            .ports
            .iter()
            .map(|port| &plan.result_ports[port.position as usize])
            .collect();
        let key = match ports.as_slice() {
            [port] => match &port.key {
                ResultKey::Stage(key) => let_key(Some(key)).filter(|key| carried.contains_key(key)),
                _ => None,
            },
            _ => None,
        };
        let Some(key) = key else {
            return PlanCells::new();
        };
        read.insert(key);
    }
    let read_parameters: Vec<&PlanExpr> = plan
        .expressions
        .iter()
        .filter(|item| law.parameter(Some(item)))
        .collect();
    if (!plan.parameters.is_empty() || !read_parameters.is_empty())
        && (!plan.aggregations.is_empty()
            // P7: the statement's one header parameter, read once.
            || plan.parameters.len() != 1
            || read_parameters.len() != 1
            || !crate::frames::genexpr(|| {
                read_parameters.iter().all(|item| {
                    crate::frames::genexpr(|| {
                        cells.values().any(|cell| {
                            law.operands(cell).into_iter().any(|o| same_expression(o, Some(item)))
                        })
                    })
                })
            })
            || read_parameters.len()
                != plan
                    .expressions
                    .iter()
                    .filter(|item| matches!(item, PlanExpr::ProjectSQLParameterRead(_)))
                    .count())
    {
        return PlanCells::new();
    }
    let shape = E4B_SHAPES((lets.len(), r#where, items, plan.order_items.len()));
    let mut seen: std::collections::HashSet<NodeId> = read.union(&filtered).copied().collect();
    seen.retain(|key| all_carried.contains(key));
    if shape.is_none()
        || seen.len() != all_carried.len()
        || r#where.is_some() && filtered != all_carried
        || operations.iter().any(|kind| *kind != "narrow")
            && !E4B_WIDE_SHAPES.contains(&shape.expect("checked"))
    {
        return PlanCells::new();
    }
    cells.values().map(|cell| cell.r#ref().clone()).collect()
}

/// py: `_project/project_sql_emission_rows.py:2055`
pub const MYSQL_PRODUCT_GUARD: &[&[&str]] = &[
    &["product_guard_open", "CASE WHEN ("],
    &["arithmetic_operator", " * "],
    &["product_guard_zero", ") = 0 AND "],
    &["product_guard_and", " <> 0 AND "],
    &[
        "product_guard_then",
        " <> 0 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) ELSE (",
    ],
    &["arithmetic_operator", " * "],
    &["product_guard_close", ") END"],
];

/// py: `_project/project_sql_emission_rows.py:2069`
/// Whether one realized operation renders MYSQL_PRODUCT_GUARD: a MySQL Float `*` that no
/// literal fold proves, which only an E4 cell admits.
pub fn mysql_guarded_product(ast: &Ast, family: &str, operation: &SQLOperation) -> bool {
    family == "mysql"
        && operation.kind == "arithmetic"
        && operation.original.operator(ast) == Some("*")
        && operation.realization.tag == "Float"
        && operation
            .operands
            .iter()
            .any(|o| _float_literal_value(ast, o).is_none())
}

/// The (role, text) tokens around the operands x, y, x, y, x, x, y of a MySQL Float `/`.
/// MySQL's own `/` gives NULL for a zero divisor and 0.0 for a non-zero quotient that rounds to
/// zero, where PostgreSQL's fails; it fails a quotient outside binary64 itself (1690). Only this
/// guard writes the addend 4, by which a route names the zero divisor.
pub const MYSQL_QUOTIENT_GUARD: [(&str, &str); 8] = [
    ("quotient_guard_open", "CASE WHEN "),
    ("quotient_guard_present", " IS NOT NULL AND "),
    (
        "quotient_guard_zero",
        " = 0 THEN CAST(9223372036854775807 AS SIGNED) + CAST(4 AS SIGNED) WHEN (",
    ),
    ("arithmetic_operator", " / "),
    ("quotient_guard_and", ") = 0 AND "),
    (
        "quotient_guard_underflow",
        " <> 0 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) ELSE (",
    ),
    ("arithmetic_operator", " / "),
    ("quotient_guard_close", ") END"),
];

/// Whether one realized operation renders MYSQL_QUOTIENT_GUARD: every MySQL Float `/`.
pub fn mysql_guarded_quotient(ast: &Ast, family: &str, operation: &SQLOperation) -> bool {
    family == "mysql"
        && operation.kind == "arithmetic"
        && operation.original.operator(ast) == Some("/")
        && operation.realization.tag == "Float"
}

/// Whether one realized operation is a Float `round` of a computed value, which MySQL SQL writes
/// five times.
fn computed_round(operation: &SQLOperation) -> bool {
    operation.kind == "scalar_call"
        && operation.original.callee_name() == Some("round")
        && operation.realization.tag == "Float"
        && matches!(operation.operands[..], [RowValue::SQLOperation(_)])
}

/// Whether MYSQL_QUOTIENT_GUARD or a Float `round` may repeat these operands: they read no
/// parameter, whose `?` is one read, and no other relation, and no quotient or computed `round`
/// of theirs holds another, which would multiply the SQL at each level.
fn mysql_quotient_operands(ast: &Ast, values: &[RowValue], quotients: usize) -> bool {
    use pietto_plan::_project::project_sql_emission_parameters::{ValueNode, value_nodes};
    values.iter().all(|value| match value {
        RowValue::SQLStageReference(_) | RowValue::SQLCapturedReference(_) => true,
        RowValue::SQLNull(_) | RowValue::SQLAnchor(_) | RowValue::SQLUnary(_) => constant_of(value)
            .is_some_and(|constant| {
                !matches!(
                    value_nodes(&constant).last(),
                    Some(ValueNode::SQLParameter(_))
                )
            }),
        RowValue::SQLOperation(operation) => {
            let repeats =
                mysql_guarded_quotient(ast, "mysql", operation) || computed_round(operation);
            let quotients = quotients + usize::from(repeats);
            quotients < 2 && mysql_quotient_operands(ast, &operation.operands, quotients)
        }
        _ => false,
    })
}

/// Whether a row value reads a `?`: a bind-safe literal or a header parameter. Those of another
/// relation's own SQL, which only a let with capture lines writes here, are not looked for
/// (mysql_division_operands).
pub fn mysql_reads_slot(value: &RowValue) -> bool {
    use pietto_plan::_project::project_sql_emission_parameters::{ValueNode, value_nodes};
    match value {
        RowValue::SQLParameterRead(_) => true,
        RowValue::SQLOperation(operation) => operation.operands.iter().any(mysql_reads_slot),
        RowValue::SQLListOperation(list) => list.operands.iter().any(mysql_reads_slot),
        RowValue::SQLBlockRead(read) => {
            (read.operands.iter().chain(&read.predicate)).any(mysql_reads_slot)
        }
        _ => constant_of(value).is_some_and(|constant| {
            matches!(
                value_nodes(&constant).last(),
                Some(ValueNode::SQLParameter(_))
            )
        }),
    }
}

/// The parts of a MySQL value that read no `?`, by which the guard of an Int `/` or `%` tests it
/// for NULL, as a `?` stands once: arithmetic is NULL where an operand is. None for another value
/// that reads a `?` and can be NULL.
pub fn mysql_present_operands(ast: &Ast, value: &RowValue) -> Option<Vec<RowValue>> {
    if !mysql_reads_slot(value) {
        return Some(vec![value.clone()]);
    }
    match value {
        RowValue::SQLOperation(operation)
            if matches!(operation.kind.as_str(), "arithmetic" | "sign") =>
        {
            let parts: Option<Vec<_>> = (operation.operands.iter())
                .map(|operand| mysql_present_operands(ast, operand))
                .collect();
            parts.map(|parts| parts.concat())
        }
        _ => matches!(
            realization_of(ast, value, "mysql").nullable,
            crate::py::BoolOrStr::Bool(false)
        )
        .then(Vec::new),
    }
}

/// Whether one realized operation is a MySQL Int `/` or `%` under a guard: every one but by a
/// literal that is written into the SQL and is not 0 nor, for `/`, 1. MySQL's own `DIV` and `%`
/// give NULL for a zero divisor, where PostgreSQL's fail unless the dividend is NULL, and its
/// `DIV` fails the smallest Int by 1, whose quotient is that Int.
pub fn mysql_guarded_division(ast: &Ast, family: &str, operation: &SQLOperation) -> bool {
    let divisor = |divisor: &RowValue| {
        constant_of(divisor).is_none()
            || mysql_reads_slot(divisor)
            || proven_int_bounds(&realization_of(ast, divisor, family)).is_none_or(|(low, high)| {
                low <= 0 && 0 <= high
                    || operation.original.operator(ast) == Some("/") && low <= 1 && 1 <= high
            })
    };
    family == "mysql"
        && operation.kind == "arithmetic"
        && matches!(operation.original.operator(ast), Some("/" | "%"))
        && operation.realization.tag == "Int"
        && operation.operands.get(1).is_some_and(divisor)
}

/// Whether a MySQL value holds what a guard writes twice at most: an operation under a guard of
/// its own, or a relation read, as MySQL computes each copy and a third read of a stored relation
/// is refused (mysql_copies).
pub fn mysql_holds_guard(ast: &Ast, value: &RowValue) -> bool {
    value_nodes(value).iter().any(|node| match node {
        RowValue::SQLBlockRead(_) => true,
        RowValue::SQLOperation(operation) => {
            mysql_guarded_product(ast, "mysql", operation)
                || mysql_guarded_quotient(ast, "mysql", operation)
                || mysql_guarded_division(ast, "mysql", operation)
        }
        _ => false,
    })
}

/// Whether a MySQL Int is never NULL: it is typed so, or its signs and arithmetic are over such
/// values, as each of those that can be NULL otherwise, a division by zero, fails.
fn mysql_never_null(ast: &Ast, value: &RowValue) -> bool {
    match value {
        RowValue::SQLOperation(operation)
            if matches!(operation.kind.as_str(), "arithmetic" | "sign") =>
        {
            (operation.operands.iter()).all(|operand| mysql_never_null(ast, operand))
        }
        _ => matches!(
            realization_of(ast, value, "mysql").nullable,
            crate::py::BoolOrStr::Bool(false)
        ),
    }
}

/// Whether the guards of an Int `/` or `%` can write these operands again: in a statement with a
/// `?`, not the body of a let with capture lines, which may read one, nor a value of which
/// mysql_present_operands finds no test. Nor may a `/` with one hide a failure of its divisor, as
/// arithmetic, a cast, `abs` or a relation read may fail: `DIV` by a DECIMAL does not read the
/// divisor of a NULL dividend, and PostgreSQL's `/` does.
fn mysql_division_operands(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    operator: &str,
    values: &[RowValue],
) -> bool {
    use crate::_project::project_sql_emission_ast::{Producer, inline_body};
    if plan.parameters.is_empty() && plan.bind_uses.is_empty() {
        return true;
    }
    let unread = operator == "/"
        && values.iter().any(mysql_reads_slot)
        && !mysql_never_null(ast, &values[0])
        && value_nodes(&values[1]).iter().any(|node| match node {
            RowValue::SQLBlockRead(_) => true,
            RowValue::SQLOperation(operation) => {
                matches!(operation.kind.as_str(), "arithmetic" | "sign" | "cast")
                    || operation.original.callee_name() == Some("abs")
            }
            _ => false,
        });
    !unread
        && values.iter().all(|value| {
            mysql_present_operands(ast, value).is_some()
                && !value_nodes(value).iter().any(|node| {
                    matches!(node, RowValue::SQLBlockRead(read)
                        if matches!(&read.target.producer, Producer::Unit(unit) if inline_body(unit)))
                })
        })
}

/// py: `_project/project_sql_emission_rows.py:2083`
/// PL.82's first complete fix: a MySQL `count` of a Float operation (E4B's P6) reads it between
/// these (role, text) tokens. MySQL counts a row without computing an argument it types
/// non-nullable, as over a NOT NULL column under a nullable declaration; it types this CASE
/// nullable, so it computes the argument on every counted row and fails where it overflows, as
/// PostgreSQL.
pub const MYSQL_COUNTED_OPERATION: [(&str, &str); 2] = [
    ("aggregate_evaluate_open", "CASE WHEN TRUE THEN "),
    ("aggregate_evaluate_close", " END"),
];

/// py: `_project/project_sql_emission_rows.py:2089`
/// Whether one aggregate column renders MYSQL_COUNTED_OPERATION: a MySQL `count` of a Float
/// `+`, `-`, `*` or sign, which only E4B's P6 admits.
pub fn mysql_counted_operation(
    family: &str,
    column: &crate::_project::project_sql_emission_aggregation::AggregateValueColumn,
) -> bool {
    family == "mysql"
        && column.function == "count"
        && !column.distinct
        && column.argument_cast.is_none()
        && matches!(&column.argument, Some(RowValue::SQLOperation(argument))
            if matches!(argument.kind.as_str(), "arithmetic" | "sign")
                && argument.realization.tag == "Float")
}

/// py: `_project/project_sql_emission_rows.py:2089`
pub const _MYSQL_CELL_RECORDS: &[&str] = &[
    "aggregate",
    "aggregate_value",
    "declaration",
    "entry",
    "expression_context",
    "field",
    "literal",
    "null_literal",
    "operation",
    "output",
    "policy",
    "port",
    "predicate_argument",
    "predicate_call",
    "premise",
    "provider",
    "read",
    "requirement",
    "requirement_link",
    "requirement_origin",
    "row",
    "site",
    "source",
    "source_unique",
    "target",
    "use",
];

/// py: `_project/project_sql_emission_rows.py:2120`
pub const _E4_COMPILED: &[(&[&str], i64)] = &[
    (&["binary", "+"], 2),
    (&["binary", "-"], 2),
    (&["binary", "*"], 2),
    (&["unary", "-"], 1),
];

/// py: `_project/project_sql_emission_rows.py:2126`
pub const _MYSQL_CHECKED_OPERATORS: &[&[&str]] = &[
    &["binary", "+"],
    &["binary", "-"],
    &["binary", "*"],
    &["unary", "+"],
    &["unary", "-"],
    &["scalar_call", "abs"],
];

use crate::_project::project_sql_emission_sum_forms::{self as sum_forms, Lv};
use pietto_project_base::_project::project_compiled_schema::{
    Address, Record, Scalar, ScalarValue, SchemaError, Value,
};
use pietto_project_core::_project::project_completed_semantics::{_Compiled, _CompiledRecords};
use std::collections::{BTreeSet, HashMap, HashSet};

/// The four cell sets of [`mysql_compiled_cells`]: checked, sums, remainders, floats.
pub type CompiledCells = (
    BTreeSet<Address>,
    BTreeSet<Address>,
    BTreeSet<Address>,
    BTreeSet<Address>,
);

/// `records[value]`: a `KeyError` unless `value` is the address of a record.
pub(crate) fn rec<'a>(records: &'a _CompiledRecords, value: &Value) -> _Compiled<&'a Record> {
    value
        .address()
        .and_then(|address| records.get(address))
        .map(|record| &**record)
        .ok_or(SchemaError::Python("KeyError"))
}

/// `getattr(value, "kind", None) == kind`.
fn kind_is_of(value: &Value, kind: &str) -> bool {
    value.address().is_some_and(|address| address.kind == kind)
}

/// `value.kind == kind` (an `AttributeError` unless `value` is an address).
fn kind_eq(value: &Value, kind: &str) -> _Compiled<bool> {
    Ok(value.kind()? == kind)
}

/// A record field as a tuple (`len`, indexing and iteration raise `TypeError` for another).
pub(crate) fn items(value: &Value) -> _Compiled<&[Value]> {
    value.tuple().ok_or(SchemaError::Python("TypeError"))
}

/// `value[index]` of a tuple field.
pub(crate) fn item(value: &Value, index: usize) -> _Compiled<&Value> {
    items(value)?
        .get(index)
        .ok_or(SchemaError::Python("IndexError"))
}

/// `value == text`.
fn text_is(value: &Value, text: &str) -> bool {
    matches!(value, Value::Str(s) if s == text)
}

/// The text of a str value (None for any other, which equals no str).
fn text_of(value: &Value) -> Option<&str> {
    match value {
        Value::Str(s) => Some(s),
        _ => None,
    }
}

/// Python truthiness of a record value.
fn value_truthy(value: &Value) -> bool {
    match value {
        Value::None => false,
        Value::Bool(flag) => *flag,
        Value::Int(number) => *number != 0,
        Value::Str(text) => !text.is_empty(),
        Value::Path(text) => !text.is_empty(),
        Value::Tuple(items) => !items.is_empty(),
        Value::Address(_) | Value::Scalar(_) => true,
    }
}

/// `value in addresses` (only an address equals one).
fn among(value: &Value, addresses: &HashSet<&Address>) -> bool {
    value
        .address()
        .is_some_and(|address| addresses.contains(address))
}

/// `value == address`.
fn names(value: &Value, address: &Address) -> bool {
    value.address() == Some(address)
}

/// `type(n := getattr(value, "value", None)) is int and n >= 0` of a literal's value.
fn unsigned_int(value: &Value) -> bool {
    matches!(value, Value::Scalar(Scalar { value: ScalarValue::Int(n), .. }) if *n >= 0)
}

/// `json.loads(record.get("physical"))["storage"]` and `record.get("logical")[0]` of a field
/// record; None where Python raises `KeyError`, `IndexError`, `TypeError` or `ValueError`.
fn field_storage(record: &Record) -> Option<(&Value, pyvalue::json::Value)> {
    let Ok(Value::Str(physical)) = record.get("physical") else {
        return None;
    };
    let storage = object_get(&json_value(physical)?, "storage")?.clone();
    let tag = record.get("logical").ok()?.tuple()?.first()?;
    Some((tag, storage))
}

/// `value == dict(pairs)` of a loaded JSON value.
fn json_dict_is(value: &pyvalue::json::Value, pairs: &[(&str, &str)]) -> bool {
    matches!(value, pyvalue::json::Value::Object(items) if items.len() == pairs.len())
        && pairs
            .iter()
            .all(|(key, text)| object_get(value, key).is_some_and(|item| str_is(item, text)))
}

/// `any(f(x) for x in items)`, raising as Python does.
fn try_any<T>(
    items: impl IntoIterator<Item = T>,
    mut f: impl FnMut(T) -> _Compiled<bool>,
) -> _Compiled<bool> {
    for item in items {
        if f(item)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// `all(f(x) for x in items)`, raising as Python does.
fn try_all<T>(
    items: impl IntoIterator<Item = T>,
    mut f: impl FnMut(T) -> _Compiled<bool>,
) -> _Compiled<bool> {
    for item in items {
        if !f(item)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The addresses of `values`, as a frozenset of them.
fn address_set<'a>(values: impl IntoIterator<Item = &'a Value>) -> BTreeSet<Address> {
    values
        .into_iter()
        .filter_map(Value::address)
        .cloned()
        .collect()
}

/// The state that `mysql_compiled_cells`'s nested functions close over.
struct CellWalk<'a> {
    records: &'a _CompiledRecords,
    terminal: &'a Record,
    satisfying: Option<&'a Record>,
    result: Option<&'a Record>,
    r#where: Option<&'a Address>,
    lets: Vec<&'a Address>,
    upper: Vec<&'a Record>,
    inner: Option<&'a Record>,
    clauses: Vec<&'a Record>,
    units: usize,
    marked: HashSet<&'a Address>,
    slotted: HashSet<&'a Value>,
    parameters: HashMap<&'a Address, &'a Record>,
    reads: HashSet<&'a Address>,
    held: HashMap<&'a Address, Vec<&'a Address>>,
}

type Read<'a> = fn(&CellWalk<'a>, &Value) -> _Compiled<bool>;

impl<'a> CellWalk<'a> {
    fn at(&self, value: &Value) -> _Compiled<&'a Record> {
        rec(self.records, value)
    }

    fn at_address(&self, address: &Address) -> _Compiled<&'a Record> {
        self.records
            .get(address)
            .map(|record| &**record)
            .ok_or(SchemaError::Python("KeyError"))
    }

    fn function(&self, value: &Value) -> _Compiled<&'a Value> {
        self.at(value)?.get("function")
    }

    fn field(&self, address: &Value) -> _Compiled<bool> {
        Ok(kind_eq(address, "read")? && among(self.at(address)?.get("port")?, &self.marked))
    }

    /// MC G4, item 5: a field read, or a read of an aggregating upstream's projected key or
    /// value, directly or through the query's `let` rows.
    fn carried(&self, address: &Value) -> _Compiled<bool> {
        if self.field(address)? {
            return Ok(true);
        }
        let Some(inner) = self.inner else {
            return Ok(false);
        };
        if !kind_eq(address, "read")? {
            return Ok(false);
        }
        let mut port = self.at(self.at(address)?.get("port")?)?;
        for _ in 0..=self.lets.len() {
            let source = port.get("source")?;
            let owner = port.get("owner")?;
            if !owner.address().is_some_and(|a| self.lets.contains(&a))
                || !kind_is_of(source, "read")
            {
                break;
            }
            port = self.at(self.at(source)?.get("port")?)?;
        }
        let source = port.get("source")?;
        Ok(names(port.get("owner")?, &self.upper[0].address)
            && kind_is_of(source, "read")
            && names(
                self.at(self.at(source)?.get("port")?)?.get("owner")?,
                &inner.address,
            ))
    }

    /// The physical storage kind of the source field that a read of a marked port reads
    /// through the chain's carries, or an upstream value's carrier (MC G4, item 5).
    fn storage_kind(&self, address: &Value) -> _Compiled<Option<String>> {
        let mut port = self.at(address)?.get("port")?;
        let mut reached = false;
        for _ in 0..=self.units {
            if kind_eq(self.at(port)?.get("owner")?, "source")? {
                reached = true;
                break;
            }
            let mut source = self.at(port)?.get("source")?;
            // MC G6: a JOIN's port carries its input's through its value.
            if kind_is_of(source, "join_value") {
                source = self.at(source)?.get("input")?;
            }
            if kind_is_of(source, "aggregate_value") {
                let value = self.at(source)?;
                let (function, arguments) = (value.get("function")?, value.get("arguments")?);
                if matches!(text_of(function), Some("min" | "max")) {
                    let kind = if items(arguments)?.len() == 1 && self.field(item(arguments, 0)?)? {
                        self.storage_kind(item(arguments, 0)?)?
                    } else {
                        None
                    };
                    return Ok(match kind.as_deref() {
                        Some("my_smallint" | "my_int") => Some("my_signed_int".to_owned()),
                        _ => kind,
                    });
                }
                return Ok(text_of(function).and_then(|function| {
                    _MYSQL_UPSTREAM_CARRIERS
                        .iter()
                        .find(|(name, _)| *name == function)
                        .map(|(_, carrier)| (*carrier).to_owned())
                }));
            }
            if !kind_is_of(source, "read") {
                return Ok(None);
            }
            port = self.at(source)?.get("port")?;
        }
        if !reached {
            return Ok(None);
        }
        // shortcut: a storage kind that is not a str is None here; Python keeps it, and it
        // equals no kind either way (a list or dict kind would raise there).
        Ok((|| {
            let source = rec(self.records, self.at(port).ok()?.get("source").ok()?).ok()?;
            let Value::Str(physical) = source.get("physical").ok()? else {
                return None;
            };
            let loaded = json_value(physical)?;
            match object_get(object_get(&loaded, "storage")?, "kind")? {
                pyvalue::json::Value::Str(kind) => {
                    kind.as_str().map(|kind| text_carrier(kind).to_owned())
                }
                _ => None,
            }
        })())
    }

    /// Follow a read's carries to the upstream aggregate it reads: its function.
    fn upstream_function(&self, address: &Value) -> _Compiled<Option<&'a Value>> {
        let mut port = if kind_eq(address, "read")? {
            Some(self.at(address)?.get("port")?)
        } else {
            None
        };
        for _ in 0..=self.units {
            let Some(at) = port.filter(|value| !value.is_none()) else {
                break;
            };
            let source = self.at(at)?.get("source")?;
            if kind_is_of(source, "aggregate_value") {
                let function = self.function(source)?;
                return Ok((!function.is_none()).then_some(function));
            }
            if !kind_is_of(source, "read") {
                break;
            }
            port = Some(self.at(source)?.get("port")?);
        }
        Ok(None)
    }

    fn smallint(&self, address: &Value) -> _Compiled<bool> {
        Ok(self.field(address)? && self.storage_kind(address)?.as_deref() == Some("my_smallint"))
    }

    fn nullable_bigint(&self, address: &Value) -> _Compiled<bool> {
        Ok(self.field(address)?
            && self.storage_kind(address)?.as_deref() == Some("my_bigint")
            && self
                .at(self.at(address)?.get("port")?)?
                .get("logical")?
                .is_pair("Int", "nullable"))
    }

    /// S02's own law: one key at most, a non-null Int read, and sums, counts and mins only.
    fn own_law(&self, aggregate: &Record, read: Read<'a>) -> _Compiled<bool> {
        let (keys, values) = (aggregate.get("keys")?, aggregate.get("values")?);
        Ok(items(keys)?.len() <= 1
            && try_all(items(keys)?, |key| {
                Ok(read(self, key)?
                    && self
                        .at(self.at(key)?.get("port")?)?
                        .get("logical")?
                        .is_pair("Int", "non_null"))
            })?
            && try_all(items(values)?, |value| {
                Ok(text_of(self.function(value)?)
                    .is_some_and(|f| MYSQL_SUM_STAGE_FUNCTIONS.contains(&f)))
            })?)
    }

    /// S02's own law or MC G2's (G2's alone when `g2_only`, MC G6 over JOINs).
    fn law(&self, aggregate: &Record, read: Read<'a>, g2_only: bool) -> _Compiled<bool> {
        if !g2_only && self.own_law(aggregate, read)? {
            return Ok(true);
        }
        let (keys, values) = (aggregate.get("keys")?, aggregate.get("values")?);
        Ok(try_all(items(keys)?, |key| {
            Ok(read(self, key)?
                && self
                    .storage_kind(key)?
                    .is_some_and(|kind| MYSQL_SUM_KEY_KINDS.contains(&kind.as_str())))
        })? && try_all(items(values)?, |value| {
            let function = text_of(self.function(value)?);
            if function.is_some_and(|f| MYSQL_SUM_STAGE_FUNCTIONS.contains(&f)) {
                return Ok(true);
            }
            let arguments = self.at(value)?.get("arguments")?;
            Ok(items(arguments)?.len() == 1
                && read(self, item(arguments, 0)?)?
                && self.storage_kind(item(arguments, 0)?)?.is_some_and(|kind| {
                    MYSQL_SUM_BESIDE
                        .iter()
                        .find(|(name, _)| Some(*name) == function)
                        .is_some_and(|(_, kinds)| kinds.contains(&kind.as_str()))
                }))
        })?)
    }

    /// The sums of `aggregate` over one `read` each.
    fn summed(&self, aggregate: &'a Record, read: Read<'a>) -> _Compiled<Vec<&'a Value>> {
        let mut found = vec![];
        for value in items(aggregate.get("values")?)? {
            let arguments = self.at(value)?.get("arguments")?;
            if text_is(self.function(value)?, "sum")
                && items(arguments)?.len() == 1
                && read(self, item(arguments, 0)?)?
            {
                found.push(value);
            }
        }
        Ok(found)
    }

    /// MC G4, item 5, below the query's `aggregate` (see the Python docstring).
    fn upstream_law(&self, aggregate: &Record) -> _Compiled<bool> {
        if self.upper.is_empty() {
            return Ok(true);
        }
        let lower: Vec<&Record> = self.upper[1..]
            .iter()
            .filter(|unit| unit.address.kind == "row")
            .copied()
            .collect();
        if !try_any(items(aggregate.get("values")?)?, |value| {
            Ok(text_is(self.function(value)?, "sum"))
        })? {
            return Ok(false);
        }
        let Some(inner) = self.inner else {
            return Ok(
                !try_any(&lower, |unit| Ok(text_is(unit.get("stage")?, "let")))?
                    && try_all(items(self.upper[0].get("values")?)?, |value| {
                        self.field(value)
                    })?,
            );
        };
        let holds = self.law(inner, Self::field, false)?
            && value_truthy(inner.get("keys")?)
            && !self.summed(inner, Self::field)?.is_empty()
            && _mysql_compiled_lets(self.records, &lower, inner)?
            && try_all(items(self.upper[0].get("values")?)?, |value| {
                Ok(kind_eq(value, "read")?
                    && names(
                        self.at(self.at(value)?.get("port")?)?.get("owner")?,
                        &inner.address,
                    ))
            })?
            && self.r#where.is_none()
            && self.clauses.is_empty()
            && try_all(items(aggregate.get("values")?)?, |value| {
                let arguments = self.at(value)?.get("arguments")?;
                if items(arguments)?.len() != 1 {
                    return Ok(true);
                }
                let Some(origin) = self.upstream_function(item(arguments, 0)?)? else {
                    return Ok(true);
                };
                let kind = self.storage_kind(item(arguments, 0)?)?;
                let storage = kind.map_or_else(Dict::new, |kind| dict(&[("kind", &kind)]));
                Ok(_mysql_upstream_read(
                    text_of(self.function(value)?),
                    text_of(origin),
                    &storage,
                ))
            })?;
        if !holds {
            return Ok(false);
        }
        let mut reads: Vec<&Value> = vec![];
        for value in items(aggregate.get("values")?)? {
            reads.extend(items(self.at(value)?.get("arguments")?)?);
        }
        for unit in &self.lets {
            let outputs = items(self.at_address(unit)?.get("outputs")?)?;
            let last = outputs.last().ok_or(SchemaError::Python("IndexError"))?;
            reads.push(self.at(last)?.get("source")?);
        }
        let mut ports: HashSet<Option<&Value>> = HashSet::new();
        for read in reads {
            let mut port = if kind_eq(read, "read")? {
                Some(self.at(read)?.get("port")?).filter(|value| !value.is_none())
            } else {
                None
            };
            // Down the query's `let` rows' carries to the upstream's port.
            while let Some(at) = port {
                if !self
                    .at(at)?
                    .get("owner")?
                    .address()
                    .is_some_and(|owner| self.lets.contains(&owner))
                {
                    break;
                }
                let source = self.at(at)?.get("source")?;
                port = if kind_eq(source, "read")? {
                    Some(self.at(source)?.get("port")?).filter(|value| !value.is_none())
                } else {
                    None
                };
            }
            ports.insert(port);
        }
        let (outputs, values) = (
            items(self.upper[0].get("outputs")?)?,
            items(self.upper[0].get("values")?)?,
        );
        if outputs.len() != values.len() {
            return Ok(false);
        }
        let mut reached: HashSet<&Value> = HashSet::new();
        for (port, value) in outputs.iter().zip(values) {
            let source = self.at(self.at(value)?.get("port")?)?.get("source")?;
            if kind_is_of(source, "aggregate_value") && text_is(self.function(source)?, "sum") {
                if !ports.contains(&Some(port)) {
                    return Ok(false);
                }
                reached.insert(source);
            }
        }
        try_all(items(inner.get("values")?)?, |value| {
            Ok(!text_is(self.function(value)?, "sum") || reached.contains(value))
        })
    }

    /// `value(address, kinds)` of clauses_law: what a read carries at the aggregate.
    fn clause_value(
        &self,
        aggregate: &'a Record,
        address: &'a Value,
        kinds: &[&str],
    ) -> _Compiled<Option<&'a Value>> {
        let mut address = address;
        let mut reached = false;
        for _ in 0..4 {
            if !kind_is_of(address, "read") {
                return Ok(None);
            }
            let port = self.at(self.at(address)?.get("port")?)?;
            address = port.get("source")?;
            if names(port.get("owner")?, &aggregate.address) {
                reached = true;
                break;
            }
        }
        if !reached {
            return Ok(None);
        }
        if items(aggregate.get("keys")?)?.contains(address) {
            return Ok(self
                .storage_kind(address)?
                .is_some_and(|kind| kinds.contains(&kind.as_str()))
                .then_some(address));
        }
        if items(aggregate.get("values")?)?.contains(address) {
            return Ok((!text_is(self.function(address)?, "avg")).then_some(address));
        }
        Ok(None)
    }

    /// MC G3, from the records (see the Python docstring).
    fn clauses_law(&self, aggregate: &'a Record) -> _Compiled<bool> {
        if self.clauses.is_empty() {
            return Ok(true);
        }
        let outputs = items(aggregate.get("outputs")?)?;
        let mut read: Vec<Option<&Value>> = vec![];
        let mut pending: Vec<&Value> = vec![];
        if let Some(satisfying) = self.satisfying {
            let values = items(satisfying.get("values")?)?;
            if values.len() != outputs.len()
                || !try_all(values.iter().zip(outputs), |(item, port)| {
                    Ok(kind_eq(item, "read")? && self.at(item)?.get("port")? == port)
                })?
            {
                return Ok(false);
            }
            pending.push(satisfying.get("predicate")?);
        }
        while let Some(address) = pending.pop() {
            if !kind_is_of(address, "operation") {
                return Ok(false);
            }
            let operation = self.at(address)?;
            let pair = operation.get("operands")?;
            let operator = operation.get("operator")?;
            if operator.is_pair("binary", "and") {
                pending.extend(items(pair)?);
                continue;
            }
            if !(_MYSQL_TYPED_OPERATORS(operator)
                && items(pair)?.len() == 2
                && matches!(item(pair, 1)?.kind()?, "literal" | "parameter_read"))
            {
                return Ok(false);
            }
            let literal = self.at(item(pair, 1)?)?;
            if kind_eq(item(pair, 1)?, "parameter_read")? {
                // MC G5: a non-null Int header parameter, by `>` or `>=`.
                let parameter = literal
                    .get("parameter")?
                    .address()
                    .and_then(|address| self.parameters.get(address));
                let Some(parameter) = parameter else {
                    return Ok(false);
                };
                if !(text_is(parameter.get("tag")?, "Int")
                    && *parameter.get("nullable")? == Value::Bool(false))
                    || !MYSQL_SUM_HAVING_PARAMETER_COMPARISONS
                        .iter()
                        .any(|comparison| operator.is_pair("comparison", comparison))
                {
                    return Ok(false);
                }
            } else if !(text_is(literal.get("tag")?, "Int") && unsigned_int(literal.get("value")?))
            {
                return Ok(false);
            }
            read.push(self.clause_value(aggregate, item(pair, 0)?, MYSQL_SUM_HAVING_KEY_KINDS)?);
        }
        let ordering: &[Value] = match self.result {
            None => &[],
            Some(result) => items(result.get("ordering")?)?,
        };
        let mut keys: Vec<Option<&Value>> = vec![];
        for entry in ordering {
            if super::project_sql_emission_results::compiled_order_key(entry)?.is_some() {
                return Ok(false);
            }
            let [item, _] = items(entry)? else {
                return Err(SchemaError::Python("ValueError"));
            };
            keys.push(self.clause_value(aggregate, item, MYSQL_SUM_KEY_KINDS)?);
        }
        let limit = match self.result {
            None => &Value::None,
            Some(result) => result.get("limit")?,
        };
        let values = items(aggregate.get("values")?)?;
        if !value_truthy(aggregate.get("keys")?) || read.contains(&None) {
            return Ok(false);
        }
        let read: Vec<&Value> = read.into_iter().flatten().collect();
        if read.len() > 1
            && !try_all(read.iter().filter(|item| values.contains(item)), |item| {
                Ok(!text_is(self.function(item)?, "sum"))
            })?
        {
            return Ok(false);
        }
        // MC G5: beside a placeholder, HAVING's one line reads a sum.
        if (!self.reads.is_empty() || !self.slotted.is_empty())
            && !read.is_empty()
            && !try_any(&read, |item| {
                Ok(values.contains(item) && text_is(self.function(item)?, "sum"))
            })?
        {
            return Ok(false);
        }
        if keys.contains(&None) {
            return Ok(false);
        }
        let projection: &[Value] = match self.result {
            None => &[],
            Some(result) => items(result.get("projection")?)?,
        };
        if !try_all(projection, |item| {
            Ok(kind_eq(item, "read")?
                && names(
                    self.at(self.at(item)?.get("port")?)?.get("owner")?,
                    &self.terminal.address,
                ))
        })? {
            return Ok(false);
        }
        if !(limit.is_none()
            || matches!(limit, Value::Int(n) if *n >= 1)
                && keys
                    .first()
                    .is_some_and(|key| key.is_some_and(|key| values.contains(key))))
        {
            return Ok(false);
        }
        Ok(!(self
            .result
            .is_some_and(|result| matches!(result.get("distinct"), Ok(Value::Bool(true))))
            && try_any(values, |item| Ok(text_is(self.function(item)?, "avg")))?))
    }

    /// `tree(row, boolean)` of placeholders_law: `row` and the operations under its predicate,
    /// through Bool ones alone when `boolean`.
    fn tree(&self, row: Option<&'a Record>, boolean: bool) -> _Compiled<HashSet<&'a Address>> {
        let mut found = HashSet::new();
        let Some(row) = row else {
            return Ok(found);
        };
        found.insert(&row.address);
        let mut pending = vec![row.get("predicate")?];
        while let Some(node) = pending.pop() {
            let Some(address) = node.address().filter(|a| a.kind == "operation") else {
                continue;
            };
            if found.contains(address) {
                continue;
            }
            if boolean && !text_is(item(self.at(node)?.get("logical")?, 0)?, "Bool") {
                continue;
            }
            found.insert(address);
            pending.extend(items(self.at(node)?.get("operands")?)?);
        }
        Ok(found)
    }

    /// MC G5 (see the Python docstring).
    fn placeholders_law(&self) -> _Compiled<bool> {
        if self.parameters.is_empty() && self.slotted.is_empty() {
            return Ok(true);
        }
        let selected = match self.r#where {
            Some(address) => Some(self.at_address(address)?),
            None => None,
        };
        let mut plain = None;
        if self.inner.is_none() {
            for unit in &self.upper {
                if unit.address.kind == "row" && text_is(unit.get("stage")?, "where") {
                    plain = Some(*unit);
                    break;
                }
            }
        }
        let mut allowed = self.tree(selected, true)?;
        allowed.extend(self.tree(self.satisfying, false)?);
        let mut bound = self.tree(selected, false)?;
        bound.extend(self.tree(plain, false)?);
        let mut tags: HashMap<&Address, &Value> = HashMap::new();
        for (address, record) in &self.parameters {
            tags.insert(*address, record.get("tag")?);
        }
        let within = |held: Option<&Vec<&Address>>, set: &HashSet<&Address>| {
            held.is_some_and(|held| !held.is_empty() && held.iter().all(|a| set.contains(a)))
        };
        Ok(tags
            .values()
            .all(|tag| matches!(text_of(tag), Some("Bool" | "Int" | "Float" | "Text")))
            && try_all(&self.reads, |read| {
                let tag = self
                    .at_address(read)?
                    .get("parameter")?
                    .address()
                    .and_then(|address| tags.get(address));
                Ok(
                    tag.is_some_and(|tag| !tag.is_none() && !text_is(tag, "Float"))
                        && within(self.held.get(read), &allowed),
                )
            })?
            && self
                .slotted
                .iter()
                .all(|slot| within(slot.address().and_then(|a| self.held.get(a)), &bound)))
    }

    /// The tag and physical storage of the field a read of a marked port reads.
    fn physical(&self, address: &Value) -> _Compiled<Option<(&'a Value, pyvalue::json::Value)>> {
        if !self.field(address)? {
            return Ok(None);
        }
        let source = self.at(self.at(address)?.get("port")?)?.get("source")?;
        if source.is_none() || !kind_eq(source, "field")? {
            return Ok(None);
        }
        Ok(rec(self.records, source).ok().and_then(field_storage))
    }

    /// S15: the tag of a read of a marked port whose field's storage is its tag's carrier.
    fn carrier(&self, address: &Value) -> _Compiled<Option<&'a str>> {
        Ok(self.physical(address)?.and_then(|(tag, storage)| {
            let tag = text_of(tag)?;
            MYSQL_REMAINDER_CARRIERS
                .iter()
                .find(|(name, _)| *name == tag)
                .is_some_and(|(_, carrier)| json_dict_is(&storage, carrier))
                .then_some(tag)
        }))
    }

    /// E4: a read of a marked port of a `my_double` Float field, the port a source port or a
    /// WHERE row's port that reads one.
    fn double(&self, address: &Value) -> _Compiled<bool> {
        if !self.field(address)? {
            return Ok(false);
        }
        let mut source = self.at(self.at(address)?.get("port")?)?.get("source")?;
        if !source.is_none() && kind_eq(source, "read")? {
            source = self.at(self.at(source)?.get("port")?)?.get("source")?;
        }
        if source.is_none() || !kind_eq(source, "field")? {
            return Ok(false);
        }
        Ok(rec(self.records, source)
            .ok()
            .and_then(field_storage)
            .is_some_and(|(tag, storage)| {
                text_is(tag, "Float") && json_dict_is(&storage, &[("kind", "my_double")])
            }))
    }

    /// E4: a Float literal record, or a `-` operation over one.
    fn float_literal(&self, address: &'a Value) -> _Compiled<bool> {
        let record = self.at(address)?;
        let mut address = address;
        if kind_eq(address, "operation")?
            && record.get("operator")?.is_pair("unary", "-")
            && items(record.get("operands")?)?.len() == 1
        {
            address = item(record.get("operands")?, 0)?;
        }
        Ok(kind_eq(address, "literal")? && text_is(self.at(address)?.get("tag")?, "Float"))
    }
}
/// py: `_project/project_sql_emission_rows.py:2138`
/// Compiled replay's S01 operations, S02 aggregate values, S15 `%` and MC E4 Float
/// operations in their cells, from the records alone (see the Python docstring). A malformed
/// record graph raises as Python does (`Err`).
pub fn mysql_compiled_cells(
    records: &_CompiledRecords,
    entry: &Record,
) -> _Compiled<CompiledCells> {
    let empty = || -> _Compiled<CompiledCells> { Ok(CompiledCells::default()) };
    let owner = entry.get("declaration")?;
    let mut terminal = rec(records, entry.get("terminal")?)?;
    // MC G3: ORDER BY, LIMIT and DISTINCT are one result record over the projection row,
    // HAVING a row between it and its aggregate.
    let (mut result, mut satisfying) = (None, None);
    if terminal.address.kind == "result" {
        result = Some(terminal);
        terminal = rec(records, terminal.get("input")?)?;
    }
    if terminal.address.kind != "row" || !text_is(terminal.get("stage")?, "projection") {
        return empty();
    }
    let mut chain = vec![terminal];
    let mut current = rec(records, terminal.get("input")?)?;
    let row_of = |record: &Record, stage: &str| -> _Compiled<bool> {
        Ok(record.address.kind == "row" && text_is(record.get("stage")?, stage))
    };
    if row_of(current, "satisfying")? {
        satisfying = Some(current);
        current = rec(records, current.get("input")?)?;
    }
    if current.address.kind == "aggregate" {
        chain.push(current);
        current = rec(records, current.get("input")?)?;
    }
    let mut r#where = None;
    if row_of(current, "where")? {
        chain.push(current);
        r#where = Some(&current.address);
        current = rec(records, current.get("input")?)?;
    }
    let aggregated = chain
        .get(1)
        .is_some_and(|unit| unit.address.kind == "aggregate");
    let mut lets: Vec<&Address> = vec![];
    while aggregated && row_of(current, "let")? {
        chain.push(current);
        lets.push(&current.address);
        current = rec(records, current.get("input")?)?;
    }
    // MC G4, item 5: below the query's aggregate, the projection row of one upstream
    // declaration may stand over its own aggregate, WHERE row and `let` rows, over the source.
    let mut upper: Vec<&Record> = vec![];
    if aggregated && row_of(current, "projection")? && current.get("owner")? != owner {
        upper.push(current);
        current = rec(records, current.get("input")?)?;
        if current.address.kind == "aggregate" {
            upper.push(current);
            current = rec(records, current.get("input")?)?;
        }
        if row_of(current, "where")? {
            upper.push(current);
            current = rec(records, current.get("input")?)?;
        }
        while row_of(current, "let")? {
            upper.push(current);
            current = rec(records, current.get("input")?)?;
        }
    }
    // MC G6: or, in place of an upstream, a chain of the declaration's JOINs.
    let mut joins: Vec<&Record> = vec![];
    while upper.is_empty() && aggregated && current.address.kind == "join" {
        let uses = current.get("inputs")?;
        if !value_truthy(uses) || joins.contains(&current) {
            return empty();
        }
        joins.push(current);
        current = rec(records, rec(records, item(uses, 0)?)?.get("producer")?)?;
    }
    let clauses: Vec<&Record> = [satisfying, result].into_iter().flatten().collect();
    if current.address.kind != "source"
        || try_any(chain.iter().chain(&clauses).chain(&joins), |unit| {
            Ok(unit.get("owner")? != owner)
        })?
        || try_any(&upper, |unit| Ok(unit.get("owner")? != upper[0].get("owner")?))?
        || !clauses.is_empty() && !aggregated
        // MC G6: no G3 clause over JOIN rows.
        || !joins.is_empty() && (!clauses.is_empty() || !_mysql_compiled_joins(records, &joins)?)
    {
        return empty();
    }
    let units: HashSet<&Address> = chain
        .iter()
        .chain(&upper)
        .chain(&clauses)
        .chain(&joins)
        .map(|unit| &unit.address)
        .collect();
    // MC G6: the JOINs whose ports carry their inputs' fields.
    let joined: HashSet<&Address> = joins.iter().map(|unit| &unit.address).collect();
    // A row that carries a field: a WHERE or `let` row, or a plain upstream's projection.
    let carriers: HashSet<&Address> = chain
        .iter()
        .chain(&upper)
        .filter(|unit| unit.address.kind == "row" && unit.address != terminal.address)
        .map(|unit| &unit.address)
        .collect();
    let inner = upper
        .get(1)
        .filter(|unit| unit.address.kind == "aggregate")
        .copied();
    let mut marked: HashSet<&Address> = HashSet::new();
    let mut named: HashMap<&Address, Vec<&Address>> = HashMap::new();
    let mut slotted: HashSet<&Value> = HashSet::new();
    let mut parameters: HashMap<&Address, &Record> = HashMap::new();
    let mut reads: HashSet<&Address> = HashSet::new();
    let mut held: HashMap<&Address, Vec<&Address>> = HashMap::new();
    for (address, record) in records {
        let (address, record) = (&**address, &**record);
        let kind = address.kind.as_str();
        match kind {
            "slot" => {
                slotted.insert(record.get("literal")?);
                continue;
            }
            "native_use" => continue,
            // MC G5: a header parameter and each read of one.
            "parameter" => {
                parameters.insert(address, record);
                continue;
            }
            "parameter_read" => {
                reads.insert(address);
                continue;
            }
            _ => {}
        }
        if !_MYSQL_CELL_RECORDS.contains(&kind)
            && kind != "result"
            && !(!joined.is_empty() && matches!(kind, "join" | "join_value"))
            || matches!(kind, "row" | "aggregate" | "result" | "join") && !units.contains(address)
        {
            return empty();
        }
        if !matches!(kind, "requirement" | "port") {
            let mut pending: Vec<&Value> = record.values.iter().collect();
            while let Some(item) = pending.pop() {
                match item {
                    Value::Tuple(inner) => pending.extend(inner),
                    Value::Address(item) if item.kind == "operation" => {
                        named.entry(item).or_default().push(address);
                    }
                    Value::Address(item)
                        if matches!(item.kind.as_str(), "parameter_read" | "literal") =>
                    {
                        held.entry(item).or_default().push(address);
                    }
                    _ => {}
                }
            }
        }
        if kind == "port" {
            let (port_owner, port_source) = (record.get("owner")?, record.get("source")?);
            if kind_eq(port_owner, "source")?
                || among(port_owner, &carriers)
                    && !port_source.is_none()
                    && kind_eq(port_source, "read")?
                    && among(rec(records, port_source)?.get("port")?, &marked)
                // MC G6: a JOIN's port carries its input's through its value.
                || among(port_owner, &joined)
                    && !port_source.is_none()
                    && kind_eq(port_source, "join_value")?
                    && among(
                        rec(records, rec(records, port_source)?.get("input")?)?.get("port")?,
                        &marked,
                    )
            {
                marked.insert(address);
            }
        }
    }
    let walk = CellWalk {
        records,
        terminal,
        satisfying,
        result,
        r#where,
        lets,
        upper,
        inner,
        clauses,
        units: units.len(),
        marked,
        slotted,
        parameters,
        reads,
        held,
    };
    let terminal_values = items(terminal.get("values")?)?;
    let alone = |value: &Value| {
        value
            .address()
            .and_then(|address| named.get(address))
            .is_some_and(|users| users.len() == 1 && *users[0] == terminal.address)
    };
    if aggregated {
        let aggregate = chain[1];
        let both = || [Some(aggregate), walk.inner].into_iter().flatten();
        if !walk.lets.is_empty() && !_mysql_compiled_lets(records, &chain[2..], aggregate)?
            || !walk.placeholders_law()?
            // MC G6: no header parameter or bind-safe slot over JOIN rows.
            || !joins.is_empty() && (!walk.parameters.is_empty() || !walk.slotted.is_empty())
            // MC G7: beside a conditional sum, at either level, G2's cell alone.
            || try_any(both(), |unit| {
                try_any(items(unit.get("values")?)?, |value| {
                    Ok(text_is(walk.function(value)?, "filtered_sum"))
                })
            })? && (!walk.clauses.is_empty()
                || !walk.upper.is_empty()
                || !joins.is_empty()
                || !walk.parameters.is_empty()
                || !walk.reads.is_empty()
                || !walk.slotted.is_empty())
        {
            return empty();
        }
        let below = walk.satisfying.unwrap_or(aggregate);
        if !walk.law(aggregate, CellWalk::carried, !joins.is_empty())?
            || !walk.upstream_law(aggregate)?
            || !try_all(terminal_values, |value| {
                Ok(kind_eq(value, "read")?
                    && names(
                        walk.at(walk.at(value)?.get("port")?)?.get("owner")?,
                        &below.address,
                    ))
            })?
            || !walk.clauses_law(aggregate)?
        {
            return empty();
        }
        // mysql_sum_smallint, from the records (see the Python comment).
        let mut values: Vec<&Record> = vec![];
        for unit in both() {
            for value in items(unit.get("values")?)? {
                values.push(walk.at(value)?);
            }
        }
        if (try_any(both(), |unit| {
            try_any(items(unit.get("keys")?)?, |key| walk.smallint(key))
        })? || try_any(&values, |value| {
            Ok(
                matches!(text_of(value.get("function")?), Some("count" | "min"))
                    && match one_argument(value)? {
                        Some(argument) => walk.smallint(argument)?,
                        None => false,
                    },
            )
        })?) && (!walk.upper.is_empty()
            || !joins.is_empty()
            || !walk.lets.is_empty()
            || !walk.clauses.is_empty()
            || !walk.parameters.is_empty()
            || !walk.slotted.is_empty()
            || !walk.own_law(aggregate, CellWalk::field)?
            || !try_all(&values, |value| {
                let function = value.get("function")?;
                Ok(!matches!(text_of(function), Some("sum" | "filtered_sum"))
                    || text_is(function, "sum")
                        && match one_argument(value)? {
                            Some(argument) => walk.nullable_bigint(argument)?,
                            None => false,
                        })
            })?)
        {
            return empty();
        }
        let mut sums = address_set(walk.summed(aggregate, CellWalk::carried)?);
        if let Some(inner) = walk.inner {
            sums.extend(address_set(walk.summed(inner, CellWalk::field)?));
        }
        // MC G7: a conditional sum of a field under a G7 test.
        let mut tested = HashMap::new();
        let kind = |address: &Value| -> _Compiled<Option<String>> {
            if walk.field(address)? {
                walk.storage_kind(address)
            } else {
                Ok(None)
            }
        };
        for value in items(aggregate.get("values")?)? {
            let arguments = walk.at(value)?.get("arguments")?;
            if text_is(walk.function(value)?, "filtered_sum")
                && items(arguments)?.len() == 2
                && walk.field(item(arguments, 0)?)?
                && _mysql_compiled_test(records, item(arguments, 1)?, &kind, &mut tested)?
            {
                sums.extend(address_set([value]));
            }
        }
        return Ok((BTreeSet::new(), sums, BTreeSet::new(), BTreeSet::new()));
    }
    if !walk.parameters.is_empty() {
        return empty();
    }
    let selected: &[Value] = if walk.r#where.is_none() {
        terminal_values
    } else {
        &[]
    };
    if !walk.slotted.is_empty() {
        return empty();
    }
    let mut remainders: Vec<&Value> = vec![];
    for value in selected {
        let operation = if kind_eq(value, "operation")? {
            Some(walk.at(value)?)
        } else {
            None
        };
        let refused = match operation {
            None => walk.carrier(value)?.is_none(),
            Some(operation) => {
                !alone(value)
                    || !operation.get("operator")?.is_pair("binary", "%")
                    || {
                        let mut carriers: HashSet<Option<&str>> = HashSet::new();
                        for operand in items(operation.get("operands")?)? {
                            carriers.insert(walk.carrier(operand)?);
                        }
                        let tag = item(operation.get("logical")?, 0)?;
                        let expected = match tag {
                            Value::None => Some(None),
                            Value::Str(tag) => Some(Some(tag.as_str())),
                            _ => None,
                        };
                        expected.is_none_or(|expected| {
                            carriers.len() != 1 || !carriers.contains(&expected)
                        })
                    }
                    || items(operation.get("operands")?)?.len() != 2
            }
        };
        if refused {
            remainders.clear();
            break;
        }
        if operation.is_some() {
            remainders.push(value);
        }
    }
    let mut floats: Vec<&Value> = vec![];
    for value in terminal_values {
        let Some(operation) = (if kind_eq(value, "operation")? {
            Some(walk.at(value)?)
        } else {
            None
        }) else {
            continue;
        };
        let operator = operation.get("operator")?;
        let operands = operation.get("operands")?;
        if !alone(value) || !text_is(item(operation.get("logical")?, 0)?, "Float") {
            continue;
        }
        let Some((_, arity)) = _E4_COMPILED.iter().find(|(name, _)| {
            operator
                .tuple()
                .is_some_and(|o| o.len() == 2 && text_is(&o[0], name[0]) && text_is(&o[1], name[1]))
        }) else {
            continue;
        };
        if items(operands)?.len() as i64 != *arity {
            continue;
        }
        let mut doubles = 0;
        for operand in items(operands)? {
            doubles += usize::from(walk.double(operand)?);
        }
        if doubles == 1
            && try_all(items(operands)?, |operand| {
                Ok(walk.double(operand)? || walk.float_literal(operand)?)
            })?
        {
            floats.push(value);
        }
    }
    // MC E4 (C13-R1, mysql_float_select): beside field reads and E4 operations only.
    if !try_all(terminal_values, |value| {
        Ok(floats.contains(&value) || walk.field(value)?)
    })? {
        floats.clear();
    }
    let mut checked: Vec<&Value> = vec![];
    for value in terminal_values {
        if !alone(value) {
            continue;
        }
        let record = walk.at(value)?;
        let operator = record.get("operator")?;
        if !_MYSQL_CHECKED_OPERATORS
            .iter()
            .any(|name| operator.is_pair(name[0], name[1]))
        {
            continue;
        }
        let operands = record.get("operands")?;
        if value_truthy(operands) && try_all(items(operands)?, |item| walk.field(item))? {
            checked.push(value);
        }
    }
    Ok((
        address_set(checked),
        BTreeSet::new(),
        address_set(remainders),
        address_set(floats),
    ))
}

/// py: `_project/project_sql_emission_rows.py:3006`
/// MC G6, from the records: `joins`, from the last down, each `inner`, `left` or `right` with
/// no relationship equality, its inputs ordinals 0 and 1 (the joined one a source), and its
/// predicate a conjunction of one linking Int `==` at least and, unless `right`, `>`/`>=`
/// tests of a non-null Int port of the joined input with a non-negative Int literal.
pub fn _mysql_compiled_joins(records: &_CompiledRecords, joins: &[&Record]) -> _Compiled<bool> {
    for join in joins {
        let inputs = join.get("inputs")?;
        let mut uses = vec![];
        for r#use in items(inputs)? {
            uses.push(rec(records, r#use)?);
        }
        let kind = join.get("kind")?;
        if !text_of(kind).is_some_and(|kind| MYSQL_JOIN_KINDS.contains(&kind))
            || value_truthy(join.get("equalities")?)
            || join.get("predicate")?.is_none()
            || uses.len() != 2
            || *uses[0].get("ordinal")? != Value::Int(0)
            || *uses[1].get("ordinal")? != Value::Int(1)
            || !kind_eq(uses[1].get("producer")?, "source")?
        {
            return Ok(false);
        }
        let read = |address| _mysql_compiled_join_read(records, inputs, address);
        let mut linked = false;
        let mut pending = vec![join.get("predicate")?];
        while let Some(address) = pending.pop() {
            if !kind_eq(address, "operation")? {
                return Ok(false);
            }
            let operation = rec(records, address)?;
            let (operator, operands) = (operation.get("operator")?, operation.get("operands")?);
            if operator.is_pair("binary", "and") && items(operands)?.len() == 2 {
                pending.extend(items(operands)?);
                continue;
            }
            if !text_is(item(operator, 0)?, "comparison") || items(operands)?.len() != 2 {
                return Ok(false);
            }
            let (left, right) = (read(item(operands, 0)?)?, read(item(operands, 1)?)?);
            let comparison = item(operator, 1)?;
            if text_is(comparison, "==")
                && let (Some(left), Some(right)) = (left, right)
                && left.0 != right.0
            {
                linked = true;
                continue;
            }
            let literal = if kind_eq(item(operands, 1)?, "literal")? {
                Some(rec(records, item(operands, 1)?)?)
            } else {
                None
            };
            let holds = matches!(text_of(comparison), Some(">" | ">="))
                && !text_is(kind, "right")
                && left.is_some_and(|(side, nullable)| side == 1 && text_is(nullable, "non_null"))
                && match literal {
                    Some(literal) => {
                        text_is(literal.get("tag")?, "Int") && unsigned_int(literal.get("value")?)
                    }
                    None => false,
                };
            if !holds {
                return Ok(false);
            }
        }
        if !linked {
            return Ok(false);
        }
    }
    Ok(true)
}

/// `read(address)` of _mysql_compiled_joins: (side, nullability) of a read of an Int port of
/// one input, side 1 the joined input; or None.
fn _mysql_compiled_join_read<'a>(
    records: &'a _CompiledRecords,
    inputs: &Value,
    address: &Value,
) -> _Compiled<Option<(usize, &'a Value)>> {
    if !kind_eq(address, "read")? {
        return Ok(None);
    }
    let record = rec(records, address)?;
    let (r#use, port) = (record.get("use")?, record.get("port")?);
    let logical = rec(records, port)?.get("logical")?;
    let inputs = items(inputs)?;
    if !inputs.contains(r#use) || !items(rec(records, r#use)?.get("ports")?)?.contains(port) {
        return Ok(None);
    }
    let side = inputs
        .iter()
        .position(|input| input == r#use)
        .expect("a member");
    if !text_is(item(logical, 0)?, "Int") {
        return Ok(None);
    }
    Ok(Some((side, item(logical, 1)?)))
}

/// An aggregate value's one argument, when it has exactly one.
fn one_argument(value: &Record) -> _Compiled<Option<&Value>> {
    let arguments = items(value.get("arguments")?)?;
    Ok((arguments.len() == 1).then(|| &arguments[0]))
}

/// py: `_project/project_sql_emission_rows.py:3078`
/// MC G7, from the records: a conditional sum's test as mysql_sum_test reads it, `kind` the
/// physical storage kind of the field that a read of a marked port reads. `tested` remembers
/// each operation's verdict, False while it is being read.
pub fn _mysql_compiled_test(
    records: &_CompiledRecords,
    address: &Value,
    kind: &dyn Fn(&Value) -> _Compiled<Option<String>>,
    tested: &mut HashMap<Address, bool>,
) -> _Compiled<bool> {
    if !kind_eq(address, "operation")? {
        return Ok(kind(address)?.as_deref() == Some("my_bool01"));
    }
    let key = address.address().expect("an operation address").clone();
    if let Some(verdict) = tested.get(&key) {
        return Ok(*verdict);
    }
    tested.insert(key.clone(), false);
    let operation = rec(records, address)?;
    let (operator, operands) = (operation.get("operator")?, operation.get("operands")?);
    let verdict = if operator.is_pair("binary", "and") || operator.is_pair("binary", "or") {
        items(operands)?.len() == 2
            && try_all(items(operands)?, |item| {
                _mysql_compiled_test(records, item, kind, tested)
            })?
    } else if operator.is_pair("not", "not") || operator.is_pair("null_test", "is_null") {
        items(operands)?.len() == 1
            && (operator.is_pair("not", "not") || kind_eq(item(operands, 0)?, "read")?)
            && _mysql_compiled_test(records, item(operands, 0)?, kind, tested)?
    } else if operator.is_pair("comparison", ">") && items(operands)?.len() == 2 {
        let left = item(operands, 0)?;
        let mut right = item(operands, 1)?;
        if kind_eq(right, "operation")? {
            let negated = rec(records, right)?;
            if negated.get("operator")?.is_pair("unary", "-")
                && items(negated.get("operands")?)?.len() == 1
            {
                right = item(negated.get("operands")?, 0)?;
            }
        }
        matches!(kind(left)?.as_deref(), Some("my_bigint" | "my_int"))
            && kind_eq(right, "literal")?
            && text_is(rec(records, right)?.get("tag")?, "Int")
            && unsigned_int(rec(records, right)?.get("value")?)
    } else {
        false
    };
    tested.insert(key, verdict);
    Ok(verdict)
}

/// py: `_project/project_sql_emission_rows.py:3123`
/// MC G1, from the records: below `aggregate` (`rows`, from it down), the last port of each
/// `let` row is its value and every other port of a row carries its input's; every reference
/// to a read of a derived port is a carry's source or a sum argument of `aggregate`, and each
/// value is read at least once so.
pub fn _mysql_compiled_lets(
    records: &_CompiledRecords,
    rows: &[&Record],
    aggregate: &Record,
) -> _Compiled<bool> {
    let mut derived: HashMap<&Value, &Value> = HashMap::new();
    let mut carries: HashSet<&Address> = HashSet::new();
    let mut values: HashSet<&Value> = HashSet::new();
    for unit in rows.iter().rev() {
        let mut outputs = items(unit.get("outputs")?)?;
        if text_is(unit.get("stage")?, "let")
            && let Some((last, rest)) = outputs.split_last()
        {
            values.insert(last);
            derived.insert(last, last);
            outputs = rest;
        }
        for port in outputs {
            let source = rec(records, port)?.get("source")?;
            let origin = if kind_is_of(source, "read") {
                derived.get(rec(records, source)?.get("port")?).copied()
            } else {
                None
            };
            if let Some(origin) = origin {
                derived.insert(port, origin);
                carries.extend(port.address());
            }
        }
    }
    let mut sums: HashSet<&Address> = HashSet::new();
    for value in items(aggregate.get("values")?)? {
        if text_is(rec(records, value)?.get("function")?, "sum") {
            sums.extend(value.address());
        }
    }
    let chain: HashSet<&Address> = rows.iter().map(|unit| &unit.address).collect();
    let mut used: HashSet<&Value> = HashSet::new();
    for (address, record) in records {
        if matches!(address.kind.as_str(), "read" | "requirement") {
            continue;
        }
        let mut pending: Vec<&Value> = if chain.contains(&**address) {
            vec![record.get("predicate")?]
        } else {
            record.values.iter().collect()
        };
        while let Some(item) = pending.pop() {
            match item {
                Value::Tuple(inner) => pending.extend(inner),
                Value::Address(read) if read.kind == "read" => {
                    let port = rec(records, item)?.get("port")?;
                    let Some(origin) = derived.get(port) else {
                        continue;
                    };
                    if sums.contains(&**address) && items(record.get("arguments")?)?.contains(item)
                    {
                        used.insert(origin);
                    } else if !(carries.contains(&**address) && record.get("source")? == item) {
                        return Ok(false);
                    }
                }
                _ => {}
            }
        }
    }
    Ok(used == values)
}

/// py: `_project/project_sql_emission_rows.py:3184`
#[allow(non_snake_case)] // the Python set, as its membership test
pub fn E4B_JOIN_PLAN_TABLES(name: &str) -> bool {
    _MYSQL_CELL_PLAN_TABLES.contains(&name)
        || ["joins", "join_inputs", "join_ports", "join_tails"].contains(&name)
}

/// py: `_project/project_sql_emission_rows.py:3190`
pub const E4B_JOIN_AUTHORED: &[&str] = &[
    "span",
    "name",
    "from_clause",
    "where_clause",
    "select_items",
    "join_clauses",
];

/// py: `_project/project_sql_emission_rows.py:3195`
/// P9: one INNER or LEFT JOIN of two sources of the statement's own module under one WHERE
/// at most and a projection, whose SELECT items are joined field reads or E4B operations over
/// them (see the Python docstring).
pub fn _mysql_float_join_statement(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    authored: NodeId,
    module: &std::sync::Arc<ProjectLogicalModule>,
) -> PlanCells {
    use pietto_plan::py::ProjectSQLBoundaryOrProjectSQLJoinTail as Boundary;
    let _frame = crate::frames::enter("_mysql_float_join_statement");
    let Some(body) = authored_body(ast, authored) else {
        return PlanCells::new();
    };
    let kinds: Vec<Stage> = plan.blocks.iter().map(|block| block.kind).collect();
    let expected: Vec<Stage> = std::iter::repeat_n(Stage::Where, plan.filters.len())
        .chain([Stage::Projection])
        .collect();
    // Python's generator expressions over the sources and the fields; the first definition
    // field the last one stops at, a clause, compares through its `__eq__`.
    if plan.joins.len() == 1
        && matches!(plan.joins[0].kind.value(), "inner" | "left")
        && plan.sources.len() == 2
    {
        crate::frames::peak(&["<genexpr>"]);
        if plan
            .sources
            .iter()
            .all(|binding| std::sync::Arc::ptr_eq(&binding.module, module))
            && !plan_tables(plan)
                .iter()
                .any(|(name, held)| *held && !E4B_JOIN_PLAN_TABLES(name))
            && body
                .set
                .iter()
                .find(|name| !E4B_JOIN_AUTHORED.contains(name))
                .is_some_and(|name| E4B_OTHER_CLAUSES.contains(name))
        {
            crate::frames::peak(&["<genexpr>", "__eq__"]);
        }
    }
    if plan.joins.len() != 1
        || !matches!(plan.joins[0].kind.value(), "inner" | "left")
        || plan.sources.len() != 2
        || plan
            .sources
            .iter()
            .any(|binding| !std::sync::Arc::ptr_eq(&binding.module, module))
        || plan_tables(plan)
            .iter()
            .any(|(name, held)| *held && !E4B_JOIN_PLAN_TABLES(name))
        || body
            .set
            .iter()
            .any(|name| !E4B_JOIN_AUTHORED.contains(name))
        || kinds != expected
        || plan
            .blocks
            .iter()
            .any(|block| !matches!(block.boundary, Boundary::ProjectSQLJoinTail(_)))
    {
        return PlanCells::new();
    }
    let node = |reference: &std::sync::Arc<ProjectSQLPlanRef>| {
        let _frame = crate::frames::enter("node");
        crate::frames::peak(&["_planned"]);
        _planned(plan, reference)
    };
    let field = |expression: Option<&PlanExpr>| {
        let _frame = crate::frames::enter("field");
        matches!(expression, Some(e @ PlanExpr::ProjectSQLJoinedReference(_))
            if { crate::frames::peak(&["value_tag"]); value_tag(e).as_deref() == Some("Float") })
    };
    let literal = |expression: Option<&PlanExpr>| {
        let _frame = crate::frames::enter("literal");
        let resolved = match expression {
            Some(PlanExpr::ProjectSQLUnary(unary)) if ast.get(unary.expression).operator == "-" => {
                crate::frames::peak(&["node", "_planned"]);
                _planned(plan, &unary.operand)
            }
            other => other,
        };
        if matches!(resolved, Some(PlanExpr::ProjectSQLLiteral(_))) {
            crate::frames::peak(&["value_tag"]);
        }
        float_literal(ast, plan, expression)
    };
    let arithmetic = |expression: Option<&PlanExpr>| {
        let _frame = crate::frames::enter("arithmetic");
        e4_kind(expression).is_some_and(|kind| {
            let expression = expression.expect("kinded");
            e4_operator(ast, expression, kind)
                && {
                    crate::frames::peak(&["value_tag"]);
                    value_tag(expression).as_deref() == Some("Float")
                }
                && !literal(Some(expression))
        })
    };
    // A comparison by `operator` of a field of each JOIN input, both of one tag in `tags`.
    let pair = |expression: Option<&PlanExpr>, operator: &str, tags: &[&str]| {
        let _frame = crate::frames::enter("pair");
        let Some(PlanExpr::ProjectSQLComparison(comparison)) = expression else {
            return false;
        };
        if ast.get(comparison.expression).operator != operator {
            return false;
        }
        let sides = [node(&comparison.left), node(&comparison.right)];
        // `next(<genexpr>)` per side, then `all(<genexpr>)` and `value_tag`.
        crate::frames::peak(&["<genexpr>"]);
        let inputs: Vec<Option<&std::sync::Arc<ProjectSQLPlanRef>>> = sides
            .iter()
            .map(|side| {
                let port = side.and_then(|side| {
                    crate::_project::project_sql_emission_scopes::expression_port(side)
                });
                plan.join_ports
                    .iter()
                    .find(|item| port.is_some_and(|port| std::sync::Arc::ptr_eq(&item.r#ref, port)))
                    .and_then(|item| item.input.as_ref())
            })
            .collect();
        let tag = sides[0].and_then(value_tag);
        if !sides
            .iter()
            .all(|side| matches!(side, Some(PlanExpr::ProjectSQLMatchReference(_))))
        {
            return false;
        }
        let (Some(left), Some(right)) = (inputs[0], inputs[1]) else {
            return false;
        };
        !std::sync::Arc::ptr_eq(left, right)
            && tag == sides[1].and_then(value_tag)
            && tag.as_deref().is_some_and(|tag| tags.contains(&tag))
    };
    let float_key = |expression: Option<&PlanExpr>| {
        let _frame = crate::frames::enter("float_key");
        match expression {
            Some(PlanExpr::ProjectSQLUnary(unary))
                if ast.get(unary.expression).operator == "not" =>
            {
                plan.joins[0].kind.value() == "inner"
                    && pair(node(&unary.operand), "!=", &["Float"])
            }
            _ => pair(expression, "==", &["Float"]),
        }
    };
    let on = plan.joins[0].on.as_ref().and_then(&node);
    if !(pair(on, "==", &["Int", "Text"])
        || plan.filters.is_empty()
            && (float_key(on)
                || matches!(on, Some(PlanExpr::ProjectSQLBinary(binary))
                    if ast.get(binary.expression).operator == "and"
                        && float_key(node(&binary.left))
                        && pair(node(&binary.right), "==", &["Text"]))))
    {
        return PlanCells::new();
    }
    let mut cells = PlanCells::new();
    for projection in &plan.projections {
        let Some(expression) = node(&projection.expression) else {
            return PlanCells::new();
        };
        if let PlanExpr::ProjectSQLJoinedReference(_) = expression {
            continue;
        }
        let operands: Vec<Option<&PlanExpr>> = match expression {
            PlanExpr::ProjectSQLBinary(binary) => vec![node(&binary.left), node(&binary.right)],
            PlanExpr::ProjectSQLUnary(unary) => vec![node(&unary.operand)],
            // `getattr(expression, "operand", None)`: no arithmetic, so refused below.
            _ => vec![None],
        };
        let fields = operands.iter().filter(|o| field(**o)).count();
        if !(arithmetic(Some(expression))
            && crate::frames::genexpr(|| operands.iter().all(|o| field(*o) || literal(*o)))
            && (fields == 1 && (operands.len() == 2 || !literal(operands[0]))
                || fields == 2
                    && matches!(plan_operator(ast, Some(expression)), Some("+" | "*"))
                    && plan.filters.is_empty()))
        {
            return PlanCells::new();
        }
        cells.insert(expression.r#ref().clone());
    }
    if cells.is_empty()
        || crate::frames::genexpr(|| {
            plan.expressions
                .iter()
                .any(|item| arithmetic(Some(item)) && !cells.contains(item.r#ref()))
        })
    {
        return PlanCells::new();
    }
    cells
}

/// py: `_project/project_sql_emission_rows.py:3356`
/// Keyed by (`let` rows, WHERE shape, whether items are E4B operations, ORDER BY keys).
#[allow(clippy::type_complexity)] // the Python dict's tuple keys
pub const _E4B_COMPILED_SHAPES: &[((i64, Option<&str>, bool, i64), &str)] = &[
    ((0, None, true, 0), "item"),
    ((1, None, false, 0), "let"),
    ((2, None, false, 0), "let2"),
    ((0, Some("operation"), false, 0), "where"),
    ((1, Some("let"), false, 0), "where-let"),
    ((0, Some("operation"), true, 0), "where-item"),
    ((1, None, false, 1), "order"),
    ((1, Some("let"), false, 1), "order-where"),
    ((2, None, false, 2), "order2"),
];

/// py: `_project/project_sql_emission_rows.py:3367`
pub const _E4B_COMPILED_WIDE_SHAPES: &[&str] = &["item", "let", "where", "order"];

/// py: `_project/project_sql_emission_rows.py:3368`
pub const _E4B_COMPILED_COMPARISONS: &[&str] = &["<", "<=", ">", ">=", "==", "!="];

/// py: `_project/project_sql_emission_rows.py:3373`
pub const _E4B_COMPILED_RECORDS: &[&str] = &["result", "parameter", "parameter_read", "native_use"];

/// The state that `mysql_compiled_float_statement`'s nested functions close over.
struct FloatWalk<'a> {
    records: &'a _CompiledRecords,
    steps: usize,
    units: HashSet<&'a Address>,
    named: HashMap<&'a Address, Vec<&'a Address>>,
}

/// What a read carries (`traced`): a source field, a row's computed operation, or an
/// aggregate holder.
#[derive(Clone, Copy)]
enum Traced<'a> {
    Field(&'a Value),
    Operation(&'a Value),
    Aggregate,
}

impl<'a> FloatWalk<'a> {
    fn at(&self, value: &Value) -> _Compiled<&'a Record> {
        rec(self.records, value)
    }

    /// `named.get(address) == [holder]`.
    fn alone(&self, address: &Value, holder: &Address) -> bool {
        address
            .address()
            .and_then(|address| self.named.get(address))
            .is_some_and(|users| users.len() == 1 && users[0] == holder)
    }

    fn traced(&self, address: &'a Value) -> _Compiled<Option<Traced<'a>>> {
        let mut address = address;
        for _ in 0..=self.steps {
            if !kind_eq(address, "read")? {
                return Ok(None);
            }
            let port = self.at(self.at(address)?.get("port")?)?;
            let (source, holder) = (port.get("source")?, port.get("owner")?);
            if kind_eq(holder, "source")? {
                return Ok(kind_eq(source, "field")?.then_some(Traced::Field(source)));
            }
            if !among(holder, &self.units) || source.is_none() {
                return Ok(None);
            }
            if kind_eq(holder, "aggregate")? {
                return Ok(Some(Traced::Aggregate));
            }
            if !kind_eq(source, "read")? {
                return Ok(kind_eq(source, "operation")?.then_some(Traced::Operation(source)));
            }
            address = source;
        }
        Ok(None)
    }

    /// The field's `logical` and loaded physical storage, for a read that carries a field.
    fn field_logical(
        &self,
        address: &'a Value,
    ) -> _Compiled<Option<(&'a Value, pyvalue::json::Value)>> {
        let Some(Traced::Field(field)) = self.traced(address)? else {
            return Ok(None);
        };
        let Ok(record) = self.at(field) else {
            return Ok(None);
        };
        let Ok(Value::Str(physical)) = record.get("physical") else {
            return Ok(None);
        };
        let Some(storage) =
            json_value(physical).and_then(|loaded| object_get(&loaded, "storage").cloned())
        else {
            return Ok(None);
        };
        Ok(Some((record.get("logical")?, storage)))
    }

    fn double(&self, address: &'a Value) -> _Compiled<bool> {
        let Some((logical, storage)) = self.field_logical(address)? else {
            return Ok(false);
        };
        Ok(text_is(item(logical, 0)?, "Float") && json_dict_is(&storage, &[("kind", "my_double")]))
    }

    /// A read of a Float header parameter.
    fn parameter(&self, address: &Value) -> _Compiled<bool> {
        Ok(kind_eq(address, "parameter_read")?
            && text_is(
                self.at(self.at(address)?.get("parameter")?)?.get("tag")?,
                "Float",
            ))
    }

    fn float_literal(&self, address: &'a Value) -> _Compiled<bool> {
        let record = self.at(address)?;
        let mut address = address;
        if kind_eq(address, "operation")?
            && record.get("operator")?.is_pair("unary", "-")
            && items(record.get("operands")?)?.len() == 1
        {
            address = item(record.get("operands")?, 0)?;
        }
        Ok(kind_eq(address, "literal")? && text_is(self.at(address)?.get("tag")?, "Float"))
    }

    /// "narrow", "fields", "nested" or "parameter" for an E4B operation, else None.
    fn operation(
        &self,
        address: &'a Value,
        holder: &Address,
        inner: bool,
    ) -> _Compiled<Option<&'static str>> {
        if !kind_eq(address, "operation")? || !self.alone(address, holder) {
            return Ok(None);
        }
        let own = address.address().expect("an operation");
        let record = self.at(address)?;
        let operands = items(record.get("operands")?)?;
        let operator = record.get("operator")?;
        let arity = _E4_COMPILED
            .iter()
            .find(|(name, _)| operator.is_pair(name[0], name[1]))
            .map(|(_, arity)| *arity);
        if !text_is(item(record.get("logical")?, 0)?, "Float")
            || arity != Some(operands.len() as i64)
        {
            return Ok(None);
        }
        let mut nested: Vec<&Value> = vec![];
        if !inner {
            for operand in operands {
                if self.operation(operand, own, true)?.is_some() {
                    nested.push(operand);
                }
            }
        }
        let mut others: Vec<&Value> = vec![];
        for operand in operands {
            if !self.double(operand)? && !nested.contains(&operand) {
                others.push(operand);
            }
        }
        if nested.len() > 1
            || nested.is_empty() && !try_any(operands, |operand| self.double(operand))?
            || try_any(&others, |operand| {
                Ok(operator.is_pair("unary", "-")
                    || !self.float_literal(operand)? && !self.parameter(operand)?)
            })?
        {
            return Ok(None);
        }
        if try_any(operands, |operand| self.parameter(operand))? {
            // P7: beside a field only. shortcut: as emission's, `*` beside a parameter stays
            // refused until a parameter's reads may repeat under MC.05's guard.
            if !nested.is_empty() || operator.is_pair("binary", "*") {
                return Ok(None);
            }
            return Ok(Some("parameter"));
        }
        if let Some(first) = nested.first() {
            // P7: an operation beside a parameter nests under a `-` only.
            if !operator.is_pair("unary", "-")
                && self.operation(first, own, true)? == Some("parameter")
            {
                return Ok(None);
            }
            return Ok(Some("nested"));
        }
        let mut doubles = 0;
        for operand in operands {
            doubles += usize::from(self.double(operand)?);
        }
        Ok(Some(if doubles == 2 { "fields" } else { "narrow" }))
    }

    fn leaves(&self, address: &'a Value, found: &mut Vec<&'a Value>) -> _Compiled<()> {
        let own = address.address().ok_or(SchemaError::Python("KeyError"))?;
        for operand in items(self.at(address)?.get("operands")?)? {
            if kind_eq(operand, "operation")? && self.operation(operand, own, true)?.is_some() {
                self.leaves(operand, found)?;
            } else if self.double(operand)? || self.parameter(operand)? {
                found.push(operand);
            }
        }
        Ok(())
    }

    fn nullable(&self, address: &'a Value) -> _Compiled<bool> {
        if kind_eq(address, "parameter_read")? {
            return Ok(matches!(
                self.at(self.at(address)?.get("parameter")?)?
                    .get("nullable")?,
                Value::Bool(true)
            ));
        }
        Ok(match self.field_logical(address)? {
            Some((logical, _)) => text_is(item(logical, 1)?, "nullable"),
            None => false,
        })
    }

    /// `admit(address, holder, counted)`: the operation's kind, its cells and (not `counted`) kind
    /// recorded.
    fn admit(
        &self,
        address: &'a Value,
        holder: &Address,
        cells: &mut HashSet<&'a Value>,
        kinds: &mut HashSet<&'static str>,
        counted: bool,
    ) -> _Compiled<Option<&'static str>> {
        let mut kind = self.operation(address, holder, false)?;
        if kind.is_some() {
            let mut leaves = vec![];
            self.leaves(address, &mut leaves)?;
            let (mut holds, mut any_nullable) = (false, None);
            for leaf in &leaves {
                if kind_eq(leaf, "parameter_read")? {
                    continue;
                }
                let own = self.nullable(leaf)?;
                let any = match any_nullable {
                    Some(any) => any,
                    None => *any_nullable.insert(try_any(&leaves, |leaf| self.nullable(leaf))?),
                };
                if own == any {
                    holds = true;
                    break;
                }
            }
            // No field operand has the value's nullability (the MC E4B law comment above
            // E4B_PLAN_TABLES, (4)).
            if !holds {
                kind = None;
            }
        }
        if let Some(kind) = kind {
            cells.insert(address);
            let own = address.address().expect("an operation");
            for operand in items(self.at(address)?.get("operands")?)? {
                if self.operation(operand, own, true)?.is_some() {
                    cells.insert(operand);
                }
            }
            // A `count` argument of any kind stands in either P6 shape.
            if !counted {
                kinds.insert(kind);
            }
        }
        Ok(kind)
    }

    fn value(&self, address: &'a Value) -> _Compiled<Option<&'a Value>> {
        Ok(match self.traced(address)? {
            Some(Traced::Operation(operation)) => Some(operation),
            _ => None,
        })
    }
}

/// py: `_project/project_sql_emission_rows.py:3378`
/// Compiled replay's MC E4B operations in their cells, inner ones included, from the records
/// alone, as emission derives them from the plan (mysql_float_statement; see the Python
/// docstring).
pub fn mysql_compiled_float_statement(
    records: &_CompiledRecords,
    entry: &Record,
) -> _Compiled<BTreeSet<Address>> {
    let empty = || -> _Compiled<BTreeSet<Address>> { Ok(BTreeSet::new()) };
    let owner = entry.get("declaration")?;
    let mut current = rec(records, entry.get("terminal")?)?;
    let mut order: &[Value] = &[];
    if current.address.kind == "result" {
        if current.get("owner")? != owner
            || !matches!(current.get("distinct")?, Value::Bool(false))
            || !current.get("limit")?.is_none()
            || !current.get("limit_literal")?.is_none()
            || !value_truthy(current.get("ordering")?)
        {
            return empty();
        }
        order = items(current.get("ordering")?)?;
        current = rec(records, current.get("input")?)?;
    }
    let mut chain: Vec<&Record> = vec![];
    while matches!(current.address.kind.as_str(), "row" | "aggregate") && !chain.contains(&current)
    {
        chain.push(current);
        current = rec(records, current.get("input")?)?;
    }
    chain.reverse();
    let mut stages: Vec<&str> = vec![];
    for unit in &chain {
        stages.push(if unit.address.kind == "row" {
            // A stage that is not a str equals none of the expected ones.
            text_of(unit.get("stage")?).unwrap_or("\0")
        } else {
            "aggregate"
        });
    }
    let count = |stage: &str| stages.iter().filter(|item| **item == stage).count();
    let (lets, r#where, grouped) = (count("let"), count("where"), count("aggregate"));
    let mut units: HashSet<&Address> = chain.iter().map(|unit| &unit.address).collect();
    units.extend(entry.get("terminal")?.address());
    let expected: Vec<&str> = std::iter::repeat_n("let", lets)
        .chain(std::iter::repeat_n("where", r#where))
        .chain(std::iter::repeat_n("aggregate", grouped))
        .chain(["projection"])
        .collect();
    if current.address.kind != "source"
        || stages != expected
        || r#where > 1
        || grouped > 1
        || grouped > 0 && !order.is_empty()
        || try_any(&chain, |unit| Ok(unit.get("owner")? != owner))?
    {
        return empty();
    }
    let mut named: HashMap<&Address, Vec<&Address>> = HashMap::new();
    for (address, record) in records {
        let (address, record) = (&**address, &**record);
        let kind = address.kind.as_str();
        if !_MYSQL_CELL_RECORDS.contains(&kind) && !_E4B_COMPILED_RECORDS.contains(&kind)
            || matches!(kind, "row" | "aggregate" | "result") && !units.contains(address)
        {
            return empty();
        }
        if !matches!(kind, "requirement" | "port") {
            let mut pending: Vec<&Value> = record.values.iter().collect();
            while let Some(item) = pending.pop() {
                match item {
                    Value::Tuple(inner) => pending.extend(inner),
                    Value::Address(item) if item.kind == "operation" => {
                        named.entry(item).or_default().push(address);
                    }
                    _ => {}
                }
            }
        }
    }
    let walk = FloatWalk {
        records,
        steps: chain.len(),
        units,
        named,
    };
    let mut cells: HashSet<&Value> = HashSet::new();
    let mut kinds: HashSet<&'static str> = HashSet::new();
    let mut carried: HashSet<&Value> = HashSet::new();
    for unit in &chain[..lets] {
        let mut computed: Vec<&Value> = vec![];
        for value in items(unit.get("values")?)? {
            if !kind_eq(value, "read")? {
                computed.push(value);
            }
        }
        if computed.len() != 1
            || walk
                .admit(computed[0], &unit.address, &mut cells, &mut kinds, false)?
                .is_none()
        {
            return empty();
        }
        carried.insert(computed[0]);
    }
    let (mut read, mut filtered): (HashSet<&Value>, HashSet<&Value>) = Default::default();
    let mut shape: Option<&str> = None;
    for unit in &chain[lets..lets + r#where] {
        let mut predicate = unit.get("predicate")?;
        let mut holder = &unit.address;
        if !predicate.is_none() && kind_eq(predicate, "operation")? {
            let negation = rec(records, predicate)?;
            if negation.get("operator")?.is_pair("not", "not")
                && items(negation.get("operands")?)?.len() == 1
            {
                holder = predicate.address().expect("an operation");
                predicate = item(negation.get("operands")?, 0)?;
            }
        }
        if predicate.is_none()
            || !kind_eq(predicate, "operation")?
            || !walk.alone(predicate, holder)
        {
            return empty();
        }
        let compared = rec(records, predicate)?;
        let operator = compared.get("operator")?;
        if !_E4B_COMPILED_COMPARISONS
            .iter()
            .any(|comparison| operator.is_pair("comparison", comparison))
            || items(compared.get("operands")?)?.len() != 2
            || try_any(items(unit.get("values")?)?, |value| {
                Ok(!kind_eq(value, "read")?)
            })?
        {
            return empty();
        }
        let mut others: Vec<&Value> = vec![];
        for operand in items(rec(records, predicate)?.get("operands")?)? {
            if !walk.float_literal(operand)? {
                others.push(operand);
            }
        }
        if others.len() != 1 {
            return empty();
        }
        if let Some(value) = walk
            .value(others[0])?
            .filter(|value| carried.contains(value))
        {
            filtered.insert(value);
            shape = Some("let");
        } else if walk
            .admit(
                others[0],
                predicate.address().expect("an operation"),
                &mut cells,
                &mut kinds,
                false,
            )?
            .is_some()
        {
            shape = Some("operation");
        } else {
            return empty();
        }
    }
    let mut selected_items = false;
    let last = chain.last().expect("a projection");
    for value in items(last.get("values")?)? {
        let found = walk.traced(value)?;
        if grouped > 0 {
            if !matches!(found, Some(Traced::Aggregate)) {
                return empty();
            }
        } else if let Some(carry) = walk.value(value)?.filter(|carry| carried.contains(carry)) {
            read.insert(carry);
        } else if walk
            .admit(value, &last.address, &mut cells, &mut kinds, false)?
            .is_some()
        {
            selected_items = true;
        } else if !matches!(found, Some(Traced::Field(_))) {
            return empty();
        }
    }
    for unit in &chain[lets + r#where..lets + r#where + grouped] {
        let mut keyed: HashSet<&Value> = HashSet::new();
        for key in items(unit.get("keys")?)? {
            keyed.extend(walk.value(key)?);
        }
        if !unit.get("risk_law")?.is_none()
            || !keyed.is_subset(&carried)
            || !try_all(items(unit.get("keys")?)?, |key| {
                Ok(matches!(
                    walk.traced(key)?,
                    Some(Traced::Field(_) | Traced::Operation(_))
                ))
            })?
        {
            return empty();
        }
        if lets > 0 {
            // P8: computed `let` keys of narrow operations in S07's shape.
            if r#where > 0
                || keyed != carried
                || kinds.iter().any(|kind| *kind != "narrow")
                || try_any(items(unit.get("values")?)?, |value| {
                    let aggregate = rec(records, value)?;
                    Ok(!text_is(aggregate.get("function")?, "count")
                        || value_truthy(aggregate.get("arguments")?))
                })?
            {
                return empty();
            }
            read.extend(keyed);
            continue;
        }
        for value in items(unit.get("values")?)? {
            let aggregate = rec(records, value)?;
            let arguments = aggregate.get("arguments")?;
            // P6, as emission's: such an operation, of a nullable value or not; a parameter
            // beside it stays refused (P7, below).
            if !text_is(aggregate.get("function")?, "count")
                || !matches!(aggregate.get("order_by")?, Value::Tuple(items) if items.is_empty())
                || !kind_eq(value, "aggregate_value")?
                || items(arguments)?.len() != 1
                || walk
                    .admit(
                        item(arguments, 0)?,
                        value.address().expect("an aggregate value"),
                        &mut cells,
                        &mut kinds,
                        true,
                    )?
                    .is_none()
            {
                return empty();
            }
            selected_items = true;
        }
    }
    for entry in order {
        if super::project_sql_emission_results::compiled_order_key(entry)?.is_some() {
            return empty();
        }
        let [key, _] = items(entry)? else {
            return Err(SchemaError::Python("ValueError"));
        };
        let Some(carry) = walk.value(key)?.filter(|carry| carried.contains(carry)) else {
            return empty();
        };
        read.insert(carry);
    }
    let reads: Vec<&Address> = records
        .keys()
        .map(|address| &**address)
        .filter(|address| address.kind == "parameter_read")
        .collect();
    let headers = records
        .keys()
        .filter(|address| address.kind == "parameter")
        .count();
    let mut refused = false;
    for record in records.values() {
        if record.address.kind == "native_use" && !kind_eq(record.get("slot")?, "parameter_read")? {
            refused = true;
            break;
        }
    }
    if refused
        || !reads.is_empty() && grouped > 0
        || !try_all(&reads, |read| {
            let read = Value::Address((*read).clone());
            if !walk.parameter(&read)? {
                return Ok(false);
            }
            let mut uses = 0;
            for cell in &cells {
                uses += items(rec(records, cell)?.get("operands")?)?
                    .iter()
                    .filter(|operand| **operand == read)
                    .count();
            }
            // P7: the read is one operand of one operation, its one use.
            Ok(uses == 1)
        })?
        || headers > 0 && reads.is_empty()
        // P7: the one header parameter, read once.
        || reads.len() > 1
        || headers > 1
    {
        return empty();
    }
    let name = _E4B_COMPILED_SHAPES
        .iter()
        .find(|(key, _)| *key == (lets as i64, shape, selected_items, order.len() as i64))
        .map(|(_, name)| *name);
    let Some(name) = name else {
        return empty();
    };
    if !carried
        .iter()
        .all(|value| read.contains(value) || filtered.contains(value))
        || r#where > 0 && filtered != carried
        || kinds.iter().any(|kind| *kind != "narrow") && !_E4B_COMPILED_WIDE_SHAPES.contains(&name)
    {
        return empty();
    }
    Ok(address_set(cells))
}

/// The state that `mysql_compiled_float_join_statement`'s nested functions close over.
struct FloatJoinWalk<'a> {
    records: &'a _CompiledRecords,
    join: &'a Record,
    units: HashSet<&'a Address>,
}

impl<'a> FloatJoinWalk<'a> {
    fn at(&self, value: &Value) -> _Compiled<&'a Record> {
        rec(self.records, value)
    }

    /// A comparison by `operator` of reads of a field of each JOIN input, both of one tag in
    /// `tags`.
    fn pair(&self, address: Option<&Value>, operator: &str, tags: &[&str]) -> _Compiled<bool> {
        let Some(address) = address.filter(|address| !address.is_none()) else {
            return Ok(false);
        };
        if !kind_eq(address, "operation")?
            || !self
                .at(address)?
                .get("operator")?
                .is_pair("comparison", operator)
        {
            return Ok(false);
        }
        let operands = items(self.at(address)?.get("operands")?)?;
        if operands.len() != 2 || try_any(operands, |item| Ok(!kind_eq(item, "read")?))? {
            return Ok(false);
        }
        let mut uses = vec![];
        let mut tags_of = vec![];
        for operand in operands {
            uses.push(self.at(operand)?.get("use")?);
        }
        for operand in operands {
            tags_of.push(item(
                self.at(self.at(operand)?.get("port")?)?.get("logical")?,
                0,
            )?);
        }
        let inputs: HashSet<&Value> = items(self.join.get("inputs")?)?.iter().collect();
        let used: HashSet<&Value> = uses.iter().copied().collect();
        Ok(used == inputs
            && uses[0] != uses[1]
            && tags_of[0] == tags_of[1]
            && text_of(tags_of[0]).is_some_and(|tag| tags.contains(&tag)))
    }

    fn float_key(&self, address: Option<&Value>) -> _Compiled<bool> {
        if let Some(address) = address.filter(|address| !address.is_none())
            && kind_eq(address, "operation")?
        {
            let negation = self.at(address)?;
            if negation.get("operator")?.is_pair("not", "not")
                && items(negation.get("operands")?)?.len() == 1
            {
                return Ok(text_is(self.join.get("kind")?, "inner")
                    && self.pair(Some(item(negation.get("operands")?, 0)?), "!=", &["Float"])?);
            }
        }
        self.pair(address, "==", &["Float"])
    }

    /// The source field a read carries through the WHERE row's and the JOIN's ports.
    fn field(&self, address: &'a Value) -> _Compiled<Option<&'a Value>> {
        let mut address = address;
        for _ in 0..3 {
            if !kind_eq(address, "read")? {
                return Ok(None);
            }
            let port = self.at(self.at(address)?.get("port")?)?;
            let (holder, source) = (port.get("owner")?, port.get("source")?);
            if kind_eq(holder, "source")? {
                return Ok(kind_eq(source, "field")?.then_some(source));
            }
            if !among(holder, &self.units) || source.is_none() {
                return Ok(None);
            }
            address = if kind_eq(source, "join_value")? {
                self.at(source)?.get("input")?
            } else {
                source
            };
        }
        Ok(None)
    }

    fn double(&self, address: &'a Value) -> _Compiled<bool> {
        let Some(source) = self.field(address)? else {
            return Ok(false);
        };
        let storage = (|| {
            let Value::Str(physical) = self.at(source).ok()?.get("physical").ok()? else {
                return None;
            };
            object_get(&json_value(physical)?, "storage").cloned()
        })();
        let Some(storage) = storage else {
            return Ok(false);
        };
        Ok(text_is(item(self.at(source)?.get("logical")?, 0)?, "Float")
            && json_dict_is(&storage, &[("kind", "my_double")]))
    }

    fn float_literal(&self, address: &Value) -> _Compiled<bool> {
        let record = self.at(address)?;
        let mut address = address;
        if kind_eq(address, "operation")?
            && record.get("operator")?.is_pair("unary", "-")
            && items(record.get("operands")?)?.len() == 1
        {
            address = item(record.get("operands")?, 0)?;
        }
        Ok(kind_eq(address, "literal")? && text_is(self.at(address)?.get("tag")?, "Float"))
    }

    fn arithmetic(&self, address: &Value) -> _Compiled<bool> {
        let record = self.at(address)?;
        Ok(text_is(item(record.get("logical")?, 0)?, "Float")
            && e4_arity(record.get("operator")?).is_some()
            && !self.float_literal(address)?)
    }

    fn size(&self, address: &Value) -> _Compiled<usize> {
        let record = self.at(address)?;
        let mut total = 1;
        if kind_eq(address, "operation")? {
            for operand in items(record.get("operands")?)? {
                total += self.size(operand)?;
            }
        }
        Ok(total)
    }
}

/// `_E4_COMPILED.get(operator)`.
fn e4_arity(operator: &Value) -> Option<i64> {
    _E4_COMPILED
        .iter()
        .find(|(name, _)| operator.is_pair(name[0], name[1]))
        .map(|(_, arity)| *arity)
}

/// py: `_project/project_sql_emission_rows.py:3737`
/// Compiled replay's MC E4B P9 operations, from the records alone, as emission derives them
/// (_mysql_float_join_statement; see the Python docstring).
pub fn mysql_compiled_float_join_statement(
    records: &_CompiledRecords,
    entry: &Record,
) -> _Compiled<BTreeSet<Address>> {
    let empty = || -> _Compiled<BTreeSet<Address>> { Ok(BTreeSet::new()) };
    let owner = entry.get("declaration")?;
    let terminal = rec(records, entry.get("terminal")?)?;
    let mut chain = vec![terminal];
    if terminal.address.kind != "row" || !text_is(terminal.get("stage")?, "projection") {
        return empty();
    }
    let mut current = rec(records, terminal.get("input")?)?;
    if current.address.kind == "row" && text_is(current.get("stage")?, "where") {
        chain.push(current);
        current = rec(records, current.get("input")?)?;
    }
    if current.address.kind != "join"
        || !matches!(text_of(current.get("kind")?), Some("inner" | "left"))
        || try_any(&chain, |unit| Ok(unit.get("owner")? != owner))?
        || {
            let mut producers: HashSet<&Value> = HashSet::new();
            for r#use in items(current.get("inputs")?)? {
                producers.insert(rec(records, r#use)?.get("producer")?);
            }
            producers.len() != 2
        }
    {
        return empty();
    }
    let mut walk = FloatJoinWalk {
        records,
        join: current,
        units: HashSet::new(),
    };
    let on = walk.join.get("predicate")?;
    let both: &[Value] = if !on.is_none()
        && kind_eq(on, "operation")?
        && rec(records, on)?.get("operator")?.is_pair("binary", "and")
    {
        items(rec(records, on)?.get("operands")?)?
    } else {
        &[]
    };
    let keyed = walk.pair(Some(on), "==", &["Int", "Text"])?;
    if value_truthy(walk.join.get("equalities")?)
        || !(keyed
            || chain.len() == 1
                && (walk.float_key(Some(on))?
                    || both.len() == 2
                        && walk.float_key(Some(&both[0]))?
                        && walk.pair(Some(&both[1]), "==", &["Text"])?))
    {
        return empty();
    }
    walk.units = chain.iter().map(|unit| &unit.address).collect();
    walk.units.insert(&current.address);
    let mut named: HashMap<&Address, Vec<&Address>> = HashMap::new();
    for (address, record) in records {
        let (address, record) = (&**address, &**record);
        let kind = address.kind.as_str();
        if !_MYSQL_CELL_RECORDS.contains(&kind) && !matches!(kind, "join" | "join_value")
            || matches!(kind, "row" | "aggregate" | "join") && !walk.units.contains(address)
        {
            return empty();
        }
        if !matches!(kind, "requirement" | "port") {
            let mut pending: Vec<&Value> = record.values.iter().collect();
            while let Some(item) = pending.pop() {
                match item {
                    Value::Tuple(inner) => pending.extend(inner),
                    Value::Address(item) if item.kind == "operation" => {
                        named.entry(item).or_default().push(address);
                    }
                    _ => {}
                }
            }
        }
    }
    let mut cells: Vec<&Value> = vec![];
    let values = items(terminal.get("values")?)?;
    for value in values {
        if walk.field(value)?.is_some() {
            continue;
        }
        if !kind_eq(value, "operation")? {
            return empty();
        }
        let record = rec(records, value)?;
        let operands = items(record.get("operands")?)?;
        let mut reads = 0;
        for operand in operands {
            reads += usize::from(walk.double(operand)?);
        }
        let operator = record.get("operator")?;
        let alone = value
            .address()
            .and_then(|address| named.get(address))
            .is_some_and(|users| users.len() == 1 && *users[0] == terminal.address);
        if !(alone
            && walk.arithmetic(value)?
            && e4_arity(operator) == Some(operands.len() as i64)
            && try_all(operands, |operand| {
                Ok(walk.double(operand)? || walk.float_literal(operand)?)
            })?
            && (reads == 1
                || reads == 2
                    && (operator.is_pair("binary", "+") || operator.is_pair("binary", "*"))
                    && chain.len() == 1))
        {
            return empty();
        }
        cells.push(value);
    }
    if cells.is_empty() {
        return empty();
    }
    for address in records.keys() {
        if address.kind != "operation" {
            continue;
        }
        let address = Value::Address((**address).clone());
        if walk.arithmetic(&address)? && !cells.contains(&&address) {
            return empty();
        }
    }
    // S06's bound (_unit_query) over its tree: nine expressions at most in the ON and the
    // values beyond one per value.
    if !keyed {
        let mut total = walk.size(on)?;
        for value in values {
            total += walk.size(value)?;
        }
        if total > values.len() + 9 {
            return empty();
        }
    }
    Ok(address_set(cells))
}

const _MYSQL_CELL_CLAUSES: &[&str] = &[
    "distinct_clause",
    "order_by_clause",
    "limit_clause",
    "qualify_clause",
];

/// py: `_project/project_sql_emission_rows.py:4298`
pub const MYSQL_TYPED_COMPARISONS: &[&str] = &["==", "!=", "<", "<=", ">", ">="];

/// py: `_project/project_sql_emission_rows.py:4299`
/// `frozenset(("comparison", o) for o in MYSQL_TYPED_COMPARISONS)`, as its membership test of
/// a record's operator.
#[allow(non_snake_case)] // the Python set, as its membership test
pub fn _MYSQL_TYPED_OPERATORS(operator: &Value) -> bool {
    MYSQL_TYPED_COMPARISONS
        .iter()
        .any(|comparison| operator.is_pair("comparison", comparison))
}

/// py: `_project/project_sql_emission_rows.py:4301`
pub const _MYSQL_TYPED_PLAN_FIELDS: &[&str] = &[
    "literal_policy",
    "parameters",
    "literal_sites",
    "literal_slots",
    "bind_uses",
    "fixed_envelope",
    "scope",
    "bindings",
    "sources",
    "blocks",
    "input_uses",
    "source_ports",
    "input_ports",
    "all_exports",
    "exports",
    "projections",
    "boundaries",
    "symbols",
    "origins",
    "demands",
    "expression_sites",
    "expressions",
    "operands",
    "stage_ports",
    "filters",
    "result_ports",
    "result_exports",
];

/// py: `_project/project_sql_emission_rows.py:4335`
pub const _MYSQL_TYPED_RECORDS: &[&str] = &[
    "entry",
    "target",
    "premise",
    "expression_context",
    "policy",
    "declaration",
    "source",
    "source_unique",
    "provider",
    "field",
    "use",
    "port",
    "literal",
    "null_literal",
    "read",
    "operation",
    "site",
    "slot",
    "native_use",
    "parameter",
    "parameter_read",
    "row",
    "requirement_origin",
    "requirement",
    "requirement_link",
    "output",
];

/// py: `_project/project_sql_emission_rows.py:4367`
/// Whether every Decimal, Date and Timestamp header parameter of a MySQL plan is read and
/// each read is in its cell; never while emission derives as main (AS_MAIN).
pub fn mysql_typed_cells(ast: &Ast, plan: &ProjectSQLPlan) -> bool {
    use pietto_plan::_project::project_sql_emission_parameters::HEADER_PHYSICAL;
    use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLStagePortKind;
    use pietto_plan::py::ProjectSQLBoundaryOrProjectSQLJoinTail as Boundary;
    use std::collections::{HashMap, HashSet};
    type Ptr = *const ProjectSQLPlanRef;
    if AS_MAIN.get() {
        return false;
    }
    let typed = HEADER_PHYSICAL
        .iter()
        .find(|(family, _)| *family == "mysql")
        .map_or(&[][..], |(_, tags)| *tags);
    let is_typed = |tag: &str| typed.iter().any(|(t, _)| *t == tag);
    let declared: HashSet<_> = plan
        .parameters
        .iter()
        .filter(|p| is_typed(&p.tag))
        .map(std::sync::Arc::as_ptr)
        .collect();
    if declared.is_empty() {
        return true;
    }
    let reads: Vec<_> = plan
        .expressions
        .iter()
        .filter_map(|e| match e {
            PlanExpr::ProjectSQLParameterRead(read) if is_typed(&read.parameter.tag) => Some(read),
            _ => None,
        })
        .collect();
    let owner = &plan.scope.selected_owner;
    let body = authored_body(
        ast,
        pietto_project_core::_project::module_catalog::occ_def_raw(&owner.definition),
    );
    let kinds: Vec<Stage> = plan.blocks.iter().map(|block| block.kind).collect();
    if reads
        .iter()
        .map(|read| std::sync::Arc::as_ptr(&read.parameter))
        .collect::<HashSet<_>>()
        != declared
        || plan_tables(plan)
            .iter()
            .any(|(name, held)| *held && !_MYSQL_TYPED_PLAN_FIELDS.contains(name))
        || plan.sources.len() != 1
        || plan.bindings.definitions.len() != 2
        || kinds != [Stage::Projection] && kinds != [Stage::Where, Stage::Projection]
        || plan.blocks.iter().any(|block| {
            !matches!(&block.boundary, Boundary::ProjectSQLBoundary(b)
                if b.reason == ProjectSQLBoundaryReason::SourceInput)
        })
        || body.is_some_and(|body| {
            body.set.iter().any(|name| {
                _MYSQL_CELL_CLAUSES.contains(name)
                    || matches!(
                        *name,
                        "let_clause" | "join_clauses" | "join_filters" | "named_windows"
                    )
            })
        })
    {
        return false;
    }
    let at = |reference: Option<&std::sync::Arc<ProjectSQLPlanRef>>| _planned(plan, reference?);
    let mut parents: HashMap<Ptr, Vec<&std::sync::Arc<ProjectSQLPlanRef>>> = HashMap::new();
    for operand in &plan.operands {
        parents
            .entry(std::sync::Arc::as_ptr(&operand.child))
            .or_default()
            .push(&operand.parent);
    }
    let parents_of = |reference: Ptr| parents.get(&reference).map_or(&[][..], Vec::as_slice);
    // `parents.get(reference, []) == ([] if parent is None else [parent])`, by identity.
    let named_once = |reference: Ptr, parent: Option<Ptr>| {
        let above = parents_of(reference);
        above.len() == usize::from(parent.is_some())
            && above
                .iter()
                .zip(parent)
                .all(|(a, b)| std::sync::Arc::as_ptr(a) == b)
    };
    // The comparisons each WHERE predicate reaches through `and` and `or` alone, every node
    // named once, by its parent; each node is visited once.
    let mut compared: HashSet<Ptr> = HashSet::new();
    let mut pending: Vec<(&std::sync::Arc<ProjectSQLPlanRef>, Option<Ptr>)> =
        plan.filters.iter().map(|f| (&f.predicate, None)).collect();
    while let Some((reference, parent)) = pending.pop() {
        let Some(node) = at(Some(reference)) else {
            continue;
        };
        if !named_once(std::sync::Arc::as_ptr(reference), parent) {
            continue;
        }
        match node {
            PlanExpr::ProjectSQLBinary(binary)
                if matches!(ast.get(binary.expression).operator.as_str(), "and" | "or") =>
            {
                let parent = Some(std::sync::Arc::as_ptr(reference));
                pending.push((&binary.left, parent));
                pending.push((&binary.right, parent));
            }
            PlanExpr::ProjectSQLComparison(_) => {
                compared.insert(std::sync::Arc::as_ptr(reference));
            }
            _ => {}
        }
    }
    let ports: HashMap<Ptr, _> = plan
        .stage_ports
        .iter()
        .map(|p| (std::sync::Arc::as_ptr(&p.r#ref), p))
        .collect();
    let inputs: HashSet<Ptr> = plan
        .input_ports
        .iter()
        .map(|p| std::sync::Arc::as_ptr(&p.r#ref))
        .collect();
    let projected: HashSet<Ptr> = plan
        .projections
        .iter()
        .map(|p| std::sync::Arc::as_ptr(&p.expression))
        .collect();
    for read in reads {
        let ProjectSQLSite::ProjectSQLExpressionSite(site) = &read.site else {
            return false;
        };
        let above = parents_of(std::sync::Arc::as_ptr(&read.r#ref));
        if !std::sync::Arc::ptr_eq(&site.owner, owner) {
            return false;
        }
        if site.role == Role::Select {
            if !above.is_empty()
                || !projected.contains(&std::sync::Arc::as_ptr(&read.r#ref))
                || occurrence_expression(ast, &site.occurrence).raw() != read.expression.raw()
            {
                return false;
            }
            continue;
        }
        let comparison = match above {
            [parent] => at(Some(parent)),
            _ => None,
        };
        let comparison = match comparison {
            Some(PlanExpr::ProjectSQLComparison(comparison)) => Some(comparison),
            _ => None,
        };
        let field = comparison.and_then(|c| at(Some(&c.left)));
        let port = field
            .and_then(crate::_project::project_sql_emission_scopes::expression_port)
            .and_then(|port| ports.get(&std::sync::Arc::as_ptr(port)));
        // Python indexes `above[0]` here; a WHERE read always has a parent operation.
        if site.role != Role::Where
            || !above
                .first()
                .is_some_and(|parent| compared.contains(&std::sync::Arc::as_ptr(parent)))
            || !comparison.is_some_and(|c| {
                std::sync::Arc::ptr_eq(&c.right, &read.r#ref)
                    && MYSQL_TYPED_COMPARISONS.contains(&ast.get(c.expression).operator.as_str())
            })
            || !matches!(field, Some(PlanExpr::ProjectSQLReference(_)))
            || !port.is_some_and(|port| {
                port.kind == ProjectSQLStagePortKind::Input
                    && inputs.contains(&std::sync::Arc::as_ptr(&port.source))
            })
            || value_tag(field.expect("a reference")).as_deref()
                != Some(read.parameter.tag.as_str())
        {
            return false;
        }
    }
    true
}

/// py: `_project/project_sql_emission_rows.py:4482`
/// mysql_typed_cells from the compiled records alone (see the Python docstring).
pub fn mysql_compiled_typed_cells(records: &_CompiledRecords, entry: &Record) -> _Compiled<bool> {
    use pietto_plan::_project::project_sql_emission_parameters::HEADER_PHYSICAL;
    let typed = HEADER_PHYSICAL
        .iter()
        .find(|(family, _)| *family == "mysql")
        .map_or(&[][..], |(_, tags)| *tags);
    let is_typed =
        |tag: &Value| text_of(tag).is_some_and(|tag| typed.iter().any(|(t, _)| *t == tag));
    // Parameter records are numbered from 0 (RECORD_ORDER): with no typed one nothing is
    // placed, as the pass below would find (PL.49).
    let mut position = 0;
    loop {
        let Some(parameter) = records.get(&Address::new("parameter", position)) else {
            return Ok(true);
        };
        if is_typed(parameter.get("tag")?) {
            break;
        }
        position += 1;
    }
    let mut named: HashMap<&Address, Vec<&Address>> = HashMap::new();
    let mut declared: HashSet<&Address> = HashSet::new();
    let (mut reads, mut units): (Vec<&Address>, Vec<&Record>) = (vec![], vec![]);
    let mut kinds: HashSet<&str> = HashSet::new();
    for (address, record) in records {
        let (address, record) = (&**address, &**record);
        let kind = address.kind.as_str();
        kinds.insert(kind);
        if kind == "parameter" && is_typed(record.get("tag")?) {
            declared.insert(address);
        } else if kind == "parameter_read"
            && is_typed(rec(records, record.get("parameter")?)?.get("tag")?)
        {
            reads.push(address);
        } else if matches!(kind, "row" | "source") {
            units.push(record);
        }
        if matches!(kind, "requirement" | "port" | "native_use") {
            continue;
        }
        let mut pending: Vec<&Value> = record.values.iter().collect();
        while let Some(item) = pending.pop() {
            match item {
                Value::Tuple(inner) => pending.extend(inner),
                Value::Address(item)
                    if matches!(item.kind.as_str(), "operation" | "parameter_read") =>
                {
                    named.entry(item).or_default().push(address);
                }
                _ => {}
            }
        }
    }
    if declared.is_empty() {
        return Ok(true);
    }
    let owner = entry.get("declaration")?;
    let terminal = rec(records, entry.get("terminal")?)?;
    let sources: Vec<&Record> = units
        .iter()
        .filter(|unit| unit.address.kind == "source")
        .copied()
        .collect();
    let below: Vec<&Record> = units
        .iter()
        .filter(|unit| unit.address.kind == "row" && unit.address != terminal.address)
        .copied()
        .collect();
    let source = (sources.len() == 1).then(|| sources[0]);
    let r#where = below.first().copied();
    let mut parameters: HashSet<&Value> = HashSet::new();
    for read in &reads {
        parameters.insert(records[*read].get("parameter")?);
    }
    let Some(source) = source.filter(|_| {
        kinds.iter().all(|kind| _MYSQL_TYPED_RECORDS.contains(kind))
            && parameters.len() == declared.len()
            && parameters
                .iter()
                .all(|parameter| among(parameter, &declared))
    }) else {
        return Ok(false);
    };
    if below.len() > 1
        || terminal.address.kind != "row"
        || !text_is(terminal.get("stage")?, "projection")
        || terminal.get("owner")? != owner
        || !names(terminal.get("input")?, &r#where.unwrap_or(source).address)
    {
        return Ok(false);
    }
    if let Some(r#where) = r#where
        && (r#where.address.kind != "row"
            || !text_is(r#where.get("stage")?, "where")
            || r#where.get("owner")? != owner
            || !names(r#where.get("input")?, &source.address))
    {
        return Ok(false);
    }
    // The comparisons the WHERE row's predicate reaches through `and` and `or` operations
    // alone, every operation named once, by its parent.
    let mut compared: HashSet<&Address> = HashSet::new();
    let mut pending: Vec<(&Value, &Address)> = match r#where {
        Some(r#where) => vec![(r#where.get("predicate")?, &r#where.address)],
        None => vec![],
    };
    while let Some((value, parent)) = pending.pop() {
        let Some(address) = value
            .address()
            .filter(|address| address.kind == "operation")
        else {
            continue;
        };
        if !named
            .get(address)
            .is_some_and(|users| users.len() == 1 && users[0] == parent)
        {
            continue;
        }
        let operator = rec(records, value)?.get("operator")?;
        if operator.is_pair("binary", "and") || operator.is_pair("binary", "or") {
            for child in items(rec(records, value)?.get("operands")?)? {
                pending.push((child, address));
            }
        } else if _MYSQL_TYPED_OPERATORS(operator) {
            compared.insert(address);
        }
    }
    for read in &reads {
        let above = named.get(*read).map_or(&[][..], Vec::as_slice);
        if above.len() == 1 && *above[0] == terminal.address {
            continue;
        }
        let Some(r#where) = r#where else {
            return Ok(false);
        };
        if above.len() != 1 || !compared.contains(above[0]) {
            return Ok(false);
        }
        let operands = items(records[above[0]].get("operands")?)?;
        let field = if operands.len() == 2 && kind_eq(&operands[0], "read")? {
            Some(rec(records, &operands[0])?)
        } else {
            None
        };
        let Some(field) = field else {
            return Ok(false);
        };
        let port = rec(records, field.get("port")?)?;
        if !names(&operands[1], read)
            || field.get("use")? != r#where.get("use")?
            || !names(port.get("owner")?, &source.address)
            || item(port.get("logical")?, 0)?
                != rec(records, records[*read].get("parameter")?)?.get("tag")?
        {
            return Ok(false);
        }
    }
    Ok(true)
}

/// py: `_project/project_sql_emission_rows.py:4607`
/// `(_MYSQL_CELL_PLAN_TABLES - {"filters"}) | {...}`, as its membership test.
#[allow(non_snake_case)] // the Python set, as its membership test
pub fn _MYSQL_S03_PLAN_TABLES(name: &str) -> bool {
    name != "filters" && _MYSQL_CELL_PLAN_TABLES.contains(&name)
        || [
            "aggregate_risks",
            "join_inputs",
            "join_ports",
            "join_tails",
            "joins",
        ]
        .contains(&name)
}

/// py: `_project/project_sql_emission_rows.py:4614`
pub const _MYSQL_S03_CLAUSE_PLAN_TABLES: &[&str] = &[
    "filters",
    "order_expressions",
    "order_items",
    "order_uses",
    "orders",
    "result_boundaries",
];

/// py: `_project/project_sql_emission_rows.py:4624`
pub const _MYSQL_S03_AUTHORED: &[&str] = &[
    "span",
    "name",
    "from_clause",
    "group_by_clause",
    "select_items",
    "join_clauses",
    "naming_declarations",
];

/// The span of an expression node.
fn expr_span(ast: &Ast, expression: Expr) -> &Span {
    ast.node(expression.raw())
        .span()
        .expect("an expression has a span")
}

/// A relation definition's name (`SourceDef`, `QueryDef`, `TableDef`, `SetRelationDef`,
/// `BlockRelationDef`), None for another definition.
fn relation_definition_name(ast: &Ast, definition: NodeId) -> Option<&str> {
    Some(match ast.node(definition) {
        Node::SourceDef(d) => &d.name,
        Node::QueryDef(d) => &d.name,
        Node::TableDef(d) => &d.name,
        Node::SetRelationDef(d) => &d.name,
        Node::BlockRelationDef(d) => &d.name,
        _ => return None,
    })
}

/// The fields of an authored `QueryDef` or `TableDef` the S03 and G8 readers walk.
struct S03Def<'a> {
    name: &'a str,
    from_clause: &'a FromClause,
    join_clauses: &'a [Id<JoinClause>],
    naming_declarations: &'a [Id<QueryLetDeclaration>],
    group_by_clause: Option<Id<pietto_ast::ast_nodes::GroupByClause>>,
    select_items: &'a [Id<pietto_ast::ast_nodes::SelectItem>],
    where_clause: Option<Id<pietto_ast::ast_nodes::WhereClause>>,
    order_by_clause: Option<Id<pietto_ast::ast_nodes::OrderByClause>>,
    satisfying_clause: Option<Id<pietto_ast::ast_nodes::SatisfyingClause>>,
}

fn s03_def(ast: &Ast, definition: NodeId) -> Option<S03Def<'_>> {
    macro_rules! def {
        ($d:expr) => {{
            let d = $d;
            S03Def {
                name: &d.name,
                from_clause: ast.get(d.from_clause),
                join_clauses: &d.join_clauses,
                naming_declarations: &d.naming_declarations,
                group_by_clause: d.group_by_clause,
                select_items: &d.select_items,
                where_clause: d.where_clause,
                order_by_clause: d.order_by_clause,
                satisfying_clause: d.satisfying_clause,
            }
        }};
    }
    match ast.node(definition) {
        Node::QueryDef(d) => Some(def!(d)),
        Node::TableDef(d) => Some(def!(d)),
        _ => None,
    }
}

/// The name and the contract source of each source that the statement reads. The contract can
/// describe a source of the same name in a module that it does not read.
fn read_sources<'a>(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    request: &'a PreparedEmission,
) -> Vec<(String, &'a std::sync::Arc<BoundSource>)> {
    use pyvalue::json::Value::Str;
    (request.sources.iter())
        .filter_map(|source| {
            let selector = std::str::from_utf8(&source.selector).expect("UTF-8");
            let selector = json_value(selector).expect("a contract selector is JSON");
            let [Some(Str(module)), Some(Str(name))] =
                ["module", "name"].map(|key| object_get(&selector, key))
            else {
                panic!("KeyError: 'name'");
            };
            let name = name.as_str().expect("a str");
            (plan.sources.iter())
                .any(|read| read.module.path == *module && ast.get(read.declaration).name == name)
                .then(|| (name.to_owned(), source))
        })
        .collect()
}

/// py: `_project/project_sql_emission_rows.py:4638`
/// S03: whether this MySQL statement, as written over its bound contract, is one of the paired
/// sum forms or (MC s03n) one of the neighbours that `sum_forms.paired` opens (see the Python
/// docstring). No statement is one while emission derives as main (AS_MAIN).
pub fn mysql_s03_statement(ast: &Ast, request: &PreparedEmission) -> bool {
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) = crate::_project::forge_hooks::hook::<fn(&Ast, &PreparedEmission) -> bool>(
        "rows.mysql_s03_statement",
    ) {
        return replaced(ast, request);
    }
    use crate::_project::project_sql_emission_aggregation::function_name;
    use crate::_project::project_sql_emission_sum_forms::{self as forms, Lv};
    use pietto_ast::ast_nodes::{AuthoredJoinKind, ModuleDeclarationKind};
    use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
    let plan = request.plan().unwrap_or_else(|error| raise(error));
    let plan = &*plan;
    if AS_MAIN.get()
        || request.family != "mysql"
        || plan_tables(plan).iter().any(|(name, held)| {
            *held && !_MYSQL_S03_PLAN_TABLES(name) && !_MYSQL_S03_CLAUSE_PLAN_TABLES.contains(name)
        })
    {
        return false;
    }
    let owner = &plan.scope.selected_owner;
    let module = &plan.scope.completed.semantic_result.modules[owner.module_position as usize];
    let definitions = authored_definitions(ast, module);
    let mut named: std::collections::HashMap<&str, Option<NodeId>> =
        std::collections::HashMap::new();
    for definition in &definitions {
        if let Some(name) = relation_definition_name(ast, *definition) {
            let value = if named.contains_key(name) {
                None
            } else {
                Some(*definition)
            };
            named.insert(name, value);
        }
    }
    let is_source = |name: &str| matches!(named.get(name), Some(Some(id)) if matches!(ast.node(*id), Node::SourceDef(_)));
    let Some(selected) = s03_def(ast, definitions[owner.declaration_position as usize]) else {
        return false;
    };
    // MC s03n: HAVING's and WHERE's filters and ORDER BY's tables are the selected
    // definition's alone.
    let ordered = selected.order_by_clause.is_some();
    let tables = plan_tables(plan);
    if plan.filters.len()
        != usize::from(selected.satisfying_clause.is_some())
            + usize::from(selected.where_clause.is_some())
        || tables.iter().any(|(name, held)| {
            *name != "filters" && _MYSQL_S03_CLAUSE_PLAN_TABLES.contains(name) && *held != ordered
        })
    {
        return false;
    }
    // MC s03n: a source imported under its own name from the module that declares it, which
    // the selected definition alone may read, and the module's one import.
    let mut imported: Option<&str> = None;
    let foreign: Vec<_> = plan
        .sources
        .iter()
        .filter(|binding| !std::ptr::eq(&*binding.module, &**module))
        .collect();
    if let Some(first) = foreign.first() {
        let parsed = module.parsed_input.as_ref().expect("AssertionError");
        if !parsed.imported_relationships.is_empty() {
            return false;
        }
        // PC3: each import's resolved module, never its authored target, is compared with
        // the declaring module.
        let Some(environment) = plan
            .scope
            .completed
            .semantic_result
            .module_bindings
            .as_ref()
            .and_then(|bindings| bindings.find_module_path(&module.path).into_iter().next())
        else {
            return false;
        };
        let imports: Vec<(&str, ModuleDeclarationKind, &str, bool)> = environment
            .requests
            .iter()
            .map(|request| {
                let item = ast.get(request.source_item);
                (
                    request.target_module_path.as_str(),
                    item.declaration_kind,
                    item.exported_name.as_str(),
                    item.local_name
                        .as_ref()
                        .is_none_or(|local| *local == item.exported_name),
                )
            })
            .collect();
        let name = ast.get(first.declaration).name.as_str();
        // A source spells its import target, so a path that is not UTF-8 matches none.
        if plan.sources.len() != 1
            || first
                .module
                .path
                .as_str()
                .is_none_or(|path| imports != [(path, ModuleDeclarationKind::Source, name, true)])
        {
            return false;
        }
        imported = Some(name);
    }
    let mut carriers: std::collections::HashMap<
        String,
        std::collections::HashMap<String, Option<String>>,
    > = std::collections::HashMap::new();
    let mut layouts: std::collections::HashMap<String, Lv> = std::collections::HashMap::new();
    let mut tokens: std::collections::HashMap<String, Lv> = std::collections::HashMap::new();
    let text = |bytes: &[u8]| std::str::from_utf8(bytes).expect("UTF-8").to_owned();
    let lv = |value: Option<String>| value.map_or(Lv::None, Lv::Str);
    for (name, source) in read_sources(ast, plan, request) {
        let value = if carriers.contains_key(&name) {
            std::collections::HashMap::new()
        } else {
            source
                .fields
                .iter()
                .map(|field| {
                    (
                        field.name.clone(),
                        forms::carrier(Some(&text(&field.representation))),
                    )
                })
                .collect()
        };
        carriers.insert(name.clone(), value);
        let mut ordered: Vec<_> = source.fields.iter().collect();
        ordered.sort_by_key(|field| field.ordinal);
        layouts.insert(
            name.clone(),
            Lv::Tuple(
                ordered
                    .iter()
                    .map(|f| lv(forms::carrier(Some(&text(&f.representation)))))
                    .collect(),
            ),
        );
        tokens.insert(
            name,
            Lv::Tuple(ordered.iter().map(|f| Lv::s(&f.name)).collect()),
        );
    }
    let read_sources = std::cell::RefCell::new(std::collections::HashSet::<String>::new());
    let mut organized = Lv::None;
    let column = |side: &str, source: &str, field: &str| -> Option<Lv> {
        read_sources.borrow_mut().insert(source.to_owned());
        let carrier = carriers.get(source)?.get(field)?.clone()?;
        Some(Lv::t([Lv::s(side), Lv::s(field), Lv::Str(carrier)]))
    };
    type Outputs = indexmap::IndexMap<String, Lv>;
    // One definition's level, its items by output name, and (`top`, the selected one) its
    // clauses; None outside the forms' shapes.
    let mut level = |definition: &S03Def,
                     id: NodeId,
                     upstream: Option<&(String, Outputs)>,
                     top: bool|
     -> Option<(Lv, Outputs, Lv)> {
        let allowed = [
            "group_by_clause",
            "select_items",
            "join_clauses",
            "naming_declarations",
        ];
        let clauses_allowed = ["order_by_clause", "satisfying_clause", "where_clause"];
        let body = authored_body(ast, id)?;
        if body
            .set
            .iter()
            .any(|name| !allowed.contains(name) && !(top && clauses_allowed.contains(name)))
        {
            return None;
        }
        let origin = definition.from_clause;
        if origin.binding_name.is_some() {
            return None;
        }
        let mut source = origin.source_name.clone();
        let mut join = Lv::None;
        let mut sides: Option<Vec<(String, (&str, String))>> = None;
        if let Some(upstream) = upstream {
            if source != upstream.0
                || !definition.join_clauses.is_empty()
                || !definition.naming_declarations.is_empty()
            {
                return None;
            }
        } else if top
            && definition.join_clauses.is_empty()
            && definition.naming_declarations.len() == 1
            && imported.is_none()
        {
            // MC s03n: `let x = S`, `from x`, S a source of the module, not in parentheses.
            let declaration = ast.get(definition.naming_declarations[0]);
            let Expr::NameExpr(target) = declaration.expression else {
                return None;
            };
            let target = &ast.get(target).name;
            if !(declaration.name == source
                && *target != source
                && is_source(target)
                && !named.contains_key(source.as_str())
                && _ends(&declaration.span, expr_span(ast, declaration.expression)))
            {
                return None;
            }
            (source, organized) = (target.clone(), Lv::s("alias"));
        } else if Some(source.as_str()) == imported && top {
            if !definition.join_clauses.is_empty() || !definition.naming_declarations.is_empty() {
                return None;
            }
            organized = Lv::s("import");
        } else if !is_source(&source) {
            return None;
        } else if !definition.join_clauses.is_empty() || !definition.naming_declarations.is_empty()
        {
            let (clause, declaration, on) = _written_join(
                ast,
                definition,
                &is_source,
                &[AuthoredJoinKind::Inner, AuthoredJoinKind::Left],
            )?;
            let Expr::NameExpr(other) = declaration.expression else {
                unreachable!("_written_join checked it")
            };
            let other = ast.get(other).name.clone();
            sides = Some(vec![
                (source.clone(), ("A", source.clone())),
                (declaration.name.clone(), ("B", other.clone())),
            ]);
            let on_clause = clause.on_clause.expect("AssertionError");
            let read_side = |expression: Expr| -> Option<Lv> {
                let Expr::DottedNameExpr(dotted) = expression else {
                    return None;
                };
                let parts = &ast.get(dotted).parts;
                let (side, read_source) = &sides
                    .as_ref()?
                    .iter()
                    .rfind(|(name, _)| parts.len() == 2 && *name == parts[0])?
                    .1;
                column(side, read_source, &parts[1])
            };
            let (left, right) = (read_side(on.left), read_side(on.right));
            let (Some(left), Some(right)) = (left, right) else {
                return None;
            };
            if !_ends(&ast.get(on_clause).span, &on.span)
                || !_starts(&on.span, expr_span(ast, on.left))
                || !_ends(&on.span, expr_span(ast, on.right))
            {
                return None;
            }
            let opt = |value: Option<&Lv>| value.cloned().unwrap_or(Lv::None);
            join = Lv::t([
                Lv::s(clause.kind.value()),
                left,
                right,
                opt(layouts.get(&source)),
                opt(layouts.get(&other)),
                opt(tokens.get(&source)),
            ]);
        }
        // A column of this level: a bare name of the upstream's items or of the FROM source,
        // or `binding.field` of a JOIN's input.
        let mut read = |expression: Expr| -> Option<Lv> {
            if let Some(sides) = &sides {
                let Expr::DottedNameExpr(dotted) = expression else {
                    return None;
                };
                let parts = &ast.get(dotted).parts;
                if parts.len() != 2 {
                    return None;
                }
                // `dict` keeps the last value of a repeated key.
                let (side, read_source) = &sides.iter().rfind(|(name, _)| *name == parts[0])?.1;
                return column(side, read_source, &parts[1]);
            }
            let Expr::NameExpr(name) = expression else {
                return None;
            };
            let name = &ast.get(name).name;
            match upstream {
                None => column("A", &source, name),
                Some((_, outputs)) => outputs
                    .get(name)
                    .map(|item| Lv::t([Lv::s("U"), item.clone(), Lv::None])),
            }
        };
        let mut keys = Vec::new();
        if let Some(group) = definition.group_by_clause {
            for key in &ast.get(group).items {
                let key = ast.get(*key);
                let expression = match key.key {
                    pietto_ast::ast_nodes::NameOrDotted::NameExpr(i) => Expr::NameExpr(i),
                    pietto_ast::ast_nodes::NameOrDotted::DottedNameExpr(i) => {
                        Expr::DottedNameExpr(i)
                    }
                };
                let value = read(expression);
                let span = expr_span(ast, expression);
                if value.is_none() || !_starts(&key.span, span) || !_ends(&key.span, span) {
                    return None;
                }
                keys.push(value.expect("checked"));
            }
        }
        let (mut items, mut outputs) = (Vec::new(), Outputs::new());
        for chosen in definition.select_items {
            let chosen = ast.get(*chosen);
            let expression = chosen.expression;
            let mut item = _mysql_s03_item(ast, expression, &mut read, matches!(join, Lv::None));
            let span = expr_span(ast, expression);
            if !_ends(&chosen.span, span) || chosen.alias.is_none() && !_starts(&chosen.span, span)
            {
                item = None;
            }
            let name = chosen.alias.clone().or_else(|| match expression {
                Expr::NameExpr(n) => Some(ast.get(n).name.clone()),
                Expr::DottedNameExpr(d) => ast.get(d).parts.last().cloned(),
                _ => None,
            });
            let (Some(item), Some(name)) = (item, name) else {
                return None;
            };
            if outputs.contains_key(&name) {
                return None;
            }
            items.push(item.clone());
            outputs.insert(name, item);
        }
        let plain = definition.group_by_clause.is_none()
            && items
                .iter()
                .all(|item| matches!(&item.items()[0], Lv::Str(s) if s == "key"));
        if plain {
            // MC s03n: a plain level selects each field by its own name.
            if outputs
                .iter()
                .any(|(name, item)| !matches!(&item.items()[1].items()[1], Lv::Str(s) if s == name))
            {
                return None;
            }
            let read_of = |item: &Lv| Lv::t([Lv::s("read"), item.items()[1].clone()]);
            items = items.iter().map(read_of).collect();
            outputs = outputs
                .iter()
                .map(|(name, item)| (name.clone(), read_of(item)))
                .collect();
        }
        let mut clauses = Vec::new();
        if let Some(clause) = definition.where_clause.filter(|_| top) {
            // MC s03n's T-1: a WHERE whose one test reads this level's input.
            let clause = ast.get(clause);
            let test = _mysql_s03_test(ast, clause.expression, &mut read)?;
            if !_ends(&clause.span, expr_span(ast, clause.expression)) {
                return None;
            }
            clauses.push(Lv::t([Lv::s("where"), test]));
        }
        if let Some(order) = definition.order_by_clause.filter(|_| top) {
            // MC s03n: an ORDER BY key reads a selected output named alone.
            for entry in &ast.get(order).items {
                let entry = ast.get(*entry);
                let Expr::NameExpr(name) = entry.expression else {
                    return None;
                };
                let name = &ast.get(name).name;
                let span = expr_span(ast, entry.expression);
                if entry.direction.is_some()
                    || !_starts(&entry.span, span)
                    || !_ends(&entry.span, span)
                {
                    return None;
                }
                let output = outputs.get(name)?;
                clauses.push(Lv::t([Lv::s("order"), output.clone(), Lv::s("asc")]));
            }
        }
        if let Some(having) = definition.satisfying_clause.filter(|_| top) {
            // MC s03n: one HAVING line comparing a selected output named alone with an Int
            // literal, as written.
            let having = ast.get(having);
            let Expr::ComparisonExpr(line) = having.expression else {
                return None;
            };
            let line_node = ast.get(line);
            let (Expr::NameExpr(name), Expr::LiteralExpr(literal)) =
                (line_node.left, line_node.right)
            else {
                return None;
            };
            let LiteralValue::Int(value) = &ast.get(literal).value else {
                return None;
            };
            if !_ends(&having.span, &line_node.span)
                || !_starts(&line_node.span, expr_span(ast, line_node.left))
                || !_ends(&line_node.span, expr_span(ast, line_node.right))
            {
                return None;
            }
            let output = outputs.get(&ast.get(name).name)?;
            clauses.push(Lv::t([
                Lv::s(&line_node.operator),
                output.clone(),
                int_lv(value)?,
            ]));
        }
        let level = Lv::t([
            join,
            if plain { Lv::None } else { Lv::Tuple(keys) },
            Lv::Tuple(items),
        ]);
        Some((level, outputs, Lv::Tuple(clauses)))
    };
    // The chain by FROM, the selected definition last.
    let mut chain = vec![definitions[owner.declaration_position as usize]];
    while chain.len() <= 3 {
        let last = s03_def(ast, *chain.last().expect("one")).expect("a query or table");
        match named.get(last.from_clause.source_name.as_str()) {
            Some(Some(below)) if s03_def(ast, *below).is_some() => chain.push(*below),
            _ => break,
        }
    }
    if chain.len() > 3 {
        return false;
    }
    chain.reverse();
    let (mut levels, mut clauses, mut upstream) = (Vec::new(), Lv::Tuple(Vec::new()), None);
    for (position, id) in chain.iter().enumerate() {
        let definition = s03_def(ast, *id).expect("a query or table");
        let Some((found, outputs, found_clauses)) = level(
            &definition,
            *id,
            upstream.as_ref(),
            position + 1 == chain.len(),
        ) else {
            return false;
        };
        levels.push(found);
        clauses = found_clauses;
        upstream = Some((definition.name.to_owned(), outputs));
    }
    let mut functions: Vec<String> = levels
        .iter()
        .flat_map(|current| current.items()[2].items().to_vec())
        .filter_map(|item| match &item.items()[0] {
            Lv::Str(s) if s != "key" && s != "read" => Some(if s == "fsum" {
                "filtered_sum".to_owned()
            } else {
                s.clone()
            }),
            _ => None,
        })
        .collect();
    functions.sort();
    let mut aggregates: Vec<String> = plan
        .aggregates
        .iter()
        .map(|value| function_name(ast, &value.source).unwrap_or_else(|| "None".to_owned()))
        .collect();
    aggregates.sort();
    let read_sources = read_sources.into_inner().len();
    plan.bindings.definitions.len() == read_sources + chain.len()
        && plan.sources.len() == read_sources
        && aggregates == functions
        && forms::paired(
            &Lv::Tuple(levels),
            plan.literal_policy == ProjectSQLLiteralPolicy::PreserveLiterals,
            &clauses,
            &organized,
        )
}

/// An authored int literal as a level value; None for one past i64, which no paired form reads.
fn int_lv(value: &pyvalue::PyInt) -> Option<crate::_project::project_sql_emission_sum_forms::Lv> {
    let value = value.decimal_unlimited().parse().ok()?;
    Some(crate::_project::project_sql_emission_sum_forms::Lv::Int(
        value,
    ))
}

/// py: `_project/project_sql_emission_rows.py:4985`
/// S03 and MC G8: `definition`'s one JOIN as written, `let i = S` and `KIND join i on X == Y`
/// over its FROM source and another source S (`is_source` names the module's sources), KIND
/// among `kinds`, as (clause, let, on); None for any other JOIN, `let` or relation alias.
fn _written_join<'a>(
    ast: &'a Ast,
    definition: &S03Def<'a>,
    is_source: &dyn Fn(&str) -> bool,
    kinds: &[pietto_ast::ast_nodes::AuthoredJoinKind],
) -> Option<(
    &'a pietto_ast::ast_nodes::JoinClause,
    &'a QueryLetDeclaration,
    &'a pietto_ast::ast_nodes::ComparisonExpr,
)> {
    let ([clause], [declaration]) = (definition.join_clauses, definition.naming_declarations)
    else {
        return None;
    };
    let (clause, declaration) = (ast.get(*clause), ast.get(*declaration));
    let origin = definition.from_clause;
    let on = clause.on_clause.map(|on| ast.get(on).expression);
    let Expr::NameExpr(target) = declaration.expression else {
        return None;
    };
    let target = &ast.get(target).name;
    let Some(Expr::ComparisonExpr(on)) = on else {
        return None;
    };
    let on = ast.get(on);
    (is_source(target)
        && *target != origin.source_name
        && declaration.name != origin.source_name
        && kinds.contains(&clause.kind)
        && clause.target_relation_name == declaration.name
        && clause.target_binding_name == declaration.name
        && clause.source_binding_name.is_none()
        && clause.traversal_steps.is_empty()
        && clause.uses_named_input
        && !clause.asof
        && on.operator == "==")
        .then_some((clause, declaration, on))
}

/// py: `_project/project_sql_emission_rows.py:5018`
/// `inner` starts where `outer` does: no parenthesis opens between them.
pub fn _starts(outer: &Span, inner: &Span) -> bool {
    (outer.line, outer.column) == (inner.line, inner.column)
}

/// py: `_project/project_sql_emission_rows.py:5028`
/// `inner` ends where `outer` does: no parenthesis closes between.
pub fn _ends(outer: &Span, inner: &Span) -> bool {
    (outer.end_line, outer.end_column) == (inner.end_line, inner.end_column)
}

/// py: `_project/project_sql_emission_rows.py:5037`
/// One SELECT item as an S03 item (sum_forms), or None; a parenthesized argument, test or
/// operand is none, nor a call over two lines or with a space at its parentheses.
pub fn _mysql_s03_item(
    ast: &Ast,
    expression: Expr,
    read: &mut dyn FnMut(Expr) -> Option<crate::_project::project_sql_emission_sum_forms::Lv>,
    conditional: bool,
) -> Option<crate::_project::project_sql_emission_sum_forms::Lv> {
    use crate::_project::project_sql_emission_sum_forms::Lv;
    if matches!(expression, Expr::NameExpr(_) | Expr::DottedNameExpr(_)) {
        return read(expression).map(|value| Lv::t([Lv::s("key"), value]));
    }
    let Expr::CallExpr(call) = expression else {
        return None;
    };
    let call_node = ast.get(call);
    let span = &call_node.span;
    let pietto_ast::ast_nodes::NameOrDotted::NameExpr(callee) = call_node.callee else {
        return None;
    };
    if !call_node.aggregate_order_by.is_empty()
        || call_node.arguments.len() > 1
        || span.line != span.end_line
    {
        return None;
    }
    let function = ast.get(callee).name.as_str();
    let Some(argument) = call_node.arguments.first().copied() else {
        // MC s03n: `count()` as written, no space in it.
        return (function == "count"
            && (span.end_line, span.end_column) == (span.line, span.column + 7))
            .then(|| Lv::t([Lv::s("count"), Lv::None]));
    };
    let inner = expr_span(ast, argument);
    // `name(` then the argument, then `)`, on one line.
    let width = function.chars().count() as u32;
    if (inner.line, inner.column) != (span.line, span.column + width + 1)
        || (inner.end_line, inner.end_column + 1) != (span.end_line, span.end_column)
    {
        return None;
    }
    if let (Expr::GeneratorExpr(generator), "sum") = (argument, function) {
        let generator = ast.get(generator);
        let test = generator.condition?;
        if !conditional
            || generator.source != ["group"]
            || generator.source_read.is_some()
            || !_starts(inner, expr_span(ast, generator.body))
            || !_ends(inner, expr_span(ast, test))
        {
            return None;
        }
        let parts = _mysql_s03_test(ast, test, read);
        let value = read(generator.body);
        return Some(Lv::t([Lv::s("fsum"), value?, parts?]));
    }
    if matches!(function, "sum" | "count") {
        return read(argument).map(|value| Lv::t([Lv::s(function), value]));
    }
    None
}

/// py: `_project/project_sql_emission_rows.py:5095`
/// A conditional sum's test as an S03 test (sum_forms): a read, `not` or `is None` of one, a
/// read `>` an Int literal, or (MC s03n) an `and` or `or` of two such tests, each written
/// plainly; None for any other.
pub fn _mysql_s03_test(
    ast: &Ast,
    test: Expr,
    read: &mut dyn FnMut(Expr) -> Option<crate::_project::project_sql_emission_sum_forms::Lv>,
) -> Option<crate::_project::project_sql_emission_sum_forms::Lv> {
    use crate::_project::project_sql_emission_sum_forms::Lv;
    let span = expr_span(ast, test);
    let parts: Vec<Option<Lv>> = match test {
        Expr::NameExpr(_) => vec![Some(Lv::s("is")), read(test)],
        Expr::UnaryExpr(u)
            if ast.get(u).operator == "not" && _ends(span, expr_span(ast, ast.get(u).operand)) =>
        {
            vec![Some(Lv::s("not")), read(ast.get(u).operand)]
        }
        Expr::IsNullExpr(n)
            if !ast.get(n).negated && _starts(span, expr_span(ast, ast.get(n).value)) =>
        {
            vec![Some(Lv::s("none")), read(ast.get(n).value)]
        }
        Expr::ComparisonExpr(c) => {
            let c = ast.get(c);
            let Expr::LiteralExpr(literal) = c.right else {
                return None;
            };
            let LiteralValue::Int(value) = &ast.get(literal).value else {
                return None;
            };
            if c.operator != ">"
                || !_starts(span, expr_span(ast, c.left))
                || !_ends(span, expr_span(ast, c.right))
            {
                return None;
            }
            vec![Some(Lv::s(">")), read(c.left), int_lv(value)]
        }
        Expr::BinaryExpr(b)
            if matches!(ast.get(b).operator.as_str(), "and" | "or")
                && _starts(span, expr_span(ast, ast.get(b).left))
                && _ends(span, expr_span(ast, ast.get(b).right)) =>
        {
            let b = ast.get(b);
            let left = _mysql_s03_test(ast, b.left, read);
            let right = _mysql_s03_test(ast, b.right, read);
            vec![Some(Lv::s(&b.operator)), left, right]
        }
        _ => return None,
    };
    parts
        .into_iter()
        .collect::<Option<Vec<Lv>>>()
        .map(Lv::Tuple)
}

/// py: `_project/project_sql_emission_rows.py:5141`
/// Compiled replay's S03 sums and conditional sums, or else MC G8's sums (mysql_g8_compiled):
/// their aggregate_value addresses.
pub fn mysql_s03_compiled(
    records: &_CompiledRecords,
    entry: &Record,
) -> _Compiled<BTreeSet<Address>> {
    let sums = _mysql_s03_compiled(records, entry)?;
    if !sums.is_empty() {
        return Ok(sums);
    }
    mysql_g8_compiled(records, entry)
}

/// A record value as a level value; an address as `(kind, position)` (levels compare fields
/// only with each other).
fn level_value(value: &Value) -> Lv {
    match value {
        Value::None => Lv::None,
        Value::Bool(flag) => Lv::Bool(*flag),
        Value::Int(number) => Lv::Int(*number),
        Value::Str(text) => Lv::s(text),
        // A level reads operators, kinds, ordinals and fields, never a module or span path.
        Value::Path(_) => unreachable!("a level reads no path"),
        Value::Address(address) => Lv::t([Lv::s(&address.kind), Lv::Int(address.position)]),
        Value::Scalar(scalar) => match &scalar.value {
            ScalarValue::Bool(flag) => Lv::Bool(*flag),
            ScalarValue::Int(number) => Lv::Int(*number),
            ScalarValue::Float(number) => Lv::Float(*number),
            ScalarValue::Str(text) => Lv::s(text),
        },
        Value::Tuple(items) => Lv::Tuple(items.iter().map(level_value).collect()),
    }
}

/// One S03 level of the records: the level, its row's output ports to their items, and the
/// level below.
struct S03Level {
    level: Lv,
    ports: HashMap<Address, Lv>,
    below: Option<Box<S03Level>>,
}

/// The state `_mysql_s03_compiled`'s nested functions share.
struct S03Walk<'a> {
    records: &'a _CompiledRecords,
    units: HashSet<Address>,
    sums: Vec<Address>,
    clauses: Vec<Lv>,
}

/// A level's input, as `column` reads it.
enum S03Input<'a> {
    Source(&'a Record),
    Join(&'a Record, Vec<&'a Record>),
    Upstream(&'a HashMap<Address, Lv>),
}

impl<'a> S03Walk<'a> {
    fn at(&self, value: &Value) -> _Compiled<&'a Record> {
        rec(self.records, value)
    }

    /// `field(port)`: the port's source field and its canonical carrier.
    fn field(&self, port: &Record) -> _Compiled<(Lv, Lv)> {
        let source = port.get("source")?;
        let carrier = sum_forms::carrier(text_of(self.at(source)?.get("physical")?));
        Ok((level_value(source), carrier.map_or(Lv::None, Lv::Str)))
    }

    /// `side(read)`: a read of a JOIN input's source port, its side and field.
    fn side(&self, read: &Value, uses: &[&Record]) -> _Compiled<Option<Lv>> {
        if !kind_eq(read, "read")? {
            return Ok(None);
        }
        let record = self.at(read)?;
        let r#use = self.at(record.get("use")?)?;
        let port = self.at(record.get("port")?)?;
        if !uses.contains(&r#use) || port.get("owner")? != r#use.get("producer")? {
            return Ok(None);
        }
        let side = match r#use.get("ordinal")? {
            Value::Int(0) | Value::Bool(false) => "A",
            Value::Int(1) | Value::Bool(true) => "B",
            _ => return Err(SchemaError::Python("IndexError")),
        };
        let (field, carrier) = self.field(port)?;
        Ok(Some(Lv::t([Lv::s(side), field, carrier])))
    }

    /// `column(read)`: a read of this level's input (a source, JOIN or upstream port).
    fn column(&self, read: &Value, input: &S03Input<'_>) -> _Compiled<Option<Lv>> {
        if !kind_eq(read, "read")? {
            return Ok(None);
        }
        let port = self.at(self.at(read)?.get("port")?)?;
        match input {
            S03Input::Source(below) => {
                if !names(port.get("owner")?, &below.address) {
                    return Ok(None);
                }
                let (field, carrier) = self.field(port)?;
                Ok(Some(Lv::t([Lv::s("A"), field, carrier])))
            }
            S03Input::Join(below, uses) => {
                let value = port.get("source")?;
                if !names(port.get("owner")?, &below.address) || !kind_eq(value, "join_value")? {
                    return Ok(None);
                }
                self.side(self.at(value)?.get("input")?, uses)
            }
            S03Input::Upstream(ports) => Ok(ports
                .get(&port.address)
                .map(|item| Lv::t([Lv::s("U"), item.clone(), Lv::None]))),
        }
    }

    /// A conditional sum's test: a read, `not`, `is None` or `>` literal, or (MC s03n) an
    /// `and` or `or` of two of them.
    fn operand(
        &self,
        address: &Value,
        input: &S03Input<'_>,
        compound: bool,
    ) -> _Compiled<Option<Lv>> {
        if kind_eq(address, "read")? {
            return Ok(self
                .column(address, input)?
                .map(|value| Lv::t([Lv::s("is"), value])));
        }
        let operation = self.at(address)?;
        if !kind_eq(address, "operation")? {
            return Ok(None);
        }
        let (operator, operands) = (
            operation.get("operator")?,
            items(operation.get("operands")?)?,
        );
        if compound
            && (operator.is_pair("binary", "and") || operator.is_pair("binary", "or"))
            && operands.len() == 2
        {
            let left = self.operand(&operands[0], input, false)?;
            let right = self.operand(&operands[1], input, false)?;
            return Ok(match (left, right) {
                (Some(left), Some(right)) => {
                    Some(Lv::t([level_value(item(operator, 1)?), left, right]))
                }
                _ => None,
            });
        }
        if (operator.is_pair("not", "not") || operator.is_pair("null_test", "is_null"))
            && operands.len() == 1
            && kind_eq(&operands[0], "read")?
        {
            let kind = if operator.is_pair("not", "not") {
                "not"
            } else {
                "none"
            };
            return Ok(self
                .column(&operands[0], input)?
                .map(|value| Lv::t([Lv::s(kind), value])));
        }
        if operator.is_pair("comparison", ">")
            && operands.len() == 2
            && kind_eq(&operands[0], "read")?
            && kind_eq(&operands[1], "literal")?
            && text_is(self.at(&operands[1])?.get("tag")?, "Int")
        {
            let value = self.column(&operands[0], input)?;
            let Value::Scalar(literal) = self.at(&operands[1])?.get("value")? else {
                return Err(SchemaError::Python("AttributeError"));
            };
            let literal = level_value(&Value::Scalar(literal.clone()));
            return Ok(value.map(|value| Lv::t([Lv::s(">"), value, literal])));
        }
        Ok(None)
    }

    /// `level(row, owner, depth)` (see the Python docstring).
    fn level(
        &mut self,
        row: &'a Record,
        owner: &Value,
        depth: usize,
    ) -> _Compiled<Option<S03Level>> {
        if row.address.kind != "row"
            || !text_is(row.get("stage")?, "projection")
            || !row.get("predicate")?.is_none()
            || row.get("owner")? != owner
            || items(row.get("values")?)?.len() != items(row.get("outputs")?)?.len()
        {
            return Ok(None);
        }
        self.units.insert(row.address.clone());
        let mut aggregate = self.at(row.get("input")?)?;
        let mut satisfying = None;
        if depth == 0
            && aggregate.address.kind == "row"
            && text_is(aggregate.get("stage")?, "satisfying")
            && aggregate.get("owner")? == owner
        {
            satisfying = Some(aggregate);
            aggregate = self.at(aggregate.get("input")?)?;
            self.units.insert(satisfying.expect("set").address.clone());
        }
        let (values, outputs) = (items(row.get("values")?)?, items(row.get("outputs")?)?);
        if aggregate.address.kind == "source" && satisfying.is_none() {
            // MC s03n: a plain level, which reads the source's fields.
            let (mut found_items, mut ports) = (vec![], HashMap::new());
            for (read, port) in values.iter().zip(outputs) {
                let found = if kind_eq(read, "read")? {
                    Some(self.at(self.at(read)?.get("port")?)?)
                } else {
                    None
                };
                let Some(found) = found.filter(|found| {
                    found
                        .get("owner")
                        .is_ok_and(|holder| names(holder, &aggregate.address))
                }) else {
                    return Ok(None);
                };
                let (field, carrier) = self.field(found)?;
                let item = Lv::t([Lv::s("read"), Lv::t([Lv::s("A"), field, carrier])]);
                found_items.push(item.clone());
                ports.insert(
                    port.address()
                        .ok_or(SchemaError::Python("TypeError"))?
                        .clone(),
                    item,
                );
            }
            return Ok(Some(S03Level {
                level: Lv::t([Lv::None, Lv::None, Lv::Tuple(found_items)]),
                ports,
                below: None,
            }));
        }
        if aggregate.address.kind != "aggregate" || aggregate.get("owner")? != owner {
            return Ok(None);
        }
        let mut below = self.at(aggregate.get("input")?)?;
        let mut r#where = None;
        self.units.insert(aggregate.address.clone());
        if depth == 0
            && below.address.kind == "row"
            && text_is(below.get("stage")?, "where")
            && below.get("owner")? == owner
        {
            r#where = Some(below);
            below = self.at(below.get("input")?)?;
            self.units.insert(r#where.expect("set").address.clone());
        }
        let mut join = Lv::None;
        let mut upstream: Option<S03Level> = None;
        let mut uses: Vec<&Record> = vec![];
        if below.address.kind == "join" {
            for r#use in items(below.get("inputs")?)? {
                uses.push(self.at(r#use)?);
            }
            let predicate = below.get("predicate")?;
            let operands: &[Value] = if !predicate.is_none() && kind_eq(predicate, "operation")? {
                items(self.at(predicate)?.get("operands")?)?
            } else {
                &[]
            };
            if below.get("owner")? != owner
                || !matches!(below.get("equalities")?, Value::Tuple(items) if items.is_empty())
                || uses.len() != 2
                || *uses[0].get("ordinal")? != Value::Int(0)
                || *uses[1].get("ordinal")? != Value::Int(1)
                || try_any(&uses, |r#use| {
                    Ok(!kind_eq(r#use.get("producer")?, "source")?)
                })?
                || uses[0].get("producer")? == uses[1].get("producer")?
                || operands.len() != 2
                || !self
                    .at(predicate)?
                    .get("operator")?
                    .is_pair("comparison", "==")
                || try_any(operands, |item| Ok(!kind_eq(item, "read")?))?
            {
                return Ok(None);
            }
            self.units.insert(below.address.clone());
            let left = self.side(&operands[0], &uses)?;
            let right = self.side(&operands[1], &uses)?;
            let mut carriers = vec![];
            for r#use in &uses {
                let mut fields = vec![];
                for field in items(self.at(r#use.get("producer")?)?.get("fields")?)? {
                    let physical = self.at(field)?.get("physical")?;
                    fields.push(sum_forms::carrier(text_of(physical)).map_or(Lv::None, Lv::Str));
                }
                carriers.push(Lv::Tuple(fields));
            }
            let fields = level_value(self.at(uses[0].get("producer")?)?.get("fields")?);
            let kind = level_value(below.get("kind")?);
            let (Some(left), Some(right)) = (left, right) else {
                return Ok(None);
            };
            if kind.is_none() {
                return Ok(None);
            }
            let [first, second] = <[Lv; 2]>::try_from(carriers).expect("two uses");
            join = Lv::t([kind, left, right, first, second, fields]);
        } else if below.address.kind == "row" && below.get("owner")? != owner && depth < 2 {
            let below_owner = below.get("owner")?;
            match self.level(below, below_owner, depth + 1)? {
                Some(level) => upstream = Some(level),
                None => return Ok(None),
            }
        } else if below.address.kind != "source" {
            return Ok(None);
        }
        if let Some(r#where) = r#where {
            // MC s03n's T-1: the WHERE row carries the ports of the level below in order and
            // tests them as a conditional sum's test.
            let Some(mut lower) = upstream.take() else {
                return Ok(None);
            };
            let (inputs, passed) = (
                items(below.get("outputs")?)?,
                items(r#where.get("values")?)?,
            );
            let where_outputs = items(r#where.get("outputs")?)?;
            if r#where.get("predicate")?.is_none()
                || passed.len() != inputs.len()
                || where_outputs.len() != passed.len()
                || !try_all(passed.iter().zip(inputs), |(read, port)| {
                    Ok(kind_eq(read, "read")? && self.at(read)?.get("port")? == port)
                })?
            {
                return Ok(None);
            }
            let test = self.operand(
                r#where.get("predicate")?,
                &S03Input::Upstream(&lower.ports),
                true,
            )?;
            let Some(test) = test else {
                return Ok(None);
            };
            self.clauses.push(Lv::t([Lv::s("where"), test]));
            // The aggregate reads the WHERE row's ports, each an item below.
            let mut ports = HashMap::new();
            for (port, source) in where_outputs.iter().zip(inputs) {
                let item = source
                    .address()
                    .and_then(|source| lower.ports.get(source))
                    .ok_or(SchemaError::Python("KeyError"))?
                    .clone();
                ports.insert(
                    port.address()
                        .ok_or(SchemaError::Python("TypeError"))?
                        .clone(),
                    item,
                );
            }
            lower.ports = ports;
            upstream = Some(lower);
        }
        let input = if below.address.kind == "join" {
            S03Input::Join(below, uses.clone())
        } else if let Some(lower) = &upstream {
            S03Input::Upstream(&lower.ports)
        } else {
            S03Input::Source(below)
        };
        let aggregate_keys = items(aggregate.get("keys")?)?;
        let mut keys = vec![];
        for key in aggregate_keys {
            keys.push(self.column(key, &input)?);
        }
        if keys.iter().any(Option::is_none) {
            return Ok(None);
        }
        let keys: Vec<Lv> = keys.into_iter().flatten().collect();
        let mut found: HashMap<&Value, Lv> = HashMap::new();
        for address in items(aggregate.get("values")?)? {
            let value = self.at(address)?;
            let (function, arguments) = (value.get("function")?, items(value.get("arguments")?)?);
            let mut item = None;
            if text_is(function, "count") && arguments.is_empty() {
                // MC s03n: `count()`.
                item = Some(Lv::t([Lv::s("count"), Lv::None]));
            } else if matches!(text_of(function), Some("sum" | "count"))
                && arguments.len() == 1
                && kind_eq(&arguments[0], "read")?
            {
                item = self
                    .column(&arguments[0], &input)?
                    .map(|column| Lv::t([level_value(function), column]));
            } else if text_is(function, "filtered_sum")
                && arguments.len() == 2
                && kind_eq(&arguments[0], "read")?
            {
                let x = self.column(&arguments[0], &input)?;
                let test = self.operand(&arguments[1], &input, true)?;
                if let (Some(x), Some(test)) = (x, test) {
                    item = Some(Lv::t([Lv::s("fsum"), x, test]));
                }
            }
            let Some(item) = item else {
                return Ok(None);
            };
            found.insert(address, item);
            if !text_is(function, "count") {
                self.sums.push(
                    address
                        .address()
                        .ok_or(SchemaError::Python("TypeError"))?
                        .clone(),
                );
            }
        }
        let mut carried: HashMap<&Value, Lv> = HashMap::new();
        let aggregate_outputs = items(aggregate.get("outputs")?)?;
        for address in aggregate_outputs {
            let source = self.at(address)?.get("source")?;
            if let Some(item) = found.get(source) {
                carried.insert(address, item.clone());
            } else if let Some(index) = aggregate_keys.iter().position(|key| key == source) {
                carried.insert(address, Lv::t([Lv::s("key"), keys[index].clone()]));
            } else {
                return Ok(None);
            }
        }
        if let Some(satisfying) = satisfying {
            // MC s03n: the HAVING row carries the aggregate's ports in order and compares one
            // of them with an Int literal.
            let (passed, predicate) = (
                items(satisfying.get("values")?)?,
                satisfying.get("predicate")?,
            );
            let operation = if kind_is_of(predicate, "operation") {
                Some(self.at(predicate)?)
            } else {
                None
            };
            let pair: &[Value] = match operation {
                Some(operation) => items(operation.get("operands")?)?,
                None => &[],
            };
            let satisfying_outputs = items(satisfying.get("outputs")?)?;
            let number = || -> _Compiled<Option<i64>> {
                let Some(operation) = operation else {
                    return Ok(None);
                };
                if !text_is(item(operation.get("operator")?, 0)?, "comparison")
                    || pair.len() != 2
                    || !kind_eq(&pair[0], "read")?
                    || !kind_eq(&pair[1], "literal")?
                    || !text_is(self.at(&pair[1])?.get("tag")?, "Int")
                {
                    return Ok(None);
                }
                Ok(match self.at(&pair[1])?.get("value")? {
                    Value::Scalar(Scalar {
                        value: ScalarValue::Int(number),
                        ..
                    }) => Some(*number),
                    _ => None,
                })
            };
            if passed.len() != aggregate_outputs.len()
                || satisfying_outputs.len() != passed.len()
                || !try_all(passed.iter().zip(aggregate_outputs), |(read, port)| {
                    Ok(kind_eq(read, "read")? && self.at(read)?.get("port")? == port)
                })?
            {
                return Ok(None);
            }
            let Some(number) = number()? else {
                return Ok(None);
            };
            let operation = operation.expect("an operation");
            // Its predicate reads the aggregate's port, its row the carries.
            let read = self.at(&pair[0])?.get("port")?;
            let Some(carry) = carried.get(read) else {
                return Ok(None);
            };
            self.clauses.push(Lv::t([
                level_value(item(operation.get("operator")?, 1)?),
                carry.clone(),
                Lv::Int(number),
            ]));
            let mut relabelled = HashMap::new();
            for (port, source) in satisfying_outputs.iter().zip(aggregate_outputs) {
                relabelled.insert(
                    port,
                    carried
                        .get(source)
                        .ok_or(SchemaError::Python("KeyError"))?
                        .clone(),
                );
            }
            carried = relabelled;
        }
        let (mut level_items, mut ports) = (vec![], HashMap::new());
        for (read, port) in values.iter().zip(outputs) {
            let item = if kind_eq(read, "read")? {
                carried.get(self.at(read)?.get("port")?).cloned()
            } else {
                None
            };
            let Some(item) = item else {
                return Ok(None);
            };
            level_items.push(item.clone());
            ports.insert(
                port.address()
                    .ok_or(SchemaError::Python("TypeError"))?
                    .clone(),
                item,
            );
        }
        Ok(Some(S03Level {
            level: Lv::t([join, Lv::Tuple(keys), Lv::Tuple(level_items)]),
            ports,
            below: upstream.map(Box::new),
        }))
    }
}

/// py: `_project/project_sql_emission_rows.py:4635`
/// `_MYSQL_CELL_RECORDS | {"join", "join_value"}`, as its membership test.
#[allow(non_snake_case)] // the Python set, as its membership test
pub fn _MYSQL_S03_RECORDS(kind: &str) -> bool {
    _MYSQL_CELL_RECORDS.contains(&kind) || matches!(kind, "join" | "join_value")
}

/// py: `_project/project_sql_emission_rows.py:5148`
/// Compiled replay's S03 sums and conditional sums (their aggregate_value addresses), from the
/// records alone, as emission derives the statement (mysql_s03_statement; see the Python
/// docstring).
pub fn _mysql_s03_compiled(
    records: &_CompiledRecords,
    entry: &Record,
) -> _Compiled<BTreeSet<Address>> {
    let empty = || -> _Compiled<BTreeSet<Address>> { Ok(BTreeSet::new()) };
    if records
        .keys()
        .any(|address| !_MYSQL_S03_RECORDS(&address.kind) && address.kind != "result")
    {
        return empty();
    }
    let mut walk = S03Walk {
        records,
        units: HashSet::new(),
        sums: vec![],
        clauses: vec![],
    };
    let mut terminal = rec(records, entry.get("terminal")?)?;
    let mut result = None;
    if terminal.address.kind == "result" {
        // MC s03n: the selected declaration's ORDER BY, with no DISTINCT or LIMIT, over its
        // projection row.
        result = Some(terminal);
        terminal = rec(records, terminal.get("input")?)?;
        let result = result.expect("set");
        if result.get("owner")? != entry.get("declaration")?
            || !matches!(result.get("distinct")?, Value::Bool(false))
            || !result.get("limit")?.is_none()
            || !result.get("limit_literal")?.is_none()
        {
            return empty();
        }
        walk.units.insert(result.address.clone());
    }
    let top = walk.level(terminal, entry.get("declaration")?, 0)?;
    let Some(top) = top else {
        return empty();
    };
    if records.keys().any(|address| {
        matches!(
            address.kind.as_str(),
            "row" | "aggregate" | "join" | "result"
        ) && !walk.units.contains(&**address)
    }) {
        return empty();
    }
    let mut levels = vec![];
    let mut current = Some(&top);
    while let Some(level) = current {
        levels.push(level.level.clone());
        current = level.below.as_deref();
    }
    levels.reverse();
    if let Some(result) = result {
        let ports = &top.ports;
        let reader = |item: &Value| -> _Compiled<Option<Lv>> {
            if !kind_eq(item, "read")? {
                return Ok(None);
            }
            Ok(rec(records, item)?
                .get("port")?
                .address()
                .and_then(|port| ports.get(port))
                .cloned())
        };
        let projection = items(result.get("projection")?)?;
        let mut read = vec![];
        for item in projection {
            read.push(reader(item)?);
        }
        let mut order = vec![];
        let mut ordered = vec![];
        for entry in items(result.get("ordering")?)? {
            if super::project_sql_emission_results::compiled_order_key(entry)?.is_some() {
                return empty();
            }
            let [item, way] = items(entry)? else {
                return Err(SchemaError::Python("ValueError"));
            };
            order.push((reader(item)?, way));
            ordered.push(item);
        }
        if read.iter().any(Option::is_none) || order.iter().any(|(item, _)| item.is_none()) {
            return empty();
        }
        let mut read_ports: HashSet<&Value> = HashSet::new();
        for item in projection.iter().chain(ordered.iter().copied()) {
            read_ports.insert(rec(records, item)?.get("port")?);
        }
        let outputs: HashSet<&Value> = items(terminal.get("outputs")?)?.iter().collect();
        if read_ports != outputs {
            return empty();
        }
        let last = levels.last_mut().expect("a level");
        let Lv::Tuple(parts) = last else {
            unreachable!("a level is a tuple")
        };
        parts[2] = Lv::Tuple(read.into_iter().flatten().collect());
        for (item, way) in order {
            walk.clauses.push(Lv::t([
                Lv::s("order"),
                item.expect("checked"),
                level_value(way),
            ]));
        }
    }
    let preserve = text_is(
        records
            .get(&Address::new("policy", 0))
            .ok_or(SchemaError::Python("KeyError"))?
            .get("literal_policy")?,
        "preserve_literals",
    );
    Ok(
        if sum_forms::paired(
            &Lv::Tuple(levels),
            preserve,
            &Lv::Tuple(walk.clauses),
            &Lv::None,
        ) {
            walk.sums.into_iter().collect()
        } else {
            BTreeSet::new()
        },
    )
}

/// py: `_project/project_sql_emission_rows.py:5515`
/// MC G8: the per-order level's shapes as written: the FROM source's three fields and one key,
/// `unique` of its first field, and the joined source's two fields and nothing else.
pub fn _mysql_g8_shapes(ast: &Ast, order: Option<NodeId>, item: Option<NodeId>) -> bool {
    let shape = |id: Option<NodeId>| match id.map(|id| ast.node(id)) {
        Some(Node::ShapeDef(d)) => Some(d),
        _ => None,
    };
    let (Some(order), Some(item)) = (shape(order), shape(item)) else {
        return false;
    };
    let (fields, uniques) = (order.fields(), order.uniques());
    order.items.len() == 4
        && fields.len() == 3
        && uniques.len() == 1
        && ast.get(uniques[0]).field_names == [ast.get(fields[0]).name.clone()]
        && item.items.len() == 2
        && item.fields().len() == 2
}

/// py: `_project/project_sql_emission_rows.py:5534`
/// Compiled replay's MC G8 sums (their aggregate_value addresses), from the records alone, as
/// emission derives the statement (mysql_g8_statement; see the Python docstring).
pub fn mysql_g8_compiled(
    records: &_CompiledRecords,
    entry: &Record,
) -> _Compiled<BTreeSet<Address>> {
    use crate::_project::project_sql_emission_levels as levels_law;
    let empty = || -> _Compiled<BTreeSet<Address>> { Ok(BTreeSet::new()) };
    if records
        .keys()
        .any(|address| !_MYSQL_S03_RECORDS(&address.kind))
    {
        return empty();
    }
    let mut chain: Vec<&Record> = vec![];
    let mut current = rec(records, entry.get("terminal")?)?;
    while matches!(current.address.kind.as_str(), "row" | "aggregate")
        && chain.len() < records.len()
    {
        chain.push(current);
        current = rec(records, current.get("input")?)?;
    }
    chain.reverse();
    let mut units: HashSet<&Address> = chain.iter().map(|unit| &unit.address).collect();
    if current.address.kind == "join" {
        units.insert(&current.address);
    } else if current.address.kind != "source" {
        return empty();
    }
    if records.keys().any(|address| {
        matches!(address.kind.as_str(), "row" | "aggregate" | "join") && !units.contains(&**address)
    }) {
        return empty();
    }
    let mut groups: Vec<Vec<&Record>> = vec![];
    for unit in &chain {
        match groups.last_mut() {
            Some(group) if group[0].get("owner")? == unit.get("owner")? => group.push(unit),
            _ => groups.push(vec![unit]),
        }
    }
    let field = |port: &Record, side: &str| -> _Compiled<Lv> {
        let source = rec(records, port.get("source")?)?;
        Ok(Lv::t([
            Lv::s(side),
            level_value(source.get("ordinal")?),
            sum_forms::carrier(text_of(source.get("physical")?)).map_or(Lv::None, Lv::Str),
        ]))
    };
    let tagged = |tag: &str, index: usize| Lv::t([Lv::s(tag), Lv::Int(index as i64)]);
    let mut levels: Vec<Lv> = vec![];
    let mut sums: Vec<Address> = vec![];
    let mut lower: Option<(&Address, &[Value])> = None;
    for (index, group) in groups.iter().enumerate() {
        let mut kinds: Vec<&str> = vec![];
        for unit in group {
            kinds.push(if unit.address.kind == "aggregate" {
                "aggregate"
            } else {
                // A stage that is not a str matches no shape.
                text_of(unit.get("stage")?).unwrap_or("\0")
            });
        }
        let lets = kinds.iter().filter(|kind| **kind == "let").count();
        let shape = kinds.get(lets..).unwrap_or(&[]);
        if !matches!(
            shape,
            ["projection"]
                | ["where", "projection"]
                | ["aggregate", "projection"]
                | ["where", "aggregate", "projection"]
        ) || try_any(group.iter().zip(&kinds), |(unit, kind)| {
            Ok(
                unit.address.kind == "row"
                    && unit.get("predicate")?.is_none() == (*kind == "where"),
            )
        })? {
            return empty();
        }
        let below = rec(records, group[0].get("input")?)?;
        let mut meaning: HashMap<&Address, Lv> = HashMap::new();
        let mut join = Lv::None;
        if index > 0 {
            let (address, outputs) = lower.expect("a level below");
            if below.address != *address {
                return empty();
            }
            for (position, port) in outputs.iter().enumerate() {
                if let Some(port) = port.address() {
                    meaning.insert(port, tagged("U", position));
                }
            }
        } else if below.address.kind == "source" {
            for (port, record) in records {
                if port.kind == "port" && names(record.get("owner")?, &below.address) {
                    meaning.insert(port, field(record, "A")?);
                }
            }
        } else {
            let mut uses: Vec<&Record> = vec![];
            for r#use in items(below.get("inputs")?)? {
                uses.push(rec(records, r#use)?);
            }
            let predicate = below.get("predicate")?;
            let operands: &[Value] = if !predicate.is_none() && kind_eq(predicate, "operation")? {
                items(rec(records, predicate)?.get("operands")?)?
            } else {
                &[]
            };
            if !matches!(below.get("equalities")?, Value::Tuple(items) if items.is_empty())
                || uses.len() != 2
                || *uses[0].get("ordinal")? != Value::Int(0)
                || *uses[1].get("ordinal")? != Value::Int(1)
                || try_any(&uses, |r#use| {
                    Ok(!kind_eq(r#use.get("producer")?, "source")?)
                })?
                || uses[0].get("producer")? == uses[1].get("producer")?
                || operands.len() != 2
                || !rec(records, predicate)?
                    .get("operator")?
                    .is_pair("comparison", "==")
                || try_any(operands, |item| Ok(!kind_eq(item, "read")?))?
            {
                return empty();
            }
            // A read of a JOIN input's source port: its side and field.
            let side = |read: &Value| -> _Compiled<Option<Lv>> {
                let record = rec(records, read)?;
                let r#use = rec(records, record.get("use")?)?;
                let port = rec(records, record.get("port")?)?;
                if !uses.contains(&r#use) || port.get("owner")? != r#use.get("producer")? {
                    return Ok(None);
                }
                let side = match r#use.get("ordinal")? {
                    Value::Int(0) | Value::Bool(false) => "A",
                    Value::Int(1) | Value::Bool(true) => "B",
                    _ => return Err(SchemaError::Python("IndexError")),
                };
                Ok(Some(field(port, side)?))
            };
            for (port, record) in records {
                if port.kind != "port" {
                    continue;
                }
                let value = record.get("source")?;
                if !value.is_none()
                    && names(record.get("owner")?, &below.address)
                    && kind_eq(value, "join_value")?
                    && let Some(found) = side(rec(records, value)?.get("input")?)?
                {
                    meaning.insert(port, found);
                }
            }
            // The style page's keys: `unique` of the FROM source's first field, and none of
            // the joined source.
            let mut uniques = vec![];
            for (address, record) in records {
                if address.kind == "source_unique" {
                    let mut ordinals = vec![];
                    for port in items(record.get("fields")?)? {
                        ordinals.push(rec(records, port)?.get("ordinal")?);
                    }
                    uniques.push((record.get("source")?, ordinals));
                }
            }
            if uniques.len() != 1
                || uniques[0].0 != uses[0].get("producer")?
                || uniques[0].1.len() != 1
                || *uniques[0].1[0] != Value::Int(0)
            {
                return empty();
            }
            let left = side(&operands[0])?.unwrap_or(Lv::None);
            let right = side(&operands[1])?.unwrap_or(Lv::None);
            let mut carriers = vec![];
            for r#use in &uses {
                let mut fields = vec![];
                for item in items(rec(records, r#use.get("producer")?)?.get("fields")?)? {
                    let physical = rec(records, item)?.get("physical")?;
                    fields.push(sum_forms::carrier(text_of(physical)).map_or(Lv::None, Lv::Str));
                }
                carriers.push(Lv::Tuple(fields));
            }
            let [first, second] = <[Lv; 2]>::try_from(carriers).expect("two uses");
            join = Lv::t([level_value(below.get("kind")?), left, right, first, second]);
        }
        let read = |address: &Value, meaning: &HashMap<&Address, Lv>| -> _Compiled<Option<Lv>> {
            if !kind_is_of(address, "read") {
                return Ok(None);
            }
            Ok(rec(records, address)?
                .get("port")?
                .address()
                .and_then(|port| meaning.get(port))
                .cloned())
        };
        let mut level_lets: Vec<Lv> = vec![];
        let mut keys: Vec<Option<Lv>> = vec![];
        let mut values: Vec<Lv> = vec![];
        let mut level_items: Vec<Lv> = vec![];
        let mut projected: HashSet<i64> = HashSet::new();
        let aggregated = kinds.contains(&"aggregate");
        for unit in group {
            let outputs = items(unit.get("outputs")?)?;
            if unit.address.kind == "aggregate" {
                let unit_keys = items(unit.get("keys")?)?;
                let unit_values = items(unit.get("values")?)?;
                keys = vec![];
                for key in unit_keys {
                    keys.push(read(key, &meaning)?);
                }
                for address in unit_values {
                    let value = rec(records, address)?;
                    let arguments = items(value.get("arguments")?)?;
                    if value_truthy(value.get("order_by")?) || arguments.len() > 1 {
                        return empty();
                    }
                    let argument = match arguments.first() {
                        Some(argument) => match read(argument, &meaning)? {
                            Some(found) => found,
                            None => return empty(),
                        },
                        None => Lv::None,
                    };
                    let function = value.get("function")?;
                    values.push(Lv::t([level_value(function), argument]));
                    if text_is(function, "sum") {
                        sums.push(
                            address
                                .address()
                                .ok_or(SchemaError::Python("TypeError"))?
                                .clone(),
                        );
                    }
                }
                for port in outputs {
                    let source = rec(records, port)?.get("source")?;
                    let Some(port) = port.address() else {
                        return Err(SchemaError::Python("TypeError"));
                    };
                    if let Some(position) = unit_keys.iter().position(|key| key == source) {
                        meaning.insert(port, tagged("K", position));
                    } else if let Some(position) =
                        unit_values.iter().position(|value| value == source)
                    {
                        meaning.insert(port, tagged("V", position));
                    } else {
                        return empty();
                    }
                }
                continue;
            }
            let unit_values = items(unit.get("values")?)?;
            if unit_values.len() != outputs.len() {
                return empty();
            }
            let stage = unit.get("stage")?;
            for (position, (address, port)) in unit_values.iter().zip(outputs).enumerate() {
                let Some(found) = read(address, &meaning)? else {
                    return empty();
                };
                let port = port.address().ok_or(SchemaError::Python("TypeError"))?;
                if text_is(stage, "let") && position == outputs.len() - 1 {
                    if found.at(0).is("L") {
                        return empty();
                    }
                    meaning.insert(port, tagged("L", level_lets.len()));
                    level_lets.push(found);
                } else if !text_is(stage, "projection") {
                    meaning.insert(port, found);
                } else if aggregated {
                    let at = match found.at(1) {
                        Lv::Int(at) => at,
                        _ => return empty(),
                    };
                    if found.at(0).is("V") {
                        projected.insert(at);
                    } else if !found.at(0).is("K") {
                        return empty();
                    }
                    let slot = |all: &[Lv]| all.get(at as usize).cloned();
                    level_items.push(if found.at(0).is("K") {
                        let key = keys
                            .get(at as usize)
                            .ok_or(SchemaError::Python("IndexError"))?
                            .clone()
                            .unwrap_or(Lv::None);
                        Lv::t([Lv::s("read"), key])
                    } else {
                        slot(&values).ok_or(SchemaError::Python("IndexError"))?
                    });
                } else {
                    level_items.push(Lv::t([Lv::s("read"), found]));
                }
            }
        }
        // MC G1: each `let` of an aggregate level read only by its sums, in its WHERE as
        // anywhere else; each sum read by its level's projection, so that the law sees it.
        let count_none = Lv::t([Lv::s("count"), Lv::None]);
        if keys.iter().any(Option::is_none)
            || values.iter().enumerate().any(|(position, item)| {
                item.at(0).is("sum") && !projected.contains(&(position as i64))
            })
            || level_items
                .iter()
                .any(|item| item.at(1).is_none() && *item != count_none)
            || !level_lets.is_empty()
                && (!aggregated || {
                    let at = kinds
                        .iter()
                        .position(|kind| *kind == "aggregate")
                        .expect("aggregated");
                    let below: Vec<&Record> = if at == 0 {
                        group.iter().rev().copied().collect()
                    } else {
                        group[..at].iter().rev().copied().collect()
                    };
                    !_mysql_compiled_lets(records, &below, group[at])?
                })
        {
            return empty();
        }
        let last = group.last().expect("a unit");
        lower = Some((&last.address, items(last.get("outputs")?)?));
        levels.push(Lv::t([
            join,
            Lv::Bool(kinds.contains(&"where")),
            Lv::Tuple(level_lets),
            Lv::Tuple(
                keys.into_iter()
                    .map(|key| key.unwrap_or(Lv::None))
                    .collect(),
            ),
            Lv::Tuple(level_items),
        ]));
    }
    Ok(if levels_law::chain(&Lv::Tuple(levels)) {
        sums.into_iter().collect()
    } else {
        BTreeSet::new()
    })
}

/// py: `_project/project_sql_emission_rows.py:5773`
/// `_MYSQL_S03_PLAN_TABLES | {"filters", "let_values"}`, as its membership test.
#[allow(non_snake_case)] // the Python set, as its membership test
pub fn _MYSQL_G8_PLAN_TABLES(name: &str) -> bool {
    _MYSQL_S03_PLAN_TABLES(name) || matches!(name, "filters" | "let_values")
}

/// py: `_project/project_sql_emission_rows.py:5774`
pub const _MYSQL_G8_AUTHORED: &[&str] = &[
    "span",
    "name",
    "from_clause",
    "group_by_clause",
    "select_items",
    "join_clauses",
    "naming_declarations",
    "where_clause",
];

/// `getattr(definition, "name", None)` of an authored definition.
fn any_definition_name(ast: &Ast, definition: NodeId) -> Option<&str> {
    Some(match ast.node(definition) {
        Node::TypeDef(d) => &d.name,
        Node::EnumDef(d) => &d.name,
        Node::ConstraintDef(d) => &d.name,
        Node::DeriveDef(d) => &d.name,
        Node::ShapeDef(d) => &d.name,
        Node::FunctionDef(d) => &d.name,
        Node::RelationshipTemplate(d) => &d.name,
        _ => return relation_definition_name(ast, definition),
    })
}

/// py: `_project/project_sql_emission_rows.py:5777`
/// MC G8: whether this MySQL statement is a chain of levels (levels.chain), from its plan and
/// bound contract (see the Python docstring). No statement is one while emission derives as
/// main (AS_MAIN).
pub fn mysql_g8_statement(ast: &Ast, request: &PreparedEmission) -> bool {
    use crate::_project::project_sql_emission_aggregation::function_name;
    use crate::_project::project_sql_emission_levels as levels_law;
    use crate::_project::project_sql_emission_sum_forms::{self as forms, Lv};
    use pietto_ast::ast_nodes::AuthoredJoinKind;
    use pietto_plan::_project::project_sql_plan::ProjectSQLBoundaryReason as Reason;
    use pietto_plan::py::ProjectSQLBoundaryOrProjectSQLJoinTail as Boundary;
    use std::collections::{HashMap, HashSet};
    use std::sync::Arc;
    type R = *const ProjectSQLPlanRef;
    let key = |r: &Arc<ProjectSQLPlanRef>| Arc::as_ptr(r);
    let plan = request.plan().unwrap_or_else(|error| raise(error));
    let plan = &*plan;
    if AS_MAIN.get()
        || request.family != "mysql"
        || plan.blocks.is_empty()
        || plan_tables(plan)
            .iter()
            .any(|(name, held)| *held && !_MYSQL_G8_PLAN_TABLES(name))
        || !mysql_sum_lets(ast, plan)
    {
        return false;
    }
    let owner = &plan.scope.selected_owner;
    let module = &plan.scope.completed.semantic_result.modules[owner.module_position as usize];
    if plan
        .sources
        .iter()
        .any(|binding| !std::ptr::eq(&*binding.module, &**module))
    {
        return false;
    }
    let mut groups: Vec<Vec<&Arc<pietto_plan::_project::project_sql_plan::ProjectSQLSelectBlock>>> =
        Vec::new();
    for block in &plan.blocks {
        match groups.last_mut() {
            Some(group) if Arc::ptr_eq(&group[0].definition, &block.definition) => {
                group.push(block)
            }
            _ => groups.push(vec![block]),
        }
    }
    // The chain as written, top first, by name in the selected module.
    let definitions = authored_definitions(ast, module);
    let mut named: HashMap<Option<&str>, Option<NodeId>> = HashMap::new();
    for definition in &definitions {
        let name = any_definition_name(ast, *definition);
        let value = if named.contains_key(&name) {
            None
        } else {
            Some(*definition)
        };
        named.insert(name, value);
    }
    let get = |name: Option<&str>| named.get(&name).copied().flatten();
    let is_source = |name: &str| {
        matches!(
            get(Some(name)).map(|id| ast.node(id)),
            Some(Node::SourceDef(_))
        )
    };
    let mut written: Vec<S03Def> = Vec::new();
    let mut current = Some(definitions[owner.declaration_position as usize]);
    while let Some(id) = current
        && written.len() < groups.len()
        && let Some(definition) = s03_def(ast, id)
    {
        let allowed = [
            "group_by_clause",
            "select_items",
            "join_clauses",
            "naming_declarations",
            "where_clause",
        ];
        let body = authored_body(ast, id).expect("a query or table");
        if definition.from_clause.binding_name.is_some()
            || body.set.iter().any(|name| !allowed.contains(name))
        {
            return false;
        }
        current = get(Some(definition.from_clause.source_name.as_str()));
        written.push(definition);
    }
    let route = written
        .last()
        .is_some_and(|last| !last.join_clauses.is_empty());
    let joined = if route {
        _written_join(
            ast,
            written.last().expect("route"),
            &is_source,
            &[AuthoredJoinKind::Left],
        )
    } else {
        None
    };
    let Some(Node::SourceDef(bottom_source)) = current.map(|id| ast.node(id)) else {
        return false;
    };
    let shapes_hold = || {
        let Some((_, declaration, _)) = joined else {
            return false;
        };
        let Expr::NameExpr(target) = declaration.expression else {
            return false;
        };
        let joined_shape = match get(Some(ast.get(target).name.as_str())).map(|id| ast.node(id)) {
            Some(Node::SourceDef(s)) => s.shape_name.as_deref(),
            _ => None,
        };
        _mysql_g8_shapes(
            ast,
            get(bottom_source.shape_name.as_deref()),
            get(joined_shape),
        )
    };
    if written.len() != groups.len()
        || written[..written.len().saturating_sub(1)]
            .iter()
            .any(|d| !d.join_clauses.is_empty())
        || route && !shapes_hold()
        || written
            .iter()
            .map(|d| d.naming_declarations.len())
            .sum::<usize>()
            != plan.let_values.len() + usize::from(route)
    {
        return false;
    }
    let text = |bytes: &[u8]| std::str::from_utf8(bytes).expect("UTF-8").to_owned();
    let mut carriers: HashMap<String, HashMap<String, (i64, Option<String>)>> = HashMap::new();
    for (name, source) in read_sources(ast, plan, request) {
        let value = if carriers.contains_key(&name) {
            HashMap::new()
        } else {
            source
                .fields
                .iter()
                .map(|f| {
                    (
                        f.name.clone(),
                        (f.ordinal, forms::carrier(Some(&text(&f.representation)))),
                    )
                })
                .collect()
        };
        carriers.insert(name, value);
    }
    fn by_ref<T>(
        items: &[Arc<T>],
        r: impl Fn(&T) -> &Arc<ProjectSQLPlanRef>,
    ) -> HashMap<R, &Arc<T>> {
        items
            .iter()
            .map(|item| (Arc::as_ptr(r(item)), item))
            .collect()
    }
    let bindings = by_ref(&plan.sources, |b| &b.r#ref);
    let stages = by_ref(&plan.stage_ports, |p| &p.r#ref);
    let inputs = by_ref(&plan.input_ports, |p| &p.r#ref);
    let sources = by_ref(&plan.source_ports, |p| &p.r#ref);
    let joins = by_ref(&plan.join_ports, |p| &p.r#ref);
    let join_inputs = by_ref(&plan.join_inputs, |i| &i.r#ref);
    let lets = by_ref(&plan.let_values, |v| &v.port);
    let keys = by_ref(&plan.group_keys, |k| &k.r#ref);
    let aggregates = by_ref(&plan.aggregates, |v| &v.r#ref);
    let stage_block = |r: &Arc<ProjectSQLPlanRef>| stages.get(&key(r)).map(|s| key(&s.block));
    // A read qualified by a definition's name above the bottom level is G4's (D77.24).
    let bottom: HashSet<R> = groups[0].iter().map(|block| key(&block.r#ref)).collect();
    let outside = |r: &Arc<ProjectSQLPlanRef>| !stage_block(r).is_some_and(|b| bottom.contains(&b));
    if plan.expressions.iter().any(|expression| {
        matches!(expression, PlanExpr::ProjectSQLReference(e)
            if matches!(e.expression, pietto_plan::py::NameExprOrDottedNameExpr::DottedNameExpr(_)) && outside(&e.port))
    }) || plan.group_keys.iter().any(|k| {
        use pietto_plan::_project::project_sql_plan_aggregation::GroupKey as G;
        let item = match &k.source {
            G::ProjectGroupKeyFact(f) => f.item,
            G::ProjectComputedGroupKeyFact(f) => f.item,
            G::ProjectJoinedGroupKeyOccurrence(f) => f.item,
            G::ProjectJoinedComputedGroupKeyOccurrence(f) => f.item,
        };
        matches!(ast.get(item).key, pietto_ast::ast_nodes::NameOrDotted::DottedNameExpr(_)) && outside(&k.input)
    }) {
        return false;
    }
    // A source port as a column of `side`.
    let field = |port: Option<&&Arc<pietto_plan::_project::project_sql_plan::ProjectSQLPort>>,
                 side: &str|
     -> Lv {
        let Some(binding) = port.and_then(|port| bindings.get(&key(&port.owner))) else {
            return Lv::None;
        };
        let port = port.expect("bound");
        match carriers
            .get(ast.get(binding.declaration).name.as_str())
            .and_then(|fields| fields.get(port.identity.name.as_str()))
        {
            Some((ordinal, Some(carrier))) => {
                Lv::t([Lv::s(side), Lv::Int(*ordinal), Lv::s(carrier)])
            }
            _ => Lv::None,
        }
    };
    // The input port, `let` value, key or aggregate a stage port carries.
    let origin = |r: Option<&Arc<ProjectSQLPlanRef>>| -> Option<Arc<ProjectSQLPlanRef>> {
        let mut r = r?.clone();
        while let Some(stage) = stages
            .get(&key(&r))
            .filter(|_| !lets.contains_key(&key(&r)))
        {
            r = stage.source.clone();
        }
        Some(r)
    };
    let side_of = |ordinal: i64| match ordinal {
        0 => "A",
        1 => "B",
        _ => panic!("IndexError: string index out of range"),
    };
    let mut chain = Vec::new();
    let mut exports: HashMap<R, Lv> = HashMap::new();
    for (index, blocks) in groups.iter().enumerate() {
        let boundary = &blocks[0].boundary;
        let kinds: Vec<Stage> = blocks.iter().map(|block| block.kind).collect();
        let lowest = index == 0;
        let same_boundary = |b: &Boundary| match (b, boundary) {
            (Boundary::ProjectSQLBoundary(a), Boundary::ProjectSQLBoundary(b)) => Arc::ptr_eq(a, b),
            (Boundary::ProjectSQLJoinTail(a), Boundary::ProjectSQLJoinTail(b)) => Arc::ptr_eq(a, b),
            _ => false,
        };
        if blocks.iter().any(|block| !same_boundary(&block.boundary)) {
            return false;
        }
        if route && lowest {
            if kinds != [Stage::Aggregate, Stage::Projection] || plan.joins.len() != 1 {
                return false;
            }
        } else {
            let Boundary::ProjectSQLBoundary(b) = boundary else {
                return false;
            };
            let lets_count = kinds.iter().filter(|k| **k == Stage::Let).count();
            let shaped = [
                &[][..],
                &[Stage::Where],
                &[Stage::Aggregate],
                &[Stage::Where, Stage::Aggregate],
            ]
            .iter()
            .any(|middle| {
                let expected: Vec<Stage> = std::iter::repeat_n(Stage::Let, lets_count)
                    .chain(middle.iter().copied())
                    .chain([Stage::Projection])
                    .collect();
                kinds == expected
            });
            if b.reason
                != if lowest {
                    Reason::SourceInput
                } else {
                    Reason::NamedInput
                }
                || if lowest {
                    !bindings.contains_key(&key(&b.r#use.producer))
                } else {
                    !Arc::ptr_eq(&b.r#use.producer, &groups[index - 1][0].definition)
                }
                || !shaped
            {
                return false;
            }
        }
        let names: Vec<
            &Arc<pietto_plan::_project::project_sql_plan_expressions::ProjectSQLLetValue>,
        > = blocks
            .iter()
            .filter(|block| block.kind == Stage::Let)
            .flat_map(|block| {
                let stages = &stages;
                plan.let_values.iter().filter(move |value| {
                    stages
                        .get(&key(&value.port))
                        .is_some_and(|s| Arc::ptr_eq(&s.block, &block.r#ref))
                })
            })
            .collect();
        // A column this level reads: an input, JOIN or `let` port.
        let owned = |r: Option<Arc<ProjectSQLPlanRef>>| -> Lv {
            let Some(r) = r else { return Lv::None };
            if let Some(value) = lets.get(&key(&r)) {
                return names
                    .iter()
                    .position(|n| Arc::ptr_eq(n, value))
                    .map_or(Lv::None, |position| {
                        Lv::t([Lv::s("L"), Lv::Int(position as i64)])
                    });
            }
            if let Some(port) = joins.get(&key(&r)).filter(|_| route && lowest) {
                let port = if port.input.is_none() {
                    joins.get(&key(&port.source))
                } else {
                    Some(port)
                };
                let Some(port) = port else { return Lv::None };
                let Some(item) = port.input.as_ref().and_then(|i| join_inputs.get(&key(i))) else {
                    return Lv::None;
                };
                return field(sources.get(&key(&port.source)), side_of(item.ordinal));
            }
            let ports = match boundary {
                Boundary::ProjectSQLBoundary(b) => &b.r#use.ports[..],
                Boundary::ProjectSQLJoinTail(_) => &[],
            };
            let Some(port) = inputs
                .get(&key(&r))
                .filter(|port| ports.iter().any(|p| Arc::ptr_eq(p, port)))
            else {
                return Lv::None;
            };
            let producer = port.producer_port.as_ref();
            if lowest {
                return field(producer.and_then(|p| sources.get(&key(p))), "A");
            }
            producer
                .and_then(|p| exports.get(&key(p)))
                .cloned()
                .unwrap_or(Lv::None)
        };
        // The expression `r` as a read of a column, or None.
        let operand = |r: &Arc<ProjectSQLPlanRef>| -> Lv {
            match _planned(plan, r) {
                Some(PlanExpr::ProjectSQLReference(e)) => owned(origin(Some(&e.port))),
                Some(PlanExpr::ProjectSQLJoinedReference(e)) => owned(origin(Some(&e.port))),
                _ => Lv::None,
            }
        };
        let mut level_lets = Vec::new();
        for value in &names {
            let column = operand(&value.expression);
            if matches!(&column, Lv::None)
                || matches!(column.items()[0], Lv::Str(ref s) if s == "L")
            {
                return false;
            }
            level_lets.push(column);
        }
        let projection = blocks.last().expect("a group");
        let mut items = Vec::new();
        let mut level_keys = Vec::new();
        let mut join = Lv::None;
        if let Some(at) = kinds.iter().position(|k| *k == Stage::Aggregate) {
            let Some(aggregation) = plan
                .aggregations
                .iter()
                .find(|a| Arc::ptr_eq(&a.block, &blocks[at].r#ref))
            else {
                return false;
            };
            level_keys = aggregation
                .keys
                .iter()
                .map(|k| {
                    keys.get(&key(k))
                        .map_or(Lv::None, |k| owned(origin(Some(&k.input))))
                })
                .collect();
            let mut values: HashMap<R, Lv> = HashMap::new();
            for r in &aggregation.aggregates {
                let Some(value) = aggregates.get(&key(r)) else {
                    return false;
                };
                if !value.order_by.is_empty() || value.arguments.len() > 1 {
                    return false;
                }
                let function = function_name(ast, &value.source).map_or(Lv::None, Lv::Str);
                let read = value.arguments.first().map_or(Lv::None, operand);
                if !value.arguments.is_empty() && matches!(read, Lv::None) {
                    return false;
                }
                values.insert(key(&value.r#ref), Lv::t([function, read]));
            }
            let projections: HashMap<R, &Arc<ProjectSQLPlanRef>> = plan
                .aggregate_projections
                .iter()
                .filter(|item| Arc::ptr_eq(&item.block, &projection.r#ref))
                .map(|item| (key(&item.export), &item.input))
                .collect();
            for export in &projection.exports {
                let found = origin(projections.get(&key(export)).copied());
                let found = found.as_ref().map(key);
                if let Some(found) = found.filter(|f| keys.contains_key(f)) {
                    let position = aggregation
                        .keys
                        .iter()
                        .position(|k| key(k) == found)
                        .expect("ValueError: tuple.index(x): x not in tuple");
                    items.push(Lv::t([Lv::s("read"), level_keys[position].clone()]));
                } else if let Some(value) = found.and_then(|f| values.get(&f)) {
                    items.push(value.clone());
                } else {
                    return false;
                }
            }
        } else {
            let projections: HashMap<R, &Arc<ProjectSQLPlanRef>> = plan
                .projections
                .iter()
                .filter(|item| Arc::ptr_eq(&item.block, &projection.r#ref))
                .map(|item| (key(&item.export), &item.expression))
                .collect();
            for export in &projection.exports {
                let column = projections
                    .get(&key(export))
                    .map_or(Lv::None, |e| operand(e));
                if matches!(column, Lv::None) {
                    return false;
                }
                items.push(Lv::t([Lv::s("read"), column]));
            }
        }
        if route && lowest {
            let the_join = &plan.joins[0];
            let on = the_join.on.as_ref().and_then(|on| _planned(plan, on));
            let join_item = join_inputs.get(&key(&the_join.inputs.0));
            let joined_item = join_inputs.get(&key(&the_join.inputs.1));
            let Some(PlanExpr::ProjectSQLComparison(on)) = on else {
                return false;
            };
            let (Some(join_item), Some(joined_item)) = (join_item, joined_item) else {
                return false;
            };
            if !the_join.equalities.is_empty() || ast.get(on.expression).operator != "==" {
                return false;
            }
            let end = |side: &Arc<ProjectSQLPlanRef>| -> Lv {
                let port = _planned(plan, side)
                    .and_then(crate::_project::project_sql_emission_scopes::expression_port)
                    .and_then(|p| joins.get(&key(p)));
                let Some(port) = port else { return Lv::None };
                match port.input.as_ref().and_then(|i| join_inputs.get(&key(i))) {
                    Some(item) => field(sources.get(&key(&port.source)), side_of(item.ordinal)),
                    None => Lv::None,
                }
            };
            let layout = |item: &Arc<
                pietto_plan::_project::project_sql_plan_joins::ProjectSQLJoinInput,
            >| {
                let fields = item
                    .producer
                    .as_ref()
                    .and_then(|p| bindings.get(&key(p)))
                    .and_then(|binding| carriers.get(ast.get(binding.declaration).name.as_str()));
                let mut values: Vec<&(i64, Option<String>)> =
                    fields.map(|f| f.values().collect()).unwrap_or_default();
                values.sort();
                Lv::Tuple(
                    values
                        .into_iter()
                        .map(|(_, carrier)| carrier.clone().map_or(Lv::None, Lv::Str))
                        .collect(),
                )
            };
            join = Lv::t([
                Lv::s(the_join.kind.value()),
                end(&on.left),
                end(&on.right),
                layout(join_item),
                layout(joined_item),
            ]);
        }
        let count = |item: &Lv| matches!(item.items(), [Lv::Str(s), Lv::None] if s == "count");
        if level_keys.iter().any(|k| matches!(k, Lv::None))
            || items
                .iter()
                .any(|item| matches!(item.items()[1], Lv::None) && !count(item))
        {
            return false;
        }
        exports = projection
            .exports
            .iter()
            .enumerate()
            .map(|(position, export)| (key(export), Lv::t([Lv::s("U"), Lv::Int(position as i64)])))
            .collect();
        chain.push(Lv::t([
            join,
            Lv::Bool(kinds.contains(&Stage::Where)),
            Lv::Tuple(level_lets),
            Lv::Tuple(level_keys),
            Lv::Tuple(items),
        ]));
    }
    levels_law::chain(&Lv::Tuple(chain))
}

/// py: `_project/project_sql_emission_rows.py:6113`
pub const TEXT_WIDTH_OBLIGATION: &str = "text_result_width";

/// py: `_project/project_sql_emission_rows.py:6114`
pub const TEXT_PROFILE: &[(&str, &[&str])] = &[
    ("postgres", &["UTF8", "C", "NO PAD"]),
    ("mysql", &["utf8mb4", "utf8mb4_0900_bin", "NO PAD"]),
];

/// py: `_project/project_sql_emission_rows.py:6121`
pub struct SQLParameterRead {
    /// A plan parameter read, or a window argument reading a header parameter.
    pub original: pietto_plan::_project::project_sql_emission_parameters::Original,
    pub r#use: std::sync::Arc<pietto_plan::_project::project_sql_emission_parameters::NativeUse>,
    pub physical_type: String,
    pub realization: std::sync::Arc<crate::_project::project_sql_emission_rows::Realization>,
}
impl PartialEq for SQLParameterRead {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for SQLParameterRead {}
impl std::hash::Hash for SQLParameterRead {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// `parameter_realization`'s type, the `forge-hooks` replacement's (`physical.parameter_realization`).
#[cfg(feature = "forge-hooks")]
pub type ParameterRealization =
    fn(
        &str,
        &str,
        bool,
        bool,
        &pietto_plan::_project::project_sql_emission_parameters::PyValue,
        Option<(i64, i64)>,
    ) -> Result<std::sync::Arc<Realization>, pietto_plan::_project::project_sql_plan::Raised>;

/// py: `_project/project_sql_emission_rows.py:6130`
/// `value` is `PyValue::None` for Python None; `ValueError`s are `Err`.
pub fn parameter_realization(
    family: &str,
    tag: &str,
    nullable: bool,
    bound: bool,
    value: &pietto_plan::_project::project_sql_emission_parameters::PyValue,
    decimal: Option<(i64, i64)>,
) -> Result<std::sync::Arc<Realization>, pietto_plan::_project::project_sql_plan::Raised> {
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) =
        crate::_project::forge_hooks::hook::<ParameterRealization>("physical.parameter_realization")
    {
        return replaced(family, tag, nullable, bound, value, decimal);
    }
    use pietto_plan::_project::project_sql_emission_parameters::{self as parameters, PyValue};
    use pietto_plan::_project::project_sql_plan::Raised;
    let nullable_ = crate::py::BoolOrStr::Bool(nullable);
    let made = |storage: Dict, domain: Dict, proven: Option<(i64, i64)>, binding: bool| {
        let mut realization = Realization::new(tag, storage, nullable_.clone(), domain, proven);
        realization.binding = binding;
        Ok(std::sync::Arc::new(realization))
    };
    let Some(kind) = parameters::parameter_physical(family, tag) else {
        return Err(Raised::value_error("query parameter type"));
    };
    let mut storage = dict(&[("kind", kind)]);
    let is_none = matches!(value, PyValue::None);
    if parameters::PARAMETER_VALUE_TYPES.contains(&tag) {
        if bound && !(is_none || parameters::parameter_valid(tag, value, family, decimal)) {
            return Err(Raised::value_error("query parameter value"));
        }
        let domain = match tag {
            "Decimal" => {
                let Some((precision, scale)) = decimal else {
                    return Err(Raised::value_error("query parameter type"));
                };
                storage.insert("precision".to_owned(), int_value(precision));
                storage.insert("scale".to_owned(), int_value(scale));
                let mut domain = dict(&[("kind", "decimal")]);
                domain.insert("precision".to_owned(), int_value(precision));
                domain.insert("scale".to_owned(), int_value(scale));
                domain
            }
            "Timestamp" => {
                storage.insert("fractional_seconds".to_owned(), int_value(6));
                dict(&[("kind", "timestamp")])
            }
            "Date" => dict(&[("kind", "date")]),
            _ => dict(&[("kind", "uuid"), ("encoding", "standard_bytes")]),
        };
        return made(storage, domain, None, false);
    }
    let profile = |width: pyvalue::json::Value| -> Dict {
        let (_, [encoding, collation, padding]) = TEXT_PROFILE
            .iter()
            .find(|(f, _)| *f == family)
            .map(|(f, p)| (f, [p[0], p[1], p[2]]))
            .expect("TEXT_PROFILE[family]");
        let mut domain = dict(&[("kind", "text")]);
        domain.insert("max_characters".to_owned(), width);
        for (key, text) in [
            ("encoding", encoding),
            ("collation", collation),
            ("padding", padding),
        ] {
            domain.insert(key.to_owned(), str_value(text));
        }
        domain
    };
    if bound && (tag == "Int" || tag == "Text") {
        if !is_none && !parameters::value_valid(tag, value, family) {
            return Err(Raised::value_error("query parameter value"));
        }
        if tag == "Int" {
            let exact = match value {
                PyValue::Int(n) => n.decimal_unlimited().parse::<i64>().expect("valid Int"),
                _ => 0,
            };
            let mut domain = dict(&[("kind", "int_range")]);
            domain.insert("min".to_owned(), str_value(&exact.to_string()));
            domain.insert("max".to_owned(), str_value(&exact.to_string()));
            return made(storage, domain, Some((exact, exact)), false);
        }
        let width = match value {
            PyValue::Str(text) => text.as_str().expect("valid Text").chars().count() as i64,
            _ => 0,
        };
        return made(storage, profile(int_value(width)), None, false);
    }
    match tag {
        "Bool" => made(storage, dict(&[("kind", "bool01")]), None, false),
        "Float" => made(storage, dict(FINITE_FLOAT), None, false),
        "Int" => {
            let mut domain = dict(&[("kind", "int_range")]);
            domain.insert("min".to_owned(), str_value(&SIGNED64.0.to_string()));
            domain.insert("max".to_owned(), str_value(&SIGNED64.1.to_string()));
            made(storage, domain, Some(SIGNED64), true)
        }
        "Text" => made(storage, profile(pyvalue::json::Value::Null), None, true),
        _ => Err(Raised::value_error("query parameter type")),
    }
}

/// py: `_project/project_sql_emission_rows.py:6227`
pub fn deferred_int(
    storage: Option<&Dict>,
    nullable: &crate::py::BoolOrStr,
) -> Option<std::sync::Arc<Realization>> {
    let storage = storage?;
    let (low, high) = signed_range(storage)?;
    let mut domain = dict(&[("kind", "int_range")]);
    domain.insert("min".to_owned(), str_value(&low.to_string()));
    domain.insert("max".to_owned(), str_value(&high.to_string()));
    let mut realization = Realization::new(
        "Int",
        storage.clone(),
        nullable.clone(),
        domain,
        Some((low, high)),
    );
    realization.binding = true;
    realization.obligation = Some(INT_RANGE_OBLIGATION.to_owned());
    Some(std::sync::Arc::new(realization))
}

/// A row value's `original`: the plan expression on the project path; on the compiled path
/// (`_emit_compiled`) the compiled plan's value (`plan.expressions[address]`) or, for an
/// operation, its expression identity.
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum RowOriginal {
    Project(pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression),
    Compiled(pietto_plan::_project::project_sql_plan_expressions::CompiledPlanValue),
    Identity(std::sync::Arc<pietto_plan::_project::project_sql_plan::CompiledExpressionIdentity>),
}
/// The project path's readers see the plan expression. shortcut: panics on a compiled
/// original; the compiled path's readers match the variant.
impl std::ops::Deref for RowOriginal {
    type Target = pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression;
    fn deref(&self) -> &Self::Target {
        match self {
            Self::Project(expression) => expression,
            _ => panic!("a compiled original where the project path reads a plan expression"),
        }
    }
}
impl RowOriginal {
    /// `original.ref` on either path (`r#ref()` through `Deref` is the project path's).
    pub fn original_ref(
        &self,
    ) -> pietto_plan::_project::project_sql_emission_parameters::OriginalRef {
        use pietto_plan::_project::project_sql_emission_parameters::OriginalRef;
        match self {
            Self::Project(expression) => OriginalRef::Project(expression.r#ref().clone()),
            Self::Compiled(value) => OriginalRef::Compiled(value.r#ref().clone()),
            Self::Identity(identity) => OriginalRef::Compiled(identity.r#ref.clone()),
        }
    }
    /// `getattr(original.expression, "operator", None)`; a compiled original carries its own
    /// (the compiled path passes an empty `Ast`).
    pub fn operator<'a>(&'a self, ast: &'a pietto_ast::ast_nodes::Ast) -> Option<&'a str> {
        use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression as E;
        match self {
            Self::Project(E::ProjectSQLComparison(c)) => {
                Some(ast.get(c.expression).operator.as_str())
            }
            Self::Project(original) => original_operator(ast, original),
            Self::Compiled(value) => value.expression().operator.as_deref(),
            Self::Identity(identity) => identity.expression.operator.as_deref(),
        }
    }
    /// `original.expression.negated` of a null test or a membership.
    pub fn negated(&self, ast: &pietto_ast::ast_nodes::Ast) -> bool {
        use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression as E;
        match self {
            Self::Project(E::ProjectSQLIsNull(n)) => ast.get(n.expression).negated,
            Self::Project(E::ProjectSQLMembership(m)) => ast.get(m.expression).negated,
            Self::Project(_) => panic!("AttributeError: the original has no negated flag"),
            Self::Compiled(value) => value.expression().negated,
            Self::Identity(identity) => identity.expression.negated,
        }
    }
    /// `original.callee_symbol.name` of a call original (None for another kind).
    pub fn callee_name(&self) -> Option<&str> {
        match self {
            Self::Project(original) => callee_name(original),
            Self::Identity(identity) => identity.callee_symbol.as_ref().map(|s| s.name.as_str()),
            Self::Compiled(_) => None,
        }
    }
}
impl From<pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression>
    for RowOriginal
{
    fn from(
        expression: pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression,
    ) -> Self {
        Self::Project(expression)
    }
}

/// A plan object's `.ref`, compared by identity: a project plan's, or a compiled plan's (the
/// compiled lowering builds the same emission nodes over its own references).
#[derive(Clone)]
pub enum PlanRef {
    Project(std::sync::Arc<pietto_plan::_project::project_sql_plan::ProjectSQLPlanRef>),
    Compiled(
        std::sync::Arc<
            pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
        >,
    ),
}
impl PartialEq for PlanRef {
    /// Python `is`.
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Project(a), Self::Project(b)) => std::sync::Arc::ptr_eq(a, b),
            (Self::Compiled(a), Self::Compiled(b)) => std::sync::Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}
impl Eq for PlanRef {}
impl std::hash::Hash for PlanRef {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        match self {
            Self::Project(r) => std::ptr::hash(&**r, state),
            Self::Compiled(r) => std::ptr::hash(&**r, state),
        }
    }
}
impl PlanRef {
    /// `self is other` for a project plan ref.
    pub fn is(
        &self,
        other: &std::sync::Arc<pietto_plan::_project::project_sql_plan::ProjectSQLPlanRef>,
    ) -> bool {
        matches!(self, Self::Project(r) if std::sync::Arc::ptr_eq(r, other))
    }
    /// `ref.position` (both kinds of reference carry one).
    pub fn position(&self) -> i64 {
        match self {
            Self::Project(r) => r.position,
            Self::Compiled(r) => r.position,
        }
    }
    /// The project plan ref. shortcut: panics on a compiled ref; the compiled path's readers
    /// match the variant.
    pub fn project_ref(
        &self,
    ) -> &std::sync::Arc<pietto_plan::_project::project_sql_plan::ProjectSQLPlanRef> {
        match self {
            Self::Project(r) => r,
            Self::Compiled(_) => panic!("a compiled ref where the project path reads a plan ref"),
        }
    }
    /// The project plan ref (None for a compiled one).
    pub fn project(
        &self,
    ) -> Option<&std::sync::Arc<pietto_plan::_project::project_sql_plan::ProjectSQLPlanRef>> {
        match self {
            Self::Project(r) => Some(r),
            Self::Compiled(_) => None,
        }
    }
}
impl From<std::sync::Arc<pietto_plan::_project::project_sql_plan::ProjectSQLPlanRef>> for PlanRef {
    fn from(r: std::sync::Arc<pietto_plan::_project::project_sql_plan::ProjectSQLPlanRef>) -> Self {
        Self::Project(r)
    }
}
impl
    From<
        std::sync::Arc<
            pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
        >,
    > for PlanRef
{
    fn from(
        r: std::sync::Arc<
            pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
        >,
    ) -> Self {
        Self::Compiled(r)
    }
}
impl std::fmt::Debug for PlanRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Project(r) => write!(f, "PlanRef::Project({:?}, {})", r.kind, r.position),
            Self::Compiled(r) => write!(f, "PlanRef::Compiled({:?}, {})", r.kind, r.position),
        }
    }
}

/// py: `_project/project_sql_emission_rows.py:6247`
/// A scan column an expression may read, with its terminal and retained origin. `Clone` is
/// `dataclasses.replace` (a new identity).
#[derive(Clone)]
pub struct StageColumn {
    pub position: i64,
    pub name: String,
    pub terminal: PlanRef,
    /// None only for a nested group's column, which has no scalar realization
    /// (`project_sql_emission_nested`); read it through `realization()`.
    pub realization: Option<std::sync::Arc<Realization>>,
    pub field: Option<std::sync::Arc<crate::_project::project_sql_emission_contract::BoundField>>,
    pub source_port: Option<PlanRef>,
    pub literal: Option<
        std::sync::Arc<pietto_plan::_project::project_sql_emission_parameters::LiteralOrigin>,
    >,
    pub scope: Option<std::sync::Arc<crate::_project::project_sql_emission_ast::SQLSymbol>>,
    /// One grouped determinant or aggregate result this value ultimately is.
    pub aggregate:
        Option<std::sync::Arc<crate::_project::project_sql_emission_aggregation::AggregateOrigin>>,
    /// One window occurrence result this value ultimately is.
    pub window: Option<std::sync::Arc<crate::_project::project_sql_emission_windows::WindowOrigin>>,
}
impl std::fmt::Debug for StageColumn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "StageColumn({}, {:?})", self.position, self.name)
    }
}
impl StageColumn {
    /// `StageColumn(position, name, terminal, realization)`, every origin None.
    pub fn new(
        position: i64,
        name: &str,
        terminal: PlanRef,
        realization: std::sync::Arc<Realization>,
    ) -> Self {
        Self {
            position,
            name: name.to_owned(),
            terminal,
            realization: Some(realization),
            field: None,
            source_port: None,
            literal: None,
            scope: None,
            aggregate: None,
            window: None,
        }
    }
    /// Whether this is a `char(n)` column of PostgreSQL itself, not a later stage's copy of it.
    pub fn char_source(&self) -> bool {
        self.source_port.as_ref() == Some(&self.terminal)
            && self.field.as_deref().is_some_and(char_field)
    }
    /// `column.realization`; a nested group's column has none, where Python's attribute read
    /// of None fails (AttributeError).
    pub fn realization(&self) -> &std::sync::Arc<Realization> {
        self.realization
            .as_ref()
            .expect("AttributeError: a nested group column has no scalar realization")
    }
}
impl PartialEq for StageColumn {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for StageColumn {}
impl std::hash::Hash for StageColumn {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_emission_rows.py:6265`
pub struct SQLStageReference {
    pub original: RowOriginal,
    pub port: PlanRef,
    pub column: std::sync::Arc<crate::_project::project_sql_emission_rows::StageColumn>,
    pub realization: std::sync::Arc<crate::_project::project_sql_emission_rows::Realization>,
    /// The relation alias this reference reads, when its body has more than one.
    pub scope: Option<std::sync::Arc<crate::_project::project_sql_emission_ast::SQLSymbol>>,
}
impl PartialEq for SQLStageReference {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for SQLStageReference {}
impl std::hash::Hash for SQLStageReference {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_emission_rows.py:6275`
pub struct SQLOperation {
    pub original: RowOriginal,
    pub kind: String,
    pub operands: Vec<RowValue>,
    pub realization: std::sync::Arc<crate::_project::project_sql_emission_rows::Realization>,
}
impl PartialEq for SQLOperation {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for SQLOperation {}
impl std::hash::Hash for SQLOperation {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_emission_rows.py:6283`
/// `use` is the plan's expression block use (lane compiled widens it to its subject);
/// `source` is the producer's plan binding when the producer is a bound source.
pub struct SQLBlockTarget {
    pub r#use: crate::_project::project_sql_emission_ast::OrCompiled<ProjectSQLExpressionBlockUse>,
    pub producer: crate::_project::project_sql_emission_ast::Producer,
    pub source: Option<
        crate::_project::project_sql_emission_ast::OrCompiled<
            ProjectSQLSourceBinding,
            pietto_plan::_project::project_sql_plan::CompiledSQLSource,
        >,
    >,
    pub symbol: std::sync::Arc<crate::_project::project_sql_emission_ast::SQLSymbol>,
}
impl PartialEq for SQLBlockTarget {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for SQLBlockTarget {}
impl std::hash::Hash for SQLBlockTarget {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_emission_rows.py:6297`
pub struct SQLCaptureScope {
    pub capture: std::sync::Arc<ProjectSQLCapture>,
    pub alias: std::sync::Arc<crate::_project::project_sql_emission_ast::SQLSymbol>,
    pub reads: Vec<crate::py::StageColumnOrNestedRead>,
}

/// A key of the scope a row value reads (`build_row_value`'s `columns`): a plan ref, or
/// Python's `(use, "any")` and `(operation, "list")` tuples.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum ScopeKey {
    Ref(PlanRef),
    Any(PlanRef),
    List(PlanRef),
}

/// What a stage scope holds under one key: a port's column or nested read, a block use's
/// target, a capture's outer row, an ANY input's alias, or a list operation.
#[derive(Clone, Debug)]
pub enum Scoped {
    Column(std::sync::Arc<StageColumn>),
    Nested(std::sync::Arc<crate::_project::project_sql_emission_unnest::NestedRead>),
    Target(std::sync::Arc<SQLBlockTarget>),
    Capture(std::sync::Arc<SQLCaptureScope>),
    Symbol(std::sync::Arc<crate::_project::project_sql_emission_ast::SQLSymbol>),
    List(std::sync::Arc<SQLListOperation>),
}

/// The scope one row value reads (Python's one `columns` dict).
pub type RowScope = indexmap::IndexMap<ScopeKey, Scoped>;

/// `columns.get(reference)` for a plan ref.
pub fn scoped<'a>(
    columns: &'a RowScope,
    reference: &std::sync::Arc<ProjectSQLPlanRef>,
) -> Option<&'a Scoped> {
    columns.get(&ScopeKey::Ref(PlanRef::Project(reference.clone())))
}

/// `columns.get(reference)` when it is a block target of that very use (`type(target) is
/// SQLBlockTarget and target.use.ref is reference`).
fn scoped_target<'a>(
    columns: &'a RowScope,
    reference: &std::sync::Arc<ProjectSQLPlanRef>,
) -> Option<&'a std::sync::Arc<SQLBlockTarget>> {
    match scoped(columns, reference) {
        Some(Scoped::Target(target)) if std::sync::Arc::ptr_eq(&target.r#use.r#ref, reference) => {
            Some(target)
        }
        _ => None,
    }
}
impl PartialEq for SQLCaptureScope {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for SQLCaptureScope {}
impl std::hash::Hash for SQLCaptureScope {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_emission_rows.py:6310`
pub struct SQLCapturedReference {
    pub original: RowOriginal,
    /// The plan capture; on the compiled path the `CompiledSubject` of the read's attribution.
    pub capture: crate::_project::project_sql_emission_ast::OrCompiled<ProjectSQLCapture>,
    pub column: std::sync::Arc<crate::_project::project_sql_emission_rows::StageColumn>,
    pub realization: std::sync::Arc<crate::_project::project_sql_emission_rows::Realization>,
    pub scope: std::sync::Arc<crate::_project::project_sql_emission_ast::SQLSymbol>,
}
impl PartialEq for SQLCapturedReference {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for SQLCapturedReference {}
impl std::hash::Hash for SQLCapturedReference {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_emission_rows.py:6321`
pub struct SQLBlockRead {
    pub original: RowOriginal,
    pub target: std::sync::Arc<crate::_project::project_sql_emission_rows::SQLBlockTarget>,
    pub realization: std::sync::Arc<crate::_project::project_sql_emission_rows::Realization>,
    pub kind: String,
    pub column: Option<i64>,
    pub operands: Vec<RowValue>,
    pub predicate: Option<RowValue>,
}
impl SQLBlockRead {
    /// Counting and rendering must agree on each checked R1 site.
    pub(super) fn guarded(&self, request: &PreparedEmission) -> bool {
        use pietto_plan::_project::project_sql_emission_parameters::OriginalRef;
        use pietto_plan::_project::project_sql_plan_rewrites::ProjectSQLRewriteRule;
        let Some(rewrite) = request.rewrite.as_ref() else {
            return false;
        };
        self.kind == "not_in"
            && matches!(self.original.original_ref(), OriginalRef::Project(site)
                if rewrite.rewrites(ProjectSQLRewriteRule::R1, &site))
    }
}
impl PartialEq for SQLBlockRead {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for SQLBlockRead {}
impl std::hash::Hash for SQLBlockRead {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_emission_rows.py:6340`
pub struct SQLListOperation {
    pub original: RowOriginal,
    pub operation: String,
    pub port: PlanRef,
    /// The read input's NestedRead at `port`.
    pub read: std::sync::Arc<crate::_project::project_sql_emission_unnest::NestedRead>,
    /// The element rows' alias (None for `len`).
    pub symbol: Option<std::sync::Arc<crate::_project::project_sql_emission_ast::SQLSymbol>>,
    pub operands: Vec<RowValue>,
    pub realization: std::sync::Arc<crate::_project::project_sql_emission_rows::Realization>,
}
impl PartialEq for SQLListOperation {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for SQLListOperation {}
impl std::hash::Hash for SQLListOperation {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_emission_rows.py:6369`
pub const LIST_FUNCTION: &str = "pg_catalog.unnest";

/// py: `_project/project_sql_emission_rows.py:6370`
pub const LIST_ALIAS: &str = "l";

/// py: `_project/project_sql_emission_rows.py:6373`
/// The count read of a `len`; for `sum` and `any` also each array call and element alias.
pub fn list_node_count(node: &SQLListOperation) -> i64 {
    if node.symbol.is_none() {
        1
    } else {
        1 + 2 * node.read.arrays.len() as i64
    }
}

/// py: `_project/project_sql_emission_rows.py:6379`
/// The element column `c<position>` of one list operation's rows (ValueError outside its
/// collected children).
pub fn list_element_column(
    operation: &SQLListOperation,
    position: i64,
) -> std::sync::Arc<StageColumn> {
    use crate::_project::project_sql_emission_ast::{Producer, unit_column};
    let group = crate::_project::project_sql_emission_nested::original_group(&operation.read.group);
    let children = group.as_ref().map(|group| group.collect.child_refs());
    let Some((group, children)) = group
        .zip(children)
        .filter(|(_, children)| (0..children.len() as i64).contains(&position))
    else {
        panic!("ValueError: list element outside its collected children");
    };
    let Producer::Unit(unit) = &group.lateral.target.producer else {
        panic!("AttributeError: a list's collected producer has no columns");
    };
    let mut child = (*unit_column(unit, position as usize)).clone();
    child.position = position;
    child.name = format!("c{position}");
    child.terminal = children[position as usize].clone();
    child.scope = operation.symbol.clone();
    std::sync::Arc::new(child)
}

/// py: `_project/project_sql_emission_rows.py:6396`
/// Realize one list operation over the NestedRead at its port.
pub fn _list_operation(
    ast: &Ast,
    request: &PreparedEmission,
    columns: &RowScope,
    expression: &PlanExpr,
    list: &pietto_plan::_project::project_sql_plan_expressions::ProjectSQLListOperation,
    tag: &str,
    nullable: &crate::py::BoolOrStr,
    uses: &mut Uses,
    reference_type: ReferenceNode,
) -> Result<RowValue, Problem> {
    use crate::_project::project_sql_emission_ast::SQLSymbol;
    let family = request.family.as_str();
    if family != "postgres" {
        return Err(("PIE-B1003", "list_operation_not_admitted"));
    }
    let read = match scoped(columns, &list.port) {
        Some(Scoped::Nested(read)) if !read.arrays.is_empty() => read.clone(),
        _ => return Err(("PIE-B1001", "internal_list_read_outside_stage_scope")),
    };
    let int8 = dict(&[("kind", "pg_int8")]);
    let drift = ("PIE-B1002", "internal_list_operation_type_drift");
    let node = |operation: &str, symbol, operands, realization| {
        std::sync::Arc::new(SQLListOperation {
            original: expression.clone().into(),
            operation: operation.to_owned(),
            port: PlanRef::Project(list.port.clone()),
            read: read.clone(),
            symbol,
            operands,
            realization,
        })
    };
    if list.operation == "len" {
        if tag != "Int" || list.body.is_some() || list.condition.is_some() {
            return Err(drift);
        }
        let realization =
            _checked_int(Some(&int8), 0, SIGNED64.1, nullable.clone()).ok_or(drift)?;
        return Ok(RowValue::SQLListOperation(node(
            "len",
            None,
            Vec::new(),
            realization,
        )));
    }
    let realization = if list.operation == "any" {
        Some(_bool(family, nullable))
    } else {
        _checked_int(Some(&int8), SIGNED64.0, SIGNED64.1, nullable.clone())
    }
    .ok_or(drift)?;
    // One name serves every list operation: each is its own scalar subquery and none holds
    // another, so the innermost `l` is its own.
    let symbol = SQLSymbol::new(0, list.r#ref.clone(), LIST_ALIAS);
    let operation = node(
        &list.operation,
        Some(symbol.clone()),
        Vec::new(),
        realization.clone(),
    );
    let mut scope = columns.clone();
    scope.insert(
        ScopeKey::List(PlanRef::Project(list.r#ref.clone())),
        Scoped::List(operation.clone()),
    );
    let mut operands = Vec::new();
    for (position, child) in [&list.body, &list.condition].into_iter().enumerate() {
        let Some(child) = child else { continue };
        let value = build_row_value(
            ast,
            request,
            &scope,
            child,
            uses,
            reference_type,
            &PlanCells::new(),
        )?;
        let realized = realization_of(ast, &value, family);
        let expected = if list.operation == "sum" && position == 0 {
            "Int"
        } else {
            "Bool"
        };
        if realized.tag != expected || expected == "Bool" && !kind_is(&realized.domain, "bool01") {
            return Err(("PIE-B1003", "list_operation_operand_not_admitted"));
        }
        operands.push(value);
    }
    if !matches!(list.operation.as_str(), "sum" | "any")
        || tag
            != if list.operation == "any" {
                "Bool"
            } else {
                "Int"
            }
        || list.body.is_none()
        || list.operation == "any" && list.condition.is_some()
    {
        return Err(drift);
    }
    Ok(RowValue::SQLListOperation(node(
        &list.operation,
        Some(symbol),
        operands,
        realization,
    )))
}

/// py: `_project/project_sql_emission_rows.py:6464`
pub fn _element_reference(
    columns: &RowScope,
    expression: &PlanExpr,
    element: &pietto_plan::_project::project_sql_plan_expressions::ProjectSQLElementReference,
    tag: &str,
    nullable: &crate::py::BoolOrStr,
) -> Result<RowValue, Problem> {
    let operation = match columns.get(&ScopeKey::List(PlanRef::Project(element.operation.clone())))
    {
        Some(Scoped::List(operation)) => Some(operation),
        _ => None,
    };
    element_reference(
        expression.clone().into(),
        operation,
        element.position,
        tag,
        nullable,
    )
}

/// py: `_project/project_sql_emission_rows.py:6469`
/// `"l"."c<j>"`: one child field of its list operation's element, typed as the collected
/// let's field (a nullable read may widen a column). `operation` is None for a scope entry
/// that is no list operation. `original` is the plan expression, or the compiled path's value.
pub fn element_reference(
    original: RowOriginal,
    operation: Option<&std::sync::Arc<SQLListOperation>>,
    position: i64,
    tag: &str,
    nullable: &crate::py::BoolOrStr,
) -> Result<RowValue, Problem> {
    let Some(operation) = operation.filter(|operation| operation.symbol.is_some()) else {
        return Err(("PIE-B1001", "internal_element_read_outside_list_scope"));
    };
    let column = list_element_column(operation, position);
    let mut realization = column.realization().clone();
    if realization.tag != tag {
        return Err(("PIE-B1002", "internal_element_read_logical_type_drift"));
    }
    if realization.nullable != *nullable {
        if *nullable != crate::py::BoolOrStr::Bool(true) {
            return Err(("PIE-B1002", "internal_element_read_null_drift"));
        }
        realization = with_nullable(&realization, crate::py::BoolOrStr::Bool(true));
    }
    use pietto_plan::_project::project_sql_emission_parameters::OriginalRef;
    let port = match operation.original.original_ref() {
        OriginalRef::Project(r) => PlanRef::Project(r),
        OriginalRef::Compiled(r) => PlanRef::Compiled(r),
    };
    Ok(RowValue::SQLStageReference(std::sync::Arc::new(
        SQLStageReference {
            original,
            port,
            column,
            realization,
            scope: operation.symbol.clone(),
        },
    )))
}

/// `dataclasses.replace(realization, nullable=nullable)`.
pub fn with_nullable(
    realization: &Realization,
    nullable: crate::py::BoolOrStr,
) -> std::sync::Arc<Realization> {
    let mut copy = realization.clone();
    copy.nullable = nullable;
    std::sync::Arc::new(copy)
}

fn source_fields(
    target: &SQLBlockTarget,
) -> Option<&[std::sync::Arc<crate::_project::project_sql_emission_contract::BoundField>]> {
    match &target.producer {
        crate::_project::project_sql_emission_ast::Producer::Source(source) => Some(&source.fields),
        _ => None,
    }
}

impl SQLBlockTarget {
    /// Direct width check for a read over a generated producer. JOINs
    /// publish ports, not named columns.
    pub(super) fn named_width(&self) -> Option<usize> {
        use crate::_project::project_sql_emission_ast::{Producer, Unit};
        let (None, Producer::Unit(unit)) = (&self.source, &self.producer) else {
            return None;
        };
        Some(match unit {
            Unit::Row(u) => u.columns.len(),
            Unit::Result(u) => u.columns.len(),
            Unit::Set(u) => u.columns.len(),
            Unit::Values(u) => u.columns.len(),
            Unit::Join(_) => return None,
        })
    }

    /// `len(target.producer.columns)` of a unit producer (AttributeError for another).
    pub fn producer_width(&self) -> usize {
        unit_outputs(target_unit(self)).len()
    }
}

/// `target.producer` of a unit target (AttributeError for a source or Unnest producer).
fn target_unit(target: &SQLBlockTarget) -> &crate::_project::project_sql_emission_ast::Unit {
    match &target.producer {
        crate::_project::project_sql_emission_ast::Producer::Unit(unit) => unit,
        _ => panic!("AttributeError: the producer has no columns"),
    }
}

/// `(column.label, column.column)` of every column of a named producer (a JOIN unit is never
/// one).
fn unit_outputs(
    unit: &crate::_project::project_sql_emission_ast::Unit,
) -> Vec<(&str, &std::sync::Arc<StageColumn>)> {
    use crate::_project::project_sql_emission_ast::{RowColumn as C, Unit};
    use crate::py::ResultColumnOrResultGroupColumn as R;
    match unit {
        Unit::Row(u) => u
            .columns
            .iter()
            .map(|column| {
                let label = match column {
                    C::Carry(c) => &c.label,
                    C::Value(c) => &c.label,
                    C::AggregateKey(c) => &c.label,
                    C::AggregateProjection(c) => &c.label,
                    C::AggregateValue(c) => &c.label,
                    C::Window(c) => &c.label,
                    C::WindowProjection(c) => &c.label,
                    C::Collect(c) => &c.label,
                    C::ResultGroup(c) => &c.label,
                };
                (label.as_str(), column.column())
            })
            .collect(),
        Unit::Result(u) => u
            .columns
            .iter()
            .map(|column| match column {
                R::ResultColumn(c) => (c.label.as_str(), &c.column),
                R::ResultGroupColumn(c) => (c.label.as_str(), &c.column),
            })
            .collect(),
        Unit::Set(u) => u
            .columns
            .iter()
            .map(|c| (c.label.as_str(), &c.column))
            .collect(),
        Unit::Values(u) => u
            .columns
            .iter()
            .map(|c| (c.label.as_str(), &c.column))
            .collect(),
        Unit::Join(_) => panic!("AttributeError: a JOIN unit is not a named producer"),
    }
}

/// py: `_project/project_sql_emission_rows.py:6490`
/// Read one actual producer field under this lexical ANY input alias.
pub fn any_column(
    request: &PreparedEmission,
    target: &SQLBlockTarget,
    position: i64,
) -> Option<std::sync::Arc<StageColumn>> {
    if position < 0 {
        return None;
    }
    if target.source.is_none() {
        let read = block_column(target, position)?;
        let mut column = (*crate::_project::project_sql_emission_ast::unit_column(
            target_unit(target),
            position as usize,
        ))
        .clone();
        column.name = read.0;
        column.scope = Some(target.symbol.clone());
        return Some(std::sync::Arc::new(column));
    }
    let plan = request.plan().expect("request.plan");
    let definitions: Vec<_> = plan
        .bindings
        .definitions
        .iter()
        .filter(|item| std::sync::Arc::ptr_eq(&item.r#ref, &target.r#use.producer))
        .collect();
    let fields: Vec<_> = source_fields(target)?
        .iter()
        .filter(|field| field.ordinal == position)
        .collect();
    let ([definition], [field]) = (&definitions[..], &fields[..]) else {
        return None;
    };
    let port = definition.exports.get(position as usize)?.r#ref.clone();
    let realization = field_realization(field)?;
    let mut column = StageColumn::new(
        position,
        &field.column,
        PlanRef::Project(port.clone()),
        realization,
    );
    column.field = Some((*field).clone());
    column.source_port = Some(PlanRef::Project(port));
    column.scope = Some(target.symbol.clone());
    Some(std::sync::Arc::new(column))
}

/// py: `_project/project_sql_emission_rows.py:6532`
/// The rendered name and realization of one producer output a scalar reads.
pub fn block_column(
    target: &SQLBlockTarget,
    column: i64,
) -> Option<(String, std::sync::Arc<Realization>)> {
    if target.source.is_some() {
        let fields: Vec<_> = source_fields(target)?
            .iter()
            .filter(|f| f.ordinal == column)
            .collect();
        let [field] = &fields[..] else { return None };
        return field_realization(field).map(|realization| (field.column.clone(), realization));
    }
    let at = usize::try_from(column).ok()?;
    let width = target.named_width()?;
    let producer = target_unit(target);
    let outputs = unit_outputs(producer);
    let (label, read) = outputs.get(at)?;
    let realization = read.realization.as_ref()?.clone();
    if producer.symbol().is_none() && !producer.r#final() {
        // A capturing let's inline body: its derived-table columns are its labels.
        return Some(((*label).to_owned(), realization));
    }
    let cte = producer.cte_columns();
    if width != cte.len() {
        return None;
    }
    Some((cte.get(at)?.name.clone(), realization))
}

/// Whether `block_column` reads a source's `char_field`.
pub fn block_char_source(target: &SQLBlockTarget, column: i64) -> bool {
    target.source.is_some()
        && source_fields(target).is_some_and(|fields| {
            (fields.iter()).any(|field| field.ordinal == column && char_field(field))
        })
}

/// py: `_project/project_sql_emission_rows.py:6555`
pub fn scalar_read_realization(read: &Realization) -> std::sync::Arc<Realization> {
    std::sync::Arc::new(Realization::new(
        &read.tag,
        read.storage.clone(),
        crate::py::BoolOrStr::Bool(true),
        read.domain.clone(),
        read.proven_int_range,
    ))
}

/// py: `_project/project_sql_emission_rows.py:6560`
/// The name and realization of the one output column a membership read compares with, or
/// None when the producer has not exactly one column.
pub fn block_read_column(target: &SQLBlockTarget) -> Option<(String, std::sync::Arc<Realization>)> {
    let width = if target.source.is_some() {
        source_fields(target)?.len()
    } else {
        target.named_width()?
    };
    if width == 1 {
        block_column(target, 0)
    } else {
        None
    }
}

/// py: `_project/project_sql_emission_rows.py:6570`
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
pub fn signed_range(storage: &Dict) -> Option<(i64, i64)> {
    let _frame = crate::frames::enter("signed_range");
    let bits = int_width(storage.get("kind")?)?;
    let half = 1i128 << (bits - 1);
    Some(((-half) as i64, (half - 1) as i64))
}

/// py: `_project/project_sql_emission_rows.py:6577`
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
pub fn int_bounds(realization: &Realization) -> Option<(i64, i64)> {
    let domain = &realization.domain;
    if realization.tag != "Int"
        || !domain
            .get("kind")
            .is_some_and(|kind| str_is(kind, "int_range"))
    {
        return None;
    }
    let number = |key: &str| match domain.get(key)? {
        pyvalue::json::Value::Str(text) => text.as_str()?.parse().ok(),
        other => int_of(other),
    };
    Some((number("min")?, number("max")?))
}

/// py: `_project/project_sql_emission_rows.py:6584`
pub fn proven_int_bounds(realization: &Realization) -> Option<(i64, i64)> {
    let _frame = crate::frames::enter("proven_int_bounds");
    if realization.tag != "Int" {
        return None;
    }
    let (low, high) = realization.proven_int_range?;
    (low <= high).then_some((low, high))
}

/// The storage kind of the values that a source column of a Text storage kind gives.
pub fn text_carrier(kind: &str) -> &str {
    match kind {
        "pg_varchar" | "pg_char" => "pg_text",
        "my_char" => "my_varchar",
        "my_text" => "my_utf8mb4_text",
        other => other,
    }
}

/// py: `_project/project_sql_emission_rows.py:6593`
///
/// The value that a read of a source column gives: an Int with its proven range, and Text in the
/// storage of the target's text values. The declared storage stays in the contract's field.
pub fn source_realization(
    realization: &std::sync::Arc<Realization>,
) -> Option<std::sync::Arc<Realization>> {
    use crate::_project::project_sql_emission_contract::str_of;
    if realization.tag == "Text" {
        let kind = realization.storage.get("kind").and_then(str_of)?;
        let carrier = text_carrier(kind);
        if carrier == kind {
            return Some(realization.clone());
        }
        let mut storage = dict(&[("kind", carrier)]);
        if carrier == "my_varchar" {
            storage.insert(
                "length".to_owned(),
                realization.storage.get("length")?.clone(),
            );
        }
        return Some(std::sync::Arc::new(Realization::new(
            &realization.tag,
            storage,
            realization.nullable.clone(),
            realization.domain.clone(),
            realization.proven_int_range,
        )));
    }
    if realization.tag != "Int" {
        return Some(realization.clone());
    }
    let bounds = signed_range(&realization.storage)?;
    Some(std::sync::Arc::new(Realization::new(
        &realization.tag,
        realization.storage.clone(),
        realization.nullable.clone(),
        realization.domain.clone(),
        Some(bounds),
    )))
}

/// py: `_project/project_sql_emission_rows.py:6609`
/// Read the retained logical builtin name; never infer one.
pub fn value_tag(
    expression: &pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression,
) -> Option<String> {
    use pietto_semantic::semantic::model::{TypeKind, ValueTypeKind};
    let value_type = expression.value_type();
    (value_type.kind == ValueTypeKind::Known && value_type.resolved_type.kind == TypeKind::Builtin)
        .then(|| value_type.resolved_type.name.clone())
}

/// The text of a direct `Text` literal of the plan.
pub fn authored_text<'a>(
    ast: &'a Ast,
    expression: &pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression,
) -> Option<&'a str> {
    use pietto_ast::ast_nodes::LiteralValue;
    use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression as E;
    let literal = match expression {
        E::ProjectSQLLiteral(e) => e.expression,
        E::ProjectSQLBoundLiteral(e) => e.expression,
        _ => return None,
    };
    match &ast.get(literal).value {
        LiteralValue::Str(text) => Some(&**text),
        _ => None,
    }
}

/// py: `_project/project_sql_emission_rows.py:6620`
pub fn value_nullable(
    expression: &pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression,
) -> Option<crate::py::BoolOrStr> {
    Some(nullability(expression.value_type().nullability))
}

/// py: `_project/project_sql_emission_rows.py:6624`
/// The physical realization the accepted contract already fixed for one field.
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
pub fn field_realization(
    field: &crate::_project::project_sql_emission_contract::BoundField,
) -> Option<std::sync::Arc<Realization>> {
    use pietto_project_core::_project::model::ProjectResolvedTypeKind;
    // Both paths' fields carry their row-field evidence (`CompiledIRField.evidence`).
    let logical = match &field.field {
        crate::_project::project_sql_emission_ast::OrCompiled::Project(f) => {
            &f.evidence.resolved_type
        }
        crate::_project::project_sql_emission_ast::OrCompiled::Compiled(f) => {
            &f.evidence.resolved_type
        }
    };
    if logical.kind != ProjectResolvedTypeKind::Builtin {
        return None;
    }
    let value = retained_json(&field.representation)?;
    let (storage, nullable, domain) = representation_parts(&value)?;
    source_realization(&std::sync::Arc::new(Realization::new(
        &logical.name,
        storage,
        nullable,
        domain,
        None,
    )))
}

/// Whether the contract stores one field in PostgreSQL's `char(n)`. That type ignores its trailing
/// spaces in a comparison and keeps them in a result. Each read casts it to `text`, which has none.
pub fn char_field(field: &crate::_project::project_sql_emission_contract::BoundField) -> bool {
    declared_storage(field).as_deref() == Some("pg_char")
}

/// Whether a source column is a `char(n)`. A statement that reads its sources in CTEs of their own
/// casts such a column there, for the reasons that `char_field` and `char_sources` give.
pub fn char_column(
    source: &crate::_project::project_sql_emission_contract::BoundSource,
    column: &str,
) -> bool {
    (source.fields.iter().filter(|field| field.column == column)).any(|field| {
        matches!(
            declared_storage(field).as_deref(),
            Some("pg_char" | "my_char")
        )
    })
}

/// The storage kind that the contract gives one field.
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
pub fn declared_storage(
    field: &crate::_project::project_sql_emission_contract::BoundField,
) -> Option<String> {
    use crate::_project::project_sql_emission_contract::str_of;
    let (storage, _, _) = representation_parts(&retained_json(&field.representation)?)?;
    storage.get("kind").and_then(str_of).map(str::to_owned)
}

/// Whether a source of a MySQL statement has a `char(n)` column.
///
/// MySQL cuts the text that it looks up in an index over such a column to the length of the index
/// part, which can be a prefix of the column, and drops its trailing spaces: `ab ` is looked up as
/// `ab`, and so is `ab c` in an index over three characters. It tests the rows of an equality
/// again, but a range up to `ab ` ends at `ab` and loses the rows that hold `ab` and a tab, and a
/// MIN or MAX without GROUP BY takes the row that the lookup finds. Other columns can stand for
/// such a column in a lookup: those of a set or of an equality.
pub fn char_sources(
    family: &str,
    sources: &[std::sync::Arc<crate::_project::project_sql_emission_contract::BoundSource>],
) -> bool {
    family == "mysql"
        && (sources.iter().flat_map(|source| &source.fields))
            .any(|field| declared_storage(field).as_deref() == Some("my_char"))
}

/// Whether an ordered comparison of `operands` must keep MySQL from an index lookup for the Text
/// column at `position` of a statement with `char_sources`: another operand is not a literal whose
/// every character sorts after the space. Such a literal bounds the same rows at every index length.
pub fn char_range(char_sources: bool, operands: &[RowValue], position: usize) -> bool {
    use pietto_plan::_project::project_sql_emission_parameters::PyValue;
    use pietto_plan::py::SQLLiteralOrSQLParameter;
    let column = match operands.get(position) {
        Some(RowValue::SQLStageReference(read)) => &read.column,
        Some(RowValue::SQLCapturedReference(read)) => &read.column,
        _ => return false,
    };
    let kept = |value: &RowValue| {
        let RowValue::SQLAnchor(anchor) = value else {
            return false;
        };
        let SQLLiteralOrSQLParameter::SQLLiteral(literal) = &anchor.operand else {
            return false;
        };
        matches!(&literal.value, PyValue::Str(text)
            if text.code_points().all(|point| point > u32::from(' ')))
    };
    char_sources
        && (column.realization.as_ref()).is_some_and(|realization| realization.tag == "Text")
        && (operands.iter().enumerate()).any(|(at, other)| at != position && !kept(other))
}

/// Whether MySQL could take a MIN or MAX of this body from an index lookup for a `char(n)` column:
/// it has no GROUP BY, and it or a stage below has a condition.
pub fn char_extreme(
    char_sources: bool,
    body: &crate::_project::project_sql_emission_ast::RowBody,
) -> bool {
    use crate::_project::project_sql_emission_ast::Scan;
    let filtered = || {
        let mut at = body;
        loop {
            match &at.scan {
                _ if at.predicate.is_some() => return true,
                Scan::Source(_) => return false,
                Scan::Stage(stage) => at = &stage.body,
                _ => return true,
            }
        }
    };
    char_sources
        && (body.aggregation.as_ref()).is_some_and(|stage| stage.keys.is_empty())
        && filtered()
}

/// A constant row value as the plan's literal chain, or None for another node.
pub fn constant_of(value: &RowValue) -> Option<pietto_plan::py::SQLNullOrSQLAnchorOrSQLUnary> {
    use pietto_plan::py::SQLNullOrSQLAnchorOrSQLUnary as C;
    match value {
        RowValue::SQLNull(v) => Some(C::SQLNull(v.clone())),
        RowValue::SQLAnchor(v) => Some(C::SQLAnchor(v.clone())),
        RowValue::SQLUnary(v) => Some(C::SQLUnary(v.clone())),
        _ => None,
    }
}

/// `None` for the exceptions `except (AttributeError, IndexError, TypeError, ValueError)`
/// catches; any other propagates, as a panic here.
fn caught<T>(raised: pietto_plan::_project::project_sql_plan::Raised) -> Option<T> {
    match raised.class {
        "AttributeError" | "IndexError" | "TypeError" | "ValueError" => None,
        class => panic!("{class}: {}", raised.message),
    }
}

/// Read storage and domain together. Neither a missing part nor a malformed one
/// supplies evidence for a field or literal.
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
pub(super) fn representation_parts(
    value: &pyvalue::json::Value,
) -> Option<(Dict, crate::py::BoolOrStr, Dict)> {
    use pyvalue::json::{Key, Value};
    let object = |key: &str| {
        let Value::Object(pairs) = object_get(value, key)? else {
            return None;
        };
        pairs
            .iter()
            .map(|(k, v)| {
                let Key::Str(k) = k else { return None };
                Some((k.as_str()?.to_owned(), v.clone()))
            })
            .collect::<Option<Dict>>()
    };
    let nullable = match object_get(value, "nullable")? {
        Value::Bool(b) => crate::py::BoolOrStr::Bool(*b),
        Value::Str(s) => crate::py::BoolOrStr::Str(s.as_str()?.to_owned()),
        _ => return None,
    };
    Some((object("storage")?, nullable, object("domain")?))
}

/// py: `_project/project_sql_emission_rows.py:6635`
/// The realization of a constant chain (a typed NULL, or a literal or bound literal under
/// its signs).
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
pub fn constant_realization(
    ast: &Ast,
    value: &RowValue,
    family: &str,
) -> Result<std::sync::Arc<Realization>, pietto_plan::_project::project_sql_plan::Raised> {
    let _frame = crate::frames::enter("constant_realization");
    use pietto_plan::_project::project_sql_emission_parameters::{
        self as parameters, PyValue, representation, result_value, tag_of,
    };
    use pietto_plan::_project::project_sql_plan::Raised;
    use pietto_plan::py::SQLNullOrSQLAnchorOrSQLUnary as C;
    use pietto_semantic::semantic::model::{EffectiveNullability, TypeKind, ValueTypeKind};
    let constant =
        constant_of(value).ok_or_else(|| Raised::value_error("expected a constant row value"))?;
    let original = match &constant {
        C::SQLNull(null) => {
            let value_type = null.original.value_type().ok_or_else(|| {
                Raised::new(
                    "AttributeError",
                    "'NoneType' object has no attribute 'kind'",
                )
            })?;
            if value_type.kind != ValueTypeKind::Known
                || value_type.resolved_type.kind != TypeKind::Builtin
                || value_type.nullability != EffectiveNullability::Nullable
            {
                return Err(Raised::new(
                    "ValueError",
                    "compiled typed NULL requires a known nullable builtin",
                ));
            }
            let typed_null = || dict(&[("kind", "typed_null")]);
            return Ok(realized(
                &value_type.resolved_type.name,
                typed_null(),
                &crate::py::BoolOrStr::Bool(true),
                typed_null(),
            ));
        }
        C::SQLAnchor(anchor) => {
            // A Text literal that `_civil_operands` casts to the type it spells.
            if let Some(tag) = parameters::civil_tag(&anchor.physical_type) {
                return parameter_realization(family, tag, false, false, &PyValue::None, None);
            }
            &anchor.original
        }
        C::SQLUnary(unary) => &unary.original,
    };
    crate::frames::peak(&["representation", "result_value", "value_nodes"]);
    let described = representation(ast, &constant, family)?;
    let tag = tag_of(ast, original).ok_or_else(|| Raised::value_error("missing constant type"))?;
    let result = result_value(ast, &constant)?;
    let (storage, nullable, domain) = representation_parts(&described)
        .ok_or_else(|| Raised::value_error("invalid literal representation"))?;
    let proven = match (tag, &result) {
        ("Int", PyValue::Int(n)) => {
            let n: i64 = n
                .decimal_unlimited()
                .parse()
                .map_err(|_| Raised::value_error("integer literal outside its storage"))?;
            Some((n, n))
        }
        _ => None,
    };
    Ok(std::sync::Arc::new(Realization::new(
        tag, storage, nullable, domain, proven,
    )))
}

/// py: `_project/project_sql_emission_rows.py:6663`
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
pub fn _arithmetic_storage(family: &str, left: &Realization, right: &Realization) -> Option<Dict> {
    if family == "mysql" {
        return Some(dict(&[("kind", "my_signed_int")]));
    }
    let bits = |r: &Realization| int_width(r.storage.get("kind")?);
    let (left_bits, right_bits) = (bits(left)?, bits(right)?);
    let kind = match left_bits.max(right_bits) {
        16 => "pg_int2",
        32 => "pg_int4",
        _ => "pg_int8",
    };
    Some(dict(&[("kind", kind)]))
}

/// py: `_project/project_sql_emission_rows.py:6676`
/// Exact (i128) ends; operands are i64 ranges.
pub fn _interval(operator: &str, left: &(i64, i64), right: &(i64, i64)) -> (i128, i128) {
    let (l0, l1, r0, r1) = (
        left.0 as i128,
        left.1 as i128,
        right.0 as i128,
        right.1 as i128,
    );
    match operator {
        "+" => (l0 + r0, l1 + r1),
        "-" => (l0 - r1, l1 - r0),
        _ => {
            let products = [l0 * r0, l0 * r1, l1 * r0, l1 * r1];
            (
                *products.iter().min().expect("four"),
                *products.iter().max().expect("four"),
            )
        }
    }
}

/// py: `_project/project_sql_emission_rows.py:6685`
/// `domain.get(key)` for encoding, collation and padding (`None` for a missing key or None).
pub fn _text_domain(realization: &Realization) -> [Option<&pyvalue::json::Value>; 3] {
    ["encoding", "collation", "padding"].map(|key| get(&realization.domain, key))
}

/// py: `_project/project_sql_emission_rows.py:6691`
pub fn _decimal_domain(realization: &Realization) -> [Option<&pyvalue::json::Value>; 2] {
    ["precision", "scale"].map(|key| get(&realization.domain, key))
}

/// py: `_project/project_sql_emission_rows.py:6695`
pub fn _typed_null(realization: &Realization) -> bool {
    let typed_null = dict(&[("kind", "typed_null")]);
    realization.nullable_true()
        && dict_eq(&realization.storage, &typed_null)
        && dict_eq(&realization.domain, &typed_null)
}

/// py: `_project/project_sql_emission_rows.py:6703`
pub fn typed_null_decimal(realization: &Realization) -> bool {
    realization.tag == "Decimal" && _typed_null(realization)
}

/// py: `_project/project_sql_emission_rows.py:6708`
pub fn _concrete_values(
    values: &[std::sync::Arc<Realization>],
) -> Option<std::sync::Arc<Realization>> {
    let first = values.iter().find(|value| !_typed_null(value))?;
    values
        .iter()
        .all(|value| value.tag == first.tag)
        .then(|| first.clone())
}

/// py: `_project/project_sql_emission_rows.py:6719`
pub fn _membership_carrier_matches(first: &Realization, value: &Realization) -> bool {
    if _typed_null(value) {
        return value.tag == first.tag;
    }
    if value.tag != first.tag {
        return false;
    }
    let kind = |r: &Realization| r.storage.get("kind").and_then(int_width).is_some();
    match first.tag.as_str() {
        "Int" => {
            kind(first) && kind(value) && int_bounds(first).is_some() && int_bounds(value).is_some()
        }
        "Text" => ["postgres", "mysql"].iter().any(|family| {
            let fits = |r: &Realization| {
                _text_result(family, r, &r.nullable, get(&r.domain, "max_characters")).is_some()
            };
            fits(first) && fits(value) && opts_eq(&_text_domain(first), &_text_domain(value))
        }),
        "Decimal" => {
            dict_eq(&first.storage, &value.storage)
                && opts_eq(&_decimal_domain(first), &_decimal_domain(value))
        }
        "Bool" => ["postgres", "mysql"]
            .iter()
            .any(|family| bool_carrier(family, first) && bool_carrier(family, value)),
        "Float" => {
            dict_eq(&first.storage, &value.storage)
                && dict_eq(&first.domain, &value.domain)
                && dict_eq(&value.domain, &dict(FINITE_FLOAT))
        }
        _ => dict_eq(&first.storage, &value.storage) && dict_eq(&first.domain, &value.domain),
    }
}

/// The longest `VARCHAR` of utf8mb4 characters; a longer computed text is `my_utf8mb4_text`.
pub(crate) const MYSQL_VARCHAR_CHARACTERS: i128 = 16383;

/// The utf8mb4 characters that the default `max_allowed_packet` of 64 MiB holds, past which
/// MySQL's `lower`, `upper`, `replace` and `concat` can give NULL.
pub const MYSQL_PACKET_CHARACTERS: i128 = 16_777_216;

/// py: `_project/project_sql_emission_rows.py:6779`
/// `maximum` is the Python value (`None` for None or a missing key).
pub fn _text_result(
    family: &str,
    value: &Realization,
    nullable: &crate::py::BoolOrStr,
    maximum: Option<&pyvalue::json::Value>,
) -> Option<std::sync::Arc<Realization>> {
    let maximum = maximum.filter(|m| !matches!(m, pyvalue::json::Value::Null));
    let expected: &[&str] = if family == "postgres" {
        &["UTF8", "C", "NO PAD"]
    } else {
        &["utf8mb4", "utf8mb4_0900_bin", "NO PAD"]
    };
    let domain = &value.domain;
    if value.binding && maximum.is_none() {
        return _binding_text_result(family, value, nullable, Some(expected));
    }
    let width = maximum.and_then(int_wide)?;
    let characters = text_profile_keys(domain)
        .then(|| domain.get("max_characters").and_then(int_wide))
        .flatten();
    if value.tag != "Text"
        || width < 0
        || !str_is(domain.get("kind")?, "text")
        || !characters.is_some_and(|c| c >= 0)
        || !text_domain_is(value, expected)
    {
        return None;
    }
    let storage = match family {
        "postgres" => {
            if !dict_eq(&value.storage, &dict(&[("kind", "pg_text")])) {
                return None;
            }
            dict(&[("kind", "pg_text")])
        }
        "mysql" => {
            let characters = characters.expect("checked");
            let varchar = value
                .storage
                .get("kind")
                .is_some_and(|kind| str_is(kind, "my_varchar"))
                && value.storage.len() == 2
                && value
                    .storage
                    .get("length")
                    .and_then(int_wide)
                    .is_some_and(|length| {
                        characters <= length && length <= MYSQL_VARCHAR_CHARACTERS
                    });
            let text = dict(&[("kind", "my_utf8mb4_text")]);
            if !(dict_eq(&value.storage, &text) || varchar)
                || width > MYSQL_VARCHAR_CHARACTERS && !extended_expressions(family)
            {
                return None;
            }
            if width > MYSQL_VARCHAR_CHARACTERS {
                text
            } else {
                let mut storage = dict(&[("kind", "my_varchar")]);
                storage.insert("length".to_owned(), maximum.expect("int").clone());
                storage
            }
        }
        _ => return None,
    };
    let mut result = dict(&[("kind", "text")]);
    result.insert("max_characters".to_owned(), maximum.expect("int").clone());
    for (key, text) in ["encoding", "collation", "padding"].iter().zip(expected) {
        result.insert((*key).to_owned(), str_value(text));
    }
    Some(std::sync::Arc::new(Realization::new(
        "Text",
        storage,
        nullable.clone(),
        result,
        None,
    )))
}

/// py: `_project/project_sql_emission_rows.py:6832`
/// `expected` is `TEXT_PROFILE.get(family)` (None for another family).
pub fn _binding_text_result(
    family: &str,
    value: &Realization,
    nullable: &crate::py::BoolOrStr,
    expected: Option<&[&str]>,
) -> Option<std::sync::Arc<Realization>> {
    let domain = &value.domain;
    let storages = if family == "postgres" {
        vec![dict(&[("kind", "pg_text")])]
    } else {
        let mut varchar = dict(&[("kind", "my_varchar")]);
        varchar.insert("length".to_owned(), pyvalue::json::Value::Null);
        vec![dict(&[("kind", "my_utf8mb4_text")]), varchar]
    };
    if value.tag != "Text"
        || !text_profile_keys(domain)
        || !str_is(&domain["kind"], "text")
        || !matches!(domain["max_characters"], pyvalue::json::Value::Null)
        || !expected.is_some_and(|expected| text_domain_is(value, expected))
        || !storages.iter().any(|s| dict_eq(&value.storage, s))
    {
        return None;
    }
    let storage = if family == "postgres" {
        dict(&[("kind", "pg_text")])
    } else {
        storages[1].clone()
    };
    let mut realization = Realization::new("Text", storage, nullable.clone(), domain.clone(), None);
    realization.binding = true;
    realization.obligation = Some(TEXT_WIDTH_OBLIGATION.to_owned());
    Some(std::sync::Arc::new(realization))
}

/// py: `_project/project_sql_emission_rows.py:6864`
pub fn _text_carrier_result(
    family: &str,
    values: &[std::sync::Arc<Realization>],
    nullable: &crate::py::BoolOrStr,
    maximum: Option<&pyvalue::json::Value>,
) -> Option<std::sync::Arc<Realization>> {
    let maximum = maximum.filter(|m| !matches!(m, pyvalue::json::Value::Null));
    let carrier = _concrete_values(values)?;
    if carrier.tag != "Text" {
        return None;
    }
    if maximum.is_none() && values.iter().any(|value| value.binding) {
        // A binding fixes the width; every branch keeps the one Text profile.
        if values.iter().any(|value| {
            !_typed_null(value)
                && (!opts_eq(&_text_domain(value), &_text_domain(&carrier))
                    || _text_result(
                        family,
                        value,
                        &value.nullable,
                        if value.binding {
                            None
                        } else {
                            get(&value.domain, "max_characters")
                        },
                    )
                    .is_none())
        }) {
            return None;
        }
        let profile = TEXT_PROFILE
            .iter()
            .find(|(f, _)| *f == family)
            .map(|(_, p)| *p);
        let first = values
            .iter()
            .find(|value| value.binding)
            .expect("a binding");
        return _binding_text_result(family, first, nullable, profile);
    }
    let mut widths = Vec::new();
    for value in values {
        if _typed_null(value) {
            if value.tag != "Text" {
                return None;
            }
            continue;
        }
        let width = get(&value.domain, "max_characters");
        if value.tag != "Text"
            || !opts_eq(&_text_domain(value), &_text_domain(&carrier))
            || _text_result(family, value, &value.nullable, width).is_none()
        {
            return None;
        }
        widths.push(width);
    }
    if widths.is_empty() {
        return None;
    }
    let result_width = match maximum {
        Some(maximum) => maximum,
        // No binding here, so every width is an int (`_text_result` held).
        None => widths
            .iter()
            .map(|w| w.expect("int width"))
            .reduce(|a, b| if int_wide(b) > int_wide(a) { b } else { a })
            .expect("widths"),
    };
    _text_result(family, &carrier, nullable, Some(result_width))
}

/// py: `_project/project_sql_emission_rows.py:6912`
pub fn _int_carrier_result(
    family: &str,
    values: &[std::sync::Arc<Realization>],
    nullable: &crate::py::BoolOrStr,
    preserve_input: bool,
) -> Option<std::sync::Arc<Realization>> {
    let carrier = _concrete_values(values);
    let kinds: &[&str] = match family {
        "postgres" => &["pg_int2", "pg_int4", "pg_int8"],
        "mysql" => &["my_smallint", "my_int", "my_bigint", "my_signed_int"],
        _ => return None,
    };
    if carrier?.tag != "Int" {
        return None;
    }
    let mut bounds = Vec::new();
    for value in values {
        if _typed_null(value) {
            if value.tag != "Int" {
                return None;
            }
            continue;
        }
        let current = proven_int_bounds(value);
        if value.tag != "Int"
            || value.storage.len() != 1
            || !value
                .storage
                .get("kind")
                .is_some_and(|kind| kinds.iter().any(|k| str_is(kind, k)))
        {
            return None;
        }
        bounds.push((value, current?));
    }
    if bounds.is_empty() {
        return None;
    }
    let binding = values.iter().any(|value| value.binding);
    if preserve_input && !_typed_null(&values[0]) {
        let (value, _) = bounds[0];
        let mut realization = Realization::new(
            "Int",
            value.storage.clone(),
            nullable.clone(),
            value.domain.clone(),
            value.proven_int_range,
        );
        realization.binding = binding;
        return Some(std::sync::Arc::new(realization));
    }
    let low = bounds.iter().map(|(_, c)| c.0).min().expect("bounds");
    let high = bounds.iter().map(|(_, c)| c.1).max().expect("bounds");
    let storage = if family == "mysql" {
        dict(&[("kind", "my_signed_int")])
    } else {
        let bits = bounds
            .iter()
            .map(|(value, _)| int_width(&value.storage["kind"]).expect("a kind"))
            .max()
            .expect("bounds");
        dict(&[(
            "kind",
            ["pg_int2", "pg_int4", "pg_int8"][(bits / 32) as usize],
        )])
    };
    let checked = _checked_int(Some(&storage), low, high, nullable.clone())?;
    Some(with_binding(&checked, binding))
}

/// Opaque values are identified by both their physical storage and
/// their logical domain. A text column cannot stand in for either.
pub(super) fn document_or_bytes_carrier(
    family: &str,
    tag: &str,
    storage: &Dict,
    domain: &Dict,
) -> bool {
    let Some(pyvalue::json::Value::Str(name)) = storage.get("kind") else {
        return false;
    };
    let Some(name) = name.as_str() else {
        return false;
    };
    if (family, tag, name) == ("mysql", "Bytes", "my_varbinary") {
        return storage.len() == 2
            && matches!(storage.get("length"),
            Some(pyvalue::json::Value::Int(n)) if matches!(n.decimal_unlimited().parse::<u16>(), Ok(1..)))
            && dict_eq(domain, &dict(&[("kind", "bytes")]));
    }
    let domain_name = match (family, tag, name) {
        ("postgres", "Bytes", "pg_bytea") | ("mysql", "Bytes", "my_blob") => "bytes",
        ("postgres", "Json", "pg_json" | "pg_jsonb") | ("mysql", "Json", "my_json") => "json",
        _ => return false,
    };
    storage.len() == 1 && dict_eq(domain, &dict(&[("kind", domain_name)]))
}

pub(super) fn bool_carrier(family: &str, value: &Realization) -> bool {
    value.tag == "Bool"
        && dict_eq(&value.domain, &dict(&[("kind", "bool01")]))
        && match family {
            "postgres" => dict_eq(&value.storage, &dict(&[("kind", "pg_bool")])),
            "mysql" => {
                dict_eq(&value.storage, &dict(&[("kind", "my_bool01")]))
                    || dict_eq(&value.storage, &dict(&[("kind", "my_signed_bool")]))
            }
            _ => false,
        }
}

/// py: `_project/project_sql_emission_rows.py:6964`
pub fn _bool_carrier_result(
    family: &str,
    values: &[std::sync::Arc<Realization>],
    nullable: &crate::py::BoolOrStr,
    preserve_input: bool,
) -> Option<std::sync::Arc<Realization>> {
    let carrier = _concrete_values(values);
    if carrier?.tag != "Bool" {
        return None;
    }
    for value in values {
        if _typed_null(value) {
            if value.tag != "Bool" {
                return None;
            }
            continue;
        }
        if !bool_carrier(family, value) {
            return None;
        }
    }
    if preserve_input && !_typed_null(&values[0]) {
        return Some(std::sync::Arc::new(Realization::new(
            "Bool",
            values[0].storage.clone(),
            nullable.clone(),
            values[0].domain.clone(),
            None,
        )));
    }
    Some(_bool(family, nullable))
}

/// py: `_project/project_sql_emission_rows.py:6992`
/// `CHILD_FIELDS.get(type(expression), ())`: the operand links of one plan node, in field order.
pub fn child_fields(
    expression: &pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression,
) -> Vec<std::sync::Arc<pietto_plan::_project::project_sql_plan::ProjectSQLPlanRef>> {
    use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression as E;
    match expression {
        E::ProjectSQLUnary(e) => vec![e.operand.clone()],
        E::ProjectSQLBinary(e) => vec![e.left.clone(), e.right.clone()],
        E::ProjectSQLComparison(e) => vec![e.left.clone(), e.right.clone()],
        E::ProjectSQLIsNull(e) => vec![e.value.clone()],
        E::ProjectSQLBetween(e) => vec![e.value.clone(), e.lower.clone(), e.upper.clone()],
        E::ProjectSQLConditional(e) => {
            vec![
                e.when_true.clone(),
                e.condition.clone(),
                e.when_false.clone(),
            ]
        }
        E::ProjectSQLMembership(e) => std::iter::once(e.value.clone())
            .chain(e.options.iter().cloned())
            .collect(),
        E::ProjectSQLCast(e) => vec![e.value.clone()],
        E::ProjectSQLRelationMembership(e) => vec![e.value.clone()],
        E::ProjectSQLAny(e) => vec![e.predicate.clone()],
        _ => Vec::new(),
    }
}

/// py: `_project/project_sql_emission_rows.py:7006`
pub fn rendered_operand_order(kind: &str, count: usize) -> Vec<usize> {
    if kind == "conditional" && count == 3 {
        vec![1, 0, 2]
    } else {
        (0..count).collect()
    }
}

/// py: `_project/project_sql_emission_rows.py:7012`
/// Preorder original nodes of one authored tree, following its operand links.
pub fn tree_nodes(
    plan: &pietto_plan::_project::project_sql_plan::ProjectSQLPlan,
    reference: &std::sync::Arc<pietto_plan::_project::project_sql_plan::ProjectSQLPlanRef>,
) -> Result<
    Vec<pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression>,
    pietto_plan::_project::project_sql_plan::Raised,
> {
    _tree_nodes(plan, reference, false)
}

/// py: `_project/project_sql_emission_rows.py:7017`
/// Preorder original nodes in the order the SQL renderer visits them.
pub fn rendered_tree_nodes(
    plan: &pietto_plan::_project::project_sql_plan::ProjectSQLPlan,
    reference: &std::sync::Arc<pietto_plan::_project::project_sql_plan::ProjectSQLPlanRef>,
) -> Result<
    Vec<pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression>,
    pietto_plan::_project::project_sql_plan::Raised,
> {
    _tree_nodes(plan, reference, true)
}

/// py: `_project/project_sql_emission_rows.py:7022`
pub fn _tree_nodes(
    plan: &pietto_plan::_project::project_sql_plan::ProjectSQLPlan,
    reference: &std::sync::Arc<pietto_plan::_project::project_sql_plan::ProjectSQLPlanRef>,
    render_order: bool,
) -> Result<
    Vec<pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression>,
    pietto_plan::_project::project_sql_plan::Raised,
> {
    use pietto_plan::_project::project_sql_plan::Raised;
    use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression as E;
    let mut result = Vec::new();
    let mut pending = vec![(reference.clone(), false)];
    let mut active = std::collections::HashSet::new();
    while let Some((current, leaving)) = pending.pop() {
        if leaving {
            active.remove(&std::sync::Arc::as_ptr(&current));
            continue;
        }
        let expression = usize::try_from(current.position)
            .ok()
            .and_then(|position| plan.expressions.get(position))
            .ok_or_else(|| Raised::value_error("expression reference outside the current plan"))?;
        if !std::sync::Arc::ptr_eq(expression.r#ref(), &current)
            || active.contains(&std::sync::Arc::as_ptr(&current))
        {
            return Err(Raised::value_error(
                "expression reference identity or cycle",
            ));
        }
        active.insert(std::sync::Arc::as_ptr(&current));
        pending.push((current, true));
        result.push(expression.clone());
        let children = match expression {
            E::ProjectSQLScalarCall(e) => e.arguments.clone(),
            E::ProjectSQLListOperation(e) => e.body.iter().chain(&e.condition).cloned().collect(),
            E::ProjectSQLMembership(_) => child_fields(expression),
            _ => {
                let fields = child_fields(expression);
                if render_order {
                    let kind = if matches!(expression, E::ProjectSQLConditional(_)) {
                        "conditional"
                    } else {
                        ""
                    };
                    rendered_operand_order(kind, fields.len())
                        .into_iter()
                        .map(|i| fields[i].clone())
                        .collect()
                } else {
                    fields
                }
            }
        };
        pending.extend(children.into_iter().rev().map(|child| (child, false)));
    }
    Ok(result)
}

/// py: `_project/project_sql_emission_rows.py:7067`
/// Every maximal literal/sign chain in SQL rendering order.
pub fn rendered_constant_chains(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    reference: &std::sync::Arc<ProjectSQLPlanRef>,
) -> Result<Vec<ConstantChain>, pietto_plan::_project::project_sql_plan::Raised> {
    Ok(_constant_chains(
        ast,
        &rendered_tree_nodes(plan, reference)?,
        plan,
    ))
}

/// One `_constant_chains` item: (its leaf's position, the chain's root ref, its leaf).
pub type ConstantChain = (
    usize,
    std::sync::Arc<ProjectSQLPlanRef>,
    pietto_plan::_project::project_sql_emission_parameters::Original,
);

/// py: `_project/project_sql_emission_rows.py:7072`
pub fn _constant_chains(
    ast: &Ast,
    expressions: &[PlanExpr],
    plan: &ProjectSQLPlan,
) -> Vec<ConstantChain> {
    use pietto_plan::_project::project_sql_emission_parameters::original_chain;
    let (mut result, mut position) = (Vec::new(), 0);
    while position < expressions.len() {
        let expression = &expressions[position];
        let Some((signs, leaf)) = original_chain(ast, plan, expression.r#ref()) else {
            position += 1;
            continue;
        };
        result.push((position + signs.len(), expression.r#ref().clone(), leaf));
        position += signs.len() + 1;
    }
    result
}

/// py: `_project/project_sql_emission_rows.py:7087`
/// The reference node a stage reads its own input columns through (`type(expression) is
/// reference_type`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ReferenceNode {
    #[default]
    Reference,
    Joined,
    Match,
    Result,
    Window,
}
impl ReferenceNode {
    /// `type(expression) is self`.
    pub fn is_type_of(self, expression: &PlanExpr) -> bool {
        matches!(
            (self, expression),
            (Self::Reference, PlanExpr::ProjectSQLReference(_))
                | (Self::Joined, PlanExpr::ProjectSQLJoinedReference(_))
                | (Self::Match, PlanExpr::ProjectSQLMatchReference(_))
                | (Self::Result, PlanExpr::ProjectSQLResultReference(_))
                | (Self::Window, PlanExpr::ProjectSQLWindowReference(_))
        )
    }
}

/// A Python exception that `build_row_value` lets propagate (no caller catches it).
fn raise(error: pietto_plan::_project::project_sql_plan::Raised) -> ! {
    panic!("{}: {}", error.class, error.message)
}

/// `SQLOperation(original, kind, operands, realization)`.
fn operation(
    original: &PlanExpr,
    kind: &str,
    operands: Vec<RowValue>,
    realization: std::sync::Arc<Realization>,
) -> RowValue {
    RowValue::SQLOperation(std::sync::Arc::new(SQLOperation {
        original: original.clone().into(),
        kind: kind.to_owned(),
        operands,
        realization,
    }))
}

/// py: `_project/project_sql_emission_rows.py:7096`
/// Realize one admitted tree; `Err((code, detail))` refuses it. `mysql_cells` are the stage's
/// S15 cells (mysql_remainder_cells), each the whole value of an item, so no nested value takes
/// them.
pub fn build_row_value(
    ast: &Ast,
    request: &PreparedEmission,
    columns: &RowScope,
    reference: &std::sync::Arc<ProjectSQLPlanRef>,
    uses: &mut Uses,
    reference_type: ReferenceNode,
    mysql_cells: &PlanCells,
) -> Result<RowValue, Problem> {
    #[cfg(feature = "forge-hooks")]
    let _caller = pietto_project_core::_project::forge_hooks::frame(
        "project_sql_emission_rows.build_row_value",
    );
    let _frame = crate::frames::enter("build_row_value");
    crate::frames::peak(&["plan"]);
    use crate::py::BoolOrStr;
    use pietto_plan::_project::project_sql_emission_parameters::{
        self as parameters, OriginalRef, Parameter, PyValue,
    };
    use pietto_plan::py::SQLNullOrSQLAnchorOrSQLUnary as C;
    use std::sync::Arc;
    let plan = request.plan().unwrap_or_else(|error| raise(error));
    let family = request.family.as_str();
    let Some(expression) = usize::try_from(reference.position)
        .ok()
        .and_then(|position| plan.expressions.get(position))
    else {
        return Err(("PIE-B1008", "internal_expression_reference_outside_plan"));
    };
    if !Arc::ptr_eq(expression.r#ref(), reference) {
        return Err(("PIE-B1008", "internal_expression_reference_identity"));
    }
    if parameters::original_chain(ast, &plan, reference).is_some() {
        if let Some(problem) = parameters::chain_problem(ast, &plan, reference, family) {
            return Err(problem);
        }
        return Ok(
            match parameters::build_value(ast, &plan, reference, family, uses)
                .unwrap_or_else(|error| raise(error))
            {
                C::SQLNull(value) => RowValue::SQLNull(value),
                C::SQLAnchor(value) => RowValue::SQLAnchor(value),
                C::SQLUnary(value) => RowValue::SQLUnary(value),
            },
        );
    }
    let build = |reference: &Arc<ProjectSQLPlanRef>, uses: &mut Uses| {
        build_row_value(
            ast,
            request,
            columns,
            reference,
            uses,
            reference_type,
            &PlanCells::new(),
        )
    };
    if let PlanExpr::ProjectSQLParameterRead(read) = expression {
        let r#use = parameters::take_use(uses, &OriginalRef::Project(read.r#ref.clone()))
            .filter(|r#use| {
                matches!(&r#use.parameter, Some(Parameter::Project(p)) if Arc::ptr_eq(p, &read.parameter))
            });
        let Some(r#use) = r#use else {
            return Err(("PIE-B1008", "internal_native_occurrence_allocation"));
        };
        let Some(BoolOrStr::Bool(nullable)) = value_nullable(expression) else {
            return Err(("PIE-B1004", "expression_type_missing"));
        };
        let realization = parameter_realization(
            family,
            &read.parameter.tag,
            nullable,
            false,
            &PyValue::None,
            read.parameter.decimal,
        )
        .unwrap_or_else(|error| raise(error));
        return Ok(RowValue::SQLParameterRead(Arc::new(SQLParameterRead {
            original: parameters::Original::Expression(expression.clone()),
            physical_type: r#use.physical_type.clone(),
            r#use,
            realization,
        })));
    }
    let (Some(tag), Some(nullable)) = (value_tag(expression), value_nullable(expression)) else {
        return Err(("PIE-B1004", "expression_type_missing"));
    };
    let tag = tag.as_str();
    if reference_type.is_type_of(expression)
        || matches!(expression, PlanExpr::ProjectSQLWindowReference(_))
    {
        // A QUALIFY reference is always a read of an established window result port,
        // whatever reference kind the surrounding stage uses.
        let port = crate::_project::project_sql_emission_scopes::expression_port(expression)
            .expect("expression.port");
        let column = match scoped(columns, port) {
            None => return Err(("PIE-B1001", "internal_reference_outside_stage_scope")),
            Some(Scoped::Column(column)) => column,
            Some(_) => panic!("AttributeError: the scope entry at a port has no realization"),
        };
        let realization = column.realization();
        if realization.tag != tag || realization.nullable != nullable {
            return Err(("PIE-B1002", "internal_reference_logical_type_or_null_drift"));
        }
        return Ok(RowValue::SQLStageReference(Arc::new(SQLStageReference {
            original: expression.clone().into(),
            port: PlanRef::Project(port.clone()),
            column: column.clone(),
            realization: realization.clone(),
            scope: column.scope.clone(),
        })));
    }
    let bool_false = BoolOrStr::Bool(false);
    match expression {
        PlanExpr::ProjectSQLReference(_)
        | PlanExpr::ProjectSQLJoinedReference(_)
        | PlanExpr::ProjectSQLMatchReference(_)
        | PlanExpr::ProjectSQLResultReference(_)
        | PlanExpr::ProjectSQLWindowReference(_) => {
            Err(("PIE-B1001", "internal_reference_outside_its_admitted_scope"))
        }
        PlanExpr::ProjectSQLUnary(unary) => {
            let operator = ast.get(unary.expression).operator.as_str();
            if operator == "not" {
                let operand = build(&unary.operand, uses)?;
                let inner = realization_of(ast, &operand, family);
                if tag != "Bool" || inner.tag != "Bool" || !kind_is(&inner.domain, "bool01") {
                    return Err(("PIE-B1003", "not_operand_type_mismatch"));
                }
                return Ok(operation(
                    expression,
                    "not",
                    vec![operand],
                    _bool(family, &nullable),
                ));
            }
            if !matches!(operator, "+" | "-") {
                return Err(("PIE-B1003", "unary_operator_not_admitted"));
            }
            let operand = build(&unary.operand, uses)?;
            let inner = realization_of(ast, &operand, family);
            let operands = std::slice::from_ref(&operand);
            if tag == "Decimal" && inner.tag == "Decimal" && extended_expressions(family) {
                if _decimal_parameters(family, &inner).is_none() {
                    return Err(("PIE-B1004", "decimal_field_storage_missing"));
                }
                let realization = with_nullable(&inner, nullable);
                return Ok(operation(expression, "sign", vec![operand], realization));
            }
            if tag == "Float" {
                let mysql = family == "mysql"
                    && mysql_float_arithmetic_cell(ast, &plan, expression, operands);
                let checked = float_sign(family, &inner, &nullable, mysql)
                    .ok_or(("PIE-B1003", "sign_operand_type_mismatch"))?;
                return Ok(operation(expression, "sign", vec![operand], checked));
            }
            if tag != "Int" || inner.tag != "Int" {
                return Err(("PIE-B1003", "sign_operand_type_mismatch"));
            }
            let (low, high) =
                proven_int_bounds(&inner).ok_or(("PIE-B1004", "int_range_proof_missing"))?;
            let (low, high) = if operator == "-" {
                (-i128::from(high), -i128::from(low))
            } else {
                (i128::from(low), i128::from(high))
            };
            let mysql = family == "mysql" && mysql_checked_cell(ast, &plan, expression, operands);
            let checked = _unary_int(family, &inner, low, high, &nullable, mysql)
                .ok_or(("PIE-B1002", "unary_result_out_of_range"))?;
            Ok(operation(expression, "sign", vec![operand], checked))
        }
        PlanExpr::ProjectSQLIsNull(test) => {
            let operand = build(&test.value, uses)?;
            if tag != "Bool" || nullable != bool_false {
                return Err(("PIE-B1002", "internal_null_test_result_not_non_null_bool"));
            }
            Ok(operation(
                expression,
                "null_test",
                vec![operand],
                _bool(family, &nullable),
            ))
        }
        PlanExpr::ProjectSQLBinary(binary) => _binary(
            ast,
            request,
            columns,
            expression,
            binary,
            tag,
            &nullable,
            uses,
            reference_type,
            mysql_cells.contains(&binary.r#ref),
        ),
        PlanExpr::ProjectSQLComparison(comparison) => _comparison(
            ast,
            request,
            columns,
            expression,
            comparison,
            tag,
            &nullable,
            uses,
            reference_type,
        ),
        PlanExpr::ProjectSQLBetween(between) => _between(
            ast,
            request,
            columns,
            expression,
            between,
            tag,
            &nullable,
            uses,
            reference_type,
        ),
        PlanExpr::ProjectSQLScalarCall(_) | PlanExpr::ProjectSQLAggregateArgumentCall(_) => {
            _scalar_call(
                ast,
                request,
                columns,
                expression,
                tag,
                &nullable,
                uses,
                reference_type,
            )
        }
        PlanExpr::ProjectSQLConditional(conditional) => _conditional(
            ast,
            request,
            columns,
            expression,
            conditional,
            tag,
            &nullable,
            uses,
            reference_type,
        ),
        PlanExpr::ProjectSQLMembership(membership) => _membership(
            ast,
            request,
            columns,
            expression,
            membership,
            tag,
            &nullable,
            uses,
            reference_type,
        ),
        PlanExpr::ProjectSQLCast(cast) => _cast(
            ast,
            request,
            columns,
            expression,
            cast,
            tag,
            &nullable,
            uses,
            reference_type,
        ),
        PlanExpr::ProjectSQLCapturedField(field) => {
            // An inline let's scope carries each capture record's outer row; a captured field
            // may be typed wider (nullable or unknown) than the outer column, which a JOIN
            // condition narrowed.
            const OUTSIDE: Problem = ("PIE-B1001", "internal_captured_field_outside_scope");
            let Some(Scoped::Capture(scope)) = scoped(columns, &field.capture) else {
                return Err(OUTSIDE);
            };
            if !Arc::ptr_eq(&scope.capture.r#ref, &field.capture) {
                return Err(OUTSIDE);
            }
            let fields = &scope.capture.edge.fields;
            let at = fields
                .iter()
                .position(|position| *position == field.position)
                .ok_or(OUTSIDE)?;
            let column = match &scope.reads[at] {
                crate::py::StageColumnOrNestedRead::StageColumn(column) => column.clone(),
                crate::py::StageColumnOrNestedRead::NestedRead(_) => {
                    panic!("AttributeError: a nested read has no scalar realization")
                }
            };
            let mut realization = column.realization().clone();
            if realization.tag != tag {
                return Err(("PIE-B1002", "internal_captured_field_logical_type_drift"));
            }
            if realization.nullable != nullable {
                if realization.nullable != bool_false {
                    return Err(("PIE-B1002", "internal_captured_field_null_drift"));
                }
                realization = with_nullable(&realization, nullable.clone());
            }
            Ok(RowValue::SQLCapturedReference(Arc::new(
                SQLCapturedReference {
                    original: expression.clone().into(),
                    capture: scope.capture.clone().into(),
                    column,
                    realization,
                    scope: scope.alias.clone(),
                },
            )))
        }
        PlanExpr::ProjectSQLAnyReference(any) => {
            const LEXICAL: Problem = ("PIE-B1001", "internal_any_reference_outside_lexical_scope");
            let column = match &any.r#use {
                None => match any.port.as_ref().and_then(|port| scoped(columns, port)) {
                    Some(Scoped::Column(column)) => Some(column.clone()),
                    _ => None,
                },
                Some(r#use) => {
                    let Some(Scoped::Target(target)) = scoped(columns, r#use) else {
                        return Err(LEXICAL);
                    };
                    let symbol = columns.get(&ScopeKey::Any(PlanRef::Project(r#use.clone())));
                    if !matches!(symbol, Some(Scoped::Symbol(symbol)) if Arc::ptr_eq(symbol, &target.symbol))
                    {
                        return Err(LEXICAL);
                    }
                    let Some(position) = any.position else {
                        return Err(LEXICAL);
                    };
                    any_column(request, target, position)
                }
            };
            let Some(column) = column else {
                return Err(("PIE-B1001", "internal_any_reference_outside_input_scope"));
            };
            let realization = column.realization().clone();
            if realization.tag != tag || realization.nullable != nullable {
                return Err((
                    "PIE-B1002",
                    "internal_any_reference_logical_type_or_null_drift",
                ));
            }
            Ok(RowValue::SQLStageReference(Arc::new(SQLStageReference {
                original: expression.clone().into(),
                port: any
                    .port
                    .clone()
                    .map_or_else(|| column.terminal.clone(), PlanRef::Project),
                scope: column.scope.clone(),
                column,
                realization,
            })))
        }
        PlanExpr::ProjectSQLRelationExists(_) | PlanExpr::ProjectSQLAny(_) => {
            // The stage scope carries each readable block target under its own expression
            // block use; existence is never NULL.
            let r#use = match expression {
                PlanExpr::ProjectSQLRelationExists(exists) => &exists.r#use,
                PlanExpr::ProjectSQLAny(any) => &any.r#use,
                _ => unreachable!(),
            };
            let Some(target) = scoped_target(columns, r#use) else {
                return Err(("PIE-B1001", "internal_expression_block_use_outside_scope"));
            };
            if tag != "Bool" || nullable != bool_false {
                return Err(("PIE-B1002", "internal_existence_result_not_non_null_bool"));
            }
            let mut predicate = None;
            if let PlanExpr::ProjectSQLAny(any) = expression {
                let mut scope = columns.clone();
                scope.insert(
                    ScopeKey::Any(PlanRef::Project(any.r#use.clone())),
                    Scoped::Symbol(target.symbol.clone()),
                );
                let value = build_row_value(
                    ast,
                    request,
                    &scope,
                    &any.predicate,
                    uses,
                    reference_type,
                    &PlanCells::new(),
                )?;
                if realization_of(ast, &value, family).tag != "Bool" {
                    return Err(("PIE-B1003", "any_predicate_type_mismatch"));
                }
                predicate = Some(value);
            }
            Ok(RowValue::SQLBlockRead(Arc::new(SQLBlockRead {
                original: expression.clone().into(),
                target: target.clone(),
                realization: _bool(family, &bool_false),
                kind: "exists".to_owned(),
                column: None,
                operands: Vec::new(),
                predicate,
            })))
        }
        PlanExpr::ProjectSQLRelationScalar(scalar) => {
            // One named output of the read producer; no row reads NULL, and more than one
            // row is the database's own runtime error.
            let Some(target) = scoped_target(columns, &scalar.r#use) else {
                return Err(("PIE-B1001", "internal_expression_block_use_outside_scope"));
            };
            let column = target.r#use.edge.column;
            let Some(read) = column.and_then(|column| block_column(target, column)) else {
                return Err(("PIE-B1001", "internal_scalar_read_column_missing"));
            };
            let realization = scalar_read_realization(&read.1);
            if realization.tag != tag || nullable != BoolOrStr::Bool(true) {
                return Err(("PIE-B1002", "scalar_read_type_mismatch"));
            }
            Ok(RowValue::SQLBlockRead(Arc::new(SQLBlockRead {
                original: expression.clone().into(),
                target: target.clone(),
                realization,
                kind: "scalar".to_owned(),
                column,
                operands: Vec::new(),
                predicate: None,
            })))
        }
        PlanExpr::ProjectSQLRelationMembership(membership) => _relation_membership(
            ast,
            request,
            columns,
            expression,
            membership,
            tag,
            &nullable,
            uses,
            reference_type,
        ),
        PlanExpr::ProjectSQLListOperation(list) => _list_operation(
            ast,
            request,
            columns,
            expression,
            list,
            tag,
            &nullable,
            uses,
            reference_type,
        ),
        PlanExpr::ProjectSQLElementReference(element) => {
            _element_reference(columns, expression, element, tag, &nullable)
        }
        _ => Err((
            "PIE-B1003",
            crate::_project::project_sql_emission_joins::site_word(expression),
        )),
    }
}

/// py: `_project/project_sql_emission_rows.py:7394`
pub fn _bool(family: &str, nullable: &crate::py::BoolOrStr) -> std::sync::Arc<Realization> {
    let kind = BOOL_RESULT
        .iter()
        .find(|(f, _)| *f == family)
        .expect("BOOL_RESULT[family]")
        .1;
    std::sync::Arc::new(Realization::new(
        "Bool",
        dict(&[("kind", kind)]),
        nullable.clone(),
        dict(&[("kind", "bool01")]),
        None,
    ))
}

/// py: `_project/project_sql_emission_rows.py:7400`
pub fn _checked_int(
    storage: Option<&Dict>,
    low: i64,
    high: i64,
    nullable: crate::py::BoolOrStr,
) -> Option<std::sync::Arc<Realization>> {
    let _frame = crate::frames::enter("_checked_int");
    let storage = storage?;
    let limits = signed_range(storage)?;
    if low < limits.0 || high > limits.1 {
        return None;
    }
    let mut domain = dict(&[("kind", "int_range")]);
    domain.insert("min".to_owned(), str_value(&low.to_string()));
    domain.insert("max".to_owned(), str_value(&high.to_string()));
    Some(std::sync::Arc::new(Realization::new(
        "Int",
        storage.clone(),
        nullable,
        domain,
        Some((low, high)),
    )))
}

/// py: `_project/project_sql_emission_rows.py:7415`
pub const NARROW_PG_INTS: &[&str] = &["pg_int2", "pg_int4"];

/// py: `_project/project_sql_emission_rows.py:7416`
pub const INT8_WIDEN: &[&str] = &["CAST(", " AS pg_catalog.int8)"];

/// py: `_project/project_sql_emission_rows.py:7417`
pub const SIGNED64: (i64, i64) = (i64::MIN, i64::MAX);

/// py: `_project/project_sql_emission_rows.py:7421`
pub const TARGET_CHECKED_SIGNED64: &str = "target_checked_signed64_narrowing";

/// py: `_project/project_sql_emission_rows.py:7423`
pub const CHECKED_INT_STORAGE: &[(&str, &[(&str, &str)])] = &[
    ("postgres", &[("kind", "pg_int8")]),
    ("mysql", &[("kind", "my_signed_int")]),
];

/// py: `_project/project_sql_emission_rows.py:7427`
pub const TARGET_CHECKED_DECIMAL: &str = "target_checked_decimal_overflow";

/// py: `_project/project_sql_emission_rows.py:7431`
pub const TARGET_CHECKED_BINARY64: &str = "target_checked_binary64_overflow";

/// A Float `*` or `/` whose non-zero result rounds to zero, which fails the statement.
pub const TARGET_CHECKED_BINARY64_UNDERFLOW: &str = "target_checked_binary64_underflow";

/// A Float `/`, or a PostgreSQL Float `%`, whose zero divisor fails the statement.
pub const TARGET_CHECKED_BINARY64_DIVISION: &str = "target_checked_binary64_division";

/// A MySQL `lpad` whose result may pass the server's packet, which fails the statement.
pub const TARGET_CHECKED_TEXT_PACKET: &str = "target_checked_text_packet";

/// An Int `/` or `%`, on MySQL under its guard, whose zero divisor fails the statement; on
/// PostgreSQL MIN / -1 also fails, with an overflow's SQLSTATE. Kept from the project JSON.
pub const TARGET_CHECKED_SIGNED64_DIVISION: &str = "target_checked_signed64_division";

use super::project_sql_emission_aggregation::{mysql_signed_int, mysql_signed_range};

/// py: `_project/project_sql_emission_rows.py:7434`
/// The exact interval and physical operands must support a checked operation.
pub fn _target_checked_int(
    family: &str,
    storage: Option<&Dict>,
    low: i128,
    high: i128,
    nullable: &crate::py::BoolOrStr,
    mysql_operands: &[std::sync::Arc<Realization>],
) -> Option<std::sync::Arc<Realization>> {
    let _frame = crate::frames::enter("_target_checked_int");
    if family == "mysql" {
        // Recovery qualification keeps the original checked BIGINT cells.
        if !extended_expressions(family) && !mysql_checked_operands(mysql_operands) {
            return None;
        }
        if !storage.is_some_and(|s| dict_eq(s, &dict(&[("kind", "my_signed_int")])))
            || mysql_operands.is_empty()
            || !mysql_operands.iter().all(|v| mysql_signed_int(v))
        {
            return None;
        }
    } else if family != "postgres"
        || !storage.is_some_and(|s| dict_eq(s, &dict(&[("kind", "pg_int8")])))
    {
        return None;
    }
    let (min, max) = (SIGNED64.0 as i128, SIGNED64.1 as i128);
    if high < min || low > max {
        return None;
    }
    checked_wide(storage, low.max(min), high.min(max), nullable)
}

/// `original.expression.operator` of a unary or binary original (None for another kind).
pub fn original_operator<'a>(
    ast: &'a pietto_ast::ast_nodes::Ast,
    original: &pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression,
) -> Option<&'a str> {
    use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression as E;
    match original {
        E::ProjectSQLUnary(u) => Some(ast.get(u.expression).operator.as_str()),
        E::ProjectSQLBinary(b) => Some(ast.get(b.expression).operator.as_str()),
        _ => None,
    }
}

/// `original.callee_symbol.name` of a call original (None for another kind).
pub fn callee_name(
    original: &pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression,
) -> Option<&str> {
    use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression as E;
    match original {
        E::ProjectSQLScalarCall(c) => Some(c.callee_symbol.name.as_str()),
        E::ProjectSQLAggregateArgumentCall(c) => Some(c.callee_symbol.name.as_str()),
        _ => None,
    }
}

/// py: `_project/project_sql_emission_rows.py:7458`
/// Whether one realized Int sign, arithmetic or `abs` relies on the target's checked signed
/// 64-bit operation: its exact range, recomputed from its operands, leaves signed 64 bits.
pub fn target_checked(
    ast: &pietto_ast::ast_nodes::Ast,
    family: &str,
    operation: &SQLOperation,
) -> bool {
    let result = &operation.realization;
    let checked = CHECKED_INT_STORAGE.iter().find(|(f, _)| *f == family);
    if result.tag != "Int"
        || result.binding
        || !checked.is_some_and(|(_, storage)| dict_eq(&result.storage, &dict(storage)))
    {
        return false;
    }
    let mut bounds = Vec::new();
    for operand in &operation.operands {
        let Some(interval) = proven_int_bounds(&realization_of(ast, operand, family)) else {
            return false;
        };
        bounds.push(interval);
    }
    let operator = || {
        operation
            .original
            .operator(ast)
            .expect("original.expression.operator")
    };
    let (low, high) = match (operation.kind.as_str(), &bounds[..]) {
        ("arithmetic", [left, right]) => {
            if matches!(operator(), "/" | "%") {
                return false;
            }
            _interval(operator(), left, right)
        }
        ("sign", [(low, high)]) => {
            let (low, high) = (i128::from(*low), i128::from(*high));
            if operator() == "-" {
                (-high, -low)
            } else {
                (low, high)
            }
        }
        ("scalar_call", [(low, high)])
            if operation
                .original
                .callee_name()
                .expect("original.callee_symbol")
                == "abs" =>
        {
            let (low, high) = (i128::from(*low), i128::from(*high));
            (low.max(-high).max(0), (-low).max(high))
        }
        _ => return false,
    };
    low < i128::from(SIGNED64.0) || high > i128::from(SIGNED64.1)
}

/// py: `_project/project_sql_emission_rows.py:7497`
/// The evidence of each way one realized operation can fail its statement: a checked bigint
/// range, a MySQL `lpad` past the server's packet, a zero divisor, or a Float `+`, `-` or `*`
/// that no literal fold proves finite (E4; on MySQL only in an MC E4 cell).
pub fn checked_evidence(ast: &Ast, family: &str, operation: &SQLOperation) -> Vec<&'static str> {
    if target_checked(ast, family, operation) {
        return vec![TARGET_CHECKED_SIGNED64];
    }
    if mysql_guarded_pad(ast, family, operation) {
        return vec![TARGET_CHECKED_TEXT_PACKET];
    }
    if operation.kind != "arithmetic" {
        return Vec::new();
    }
    let folded =
        || (operation.operands.iter()).all(|operand| _float_literal_value(ast, operand).is_some());
    match (
        operation.realization.tag.as_str(),
        operation.original.operator(ast),
    ) {
        ("Float", Some("/")) => vec![
            TARGET_CHECKED_BINARY64,
            TARGET_CHECKED_BINARY64_UNDERFLOW,
            TARGET_CHECKED_BINARY64_DIVISION,
        ],
        ("Float", Some("%")) if family == "postgres" => vec![TARGET_CHECKED_BINARY64_DIVISION],
        ("Float", Some("*")) if !folded() => {
            vec![TARGET_CHECKED_BINARY64, TARGET_CHECKED_BINARY64_UNDERFLOW]
        }
        ("Float", Some("+" | "-")) if !folded() => vec![TARGET_CHECKED_BINARY64],
        ("Int", Some("/" | "%"))
            if family == "postgres" || mysql_guarded_division(ast, family, operation) =>
        {
            vec![TARGET_CHECKED_SIGNED64_DIVISION]
        }
        _ => Vec::new(),
    }
}

/// py: `_project/project_sql_emission_rows.py:7514`
pub fn _widened_int(
    family: &str,
    storage: Option<&Dict>,
    low: i128,
    high: i128,
    nullable: &crate::py::BoolOrStr,
) -> Option<std::sync::Arc<Realization>> {
    let _frame = crate::frames::enter("_widened_int");
    let storage = storage.filter(|_| family == "postgres")?;
    let kind = storage.get("kind").expect("storage[\"kind\"]");
    if !NARROW_PG_INTS.iter().any(|narrow| str_is(kind, narrow)) {
        return None;
    }
    checked_wide(Some(&dict(&[("kind", "pg_int8")])), low, high, nullable)
}

/// py: `_project/project_sql_emission_rows.py:7525`
/// Widen the first operand of an Int operation to the target's signed bigint.
pub fn int8_widened(ast: &Ast, family: &str, operation: &SQLOperation) -> bool {
    let result = &operation.realization;
    if family == "mysql" {
        // A materialized remainder of narrow inputs may arrive as LONG.
        // Computed operands can themselves have a narrow display width.
        return operation.kind == "arithmetic"
            && operation.original.operator(ast) == Some("%")
            && result.tag == "Int"
            && operation.operands.len() == 2
            && operation.operands.iter().all(|operand| {
                let value = realization_of(ast, operand, family);
                kind_is(&value.storage, "my_smallint") || kind_is(&value.storage, "my_signed_int")
            });
    }
    family == "postgres"
        && (matches!(operation.kind.as_str(), "sign" | "arithmetic")
            || operation.kind == "scalar_call"
                && operation
                    .original
                    .callee_name()
                    .expect("original.callee_symbol")
                    == "abs")
        && result.tag == "Int"
        && dict_eq(&result.storage, &dict(&[("kind", "pg_int8")]))
        && !operation.operands.is_empty()
        && operation.operands.iter().all(|operand| {
            realization_of(ast, operand, family)
                .storage
                .get("kind")
                .is_some_and(|kind| NARROW_PG_INTS.iter().any(|narrow| str_is(kind, narrow)))
        })
}

/// py: `_project/project_sql_emission_rows.py:7546`
pub fn float_sign(
    family: &str,
    inner: &std::sync::Arc<Realization>,
    nullable: &crate::py::BoolOrStr,
    mysql_float: bool,
) -> Option<std::sync::Arc<Realization>> {
    if !(family == "postgres" && float_carrier(inner, Some(family), true)
        || family == "mysql" && mysql_float && mysql_float_operands(std::slice::from_ref(inner)))
    {
        return None;
    }
    let kind = if family == "postgres" {
        "pg_float8"
    } else {
        "my_double"
    };
    Some(std::sync::Arc::new(Realization::new(
        "Float",
        dict(&[("kind", kind)]),
        nullable.clone(),
        dict(FINITE_FLOAT),
        None,
    )))
}

/// py: `_project/project_sql_emission_rows.py:7567`
pub fn _unary_int(
    family: &str,
    inner: &std::sync::Arc<Realization>,
    low: i128,
    high: i128,
    nullable: &crate::py::BoolOrStr,
    mysql_checked: bool,
) -> Option<std::sync::Arc<Realization>> {
    let _frame = crate::frames::enter("_unary_int");
    let storage = _arithmetic_storage(family, inner, inner);
    let checked = checked_wide(storage.as_ref(), low, high, nullable)
        .or_else(|| _widened_int(family, storage.as_ref(), low, high, nullable));
    match checked {
        Some(checked) => Some(with_binding(&checked, inner.binding)),
        None if inner.binding => deferred_int(storage.as_ref(), nullable),
        None if family == "mysql" && !mysql_checked && !extended_expressions(family) => None,
        // Negation and ABS can overflow only at the signed minimum.
        // The claimed interval must come from one of those two operations.
        None if family == "mysql"
            && !proven_int_bounds(inner).is_some_and(|(min, max)| {
                let negated_min = -i128::from(max);
                min == i64::MIN
                    && high == -i128::from(min)
                    && (low == negated_min || low == negated_min.max(0))
            }) =>
        {
            None
        }
        None => _target_checked_int(
            family,
            storage.as_ref(),
            low,
            high,
            nullable,
            std::slice::from_ref(inner),
        ),
    }
}

/// A row carrier must fit the selected server without rounding.
pub(super) fn decimal_fits_target(family: &str, precision: i64, scale: i64) -> bool {
    (1..=65).contains(&precision)
        && (0..=precision).contains(&scale)
        && (family == "postgres" || scale <= 30)
}

/// py: `_project/project_sql_emission_rows.py:7592`
pub fn _decimal_parameters(family: &str, value: &Realization) -> Option<(i64, i64)> {
    let expected = if family == "postgres" {
        "pg_numeric"
    } else {
        "my_decimal"
    };
    let (storage, domain) = (&value.storage, &value.domain);
    if value.tag != "Decimal"
        || !storage
            .get("kind")
            .is_some_and(|kind| str_is(kind, expected))
    {
        return None;
    }
    let precision = storage.get("precision").and_then(int_of)?;
    let scale = storage.get("scale").and_then(int_of)?;
    if !(0 <= scale && scale <= precision && precision <= 65) {
        return None;
    }
    let mut want = dict(&[("kind", "decimal")]);
    want.insert("precision".to_owned(), int_value(precision));
    want.insert("scale".to_owned(), int_value(scale));
    (*domain == want).then_some((precision, scale))
}

/// py: `_project/project_sql_emission_rows.py:7610`
pub fn decimal_operand_parameters(
    family: &str,
    value: &Realization,
    origin: Option<&str>,
) -> Option<(i64, i64)> {
    if matches!(origin, Some("decimal" | "decimal_parameter")) {
        return _decimal_parameters(family, value);
    }
    if !matches!(origin, Some("int" | "int_literal" | "int_parameter")) || value.tag != "Int" {
        return None;
    }
    if family == "mysql" {
        let origin_matches = match origin {
            Some("int") => ["my_smallint", "my_int", "my_bigint"]
                .iter()
                .any(|kind| kind_is(&value.storage, kind)),
            _ => kind_is(&value.storage, "my_signed_int"),
        };
        if value.storage.len() != 1 || !origin_matches {
            return None;
        }
    }
    let bounds = proven_int_bounds(value)?;
    let bits = value.storage.get("kind").and_then(int_width)?;
    let physical = signed_range(&value.storage)?;
    if !(physical.0 <= bounds.0 && bounds.0 <= bounds.1 && bounds.1 <= physical.1) {
        return None;
    }
    if origin == Some("int_literal") {
        let (low, high) = bounds;
        if low != high {
            return None;
        }
        if family != "mysql" {
            return Some(((low as i128).abs().to_string().len().max(1) as i64, 0));
        }
    }
    // Both syntaxes render CAST(... AS SIGNED). MySQL assigns it 20
    // decimal digits even for a singleton, unlike a BIGINT field's 19.
    if family == "mysql" && matches!(origin, Some("int_literal" | "int_parameter")) {
        return Some((20, 0));
    }
    Some(match bits {
        16 => (5, 0),
        32 => (10, 0),
        _ => (19, 0),
    })
}

pub(super) fn decimal_sum_parameters(
    family: &str,
    value: &Realization,
) -> Option<(&'static str, i64, i64)> {
    let (precision, scale) = _decimal_parameters(family, value)?;
    let (kind, result_precision) = match family {
        "postgres" => ("pg_numeric", precision + 19),
        // The MySQL 8.4 SUM of a signed DECIMAL exposes 22 extra digits.
        // The global aggregate's source key separately bounds every partial sum.
        "mysql" if precision > 0 && value.storage.len() == 3 => ("my_decimal", precision + 22),
        _ => return None,
    };
    decimal_fits_target(family, result_precision, scale).then_some((kind, result_precision, scale))
}

/// py: `_project/project_sql_emission_rows.py:7633`
pub fn decimal_sum_realization(
    family: &str,
    value: &Realization,
    nullable: &crate::py::BoolOrStr,
) -> Option<std::sync::Arc<Realization>> {
    let (kind, result_precision, scale) = decimal_sum_parameters(family, value)?;
    let mut storage = dict(&[("kind", kind)]);
    storage.insert("precision".to_owned(), int_value(result_precision));
    storage.insert("scale".to_owned(), int_value(scale));
    let mut domain = dict(&[("kind", "decimal")]);
    domain.insert("precision".to_owned(), int_value(result_precision));
    domain.insert("scale".to_owned(), int_value(scale));
    Some(std::sync::Arc::new(Realization::new(
        "Decimal",
        storage,
        nullable.clone(),
        domain,
        None,
    )))
}

/// py: `_project/project_sql_emission_rows.py:7653`
/// One exact finite Float literal/sign value, never a field value.
pub fn _float_literal_value(ast: &Ast, value: &RowValue) -> Option<f64> {
    let _frame = crate::frames::enter("_float_literal_value");
    use pietto_plan::_project::project_sql_emission_parameters::{
        PyValue, ValueNode, result_value, tag_of, value_nodes,
    };
    // `parameters.value_nodes` raises ValueError for any other node.
    crate::frames::peak(&["value_nodes"]);
    let constant = constant_of(value)?;
    let nodes = value_nodes(&constant);
    let leaf = nodes.last()?;
    if !matches!(leaf, ValueNode::SQLLiteral(_) | ValueNode::SQLParameter(_))
        || tag_of(ast, leaf.original()) != Some("Float")
    {
        return None;
    }
    crate::frames::peak(&["result_value", "value_nodes"]);
    match result_value(ast, &constant) {
        Ok(PyValue::Float(result)) if result.is_finite() => Some(result),
        Ok(_) => None,
        Err(raised) => caught(raised),
    }
}

/// py: `_project/project_sql_emission_rows.py:7670`
/// The E9 operand class retained by the row tree, never an inferred value.
pub fn decimal_operand_origin(ast: &Ast, value: &RowValue, family: &str) -> Option<&'static str> {
    let _frame = crate::frames::enter("decimal_operand_origin");
    use pietto_plan::_project::project_sql_emission_parameters::PyValue;
    let realization = realization_of(ast, value, family);
    let source_field = matches!(value, RowValue::SQLStageReference(r)
        if r.column.field.is_some() && r.column.source_port.is_some());
    let computed = family == "postgres"
        && matches!(
            value,
            RowValue::SQLStageReference(_) | RowValue::SQLOperation(_)
        );
    if realization.tag == "Decimal" {
        if let RowValue::SQLParameterRead(_) = value {
            return Some("decimal_parameter");
        }
        return (source_field || computed && _decimal_parameters(family, &realization).is_some())
            .then_some("decimal");
    }
    if realization.tag != "Int" {
        return None;
    }
    if let Some((tag, PyValue::Int(_))) = _static_literal_value(ast, value)
        && tag == "Int"
    {
        return Some("int_literal");
    }
    if let RowValue::SQLParameterRead(_) = value {
        return Some("int_parameter");
    }
    (source_field || computed && proven_int_bounds(&realization).is_some()).then_some("int")
}

/// py: `_project/project_sql_emission_rows.py:7706`
pub fn _operands(
    ast: &Ast,
    request: &PreparedEmission,
    columns: &RowScope,
    refs: &[&std::sync::Arc<ProjectSQLPlanRef>],
    uses: &mut Uses,
    reference_type: ReferenceNode,
) -> Result<Vec<RowValue>, Problem> {
    let _frame = crate::frames::enter("_operands");
    let values = refs
        .iter()
        .map(|reference| {
            build_row_value(
                ast,
                request,
                columns,
                reference,
                uses,
                reference_type,
                &PlanCells::new(),
            )
        })
        .collect();
    #[cfg(feature = "forge-hooks")]
    if let Some(spy) =
        crate::_project::forge_hooks::hook::<fn(&Result<Vec<RowValue>, Problem>)>("rows._operands")
    {
        spy(&values);
    }
    values
}

/// `values` as one test compares them: a `Text` literal beside a `Date` or a `Timestamp` keeps
/// its literal, and its anchor casts it to the type it spells (`civil_literals`). Any other text
/// stays `Text`, a pair that the comparison laws refuse.
pub fn civil_operands(ast: &Ast, family: &str, mut values: Vec<RowValue>) -> Vec<RowValue> {
    use pietto_plan::_project::project_sql_emission_parameters as parameters;
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) = crate::_project::forge_hooks::hook::<
        fn(&Ast, &str, Vec<RowValue>) -> Vec<RowValue>,
    >("rows.civil_operands")
    {
        return replaced(ast, family, values);
    }
    if !extended_expressions(family) {
        return values;
    }
    let operands: Vec<(String, Option<String>)> = values
        .iter()
        .map(|value| match value {
            RowValue::SQLNull(null) => {
                let tag = null.original.value_type();
                (
                    tag.map_or(String::new(), |t| t.resolved_type.name.clone()),
                    None,
                )
            }
            _ => (
                realization_of(ast, value, family).tag.clone(),
                literal_text(ast, value),
            ),
        })
        .collect();
    let operands: Vec<_> = (operands.iter())
        .map(|(tag, text)| (tag.as_str(), text.as_deref()))
        .collect();
    let civil = pietto_semantic::semantic::constants::civil_literals(&operands);
    for (value, civil) in values.iter_mut().zip(civil) {
        if let (RowValue::SQLAnchor(anchor), Some(physical)) = (
            &*value,
            civil.and_then(|civil| parameters::parameter_physical(family, civil)),
        ) {
            *value = RowValue::SQLAnchor(std::sync::Arc::new(parameters::SQLAnchor {
                original: anchor.original.clone(),
                physical_type: physical.to_owned(),
                operand: anchor.operand.clone(),
            }));
        }
    }
    values
}

/// The text of a direct `Text` literal, or of the value bound to its slot.
fn literal_text(ast: &Ast, value: &RowValue) -> Option<String> {
    use pietto_plan::_project::project_sql_emission_parameters::{PyValue, result_value};
    let RowValue::SQLAnchor(_) = value else {
        return None;
    };
    match result_value(ast, &constant_of(value)?) {
        Ok(PyValue::Str(text)) => text.as_str().map(str::to_owned),
        _ => None,
    }
}

/// py: `_project/project_sql_emission_rows.py:7721`
pub fn _binary(
    ast: &Ast,
    request: &PreparedEmission,
    columns: &RowScope,
    expression: &PlanExpr,
    binary: &pietto_plan::_project::project_sql_plan_expressions::ProjectSQLBinary,
    tag: &str,
    nullable: &crate::py::BoolOrStr,
    uses: &mut Uses,
    reference_type: ReferenceNode,
    cell: bool,
) -> Result<RowValue, Problem> {
    #[cfg(feature = "forge-hooks")]
    let _caller =
        pietto_project_core::_project::forge_hooks::frame("project_sql_emission_rows._binary");
    let _frame = crate::frames::enter("_binary");
    let operator = ast.get(binary.expression).operator.as_str();
    if !ARITHMETIC.contains(&operator) && !LOGICAL.contains(&operator) {
        return Err(("PIE-B1003", "binary_operator_not_admitted"));
    }
    let values = _operands(
        ast,
        request,
        columns,
        &[&binary.left, &binary.right],
        uses,
        reference_type,
    )?;
    let family = request.family.as_str();
    let plan = request.plan().unwrap_or_else(|error| raise(error));
    let (left, right) = crate::frames::genexpr(|| {
        (
            realization_of(ast, &values[0], family),
            realization_of(ast, &values[1], family),
        )
    });
    let floats = crate::frames::genexpr(|| {
        (
            _float_literal_value(ast, &values[0]),
            _float_literal_value(ast, &values[1]),
        )
    });
    let direct = values.iter().all(|value| {
        matches!(value, RowValue::SQLStageReference(r)
            if r.column.field.is_some() && r.column.source_port.is_some())
    });
    let origins: Vec<Option<String>> = values
        .iter()
        .map(|value| {
            crate::frames::genexpr(|| decimal_operand_origin(ast, value, family).map(str::to_owned))
        })
        .collect();
    let float_values = match floats {
        (Some(left), Some(right)) => Some((left, right)),
        _ => None,
    };
    let checked = resolved_binary_realization(
        family,
        operator,
        tag,
        nullable,
        &left,
        &right,
        direct,
        Some(&origins),
        float_values.as_ref(),
        family == "mysql" && mysql_checked_cell(ast, &plan, expression, &values),
        cell,
        family == "mysql" && mysql_float_arithmetic_cell(ast, &plan, expression, &values),
    )?;
    if family == "mysql"
        && matches!(operator, "/" | "%")
        && tag == "Int"
        && !mysql_division_operands(ast, &plan, operator, &values)
    {
        return Err(("PIE-B1003", "binary_operator_not_admitted"));
    }
    if family == "mysql"
        && operator == "/"
        && tag == "Float"
        && !mysql_quotient_operands(ast, &values, 0)
    {
        return Err(("PIE-B1003", "float_division_not_admitted"));
    }
    let kind = if LOGICAL.contains(&operator) {
        "logical"
    } else {
        "arithmetic"
    };
    Ok(operation(expression, kind, values, checked))
}

/// py: `_project/project_sql_emission_rows.py:7773`
/// Original range/domain law over resolved operands; no name resolution.
pub fn resolved_binary_realization(
    family: &str,
    operator: &str,
    tag: &str,
    nullable: &crate::py::BoolOrStr,
    left: &std::sync::Arc<Realization>,
    right: &std::sync::Arc<Realization>,
    direct_decimal_sources: bool,
    decimal_operand_origins: Option<&[Option<String>]>,
    float_values: Option<&(f64, f64)>,
    mysql_checked: bool,
    mysql_remainder: bool,
    mysql_float: bool,
) -> Resolved {
    let _frame = crate::frames::enter("resolved_binary_realization");
    // Test seam: installed, Python's `_folding(law)` (every pair of Float literals as 1.0 * 1.0).
    #[cfg(feature = "forge-hooks")]
    let float_values =
        match crate::_project::forge_hooks::hook::<fn()>("rows.resolved_binary_realization") {
            Some(_) => float_values.and(Some(&(1.0, 1.0))),
            None => float_values,
        };
    let pair = [left.clone(), right.clone()];
    let not_false = !matches!(nullable, crate::py::BoolOrStr::Bool(false));
    let remainder = family == "mysql"
        && operator == "%"
        && not_false
        && mysql_remainder
        && mysql_remainder_operands(tag, &pair);
    if LOGICAL.contains(&operator) {
        if tag != "Bool" || left.tag != "Bool" || right.tag != "Bool" {
            return Err(("PIE-B1003", "logical_operand_type_mismatch"));
        }
        if !kind_is(&left.domain, "bool01") || !kind_is(&right.domain, "bool01") {
            return Err(("PIE-B1002", "logical_operand_out_of_range"));
        }
        return Ok(_bool(family, nullable));
    }
    if !ARITHMETIC.contains(&operator) {
        return Err(("PIE-B1003", "binary_operator_not_admitted"));
    }
    let decimal_or_int = |t: &str| t == "Decimal" || t == "Int";
    if tag == "Decimal" && decimal_or_int(&left.tag) && decimal_or_int(&right.tag) {
        let defaulted;
        let origins = match decimal_operand_origins {
            Some(origins) => origins,
            None => {
                let origin = direct_decimal_sources.then(|| "decimal".to_owned());
                defaulted = [origin.clone(), origin];
                &defaulted[..]
            }
        };
        if origins.len() != 2 || origins.iter().any(Option::is_none) {
            return Err(("PIE-B1003", "decimal_operand_not_admitted"));
        }
        let (Some(left_parameters), Some(right_parameters)) = (
            decimal_operand_parameters(family, left, origins[0].as_deref()),
            decimal_operand_parameters(family, right, origins[1].as_deref()),
        ) else {
            return Err(("PIE-B1004", "decimal_field_storage_missing"));
        };
        let (left_precision, left_scale) = left_parameters;
        let (right_precision, right_scale) = right_parameters;
        let parameter_origin = origins
            .iter()
            .any(|origin| origin.as_deref() == Some("decimal_parameter"));
        let both_decimal = left.tag == "Decimal" && right.tag == "Decimal";
        let (precision, scale) = if operator == "+" || operator == "-" {
            if both_decimal && parameter_origin && left_scale == right_scale {
                return Err(("PIE-B1003", "decimal_operand_not_admitted"));
            }
            let other = !extended_expressions(family);
            if other && (left.tag == "Int" || right.tag == "Int") {
                return Err(("PIE-B1003", "arithmetic_operand_not_admitted"));
            }
            if other && left_scale != right_scale {
                return Err(("PIE-B1003", "decimal_scale_mismatch"));
            }
            let scale = left_scale.max(right_scale);
            (
                (left_precision - left_scale).max(right_precision - right_scale) + 1 + scale,
                scale,
            )
        } else if operator == "*" && left.tag != right.tag {
            if !extended_expressions(family) {
                return Err(("PIE-B1003", "binary_operator_not_admitted"));
            }
            // PostgreSQL reserves all 19 digits of a signed Int. MySQL
            // retains the native decimal precision of the rendered operand.
            let ((precision, scale), (digits, _)) = if left.tag == "Decimal" {
                (left_parameters, right_parameters)
            } else {
                (right_parameters, left_parameters)
            };
            (
                precision + if family == "mysql" { digits } else { 19 },
                scale,
            )
        } else if operator == "*" && parameter_origin {
            return Err(("PIE-B1003", "decimal_operand_not_admitted"));
        } else if operator == "*" && both_decimal {
            (left_precision + right_precision, left_scale + right_scale)
        } else {
            return Err(("PIE-B1003", "binary_operator_not_admitted"));
        };
        if !decimal_fits_target(family, precision, scale) {
            return Err(("PIE-B1002", "decimal_result_out_of_range"));
        }
        let kind = if family == "postgres" {
            "pg_numeric"
        } else {
            "my_decimal"
        };
        let numbered = |kind: &str| {
            let mut d = dict(&[("kind", kind)]);
            d.insert("precision".to_owned(), int_value(precision));
            d.insert("scale".to_owned(), int_value(scale));
            d
        };
        return Ok(realized(
            "Decimal",
            numbered(kind),
            nullable,
            numbered("decimal"),
        ));
    }
    if tag == "Float" && left.tag == "Float" && right.tag == "Float" {
        // A window distribution is a finite Float from 0 to 1.
        let postgres_carriers = family == "postgres"
            && float_carrier(left, Some(family), true)
            && float_carrier(right, Some(family), true);
        if remainder {
            return Ok(realized(
                "Float",
                dict(&[("kind", "my_double")]),
                nullable,
                dict(FINITE_FLOAT),
            ));
        }
        if operator == "%" || operator == "/" {
            let quotient = operator == "/"
                && family == "mysql"
                && extended_expressions(family)
                && mysql_float_operands(&pair);
            if !postgres_carriers && !quotient {
                return Err((
                    "PIE-B1003",
                    if operator == "%" {
                        "float_remainder_not_admitted"
                    } else {
                        "float_division_not_admitted"
                    },
                ));
            }
            let kind = if quotient { "my_double" } else { "pg_float8" };
            return Ok(realized(
                "Float",
                dict(&[("kind", kind)]),
                nullable,
                dict(FINITE_FLOAT),
            ));
        }
        if let Some(&(left_value, right_value)) = float_values {
            let result = match operator {
                "+" => left_value + right_value,
                "-" => left_value - right_value,
                _ => left_value * right_value,
            };
            // PostgreSQL's float8 `*` also fails a product of two non-zero
            // values that rounds to zero (22003 underflow); MySQL returns 0.0.
            if !result.is_finite()
                || operator == "*" && result == 0.0 && left_value != 0.0 && right_value != 0.0
            {
                return Err(("PIE-B1002", "float_result_out_of_range"));
            }
        } else if !(postgres_carriers
            || family == "mysql" && mysql_float && mysql_float_operands(&pair))
        {
            return Err(("PIE-B1003", "float_operand_not_admitted"));
        }
        let kind = if family == "postgres" {
            "pg_float8"
        } else {
            "my_double"
        };
        return Ok(realized(
            "Float",
            dict(&[("kind", kind)]),
            nullable,
            dict(FINITE_FLOAT),
        ));
    }
    if tag != "Int" || left.tag != "Int" || right.tag != "Int" {
        return Err(("PIE-B1003", "arithmetic_operand_not_admitted"));
    }
    if operator == "/" || operator == "%" {
        let division = not_false
            && family == "mysql"
            && extended_expressions(family)
            && (pair.iter()).all(|value| _typed_null(value) || mysql_signed_range(value));
        let kind = if remainder || division {
            // |l % r| < |r|, and MySQL's `MIN % -1` is 0; |l DIV r| <= |l|, but for
            // `MIN DIV -1`, which MySQL refuses.
            "my_bigint"
        } else if family != "postgres" {
            return Err(("PIE-B1003", "binary_operator_not_admitted"));
        } else {
            // PostgreSQL's int8 operators preserve the value or raise.
            "pg_int8"
        };
        let mut domain = dict(&[("kind", "int_range")]);
        domain.insert("min".to_owned(), str_value(&SIGNED64.0.to_string()));
        domain.insert("max".to_owned(), str_value(&SIGNED64.1.to_string()));
        return Ok(std::sync::Arc::new(Realization::new(
            "Int",
            dict(&[("kind", kind)]),
            nullable.clone(),
            domain,
            Some(SIGNED64),
        )));
    }
    if _typed_null(left) != _typed_null(right) {
        let other = if _typed_null(left) { right } else { left };
        return _null_int_arithmetic(family, other, nullable);
    }
    let (Some(left_bounds), Some(right_bounds)) =
        (proven_int_bounds(left), proven_int_bounds(right))
    else {
        return Err(("PIE-B1004", "int_range_proof_missing"));
    };
    let (low, high) = _interval(operator, &left_bounds, &right_bounds);
    let storage = _arithmetic_storage(family, left, right);
    let binding = left.binding || right.binding;
    let checked = checked_wide(storage.as_ref(), low, high, nullable)
        .or_else(|| _widened_int(family, storage.as_ref(), low, high, nullable));
    let checked = match checked {
        None if binding => deferred_int(storage.as_ref(), nullable),
        Some(checked) => Some(with_binding(&checked, binding)),
        None => _target_checked_int(
            family,
            storage.as_ref(),
            low,
            high,
            nullable,
            if mysql_checked || family == "mysql" && extended_expressions(family) {
                &pair[..]
            } else {
                &[]
            },
        ),
    };
    checked.ok_or(("PIE-B1002", "arithmetic_result_out_of_range"))
}

/// py: `_project/project_sql_emission_rows.py:8037`
/// Int arithmetic with one typed NULL operand is NULL on every row: the single value 0.
pub fn _null_int_arithmetic(
    family: &str,
    other: &std::sync::Arc<Realization>,
    nullable: &crate::py::BoolOrStr,
) -> Resolved {
    if _arithmetic_storage(family, other, other).is_none() {
        return Err(("PIE-B1002", "arithmetic_result_out_of_range"));
    }
    let kind = pietto_plan::_project::project_sql_emission_parameters::physical(family, "Int")
        .expect("PHYSICAL[family][\"Int\"]");
    Ok(
        _checked_int(Some(&dict(&[("kind", kind)])), 0, 0, nullable.clone())
            .expect("0 fits every Int carrier"),
    )
}

/// py: `_project/project_sql_emission_rows.py:8050`
/// Whether operand `position` is the typed NULL of Int arithmetic, which renders CAST.
pub fn null_cast(operation: &SQLOperation, position: usize) -> bool {
    operation.kind == "arithmetic"
        && operation.realization.tag == "Int"
        && matches!(operation.operands[position], RowValue::SQLNull(_))
}

/// Whether MySQL compares operand `position`, a `Date` beside a `Timestamp`, as a DATETIME(6).
/// MySQL looks an index on a DATE up by a DATETIME that it rounds to a day, and drops the test:
/// 23:59:59.5 finds the next day.
pub fn civil_cast(ast: &Ast, family: &str, operation: &SQLOperation, position: usize) -> bool {
    let is = |operand: &RowValue, tag: &str| realization_of(ast, operand, family).tag == tag;
    family == "mysql"
        && is(&operation.operands[position], "Date")
        && (operation.operands.iter()).any(|operand| is(operand, "Timestamp"))
}

/// py: `_project/project_sql_emission_rows.py:8062`
pub fn null_cast_close(family: &str) -> String {
    use pietto_plan::_project::project_sql_emission_parameters as parameters;
    let physical = parameters::physical(family, "Int").expect("PHYSICAL[family][\"Int\"]");
    parameters::anchor_suffix(physical, None).expect("anchor_suffix")
}

/// py: `_project/project_sql_emission_rows.py:8066`
pub fn _comparison(
    ast: &Ast,
    request: &PreparedEmission,
    columns: &RowScope,
    expression: &PlanExpr,
    comparison: &pietto_plan::_project::project_sql_plan_expressions::ProjectSQLComparison,
    tag: &str,
    nullable: &crate::py::BoolOrStr,
    uses: &mut Uses,
    reference_type: ReferenceNode,
) -> Result<RowValue, Problem> {
    let _frame = crate::frames::enter("_comparison");
    let operator = ast.get(comparison.expression).operator.as_str();
    if !COMPARISONS.iter().any(|(known, _)| *known == operator) {
        return Err(("PIE-B1003", "comparison_operator_not_admitted"));
    }
    let values = _operands(
        ast,
        request,
        columns,
        &[&comparison.left, &comparison.right],
        uses,
        reference_type,
    )?;
    let family = request.family.as_str();
    let values = civil_operands(ast, family, values);
    let (left, right) = crate::frames::genexpr(|| {
        (
            realization_of(ast, &values[0], family),
            realization_of(ast, &values[1], family),
        )
    });
    let checked = if matches!(operator, "like" | "not like") {
        resolved_like_realization(family, tag, nullable, &left, &right)
    } else {
        let rows_both_sides = crate::frames::genexpr(|| values.iter().all(_reads_row));
        let float_cell = (family == "mysql"
            && rows_both_sides
            && left.tag == "Float"
            && matches!(operator, "==" | "!="))
        .then(|| mysql_float_cell(ast, request, expression))
        .flatten();
        resolved_comparison_realization(
            family,
            tag,
            nullable,
            &left,
            &right,
            Some(operator),
            rows_both_sides,
            float_cell.as_ref(),
        )
    }?;
    Ok(operation(expression, "comparison", values, checked))
}

/// py: `_project/project_sql_emission_rows.py:8106`
pub fn _between(
    ast: &Ast,
    request: &PreparedEmission,
    columns: &RowScope,
    expression: &PlanExpr,
    between: &pietto_plan::_project::project_sql_plan_expressions::ProjectSQLBetween,
    tag: &str,
    nullable: &crate::py::BoolOrStr,
    uses: &mut Uses,
    reference_type: ReferenceNode,
) -> Result<RowValue, Problem> {
    let refs = [&between.value, &between.lower, &between.upper];
    let values = _operands(ast, request, columns, &refs, uses, reference_type)?;
    let family = request.family.as_str();
    let values = civil_operands(ast, family, values);
    let realized: Vec<_> = values
        .iter()
        .map(|value| realization_of(ast, value, family))
        .collect();
    let checked = resolved_between_realization(family, tag, nullable, &realized)?;
    Ok(operation(expression, "between", values, checked))
}

/// py: `_project/project_sql_emission_rows.py:8129`
/// A field, captured outer field or block read; a literal or a header parameter reads no row.
pub fn _reads_row(value: &RowValue) -> bool {
    let _frame = crate::frames::enter("_reads_row");
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) =
        crate::_project::forge_hooks::hook::<fn(&RowValue) -> bool>("rows._reads_row")
    {
        return replaced(value);
    }
    value_nodes(value).iter().any(|node| {
        matches!(
            node,
            RowValue::SQLStageReference(_)
                | RowValue::SQLCapturedReference(_)
                | RowValue::SQLBlockRead(_)
        )
    })
}

/// py: `_project/project_sql_emission_rows.py:8157`
pub const _SAME_ROW_FORMS: &[&str] = &["==", "!=", "not !=", "same_value", "not same_value"];

/// py: `_project/project_sql_emission_rows.py:8158`
pub static MYSQL_FLOAT_ROW_CELLS: std::sync::LazyLock<std::collections::HashSet<Cell>> =
    std::sync::LazyLock::new(|| {
        let mut cells = std::collections::HashSet::new();
        for place in ["select", "where"] {
            for form in _SAME_ROW_FORMS {
                cells.insert(Cell::strs(&["same_row", place, form]));
            }
        }
        for (kind, form) in [
            ("inner", "=="),
            ("inner", "not !="),
            ("left", "=="),
            ("anti", "=="),
        ] {
            for key in ["none", "text"] {
                cells.insert(Cell::strs(&[kind, key, form]));
            }
        }
        cells
    });

/// py: `_project/project_sql_emission_rows.py:8179`
pub const MYSQL_FLOAT_CELL_KEY_WIDTHS: &[i64] = &[64, 1000];

/// py: `_project/project_sql_emission_rows.py:8187`
/// The fields of each source of a cell as carriers (mysql_float_cell_carrier), in declaration
/// order, by the cell's frame.
pub static MYSQL_FLOAT_CELL_TABLES: std::sync::LazyLock<
    indexmap::IndexMap<&'static str, Vec<crate::py::StrOrInt>>,
> = std::sync::LazyLock::new(|| {
    use crate::py::StrOrInt::{Int, Str};
    let s = |text: &str| Str(text.to_owned());
    let joined = vec![s("int"), s("float"), Int(64), Int(1000)];
    indexmap::IndexMap::from([
        ("same_row", vec![s("int"), s("float"), s("float")]),
        ("inner", joined.clone()),
        ("left", joined.clone()),
        ("anti", joined),
    ])
});

/// py: `_project/project_sql_emission_rows.py:8194`
pub const _MYSQL_FLOAT_PLAN_PARTS: &[&str] = &[
    "literal_sites",
    "sources",
    "blocks",
    "input_uses",
    "source_ports",
    "input_ports",
    "all_exports",
    "exports",
    "projections",
    "boundaries",
    "symbols",
    "origins",
    "demands",
    "expression_sites",
    "expressions",
    "operands",
    "stage_ports",
    "filters",
    "result_ports",
    "result_exports",
    "joins",
    "join_inputs",
    "join_ports",
    "join_tails",
    "expression_block_uses",
];

/// py: `_project/project_sql_emission_rows.py:8225`
/// The qualified carrier of one contract field representation (JSON text), or None.
pub fn mysql_float_cell_carrier(representation: &str) -> Option<crate::py::StrOrInt> {
    let value = json_value(representation)?;
    if !matches!(value, pyvalue::json::Value::Object(_)) {
        return None;
    }
    let double = json_value(
        r#"{"domain": {"kind": "finite_float", "format": "binary64"}, "nullable": true, "storage": {"kind": "my_double"}}"#,
    )
    .expect("literal");
    if py_eq(&value, &double) {
        return Some(crate::py::StrOrInt::Str("float".to_owned()));
    }
    let member = |key: &str| object_get(&value, key);
    let bigint = json_value(r#"{"kind": "my_bigint"}"#).expect("literal");
    if member("storage").is_some_and(|s| py_eq(s, &bigint))
        && matches!(member("nullable"), Some(pyvalue::json::Value::Bool(false)))
        && member("domain").is_some_and(|domain| {
            object_get(domain, "kind").is_some_and(|kind| str_is(kind, "int_range"))
        })
    {
        return Some(crate::py::StrOrInt::Str("int".to_owned()));
    }
    MYSQL_FLOAT_CELL_KEY_WIDTHS
        .iter()
        .find(|width| {
            let varchar = json_value(&format!(
                r#"{{"domain": {{"collation": "utf8mb4_0900_bin", "encoding": "utf8mb4", "kind": "text", "max_characters": {width}, "padding": "NO PAD"}}, "nullable": false, "storage": {{"kind": "my_varchar", "length": {width}}}}}"#
            ))
            .expect("literal");
            py_eq(&value, &varchar)
        })
        .map(|width| crate::py::StrOrInt::Int(*width))
}

/// py: `_project/project_sql_emission_rows.py:8266`
/// The carriers the other SELECT items of `cell` may read directly: a non-null BIGINT id
/// beside a SELECT item cell, also the nullable DOUBLE values beside a WHERE or a JOIN.
pub fn mysql_float_cell_items(cell: &Cell) -> &'static [&'static str] {
    let Cell::Tuple(items) = cell else {
        panic!("TypeError: a cell is a tuple")
    };
    if items[1] == Cell::s("select") {
        &["int"]
    } else {
        &["int", "float"]
    }
}

/// py: `_project/project_sql_emission_rows.py:8273`
/// The frame every Phase77 statement cell shares: the JOIN kind ("inner", "left" or "right";
/// None without a JOIN) inside `Some`, None outside the frame (see the Python docstring).
/// Python's `at` is `_planned`.
pub fn _unit_query(plan: &ProjectSQLPlan, joined: bool) -> Option<Option<&'static str>> {
    use pietto_ast::ast_nodes::AuthoredJoinKind as J;
    use pietto_plan::py::ProjectSQLBoundaryOrProjectSQLJoinTail as Boundary;
    let (blocks, joins) = (&plan.blocks, &plan.joins);
    let uses = &plan.expression_block_uses;
    let has_joins = !joins.is_empty();
    if plan.expressions.len() > plan.projections.len() + 9
        || joins.len() != usize::from(joined)
        || has_joins && !uses.is_empty()
        || plan.filters.len() > if has_joins { 0 } else { 1 }
        || blocks.is_empty()
        || blocks.len() > if has_joins { 1 } else { 2 }
        || plan.sources.len() != if has_joins || !uses.is_empty() { 2 } else { 1 }
        || plan_tables(plan)
            .iter()
            .any(|(name, held)| *held && !_MYSQL_FLOAT_PLAN_PARTS.contains(name))
    {
        return None;
    }
    if !has_joins {
        return Some(None);
    }
    let (join, inputs) = (&joins[0], &plan.join_inputs);
    let kind = match join.kind {
        J::Inner => Some("inner"),
        J::Left => Some("left"),
        J::Right => Some("right"),
        _ => None,
    };
    let same = |a: &Option<std::sync::Arc<ProjectSQLPlanRef>>,
                b: &std::sync::Arc<ProjectSQLPlanRef>| {
        a.as_ref().is_some_and(|a| std::sync::Arc::ptr_eq(a, b))
    };
    if kind.is_none()
        || !join.equalities.is_empty()
        || inputs.len() != 2
        || match (&inputs[0].producer, &inputs[1].producer) {
            (Some(a), Some(b)) => std::sync::Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
        || inputs.iter().any(|item| {
            item.predecessor.is_some()
                || !plan
                    .sources
                    .iter()
                    .any(|source| same(&item.producer, &source.r#ref))
        })
        || blocks[0].kind != Stage::Projection
        || !matches!(blocks[0].boundary, Boundary::ProjectSQLJoinTail(_))
    {
        return None;
    }
    Some(kind)
}

/// py: `_project/project_sql_emission_rows.py:8343`
/// The selected query as written declares no `let` and no named window, and no plan
/// expression comes from an inlined `def`; with `anti` (an R02 ANTI cell) it may declare one
/// alias: the binder its WHERE's `not any(...)` names.
pub fn _unit_written(ast: &Ast, plan: &ProjectSQLPlan, anti: bool) -> bool {
    let owner = &plan.scope.selected_owner;
    let module = &plan.scope.completed.semantic_result.modules[owner.module_position as usize];
    let written = authored_definitions(ast, module)[owner.declaration_position as usize];
    let (lets, tree, named_windows) = match ast.node(written) {
        Node::QueryDef(d) => (
            &d.naming_declarations,
            d.where_clause,
            !d.named_windows.is_empty(),
        ),
        Node::TableDef(d) => (
            &d.naming_declarations,
            d.where_clause,
            !d.named_windows.is_empty(),
        ),
        _ => return false,
    };
    let tree = tree.map(|clause| ast.get(clause).expression);
    // The plan's `any(...)` names the source an alias resolves to; the binder an ANTI `let`
    // must be is the one its WHERE names as written.
    let binder = match tree {
        Some(Expr::UnaryExpr(unary)) if anti && ast.get(unary).operator == "not" => {
            match ast.get(unary).operand {
                Expr::AnyExpr(any) => Some(ast.get(any).relation_name.as_str()),
                _ => None,
            }
        }
        _ => None,
    };
    !(named_windows
        || plan
            .expressions
            .iter()
            .any(|item| !ast.inlined_arguments(item.expression()).is_empty())
        || !lets.is_empty() && (lets.len() != 1 || Some(ast.get(lets[0]).name.as_str()) != binder))
}

/// One `_mysql_float_shape`: (cell, operands, keys, selected, computed).
pub type FloatShape<'p> = (
    Cell,
    Vec<Option<&'p PlanExpr>>,
    Vec<Option<&'p PlanExpr>>,
    Vec<&'p PlanExpr>,
    Vec<&'p PlanExpr>,
);

/// `getattr(value, name)` for `name` in ("left", "right", "operand") that `value` has.
fn left_right_operand(value: &PlanExpr) -> Vec<&std::sync::Arc<ProjectSQLPlanRef>> {
    match value {
        PlanExpr::ProjectSQLBinary(e) => vec![&e.left, &e.right],
        PlanExpr::ProjectSQLComparison(e) => vec![&e.left, &e.right],
        PlanExpr::ProjectSQLUnary(e) => vec![&e.operand],
        _ => Vec::new(),
    }
}

/// `item.port` of a reference expression (AttributeError for another kind).
fn reference_port(item: &PlanExpr) -> Option<&std::sync::Arc<ProjectSQLPlanRef>> {
    match item {
        PlanExpr::ProjectSQLReference(e) => Some(&e.port),
        PlanExpr::ProjectSQLJoinedReference(e) => Some(&e.port),
        PlanExpr::ProjectSQLMatchReference(e) => Some(&e.port),
        PlanExpr::ProjectSQLAnyReference(e) => e.port.as_ref(),
        _ => panic!("AttributeError: this expression has no attribute 'port'"),
    }
}

/// py: `_project/project_sql_emission_rows.py:8386`
/// The structural cell of `expression` from the plan, with the reference expressions it reads:
/// (cell, operands, keys, selected, computed), or None (see the Python docstring).
pub fn _mysql_float_shape<'p>(
    ast: &Ast,
    plan: &'p ProjectSQLPlan,
    expression: &PlanExpr,
) -> Option<FloatShape<'p>> {
    use pietto_plan::_project::project_sql_plan::ProjectSQLBoundaryReason;
    use pietto_plan::py::ProjectSQLBoundaryOrProjectSQLJoinTail as Boundary;
    #[derive(Clone, Copy, PartialEq)]
    enum Kind {
        Reference,
        Joined,
        Match,
        Any,
    }
    let kind_of = |e: Option<&PlanExpr>| match e {
        Some(PlanExpr::ProjectSQLReference(_)) => Some(Kind::Reference),
        Some(PlanExpr::ProjectSQLJoinedReference(_)) => Some(Kind::Joined),
        Some(PlanExpr::ProjectSQLMatchReference(_)) => Some(Kind::Match),
        Some(PlanExpr::ProjectSQLAnyReference(_)) => Some(Kind::Any),
        _ => None,
    };
    let operator = |e: Option<&PlanExpr>| e.and_then(|e| original_operator(ast, e));
    let mut kind = _unit_query(plan, plan.joins.len() == 1)?;
    let at = |reference: &std::sync::Arc<ProjectSQLPlanRef>| _planned(plan, reference);
    let (blocks, joins, uses) = (&plan.blocks, &plan.joins, &plan.expression_block_uses);
    let roots: Vec<Option<&PlanExpr>> = plan
        .projections
        .iter()
        .map(|item| at(&item.expression))
        .collect();
    let (mut keys, mut parts, mut shape) = (Vec::new(), 0usize, ("same_row", "select"));
    let (mut reference, items, mut root);
    if !joins.is_empty() {
        if !matches!(kind, Some("inner" | "left")) {
            return None;
        }
        (reference, items, root) = (Kind::Match, Kind::Joined, joins[0].on.as_ref().and_then(at));
    } else {
        let stages: &[Stage] = if plan.filters.is_empty() {
            &[Stage::Projection]
        } else {
            &[Stage::Where, Stage::Projection]
        };
        if blocks.len() != stages.len()
            || blocks
                .iter()
                .zip(stages)
                .any(|(block, stage)| block.kind != *stage)
            || blocks.iter().any(|block| {
                !matches!(&block.boundary, Boundary::ProjectSQLBoundary(b)
                    if b.reason == ProjectSQLBoundaryReason::SourceInput)
            })
        {
            return None;
        }
        (reference, items) = (Kind::Reference, Kind::Reference);
        if let Some(filter) = plan.filters.first() {
            (root, shape) = (at(&filter.predicate), ("same_row", "where"));
        } else {
            let trees: Vec<_> = roots
                .iter()
                .filter(|value| kind_of(**value) != Some(items))
                .collect();
            let [tree] = trees[..] else {
                return None;
            };
            (root, shape) = (*tree, ("same_row", "select"));
        }
        if !uses.is_empty() {
            let exists = match root {
                Some(PlanExpr::ProjectSQLUnary(unary)) if operator(root) == Some("not") => {
                    at(&unary.operand)
                }
                _ => None,
            };
            let Some(PlanExpr::ProjectSQLAny(exists)) = exists.filter(|_| !plan.filters.is_empty())
            else {
                return None;
            };
            (root, reference, kind, parts) = (at(&exists.predicate), Kind::Any, Some("anti"), 2);
        }
    }
    if !joins.is_empty() || !uses.is_empty() {
        let mut place = "none";
        if let Some(PlanExpr::ProjectSQLBinary(binary)) = root
            && operator(root) == Some("and")
        {
            let Some(PlanExpr::ProjectSQLComparison(key)) = at(&binary.right) else {
                return None;
            };
            if ast.get(key.expression).operator != "==" {
                return None;
            }
            keys = vec![at(&key.left), at(&key.right)];
            if keys.iter().any(|side| kind_of(*side) != Some(reference)) {
                return None;
            }
            (root, place, parts) = (at(&binary.left), "text", parts + 4);
        }
        shape = (kind.expect("a JOIN or ANTI frame has a kind"), place);
    }
    let (mut node, mut negated) = (root, false);
    if let Some(PlanExpr::ProjectSQLUnary(unary)) = root
        && operator(root) == Some("not")
    {
        (node, negated) = (at(&unary.operand), true);
    }
    let node = node.filter(|node| std::sync::Arc::ptr_eq(node.r#ref(), expression.r#ref()))?;
    let (form, operands): (&str, Vec<&std::sync::Arc<ProjectSQLPlanRef>>) = match node {
        PlanExpr::ProjectSQLComparison(c)
            if matches!(ast.get(c.expression).operator.as_str(), "==" | "!=") =>
        {
            (
                ast.get(c.expression).operator.as_str(),
                vec![&c.left, &c.right],
            )
        }
        PlanExpr::ProjectSQLScalarCall(call)
            if call.callee_symbol.namespace == pietto_ir::ir::model::SymbolNamespace::Callable
                && call.callee_symbol.name == "same_value"
                && call.arguments.len() == 2 =>
        {
            ("same_value", call.arguments.iter().collect())
        }
        _ => return None,
    };
    let operands: Vec<Option<&PlanExpr>> = operands.into_iter().map(at).collect();
    let selected: Vec<&PlanExpr> = roots
        .iter()
        .flatten()
        .copied()
        .filter(|v| kind_of(Some(v)) == Some(items))
        .collect();
    // MC E4B's P9: a JOIN cell's SELECT item may be an E4B operation over its joined fields.
    let computed: Vec<&PlanExpr> = if joins.is_empty() {
        Vec::new()
    } else {
        let statement = mysql_float_statement(ast, plan);
        roots
            .iter()
            .flatten()
            .copied()
            .filter(|v| kind_of(Some(v)) != Some(items) && statement.contains(v.r#ref()))
            .collect()
    };
    fn size(plan: &ProjectSQLPlan, value: &PlanExpr) -> usize {
        1 + left_right_operand(value)
            .into_iter()
            .filter_map(|r| _planned(plan, r))
            .map(|child| size(plan, child))
            .sum::<usize>()
    }
    if operands
        .iter()
        .any(|item| kind_of(*item) != Some(reference))
        || plan.expressions.len()
            != selected.len()
                + computed.iter().map(|c| size(plan, c)).sum::<usize>()
                + 3
                + usize::from(negated)
                + parts
        || !_unit_written(ast, plan, !uses.is_empty())
    {
        return None;
    }
    let form = if negated {
        format!("not {form}")
    } else {
        form.to_owned()
    };
    let cell = Cell::Tuple(vec![Cell::s(shape.0), Cell::s(shape.1), Cell::Str(form)]);
    Some((cell, operands, keys, selected, computed))
}

/// py: `_project/project_sql_emission_rows.py:8520`
/// The source port and contract field a reference port reads directly: stage, JOIN and input
/// ports lead to one source port, at most four steps away. None otherwise.
pub fn _mysql_float_field(
    request: &PreparedEmission,
    plan: &ProjectSQLPlan,
    reference: &std::sync::Arc<ProjectSQLPlanRef>,
) -> Option<(
    std::sync::Arc<pietto_plan::_project::project_sql_plan::ProjectSQLPort>,
    std::sync::Arc<crate::_project::project_sql_emission_contract::BoundField>,
)> {
    let mut reference = reference.clone();
    for _ in 0..5 {
        if let Some(port) = plan
            .source_ports
            .iter()
            .find(|port| std::sync::Arc::ptr_eq(&port.r#ref, &reference))
        {
            let fields: Vec<_> = request
                .sources
                .iter()
                .flat_map(|source| &source.fields)
                .filter(|field| std::sync::Arc::ptr_eq(&field.field, &port.field))
                .collect();
            return match &fields[..] {
                [only] => Some((port.clone(), (*only).clone())),
                _ => None,
            };
        }
        let mut step = None;
        for item in &plan.stage_ports {
            if std::sync::Arc::ptr_eq(&item.r#ref, &reference) {
                step = Some(item.source.clone());
            }
        }
        for item in &plan.join_ports {
            if std::sync::Arc::ptr_eq(&item.r#ref, &reference) {
                step = Some(item.source.clone());
            }
        }
        for item in &plan.input_ports {
            if std::sync::Arc::ptr_eq(&item.r#ref, &reference) {
                step = item.producer_port.clone();
            }
        }
        reference = step?;
    }
    None
}

/// py: `_project/project_sql_emission_rows.py:8548`
/// The cell of one MySQL Float comparison or `same_value` call of two row reads (see the
/// Python docstring); None outside every cell and while emission derives as main.
pub fn mysql_float_cell(
    ast: &Ast,
    request: &PreparedEmission,
    expression: &PlanExpr,
) -> Option<Cell> {
    use crate::py::StrOrInt;
    use std::sync::Arc;
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) = crate::_project::forge_hooks::hook::<
        fn(&Ast, &PreparedEmission, &PlanExpr) -> Option<Cell>,
    >("rows.mysql_float_cell")
    {
        return replaced(ast, request, expression);
    }
    if let Some((cell, calls)) = nullsafe_join_cell(ast, request, false)
        && calls.contains(expression.r#ref())
    {
        return Some(cell);
    }
    if AS_MAIN.get() {
        return None;
    }
    let plan = request.plan().unwrap_or_else(|error| raise(error));
    let plan = &*plan;
    let (cell, operands, keys, mut selected, computed) = _mysql_float_shape(ast, plan, expression)?;
    let representation = |field: &crate::_project::project_sql_emission_contract::BoundField| {
        std::str::from_utf8(&field.representation)
            .expect("UTF-8")
            .to_owned()
    };
    for value in computed {
        // P9: the first joined field operand, in written order, whose declared nullability is
        // the operation's (any operand's); none refuses.
        let fields: Vec<&PlanExpr> = left_right_operand(value)
            .into_iter()
            .filter_map(|r| _planned(plan, r))
            .filter(|item| matches!(item, PlanExpr::ProjectSQLJoinedReference(_)))
            .collect();
        let found: Vec<_> = fields
            .iter()
            .map(|item| {
                _mysql_float_field(request, plan, reference_port(item).expect("a joined port"))
            })
            .collect();
        if fields.is_empty() || found.iter().any(Option::is_none) {
            return None;
        }
        let nulls: Vec<bool> = found
            .iter()
            .flatten()
            .map(|(_, field)| {
                let value =
                    json_value(&representation(field)).expect("a contract representation is JSON");
                matches!(
                    object_get(&value, "nullable"),
                    Some(pyvalue::json::Value::Bool(true))
                )
            })
            .collect();
        let any = nulls.iter().any(|null| *null);
        let chosen = fields.iter().zip(&nulls).find(|(_, null)| **null == any)?;
        selected.push(chosen.0);
    }
    let Cell::Tuple(parts) = &cell else {
        unreachable!("a cell is a tuple")
    };
    let Cell::Str(frame) = &parts[0] else {
        unreachable!("a cell starts with its frame")
    };
    let binder = (frame == "anti").then(|| &plan.expression_block_uses[0]);
    let exports: Vec<_> = plan
        .bindings
        .definitions
        .iter()
        .filter(|item| binder.is_some_and(|b| Arc::ptr_eq(&item.r#ref, &b.producer)))
        .map(|item| &item.exports)
        .collect();
    let read_port = |item: &PlanExpr| -> Option<Arc<ProjectSQLPlanRef>> {
        // A binder field reads I's export at its position, as any_column does.
        match item {
            PlanExpr::ProjectSQLAnyReference(any) if any.r#use.is_some() => {
                let [export] = exports[..] else { return None };
                let (position, width) = (any.position?, export.len() as i64);
                if position >= width {
                    return None;
                }
                // A negative position indexes from the end, as Python's does.
                let position = usize::try_from(if position < 0 {
                    width + position
                } else {
                    position
                })
                .expect("IndexError: tuple index out of range");
                Some(export[position].r#ref.clone())
            }
            _ => reference_port(item).cloned(),
        }
    };
    let found: Vec<_> = operands
        .iter()
        .chain(&keys)
        .map(|item| item.expect("a typed reference"))
        .chain(selected.iter().copied())
        .map(|item| read_port(item).and_then(|port| _mysql_float_field(request, plan, &port)))
        .collect();
    if found.iter().any(Option::is_none) {
        return None;
    }
    let reads: Vec<_> = found.into_iter().flatten().collect();
    let ports: Vec<_> = reads.iter().map(|(port, _)| port).collect();
    let carriers: Vec<Option<StrOrInt>> = reads
        .iter()
        .map(|(_, field)| mysql_float_cell_carrier(&representation(field)))
        .collect();
    let owners: Vec<_> = ports.iter().map(|port| &port.owner).collect();
    let sources: Vec<_> = request
        .sources
        .iter()
        .filter(|source| {
            plan.sources
                .iter()
                .any(|item| Arc::ptr_eq(&source.owner, &item.source.owner()))
        })
        .collect();
    let tables: std::collections::HashSet<(&str, &str)> = sources
        .iter()
        .map(|s| (s.namespace.as_str(), s.name.as_str()))
        .collect();
    let allowed = mysql_float_cell_items(&cell);
    let checked: Vec<_> = sources
        .iter()
        .filter(|source| {
            binder.is_none_or(|binder| {
                !plan.sources.iter().any(|item| {
                    Arc::ptr_eq(&item.r#ref, &binder.producer)
                        && Arc::ptr_eq(&item.source.owner(), &source.owner)
                })
            })
        })
        .collect();
    let table: Vec<Option<StrOrInt>> = MYSQL_FLOAT_CELL_TABLES
        .get(frame.as_str())
        .unwrap_or_else(|| panic!("KeyError: '{frame}'"))
        .iter()
        .cloned()
        .map(Some)
        .collect();
    let held_ok = |source: &crate::_project::project_sql_emission_contract::BoundSource| {
        let mut found: Vec<Option<StrOrInt>> = source
            .fields
            .iter()
            .map(|f| mysql_float_cell_carrier(&representation(f)))
            .collect();
        if binder.is_none() {
            return found == table;
        }
        // ANTI: O's fields in any order (the R02 whitelist): Counter equality.
        let mut expected = table.clone();
        found.sort();
        expected.sort();
        found == expected
    };
    let float = Some(StrOrInt::Str("float".to_owned()));
    let is_str = |carrier: &Option<StrOrInt>, names: &[&str]| matches!(carrier, Some(StrOrInt::Str(s)) if names.contains(&s.as_str()));
    if sources.len() != plan.sources.len()
        || checked.iter().any(|source| !held_ok(source))
        || carriers.len() < 2
        || carriers[0] != float
        || carriers[1] != float
        || Arc::ptr_eq(ports[0], ports[1])
        || carriers
            .iter()
            .skip(2 + keys.len())
            .any(|carrier| !is_str(carrier, allowed))
        || frame != "same_row" && (Arc::ptr_eq(owners[0], owners[1]) || tables.len() != 2)
        || !keys.is_empty()
            && (carriers[2] != carriers[3]
                || !matches!(carriers[2], Some(StrOrInt::Int(w)) if MYSQL_FLOAT_CELL_KEY_WIDTHS.contains(&w))
                || Arc::ptr_eq(owners[2], owners[3]))
    {
        return None;
    }
    Some(cell)
}

/// py: `_project/project_sql_emission_rows.py:8689`
pub const _MYSQL_FLOAT_KEY_SETS: &[&[&str]] = &[
    &["H"],
    &["F"],
    &["H", "H"],
    &["F", "F"],
    &["H", "N", "H"],
    &["F", "N", "F"],
];

/// py: `_project/project_sql_emission_rows.py:8697`
pub static MYSQL_FLOAT_KEY_CELLS: std::sync::LazyLock<std::collections::HashSet<Cell>> =
    std::sync::LazyLock::new(|| {
        _MYSQL_FLOAT_KEY_SETS
            .iter()
            .map(|keys| Cell::Tuple(vec![Cell::s("group"), Cell::strs(keys)]))
            .collect()
    });

/// py: `_project/project_sql_emission_rows.py:8701`
/// Symbol, logical tag and contract representation (JSON) of each S07 key carrier.
pub const MYSQL_FLOAT_KEY_CARRIERS: &[(&str, &str, &str)] = &[
    (
        "F",
        "Float",
        r#"{"domain": {"kind": "finite_float", "format": "binary64"}, "nullable": true, "storage": {"kind": "my_double"}}"#,
    ),
    (
        "H",
        "Float",
        r#"{"domain": {"kind": "finite_float", "format": "binary64"}, "nullable": false, "storage": {"kind": "my_double"}}"#,
    ),
    (
        "N",
        "Text",
        r#"{"domain": {"collation": "utf8mb4_0900_bin", "encoding": "utf8mb4", "kind": "text", "max_characters": 64, "padding": "NO PAD"}, "nullable": false, "storage": {"kind": "my_varchar", "length": 64}}"#,
    ),
];

/// py: `_project/project_sql_emission_rows.py:8726`
pub const _MYSQL_FLOAT_LET_KEY_PARTS: &[&str] =
    &["let_values", "expression_sites", "expressions", "operands"];

/// py: `_project/project_sql_emission_rows.py:8730`
pub const _MYSQL_FLOAT_KEY_PARTS: &[&str] = &[
    "literal_sites",
    "sources",
    "blocks",
    "input_uses",
    "source_ports",
    "input_ports",
    "all_exports",
    "exports",
    "boundaries",
    "symbols",
    "origins",
    "demands",
    "stage_ports",
    "result_ports",
    "result_exports",
    "aggregations",
    "group_keys",
    "aggregates",
    "aggregate_projections",
];

/// py: `_project/project_sql_emission_rows.py:8755`
pub fn mysql_float_key_carrier(tag: &str, representation: &str) -> Option<&'static str> {
    let value = json_value(representation)?;
    MYSQL_FLOAT_KEY_CARRIERS
        .iter()
        .find(|(_, carrier_tag, carrier)| {
            *carrier_tag == tag && py_eq(&json_value(carrier).expect("literal"), &value)
        })
        .map(|(symbol, _, _)| *symbol)
}

/// py: `_project/project_sql_emission_rows.py:8768`
/// The S07 cell (MYSQL_FLOAT_KEY_CELLS) of the statement, from the plan, the contract fields
/// its keys read and the declarations as written (see the Python docstring); None outside
/// every cell and while emission derives as main (AS_MAIN).
pub fn mysql_float_key_cell(ast: &Ast, request: &PreparedEmission) -> Option<Cell> {
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) = crate::_project::forge_hooks::hook::<
        fn(&Ast, &PreparedEmission) -> Option<Cell>,
    >("rows.mysql_float_key_cell")
    {
        return replaced(ast, request);
    }
    use crate::_project::project_sql_emission_aggregation::function_name;
    use pietto_ast::ast_nodes::Definition as D;
    use pietto_plan::_project::project_sql_plan::ProjectSQLBoundaryReason;
    use pietto_plan::py::ProjectSQLBoundaryOrProjectSQLJoinTail as Boundary;
    use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as O;
    use std::sync::Arc;
    if AS_MAIN.get() {
        return None;
    }
    let plan = request.plan().unwrap_or_else(|error| raise(error));
    let plan = &*plan;
    let lets = &plan.let_values;
    if plan.aggregations.is_empty()
        || plan_tables(plan).iter().any(|(name, held)| {
            *held
                && !_MYSQL_FLOAT_KEY_PARTS.contains(name)
                && !(!lets.is_empty() && _MYSQL_FLOAT_LET_KEY_PARTS.contains(name))
        })
    {
        return None;
    }
    let blocks = &plan.blocks;
    let named: Vec<_> = plan
        .bindings
        .definitions
        .iter()
        .map(|item| item.entry.owner())
        .filter(|owner| !matches!(owner.definition, O::Definition(D::SourceDef(_))))
        .collect();
    let stages: Vec<Stage> = std::iter::repeat_n(Stage::Let, lets.len())
        .chain([Stage::Aggregate, Stage::Projection])
        .collect();
    if plan.sources.len() != 1
        || plan.input_uses.len() != 1
        || named.len() != 1
        || blocks.len() != stages.len()
        || blocks
            .iter()
            .zip(&stages)
            .any(|(block, stage)| block.kind != *stage)
        || blocks.iter().any(|block| {
            !matches!(&block.boundary, Boundary::ProjectSQLBoundary(b)
                if b.reason == ProjectSQLBoundaryReason::SourceInput)
        })
    {
        return None;
    }
    let (keys, aggregates) = (&plan.group_keys, &plan.aggregates);
    // Each select item reads, through its projection port, one aggregate result: the keys in
    // their GROUP BY order, then the count.
    let source_of = |input: &Arc<ProjectSQLPlanRef>| {
        plan.stage_ports
            .iter()
            .rfind(|port| Arc::ptr_eq(&port.r#ref, input))
            .map(|port| &port.source)
    };
    if keys.is_empty()
        || keys.len() > 3
        || plan.aggregations.len() != 1
        || aggregates.len() != 1
        || !aggregates[0].arguments.is_empty()
        || !aggregates[0].order_by.is_empty()
        || function_name(ast, &aggregates[0].source).as_deref() != Some("count")
        || plan.aggregate_projections.len() != keys.len() + 1
        || plan
            .aggregate_projections
            .iter()
            .zip(
                keys.iter()
                    .map(|key| &key.result)
                    .chain([&aggregates[0].result]),
            )
            .any(|(projection, result)| {
                !source_of(&projection.input).is_some_and(|s| Arc::ptr_eq(s, result))
            })
    {
        return None;
    }
    let found: Vec<_> = keys
        .iter()
        .map(|key| _mysql_float_key_field(ast, request, plan, &key.input, true))
        .collect();
    let fields: Vec<_> = found.iter().flatten().map(|(_, field)| field).collect();
    let distinct: std::collections::HashSet<_> =
        fields.iter().map(|field| Arc::as_ptr(field)).collect();
    if fields.len() != keys.len() || distinct.len() != fields.len() {
        return None;
    }
    let owner = &named[0];
    let module = &plan.scope.completed.semantic_result.modules[owner.module_position as usize];
    let written = authored_definitions(ast, module)[owner.declaration_position as usize];
    let (naming, named_windows, let_clause) = match ast.node(written) {
        Node::QueryDef(d) => (
            !d.naming_declarations.is_empty(),
            !d.named_windows.is_empty(),
            d.let_clause.is_some(),
        ),
        Node::TableDef(d) => (
            !d.naming_declarations.is_empty(),
            !d.named_windows.is_empty(),
            d.let_clause.is_some(),
        ),
        _ => return None,
    };
    if naming && mysql_float_statement(ast, plan).is_empty()
        || named_windows
        || let_clause
        || plan.aggregate_projections.iter().any(|projection| {
            !ast.inlined_arguments(ast.get(projection.semantic.item).expression)
                .is_empty()
        })
    {
        return None;
    }
    let carriers: Option<Vec<&str>> = fields
        .iter()
        .map(|field| {
            mysql_float_key_carrier(
                &field.field.evidence.resolved_type.name,
                std::str::from_utf8(&field.representation).expect("UTF-8"),
            )
        })
        .collect();
    let cell = Cell::Tuple(vec![Cell::s("group"), Cell::strs(&carriers?)]);
    MYSQL_FLOAT_KEY_CELLS.contains(&cell).then_some(cell)
}

/// py: `_project/project_sql_emission_rows.py:8882`
/// The source port and contract field a GROUP BY key reads, through the stage and input ports
/// that carry it (_mysql_float_field), or, for MC E4B's computed `let` key (P8), those of the
/// one field operand of its narrow operation (mysql_float_statement). None otherwise.
pub fn _mysql_float_key_field(
    ast: &Ast,
    request: &PreparedEmission,
    plan: &ProjectSQLPlan,
    reference: &std::sync::Arc<ProjectSQLPlanRef>,
    computed: bool,
) -> Option<(
    std::sync::Arc<pietto_plan::_project::project_sql_plan::ProjectSQLPort>,
    std::sync::Arc<crate::_project::project_sql_emission_contract::BoundField>,
)> {
    use std::sync::Arc;
    let mut reference = reference.clone();
    for _ in 0..9 {
        if plan
            .source_ports
            .iter()
            .any(|port| Arc::ptr_eq(&port.r#ref, &reference))
        {
            return _mysql_float_field(request, plan, &reference);
        }
        let mut step = None;
        for item in &plan.stage_ports {
            if Arc::ptr_eq(&item.r#ref, &reference) {
                step = Some(item.source.clone());
            }
        }
        for item in &plan.join_ports {
            if Arc::ptr_eq(&item.r#ref, &reference) {
                step = Some(item.source.clone());
            }
        }
        for item in &plan.input_ports {
            if Arc::ptr_eq(&item.r#ref, &reference) {
                step = item.producer_port.clone();
            }
        }
        let step = step?;
        if let Some(expression) = _planned(plan, &step) {
            if !computed || !mysql_float_statement(ast, plan).contains(expression.r#ref()) {
                return None;
            }
            let reads: Vec<_> = left_right_operand(expression)
                .into_iter()
                .filter_map(|r| _planned(plan, r))
                .filter_map(|item| match item {
                    PlanExpr::ProjectSQLReference(read) => Some(read),
                    _ => None,
                })
                .collect();
            let [read] = reads[..] else {
                return None;
            };
            return _mysql_float_key_field(ast, request, plan, &read.port, false);
        }
        reference = step;
    }
    None
}

/// py: `_project/project_sql_emission_rows.py:8921`
/// Whether a MySQL Float GROUP BY key of the statement emits: its carrier is the finite
/// binary64 DOUBLE and the statement is an S07 cell (mysql_float_key_cell).
pub fn mysql_float_key_admitted(
    ast: &Ast,
    request: &PreparedEmission,
    realization: &Realization,
) -> bool {
    request.family == "mysql"
        && float_carrier(realization, Some("mysql"), false)
        && mysql_float_key_cell(ast, request).is_some()
}

/// py: `_project/project_sql_emission_rows.py:8947`
/// `{signature: structure}` of the seven qualified null-safe JOIN ON trees, each signature the
/// Python tuple as a `Cell`.
pub static NULLSAFE_JOIN_STRUCTURES: std::sync::LazyLock<Vec<(Cell, &'static str)>> =
    std::sync::LazyLock::new(|| {
        let side =
            |name: &str, position: i64| Cell::Tuple(vec![Cell::s(name), Cell::Int(position)]);
        let test = |token: &str, position: i64, reversed: bool| {
            let (o, i) = (side("o", position), side("i", position));
            Cell::Tuple(if reversed {
                vec![Cell::s(token), i, o]
            } else {
                vec![Cell::s(token), o, i]
            })
        };
        let node = |token: &str, items: Vec<Cell>| {
            Cell::Tuple(std::iter::once(Cell::s(token)).chain(items).collect())
        };
        let same = test("same_value", 1, false);
        vec![
            (same.clone(), "S1"),
            (test("same_value", 1, true), "S1r"),
            (node("and", vec![same.clone(), test("==", 2, false)]), "S2"),
            (node("and", vec![test("==", 2, false), same.clone()]), "S2r"),
            (
                node("and", vec![same.clone(), test("same_value", 2, false)]),
                "S3",
            ),
            (node("not", vec![same.clone()]), "S4"),
            (node("or", vec![same, test("==", 2, false)]), "S5"),
        ]
    });

/// py: `_project/project_sql_emission_rows.py:8961`
pub const NULLSAFE_JOIN_THIRD: &[(&str, &str)] =
    &[("S2", "k"), ("S2r", "k"), ("S3", "w"), ("S5", "k")];

/// py: `_project/project_sql_emission_rows.py:8962`
pub const _SAFE_INT: &[(&str, &str)] = &[
    ("kind", "int_range"),
    ("min", "-9007199254740993"),
    ("max", "9007199254740993"),
];

/// py: `_project/project_sql_emission_rows.py:8968`
/// family -> carrier -> (contract storage, domain), in the qualification's order.
pub static NULLSAFE_JOIN_CARRIERS: std::sync::LazyLock<
    indexmap::IndexMap<&'static str, indexmap::IndexMap<&'static str, (Dict, Dict)>>,
> = std::sync::LazyLock::new(|| {
    let numbered = |kind: &str, precision: i64, scale: i64| {
        let mut d = dict(&[("kind", kind)]);
        d.insert("precision".to_owned(), int_value(precision));
        d.insert("scale".to_owned(), int_value(scale));
        d
    };
    let text = |encoding: &str, collation: &str| {
        let mut d = dict(&[("kind", "text")]);
        d.insert("max_characters".to_owned(), int_value(64));
        d.extend(dict(&[
            ("encoding", encoding),
            ("collation", collation),
            ("padding", "NO PAD"),
        ]));
        d
    };
    let uuid = dict(&[("kind", "uuid"), ("encoding", "standard_bytes")]);
    let mut varchar = dict(&[("kind", "my_varchar")]);
    varchar.insert("length".to_owned(), int_value(64));
    let family = |int: &str,
                  text: (Dict, Dict),
                  decimal: &str,
                  date: &str,
                  timestamp: &str,
                  uuid_kind: &str,
                  float: &str| {
        indexmap::IndexMap::from([
            ("int", (dict(&[("kind", int)]), dict(_SAFE_INT))),
            ("text", text),
            (
                "decimal",
                (numbered(decimal, 12, 2), numbered("decimal", 12, 2)),
            ),
            ("date", (dict(&[("kind", date)]), dict(&[("kind", "date")]))),
            (
                "timestamp",
                (microseconds(timestamp), dict(&[("kind", "timestamp")])),
            ),
            ("uuid", (dict(&[("kind", uuid_kind)]), uuid.clone())),
            ("float", (dict(&[("kind", float)]), dict(FINITE_FLOAT))),
        ])
    };
    indexmap::IndexMap::from([
        (
            "postgres",
            family(
                "pg_int8",
                (dict(&[("kind", "pg_text")]), text("UTF8", "C")),
                "pg_numeric",
                "pg_date",
                "pg_timestamp",
                "pg_uuid",
                "pg_float8",
            ),
        ),
        (
            "mysql",
            family(
                "my_bigint",
                (varchar, text("utf8mb4", "utf8mb4_0900_bin")),
                "my_decimal",
                "my_date",
                "my_datetime",
                "my_uuid_bytes",
                "my_double",
            ),
        ),
    ])
});

/// py: `_project/project_sql_emission_rows.py:9021`
/// (family, kind, structure, carrier); the structures are NULLSAFE_JOIN_STRUCTURES' names.
pub static NULLSAFE_JOIN_CELLS: std::sync::LazyLock<std::collections::HashSet<Cell>> =
    std::sync::LazyLock::new(|| {
        let structures = ["S1", "S1r", "S2", "S2r", "S3", "S4", "S5"];
        let mut cells = std::collections::HashSet::new();
        for (family, carriers) in NULLSAFE_JOIN_CARRIERS.iter() {
            for kind in ["inner", "left", "right"] {
                for structure in structures {
                    for carrier in carriers.keys() {
                        cells.insert(Cell::strs(&[family, kind, structure, carrier]));
                    }
                }
            }
        }
        cells
    });

/// py: `_project/project_sql_emission_rows.py:9030`
/// The contract representations (`{"domain", "nullable", "storage"}`) of each source's fields
/// in a cell: the Int key, the value, then the structure's third field.
pub fn nullsafe_join_fields(
    family: &str,
    structure: &str,
    carrier: &str,
) -> Vec<pyvalue::json::Value> {
    use pyvalue::json::{Key, Value};
    let carriers = &NULLSAFE_JOIN_CARRIERS[family];
    let object = |d: &Dict| {
        Value::Object(
            d.iter()
                .map(|(k, v)| (Key::Str(pyvalue::PyStr::from(k.as_str())), v.clone()))
                .collect(),
        )
    };
    let representation = |domain: &Dict, nullable: bool, storage: &Dict| {
        Value::Object(vec![
            (Key::Str(pyvalue::PyStr::from("domain")), object(domain)),
            (
                Key::Str(pyvalue::PyStr::from("nullable")),
                Value::Bool(nullable),
            ),
            (Key::Str(pyvalue::PyStr::from("storage")), object(storage)),
        ])
    };
    let (storage, domain) = &carriers[carrier];
    let key = representation(&dict(_SAFE_INT), false, &carriers["int"].0);
    let value = representation(domain, true, storage);
    let third = NULLSAFE_JOIN_THIRD
        .iter()
        .find(|(s, _)| *s == structure)
        .map_or("", |(_, third)| *third);
    let mut fields = vec![key.clone(), value.clone()];
    match third {
        "k" => fields.push(key),
        "w" => fields.push(value),
        _ => {}
    }
    fields
}

/// py: `_project/project_sql_emission_rows.py:9043`
/// The cell (family, kind, structure, carrier) of a JOIN `on` `same_value` statement, with its
/// `same_value` calls (see the Python docstring). None outside NULLSAFE_JOIN_CELLS, and while
/// emission derives as main (AS_MAIN) unless `as_written`.
pub fn nullsafe_join_cell(
    ast: &Ast,
    request: &PreparedEmission,
    as_written: bool,
) -> Option<(Cell, PlanCells)> {
    use std::sync::Arc;
    let plan = request.plan().unwrap_or_else(|error| raise(error));
    let plan = &*plan;
    if AS_MAIN.get() && !as_written {
        return None;
    }
    let kind = _unit_query(plan, true)?.expect("a JOIN frame has a kind");
    let at = |reference: Option<&Arc<ProjectSQLPlanRef>>| _planned(plan, reference?);
    let (join, inputs) = (&plan.joins[0], &plan.join_inputs);
    let producers = [&inputs[0].producer, &inputs[1].producer];
    let is = |a: &Option<Arc<ProjectSQLPlanRef>>, b: &Arc<ProjectSQLPlanRef>| {
        a.as_ref().is_some_and(|a| Arc::ptr_eq(a, b))
    };
    let found: Vec<Option<&Arc<crate::_project::project_sql_emission_contract::BoundSource>>> =
        producers
            .iter()
            .flat_map(|producer| plan.sources.iter().filter(move |p| is(producer, &p.r#ref)))
            .map(|p| {
                let owner = p.source.owner();
                request
                    .sources
                    .iter()
                    .find(|s| Arc::ptr_eq(&s.owner, &owner))
            })
            .collect();
    let sources: Vec<_> = found.iter().flatten().copied().collect();
    let ports: Vec<Vec<&Arc<pietto_plan::_project::project_sql_plan::ProjectSQLPort>>> = producers
        .iter()
        .map(|producer| {
            plan.source_ports
                .iter()
                .filter(|port| is(producer, &port.owner))
                .collect()
        })
        .collect();
    if found.len() != 2
        || sources.len() != 2
        || (&sources[0].namespace, &sources[0].name) == (&sources[1].namespace, &sources[1].name)
        || plan.bindings.definitions.iter().any(|definition| {
            let owner = definition.entry.owner();
            sources.iter().any(|s| Arc::ptr_eq(&s.owner, &owner))
                && !definition
                    .entry
                    .active_properties()
                    .relational
                    .keys
                    .is_empty()
        })
    {
        return None;
    }
    let sides: [(&str, usize); 2] = if kind == "right" {
        [("o", 1), ("i", 0)]
    } else {
        [("o", 0), ("i", 1)]
    };
    let mut seen: std::collections::HashSet<*const ProjectSQLPlanRef> =
        std::collections::HashSet::new();
    let mut calls = PlanCells::new();
    // A Python tuple holding None matches no structure, so None stands for the whole signature.
    fn signature<'p>(
        ast: &Ast,
        plan: &'p ProjectSQLPlan,
        node: Option<&'p PlanExpr>,
        walk: &mut dyn FnMut(&PlanExpr) -> bool,
        read: &mut dyn FnMut(Option<&'p PlanExpr>) -> Option<Cell>,
        calls: &mut PlanCells,
    ) -> Option<Cell> {
        let at = |reference: &std::sync::Arc<ProjectSQLPlanRef>| _planned(plan, reference);
        let node = node?;
        if !walk(node) {
            return None;
        }
        let (token, operands) = match node {
            PlanExpr::ProjectSQLBinary(binary)
                if matches!(ast.get(binary.expression).operator.as_str(), "and" | "or") =>
            {
                let left = signature(ast, plan, at(&binary.left), walk, read, calls)?;
                let right = signature(ast, plan, at(&binary.right), walk, read, calls)?;
                return Some(Cell::Tuple(vec![
                    Cell::s(&ast.get(binary.expression).operator),
                    left,
                    right,
                ]));
            }
            PlanExpr::ProjectSQLUnary(unary) if ast.get(unary.expression).operator == "not" => {
                let operand = signature(ast, plan, at(&unary.operand), walk, read, calls)?;
                return Some(Cell::Tuple(vec![Cell::s("not"), operand]));
            }
            PlanExpr::ProjectSQLComparison(comparison)
                if ast.get(comparison.expression).operator == "==" =>
            {
                ("==", vec![&comparison.left, &comparison.right])
            }
            PlanExpr::ProjectSQLScalarCall(call)
                if call.callee_symbol.namespace
                    == pietto_ir::ir::model::SymbolNamespace::Callable
                    && call.callee_symbol.name == "same_value"
                    && call.arguments.len() == 2 =>
            {
                calls.insert(call.r#ref.clone());
                ("same_value", call.arguments.iter().collect())
            }
            _ => return None,
        };
        let mut items = vec![Cell::s(token)];
        for item in operands {
            items.push(read(at(item))?);
        }
        Some(Cell::Tuple(items))
    }
    let seen_cell = std::cell::RefCell::new(&mut seen);
    let mut walk = |node: &PlanExpr| seen_cell.borrow_mut().insert(Arc::as_ptr(node.r#ref()));
    let mut read = |node: Option<&PlanExpr>| -> Option<Cell> {
        let node = node?;
        if !seen_cell.borrow_mut().insert(Arc::as_ptr(node.r#ref())) {
            return None;
        }
        let found = match node {
            PlanExpr::ProjectSQLMatchReference(reference) => {
                _mysql_float_field(request, plan, &reference.port)
            }
            _ => None,
        };
        let (port, _) = found?;
        sides.iter().find_map(|(side, index)| {
            ports[*index]
                .iter()
                .position(|p| Arc::ptr_eq(p, &port))
                .map(|position| Cell::Tuple(vec![Cell::s(side), Cell::Int(position as i64)]))
        })
    };
    let structure = signature(
        ast,
        plan,
        at(join.on.as_ref()),
        &mut walk,
        &mut read,
        &mut calls,
    )
    .and_then(|signature| {
        NULLSAFE_JOIN_STRUCTURES
            .iter()
            .find(|(key, _)| *key == signature)
            .map(|(_, name)| *name)
    });
    let seen = seen_cell.into_inner().len();
    let selected: Vec<Option<&PlanExpr>> = plan
        .projections
        .iter()
        .map(|item| at(Some(&item.expression)))
        .collect();
    let reads: Vec<_> = selected
        .iter()
        .map(|item| match item {
            Some(PlanExpr::ProjectSQLJoinedReference(reference)) => {
                _mysql_float_field(request, plan, &reference.port)
            }
            _ => None,
        })
        .collect();
    let written: Vec<Vec<pyvalue::json::Value>> = sources
        .iter()
        .map(|source| {
            source
                .fields
                .iter()
                .map(|field| {
                    json_value(std::str::from_utf8(&field.representation).expect("UTF-8"))
                        .expect("a contract representation is JSON")
                })
                .collect()
        })
        .collect();
    let family = request.family.as_str();
    let carrier = NULLSAFE_JOIN_CARRIERS.get(family).and_then(|carriers| {
        carriers.keys().copied().find(|name| {
            written[0].len() > 1
                && py_eq(&written[0][1], &nullsafe_join_fields(family, "S1", name)[1])
        })
    });
    let (Some(structure), Some(carrier)) = (structure, carrier) else {
        return None;
    };
    let expected = nullsafe_join_fields(family, structure, carrier);
    let read_ports: Vec<_> = reads.iter().flatten().map(|(port, _)| port).collect();
    let all_ports: Vec<_> = ports[0].iter().chain(&ports[1]).copied().collect();
    let cell = Cell::strs(&[family, kind, structure, carrier]);
    if plan.expressions.len() != selected.len() + seen
        || reads.iter().any(Option::is_none)
        || read_ports.len() != all_ports.len()
        || read_ports
            .iter()
            .zip(&all_ports)
            .any(|(a, b)| !Arc::ptr_eq(a, b))
        || written.iter().any(|item| {
            item.len() != expected.len() || item.iter().zip(&expected).any(|(a, b)| !py_eq(a, b))
        })
        || !NULLSAFE_JOIN_CELLS.contains(&cell)
        || !_unit_written(ast, plan, false)
    {
        return None;
    }
    Some((cell, calls))
}

/// py: `_project/project_sql_emission_rows.py:9166`
/// The JOIN `on` `same_value` calls emission admits (nullsafe_join_cell); empty outside every
/// cell and while emission derives as main.
pub fn nullsafe_join_calls(ast: &Ast, request: &PreparedEmission) -> PlanCells {
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) = crate::_project::forge_hooks::hook::<
        fn(&Ast, &PreparedEmission) -> PlanCells,
    >("rows.nullsafe_join_calls")
    {
        return replaced(ast, request);
    }
    nullsafe_join_cell(ast, request, false)
        .map(|(_, calls)| calls)
        .unwrap_or_default()
}

/// py: `_project/project_sql_emission_rows.py:9173`
/// Original comparison-domain law over already resolved physical inputs; a MySQL Float `==`
/// or `!=` whose operands both read rows opens only in a qualified cell (`float_cell`).
pub fn resolved_comparison_realization(
    family: &str,
    tag: &str,
    nullable: &crate::py::BoolOrStr,
    left: &Realization,
    right: &Realization,
    operator: Option<&str>,
    rows_both_sides: bool,
    float_cell: Option<&Cell>,
) -> Resolved {
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) = crate::_project::forge_hooks::hook::<
        fn(
            &str,
            &str,
            &crate::py::BoolOrStr,
            &Realization,
            &Realization,
            Option<&str>,
            bool,
            Option<&Cell>,
        ) -> Resolved,
    >("rows.resolved_comparison_realization")
    {
        return replaced(
            family,
            tag,
            nullable,
            left,
            right,
            operator,
            rows_both_sides,
            float_cell,
        );
    }
    const PAIR: Problem = ("PIE-B1003", "comparison_types_not_admitted");
    if tag != "Bool" {
        return Err(("PIE-B1002", "internal_comparison_result_not_bool"));
    }
    if left.tag != right.tag {
        // The target compares a Date as the midnight that begins it.
        return if civil_pair(family, left, right) {
            Ok(_bool(family, nullable))
        } else {
            Err(PAIR)
        };
    }
    if matches!(operator, Some("==" | "!=" | "<" | ">" | "<=" | ">="))
        && left.tag == "Bool"
        && extended_expressions(family)
        && bool_carrier(family, left)
        && bool_carrier(family, right)
    {
        return Ok(_bool(family, nullable));
    }
    let same_carrier =
        dict_eq(&left.storage, &right.storage) && dict_eq(&left.domain, &right.domain);
    if left.tag == "Bytes" {
        return if matches!(operator, Some("==" | "!="))
            && [left, right]
                .iter()
                .all(|v| document_or_bytes_carrier(family, "Bytes", &v.storage, &v.domain))
        {
            Ok(_bool(family, nullable))
        } else {
            Err(PAIR)
        };
    }
    if left.tag == "UUID" {
        // A UUID orders by its 16 bytes as unsigned big-endian values.
        return if same_carrier {
            Ok(_bool(family, nullable))
        } else {
            Err(PAIR)
        };
    }
    if !COMPARABLE.contains(&left.tag.as_str())
        || TEMPORAL.contains(&left.tag.as_str()) && !same_carrier
    {
        return Err(PAIR);
    }
    let qualified = || {
        float_cell.is_some_and(|cell| {
            MYSQL_FLOAT_ROW_CELLS.contains(cell) || NULLSAFE_JOIN_CELLS.contains(cell)
        }) && float_carrier(left, Some(family), false)
            && float_carrier(right, Some(family), false)
    };
    if left.tag == "Float"
        && (!float_carrier(left, Some(family), true)
            || !float_carrier(right, Some(family), true)
            || family == "mysql"
                && matches!(operator, Some("==" | "!="))
                && rows_both_sides
                && !qualified())
    {
        return Err(PAIR);
    }
    if left.tag == "Text" && !opts_eq(&_text_domain(left), &_text_domain(right)) {
        return Err(("PIE-B1005", "text_collation_conflict"));
    }
    if left.tag == "Decimal"
        && (!opts_eq(&_decimal_domain(left), &_decimal_domain(right))
            || _decimal_domain(left).contains(&None)
            || !dict_eq(&left.storage, &right.storage))
    {
        return Err(("PIE-B1005", "decimal_comparison_parameters_conflict"));
    }
    Ok(_bool(family, nullable))
}

/// Two values that are each a `Date` or a `Timestamp` in the one carrier of its type on `family`,
/// which no typed NULL has.
pub(super) fn civil_pair(family: &str, left: &Realization, right: &Realization) -> bool {
    use pietto_plan::_project::project_sql_emission_parameters::PyValue;
    extended_expressions(family)
        && [left, right].iter().all(|value| {
            TEMPORAL.contains(&value.tag.as_str())
                && parameter_realization(family, &value.tag, false, false, &PyValue::None, None)
                    .is_ok_and(|own| {
                        dict_eq(&own.storage, &value.storage) && dict_eq(&own.domain, &value.domain)
                    })
        })
}

/// py: `_project/project_sql_emission_rows.py:9236`
pub fn resolved_like_realization(
    family: &str,
    tag: &str,
    nullable: &crate::py::BoolOrStr,
    left: &Realization,
    right: &Realization,
) -> Resolved {
    if tag != "Bool"
        || left.tag != "Text"
        || right.tag != "Text"
        || !opts_eq(&_text_domain(left), &_text_domain(right))
    {
        return Err(("PIE-B1003", "like_collation_not_admitted"));
    }
    Ok(_bool(family, nullable))
}

/// py: `_project/project_sql_emission_rows.py:9247`
/// The comparison-domain law applied to each ordered BETWEEN operand.
pub fn resolved_between_realization(
    family: &str,
    tag: &str,
    nullable: &crate::py::BoolOrStr,
    values: &[std::sync::Arc<Realization>],
) -> Resolved {
    let [first, lower, upper] = values else {
        return Err(("PIE-B1008", "internal_between_operand_arity"));
    };
    if !COMPARABLE.contains(&first.tag.as_str()) && !matches!(first.tag.as_str(), "UUID" | "Bool")
        || [lower, upper]
            .iter()
            .any(|value| value.tag != first.tag && !civil_pair(family, first, value))
    {
        return Err(("PIE-B1003", "between_types_not_admitted"));
    }
    if _typed_null(first) {
        return Err(("PIE-B1003", "comparison_types_not_admitted"));
    }
    if _typed_null(lower) && _typed_null(upper)
        || !extended_expressions(family) && (_typed_null(lower) || _typed_null(upper))
        || first.tag == "Bool"
            && (tag != "Bool"
                || values
                    .iter()
                    .any(|v| !_typed_null(v) && !bool_carrier(family, v)))
    {
        return Err(("PIE-B1003", "between_types_not_admitted"));
    }
    for (bound, operator) in [(lower, ">="), (upper, "<=")] {
        // The other inequality still checks the value's carrier when
        // one typed bound is NULL. SQL BETWEEN keeps three-valued logic.
        if !_typed_null(bound) {
            resolved_comparison_realization(
                family,
                tag,
                nullable,
                first,
                bound,
                Some(operator),
                false,
                None,
            )?;
        }
    }
    Ok(_bool(family, nullable))
}

/// py: `_project/project_sql_emission_rows.py:9268`
/// `expression` is a scalar call or an aggregate argument call.
pub fn _scalar_call(
    ast: &Ast,
    request: &PreparedEmission,
    columns: &RowScope,
    expression: &PlanExpr,
    tag: &str,
    nullable: &crate::py::BoolOrStr,
    uses: &mut Uses,
    reference_type: ReferenceNode,
) -> Result<RowValue, Problem> {
    let _frame = crate::frames::enter("_scalar_call");
    let (symbol, arguments) = match expression {
        PlanExpr::ProjectSQLScalarCall(call) => (&call.callee_symbol, &call.arguments),
        PlanExpr::ProjectSQLAggregateArgumentCall(call) => (&call.callee_symbol, &call.arguments),
        _ => unreachable!("a scalar call"),
    };
    let refs: Vec<_> = arguments.iter().collect();
    let mut values = _operands(ast, request, columns, &refs, uses, reference_type)?;
    let family = request.family.as_str();
    if symbol.name == "same_value" {
        values = civil_operands(ast, family, values);
    }
    let plan = request.plan().unwrap_or_else(|error| raise(error));
    let realized: Vec<_> = crate::frames::genexpr(|| {
        values
            .iter()
            .map(|value| realization_of(ast, value, family))
            .collect()
    });
    let rows_both_sides = crate::frames::genexpr(|| values.iter().all(_reads_row));
    let statics: Vec<StaticValue> = crate::frames::genexpr(|| {
        values
            .iter()
            .map(|value| _static_literal_value(ast, value))
            .collect()
    });
    let float_cell = (family == "mysql" && rows_both_sides && symbol.name == "same_value")
        .then(|| mysql_float_cell(ast, request, expression))
        .flatten();
    let checked = resolved_scalar_call_realization(
        family,
        symbol,
        tag,
        nullable,
        &realized,
        Some(&statics),
        rows_both_sides,
        float_cell.as_ref(),
        repeatable_scalar_operands(ast, &values)
            || symbol.name == "round" && mysql_quotient_operands(ast, &values, 0),
        family == "mysql" && mysql_checked_cell(ast, &plan, expression, &values),
    )?;
    Ok(operation(expression, "scalar_call", values, checked))
}

/// py: `_project/project_sql_emission_rows.py:9304`
pub fn _conditional(
    ast: &Ast,
    request: &PreparedEmission,
    columns: &RowScope,
    expression: &PlanExpr,
    conditional: &pietto_plan::_project::project_sql_plan_expressions::ProjectSQLConditional,
    tag: &str,
    nullable: &crate::py::BoolOrStr,
    uses: &mut Uses,
    reference_type: ReferenceNode,
) -> Result<RowValue, Problem> {
    let _frame = crate::frames::enter("_conditional");
    let refs = [
        &conditional.condition,
        &conditional.when_true,
        &conditional.when_false,
    ];
    let mut values = _operands(ast, request, columns, &refs, uses, reference_type)?;
    values.swap(0, 1);
    let family = request.family.as_str();
    let realized: Vec<_> = crate::frames::genexpr(|| {
        values
            .iter()
            .map(|value| realization_of(ast, value, family))
            .collect()
    });
    let checked = resolved_conditional_realization(family, tag, nullable, &realized)?;
    Ok(operation(expression, "conditional", values, checked))
}

/// py: `_project/project_sql_emission_rows.py:9326`
/// `values` are (when_true, condition, when_false), the rendered order.
pub fn resolved_conditional_realization(
    family: &str,
    tag: &str,
    nullable: &crate::py::BoolOrStr,
    values: &[std::sync::Arc<Realization>],
) -> Resolved {
    const REFUSED: Problem = ("PIE-B1003", "conditional_not_admitted");
    let [when_true, condition, when_false] = values else {
        return Err(("PIE-B1008", "internal_conditional_operand_arity"));
    };
    let branches = [when_true.clone(), when_false.clone()];
    let carrier = _concrete_values(&branches);
    let Some(carrier) = carrier.filter(|carrier| {
        condition.tag == "Bool" && kind_is(&condition.domain, "bool01") && carrier.tag == tag
    }) else {
        return Err(REFUSED);
    };
    match tag {
        "Text" => return _text_carrier_result(family, &branches, nullable, None).ok_or(REFUSED),
        "Int" => return _int_carrier_result(family, &branches, nullable, false).ok_or(REFUSED),
        "Bool" => return _bool_carrier_result(family, &branches, nullable, false).ok_or(REFUSED),
        "Decimal" | "Float" | "Timestamp" | "UUID" => {}
        "Date" if extended_expressions(family) => {}
        _ => return Err(REFUSED),
    }
    if branches.iter().any(|branch| {
        branch.tag != carrier.tag
            || !_typed_null(branch)
                && (!dict_eq(&branch.storage, &carrier.storage)
                    || !dict_eq(&branch.domain, &carrier.domain))
    }) {
        return Err(REFUSED);
    }
    Ok(realized(
        tag,
        carrier.storage.clone(),
        nullable,
        carrier.domain.clone(),
    ))
}

/// py: `_project/project_sql_emission_rows.py:9371`
pub fn _membership(
    ast: &Ast,
    request: &PreparedEmission,
    columns: &RowScope,
    expression: &PlanExpr,
    membership: &pietto_plan::_project::project_sql_plan_expressions::ProjectSQLMembership,
    tag: &str,
    nullable: &crate::py::BoolOrStr,
    uses: &mut Uses,
    reference_type: ReferenceNode,
) -> Result<RowValue, Problem> {
    let _frame = crate::frames::enter("_membership");
    let refs: Vec<_> = std::iter::once(&membership.value)
        .chain(&membership.options)
        .collect();
    let values = _operands(ast, request, columns, &refs, uses, reference_type)?;
    let family = request.family.as_str();
    let values = civil_operands(ast, family, values);
    let realized: Vec<_> = crate::frames::genexpr(|| {
        values
            .iter()
            .map(|value| realization_of(ast, value, family))
            .collect()
    });
    let row_option_pair =
        _reads_row(&values[0]) && crate::frames::genexpr(|| values[1..].iter().any(_reads_row));
    let checked =
        resolved_membership_realization(family, tag, nullable, &realized, row_option_pair)?;
    Ok(operation(expression, "membership", values, checked))
}

/// py: `_project/project_sql_emission_rows.py:9397`
/// `v [NOT] IN` one whole producer's one column, under the literal-list carrier rule; never
/// folded into options, SEMI/ANTI or COALESCE.
pub fn _relation_membership(
    ast: &Ast,
    request: &PreparedEmission,
    columns: &RowScope,
    expression: &PlanExpr,
    membership: &pietto_plan::_project::project_sql_plan_expressions::ProjectSQLRelationMembership,
    tag: &str,
    nullable: &crate::py::BoolOrStr,
    uses: &mut Uses,
    reference_type: ReferenceNode,
) -> Result<RowValue, Problem> {
    let Some(target) = scoped_target(columns, &membership.r#use) else {
        return Err(("PIE-B1001", "internal_expression_block_use_outside_scope"));
    };
    let column = if target.r#use.edge.column == Some(0) {
        block_read_column(target)
    } else {
        None
    };
    let Some((_, column)) = column else {
        return Err(("PIE-B1003", "membership_relation_width_mismatch"));
    };
    let value = build_row_value(
        ast,
        request,
        columns,
        &membership.value,
        uses,
        reference_type,
        &PlanCells::new(),
    )?;
    let family = request.family.as_str();
    let left = realization_of(ast, &value, family);
    if left.tag != column.tag {
        return Err(("PIE-B1003", "membership_types_not_admitted"));
    }
    if tag != "Bool" || *nullable != crate::py::BoolOrStr::Bool(true) {
        return Err((
            "PIE-B1002",
            "internal_relation_membership_result_not_nullable_bool",
        ));
    }
    let checked = resolved_membership_realization(family, tag, nullable, &[left, column], false)?;
    let kind = if ast.get(membership.expression).negated {
        "not_in"
    } else {
        "in"
    };
    Ok(RowValue::SQLBlockRead(std::sync::Arc::new(SQLBlockRead {
        original: expression.clone().into(),
        target: target.clone(),
        realization: checked,
        kind: kind.to_owned(),
        column: Some(0),
        operands: vec![value],
        predicate: None,
    })))
}

/// py: `_project/project_sql_emission_rows.py:9428`
/// R01 (D77.28, PL.13): the plan's Float `in` and `not in` reads of a let with capture lines
/// outside a SELECT item, which MySQL emission refuses (see the Python docstring).
pub fn mysql_float_memberships(plan: &ProjectSQLPlan) -> Vec<&PlanExpr> {
    #[cfg(test)]
    if crate::_project::seam::NO_FLOAT_MEMBERSHIPS.get() {
        return Vec::new();
    }
    let inline: std::collections::HashSet<*const ProjectSQLPlanRef> = plan
        .captures
        .iter()
        .map(|capture| std::sync::Arc::as_ptr(&capture.inner))
        .collect();
    let producers: std::collections::HashMap<
        *const ProjectSQLPlanRef,
        &std::sync::Arc<ProjectSQLPlanRef>,
    > = plan
        .expression_block_uses
        .iter()
        .map(|item| (std::sync::Arc::as_ptr(&item.r#ref), &item.producer))
        .collect();
    plan.expressions
        .iter()
        .filter(|expression| match expression {
            PlanExpr::ProjectSQLRelationMembership(membership) => {
                producers
                    .get(&std::sync::Arc::as_ptr(&membership.r#use))
                    .is_some_and(|producer| inline.contains(&std::sync::Arc::as_ptr(producer)))
                    && membership.site.role() != Role::Select
                    && plan.expressions[membership.value.position as usize]
                        .value_type()
                        .resolved_type
                        .name
                        == "Float"
            }
            _ => false,
        })
        .collect()
}

/// py: `_project/project_sql_emission_rows.py:9452`
/// `row_option_pair`: the value and a literal-list option both read rows (a relation read
/// passes false).
pub fn resolved_membership_realization(
    family: &str,
    tag: &str,
    nullable: &crate::py::BoolOrStr,
    values: &[std::sync::Arc<Realization>],
    row_option_pair: bool,
) -> Resolved {
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) = crate::_project::forge_hooks::hook::<
        fn(&str, &str, &crate::py::BoolOrStr, &[std::sync::Arc<Realization>], bool) -> Resolved,
    >("rows.resolved_membership_realization")
    {
        return replaced(family, tag, nullable, values, row_option_pair);
    }
    const PAIR: Problem = ("PIE-B1003", "membership_types_not_admitted");
    if values.is_empty() || tag != "Bool" {
        return Err(("PIE-B1003", "membership_not_admitted"));
    }
    let first = _concrete_values(values);
    if first.is_none() && values.iter().all(|value| _typed_null(value)) {
        return Err(("PIE-B1004", "membership_null_type_missing"));
    }
    // Operands of two carriers, such as the Decimal and Int a check accepts,
    // are a pair emission does not admit, as for `amount == 1`.
    let Some(first) = first.filter(|first| {
        MEMBERSHIP_TYPES.contains(&first.tag.as_str())
            || first.tag == "Date" && extended_expressions(family)
    }) else {
        return Err(PAIR);
    };
    if values.len() == 1 {
        // The empty list is a target-independent Boolean constant, even for NULL lhs.
        if !matches!(nullable, crate::py::BoolOrStr::Bool(false)) {
            return Err(("PIE-B1002", "internal_empty_membership_not_non_null_bool"));
        }
        return Ok(_bool(family, &crate::py::BoolOrStr::Bool(false)));
    }
    if values[1..]
        .iter()
        .any(|option| !_membership_carrier_matches(&first, option))
    {
        return Err(PAIR);
    }
    if family == "mysql" && first.tag == "Float" && row_option_pair {
        return Err(PAIR);
    }
    Ok(_bool(family, nullable))
}

/// py: `_project/project_sql_emission_rows.py:9485`
pub fn _cast(
    ast: &Ast,
    request: &PreparedEmission,
    columns: &RowScope,
    expression: &PlanExpr,
    cast: &pietto_plan::_project::project_sql_plan_expressions::ProjectSQLCast,
    tag: &str,
    nullable: &crate::py::BoolOrStr,
    uses: &mut Uses,
    reference_type: ReferenceNode,
) -> Result<RowValue, Problem> {
    let value = build_row_value(
        ast,
        request,
        columns,
        &cast.value,
        uses,
        reference_type,
        &PlanCells::new(),
    )?;
    let family = request.family.as_str();
    let checked =
        resolved_cast_realization(family, tag, nullable, &realization_of(ast, &value, family))?;
    Ok(operation(expression, "cast", vec![value], checked))
}

/// py: `_project/project_sql_emission_rows.py:9500`
pub fn resolved_cast_realization(
    family: &str,
    tag: &str,
    nullable: &crate::py::BoolOrStr,
    value: &Realization,
) -> Resolved {
    const REFUSED: Problem = ("PIE-B1003", "cast_not_admitted");
    if value.tag != "Int" || proven_int_bounds(value).is_none() {
        return Err(REFUSED);
    }
    if tag == "Text" {
        if !extended_expressions(family) {
            return Err(REFUSED);
        }
        // A signed 64-bit value has at most 20 characters.
        let (storage, encoding, collation) = if family == "postgres" {
            (dict(&[("kind", "pg_text")]), "UTF8", "C")
        } else {
            let mut storage = dict(&[("kind", "my_varchar")]);
            storage.insert("length".to_owned(), int_value(20));
            (storage, "utf8mb4", "utf8mb4_0900_bin")
        };
        let mut domain = dict(&[("kind", "text")]);
        domain.insert("max_characters".to_owned(), int_value(20));
        domain.extend(dict(&[
            ("encoding", encoding),
            ("collation", collation),
            ("padding", "NO PAD"),
        ]));
        return Ok(realized("Text", storage, nullable, domain));
    }
    if tag != "Float" {
        return Err(REFUSED);
    }
    let kind = if family == "postgres" {
        "pg_float8"
    } else {
        "my_double"
    };
    Ok(realized(
        "Float",
        dict(&[("kind", kind)]),
        nullable,
        dict(FINITE_FLOAT),
    ))
}

/// py: `_project/project_sql_emission_rows.py:9531`
/// A literal or carried literal-only LET, never an inferred value range.
pub fn _static_literal_value(ast: &Ast, value: &RowValue) -> StaticValue {
    let _frame = crate::frames::enter("_static_literal_value");
    use pietto_plan::_project::project_sql_emission_parameters::{
        ValueNode, result_value, tag_of, value_nodes,
    };
    let candidate = match value {
        RowValue::SQLStageReference(r) => r.column.literal.as_ref()?.value.clone(),
        // `parameters.value_nodes` raises ValueError for any other node.
        other => {
            crate::frames::peak(&["value_nodes"]);
            constant_of(other)?
        }
    };
    crate::frames::peak(&["value_nodes"]);
    let nodes = value_nodes(&candidate);
    let leaf = nodes.last()?;
    if !matches!(leaf, ValueNode::SQLLiteral(_) | ValueNode::SQLParameter(_)) {
        return None;
    }
    let tag = tag_of(ast, leaf.original())?.to_owned();
    crate::frames::peak(&["result_value", "value_nodes"]);
    let result = match result_value(ast, &candidate) {
        Ok(result) => result,
        Err(raised) => return caught(raised),
    };
    Some((tag, result))
}

/// MySQL Float rounding repeats its operand. Limit it to a leaf or one
/// sign over a finite inline Float. Rounding also takes what
/// `mysql_quotient_operands` admits.
pub(super) fn repeatable_scalar_operands(ast: &Ast, values: &[RowValue]) -> bool {
    use pietto_plan::py::{SQLAnchorOrSQLUnary, SQLLiteralOrSQLParameter};
    if let [value @ RowValue::SQLUnary(unary)] = values {
        return matches!(unary.original.operator(ast), Some("+" | "-"))
            && matches!(&unary.operand, SQLAnchorOrSQLUnary::SQLAnchor(anchor)
                if matches!(anchor.operand, SQLLiteralOrSQLParameter::SQLLiteral(_)))
            && _float_literal_value(ast, value).is_some();
    }
    values
        .iter()
        .all(|v| matches!(v, RowValue::SQLStageReference(_) | RowValue::SQLAnchor(_)))
}

/// Whether MySQL's `lpad` writes this operand again at each use: a column or a constant. It
/// computes any other once, as a column of a derived table.
pub(super) fn repeated_in_place(value: &RowValue) -> bool {
    !matches!(
        value,
        RowValue::SQLParameterRead(_)
            | RowValue::SQLOperation(_)
            | RowValue::SQLBlockRead(_)
            | RowValue::SQLListOperation(_)
    )
}

/// Whether MySQL reads this value from a subquery: a read of another relation, or a `lpad` that
/// computes its text or width in a derived table.
pub(super) fn mysql_subquery(value: &RowValue) -> bool {
    match value {
        RowValue::SQLBlockRead(_) => true,
        RowValue::SQLOperation(operation) => {
            operation.kind == "scalar_call"
                && operation.original.callee_name() == Some("lpad")
                && !(operation.operands.iter().take(2)).all(repeated_in_place)
        }
        _ => false,
    }
}

/// Whether a MySQL `lpad` can pass `max_allowed_packet`, past which MySQL's LPAD() gives NULL:
/// unless its width is at most 256, whose text any packet holds.
pub fn mysql_guarded_pad(ast: &Ast, family: &str, operation: &SQLOperation) -> bool {
    use pietto_observe::_project::project_sql_emission_portable_schema::MYSQL_PACKET_FLOOR_CHARACTERS;
    family == "mysql"
        && operation.kind == "scalar_call"
        && operation.original.callee_name() == Some("lpad")
        && !(operation.operands.get(1))
            .and_then(|width| proven_int_bounds(&realization_of(ast, width, family)))
            .is_some_and(|(_, high)| i128::from(high) <= MYSQL_PACKET_FLOOR_CHARACTERS as i128)
}

/// One operand's `_static_literal_value`: `(tag, value)` of a literal or a carried
/// literal-only LET, or None.
pub type StaticValue = Option<(
    String,
    pietto_plan::_project::project_sql_emission_parameters::PyValue,
)>;

/// `type(x) is int` for a static value, within i128 (wider reads as out of every range).
fn static_int(value: &StaticValue, tag: &str) -> Option<Option<i128>> {
    use pietto_plan::_project::project_sql_emission_parameters::PyValue;
    match value {
        Some((t, PyValue::Int(n))) if t == tag => Some(n.decimal_unlimited().parse().ok()),
        _ => None,
    }
}

/// `type(x) is str` for a static value of `tag`.
fn static_str<'a>(value: &'a StaticValue, tag: &str) -> Option<&'a pyvalue::PyStr> {
    use pietto_plan::_project::project_sql_emission_parameters::PyValue;
    match value {
        Some((t, PyValue::Str(s))) if t == tag => Some(s),
        _ => None,
    }
}

/// Letters, each with its pair, whose pair is one byte longer in UTF-8. MySQL's LOWER and UPPER
/// write each pair over the text that they read, so such a letter ends the text, unless pairs that
/// are shorter came before it. These are all of them under `utf8mb4_0900_bin`, which every project
/// Text has.
const MYSQL_LONGER_LOWER: &[(char, char)] = &[('Ⱥ', 'ⱥ'), ('Ⱦ', 'ⱦ')];
const MYSQL_LONGER_UPPER: &[(char, char)] = &[
    ('ȿ', 'Ȿ'),
    ('ɀ', 'Ɀ'),
    ('ɐ', 'Ɐ'),
    ('ɑ', 'Ɑ'),
    ('ɒ', 'Ɒ'),
    ('ɜ', 'Ɜ'),
    ('ɡ', 'Ɡ'),
    ('ɥ', 'Ɥ'),
    ('ɦ', 'Ɦ'),
    ('ɪ', 'Ɪ'),
    ('ɫ', 'Ɫ'),
    ('ɬ', 'Ɬ'),
    ('ɱ', 'Ɱ'),
    ('ɽ', 'Ɽ'),
    ('ʇ', 'Ʇ'),
    ('ʝ', 'Ʝ'),
    ('ʞ', 'Ʞ'),
];

/// What a MySQL `lower` or `upper` needs to return the whole text and to leave its operand as it is.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum MysqlCase {
    Bare,
    /// A copy of the operand. The function writes over the text that it reads, and the reads of
    /// a column that MySQL merged into its reader share one text, so `UPPER(y) = y` was true for
    /// every `y`.
    Copied,
    /// Its longer letters replaced by their pairs, which makes a copy too.
    Replaced,
}

pub(super) fn mysql_longer_letters(name: &str) -> &'static [(char, char)] {
    if name == "lower" {
        MYSQL_LONGER_LOWER
    } else {
        MYSQL_LONGER_UPPER
    }
}

/// What the MySQL function `name`, `lower` or `upper`, needs for `value`.
pub(super) fn mysql_case(ast: &Ast, name: &str, value: &RowValue) -> MysqlCase {
    if matches!(value, RowValue::SQLNull(_)) || realization_of(ast, value, "mysql").tag != "Text" {
        return MysqlCase::Bare;
    }
    if let Some(text) = static_str(&_static_literal_value(ast, value), "Text") {
        let held = |text: &str| {
            let mut letters = mysql_longer_letters(name).iter();
            letters.any(|(letter, _)| text.contains(*letter))
        };
        return if text.as_str().is_none_or(held) {
            MysqlCase::Replaced
        } else if matches!(value, RowValue::SQLStageReference(_)) {
            MysqlCase::Copied
        } else {
            MysqlCase::Bare
        };
    }
    let RowValue::SQLOperation(operation) = value else {
        return MysqlCase::Replaced;
    };
    match (&*operation.kind, operation.original.callee_name()) {
        // Its value is whole and holds no letter that it changes.
        ("scalar_call", Some(callee)) if callee == name => MysqlCase::Bare,
        (
            "scalar_call",
            Some("trim" | "substr" | "nullif" | "concat" | "coalesce" | "replace" | "lpad"),
        )
        | ("conditional", _) => {
            let parts = operation.operands.iter();
            let needs = parts.map(|part| mysql_case(ast, name, part));
            needs.max().unwrap_or(MysqlCase::Replaced)
        }
        _ => MysqlCase::Replaced,
    }
}

// Fixed formats use only numeric calendar parts. Keep the static unit as a
// rendered operand even under binding and evaluate the temporal operand once.
pub(super) fn mysql_truncation_format(value: &StaticValue) -> Option<(&'static str, &'static str)> {
    match static_str(value, "Text")?.as_str()? {
        "year" => Some(("year", "%Y-01-01")),
        "month" => Some(("month", "%Y-%m-01")),
        "day" => Some(("day", "%Y-%m-%d")),
        "hour" => Some(("hour", "%Y-%m-%d %H:00:00")),
        "minute" => Some(("minute", "%Y-%m-%d %H:%i:00")),
        _ => None,
    }
}

/// An int dict value of any width.
fn wide_value(value: i128) -> pyvalue::json::Value {
    pyvalue::json::Value::Int(pyvalue::PyInt::from(value))
}

/// The longest text that a PostgreSQL database of UTF8 text pads to.
pub const POSTGRES_PAD_CHARACTERS: i64 = 268_435_454;

/// Whether a PostgreSQL `lpad` writes its width behind a guard: its proven range leaves int4.
pub fn postgres_guarded_pad(width: &Realization) -> bool {
    proven_int_bounds(width).is_none_or(|(low, high)| !int4_bounds(&[low, high]))
}

/// `-(1 << 31) <= bound <= (1 << 31) - 1` for every bound.
fn int4_bounds(bounds: &[i64]) -> bool {
    bounds.iter().all(|bound| i32::try_from(*bound).is_ok())
}

/// py: `_project/project_sql_emission_rows.py:9556`
/// Admit only a canonical builtin identity with its proved physical result. `static_values`
/// None is one None per operand; Python's defaults are `rows_both_sides=True`,
/// `float_cell=None`, `mysql_checked=False`.
pub fn resolved_scalar_call_realization(
    family: &str,
    symbol: &pietto_ir::ir::model::SymbolId,
    tag: &str,
    nullable: &crate::py::BoolOrStr,
    values: &[std::sync::Arc<Realization>],
    static_values: Option<&[StaticValue]>,
    rows_both_sides: bool,
    float_cell: Option<&Cell>,
    leaf_operands: bool,
    mysql_checked: bool,
) -> Resolved {
    let _frame = crate::frames::enter("resolved_scalar_call_realization");
    use pietto_ir::ir::model::SymbolNamespace;
    const SIGNATURE: Problem = ("PIE-B1003", "call_signature_not_admitted");
    let postgres = family == "postgres";
    let callable = symbol.namespace == SymbolNamespace::Callable;
    let name = symbol.name.as_str();
    // Recovery only qualifies expressions available under the earlier
    // MySQL profile. SQL generation and its diagnostic retry are independent.
    if !extended_expressions(family)
        && matches!(
            name,
            "now" | "round" | "date_trunc" | "lpad" | "add_months" | "concat" | "matches"
        )
    {
        return Err(SIGNATURE);
    }
    if callable && name == "now" {
        // The statement's start as a UTC microsecond civil Timestamp.
        if !matches!(family, "postgres" | "mysql")
            || !values.is_empty()
            || tag != "Timestamp"
            || truthy(nullable)
        {
            return Err(SIGNATURE);
        }
        let kind = if postgres {
            "pg_timestamp"
        } else {
            "my_datetime"
        };
        return Ok(realized(
            "Timestamp",
            microseconds(kind),
            &crate::py::BoolOrStr::Bool(false),
            dict(&[("kind", "timestamp")]),
        ));
    }
    if !callable || values.is_empty() {
        return Err(SIGNATURE);
    }
    let value = &values[0];
    let nones = vec![None; values.len()];
    let static_values = static_values.unwrap_or(&nones);
    let same = |r: &Realization| realized(tag, r.storage.clone(), nullable, r.domain.clone());
    let max_characters = |r: &Realization| get(&r.domain, "max_characters").and_then(int_wide);
    if name == "round" {
        if !matches!(family, "postgres" | "mysql") || value.tag != tag {
            return Err(SIGNATURE);
        }
        if tag == "Float" && values.len() == 1 {
            if !postgres && !leaf_operands {
                return Err(SIGNATURE);
            }
            let kind = if postgres { "pg_float8" } else { "my_double" };
            if dict_eq(&value.storage, &dict(&[("kind", kind)]))
                && dict_eq(&value.domain, &dict(FINITE_FLOAT))
            {
                return Ok(same(value));
            }
            return Err(if postgres {
                ("PIE-B1004", "float_field_storage_missing")
            } else {
                SIGNATURE
            });
        }
        if tag != "Decimal" || !(1..=2).contains(&values.len()) {
            return Err(SIGNATURE);
        }
        let Some((precision, scale)) = _decimal_parameters(family, value) else {
            return Err(if postgres {
                ("PIE-B1004", "decimal_field_storage_missing")
            } else {
                SIGNATURE
            });
        };
        let mut result_digits = 0i64;
        if values.len() == 2 {
            if !postgres && !kind_is(&values[1].storage, "my_signed_int") {
                return Err(SIGNATURE);
            }
            let scale_literal = static_values.get(1).and_then(|v| static_int(v, "Int"));
            match scale_literal {
                Some(Some(digits)) if values[1].tag == "Int" && (-30..=30).contains(&digits) => {
                    result_digits = digits as i64;
                }
                _ => return Err(("PIE-B1003", "round_digits_not_admitted")),
            }
        }
        let result_scale = scale.min(result_digits.max(0));
        let result_precision = if result_digits >= scale {
            precision
        } else {
            precision - scale + 1 + result_scale
        };
        if !decimal_fits_target(family, result_precision, result_scale) {
            return Err(("PIE-B1002", "round_result_out_of_range"));
        }
        let numbered = |kind: &str| {
            let mut d = dict(&[("kind", kind)]);
            d.insert("precision".to_owned(), int_value(result_precision));
            d.insert("scale".to_owned(), int_value(result_scale));
            d
        };
        return Ok(realized(
            "Decimal",
            numbered(if postgres { "pg_numeric" } else { "my_decimal" }),
            nullable,
            numbered("decimal"),
        ));
    }
    if name == "date_trunc" {
        if !matches!(family, "postgres" | "mysql") || values.len() != 2 || values[0].tag != "Text" {
            return Err(SIGNATURE);
        }
        let temporal = &values[1];
        if !postgres
            && !((tag == "Date" && kind_is(&temporal.storage, "my_date"))
                || (tag == "Timestamp" && kind_is(&temporal.storage, "my_datetime")))
        {
            return Err(SIGNATURE);
        }
        let units: &[&str] = if tag == "Date" {
            &["year", "month", "day"]
        } else {
            &["year", "month", "day", "hour", "minute"]
        };
        let unit = static_values.first().and_then(|v| static_str(v, "Text"));
        if !unit.is_some_and(|unit| unit.as_str().is_some_and(|u| units.contains(&u))) {
            return Err(("PIE-B1003", "date_trunc_unit_not_admitted"));
        }
        let (date, timestamp) = if postgres {
            ("pg_date", "pg_timestamp")
        } else {
            ("my_date", "my_datetime")
        };
        if tag == "Date"
            && temporal.tag == "Date"
            && dict_eq(&temporal.storage, &dict(&[("kind", date)]))
            && dict_eq(&temporal.domain, &dict(&[("kind", "date")]))
            || tag == "Timestamp"
                && temporal.tag == "Timestamp"
                && dict_eq(&temporal.storage, &microseconds(timestamp))
                && dict_eq(&temporal.domain, &dict(&[("kind", "timestamp")]))
        {
            return Ok(same(temporal));
        }
        return Err(SIGNATURE);
    }
    let text_result = |r: &Realization, maximum: Option<i128>| {
        _text_result(family, r, nullable, maximum.map(wide_value).as_ref())
    };
    if name == "trim" && values.len() == 1 && tag == "Text" {
        let result = _text_result(family, value, nullable, value.domain.get("max_characters"));
        if let Some(result) = result {
            return Ok(result);
        }
    }
    // A route compares the bound of each of these with the server's packet.
    let packet = if extended_expressions(family) {
        MYSQL_PACKET_CHARACTERS
    } else {
        MYSQL_VARCHAR_CHARACTERS
    };
    let checked_text =
        |maximum: Option<i128>| postgres || maximum.is_none_or(|maximum| maximum <= packet);
    if (name == "lower" || name == "upper") && values.len() == 1 && tag == "Text" {
        return _text_result(family, value, nullable, value.domain.get("max_characters"))
            .filter(|_| checked_text(max_characters(value)))
            .ok_or(("PIE-B1004", "text_case_result_bound_missing"));
    }
    if name == "len" && values.len() == 1 && value.tag == "Text" && tag == "Int" {
        let Some(maximum) = max_characters(value).filter(|maximum| *maximum >= 0) else {
            return Err(("PIE-B1004", "text_length_bound_missing"));
        };
        let storage = dict(&[("kind", if postgres { "pg_int8" } else { "my_bigint" })]);
        let Some(checked) = checked_wide(Some(&storage), 0, maximum, nullable) else {
            return Err(("PIE-B1002", "text_length_out_of_range"));
        };
        let proof = signed_range(&storage).expect("an Int storage");
        return Ok(std::sync::Arc::new(Realization::new(
            &checked.tag,
            checked.storage.clone(),
            checked.nullable.clone(),
            checked.domain.clone(),
            Some(proof),
        )));
    }
    if name == "substr" && tag == "Text" {
        if !(values.len() == 3
            && value.tag == "Text"
            && values[1].tag == "Int"
            && values[2].tag == "Int")
        {
            return Err(SIGNATURE);
        }
        let (start, count) = (proven_int_bounds(&values[1]), proven_int_bounds(&values[2]));
        let (Some(start), Some(count), Some(maximum)) = (start, count, max_characters(value))
        else {
            return Err(("PIE-B1004", "substring_result_bound_missing"));
        };
        if count.0 < 0 || count.1 < 0 {
            return Err(("PIE-B1004", "substring_result_bound_missing"));
        }
        if postgres && !int4_bounds(&[start.0, start.1, count.0, count.1]) {
            return Err(("PIE-B1002", "substring_index_out_of_range"));
        }
        if let Some(result) = text_result(value, Some(maximum.min(count.1.into()))) {
            return Ok(result);
        }
    }
    if name == "replace" {
        if values.len() != 3 || tag != "Text" {
            return Err(("PIE-B1004", "text_replace_result_bound_missing"));
        }
        let (text, replacement) = (value, &values[2]);
        if values[1..]
            .iter()
            .any(|item| item.tag != "Text" || !opts_eq(&_text_domain(item), &_text_domain(text)))
        {
            return Err(SIGNATURE);
        }
        let (Some(input_maximum), Some(replacement_maximum)) =
            (max_characters(text), max_characters(replacement))
        else {
            return Err(("PIE-B1004", "text_replace_result_bound_missing"));
        };
        // A PostgreSQL text holds 1 GB, so a bound that stops at i128's largest value holds.
        let maximum = input_maximum.saturating_mul(replacement_maximum.max(1));
        if !checked_text(Some(maximum)) {
            return Err(("PIE-B1002", "text_replace_result_out_of_range"));
        }
        if let Some(result) = text_result(text, Some(maximum)) {
            return Ok(result);
        }
    }
    if name == "lpad" {
        // Never truncates, so as wide as the text or the width. PostgreSQL's
        // guard fails a width that its lpad() cannot give; a range without an
        // int4 is refused.
        if !matches!(family, "postgres" | "mysql") || values.len() != 3 || tag != "Text" {
            return Err(SIGNATURE);
        }
        let (text, width, fill) = (&values[0], &values[1], &values[2]);
        let fill_literal = static_str(&static_values[2], "Text");
        if width.tag != "Int"
            || fill.tag != "Text"
            || !opts_eq(&_text_domain(fill), &_text_domain(text))
            || !fill_literal.is_some_and(|fill| fill.len() == 1)
        {
            return Err(SIGNATURE);
        }
        let (Some(bounds), Some(maximum)) = (proven_int_bounds(width), max_characters(text)) else {
            return Err(("PIE-B1004", "lpad_result_bound_missing"));
        };
        let wide = !int4_bounds(&[bounds.0, bounds.1]);
        let some = bounds.0 <= i32::MAX.into() && bounds.1 >= i32::MIN.into();
        if wide && !(postgres && some) {
            return Err(("PIE-B1002", "lpad_width_out_of_range"));
        }
        let padded = if wide {
            bounds.1.min(POSTGRES_PAD_CHARACTERS)
        } else {
            bounds.1
        };
        if let Some(result) = text_result(text, Some(maximum.max(padded.into()))) {
            return Ok(result);
        }
    }
    if name == "add_months"
        && matches!(family, "postgres" | "mysql")
        && values.len() == 2
        && tag == "Date"
        && value.tag == "Date"
        && dict_eq(
            &value.storage,
            &dict(&[("kind", if postgres { "pg_date" } else { "my_date" })]),
        )
        && dict_eq(&value.domain, &dict(&[("kind", "date")]))
        && values[1].tag == "Int"
        && !_typed_null(&values[1])
    {
        // Both engines clamp the day to the end of a shorter month.
        return Ok(realized(
            "Date",
            value.storage.clone(),
            nullable,
            value.domain.clone(),
        ));
    }
    if name == "concat" {
        // NULL when any argument is NULL. On MySQL the result cast uses
        // this character bound and execution checks the UTF-8 byte budget.
        let concrete: Vec<_> = values.iter().filter(|item| !_typed_null(item)).collect();
        if !matches!(family, "postgres" | "mysql")
            || values.len() < 2
            || tag != "Text"
            || concrete.is_empty()
            || values.iter().any(|item| item.tag != "Text")
            || concrete
                .iter()
                .any(|item| !opts_eq(&_text_domain(item), &_text_domain(concrete[0])))
        {
            return Err(SIGNATURE);
        }
        let widths: Option<Vec<i128>> = concrete.iter().map(|item| max_characters(item)).collect();
        let Some(widths) = widths else {
            return Err(("PIE-B1004", "text_concat_result_bound_missing"));
        };
        let total = widths.into_iter().fold(0, i128::saturating_add);
        if checked_text(Some(total))
            && let Some(result) =
                _text_carrier_result(family, values, nullable, Some(&wide_value(total)))
        {
            return Ok(result);
        }
    }
    if name == "same_value" && values.len() == 2 {
        // NULL-safe equality of two operands that `==` compares; never NULL.
        if !matches!(nullable, crate::py::BoolOrStr::Bool(false)) {
            return Err(SIGNATURE);
        }
        return resolved_comparison_realization(
            family,
            tag,
            nullable,
            &values[0],
            &values[1],
            Some("=="),
            rows_both_sides,
            float_cell,
        );
    }
    if ["contains", "starts_with", "ends_with", "matches"].contains(&name)
        && values.len() == 2
        && tag == "Bool"
        && values[0].tag == "Text"
        && values[1].tag == "Text"
        && opts_eq(&_text_domain(&values[0]), &_text_domain(&values[1]))
    {
        return Ok(_bool(family, nullable));
    }
    if name == "coalesce" && values.len() >= 2 || name == "nullif" && values.len() == 2 {
        let carrier = _concrete_values(values);
        let carrier_tag = carrier.as_ref().map(|carrier| carrier.tag.as_str());
        let preserve_input = name == "nullif";
        if carrier_tag == Some(tag) && tag == "Text" {
            let maximum = if preserve_input {
                values[0].domain.get("max_characters")
            } else {
                None
            };
            return _text_carrier_result(family, values, nullable, maximum).ok_or(SIGNATURE);
        }
        if carrier_tag == Some(tag) && tag == "Int" {
            return _int_carrier_result(family, values, nullable, preserve_input).ok_or(SIGNATURE);
        }
        if carrier_tag == Some(tag) && tag == "Bool" {
            return _bool_carrier_result(family, values, nullable, preserve_input).ok_or(SIGNATURE);
        }
        if let Some(carrier) = carrier
            && (["Decimal", "Float", "Timestamp", "UUID"].contains(&tag)
                || tag == "Date" && extended_expressions(family))
            && values[1..].iter().all(|item| {
                item.tag == carrier.tag
                    && (_typed_null(item)
                        || dict_eq(&item.storage, &carrier.storage)
                            && dict_eq(&item.domain, &carrier.domain))
            })
            && values[0].tag == carrier.tag
            && tag == carrier.tag
        {
            return Ok(same(&carrier));
        }
    }
    if name == "abs" && values.len() == 1 && value.tag == tag && tag == "Int" {
        let Some((low, high)) = proven_int_bounds(value) else {
            return Err(("PIE-B1004", "int_range_proof_missing"));
        };
        let (low, high) = (i128::from(low), i128::from(high));
        return _unary_int(
            family,
            value,
            low.max(-high).max(0),
            (-low).max(high),
            nullable,
            mysql_checked,
        )
        .ok_or(("PIE-B1002", "abs_result_out_of_range"));
    }
    if name == "abs"
        && values.len() == 1
        && value.tag == tag
        && (tag == "Decimal" || tag == "Float")
    {
        return Ok(same(value));
    }
    let timestamp = |r: &Realization| {
        r.tag == "Timestamp"
            && dict_eq(
                &r.storage,
                &microseconds(if postgres {
                    "pg_timestamp"
                } else {
                    "my_datetime"
                }),
            )
            && dict_eq(&r.domain, &dict(&[("kind", "timestamp")]))
    };
    let date_kind = if postgres { "pg_date" } else { "my_date" };
    if name == "date_of"
        && values.len() == 1
        && value.tag == "Timestamp"
        && (_typed_null(value) || timestamp(value))
        && tag == "Date"
    {
        return Ok(realized(
            "Date",
            dict(&[("kind", date_kind)]),
            nullable,
            dict(&[("kind", "date")]),
        ));
    }
    let int_kind = dict(&[("kind", if postgres { "pg_int8" } else { "my_signed_int" })]);
    if name == "sign"
        && values.len() == 1
        && (value.tag == "Int" || value.tag == "Decimal")
        && tag == "Int"
        && let Some(checked) = _checked_int(Some(&int_kind), -1, 1, nullable.clone())
    {
        return Ok(checked);
    }
    let part = match name {
        "year" => Some((1000, 9999)),
        "month" => Some((1, 12)),
        "day" => Some((1, 31)),
        "hour" => Some((0, 23)),
        "minute" => Some((0, 59)),
        _ => None,
    };
    if let Some((low, high)) = part
        && values.len() == 1
        && (timestamp(value)
            || ["year", "month", "day"].contains(&name)
                && value.tag == "Date"
                && dict_eq(&value.storage, &dict(&[("kind", date_kind)]))
                && dict_eq(&value.domain, &dict(&[("kind", "date")])))
        && tag == "Int"
        && let Some(checked) = _checked_int(Some(&int_kind), low, high, nullable.clone())
    {
        return Ok(checked);
    }
    Err(SIGNATURE)
}

/// py: `_project/project_sql_emission_rows.py:10012`
/// The compared realizations of a membership read; none for the others (ValueError for a
/// membership read of another shape).
pub fn block_read_operands(
    ast: &Ast,
    node: &SQLBlockRead,
    family: &str,
) -> Vec<std::sync::Arc<Realization>> {
    checked_block_read_operands(ast, node, family).unwrap_or_else(|why| panic!("ValueError: {why}"))
}

/// `block_read_operands` with its ValueError as an error, for the verifiers that catch it.
pub fn checked_block_read_operands(
    ast: &Ast,
    node: &SQLBlockRead,
    family: &str,
) -> Result<Vec<std::sync::Arc<Realization>>, &'static str> {
    if !matches!(node.kind.as_str(), "in" | "not_in") {
        return Ok(Vec::new());
    }
    match (block_read_column(&node.target), &node.operands[..]) {
        (Some((_, column)), [operand]) => Ok(vec![realization_of(ast, operand, family), column]),
        _ => Err("membership read operands"),
    }
}

/// py: `_project/project_sql_emission_rows.py:10022`
pub fn realization_of(ast: &Ast, value: &RowValue, family: &str) -> std::sync::Arc<Realization> {
    let _frame = crate::frames::enter("realization_of");
    match value {
        RowValue::SQLStageReference(v) => v.realization.clone(),
        RowValue::SQLOperation(v) => v.realization.clone(),
        RowValue::SQLParameterRead(v) => v.realization.clone(),
        RowValue::SQLBlockRead(v) => v.realization.clone(),
        RowValue::SQLCapturedReference(v) => v.realization.clone(),
        RowValue::SQLListOperation(v) => v.realization.clone(),
        // shortcut: a compiled typed NULL of an unknown or non-nullable type raises ValueError
        // in Python; it panics here until a caller ports its catch (constant_realization).
        RowValue::SQLNull(_) | RowValue::SQLAnchor(_) | RowValue::SQLUnary(_) => {
            constant_realization(ast, value, family)
                .unwrap_or_else(|raised| panic!("{}: {}", raised.class, raised.message))
        }
    }
}

/// py: `_project/project_sql_emission_rows.py:10035`
/// Preorder image of one admitted tree; constant chains stay a single leaf.
pub fn value_nodes(value: &RowValue) -> Vec<RowValue> {
    let _frame = crate::frames::enter("value_nodes");
    _value_nodes(value, false)
}

/// py: `_project/project_sql_emission_rows.py:10040`
/// Preorder image of one admitted tree in SQL rendering order.
pub fn rendered_value_nodes(value: &RowValue) -> Vec<RowValue> {
    _value_nodes(value, true)
}

/// py: `_project/project_sql_emission_rows.py:10045`
pub fn _value_nodes(value: &RowValue, render_order: bool) -> Vec<RowValue> {
    let _frame = crate::frames::enter("_value_nodes");
    let mut result = vec![value.clone()];
    let mut extend = |operands: &mut dyn Iterator<Item = &RowValue>| {
        for operand in operands {
            result.extend(_value_nodes(operand, render_order));
        }
    };
    match value {
        // A membership read renders its operand before the read relation.
        // Python reads these operands through a generator expression (one more frame).
        RowValue::SQLBlockRead(read) => crate::frames::genexpr(|| {
            extend(&mut read.operands.iter().chain(&read.predicate));
        }),
        RowValue::SQLListOperation(list) => {
            crate::frames::genexpr(|| extend(&mut list.operands.iter()));
        }
        RowValue::SQLOperation(operation) => {
            let order = if render_order {
                rendered_operand_order(&operation.kind, operation.operands.len())
            } else {
                (0..operation.operands.len()).collect()
            };
            extend(&mut order.into_iter().map(|i| &operation.operands[i]));
        }
        _ => {}
    }
    result
}

/// py: `_project/project_sql_emission_rows.py:10086`
pub fn operand_refs(
    value: &RowValue,
) -> Vec<std::sync::Arc<pietto_plan::_project::project_sql_plan::ProjectSQLPlanRef>> {
    let operands: Vec<&RowValue> = match value {
        RowValue::SQLBlockRead(read) => read.operands.iter().chain(&read.predicate).collect(),
        RowValue::SQLOperation(operation) => operation.operands.iter().collect(),
        RowValue::SQLListOperation(list) => list.operands.iter().collect(),
        _ => Vec::new(),
    };
    operands
        .into_iter()
        .map(|operand| root_expression(operand).r#ref().clone())
        .collect()
}

/// py: `_project/project_sql_emission_rows.py:10100`
pub fn root_expression(
    value: &RowValue,
) -> pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression {
    match value {
        RowValue::SQLStageReference(v) => (*v.original).clone(),
        RowValue::SQLOperation(v) => (*v.original).clone(),
        // A window argument's parameter read is never a row value.
        RowValue::SQLParameterRead(v) => match &v.original {
            pietto_plan::_project::project_sql_emission_parameters::Original::Expression(e) => {
                e.clone()
            }
            _ => unreachable!("a row's parameter read originates in a plan expression"),
        },
        RowValue::SQLBlockRead(v) => (*v.original).clone(),
        RowValue::SQLCapturedReference(v) => (*v.original).clone(),
        RowValue::SQLListOperation(v) => (*v.original).clone(),
        // `parameters.value_nodes(value)[0].original`; a compiled original waits on the compiled
        // lane widening the row nodes' `original` (PlanRef note in progress/emit1.md).
        RowValue::SQLNull(_) | RowValue::SQLAnchor(_) | RowValue::SQLUnary(_) => {
            use pietto_plan::_project::project_sql_emission_parameters::{Original, value_nodes};
            let constant = constant_of(value).expect("a constant row value");
            match value_nodes(&constant)[0].original() {
                Original::Expression(expression) => expression.clone(),
                _ => panic!("a constant chain over a compiled or window original"),
            }
        }
    }
}

/// py: `_project/project_sql_emission_rows.py:10113`
pub fn requirement_kind(node: &RowValue) -> &'static str {
    match node {
        RowValue::SQLStageReference(_) => "reference",
        RowValue::SQLParameterRead(_) => "query_parameter",
        RowValue::SQLBlockRead(read) => match read.kind.as_str() {
            "in" | "not_in" => "relation_membership",
            "exists" => "exists",
            "scalar" => "scalar",
            other => panic!("block read kind {other}"),
        },
        RowValue::SQLCapturedReference(_) => "capture",
        RowValue::SQLListOperation(_) => "list_operation",
        RowValue::SQLOperation(operation) => match operation.kind.as_str() {
            "sign" | "arithmetic" => "arithmetic",
            "logical" => "logical",
            "comparison" => "comparison",
            "between" => "between",
            "scalar_call" => "scalar_call",
            "conditional" => "conditional",
            "membership" => "membership",
            "cast" => "cast",
            "not" => "not",
            "null_test" => "null_test",
            other => panic!("operation kind {other}"),
        },
        _ => panic!("assert type(node) is SQLOperation"),
    }
}

/// py: `_project/project_sql_emission_rows.py:10140`
pub const REQUIREMENT_RULES: &[(&str, &str)] = &[
    ("query_parameter", "R04"),
    ("reference", "R05"),
    ("arithmetic", "R05"),
    ("comparison", "R05"),
    ("between", "R05"),
    ("scalar_call", "R05"),
    ("conditional", "R05"),
    ("membership", "R05"),
    ("cast", "R05"),
    ("not", "R06"),
    ("null_test", "R05"),
    ("logical", "R06"),
    ("exists", "R11"),
    ("scalar", "R11"),
    ("relation_membership", "R11"),
    ("capture", "R11"),
    ("list_operation", "R05"),
];

/// py: `_project/project_sql_emission_rows.py:10167`
/// `R05_OPERATIONS.get(type(expression))`: the role of a retained R05 expression demand.
pub fn r05_operation(
    expression: &pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression,
) -> Option<&'static str> {
    use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression as E;
    Some(match expression {
        E::ProjectSQLComparison(_) => "comparison",
        E::ProjectSQLBetween(_) => "between",
        E::ProjectSQLIsNull(_) => "null_test",
        E::ProjectSQLConditional(_) => "conditional",
        E::ProjectSQLMembership(_) => "membership",
        E::ProjectSQLCast(_) => "cast",
        _ => return None,
    })
}

/// py: `_project/project_sql_emission_rows.py:10177`
/// Slice6 rule attribution for the retained expression/filter demand families
/// (`entry.family.value`, `entry.subject`).
pub fn demand_rule(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    family: &str,
    subject: &ProjectSQLPlanRef,
) -> Option<&'static str> {
    if family == "filter" {
        return Some("R06");
    }
    if family != "expression" {
        return None;
    }
    let expression = usize::try_from(subject.position)
        .ok()
        .and_then(|position| plan.expressions.get(position))
        .expect("IndexError: tuple index out of range");
    match expression {
        PlanExpr::ProjectSQLBinary(_) => Some(
            if LOGICAL.contains(&original_operator(ast, expression).expect("binary")) {
                "R06"
            } else {
                "R05"
            },
        ),
        PlanExpr::ProjectSQLRelationExists(_)
        | PlanExpr::ProjectSQLAny(_)
        | PlanExpr::ProjectSQLRelationScalar(_)
        | PlanExpr::ProjectSQLRelationMembership(_) => Some("R11"),
        _ => r05_operation(expression).map(|_| "R05"),
    }
}

/// py: `_project/project_sql_emission_rows.py:10198`
/// Check the field reads of the retained ON trees; never build JOIN SQL. Each problem is
/// `(code, detail, expression ref, span of the read)`. A form that a statement refuses in an
/// `on` is `joined_expression_refused`'s.
pub fn match_applicability(
    ast: &Ast,
    request: &PreparedEmission,
) -> Vec<(
    &'static str,
    &'static str,
    std::sync::Arc<ProjectSQLPlanRef>,
    Span,
)> {
    let plan = request.plan().unwrap_or_else(|error| raise(error));
    let sites: std::collections::HashSet<*const ProjectSQLPlanRef> = plan
        .expression_sites
        .iter()
        .filter(|site| matches!(site, ProjectSQLSite::ProjectSQLMatchSite(_)))
        .map(|site| std::sync::Arc::as_ptr(site.r#ref()))
        .collect();
    let mut children: std::collections::HashMap<
        *const ProjectSQLPlanRef,
        Vec<&std::sync::Arc<ProjectSQLPlanRef>>,
    > = std::collections::HashMap::new();
    for operand in &plan.operands {
        children
            .entry(std::sync::Arc::as_ptr(&operand.parent))
            .or_default()
            .push(&operand.child);
    }
    let mut inside_any = std::collections::HashSet::new();
    let mut pending: Vec<&std::sync::Arc<ProjectSQLPlanRef>> = plan
        .expressions
        .iter()
        .filter_map(|expression| match expression {
            PlanExpr::ProjectSQLAny(any) => Some(&any.predicate),
            _ => None,
        })
        .collect();
    while let Some(reference) = pending.pop() {
        if inside_any.insert(std::sync::Arc::as_ptr(reference)) {
            pending.extend(
                children
                    .get(&std::sync::Arc::as_ptr(reference))
                    .into_iter()
                    .flatten(),
            );
        }
    }
    let mut problems = Vec::new();
    for expression in &plan.expressions {
        let site = expression.site();
        if !sites.contains(&std::sync::Arc::as_ptr(site.r#ref()))
            || inside_any.contains(&std::sync::Arc::as_ptr(expression.r#ref()))
        {
            continue;
        }
        let ProjectSQLSite::ProjectSQLMatchSite(site) = site else {
            unreachable!("a match site's ref names a match site")
        };
        if let Some((code, detail)) = _match_node(&plan, expression) {
            let span = (ast.node(expression.node()).span())
                .unwrap_or(&ast.get(site.occurrence).span)
                .clone();
            problems.push((code, detail, expression.r#ref().clone(), span));
        }
    }
    problems
}

/// py: `_project/project_sql_emission_rows.py:10230`
/// One ON field read's refusal, or None.
pub fn _match_node(
    plan: &ProjectSQLPlan,
    expression: &PlanExpr,
) -> Option<(&'static str, &'static str)> {
    let PlanExpr::ProjectSQLMatchReference(reference) = expression else {
        return None;
    };
    let block = match &reference.site {
        ProjectSQLSite::ProjectSQLMatchSite(site) => Some(&site.block),
        _ => None,
    };
    // `{port.ref: port for port in plan.join_ports}` keeps the last of one ref.
    let port = plan
        .join_ports
        .iter()
        .rfind(|port| std::sync::Arc::ptr_eq(&port.r#ref, &reference.port));
    if !port.is_some_and(|port| {
        std::sync::Arc::ptr_eq(
            &port.block,
            block.expect("AttributeError: this site has no attribute 'block'"),
        )
    }) {
        return Some((
            "PIE-B1001",
            "internal_match_reference_outside_pre_match_scope",
        ));
    }
    if value_tag(expression).is_none() {
        return Some(("PIE-B1004", "join_on_field_type_missing"));
    }
    None
}

/// A Realization's `storage` or `domain` dict (Python `dict[str, Any]` of JSON scalars).
pub type Dict = indexmap::IndexMap<String, pyvalue::json::Value>;

/// A dict of str values, as the Python literals `{"kind": "pg_int8"}` write it.
pub fn dict(pairs: &[(&str, &str)]) -> Dict {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), str_value(v)))
        .collect()
}

/// A str dict value.
pub fn str_value(text: &str) -> pyvalue::json::Value {
    pyvalue::json::Value::Str(pyvalue::PyStr::from(text))
}

/// An int dict value.
pub fn int_value(value: i64) -> pyvalue::json::Value {
    pyvalue::json::Value::Int(pyvalue::PyInt::from(value))
}

/// `value == text` for a dict value (`False` unless it is that str).
pub fn str_is(value: &pyvalue::json::Value, text: &str) -> bool {
    matches!(value, pyvalue::json::Value::Str(s) if s.as_str() == Some(text))
}

/// The value when `type(value) is int` (a bool is not), within i64.
pub fn int_of(value: &pyvalue::json::Value) -> Option<i64> {
    match value {
        pyvalue::json::Value::Int(n) => n.decimal_unlimited().parse().ok(),
        _ => None,
    }
}

/// Python `==` of two dict values: bool, int and float compare as numbers, dicts ignore order.
pub fn py_eq(left: &pyvalue::json::Value, right: &pyvalue::json::Value) -> bool {
    use pyvalue::json::Value as V;
    fn number(value: &V) -> Option<f64> {
        match value {
            V::Bool(b) => Some(f64::from(u8::from(*b))),
            V::Float(f) => Some(*f),
            _ => None,
        }
    }
    match (left, right) {
        (V::Object(a), V::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(k, v)| b.iter().any(|(k2, w)| k == k2 && py_eq(v, w)))
        }
        (V::Array(a), V::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(v, w)| py_eq(v, w))
        }
        (V::Int(a), V::Int(b)) => a == b,
        (V::Int(_), _) | (_, V::Int(_)) => {
            // shortcut: an int beyond i128 never equals a bool or float here.
            let (int, other) = if let V::Int(_) = left {
                (left, right)
            } else {
                (right, left)
            };
            match (int_wide(int), number(other)) {
                (Some(n), Some(f)) => f.fract() == 0.0 && (n as f64) == f && n == f as i128,
                _ => false,
            }
        }
        _ => match (number(left), number(right)) {
            (Some(a), Some(b)) => a == b,
            _ => left == right,
        },
    }
}

/// Python `==` of two dicts (`py_eq` values, any key order).
pub fn dict_eq(left: &Dict, right: &Dict) -> bool {
    left.len() == right.len()
        && left
            .iter()
            .all(|(key, value)| right.get(key).is_some_and(|other| py_eq(value, other)))
}

/// Python `==` of two tuples of `dict.get` values (None for a missing key or None).
pub fn opts_eq(
    left: &[Option<&pyvalue::json::Value>],
    right: &[Option<&pyvalue::json::Value>],
) -> bool {
    left.len() == right.len()
        && left.iter().zip(right).all(|pair| match pair {
            (None, None) => true,
            (Some(a), Some(b)) => py_eq(a, b),
            _ => false,
        })
}

/// `dict.get(key)`: None for a missing key or a None value.
pub fn get<'a>(dict: &'a Dict, key: &str) -> Option<&'a pyvalue::json::Value> {
    dict.get(key)
        .filter(|value| !matches!(value, pyvalue::json::Value::Null))
}

/// The value when `type(value) is int` (a bool is not).
/// shortcut: i128 holds every int a contract or plan writes; a wider one reads as not an int.
pub fn int_wide(value: &pyvalue::json::Value) -> Option<i128> {
    match value {
        pyvalue::json::Value::Int(n) => n.decimal_unlimited().parse().ok(),
        _ => None,
    }
}

/// `INT_WIDTHS.get(kind)`.
pub fn int_width(kind: &pyvalue::json::Value) -> Option<i64> {
    INT_WIDTHS
        .iter()
        .find(|(k, _)| str_is(kind, k))
        .map(|(_, bits)| *bits)
}

/// `set(domain) == {"kind", "max_characters", "encoding", "collation", "padding"}`.
fn text_profile_keys(domain: &Dict) -> bool {
    domain.len() == 5
        && ["kind", "max_characters", "encoding", "collation", "padding"]
            .iter()
            .all(|key| domain.contains_key(*key))
}

/// `_text_domain(value) == expected` for a profile of three strs.
fn text_domain_is(value: &Realization, expected: &[&str]) -> bool {
    _text_domain(value)
        .iter()
        .zip(expected)
        .all(|(got, want)| got.is_some_and(|got| str_is(got, want)))
}

/// `_checked_int` over exact ends: one outside i64 leaves every carrier.
fn checked_wide(
    storage: Option<&Dict>,
    low: i128,
    high: i128,
    nullable: &crate::py::BoolOrStr,
) -> Option<std::sync::Arc<Realization>> {
    let (Ok(low), Ok(high)) = (i64::try_from(low), i64::try_from(high)) else {
        // Python's `_checked_int` refuses a range past 64 bits after its `signed_range`.
        crate::frames::peak(if storage.is_some() {
            &["_checked_int", "signed_range"]
        } else {
            &["_checked_int"]
        });
        return None;
    };
    _checked_int(storage, low, high, nullable.clone())
}

/// A `(code, detail)` refusal.
pub type Problem = (&'static str, &'static str);

/// `(realization, None)` or `(None, (code, detail))`.
pub type Resolved = Result<std::sync::Arc<Realization>, Problem>;

/// A MySQL cell: moved down to `pietto-project-core` (it crosses the completion port).
pub use pietto_project_core::ports::Cell;

/// `Realization(tag, storage, nullable, domain)`.
pub fn realized(
    tag: &str,
    storage: Dict,
    nullable: &crate::py::BoolOrStr,
    domain: Dict,
) -> std::sync::Arc<Realization> {
    std::sync::Arc::new(Realization::new(
        tag,
        storage,
        nullable.clone(),
        domain,
        None,
    ))
}

/// `d.get("kind") == kind`.
pub fn kind_is(d: &Dict, kind: &str) -> bool {
    d.get("kind").is_some_and(|value| str_is(value, kind))
}

/// `{"kind": kind, "fractional_seconds": 6}`.
pub fn microseconds(kind: &str) -> Dict {
    let mut d = dict(&[("kind", kind)]);
    d.insert("fractional_seconds".to_owned(), int_value(6));
    d
}

/// Python truthiness of a nullability (True, False or a str).
pub fn truthy(nullable: &crate::py::BoolOrStr) -> bool {
    match nullable {
        crate::py::BoolOrStr::Bool(b) => *b,
        crate::py::BoolOrStr::Str(s) => !s.is_empty(),
    }
}

/// `replace(realization, binding=binding)`.
pub fn with_binding(realization: &Realization, binding: bool) -> std::sync::Arc<Realization> {
    let mut copy = realization.clone();
    copy.binding = binding;
    std::sync::Arc::new(copy)
}

/// A realized row value (the union `build_row_value` returns): a constant chain (the plan's
/// parameter values `SQLNull`, `SQLAnchor`, `SQLUnary`), a header parameter read, or a node of
/// this module.
#[derive(Debug, Clone)]
pub enum RowValue {
    SQLNull(std::sync::Arc<pietto_plan::_project::project_sql_emission_parameters::SQLNull>),
    SQLAnchor(std::sync::Arc<pietto_plan::_project::project_sql_emission_parameters::SQLAnchor>),
    SQLUnary(std::sync::Arc<pietto_plan::_project::project_sql_emission_parameters::SQLUnary>),
    SQLParameterRead(std::sync::Arc<SQLParameterRead>),
    SQLStageReference(std::sync::Arc<SQLStageReference>),
    SQLOperation(std::sync::Arc<SQLOperation>),
    SQLBlockRead(std::sync::Arc<SQLBlockRead>),
    SQLCapturedReference(std::sync::Arc<SQLCapturedReference>),
    SQLListOperation(std::sync::Arc<SQLListOperation>),
}

/// `json.loads(text)` (None where it raises).
fn json_value(text: &str) -> Option<pyvalue::json::Value> {
    pyvalue::json_read::loads(
        &pyvalue::PyStr::from(text),
        &mut pyvalue::json_read::Hooks::default(),
    )
    .ok()
}

/// Opaque `Debug` for the nodes that hold plan values (the plan's types have none).
macro_rules! opaque_debug {
    ($($t:ident),*) => {
        $(impl std::fmt::Debug for $t {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(stringify!($t))
            }
        })*
    };
}
opaque_debug!(
    SQLBlockTarget,
    SQLCaptureScope,
    SQLParameterRead,
    SQLStageReference,
    SQLOperation,
    SQLCapturedReference,
    SQLBlockRead,
    SQLListOperation
);

#[cfg(test)]
mod mysql_plan_law_tests {
    use super::*;

    /// Oracle `_mysql_upstream_read` over every (function, origin, storage kind) below.
    #[test]
    fn upstream_reads_match_the_oracle() {
        let names = [
            None,
            Some("sum"),
            Some("count"),
            Some("count_distinct"),
            Some("min"),
            Some("max"),
            Some("avg"),
            Some("filtered_sum"),
        ];
        let kinds = [None, Some("my_bigint"), Some("my_int")];
        let expected = "111111111111111111111111111111111111111111111111111111111111000000000111111111111111000000111111111111111111010010000111111111111111111111111111111111111111111111111111111111111111111111111111";
        let mut got = String::new();
        for function in names {
            for origin in names {
                for kind in kinds {
                    let storage = kind.map_or_else(Dict::new, |kind| dict(&[("kind", kind)]));
                    got.push(if _mysql_upstream_read(function, origin, &storage) {
                        '1'
                    } else {
                        '0'
                    });
                }
            }
        }
        assert_eq!(got, expected);
    }

    /// Oracle `re.fullmatch("[0-9](?:_?[0-9])*", t)` and `re.split(r"\r\n|\r|\n", t)`.
    #[test]
    fn number_tokens_and_lines_match_the_oracle() {
        for (text, expected) in [
            ("", false),
            ("0", true),
            ("12", true),
            ("1_2", true),
            ("1__2", false),
            ("_1", false),
            ("1_", false),
            ("١٢", false),
            ("0x1", false),
            ("12a", false),
            ("007", true),
        ] {
            assert_eq!(
                number_token(&text.chars().collect::<Vec<_>>()),
                expected,
                "{text:?}"
            );
        }
        for (text, expected) in [
            ("a\r\nb\rc\nd", &["a", "b", "c", "d"][..]),
            ("", &[""]),
            ("\n", &["", ""]),
            ("\r\r\n", &["", "", ""]),
            ("x\n\ny\r", &["x", "", "y", ""]),
        ] {
            assert_eq!(split_lines(text), expected, "{text:?}");
        }
    }
}
