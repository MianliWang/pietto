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
use crate::_project::project_sql_emission_enums as enums;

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
pub const COMPARABLE: &[&str] = &[
    "Int",
    "Text",
    "Decimal",
    "Timestamp",
    "Date",
    "Float",
    "Duration",
    "Instant",
    enums::TAG,
];

/// py: `_project/project_sql_emission_rows.py:42`
pub const TEMPORAL: &[&str] = &["Timestamp", "Date", "Instant"];

// py: `_project/project_sql_emission_rows.py:49`
thread_local! {
    /// The `AS_MAIN` ContextVar: while set, emission derives as main does.
    pub static AS_MAIN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// py: `_project/project_sql_emission_rows.py:52`
/// `derive()`; when `refused` holds of it for a MySQL statement, `derive()` once more as main
/// (AS_MAIN), unless it already is. The first derivation stands where it is `limited`, a limit of
/// the contract, and main refuses too: main's words would name a form that Pietto does emit.
pub fn as_main_if_refused<T>(
    request: &PreparedEmission,
    derive: impl Fn() -> T,
    refused: impl Fn(&T) -> bool,
    limited: impl Fn(&T) -> bool,
) -> T {
    let _frame = crate::frames::enter("as_main_if_refused");
    let result = crate::frames::genexpr(&derive);
    if AS_MAIN.get() || !refused(&result) || request.family != "mysql" {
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
    if refused(&main) && limited(&result) {
        result
    } else {
        main
    }
}

thread_local! {
    /// Only the recovery qualification pass uses the old expression
    /// profile. Diagnostic retries still check physical precision and types.
    pub(super) static RECOVERY_PROFILE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether statements are read as main or by the recovery profile now (`paired::closed`).
pub(super) fn another_profile() -> bool {
    AS_MAIN.get() || RECOVERY_PROFILE.get()
}

pub(super) fn extended_expressions(family: &str) -> bool {
    family == "postgres" || family == "mysql" && !RECOVERY_PROFILE.get()
}

/// Whether a MySQL statement is derived again as 0.1.11 wrote it, which R2's recovery takes alone.
pub(super) fn recovers(family: &str) -> bool {
    family == "mysql" && RECOVERY_PROFILE.get()
}

/// py: `_project/project_sql_emission_rows.py:77`
pub const FINITE_FLOAT: &[(&str, &str)] = &[("kind", "finite_float"), ("format", "binary64")];

/// py: `_project/project_sql_emission_rows.py:79`
pub const DISTRIBUTION_FLOAT: &[(&str, &str)] = &[("kind", "float64")];

/// Whether this column is a Float.
pub fn float_column(column: &StageColumn) -> bool {
    (column.realization.as_ref()).is_some_and(|value| value.tag == "Float")
}

/// The roles of the ANY_VALUE that shows a key of GROUP BY or DISTINCT on MySQL, where the key
/// is compared by another value than its column's: a Float with `ONE_ZERO`, a Text of a
/// collation of its own with the binary COLLATE.
pub fn mysql_shown_key(family: &str, column: &StageColumn) -> Option<[&'static str; 2]> {
    let realization = column.realization.as_ref().filter(|_| family == "mysql")?;
    if realization.tag == "Float" {
        Some(["float_key_open", "float_key_close"])
    } else {
        own_collation(realization).then_some(["text_key_open", "text_key_close"])
    }
}

/// A value whose SQL has the binary COLLATE, if it is a Text of a collation of its own. A key of GROUP BY
/// or DISTINCT has it from where the statement shows it.
pub fn binary_realization(
    realization: &std::sync::Arc<Realization>,
) -> std::sync::Arc<Realization> {
    if !own_collation(realization) {
        return realization.clone();
    }
    let mut binary = (**realization).clone();
    for (key, value) in crate::_project::project_sql_emission_aggregation::TEXT_DOMAIN_KEYS
        .iter()
        .zip(_text_domain(realization))
    {
        if let Some(value) = value {
            binary.domain.insert((*key).to_owned(), value.clone());
        }
    }
    std::sync::Arc::new(binary)
}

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
    "Duration",
    "Instant",
    enums::TAG,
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
    // A header parameter stands wherever a literal of its type does (Q38), so none keeps a
    // statement from a cell.
    "parameters",
    "projections",
    "result_exports",
    "result_ports",
    "source_ports",
    "sources",
    "stage_ports",
    "symbols",
];

/// py: `_project/project_sql_emission_rows.py:187`
pub const _MYSQL_CELL_AUTHORED: &[&str] = &[
    "span",
    "name",
    "from_clause",
    "where_clause",
    "group_by_clause",
    "select_items",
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

use crate::_project::project_sql_emission_contract::PreparedEmission;
use pietto_ast::ast_nodes::{Ast, Expr, Id, Node, NodeId, QueryLetDeclaration, Span};
use pietto_plan::_project::project_sql_emission_parameters::Uses;
use pietto_plan::_project::project_sql_plan::{
    ProjectSQLBoundaryReason, ProjectSQLCapture, ProjectSQLExpressionBlockUse, ProjectSQLPlan,
    ProjectSQLPlanRef, ProjectSQLPlanRefKind, ProjectSQLSourceBinding,
};
use pietto_plan::_project::project_sql_plan_expressions::{
    ProjectSQLExpression as PlanExpr, ProjectSQLExpressionRole as Role, ProjectSQLSite,
    ProjectSQLStageKind as Stage,
};
use pietto_project_core::_project::module_carrier::ProjectLogicalModule;
use pietto_project_core::_project::module_catalog::authored_definitions;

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
/// A cell's query, from the plan and its authored `query` or `table`: the projection of one
/// source declared here, its WHERE below it. No query is one while emission derives as main
/// (AS_MAIN).
pub fn mysql_checked_query(ast: &Ast, plan: &ProjectSQLPlan) -> bool {
    use pietto_plan::py::ProjectSQLBoundaryOrProjectSQLJoinTail as Boundary;
    let selected = &plan.scope.selected_owner;
    let module = &plan.scope.completed.semantic_result.modules[selected.module_position as usize];
    let authored = authored_definitions(ast, module)[selected.declaration_position as usize];
    let kinds: Vec<Stage> = plan.blocks.iter().map(|block| block.kind).collect();
    !AS_MAIN.get()
        && (kinds == [Stage::Projection] || kinds == [Stage::Where, Stage::Projection])
        && plan.blocks.iter().all(|block| {
            matches!(&block.boundary, Boundary::ProjectSQLBoundary(boundary)
                if boundary.reason == ProjectSQLBoundaryReason::SourceInput)
                && plan.bindings.definitions.iter().any(|item| {
                    _same(&item.r#ref, &block.definition)
                        && std::sync::Arc::ptr_eq(&item.entry.owner(), selected)
                })
        })
        && plan_tables(plan)
            .iter()
            .all(|(name, held)| !held || _MYSQL_CELL_PLAN_TABLES.contains(name))
        // A source imported, under its own name or another, reads as the same records as one
        // declared here.
        && plan
            .sources
            .iter()
            .all(|binding| std::sync::Arc::ptr_eq(&binding.module, module))
        // D77.24: the project folds a relation alias into the plan's FROM and drops an unread
        // alias or window, so only the authored body still shows them.
        && authored_body(ast, authored)
            .is_some_and(|body| body.set.iter().all(|name| _MYSQL_CELL_AUTHORED.contains(name)))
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
    pub naming_declarations: &'a [Id<QueryLetDeclaration>],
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
                naming_declarations: &d.naming_declarations,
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

/// `_at(ref)`: a plan reference's identity, its kind and position.
pub type At = (ProjectSQLPlanRefKind, i64);

/// py: `_project/project_sql_emission_rows.py:450`
pub fn _at(r#ref: &ProjectSQLPlanRef) -> At {
    (r#ref.kind, r#ref.position)
}

/// py: `_project/project_sql_emission_rows.py:456`
pub fn _same(left: &ProjectSQLPlanRef, right: &ProjectSQLPlanRef) -> bool {
    _at(left) == _at(right)
}

/// `site.occurrence.expression` of a plan expression's site.
fn occurrence_expression(
    ast: &Ast,
    occurrence: &pietto_plan::py::LetBindingOrWhereClauseOrSelectItemOrOrderItem,
) -> Expr {
    use pietto_plan::py::LetBindingOrWhereClauseOrSelectItemOrOrderItem as O;
    match *occurrence {
        O::LetBinding(id) => ast.get(id).expression,
        O::WhereClause(id) => ast.get(id).expression,
        O::SelectItem(id) => ast.get(id).expression,
        O::OrderItem(id) => ast.get(id).expression,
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
        && mysql_checked_query(ast, plan)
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
    if !mysql_checked_query(ast, plan) || plan.blocks[0].kind != Stage::Projection {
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

/// py: `_project/project_sql_emission_rows.py:1587`
pub fn mysql_float_operands(values: &[std::sync::Arc<Realization>]) -> bool {
    !values.is_empty()
        && values
            .iter()
            .all(|value| float_carrier(value, Some("mysql"), false) && !value.binding)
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
        // P8: computed `let` keys of narrow operations, every `let` a key, `count()` alone and
        // no WHERE.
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

/// One token of a MySQL guard: the operand written before it, its role and its text. A guard
/// computes its operation first, so an operand fails there, in PostgreSQL's order, and only
/// there holds guards of its own: a chain of operations does not multiply its SQL.
pub type GuardToken = (Option<usize>, &'static str, &'static str);

/// py: `_project/project_sql_emission_rows.py:2055`
pub const MYSQL_PRODUCT_GUARD: [GuardToken; 7] = [
    (None, "product_guard_open", "CASE WHEN ("),
    (Some(0), "arithmetic_operator", " * "),
    (Some(1), "product_guard_zero", ") = 0 AND "),
    (Some(0), "product_guard_and", " <> 0 AND "),
    (
        Some(1),
        "product_guard_then",
        " <> 0 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) ELSE (",
    ),
    (Some(0), "arithmetic_operator", " * "),
    (Some(1), "product_guard_close", ") END"),
];

/// The same in a statement with an outer JOIN, which a CASE around a column of an input whose row
/// is missing would keep from joining as an inner one: MySQL's `*` is NULL where a factor is.
pub const MYSQL_OUTER_PRODUCT: [GuardToken; 7] = [
    (None, "product_guard_open", "(IF(("),
    (Some(0), "arithmetic_operator", " * "),
    (Some(1), "product_guard_zero", ") = 0 AND "),
    (Some(0), "product_guard_and", " <> 0 AND "),
    (
        Some(1),
        "product_guard_then",
        " <> 0, CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED), 1) * (",
    ),
    (Some(0), "arithmetic_operator", " * "),
    (Some(1), "product_guard_close", "))"),
];

/// py: `_project/project_sql_emission_rows.py:2069`
/// Whether one realized operation renders MYSQL_PRODUCT_GUARD: a MySQL Float `*` that no
/// literal fold proves.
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

/// MySQL 8.4.13 rejects -2^62 * 2, even though -2^63 is an Int.
/// Its two non-unit factors must be opposite signed powers of two.
/// A DECIMAL product followed by DIV 1 accepts the minimum and still
/// reports 1690 outside the signed range. A cast to SIGNED would clamp.
pub(super) fn mysql_min_product(ast: &Ast, family: &str, op: &SQLOperation) -> bool {
    if family != "mysql"
        || op.realization.tag != "Int"
        || op.kind != "arithmetic"
        || op.original.operator(ast) != Some("*")
    {
        return false;
    }
    let [a, b] = op.operands.as_slice() else {
        return false;
    };
    // The SQL template also covers other bindings of this slot, including
    // a slot carried through a stage or used by another operation.
    let range = |v| {
        let value = realization_of(ast, v, family);
        if value.tag == "Int" && value.varies {
            Some((i64::MIN, i64::MAX))
        } else {
            proven_int_bounds(&value)
        }
    };
    let (Some((lo, hi)), Some((min, max))) = (range(a), range(b)) else {
        return false;
    };
    (1..63).any(|k| {
        let (x, y) = (1_i64 << k, 1_i64 << (63 - k));
        (lo..=hi).contains(&-x) && (min..=max).contains(&y)
            || (lo..=hi).contains(&x) && (min..=max).contains(&-y)
    })
}

/// MySQL's own `/` gives NULL for a zero divisor and 0.0 for a non-zero quotient that rounds to
/// zero, where PostgreSQL's fails; it fails a quotient outside binary64 itself (1690). Only this
/// guard writes the addend 4, by which a route names the zero divisor.
pub const MYSQL_QUOTIENT_GUARD: [GuardToken; 8] = [
    (None, "quotient_guard_open", "CASE WHEN ("),
    (Some(0), "arithmetic_operator", " / "),
    (Some(1), "quotient_guard_and", ") = 0 AND "),
    (
        Some(0),
        "quotient_guard_underflow",
        " <> 0 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN ",
    ),
    (Some(0), "quotient_guard_present", " IS NOT NULL AND "),
    (
        Some(1),
        "quotient_guard_zero",
        " = 0 THEN CAST(9223372036854775807 AS SIGNED) + CAST(4 AS SIGNED) ELSE (",
    ),
    (Some(0), "arithmetic_operator", " / "),
    (Some(1), "quotient_guard_close", ") END"),
];

/// The same in a statement with an outer JOIN, as `MYSQL_OUTER_PRODUCT` is.
pub const MYSQL_OUTER_QUOTIENT: [GuardToken; 8] = [
    (None, "quotient_guard_open", "(IF(("),
    (Some(0), "arithmetic_operator", " / "),
    (Some(1), "quotient_guard_and", ") = 0 AND "),
    (
        Some(0),
        "quotient_guard_underflow",
        " <> 0, CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED), IF(",
    ),
    (Some(0), "quotient_guard_present", " IS NOT NULL AND "),
    (
        Some(1),
        "quotient_guard_zero",
        " = 0, CAST(9223372036854775807 AS SIGNED) + CAST(4 AS SIGNED), 1)) * (",
    ),
    (Some(0), "arithmetic_operator", " / "),
    (Some(1), "quotient_guard_close", "))"),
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

/// Whether a MySQL Float `round`, a Decimal `round` that names its mode or the guard of a Decimal's
/// zero divisor may repeat these operands: they read no parameter, whose `?` is one read, and no
/// other relation, and no computed `round` and no such Decimal of theirs holds another, which would
/// multiply the SQL at each level.
fn mysql_round_operands(ast: &Ast, values: &[RowValue], rounds: usize) -> bool {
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
            let repeats = computed_round(operation)
                || decimal_zero_divisor(ast, "mysql", operation)
                || remainder_mode(ast, "mysql", operation);
            let rounds = rounds + usize::from(repeats);
            // A `round` that takes a quotient is one recipe over the quotient's operands.
            let values = decimal_rounding(ast, "mysql", operation)
                .map_or_else(|| operation.operands.clone(), |rounded| rounded.values());
            rounds < 2 && mysql_round_operands(ast, &values, rounds)
        }
        _ => false,
    })
}

/// The refusal of an operand that a MySQL guard may not write again: one that reads a parameter,
/// whose `?` is one read, or another relation, but for a scalar of a named one.
fn mysql_unrepeatable_operand(values: &[RowValue]) -> Option<&'static str> {
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) = crate::_project::forge_hooks::hook::<
        fn(&[RowValue]) -> Option<&'static str>,
    >("rows.mysql_unrepeatable_operand")
    {
        return replaced(values);
    }
    use crate::_project::project_sql_emission_ast::Producer;
    use pietto_plan::_project::project_sql_emission_parameters::{ValueNode, value_nodes};
    values.iter().find_map(|value| {
        let (admitted, detail) = match value {
            RowValue::SQLStageReference(_) | RowValue::SQLCapturedReference(_) => return None,
            RowValue::SQLOperation(operation) => {
                return mysql_unrepeatable_operand(&operation.operands);
            }
            RowValue::SQLBlockRead(read) => (
                read.kind == "scalar"
                    && matches!(&read.target.producer, Producer::Unit(unit) if unit.symbol().is_some()),
                "float_operand_relation_not_admitted",
            ),
            _ => (
                constant_of(value).is_some_and(|constant| {
                    !matches!(
                        value_nodes(&constant).last(),
                        Some(ValueNode::SQLParameter(_))
                    )
                }),
                "float_operand_parameter_not_admitted",
            ),
        };
        (!admitted).then_some(detail)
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
/// its own, or a relation read, which MySQL computes for each copy.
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
/// operation or sign.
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
    "reliance",
    "access",
    "time_zone",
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

use pietto_project_base::_project::project_compiled_schema::{Address, Record, SchemaError, Value};
use pietto_project_core::_project::project_completed_semantics::{_Compiled, _CompiledRecords};
use pietto_project_core::_project::query_parameters::declared_decimal;
use std::collections::{BTreeSet, HashMap, HashSet};

/// The two cell sets of [`mysql_compiled_cells`]: checked, remainders.
pub type CompiledCells = (BTreeSet<Address>, BTreeSet<Address>);

/// `records[value]`: a `KeyError` unless `value` is the address of a record.
pub(crate) fn rec<'a>(records: &'a _CompiledRecords, value: &Value) -> _Compiled<&'a Record> {
    value
        .address()
        .and_then(|address| records.get(address))
        .map(|record| &**record)
        .ok_or(SchemaError::Python("KeyError"))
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
    marked: HashSet<&'a Address>,
}

impl<'a> CellWalk<'a> {
    fn at(&self, value: &Value) -> _Compiled<&'a Record> {
        rec(self.records, value)
    }

    fn field(&self, address: &Value) -> _Compiled<bool> {
        Ok(kind_eq(address, "read")? && among(self.at(address)?.get("port")?, &self.marked))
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
}

/// py: `_project/project_sql_emission_rows.py:2138`
/// Compiled replay's S01 operations and S15 `%` in their cells, from the records alone (see
/// the Python docstring). A malformed
/// record graph raises as Python does (`Err`).
pub fn mysql_compiled_cells(
    records: &_CompiledRecords,
    entry: &Record,
) -> _Compiled<CompiledCells> {
    let empty = || -> _Compiled<CompiledCells> { Ok(CompiledCells::default()) };
    let owner = entry.get("declaration")?;
    let terminal = rec(records, entry.get("terminal")?)?;
    let row_of = |record: &Record, stage: &str| -> _Compiled<bool> {
        Ok(record.address.kind == "row" && text_is(record.get("stage")?, stage))
    };
    if !row_of(terminal, "projection")? {
        return empty();
    }
    let mut units = vec![terminal];
    let mut current = rec(records, terminal.get("input")?)?;
    // A row that carries a field: the WHERE row.
    let mut r#where = None;
    if row_of(current, "where")? {
        units.push(current);
        r#where = Some(&current.address);
        current = rec(records, current.get("input")?)?;
    }
    if current.address.kind != "source" || try_any(&units, |unit| Ok(unit.get("owner")? != owner))?
    {
        return empty();
    }
    let mut marked: HashSet<&Address> = HashSet::new();
    let mut named: HashMap<&Address, Vec<&Address>> = HashMap::new();
    for (address, record) in records {
        let (address, record) = (&**address, &**record);
        let kind = address.kind.as_str();
        if matches!(kind, "native_use" | "parameter" | "parameter_read") {
            continue;
        }
        if !_MYSQL_CELL_RECORDS.contains(&kind)
            || matches!(kind, "row" | "aggregate") && !units.iter().any(|u| u.address == *address)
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
        if kind == "port" {
            let (port_owner, port_source) = (record.get("owner")?, record.get("source")?);
            if kind_eq(port_owner, "source")?
                || r#where.is_some_and(|carrier| names(port_owner, carrier))
                    && !port_source.is_none()
                    && kind_eq(port_source, "read")?
                    && among(rec(records, port_source)?.get("port")?, &marked)
            {
                marked.insert(address);
            }
        }
    }
    let walk = CellWalk { records, marked };
    let terminal_values = items(terminal.get("values")?)?;
    let alone = |value: &Value| {
        value
            .address()
            .and_then(|address| named.get(address))
            .is_some_and(|users| users.len() == 1 && *users[0] == terminal.address)
    };
    let selected: &[Value] = if r#where.is_none() {
        terminal_values
    } else {
        &[]
    };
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
    Ok((address_set(checked), address_set(remainders)))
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
            // P8: computed `let` keys of narrow operations.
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
        let [key, _, _] = items(entry)? else {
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
    if value_truthy(walk.join.get("equalities")?)
        || !(walk.pair(Some(on), "==", &["Int", "Text"])?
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
    Ok(address_set(cells))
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

/// The value that a binding proves of a header parameter's count, None before one.
pub fn bound_count(realization: &Realization) -> Option<i64> {
    (realization.proven_int_range)
        .filter(|(low, high)| low == high)
        .map(|(value, _)| value)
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
        realization.varies = matches!(tag, "Int" | "Text");
        realization.absent = bound && matches!(value, PyValue::None);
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
    /// Port and expression kinds have the same public spelling on both paths.
    pub(super) fn kind(&self) -> &str {
        match self {
            Self::Project(r) => r.kind.value(),
            Self::Compiled(r) => &r.kind,
        }
    }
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
    /// The averaged values of the Decimal `avg` inside an expression: the column carries their
    /// SUM and their COUNT, so that a `round` around it rounds once. `realization` is the type of
    /// the average.
    pub mean: Option<std::sync::Arc<Realization>>,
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
            mean: None,
        }
    }
    /// The cast of a read of this column (`char_field`): of a column of a source itself, and of a
    /// later stage's copy of a DATETIME, an ENUM, an integer or a `numeric` without digits, which the
    /// stages hand on as it is (`handed_on`).
    pub fn char_source(&self) -> Option<ReadCast<'_>> {
        let source = self.source_port.as_ref() == Some(&self.terminal);
        let field = self.field.as_deref()?;
        char_field(field).filter(|cast| {
            source
                || *cast == ReadCast::Label
                || cast.whole()
                || cast.digits()
                || matches!(narrow_time(field), Some((_, false)))
        })
    }
    /// Whether the column is a `numeric` that states no digits (`ReadCast::Digits`).
    pub fn open_digits(&self) -> bool {
        self.char_source().is_some_and(ReadCast::digits)
    }
    /// `narrow_time` of a column that a read casts.
    fn time(&self) -> Option<(i64, bool)> {
        let field = (self.field.as_deref()).filter(|_| self.char_source() == Some(ReadCast::Time));
        field.and_then(narrow_time)
    }
    /// The cast of this column as a key of a window. An ENUM and a number make the same groups and
    /// sort alike without theirs.
    pub fn partition_cast(&self) -> Option<ReadCast<'_>> {
        (self.char_source())
            .filter(|cast| *cast != ReadCast::Label && !cast.whole() && !cast.digits())
    }
    /// `narrow_int` of the column.
    fn whole(&self) -> Option<(&'static str, (i64, i64))> {
        narrow_int(&declared_storage(self.field.as_deref()?)?)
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
#[derive(Clone)]
pub struct SQLOperation {
    pub original: RowOriginal,
    pub kind: String,
    pub operands: Vec<RowValue>,
    /// The further reads of an operand that holds a placeholder and that the SQL writes again.
    pub repeats: Vec<RowValue>,
    pub realization: std::sync::Arc<crate::_project::project_sql_emission_rows::Realization>,
}
impl SQLOperation {
    /// Each operand where the SQL writes it, in the SQL's order.
    pub fn written(&self) -> Vec<&RowValue> {
        let mut repeats = self.repeats.iter();
        (self.written_order().into_iter())
            .map(|(position, again)| {
                let operand = &self.operands[position];
                let repeat = (again && holds_placeholder(operand)).then(|| repeats.next());
                repeat.flatten().unwrap_or(operand)
            })
            .collect()
    }

    /// The operand positions in the order in which the SQL first writes them.
    fn first_writings(&self) -> Vec<usize> {
        let order = self.written_order().into_iter();
        (order.filter(|(_, again)| !again))
            .map(|(position, _)| position)
            .collect()
    }

    fn written_order(&self) -> Vec<(usize, bool)> {
        let mysql = (self.realization.storage.get("kind")).is_some_and(
            |kind| matches!(kind, pyvalue::json::Value::Str(kind) if kind.starts_with("my_")),
        );
        let callee = self.original.callee_name();
        // `written_form` finds a week by its unit and a policy by its text; here the repeats show
        // both (`_verify_repeat`).
        let form = match callee {
            Some("date_trunc") => usize::from(!self.repeats.is_empty()),
            Some("instant") => self.repeats.len(),
            _ => usize::from(constant_width(&self.operands)),
        };
        written_operand_order(
            if mysql { "mysql" } else { "postgres" },
            &self.kind,
            callee,
            &self.realization.tag,
            self.operands.len(),
            form,
        )
    }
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
#[derive(Clone)]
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
    /// One target for each place where the SQL writes a read whose let holds a placeholder.
    Writings(Writings),
    Capture(std::sync::Arc<SQLCaptureScope>),
    Symbol(std::sync::Arc<crate::_project::project_sql_emission_ast::SQLSymbol>),
    List(std::sync::Arc<SQLListOperation>),
}

/// The targets of one read that the SQL still has to write, in the SQL's order.
pub type Writings =
    std::rc::Rc<std::cell::RefCell<std::collections::VecDeque<std::sync::Arc<SQLBlockTarget>>>>;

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
/// SQLBlockTarget and target.use.ref is reference`): each further read of `Writings` takes the
/// next one, as `take_use` does for a placeholder.
fn scoped_target(
    columns: &RowScope,
    reference: &std::sync::Arc<ProjectSQLPlanRef>,
) -> Option<std::sync::Arc<SQLBlockTarget>> {
    let target = match scoped(columns, reference)? {
        Scoped::Target(target) => target.clone(),
        Scoped::Writings(targets) => targets.borrow_mut().pop_front()?,
        _ => return None,
    };
    std::sync::Arc::ptr_eq(&target.r#use.r#ref, reference).then_some(target)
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
#[derive(Clone)]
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
#[derive(Clone)]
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
pub(super) fn unit_outputs(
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

/// The cast of a read of `block_column` (`StageColumn::char_source`).
pub fn block_char_source(target: &SQLBlockTarget, column: i64) -> Option<ReadCast<'_>> {
    if target.source.is_none() {
        let outputs = unit_outputs(target_unit(target));
        let (_, read) = outputs.get(usize::try_from(column).ok()?)?;
        return read.char_source();
    }
    let fields = source_fields(target)?;
    (fields.iter().filter(|field| field.ordinal == column)).find_map(|field| char_field(field))
}

/// Whether an output of `unit` is the column `read` as it is, a DATETIME of fewer than six decimal
/// places, an ENUM or an integer: an ORDER BY, a GROUP BY and a test of a later stage then read its
/// index, since MySQL merges the relation. Each other read of `shown`, the output, casts it. A result
/// gives an integer in the type of its column. A `numeric` without digits goes on likewise on
/// PostgreSQL.
pub fn handed_on(
    unit: &crate::_project::project_sql_emission_ast::Unit,
    read: &StageColumn,
    shown: &StageColumn,
) -> bool {
    let kept = |column: &StageColumn| {
        column.char_source() == Some(ReadCast::Label)
            || column.open_digits()
            || matches!(column.time(), Some((_, false)))
    };
    !unit.r#final() && kept(read) && kept(shown)
        || read.whole().is_some() && shown.whole().is_some()
}

/// The cast of `shown`, an output of `unit` that is the column `read`.
pub fn shown_cast<'a>(
    unit: &crate::_project::project_sql_emission_ast::Unit,
    read: &'a StageColumn,
    shown: &StageColumn,
) -> Option<ReadCast<'a>> {
    if unit.r#final() && enums::native(read.realization.as_deref()) {
        return Some(ReadCast::Label);
    }
    read.char_source().filter(|_| !handed_on(unit, read, shown))
}

/// The cast around a `min` or `max` that takes such a column as it is: MySQL reads it from the end of
/// an index. A `sum` of a `numeric` without digits has one too (`total_cast`).
pub fn extreme_cast(
    column: &crate::_project::project_sql_emission_aggregation::AggregateValueColumn,
) -> Option<ReadCast<'_>> {
    let argument = column.argument.as_ref()?;
    let read = read_column(argument)?;
    if column.function == "sum" {
        let total = decimal_sum("postgres", read.realization())?;
        return total_cast(argument, Some(total.digits));
    }
    let extreme = matches!(&*column.function, "min" | "max");
    let kept = |cast: &ReadCast<'_>| {
        cast.whole() || cast.digits() || matches!(read.time(), Some((_, false)))
    };
    read.char_source().filter(|cast| extreme && kept(cast))
}

/// The cast around the SUM of a `numeric` without digits: the total is what has to fit, not each
/// value. The SUM in an average has no type of its own (`total`): fewer than 2^64 values add 19
/// digits to theirs.
pub fn total_cast(argument: &RowValue, total: Option<DecimalType>) -> Option<ReadCast<'_>> {
    let Some(ReadCast::Digits(field, own)) = read_column(argument)?.char_source() else {
        return None;
    };
    let longest = DecimalType {
        precision: own.precision + decimal_types::INT.precision,
        scale: own.scale,
    };
    Some(ReadCast::Digits(field, total.unwrap_or(longest)))
}

/// Whether a `count` takes an integer or a `numeric` without digits, or a DATETIME of fewer than six
/// places, as it is: it counts the same values, and for a `count_distinct` MySQL skips along an index
/// from one to the next.
pub fn counts_bare(
    column: &crate::_project::project_sql_emission_aggregation::AggregateValueColumn,
) -> bool {
    let read = column.argument.as_ref().and_then(read_column);
    let bare = |c: &StageColumn| {
        c.whole().is_some() || c.open_digits() || matches!(c.time(), Some((_, false)))
    };
    matches!(&*column.function, "count" | "count_distinct") && read.is_some_and(bare)
}

/// py: `_project/project_sql_emission_rows.py:6555`
pub fn scalar_read_realization(read: &Realization) -> std::sync::Arc<Realization> {
    std::sync::Arc::new(
        Realization::new(
            &read.tag,
            read.storage.clone(),
            crate::py::BoolOrStr::Bool(true),
            read.domain.clone(),
            read.proven_int_range,
        )
        .from_texts([read]),
    )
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
        let mut value = (**realization).clone();
        value.origins = (text_collation(realization).into_iter())
            .map(|name| {
                if ASCII_CASE.contains(&name) {
                    "C"
                } else {
                    name
                }
                .to_owned()
            })
            .collect();
        if carrier == kind {
            return Some(std::sync::Arc::new(value));
        }
        let mut storage = dict(&[("kind", carrier)]);
        if carrier == "my_varchar" {
            storage.insert(
                "length".to_owned(),
                realization.storage.get("length")?.clone(),
            );
        }
        value.storage = storage;
        return Some(std::sync::Arc::new(value));
    }
    if realization.tag == enums::TAG {
        return Some(enums::read(realization));
    }
    if matches!(&*realization.tag, "Timestamp" | "Instant") {
        // Each place more is a zero.
        let mut value = (**realization).clone();
        value.storage = match realization.storage.get("kind").and_then(str_of)? {
            "my_timestamp" => microseconds("my_datetime"),
            kind => microseconds(kind),
        };
        return Some(std::sync::Arc::new(value));
    }
    if realization.tag == "Decimal" && open_digits(&realization.storage) {
        // A read is checked against the digits that the shape promises.
        let mut value = (**realization).clone();
        for key in ["precision", "scale"] {
            (value.storage).insert(key.to_owned(), realization.domain.get(key)?.clone());
        }
        return Some(std::sync::Arc::new(value));
    }
    if realization.tag != "Int" {
        return Some(realization.clone());
    }
    // A read of a narrow integer is a BIGINT (`char_field`).
    let kind = realization.storage.get("kind").and_then(str_of);
    let (storage, bounds) = match kind.and_then(narrow_int) {
        Some((_, bounds)) => (dict(&[("kind", "my_bigint")]), bounds),
        None => (
            realization.storage.clone(),
            signed_range(&realization.storage)?,
        ),
    };
    Some(std::sync::Arc::new(Realization::new(
        &realization.tag,
        storage,
        realization.nullable.clone(),
        realization.domain.clone(),
        Some(bounds),
    )))
}

/// py: `_project/project_sql_emission_rows.py:6609`
/// Read the retained logical builtin name, `Enum` of an `enum`; never infer one.
pub fn value_tag(
    expression: &pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression,
) -> Option<String> {
    use pietto_semantic::semantic::model::ValueTypeKind;
    let value_type = expression.value_type();
    (value_type.kind == ValueTypeKind::Known)
        .then(|| enums::value_tag(&value_type.resolved_type))?
        .map(str::to_owned)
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
    // Both paths' fields carry their row-field evidence (`CompiledIRField.evidence`).
    let logical = match &field.field {
        crate::_project::project_sql_emission_ast::OrCompiled::Project(f) => {
            &f.evidence.resolved_type
        }
        crate::_project::project_sql_emission_ast::OrCompiled::Compiled(f) => {
            &f.evidence.resolved_type
        }
    };
    let tag = enums::field_tag(logical)?;
    let value = retained_json(&field.representation)?;
    let (storage, nullable, domain) = representation_parts(&value)?;
    source_realization(&std::sync::Arc::new(Realization::new(
        tag, storage, nullable, domain, None,
    )))
}

/// The cast in which a statement reads a column of a source.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ReadCast<'a> {
    /// A `char(n)` of PostgreSQL as a `text`.
    Text,
    /// A time of MySQL with six decimal places.
    Time,
    /// An `enum` as the text of its label.
    Label,
    /// A MySQL integer or `YEAR` as a `BIGINT`. An unsigned one fails in `x - 6` where the result is
    /// below 0, and a YEAR reads 24 beside it as 2024.
    Signed,
    /// The same of a `BIGINT UNSIGNED`, which fails for a value above 2^63 - 1, where CAST gives a
    /// negative number.
    Checked,
    /// PostgreSQL's `numeric` that states no digits as the Decimal of the field, or its total: one that
    /// these digits do not hold fails (`open_decimal_texts`), where CAST rounds it and keeps a NaN.
    Digits(
        &'a crate::_project::project_sql_emission_contract::BoundField,
        DecimalType,
    ),
}

impl ReadCast<'_> {
    /// Whether it is that of a `numeric` without digits.
    pub fn digits(self) -> bool {
        matches!(self, Self::Digits(..))
    }

    /// Whether it is that of an integer.
    pub fn whole(self) -> bool {
        matches!(self, Self::Signed | Self::Checked)
    }
    /// The cast in a guard's second value (`bare`), which never fails.
    pub fn under(self, bare: bool) -> Self {
        match self {
            Self::Checked if bare => Self::Signed,
            cast => cast,
        }
    }
}

