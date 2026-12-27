//! Mirror of `pietto._project.project_execution_reader` (`src/pietto/_project/project_execution_reader.py`, 608 lines; Pietto 191f0eed).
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

use pietto_drivers::postgres::conn::Row;
use pietto_emit::_project::project_sql_emission_contract::BoundField;
use pietto_emit::_project::project_sql_emission_inspection::InspectionArtifact;
use pietto_emit::_project::project_sql_emission_rows::{
    Dict, Realization, declared_storage, field_realization, narrow_int, str_is,
};
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_results::_project::project_arrow_interop::{ManagedBatch, build_managed_batch};
use pietto_results::_project::project_arrow_result::{_value, BatchLimits, Value};
use pietto_results::_project::project_result_binding::{
    _columns, Bound, DecimalObservation, Leaf, MAX_CHILD_ROWS, Observed, ProducerObservation,
    ProducerResultBinding, TextObservation, bind_producer, law_of, text_labels,
};
use pietto_results::_project::project_result_contract::{Raise, fail};
use pietto_results::_project::project_result_output::{
    Column, GeneralOutput, NestedOutputColumn, OutputColumn, Upward, verify_output,
};

use pietto_plan::_project::project_sql_emission_parameters::DecimalValue;
use pietto_semantic::semantic::times::MAX_DURATION;
use pyvalue::PyStr;

use crate::_project::project_execution::ExecutionRequest;

/// py: `_project/project_execution_reader.py:21`
pub const PG_INTS: &[(i64, &str)] = &[(20, "pg_int8"), (21, "pg_int2"), (23, "pg_int4")];

/// py: `_project/project_execution_reader.py:24`
pub const PG_ARRAYS: &[(&str, i64)] = &[
    ("pg_int2", 1005),
    ("pg_int4", 1007),
    ("pg_int8", 1016),
    ("pg_bool", 1000),
    ("pg_float8", 1022),
    ("pg_text", 1009),
    ("pg_numeric", 1231),
    ("pg_date", 1182),
    ("pg_timestamp", 1115),
    ("pg_uuid", 2951),
];

/// psycopg's `Column` as the postgres_rows route reads it (`null_ok` is None in psycopg).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PgColumnMeta {
    pub name: String,
    pub type_code: i64,
    pub null_ok: Option<bool>,
    pub precision: Option<i64>,
    pub scale: Option<i64>,
    /// `display_size` and `internal_size`: carried only into an admission's schema (its
    /// 7-tuple, which `compiled_source_description` writes).
    pub display_size: Option<i64>,
    pub internal_size: Option<i64>,
}

/// The MySQL driver's 9-tuple `(name, type_code, _, _, _, _, null_ok, flags, charset)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MySQLColumnMeta {
    pub name: String,
    pub type_code: i64,
    pub null_ok: Option<i64>,
    pub flags: i64,
    pub charset: i64,
    /// Byte width from MySQL's ColumnDefinition41, including on an empty result.
    pub column_length: u32,
    pub decimals: u8,
}

/// The postgres_adbc route's schema dict of one column (`metadata`: hex key, hex value).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdbcColumnMeta {
    pub ordinal: i64,
    pub name: String,
    pub r#type: String,
    pub metadata: Vec<(String, String)>,
    pub nullable: Option<bool>,
}

/// One column of a route's native description (Python's `meta`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NativeMeta {
    Postgres(PgColumnMeta),
    MySQL(MySQLColumnMeta),
    Adbc(AdbcColumnMeta),
}

fn metadata_error<T>() -> Result<T, Raise> {
    fail("EXECUTION_METADATA")
}

/// Python's `meta.name` on another route's description object.
fn attribute<T>(name: &str) -> Result<T, Raise> {
    Err(Raise::Other(Raised::new("AttributeError", name)))
}

/// `int(value)` of a realization dict entry (an int or its decimal text).
fn int_of(value: Option<&pyvalue::json::Value>) -> Result<i64, Raise> {
    use pyvalue::json::Value;
    let text = match value {
        Some(Value::Int(n)) => n.decimal_unlimited(),
        Some(Value::Str(text)) => text.as_str().unwrap_or_default().trim().to_owned(),
        Some(Value::Bool(b)) => i64::from(*b).to_string(),
        _ => return Err(Raise::Other(Raised::new("KeyError", "domain"))),
    };
    text.parse()
        .map_err(|_| Raise::Other(Raised::new("ValueError", "invalid literal for int()")))
}

/// `dict[key]` as a str.
fn str_of(dict: &Dict, key: &str) -> Result<String, Raise> {
    match dict.get(key) {
        Some(pyvalue::json::Value::Str(text)) => Ok(text.as_str().unwrap_or_default().to_owned()),
        Some(_) => Err(Raise::Other(Raised::new("TypeError", key))),
        None => Err(Raise::Other(Raised::new("KeyError", key))),
    }
}

/// The family of a results-held artifact (`artifact.request.family`).
fn family_of(artifact: &InspectionArtifact) -> String {
    match artifact {
        InspectionArtifact::Project(a) => match a.fields() {
            Some(base) => base.request.family.clone(),
            None => panic!("AttributeError: an artifact without the base fields"),
        },
        InspectionArtifact::Compiled(a) => a.request.family.clone(),
    }
}

/// Whether a source of this output's statement has a column of this declared storage kind.
pub(crate) fn declares(output: &GeneralOutput, kind: &str) -> bool {
    let sources = match &output.artifact {
        InspectionArtifact::Project(a) => a.fields().map(|base| &base.request.sources),
        InspectionArtifact::Compiled(a) => Some(&a.request.sources),
    };
    (sources.into_iter().flatten())
        .flat_map(|source| &source.fields)
        .any(|field| declared_storage(field).as_deref() == Some(kind))
}

