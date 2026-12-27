//! `prepare_output`, `source_read_columns` and `bind_producer` (plain and general paths) over whole Rust emissions
//! against `tools/results/dump_output_binding.py`: every owner of every PostgreSQL/MySQL corpus
//! project under both literal policies. The committed fixture always runs;
//! `PIETTO_OUTPUT_BINDING=<dump.jsonl>` runs a full dump.
//!
//! Each record carries its project's files; the test rebuilds the emission context and emits each
//! owner (`project_sql_emission_cli`), then compares, per VERIFIED artifact, the general output's
//! columns (or its refusal) and each bind's outcome on the oracle's observations. An emission
//! whose status differs is counted as upstream; a panic (an upstream `todo!()`) as unreached.
//!
//! `arrow_batches_match_the_oracle` runs `tools/results/dump_arrow_batches.py`'s facts the same
//! way (`PIETTO_ARROW_BATCHES=<dump.jsonl>`): `bind_arrow`'s schema against PyArrow's (decoded
//! from its IPC bytes), `build_owned_batch` against PyArrow's batch (decoded from its stream
//! bytes) with its usage, `verify_batch` on both, and the checked usage of a slice, of a batch
//! with schema metadata and of one whose first column is all null.
//!
//! `finite_reader_matches_the_oracle` runs `tools/results/dump_finite_reader.py`'s scenarios
//! (`PIETTO_FINITE_READER=<dump.jsonl>`): the checked finite reader over sources of the batch
//! `build_owned_batch` makes, its pulls, final state, descriptors and completion.
//!
//! `an_average_of_nothing_is_null_beside_a_sum_of_zero` states its facts itself.
//!
//! `interop_matches_the_oracle` runs `tools/results/dump_interop.py`'s facts
//! (`PIETTO_INTEROP=<dump.jsonl>`): managed batches (transfers, requested schemas, close, limits,
//! leases, imports), managed streams (`manage_stream`, `import_stream`, `ingest_reader`: pulls,
//! failures, close, completion) and `open_ipc` on the oracle's `encode_ipc` frames and their
//! damaged, compressed, dictionary-encoded and truncated variants.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::Arc;

use arrow_array::{Float64Array, RecordBatch, RecordBatchIterator, new_null_array};
use arrow_buffer::Buffer;
use arrow_schema::Schema;
use pietto_ast::ast_nodes::Ast;
use pietto_compiled::_project::project_compiled_lowering::emit_compiled;
use pietto_emit::_project::project_scalar_meaning::{TimestampMeaning, UUIDMeaning};
use pietto_emit::_project::project_sql_emission_ast::RowColumn;
use pietto_emit::_project::project_sql_emission_cli::{_emit_owner, _prepare_emission_context};
use pietto_emit::_project::project_sql_emission_inspection::{
    InspectionArtifact, InspectionColumn,
};
use pietto_emit::_project::project_sql_emission_joins::JoinOutput;
use pietto_emit::_project::project_sql_emission_rows::{Dict, Realization};
use pietto_emit::py::{
    BoolOrStr, EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome,
    ProjectSQLPlanVerificationOrCompiledSQLPlanVerification as Verification,
    ResultColumnOrResultGroupColumn as R, SQLColumnOrSQLLiteralColumn as C,
    TimestampMeaningOrUUIDMeaning as Law,
};
use pietto_plan::_project::project_sql_emission_parameters::{Date, Datetime, DecimalValue};
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_project_base::_project::project_compiled_schema::{
    Address, Description, QueryBundle, ScalarValue, SchemaError, Value as Wire, content_pin,
};
use pietto_project_base::_project::recorded_payload::decode;
use pietto_project_core::_project::model::CompiledProjectInput;
use pietto_project_core::ports::{DescriptionCheck, PyValue};
use pietto_results::_project::project_arrow_interop::{
    _cpu_hook, BorrowLease, Identity, ManagedBatch, ManagedStream, Requested, build_managed_batch,
    import_batch, import_stream, manage_batch, manage_stream,
};
use pietto_results::_project::project_arrow_result::{
    _build_owned_batch_with_usage, _checked_batch_counts, _checked_batch_usage, ArrowResultBinding,
    BatchLimits, Carrier, Value as Cell, bind_arrow, build_owned_batch, verify_batch,
};
use pietto_results::_project::project_result_binding::{
    DecimalObservation, Observed, ProducerObservation, ProducerResultBinding, TextObservation,
    bind_producer,
};
use pietto_results::_project::project_result_contract::{
    PiettoResultContract, Raise, build_result_contract,
};
use pietto_results::_project::project_result_ingress::ingest_reader;
use pietto_results::_project::project_result_ipc::{
    _HEADER_SIZE, _contract_digest, Claims, IPCLimits, IPCStream, contract_digest, encode_ipc,
    open_ipc,
};
use pietto_results::_project::project_result_output::{
    Column, OutputColumn, prepare_output, source_read_columns,
};
use pietto_results::_project::project_result_reader::{
    FiniteReaderLimits, Source, open_finite_reader, source,
};
use pyvalue::decimal::PyDecimal;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};
use pyvalue::{PyInt, PyStr};

fn field<'a>(value: &'a Value, name: &str) -> &'a Value {
    let Value::Object(pairs) = value else {
        panic!("not an object: {value:?}")
    };
    pairs
        .iter()
        .find(|(key, _)| matches!(key, Key::Str(s) if s.as_str() == Some(name)))
        .map(|(_, v)| v)
        .unwrap_or_else(|| panic!("no field {name}"))
}

fn has(value: &Value, name: &str) -> bool {
    let Value::Object(pairs) = value else {
        return false;
    };
    pairs
        .iter()
        .any(|(key, _)| matches!(key, Key::Str(s) if s.as_str() == Some(name)))
}

fn text(value: &Value) -> String {
    let Value::Str(s) = value else {
        panic!("not a str: {value:?}")
    };
    s.as_str().expect("UTF-8").to_owned()
}

fn int(value: &Value) -> i64 {
    let Value::Int(i) = value else {
        panic!("not an int: {value:?}")
    };
    i.decimal_unlimited().parse().expect("an i64")
}

fn opt_int(value: &Value) -> Option<i64> {
    match value {
        Value::Null => None,
        v => Some(int(v)),
    }
}

fn items(value: &Value) -> &[Value] {
    let Value::Array(items) = value else {
        panic!("not a list: {value:?}")
    };
    items
}

fn s(text: &str) -> Value {
    Value::Str(PyStr::from(text))
}

fn i(value: i64) -> Value {
    Value::Int(PyInt::from(value))
}

fn object(key: &str, value: Value) -> Value {
    Value::Object(vec![(Key::Str(PyStr::from(key)), value)])
}

fn law(value: &Value) -> Option<Law> {
    let parts = match value {
        Value::Null => return None,
        value => items(value),
    };
    let ints = |v: &Value| items(v).iter().map(int).collect::<Vec<_>>();
    Some(match text(&parts[0]).as_str() {
        "timestamp" => Law::TimestampMeaning(Arc::new(TimestampMeaning {
            calendar: text(&parts[1]),
            resolution: text(&parts[2]),
            timezone: text(&parts[3]),
            lower: ints(&parts[4]),
            upper: ints(&parts[5]),
        })),
        _ => Law::UUIDMeaning(Arc::new(UUIDMeaning {
            byte_order: text(&parts[1]),
            byte_width: int(&parts[2]),
        })),
    })
}

fn observation(value: &Value) -> ProducerObservation {
    let mut o = ProducerObservation::new(
        int(field(value, "ordinal")),
        &text(field(value, "label")),
        &text(field(value, "family")),
        &text(field(value, "storage")),
    );
    o.lower = opt_int(field(value, "lower"));
    o.upper = opt_int(field(value, "upper"));
    o.protocol_nullable = match field(value, "protocol_nullable") {
        Value::Null => None,
        Value::Bool(flag) => Some(*flag),
        v => panic!("protocol_nullable {v:?}"),
    };
    o.domain = text(field(value, "domain"));
    o.carrier = text(field(value, "carrier"));
    o.text = match field(value, "text") {
        Value::Null => None,
        t => {
            let t = items(t);
            Some(TextObservation {
                max_characters: Some(int(&t[0])),
                encoding: text(&t[1]),
                collation: text(&t[2]),
                padding: text(&t[3]),
                storage_length: opt_int(&t[4]),
                labels: None,
            })
        }
    };
    o.decimal = match field(value, "decimal") {
        Value::Null => None,
        d => Some(DecimalObservation {
            precision: int(&items(d)[0]),
            scale: int(&items(d)[1]),
        }),
    };
    o.meaning = law(field(value, "meaning"));
    o.fractional_seconds = opt_int(field(value, "fractional_seconds"));
    o
}

fn observed(value: &Value) -> Observed {
    if has(value, "s") {
        return Observed::Scalar(observation(field(value, "s")));
    }
    let pair = items(field(value, "n"));
    Observed::Nested(
        observation(&pair[0]),
        items(&pair[1]).iter().map(observation).collect(),
    )
}

/// The oracle's `run` encoding of a raise.
fn raised<T>(result: Result<T, Raise>, ok: impl FnOnce(T) -> Value) -> Value {
    match result {
        Ok(value) => object("ok", ok(value)),
        Err(Raise::Result(e)) => object("err", s(&e.category)),
        Err(Raise::Meaning(e)) => object("err", s(&e.category)),
        Err(Raise::Other(e)) => object("raise", s(e.class)),
    }
}

