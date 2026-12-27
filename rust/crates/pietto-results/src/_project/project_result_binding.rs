//! Mirror of `pietto._project.project_result_binding` (`src/pietto/_project/project_result_binding.py`, 579 lines; Pietto 191f0eed).
//!
//! Producer observations are checked against exact upstream scalar realizations.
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

use pietto_emit::_project::project_scalar_meaning::{
    _source_entry, Meaning, ScalarMeaningBundle, ScalarMeaningEntry, ScalarMeaningError, verify_law,
};
use pietto_emit::_project::project_sql_emission_ast::{OrCompiled, SQLColumn};
use pietto_emit::_project::project_sql_emission_contract::BoundField;
use pietto_emit::_project::project_sql_emission_enums as enums;
use pietto_emit::_project::project_sql_emission_inspection::{
    InspectionArtifact, InspectionColumn,
};
use pietto_emit::_project::project_sql_emission_rows::{
    Dict, Realization, declared_text, field_realization, signed_range,
};
use pietto_emit::py::{
    BoolOrStr, SQLColumnOrSQLLiteralColumn as C, SQLSelectOrSQLRowQueryOrSQLJoinQuery as Q,
    TimestampMeaningOrUUIDMeaning as Law,
};
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_project_base::_project::project_verification_scope::Proven;
use pietto_project_core::_project::model::{
    ProjectResolvedType, ProjectResolvedTypeKind, ProjectRowFieldNullability,
};
use pietto_qbir::_project::project_query_block_ir::CompiledIRField;
use pyvalue::json::Value;
use pyvalue::{PyInt, PyStr};

use crate::_project::project_result_contract::{
    PiettoResultContract, Port, Raise, ResultField, ScalarField, Shape, fail, scalar_fields,
    verify_result_contract,
};
use crate::_project::project_result_output::{
    Column, GeneralOutput, NestedOutputColumn, OutputColumn, Upward, base_of, inspect, is_port,
    request_facts, same_artifact, same_option, strict, verify_output,
};
use crate::ports::ProjectionColumn;

/// py: `_project/project_result_binding.py:25` (D71.07/S02: child rows per batch and per
/// execution; never a caller knob)
pub const MAX_CHILD_ROWS: i64 = 1 << 20;

/// py: `_project/project_result_binding.py:28` (child leaves admitted by the PostgreSQL array
/// carrier)
pub const CHILD_KINDS: &[&str] = &[
    "Int",
    "Bool",
    "Text",
    "Float",
    "Decimal",
    "Date",
    "Timestamp",
    "UUID",
];

/// py: `_project/project_result_binding.py:32`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TextObservation {
    /// None: PostgreSQL text without a declared width, as `string_agg` returns it.
    pub max_characters: Option<i64>,
    pub encoding: String,
    pub collation: String,
    pub padding: String,
    pub storage_length: Option<i64>,
    /// The labels of an `enum`, whose values are no other text.
    pub labels: Option<Vec<String>>,
}

/// py: `_project/project_result_binding.py:41`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DecimalObservation {
    pub precision: i64,
    pub scale: i64,
}

/// py: `_project/project_result_binding.py:47`
#[derive(Debug, Clone, PartialEq)]
pub struct ProducerObservation {
    pub ordinal: i64,
    pub label: String,
    pub family: String,
    pub storage: String,
    pub lower: Option<i64>,
    pub upper: Option<i64>,
    /// Protocol metadata can be unknown; it is not logical NULL authority.
    pub protocol_nullable: Option<bool>,
    pub domain: String,
    pub carrier: String,
    pub text: Option<TextObservation>,
    pub decimal: Option<DecimalObservation>,
    pub meaning: Option<Law>,
    pub fractional_seconds: Option<i64>,
}
impl ProducerObservation {
    /// The dataclass defaults: `domain="int_range"`, `carrier="int"`, the rest `None`.
    pub fn new(ordinal: i64, label: &str, family: &str, storage: &str) -> Self {
        Self {
            ordinal,
            label: label.to_owned(),
            family: family.to_owned(),
            storage: storage.to_owned(),
            lower: None,
            upper: None,
            protocol_nullable: None,
            domain: "int_range".to_owned(),
            carrier: "int".to_owned(),
            text: None,
            decimal: None,
            meaning: None,
            fractional_seconds: None,
        }
    }
}

