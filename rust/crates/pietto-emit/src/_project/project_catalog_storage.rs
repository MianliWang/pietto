//! The one table of each target from a catalog column type to the contract storages that
//! describe it: one rule for `pietto contract` and the execution routes. A type with no storage
//! kind gets none: the draft never substitutes another type.
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

use super::project_mysql_enum::Comparison;
use pyvalue::json::Value;

use crate::_project::project_sql_emission_contract::{BoundField, retained_json, str_of};
use crate::_project::project_sql_emission_rows::{int_of, representation_parts};
use crate::_project::project_sqlite_decimals as decimals;

/// A column's type as its target's catalog states it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ColumnType {
    Postgres {
        oid: i64,
        typmod: i64,
        namespace: String,
        /// What `CREATE TYPE ... AS ENUM` made, None for any other type.
        enumeration: Option<EnumType>,
    },
    /// Contradictory snapshot facts prove no storage. Keep them for input comparison.
    PostgresNumericConflict {
        oid: i64,
        typmod: i64,
        namespace: String,
        name: String,
        kind: String,
        labels: Option<Vec<String>>,
    },
    Mysql {
        data_type: String,
        column_type: String,
        max_characters: Option<i64>,
        precision: Option<i64>,
        scale: Option<i64>,
        character_set: Option<String>,
        enum_comparison: Comparison,
    },
    Duckdb {
        name: String,
        precision: Option<i64>,
        scale: Option<i64>,
    },
    Sqlite {
        declared: String,
    },
    /// A column of a SQLite view that the view computes. SQLite states no type for it, or `BLOB`, and
    /// converts nothing beside its values, so a field of any type can read it; or, of a `numeric`
    /// one, `NUM`, and reads a text beside it as a number, so no field that keeps numbers as text can.
    SqliteComputed {
        numeric: bool,
    },
}

/// A type of PostgreSQL that lists its labels, in the order in which the server sorts them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnumType {
    pub schema: String,
    pub name: String,
    pub labels: Vec<String>,
}

/// The labels of an `enum` column, in the order in which its server sorts them; None for a column of
/// any other type.
#[must_use]
pub fn enum_labels(sql_type: &ColumnType) -> Option<Vec<String>> {
    match sql_type {
        ColumnType::Postgres { enumeration, .. } => Some(enumeration.as_ref()?.labels.clone()),
        ColumnType::Mysql { column_type, .. } => mysql_labels(column_type),
        ColumnType::PostgresNumericConflict { .. }
        | ColumnType::Duckdb { .. }
        | ColumnType::Sqlite { .. }
        | ColumnType::SqliteComputed { .. } => None,
    }
}

pub(super) fn mysql_labels(column_type: &str) -> Option<Vec<String>> {
    let mut rest = column_type.strip_prefix("enum(")?.strip_suffix(')')?;
    let mut labels = Vec::new();
    loop {
        // Each label between quotes, a quote in it written twice.
        let mut label = String::new();
        rest = rest.strip_prefix('\'')?;
        loop {
            let (part, after) = rest.split_once('\'')?;
            label.push_str(part);
            rest = after;
            match rest.strip_prefix('\'') {
                Some(after) => {
                    label.push('\'');
                    rest = after;
                }
                None => break,
            }
        }
        labels.push(label);
        match rest.strip_prefix(',') {
            Some(after) => rest = after,
            None => return rest.is_empty().then_some(labels),
        }
    }
}

/// A short name for a MySQL type whose spelling would put a long list of labels in a diagnostic.
#[must_use]
pub fn enum_summary(sql_type: &ColumnType) -> Option<String> {
    let ColumnType::Mysql {
        data_type,
        column_type,
        ..
    } = sql_type
    else {
        return None;
    };
    let long = column_type.len() > 256;
    match enum_labels(sql_type) {
        Some(labels) if long || labels.len() > 10 => {
            Some(format!("enum ({} labels)", labels.len()))
        }
        None if long && data_type == "enum" => Some("enum".to_owned()),
        _ => None,
    }
}

