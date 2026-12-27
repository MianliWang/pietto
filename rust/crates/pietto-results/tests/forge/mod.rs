//! The results group's forge fixtures (`stage2/lanes/L5-FORGE-INDEX.md` §3): projects built from
//! source text through `emit_project_sql`, the producer fixtures of
//! `tests/_pietto_results_product.py` (`build_source`, `width_fixture`, `scalar_fixture`,
//! `text_fixture`, `decimal_fixture`, `finite_fixture`, `finite_policy`), `graft!` (Python's
//! `dataclasses.replace`: these dataclasses have no `__post_init__`, so a copy with the fields
//! set and no check run), list mutators, Python values and `assert_py_err!`. Each test binary
//! that forges declares `mod forge;`.
#![allow(dead_code, unused_macros, unused_imports)] // each binary uses a part

/// `impl Graft` for each listed struct (every field named: a new field fails to compile here).
macro_rules! graftable {
    ($($ty:path { $($field:ident),* $(,)? })*) => {$(
        impl Graft for $ty {
            fn forge_copy(&self) -> Self {
                Self { $($field: self.$field.clone()),* }
            }
        }
    )*};
}

/// `replace(value, field=changed, ...)`: a copy of `value` (an `Arc` or a reference) with the
/// fields set and no check run.
macro_rules! graft {
    ($base:expr $(, $field:ident = $value:expr)* $(,)?) => {{
        #[allow(unused_mut)]
        let mut forged = {
            use $crate::forge::Graft as _;
            $base.forge_copy()
        };
        $(forged.$field = $value;)*
        forged
    }};
}

/// `graft!(...)` wrapped in a new `Arc`.
macro_rules! graft_arc {
    ($($tokens:tt)*) => { ::std::sync::Arc::new(graft!($($tokens)*)) };
}

/// `with pytest.raises(Class[ | Class...], match=pattern)`: the class (or a subclass) and
/// `re.search(pattern, str(exc))`; without a pattern, the class only.
macro_rules! assert_py_err {
    ($result:expr, $($class:ident)|+ $(, $pattern:expr)?) => {{
        match $result {
            Ok(_) => panic!("did not raise {}", stringify!($($class)|+)),
            Err(error) => {
                use $crate::forge::PyRaised as _;
                let (class, message) = (error.class(), error.message());
                assert!(
                    [$(stringify!($class)),+].iter().any(|e| $crate::forge::catches(e, class)),
                    "raised {class}: {message}"
                );
                $(
                    assert!(
                        $crate::forge::searches($pattern, message),
                        "{message:?} does not match {:?}",
                        $pattern
                    );
                )?
            }
        }
    }};
}

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use pietto_ast::ast_nodes::Ast;
use pietto_emit::_project::project_scalar_meaning::{
    ScalarMeaningBundle, TimestampMeaning, UUIDMeaning, acquire_scalar_meaning,
};
use pietto_emit::_project::project_sql_emission::emit_project_sql;
use pietto_emit::_project::project_sql_emission_inspection::InspectionArtifact;
use pietto_emit::py::{
    ProjectSQLPlanVerificationOrCompiledSQLPlanVerification as Verification,
    TimestampMeaningOrUUIDMeaning as Law,
};
use pietto_plan::_project::project_sql_emission_parameters::DecimalValue;
use pietto_plan::_project::project_sql_plan::{Raised, build_project_sql_plan};
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_plan::_project::project_sql_plan_verification::{
    ProjectSQLPlanVerification, verify_project_sql_plan,
};
use pietto_project::_project::check::check_project_parse_only;
use pietto_project::py::StrOrPath;
use pietto_project_core::_project::model::build_empty_project_semantic_result;
use pietto_project_core::_project::project_completed_semantics::{
    ProjectCompletedSemanticResult, build_project_completed_semantic_result,
};
use pietto_qbir::_project::project_query_block_ir::build_project_query_block_ir;
use pietto_qbir::_project::project_query_block_ir_verification::{
    build_project_query_block_ir_analysis_bundle, verify_project_query_block_ir,
};
use pietto_results::_project::project_arrow_result::{
    ArrowFieldLabelRequest, ArrowResultBinding, DecimalWidthRequest, IntegerWidthRequest, Requests,
    TextOffsetWidthRequest, UUIDRepresentationRequest, Value,
};
use pietto_results::_project::project_result_binding::{
    Bound, DecimalObservation, Observed, ProducerFieldBinding, ProducerObservation,
    ProducerResultBinding, TextObservation, bind_producer,
};
use pietto_results::_project::project_result_contract::{
    PiettoResultContract, Raise, ResultField, ResultShape, ScalarShape, build_result_contract,
};
use pyvalue::decimal::PyDecimal;
use pyvalue::{PyInt, PyStr};

