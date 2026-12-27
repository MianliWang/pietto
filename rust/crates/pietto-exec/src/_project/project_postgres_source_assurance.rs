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

use std::cell::LazyCell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use pietto_plan::_project::project_sql_emission_parameters::PyValue;

use pietto_drivers::Value as DriverValue;
use pietto_emit::_project::project_catalog_storage::{ColumnType, EnumType};
use pietto_plan::_project::project_sql_plan::Raised;
use pyvalue::{PyInt, PyStr};

use pietto_emit::_project::project_premise_proof::POSTGRES_COLLATIONS_SQL;
use pietto_emit::_project::project_sql_emission_contract::BoundSource;

use crate::_project::project_check_execution::{ROLLBACK_TO_SAVEPOINT, SAVEPOINT};
use crate::_project::project_execution::{
    CompiledOwner, ExecutionError, ExecutionRequest, PostgresPremise, RowSecurity, assured_sources,
    postgres_source_premise, verify_compiled_owner, verify_mode, verify_postgres_adbc_deployment,
};
use crate::_project::project_execution_postgres::{
    OwnerError, PostgresCatalogReply, PostgresExecution, catalog_value, int,
};
use crate::_project::project_execution_postgres_adbc::PostgresADBCExecution;
use crate::_project::project_execution_postgres_adbc_native::{NativeReply, read_control};
use crate::_project::project_execution_source::{RetainedSourceRequirement, identifier};
use crate::_project::project_postgres_source_assurance_verification::{
    COLLATION_KEYS, CatalogPath, Closure, FUNCTION_KEYS, Fault, OPERATOR_KEYS, POLICY, RootReads,
    TYPE_KEYS, TYPE_PROFILE, VerifyError, is_known, is_own_array, is_profiled, named_oids, type_of,
    verify_catalog, verify_native_reply,
};
use crate::_project::project_postgres_statement_reads::Statement;
use crate::_project::project_postgres_view_admission::{
    Again, Choice, Named as Of, Reason, Refused, Unsteady, is_own, names_objects, read_twice,
    reads_as_caller,
};
use crate::_project::project_premise_verification::{
    FailedPremise, PremiseOwner,
    PremiseSubject::{Field, Relation},
    RefusedView, named_columns, read_columns, refused, rule_reads, stale_column,
};
use crate::py::ArtifactFields;

/// py: `_project/project_postgres_source_assurance.py:20`
pub const MAX_OBJECTS: i64 = 128;

/// py: `_project/project_postgres_source_assurance.py:21`
///
/// The values of one tree: a view that joins eight queries of 40 columns, each a WITH query, holds
/// 72,000.
pub const MAX_NODES: i64 = 262_144;

/// py: `_project/project_postgres_source_assurance.py:22`
pub const MAX_DEPTH: i64 = 64;

