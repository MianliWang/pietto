//! Declared-key verification on the server routes (Phase87, PL.101 (6); no Python twin). With a
//! premise's `verify_keys` on, an attempt of a statement that joins sources and aggregates checks
//! every declared `unique(...)` key of each source it reads, as the last step of opening. The
//! keys and the trigger come only from the verified compiled request's records (PL.61); nothing
//! is shared with `sqlite_file`, whose check reads its live plan.

use std::collections::BTreeSet;
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_emit::_project::project_sql_emission_ast::OrCompiled;
use pietto_emit::_project::project_sql_emission_rendering::MYSQL_PINS;
use pietto_emit::_project::project_sql_emission_windows::AGGREGATE;
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_project_base::_project::project_compiled_schema::{Address, Record, SchemaError, Value};

use crate::_project::project_execution::{ExecutionError, ExecutionRequest};
use crate::_project::project_execution_source::identifier;
use crate::_project::project_execution_template::schema_raised;
use crate::py::ArtifactFields;

type Records = IndexMap<Arc<Address>, Arc<Record>>;

/// One field of a declared key: its column and its logical type's name (`Text`, `Float`, ...).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct KeyField {
    pub column: String,
    pub type_name: String,
}

/// One declared key of one physical relation, checked by one scan.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RelationKey {
    pub namespace: String,
    pub name: String,
    pub fields: Vec<KeyField>,
}

impl RelationKey {
    fn columns(&self) -> BTreeSet<&str> {
        self.fields.iter().map(|f| f.column.as_str()).collect()
    }
}

/// Whether the request's deployment premise turns the check on.
#[must_use]
pub fn verify_keys(request: &ExecutionRequest) -> bool {
    request
        .postgres_deployment
        .as_ref()
        .is_some_and(|p| p.verify_keys)
        || (request.postgres_adbc_deployment.as_ref()).is_some_and(|p| p.verify_keys)
        || (request.mysql_deployment.as_ref()).is_some_and(|p| p.verify_keys)
}

/// The keys an attempt of `request` checks, in compiled source order then each source's key order:
/// none unless the records hold a `join` and an `aggregate` or a `window_value` whose function is
/// an aggregate (D78.14 (6), D79.24); else each compiled source's `source_unique` keys (ports to
/// their `field` columns), reduced to its minimal frontier (a duplicate under a superset key is one
/// under its subset), then each (relation, field set) once. Compiled sources are the physical
/// relations; table functions and typed VALUES bodies have none.
///
/// # Errors
/// `EXECUTION_ARTIFACT` for a request that is not compiled; a record the reader cannot read.
pub fn keys_to_verify(request: &ExecutionRequest) -> Result<Vec<RelationKey>, Raised> {
    let ArtifactFields::Compiled(artifact) = request.artifact.fields() else {
        return Err(ExecutionError::new("EXECUTION_ARTIFACT").into());
    };
    let records = &artifact.request.verification.completed.root.records;
    if !joins_and_aggregates(records).map_err(schema_raised)? {
        return Ok(Vec::new());
    }
    let mut keys: Vec<RelationKey> = Vec::new();
    for bound in &artifact.request.sources {
        let OrCompiled::Compiled(declaration) = &bound.owner else {
            return Err(ExecutionError::new("EXECUTION_ARTIFACT").into());
        };
        let declared = source_keys(records, &declaration.address).map_err(schema_raised)?;
        for (i, fields) in declared.iter().enumerate() {
            let key = RelationKey {
                namespace: bound.namespace.clone(),
                name: bound.name.clone(),
                fields: fields.clone(),
            };
            let columns = key.columns();
            let dominated = declared.iter().enumerate().any(|(j, other)| {
                let other: BTreeSet<&str> = other.iter().map(|f| f.column.as_str()).collect();
                other.is_subset(&columns) && (other.len() < columns.len() || j < i)
            });
            let seen = keys.iter().any(|k| {
                k.namespace == key.namespace && k.name == key.name && k.columns() == columns
            });
            if !dominated && !seen {
                keys.push(key);
            }
        }
    }
    Ok(keys)
}

fn joins_and_aggregates(records: &Records) -> Result<bool, SchemaError> {
    let (mut joined, mut aggregated) = (false, false);
    for (address, record) in records {
        match address.kind.as_str() {
            "join" => joined = true,
            "aggregate" => aggregated = true,
            "window_value" => {
                let Value::Str(function) = record.get("function")? else {
                    return Err(SchemaError::Python("TypeError"));
                };
                aggregated |= AGGREGATE.contains(&function.as_str());
            }
            _ => {}
        }
    }
    Ok(joined && aggregated)
}

fn record<'a>(records: &'a Records, value: &Value) -> Result<&'a Record, SchemaError> {
    (value.address())
        .and_then(|address| records.get(address))
        .map(AsRef::as_ref)
        .ok_or(SchemaError::Python("KeyError"))
}