fn type_name(column: &InspectionColumn) -> &'static str {
    use InspectionColumn as I;
    match column {
        I::Select(C::SQLColumn(_)) => "SQLColumn",
        I::Select(C::SQLLiteralColumn(_)) => "SQLLiteralColumn",
        I::Row(row) => match row {
            RowColumn::Carry(_) => "RowCarryColumn",
            RowColumn::Value(_) => "RowValueColumn",
            RowColumn::AggregateKey(_) => "AggregateKeyColumn",
            RowColumn::AggregateProjection(_) => "AggregateProjectionColumn",
            RowColumn::AggregateValue(_) => "AggregateValueColumn",
            RowColumn::Window(_) => "WindowColumn",
            RowColumn::WindowProjection(_) => "WindowProjectionColumn",
            RowColumn::Collect(_) => "CollectColumn",
            RowColumn::ResultGroup(_) => "ResultGroupColumn",
        },
        I::Result(R::ResultColumn(_)) => "ResultColumn",
        I::Result(R::ResultGroupColumn(_)) | I::Join(JoinOutput::Group(_)) => "ResultGroupColumn",
        I::Join(JoinOutput::Column(_)) => "JoinColumn",
        I::Join(JoinOutput::Withheld(_)) => "WithheldPort",
        I::Set(_) => "SetColumn",
        I::Values(_) => "ValuesOutputColumn",
    }
}

fn enc_value(value: &Value) -> Value {
    match value {
        Value::Bool(flag) => Value::Array(vec![s("b"), Value::Bool(*flag)]),
        Value::Int(int) => Value::Array(vec![s("i"), s(&int.decimal_unlimited())]),
        Value::Str(_) => Value::Array(vec![s("s"), value.clone()]),
        Value::Null => Value::Array(vec![s("?"), s("None")]),
        other => panic!("a realization value {other:?}"),
    }
}

fn enc_dict(dict: &Dict) -> Value {
    let mut keys: Vec<&String> = dict.keys().collect();
    keys.sort();
    Value::Array(
        keys.into_iter()
            .map(|k| Value::Array(vec![s(k), enc_value(&dict[k])]))
            .collect(),
    )
}

fn enc_real(realized: Option<&Realization>) -> Value {
    let Some(r) = realized else {
        return Value::Null;
    };
    let nullable = match &r.nullable {
        BoolOrStr::Bool(flag) => Value::Array(vec![s("b"), Value::Bool(*flag)]),
        BoolOrStr::Str(text) => Value::Array(vec![s("s"), s(text)]),
    };
    Value::Array(vec![
        s(&r.tag),
        enc_dict(&r.storage),
        enc_dict(&r.domain),
        nullable,
    ])
}

fn exports(column: &OutputColumn) -> bool {
    column.export.as_ref() == Some(&column.field.port)
}

fn enc_column(column: &Column) -> Value {
    match column {
        Column::Output(c) => object(
            "o",
            Value::Array(vec![
                i(c.ordinal),
                s(&c.label),
                s(type_name(&c.original)),
                enc_real(c.realization.as_deref()),
                Value::Bool(c.source_field.is_none()),
                Value::Bool(exports(c)),
            ]),
        ),
        Column::Nested(c) => object(
            "n",
            Value::Array(vec![
                i(c.ordinal),
                s(&c.label),
                s(&c.carrier),
                Value::Array(c.aliases.iter().map(|a| s(a)).collect()),
                s(type_name(&c.original)),
                Value::Bool(c.export.as_ref() == Some(&c.field.port)),
                Value::Array(
                    c.children
                        .iter()
                        .map(|child| enc_column(&Column::Output(child.clone())))
                        .collect(),
                ),
            ]),
        ),
    }
}

#[derive(Default)]
struct Tally {
    equal: usize,
    divergent: usize,
    upstream: usize,
    unreached: usize,
    failures: Vec<String>,
    /// Divergences recorded in the progress file (not failures): see `arrow_owner`.
    known: usize,
    known_samples: Vec<String>,
    known_by: std::collections::BTreeMap<&'static str, usize>,
}

fn record(tally: &mut Tally, what: String, expected: &Value, actual: &Value) {
    if expected == actual {
        tally.equal += 1;
    } else {
        tally.divergent += 1;
        if tally.failures.len() < 12 {
            tally.failures.push(format!(
                "{what}\n  oracle: {expected:?}\n  rust:   {actual:?}"
            ));
        }
    }
}

fn run_owner(
    tally: &mut Tally,
    name: &str,
    want: &Value,
    artifact: &InspectionArtifact,
    family: &str,
) {
    let _ = family;
    let prepared = prepare_output(artifact, None);
    let output = prepared.as_ref().ok().cloned();
    let actual = raised(prepared, |output| {
        Value::Array(output.columns.iter().map(enc_column).collect())
    });
    record(
        tally,
        format!("{name} output"),
        field(want, "output"),
        &actual,
    );
    if let (Some(output), true) = (&output, has(want, "reads")) {
        let actual = raised(source_read_columns(output), |reads| {
            Value::Array(
                reads
                    .iter()
                    .map(|columns| Value::Array(columns.iter().map(|c| s(c)).collect()))
                    .collect(),
            )
        });
        record(
            tally,
            format!("{name} reads"),
            field(want, "reads"),
            &actual,
        );
    }
    let plain = field(want, "plain");
    let contract = contract_of(artifact);
    match contract {
        Err(error) => {
            let actual = raised::<()>(Err(error), |()| Value::Null);
            record(tally, format!("{name} plain contract"), plain, &actual);
        }
        Ok(contract) => {
            for bind in items(plain) {
                let observations: Vec<Observed> = items(field(bind, "observations"))
                    .iter()
                    .map(observed)
                    .collect();
                let actual = raised(
                    bind_producer(&contract, artifact, &observations, None, None),
                    |_| Value::Null,
                );
                let kind = text(field(bind, "kind"));
                record(
                    tally,
                    format!("{name} plain {kind}"),
                    field(bind, "outcome"),
                    &actual,
                );
            }
        }
    }
    if let (Some(output), true) = (output, has(want, "general")) {
        for bind in items(field(want, "general")) {
            let observations: Vec<Observed> = items(field(bind, "observations"))
                .iter()
                .map(observed)
                .collect();
            let actual = raised(
                bind_producer(
                    &output.contract,
                    artifact,
                    &observations,
                    None,
                    Some(output.clone()),
                ),
                |_| Value::Null,
            );
            let kind = text(field(bind, "kind"));
            record(
                tally,
                format!("{name} general {kind}"),
                field(bind, "outcome"),
                &actual,
            );
        }
    }
}

/// `build_result_contract(artifact.request.verification, scalar_meaning=...)` of either path.
fn contract_of(artifact: &InspectionArtifact) -> Result<Arc<PiettoResultContract>, Raise> {
    match artifact {
        InspectionArtifact::Project(project) => {
            let base = project.base().expect("an exact artifact");
            build_result_contract(
                &base.arena,
                &Verification::ProjectSQLPlanVerification(base.request.verification.clone()),
                base.request.scalar_meaning.as_ref(),
            )
        }
        InspectionArtifact::Compiled(base) => build_result_contract(
            &Ast::default(),
            &Verification::CompiledSQLPlanVerification(base.request.verification.clone()),
            base.request.scalar_meaning.as_ref(),
        ),
    }
}

/// Rebuild every record's project, emit each recorded owner and hand each VERIFIED artifact to
/// `run` (a record without `status` names a VERIFIED owner).
fn each_owner(
    path: &PathBuf,
    scratch: &str,
    tally: &mut Tally,
    mut run: impl FnMut(&mut Tally, &str, &Value, &InspectionArtifact, &str),
) -> usize {
    let data = std::fs::read_to_string(path).expect("dump");
    let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(scratch);
    let _ = std::fs::remove_dir_all(&base);
    let mut artifacts = 0;
    for (number, line) in data.lines().enumerate() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("record");
        let project = text(field(&record, "project"));
        let family = text(field(&record, "family"));
        let policy_name = text(field(&record, "policy"));
        let policy = match policy_name.as_str() {
            "preserve" => ProjectSQLLiteralPolicy::PreserveLiterals,
            _ => ProjectSQLLiteralPolicy::BindSafeLiterals,
        };
        let root = base.join(number.to_string());
        let Value::Object(files) = field(&record, "files") else {
            panic!("files")
        };
        for (name, content) in files {
            let Key::Str(name) = name else { panic!("name") };
            let file = root.join(name.as_str().expect("UTF-8"));
            std::fs::create_dir_all(file.parent().expect("parent")).expect("dir");
            std::fs::write(&file, text(content)).expect("file");
        }
        let owners = field(&record, "owners");
        let Ok(context) = _prepare_emission_context(&root, &"contract.json".into()) else {
            if *owners != Value::Null {
                tally.upstream += 1;
            }
            continue;
        };
        if *owners == Value::Null {
            tally.upstream += 1;
            continue;
        }
        for want in items(owners) {
            let owner = usize::try_from(int(field(want, "owner"))).expect("owner");
            let name = format!("{project} [{policy_name}] owner {owner}");
            let status = if has(want, "status") {
                text(field(want, "status"))
            } else {
                "VERIFIED".to_owned()
            };
            let emitted = catch_unwind(AssertUnwindSafe(|| {
                _emit_owner(&context, &context.owners[owner], &family, policy, false)
            }));
            let Ok(Outcome::EmissionOutcome(outcome)) = emitted else {
                tally.unreached += 1;
                if tally.failures.len() < 12 {
                    tally
                        .failures
                        .push(format!("{name}: emission panicked (upstream)"));
                }
                continue;
            };
            if outcome.status != status {
                tally.upstream += 1;
                continue;
            }
            let Some(artifact) = outcome.artifact.clone() else {
                continue;
            };
            artifacts += 1;
            let artifact = InspectionArtifact::Project(artifact);
            let mut local = Tally::default();
            let ran = catch_unwind(AssertUnwindSafe(|| {
                run(&mut local, &name, want, &artifact, &family);
                local
            }));
            match ran {
                Ok(local) => {
                    tally.equal += local.equal;
                    tally.divergent += local.divergent;
                    tally.known += local.known;
                    for (why, n) in local.known_by {
                        *tally.known_by.entry(why).or_default() += n;
                    }
                    let room = 12usize.saturating_sub(tally.failures.len());
                    tally.failures.extend(local.failures.into_iter().take(room));
                    let room = 6usize.saturating_sub(tally.known_samples.len());
                    tally
                        .known_samples
                        .extend(local.known_samples.into_iter().take(room));
                }
                Err(_) => {
                    tally.unreached += 1;
                    if tally.failures.len() < 12 {
                        tally.failures.push(format!("{name}: panicked"));
                    }
                }
            }
        }
    }
    artifacts
}