/// The column a field binds: the plain path's `SQLColumn`, an execution projection's column, or
/// a general output's column.
#[derive(Clone)]
pub enum ProducerColumn {
    Select(Arc<SQLColumn>),
    Projection(Arc<ProjectionColumn>),
    Output(Arc<OutputColumn>),
    Nested(Arc<NestedOutputColumn>),
}
impl ProducerColumn {
    /// Python `is` (a projection column is exec's `ExecutionSourceColumn`).
    pub fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Select(a), Self::Select(b)) => Arc::ptr_eq(a, b),
            (Self::Projection(a), Self::Projection(b)) => {
                std::ptr::addr_eq(Arc::as_ptr(&a.column), Arc::as_ptr(&b.column))
            }
            (Self::Output(a), Self::Output(b)) => Arc::ptr_eq(a, b),
            (Self::Nested(a), Self::Nested(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
    /// `column.export is port`.
    fn exports(&self, port: &Port) -> bool {
        match self {
            Self::Select(c) => port.is(&c.export),
            Self::Projection(c) => c.export.as_ref().is_some_and(|e| port.is(e)),
            Self::Output(c) => is_port(&c.export, port),
            Self::Nested(c) => is_port(&c.export, port),
        }
    }
    pub fn ordinal(&self) -> i64 {
        match self {
            Self::Select(c) => c.ordinal,
            Self::Projection(c) => c.ordinal,
            Self::Output(c) => c.ordinal,
            Self::Nested(c) => c.ordinal,
        }
    }
    pub fn label(&self) -> &str {
        match self {
            Self::Select(c) => &c.label,
            Self::Projection(c) => &c.label,
            Self::Output(c) => &c.label,
            Self::Nested(c) => &c.label,
        }
    }
    /// `column.source_field` of a plain or projection column; None where Python raises
    /// AttributeError (a general output's column).
    pub fn source_field(&self) -> Option<&Arc<BoundField>> {
        match self {
            Self::Select(c) => Some(&c.source_field),
            Self::Projection(c) => Some(&c.source_field),
            Self::Output(_) | Self::Nested(_) => None,
        }
    }
}
impl From<Column> for ProducerColumn {
    fn from(column: Column) -> Self {
        match column {
            Column::Output(c) => Self::Output(c),
            Column::Nested(c) => Self::Nested(c),
        }
    }
}

/// What a producer observed of one field: a scalar leaf's observation, or a collected field's
/// `(count, children)`.
#[derive(Debug, Clone)]
pub enum Observed {
    Scalar(ProducerObservation),
    Nested(ProducerObservation, Vec<ProducerObservation>),
}

/// py: `_project/project_result_binding.py:65`
pub struct ProducerFieldBinding {
    pub field: Arc<ScalarField>,
    pub column: ProducerColumn,
    pub observation: ProducerObservation,
    pub nullable: bool,
}

/// What the Arrow value and charge laws read of one scalar leaf binding: its canonical name,
/// nullability and observation.
#[derive(Debug, Clone, Copy)]
pub struct Leaf<'a> {
    pub kind: &'a str,
    pub nullable: bool,
    pub observation: &'a ProducerObservation,
}
impl ProducerFieldBinding {
    /// `bound.field.shape.canonical.name`, `bound.nullable`, `bound.observation`.
    pub fn leaf(&self) -> Leaf<'_> {
        Leaf {
            kind: self
                .field
                .canonical()
                .map_or("", |canonical| scalar_name(canonical)),
            nullable: self.nullable,
            observation: &self.observation,
        }
    }
}

/// py: `_project/project_result_binding.py:73`
/// One collected child relation: its exact child count and scalar child leaves.
pub struct ProducerNestedBinding {
    pub field: Arc<ResultField>,
    pub column: Arc<NestedOutputColumn>,
    pub count: ProducerObservation,
    pub children: Vec<Arc<ProducerFieldBinding>>,
    pub nullable: bool,
}

/// A shared nested binding is frozen (`tests/test_results_contract.py::
/// test_nested_producer_binding_is_private_frozen_and_identity_compared`, a type-enforced row):
///
/// ```compile_fail
/// use pietto_results::_project::project_result_binding::ProducerNestedBinding;
/// fn thaw(bound: std::sync::Arc<ProducerNestedBinding>) {
///     bound.nullable = true;
/// }
/// ```
#[cfg(doctest)]
pub struct FrozenNestedBinding;

/// `ProducerFieldBinding | ProducerNestedBinding`.
#[derive(Clone)]
pub enum Bound {
    Field(Arc<ProducerFieldBinding>),
    Nested(Arc<ProducerNestedBinding>),
}
impl Bound {
    /// `bound.field`.
    pub fn field(&self) -> &Arc<ResultField> {
        match self {
            Self::Field(bound) => &bound.field,
            Self::Nested(bound) => &bound.field,
        }
    }
    /// `bound.nullable`.
    pub fn nullable(&self) -> bool {
        match self {
            Self::Field(bound) => bound.nullable,
            Self::Nested(bound) => bound.nullable,
        }
    }
}

/// py: `_project/project_result_binding.py:84`
pub struct ProducerResultBinding {
    pub contract: Arc<PiettoResultContract>,
    pub artifact: InspectionArtifact,
    pub fields: Vec<Bound>,
    pub projection: Option<Upward>,
    pub output: Option<Arc<GeneralOutput>>,
    /// It passed the complete check beside its own contract and artifact.
    pub proven: Proven,
}

