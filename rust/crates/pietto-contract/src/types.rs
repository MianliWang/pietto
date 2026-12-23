//! The one table of each target from a catalog column type to the contract storages that
//! describe it, shared by `draft` and `check`. A type with no storage kind gets none: the draft
//! never substitutes another type.

use crate::snapshot::{Column, ColumnType};

/// A contract storage: its kind and members.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Storage {
    pub kind: &'static str,
    pub length: Option<i64>,
    pub precision: Option<i64>,
    pub scale: Option<i64>,
}

impl Storage {
    fn plain(kind: &'static str) -> Self {
        Self {
            kind,
            length: None,
            precision: None,
            scale: None,
        }
    }

    /// As the contract writes it, `my_varchar(40)` or `pg_numeric(15, 2)`.
    #[must_use]
    pub fn text(&self) -> String {
        match (self.length, self.precision, self.scale) {
            (Some(length), _, _) => format!("{}({length})", self.kind),
            (_, Some(p), Some(s)) => format!("{}({p}, {s})", self.kind),
            _ => self.kind.to_owned(),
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
    Date,
    Uuid,
    Bytes,
    Json,
}

impl Logical {
    /// Whether `==` compares a column of each type, as `pietto check` decides it.
    #[must_use]
    pub fn compares(self, other: Self) -> bool {
        let class = |one| match one {
            Self::Int | Self::Decimal(..) | Self::Float => 0,
            Self::Timestamp | Self::Date => 1,
            Self::Bool => 2,
            Self::Text => 3,
            Self::Uuid => 4,
            Self::Bytes => 5,
            Self::Json => 6,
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
            Self::Date => "Date".to_owned(),
            Self::Uuid => "UUID".to_owned(),
            Self::Bytes => "Bytes".to_owned(),
            Self::Json => "Json".to_owned(),
        }
    }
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

/// The largest Text length of a column whose type states none.
#[must_use]
pub fn unbounded_characters(dialect: &str) -> i64 {
    match dialect {
        "postgres" => 1_073_741_823,
        "duckdb" => 2_147_483_647,
        _ => 1_000_000_000,
    }
}

/// The `int_range` an Int storage can hold.
#[must_use]
pub fn int_range(kind: &str) -> (&'static str, &'static str) {
    match kind {
        "pg_int2" | "my_smallint" => ("-32768", "32767"),
        "pg_int4" | "my_int" => ("-2147483648", "2147483647"),
        _ => ("-9223372036854775808", "9223372036854775807"),
    }
}

/// The Text domain values each target's emission accepts: encoding, collation, padding.
#[must_use]
pub fn text_domain(dialect: &str) -> (&'static str, &'static str, &'static str) {
    match dialect {
        "postgres" => ("UTF8", "C", "NO PAD"),
        "mysql" => ("utf8mb4", "utf8mb4_0900_bin", "NO PAD"),
        "duckdb" => ("UTF8", "C", "NO PAD"),
        _ => ("UTF-8", "BINARY", "NO PAD"),
    }
}

/// `numeric(p, s)` from PostgreSQL's typmod; `None` when unconstrained.
fn numeric_typmod(typmod: i64) -> Option<(i64, i64)> {
    if typmod < 4 {
        return None;
    }
    let packed = typmod - 4;
    // PostgreSQL 15 and later keep the scale as an 11-bit signed number.
    Some(((packed >> 16) & 0xffff, ((packed & 0x7ff) ^ 1024) - 1024))
}

/// A Decimal the language admits, `1 <= p <= 65` and `0 <= s <= p`, that the target holds.
fn decimal(kind: &'static str, p: i64, s: i64, limit: i64) -> Option<(Storage, Logical)> {
    ((1..=limit.min(65)).contains(&p) && (0..=p).contains(&s)).then_some((
        Storage {
            kind,
            length: None,
            precision: Some(p),
            scale: Some(s),
        },
        Logical::Decimal(p, s),
    ))
}

/// Every storage that describes `column`, first the one a new shape takes; empty when none.
#[must_use]
pub fn storages(column: &Column) -> Vec<(Storage, Logical)> {
    let one = |kind, logical| vec![(Storage::plain(kind), logical)];
    match &column.sql_type {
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
            // The routes read only `timestamp(6)`: `timestamp` states no precision, and
            // `timestamp(p)` with p < 6 rounds microseconds away.
            1114 if *typmod == 6 => one("pg_timestamp", Logical::Timestamp),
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
            ..
        } => {
            if column_type.contains("unsigned") {
                return Vec::new();
            }
            match data_type.as_str() {
                "smallint" => one("my_smallint", Logical::Int),
                "int" => one("my_int", Logical::Int),
                "bigint" => one("my_bigint", Logical::Int),
                "tinyint" if column_type == "tinyint(1)" => one("my_bool01", Logical::Bool),
                "double" => one("my_double", Logical::Float),
                "decimal" => match (precision, scale) {
                    (Some(p), Some(s)) => decimal("my_decimal", *p, *s, 65).into_iter().collect(),
                    _ => Vec::new(),
                },
                "date" => one("my_date", Logical::Date),
                // The route compares COLUMN_TYPE, as for `binary(16)` below.
                "datetime" if column_type == "datetime(6)" => {
                    one("my_datetime", Logical::Timestamp)
                }
                "json" => one("my_json", Logical::Json),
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
                            kind: "my_varbinary",
                            length: Some(*n),
                            precision: None,
                            scale: None,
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
            "BLOB" => one("arrow_binary", Logical::Bytes),
            "JSON" => one("arrow_json_utf8", Logical::Json),
            _ if name.starts_with("DECIMAL(") => match (precision, scale) {
                (Some(p), Some(s)) => decimal("arrow_decimal128", *p, *s, 38)
                    .into_iter()
                    .collect(),
                _ => Vec::new(),
            },
            _ => Vec::new(),
        },
        // A column of a STRICT table (the snapshot reader marks any other relation unreadable),
        // declared as `sqlite_file` admits it; each row's value is checked when the route reads it.
        ColumnType::Sqlite { declared } => match declared.to_ascii_uppercase().as_str() {
            "INT" | "INTEGER" => vec![
                (Storage::plain("sqlite_integer"), Logical::Int),
                (Storage::plain("sqlite_bool01"), Logical::Bool),
            ],
            "REAL" => one("sqlite_real", Logical::Float),
            "TEXT" => vec![
                (Storage::plain("sqlite_text"), Logical::Text),
                (Storage::plain("sqlite_date_text"), Logical::Date),
                (
                    Storage::plain("sqlite_timestamp_text_us"),
                    Logical::Timestamp,
                ),
            ],
            "BLOB" => vec![
                (Storage::plain("sqlite_blob"), Logical::Bytes),
                (Storage::plain("sqlite_uuid_blob"), Logical::Uuid),
            ],
            _ => Vec::new(),
        },
        ColumnType::Postgres { .. } => Vec::new(),
    }
}

/// The storage for a field of type `logical` over `column`, if one describes both.
#[must_use]
pub fn storage_for(column: &Column, logical: Logical) -> Option<Storage> {
    storages(column)
        .into_iter()
        .find(|(_, l)| *l == logical)
        .map(|(storage, _)| storage)
}

#[cfg(test)]
#[allow(clippy::panic, clippy::unwrap_used, clippy::expect_used)] // tests
mod tests {
    use super::*;

    fn column(sql_type: ColumnType) -> Column {
        Column {
            ordinal: 1,
            name: "c".to_owned(),
            type_text: String::new(),
            sql_type,
            not_null: false,
            collation: None,
            generated: false,
            invisible: false,
        }
    }

    fn pg(oid: i64, typmod: i64) -> Vec<String> {
        storages(&column(ColumnType::Postgres {
            oid,
            typmod,
            namespace: "pg_catalog".to_owned(),
            name: String::new(),
            typtype: "b".to_owned(),
        }))
        .iter()
        .map(|(s, l)| format!("{} {}", s.text(), l.text()))
        .collect()
    }

    #[test]
    fn postgres_numeric_and_timestamp() {
        assert_eq!(pg(1700, 655_367), ["pg_numeric(10, 3) Decimal(10, 3)"]);
        assert_eq!(pg(1700, 4_259_844), ["pg_numeric(65, 0) Decimal(65, 0)"]);
        assert!(pg(1700, 4_325_380).is_empty(), "numeric(66): no Decimal");
        assert!(pg(1700, -1).is_empty(), "unconstrained numeric");
        assert!(pg(1700, 329_730).is_empty(), "numeric(5, -2)");
        assert_eq!(pg(1114, 6), ["pg_timestamp Timestamp"]);
        assert!(pg(1114, -1).is_empty(), "timestamp without a precision");
        assert!(pg(1114, 0).is_empty(), "timestamp(0)");
        assert_eq!(pg(1043, 14), ["pg_varchar(10) Text"]);
        assert_eq!(pg(1043, -1), ["pg_varchar Text"]);
        assert_eq!(pg(1042, 14), ["pg_char(10) Text"]);
        assert!(pg(1042, -1).is_empty(), "bpchar without a length");
    }

    fn lite(declared: &str) -> Vec<(&'static str, String)> {
        storages(&column(ColumnType::Sqlite {
            declared: declared.to_owned(),
        }))
        .into_iter()
        .map(|(s, l)| (s.kind, l.text()))
        .collect()
    }

    #[test]
    fn sqlite_strict_declared_types() {
        assert_eq!(lite("integer")[0], ("sqlite_integer", "Int".to_owned()));
        assert_eq!(lite("TEXT")[0], ("sqlite_text", "Text".to_owned()));
        for declared in [
            "ANY",
            "BIGINT",
            "VARCHAR(25)",
            "DATE",
            "BOOLEAN",
            "NUMERIC",
            "",
        ] {
            assert!(lite(declared).is_empty(), "{declared}");
        }
    }

    fn mysql(data_type: &str, column_type: &str) -> Vec<(&'static str, Logical)> {
        storages(&column(ColumnType::Mysql {
            data_type: data_type.to_owned(),
            column_type: column_type.to_owned(),
            max_characters: Some(16),
            precision: Some(10),
            scale: Some(2),
            datetime_precision: None,
            character_set: Some("utf8mb4".to_owned()),
        }))
        .into_iter()
        .map(|(s, l)| (s.kind, l))
        .collect()
    }

    /// The table agrees with the routes' own rules: each PostgreSQL and MySQL storage it gives
    /// is one whose result type code the rows reader expects of that column, a Timestamp or UUID
    /// storage only a column of the catalog type the routes require, and each SQLite storage a
    /// column declared as `sqlite_file` admits for its logical type.
    #[test]
    fn agrees_with_the_routes() {
        use pietto_emit::_project::project_sqlite_emission::STORAGES;
        use pietto_exec::_project::project_execution_reader::CODES;
        use pietto_exec::_project::project_execution_source::temporal_uuid_catalog;
        use pietto_execution::execution::_sqlite::DECLARED;
        let code = |kind: &str| CODES.iter().find(|(k, _)| *k == kind).map(|(_, c)| *c);
        let catalog = |logical: Logical| match logical {
            Logical::Timestamp => Some(temporal_uuid_catalog(true)),
            Logical::Uuid => Some(temporal_uuid_catalog(false)),
            _ => None,
        };
        // PostgreSQL: the routes' type oids and others, under each kind of type modifier.
        let mut produced = std::collections::BTreeSet::new();
        let oids = CODES
            .iter()
            .filter(|(k, _)| k.starts_with("pg_"))
            .map(|(_, oid)| *oid)
            .chain([700, 1042, 1043, 1083, 1184, 1266]);
        for oid in oids {
            for typmod in [-1, 0, 3, 6, 14, 655_367, 4_259_844, 4_325_380] {
                let found = storages(&column(ColumnType::Postgres {
                    oid,
                    typmod,
                    namespace: "pg_catalog".to_owned(),
                    name: String::new(),
                    typtype: "b".to_owned(),
                }));
                for (storage, logical) in found {
                    assert_eq!(code(storage.kind), Some(oid), "{}", storage.kind);
                    if let Some(((want, modifier), _)) = catalog(logical) {
                        assert_eq!((oid, typmod), (want, modifier), "{}", storage.kind);
                    }
                    produced.insert(storage.kind);
                }
            }
        }
        let routes: std::collections::BTreeSet<&str> = CODES
            .iter()
            .map(|(k, _)| *k)
            .filter(|k| k.starts_with("pg_"))
            .collect();
        assert_eq!(produced, routes, "every PostgreSQL storage of the routes");
        // MySQL: the protocol type code of each information_schema DATA_TYPE.
        const PROTOCOL: &[(&str, i64)] = &[
            ("tinyint", 1),
            ("smallint", 2),
            ("int", 3),
            ("double", 5),
            ("bigint", 8),
            ("date", 10),
            ("datetime", 12),
            ("json", 245),
            ("decimal", 246),
            ("tinyblob", 252),
            ("blob", 252),
            ("mediumblob", 252),
            ("longblob", 252),
            ("varchar", 253),
            ("char", 254),
            ("tinytext", 252),
            ("text", 252),
            ("mediumtext", 252),
            ("longtext", 252),
            ("varbinary", 253),
            ("binary", 254),
        ];
        let column_types = |data_type: &'static str| match data_type {
            "tinyint" => vec!["tinyint(1)", "tinyint(4)"],
            "datetime" => vec!["datetime", "datetime(3)", "datetime(6)"],
            "binary" => vec!["binary(15)", "binary(16)"],
            other => vec![other],
        };
        for &(data_type, protocol) in PROTOCOL {
            for column_type in column_types(data_type) {
                for (kind, logical) in mysql(data_type, column_type) {
                    assert_eq!(code(kind), Some(protocol), "{kind}");
                    if let Some((_, want)) = catalog(logical) {
                        assert_eq!(column_type, want, "{kind}");
                    }
                }
            }
            assert!(mysql(data_type, &format!("{data_type} unsigned")).is_empty());
        }
        // SQLite: the declared types of a STRICT table, and some only another table may have.
        for declared in [
            "INT",
            "integer",
            "REAL",
            "Text",
            "BLOB",
            "ANY",
            "NUMERIC",
            "BIGINT",
            "VARCHAR(25)",
            "DATE",
            "DATETIME",
            "BOOLEAN",
            "",
        ] {
            let admitted: Vec<(&str, String)> = DECLARED
                .iter()
                .filter(|(_, kinds)| kinds.contains(&declared.to_ascii_uppercase().as_str()))
                .filter_map(|(tag, _)| {
                    let (_, kind) = STORAGES.iter().find(|(t, _)| t == tag)?;
                    Some((*kind, (*tag).to_owned()))
                })
                .collect();
            assert_eq!(lite(declared), admitted, "{declared}");
        }
    }
}
