//! The columns that an Arrow IPC file or stream states in its schema message, as the DuckDB
//! types of the Arrow types that the `duckdb_arrow` route reads (`pietto contract draft --from`).
//! Only the schema message is read, from its verified flatbuffer tables: `arrow_ipc::convert`
//! panics on tables that verification admits.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::io::{Read, Seek, SeekFrom};

use arrow_ipc::{
    DateUnit, Field, MessageHeader, MetadataVersion, Precision, TimeUnit, Type,
    root_as_message_with_opts,
};

/// The most bytes of the schema message.
const MAX_METADATA: usize = 1024 * 1024;
/// The most bytes before the schema message of a file.
const MAX_PADDING: usize = 64;
/// The first bytes of an IPC file, and its last six.
const FILE_MAGIC: &[u8; 8] = b"ARROW1\0\0";

/// The Arrow type as DuckDB's name for it where the route reads it, else as `arrow NAME`, which
/// is no DuckDB type.
fn type_text(field: &Field<'_>) -> String {
    let other = |name: &str| format!("arrow {name}");
    let extension = field
        .custom_metadata()
        .into_iter()
        .flatten()
        .find(|entry| entry.key() == Some("ARROW:extension:name"));
    if let Some(entry) = extension {
        return other(&format!("extension {}", entry.value().unwrap_or_default()));
    }
    if field.dictionary().is_some() {
        return other("dictionary");
    }
    let known = match field.type_type() {
        Type::Int => field
            .type_as_int()
            .filter(|t| t.bitWidth() == 64 && t.is_signed())
            .map(|_| "BIGINT".to_owned()),
        Type::Bool => Some("BOOLEAN".to_owned()),
        Type::Utf8 => Some("VARCHAR".to_owned()),
        Type::Binary => Some("BLOB".to_owned()),
        Type::FloatingPoint => field
            .type_as_floating_point()
            .filter(|t| t.precision() == Precision::DOUBLE)
            .map(|_| "DOUBLE".to_owned()),
        Type::Date => field
            .type_as_date()
            .filter(|t| t.unit() == DateUnit::DAY)
            .map(|_| "DATE".to_owned()),
        Type::Timestamp => field
            .type_as_timestamp()
            .filter(|t| t.unit() == TimeUnit::MICROSECOND)
            .and_then(|t| match t.timezone() {
                None => Some("TIMESTAMP".to_owned()),
                Some("UTC") => Some("TIMESTAMP WITH TIME ZONE".to_owned()),
                Some(_) => None,
            }),
        Type::Decimal => field
            .type_as_decimal()
            .filter(|t| t.bitWidth() == 128 && t.scale() >= 0)
            .map(|t| format!("DECIMAL({},{})", t.precision(), t.scale())),
        _ => None,
    };
    known.unwrap_or_else(|| {
        other(match field.type_type() {
            // Its width, unit or precision is another one than the route reads.
            Type::Int => "integer of another width",
            Type::FloatingPoint => "float of another width",
            Type::Date => "date64",
            Type::Timestamp => "timestamp with another unit or time zone",
            Type::Decimal => "decimal of another width or scale",
            named => named.variant_name().unwrap_or("type"),
        })
    })
}

