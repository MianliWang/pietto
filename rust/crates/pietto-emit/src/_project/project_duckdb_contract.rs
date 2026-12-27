//! Mirror of `pietto._project.project_duckdb_contract` (`src/pietto/_project/project_duckdb_contract.py`, 483 lines; Pietto 191f0eed).
//!
//! The DuckDB adapter's emission-contract reader (AD78.03): a `pietto.emission-contract.v1`
//! document read by the structural rules of project emission (the shared
//! `project_sql_emission_contract::bind_contract`), with the DuckDB target, scan and storage
//! values of docs/spec/duckdb-arrow-route-v1.md.

use std::sync::Arc;

use pietto_ast::ast_nodes::Ast;
use pietto_plan::_project::project_sql_plan_verification::ProjectSQLPlanVerification;
use pietto_plan::py::ProjectSQLPlanOrProjectSQLPlanUnavailable;
use pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence;
use pyvalue::json::{Key, Value};

use crate::_project::project_sql_emission_contract::{
    _error, _integer, _object, _text, InputError, MAX_INPUT_BYTES, Premise, bind_contract,
    bounded_domain, canonical_bytes, int_cmp, is_str, member, read_contract, str_of,
    trimmed_contract,
};
use crate::py::DuckDBContractOrList;

/// py: `_project/project_duckdb_contract.py:44`
pub const FAMILY: &str = "duckdb";

/// py: `_project/project_duckdb_contract.py:45`
pub const RELEASE: &str = "2.0.1";

/// py: `_project/project_duckdb_contract.py:46`
pub const SCAN: &str = "arrow_registration";

/// The limits of one `duckdb_arrow` attempt: the Arrow bytes of the captured columns, DuckDB's
/// `memory_limit` and its `threads`. A call may raise each up to its ceiling, which the receipt
/// of docs/spec/support-matrix-v1.md ran.
pub const INPUT_BYTES_DEFAULT: i64 = 1 << 30;
pub const INPUT_BYTES_CEILING: i64 = 16 << 30;
pub const MEMORY_BYTES_DEFAULT: i64 = 2 << 30;
pub const MEMORY_BYTES_CEILING: i64 = 32 << 30;
pub const THREADS_DEFAULT: i64 = 4;
pub const THREADS_CEILING: i64 = 16;

/// py: `_project/project_duckdb_contract.py:48`
pub const STORAGES: &[(&str, &[&str])] = &[
    ("arrow_int64", &["kind"]),
    ("arrow_bool", &["kind"]),
    ("arrow_string", &["kind"]),
    ("arrow_float64", &["kind"]),
    ("arrow_date32", &["kind"]),
    ("arrow_timestamp_us", &["kind"]),
    ("arrow_decimal128", &["kind", "precision", "scale"]),
    ("arrow_binary", &["kind"]),
    ("arrow_json_utf8", &["kind"]),
    ("arrow_uuid_fixed_size_binary_16", &["kind"]),
    ("arrow_timestamp_us_utc", &["kind"]),
];

