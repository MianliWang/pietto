//! Mirror of `pietto._project.project_postgres_source_assurance_verification` (`src/pietto/_project/project_postgres_source_assurance_verification.py`, 668 lines; Pietto 191f0eed).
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

use pietto_emit::_project::project_sql_emission_contract::BoundSource;
use pietto_emit::_project::project_sql_emission_rows::char_field;
use pietto_plan::_project::project_sql_emission_parameters::{DecimalValue, PyValue, same_value};
use pyvalue::PyInt;

use crate::_project::project_execution::ExecutionError;
use crate::_project::project_execution_postgres_adbc_native::CONTEXT_SQL;
use crate::_project::project_execution_source::{
    requires_temporal_uuid_catalog, verify_temporal_uuid_catalog,
};
use crate::_project::project_postgres_source_assurance::{
    CatalogNative, CatalogReply, MAX_DEPTH, MAX_OBJECTS, Native, Node, SQL, parse_native, sql_of,
};
use crate::_project::project_refinement_enumeration::{Atom, atom};
use crate::py::ValueError;

/// py: `_project/project_postgres_source_assurance_verification.py:24`
pub const NODE_FIELDS: &[(&str, &[&str])] = &[
    ("ALIAS", &["aliasname colnames"]),
    ("BOOLEXPR", &["boolop args location"]),
    (
        "CONST",
        &["consttype consttypmod constcollid constlen constbyval constisnull location constvalue"],
    ),
    ("FROMEXPR", &["fromlist quals"]),
    (
        "FUNCEXPR",
        &[
            "funcid funcresulttype funcretset funcvariadic funcformat funccollid inputcollid args location",
        ],
    ),
    (
        "OPEXPR",
        &["opno opfuncid opresulttype opretset opcollid inputcollid args location"],
    ),
    (
        "QUERY",
        &[
            "commandType querySource canSetTag utilityStmt resultRelation hasAggs hasWindowFuncs hasTargetSRFs hasSubLinks hasDistinctOn hasRecursive hasModifyingCTE hasForUpdate hasRowSecurity hasGroupRTE isReturn cteList rtable rteperminfos jointree mergeActionList mergeTargetRelation mergeJoinCondition targetList override onConflict returningOldAlias returningNewAlias returningList groupClause groupDistinct groupingSets havingQual windowClause distinctClause sortClause limitOffset limitCount limitOption rowMarks setOperations constraintDeps withCheckOptions stmt_location stmt_len",
        ],
    ),
    (
        "RANGETBLENTRY",
        &[
            "alias eref rtekind relid inh relkind rellockmode perminfoindex tablesample lateral inFromCl securityQuals",
            "alias eref rtekind subquery security_barrier relid inh relkind rellockmode perminfoindex lateral inFromCl securityQuals",
        ],
    ),
    ("RANGETBLREF", &["rtindex"]),
    (
        "RTEPERMISSIONINFO",
        &["relid inh requiredPerms checkAsUser selectedCols insertedCols updatedCols"],
    ),
    (
        "SETOPERATIONSTMT",
        &["op all larg rarg colTypes colTypmods colCollations groupClauses"],
    ),
    ("SQLVALUEFUNCTION", &["op type typmod location"]),
    (
        "SUBLINK",
        &["subLinkType subLinkId testexpr operName subselect location"],
    ),
    (
        "TARGETENTRY",
        &["expr resno resname ressortgroupref resorigtbl resorigcol resjunk"],
    ),
    (
        "VAR",
        &[
            "varno varattno vartype vartypmod varcollid varnullingrels varlevelsup varreturningtype varnosyn varattnosyn location",
        ],
    ),
    (
        "RELABELTYPE",
        &["arg resulttype resulttypmod resultcollid relabelformat location"],
    ),
];

/// py: `_project/project_postgres_source_assurance_verification.py:64`
pub const CORE: &[(&str, &str, i64)] = &[
    ("texteq", "25 25", 16),
    ("textne", "25 25", 16),
    ("nameeq", "19 19", 16),
    ("namene", "19 19", 16),
    ("int8eq", "20 20", 16),
    ("int8ne", "20 20", 16),
    ("int84eq", "20 23", 16),
    ("int84ne", "20 23", 16),
    ("int4eq", "23 23", 16),
    ("int4ne", "23 23", 16),
    ("int8mi", "20 20", 20),
    ("int84mi", "20 23", 20),
    ("int8div", "20 20", 20),
    ("int84div", "20 23", 20),
    ("int8mod", "20 20", 20),
    ("int4mod", "23 23", 23),
    ("int48", "23", 20),
    ("int28", "21", 20),
    ("int84", "20", 23),
    ("int82", "20", 21),
    ("i2toi4", "21", 23),
    ("i4toi2", "23", 21),
    ("int8abs", "20", 20),
    ("int4abs", "23", 23),
    ("name_text", "19", 25),
    ("text_name", "25", 19),
];