/// A contract storage: its kind and members.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Storage {
    pub kind: &'static str,
    /// The schema and the name of a type that the database's user made.
    pub named: Option<(String, String)>,
    pub length: Option<i64>,
    pub precision: Option<i64>,
    pub scale: Option<i64>,
    /// The decimal places of the seconds, 0 to 6.
    pub fractional_seconds: Option<i64>,
}

impl Storage {
    fn plain(kind: &'static str) -> Self {
        Self {
            kind,
            named: None,
            length: None,
            precision: None,
            scale: None,
            fractional_seconds: None,
        }
    }

    fn time(kind: &'static str, places: i64) -> Self {
        Self {
            fractional_seconds: Some(places),
            ..Self::plain(kind)
        }
    }

    /// As the contract writes it, `my_varchar(40)` or `pg_numeric(15, 2)`.
    #[must_use]
    pub fn text(&self) -> String {
        if let Some((schema, name)) = &self.named {
            return format!("{}({schema}.{name})", self.kind);
        }
        match (self.length, self.precision, self.scale) {
            (Some(length), _, _) => format!("{}({length})", self.kind),
            (_, Some(p), Some(s)) => format!("{}({p}, {s})", self.kind),
            _ => match self.fractional_seconds {
                Some(places) => format!("{}({places})", self.kind),
                None => self.kind.to_owned(),
            },
        }
    }
}

/// A logical field type of the language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Logical {
    Int,
    Bool,
    Text,
    Decimal(i64, i64),
    Float,
    Timestamp,
    Instant,
    Date,
    Uuid,
    Bytes,
    Json,
    /// A field of an `enum`, whichever it is.
    Enum,
}

/// A Text storage that names its column's length.
fn sized(kind: &'static str, length: i64) -> Vec<(Storage, Logical)> {
    let length = Some(length);
    let storage = Storage {
        length,
        ..Storage::plain(kind)
    };
    vec![(storage, Logical::Text)]
}

impl Logical {
    /// Whether `==` compares a column of each type, as `pietto check` decides it.
    #[must_use]
    pub fn compares(self, other: Self) -> bool {
        let class = |one| match one {
            Self::Int | Self::Decimal(..) | Self::Float => 0,
            Self::Timestamp | Self::Date => 1,
            Self::Instant => 7,
            Self::Bool => 2,
            Self::Text => 3,
            Self::Uuid => 4,
            Self::Bytes => 5,
            Self::Json => 6,
            Self::Enum => 8,
        };
        class(self) == class(other)
    }

    /// As Pietto source writes it.
    #[must_use]
    pub fn text(self) -> String {
        match self {
            Self::Int => "Int".to_owned(),
            Self::Bool => "Bool".to_owned(),
            Self::Text => "Text".to_owned(),
            Self::Decimal(p, s) => format!("Decimal({p}, {s})"),
            Self::Float => "Float".to_owned(),
            Self::Timestamp => "Timestamp".to_owned(),
            Self::Instant => "Instant".to_owned(),
            Self::Date => "Date".to_owned(),
            Self::Uuid => "UUID".to_owned(),
            Self::Bytes => "Bytes".to_owned(),
            Self::Json => "Json".to_owned(),
            Self::Enum => "enum".to_owned(),
        }
    }
}

/// The digits of a valid PostgreSQL `numeric(p, s)`. Only -1 means unconstrained.
#[must_use]
pub fn numeric_typmod(typmod: i64) -> Option<(i64, i64)> {
    if typmod < 4 {
        return None;
    }
    let packed = typmod - 4;
    // The signed scale occupies bits 0–10. Bits 11–15 are reserved. Keep all higher bits
    // when checking precision so an oversized snapshot integer cannot alias a valid type.
    let precision = packed >> 16;
    let scale = ((packed & 0x7ff) ^ 1024) - 1024;
    (packed & 0xf800 == 0 && (1..=1000).contains(&precision) && (-1000..=1000).contains(&scale))
        .then_some((precision, scale))
}

/// Whether a column is a PostgreSQL `numeric` whose type states no digits that a `Decimal` can have:
/// one without any, of more than 65, or of a scale outside `0 <= s <= p`. Every `Decimal` field reads
/// it, by the digits that the shape promises.
#[must_use]
pub fn open_numeric(sql_type: &ColumnType) -> bool {
    matches!(
        sql_type,
        ColumnType::Postgres { oid: 1700, namespace, typmod, .. }
            if namespace == "pg_catalog" && (*typmod == -1 || numeric_typmod(*typmod).is_some())
    ) && storages(sql_type).is_empty()
}

