//! Mirror of `pietto._project.project_sqlite_contract` (`src/pietto/_project/project_sqlite_contract.py`, 466 lines; Pietto 191f0eed).
//!
//! The SQLite adapter's emission-contract reader (AD78.03, PL.47): a `pietto.emission-contract.v1`
//! document read by the structural rules of project emission (the shared
//! `project_sql_emission_contract::bind_contract`), with the SQLite target, scan and storage
//! values of docs/spec/sqlite-project-v1.md.

use std::sync::Arc;

use pietto_ast::ast_nodes::Ast;
use pietto_plan::_project::project_sql_plan_verification::ProjectSQLPlanVerification;
use pietto_plan::py::ProjectSQLPlanOrProjectSQLPlanUnavailable;
use pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence;
use pyvalue::json::{Key, Value};

use crate::_project::project_sql_emission_contract::{
    _error, _object, _text, InputError, MAX_INPUT_BYTES, Premise, bind_contract, bounded_domain,
    canonical_bytes, is_str, member, read_contract, str_of, trimmed_contract,
};
use crate::py::SQLiteContractOrList;

/// py: `_project/project_sqlite_contract.py:44`
pub const FAMILY: &str = "sqlite";
/// py: `_project/project_sqlite_contract.py:45`
pub const RELEASE: &str = "3.53.1";
/// py: `_project/project_sqlite_contract.py:46`
pub const SCAN: &str = "relation_rows";
/// py: `_project/project_sqlite_contract.py:47`
pub const STORAGES: &[&str] = &[
    "sqlite_integer",
    "sqlite_bool01",
    "sqlite_text",
    "sqlite_real",
    "sqlite_blob",
    "sqlite_date_text",
    "sqlite_timestamp_text_us",
    "sqlite_uuid_blob",
    "sqlite_decimal_integer",
    "sqlite_decimal_text",
    "sqlite_decimal_real",
    "sqlite_instant_text_us",
    "sqlite_instant_integer_us",
];
/// py: `_project/project_sqlite_contract.py:51`
#[derive(Debug)]
pub struct SQLiteField {
    pub ordinal: i64,
    pub name: String,
    pub column: String,
    pub representation: Value,
}
impl PartialEq for SQLiteField {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for SQLiteField {}
impl std::hash::Hash for SQLiteField {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sqlite_contract.py:59`
pub struct SQLiteSource {
    pub owner: Arc<ProjectDeclarationOccurrence>,
    pub selector: Value,
    pub namespace: String,
    pub name: String,
    pub fields: Vec<std::sync::Arc<crate::_project::project_sqlite_contract::SQLiteField>>,
}
impl PartialEq for SQLiteSource {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for SQLiteSource {}
impl std::hash::Hash for SQLiteSource {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl std::fmt::Debug for SQLiteSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SQLiteSource")
            .field("namespace", &self.namespace)
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

/// py: `_project/project_sqlite_contract.py:68`: a structurally valid SQLite contract bound to
/// the current plan roots.
#[derive(Debug)]
pub struct SQLiteContract {
    pub release: String,
    pub normalized: Vec<u8>,
    pub environment: Vec<Value>,
    pub sources: Vec<std::sync::Arc<crate::_project::project_sqlite_contract::SQLiteSource>>,
    pub premises: Vec<std::sync::Arc<crate::_project::project_sql_emission_contract::Premise>>,
}
impl PartialEq for SQLiteContract {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for SQLiteContract {}
impl std::hash::Hash for SQLiteContract {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sqlite_contract.py:78`: the JSON value, or the InputError the project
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

/// py: `_project/project_sqlite_contract.py:140`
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
    if kind.is_some_and(|k| STORAGES.contains(&k)) {
        _object(storage, &["kind"], Some(&storage_path), errors);
    } else {
        let message = format!("Storage kind must be one of: {}.", STORAGES.join(", "));
        _error(errors, Some(&storage_path), &message, false);
    }
    let nullable = member(value, "nullable");
    if !matches!(nullable, Value::Bool(_)) && !is_str(nullable, "unknown") {
        _error(errors, Some(&format!("{path}/nullable")), INVALID, false);
    }
    bounded_domain(member(value, "domain"), &format!("{path}/domain"), errors);
    errors.len() == count
}

const INVALID: &str = "Invalid emission contract structure.";

/// py: `_project/project_sqlite_contract.py:161`: read `data` for the verified plan;
/// `read_sources_only` (compile_query) keeps, once the whole contract is valid and its premises
/// agree, only the sources the plan reads and the premises scoped to them or the statement, as
/// the project emission reader does.
pub fn read_sqlite_contract(
    ast: &Ast,
    verification: &Arc<ProjectSQLPlanVerification>,
    data: &[u8],
    read_sources_only: bool,
) -> SQLiteContractOrList {
    let refused = |error: Arc<InputError>| SQLiteContractOrList::List(vec![error]);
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
        return SQLiteContractOrList::List(errors);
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
            Arc::new(SQLiteField {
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
        return SQLiteContractOrList::List(errors);
    }
    let target = target.expect("checked");
    let contract = Arc::new(SQLiteContract {
        release: str_of(member(target, "release"))
            .expect("checked")
            .to_owned(),
        normalized: canonical_bytes(&document),
        environment: binding.environment.to_vec(),
        sources: binding
            .sources
            .iter()
            .map(|s| {
                Arc::new(SQLiteSource {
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
        return SQLiteContractOrList::SQLiteContract(contract);
    };
    if !read_sources_only || !conflicts(&contract.premises).is_empty() {
        return SQLiteContractOrList::SQLiteContract(contract);
    }
    let read: std::collections::HashSet<*const ProjectDeclarationOccurrence> = plan
        .sources
        .iter()
        .map(|b| Arc::as_ptr(&b.source.owner()))
        .collect();
    let trimmed = trimmed_contract(&document, &binding, &read);
    read_sqlite_contract(ast, verification, &canonical_bytes(&trimmed), false)
}

/// A premise's scope identity and key.
type ScopeKey<'a> = ((usize, usize), &'a str);

/// py: `_project/project_sqlite_contract.py:448`: each later declaration of a key in one scope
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