/// py: `_project/project_postgres_source_assurance_verification.py:92`
pub const TYPE_PROFILE: &[(i64, &str, [&str; 4])] = &[
    (16, "bool", ["boolin", "boolout", "boolrecv", "boolsend"]),
    (
        17,
        "bytea",
        ["byteain", "byteaout", "bytearecv", "byteasend"],
    ),
    (19, "name", ["namein", "nameout", "namerecv", "namesend"]),
    (20, "int8", ["int8in", "int8out", "int8recv", "int8send"]),
    (21, "int2", ["int2in", "int2out", "int2recv", "int2send"]),
    (23, "int4", ["int4in", "int4out", "int4recv", "int4send"]),
    (25, "text", ["textin", "textout", "textrecv", "textsend"]),
    (26, "oid", ["oidin", "oidout", "oidrecv", "oidsend"]),
    (
        114,
        "json",
        ["json_in", "json_out", "json_recv", "json_send"],
    ),
    (
        700,
        "float4",
        ["float4in", "float4out", "float4recv", "float4send"],
    ),
    (
        701,
        "float8",
        ["float8in", "float8out", "float8recv", "float8send"],
    ),
    (
        1042,
        "bpchar",
        ["bpcharin", "bpcharout", "bpcharrecv", "bpcharsend"],
    ),
    (
        1043,
        "varchar",
        ["varcharin", "varcharout", "varcharrecv", "varcharsend"],
    ),
    (
        1082,
        "date",
        ["date_in", "date_out", "date_recv", "date_send"],
    ),
    (
        1114,
        "timestamp",
        [
            "timestamp_in",
            "timestamp_out",
            "timestamp_recv",
            "timestamp_send",
        ],
    ),
    (
        1184,
        "timestamptz",
        [
            "timestamptz_in",
            "timestamptz_out",
            "timestamptz_recv",
            "timestamptz_send",
        ],
    ),
    (
        1700,
        "numeric",
        ["numeric_in", "numeric_out", "numeric_recv", "numeric_send"],
    ),
    (
        2950,
        "uuid",
        ["uuid_in", "uuid_out", "uuid_recv", "uuid_send"],
    ),
    (
        3802,
        "jsonb",
        ["jsonb_in", "jsonb_out", "jsonb_recv", "jsonb_send"],
    ),
];

/// What the checks raise: their `ExecutionError`, or another Python exception the oracle lets
/// propagate (`atom`'s `ValueError("REFINEMENT_CARRIER")`; the class name otherwise).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VerifyError {
    Execution(ExecutionError),
    Value(ValueError),
    Python(&'static str),
}
impl From<ExecutionError> for VerifyError {
    fn from(error: ExecutionError) -> Self {
        Self::Execution(error)
    }
}
impl From<ValueError> for VerifyError {
    fn from(error: ValueError) -> Self {
        Self::Value(error)
    }
}

/// py: `_project/project_postgres_source_assurance_verification.py:118` (the default code is
/// `POSTGRES_SOURCE_NOT_QUALIFIED`).
///
/// # Errors
/// `code` when `condition` is false.
pub fn need(condition: bool, code: &str) -> Result<(), ExecutionError> {
    if condition {
        Ok(())
    } else {
        Err(ExecutionError::new(code))
    }
}

/// The default `need` code.
pub const NOT_QUALIFIED: &str = "POSTGRES_SOURCE_NOT_QUALIFIED";

/// py: `_project/project_postgres_source_assurance_verification.py:123`
///
/// # Errors
/// `atom`'s `REFINEMENT_CARRIER`.
pub fn values(rows: &[Vec<PyValue>]) -> Result<Vec<Vec<Atom>>, ValueError> {
    rows.iter()
        .map(|row| row.iter().map(atom).collect())
        .collect()
}

/// `values((row,))`.
fn row_values(row: &[PyValue]) -> Result<Vec<Vec<Atom>>, ValueError> {
    Ok(vec![row.iter().map(atom).collect::<Result<_, _>>()?])
}

/// The result column type oids of each catalog query.
fn expected_types(kind: &str) -> Option<&'static [i64]> {
    Some(match kind {
        "resolve" => &[20],
        "relation" => &[20, 25, 25, 25, 25, 20, 16, 16, 25, 20, 25, 20, 16],
        "attributes" => &[23, 25, 20, 20, 25, 25],
        "temporal_attributes" => &[25, 20, 23],
        "children" => &[20, 23, 16],
        "rewrite" => &[20, 25, 25, 16, 25, 25],
        "function" => &[20, 25, 25, 25, 25, 25, 25, 20, 25, 16, 25, 16, 25, 20, 16],
        "type" => &[20, 25, 25, 25, 20, 20, 20, 20, 20, 20, 16],
        "operator" => &[20, 25, 25, 20, 20, 20, 20, 16],
        "collation" => &[20, 25, 25, 25, 16, 23, 16],
        "role" => &[20, 25, 16, 16, 16],
        "members" => &[20, 20, 20, 16, 16, 16],
        _ => return None,
    })
}

const CONTEXT_TYPES: &[i64] = &[
    23, 25, 25, 25, 20, 20, 23, 25, 25, 25, 25, 25, 25, 25, 25, 25, 25, 23, 25,
];

/// py: `_project/project_postgres_source_assurance_verification.py:127`
///
/// # Errors
/// The oracle's `ExecutionError` codes, or `atom`'s carrier `ValueError`.
pub fn verify_native_reply(
    reply: &CatalogNative,
    sql: &str,
    arguments: &[PyValue],
    rows: &[Vec<PyValue>],
) -> Result<(), VerifyError> {
    const REPLY: &str = "POSTGRES_SOURCE_NATIVE_REPLY";
    need(
        reply.sql() == sql.as_bytes()
            && row_values(reply.arguments())? == row_values(arguments)?
            && reply.terminal() == "NORMAL"
            && values(reply.rows())? == values(rows)?,
        REPLY,
    )?;
    let CatalogNative::Catalog(reply) = reply else {
        return Ok(());
    };
    let expected = if sql == CONTEXT_SQL {
        Some(CONTEXT_TYPES)
    } else {
        SQL.iter()
            .find(|(_, v)| *v == sql)
            .and_then(|(k, _)| expected_types(k))
    };
    let Some(expected) = expected else {
        return Err(ExecutionError::new("POSTGRES_SOURCE_NATIVE_SCHEMA").into());
    };
    need(
        reply
            .metadata
            .iter()
            .enumerate()
            .all(|(i, m)| m.0 == i as i64)
            && reply
                .metadata
                .iter()
                .map(|m| m.2)
                .eq(expected.iter().copied()),
        "POSTGRES_SOURCE_NATIVE_SCHEMA",
    )?;
    need(
        reply.status.starts_with(b"SELECT "),
        "POSTGRES_SOURCE_NATIVE_TERMINAL",
    )?;
    for row in &reply.rows {
        need(row.len() == expected.len(), "POSTGRES_SOURCE_NATIVE_SCHEMA")?;
        for (value, oid) in row.iter().zip(expected) {
            let typed = match oid {
                16 => matches!(value, PyValue::Bool(_)),
                20 | 23 => matches!(value, PyValue::Int(_)),
                _ => matches!(value, PyValue::Str(_)),
            };
            need(
                matches!(value, PyValue::None) || typed,
                "POSTGRES_SOURCE_NATIVE_TYPE",
            )?;
        }
    }
    Ok(())
}

