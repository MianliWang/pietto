//! What `draft` writes for a column that a storage of the type table describes.

use pietto_emit::_project::project_catalog_storage::{Affinity, ColumnType, affinity};
pub use pietto_emit::_project::project_catalog_storage::{Logical, Storage, storage_for, storages};

use crate::snapshot::Column;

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
        "my_tinyint" => ("-128", "127"),
        "my_mediumint" => ("-8388608", "8388607"),
        "my_utinyint" => ("0", "255"),
        "my_usmallint" => ("0", "65535"),
        "my_umediumint" => ("0", "16777215"),
        "my_uint" => ("0", "4294967295"),
        // An Int is no larger; a value that is fails where a statement reads it.
        "my_ubigint" => ("0", "9223372036854775807"),
        "my_year" => ("0", "2155"),
        _ => ("-9223372036854775808", "9223372036854775807"),
    }
}

/// The Text domain that each target's SQL compares by: encoding, collation, padding.
#[must_use]
pub fn text_domain(dialect: &str) -> (&'static str, &'static str, &'static str) {
    match dialect {
        "postgres" => ("UTF8", "C", "NO PAD"),
        "mysql" => ("utf8mb4", "utf8mb4_0900_bin", "NO PAD"),
        "duckdb" => ("UTF8", "C", "NO PAD"),
        _ => ("UTF-8", "BINARY", "NO PAD"),
    }
}

/// The type that a new shape gives `column`, if a storage describes it. None for a SQLite column
/// whose declared type names none of the types that it can keep, such as `NUMERIC` or no type, or
/// that a view computes. None also for a SQLite column whose name is empty, which no contract names.
#[must_use]
pub fn shape_type(column: &Column) -> Option<Logical> {
    if matches!(column.sql_type, ColumnType::SqliteComputed { .. }) || column.name.is_empty() {
        return None;
    }
    if let ColumnType::Sqlite { declared } = &column.sql_type
        && (declared.is_empty() || affinity(declared) == Affinity::Numeric)
    {
        let declared = declared.to_ascii_uppercase();
        return [
            ("DATETIME", Logical::Timestamp),
            ("TIMESTAMP", Logical::Timestamp),
            ("DATE", Logical::Date),
            ("BOOL", Logical::Bool),
        ]
        .into_iter()
        .find_map(|(word, logical)| declared.contains(word).then_some(logical));
    }
    let (_, logical) = storages(&column.sql_type).into_iter().next()?;
    Some(logical)
}

#[cfg(test)]
#[allow(clippy::panic, clippy::unwrap_used, clippy::expect_used)] // tests
mod tests {
    use super::*;

    fn pg(oid: i64, typmod: i64) -> Vec<String> {
        storages(&ColumnType::Postgres {
            oid,
            typmod,
            namespace: "pg_catalog".to_owned(),
            enumeration: None,
        })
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
        assert_eq!(pg(1114, 6), ["pg_timestamp(6) Timestamp"]);
        assert_eq!(pg(1114, -1), ["pg_timestamp(6) Timestamp"]);
        assert_eq!(pg(1114, 0), ["pg_timestamp(0) Timestamp"]);
        assert_eq!(pg(1184, 3), ["pg_timestamptz(3) Instant"]);
        assert_eq!(pg(1184, -1), ["pg_timestamptz(6) Instant"]);
        assert!(pg(1184, 7).is_empty(), "no such precision");
        assert_eq!(pg(1043, 14), ["pg_varchar(10) Text"]);
        assert_eq!(pg(1043, -1), ["pg_varchar Text"]);
        assert_eq!(pg(1042, 14), ["pg_char(10) Text"]);
        assert!(pg(1042, -1).is_empty(), "bpchar without a length");
    }