fn dump_path(variable: &str, fixture: &str) -> PathBuf {
    std::env::var(variable).map_or_else(
        |_| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures")
                .join(fixture)
        },
        PathBuf::from,
    )
}

#[test]
fn outputs_and_bindings_match_the_oracle() {
    let _floats = pietto_syntax::forge_float_literals::read();
    let path = dump_path("PIETTO_OUTPUT_BINDING", "output_binding.jsonl");
    let mut tally = Tally::default();
    let artifacts = each_owner(&path, "output_binding", &mut tally, run_owner);
    let summary = format!(
        "output_binding: {} equal, {} divergent, {} upstream, {} unreached; {} artifacts",
        tally.equal, tally.divergent, tally.upstream, tally.unreached, artifacts
    );
    eprintln!("{summary}");
    assert!(
        tally.divergent == 0 && tally.unreached == 0,
        "{summary}\n{}",
        tally.failures.join("\n")
    );
    assert!(tally.equal > 0, "{summary}");
}

/// The oracle's loader verified each payload; the description check is not under test here.
struct Accepted;
impl DescriptionCheck for Accepted {
    fn verify_description(&self, _: &Description) -> Result<(), SchemaError> {
        Ok(())
    }
}

/// `root.records[record.get("literal")].get("value").value` of each slot record (the values
/// `prepare_compiled_template` passes to `emit_compiled`).
fn slot_values(description: &Description) -> Vec<PyValue> {
    let records: std::collections::HashMap<&Address, _> =
        description.records().map(|r| (&r.address, r)).collect();
    (description.records())
        .filter(|r| r.address.kind == "slot")
        .map(|r| {
            let literal = records[r
                .get("literal")
                .expect("literal")
                .address()
                .expect("address")];
            match literal.get("value").expect("value") {
                Wire::Scalar(s) => match &s.value {
                    ScalarValue::Bool(b) => PyValue::Bool(*b),
                    ScalarValue::Int(i) => PyValue::Int(PyInt::from(*i)),
                    ScalarValue::Float(f) => PyValue::Float(*f),
                    ScalarValue::Decimal(_) => unreachable!("no slot holds a Decimal"),
                    ScalarValue::Str(s) => PyValue::Str(PyStr::from(s.as_str())),
                },
                other => panic!("slot literal value {other:?}"),
            }
        })
        .collect()
}

/// `tools/results/dump_compiled_output.py`'s facts: each compiled payload loaded and emitted as
/// `prepare_compiled_template` does, then `run_owner`'s output and binding facts and the
/// compiled `contract_digest`. The fixture is pietto-compiled's lowering and nested payloads;
/// `PIETTO_COMPILED_OUTPUT=<dump.jsonl>` runs another dump.
#[test]
fn compiled_outputs_match_the_oracle() {
    let path = dump_path("PIETTO_COMPILED_OUTPUT", "compiled_output.jsonl");
    let data = std::fs::read_to_string(&path).expect("compiled output dump");
    let mut tally = Tally::default();
    let mut artifacts = 0;
    for (number, line) in data.lines().enumerate() {
        let line = loads(&PyStr::from(line), &mut Hooks::default()).expect("record");
        if has(&line, "skip") || text(field(&line, "outcome")) != "ok" {
            continue;
        }
        let raw = crate::recorded_orders::placed(&text(field(&line, "payload")));
        let (description, producer) = decode(raw.as_bytes()).expect("an oracle payload decodes");
        let values = slot_values(&description);
        let root =
            CompiledProjectInput::new(Arc::new(description), Arc::new(Accepted)).expect("root");
        // The oracle's contract digests name the recorded payload.
        let pin = content_pin(raw.as_bytes());
        root.bundle.get_or_init(|| {
            Arc::new(QueryBundle {
                payload: raw.into_bytes(),
                pin,
                producer,
                compatibility: String::new(),
            })
        });
        let name = format!("payload {number}");
        let run = catch_unwind(AssertUnwindSafe(|| {
            let (artifact, _) =
                emit_compiled(&root, &values, None, &pietto_compiled::ports::NoExec)
                    .expect("the oracle emitted it");
            let artifact = InspectionArtifact::Compiled(artifact);
            let facts = field(&line, "facts");
            let mut local = Tally::default();
            run_owner(
                &mut local,
                &name,
                facts,
                &artifact,
                &text(field(&line, "family")),
            );
            let digest = contract_of(&artifact)
                .and_then(|contract| contract_digest(&Ast::default(), &contract));
            let actual = raised(digest, |digest| {
                s(&digest
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect::<String>())
            });
            record(
                &mut local,
                format!("{name} digest"),
                field(facts, "digest"),
                &actual,
            );
            local
        }));
        artifacts += 1;
        match run {
            Ok(local) => {
                tally.equal += local.equal;
                tally.divergent += local.divergent;
                let room = 12usize.saturating_sub(tally.failures.len());
                tally.failures.extend(local.failures.into_iter().take(room));
            }
            Err(_) => {
                tally.unreached += 1;
                if tally.failures.len() < 12 {
                    tally.failures.push(format!("{name}: panicked"));
                }
            }
        }
    }
    let summary = format!(
        "compiled_output: {} equal, {} divergent, {} unreached; {} artifacts",
        tally.equal, tally.divergent, tally.unreached, artifacts
    );
    eprintln!("{summary}");
    assert!(
        tally.divergent == 0 && tally.unreached == 0,
        "{summary}\n{}",
        tally.failures.join("\n")
    );
    assert!(tally.equal > 0, "{summary}");
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|k| u8::from_str_radix(&text[k..k + 2], 16).expect("hex"))
        .collect()
}

fn date(text: &str) -> Date {
    let part = |k: usize, n: usize| text[k..k + n].parse::<u32>().expect("digits");
    Date::new(part(0, 4) as i32, part(5, 2), part(8, 2)).expect("date")
}

/// One value of `dump_arrow_batches.py`'s typed encoding.
fn cell(value: &Value) -> Cell {
    let Value::Array(pair) = value else {
        return Cell::None;
    };
    let body = &pair[1];
    match text(&pair[0]).as_str() {
        "i" => Cell::Int(PyInt::from(int(body))),
        "b" => Cell::Bool(*body == Value::Bool(true)),
        "s" => Cell::Str(PyStr::from(text(body))),
        "d" => Cell::Date(date(&text(body))),
        "t" => {
            let t = text(body);
            let part = |k: usize| t[k..k + 2].parse::<u32>().expect("digits");
            let micro = t.get(20..).map_or(0, |f| f.parse().expect("micro"));
            let value = Datetime {
                date: date(&t),
                hour: part(11),
                minute: part(14),
                second: part(17),
                microsecond: micro,
                utcoffset: None,
            };
            Cell::Datetime { value, fold: 0 }
        }
        "u" => Cell::Uuid(u128::from_str_radix(&text(body), 16).expect("uuid")),
        "y" => Cell::Bytes(unhex(&text(body))),
        "m" => Cell::Decimal(DecimalValue::Finite(
            PyDecimal::from_literal(&text(body)).expect("decimal"),
        )),
        "f" => Cell::Float(pyvalue::float::fromhex(&PyStr::from(text(body))).expect("float")),
        "c" => Cell::Tuple(
            items(body)
                .iter()
                .map(|sequence| Cell::List(items(sequence).iter().map(cell).collect()))
                .collect(),
        ),
        tag => panic!("tag {tag}"),
    }
}

fn check(tally: &mut Tally, what: String, equal: bool, detail: impl FnOnce() -> String) {
    if equal {
        tally.equal += 1;
    } else {
        tally.divergent += 1;
        if tally.failures.len() < 12 {
            tally.failures.push(format!("{what}\n  {}", detail()));
        }
    }
}

fn usage(result: Result<(i64, i64), Raise>) -> Value {
    raised(result, |(charge, bytes)| {
        Value::Array(vec![i(charge), i(bytes)])
    })
}

/// A checked usage that differs from the oracle only where the progress file records an
/// arrow-rs divergence (`why`): the same refusal, or the same charge with other retained bytes.
fn usage_known(
    tally: &mut Tally,
    what: String,
    expected: &Value,
    actual: &Value,
    why: &'static str,
) {
    let charge = |v: &Value| has(v, "ok").then(|| items(field(v, "ok"))[0].clone());
    if expected == actual {
        tally.equal += 1;
    } else if charge(expected).is_some() && charge(expected) == charge(actual) {
        tally.known += 1;
        *tally.known_by.entry(why).or_default() += 1;
        if tally.known_samples.len() < 6 {
            tally.known_samples.push(format!(
                "{what} ({why}): oracle {expected:?} rust {actual:?}"
            ));
        }
    } else {
        record(tally, what, expected, actual);
    }
}

