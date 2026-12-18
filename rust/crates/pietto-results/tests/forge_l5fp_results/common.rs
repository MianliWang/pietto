//! This lane's helpers beyond `tests/forge`: an Arrow binding over `build_source`, a watched
//! finite source, the test framing of `_pietto_results_product.ipc_envelope` and encapsulated
//! IPC messages (the `SCHEMA`/`PLAIN`/`COMPRESSED`/`DICTIONARY` stand-ins of
//! `tests/test_results_ipc.py`, as real flatbuffers).
#![allow(dead_code)] // each module uses a part

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use arrow_ipc::{
    BodyCompressionBuilder, BodyCompressionMethod, CompressionType, DictionaryBatchBuilder,
    MessageBuilder, MessageHeader, MetadataVersion, RecordBatchBuilder, SchemaBuilder,
};
use arrow_schema::{ArrowError, SchemaRef};
use pietto_results::_project::project_arrow_result::{ArrowResultBinding, Carrier};
use pietto_results::_project::project_result_ipc::{_MAGIC, Claims};
use pietto_results::_project::project_result_reader::{
    CarrierReader, CheckedFiniteReader, FiniteReaderLimits, Source, open_finite_reader,
};

use pietto_emit::_project::project_scalar_meaning::ScalarMeaningError;
use pietto_observe::_project::project_result_contract_pure_boundary::ContractDocumentError;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value as Json};

use crate::forge::{
    Column, Fixture, Policy, PyRaised, bool_column, build_source, decimal_column, float_column,
    int_column, numbered, table_source, text_column, timestamp_column, uuid_column,
};

impl PyRaised for ScalarMeaningError {
    fn class(&self) -> &str {
        "ScalarMeaningError"
    }
    fn message(&self) -> &str {
        &self.category
    }
}

impl PyRaised for ContractDocumentError {
    fn class(&self) -> &str {
        "ContractDocumentError"
    }
    fn message(&self) -> &str {
        self.category
    }
}

/// `TEMPORAL_NAMES` and `TEMPORAL_LABELS`.
pub const TEMPORAL: [(&str, &str); 9] = [
    ("stamp", "occurred_at"),
    ("optional_stamp", "maybe_time"),
    ("identifier", "key_value"),
    ("optional_identifier", "maybe_key"),
    ("number", "number"),
    ("flag", "flag"),
    ("ratio", "ratio"),
    ("label", "label"),
    ("amount", "amount"),
];

/// The columns of `temporal_source`/`temporal_input`/`temporal_observations` (`mixed`: all
/// nine; fields 1, 3 and 7 nullable).
pub fn temporal_columns(target: &str, mixed: bool) -> Vec<Column> {
    let columns = (0..if mixed { 9 } else { 4 })
        .map(|i| {
            let (name, label) = TEMPORAL[i];
            match i {
                0 | 1 => timestamp_column(target, name, label),
                2 | 3 => uuid_column(target, name, label),
                4 => int_column(target, name, label, 32, (-100, 100)),
                5 => bool_column(target, name, label),
                6 => float_column(target, name, label),
                7 => text_column(target, name, label, 8, 8),
                _ => decimal_column(target, name, label, 39, 4),
            }
        })
        .collect();
    numbered(columns, |i| [1, 3, 7].contains(&i))
}

/// `temporal_fixture(directory, target, mixed=mixed)` (`temporal_premise` + `bind_producer`).
pub fn temporal_fixture(name: &str, target: &str, mixed: bool) -> Fixture {
    let columns = temporal_columns(target, mixed);
    let source = table_source(target, &columns);
    Fixture::new(name, target, &source, columns, true)
}

/// One step of a path into a JSON document.
pub enum At<'a> {
    K(&'a str),
    I(usize),
}