/// py: `_project/project_postgres_source_assurance_verification.py:205`
///
/// No acquisition call or constructor-derived safe verdict is consumed. Returns the security
/// paths `(path, oid, inherit, permission role, child role, session role)`.
///
/// # Errors
/// The oracle's `ExecutionError` codes, or the Python exception it lets propagate.
pub fn verify_catalog(
    roots: &[(String, String)],
    root_oids: &[PyValue],
    replies: &[CatalogReply],
    context: &[PyValue],
    schemas: &[String],
    context_native: Option<&CatalogNative>,
    temporal_sources: &[Arc<BoundSource>],
) -> Result<Vec<CatalogPath>, VerifyError> {
    need(
        roots.len() == root_oids.len()
            && temporal_sources.len() <= roots.len()
            && temporal_sources
                .iter()
                .zip(roots)
                .all(|(s, r)| s.namespace == r.0 && s.name == r.1),
        NOT_QUALIFIED,
    )?;
    let context_row = [context.to_vec()];
    need(
        match context_native {
            None => false,
            Some(native) => {
                native.sql() == CONTEXT_SQL.as_bytes()
                    && native.arguments().is_empty()
                    && native.terminal() == "NORMAL"
                    && values(native.rows())? == values(&context_row)?
            }
        },
        "POSTGRES_SOURCE_NATIVE_CONTEXT",
    )?;
    verify_native_reply(
        context_native.expect("checked"),
        CONTEXT_SQL,
        &[],
        &context_row,
    )?;
    const SETTINGS: [&str; 7] = ["on", "UTF8", "pg_catalog", "UTC", "1", "ISO, MDY", "on"];
    need(
        context.len() == 19
            && is_int(&context[0], pietto_emit::release::POSTGRES_VERSION_NUM)
            && context[9..16]
                .iter()
                .zip(SETTINGS)
                .all(|(v, s)| is_str(v, s))
            && (is_str(&context[8], "repeatable read") || is_str(&context[8], "serializable")),
        "POSTGRES_SOURCE_NATIVE_CONTEXT",
    )?;
    let mut check = Catalog {
        index: Vec::new(),
        used: Vec::new(),
        schemas,
        context,
        checked_roles: Vec::new(),
        paths: Vec::new(),
        stack: Vec::new(),
    };
    for reply in replies {
        let Some(sql) = sql_of(&reply.kind) else {
            return Err(ExecutionError::new(NOT_QUALIFIED).into());
        };
        need(
            check.find(&reply.kind, &reply.arguments).is_none(),
            "POSTGRES_SOURCE_DUPLICATE_REPLY",
        )?;
        let native = &reply.native;
        need(
            native.sql() == sql.as_bytes()
                && row_eq(native.arguments(), &reply.arguments)
                && native.terminal() == "NORMAL"
                && values(native.rows())? == values(&reply.rows)?,
            "POSTGRES_SOURCE_NATIVE_REPLY",
        )?;
        verify_native_reply(native, sql, &reply.arguments, &reply.rows)?;
        check.index.push((
            reply.kind.clone(),
            reply.arguments.clone(),
            reply.rows.clone(),
        ));
        check.used.push(false);
    }
    let session = context[4].clone();
    check.role(&session, 0)?;
    for (i, (root, oid)) in roots.iter().zip(root_oids).enumerate() {
        let root_args = [
            PyValue::Str(root.0.as_str().into()),
            PyValue::Str(root.1.as_str().into()),
        ];
        let resolved = check.rows("resolve", &root_args)?;
        need(
            resolved.len() == 1 && row_eq(&resolved[0], std::slice::from_ref(oid)),
            "POSTGRES_SOURCE_ROOT",
        )?;
        let r = check.one("relation", oid, 13)?;
        need(
            is_str(&r[1], &root.0) && is_str(&r[2], &root.1),
            "POSTGRES_SOURCE_ROOT",
        )?;
        let path = vec![text("root"), int(i as i128)];
        check.visit(oid, &PyValue::Bool(true), path, &session)?;
        if let Some(source) = temporal_sources.get(i) {
            char_columns(
                source,
                &check.rows("attributes", std::slice::from_ref(oid))?,
            )?;
        }
        if i < temporal_sources.len() && requires_temporal_uuid_catalog(&temporal_sources[i]) {
            const IDENTITY: &str = "POSTGRES_SOURCE_CATALOG_IDENTITY";
            let temporal = check.rows("temporal_attributes", std::slice::from_ref(oid))?;
            let mut names: Vec<&PyValue> = Vec::new();
            for row in &temporal {
                let first = row.first().ok_or(VerifyError::Python("IndexError"))?;
                if !names.iter().any(|n| py_eq(n, first)) {
                    names.push(first);
                }
            }
            need(
                names.len() == temporal.len()
                    && temporal.iter().all(|row| {
                        row.len() == 3
                            && matches!(row[0], PyValue::Str(_))
                            && matches!(row[1], PyValue::Int(_))
                            && matches!(row[2], PyValue::Int(_))
                    }),
                IDENTITY,
            )?;
            let mut attributes: Vec<(PyValue, PyValue)> = Vec::new();
            for row in check.rows("attributes", std::slice::from_ref(oid))? {
                let (Some(name), Some(typ)) = (row.get(1), row.get(2)) else {
                    return Err(VerifyError::Python("IndexError"));
                };
                match attributes.iter_mut().find(|(k, _)| py_eq(k, name)) {
                    Some(slot) => slot.1 = typ.clone(),
                    None => attributes.push((name.clone(), typ.clone())),
                }
            }
            need(
                temporal.iter().all(|row| {
                    attributes
                        .iter()
                        .find(|(k, _)| py_eq(k, &row[0]))
                        .is_some_and(|(_, v)| py_eq(v, &row[1]))
                }),
                IDENTITY,
            )?;
            verify_temporal_uuid_catalog(&temporal_sources[i], &temporal, "postgres")
                .map_err(|_| ExecutionError::new("POSTGRES_SOURCE_TEMPORAL_UUID_QUALIFICATION"))?;
        }
    }
    need(check.used.iter().all(|u| *u), "POSTGRES_SOURCE_EXTRA_REPLY")?;
    Ok(check.paths)
}