/// A Decimal the language admits, `1 <= p <= 65` and `0 <= s <= p`, that the target holds.
fn decimal(kind: &'static str, p: i64, s: i64, limit: i64) -> Option<(Storage, Logical)> {
    ((1..=limit.min(65)).contains(&p) && (0..=p).contains(&s)).then_some((
        Storage {
            precision: Some(p),
            scale: Some(s),
            ..Storage::plain(kind)
        },
        Logical::Decimal(p, s),
    ))
}

/// The decimal places of the seconds of a `timestamp` or a `timestamptz`: PostgreSQL keeps
/// microseconds where the column states none.
fn postgres_places(typmod: i64) -> Option<i64> {
    match typmod {
        -1 => Some(6),
        places => (0..=6).contains(&places).then_some(places),
    }
}

/// The same of a `DATETIME` or a `TIMESTAMP` by its COLUMN_TYPE, whole seconds where it states none.
fn mysql_places(column_type: &str, name: &str) -> Option<i64> {
    let places = column_type.strip_prefix(name)?;
    if places.is_empty() {
        return Some(0);
    }
    let places = places.strip_prefix('(')?.strip_suffix(')')?.parse().ok()?;
    (0..=6).contains(&places).then_some(places)
}

/// The storage of a time whose seconds have `places` decimal places.
fn timed(kind: &'static str, places: Option<i64>, logical: Logical) -> Vec<(Storage, Logical)> {
    let known = places.map(|places| (Storage::time(kind, places), logical));
    known.into_iter().collect()
}