/// Whether the SQL of an output shows a group key that it hides from every index. A temporary table
/// holds the ANY_VALUE of an integer column as it holds a computed integer.
fn shows_hidden_key(output: &GeneralOutput) -> bool {
    let rendered = match &output.artifact {
        InspectionArtifact::Project(a) => a.fields().map(|base| &base.rendered),
        InspectionArtifact::Compiled(a) => Some(&a.rendered),
    };
    let events = rendered.into_iter().flat_map(|sql| &sql.events);
    events
        .into_iter()
        .any(|event| event.role == "hidden_key_open")
}

/// py: `_project/project_execution_reader.py:38`
pub fn bind_native_projection(
    request: &ExecutionRequest,
    description: Option<&[NativeMeta]>,
) -> Result<Arc<ProducerResultBinding>, Raise> {
    if let Some(output) = &request.output {
        return bind_postgres_output(output, description);
    }
    let held = request.artifact.held();
    let projection = request.projection.clone().map(|p| p as Upward);
    let columns = _columns(request.contract(), &held, projection.as_ref(), None)?;
    let Some(description) = description.filter(|d| d.len() == columns.len()) else {
        return metadata_error();
    };
    let mut observations = Vec::new();
    for (ordinal, (column, meta)) in columns.iter().zip(description).enumerate() {
        let Some(source_field) = column.source_field() else {
            return attribute("source_field");
        };
        let NativeMeta::Postgres(meta) = meta else {
            return attribute("type_code");
        };
        let real = field_realization(source_field);
        let storage = PG_INTS
            .iter()
            .find(|(code, _)| *code == meta.type_code)
            .map(|(_, storage)| *storage);
        let (Some(real), Some(storage)) = (real, storage) else {
            return metadata_error();
        };
        if meta.name != column.label()
            || !real.storage.get("kind").is_some_and(|k| str_is(k, storage))
        {
            return metadata_error();
        }
        let mut observation =
            ProducerObservation::new(ordinal as i64, &meta.name, "postgres", storage);
        observation.lower = Some(int_of(real.domain.get("min"))?);
        observation.upper = Some(int_of(real.domain.get("max"))?);
        observation.protocol_nullable = meta.null_ok;
        observations.push(Observed::Scalar(observation));
    }
    bind_producer(request.contract(), &held, &observations, projection, None)
}

/// py: `_project/project_execution_reader.py:76`
pub fn bind_postgres_output(
    output: &Arc<GeneralOutput>,
    description: Option<&[NativeMeta]>,
) -> Result<Arc<ProducerResultBinding>, Raise> {
    bind_native_output(output, "postgres_rows", description)
}

/// The physical ABI code of each storage on postgres_rows and mysql_rows (`pietto contract`'s
/// type table is tested against it).
pub const CODES: &[(&str, i64)] = &[
    ("pg_int2", 21),
    ("pg_int4", 23),
    ("pg_int8", 20),
    ("pg_bool", 16),
    ("pg_float8", 701),
    ("pg_text", 25),
    ("pg_varchar", 1043),
    ("pg_char", 1042),
    ("pg_bytea", 17),
    ("pg_json", 114),
    ("pg_jsonb", 3802),
    ("pg_numeric", 1700),
    ("pg_date", 1082),
    ("pg_timestamp", 1114),
    ("pg_timestamptz", 1184),
    ("pg_uuid", 2950),
    ("my_smallint", 2),
    ("my_int", 3),
    ("my_bigint", 8),
    ("my_tinyint", 1),
    ("my_mediumint", 9),
    ("my_utinyint", 1),
    ("my_usmallint", 2),
    ("my_umediumint", 9),
    ("my_uint", 3),
    ("my_ubigint", 8),
    ("my_year", 13),
    ("my_signed_int", 8),
    ("my_bool01", 1),
    ("my_signed_bool", 8),
    ("my_double", 5),
    ("my_varchar", 253),
    ("my_utf8mb4_text", 253),
    ("my_char", 254),
    ("my_enum", 254),
    ("my_text", 252),
    ("my_decimal", 246),
    ("my_date", 10),
    ("my_datetime", 12),
    ("my_timestamp", 7),
    ("my_uuid_bytes", 254),
    ("my_blob", 252),
    ("my_varbinary", 253),
    ("my_json", 245),
];

/// MySQL's other type of a computed integer or Boolean result. An expression over SMALLINT or
/// TINYINT fields alone keeps their type, and a temporary table holds NULLIF over a narrow
/// field as INT, or as BIGINT from ten display characters. DECIMAL is not one: it does not
/// overflow where the signed 64-bit operation fails.
const MYSQL_COMPUTED_CODES: &[(&str, i64)] = &[
    ("my_signed_bool", 1),
    ("my_signed_int", 2),
    ("my_bool01", 3),
    ("my_smallint", 3),
    ("my_int", 8),
    // A value of CHAR columns alone.
    ("my_varchar", 254),
];

/// The Arrow type of each storage on postgres_adbc.
const ARROW_TYPES: &[(&str, &str)] = &[
    ("pg_int2", "int16"),
    ("pg_int4", "int32"),
    ("pg_int8", "int64"),
    ("pg_bool", "bool"),
    ("pg_float8", "double"),
    ("pg_text", "string"),
    ("pg_varchar", "string"),
    ("pg_char", "string"),
    ("pg_bytea", "binary"),
    ("pg_json", "extension<arrow.json>"),
    ("pg_jsonb", "extension<arrow.json>"),
    (
        "pg_numeric",
        "extension<arrow.opaque[storage_type=string, type_name=numeric, vendor_name=PostgreSQL]>",
    ),
    ("pg_date", "date32[day]"),
    ("pg_timestamp", "timestamp[us]"),
    ("pg_timestamptz", "timestamp[us, tz=UTC]"),
    ("pg_uuid", "extension<arrow.uuid>"),
];

