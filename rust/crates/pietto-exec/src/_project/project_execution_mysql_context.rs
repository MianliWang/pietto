//! Mirror of `pietto._project.project_execution_mysql_context` (`src/pietto/_project/project_execution_mysql_context.py`, 584 lines; Pietto 191f0eed).
//!
//! Current MySQL query-role metadata and native transaction-epoch admission. The owner is passed
//! (`&MySQLExecution`); an object that keeps it (a qualification, an admission, a guard context)
//! names it by `MySQLExecution::id`, and the identities Python re-checks are compared by `Arc`.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use pietto_drivers::Value as Native;
use pietto_drivers::mysql::conn::{Connection, Row};
use pietto_emit::_project::project_catalog_storage::{ColumnType, enum_summary};
use pietto_emit::_project::project_mysql_enum::{self, Comparison, DUPLICATE_SQL};
use pietto_emit::_project::project_sql_emission_ast::{
    Producer, Unit, ValueRoot, compiled_statement_units, inline_body, inline_values,
    row_value_roots, statement_units,
};
use pietto_emit::_project::project_sql_emission_contract::{BoundField, BoundSource};
use pietto_emit::_project::project_sql_emission_rendering::{MYSQL_HINT, RenderedSQL, Subject};
use pietto_emit::_project::project_sql_emission_rows::{
    MYSQL_PACKET_CHARACTERS, RowOriginal, RowValue, SQLOperation, declared_storage,
    field_realization, value_nodes,
};
use pietto_emit::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery as Q;
use pietto_ir::ir::model::{SymbolId, SymbolNamespace};
use pietto_plan::_project::project_sql_emission_parameters::{OriginalRef, PyValue};
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_results::_project::project_result_output::source_read_columns;
use pyvalue::json::Value as JsonValue;

