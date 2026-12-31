//! The sources of an emission contract, as the converter names and types them.
use std::collections::{BTreeMap, BTreeSet};

use pietto_contract::draft::{entry_relation, find_column, label_name};
use pietto_contract::snapshot::{Relation, Snapshot};
use pietto_emit::_project::project_catalog_storage::{ColumnType, enum_labels, storage_mismatch};
use pietto_emit::_project::project_sql_emission_rows::BINARY_COLLATIONS;
use pietto_emit::_project::{project_duckdb_contract, project_sqlite_contract};
use pyvalue::json::Value;

use crate::R;
use crate::convert::{Field, Source, WhyLeftOut, logical};
use crate::json::{array, boolean, count, find, get, is, object, read, string, text};
use crate::refusal::{Located, Refusal};

/// The collation of a text column of which no input says how it compares.
pub const NOT_STATED: &str = "(not stated)";

fn field(value: &Value) -> R<&str> {
    text(value).ok_or("contract_field")
}

/// The release that a contract names for the target.
fn release(dialect: &str) -> R<&'static str> {
    Ok(match dialect {
        "postgres" => pietto_emit::postgres_release!(),
        "mysql" => pietto_emit::mysql_release!(),
        "duckdb" => project_duckdb_contract::RELEASE,
        "sqlite" => project_sqlite_contract::RELEASE,
        _ => return Err("sql_dialect"),
    })
}

/// The sources of a contract for `dialect` whose one module is `main.pietto`.
pub fn sources(contract: &str, dialect: &str) -> Located<Vec<Source>> {
    sources_from(contract, dialect, None, false)
}

/// A key from a different state of a table cannot prove an order or join.
pub fn sources_from(
    contract: &str,
    dialect: &str,
    snapshot: Option<&Snapshot>,
    migrate: bool,
) -> Located<Vec<Source>> {
    let c = read(contract)?;
    let target = [
        ("family", string(dialect)),
        ("release", string(release(dialect)?)),
    ];
    if *get(&c, "target") != object(target) || !is(get(&c, "format"), "pietto.emission-contract.v1")
    {
        return Err("contract_target".into());
    }
    let items = array(get(&c, "sources")).ok_or("contract_sources")?;
    if items.is_empty() || items.len() > 256 {
        return Err("contract_sources".into());
    }
    let scan = if dialect == "duckdb" {
        project_duckdb_contract::SCAN
    } else {
        "relation_rows"
    };
    let named = |(i, s): (usize, &Value)| {
        let ours = is(get(get(s, "selector"), "module"), "main.pietto");
        let read = if ours {
            source(s, scan, dialect).and_then(|source| {
                if let Some(snapshot) = snapshot
                    && let Some(table) = described(snapshot, &source)
                {
                    check_key_table(snapshot, table, &source, s, migrate)?;
                }
                Ok(source)
            })
        } else {
            Err("contract_source".into())
        };
        read.map_err(|r| r.of("source", &entry(get(get(s, "selector"), "name"), i)))
    };
    items.iter().enumerate().map(named).collect()
}

/// The complete keys that the module can declare, in the snapshot's order.
/// The validation and the declaration must use the same physical columns.
pub fn key_fields<'a>(
    snapshot: &Snapshot,
    table: &Relation,
    source: &'a Source,
) -> Vec<Vec<&'a Field>> {
    if table.keys.is_empty() {
        return Vec::new();
    }
    let mut fields = BTreeMap::new();
    for field in &source.fields {
        if let Some(column) = find_column(snapshot, table, &field.column) {
            fields
                .entry(&column.name)
                .and_modify(|f| *f = None)
                .or_insert(Some(field));
        }
    }
    table
        .keys
        .iter()
        .filter(|k| k.unproven.is_none() && !k.columns.is_empty())
        .filter_map(|k| {
            k.columns
                .iter()
                .map(|name| fields.get(name).copied().flatten())
                .collect()
        })
        .collect()
}

