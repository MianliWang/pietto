//! Arrow C++'s IPC stream writer as PyArrow 26.0.1 runs it for `encode_ipc` (lead ruling
//! R-W9-29): message metadata built with the `FlatBufferBuilder` calls of Arrow C++'s
//! `metadata_internal.cc` (flatbuffers-rs ports the C++ builder: the same calls give the same
//! back-to-front layout, alignment and shared vtables), bodies from arrow-rs (byte-equal to
//! Arrow C++'s), and every write in `WriteIpcPayload`'s chunks, so a bounded sink refuses at the
//! same write. Only the schema shapes Pietto binds are laid out; any other fails closed.

use arrow_array::{Array, RecordBatch};
use arrow_data::ArrayData;
use arrow_ipc::writer::{DictionaryTracker, IpcDataGenerator, IpcWriteContext, IpcWriteOptions};
use arrow_ipc::{
    Binary, BinaryArgs, Bool, BoolArgs, Date, DateArgs, DateUnit, Decimal, DecimalArgs, Duration,
    DurationArgs, FieldArgs, FieldNode, FixedSizeBinary, FixedSizeBinaryArgs, FloatingPoint,
    FloatingPointArgs, Int, IntArgs, KeyValue, KeyValueArgs, LargeUtf8, LargeUtf8Args, List,
    ListArgs, Message, MessageArgs, MessageHeader, MetadataVersion, Precision, RecordBatchArgs,
    SchemaArgs, Struct_, Struct_Args, TimeUnit as FbTimeUnit, Timestamp, TimestampArgs, Type, Utf8,
    Utf8Args,
};
use arrow_schema::{ArrowError, DataType, Field, Schema, TimeUnit};
use flatbuffers::{FlatBufferBuilder, UnionWIPOffset, WIPOffset};

const CONTINUATION: [u8; 4] = [0xff; 4];
const PADDING: [u8; 8] = [0; 8];
const EXTENSION_NAME: &str = "ARROW:extension:name";
const EXTENSION_METADATA: &str = "ARROW:extension:metadata";

fn unsupported<T>(what: impl std::fmt::Debug) -> Result<T, ArrowError> {
    Err(ArrowError::NotYetImplemented(format!(
        "Arrow C++ IPC layout of {what:?}"
    )))
}

fn int<'f>(fbb: &mut FlatBufferBuilder<'f>, bits: i32) -> (Type, WIPOffset<UnionWIPOffset>) {
    let args = IntArgs {
        bitWidth: bits,
        is_signed: true,
    };
    (Type::Int, Int::create(fbb, &args).as_union_value())
}

fn decimal<'f>(
    fbb: &mut FlatBufferBuilder<'f>,
    precision: u8,
    scale: i8,
    bits: i32,
) -> (Type, WIPOffset<UnionWIPOffset>) {
    let args = DecimalArgs {
        precision: precision.into(),
        scale: scale.into(),
        bitWidth: bits,
    };
    (Type::Decimal, Decimal::create(fbb, &args).as_union_value())
}

