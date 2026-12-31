//! What a converted module declares: the shapes and sources of an emission contract, and the names
//! that each dialect and Pietto read as a name. [`crate::map`] writes the query.
use std::collections::BTreeSet;

use pietto_contract::draft::field_name;
use pietto_contract::snapshot::Column;
use pietto_contract::types::shape_type;
use pietto_emit::_project::project_catalog_storage::{ColumnType, Logical, open_numeric};
use sqlparser::ast::{
    DataType, Expr, Ident, Query, Select, SelectFlavor, SelectItem, TableFactor, UnaryOperator,
    Value,
};

use crate::R;
use crate::map::Key;
use crate::parse::{duckdb_reserved, identifier, mysql_word, name};
use crate::refusal::{Located, Refusal};

#[derive(Clone)]
pub struct Source {
    pub name: String,
    pub namespace: String,
    pub relation: String,
    pub fields: Vec<Field>,
    /// The other columns of the table; None where nobody lists them.
    pub left_out: Option<Vec<LeftOut>>,
}

impl Source {
    /// Whether the table has a column of this name in any letters.
    pub(crate) fn has_column(&self, name: &str) -> bool {
        let fields = self.fields.iter().map(|f| &f.column);
        let left_out = self.left_out.iter().flatten().map(|(column, _)| column);
        (fields.chain(left_out)).any(|column| column.eq_ignore_ascii_case(name))
    }
}

/// A column that has no field, and why.
pub type LeftOut = (String, WhyLeftOut);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WhyLeftOut {
    /// Pietto has no type for this one.
    Type(String),
    /// Only a declared Decimal supplies the digits of this PostgreSQL numeric.
    OpenNumeric(String),
    /// The snapshot contradicts itself or gives an invalid numeric modifier.
    InvalidNumeric(String),
    /// No field can have its name.
    Name,
    /// The contract could have a field for it.
    Open,
    /// The same of a JSON column.
    Json,
}

impl WhyLeftOut {
    /// Whether DuckDB can read `o.x` as a part of a column `o` that is left out so. JSON has
    /// parts, and a type that Pietto does not have can have them; that of a `Name` is not kept.
    pub(crate) fn may_have_parts(&self) -> bool {
        matches!(self, Self::Type(_) | Self::Name | Self::Json)
    }

    /// A column of the server without a field.
    pub(crate) fn of(column: &Column) -> LeftOut {
        let why = match shape_type(column) {
            None => {
                let shown = column.diagnostic_type();
                match &column.sql_type {
                    ty if open_numeric(ty) => Self::OpenNumeric(shown),
                    ColumnType::PostgresNumericConflict { .. }
                    | ColumnType::Postgres { oid: 1700, .. } => Self::InvalidNumeric(shown),
                    _ => Self::Type(shown),
                }
            }
            Some(_) if !field_name(&column.name) => Self::Name,
            Some(Logical::Json) => Self::Json,
            Some(_) => Self::Open,
        };
        (column.name.clone(), why)
    }
}

/// The names that a table answers to although no list of its columns has them.
pub(crate) fn system_columns(dialect: &str) -> &'static [&'static str] {
    match dialect {
        "postgres" => &["tableoid", "ctid", "xmin", "cmin", "xmax", "cmax"],
        "mysql" => &["_rowid"],
        "sqlite" => &["rowid", "_rowid_", "oid"],
        _ => &["rowid"],
    }
}

#[derive(Clone)]
pub struct Field {
    pub name: String,
    pub column: String,
    pub storage: String,
    pub decimal: Option<(u8, u8)>,
    pub nullable: bool,
    /// The collation of a text column, where it does not compare and order by bytes.
    pub collation: Option<String>,
    /// Those of an `enum`, in the order of the database; none of any other column.
    pub labels: Vec<String>,
}

impl Field {
    /// Whether MySQL computes with the column otherwise than Pietto does with an Int: `x - 6` of an
    /// unsigned one fails below 0, and `made = 24` finds the YEAR 2024. A query can pass it on.
    pub(crate) fn passed_on(&self) -> bool {
        self.storage.starts_with("my_u") && self.storage.ends_with("int")
            || self.storage == "my_year"
    }