fn arrow_owner(
    tally: &mut Tally,
    name: &str,
    want: &Value,
    artifact: &InspectionArtifact,
    _: &str,
) {
    let output = prepare_output(artifact, None).expect("the oracle prepared this output");
    let observations: Vec<Observed> = items(field(want, "observations"))
        .iter()
        .map(observed)
        .collect();
    let producer = bind_producer(
        &output.contract,
        artifact,
        &observations,
        None,
        Some(output.clone()),
    )
    .expect("the oracle bound this producer");
    let (actual, binding) = match bind_arrow(&producer, None, None, None, None, None) {
        Ok(binding) => (object("ok", Value::Null), Some(binding)),
        Err(error) => (raised::<()>(Err(error), |()| Value::Null), None),
    };
    record(
        tally,
        format!("{name} bind_arrow"),
        field(want, "bind"),
        &actual,
    );
    let Some(binding) = binding else { return };
    let schema =
        arrow_ipc::convert::try_schema_from_ipc_buffer(&unhex(&text(field(want, "schema"))))
            .expect("PyArrow's schema");
    check(
        tally,
        format!("{name} schema"),
        *binding.schema == schema,
        || format!("oracle {schema:?}\n  rust   {:?}", binding.schema),
    );
    let rows = Cell::List(
        items(field(want, "rows"))
            .iter()
            .map(|row| Cell::Tuple(items(row).iter().map(cell).collect()))
            .collect(),
    );
    let limits = BatchLimits::default();
    let built = _build_owned_batch_with_usage(&binding, &rows, &limits);
    let expected = field(want, "batch");
    let Ok((batch, used)) = built else {
        let actual = raised(built, |_| Value::Null);
        record(
            tally,
            format!("{name} build_owned_batch"),
            expected,
            &actual,
        );
        return;
    };
    let bytes = unhex(&text(field(expected, "ok")));
    let reader = arrow_ipc::reader::StreamReader::try_new(std::io::Cursor::new(bytes), None)
        .expect("PyArrow's stream");
    let theirs: RecordBatch = reader
        .into_iter()
        .next()
        .expect("one batch")
        .expect("batch");
    check(
        tally,
        format!("{name} build_owned_batch"),
        batch == theirs,
        || format!("oracle {theirs:?}\n  rust   {batch:?}"),
    );
    let used = Value::Array(vec![i(used.0), i(used.1)]);
    record(tally, format!("{name} usage"), field(want, "usage"), &used);
    let verified = raised(verify_batch(&batch, &binding, &producer, &limits), |()| {
        Value::Null
    });
    record(
        tally,
        format!("{name} verify_batch"),
        field(want, "verify"),
        &verified,
    );
    let verified = raised(verify_batch(&theirs, &binding, &producer, &limits), |()| {
        Value::Null
    });
    record(
        tally,
        format!("{name} verify_batch (PyArrow's)"),
        field(want, "verify"),
        &verified,
    );
    // `encode_ipc` over a reader of the batch: the frame, Arrow C++'s stream bytes inside.
    let source: Source = source(RecordBatchIterator::new(
        vec![Ok(batch.clone())],
        binding.schema.clone(),
    ));
    let frame = encode_ipc(
        &binding,
        source,
        Some(batch.num_rows() as i64),
        &FiniteReaderLimits::default(),
        &IPCLimits::default(),
    );
    let frame = raised(frame, |frame| s(&hex(&frame)));
    record(
        tally,
        format!("{name} encode_ipc"),
        field(want, "ipc"),
        &frame,
    );
    // The slice keeps its parent's buffers in its window, as PyArrow's does (R-W9-48 2b).
    let sliced = usage(_checked_batch_usage(
        &Carrier::from(&batch).slice(1, batch.num_rows() - 1),
        &binding,
        &producer,
        &limits,
    ));
    record(
        tally,
        format!("{name} slice usage"),
        field(want, "slice_usage"),
        &sliced,
    );
    let schema = Schema::new_with_metadata(
        batch.schema().fields().clone(),
        std::collections::HashMap::from([("k".to_owned(), "v".to_owned())]),
    );
    let meta = RecordBatch::try_new(Arc::new(schema), batch.columns().to_vec()).expect("batch");
    let meta = usage(_checked_batch_usage(
        &Carrier::from(&meta),
        &binding,
        &producer,
        &limits,
    ));
    record(
        tally,
        format!("{name} schema metadata"),
        field(want, "verify_meta"),
        &meta,
    );
    let mut columns = batch.columns().to_vec();
    columns[0] = new_null_array(columns[0].data_type(), batch.num_rows());
    let expected = field(want, "verify_nulls");
    match RecordBatch::try_new(batch.schema(), columns) {
        Ok(nulls) => {
            let actual = usage(_checked_batch_usage(
                &Carrier::from(&nulls),
                &binding,
                &producer,
                &limits,
            ));
            usage_known(
                tally,
                format!("{name} null column"),
                expected,
                &actual,
                "pa.nulls buffers",
            );
        }
        // arrow-rs refuses a non-nullable column with nulls before any Pietto check.
        Err(_) if *expected == object("err", s("NULL")) => {
            tally.known += 1;
            *tally
                .known_by
                .entry("non-nullable null column refused by RecordBatch::try_new")
                .or_default() += 1;
        }
        Err(error) => record(
            tally,
            format!("{name} null column"),
            expected,
            &object("raise", s(&error.to_string())),
        ),
    }
}

#[test]
fn arrow_batches_match_the_oracle() {
    let _floats = pietto_syntax::forge_float_literals::read();
    let path = dump_path("PIETTO_ARROW_BATCHES", "arrow_batches.jsonl");
    let mut tally = Tally::default();
    let artifacts = each_owner(&path, "arrow_batches", &mut tally, arrow_owner);
    let summary = format!(
        "arrow_batches: {} equal, {} divergent, {} known (progress file), {} upstream, {} unreached; {} artifacts",
        tally.equal, tally.divergent, tally.known, tally.upstream, tally.unreached, artifacts
    );
    eprintln!(
        "{summary}\nknown: {:?}\n{}",
        tally.known_by,
        tally.known_samples.join("\n")
    );
    assert!(
        tally.divergent == 0 && tally.unreached == 0,
        "{summary}\n{}",
        tally.failures.join("\n")
    );
    assert!(tally.equal > 0, "{summary}");
}

/// `dump_encode_ipc.py`'s source of one scenario: the rows in one batch (`all`), one batch per
/// row with an empty batch second (`each`), one empty batch (`empty`) or none.
fn encode_source(binding: &Arc<ArrowResultBinding>, rows: &[Cell], groups: &str) -> Source {
    let build = |rows: Vec<Cell>| {
        build_owned_batch(binding, &Cell::List(rows), &BatchLimits::default())
            .expect("the oracle built this batch")
    };
    let batches = match groups {
        "all" => vec![build(rows.to_vec())],
        "each" => {
            let mut batches: Vec<_> = rows.iter().map(|row| build(vec![row.clone()])).collect();
            batches.insert(1.min(batches.len()), build(Vec::new()));
            batches
        }
        "empty" => vec![build(Vec::new())],
        _ => Vec::new(),
    };
    source(RecordBatchIterator::new(
        batches.into_iter().map(Ok),
        binding.schema.clone(),
    ))
}

/// `encode_ipc` of one scenario, as `run` records it.
fn encode_outcome(
    binding: &Arc<ArrowResultBinding>,
    rows: &[Cell],
    groups: &str,
    delta: i64,
    limits: FiniteReaderLimits,
    max_bytes: Option<i64>,
) -> Value {
    let declared = if matches!(groups, "none" | "empty") {
        0
    } else {
        rows.len() as i64
    };
    let ipc = max_bytes.map_or_else(IPCLimits::default, |max_bytes| IPCLimits { max_bytes });
    let frame = encode_ipc(
        binding,
        encode_source(binding, rows, groups),
        Some(declared + delta),
        &limits,
        &ipc,
    );
    raised(frame, |frame| s(&hex(&frame)))
}

/// `run`'s record of an outcome as the sweep keys it: `"ok"` or `json.dumps(outcome,
/// sort_keys=True)`.
fn sweep_key(outcome: &Value) -> String {
    let Value::Object(entries) = outcome else {
        panic!("an outcome: {outcome:?}")
    };
    match &entries[0] {
        (Key::Str(k), _) if k.as_str() == Some("ok") => "ok".to_owned(),
        (Key::Str(k), Value::Str(v)) => format!(
            "{{\"{}\": \"{}\"}}",
            k.as_str().expect("ASCII"),
            v.as_str().expect("ASCII")
        ),
        other => panic!("an outcome: {other:?}"),
    }
}

/// `dump_encode_ipc.py`'s sweep (`IPCLimits.max_bytes` from 0 to the frame's size + 8, as runs
/// of `[key, count]`): each run's first and last value and every 16th (every value with
/// `PIETTO_ENCODE_FULL_SWEEP` set; a call takes about 0.3 s in a debug build).
fn encode_sweep(
    tally: &mut Tally,
    what: &str,
    binding: &Arc<ArrowResultBinding>,
    rows: &[Cell],
    groups: &str,
    runs: &Value,
) {
    let full = std::env::var_os("PIETTO_ENCODE_FULL_SWEEP").is_some();
    let mut at = 0;
    for run in items(runs) {
        let (key, count) = (text(&items(run)[0]), int(&items(run)[1]));
        for max_bytes in at..at + count {
            if !(full || max_bytes == at || max_bytes == at + count - 1 || max_bytes % 16 == 0) {
                continue;
            }
            let limits = FiniteReaderLimits::default();
            let actual = encode_outcome(binding, rows, groups, 0, limits, Some(max_bytes));
            record(
                tally,
                format!("{what} max_bytes={max_bytes}"),
                &s(&key),
                &s(&sweep_key(&actual)),
            );
        }
        at += count;
    }
}