/// `FieldToFlatbufferVisitor::GetResult` (creation order read from PyArrow's bytes): the
/// children (inside the type's visit), the type, the extension's key-values, the name, the
/// children vector, the field.
fn field<'f>(
    fbb: &mut FlatBufferBuilder<'f>,
    field: &Field,
) -> Result<WIPOffset<arrow_ipc::Field<'f>>, ArrowError> {
    let mut children = Vec::new();
    let (type_type, kind) = match field.data_type() {
        DataType::Boolean => (Type::Bool, Bool::create(fbb, &BoolArgs {}).as_union_value()),
        DataType::Int8 => int(fbb, 8),
        DataType::Int16 => int(fbb, 16),
        DataType::Int32 => int(fbb, 32),
        DataType::Int64 => int(fbb, 64),
        DataType::Float64 => {
            let args = FloatingPointArgs {
                precision: Precision::DOUBLE,
            };
            let kind = FloatingPoint::create(fbb, &args).as_union_value();
            (Type::FloatingPoint, kind)
        }
        DataType::Binary => (
            Type::Binary,
            Binary::create(fbb, &BinaryArgs {}).as_union_value(),
        ),
        DataType::Utf8 => (Type::Utf8, Utf8::create(fbb, &Utf8Args {}).as_union_value()),
        DataType::LargeUtf8 => {
            let kind = LargeUtf8::create(fbb, &LargeUtf8Args {}).as_union_value();
            (Type::LargeUtf8, kind)
        }
        DataType::Decimal128(precision, scale) => decimal(fbb, *precision, *scale, 128),
        DataType::Decimal256(precision, scale) => decimal(fbb, *precision, *scale, 256),
        DataType::Date32 => {
            let args = DateArgs {
                unit: DateUnit::DAY,
            };
            (Type::Date, Date::create(fbb, &args).as_union_value())
        }
        DataType::Timestamp(TimeUnit::Microsecond, zone) => {
            let args = TimestampArgs {
                unit: FbTimeUnit::MICROSECOND,
                timezone: zone.as_deref().map(|zone| fbb.create_string(zone)),
            };
            (
                Type::Timestamp,
                Timestamp::create(fbb, &args).as_union_value(),
            )
        }
        DataType::Duration(TimeUnit::Microsecond) => {
            let args = DurationArgs {
                unit: FbTimeUnit::MICROSECOND,
            };
            let kind = Duration::create(fbb, &args).as_union_value();
            (Type::Duration, kind)
        }
        DataType::FixedSizeBinary(width) => {
            let args = FixedSizeBinaryArgs { byteWidth: *width };
            let kind = FixedSizeBinary::create(fbb, &args).as_union_value();
            (Type::FixedSizeBinary, kind)
        }
        DataType::List(item) => {
            children.push(self::field(fbb, item)?);
            (Type::List, List::create(fbb, &ListArgs {}).as_union_value())
        }
        DataType::Struct(fields) => {
            for child in fields {
                children.push(self::field(fbb, child)?);
            }
            (
                Type::Struct_,
                Struct_::create(fbb, &Struct_Args {}).as_union_value(),
            )
        }
        other => return unsupported(other),
    };
    let custom_metadata = extension(fbb, field)?;
    let name = fbb.create_string(field.name());
    let children = fbb.create_vector(&children);
    let args = FieldArgs {
        name: Some(name),
        nullable: field.is_nullable(),
        type_type,
        type_: Some(kind),
        dictionary: None,
        children: Some(children),
        custom_metadata,
    };
    Ok(arrow_ipc::Field::create(fbb, &args))
}

/// An extension type's two keys (arrow-rs carries them as field metadata; Arrow C++ appends
/// them from its `extra_type_metadata_` map, in that map's iteration order); a field with any
/// other metadata is not a shape Pietto binds.
fn extension<'f>(
    fbb: &mut FlatBufferBuilder<'f>,
    field: &Field,
) -> Result<
    Option<WIPOffset<flatbuffers::Vector<'f, flatbuffers::ForwardsUOffset<KeyValue<'f>>>>>,
    ArrowError,
> {
    let metadata = field.metadata();
    if metadata.is_empty() {
        return Ok(None);
    }
    let (Some(name), Some(serialized), 2) = (
        metadata.get(EXTENSION_NAME),
        metadata.get(EXTENSION_METADATA),
        metadata.len(),
    ) else {
        return unsupported(metadata);
    };
    let mut pairs = Vec::new();
    for (key, value) in [(EXTENSION_METADATA, serialized), (EXTENSION_NAME, name)] {
        let key = fbb.create_string(key);
        let value = fbb.create_string(value);
        let args = KeyValueArgs {
            key: Some(key),
            value: Some(value),
        };
        pairs.push(KeyValue::create(fbb, &args));
    }
    Ok(Some(fbb.create_vector(&pairs)))
}

