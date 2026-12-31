//! `review.json` of a converted report, and the check of its parameters.
use pyvalue::hashlib::sha256_hexdigest;
use pyvalue::json::Value;

use crate::R;
use crate::convert::Source;
use crate::inventory::outline;
use crate::json::{array, count, get, is, object, string};
use crate::map::{Certificate, Converted, Key};
use crate::parse::unmarked;

/// What the importer read and wrote.
pub struct Conversion<'a> {
    pub dialect: &'a str,
    /// The SQL file as the command names it, and its name.
    pub input: &'a str,
    pub file: &'a str,
    pub database: &'a str,
    pub query: &'a str,
    pub config: &'a str,
    pub contract: &'a str,
    pub sql: &'a str,
    pub sources: &'a [Source],
    pub keys: &'a [Key],
    /// Which rows of the tables a key may not cover.
    pub key_notes: &'a [String],
    pub parameters: &'a [String],
    /// What the module takes from its project and adds to it; None for a new project.
    pub project: Option<Value>,
}

pub(crate) fn digest(data: &[u8]) -> Value {
    string(sha256_hexdigest(data))
}

fn names(source: &Source) -> [(&'static str, Value); 3] {
    [
        ("namespace", string(source.namespace.as_str())),
        ("relation", string(source.relation.as_str())),
        ("project_source", string(source.name.as_str())),
    ]
}

pub(crate) fn certificate(c: &Certificate) -> Value {
    let place = |line: u64, column: u64| Value::Array(vec![number(line), number(column)]);
    let ((a, b), (x, y)) = c.pietto;
    let premises = c
        .premises
        .iter()
        .map(|p| object([("key", string(p.key)), ("about", string(p.about.as_str()))]));
    object([
        ("rule", string(c.rule)),
        ("construct", string(c.construct)),
        (
            "sql",
            object([
                ("start", place(c.sql.start.line, c.sql.start.column)),
                ("end", place(c.sql.end.line, c.sql.end.column)),
            ]),
        ),
        (
            "pietto",
            object([
                ("start", place(a as u64, b as u64)),
                ("end", place(x as u64, y as u64)),
            ]),
        ),
        ("premises", Value::Array(premises.collect())),
    ])
}

fn strings(items: &[String]) -> Value {
    Value::Array(items.iter().map(|s| string(s.as_str())).collect())
}

fn number(n: u64) -> Value {
    Value::Int(pyvalue::PyInt::from(n))
}

/// What the importer read, for `source` of a report.
fn read(c: &Conversion<'_>) -> Vec<(&'static str, Value)> {
    vec![
        ("input_path_sha256", digest(c.input.as_bytes())),
        ("file", string(c.file)),
        ("sql_sha256", digest(c.sql.as_bytes())),
        ("contract_sha256", digest(c.contract.as_bytes())),
        ("database", string(c.database)),
    ]
}

const OWNERSHIP: &str = "All upstream objects, policies, consumers, tests and materializations remain with their current owners.";

/// The report of a draft: `text` has a gap or a comment for each of `diagnostics`, and a comment
/// for each of `keys`, which nothing has checked.
pub fn draft(c: &Conversion<'_>, text: &str, keys: &[Key], diagnostics: Vec<Value>) -> Value {
    let keys = keys.iter().map(|(source, fields)| {
        object([
            ("source", string(source.as_str())),
            ("fields", strings(fields)),
            ("verification", string("not_checked")),
        ])
    });
    object([
        ("format", string("pietto-review-trial")),
        ("status", string("draft")),
        ("config_sha256", digest(c.config.as_bytes())),
        ("scope", string("observed bytes only")),
        ("source", object(read(c))),
        ("query", string(c.query)),
        ("project", c.project.clone().unwrap_or(Value::Null)),
        ("parser", string("sqlparser 0.64.0")),
        ("pietto_sha256", digest(text.as_bytes())),
        ("keys", Value::Array(keys.collect())),
        ("diagnostics", Value::Array(diagnostics)),
        ("check", string("refused")),
        ("review", string("pending")),
        ("ownership", string(OWNERSHIP)),
    ])
}

/// The report over the `artifact` of a VERIFIED emission and its SQL text.
pub fn review(c: &Conversion<'_>, candidate: &Converted, artifact: &Value, sql: &str) -> R<Value> {
    check_parameters(c.parameters, artifact)?;
    let mut read = read(c);
    let mut tables = Vec::new();
    for index in &candidate.sources {
        let source = c.sources.get(*index).ok_or("sql_source")?;
        let keys = c.keys.iter().filter(|(name, _)| *name == source.name);
        let keys = keys.map(|(_, fields)| {
            object([
                ("fields", strings(fields)),
                // No database holds the registered Arrow data: `execute()` checks its keys.
                (
                    "verification",
                    string(match c.dialect {
                        "duckdb" => "checked_by_execute",
                        _ => "enforced_by_the_database",
                    }),
                ),
            ])
        });
        let mut table = names(source).to_vec();
        table.push(("unique", Value::Array(keys.collect())));
        tables.push(object(table));
    }
    read.push(("tables", Value::Array(tables)));
    read.push(("key_notes", strings(c.key_notes)));
    if !c.parameters.is_empty() {
        let types = c.parameters.iter().enumerate().map(|(i, name)| {
            object([
                ("name", string(name.as_str())),
                ("server_index", count(i + 1)),
                ("physical_type", string("pg_int8")),
                ("nullable", Value::Bool(true)),
            ])
        });
        read.push(("parameter_types", Value::Array(types.collect())));
    }
    let columns = array(get(artifact, "columns")).ok_or("candidate_columns")?;
    let columns = columns.iter().map(|column| {
        object([
            ("ordinal", get(column, "ordinal").clone()),
            ("label", get(column, "label").clone()),
            ("type", get(column, "logical_type").clone()),
            ("nullable", get(column, "nullable").clone()),
        ])
    });
    let unknown = |name| (name, string("unknown"));
    Ok(object([
        ("format", string("pietto-review-trial")),
        ("status", string("candidate")),
        ("config_sha256", digest(c.config.as_bytes())),
        ("scope", string("observed bytes only")),
        unknown("project_freshness"),
        ("server_version", string("unverified")),
        ("source", object(read)),
        // The outline knows fewer forms than the rule table, whose certificates cover every one.
        (
            "outline",
            outline(unmarked(c.sql), c.dialect).unwrap_or(Value::Null),
        ),
        ("target", get(artifact, "target").clone()),
        ("query", string(c.query)),
        ("project", c.project.clone().unwrap_or(Value::Null)),
        ("parser", string("sqlparser 0.64.0")),
        ("pietto_sha256", digest(candidate.text.as_bytes())),
        ("generated_sha256", digest(sql.as_bytes())),
        ("columns", Value::Array(columns.collect())),
        (
            "certificates",
            Value::Array(candidate.certificates.iter().map(certificate).collect()),
        ),
        ("diagnostics", get(artifact, "diagnostics").clone()),
        ("check", string("passed")),
        ("emission", string("VERIFIED")),
        unknown("execution"),
        unknown("readback"),
        unknown("equivalence"),
        unknown("policy"),
        ("review", string("pending")),
        ("ownership", string(OWNERSHIP)),
    ]))
}

/// PostgreSQL numbers its slots by first use: a query that reads `$2` before `$1` would otherwise
/// exchange two values without a word.
fn check_parameters(parameters: &[String], artifact: &Value) -> R<()> {
    const REFUSED: &str = "sql_parameters";
    if parameters.is_empty() {
        return Ok(());
    }
    let slots = array(get(artifact, "parameters")).ok_or(REFUSED)?;
    let same = |(i, (slot, name)): (usize, (&Value, &String))| {
        is(get(slot, "name"), name)
            && is(get(slot, "tag"), "Int")
            && *get(slot, "nullable") == Value::Bool(true)
            && *get(slot, "parameter") == count(i)
    };
    if slots.len() != parameters.len()
        || *get(artifact, "fixed_values") != Value::Array(vec![])
        || !slots.iter().zip(parameters).enumerate().all(same)
    {
        return Err(REFUSED);
    }
    let uses = array(get(artifact, "parameter_uses")).ok_or(REFUSED)?;
    let at = |i: usize, item: &Value| *get(item, "server_index") == count(i + 1);
    let own = |i: usize, item: &Value| {
        let owner = get(item, "owner");
        is(get(owner, "kind"), "parameter")
            && *get(owner, "parameter") == count(i)
            && is(get(item, "physical_type"), "pg_int8")
    };
    let known = |item: &Value| (0..slots.len()).any(|i| at(i, item) && own(i, item));
    let used = |i: usize| uses.iter().any(|item| at(i, item));
    if uses.iter().all(known) && (0..slots.len()).all(used) {
        Ok(())
    } else {
        Err(REFUSED)
    }
}
