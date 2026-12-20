//! Read declared fields only. A draft cannot be loaded as an emission contract.
use super::{CONTRACT, MANIFEST, R, SQL, dbt, digest, files, frontend, input};
use serde_json::{Value, json};
use sqlparser::ast::{
    CharacterLength, ColumnOption, CreateTableOptions, DataType as D, ExactNumberInfo,
    ExactNumberInfo::PrecisionAndScale, Expr, SqliteTableOption, Statement, TableConstraint,
    TimezoneInfo, helpers::stmt_create_table::CreateTableBuilder,
};
use sqlparser::tokenizer::{Token, Tokenizer};
use sqlparser::{dialect::dialect_from_str, keywords::Keyword, parser::Parser};
use std::{collections::BTreeSet, path::Path};

fn suggestion(logical: &str, storage: &str) -> Value {
    let mut t = json!({"logical_type":logical,"storage":{"kind":storage}});
    if matches!(storage, "pg_timestamp" | "my_datetime") {
        t["storage"]["fractional_seconds"] = json!(6)
    }
    t
}

fn decimal(p: u64, s: i64, kind: &str) -> Value {
    let (precision, scale) = match kind {
        "arrow_decimal128" => (38, 38),
        "my_decimal" => (65, 30),
        _ => (65, 65),
    };
    if !(1..=precision).contains(&p) || !(0..=scale).contains(&s) || s.unsigned_abs() > p {
        return Value::Null;
    }
    json!({"logical_type":format!("Decimal({p}, {s})"),"storage":{"kind":kind,"precision":p,"scale":s}})
}

fn sql_type(target: &str, t: &D) -> Value {
    match (target, t) {
        ("postgres", D::SmallInt(None) | D::Int2(None)) => suggestion("Int", "pg_int2"),
        ("postgres", D::Int(None) | D::Integer(None) | D::Int4(None)) => {
            suggestion("Int", "pg_int4")
        }
        ("postgres", D::BigInt(None) | D::Int8(None)) => suggestion("Int", "pg_int8"),
        ("postgres", D::DoublePrecision) => suggestion("Float", "pg_float8"),
        ("postgres", D::Boolean | D::Bool) => suggestion("Bool", "pg_bool"),
        ("postgres", D::Text) => suggestion("Text", "pg_text"),
        ("postgres", D::Date) => suggestion("Date", "pg_date"),
        (
            "postgres",
            D::Timestamp(None | Some(6), TimezoneInfo::None | TimezoneInfo::WithoutTimeZone),
        ) => suggestion("Timestamp", "pg_timestamp"),
        ("postgres", D::Uuid) => suggestion("UUID", "pg_uuid"),
        ("postgres", D::JSON) => suggestion("Json", "pg_json"),
        ("postgres", D::JSONB) => suggestion("Json", "pg_jsonb"),
        ("postgres", D::Bytea) => suggestion("Bytes", "pg_bytea"),
        // SERIAL columns are integers with a sequence default. PostgreSQL makes them NOT NULL.
        ("postgres", D::Custom(name, modifiers)) if modifiers.is_empty() => {
            match serial(name.0.as_slice()) {
                Some(storage) => suggestion("Int", storage),
                None => Value::Null,
            }
        }
        // MySQL's display width, as in INT(11), does not change what the column stores.
        ("mysql", D::BigInt(_)) => suggestion("Int", "my_bigint"),
        ("mysql", D::Double(ExactNumberInfo::None) | D::DoublePrecision) => {
            suggestion("Float", "my_double")
        }
        // The character set and collation come from the column, table or server.
        (
            "mysql",
            D::Varchar(Some(CharacterLength::IntegerLength {
                length: length @ 1..=16383,
                unit: None,
            })),
        ) => json!({"logical_type":"Text","storage":{"kind":"my_varchar","length":length}}),
        ("mysql", D::Int(_) | D::Integer(_)) => suggestion("Int", "my_int"),
        ("mysql", D::SmallInt(_)) => suggestion("Int", "my_smallint"),
        ("mysql", D::Date) => suggestion("Date", "my_date"),
        ("mysql", D::Datetime(Some(6))) => suggestion("Timestamp", "my_datetime"),
        ("mysql", D::JSON) => suggestion("Json", "my_json"),
        ("sqlite", D::Integer(None) | D::Int(None)) => suggestion("Int", "sqlite_integer"),
        ("sqlite", D::Text) => suggestion("Text", "sqlite_text"),
        ("sqlite", D::Real) => suggestion("Float", "sqlite_real"),
        ("sqlite", D::Blob(None)) => suggestion("Bytes", "sqlite_blob"),
        (
            "postgres" | "mysql",
            D::Decimal(PrecisionAndScale(p, s)) | D::Numeric(PrecisionAndScale(p, s)),
        ) => decimal(
            *p,
            *s,
            if target == "postgres" {
                "pg_numeric"
            } else {
                "my_decimal"
            },
        ),
        _ => Value::Null,
    }
}

