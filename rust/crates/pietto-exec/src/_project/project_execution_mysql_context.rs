//! Mirror of `pietto._project.project_execution_mysql_context` (`src/pietto/_project/project_execution_mysql_context.py`, 584 lines; Pietto 191f0eed).
//!
//! Current MySQL query-role metadata and native transaction-epoch admission. The owner is passed
//! (`&MySQLExecution`); an object that keeps it (a qualification, an admission, a guard context)
//! names it by `MySQLExecution::id`, and the identities Python re-checks are compared by `Arc`.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use pietto_drivers::Value as Native;
use pietto_drivers::mysql::conn::{Connection, Row};
use pietto_emit::_project::project_sql_emission_ast::{
    Producer, Unit, ValueRoot, inline_body, inline_values, row_value_roots,
};
use pietto_emit::_project::project_sql_emission_rendering::MYSQL_HINT;
use pietto_emit::_project::project_sql_emission_rows::{
    MYSQL_PACKET_CHARACTERS, RowOriginal, RowValue, value_nodes,
};
use pietto_emit::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery as Q;
use pietto_ir::ir::model::{SymbolId, SymbolNamespace};
use pietto_plan::_project::project_sql_emission_parameters::{OriginalRef, PyValue};
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_results::_project::project_result_output::source_read_columns;
use pyvalue::json::Value as JsonValue;

use crate::_project::project_execution::{
    ExecutionError, mysql_values_only, request_state, verify_deployment,
};
use crate::_project::project_execution_binding_verification::{State, atoms_eq};
use crate::_project::project_execution_mysql::MySQLExecution;
use crate::_project::project_execution_mysql_native::{
    Channel, MySQLError, exec, native_meta, read_control, text,
};
use crate::_project::project_execution_postgres::{catalog_value, int};
use crate::_project::project_execution_reader::NativeMeta;
use crate::_project::project_execution_source::ConnectionIdentity;
use crate::_project::project_execution_source::{
    _observation_state, Admission, LiveConnection, ObservedSource, RequirementState,
    RetainedSourceRequirement, SourceAdmissions, TokenType, identifier, requirement_state,
    requires_temporal_uuid_catalog, verify_requirement, verify_source_observations,
    verify_temporal_uuid_catalog,
};
use crate::_project::project_guard_context::{
    GuardContextFace, GuardContextFaceMethods, GuardOwner, guard_source_schema_sql,
    verify_guard_source_columns,
};
use crate::_project::project_guard_program::GuardProgram;
use crate::_project::project_mysql_view_source::{ViewLimits, recognize_view};
use crate::_project::project_mysql_view_source_verification::{
    Edge, Key, SecurityPath, SourceObject, security_paths, verify_closure, verify_view,
    verify_view_columns,
};
use crate::py::ArtifactFields;

/// py: `_project/project_execution_mysql_context.py:27`
pub const EPOCH_SQL: &str = "SELECT t.THREAD_ID,e.EVENT_ID,e.STATE,e.ACCESS_MODE,e.ISOLATION_LEVEL,e.AUTOCOMMIT,@@server_uuid,CURRENT_USER(),CURRENT_ROLE(),DATABASE() FROM performance_schema.threads t JOIN performance_schema.events_transactions_current e USING(THREAD_ID) WHERE t.PROCESSLIST_ID=%s AND t.PROCESSLIST_USER=%s";

/// py: `_project/project_execution_mysql_context.py:32`, and a setting that Pietto's MySQL SQL
/// takes at its default and cannot pin for a reader with SELECT alone: internal temporary tables in
/// `TempTable` (with `MEMORY`, MySQL 8.4.12 loses rows of a FULL JOIN over a relation that it
/// stores). The optimizer switches need no check, as each statement pins those it needs.
pub const CONTEXT_SQL: &str = "SELECT VERSION(),CURRENT_USER(),CURRENT_ROLE(),CONNECTION_ID(),DATABASE(),@@transaction_isolation,@@character_set_client,@@character_set_connection,@@character_set_results,@@collation_connection,@@sql_mode,@@time_zone,@@lower_case_table_names,@@cte_max_recursion_depth,@@server_uuid,@@max_allowed_packet,@@internal_tmp_mem_storage_engine";

/// py: `_project/project_execution_mysql_context.py:39`
pub const SQL_MODE: &str = "ONLY_FULL_GROUP_BY,STRICT_ALL_TABLES,NO_ENGINE_SUBSTITUTION";

/// `v == "text"` of a driver cell.
fn is(value: &Native, expected: &str) -> bool {
    matches!(value, Native::Str(s) if *s == expected)
}

/// `type(v) is int` of a driver cell, as an i64.
fn whole(value: &Native) -> Option<i64> {
    match value {
        Native::Int(n) => int(n),
        _ => None,
    }
}

/// A driver row as Python values (the catalog's cells are None, int or str).
fn values(row: &[Native]) -> Vec<PyValue> {
    row.iter().map(catalog_value).collect()
}