fn lookup<V: Copy>(table: &[(&str, V)], key: &str) -> Option<V> {
    table.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

/// Only the result binder can supply this pair, from the columns returned by
/// verify_output for this output. Source and intermediate checks have no such witness.
pub struct VerifiedResultColumn<'a> {
    output: &'a GeneralOutput,
    column: &'a OutputColumn,
}

fn uuid_variable_result(output: &GeneralOutput, column: &OutputColumn) -> bool {
    use pietto_emit::_project::project_scalar_meaning::compiled_output_origin;
    use pietto_emit::py::ProjectSQLPlanVerificationOrCompiledSQLPlanVerification as Verification;
    use pietto_results::_project::project_result_contract::Port;

    let (Verification::CompiledSQLPlanVerification(checked), Port::Compiled(port), Some(meaning)) = (
        &output.contract.authority,
        &column.field.port,
        &column.field.meaning,
    ) else {
        return false;
    };
    matches!(
        compiled_output_origin(checked, output.contract.scalar_meaning.as_deref(), port),
        Ok((Some(source), true)) if source.same(meaning)
    )
}

/// py: `_project/project_execution_reader.py:80`
/// Physical ABI observations only; configured value bounds remain requirements. Returns the
/// protocol nullability.
pub fn check_native_column(
    real: &Realization,
    route: &str,
    meta: &NativeMeta,
    label: &str,
    ordinal: i64,
    source_field: Option<&Arc<BoundField>>,
    result: Option<VerifiedResultColumn<'_>>,
) -> Result<Option<bool>, Raise> {
    if !["postgres_rows", "postgres_adbc", "mysql_rows"].contains(&route) {
        return fail("EXECUTION_METADATA_ROUTE");
    }
    let mut storage = str_of(&real.storage, "kind")?;
    // An Int, Text or Instant column of a source has the type that its contract declares, except that
    // Pietto's SQL reads `char(n)` of PostgreSQL as text and a TIMESTAMP of MySQL as a DATETIME,
    // and gives each `enum` as a text.
    let read_otherwise = ["pg_char", "my_timestamp", "pg_enum", "my_enum"];
    let declared = (source_field
        .filter(|_| matches!(&*real.tag, "Int" | "Text" | "Instant" | "Enum")))
    .and_then(|field| declared_storage(field))
    .filter(|kind| !read_otherwise.contains(&&**kind) || result.is_none());
    // PostgreSQL gives varchar for some values computed from varchar columns alone.
    let computed_varchar = source_field.is_none()
        && storage == "pg_text"
        && (result.as_ref()).is_some_and(|result| declares(result.output, "pg_varchar"));
    if let Some(declared) = declared {
        storage = declared;
    }
    let nullable = match route {
        "postgres_rows" => {
            let NativeMeta::Postgres(meta) = meta else {
                return attribute("name");
            };
            if meta.name != label
                || (Some(meta.type_code) != lookup(CODES, &storage)
                    && !(computed_varchar && meta.type_code == 1043))
            {
                return metadata_error();
            }
            if real.tag == "Decimal" {
                for (observed, name) in [(meta.precision, "precision"), (meta.scale, "scale")] {
                    if let Some(observed) = observed
                        && observed != int_of(real.domain.get(name))?
                    {
                        return metadata_error();
                    }
                }
            }
            meta.null_ok
        }
        "mysql_rows" => {
            let NativeMeta::MySQL(meta) = meta else {
                return metadata_error();
            };
            let mut expected = lookup(CODES, &storage);
            // Recovery reads a CHAR column as text, which MySQL describes as VARCHAR.
            if storage == "my_char" && result.is_some() && meta.type_code == 253 {
                expected = Some(253);
            }
            let text_blob = real.tag == "Text"
                && ["my_varchar", "my_utf8mb4_text"].contains(&storage.as_str())
                && (250..=252).contains(&meta.type_code);
            let uuid_variable =
                real.tag == "UUID" && storage == "my_uuid_bytes" && meta.type_code == 253;
            let bytes_blob =
                real.tag == "Bytes" && storage == "my_varbinary" && meta.type_code == 252;
            let key = |result: &VerifiedResultColumn<'_>| {
                real.tag == "Int" && shows_hidden_key(result.output)
            };
            let computed = (source_field.is_none() || result.as_ref().is_some_and(key))
                && MYSQL_COMPUTED_CODES.contains(&(storage.as_str(), meta.type_code));
            // A TEXT, BLOB or JSON column has the BLOB flag. An expression of the type has 31
            // decimals, MySQL's mark of no fixed scale, and no such flag.
            let expression = meta.decimals == 31;
            let blob_flags = meta.flags & 128 != 0 && (meta.flags & 16 == 0) == expression;
            // Whether every value of a computed integer's verified domain fits these bits.
            let fits = |bits: u32| -> Result<bool, Raise> {
                let (low, high) = (
                    int_of(real.domain.get("min"))?,
                    int_of(real.domain.get("max"))?,
                );
                let limit = 1i64 << (bits - 1);
                Ok(-limit <= low && low <= high && high < limit)
            };
            // An integer column that no BIGINT is: a temporary table and ANY_VALUE give its values
            // another integer type.
            let narrow_column = narrow_int(&storage).is_some();
            let other_int = narrow_column && [1, 2, 3, 8, 9, 13].contains(&meta.type_code);
            if text_blob || uuid_variable || bytes_blob || computed || result.is_some() && other_int
            {
                // Each exception belongs to a particular verified result column. Source
                // admission, intermediate checks and unrelated output slots stay exact.
                let Some(VerifiedResultColumn { output, column }) = result else {
                    return metadata_error();
                };
                if column.ordinal != ordinal
                    || column.label != label
                    || !column
                        .realization
                        .as_deref()
                        .is_some_and(|r| std::ptr::eq(r, real))
                    || !match (&column.source_field, source_field) {
                        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                        (None, None) => true,
                        _ => false,
                    }
                {
                    return metadata_error();
                }
                if text_blob {
                    // Text that may pass 512 characters is TEXT in a temporary table, and an
                    // expression that may pass 65,535 bytes is MEDIUMTEXT or LONGTEXT. MySQL
                    // describes each with 16 bytes a character, and a value of TINYTEXT columns
                    // with 16 for each of its 255 bytes.
                    let tiny = meta.column_length == 16 * 255 && declares(output, "my_text");
                    if !blob_flags
                        || (meta.column_length <= 16 * 512 && !tiny)
                        || (meta.type_code != 252 && !expression)
                    {
                        return metadata_error();
                    }
                } else if uuid_variable {
                    // MySQL 8.4 reports UUID_TO_BIN, a value that reads one, a value window
                    // over BINARY(16), a scalar read and a computed key of GROUP BY or
                    // DISTINCT as binary VAR_STRING, says where it is never NULL, adds its
                    // group flag under DISTINCT and its part-key flag where a later join
                    // or `in` reads it through an index.
                    // Keep the observed type. The reader still checks each non-NULL UUID.
                    if meta.flags & !(32768 | 16384 | 1) != 128
                        || !uuid_variable_result(output, column)
                    {
                        return metadata_error();
                    }
                } else if bytes_blob {
                    // VARBINARY over 512 bytes is BLOB in a temporary table; the width is
                    // checked below.
                    if int_of(real.storage.get("length"))? <= 512 {
                        return metadata_error();
                    }
                } else if (storage == "my_signed_int" && !fits(16)?)
                    || (storage == "my_varchar" && !declares(output, "my_char"))
                {
                    return metadata_error();
                }
                expected = Some(meta.type_code);
            }
            let narrow = || -> Result<bool, Raise> {
                Ok(storage == "my_signed_bool"
                    || (storage == "my_signed_int"
                        && (real.tag == "Duration"
                            || real
                                .domain
                                .get("kind")
                                .is_some_and(|k| str_is(k, "int_range"))
                                && fits(32)?)))
            };
            if source_field.is_none() && meta.type_code == 3 && narrow()? {
                // MySQL materializes a computed signed value below ten display characters as
                // INT (LONG): a GROUP BY over a computed Bool key reports 3, not the
                // expression's BIGINT. Its verified domain fits and every value is still
                // checked against it; source storage contracts stay exact.
                expected = Some(3);
            }
            if meta.name != label
                || Some(meta.type_code) != expected
                || !(0..=65535).contains(&meta.flags)
            {
                return metadata_error();
            }
            if narrow_column && result.is_none() {
                let unsigned = storage.starts_with("my_u") || storage == "my_year";
                if unsigned != (meta.flags & 32 != 0) {
                    return metadata_error();
                }
            } else if real.tag == "Int" && meta.flags & 32 != 0 && !narrow_column {
                // MySQL sends a rank as UNSIGNED BIGINT, but project SQL and R2 cast every rank
                // to SIGNED, so no known result carries this flag. Any computed one whose
                // independently verified domain is within signed64's nonnegative half is still
                // losslessly consumed as Int64. Source storage contracts remain exact; this
                // never widens the semantic value domain.
                let low = int_of(real.domain.get("min"));
                let high = int_of(real.domain.get("max"));
                let fits = |low: i64, high: i64| 0 <= low && low <= high;
                if source_field.is_some()
                    || !["my_bigint", "my_signed_int"].contains(&storage.as_str())
                    || !fits(low?, high?)
                {
                    return metadata_error();
                }
            }
            // ENUM and SET have CHAR's type code and a flag of their own.
            if (real.tag == "Text" && (meta.charset != 309 || meta.flags & (256 | 2048) != 0))
                || (real.tag == "UUID" && (meta.charset != 63 || meta.column_length != 16))
                || (storage == "my_enum"
                    && (meta.charset != 309 || meta.flags & (256 | 2048) != 256))
            {
                return metadata_error();
            }
            if matches!(real.tag.as_str(), "Bytes" | "Json") {
                // BLOB shares its type code with TEXT and VARBINARY with
                // VARCHAR. MySQL can describe JSON in the binary charset
                // or in utf8mb4_0900_bin with its four-byte character width.
                let (charset, width, blob) = match (real.tag.as_str(), storage.as_str()) {
                    ("Bytes", "my_blob") => (63, 65535, true),
                    // As the key of a FULL JOIN that BLOB has BLOB's own width.
                    ("Bytes", "my_varbinary") if bytes_blob && meta.column_length == 65535 => {
                        (63, 65535, true)
                    }
                    ("Bytes", "my_varbinary") => {
                        (63, int_of(real.storage.get("length"))?, bytes_blob)
                    }
                    ("Json", "my_json") if meta.charset == 309 => {
                        (309, i64::from(u32::MAX - 3), true)
                    }
                    ("Json", "my_json") => (63, i64::from(u32::MAX), true),
                    _ => return metadata_error(),
                };
                let flags = if blob {
                    blob_flags
                } else {
                    meta.flags & (16 | 128) == 128
                };
                if meta.charset != charset || !flags || i64::from(meta.column_length) != width {
                    return metadata_error();
                }
            }
            match meta.null_ok {
                None => None,
                Some(0) => Some(false),
                Some(1) => Some(true),
                Some(_) => return metadata_error(),
            }
        }
        _ => {
            let NativeMeta::Adbc(meta) = meta else {
                return metadata_error();
            };
            if meta.ordinal != ordinal
                || meta.name != label
                || Some(meta.r#type.as_str()) != lookup(ARROW_TYPES, &storage)
            {
                return metadata_error();
            }
            let typename = match real.tag.as_str() {
                "Text" if storage == "pg_varchar" => Some("varchar"),
                "Text" if storage == "pg_char" => Some("bpchar"),
                "Text" => Some("text"),
                "Decimal" => Some("numeric"),
                "UUID" => Some("uuid"),
                "Date" => Some("date"),
                "Bytes" => Some("bytea"),
                "Json" if storage == "pg_json" => Some("json"),
                "Json" if storage == "pg_jsonb" => Some("jsonb"),
                _ => None,
            };
            if let Some(typename) = typename {
                // The pinned driver names each column's type as POSTGRESQL:type; only an opaque
                // column (numeric) also has ADBC:postgresql:typname.
                let key = hex(b"POSTGRESQL:type");
                let mut found = meta
                    .metadata
                    .iter()
                    .filter(|(k, _)| *k == key)
                    .map(|(_, v)| v);
                let is = |found: Option<&String>, name: &str| found == Some(&hex(name.as_bytes()));
                let first = found.next();
                if !(is(first, typename) || computed_varchar && is(first, "varchar"))
                    || found.next().is_some()
                {
                    return metadata_error();
                }
            }
            meta.nullable
        }
    };
    Ok(nullable)
}

