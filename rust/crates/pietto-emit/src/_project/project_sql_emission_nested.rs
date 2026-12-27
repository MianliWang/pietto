//! Mirror of `pietto._project.project_sql_emission_nested` (`src/pietto/_project/project_sql_emission_nested.py`, 367 lines; Pietto 191f0eed).
#![allow(clippy::mutable_key_type)] // plan objects hash by identity (their address), not by interior state

use std::sync::Arc;

use pietto_plan::_project::project_sql_plan::{
    CompiledSQLCollect, ProjectSQLPlan, ProjectSQLPlanRef as Ref,
};
use pietto_plan::_project::project_sql_plan_nested::{ProjectSQLCollect, ProjectSQLUnnest};

use crate::_project::project_sql_emission_ast::{
    OrCompiled, Producer, SQLSymbol, Unit, plan_problem,
};
use crate::_project::project_sql_emission_contract::Blocker;
use crate::_project::project_sql_emission_results::{
    PortObject, ResultGroupColumn, ResultOrder, ResultOrderItem, RowResultBody,
};
use crate::_project::project_sql_emission_rows::{PlanRef, SQLBlockTarget, StageColumn};
use crate::_project::project_sql_emission_unnest::NestedRead;
use crate::py::ResultColumnOrResultGroupColumn as R;

/// py: `_project/project_sql_emission_nested.py:35`
/// The lateral's count column: `COUNT(*)` counts an all-NULL child row.
pub const COUNT: &str = "n";

/// A Collect read: the plan's, or the compiled plan's own record.
pub type CollectRef = OrCompiled<ProjectSQLCollect, CompiledSQLCollect>;
impl CollectRef {
    /// `collect.use`.
    pub fn use_ref(&self) -> PlanRef {
        match self {
            Self::Project(c) => c.r#use.clone().into(),
            Self::Compiled(c) => c.r#use.clone().into(),
        }
    }
    /// `collect.export`.
    pub fn export_ref(&self) -> PlanRef {
        match self {
            Self::Project(c) => c.export.clone().into(),
            Self::Compiled(c) => c.export.clone().into(),
        }
    }
    /// `collect.producer`.
    pub fn producer_ref(&self) -> PlanRef {
        match self {
            Self::Project(c) => c.producer.clone().into(),
            Self::Compiled(c) => c.producer.clone().into(),
        }
    }
    /// `collect.children`.
    pub fn child_refs(&self) -> Vec<PlanRef> {
        match self {
            Self::Project(c) => c.children.iter().cloned().map(Into::into).collect(),
            Self::Compiled(c) => c.children.iter().cloned().map(Into::into).collect(),
        }
    }
}

/// py: `_project/project_sql_emission_nested.py:40`
/// `ROW_NUMBER() OVER (ORDER BY <keys>) AS <symbol>`: one terminal's sequence. `order` is the
/// collected terminal's own ORDER; `scope` the alias the keys read; each key is
/// `(order item, column name, direction)`.
pub struct CollectOrdinal {
    pub order: Arc<ResultOrder>,
    pub scope: Arc<SQLSymbol>,
    pub keys: Vec<(Arc<ResultOrderItem>, String, String)>,
    pub symbol: Arc<SQLSymbol>,
}

/// py: `_project/project_sql_emission_nested.py:56`
/// One Collect read's single-row aggregate over its collected terminal. `arrays` are
/// `(child port, column read, ordering column, alias)` in child order; `wrapper` names the
/// DISTINCT terminal's ordinal wrapper; `sources` are the terminal's visible column names.
#[derive(Clone)]
pub struct CollectLateral {
    pub collect: CollectRef,
    pub target: Arc<SQLBlockTarget>,
    pub symbol: Arc<SQLSymbol>,
    pub arrays: Vec<(PlanRef, String, String, String)>,
    pub ordinal: Arc<CollectOrdinal>,
    pub wrapper: Option<Arc<SQLSymbol>>,
    pub sources: Vec<String>,
}