    fn is_integer(&self, dialect: &str) -> bool {
        matches!(
            (dialect, self.storage.as_str()),
            ("postgres", "pg_int2" | "pg_int4" | "pg_int8")
                | (
                    "mysql",
                    "my_bigint" | "my_int" | "my_mediumint" | "my_smallint" | "my_tinyint"
                )
                | ("duckdb", "arrow_int64")
                | ("sqlite", "sqlite_integer")
        )
    }
}

pub(crate) fn pietto_name(value: &str) -> Result<&str, &'static str> {
    match value {
        "true" | "false" | "True" | "False" | "None" | "null" | "and" | "or" | "not"
        | "between" | "like" | "window" | "nullable" => Err("sql_identifier"),
        _ => name(value),
    }
}

/// [`pietto_name`] of a source, a query or a `let`: these words begin a declaration or a clause
/// there, but can be a label.
pub(crate) fn relation_name(value: &str) -> Result<&str, &'static str> {
    match value {
        "check" | "constraint" | "derive" | "ensure" | "enum" | "from" | "index" | "is"
        | "limit" | "on" | "query" | "select" | "shape" | "source" | "table" | "type"
        | "unique" | "when" | "where" => Err("sql_identifier"),
        _ => pietto_name(value),
    }
}

/// Whether a converted query can have the name.
pub fn query_name(value: &str) -> Result<&str, &'static str> {
    relation_name(value).map_err(|_| "query_name")
}

/// The Pietto type of a column of the contract, a `Decimal` and an `enum` apart.
pub(crate) fn logical(field: &Field, dialect: &str) -> Option<&'static str> {
    Some(match (dialect, field.storage.as_str()) {
        _ if field.is_integer(dialect) || field.passed_on() => "Int",
        ("postgres", "pg_bool")
        | ("mysql", "my_bool01")
        | ("duckdb", "arrow_bool")
        | ("sqlite", "sqlite_bool01") => "Bool",
        ("postgres", "pg_text" | "pg_varchar" | "pg_char")
        | ("mysql", "my_varchar" | "my_char" | "my_text")
        | ("duckdb", "arrow_string")
        | ("sqlite", "sqlite_text") => "Text",
        ("postgres", "pg_float8")
        | ("mysql", "my_double")
        | ("duckdb", "arrow_float64")
        | ("sqlite", "sqlite_real") => "Float",
        ("postgres", "pg_timestamp")
        | ("mysql", "my_datetime")
        | ("duckdb", "arrow_timestamp_us")
        | ("sqlite", "sqlite_timestamp_text_us") => "Timestamp",
        ("postgres", "pg_timestamptz")
        | ("mysql", "my_timestamp")
        | ("duckdb", "arrow_timestamp_us_utc")
        | ("sqlite", "sqlite_instant_text_us" | "sqlite_instant_integer_us") => "Instant",
        ("postgres", "pg_date")
        | ("mysql", "my_date")
        | ("duckdb", "arrow_date32")
        | ("sqlite", "sqlite_date_text") => "Date",
        ("postgres", "pg_uuid")
        | ("mysql", "my_uuid_bytes")
        | ("duckdb", "arrow_uuid_fixed_size_binary_16")
        | ("sqlite", "sqlite_uuid_blob") => "UUID",
        ("postgres", "pg_bytea")
        | ("mysql", "my_blob" | "my_varbinary")
        | ("duckdb", "arrow_binary")
        | ("sqlite", "sqlite_blob") => "Bytes",
        ("postgres", "pg_json" | "pg_jsonb")
        | ("mysql", "my_json")
        | ("duckdb", "arrow_json_utf8") => "Json",
        _ => return None,
    })
}

