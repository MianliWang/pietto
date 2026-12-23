//! Mirror of `pietto._project.project_execution_nested` (`src/pietto/_project/project_execution_nested.py`, 708 lines; Pietto 191f0eed).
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

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use pietto_ast::ast_nodes::AuthoredJoinKind;
use pietto_emit::_project::project_sql_emission_ast::{
    OrCompiled, Producer, RowBody, RowColumn, Scan, Unit,
};
use pietto_emit::_project::project_sql_emission_contract::{BoundField, BoundSource};
use pietto_emit::_project::project_sql_emission_joins::JoinBody;
use pietto_emit::_project::project_sql_emission_nested::{CollectColumn, CollectRef};
use pietto_emit::_project::project_sql_emission_rows::{PlanRef, StageColumn};
use pietto_emit::_project::project_sql_emission_unnest::UnnestRows;
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_project_base::_project::project_compiled_schema::{Address, Record, Value};
use pietto_project_core::_project::model::ProjectRowFieldNullability;
use pietto_results::_project::project_result_binding::CHILD_KINDS;
use pietto_results::_project::project_result_contract::{PiettoResultContract, ResultField, Shape};
use pietto_results::_project::project_result_output::{
    Column, GeneralOutput, OutputUnit, column_of as stage_column_of, producer_columns,
};
use pyvalue::json::Value as JsonValue;

use crate::_project::project_execution::{
    ExecutionError, ExecutionLimits, ExecutionRequest, results_raised,
};
use crate::_project::project_execution_source::{ConnectionIdentity, identifier};
use crate::_project::project_postgres_source_assurance::SourceQualification;
use crate::py::ArtifactFields;
use pietto_drivers::Value as DriverValue;

/// py: `_project/project_execution_nested.py:15`
pub const _COLLECT_OPERATOR: &[&str] = &["collect", "collect"];

/// py: `_project/project_execution_nested.py:16`
pub const _UNNEST: &str = "unnest";

/// py: `_project/project_execution_nested.py:17`
pub const _PARENT_ROWS: i64 = 64;

/// py: `_project/project_execution_nested.py:18`
pub const _CHILD_ROWS: i64 = 16;

/// py: `_project/project_execution_nested.py:19`
pub const _TEXT_BYTES: i64 = 256;

/// py: `_project/project_execution_nested.py:22`. A bound of a collection, which is not one of the
/// source check's (`POSTGRES_SOURCE_RESOURCE_LIMIT`).
///
/// # Errors
/// Always.
pub fn _resource<T>() -> Result<T, ExecutionError> {
    Err(ExecutionError::new("COLLECTION_RESOURCE_LIMIT"))
}