fn encode_owner(
    tally: &mut Tally,
    name: &str,
    want: &Value,
    artifact: &InspectionArtifact,
    _: &str,
) {
    let output = prepare_output(artifact, None).expect("the oracle prepared this output");
    let observations: Vec<Observed> = items(field(want, "observations"))
        .iter()
        .map(observed)
        .collect();
    let producer = bind_producer(
        &output.contract,
        artifact,
        &observations,
        None,
        Some(output.clone()),
    )
    .expect("the oracle bound this producer");
    let binding =
        bind_arrow(&producer, None, None, None, None, None).expect("the oracle bound Arrow");
    let rows: Vec<Cell> = items(field(want, "rows"))
        .iter()
        .map(|row| Cell::Tuple(items(row).iter().map(cell).collect()))
        .collect();
    let reader = |change: fn(&mut FiniteReaderLimits)| {
        let mut limits = FiniteReaderLimits::default();
        change(&mut limits);
        limits
    };
    let plain = FiniteReaderLimits::default;
    let scenarios: [(&str, &str, i64, FiniteReaderLimits, Option<i64>); 12] = [
        ("whole", "all", 0, plain(), None),
        ("split", "each", 0, plain(), None),
        ("zero", "none", 0, plain(), None),
        ("empty_batch", "empty", 0, plain(), None),
        ("short", "each", 1, plain(), None),
        ("long", "each", -1, plain(), None),
        (
            "max_batches",
            "each",
            0,
            reader(|l| l.max_batches = 1),
            None,
        ),
        ("max_rows", "all", 0, reader(|l| l.max_total_rows = 1), None),
        ("batch_rows", "all", 0, reader(|l| l.batch.rows = 1), None),
        ("ipc_negative", "all", 0, plain(), Some(-1)),
        ("ipc_over", "all", 0, plain(), Some(96 * 1024 * 1024 + 1)),
        ("ipc_zero", "all", 0, plain(), Some(0)),
    ];
    let expected = field(want, "scenarios");
    for (scenario, groups, delta, limits, max_bytes) in scenarios {
        let actual = encode_outcome(&binding, &rows, groups, delta, limits, max_bytes);
        record(
            tally,
            format!("{name} {scenario}"),
            field(expected, scenario),
            &actual,
        );
    }
    for (scenario, groups) in [("split", "each"), ("zero", "none")] {
        let key = format!("sweep_{scenario}");
        if !has(want, &key) {
            continue;
        }
        let what = format!("{name} {key}");
        encode_sweep(tally, &what, &binding, &rows, groups, field(want, &key));
    }
}

#[test]
fn encode_ipc_matches_the_oracle() {
    let path = dump_path("PIETTO_ENCODE_IPC", "encode_ipc.jsonl");
    let mut tally = Tally::default();
    let artifacts = each_owner(&path, "encode_ipc", &mut tally, encode_owner);
    let summary = format!(
        "encode_ipc: {} equal, {} divergent, {} upstream, {} unreached; {} artifacts",
        tally.equal, tally.divergent, tally.upstream, tally.unreached, artifacts
    );
    eprintln!("{summary}");
    assert!(
        tally.divergent == 0 && tally.unreached == 0,
        "{summary}\n{}",
        tally.failures.join("\n")
    );
    assert!(tally.equal > 0, "{summary}");
}

fn reader_owner(
    tally: &mut Tally,
    name: &str,
    want: &Value,
    artifact: &InspectionArtifact,
    _: &str,
) {
    let output = prepare_output(artifact, None).expect("the oracle prepared this output");
    let observations: Vec<Observed> = items(field(want, "observations"))
        .iter()
        .map(observed)
        .collect();
    let producer = bind_producer(
        &output.contract,
        artifact,
        &observations,
        None,
        Some(output.clone()),
    )
    .expect("the oracle bound this producer");
    let binding = bind_arrow(&producer, None, None, None, None, None).expect("bound");
    let rows = Cell::List(
        items(field(want, "rows"))
            .iter()
            .map(|row| Cell::Tuple(items(row).iter().map(cell).collect()))
            .collect(),
    );
    let batch = build_owned_batch(&binding, &rows, &BatchLimits::default()).expect("built");
    for scenario in items(field(want, "scenarios")) {
        let what = format!("{name} {}", text(field(scenario, "name")));
        let mut schema = binding.schema.clone();
        if *field(scenario, "meta") == Value::Bool(true) {
            let fields = schema.fields().clone();
            schema = Arc::new(Schema::new_with_metadata(
                fields,
                std::collections::HashMap::from([("k".to_owned(), "v".to_owned())]),
            ));
        }
        let copies = usize::try_from(int(field(scenario, "copies"))).expect("copies");
        let batches: Vec<_> = (0..copies)
            .map(|_| batch.clone().with_schema(schema.clone()).expect("schema"))
            .map(Ok)
            .collect();
        let source = source(RecordBatchIterator::new(batches, schema.clone()));
        let limits = FiniteReaderLimits {
            max_batches: int(field(scenario, "max_batches")),
            max_total_bytes: int(field(scenario, "max_total_bytes")),
            ..FiniteReaderLimits::default()
        };
        let opened = open_finite_reader(
            &binding,
            source,
            Some(int(field(scenario, "expected"))),
            &limits,
        );
        let mut reader = match opened {
            Err(error) => {
                record(
                    tally,
                    what,
                    field(scenario, "open"),
                    &raised::<()>(Err(error), |()| Value::Null),
                );
                continue;
            }
            Ok(reader) => reader,
        };
        record(
            tally,
            format!("{what} open"),
            field(scenario, "open"),
            &s("ok"),
        );
        if *field(scenario, "claim") == Value::Bool(true) {
            reader._claim().expect("claim");
        }
        let close_after = opt_int(field(scenario, "close_after"));
        let mut events = Vec::new();
        for pull in 0..int(field(scenario, "pulls")) {
            if close_after == Some(pull) {
                reader.close().expect("close");
            }
            events.push(match reader.read_next_batch() {
                Ok(Some(_)) => s("batch"),
                Ok(None) => s("stop"),
                Err(error) => raised::<()>(Err(error), |()| Value::Null),
            });
        }
        record(
            tally,
            format!("{what} events"),
            field(scenario, "events"),
            &Value::Array(events),
        );
        record(
            tally,
            format!("{what} state"),
            field(scenario, "state"),
            &s(reader.state()),
        );
        let descriptors = reader
            ._observations
            .iter()
            .map(|d| {
                Value::Array(
                    [
                        d.ordinal,
                        d.row_start,
                        d.rows,
                        d.logical_bytes,
                        d.retained_bytes,
                        d.child_rows,
                    ]
                    .into_iter()
                    .map(i)
                    .collect(),
                )
            })
            .collect();
        record(
            tally,
            format!("{what} descriptors"),
            field(scenario, "descriptors"),
            &Value::Array(descriptors),
        );
        let completion = reader._completion.as_ref().map_or(Value::Null, |c| {
            Value::Array(
                [c.rows, c.batches, c.charge, c.pulls]
                    .into_iter()
                    .map(i)
                    .collect(),
            )
        });
        record(
            tally,
            format!("{what} completion"),
            field(scenario, "completion"),
            &completion,
        );
    }
}

#[test]
fn finite_reader_matches_the_oracle() {
    let _floats = pietto_syntax::forge_float_literals::read();
    let path = dump_path("PIETTO_FINITE_READER", "finite_reader.jsonl");
    let mut tally = Tally::default();
    let artifacts = each_owner(&path, "finite_reader", &mut tally, reader_owner);
    let summary = format!(
        "finite_reader: {} equal, {} divergent, {} upstream, {} unreached; {} artifacts",
        tally.equal, tally.divergent, tally.upstream, tally.unreached, artifacts
    );
    eprintln!("{summary}");
    assert!(
        tally.divergent == 0 && tally.unreached == 0,
        "{summary}\n{}",
        tally.failures.join("\n")
    );
    assert!(tally.equal > 0, "{summary}");
}

const AVERAGE_BESIDE_SUM: &str = r#"shape Row:
    id: Int
    f0: Float | None
    f1: Text

source t: Row = postgres.table("app.t")

query q:
    from t
    where id > -2000
    group by:
        f1
        id
    select:
        f1
        id
        a0 = avg(f0)
        a1 = sum(f0)
    order by:
        f1 desc
        id
"#;
const AVERAGE_BESIDE_SUM_CONTRACT: &str = r#"{"environment": [
  {"key": "operator_environment", "scope": "statement", "value": "builtin_only"},
  {"key": "client_encoding", "scope": "statement", "value": "UTF8"},
  {"key": "identifier_case", "scope": "statement", "value": "quoted_exact"},
  {"key": "parameter_protocol", "scope": "statement", "value": "postgres_extended"}],
 "format": "pietto.emission-contract.v1",
 "sources": [{"fields": [
   {"column": "id", "name": "id", "ordinal": 0, "representation": {"nullable": false,
    "domain": {"kind": "int_range", "max": "1000", "min": "-1000"}, "storage": {"kind": "pg_int8"}}},
   {"column": "f0", "name": "f0", "ordinal": 1, "representation": {"nullable": true,
    "domain": {"format": "binary64", "kind": "finite_float"}, "storage": {"kind": "pg_float8"}}},
   {"column": "f1", "name": "f1", "ordinal": 2, "representation": {"nullable": false,
    "domain": {"collation": "C", "encoding": "UTF8", "kind": "text", "max_characters": 16,
     "padding": "NO PAD"}, "storage": {"kind": "pg_text"}}}],
  "premises": [{"key": "row_domain_matches", "scope": "source", "value": true},
   {"key": "read_only_object", "scope": "source", "value": true}],
  "relation": {"name": "t", "namespace": "app"}, "scan": "relation_rows",
  "selector": {"kind": "source", "module": "main.pietto", "name": "t"}}],
 "target": {"family": "postgres", "release": "18.6"}}"#;