/// The cast of the element at `position` of a list, whose terminal hands a `numeric` without digits on
/// as it is.
pub fn element_cast(
    terminal: &crate::_project::project_sql_emission_results::RowResultBody,
    position: usize,
) -> Option<crate::_project::project_sql_emission_rows::ReadCast<'_>> {
    match terminal.columns.get(position)? {
        crate::py::ResultColumnOrResultGroupColumn::ResultColumn(c) => {
            c.column.char_source().filter(|cast| cast.digits())
        }
        _ => None,
    }
}

/// py: `_project/project_sql_emission_nested.py:76`
/// One nested export of a parent body: 1+F physical columns of its lateral. `carriers` are
/// `(lateral column, label, subject)`; `column` has no scalar realization.
#[derive(Clone)]
pub struct CollectColumn {
    pub ordinal: i64,
    pub export: PortObject,
    pub collect: CollectRef,
    pub lateral: Arc<CollectLateral>,
    pub symbol: Arc<SQLSymbol>,
    pub label: String,
    pub carriers: Vec<(String, String, PlanRef)>,
    pub column: Arc<StageColumn>,
}

/// Python identity (`eq=False`) equality and hash.
macro_rules! identity {
    ($($t:ty),* $(,)?) => {
        $(impl PartialEq for $t {
            fn eq(&self, other: &Self) -> bool {
                std::ptr::eq(self, other)
            }
        }
        impl Eq for $t {}
        impl std::hash::Hash for $t {
            fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
                std::ptr::hash(self, state)
            }
        })*
    };
}
identity!(CollectOrdinal, CollectLateral, CollectColumn);
name_debug!(CollectOrdinal, CollectLateral, CollectColumn);