fn hex(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}

/// py: `_project/project_execution_reader.py:262`
/// Check actual protocol types separately from configured scalar requirements (see the Python
/// docstring).
pub fn bind_native_output(
    output: &Arc<GeneralOutput>,
    route: &str,
    metadata: Option<&[NativeMeta]>,
) -> Result<Arc<ProducerResultBinding>, Raise> {
    _bind_output(output, route, metadata, false)
}

/// py: `_project/project_execution_reader.py:272`
/// Stored-chunk purpose: original requirements only, no native metadata.
pub fn bind_stored_output(
    output: &Arc<GeneralOutput>,
    route: &str,
) -> Result<Arc<ProducerResultBinding>, Raise> {
    _bind_output(output, route, None, true)
}

/// py: `_project/project_execution_reader.py:282`
/// One record batch of the `duckdb_arrow` route's result under its compiled schema (D79.04),
/// else DUCKDB_RESULT_CHECK.
///
/// The reader marks every field nullable, so the labels and their order, each column's Arrow type
/// of its field's DuckDB storage kind, no NULL in a non-null field and full validation are checked
/// before the compiled nullability is restored. Python's `pa` is the route's verified PyArrow;
/// here the batch is arrow-rs's.
///
/// # Errors
/// DUCKDB_RESULT_CHECK; `result_schema`'s raise for facts outside the family.
pub fn bind_duckdb_result(
    batch: &arrow_array::RecordBatch,
    facts: &pietto_emit::_project::project_duckdb_emission::DuckDBExecutionFacts,
) -> Result<arrow_array::RecordBatch, Raise> {
    let schema =
        crate::_project::project_duckdb_result::result_schema(facts).map_err(Raise::Other)?;
    let names = |s: &arrow_schema::Schema| {
        s.fields()
            .iter()
            .map(|f| f.name().clone())
            .collect::<Vec<_>>()
    };
    if names(&batch.schema()) != names(&schema) {
        return fail("DUCKDB_RESULT_CHECK");
    }
    let columns = (batch
        .columns()
        .iter()
        .zip(schema.fields())
        .zip(&facts.result))
    .map(|((column, field), (_, tag, _, _))| {
        let valid = column.to_data().validate_full().is_ok();
        match (restored(column, field, tag == "Json")).filter(|_| valid) {
            Some(column) => Ok(column),
            None => fail("DUCKDB_RESULT_CHECK").map_err(|e: Raise| e.of_column(field.name())),
        }
    })
    .collect::<Result<Vec<_>, Raise>>()?;
    arrow_array::RecordBatch::try_new(schema, columns)
        .map_err(|error| Raise::Other(Raised::new("ArrowInvalid", &error.to_string())))
}