/// `avg(f0)` beside `sum(f0)`, where one group has no value of `f0`: None beside 0.0, under both
/// literal policies, through the binding, the batch, the reader and the frame. A None for the sum
/// is no value of its column.
#[test]
fn an_average_of_nothing_is_null_beside_a_sum_of_zero() {
    let _floats = pietto_syntax::forge_float_literals::read();
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("average_beside_sum");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("dir");
    for (name, content) in [
        (
            "pietto.toml",
            "schema_version = 2\n\n[sources]\ninclude = [\"*.pietto\"]\n",
        ),
        ("main.pietto", AVERAGE_BESIDE_SUM),
        ("contract.json", AVERAGE_BESIDE_SUM_CONTRACT),
    ] {
        std::fs::write(root.join(name), content).expect("file");
    }
    let context = _prepare_emission_context(&root, &"contract.json".into())
        .ok()
        .expect("context");
    let of = |ordinal: i64, label: &str, storage: &str, domain: &str, carrier: &str| {
        let mut seen = ProducerObservation::new(ordinal, label, "postgres", storage);
        seen.domain = domain.to_owned();
        seen.carrier = carrier.to_owned();
        seen
    };
    let mut name = of(0, "f1", "pg_text", "text", "str");
    name.text = Some(TextObservation {
        max_characters: Some(16),
        encoding: "UTF8".to_owned(),
        collation: "C".to_owned(),
        padding: "NO PAD".to_owned(),
        storage_length: None,
        labels: None,
    });
    let mut id = of(1, "id", "pg_int8", "int_range", "int");
    (id.lower, id.upper) = (Some(-1000), Some(1000));
    let seen = [
        name,
        id,
        of(2, "a0", "pg_float8", "finite_float", "float"),
        of(3, "a1", "pg_float8", "finite_float", "float"),
    ]
    .map(Observed::Scalar);
    let rows = |sum_of_nothing: Cell| {
        let row = |name: &str, id: i64, mean: Cell, sum: Cell| {
            let id = Cell::Int(PyInt::from(id));
            Cell::Tuple(vec![Cell::Str(PyStr::from(name)), id, mean, sum])
        };
        Cell::List(vec![
            row("aézaéza", 1000, Cell::Float(-1.5), Cell::Float(-1.5)),
            row("", -1000, Cell::Float(0.0), Cell::Float(0.0)),
            row("", -999, Cell::None, sum_of_nothing),
        ])
    };
    for policy in [
        ProjectSQLLiteralPolicy::PreserveLiterals,
        ProjectSQLLiteralPolicy::BindSafeLiterals,
    ] {
        let emitted = _emit_owner(&context, &context.owners[0], "postgres", policy, false);
        let Outcome::EmissionOutcome(outcome) = emitted else {
            panic!("no emission");
        };
        let artifact = InspectionArtifact::Project(outcome.artifact.clone().expect("VERIFIED"));
        let output = prepare_output(&artifact, None).expect("output");
        let producer = bind_producer(
            &output.contract,
            &artifact,
            &seen,
            None,
            Some(output.clone()),
        )
        .expect("producer");
        let binding = bind_arrow(&producer, None, None, None, None, None).expect("binding");
        let fields = binding.schema.fields().iter();
        let fields: Vec<_> = fields
            .map(|f| (f.name().as_str(), f.is_nullable()))
            .collect();
        assert_eq!(
            fields,
            [("f1", false), ("id", false), ("a0", true), ("a1", false)]
        );

        let limits = BatchLimits::default();
        let refused = build_owned_batch(&binding, &rows(Cell::None), &limits);
        let refused = raised(refused, |_| Value::Null);
        assert_eq!(refused, object("err", s("NULL")));
        let batch = build_owned_batch(&binding, &rows(Cell::Float(0.0)), &limits).expect("batch");
        let floats = |at: usize| -> Vec<Option<f64>> {
            let column = batch.column(at).as_any().downcast_ref::<Float64Array>();
            column.expect("floats").iter().collect()
        };
        assert_eq!(floats(2), [Some(-1.5), Some(0.0), None]);
        assert_eq!(floats(3), [Some(-1.5), Some(0.0), Some(0.0)]);
        // The text has 4 offsets of 4 bytes and 9 bytes, each other column 3 values of 8, and the
        // average alone a byte of validity. The charge counts such a byte for every column.
        let held = _checked_batch_usage(&Carrier::from(&batch), &binding, &producer, &limits);
        assert_eq!(held.ok(), Some((16 + 9 + 3 * 24 + 4, 16 + 9 + 3 * 24 + 1)));

        let twice = || {
            let batches = vec![Ok(batch.clone()), Ok(batch.clone())];
            source(RecordBatchIterator::new(batches, binding.schema.clone()))
        };
        let whole = FiniteReaderLimits::default();
        let mut pulled = open_finite_reader(&binding, twice(), Some(6), &whole).expect("open");
        for expected in [Some(&batch), Some(&batch), None] {
            assert_eq!(pulled.read_next_batch().expect("pull").as_ref(), expected);
        }
        let done = pulled.completion().expect("completion").expect("complete");
        assert_eq!(
            (done.rows, done.batches, done.charge, done.pulls),
            (6, 2, 202, 3)
        );
        let mut claimed = open_finite_reader(&binding, twice(), Some(6), &whole).expect("open");
        claimed._claim().expect("claim");
        let refused = raised(claimed.read_next_batch(), |_| Value::Null);
        assert_eq!(refused, object("err", s("READER_CLAIMED")));

        let ipc = IPCLimits::default();
        let frame = encode_ipc(&binding, twice(), Some(6), &whole, &ipc).expect("frame");
        let stream = std::io::Cursor::new(frame[_HEADER_SIZE..].to_vec());
        let read = arrow_ipc::reader::StreamReader::try_new(stream, None).expect("stream");
        let read: Vec<_> = read.map(|part| part.expect("part")).collect();
        assert_eq!(read, [batch.clone(), batch.clone()]);
        let opened = open_ipc(&binding, Buffer::from_vec(frame), 6, &whole, &ipc);
        assert!(opened.is_ok());
    }
}

/// An object with its keys in the oracle's (`sort_keys`) order.
fn sorted(mut pairs: Vec<(&str, Value)>) -> Value {
    pairs.sort_by(|a, b| a.0.cmp(b.0));
    Value::Object(
        pairs
            .into_iter()
            .map(|(k, v)| (Key::Str(PyStr::from(k)), v))
            .collect(),
    )
}

fn managed_facts(m: &ManagedBatch, batch: &RecordBatch) -> Value {
    sorted(vec![
        ("policy", s(m.buffer_policy())),
        (
            "source_usage",
            Value::Array(vec![i(m.source_usage.0), i(m.source_usage.1)]),
        ),
        ("usage", Value::Array(vec![i(m.usage.0), i(m.usage.1)])),
        ("equal", Value::Bool(m._batch.as_ref() == Some(batch))),
    ])
}

fn null<T>(_: T) -> Value {
    Value::Null
}

fn meta_schema(schema: &Schema) -> Schema {
    Schema::new_with_metadata(
        schema.fields().clone(),
        std::collections::HashMap::from([("k".to_owned(), "v".to_owned())]),
    )
}

/// `dump_interop.py`'s `batches`.
#[allow(clippy::arc_with_non_send_sync)] // a lease names a binding, which is not Sync
fn interop_batches(
    tally: &mut Tally,
    name: &str,
    want: &Value,
    binding: &Arc<ArrowResultBinding>,
    producer: &Arc<ProducerResultBinding>,
    batch: &RecordBatch,
    rows: &Cell,
) {
    let limits = BatchLimits::default();
    let mut got: Vec<(&str, Value)> = Vec::new();
    let mut m = manage_batch(binding, &batch.into(), None, &limits).expect("managed");
    got.push(("manage", managed_facts(&m, batch)));
    for key in ["export", "export_again"] {
        got.push((
            key,
            raised(m.__arrow_c_array__(None), |b| Value::Bool(&b == batch)),
        ));
    }
    let mut t = m.transfer().expect("transfer");
    t.__arrow_c_array__(None).expect("export");
    got.push(("transfer_twice", raised(t.__arrow_c_array__(None), null)));
    let mut t = m.transfer().expect("transfer");
    t.close();
    got.push(("transfer_closed", raised(t.__arrow_c_array__(None), null)));
    let same = Some(Ok((*binding.schema).clone()));
    got.push(("request_same", raised(m.__arrow_c_array__(same), null)));
    let meta = Some(Ok(meta_schema(&binding.schema)));
    got.push(("request_meta", raised(m.__arrow_c_array__(meta), null)));
    m.close();
    got.push(("closed_export", raised(m.__arrow_c_array__(None), null)));
    got.push(("closed_schema", raised(m.schema(), null)));
    // A Rust transfer borrows its managed batch, so it cannot outlive a close: the refusal is
    // the transfer's own.
    got.push(("closed_transfer", raised(m.transfer().map(null), null)));
    let facts = |result: Result<ManagedBatch, Raise>, batch: &RecordBatch| {
        raised(result, |m| managed_facts(&m, batch))
    };
    let small = BatchLimits {
        bytes: m.usage.0.max(m.usage.1) - 1,
        ..limits
    };
    got.push((
        "limits",
        facts(manage_batch(binding, &batch.into(), None, &small), batch),
    ));
    if batch.num_rows() >= 2 {
        let slice = Carrier::from(batch).slice(1, batch.num_rows() - 1);
        got.push((
            "slice",
            facts(manage_batch(binding, &slice, None, &limits), &slice.batch),
        ));
    }
    let empty = Carrier::from(batch).slice(0, 0);
    got.push((
        "empty",
        facts(manage_batch(binding, &empty, None, &limits), &empty.batch),
    ));
    let with_meta = batch
        .clone()
        .with_schema(Arc::new(meta_schema(&batch.schema())))
        .expect("schema");
    got.push((
        "meta",
        facts(
            manage_batch(binding, &with_meta.into(), None, &limits),
            batch,
        ),
    ));
    got.push((
        "built",
        facts(build_managed_batch(binding, rows, &limits), batch),
    ));
    let carrier: Identity = Arc::new(());
    let owner: Identity = Arc::new(());
    let lease =
        |source: &Identity, binding: &Arc<ArrowResultBinding>, owner: Option<&Identity>, ok| {
            Arc::new(BorrowLease {
                source: source.clone(),
                binding: binding.clone(),
                owner: owner.cloned(),
                non_mutation: ok,
            })
        };
    let good = lease(&carrier, binding, Some(&owner), true);
    let mut m =
        manage_batch(binding, &batch.into(), Some((&good, &carrier)), &limits).expect("leased");
    got.push(("lease", managed_facts(&m, batch)));
    got.push((
        "lease_export",
        raised(m.__arrow_c_array__(None), |b| Value::Bool(&b == batch)),
    ));
    let other: Identity = Arc::new(());
    let other_binding = bind_arrow(producer, None, None, None, None, None).expect("bound");
    for (key, bad) in [
        ("lease_source", lease(&other, binding, Some(&owner), true)),
        (
            "lease_mutation",
            lease(&carrier, binding, Some(&owner), false),
        ),
        ("lease_owner", lease(&carrier, binding, None, true)),
        (
            "lease_binding",
            lease(&carrier, &other_binding, Some(&owner), true),
        ),
    ] {
        got.push((
            key,
            raised(
                manage_batch(binding, &batch.into(), Some((&bad, &carrier)), &limits),
                null,
            ),
        ));
    }
    got.push((
        "import",
        facts(
            import_batch(binding, || Ok(batch.clone()), None, &limits),
            batch,
        ),
    ));
    for (key, device) in [("import_protocol", false), ("import_device", true)] {
        let refused = import_batch(
            binding,
            || _cpu_hook(false, device).map(|()| batch.clone()),
            None,
            &limits,
        );
        got.push((key, raised(refused, null)));
    }
    let expected = field(want, "batches");
    for (key, actual) in got {
        let what = format!("{name} batches {key}");
        let wanted = field(expected, key);
        record(tally, what, wanted, &actual);
    }
}