fn serial(name: &[sqlparser::ast::ObjectNamePart]) -> Option<&'static str> {
    let [part] = name else { return None };
    let id = part.as_ident().filter(|id| id.quote_style.is_none())?;
    match id.value.to_ascii_lowercase().as_str() {
        "smallserial" | "serial2" => Some("pg_int2"),
        "serial" | "serial4" => Some("pg_int4"),
        "bigserial" | "serial8" => Some("pg_int8"),
        _ => None,
    }
}

/// One part of the DDL that the draft reads past: it changes no declared column, type or
/// order, and the reviewer still has to see that it was there.
fn unread(list: &mut Vec<Value>, column: Option<&str>, part: &str) {
    list.push(match column {
        Some(column) => json!({"scope":"column","column":column,"part":part}),
        None => json!({"scope":"table","part":part}),
    });
}

fn push(
    fields: &mut Vec<Value>,
    name: &str,
    ordinal: Option<usize>,
    nullable: Option<bool>,
    candidate: Value,
) -> R<()> {
    if fields.len() >= 256
        || name.is_empty()
        || name.len() > 255
        || name.chars().any(char::is_control)
    {
        return Err("draft_field");
    }
    fields
        .push(json!({"column":name,"ordinal":ordinal,"nullable":nullable,"suggestion":candidate}));
    Ok(())
}

/// Words that the SQL parser reads before it checks the dialect, and then drops.
const DROPPED: [Keyword; 13] = [
    Keyword::ALTER,
    Keyword::ALGORITHM,
    Keyword::AUTO_INCREMENT,
    Keyword::AUTOINCREMENT,
    Keyword::ASC,
    Keyword::DESC,
    Keyword::ON,
    Keyword::UPDATE,
    Keyword::AS,
    Keyword::SRID,
    Keyword::IDENTITY,
    Keyword::GENERATED,
    Keyword::ALWAYS,
];