/// How deep the values of one tree nest: each `||` of a chain takes two levels, and each query of a
/// UNION ALL one.
pub const MAX_NESTING: i64 = 256;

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
        if depth > MAX_NESTING || self.count >= MAX_NODES {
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

/// The columns of one relation that something names, by name or by number, each with whether it is
/// read: a view also names what it only passes on as an output that nobody reads.
pub type Named<K> = BTreeMap<K, bool>;

/// What a statement that reads the outputs `read` of a view needs of the view's `tree`: the tree
/// without each other output that is a column passed on, and what it names of each relation node.
#[must_use]
pub fn view_reads(
    tree: &Native,
    read: &dyn Fn(i128) -> bool,
) -> (Native, Vec<(Arc<Node>, Named<i128>)>) {
    let mut found = ViewReads {
        scopes: Vec::new(),
        relations: Vec::new(),
    };
    let tree = match tree {
        Native::List(queries) => Native::List(
            (queries.iter())
                .map(|query| match query {
                    Native::Node(query) if query.tag == "QUERY" => found.query(query, read),
                    other => found.part(other),
                })
                .collect(),
        ),
        other => found.part(other),
    };
    (tree, found.relations)
}

/// What the expression `tree` of a row security policy reads: the tree, what it names of each
/// relation node below it, and what it names of its own table.
#[must_use]
pub fn policy_reads(tree: &Native) -> (Native, Vec<(Arc<Node>, Named<i128>)>, Named<i128>) {
    let mut found = ViewReads {
        scopes: vec![Scope {
            entries: vec![Named::new()],
            with: Vec::new(),
            names: Vec::new(),
        }],
        relations: Vec::new(),
    };
    let tree = found.part(tree);
    let own = found.scopes.pop().and_then(|mut own| own.entries.pop());
    (tree, found.relations, own.unwrap_or_default())
}

/// Adds the columns `more` to `named` as ones that the statement itself does not read.
pub fn name_only(named: &mut Option<Named<String>>, more: &Named<String>) {
    if let Some(named) = named {
        for column in more.keys() {
            named.entry(column.clone()).or_insert(false);
        }
    }
}

struct ViewReads {
    /// The queries that are open, the innermost last.
    scopes: Vec<Scope>,
    relations: Vec<(Arc<Node>, Named<i128>)>,
}

/// What is named of each entry of one query's range table, and of each of its WITH queries.
struct Scope {
    entries: Vec<Named<i128>>,
    with: Vec<Named<i128>>,
    names: Vec<Native>,
}

/// Adds `named` to `known`: what is read stays read.
pub fn join_named<K: Ord + Clone>(known: &mut Named<K>, named: &Named<K>) {
    for (column, read) in named {
        *known.entry(column.clone()).or_insert(false) |= read;
    }
}

impl ViewReads {
    /// The entry that the reference `var` names, and the number of the column there.
    fn column(&mut self, var: &Node) -> Option<(&mut Named<i128>, i128)> {
        let number = |key: &str| match var.get(key) {
            Ok(Native::Int(number)) => Some(*number),
            _ => None,
        };
        let level = usize::try_from(number("varlevelsup")?).ok()?;
        let entry = usize::try_from(number("varno")?).ok()?.checked_sub(1)?;
        let scope = self.scopes.iter_mut().rev().nth(level)?;
        Some((scope.entries.get_mut(entry)?, number("varattno")?))
    }

    /// What is named of the WITH query that the entry `node` of the innermost query reads.
    fn with_query(&mut self, node: &Node) -> Option<&mut Named<i128>> {
        let (Ok(name), Ok(Native::Int(level))) = (node.get("ctename"), node.get("ctelevelsup"))
        else {
            return None;
        };
        let scope = (self.scopes.iter_mut().rev()).nth(usize::try_from(*level).ok()?)?;
        let at = scope.names.iter().position(|known| known == name)?;
        scope.with.get_mut(at)
    }

    /// The columns of the JOIN entry that `named` names, in the values `columns` that it merges.
    fn joined(&mut self, columns: &[Native], named: &Named<i128>) -> Vec<Native> {
        let mut kept = Vec::new();
        for (number, column) in (1..).zip(columns) {
            match named.get(&number).max(named.get(&0)) {
                None => {}
                Some(false) if matches!(column, Native::Node(var) if var.tag == "VAR") => {
                    if let Native::Node(var) = column
                        && let Some((named, number)) = self.column(var)
                    {
                        named.entry(number).or_insert(false);
                    }
                }
                Some(_) => kept.push(self.part(column)),
            }
        }
        kept
    }

    fn part(&mut self, value: &Native) -> Native {
        match value {
            Native::List(items) => Native::List(items.iter().map(|item| self.part(item)).collect()),
            Native::Node(node) if node.tag == "QUERY" => self.query(node, &|_| true),
            Native::Node(node) => {
                if node.tag == "VAR"
                    && let Some((named, number)) = self.column(node)
                {
                    named.insert(number, true);
                }
                let fields = (node.fields.iter())
                    .map(|(key, value)| (key.clone(), self.part(value)))
                    .collect();
                Native::Node(Arc::new(Node {
                    tag: node.tag.clone(),
                    fields,
                }))
            }
            other => other.clone(),
        }
    }

    /// Whether `target` is an output that nobody reads and that is a column passed on, which this
    /// then names.
    fn passed_on(&mut self, target: &Native, read: &dyn Fn(i128) -> bool) -> bool {
        let Native::Node(target) = target else {
            return false;
        };
        let (Ok(Native::Node(var)), Ok(Native::Int(output))) =
            (target.get("expr"), target.get("resno"))
        else {
            return false;
        };
        if var.tag != "VAR"
            || target.get("ressortgroupref") != Ok(&Native::Int(0))
            || target.get("resjunk") != Ok(&Native::Bool(false))
            || read(*output)
        {
            return false;
        }
        match self.column(var) {
            Some((named, number)) if number > 0 => {
                named.entry(number).or_insert(false);
                true
            }
            _ => false,
        }
    }

    fn query(&mut self, query: &Node, read: &dyn Fn(i128) -> bool) -> Native {
        let list = |key: &str| match query.get(key) {
            Ok(Native::List(items)) => &items[..],
            _ => &[],
        };
        let steps = query.get("setOperations").map_or_else(
            |_| Vec::new(),
            |operations| {
                (nodes(operations, &[]).into_iter())
                    .filter(|(_, node)| node.tag == "SETOPERATIONSTMT")
                    .collect()
            },
        );
        // Only UNION ALL compares no rows.
        let compared = (steps.iter()).any(|(_, step)| step.get("all") != Ok(&Native::Bool(true)));
        let read = |output| compared || read(output);
        let (table, with) = (list("rtable"), list("cteList"));
        let name = |query: &Native| match query {
            Native::Node(query) => query.get("ctename").cloned().unwrap_or(Native::None),
            _ => Native::None,
        };
        self.scopes.push(Scope {
            entries: vec![Named::new(); table.len()],
            with: vec![Named::new(); with.len()],
            names: with.iter().map(name).collect(),
        });
        let mut fields = Vec::new();
        for (key, value) in &query.fields {
            let value = match key.as_str() {
                "targetList" => {
                    let mut kept = Vec::new();
                    for target in list(key) {
                        if !self.passed_on(target, &read) {
                            kept.push(self.part(target));
                        }
                    }
                    Native::List(kept)
                }
                "rtable" | "setOperations" | "cteList" => value.clone(),
                _ => self.part(value),
            };
            fields.push((key.clone(), value));
        }
        if !steps.is_empty()
            && let Some(open) = self.scopes.last_mut()
        {
            // The outputs name the first operand, and mean each.
            let mut named = Named::new();
            for entry in &open.entries {
                join_named(&mut named, entry);
            }
            if let Some((_, operations)) = fields.iter_mut().find(|(k, _)| k == "setOperations") {
                *operations = read_types(operations, &named);
            }
            open.entries.fill(named);
        }
        let mut entries = table.to_vec();
        // An entry names only earlier ones.
        for (place, entry) in entries.iter_mut().enumerate().rev() {
            let Native::Node(node) = &*entry else {
                continue;
            };
            if is_relation(node) {
                continue;
            }
            let named = (self
                .scopes
                .last()
                .and_then(|scope| scope.entries.get(place)))
            .cloned()
            .unwrap_or_default();
            if let Some(known) = self.with_query(node) {
                join_named(known, &named);
            }
            let part = |(key, value): &(String, Native)| {
                let value = match value {
                    Native::Node(query) if key == "subquery" && query.tag == "QUERY" => {
                        self.query(query, &|output| named.get(&output) == Some(&true))
                    }
                    Native::List(columns) if key == "joinaliasvars" => {
                        Native::List(self.joined(columns, &named))
                    }
                    value => self.part(value),
                };
                (key.clone(), value)
            };
            let fields = node.fields.iter().map(part).collect();
            *entry = Native::Node(Arc::new(Node {
                tag: node.tag.clone(),
                fields,
            }));
        }
        // PostgreSQL keeps the WITH queries in an order in which each names only earlier ones.
        let mut with = with.to_vec();
        for (place, entry) in with.iter_mut().enumerate().rev() {
            let Native::Node(node) = &*entry else {
                continue;
            };
            let named = (self.scopes.last().and_then(|scope| scope.with.get(place)))
                .cloned()
                .unwrap_or_default();
            // One that names itself reads each of its outputs again.
            let again = node.get("cterecursive") != Ok(&Native::Bool(false));
            let part = |(key, value): &(String, Native)| {
                let value = match value {
                    Native::Node(query) if key == "ctequery" && query.tag == "QUERY" => {
                        self.query(query, &|output| again || named.get(&output) == Some(&true))
                    }
                    value => self.part(value),
                };
                (key.clone(), value)
            };
            let fields = node.fields.iter().map(part).collect();
            *entry = Native::Node(Arc::new(Node {
                tag: node.tag.clone(),
                fields,
            }));
        }
        if !with.is_empty()
            && let Some((_, list)) = fields.iter_mut().find(|(key, _)| key == "cteList")
        {
            *list = Native::List(with);
        }
        let entries_named = self.scopes.pop().map(|scope| scope.entries);
        for (entry, named) in entries.iter().zip(entries_named.unwrap_or_default()) {
            if let Native::Node(node) = entry
                && is_relation(node)
            {
                self.relations.push((node.clone(), named));
            }
        }
        if let Some((_, table)) = fields.iter_mut().find(|(key, _)| key == "rtable") {
            *table = Native::List(entries);
        }
        Native::Node(Arc::new(Node {
            tag: query.tag.clone(),
            fields,
        }))
    }
}

/// Whether an entry of a range table is a relation of the catalog.
fn is_relation(node: &Node) -> bool {
    node.tag == "RANGETBLENTRY" && node.get("rtekind") == Ok(&Native::Int(0))
}

/// The set operations of a query without the types and collations of the outputs that nobody reads.
fn read_types(value: &Native, named: &Named<i128>) -> Native {
    let Native::Node(node) = value else {
        return value.clone();
    };
    let field = |(key, value): &(String, Native)| {
        let value = match value {
            // The first item is the kind of the list.
            Native::List(items) if ["colTypes", "colCollations"].contains(&key.as_str()) => {
                let read = |at: usize| at == 0 || named.get(&(at as i128)) == Some(&true);
                Native::List(
                    (items.iter().enumerate())
                        .filter(|(at, _)| read(*at))
                        .map(|(_, item)| item.clone())
                        .collect(),
                )
            }
            value => read_types(value, named),
        };
        (key.clone(), value)
    };
    Native::Node(Arc::new(Node {
        tag: node.tag.clone(),
        fields: node.fields.iter().map(field).collect(),
    }))
}

/// Whether a route checks the type, the collation and the expression of the column of the
/// `attributes` row `attribute`, of whose relation `named` is named; all of it for `None`.
#[must_use]
pub fn is_checked(attribute: &[PyValue], named: Option<&Named<String>>) -> bool {
    let Some(named) = named else { return true };
    let text = |at: usize| match attribute.get(at) {
        Some(PyValue::Str(text)) => text.as_str(),
        _ => None,
    };
    match text(1).and_then(|name| named.get(name)) {
        Some(true) => true,
        // PostgreSQL may compute a virtual column that a view names.
        Some(false) => text(4) == Some("v"),
        None => false,
    }
}

/// `named` by the names that the `attributes` rows give; number 0 is the whole row.
#[must_use]
pub fn by_name(attributes: &[Vec<PyValue>], named: &Named<i128>) -> Named<String> {
    let column = |row: &Vec<PyValue>| {
        let (Native::Int(number), Native::Str(name)) = (cell(row.first()?), cell(row.get(1)?))
        else {
            return None;
        };
        let read = named.get(&0).or_else(|| named.get(&number))?;
        Some((name, *read))
    };
    attributes.iter().filter_map(column).collect()
}

/// Which outputs of a view with the `attributes` rows are read, of which `named` is named.
pub fn outputs_read(
    attributes: &[Vec<PyValue>],
    named: Option<&Named<String>>,
) -> impl Fn(i128) -> bool {
    let read = |row: &&Vec<PyValue>| is_checked(row, named);
    let read: Vec<Native> = (attributes.iter().filter(read))
        .filter_map(|row| row.first().map(cell))
        .collect();
    move |output| read.contains(&Native::Int(output))
}

/// py: `_project/project_postgres_source_assurance.py:122`
pub const RESOLVE_SQL: &str = "SELECT c.oid::bigint FROM pg_catalog.pg_class c JOIN pg_catalog.pg_namespace n ON n.oid=c.relnamespace WHERE n.nspname=$1 AND c.relname=$2";

/// py: `_project/project_postgres_source_assurance.py:123`
pub const RELATION_SQL: &str = "SELECT c.oid::bigint,n.nspname::text,c.relname::text,c.relkind::text,c.relpersistence::text,c.relowner::bigint,c.relrowsecurity,c.relforcerowsecurity,c.reloptions::text,c.relam::bigint,a.amname::text,a.amhandler::bigint,EXISTS(SELECT 1 FROM pg_catalog.pg_depend d WHERE d.classid='pg_catalog.pg_class'::regclass AND d.objid=c.oid AND d.deptype='e') FROM pg_catalog.pg_class c JOIN pg_catalog.pg_namespace n ON n.oid=c.relnamespace LEFT JOIN pg_catalog.pg_am a ON a.oid=c.relam WHERE c.oid=$1::oid";

/// py: `_project/project_postgres_source_assurance.py:124`
pub const ATTR_SQL: &str = "SELECT a.attnum::integer,a.attname::text,a.atttypid::bigint,a.attcollation::bigint,a.attgenerated::text,CASE WHEN a.attgenerated='v' THEN d.adbin::text ELSE NULL END FROM pg_catalog.pg_attribute a LEFT JOIN pg_catalog.pg_attrdef d ON d.adrelid=a.attrelid AND d.adnum=a.attnum WHERE a.attrelid=$1::oid AND a.attnum>0 AND NOT a.attisdropped ORDER BY a.attnum";

/// py: `_project/project_postgres_source_assurance.py:125`
pub const COLUMN_TYPES_SQL: &str = "SELECT a.attname::text,a.atttypid::bigint,a.atttypmod::integer,pg_catalog.format_type(a.atttypid,a.atttypmod),(SELECT pg_catalog.json_build_array(n.nspname,t.typname,(SELECT pg_catalog.json_agg(e.enumlabel ORDER BY e.enumsortorder) FROM pg_catalog.pg_enum e WHERE e.enumtypid=t.oid))::text FROM pg_catalog.pg_type t JOIN pg_catalog.pg_namespace n ON n.oid=t.typnamespace WHERE t.oid=a.atttypid AND t.typtype='e') FROM pg_catalog.pg_attribute a WHERE a.attrelid=$1::oid AND a.attnum>0 AND NOT a.attisdropped ORDER BY a.attnum";

/// py: `_project/project_postgres_source_assurance.py:126`
pub const CHILDREN_SQL: &str = "SELECT inhrelid::bigint,inhseqno::integer,inhdetachpending FROM pg_catalog.pg_inherits WHERE inhparent=$1::oid ORDER BY inhseqno,inhrelid";

/// py: `_project/project_postgres_source_assurance.py:127`
pub const REWRITE_SQL: &str = "SELECT oid::bigint,rulename::text,ev_type::text,is_instead,ev_qual::text,ev_action::text FROM pg_catalog.pg_rewrite WHERE ev_class=$1::oid AND ev_type='1' ORDER BY oid";

/// py: `_project/project_postgres_source_assurance.py:128`
pub const PROC_SQL: &str = "SELECT p.oid::bigint,n.nspname::text,p.proname::text,l.lanname::text,p.prosrc,p.probin,p.proargtypes::text,p.prorettype::bigint,p.provolatile::text,p.prosecdef,p.prokind::text,p.proretset,p.proconfig::text,p.provariadic::bigint,EXISTS(SELECT 1 FROM pg_catalog.pg_depend d WHERE d.classid='pg_catalog.pg_proc'::regclass AND d.objid=p.oid AND d.deptype='e') FROM pg_catalog.pg_proc p JOIN pg_catalog.pg_namespace n ON n.oid=p.pronamespace JOIN pg_catalog.pg_language l ON l.oid=p.prolang WHERE p.oid=$1::oid";

/// py: `_project/project_postgres_source_assurance.py:129`
///
/// The last column flags an extension type, or an enum whose comparison, order or conversion
/// can change through a cast or an operator class supplied by the user.
pub const TYPE_SQL: &str = "SELECT t.oid::bigint,n.nspname::text,t.typname::text,t.typtype::text,t.typbasetype::bigint,t.typelem::bigint,t.typinput::bigint,t.typoutput::bigint,t.typreceive::bigint,t.typsend::bigint,EXISTS(SELECT 1 FROM pg_catalog.pg_depend d WHERE d.classid='pg_catalog.pg_type'::regclass AND d.objid=t.oid AND d.deptype='e') OR t.typtype='e' AND (EXISTS(SELECT 1 FROM pg_catalog.pg_cast k WHERE k.castsource=t.oid AND (k.castcontext='i' OR k.casttarget IN(25,114) AND k.castfunc<>0)) OR EXISTS(SELECT 1 FROM pg_catalog.pg_opclass c WHERE c.opcintype=t.oid AND c.opcdefault AND c.opcmethod IN(403,405))) FROM pg_catalog.pg_type t JOIN pg_catalog.pg_namespace n ON n.oid=t.typnamespace WHERE t.oid=$1::oid";

/// py: `_project/project_postgres_source_assurance.py:130`
pub const OP_SQL: &str = "SELECT o.oid::bigint,n.nspname::text,o.oprname::text,o.oprleft::bigint,o.oprright::bigint,o.oprresult::bigint,o.oprcode::bigint,EXISTS(SELECT 1 FROM pg_catalog.pg_depend d WHERE d.classid='pg_catalog.pg_operator'::regclass AND d.objid=o.oid AND d.deptype='e') FROM pg_catalog.pg_operator o JOIN pg_catalog.pg_namespace n ON n.oid=o.oprnamespace WHERE o.oid=$1::oid";

/// py: `_project/project_postgres_source_assurance.py:131`
pub const COLLATION_SQL: &str = "SELECT c.oid::bigint,n.nspname::text,c.collname::text,c.collprovider::text,c.collisdeterministic,c.collencoding,EXISTS(SELECT 1 FROM pg_catalog.pg_depend d WHERE d.classid='pg_catalog.pg_collation'::regclass AND d.objid=c.oid AND d.deptype='e') FROM pg_catalog.pg_collation c JOIN pg_catalog.pg_namespace n ON n.oid=c.collnamespace WHERE c.oid=$1::oid";

/// py: `_project/project_postgres_source_assurance.py:132`
pub const ROLE_SQL: &str = "SELECT oid::bigint,rolname::text,rolsuper,rolinherit,rolbypassrls FROM pg_catalog.pg_roles WHERE oid=$1::oid";

/// py: `_project/project_postgres_source_assurance.py:133`
///
/// PostgreSQL 15 has no `inherit_option` and no `set_option`: there the member's `rolinherit` says
/// the first, and SET ROLE is always allowed.
pub const MEMBERS_SQL: &str = "SELECT m.roleid::bigint,m.member::bigint,m.grantor::bigint,m.admin_option,coalesce((pg_catalog.to_jsonb(m)->>'inherit_option')::boolean,r.rolinherit),coalesce((pg_catalog.to_jsonb(m)->>'set_option')::boolean,true) FROM pg_catalog.pg_auth_members m JOIN pg_catalog.pg_roles r ON r.oid=m.member WHERE m.member=$1::oid ORDER BY m.roleid,m.grantor";

/// The columns of one table that a validated NOT NULL constraint names. From PostgreSQL 18 on
/// `attnotnull` is no proof, since a NOT VALID constraint sets it too; before 18 `pg_constraint` has
/// no row for a NOT NULL, and `attnotnull` is set only once every row has passed.
/// The subquery names the table by `$1`: beside an OR, one that names `a.attrelid` reads the
/// constraints of the whole database.
pub const NOT_NULL_SQL: &str = "SELECT a.attname::text FROM pg_catalog.pg_attribute a WHERE a.attrelid=$1::oid AND a.attnum>0 AND a.attnotnull AND (pg_catalog.current_setting('server_version_num')::integer<180000 OR a.attnum IN (SELECT n.conkey[1] FROM pg_catalog.pg_constraint n WHERE n.conrelid=$1::oid AND n.contype='n' AND n.convalidated)) ORDER BY a.attnum";

/// The key columns of each valid unique index of one table without a predicate or an expression,
/// without its INCLUDE columns, one row a column.
pub const UNIQUE_INDEXES_SQL: &str = "SELECT i.indexrelid::bigint,a.attname::text FROM pg_catalog.pg_index i CROSS JOIN LATERAL pg_catalog.unnest(i.indkey::pg_catalog.int2[]) WITH ORDINALITY k(attnum,ord) JOIN pg_catalog.pg_attribute a ON a.attrelid=i.indrelid AND a.attnum=k.attnum WHERE i.indrelid=$1::oid AND i.indisunique AND i.indisvalid AND i.indpred IS NULL AND i.indexprs IS NULL AND k.ord<=i.indnkeyatts ORDER BY i.indexrelid,k.ord";

/// py: `_project/project_postgres_source_assurance.py:134`
pub const SQL: &[(&str, &str)] = &[
    ("members", MEMBERS_SQL),
    ("resolve", RESOLVE_SQL),
    ("relation", RELATION_SQL),
    ("attributes", ATTR_SQL),
    ("column_types", COLUMN_TYPES_SQL),
    ("children", CHILDREN_SQL),
    ("rewrite", REWRITE_SQL),
    ("function", PROC_SQL),
    ("type", TYPE_SQL),
    ("operator", OP_SQL),
    ("collation", COLLATION_SQL),
    ("role", ROLE_SQL),
    ("not_null", NOT_NULL_SQL),
    ("unique_indexes", UNIQUE_INDEXES_SQL),
    ("collations", POSTGRES_COLLATIONS_SQL),
    ("reloaded", RELOADED_SQL),
    ("serial", SERIAL_SQL),
    ("populated", POPULATED_SQL),
    ("depends", DEPENDS_SQL),
    ("row_security", ROW_SECURITY_SQL),
    ("policies", POLICIES_SQL),
    (
        "function_name",
        "SELECT $1::oid::pg_catalog.regprocedure::text",
    ),
    (
        "operator_name",
        "SELECT $1::oid::pg_catalog.regoperator::text",
    ),
    ("type_name", "SELECT pg_catalog.format_type($1::oid,NULL)"),
    ("relation_name", "SELECT $1::oid::pg_catalog.regclass::text"),
];

/// Whether a materialized view was filled.
pub const POPULATED_SQL: &str =
    "SELECT c.relispopulated FROM pg_catalog.pg_class c WHERE c.oid=$1::oid";

/// Whether the policies of the table `$1` hold for the role `$2`, as `row_security_active` says it
/// of the current user alone.
pub const ROW_SECURITY_SQL: &str = "SELECT NOT (r.rolsuper OR r.rolbypassrls) AND (c.relforcerowsecurity OR NOT pg_catalog.pg_has_role(r.oid,c.relowner,'USAGE')) FROM pg_catalog.pg_class c CROSS JOIN pg_catalog.pg_roles r WHERE c.oid=$1::oid AND r.oid=$2::oid";

/// The name, the USING expression and whether it is permissive of each policy of the table `$1` that
/// a SELECT of the role `$2` applies: of PUBLIC (0), or of a role whose rights it has.
pub const POLICIES_SQL: &str = "SELECT p.polname::text,p.polqual::text,p.polpermissive FROM pg_catalog.pg_policy p WHERE p.polrelid=$1::oid AND p.polcmd IN ('*','r') AND p.polqual IS NOT NULL AND EXISTS(SELECT 1 FROM pg_catalog.unnest(p.polroles) o(role) WHERE CASE WHEN o.role=0 THEN true ELSE pg_catalog.pg_has_role($2::oid,o.role,'USAGE') END) ORDER BY p.polname";

/// The functions, operators, types and collations of the user that the query of one view names:
/// PostgreSQL records none of its own. The class is the name that the catalog holds: `regclass` writes
/// it in quotes under `quote_all_identifiers`.
pub const DEPENDS_SQL: &str = "SELECT (SELECT k.relname::text FROM pg_catalog.pg_class k WHERE k.oid=d.refclassid),d.refobjid::bigint FROM pg_catalog.pg_depend d WHERE d.classid='pg_catalog.pg_rewrite'::pg_catalog.regclass AND d.objid IN (SELECT r.oid FROM pg_catalog.pg_rewrite r WHERE r.ev_class=$1::oid AND r.ev_type='1') AND d.refclassid IN ('pg_catalog.pg_proc'::pg_catalog.regclass,'pg_catalog.pg_operator'::pg_catalog.regclass,'pg_catalog.pg_type'::pg_catalog.regclass,'pg_catalog.pg_collation'::pg_catalog.regclass) GROUP BY 1,2 ORDER BY 1,2";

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
    sources: &[Arc<BoundSource>],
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
    /// Runs `sql`, which gives no row, in the open transaction. Where the server refuses what it
    /// names, runs `undo`, which gives a usable transaction again, and gives `false`.
    ///
    /// # Errors
    /// The owner's.
    fn admits(&mut self, sql: &str, undo: &[&str]) -> Result<bool, OwnerError>;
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
    fn admits(&mut self, sql: &str, undo: &[&str]) -> Result<bool, OwnerError> {
        match self.control_statement(sql, None, false) {
            Err(error) if refuses_name(&error) => {
                for sql in undo {
                    self.control_statement(sql, None, false)?;
                }
                Ok(false)
            }
            ran => ran.map(|_| true),
        }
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
    fn admits(&mut self, sql: &str, undo: &[&str]) -> Result<bool, OwnerError> {
        let run = |owner: &Self, sql| read_control(owner, sql, &[], &[], 0, false).map(drop);
        match run(self, sql) {
            Err(error) if refuses_name(&error) => {
                for sql in undo {
                    run(self, sql)?;
                }
                // The failed statement marked the protocol; the answers to these clear it.
                self._unsafe_protocol.set(false);
                Ok(false)
            }
            ran => ran.map(|()| true),
        }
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
    /// Whether a view or a generated column that the statement reads calls a function that can
    /// itself fail with SQLSTATE 22003 or 22012.
    pub computes: bool,
    /// What another read of each root may answer otherwise.
    pub reads: Vec<RootReads>,
    /// Whose rows the attempt sees of each relation whose rows depend on the role.
    pub row_security: Vec<RowSecurity>,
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
        closure: Closure,
    ) -> Self {
        let functions = _table_functions(Some(&request));
        Self {
            paths: closure.paths,
            computes: closure.computes,
            reads: closure.roots,
            row_security: closure.row_security,
            owner,
            context,
            relation_roots: _relation_roots(&roots),
            relation_catalog: _relation_catalog(&roots),
            function_identity: _function_identity(functions),
            function_catalog: _function_catalog(functions),
            request,
            roots,
            replies,
            definition_stability: "EXPLICIT_MANAGED_DEPLOYMENT_PREMISE",
            premise_compliance: "NOT_INDEPENDENTLY_VERIFIED",
            native_lifetime_protection: "NOT_DEMONSTRATED",
        }
    }

    /// Whether the attempt reads relations that [`lock_sources`] does not reach: `LOCK TABLE`
    /// follows a view and a partitioned table, but no policy, and passes over a materialized view.
    #[must_use]
    pub fn reads_past_locks(&self) -> bool {
        let policy = |step: &PyValue| matches!(step, PyValue::Str(s) if s.as_str() == Some(POLICY));
        (self.paths.iter()).any(|(path, ..)| path.iter().any(policy))
            || self.replies.iter().any(|reply| reply.kind == "populated")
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

fn verify_error(error: VerifyError) -> OwnerError {
    match error {
        VerifyError::Execution(error) => error.into(),
        VerifyError::Value(error) => error.into(),
        VerifyError::Python(class) => Raised::new(class, "").into(),
        VerifyError::Ended(raised) => raised.into(),
    }
}

/// The checked rows of one catalog read of the relation `oid` after its qualification, which binds
/// no such reply.
///
/// # Errors
/// The owner's catalog read, `verify_native_reply`'s.
pub(crate) fn catalog_reply<O: QualifiedOwner>(
    owner: &mut O,
    kind: &str,
    oid: i64,
) -> Result<Vec<Vec<PyValue>>, OwnerError> {
    let sql = sql_of(kind).unwrap_or_default();
    let arguments = [PyValue::Int(PyInt::from(oid))];
    let native = owner.catalog_read(sql, &arguments)?;
    let rows = native.rows().to_vec();
    verify_native_reply(&native, sql, &arguments, &rows).map_err(verify_error)?;
    Ok(rows)
}

fn key_error(key: &str) -> OwnerError {
    Raised::new("KeyError", &format!("'{key}'")).into()
}

/// The relation, its `inherit`, the role that reads it, and whether a parent hands it down.
type Visit = (Native, Native, Native, bool);

/// The discovery state of one `qualify_sources` call (Python's closure variables).
struct Discovery<'a, O: QualifiedOwner> {
    owner: &'a mut O,
    replies: Vec<CatalogReply>,
    cache: Vec<(&'static str, Vec<Native>, Vec<Vec<PyValue>>)>,
    /// The relations that are open, each with the role that reads it.
    active: Vec<(Native, Native)>,
    /// Each relation read, whether with its children and by which role, and what of it was named;
    /// `None` for every column.
    visited: Vec<(Visit, Option<Named<String>>)>,
    /// The role of the connection.
    session: Native,
    /// The objects of trees that were asked for.
    known: BTreeSet<(&'static str, i128)>,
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

    fn operator(&mut self, oid: &Native) -> Result<(), OwnerError> {
        let row = self.one("operator", oid)?;
        self.function(&row[6])
    }

    fn typ(&mut self, oid: &Native) -> Result<(), OwnerError> {
        if self.cached("type", std::slice::from_ref(oid)).is_some() {
            return Ok(());
        }
        let row = self.one("type", oid)?;
        let cells: Vec<PyValue> = row.iter().map(argument).collect();
        if is_profiled(&argument(oid)) {
            for function in &row[6..10] {
                if truthy(function) {
                    self.function(function)?;
                }
            }
        } else if is_own_array(&cells) {
            self.typ(&row[5])?;
        }
        Ok(())
    }

    /// The function `at` of the row of the type `oid`: a cast from or to text calls it.
    fn converts(&mut self, oid: &Native, at: usize) -> Result<(), OwnerError> {
        self.typ(oid)?;
        let row = self.one("type", oid)?;
        self.function(&row[at])
    }

    /// What the verifier asks of each object of `keys` that `node` holds, once.
    fn objects(
        &mut self,
        node: &Node,
        keys: &[&str],
        kind: &'static str,
        read: impl Fn(&mut Self, &Native) -> Result<(), OwnerError>,
    ) -> Result<(), OwnerError> {
        for oid in named_oids(node, keys) {
            if self.known.insert((kind, oid)) {
                read(self, &Native::Int(oid))?;
            }
        }
        Ok(())
    }

    fn expression(
        &mut self,
        tree: &Native,
        relations: &[(Arc<Node>, Named<i128>)],
        depth: i64,
        role: &Native,
    ) -> Result<(), OwnerError> {
        for (_, node) in nodes(tree, &[]) {
            // The verifier refuses it, whatever it names.
            if !is_known(&node) {
                continue;
            }
            let get = |key: &str| node.fields.iter().find(|(k, _)| k == key).map(|(_, v)| v);
            let field = |key: &str| get(key).ok_or_else(|| key_error(key));
            if node.tag == "RANGETBLENTRY" && get("rtekind").is_some_and(|v| *v == Native::Int(0)) {
                let relid = field("relid")?;
                let inh = field("inh")?;
                let named = (relations.iter()).find(|(entry, _)| Arc::ptr_eq(entry, &node));
                let attributes = self.fetch("attributes", vec![relid.clone()])?;
                let named = named.map(|(_, named)| by_name(&attributes, named));
                let visit = (relid.clone(), inh.clone(), role.clone(), false);
                self.relation(visit, depth + 1, named)?;
            }
            if node.tag == "COERCEVIAIO" {
                self.converts(field("resulttype")?, 6)?;
                if let Some(oid) = type_of(field("arg")?) {
                    self.converts(&cell(&oid), 7)?;
                }
            }
            self.objects(&node, FUNCTION_KEYS, "function", Self::function)?;
            self.objects(&node, OPERATOR_KEYS, "operator", Self::operator)?;
            self.objects(&node, TYPE_KEYS, "type", Self::typ)?;
            self.objects(&node, COLLATION_KEYS, "collation", |d, oid| {
                d.one("collation", oid).map(drop)
            })?;
        }
        Ok(())
    }

    /// The OID of `root`, a relation of which the attempt reads the columns `source`, or a registry,
    /// once its closure is read.
    fn root(
        &mut self,
        root: &(String, String),
        source: Option<&BTreeSet<String>>,
    ) -> Result<PyValue, OwnerError> {
        let (namespace, name) = root;
        if !self.schemas.contains(namespace) {
            return Err(ExecutionError::new("POSTGRES_ADBC_DEPLOYMENT_PREMISE_SCOPE").into());
        }
        let names = vec![Native::Str(namespace.clone()), Native::Str(name.clone())];
        let found = self.fetch("resolve", names)?;
        let oid = match &found[..] {
            [] if source.is_some() => {
                return Err(ExecutionError::new("POSTGRES_SOURCE_RELATION_MISSING").into());
            }
            [row] if row.len() == 1 => row[0].clone(),
            _ => return Err(ExecutionError::new("POSTGRES_SOURCE_CATALOG_REQUIRED").into()),
        };
        let visit = (cell(&oid), Native::Bool(true), self.session.clone(), false);
        self.relation(visit, 0, source.map(all_read))?;
        Ok(oid)
    }
    fn relation(
        &mut self,
        visit: Visit,
        depth: i64,
        mut named: Option<Named<String>>,
    ) -> Result<(), OwnerError> {
        let (oid, inherit, role, inherited) = &visit;
        let open = (oid.clone(), role.clone());
        if depth > MAX_DEPTH {
            return Err(ExecutionError::new("POSTGRES_SOURCE_CYCLE_OR_DEPTH").into());
        }
        // The verifier says whose cycle it is. A partition or a child has none with a policy of its
        // own, which does not hold for a query of its parent.
        if !inherited && self.active.contains(&open) {
            return Ok(());
        }
        let known = (self.visited.iter()).position(|(known, _)| *known == visit);
        if let Some(known) = known {
            let (_, known) = self.visited.swap_remove(known);
            if let (Some(known), Some(named)) = (&known, &mut named) {
                join_named(named, known);
            }
            if known.is_none() || named == known {
                self.visited.push((visit, known));
                return Ok(());
            }
        } else if self.count("relation") as i64 >= MAX_OBJECTS {
            return Err(resource().into());
        }
        self.active.push(open);
        let row = self.one("relation", oid)?;
        if !matches!(&row[1], Native::Str(schema) if self.schemas.contains(schema)) {
            // The verifier refuses it, and says which definition reads it.
            self.leave(visit, named);
            return Ok(());
        }
        self.role(&row[5], 0)?;
        if truthy(&row[11]) {
            self.function(&row[11])?;
        }
        let attributes = self.fetch("attributes", vec![oid.clone()])?;
        let asked = named.clone();
        if truthy(&row[6]) && !inherited {
            self.policies(&visit, &attributes, depth, &mut named)?;
        }
        for attribute in &attributes {
            if !is_checked(attribute, named.as_ref()) {
                continue;
            }
            let attribute: Vec<Native> = attribute.iter().map(cell).collect();
            self.typ(&attribute[2])?;
            if truthy(&attribute[3]) {
                self.one("collation", &attribute[3])?;
            }
            if attribute[5] != Native::None {
                self.expression(&tree(&attribute[5])?, &[], depth, role)?;
            }
        }
        let children = self.fetch("children", vec![oid.clone()])?;
        if truthy(inherit) {
            for child in &children {
                let child = cell(&child[0]);
                let visit = (child, Native::Bool(true), role.clone(), true);
                self.relation(visit, depth + 1, named.clone())?;
            }
        }
        let view = row[3] == Native::Str("v".to_owned());
        if row[3] == Native::Str("m".to_owned()) {
            // A materialized view is a table that its query filled.
            self.fetch("populated", vec![oid.clone()])?;
            self.leave(visit, asked);
            return Ok(());
        }
        for rule in self.fetch("rewrite", vec![oid.clone()])? {
            let read = outputs_read(&attributes, named.as_ref());
            let (tree, relations) = view_reads(&tree(&cell(&rule[5]))?, &read);
            // The verifier judges the options of the view.
            let options = match &row[8] {
                Native::Str(options) => options,
                _ => "",
            };
            let caller = reads_as_caller(options).unwrap_or_default();
            let reader = if caller { &self.session } else { &row[5] }.clone();
            self.expression(&tree, &relations, depth, &reader)?;
        }
        if view {
            for row in self.fetch("depends", vec![oid.clone()])? {
                match (row.first().map(cell), row.get(1).map(cell)) {
                    (Some(Native::Str(class)), Some(oid)) if class == "pg_type" => {
                        self.typ(&oid)?
                    }
                    (Some(Native::Str(class)), Some(oid)) if class == "pg_collation" => {
                        self.one("collation", &oid)?;
                    }
                    _ => {}
                }
            }
        }
        self.leave(visit, asked);
        Ok(())
    }

    fn leave(&mut self, visit: Visit, named: Option<Named<String>>) {
        self.active.pop();
        self.visited.push((visit, named));
    }

    /// What the policies read that the server applies to a table with row security.
    fn policies(
        &mut self,
        (oid, _, role, _): &Visit,
        attributes: &[Vec<PyValue>],
        depth: i64,
        named: &mut Option<Named<String>>,
    ) -> Result<(), OwnerError> {
        let both = vec![oid.clone(), role.clone()];
        let active = self.fetch("row_security", both.clone())?;
        if !matches!(&active[..], [row] if matches!(row[..], [PyValue::Bool(true)])) {
            return Ok(());
        }
        for policy in self.fetch("policies", both)? {
            let expression = policy.get(1).map_or(Native::None, cell);
            let (tree, relations, read) = policy_reads(&tree(&expression)?);
            self.expression(&tree, &relations, depth, role)?;
            name_only(named, &by_name(attributes, &read));
        }
        Ok(())
    }
}

/// The columns `read` of a relation as [`Named`] ones.
pub fn all_read(read: &BTreeSet<String>) -> Named<String> {
    read.iter().map(|column| (column.clone(), true)).collect()
}

/// The tree of a catalog's text.
fn tree(text: &Native) -> Result<Native, OwnerError> {
    let Native::Str(text) = text else {
        return Err(resource().into());
    };
    Ok(parse_native(text)?)
}

fn resource() -> ExecutionError {
    ExecutionError::new("POSTGRES_SOURCE_RESOURCE_LIMIT")
}

/// Whether the server refused a name that a statement has: no such relation, of another kind, or
/// not the role's to use.
fn refuses_name(error: &OwnerError) -> bool {
    matches!(error, OwnerError::Driver(error)
        if matches!(error.sqlstate.as_deref(), Some("42501" | "42P01" | "42809" | "3F000")))
}

/// Locks the sources of the attempt, and what its views and partitioned tables read, before the
/// first statement that takes the snapshot: another session then reloads none of them (TRUNCATE,
/// DROP, a rewrite) in the middle of the attempt, which would read it as empty. `false` where the
/// server refuses one, as it does for a materialized view and for a role with SELECT on some of a
/// table's columns only: the transaction then starts again by `begin`, the others are locked, and
/// [`hold_qualified`] follows the qualification.
///
/// # Errors
/// The owner's; `SOURCE_IDENTIFIER`.
pub fn lock_sources<O: QualifiedOwner>(owner: &mut O, begin: &str) -> Result<bool, OwnerError> {
    let request = owner.owner_request().clone();
    let roots = qualification_roots(assured_sources(&request), owner.owner_requirements());
    if roots.is_empty() {
        return Ok(true);
    }
    let names: Vec<_> = roots.iter().map(quoted).collect::<Result<_, _>>()?;
    let lock = |names: &str| format!("LOCK TABLE {names} IN ACCESS SHARE MODE");
    // AND CHAIN after a failed statement keeps neither the isolation level nor READ ONLY.
    let locked = owner.admits(&lock(&names.join(", ")), &["ROLLBACK", begin])?;
    if !locked && names.len() > 1 {
        for name in &names {
            // Neither statement takes the snapshot.
            owner.admits(SAVEPOINT, &[])?;
            owner.admits(&lock(name), &[ROLLBACK_TO_SAVEPOINT])?;
        }
    }
    Ok(locked)
}

fn quoted_parts((namespace, name): &(String, String)) -> Result<(String, String), OwnerError> {
    let quoted = |name: &str| {
        identifier(name, "postgres").map_err(|error| Raised::new("SourceAdmissionError", &error.0))
    };
    Ok((quoted(namespace)?, quoted(name)?))
}

fn quoted(relation: &(String, String)) -> Result<String, OwnerError> {
    let (namespace, name) = quoted_parts(relation)?;
    Ok(namespace + "." + &name)
}

/// Whether the relation `$1` is another one than the snapshot saw: its storage, its row of
/// `pg_class` with its name, its owner and its options, the query of a view, or a row security policy
/// that was changed or dropped. `currtid2` gives the place of the newest version of a row, whatever the
/// snapshot, and a dropped object has no description; nothing tells of a policy that was added. Of a materialized view the name
/// decides beside the storage: REFRESH ... CONCURRENTLY writes that row too, and keeps the rows that
/// the snapshot sees.
pub const RELOADED_SQL: &str = "SELECT c.relfilenode<>0 AND c.relfilenode IS DISTINCT FROM pg_catalog.pg_relation_filenode(c.oid) OR pg_catalog.has_table_privilege(c.oid,'SELECT') IS NULL OR CASE WHEN c.relkind='m' THEN (pg_catalog.pg_identify_object('pg_catalog.pg_class'::pg_catalog.regclass,c.oid,0)).identity IS DISTINCT FROM (SELECT pg_catalog.format('%I.%I',n.nspname,c.relname) FROM pg_catalog.pg_namespace n WHERE n.oid=c.relnamespace) ELSE pg_catalog.currtid2('pg_catalog.pg_class',c.ctid)<>c.ctid END OR EXISTS(SELECT 1 FROM pg_catalog.pg_rewrite r WHERE r.ev_class=c.oid AND r.ev_type='1' AND pg_catalog.currtid2('pg_catalog.pg_rewrite',r.ctid)<>r.ctid) OR EXISTS(SELECT 1 FROM pg_catalog.pg_policy p WHERE p.polrelid=c.oid AND (pg_catalog.currtid2('pg_catalog.pg_policy',p.ctid)<>p.ctid OR pg_catalog.pg_describe_object('pg_catalog.pg_policy'::pg_catalog.regclass,p.oid,0) IS NULL)) FROM pg_catalog.pg_class c WHERE c.oid=$1::oid";

/// Takes the locks that [`lock_sources`] did not: a SELECT of no row, which any column's grant
/// admits, locks each relation below its views and policies too. The snapshot came first, so a
/// relation that another session reloaded or replaced in between ends the attempt.
///
/// # Errors
/// The owner's; `POSTGRES_SOURCE_RELATION_CHANGED`.
pub fn hold_qualified<O: QualifiedOwner + PremiseOwner<Error = OwnerError>>(
    owner: &mut O,
    qualification: &SourceQualification,
) -> Result<(), OwnerError> {
    owner.admits(SAVEPOINT, &[])?;
    for root in &qualification.roots {
        // A relation that the role cannot read at all fails in the statement that reads it.
        let sql = format!("SELECT FROM {} LIMIT 0", quoted(root)?);
        owner.admits(&sql, &[ROLLBACK_TO_SAVEPOINT])?;
    }
    let mut seen = Vec::new();
    // Each path starts with the place of its root.
    for (path, oid, ..) in &qualification.paths {
        if seen.contains(&cell(oid)) {
            continue;
        }
        seen.push(cell(oid));
        let reloaded = owner.catalog_read(RELOADED_SQL, std::slice::from_ref(oid))?;
        if matches!(reloaded.rows(), [row] if matches!(row[..], [PyValue::Bool(false)])) {
            continue;
        }
        let root = match path.get(1) {
            Some(PyValue::Int(at)) => int(at).and_then(|at| usize::try_from(at).ok()),
            _ => None,
        };
        let root = root.and_then(|at| qualification.roots.get(at));
        let (namespace, name) = root.ok_or_else(resource)?;
        let premise = FailedPremise::new(namespace, name, Relation);
        return Err(refused(owner, premise, "RELATION_CHANGED"));
    }
    Ok(())
}

/// The JSON array of an enum type: its schema, its name and its labels in the server's order.
fn enum_type(json: &str) -> Option<EnumType> {
    use pyvalue::json::Value as Json;
    let text = |value: &Json| match value {
        Json::Str(text) => text.as_str().map(str::to_owned),
        _ => None,
    };
    let Json::Array(parts) = pyvalue::json_read::loads(
        &PyStr::from(json),
        &mut pyvalue::json_read::Hooks::default(),
    )
    .ok()?
    else {
        return None;
    };
    let [schema, name, Json::Array(labels)] = &parts[..] else {
        return None;
    };
    Some(EnumType {
        schema: text(schema)?,
        name: text(name)?,
        labels: labels.iter().map(text).collect::<Option<_>>()?,
    })
}

/// One row of [`COLUMN_TYPES_SQL`]. The OID alone tells a built-in type.
fn column_type(row: &[PyValue]) -> Option<(String, ColumnType, String)> {
    let [
        PyValue::Str(name),
        PyValue::Int(oid),
        PyValue::Int(typmod),
        PyValue::Str(text),
        labels,
    ] = row
    else {
        return None;
    };
    let enumeration = match labels {
        PyValue::Str(labels) => Some(enum_type(labels.as_str()?)?),
        _ => None,
    };
    let sql_type = ColumnType::Postgres {
        oid: int(oid)?,
        typmod: int(typmod)?,
        namespace: "pg_catalog".to_owned(),
        enumeration,
    };
    Some((
        name.as_str()?.to_owned(),
        sql_type,
        text.as_str()?.to_owned(),
    ))
}

/// The type of the column that `premise` names of the source `oid`, as the server writes it, where
/// it is none of PostgreSQL's own that a contract storage describes, and whether it is an enum.
fn own_type(
    replies: &[CatalogReply],
    oid: &PyValue,
    premise: &FailedPremise,
) -> Option<(String, i64, bool)> {
    let Field(column) = &premise.subject else {
        return None;
    };
    let types = (replies.iter())
        .filter(|reply| reply.kind == "column_types")
        .find(|reply| reply.arguments.first().map(cell) == Some(cell(oid)))?;
    let (_, sql_type, text) = (types.rows.iter())
        .filter_map(|row| column_type(row))
        .find(|(name, ..)| name == column)?;
    let ColumnType::Postgres {
        oid, enumeration, ..
    } = sql_type
    else {
        return None;
    };
    (TYPE_PROFILE.iter().all(|(known, ..)| *known != oid)).then_some((
        text,
        oid,
        enumeration.is_some(),
    ))
}

/// Why the column of `premise`, whose type `oid` no contract storage describes, is not read. A view
/// may cast one of PostgreSQL's own types, as `Catalog::value` decides, but no domain, whose CHECK may
/// call anything. A contract describes an enum: only what may run code of the user is refused there.
fn refused_type(
    replies: &[CatalogReply],
    oid: i64,
    premise: &FailedPremise,
) -> Option<Box<RefusedView>> {
    let native = Native::Int(oid.into());
    let oid = argument(&native);
    let row = (replies.iter())
        .find(|reply| {
            reply.kind == "type" && reply.arguments.first().map(cell) == Some(native.clone())
        })
        .and_then(|reply| reply.rows.first());
    let explanation = match row.map(Vec::as_slice) {
        Some([_, _, _, PyValue::Str(kind), ..]) if kind.as_str() == Some("e") => {
            premise.enum_explanation()
        }
        Some([.., PyValue::Bool(false)]) => {
            premise.type_explanation(is_own(&oid) && !names_objects(&oid))
        }
        _ => premise.type_explanation(false),
    };
    refused_view(None, explanation?)
}

/// py: `_project/project_postgres_source_assurance.py:290`
///
/// Metadata discovery only. A separate checker decides admissibility.
///
/// # Errors
/// `verify_compiled_owner`'s, `verify_postgres_adbc_deployment`'s, `qualification_context`'s,
/// the owner's catalog read, `POSTGRES_SOURCE_RESOURCE_LIMIT`,
/// `POSTGRES_SOURCE_CATALOG_REQUIRED`, `POSTGRES_SOURCE_CYCLE_OR_DEPTH`,
/// `POSTGRES_SOURCE_RELATION_MISSING`, `POSTGRES_SOURCE_COLUMN_MISSING` and
/// `POSTGRES_SOURCE_COLUMN_TYPE` for a source that the catalog no longer has as the contract
/// states it, `POSTGRES_ADBC_DEPLOYMENT_PREMISE_SCOPE`, `POSTGRES_SOURCE_PREMISE_REQUIRED`, `parse_native`'s,
/// `verify_catalog`'s, `SourceQualification::verify`'s.
pub fn qualify_sources<O: QualifiedOwner + PremiseOwner<Error = OwnerError>>(
    owner: &mut O,
) -> Result<Arc<SourceQualification>, OwnerError> {
    verify_compiled_owner(owner)?;
    verify_postgres_adbc_deployment(owner.owner_request())?;
    let context = qualification_context(owner)?;
    let request = owner.owner_request().clone();
    let sources = assured_sources(&request).to_vec();
    let roots = qualification_roots(&sources, owner.owner_requirements());
    let context_cells: Vec<PyValue> = context.iter().map(catalog_value).collect();
    let mut d = Discovery {
        owner,
        replies: Vec::new(),
        cache: Vec::new(),
        active: Vec::new(),
        visited: Vec::new(),
        session: cell(&context_cells[4]),
        known: BTreeSet::new(),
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
    if roots.is_empty() && !schemas.iter().any(|s| s == "pg_catalog") {
        return Err(ExecutionError::new("POSTGRES_ADBC_DEPLOYMENT_PREMISE_SCOPE").into());
    }
    let at = |source: &BoundSource, column: Option<String>| {
        FailedPremise::new(
            &source.namespace,
            &source.name,
            column.map_or(Relation, Field),
        )
    };
    let (verify, reads) = (verify_mode(&request), read_columns(&request)?);
    let named = named_columns(&reads, d.owner.owner_requirements());
    let mut root_oids = Vec::new();
    for (place, root) in roots.iter().enumerate() {
        let source = sources.get(place);
        let oid = d.root(root, source.and(named.get(place)));
        root_oids.push(oid.inspect_err(|_| {
            if let Some(source) = source {
                d.owner.fail(at(source, None));
            }
        })?);
    }
    for ((source, oid), read) in sources.iter().zip(&root_oids).zip(&reads) {
        let columns = (d.fetch("column_types", vec![cell(oid)])?.iter())
            .map(|row| column_type(row))
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| ExecutionError::new("POSTGRES_SOURCE_CATALOG_REQUIRED"))?;
        if let Some((mut premise, label)) = stale_column(source, read, verify, &columns) {
            if let Some((_, own, false)) = own_type(&d.replies, oid, &premise) {
                d.fetch("type", vec![Native::Int(own.into())])?;
                premise.view = refused_type(&d.replies, own, &premise);
            }
            return Err(refused(d.owner, premise, label));
        }
    }
    let Discovery { owner, replies, .. } = d;
    let context_native = owner.context_native();
    let mut root = None;
    let checkpoint = || match owner.checkpoint() {
        Err(OwnerError::Raised(raised)) => Err(raised),
        // It asks no driver.
        _ => Ok(()),
    };
    let verified = verify_catalog(
        &roots,
        &root_oids,
        &replies,
        &context_cells,
        &schemas,
        context_native.as_ref(),
        &sources,
        &named,
        &checkpoint,
        &mut root,
    );
    let closure = verified.map_err(|error| {
        if let Some(Fault {
            root,
            column,
            refused,
        }) = root
            && let Some(source) = sources.get(root)
        {
            let mut premise = at(source, column);
            if let Some(refused) = refused {
                let name = name_of(owner, &refused.of);
                let explanation = refused.explanation(&name);
                let called = matches!(refused.of, Of::Function(_) | Of::Operator(_));
                premise.view = refused_view(called.then_some(name), explanation);
            }
            if matches!(&error, VerifyError::Execution(e) if e.0 == "POSTGRES_SOURCE_TYPE_NOT_QUALIFIED")
            {
                let own = root_oids.get(root).and_then(|oid| own_type(&replies, oid, &premise));
                if let Some((text, oid, _)) = own {
                    premise.types = Some((text, None));
                    premise.view = refused_type(&replies, oid, &premise);
                }
            }
            owner.fail(premise);
        }
        verify_error(error)
    })?;
    let qualification = Arc::new(SourceQualification::new(
        owner.owner_id(),
        request,
        context,
        roots,
        replies,
        closure,
    ));
    owner.set_qualification(qualification.clone());
    qualification.verify(owner)?;
    let request = owner.owner_request().clone();
    if rule_reads(&request)?.is_none() {
        reads_once(owner, &request.artifact.fields().rendered().sql)?;
    }
    Ok(qualification)
}

fn refused_view(function: Option<String>, explanation: String) -> Option<Box<RefusedView>> {
    let explanation = Some(explanation);
    Some(Box::new(RefusedView {
        function,
        explanation,
    }))
}

/// The name of what a refusal is about, as the server writes it.
fn name_of<O: QualifiedOwner>(owner: &mut O, of: &Of) -> String {
    let Some((kind, oid)) = of.read() else {
        return match of {
            Of::Word(word) => word.clone(),
            _ => String::new(),
        };
    };
    let rows = catalog_reply(owner, kind, oid).unwrap_or_default();
    match rows.first().and_then(|row| row.first()) {
        Some(PyValue::Str(name)) => name.as_str().unwrap_or_default().to_owned(),
        // The refusal stands where the attempt cannot ask any more.
        _ => format!("the object {oid}"),
    }
}

fn again_refused<O: QualifiedOwner + PremiseOwner<Error = OwnerError>>(
    owner: &mut O,
    root: &(String, String),
    again: Again<'_>,
    unsteady: &Unsteady,
) -> OwnerError {
    let name = name_of(owner, &unsteady.1);
    let mut premise = FailedPremise::new(&root.0, &root.1, Relation);
    premise.view = refused_view(None, read_twice(root, again, unsteady, &name));
    refused(owner, premise, "VIEW_READ_TWICE")
}

/// Refuses a scan of the source `relation` before the statement, where it is a view that may choose
/// other rows for the statement: what the scan finds would say nothing of them.
///
/// # Errors
/// `POSTGRES_SOURCE_VIEW_READ_TWICE`, the owner's catalog read.
pub fn scans_once<O: QualifiedOwner + PremiseOwner<Error = OwnerError>>(
    owner: &mut O,
    relation: &(String, String),
) -> Result<(), OwnerError> {
    let Some(qualification) = owner.owner_qualification().cloned() else {
        return Ok(());
    };
    let root = (qualification.roots.iter()).position(|root| root == relation);
    let reads = root.and_then(|root| qualification.reads.get(root));
    match reads.and_then(|reads| reads.unsteady.first()) {
        Some(choice) => {
            let unsteady = &choice.unsteady;
            Err(again_refused(owner, relation, Again::Check, unsteady))
        }
        None => Ok(()),
    }
}

/// Whether `sql` reads one relation alone, through queries that each read the one before: nothing
/// then makes PostgreSQL run a part of its plan again, as for each row of another relation.
fn reads_alone(sql: &str) -> bool {
    let opened = |(at, _): (usize, &str)| {
        let before = sql[..at].trim_end();
        ["FROM", "AS", "MATERIALIZED"]
            .iter()
            .any(|word| before.ends_with(word))
    };
    !sql.contains(" JOIN ") && sql.match_indices("(SELECT").all(opened)
}

/// Runs the statements of the transaction without parallel workers.
pub const SERIAL_SQL: &str =
    "SELECT pg_catalog.set_config('max_parallel_workers_per_gather','0',true)";

/// Refuses `sql`, a statement of the attempt that `owner` qualified, where PostgreSQL may scan a view
/// more than once that may choose other rows for each scan: the statement names it twice, or reads
/// two sources over it, or reads it in a subquery of an expression, or names an output of it that is
/// a subquery itself. A recoverable save reads its sources again for each page, and `recover()` in
/// another transaction.
///
/// PostgreSQL may also run the one scan again: for each row of another relation, in each parallel
/// worker, for each partition of a table whose condition or policy holds the form. One process then
/// finds the rows in one order each time, and parallel workers do not, so such a statement has none.
///
/// # Errors
/// `POSTGRES_SOURCE_VIEW_READ_TWICE`, `POSTGRES_SOURCE_CALLABLE_NOT_QUALIFIED`,
/// `EXECUTION_CONTEXT` for a setting that did not hold, the owner's catalog read.
pub fn reads_once<O: QualifiedOwner + PremiseOwner<Error = OwnerError>>(
    owner: &mut O,
    sql: &[u8],
) -> Result<(), OwnerError> {
    let Some(qualification) = owner.owner_qualification().cloned() else {
        return Ok(());
    };
    let sql = String::from_utf8_lossy(sql);
    let pages = !owner.owner_requirements().is_empty();
    let statement = LazyCell::new(|| Statement::of(&sql));
    let mut serial = false;
    let mut seen: Vec<(&(String, String), &Choice)> = Vec::new();
    for (root, reads) in qualification.roots.iter().zip(&qualification.reads) {
        if let Some(first) = reads.unsteady.first() {
            let (schema, name) = quoted_parts(root)?;
            let source = (schema.as_str(), name.as_str());
            let times = statement.times(source);
            let copied = (reads.unsteady.iter())
                .find(|choice| choice.copied || choice.twice || choice.split && reads.parted);
            let shared = seen.iter().find_map(|(other, held)| {
                let same = |choice: &&Choice| choice.relation == held.relation;
                let choice = reads.unsteady.iter().find(same)?;
                Some((Again::Through(other), choice))
            });
            let again = if pages {
                Some((Again::Pages, first))
            } else if times == 0 {
                None
            } else if times > 1 {
                Some((Again::Statement(times), first))
            } else if !statement.scans_once(source) {
                Some((Again::Subquery, first))
            } else {
                copied.map(|choice| (Again::Output, choice)).or(shared)
            };
            if let Some((again, choice)) = again {
                return Err(again_refused(owner, root, again, &choice.unsteady));
            }
            if times == 1 {
                seen.extend(reads.unsteady.iter().map(|choice| (root, choice)));
                serial |= !reads_alone(&sql) || reads.unsteady.iter().any(|choice| choice.shared);
            }
        }
        if let (true, Some((holder, of))) = (pages, &reads.later) {
            let name = name_of(owner, of);
            let later = Refused {
                holder: holder.clone(),
                of: of.clone(),
                why: Reason::Later,
            };
            let explanation = later.explanation(&name);
            let called = matches!(of, Of::Function(_));
            let mut premise = FailedPremise::new(&root.0, &root.1, Relation);
            premise.view = refused_view(called.then_some(name), explanation);
            let label = later.label().trim_start_matches("POSTGRES_SOURCE_");
            return Err(refused(owner, premise, label));
        }
    }
    if serial {
        let set = owner.catalog_read(SERIAL_SQL, &[])?;
        let zero =
            |value: &PyValue| matches!(value, PyValue::Str(value) if value.as_str() == Some("0"));
        if !matches!(set.rows(), [row] if matches!(&row[..], [value] if zero(value))) {
            return Err(ExecutionError::new("EXECUTION_CONTEXT").into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;

    use super::{Named, Native, Node, nodes, parse_native, view_reads};

    /// `{VAR ..}` of the column `number` of the entry `entry`, `level` queries up.
    fn var(entry: i64, number: i64, level: i64) -> String {
        format!("{{VAR :varno {entry} :varattno {number} :vartype {number} :varlevelsup {level}}}")
    }

    fn target(expression: &str, output: i64, reference: i64) -> String {
        format!(
            "{{TARGETENTRY :expr {expression} :resno {output} :ressortgroupref {reference} :resjunk false}}"
        )
    }

    fn query(table: &str, targets: &str, quals: &str, operations: &str) -> String {
        format!(
            "{{QUERY :rtable ({table}) :jointree {{FROMEXPR :quals {quals}}} :targetList ({targets}) \
             :setOperations {operations}}}"
        )
    }

    fn relation(oid: i64) -> String {
        format!("{{RANGETBLENTRY :rtekind 0 :relid {oid}}}")
    }

    fn subquery(query: &str) -> String {
        format!("{{RANGETBLENTRY :rtekind 1 :subquery {query}}}")
    }

    /// The columns that the view of `query` names of each relation, with `!` before one that is not
    /// read, where the outputs `read` of the view are; and the types of the references that stay.
    fn reads(query: &str, read: &[i128]) -> (String, Vec<i128>) {
        let tree = parse_native(&format!("({query})")).expect("a tree");
        let (tree, relations) = view_reads(&tree, &|output| read.contains(&output));
        let mut found = String::new();
        let whole = |node: &Node, key: &str| match node.get(key) {
            Ok(Native::Int(number)) => *number,
            other => panic!("{other:?}"),
        };
        for (entry, named) in &relations {
            let named: &Named<i128> = named;
            write!(found, "{}:", whole(entry, "relid")).expect("a string");
            for (number, read) in named {
                write!(found, " {}{number}", if *read { "" } else { "!" }).expect("a string");
            }
            found.push(';');
        }
        let types = (nodes(&tree, &[]).iter())
            .filter(|(_, node)| node.tag == "VAR")
            .map(|(_, node)| whole(node, "vartype"))
            .collect();
        (found, types)
    }

    #[test]
    fn a_view_reads_no_column_that_it_only_passes_on_to_nobody() {
        let film = relation(7);
        let all = [
            target(&var(1, 1, 0), 1, 0),
            target(&var(1, 2, 0), 2, 0),
            target(&var(1, 4, 0), 3, 0),
        ]
        .join(" ");
        let plain = query(&film, &all, "<>", "<>");
        assert_eq!(reads(&plain, &[1]), ("7: 1 !2 !4;".to_owned(), vec![1]));
        assert_eq!(
            reads(&plain, &[1, 3]),
            ("7: 1 !2 4;".to_owned(), vec![1, 4])
        );
        // A filter, a call and a sort read the column, whoever reads the output.
        let filter = query(&film, &all, &var(1, 4, 0), "<>");
        assert_eq!(reads(&filter, &[1]), ("7: 1 !2 4;".to_owned(), vec![4, 1]));
        let call = target(&format!("{{FUNCEXPR :args ({})}}", var(1, 4, 0)), 2, 0);
        let call = query(
            &film,
            &format!("{} {call}", target(&var(1, 1, 0), 1, 0)),
            "<>",
            "<>",
        );
        assert_eq!(reads(&call, &[1]), ("7: 1 4;".to_owned(), vec![1, 4]));
        let sorted = query(&film, &target(&var(1, 4, 0), 1, 1), "<>", "<>");
        assert_eq!(reads(&sorted, &[]), ("7: 4;".to_owned(), vec![4]));
        // The whole row is no column.
        let row = query(&film, &target(&var(1, 0, 0), 1, 0), "<>", "<>");
        assert_eq!(reads(&row, &[]), ("7: 0;".to_owned(), vec![0]));
    }

    #[test]
    fn a_view_reads_what_its_inner_queries_hand_up() {
        let outputs =
            |from: i64| [target(&var(1, 1, 0), 1, 0), target(&var(1, from, 0), 2, 0)].join(" ");
        let inner = query(&relation(7), &outputs(4), "<>", "<>");
        let outer = query(&subquery(&inner), &outputs(2), "<>", "<>");
        assert_eq!(reads(&outer, &[1]), ("7: 1 !4;".to_owned(), vec![1, 1]));
        assert_eq!(reads(&outer, &[2]), ("7: !1 4;".to_owned(), vec![4, 2]));
        // A filter of the outer query reads the inner output; one of a scalar query names it too.
        let filter = query(&subquery(&inner), &outputs(2), &var(1, 2, 0), "<>");
        assert_eq!(reads(&filter, &[1]).0, "7: 1 4;");
        let scalar = query(
            &relation(8),
            &target(&var(1, 3, 0), 1, 0),
            &var(1, 2, 1),
            "<>",
        );
        let filter = query(
            &subquery(&inner),
            &outputs(2),
            &format!("{{SUBLINK :subselect {scalar}}}"),
            "<>",
        );
        assert_eq!(reads(&filter, &[1]).0, "8: 3;7: 1 4;");
    }

    #[test]
    fn a_tree_has_a_bound_of_values_and_of_nesting() {
        let values = |count: usize| format!("({})", "1 ".repeat(count));
        let nested = |depth: usize| format!("{}1{}", "(".repeat(depth), ")".repeat(depth));
        assert!(parse_native(&values(262_143)).is_ok());
        assert!(parse_native(&nested(256)).is_ok());
        for text in [values(262_144), nested(257)] {
            let refused = parse_native(&text).expect_err("a tree beyond a bound");
            assert_eq!(refused.0, "POSTGRES_SOURCE_RESOURCE_LIMIT");
        }
    }

    #[test]
    fn a_join_reads_no_column_that_nobody_names() {
        let columns = |entry: i64| [var(entry, 1, 0), var(entry, 4, 0)].join(" ");
        let join = |merged: &str| {
            format!(
                "{} {} {{RANGETBLENTRY :rtekind 2 :joinaliasvars ({merged} {} {})}}",
                relation(7),
                relation(8),
                columns(1),
                columns(2)
            )
        };
        let merged = format!("{{COALESCEEXPR :args ({} {})}}", var(1, 1, 0), var(2, 1, 0));
        let ids = [target(&var(1, 1, 0), 1, 0), target(&var(2, 4, 0), 2, 0)].join(" ");
        let quals = format!("{{OPEXPR :args ({} {})}}", var(1, 1, 0), var(2, 1, 0));
        let view = query(&join(&merged), &ids, &quals, "<>");
        assert_eq!(reads(&view, &[1]).0, "7: 1;8: 1 !4;");
        assert_eq!(reads(&view, &[2]).0, "7: 1;8: 1 4;");
        // The merged column of USING is a value of both; the others are passed on.
        let merged_out = [target(&var(3, 1, 0), 1, 0), target(&var(3, 3, 0), 2, 0)].join(" ");
        let view = query(&join(&merged), &merged_out, "<>", "<>");
        assert_eq!(reads(&view, &[1]).0, "7: 1 !4;8: 1;");
        assert_eq!(reads(&view, &[2]).0, "7: 1 4;8: 1;");
        let using = target(&format!("{{FUNCEXPR :args ({})}}", var(3, 1, 0)), 1, 0);
        let view = query(&join(&merged), &using, "<>", "<>");
        assert_eq!(reads(&view, &[1]).0, "7: 1;8: 1;");
    }

    #[test]
    fn a_with_query_reads_what_its_readers_name() {
        let outputs = |second: i64| {
            [
                target(&var(1, 1, 0), 1, 0),
                target(&var(1, second, 0), 2, 0),
            ]
            .join(" ")
        };
        let with = |name: &str, recursive: bool, query: &str| {
            format!(
                "{{COMMONTABLEEXPR :ctename {name} :ctequery {query} :cterecursive {recursive}}}"
            )
        };
        let read_of = |name: &str, level: i64| {
            format!("{{RANGETBLENTRY :rtekind 6 :ctename {name} :ctelevelsup {level}}}")
        };
        let whole = |with: &str, table: &str, targets: &str| {
            let body = query(table, targets, "<>", "<>");
            body.replacen("{QUERY ", &format!("{{QUERY :cteList ({with}) "), 1)
        };
        let first = |recursive| {
            let inner = query(&relation(7), &outputs(4), "<>", "<>");
            with("a", recursive, &inner)
        };
        let view = whole(&first(false), &read_of("a", 0), &outputs(2));
        assert_eq!(reads(&view, &[1]), ("7: 1 !4;".to_owned(), vec![1, 1]));
        assert_eq!(reads(&view, &[2]).0, "7: !1 4;");
        // One that may read itself reads each of its outputs.
        let view = whole(&first(true), &read_of("a", 0), &outputs(2));
        assert_eq!(reads(&view, &[1]).0, "7: 1 4;");
        // Two readers, one of them in another WITH query and one level up.
        let second = with(
            "b",
            false,
            &query(&read_of("a", 1), &outputs(2), "<>", "<>"),
        );
        let both = format!("{} {second}", first(false));
        let table = format!("{} {}", read_of("b", 0), read_of("a", 0));
        let targets = [target(&var(1, 1, 0), 1, 0), target(&var(2, 2, 0), 2, 0)].join(" ");
        let view = whole(&both, &table, &targets);
        assert_eq!(reads(&view, &[1]).0, "7: 1 !4;");
        assert_eq!(reads(&view, &[2]).0, "7: !1 4;");
        assert_eq!(reads(&view, &[1, 2]).0, "7: 1 4;");
    }

    #[test]
    fn each_operand_of_a_union_all_gives_the_outputs_that_are_read() {
        let arm = |oid: i64, second: i64| {
            let outputs = [
                target(&var(1, 1, 0), 1, 0),
                target(&var(1, second, 0), 2, 0),
            ];
            subquery(&query(&relation(oid), &outputs.join(" "), "<>", "<>"))
        };
        let table = [arm(7, 4), arm(8, 5)].join(" ");
        let outputs = [target(&var(1, 1, 0), 1, 0), target(&var(1, 2, 0), 2, 0)].join(" ");
        let union = |all: bool| {
            let steps = format!(
                "{{SETOPERATIONSTMT :all {all} :colTypes (o 20 60000) :colCollations (o 0 100)}}"
            );
            query(&table, &outputs, "<>", &steps)
        };
        let types = |query: &str, read: &[i128]| {
            let tree = parse_native(&format!("({query})")).expect("a tree");
            let (tree, _) = view_reads(&tree, &|output| read.contains(&output));
            let steps = nodes(&tree, &[]);
            let step = steps
                .iter()
                .find(|(_, node)| node.tag == "SETOPERATIONSTMT");
            let step = &step.expect("a set operation").1;
            let of = |key: &str| match step.get(key) {
                Ok(Native::List(items)) => items[1..].to_vec(),
                other => panic!("{other:?}"),
            };
            [of("colTypes"), of("colCollations")]
        };
        assert_eq!(reads(&union(true), &[1]).0, "8: 1 !5;7: 1 !4;");
        assert_eq!(
            types(&union(true), &[1]),
            [vec![Native::Int(20)], vec![Native::Int(0)]]
        );
        assert_eq!(reads(&union(true), &[2]).0, "8: !1 5;7: !1 4;");
        // UNION compares every output.
        assert_eq!(reads(&union(false), &[1]).0, "8: 1 5;7: 1 4;");
        assert_eq!(
            types(&union(false), &[1]),
            [
                vec![Native::Int(20), Native::Int(60000)],
                vec![Native::Int(0), Native::Int(100)]
            ]
        );
    }
}