/// py: `_project/project_duckdb_contract.py:60`
#[derive(Debug)]
pub struct DuckDBField {
    pub ordinal: i64,
    pub name: String,
    pub column: String,
    pub representation: Value,
}
impl PartialEq for DuckDBField {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for DuckDBField {}
impl std::hash::Hash for DuckDBField {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_duckdb_contract.py:68`
pub struct DuckDBSource {
    pub owner: Arc<ProjectDeclarationOccurrence>,
    pub selector: Value,
    pub namespace: String,
    pub name: String,
    pub fields: Vec<std::sync::Arc<crate::_project::project_duckdb_contract::DuckDBField>>,
}
impl PartialEq for DuckDBSource {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for DuckDBSource {}
impl std::hash::Hash for DuckDBSource {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl std::fmt::Debug for DuckDBSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DuckDBSource")
            .field("namespace", &self.namespace)
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

/// py: `_project/project_duckdb_contract.py:77`: a structurally valid DuckDB contract bound to
/// the current plan roots.
#[derive(Debug)]
pub struct DuckDBContract {
    pub release: String,
    pub normalized: Vec<u8>,
    pub environment: Vec<Value>,
    pub sources: Vec<std::sync::Arc<crate::_project::project_duckdb_contract::DuckDBSource>>,
    pub premises: Vec<std::sync::Arc<crate::_project::project_sql_emission_contract::Premise>>,
}
impl PartialEq for DuckDBContract {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for DuckDBContract {}
impl std::hash::Hash for DuckDBContract {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_duckdb_contract.py:87`: the JSON value, or the InputError the project
/// emission reader gives (its JSON step is the same).
pub fn _parsed(data: &[u8]) -> Result<Value, Arc<InputError>> {
    read_contract(data)
        .map(|(document, _)| document)
        .map_err(|message| {
            Arc::new(InputError {
                kind: "emission_contract_schema".to_owned(),
                message: message.into(),
                path: None,
            })
        })
}

/// py: `_project/project_duckdb_contract.py:149`
pub fn _representation(value: &Value, path: &str, errors: &mut Vec<Arc<InputError>>) -> bool {
    let Some(value) = _object(
        value,
        &["storage", "nullable", "domain"],
        Some(path),
        errors,
    ) else {
        return false;
    };
    let count = errors.len();
    let storage = member(value, "storage");
    let storage_path = format!("{path}/storage");
    let kind = match storage {
        Value::Object(items) => items
            .iter()
            .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some("kind")))
            .and_then(|(_, v)| str_of(v)),
        _ => None,
    };
    match kind.and_then(|k| STORAGES.iter().find(|(name, _)| *name == k)) {
        None => {
            let kinds: Vec<&str> = STORAGES.iter().map(|(k, _)| *k).collect();
            let message = format!("Storage kind must be one of: {}.", kinds.join(", "));
            _error(errors, Some(&storage_path), &message, false);
        }
        Some((_, keys)) => {
            if let Some(items) = _object(storage, keys, Some(&storage_path), errors)
                && keys.contains(&"precision")
            {
                let valid = match (member(items, "precision"), member(items, "scale")) {
                    (Value::Int(precision), Value::Int(scale)) => {
                        _integer(member(items, "precision"), 1)
                            && _integer(member(items, "scale"), 0)
                            && int_cmp(scale, precision).is_le()
                    }
                    _ => false,
                };
                if !valid {
                    _error(errors, Some(&storage_path), INVALID, false);
                }
            }
        }
    }
    let nullable = member(value, "nullable");
    if !matches!(nullable, Value::Bool(_)) && !is_str(nullable, "unknown") {
        _error(errors, Some(&format!("{path}/nullable")), INVALID, false);
    }
    bounded_domain(member(value, "domain"), &format!("{path}/domain"), errors);
    errors.len() == count
}

const INVALID: &str = "Invalid emission contract structure.";