fn check_key_table(
    snapshot: &Snapshot,
    table: &Relation,
    source: &Source,
    entry: &Value,
    migrate: bool,
) -> Located<()> {
    let key_columns: BTreeSet<_> = key_fields(snapshot, table, source)
        .into_iter()
        .flatten()
        .map(|field| &field.column)
        .collect();
    if key_columns.is_empty() {
        return Ok(());
    }
    let fields = array(get(entry, "fields")).ok_or("contract_fields")?;
    for (field, value) in source.fields.iter().zip(fields) {
        let column = find_column(snapshot, table, &field.column);
        let representation = get(value, "representation");
        // Migration uses target types even to decide which source comparisons
        // are admitted. Native import only needs storage evidence for keys.
        // Its dump can omit the charset of an unrelated MySQL VARCHAR.
        if column.is_none_or(|c| {
            !field.nullable && !c.not_null
                || (migrate || key_columns.contains(&field.column))
                    && !registers(&c.sql_type, &field.storage)
                    && (storage_mismatch(representation, &c.sql_type).is_some()
                        || enum_labels(&c.sql_type).is_some_and(|labels| labels != field.labels))
        }) {
            return Err(Refusal::from("contract_key_table").of("field", &field.name));
        }
    }
    Ok(())
}

/// Whether the Arrow column that a DuckDB contract describes keeps each value of the database's
/// column, whose type DuckDB itself exports as another one. A dump keeps an alias of these types.
fn registers(column: &ColumnType, storage: &str) -> bool {
    let ColumnType::Duckdb { name, .. } = column else {
        return false;
    };
    let types: &[&str] = match storage {
        "arrow_int64" => &[
            "INTEGER", "SMALLINT", "INT2", "INT16", "SHORT", "TINYINT", "INT1",
        ],
        "arrow_string" | "arrow_uuid_fixed_size_binary_16" => &["UUID", "GUID"],
        _ => &[],
    };
    types.iter().any(|ty| name.eq_ignore_ascii_case(ty))
}

/// The premise that the compiler counts as the one at `position`: those of the environment come
/// first, then those of each source.
pub fn premise(contract: &str, position: usize) -> Option<String> {
    let c = read(contract).ok()?;
    let of = |owner: &Value, list| -> Vec<Option<String>> {
        let name = text(get(get(owner, "selector"), "name"));
        let premises = array(get(owner, list)).into_iter().flatten();
        let key = |p| {
            text(get(p, "key")).map(|key| match name {
                Some(name) => format!("source {name}, premise {key}"),
                None => format!("premise {key}"),
            })
        };
        premises.map(key).collect()
    };
    let sources = array(get(&c, "sources")).into_iter().flatten();
    let premises = of(&c, "environment").into_iter();
    let mut premises = premises.chain(sources.flat_map(|s| of(s, "premises")));
    premises.nth(position)?
}

/// How a message names a source or a field of the contract: by its name, or its position from 1.
fn entry(name: &Value, index: usize) -> String {
    text(name).map_or_else(|| (index + 1).to_string(), str::to_owned)
}

fn decimal(repr: &Value, dialect: &str, kind: &str) -> R<Option<(u8, u8)>> {
    let (max_precision, max_scale) = match (dialect, kind) {
        ("postgres", "pg_numeric") => (65, 65),
        ("mysql", "my_decimal") => (65, 30),
        ("duckdb", "arrow_decimal128") => (38, 38),
        ("sqlite", "sqlite_decimal_integer" | "sqlite_decimal_text") => (18, 18),
        ("sqlite", "sqlite_decimal_real") => (15, 15),
        _ => return Ok(None),
    };
    let domain = get(repr, "domain");
    // A storage of SQLite has only its kind, and a `numeric` may state no digits.
    let storage = match (dialect, get(repr, "storage")) {
        ("sqlite", _) => domain,
        ("postgres", open)
            if ["precision", "scale"]
                .iter()
                .all(|key| find(open, key) == Some(&Value::Null)) =>
        {
            domain
        }
        (_, storage) => storage,
    };
    let number = |name: &str| match get(storage, name) {
        Value::Int(n) => n
            .decimal_unlimited()
            .parse::<u8>()
            .map_err(|_| "sql_storage"),
        _ => Err("sql_storage"),
    };
    let (p, s) = (number("precision")?, number("scale")?);
    if !(1..=max_precision).contains(&p)
        || s > p.min(max_scale)
        || !is(get(domain, "kind"), "decimal")
        || ["precision", "scale"].map(|k| get(domain, k))
            != ["precision", "scale"].map(|k| get(storage, k))
    {
        return Err("sql_storage");
    }
    Ok(Some((p, s)))
}