/// Every storage that describes a column of `sql_type`, first the one a new shape takes; empty when
/// none.
#[must_use]
pub fn storages(sql_type: &ColumnType) -> Vec<(Storage, Logical)> {
    let one = |kind, logical| vec![(Storage::plain(kind), logical)];
    match sql_type {
        ColumnType::Postgres {
            enumeration: Some(of),
            ..
        } => vec![(
            Storage {
                named: Some((of.schema.clone(), of.name.clone())),
                ..Storage::plain("pg_enum")
            },
            Logical::Enum,
        )],
        ColumnType::Postgres {
            oid,
            typmod,
            namespace,
            ..
        } if namespace == "pg_catalog" => match oid {
            21 => one("pg_int2", Logical::Int),
            23 => one("pg_int4", Logical::Int),
            20 => one("pg_int8", Logical::Int),
            16 => one("pg_bool", Logical::Bool),
            25 => one("pg_text", Logical::Text),
            1043 if *typmod == -1 => one("pg_varchar", Logical::Text),
            1043 if *typmod > 4 => sized("pg_varchar", typmod - 4),
            // `bpchar` without a length is no `char(n)`.
            1042 if *typmod > 4 => sized("pg_char", typmod - 4),
            701 => one("pg_float8", Logical::Float),
            1700 => numeric_typmod(*typmod)
                .and_then(|(p, s)| decimal("pg_numeric", p, s, 65))
                .into_iter()
                .collect(),
            1082 => one("pg_date", Logical::Date),
            1114 => timed("pg_timestamp", postgres_places(*typmod), Logical::Timestamp),
            1184 => timed("pg_timestamptz", postgres_places(*typmod), Logical::Instant),
            2950 if *typmod == -1 => one("pg_uuid", Logical::Uuid),
            17 => one("pg_bytea", Logical::Bytes),
            114 => one("pg_json", Logical::Json),
            3802 => one("pg_jsonb", Logical::Json),
            _ => Vec::new(),
        },
        ColumnType::Mysql {
            data_type,
            column_type,
            max_characters,
            precision,
            scale,
            character_set,
            enum_comparison,
        } => {
            // ZEROFILL makes a column unsigned, and says so.
            if data_type != "enum" && column_type.contains("unsigned") {
                return match data_type.as_str() {
                    "tinyint" => one("my_utinyint", Logical::Int),
                    "smallint" => one("my_usmallint", Logical::Int),
                    "mediumint" => one("my_umediumint", Logical::Int),
                    "int" => one("my_uint", Logical::Int),
                    "bigint" => one("my_ubigint", Logical::Int),
                    _ => Vec::new(),
                };
            }
            match data_type.as_str() {
                "smallint" => one("my_smallint", Logical::Int),
                "mediumint" => one("my_mediumint", Logical::Int),
                "int" => one("my_int", Logical::Int),
                "bigint" => one("my_bigint", Logical::Int),
                "year" => one("my_year", Logical::Int),
                // `tinyint(1)` is the width that the server keeps of `BOOL`.
                "tinyint" => {
                    let mut either = vec![
                        (Storage::plain("my_tinyint"), Logical::Int),
                        (Storage::plain("my_bool01"), Logical::Bool),
                    ];
                    if column_type == "tinyint(1)" {
                        either.reverse();
                    }
                    either
                }
                "double" => one("my_double", Logical::Float),
                "decimal" => match (precision, scale) {
                    (Some(p), Some(s)) => decimal("my_decimal", *p, *s, 65).into_iter().collect(),
                    _ => Vec::new(),
                },
                "date" => one("my_date", Logical::Date),
                "datetime" => {
                    let places = mysql_places(column_type, data_type);
                    [Logical::Timestamp, Logical::Instant]
                        .into_iter()
                        .flat_map(|logical| timed("my_datetime", places, logical))
                        .collect()
                }
                "timestamp" => {
                    let places = mysql_places(column_type, data_type);
                    timed("my_timestamp", places, Logical::Instant)
                }
                "json" => one("my_json", Logical::Json),
                "enum" if character_set.as_deref() == Some("utf8mb4") => match enum_comparison {
                    Comparison::Distinct => one("my_enum", Logical::Enum),
                    _ => Vec::new(),
                },
                "tinyblob" | "blob" | "mediumblob" | "longblob" => one("my_blob", Logical::Bytes),
                "varchar" if character_set.as_deref() == Some("utf8mb4") => match max_characters {
                    Some(n @ 1..=16383) => sized("my_varchar", *n),
                    _ => Vec::new(),
                },
                "char" if character_set.as_deref() == Some("utf8mb4") => match max_characters {
                    Some(n @ 1..=255) => sized("my_char", *n),
                    _ => Vec::new(),
                },
                // The length of these four is in bytes.
                "tinytext" | "text" | "mediumtext" | "longtext"
                    if character_set.as_deref() == Some("utf8mb4") =>
                {
                    let bytes = match data_type.as_str() {
                        "tinytext" => 255,
                        "text" => 65_535,
                        "mediumtext" => 16_777_215,
                        _ => 4_294_967_295,
                    };
                    sized("my_text", bytes)
                }
                "varbinary" => match max_characters {
                    Some(n @ 1..=65535) => vec![(
                        Storage {
                            length: Some(*n),
                            ..Storage::plain("my_varbinary")
                        },
                        Logical::Bytes,
                    )],
                    _ => Vec::new(),
                },
                "binary" if column_type == "binary(16)" => one("my_uuid_bytes", Logical::Uuid),
                _ => Vec::new(),
            }
        }
        // The Arrow types DuckDB 2.0.1 exports these as (`to_arrow_table`); UUID exports as a
        // string and INTEGER as int32, which no Arrow storage describes.
        ColumnType::Duckdb {
            name,
            precision,
            scale,
        } => match name.as_str() {
            "BIGINT" => one("arrow_int64", Logical::Int),
            "BOOLEAN" => one("arrow_bool", Logical::Bool),
            "VARCHAR" => one("arrow_string", Logical::Text),
            "DOUBLE" => one("arrow_float64", Logical::Float),
            "DATE" => one("arrow_date32", Logical::Date),
            "TIMESTAMP" => one("arrow_timestamp_us", Logical::Timestamp),
            "TIMESTAMP WITH TIME ZONE" => one("arrow_timestamp_us_utc", Logical::Instant),
            "BLOB" => one("arrow_binary", Logical::Bytes),
            "JSON" => one("arrow_json_utf8", Logical::Json),
            _ if name.starts_with("DECIMAL(") => match (precision, scale) {
                (Some(p), Some(s)) if *name == format!("DECIMAL({p},{s})") => {
                    decimal("arrow_decimal128", *p, *s, 38)
                        .into_iter()
                        .collect()
                }
                _ => Vec::new(),
            },
            _ => Vec::new(),
        },
        // Each row's value is checked when the route reads it: a table that is not STRICT keeps
        // any value in any column.
        ColumnType::SqliteComputed { numeric } => match numeric {
            true => ["NUM", "REAL"].as_slice(),
            false => ["INT", "REAL", "TEXT", "BLOB"].as_slice(),
        }
        .iter()
        .map(|declared| (*declared).to_owned())
        .flat_map(|declared| storages(&ColumnType::Sqlite { declared }))
        .collect(),
        ColumnType::Sqlite { declared } => {
            let kept = |kind, logical| (Storage::plain(kind), logical);
            let day = kept("sqlite_date_text", Logical::Date);
            let time = kept("sqlite_timestamp_text_us", Logical::Timestamp);
            let utc = kept("sqlite_instant_text_us", Logical::Instant);
            let ticks = kept("sqlite_instant_integer_us", Logical::Instant);
            let flag = kept("sqlite_bool01", Logical::Bool);
            let whole = kept("sqlite_integer", Logical::Int);
            match affinity(declared) {
                Affinity::Integer => vec![whole, flag, ticks],
                Affinity::Real => one("sqlite_real", Logical::Float),
                Affinity::Text => vec![kept("sqlite_text", Logical::Text), day, time, utc],
                Affinity::Blob => vec![
                    kept("sqlite_blob", Logical::Bytes),
                    kept("sqlite_uuid_blob", Logical::Uuid),
                ],
                // A STRICT table gives ANY no affinity, and no storage names one of mixed values.
                Affinity::Numeric if declared.eq_ignore_ascii_case("ANY") => Vec::new(),
                // No Text: beside it SQLite reads the text '10' as a number. No Decimal: it keeps
                // '10.10' as the REAL 10.1.
                Affinity::Numeric => vec![day, time, utc, ticks, flag, whole],
            }
        }
        ColumnType::Postgres { .. } | ColumnType::PostgresNumericConflict { .. } => Vec::new(),
    }
}