/// py: `_project/project_sql_emission_nested.py:95`
/// Admit the exact PostgreSQL collection input, independently of its path; None where Python
/// raises one of the exceptions `unnest_admitted` catches.
pub fn _unnest_admitted(
    plan: &ProjectSQLPlan,
    unnest: &Arc<ProjectSQLUnnest>,
    family: &str,
) -> Option<bool> {
    use pietto_ast::ast_nodes::AuthoredJoinKind as K;
    use pietto_project_core::_project::model::ProjectResolvedTypeKind;
    if family != "postgres" || plan.unnests.len() != 1 {
        return Some(false);
    }
    let occurrences: Vec<_> = plan
        .unnests
        .iter()
        .filter(|v| Arc::ptr_eq(&v.r#ref, &unnest.r#ref))
        .collect();
    let collects: Vec<_> = plan
        .collects
        .iter()
        .filter(|v| Arc::ptr_eq(&v.r#ref, &unnest.collect))
        .collect();
    let joins: Vec<_> = plan
        .joins
        .iter()
        .filter(|v| Arc::ptr_eq(&v.r#ref, &unnest.join))
        .collect();
    let ([occurrence], [collect], [join]) = (&occurrences[..], &collects[..], &joins[..]) else {
        return Some(false);
    };
    if !Arc::ptr_eq(occurrence, unnest) {
        return Some(false);
    }
    let input = |reference: &Arc<Ref>| {
        plan.join_inputs
            .iter()
            .rfind(|v| Arc::ptr_eq(&v.r#ref, reference))
    };
    let (left, right) = (input(&join.inputs.0), input(&join.inputs.1));
    let source = plan
        .join_ports
        .iter()
        .rfind(|v| Arc::ptr_eq(&v.r#ref, &unnest.source));
    let (Some(left), Some(right), Some(source)) = (left, right, source) else {
        return Some(false);
    };
    let leaves = &unnest.semantic.nested_type.as_ref()?.element_fields;
    let tail = join.outputs.get(left.ports.len()..).unwrap_or(&[]);
    Some(
        matches!(join.kind, K::Cross | K::Inner | K::Left)
            && Arc::ptr_eq(&unnest.input, &right.r#ref)
            && right
                .producer
                .as_ref()
                .is_some_and(|p| Arc::ptr_eq(p, &unnest.definition))
            && source
                .input
                .as_ref()
                .is_some_and(|i| Arc::ptr_eq(i, &left.r#ref))
            && left
                .ports
                .iter()
                .filter(|p| Arc::ptr_eq(p, &unnest.source))
                .count()
                == 1
            && Arc::ptr_eq(
                &pietto_plan::_project::project_sql_plan_nested::collect_of(plan, &unnest.source)
                    .ok()?,
                collect,
            )
            && unnest.outputs.len() == tail.len()
            && unnest
                .outputs
                .iter()
                .zip(tail)
                .all(|(a, b)| Arc::ptr_eq(a, b))
            && unnest.outputs.len() == leaves.len()
            && !leaves.is_empty()
            && leaves.iter().all(|field| {
                let resolved = &field.field.resolved_type;
                resolved.kind == ProjectResolvedTypeKind::Builtin
                    && matches!(
                        resolved.name.as_str(),
                        "Int"
                            | "Bool"
                            | "Text"
                            | "Float"
                            | "Decimal"
                            | "Date"
                            | "Timestamp"
                            | "UUID"
                    )
            }),
    )
}

/// py: `_project/project_sql_emission_nested.py:136`
/// Fail closed when an exact collection-input proof cannot be formed.
pub fn unnest_admitted(
    plan: &ProjectSQLPlan,
    unnest: &Arc<ProjectSQLUnnest>,
    family: &str,
) -> bool {
    _unnest_admitted(plan, unnest, family).unwrap_or(false)
}

/// py: `_project/project_sql_emission_nested.py:144`
/// Admit each exact PostgreSQL Collect in the verified relation closure.
pub fn collect_admitted(
    plan: &ProjectSQLPlan,
    collect: &Arc<ProjectSQLCollect>,
    family: &str,
) -> bool {
    let blocks: Vec<_> = plan
        .blocks
        .iter()
        .filter(|b| Arc::ptr_eq(&b.r#ref, &collect.block))
        .collect();
    let definitions = match &blocks[..] {
        [block] => plan
            .bindings
            .definitions
            .iter()
            .filter(|d| Arc::ptr_eq(&d.r#ref, &block.definition))
            .count(),
        _ => 0,
    };
    let occurrences: Vec<_> = plan
        .collects
        .iter()
        .filter(|v| Arc::ptr_eq(&v.r#ref, &collect.r#ref))
        .collect();
    family == "postgres"
        && matches!(&occurrences[..], [only] if Arc::ptr_eq(only, collect))
        && blocks.len() == 1
        && definitions == 1
}

/// The collected terminal a lateral reads (`lateral.target.producer`, a result body).
fn terminal_body(target: &SQLBlockTarget) -> &Arc<RowResultBody> {
    match &target.producer {
        Producer::Unit(Unit::Result(body)) => body,
        _ => panic!("AttributeError: a Collect reads a result body"),
    }
}

/// py: `_project/project_sql_emission_nested.py:160`
/// The child field labels: the collected terminal's own visible exports.
pub fn field_names(lateral: &CollectLateral) -> Vec<String> {
    terminal_body(&lateral.target)
        .columns
        .iter()
        .map(|column| match column {
            R::ResultColumn(c) => c.export.name().to_owned(),
            R::ResultGroupColumn(c) => c.export.name().to_owned(),
        })
        .collect()
}

/// py: `_project/project_sql_emission_nested.py:167`
/// The private ordinal column of one collected terminal without DISTINCT: named after the
/// terminal's visible columns, restating its ORDER items under its own result scope. None for
/// a DISTINCT terminal (each read wraps it instead) or a terminal without ORDER.
pub fn ordinal_terminal(body: &RowResultBody) -> Option<Arc<CollectOrdinal>> {
    let order = body.order.as_ref().filter(|_| body.distinct.is_none())?;
    let width = body.columns.len() as i64;
    Some(Arc::new(CollectOrdinal {
        order: order.clone(),
        scope: body.scan.symbol.clone(),
        keys: order
            .items
            .iter()
            .map(|item| (item.clone(), item.read.name.clone(), item.direction.clone()))
            .collect(),
        symbol: SQLSymbol::new(width, order.order.r#ref(), format!("c{width}")),
    }))
}

/// `column.export.ref` / `column.read` of a result body's column.
fn result_column_parts(column: &R) -> (&PortObject, &Arc<StageColumn>) {
    match column {
        R::ResultColumn(c) => (&c.export, &c.read),
        R::ResultGroupColumn(c) => (&c.export, &c.read),
    }
}

/// py: `_project/project_sql_emission_nested.py:187`
/// Realize one Collect read as its parent column and that column's lateral. `export` is the
/// parent's nested export, `terminal` the terminal port of the parent column at `position`;
/// `final` labels the carriers with the field and child labels.
pub fn realize_collect(
    collect: &CollectRef,
    target: &Arc<SQLBlockTarget>,
    export: &PortObject,
    position: i64,
    r#final: bool,
    terminal: PlanRef,
) -> Result<Arc<CollectColumn>, Arc<Blocker>> {
    use pietto_semantic::semantic::source_connectors::identifier_valid;
    let collect_ref = collect.r#ref();
    let refused = |detail: &str| plan_problem("PIE-B1001", detail, &collect_ref, None);
    let children = &collect.child_refs();
    if target.r#use.r#ref() != collect.use_ref()
        || target.source.is_some()
        || export.plan_ref() != collect.export_ref()
    {
        return Err(refused("internal_collect_read_drift"));
    }
    let unit = match &target.producer {
        Producer::Unit(Unit::Result(unit))
            if unit.order.is_some()
                && unit.definition.original.r#ref() == collect.producer_ref() =>
        {
            unit
        }
        _ => return Err(refused("internal_collect_terminal_without_order")),
    };
    let order = unit.order.as_ref().expect("checked above");
    if children.is_empty()
        || children.len() != unit.columns.len()
        || unit
            .columns
            .iter()
            .zip(children)
            .any(|(column, child)| result_column_parts(column).0.plan_ref() != *child)
    {
        return Err(refused("internal_collect_children_drift"));
    }
    // Python reads `project_sql_emission_ast.identifier_valid` at call time (test seam).
    #[cfg(feature = "forge-hooks")]
    let identifier_valid =
        crate::_project::forge_hooks::hook::<fn(&str, &str, bool, bool) -> bool>(
            "project_sql_emission_ast.identifier_valid",
        )
        .unwrap_or(identifier_valid);
    for column in &unit.columns {
        let export = result_column_parts(column).0;
        if !identifier_valid(export.name(), "postgres", true, false) {
            return Err(plan_problem(
                "PIE-B1002",
                "output_label_unrepresentable",
                &export.plan_ref(),
                None,
            ));
        }
    }
    let mut sources = Vec::new();
    for index in 0..children.len() as i64 {
        let Some(read) = crate::_project::project_sql_emission_rows::block_column(target, index)
        else {
            return Err(refused("internal_collect_children_drift"));
        };
        sources.push(read.0);
    }
    let n = target.r#use.r#ref().position();
    let width = children.len() as i64;
    let (ordinal, wrapper, reads) = if unit.distinct.is_none() {
        let Some(ordinal) = &unit.ordinal else {
            return Err(refused("internal_collect_terminal_without_ordinal"));
        };
        (ordinal.clone(), None, sources.clone())
    } else {
        if unit.ordinal.is_some() {
            return Err(refused("internal_collect_ordinal_inside_distinct"));
        }
        let wrapper = SQLSymbol::new(0, collect_ref.clone(), format!("d{n}"));
        let mut keys = Vec::new();
        for item in &order.items {
            let visible: Vec<usize> = unit
                .columns
                .iter()
                .enumerate()
                .filter(|(_, column)| Arc::ptr_eq(result_column_parts(column).1, &item.read))
                .map(|(index, _)| index)
                .collect();
            let [at] = visible[..] else {
                return Err(refused("internal_collect_order_key_not_visible"));
            };
            keys.push((item.clone(), sources[at].clone(), item.direction.clone()));
        }
        let ordinal = Arc::new(CollectOrdinal {
            order: order.clone(),
            scope: wrapper.clone(),
            keys,
            symbol: SQLSymbol::new(width, order.order.r#ref(), format!("c{width}")),
        });
        (
            ordinal,
            Some(wrapper),
            (0..width).map(|index| format!("c{index}")).collect(),
        )
    };
    let lateral = Arc::new(CollectLateral {
        collect: collect.clone(),
        target: target.clone(),
        symbol: SQLSymbol::new(0, collect_ref.clone(), format!("g{n}")),
        arrays: children
            .iter()
            .enumerate()
            .map(|(index, child)| {
                (
                    child.clone(),
                    reads[index].clone(),
                    ordinal.symbol.name.clone(),
                    format!("a{index}"),
                )
            })
            .collect(),
        ordinal,
        wrapper,
        sources,
    });
    let label = if r#final {
        export.name().to_owned()
    } else {
        format!("c{position}")
    };
    let names = field_names(&lateral);
    let mut carriers = vec![(COUNT.to_owned(), label.clone(), export.plan_ref())];
    for (index, (child, _, _, alias)) in lateral.arrays.iter().enumerate() {
        let name = if r#final {
            names[index].clone()
        } else {
            format!("c{position}_{index}")
        };
        carriers.push((alias.clone(), name, child.clone()));
    }
    // A nested group has no scalar realization.
    let column = StageColumn {
        position,
        name: label.clone(),
        terminal,
        realization: None,
        field: None,
        source_port: None,
        literal: None,
        scope: None,
        aggregate: None,
        window: None,
        mean: None,
    };
    Ok(Arc::new(CollectColumn {
        ordinal: position,
        export: export.clone(),
        collect: collect.clone(),
        lateral,
        symbol: SQLSymbol::new(position + 1, export.plan_ref(), label.clone()),
        label,
        carriers,
        column: Arc::new(column),
    }))
}

/// A nested group column: a Collect read, or a result group carrying one whole.
#[derive(Debug, Clone)]
pub enum GroupColumn {
    Collect(Arc<CollectColumn>),
    Result(Arc<ResultGroupColumn>),
}
impl GroupColumn {
    /// `column.column`.
    pub fn column(&self) -> &Arc<StageColumn> {
        match self {
            Self::Collect(c) => &c.column,
            Self::Result(c) => &c.column,
        }
    }
    /// `column.carriers`.
    pub fn carriers(&self) -> &[(String, String, PlanRef)] {
        match self {
            Self::Collect(c) => &c.carriers,
            Self::Result(c) => &c.carriers,
        }
    }
}

/// py: `_project/project_sql_emission_nested.py:303`
/// The one original Collect beneath a sequence of whole-group carries (a result group's
/// `group` is always that Collect, so the walk is one step).
pub fn original_group(column: &GroupColumn) -> Option<Arc<CollectColumn>> {
    match column {
        GroupColumn::Collect(collect) => Some(collect.clone()),
        GroupColumn::Result(group) => group.group.clone(),
    }
}

/// py: `_project/project_sql_emission_nested.py:314`
/// Carry the exact count/array group through a JOIN or projection (ValueError on a drifted
/// read).
pub fn carry_group(
    read: &NestedRead,
    export: &PortObject,
    position: i64,
    r#final: bool,
    terminal: &PortObject,
    expression: Option<PlanRef>,
) -> Arc<ResultGroupColumn> {
    let group = original_group(&read.group)
        .filter(|group| read.arrays.len() == group.collect.child_refs().len())
        .unwrap_or_else(|| panic!("ValueError: internal_collect_read_drift"));
    let label = if r#final {
        export.name().to_owned()
    } else {
        format!("c{position}")
    };
    let names = field_names(&group.lateral);
    let labels: Vec<String> = std::iter::once(label.clone())
        .chain(if r#final {
            names
        } else {
            (0..names.len())
                .map(|i| format!("c{position}_{i}"))
                .collect()
        })
        .collect();
    let subjects: Vec<PlanRef> = std::iter::once(export.plan_ref())
        .chain(group.collect.child_refs())
        .collect();
    let counts: Vec<String> = std::iter::once(read.count.clone())
        .chain(read.arrays.iter().cloned())
        .collect();
    assert!(
        counts.len() == labels.len() && labels.len() == subjects.len(),
        "ValueError: zip() arguments differ in length"
    );
    let mut source = (**read.group.column()).clone();
    source.position = position;
    source.name = read.count.clone();
    source.scope = read.scope.clone();
    let mut column = source.clone();
    column.name = label.clone();
    column.terminal = terminal.plan_ref();
    column.scope = None;
    Arc::new(ResultGroupColumn {
        ordinal: position,
        export: export.clone(),
        projection_port: read.port.clone(),
        read: Arc::new(source),
        output: terminal.clone(),
        stages: Vec::new(),
        symbol: SQLSymbol::new(position + 1, export.plan_ref(), label.clone()),
        label,
        column: Arc::new(column),
        group: Some(group),
        carriers: counts
            .into_iter()
            .zip(labels)
            .zip(subjects)
            .map(|((a, b), c)| (a, b, c))
            .collect(),
        expression,
    })
}

/// py: `_project/project_sql_emission_nested.py:348`
/// Physical columns of one generated unit: a nested group is 1+F columns and a collected
/// terminal's ordinal is one more.
pub fn physical_width(unit: &Unit) -> i64 {
    use crate::_project::project_sql_emission_ast::RowColumn;
    let groups = |carriers: usize| carriers as i64;
    match unit {
        Unit::Row(u) => u
            .columns
            .iter()
            .map(|column| match column {
                RowColumn::Collect(c) => groups(c.carriers.len()),
                RowColumn::ResultGroup(c) => groups(c.carriers.len()),
                _ => 1,
            })
            .sum(),
        Unit::Result(u) => {
            u.columns
                .iter()
                .map(|column| match column {
                    R::ResultGroupColumn(c) => groups(c.carriers.len()),
                    R::ResultColumn(_) => 1,
                })
                .sum::<i64>()
                + i64::from(u.ordinal.is_some())
        }
        Unit::Join(u) => u
            .columns
            .iter()
            .map(|column| match column {
                crate::_project::project_sql_emission_joins::JoinOutput::Group(c) => {
                    groups(c.carriers.len())
                }
                _ => 1,
            })
            .sum(),
        Unit::Set(u) => u.columns.len() as i64,
        Unit::Values(u) => u.columns.len() as i64,
    }
}

/// py: `_project/project_sql_emission_nested.py:360`
/// The lateral (join, SELECT, FROM, alias, ON), its count, each array's aggregate, ORDER BY
/// and parent carrier column, and a DISTINCT wrapper's SELECT, FROM, carried columns and
/// ordinal.
pub fn node_count(lateral: &CollectLateral) -> i64 {
    let mut total = 5 + 1 + 3 * lateral.arrays.len() as i64;
    if lateral.wrapper.is_some() {
        total += 2 + lateral.sources.len() as i64 + 1 + lateral.ordinal.keys.len() as i64;
    }
    total
}
