//! Mirror of `pietto._project.extension_catalog_inspection_pure_boundary`:
//! the private total pure boundary for extension-catalog inspection values.
//!
//! As in the catalog boundary, a lone surrogate in an encoded text raises
//! `UnicodeEncodeError` in Python; the Rust functions return it as a
//! [`PyError`] with CPython's text.

use pyvalue::codec::{Errors, encode_utf8};
use pyvalue::{PyError, PyErrorKind, PyStr};

use crate::text::is;

pub const EXTENSION_CATALOG_INSPECTION_PURE_FORMAT_MARKER: &str = "pietto.extension-catalog-inspection.v1";
pub const EXTENSION_CATALOG_INSPECTION_PURE_MAX_INTEGER: i128 = (1 << 63) - 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ExtensionCatalogInspectionPureTag {
    Absent,
    Boolean,
    Integer,
    Text,
    Enumeration,
    Tuple,
    Unknown,
}

impl ExtensionCatalogInspectionPureTag {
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
            Self::Unknown => "?",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ExtensionCatalogInspectionPureStatus {
    Ok,
    MissingRoot,
    UnknownFormatMarker,
    UnknownValueTag,
    ValueShapeMismatch,
    IntegerOutOfRange,
    UnknownEnumeration,
    TupleSchemaMismatch,
    SectionOrderViolation,
    OrdinalSequenceViolation,
    ChildCountMismatch,
    InvalidSha256,
    DanglingPositionalLink,
    InconsistentFamilyIdentity,
    InconsistentEntryGroup,
    InconsistentCompletenessLink,
    InconsistentSelectionLink,
    InconsistentProviderResult,
    TrailingItem,
}

impl ExtensionCatalogInspectionPureStatus {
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
            Self::TupleSchemaMismatch => "tuple_schema_mismatch",
            Self::SectionOrderViolation => "section_order_violation",
            Self::OrdinalSequenceViolation => "ordinal_sequence_violation",
            Self::ChildCountMismatch => "child_count_mismatch",
            Self::InvalidSha256 => "invalid_sha256",
            Self::DanglingPositionalLink => "dangling_positional_link",
            Self::InconsistentFamilyIdentity => "inconsistent_family_identity",
            Self::InconsistentEntryGroup => "inconsistent_entry_group",
            Self::InconsistentCompletenessLink => "inconsistent_completeness_link",
            Self::InconsistentSelectionLink => "inconsistent_selection_link",
            Self::InconsistentProviderResult => "inconsistent_provider_result",
            Self::TrailingItem => "trailing_item",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ExtensionCatalogInspectionPureValue {
    pub tag: ExtensionCatalogInspectionPureTag,
    pub text: Option<PyStr>,
    pub integer: Option<i128>,
    pub boolean: Option<bool>,
    pub enum_type: Option<PyStr>,
    pub enum_value: Option<PyStr>,
    pub items: Vec<ExtensionCatalogInspectionPureValue>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ExtensionCatalogInspectionPureDocument {
    pub root: Option<ExtensionCatalogInspectionPureValue>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ExtensionCatalogInspectionPureOutcome {
    pub status: ExtensionCatalogInspectionPureStatus,
    pub canonical_bytes: Option<Vec<u8>>,
    pub item_position: Option<usize>,
    pub field_position: Option<usize>,
}

impl ExtensionCatalogInspectionPureOutcome {
    /// py: `extension_catalog_inspection_pure_boundary.py`, `ExtensionCatalogInspectionPureOutcome.__post_init__` (the type checks are type-enforced).
    pub fn __post_init__(&self) -> Result<(), pyvalue::PyError> {
        let fail = |message: &str| {
            Err(pyvalue::PyError { kind: pyvalue::PyErrorKind::ValueError, message: message.to_owned() })
        };
        if self.status == ExtensionCatalogInspectionPureStatus::Ok {
            if self.canonical_bytes.is_none() {
                return fail("Accepted inspection outcomes require canonical bytes");
            }
            if self.item_position.is_some() || self.field_position.is_some() {
                return fail("Accepted inspection outcomes carry no coordinates");
            }
        } else if self.canonical_bytes.is_some() {
            return fail("Rejected inspection outcomes carry no canonical bytes");
        } else if self.field_position.is_some() && self.item_position.is_none() {
            return fail("Inspection field coordinates require an item coordinate");
        }
        Ok(())
    }
}

pub const EXTENSION_CATALOG_INSPECTION_PURE_ABSENT: ExtensionCatalogInspectionPureValue =
    ExtensionCatalogInspectionPureValue {
        tag: ExtensionCatalogInspectionPureTag::Absent,
        text: None,
        integer: None,
        boolean: None,
        enum_type: None,
        enum_value: None,
        items: Vec::new(),
    };

type Value = ExtensionCatalogInspectionPureValue;
type Tag = ExtensionCatalogInspectionPureTag;
type Status = ExtensionCatalogInspectionPureStatus;

#[must_use]
pub fn extension_catalog_inspection_pure_boolean(value: bool) -> Value {
    Value { tag: Tag::Boolean, boolean: Some(value), ..EXTENSION_CATALOG_INSPECTION_PURE_ABSENT }
}

#[must_use]
pub fn extension_catalog_inspection_pure_integer(value: i128) -> Value {
    Value { tag: Tag::Integer, integer: Some(value), ..EXTENSION_CATALOG_INSPECTION_PURE_ABSENT }
}

#[must_use]
pub fn extension_catalog_inspection_pure_text(value: PyStr) -> Value {
    Value { tag: Tag::Text, text: Some(value), ..EXTENSION_CATALOG_INSPECTION_PURE_ABSENT }
}

#[must_use]
pub fn extension_catalog_inspection_pure_enumeration(enum_type: PyStr, enum_value: PyStr) -> Value {
    Value {
        tag: Tag::Enumeration,
        enum_type: Some(enum_type),
        enum_value: Some(enum_value),
        ..EXTENSION_CATALOG_INSPECTION_PURE_ABSENT
    }
}

#[must_use]
pub fn extension_catalog_inspection_pure_tuple(items: Vec<Value>) -> Value {
    Value { tag: Tag::Tuple, items, ..EXTENSION_CATALOG_INSPECTION_PURE_ABSENT }
}

const ENUMERATIONS: &[(&str, &[&str])] = &[
    (
        "ExtensionCatalogInspectionFormat",
        &["pietto.extension-catalog-inspection.v1", "pietto.extension-catalog-inspection.invalid"],
    ),
    ("TypeKind", &["builtin", "enum", "shape"]),
    ("ExtensionCatalogTypeReferenceKind", &["pietto_logical", "postgres_builtin", "extension_native"]),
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
    ("PostgreSQLOperatorArity", &["unary", "binary"]),
    ("PostgreSQLCastContext", &["unknown", "explicit_only", "assignment", "implicit"]),
    ("PostgreSQLCastMethod", &["unknown", "function", "binary", "inout"]),
    ("ExtensionCatalogEntryFamily", &["native_type", "scalar_function", "aggregate", "operator", "cast"]),
    ("ExtensionCatalogExactEntryGroupState", &["unique", "consistent_duplicate", "evidence_conflict"]),
    ("ExtensionCatalogCompletenessClaimKind", &["complete", "incomplete"]),
    ("ExtensionCatalogCompletenessState", &["complete", "incomplete", "conflict"]),
    ("CapabilityDomain", &["extension_signature"]),
    ("CapabilitySupport", &["supported", "explicitly_unsupported"]),
    ("CapabilityDispositionKind", &["none", "deferred", "out_of_scope"]),
    (
        "CapabilityEvidenceSource",
        &[
            "grammar_ast",
            "semantic_catalog",
            "semantic_procedure",
            "semantic_model",
            "ir",
            "backend",
            "project",
            "public",
            "roadmap",
            "test",
            "spec",
        ],
    ),
    (
        "CapabilityReasonCode",
        &[
            "no_catalog_entry",
            "not_evidenced",
            "no_current_result_rule",
            "unresolved_expression",
            "null_literal_no_concrete_type",
            "unknown_nullability",
            "sql_three_valued_truth",
            "dialect_lowering_gap",
            "conflicting_evidence",
            "extension_catalog_undeclared",
            "extension_catalog_selection_ambiguous",
            "extension_catalog_selection_conflict",
            "extension_catalog_target_mismatch",
            "extension_catalog_not_provider_eligible",
            "extension_cataloged_unmodeled",
            "extension_catalog_completeness_incomplete",
            "extension_catalog_completeness_conflict",
            "extension_catalog_completeness_unavailable",
        ],
    ),
    ("ExtensionCatalogAvailabilityOwner", &["compiler", "project"]),
    ("ExtensionCatalogSelectionOutcome", &["undeclared", "selected", "ambiguous", "conflict"]),
    ("ExtensionCatalogInspectionLookupVariant", &["found", "absent", "unknown", "conflict"]),
];

const NODE_ARITIES: &[(&str, usize)] = &[
    ("extension_catalog_inspection", 6),
    ("reference", 4),
    ("target", 5),
    ("type_reference", 6),
    ("type_use", 5),
    ("callable_identity", 3),
    ("operator_identity", 4),
    ("cast_identity", 3),
    ("scope", 3),
    ("declaration", 4),
    ("entry_evidence", 5),
    ("native_type_entry", 5),
    ("scalar_function_entry", 12),
    ("aggregate_entry", 9),
    ("operator_entry", 8),
    ("cast_entry", 8),
    ("catalog", 11),
    ("source", 6),
    ("exact_group", 5),
    ("completeness_claim", 5),
    ("completeness_group", 5),
    ("key", 8),
    ("capability_evidence", 8),
    ("fact", 7),
    ("availability", 8),
    ("candidate", 6),
    ("selection", 10),
    ("provider_inputs", 5),
    ("lookup", 4),
    ("provider_occurrence", 12),
];

/// `EXTENSION_CATALOG_INSPECTION_PURE_NODE_KINDS`.
pub fn extension_catalog_inspection_pure_node_kinds() -> impl Iterator<Item = &'static str> {
    NODE_ARITIES.iter().map(|(label, _)| *label)
}

const ENTRY_FAMILY: &[(&str, &str)] = &[
    ("native_type_entry", "native_type"),
    ("scalar_function_entry", "scalar_function"),
    ("aggregate_entry", "aggregate"),
    ("operator_entry", "operator"),
    ("cast_entry", "cast"),
];
const ENTRY_LABELS: &[&str] =
    &["native_type_entry", "scalar_function_entry", "aggregate_entry", "operator_entry", "cast_entry"];
const FAMILY_IDENTITY_LABEL: &[(&str, &str)] = &[
    ("native_type", "type_reference"),
    ("scalar_function", "callable_identity"),
    ("aggregate", "callable_identity"),
    ("operator", "operator_identity"),
    ("cast", "cast_identity"),
];

fn lookup<T: Copy>(table: &[(&str, T)], key: &PyStr) -> Option<T> {
    table.iter().find(|(name, _)| is(key, name)).map(|(_, value)| *value)
}

fn arity(label: &str) -> usize {
    NODE_ARITIES.iter().find(|(name, _)| *name == label).map(|(_, arity)| *arity).expect("a declared node label")
}

fn reject(
    status: Status,
    item_position: Option<usize>,
    field_position: Option<usize>,
) -> ExtensionCatalogInspectionPureOutcome {
    ExtensionCatalogInspectionPureOutcome { status, canonical_bytes: None, item_position, field_position }
}

fn frame(out: &mut Vec<u8>, payload: &[u8]) {
    out.extend_from_slice(&(payload.len() as u64).to_be_bytes());
    out.extend_from_slice(payload);
}

fn utf8(text: Option<&PyStr>) -> Result<Vec<u8>, PyError> {
    encode_utf8(text.expect("an encoded value carries its payload"), Errors::Strict)
}

/// `encode_extension_catalog_inspection_pure_value`.
///
/// # Errors
/// The `UnicodeEncodeError` Python raises for a lone surrogate, or its
/// `ValueError` for the unknown tag.
pub fn encode_extension_catalog_inspection_pure_value(value: &Value) -> Result<Vec<u8>, PyError> {
    let mut out = Vec::new();
    match value.tag {
        Tag::Absent => out.push(b'n'),
        Tag::Boolean => out.extend_from_slice(if value.boolean.expect("a boolean payload") { b"b1" } else { b"b0" }),
        Tag::Integer => {
            out.push(b'i');
            frame(&mut out, value.integer.expect("an integer payload").to_string().as_bytes());
        }
        Tag::Text => {
            out.push(b's');
            frame(&mut out, &utf8(value.text.as_ref())?);
        }
        Tag::Enumeration => {
            let enum_type = utf8(value.enum_type.as_ref())?;
            let enum_value = utf8(value.enum_value.as_ref())?;
            out.push(b'e');
            frame(&mut out, &enum_type);
            frame(&mut out, &enum_value);
        }
        Tag::Tuple => {
            out.push(b't');
            out.extend_from_slice(&(value.items.len() as u64).to_be_bytes());
            for item in &value.items {
                frame(&mut out, &encode_extension_catalog_inspection_pure_value(item)?);
            }
        }
        Tag::Unknown => {
            return Err(PyError {
                kind: PyErrorKind::ValueError,
                message: "Unknown inspection pure tag cannot be encoded".to_owned(),
            });
        }
    }
    Ok(out)
}

fn shape_status(v: &Value) -> Option<Status> {
    let scalars_empty = v.text.is_none() && v.integer.is_none() && v.boolean.is_none();
    let labels_empty = v.enum_type.is_none() && v.enum_value.is_none();
    let valid = match v.tag {
        Tag::Unknown => return Some(Status::UnknownValueTag),
        Tag::Absent => scalars_empty && labels_empty && v.items.is_empty(),
        Tag::Boolean => {
            v.boolean.is_some() && v.text.is_none() && v.integer.is_none() && labels_empty && v.items.is_empty()
        }
        Tag::Integer => {
            if !(v.integer.is_some() && v.text.is_none() && v.boolean.is_none() && labels_empty && v.items.is_empty()) {
                return Some(Status::ValueShapeMismatch);
            }
            if !v.integer.is_some_and(|i| (0..=EXTENSION_CATALOG_INSPECTION_PURE_MAX_INTEGER).contains(&i)) {
                return Some(Status::IntegerOutOfRange);
            }
            true
        }
        Tag::Text => {
            v.text.is_some() && v.integer.is_none() && v.boolean.is_none() && labels_empty && v.items.is_empty()
        }
        Tag::Enumeration => {
            let valid = v.enum_type.is_some() && v.enum_value.is_some() && scalars_empty && v.items.is_empty();
            if let (true, Some(enum_type), Some(enum_value)) = (valid, &v.enum_type, &v.enum_value)
                && !lookup(ENUMERATIONS, enum_type).is_some_and(|words| words.iter().any(|w| is(enum_value, w)))
            {
                return Some(Status::UnknownEnumeration);
            }
            valid
        }
        Tag::Tuple => scalars_empty && labels_empty,
    };
    (!valid).then_some(Status::ValueShapeMismatch)
}

fn validate_tree(value: &Value, position: &mut usize) -> Option<ExtensionCatalogInspectionPureOutcome> {
    let item_position = *position;
    *position += 1;
    if let Some(status) = shape_status(value) {
        return Some(reject(status, Some(item_position), None));
    }
    for (field_position, child) in value.items.iter().enumerate() {
        if let Some(outcome) = validate_tree(child, position) {
            if outcome.field_position.is_none() {
                return Some(reject(outcome.status, outcome.item_position, Some(field_position)));
            }
            return Some(outcome);
        }
    }
    None
}

fn text(value: &Value) -> Option<&PyStr> {
    if value.tag == Tag::Text { value.text.as_ref() } else { None }
}

fn integer(value: &Value) -> Option<i128> {
    if value.tag == Tag::Integer { value.integer } else { None }
}

fn enumeration(value: &Value) -> Option<&PyStr> {
    if value.tag == Tag::Enumeration { value.enum_value.as_ref() } else { None }
}

fn opt_is(text: Option<&PyStr>, literal: &str) -> bool {
    text.is_some_and(|text| is(text, literal))
}

fn int(position: usize) -> i128 {
    i128::try_from(position).unwrap_or(i128::MAX)
}

fn node_label(value: &Value) -> Option<&PyStr> {
    if value.tag != Tag::Tuple {
        return None;
    }
    value.items.first().and_then(text)
}

fn is_node(value: &Value, label: &str) -> bool {
    opt_is(node_label(value), label) && value.items.len() == arity(label)
}

fn node_collection(value: &Value, labels: &[&str]) -> bool {
    value.tag == Tag::Tuple && value.items.iter().all(|item| validate_node_schema(item, labels))
}

fn optional_node(value: &Value, labels: &[&str]) -> bool {
    value.tag == Tag::Absent || validate_node_schema(value, labels)
}

fn validate_node_schema(value: &Value, labels: &[&str]) -> bool {
    let Some(label) = node_label(value).and_then(|label| labels.iter().find(|l| is(label, l)).copied()) else {
        return false;
    };
    if value.items.len() != arity(label) {
        return false;
    }
    let item = |index: usize| &value.items[index];
    let node = |index: usize, labels: &[&str]| validate_node_schema(item(index), labels);
    match label {
        "reference" | "target" | "source" | "entry_evidence" | "key" | "capability_evidence" | "type_reference" => true,
        "type_use" => optional_node(item(2), &["type_reference"]),
        "callable_identity" => node_collection(item(2), &["type_reference"]),
        "operator_identity" => node_collection(item(3), &["type_reference"]),
        "cast_identity" => node(1, &["type_reference"]) && node(2, &["type_reference"]),
        "scope" => node(2, &["type_reference", "callable_identity", "operator_identity", "cast_identity"]),
        "declaration" => node_collection(item(2), &["type_use"]) && optional_node(item(3), &["callable_identity"]),
        "native_type_entry" => {
            node(2, &["type_reference"]) && optional_node(item(3), &["type_reference"]) && node(4, &["entry_evidence"])
        }
        "scalar_function_entry" => node(2, &["declaration"]) && node(3, &["type_use"]) && node(11, &["entry_evidence"]),
        "aggregate_entry" => node(3, &["declaration"]) && node(4, &["type_use"]) && node(8, &["entry_evidence"]),
        "operator_entry" => {
            node_collection(item(4), &["type_use"])
                && optional_node(item(5), &["operator_identity"])
                && node(6, &["type_use"])
                && node(7, &["entry_evidence"])
        }
        "cast_entry" => {
            node(2, &["type_use"])
                && node(3, &["type_use"])
                && optional_node(item(4), &["cast_identity"])
                && node(7, &["entry_evidence"])
        }
        "exact_group" | "completeness_claim" | "completeness_group" => node(2, &["scope"]),
        "catalog" => {
            node(2, &["reference"])
                && node(3, &["target"])
                && node_collection(item(6), &["source"])
                && node_collection(item(7), ENTRY_LABELS)
                && node_collection(item(8), &["exact_group"])
                && node_collection(item(9), &["completeness_claim"])
                && node_collection(item(10), &["completeness_group"])
        }
        "fact" => node(1, &["key"]) && node_collection(item(6), &["capability_evidence"]),
        "availability" => node(5, &["reference"]) && node(6, &["target"]),
        "candidate" => node(2, &["reference"]) && node(3, &["target"]),
        "selection" => {
            node(1, &["target"])
                && node_collection(item(4), &["availability"])
                && node_collection(item(8), &["candidate"])
        }
        "provider_inputs" => node(1, &["key"]) && node_collection(item(4), &["fact"]),
        "lookup" => node_collection(item(3), &["fact"]),
        "provider_occurrence" => {
            node(2, &["key"])
                && node(3, &["scope"])
                && node(5, &["selection"])
                && node(10, &["provider_inputs"])
                && node(11, &["lookup"])
        }
        "extension_catalog_inspection" => {
            node_collection(item(4), &["catalog"]) && node_collection(item(5), &["provider_occurrence"])
        }
        _ => false,
    }
}

fn valid_sha256(value: &Value) -> bool {
    text(value)
        .is_some_and(|text| text.len() == 64 && text.code_points().all(|cp| matches!(cp, 0x30..=0x39 | 0x61..=0x66)))
}

fn positions_in_range(values: &Value, upper_bound: usize) -> bool {
    values.tag == Tag::Tuple && values.items.iter().all(|item| integer(item).is_some_and(|p| p < int(upper_bound)))
}

fn scope_parts(scope: &Value) -> Option<(&PyStr, &PyStr)> {
    if !is_node(scope, "scope") {
        return None;
    }
    enumeration(&scope.items[1]).zip(node_label(&scope.items[2]))
}

fn family_matches(parts: Option<(&PyStr, &PyStr)>) -> bool {
    parts.is_some_and(|(family, label)| {
        lookup(FAMILY_IDENTITY_LABEL, family).is_some_and(|expected| is(label, expected))
    })
}

/// Python's caught `IndexError`/`KeyError`/`StopIteration`.
struct Missing;

fn at(items: &[Value], index: usize) -> Result<&Value, Missing> {
    items.get(index).ok_or(Missing)
}

fn index(position: i128) -> usize {
    usize::try_from(position).unwrap_or(usize::MAX)
}

fn validate_catalog(catalog: &Value) -> Result<Option<Status>, Missing> {
    if !is_node(catalog, "catalog") {
        return Ok(Some(Status::TupleSchemaMismatch));
    }
    let items = &catalog.items;
    if !is_node(&items[2], "reference") || !is_node(&items[3], "target") {
        return Ok(Some(Status::SectionOrderViolation));
    }
    if !valid_sha256(&items[4]) {
        return Ok(Some(Status::InvalidSha256));
    }
    if integer(&items[5]).is_none() {
        return Ok(Some(Status::ChildCountMismatch));
    }
    let [sources, entries, groups, claims, completeness_groups] =
        [&items[6], &items[7], &items[8], &items[9], &items[10]];
    if [sources, entries, groups, claims, completeness_groups].iter().any(|value| value.tag != Tag::Tuple) {
        return Ok(Some(Status::SectionOrderViolation));
    }
    for (position, source) in sources.items.iter().enumerate() {
        if !is_node(source, "source") || integer(at(&source.items, 1)?) != Some(int(position)) {
            return Ok(Some(Status::OrdinalSequenceViolation));
        }
    }
    for (position, entry) in entries.items.iter().enumerate() {
        let family = node_label(entry).and_then(|label| lookup(ENTRY_FAMILY, label));
        if family.is_none() || integer(at(&entry.items, 1)?) != Some(int(position)) {
            return Ok(Some(Status::OrdinalSequenceViolation));
        }
    }
    for (position, group) in groups.items.iter().enumerate() {
        if !is_node(group, "exact_group") || integer(&group.items[1]) != Some(int(position)) {
            return Ok(Some(Status::OrdinalSequenceViolation));
        }
        let parts = scope_parts(&group.items[2]);
        if !family_matches(parts) {
            return Ok(Some(Status::InconsistentFamilyIdentity));
        }
        let family = parts.map(|(family, _)| family);
        let links = &group.items[4];
        if links.tag != Tag::Tuple || links.items.is_empty() {
            return Ok(Some(Status::InconsistentEntryGroup));
        }
        let positions: Vec<Option<i128>> = links.items.iter().map(integer).collect();
        if positions.iter().any(|item| item.is_none_or(|item| item >= int(entries.items.len()))) {
            return Ok(Some(Status::DanglingPositionalLink));
        }
        for item in positions.iter().flatten() {
            let member = node_label(&entries.items[index(*item)]).and_then(|label| lookup(ENTRY_FAMILY, label));
            if member.is_none_or(|member| !family.is_some_and(|family| is(family, member))) {
                return Ok(Some(Status::InconsistentEntryGroup));
            }
        }
        let unique = opt_is(enumeration(&group.items[3]), "unique");
        if (unique && positions.len() != 1) || (!unique && positions.len() < 2) {
            return Ok(Some(Status::InconsistentEntryGroup));
        }
    }
    for (position, claim) in claims.items.iter().enumerate() {
        if !is_node(claim, "completeness_claim") || integer(&claim.items[1]) != Some(int(position)) {
            return Ok(Some(Status::OrdinalSequenceViolation));
        }
    }
    for (position, group) in completeness_groups.items.iter().enumerate() {
        if !is_node(group, "completeness_group") || integer(&group.items[1]) != Some(int(position)) {
            return Ok(Some(Status::OrdinalSequenceViolation));
        }
        let links = &group.items[4];
        if links.tag != Tag::Tuple || links.items.is_empty() {
            return Ok(Some(Status::InconsistentCompletenessLink));
        }
        let claim_positions: Vec<Option<i128>> = links.items.iter().map(integer).collect();
        if claim_positions.iter().any(|item| item.is_none_or(|item| item >= int(claims.items.len()))) {
            return Ok(Some(Status::DanglingPositionalLink));
        }
        let (mut complete, mut incomplete, mut other) = (false, false, false);
        for item in claim_positions.iter().flatten() {
            let claim = &claims.items[index(*item)];
            match enumeration(at(&claim.items, 3)?).and_then(PyStr::as_str) {
                Some("complete") => complete = true,
                Some("incomplete") => incomplete = true,
                _ => other = true,
            }
        }
        let expected = match (complete, incomplete, other) {
            (true, false, false) => "complete",
            (false, true, false) => "incomplete",
            _ => "conflict",
        };
        if !opt_is(enumeration(&group.items[3]), expected) {
            return Ok(Some(Status::InconsistentCompletenessLink));
        }
    }
    Ok(None)
}

fn validate_selection(selection: &Value, catalog_count: usize) -> Option<Status> {
    if !is_node(selection, "selection") {
        return Some(Status::TupleSchemaMismatch);
    }
    let availability = &selection.items[4];
    let candidates = &selection.items[8];
    if availability.tag != Tag::Tuple || candidates.tag != Tag::Tuple {
        return Some(Status::SectionOrderViolation);
    }
    for (position, declaration) in availability.items.iter().enumerate() {
        if !is_node(declaration, "availability") || integer(&declaration.items[1]) != Some(int(position)) {
            return Some(Status::OrdinalSequenceViolation);
        }
        if integer(&declaration.items[4]).is_none_or(|catalog| catalog >= int(catalog_count)) {
            return Some(Status::DanglingPositionalLink);
        }
        if !valid_sha256(&declaration.items[7]) {
            return Some(Status::InvalidSha256);
        }
    }
    for links in &selection.items[5..8] {
        if !positions_in_range(links, availability.items.len()) {
            return Some(Status::DanglingPositionalLink);
        }
    }
    for candidate in &candidates.items {
        if !is_node(candidate, "candidate") {
            return Some(Status::TupleSchemaMismatch);
        }
        if integer(&candidate.items[1]).is_none_or(|catalog| catalog >= int(catalog_count)) {
            return Some(Status::DanglingPositionalLink);
        }
        if !valid_sha256(&candidate.items[4]) {
            return Some(Status::InvalidSha256);
        }
        if !positions_in_range(&candidate.items[5], availability.items.len()) {
            return Some(Status::DanglingPositionalLink);
        }
    }
    let selected = &selection.items[9];
    if opt_is(enumeration(&selection.items[3]), "selected") {
        if integer(selected).is_none_or(|position| position >= int(catalog_count)) || candidates.items.len() != 1 {
            return Some(Status::InconsistentSelectionLink);
        }
    } else if selected.tag != Tag::Absent {
        return Some(Status::InconsistentSelectionLink);
    }
    None
}

fn validate_lookup(lookup: &Value) -> Option<Status> {
    if !is_node(lookup, "lookup") {
        return Some(Status::TupleSchemaMismatch);
    }
    let variant = enumeration(&lookup.items[1]);
    let reason = &lookup.items[2];
    let facts = &lookup.items[3];
    if facts.tag != Tag::Tuple {
        return Some(Status::InconsistentProviderResult);
    }
    let valid = if opt_is(variant, "found") {
        reason.tag == Tag::Absent && facts.items.len() == 1
    } else if opt_is(variant, "absent") {
        opt_is(enumeration(reason), "no_catalog_entry") && facts.items.is_empty()
    } else if opt_is(variant, "unknown") {
        reason.tag == Tag::Enumeration && facts.items.is_empty()
    } else {
        opt_is(enumeration(reason), "conflicting_evidence") && facts.items.len() >= 2
    };
    (!valid).then_some(Status::InconsistentProviderResult)
}

/// Why the relation walk stopped early.
enum Stop {
    Missing,
    Raise(PyError),
}

impl From<Missing> for Stop {
    fn from(_: Missing) -> Self {
        Self::Missing
    }
}

impl From<PyError> for Stop {
    fn from(error: PyError) -> Self {
        Self::Raise(error)
    }
}

fn validate_inspection_relations(root: &Value) -> Result<Option<Status>, Stop> {
    if root.tag != Tag::Tuple || root.items.len() < 6 {
        return Ok(Some(Status::MissingRoot));
    }
    if root.items.len() > 6 {
        return Ok(Some(Status::TrailingItem));
    }
    if !is_node(root, "extension_catalog_inspection") {
        return Ok(Some(Status::SectionOrderViolation));
    }
    let format_value = &root.items[1];
    if !opt_is(format_value.enum_type.as_ref(), "ExtensionCatalogInspectionFormat")
        || !opt_is(format_value.enum_value.as_ref(), EXTENSION_CATALOG_INSPECTION_PURE_FORMAT_MARKER)
    {
        return Ok(Some(Status::UnknownFormatMarker));
    }
    let (catalogs, providers) = (&root.items[4], &root.items[5]);
    if catalogs.tag != Tag::Tuple || providers.tag != Tag::Tuple {
        return Ok(Some(Status::SectionOrderViolation));
    }
    let empty = PyStr::new();
    let mut catalog_keys: Vec<Vec<&PyStr>> = Vec::new();
    for (position, catalog) in catalogs.items.iter().enumerate() {
        if integer(at(&catalog.items, 1)?) != Some(int(position)) {
            return Ok(Some(Status::OrdinalSequenceViolation));
        }
        if let Some(status) = validate_catalog(catalog)? {
            return Ok(Some(status));
        }
        let (reference, target) = (&catalog.items[2], &catalog.items[3]);
        let mut key: Vec<&PyStr> = reference.items[1..4].iter().map(|item| text(item).unwrap_or(&empty)).collect();
        key.extend(target.items[1..].iter().map(|item| text(item).unwrap_or(&empty)));
        key.push(text(&catalog.items[4]).unwrap_or(&empty));
        catalog_keys.push(key);
    }
    if !catalog_keys.is_sorted() {
        return Ok(Some(Status::SectionOrderViolation));
    }
    let mut requirement_positions: Vec<i128> = Vec::new();
    for provider in &providers.items {
        if !is_node(provider, "provider_occurrence") {
            return Ok(Some(Status::TupleSchemaMismatch));
        }
        let items = &provider.items;
        let Some(requirement_position) = integer(&items[1]).filter(|p| !requirement_positions.contains(p)) else {
            return Ok(Some(Status::OrdinalSequenceViolation));
        };
        requirement_positions.push(requirement_position);
        if let Some(status) = validate_selection(&items[5], catalogs.items.len()) {
            return Ok(Some(status));
        }
        if !family_matches(scope_parts(&items[3])) {
            return Ok(Some(Status::InconsistentFamilyIdentity));
        }
        let selected_position = integer(&items[6]);
        if selected_position.is_some_and(|p| p >= int(catalogs.items.len())) {
            return Ok(Some(Status::DanglingPositionalLink));
        }
        match selected_position {
            None => {
                if items[7].tag != Tag::Absent || items[9].tag != Tag::Absent || !items[8].items.is_empty() {
                    return Ok(Some(Status::InconsistentProviderResult));
                }
            }
            Some(selected) => {
                let catalog = &catalogs.items[index(selected)];
                for (link, collection_index) in [(&items[7], 8), (&items[9], 10)] {
                    let collection = at(&catalog.items, collection_index)?;
                    if integer(link).is_some_and(|p| p >= int(collection.items.len())) {
                        return Ok(Some(Status::DanglingPositionalLink));
                    }
                }
                if !positions_in_range(&items[8], at(&catalog.items, 7)?.items.len()) {
                    return Ok(Some(Status::DanglingPositionalLink));
                }
            }
        }
        let provider_inputs = &items[10];
        if !is_node(provider_inputs, "provider_inputs")
            || encode_extension_catalog_inspection_pure_value(&provider_inputs.items[1])?
                != encode_extension_catalog_inspection_pure_value(&items[2])?
        {
            return Ok(Some(Status::InconsistentProviderResult));
        }
        if let Some(status) = validate_lookup(&items[11]) {
            return Ok(Some(status));
        }
    }
    if !requirement_positions.is_sorted() {
        return Ok(Some(Status::OrdinalSequenceViolation));
    }
    Ok(None)
}

/// `evaluate_extension_catalog_inspection_document`.
///
/// # Errors
/// The `UnicodeEncodeError` Python raises when an encoded text holds a lone
/// surrogate.
pub fn evaluate_extension_catalog_inspection_document(
    document: &ExtensionCatalogInspectionPureDocument,
) -> Result<ExtensionCatalogInspectionPureOutcome, PyError> {
    let Some(root) = &document.root else {
        return Ok(reject(Status::MissingRoot, None, None));
    };
    if let Some(structural) = validate_tree(root, &mut 0) {
        return Ok(structural);
    }
    let label = node_label(root);
    let root_arity = arity("extension_catalog_inspection");
    if opt_is(label, "extension_catalog_inspection") && root.items.len() > root_arity {
        return Ok(reject(Status::TrailingItem, Some(0), None));
    }
    if root.tag == Tag::Tuple && root.items.len() == root_arity && !opt_is(label, "extension_catalog_inspection") {
        return Ok(reject(Status::SectionOrderViolation, Some(0), None));
    }
    if !validate_node_schema(root, &["extension_catalog_inspection"]) {
        return Ok(reject(Status::TupleSchemaMismatch, Some(0), None));
    }
    let relation_status = match validate_inspection_relations(root) {
        Ok(status) => status,
        Err(Stop::Missing) => Some(Status::TupleSchemaMismatch),
        Err(Stop::Raise(error)) => return Err(error),
    };
    if let Some(status) = relation_status {
        return Ok(reject(status, Some(0), None));
    }
    Ok(ExtensionCatalogInspectionPureOutcome {
        status: Status::Ok,
        canonical_bytes: Some(encode_extension_catalog_inspection_pure_value(root)?),
        item_position: None,
        field_position: None,
    })
}