/// py: `_project/project_result_binding.py:94`
pub fn _columns(
    contract: &Arc<PiettoResultContract>,
    artifact: &InspectionArtifact,
    projection: Option<&Upward>,
    output: Option<&Arc<GeneralOutput>>,
) -> Result<Vec<ProducerColumn>, Raise> {
    let from_output = |output: &Arc<GeneralOutput>| -> Result<Vec<ProducerColumn>, Raise> {
        if projection.is_some() {
            return fail("PRODUCER_ROOT");
        }
        let columns = verify_output(output, artifact, contract, output.binding.as_ref())?;
        Ok(columns.into_iter().map(Into::into).collect())
    };
    if let Some(output) = output.filter(|output| output.guarded.is_some()) {
        return from_output(output);
    }
    let view = match inspect(artifact) {
        Err(Raise::Other(raised)) if raised.class != "KeyError" => return fail("PRODUCER_ROOT"),
        view => view?,
    };
    let base = base_of(artifact)?;
    let (checked, meaning) = request_facts(&view.request);
    verify_result_contract(base.arena(), contract, &checked)?;
    if !same_option(&contract.scalar_meaning, &meaning) {
        return fail("PRODUCER_ROOT");
    }
    if let Some(output) = output {
        return from_output(output);
    }
    // Every route below reads scalar leaves: the postgres_rows path without an output and
    // bind_native_projection refuse a nested shape here, before any connection.
    scalar_fields(contract)?;
    if let Some(projection) = projection {
        let columns = projection
            .checks()
            .verify_projection(projection, artifact)?;
        return Ok(columns
            .into_iter()
            .map(|column| ProducerColumn::Projection(Arc::new(column)))
            .collect());
    }
    if !matches!(base.query(), Q::SQLSelect(_)) {
        return fail("PRODUCER_UNSUPPORTED");
    }
    view.columns
        .iter()
        .map(|column| match column {
            InspectionColumn::Select(C::SQLColumn(column)) => {
                Ok(ProducerColumn::Select(column.clone()))
            }
            _ => fail("PRODUCER_UNSUPPORTED"),
        })
        .collect()
}

/// py: `_project/project_result_binding.py:129`
pub fn bind_producer(
    contract: &Arc<PiettoResultContract>,
    artifact: &InspectionArtifact,
    observations: &[Observed],
    projection: Option<Upward>,
    output: Option<Arc<GeneralOutput>>,
) -> Result<Arc<ProducerResultBinding>, Raise> {
    let columns = _columns(contract, artifact, projection.as_ref(), output.as_ref())?;
    if observations.len() != columns.len() {
        return fail("PRODUCER_FIELDS");
    }
    let general = output.is_some();
    let mut fields = Vec::new();
    for ((field, column), observation) in
        contract.shape.fields.iter().zip(&columns).zip(observations)
    {
        fields.push(_bound(field, column, observation, general)?);
    }
    strict(contract.shape.fields.len(), columns.len())?;
    let binding = Arc::new(ProducerResultBinding {
        contract: contract.clone(),
        artifact: artifact.clone(),
        fields,
        projection,
        output,
        proven: Default::default(),
    });
    verify_producer_binding(&binding, contract, artifact)?;
    Ok(binding)
}

/// py: `_project/project_result_binding.py:144`
/// One field's binding; a nested field observes `(count, children)`.
pub fn _bound(
    field: &Arc<ResultField>,
    column: &ProducerColumn,
    observation: &Observed,
    general: bool,
) -> Result<Bound, Raise> {
    use ProjectRowFieldNullability as N;
    let nullable = if general {
        field.nullability != N::NonNull
    } else {
        field.nullability == N::Nullable
    };
    let Shape::Nested(shape) = &field.shape else {
        let Observed::Scalar(observation) = observation else {
            // shortcut: Python binds a non-observation here and refuses it PRODUCER_OBSERVATION
            // when the leaf law reaches it; refused at once. Upgrade if an executor can hand
            // a scalar leaf a collected observation.
            return fail("PRODUCER_OBSERVATION");
        };
        return Ok(Bound::Field(Arc::new(ProducerFieldBinding {
            field: field.clone(),
            column: column.clone(),
            observation: observation.clone(),
            nullable,
        })));
    };
    let (ProducerColumn::Nested(nested), Observed::Nested(count, observed)) = (column, observation)
    else {
        return fail("PRODUCER_FIELDS");
    };
    if observed.len() != nested.children.len() || nested.children.len() != shape.fields.len() {
        return fail("PRODUCER_FIELDS");
    }
    let children = shape
        .fields
        .iter()
        .zip(&nested.children)
        .zip(observed)
        .map(|((leaf, child), observation)| {
            Arc::new(ProducerFieldBinding {
                field: leaf.clone(),
                column: ProducerColumn::Output(child.clone()),
                observation: observation.clone(),
                nullable: leaf.nullability != N::NonNull,
            })
        })
        .collect();
    Ok(Bound::Nested(Arc::new(ProducerNestedBinding {
        field: field.clone(),
        column: nested.clone(),
        count: count.clone(),
        children,
        nullable,
    })))
}

/// py: `_project/project_result_binding.py:182`
/// Recheck upstream first, including a coordinated binding/Arrow corruption.
pub fn verify_producer_binding(
    binding: &ProducerResultBinding,
    contract: &Arc<PiettoResultContract>,
    artifact: &InspectionArtifact,
) -> Result<(), Raise> {
    let check = || _verify_producer_binding(binding, contract, artifact);
    if !Arc::ptr_eq(&binding.contract, contract) || !same_artifact(&binding.artifact, artifact) {
        return check();
    }
    (binding.proven).once("project_result_binding.verify_producer_binding", check)
}

