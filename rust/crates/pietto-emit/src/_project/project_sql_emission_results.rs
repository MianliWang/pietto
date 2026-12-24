//! Mirror of `pietto._project.project_sql_emission_results` (`src/pietto/_project/project_sql_emission_results.py`, 1240 lines; Pietto 191f0eed).
#![allow(clippy::mutable_key_type)] // plan objects hash by identity (their address), not by interior state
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

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_plan::_project::project_sql_plan::ProjectSQLPort;
use pietto_plan::_project::project_sql_plan::{
    ProjectSQLPlan, ProjectSQLPlanRef as Ref, ProjectSQLSelectBlock,
};
use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLStagePort;
use pietto_plan::_project::project_sql_plan_joins::ProjectSQLJoinPort;
use pietto_plan::_project::project_sql_plan_results::{
    ProjectSQLDistinct, ProjectSQLOrder, ProjectSQLOrderExpression, ProjectSQLOrderItem,
    ProjectSQLOrderUse, ProjectSQLQuotientField, ProjectSQLResultBoundary, ProjectSQLResultLimit,
    ProjectSQLResultPort,
};

use crate::_project::project_sql_emission_ast::{
    HasPlanRef, OrCompiled, RowBody, RowColumn, SQLSymbol, Scan,
};
use crate::_project::project_sql_emission_nested::{CollectColumn, CollectLateral, CollectOrdinal};
use crate::_project::project_sql_emission_rows::{PlanRef, StageColumn};
use crate::py::ResultColumnOrResultGroupColumn as R;
use pietto_plan::_project::project_sql_plan::CompiledSQLPort;
use pietto_project_base::_project::project_compiled_schema::{Record, SchemaError, Value};
use pietto_project_core::_project::project_completed_semantics::_Compiled;
use pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference;

use crate::_project::project_sql_emission_aggregation as grouping;
use crate::_project::project_sql_emission_rows::{self as rows, SQLParameterRead};
use crate::_project::project_sql_emission_windows::{WindowSpecification, count_parameter};
use pietto_plan::_project::project_sql_emission_parameters::Uses;
use pietto_semantic::semantic::relation_limits::resolved_limit;

/// py: `_project/project_sql_emission_results.py:71`
pub const ORDINARY: &str = "ordinary";

/// py: `_project/project_sql_emission_results.py:72`
pub const REBOUND: &str = "rebound";

/// py: `_project/project_sql_emission_results.py:73`
pub const COMPLETED: &str = "completed";

/// py: `_project/project_sql_emission_results.py:74`
pub const CARRIERS: &[&str] = &[ORDINARY, REBOUND, COMPLETED];

/// py: `_project/project_sql_emission_results.py:75`
pub const DIRECTIONS: &[(&str, &str)] = &[("asc", "ASC"), ("desc", "DESC")];

/// py: `_project/project_sql_emission_results.py:79`
pub const NULL_POSTURE: &str = "target_defined";

/// py: `_project/project_sql_emission_results.py:85`
pub const ORDER_TAGS: &[&str] = &[
    "Int",
    "Bool",
    "Text",
    "Decimal",
    "Timestamp",
    "Date",
    "Float",
];

/// py: `_project/project_sql_emission_results.py:86`
pub const DISTINCT_TAGS: &[&str] = &[
    "Int",
    "Bool",
    "Text",
    "Decimal",
    "Timestamp",
    "Date",
    "Float",
    "UUID",
];

/// py: `_project/project_sql_emission_results.py:89`
/// R19 orders one exactly comparable carrier of its reviewed representation; on PostgreSQL a
/// window distribution result too (E6).
pub fn order_admitted(
    family: &str,
    realization: &crate::_project::project_sql_emission_rows::Realization,
) -> bool {
    if realization.tag == "Float" {
        return crate::_project::project_sql_emission_rows::float_carrier(
            realization,
            Some(family),
            family == "postgres",
        );
    }
    distinct_problem(family, realization).is_none()
}

/// py: `_project/project_sql_emission_results.py:102`
pub const DEMAND_RULES: &[(&str, &str)] = &[
    ("result_boundary", "R03"),
    ("distinct", "R18"),
    ("quotient_field", "R18"),
    ("relation_order", "R19"),
    ("order_item", "R19"),
    ("order_expression", "R19"),
    ("order_use", "R19"),
    ("hidden_order_requirement", "R20"),
    ("result_limit", "R21"),
];

/// py: `_project/project_sql_emission_results.py:113`
pub use pietto_plan::_project::project_sql_plan_results::ProjectSQLResultKind as KINDS;

/// py: `_project/project_sql_emission_results.py:114`
pub use pietto_plan::_project::project_sql_plan_results::ProjectSQLResultPortRole as ROLES;

/// py: `_project/project_sql_emission_results.py:117`
/// `_scalar(value)` as an f-string shows it: these reprs only ever pass ints, strs, bools and
/// None, which show as themselves.
pub fn _scalar(value: &dyn std::fmt::Display) -> String {
    value.to_string()
}

/// py: `_project/project_sql_emission_results.py:121`
/// `_count(value)` of a tuple field.
pub fn _count<T>(value: &[T]) -> usize {
    value.len()
}

/// py: `_project/project_sql_emission_results.py:125`
/// Admit exact DISTINCT over one reviewed carrier representation; the temporal carriers it
/// checks are also the ones ORDER compares.
pub fn distinct_problem(
    family: &str,
    realization: &crate::_project::project_sql_emission_rows::Realization,
) -> Option<&'static str> {
    use crate::_project::project_sql_emission_rows::{
        dict, dict_eq, extended_expressions, float_carrier, microseconds,
    };
    let postgres = family == "postgres";
    let tag = realization.tag.as_str();
    if !DISTINCT_TAGS.contains(&tag)
        || tag == "Float"
            && !(extended_expressions(family) && float_carrier(realization, Some(family), true))
    {
        return Some("distinct_field_not_admitted");
    }
    let carrier = |storage: crate::_project::project_sql_emission_rows::Dict,
                   domain: &[(&str, &str)]| {
        dict_eq(&realization.storage, &storage) && dict_eq(&realization.domain, &dict(domain))
    };
    let temporal = "distinct_field_storage_mismatch";
    match tag {
        "Timestamp"
            if !carrier(
                microseconds(if postgres {
                    "pg_timestamp"
                } else {
                    "my_datetime"
                }),
                &[("kind", "timestamp")],
            ) =>
        {
            Some(temporal)
        }
        "Date"
            if !carrier(
                dict(&[("kind", if postgres { "pg_date" } else { "my_date" })]),
                &[("kind", "date")],
            ) =>
        {
            Some(temporal)
        }
        "UUID"
            if !carrier(
                dict(&[("kind", if postgres { "pg_uuid" } else { "my_uuid_bytes" })]),
                &[("kind", "uuid"), ("encoding", "standard_bytes")],
            ) =>
        {
            Some("distinct_field_storage_mismatch")
        }
        _ => None,
    }
}

/// A plan port a result column or a carried group names (`export`, `projection_port`,
/// `output`): Python reads its `.ref`, and an export's `.identity`. On the compiled path the
/// ports are the compiled plan's and the result units' own, and a body's `terminals` keep
/// their columns (`Column`).
#[derive(Clone)]
pub enum PortObject {
    Port(Arc<ProjectSQLPort>),
    Result(Arc<ProjectSQLResultPort>),
    Join(Arc<ProjectSQLJoinPort>),
    Stage(Arc<ProjectSQLStagePort>),
    Compiled(Arc<CompiledSQLPort>),
    CompiledResult(Arc<CompiledResultPort>),
    Column(Arc<StageColumn>),
}
impl PortObject {
    /// `port.ref` of a project port. shortcut: panics on the compiled path's objects; their
    /// readers use `plan_ref`.
    pub fn r#ref(&self) -> &Arc<Ref> {
        match self {
            Self::Port(p) => &p.r#ref,
            Self::Result(p) => &p.r#ref,
            Self::Join(p) => &p.r#ref,
            Self::Stage(p) => &p.r#ref,
            _ => panic!("a compiled port where the project path reads a plan ref"),
        }
    }
    /// `port.ref` on either path (AttributeError for a terminal column, which has none).
    pub fn plan_ref(&self) -> PlanRef {
        match self {
            Self::Compiled(p) => p.r#ref.clone().into(),
            Self::CompiledResult(p) => p.r#ref.clone().into(),
            Self::Column(_) => {
                panic!("AttributeError: 'StageColumn' object has no attribute 'ref'")
            }
            _ => self.r#ref().clone().into(),
        }
    }
    /// The project path's result port, None for any other port.
    pub fn as_result(&self) -> Option<&Arc<ProjectSQLResultPort>> {
        match self {
            Self::Result(p) => Some(p),
            _ => None,
        }
    }
    /// Python `self is port` against a plan result port.
    pub fn is_result(&self, port: &Arc<ProjectSQLResultPort>) -> bool {
        self.as_result().is_some_and(|p| Arc::ptr_eq(p, port))
    }
    /// `port.identity.name` (AttributeError for a port without an identity).
    pub fn name(&self) -> &str {
        match self {
            Self::Port(p) => &p.identity.name,
            Self::Compiled(p) => &p.identity.name,
            _ => panic!("AttributeError: this port has no identity"),
        }
    }
}
name_debug!(PortObject);

/// A result boundary: the plan's, or on the compiled path the result unit's own.
pub type ResultBlock = OrCompiled<ProjectSQLResultBoundary, CompiledResultBoundary>;
/// A DISTINCT quotient field: the plan's, or on the compiled path the result unit's own port.
pub type QuotientField = OrCompiled<ProjectSQLQuotientField, CompiledResultPort>;

macro_rules! has_plan_ref {
    ($($t:ty),* $(,)?) => {
        $(impl HasPlanRef for $t {
            fn plan_ref(&self) -> PlanRef {
                self.r#ref.clone().into()
            }
        })*
    };
}
has_plan_ref!(
    ProjectSQLResultBoundary,
    ProjectSQLQuotientField,
    ProjectSQLDistinct,
    ProjectSQLOrder,
    ProjectSQLOrderItem,
    ProjectSQLOrderExpression,
    ProjectSQLOrderUse,
    ProjectSQLResultLimit,
    CompiledResultBoundary,
    CompiledResultPort,
);

/// py: `_project/project_sql_emission_results.py:161`
/// The result body's scan: this definition's own closed projection stage.
pub struct RowResultUse {
    pub body: std::sync::Arc<crate::_project::project_sql_emission_ast::RowBody>,
    pub boundary: ResultBlock,
    pub symbol: std::sync::Arc<crate::_project::project_sql_emission_ast::SQLSymbol>,
}
impl RowResultUse {
    /// py: line 168
    pub fn __repr__(&self) -> String {
        format!(
            "RowResultUse(symbol={}, body=..., boundary=...)",
            self.symbol.name
        )
    }
}

