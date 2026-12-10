//! Mirror of `pietto.semantic.extension_catalog_pure_boundary`: the private
//! total pure boundary for extension-catalog canonical values.
//!
//! Python encodes `str` payloads with strict UTF-8, so a lone surrogate
//! raises `UnicodeEncodeError` out of the evaluation; the Rust functions
//! return that as a [`PyError`] with CPython's text.

use std::collections::HashMap;

use pyvalue::codec::{Errors, encode_utf8};
use pyvalue::{PyError, PyStr};

use crate::text::is;

pub const EXTENSION_CATALOG_PURE_FORMAT_MARKER: &str = "pietto.extension-catalog.v1";
pub const EXTENSION_CATALOG_PURE_MAX_INTEGER: i128 = (1 << 63) - 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ExtensionCatalogPureTag {
    Absent,
    Boolean,
    Integer,
    Text,
    Enumeration,
    Tuple,
    Record,
    Unknown,
}

impl ExtensionCatalogPureTag {
    /// The `StrEnum` value.
    #[must_use]
    pub const fn value(self) -> &'static str {
        match self {
            Self::Absent => "n",
            Self::Boolean => "b",
            Self::Integer => "i",
            Self::Text => "s",
            Self::Enumeration => "e",
            Self::Tuple => "t",
            Self::Record => "d",
            Self::Unknown => "?",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ExtensionCatalogPureStatus {
    Ok,
    MissingRoot,
    UnknownFormatMarker,
    UnknownValueTag,
    ValueShapeMismatch,
    IntegerOutOfRange,
    UnknownEnumeration,
    RecordSchemaMismatch,
    MissingRequiredSection,
    SectionOrderViolation,
    OrdinalSequenceViolation,
    ChildCountMismatch,
    InconsistentFamilyIdentity,
    InconsistentEntryGroup,
    InconsistentCompletenessLink,
    TrailingItem,
}

impl ExtensionCatalogPureStatus {
    /// The `StrEnum` value.
    #[must_use]
    pub const fn value(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::MissingRoot => "missing_root",
            Self::UnknownFormatMarker => "unknown_format_marker",
            Self::UnknownValueTag => "unknown_value_tag",
            Self::ValueShapeMismatch => "value_shape_mismatch",
            Self::IntegerOutOfRange => "integer_out_of_range",
            Self::UnknownEnumeration => "unknown_enumeration",
            Self::RecordSchemaMismatch => "record_schema_mismatch",
            Self::MissingRequiredSection => "missing_required_section",
            Self::SectionOrderViolation => "section_order_violation",
            Self::OrdinalSequenceViolation => "ordinal_sequence_violation",
            Self::ChildCountMismatch => "child_count_mismatch",
            Self::InconsistentFamilyIdentity => "inconsistent_family_identity",
            Self::InconsistentEntryGroup => "inconsistent_entry_group",
            Self::InconsistentCompletenessLink => "inconsistent_completeness_link",
            Self::TrailingItem => "trailing_item",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ExtensionCatalogPureField {
    pub key: PyStr,
    pub value: ExtensionCatalogPureValue,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ExtensionCatalogPureValue {
    pub tag: ExtensionCatalogPureTag,
    pub text: Option<PyStr>,
    pub integer: Option<i128>,
    pub boolean: Option<bool>,
    pub enum_type: Option<PyStr>,
    pub enum_value: Option<PyStr>,
    pub items: Vec<ExtensionCatalogPureValue>,
    pub record_kind: Option<PyStr>,
    pub fields: Vec<ExtensionCatalogPureField>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ExtensionCatalogPureDocument {
    pub root: Option<ExtensionCatalogPureValue>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ExtensionCatalogPureOutcome {
    pub status: ExtensionCatalogPureStatus,
    pub canonical_bytes: Option<Vec<u8>>,
    pub item_position: Option<usize>,
    pub field_position: Option<usize>,
}

impl ExtensionCatalogPureOutcome {
    /// py: `extension_catalog_pure_boundary.py`, `ExtensionCatalogPureOutcome.__post_init__` (the type checks are type-enforced).
    pub fn __post_init__(&self) -> Result<(), pyvalue::PyError> {
        let fail = |message: &str| {
            Err(pyvalue::PyError { kind: pyvalue::PyErrorKind::ValueError, message: message.to_owned() })
        };
        if self.status == ExtensionCatalogPureStatus::Ok {
            if self.canonical_bytes.is_none() {
                return fail("Accepted catalog outcomes require canonical bytes");
            }
            if self.item_position.is_some() || self.field_position.is_some() {
                return fail("Accepted catalog outcomes carry no coordinates");
            }
        } else if self.canonical_bytes.is_some() {
            return fail("Rejected catalog outcomes carry no canonical bytes");
        } else if self.field_position.is_some() && self.item_position.is_none() {
            return fail("Catalog field coordinates require an item coordinate");
        }
        Ok(())
    }
}

pub const EXTENSION_CATALOG_PURE_ABSENT: ExtensionCatalogPureValue = ExtensionCatalogPureValue {
    tag: ExtensionCatalogPureTag::Absent,
    text: None,
    integer: None,
    boolean: None,
    enum_type: None,
    enum_value: None,
    items: Vec::new(),
    record_kind: None,
    fields: Vec::new(),
};

#[must_use]
pub fn extension_catalog_pure_boolean(value: bool) -> ExtensionCatalogPureValue {
    ExtensionCatalogPureValue {
        tag: ExtensionCatalogPureTag::Boolean,
        boolean: Some(value),
        ..EXTENSION_CATALOG_PURE_ABSENT
    }
}

#[must_use]
pub fn extension_catalog_pure_integer(value: i128) -> ExtensionCatalogPureValue {
    ExtensionCatalogPureValue {
        tag: ExtensionCatalogPureTag::Integer,
        integer: Some(value),
        ..EXTENSION_CATALOG_PURE_ABSENT
    }
}

#[must_use]
pub fn extension_catalog_pure_text(value: PyStr) -> ExtensionCatalogPureValue {
    ExtensionCatalogPureValue { tag: ExtensionCatalogPureTag::Text, text: Some(value), ..EXTENSION_CATALOG_PURE_ABSENT }
}

#[must_use]
pub fn extension_catalog_pure_enumeration(enum_type: PyStr, enum_value: PyStr) -> ExtensionCatalogPureValue {
    ExtensionCatalogPureValue {
        tag: ExtensionCatalogPureTag::Enumeration,
        enum_type: Some(enum_type),
        enum_value: Some(enum_value),
        ..EXTENSION_CATALOG_PURE_ABSENT
    }
}

#[must_use]
pub fn extension_catalog_pure_tuple(items: Vec<ExtensionCatalogPureValue>) -> ExtensionCatalogPureValue {
    ExtensionCatalogPureValue { tag: ExtensionCatalogPureTag::Tuple, items, ..EXTENSION_CATALOG_PURE_ABSENT }
}

#[must_use]
pub fn extension_catalog_pure_record(
    record_kind: PyStr,
    fields: Vec<(PyStr, ExtensionCatalogPureValue)>,
) -> ExtensionCatalogPureValue {
    ExtensionCatalogPureValue {
        tag: ExtensionCatalogPureTag::Record,
        record_kind: Some(record_kind),
        fields: fields.into_iter().map(|(key, value)| ExtensionCatalogPureField { key, value }).collect(),
        ..EXTENSION_CATALOG_PURE_ABSENT
    }
}

const RECORD_FIELDS: &[(&str, &[&str])] = &[
    ("ExtensionCatalogIdentity", &["namespace", "name"]),
    ("ExtensionCatalogReference", &["identity", "release"]),
    ("ExtensionCatalogTarget", &["database_family", "database_release", "extension_identity", "extension_release"]),
    ("ExtensionCatalogSourceProvenance", &["source_authority", "source_revision", "source_locator", "curation"]),
    ("ExtensionCatalogSourceOccurrence", &["owner", "position", "provenance"]),
    ("ExtensionCatalogMetadata", &["schema_version", "catalog", "target", "source_occurrences"]),
    ("LogicalTypeIdentity", &["name", "kind"]),
    ("ExtensionCatalogTypeReference", &["kind", "logical_type", "physical_name", "extension_identity"]),
    ("PostgreSQLCallableIdentity", &["sql_name", "input_types"]),
    ("PostgreSQLOperatorIdentity", &["operator_name", "arity", "operand_types"]),
    ("PostgreSQLCastIdentity", &["source_type", "target_type"]),
    ("ExtensionCatalogDeclarationTypeUse", &["kind", "exact_type", "source_spelling", "unmodeled_reasons"]),
    ("ExtensionCatalogEntryEvidence", &["matchability", "exposure", "unmodeled_reasons", "source_positions"]),
    ("PostgreSQLCallableDeclaration", &["sql_name", "input_types", "identity"]),
    ("ExtensionNativeTypeCatalogEntry", &["type_identity", "logical_mapping", "evidence"]),
    (
        "ExtensionScalarFunctionCatalogEntry",
        &[
            "declaration",
            "result_type",
            "null_call_behavior",
            "volatility",
            "parallel_safety",
            "has_default_arguments",
            "is_variadic",
            "returns_set",
            "has_polymorphic_or_pseudo_types",
            "evidence",
        ],
    ),
    (
        "ExtensionAggregateCatalogEntry",
        &["kind", "declaration", "result_type", "parallel_safety", "has_direct_arguments", "is_variadic", "evidence"],
    ),
    (
        "ExtensionOperatorCatalogEntry",
        &["operator_name", "arity", "operand_types", "identity", "result_type", "evidence"],
    ),
    ("ExtensionCastCatalogEntry", &["source_type", "target_type", "identity", "context", "method", "evidence"]),
    ("ExtensionCatalogLookupScope", &["family", "identity"]),
    ("ExtensionCatalogCompletenessClaim", &["scope", "kind", "source_positions"]),
    ("ExtensionCatalogExactEntryGroup", &["scope", "state", "entries"]),
    ("ExtensionCatalogCompletenessGroup", &["scope", "state", "claims"]),
];

/// `EXTENSION_CATALOG_PURE_RECORD_KINDS`.
pub fn extension_catalog_pure_record_kinds() -> impl Iterator<Item = &'static str> {
    RECORD_FIELDS.iter().map(|(kind, _)| *kind)
}

const ENUMERATIONS: &[(&str, &[&str])] = &[
    ("ExtensionCatalogSchemaVersion", &["pietto.extension-catalog.v1", "pietto.extension-catalog.invalid"]),
    ("TypeKind", &["builtin", "enum", "shape"]),
    ("ExtensionCatalogTypeReferenceKind", &["pietto_logical", "postgres_builtin", "extension_native"]),
    ("PostgreSQLOperatorArity", &["unary", "binary"]),
    ("ExtensionCatalogDeclarationTypeUseKind", &["exact", "unmodeled"]),
    (
        "ExtensionCatalogUnmodeledReason",
        &[
            "unsupported_type_form",
            "default_arguments",
            "variadic_arguments",
            "polymorphic_or_pseudo_type",
            "set_returning",
            "table_or_composite_return",
            "ordered_set_or_hypothetical_set_aggregate",
            "direct_arguments",
        ],
    ),
    ("ExtensionCatalogMatchability", &["exact_matchable", "cataloged_unmodeled"]),
    ("ExtensionCatalogExposure", &["direct_sql_surface", "implementation_support", "unclassified"]),
    ("PostgreSQLNullCallBehavior", &["unknown", "called_on_null_input", "strict"]),
    ("PostgreSQLVolatility", &["unknown", "immutable", "stable", "volatile"]),
    ("PostgreSQLParallelSafety", &["unknown", "unsafe", "restricted", "safe"]),
    ("PostgreSQLAggregateKind", &["ordinary", "ordered_set", "hypothetical_set"]),
    ("PostgreSQLCastContext", &["unknown", "explicit_only", "assignment", "implicit"]),
    ("PostgreSQLCastMethod", &["unknown", "function", "binary", "inout"]),
    ("ExtensionCatalogEntryFamily", &["native_type", "scalar_function", "aggregate", "operator", "cast"]),
    ("ExtensionCatalogCompletenessClaimKind", &["complete", "incomplete"]),
    ("ExtensionCatalogExactEntryGroupState", &["unique", "consistent_duplicate", "evidence_conflict"]),
    ("ExtensionCatalogCompletenessState", &["complete", "incomplete", "conflict"]),
];

const ENTRY_KINDS: &[&str] = &[
    "ExtensionNativeTypeCatalogEntry",
    "ExtensionScalarFunctionCatalogEntry",
    "ExtensionAggregateCatalogEntry",
    "ExtensionOperatorCatalogEntry",
    "ExtensionCastCatalogEntry",
];
const FAMILY_IDENTITY_KIND: &[(&str, &str)] = &[
    ("native_type", "ExtensionCatalogTypeReference"),
    ("scalar_function", "PostgreSQLCallableIdentity"),
    ("aggregate", "PostgreSQLCallableIdentity"),
    ("operator", "PostgreSQLOperatorIdentity"),
    ("cast", "PostgreSQLCastIdentity"),
];
const ENTRY_FAMILY: &[(&str, &str)] = &[
    ("ExtensionNativeTypeCatalogEntry", "native_type"),
    ("ExtensionScalarFunctionCatalogEntry", "scalar_function"),
    ("ExtensionAggregateCatalogEntry", "aggregate"),
    ("ExtensionOperatorCatalogEntry", "operator"),
    ("ExtensionCastCatalogEntry", "cast"),
];

fn lookup<T: Copy>(table: &[(&str, T)], key: &PyStr) -> Option<T> {
    table.iter().find(|(name, _)| is(key, name)).map(|(_, value)| *value)
}

fn reject(
    status: ExtensionCatalogPureStatus,
    item_position: Option<usize>,
    field_position: Option<usize>,
) -> ExtensionCatalogPureOutcome {
    ExtensionCatalogPureOutcome { status, canonical_bytes: None, item_position, field_position }
}

fn frame(out: &mut Vec<u8>, payload: &[u8]) {
    out.extend_from_slice(&(payload.len() as u64).to_be_bytes());
    out.extend_from_slice(payload);
}

fn utf8(text: Option<&PyStr>) -> Result<Vec<u8>, PyError> {
    encode_utf8(text.expect("an encoded value carries its payload"), Errors::Strict)
}

/// `encode_extension_catalog_pure_value`.
///
/// # Errors
/// The `UnicodeEncodeError` Python raises for a lone surrogate, or its
/// `ValueError` for the unknown tag.
pub fn encode_extension_catalog_pure_value(value: &ExtensionCatalogPureValue) -> Result<Vec<u8>, PyError> {
    let mut out = Vec::new();
    encode_into(&mut out, value)?;
    Ok(out)
}

fn encode_into(out: &mut Vec<u8>, value: &ExtensionCatalogPureValue) -> Result<(), PyError> {
    match value.tag {
        ExtensionCatalogPureTag::Absent => out.push(b'n'),
        ExtensionCatalogPureTag::Boolean => {
            out.extend_from_slice(if value.boolean.expect("a boolean payload") { b"b1" } else { b"b0" });
        }
        ExtensionCatalogPureTag::Integer => {
            out.push(b'i');
            frame(out, value.integer.expect("an integer payload").to_string().as_bytes());
        }
        ExtensionCatalogPureTag::Text => {
            out.push(b's');
            frame(out, &utf8(value.text.as_ref())?);
        }
        ExtensionCatalogPureTag::Enumeration => {
            let enum_type = utf8(value.enum_type.as_ref())?;
            let enum_value = utf8(value.enum_value.as_ref())?;
            out.push(b'e');
            frame(out, &enum_type);
            frame(out, &enum_value);
        }
        ExtensionCatalogPureTag::Tuple => {
            out.push(b't');
            out.extend_from_slice(&(value.items.len() as u64).to_be_bytes());
            for item in &value.items {
                frame(out, &encode_extension_catalog_pure_value(item)?);
            }
        }
        ExtensionCatalogPureTag::Record => {
            let kind = utf8(value.record_kind.as_ref())?;
            out.push(b'd');
            frame(out, &kind);
            out.extend_from_slice(&(value.fields.len() as u64).to_be_bytes());
            for item in &value.fields {
                frame(out, &encode_utf8(&item.key, Errors::Strict)?);
                frame(out, &encode_extension_catalog_pure_value(&item.value)?);
            }
        }
        ExtensionCatalogPureTag::Unknown => {
            return Err(PyError {
                kind: pyvalue::PyErrorKind::ValueError,
                message: "Unknown catalog pure tag cannot be encoded".to_owned(),
            });
        }
    }
    Ok(())
}

fn shape_status(value: &ExtensionCatalogPureValue) -> Option<ExtensionCatalogPureStatus> {
    use ExtensionCatalogPureStatus as S;
    use ExtensionCatalogPureTag as T;
    let v = value;
    let no_labels = v.enum_type.is_none() && v.enum_value.is_none() && v.record_kind.is_none();
    let valid = match v.tag {
        T::Unknown => return Some(S::UnknownValueTag),
        T::Absent => {
            v.text.is_none()
                && v.integer.is_none()
                && v.boolean.is_none()
                && no_labels
                && v.items.is_empty()
                && v.fields.is_empty()
        }
        T::Boolean => {
            v.boolean.is_some()
                && v.text.is_none()
                && v.integer.is_none()
                && no_labels
                && v.items.is_empty()
                && v.fields.is_empty()
        }
        T::Integer => {
            let valid = v.integer.is_some()
                && v.text.is_none()
                && v.boolean.is_none()
                && no_labels
                && v.items.is_empty()
                && v.fields.is_empty();
            if !valid {
                return Some(S::ValueShapeMismatch);
            }
            return v
                .integer
                .filter(|i| (0..=EXTENSION_CATALOG_PURE_MAX_INTEGER).contains(i))
                .is_none()
                .then_some(S::IntegerOutOfRange);
        }
        T::Text => {
            v.text.is_some()
                && v.integer.is_none()
                && v.boolean.is_none()
                && no_labels
                && v.items.is_empty()
                && v.fields.is_empty()
        }
        T::Enumeration => {
            let (Some(enum_type), Some(enum_value)) = (&v.enum_type, &v.enum_value) else {
                return Some(S::ValueShapeMismatch);
            };
            if !(v.text.is_none()
                && v.integer.is_none()
                && v.boolean.is_none()
                && v.record_kind.is_none()
                && v.items.is_empty()
                && v.fields.is_empty())
            {
                return Some(S::ValueShapeMismatch);
            }
            let known = lookup(ENUMERATIONS, enum_type).is_some_and(|words| words.iter().any(|w| is(enum_value, w)));
            return (!known).then_some(S::UnknownEnumeration);
        }
        T::Tuple => v.text.is_none() && v.integer.is_none() && v.boolean.is_none() && no_labels && v.fields.is_empty(),
        T::Record => {
            v.record_kind.is_some()
                && v.text.is_none()
                && v.integer.is_none()
                && v.boolean.is_none()
                && v.enum_type.is_none()
                && v.enum_value.is_none()
                && v.items.is_empty()
        }
    };
    (!valid).then_some(S::ValueShapeMismatch)
}

fn validate_tree(value: &ExtensionCatalogPureValue, position: &mut usize) -> Option<ExtensionCatalogPureOutcome> {
    let item_position = *position;
    *position += 1;
    if let Some(status) = shape_status(value) {
        return Some(reject(status, Some(item_position), None));
    }
    let record = value.tag == ExtensionCatalogPureTag::Record;
    let children: Vec<&ExtensionCatalogPureValue> = if record {
        let expected = value.record_kind.as_ref().and_then(|kind| lookup(RECORD_FIELDS, kind));
        let matches = expected.is_some_and(|keys| {
            keys.len() == value.fields.len() && keys.iter().zip(&value.fields).all(|(key, field)| is(&field.key, key))
        });
        if !matches {
            return Some(reject(ExtensionCatalogPureStatus::RecordSchemaMismatch, Some(item_position), None));
        }
        value.fields.iter().map(|field| &field.value).collect()
    } else {
        value.items.iter().collect()
    };
    for (field_position, child) in children.into_iter().enumerate() {
        if let Some(outcome) = validate_tree(child, position) {
            if outcome.field_position.is_none() {
                return Some(reject(outcome.status, outcome.item_position, record.then_some(field_position)));
            }
            return Some(outcome);
        }
    }
    None
}

/// Why the relation walk stopped early: Python's caught lookup failure
/// (`IndexError`, `KeyError`, `StopIteration`) or an escaping exception.
enum Stop {
    Missing,
    Raise(PyError),
}

impl From<PyError> for Stop {
    fn from(error: PyError) -> Self {
        Self::Raise(error)
    }
}

type Step<T> = Result<T, Stop>;

/// `_field`: `next(...)`, whose `StopIteration` the evaluator catches.
fn field<'a>(record: &'a ExtensionCatalogPureValue, key: &str) -> Step<&'a ExtensionCatalogPureValue> {
    record.fields.iter().find(|field| is(&field.key, key)).map(|field| &field.value).ok_or(Stop::Missing)
}

fn text(value: &ExtensionCatalogPureValue) -> Option<&PyStr> {
    if value.tag == ExtensionCatalogPureTag::Text { value.text.as_ref() } else { None }
}

fn integer(value: &ExtensionCatalogPureValue) -> Option<i128> {
    if value.tag == ExtensionCatalogPureTag::Integer { value.integer } else { None }
}

fn enumeration(value: &ExtensionCatalogPureValue) -> Option<&PyStr> {
    if value.tag == ExtensionCatalogPureTag::Enumeration { value.enum_value.as_ref() } else { None }
}

fn record_kind(value: &ExtensionCatalogPureValue) -> Option<&PyStr> {
    if value.tag == ExtensionCatalogPureTag::Record { value.record_kind.as_ref() } else { None }
}

fn kind_is(value: &ExtensionCatalogPureValue, kinds: &[&str]) -> bool {
    record_kind(value).is_some_and(|kind| kinds.iter().any(|k| is(kind, k)))
}

fn opt_is(text: Option<&PyStr>, literal: &str) -> bool {
    text.is_some_and(|text| is(text, literal))
}

fn positions_in_range(values: &ExtensionCatalogPureValue, upper_bound: usize) -> bool {
    values.tag == ExtensionCatalogPureTag::Tuple
        && values
            .items
            .iter()
            .all(|item| integer(item).is_some_and(|p| p < i128::try_from(upper_bound).unwrap_or(i128::MAX)))
}

fn scope_parts(scope: &ExtensionCatalogPureValue) -> Step<Option<(&PyStr, &PyStr)>> {
    if !kind_is(scope, &["ExtensionCatalogLookupScope"]) {
        return Ok(None);
    }
    let family = enumeration(field(scope, "family")?);
    let identity_kind = record_kind(field(scope, "identity")?);
    Ok(family.zip(identity_kind))
}

fn entry_identity(entry: &ExtensionCatalogPureValue) -> Step<Option<&ExtensionCatalogPureValue>> {
    let kind = record_kind(entry);
    if opt_is(kind, "ExtensionNativeTypeCatalogEntry") {
        return field(entry, "type_identity").map(Some);
    }
    if opt_is(kind, "ExtensionScalarFunctionCatalogEntry") || opt_is(kind, "ExtensionAggregateCatalogEntry") {
        return field(field(entry, "declaration")?, "identity").map(Some);
    }
    if opt_is(kind, "ExtensionOperatorCatalogEntry") || opt_is(kind, "ExtensionCastCatalogEntry") {
        return field(entry, "identity").map(Some);
    }
    Ok(None)
}

fn entry_semantic_bytes(entry: &ExtensionCatalogPureValue) -> Step<Vec<u8>> {
    let evidence = field(entry, "evidence")?;
    let replacement = extension_catalog_pure_record(
        PyStr::from("ExtensionCatalogEntryEvidence"),
        vec![
            (PyStr::from("matchability"), field(evidence, "matchability")?.clone()),
            (PyStr::from("exposure"), field(evidence, "exposure")?.clone()),
            (PyStr::from("unmodeled_reasons"), field(evidence, "unmodeled_reasons")?.clone()),
            (PyStr::from("source_positions"), extension_catalog_pure_tuple(Vec::new())),
        ],
    );
    let fields = entry
        .fields
        .iter()
        .map(|item| {
            (item.key.clone(), if is(&item.key, "evidence") { replacement.clone() } else { item.value.clone() })
        })
        .collect();
    Ok(encode_extension_catalog_pure_value(&extension_catalog_pure_record(
        entry.record_kind.clone().unwrap_or_default(),
        fields,
    ))?)
}

fn record_child(record: &ExtensionCatalogPureValue, key: &str, kinds: &[&str], optional: bool) -> Step<bool> {
    let value = field(record, key)?;
    Ok((optional && value.tag == ExtensionCatalogPureTag::Absent)
        || (kind_is(value, kinds) && validate_record_relations(value)?))
}

fn record_children(record: &ExtensionCatalogPureValue, key: &str, kinds: &[&str]) -> Step<bool> {
    let value = field(record, key)?;
    if value.tag != ExtensionCatalogPureTag::Tuple {
        return Ok(false);
    }
    for item in &value.items {
        if !(kind_is(item, kinds) && validate_record_relations(item)?) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// `_validate_record_relations`: Python's `and` chains short-circuit, so
/// each `?` sits where Python would evaluate.
fn validate_record_relations(value: &ExtensionCatalogPureValue) -> Step<bool> {
    const TYPE_REFERENCE: &[&str] = &["ExtensionCatalogTypeReference"];
    const TYPE_USE: &[&str] = &["ExtensionCatalogDeclarationTypeUse"];
    const EVIDENCE: &[&str] = &["ExtensionCatalogEntryEvidence"];
    const SCOPE: &[&str] = &["ExtensionCatalogLookupScope"];
    let Some(kind) = record_kind(value).and_then(|kind| kind.as_str()) else {
        return Ok(false);
    };
    let child = |key, kinds| record_child(value, key, kinds, false);
    let optional = |key, kinds| record_child(value, key, kinds, true);
    let children = |key, kinds| record_children(value, key, kinds);
    Ok(match kind {
        "ExtensionCatalogIdentity"
        | "ExtensionCatalogTarget"
        | "ExtensionCatalogSourceProvenance"
        | "LogicalTypeIdentity"
        | "ExtensionCatalogEntryEvidence" => true,
        "ExtensionCatalogReference" => child("identity", &["ExtensionCatalogIdentity"])?,
        "ExtensionCatalogSourceOccurrence" => {
            child("owner", &["ExtensionCatalogReference"])?
                && child("provenance", &["ExtensionCatalogSourceProvenance"])?
        }
        "ExtensionCatalogMetadata" => {
            child("catalog", &["ExtensionCatalogReference"])?
                && child("target", &["ExtensionCatalogTarget"])?
                && children("source_occurrences", &["ExtensionCatalogSourceOccurrence"])?
        }
        "ExtensionCatalogTypeReference" => optional("logical_type", &["LogicalTypeIdentity"])?,
        "PostgreSQLCallableIdentity" => children("input_types", TYPE_REFERENCE)?,
        "PostgreSQLOperatorIdentity" => children("operand_types", TYPE_REFERENCE)?,
        "PostgreSQLCastIdentity" => child("source_type", TYPE_REFERENCE)? && child("target_type", TYPE_REFERENCE)?,
        "ExtensionCatalogDeclarationTypeUse" => optional("exact_type", TYPE_REFERENCE)?,
        "PostgreSQLCallableDeclaration" => {
            children("input_types", TYPE_USE)? && optional("identity", &["PostgreSQLCallableIdentity"])?
        }
        "ExtensionNativeTypeCatalogEntry" => {
            child("type_identity", TYPE_REFERENCE)?
                && optional("logical_mapping", TYPE_REFERENCE)?
                && child("evidence", EVIDENCE)?
        }
        "ExtensionScalarFunctionCatalogEntry" | "ExtensionAggregateCatalogEntry" => {
            child("declaration", &["PostgreSQLCallableDeclaration"])?
                && child("result_type", TYPE_USE)?
                && child("evidence", EVIDENCE)?
        }
        "ExtensionOperatorCatalogEntry" => {
            children("operand_types", TYPE_USE)?
                && optional("identity", &["PostgreSQLOperatorIdentity"])?
                && child("result_type", TYPE_USE)?
                && child("evidence", EVIDENCE)?
        }
        "ExtensionCastCatalogEntry" => {
            child("source_type", TYPE_USE)?
                && child("target_type", TYPE_USE)?
                && optional("identity", &["PostgreSQLCastIdentity"])?
                && child("evidence", EVIDENCE)?
        }
        "ExtensionCatalogLookupScope" => child(
            "identity",
            &[
                "ExtensionCatalogTypeReference",
                "PostgreSQLCallableIdentity",
                "PostgreSQLOperatorIdentity",
                "PostgreSQLCastIdentity",
            ],
        )?,
        "ExtensionCatalogCompletenessClaim" => child("scope", SCOPE)?,
        "ExtensionCatalogExactEntryGroup" => child("scope", SCOPE)? && children("entries", ENTRY_KINDS)?,
        "ExtensionCatalogCompletenessGroup" => {
            child("scope", SCOPE)? && children("claims", &["ExtensionCatalogCompletenessClaim"])?
        }
        _ => false,
    })
}

fn counter(values: &[Vec<u8>]) -> HashMap<&[u8], usize> {
    let mut counts = HashMap::new();
    for value in values {
        *counts.entry(value.as_slice()).or_insert(0) += 1;
    }
    counts
}

fn encode_all(values: &[ExtensionCatalogPureValue]) -> Result<Vec<Vec<u8>>, PyError> {
    values.iter().map(encode_extension_catalog_pure_value).collect()
}

fn validate_catalog_relations(root: &ExtensionCatalogPureValue) -> Step<Option<ExtensionCatalogPureStatus>> {
    use ExtensionCatalogPureStatus as S;
    use ExtensionCatalogPureTag as T;
    if root.tag != T::Tuple || root.items.len() < 6 {
        return Ok(Some(S::MissingRequiredSection));
    }
    if root.items.len() > 6 {
        return Ok(Some(S::TrailingItem));
    }
    let [role, metadata, entries, exact_groups, claims, completeness_groups] = &root.items[..] else {
        return Err(Stop::Missing);
    };
    if !opt_is(text(role), "extension_catalog") {
        return Ok(Some(S::SectionOrderViolation));
    }
    let sections = [entries, exact_groups, claims, completeness_groups];
    if !kind_is(metadata, &["ExtensionCatalogMetadata"]) || sections.iter().any(|value| value.tag != T::Tuple) {
        return Ok(Some(S::SectionOrderViolation));
    }
    if !validate_record_relations(metadata)? {
        return Ok(Some(S::RecordSchemaMismatch));
    }
    for collection in sections {
        for item in &collection.items {
            if !validate_record_relations(item)? {
                return Ok(Some(S::RecordSchemaMismatch));
            }
        }
    }
    let schema = field(metadata, "schema_version")?;
    if !opt_is(schema.enum_type.as_ref(), "ExtensionCatalogSchemaVersion")
        || !opt_is(schema.enum_value.as_ref(), EXTENSION_CATALOG_PURE_FORMAT_MARKER)
    {
        return Ok(Some(S::UnknownFormatMarker));
    }
    let sources = field(metadata, "source_occurrences")?;
    if sources.tag != T::Tuple {
        return Ok(Some(S::ChildCountMismatch));
    }
    for (position, source) in sources.items.iter().enumerate() {
        if !kind_is(source, &["ExtensionCatalogSourceOccurrence"])
            || integer(field(source, "position")?) != i128::try_from(position).ok()
        {
            return Ok(Some(S::OrdinalSequenceViolation));
        }
    }
    let source_count = sources.items.len();
    if entries.items.iter().any(|entry| !kind_is(entry, ENTRY_KINDS)) {
        return Ok(Some(S::SectionOrderViolation));
    }
    let entry_bytes = encode_all(&entries.items)?;
    let mut entry_sort_bytes = Vec::new();
    for item in &entries.items {
        let Some(kind) = record_kind(item) else { continue };
        let family = lookup(ENTRY_FAMILY, kind).ok_or(Stop::Missing)?;
        entry_sort_bytes.push(encode_extension_catalog_pure_value(&extension_catalog_pure_tuple(vec![
            extension_catalog_pure_enumeration(PyStr::from("ExtensionCatalogEntryFamily"), PyStr::from(family)),
            item.clone(),
        ]))?);
    }
    if !entry_sort_bytes.is_sorted() {
        return Ok(Some(S::SectionOrderViolation));
    }
    for entry in &entries.items {
        let evidence = field(entry, "evidence")?;
        if !positions_in_range(field(evidence, "source_positions")?, source_count) {
            return Ok(Some(S::ChildCountMismatch));
        }
        if kind_is(entry, &["ExtensionOperatorCatalogEntry"]) {
            let arity = enumeration(field(entry, "arity")?);
            let operands = field(entry, "operand_types")?;
            let expected = if opt_is(arity, "unary") {
                Some(1)
            } else if opt_is(arity, "binary") {
                Some(2)
            } else {
                None
            };
            if operands.tag != T::Tuple || Some(operands.items.len()) != expected {
                return Ok(Some(S::ChildCountMismatch));
            }
        }
    }
    let entry_counter = counter(&entry_bytes);
    for group in &exact_groups.items {
        if !kind_is(group, &["ExtensionCatalogExactEntryGroup"]) {
            return Ok(Some(S::SectionOrderViolation));
        }
        let scope = field(group, "scope")?;
        let parts = scope_parts(scope)?;
        let Some((family, _)) = parts.filter(|(family, identity_kind)| {
            lookup(FAMILY_IDENTITY_KIND, family).is_some_and(|k| is(identity_kind, k))
        }) else {
            return Ok(Some(S::InconsistentFamilyIdentity));
        };
        let members = field(group, "entries")?;
        if members.tag != T::Tuple || members.items.is_empty() {
            return Ok(Some(S::InconsistentEntryGroup));
        }
        let member_bytes = encode_all(&members.items)?;
        let member_counter = counter(&member_bytes);
        if member_counter.iter().any(|(item, count)| *count > entry_counter.get(item).copied().unwrap_or(0)) {
            return Ok(Some(S::InconsistentEntryGroup));
        }
        for member in &members.items {
            let member_family = record_kind(member).and_then(|kind| lookup(ENTRY_FAMILY, kind));
            if !member_family.is_some_and(|f| is(family, f)) {
                return Ok(Some(S::InconsistentFamilyIdentity));
            }
            let Some(identity) = entry_identity(member)?.filter(|identity| identity.tag != T::Absent) else {
                return Ok(Some(S::InconsistentFamilyIdentity));
            };
            if encode_extension_catalog_pure_value(identity)?
                != encode_extension_catalog_pure_value(field(scope, "identity")?)?
            {
                return Ok(Some(S::InconsistentFamilyIdentity));
            }
        }
        let state = enumeration(field(group, "state")?);
        let semantic = members.items.iter().map(entry_semantic_bytes).collect::<Step<Vec<_>>>()?;
        let expected_state = if members.items.len() == 1 {
            "unique"
        } else if semantic[1..].iter().all(|item| *item == semantic[0]) {
            "consistent_duplicate"
        } else {
            "evidence_conflict"
        };
        if !opt_is(state, expected_state) {
            return Ok(Some(S::InconsistentEntryGroup));
        }
    }
    let claim_bytes = encode_all(&claims.items)?;
    if !claim_bytes.is_sorted() {
        return Ok(Some(S::SectionOrderViolation));
    }
    for claim in &claims.items {
        if !kind_is(claim, &["ExtensionCatalogCompletenessClaim"]) {
            return Ok(Some(S::SectionOrderViolation));
        }
        if !positions_in_range(field(claim, "source_positions")?, source_count) {
            return Ok(Some(S::ChildCountMismatch));
        }
    }
    let claim_counter = counter(&claim_bytes);
    for group in &completeness_groups.items {
        if !kind_is(group, &["ExtensionCatalogCompletenessGroup"]) {
            return Ok(Some(S::SectionOrderViolation));
        }
        let members = field(group, "claims")?;
        if members.tag != T::Tuple || members.items.is_empty() {
            return Ok(Some(S::InconsistentCompletenessLink));
        }
        let member_bytes = encode_all(&members.items)?;
        let member_counter = counter(&member_bytes);
        if member_counter.iter().any(|(item, count)| *count > claim_counter.get(item).copied().unwrap_or(0)) {
            return Ok(Some(S::InconsistentCompletenessLink));
        }
        let mut complete = false;
        let mut incomplete = false;
        let mut other = false;
        for item in &members.items {
            match enumeration(field(item, "kind")?).and_then(PyStr::as_str) {
                Some("complete") => complete = true,
                Some("incomplete") => incomplete = true,
                _ => other = true,
            }
        }
        let expected_state = match (complete, incomplete, other) {
            (true, false, false) => "complete",
            (false, true, false) => "incomplete",
            _ => "conflict",
        };
        if !opt_is(enumeration(field(group, "state")?), expected_state) {
            return Ok(Some(S::InconsistentCompletenessLink));
        }
        let scope_bytes = encode_extension_catalog_pure_value(field(group, "scope")?)?;
        for item in &members.items {
            if encode_extension_catalog_pure_value(field(item, "scope")?)? != scope_bytes {
                return Ok(Some(S::InconsistentCompletenessLink));
            }
        }
    }
    Ok(None)
}

/// `evaluate_extension_catalog_document`.
///
/// # Errors
/// The `UnicodeEncodeError` Python raises when an encoded text holds a lone
/// surrogate.
pub fn evaluate_extension_catalog_document(
    document: &ExtensionCatalogPureDocument,
) -> Result<ExtensionCatalogPureOutcome, PyError> {
    let Some(root) = &document.root else {
        return Ok(reject(ExtensionCatalogPureStatus::MissingRoot, None, None));
    };
    if let Some(structural) = validate_tree(root, &mut 0) {
        return Ok(structural);
    }
    let relation_status = match validate_catalog_relations(root) {
        Ok(status) => status,
        Err(Stop::Missing) => Some(ExtensionCatalogPureStatus::RecordSchemaMismatch),
        Err(Stop::Raise(error)) => return Err(error),
    };
    if let Some(status) = relation_status {
        return Ok(reject(status, Some(0), None));
    }
    Ok(ExtensionCatalogPureOutcome {
        status: ExtensionCatalogPureStatus::Ok,
        canonical_bytes: Some(encode_extension_catalog_pure_value(root)?),
        item_position: None,
        field_position: None,
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn family_tables_agree() {
        for (entry, family) in super::ENTRY_FAMILY {
            assert!(super::FAMILY_IDENTITY_KIND.iter().any(|(name, _)| name == family), "{entry}");
        }
    }
}