fn _verify_producer_binding(
    binding: &ProducerResultBinding,
    contract: &Arc<PiettoResultContract>,
    artifact: &InspectionArtifact,
) -> Result<(), Raise> {
    let columns = _columns(
        contract,
        artifact,
        binding.projection.as_ref(),
        binding.output.as_ref(),
    )?;
    if !Arc::ptr_eq(&binding.contract, contract)
        || !same_artifact(&binding.artifact, artifact)
        || binding.fields.len() != columns.len()
    {
        return fail("PRODUCER_ROOT");
    }
    let family = base_of(artifact)?.family();
    let general = binding.output.is_some();
    let storages = _storages(family, general);
    for (ordinal, ((bound, leaf), column)) in binding
        .fields
        .iter()
        .zip(&contract.shape.fields)
        .zip(&columns)
        .enumerate()
    {
        let ordinal = ordinal as i64;
        if let Shape::Nested(_) = leaf.shape {
            _verify_nested(contract, family, &storages, ordinal, bound, leaf, column)?;
            continue;
        }
        match bound {
            Bound::Field(bound)
                if Arc::ptr_eq(&bound.field, leaf)
                    && bound.column.same(column)
                    && column.exports(&leaf.port)
                    && column.ordinal() == ordinal
                    && column.label() == leaf.label =>
            {
                leaf_law(contract, family, &storages, general, ordinal, bound, leaf)?;
            }
            _ => return fail("PRODUCER_FIELDS"),
        }
    }
    strict(binding.fields.len(), contract.shape.fields.len())
}

/// py: `_project/project_result_binding.py:216`
/// A collected field: its exact child count, then each child by the leaf law. Only an exact
/// output reaches here (`_columns`); its carrier descriptor is the output's own column, compared
/// by identity.
pub fn _verify_nested(
    contract: &PiettoResultContract,
    family: &str,
    storages: &[(&str, Vec<&str>)],
    ordinal: i64,
    bound: &Bound,
    leaf: &Arc<ResultField>,
    column: &ProducerColumn,
) -> Result<(), Raise> {
    use ProjectRowFieldNullability as N;
    let Shape::Nested(shape) = &leaf.shape else {
        unreachable!("verify_producer_binding passes a collected leaf")
    };
    let children = &shape.fields;
    let (Bound::Nested(bound), ProducerColumn::Nested(column)) = (bound, column) else {
        return fail("PRODUCER_FIELDS");
    };
    if !Arc::ptr_eq(&bound.field, leaf)
        || !Arc::ptr_eq(&bound.column, column)
        || !is_port(&column.export, &leaf.port)
        || column.ordinal != ordinal
        || column.label != leaf.label
        || bound.children.len() != column.children.len()
        || column.children.len() != children.len()
    {
        return fail("PRODUCER_FIELDS");
    }
    for child in children {
        let Some(canonical) = child.canonical() else {
            return Err(Raise::Other(Raised::new(
                "AttributeError",
                "'NestedShape' object has no attribute 'canonical'",
            )));
        };
        if !CHILD_KINDS.contains(&scalar_name(canonical)) {
            return fail("PRODUCER_UNSUPPORTED");
        }
    }
    let count = &bound.count;
    if count.lower.is_none()
        || count.upper.is_none()
        || (
            count.ordinal,
            count.label.as_str(),
            count.family.as_str(),
            count.storage.as_str(),
            count.lower,
            count.upper,
            count.domain.as_str(),
            count.carrier.as_str(),
        ) != (
            ordinal,
            leaf.label.as_str(),
            family,
            "pg_int8",
            Some(0),
            Some(MAX_CHILD_ROWS),
            "child_count",
            "int",
        )
        || count.text.is_some()
        || count.decimal.is_some()
        || count.meaning.is_some()
        || count.fractional_seconds.is_some()
        || bound.nullable != (leaf.nullability != N::NonNull)
    {
        return fail("PRODUCER_OBSERVATION");
    }
    for (k, ((child, child_leaf), child_column)) in bound
        .children
        .iter()
        .zip(children)
        .zip(&column.children)
        .enumerate()
    {
        let k = k as i64;
        if !Arc::ptr_eq(&child.field, child_leaf)
            || !child
                .column
                .same(&ProducerColumn::Output(child_column.clone()))
            || !is_port(&child_column.export, &child_leaf.port)
            || child_column.ordinal != k
            || child_column.label != child_leaf.label
        {
            return fail("PRODUCER_FIELDS");
        }
        leaf_law(contract, family, storages, true, k, child, child_leaf)?;
    }
    Ok(())
}

/// The name of a leaf's type, `Text` for an `enum`: a result carries its labels.
pub fn scalar_name(canonical: &ProjectResolvedType) -> &str {
    match canonical.kind {
        ProjectResolvedTypeKind::Enum => "Text",
        _ => canonical.name.as_str(),
    }
}