fn ddl(sql: &str, target: &str) -> R<(Value, Vec<Value>)> {
    if !matches!(target, "postgres" | "mysql" | "sqlite") {
        return Err("draft_dialect");
    }
    frontend::with_parser(sql, target, |parser| {
        let statements = frontend::statements(parser)?;
        let [Statement::CreateTable(table)] = statements.as_slice() else {
            return Err("draft_ddl");
        };
        // Constraints, storage options, PARTITION BY and IF NOT EXISTS leave the declared
        // columns as written. Anything else, such as AS SELECT, LIKE, INHERITS or
        // PARTITION OF, can add, drop or retype columns and stays refused.
        let mut plain = CreateTableBuilder::new(table.name.clone())
            .columns(table.columns.clone())
            .constraints(table.constraints.clone())
            .if_not_exists(table.if_not_exists)
            .build();
        plain.table_options = table.table_options.clone();
        plain.partition_by = table.partition_by.clone();
        plain.sqlite_table_options = table.sqlite_table_options.clone();
        if table.hive_formats == Some(Default::default()) {
            plain.hive_formats = table.hive_formats.clone();
        }
        if table != &plain || !(1..=2).contains(&table.name.0.len()) {
            return Err("draft_ddl");
        }
        // The printer does not escape every string. With each string and quoted name cut to one
        // letter, the parser prints every word that it kept.
        let mut read: Vec<Token> = (0..parser.index())
            .map(|i| parser.token_at(i).token.clone())
            .collect();
        for token in &mut read {
            match token {
                Token::Word(w) if w.quote_style.is_some() => w.value = "x".into(),
                Token::SingleQuotedString(s)
                | Token::DoubleQuotedString(s)
                | Token::NationalStringLiteral(s) => *s = "x".into(),
                _ => {}
            }
        }
        let dialect = dialect_from_str(target).ok_or("draft_dialect")?;
        let kept = frontend::statements(&mut Parser::new(&*dialect).with_tokens(read.clone()))?;
        let printed = Tokenizer::new(&*dialect, &kept.first().ok_or("draft_ddl")?.to_string())
            .tokenize()
            .map_err(|_| "draft_ddl")?;
        for word in DROPPED {
            let spells = |t: &&Token| matches!(t, Token::Word(w) if w.keyword == word);
            if read.iter().filter(spells).count() > printed.iter().filter(spells).count() {
                return Err("draft_ddl");
            }
        }
        let name_of = |id: &sqlparser::ast::Ident| -> R<String> {
            Ok(if target == "postgres" {
                frontend::identifier(id)?
            } else {
                id.value.clone()
            })
        };
        let mut skipped = Vec::new();
        if table.if_not_exists {
            unread(&mut skipped, None, "if_not_exists");
        }
        // The key columns of the table, which PostgreSQL and MySQL make NOT NULL.
        let mut keyed = BTreeSet::new();
        for constraint in &table.constraints {
            let part = match constraint {
                TableConstraint::PrimaryKey(key) => {
                    for column in &key.columns {
                        let Expr::Identifier(id) = &column.column.expr else {
                            return Err("draft_constraint");
                        };
                        keyed.insert(name_of(id)?.to_ascii_lowercase());
                    }
                    "primary_key"
                }
                TableConstraint::Unique(_) => "unique",
                TableConstraint::ForeignKey(_) => "foreign_key",
                TableConstraint::Check(_) => "check",
                TableConstraint::Index(_) => "index",
                _ => return Err("draft_constraint"),
            };
            unread(&mut skipped, None, part);
        }
        if !matches!(table.table_options, CreateTableOptions::None) {
            unread(&mut skipped, None, "table_options");
        }
        if table.partition_by.is_some() {
            unread(&mut skipped, None, "partition_by");
        }
        for option in &table.sqlite_table_options.options {
            let part = match option {
                SqliteTableOption::WithoutRowid => "without_rowid",
                SqliteTableOption::Strict => "strict",
            };
            unread(&mut skipped, None, part);
        }
        let mut fields = Vec::new();
        let mut declared = BTreeSet::new();
        for (i, c) in table.columns.iter().enumerate() {
            // PostgreSQL and MySQL read an unquoted LIKE in the column list as the clause
            // that copies another table's columns. The SQL parser reads a column there,
            // but for PostgreSQL's first item. SQLite does declare a column of that name.
            if target != "sqlite"
                && c.name.quote_style.is_none()
                && c.name.value.eq_ignore_ascii_case("like")
            {
                return Err("draft_ddl");
            }
            let ty = sql_type(target, &c.data_type);
            let name = name_of(&c.name)?;
            declared.insert(name.to_ascii_lowercase());
            let mut serial = matches!(&c.data_type, D::Custom(..)) && !ty.is_null();
            let (mut explicit, mut key) = (None, keyed.contains(&name.to_ascii_lowercase()));
            for o in &c.options {
                let part = match &o.option {
                    ColumnOption::NotNull | ColumnOption::Null => {
                        if explicit.is_some() {
                            return Err("draft_constraint");
                        }
                        explicit = Some(o.option == ColumnOption::Null);
                        continue;
                    }
                    ColumnOption::PrimaryKey(_) => {
                        key = true;
                        "primary_key"
                    }
                    ColumnOption::Default(_) => "default",
                    ColumnOption::Unique(_) => "unique",
                    ColumnOption::ForeignKey(_) => "references",
                    ColumnOption::Check(_) => "check",
                    ColumnOption::Comment(_) => "comment",
                    ColumnOption::CharacterSet(_) => "character_set",
                    ColumnOption::Collation(_) => "collation",
                    ColumnOption::OnUpdate(_) => "on_update",
                    ColumnOption::DialectSpecific(tokens) => match tokens.as_slice() {
                        [Token::Word(w)]
                            if w.quote_style.is_none()
                                && (w.value.eq_ignore_ascii_case("auto_increment")
                                    || w.value.eq_ignore_ascii_case("autoincrement")) =>
                        {
                            // MySQL makes the column NOT NULL, also outside a primary key
                            // and also when it says NULL.
                            serial |= target == "mysql";
                            "auto_increment"
                        }
                        _ => return Err("draft_constraint"),
                    },
                    // A generated or identity column, and every later option kind.
                    _ => return Err("draft_constraint"),
                };
                unread(&mut skipped, Some(&name), part);
            }
            // A key, SERIAL or MySQL AUTO_INCREMENT column cannot hold NULL on PostgreSQL or
            // MySQL. SQLite keeps NULL in a key column that is not the rowid, so the fact
            // stays open there.
            let nullable = match explicit {
                Some(true) if key || serial => return Err("draft_constraint"),
                Some(nullable) => Some(nullable),
                None if (key || serial) && target != "sqlite" => Some(false),
                None if key || ty.is_null() => None,
                None => Some(true),
            };
            push(&mut fields, &name, Some(i), nullable, ty)?;
        }
        if !keyed.is_subset(&declared) {
            return Err("draft_constraint");
        }
        Ok((
            json!({"table_sql":table.name.to_string(),"unread":skipped}),
            fields,
        ))
    })
}