/// A managed stream or an IPC stream, driven the same way.
enum Session {
    Managed(ManagedStream),
    Ipc(IPCStream),
}

impl Session {
    fn managed(&mut self) -> &mut ManagedStream {
        match self {
            Session::Managed(m) => m,
            Session::Ipc(s) => &mut s._managed,
        }
    }
    fn arm(&mut self, requested: Requested) -> Result<arrow_schema::SchemaRef, Raise> {
        match self {
            Session::Managed(m) => m.__arrow_c_stream__(requested),
            Session::Ipc(s) => s.__arrow_c_stream__(requested),
        }
    }
    fn close(&mut self) -> Result<(), Raise> {
        match self {
            Session::Managed(m) => m.close(),
            Session::Ipc(s) => s.close(),
        }
    }
    fn exit(&mut self, error: Option<Raise>) -> Result<(), Raise> {
        match self {
            Session::Managed(m) => m.__exit__(error),
            Session::Ipc(s) => s.__exit__(error),
        }
    }
}

/// How `drive` runs one scenario (`dump_interop.py`'s scenario keywords).
#[derive(Default)]
struct How {
    request: bool,
    unarmed: bool,
    arm_again: bool,
    close_after: Option<usize>,
    pulls: Option<usize>,
    exit: bool,
}

fn drive(mut session: Session, batch: &RecordBatch, how: &How, schema: &Schema) -> Value {
    let mut got: Vec<(&str, Value)> = Vec::new();
    if how.request {
        got.push((
            "request",
            raised(session.arm(Some(Ok(meta_schema(schema)))), null),
        ));
    }
    if !how.unarmed {
        got.push(("arm", raised(session.arm(None), null)));
    }
    if how.arm_again {
        got.push(("arm_again", raised(session.arm(None), null)));
    }
    let mut events = Vec::new();
    for pull in 0..how.pulls.unwrap_or(4) {
        if how.close_after == Some(pull) {
            got.push(("close", raised(session.close(), null)));
        }
        events.push(match session.managed()._next() {
            Ok(Some(b)) => s(if &b == batch { "batch" } else { "other" }),
            Ok(None) => s("stop"),
            Err(error) => raised::<()>(Err(error), null),
        });
    }
    got.push(("events", Value::Array(events)));
    if how.exit {
        let error = pietto_plan::_project::project_sql_plan::Raised::new("ValueError", "x");
        got.push(("exit", raised(session.exit(Some(error.into())), null)));
    }
    got.push(("final_close", raised(session.close(), null)));
    let managed = session.managed();
    got.push(("state", s(managed.state())));
    got.push((
        "primary",
        match managed.primary_error() {
            None => Value::Null,
            Some(Raise::Result(e)) => s(&e.category),
            Some(Raise::Meaning(e)) => s(&e.category),
            Some(Raise::Other(e)) => s(e.class),
        },
    ));
    got.push(("cleanup", i(managed.cleanup_errors().len() as i64)));
    let descriptors = managed
        .descriptors()
        .iter()
        .map(|d| Value::Array(d.iter().map(|n| i(*n)).collect()))
        .collect();
    got.push(("descriptors", Value::Array(descriptors)));
    got.push(("charge", i(managed.charge())));
    let completion = managed
        ._reader
        ._completion
        .as_ref()
        .map_or(Value::Null, |c| {
            Value::Array(
                [c.rows, c.batches, c.charge, c.pulls]
                    .into_iter()
                    .map(i)
                    .collect(),
            )
        });
    got.push(("completion", completion));
    if let Session::Ipc(stream) = &mut session {
        let completion = match stream.completion() {
            Ok(None) => object("raise", s("AttributeError")),
            other => raised(other, |c| {
                let c = c.expect("some");
                Value::Array(vec![i(c.rows), i(c.batches)])
            }),
        };
        got.push(("ipc_completion", completion));
    }
    sorted(got)
}

fn opened(
    result: Result<Session, Raise>,
    batch: &RecordBatch,
    how: &How,
    schema: &Schema,
) -> Value {
    match result {
        Ok(session) => drive(session, batch, how, schema),
        Err(error) => object("open", raised::<()>(Err(error), null)),
    }
}

/// `dump_interop.py`'s `streams`.
#[allow(clippy::arc_with_non_send_sync)] // a lease names a binding, which is not Sync
fn interop_streams(
    tally: &mut Tally,
    name: &str,
    want: &Value,
    binding: &Arc<ArrowResultBinding>,
    batch: &RecordBatch,
) {
    let rows = 2 * batch.num_rows() as i64;
    let schema = binding.schema.clone();
    let source = || -> Source {
        source(RecordBatchIterator::new(
            vec![Ok(batch.clone()), Ok(batch.clone())],
            schema.clone(),
        ))
    };
    let usage = manage_batch(binding, &batch.into(), None, &BatchLimits::default())
        .expect("managed")
        .usage;
    let managed = |expected: i64,
                   limits: FiniteReaderLimits,
                   lease: bool,
                   claim: bool|
     -> Result<Session, Raise> {
        let mut reader = open_finite_reader(binding, source(), Some(expected), &limits)?;
        if claim {
            reader._claim()?;
        }
        let token: Identity = Arc::new(());
        let borrow = Arc::new(BorrowLease {
            source: token.clone(),
            binding: binding.clone(),
            owner: Some(Arc::new(())),
            non_mutation: true,
        });
        manage_stream(reader, lease.then_some((&borrow, &token))).map(Session::Managed)
    };
    let default = FiniteReaderLimits::default();
    let bytes = FiniteReaderLimits {
        max_total_bytes: usage.0.max(usage.1) + 1,
        ..default
    };
    let plain = How::default;
    let cases: Vec<(&str, Result<Session, Raise>, How)> = vec![
        ("stream", managed(rows, default, false, false), plain()),
        ("short", managed(rows - 1, default, false, false), plain()),
        ("bytes", managed(rows, bytes, false, false), plain()),
        (
            "closed_early",
            managed(rows, default, false, false),
            How {
                close_after: Some(1),
                ..plain()
            },
        ),
        (
            "spent",
            managed(rows, default, false, false),
            How {
                arm_again: true,
                ..plain()
            },
        ),
        (
            "request",
            managed(rows, default, false, false),
            How {
                request: true,
                unarmed: true,
                pulls: Some(0),
                ..plain()
            },
        ),
        (
            "unexported",
            managed(rows, default, false, false),
            How {
                unarmed: true,
                pulls: Some(0),
                ..plain()
            },
        ),
        ("claimed", managed(rows, default, false, true), plain()),
        (
            "exit_error",
            managed(rows, default, false, false),
            How {
                pulls: Some(1),
                exit: true,
                ..plain()
            },
        ),
        ("lease", managed(rows, default, true, false), plain()),
        (
            "import",
            import_stream(binding, || Ok(source()), Some(rows), &default, None)
                .map(Session::Managed),
            plain(),
        ),
        (
            "import_declaration",
            import_stream(binding, || Ok(source()), None, &default, None).map(Session::Managed),
            plain(),
        ),
        (
            "ingest",
            ingest_reader(binding, source(), Some(rows), &default, None).map(Session::Managed),
            plain(),
        ),
    ];
    let expected = field(want, "streams");
    for (key, session, how) in cases {
        let actual = opened(session, batch, &how, &binding.schema);
        record(
            tally,
            format!("{name} streams {key}"),
            field(expected, key),
            &actual,
        );
    }
}