/// The labels of a shown `enum`'s domain.
pub fn text_labels(domain: &Dict) -> Option<Vec<String>> {
    match domain.get("labels")? {
        Value::Array(labels) => (labels.iter())
            .map(|label| str_of(label).map(str::to_owned))
            .collect(),
        _ => None,
    }
}

/// `meaning.law` of a reached meaning.
pub fn law_of(meaning: &Meaning) -> Law {
    meaning.law()
}

/// `_verify_leaf(contract, family, storages, general, ordinal, bound, leaf, bound.column)`: reads
/// what the law needs off the bound column (a general output's column, or the plain path's
/// `SQLColumn`).
fn leaf_law(
    contract: &PiettoResultContract,
    family: &str,
    storages: &[(&str, Vec<&str>)],
    general: bool,
    ordinal: i64,
    bound: &ProducerFieldBinding,
    leaf: &ResultField,
) -> Result<(), Raise> {
    let canonical = leaf.canonical().ok_or_else(|| {
        Raise::Other(Raised::new(
            "AttributeError",
            "'NestedShape' object has no attribute 'canonical'",
        ))
    })?;
    let (realized, decimal_fact, source) = match (&bound.column, general) {
        (ProducerColumn::Output(column), true) => (column.realization.clone(), None, None),
        (column, false) if let Some(source) = column.source_field() => (
            field_realization(source).map(|realized| enums::shown(&realized, family)),
            source
                .decimal
                .as_ref()
                .map(|fact| (fact.precision, fact.scale)),
            Some(source),
        ),
        _ => {
            return Err(Raise::Other(Raised::new(
                "AttributeError",
                "a bound column of the other path",
            )));
        }
    };
    let entry_law = || -> Result<Option<Law>, Raise> {
        let entry = match source {
            None => leaf.meaning.clone(),
            Some(source) => {
                let bundle = contract.scalar_meaning.as_deref();
                match &source.field {
                    OrCompiled::Project(field) => _source_entry(bundle, field)?,
                    OrCompiled::Compiled(field) => compiled_source_entry(bundle, field)?,
                }
                .map(Meaning::Entry)
            }
        };
        Ok(match (&entry, &leaf.meaning) {
            (Some(entry), Some(meaning)) if entry.same(meaning) => Some(law_of(entry)),
            _ => None,
        })
    };
    _verify_leaf(
        family,
        storages,
        general,
        ordinal,
        &bound.observation,
        bound.nullable,
        &leaf.label,
        canonical,
        leaf.nullability,
        realized.as_deref(),
        decimal_fact,
        &entry_law,
    )
}

/// `_source_entry(bundle, field)` of a compiled source field: the entry whose compiled source
/// port's field is `field` (emit's `_source_entry` reads plan ports only).
fn compiled_source_entry(
    bundle: Option<&ScalarMeaningBundle>,
    field: &Arc<CompiledIRField>,
) -> Result<Option<Arc<ScalarMeaningEntry>>, ScalarMeaningError> {
    let Some(bundle) = bundle else {
        return Ok(None);
    };
    let matches: Vec<_> = (bundle.entries.iter())
        .filter(
            |e| matches!(&e.source_port, OrCompiled::Compiled(p) if Arc::ptr_eq(&p.field, field)),
        )
        .collect();
    if matches.len() > 1 {
        return Err(ScalarMeaningError::new("MEANING_FIELDS"));
    }
    Ok(matches.first().map(|e| (*e).clone()))
}