/// MySQL's integer types, but for SMALLINT, INT and BIGINT, whose arithmetic is that of a BIGINT and
/// whose values each cast gives; with the least and the greatest value that a contract can state of a
/// column. Each read casts them (`char_field`).
pub const NARROW_INTS: &[(&str, (i64, i64))] = &[
    ("my_tinyint", (-128, 127)),
    ("my_mediumint", (-8_388_608, 8_388_607)),
    ("my_utinyint", (0, 255)),
    ("my_usmallint", (0, 65_535)),
    ("my_umediumint", (0, 16_777_215)),
    ("my_uint", (0, 4_294_967_295)),
    ("my_ubigint", (0, i64::MAX)),
    ("my_year", (0, 2155)),
];

/// The entry of a storage kind in `NARROW_INTS`.
pub fn narrow_int(kind: &str) -> Option<(&'static str, (i64, i64))> {
    NARROW_INTS.iter().find(|(name, _)| *name == kind).copied()
}

/// The least and the greatest value of a source column of an Int storage.
pub fn stored_range(storage: &Dict) -> Option<(i64, i64)> {
    let kind = crate::_project::project_sql_emission_contract::str_of(storage.get("kind")?)?;
    (narrow_int(kind).map(|(_, range)| range)).or_else(|| signed_range(storage))
}

/// The cast of each read of one field, if it has one. PostgreSQL's `char(n)` ignores its trailing spaces in a
/// comparison and keeps them in a result; `text` has none. MySQL looks an index up by the other side
/// of a comparison, which it rounds to the type of the column: a `DATETIME` of fewer than six places
/// would find another second, and a `TIMESTAMP` holds 1970 to 2038 alone. A `DATETIME(6)` holds each
/// value. It compares an ENUM by the letters of its own collation.
// server fault: rounded-index-key
pub fn char_field(
    field: &crate::_project::project_sql_emission_contract::BoundField,
) -> Option<ReadCast<'_>> {
    match declared_storage(field)?.as_str() {
        "pg_char" => Some(ReadCast::Text),
        "pg_numeric" => {
            let (storage, _, domain) =
                representation_parts(&retained_json(&field.representation)?)?;
            let [precision, scale] = ["precision", "scale"].map(|k| domain.get(k).and_then(int_of));
            let digits = DecimalType {
                precision: precision?,
                scale: scale?,
            };
            open_digits(&storage).then_some(ReadCast::Digits(field, digits))
        }
        "my_enum" => Some(ReadCast::Label),
        "my_ubigint" => Some(ReadCast::Checked),
        kind if narrow_int(kind).is_some() => Some(ReadCast::Signed),
        _ => narrow_time(field).map(|_| ReadCast::Time),
    }
}

/// The decimal places of the seconds of a MySQL column that does not hold each time, and whether it
/// is a `TIMESTAMP`; None for any other column.
fn narrow_time(
    field: &crate::_project::project_sql_emission_contract::BoundField,
) -> Option<(i64, bool)> {
    let (storage, _, _) = representation_parts(&retained_json(&field.representation)?)?;
    let kind = |kind| storage.get("kind").is_some_and(|k| str_is(k, kind));
    let places = storage.get("fractional_seconds").and_then(int_of)?;
    (kind("my_timestamp") || kind("my_datetime") && places < 6)
        .then(|| (places, kind("my_timestamp")))
}

/// The column that a value is.
fn read_column(value: &RowValue) -> Option<&StageColumn> {
    match value {
        RowValue::SQLStageReference(read) => Some(&*read.column),
        RowValue::SQLCapturedReference(read) => Some(&*read.column),
        _ => None,
    }
}

/// Whether a value is a column that `is None` reads as it is (`StageColumn::open_digits`).
pub fn open_column(value: &RowValue) -> bool {
    read_column(value).is_some_and(StageColumn::open_digits)
}

/// Whether a `numeric` without digits stands as it is beside `other` in a test: PostgreSQL compares
/// exact numbers by their values. A Float takes the value of the field.
fn beside_digits(other: &Realization) -> bool {
    matches!(&*other.tag, "Int" | "Decimal")
}

/// Whether an operation reads a `numeric` without digits as the Decimal of its field, which fails the
/// statement for a value that has other digits.
pub fn checks_digits(ast: &Ast, operation: &SQLOperation) -> bool {
    (operation.operands.iter().enumerate())
        .any(|(at, operand)| open_column(operand) && !whole_time(ast, operation, at, false))
}

/// The column of `narrow_time` that a value is.
fn time_column(value: &RowValue) -> Option<(i64, bool)> {
    read_column(value)?.time()
}

/// The least and the greatest value of the narrow integer column that a value is.
pub fn whole_range(value: &RowValue) -> Option<(i64, i64)> {
    Some(read_column(value)?.whole()?.1)
}

/// `holds_time` of a column and a value beside it; any other column holds what it is compared with.
pub fn time_held(ast: &Ast, column: &RowValue, value: &RowValue) -> bool {
    time_column(column).is_none_or(|of| holds_time(ast, of, value))
}

/// Whether the type of a column of `narrow_time` holds `value`: a time that the query writes, the
/// midnight of a `Date`, or a column of no more places.
fn holds_time(ast: &Ast, (places, stamp): (i64, bool), value: &RowValue) -> bool {
    use pietto_plan::_project::project_sql_emission_parameters::PyValue;
    use pietto_plan::py::SQLLiteralOrSQLParameter;
    use pietto_semantic::semantic::constants::_temporal;
    if let Some((others, other_stamp)) = time_column(value) {
        return others <= places && !stamp && !other_stamp;
    }
    if !stamp && realization_of(ast, value, "mysql").tag == "Date" {
        return true;
    }
    let time = match value {
        RowValue::SQLOperation(call) if call.original.callee_name() == Some("instant") => {
            call.operands.first()
        }
        value => Some(value),
    };
    let Some(RowValue::SQLAnchor(anchor)) = time else {
        return false;
    };
    let SQLLiteralOrSQLParameter::SQLLiteral(literal) = &anchor.operand else {
        return false;
    };
    let time = match &literal.value {
        PyValue::Datetime(time) => Some(*time),
        PyValue::Str(_) => (literal_text(ast, &RowValue::SQLAnchor(anchor.clone())))
            .and_then(|text| _temporal("Timestamp", &text))
            .and_then(|time| match PyValue::from(&time) {
                PyValue::Datetime(time) => Some(time),
                _ => None,
            }),
        _ => None,
    };
    let unit = 10_u32.pow(u32::try_from(6 - places).unwrap_or(6));
    time.is_some_and(|time| {
        time.microsecond % unit == 0 && (!stamp || (1971..2038).contains(&time.date.year))
    })
}

/// Whether a narrow integer column, of the storage `kind`, stands without its cast beside an Int:
/// MySQL compares every two integers by their values, but turns a constant beside a YEAR into a
/// year: 24 into 2024.
fn beside_whole(kind: &str, beside: Option<&str>, other: &Realization) -> bool {
    other.tag == "Int" && (kind != "my_year" || beside == Some(kind))
}

/// Whether the SQL holds the number `value`, one of the years that a YEAR has. A bound literal can be
/// another number when the statement runs.
fn written_year(value: &RowValue) -> bool {
    use pietto_plan::_project::project_sql_emission_parameters::PyValue;
    use pietto_plan::py::SQLLiteralOrSQLParameter;
    let RowValue::SQLAnchor(anchor) = value else {
        return false;
    };
    let SQLLiteralOrSQLParameter::SQLLiteral(literal) = &anchor.operand else {
        return false;
    };
    let years = pyvalue::PyInt::from(1901)..=pyvalue::PyInt::from(2155);
    matches!(&literal.value, PyValue::Int(year) if years.contains(year))
}