/// py: `_project/project_sql_emission_results.py:175`
/// One boundary's exact input and output image of one visible column.
pub struct ResultStage {
    pub boundary: ResultBlock,
    /// A result port; on the compiled path the projection's plan port or a `CompiledResultPort`.
    pub input_port: PortObject,
    /// A result port; on the compiled path the export or a `CompiledResultPort`.
    pub output_port: PortObject,
    pub quotient_field: Option<QuotientField>,
}

/// py: `_project/project_sql_emission_results.py:185`
/// One visible output carried through every result boundary to its terminal.
pub struct ResultColumn {
    pub ordinal: i64,
    pub export: PortObject,
    pub projection_port: PortObject,
    pub read: Arc<StageColumn>,
    pub output: PortObject,
    pub stages: Vec<Arc<ResultStage>>,
    pub symbol: Arc<SQLSymbol>,
    pub label: String,
    pub column: Arc<StageColumn>,
}
impl ResultColumn {
    /// py: line 198
    pub fn __repr__(&self) -> String {
        format!(
            "ResultColumn(ordinal={}, label={}, stages=<{}>, read=..., column=...)",
            self.ordinal,
            self.label,
            self.stages.len()
        )
    }
}

/// py: `_project/project_sql_emission_results.py:207`
/// One nested group of the projection carried as a whole to the terminal. `group` is the
/// projection's Collect column; `carriers` are `(projection column, label, subject)`: its
/// count, then each array.
pub struct ResultGroupColumn {
    pub ordinal: i64,
    pub export: PortObject,
    pub projection_port: PortObject,
    pub read: Arc<StageColumn>,
    pub output: PortObject,
    pub stages: Vec<Arc<ResultStage>>,
    pub symbol: Arc<SQLSymbol>,
    pub label: String,
    pub column: Arc<StageColumn>,
    /// `nested.original_group(...)` of the carried group (None where it found none).
    pub group: Option<Arc<CollectColumn>>,
    pub carriers: Vec<(String, String, PlanRef)>,
    /// The projection expression of a computed group, None for a carried one.
    pub expression: Option<PlanRef>,
}
impl ResultGroupColumn {
    /// py: line 228
    pub fn position(&self) -> i64 {
        self.ordinal
    }
    /// py: line 232
    pub fn port(&self) -> &PortObject {
        &self.output
    }
    /// py: line 236
    pub fn scope(&self) -> Option<&Arc<SQLSymbol>> {
        self.read.scope.as_ref()
    }
    /// The carried Collect (AttributeError where the group found none).
    fn original(&self) -> &Arc<CollectColumn> {
        self.group
            .as_ref()
            .expect("AttributeError: 'NoneType' object has no attribute 'collect'")
    }
    /// py: line 240
    pub fn collect(
        &self,
    ) -> &Arc<pietto_plan::_project::project_sql_plan_nested::ProjectSQLCollect> {
        &self.original().collect
    }
    /// py: line 244
    pub fn lateral(&self) -> &Arc<CollectLateral> {
        &self.original().lateral
    }
}

/// py: `_project/project_sql_emission_results.py:249`
/// The native DISTINCT over exactly the visible positional tuple.
pub struct ResultDistinct {
    pub distinct: OrCompiled<ProjectSQLDistinct, CompiledResultBoundary>,
    pub boundary: ResultBlock,
    pub fields: Vec<QuotientField>,
}
impl ResultDistinct {
    /// py: line 256
    pub fn __repr__(&self) -> String {
        format!(
            "ResultDistinct(fields=<{}>, distinct=...)",
            self.fields.len()
        )
    }
}

/// py: `_project/project_sql_emission_results.py:261`
/// One relation ORDER key bound to its exact established value port.
pub struct ResultOrderItem {
    pub position: i64,
    pub item: OrCompiled<ProjectSQLOrderItem, CompiledResultBoundary>,
    pub expression: OrCompiled<ProjectSQLOrderExpression, CompiledResultBoundary>,
    pub r#use: Option<OrCompiled<ProjectSQLOrderUse, CompiledResultBoundary>>,
    /// A result port; on the compiled path the compiled plan's port.
    pub port: PortObject,
    pub read: Arc<StageColumn>,
    pub direction: String,
    pub nulls: Option<String>,
    pub carrier: String,
    /// A direct operation on the carried Int. Reading a computed projection
    /// already gives its final value, so that case has no operation here.
    pub integer_key: Option<IntKey>,
}
impl ResultOrderItem {
    /// py: line 274
    pub fn __repr__(&self) -> String {
        format!(
            "ResultOrderItem(position={}, direction={}, nulls={}, carrier={}, read=..., port=...)",
            self.position,
            self.direction,
            self.nulls.as_deref().unwrap_or("None"),
            self.carrier
        )
    }
}

/// py: `_project/project_sql_emission_results.py:283`
/// The final relation ORDER of one definition, from one retained carrier.
pub struct ResultOrder {
    pub order: OrCompiled<ProjectSQLOrder, CompiledResultBoundary>,
    pub boundary: ResultBlock,
    pub carrier: String,
    pub items: Vec<Arc<ResultOrderItem>>,
}
impl ResultOrder {
    /// py: line 291
    pub fn __repr__(&self) -> String {
        format!(
            "ResultOrder(carrier={}, items=<{}>, order=...)",
            self.carrier,
            self.items.len()
        )
    }
}

/// Whether the LIMIT of `body` keeps the same rows each time that the server computes it, as no two
/// of the rows that it sorts are equal on every ORDER BY key (`hold_key`).
pub fn settled_limit(body: &RowResultBody) -> bool {
    let Some(order) = &body.order else {
        return false;
    };
    let rows = &body.scan.body;
    let direct = |item: &&Arc<ResultOrderItem>| item.integer_key.is_none();
    hold_key(
        rows,
        &mut (order.items.iter().filter(direct)).map(|item| shown_field(rows, &item.read)),
    )
}

/// The same of a window of `body`: each row has one place in its partition.
pub fn settled_window(body: &RowBody, window: &WindowSpecification) -> bool {
    let partitions = window.partitions.iter().map(|(_, read)| read);
    let reads = partitions.chain(window.orders.iter().map(|item| &item.read));
    hold_key(body, &mut reads.map(|read| read_field(body, read)))
}

/// Whether `body` takes its rows one by one from one source, and `fields` of that source, by their
/// ordinals, hold every field of a `unique` key of it whose fields are never None.
fn hold_key(body: &RowBody, fields: &mut dyn Iterator<Item = Option<i64>>) -> bool {
    use pietto_project_core::_project::project_row_keys::ProjectRowUniquenessStrength;
    let mut rows = body;
    let source = loop {
        match (&rows.scan, &rows.aggregation) {
            (Scan::Source(scan), None) => break &scan.source,
            (Scan::Stage(stage), None) => rows = &stage.body,
            _ => return false,
        }
    };
    let keys = match source {
        OrCompiled::Project(source) => &source.source.active_properties.relational.keys,
        OrCompiled::Compiled(source) => &source.source.properties.relational.keys,
    };
    let fields: HashSet<i64> = fields.flatten().collect();
    keys.iter().any(|key| {
        key.strength == ProjectRowUniquenessStrength::Strict
            && (key.determinants.iter())
                .all(|class| (class.members.iter()).any(|m| fields.contains(&m.field_position)))
    })
}

/// The source's field that `read`, a column of what `body` reads, holds unchanged.
fn read_field(body: &RowBody, read: &StageColumn) -> Option<i64> {
    match &body.scan {
        Scan::Source(scan) => (scan.realization.fields.iter())
            .find(|field| field.column == read.name)
            .map(|field| field.ordinal),
        Scan::Stage(stage) => shown_field(&stage.body, read),
        _ => None,
    }
}

/// The same of a column that `body` itself gives.
fn shown_field(body: &RowBody, read: &StageColumn) -> Option<i64> {
    let own = match &body.scan {
        Scan::Source(scan) => &scan.symbol.name,
        Scan::Stage(stage) => &stage.symbol.name,
        _ => return None,
    };
    let column = body.columns.iter().find_map(|column| match column {
        RowColumn::Carry(c) if c.column.name == read.name => Some(&c.read),
        // Not a field of a row that a let captures.
        RowColumn::Value(c) if c.column.name == read.name => match &c.value {
            rows::RowValue::SQLStageReference(r)
                if (r.scope.as_ref()).is_none_or(|scope| scope.name == *own) =>
            {
                Some(&r.column)
            }
            _ => None,
        },
        _ => None,
    })?;
    read_field(body, column)
}

/// py: `_project/project_sql_emission_results.py:299`
/// The retained static LIMIT at this definition's result boundary.
pub struct ResultLimit {
    pub limit: OrCompiled<ProjectSQLResultLimit, CompiledResultBoundary>,
    pub boundary: ResultBlock,
    pub value: LimitValue,
}
/// A LIMIT's static value, or its header parameter's placeholder.
#[derive(Clone)]
pub enum LimitValue {
    Static(i64),
    Parameter(Arc<SQLParameterRead>),
}
impl ResultLimit {
    /// py: line 306
    pub fn __repr__(&self) -> String {
        match &self.value {
            LimitValue::Static(value) => format!("ResultLimit(value={value}, limit=...)"),
            LimitValue::Parameter(_) => "ResultLimit(parameter=..., limit=...)".to_owned(),
        }
    }
    /// The count of rows: the static value, or the one that a binding proves; else None.
    pub fn count(&self) -> Option<i64> {
        match &self.value {
            LimitValue::Static(value) => Some(*value),
            LimitValue::Parameter(read) => rows::bound_count(&read.realization),
        }
    }
    /// The placeholder of a header parameter.
    pub fn parameter(&self) -> Option<&Arc<SQLParameterRead>> {
        match &self.value {
            LimitValue::Static(_) => None,
            LimitValue::Parameter(read) => Some(read),
        }
    }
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
identity!(
    RowResultUse,
    ResultStage,
    ResultColumn,
    ResultGroupColumn,
    ResultDistinct,
    ResultOrderItem,
    ResultOrder,
    ResultLimit,
    RowResultBody
);

name_debug!(
    RowResultUse,
    ResultStage,
    ResultColumn,
    ResultGroupColumn,
    ResultDistinct,
    ResultOrderItem,
    ResultOrder,
    ResultLimit,
    RowResultBody
);

/// py: `_project/project_sql_emission_results.py:311`
/// One generated SELECT realizing every result boundary of one definition.
pub struct RowResultBody {
    pub definition: Arc<crate::_project::project_sql_emission_scopes::ScopeDefinition>,
    pub boundaries: Vec<ResultBlock>,
    pub index: i64,
    pub scan: Arc<RowResultUse>,
    pub columns: Vec<crate::py::ResultColumnOrResultGroupColumn>,
    /// The terminal result ports (the compiled path keeps the terminal columns,
    /// `PortObject::Column`).
    pub terminals: Vec<PortObject>,
    pub distinct: Option<Arc<ResultDistinct>>,
    pub order: Option<Arc<ResultOrder>>,
    pub limit: Option<Arc<ResultLimit>>,
    pub r#final: bool,
    pub symbol: Option<Arc<SQLSymbol>>,
    pub cte_columns: Vec<Arc<SQLSymbol>>,
    pub predicate: (),
    pub aggregation: (),
    pub window: (),
    /// The private ordinal column of a terminal some Collect reads, or None.
    pub ordinal: Option<Arc<CollectOrdinal>>,
}
impl RowResultBody {
    /// py: line 333
    /// The first boundary names this body wherever a stage block would.
    pub fn block(&self) -> &ResultBlock {
        &self.boundaries[0]
    }
    /// py: line 338
    pub fn __repr__(&self) -> String {
        let some = |present: bool| if present { "..." } else { "None" };
        format!(
            "RowResultBody(index={}, final={}, boundaries=<{}>, columns=<{}>, distinct={}, order={}, limit={})",
            self.index,
            if self.r#final { "True" } else { "False" },
            self.boundaries.len(),
            self.columns.len(),
            some(self.distinct.is_some()),
            some(self.order.is_some()),
            some(self.limit.is_some())
        )
    }
}

/// py: `_project/project_sql_emission_results.py:348`
/// The published rule one retained result demand belongs to (`entry.family.value`,
/// `entry.subject.kind.value`).
pub fn demand_rule(family: &str, subject_kind: &str) -> Option<&'static str> {
    if family != "result" {
        return None;
    }
    DEMAND_RULES
        .iter()
        .find(|(kind, _)| *kind == subject_kind)
        .map(|(_, rule)| *rule)
}