/// `str` of a driver cell (None for another type).
fn string(value: &Native) -> Option<String> {
    match value {
        Native::Str(s) => s.as_str().map(str::to_owned),
        _ => None,
    }
}

/// `owner.request.artifact.request.release`.
fn release(owner: &MySQLExecution) -> &str {
    match owner.request.artifact.fields() {
        ArtifactFields::Project(a) => &a.request.release,
        ArtifactFields::Compiled(a) => &a.request.release,
    }
}

/// The isolation strength's name in the epoch (`REPEATABLE READ`) or context
/// (`REPEATABLE-READ`) spelling.
fn strength(owner: &MySQLExecution, separator: &str) -> String {
    if owner.request.isolation == "stable" {
        format!("REPEATABLE{separator}READ")
    } else {
        "SERIALIZABLE".to_owned()
    }
}

/// One control read on the owner's data connection.
pub(crate) fn data_read(
    owner: &MySQLExecution,
    sql: &str,
    arguments: &[Native],
) -> Result<(Vec<pietto_drivers::mysql::conversion::Field>, Vec<Row>), MySQLError> {
    owner.data(|c| read_control(owner, c, Channel::Data, sql, arguments, false, false))?
}

/// py: `_project/project_execution_mysql_context.py:42`
/// `control` is the connection the caller holds: the control connection under the gate, or the
/// data connection (`native_epoch(owner)`).
///
/// # Errors
/// `read_control`'s, `MYSQL_TRANSACTION_OBSERVATION_REQUIRED`.
pub fn native_epoch(
    owner: &MySQLExecution,
    connection: &mut Connection,
    channel: Channel,
) -> Result<Vec<Native>, MySQLError> {
    let a = owner.access();
    let id = owner
        .session_id
        .map_or(Native::None, |id| Native::Int(id.into()));
    let (_, rows) = read_control(
        owner,
        connection,
        channel,
        EPOCH_SQL,
        &[id, text(&a.user)],
        false,
        false,
    )?;
    let strength = strength(owner, " ");
    let context = owner.context.as_deref().unwrap_or_default();
    let valid = rows.len() == 1 && rows[0].len() == 10 && {
        let row = &rows[0];
        row[..2].iter().all(|v| whole(v).is_some_and(|n| n > 0))
            && is(&row[2], "ACTIVE")
            && is(&row[3], "READ ONLY")
            && is(&row[4], &strength)
            && is(&row[5], "NO")
            && context.get(14) == Some(&row[6])
            && is(&row[7], &a.account)
            && is(&row[8], &a.roles)
            && is(&row[9], &a.database)
    };
    if !valid {
        return Err(exec("MYSQL_TRANSACTION_OBSERVATION_REQUIRED"));
    }
    Ok(rows.into_iter().next().unwrap_or_default())
}

/// py: `_project/project_execution_mysql_context.py:70`
///
/// # Errors
/// `read_control`'s, `MYSQL_SERVER_VERSION`, `MYSQL_SESSION_ACCOUNT`, `MYSQL_NATIVE_CONTEXT`,
/// `MYSQL_PACKET_CAPACITY_CHANGED`.
pub fn native_context(owner: &MySQLExecution) -> Result<Vec<Native>, MySQLError> {
    let (_, rows) = data_read(owner, CONTEXT_SQL, &[])?;
    let a = owner.access();
    let strength = strength(owner, "-");
    if let [row] = &rows[..]
        && let [version, account, roles, ..] = &row[..]
    {
        if !is(version, release(owner)) {
            return Err(exec("MYSQL_SERVER_VERSION"));
        }
        if !(is(account, &a.account) && is(roles, &a.roles)) {
            return Err(exec("MYSQL_SESSION_ACCOUNT"));
        }
    }
    let head = rows.len() == 1 && rows[0].len() == 17 && {
        let row = &rows[0];
        owner.session_id.is_some()
            && whole(&row[3]) == owner.session_id
            && is(&row[4], &a.database)
            && is(&row[5], &strength)
            && is(&row[6], "utf8mb4")
            && is(&row[7], "utf8mb4")
            && is(&row[8], "utf8mb4")
            && is(&row[9], "utf8mb4_0900_bin")
    };
    let valid = head && {
        let row = &rows[0];
        let Some(mode) = string(&row[10]) else {
            return Err(Raised::new("AttributeError", "object has no attribute 'split'").into());
        };
        let mode: HashSet<&str> = mode.split(',').collect();
        mode == SQL_MODE.split(',').collect::<HashSet<_>>()
            && is(&row[11], "+00:00")
            && whole(&row[12]) == Some(0)
            && whole(&row[13]).is_some_and(|n| n >= 0)
            && string(&row[14]).is_some_and(|s| !s.is_empty())
            && whole(&row[15]).is_some_and(|n| n > 0)
            && is(&row[16], "TempTable")
    };
    if !valid {
        return Err(exec("MYSQL_NATIVE_CONTEXT"));
    }
    let mut row = rows.into_iter().next().unwrap_or_default();
    let capacity = whole(&row[15]);
    let previous = owner._mysql_packet_capacity.get();
    if previous.is_some() && capacity != previous {
        return Err(exec("MYSQL_PACKET_CAPACITY_CHANGED"));
    }
    owner._mysql_packet_capacity.set(capacity);
    row.truncate(15);
    Ok(row)
}

