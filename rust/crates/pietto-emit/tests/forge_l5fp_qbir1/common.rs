//! Lane helpers: `_pietto_sql_nested_collect` (a Collect grafted by hand onto a real flat
//! PostgreSQL emission) and `_pietto_sql_nested_unnest` (an Unnest grafted the same way), over
//! the recorded flat stand-ins. Python passes `None` for a Collect's `semantic`/`fact` and an
//! Unnest's `definition`/`semantic` ("emission reads neither"); the Rust records hold them, so
//! the stand-ins borrow them from the real nested `wired::retained` plan.
#![allow(dead_code)]

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use pietto_emit::_project::project_sql_emission_ast::Producer;
use pietto_emit::_project::project_sql_emission_ast::{RowBody, RowColumn, Unit};
use pietto_emit::_project::project_sql_emission_contract::PreparedEmission;
use pietto_emit::_project::project_sql_emission_nested::{
    CollectColumn, CollectLateral, CollectOrdinal, CollectRef, realize_collect,
};
use pietto_emit::_project::project_sql_emission_rendering::{
    RenderedSQL, render_join_sql, render_row_sql,
};
use pietto_emit::_project::project_sql_emission_results::{
    PortObject, ResultGroupColumn, RowResultBody, build_result_body,
};
use pietto_emit::_project::project_sql_emission_rows::{
    PlanRef, RowValue, SQLBlockTarget, value_nodes,
};
use pietto_emit::py::{
    ResultColumnOrResultGroupColumn as R, SQLRowQueryOrCompiledSQLQuery,
    SQLSelectOrSQLRowQueryOrSQLJoinQuery as Query,
};
use pietto_plan::_project::project_sql_plan::{
    ProjectSQLPlan, ProjectSQLPlanRef, ProjectSQLPlanRefKind,
};
use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLStageKind;
use pietto_plan::_project::project_sql_plan_nested::{ProjectSQLCollect, ProjectSQLUnnest};
use pietto_plan::_project::project_sql_plan_results::{ProjectSQLOrder, ProjectSQLResultLimit};
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};

use crate::forge::{
    Case, Graft, build_case, copy_body, copy_result, records, target_with_producer, units,
    with_units,
};
use crate::forge_l5fp_qbir1::FIXTURE;

// ---- Fixtures ----

/// `tests/<file>.py::<function><param>` (param: `""` or `"[id]"`).
pub fn node(file: &str, function: &str, param: &str) -> String {
    format!("tests/{file}.py::{function}{param}")
}

/// The recorded `build_case` call `call` of the exact node id `node`.
pub fn emit(node: &str, call: usize) -> Case {
    let found: Vec<_> = (records(FIXTURE).into_iter())
        .filter(|record| record.test == node && record.call == call)
        .collect();
    assert_eq!(found.len(), 1, "{node} call {call}");
    build_case(&found[0])
}

/// One table of `tests/fixtures/forge_l5fp_qbir1_tables.json` (`collect` or `unnest`).
pub fn table(section: &str, name: &str) -> Value {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/forge_l5fp_qbir1_tables.json");
    let data = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let all = loads(&PyStr::from(data.as_str()), &mut Hooks::default()).expect("tables");
    get(get(&all, section), name).clone()
}

pub fn get<'a>(value: &'a Value, name: &str) -> &'a Value {
    let Value::Object(pairs) = value else {
        panic!("not an object")
    };
    &pairs
        .iter()
        .find(|(key, _)| *key == Key::Str(PyStr::from(name)))
        .unwrap_or_else(|| panic!("no {name}"))
        .1
}

pub fn keys(value: &Value) -> Vec<String> {
    let Value::Object(pairs) = value else {
        panic!("not an object")
    };
    (pairs.iter())
        .map(|(key, _)| match key {
            Key::Str(key) => key.as_str().expect("UTF-8").to_owned(),
            _ => panic!("key"),
        })
        .collect()
}

pub fn s(value: &Value) -> String {
    let Value::Str(text) = value else {
        panic!("not a string: {value:?}")
    };
    text.as_str().expect("UTF-8").to_owned()
}

pub fn n(value: &Value) -> usize {
    let Value::Int(value) = value else {
        panic!("not an int: {value:?}")
    };
    value.decimal_unlimited().parse().expect("int")
}

pub fn items(value: &Value) -> Vec<Value> {
    let Value::Array(items) = value else {
        panic!("not a list: {value:?}")
    };
    items.clone()
}

/// A `{position: use}` reads table as sorted pairs.
pub fn reads(value: &Value) -> Vec<(usize, usize)> {
    let mut found: Vec<(usize, usize)> = (keys(value).iter())
        .map(|key| (key.parse().expect("position"), n(get(value, key))))
        .collect();
    found.sort();
    found
}

// ---- Copies of the nested emission records (`dataclasses.replace`). ----