/// `WriteFBMessage`: the message table over a finished header, V5, no custom metadata.
fn message(
    mut fbb: FlatBufferBuilder<'_>,
    header_type: MessageHeader,
    header: WIPOffset<UnionWIPOffset>,
    body_length: i64,
) -> Vec<u8> {
    let args = MessageArgs {
        version: MetadataVersion::V5,
        header_type,
        header: Some(header),
        bodyLength: body_length,
        custom_metadata: None,
    };
    let root = Message::create(&mut fbb, &args);
    fbb.finish(root, None);
    fbb.finished_data().to_vec()
}

/// `WriteSchemaMessage` (`SchemaToFlatbuffer`): the fields, their vector, the schema.
pub fn schema_message(schema: &Schema) -> Result<Vec<u8>, ArrowError> {
    if !schema.metadata().is_empty() {
        return unsupported(schema.metadata());
    }
    let mut fbb = FlatBufferBuilder::new();
    let mut fields = Vec::new();
    for child in schema.fields() {
        fields.push(field(&mut fbb, child)?);
    }
    let fields = fbb.create_vector(&fields);
    let args = SchemaArgs {
        fields: Some(fields),
        ..Default::default()
    };
    let header = arrow_ipc::Schema::create(&mut fbb, &args).as_union_value();
    Ok(message(fbb, MessageHeader::Schema, header, 0))
}

/// One record batch: Arrow C++'s metadata over arrow-rs's nodes, buffers and body.
#[derive(Debug)]
pub struct EncodedBatch {
    pub metadata: Vec<u8>,
    pub body: Vec<u8>,
    /// `(offset, length)` of each body buffer, in write order.
    pub buffers: Vec<(usize, usize)>,
}

/// R-W9-48 5b: a list node of one or more rows whose values extend past its last offset (a
/// tail), at any depth the writer reaches. Arrow C++ sends a tail's parent bytes in the padding
/// where arrow-rs sends zeros. No public route writes one (R2 refuses collections,
/// `project_refinement.py:297-299`; capture writes unsliced batches), so it fails closed.
fn list_tail(data: &ArrayData) -> bool {
    match data.data_type() {
        DataType::List(_) if !data.is_empty() => {
            let offsets = &data.buffer::<i32>(0)[..=data.len()];
            let (first, last) = (offsets[0] as usize, offsets[data.len()] as usize);
            let values = &data.child_data()[0];
            last != values.len() || list_tail(&values.slice(first, last - first))
        }
        DataType::List(_) => false,
        _ => data.child_data().iter().any(list_tail),
    }
}

/// `WriteRecordBatchMessage` (`MakeRecordBatch`): field nodes, buffers, the record batch.
pub fn batch_message(batch: &RecordBatch) -> Result<EncodedBatch, ArrowError> {
    if batch.columns().iter().any(|c| list_tail(&c.to_data())) {
        return unsupported("a list whose values extend past its last offset");
    }
    let options = IpcWriteOptions::try_new(8, false, MetadataVersion::V5)?;
    let (dictionaries, encoded) = IpcDataGenerator {}.encode(
        batch,
        &mut DictionaryTracker::new(false),
        &options,
        &mut IpcWriteContext::default(),
    )?;
    if !dictionaries.is_empty() {
        return unsupported("dictionary batches");
    }
    let theirs = arrow_ipc::root_as_message(&encoded.ipc_message)
        .map_err(|error| ArrowError::IpcError(error.to_string()))?;
    let Some(header) = theirs.header_as_record_batch() else {
        return unsupported(theirs.header_type());
    };
    if header.compression().is_some() || header.variadicBufferCounts().is_some() {
        return unsupported("compressed or variadic buffers");
    }
    let nodes: Vec<FieldNode> = header
        .nodes()
        .map(|nodes| nodes.iter().copied().collect())
        .unwrap_or_default();
    let buffers: Vec<arrow_ipc::Buffer> = header
        .buffers()
        .map(|buffers| buffers.iter().copied().collect())
        .unwrap_or_default();
    // Each buffer padded to 8 bytes, back to back: WriteIpcPayload's layout.
    let mut at = 0;
    let mut spans = Vec::new();
    for buffer in &buffers {
        let (offset, length) = (buffer.offset() as usize, buffer.length() as usize);
        if offset != at {
            return unsupported("a body gap");
        }
        spans.push((offset, length));
        at += length.next_multiple_of(8);
    }
    if at != encoded.arrow_data.len() || theirs.bodyLength() as usize != at {
        return unsupported("a body length");
    }
    let mut fbb = FlatBufferBuilder::new();
    let nodes = fbb.create_vector(&nodes);
    let fb_buffers = fbb.create_vector(&buffers);
    let args = RecordBatchArgs {
        length: header.length(),
        nodes: Some(nodes),
        buffers: Some(fb_buffers),
        compression: None,
        variadicBufferCounts: None,
    };
    let record = arrow_ipc::RecordBatch::create(&mut fbb, &args).as_union_value();
    let metadata = message(fbb, MessageHeader::RecordBatch, record, at as i64);
    Ok(EncodedBatch {
        metadata,
        body: encoded.arrow_data,
        buffers: spans,
    })
}