fn array_type(t: &Value) -> Value {
    if let (Some("decimal"), Some(p), Some(s)) = (
        t["name"].as_str(),
        t["precision"].as_u64(),
        t["scale"].as_i64(),
    ) && t
        .as_object()
        .is_some_and(|obj| obj.len() == 3 || (obj.len() == 4 && t["bitWidth"] == 128))
    {
        return decimal(p, s, "arrow_decimal128");
    }
    for (ty, logical, storage) in [
        (
            json!({"name":"int","bitWidth":64,"isSigned":true}),
            "Int",
            "arrow_int64",
        ),
        (
            json!({"name":"floatingpoint","precision":"DOUBLE"}),
            "Float",
            "arrow_float64",
        ),
        (json!({"name":"utf8"}), "Text", "arrow_string"),
        (json!({"name":"bool"}), "Bool", "arrow_bool"),
        (json!({"name":"binary"}), "Bytes", "arrow_binary"),
        (json!({"name":"date","unit":"DAY"}), "Date", "arrow_date32"),
        (
            json!({"name":"timestamp","unit":"MICROSECOND"}),
            "Timestamp",
            "arrow_timestamp_us",
        ),
    ] {
        if *t == ty {
            return suggestion(logical, storage);
        }
    }
    Value::Null
}

fn arrow(schema: &Value) -> R<(Value, Vec<Value>)> {
    let mut fields = Vec::new();
    for (i, f) in schema["fields"]
        .as_array()
        .ok_or("draft_schema")?
        .iter()
        .enumerate()
    {
        let name = f["name"].as_str().ok_or("draft_field")?;
        let nullable = f["nullable"].as_bool().ok_or("draft_field")?;
        let t = &f["type"];
        t["name"].as_str().ok_or("draft_field")?;
        let candidate = if f["children"].as_array().is_some_and(Vec::is_empty)
            && f.get("dictionary").is_none()
            && f.get("metadata").is_none_or(|m| m == &json!([]))
        {
            array_type(t)
        } else {
            Value::Null
        };
        push(&mut fields, name, Some(i), Some(nullable), candidate)?;
    }
    Ok((Value::Null, fields))
}

fn source(m: &Value, id: &str) -> R<(Value, Vec<Value>)> {
    let project = dbt::project(m)?;
    let node = dbt::objects(m, "sources")?.get(id).ok_or("draft_source")?;
    if node["unique_id"] != id
        || node["resource_type"] != "source"
        || node["package_name"] != project
        || node["config"]["enabled"] != true
        || (!m["disabled"].is_null() && dbt::objects(m, "disabled")?.contains_key(id))
        || node["source_name"].as_str().is_none()
        || node["name"].as_str().is_none()
        || id
            != format!(
                "source.{project}.{}.{}",
                node["source_name"].as_str().ok_or("draft_source")?,
                node["name"].as_str().ok_or("draft_source")?
            )
    {
        return Err("draft_source");
    }
    let mut fields = Vec::new();
    let cols = dbt::objects(node, "columns")?;
    if !(1..=256).contains(&cols.len()) {
        return Err("draft_columns");
    }
    for (key, c) in cols {
        if c["name"] != *key {
            return Err("draft_field");
        }
        let t = c["data_type"].as_str().unwrap_or("");
        let candidate = if t.is_empty() {
            Value::Null
        } else {
            frontend::with_parser(t, "postgres", |p| {
                let dt = p.parse_data_type().map_err(frontend::parser_error)?;
                if p.peek_token().token != sqlparser::tokenizer::Token::EOF {
                    return Err("draft_type");
                }
                Ok(sql_type("postgres", &dt))
            })
            .unwrap_or(Value::Null)
        };
        push(&mut fields, key, None, None, candidate)?;
    }
    Ok((
        json!({"unique_id":id,"database":node["database"],"schema":node["schema"],"identifier":node["identifier"]}),
        fields,
    ))
}

pub(super) fn read(kind: &str, path: &str, args: &[&str]) -> R<Value> {
    let (dir, name) = files::split(Path::new(path))?;
    let limit = match kind {
        "arrow" => CONTRACT,
        "ddl" => SQL,
        "dbt" => MANIFEST,
        _ => return Err("usage"),
    };
    let text = files::read(&dir, name, limit)?;
    let (target, (relation, fields)) = match (kind, args) {
        ("ddl", [target]) => (*target, ddl(&text, target)?),
        ("arrow", []) => ("duckdb", arrow(&input::parse(text.as_bytes())?)?),
        ("dbt", [id]) => ("postgres", source(&input::parse(text.as_bytes())?, id)?),
        _ => return Err("usage"),
    };
    let mut names = BTreeSet::new();
    if fields.is_empty()
        || fields
            .iter()
            .any(|f| !names.insert(f["column"].as_str().map(str::to_ascii_lowercase)))
    {
        return Err("draft_columns");
    }
    Ok(
        json!({"kind":"pietto_source_draft","version":1,"target":target,"input":{"kind":kind,"sha256":digest(&text)},
        "relation":relation,"fields":fields,
        "review":["target_release","environment","source_binding","column_completeness_and_order","logical_names","storage_and_domain","nullability","keys"],
        "execution":"unknown"}),
    )
}