/// What SQLite turns a value into that it stores in a column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Affinity {
    Integer,
    Text,
    Blob,
    Real,
    Numeric,
}

/// SQLite's rule (<https://www.sqlite.org/datatype3.html>, 3.1) for a column declared as
/// `declared`: the first of these words that stands anywhere in it.
#[must_use]
pub fn affinity(declared: &str) -> Affinity {
    let declared = declared.to_ascii_uppercase();
    let has = |words: &[&str]| words.iter().any(|word| declared.contains(word));
    if has(&["INT"]) {
        Affinity::Integer
    } else if has(&["CHAR", "CLOB", "TEXT"]) {
        Affinity::Text
    } else if declared.is_empty() || has(&["BLOB"]) {
        Affinity::Blob
    } else if has(&["REAL", "FLOA", "DOUB"]) {
        Affinity::Real
    } else {
        Affinity::Numeric
    }
}

/// What SQLite's `typeof` says of each value of the storage `kind`; `None` for another target's.
#[must_use]
pub fn sqlite_class(kind: &str) -> Option<&'static str> {
    match kind {
        "sqlite_integer" | "sqlite_bool01" | "sqlite_instant_integer_us" => Some("integer"),
        "sqlite_real" => Some("real"),
        "sqlite_text" | "sqlite_date_text" => Some("text"),
        "sqlite_timestamp_text_us" | "sqlite_instant_text_us" => Some("text"),
        "sqlite_blob" | "sqlite_uuid_blob" => Some("blob"),
        _ => decimals::Storage::of(kind).map(decimals::Storage::class),
    }
}

/// How a SQLite column declared as `declared` keeps a `Decimal`, which says nothing of the digits
/// that its values have.
#[must_use]
pub fn sqlite_decimal(declared: &str) -> Option<decimals::Storage> {
    match affinity(declared) {
        Affinity::Integer => Some(decimals::Storage::Integer),
        Affinity::Text => Some(decimals::Storage::Text),
        Affinity::Real => Some(decimals::Storage::Real),
        Affinity::Blob | Affinity::Numeric => None,
    }
}

