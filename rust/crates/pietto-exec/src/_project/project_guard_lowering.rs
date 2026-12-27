//! Mirror of `pietto._project.project_guard_lowering` (`src/pietto/_project/project_guard_lowering.py`, 134 lines; Pietto 191f0eed).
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

use std::sync::Arc;

use pietto_emit::_project::project_sql_emission_ast::{Producer, Unit};
use pietto_emit::_project::project_sql_emission_joins::JoinInput;
use pietto_emit::_project::project_sql_emission_rendering::{
    MysqlNeeds, RenderedSQL, RenderingEvent, mysql_hint, mysql_needs,
};
use pietto_emit::_project::project_sql_emission_results::ResultOrderItem;
use pietto_emit::py::ResultColumnOrResultGroupColumn as R;
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_results::_project::project_result_output::OutputUnit;

use crate::_project::project_guard_program::{GuardProgram, GuardStatement, value_error};
use crate::_project::project_refinement_order::KeyOrder;

/// py: `_project/project_guard_lowering.py:16`
/// One complete unit of the independently verified original AST and its rendering events.
pub struct OriginalFragment {
    pub unit: OutputUnit,
    pub events: Vec<Arc<RenderingEvent>>,
    pub position: i64,
    /// The columns that its CTE has after those of its unit, for the guards of MySQL.
    pub told: Vec<String>,
}
impl std::fmt::Debug for OriginalFragment {
    /// The dataclass repr (`unit` and `events` are `repr=False`).
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "OriginalFragment(position={})", self.position)
    }
}
impl PartialEq for OriginalFragment {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for OriginalFragment {}
impl std::hash::Hash for OriginalFragment {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// An extra ORDER BY read of the final unit: `(name, alias, read, item)`.
pub type OrderRead = (String, String, String, Arc<ResultOrderItem>);

/// The hint of the original's own SELECT, which `statement` of its fragments takes too: its
/// windows are among them. Its guards are EXISTS, so only one without them takes
/// `MysqlNeeds::many`. Empty on PostgreSQL.
pub fn original_hint(statement: &GuardStatement) -> Result<String, Raised> {
    let program = &statement.program;
    let rendered = program.preparation.artifact.fields().rendered();
    let hint = (rendered.events.iter()).find(|event| event.role == "statement_hint");
    let text = hint.map_or(Some(&[][..]), |event| {
        (rendered.sql).get(event.start as usize..event.end as usize)
    });
    let hint = (text.and_then(|text| std::str::from_utf8(text).ok()))
        .ok_or_else(|| value_error("GUARD_ORIGINAL_HINT"))?;
    Ok(match hint.strip_suffix(' ').and_then(mysql_needs) {
        Some(needs) if statement.kind != "data" => {
            let needs = MysqlNeeds {
                many: None,
                ..needs
            };
            format!("{} ", mysql_hint(needs))
        }
        _ => hint.to_owned(),
    })
}

/// py: `_project/project_guard_lowering.py:22`
pub fn original_fragments(program: &GuardProgram) -> Result<Vec<OriginalFragment>, Raised> {
    let rendered = program.preparation.artifact.fields().rendered();
    let role = |name: &str| -> Vec<&Arc<RenderingEvent>> {
        rendered.events.iter().filter(|e| e.role == name).collect()
    };
    let (openings, endings) = (role("cte_body_open"), role("cte_body_close"));
    let units = &program.output.units;
    if openings.len() + 1 != units.len() || openings.len() != endings.len() {
        return Err(value_error("GUARD_ORIGINAL_UNIT_RANGES"));
    }
    let mut ranges: Vec<(i64, i64)> = (openings.iter().zip(&endings))
        .map(|(a, b)| (a.end, b.start))
        .collect();
    let body = role("with_body");
    ranges.push((
        body.first().map_or(0, |event| event.end),
        rendered.sql.len() as i64,
    ));
    Ok((units.iter().zip(ranges).enumerate())
        .map(|(i, (unit, (low, high)))| OriginalFragment {
            unit: unit.clone(),
            events: (rendered.events.iter())
                .filter(|e| low <= e.start && e.end <= high)
                // The guard statement places the spaces and the hint of its own text.
                .filter(|e| !matches!(e.role.as_str(), "value_space" | "statement_hint"))
                .cloned()
                .collect(),
            position: i as i64,
            told: (openings.get(i)).map_or_else(Vec::new, |open| told(rendered, open)),
        })
        .collect())
}

/// The names of these columns, by their labels in the CTE's body, which a set or a derived table in
/// it can repeat.
pub fn told(rendered: &RenderedSQL, open: &RenderingEvent) -> Vec<String> {
    let mut names = Vec::new();
    for pair in rendered.events.windows(2) {
        let [alias, column] = pair else { continue };
        let labels = (&*alias.role, &*column.role) == ("kept_alias", "kept_column");
        if !labels || alias.subject != open.subject {
            continue;
        }
        let name = rendered.sql.get(column.start as usize..column.end as usize);
        let name = String::from_utf8_lossy(name.unwrap_or_default()).replace('`', "");
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

/// py: `_project/project_guard_lowering.py:42`
/// Carry only the original final order, without selecting a tie refinement: the extra reads and
/// the `(name, order)` keys.
pub fn terminal_order(
    program: &GuardProgram,
) -> Result<(Vec<OrderRead>, Vec<(String, KeyOrder)>), Raised> {
    let Some(OutputUnit::Unit(Unit::Result(unit))) = program.output.units.last() else {
        return Ok((Vec::new(), Vec::new()));
    };
    let Some(order) = &unit.order else {
        return Ok((Vec::new(), Vec::new()));
    };
    let (mut extra, mut ordered) = (Vec::new(), Vec::new());
    for (position, item) in order.items.iter().enumerate() {
        let name = if unit.distinct.is_some() {
            let matches: Vec<usize> = (unit.columns.iter().enumerate())
                .filter(|(_, column)| {
                    let read = match column {
                        R::ResultColumn(c) => &c.read,
                        R::ResultGroupColumn(c) => &c.read,
                    };
                    read.terminal == item.read.terminal && read.name == item.read.name
                })
                .map(|(i, _)| i)
                .collect();
            let [index] = matches[..] else {
                return Err(value_error("GUARD_DISTINCT_ORDER_CORRESPONDENCE"));
            };
            format!("{}v{index}", program.prefix)
        } else {
            let name = format!("{}o{position}", program.prefix);
            extra.push((
                name.clone(),
                unit.scan.symbol.name.clone(),
                item.read.name.clone(),
                item.clone(),
            ));
            name
        };
        let realization =
            (item.read.realization.as_deref()).ok_or_else(|| value_error("GUARD_ORDER"))?;
        let order = KeyOrder::authored(&item.direction, item.nulls, realization)
            .map_err(|error| value_error(&error.0))?;
        ordered.push((name, order));
    }
    Ok((extra, ordered))
}

/// The relation names a refined guard may read for `item` (Python's identity matches): the
/// refinement's `{prefix}source{i}` for each source position holding its producer, else the
/// terminal of each unit refinement of its producer. `true` with a source producer.
pub(crate) fn refined_names(
    query: &crate::_project::project_refinement::RefinedQuery,
    item: &JoinInput,
) -> (bool, Vec<String>) {
    match &item.producer {
        Producer::Source(producer) => (
            true,
            (query.original.fields().sources().iter().enumerate())
                .filter(|(_, source)| Arc::ptr_eq(source, producer))
                .map(|(i, _)| format!("{}source{i}", query.prefix))
                .collect(),
        ),
        Producer::Unit(unit) => (
            false,
            (query.units.iter())
                .filter(|u| u.original.same(&OutputUnit::Unit(unit.clone())))
                .map(|u| u.terminal.clone())
                .collect(),
        ),
        Producer::Unnest(_) => (false, Vec::new()),
    }
}

/// py: `_project/project_guard_lowering.py:66`
/// Complete refined producer terminals; no page predicate enters a guard. No released path runs
/// one: a path that does takes it through `mysql_reads` first, as a page does.
///
/// # Errors
/// `ValueError` GUARD_REFINED_STATEMENT; Python's unpacking `ValueError`, `AttributeError` of
/// an equality without a scope, `IndexError` of a missing control.
pub fn refined_guard_syntax(
    statement: &GuardStatement,
) -> Result<crate::_project::project_refinement_rendering::Statement, Raised> {
    use crate::_project::project_guard_program::scope_name;
    use crate::_project::project_refinement_rendering::{
        Arg, Expr, Relation, Select, Source, Statement, conjunction, integer, r#ref,
    };
    use crate::py::{IntOrExpr, SelectOrSetQuery};
    let program = &statement.program;
    let Some(query) = program
        .refinement
        .as_ref()
        .filter(|_| statement.kind == "guard")
    else {
        return Err(value_error("GUARD_REFINED_STATEMENT"));
    };
    let relation = |item: &JoinInput| -> Result<Source, Raised> {
        let (_, names) = refined_names(query, item);
        let [name] = &names[..] else {
            return Err(Raised::value_error(&if names.is_empty() {
                "not enough values to unpack (expected 1, got 0)".to_owned()
            } else {
                "too many values to unpack (expected 1)".to_owned()
            }));
        };
        Ok(Source::Relation(Arc::new(Relation {
            name: vec![name.clone()],
            alias: item.symbol.name.clone(),
        })))
    };
    let control = |i: usize| -> Result<IntOrExpr, Raised> {
        let control = (statement.controls.get(i))
            .ok_or_else(|| Raised::new("IndexError", "tuple index out of range"))?;
        Ok(IntOrExpr::Expr(Expr::new(
            "guard_control",
            vec![Arg::Control(control.clone())],
        )))
    };
    let one = || vec![(format!("{}one", program.prefix), integer(1))];
    let mut columns = Vec::new();
    for (i, subject) in statement.subjects.iter().enumerate() {
        let unit = &subject.unit;
        let mut condition = Vec::new();
        for e in &unit.equalities {
            condition.push(Expr::new(
                "=",
                vec![
                    Arg::Expr(r#ref(&scope_name(&e.left_scope)?, &e.left.name)),
                    Arg::Expr(r#ref(&scope_name(&e.right_scope)?, &e.right.name)),
                ],
            ));
        }
        condition.extend((unit.predicate.clone()).map(|predicate| {
            Expr::new(
                "original_scalar",
                vec![Arg::Value(predicate), Arg::Str(String::new())],
            )
        }));
        let second = Select {
            r#where: Some(conjunction(condition)),
            limit: Some(control(0)?),
            offset: control(1)?,
            ..Select::new(one(), Some(relation(&subject.inputs.1)?))
        };
        let exists = |query: Select| {
            Expr::new(
                "exists",
                vec![Arg::Query(SelectOrSetQuery::Select(Arc::new(query)))],
            )
        };
        let bad = Select {
            r#where: Some(exists(second)),
            ..Select::new(one(), Some(relation(&subject.inputs.0)?))
        };
        let case = Expr::new(
            "case",
            vec![
                Arg::Expr(exists(bad)),
                Arg::Expr(integer(1)),
                Arg::Expr(integer(0)),
            ],
        );
        columns.push((
            format!("{}g{i}", program.prefix),
            Expr::new("cast_integer", vec![Arg::Expr(case)]),
        ));
    }
    Ok(Statement {
        ctes: query.statement.ctes.clone(),
        query: Arc::new(Select::new(columns, None)),
    })
}