/// `word1`, `word2` and so on, but for the names of the sources and of the query.
fn free<'a>(
    word: &'a str,
    sources: &'a [Source],
    query: &'a str,
) -> impl Iterator<Item = String> + 'a {
    let taken = move |name: &str| name == query || sources.iter().any(|s| s.name == name);
    let names = (1..).map(move |n: usize| format!("{word}{n}"));
    names.filter(move |name| !taken(name))
}

/// The names of the shapes of the contract's sources.
pub fn shapes(sources: &[Source], query: &str) -> Vec<String> {
    let names = free("ImportedRow", sources, query);
    names.take(sources.len()).collect()
}

/// One name for each ordered list of labels.
pub(crate) fn enums<'a>(sources: &'a [Source], query: &str) -> Vec<(&'a [String], String)> {
    let mut lists: Vec<&[String]> = Vec::new();
    for field in sources.iter().flat_map(|source| &source.fields) {
        if !field.labels.is_empty() && !lists.contains(&field.labels.as_slice()) {
            lists.push(&field.labels);
        }
    }
    (lists.into_iter().zip(free("ImportedEnum", sources, query))).collect()
}

/// The names of the unique keys that the importer adds to a shape with these fields.
pub fn key_names(fields: &[Field]) -> impl Iterator<Item = String> {
    let more = (2..).map(|n: usize| format!("imported_key_{n}"));
    let names = std::iter::once("imported_key".to_owned()).chain(more);
    names.filter(move |name| fields.iter().all(|field| field.name != *name))
}

/// The enums, shapes and sources, with the keys of each. A refusal names the part of the contract.
pub(crate) fn declare(
    sources: &[Source],
    query: &str,
    dialect: &str,
    keys: &[Key],
) -> Located<String> {
    let mut text = String::new();
    let mut names = BTreeSet::from([query_name(query)?.to_owned()]);
    let enums = enums(sources, query);
    for (labels, name) in &enums {
        text.extend(["enum ", name, ": ", &labels.join(", "), "\n\n"]);
    }
    for (source, shape) in sources.iter().zip(shapes(sources, query)) {
        if source.name == query {
            return Err("query_taken".into());
        }
        let refused = |word: &'static str| Refusal::from(word).of("source", &source.name);
        let ours = |name: Result<_, _>| name.map_err(|_| refused("contract_name"));
        if !names.insert(ours(relation_name(&source.name))?.to_owned()) || source.fields.is_empty()
        {
            return Err(refused("contract_binding"));
        }
        text.extend(["shape ", &shape, ":\n"]);
        let (mut logical, mut physical) = (BTreeSet::new(), BTreeSet::new());
        for field in &source.fields {
            let refused =
                |inner: Refusal| inner.of("field", &field.name).of("source", &source.name);
            let ours = |name: Result<_, _>| name.map_err(|_| refused("contract_name".into()));
            if !logical.insert(ours(pietto_name(&field.name))?)
                || !physical.insert(ours(name(&field.column))?)
            {
                return Err(refused("contract_column".into()));
            }
            let named = enums.iter().find(|(labels, _)| *labels == field.labels);
            let ty = match (field.decimal, named) {
                (Some((p, s)), _) => format!("Decimal({p}, {s})"),
                (None, Some((_, name))) => name.clone(),
                (None, None) => self::logical(field, dialect)
                    .ok_or_else(|| {
                        refused(Refusal::from("sql_storage").of("storage", &field.storage))
                    })?
                    .to_owned(),
            };
            let optional = if field.nullable { " | None" } else { "" };
            text.extend(["    ", &field.name, ": ", &ty, optional, "\n"]);
        }
        let own = keys.iter().filter(|(s, _)| *s == source.name);
        for ((_, fields), name) in own.zip(key_names(&source.fields)) {
            text.extend(["    ", &name, " = unique(", &fields.join(", "), ")\n"]);
        }
        let relation = ours(name(&source.relation))?;
        let target = match dialect {
            "postgres" | "mysql" => format!(
                "{dialect}.table(\"{}.{relation}\")",
                ours(name(&source.namespace))?
            ),
            "sqlite" if source.namespace == "main" => format!("sqlite.table(\"{relation}\")"),
            "duckdb" if source.namespace == "arrow" => format!("duckdb.arrow(\"{relation}\")"),
            _ => return Err(refused("contract_binding")),
        };
        text.extend([
            "\nsource ",
            &source.name,
            ": ",
            &shape,
            " = ",
            &target,
            "\n\n",
        ]);
    }
    Ok(text)
}