/// The labels of an `enum`, which has to be one that a module can declare.
fn labels(repr: &Value, storage: &str) -> R<Vec<String>> {
    if !matches!(storage, "pg_enum" | "my_enum") {
        return Ok(Vec::new());
    }
    let labels = array(get(get(repr, "domain"), "labels")).unwrap_or_default();
    let named = |label| Some(text(label).filter(|label| label_name(label))?.to_owned());
    let labels: Option<Vec<String>> = labels.iter().map(named).collect();
    labels.filter(|l| !l.is_empty()).ok_or("sql_storage")
}

/// The collation of a `Text` column that does not compare and order by bytes. A contract of DuckDB
/// or SQLite names the comparison of Pietto's SQL, and the column can declare another one.
fn collation(domain: &Value, dialect: &str) -> Option<String> {
    let name = text(find(domain, "collation")?)?;
    match dialect {
        "duckdb" | "sqlite" => Some(NOT_STATED.to_owned()),
        _ => (!binary(dialect).contains(&name)).then(|| name.to_owned()),
    }
}

/// The collations that compare and order by bytes.
fn binary(dialect: &str) -> &'static [&'static str] {
    match dialect {
        "postgres" => BINARY_COLLATIONS[0],
        "mysql" => BINARY_COLLATIONS[1],
        _ => &[],
    }
}

/// The one relation of the `--from` files that a source of the contract reads. SQLite finds a
/// table in any letter case; `contract check` asks for the exact name, which its route needs.
pub fn described<'s>(snapshot: &'s Snapshot, source: &Source) -> Option<&'s Relation> {
    let found = if snapshot.dialect == "sqlite" {
        let of = |r: &&Relation| {
            r.namespace == source.namespace && r.name.eq_ignore_ascii_case(&source.relation)
        };
        snapshot.relations.iter().filter(of).collect()
    } else {
        entry_relation(snapshot, &source.namespace, &source.relation)
    };
    match found[..] {
        [relation] => Some(relation),
        _ => None,
    }
}

/// Adds what the files of `--from` state of the source's table: its columns without a field, and
/// the collation of each text column that the contract declares to order by bytes and that has
/// another one, or of which it says nothing. With `unstated` that is also a column whose collation
/// no file states, as where none has the table or the column: a draft declares the order of bytes
/// there too.
pub fn describe(source: &mut Source, snapshot: &Snapshot, unstated: bool) {
    let dialect = snapshot.dialect.as_str();
    let relation = described(snapshot, source).filter(|r| !r.unstated());
    let mut mapped = BTreeSet::new();
    for field in &mut source.fields {
        let column = relation.and_then(|r| find_column(snapshot, r, &field.column));
        mapped.insert(column.map(|c| c.name.as_str()));
        if logical(field, dialect) != Some("Text") {
            continue;
        }
        let bytes = |name: &String| binary(dialect).contains(&name.as_str());
        let names = column.map_or(&[][..], |c| &c.collation_names);
        // PostgreSQL's `default` is no collation's name.
        let stated = column.and_then(|c| c.collation.as_ref());
        let own = (names.first()).or(stated.filter(|c| *c != "default"));
        match own {
            Some(own) if !names.iter().any(bytes) => field.collation = Some(own.clone()),
            // A UUID has none: DuckDB compares it by its value, however a constant spells it.
            None if column.is_some_and(|c| registers(&c.sql_type, &field.storage)) => {
                field.collation = Some("UUID".to_owned());
            }
            None if unstated && field.collation.is_none() => {
                field.collation = Some(NOT_STATED.to_owned());
            }
            _ => {}
        }
    }
    // A file without a column of the contract is of another state of the table: it lists nothing.
    let Some(relation) = relation.filter(|_| !mapped.contains(&None)) else {
        return;
    };
    let others = relation.columns.iter();
    let others = others.filter(|c| !mapped.contains(&Some(c.name.as_str())));
    source.left_out = Some(others.map(WhyLeftOut::of).collect());
}