/// The values of `column`, whose arrays are valid, as `field` declares them, or `None` where one
/// does not fit. DuckDB marks every field nullable and calls the row of a list `l`.
fn restored(
    column: &arrow_array::ArrayRef,
    field: &arrow_schema::Field,
    json: bool,
) -> Option<arrow_array::ArrayRef> {
    use arrow_array::cast::AsArray;
    use arrow_array::{Array, ListArray, StructArray};
    use arrow_schema::DataType;

    if !field.is_nullable() && column.null_count() != 0 {
        return None;
    }
    let mut column = column.clone();
    match field.data_type() {
        // DuckDB returns the fixed-width input and the binary parameter as BLOB.
        // Only an output verified as UUID can regain its logical Arrow type.
        DataType::FixedSizeBinary(16) => {
            let blobs = column.as_binary_opt::<i32>()?;
            let mut ids =
                arrow_array::builder::FixedSizeBinaryBuilder::with_capacity(blobs.len(), 16);
            for blob in blobs {
                match blob {
                    Some(bytes) => ids.append_value(bytes).ok()?,
                    None => ids.append_null(),
                }
            }
            column = Arc::new(ids.finish());
        }
        // DuckDB returns the BIGINT that it computes with.
        DataType::Duration(arrow_schema::TimeUnit::Microsecond) => {
            use arrow_array::types::{DurationMicrosecondType, Int64Type};
            let counts = column.as_primitive_opt::<Int64Type>()?;
            if (counts.iter().flatten()).any(|count| i128::from(count).abs() > MAX_DURATION) {
                return None;
            }
            column = Arc::new(counts.reinterpret_cast::<DurationMicrosecondType>());
        }
        DataType::List(item) => {
            let list = column.as_list_opt::<i32>()?;
            let DataType::Struct(fields) = item.data_type() else {
                return None;
            };
            let rows = list.values().as_struct_opt()?;
            if rows.null_count() != 0 || rows.num_columns() != fields.len() {
                return None;
            }
            let columns = (rows.columns().iter().zip(fields))
                .map(|(column, field)| restored(column, field, false))
                .collect::<Option<Vec<_>>>()?;
            let rows = StructArray::try_new(fields.clone(), columns, None).ok()?;
            let offsets = list.offsets().clone();
            let nulls = list.nulls().filter(|n| n.null_count() != 0).cloned();
            let list = ListArray::try_new(item.clone(), offsets, Arc::new(rows), nulls).ok()?;
            column = Arc::new(list);
        }
        _ => {}
    }
    if column.data_type() != field.data_type()
        || json
            && !column
                .as_string::<i32>()
                .iter()
                .flatten()
                .all(pyvalue::json_read::is_json_text)
    {
        return None;
    }
    // Arrow C++ full validation also checks each decimal against its precision.
    if let DataType::Decimal128(precision, _) = field.data_type() {
        let bound = 10i128.pow(u32::from(*precision));
        let values = column.as_primitive::<arrow_array::types::Decimal128Type>();
        if values.iter().flatten().any(|v| v <= -bound || v >= bound) {
            return None;
        }
    }
    Some(column)
}