/// The value at `path` (panics where it is absent).
pub fn at<'v>(value: &'v mut Json, path: &[At<'_>]) -> &'v mut Json {
    path.iter().fold(value, |value, step| match (value, step) {
        (Json::Object(items), At::K(name)) => {
            let key = Key::Str(PyStr::from(*name));
            &mut items.iter_mut().find(|(k, _)| *k == key).expect("key").1
        }
        (Json::Array(items), At::I(i)) => &mut items[*i],
        _ => panic!("no such path"),
    })
}

/// `dict.pop(name)` of the object at `path`.
pub fn pop(value: &mut Json, path: &[At<'_>], name: &str) -> Json {
    let Json::Object(items) = at(value, path) else {
        panic!("not an object")
    };
    let key = Key::Str(PyStr::from(name));
    let i = items.iter().position(|(k, _)| *k == key).expect("key");
    items.remove(i).1
}

/// `build_source(target)` and `bind_arrow(producer)` with no requests.
pub fn arrow_binding(name: &str, target: &str) -> (Fixture, Arc<ArrowResultBinding>) {
    let fixture = build_source(name, target);
    let binding = Policy::default()
        .bind(&fixture.producer)
        .expect("arrow binding");
    (fixture, binding)
}

/// How often a `Watched` source was pulled and dropped (closed).
#[derive(Clone, Default)]
pub struct Watch {
    pub pulls: Arc<AtomicUsize>,
    pub drops: Arc<AtomicUsize>,
}
impl Watch {
    pub fn pulls(&self) -> usize {
        self.pulls.load(Ordering::SeqCst)
    }
    pub fn drops(&self) -> usize {
        self.drops.load(Ordering::SeqCst)
    }
}

/// A finite source that counts its pulls and its release.
pub struct Watched {
    schema: SchemaRef,
    batches: std::vec::IntoIter<Carrier>,
    watch: Watch,
}
impl Iterator for Watched {
    type Item = Result<Carrier, ArrowError>;
    fn next(&mut self) -> Option<Self::Item> {
        self.watch.pulls.fetch_add(1, Ordering::SeqCst);
        self.batches.next().map(Ok)
    }
}
impl CarrierReader for Watched {
    fn schema(&self) -> SchemaRef {
        self.schema.clone()
    }
}
impl Drop for Watched {
    fn drop(&mut self) {
        self.watch.drops.fetch_add(1, Ordering::SeqCst);
    }
}

/// A watched source of `schema` yielding `batches`.
pub fn watched(schema: SchemaRef, batches: Vec<Carrier>) -> (Source, Watch) {
    let watch = Watch::default();
    let source = Watched {
        schema,
        batches: batches.into_iter(),
        watch: watch.clone(),
    };
    (Box::new(source), watch)
}

/// `open_finite_reader(binding, <empty source of its schema>, expected_rows=rows)`.
pub fn open_empty(binding: &Arc<ArrowResultBinding>, rows: i64) -> (CheckedFiniteReader, Watch) {
    let (source, watch) = watched(binding.schema.clone(), Vec::new());
    let reader = open_finite_reader(binding, source, Some(rows), &FiniteReaderLimits::default())
        .expect("reader");
    (reader, watch)
}

/// `ipc_envelope(payload, extent, batches, contract_digest)`: the independent test framing.
pub fn envelope(payload: &[u8], extent: u64, batches: u64, contract: [u8; 32]) -> Vec<u8> {
    let claims = Claims {
        magic: *_MAGIC,
        rows: extent,
        batches,
        size: payload.len() as u64,
        contract,
        digest: pyvalue::hashlib::sha256_digest(payload),
    };
    [&claims.pack()[..], payload].concat()
}

/// One stand-in message of the payload walk.
#[derive(Clone, Copy)]
pub enum Msg {
    /// A Schema message.
    Schema,
    /// A RecordBatch message without `compression`.
    Plain,
    /// A RecordBatch message naming a body compression.
    Compressed,
    /// A DictionaryBatch message.
    Dictionary,
    /// A RecordBatch message whose body runs past the end (framing damage).
    CutBody,
    /// A metadata length past the end (framing damage).
    CutMetadata,
}

/// The encapsulated message (continuation token, metadata length, flatbuffer padded to 8, no
/// body) of `kind`.
pub fn message(kind: Msg) -> Vec<u8> {
    if let Msg::CutMetadata = kind {
        return [&[0xFF; 4][..], &1000i32.to_le_bytes(), &[0; 8]].concat();
    }
    fn record_batch<'a>(
        fbb: &mut flatbuffers::FlatBufferBuilder<'a>,
        compressed: bool,
    ) -> flatbuffers::WIPOffset<arrow_ipc::RecordBatch<'a>> {
        let compression = compressed.then(|| {
            let mut body = BodyCompressionBuilder::new(fbb);
            body.add_codec(CompressionType::ZSTD);
            body.add_method(BodyCompressionMethod::BUFFER);
            body.finish()
        });
        let mut batch = RecordBatchBuilder::new(fbb);
        batch.add_length(0);
        if let Some(compression) = compression {
            batch.add_compression(compression);
        }
        batch.finish()
    }
    let mut fbb = flatbuffers::FlatBufferBuilder::new();
    let (header, offset) = match kind {
        Msg::Schema => (
            MessageHeader::Schema,
            SchemaBuilder::new(&mut fbb).finish().as_union_value(),
        ),
        Msg::Dictionary => {
            let data = record_batch(&mut fbb, false);
            let mut dictionary = DictionaryBatchBuilder::new(&mut fbb);
            dictionary.add_id(0);
            dictionary.add_data(data);
            (
                MessageHeader::DictionaryBatch,
                dictionary.finish().as_union_value(),
            )
        }
        _ => (
            MessageHeader::RecordBatch,
            record_batch(&mut fbb, matches!(kind, Msg::Compressed)).as_union_value(),
        ),
    };
    let mut builder = MessageBuilder::new(&mut fbb);
    builder.add_version(MetadataVersion::V5);
    builder.add_header_type(header);
    builder.add_header(offset);
    builder.add_bodyLength(if matches!(kind, Msg::CutBody) {
        1 << 20
    } else {
        0
    });
    let root = builder.finish();
    fbb.finish(root, None);
    let mut metadata = fbb.finished_data().to_vec();
    metadata.resize(metadata.len().next_multiple_of(8), 0);
    [
        &[0xFF; 4][..],
        &(metadata.len() as i32).to_le_bytes(),
        &metadata,
    ]
    .concat()
}