/// Require that a field is a `pg_char` exactly where the catalog has a `char(n)` column. No result
/// shows it: the statement casts a `pg_char` column to text, and a filter gives no column at all.
fn char_columns(source: &BoundSource, attributes: &[Vec<PyValue>]) -> Result<(), ExecutionError> {
    for field in &source.fields {
        let column = text(&field.column);
        let char = (attributes.iter())
            .any(|row| matches!(&row[..], [_, name, typ, ..] if py_eq(name, &column) && is_int(typ, 1042)));
        need(char == char_field(field), "POSTGRES_SOURCE_COLUMN_TYPE")?;
    }
    Ok(())
}

/// One security path: `(path, oid, inherit, permission role, child role, session role)`.
pub type CatalogPath = (Vec<PyValue>, PyValue, PyValue, PyValue, PyValue, PyValue);

fn text(s: &str) -> PyValue {
    PyValue::Str(s.into())
}

fn int(n: i128) -> PyValue {
    PyValue::Int(PyInt::from(n))
}

/// Python `==` of two carrier values (`True == 1`; same type and value otherwise).
fn py_eq(a: &PyValue, b: &PyValue) -> bool {
    match (a, b) {
        (PyValue::Bool(x), PyValue::Int(n)) | (PyValue::Int(n), PyValue::Bool(x)) => {
            *n == PyInt::from(i64::from(*x))
        }
        _ => same_value(a, b).unwrap_or(false),
    }
}

/// Tuple `==`.
fn row_eq(a: &[PyValue], b: &[PyValue]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| py_eq(x, y))
}

fn is_int(value: &PyValue, n: i64) -> bool {
    py_eq(value, &PyValue::Int(PyInt::from(n)))
}

fn is_str(value: &PyValue, s: &str) -> bool {
    matches!(value, PyValue::Str(t) if t.as_str() == Some(s))
}

/// `value is False` / `value is True`.
fn is_bool(value: &PyValue, b: bool) -> bool {
    matches!(value, PyValue::Bool(x) if *x == b)
}

/// Python truthiness.
fn truthy(value: &PyValue) -> bool {
    match value {
        PyValue::None => false,
        PyValue::Bool(b) => *b,
        PyValue::Int(n) => *n != PyInt::from(0),
        PyValue::Float(f) => *f != 0.0,
        PyValue::Str(s) => !s.is_empty(),
        PyValue::Decimal(DecimalValue::Finite(d)) => d.as_tuple().1.iter().any(|&x| x != 0),
        _ => true,
    }
}

fn native_truthy(value: &Native) -> bool {
    match value {
        Native::None => false,
        Native::Bool(b) => *b,
        Native::Int(n) => *n != 0,
        Native::Str(s) => !s.is_empty(),
        Native::List(items) => !items.is_empty(),
        Native::Node(_) => true,
    }
}

/// A node value as the carrier value it is compared or looked up as.
fn to_py(value: &Native) -> PyValue {
    match value {
        Native::None => PyValue::None,
        Native::Bool(b) => PyValue::Bool(*b),
        Native::Int(n) => int(*n),
        Native::Str(s) => text(s),
        // shortcut: a tuple or node never equals a catalog value; lookups with one miss.
        Native::List(_) | Native::Node(_) => PyValue::Other,
    }
}

/// `value is False` on a node value.
fn native_false(value: &Native) -> bool {
    matches!(value, Native::Bool(false))
}

/// `a is b` of two decoded values: `None` and bools are singletons, CPython caches the ints
/// -5..=256 and the one-character Latin-1 strings; any other decoded object is fresh.
fn native_is(a: &Native, b: &Native) -> bool {
    match (a, b) {
        (Native::None, Native::None) => true,
        (Native::Bool(x), Native::Bool(y)) => x == y,
        (Native::Int(x), Native::Int(y)) => x == y && (-5..=256).contains(x),
        (Native::Str(x), Native::Str(y)) => {
            x == y && x.chars().count() <= 1 && x.chars().all(|c| (c as u32) < 256)
        }
        _ => false,
    }
}

/// `type(value) is int` and its value.
fn native_int(value: &Native) -> Option<i128> {
    match value {
        Native::Int(n) => Some(*n),
        _ => None,
    }
}

/// `str(v)` of a catalog value (`" ".join(str(v) for v in op[3:5] if v)`).
fn py_str(value: &PyValue) -> String {
    match value {
        PyValue::Int(n) => n.decimal_unlimited(),
        PyValue::Bool(b) => (if *b { "True" } else { "False" }).to_owned(),
        PyValue::Str(s) => s.as_str().unwrap_or_default().to_owned(),
        PyValue::None => "None".to_owned(),
        // shortcut: no other carrier reaches an operator's type oids.
        _ => String::new(),
    }
}

/// `row[k]`, IndexError past the end.
fn at(row: &[PyValue], k: usize) -> Result<&PyValue, VerifyError> {
    row.get(k).ok_or(VerifyError::Python("IndexError"))
}