/// py: `_project/project_sql_emission_results.py:356`
/// Every definition's result boundaries in retained order.
pub fn boundaries_by_definition(
    plan: &ProjectSQLPlan,
) -> IndexMap<Arc<Ref>, Vec<Arc<ProjectSQLResultBoundary>>> {
    let mut grouped = grouping::_grouped(&plan.result_boundaries, |b| &b.definition);
    for items in grouped.values_mut() {
        items.sort_by_key(|b| b.position);
    }
    grouped
}

/// py: `_project/project_sql_emission_results.py:368`
/// Result ports grouped by (boundary, role) in retained position order.
pub fn ports_by_boundary(
    plan: &ProjectSQLPlan,
) -> IndexMap<(Arc<Ref>, ROLES), Vec<Arc<ProjectSQLResultPort>>> {
    let mut grouped: IndexMap<(Arc<Ref>, ROLES), Vec<Arc<ProjectSQLResultPort>>> = IndexMap::new();
    for port in &plan.result_ports {
        grouped
            .entry((port.boundary.clone(), port.role))
            .or_default()
            .push(port.clone());
    }
    for items in grouped.values_mut() {
        items.sort_by_key(|p| p.position);
    }
    grouped
}

/// py: `_project/project_sql_emission_results.py:380`
/// The PROJECTION-role result ports one visible projection block publishes.
pub fn projection_terminals(
    plan: &ProjectSQLPlan,
    block_ref: &Arc<Ref>,
) -> Vec<Arc<ProjectSQLResultPort>> {
    ports_by_boundary(plan)
        .swap_remove(&(block_ref.clone(), ROLES::Projection))
        .unwrap_or_default()
}

/// py: `_project/project_sql_emission_results.py:386`
/// Whether every result boundary has the closed chain shape this owner emits. (`kind` is a
/// closed enum here, always one of `KINDS`.)
pub fn boundaries_admitted(plan: &ProjectSQLPlan) -> bool {
    let projections: HashMap<&Arc<Ref>, &Arc<ProjectSQLSelectBlock>> = plan
        .blocks
        .iter()
        .filter(|b| b.kind.value() == "projection")
        .map(|b| (&b.definition, b))
        .collect();
    for (definition, boundaries) in boundaries_by_definition(plan) {
        let Some(projection) = projections.get(&definition) else {
            return false;
        };
        let mut predecessor = &projection.r#ref;
        let mut seen = HashSet::new();
        for (position, boundary) in boundaries.iter().enumerate() {
            if boundary.position != position as i64
                || !Arc::ptr_eq(&boundary.predecessor, predecessor)
                || !seen.insert(boundary.kind)
            {
                return false;
            }
            predecessor = &boundary.r#ref;
        }
    }
    true
}

/// py: `_project/project_sql_emission_results.py:413`
/// The bounded node contribution of one result body's own structures.
pub fn node_count(body: &RowResultBody) -> i64 {
    i64::from(body.distinct.is_some())
        + body.order.as_ref().map_or(0, |o| o.items.len() as i64)
        + i64::from(body.limit.is_some())
        + body.ordinal.as_ref().map_or(0, |o| 1 + o.keys.len() as i64)
        + body
            .columns
            .iter()
            .map(|column| match column {
                R::ResultGroupColumn(c) => c.carriers.len() as i64 - 1,
                R::ResultColumn(_) => 0,
            })
            .sum::<i64>()
}

/// py: `_project/project_sql_emission_results.py:429`
/// Classify the retained ORDER carrier from the entry's own authority (see the Python
/// docstring). `active.items is source.clause.items` compares the item lists by value: both
/// are the clause's own tuple, and `tuple(t) is t` keeps identity in Python.
pub fn order_carrier(
    ast: &pietto_ast::ast_nodes::Ast,
    entry: &pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry,
    boundary: &ProjectSQLResultBoundary,
    order: &ProjectSQLOrder,
) -> Option<&'static str> {
    use pietto_plan::py::ProjectIRLogicalOperatorOccurrenceOrProjectIRQueryBlockOperatorOccurrenceEtcacc49c as Operator;
    use pietto_plan::py::ProjectIRQueryBlockResultPropertiesOrProjectIRPropertyStage as Properties;
    use pietto_project_core::_project::project_ir_properties::ProjectIRProvidedProperty as Provided;
    use pietto_qbir::_project::project_query_block_ir::{
        ProjectIRConcreteQueryBlockEntry as Entry, ProjectIRQueryBlockOperatorEvidence as Evidence,
        ProjectIRQueryBlockRelationOrdering as Ordering,
    };
    let source = &order.source;
    source.inputs.as_ref()?;
    let items = &ast.get(source.clause).items;
    let properties = &boundary.properties;
    // `getattr(properties, "ordering", None)`.
    let ordering = match properties {
        Properties::ProjectIRQueryBlockResultProperties(p) => p.ordering.as_ref(),
        Properties::ProjectIRPropertyStage(_) => None,
    };
    let node = match &boundary.operator {
        Operator::ProjectIRLogicalOperatorOccurrence(o) => &o.node,
        Operator::ProjectIRQueryBlockOperatorOccurrence(o) => &o.node,
    };
    let (active_properties, active_output) = match entry {
        Entry::ProjectIRCompletedQueryBlockOutput(_) => {
            let evidence = matches!(&boundary.operator,
                Operator::ProjectIRQueryBlockOperatorOccurrence(o)
                    if matches!(&o.evidence, Evidence::ProjectRelationOrdering(e) if Arc::ptr_eq(e, source)));
            let ordered = matches!(ordering, Some(Ordering::ProjectRelationOrdering(o)) if Arc::ptr_eq(o, source));
            return (evidence && ordered).then_some(COMPLETED);
        }
        Entry::ProjectIRReusedEffectiveOutput(e) => (&e.active_properties, &e.active_output),
        Entry::ProjectIRReboundExistingOutput(e) => (&e.active_properties, &e.active_output),
        // Their active output is a query-block row output, never a provided ordering's.
        Entry::ProjectIRCompletedSetOperationOutput(_)
        | Entry::ProjectIRCompletedValuesOutput(_) => {
            return None;
        }
    };
    let Some(Ordering::ProjectIRProvidedRelationOrdering(active)) = &active_properties.ordering
    else {
        return None;
    };
    if !Arc::ptr_eq(&active.output, active_output) || active.items != *items {
        return None;
    }
    match entry {
        Entry::ProjectIRReusedEffectiveOutput(entry) => {
            let Properties::ProjectIRPropertyStage(stage) = properties else {
                return None;
            };
            if !Arc::ptr_eq(stage, &entry.semantic_entry.fragment.property_stage) {
                return None;
            }
            // The historical stage provides one ordering per output it orders; the ORDER
            // operator's own output is the carrier this boundary realizes.
            let provided: Vec<_> = stage
                .provided
                .iter()
                .filter_map(|p| match p {
                    Provided::ProjectIRProvidedRelationOrdering(p)
                        if Arc::ptr_eq(&p.output.occurrence.producer, node) =>
                    {
                        Some(p)
                    }
                    _ => None,
                })
                .collect();
            match &provided[..] {
                [only] if only.items == *items => Some(ORDINARY),
                _ => None,
            }
        }
        Entry::ProjectIRReboundExistingOutput(entry) => {
            let Properties::ProjectIRQueryBlockResultProperties(row) = properties else {
                return None;
            };
            let Some(Ordering::ProjectIRProvidedRelationOrdering(provided)) = ordering else {
                return None;
            };
            (provided.items == *items
                && matches!(&row.relational.output,
                    pietto_project_core::_project::project_ir_relational_properties::ProjectIRRelationalRowOutput::ProjectIRRelationRowOutput(o)
                        if Arc::ptr_eq(&provided.output, o))
                && entry.row_properties.iter().any(|p| Arc::ptr_eq(p, row))
                && !Arc::ptr_eq(&entry.active_output, &entry.semantic_entry.output))
            .then_some(REBOUND)
        }
        _ => unreachable!("returned above"),
    }
}