/// py: `_project/project_result_binding.py:310`
/// The per-leaf law of one scalar field, top-level or a collected child, on what it reads: the
/// leaf's label, canonical type and nullability; the column's realization (`column.realization`
/// on a general output, `field_realization(column.source_field)` otherwise); off a general output
/// the column's decimal fact `(precision, scale)`; and `entry_law`, called only where Python
/// resolves the entry (a Timestamp or UUID leaf past the storage checks): the law of the leaf's
/// meaning entry when that entry exists and is `leaf.meaning` (on a general output the entry is
/// `leaf.meaning`; otherwise `_source_entry`, whose refusal propagates).
pub fn _verify_leaf(
    family: &str,
    storages: &[(&str, Vec<&str>)],
    general: bool,
    ordinal: i64,
    observation: &ProducerObservation,
    bound_nullable: bool,
    label: &str,
    canonical: &ProjectResolvedType,
    nullability: ProjectRowFieldNullability,
    realized: Option<&Realization>,
    decimal_fact: Option<(i64, i64)>,
    entry_law: &dyn Fn() -> Result<Option<Law>, Raise>,
) -> Result<(), Raise> {
    use ProjectRowFieldNullability as N;
    let unsupported = || fail("PRODUCER_UNSUPPORTED");
    let Some(realized) = realized else {
        return unsupported();
    };
    let tag = realized.tag.as_str();
    let Some((_, kinds)) = storages.iter().find(|(t, _)| *t == tag) else {
        return unsupported();
    };
    let storage_kind = realized.storage.get("kind");
    let Some(storage) = storage_kind.and_then(str_of).filter(|k| kinds.contains(k)) else {
        return unsupported();
    };
    let expected_keys: &[&str] = match tag {
        "Timestamp" | "Instant" => &["kind", "fractional_seconds"],
        "Decimal" => &["kind", "precision", "scale"],
        "Text" if storage == "my_varchar" => &["kind", "length"],
        "Bytes" if storage == "my_varbinary" => &["kind", "length"],
        _ => &["kind"],
    };
    let nullable_known = match &realized.nullable {
        BoolOrStr::Bool(_) => true,
        BoolOrStr::Str(text) => general && text == "unknown",
    };
    let known = match canonical.kind {
        ProjectResolvedTypeKind::Builtin => true,
        ProjectResolvedTypeKind::Enum => text_labels(&realized.domain).is_some(),
        _ => false,
    };
    if !known
        || scalar_name(canonical) != tag
        || !same_keys(&realized.storage, expected_keys)
        || !nullable_known
        || !(matches!(nullability, N::Nullable | N::NonNull)
            || (general && nullability == N::Unknown))
    {
        return unsupported();
    }
    let nullable = if general {
        nullability != N::NonNull
    } else {
        nullability == N::Nullable
    };
    let domain_error = || fail("PRODUCER_DOMAIN");
    let d = &realized.domain;
    let (mut lower, mut upper) = (None, None);
    let mut text = None;
    let mut decimal = None;
    let mut meaning = None;
    let mut fractional_seconds = None;
    let (domain, carrier);
    match tag {
        "Int" => {
            if !same_keys(d, &["kind", "min", "max"])
                || d.get("kind").and_then(str_of) != Some("int_range")
            {
                return domain_error();
            }
            let (low, high) = (py_int(&d["min"])?, py_int(&d["max"])?);
            match signed_range(&realized.storage) {
                Some((min, max))
                    if i128::from(min) <= low && low <= high && high <= i128::from(max) => {}
                _ => return domain_error(),
            }
            (lower, upper) = (Some(low as i64), Some(high as i64));
            (domain, carrier) = ("int_range", "int");
        }
        "Bool" => {
            if !dict_is(d, &[("kind", s("bool01"))]) {
                return domain_error();
            }
            (domain, carrier) = (
                "bool01",
                if family == "postgres" {
                    "bool"
                } else {
                    "int01"
                },
            );
        }
        "Text" => {
            let profile = if family == "postgres" {
                "postgres"
            } else {
                "mysql"
            };
            let named = |key| d.get(key).and_then(str_of).unwrap_or_default().into();
            let maximum = d.get("max_characters").and_then(int_of);
            // A template's width also reads null until a binding fixes it.
            let unbounded = storage == "pg_text"
                && !realized.binding
                && d.get("max_characters") == Some(&Value::Null);
            let length = realized.storage.get("length");
            let mut keys = vec!["kind", "max_characters", "encoding", "collation", "padding"];
            keys.extend((canonical.kind == ProjectResolvedTypeKind::Enum).then_some("labels"));
            if !same_keys(d, &keys) || d.get("kind").and_then(str_of) != Some("text")
                || !(unbounded || maximum.is_some_and(|m| m >= 0))
                // A column's own collation decides no value: SQL that compares writes the binary one.
                || !declared_text(profile, d)
                || (storage == "my_varchar"
                    && !length
                        .and_then(int_of)
                        .is_some_and(|l| maximum.is_some_and(|m| m <= l) && l <= 16383))
            {
                return domain_error();
            }
            text = Some(TextObservation {
                // No text reaches a width past an i64, so the reader observes none there.
                max_characters: maximum.and_then(|m| i64::try_from(m).ok()),
                encoding: named("encoding"),
                collation: named("collation"),
                padding: named("padding"),
                storage_length: length.and_then(int_of).map(|l| l as i64),
                labels: text_labels(d),
            });
            (domain, carrier) = ("text", "str");
        }
        "Decimal" => {
            let (precision, scale) = if general {
                (
                    d.get("precision").and_then(int_of),
                    d.get("scale").and_then(int_of),
                )
            } else {
                (
                    decimal_fact.map(|f| i128::from(f.0)),
                    decimal_fact.map(|f| i128::from(f.1)),
                )
            };
            let (Some(precision), Some(scale)) = (precision, scale) else {
                return domain_error();
            };
            let int_at = |v: &Dict, k: &str| v.get(k).and_then(int_of);
            if !(1..=65).contains(&precision)
                || !(0..=precision).contains(&scale)
                || (family == "duckdb" && precision > 38)
                || (family == "mysql" && scale > 30)
                || !dict_is(
                    d,
                    &[
                        ("kind", s("decimal")),
                        ("precision", int(precision)),
                        ("scale", int(scale)),
                    ],
                )
                || [&realized.storage, d]
                    .iter()
                    .any(|v| int_at(v, "precision").is_none() || int_at(v, "scale").is_none())
                || (
                    int_at(&realized.storage, "precision"),
                    int_at(&realized.storage, "scale"),
                ) != (Some(precision), Some(scale))
            {
                return domain_error();
            }
            decimal = Some(DecimalObservation {
                precision: precision as i64,
                scale: scale as i64,
            });
            (domain, carrier) = ("decimal", "decimal");
        }
        "Bytes" | "Json" => {
            if storage == "my_varbinary" {
                let Some(n @ 1..=65535) = realized.storage.get("length").and_then(int_of) else {
                    return domain_error();
                };
                upper = Some(n as i64);
            } else if storage == "my_blob" {
                upper = Some(65535);
            }
            (domain, carrier) = if tag == "Bytes" {
                ("bytes", "bytes")
            } else {
                ("json", "str")
            };
            if !dict_is(d, &[("kind", s(domain))]) {
                return domain_error();
            }
        }
        "Date" => {
            if !dict_is(d, &[("kind", s("date"))]) {
                return domain_error();
            }
            (domain, carrier) = ("date", "date");
        }
        // The type itself says UTC: no source has to.
        "Instant" => {
            let fraction = realized.storage.get("fractional_seconds").and_then(int_of);
            if !dict_is(d, &[("kind", s("instant"))]) || fraction != Some(6) {
                return domain_error();
            }
            (domain, carrier) = ("instant", "datetime");
            fractional_seconds = Some(6);
        }
        "Duration" => {
            if !dict_is(d, &[("kind", s("duration")), ("unit", s("microsecond"))]) {
                return domain_error();
            }
            (domain, carrier) = ("duration", "int");
        }
        "Timestamp" | "UUID" => {
            let Some(law) = entry_law()? else {
                return domain_error();
            };
            meaning = Some(law);
            if tag == "Timestamp" {
                let fraction = realized.storage.get("fractional_seconds");
                if !dict_is(d, &[("kind", s("timestamp"))])
                    || !matches!(fraction, Some(Value::Int(_)))
                    || fraction.and_then(int_of) != Some(6)
                {
                    return domain_error();
                }
                (domain, carrier) = ("timestamp", "datetime");
                fractional_seconds = Some(6);
            } else {
                if !dict_is(d, &[("kind", s("uuid")), ("encoding", s("standard_bytes"))]) {
                    return domain_error();
                }
                (domain, carrier) = (
                    "uuid",
                    if family == "postgres" {
                        "uuid"
                    } else {
                        "bytes16"
                    },
                );
            }
        }
        _ => {
            if !dict_is(d, &[("kind", s("finite_float")), ("format", s("binary64"))])
                && !(general && dict_is(d, &[("kind", s("float64"))]))
            {
                return domain_error();
            }
            (domain, carrier) = ("finite_float", "float");
        }
    }
    let realized_nullable = match realized.nullable {
        BoolOrStr::Bool(flag) => Some(flag),
        BoolOrStr::Str(_) => None,
    };
    if realized_nullable != Some(nullable) && !(general && nullability == N::Unknown) {
        return domain_error();
    }
    let o = observation;
    if o.ordinal != ordinal
        || o.label != label
        || o.family != family
        || o.storage != storage
        || o.domain != domain
        || o.carrier != carrier
        || (o.lower, o.upper) != (lower, upper)
        || o.text != text
        || o.decimal != decimal
        || o.meaning != meaning
        || o.fractional_seconds != fractional_seconds
        || bound_nullable != nullable
    {
        return fail("PRODUCER_OBSERVATION");
    }
    if let Some(law) = &o.meaning
        && verify_law(law, tag).is_err()
    {
        return fail("PRODUCER_OBSERVATION");
    }
    Ok(())
}