/// Copy without any check (`dataclasses.replace` of a dataclass without `__post_init__`).
pub trait Graft {
    fn forge_copy(&self) -> Self;
}

graftable! {
    PiettoResultContract { authority, roots, shape, scalar_meaning }
    ResultShape { fields }
    ResultField { ordinal, label, port, shape, nullability, provenance, meaning }
    ScalarShape { declared, canonical }
    ProducerResultBinding { contract, artifact, fields, projection, output, proven }
    ProducerFieldBinding { field, column, observation, nullable }
    ArrowResultBinding {
        producer, schema, integer_widths, text_offset_widths, decimal_widths,
        uuid_representations, field_labels, proven
    }
}

/// `-(2**63)`, `2**63 - 1`.
pub const LOW: i64 = i64::MIN;
pub const HIGH: i64 = i64::MAX;
/// The two producer targets every fixture is built for.
pub const TARGETS: [&str; 2] = ["postgres", "mysql"];

/// A project directory with `pietto.toml` and `main.pietto`, unique per call (the tests run in
/// parallel and share names).
pub fn project(name: &str, source: &str) -> PathBuf {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    let call = CALLS.fetch_add(1, Ordering::Relaxed);
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "forge_results_{}_{name}_{call}",
        std::process::id()
    ));
    std::fs::create_dir_all(&root).expect("dir");
    std::fs::write(
        root.join("pietto.toml"),
        "schema_version = 2\n[sources]\ninclude = [\"*.pietto\"]\n",
    )
    .expect("config");
    std::fs::write(root.join("main.pietto"), source).expect("source");
    root
}

/// `_pietto_project_join._completed`: the parse must succeed; the result is not asserted ok.
pub fn completed(
    name: &str,
    source: &str,
) -> (Ast, Arc<pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult>){
    let mut ast = Ast::new();
    let root = StrOrPath::Path(project(name, source));
    let parsed = check_project_parse_only(&mut ast, &root, None, &BTreeSet::new());
    assert!(parsed.ok(), "{name}: {:?}", parsed.diagnostics);
    let semantic = build_empty_project_semantic_result(&mut ast, &parsed).expect("semantic");
    let ProjectCompletedSemanticResult::ProjectConcreteCompletedSemanticResult(completed) =
        build_project_completed_semantic_result(&mut ast, &semantic).expect("complete project")
    else {
        panic!("{name}: not concrete")
    };
    (ast, completed)
}

/// The analysed IR of `source` and its owner `result`.
pub fn analysis(
    name: &str,
    source: &str,
) -> (
    Ast,
    Arc<pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult>,
    Arc<pietto_qbir::_project::project_query_block_ir_verification::ProjectIRQueryBlockAnalysisBundle>,
    Arc<pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence>,
){
    let (ast, completed) = completed(name, source);
    let ir = build_project_query_block_ir(&completed, &ast).expect("ir");
    let bundle = build_project_query_block_ir_analysis_bundle(
        &verify_project_query_block_ir(&ir, &ast).expect("verified ir"),
    )
    .expect("bundle");
    let owner = (ir.owners.iter())
        .find(|owner| owner.identity.declared_name == "result")
        .expect("result")
        .clone();
    (ast, completed, bundle, owner)
}

/// `build_neutral`: the verified plan of the owner `result` (Python's default literal policy).
pub fn build_neutral(name: &str, source: &str) -> (Arc<Ast>, Arc<ProjectSQLPlanVerification>) {
    let (ast, completed, bundle, owner) = analysis(name, source);
    let policy = ProjectSQLLiteralPolicy::PreserveLiterals;
    let plan = build_project_sql_plan(&ast, &completed, &bundle, &owner, policy).expect("plan");
    let checked = verify_project_sql_plan(&ast, &plan, &completed, &bundle, &owner, policy, None)
        .expect("verification");
    assert!(checked.verified(), "{name}: {:?}", checked.issues);
    (Arc::new(ast), checked)
}