    /// A `numeric` whose own digits no Decimal has takes a field declared Decimal, whatever its digits,
    /// and no new shape.
    #[test]
    fn a_numeric_without_digits_takes_the_digits_of_the_field() {
        use pietto_emit::_project::project_catalog_storage::storage_mismatch;
        use pietto_emit::_project::project_sql_emission_contract::read_contract;
        let numeric = |typmod: i64| ColumnType::Postgres {
            oid: 1700,
            typmod,
            namespace: "pg_catalog".to_owned(),
            enumeration: None,
        };
        let stated = |digits: &str| {
            let text = format!(
                r#"{{"storage":{{"kind":"pg_numeric",{digits}}},"nullable":true,"domain":{{}}}}"#
            );
            read_contract(text.as_bytes()).unwrap().0
        };
        let open = stated(r#""precision":null,"scale":null"#);
        let sized = stated(r#""precision":10,"scale":3"#);
        // No digits, numeric(66), numeric(5, -2).
        for typmod in [-1, 4_325_380, 329_730] {
            let found = storage_for(&numeric(typmod), Logical::Decimal(20, 4)).unwrap();
            assert_eq!(
                (found.text(), found.precision),
                ("pg_numeric".to_owned(), None)
            );
            assert_eq!(storage_for(&numeric(typmod), Logical::Int), None);
            assert_eq!(storage_for(&numeric(typmod), Logical::Decimal(66, 0)), None);
            assert_eq!(storage_mismatch(&open, &numeric(typmod)), None);
            let told = storage_mismatch(&sized, &numeric(typmod));
            assert_eq!(told.as_deref(), Some("pg_numeric(10, 3)"));
        }
        let ten = numeric(655_367);
        assert_eq!(storage_for(&ten, Logical::Decimal(20, 4)), None);
        assert_eq!(storage_mismatch(&open, &ten).as_deref(), Some("pg_numeric"));
        assert_eq!(storage_mismatch(&sized, &ten), None);
    }

    /// The text of the stated storage has every member that the column can differ in.
    #[test]
    fn a_stated_storage_is_told_with_its_members() {
        use pietto_emit::_project::project_catalog_storage::storage_mismatch;
        use pietto_emit::_project::project_sql_emission_contract::read_contract;
        let milliseconds = ColumnType::Postgres {
            oid: 1114,
            typmod: 3,
            namespace: "pg_catalog".to_owned(),
            enumeration: None,
        };
        for (storage, text) in [
            (r#""kind":"pg_int8""#, "pg_int8"),
            (r#""kind":"pg_varchar","length":20"#, "pg_varchar(20)"),
            (
                r#""kind":"pg_numeric","precision":18,"scale":2"#,
                "pg_numeric(18, 2)",
            ),
            (
                r#""kind":"pg_timestamp","fractional_seconds":6"#,
                "pg_timestamp(6)",
            ),
        ] {
            let stated = format!(r#"{{"storage":{{{storage}}},"nullable":true,"domain":{{}}}}"#);
            let (stated, _) = read_contract(stated.as_bytes()).unwrap();
            assert_eq!(
                storage_mismatch(&stated, &milliseconds).as_deref(),
                Some(text)
            );
        }
    }

    fn lite(declared: &str) -> Vec<(&'static str, String)> {
        storages(&ColumnType::Sqlite {
            declared: declared.to_owned(),
        })
        .into_iter()
        .map(|(s, l)| (s.kind, l.text()))
        .collect()
    }

    #[test]
    fn sqlite_decimal_storage_follows_the_declared_type() {
        let stored = |declared: &str, precision| {
            let declared = declared.to_owned();
            storage_for(
                &ColumnType::Sqlite { declared },
                Logical::Decimal(precision, 2),
            )
            .map(|storage| storage.kind)
        };
        assert_eq!(stored("INT", 18), Some("sqlite_decimal_integer"));
        assert_eq!(stored("text", 18), Some("sqlite_decimal_text"));
        assert_eq!(stored("REAL", 15), Some("sqlite_decimal_real"));
        assert_eq!(stored("bigint", 18), Some("sqlite_decimal_integer"));
        assert_eq!(stored("varchar(20)", 18), Some("sqlite_decimal_text"));
        assert_eq!(stored("DOUBLE PRECISION", 15), Some("sqlite_decimal_real"));
        for (declared, precision) in [
            ("INTEGER", 19),
            ("REAL", 16),
            ("BLOB", 4),
            ("DECIMAL(10,2)", 10),
            ("", 4),
        ] {
            assert_eq!(stored(declared, precision), None, "{declared}");
        }
    }

    /// Each declared type with the affinity that SQLite 3.53.1 gave the column: what it stored of
    /// '10', 5 and 7.0.
    #[test]
    fn sqlite_storages_follow_the_affinity() {
        let whole = ["Int", "Bool", "Instant"].as_slice();
        let text = ["Text", "Date", "Timestamp", "Instant"].as_slice();
        let bytes = ["Bytes", "UUID"].as_slice();
        let any = ["Date", "Timestamp", "Instant", "Instant", "Bool", "Int"].as_slice();
        for (declared, fields, shape) in [
            ("integer", whole, Some("Int")),
            ("BIGINT UNSIGNED", whole, Some("Int")),
            ("TINYINT(1)", whole, Some("Int")),
            // `INT` stands in both, and comes first.
            ("FLOATING POINT", whole, Some("Int")),
            ("CHARINT", whole, Some("Int")),
            ("TEXT", text, Some("Text")),
            ("NVARCHAR(25)", text, Some("Text")),
            ("clob", text, Some("Text")),
            ("BLOBCHAR", text, Some("Text")),
            ("BLOB", bytes, Some("Bytes")),
            ("REALBLOB", bytes, Some("Bytes")),
            ("", bytes, None),
            ("REAL", &["Float"], Some("Float")),
            ("DOUBLE PRECISION", &["Float"], Some("Float")),
            ("float", &["Float"], Some("Float")),
            ("DATETIME", any, Some("Timestamp")),
            ("timestamp", any, Some("Timestamp")),
            ("DATE", any, Some("Date")),
            ("BOOLEAN", any, Some("Bool")),
            ("DECIMAL(10,2)", any, None),
            ("NUM", any, None),
            ("STRING", any, None),
            ("ANY", &[], None),
        ] {
            let kept: Vec<String> = lite(declared).into_iter().map(|(_, t)| t).collect();
            assert_eq!(kept, fields, "{declared}");
            let column = Column {
                ordinal: 1,
                name: "x".to_owned(),
                type_text: declared.to_owned(),
                sql_type: ColumnType::Sqlite {
                    declared: declared.to_owned(),
                },
                not_null: false,
                collation: None,
                collation_names: Vec::new(),
                generated: false,
                invisible: None,
            };
            let named = shape_type(&column).map(|logical| logical.text());
            assert_eq!(named.as_deref(), shape, "{declared}");
        }
    }

    /// SQLite converts nothing beside a value that a view computes, so each storage can name it, and
    /// nothing says which of the three a `Decimal` has.
    #[test]
    fn a_computed_column_of_a_sqlite_view_takes_a_field_of_each_type() {
        use pietto_emit::_project::project_catalog_storage::{storage_mismatch, view_column};
        use pietto_emit::_project::project_sql_emission_contract::read_contract;
        let computed = ColumnType::SqliteComputed { numeric: false };
        let fields: std::collections::BTreeSet<String> =
            storages(&computed).iter().map(|(_, t)| t.text()).collect();
        let each = [
            "Bool",
            "Bytes",
            "Date",
            "Float",
            "Instant",
            "Int",
            "Text",
            "Timestamp",
            "UUID",
        ];
        assert_eq!(fields.iter().collect::<Vec<_>>(), each);
        assert_eq!(storage_for(&computed, Logical::Decimal(9, 2)), None);
        for kind in ["integer", "text", "real"] {
            let stated = format!(
                r#"{{"storage":{{"kind":"sqlite_decimal_{kind}"}},"nullable":true,"domain":{{}}}}"#
            );
            let (stated, _) = read_contract(stated.as_bytes()).unwrap();
            assert_eq!(storage_mismatch(&stated, &computed), None, "{kind}");
            // Beside a column of type NUM SQLite reads the text '10' as a number.
            let mismatch = storage_mismatch(&stated, &view_column("NUM"));
            assert_eq!(mismatch.is_some(), kind == "text", "{kind}");
        }
        let fields: std::collections::BTreeSet<String> = (storages(&view_column("NUM")).iter())
            .map(|(_, t)| t.text())
            .collect();
        let numbers = each
            .into_iter()
            .filter(|t| !["Bytes", "Text", "UUID"].contains(t));
        assert!(fields.iter().eq(numbers), "{fields:?}");
        let declared = "num".to_owned();
        assert_eq!(view_column("num"), ColumnType::Sqlite { declared });
    }

    fn mysql(data_type: &str, column_type: &str) -> Vec<(&'static str, Logical)> {
        storages(&ColumnType::Mysql {
            data_type: data_type.to_owned(),
            column_type: column_type.to_owned(),
            max_characters: Some(16),
            precision: Some(10),
            scale: Some(2),
            character_set: Some("utf8mb4".to_owned()),
            enum_comparison: pietto_emit::_project::project_mysql_enum::Comparison::Unproved,
        })
        .into_iter()
        .map(|(s, l)| (s.kind, l))
        .collect()
    }

    /// The table agrees with the routes' own rules: each PostgreSQL and MySQL storage it gives
    /// is one whose result type code the rows reader expects of that column, and a UUID storage only
    /// a column of the one type whose values they read. `sqlite_file` reads the table itself.
    #[test]
    fn agrees_with_the_routes() {
        use pietto_exec::_project::project_execution_reader::CODES;
        let code = |kind: &str| CODES.iter().find(|(k, _)| *k == kind).map(|(_, c)| *c);
        let catalog = |logical: Logical| match logical {
            Logical::Uuid => Some(((2950, -1), "binary(16)")),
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
                let found = storages(&ColumnType::Postgres {
                    oid,
                    typmod,
                    namespace: "pg_catalog".to_owned(),
                    enumeration: None,
                });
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
            ("mediumint", 9),
            ("year", 13),
            ("smallint", 2),
            ("int", 3),
            ("double", 5),
            ("bigint", 8),
            ("date", 10),
            ("datetime", 12),
            ("timestamp", 7),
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
            "tinyint" => vec!["tinyint", "tinyint(1)", "tinyint unsigned"],
            "smallint" => vec!["smallint", "smallint unsigned"],
            "mediumint" => vec!["mediumint", "mediumint(5) unsigned zerofill"],
            "int" => vec!["int", "int unsigned"],
            "bigint" => vec!["bigint", "bigint unsigned"],
            "datetime" => vec!["datetime", "datetime(3)", "datetime(6)"],
            "timestamp" => vec!["timestamp", "timestamp(3)", "timestamp(6)"],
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
            if !data_type.ends_with("int") {
                assert!(mysql(data_type, &format!("{data_type} unsigned")).is_empty());
            }
        }
    }
}