/// The `source_unique` keys of the one `source` record of `declaration`, in record order.
fn source_keys(
    records: &Records,
    declaration: &Address,
) -> Result<Vec<Vec<KeyField>>, SchemaError> {
    let declaration = Value::Address(declaration.clone());
    let sources: Vec<&Arc<Address>> = (records.iter())
        .filter(|(address, r)| {
            address.kind == "source" && r.get("declaration").is_ok_and(|d| *d == declaration)
        })
        .map(|(address, _)| address)
        .collect();
    let [source] = sources[..] else {
        return Err(SchemaError::Python("KeyError"));
    };
    let source = Value::Address((**source).clone());
    let mut keys = Vec::new();
    for (address, unique) in records {
        if address.kind != "source_unique" || *unique.get("source")? != source {
            continue;
        }
        let ports = (unique.get("fields")?.tuple()).ok_or(SchemaError::Python("TypeError"))?;
        let mut fields = Vec::new();
        for port in ports {
            let field = record(records, record(records, port)?.get("source")?)?;
            let (Value::Str(column), Some([Value::Str(type_name), ..])) =
                (field.get("column")?, field.get("logical")?.tuple())
            else {
                return Err(SchemaError::Python("TypeError"));
            };
            fields.push(KeyField {
                column: column.clone(),
                type_name: type_name.clone(),
            });
        }
        keys.push(fields);
    }
    Ok(keys)
}

/// The PostgreSQL scan of one key under Pietto's `==`: rows with a NULL in the key take no part
/// (NULLS_DISTINCT, the only policy the compiled verifier admits), `Text` compares by its bytes
/// (`COLLATE "C"`), and any row back is a duplicate. Identifiers are the request's, quoted as the
/// route quotes them.
///
/// # Errors
/// `SourceAdmissionError` `SOURCE_IDENTIFIER` for an identifier the route cannot quote.
pub fn postgres_key_scan(key: &RelationKey) -> Result<String, Raised> {
    key_scan(key, "postgres", "SELECT 1", |field, column| {
        if field.type_name == "Text" {
            format!("{column} COLLATE \"C\"")
        } else {
            column
        }
    })
}

/// The MySQL scan of one key, as [`postgres_key_scan`]'s with the route's backquotes: `Text`
/// compares by its bytes (`COLLATE utf8mb4_0900_bin`), and a `Float` field groups `-0.0` with
/// `0.0` through `CASE` (a plain GROUP BY splits them beside a wide key or in a MEMORY temporary
/// table: P87 S0 P1c). The server ends it after `remaining` seconds, at most 10 s
/// (`MAX_EXECUTION_TIME`, never 0, which would set no limit), so it never runs on after its
/// client has stopped reading (S0 P4b); `SQL_BIG_RESULT` sorts instead of filling a temporary
/// table (S0 P2: 2.65 s against 175-232 s for 4M `Text` rows; the `CASE` holds either way).
///
/// # Errors
/// As [`postgres_key_scan`]'s.
pub fn mysql_key_scan(key: &RelationKey, remaining: f64) -> Result<String, Raised> {
    let ms = (remaining * 1000.0).ceil().clamp(1.0, 10_000.0) as u64;
    let head = format!("SELECT /*+ MAX_EXECUTION_TIME({ms}) {MYSQL_PINS} */ SQL_BIG_RESULT 1");
    key_scan(key, "mysql", &head, |field, column| {
        match field.type_name.as_str() {
            "Text" => format!("{column} COLLATE utf8mb4_0900_bin"),
            "Float" => format!("CASE WHEN {column} = 0 THEN 0e0 ELSE {column} END"),
            _ => column,
        }
    })
}

/// `{head} FROM <relation> WHERE (k IS NOT NULL) AND ... GROUP BY <group(k)>, ... HAVING
/// (count(*) > 1) LIMIT 1`, each identifier quoted as `family` quotes it.
fn key_scan(
    key: &RelationKey,
    family: &str,
    head: &str,
    group: impl Fn(&KeyField, String) -> String,
) -> Result<String, Raised> {
    let quote = |value: &str| {
        identifier(value, family).map_err(|error| Raised::new("SourceAdmissionError", &error.0))
    };
    let (mut tests, mut groups) = (Vec::new(), Vec::new());
    for field in &key.fields {
        let column = quote(&field.column)?;
        tests.push(format!("({column} IS NOT NULL)"));
        groups.push(group(field, column));
    }
    Ok(format!(
        "{head} FROM {}.{} WHERE {} GROUP BY {} HAVING (count(*) > 1) LIMIT 1",
        quote(&key.namespace)?,
        quote(&key.name)?,
        tests.join(" AND "),
        groups.join(", ")
    ))
}