/// One entry of a contract whose every column has a field, whatever its module.
pub(crate) fn source(s: &Value, scan: &str, dialect: &str) -> Located<Source> {
    if !is(get(s, "scan"), scan) {
        return Err("contract_source".into());
    }
    let items = array(get(s, "fields")).ok_or("contract_fields")?;
    let ordered = |(i, f): &(usize, &Value)| find(f, "ordinal") == Some(&count(*i));
    if let Some((i, f)) = items.iter().enumerate().find(|f| !ordered(f)) {
        let name = entry(get(f, "name"), i);
        return Err(Refusal::from("contract_ordinal").of("field", &name));
    }
    project_source(s, dialect)
}

/// The source of one entry in a contract of any project, which can leave a column out.
pub fn project_source(s: &Value, dialect: &str) -> Located<Source> {
    let sel = get(s, "selector");
    let relation = get(s, "relation");
    if !is(get(sel, "kind"), "source") || field(get(relation, "namespace"))?.is_empty() {
        return Err("contract_source".into());
    }
    let items = array(get(s, "fields")).ok_or("contract_fields")?;
    let fields = (items.iter().enumerate())
        .map(|(i, f)| column(f, dialect).map_err(|r| r.of("field", &entry(get(f, "name"), i))))
        .collect::<Located<_>>()?;
    Ok(Source {
        name: field(get(sel, "name"))?.into(),
        namespace: field(get(relation, "namespace"))?.into(),
        relation: field(get(relation, "name"))?.into(),
        fields,
        left_out: None,
    })
}