/// py: `_project/project_duckdb_contract.py:178`: read `data` for the verified plan;
/// `read_sources_only` (compile_query) keeps, once the whole contract is valid and its premises
/// agree, only the sources the plan reads and the premises scoped to them or the statement, as
/// the project emission reader does.
pub fn read_duckdb_contract(
    ast: &Ast,
    verification: &Arc<ProjectSQLPlanVerification>,
    data: &[u8],
    read_sources_only: bool,
) -> DuckDBContractOrList {
    let refused = |error: Arc<InputError>| DuckDBContractOrList::List(vec![error]);
    if data.len() as i64 > MAX_INPUT_BYTES {
        return refused(Arc::new(InputError {
            kind: "emission_contract_schema".to_owned(),
            message: "Emission input byte limit or type is invalid.".into(),
            path: None,
        }));
    }
    let document = match _parsed(data) {
        Ok(document) => document,
        Err(error) => return refused(error),
    };
    let mut errors: Vec<Arc<InputError>> = Vec::new();
    let top = ["format", "target", "sources", "environment"];
    let Some(doc) = _object(&document, &top, None, &mut errors) else {
        return DuckDBContractOrList::List(errors);
    };
    if !is_str(member(doc, "format"), "pietto.emission-contract.v1") {
        _error(&mut errors, Some("format"), INVALID, false);
    }
    let target = _object(
        member(doc, "target"),
        &["family", "release"],
        Some("target"),
        &mut errors,
    );
    if let Some(target) = target {
        if !is_str(member(target, "family"), FAMILY) {
            _error(&mut errors, Some("target/family"), INVALID, false);
        }
        let release = member(target, "release");
        let stripped =
            |r: &str| r.trim_matches(|c: char| pyvalue::unicode::is_space(u32::from(c))) == r;
        if !_text(release) || !str_of(release).is_some_and(stripped) {
            _error(&mut errors, Some("target/release"), INVALID, false);
        }
    }
    let plan = match &verification.plan {
        ProjectSQLPlanOrProjectSQLPlanUnavailable::ProjectSQLPlan(plan) => Some(plan.clone()),
        _ => None,
    };
    let binding = bind_contract(
        ast,
        verification,
        plan.as_deref(),
        doc,
        SCAN,
        _representation,
        |index, raw_field, _field| {
            Arc::new(DuckDBField {
                ordinal: index as i64,
                name: str_of(member(raw_field, "name"))
                    .expect("checked")
                    .to_owned(),
                column: str_of(member(raw_field, "column"))
                    .expect("checked")
                    .to_owned(),
                representation: member(raw_field, "representation").clone(),
            })
        },
        &mut errors,
    );
    if !errors.is_empty() {
        return DuckDBContractOrList::List(errors);
    }
    let target = target.expect("checked");
    let contract = Arc::new(DuckDBContract {
        release: str_of(member(target, "release"))
            .expect("checked")
            .to_owned(),
        normalized: canonical_bytes(&document),
        environment: binding.environment.to_vec(),
        sources: binding
            .sources
            .iter()
            .map(|s| {
                Arc::new(DuckDBSource {
                    owner: s.owner.clone(),
                    selector: s.selector.clone(),
                    namespace: s.namespace.clone(),
                    name: s.name.clone(),
                    fields: s.fields.clone(),
                })
            })
            .collect(),
        premises: binding.premises.clone(),
    });
    let Some(plan) = plan else {
        return DuckDBContractOrList::DuckDBContract(contract);
    };
    if !read_sources_only || !conflicts(&contract.premises).is_empty() {
        return DuckDBContractOrList::DuckDBContract(contract);
    }
    let read: std::collections::HashSet<*const ProjectDeclarationOccurrence> = plan
        .sources
        .iter()
        .map(|b| Arc::as_ptr(&b.source.owner()))
        .collect();
    let trimmed = trimmed_contract(&document, &binding, &read);
    read_duckdb_contract(ast, verification, &canonical_bytes(&trimmed), false)
}

/// A premise's scope identity and key.
type ScopeKey<'a> = ((usize, usize), &'a str);

/// py: `_project/project_duckdb_contract.py:465`: each later declaration of a key in one scope
/// whose value differs from an earlier one (rule 1).
pub fn conflicts(premises: &[Arc<Premise>]) -> Vec<Arc<Premise>> {
    let mut result = Vec::new();
    let mut prior: indexmap::IndexMap<ScopeKey<'_>, Vec<&Arc<Premise>>> = indexmap::IndexMap::new();
    for premise in premises {
        let bucket = prior
            .entry((premise.scope.key(), premise.key.as_str()))
            .or_default();
        if bucket.iter().any(|p| p.value != premise.value) {
            result.push(premise.clone());
        }
        bucket.push(premise);
    }
    result
}