use crate::_project::project_execution::{
    ExecutionError, assured_sources, mysql_values_only, request_state, verify_deployment,
    verify_mode,
};
use crate::_project::project_execution_binding_verification::{State, atoms_eq};
use crate::_project::project_execution_mysql::MySQLExecution;
use crate::_project::project_execution_mysql_native::{
    Channel, Control, MySQLError, exec, native_meta, read_control, text,
};
use crate::_project::project_execution_postgres::{catalog_value, int};
use crate::_project::project_execution_reader::{CODES, NativeMeta};
use crate::_project::project_execution_source::ConnectionIdentity;
use crate::_project::project_execution_source::{
    _observation_state, Admission, LiveConnection, ObservedSource, RequirementState,
    RetainedSourceRequirement, SourceAdmissions, TokenType, identifier, requirement_state,
    verify_requirement, verify_source_observations,
};
use crate::_project::project_guard_context::{
    GuardContextFace, GuardContextFaceMethods, GuardOwner, guard_source_schema_sql,
    verify_guard_source_columns,
};
use crate::_project::project_guard_program::GuardProgram;
use crate::_project::project_mysql_view_admission as admission;
use crate::_project::project_mysql_view_admission::Again;
use crate::_project::project_mysql_view_source::{
    ViewDefinition, ViewLimits, ViewSourceError, lex, recognize_view, stopped_at,
};
use crate::_project::project_mysql_view_source_verification::{
    Edge, GeneratedColumn, Key, SecurityPath, SourceObject, security_paths, verify_closure,
    verify_view, view_traits,
};
use crate::_project::project_premise_verification::{
    FailedPremise, PremiseOwner as _, PremiseSubject, RefusedView, named_columns, read_columns,
    refused, rule_reads, stale_column,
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
pub(crate) fn string(value: &Native) -> Option<String> {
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
    owner.data(|c| read_control(owner, c, Channel::Data, sql, arguments, Control::Read))?
}

/// py: `_project/project_execution_mysql_context.py:42`
/// `control` is the connection the caller holds: the control connection under the gate, or the
/// data connection (`native_epoch(owner)`).
///
/// # Errors
/// `read_control`'s, `MYSQL_SESSION_MISSING`, `MYSQL_TRANSACTION_OBSERVATION_REQUIRED`.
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
        &[id.clone(), text(&a.user)],
        Control::Read,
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
    // The transaction is Pietto's to end. Where the control connection finds it over, or no thread
    // of the session, the server has ended the session.
    let ended = |rows: &[Row]| match rows.first() {
        Some(row) => Ok::<_, MySQLError>(row.len() == 10 && !is(&row[2], "ACTIVE")),
        None => {
            let (_, threads) = read_control(
                owner,
                connection,
                channel,
                "SELECT THREAD_ID FROM performance_schema.threads WHERE PROCESSLIST_ID=%s",
                &[id],
                Control::Read,
            )?;
            Ok(threads.is_empty())
        }
    };
    if !valid && channel == Channel::Control && ended(&rows)? {
        return Err(exec("MYSQL_SESSION_MISSING"));
    }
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

/// The characters of the CAST around the CONCAT or REPLACE of `operation`, 0 without one: where a
/// packet has fewer bytes, the CAST gives NULL for every text.
fn cast_characters(rendered: &RenderedSQL, operation: &SQLOperation) -> i64 {
    let subject = Subject::from(operation.original.original_ref());
    (rendered.events.iter())
        .filter(|event| event.role == "scalar_call_close" && event.subject == subject)
        .filter_map(|event| {
            let (start, end) = (event.start.try_into().ok()?, event.end.try_into().ok()?);
            let text = std::str::from_utf8(rendered.sql.get::<std::ops::Range<usize>>(start..end)?);
            let (width, _) = text.ok()?.strip_prefix(") AS CHAR(")?.split_once(')')?;
            width.parse().ok()
        })
        .max()
        .unwrap_or(0)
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
        ArtifactFields::Compiled(base) => compiled_statement_units(&base.ast),
        ArtifactFields::Project(base) => match &base.ast {
            query @ (Q::SQLRowQuery(_) | Q::SQLJoinQuery(_) | Q::CompiledSQLQuery(_)) => {
                statement_units(&base.arena, query)
            }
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
            let cast = cast_characters(owner.request.artifact.fields().rendered(), &node);
            requirements.push((node.original.original_ref(), cast.max(maximum * 4)));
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
    /// The types of each relation's columns, by its position in `records`.
    types: Vec<Vec<(String, ColumnType, String)>>,
    /// The root that the catalog does not have, or shows without a column.
    missing: Option<Key>,
    /// Why the route does not read a view.
    refused: Option<RefusedView>,
    /// The columns of which two equal values may differ, or whose sum follows its order.
    uneven: HashSet<(Key, String)>,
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
        self.types.push(Vec::new());
        let relation = identifier(&key.0, "mysql")? + "." + &identifier(&key.1, "mysql")?;
        let names = [text(&key.0), text(&key.1)];
        let (_, kind) = data_read(
            owner,
            "SELECT TABLE_TYPE,ENGINE FROM information_schema.TABLES WHERE TABLE_SCHEMA=%s AND TABLE_NAME=%s",
            &names,
        )?;
        let view = kind.len() == 1 && is(&kind[0][0], "VIEW");
        if kind.is_empty() && depth == 0 {
            self.missing = Some(key.clone());
        }
        if kind.len() != 1 || !(view || is(&kind[0][0], "BASE TABLE")) {
            return Err(exec("MYSQL_SOURCE_METADATA_REQUIRED"));
        }
        let show = "SHOW CREATE ".to_owned() + if view { "VIEW " } else { "TABLE " } + &relation;
        let shown = data_read(owner, &show, &[]);
        // MySQL shows a view over a table that is gone, or that its definer may not read, with a warning.
        let gone = |error: &MySQLError| matches!(error, MySQLError::Raised(r) if r.message == "MYSQL_CONTROL_WARNING");
        if view && shown.as_ref().is_err_and(gone) {
            self.refused = Some(RefusedView {
                function: None,
                explanation: Some(admission::gone_explanation(key)),
            });
            return Err(exec("MYSQL_SOURCE_METADATA_REQUIRED"));
        }
        let (_, definition) = shown?;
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
            let view = recognize_view(key, &native, &charset, &collation, &self.limits);
            let parsed = Arc::new(view.inspect_err(|error| {
                if FORMS.contains(&error.0.as_str()) {
                    let at = stopped_at(&native, &self.limits);
                    self.refused = Some(RefusedView {
                        function: None,
                        explanation: Some(admission::form_explanation(key, at.as_deref())),
                    });
                }
            })?);
            let tokens = lex(&native, &self.limits)?;
            if let Some((name, why)) = admission::refused_call(&parsed, &tokens) {
                self.refused = Some(RefusedView {
                    explanation: Some(admission::call_explanation(key, &name, why)),
                    function: Some(name),
                });
            }
            self.witness(key, &parsed)?;
            if self.refused.is_some() {
                return Err(ViewSourceError::new("MYSQL_VIEW_UNQUALIFIED_CALL").into());
            }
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
        // A view may hand an ENUM through. On tables without an ENUM avoid
        // parsing all the COLLATE branches. Missing evidence never qualifies one.
        let proof = if recognized.is_some()
            || native
                .as_bytes()
                .windows(5)
                .any(|part| part.eq_ignore_ascii_case(b"enum("))
        {
            DUPLICATE_SQL.as_str()
        } else {
            "NULL"
        };
        let (_, columns) = data_read(
            owner,
            &format!(
                "SELECT COLUMN_NAME,EXTRA,GENERATION_EXPRESSION,DATA_TYPE,COLUMN_TYPE,CHARACTER_MAXIMUM_LENGTH,NUMERIC_PRECISION,NUMERIC_SCALE,CHARACTER_SET_NAME,COLLATION_NAME,CAST({proof} AS CHAR CHARACTER SET utf8mb4) AS enum_duplicate FROM information_schema.COLUMNS c WHERE TABLE_SCHEMA=%s AND TABLE_NAME=%s ORDER BY ORDINAL_POSITION"
            ),
            &names,
        )?;
        // MySQL shows a user only the columns that it has a privilege on.
        if columns.is_empty() && depth == 0 {
            self.missing = Some(key.clone());
        }
        self.types[position] = (columns.iter())
            .map(|row| column_type(row))
            .collect::<Option<_>>()
            .ok_or_else(|| exec("MYSQL_SOURCE_METADATA_REQUIRED"))?;
        let uneven = |row: &&Row| {
            let floats = ["float", "double"].iter().any(|kind| is(&row[3], kind));
            // Two numbers of a JSON column are equal with other digits.
            floats
                || is(&row[3], "json")
                || string(&row[9]).is_some_and(|c| !admission::by_bytes(&c))
        };
        self.uneven.extend(
            (columns.iter().filter(uneven)).filter_map(|row| Some((key.clone(), string(&row[0])?))),
        );
        self.records[position] = Some(Arc::new(SourceObject {
            key: key.clone(),
            kind: string(&kind[0][0]).unwrap_or_default(),
            engine: string(&kind[0][1]),
            columns: columns.iter().map(|c| values(&c[..3])).collect(),
            view: recognized,
            context: self.context.clone(),
            native_definition: native,
        }));
        self.active.remove(key);
        self.visited.insert(key.clone());
        Ok(())
    }
}

impl Acquisition<'_> {
    /// The second witness of the text: the server's own list of what `view` reads and calls, each
    /// row of which stands in the text. It shows only what the user may see, so it proves no absence.
    /// MySQL leaves out the schema of a table that is the view's own, so a table could pass for a
    /// common table expression with its name.
    fn witness(&mut self, key: &Key, view: &ViewDefinition) -> Result<(), MySQLError> {
        let names = [text(&key.0), text(&key.1)];
        let (_, routines) = data_read(self.owner, ROUTINES_SQL, &names)?;
        if let Some(row) = routines.first() {
            let name = row
                .first()
                .and_then(string)
                .ok_or_else(|| exec("MYSQL_SOURCE_METADATA_REQUIRED"))?;
            self.refused = Some(RefusedView {
                explanation: Some(admission::call_explanation(
                    key,
                    &name,
                    admission::Reason::Foreign,
                )),
                function: Some(name),
            });
            return Err(ViewSourceError::new("MYSQL_VIEW_UNQUALIFIED_CALL").into());
        }
        let (_, tables) = data_read(self.owner, TABLES_SQL, &names)?;
        let read = |row: &Row| {
            let [db, table] = row.as_slice() else {
                return false;
            };
            (view.references.iter()).any(|(_, schema, name)| is(db, schema) && is(table, name))
        };
        if !tables.iter().all(read) {
            self.refused = Some(RefusedView {
                function: None,
                explanation: Some(admission::form_explanation(key, Some("WITH"))),
            });
            return Err(ViewSourceError::new("MYSQL_VIEW_SYNTAX").into());
        }
        Ok(())
    }
}