/// py: `_project/project_execution_nested.py:27`
#[derive(Debug)]
pub struct CollectionReply {
    pub connection: ConnectionIdentity,
    pub sql: String,
    pub arguments: Vec<i64>,
    /// `(index, name, type oid)` per result column.
    pub metadata: Vec<(i64, String, i64)>,
    pub rows: Vec<Vec<DriverValue>>,
    pub status: i64,
}
impl PartialEq for CollectionReply {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CollectionReply {}
impl std::hash::Hash for CollectionReply {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_execution_nested.py:37`
pub struct CollectionGroup {
    pub collect: CollectRef,
    pub producer: Producer,
    pub columns: Vec<Arc<StageColumn>>,
}
impl PartialEq for CollectionGroup {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CollectionGroup {}
impl std::hash::Hash for CollectionGroup {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_execution_nested.py:46`
pub struct CollectionDomain {
    pub output: Arc<GeneralOutput>,
    pub groups: Vec<std::sync::Arc<crate::_project::project_execution_nested::CollectionGroup>>,
    pub parent_sources: Vec<Arc<BoundSource>>,
    pub count_sources: Vec<Arc<BoundSource>>,
    pub child_sources: Vec<Arc<BoundSource>>,
    pub retained: Vec<i64>,
    pub expansions: Vec<Arc<JoinBody>>,
    pub text_fields: Vec<Arc<BoundField>>,
}
impl PartialEq for CollectionDomain {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CollectionDomain {}
impl std::hash::Hash for CollectionDomain {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_execution_nested.py:59`
pub struct CollectionPreflight {
    pub request: Arc<ExecutionRequest>,
    pub output: Arc<GeneralOutput>,
    pub connection: ConnectionIdentity,
    pub qualification: Arc<SourceQualification>,
    pub profile: Vec<DriverValue>,
    pub domain: std::sync::Arc<crate::_project::project_execution_nested::CollectionDomain>,
    pub source_counts: Vec<i64>,
    pub child_counts: Vec<i64>,
    pub parents: i64,
    pub children: i64,
    pub text_bytes: Vec<i64>,
    pub row_bytes: i64,
    pub batch_bytes: i64,
    pub total_bytes: i64,
    pub replies: Vec<std::sync::Arc<crate::_project::project_execution_nested::CollectionReply>>,
}
impl PartialEq for CollectionPreflight {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CollectionPreflight {}
impl std::hash::Hash for CollectionPreflight {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_execution_nested.py:77`
/// The collection operations of one compiled root's complete records.
#[must_use]
pub fn collection_operations<'a>(
    records: impl IntoIterator<Item = (&'a Address, &'a Record)>,
) -> BTreeSet<String> {
    let collect = Value::Tuple(
        _COLLECT_OPERATOR
            .iter()
            .map(|s| Value::Str((*s).to_owned()))
            .collect(),
    );
    let mut found = BTreeSet::new();
    for (address, record) in records {
        if address.kind == _UNNEST {
            found.insert("unnest".to_owned());
        } else if address.kind == "operation"
            // An "operation" record always has the field; a record under a foreign address
            // (Python's ValueError) never passes the schema's own verification.
            && record.get("operator").is_ok_and(|operator| *operator == collect)
        {
            found.insert("collect".to_owned());
        }
    }
    found
}

/// py: `_project/project_execution_nested.py:90`
/// Discover collection operations without assuming a compiled root exists: the plan's Collect and
/// Unnest records, else (on the compiled path) the root's records.
pub fn request_collection_operations(request: &ExecutionRequest) -> BTreeSet<String> {
    let (collects, unnests, records) = match request.artifact.fields() {
        ArtifactFields::Project(a) => {
            // Python's `getattr(prepared, "plan", None)` would raise this ValueError; an emitted
            // artifact's request always has a concrete plan.
            let plan = a
                .request
                .plan()
                .expect("a prepared emission has a concrete plan");
            (!plan.collects.is_empty(), !plan.unnests.is_empty(), None)
        }
        ArtifactFields::Compiled(a) => {
            let plan = a.request.plan();
            (
                !plan.collects.is_empty(),
                !plan.unnests.is_empty(),
                Some(&a.request.verification.completed.root.records),
            )
        }
    };
    let mut found = BTreeSet::new();
    if collects {
        found.insert("collect".to_owned());
    }
    if unnests {
        found.insert("unnest".to_owned());
    }
    if !found.is_empty() {
        return found;
    }
    records.map_or_else(BTreeSet::new, |records| {
        collection_operations(records.iter().map(|(a, r)| (&**a, &**r)))
    })
}

/// py: `_project/project_execution_nested.py:109`
/// A collection runs only on an unguarded, unrefined postgres_rows request; checked before the
/// route's premise, driver or connection.
///
/// # Errors
/// `COLLECTION_RESOURCE_LIMIT` (a compiled root without its policy record),
/// `COLLECTION_ROUTE`.
pub fn admit_collection_route(request: &ExecutionRequest) -> Result<(), ExecutionError> {
    if request_collection_operations(request).is_empty() {
        return Ok(());
    }
    let (guarded, refinement) = match request.artifact.fields() {
        ArtifactFields::Compiled(a) => {
            let records = &a.request.verification.completed.root.records;
            let address = Address {
                kind: "policy".to_owned(),
                position: 0,
            };
            let Some(policy) = records.get(&address) else {
                return _resource();
            };
            // A "policy" record always has both fields (the schema's FIELDS).
            let field = |name| policy.get(name).expect("a policy record field");
            let guarded = match field("guarded") {
                Value::None | Value::Bool(false) | Value::Int(0) => false,
                Value::Str(s) => !s.is_empty(),
                Value::Tuple(t) => !t.is_empty(),
                _ => true,
            };
            (guarded, !matches!(field("refinement"), Value::None))
        }
        ArtifactFields::Project(_) => (false, false),
    };
    if request.route != "postgres_rows" || guarded || refinement {
        return Err(ExecutionError::new("COLLECTION_ROUTE"));
    }
    Ok(())
}

/// py: `_project/project_execution_nested.py:140`
/// Every child of a nested field is in S12's admitted leaf domain.
///
/// # Errors
/// `COLLECTION_LEAF`.
pub fn admit_nested_shape(contract: &PiettoResultContract) -> Result<(), ExecutionError> {
    let leaf = |child: &ResultField| match &child.shape {
        Shape::Scalar(shape) => CHILD_KINDS.contains(&shape.canonical.name.as_str()),
        Shape::Nested(_) => false,
    };
    for field in &contract.shape.fields {
        if let Shape::Nested(shape) = &field.shape
            && !shape.fields.iter().all(|child| leaf(child))
        {
            return Err(ExecutionError::new("COLLECTION_LEAF"));
        }
    }
    Ok(())
}

/// py: `_project/project_execution_nested.py:156`
///
/// # Errors
/// `COLLECTION_RESOURCE_LIMIT` for a SET or VALUES unit.
pub fn _inputs(unit: &Producer) -> Result<Vec<Producer>, ExecutionError> {
    let body = |body: &Arc<RowBody>| Producer::Unit(Unit::Row(body.clone()));
    Ok(match unit {
        Producer::Source(_) | Producer::Unnest(_) => Vec::new(),
        Producer::Unit(Unit::Join(join)) => {
            vec![
                join.inputs.0.producer.clone(),
                join.inputs.1.producer.clone(),
            ]
        }
        Producer::Unit(Unit::Row(row)) => vec![match &row.scan {
            Scan::Source(scan) => Producer::Source(scan.realization.clone()),
            Scan::Named(scan) => Producer::Unit(scan.body.clone()),
            Scan::Stage(scan) => body(&scan.body),
            Scan::Join(scan) => Producer::Unit(Unit::Join(scan.body.clone())),
            Scan::Result(scan) => body(&scan.body),
        }],
        Producer::Unit(Unit::Result(result)) => vec![body(&result.scan.body)],
        Producer::Unit(Unit::Set(_) | Unit::Values(_)) => return _resource(),
    })
}

/// py: `_project/project_execution_nested.py:181`
/// Every source occurrence under `unit`, in input order, repeats kept. (Python's cycle guard has
/// nothing to catch: an immutable `Arc` graph has no cycle.)
///
/// # Errors
/// As `_inputs`.
pub fn _source_occurrences(unit: &Producer) -> Result<Vec<Arc<BoundSource>>, ExecutionError> {
    if let Producer::Source(source) = unit {
        return Ok(vec![source.clone()]);
    }
    let mut found = Vec::new();
    for child in _inputs(unit)? {
        found.extend(_source_occurrences(&child)?);
    }
    Ok(found)
}

/// `type(column) is CollectColumn` columns of a unit (only a row body carries one).
fn collect_columns(unit: &Producer) -> Vec<Arc<CollectColumn>> {
    match unit {
        Producer::Unit(Unit::Row(row)) => (row.columns.iter())
            .filter_map(|column| match column {
                RowColumn::Collect(column) => Some(column.clone()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// `collect.ref` of a plan Collect.
fn collect_ref(collect: &CollectRef) -> PlanRef {
    match collect {
        OrCompiled::Project(c) => c.r#ref.clone().into(),
        OrCompiled::Compiled(c) => c.r#ref.clone().into(),
    }
}

/// `unnest.collect` of an Unnest rows producer.
fn unnest_collect(rows: &UnnestRows) -> PlanRef {
    match &rows.unnest {
        OrCompiled::Project(u) => PlanRef::Project(u.collect.clone()),
        OrCompiled::Compiled(u) => PlanRef::Compiled(u.collect.clone()),
    }
}

/// `join.inputs[1].producer` as Unnest rows, if it is one.
fn expansion_rows(join: &JoinBody) -> Option<&Arc<UnnestRows>> {
    match &join.inputs.1.producer {
        Producer::Unnest(rows) => Some(rows),
        _ => None,
    }
}

fn attribute(name: &str) -> Raised {
    Raised::new("AttributeError", name)
}

/// py: `_project/project_execution_nested.py:202`
/// The collection domain of a request whose plan collects: its groups, the parent, count and
/// child sources, the retained group of each nested output column, the Unnest expansions and the
/// text fields measured by a count query; None without a Collect.
///
/// # Errors
/// `COLLECTION_RESOURCE_LIMIT` (as `Raised`) for any shape outside the admitted domain.
pub fn _domain(request: &ExecutionRequest) -> Result<Option<Arc<CollectionDomain>>, Raised> {
    let (collects, request_sources): (Vec<CollectRef>, &[Arc<BoundSource>]) =
        match request.artifact.fields() {
            ArtifactFields::Project(a) => (
                (a.request
                    .plan()
                    .map_err(|_| Raised::new("ValueError", "plan"))?
                    .collects)
                    .iter()
                    .map(|c| OrCompiled::Project(c.clone()))
                    .collect(),
                &a.request.sources,
            ),
            ArtifactFields::Compiled(a) => (
                (a.request.plan().collects.iter())
                    .map(|c| OrCompiled::Compiled(c.clone()))
                    .collect(),
                &a.request.sources,
            ),
        };
    if collects.is_empty() {
        return Ok(None);
    }
    let output = match &request.output {
        Some(output) if crate::ports::is_artifact(&request.artifact, &output.artifact) => output,
        _ => return Ok(_resource()?),
    };
    let last = match output.units.last() {
        Some(OutputUnit::Unit(unit)) => Producer::Unit(unit.clone()),
        // An SQLSelect has no inputs (`_inputs` refuses it); no output unit is an IndexError.
        Some(OutputUnit::Select(_)) => return Ok(_resource()?),
        None => return Err(Raised::new("IndexError", "tuple index out of range")),
    };
    let mut found: Vec<(PlanRef, Arc<CollectColumn>)> = Vec::new();
    let mut expansions: Vec<Arc<JoinBody>> = Vec::new();
    let mut visited: Vec<Producer> = Vec::new();
    fn visit(
        unit: &Producer,
        found: &mut Vec<(PlanRef, Arc<CollectColumn>)>,
        expansions: &mut Vec<Arc<JoinBody>>,
        visited: &mut Vec<Producer>,
    ) -> Result<(), ExecutionError> {
        if visited.contains(unit) {
            return Ok(());
        }
        for child in _inputs(unit)? {
            visit(&child, found, expansions, visited)?;
        }
        if let Producer::Unit(Unit::Join(join)) = unit
            && expansion_rows(join).is_some()
        {
            expansions.push(join.clone());
        }
        for column in collect_columns(unit) {
            let key = collect_ref(&column.collect);
            match found.iter().find(|(seen, _)| *seen == key) {
                Some((_, previous)) if !Arc::ptr_eq(previous, &column) => return _resource(),
                Some(_) => {}
                None => found.push((key, column.clone())),
            }
            visit(&column.lateral.target.producer, found, expansions, visited)?;
        }
        visited.push(unit.clone());
        Ok(())
    }
    visit(&last, &mut found, &mut expansions, &mut visited)?;
    let column_of = |key: &PlanRef| found.iter().find(|(seen, _)| seen == key).map(|f| &f.1);
    if found.len() != collects.len()
        || collects
            .iter()
            .any(|c| column_of(&collect_ref(c)).is_none())
    {
        return Ok(_resource()?);
    }
    let mut groups = Vec::new();
    for collect in &collects {
        let producer = column_of(&collect_ref(collect))
            .expect("found above")
            .lateral
            .target
            .producer
            .clone();
        let (_, items) = producer_columns(&producer).map_err(results_raised)?;
        let columns = (items.iter())
            .map(|item| stage_column_of(item).cloned())
            .collect::<Result<Vec<_>, _>>()
            .map_err(results_raised)?;
        groups.push(Arc::new(CollectionGroup {
            collect: match collect {
                OrCompiled::Project(c) => OrCompiled::Project(c.clone()),
                OrCompiled::Compiled(c) => OrCompiled::Compiled(c.clone()),
            },
            producer,
            columns,
        }));
    }
    if groups.iter().any(|group| group.columns.is_empty()) {
        return Ok(_resource()?);
    }
    let parents = _source_occurrences(&last)?;
    let mut children = Vec::new();
    for group in &groups {
        children.extend(_source_occurrences(&group.producer)?);
    }
    let mut sources: Vec<Arc<BoundSource>> = Vec::new();
    for source in parents.iter().chain(&children) {
        if !sources.contains(source) {
            sources.push(source.clone());
        }
    }
    if parents.is_empty() || sources.iter().any(|s| !request_sources.contains(s)) {
        return Ok(_resource()?);
    }
    let mut retained = Vec::new();
    let mut scalar_columns = Vec::new();
    for column in &output.columns {
        match column {
            Column::Nested(column) => {
                let Shape::Nested(shape) = &column.field.shape else {
                    return Err(attribute("'ScalarShape' object has no attribute 'collect'"));
                };
                let matches: Vec<usize> = (groups.iter().enumerate())
                    .filter(|(_, group)| group.collect == shape.collect)
                    .map(|(i, _)| i)
                    .collect();
                let [index] = matches[..] else {
                    return Ok(_resource()?);
                };
                retained.push(i64::try_from(index).expect("a group index"));
            }
            Column::Output(column) => {
                scalar_columns.push(
                    stage_column_of(&column.original)
                        .map_err(results_raised)?
                        .clone(),
                );
            }
        }
    }
    // Count query acquisition may be shared; every scalar/carrier occurrence is still charged
    // independently by _measure.
    let mut text_fields: Vec<Arc<BoundField>> = Vec::new();
    for column in scalar_columns
        .iter()
        .chain(groups.iter().flat_map(|group| &group.columns))
    {
        let Some(realization) = column.realization.as_ref() else {
            return Ok(_resource()?);
        };
        if !CHILD_KINDS.contains(&realization.tag.as_str()) {
            return Ok(_resource()?);
        }
        if realization.tag != "Text" {
            continue;
        }
        match &column.field {
            None => {
                let maximum = match realization.domain.get("max_characters") {
                    Some(JsonValue::Int(maximum)) => {
                        maximum.decimal_unlimited().parse::<i64>().ok()
                    }
                    _ => None,
                };
                if !maximum.is_some_and(|m| (0..=_TEXT_BYTES / 4).contains(&m)) {
                    return Ok(_resource()?);
                }
            }
            Some(field) if text_fields.iter().all(|old| !Arc::ptr_eq(old, field)) => {
                let matches = (sources.iter())
                    .filter(|source| source.fields.iter().any(|f| Arc::ptr_eq(f, field)))
                    .count();
                if matches != 1 {
                    return Ok(_resource()?);
                }
                text_fields.push(field.clone());
            }
            Some(_) => {}
        }
    }
    for join in &expansions {
        let collect = unnest_collect(expansion_rows(join).expect("an expansion"));
        let owners = (groups.iter())
            .filter(|group| collect_ref(&group.collect) == collect)
            .count();
        if owners != 1 {
            return Ok(_resource()?);
        }
    }
    Ok(Some(Arc::new(CollectionDomain {
        output: output.clone(),
        groups,
        parent_sources: parents,
        count_sources: sources,
        child_sources: children,
        retained,
        expansions,
        text_fields,
    })))
}

/// py: `_project/project_execution_nested.py:320`
/// The bound queries (SQL, arguments, result type oid) and each count source's row cap.
///
/// # Errors
/// `identifier`'s refusal; `COLLECTION_RESOURCE_LIMIT` for a text field of no single
/// count source.
pub fn _queries(
    domain: &CollectionDomain,
    limits: &ExecutionLimits,
) -> Result<(Vec<(String, Vec<i64>, i64)>, Vec<i64>), ExecutionError> {
    let relation = |source: &BoundSource| -> Result<String, ExecutionError> {
        Ok(identifier(&source.namespace, "postgres")?
            + "."
            + &identifier(&source.name, "postgres")?)
    };
    let within = |sources: &[Arc<BoundSource>], source: &Arc<BoundSource>| {
        sources.iter().any(|s| Arc::ptr_eq(s, source))
    };
    let caps: Vec<i64> = domain
        .count_sources
        .iter()
        .map(|source| {
            let child = if within(&domain.child_sources, source) {
                _CHILD_ROWS
            } else {
                _PARENT_ROWS
            };
            let parent = if within(&domain.parent_sources, source) {
                _PARENT_ROWS.min(limits.max_rows)
            } else {
                _CHILD_ROWS
            };
            child.min(parent) + 1
        })
        .collect();
    let mut queries = vec![(
        "SELECT current_setting('server_encoding')".to_owned(),
        Vec::new(),
        25,
    )];
    for (source, cap) in domain.count_sources.iter().zip(&caps) {
        queries.push((
            "SELECT COUNT(*) FROM (SELECT 1 FROM ".to_owned()
                + &relation(source)?
                + " LIMIT $1) AS \"__pietto_nested_bound\"",
            vec![*cap],
            20,
        ));
    }
    for source_field in &domain.text_fields {
        let matches: Vec<&Arc<BoundSource>> = domain
            .count_sources
            .iter()
            .filter(|s| s.fields.iter().any(|f| Arc::ptr_eq(f, source_field)))
            .collect();
        let [source] = matches[..] else {
            return _resource();
        };
        queries.push((
            "SELECT COALESCE(MAX(LEAST(COALESCE(octet_length(".to_owned()
                + &identifier(&source_field.column, "postgres")?
                + "),0),$1)),0) FROM "
                + &relation(source)?,
            vec![_TEXT_BYTES + 1],
            23,
        ));
    }
    Ok((queries, caps))
}

/// py: `_project/project_execution_nested.py:368`
/// The one scalar of a preflight reply read on `connection` for exactly this statement.
///
/// # Errors
/// `COLLECTION_RESOURCE_LIMIT`.
pub fn _value(
    reply: &CollectionReply,
    connection: &ConnectionIdentity,
    sql: &str,
    arguments: &[i64],
    oid: i64,
) -> Result<DriverValue, ExecutionError> {
    match (&reply.metadata[..], &reply.rows[..]) {
        ([(0, _, type_oid)], [row])
            if reply.connection.same(connection)
                && reply.sql == sql
                && reply.arguments == arguments
                && reply.status == 2
                && *type_oid == oid
                && row.len() == 1 =>
        {
            Ok(row[0].clone())
        }
        _ => _resource(),
    }
}

/// py: `_project/project_execution_nested.py:391`
/// `left + right`, or `limit + 1` once it passes `limit` (all three non-negative).
#[must_use]
pub fn _sat_add(left: i64, right: i64, limit: i64) -> i64 {
    if left > limit || right > limit - left {
        limit + 1
    } else {
        left + right
    }
}

/// py: `_project/project_execution_nested.py:395`
/// `left * right`, or `limit + 1` once it passes `limit` (all three non-negative).
#[must_use]
pub fn _sat_mul(left: i64, right: i64, limit: i64) -> i64 {
    if left == 0 || right == 0 {
        0
    } else if left > limit.div_euclid(right) {
        limit + 1
    } else {
        left * right
    }
}

/// py: `_project/project_execution_nested.py:401`
/// Memoize node bounds while retaining every JOIN input edge. (Python's cycle guard has nothing
/// to catch: an immutable `Arc` graph has no cycle.)
///
/// # Errors
/// `COLLECTION_RESOURCE_LIMIT`.
pub fn _row_upper_bound(
    unit: &Producer,
    counts: &HashMap<Arc<BoundSource>, i64>,
    group_bounds: &HashMap<PlanRef, i64>,
    limit: i64,
) -> Result<i64, ExecutionError> {
    fn visit(
        item: &Producer,
        counts: &HashMap<Arc<BoundSource>, i64>,
        group_bounds: &HashMap<PlanRef, i64>,
        limit: i64,
        cache: &mut Vec<(Producer, i64)>,
    ) -> Result<i64, ExecutionError> {
        if let Some((_, value)) = cache.iter().find(|(seen, _)| seen == item) {
            return Ok(*value);
        }
        let value = match item {
            Producer::Source(source) => match counts.get(source) {
                Some(value) => *value,
                None => return _resource(),
            },
            Producer::Unnest(rows) => {
                let collect = match &rows.unnest {
                    OrCompiled::Project(u) => PlanRef::Project(u.collect.clone()),
                    OrCompiled::Compiled(u) => PlanRef::Compiled(u.collect.clone()),
                };
                match group_bounds.get(&collect) {
                    Some(value) => *value,
                    None => return _resource(),
                }
            }
            Producer::Unit(Unit::Join(join)) => {
                let mut sides = Vec::new();
                for child in _inputs(item)? {
                    sides.push(visit(&child, counts, group_bounds, limit, cache)?);
                }
                let (left, right) = (sides[0], sides[1]);
                match join.kind() {
                    AuthoredJoinKind::Cross | AuthoredJoinKind::Inner => {
                        _sat_mul(left, right, limit)
                    }
                    AuthoredJoinKind::Left => _sat_mul(left, right.max(1), limit),
                    AuthoredJoinKind::Right => _sat_mul(left.max(1), right, limit),
                    AuthoredJoinKind::Full => _sat_add(
                        _sat_add(_sat_mul(left, right, limit), left, limit),
                        right,
                        limit,
                    ),
                    AuthoredJoinKind::Semi | AuthoredJoinKind::Anti => left,
                }
            }
            Producer::Unit(unit) => {
                let parents = _inputs(item)?;
                if parents.len() != 1 {
                    return _resource();
                }
                let mut value = visit(&parents[0], counts, group_bounds, limit, cache)?;
                if let Unit::Row(row) = unit
                    && let Some(aggregation) = &row.aggregation
                {
                    if aggregation.mode == "global" {
                        value = 1;
                    } else if aggregation.mode != "grouped" {
                        return _resource();
                    }
                }
                if let Unit::Result(result) = unit
                    && let Some(limited) = &result.limit
                {
                    // A parameter's LIMIT bounds nothing before its binding.
                    let count = limited.count().unwrap_or(i64::MAX);
                    if count < 0 {
                        return _resource();
                    }
                    value = value.min(count);
                }
                value
            }
        };
        if value < 0 {
            return _resource();
        }
        let value = value.min(limit + 1);
        cache.push((item.clone(), value));
        Ok(value)
    }
    visit(unit, counts, group_bounds, limit, &mut Vec::new())
}

/// py: `_project/project_execution_nested.py:466`
/// Each count source's count (each below its query's cap) and each group's child-row bound.
///
/// # Errors
/// `COLLECTION_RESOURCE_LIMIT`.
pub fn _bounds(
    domain: &CollectionDomain,
    limits: &ExecutionLimits,
    values: &[i64],
) -> Result<(HashMap<Arc<BoundSource>, i64>, Vec<i64>), ExecutionError> {
    let (_, caps) = _queries(domain, limits)?;
    if values.len() != caps.len()
        || values
            .iter()
            .zip(&caps)
            .any(|(n, cap)| !(0 <= *n && n < cap))
    {
        return _resource();
    }
    let counts: HashMap<Arc<BoundSource>, i64> = domain
        .count_sources
        .iter()
        .cloned()
        .zip(values.iter().copied())
        .collect();
    let mut children = Vec::new();
    for group in &domain.groups {
        children.push(_row_upper_bound(
            &group.producer,
            &counts,
            &HashMap::new(),
            _CHILD_ROWS,
        )?);
    }
    if children.iter().any(|n| *n > _CHILD_ROWS) {
        return _resource();
    }
    Ok((counts, children))
}

/// py: `_project/project_execution_nested.py:483`
/// The row, batch and total byte bounds of one measured domain: `children` must be the child
/// bounds `_bounds` derives from `source_counts`, and `text_bytes` one measured width per text
/// field.
///
/// # Errors
/// `COLLECTION_RESOURCE_LIMIT` (as `Raised`) for any bound past the limits.
pub fn _measure(
    domain: &CollectionDomain,
    limits: &ExecutionLimits,
    source_counts: &[i64],
    children: &[i64],
    text_bytes: &[i64],
) -> Result<(i64, i64, i64), Raised> {
    const MILLION: i64 = 1 << 20;
    let (counts, actual_children) = _bounds(domain, limits, source_counts)?;
    if children != actual_children.as_slice()
        || text_bytes.len() != domain.text_fields.len()
        || text_bytes.iter().any(|n| !(0..=_TEXT_BYTES).contains(n))
    {
        return Ok(_resource()?);
    }
    let group_bounds: HashMap<PlanRef, i64> = (domain.groups.iter())
        .map(|group| collect_ref(&group.collect))
        .zip(children.iter().copied())
        .collect();
    let last = match domain.output.units.last() {
        Some(OutputUnit::Unit(unit)) => Producer::Unit(unit.clone()),
        _ => return Ok(_resource()?),
    };
    let rows = _row_upper_bound(&last, &counts, &group_bounds, limits.max_rows)?;
    let mut child_total = 0;
    for index in &domain.retained {
        let count = children[usize::try_from(*index).expect("a group index")];
        child_total = _sat_add(child_total, _sat_mul(rows, count, MILLION), MILLION);
    }
    for join in &domain.expansions {
        let left = _row_upper_bound(
            &join.inputs.0.producer,
            &counts,
            &group_bounds,
            limits.max_rows,
        )?;
        let collect = unnest_collect(expansion_rows(join).expect("an expansion"));
        let bound = *group_bounds
            .get(&collect)
            .ok_or_else(|| Raised::new("KeyError", "an Unnest's Collect"))?;
        child_total = _sat_add(child_total, _sat_mul(left, bound, MILLION), MILLION);
    }
    if rows > limits.max_rows || child_total > MILLION {
        return Ok(_resource()?);
    }
    let width = |column: &StageColumn| -> Result<i64, Raised> {
        let realized = (column.realization.as_ref())
            .ok_or_else(|| attribute("'NoneType' object has no attribute 'tag'"))?;
        let int = |key: &str| match realized.domain.get(key) {
            Some(JsonValue::Int(value)) => value.decimal_unlimited().parse::<i64>().ok(),
            _ => None,
        };
        Ok(match realized.tag.as_str() {
            "Text" => match &column.field {
                None => {
                    4 * int("max_characters")
                        .ok_or_else(|| Raised::new("KeyError", "'max_characters'"))?
                }
                Some(field) => {
                    let matches: Vec<usize> = (domain.text_fields.iter().enumerate())
                        .filter(|(_, f)| Arc::ptr_eq(f, field))
                        .map(|(i, _)| i)
                        .collect();
                    let [index] = matches[..] else {
                        return Ok(_resource()?);
                    };
                    text_bytes[index]
                }
            },
            "Decimal" => {
                let (Some(precision), Some(scale)) = (int("precision"), int("scale")) else {
                    return Ok(_resource()?);
                };
                if !(1..=65).contains(&precision) || !(0..=precision).contains(&scale) {
                    return Ok(_resource()?);
                }
                // Include the leading zero when every declared digit is fractional.
                precision + 1 + i64::from(scale > 0) + i64::from(scale == precision)
            }
            "Int" => 20,
            "Bool" => 5,
            "Float" => 24,
            "Date" => 12,
            "Timestamp" => 28,
            "UUID" => 38,
            tag => return Err(Raised::new("KeyError", &format!("'{tag}'"))),
        })
    };
    let batch_bytes = limits.batch_bytes;
    let escaped = |size: i64| 4.max(_sat_add(_sat_mul(2, size, batch_bytes), 2, batch_bytes));
    let array = |size: i64, count: i64| {
        if count == 0 {
            4
        } else {
            _sat_add(
                5 + count,
                _sat_mul(count, escaped(size), batch_bytes),
                batch_bytes,
            )
        }
    };
    let (mut row, mut nested_index) = (7, 0);
    for column in &domain.output.columns {
        match column {
            Column::Nested(column) => {
                let index = usize::try_from(domain.retained[nested_index]).expect("a group index");
                nested_index += 1;
                let (count, group) = (children[index], &domain.groups[index]);
                let mut present = 4 + i64::try_from(count.to_string().len()).expect("digits");
                for child in &group.columns {
                    present += array(width(child)?, count);
                }
                // An unmatched outer JOIN nulls the count and every array carrier.
                let absent = 8 + 4 * i64::try_from(group.columns.len()).expect("a width");
                let size = if column.field.nullability == ProjectRowFieldNullability::NonNull {
                    present
                } else {
                    present.max(absent)
                };
                row = _sat_add(row, size, batch_bytes);
            }
            Column::Output(column) => {
                let original = stage_column_of(&column.original).map_err(results_raised)?;
                row = _sat_add(
                    row,
                    _sat_add(4, escaped(width(original)?), batch_bytes),
                    batch_bytes,
                );
            }
        }
    }
    let batch = _sat_mul(rows.min(limits.batch_rows), row, batch_bytes);
    let total = _sat_mul(rows, row, limits.max_bytes);
    if row > batch_bytes || batch > batch_bytes || total > limits.max_bytes {
        return Ok(_resource()?);
    }
    Ok((row, batch, total))
}

/// `a is b` on two plan Collects.
fn same_collect(a: &CollectRef, b: &CollectRef) -> bool {
    match (a, b) {
        (OrCompiled::Project(a), OrCompiled::Project(b)) => Arc::ptr_eq(a, b),
        (OrCompiled::Compiled(a), OrCompiled::Compiled(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

/// py: `_project/project_execution_nested.py:605`
/// Whether a receipt's domain is the one the request builds now (identity where Python's `==`
/// on these eq=False objects is identity).
#[must_use]
pub fn _same_domain(actual: &CollectionDomain, expected: &CollectionDomain) -> bool {
    Arc::ptr_eq(&actual.output, &expected.output)
        && actual.parent_sources == expected.parent_sources
        && actual.count_sources == expected.count_sources
        && actual.child_sources == expected.child_sources
        && actual.retained == expected.retained
        && actual.expansions == expected.expansions
        && actual.text_fields == expected.text_fields
        && actual.groups.len() == expected.groups.len()
        && actual.groups.iter().zip(&expected.groups).all(|(a, b)| {
            same_collect(&a.collect, &b.collect)
                && a.producer == b.producer
                && a.columns == b.columns
        })
}

/// A preflight count as an int (`type(value) is int`).
fn count(value: &DriverValue) -> Option<i64> {
    match value {
        DriverValue::Int(n) => n.decimal_unlimited().parse().ok(),
        _ => None,
    }
}

fn utf8(value: &DriverValue) -> bool {
    matches!(value, DriverValue::Str(s) if *s == "UTF8")
}

/// py: `_project/project_execution_nested.py:625`
/// Bound a collection request's parent, child and text sizes with one scalar read per query
/// (`read` is the owner's `_collection_preflight_read`); None for a request without a Collect.
///
/// # Errors
/// `_domain`'s, `COLLECTION_RESOURCE_LIMIT`, `_queries`', `read`'s,
/// `POSTGRES_SOURCE_ENCODING`, `_bounds`', `_measure`'s, `IndexError`/`KeyError` as Python's
/// subscripts.
pub fn run_collection_preflight<E: From<ExecutionError> + From<Raised>>(
    request: &Arc<ExecutionRequest>,
    mut read: impl FnMut(&str, &[i64]) -> Result<Arc<CollectionReply>, E>,
    connection: Option<&ConnectionIdentity>,
    qualification: Option<&Arc<SourceQualification>>,
    profile: Option<&[DriverValue]>,
) -> Result<Option<Arc<CollectionPreflight>>, E> {
    let Some(domain) = _domain(request)? else {
        return Ok(None);
    };
    let (Some(connection), Some(qualification), Some(profile)) =
        (connection, qualification, profile)
    else {
        return Ok(_resource()?);
    };
    let (queries, caps) = _queries(&domain, &request.limits)?;
    let (mut replies, mut counts) = (Vec::new(), Vec::new());
    for (index, (sql, arguments, oid)) in queries.iter().enumerate() {
        let reply = read(sql, arguments)?;
        let value = _value(&reply, connection, sql, arguments, *oid)?;
        if index == 0 {
            if !utf8(&value) {
                return Err(ExecutionError::new("POSTGRES_SOURCE_ENCODING").into());
            }
        } else {
            let bound = caps.get(index - 1).map_or(_TEXT_BYTES + 1, |cap| *cap);
            match count(&value) {
                Some(n) if 0 <= n && n < bound => counts.push(n),
                _ => return Ok(_resource()?),
            }
        }
        replies.push(reply);
    }
    let (source_counts, text_bytes) = counts.split_at(caps.len());
    let (bounds, children) = _bounds(&domain, &request.limits, source_counts)?;
    let (row, batch, total) = _measure(
        &domain,
        &request.limits,
        source_counts,
        &children,
        text_bytes,
    )?;
    let index_error = || Raised::new("IndexError", "tuple index out of range");
    let parent = domain.parent_sources.first().ok_or_else(index_error)?;
    let parents = *(bounds.get(parent)).ok_or_else(|| Raised::new("KeyError", "BoundSource"))?;
    let first = *children.first().ok_or_else(index_error)?;
    Ok(Some(Arc::new(CollectionPreflight {
        request: request.clone(),
        output: domain.output.clone(),
        connection: connection.clone(),
        qualification: qualification.clone(),
        profile: profile.to_vec(),
        source_counts: source_counts.to_vec(),
        child_counts: children,
        parents,
        children: first,
        text_bytes: text_bytes.to_vec(),
        row_bytes: row,
        batch_bytes: batch,
        total_bytes: total,
        replies,
        domain,
    })))
}

/// py: `_project/project_execution_nested.py:671`
/// Recheck a preflight receipt against the request's domain now, on the same connection,
/// qualification and profile.
///
/// # Errors
/// `_domain`'s, `COLLECTION_RESOURCE_LIMIT`, `_queries`', `_bounds`', `_measure`'s.
pub fn verify_collection_preflight(
    request: &Arc<ExecutionRequest>,
    receipt: Option<&CollectionPreflight>,
    connection: Option<&ConnectionIdentity>,
    qualification: Option<&Arc<SourceQualification>>,
    profile: Option<&[DriverValue]>,
) -> Result<(), Raised> {
    let Some(receipt) = receipt else {
        return Ok(());
    };
    let domain = _domain(request)?;
    let same = domain.as_ref().is_some_and(|domain| {
        Arc::ptr_eq(&receipt.request, request)
            && Arc::ptr_eq(&receipt.output, &domain.output)
            && connection.is_some_and(|c| receipt.connection.same(c))
            && qualification.is_some_and(|q| Arc::ptr_eq(&receipt.qualification, q))
            && profile.is_some_and(|p| receipt.profile == p)
            && _same_domain(&receipt.domain, domain)
    });
    let (Some(domain), Some(connection), true) = (domain, connection, same) else {
        return Ok(_resource()?);
    };
    let (queries, caps) = _queries(&domain, &request.limits)?;
    if receipt.replies.len() != queries.len() {
        return Ok(_resource()?);
    }
    let mut values = Vec::new();
    for (reply, (sql, arguments, oid)) in receipt.replies.iter().zip(&queries) {
        values.push(_value(reply, connection, sql, arguments, *oid)?);
    }
    let Some(counts) = values[1..].iter().map(count).collect::<Option<Vec<i64>>>() else {
        return Ok(_resource()?);
    };
    let (source_counts, text_bytes) = counts.split_at(caps.len().min(counts.len()));
    let (bounds, children) = _bounds(&domain, &request.limits, source_counts)?;
    let parent = domain.parent_sources.first();
    if !utf8(&values[0])
        || receipt.source_counts != source_counts
        || receipt.child_counts != children
        || receipt.text_bytes != text_bytes
        || parent.and_then(|p| bounds.get(p)) != Some(&receipt.parents)
        || children.first() != Some(&receipt.children)
        || _measure(
            &domain,
            &request.limits,
            source_counts,
            &children,
            text_bytes,
        )? != (receipt.row_bytes, receipt.batch_bytes, receipt.total_bytes)
    {
        return Ok(_resource()?);
    }
    Ok(())
}