/// The column of a SQLite view for which `PRAGMA table_xinfo` gives the type `declared`. `NUM` is
/// SQLite's own word for a CAST to REAL in both arms of a UNION or one to `NUMERIC`; a table's
/// column that is declared so looks the same.
#[must_use]
pub fn view_column(declared: &str) -> ColumnType {
    match affinity(declared) {
        Affinity::Blob => ColumnType::SqliteComputed { numeric: false },
        _ if declared == "NUM" => ColumnType::SqliteComputed { numeric: true },
        _ => ColumnType::Sqlite {
            declared: declared.to_owned(),
        },
    }
}

/// Whether a SQLite column of `sql_type` can keep a `Decimal` as `kept`.
#[must_use]
pub fn keeps_decimal(sql_type: &ColumnType, kept: decimals::Storage) -> bool {
    match sql_type {
        ColumnType::Sqlite { declared } => sqlite_decimal(declared) == Some(kept),
        ColumnType::SqliteComputed { numeric } => !numeric || kept != decimals::Storage::Text,
        _ => false,
    }
}

/// The storage for a field of type `logical` over a column of `sql_type`, if one describes both. A
/// `Decimal` of a computed column has none: nothing says which of the three it is.
#[must_use]
pub fn storage_for(sql_type: &ColumnType, logical: Logical) -> Option<Storage> {
    if let (ColumnType::Sqlite { declared }, Logical::Decimal(precision, _)) = (sql_type, logical) {
        let kept = sqlite_decimal(declared)?;
        let (kind, _) = decimals::STORAGES.iter().find(|(_, s)| *s == kept)?;
        return (precision <= kept.digits()).then(|| Storage::plain(kind));
    }
    if let Logical::Decimal(precision, _) = logical
        && open_numeric(sql_type)
    {
        return (precision <= 65).then(|| Storage::plain("pg_numeric"));
    }
    storages(sql_type)
        .into_iter()
        .find(|(_, l)| *l == logical)
        .map(|(storage, _)| storage)
}

/// The storage that a contract's `representation` states, as `kind(members)`, when no storage of a
/// column of `sql_type` is it.
#[must_use]
pub fn storage_mismatch(representation: &Value, sql_type: &ColumnType) -> Option<String> {
    let (storage, ..) = representation_parts(representation)?;
    let kind = str_of(storage.get("kind")?)?;
    let number = |member: &str| storage.get(member).and_then(int_of);
    let (length, precision, scale) = (number("length"), number("precision"), number("scale"));
    let fractional_seconds = number("fractional_seconds");
    let name = |member: &str| storage.get(member).and_then(str_of).map(str::to_owned);
    let named = name("schema").zip(name("name"));
    let same = storages(sql_type).iter().any(|(s, _)| {
        (s.kind, s.length, s.precision, s.scale) == (kind, length, precision, scale)
            && s.fractional_seconds == fractional_seconds
            && s.named == named
    }) || decimals::Storage::of(kind).is_some_and(|kept| keeps_decimal(sql_type, kept))
        || kind == "pg_numeric" && (precision, scale) == (None, None) && open_numeric(sql_type);
    (!same).then(|| {
        if let Some((schema, name)) = &named {
            return format!("{kind}({schema}.{name})");
        }
        let members: Vec<String> = [length, precision, scale, fractional_seconds]
            .into_iter()
            .flatten()
            .map(|member| member.to_string())
            .collect();
        match members.as_slice() {
            [] => kind.to_owned(),
            _ => format!("{kind}({})", members.join(", ")),
        }
    })
}