/// The stored functions that a view calls.
const ROUTINES_SQL: &str = "SELECT SPECIFIC_NAME FROM information_schema.VIEW_ROUTINE_USAGE WHERE TABLE_SCHEMA=%s AND TABLE_NAME=%s ORDER BY SPECIFIC_NAME";
/// The tables and views that a view reads.
const TABLES_SQL: &str = "SELECT TABLE_SCHEMA,TABLE_NAME FROM information_schema.VIEW_TABLE_USAGE WHERE VIEW_SCHEMA=%s AND VIEW_NAME=%s";

/// What the reader says of a text that MySQL wrote and it does not know.
const FORMS: &[&str] = &[
    "MYSQL_VIEW_SYNTAX",
    "MYSQL_VIEW_TOKEN",
    "MYSQL_VIEW_IDENTIFIER",
    "MYSQL_VIEW_NUMERIC_TOKEN",
    "MYSQL_VIEW_COMMENT_OR_CONTROL",
    "MYSQL_VIEW_DERIVED_ALIAS",
    "MYSQL_VIEW_QUALIFICATION",
    "MYSQL_VIEW_TRAILING_SYNTAX",
];

/// One row of the columns read: a name and its type.
fn column_type(row: &[Native]) -> Option<(String, ColumnType, String)> {
    let [
        name,
        _,
        _,
        data_type,
        column_type,
        characters,
        precision,
        scale,
        charset,
        collation,
        duplicate,
    ] = row
    else {
        return None;
    };
    let (column_type, charset) = (string(column_type)?, string(charset));
    let data_type = string(data_type)?;
    let collation = string(collation);
    let max_characters = whole(characters);
    let mut enum_comparison = Comparison::Unproved;
    if let Some(proof) = string(duplicate) {
        let positions;
        let pair = if proof == "[]" {
            &[][..]
        } else {
            let (a, b) = proof
                .strip_prefix('[')?
                .strip_suffix(']')?
                .split_once(',')?;
            positions = [a.trim().parse().ok()?, b.trim().parse().ok()?];
            &positions[..]
        };
        enum_comparison = project_mysql_enum::comparison(
            &column_type,
            collation.as_deref(),
            max_characters,
            Some(pair),
        )?;
    }
    let is_enum = data_type == "enum";
    let rejected = is_enum && enum_comparison != Comparison::Distinct;
    let sql_type = ColumnType::Mysql {
        data_type,
        column_type: column_type.clone(),
        max_characters,
        precision: whole(precision),
        scale: whole(scale),
        character_set: charset.clone(),
        enum_comparison,
    };
    let mut text = if is_enum {
        enum_summary(&sql_type).unwrap_or(column_type)
    } else {
        column_type
    };
    if let Some(other) = charset.filter(|s| s != "utf8mb4") {
        text.push_str(&format!(" CHARACTER SET {other}"));
    }
    if let Some(collation) = collation.filter(|_| rejected) {
        text.push_str(&format!(" COLLATE {collation}"));
    }
    Some((string(name)?, sql_type, text))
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

/// Why an attempt may not read `column`, which its statement may not name.
fn refused_column(column: &GeneratedColumn) -> RefusedView {
    let ((schema, table), name) = (&column.relation, &column.column);
    let explanation = if column.index {
        format!(
            "the index {name} of {schema}.{table} does not hold each value of its expression, and \
             MySQL reads it in place of the same expression, so rows could be lost: give each CAST \
             in it a type that holds the whole value, such as DOUBLE for a FLOAT; where a TIMESTAMP \
             is read no type does, since the time zone of the session that wrote the row counts; or \
             drop the index, or leave a column of its expression out of the query, and out of the \
             view that names it"
        )
    } else if column.replaces {
        format!(
            "the generated column {name} of {schema}.{table} does not hold each value of its \
             expression, and MySQL reads a column that has an index in place of the same \
             expression, so rows could be lost: give {name}, and each CAST in its expression, a type \
             that holds the whole value, such as DOUBLE for a FLOAT; where a TIMESTAMP is read or \
             stored no type does, since the time zone of the session that wrote the row counts; or \
             drop its index, or leave a column of its expression out of the query, and out of the \
             view that names it"
        )
    } else {
        format!(
            "{name} of {schema}.{table} is a VIRTUAL generated column, which MySQL computes where \
             the query or a view names it: store the column, or leave it out of the query and the \
             view"
        )
    };
    RefusedView {
        function: None,
        explanation: Some(explanation),
    }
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
/// `MYSQL_SOURCE_QUALIFICATION_OWNER`, `MYSQL_NATIVE_CONTEXT`, the acquisition's,
/// `MYSQL_SOURCE_RELATION_MISSING`, `MYSQL_SOURCE_COLUMN_MISSING` and `MYSQL_SOURCE_COLUMN_TYPE`
/// for a source that the catalog no longer has as the contract states it, the view verification's,
/// the qualification's, the schema checks', the driver's.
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
    let sources = assured_sources(&request).to_vec();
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
        types: Vec::new(),
        missing: None,
        refused: None,
        uneven: HashSet::new(),
    };
    let acquired = (roots.iter().enumerate()).try_for_each(|(place, root)| {
        (acquisition.acquire(root, 0)).map_err(|error| (sources.get(place), error))
    });
    let Acquisition {
        records,
        types,
        missing,
        refused: refused_view,
        uneven,
        ..
    } = acquisition;
    let whole = |source: &BoundSource| {
        FailedPremise::new(&source.namespace, &source.name, PremiseSubject::Relation)
    };
    let missing = missing.and_then(|(namespace, name)| {
        (sources.iter()).find(|source| source.namespace == namespace && source.name == name)
    });
    if let Some(source) = missing {
        return Err(refused(owner, whole(source), "RELATION_MISSING"));
    }
    if let Err((source, error)) = acquired {
        if let Some(source) = source {
            let mut premise = whole(source);
            premise.view = refused_view.map(Box::new);
            owner.fail(premise);
        }
        return Err(error);
    }
    let meant = read_columns(&request)?;
    let named = named_columns(&meant, &requirements);
    let limits = ViewLimits::default();
    let objects: Vec<Arc<SourceObject>> = records.into_iter().flatten().collect();
    // No physical graph exists for a closed VALUES query. Keep the
    // ordinary closure verifier strict for every real or retained root.
    let edges = if roots.is_empty() && objects.is_empty() && mysql_values_only(&request) {
        Vec::new()
    } else {
        // Each column of a registry, which is behind the sources.
        let read = |place: usize, column: &str| {
            named.get(place).is_none_or(|named| named.contains(column))
        };
        let closure = |roots: &[Key], generated: &mut Option<GeneratedColumn>| {
            verify_closure(roots, &read, &objects, &context, &limits, generated)
        };
        let mut generated = None;
        closure(&roots, &mut generated).inspect_err(|error| {
            // The source whose root brings the refusal, unless it is there without any root.
            let same =
                |count: &usize| closure(&roots[..*count], &mut None).is_err_and(|e| e.0 == error.0);
            let count = (0..=sources.len()).find(same).unwrap_or(0);
            if let Some(source) = count.checked_sub(1).and_then(|place| sources.get(place)) {
                let mut premise = whole(source);
                premise.view = generated
                    .as_ref()
                    .map(|column| Box::new(refused_column(column)));
                owner.fail(premise);
            }
        })?
    };
    // The collation proof for English month and weekday names assumes ASCII title case.
    // Check the data session only if it changes admission or the first refusal. Both passes use
    // the same acquired objects, including the views below the one that compares a name.
    let analyze = |english_names| {
        view_traits(
            &objects,
            &|key, column| uneven.contains(&(key.clone(), column.to_owned())),
            english_names,
        )
    };
    let mut traits = analyze(false);
    if matches!(&traits, Err((_, error)) if error.0 == "MYSQL_VIEW_LEXICAL_CONTEXT") {
        let english = analyze(true);
        if english.as_ref().err() != traits.as_ref().err() {
            let (_, rows) = data_read(owner, "SELECT @@SESSION.lc_time_names", &[])?;
            let [row] = rows.as_slice() else {
                return Err(exec("MYSQL_NATIVE_CONTEXT"));
            };
            let [locale] = row.as_slice() else {
                return Err(exec("MYSQL_NATIVE_CONTEXT"));
            };
            let name = string(locale)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| exec("MYSQL_NATIVE_CONTEXT"))?;
            if name == "en_US" {
                traits = english;
            }
        }
    }
    owner._views = Arc::new(traits.map_err(|(key, error)| {
        // The source that is the view, or else the first that reads it.
        let named = |s: &&Arc<BoundSource>| (&s.namespace, &s.name) == (&key.0, &key.1);
        let reads = |s: &&Arc<BoundSource>| {
            let mut below = vec![(s.namespace.clone(), s.name.clone())];
            let mut seen = HashSet::new();
            while let Some(at) = below.pop() {
                if at == key {
                    return true;
                }
                if seen.insert(at.clone()) {
                    below.extend(
                        edges
                            .iter()
                            .filter(|(from, ..)| *from == at)
                            .map(|(.., to)| to.clone()),
                    );
                }
            }
            false
        };
        if let Some(source) = sources
            .iter()
            .find(named)
            .or_else(|| sources.iter().find(reads))
        {
            let mut premise = whole(source);
            let view = objects
                .iter()
                .find_map(|object| object.view.as_ref().filter(|v| v.key == key));
            let explanation = match (error.0.as_str(), view) {
                ("MYSQL_SOURCE_VIEW_READ_TWICE", _) => Some(format!(
                    "view {}.{} reads another view twice that may choose different rows each time: \
                     store the rows of the lower view in a table first",
                    key.0, key.1
                )),
                ("MYSQL_VIEW_COMPUTED_COLUMN", _) => Some(admission::astray_explanation(&key)),
                ("MYSQL_VIEW_LEXICAL_CONTEXT", Some(view)) => {
                    Some(admission::spelling_explanation(&key, &view.collation))
                }
                _ => None,
            };
            premise.view = explanation.map(|explanation| {
                Box::new(RefusedView {
                    function: None,
                    explanation: Some(explanation),
                })
            });
            owner.fail(premise);
        }
        error
    })?);
    let switches = admission::switches(owner._views.values());
    if !switches.is_empty() {
        // With a smaller depth MySQL uses `duplicateweedout` in spite of the switch.
        // server fault: rows-repeated-at-a-small-search-depth
        let depth = if switches.contains(&"duplicateweedout=off") {
            ",optimizer_search_depth=62"
        } else {
            ""
        };
        let set = format!(
            "SET SESSION optimizer_switch='{}'{depth}",
            switches.join(",")
        );
        data_read(owner, &set, &[])?;
    }
    if rule_reads(&request)?.is_none() {
        let sql = request.artifact.fields().rendered().sql.clone();
        admit_view_reads(owner, &String::from_utf8_lossy(&sql))?;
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
    let reads = match rule_reads(&request)? {
        Some(reads) => reads,
        None => source_read_columns(output)?,
    };
    zip_strict(sources.len(), reads.len(), 2)?;
    let by_key: HashMap<&Key, _> = objects.iter().map(|o| &o.key).zip(&types).collect();
    let verify = verify_mode(&request);
    let mut schemas = Vec::new();
    for ((source, names), read) in sources.iter().zip(&reads).zip(&meant) {
        let key = (source.namespace.clone(), source.name.clone());
        let Some(columns) = by_key.get(&key) else {
            return Err(Raised::new("KeyError", "a source key").into());
        };
        if let Some((premise, label)) = stale_column(source, read, verify, columns) {
            return Err(refused(owner, premise, label));
        }
        let (metadata, rows) = match guard_source_schema_sql(source, names, "mysql")? {
            None => (Vec::new(), Vec::new()),
            Some(sql) => data_read(owner, &sql, &[])?,
        };
        if !rows.is_empty() {
            return Err(exec("MYSQL_SOURCE_SCHEMA_ROWS"));
        }
        let mut metadata = native_meta(&metadata);
        if owner._views.contains_key(&key) {
            for (name, meta) in names.iter().zip(&mut metadata) {
                let mut fields = source.fields.iter().filter(|field| field.column == *name);
                fields
                    .next()
                    .into_iter()
                    .for_each(|field| of_view(field, meta));
            }
        }
        verify_guard_source_columns(source, names, &metadata, &[], "mysql_rows")?;
        schemas.push(metadata);
    }
    owner._refresh()?;
    qualification.verify(owner)?;
    Ok((objects, schemas))
}

