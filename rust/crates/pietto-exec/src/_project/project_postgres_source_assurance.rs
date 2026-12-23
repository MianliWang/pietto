//! Mirror of `pietto._project.project_postgres_source_assurance` (`src/pietto/_project/project_postgres_source_assurance.py`, 549 lines; Pietto 191f0eed).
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

use pietto_plan::_project::project_sql_emission_parameters::PyValue;

use pietto_drivers::Value as DriverValue;
use pietto_plan::_project::project_sql_plan::Raised;
use pyvalue::{PyInt, PyStr};

use crate::_project::project_execution::{
    CompiledOwner, ExecutionError, ExecutionRequest, PostgresPremise, postgres_source_premise,
    verify_compiled_owner, verify_postgres_adbc_deployment,
};
use crate::_project::project_execution_postgres::{
    OwnerError, PostgresCatalogReply, PostgresExecution, catalog_value,
};
use crate::_project::project_execution_postgres_adbc::PostgresADBCExecution;
use crate::_project::project_execution_postgres_adbc_native::NativeReply;
use crate::_project::project_execution_source::{
    RetainedSourceRequirement, requires_temporal_uuid_catalog,
    verify_temporal_uuid_catalog as verify_fields,
};
use crate::_project::project_postgres_source_assurance_verification::{
    CatalogPath, VerifyError, verify_catalog,
};
use crate::py::ArtifactFields;

/// py: `_project/project_postgres_source_assurance.py:20`
pub const MAX_OBJECTS: i64 = 128;

/// py: `_project/project_postgres_source_assurance.py:21`
pub const MAX_NODES: i64 = 32768;

/// py: `_project/project_postgres_source_assurance.py:22`
pub const MAX_DEPTH: i64 = 64;

/// py: `_project/project_postgres_source_assurance.py:23`
pub const MAX_CATALOG_BYTES: i64 = 8 * 1024 * 1024;

/// One value of a `nodeToString` tree as `parse_native` reads it: `<>` is `None`, `(..)` and
/// `[..]` are tuples, and a `:constvalue` integer with its bytes is the tuple
/// `("datum", n, (byte, ...))`, as in Python (a list spelled that way is the same value).
#[derive(Debug, Clone, Eq)]
pub enum Native {
    None,
    Bool(bool),
    /// At most 20 characters (`-?[0-9]+`), so it can pass `i64`.
    Int(i128),
    Str(String),
    List(Vec<Native>),
    Node(Arc<Node>),
}

/// Python `==`: `True == 1`, tuples item by item, nodes by value.
impl PartialEq for Native {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::None, Self::None) => true,
            (Self::Bool(a), Self::Bool(b)) => a == b,
            (Self::Int(a), Self::Int(b)) => a == b,
            (Self::Bool(a), Self::Int(b)) | (Self::Int(b), Self::Bool(a)) => i128::from(*a) == *b,
            (Self::Str(a), Self::Str(b)) => a == b,
            (Self::List(a), Self::List(b)) => a == b,
            (Self::Node(a), Self::Node(b)) => a == b,
            _ => false,
        }
    }
}

/// py: `_project/project_postgres_source_assurance.py:27`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    pub tag: String,
    pub fields: Vec<(String, Native)>,
}
impl Node {
    /// py: line 31
    ///
    /// # Errors
    /// `POSTGRES_SOURCE_NODE_FIELD` for a missing field.
    pub fn get(&self, key: &str) -> Result<&Native, ExecutionError> {
        self.fields
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value)
            .ok_or_else(|| ExecutionError::new("POSTGRES_SOURCE_NODE_FIELD"))
    }
}

fn bracket(c: char) -> bool {
    matches!(c, '{' | '}' | '(' | ')' | '[' | ']')
}

/// `re.findall(r"(?:\\.|[^\s{}()\[\]])+|[{}()\[\]]", text)`.
fn tokenize(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let space = |c: char| pyvalue::unicode::is_re_space(c as u32);
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if bracket(c) {
            tokens.push(c.to_string());
            i += 1;
            continue;
        }
        if space(c) {
            i += 1;
            continue;
        }
        let start = i;
        while i < chars.len() {
            if chars[i] == '\\' && chars.get(i + 1).is_some_and(|&n| n != '\n') {
                i += 2;
            } else if !space(chars[i]) && !bracket(chars[i]) {
                i += 1;
            } else {
                break;
            }
        }
        tokens.push(chars[start..i].iter().collect());
    }
    tokens
}

/// `re.fullmatch(r"[A-Z][A-Z0-9_]*", token)`.
fn is_tag(token: &str) -> bool {
    let mut chars = token.chars();
    chars.next().is_some_and(|c| c.is_ascii_uppercase())
        && chars.all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

/// `re.fullmatch(r":[A-Za-z][A-Za-z0-9_]*", token)`.
fn is_field(token: &str) -> bool {
    let mut chars = token.chars();
    chars.next() == Some(':')
        && chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// `re.fullmatch(r"-?[0-9]+", token)`.
fn is_integer(token: &str) -> bool {
    let digits = token.strip_prefix('-').unwrap_or(token);
    !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())
}

/// `re.sub(r"\\(.)", r"\1", token)`.
fn unescape(token: &str) -> String {
    let mut out = String::with_capacity(token.len());
    let mut chars = token.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' && chars.peek().is_some_and(|&n| n != '\n') {
            out.extend(chars.next());
        } else {
            out.push(c);
        }
    }
    out
}

struct NativeParser {
    tokens: Vec<String>,
    index: usize,
    count: i64,
}

impl NativeParser {
    fn peek_is(&self, text: &str) -> bool {
        self.tokens.get(self.index).is_some_and(|t| t == text)
    }