pub fn select_only(query: &Query) -> Result<&Select, &'static str> {
    let s = query.body.as_select().ok_or("sql_unsupported")?;
    if query.with.is_some()
        || query.limit_clause.is_some()
        || query.fetch.is_some()
        || !query.locks.is_empty()
        || query.for_clause.is_some()
        || query.settings.is_some()
        || query.format_clause.is_some()
        || !query.pipe_operators.is_empty()
        || s.flavor != SelectFlavor::Standard
        || !s.optimizer_hints.is_empty()
        || s.distinct.is_some()
        || s.select_modifiers.is_some()
        || s.top.is_some()
        || s.projection.is_empty()
        || s.exclude.is_some()
        || s.into.is_some()
        || !s.lateral_views.is_empty()
        || s.prewhere.is_some()
        || !s.connect_by.is_empty()
        || !s.cluster_by.is_empty()
        || !s.distribute_by.is_empty()
        || !s.sort_by.is_empty()
        || s.having.is_some()
        || !s.named_window.is_empty()
        || s.qualify.is_some()
        || s.value_table_mode.is_some()
    {
        return Err("sql_unsupported");
    }
    Ok(s)
}

pub fn plain_table(
    relation: &TableFactor,
) -> Result<
    (
        &sqlparser::ast::ObjectName,
        Option<&sqlparser::ast::TableAlias>,
    ),
    &'static str,
> {
    let TableFactor::Table {
        name,
        alias,
        args: None,
        with_hints,
        version: None,
        with_ordinality: false,
        partitions,
        json_path: None,
        sample: None,
        index_directives,
        inheritance: None,
    } = relation
    else {
        return Err("sql_unsupported");
    };
    if !with_hints.is_empty() || !partitions.is_empty() || !index_directives.is_empty() {
        return Err("sql_unsupported");
    }
    Ok((name, alias.as_ref()))
}

// SQL value functions may be parsed as bare columns.
pub fn value_function(id: &Ident) -> bool {
    id.quote_style.is_none()
        && matches!(
            id.value.to_ascii_lowercase().as_str(),
            "user"
                | "session_user"
                | "system_user"
                | "current_user"
                | "current_role"
                | "current_catalog"
                | "current_schema"
                | "current_date"
                | "current_time"
                | "current_timestamp"
                | "localtime"
                | "localtimestamp"
        )
}

/// Stands before the module's name of a column that the server knows by no name. No SQL text that
/// converts has the character, so only a `*` that is written out reads such a column.
pub(crate) const UNNAMED: char = '\u{f0000}';

/// Whether the expression is such a column.
pub(crate) fn unnamed(expr: &Expr) -> bool {
    let name = match expr {
        Expr::Identifier(id) => Some(id),
        Expr::CompoundIdentifier(path) => path.last(),
        _ => None,
    };
    name.is_some_and(|id| id.value.starts_with(UNNAMED))
}

/// Whether the name is `true` or `false` in any letters. SQLite gives an output of the name, `AS TRUE`,
/// only a number for the queries that read it from a derived table or a CTE: `column2`.
pub(crate) fn sqlite_number(name: &str) -> bool {
    name.eq_ignore_ascii_case("true") || name.eq_ignore_ascii_case("false")
}

/// Whether SQLite reads the constant `true` or `false` as a label of the SELECT. It does in every
/// clause but the SELECT list, also in a query within the clause.
pub(crate) fn sqlite_labels(select: &Select, constant: bool) -> bool {
    let word = constant.to_string();
    select.projection.iter().any(|item| {
        matches!(item, SelectItem::ExprWithAlias { alias, .. } if alias.value.eq_ignore_ascii_case(&word))
    })
}