/// `(value or ())[1:]` of a node value.
fn tail(value: &Native) -> Result<Vec<Native>, VerifyError> {
    Ok(match value {
        v if !native_truthy(v) => Vec::new(),
        Native::List(items) => items[1..].to_vec(),
        Native::Str(s) => s
            .chars()
            .skip(1)
            .map(|c| Native::Str(c.to_string()))
            .collect(),
        _ => return Err(VerifyError::Python("TypeError")),
    })
}

struct Catalog<'a> {
    index: Vec<(String, Vec<PyValue>, Vec<Vec<PyValue>>)>,
    used: Vec<bool>,
    schemas: &'a [String],
    context: &'a [PyValue],
    checked_roles: Vec<PyValue>,
    paths: Vec<CatalogPath>,
    stack: Vec<PyValue>,
}

impl Catalog<'_> {
    fn find(&self, kind: &str, arguments: &[PyValue]) -> Option<usize> {
        self.index
            .iter()
            .position(|(k, a, _)| k == kind && row_eq(a, arguments))
    }

    fn rows(
        &mut self,
        kind: &str,
        arguments: &[PyValue],
    ) -> Result<Vec<Vec<PyValue>>, VerifyError> {
        let Some(i) = self.find(kind, arguments) else {
            return Err(ExecutionError::new("POSTGRES_SOURCE_MISSING_REPLY").into());
        };
        self.used[i] = true;
        Ok(self.index[i].2.clone())
    }

    fn one(
        &mut self,
        kind: &str,
        oid: &PyValue,
        width: usize,
    ) -> Result<Vec<PyValue>, VerifyError> {
        let mut record = self.rows(kind, std::slice::from_ref(oid))?;
        need(
            record.len() == 1
                && record[0].len() == width
                && matches!(record[0][0], PyValue::Int(_))
                && py_eq(&record[0][0], oid),
            "POSTGRES_SOURCE_CATALOG_IDENTITY",
        )?;
        Ok(record.swap_remove(0))
    }

    fn role(&mut self, oid: &PyValue, depth: i64) -> Result<(), VerifyError> {
        const LIMIT: &str = "POSTGRES_SOURCE_RESOURCE_LIMIT";
        need(depth <= MAX_DEPTH, LIMIT)?;
        if self.checked_roles.iter().any(|r| py_eq(r, oid)) {
            return Ok(());
        }
        need((self.checked_roles.len() as i64) < MAX_OBJECTS, LIMIT)?;
        self.checked_roles.push(oid.clone());
        let r = self.one("role", oid, 5)?;
        need(
            matches!(r[1], PyValue::Str(_)) && r[2..].iter().all(|v| matches!(v, PyValue::Bool(_))),
            NOT_QUALIFIED,
        )?;
        for membership in self.rows("members", std::slice::from_ref(oid))? {
            need(
                membership.len() == 6
                    && py_eq(&membership[1], oid)
                    && membership[..3].iter().all(|v| matches!(v, PyValue::Int(_)))
                    && membership[3..]
                        .iter()
                        .all(|v| matches!(v, PyValue::Bool(_))),
                NOT_QUALIFIED,
            )?;
            self.role(&membership[0], depth + 1)?;
        }
        Ok(())
    }

    fn proc(
        &mut self,
        oid: &PyValue,
        heap: bool,
        io: Option<(&str, usize, i64)>,
    ) -> Result<Vec<PyValue>, VerifyError> {
        const CALLABLE: &str = "POSTGRES_SOURCE_CALLABLE_NOT_QUALIFIED";
        let p = self.one("function", oid, 15)?;
        need(
            self.schemas.iter().any(|s| s == "pg_catalog"),
            "POSTGRES_ADBC_DEPLOYMENT_PREMISE_SCOPE",
        )?;
        need(
            is_str(&p[1], "pg_catalog")
                && is_str(&p[3], "internal")
                && matches!(p[5], PyValue::None)
                && is_bool(&p[9], false)
                && is_str(&p[10], "f")
                && is_bool(&p[11], false)
                && matches!(p[12], PyValue::None)
                && is_int(&p[13], 0)
                && is_bool(&p[14], false),
            CALLABLE,
        )?;
        if let Some((name, kind, tid)) = io {
            let PyValue::Str(args_text) = &p[6] else {
                return Err(VerifyError::Python("AttributeError"));
            };
            let mut args = Vec::new();
            for token in pyvalue::unicode::split_whitespace(args_text) {
                let n =
                    PyInt::parse(&token).map_err(|e| VerifyError::Value(ValueError(e.message)))?;
                args.push(n);
            }
            let is = |values: &[i64]| {
                args.len() == values.len()
                    && args.iter().zip(values).all(|(a, &v)| *a == PyInt::from(v))
            };
            let valid = match kind {
                0 => (is(&[2275]) || is(&[2275, 26, 23])) && is_int(&p[7], tid),
                1 => is(&[tid]) && is_int(&p[7], 2275),
                2 => (is(&[2281]) || is(&[2281, 26, 23])) && is_int(&p[7], tid),
                _ => is(&[tid]) && is_int(&p[7], 17),
            };
            need(
                is_str(&p[4], name)
                    && is_str(&p[2], name)
                    && (is_str(&p[8], "i") || is_str(&p[8], "s"))
                    && valid,
                "POSTGRES_SOURCE_TYPE_IO_NOT_QUALIFIED",
            )?;
        } else if heap {
            need(
                is_str(&p[4], "heap_tableam_handler")
                    && is_str(&p[6], "2281")
                    && is_int(&p[7], 269)
                    && is_str(&p[2], "heap_tableam_handler")
                    && is_str(&p[8], "v"),
                NOT_QUALIFIED,
            )?;
        } else {
            need(
                CORE.iter().any(|(name, args, result)| {
                    is_str(&p[4], name) && is_str(&p[6], args) && is_int(&p[7], *result)
                }) && is_str(&p[8], "i"),
                CALLABLE,
            )?;
        }
        Ok(p)
    }

    fn typ(&mut self, oid: &PyValue) -> Result<(), VerifyError> {
        let t = self.one("type", oid, 11)?;
        let profile = TYPE_PROFILE
            .iter()
            .find(|(k, _, _)| is_int(oid, *k) && matches!(oid, PyValue::Int(_)));
        let Some(&(tid, name, io)) = profile else {
            return Err(ExecutionError::new("POSTGRES_SOURCE_TYPE_NOT_QUALIFIED").into());
        };
        // name's char element is storage, not a callable array source.
        need(
            is_str(&t[1], "pg_catalog")
                && is_str(&t[2], name)
                && is_str(&t[3], "b")
                && is_int(&t[4], 0)
                && (is_int(&t[5], 0) || is_int(&t[5], 18))
                && is_bool(&t[10], false),
            NOT_QUALIFIED,
        )?;
        for (kind, f) in t[6..10].iter().enumerate() {
            need(
                matches!(f, PyValue::Int(n) if !n.decimal_unlimited().starts_with('-') && *n != PyInt::from(0)),
                NOT_QUALIFIED,
            )?;
            self.proc(f, false, Some((io[kind], kind, tid)))?;
        }
        Ok(())
    }

    fn collation(&mut self, oid: &PyValue) -> Result<(), VerifyError> {
        if !truthy(oid) {
            return Ok(());
        }
        let c = self.one("collation", oid, 7)?;
        need(
            is_str(&c[1], "pg_catalog")
                && ["default", "C", "POSIX"].iter().any(|n| is_str(&c[2], n))
                && (is_str(&c[3], "d") || is_str(&c[3], "c"))
                && is_bool(&c[4], true)
                && is_bool(&c[6], false),
            "POSTGRES_SOURCE_COLLATION_NOT_QUALIFIED",
        )
        .map_err(Into::into)
    }

    fn walk(
        &mut self,
        value: &Native,
        path: &[PyValue],
        permission_role: &PyValue,
        query_stack: &[Vec<Native>],
    ) -> Result<(), VerifyError> {
        let n = match value {
            Native::List(items) => {
                for (i, child) in items.iter().enumerate() {
                    let mut next = path.to_vec();
                    next.push(int(i as i128));
                    self.walk(child, &next, permission_role, query_stack)?;
                }
                return Ok(());
            }
            Native::Node(n) => n.clone(),
            _ => return Ok(()),
        };
        let names: Vec<&str> = n.fields.iter().map(|(k, _)| k.as_str()).collect();
        let joined = names.join(" ");
        need(
            NODE_FIELDS
                .iter()
                .any(|(tag, layouts)| *tag == n.tag && layouts.contains(&joined.as_str())),
            "POSTGRES_SOURCE_NODE_NOT_QUALIFIED",
        )?;
        let field = |key: &str| -> Result<&Native, VerifyError> {
            n.fields
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v)
                .ok_or(VerifyError::Python("KeyError"))
        };
        let mut stack: Vec<Vec<Native>> = query_stack.to_vec();
        match n.tag.as_str() {
            "QUERY" => {
                need(
                    *field("commandType")? == Native::Int(1)
                        && *field("resultRelation")? == Native::Int(0)
                        && *field("utilityStmt")? == Native::None,
                    NOT_QUALIFIED,
                )?;
                for k in [
                    "hasAggs",
                    "hasWindowFuncs",
                    "hasTargetSRFs",
                    "hasRecursive",
                    "hasModifyingCTE",
                    "hasForUpdate",
                    "hasRowSecurity",
                    "hasGroupRTE",
                    "isReturn",
                    "hasDistinctOn",
                    "groupDistinct",
                ] {
                    need(native_false(field(k)?), NOT_QUALIFIED)?;
                }
                for k in [
                    "cteList",
                    "mergeActionList",
                    "mergeJoinCondition",
                    "onConflict",
                    "returningList",
                    "groupClause",
                    "groupingSets",
                    "havingQual",
                    "windowClause",
                    "distinctClause",
                    "sortClause",
                    "limitOffset",
                    "limitCount",
                    "rowMarks",
                    "constraintDeps",
                    "withCheckOptions",
                ] {
                    need(matches!(field(k)?, Native::None), NOT_QUALIFIED)?;
                }
                let list = |v: &Native| -> Option<Vec<Native>> {
                    if !native_truthy(v) {
                        Some(Vec::new())
                    } else if let Native::List(items) = v {
                        Some(items.clone())
                    } else {
                        None
                    }
                };
                let (Some(table), Some(perms)) =
                    (list(field("rtable")?), list(field("rteperminfos")?))
                else {
                    return Err(ExecutionError::new(NOT_QUALIFIED).into());
                };
                stack.push(table.clone());
                for entry in &table {
                    let Native::Node(entry) = entry else {
                        return Err(ExecutionError::new(NOT_QUALIFIED).into());
                    };
                    need(entry.tag == "RANGETBLENTRY", NOT_QUALIFIED)?;
                    if *entry.get("rtekind")? == Native::Int(0) {
                        let i = native_int(entry.get("perminfoindex")?);
                        let Some(i) = i.filter(|i| (1..=perms.len() as i128).contains(i)) else {
                            return Err(ExecutionError::new(NOT_QUALIFIED).into());
                        };
                        let Native::Node(info) = &perms[(i - 1) as usize] else {
                            return Err(ExecutionError::new(NOT_QUALIFIED).into());
                        };
                        let ok = info.tag == "RTEPERMISSIONINFO"
                            && info.get("relid")? == entry.get("relid")?
                            && native_is(info.get("inh")?, entry.get("inh")?)
                            && *info.get("requiredPerms")? == Native::Int(2)
                            && *info.get("checkAsUser")? == Native::Int(0);
                        need(ok, NOT_QUALIFIED)?;
                    }
                }
            }
            "RANGETBLENTRY" => {
                need(
                    native_false(field("lateral")?)
                        && matches!(field("securityQuals")?, Native::None),
                    NOT_QUALIFIED,
                )?;
                if *field("rtekind")? == Native::Int(0) {
                    need(
                        matches!(field("tablesample")?, Native::None)
                            && *field("rellockmode")? == Native::Int(1)
                            && matches!(field("inh")?, Native::Bool(_)),
                        NOT_QUALIFIED,
                    )?;
                    let inh = to_py(field("inh")?);
                    self.visit(
                        &to_py(field("relid")?),
                        &inh,
                        path.to_vec(),
                        permission_role,
                    )?;
                } else {
                    need(
                        *field("rtekind")? == Native::Int(1)
                            && matches!(field("subquery")?, Native::Node(q) if q.tag == "QUERY"),
                        NOT_QUALIFIED,
                    )?;
                }
            }
            "RANGETBLREF" => need(
                !query_stack.is_empty()
                    && native_int(field("rtindex")?).is_some_and(|i| {
                        (1..=query_stack[query_stack.len() - 1].len() as i128).contains(&i)
                    }),
                NOT_QUALIFIED,
            )?,
            "VAR" => {
                let level = native_int(field("varlevelsup")?)
                    .filter(|l| (0..query_stack.len() as i128).contains(l));
                let Some(level) = level else {
                    return Err(ExecutionError::new(NOT_QUALIFIED).into());
                };
                let scope = &query_stack[query_stack.len() - 1 - level as usize];
                need(
                    native_int(field("varno")?)
                        .is_some_and(|v| (1..=scope.len() as i128).contains(&v)),
                    NOT_QUALIFIED,
                )?;
                need(
                    native_int(field("varattno")?).is_some_and(|v| v > 0),
                    NOT_QUALIFIED,
                )?;
            }
            "OPEXPR" => {
                let op = self.one("operator", &to_py(field("opno")?), 8)?;
                need(
                    is_str(&op[1], "pg_catalog")
                        && is_bool(&op[7], false)
                        && py_eq(&op[6], &to_py(field("opfuncid")?))
                        && py_eq(&op[5], &to_py(field("opresulttype")?)),
                    NOT_QUALIFIED,
                )?;
                let p = self.proc(&op[6], false, None)?;
                let signature: Vec<String> =
                    op[3..5].iter().filter(|v| truthy(v)).map(py_str).collect();
                need(
                    is_str(&p[6], &signature.join(" ")) && py_eq(&p[7], &op[5]),
                    NOT_QUALIFIED,
                )?;
                need(native_false(field("opretset")?), NOT_QUALIFIED)?;
            }
            "FUNCEXPR" => {
                let p = self.proc(&to_py(field("funcid")?), false, None)?;
                need(
                    py_eq(&p[7], &to_py(field("funcresulttype")?))
                        && native_false(field("funcretset")?)
                        && native_false(field("funcvariadic")?),
                    NOT_QUALIFIED,
                )?;
            }
            "SQLVALUEFUNCTION" => {
                let op = field("op")?;
                need(
                    (*op == Native::Int(10) || *op == Native::Int(11))
                        && *field("type")? == Native::Int(19),
                    NOT_QUALIFIED,
                )?;
            }
            "SETOPERATIONSTMT" => {
                need(
                    *field("op")? == Native::Int(1)
                        && matches!(field("all")?, Native::Bool(true))
                        && matches!(field("groupClauses")?, Native::None),
                    NOT_QUALIFIED,
                )?;
                for tid in tail(field("colTypes")?)? {
                    self.typ(&to_py(&tid))?;
                }
                for cid in tail(field("colCollations")?)? {
                    self.collation(&to_py(&cid))?;
                }
            }
            "SUBLINK" => need(
                *field("subLinkType")? == Native::Int(4)
                    && matches!(field("testexpr")?, Native::None)
                    && matches!(field("operName")?, Native::None),
                NOT_QUALIFIED,
            )?,
            "BOOLEXPR" => {
                let op = field("boolop")?;
                need(
                    ["and", "or", "not"]
                        .iter()
                        .any(|b| *op == Native::Str((*b).to_owned())),
                    NOT_QUALIFIED,
                )?;
            }
            "RTEPERMISSIONINFO" => {
                let b = Native::List(vec![Native::Str("b".to_owned())]);
                need(
                    *field("requiredPerms")? == Native::Int(2)
                        && *field("checkAsUser")? == Native::Int(0)
                        && *field("insertedCols")? == b
                        && *field("updatedCols")? == b,
                    NOT_QUALIFIED,
                )?;
            }
            "CONST" => {
                let isnull = field("constisnull")?;
                need(
                    matches!(isnull, Native::Bool(_))
                        && matches!(field("constbyval")?, Native::Bool(_)),
                    NOT_QUALIFIED,
                )?;
                let datum = field("constvalue")?;
                need(
                    if native_truthy(isnull) {
                        matches!(datum, Native::None)
                    } else {
                        matches!(datum, Native::List(d) if d.len() == 3 && d[0] == Native::Str("datum".to_owned()))
                    },
                    NOT_QUALIFIED,
                )?;
            }
            _ => {}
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
            if let Some((_, v)) = n.fields.iter().find(|(k, _)| k == key)
                && native_truthy(v)
            {
                self.typ(&to_py(v))?;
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
            if let Some((_, v)) = n.fields.iter().find(|(k, _)| k == key)
                && native_truthy(v)
            {
                self.collation(&to_py(v))?;
            }
        }
        for (key, child) in &n.fields {
            let mut next = path.to_vec();
            next.push(text(key));
            self.walk(child, &next, permission_role, &stack)?;
        }
        Ok(())
    }

    fn visit(
        &mut self,
        oid: &PyValue,
        inherit: &PyValue,
        path: Vec<PyValue>,
        permission_role: &PyValue,
    ) -> Result<(), VerifyError> {
        need(
            path.len() as i64 <= MAX_DEPTH * 4 && (self.paths.len() as i64) < MAX_OBJECTS * 16,
            "POSTGRES_SOURCE_RESOURCE_LIMIT",
        )?;
        need(
            !self.stack.iter().any(|s| py_eq(s, oid)),
            "POSTGRES_SOURCE_CYCLE_OR_DEPTH",
        )?;
        self.stack.push(oid.clone());
        let r = self.one("relation", oid, 13)?;
        need(
            self.schemas.iter().any(|s| is_str(&r[1], s)),
            "POSTGRES_ADBC_DEPLOYMENT_PREMISE_SCOPE",
        )?;
        need(
            ["r", "p", "v"].iter().any(|k| is_str(&r[3], k))
                && (is_str(&r[4], "p") || is_str(&r[4], "u"))
                && is_bool(&r[12], false),
            NOT_QUALIFIED,
        )?;
        need(
            is_bool(&r[6], false) && is_bool(&r[7], false),
            "POSTGRES_SOURCE_RLS_NOT_QUALIFIED",
        )?;
        self.role(&r[5], 0)?;
        let none_am =
            || is_int(&r[9], 0) && matches!(r[10], PyValue::None) && matches!(r[11], PyValue::None);
        if is_str(&r[3], "r") || (is_str(&r[3], "p") && truthy(&r[9])) {
            need(is_str(&r[10], "heap"), NOT_QUALIFIED)?;
            self.proc(&r[11], true, None)?;
        } else {
            need(none_am(), NOT_QUALIFIED)?;
        }
        let session = self.context[4].clone();
        let child_role = if is_str(&r[3], "v") {
            let options: Vec<String> = match &r[8] {
                PyValue::None => Vec::new(),
                PyValue::Str(s) => {
                    let s = s.as_str().unwrap_or_default();
                    let s = s.strip_prefix('{').unwrap_or(s);
                    let s = s.strip_suffix('}').unwrap_or(s);
                    s.split(',').map(str::to_owned).collect()
                }
                _ => return Err(VerifyError::Python("AttributeError")),
            };
            need(
                options.iter().all(|v| {
                    [
                        "security_invoker=true",
                        "security_invoker=false",
                        "security_barrier=true",
                        "security_barrier=false",
                        "check_option=local",
                        "check_option=cascaded",
                    ]
                    .contains(&v.as_str())
                }),
                NOT_QUALIFIED,
            )?;
            if options.iter().any(|v| v == "security_invoker=true") {
                session.clone()
            } else {
                r[5].clone()
            }
        } else {
            permission_role.clone()
        };
        self.paths.push((
            path.clone(),
            oid.clone(),
            inherit.clone(),
            permission_role.clone(),
            child_role.clone(),
            session,
        ));
        let attributes = self.rows("attributes", std::slice::from_ref(oid))?;
        let mut numbers: Vec<&PyValue> = Vec::new();
        for a in &attributes {
            let first = at(a, 0)?;
            if !numbers.iter().any(|x| py_eq(x, first)) {
                numbers.push(first);
            }
        }
        need(
            !attributes.is_empty() && numbers.len() == attributes.len(),
            NOT_QUALIFIED,
        )?;
        for a in &attributes {
            need(
                a.len() == 6 && ["", "s", "v"].iter().any(|k| is_str(&a[4], k)),
                NOT_QUALIFIED,
            )?;
            self.typ(&a[2])?;
            self.collation(&a[3])?;
            if is_str(&a[4], "v") {
                let PyValue::Str(expression) = &a[5] else {
                    return Err(ExecutionError::new(NOT_QUALIFIED).into());
                };
                // A virtual expression has a base-relation var context.
                let relid = match oid {
                    PyValue::Int(n) => {
                        Native::Int(n.decimal_unlimited().parse().unwrap_or_default())
                    }
                    PyValue::Bool(b) => Native::Bool(*b),
                    _ => Native::None,
                };
                let dummy = Native::Node(Arc::new(Node {
                    tag: "RANGETBLENTRY".to_owned(),
                    fields: vec![("relid".to_owned(), relid)],
                }));
                let tree = parse_native(expression.as_str().unwrap_or_default())?;
                let mut next = path.clone();
                next.extend([text("generated"), a[0].clone()]);
                self.walk(&tree, &next, &child_role, &[vec![dummy]])?;
            } else {
                need(matches!(a[5], PyValue::None), NOT_QUALIFIED)?;
            }
        }
        let children = self.rows("children", std::slice::from_ref(oid))?;
        need(
            children
                .iter()
                .all(|c| c.len() == 3 && is_bool(&c[2], false)),
            NOT_QUALIFIED,
        )?;
        if truthy(inherit) {
            for (i, c) in children.iter().enumerate() {
                let mut next = path.clone();
                next.extend([text("inherit"), int(i as i128)]);
                self.visit(&c[0], &PyValue::Bool(true), next, &child_role)?;
            }
        }
        let rules = self.rows("rewrite", std::slice::from_ref(oid))?;
        if is_str(&r[3], "v") {
            need(
                rules.len() == 1
                    && rules[0].len() >= 5
                    && is_str(&rules[0][1], "_RETURN")
                    && is_str(&rules[0][2], "1")
                    && py_eq(&rules[0][3], &PyValue::Bool(true))
                    && is_str(&rules[0][4], "<>"),
                NOT_QUALIFIED,
            )?;
            let action = at(&rules[0], 5)?;
            let PyValue::Str(action) = action else {
                return Err(ExecutionError::new("POSTGRES_SOURCE_RESOURCE_LIMIT").into());
            };
            let tree = parse_native(action.as_str().unwrap_or_default())?;
            let mut next = path.clone();
            next.push(text("view"));
            self.walk(&tree, &next, &child_role, &[])?;
        } else {
            need(rules.is_empty(), NOT_QUALIFIED)?;
        }
        self.stack.retain(|s| !py_eq(s, oid));
        Ok(())
    }
}