/// [`storage_mismatch`] of the storage that the contract gives `field`.
#[must_use]
pub fn stored_otherwise(field: &BoundField, sql_type: &ColumnType) -> Option<String> {
    match retained_json(&field.representation) {
        Some(value) => storage_mismatch(&value, sql_type),
        None => Some("unknown".to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_labels_of_a_mysql_enum_are_read_from_its_type() {
        let of = |column_type: &str| {
            enum_labels(&ColumnType::Mysql {
                data_type: "enum".to_owned(),
                column_type: column_type.to_owned(),
                character_set: Some("utf8mb4".to_owned()),
                enum_comparison: Comparison::Unproved,
                max_characters: None,
                precision: None,
                scale: None,
            })
        };
        for (column_type, labels) in [
            ("enum('sad','ok','happy')", &["sad", "ok", "happy"][..]),
            ("enum('it''s','a,b','''','')", &["it's", "a,b", "'", ""]),
        ] {
            assert_eq!(of(column_type).unwrap(), labels, "{column_type}");
        }
        for other in [
            "enum()",
            "enum('a'",
            "enum('a' 'b')",
            "enum('a',)",
            "set('a','b')",
            "varchar(9)",
        ] {
            assert_eq!(of(other), None, "{other}");
        }
    }

    /// An `_ai_ci` collation takes `ok` and `OK` for one, so no storage describes their column.
    #[test]
    fn a_collation_that_merges_two_labels_has_no_storage() {
        let of = |labels: &str, collation: Option<&str>, positions: Option<&[usize]>| {
            ColumnType::Mysql {
                data_type: "enum".to_owned(),
                column_type: format!("enum({labels})"),
                character_set: Some("utf8mb4".to_owned()),
                enum_comparison: super::super::project_mysql_enum::comparison(
                    &format!("enum({labels})"),
                    collation,
                    Some(255),
                    positions,
                )
                .unwrap(),
                max_characters: Some(255),
                precision: None,
                scale: None,
            }
        };
        let merged_labels = |column: &ColumnType| match column {
            ColumnType::Mysql {
                enum_comparison: Comparison::Merged { labels, .. },
                ..
            } => Some(labels.clone()),
            _ => None,
        };
        for (labels, collation, merged) in [
            ("'ok','sad','OK'", Some("utf8mb4_0900_ai_ci"), true),
            ("'ok','OK'", Some("utf8mb4_cs_0900_ai_ci"), true),
            ("'ok','OK'", None, true),
            ("'ok','OK'", Some("utf8mb4_0900_as_cs"), false),
            ("'ok','OK'", Some("utf8mb4_ja_0900_as_cs_ks"), false),
            ("'ok','OK'", Some("utf8mb4_bin"), false),
            ("'ok','sad','iv','yv'", Some("utf8mb4_0900_ai_ci"), false),
        ] {
            let proof = match collation {
                Some("utf8mb4_cs_0900_ai_ci") => Some(&[1, 2][..]),
                Some("utf8mb4_ja_0900_as_cs_ks") => Some(&[][..]),
                _ => None,
            };
            // A dump with an explicit character set but no COLLATE.
            let column = of(labels, collation.or(Some("utf8mb4_general_ci")), proof);
            let expected = merged.then(|| ["ok", "OK"].map(str::to_owned));
            assert_eq!(merged_labels(&column), expected, "{labels} {collation:?}");
            assert_eq!(storages(&column).is_empty(), merged);
        }
        for collation in [
            None,
            Some("utf8mb4_future_as_cs"),
            Some("utf8mb4_hu_0900_as_cs"),
        ] {
            assert!(storages(&of("'Ccs','CsCs'", collation, None)).is_empty());
        }
        for collation in ["utf8mb4_tr_0900_ai_ci", "utf8mb4_turkish_ci"] {
            assert_eq!(
                merged_labels(&of("'I','i'", Some(collation), Some(&[]))),
                None
            );
            assert!(merged_labels(&of("'IN','In'", Some(collation), Some(&[1, 2]))).is_some());
        }
        for (labels, collation) in [
            ("'ddzs','dzsdzs'", "utf8mb4_hu_0900_ai_ci"),
            ("'jam','iam'", "utf8mb4_la_0900_ai_ci"),
            ("'uva','VUA'", "utf8mb4_roman_ci"),
            ("'my','mi'", "utf8mb4_lv_0900_ai_ci"),
            ("'ach','ac'", "utf8mb4_lithuanian_ci"),
            ("'ccs','cscs'", "utf8mb4_hu_0900_ai_ci"),
        ] {
            assert!(merged_labels(&of(labels, Some(collation), Some(&[1, 2]))).is_some());
            let other = Some("utf8mb4_0900_ai_ci");
            assert_eq!(merged_labels(&of(labels, other, None)), None, "{labels}");
        }
    }
}