/// Gives `meta` the type that the contract states of `field`, a column of a view, where MySQL sent another
/// integer: it merges the view and sends the type of the expression, such as BIGINT for a CASE that is INT
/// in the catalog, from which the qualification read the column's type. The reader checks each value
/// against the domain of the field.
pub(crate) fn of_view(field: &BoundField, meta: &mut NativeMeta) {
    // TINY, SHORT, LONG, LONGLONG, INT24 and YEAR.
    const INTEGERS: &[i64] = &[1, 2, 3, 8, 9, 13];
    const UNSIGNED: i64 = 32;
    let whole = field_realization(field).is_some_and(|real| real.tag == "Int");
    let kind = declared_storage(field).filter(|_| whole);
    let code = CODES
        .iter()
        .find(|(known, _)| kind.as_deref() == Some(known));
    if let (NativeMeta::MySQL(meta), Some((kind, code))) = (meta, code)
        && INTEGERS.contains(&meta.type_code)
        && INTEGERS.contains(code)
    {
        meta.type_code = *code;
        meta.flags &= !UNSIGNED;
        if kind.starts_with("my_u") || *kind == "my_year" {
            meta.flags |= UNSIGNED;
        }
    }
}

/// Refuses `sql`, a statement of the attempt, for a source view that it may not read so: one that may
/// choose its rows and that MySQL reads more than once, and one with a column that the statement names
/// and MySQL may compute for a row that an outer JOIN adds. A recoverable save reads its sources again
/// for each page.
///
/// # Errors
/// `MYSQL_SOURCE_VIEW_READ_TWICE`, `MYSQL_SOURCE_VIEW_CALL`, `MYSQL_SOURCE_VIEW_EXPRESSION`,
/// `MYSQL_SOURCE_VIEW_COMPUTED_COLUMN`, [`read_columns`]'.
pub fn admit_view_reads(owner: &mut MySQLExecution, sql: &str) -> Result<(), MySQLError> {
    let views = owner._views.clone();
    if views.is_empty() {
        return Ok(());
    }
    let request = owner.request.clone();
    let sources = assured_sources(&request).to_vec();
    let meant = read_columns(&request)?;
    let pages = owner.refined_request.is_some() || request.source_requirement.is_some();
    // MySQL merges the tests of sibling views into the same statement.
    let tests = views.values().any(|view| view.tests);
    let lookup = views.values().any(|view| view.null_lookup) || admission::null_lookup(sql);
    let mut seen = HashSet::new();
    for (source, read) in sources.iter().zip(&meant) {
        let key = (source.namespace.clone(), source.name.clone());
        let Some(view) = views.get(&key) else {
            continue;
        };
        let refuse = |owner: &mut MySQLExecution, explanation: String, label: &str| {
            let mut premise =
                FailedPremise::new(&source.namespace, &source.name, PremiseSubject::Relation);
            let function = view.clock.clone().filter(|_| label == "VIEW_CALL");
            premise.view = Some(Box::new(RefusedView {
                function,
                explanation: Some(explanation),
            }));
            refused(owner, premise, label)
        };
        let quoted = identifier(&key.0, "mysql")? + "." + &identifier(&key.1, "mysql")?;
        let reads = admission::reads(sql, &quoted);
        if reads.times > 0 {
            for under in &view.choices {
                if !seen.insert(under) {
                    let explanation = format!(
                        "the sources of this statement share view {}.{}, which may choose other rows \
                         each time: store its rows in a table first",
                        under.0, under.1
                    );
                    return Err(refuse(owner, explanation, "VIEW_READ_TWICE"));
                }
            }
        }
        if let Some(choice) = &view.choice {
            let again = match reads.times {
                _ if pages => Some(Again::Pages),
                0 | 1 => None,
                times => Some(Again::Statement(times)),
            };
            if let Some(again) = again {
                let explanation = admission::again_explanation(&key, choice, again);
                return Err(refuse(owner, explanation, "VIEW_READ_TWICE"));
            }
        }
        if let Some(name) = view.clock.as_ref().filter(|_| pages) {
            let later = admission::Reason::Later("a recoverable save");
            let explanation = admission::call_explanation(&key, name, later);
            return Err(refuse(owner, explanation, "VIEW_CALL"));
        }
        // server fault: duplicates-over-a-join-on-a-subquery
        if view.asked && admission::tests_both_ways(sql, tests) {
            let explanation = admission::tests_explanation(&key);
            return Err(refuse(owner, explanation, "VIEW_EXPRESSION"));
        }
        // server fault: null-missed-in-a-distinct-union
        if view.distinct_union && lookup {
            let explanation = admission::lookup_explanation(&key);
            return Err(refuse(owner, explanation, "VIEW_EXPRESSION"));
        }
        // server fault: null-counted-as-distinct
        let queried = view.queried.iter().find(|column| read.contains(*column));
        if let Some(column) = queried.filter(|_| admission::counts_distinct(sql)) {
            let explanation = admission::counted_explanation(&key, column);
            return Err(refuse(owner, explanation, "VIEW_COMPUTED_COLUMN"));
        }
        let computed = view.computed.iter().find(|column| read.contains(*column));
        // server fault: constant-of-a-missing-row
        // The SQL of a page has an outer JOIN of its own.
        if let Some(column) = computed.filter(|_| pages || reads.unpartnered) {
            let explanation = admission::computed_explanation(&key, column, pages);
            return Err(refuse(owner, explanation, "VIEW_COMPUTED_COLUMN"));
        }
    }
    Ok(())
}

/// Refuses a scan of the source view `key` before the statement, where the view may hold other rows for
/// the statement: what the scan finds would say nothing of them.
///
/// # Errors
/// `MYSQL_SOURCE_VIEW_READ_TWICE`, `MYSQL_SOURCE_VIEW_CALL`.
pub fn scans_once(owner: &mut MySQLExecution, key: &Key) -> Result<(), MySQLError> {
    let views = owner._views.clone();
    let Some(view) = views.get(key) else {
        return Ok(());
    };
    let (label, function, explanation) = if let Some(choice) = &view.choice {
        let explanation = admission::again_explanation(key, choice, Again::Check);
        ("VIEW_READ_TWICE", None, explanation)
    } else if let Some(name) = &view.clock {
        let later = admission::Reason::Later("verify=\"data\"");
        let explanation = admission::call_explanation(key, name, later);
        ("VIEW_CALL", Some(name.clone()), explanation)
    } else {
        return Ok(());
    };
    let mut premise = FailedPremise::new(&key.0, &key.1, PremiseSubject::Relation);
    premise.view = Some(Box::new(RefusedView {
        function,
        explanation: Some(explanation),
    }));
    Err(refused(owner, premise, label))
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