/// py: `_project/project_execution_reader.py:310`
pub fn _bind_output(
    output: &Arc<GeneralOutput>,
    route: &str,
    metadata: Option<&[NativeMeta]>,
    stored: bool,
) -> Result<Arc<ProducerResultBinding>, Raise> {
    let columns = verify_output(
        output,
        &output.artifact,
        &output.contract,
        output.binding.as_ref(),
    )?;
    let family = family_of(&output.artifact);
    let expected = if route == "mysql_rows" {
        "mysql"
    } else {
        "postgres"
    };
    if !["postgres_rows", "postgres_adbc", "mysql_rows"].contains(&route) || family != expected {
        return fail("EXECUTION_METADATA_ROUTE");
    }
    // pg_column_arrays_v1 is a postgres_rows carrier; ADBC's pre-connection refusal is S12's
    // (D71.05). This is the binder's own backstop.
    let nested = columns.iter().any(|c| matches!(c, Column::Nested(_)));
    if nested && route != "postgres_rows" {
        return fail("NESTED_UNAVAILABLE");
    }
    // A collected field spans 1+F physical columns: its count, then its arrays.
    let width: usize = columns
        .iter()
        .map(|c| match c {
            Column::Nested(c) => 1 + c.children.len(),
            Column::Output(_) => 1,
        })
        .sum();
    let metadata: Vec<Option<&NativeMeta>> = match metadata {
        _ if stored => vec![None; width],
        Some(metadata) if metadata.len() == width => metadata.iter().map(Some).collect(),
        _ => return metadata_error(),
    };
    let mut observations = Vec::new();
    let mut position = 0;
    for column in &columns {
        match column {
            Column::Nested(column) => {
                let span = &metadata[position..position + 1 + column.children.len()];
                position += span.len();
                let (count, children) = _nested_observation(output, column, &family, span, stored)?;
                observations.push(Observed::Nested(count, children));
            }
            Column::Output(column) => {
                let meta = metadata[position];
                position += 1;
                let real = column.realization.as_ref().expect("verified output");
                let nullable = match meta {
                    None => None,
                    Some(meta) => check_native_column(
                        real,
                        route,
                        meta,
                        &column.label,
                        column.ordinal,
                        column.source_field.as_ref(),
                        Some(VerifiedResultColumn { output, column }),
                    )?,
                };
                observations.push(Observed::Scalar(_observation(
                    column, route, &family, meta, nullable,
                )?));
            }
        }
    }
    bind_producer(
        &output.contract,
        &output.artifact,
        &observations,
        None,
        Some(output.clone()),
    )
}

/// py: `_project/project_execution_reader.py:366`
/// One collected field's count and child observations (pg_column_arrays_v1): each physical
/// column is checked by position against its exact alias, the count's int8 and its child's
/// array OID.
pub fn _nested_observation(
    output: &GeneralOutput,
    column: &NestedOutputColumn,
    family: &str,
    metadata: &[Option<&NativeMeta>],
    stored: bool,
) -> Result<(ProducerObservation, Vec<ProducerObservation>), Raise> {
    let protocol =
        |meta: Option<&NativeMeta>, alias: &str, oids: [i64; 2]| -> Result<Option<bool>, Raise> {
            if stored {
                return Ok(None);
            }
            let Some(NativeMeta::Postgres(meta)) = meta else {
                return attribute("name");
            };
            if meta.name != alias || !oids.contains(&meta.type_code) {
                return metadata_error();
            }
            Ok(meta.null_ok)
        };
    let mut arrays = Vec::new();
    for child in &column.children {
        let real = child.realization.as_ref().expect("verified output");
        let declared = child.source_field.as_deref().and_then(declared_storage);
        // `varchar[]` for the values of a varchar column, and for some computed from one.
        arrays.push(match lookup(PG_ARRAYS, &str_of(&real.storage, "kind")?) {
            Some(1009) if declared.is_none() && declares(output, "pg_varchar") => [1009, 1015],
            Some(1009) if declared.as_deref() == Some("pg_varchar") => [1015; 2],
            Some(oid) => [oid; 2],
            None => return fail("PRODUCER_UNSUPPORTED"),
        });
    }
    let mut count = ProducerObservation::new(column.ordinal, &column.label, family, "pg_int8");
    count.lower = Some(0);
    count.upper = Some(MAX_CHILD_ROWS);
    count.protocol_nullable = protocol(metadata[0], &column.aliases[0], [20; 2])?;
    count.domain = "child_count".to_owned();
    let mut children = Vec::new();
    for (((child, meta), alias), oids) in column
        .children
        .iter()
        .zip(&metadata[1..])
        .zip(&column.aliases[1..])
        .zip(&arrays)
    {
        let nullable = protocol(*meta, alias, *oids)?;
        children.push(_observation(
            child,
            "postgres_rows",
            family,
            None,
            nullable,
        )?);
    }
    Ok((count, children))
}