/// One growing Text operation: its original's reference and the bytes it may need.
pub type PacketRequirement = (OriginalRef, i64);

fn same_ref(left: &OriginalRef, right: &OriginalRef) -> bool {
    match (left, right) {
        (OriginalRef::Project(a), OriginalRef::Project(b)) => Arc::ptr_eq(a, b),
        (OriginalRef::Compiled(a), OriginalRef::Compiled(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

/// py: `_project/project_execution_mysql_context.py:110`
#[must_use]
pub fn _same_packet_requirements(left: &[PacketRequirement], right: &[PacketRequirement]) -> bool {
    left.len() == right.len()
        && (left.iter().zip(right)).all(|(a, e)| same_ref(&a.0, &e.0) && a.1 == e.1)
}

/// `getattr(original, "callee_symbol", None)`.
fn callee_symbol(original: &RowOriginal) -> Option<&SymbolId> {
    use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression as E;
    match original {
        RowOriginal::Project(E::ProjectSQLScalarCall(c)) => Some(&c.callee_symbol),
        RowOriginal::Project(E::ProjectSQLAggregateArgumentCall(c)) => Some(&c.callee_symbol),
        RowOriginal::Identity(identity) => identity.callee_symbol.as_deref(),
        _ => None,
    }
}

/// An inline let's operations follow the read that renders it.
fn nodes(values: Vec<RowValue>, out: &mut Vec<RowValue>) {
    for value in values {
        for node in value_nodes(&value) {
            let inline = match &node {
                RowValue::SQLBlockRead(read) => match &read.target.producer {
                    Producer::Unit(unit) if inline_body(unit) => Some(inline_values(unit)),
                    _ => None,
                },
                _ => None,
            };
            out.push(node);
            if let Some(inline) = inline {
                nodes(inline, out);
            }
        }
    }
}

/// py: `_project/project_execution_mysql_context.py:127`
/// Derive every growing Text operation from the verified rendered AST.
///
/// # Errors
/// `AttributeError` for a single-select AST, `MYSQL_TEXT_PACKET_IDENTITY`,
/// `MYSQL_TEXT_PACKET_BOUND`.
pub fn mysql_text_packet_requirements(
    owner: &MySQLExecution,
) -> Result<Vec<PacketRequirement>, MySQLError> {
    let units: &[Unit] = match owner.request.artifact.fields() {
        ArtifactFields::Compiled(base) => &base.ast.units,
        ArtifactFields::Project(base) => match &base.ast {
            Q::SQLRowQuery(q) => &q.bodies,
            Q::SQLJoinQuery(q) => &q.units,
            Q::CompiledSQLQuery(q) => &q.units,
            Q::SQLSelect(_) => {
                return Err(Raised::new(
                    "AttributeError",
                    "'SQLSelect' object has no attribute 'bodies'",
                )
                .into());
            }
        },
    };
    let mut requirements = Vec::new();
    for root in row_value_roots(units) {
        let ValueRoot::Value(root) = root else {
            continue;
        };
        let mut all = Vec::new();
        nodes(vec![root], &mut all);
        for node in all {
            let RowValue::SQLOperation(node) = node else {
                continue;
            };
            if node.kind != "scalar_call" {
                continue;
            }
            let symbol = callee_symbol(&node.original);
            if !symbol.is_some_and(|s| s.namespace == SymbolNamespace::Callable) {
                return Err(exec("MYSQL_TEXT_PACKET_IDENTITY"));
            }
            if !symbol
                .is_some_and(|s| ["lower", "upper", "replace", "concat"].contains(&s.name.as_str()))
            {
                continue;
            }
            let maximum = match node.realization.domain.get("max_characters") {
                Some(JsonValue::Int(maximum)) => maximum.decimal_unlimited().parse::<i64>().ok(),
                _ => None,
            };
            let Some(maximum) = maximum.filter(|m| {
                node.realization.tag == "Text"
                    && (0..=MYSQL_PACKET_CHARACTERS).contains(&i128::from(*m))
            }) else {
                return Err(exec("MYSQL_TEXT_PACKET_BOUND"));
            };
            requirements.push((node.original.original_ref(), maximum * 4));
        }
    }
    Ok(requirements)
}

/// py: `_project/project_execution_mysql_context.py:182`
/// Bind the live packet ceiling to the complete verified expression closure.
///
/// # Errors
/// `MYSQL_TEXT_PACKET_CONTEXT`, `mysql_text_packet_requirements`', `MYSQL_TEXT_PACKET_IDENTITY`,
/// `MYSQL_TEXT_PACKET_CAPACITY`.
pub fn verify_mysql_text_packet_capacity(owner: &MySQLExecution) -> Result<(), MySQLError> {
    let Some(capacity) = owner._mysql_packet_capacity.get().filter(|c| *c > 0) else {
        return Err(exec("MYSQL_TEXT_PACKET_CONTEXT"));
    };
    let requirements = mysql_text_packet_requirements(owner)?;
    {
        let mut previous = owner._mysql_text_packet_requirements.borrow_mut();
        match &*previous {
            None => *previous = Some(requirements.clone()),
            Some(previous) if !_same_packet_requirements(previous, &requirements) => {
                return Err(exec("MYSQL_TEXT_PACKET_IDENTITY"));
            }
            Some(_) => {}
        }
    }
    if requirements
        .iter()
        .any(|(_, required)| *required > capacity)
    {
        return Err(exec("MYSQL_TEXT_PACKET_CAPACITY"));
    }
    Ok(())
}

/// py: `_project/project_execution_mysql_context.py:198`
/// Fresh owned structural authority, conditional on an external commitment. Its `state` (the
/// objects' tuples, edges, security) is immutable here, so Python's state check holds.
pub struct MySQLSourceQualification {
    /// The owner (`MySQLExecution::id`).
    pub owner: u64,
    pub request: Arc<crate::_project::project_execution::ExecutionRequest>,
    pub connection: ConnectionIdentity,
    pub context: Vec<Native>,
    pub epoch: Vec<Native>,
    pub objects: Arc<Vec<Arc<SourceObject>>>,
    pub edges: Vec<Edge>,
    pub security: Vec<SecurityPath>,
    pub definition_stability: String,
    pub native_lifetime_protection: String,
    pub premise_compliance: String,
}
impl PartialEq for MySQLSourceQualification {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for MySQLSourceQualification {}
impl std::hash::Hash for MySQLSourceQualification {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl MySQLSourceQualification {
    /// py: line 214
    ///
    /// # Errors
    /// The owner's `_checkpoint`'s, `MYSQL_SOURCE_QUALIFICATION_IDENTITY`.
    pub fn verify(&self, owner: &MySQLExecution) -> Result<(), Raised> {
        let open = {
            let s = owner.shared.state();
            !s.closed && !s.discarded && s.transaction == "OPEN"
        };
        let captured: State = request_state(&owner.request);
        if !open
            || (self.objects.is_empty()
                && !(self.edges.is_empty()
                    && self.security.is_empty()
                    && mysql_values_only(&owner.request)))
            || self.owner != owner.id()
            || !(owner._qualification.as_ref()).is_some_and(|q| std::ptr::eq(&**q, self))
            || !Arc::ptr_eq(&self.request, &owner.request)
            || captured != owner._captured
            || !owner.identity().is_some_and(|i| i.same(&self.connection))
            || owner.context.as_ref() != Some(&self.context)
            || owner._epoch.as_ref() != Some(&self.epoch)
            || !Arc::ptr_eq(&self.objects, &owner._sources)
            || self.definition_stability != "EXPLICIT_MANAGED_DEPLOYMENT_PREMISE"
            || self.native_lifetime_protection != "NOT_DEMONSTRATED"
            || self.premise_compliance != "NOT_INDEPENDENTLY_VERIFIED"
        {
            return Err(owner._ended("MYSQL_SOURCE_QUALIFICATION_IDENTITY"));
        }
        Ok(())
    }
}

/// The acquisition state of `qualify_sources`.
struct Acquisition<'a> {
    owner: &'a MySQLExecution,
    schemas: &'a [String],
    limits: ViewLimits,
    context: Vec<PyValue>,
    records: Vec<Option<Arc<SourceObject>>>,
    active: HashSet<Key>,
    visited: HashSet<Key>,
    total_bytes: i64,
}

impl Acquisition<'_> {
    fn acquire(&mut self, key: &Key, depth: i64) -> Result<(), MySQLError> {
        let owner = self.owner;
        owner._checkpoint()?;
        if !self.schemas.contains(&key.0) {
            return Err(exec("MYSQL_DEPLOYMENT_PREMISE_SCOPE"));
        }
        if self.active.contains(key) || depth > self.limits.depth {
            return Err(exec("MYSQL_VIEW_DEPENDENCY_CYCLE"));
        }
        if self.visited.contains(key) {
            return Ok(());
        }
        if self.records.len() as i64 >= self.limits.objects {
            return Err(exec("MYSQL_VIEW_OBJECT_LIMIT"));
        }
        self.active.insert(key.clone());
        let position = self.records.len();
        self.records.push(None);
        let relation = identifier(&key.0, "mysql")? + "." + &identifier(&key.1, "mysql")?;
        let names = [text(&key.0), text(&key.1)];
        let (_, kind) = data_read(
            owner,
            "SELECT TABLE_TYPE,ENGINE FROM information_schema.TABLES WHERE TABLE_SCHEMA=%s AND TABLE_NAME=%s",
            &names,
        )?;
        let view = kind.len() == 1 && is(&kind[0][0], "VIEW");
        if kind.len() != 1 || !(view || is(&kind[0][0], "BASE TABLE")) {
            return Err(exec("MYSQL_SOURCE_METADATA_REQUIRED"));
        }
        let show = "SHOW CREATE ".to_owned() + if view { "VIEW " } else { "TABLE " } + &relation;
        let (_, definition) = data_read(owner, &show, &[])?;
        let native = (definition.len() == 1 && is(&definition[0][0], &key.1))
            .then(|| definition[0].get(1).and_then(string))
            .flatten();
        let Some(native) = native else {
            return Err(exec("MYSQL_SOURCE_DEFINITION_REQUIRED"));
        };
        self.total_bytes += native.len() as i64;
        if self.total_bytes > self.limits.bytes {
            return Err(exec("MYSQL_VIEW_DEFINITION_SIZE"));
        }
        let mut recognized = None;
        if view {
            if definition[0].len() != 4 {
                return Err(exec("MYSQL_SOURCE_DEFINITION_REQUIRED"));
            }
            let (Some(charset), Some(collation)) =
                (string(&definition[0][2]), string(&definition[0][3]))
            else {
                return Err(Raised::new("TypeError", "expected string").into());
            };
            let parsed = Arc::new(recognize_view(
                key,
                &native,
                &charset,
                &collation,
                &self.limits,
            )?);
            for (_, schema, name) in verify_view(&parsed, &self.limits)? {
                self.acquire(&(schema, name), depth + 1)?;
            }
            recognized = Some(parsed);
        } else if !is(&kind[0][1], "InnoDB") {
            return Err(exec("MYSQL_SOURCE_ENGINE"));
        } else if !native
            .starts_with(&("CREATE TABLE ".to_owned() + &identifier(&key.1, "mysql")? + " ("))
        {
            // SHOW CREATE resolves session shadows; Information Schema alone describes the
            // persistent object and cannot exclude a temporary one.
            return Err(exec("MYSQL_SOURCE_PERSISTENT_IDENTITY"));
        }
        // Calls in every nested view have been rejected before type resolution.
        let (_, columns) = data_read(
            owner,
            "SELECT COLUMN_NAME,EXTRA,GENERATION_EXPRESSION FROM information_schema.COLUMNS WHERE TABLE_SCHEMA=%s AND TABLE_NAME=%s ORDER BY ORDINAL_POSITION",
            &names,
        )?;
        self.records[position] = Some(Arc::new(SourceObject {
            key: key.clone(),
            kind: string(&kind[0][0]).unwrap_or_default(),
            engine: string(&kind[0][1]),
            columns: columns.iter().map(|c| values(c)).collect(),
            view: recognized,
            context: self.context.clone(),
            native_definition: native,
        }));
        self.active.remove(key);
        self.visited.insert(key.clone());
        Ok(())
    }
}

/// `zip(a, b, strict=True)`'s refusal.
fn zip_strict(left: usize, right: usize, argument: usize) -> Result<(), MySQLError> {
    if left == right {
        return Ok(());
    }
    let side = if right < left { "shorter" } else { "longer" };
    Err(Raised::value_error(&format!(
        "zip() argument {argument} is {side} than argument{}",
        if argument == 2 { " 1" } else { "s 1-2" }
    ))
    .into())
}

/// The qualified source objects and each artifact source's schema metadata.
pub type Qualified = (Arc<Vec<Arc<SourceObject>>>, Vec<Vec<NativeMeta>>);

/// py: `_project/project_execution_mysql_context.py:243`
/// Acquire effect-free definitions first, then independently check all reads. The operator's
/// definition/security commitment precedes ALL acquisition. Catalog visibility is required for
/// each structurally discovered object; an empty usage catalog cannot provide missing edges. No
/// EXPLAIN is used.
///
/// # Errors
/// The owner's checkpoint and refresh, `verify_deployment`'s,
/// `MYSQL_SOURCE_QUALIFICATION_OWNER`, `MYSQL_NATIVE_CONTEXT`, the acquisition's, the view
/// verification's, the qualification's, the schema checks', the driver's.
pub fn qualify_sources(owner: &mut MySQLExecution) -> Result<Qualified, MySQLError> {
    owner._checkpoint()?;
    verify_deployment(&owner.request, true)?;
    if owner._qualification.is_some() {
        return Err(exec("MYSQL_SOURCE_QUALIFICATION_OWNER"));
    }
    owner._refresh()?;
    let request = owner.request.clone();
    let Some(premise) = request.mysql_deployment.clone() else {
        return Err(exec("MYSQL_DEPLOYMENT_PREMISE_REQUIRED"));
    };
    let sources = request.artifact.fields().sources().to_vec();
    let mut roots: Vec<Key> = (sources.iter())
        .map(|s| (s.namespace.clone(), s.name.clone()))
        .collect();
    let requirements: Vec<Arc<RetainedSourceRequirement>> = match &owner.refined_request {
        Some(refined) => refined.refinement.sources.clone(),
        None => request.source_requirement.iter().cloned().collect(),
    };
    roots.extend(
        (requirements.iter()).map(|r| (r.registry_namespace.clone(), r.registry_name.clone())),
    );
    let (_, quoted) = data_read(owner, "SELECT @@sql_quote_show_create", &[])?;
    if !(quoted.len() == 1 && quoted[0].len() == 1 && whole(&quoted[0][0]) == Some(1)) {
        return Err(exec("MYSQL_NATIVE_CONTEXT"));
    }
    let context: Vec<PyValue> = values(owner.context.as_deref().unwrap_or_default());
    let mut acquisition = Acquisition {
        owner,
        schemas: &premise.schemas,
        limits: ViewLimits::default(),
        context: context.clone(),
        records: Vec::new(),
        active: HashSet::new(),
        visited: HashSet::new(),
        total_bytes: 0,
    };
    for root in &roots {
        acquisition.acquire(root, 0)?;
    }
    let limits = ViewLimits::default();
    let objects: Vec<Arc<SourceObject>> = acquisition.records.into_iter().flatten().collect();
    // No physical graph exists for a closed VALUES query. Keep the
    // ordinary closure verifier strict for every real or retained root.
    let edges = if roots.is_empty() && objects.is_empty() && mysql_values_only(&request) {
        Vec::new()
    } else {
        verify_closure(&roots, &objects, &context, &limits)?
    };
    for view in objects.iter().filter_map(|object| object.view.as_deref()) {
        verify_view_columns(view)?;
    }
    let a = owner.access().clone();
    let security = security_paths(&roots, &objects, &a.account, &a.roles, &limits)?;
    owner._refresh()?;
    // This fresh object is never reconstructed from a caller/data-only receipt.
    let objects = Arc::new(objects);
    owner._sources = objects.clone();
    let Some(identity) = owner.identity() else {
        return Err(exec("MYSQL_SOURCE_QUALIFICATION_IDENTITY"));
    };
    let qualification = Arc::new(MySQLSourceQualification {
        owner: owner.id(),
        request: request.clone(),
        connection: identity,
        context: owner.context.clone().unwrap_or_default(),
        epoch: owner._epoch.clone().unwrap_or_default(),
        objects: objects.clone(),
        edges,
        security,
        definition_stability: "EXPLICIT_MANAGED_DEPLOYMENT_PREMISE".to_owned(),
        native_lifetime_protection: "NOT_DEMONSTRATED".to_owned(),
        premise_compliance: "NOT_INDEPENDENTLY_VERIFIED".to_owned(),
    });
    owner._qualification = Some(qualification.clone());
    qualification.verify(owner)?;
    let Some(output) = &request.output else {
        return Err(exec("EXECUTION_TARGET"));
    };
    let reads = source_read_columns(output)?;
    zip_strict(sources.len(), reads.len(), 2)?;
    let by_key: HashMap<&Key, &Arc<SourceObject>> = objects.iter().map(|o| (&o.key, o)).collect();
    let mut schemas = Vec::new();
    for (source, names) in sources.iter().zip(&reads) {
        let key = (source.namespace.clone(), source.name.clone());
        let Some(object) = by_key.get(&key) else {
            return Err(Raised::new("KeyError", "a source key").into());
        };
        let known = |name: &String| {
            (object.columns.iter())
                .any(|c| matches!(c.first(), Some(PyValue::Str(s)) if *s == name.as_str()))
        };
        if !names.iter().all(known) {
            return Err(exec("MYSQL_SOURCE_COLUMN_METADATA_REQUIRED"));
        }
        let (metadata, rows) = match guard_source_schema_sql(source, names, "mysql")? {
            None => (Vec::new(), Vec::new()),
            Some(sql) => data_read(owner, &sql, &[])?,
        };
        if !rows.is_empty() {
            return Err(exec("MYSQL_SOURCE_SCHEMA_ROWS"));
        }
        if requires_temporal_uuid_catalog(source) {
            let (_, catalog) = data_read(
                owner,
                "SELECT COLUMN_NAME,COLUMN_TYPE FROM information_schema.COLUMNS WHERE TABLE_SCHEMA=%s AND TABLE_NAME=%s ORDER BY ORDINAL_POSITION",
                &[text(&source.namespace), text(&source.name)],
            )?;
            let catalog: Vec<Vec<PyValue>> = catalog.iter().map(|r| values(r)).collect();
            if verify_temporal_uuid_catalog(source, &catalog, "mysql").is_err() {
                return Err(exec("MYSQL_SOURCE_TEMPORAL_UUID_QUALIFICATION"));
            }
        }
        let metadata = native_meta(&metadata);
        verify_guard_source_columns(source, names, &metadata, &[], "mysql_rows")?;
        schemas.push(metadata);
    }
    owner._refresh()?;
    qualification.verify(owner)?;
    Ok((objects, schemas))
}

/// py: `_project/project_execution_mysql_context.py:417`
#[derive(Debug)]
pub struct MySQLSourceAdmission {
    /// The owner (`MySQLExecution::id`).
    pub owner: u64,
    pub requirement: Arc<RetainedSourceRequirement>,
    pub connection: ConnectionIdentity,
    pub session_id: i64,
    pub epoch: Vec<Native>,
    pub state: RequirementState,
}
impl PartialEq for MySQLSourceAdmission {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for MySQLSourceAdmission {}
impl std::hash::Hash for MySQLSourceAdmission {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl MySQLSourceAdmission {
    /// py: line 425
    /// `connection` is the owner's own (Python's `self.owner`); the caller passes the owner.
    ///
    /// # Errors
    /// The owner's lifetime, `MYSQL_SOURCE_ADMISSION_IDENTITY`.
    pub fn verify(
        &self,
        owner: &MySQLExecution,
        requirement: &Arc<RetainedSourceRequirement>,
    ) -> Result<(), Raised> {
        owner._verify_lifetime()?;
        if self.owner != owner.id()
            || !owner.identity().is_some_and(|i| i.same(&self.connection))
            || !Arc::ptr_eq(&self.requirement, requirement)
            || requirement_state(Some(requirement)).as_ref() != Some(&self.state)
            || owner.session_id != Some(self.session_id)
            || owner._epoch.as_ref() != Some(&self.epoch)
        {
            return Err(ExecutionError::new("MYSQL_SOURCE_ADMISSION_IDENTITY").into());
        }
        Ok(())
    }
}

/// py: `_project/project_execution_mysql_context.py:438`
///
/// # Errors
/// `source_read_columns`', `SOURCE_VECTOR`, `verify_requirement`'s, `SOURCE_ROLE`,
/// `identifier`'s, `SOURCE_DOMAIN`, `SOURCE_REQUIREMENT`, `verify_source_observations`', the
/// driver's.
pub fn admit_sources(
    owner: &MySQLExecution,
    requirements: &[Arc<RetainedSourceRequirement>],
) -> Result<Arc<SourceAdmissions>, MySQLError> {
    let Some(output) = &owner.request.output else {
        return Err(exec("EXECUTION_TARGET"));
    };
    let reads = source_read_columns(output)?;
    if requirements.len() != reads.len() {
        return Err(exec("SOURCE_VECTOR"));
    }
    zip_strict(requirements.len(), owner._source_schema.len(), 3)?;
    let a = owner.access().clone();
    let (Some(session_id), Some(identity), Some(epoch)) =
        (owner.session_id, owner.identity(), owner._epoch.clone())
    else {
        return Err(exec("SOURCE_VECTOR"));
    };
    let sources = owner.request.artifact.fields().sources();
    let mut observations = Vec::new();
    let mut admissions = Vec::new();
    for ((req, names), schema) in requirements.iter().zip(&reads).zip(&owner._source_schema) {
        verify_requirement(Some(req), sources, "mysql")?;
        if req.role != a.account {
            return Err(exec("SOURCE_ROLE"));
        }
        let relation = identifier(&req.source.namespace, "mysql")?
            + "."
            + &identifier(&req.source.name, "mysql")?;
        let registry = identifier(&req.registry_namespace, "mysql")?
            + "."
            + &identifier(&req.registry_name, "mysql")?;
        let (_, registered) = data_read(
            owner,
            &("SELECT provider,version_tag,active,revision FROM ".to_owned()
                + &registry
                + " LIMIT 2"),
            &[],
        )?;
        let (_, definition) = data_read(owner, &("SHOW CREATE VIEW ".to_owned() + &relation), &[])?;
        let columns = (req.token_columns.iter())
            .map(|n| identifier(n, "mysql"))
            .collect::<Result<Vec<_>, _>>()?
            .join(",");
        let probe = format!("SELECT {columns} FROM {relation} LIMIT 0");
        let (meta, rows) = data_read(owner, &probe, &[])?;
        if !rows.is_empty() || definition.len() != 1 {
            return Err(exec("SOURCE_DOMAIN"));
        }
        let nulls = (req.token_columns.iter())
            .map(|n| identifier(n, "mysql").map(|i| i + " IS NULL"))
            .collect::<Result<Vec<_>, _>>()?
            .join(" OR ");
        let (_, collisions) = data_read(
            owner,
            &format!(
                "SELECT {MYSQL_HINT} {columns} FROM {relation} GROUP BY {columns} HAVING {nulls} OR COUNT(*)<>1 LIMIT 1"
            ),
            &[],
        )?;
        let read = if names.is_empty() {
            "NOT_REQUIRED"
        } else {
            "NORMAL"
        };
        observations.push(Arc::new(ObservedSource {
            requirement: req.clone(),
            route: "mysql_rows".to_owned(),
            session_id,
            role: req.role.clone(),
            registry: registered.iter().map(|r| values(r)).collect(),
            definition: definition[0].get(1).and_then(string).unwrap_or_default(),
            token_types: (meta.iter())
                .map(|m| TokenType::MySQL(i64::from(m.type_code), i64::from(m.flags)))
                .collect(),
            collision_rows: collisions.iter().map(|r| values(r)).collect(),
            schema: schema.clone(),
            collations: Vec::new(),
            terminals: ["NORMAL", "NORMAL", "NORMAL", "NORMAL", read, "NORMAL"]
                .map(str::to_owned)
                .to_vec(),
        }));
        let Some(state) = requirement_state(Some(req)) else {
            return Err(exec("SOURCE_REQUIREMENT"));
        };
        admissions.push(Admission::Route {
            route: "mysql_rows",
            session_id,
            admission: Arc::new(MySQLSourceAdmission {
                owner: owner.id(),
                requirement: req.clone(),
                connection: identity.clone(),
                session_id,
                epoch: epoch.clone(),
                state,
            }),
        });
    }
    let environment = owner.environment.clone().unwrap_or_default();
    verify_source_observations(
        requirements,
        &reads,
        &observations,
        "mysql_rows",
        session_id,
        &a.account,
    )?;
    Ok(Arc::new(SourceAdmissions {
        requirements: requirements.to_vec(),
        read_columns: reads,
        _observed_states: observations.iter().map(|o| _observation_state(o)).collect(),
        observations,
        route: "mysql_rows".to_owned(),
        session_id,
        role: a.account.clone(),
        environment: environment.clone(),
        _connection: Some(identity),
        _admissions: admissions,
        _states: (
            (requirements.iter())
                .map(|r| requirement_state(Some(r)))
                .collect(),
            environment,
        ),
    }))
}

/// py: `_project/project_execution_mysql_context.py:539`
pub struct MySQLGuardContext {
    pub program: Arc<GuardProgram>,
    /// The owner (`MySQLExecution::id`).
    pub owner: u64,
    pub connection: ConnectionIdentity,
    pub transaction: Arc<crate::py::Object>,
    pub native_transaction: Vec<Native>,
    pub session_id: i64,
    pub role: String,
    pub environment: Vec<PyValue>,
    pub sources: Arc<Vec<Arc<SourceObject>>>,
    pub route: String,
}
impl PartialEq for MySQLGuardContext {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for MySQLGuardContext {}
impl std::hash::Hash for MySQLGuardContext {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl MySQLGuardContext {
    /// py: line 552
    #[must_use]
    pub fn separate_allowed(&self) -> bool {
        self.program.refinement.is_some()
    }

    /// py: line 555
    ///
    /// # Errors
    /// `GUARD_CONTEXT_LIFETIME`, the owner's lifetime, `GUARD_SOURCE_VECTOR`, the admissions'.
    pub fn verify_owned(&self, owner: &MySQLExecution) -> Result<(), Raised> {
        let lifetime = || Err(ExecutionError::new("GUARD_CONTEXT_LIFETIME").into());
        let Some(guarded) = &owner.guarded_request else {
            return lifetime();
        };
        if self.owner != owner.id()
            || !Arc::ptr_eq(&guarded.program, &self.program)
            || !(owner._guard_context.as_ref()).is_some_and(|c| std::ptr::eq(&**c, self))
            || !(owner._guard_transaction.as_ref())
                .is_some_and(|t| Arc::ptr_eq(t, &self.transaction))
            || !owner.identity().is_some_and(|i| i.same(&self.connection))
            || owner._epoch.as_ref() != Some(&self.native_transaction)
            || owner.session_id != Some(self.session_id)
            || self.role != owner.access().account
            || !(owner.environment.as_ref()).is_some_and(|e| atoms_eq(e, &self.environment))
            || !Arc::ptr_eq(&self.sources, &owner._sources)
            || self.route != "mysql_rows"
        {
            return lifetime();
        }
        owner._verify_lifetime()?;
        if let Some(refinement) = &self.program.refinement {
            let Some(admissions) = &owner.source_admissions else {
                return Err(ExecutionError::new("GUARD_SOURCE_VECTOR").into());
            };
            let reads = source_read_columns(&self.program.output)
                .map_err(crate::_project::project_execution::results_raised)?;
            admissions.verify_live(
                Some(LiveConnection::Owner(owner)),
                &refinement.sources,
                &reads,
            )?;
        }
        Ok(())
    }
}
impl GuardContextFace for MySQLGuardContext {}
impl GuardContextFaceMethods for MySQLGuardContext {
    fn class(&self) -> &'static str {
        "MySQLGuardContext"
    }
    fn program(&self) -> &Arc<GuardProgram> {
        &self.program
    }
    fn route(&self) -> &str {
        &self.route
    }
    fn verify_owned(&self, owner: &dyn GuardOwner) -> Result<(), Raised> {
        match owner.as_any().downcast_ref::<MySQLExecution>() {
            Some(owner) => MySQLGuardContext::verify_owned(self, owner),
            None => Err(ExecutionError::new("GUARD_CONTEXT_LIFETIME").into()),
        }
    }
}