/// The payload of `messages`, in order.
pub fn payload(messages: &[Msg]) -> Vec<u8> {
    messages.iter().flat_map(|kind| message(*kind)).collect()
}

/// `build_neutral(directory, sources)` of a project of several files, written in `files`'
/// order (unique directory per call).
pub fn build_files(
    name: &str,
    files: &[(&str, &str)],
) -> (
    Arc<pietto_ast::ast_nodes::Ast>,
    Arc<pietto_plan::_project::project_sql_plan_verification::ProjectSQLPlanVerification>,
) {
    use pietto_plan::_project::project_sql_plan::build_project_sql_plan;
    use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
    use pietto_plan::_project::project_sql_plan_verification::verify_project_sql_plan;
    use pietto_project_core::_project::project_completed_semantics::{
        ProjectCompletedSemanticResult, build_project_completed_semantic_result,
    };
    use pietto_qbir::_project::project_query_block_ir::build_project_query_block_ir;
    use pietto_qbir::_project::project_query_block_ir_verification::{
        build_project_query_block_ir_analysis_bundle, verify_project_query_block_ir,
    };
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    let call = CALLS.fetch_add(1, Ordering::Relaxed);
    let root = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "forge_l5fp_results_{}_{name}_{call}",
        std::process::id()
    ));
    std::fs::create_dir_all(&root).expect("dir");
    std::fs::write(
        root.join("pietto.toml"),
        "schema_version = 2\n[sources]\ninclude = [\"*.pietto\"]\n",
    )
    .expect("config");
    for (path, text) in files {
        std::fs::write(root.join(path), text).expect("source");
    }
    let mut ast = pietto_ast::ast_nodes::Ast::new();
    let parsed = pietto_project::_project::check::check_project_parse_only(
        &mut ast,
        &pietto_project::py::StrOrPath::Path(root),
        None,
        &std::collections::BTreeSet::new(),
    );
    assert!(parsed.ok(), "{name}: {:?}", parsed.diagnostics);
    let semantic = pietto_project_core::_project::model::build_empty_project_semantic_result(
        &mut ast, &parsed,
    )
    .expect("semantic");
    let ProjectCompletedSemanticResult::ProjectConcreteCompletedSemanticResult(completed) =
        build_project_completed_semantic_result(&mut ast, &semantic).expect("complete project")
    else {
        panic!("{name}: not concrete")
    };
    let ir = build_project_query_block_ir(&completed, &ast).expect("ir");
    let bundle = build_project_query_block_ir_analysis_bundle(
        &verify_project_query_block_ir(&ir, &ast).expect("verified ir"),
    )
    .expect("bundle");
    let owner = (ir.owners.iter())
        .find(|owner| owner.identity.declared_name == "result")
        .expect("result")
        .clone();
    let policy = ProjectSQLLiteralPolicy::PreserveLiterals;
    let plan = build_project_sql_plan(&ast, &completed, &bundle, &owner, policy).expect("plan");
    let checked = verify_project_sql_plan(&ast, &plan, &completed, &bundle, &owner, policy, None)
        .expect("verification");
    assert!(checked.verified(), "{name}: {:?}", checked.issues);
    (Arc::new(ast), checked)
}

/// `descriptor_sources(imported)`.
pub fn descriptor_sources(imported: bool) -> Vec<(&'static str, String)> {
    let types = "type Money = Decimal(12, 2)\ntype Label = Text:\n    ensure self != \"café é\"\n";
    let body = "shape Row:\n    id: Int\n    label: Label | None\n    amount: Money | None\n    second: Money\nsource rows: Row = postgres.table(\"rows\")\ntable result:\n    from rows\n    select:\n        id\n        label\n        amount\n        second\n    order by:\n        id desc\n";
    if imported {
        let body = body.replace("        id desc\n", "        id + 0 desc\n");
        return vec![
            (
                "types.pietto",
                format!("{types}export type Money, type Label\n"),
            ),
            (
                "main.pietto",
                format!("from \"types.pietto\" import type Money, type Label\n{body}"),
            ),
        ];
    }
    vec![("main.pietto", format!("{types}{body}"))]
}