/// The (name, type, may be NULL) of each column of the Arrow IPC file or stream `source`.
///
/// # Errors
/// What makes `source` no Arrow IPC file or stream that is whole up to its schema.
pub fn ipc_columns(source: &mut (impl Read + Seek)) -> Result<Vec<(String, String, bool)>, String> {
    let read = |source: &mut dyn Read, size: usize| -> Result<Vec<u8>, String> {
        let mut data = vec![0; size];
        source
            .read_exact(&mut data)
            .map_err(|_| "The Arrow file ends before its schema.".to_owned())?;
        Ok(data)
    };
    let mut head = read(source, 8)?;
    if head == FILE_MAGIC {
        // A file that was cut has no footer, so no reader opens it.
        let mut tail = [0; 6];
        source
            .seek(SeekFrom::End(-6))
            .and_then(|_| source.read_exact(&mut tail))
            .and_then(|()| source.seek(SeekFrom::Start(8)))
            .map_err(|_| "The Arrow file could not be read.".to_owned())?;
        if !FILE_MAGIC.starts_with(&tail) {
            return Err("The Arrow file does not end as an Arrow IPC file does.".to_owned());
        }
        head = read(source, 8)?;
        // The schema message follows the padding: to 8 bytes, or to the writer's alignment, which
        // is 64 in arrow-rs.
        let mut padded = 8;
        while head == [0; 8] && padded < MAX_PADDING {
            head = read(source, 8)?;
            padded += 8;
        }
    }
    let bad = || "The Arrow file has no readable schema message.".to_owned();
    let (mark, length) = head.split_at(4);
    let length: [u8; 4] = length.try_into().map_err(|_| bad())?;
    let length = usize::try_from(i32::from_le_bytes(length)).map_err(|_| bad())?;
    if mark != [0xff; 4] || length == 0 {
        return Err(bad());
    }
    if length > MAX_METADATA {
        return Err(format!(
            "The Arrow schema exceeds {MAX_METADATA} bytes of metadata."
        ));
    }
    let data = read(source, length)?;
    let options = flatbuffers::VerifierOptions {
        max_apparent_size: 16 * MAX_METADATA,
        ..flatbuffers::VerifierOptions::default()
    };
    let message = root_as_message_with_opts(&options, &data).map_err(|_| bad())?;
    if message.header_type() != MessageHeader::Schema
        || !(MetadataVersion::V4..=MetadataVersion::V5).contains(&message.version())
    {
        return Err(bad());
    }
    let schema = message.header_as_schema().ok_or_else(bad)?;
    Ok(schema
        .fields()
        .into_iter()
        .flatten()
        .map(|field| {
            (
                field.name().unwrap_or_default().to_owned(),
                type_text(&field),
                field.nullable(),
            )
        })
        .collect())
}

#[cfg(test)]
#[allow(clippy::panic, clippy::unwrap_used, clippy::expect_used)] // tests
mod tests {
    use std::io::Cursor;
    use std::sync::Arc;

    use arrow_ipc::writer::{FileWriter, StreamWriter};
    use arrow_schema::{DataType, Field, Schema};

    use super::*;

    /// No cut and no changed byte of a file or a stream brings the reader down, and neither
    /// makes it read a schema of more bytes than the limit.
    #[test]
    fn a_damaged_file_is_read_or_refused() {
        let nested = DataType::Struct(vec![Field::new("x", DataType::Int64, true)].into());
        let schema = Schema::new(vec![
            Field::new("id", DataType::Int64, false),
            Field::new("total", DataType::Decimal128(12, 2), true),
            Field::new(
                "parts",
                DataType::List(Arc::new(Field::new("item", nested, true))),
                true,
            ),
        ]);
        let mut file = FileWriter::try_new(Vec::new(), &schema).unwrap();
        file.finish().unwrap();
        let mut stream = StreamWriter::try_new(Vec::new(), &schema).unwrap();
        stream.finish().unwrap();
        for (whole, start) in [
            (file.into_inner().unwrap(), 64),
            (stream.into_inner().unwrap(), 0),
        ] {
            let columns = |data: &[u8]| ipc_columns(&mut Cursor::new(data));
            let found: Vec<(String, String, bool)> = columns(&whole).unwrap();
            let found: Vec<_> = found
                .iter()
                .map(|(n, t, null)| (&**n, &**t, *null))
                .collect();
            assert_eq!(
                found,
                [
                    ("id", "BIGINT", false),
                    ("total", "DECIMAL(12,2)", true),
                    ("parts", "arrow List", true)
                ]
            );
            for at in 0..whole.len() {
                let _ = columns(&whole[..at]);
                for byte in [0, 1, 0x7f, 0x80, 0xff] {
                    let mut changed = whole.clone();
                    changed[at] = byte;
                    let _ = columns(&changed);
                }
            }
            let mut long = whole.clone();
            long[start + 4..start + 8].copy_from_slice(&(MAX_METADATA as i32 + 1).to_le_bytes());
            assert!(
                columns(&long)
                    .unwrap_err()
                    .contains("exceeds 1048576 bytes")
            );
        }
    }
}