/// py: `_project/project_execution_reader.py:409`
/// Configured requirements of one scalar output; `meta` is its native description (None when
/// stored) and `nullable` the adapter's protocol evidence, never logical NULL authority.
pub fn _observation(
    column: &OutputColumn,
    route: &str,
    family: &str,
    meta: Option<&NativeMeta>,
    nullable: Option<bool>,
) -> Result<ProducerObservation, Raise> {
    let real = column.realization.as_ref().expect("verified output");
    let storage = str_of(&real.storage, "kind")?;
    let mut domain = str_of(&real.domain, "kind")?;
    let carrier = match (real.tag.as_str(), family) {
        ("Int" | "Duration", _) => "int",
        ("Bool", "postgres") => "bool",
        ("Bool", _) => "int01",
        ("Float", _) => "float",
        ("Text" | "Json", _) => "str",
        ("Bytes", _) => "bytes",
        ("Decimal", _) => "decimal",
        ("Date", _) => "date",
        ("Timestamp" | "Instant", _) => "datetime",
        ("UUID", "postgres") => "uuid",
        ("UUID", _) => "bytes16",
        (tag, _) => return Err(Raise::Other(Raised::new("KeyError", tag))),
    };
    let mut observation = ProducerObservation::new(column.ordinal, &column.label, family, &storage);
    match real.tag.as_str() {
        "Bytes" if storage == "my_blob" => observation.upper = Some(65535),
        "Bytes" if storage == "my_varbinary" => {
            observation.upper = Some(int_of(real.storage.get("length"))?);
        }
        "Int" => {
            observation.lower = Some(int_of(real.domain.get("min"))?);
            observation.upper = Some(int_of(real.domain.get("max"))?);
        }
        "Text" => {
            // shortcut: Python carries the domain's raw entries into the observation; results'
            // `_verify_leaf` refuses any malformed realization (PRODUCER_DOMAIN) before it
            // compares the observation, so a non-int reads as None and a non-str as "" here.
            // Upgrade if an observation is ever read before that check.
            observation.text = Some(TextObservation {
                max_characters: int_of(real.domain.get("max_characters")).ok(),
                encoding: str_of(&real.domain, "encoding").unwrap_or_default(),
                collation: str_of(&real.domain, "collation").unwrap_or_default(),
                padding: str_of(&real.domain, "padding").unwrap_or_default(),
                storage_length: (real.storage.get("length")).and_then(|v| int_of(Some(v)).ok()),
                labels: text_labels(&real.domain),
            });
        }
        "Decimal" => {
            use pietto_emit::_project::project_sql_emission_inspection::InspectionColumn;

            let precision = int_of(real.domain.get("precision"))?;
            let scale = int_of(real.domain.get("scale"))?;
            if route == "postgres_rows"
                && let Some(NativeMeta::Postgres(meta)) = meta
            {
                for (observed, expected) in [(meta.precision, precision), (meta.scale, scale)] {
                    if observed.is_some_and(|observed| observed != expected) {
                        return metadata_error();
                    }
                }
            }
            if let Some(NativeMeta::MySQL(meta)) = meta
                && let InspectionColumn::Row(row) = &column.original
                && row
                    .column()
                    .aggregate
                    .as_ref()
                    .and_then(|a| a.function.as_deref())
                    == Some("sum")
                // Its SQL says NOT NULL only where a COALESCE gives the 0 of a sum over no rows.
                && (meta.flags & 32 != 0
                    || !(nullable == Some(true)
                        || nullable == Some(false) && real.nullable_false())
                    || i64::from(meta.decimals) != scale
                    || i64::from(meta.column_length) != precision + 1 + i64::from(scale > 0))
            {
                return metadata_error();
            }
            observation.decimal = Some(DecimalObservation { precision, scale });
        }
        "Timestamp" | "UUID" => {
            let Some(meaning) = &column.field.meaning else {
                return attribute("law");
            };
            observation.meaning = Some(law_of(meaning));
            if real.tag == "Timestamp" {
                observation.fractional_seconds = Some(6);
            }
        }
        "Instant" => observation.fractional_seconds = Some(6),
        // Verified native window ratios have the original float64 law. Their consumer retains
        // finite binary64 and rejects NaN/Inf.
        "Float" => domain = "finite_float".to_owned(),
        _ => {}
    }
    observation.protocol_nullable = nullable;
    observation.domain = domain;
    observation.carrier = carrier.to_owned();
    Ok(observation)
}

/// `re.fullmatch(r"[+-]?[0-9]+(?:\.[0-9]+)?", value)` (ASCII digits only, as Python's `[0-9]`).
fn plain_decimal(value: &PyStr) -> bool {
    let Some(text) = value.as_str() else {
        return false;
    };
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
    match unsigned.split_once('.') {
        Some((whole, fraction)) => digits(whole) && digits(fraction),
        None => digits(unsigned),
    }
}