/// Which of the value and the column of `x in relation` stand without their casts (`beside_whole`,
/// `beside_digits`).
pub fn whole_members(ast: &Ast, operand: &RowValue, target: &SQLBlockTarget) -> [bool; 2] {
    let Some((_, column)) = block_read_column(target) else {
        return [false; 2];
    };
    let open = [
        open_column(operand),
        block_char_source(target, 0).is_some_and(ReadCast::digits),
    ];
    if open.contains(&true) {
        let value = realization_of(ast, operand, "postgres");
        return [
            open[0] && beside_digits(&column),
            open[1] && beside_digits(&value),
        ];
    }
    let value = realization_of(ast, operand, "mysql");
    let kinds = [
        (read_column(operand).and_then(StageColumn::whole)).map(|(kind, _)| kind),
        block_whole(target),
    ];
    let bare = |at: usize, other| {
        kinds[at].is_some_and(|kind: &str| beside_whole(kind, kinds[1 - at], other))
    };
    [bare(0, &column), bare(1, &value)]
}

/// The storage of the narrow integer that is the one column of `target`.
fn block_whole(target: &SQLBlockTarget) -> Option<&'static str> {
    if target.source.is_none() {
        let (_, read) = *unit_outputs(target_unit(target)).first()?;
        return Some(read.whole()?.0);
    }
    let [field] = source_fields(target)? else {
        return None;
    };
    Some(narrow_int(&declared_storage(field)?)?.0)
}

/// Whether each side of an equality of two columns stands without its cast (`beside_whole`,
/// `beside_digits`).
pub fn whole_sides(left: &StageColumn, right: &StageColumn) -> [bool; 2] {
    let bare = |column: &StageColumn, other: &StageColumn| {
        let beside = other.whole().map(|(kind, _)| kind);
        column.open_digits() && beside_digits(other.realization())
            || (column.whole())
                .is_some_and(|(kind, _)| beside_whole(kind, beside, other.realization()))
    };
    [bare(left, right), bare(right, left)]
}

/// Whether a test reads the column at `position` without the cast of `char_field`, so that an index
/// serves it: in a null test, an integer beside Ints (`beside_whole`), a `numeric` without digits
/// beside exact numbers (`beside_digits`), a time beside values that the
/// column's type holds, and a DATETIME also in a comparison by order, as a bound of a range, in an `in` of several options and in the forms of
/// `time_test`, whose operands are `keyed`. MySQL rounds the bounds of an index range too, but tests
/// the rows again; no `Timestamp` is so late that it would leave the year 9999. An ENUM stands so
/// beside labels (`enums::beside_labels`).
pub fn whole_time(ast: &Ast, value: &SQLOperation, position: usize, keyed: bool) -> bool {
    let operands = &value.operands;
    let mut others = (operands.iter().enumerate()).filter(|(at, _)| *at != position);
    let column = operands.get(position).and_then(read_column);
    let test = matches!(
        &*value.kind,
        "comparison" | "membership" | "between" | "null_test"
    );
    if column.is_some_and(StageColumn::open_digits) {
        return test
            && others.all(|(_, other)| beside_digits(&realization_of(ast, other, "postgres")));
    }
    if let Some((kind, _)) = column.and_then(StageColumn::whole) {
        // Of an `in` of several options, one of them a column, MySQL compares the 64 bits, so -1 is
        // 2^64 - 1. No other unsigned type has a value with the bits of a negative one.
        // server fault: in-list-without-signs
        let bits = kind == "my_ubigint" && value.kind == "membership" && operands.len() > 2;
        if bits && (position > 0 || operands.iter().skip(1).any(_reads_row)) {
            return false;
        }
        return test
            && others.all(|(_, other)| {
                let beside = read_column(other).and_then(StageColumn::whole);
                let value = realization_of(ast, other, "mysql");
                beside_whole(kind, beside.map(|(kind, _)| kind), &value)
                    || kind == "my_year" && written_year(other)
            });
    }
    let Some(of) = operands.get(position).and_then(time_column) else {
        return enums::beside_labels(value, position);
    };
    let tested_again = match value.kind.as_str() {
        "comparison" => matches!(value.original.operator(ast), Some("<" | "<=" | ">" | ">=")),
        "membership" => operands.len() > 2,
        "between" => position > 0,
        _ => false,
    };
    !of.1 && (keyed || tested_again) || others.all(|(_, other)| holds_time(ast, of, other))
}

/// Whether an operation checks the column at `position` (`checked`).
pub fn checks_column(ast: &Ast, value: &SQLOperation, position: usize) -> bool {
    let read = value.operands.get(position).and_then(read_column);
    read.is_some_and(checked) && !whole_time(ast, value, position, false)
}

/// Whether a read checks the range of an Int or the digits of a Decimal.
pub fn checked(column: &StageColumn) -> bool {
    matches!(
        column.char_source(),
        Some(ReadCast::Checked | ReadCast::Digits(..))
    )
}

/// The form of an equality or a range that compares a DATETIME column with a time that its type may
/// not hold, for a place where rows are `kept`; `Plain` for any other test. MySQL rounds that time to
/// look it up in an index over the column, and drops the test of an equality, as it reads a BETWEEN
/// of two equal constants.
// server fault: rounded-index-key
pub fn time_test(ast: &Ast, value: &SQLOperation, kept: Kept) -> ZeroTest {
    let operands = value.operands.as_slice();
    let negated = match (value.kind.as_str(), value.original.operator(ast)) {
        ("comparison", Some("==")) => false,
        ("comparison", Some("!=")) => true,
        ("membership", _) if operands.len() == 2 => value.original.negated(ast),
        ("between", _) => false,
        _ => return ZeroTest::Plain,
    };
    let rounds = |at: usize| {
        (operands.get(at).and_then(time_column)).is_some_and(|(_, stamp)| !stamp)
            && !whole_time(ast, value, at, false)
    };
    if kept != if negated { Kept::False } else { Kept::True } {
        return ZeroTest::Plain;
    }
    match (value.kind.as_str(), operands) {
        ("between", _) if rounds(0) => ZeroTest::Bounds,
        ("between", _) => ZeroTest::Plain,
        (_, [_, other]) if rounds(0) && !_reads_row(other) => ZeroTest::Listed { reversed: false },
        (_, [other, _]) if rounds(1) && !_reads_row(other) => ZeroTest::Listed { reversed: true },
        ("comparison", _)
            if !negated && (rounds(0) || rounds(1)) && operand_places(operands).is_some() =>
        {
            ZeroTest::Twice
        }
        _ => ZeroTest::Plain,
    }
}

/// The decimal places of the seconds of two DATETIME columns, of which one is of `narrow_time`; None
/// beside a TIMESTAMP, which each read casts.
pub fn time_places(left: &StageColumn, right: &StageColumn) -> Option<[i64; 2]> {
    let of = [left.time(), right.time()];
    (of.iter().any(Option::is_some) && !of.iter().flatten().any(|(_, stamp)| *stamp))
        .then(|| of.map(|of| of.map_or(6, |(places, _)| places)))
}

/// Whether the column `side` of two of these `time_places` holds each value of the other one.
pub fn holds_other(places: Option<[i64; 2]>, side: usize) -> bool {
    places.is_some_and(|places| places[side] >= places[1 - side])
}

/// `time_places` of the operands of `ZeroTest::Twice`.
pub fn operand_places(operands: &[RowValue]) -> Option<[i64; 2]> {
    let [left, right] = operands else { return None };
    let column = |value: &RowValue| match value {
        RowValue::SQLStageReference(read) => Some(read.column.clone()),
        RowValue::SQLCapturedReference(read) => Some(read.column.clone()),
        _ => None,
    };
    time_places(&*column(left)?, &*column(right)?)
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

/// Whether a source column needs a COLLATE to compare or order by code points. A statement that
/// reads its sources in CTEs of their own writes it there; MySQL's cast of a `char_column` ends in
/// one.
pub fn collated_column(
    source: &crate::_project::project_sql_emission_contract::BoundSource,
    column: &str,
) -> bool {
    (source.fields.iter().filter(|field| field.column == column)).any(|field| {
        declared_storage(field).as_deref() != Some("my_char")
            && field_realization(field).is_some_and(|real| own_collation(&real))
    })
}

/// Whether a storage is that of a `numeric` which states no digits.
pub fn open_digits(storage: &Dict) -> bool {
    storage
        .get("kind")
        .is_some_and(|kind| str_is(kind, "pg_numeric"))
        && matches!(storage.get("precision"), Some(pyvalue::json::Value::Null))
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
// server fault: char-key-without-its-end
pub fn char_sources(
    family: &str,
    sources: &[std::sync::Arc<crate::_project::project_sql_emission_contract::BoundSource>],
) -> bool {
    family == "mysql"
        && (sources.iter().flat_map(|source| &source.fields))
            .any(|field| declared_storage(field).as_deref() == Some("my_char"))
}

/// Whether each Text column of the sources of a PostgreSQL statement has the very collation that
/// `binary_collate` names, so that an index over it serves a comparison with such a value.
pub fn binary_sources(
    sources: &[std::sync::Arc<crate::_project::project_sql_emission_contract::BoundSource>],
) -> bool {
    (sources.iter().flat_map(|source| &source.fields))
        .filter_map(|field| field_realization(field))
        .all(|real| text_collation(&real).is_none_or(|name| name == "C"))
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
// server fault: char-key-without-its-end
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
    use pietto_semantic::semantic::model::{EffectiveNullability, ValueTypeKind};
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
            let tag = enums::value_tag(&value_type.resolved_type).filter(|_| {
                value_type.kind == ValueTypeKind::Known
                    && value_type.nullability == EffectiveNullability::Nullable
            });
            let Some(tag) = tag else {
                return Err(Raised::new(
                    "ValueError",
                    "compiled typed NULL requires a known nullable builtin",
                ));
            };
            let typed_null = || dict(&[("kind", "typed_null")]);
            return Ok(realized(
                tag,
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
            if let Some(of) = &anchor.label {
                let never = crate::py::BoolOrStr::Bool(false);
                return Ok(realized(
                    enums::TAG,
                    of.storage.clone(),
                    &never,
                    of.domain.clone(),
                ));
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
            let written = n.decimal_unlimited();
            let n: i64 = (written.parse())
                .map_err(|_| Raised::value_error("integer literal outside its storage"))?;
            let any = (original.value_type())
                .is_some_and(|value_type| counts_as_any_int(value_type, &written));
            Some(if any { (i64::MIN, i64::MAX) } else { (n, n) })
        }
        _ => None,
    };
    let mut realization = Realization::new(tag, storage, nullable, domain, proven);
    realization.varies = matches!(
        parameters::value_nodes(&constant).last(),
        Some(parameters::ValueNode::SQLParameter(_))
    );
    Ok(std::sync::Arc::new(realization))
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
/// `domain.get(key)` for encoding, collation and padding (`None` for a missing key or None):
/// the profile that SQL compares the value in. For a column whose contract declares another
/// collation of its character set that is the binary one, which `text_collates` writes.
pub fn _text_domain(realization: &Realization) -> [Option<&pyvalue::json::Value>; 3] {
    static PROFILES: std::sync::LazyLock<Vec<[pyvalue::json::Value; 3]>> =
        std::sync::LazyLock::new(|| {
            let profile = |(_, p): &(&str, &[&str])| [p[0], p[1], p[2]].map(str_value);
            TEXT_PROFILE.iter().map(profile).collect()
        });
    let declared = ["encoding", "collation", "padding"].map(|key| get(&realization.domain, key));
    match text_family(&realization.domain) {
        Some(family) => PROFILES[family].each_ref().map(Some),
        None => declared,
    }
}

/// The collations of PostgreSQL and of MySQL that compare and order Text by its code points
/// (`docs/project-package.md`).
pub const BINARY_COLLATIONS: [&[&str]; 2] = [
    &["C", "POSIX", "ucs_basic", "pg_c_utf8"],
    &["utf8mb4_0900_bin"],
];

/// Those of them under which PostgreSQL's `lower` and `upper` change ASCII letters alone.
const ASCII_CASE: &[&str] = &["C", "POSIX", "ucs_basic"];

/// The collation that PostgreSQL's `lower` and `upper` of this Text have to name: the one of the
/// column that it comes from, where its own SQL no longer has it.
pub fn case_collation<'a>(family: &str, value: &'a Realization) -> Option<&'a str> {
    let origin = value.origins.first().filter(|_| family == "postgres")?;
    (origin != "C" && text_collation(value) != Some(origin)).then_some(origin)
}

/// The position in `TEXT_PROFILE` of the family whose Text column this domain describes.
fn text_family(domain: &Dict) -> Option<usize> {
    let [encoding, collation, padding] =
        ["encoding", "collation", "padding"].map(|key| get(domain, key));
    let (encoding, collation, padding) = (encoding?, collation?, padding?);
    let family = (TEXT_PROFILE.iter()).position(|(_, p)| str_is(encoding, p[0]))?;
    let pyvalue::json::Value::Str(name) = collation else {
        return None;
    };
    let name = name.as_str()?;
    let binary = BINARY_COLLATIONS[family].contains(&name);
    // As the catalog spells it: the check statement compares it without letter case and trailing
    // blanks on MySQL, the execution route byte for byte.
    let known = if family == 0 {
        !name.is_empty()
    } else {
        name.starts_with("utf8mb4_")
            && (name.bytes()).all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_'))
    };
    // Only a MySQL collation pads.
    let padded =
        str_is(padding, "NO PAD") || family == 1 && !binary && str_is(padding, "PAD SPACE");
    (known && padded).then_some(family)
}

/// Whether a contract's Text domain names a collation of the family's character set.
pub fn declared_text(family: &str, domain: &Dict) -> bool {
    text_family(domain).is_some_and(|position| TEXT_PROFILE[position].0 == family)
}

/// The collation that a Text value's own SQL has.
pub fn text_collation(realization: &Realization) -> Option<&str> {
    match get(&realization.domain, "collation") {
        Some(pyvalue::json::Value::Str(name)) if realization.tag == "Text" => name.as_str(),
        _ => None,
    }
}

/// Whether a key of this value needs a COLLATE to compare or order by code points.
pub fn own_collation(realization: &Realization) -> bool {
    text_collation(realization)
        .zip(text_family(&realization.domain))
        .is_some_and(|(name, family)| !BINARY_COLLATIONS[family].contains(&name))
}

/// The COLLATE that makes a target compare Text by its code points.
pub fn binary_collate(family: &str) -> &'static str {
    if family == "mysql" {
        " COLLATE utf8mb4_0900_bin"
    } else {
        " COLLATE \"C\""
    }
}

/// What an operation does with its Text operands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextUse {
    /// `==`, `!=`, `in`, JOIN keys and what tests a part of a Text for equality.
    Equal,
    /// `<`, `<=`, `>`, `>=`, `between`, `like` and `matches`.
    Order,
    /// One result of several values, such as `concat` or a conditional.
    Mix,
    /// The result of `string_agg`, which has the binary collation.
    Join,
}

/// Which Text operands take `binary_collate`. `None` is an operand that has one in its SQL
/// already, a literal or a parameter, or is no Text; where only one operand has none, the
/// others' decides. A MySQL equality compares by the collation of its operands, as an order does,
/// and one that both have needs no COLLATE: under it a column joins no key of a relation that MySQL
/// stores, and no other equality of the same value. PostgreSQL's deterministic collations agree
/// about equality, but it refuses (42P22) to choose between two.
pub fn text_collates(family: &str, r#use: TextUse, operands: &[Option<&Realization>]) -> Vec<bool> {
    let own = |r: &&Realization| text_collation(r).is_some();
    let columns: Vec<_> = operands.iter().flatten().copied().filter(own).collect();
    let name = |r: &Realization| text_collation(r).map(str::to_owned);
    let mixed = columns
        .windows(2)
        .any(|pair| name(pair[0]) != name(pair[1]));
    let canonical = if family == "mysql" {
        "utf8mb4_0900_bin"
    } else {
        "C"
    };
    let takes = |r: &Realization| match (family, r#use) {
        ("mysql", TextUse::Equal) | (_, TextUse::Order) if own_collation(r) => true,
        (_, TextUse::Join) => text_collation(r) != Some(canonical),
        _ => mixed && text_collation(r) != Some(canonical),
    };
    operands
        .iter()
        .map(|operand| {
            columns.len() > 1 && operand.is_some_and(|r| text_collation(r).is_some() && takes(r))
        })
        .collect()
}

/// Whether the column of one operand of a set takes `binary_collate`: where the set compares its
/// rows (`compares`), a column of another collation, and one that differs from the other `inputs`.
pub fn set_collates(
    family: &str,
    compares: bool,
    column: Option<&Realization>,
    inputs: &[Option<&Realization>],
) -> bool {
    let canonical = if family == "mysql" {
        "utf8mb4_0900_bin"
    } else {
        "C"
    };
    column.is_some_and(|column| {
        let name = text_collation(column);
        compares && own_collation(column)
            || name.is_some_and(|name| name != canonical)
                && inputs
                    .iter()
                    .flatten()
                    .any(|input| text_collation(input) != name)
    })
}

/// The operands of one operation, as `text_collates` reads them.
pub fn text_operands(
    ast: &Ast,
    family: &str,
    operands: &[RowValue],
) -> Vec<Option<std::sync::Arc<Realization>>> {
    let written = |value: &RowValue| {
        matches!(
            value,
            RowValue::SQLNull(_)
                | RowValue::SQLAnchor(_)
                | RowValue::SQLUnary(_)
                | RowValue::SQLParameterRead(_)
        )
    };
    operands
        .iter()
        .map(|value| (!written(value)).then(|| realization_of(ast, value, family)))
        .collect()
}

/// Whether the literal or parameter at `position` stands without the binary COLLATE on PostgreSQL,
/// which would shut out an index of the column beside it: every other value of the comparison has a
/// collation of its own SQL, and an order is by code points under it. Equality is so under each.
pub fn plain_text(ast: &Ast, family: &str, operation: &SQLOperation, position: usize) -> bool {
    let ordered = match (operation.kind.as_str(), operation.original.operator(ast)) {
        ("membership", _) | ("comparison", Some("==" | "!=")) => false,
        ("between", _) | ("comparison", Some("<" | "<=" | ">" | ">=")) => true,
        _ => return false,
    };
    if family != "postgres" {
        return false;
    }
    let operands = text_operands(ast, family, &operation.operands);
    let gives = |value: &std::sync::Arc<Realization>| {
        text_collation(value).is_some() && !(ordered && own_collation(value))
    };
    operands.get(position).is_some_and(Option::is_none)
        && operands.iter().any(Option::is_some)
        && operands.iter().flatten().all(gives)
}

/// The close of a constant, without its COLLATE where it is a `plain_text`.
pub fn uncollated(suffix: &str, plain: bool) -> &str {
    let bare = suffix.strip_suffix(binary_collate("postgres"));
    bare.filter(|_| plain).unwrap_or(suffix)
}