fn column(f: &Value, dialect: &str) -> Located<Field> {
    let repr = get(f, "representation");
    let storage = field(get(get(repr, "storage"), "kind"))?;
    // A DATETIME that holds UTC is the `Instant` that a TIMESTAMP is.
    let storage = match storage {
        "my_datetime" if is(get(get(repr, "domain"), "kind"), "instant") => "my_timestamp",
        storage => storage,
    };
    let refused = |word| Refusal::from(word).of("storage", storage);
    let decimal = decimal(repr, dialect, storage).map_err(refused)?;
    let labels = labels(repr, storage).map_err(refused)?;
    Ok(Field {
        name: field(get(f, "name"))?.into(),
        column: field(get(f, "column"))?.into(),
        storage: storage.into(),
        decimal,
        nullable: boolean(get(repr, "nullable")).ok_or("contract_nullable")?,
        collation: collation(get(repr, "domain"), dialect),
        labels,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use pietto_emit::_project::project_sql_emission_contract;

    #[test]
    fn a_contract_gives_its_sources_or_names_the_part_that_does_not_read() {
        let contract = r#"{"environment":[],"format":"pietto.emission-contract.v1","sources":[{
            "fields":[{"ordinal":0,"name":"cents","column":"amount","representation":{
                "storage":{"kind":"my_decimal","precision":9,"scale":2},"nullable":true,
                "domain":{"scale":2,"precision":9,"kind":"decimal"}}}],
            "premises":[],"relation":{"namespace":"app","name":"rows"},"scan":"relation_rows",
            "selector":{"kind":"source","module":"main.pietto","name":"entries"}}],
            "target":{"release":"@","family":"mysql"}}"#
            .replace('@', pietto_emit::mysql_release!());
        let read =
            |text: &str, dialect| sources(text, dialect).map(|s| (s[0].fields[0].decimal, s.len()));
        assert_eq!(read(&contract, "mysql"), Ok((Some((9, 2)), 1)));
        let field = "source entries, field cents";
        for (old, new, word, part) in [
            (
                "\"ordinal\":0",
                "\"ordinal\":0.0",
                "contract_ordinal",
                field,
            ),
            (
                "\"scale\":2,",
                "\"scale\":31,",
                "sql_storage",
                "source entries, field cents, storage my_decimal",
            ),
            (
                "\"nullable\":true",
                "\"nullable\":1",
                "contract_nullable",
                field,
            ),
            (
                "\"name\":\"cents\"",
                "\"name\":7",
                "contract_field",
                "source entries, field 1",
            ),
            (
                "main.pietto",
                "other.pietto",
                "contract_source",
                "source entries",
            ),
            ("\"family\"", "\"release\"", "invalid_or_duplicate_json", ""),
        ] {
            let refusal = read(&contract.replacen(old, new, 1), "mysql").unwrap_err();
            assert_eq!(
                (refusal.word, refusal.part.unwrap_or_default().as_str()),
                (word, part)
            );
        }
        assert_eq!(read(&contract, "postgres").unwrap_err(), "contract_target");
        assert_eq!(read(&contract, "oracle").unwrap_err(), "sql_dialect");
    }

    /// A contract field and the name of its type. Check the fixture against both the
    /// contract reader and the compiler's storage rules, which the importer does not run.
    fn representation(kind: &str, dialect: &str, open: bool) -> (String, &'static str) {
        use pietto_contract::types::{int_range, text_domain};
        use pietto_emit::_project::project_sql_emission_ast::resolved_representation_problem;
        use pietto_emit::_project::{project_duckdb_emission, project_sqlite_emission};
        use pietto_emit::py::BoolOrStr;

        let size = r#","precision":9,"scale":2"#;
        let extra = match kind {
            "pg_enum" => r#","schema":"app","name":"mood""#,
            "pg_numeric" if open => r#","precision":null,"scale":null"#,
            "pg_numeric" | "my_decimal" | "arrow_decimal128" => size,
            "pg_char" | "pg_varchar" | "my_char" | "my_varchar" | "my_text" | "my_varbinary" => {
                r#","length":255"#
            }
            "pg_timestamp" | "pg_timestamptz" | "my_datetime" | "my_timestamp" => {
                r#","fractional_seconds":6"#
            }
            _ => "",
        };
        let (tag, domain) = match kind {
            "pg_enum" | "my_enum" => (
                "Enum",
                r#"{"kind":"enum","labels":["sad","ok","happy"]}"#.to_owned(),
            ),
            "pg_numeric"
            | "my_decimal"
            | "arrow_decimal128"
            | "sqlite_decimal_integer"
            | "sqlite_decimal_text"
            | "sqlite_decimal_real" => ("Decimal", format!(r#"{{"kind":"decimal"{size}}}"#)),
            "pg_text" | "pg_varchar" | "pg_char" | "my_varchar" | "my_char" | "my_text"
            | "arrow_string" | "sqlite_text" => {
                let (encoding, collation, padding) = text_domain(dialect);
                (
                    "Text",
                    format!(
                        r#"{{"kind":"text","max_characters":255,"encoding":"{encoding}","collation":"{collation}","padding":"{padding}"}}"#
                    ),
                )
            }
            "pg_bool" | "my_bool01" | "arrow_bool" | "sqlite_bool01" => {
                ("Bool", r#"{"kind":"bool01"}"#.to_owned())
            }
            "pg_float8" | "my_double" | "arrow_float64" | "sqlite_real" => (
                "Float",
                r#"{"kind":"finite_float","format":"binary64"}"#.to_owned(),
            ),
            "pg_date" | "my_date" | "arrow_date32" | "sqlite_date_text" => {
                ("Date", r#"{"kind":"date"}"#.to_owned())
            }
            "pg_timestamp" | "my_datetime" | "arrow_timestamp_us" | "sqlite_timestamp_text_us" => {
                ("Timestamp", r#"{"kind":"timestamp"}"#.to_owned())
            }
            "pg_timestamptz"
            | "my_timestamp"
            | "arrow_timestamp_us_utc"
            | "sqlite_instant_text_us"
            | "sqlite_instant_integer_us" => ("Instant", r#"{"kind":"instant"}"#.to_owned()),
            "pg_uuid"
            | "my_uuid_bytes"
            | "arrow_uuid_fixed_size_binary_16"
            | "sqlite_uuid_blob" => (
                "UUID",
                r#"{"kind":"uuid","encoding":"standard_bytes"}"#.to_owned(),
            ),
            "pg_bytea" | "my_blob" | "my_varbinary" | "arrow_binary" | "sqlite_blob" => {
                ("Bytes", r#"{"kind":"bytes"}"#.to_owned())
            }
            "pg_json" | "pg_jsonb" | "my_json" | "arrow_json_utf8" => {
                ("Json", r#"{"kind":"json"}"#.to_owned())
            }
            _ => {
                let (min, max) = int_range(kind);
                (
                    "Int",
                    format!(r#"{{"kind":"int_range","min":"{min}","max":"{max}"}}"#),
                )
            }
        };
        let repr = format!(
            r#"{{"storage":{{"kind":"{kind}"{extra}}},"nullable":true,"domain":{domain}}}"#
        );
        let value = read(&repr).unwrap();
        let validate = match dialect {
            "duckdb" => project_duckdb_contract::_representation,
            "sqlite" => project_sqlite_contract::_representation,
            _ => project_sql_emission_contract::_representation,
        };
        let mut errors = Vec::new();
        assert!(validate(&value, "", &mut errors), "{kind}: {errors:?}");
        let digits = (tag == "Decimal").then_some((9, 2));
        let fits = match dialect {
            "duckdb" => project_duckdb_emission::_fits(Some(tag), &value, digits),
            "sqlite" => project_sqlite_emission::_fits(Some(tag), &value, digits),
            _ => resolved_representation_problem(
                tag,
                &BoolOrStr::Bool(true),
                &value,
                dialect,
                digits,
            )
            .is_none(),
        };
        assert!(fits, "{kind}: {repr}");
        (repr, tag)
    }

    #[test]
    fn every_storage_that_the_compiler_admits_has_a_type() {
        let servers = project_sql_emission_contract::STORAGE_KEYS;
        let duckdb = project_duckdb_contract::STORAGES;
        let kinds = (servers.iter().chain(duckdb).map(|(kind, _)| *kind))
            .chain(project_sqlite_contract::STORAGES.iter().copied());
        for (kind, open) in kinds
            .map(|kind| (kind, false))
            .chain([("pg_numeric", true)])
        {
            let (dialect, namespace, scan) = match kind {
                _ if kind.starts_with("pg_") => ("postgres", "app", "relation_rows"),
                _ if kind.starts_with("my_") => ("mysql", "app", "relation_rows"),
                _ if kind.starts_with("arrow_") => {
                    ("duckdb", "arrow", project_duckdb_contract::SCAN)
                }
                _ => ("sqlite", "main", "relation_rows"),
            };
            let (repr, tag) = representation(kind, dialect, open);
            let environment = pietto_contract::draft::statement_premises(dialect)
                .iter()
                .copied()
                .chain((kind == "my_timestamp").then_some(("session_time_zone", "+00:00")))
                .map(|(key, value)| {
                    format!(r#"{{"key":"{key}","scope":"statement","value":"{value}"}}"#)
                })
                .collect::<Vec<_>>()
                .join(",");
            let contract = format!(
                r#"{{"environment":[{environment}],"format":"pietto.emission-contract.v1","sources":[{{
                "fields":[{{"ordinal":0,"name":"cents","column":"amount","representation":{repr}}}],
                "premises":[{{"key":"row_domain_matches","scope":"source","value":true}},
                    {{"key":"read_only_object","scope":"source","value":true}}],
                "relation":{{"namespace":"{namespace}","name":"rows"}},"scan":"{scan}",
                "selector":{{"kind":"source","module":"main.pietto","name":"entries"}}}}],
                "target":{{"release":"{}","family":"{dialect}"}}}}"#,
                release(dialect).unwrap()
            );
            let sources = sources(&contract, dialect).unwrap();
            let module = crate::convert::declare(&sources, "report", dialect, &[]).unwrap();
            let ty = match tag {
                "Enum" => {
                    assert!(
                        module.contains("enum ImportedEnum1: sad, ok, happy\n"),
                        "{kind}"
                    );
                    "ImportedEnum1"
                }
                "Decimal" => "Decimal(9, 2)",
                _ => tag,
            };
            assert!(module.contains(&format!("cents: {ty} | None\n")), "{kind}");
        }
    }
}