macro_rules! graftable {
    ($($ty:path { $($field:ident),* $(,)? })*) => {$(
        impl Graft for $ty {
            fn forge_copy(&self) -> Self {
                Self { $($field: self.$field.clone()),* }
            }
        }
    )*};
}

graftable! {
    CollectColumn { ordinal, export, collect, lateral, symbol, label, carriers, column }
    CollectLateral { collect, target, symbol, arrays, ordinal, wrapper, sources }
    CollectOrdinal { order, scope, keys, symbol }
    ResultGroupColumn { ordinal, export, projection_port, read, output, stages, symbol, label, column, group, carriers, expression }
    ProjectSQLCollect { r#ref, block, export, r#use, producer, children, captures, semantic, fact }
    ProjectSQLUnnest { r#ref, join, input, definition, source, collect, outputs, semantic }
    pietto_emit::_project::project_sql_emission_unnest::NestedRead { position, port, scope, group, count, arrays, children }
    pietto_emit::_project::project_sql_emission_joins::JoinBody { join, index, inputs, equalities, predicate, latest, columns, symbol, cte_columns, membership, sentinel, narrowed }
    pietto_plan::_project::project_sql_plan_joins::ProjectSQLJoin { r#ref, definition, position, source, kind, rows, inputs, outputs, equalities, on, site, properties }
}

// ---- Facts the stand-in records borrow (never read by emission). ----

thread_local! {
    static WIRED: (Arc<ProjectSQLCollect>, Arc<ProjectSQLUnnest>) = {
        let case = emit("wired::retained", 0);
        let plan = plan(case.artifact().request.as_ref());
        (plan.collects[0].clone(), plan.unnests[0].clone())
    };
}

/// A real Collect and Unnest record (for their `semantic`/`fact`/`definition`).
pub fn wired() -> (Arc<ProjectSQLCollect>, Arc<ProjectSQLUnnest>) {
    WIRED.with(|wired| wired.clone())
}

pub fn plan(request: &PreparedEmission) -> Arc<ProjectSQLPlan> {
    request
        .plan()
        .unwrap_or_else(|error| panic!("{}", error.message))
}

/// `_CollectRef(position)` / `_UnnestRef(position)`: a new ref compared by identity.
pub fn stand_in_ref(
    plan: &ProjectSQLPlan,
    kind: ProjectSQLPlanRefKind,
    position: i64,
) -> Arc<ProjectSQLPlanRef> {
    Arc::new(ProjectSQLPlanRef {
        scope: plan.scope.clone(),
        kind,
        position,
    })
}

// ---- `_pietto_sql_nested_collect` ----

/// `query.bodies` or `query.units`.
pub fn all_units(query: &Query) -> Vec<Unit> {
    units(query)
}

/// `render_row_sql` / `render_join_sql` of a query.
pub fn render(case: &Case, query: &Query) -> Arc<RenderedSQL> {
    match query {
        Query::SQLRowQuery(q) => render_row_sql(
            &case.ast,
            &SQLRowQueryOrCompiledSQLQuery::SQLRowQuery(q.clone()),
        ),
        Query::SQLJoinQuery(q) => render_join_sql(&case.ast, q),
        _ => panic!("not a row or JOIN query"),
    }
    .unwrap_or_else(|error| panic!("{error:?}"))
}

pub fn sql(rendered: &RenderedSQL) -> String {
    String::from_utf8(rendered.sql.clone()).expect("UTF-8")
}

/// `block_targets(query)`: every realized block read target, by use position.
pub fn block_targets(query: &Query) -> BTreeMap<i64, Arc<SQLBlockTarget>> {
    let mut found = BTreeMap::new();
    for unit in units(query) {
        let Unit::Row(body) = unit else { continue };
        let mut values: Vec<RowValue> = (body.columns.iter())
            .filter_map(|column| match column {
                RowColumn::Value(column) => Some(column.value.clone()),
                _ => None,
            })
            .collect();
        values.extend(body.predicate.iter().map(|p| p.value.clone()));
        for value in values {
            for node in value_nodes(&value) {
                if let RowValue::SQLBlockRead(read) = node {
                    found
                        .entry(read.target.r#use.project().r#ref.position)
                        .or_insert_with(|| read.target.clone());
                }
            }
        }
    }
    found
}

/// `target.producer` as the result body it is.
pub fn result_of(producer: &Producer) -> Arc<RowResultBody> {
    match producer {
        Producer::Unit(Unit::Result(result)) => result.clone(),
        _ => panic!("not a result body"),
    }
}

/// `with_ordinal(request, terminal)`: the terminal rebuilt as a Collect reads it.
pub fn with_ordinal(
    case: &Case,
    request: &PreparedEmission,
    terminal: &RowResultBody,
) -> Arc<RowResultBody> {
    result_over(
        case,
        request,
        terminal,
        &terminal.scan.body,
        terminal.symbol.is_none(),
        true,
    )
    .unwrap_or_else(|problem| panic!("{problem:?}"))
}

/// `build_result_body(request, result.definition, result.boundaries, projection,
/// index=result.index, final=result.final, inline=..., ordinal=...)`.
pub fn result_over(
    case: &Case,
    request: &PreparedEmission,
    result: &RowResultBody,
    projection: &Arc<RowBody>,
    inline: bool,
    ordinal: bool,
) -> Result<Arc<RowResultBody>, Arc<pietto_emit::_project::project_sql_emission_contract::Blocker>>
{
    let boundaries: Vec<_> = (result.boundaries.iter())
        .map(|b| b.project().clone())
        .collect();
    build_result_body(
        &case.ast,
        request,
        &result.definition,
        &boundaries,
        projection,
        result.index,
        result.r#final,
        inline,
        ordinal,
        None,
    )
}

/// `plan_order_limit(plan, producer)`.
pub fn plan_order_limit(
    plan: &ProjectSQLPlan,
    producer: &Arc<ProjectSQLPlanRef>,
) -> (Arc<ProjectSQLOrder>, Option<Arc<ProjectSQLResultLimit>>) {
    let owner: HashMap<*const ProjectSQLPlanRef, &Arc<ProjectSQLPlanRef>> =
        (plan.result_boundaries.iter())
            .map(|b| (Arc::as_ptr(&b.r#ref), &b.definition))
            .collect();
    let owned =
        |boundary: &Arc<ProjectSQLPlanRef>| Arc::ptr_eq(owner[&Arc::as_ptr(boundary)], producer);
    let orders: Vec<_> = plan.orders.iter().filter(|o| owned(&o.boundary)).collect();
    assert_eq!(orders.len(), 1);
    let limits: Vec<_> = (plan.result_limits.iter())
        .filter(|v| owned(&v.boundary))
        .collect();
    (orders[0].clone(), limits.first().map(|l| (*l).clone()))
}

/// `Collected`: a flat query with Collect columns attached, and what built them.
pub struct Collected {
    pub case: Case,
    pub query: Query,
    pub parent: Arc<RowBody>,
    pub columns: Vec<Arc<CollectColumn>>,
    pub records: Vec<Arc<ProjectSQLCollect>>,
    pub orders: Vec<Arc<ProjectSQLOrder>>,
    pub limits: Vec<Option<Arc<ProjectSQLResultLimit>>>,
}

impl Collected {
    pub fn request(&self) -> &Arc<PreparedEmission> {
        &self.case.artifact().request
    }

    pub fn render(&self) -> Arc<RenderedSQL> {
        render(&self.case, &self.query)
    }

    /// `_problems(collected, index, parent=..., column=...)`.
    pub fn problems(
        &self,
        index: usize,
        parent: Option<&RowBody>,
        column: Option<&Arc<CollectColumn>>,
    ) -> Vec<&'static str> {
        pietto_emit::_project::project_sql_emission_verification::_collect_problems(
            self.request(),
            parent.unwrap_or(&self.parent),
            column.unwrap_or(&self.columns[index]),
            Some(&self.orders[index]),
            self.limits[index].as_ref(),
        )
    }

    /// `_groups(collected)`: every nested group a result body over the parent carries.
    pub fn groups(&self) -> Vec<(Arc<RowResultBody>, Arc<ResultGroupColumn>)> {
        let mut found = Vec::new();
        for unit in units(&self.query) {
            let Unit::Result(result) = unit else { continue };
            if !Arc::ptr_eq(&result.scan.body, &self.parent) {
                continue;
            }
            for column in &result.columns {
                if let R::ResultGroupColumn(group) = column {
                    found.push((result.clone(), group.clone()));
                }
            }
        }
        found
    }

    /// `_realize(collected, index, target=..., record=...)`.
    pub fn realize(
        &self,
        index: usize,
        target: Option<&Arc<SQLBlockTarget>>,
        record: Option<&CollectRef>,
    ) -> Result<
        Arc<CollectColumn>,
        Arc<pietto_emit::_project::project_sql_emission_contract::Blocker>,
    > {
        let column = &self.columns[index];
        realize_collect(
            record.unwrap_or(&column.collect),
            target.unwrap_or(&column.lateral.target),
            &column.export,
            column.ordinal,
            self.parent.r#final,
            self.parent.terminals[column.ordinal as usize].plan_ref(),
        )
    }

    /// `with_column(collected, column, changed)`: the parent with one Collect column replaced.
    pub fn with_column(
        &self,
        column: &Arc<CollectColumn>,
        changed: Arc<CollectColumn>,
    ) -> (RowBody, Arc<CollectColumn>) {
        let mut parent = copy_body(&self.parent);
        parent.columns = (self.parent.columns.iter())
            .map(|c| match c {
                RowColumn::Collect(c) if Arc::ptr_eq(c, column) => {
                    RowColumn::Collect(changed.clone())
                }
                other => other.clone(),
            })
            .collect();
        parent.laterals = laterals(&parent.columns);
        (parent, changed)
    }
}

/// `tuple(c.lateral for c in columns if type(c) is CollectColumn)`.
pub fn laterals(columns: &[RowColumn]) -> Vec<Arc<CollectLateral>> {
    (columns.iter())
        .filter_map(|c| match c {
            RowColumn::Collect(c) => Some(c.lateral.clone()),
            _ => None,
        })
        .collect()
}

/// Whether a stage body is the selected query's projection.
fn selected_projection(plan: &ProjectSQLPlan, body: &RowBody) -> bool {
    matches!(body.block.project().kind, ProjectSQLStageKind::Projection)
        && Arc::ptr_eq(
            &body.definition.original.project().entry.owner(),
            &plan.scope.selected_owner,
        )
}

/// A `ProjectSQLCollect` stand-in by keyword (`collect_record`).
#[allow(clippy::too_many_arguments)]
pub fn collect_record(
    r#ref: Arc<ProjectSQLPlanRef>,
    block: Arc<ProjectSQLPlanRef>,
    export: Arc<ProjectSQLPlanRef>,
    r#use: Arc<ProjectSQLPlanRef>,
    producer: Arc<ProjectSQLPlanRef>,
    children: Vec<Arc<ProjectSQLPlanRef>>,
    captures: Vec<Arc<ProjectSQLPlanRef>>,
) -> Arc<ProjectSQLCollect> {
    let (real, _) = wired();
    Arc::new(ProjectSQLCollect {
        r#ref,
        block,
        export,
        r#use,
        producer,
        children,
        captures,
        semantic: real.semantic.clone(),
        fact: real.fact.clone(),
    })
}

/// The export refs of the binding definition `producer` names.
pub fn children_of(
    plan: &ProjectSQLPlan,
    producer: &Arc<ProjectSQLPlanRef>,
) -> Vec<Arc<ProjectSQLPlanRef>> {
    let found: Vec<_> = (plan.bindings.definitions.iter())
        .filter(|d| Arc::ptr_eq(&d.r#ref, producer))
        .collect();
    assert_eq!(found.len(), 1);
    found[0].exports.iter().map(|p| p.r#ref.clone()).collect()
}

/// `collect(artifact, reads)`: parent column `position` replaced by a Collect of the let that
/// block use `reads[position]` reads, as the realized parent would carry it.
pub fn collect(case: Case, reads: &[(usize, usize)]) -> Collected {
    let artifact = case.artifact();
    let request = artifact.request.clone();
    let plan = plan(&request);
    let query = artifact.ast.clone();
    let parents: Vec<Arc<RowBody>> = (units(&query).into_iter())
        .filter_map(|unit| match unit {
            Unit::Row(body) if selected_projection(&plan, &body) => Some(body),
            _ => None,
        })
        .collect();
    assert_eq!(parents.len(), 1, "one selected projection");
    let parent = parents[0].clone();
    let targets = block_targets(&query);
    let mut replaced: HashMap<*const RowResultBody, Arc<RowResultBody>> = HashMap::new();
    let mut columns = parent.columns.clone();
    let (mut records, mut orders, mut limits) = (Vec::new(), Vec::new(), Vec::new());
    for (index, &(position, r#use)) in reads.iter().enumerate() {
        let mut target = targets[&(r#use as i64)].clone();
        let terminal = result_of(&target.producer);
        if terminal.distinct.is_none() {
            let rebuilt = replaced
                .entry(Arc::as_ptr(&terminal))
                .or_insert_with(|| with_ordinal(&case, &request, &terminal))
                .clone();
            target = target_with_producer(&target, Producer::Unit(Unit::Result(rebuilt)));
        }
        let block_use = target.r#use.project().clone();
        let producer = block_use.producer.clone();
        let captures: Vec<_> = (plan.captures.iter())
            .filter(|c| Arc::ptr_eq(&c.inner, &producer))
            .collect();
        let export = parent.definition.original.project().exports[position].clone();
        let record = collect_record(
            captures.first().map_or_else(
                || stand_in_ref(&plan, ProjectSQLPlanRefKind::Collect, index as i64),
                |c| c.read.clone(),
            ),
            parent.block.project().r#ref.clone(),
            export.r#ref.clone(),
            block_use.r#ref.clone(),
            producer.clone(),
            children_of(&plan, &producer),
            captures.iter().map(|c| c.r#ref.clone()).collect(),
        );
        let column = realize_collect(
            &CollectRef::Project(record.clone()),
            &target,
            &PortObject::Port(export),
            position as i64,
            parent.r#final,
            parent.terminals[position].plan_ref(),
        )
        .unwrap_or_else(|problem| panic!("{problem:?}"));
        columns[position] = RowColumn::Collect(column);
        records.push(record);
        let (order, limit) = plan_order_limit(&plan, &producer);
        orders.push(order);
        limits.push(limit);
    }
    let collected: Vec<Arc<CollectColumn>> = (columns.iter())
        .filter_map(|c| match c {
            RowColumn::Collect(c) => Some(c.clone()),
            _ => None,
        })
        .collect();
    let mut grafted = copy_body(&parent);
    grafted.laterals = laterals(&columns);
    grafted.columns = columns;
    let grafted = Arc::new(grafted);
    let mut rebuilt_units = Vec::new();
    for unit in units(&query) {
        let unit = match &unit {
            Unit::Row(body) if Arc::ptr_eq(body, &parent) => Unit::Row(grafted.clone()),
            Unit::Result(result) if replaced.contains_key(&Arc::as_ptr(result)) => {
                Unit::Result(replaced[&Arc::as_ptr(result)].clone())
            }
            Unit::Result(result) if Arc::ptr_eq(&result.scan.body, &parent) => Unit::Result(
                result_over(&case, &request, result, &grafted, false, false)
                    .unwrap_or_else(|problem| panic!("{problem:?}")),
            ),
            _ => unit.clone(),
        };
        rebuilt_units.push(unit);
    }
    let query = with_units(&query, rebuilt_units);
    Collected {
        case,
        query,
        parent: grafted,
        columns: collected,
        records,
        orders,
        limits,
    }
}

/// `replace(result, columns=...)` with one column swapped by identity.
pub fn result_with_column(
    result: &RowResultBody,
    old: &Arc<ResultGroupColumn>,
    new: Arc<ResultGroupColumn>,
) -> RowResultBody {
    let mut copy = copy_result(result);
    copy.columns = (result.columns.iter())
        .map(|c| match c {
            R::ResultGroupColumn(c) if Arc::ptr_eq(c, old) => R::ResultGroupColumn(new.clone()),
            other => other.clone(),
        })
        .collect();
    copy
}

/// `PlanRef` of a plan ref.
pub fn pref(r#ref: &Arc<ProjectSQLPlanRef>) -> PlanRef {
    r#ref.clone().into()
}

// ---- `_pietto_sql_nested_unnest` ----

use pietto_emit::_project::project_sql_emission_ast::{OrCompiled, Scan};
use pietto_emit::_project::project_sql_emission_joins::{
    JoinBody, JoinColumn, JoinOutput, null_rejected_ports, port_realization,
};
use pietto_emit::_project::project_sql_emission_nested::GroupColumn;
use pietto_emit::_project::project_sql_emission_rows::StageColumn;
use pietto_emit::_project::project_sql_emission_unnest::{
    NestedRead, UnnestRows, WithheldPort, nested_read, realize_unnest,
};
use pietto_emit::py::StageColumnOrNestedRead as Read;
use pietto_plan::_project::project_sql_plan_joins::ProjectSQLJoinPort;

use crate::forge::{copy_input, copy_join};

/// `ports[reference]` over `plan.join_ports`.
pub fn join_port(plan: &ProjectSQLPlan, reference: &PlanRef) -> Arc<ProjectSQLJoinPort> {
    (plan.join_ports.iter())
        .find(|port| PlanRef::from(port.r#ref.clone()) == *reference)
        .expect("a JOIN port")
        .clone()
}

/// `_join_bodies(query)`.
pub fn join_bodies(query: &Query) -> Vec<Arc<JoinBody>> {
    (units(query).into_iter())
        .filter_map(|u| match u {
            Unit::Join(join) => Some(join),
            _ => None,
        })
        .collect()
}

/// A producer column as the nested group it is, if any (`producer.columns[at]`).
pub fn group_at(producer: &Unit, at: usize) -> Option<GroupColumn> {
    match producer {
        Unit::Row(body) => match &body.columns[at] {
            RowColumn::Collect(c) => Some(GroupColumn::Collect(c.clone())),
            RowColumn::ResultGroup(c) => Some(GroupColumn::Result(c.clone())),
            _ => None,
        },
        Unit::Result(result) => match &result.columns[at] {
            R::ResultGroupColumn(c) => Some(GroupColumn::Result(c.clone())),
            R::ResultColumn(_) => None,
        },
        _ => panic!("a Collect parent is a stage or result body"),
    }
}

/// `Grafted`: a flat JOIN query with one Unnest grafted, and what built it.
pub struct Grafted {
    pub case: Case,
    pub query: Query,
    pub unit: Arc<JoinBody>,
    pub unnest: Arc<ProjectSQLUnnest>,
    pub collects: Vec<Arc<ProjectSQLCollect>>,
}

impl Grafted {
    pub fn request(&self) -> &Arc<PreparedEmission> {
        &self.case.artifact().request
    }

    /// The flat emission the graft started from (`grafted.flat.ast`).
    pub fn flat(&self) -> &Query {
        &self.case.artifact().ast
    }

    pub fn render(&self) -> Arc<RenderedSQL> {
        render(&self.case, &self.query)
    }

    /// `_rows(grafted)`: the Unnest rows of the right input.
    pub fn rows(&self) -> Arc<UnnestRows> {
        rows_of(&self.unit)
    }

    /// `_unnest_problems(request, unit, unnest)`.
    pub fn problems(&self, unit: &JoinBody, unnest: &Arc<ProjectSQLUnnest>) -> Vec<&'static str> {
        pietto_emit::_project::project_sql_emission_verification::_unnest_problems(
            self.request(),
            unit,
            unnest,
        )
    }
}

pub fn rows_of(unit: &JoinBody) -> Arc<UnnestRows> {
    match &unit.inputs.1.producer {
        Producer::Unnest(rows) => rows.clone(),
        _ => panic!("an Unnest right input"),
    }
}

/// The column of a stage column read, copied (`replace(column, ...)` starts here).
pub fn stage(read: &Read) -> Arc<StageColumn> {
    match read {
        Read::StageColumn(c) => c.clone(),
        Read::NestedRead(_) => panic!("a nested read"),
    }
}

/// `_published_names(flat, columns)`.
pub fn published_names(
    flat: &JoinBody,
    columns: &[JoinOutput],
) -> Vec<Arc<pietto_emit::_project::project_sql_emission_ast::SQLSymbol>> {
    assert_eq!(flat.cte_columns.len(), columns.len());
    (flat.cte_columns.iter().zip(columns))
        .filter(|(_, c)| !matches!(c, JoinOutput::Withheld(_)))
        .map(|(s, _)| s.clone())
        .collect()
}

/// A `ProjectSQLUnnest` stand-in by keyword (`unnest_record`; `definition`/`semantic` borrowed).
pub fn unnest_record(
    r#ref: Arc<ProjectSQLPlanRef>,
    join: Arc<ProjectSQLPlanRef>,
    input: Arc<ProjectSQLPlanRef>,
    source: Arc<ProjectSQLPlanRef>,
    collect: Arc<ProjectSQLPlanRef>,
    outputs: Vec<Arc<ProjectSQLPlanRef>>,
) -> Arc<ProjectSQLUnnest> {
    let (_, real) = wired();
    Arc::new(ProjectSQLUnnest {
        r#ref,
        join,
        input,
        definition: real.definition.clone(),
        source,
        collect,
        outputs,
        semantic: real.semantic.clone(),
    })
}

pub fn project_ref_of(reference: &PlanRef) -> Arc<ProjectSQLPlanRef> {
    match reference {
        PlanRef::Project(r) => r.clone(),
        PlanRef::Compiled(_) => panic!("a compiled ref"),
    }
}

/// `graft(artifact, position=..., reads=..., kind=None)`.
pub fn graft(case: Case, position: usize, reads: &[(usize, usize)]) -> Grafted {
    let artifact = case.artifact();
    let request = artifact.request.clone();
    let plan = plan(&request);
    let query = artifact.ast.clone();
    let flat = join_bodies(&query)[0].clone();
    let (left, right) = flat.inputs.clone();
    let Producer::Unit(producer) = left.producer.clone() else {
        panic!("a unit producer")
    };
    let parent = match &producer {
        Unit::Result(result) => result.scan.body.clone(),
        Unit::Row(body) => body.clone(),
        _ => panic!("a stage or result producer"),
    };
    assert!(!parent.r#final);
    let targets = block_targets(&query);
    let mut replaced: HashMap<*const (), Unit> = HashMap::new();
    let key = |unit: &Unit| -> *const () {
        match unit {
            Unit::Row(u) => Arc::as_ptr(u).cast(),
            Unit::Result(u) => Arc::as_ptr(u).cast(),
            Unit::Join(u) => Arc::as_ptr(u).cast(),
            Unit::Set(u) => Arc::as_ptr(u).cast(),
            Unit::Values(u) => Arc::as_ptr(u).cast(),
        }
    };
    let mut columns = parent.columns.clone();
    let mut collects: BTreeMap<usize, Arc<ProjectSQLCollect>> = BTreeMap::new();
    for (index, &(at, r#use)) in reads.iter().enumerate() {
        let target = targets[&(r#use as i64)].clone();
        let terminal = result_of(&target.producer);
        let rebuilt = replaced
            .entry(Arc::as_ptr(&terminal).cast())
            .or_insert_with(|| Unit::Result(with_ordinal(&case, &request, &terminal)))
            .clone();
        let target = target_with_producer(&target, Producer::Unit(rebuilt));
        let block_use = target.r#use.project().clone();
        let produced = block_use.producer.clone();
        let export = parent.definition.original.project().exports[at].clone();
        let record = collect_record(
            stand_in_ref(&plan, ProjectSQLPlanRefKind::Collect, index as i64),
            parent.block.project().r#ref.clone(),
            export.r#ref.clone(),
            block_use.r#ref.clone(),
            produced.clone(),
            children_of(&plan, &produced),
            Vec::new(),
        );
        let column = realize_collect(
            &CollectRef::Project(record.clone()),
            &target,
            &PortObject::Port(export),
            at as i64,
            false,
            parent.terminals[at].plan_ref(),
        )
        .unwrap_or_else(|problem| panic!("{problem:?}"));
        columns[at] = RowColumn::Collect(column);
        collects.insert(at, record);
    }
    let mut grafted = copy_body(&parent);
    grafted.laterals = laterals(&columns);
    grafted.columns = columns;
    let grafted = Arc::new(grafted);
    replaced.insert(Arc::as_ptr(&parent).cast(), Unit::Row(grafted.clone()));
    if let Unit::Result(result) = &producer {
        let rebuilt = result_over(&case, &request, result, &grafted, false, false)
            .unwrap_or_else(|problem| panic!("{problem:?}"));
        replaced.insert(Arc::as_ptr(result).cast(), Unit::Result(rebuilt));
    }
    let producer = replaced[&key(&producer)].clone();
    let entries: Vec<Read> = (left.columns.iter().enumerate())
        .map(|(at, column)| {
            if !reads.iter().any(|(p, _)| *p == at) {
                return column.clone();
            }
            let read = nested_read(
                group_at(&producer, at).as_ref(),
                at as i64,
                &PortObject::Join(join_port(&plan, &left.ports[at])),
                Some(&left.symbol),
            )
            .unwrap_or_else(|problem| panic!("{problem:?}"));
            Read::NestedRead(read)
        })
        .collect();
    let mut changed_left = copy_input(&left);
    changed_left.producer = Producer::Unit(producer);
    changed_left.columns = entries;
    let left = Arc::new(changed_left);
    let split = left.ports.len();
    let join = flat.join.project().clone();
    let record = unnest_record(
        stand_in_ref(&plan, ProjectSQLPlanRefKind::Unnest, 0),
        join.r#ref.clone(),
        right.original.project().r#ref.clone(),
        project_ref_of(&left.ports[position]),
        collects[&position].r#ref.clone(),
        join.outputs[split..].to_vec(),
    );
    let terminals: Vec<PlanRef> = (right.r#use.as_ref().expect("a use").bindings.iter())
        .map(|b| pietto_emit::_project::project_sql_emission_ast::terminal_plan_ref(&b.terminal))
        .collect();
    let item = realize_unnest(
        &OrCompiled::Project(record.clone()),
        &left,
        join.kind,
        &terminals,
    )
    .unwrap_or_else(|problem| panic!("{problem:?}"));
    let elements: Vec<Read> = (item.columns.iter().enumerate())
        .map(|(j, element)| {
            let mut read = (*element.column).clone();
            read.position = j as i64;
            read.name = format!("c{j}");
            read.scope = Some(right.symbol.clone());
            let port = join_port(&plan, &right.ports[j]);
            let realization = port_realization(&port, &read, false, false)
                .unwrap_or_else(|problem| panic!("{problem:?}"));
            read.realization = Some(realization);
            Read::StageColumn(Arc::new(read))
        })
        .collect();
    let mut changed_right = copy_input(&right);
    changed_right.producer = Producer::Unnest(item);
    changed_right.columns = elements;
    let right = Arc::new(changed_right);
    let carriers: Vec<PlanRef> = left.ports.iter().chain(&right.ports).cloned().collect();
    let rejected = null_rejected_ports(
        &case.ast,
        join.kind,
        &flat.equalities,
        flat.predicate.as_ref(),
    );
    let mut published = Vec::new();
    for (at, reference) in join.outputs.iter().enumerate() {
        let port = join_port(&plan, &PlanRef::from(reference.clone()));
        if reads.iter().any(|(p, _)| *p == at) {
            published.push(JoinOutput::Withheld(Arc::new(WithheldPort {
                position: at as i64,
                port: PortObject::Join(port),
                read: None,
            })));
            continue;
        }
        if at < split {
            published.push(flat.columns[at].clone());
            continue;
        }
        let read = stage(&right.columns[at - split]);
        let realization = port_realization(&port, &read, true, rejected.contains(&carriers[at]))
            .unwrap_or_else(|problem| panic!("{problem:?}"));
        let label = format!("c{at}");
        let JoinOutput::Column(flat_column) = &flat.columns[at] else {
            panic!("a flat JOIN column")
        };
        let mut column = (*read).clone();
        column.position = at as i64;
        column.name = label.clone();
        column.terminal = PlanRef::from(port.r#ref.clone());
        column.realization = Some(realization);
        column.scope = None;
        published.push(JoinOutput::Column(Arc::new(JoinColumn {
            position: at as i64,
            port: OrCompiled::Project(port.clone()),
            r#match: OrCompiled::Project(join_port(&plan, &carriers[at])),
            label,
            symbol: flat_column.symbol.clone(),
            column: Arc::new(column),
            scope: read.scope.clone(),
            read: read.clone(),
        })));
    }
    let mut unit = copy_join(&flat);
    unit.inputs = (left, right);
    unit.cte_columns = published_names(&flat, &published);
    unit.columns = published;
    let unit = Arc::new(unit);
    replaced.insert(Arc::as_ptr(&flat).cast(), Unit::Join(unit.clone()));
    let mut all: Vec<Unit> = (units(&query).iter())
        .map(|u| replaced.get(&key(u)).cloned().unwrap_or_else(|| u.clone()))
        .collect();
    // A later JOIN reads the Unnest JOIN by port position: the same positions stay withheld in
    // its left input and its own published ports.
    for slot in all.iter_mut() {
        let Unit::Join(later) = slot.clone() else {
            continue;
        };
        if Arc::ptr_eq(&later, &unit) {
            continue;
        }
        let Producer::Unit(before_producer) = &later.inputs.0.producer else {
            continue;
        };
        let Some(Unit::Join(predecessor)) = replaced.get(&key(before_producer)).cloned() else {
            continue;
        };
        let held: Vec<i64> = (predecessor.columns.iter())
            .filter_map(|c| match c {
                JoinOutput::Withheld(w) => Some(w.position),
                _ => None,
            })
            .collect();
        let before = &later.inputs.0;
        let entries: Vec<Read> = (before.columns.iter().enumerate())
            .map(|(at, c)| {
                if !held.contains(&(at as i64)) {
                    return c.clone();
                }
                // Python's graft puts `WithheldPort(at, port)` here; a Rust JOIN input entry
                // is a stage column or a nested read, so it holds what the builder carries
                // there: the Unnest JOIN's nested read under this input's port and alias.
                let Read::NestedRead(source) = &unit.inputs.0.columns[at] else {
                    panic!("a nested read at a withheld position")
                };
                Read::NestedRead(Arc::new(NestedRead {
                    position: at as i64,
                    port: PortObject::Join(join_port(&plan, &before.ports[at])),
                    scope: Some(before.symbol.clone()),
                    group: source.group.clone(),
                    count: source.count.clone(),
                    arrays: source.arrays.clone(),
                    children: source.children.clone(),
                }))
            })
            .collect();
        let changed: Vec<JoinOutput> = (later.columns.iter().enumerate())
            .map(|(at, c)| match c {
                JoinOutput::Column(column) if held.contains(&(at as i64)) => {
                    JoinOutput::Withheld(Arc::new(WithheldPort {
                        position: at as i64,
                        port: PortObject::Join(column.port.project().clone()),
                        read: None,
                    }))
                }
                other => other.clone(),
            })
            .collect();
        let mut input = copy_input(before);
        input.producer = Producer::Unit(Unit::Join(predecessor));
        input.columns = entries;
        let mut rebuilt = copy_join(&later);
        rebuilt.inputs = (Arc::new(input), later.inputs.1.clone());
        rebuilt.cte_columns = published_names(&later, &changed);
        rebuilt.columns = changed;
        let rebuilt = Unit::Join(Arc::new(rebuilt));
        replaced.insert(Arc::as_ptr(&later).cast(), rebuilt.clone());
        *slot = rebuilt;
    }
    if let Some(Unit::Row(last)) = all.last().cloned()
        && let Scan::Join(scan) = &last.scan
    {
        let Some(Unit::Join(body)) = replaced.get(&Arc::as_ptr(&scan.body).cast()).cloned() else {
            panic!("KeyError: the final scan's JOIN body")
        };
        let mut changed_scan = graft_join_use(scan);
        changed_scan.body = body;
        let mut final_body = copy_body(&last);
        final_body.scan = Scan::Join(Arc::new(changed_scan));
        *all.last_mut().expect("a unit") = Unit::Row(Arc::new(final_body));
    }
    let query = with_units(&query, all);
    Grafted {
        case,
        query,
        unit,
        unnest: record,
        collects: collects.into_values().collect(),
    }
}

fn graft_join_use(
    scan: &pietto_emit::_project::project_sql_emission_ast::RowJoinUse,
) -> pietto_emit::_project::project_sql_emission_ast::RowJoinUse {
    pietto_emit::_project::project_sql_emission_ast::RowJoinUse {
        body: scan.body.clone(),
        tail: scan.tail.clone(),
        symbol: scan.symbol.clone(),
    }
}

/// `build(directory, case)` of the node's recorded call.
pub fn build(node: &str, call: usize, case: &str) -> Grafted {
    let entry = get(&table("unnest", "CASES"), case).clone();
    let entry = items(&entry);
    graft(emit(node, call), n(&entry[0]), &reads(&entry[1]))
}

/// `other_join(directory, kind)`: the real JOIN record of a flat stand-in of another kind.
pub fn other_join(case: &Case) -> Arc<JoinBody> {
    let joins = join_bodies(&case.artifact().ast);
    assert_eq!(joins.len(), 1);
    joins[0].clone()
}