/// `WriteMessage`: continuation token, padded length, the flatbuffer, its padding.
fn write_metadata<E>(
    metadata: &[u8],
    sink: &mut impl FnMut(&[u8]) -> Result<(), E>,
) -> Result<(), E> {
    let padded = (metadata.len() + 8).next_multiple_of(8);
    sink(&CONTINUATION)?;
    sink(&((padded - 8) as i32).to_le_bytes())?;
    sink(metadata)?;
    let padding = padded - 8 - metadata.len();
    if padding > 0 {
        sink(&PADDING[..padding])?;
    }
    Ok(())
}

/// The sink's error, or a batch this layout does not cover.
#[derive(Debug)]
pub enum WriteError<E> {
    Sink(E),
    Arrow(ArrowError),
}

/// `ipc::MakeStreamWriter` with `encode_ipc`'s options (V5, 8-byte alignment, no compression):
/// the schema message is written lazily, before the first batch or at close.
#[derive(Debug)]
pub struct StreamWriter {
    schema: Vec<u8>,
    started: bool,
}

impl StreamWriter {
    pub fn try_new(schema: &Schema) -> Result<Self, ArrowError> {
        Ok(Self {
            schema: schema_message(schema)?,
            started: false,
        })
    }

    fn start<E>(&mut self, sink: &mut impl FnMut(&[u8]) -> Result<(), E>) -> Result<(), E> {
        if !self.started {
            self.started = true;
            write_metadata(&self.schema, sink)?;
        }
        Ok(())
    }

    /// `WriteRecordBatch`: start, encode, then `WriteIpcPayload`'s writes.
    pub fn write_batch<E>(
        &mut self,
        batch: &RecordBatch,
        sink: &mut impl FnMut(&[u8]) -> Result<(), E>,
    ) -> Result<(), WriteError<E>> {
        self.start(sink).map_err(WriteError::Sink)?;
        let encoded = batch_message(batch).map_err(WriteError::Arrow)?;
        let mut write = || {
            write_metadata(&encoded.metadata, sink)?;
            for &(offset, length) in &encoded.buffers {
                if length > 0 {
                    sink(&encoded.body[offset..offset + length])?;
                }
                let padding = length.next_multiple_of(8) - length;
                if padding > 0 {
                    sink(&PADDING[..padding])?;
                }
            }
            Ok(())
        };
        write().map_err(WriteError::Sink)
    }

    /// `Close`: start, then the end-of-stream marker in two writes.
    pub fn close<E>(&mut self, sink: &mut impl FnMut(&[u8]) -> Result<(), E>) -> Result<(), E> {
        self.start(sink)?;
        sink(&CONTINUATION)?;
        sink(&[0; 4])
    }
}