fn s(text: &str) -> Value {
    Value::Str(PyStr::from(text))
}

fn int(value: i128) -> Value {
    Value::Int(PyInt::from(value))
}

/// The text of a `str` value.
fn str_of(value: &Value) -> Option<&str> {
    match value {
        Value::Str(text) => text.as_str(),
        _ => None,
    }
}

/// The value of an exact `int` (`type(v) is int`; `bool` is not).
fn int_of(value: &Value) -> Option<i128> {
    match value {
        Value::Int(int) => int.decimal_unlimited().parse().ok(),
        _ => None,
    }
}

/// `int(v)` of a domain bound: an int, a bool or an integer text.
fn py_int(value: &Value) -> Result<i128, Raise> {
    let invalid = |class: &'static str| Raise::Other(Raised::new(class, "int()"));
    match value {
        Value::Int(_) => int_of(value).ok_or_else(|| invalid("OverflowError")),
        Value::Bool(flag) => Ok(i128::from(*flag)),
        Value::Str(text) => text
            .as_str()
            .and_then(|t| t.trim().replace('_', "").parse().ok())
            .ok_or_else(|| invalid("ValueError")),
        Value::Float(float) if float.is_finite() => Ok(float.trunc() as i128),
        Value::Float(_) => Err(invalid("ValueError")),
        _ => Err(invalid("TypeError")),
    }
}

/// `set(d) == set(keys)`.
fn same_keys(d: &Dict, keys: &[&str]) -> bool {
    d.len() == keys.len() && keys.iter().all(|k| d.contains_key(*k))
}