#[test]
fn ipc_claims_require_a_complete_header() {
    let frame = [0xff; _HEADER_SIZE + 1];
    for end in 0.._HEADER_SIZE {
        assert!(Claims::unpack(&frame[..end]).is_none());
    }
    let claims = Claims::unpack(&frame).expect("header and one payload byte");
    assert_eq!(claims.pack(), frame[.._HEADER_SIZE]);
    assert_eq!(Claims::unpack(&claims.pack()), Some(claims));
}

/// `dump_interop.py`'s `ipc`: `open_ipc` on the oracle's `encode_ipc` frame and its variants.
fn interop_ipc(
    tally: &mut Tally,
    name: &str,
    want: &Value,
    binding: &Arc<ArrowResultBinding>,
    batch: &RecordBatch,
) {
    let expected = field(want, "ipc");
    let frame = unhex(&text(field(expected, "frame")));
    let digest = _contract_digest(binding);
    check(
        tally,
        format!("{name} ipc contract digest"),
        digest.as_ref().is_ok_and(|d| d[..] == frame[36..68]),
        || format!("rust {digest:?}"),
    );
    let payload = &frame[_HEADER_SIZE..];
    let reframe = |payload: &[u8]| -> Vec<u8> {
        let mut claims = Claims::unpack(&frame).expect("complete IPC fixture");
        claims.size = payload.len() as u64;
        claims.digest = pyvalue::hashlib::sha256_digest(payload);
        [&claims.pack()[..], payload].concat()
    };
    let flip = |at: usize| {
        let mut flipped = frame.clone();
        flipped[at] ^= 1;
        flipped
    };
    let mut magic = frame.clone();
    magic[0] = b'X';
    let rows = 2 * batch.num_rows() as i64;
    let default = FiniteReaderLimits::default();
    let ipc = IPCLimits::default();
    let schema_end = 8 + u32::from_le_bytes(payload[4..8].try_into().expect("four")) as usize;
    let compressed = unhex(&text(field(expected, "compressed_payload")));
    let dictionary = unhex(&text(field(expected, "dictionary_payload")));
    let variants: Vec<(&str, Vec<u8>, i64, FiniteReaderLimits, IPCLimits)> = vec![
        ("open", frame.clone(), rows, default, ipc),
        ("extent", frame.clone(), rows + 1, default, ipc),
        ("magic", magic, rows, default, ipc),
        ("digest", flip(frame.len() - 1), rows, default, ipc),
        (
            "ceiling",
            frame.clone(),
            rows,
            default,
            IPCLimits {
                max_bytes: frame.len() as i64 - 1,
            },
        ),
        ("contract", flip(40), rows, default, ipc),
        (
            "max_batches",
            frame.clone(),
            rows,
            FiniteReaderLimits {
                max_batches: 1,
                ..default
            },
            ipc,
        ),
        ("compressed", reframe(&compressed), rows, default, ipc),
        ("dictionary", reframe(&dictionary), rows, default, ipc),
        (
            "no_eos",
            reframe(&payload[..payload.len() - 8]),
            rows,
            default,
            ipc,
        ),
        (
            "truncated",
            reframe(&payload[..payload.len() - 24]),
            rows,
            default,
            ipc,
        ),
        (
            "schema_only",
            reframe(&payload[..schema_end]),
            rows,
            default,
            ipc,
        ),
    ];
    for (key, data, expected_rows, reader_limits, ipc_limits) in variants {
        let session = open_ipc(
            binding,
            Buffer::from_vec(data),
            expected_rows,
            &reader_limits,
            &ipc_limits,
        )
        .map(Session::Ipc);
        let actual = opened(session, batch, &How::default(), &binding.schema);
        record(
            tally,
            format!("{name} ipc {key}"),
            field(expected, key),
            &actual,
        );
    }
}

/// The producer, Arrow binding, rows and batch a `dump_finite_reader.py`/`dump_interop.py`
/// record builds on.
fn bound_batch(
    want: &Value,
    artifact: &InspectionArtifact,
) -> (
    Arc<ArrowResultBinding>,
    Arc<ProducerResultBinding>,
    Cell,
    RecordBatch,
) {
    let output = prepare_output(artifact, None).expect("the oracle prepared this output");
    let observations: Vec<Observed> = items(field(want, "observations"))
        .iter()
        .map(observed)
        .collect();
    let producer = bind_producer(
        &output.contract,
        artifact,
        &observations,
        None,
        Some(output.clone()),
    )
    .expect("the oracle bound this producer");
    let binding = bind_arrow(&producer, None, None, None, None, None).expect("bound");
    let rows = Cell::List(
        items(field(want, "rows"))
            .iter()
            .map(|row| Cell::Tuple(items(row).iter().map(cell).collect()))
            .collect(),
    );
    let batch = build_owned_batch(&binding, &rows, &BatchLimits::default()).expect("built");
    (binding, producer, rows, batch)
}

/// `dump_interop.py`'s `spans`.
fn spans(rows: usize) -> Vec<(usize, usize)> {
    let rows = rows as i64;
    let wanted = [
        (0, rows),
        (1, rows - 1),
        (0, 1),
        (rows - 1, 1),
        (1, rows - 2),
        (2, 1),
        (0, 0),
        (rows, 0),
    ];
    let spans: std::collections::BTreeSet<_> = (wanted.into_iter())
        .filter(|&(o, n)| o >= 0 && n >= 0 && o + n <= rows)
        .map(|(o, n)| (o as usize, n as usize))
        .collect();
    spans.into_iter().collect()
}

/// `dump_interop.py`'s `decoded` (R-W9-48 2b): slices of a decoded IPC member as job delivery
/// and verified export read it (`open_ipc` through the managed stream), and `_rebatch`'s
/// concatenation of two slices.
fn interop_decoded(
    tally: &mut Tally,
    name: &str,
    want: &Value,
    binding: &Arc<ArrowResultBinding>,
    batch: &RecordBatch,
) {
    let rows = batch.num_rows();
    let (reader, ipc) = (FiniteReaderLimits::default(), IPCLimits::default());
    let decoded = || -> Result<Carrier, Raise> {
        let one = vec![Ok(batch.clone())];
        let source = source(RecordBatchIterator::new(one, binding.schema.clone()));
        let frame = encode_ipc(binding, source, Some(rows as i64), &reader, &ipc)?;
        let mut session = open_ipc(binding, Buffer::from_vec(frame), rows as i64, &reader, &ipc)?;
        session.__enter__()?;
        session.__arrow_c_stream__(None)?;
        let mut members = Vec::new();
        while let Some(member) = session._managed._next()? {
            members.push(member);
        }
        session.__exit__(None)?;
        Ok(Carrier::from(members.swap_remove(0)))
    };
    let facts = |part: &Carrier| {
        let limits = BatchLimits::default();
        let counts = _checked_batch_counts(part, binding, &binding.producer, &limits);
        let managed = manage_batch(binding, part, None, &limits);
        sorted(vec![
            (
                "counts",
                raised(counts, |(a, r, c)| Value::Array(vec![i(a), i(r), i(c)])),
            ),
            (
                "managed",
                raised(managed, |m| managed_facts(&m, &part.batch)),
            ),
        ])
    };
    let expected = field(want, "decoded");
    let member = match decoded() {
        Ok(member) if has(expected, "ok") => member,
        other => {
            let actual = raised(other, null);
            return record(tally, format!("{name} decoded"), expected, &actual);
        }
    };
    let expected = field(expected, "ok");
    let mut got: Vec<(String, Value)> = (spans(rows).into_iter())
        .map(|(o, n)| (format!("{o},{n}"), facts(&member.slice(o, n))))
        .collect();
    if rows >= 2 {
        let cases = [
            ("concat", [member.slice(1, rows - 1), member.slice(0, 1)]),
            ("concat_valid", [member.slice(0, 1), member.slice(1, 1)]),
        ];
        for (key, parts) in cases {
            let batches: Vec<_> = parts.iter().map(|p| p.batch.clone()).collect();
            let joined = arrow_select::concat::concat_batches(&binding.schema, &batches);
            let joined = Carrier::concatenated(joined.expect("joined"), &parts);
            got.push((key.to_owned(), facts(&joined)));
        }
    }
    let keys = |v: &Value| match v {
        Value::Object(pairs) => pairs.len(),
        _ => 0,
    };
    check(
        tally,
        format!("{name} decoded spans"),
        keys(expected) == got.len(),
        || format!("oracle {} rust {}", keys(expected), got.len()),
    );
    for (key, actual) in got {
        let wanted = if has(expected, &key) {
            field(expected, &key).clone()
        } else {
            Value::Null
        };
        record(tally, format!("{name} decoded {key}"), &wanted, &actual);
    }
}

fn interop_owner(
    tally: &mut Tally,
    name: &str,
    want: &Value,
    artifact: &InspectionArtifact,
    _: &str,
) {
    let (binding, producer, rows, batch) = bound_batch(want, artifact);
    interop_batches(tally, name, want, &binding, &producer, &batch, &rows);
    interop_streams(tally, name, want, &binding, &batch);
    interop_ipc(tally, name, want, &binding, &batch);
    interop_decoded(tally, name, want, &binding, &batch);
}

#[test]
fn interop_matches_the_oracle() {
    let path = dump_path("PIETTO_INTEROP", "interop.jsonl");
    let mut tally = Tally::default();
    let artifacts = each_owner(&path, "interop", &mut tally, interop_owner);
    let summary = format!(
        "interop: {} equal, {} divergent, {} known {:?}, {} upstream, {} unreached; {} artifacts",
        tally.equal,
        tally.divergent,
        tally.known,
        tally.known_by,
        tally.upstream,
        tally.unreached,
        artifacts
    );
    eprintln!("{summary}");
    assert!(
        tally.divergent == 0 && tally.unreached == 0,
        "{summary}\n{}",
        tally.failures.join("\n")
    );
    assert!(tally.equal > 0, "{summary}");
}