/// One driver value as its column's logical value, checked.
fn _native_value(route: &str, leaf: &Leaf<'_>, value: &Value) -> Result<Value, Raise> {
    use pyvalue::decimal::DecimalValue as Parsed;
    let carrier = || fail("EXECUTION_CARRIER");
    let value = match (route, leaf.kind, value) {
        ("postgres_adbc", "Decimal", Value::Str(text)) => {
            let plain = plain_decimal(text);
            // More digits before the point than any declaration admits, zeros too: the
            // driver writes zeros for a number of 131,072 digits.
            let whole = |text: &str| text.find('.').unwrap_or(text.len());
            if plain && text.as_str().map_or(0, whole) > 256 {
                return fail("VALUE_DOMAIN");
            }
            match Parsed::parse(text) {
                Ok(Parsed::Finite(decimal)) if plain => {
                    Value::Decimal(DecimalValue::Finite(decimal))
                }
                // NaN and the infinities, which a numeric column can hold and no declared
                // one admits.
                Ok(number) if !number.is_finite() => return fail("VALUE_DOMAIN"),
                _ => return carrier(),
            }
        }
        ("postgres_adbc", "Decimal", value) if !matches!(value, Value::None) => {
            return carrier();
        }
        ("mysql_rows", "Text" | "Json", Value::Bytes(bytes)) => match std::str::from_utf8(bytes) {
            Ok(text) => Value::Str(PyStr::from(text)),
            Err(_) => return carrier(),
        },
        _ => value.clone(),
    };
    // The original scalar validator owns meaning, precision and range.
    _value(&value, leaf, false)?;
    Ok(value)
}

/// py: `_project/project_execution_reader.py:469`
/// Closed lossless transport conversions, never inferred from result labels: the producer and
/// each row's values (MySQL Text or Json bytes as UTF-8, ADBC Decimal text as a Decimal).
pub fn decode_native_rows(
    output: &Arc<GeneralOutput>,
    route: &str,
    metadata: Option<&[NativeMeta]>,
    rows: &[Vec<Value>],
) -> Result<(Arc<ProducerResultBinding>, Vec<Vec<Value>>), Raise> {
    let producer = bind_native_output(output, route, metadata)?;
    let mut result = Vec::with_capacity(rows.len());
    for row in rows {
        if row.len() != producer.fields.len() {
            return fail("EXECUTION_METADATA");
        }
        let mut values = Vec::with_capacity(row.len());
        for (value, bound) in row.iter().zip(&producer.fields) {
            // ADBC and MySQL rows never carry a nested field (pg_column_arrays_v1).
            let Bound::Field(bound) = bound else {
                return fail("NESTED_UNAVAILABLE");
            };
            let value = _native_value(route, &bound.leaf(), value)
                .map_err(|e| e.of_column(&bound.field.label))?;
            values.push(value);
        }
        result.push(values);
    }
    Ok((producer, result))
}

/// py: `_project/project_execution_reader.py:564`
/// Each returned batch is owned/checked; EOF must come from the adapter.
pub struct ExecutionPayloads {
    pub request: Arc<ExecutionRequest>,
    pub producer: Arc<ProducerResultBinding>,
    pub binding: Arc<pietto_results::_project::project_arrow_result::ArrowResultBinding>,
    pub rows: i64,
    pub batches: i64,
    pub bytes: i64,
    /// The elements of the collections of the delivered rows.
    pub children: i64,
    /// A row that did not go into the last batch any more.
    pub next: Option<Row>,
}
impl PartialEq for ExecutionPayloads {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ExecutionPayloads {}
impl std::hash::Hash for ExecutionPayloads {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ExecutionPayloads {
    /// py: line 567
    ///
    /// # Errors
    /// The binding's refusals; EXECUTION_OUTPUT_ROOT for a producer of another output.
    pub fn new(
        request: &Arc<ExecutionRequest>,
        description: Option<&[NativeMeta]>,
        producer: Option<Arc<ProducerResultBinding>>,
    ) -> Result<Self, Raise> {
        let producer = match producer {
            None => bind_native_projection(request, description)?,
            Some(producer) => {
                let held = request.artifact.held();
                pietto_results::_project::project_result_binding::verify_producer_binding(
                    &producer,
                    request.contract(),
                    &held,
                )?;
                let same = match (&producer.output, &request.output) {
                    (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                    (None, None) => true,
                    _ => false,
                };
                if !same {
                    return fail("EXECUTION_OUTPUT_ROOT");
                }
                producer
            }
        };
        let binding = pietto_results::_project::project_arrow_result::bind_arrow(
            &producer, None, None, None, None, None,
        )?;
        Ok(Self {
            request: request.clone(),
            producer,
            binding,
            rows: 0,
            batches: 0,
            bytes: 0,
            children: 0,
            next: None,
        })
    }
    /// py: line 584
    /// One fetched chunk as an owned, checked batch, charged to the request's limits.
    ///
    /// # Errors
    /// EXECUTION_RESOURCE_LIMIT; the carrier's and the batch builder's refusals.
    pub fn accept(&mut self, rows: &[Value]) -> Result<ManagedBatch, Raise> {
        if self.rows + rows.len() as i64 > self.request.limits.max_rows {
            return fail("EXECUTION_RESOURCE_LIMIT");
        }
        let managed = build_managed_batch(
            &self.binding,
            &Value::List(rows.to_vec()),
            &self.batch_limits(),
        )?;
        self.deliver(managed, rows.len() as i64, 0)
    }

    /// The request's limits of one batch.
    #[must_use]
    pub fn batch_limits(&self) -> BatchLimits {
        BatchLimits {
            rows: self.request.limits.batch_rows,
            bytes: self.request.limits.batch_bytes,
            ..Default::default()
        }
    }

    /// Charges a checked batch of `rows` rows, whose collections hold `children` elements, to the
    /// request's limits.
    ///
    /// # Errors
    /// `EXECUTION_RESOURCE_LIMIT` past `max_bytes`; the batch is closed then.
    pub fn deliver(
        &mut self,
        mut managed: ManagedBatch,
        rows: i64,
        children: i64,
    ) -> Result<ManagedBatch, Raise> {
        let charge = managed.usage.0.max(managed.usage.1);
        if self.bytes + charge > self.request.limits.max_bytes {
            managed.close();
            return fail("EXECUTION_RESOURCE_LIMIT");
        }
        self.rows += rows;
        self.batches += 1;
        self.bytes += charge;
        self.children += children;
        Ok(managed)
    }
}