/// py: `_project/project_sql_emission_results.py:487`
/// The one input port an ORDER use binds: its lowest-position resolved port (every port a use
/// lists is a value-identical visible copy of one target). None for a use without one.
pub fn bound_port(
    r#use: &ProjectSQLOrderUse,
    inputs: &[Arc<ProjectSQLResultPort>],
) -> Option<Arc<ProjectSQLResultPort>> {
    let matches: Vec<_> = r#use
        .ports
        .iter()
        .filter_map(|r| inputs.iter().rfind(|port| Arc::ptr_eq(&port.r#ref, r)))
        .collect();
    if matches.len() != r#use.ports.len() || matches.is_empty() {
        return None;
    }
    // `min` keeps the first of equal positions.
    matches
        .into_iter()
        .min_by_key(|port| port.position)
        .cloned()
}

/// py: `_project/project_sql_emission_results.py:502`
/// Match one authored computed ORDER key to one visible projection value. `Err` is the raised
/// `ValueError` for an expression outside `_KNOWN_EXPRESSIONS`: a projection may hold one,
/// such as `any(...)`, so every caller refuses instead of unwinding.
pub fn _same_order_expression(
    ast: &pietto_ast::ast_nodes::Ast,
    left: pietto_ast::ast_nodes::Expr,
    right: pietto_ast::ast_nodes::Expr,
) -> Result<bool, &'static str> {
    use pietto_ast::ast_nodes::Expr as X;
    let known = |e: &X| {
        matches!(
            e,
            X::LiteralExpr(_)
                | X::ParameterRefExpr(_)
                | X::NameExpr(_)
                | X::DottedNameExpr(_)
                | X::CallExpr(_)
                | X::UnaryExpr(_)
                | X::ConditionalExpr(_)
                | X::MembershipExpr(_)
                | X::RelationExistsExpr(_)
                | X::RelationScalarExpr(_)
                | X::RelationMembershipExpr(_)
                | X::CastExpr(_)
                | X::BinaryExpr(_)
                | X::ComparisonExpr(_)
                | X::BetweenExpr(_)
                | X::IsNullExpr(_)
                | X::WindowExpr(_)
        )
    };
    if !known(&left) || !known(&right) {
        return Err("Unknown ORDER expression");
    }
    let same = |a: X, b: X| _same_order_expression(ast, a, b);
    let all = |a: &[X], b: &[X]| -> Result<bool, &'static str> {
        if a.len() != b.len() {
            return Ok(false);
        }
        for (a, b) in a.iter().zip(b) {
            if !same(*a, *b)? {
                return Ok(false);
            }
        }
        Ok(true)
    };
    Ok(match (left, right) {
        (X::NameExpr(l), X::NameExpr(r)) => ast.get(l).name == ast.get(r).name,
        (X::DottedNameExpr(l), X::DottedNameExpr(r)) => ast.get(l).parts == ast.get(r).parts,
        (X::LiteralExpr(l), X::LiteralExpr(r)) => {
            use pietto_ast::ast_nodes::LiteralValue as V;
            // `type(l.value) is type(r.value) and l.value == r.value`.
            match (&ast.get(l).value, &ast.get(r).value) {
                (V::None, V::None) => true,
                (V::Bool(a), V::Bool(b)) => a == b,
                (V::Int(a), V::Int(b)) => a == b,
                (V::Str(a), V::Str(b)) => a == b,
                (V::Date(a), V::Date(b)) => a == b,
                (V::DateTime(a), V::DateTime(b)) => a == b,
                (a, b) => a.binary64().is_some_and(|a| b.binary64() == Some(a)),
            }
        }
        (X::ParameterRefExpr(l), X::ParameterRefExpr(r)) => {
            // Matching only: one header parameter is one value, never a new use.
            let (l, r) = (ast.get(l), ast.get(r));
            l.name == r.name && l.ordinal == r.ordinal
        }
        (X::UnaryExpr(l), X::UnaryExpr(r)) => {
            let (l, r) = (ast.get(l), ast.get(r));
            l.operator == r.operator && same(l.operand, r.operand)?
        }
        (X::BinaryExpr(l), X::BinaryExpr(r)) => {
            let (l, r) = (ast.get(l), ast.get(r));
            l.operator == r.operator && same(l.left, r.left)? && same(l.right, r.right)?
        }
        (X::ComparisonExpr(l), X::ComparisonExpr(r)) => {
            let (l, r) = (ast.get(l), ast.get(r));
            l.operator == r.operator && same(l.left, r.left)? && same(l.right, r.right)?
        }
        (X::IsNullExpr(l), X::IsNullExpr(r)) => {
            let (l, r) = (ast.get(l), ast.get(r));
            l.negated == r.negated && same(l.value, r.value)?
        }
        (X::BetweenExpr(l), X::BetweenExpr(r)) => {
            let (l, r) = (ast.get(l), ast.get(r));
            same(l.value, r.value)? && same(l.lower, r.lower)? && same(l.upper, r.upper)?
        }
        (X::CallExpr(l), X::CallExpr(r)) => {
            let (l, r) = (ast.get(l), ast.get(r));
            let callee = |c: pietto_ast::ast_nodes::NameOrDotted| match c {
                pietto_ast::ast_nodes::NameOrDotted::NameExpr(i) => X::NameExpr(i),
                pietto_ast::ast_nodes::NameOrDotted::DottedNameExpr(i) => X::DottedNameExpr(i),
            };
            same(callee(l.callee), callee(r.callee))? && all(&l.arguments, &r.arguments)?
        }
        (X::ConditionalExpr(l), X::ConditionalExpr(r)) => {
            let (l, r) = (ast.get(l), ast.get(r));
            same(l.when_true, r.when_true)?
                && same(l.condition, r.condition)?
                && same(l.when_false, r.when_false)?
        }
        (X::MembershipExpr(l), X::MembershipExpr(r)) => {
            let (l, r) = (ast.get(l), ast.get(r));
            l.negated == r.negated && same(l.value, r.value)? && all(&l.options, &r.options)?
        }
        (X::CastExpr(l), X::CastExpr(r)) => {
            let (l, r) = (ast.get(l), ast.get(r));
            l.target == r.target && same(l.value, r.value)?
        }
        _ => false,
    })
}

pub use pietto_project_core::_project::project_final_outputs::ProjectIntKey as IntKey;

/// Preserve the original two-field record for a plain port. The only
/// additional fields are structural operators and unsigned Int literals.
/// No source text or new bind slot is needed to replay the order.
pub fn compiled_order_key(entry: &Value) -> _Compiled<Option<IntKey>> {
    use pietto_project_base::_project::project_compiled_schema::CompiledError;
    let reject = || SchemaError::Compiled(CompiledError::new("COMPILED_RESULT_ORDER"));
    match entry.tuple() {
        Some([_, _]) => Ok(None),
        Some([_, _, Value::Str(op)]) if op == "negate" => Ok(Some(IntKey::Negate)),
        Some([_, _, Value::Str(op), Value::Int(n)]) if *n >= 0 => {
            let token = match op.as_str() {
                "+" => "+",
                "-" => "-",
                "*" => "*",
                _ => return Err(reject()),
            };
            Ok(Some(IntKey::Binary(token, *n)))
        }
        _ => Err(reject()),
    }
}

pub(super) fn key_tokens(
    op: IntKey,
    family: &str,
) -> (&'static str, Option<(String, i64)>, String) {
    let ty = if family == "postgres" {
        "BIGINT"
    } else {
        "SIGNED"
    };
    let close = format!(" AS {ty}))");
    match op {
        IntKey::Negate if family == "postgres" => ("(-CAST(", None, close),
        // `parameters::sign_open`: the port may be a constant below zero to MySQL.
        IntKey::Negate => ("(CAST(0 AS SIGNED) - CAST(", None, close),
        IntKey::Binary(op, n) => ("(CAST(", Some((format!(" AS {ty}) {op} CAST("), n)), close),
    }
}

