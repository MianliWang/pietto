//! A result field as pyarrow 26.0.1 imports the driver's C schema: the storage
//! type, the canonical extension type it recognizes (`arrow.uuid`,
//! `arrow.json`, `arrow.opaque`), and the metadata left on the field.

use pietto_adbc::SchemaField;

/// An Arrow storage type the driver produces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DataType {
    /// `bool`.
    Bool,
    /// `int16`.
    Int16,
    /// `int32`.
    Int32,
    /// `int64`.
    Int64,
    /// `float`.
    Float32,
    /// `double`.
    Float64,
    /// `string`.
    Utf8,
    /// `binary`.
    Binary,
    /// `fixed_size_binary[16]` (uuid).
    FixedSizeBinary16,
    /// `date32[day]`.
    Date32,
    /// `time64[us]`.
    Time64,
    /// `timestamp[us]` or `timestamp[us, tz=UTC]`.
    Timestamp {
        /// `tz=UTC`.
        utc: bool,
    },
    /// `month_day_nano_interval`.
    MonthDayNano,
    /// `list<item: ...>`.
    List(Box<Field>),
    /// `struct<...>`.
    Struct(Vec<Field>),
    /// Any other C format string (the driver produces none).
    Other(String),
}

/// The canonical extension type pyarrow recognizes on a field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Extension {
    /// `arrow.uuid`.
    Uuid,
    /// `arrow.json`.
    Json,
    /// `arrow.opaque`.
    Opaque {
        /// `type_name`.
        type_name: String,
        /// `vendor_name`.
        vendor_name: String,
    },
}

/// One result field as pyarrow imports it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    /// `field.name`.
    pub name: String,
    /// The storage type.
    pub data_type: DataType,
    /// The extension type, when there is one.
    pub extension: Option<Extension>,
    /// `field.metadata` items in order, a recognized extension's keys removed.
    pub metadata: Vec<(Vec<u8>, Vec<u8>)>,
    /// `field.nullable`.
    pub nullable: bool,
}

const NAME: &[u8] = b"ARROW:extension:name";
const METADATA: &[u8] = b"ARROW:extension:metadata";

/// `OpaqueType::Deserialize` of the JSON the driver writes:
/// `{"type_name": "T", "vendor_name": "V"}`.
fn opaque(json: &[u8]) -> Option<Extension> {
    // shortcut: only the driver's own shape (no escapes, this key order); a typname with a
    // quote or backslash would differ from pyarrow's JSON parse. Upgrade if a cell has one.
    let json = std::str::from_utf8(json).ok()?;
    let rest = json
        .strip_prefix("{\"type_name\": \"")?
        .strip_suffix("\"}")?;
    let (type_name, vendor_name) = rest.split_once("\", \"vendor_name\": \"")?;
    Some(Extension::Opaque {
        type_name: type_name.to_owned(),
        vendor_name: vendor_name.to_owned(),
    })
}

impl Field {
    /// pyarrow's import of one C schema field.
    pub(crate) fn from_c(field: &SchemaField) -> Self {
        let mut children = field.children.iter().map(Field::from_c);
        let data_type = match field.format.as_str() {
            "b" => DataType::Bool,
            "s" => DataType::Int16,
            "i" => DataType::Int32,
            "l" => DataType::Int64,
            "f" => DataType::Float32,
            "g" => DataType::Float64,
            "u" => DataType::Utf8,
            "z" => DataType::Binary,
            "w:16" => DataType::FixedSizeBinary16,
            "tdD" => DataType::Date32,
            "ttu" => DataType::Time64,
            "tsu:" => DataType::Timestamp { utc: false },
            "tsu:UTC" => DataType::Timestamp { utc: true },
            "tin" => DataType::MonthDayNano,
            "+l" if field.children.len() == 1 => {
                DataType::List(Box::new(children.next().expect("one child")))
            }
            "+s" => DataType::Struct(children.collect()),
            other => DataType::Other(other.to_owned()),
        };
        let get = |key: &[u8]| (field.metadata.iter()).find_map(|(k, v)| (k == key).then_some(v));
        let extension = match get(NAME).map(Vec::as_slice) {
            Some(b"arrow.uuid") if data_type == DataType::FixedSizeBinary16 => {
                Some(Extension::Uuid)
            }
            Some(b"arrow.json") if data_type == DataType::Utf8 => Some(Extension::Json),
            Some(b"arrow.opaque") => get(METADATA).and_then(|json| opaque(json)),
            _ => None,
        };
        let metadata = (field.metadata.iter())
            .filter(|(k, _)| extension.is_none() || (k != NAME && k != METADATA))
            .cloned()
            .collect();
        Field {
            name: field.name.clone(),
            data_type,
            extension,
            metadata,
            nullable: field.nullable,
        }
    }

