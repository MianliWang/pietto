//! Read declared fields only. A draft cannot be loaded as an emission contract.
use super::{CONTRACT, MANIFEST, R, SQL, dbt, digest, files, frontend, input};
use serde_json::{Value, json};
use sqlparser::ast::{
    ColumnOption, DataType as D, ExactNumberInfo::PrecisionAndScale, Statement, TimezoneInfo,
    helpers::stmt_create_table::CreateTableBuilder,
};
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
        ("mysql", D::BigInt(None)) => suggestion("Int", "my_bigint"),
        ("mysql", D::Int(None) | D::Integer(None)) => suggestion("Int", "my_int"),
        ("mysql", D::SmallInt(None)) => suggestion("Int", "my_smallint"),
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

fn ddl(sql: &str, target: &str) -> R<(Value, Vec<Value>)> {
    if !matches!(target, "postgres" | "mysql" | "sqlite") {
        return Err("draft_dialect");
    }
    frontend::with_parser(sql, target, |parser| {
        let statements = parser.parse_statements().map_err(frontend::parser_error)?;
        let [Statement::CreateTable(table)] = statements.as_slice() else {
            return Err("draft_ddl");
        };
        let mut plain = CreateTableBuilder::new(table.name.clone())
            .columns(table.columns.clone())
            .build();
        if table.hive_formats == Some(Default::default()) {
            plain.hive_formats = table.hive_formats.clone();
        }
        if table != &plain || !(1..=2).contains(&table.name.0.len()) {
            return Err("draft_ddl");
        }
        let mut fields = Vec::new();
        for (i, c) in table.columns.iter().enumerate() {
            let ty = sql_type(target, &c.data_type);
            let nullable = match c.options.as_slice() {
                [] if ty.is_null() => None,
                [] => Some(true),
                [o] if o.option == ColumnOption::NotNull => Some(false),
                [o] if o.option == ColumnOption::Null => Some(true),
                _ => return Err("draft_constraint"),
            };
            let name = if target == "postgres" {
                frontend::identifier(&c.name)?
            } else {
                c.name.value.clone()
            };
            push(&mut fields, &name, Some(i), nullable, ty)?;
        }
        Ok((json!({"table_sql":table.name.to_string()}), fields))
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