    fn take(&mut self, depth: i64) -> Result<Native, ExecutionError> {
        let fail = |code: &str| Err(ExecutionError::new(code));
        if depth > MAX_DEPTH || self.count >= MAX_NODES {
            return fail("POSTGRES_SOURCE_RESOURCE_LIMIT");
        }
        let Some(token) = self.tokens.get(self.index).cloned() else {
            return fail("POSTGRES_SOURCE_NODE_TRUNCATED");
        };
        self.index += 1;
        self.count += 1;
        if token == "{" {
            let Some(tag) = self.tokens.get(self.index).filter(|t| is_tag(t)).cloned() else {
                return fail("POSTGRES_SOURCE_NODE_TAG");
            };
            self.index += 1;
            let mut fields: Vec<(String, Native)> = Vec::new();
            while self.index < self.tokens.len() && !self.peek_is("}") {
                let key = self.tokens[self.index].clone();
                if !is_field(&key) {
                    return fail("POSTGRES_SOURCE_NODE_FIELD");
                }
                self.index += 1;
                let mut value = self.take(depth + 1)?;
                if key == ":constvalue"
                    && let Native::Int(length) = value
                {
                    if !self.peek_is("[") {
                        return fail("POSTGRES_SOURCE_CONST_DATUM");
                    }
                    let bytes = self.take(depth + 1)?;
                    value = Native::List(vec![
                        Native::Str("datum".to_owned()),
                        Native::Int(length),
                        bytes,
                    ]);
                }
                if fields.iter().any(|(name, _)| *name == key[1..]) {
                    return fail("POSTGRES_SOURCE_NODE_DUPLICATE");
                }
                fields.push((key[1..].to_owned(), value));
            }
            if self.index >= self.tokens.len() {
                return fail("POSTGRES_SOURCE_NODE_TRUNCATED");
            }
            self.index += 1;
            return Ok(Native::Node(Arc::new(Node { tag, fields })));
        }
        if token == "(" || token == "[" {
            let close = if token == "(" { ")" } else { "]" };
            let mut items = Vec::new();
            while self.index < self.tokens.len() && !self.peek_is(close) {
                items.push(self.take(depth + 1)?);
            }
            if self.index >= self.tokens.len() {
                return fail("POSTGRES_SOURCE_NODE_TRUNCATED");
            }
            self.index += 1;
            if token == "["
                && items
                    .iter()
                    .any(|v| !matches!(v, Native::Int(n) if (-128..=255).contains(n)))
            {
                return fail("POSTGRES_SOURCE_CONST_DATUM");
            }
            return Ok(Native::List(items));
        }
        if ["}", ")", "]"].contains(&token.as_str()) || token.starts_with(':') {
            return fail("POSTGRES_SOURCE_NODE_SYNTAX");
        }
        if token == "<>" {
            return Ok(Native::None);
        }
        if token == "true" || token == "false" {
            return Ok(Native::Bool(token == "true"));
        }
        if is_integer(&token) {
            if token.chars().count() > 20 {
                return fail("POSTGRES_SOURCE_RESOURCE_LIMIT");
            }
            return Ok(Native::Int(token.parse().expect("at most 20 characters")));
        }
        Ok(Native::Str(unescape(&token)))
    }
}

/// py: `_project/project_postgres_source_assurance.py:38`
///
/// Read nodeToString's escaped tokens, lists and binary Const datums only.
///
/// # Errors
/// The oracle's `ExecutionError` categories.
pub fn parse_native(text: &str) -> Result<Native, ExecutionError> {
    if text.len() as i64 > MAX_CATALOG_BYTES {
        return Err(ExecutionError::new("POSTGRES_SOURCE_RESOURCE_LIMIT"));
    }
    let tokens = tokenize(text);
    if tokens.len() as i64 > MAX_NODES * 32 {
        return Err(ExecutionError::new("POSTGRES_SOURCE_RESOURCE_LIMIT"));
    }
    let mut parser = NativeParser {
        tokens,
        index: 0,
        count: 0,
    };
    let result = parser.take(0)?;
    if parser.index != parser.tokens.len() {
        return Err(ExecutionError::new("POSTGRES_SOURCE_NODE_TRAILING"));
    }
    Ok(result)
}

/// One step of a `nodes` path: a field name or a tuple index.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Step {
    Field(String),
    Index(i64),
}