    /// `str(field.type)`.
    #[must_use]
    pub fn type_string(&self) -> String {
        let storage = self.data_type.storage_string();
        match &self.extension {
            None => storage,
            Some(Extension::Uuid) => "extension<arrow.uuid>".to_owned(),
            Some(Extension::Json) => "extension<arrow.json>".to_owned(),
            Some(Extension::Opaque {
                type_name,
                vendor_name,
            }) => format!(
                "extension<arrow.opaque[storage_type={storage}, type_name={type_name}, vendor_name={vendor_name}]>"
            ),
        }
    }
}

impl DataType {
    fn storage_string(&self) -> String {
        match self {
            DataType::Bool => "bool".to_owned(),
            DataType::Int16 => "int16".to_owned(),
            DataType::Int32 => "int32".to_owned(),
            DataType::Int64 => "int64".to_owned(),
            DataType::Float32 => "float".to_owned(),
            DataType::Float64 => "double".to_owned(),
            DataType::Utf8 => "string".to_owned(),
            DataType::Binary => "binary".to_owned(),
            DataType::FixedSizeBinary16 => "fixed_size_binary[16]".to_owned(),
            DataType::Date32 => "date32[day]".to_owned(),
            DataType::Time64 => "time64[us]".to_owned(),
            DataType::Timestamp { utc: false } => "timestamp[us]".to_owned(),
            DataType::Timestamp { utc: true } => "timestamp[us, tz=UTC]".to_owned(),
            DataType::MonthDayNano => "month_day_nano_interval".to_owned(),
            DataType::List(item) => format!("list<item: {}>", item.type_string()),
            DataType::Struct(fields) => format!(
                "struct<{}>",
                fields
                    .iter()
                    .map(|f| format!("{}: {}", f.name, f.type_string()))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            // shortcut: pyarrow names a type the driver never produces otherwise; upgrade if one appears.
            DataType::Other(format) => format.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(
        name: &str,
        format: &str,
        metadata: &[(&str, &str)],
        children: Vec<SchemaField>,
    ) -> SchemaField {
        SchemaField {
            name: name.to_owned(),
            format: format.to_owned(),
            nullable: true,
            metadata: (metadata.iter())
                .map(|(k, v)| (k.as_bytes().to_vec(), v.as_bytes().to_vec()))
                .collect(),
            children,
        }
    }

    #[test]
    fn pyarrow_views() {
        let n = Field::from_c(&c(
            "n",
            "u",
            &[
                ("ADBC:postgresql:typname", "numeric"),
                ("ARROW:extension:name", "arrow.opaque"),
                (
                    "ARROW:extension:metadata",
                    r#"{"type_name": "numeric", "vendor_name": "PostgreSQL"}"#,
                ),
                ("POSTGRESQL:type", "numeric"),
            ],
            vec![],
        ));
        assert_eq!(
            n.type_string(),
            "extension<arrow.opaque[storage_type=string, type_name=numeric, vendor_name=PostgreSQL]>"
        );
        assert_eq!(n.metadata.len(), 2);
        assert_eq!(n.metadata[1].0, b"POSTGRESQL:type");
        let l = Field::from_c(&c("a", "+l", &[], vec![c("item", "i", &[], vec![])]));
        assert_eq!(l.type_string(), "list<item: int32>");
        let u = Field::from_c(&c(
            "u",
            "w:16",
            &[("ARROW:extension:name", "arrow.uuid")],
            vec![],
        ));
        assert_eq!(
            (u.type_string().as_str(), u.metadata.len()),
            ("extension<arrow.uuid>", 0)
        );
        let t = Field::from_c(&c("t", "tsu:UTC", &[], vec![]));
        assert_eq!(t.type_string(), "timestamp[us, tz=UTC]");
    }
}