/// `text_collates` of the operands of one operation.
pub fn operand_collates(
    ast: &Ast,
    family: &str,
    r#use: TextUse,
    operands: &[RowValue],
) -> Vec<bool> {
    let realizations = text_operands(ast, family, operands);
    let realizations: Vec<_> = realizations.iter().map(Option::as_deref).collect();
    text_collates(family, r#use, &realizations)
}

/// A Text result of these values with the collation that its SQL has: the one of the values that
/// have a collation, or the binary one where they differ or a literal decides.
fn collated_result(
    result: std::sync::Arc<Realization>,
    values: &[std::sync::Arc<Realization>],
) -> std::sync::Arc<Realization> {
    let origins = values.iter().map(|value| &**value);
    let result = std::sync::Arc::new((*result).clone().from_texts(origins));
    let mut texts = (values.iter()).filter(|value| text_collation(value).is_some());
    let Some(first) = texts.next() else {
        return result;
    };
    if texts.any(|value| text_collation(value) != text_collation(first)) {
        return result;
    }
    let mut collated = (*result).clone();
    for key in ["collation", "padding"] {
        if let Some(value) = get(&first.domain, key) {
            collated.domain.insert(key.to_owned(), value.clone());
        }
    }
    std::sync::Arc::new(collated)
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
    let mut domain = domain.clone();
    for (key, text) in ["collation", "padding"]
        .iter()
        .zip(&expected.unwrap_or_default()[1..])
    {
        domain.insert((*key).to_owned(), str_value(text));
    }
    let storage = storages.into_iter().next_back()?;
    let mut realization = Realization::new("Text", storage, nullable.clone(), domain, None);
    realization.binding = true;
    realization.obligation = Some(TEXT_WIDTH_OBLIGATION.to_owned());
    Some(waiting(realization, value.proven_most))
}

/// `text`, whose width waits for a binding and is at least `most`: past a `VARCHAR` it is a `TEXT`.
fn waiting(mut text: Realization, most: Option<i128>) -> std::sync::Arc<Realization> {
    text.proven_most = most;
    if most > Some(MYSQL_VARCHAR_CHARACTERS) && text.storage.contains_key("length") {
        text.storage = dict(&[("kind", "my_utf8mb4_text")]);
    }
    std::sync::Arc::new(text)
}

/// The most characters of a Text or the greatest number of an Int in the query itself, where a
/// header parameter has no characters and is no number.
pub fn written_most(value: &Realization) -> Option<i128> {
    value.proven_most.or_else(|| match value.tag.as_str() {
        _ if value.binding => Some(0),
        "Int" => proven_int_bounds(value).map(|(_, most)| most.into()),
        _ => get(&value.domain, "max_characters").and_then(int_wide),
    })
}

/// `result`, one of the Texts `branches`: while its width waits for a binding, it can still be as
/// wide as the widest branch that waits for none.
fn _of_branches(
    result: Option<std::sync::Arc<Realization>>,
    branches: &[std::sync::Arc<Realization>],
) -> Option<std::sync::Arc<Realization>> {
    let result = result?;
    if !result.binding {
        return Some(result);
    }
    let most = (branches.iter()).filter_map(|branch| written_most(branch));
    Some(waiting((*result).clone(), most.max()))
}

/// The Text result of a call whose width the binding of a header parameter fixes: at least `most`
/// characters.
pub(super) fn deferred_text(
    family: &str,
    value: &Realization,
    nullable: &crate::py::BoolOrStr,
    most: Option<i128>,
) -> Option<std::sync::Arc<Realization>> {
    let mut open = value.clone();
    open.binding = true;
    open.proven_most = most;
    for map in [&mut open.domain, &mut open.storage] {
        for key in ["max_characters", "length"] {
            if let Some(width) = map.get_mut(key) {
                *width = pyvalue::json::Value::Null;
            }
        }
    }
    let profile = TEXT_PROFILE.iter().find(|(f, _)| *f == family)?.1;
    _binding_text_result(family, &open, nullable, Some(profile))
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
        realization.proven_most = binding.then(|| written_most(value)).flatten();
        return Some(std::sync::Arc::new(realization).varying(values));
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
    let mut checked = (*checked).clone();
    checked.binding = binding;
    let most = (bounds.iter()).filter_map(|(value, _)| written_most(value));
    checked.proven_most = most.max().filter(|_| binding);
    Some(std::sync::Arc::new(checked).varying(values))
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

/// The operand positions in the order that the SQL writes them, and whether it wrote each before:
/// the SQL of these calls repeats one. The order holds for an operand that holds a placeholder,
/// which MySQL's `lpad` reads once, from its derived table; `form` is 1 where a constant gives
/// the width of a `lpad`, which PostgreSQL then casts without a guard, or the week as the unit of a
/// `date_trunc` of a value that holds a placeholder, the one unit with a guard, and how often an
/// `instant` in a named zone reads its time again.
pub fn written_operand_order(
    family: &str,
    kind: &str,
    callee: Option<&str>,
    tag: &str,
    count: usize,
    form: usize,
) -> Vec<(usize, bool)> {
    let mysql = family == "mysql";
    let constant = form == 1;
    let order = match (callee, count) {
        (Some("starts_with" | "ends_with"), 2) => vec![0, 1, 1],
        (Some("lpad"), 3) if mysql => vec![2, 0, 1],
        (Some("lpad"), 3) if constant => vec![0, 1, 0, 0, 1, 2],
        (Some("lpad"), 3) => vec![0, 1, 0, 0, 1, 1, 0, 1, 0, 1, 2],
        (Some("date_trunc"), 2) if constant && mysql => vec![0, 1, 1],
        (Some("date_trunc"), 2) if constant => vec![1, 1, 0, 1],
        (Some("months_between"), 2) if mysql => vec![1, 0, 0, 1, 0, 1],
        (Some("months_between"), 2) => vec![1, 0, 1, 0, 0, 1, 0, 1, 0, 1],
        (Some("add_months"), 2) if mysql && tag == "Timestamp" => vec![0, 1, 0, 0, 1],
        (Some("add_months"), 2) if tag == "Timestamp" => vec![0, 1, 0, 1, 1, 0, 1, 1],
        (Some("add_months"), 2) if mysql => vec![1, 1, 1, 0, 1, 1],
        (Some("add_months"), 2) => vec![0, 1, 1],
        (Some("round"), 1) if tag == "Float" => vec![0; 5],
        (Some("instant"), _) => (0..count).chain(std::iter::repeat_n(0, form)).collect(),
        _ => rendered_operand_order(kind, count),
    };
    let again = |at: usize| order[..at].contains(&order[at]);
    (0..order.len()).map(|at| (order[at], again(at))).collect()
}

/// The `form` of `written_operand_order` for the operands of a call.
pub fn written_form(ast: &Ast, callee: Option<&str>, operands: &[RowValue]) -> usize {
    match (callee, operands) {
        (Some("date_trunc"), [unit, value]) => {
            usize::from(holds_placeholder(value) && week_unit(&_static_literal_value(ast, unit)))
        }
        (Some(name @ "instant"), _) => {
            durations::zoned(ast, name, operands).map_or(0, |zoned| zoned.reads() - 1)
        }
        _ => usize::from(constant_width(operands)),
    }
}

/// Whether a constant is the width among the operands of a `lpad`.
pub fn constant_width(operands: &[RowValue]) -> bool {
    operands
        .get(1)
        .is_some_and(|width| constant_of(width).is_some())
}

/// The characters that the cast around MySQL's CONCAT or REPLACE keeps: its operands' widths, or,
/// where a placeholder or a slot can `vary` one of them, the widest of the storage that the query
/// itself needs. A binding, whose statement is the query's, has that cast too (`cast_text`).
pub fn mysql_cast_width(value: &SQLOperation, vary: bool) -> Option<i128> {
    let written = written_most(&value.realization)
        .filter(|width| (0..=MYSQL_PACKET_CHARACTERS).contains(width))?;
    let vary = vary
        || value.realization.proven_most.is_some()
        || value.operands.iter().any(reads_placeholder);
    Some(if vary { widest_cast(written) } else { written })
}

/// The characters of the widest storage of a Text of `width` characters.
fn widest_cast(width: i128) -> i128 {
    if width <= MYSQL_VARCHAR_CHARACTERS {
        MYSQL_VARCHAR_CHARACTERS
    } else {
        MYSQL_PACKET_CHARACTERS
    }
}

/// The Text of a MySQL `concat` or `replace` in a binding, where the query itself has `written`
/// characters: None for one that the cast of the query cuts, and a `TEXT` where that cast gives one.
pub fn cast_text(
    text: &std::sync::Arc<Realization>,
    written: i128,
) -> Option<std::sync::Arc<Realization>> {
    let width = get(&text.domain, "max_characters").and_then(int_wide)?;
    if width == written {
        return Some(text.clone());
    }
    let most = if written > MYSQL_VARCHAR_CHARACTERS {
        width.max(written)
    } else {
        width
    };
    let cast = _text_result("mysql", text, &text.nullable, Some(&wide_value(most)))
        .filter(|_| width <= widest_cast(written))?;
    let mut cast = (*cast).clone().from_texts([&**text]);
    cast.proven_most = Some(written);
    Some(std::sync::Arc::new(cast))
}

/// Whether `value` reads a column that an earlier stage computes, so that a slot there can change
/// its width or its range: any column but a source's and a literal of the SQL.
pub fn reads_computed_column(ast: &Ast, value: &RowValue) -> bool {
    value_nodes(value).iter().any(|node| match node {
        RowValue::SQLStageReference(read) => {
            let source = read.column.field.is_some() && read.column.source_port.is_some();
            !source && written_literal_value(ast, node).is_none()
        }
        RowValue::SQLCapturedReference(_)
        | RowValue::SQLBlockRead(_)
        | RowValue::SQLListOperation(_) => true,
        _ => false,
    })
}

/// Whether the SQL of `value` holds a placeholder, which each writing of it binds again: one of
/// its own, or one in a capturing let that it reads.
pub fn holds_placeholder(value: &RowValue) -> bool {
    use crate::_project::project_sql_emission_ast::{Producer, inline_body, inline_values};
    reads_placeholder(value)
        || value_nodes(value).iter().any(|node| {
            matches!(node, RowValue::SQLBlockRead(read)
                if matches!(&read.target.producer, Producer::Unit(unit)
                    if inline_body(unit) && inline_values(unit).iter().any(holds_placeholder)))
        })
}

/// Whether a placeholder is a node of `value` itself, outside every let that it reads.
pub fn reads_placeholder(value: &RowValue) -> bool {
    use pietto_plan::_project::project_sql_emission_parameters::{
        ValueNode, value_nodes as leaves,
    };
    value_nodes(value).iter().any(|node| match node {
        RowValue::SQLParameterRead(_) => true,
        RowValue::SQLAnchor(_) | RowValue::SQLUnary(_) => constant_of(node)
            .is_some_and(|chain| matches!(leaves(&chain).last(), Some(ValueNode::SQLParameter(_)))),
        _ => false,
    })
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
    _tree_nodes(plan, reference, None)
}

/// py: `_project/project_sql_emission_rows.py:7017`
/// Preorder original nodes in the order the SQL renderer visits them.
pub fn rendered_tree_nodes(
    ast: &Ast,
    plan: &pietto_plan::_project::project_sql_plan::ProjectSQLPlan,
    family: &str,
    reference: &std::sync::Arc<pietto_plan::_project::project_sql_plan::ProjectSQLPlanRef>,
    let_size: LetSize,
) -> Result<
    Vec<pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression>,
    pietto_plan::_project::project_sql_plan::Raised,
> {
    _tree_nodes(plan, reference, Some((ast, family, let_size)))
}

/// The callee and the arguments of a call, in a row expression or in an aggregate's argument.
fn call_of(
    expression: &pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression,
) -> Option<(&str, &[std::sync::Arc<ProjectSQLPlanRef>])> {
    use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression as E;
    match expression {
        E::ProjectSQLScalarCall(e) => Some((&e.callee_symbol.name, &e.arguments)),
        E::ProjectSQLAggregateArgumentCall(e) => Some((&e.callee_symbol.name, &e.arguments)),
        _ => None,
    }
}

/// Whether a plan node is a literal, or signs over one.
fn plan_constant(plan: &ProjectSQLPlan, reference: &std::sync::Arc<ProjectSQLPlanRef>) -> bool {
    match _planned(plan, reference) {
        Some(PlanExpr::ProjectSQLLiteral(_) | PlanExpr::ProjectSQLBoundLiteral(_)) => true,
        Some(PlanExpr::ProjectSQLUnary(sign)) => plan_constant(plan, &sign.operand),
        _ => false,
    }
}

/// Whether a plan node is the literal that names the week.
fn plan_week(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    reference: &std::sync::Arc<ProjectSQLPlanRef>,
) -> bool {
    let literal = match _planned(plan, reference) {
        Some(PlanExpr::ProjectSQLLiteral(literal)) => &literal.expression,
        Some(PlanExpr::ProjectSQLBoundLiteral(literal)) => &literal.expression,
        _ => return false,
    };
    matches!(&ast.get(*literal).value, pietto_ast::ast_nodes::LiteralValue::Str(unit) if &**unit == "week")
}

/// The text of a literal, also of one that a `let` names.
fn plan_text<'a>(
    ast: &'a Ast,
    plan: &ProjectSQLPlan,
    reference: &std::sync::Arc<ProjectSQLPlanRef>,
) -> Option<&'a str> {
    let node = _planned(plan, reference)?;
    let literal = match node {
        PlanExpr::ProjectSQLLiteral(literal) => &literal.expression,
        PlanExpr::ProjectSQLBoundLiteral(literal) => &literal.expression,
        _ => {
            let mut port = node.port()?;
            for _ in 0..=plan.stage_ports.len() {
                if let Some(value) = plan.let_values.iter().find(|value| value.port == *port) {
                    return plan_text(ast, plan, &value.expression);
                }
                port = &(plan.stage_ports.iter())
                    .find(|stage| stage.r#ref == *port)?
                    .source;
            }
            return None;
        }
    };
    match &ast.get(*literal).value {
        pietto_ast::ast_nodes::LiteralValue::Str(text) => Some(text),
        _ => None,
    }
}

/// The named zones but `"UTC"` in which the statement of `plan` converts, each once.
pub fn converted_zones<'a>(ast: &'a Ast, plan: &ProjectSQLPlan) -> Vec<&'a str> {
    let read = pietto_plan::_project::project_sql_plan_reads::read_values(plan);
    let mut zones = Vec::new();
    for expression in (plan.expressions.iter()).filter(|e| read.contains(e.r#ref())) {
        if let Some(("local" | "instant", [_, zone, ..])) = call_of(expression)
            && let Some(zone) = plan_text(ast, plan, zone).filter(|zone| *zone != "UTC")
            && !zones.contains(&zone)
        {
            zones.push(zone);
        }
    }
    zones
}

/// The operands of one plan node in the order that the SQL writes them, and whether it wrote
/// each before.
fn written_children(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    family: &str,
    expression: &pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression,
) -> Vec<(std::sync::Arc<ProjectSQLPlanRef>, bool)> {
    if let Some((callee, arguments)) = call_of(expression) {
        let tag = value_tag(expression).unwrap_or_default();
        let form = match (callee, arguments) {
            ("lpad", [_, width, _]) => usize::from(plan_constant(plan, width)),
            ("date_trunc", [unit, _]) => usize::from(plan_week(ast, plan, unit)),
            ("instant", [_, zone, policy @ ..]) => {
                let policy = policy
                    .first()
                    .and_then(|policy| plan_text(ast, plan, policy));
                (plan_text(ast, plan, zone))
                    .and_then(|zone| Zoned::new(callee, zone, policy))
                    .map_or(0, |zoned| zoned.reads() - 1)
            }
            _ => 0,
        };
        let count = arguments.len();
        return written_operand_order(family, "scalar_call", Some(callee), &tag, count, form)
            .into_iter()
            .map(|(position, again)| (arguments[position].clone(), again))
            .collect();
    }
    read_children(expression)
}

/// `written_children` of a node that is no call: its SQL writes each operand once.
fn read_children(
    expression: &pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression,
) -> Vec<(std::sync::Arc<ProjectSQLPlanRef>, bool)> {
    use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression as E;
    let fields = match expression {
        E::ProjectSQLListOperation(e) => e.body.iter().chain(&e.condition).cloned().collect(),
        _ => child_fields(expression),
    };
    let kind = if matches!(expression, E::ProjectSQLConditional(_)) {
        "conditional"
    } else {
        ""
    };
    rendered_operand_order(kind, fields.len())
        .into_iter()
        .map(|i| (fields[i].clone(), false))
        .collect()
}

/// What the SQL writes of one authored tree and of the capturing lets that it reads: the
/// placeholders, and the nodes that it writes again. Counted before the tree is walked in
/// rendering order, because each call that repeats an argument multiplies both.
#[derive(Clone, Copy, Default)]
pub struct WrittenSize {
    pub placeholders: i64,
    pub repeated: i64,
    pub nodes: i64,
}
impl WrittenSize {
    pub fn add(&mut self, other: Self) {
        self.placeholders = self.placeholders.saturating_add(other.placeholders);
        self.repeated = self.repeated.saturating_add(other.repeated);
        self.nodes = self.nodes.saturating_add(other.nodes);
    }
}

/// The size of the capturing let that a node reads in place; nothing for any other node.
pub type LetSize<'a> =
    &'a dyn Fn(&PlanExpr) -> Result<WrittenSize, pietto_plan::_project::project_sql_plan::Raised>;

type WrittenSizes = std::collections::HashMap<*const ProjectSQLPlanRef, WrittenSize>;