/// Locate the unique typed leaf of the authored key. Its port must have
/// survived the projection. A missing or duplicate binding is not evidence.
pub fn bound_int_key<'a>(
    ast: &pietto_ast::ast_nodes::Ast,
    plan: &'a ProjectSQLPlan,
    item: &ProjectSQLOrderItem,
) -> Option<(IntKey, &'a Arc<ProjectSQLOrderUse>)> {
    use pietto_ast::ast_nodes::Expr;
    use pietto_semantic::semantic::model::{TypeKind, ValueTypeKind};
    let [input] = item.uses.as_slice() else {
        return None;
    };
    let (op, read) = IntKey::parse(ast, item.source.expression)?;
    if !plan.let_values.is_empty()
        || !plan.expression_block_uses.is_empty()
        || plan.sources.len() != 1
        || !plan.joins.is_empty()
        || !plan.aggregations.is_empty()
        || !plan.distincts.is_empty()
        || !plan.windows.is_empty()
        || !plan.collects.is_empty()
        || !plan.captures.is_empty()
        || !plan.set_bodies.is_empty()
        || !plan.values_bodies.is_empty()
        || !Arc::ptr_eq(&item.value, &item.expression)
    {
        return None;
    }
    let same = |a: &Arc<Ref>, b: &Arc<Ref>| Arc::ptr_eq(a, b);
    let node = |r: &Arc<Ref>| {
        plan.order_expressions
            .get(usize::try_from(r.position).ok()?)
            .filter(|e| {
                same(&e.r#ref, r)
                    && same(&e.item, &item.r#ref)
                    && e.value_type.kind == ValueTypeKind::Known
                    && e.value_type.resolved_type.kind == TypeKind::Builtin
                    && e.value_type.resolved_type.name == "Int"
            })
    };
    let root = node(&item.expression)?;
    if root.r#use.is_some() || root.expression != item.source.expression {
        return None;
    }
    let first = node(root.operands.first()?)?;
    if !first.operands.is_empty() || first.expression != read || !same(first.r#use.as_ref()?, input)
    {
        return None;
    }
    match (root.operands.as_slice(), op, item.source.expression) {
        ([_], IntKey::Negate, _) => (),
        ([_, r], IntKey::Binary(..), Expr::BinaryExpr(b)) => {
            let literal = node(r)?;
            if !literal.operands.is_empty()
                || literal.r#use.is_some()
                || literal.expression != ast.get(b).right
            {
                return None;
            }
        }
        _ => return None,
    }
    let usage = plan.order_uses.get(usize::try_from(input.position).ok()?)?;
    if !same(&usage.r#ref, input)
        || !same(&usage.item, &item.r#ref)
        || usage.source.expression != read
        || usage.ports.len() != 1
        || usage.requirement.is_some()
    {
        return None;
    }
    let mut visible = false;
    for p in &plan.projections {
        let Some(e) = usize::try_from(p.expression.position)
            .ok()
            .and_then(|i| plan.expressions.get(i))
        else {
            continue;
        };
        // A projection of an unknown class is no evidence either way: refuse.
        if _same_order_expression(ast, e.expression(), read).ok()? {
            visible = true;
            break;
        }
    }
    if !visible {
        return None;
    }
    Some((op, usage))
}

/// py: `_project/project_sql_emission_results.py:569`
/// Require each computed-key leaf to have a visible result-scope port.
pub fn _computed_order_inputs_visible(
    ast: &pietto_ast::ast_nodes::Ast,
    root: &Arc<ProjectSQLOrderExpression>,
    expressions: &HashMap<&Arc<Ref>, &Arc<ProjectSQLOrderExpression>>,
    projection: &crate::_project::project_sql_emission_ast::RowBody,
    plan: &ProjectSQLPlan,
) -> bool {
    use crate::_project::project_sql_emission_ast::RowColumn;
    let mut pending = vec![Some(root)];
    let mut seen = HashSet::new();
    while let Some(node) = pending.pop() {
        let Some(node) = node.filter(|node| seen.insert(Arc::as_ptr(&node.r#ref))) else {
            return false;
        };
        if node.r#use.is_some() {
            let mut visible = false;
            for column in &projection.columns {
                let RowColumn::Value(column) = column else {
                    continue;
                };
                match _same_order_expression(
                    ast,
                    plan.expressions[column.expression.position() as usize].expression(),
                    node.expression,
                ) {
                    Ok(false) => (),
                    Ok(true) => {
                        visible = true;
                        break;
                    }
                    Err(_) => return false,
                }
            }
            if !visible {
                return false;
            }
            continue;
        }
        pending.extend(node.operands.iter().map(|r| expressions.get(r).copied()));
    }
    true
}

/// py: `_project/project_sql_emission_results.py:595`
/// Realize one definition's result boundaries as its terminal SELECT. `inline`: the definition
/// is a let with capture lines (never CTEs). `ordinal`: a Collect reads this terminal, so
/// without DISTINCT it carries the private ordinal column of its own ORDER. Python's `symbol`
/// callable is always `SQLSymbol`.
pub fn build_result_body(
    ast: &pietto_ast::ast_nodes::Ast,
    request: &crate::_project::project_sql_emission_contract::PreparedEmission,
    definition: &Arc<crate::_project::project_sql_emission_scopes::ScopeDefinition>,
    boundaries: &[Arc<ProjectSQLResultBoundary>],
    projection: &Arc<crate::_project::project_sql_emission_ast::RowBody>,
    index: i64,
    r#final: bool,
    inline: bool,
    ordinal: bool,
    mut native: Option<&mut Uses>,
) -> Result<Arc<RowResultBody>, Arc<crate::_project::project_sql_emission_contract::Blocker>> {
    use crate::_project::project_sql_emission_ast::{RowColumn, problem};
    use crate::_project::project_sql_emission_nested::{self as nested, GroupColumn};
    use crate::_project::project_sql_emission_rows as rows;
    use crate::_project::project_sql_emission_scopes::Terminal;
    use pietto_ast::ast_nodes::Definition as D;
    use pietto_plan::_project::project_sql_plan_results::ProjectSQLResultPortKey as Key;
    use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as O;
    use pietto_project_core::py::ProjectCompletedOutputFieldOrProjectRowEquivalenceInput as Selected;
    type Port = Arc<ProjectSQLResultPort>;

    let plan = request
        .plan()
        .unwrap_or_else(|error| panic!("{}: {}", error.class, error.message));
    let entry = &definition.original.entry;
    let exports = &definition.original.exports;
    let ports = ports_by_boundary(&plan);
    let by_ref = |r: &Arc<Ref>| Arc::as_ptr(r);
    let distincts: HashMap<_, _> = plan
        .distincts
        .iter()
        .map(|d| (by_ref(&d.boundary), d))
        .collect();
    let mut quotient_fields: HashMap<_, Vec<&Arc<ProjectSQLQuotientField>>> = HashMap::new();
    for field in &plan.quotient_fields {
        quotient_fields
            .entry(by_ref(&field.distinct))
            .or_default()
            .push(field);
    }
    let orders: HashMap<_, _> = plan
        .orders
        .iter()
        .map(|o| (by_ref(&o.boundary), o))
        .collect();
    let items: HashMap<_, _> = plan
        .order_items
        .iter()
        .map(|i| (by_ref(&i.r#ref), i))
        .collect();
    let expressions: HashMap<&Arc<Ref>, &Arc<ProjectSQLOrderExpression>> = plan
        .order_expressions
        .iter()
        .map(|e| (&e.r#ref, e))
        .collect();
    let uses: HashMap<_, _> = plan
        .order_uses
        .iter()
        .map(|u| (by_ref(&u.r#ref), u))
        .collect();
    let hidden: HashSet<_> = plan
        .hidden_order_requirements
        .iter()
        .map(|h| by_ref(&h.item))
        .collect();
    let limits: HashMap<_, _> = plan
        .result_limits
        .iter()
        .map(|v| (by_ref(&v.boundary), v))
        .collect();
    let first = &boundaries[0];
    let problem = |code: &str, detail: &str, subject: &Ref, location| {
        Err(problem(code, detail, subject, location))
    };
    let role = |boundary: &Arc<Ref>, role: ROLES| -> Vec<Port> {
        ports
            .get(&(boundary.clone(), role))
            .cloned()
            .unwrap_or_default()
    };
    // `port.key is not previous.key` (a stage key's members compare by identity).
    let same_key = |a: &Key, b: &Key| match (a, b) {
        (Key::Port(a), Key::Port(b)) => Arc::ptr_eq(a, b),
        (Key::Stage(a), Key::Stage(b)) => a == b,
        (Key::ValuesField(a), Key::ValuesField(b)) => Arc::ptr_eq(a, b),
        (Key::SetField(a), Key::SetField(b)) => Arc::ptr_eq(a, b),
        _ => false,
    };
    let same_port = |a: &Option<Arc<ProjectSQLPort>>, b: &Option<Arc<ProjectSQLPort>>| match (a, b)
    {
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        (None, None) => true,
        _ => false,
    };

    let mut carried = role(&projection.block.project().r#ref, ROLES::Projection);
    if carried.len() != projection.columns.len()
        || projection
            .columns
            .iter()
            .zip(&carried)
            .any(|(column, port)| !column.column().terminal.is(&port.r#ref))
    {
        return problem(
            "PIE-B1001",
            "internal_result_projection_port_drift",
            &first.r#ref,
            None,
        );
    }
    if projection.r#final || projection.symbol.is_none() != inline {
        return problem(
            "PIE-B1001",
            "internal_result_projection_not_a_closed_stage",
            &first.r#ref,
            None,
        );
    }
    let mut origin: HashMap<*const Ref, (Port, Arc<StageColumn>)> = HashMap::new();
    for (port, column) in carried.iter().zip(&projection.columns) {
        origin.insert(by_ref(&port.r#ref), (port.clone(), column.column().clone()));
    }
    // A nested group is carried whole; it is never a DISTINCT field or an ORDER key
    // (PIE-S2805), so meeting one there is a structural drift.
    let groups: Vec<(Arc<StageColumn>, GroupColumn)> = projection
        .columns
        .iter()
        .filter_map(|column| match column {
            RowColumn::Collect(c) => Some((c.column.clone(), GroupColumn::Collect(c.clone()))),
            RowColumn::ResultGroup(c) => Some((c.column.clone(), GroupColumn::Result(c.clone()))),
            _ => None,
        })
        .collect();
    let group_of = |read: &Arc<StageColumn>| {
        groups
            .iter()
            .find(|(column, _)| Arc::ptr_eq(column, read))
            .map(|(_, g)| g)
    };
    let mut traces: HashMap<*const Ref, Vec<Arc<ResultStage>>> = carried
        .iter()
        .filter(|port| port.canonical.is_some())
        .map(|port| (by_ref(&port.r#ref), Vec::new()))
        .collect();
    let (mut distinct, mut order, mut limit) = (None, None, None);
    for boundary in boundaries {
        let inputs = role(&boundary.r#ref, ROLES::Input);
        let outputs = role(&boundary.r#ref, ROLES::Output);
        if inputs.len() != carried.len()
            || inputs.iter().zip(&carried).any(|(port, previous)| {
                !Arc::ptr_eq(&port.source, &previous.r#ref)
                    || !same_port(&port.canonical, &previous.canonical)
                    || !same_key(&port.key, &previous.key)
            })
        {
            return problem(
                "PIE-B1001",
                "internal_result_boundary_input_drift",
                &boundary.r#ref,
                None,
            );
        }
        let visible: Vec<Port> = inputs
            .iter()
            .filter(|p| p.canonical.is_some())
            .cloned()
            .collect();
        if outputs.len() != visible.len()
            || outputs.iter().zip(&visible).any(|(port, previous)| {
                !Arc::ptr_eq(&port.source, &previous.r#ref)
                    || !same_port(&port.canonical, &previous.canonical)
            })
        {
            return problem(
                "PIE-B1001",
                "internal_result_boundary_output_drift",
                &boundary.r#ref,
                None,
            );
        }
        if visible.len() != exports.len()
            || visible.iter().zip(exports).any(|(port, export)| {
                !Arc::ptr_eq(port.canonical.as_ref().expect("visible"), export)
            })
        {
            return problem(
                "PIE-B1001",
                "internal_result_visible_tuple_drift",
                &boundary.r#ref,
                None,
            );
        }
        for (port, previous) in inputs.iter().zip(&carried) {
            let carried_origin = origin[&by_ref(&previous.r#ref)].clone();
            origin.insert(by_ref(&port.r#ref), carried_origin);
            if let Some(trace) = traces.get(&by_ref(&previous.r#ref)).cloned() {
                traces.insert(by_ref(&port.r#ref), trace);
            }
        }
        let mut stage_fields: HashMap<*const Ref, Arc<ProjectSQLQuotientField>> = HashMap::new();
        match boundary.kind {
            KINDS::Distinct => {
                let Some(value) = distincts
                    .get(&by_ref(&boundary.r#ref))
                    .filter(|_| distinct.is_none())
                else {
                    return problem(
                        "PIE-B1001",
                        "internal_distinct_boundary_evidence_missing",
                        &boundary.r#ref,
                        None,
                    );
                };
                // Only a carried group is a DISTINCT field (D73.05): a Collect read of this
                // body never is (PIE-S2805).
                if !groups.is_empty()
                    && (request.family != "postgres"
                        || groups
                            .iter()
                            .any(|(_, g)| matches!(g, GroupColumn::Collect(_))))
                {
                    return problem(
                        "PIE-B1001",
                        "internal_distinct_over_nested_group",
                        &boundary.r#ref,
                        None,
                    );
                }
                let mut fields: Vec<Arc<ProjectSQLQuotientField>> = quotient_fields
                    .get(&by_ref(&value.r#ref))
                    .map(|f| f.iter().map(|f| (*f).clone()).collect())
                    .unwrap_or_default();
                fields.sort_by_key(|f| f.position);
                if visible.len() != inputs.len()
                    || fields.len() != inputs.len()
                    || fields.len() != value.fields.len()
                    || fields
                        .iter()
                        .zip(&value.fields)
                        .any(|(f, r)| !Arc::ptr_eq(&f.r#ref, r))
                    || fields.iter().enumerate().any(|(i, f)| {
                        f.position != i as i64
                            || !Arc::ptr_eq(&f.input, &inputs[i].r#ref)
                            || !Arc::ptr_eq(&f.output, &outputs[i].r#ref)
                            || !Arc::ptr_eq(&f.canonical, &exports[i])
                    })
                {
                    return problem(
                        "PIE-B1001",
                        "internal_distinct_tuple_includes_hidden_value",
                        &boundary.r#ref,
                        None,
                    );
                }
                for (field, port) in fields.iter().zip(&inputs) {
                    let location = match &field.equivalence.selected {
                        Selected::ProjectCompletedOutputField(f) => {
                            Some(ast.get(f.item).span.clone())
                        }
                        Selected::ProjectRowEquivalenceInput(_) => panic!(
                            "AttributeError: 'ProjectRowEquivalenceInput' object has no attribute 'item'"
                        ),
                    };
                    if field.equivalence.reason.is_some() {
                        return problem(
                            "PIE-B1003",
                            "distinct_field_equality_not_admitted",
                            &field.r#ref,
                            location,
                        );
                    }
                    let read = &origin[&by_ref(&port.r#ref)].1;
                    // A nested DISTINCT field (D73.05): PostgreSQL compares its count and
                    // arrays by their decoded elements.
                    if group_of(read).is_none()
                        && let Some(detail) = distinct_problem(&request.family, read.realization())
                    {
                        return problem("PIE-B1003", detail, &field.r#ref, location);
                    }
                    stage_fields.insert(by_ref(&port.r#ref), field.clone());
                }
                distinct = Some(Arc::new(ResultDistinct {
                    distinct: (*value).clone().into(),
                    boundary: boundary.clone().into(),
                    fields: fields.into_iter().map(Into::into).collect(),
                }));
            }
            KINDS::Order => {
                let Some(value) = orders
                    .get(&by_ref(&boundary.r#ref))
                    .filter(|_| order.is_none())
                else {
                    return problem(
                        "PIE-B1001",
                        "internal_order_boundary_evidence_missing",
                        &boundary.r#ref,
                        None,
                    );
                };
                let Some(carrier) = order_carrier(ast, entry, boundary, value) else {
                    return problem(
                        "PIE-B1003",
                        "order_key_storage_not_admitted",
                        &boundary.r#ref,
                        None,
                    );
                };
                let mut realized = Vec::new();
                for (position, item_ref) in value.items.iter().enumerate() {
                    let Some(item) = items.get(&by_ref(item_ref)).filter(|item| {
                        Arc::ptr_eq(&item.ordering, &value.r#ref)
                            && item.position == position as i64
                    }) else {
                        return problem(
                            "PIE-B1001",
                            "internal_order_item_inventory_drift",
                            &boundary.r#ref,
                            None,
                        );
                    };
                    let location = Some(ast.get(item.source.item).span.clone());
                    if !Arc::ptr_eq(&item.value, &item.expression)
                        || hidden.contains(&by_ref(&item.r#ref))
                    {
                        return problem(
                            "PIE-B1003",
                            "hidden_order_key_not_admitted",
                            &item.r#ref,
                            location,
                        );
                    }
                    let Some(root) = expressions.get(&item.expression).filter(|root| {
                        Arc::ptr_eq(&root.item, &item.r#ref)
                            && root.expression == item.source.expression
                    }) else {
                        return problem(
                            "PIE-B1001",
                            "internal_order_expression_inventory_drift",
                            &item.r#ref,
                            location,
                        );
                    };
                    let (r#use, port, integer_key) = match root
                        .r#use
                        .as_ref()
                        .filter(|_| root.operands.is_empty())
                    {
                        Some(use_ref) => {
                            if !rows::extended_expressions(&request.family)
                                && matches!(
                                    item.source.source,
                                    pietto_project_core::_project::project_final_outputs::ProjectRelationOrderSource::ProjectModuleSelectFact(_)
                                )
                            {
                                return problem(
                                    "PIE-B1003",
                                    "order_expression_not_admitted",
                                    &item.r#ref,
                                    location,
                                );
                            }
                            let Some(r#use) = uses.get(&by_ref(use_ref)).filter(|u| {
                                Arc::ptr_eq(&u.item, &item.r#ref)
                                    && Arc::ptr_eq(&u.scope, &boundary.r#ref)
                                    && u.requirement.is_none()
                                    && u.source.expression == root.expression
                            }) else {
                                return problem(
                                    "PIE-B1001",
                                    "internal_order_use_inventory_drift",
                                    &item.r#ref,
                                    location,
                                );
                            };
                            let Some(port) = bound_port(r#use, &inputs) else {
                                return problem(
                                    "PIE-B1001",
                                    "internal_order_value_port_missing",
                                    &item.r#ref,
                                    location,
                                );
                            };
                            (Some((*r#use).clone()), port, None)
                        }
                        None => {
                            let refused = "order_expression_not_admitted";
                            if !_computed_order_inputs_visible(
                                ast,
                                root,
                                &expressions,
                                projection,
                                &plan,
                            ) {
                                return problem("PIE-B1003", refused, &item.r#ref, location);
                            }
                            let mut matches: Vec<usize> = Vec::new();
                            for (position, column) in projection.columns.iter().enumerate() {
                                let RowColumn::Value(column) = column else {
                                    continue;
                                };
                                match _same_order_expression(
                                    ast,
                                    plan.expressions[column.expression.position() as usize]
                                        .expression(),
                                    item.source.expression,
                                ) {
                                    Ok(false) => (),
                                    Ok(true) => matches.push(position),
                                    Err(_) => {
                                        return problem(
                                            "PIE-B1003",
                                            refused,
                                            &item.r#ref,
                                            location,
                                        );
                                    }
                                }
                            }
                            if let [only] = matches[..] {
                                (None, inputs[only].clone(), None)
                            } else if matches.is_empty()
                                && rows::extended_expressions(&request.family)
                                && !inline
                                && r#final
                                && let Some((operation, usage)) = bound_int_key(ast, &plan, item)
                                && Arc::ptr_eq(&usage.scope, &boundary.r#ref)
                                && let Some(port) = bound_port(usage, &inputs)
                            {
                                (Some(usage.clone()), port, Some(operation))
                            } else {
                                return problem("PIE-B1003", refused, &item.r#ref, location);
                            }
                        }
                    };
                    let read = origin[&by_ref(&port.r#ref)].1.clone();
                    if group_of(&read).is_some() {
                        return problem(
                            "PIE-B1001",
                            "internal_order_over_nested_group",
                            &item.r#ref,
                            location,
                        );
                    }
                    let direction = item.source.direction.value();
                    if !DIRECTIONS.iter().any(|(key, _)| *key == direction)
                        || ast
                            .get(item.source.item)
                            .direction
                            .as_deref()
                            .is_some_and(|authored| authored != direction)
                    {
                        return problem(
                            "PIE-B1004",
                            "order_direction_missing",
                            &item.r#ref,
                            location,
                        );
                    }
                    let tag = {
                        use pietto_semantic::semantic::model::{TypeKind, ValueTypeKind};
                        let value_type = &item.source.value_type;
                        (value_type.kind == ValueTypeKind::Known
                            && value_type.resolved_type.kind == TypeKind::Builtin)
                            .then_some(value_type.resolved_type.name.as_str())
                    };
                    if !order_admitted(&request.family, read.realization())
                        || tag != Some(read.realization().tag.as_str())
                    {
                        return problem(
                            "PIE-B1003",
                            "order_key_not_admitted",
                            &item.r#ref,
                            location,
                        );
                    }
                    realized.push(Arc::new(ResultOrderItem {
                        integer_key,
                        position: position as i64,
                        item: (*item).clone().into(),
                        expression: (*root).clone().into(),
                        r#use: r#use.map(Into::into),
                        port: PortObject::Result(port),
                        read,
                        direction: direction.to_owned(),
                        nulls: None,
                        carrier: carrier.to_owned(),
                    }));
                }
                if realized.is_empty() {
                    return problem(
                        "PIE-B1001",
                        "internal_order_item_inventory_drift",
                        &boundary.r#ref,
                        None,
                    );
                }
                order = Some(Arc::new(ResultOrder {
                    order: (*value).clone().into(),
                    boundary: boundary.clone().into(),
                    carrier: carrier.to_owned(),
                    items: realized,
                }));
            }
            KINDS::Limit => {
                let Some(value) = limits
                    .get(&by_ref(&boundary.r#ref))
                    .filter(|_| limit.is_none())
                else {
                    return problem(
                        "PIE-B1001",
                        "internal_limit_boundary_evidence_missing",
                        &boundary.r#ref,
                        None,
                    );
                };
                let authored = match &entry.owner().definition {
                    O::Definition(D::TableDef(id)) => ast.get(*id).limit_clause,
                    O::Definition(D::QueryDef(id)) => ast.get(*id).limit_clause,
                    _ => panic!("AttributeError: this definition has no attribute 'limit_clause'"),
                };
                let bound = value.value.unwrap_or(value.maximum);
                if authored != Some(value.clause)
                    || resolved_limit(ast, ast.get(value.clause).expression)
                        != Some((value.operand.clone(), value.value))
                    || value.value.is_none() != value.parameter.is_some()
                    || !(0..=value.maximum).contains(&bound)
                    || value.row_count_upper_bound != bound
                {
                    return problem(
                        "PIE-B1004",
                        "limit_static_value_missing",
                        &boundary.r#ref,
                        None,
                    );
                }
                let realized = match (value.value, &value.parameter) {
                    (Some(value), _) => LimitValue::Static(value),
                    (None, read) => {
                        let read = read.as_ref().expect("a LIMIT without a value reads one");
                        match count_parameter(&request.family, read, native.as_deref_mut()) {
                            Ok(read) => LimitValue::Parameter(read),
                            Err((code, detail)) => {
                                return problem(&code, &detail, &boundary.r#ref, None);
                            }
                        }
                    }
                };
                limit = Some(Arc::new(ResultLimit {
                    limit: (*value).clone().into(),
                    boundary: boundary.clone().into(),
                    value: realized,
                }));
            }
        }
        for (port, previous) in outputs.iter().zip(&visible) {
            let carried_origin = origin[&by_ref(&previous.r#ref)].clone();
            origin.insert(by_ref(&port.r#ref), carried_origin);
            let Some(trace) = traces.get(&by_ref(&previous.r#ref)) else {
                return problem(
                    "PIE-B1001",
                    "internal_result_visible_tuple_drift",
                    &boundary.r#ref,
                    None,
                );
            };
            let mut trace = trace.clone();
            trace.push(Arc::new(ResultStage {
                boundary: boundary.clone().into(),
                input_port: PortObject::Result(previous.clone()),
                output_port: PortObject::Result(port.clone()),
                quotient_field: stage_fields
                    .get(&by_ref(&previous.r#ref))
                    .cloned()
                    .map(Into::into),
            }));
            traces.insert(by_ref(&port.r#ref), trace);
        }
        carried = outputs;
    }
    if carried.len() != exports.len()
        || carried.iter().zip(exports).any(|(port, export)| {
            !port
                .canonical
                .as_ref()
                .is_some_and(|c| Arc::ptr_eq(c, export))
        })
    {
        return problem(
            "PIE-B1001",
            "internal_result_terminal_denominator",
            &first.r#ref,
            None,
        );
    }
    if carried.len() != definition.terminals.len()
        || carried.iter().zip(&definition.terminals).any(|(port, terminal)| {
            !matches!(terminal, Terminal::ProjectSQLResultPort(t) if Arc::ptr_eq(t, port))
        })
    {
        return problem("PIE-B1001", "internal_result_terminal_drift", &first.r#ref, None);
    }
    let mut columns = Vec::new();
    for (position, (port, export)) in carried.iter().zip(exports).enumerate() {
        let (projection_port, read) = origin[&by_ref(&port.r#ref)].clone();
        let label = if r#final {
            export.identity.name.clone()
        } else {
            format!("c{position}")
        };
        let column = {
            let mut column = (*read).clone();
            column.position = position as i64;
            column.name = label.clone();
            column.terminal = port.r#ref.clone().into();
            Arc::new(column)
        };
        let symbol = SQLSymbol::new(position as i64 + 1, export.r#ref.clone(), label.as_str());
        let stages = traces[&by_ref(&port.r#ref)].clone();
        let Some(group) = group_of(&read) else {
            columns.push(R::ResultColumn(Arc::new(ResultColumn {
                ordinal: position as i64,
                export: PortObject::Port(export.clone()),
                projection_port: PortObject::Result(projection_port),
                read,
                output: PortObject::Result(port.clone()),
                stages,
                symbol,
                label,
                column,
            })));
            continue;
        };
        // The group reads the projection stage's own carrier columns.
        let names = nested::field_names(match group {
            GroupColumn::Collect(c) => &c.lateral,
            GroupColumn::Result(c) => c.lateral(),
        });
        let labels: Vec<String> = std::iter::once(label.clone())
            .chain(if r#final {
                names
            } else {
                (0..names.len())
                    .map(|j| format!("c{position}_{j}"))
                    .collect()
            })
            .collect();
        assert_eq!(
            group.carriers().len(),
            labels.len(),
            "ValueError: zip() arguments differ in length"
        );
        let carriers = group
            .carriers()
            .iter()
            .zip(labels)
            .enumerate()
            .map(|(carrier_index, ((_, stage, subject), carrier_label))| {
                let subject = if carrier_index == 0 {
                    export.r#ref.clone().into()
                } else {
                    subject.clone()
                };
                (stage.clone(), carrier_label, subject)
            })
            .collect();
        columns.push(R::ResultGroupColumn(Arc::new(ResultGroupColumn {
            ordinal: position as i64,
            export: PortObject::Port(export.clone()),
            projection_port: PortObject::Result(projection_port),
            read,
            output: PortObject::Result(port.clone()),
            stages,
            symbol,
            label,
            column,
            group: nested::original_group(group),
            carriers,
            expression: None,
        })));
    }
    let named = !(r#final || inline);
    let mut body = RowResultBody {
        definition: definition.clone(),
        boundaries: boundaries.iter().cloned().map(Into::into).collect(),
        index,
        scan: Arc::new(RowResultUse {
            body: projection.clone(),
            boundary: first.clone().into(),
            symbol: SQLSymbol::new(0, first.r#ref.clone(), format!("t{}", first.r#ref.position)),
        }),
        columns,
        terminals: carried.iter().cloned().map(PortObject::Result).collect(),
        distinct,
        order,
        limit,
        r#final,
        symbol: named.then(|| SQLSymbol::new(index, first.r#ref.clone(), format!("p{index}"))),
        cte_columns: if named {
            carried
                .iter()
                .enumerate()
                .map(|(i, port)| SQLSymbol::new(i as i64, port.r#ref.clone(), format!("c{i}")))
                .collect()
        } else {
            Vec::new()
        },
        predicate: (),
        aggregation: (),
        window: (),
        ordinal: None,
    };
    if ordinal {
        if body.order.is_none() {
            return problem(
                "PIE-B1001",
                "internal_collect_terminal_without_order",
                &first.r#ref,
                None,
            );
        }
        body.ordinal = nested::ordinal_terminal(&body);
    }
    Ok(Arc::new(body))
}

/// py: `_project/project_sql_emission_results.py:971`
/// Whether comparing `column` compares Text: its own value, or a child of a nested group
/// (D73.05).
pub fn text_compared(column: &R) -> bool {
    match column {
        R::ResultGroupColumn(column) => {
            let target = &column.lateral().target;
            let crate::_project::project_sql_emission_ast::Producer::Unit(unit) = &target.producer
            else {
                panic!("AttributeError: a Collect reads a generated unit");
            };
            (0..target.producer_width()).any(|i| {
                crate::_project::project_sql_emission_ast::unit_column(unit, i)
                    .realization()
                    .tag
                    == "Text"
            })
        }
        R::ResultColumn(column) => column.read.realization().tag == "Text",
    }
}

/// py: `_project/project_sql_emission_results.py:983`
/// Every requirement this result body's own generated structures introduce; `requirement` is
/// the caller's `requirement(kind, subject, rule, premises)`.
pub fn requirements<T>(
    premises: &[Arc<crate::_project::project_sql_emission_contract::Premise>],
    body: &RowResultBody,
    naming: &[Arc<crate::_project::project_sql_emission_contract::Premise>],
    requirement: impl Fn(
        &str,
        &PlanRef,
        &str,
        Vec<Arc<crate::_project::project_sql_emission_contract::Premise>>,
    ) -> T,
) -> Vec<T> {
    use crate::_project::project_sql_emission_contract::PremiseScope;
    let encoding: Vec<_> = premises
        .iter()
        .filter(|p| matches!(p.scope, PremiseScope::Statement) && p.key == "client_encoding")
        .cloned()
        .collect();
    let premises_if = |text: bool| if text { encoding.clone() } else { Vec::new() };
    let mut result = Vec::new();
    if let Some(distinct) = &body.distinct {
        result.push(requirement(
            "distinct_quotient",
            &distinct.distinct.r#ref(),
            "R18",
            Vec::new(),
        ));
        assert_eq!(
            distinct.fields.len(),
            body.columns.len(),
            "ValueError: zip() arguments differ in length"
        );
        for (field, column) in distinct.fields.iter().zip(&body.columns) {
            result.push(requirement(
                "quotient_field_comparison",
                &field.r#ref(),
                "R18",
                premises_if(text_compared(column)),
            ));
        }
    }
    if let Some(order) = &body.order {
        result.push(requirement(
            "relation_ordering",
            &order.order.r#ref(),
            "R19",
            Vec::new(),
        ));
        for item in &order.items {
            let realization = item.read.realization();
            result.push(requirement(
                "order_item",
                &item.item.r#ref(),
                "R19",
                premises_if(realization.tag == "Text"),
            ));
            if realization.nullable != crate::py::BoolOrStr::Bool(false) {
                result.push(requirement(
                    "order_null_posture",
                    &item.item.r#ref(),
                    "R19",
                    Vec::new(),
                ));
            }
        }
    }
    if let Some(limit) = &body.limit {
        let subject = limit.limit.r#ref();
        result.push(match &limit.value {
            LimitValue::Static(_) => requirement("static_limit", &subject, "R21", Vec::new()),
            LimitValue::Parameter(_) => {
                let protocol = (premises.iter())
                    .filter(|p| {
                        matches!(p.scope, PremiseScope::Statement)
                            && ["operator_environment", "parameter_protocol"]
                                .contains(&p.key.as_str())
                    })
                    .cloned()
                    .collect();
                requirement("query_parameter", &subject, "R04", protocol)
            }
        });
    }
    if !body.r#final && (body.order.is_some() || body.limit.is_some()) {
        result.push(requirement(
            "inner_result_boundary",
            &body.block().r#ref(),
            "R21",
            naming.to_vec(),
        ));
    }
    for column in &body.columns {
        let output = match column {
            R::ResultColumn(c) => &c.output,
            R::ResultGroupColumn(c) => &c.output,
        };
        result.push(requirement(
            "result_terminal_column",
            &output.plan_ref(),
            "R03",
            naming.to_vec(),
        ));
    }
    result
}

/// py: `_project/project_sql_emission_results.py:1033`
/// Public evidence for one generated result requirement, from its AST node (`units` is
/// `getattr(query, "units", query.bodies)`).
pub fn requirement_evidence(
    units: &[crate::_project::project_sql_emission_ast::Unit],
    kind: &str,
    subject: &Arc<Ref>,
) -> Vec<IndexMap<String, pyvalue::json::Value>> {
    use crate::_project::project_sql_emission_rows::{int_value, str_value};
    let entry = |pairs: Vec<(&str, pyvalue::json::Value)>| {
        vec![
            pairs
                .into_iter()
                .map(|(k, v)| (k.to_owned(), v))
                .collect::<IndexMap<_, _>>(),
        ]
    };
    let at = |r: &Ref| {
        let mut map = IndexMap::new();
        map.insert("kind".to_owned(), str_value(r.kind.value()));
        map.insert("position".to_owned(), int_value(r.position));
        pyvalue::json::Value::Object(
            map.into_iter()
                .map(|(k, v)| (pyvalue::json::Key::Str(pyvalue::PyStr::from(k.as_str())), v))
                .collect(),
        )
    };
    for unit in units {
        let crate::_project::project_sql_emission_ast::Unit::Result(body) = unit else {
            continue;
        };
        if let Some(distinct) = body
            .distinct
            .as_ref()
            .filter(|_| kind == "distinct_quotient")
            && distinct.distinct.r#ref().is(subject)
        {
            return entry(vec![("fields", int_value(distinct.fields.len() as i64))]);
        }
        if let Some(order) = body
            .order
            .as_ref()
            .filter(|_| matches!(kind, "order_item" | "order_null_posture"))
        {
            for item in &order.items {
                if item.item.r#ref().is(subject) {
                    return entry(vec![
                        ("carrier", str_value(&item.carrier)),
                        ("position", int_value(item.position)),
                        ("direction", str_value(&item.direction)),
                        ("nulls", str_value(NULL_POSTURE)),
                        ("value_port", at(item.port.r#ref())),
                        ("expression", at(&item.expression.project().r#ref)),
                    ]);
                }
            }
        }
        if let Some(order) = body.order.as_ref().filter(|_| kind == "relation_ordering")
            && order.order.r#ref().is(subject)
        {
            return entry(vec![
                ("carrier", str_value(&order.carrier)),
                ("items", int_value(order.items.len() as i64)),
            ]);
        }
        if let Some(limit) = body.limit.as_ref().filter(|_| kind == "static_limit")
            && limit.limit.r#ref().is(subject)
        {
            // A parameter's LIMIT is a `query_parameter` requirement instead.
            return match &limit.value {
                LimitValue::Static(value) => entry(vec![("value", int_value(*value))]),
                LimitValue::Parameter(_) => Vec::new(),
            };
        }
    }
    Vec::new()
}

/// py: `_project/project_sql_emission_results.py:1071`
#[derive(Debug)]
pub struct CompiledResultBoundary {
    pub r#ref: Arc<CompiledIRReference>,
    pub value: Option<i64>,
}
impl PartialEq for CompiledResultBoundary {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledResultBoundary {}
impl std::hash::Hash for CompiledResultBoundary {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_emission_results.py:1077`
#[derive(Debug)]
pub struct CompiledResultPort {
    pub r#ref: Arc<CompiledIRReference>,
    /// The column's projection port or the previous stage's port.
    pub source: PortObject,
    pub ordinal: i64,
}
impl PartialEq for CompiledResultPort {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledResultPort {}
impl std::hash::Hash for CompiledResultPort {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// A compiled result unit's input column (`_emit_compiled` hands carried, value and nested
/// group columns): `(ordinal, export, read, symbol, label, column)`; `read` is None for a value
/// column, which has none (AttributeError where Python reads it).
fn compiled_input(
    column: &crate::_project::project_sql_emission_ast::RowColumn,
) -> _Compiled<(
    i64,
    &PortObject,
    Option<&Arc<StageColumn>>,
    &Arc<SQLSymbol>,
    &str,
    &Arc<StageColumn>,
)> {
    use crate::_project::project_sql_emission_ast::RowColumn as C;
    Ok(match column {
        C::Carry(c) => (
            c.ordinal,
            &c.export,
            Some(&c.read),
            &c.symbol,
            &c.label,
            &c.column,
        ),
        C::Value(c) => (c.ordinal, &c.export, None, &c.symbol, &c.label, &c.column),
        C::ResultGroup(c) => (
            c.ordinal,
            &c.export,
            Some(&c.read),
            &c.symbol,
            &c.label,
            &c.column,
        ),
        _ => return Err(SchemaError::Python("AttributeError")),
    })
}

/// py: `_project/project_sql_emission_results.py:1083`
/// Use the original result carriers after resolved compiled admission; `unit_index` is the unit
/// position, or the let's block count when inline. Returns the body (owned: `_emit_compiled`'s
/// `nested_result` replaces fields before it is shared) and the references of the unit's own
/// boundaries and ports, in creation order; a further writing of the unit shares those of the
/// first, `written`.
pub fn build_compiled_result_body(
    request: &crate::_project::project_sql_emission_contract::CompiledPreparedEmission,
    definition: &Arc<crate::_project::project_sql_emission_scopes::ScopeDefinition>,
    record: &Record,
    unit_index: i64,
    producer: &Arc<crate::_project::project_sql_emission_ast::RowBody>,
    columns: &[crate::_project::project_sql_emission_ast::RowColumn],
    scan_symbol: &Arc<SQLSymbol>,
    symbol: Option<Arc<SQLSymbol>>,
    cte_columns: Vec<Arc<SQLSymbol>>,
    order_reads: &[Arc<StageColumn>],
    limit_read: Option<Arc<SQLParameterRead>>,
    written: &[Arc<CompiledIRReference>],
) -> _Compiled<(RowResultBody, Vec<Arc<CompiledIRReference>>)> {
    use crate::_project::project_sql_emission_rows::{item, items, rec};
    use pietto_project_base::_project::project_compiled_schema::{CompiledError, MAX_RECORDS};
    let fail = |category: &str| Err(SchemaError::Compiled(CompiledError::new(category)));
    let plan = request.plan();
    if record.address.kind != "result" || !matches!(record.get("distinct")?, Value::Bool(_)) {
        return fail("COMPILED_RESULT_KIND");
    }
    let limit_value = record.get("limit")?;
    let limit_int = match limit_value {
        Value::Int(value) => Some(*value),
        _ => None,
    };
    if !limit_value.is_none()
        && !limit_int.is_some_and(|value| {
            pietto_semantic::semantic::relation_limits::valid_resolved_limit(Some(&value.into()))
        })
    {
        return fail("COMPILED_STATIC_LIMIT");
    }
    let r#final = match item(record.get("layout")?, 3)? {
        Value::Bool(value) => *value,
        // shortcut: Python keeps any value as `final`; the verified layout holds a bool.
        _ => return Err(SchemaError::Python("TypeError")),
    };
    let ordering = items(record.get("ordering")?)?;
    if order_reads.len() != ordering.len() {
        return fail("COMPILED_ORDER_INVENTORY");
    }
    let mut boundaries: Vec<Arc<CompiledResultBoundary>> = Vec::new();
    let mut extra: Vec<Arc<CompiledIRReference>> = Vec::new();
    let mut boundary = |kind: &str, position: i64, value: Option<i64>| {
        let reference = written.get(extra.len()).cloned().unwrap_or_else(|| {
            Arc::new(CompiledIRReference {
                // shortcut: `plan.scope` is an untyped placeholder upstream (`py::Object`).
                scope: pietto_project_core::py::Object,
                kind: kind.to_owned(),
                position: record.address.position * MAX_RECORDS as i64 + position,
            })
        });
        extra.push(reference.clone());
        Arc::new(CompiledResultBoundary {
            r#ref: reference,
            value,
        })
    };

    let mut distinct = None;
    if matches!(record.get("distinct")?, Value::Bool(true)) {
        for column in columns {
            // A nested group (D73.05) has no scalar realization; the result unit carries it
            // whole (`nested_result`).
            let refused = match &column.column().realization {
                None => request.family != "postgres",
                Some(realization) => distinct_problem(&request.family, realization).is_some(),
            };
            if refused {
                return fail("COMPILED_DISTINCT_DOMAIN");
            }
        }
        let selected = boundary("result_distinct", 0, None);
        boundaries.push(selected.clone());
        let mut fields = Vec::new();
        for column in columns {
            let (ordinal, export, ..) = compiled_input(column)?;
            fields.push(QuotientField::Compiled(Arc::new(CompiledResultPort {
                r#ref: boundary("result_quotient_field", ordinal, None)
                    .r#ref
                    .clone(),
                source: export.clone(),
                ordinal,
            })));
        }
        distinct = Some(Arc::new(ResultDistinct {
            distinct: OrCompiled::Compiled(selected.clone()),
            boundary: OrCompiled::Compiled(selected),
            fields,
        }));
    }
    let records = &request.verification.completed.root.records;
    let mut order = None;
    if !order_reads.is_empty() {
        let selected = boundary("result_order", 0, None);
        boundaries.push(selected.clone());
        let mut ordered = Vec::new();
        for (position, (read, described)) in order_reads.iter().zip(ordering).enumerate() {
            let position = position as i64;
            let direction = item(described, 1)?;
            let direction = match direction {
                Value::Str(direction) if DIRECTIONS.iter().any(|(d, _)| d == direction) => {
                    direction
                }
                _ => return fail("COMPILED_ORDER_DOMAIN"),
            };
            let realization =
                (read.realization.as_ref()).ok_or(SchemaError::Python("AttributeError"))?;
            if !order_admitted(&request.family, realization) {
                return fail("COMPILED_ORDER_DOMAIN");
            }
            let integer_key = compiled_order_key(described)?;
            if integer_key.is_some() && (realization.tag != "Int" || distinct.is_some() || !r#final)
            {
                return fail("COMPILED_ORDER_DOMAIN");
            }
            let order_item = boundary("result_order_item", position, None);
            let record_port = rec(records, item(described, 0)?)?.get("port")?;
            let expression = boundary("result_order_expression", position, None);
            let order_use = boundary("result_order_use", position, None);
            let port = record_port
                .address()
                .and_then(|address| plan.ports.get(address))
                .ok_or(SchemaError::Python("KeyError"))?;
            ordered.push(Arc::new(ResultOrderItem {
                integer_key,
                position,
                item: OrCompiled::Compiled(order_item),
                expression: OrCompiled::Compiled(expression),
                r#use: Some(OrCompiled::Compiled(order_use)),
                port: PortObject::Compiled(port.clone()),
                read: read.clone(),
                direction: direction.clone(),
                nulls: None,
                carrier: COMPLETED.to_owned(),
            }));
        }
        order = Some(Arc::new(ResultOrder {
            order: OrCompiled::Compiled(selected.clone()),
            boundary: OrCompiled::Compiled(selected),
            carrier: COMPLETED.to_owned(),
            items: ordered,
        }));
    }
    let mut limit = None;
    let limited = match (limit_int, limit_read) {
        (Some(value), None) => Some(LimitValue::Static(value)),
        (None, read) => read.map(LimitValue::Parameter),
        (Some(_), Some(_)) => return fail("COMPILED_STATIC_LIMIT"),
    };
    if let Some(value) = limited {
        let selected = boundary("result_limit", 0, limit_int);
        boundaries.push(selected.clone());
        limit = Some(Arc::new(ResultLimit {
            limit: OrCompiled::Compiled(selected.clone()),
            boundary: OrCompiled::Compiled(selected),
            value,
        }));
    }
    let Some(first) = boundaries.first() else {
        return fail("COMPILED_RESULT_EMPTY_BOUNDARY");
    };
    let scan = Arc::new(RowResultUse {
        body: producer.clone(),
        boundary: OrCompiled::Compiled(first.clone()),
        symbol: scan_symbol.clone(),
    });
    let outputs = items(record.get("outputs")?)?;
    let mut converted = Vec::new();
    for (column, address) in columns.iter().zip(outputs) {
        let (ordinal, export, read, column_symbol, label, column) = compiled_input(column)?;
        let port = rec(records, address)?;
        let read_record = rec(records, port.get("source")?)?;
        if read_record.address.kind != "read" {
            return fail("COMPILED_RESULT_PROJECTION");
        }
        let projection = read_record
            .get("port")?
            .address()
            .and_then(|address| plan.ports.get(address))
            .ok_or(SchemaError::Python("KeyError"))?;
        let mut stages = Vec::new();
        let mut previous = PortObject::Compiled(projection.clone());
        for (index, b) in boundaries.iter().enumerate() {
            let output = if index == boundaries.len() - 1 {
                export.clone()
            } else {
                PortObject::CompiledResult(Arc::new(CompiledResultPort {
                    r#ref: boundary(&format!("result_stage_{index}"), ordinal, None)
                        .r#ref
                        .clone(),
                    source: previous.clone(),
                    ordinal,
                }))
            };
            let quotient = match &distinct {
                Some(distinct) if matches!(&distinct.boundary, OrCompiled::Compiled(d) if Arc::ptr_eq(d, b)) => {
                    Some(
                        usize::try_from(ordinal)
                            .ok()
                            .and_then(|at| distinct.fields.get(at))
                            .ok_or(SchemaError::Python("IndexError"))?
                            .clone(),
                    )
                }
                _ => None,
            };
            stages.push(Arc::new(ResultStage {
                boundary: OrCompiled::Compiled(b.clone()),
                input_port: previous,
                output_port: output.clone(),
                quotient_field: quotient,
            }));
            previous = output;
        }
        converted.push(Arc::new(ResultColumn {
            ordinal,
            export: export.clone(),
            projection_port: PortObject::Compiled(projection.clone()),
            read: read.ok_or(SchemaError::Python("AttributeError"))?.clone(),
            output: export.clone(),
            stages,
            symbol: column_symbol.clone(),
            label: label.to_owned(),
            column: column.clone(),
        }));
    }
    if columns.len() != outputs.len() {
        // zip(strict=True) raises once the shorter side is exhausted.
        return Err(SchemaError::Python("ValueError"));
    }
    let body = RowResultBody {
        definition: definition.clone(),
        boundaries: boundaries.into_iter().map(OrCompiled::Compiled).collect(),
        index: unit_index,
        scan,
        terminals: converted
            .iter()
            .map(|c| PortObject::Column(c.column.clone()))
            .collect(),
        columns: converted.into_iter().map(R::ResultColumn).collect(),
        distinct,
        order,
        limit,
        r#final,
        symbol,
        cte_columns,
        predicate: (),
        aggregation: (),
        window: (),
        ordinal: None,
    };
    Ok((body, extra))
}