/// One source field: its declaration, physical description and the producer's observation.
#[derive(Clone)]
pub struct Column {
    pub name: String,
    pub kind: String,
    pub nullable: bool,
    /// JSON objects of the emission contract.
    pub storage: String,
    pub domain: String,
    pub observation: ProducerObservation,
}

fn pg(target: &str) -> bool {
    target == "postgres"
}

/// `width_storage`.
pub fn width_storage(target: &str, bits: i64) -> &'static str {
    match (pg(target), bits) {
        (true, 16) => "pg_int2",
        (true, 32) => "pg_int4",
        (true, _) => "pg_int8",
        (false, 16) => "my_smallint",
        (false, 32) => "my_int",
        (false, _) => "my_bigint",
    }
}

fn kind(storage: &str) -> String {
    format!(r#"{{"kind": "{storage}"}}"#)
}

/// An `Int` field over `bits` storage and the domain `lower..=upper`.
pub fn int_column(target: &str, name: &str, label: &str, bits: i64, range: (i64, i64)) -> Column {
    let storage = width_storage(target, bits);
    let mut observation = ProducerObservation::new(0, label, target, storage);
    (observation.lower, observation.upper) = (Some(range.0), Some(range.1));
    Column {
        name: name.to_owned(),
        kind: "Int".to_owned(),
        nullable: false,
        storage: kind(storage),
        domain: format!(
            r#"{{"kind": "int_range", "min": "{}", "max": "{}"}}"#,
            range.0, range.1
        ),
        observation,
    }
}

/// A `Bool` field.
pub fn bool_column(target: &str, name: &str, label: &str) -> Column {
    let storage = if pg(target) { "pg_bool" } else { "my_bool01" };
    let mut observation = ProducerObservation::new(0, label, target, storage);
    observation.domain = "bool01".to_owned();
    observation.carrier = (if pg(target) { "bool" } else { "int01" }).to_owned();
    Column {
        name: name.to_owned(),
        kind: "Bool".to_owned(),
        nullable: false,
        storage: kind(storage),
        domain: r#"{"kind": "bool01"}"#.to_owned(),
        observation,
    }
}

/// A `Float` field.
pub fn float_column(target: &str, name: &str, label: &str) -> Column {
    let storage = if pg(target) { "pg_float8" } else { "my_double" };
    let mut observation = ProducerObservation::new(0, label, target, storage);
    observation.domain = "finite_float".to_owned();
    observation.carrier = "float".to_owned();
    Column {
        name: name.to_owned(),
        kind: "Float".to_owned(),
        nullable: false,
        storage: kind(storage),
        domain: r#"{"kind": "finite_float", "format": "binary64"}"#.to_owned(),
        observation,
    }
}

/// The `TextObservation` of `text_observations`.
pub fn text_observation(target: &str, maximum: i64, length: i64) -> TextObservation {
    TextObservation {
        max_characters: Some(maximum),
        encoding: (if pg(target) { "UTF8" } else { "utf8mb4" }).to_owned(),
        collation: (if pg(target) { "C" } else { "utf8mb4_0900_bin" }).to_owned(),
        padding: "NO PAD".to_owned(),
        storage_length: (!pg(target)).then_some(length),
        labels: None,
    }
}

/// A `Text` field (`max_characters=maximum`, MySQL `varchar(length)`).
pub fn text_column(target: &str, name: &str, label: &str, maximum: i64, length: i64) -> Column {
    let storage = if pg(target) { "pg_text" } else { "my_varchar" };
    let mut observation = ProducerObservation::new(0, label, target, storage);
    observation.domain = "text".to_owned();
    observation.carrier = "str".to_owned();
    let text = text_observation(target, maximum, length);
    let domain = format!(
        r#"{{"kind": "text", "max_characters": {maximum}, "encoding": "{}", "collation": "{}", "padding": "NO PAD"}}"#,
        text.encoding, text.collation
    );
    observation.text = Some(text);
    Column {
        name: name.to_owned(),
        kind: "Text".to_owned(),
        nullable: false,
        storage: if pg(target) {
            kind(storage)
        } else {
            format!(r#"{{"kind": "my_varchar", "length": {length}}}"#)
        },
        domain,
        observation,
    }
}

/// A `Decimal(precision, scale)` field.
pub fn decimal_column(target: &str, name: &str, label: &str, precision: i64, scale: i64) -> Column {
    let storage = if pg(target) {
        "pg_numeric"
    } else {
        "my_decimal"
    };
    let mut observation = ProducerObservation::new(0, label, target, storage);
    observation.domain = "decimal".to_owned();
    observation.carrier = "decimal".to_owned();
    observation.decimal = Some(DecimalObservation { precision, scale });
    Column {
        name: name.to_owned(),
        kind: format!("Decimal({precision}, {scale})"),
        nullable: false,
        storage: format!(r#"{{"kind": "{storage}", "precision": {precision}, "scale": {scale}}}"#),
        domain: format!(r#"{{"kind": "decimal", "precision": {precision}, "scale": {scale}}}"#),
        observation,
    }
}

/// A `Timestamp` field (`fractional_seconds=6`).
pub fn timestamp_column(target: &str, name: &str, label: &str) -> Column {
    let storage = if pg(target) {
        "pg_timestamp"
    } else {
        "my_datetime"
    };
    let mut observation = ProducerObservation::new(0, label, target, storage);
    observation.domain = "timestamp".to_owned();
    observation.carrier = "datetime".to_owned();
    observation.meaning = Some(Law::TimestampMeaning(Arc::new(TimestampMeaning::default())));
    observation.fractional_seconds = Some(6);
    Column {
        name: name.to_owned(),
        kind: "Timestamp".to_owned(),
        nullable: false,
        storage: format!(r#"{{"kind": "{storage}", "fractional_seconds": 6}}"#),
        domain: r#"{"kind": "timestamp"}"#.to_owned(),
        observation,
    }
}

/// A `UUID` field (`standard_bytes`).
pub fn uuid_column(target: &str, name: &str, label: &str) -> Column {
    let storage = if pg(target) {
        "pg_uuid"
    } else {
        "my_uuid_bytes"
    };
    let mut observation = ProducerObservation::new(0, label, target, storage);
    observation.domain = "uuid".to_owned();
    observation.carrier = (if pg(target) { "uuid" } else { "bytes16" }).to_owned();
    observation.meaning = Some(Law::UUIDMeaning(Arc::new(UUIDMeaning::default())));
    Column {
        name: name.to_owned(),
        kind: "UUID".to_owned(),
        nullable: false,
        storage: kind(storage),
        domain: r#"{"kind": "uuid", "encoding": "standard_bytes"}"#.to_owned(),
        observation,
    }
}

/// Number the columns (ordinal = position) and set each one's nullability.
pub fn numbered(mut columns: Vec<Column>, nullable: impl Fn(usize) -> bool) -> Vec<Column> {
    for (i, column) in columns.iter_mut().enumerate() {
        column.observation.ordinal = i as i64;
        column.nullable = nullable(i);
    }
    columns
}

/// The fixtures' source text: `shape Row` with each column, one source and `table result`
/// selecting `label = name` in order.
pub fn table_source(target: &str, columns: &[Column]) -> String {
    let mut text = "shape Row:\n".to_owned();
    for column in columns {
        let optional = if column.nullable { " | None" } else { "" };
        text += &format!("    {}: {}{optional}\n", column.name, column.kind);
    }
    text += &format!(
        "source rows: Row = {target}.table(\"opaque.result.fixture\")\ntable result:\n    from rows\n    select:\n"
    );
    for column in columns {
        text += &format!("        {} = {}\n", column.observation.label, column.name);
    }
    text
}

/// `emission_input(target)` with the source's fields replaced by `columns`.
pub fn emission_input(target: &str, columns: &[Column]) -> Vec<u8> {
    let fields: Vec<String> = (columns.iter().enumerate())
        .map(|(i, c)| {
            format!(
                r#"{{"ordinal": {i}, "name": "{n}", "column": "{n}", "representation": {{"storage": {s}, "nullable": {b}, "domain": {d}}}}}"#,
                n = c.name,
                s = c.storage,
                b = c.nullable,
                d = c.domain
            )
        })
        .collect();
    let (release, namespace, encoding) = if pg(target) {
        ("18.6", "public", "UTF8")
    } else {
        ("8.4.12", "phase66", "utf8mb4")
    };
    let premises = ["row_domain_matches", "read_only_object"]
        .map(|key| format!(r#"{{"key": "{key}", "scope": "source", "value": true}}"#))
        .join(", ");
    format!(
        r#"{{"format": "pietto.emission-contract.v1", "target": {{"family": "{target}", "release": "{release}"}}, "sources": [{{"scan": "relation_rows", "selector": {{"module": "main.pietto", "kind": "source", "name": "rows"}}, "relation": {{"namespace": "{namespace}", "name": "rows"}}, "fields": [{}], "premises": [{premises}]}}], "environment": [{{"key": "client_encoding", "scope": "statement", "value": "{encoding}"}}, {{"key": "operator_environment", "scope": "statement", "value": "builtin_only"}}]}}"#,
        fields.join(", ")
    )
    .into_bytes()
}

/// A verified emission's roots, its neutral contract and the producer bound to it.
pub struct Fixture {
    pub ast: Arc<Ast>,
    pub checked: Arc<ProjectSQLPlanVerification>,
    pub meaning: Option<Arc<ScalarMeaningBundle>>,
    pub artifact: InspectionArtifact,
    pub contract: Arc<PiettoResultContract>,
    pub producer: Arc<ProducerResultBinding>,
    pub columns: Vec<Column>,
    pub encoded: Vec<u8>,
}

impl Fixture {
    /// Build `source`, emit it with `columns`' description (with scalar meaning when `meaning`),
    /// build the contract and bind the columns' observations.
    pub fn new(
        name: &str,
        target: &str,
        source: &str,
        columns: Vec<Column>,
        meaning: bool,
    ) -> Self {
        let (ast, checked) = build_neutral(name, source);
        let meaning = meaning.then(|| acquire_scalar_meaning(&ast, &checked).expect("meaning"));
        let encoded = emission_input(target, &columns);
        let outcome = emit_project_sql(&ast, &checked, &encoded, None, meaning.clone());
        assert_eq!(outcome.status, "VERIFIED", "{name}: {:?}", outcome.blockers);
        let artifact = InspectionArtifact::Project(outcome.artifact.clone().expect("artifact"));
        let contract = build_result_contract(
            &ast,
            &Verification::ProjectSQLPlanVerification(checked.clone()),
            meaning.as_ref(),
        )
        .expect("contract");
        let observed = observed(&columns);
        let producer = bind_producer(&contract, &artifact, &observed, None, None).expect("bind");
        Self {
            ast,
            checked,
            meaning,
            artifact,
            contract,
            producer,
            columns,
            encoded,
        }
    }

    /// `Verification` of the plan path.
    pub fn verification(&self) -> Verification {
        Verification::ProjectSQLPlanVerification(self.checked.clone())
    }

    /// The scalar binding of field `i`.
    pub fn field(&self, i: usize) -> &Arc<ProducerFieldBinding> {
        scalar(&self.producer.fields[i])
    }

    /// `bind_producer(contract, artifact, observations)` on this fixture's roots.
    pub fn bind(
        &self,
        observations: &[ProducerObservation],
    ) -> Result<Arc<ProducerResultBinding>, Raise> {
        let observed: Vec<Observed> = observations.iter().cloned().map(Observed::Scalar).collect();
        bind_producer(&self.contract, &self.artifact, &observed, None, None)
    }

    /// This fixture's observations (`probe.observations(...)` and the like), fresh copies.
    pub fn observations(&self) -> Vec<ProducerObservation> {
        self.columns.iter().map(|c| c.observation.clone()).collect()
    }
}

fn observed(columns: &[Column]) -> Vec<Observed> {
    (columns.iter())
        .map(|c| Observed::Scalar(c.observation.clone()))
        .collect()
}

/// A scalar `Bound`'s binding.
pub fn scalar(bound: &Bound) -> &Arc<ProducerFieldBinding> {
    match bound {
        Bound::Field(bound) => bound,
        Bound::Nested(_) => panic!("nested"),
    }
}

/// `replace(producer, fields=(replace(fields[i], observation=replace(obs, ...)), ...))`.
pub fn with_observation(
    producer: &Arc<ProducerResultBinding>,
    i: usize,
    change: impl FnOnce(&mut ProducerObservation),
) -> Arc<ProducerResultBinding> {
    let fields = with_entry(&producer.fields, i, |bound| {
        let bound = scalar(bound);
        let mut observation = bound.observation.clone();
        change(&mut observation);
        Bound::Field(graft_arc!(bound, observation = observation))
    });
    graft_arc!(producer, fields = fields)
}

/// `source(target)` of `build_source`: `renamed = id`, `other`.
pub fn source(target: &str) -> String {
    format!(
        "shape Row:\n    id: Int\n    other: Int | None\nsource rows: Row = {target}.table(\"opaque.result.fixture\")\ntable result:\n    from rows\n    select:\n        renamed = id\n        other\n"
    )
}

/// `build_source` + `observations` (`width_fixture` with `bits`, `lower`, `upper`).
pub fn width_fixture(name: &str, target: &str, bits: i64, range: Option<(i64, i64)>) -> Fixture {
    let half = 1i64 << (bits - 1).min(62);
    let range = range.unwrap_or(if bits == 64 {
        (LOW, HIGH)
    } else {
        (-half, half - 1)
    });
    let columns = numbered(
        vec![
            int_column(target, "id", "renamed", bits, range),
            int_column(target, "other", "other", bits, range),
        ],
        |i| i == 1,
    );
    Fixture::new(name, target, &source(target), columns, false)
}

/// `build_source` (`emission_input` and `observations` at the full 64-bit range).
pub fn build_source(name: &str, target: &str) -> Fixture {
    width_fixture(name, target, 64, None)
}

/// `SCALAR_LABELS`.
pub const SCALAR_LABELS: [&str; 6] = [
    "renamed",
    "maybe_integer",
    "active",
    "maybe_flag",
    "measure",
    "maybe_ratio",
];

/// `scalar_fixture`: Int, Int, Bool, Bool, Float, Float (odd fields nullable).
pub fn scalar_fixture(name: &str, target: &str) -> Fixture {
    let names = [
        "integer",
        "maybe_integer",
        "flag",
        "maybe_flag",
        "ratio",
        "maybe_ratio",
    ];
    let columns = (0..6)
        .map(|i| match i / 2 {
            0 => int_column(target, names[i], SCALAR_LABELS[i], 64, (LOW, HIGH)),
            1 => bool_column(target, names[i], SCALAR_LABELS[i]),
            _ => float_column(target, names[i], SCALAR_LABELS[i]),
        })
        .collect();
    let columns = numbered(columns, |i| i % 2 == 1);
    Fixture::new(
        name,
        target,
        &table_source(target, &columns),
        columns,
        false,
    )
}

/// `TEXT_LABELS`.
pub const TEXT_LABELS: [&str; 5] = ["renamed", "maybe_text", "number", "flag", "ratio"];

/// `text_observations` of `text_fixture` (`mixed`: also Int, Bool, Float).
pub fn text_columns(target: &str, mixed: bool, maximum: i64, length: i64) -> Vec<Column> {
    let mut columns = vec![
        text_column(target, "text", TEXT_LABELS[0], maximum, length),
        text_column(target, "maybe_text", TEXT_LABELS[1], maximum, length),
    ];
    if mixed {
        columns.push(int_column(target, "number", "number", 32, (-100, 100)));
        columns.push(bool_column(target, "flag", "flag"));
        columns.push(float_column(target, "ratio", "ratio"));
    }
    numbered(columns, |i| i == 1)
}

/// `text_fixture(directory, target, mixed=..., maximum=...)` (`length=8`).
pub fn text_fixture(name: &str, target: &str, mixed: bool, maximum: i64) -> Fixture {
    let columns = text_columns(target, mixed, maximum, 8);
    Fixture::new(
        name,
        target,
        &table_source(target, &columns),
        columns,
        false,
    )
}

/// `DECIMAL_PAIRS`.
pub const DECIMAL_PAIRS: [(i64, i64); 6] = [(1, 0), (3, 3), (9, 2), (38, 0), (39, 4), (65, 30)];

/// `decimal_fixture(directory, target, precision, scale)`: `renamed = amount`,
/// `optional = optional`, both `Decimal(precision, scale)`.
pub fn decimal_fixture(name: &str, target: &str, precision: i64, scale: i64) -> Fixture {
    let columns = numbered(
        vec![
            decimal_column(target, "amount", "renamed", precision, scale),
            decimal_column(target, "optional", "optional", precision, scale),
        ],
        |i| i == 1,
    );
    Fixture::new(
        name,
        target,
        &table_source(target, &columns),
        columns,
        false,
    )
}

/// `FINITE_NAMES`.
pub const FINITE_NAMES: [&str; 13] = [
    "small",
    "medium",
    "large",
    "flag",
    "ratio",
    "text",
    "wide_text",
    "amount",
    "wide_amount",
    "stamp",
    "identifier",
    "binary_identifier",
    "other",
];

/// `FINITE_LABELS`.
pub fn finite_label(i: usize) -> String {
    format!("selected_{}", FINITE_NAMES[i])
}

/// `finite_fixture(directory, target, all_nullable=...)`, with scalar meaning.
pub fn finite_fixture(name: &str, target: &str, all_nullable: bool) -> Fixture {
    let columns = (0..13)
        .map(|i| {
            let (n, l) = (FINITE_NAMES[i], &finite_label(i));
            match i {
                0 | 12 => int_column(target, n, l, if i == 0 { 32 } else { 16 }, (-100, 100)),
                1 => int_column(target, n, l, 32, (i32::MIN.into(), i32::MAX.into())),
                2 => int_column(target, n, l, 64, (LOW, HIGH)),
                3 => bool_column(target, n, l),
                4 => float_column(target, n, l),
                5 | 6 => text_column(target, n, l, 8, 8),
                7 => decimal_column(target, n, l, 9, 2),
                8 => decimal_column(target, n, l, 65, 30),
                9 => timestamp_column(target, n, l),
                _ => uuid_column(target, n, l),
            }
        })
        .collect();
    let columns = numbered(columns, |i| all_nullable || i % 2 == 1);
    Fixture::new(name, target, &table_source(target, &columns), columns, true)
}

/// The request kinds of `bind_arrow` (`finite_policy`'s dictionary).
#[derive(Default)]
pub struct Policy {
    pub integer_widths: Requests<IntegerWidthRequest>,
    pub text_offset_widths: Requests<TextOffsetWidthRequest>,
    pub decimal_widths: Requests<DecimalWidthRequest>,
    pub uuid_representations: Requests<UUIDRepresentationRequest>,
    pub field_labels: Requests<ArrowFieldLabelRequest>,
}

fn per_field<T>(
    producer: &ProducerResultBinding,
    make: impl Fn(usize, &Arc<ResultField>) -> Option<T>,
) -> Requests<T> {
    Some(
        (producer.fields.iter().enumerate())
            .map(|(i, b)| make(i, b.field()).map(Arc::new))
            .collect(),
    )
}

/// `finite_policy(producer, labels=..., wide=...)`.
pub fn finite_policy(producer: &ProducerResultBinding, labels: bool, wide: bool) -> Policy {
    Policy {
        integer_widths: per_field(producer, |i, field| {
            (i == 0).then(|| IntegerWidthRequest {
                field: field.clone(),
                bits: 16,
            })
        }),
        text_offset_widths: per_field(producer, |i, field| {
            (i == 6 || (wide && i == 5)).then(|| TextOffsetWidthRequest {
                field: field.clone(),
                bits: 64,
            })
        }),
        decimal_widths: per_field(producer, |i, field| {
            (wide && i == 7).then(|| DecimalWidthRequest {
                field: field.clone(),
                bits: 256,
            })
        }),
        uuid_representations: per_field(producer, |i, field| {
            (i == 11).then(|| UUIDRepresentationRequest {
                field: field.clone(),
                representation: "binary16".to_owned(),
            })
        }),
        field_labels: if labels {
            per_field(producer, |i, field| {
                [0, 5, 12].contains(&i).then(|| ArrowFieldLabelRequest {
                    field: field.clone(),
                    label: PyStr::from("repeated"),
                })
            })
        } else {
            None
        },
    }
}

impl Policy {
    /// `bind_arrow(producer, **policy)`.
    pub fn bind(
        self,
        producer: &Arc<ProducerResultBinding>,
    ) -> Result<Arc<ArrowResultBinding>, Raise> {
        pietto_results::_project::project_arrow_result::bind_arrow(
            producer,
            self.integer_widths,
            self.text_offset_widths,
            self.decimal_widths,
            self.uuid_representations,
            self.field_labels,
        )
    }

    /// `ArrowResultBinding(producer, None, **policy)` (no schema: the requests only).
    pub fn binding(self, producer: &Arc<ProducerResultBinding>) -> ArrowResultBinding {
        ArrowResultBinding {
            producer: producer.clone(),
            schema: Arc::new(arrow_schema::Schema::empty()),
            integer_widths: self.integer_widths,
            text_offset_widths: self.text_offset_widths,
            decimal_widths: self.decimal_widths,
            uuid_representations: self.uuid_representations,
            field_labels: self.field_labels,
            proven: Default::default(),
        }
    }
}

/// `int` values.
pub fn int(value: i128) -> Value {
    Value::Int(PyInt::from(value))
}

/// A Python `int` past `i128` (its decimal text).
pub fn big(text: &str) -> Value {
    Value::Int(PyInt::parse(&PyStr::from(text)).expect("int"))
}

/// A `str` value.
pub fn s(text: &str) -> Value {
    Value::Str(PyStr::from(text))
}

/// A `str` of code points (lone surrogates included).
pub fn code_points(points: &[u32]) -> PyStr {
    PyStr::from_code_points(points.iter().copied()).expect("code points")
}

/// `Decimal((sign, digits, exponent))` of a finite value.
pub fn decimal(negative: bool, digits: &str, exponent: i64) -> Value {
    Value::Decimal(DecimalValue::Finite(
        PyDecimal::from_tuple(negative, digits, exponent).expect("digits"),
    ))
}

/// `decimal_literal(coefficient, scale, trailing=..., negative_zero=...)`.
pub fn decimal_literal(
    coefficient: &str,
    scale: i64,
    trailing: usize,
    negative_zero: bool,
) -> Value {
    let negative = coefficient.starts_with('-');
    let digits = coefficient.trim_start_matches('-').to_owned() + &"0".repeat(trailing);
    let negative = negative || negative_zero;
    decimal(negative, &digits, -scale - trailing as i64)
}

/// The `as_tuple()` of a finite decimal value.
pub fn decimal_tuple(value: &Value) -> (u8, Vec<u8>, i64) {
    match value {
        Value::Decimal(DecimalValue::Finite(d)) => d.as_tuple(),
        other => panic!("not a finite decimal: {other:?}"),
    }
}

/// `10**n - 1` and the like as decimal text.
pub fn nines(n: usize) -> String {
    "9".repeat(n)
}

/// `10**n`.
pub fn power(n: usize) -> String {
    format!("1{}", "0".repeat(n))
}

/// `original[1:]`.
pub fn drop_first<T: Clone>(items: &[T]) -> Vec<T> {
    items[1..].to_vec()
}

/// `original[:-1]`.
pub fn drop_last<T: Clone>(items: &[T]) -> Vec<T> {
    items[..items.len() - 1].to_vec()
}

/// `(*original, original[0])`.
pub fn dup_first<T: Clone>(items: &[T]) -> Vec<T> {
    let mut changed = items.to_vec();
    changed.push(items[0].clone());
    changed
}

/// `original[::-1]`.
pub fn reversed<T: Clone>(items: &[T]) -> Vec<T> {
    items.iter().rev().cloned().collect()
}

/// `()`.
pub fn emptied<T>(_items: &[T]) -> Vec<T> {
    Vec::new()
}

/// `original` with items `i` and `j` exchanged.
pub fn swapped<T: Clone>(items: &[T], i: usize, j: usize) -> Vec<T> {
    let mut changed = items.to_vec();
    changed.swap(i, j);
    changed
}

/// `(*original[:i], change(original[i]), *original[i + 1:])`.
pub fn with_entry<T: Clone>(items: &[T], i: usize, change: impl FnOnce(&T) -> T) -> Vec<T> {
    let mut changed = items.to_vec();
    changed[i] = change(&items[i]);
    changed
}

/// Another product's inventory.
pub fn graft_from<T: Clone>(other: &[T]) -> Vec<T> {
    other.to_vec()
}

/// A raised Python exception: its class name and `str(exc)`.
pub trait PyRaised {
    fn class(&self) -> &str;
    fn message(&self) -> &str;
}

impl PyRaised for Raise {
    fn class(&self) -> &str {
        match self {
            Raise::Result(_) => "ResultError",
            Raise::Meaning(_) => "ScalarMeaningError",
            Raise::Other(raised) => raised.class,
        }
    }
    fn message(&self) -> &str {
        match self {
            Raise::Result(error) => &error.category,
            Raise::Meaning(error) => &error.category,
            Raise::Other(raised) => &raised.message,
        }
    }
}

impl PyRaised for Raised {
    fn class(&self) -> &str {
        self.class
    }
    fn message(&self) -> &str {
        &self.message
    }
}

/// `re.search(pattern, message)`.
pub fn searches(pattern: &str, message: &str) -> bool {
    regex::Regex::new(pattern)
        .expect("pattern")
        .is_match(message)
}

/// Whether `pytest.raises(expected)` catches `class` (the `ValueError` subclasses included).
pub fn catches(expected: &str, class: &str) -> bool {
    expected == class
        || (expected == "ValueError"
            && ["ResultError", "ScalarMeaningError", "CompiledError"].contains(&class))
}