/// The name that MySQL gives an output without a label that is a constant: `n` for `'n'`, and for
/// `' n'` too, since it leaves out the spaces and control characters before the text.
pub(crate) fn mysql_constant(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Nested(expr) => mysql_constant(expr),
        Expr::Value(v) => Some(match &v.value {
            Value::SingleQuotedString(text) | Value::DoubleQuotedString(text) => {
                (text.trim_start_matches(|c| c <= ' ' || c == '\u{7f}')).to_owned()
            }
            value => value.to_string(),
        }),
        _ => None,
    }
}

/// [`mysql_constant`], or the name of a column behind a `+`, which MySQL leaves out.
pub(crate) fn mysql_name(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Nested(expr)
        | Expr::UnaryOp {
            op: UnaryOperator::Plus,
            expr,
        } => mysql_name(expr),
        Expr::Identifier(id) => Some(id.value.clone()),
        Expr::CompoundIdentifier(path) => path.last().map(|id| id.value.clone()),
        expr => mysql_constant(expr),
    }
}

/// The name that PostgreSQL gives the value of a cast whose argument has none: the last word of
/// the type as its catalog has it. A cast to another type has no rule.
pub(crate) fn type_word(to: &DataType) -> String {
    match to {
        DataType::BigInt(_) => "int8".to_owned(),
        DataType::Numeric(_) | DataType::Decimal(_) | DataType::Dec(_) => "numeric".to_owned(),
        DataType::Varchar(_) | DataType::CharacterVarying(_) => "varchar".to_owned(),
        DataType::Custom(name, _) => (name.0.last().and_then(|word| word.as_ident()))
            .and_then(|id| identifier(id).ok())
            .unwrap_or_default(),
        to => to.to_string().to_ascii_lowercase(),
    }
}

pub(crate) fn exact<'a>(id: &'a Ident, dialect: &str) -> R<&'a str> {
    let spelling = name(&id.value)?;
    match id.quote_style {
        Some('`') if dialect == "mysql" => return Ok(spelling),
        Some('"') if dialect != "mysql" => return Ok(spelling),
        Some(_) => return Err("sql_identifier"),
        None => {}
    }
    let lower = spelling.to_ascii_lowercase();
    let word = lower.as_str();
    if dialect == "mysql" {
        return if mysql_word(word) {
            Err("sql_identifier")
        } else {
            Ok(spelling)
        };
    }
    // The shared keyword table also includes ordinary names such as SQLite main.id.
    if !matches!(word, "id" | "main" | "minutes")
        && sqlparser::keywords::ALL_KEYWORDS
            .iter()
            .any(|w| w.eq_ignore_ascii_case(word))
    {
        return Err("sql_identifier");
    }
    if dialect == "sqlite" && word == "isnull" {
        return Err("sql_identifier");
    }
    Ok(spelling)
}

// DuckDB permits a wider vocabulary after a dot and after AS in a projection.
pub(crate) fn head<'a>(id: &'a Ident, dialect: &str) -> R<&'a str> {
    let word = exact(id, dialect)?;
    if dialect == "duckdb"
        && id.quote_style.is_none()
        && duckdb_reserved(&word.to_ascii_lowercase())
    {
        return Err("sql_identifier");
    }
    Ok(word)
}

// REGION is a keyword in other dialects. DuckDB 2.0.1
// resolves it in column position, including after a dot.
pub(crate) fn column_name<'a>(id: &'a Ident, dialect: &str, first: bool) -> R<&'a str> {
    if dialect == "duckdb" && id.quote_style.is_none() && id.value.eq_ignore_ascii_case("region") {
        Ok(id.value.as_str())
    } else if dialect == "mysql" && id.quote_style.is_none() && !first {
        // MySQL reads any word after a dot as a name: `tpch.part`.
        name(&id.value)
    } else if first {
        head(id, dialect)
    } else {
        exact(id, dialect)
    }
}