/// `a == b` of two realization dicts (Python's equality: `1 == True`, `1 == 1.0`).
pub(crate) fn py_dict_eq(a: &Dict, b: &Dict) -> bool {
    a.len() == b.len() && a.iter().all(|(k, v)| b.get(k).is_some_and(|w| py_eq(v, w)))
}

/// `d == dict(pairs)` (Python's equality: `1 == True`, `1 == 1.0`).
fn dict_is(d: &Dict, pairs: &[(&str, Value)]) -> bool {
    same_keys(d, &pairs.iter().map(|(k, _)| *k).collect::<Vec<_>>())
        && pairs.iter().all(|(k, v)| py_eq(&d[*k], v))
}

fn py_eq(a: &Value, b: &Value) -> bool {
    let number = |v: &Value| match v {
        Value::Bool(flag) => Some(f64::from(u8::from(*flag))),
        Value::Int(_) => int_of(v).map(|i| i as f64),
        Value::Float(f) => Some(*f),
        _ => None,
    };
    match (number(a), number(b)) {
        (Some(x), Some(y)) => {
            x == y && (int_of(a).is_none() || int_of(b).is_none() || int_of(a) == int_of(b))
        }
        _ => a == b,
    }
}

/// py: `_project/project_result_binding.py:537`
/// The closed storage kinds of each scalar tag on one target family (`{}` for another family).
pub fn _storages(family: &str, general: bool) -> Vec<(&'static str, Vec<&'static str>)> {
    let table: &[(&str, &[&str])] = match family {
        "postgres" => &[
            ("Int", &["pg_int2", "pg_int4", "pg_int8"]),
            ("Bool", &["pg_bool"]),
            ("Float", &["pg_float8"]),
            ("Text", &["pg_text"]),
            ("Decimal", &["pg_numeric"]),
            ("Date", &["pg_date"]),
            ("Timestamp", &["pg_timestamp"]),
            ("Duration", &["pg_int8"]),
            ("Instant", &["pg_timestamptz"]),
            ("UUID", &["pg_uuid"]),
            ("Bytes", &["pg_bytea"]),
            ("Json", &["pg_json", "pg_jsonb"]),
        ],
        "mysql" => &[
            ("Int", &["my_smallint", "my_int", "my_bigint"]),
            ("Bool", &["my_bool01"]),
            ("Float", &["my_double"]),
            ("Text", &["my_varchar"]),
            ("Decimal", &["my_decimal"]),
            ("Date", &["my_date"]),
            ("Timestamp", &["my_datetime"]),
            ("Instant", &["my_datetime"]),
            ("Duration", &[]),
            ("UUID", &["my_uuid_bytes"]),
            ("Bytes", &["my_blob", "my_varbinary"]),
            ("Json", &["my_json"]),
        ],
        // D79.04: the duckdb_arrow route's kinds; project_duckdb_result gives each its Arrow type.
        "duckdb" => &[
            ("Int", &["arrow_int64"]),
            ("Bool", &["arrow_bool"]),
            ("Float", &["arrow_float64"]),
            ("Text", &["arrow_string"]),
            ("Bytes", &["arrow_binary"]),
            ("UUID", &["arrow_uuid_fixed_size_binary_16"]),
            ("Json", &["arrow_json_utf8"]),
            ("Decimal", &["arrow_decimal128"]),
            ("Date", &["arrow_date32"]),
            ("Timestamp", &["arrow_timestamp_us"]),
            ("Instant", &["arrow_timestamp_us_utc"]),
            ("Duration", &["arrow_int64"]),
        ],
        _ => &[],
    };
    let widened = |tag: &str| match (general && family == "mysql", tag) {
        (true, "Int" | "Duration") => Some("my_signed_int"),
        (true, "Bool") => Some("my_signed_bool"),
        (true, "Text") => Some("my_utf8mb4_text"),
        _ => None,
    };
    table
        .iter()
        .map(|(tag, kinds)| {
            let mut kinds = kinds.to_vec();
            kinds.extend(widened(tag));
            (*tag, kinds)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn storages_widen_only_general_mysql() {
        let general = _storages("mysql", true);
        assert_eq!(
            general[0],
            (
                "Int",
                vec!["my_smallint", "my_int", "my_bigint", "my_signed_int"]
            )
        );
        assert_eq!(general[1], ("Bool", vec!["my_bool01", "my_signed_bool"]));
        assert!(general.contains(&("Duration", vec!["my_signed_int"])));
        assert_eq!(general[3], ("Text", vec!["my_varchar", "my_utf8mb4_text"]));
        assert_eq!(_storages("mysql", false)[0].1.len(), 3);
        assert_eq!(
            _storages("postgres", true)[0].1,
            vec!["pg_int2", "pg_int4", "pg_int8"]
        );
        let duckdb = _storages("duckdb", false);
        assert!(duckdb.contains(&("Bytes", vec!["arrow_binary"])));
        assert!(duckdb.contains(&("Json", vec!["arrow_json_utf8"])));
        assert!(_storages("sqlite", true).is_empty());
    }
}