fn written_sizes(
    ast: &Ast,
    plan: &pietto_plan::_project::project_sql_plan::ProjectSQLPlan,
    family: &str,
    reference: &std::sync::Arc<ProjectSQLPlanRef>,
    let_size: LetSize,
) -> Result<WrittenSizes, pietto_plan::_project::project_sql_plan::Raised> {
    use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression as E;
    let mut sizes = WrittenSizes::new();
    // Preorder: each operand stands after its parent.
    for node in tree_nodes(plan, reference)?.iter().rev() {
        let bound = matches!(
            node,
            E::ProjectSQLParameterRead(_) | E::ProjectSQLBoundLiteral(_)
        );
        let mut size = WrittenSize {
            placeholders: i64::from(bound),
            repeated: 0,
            nodes: 1,
        };
        size.add(let_size(node)?);
        for (child, again) in written_children(ast, plan, family, node) {
            let mut child = sizes[&std::sync::Arc::as_ptr(&child)];
            // A second writing matters only for the placeholders that it binds again.
            if again && child.placeholders == 0 {
                continue;
            }
            if again {
                child.repeated = child.nodes;
            }
            size.add(child);
        }
        sizes.insert(std::sync::Arc::as_ptr(node.r#ref()), size);
    }
    Ok(sizes)
}

/// The `WrittenSize` of one authored tree.
///
/// # Errors
/// As `tree_nodes`.
pub fn written_size(
    ast: &Ast,
    plan: &pietto_plan::_project::project_sql_plan::ProjectSQLPlan,
    family: &str,
    reference: &std::sync::Arc<ProjectSQLPlanRef>,
    let_size: LetSize,
) -> Result<WrittenSize, pietto_plan::_project::project_sql_plan::Raised> {
    Ok(written_sizes(ast, plan, family, reference, let_size)?[&std::sync::Arc::as_ptr(reference)])
}

/// py: `_project/project_sql_emission_rows.py:7022`
pub fn _tree_nodes(
    plan: &pietto_plan::_project::project_sql_plan::ProjectSQLPlan,
    reference: &std::sync::Arc<pietto_plan::_project::project_sql_plan::ProjectSQLPlanRef>,
    render_order: Option<(&Ast, &str, LetSize)>,
) -> Result<
    Vec<pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression>,
    pietto_plan::_project::project_sql_plan::Raised,
> {
    use pietto_plan::_project::project_sql_plan::Raised;
    let sizes = match render_order {
        Some((ast, family, let_size)) => written_sizes(ast, plan, family, reference, let_size)?,
        None => WrittenSizes::new(),
    };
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
        // A call without a placeholder keeps its authored order, which binds nothing.
        let bound = sizes
            .get(&std::sync::Arc::as_ptr(&current))
            .is_some_and(|size| size.placeholders > 0);
        pending.push((current, true));
        result.push(expression.clone());
        let written = match (call_of(expression), render_order) {
            (Some(_), Some((ast, family, _))) if bound => {
                written_children(ast, plan, family, expression)
            }
            (Some((_, arguments)), _) => {
                (arguments.iter().map(|child| (child.clone(), false))).collect()
            }
            (None, _) => read_children(expression),
        };
        pending.extend(
            written
                .into_iter()
                .rev()
                .filter(|(child, again)| {
                    !again
                        || sizes
                            .get(&std::sync::Arc::as_ptr(child))
                            .is_some_and(|size| size.placeholders > 0)
                })
                .map(|(child, _)| (child, false)),
        );
    }
    Ok(result)
}

/// py: `_project/project_sql_emission_rows.py:7067`
/// Every maximal literal/sign chain in SQL rendering order.
pub fn rendered_constant_chains(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    family: &str,
    reference: &std::sync::Arc<ProjectSQLPlanRef>,
    let_size: LetSize,
) -> Result<Vec<ConstantChain>, pietto_plan::_project::project_sql_plan::Raised> {
    Ok(_constant_chains(
        ast,
        &rendered_tree_nodes(ast, plan, family, reference, let_size)?,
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
        repeats: Vec::new(),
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
                let checked = float_sign(family, &inner, &nullable)
                    .ok_or(("PIE-B1003", "sign_operand_type_mismatch"))?;
                return Ok(operation(expression, "sign", vec![operand], checked));
            }
            if tag == "Duration" {
                let signed = durations::resolved_sign(operator, &nullable, &inner)?;
                return Ok(operation(expression, "sign", vec![operand], signed));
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
            // keeps its input's nullability, nullable or unknown, where a JOIN proves the outer
            // column non-null.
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
            let Some(read) = column.and_then(|column| block_column(&target, column)) else {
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

/// A Decimal `/` or `%`, or a `round` of a quotient, whose zero divisor fails the statement.
pub const TARGET_CHECKED_DECIMAL_DIVISION: &str = "target_checked_decimal_division";

/// A Float `*` or `/` whose non-zero result rounds to zero, which fails the statement.
pub const TARGET_CHECKED_BINARY64_UNDERFLOW: &str = "target_checked_binary64_underflow";

/// A Float `/`, or a PostgreSQL Float `%`, whose zero divisor fails the statement.
pub const TARGET_CHECKED_BINARY64_DIVISION: &str = "target_checked_binary64_division";

/// A MySQL `lpad` whose result may pass the server's packet, which fails the statement.
pub const TARGET_CHECKED_TEXT_PACKET: &str = "target_checked_text_packet";

/// An Int `/` or `%`, on MySQL under its guard, whose zero divisor fails the statement; on
/// PostgreSQL MIN / -1 also fails, with an overflow's SQLSTATE. Kept from the project JSON.
pub const TARGET_CHECKED_SIGNED64_DIVISION: &str = "target_checked_signed64_division";

use pietto_semantic::semantic::decimal_quotients::{
    self, Core, Fraction, Part, Step, default_places, round_places,
};
use pietto_semantic::semantic::decimal_rounding::Rounding;
use pietto_semantic::semantic::decimal_types::{self, Computed, DecimalType, TooFine};
use pietto_semantic::semantic::expressions::counts_as_any_int;
use pietto_sql::sql::decimal_recipes::{self, Engine, Leaf, MySqlLimit, Recipe};
use pietto_sql::sql::failures::DECIMAL_MISFIT;
use pietto_sql::sql::mysql_pairs::{Operand, quiet_casts};
use pietto_sql::sql::mysql_zeros::{Kept, ZeroTest};
use pietto_sql::sql::postgres_durations::Form;
use pietto_sql::sql::quantiles;
use pietto_sql::sql::sqlite_calendar::calendar_range;
use pietto_sql::sql::time_zones::Zoned;

use super::project_sql_emission_aggregation::{mysql_signed_int, mysql_summed_int};
use super::project_sql_emission_durations as durations;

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
    call_of(original).map(|(callee, _)| callee)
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
    if result.tag == "Duration" {
        return durations::guarded(operation);
    }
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
/// that no literal fold proves finite (E4).
pub fn checked_evidence(ast: &Ast, family: &str, operation: &SQLOperation) -> Vec<&'static str> {
    if target_checked(ast, family, operation) {
        return vec![TARGET_CHECKED_SIGNED64];
    }
    if let Some(computed) = decimal_computed(ast, family, operation) {
        let overflow = computed.checked.then_some(TARGET_CHECKED_DECIMAL);
        let division =
            decimal_zero_divisor(ast, family, operation).then_some(TARGET_CHECKED_DECIMAL_DIVISION);
        return overflow.into_iter().chain(division).collect();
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

/// Whether an operation can fail its statement for a value that a row or a binding of the query
/// gives it: `checked_evidence`, which knows the values of one binding, and Int arithmetic whose
/// range `varies`.
pub fn can_fail(ast: &Ast, family: &str, operation: &SQLOperation) -> bool {
    let result = &operation.realization;
    let overflows = || match operation.kind.as_str() {
        "arithmetic" => matches!(operation.original.operator(ast), Some("+" | "-" | "*")),
        "sign" => operation.original.operator(ast) == Some("-"),
        "scalar_call" => operation.original.callee_name() == Some("abs"),
        _ => false,
    };
    result.tag == "Int" && result.varies && overflows()
        || !checked_evidence(ast, family, operation).is_empty()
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
) -> Option<std::sync::Arc<Realization>> {
    if !(family == "postgres" && float_carrier(inner, Some(family), true)
        || family == "mysql"
            && extended_expressions(family)
            && mysql_float_operands(std::slice::from_ref(inner)))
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

/// The Int `result` of an operator over `values`: it varies where one of them does, and is None
/// where a binding makes one of them None.
fn operated(
    result: &Realization,
    values: &[std::sync::Arc<Realization>],
) -> std::sync::Arc<Realization> {
    let mut result = result.clone();
    result.varies = values.iter().any(|value| value.varies);
    result.absent = values.iter().any(|value| value.absent);
    std::sync::Arc::new(result)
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
    .map(|checked| operated(&checked, std::slice::from_ref(inner)))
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

/// The digits of one operand of a Decimal operation (T1): a Decimal's own, an Int literal's
/// written ones, and 19 for every other Int, a constant's read included, whatever its storage or
/// range.
pub fn decimal_operand_parameters(
    family: &str,
    value: &Realization,
    origin: Option<&str>,
) -> Option<(i64, i64)> {
    match (origin?, value.tag.as_str()) {
        ("decimal" | "decimal_column" | "decimal_parameter", _) => {
            _decimal_parameters(family, value)
        }
        ("int_literal", "Int") => {
            let (low, high) = proven_int_bounds(value)?;
            let digits = match (low, high) {
                (i64::MIN, i64::MAX) => decimal_types::INT,
                _ if low == high => decimal_types::int_literal(&low.to_string()),
                _ => return None,
            };
            Some((digits.precision, digits.scale))
        }
        ("int" | "int_parameter", "Int") => {
            Some((decimal_types::INT.precision, decimal_types::INT.scale))
        }
        _ => None,
    }
}

/// Rule D7: an exact number beside a Float, a Decimal in a comparison or an Int in a comparison or
/// in arithmetic, stands there as `Float(value)`.
pub fn read_as_float(
    ast: &Ast,
    family: &str,
    operation: &SQLOperation,
    operand: &RowValue,
) -> bool {
    let is = |value: &RowValue, tag: &str| realization_of(ast, value, family).tag == tag;
    let compares = matches!(operation.kind.as_str(), "comparison" | "between")
        || operation.kind == "scalar_call"
            && operation.original.callee_name() == Some("same_value");
    (is(operand, "Int") && (compares || operation.kind == "arithmetic")
        || is(operand, "Decimal") && compares)
        && operation.operands.iter().any(|value| is(value, "Float"))
}

/// A number beside a Float as its target reads it (`read_as_float`); None for a value that is no
/// number, or that R2's recovery, which emits what 0.1.11 did, refuses there.
fn beside_float(
    family: &str,
    value: &std::sync::Arc<Realization>,
) -> Option<std::sync::Arc<Realization>> {
    match value.tag.as_str() {
        "Float" => Some(value.clone()),
        "Int" if !extended_expressions(family) || _typed_null(value) => None,
        "Int" | "Decimal" => {
            resolved_cast_realization(family, "Float", None, &value.nullable, value, None).ok()
        }
        _ => None,
    }
}

/// The end of a CAST to a target's binary64.
pub fn float_cast(family: &str) -> &'static str {
    if family == "postgres" {
        " AS pg_catalog.float8)"
    } else {
        " AS DOUBLE)"
    }
}

/// `Float(value)` of an Int or a Decimal.
fn float_of(family: &str, nullable: &crate::py::BoolOrStr) -> std::sync::Arc<Realization> {
    let kind = if family == "postgres" {
        "pg_float8"
    } else {
        "my_double"
    };
    realized(
        "Float",
        dict(&[("kind", kind)]),
        nullable,
        dict(FINITE_FLOAT),
    )
}

/// The digits of one value of a conditional, `coalesce` or `nullif` whose type is Decimal; None
/// for a value that is no exact number.
fn decimal_branch_type(
    family: &str,
    value: &Realization,
    literal: &StaticValue,
) -> Option<DecimalType> {
    if matches!(value.tag.as_str(), "Decimal" | "Int") && _typed_null(value) {
        return Some(decimal_types::NULL);
    }
    let origin = match value.tag.as_str() {
        "Decimal" => "decimal",
        "Int" if static_int(literal, "Int").is_some() => "int_literal",
        _ => "int",
    };
    let (precision, scale) = decimal_operand_parameters(family, value, Some(origin))?;
    Some(DecimalType { precision, scale })
}

/// One value of `values` as a Decimal (T4); None where one of them is no exact number, or none
/// is a Decimal.
fn decimal_branches(
    family: &str,
    values: &[std::sync::Arc<Realization>],
    literals: &[StaticValue],
    nullable: &crate::py::BoolOrStr,
) -> Option<std::sync::Arc<Realization>> {
    let digits: Vec<_> = (values.iter().zip(literals))
        .map(|(value, literal)| decimal_branch_type(family, value, literal))
        .collect::<Option<_>>()?;
    let concrete =
        |value: &std::sync::Arc<Realization>| value.tag == "Decimal" && !_typed_null(value);
    (digits.len() == values.len() && values.iter().any(concrete))
        .then(|| decimal_realization(family, decimal_types::branches(&digits).digits, nullable))
}

/// The conversion that one Decimal operation writes around its own SQL: None for a sign, `abs`
/// and a branch or a `Decimal(...)` whose values all have its type, which their SQL already gives.
pub fn decimal_conversion(ast: &Ast, family: &str, operation: &SQLOperation) -> Option<Computed> {
    let computed = decimal_computed(ast, family, operation)?;
    let values = match operation.kind.as_str() {
        "conditional" => vec![&operation.operands[0], &operation.operands[2]],
        "cast" => vec![&operation.operands[0]],
        "scalar_call" if operation.original.callee_name() != Some("round") => {
            operation.operands.iter().collect()
        }
        _ => return Some(computed),
    };
    let own = (computed.digits.precision, computed.digits.scale);
    let same = |value: &RowValue| {
        let value = realization_of(ast, value, family);
        _typed_null(&value) || _decimal_parameters(family, &value) == Some(own)
    };
    (!values.into_iter().all(same)).then_some(computed)
}

/// Whether an operand of a Decimal `+`, `-` or `*` is one of these too, which stands in it
/// without its own conversion: the arithmetic of the target is exact.
pub fn nested_decimal(ast: &Ast, operation: &SQLOperation, operand: &RowValue) -> bool {
    let arithmetic = |operation: &SQLOperation| {
        operation.kind == "arithmetic"
            && operation.realization.tag == "Decimal"
            && !matches!(operation.original.operator(ast), Some("/" | "%"))
    };
    arithmetic(operation) && matches!(operand, RowValue::SQLOperation(inner) if arithmetic(inner))
}

/// A target's CAST to a Decimal type, after its value.
pub fn decimal_cast(family: &str, digits: DecimalType) -> String {
    format!(" AS {})", decimal_spelling(family, digits))
}

/// A target's name of a Decimal type.
pub fn decimal_spelling(family: &str, digits: DecimalType) -> String {
    let DecimalType { precision, scale } = digits;
    if family == "postgres" {
        format!("pg_catalog.numeric({precision}, {scale})")
    } else {
        format!("DECIMAL({precision},{scale})")
    }
}

/// An operation, refused where the SQL would repeat operands that it may not: in a `round` that
/// names its mode those with a placeholder, and in MySQL's SQL, which also guards a zero divisor, of
/// a quotient the divisor and each value that can be NULL.
fn guarded_operands(ast: &Ast, family: &str, value: RowValue) -> Result<RowValue, Problem> {
    let RowValue::SQLOperation(operation) = &value else {
        return Ok(value);
    };
    if !matches!(family, "mysql" | "postgres") || operation.realization.tag != "Decimal" {
        return Ok(value);
    }
    let modes = |rounding: &RowRounding| rounding.repeats();
    if family == "postgres" {
        let rounding = decimal_rounding(ast, family, operation).filter(modes);
        if rounding.is_some_and(|rounding| rounding.values().iter().any(holds_placeholder)) {
            return Err(("PIE-B1003", "decimal_operand_not_admitted"));
        }
        return Ok(value);
    }
    let repeated = if let Some(rounding) = decimal_rounding(ast, family, operation).filter(modes) {
        rounding.values()
    } else if decimal_zero_divisor(ast, family, operation) {
        let (values, divisor) = decimal_divided(ast, family, operation).unwrap_or_default();
        let absent = |value: &RowValue| !realization_of(ast, value, family).nullable_false();
        (values.into_iter().filter(absent).chain(divisor)).collect()
    } else {
        Vec::new()
    };
    if !mysql_round_operands(ast, &repeated, 0) {
        return Err(("PIE-B1003", "decimal_operand_not_admitted"));
    }
    Ok(value)
}

/// Whether a `round` has a mode that adds a unit by the remainder, whose recipe reads its value
/// several times.
fn remainder_mode(ast: &Ast, family: &str, operation: &SQLOperation) -> bool {
    decimal_rounding(ast, family, operation).is_some_and(|rounded| rounded.repeats())
}

/// A Decimal `/`, average or `round`, which rounds one exact fraction (rules T7, T9, T10 and R).
pub struct RowRounding {
    pub fraction: Fraction<RowValue>,
    pub places: i64,
    pub rounding: Rounding,
}

impl RowRounding {
    /// Whether the mode repeats the fraction's values.
    fn repeats(&self) -> bool {
        !matches!(
            self.rounding,
            Rounding::HalfAwayFromZero | Rounding::TowardZero
        )
    }

    /// The values that the SQL reads, the places and the mode of a `round` not among them.
    fn values(&self) -> Vec<RowValue> {
        let steps = self.fraction.steps.iter().filter_map(Step::value);
        let core = match &self.fraction.core {
            Core::Quotient(dividend, divisor) => vec![dividend, divisor],
            Core::Average(value) | Core::Value(value) => vec![value],
        };
        core.into_iter().chain(steps).cloned().collect()
    }
}

/// The averaged values of a read of a `StageColumn` with a `mean`: the same column, as the SUM and
/// the COUNT that it carries.
pub fn averaged_values(value: &RowValue) -> Option<RowValue> {
    let RowValue::SQLStageReference(read) = value else {
        return None;
    };
    let realization = read.column.mean.as_ref()?;
    let column = StageColumn {
        realization: Some(realization.clone()),
        mean: None,
        ..(*read.column).clone()
    };
    Some(RowValue::SQLStageReference(std::sync::Arc::new(
        SQLStageReference {
            original: read.original.clone(),
            port: read.port.clone(),
            column: std::sync::Arc::new(column),
            realization: realization.clone(),
            scope: read.scope.clone(),
        },
    )))
}

/// The SQL of an average that no `round` takes, over its `averaged_values`.
pub fn averaged_recipe(family: &str, averaged: &RowValue) -> Option<String> {
    let RowValue::SQLStageReference(read) = averaged else {
        return None;
    };
    let mark = leaf_mark(0)?;
    let (precision, scale) = _decimal_parameters(family, &read.realization)?;
    let [sum, count] = carried_parts(family, mark, DecimalType { precision, scale });
    let recipe = decimal_mean_recipe(family, &read.realization, None)?;
    Some(recipe.replace(mark, &sum).replace(leaf_mark(1)?, &count))
}

/// The SUM and the COUNT of averaged values of these digits in the one column that carries both:
/// `ARRAY[SUM(x), COUNT(x)]`, and in MySQL `JSON_ARRAY(SUM(x), COUNT(x))`, which keeps a DECIMAL
/// as it is and whose null reads as NULL. Fewer than 2^64 values add 19 digits to their sum.
fn carried_parts(family: &str, column: char, value: DecimalType) -> [String; 2] {
    if family == "postgres" {
        return [1, 2].map(|at| format!("{column}[{at}]"));
    }
    let precision = value.precision + decimal_types::INT.precision;
    let sum = format!("DECIMAL({precision},{})", value.scale);
    [(0, sum.as_str()), (1, "SIGNED")].map(|(at, carrier)| {
        format!("JSON_VALUE({column}, _utf8mb4'$[{at}]' RETURNING {carrier} ERROR ON ERROR)")
    })
}

/// What one value is to the search for the quotient that a `round` takes.
fn decimal_part(ast: &Ast, value: &RowValue) -> Part<RowValue> {
    if let Some(averaged) = averaged_values(value) {
        return Part::Average(averaged);
    }
    let RowValue::SQLOperation(operation) = value else {
        return Part::Whole;
    };
    if operation.realization.tag != "Decimal" {
        return Part::Whole;
    }
    match (operation.kind.as_str(), operation.operands.as_slice()) {
        ("arithmetic", [left, right]) => {
            let (left, right) = (left.clone(), right.clone());
            match operation.original.operator(ast) {
                Some("/") => Part::Quotient(left, right),
                Some("*") => Part::Times(left, right),
                Some("+") => Part::Plus(left, right),
                Some("-") => Part::Minus(left, right),
                _ => Part::Of(vec![left, right]),
            }
        }
        ("sign", [value]) if operation.original.operator(ast) == Some("-") => {
            Part::Negated(value.clone())
        }
        ("sign", [value]) => Part::Signed(value.clone()),
        ("conditional", [when_true, _, when_false]) => {
            Part::Of(vec![when_true.clone(), when_false.clone()])
        }
        ("scalar_call", _) if operation.original.callee_name() == Some("round") => Part::Whole,
        (_, values) => Part::Of(values.to_vec()),
    }
}

/// The rounding that a Decimal `/` or `round` writes; None for any other operation.
pub fn decimal_rounding(ast: &Ast, family: &str, operation: &SQLOperation) -> Option<RowRounding> {
    if operation.realization.tag != "Decimal" {
        return None;
    }
    match (operation.kind.as_str(), operation.operands.as_slice()) {
        ("arithmetic", [left, right]) if operation.original.operator(ast) == Some("/") => {
            let digits = |value: &RowValue| decimal_digits(ast, family, value);
            let core = Core::Quotient(digits(left)?, digits(right)?);
            Some(RowRounding {
                fraction: Fraction {
                    core: Core::Quotient(left.clone(), right.clone()),
                    steps: Vec::new(),
                },
                places: default_places(&core),
                rounding: Rounding::HalfAwayFromZero,
            })
        }
        ("scalar_call", [value, rest @ ..])
            if operation.original.callee_name() == Some("round") =>
        {
            let statics: Vec<_> = (rest.iter())
                .map(|value| _static_literal_value(ast, value))
                .collect();
            let (places, rounding) = round_arguments(&statics)?;
            Some(RowRounding {
                fraction: decimal_quotients::fraction(value.clone(), &|value| {
                    decimal_part(ast, value)
                }),
                places,
                rounding,
            })
        }
        _ => None,
    }
}

/// The places and the mode that the arguments of a Decimal `round` after its value write.
pub fn round_arguments(arguments: &[StaticValue]) -> Option<(i64, Rounding)> {
    let places = match arguments.first() {
        None => 0,
        Some(places) => round_places(static_int(places, "Int")??)?,
    };
    let rounding = match arguments.get(1) {
        None => Rounding::HalfAwayFromZero,
        Some(mode) => Rounding::named(static_str(mode, "Text")?.as_str()?)?,
    };
    (arguments.len() <= 2).then_some((places, rounding))
}

/// The values of a Decimal quotient or remainder that its zero divisor needs, with that divisor.
fn decimal_divided(
    ast: &Ast,
    family: &str,
    operation: &SQLOperation,
) -> Option<(Vec<RowValue>, Option<RowValue>)> {
    if let (Some("%"), [dividend, divisor]) = (
        operation.original.operator(ast),
        operation.operands.as_slice(),
    ) {
        return Some((vec![dividend.clone()], Some(divisor.clone())));
    }
    let fraction = decimal_rounding(ast, family, operation)?.fraction;
    let Core::Quotient(dividend, divisor) = fraction.core else {
        return None;
    };
    let steps = fraction
        .steps
        .iter()
        .filter_map(|step| step.value().cloned());
    let values = std::iter::once(dividend).chain(steps).collect();
    Some((values, Some(divisor)))
}

/// Whether a Decimal operation divides by a value that can be zero: a literal shows that it is
/// not.
pub fn decimal_zero_divisor(ast: &Ast, family: &str, operation: &SQLOperation) -> bool {
    operation.realization.tag == "Decimal"
        && decimal_divided(ast, family, operation).is_some_and(|(_, divisor)| {
            divisor.is_some_and(|divisor| !nonzero(&written_literal_value(ast, &divisor)))
        })
}

/// Whether a value is an `Int` or Decimal literal other than zero.
pub(super) fn nonzero(literal: &StaticValue) -> bool {
    use pietto_plan::_project::project_sql_emission_parameters::{DecimalValue, PyValue};
    let digits = match literal {
        Some((tag, PyValue::Int(number))) if tag == "Int" => number.decimal_unlimited(),
        Some((tag, PyValue::Decimal(DecimalValue::Finite(number)))) if tag == "Decimal" => {
            number.format_f()
        }
        _ => return false,
    };
    digits.bytes().any(|digit| (b'1'..=b'9').contains(&digit))
}

/// The SQL of a Decimal `/`, `%` or `round` whose exact value the target's own operator does not
/// give, with the values that it reads: `leaf_mark(i)` stands for the i-th of them.
pub fn decimal_recipe(
    ast: &Ast,
    family: &str,
    operation: &SQLOperation,
) -> Option<(String, Vec<RowValue>)> {
    let engine = if family == "postgres" {
        Engine::Postgres
    } else {
        Engine::MySql
    };
    let values = std::cell::RefCell::new(Vec::new());
    let mark = |value: &RowValue| {
        let mut values = values.borrow_mut();
        let mark = leaf_mark(values.len())?;
        values.push(value.clone());
        Some(mark)
    };
    let leaf = |value: &RowValue| {
        let realization = realization_of(ast, value, family);
        Some(Leaf {
            sql: mark(value)?.to_string(),
            digits: decimal_digits(ast, family, value)?,
            int: realization.tag == "Int",
            nullable: !realization_of(ast, value, family).nullable_false(),
        })
    };
    let total = |averaged: &RowValue| {
        let value = decimal_digits(ast, family, averaged)?;
        let [sum, count] = carried_parts(family, mark(averaged)?, value);
        Some([
            Leaf {
                sql: sum,
                digits: decimal_types::sum(value).digits,
                int: false,
                nullable: true,
            },
            Leaf {
                sql: count,
                digits: decimal_types::INT,
                // PostgreSQL carries both in one array of numerics.
                int: family == "mysql",
                nullable: false,
            },
        ])
    };
    let guarded = decimal_zero_divisor(ast, family, operation);
    if operation.realization.tag == "Decimal"
        && operation.kind == "arithmetic"
        && operation.original.operator(ast) == Some("%")
    {
        let [dividend, divisor] = operation.operands.as_slice() else {
            return None;
        };
        let (dividend, divisor) = (leaf(dividend)?, leaf(divisor)?);
        let digits = decimal_computed(ast, family, operation)?.digits;
        let sql = decimal_recipes::remainder(engine, &dividend, &divisor, digits, guarded);
        return Some((sql, values.take()));
    }
    let rounded = decimal_rounding(ast, family, operation)?;
    // A `round` that names its mode has an argument that no target's `round` takes.
    if !rounded.fraction.divides() && operation.operands.len() <= 2 {
        return None;
    }
    let recipe = Recipe::of(
        &rounded.fraction,
        |value| leaf(value).ok_or(()),
        |averaged| total(averaged).ok_or(()),
    );
    let recipe = Recipe {
        guarded,
        ..recipe.ok()?
    };
    let sql = recipe.rounded(engine, rounded.places, rounded.rounding);
    Some((sql, values.take()))
}

/// A character that no SQL text of a recipe has.
pub fn leaf_mark(index: usize) -> Option<char> {
    char::from_u32(0xE000 + u32::try_from(index).ok()?)
}

/// The type of the average of a Decimal (T9), refused where its target cannot compute it exactly.
pub fn decimal_mean(family: &str, value: &Realization) -> Result<Computed, Problem> {
    let (precision, scale) =
        summed_digits(family, value).ok_or(("PIE-B1004", "decimal_sum_limit_exceeded"))?;
    let core = Core::Average(DecimalType { precision, scale });
    let mean = decimal_scale_fits(family, decimal_quotients::unrounded(core.clone()))?;
    if family == "mysql" {
        let places = default_places(&core);
        let steps = Vec::new();
        mysql_exact(decimal_recipes::mysql_limit(
            &Fraction { core, steps },
            places,
            Rounding::HalfAwayFromZero,
        ))?;
    }
    Ok(mean)
}

/// MySQL's conversion of a Decimal value that may not fit its type: its CAST gives the largest
/// value of the type instead, and JSON_VALUE fails (1690), reading the value once.
pub fn decimal_guard(digits: DecimalType) -> [String; 2] {
    let DecimalType { precision, scale } = digits;
    [
        "JSON_VALUE(CAST(".to_owned(),
        format!(" AS JSON), _utf8mb4'$' RETURNING DECIMAL({precision},{scale}) ERROR ON ERROR)"),
    ]
}

/// A failure identifies its column by contract positions. Dots and quotes in names, including
/// a quote that PostgreSQL adds to the message, cannot change which column it was.
pub fn decimal_site(
    sources: &[std::sync::Arc<crate::_project::project_sql_emission_contract::BoundSource>],
    field: &crate::_project::project_sql_emission_contract::BoundField,
) -> Option<(i64, i64)> {
    let source = sources
        .iter()
        .find(|s| s.fields.iter().any(|own| **own == *field))?;
    Some((source.position, field.ordinal))
}

/// PostgreSQL's read of a `numeric` that states no digits as a Decimal of `digits`, which is never
/// rounded: the texts behind `CASE WHEN ` and each of the value's four places. A value of more places
/// or digits, a NaN or an infinity, both above every number, fails the statement and names the column; NULL
/// stays NULL. The subquery and `|| ''` keep the planner from failing at once, and both arms have one
/// type, so the column of a result keeps its digits.
pub fn open_decimal_texts(
    DecimalType { precision, scale }: DecimalType,
    (source, field): (i64, i64),
) -> [String; 4] {
    let cast = format!(" AS pg_catalog.numeric({precision}, {scale}))");
    [
        " <> round(".to_owned(),
        format!(", {scale}) OR abs("),
        format!(
            ") >= 1e{} THEN CAST((SELECT '{DECIMAL_MISFIT}{source}/{field}!') || ''{cast} ELSE CAST(",
            precision - scale
        ),
        format!("{cast} END"),
    ]
}

/// The type of the exact quantile of a Decimal (Q4) at a fraction of `places` decimal places,
/// refused where its target cannot compute it.
pub fn decimal_quantile(
    family: &str,
    value: &Realization,
    places: i64,
) -> Result<Computed, Problem> {
    let (precision, scale) = _decimal_parameters(family, value)
        .ok_or(("PIE-B1003", "quantile_argument_type_not_admitted"))?;
    quantile_digits(family, DecimalType { precision, scale }, places)
}

/// The type of the exact quantile of a Decimal `value`, as `decimal_quantile`.
pub(super) fn quantile_digits(
    family: &str,
    value: DecimalType,
    places: i64,
) -> Result<Computed, Problem> {
    let quantile = decimal_scale_fits(family, decimal_types::quantile(value, places))?;
    if family == "mysql" {
        mysql_exact(quantiles::mysql_limit(value, places))?;
    }
    Ok(quantile)
}

/// The realization of `decimal_mean`; an empty group or frame has none.
pub(super) fn decimal_mean_realization(family: &str, value: &Realization) -> Resolved {
    let mean = decimal_mean(family, value)?;
    let nullable = crate::py::BoolOrStr::Bool(true);
    Ok(decimal_realization(family, mean.digits, &nullable))
}

/// The SQL of `decimal_mean`: the mark 0 stands for its SUM and the mark 1 for its COUNT, which
/// is zero only where the SUM is NULL.
fn decimal_mean_recipe(
    family: &str,
    value: &Realization,
    site: Option<(i64, i64)>,
) -> Option<String> {
    let mean = decimal_mean(family, value).ok()?;
    let (precision, scale) = _decimal_parameters(family, value)?;
    let leaf = |mark: usize, digits: DecimalType, nullable: bool| {
        Some(Leaf {
            sql: leaf_mark(mark)?.to_string(),
            digits,
            int: false,
            nullable,
        })
    };
    let value = DecimalType { precision, scale };
    let recipe = Recipe {
        dividend: leaf(0, decimal_types::sum(value).digits, true)?,
        divisor: Some(leaf(1, decimal_types::INT, false)?),
        steps: Vec::new(),
        guarded: false,
        counts: false,
    };
    let engine = if family == "postgres" {
        Engine::Postgres
    } else {
        Engine::MySql
    };
    let places = default_places(&Core::Average(value));
    let exact = recipe.rounded(engine, places, Rounding::HalfAwayFromZero);
    // The total may fit even though its rounded average is too wide for the result.
    if let Some((source, field)) = site {
        let cast = decimal_cast(family, mean.digits);
        let whole = mean.digits.precision - mean.digits.scale;
        return Some(format!(
            "CASE WHEN abs({exact}) >= 1e{whole} THEN CAST((SELECT '{DECIMAL_MISFIT}{source}/{field}!') || ''{cast} ELSE CAST({exact}{cast} END"
        ));
    }
    let [open, close] = if family == "mysql" && mean.checked {
        decimal_guard(mean.digits)
    } else {
        ["CAST(".to_owned(), decimal_cast(family, mean.digits)]
    };
    Some(format!("{open}{exact}{close}"))
}

/// The SQL of the average of a Decimal or a `Duration`, as `decimal_mean_recipe`; None for that of
/// any other value.
pub fn exact_mean_recipe(
    family: &str,
    value: &Realization,
    site: Option<(i64, i64)>,
) -> Option<String> {
    match value.tag.as_str() {
        "Decimal" => decimal_mean_recipe(family, value, site),
        "Duration" => {
            let (texts, close) = durations::texts(family, Form::Mean, false);
            let marks = (0..texts.len()).filter_map(leaf_mark);
            let parts = texts
                .into_iter()
                .zip(marks)
                .map(|(text, mark)| text + mark.encode_utf8(&mut [0; 4]));
            Some(parts.collect::<String>() + &close)
        }
        _ => None,
    }
}

/// The recipe of `values` operands in a guard's second value: NULL without one of them, and never a
/// failure.
pub fn bare_recipe(values: usize) -> String {
    let zeros = (0..values).filter_map(leaf_mark);
    let zeros: Vec<String> = zeros.map(|mark| format!("{mark} * 0")).collect();
    format!("({})", zeros.join(" + "))
}

/// The text of a recipe, each part with the index of the value that stands after it.
pub fn recipe_parts(recipe: &str) -> impl Iterator<Item = (&str, Option<usize>)> {
    let value = |mark: char| {
        (mark as usize)
            .checked_sub(0xE000)
            .filter(|at| *at < 0x1900)
    };
    recipe
        .split_inclusive(move |mark| value(mark).is_some())
        .map(move |part| match part.char_indices().next_back() {
            Some((end, mark)) if value(mark).is_some() => (&part[..end], value(mark)),
            _ => (part, None),
        })
}

/// The digits of a value beside a Decimal: those that a literal writes, but for a `?`, which holds
/// another number in another binding, those of its type.
fn decimal_digits(ast: &Ast, family: &str, value: &RowValue) -> Option<DecimalType> {
    let literal = _written_literal_value(ast, value).filter(|_| !mysql_reads_slot(value));
    decimal_branch_type(family, &realization_of(ast, value, family), &literal)
}

/// The type to which MySQL converts each operand of an equality or a BETWEEN of exact numbers,
/// refused where it has none that keeps them apart.
pub fn equality_types(
    family: &str,
    operands: &[&Realization],
) -> Result<Vec<Option<DecimalType>>, Problem> {
    let exact = |value: &&Realization| match value.tag.as_str() {
        _ if family != "mysql" || _typed_null(value) => None,
        "Int" => Some(Operand::Int),
        _ => _decimal_parameters(family, value).map(|digits| Operand::Decimal(Some(digits))),
    };
    let exact: Vec<_> = operands.iter().map(exact).collect();
    let known: Vec<_> = exact.iter().flatten().copied().collect();
    let problem = ("PIE-B1004", "decimal_digits_limit_exceeded");
    let mut casts = quiet_casts(&known).ok_or(problem)?.into_iter();
    let digits = |operand: Option<Operand>| {
        let (precision, scale) = operand.and_then(|_| casts.next())??;
        Some(DecimalType { precision, scale })
    };
    Ok(exact.into_iter().map(digits).collect())
}

/// `equality_types` of an operation that MySQL may read as an equality: a comparison, IN of one
/// option, BETWEEN, whose bounds may be equal, or `same_value`. MySQL compares a constant in no hash
/// join, but looks an index of an `Int` up by one with decimal places, which it rounds.
// server fault: rounded-index-key, clamped-hash-join-key
pub fn equality_operands(
    ast: &Ast,
    family: &str,
    operation: &SQLOperation,
) -> Vec<Option<DecimalType>> {
    let operands = &operation.operands;
    let plain = vec![None; operands.len()];
    let equality = match operation.kind.as_str() {
        "comparison" => matches!(operation.original.operator(ast), Some("==" | "!=")),
        "membership" => operands.len() == 2,
        "between" => true,
        "scalar_call" => operation.original.callee_name() == Some("same_value"),
        _ => false,
    };
    let is = |operand: &RowValue, tag: &str| realization_of(ast, operand, family).tag == tag;
    // A Decimal beside a Float is compared as one (`read_as_float`).
    if !equality || operands.iter().any(|operand| is(operand, "Float")) {
        return plain;
    }
    let int = (operands.iter()).any(|operand| !constant(operand) && is(operand, "Int"));
    let fraction = |operand: &RowValue| {
        is(operand, "Decimal")
            && decimal_digits(ast, family, operand).is_some_and(|digits| digits.scale > 0)
    };
    let read: Vec<usize> = (0..operands.len())
        .filter(|at| !constant(&operands[*at]) || int && fraction(&operands[*at]))
        .collect();
    let realized: Vec<_> = (read.iter())
        .map(|at| realization_of(ast, &operands[*at], family))
        .collect();
    let realized: Vec<_> = realized.iter().map(std::sync::Arc::as_ref).collect();
    let mut types = plain;
    for (at, digits) in
        (read.into_iter()).zip(equality_types(family, &realized).unwrap_or_default())
    {
        types[at] = digits.filter(|_| !constant(&operands[at]));
    }
    types
}

/// Whether an equality of a column and another value finds the column's rows by an index on MySQL,
/// `cast` where the statement casts the column. It can compare a Text under a COLLATE and a Float
/// as a sum, or the column as a Float, and an index serves none of these.
pub fn indexed_equality(column: &Realization, value: &Realization, cast: bool) -> bool {
    const INDEXED: [&str; 7] = [
        "Int",
        "Decimal",
        "Date",
        "Timestamp",
        "Instant",
        "Bool",
        "Bytes",
    ];
    !cast && ([column, value].iter()).all(|item| INDEXED.contains(&item.tag.as_str()))
}

/// A Decimal value of `digits` on its target.
pub fn decimal_realization(
    family: &str,
    digits: DecimalType,
    nullable: &crate::py::BoolOrStr,
) -> std::sync::Arc<Realization> {
    let numbered = |kind: &str| {
        let mut d = dict(&[("kind", kind)]);
        d.insert("precision".to_owned(), int_value(digits.precision));
        d.insert("scale".to_owned(), int_value(digits.scale));
        d
    };
    let kind = if family == "postgres" {
        "pg_numeric"
    } else {
        "my_decimal"
    };
    realized("Decimal", numbered(kind), nullable, numbered("decimal"))
}

/// What the operands of one Decimal operation make of its type: None for any other operation.
/// Its CAST, its guard and its evidence follow `checked`.
pub fn decimal_computed(ast: &Ast, family: &str, operation: &SQLOperation) -> Option<Computed> {
    if operation.realization.tag != "Decimal" {
        return None;
    }
    if let Some(rounded) = decimal_rounding(ast, family, operation) {
        let digits = |value: &RowValue| decimal_digits(ast, family, value).ok_or(());
        let fraction = rounded.fraction.read(digits).ok()?;
        return fraction.at(rounded.places, rounded.rounding).ok();
    }
    let digits = |value: &RowValue| decimal_digits(ast, family, value);
    let branches = |values: &[&RowValue]| {
        let digits: Vec<_> = values
            .iter()
            .map(|value| digits(value))
            .collect::<Option<_>>()?;
        Some(decimal_types::branches(&digits))
    };
    match (operation.kind.as_str(), operation.operands.as_slice()) {
        ("arithmetic", [left, right]) => {
            let operator = operation.original.operator(ast)?;
            decimal_quotients::arithmetic(operator, digits(left)?, digits(right)?)?.ok()
        }
        ("conditional", [when_true, _, when_false]) => branches(&[when_true, when_false]),
        ("cast", [value]) => {
            let (precision, scale) = _decimal_parameters(family, &operation.realization)?;
            decimal_types::converted(digits(value)?, Some(DecimalType { precision, scale })).ok()
        }
        ("scalar_call", values)
            if matches!(
                operation.original.callee_name(),
                Some("coalesce" | "nullif")
            ) =>
        {
            branches(&values.iter().collect::<Vec<_>>())
        }
        _ => None,
    }
}

/// The most digits of the values that MySQL's SUM adds exactly: it keeps 65 digits of a total
/// and clamps a larger one without an error.
// server fault: decimal-total-cut-at-65-digits
const MYSQL_SUM_DIGITS: i64 = 46;

/// The type of the exact `sum` of a Decimal value (T6); None for any other value and for one of
/// more digits than MySQL adds exactly.
pub fn decimal_sum(family: &str, value: &Realization) -> Option<Computed> {
    let (precision, scale) = summed_digits(family, value)?;
    Some(decimal_types::sum(DecimalType { precision, scale }))
}

/// The digits of a Decimal that the target adds up exactly.
fn summed_digits(family: &str, value: &Realization) -> Option<(i64, i64)> {
    _decimal_parameters(family, value)
        .filter(|(precision, _)| family != "mysql" || *precision <= MYSQL_SUM_DIGITS)
}

/// What stands around MySQL's SUM of values whose total may pass its type: of Decimals, which a
/// CAST would clamp, or of `Duration`s; None for any other.
pub fn mysql_sum_guard(family: &str, value: &Realization) -> Option<[String; 2]> {
    if family != "mysql" {
        return None;
    }
    if value.tag == "Duration" {
        return Some(durations::mysql_total());
    }
    let sum = decimal_sum(family, value).filter(|sum| sum.checked)?;
    Some(decimal_guard(sum.digits))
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
    let computed = extended_expressions(family)
        && match value {
            RowValue::SQLStageReference(_) | RowValue::SQLOperation(_) => true,
            RowValue::SQLAnchor(_) | RowValue::SQLUnary(_) => realization.tag == "Decimal",
            _ => false,
        };
    if realization.tag == "Decimal" {
        if let RowValue::SQLParameterRead(_) = value {
            return Some("decimal_parameter");
        }
        if source_field {
            return Some("decimal_column");
        }
        return (computed && _decimal_parameters(family, &realization).is_some())
            .then_some("decimal");
    }
    if realization.tag != "Int" {
        return None;
    }
    if let Some((tag, PyValue::Int(_))) = _written_literal_value(ast, value)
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
                let of = null.original.value_type();
                let tag = of.and_then(|of| enums::value_tag(&of.resolved_type).map(str::to_owned));
                (tag.unwrap_or_default(), None)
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
    let label = (values.iter()).find_map(|value| enums::carrier(ast, value, family));
    for (value, civil) in values.iter_mut().zip(civil) {
        if let (RowValue::SQLAnchor(anchor), Some(enums::TAG)) = (&*value, civil) {
            // Beside a bare NULL alone the literal stays a `Text`, which the laws refuse.
            let Some(of) = &label else { continue };
            *value = RowValue::SQLAnchor(std::sync::Arc::new(parameters::SQLAnchor {
                original: anchor.original.clone(),
                physical_type: enums::physical(&of.storage, &anchor.physical_type),
                operand: anchor.operand.clone(),
                label: Some(of.clone()),
            }));
            continue;
        }
        if let (RowValue::SQLAnchor(anchor), Some(physical)) = (
            &*value,
            civil.and_then(|civil| parameters::parameter_physical(family, civil)),
        ) {
            *value = RowValue::SQLAnchor(std::sync::Arc::new(parameters::SQLAnchor {
                original: anchor.original.clone(),
                physical_type: physical.to_owned(),
                operand: anchor.operand.clone(),
                label: None,
            }));
        }
    }
    values
}

/// A `Text` literal as the Timestamp that it spells, which `instant` reads; any other value as it is.
pub fn timestamp_text(ast: &Ast, family: &str, value: &RowValue) -> RowValue {
    use pietto_plan::_project::project_sql_emission_parameters as parameters;
    match (value, parameters::parameter_physical(family, "Timestamp")) {
        (RowValue::SQLAnchor(anchor), Some(physical)) if literal_text(ast, value).is_some() => {
            RowValue::SQLAnchor(std::sync::Arc::new(parameters::SQLAnchor {
                original: anchor.original.clone(),
                physical_type: physical.to_owned(),
                operand: anchor.operand.clone(),
                label: None,
            }))
        }
        _ => value.clone(),
    }
}

/// The text of a direct `Text` literal, or of the value bound to its slot.
pub(super) fn literal_text(ast: &Ast, value: &RowValue) -> Option<String> {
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
    )?;
    if family == "mysql"
        && matches!(operator, "/" | "%")
        && tag == "Int"
        && !mysql_division_operands(ast, &plan, operator, &values)
    {
        return Err(("PIE-B1003", "binary_operator_not_admitted"));
    }
    if family == "mysql"
        && tag == "Float"
        && (operator == "/" || operator == "*" && float_values.is_none())
        && let Some(detail) = mysql_unrepeatable_operand(&values)
    {
        return Err(("PIE-B1003", detail));
    }
    let kind = if LOGICAL.contains(&operator) {
        "logical"
    } else {
        "arithmetic"
    };
    guarded_operands(ast, family, operation(expression, kind, values, checked))
}

/// A Decimal operation's type, refused where its exact value has more decimal places than a
/// computed value, or its target, holds.
fn decimal_scale_fits(
    family: &str,
    computed: Result<Computed, TooFine>,
) -> Result<Computed, Problem> {
    computed
        .ok()
        .filter(|computed| family == "postgres" || computed.digits.scale <= 30)
        .ok_or(("PIE-B1002", "decimal_scale_limit_exceeded"))
}

/// Refuses what MySQL would compute with fewer decimal places than it has, without an error.
fn mysql_exact(limit: Option<MySqlLimit>) -> Result<(), Problem> {
    match limit {
        None => Ok(()),
        Some(MySqlLimit::Places(_)) => Err(("PIE-B1002", "decimal_scale_limit_exceeded")),
        Some(MySqlLimit::Words(_)) => Err(("PIE-B1004", "decimal_digits_limit_exceeded")),
    }
}

/// The type of a Decimal `round` of this fraction, whose values each have their literal;
/// `arguments` are the literals after its value.
pub fn resolved_decimal_rounding(
    family: &str,
    nullable: &crate::py::BoolOrStr,
    fraction: &Fraction<(std::sync::Arc<Realization>, StaticValue)>,
    arguments: &[StaticValue],
) -> Resolved {
    if !extended_expressions(family) || !matches!(family, "postgres" | "mysql") {
        return Err(("PIE-B1003", "call_signature_not_admitted"));
    }
    let (places, rounding) =
        round_arguments(arguments).ok_or(("PIE-B1003", "round_digits_not_admitted"))?;
    let fraction = fraction.read(|(value, literal)| {
        decimal_branch_type(family, value, literal)
            .ok_or(("PIE-B1004", "decimal_field_storage_missing"))
    })?;
    let computed = decimal_scale_fits(family, fraction.at(places, rounding))?;
    if family == "mysql" {
        mysql_exact(decimal_recipes::mysql_limit(&fraction, places, rounding))?;
    }
    Ok(decimal_realization(family, computed.digits, nullable))
}

/// The words of nine digits that MySQL needs to keep every decimal place of a Decimal operation
/// over two values, each its (digits, is Int, is source column): the integer digits and the decimal
/// places have their own words, and past nine MySQL drops decimal places without an error. A
/// product adds the digits of its factors, where a source column has its declared integer digits. A
/// computed value has whole words of them, one more where a sum could carry, and keeps them where
/// its value is small, so that a sum that reads one needs them all; it needs none for a source
/// column, whose value MySQL reads without leading zeros and whose sum passes its type before it
/// passes nine words.
fn mysql_words(
    operator: &str,
    left: ((i64, i64), bool, bool),
    right: ((i64, i64), bool, bool),
) -> i64 {
    let words = |digits: i64| digits.max(0).saturating_add(8) / 9;
    let whole = |((precision, scale), int, _): ((i64, i64), bool, bool)| {
        words(precision - scale + i64::from(!int))
    };
    if operator == "*" {
        let integer = |value: ((i64, i64), bool, bool)| match value {
            ((precision, scale), false, true) => precision - scale,
            _ => whole(value) * 9,
        };
        return words(integer(left) + integer(right)) + words(left.0.1) + words(right.0.1);
    }
    let computed = [left, right].into_iter().filter(|value| !value.2);
    computed.map(whole).max().unwrap_or(0) + words(left.0.1.max(right.0.1))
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
) -> Resolved {
    let _frame = crate::frames::enter("resolved_binary_realization");
    // Test seam: installed, Python's `_folding(law)` (every pair of Float literals as 1.0 * 1.0).
    #[cfg(feature = "forge-hooks")]
    let float_values =
        match crate::_project::forge_hooks::hook::<fn()>("rows.resolved_binary_realization") {
            Some(_) => float_values.and(Some(&(1.0, 1.0))),
            None => float_values,
        };
    let mut pair = [left.clone(), right.clone()];
    if tag == "Float"
        && let ("Int", "Float") | ("Float", "Int") = (left.tag.as_str(), right.tag.as_str())
        && let [Some(left), Some(right)] = pair.each_ref().map(|value| beside_float(family, value))
    {
        pair = [left, right];
    }
    let [left, right] = &pair;
    let remainder = family == "mysql"
        && operator == "%"
        && !matches!(nullable, crate::py::BoolOrStr::Bool(false))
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
    if let Some(resolved) =
        durations::resolved_arithmetic(family, operator, tag, nullable, left, right)
    {
        return resolved;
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
        let other = !extended_expressions(family);
        if other && (left.tag == "Int" || right.tag == "Int") {
            return Err(("PIE-B1003", "arithmetic_operand_not_admitted"));
        }
        if recovers(family) && matches!(operator, "/" | "%") {
            return Err(("PIE-B1003", "binary_operator_not_admitted"));
        }
        if other && operator != "*" && left_parameters.1 != right_parameters.1 {
            return Err(("PIE-B1003", "decimal_scale_mismatch"));
        }
        let digits = |(precision, scale)| DecimalType { precision, scale };
        let computed = decimal_quotients::arithmetic(
            operator,
            digits(left_parameters),
            digits(right_parameters),
        )
        .ok_or(("PIE-B1003", "binary_operator_not_admitted"))?;
        let computed = decimal_scale_fits(family, computed)?;
        if family == "mysql" {
            let (first, second) = (digits(left_parameters), digits(right_parameters));
            mysql_exact(match operator {
                "/" => {
                    let fraction = Fraction {
                        core: Core::Quotient(first, second),
                        steps: Vec::new(),
                    };
                    let places = default_places(&fraction.core);
                    decimal_recipes::mysql_limit(&fraction, places, Rounding::HalfAwayFromZero)
                }
                "%" => decimal_recipes::mysql_remainder_limit(first, second),
                _ => None,
            })?;
            let column = |index: usize| origins[index].as_deref() == Some("decimal_column");
            let words = mysql_words(
                operator,
                (left_parameters, left.tag == "Int", column(0)),
                (right_parameters, right.tag == "Int", column(1)),
            );
            if words > 9 && !matches!(operator, "/" | "%") {
                return Err(("PIE-B1004", "decimal_digits_limit_exceeded"));
            }
        }
        return Ok(decimal_realization(family, computed.digits, nullable));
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
            || family == "mysql" && extended_expressions(family) && mysql_float_operands(&pair))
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
        let division = family == "mysql"
            && extended_expressions(family)
            && (pair.iter()).all(|value| _typed_null(value) || mysql_summed_int(value));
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
    // None beside any value is None, which 0 stands for.
    let absent = left.absent || right.absent;
    let bounds = |value| proven_int_bounds(value).map(|own| if absent { (0, 0) } else { own });
    let (Some(left_bounds), Some(right_bounds)) = (bounds(left), bounds(right)) else {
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
    checked
        .map(|checked| operated(&checked, &pair))
        .ok_or(("PIE-B1002", "arithmetic_result_out_of_range"))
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
/// Whether operand `position` is the typed NULL of Int arithmetic, of `abs` or, on MySQL, the first
/// of a `nullif`, which renders CAST: a database computes the `abs` of a bare NULL in binary64.
/// MySQL so computes with a NULLIF, which has the type of its first value, and gives it no
/// collation. The text of a `Date` or a `Timestamp` one is cast.
/// A bare NULL in a MySQL BETWEEN would compare the other two operands in binary64.
pub fn null_cast(ast: &Ast, family: &str, operation: &SQLOperation, position: usize) -> bool {
    if !matches!(operation.operands.get(position), Some(RowValue::SQLNull(_))) {
        return false;
    }
    let tag = operation.realization.tag.as_str();
    match operation.kind.as_str() {
        "between" if family == "mysql" => {
            let [value, lower, upper] = &operation.operands[..] else {
                return false;
            };
            let bound = if position == 1 { upper } else { lower };
            // No other integer rounds to one strictly inside ±2^53. At either end
            // its outer neighbour does. Only a proof independent of bindings counts.
            let narrow = |operand| {
                let item = realization_of(ast, operand, family);
                let limit = 1_i64 << f64::MANTISSA_DIGITS;
                !item.varies
                    && proven_int_bounds(&item)
                        .is_some_and(|(low, high)| low > -limit && high < limit)
            };
            decimal_digits(ast, family, value)
                .zip(decimal_digits(ast, family, bound))
                .is_some_and(|(a, b)| {
                    !(decimal_types::compare_as_floats(a, b)
                        || a.scale == 0 && b.scale == 0 && (narrow(value) || narrow(bound)))
                })
        }
        "arithmetic" => tag == "Int",
        _ => match operation.original.callee_name() {
            Some("nullif") => {
                family == "mysql"
                    && position == 0
                    && matches!(
                        tag,
                        "Bool" | "Int" | "Float" | "Decimal" | "Text" | "Duration"
                    )
            }
            callee => callee == Some("abs"),
        },
    }
}

/// The end of the CAST under which MySQL compares operand `position` of a test. MySQL looks an
/// index up by the other side, which it rounds to the type of the index, and drops the test: on a
/// DATE 23:59:59.5 finds the next day. So a `Date` beside a `Timestamp` is a DATETIME(6).
// server fault: rounded-index-key
pub fn test_cast(
    ast: &Ast,
    family: &str,
    operation: &SQLOperation,
    position: usize,
) -> Option<&'static str> {
    if family != "mysql" {
        return None;
    }
    let is = |operand: &RowValue, tag: &str| realization_of(ast, operand, family).tag == tag;
    let (operand, operands) = (&operation.operands[position], &operation.operands);
    let civil = is(operand, "Date") && operands.iter().any(|other| is(other, "Timestamp"));
    civil.then_some(" AS DATETIME(6))")
}

/// Whether a value reads no column and no parameter.
fn constant(value: &RowValue) -> bool {
    match value {
        RowValue::SQLOperation(operation) => operation.operands.iter().all(constant),
        _ => constant_of(value).is_some(),
    }
}

/// py: `_project/project_sql_emission_rows.py:8062`
pub fn null_cast_close(family: &str, tag: &str) -> String {
    if tag == "Decimal" {
        return match family {
            "postgres" => " AS pg_catalog.numeric)",
            _ => " AS DECIMAL)",
        }
        .to_owned();
    }
    use pietto_plan::_project::project_sql_emission_parameters as parameters;
    let tag = match tag {
        "Bool" | "Duration" => "Int",
        _ => tag,
    };
    let physical = parameters::parameter_physical(family, tag).expect("PHYSICAL[family][tag]");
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
    if matches!(operator, "==" | "!=") && unrecovered_float_rows(&left, &values) {
        return Err(("PIE-B1003", "comparison_types_not_admitted"));
    }
    let checked = if matches!(operator, "like" | "not like") {
        resolved_like_realization(family, tag, nullable, &left, &right)
    } else {
        resolved_comparison_realization(family, tag, nullable, &left, &right, Some(operator))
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
    if two_tests(ast, family, &values) && !written_twice(ast, family, &values[0]) {
        return Err(("PIE-B1003", "between_types_not_admitted"));
    }
    Ok(operation(expression, "between", values, checked))
}

/// Whether a chain is a test for each of its bounds: one BETWEEN would read its value and an exact
/// bound beside a Float as Floats, and binary64 does not keep all their values apart.
pub fn two_tests(ast: &Ast, family: &str, operands: &[RowValue]) -> bool {
    let is = |value: &RowValue, tags: &[&str]| {
        let realization = realization_of(ast, value, family);
        tags.contains(&&*realization.tag) && !_typed_null(&realization)
    };
    let [value, bounds @ ..] = operands else {
        return false;
    };
    let apart = |bound: &RowValue| {
        let digits = [value, bound].map(|value| decimal_digits(ast, family, value));
        !matches!(digits, [Some(value), Some(bound)] if decimal_types::compare_as_floats(value, bound))
    };
    is(value, &["Int", "Decimal"])
        && bounds.iter().any(|bound| is(bound, &["Float"]))
        && (bounds.iter()).any(|bound| is(bound, &["Int", "Decimal"]) && apart(bound))
}

/// `two_tests` of an operation.
pub fn split_range(ast: &Ast, family: &str, operation: &SQLOperation) -> bool {
    operation.kind == "between" && two_tests(ast, family, &operation.operands)
}

/// Two comparisons of a local expression need no derived table. Keep slots
/// and reads single, and do not double each level of a nested range.
pub(super) fn paired_middle(value: &RowValue) -> bool {
    if reads_placeholder(value) {
        return false;
    }
    let mut nested = false;
    for part in value_nodes(value) {
        match part {
            RowValue::SQLBlockRead(_) | RowValue::SQLListOperation(_) => return false,
            RowValue::SQLOperation(op) if op.original.callee_name() == Some("lpad") => {
                return false;
            }
            RowValue::SQLOperation(op) if op.kind == "between" => {
                if nested {
                    return false;
                }
                nested = true;
            }
            _ => {}
        }
    }
    true
}

/// Whether the SQL may hold `value` twice: a bound value stands once, the statements of R2's recovery
/// are those of 0.1.11, the server reads a relation for each copy, and a chain inside such a chain
/// would double at each level.
fn written_twice(ast: &Ast, family: &str, value: &RowValue) -> bool {
    extended_expressions(family)
        && !mysql_reads_slot(value)
        && !(value_nodes(value).iter()).any(|node| match node {
            RowValue::SQLOperation(inner) => split_range(ast, family, inner),
            RowValue::SQLBlockRead(_) | RowValue::SQLListOperation(_) => true,
            _ => false,
        })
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

/// Whether an equality compares its first operand, a row read, with another one.
pub(super) fn compares_rows(values: &[RowValue]) -> bool {
    matches!(values, [first, rest @ ..] if _reads_row(first) && rest.iter().any(_reads_row))
}

/// R2 recovers only what 0.1.11 emitted, which refused a MySQL Float equality of two row reads.
fn unrecovered_float_rows(first: &Realization, values: &[RowValue]) -> bool {
    RECOVERY_PROFILE.get() && first.tag == "Float" && compares_rows(values)
}

/// py: `_project/project_sql_emission_rows.py:9173`
/// Original comparison-domain law over already resolved physical inputs.
pub fn resolved_comparison_realization(
    family: &str,
    tag: &str,
    nullable: &crate::py::BoolOrStr,
    left: &Realization,
    right: &Realization,
    operator: Option<&str>,
) -> Resolved {
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) = crate::_project::forge_hooks::hook::<
        fn(&str, &str, &crate::py::BoolOrStr, &Realization, &Realization, Option<&str>) -> Resolved,
    >("rows.resolved_comparison_realization")
    {
        return replaced(family, tag, nullable, left, right, operator);
    }
    const PAIR: Problem = ("PIE-B1003", "comparison_types_not_admitted");
    if tag != "Bool" {
        return Err(("PIE-B1002", "internal_comparison_result_not_bool"));
    }
    if let ("Decimal" | "Int", "Float") | ("Float", "Decimal" | "Int") =
        (left.tag.as_str(), right.tag.as_str())
    {
        let [left, right] =
            [left, right].map(|value| beside_float(family, &std::sync::Arc::new(value.clone())));
        return resolved_comparison_realization(
            family,
            tag,
            nullable,
            &*left.ok_or(PAIR)?,
            &*right.ok_or(PAIR)?,
            operator,
        );
    }
    if left.tag == "Decimal" || right.tag == "Decimal" {
        // Exact on every target, whatever the digits of the two.
        if ![left, right]
            .iter()
            .all(|value| decimal_branch_type(family, value, &None).is_some() && !_typed_null(value))
        {
            return Err(PAIR);
        }
        if matches!(operator, Some("==" | "!=")) {
            equality_types(family, &[left, right])?;
        }
        return Ok(_bool(family, nullable));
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
        || (TEMPORAL.contains(&left.tag.as_str()) || left.tag == enums::TAG) && !same_carrier
    {
        return Err(PAIR);
    }
    if left.tag == "Float"
        && (!float_carrier(left, Some(family), true) || !float_carrier(right, Some(family), true))
    {
        return Err(PAIR);
    }
    if left.tag == "Text" && !opts_eq(&_text_domain(left), &_text_domain(right)) {
        return Err(("PIE-B1005", "text_collation_conflict"));
    }
    Ok(_bool(family, nullable))
}

/// The one carrier of an `Instant` on `family`.
pub(super) fn instant(
    family: &str,
    nullable: &crate::py::BoolOrStr,
) -> std::sync::Arc<Realization> {
    let kind = if family == "postgres" {
        "pg_timestamptz"
    } else {
        "my_datetime"
    };
    let domain = dict(&[("kind", "instant")]);
    realized("Instant", microseconds(kind), nullable, domain)
}

/// Two values that are each a `Date` or a `Timestamp` in the one carrier of its type on `family`,
/// which no typed NULL has.
pub(super) fn civil_pair(family: &str, left: &Realization, right: &Realization) -> bool {
    use pietto_plan::_project::project_sql_emission_parameters::PyValue;
    extended_expressions(family)
        && [left, right].iter().all(|value| {
            matches!(value.tag.as_str(), "Date" | "Timestamp")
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
    // Numbers beside a Float are compared as Floats (D7), else Decimals beside Ints exactly.
    let number = |value: &Realization| matches!(value.tag.as_str(), "Int" | "Decimal" | "Float");
    if !COMPARABLE.contains(&first.tag.as_str()) && !matches!(first.tag.as_str(), "UUID" | "Bool")
        || [lower, upper].iter().any(|value| {
            value.tag != first.tag
                && !(number(value) && number(first))
                && !civil_pair(family, first, value)
        })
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
            resolved_comparison_realization(family, tag, nullable, first, bound, Some(operator))?;
        }
    }
    equality_types(family, &[first, lower, upper])?;
    Ok(_bool(family, nullable))
}

/// The calls that MySQL took after 0.1.11 and that its other laws admit to R2's recovery.
const LATER_CALLS: &[&str] = &[
    "day_of_year",
    "iso_week",
    "iso_year",
    "microsecond",
    "months_between",
    "quarter",
    "second",
    "weekday",
];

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
    if recovers(family) && LATER_CALLS.contains(&symbol.name.as_str()) {
        return Err(("PIE-B1003", "call_signature_not_admitted"));
    }
    if symbol.name == "same_value" {
        values = civil_operands(ast, family, values);
    }
    if symbol.name == "instant"
        && let Some(time) = values.first_mut()
    {
        *time = timestamp_text(ast, family, time);
        // The SQL reads the text of a `let` as a time, so no other text may take its place.
        let text = realization_of(ast, time, family).tag == "Text";
        if text && written_literal_value(ast, time).is_none() {
            return Err(("PIE-B1003", "call_signature_not_admitted"));
        }
    }
    let plan = request.plan().unwrap_or_else(|error| raise(error));
    let realized: Vec<_> = crate::frames::genexpr(|| {
        values
            .iter()
            .map(|value| realization_of(ast, value, family))
            .collect()
    });
    let statics = crate::frames::genexpr(|| scalar_call_literals(ast, &symbol.name, &values));
    if symbol.name == "same_value" && unrecovered_float_rows(&realized[0], &values) {
        return Err(("PIE-B1003", "comparison_types_not_admitted"));
    }
    let checked = if symbol.name == "round" && tag == "Decimal" {
        let fraction =
            decimal_quotients::fraction(values[0].clone(), &|value| decimal_part(ast, value));
        let value = |value: &RowValue| {
            let realization = realization_of(ast, value, family);
            Ok::<_, Problem>((realization, _written_literal_value(ast, value)))
        };
        resolved_decimal_rounding(family, nullable, &fraction.read(value)?, &statics[1..])
    } else {
        resolved_scalar_call_realization(
            family,
            symbol,
            tag,
            nullable,
            &realized,
            Some(&statics),
            repeatable_scalar_operands(ast, &values)
                || symbol.name == "round" && mysql_round_operands(ast, &values, 0),
            family == "mysql" && mysql_checked_cell(ast, &plan, expression, &values),
        )
    }?;
    if family == "mysql"
        && symbol.name == "concat"
        && (values.iter().zip(&realized))
            .any(|(value, text)| text.binding && text.tag == "Text" && !reads_placeholder(value))
    {
        // CONCAT writes its result's width, which no earlier stage's placeholder tells here.
        return Err(("PIE-B1004", "text_concat_result_bound_missing"));
    }
    if family == "mysql"
        && symbol.name == "replace"
        && checked.binding
        && !values.iter().any(reads_placeholder)
        && !(get(&realized[2].domain, "max_characters").and_then(int_wide))
            .is_some_and(|width| width <= 1)
    {
        // As CONCAT, a REPLACE that can add characters.
        return Err(("PIE-B1004", "text_replace_result_bound_missing"));
    }
    if family == "mysql"
        && symbol.name == "lpad"
        && realized[1].binding
        && least_spread(ast, family, &values[1]) > u32::MAX.into()
    {
        // No value of the parameter brings the width within int4.
        return Err(("PIE-B1002", "lpad_width_out_of_range"));
    }
    let mut repeats = Vec::new();
    for (position, again) in written_operand_order(
        family,
        "scalar_call",
        Some(&symbol.name),
        tag,
        values.len(),
        written_form(ast, Some(&symbol.name), &values),
    ) {
        if again && holds_placeholder(&values[position]) {
            let operand = [refs[position]];
            repeats.extend(_operands(
                ast,
                request,
                columns,
                &operand,
                uses,
                reference_type,
            )?);
        }
    }
    guarded_operands(
        ast,
        family,
        RowValue::SQLOperation(std::sync::Arc::new(SQLOperation {
            original: expression.clone().into(),
            kind: "scalar_call".to_owned(),
            operands: values,
            repeats,
            realization: checked,
        })),
    )
}

/// How far apart the ends of an Int's range are at least, whatever its header parameters are
/// bound to: a product is 0 beside one that is 0.
fn least_spread(ast: &Ast, family: &str, value: &RowValue) -> u64 {
    let own = realization_of(ast, value, family);
    if !own.binding {
        return proven_int_bounds(&own).map_or(0, |(low, high)| high.abs_diff(low));
    }
    match value {
        RowValue::SQLOperation(operation)
            if matches!(operation.kind.as_str(), "sign" | "conditional")
                || operation.kind == "arithmetic"
                    && operation.original.operator(ast) != Some("*")
                || operation.original.callee_name() == Some("coalesce") =>
        {
            (operation.operands.iter())
                .map(|operand| least_spread(ast, family, operand))
                .max()
                .unwrap_or(0)
        }
        _ => 0,
    }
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
    let statics: Vec<StaticValue> = (values.iter())
        .map(|value| _written_literal_value(ast, value))
        .collect();
    let checked = resolved_conditional_realization(family, tag, nullable, &realized, &statics)?;
    Ok(operation(expression, "conditional", values, checked))
}

/// py: `_project/project_sql_emission_rows.py:9326`
/// `values` are (when_true, condition, when_false), the rendered order.
pub fn resolved_conditional_realization(
    family: &str,
    tag: &str,
    nullable: &crate::py::BoolOrStr,
    values: &[std::sync::Arc<Realization>],
    static_values: &[StaticValue],
) -> Resolved {
    const REFUSED: Problem = ("PIE-B1003", "conditional_not_admitted");
    let [when_true, condition, when_false] = values else {
        return Err(("PIE-B1008", "internal_conditional_operand_arity"));
    };
    let branches = [when_true.clone(), when_false.clone()];
    if tag == "Decimal" {
        let [yes, _, no] = static_values else {
            return Err(REFUSED);
        };
        return decimal_branches(family, &branches, &[yes.clone(), no.clone()], nullable)
            .filter(|_| condition.tag == "Bool" && kind_is(&condition.domain, "bool01"))
            .ok_or(REFUSED);
    }
    let carrier = _concrete_values(&branches);
    let Some(carrier) = carrier.filter(|carrier| {
        condition.tag == "Bool" && kind_is(&condition.domain, "bool01") && carrier.tag == tag
    }) else {
        return Err(REFUSED);
    };
    match tag {
        "Text" => {
            let result = _text_carrier_result(family, &branches, nullable, None);
            return _of_branches(result, &branches)
                .map(|result| collated_result(result, &branches))
                .ok_or(REFUSED);
        }
        "Int" => return _int_carrier_result(family, &branches, nullable, false).ok_or(REFUSED),
        "Bool" => return _bool_carrier_result(family, &branches, nullable, false).ok_or(REFUSED),
        "Float" | "Timestamp" | "UUID" | "Duration" | "Instant" | enums::TAG => {}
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
    if unrecovered_float_rows(&realized[0], &values) {
        return Err(("PIE-B1003", "membership_types_not_admitted"));
    }
    let checked = resolved_membership_realization(family, tag, nullable, &realized)?;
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
        block_read_column(&target)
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
    let checked = resolved_membership_realization(family, tag, nullable, &[left, column])?;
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

/// py: `_project/project_sql_emission_rows.py:9452`
pub fn resolved_membership_realization(
    family: &str,
    tag: &str,
    nullable: &crate::py::BoolOrStr,
    values: &[std::sync::Arc<Realization>],
) -> Resolved {
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) = crate::_project::forge_hooks::hook::<
        fn(&str, &str, &crate::py::BoolOrStr, &[std::sync::Arc<Realization>]) -> Resolved,
    >("rows.resolved_membership_realization")
    {
        return replaced(family, tag, nullable, values);
    }
    const PAIR: Problem = ("PIE-B1003", "membership_types_not_admitted");
    if values.is_empty() || tag != "Bool" {
        return Err(("PIE-B1003", "membership_not_admitted"));
    }
    if values.len() > 1
        && values
            .iter()
            .any(|value| value.tag == "Decimal" && !_typed_null(value))
    {
        // Exact on every target, whatever the digits of each.
        if !values
            .iter()
            .all(|value| decimal_branch_type(family, value, &None).is_some())
        {
            return Err(PAIR);
        }
        if let [value, option] = values {
            equality_types(family, &[value, option])?;
        }
        return Ok(_bool(family, nullable));
    }
    let first = _concrete_values(values);
    if first.is_none() && values.iter().all(|value| _typed_null(value)) {
        return Err(("PIE-B1004", "membership_null_type_missing"));
    }
    // Operands of two other carriers are a pair emission does not admit.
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
    let read = realization_of(ast, &value, family);
    if recovers(family) && tag == "Float" && read.tag == "Decimal" {
        return Err(("PIE-B1003", "cast_not_admitted"));
    }
    let checked = resolved_cast_realization(
        family,
        tag,
        declared_decimal(ast, ast.get(cast.expression).target),
        nullable,
        &read,
        decimal_operand_origin(ast, &value, family),
    )?;
    guarded_operands(
        ast,
        family,
        operation(expression, "cast", vec![value], checked),
    )
}

/// py: `_project/project_sql_emission_rows.py:9500`
/// `decimal`: the digits that `Decimal(value, precision, scale)` writes; `origin`: the class of
/// the value (`decimal_operand_origin`).
pub fn resolved_cast_realization(
    family: &str,
    tag: &str,
    decimal: Option<(i64, i64)>,
    nullable: &crate::py::BoolOrStr,
    value: &std::sync::Arc<Realization>,
    origin: Option<&str>,
) -> Resolved {
    const REFUSED: Problem = ("PIE-B1003", "cast_not_admitted");
    if tag == "Decimal" && extended_expressions(family) {
        let digits = |(precision, scale)| DecimalType { precision, scale };
        let from = if _typed_null(value) {
            decimal_types::NULL
        } else {
            digits(decimal_operand_parameters(family, value, origin).ok_or(REFUSED)?)
        };
        let converted = decimal_types::converted(from, decimal.map(digits));
        let digits = decimal_scale_fits(family, converted)?.digits;
        return Ok(decimal_realization(family, digits, nullable));
    }
    if tag == "Float" && _decimal_parameters(family, value).is_some() {
        return Ok(float_of(family, nullable));
    }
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
    Ok(float_of(family, nullable))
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

/// `_static_literal_value` of a value that the SQL holds. A `?` has none: another binding gives it
/// another value, and the text that a decision by its value writes must fit each of them.
pub fn written_literal_value(ast: &Ast, value: &RowValue) -> StaticValue {
    use pietto_plan::_project::project_sql_emission_parameters::{ValueNode, value_nodes};
    let constant = match value {
        RowValue::SQLStageReference(r) => r.column.literal.as_ref().map(|l| l.value.clone()),
        other => constant_of(other),
    }?;
    let bound = matches!(
        value_nodes(&constant).last(),
        Some(ValueNode::SQLParameter(_))
    );
    (!bound).then(|| _static_literal_value(ast, value))?
}

/// The operator that the SQL of a comparison has. No rank is below 1, and for `= 1` MySQL would
/// build an index over the whole relation that stores the ranks, which only a JOIN needs: `alone`,
/// in one of `alone_units`, `rank == 1` is `<= 1`.
pub fn written_operator<'a>(
    ast: &Ast,
    alone: bool,
    comparison: &SQLOperation,
    operator: &'a str,
) -> &'a str {
    use crate::_project::project_sql_emission_windows::RANKING;
    use pietto_plan::_project::project_sql_emission_parameters::PyValue;
    let rank = |value: &RowValue| {
        matches!(value, RowValue::SQLStageReference(read)
            if read.column.window.as_ref().and_then(|window| window.function.as_deref())
                .is_some_and(|function| RANKING.contains(&function)))
    };
    let first = |value: &RowValue| matches!(written_literal_value(ast, value), Some((tag, PyValue::Int(number))) if tag == "Int" && number == 1_i64.into());
    match comparison.operands.as_slice() {
        [left, right] if alone && operator == "==" => {
            if rank(left) && first(right) {
                "<="
            } else if first(left) && rank(right) {
                ">="
            } else {
                operator
            }
        }
        _ => operator,
    }
}

/// A literal that is written in the operation that reads it, also under signs: beside a Decimal it
/// has the digits it writes, and every value that is read by a name those of its type.
pub fn _written_literal_value(ast: &Ast, value: &RowValue) -> StaticValue {
    constant_of(value)?;
    _static_literal_value(ast, value)
}

/// What a scalar call reads of the literals among its operands: the digits of one value of
/// `coalesce` and `nullif`, and a static value, also of a `let`, for every other function.
pub fn scalar_call_literals(ast: &Ast, name: &str, values: &[RowValue]) -> Vec<StaticValue> {
    let literal = if matches!(name, "coalesce" | "nullif") {
        _written_literal_value
    } else {
        _static_literal_value
    };
    values.iter().map(|value| literal(ast, value)).collect()
}

/// MySQL Float rounding repeats its operand. Limit it to a leaf or one
/// sign over a finite inline Float. Rounding also takes what
/// `mysql_round_operands` admits.
pub(super) fn repeatable_scalar_operands(ast: &Ast, values: &[RowValue]) -> bool {
    use pietto_plan::py::{SQLAnchorOrSQLUnary, SQLLiteralOrSQLParameter};
    if let [value @ RowValue::SQLUnary(unary)] = values {
        return matches!(unary.original.operator(ast), Some("+" | "-"))
            && matches!(&unary.operand, SQLAnchorOrSQLUnary::SQLAnchor(anchor)
                if matches!(anchor.operand, SQLLiteralOrSQLParameter::SQLLiteral(_)))
            && _float_literal_value(ast, value).is_some();
    }
    values.iter().all(|v| {
        matches!(
            v,
            RowValue::SQLStageReference(_) | RowValue::SQLAnchor(_) | RowValue::SQLParameterRead(_)
        )
    })
}

/// The most parts of a text or a width that MySQL's `lpad` writes again at each use.
pub(super) const PAD_PARTS: usize = 8;

/// Whether MySQL's `lpad` writes this operand again at each use: one with few parts, and among them
/// no placeholder, no read of a relation and no other `lpad`, whose text would grow with each. It
/// computes any other once, as a column of a derived table, and then MySQL merges no relation that
/// has the value.
pub(super) fn repeated_in_place(value: &RowValue) -> bool {
    let nodes = value_nodes(value);
    let is_plain = |node: &RowValue| match node {
        RowValue::SQLOperation(operation) => operation.original.callee_name() != Some("lpad"),
        _ => !matches!(
            node,
            RowValue::SQLParameterRead(_)
                | RowValue::SQLBlockRead(_)
                | RowValue::SQLListOperation(_)
        ),
    };
    nodes.len() <= PAD_PARTS && nodes.iter().all(is_plain) && !reads_placeholder(value)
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

/// One operand's literal, by one of the functions above: `(tag, value)`, or None.
pub type StaticValue = Option<(
    String,
    pietto_plan::_project::project_sql_emission_parameters::PyValue,
)>;

/// `type(x) is int` for a static value, within i128 (wider reads as out of every range).
pub(super) fn static_int(value: &StaticValue, tag: &str) -> Option<Option<i128>> {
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

// server fault: text-cut-at-a-longer-letter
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
    if let Some(text) = static_str(&written_literal_value(ast, value), "Text") {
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

/// The argument types of a calendar call with this result, and the units of `date_trunc`.
pub(super) fn calendar_types(
    operator: &str,
    result: &str,
    tags: &[&str],
    unit: Option<&str>,
) -> bool {
    let civil = |tag: &str| matches!(tag, "Date" | "Timestamp");
    match (operator, tags) {
        ("add_months", [value, "Int"]) => civil(value) && *value == result,
        ("months_between", [first, second]) => civil(first) && first == second,
        ("hour" | "minute" | "second" | "microsecond" | "date_of", [value]) => {
            *value == "Timestamp"
        }
        (
            "year" | "month" | "day" | "quarter" | "weekday" | "day_of_year" | "iso_year"
            | "iso_week",
            [value],
        ) => civil(value),
        ("date_trunc", [_, value]) => {
            *value == result
                && match unit {
                    Some("year" | "quarter" | "month" | "week" | "day") => true,
                    Some("hour" | "minute" | "second") => result == "Timestamp",
                    _ => false,
                }
        }
        _ => false,
    }
}

/// The MySQL name of a static `date_trunc` unit that no format keeps the parts of: its SQL counts
/// the units from 0001-01-01, a Monday, to the value.
pub(super) fn mysql_counted_unit(value: &StaticValue) -> Option<&'static str> {
    match static_str(value, "Text")?.as_str()? {
        "quarter" => Some("QUARTER"),
        "week" => Some("WEEK"),
        "second" => Some("SECOND"),
        _ => None,
    }
}

/// Whether a static `date_trunc` unit is the week, the one unit whose result can leave the
/// civil range.
pub(super) fn week_unit(value: &StaticValue) -> bool {
    static_str(value, "Text").and_then(|unit| unit.as_str()) == Some("week")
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
/// None is one None per operand; Python's default is `mysql_checked=False`.
pub fn resolved_scalar_call_realization(
    family: &str,
    symbol: &pietto_ir::ir::model::SymbolId,
    tag: &str,
    nullable: &crate::py::BoolOrStr,
    values: &[std::sync::Arc<Realization>],
    static_values: Option<&[StaticValue]>,
    leaf_operands: bool,
    mysql_checked: bool,
) -> Resolved {
    let resolved = scalar_call_realization(
        family,
        symbol,
        tag,
        nullable,
        values,
        static_values,
        leaf_operands,
        mysql_checked,
    );
    resolved.map(|result| result.varying(values))
}

fn scalar_call_realization(
    family: &str,
    symbol: &pietto_ir::ir::model::SymbolId,
    tag: &str,
    nullable: &crate::py::BoolOrStr,
    values: &[std::sync::Arc<Realization>],
    static_values: Option<&[StaticValue]>,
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
    // The binding of a header parameter fixes its width or index, and the result's with it.
    let deferred = values.iter().any(|value| value.binding);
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
        // resolved_decimal_rounding types the `round` of a Decimal.
        return Err(SIGNATURE);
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
            &["year", "quarter", "month", "week", "day"]
        } else {
            &[
                "year", "quarter", "month", "week", "day", "hour", "minute", "second",
            ]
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
            .map(|result| collated_result(result, values))
    };
    if name == "trim" && values.len() == 1 && tag == "Text" {
        let result = _text_result(family, value, nullable, value.domain.get("max_characters"));
        if let Some(result) = result {
            return Ok(collated_result(result, values));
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
        if postgres && value.origins.len() > 1 {
            return Err(("PIE-B1005", "text_case_collation_conflict"));
        }
        return _text_result(family, value, nullable, value.domain.get("max_characters"))
            .filter(|_| checked_text(max_characters(value).or(value.proven_most)))
            // MySQL's LOWER and UPPER read their argument under the binary COLLATE.
            .map(|result| {
                if postgres {
                    collated_result(result, values)
                } else {
                    std::sync::Arc::new((*result).clone().from_texts([&**value]))
                }
            })
            .ok_or(("PIE-B1004", "text_case_result_bound_missing"));
    }
    if name == "len" && values.len() == 1 && value.tag == "Text" && tag == "Int" {
        let storage = dict(&[("kind", if postgres { "pg_int8" } else { "my_bigint" })]);
        if value.binding
            && let Some(result) = deferred_int(Some(&storage), nullable)
        {
            return Ok(result);
        }
        let Some(maximum) = max_characters(value).filter(|maximum| *maximum >= 0) else {
            return Err(("PIE-B1004", "text_length_bound_missing"));
        };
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
        let most = || Some(written_most(value)?.min(written_most(&values[2])?));
        if deferred && let Some(result) = deferred_text(family, value, nullable, most()) {
            return Ok(collated_result(result, values));
        }
        let (start, count) = (proven_int_bounds(&values[1]), proven_int_bounds(&values[2]));
        let (Some(start), Some(count), Some(maximum)) = (start, count, max_characters(value))
        else {
            return Err(("PIE-B1004", "substring_result_bound_missing"));
        };
        if start.0 < 1 || count.0 < 0 {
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
        // The text that it searches for gives no letter.
        let given = |result| {
            let result = (*collated_result(result, values)).clone();
            std::sync::Arc::new(result.from_texts([&**text, &**replacement]))
        };
        let (Some(input_maximum), Some(replacement_maximum)) =
            (max_characters(text), max_characters(replacement))
        else {
            let most = written_most(text).zip(written_most(replacement));
            let most =
                |least: i128| most.map(|(text, new)| text.max(least).saturating_mul(new.max(1)));
            if !checked_text(most(0)) {
                return Err(("PIE-B1002", "text_replace_result_out_of_range"));
            }
            // Of one character in the text that a parameter gives, the replacement is the result.
            let most = most(1).map(|most| most.min(packet));
            if deferred && let Some(result) = deferred_text(family, text, nullable, most) {
                return Ok(if postgres { given(result) } else { result });
            }
            return Err(("PIE-B1004", "text_replace_result_bound_missing"));
        };
        // A PostgreSQL text holds 1 GB, so a bound that stops at i128's largest value holds.
        let maximum = input_maximum.saturating_mul(replacement_maximum.max(1));
        if !checked_text(Some(maximum)) {
            return Err(("PIE-B1002", "text_replace_result_out_of_range"));
        }
        if let Some(result) = _text_result(family, text, nullable, Some(&wide_value(maximum))) {
            // MySQL's REPLACE that adds characters ends in the binary COLLATE.
            return Ok(if postgres || maximum == input_maximum {
                given(result)
            } else {
                result
            });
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
            || !fill_literal.map_or_else(
                // A bound parameter's width is its exact number of characters.
                || fill.binding || max_characters(fill) == Some(1),
                |fill| fill.len() == 1,
            )
        {
            return Err(SIGNATURE);
        }
        let bounds = proven_int_bounds(width).ok_or(("PIE-B1004", "lpad_result_bound_missing"))?;
        let wide = !int4_bounds(&[bounds.0, bounds.1]);
        let some = bounds.0 <= i32::MAX.into() && bounds.1 >= i32::MIN.into();
        if wide && !(postgres && some) && !width.binding {
            return Err(("PIE-B1002", "lpad_width_out_of_range"));
        }
        let most = || Some(written_most(text)?.max(written_most(width)?));
        if deferred && let Some(result) = deferred_text(family, text, nullable, most()) {
            return Ok(collated_result(result, values));
        }
        let maximum = max_characters(text).ok_or(("PIE-B1004", "lpad_result_bound_missing"))?;
        let padded = if wide {
            bounds.1.min(POSTGRES_PAD_CHARACTERS)
        } else {
            bounds.1
        };
        if let Some(result) = text_result(text, Some(maximum.max(padded.into()))) {
            return Ok(result);
        }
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
        // MySQL's CONCAT ends in the binary COLLATE.
        let joined = |result| {
            if postgres {
                collated_result(result, values)
            } else {
                result
            }
        };
        let widths: Option<Vec<i128>> = concrete.iter().map(|item| max_characters(item)).collect();
        let Some(widths) = widths else {
            let most = |least: i128| {
                (concrete.iter()).try_fold(0_i128, |sum, item| {
                    let least = if item.binding { least } else { 0 };
                    Some(sum.saturating_add(written_most(item)?.max(least)))
                })
            };
            if !checked_text(most(0)) {
                return Err(SIGNATURE);
            }
            // The cast has room for one character of each text that a parameter gives.
            let most = most(1).map(|most| most.min(packet));
            if deferred && let Some(result) = deferred_text(family, concrete[0], nullable, most) {
                return Ok(joined(result));
            }
            return Err(("PIE-B1004", "text_concat_result_bound_missing"));
        };
        let total = widths.into_iter().fold(0, i128::saturating_add);
        if checked_text(Some(total))
            && let Some(result) =
                _text_carrier_result(family, values, nullable, Some(&wide_value(total)))
        {
            return Ok(joined(result));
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
        if tag == "Decimal" {
            return decimal_branches(family, values, static_values, nullable).ok_or(SIGNATURE);
        }
        let carrier = _concrete_values(values);
        let carrier_tag = carrier.as_ref().map(|carrier| carrier.tag.as_str());
        let preserve_input = name == "nullif";
        if carrier_tag == Some(tag) && tag == "Text" {
            let maximum = if preserve_input {
                values[0].domain.get("max_characters")
            } else {
                None
            };
            let result = _text_carrier_result(family, values, nullable, maximum);
            // `nullif` gives its first value only.
            let branches = if preserve_input { &values[..1] } else { values };
            return _of_branches(result, branches)
                .map(|result| collated_result(result, values))
                .map(|result| {
                    let given = branches.iter().map(|value| &**value);
                    std::sync::Arc::new((*result).clone().from_texts(given))
                })
                .ok_or(SIGNATURE);
        }
        if carrier_tag == Some(tag) && tag == "Int" {
            return _int_carrier_result(family, values, nullable, preserve_input).ok_or(SIGNATURE);
        }
        if carrier_tag == Some(tag) && tag == "Bool" {
            return _bool_carrier_result(family, values, nullable, preserve_input).ok_or(SIGNATURE);
        }
        if let Some(carrier) = carrier
            && ([
                "Float",
                "Timestamp",
                "UUID",
                "Duration",
                "Instant",
                enums::TAG,
            ]
            .contains(&tag)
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
    if let Some(resolved) =
        durations::resolved_call(family, name, tag, nullable, values, static_values)
    {
        return resolved;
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
    let date = |r: &Realization| {
        r.tag == "Date"
            && dict_eq(&r.storage, &dict(&[("kind", date_kind)]))
            && dict_eq(&r.domain, &dict(&[("kind", "date")]))
    };
    if name == "add_months"
        && matches!(family, "postgres" | "mysql")
        && values.len() == 2
        && tag == value.tag
        && (date(value) || timestamp(value))
        && values[1].tag == "Int"
        && !_typed_null(&values[1])
    {
        // Both engines clamp the day to the end of a shorter month.
        return Ok(same(value));
    }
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
    let tags: Vec<&str> = values.iter().map(|value| value.tag.as_str()).collect();
    if tag == "Int"
        && values.iter().all(|value| date(value) || timestamp(value))
        && calendar_types(name, tag, &tags, None)
        && let Some((low, high)) = calendar_range(name)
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
    _value_nodes(value, NodeOrder::Plan)
}

/// py: `_project/project_sql_emission_rows.py:10040`
/// Preorder image of one admitted tree in SQL rendering order.
pub fn rendered_value_nodes(value: &RowValue) -> Vec<RowValue> {
    _value_nodes(value, NodeOrder::Rendered)
}

/// `rendered_value_nodes` without the operands that the SQL writes again: they state no more
/// than their first writing.
pub fn required_value_nodes(value: &RowValue) -> Vec<RowValue> {
    _value_nodes(value, NodeOrder::Required)
}

/// The nodes that `_value_nodes` lists, and their order.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NodeOrder {
    Plan,
    Rendered,
    Required,
}

/// py: `_project/project_sql_emission_rows.py:10045`
pub fn _value_nodes(value: &RowValue, order: NodeOrder) -> Vec<RowValue> {
    let _frame = crate::frames::enter("_value_nodes");
    let mut result = vec![value.clone()];
    let mut extend = |operands: &mut dyn Iterator<Item = &RowValue>| {
        for operand in operands {
            result.extend(_value_nodes(operand, order));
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
            if order == NodeOrder::Rendered && !operation.repeats.is_empty() {
                extend(&mut operation.written().into_iter());
            } else {
                let count = operation.operands.len();
                let order = match order {
                    NodeOrder::Plan => (0..count).collect(),
                    NodeOrder::Rendered => operation.first_writings(),
                    // A call states the same in whichever order its SQL reads the operands.
                    NodeOrder::Required => rendered_operand_order(&operation.kind, count),
                };
                extend(&mut order.into_iter().map(|i| &operation.operands[i]));
            }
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
/// `(code, detail, expression ref, span of the read)`.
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