/// py: `_project/project_postgres_source_assurance.py:112`
///
/// Every node of `value` in pre-order with its path.
#[must_use]
pub fn nodes(value: &Native, path: &[Step]) -> Vec<(Vec<Step>, Arc<Node>)> {
    fn walk(value: &Native, path: &mut Vec<Step>, out: &mut Vec<(Vec<Step>, Arc<Node>)>) {
        match value {
            Native::Node(node) => {
                out.push((path.clone(), node.clone()));
                for (key, child) in &node.fields {
                    path.push(Step::Field(key.clone()));
                    walk(child, path, out);
                    path.pop();
                }
            }
            Native::List(items) => {
                for (i, child) in items.iter().enumerate() {
                    path.push(Step::Index(i as i64));
                    walk(child, path, out);
                    path.pop();
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(value, &mut path.to_vec(), &mut out);
    out
}

/// py: `_project/project_postgres_source_assurance.py:122`
pub const RESOLVE_SQL: &str = "SELECT c.oid::bigint FROM pg_catalog.pg_class c JOIN pg_catalog.pg_namespace n ON n.oid=c.relnamespace WHERE n.nspname=$1 AND c.relname=$2";

/// py: `_project/project_postgres_source_assurance.py:123`
pub const RELATION_SQL: &str = "SELECT c.oid::bigint,n.nspname::text,c.relname::text,c.relkind::text,c.relpersistence::text,c.relowner::bigint,c.relrowsecurity,c.relforcerowsecurity,c.reloptions::text,c.relam::bigint,a.amname::text,a.amhandler::bigint,EXISTS(SELECT 1 FROM pg_catalog.pg_depend d WHERE d.classid='pg_catalog.pg_class'::regclass AND d.objid=c.oid AND d.deptype='e') FROM pg_catalog.pg_class c JOIN pg_catalog.pg_namespace n ON n.oid=c.relnamespace LEFT JOIN pg_catalog.pg_am a ON a.oid=c.relam WHERE c.oid=$1::oid";

/// py: `_project/project_postgres_source_assurance.py:124`
pub const ATTR_SQL: &str = "SELECT a.attnum::integer,a.attname::text,a.atttypid::bigint,a.attcollation::bigint,a.attgenerated::text,CASE WHEN a.attgenerated='v' THEN d.adbin::text ELSE NULL END FROM pg_catalog.pg_attribute a LEFT JOIN pg_catalog.pg_attrdef d ON d.adrelid=a.attrelid AND d.adnum=a.attnum WHERE a.attrelid=$1::oid AND a.attnum>0 AND NOT a.attisdropped ORDER BY a.attnum";

/// py: `_project/project_postgres_source_assurance.py:125`
pub const TEMPORAL_ATTR_SQL: &str = "SELECT a.attname::text,a.atttypid::bigint,a.atttypmod::integer FROM pg_catalog.pg_attribute a WHERE a.attrelid=$1::oid AND a.attnum>0 AND NOT a.attisdropped ORDER BY a.attnum";

/// py: `_project/project_postgres_source_assurance.py:126`
pub const CHILDREN_SQL: &str = "SELECT inhrelid::bigint,inhseqno::integer,inhdetachpending FROM pg_catalog.pg_inherits WHERE inhparent=$1::oid ORDER BY inhseqno,inhrelid";

/// py: `_project/project_postgres_source_assurance.py:127`
pub const REWRITE_SQL: &str = "SELECT oid::bigint,rulename::text,ev_type::text,is_instead,ev_qual::text,ev_action::text FROM pg_catalog.pg_rewrite WHERE ev_class=$1::oid AND ev_type='1' ORDER BY oid";

/// py: `_project/project_postgres_source_assurance.py:128`
pub const PROC_SQL: &str = "SELECT p.oid::bigint,n.nspname::text,p.proname::text,l.lanname::text,p.prosrc,p.probin,p.proargtypes::text,p.prorettype::bigint,p.provolatile::text,p.prosecdef,p.prokind::text,p.proretset,p.proconfig::text,p.provariadic::bigint,EXISTS(SELECT 1 FROM pg_catalog.pg_depend d WHERE d.classid='pg_catalog.pg_proc'::regclass AND d.objid=p.oid AND d.deptype='e') FROM pg_catalog.pg_proc p JOIN pg_catalog.pg_namespace n ON n.oid=p.pronamespace JOIN pg_catalog.pg_language l ON l.oid=p.prolang WHERE p.oid=$1::oid";

/// py: `_project/project_postgres_source_assurance.py:129`
pub const TYPE_SQL: &str = "SELECT t.oid::bigint,n.nspname::text,t.typname::text,t.typtype::text,t.typbasetype::bigint,t.typelem::bigint,t.typinput::bigint,t.typoutput::bigint,t.typreceive::bigint,t.typsend::bigint,EXISTS(SELECT 1 FROM pg_catalog.pg_depend d WHERE d.classid='pg_catalog.pg_type'::regclass AND d.objid=t.oid AND d.deptype='e') FROM pg_catalog.pg_type t JOIN pg_catalog.pg_namespace n ON n.oid=t.typnamespace WHERE t.oid=$1::oid";

/// py: `_project/project_postgres_source_assurance.py:130`
pub const OP_SQL: &str = "SELECT o.oid::bigint,n.nspname::text,o.oprname::text,o.oprleft::bigint,o.oprright::bigint,o.oprresult::bigint,o.oprcode::bigint,EXISTS(SELECT 1 FROM pg_catalog.pg_depend d WHERE d.classid='pg_catalog.pg_operator'::regclass AND d.objid=o.oid AND d.deptype='e') FROM pg_catalog.pg_operator o JOIN pg_catalog.pg_namespace n ON n.oid=o.oprnamespace WHERE o.oid=$1::oid";

/// py: `_project/project_postgres_source_assurance.py:131`
pub const COLLATION_SQL: &str = "SELECT c.oid::bigint,n.nspname::text,c.collname::text,c.collprovider::text,c.collisdeterministic,c.collencoding,EXISTS(SELECT 1 FROM pg_catalog.pg_depend d WHERE d.classid='pg_catalog.pg_collation'::regclass AND d.objid=c.oid AND d.deptype='e') FROM pg_catalog.pg_collation c JOIN pg_catalog.pg_namespace n ON n.oid=c.collnamespace WHERE c.oid=$1::oid";

/// py: `_project/project_postgres_source_assurance.py:132`
pub const ROLE_SQL: &str = "SELECT oid::bigint,rolname::text,rolsuper,rolinherit,rolbypassrls FROM pg_catalog.pg_roles WHERE oid=$1::oid";

/// py: `_project/project_postgres_source_assurance.py:133`
pub const MEMBERS_SQL: &str = "SELECT roleid::bigint,member::bigint,grantor::bigint,admin_option,inherit_option,set_option FROM pg_catalog.pg_auth_members WHERE member=$1::oid ORDER BY roleid,grantor";

/// py: `_project/project_postgres_source_assurance.py:134`
pub const SQL: &[(&str, &str)] = &[
    ("members", MEMBERS_SQL),
    ("resolve", RESOLVE_SQL),
    ("relation", RELATION_SQL),
    ("attributes", ATTR_SQL),
    ("temporal_attributes", TEMPORAL_ATTR_SQL),
    ("children", CHILDREN_SQL),
    ("rewrite", REWRITE_SQL),
    ("function", PROC_SQL),
    ("type", TYPE_SQL),
    ("operator", OP_SQL),
    ("collation", COLLATION_SQL),
    ("role", ROLE_SQL),
];

/// `SQL[kind]`.
#[must_use]
pub fn sql_of(kind: &str) -> Option<&'static str> {
    SQL.iter().find(|(k, _)| *k == kind).map(|(_, sql)| *sql)
}

/// py: `_project/project_postgres_source_assurance.py:151`
#[derive(Debug, Clone)]
pub struct CatalogReply {
    pub kind: String,
    pub arguments: Vec<PyValue>,
    pub rows: Vec<Vec<PyValue>>,
    pub native: CatalogNative,
}

/// The native evidence of a reply: ADBC's or Psycopg's (`NativeReply | PostgresCatalogReply`).
#[derive(Debug, Clone)]
pub enum CatalogNative {
    Native(Arc<NativeReply>),
    Catalog(Arc<PostgresCatalogReply>),
}
impl CatalogNative {
    #[must_use]
    pub fn sql(&self) -> &[u8] {
        match self {
            Self::Native(r) => &r.sql,
            Self::Catalog(r) => &r.sql,
        }
    }
    #[must_use]
    pub fn arguments(&self) -> &[PyValue] {
        match self {
            Self::Native(r) => &r.arguments,
            Self::Catalog(r) => &r.arguments,
        }
    }
    #[must_use]
    pub fn rows(&self) -> &[Vec<PyValue>] {
        match self {
            Self::Native(r) => &r.rows,
            Self::Catalog(r) => &r.rows,
        }
    }
    #[must_use]
    pub fn terminal(&self) -> &str {
        match self {
            Self::Native(r) => &r.terminal,
            Self::Catalog(r) => &r.terminal,
        }
    }
}

/// py: `_project/project_postgres_source_assurance.py:158`
/// Source roots first; retained registries stay separate roots. (Python's tuple-type check is
/// the slices' type here.)
#[must_use]
pub fn qualification_roots(
    sources: &[Arc<pietto_emit::_project::project_sql_emission_contract::BoundSource>],
    requirements: &[Arc<crate::_project::project_execution_source::RetainedSourceRequirement>],
) -> Vec<(String, String)> {
    sources
        .iter()
        .map(|s| (s.namespace.clone(), s.name.clone()))
        .chain(
            requirements
                .iter()
                .map(|r| (r.registry_namespace.clone(), r.registry_name.clone())),
        )
        .collect()
}

/// The two PostgreSQL owners Python's qualification admits (`type(owner) in
/// (PostgresADBCExecution, PostgresExecution)`): what qualification reads and writes of them.
pub trait QualifiedOwner: CompiledOwner + Sized {
    /// The owner's identity (Python's `is` of the owner object).
    fn owner_id(&self) -> u64;
    /// `owner.request`.
    fn owner_request(&self) -> &Arc<ExecutionRequest>;
    /// `owner.requirements`.
    fn owner_requirements(&self) -> &[Arc<RetainedSourceRequirement>];
    /// `owner._qualification` (and `_owned_qualification`).
    fn owner_qualification(&self) -> Option<&Arc<SourceQualification>>;
    /// `owner._qualification = owner._owned_qualification = qualification`.
    fn set_qualification(&mut self, qualification: Arc<SourceQualification>);
    /// py: line 168 (`qualification_context`'s branch per owner class).
    ///
    /// # Errors
    /// `POSTGRES_SOURCE_PROFILE_REQUIRED`, `POSTGRES_SOURCE_CONTEXT_REQUIRED`.
    fn qualification_context(&self) -> Result<Vec<DriverValue>, ExecutionError>;
    /// `owner._checkpoint()`.
    ///
    /// # Errors
    /// The owner's.
    fn checkpoint(&self) -> Result<(), OwnerError>;
    /// `owner._check_connection()`.
    ///
    /// # Errors
    /// The owner's.
    fn check_connection(&self) -> Result<(), OwnerError>;
    /// `owner._catalog_read(sql, arguments)`'s native reply.
    ///
    /// # Errors
    /// The owner's.
    fn catalog_read(
        &mut self,
        sql: &str,
        arguments: &[PyValue],
    ) -> Result<CatalogNative, OwnerError>;
    /// `owner._context_native`.
    fn context_native(&self) -> Option<CatalogNative>;
    /// Whether `native` is the owner's own on its owned connection (Python checks it for the
    /// Psycopg owner only: POSTGRES_SOURCE_NATIVE_OWNER).
    fn native_owned(&self, native: &CatalogNative) -> bool;
}

/// py: `_project/project_postgres_source_assurance.py:168`
///
/// # Errors
/// `POSTGRES_SOURCE_PROFILE_REQUIRED`, `POSTGRES_SOURCE_CONTEXT_REQUIRED`.
pub fn qualification_context<O: QualifiedOwner>(
    owner: &O,
) -> Result<Vec<DriverValue>, ExecutionError> {
    owner.qualification_context()
}

impl QualifiedOwner for PostgresExecution {
    fn owner_id(&self) -> u64 {
        self.id()
    }
    fn owner_request(&self) -> &Arc<ExecutionRequest> {
        &self.request
    }
    fn owner_requirements(&self) -> &[Arc<RetainedSourceRequirement>] {
        &self.requirements
    }
    fn owner_qualification(&self) -> Option<&Arc<SourceQualification>> {
        self._qualification.as_ref()
    }
    fn set_qualification(&mut self, qualification: Arc<SourceQualification>) {
        self._qualification = Some(qualification);
    }
    fn qualification_context(&self) -> Result<Vec<DriverValue>, ExecutionError> {
        if self.request.route != "postgres_rows" {
            return Err(ExecutionError::new("POSTGRES_SOURCE_PROFILE_REQUIRED"));
        }
        self._profile_context
            .clone()
            .ok_or_else(|| ExecutionError::new("POSTGRES_SOURCE_CONTEXT_REQUIRED"))
    }
    fn checkpoint(&self) -> Result<(), OwnerError> {
        self._checkpoint()
    }
    fn check_connection(&self) -> Result<(), OwnerError> {
        self._check_connection()
    }
    fn catalog_read(
        &mut self,
        sql: &str,
        arguments: &[PyValue],
    ) -> Result<CatalogNative, OwnerError> {
        let (_, _, native) = self._catalog_read(sql, arguments)?;
        Ok(CatalogNative::Catalog(native))
    }
    fn context_native(&self) -> Option<CatalogNative> {
        self._context_native.clone().map(CatalogNative::Catalog)
    }
    fn native_owned(&self, native: &CatalogNative) -> bool {
        let connection = self.connection();
        match native {
            CatalogNative::Catalog(native) => {
                native.owner == self.id()
                    && match (&native.connection, connection.as_ref()) {
                        (Some(identity), Some(connection)) => identity.is(connection),
                        (None, None) => true,
                        _ => false,
                    }
            }
            CatalogNative::Native(_) => false,
        }
    }
}

impl QualifiedOwner for PostgresADBCExecution {
    fn owner_id(&self) -> u64 {
        self.id()
    }
    fn owner_request(&self) -> &Arc<ExecutionRequest> {
        &self.request
    }
    fn owner_requirements(&self) -> &[Arc<RetainedSourceRequirement>] {
        &self.requirements
    }
    fn owner_qualification(&self) -> Option<&Arc<SourceQualification>> {
        self._qualification.as_ref()
    }
    fn set_qualification(&mut self, qualification: Arc<SourceQualification>) {
        self._qualification = Some(qualification);
    }
    fn qualification_context(&self) -> Result<Vec<DriverValue>, ExecutionError> {
        self.context
            .clone()
            .ok_or_else(|| ExecutionError::new("POSTGRES_SOURCE_CONTEXT_REQUIRED"))
    }
    fn checkpoint(&self) -> Result<(), OwnerError> {
        self._checkpoint()
    }
    fn check_connection(&self) -> Result<(), OwnerError> {
        self._check_connection(false).map(|_| ())
    }
    fn catalog_read(
        &mut self,
        sql: &str,
        arguments: &[PyValue],
    ) -> Result<CatalogNative, OwnerError> {
        let (_, _, native) = self._catalog_read(sql, arguments)?;
        Ok(CatalogNative::Native(native))
    }
    fn context_native(&self) -> Option<CatalogNative> {
        self._context_native.clone().map(CatalogNative::Native)
    }
    fn native_owned(&self, _native: &CatalogNative) -> bool {
        true
    }
}

/// py: `_project/project_postgres_source_assurance.py:183`
///
/// Python's `state` snapshot (`reply_state`, line 522) guards attribute mutation of the
/// qualification and its replies; an immutable `Arc` cannot suffer it, so neither is ported (a
/// reply's native is one of the two classes by its enum).
pub struct SourceQualification {
    /// The owner that qualified (`PostgresExecution::id`; Python's `owner`).
    pub owner: u64,
    pub request: Arc<ExecutionRequest>,
    pub context: Vec<DriverValue>,
    pub roots: Vec<(String, String)>,
    pub replies: Vec<CatalogReply>,
    pub paths: Vec<CatalogPath>,
    pub definition_stability: &'static str,
    pub premise_compliance: &'static str,
    pub native_lifetime_protection: &'static str,
    /// A statement reading no relation (a pure VALUES query) is qualified by its verified session
    /// context and pg_catalog premise only: it has no relation root and no relation catalog was
    /// checked.
    pub relation_roots: String,
    pub relation_catalog: String,
    /// A table function's identity is fixed by its schema-qualified, explicitly cast emission; no
    /// catalog check repeats it (D70.05).
    pub function_identity: String,
    pub function_catalog: String,
}
impl PartialEq for SourceQualification {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for SourceQualification {}
impl std::hash::Hash for SourceQualification {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl SourceQualification {
    /// The constructor with Python's `__post_init__` (line 204).
    #[must_use]
    pub fn new(
        owner: u64,
        request: Arc<ExecutionRequest>,
        context: Vec<DriverValue>,
        roots: Vec<(String, String)>,
        replies: Vec<CatalogReply>,
        paths: Vec<CatalogPath>,
    ) -> Self {
        let functions = _table_functions(Some(&request));
        Self {
            owner,
            context,
            relation_roots: _relation_roots(&roots),
            relation_catalog: _relation_catalog(&roots),
            function_identity: _function_identity(functions),
            function_catalog: _function_catalog(functions),
            request,
            roots,
            replies,
            paths,
            definition_stability: "EXPLICIT_MANAGED_DEPLOYMENT_PREMISE",
            premise_compliance: "NOT_INDEPENDENTLY_VERIFIED",
            native_lifetime_protection: "NOT_DEMONSTRATED",
        }
    }

    /// Whether a view or a generated column that the statement reads calls a function that can
    /// itself fail with SQLSTATE 22003 or 22012 ([`CORE`]'s Int arithmetic, narrowing and `abs`).
    #[must_use]
    pub fn computes_int(&self) -> bool {
        const RAISING: [&str; 11] = [
            "int8mi", "int84mi", "int8div", "int84div", "int8mod", "int4mod", "int84", "int82",
            "i4toi2", "int8abs", "int4abs",
        ];
        (self.replies.iter())
            .filter(|reply| reply.kind == "function")
            .flat_map(|reply| &reply.rows)
            .any(|row| {
                matches!(row.get(2), Some(PyValue::Str(name))
                    if name.as_str().is_some_and(|name| RAISING.contains(&name)))
            })
    }

    /// py: line 211
    ///
    /// # Errors
    /// `POSTGRES_SOURCE_QUALIFICATION_IDENTITY`, `qualification_context`'s, the owner's
    /// `_checkpoint`/`_check_connection`, `verify_postgres_adbc_deployment`'s,
    /// `POSTGRES_SOURCE_NATIVE_OWNER`, `verify_compiled_owner`'s.
    pub fn verify<O: QualifiedOwner>(&self, owner: &O) -> Result<(), OwnerError> {
        let identity = || ExecutionError::new("POSTGRES_SOURCE_QUALIFICATION_IDENTITY");
        let request = owner.owner_request();
        if self.owner != owner.owner_id()
            || !Arc::ptr_eq(&self.request, request)
            || !(owner.owner_qualification()).is_some_and(|q| std::ptr::eq(Arc::as_ptr(q), self))
            || owner.closed()
            || owner.transaction() != "OPEN"
            || self.context != qualification_context(owner)?
            || self.relation_roots != _relation_roots(&self.roots)
            || self.relation_catalog != _relation_catalog(&self.roots)
            || self.function_identity != _function_identity(_table_functions(Some(request)))
            || self.function_catalog != _function_catalog(_table_functions(Some(request)))
        {
            return Err(identity().into());
        }
        owner.checkpoint()?;
        owner.check_connection()?;
        verify_postgres_adbc_deployment(request)?;
        if !self.replies.iter().all(|r| owner.native_owned(&r.native)) {
            return Err(ExecutionError::new("POSTGRES_SOURCE_NATIVE_OWNER").into());
        }
        verify_compiled_owner(owner)?;
        Ok(())
    }
}

/// py: `_project/project_postgres_source_assurance.py:257`
pub fn _relation_roots(roots: &[(String, String)]) -> String {
    (if roots.is_empty() { "NONE" } else { "PRESENT" }).to_owned()
}

/// py: `_project/project_postgres_source_assurance.py:261`
pub fn _relation_catalog(roots: &[(String, String)]) -> String {
    (if roots.is_empty() {
        "NOT_CATALOG_CHECKED"
    } else {
        "CHECKED"
    })
    .to_owned()
}

/// py: `_project/project_postgres_source_assurance.py:265`
/// Whether the statement reads a table function: a compiled one by its records, an original one
/// by its verified plan. `verify()` compares this with the owner's own request, so a detached
/// record never passes.
pub fn _table_functions(request: Option<&ExecutionRequest>) -> bool {
    let Some(request) = request else {
        return false;
    };
    match request.artifact.fields() {
        ArtifactFields::Compiled(a) => a
            .request
            .verification
            .completed
            .root
            .records
            .keys()
            .any(|address| address.kind == "table_function"),
        // Python's `emission.plan` would raise this ValueError; an emitted artifact's request
        // always has a concrete plan.
        ArtifactFields::Project(a) => a
            .request
            .plan()
            .expect("a prepared emission has a concrete plan")
            .values_bodies
            .iter()
            .any(|body| body.function.is_some()),
    }
}

/// py: `_project/project_postgres_source_assurance.py:282`
pub fn _function_identity(functions: bool) -> String {
    (if functions {
        "FIXED_BY_QUALIFIED_EMISSION"
    } else {
        "NONE"
    })
    .to_owned()
}

/// py: `_project/project_postgres_source_assurance.py:286`
pub fn _function_catalog(functions: bool) -> String {
    (if functions {
        "NOT_CATALOG_CHECKED"
    } else {
        "NONE"
    })
    .to_owned()
}

/// A catalog cell as the parser's value (`_profile_read` admits only these four kinds).
fn cell(value: &PyValue) -> Native {
    match value {
        PyValue::Bool(b) => Native::Bool(*b),
        // A bigint or integer column: it fits.
        PyValue::Int(n) => Native::Int(n.decimal_unlimited().parse().unwrap_or_default()),
        // Catalog text is UTF-8 (the profile requires a UTF8 server encoding).
        PyValue::Str(s) => Native::Str(s.as_str().unwrap_or_default().to_owned()),
        _ => Native::None,
    }
}

/// A parsed or catalog value as a catalog statement argument (`_profile_read` refuses all but
/// int and str).
fn argument(value: &Native) -> PyValue {
    match value {
        Native::None => PyValue::None,
        Native::Bool(b) => PyValue::Bool(*b),
        Native::Int(n) => PyValue::Int(
            PyInt::from_decimal(*n < 0, &n.unsigned_abs().to_string()).expect("decimal digits"),
        ),
        Native::Str(s) => PyValue::Str(PyStr::from(s.as_str())),
        Native::List(_) | Native::Node(_) => PyValue::Other,
    }
}

/// Python truth of a parsed value (a `Node` is a plain object: true).
fn truthy(value: &Native) -> bool {
    match value {
        Native::None => false,
        Native::Bool(b) => *b,
        Native::Int(n) => *n != 0,
        Native::Str(s) => !s.is_empty(),
        Native::List(items) => !items.is_empty(),
        Native::Node(_) => true,
    }
}

/// `repr(rows)` of a catalog reply's tuple of tuples.
fn repr_rows(rows: &[Vec<PyValue>]) -> String {
    fn tuple(items: Vec<String>) -> String {
        let comma = if items.len() == 1 { "," } else { "" };
        "(".to_owned() + &items.join(", ") + comma + ")"
    }
    let value = |v: &PyValue| match v {
        PyValue::None => "None".to_owned(),
        PyValue::Bool(true) => "True".to_owned(),
        PyValue::Bool(false) => "False".to_owned(),
        PyValue::Int(n) => n.decimal_unlimited(),
        PyValue::Str(s) => pyvalue::repr::repr_str(s),
        _ => "...".to_owned(),
    };
    tuple(
        (rows.iter())
            .map(|row| tuple(row.iter().map(value).collect()))
            .collect(),
    )
}

/// Python `==` of two catalog argument tuples (int, str; `True == 1`).
fn same_arguments(a: &[PyValue], b: &[PyValue]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(a, b)| cell(a) == cell(b) && kind(a) == kind(b))
}

/// The equality class of a catalog argument (`cell` maps every other kind to None).
fn kind(value: &PyValue) -> u8 {
    match value {
        PyValue::None => 0,
        PyValue::Bool(_) | PyValue::Int(_) => 1,
        PyValue::Str(_) => 2,
        _ => 3,
    }
}

fn verify_error(error: VerifyError) -> OwnerError {
    match error {
        VerifyError::Execution(error) => error.into(),
        VerifyError::Value(error) => error.into(),
        VerifyError::Python(class) => Raised::new(class, "").into(),
    }
}

fn key_error(key: &str) -> OwnerError {
    Raised::new("KeyError", &format!("'{key}'")).into()
}

/// The discovery state of one `qualify_sources` call (Python's closure variables).
struct Discovery<'a, O: QualifiedOwner> {
    owner: &'a mut O,
    replies: Vec<CatalogReply>,
    cache: Vec<(&'static str, Vec<Native>, Vec<Vec<PyValue>>)>,
    active: Vec<Native>,
    visited: Vec<(Native, Native)>,
    catalog_bytes: usize,
    schemas: Vec<String>,
}

impl<O: QualifiedOwner> Discovery<'_, O> {
    fn cached(&self, kind: &str, arguments: &[Native]) -> Option<&Vec<Vec<PyValue>>> {
        (self.cache.iter())
            .find(|(k, a, _)| *k == kind && a.as_slice() == arguments)
            .map(|(_, _, rows)| rows)
    }

    fn count(&self, kind: &str) -> usize {
        self.cache.iter().filter(|(k, _, _)| *k == kind).count()
    }

    fn fetch(
        &mut self,
        kind: &'static str,
        arguments: Vec<Native>,
    ) -> Result<Vec<Vec<PyValue>>, OwnerError> {
        self.owner.checkpoint()?;
        if let Some(rows) = self.cached(kind, &arguments) {
            return Ok(rows.clone());
        }
        if self.cache.len() as i64 >= MAX_OBJECTS * 16 {
            return Err(resource().into());
        }
        let given: Vec<PyValue> = arguments.iter().map(argument).collect();
        let native = self
            .owner
            .catalog_read(sql_of(kind).unwrap_or_default(), &given)?;
        let rows = native.rows().to_vec();
        self.catalog_bytes += repr_rows(&rows).len();
        if self.catalog_bytes as i64
            > MAX_CATALOG_BYTES.min(self.owner.owner_request().limits.max_bytes)
        {
            return Err(resource().into());
        }
        self.replies.push(CatalogReply {
            kind: kind.to_owned(),
            arguments: given,
            rows: rows.clone(),
            native,
        });
        self.cache.push((kind, arguments, rows.clone()));
        Ok(rows)
    }

    fn one(&mut self, kind: &'static str, oid: &Native) -> Result<Vec<Native>, OwnerError> {
        let rows = self.fetch(kind, vec![oid.clone()])?;
        let [row] = &rows[..] else {
            return Err(ExecutionError::new("POSTGRES_SOURCE_CATALOG_REQUIRED").into());
        };
        Ok(row.iter().map(cell).collect())
    }

    fn role(&mut self, oid: &Native, depth: i64) -> Result<(), OwnerError> {
        if depth > MAX_DEPTH {
            return Err(resource().into());
        }
        if self.cached("role", std::slice::from_ref(oid)).is_some() {
            return Ok(());
        }
        if self.count("role") as i64 >= MAX_OBJECTS {
            return Err(resource().into());
        }
        self.one("role", oid)?;
        for member in self.fetch("members", vec![oid.clone()])? {
            self.role(&cell(&member[0]), depth + 1)?;
        }
        Ok(())
    }

    fn function(&mut self, oid: &Native) -> Result<(), OwnerError> {
        self.one("function", oid).map(drop)
    }

    fn typ(&mut self, oid: &Native) -> Result<(), OwnerError> {
        if self.cached("type", std::slice::from_ref(oid)).is_some() {
            return Ok(());
        }
        let row = self.one("type", oid)?;
        for function in &row[6..10] {
            if truthy(function) {
                self.function(function)?;
            }
        }
        Ok(())
    }

    fn expression(&mut self, text: &Native, depth: i64) -> Result<(), OwnerError> {
        let Native::Str(text) = text else {
            return Err(resource().into());
        };
        let tree = parse_native(text)?;
        for (_, node) in nodes(&tree, &[]) {
            let get = |key: &str| node.fields.iter().find(|(k, _)| k == key).map(|(_, v)| v);
            let field = |key: &str| get(key).ok_or_else(|| key_error(key));
            if node.tag == "RANGETBLENTRY" && get("rtekind").is_some_and(|v| *v == Native::Int(0)) {
                let relid = field("relid")?;
                let inh = field("inh")?;
                self.relation(relid, depth + 1, inh)?;
            }
            if ["OPEXPR", "DISTINCTEXPR", "NULLIFEXPR", "SCALARARRAYOPEXPR"]
                .contains(&node.tag.as_str())
            {
                let op = self.one("operator", field("opno")?)?;
                self.function(&op[6])?;
            }
            for key in ["funcid", "opfuncid"] {
                if let Some(oid) = get(key).filter(|v| truthy(v)) {
                    self.function(oid)?;
                }
            }
            for key in [
                "vartype",
                "consttype",
                "funcresulttype",
                "opresulttype",
                "resulttype",
                "type",
                "paramtype",
            ] {
                if let Some(oid) = get(key).filter(|v| truthy(v)) {
                    self.typ(oid)?;
                }
            }
            if node.tag == "SETOPERATIONSTMT" {
                for oid in tail(get("colTypes"))? {
                    self.typ(&oid)?;
                }
                for oid in tail(get("colCollations"))? {
                    if truthy(&oid) {
                        self.one("collation", &oid)?;
                    }
                }
            }
            for key in [
                "varcollid",
                "constcollid",
                "funccollid",
                "opcollid",
                "inputcollid",
                "resultcollid",
                "collOid",
            ] {
                if let Some(oid) = get(key).filter(|v| truthy(v)) {
                    self.one("collation", oid)?;
                }
            }
        }
        Ok(())
    }

    fn relation(&mut self, oid: &Native, depth: i64, inherit: &Native) -> Result<(), OwnerError> {
        if self.active.contains(oid) || depth > MAX_DEPTH {
            return Err(ExecutionError::new("POSTGRES_SOURCE_CYCLE_OR_DEPTH").into());
        }
        if (self.visited.iter()).any(|(o, i)| o == oid && i == inherit) {
            return Ok(());
        }
        if self.count("relation") as i64 >= MAX_OBJECTS {
            return Err(resource().into());
        }
        self.active.push(oid.clone());
        let row = self.one("relation", oid)?;
        if !matches!(&row[1], Native::Str(schema) if self.schemas.contains(schema)) {
            return Err(ExecutionError::new("POSTGRES_ADBC_DEPLOYMENT_PREMISE_SCOPE").into());
        }
        self.role(&row[5], 0)?;
        if truthy(&row[11]) {
            self.function(&row[11])?;
        }
        for attribute in self.fetch("attributes", vec![oid.clone()])? {
            let attribute: Vec<Native> = attribute.iter().map(cell).collect();
            self.typ(&attribute[2])?;
            if truthy(&attribute[3]) {
                self.one("collation", &attribute[3])?;
            }
            if attribute[5] != Native::None {
                self.expression(&attribute[5], depth)?;
            }
        }
        let children = self.fetch("children", vec![oid.clone()])?;
        if truthy(inherit) {
            for child in &children {
                self.relation(&cell(&child[0]), depth + 1, &Native::Bool(true))?;
            }
        }
        for rule in self.fetch("rewrite", vec![oid.clone()])? {
            self.expression(&cell(&rule[5]), depth)?;
        }
        if let Some(at) = self.active.iter().position(|o| o == oid) {
            self.active.remove(at);
        }
        self.visited.push((oid.clone(), inherit.clone()));
        Ok(())
    }
}

/// `(value or ())[1:]` of an OID list (`(o 23 25)`).
fn tail(value: Option<&Native>) -> Result<Vec<Native>, OwnerError> {
    Ok(match value {
        None => Vec::new(),
        Some(value) if !truthy(value) => Vec::new(),
        Some(Native::List(items)) => items[1..].to_vec(),
        Some(Native::Str(s)) => s
            .chars()
            .skip(1)
            .map(|c| Native::Str(c.to_string()))
            .collect(),
        Some(other) => {
            let name = match other {
                Native::Bool(_) => "bool",
                Native::Int(_) => "int",
                _ => "Node",
            };
            return Err(Raised::new(
                "TypeError",
                &format!("'{name}' object is not subscriptable"),
            )
            .into());
        }
    })
}

fn resource() -> ExecutionError {
    ExecutionError::new("POSTGRES_SOURCE_RESOURCE_LIMIT")
}

/// py: `_project/project_postgres_source_assurance.py:290`
///
/// Metadata discovery only. A separate checker decides admissibility.
///
/// # Errors
/// `verify_compiled_owner`'s, `verify_postgres_adbc_deployment`'s, `qualification_context`'s,
/// the owner's catalog read, `POSTGRES_SOURCE_RESOURCE_LIMIT`,
/// `POSTGRES_SOURCE_CATALOG_REQUIRED`, `POSTGRES_SOURCE_CYCLE_OR_DEPTH`,
/// `POSTGRES_ADBC_DEPLOYMENT_PREMISE_SCOPE`, `POSTGRES_SOURCE_PREMISE_REQUIRED`, `parse_native`'s,
/// `verify_catalog`'s, `SourceQualification::verify`'s.
pub fn qualify_sources<O: QualifiedOwner>(
    owner: &mut O,
) -> Result<Arc<SourceQualification>, OwnerError> {
    verify_compiled_owner(owner)?;
    verify_postgres_adbc_deployment(owner.owner_request())?;
    let context = qualification_context(owner)?;
    let request = owner.owner_request().clone();
    let sources = request.artifact.fields().sources().to_vec();
    let roots = qualification_roots(&sources, owner.owner_requirements());
    let context_cells: Vec<PyValue> = context.iter().map(catalog_value).collect();
    let mut d = Discovery {
        owner,
        replies: Vec::new(),
        cache: Vec::new(),
        active: Vec::new(),
        visited: Vec::new(),
        catalog_bytes: 0,
        schemas: Vec::new(),
    };
    d.role(&cell(&context_cells[4]), 0)?;
    let schemas = match postgres_source_premise(&request)? {
        Some(PostgresPremise::Postgres(premise)) => premise.schemas.clone(),
        Some(PostgresPremise::Adbc(premise)) => premise.schemas.clone(),
        None => return Err(ExecutionError::new("POSTGRES_SOURCE_PREMISE_REQUIRED").into()),
    };
    d.schemas = schemas.clone();
    let scope = || ExecutionError::new("POSTGRES_ADBC_DEPLOYMENT_PREMISE_SCOPE");
    if roots.is_empty() && !schemas.iter().any(|s| s == "pg_catalog") {
        return Err(scope().into());
    }
    let (mut root_oids, mut source_oids) = (Vec::new(), Vec::new());
    for (namespace, name) in &roots {
        if !schemas.contains(namespace) {
            return Err(scope().into());
        }
        let found = d.fetch(
            "resolve",
            vec![Native::Str(namespace.clone()), Native::Str(name.clone())],
        )?;
        let [row] = &found[..] else {
            return Err(ExecutionError::new("POSTGRES_SOURCE_CATALOG_REQUIRED").into());
        };
        let [oid] = &row[..] else {
            return Err(ExecutionError::new("POSTGRES_SOURCE_CATALOG_REQUIRED").into());
        };
        root_oids.push(oid.clone());
        if root_oids.len() <= sources.len() {
            source_oids.push(oid.clone());
        }
        d.relation(&cell(oid), 0, &Native::Bool(true))?;
    }
    for (source, oid) in sources.iter().zip(&source_oids) {
        if requires_temporal_uuid_catalog(source) {
            d.fetch("temporal_attributes", vec![cell(oid)])?;
        }
    }
    let Discovery { owner, replies, .. } = d;
    let context_native = owner.context_native();
    let paths = verify_catalog(
        &roots,
        &root_oids,
        &replies,
        &context_cells,
        &schemas,
        context_native.as_ref(),
        &sources,
    )
    .map_err(verify_error)?;
    let qualification = Arc::new(SourceQualification::new(
        owner.owner_id(),
        request,
        context,
        roots,
        replies,
        paths,
    ));
    owner.set_qualification(qualification.clone());
    qualification.verify(owner)?;
    Ok(qualification)
}

/// py: `_project/project_postgres_source_assurance.py:480`
///
/// Recheck Q3 source declarations from the bound native catalog replies.
///
/// # Errors
/// `SourceQualification::verify`'s, `POSTGRES_SOURCE_TEMPORAL_UUID_QUALIFICATION`.
pub fn verify_temporal_uuid_catalog<O: QualifiedOwner>(
    qualification: &SourceQualification,
    owner: &O,
) -> Result<(), OwnerError> {
    let refuse = || ExecutionError::new("POSTGRES_SOURCE_TEMPORAL_UUID_QUALIFICATION");
    qualification.verify(owner)?;
    let replies = &qualification.replies;
    let find = |kind: &str, arguments: &[PyValue]| {
        (replies.iter())
            .find(|r| r.kind == kind && same_arguments(&r.arguments, arguments))
            .map(|r| &r.rows)
    };
    // Python's dict of the replies by (kind, arguments) must lose none.
    let distinct = (replies.iter().enumerate()).all(|(i, r)| {
        !(replies[..i].iter())
            .any(|o| o.kind == r.kind && same_arguments(&o.arguments, &r.arguments))
    });
    if !distinct {
        return Err(refuse().into());
    }
    for source in qualification.request.artifact.fields().sources() {
        if !requires_temporal_uuid_catalog(source) {
            continue;
        }
        let root = [
            PyValue::Str(PyStr::from(source.namespace.as_str())),
            PyValue::Str(PyStr::from(source.name.as_str())),
        ];
        let oid = match find("resolve", &root).map(Vec::as_slice) {
            Some([row]) => match &row[..] {
                [oid @ PyValue::Int(_)] => oid.clone(),
                _ => return Err(refuse().into()),
            },
            _ => return Err(refuse().into()),
        };
        let Some(catalog) = find("temporal_attributes", &[oid]) else {
            return Err(refuse().into());
        };
        verify_fields(source, catalog, "postgres").map_err(|_| refuse())?;
    }
    qualification.verify(owner)
}
