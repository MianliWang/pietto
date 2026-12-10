//! Mirror of `pietto._project.capability_pure_boundary`: the private total
//! pure boundary for canonical capability inspection records.

use pyvalue::PyStr;

use crate::text::{escape, is};

pub const CAPABILITY_PURE_FORMAT_MARKER: &str = "pietto.capability-inspection.v1";
pub const CAPABILITY_PURE_MAX_INTEGER: i128 = (1 << 63) - 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CapabilityPureTag {
    Text,
    Enumeration,
    Integer,
    Boolean,
    Absent,
}

impl CapabilityPureTag {
    /// The `StrEnum` value.
    #[must_use]
    pub const fn value(self) -> &'static str {
        match self {
            Self::Text => "s",
            Self::Enumeration => "e",
            Self::Integer => "i",
            Self::Boolean => "b",
            Self::Absent => "n",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CapabilityPureStatus {
    Ok,
    EmptyDocument,
    MissingHeaderRecord,
    DuplicateSingletonRecord,
    UnknownRecordKind,
    UnknownFormatMarker,
    FieldArityMismatch,
    FieldKeyMismatch,
    ValueTagMismatch,
    AbsentValueNotAllowed,
    MissingValuePayload,
    ExtraValuePayload,
    NegativeInteger,
    IntegerOutOfRange,
    UnknownEnumeration,
    MissingRequiredRecord,
    SectionOrderViolation,
    OrdinalSequenceViolation,
    ChildCountMismatch,
    TrailingRecordAfterDocument,
    InconsistentDocumentState,
    InconsistentRecordState,
    InconsistentScopeRelation,
}

impl CapabilityPureStatus {
    /// The `StrEnum` value.
    #[must_use]
    pub const fn value(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::EmptyDocument => "empty_document",
            Self::MissingHeaderRecord => "missing_header_record",
            Self::DuplicateSingletonRecord => "duplicate_singleton_record",
            Self::UnknownRecordKind => "unknown_record_kind",
            Self::UnknownFormatMarker => "unknown_format_marker",
            Self::FieldArityMismatch => "field_arity_mismatch",
            Self::FieldKeyMismatch => "field_key_mismatch",
            Self::ValueTagMismatch => "value_tag_mismatch",
            Self::AbsentValueNotAllowed => "absent_value_not_allowed",
            Self::MissingValuePayload => "missing_value_payload",
            Self::ExtraValuePayload => "extra_value_payload",
            Self::NegativeInteger => "negative_integer",
            Self::IntegerOutOfRange => "integer_out_of_range",
            Self::UnknownEnumeration => "unknown_enumeration",
            Self::MissingRequiredRecord => "missing_required_record",
            Self::SectionOrderViolation => "section_order_violation",
            Self::OrdinalSequenceViolation => "ordinal_sequence_violation",
            Self::ChildCountMismatch => "child_count_mismatch",
            Self::TrailingRecordAfterDocument => "trailing_record_after_document",
            Self::InconsistentDocumentState => "inconsistent_document_state",
            Self::InconsistentRecordState => "inconsistent_record_state",
            Self::InconsistentScopeRelation => "inconsistent_scope_relation",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CapabilityPureValue {
    pub tag: CapabilityPureTag,
    pub text: Option<PyStr>,
    pub integer: Option<i128>,
    pub boolean: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CapabilityPureField {
    pub key: PyStr,
    pub value: CapabilityPureValue,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CapabilityPureRecord {
    pub kind: PyStr,
    pub fields: Vec<CapabilityPureField>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct CapabilityPureDocument {
    pub records: Vec<CapabilityPureRecord>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CapabilityPureOutcome {
    pub status: CapabilityPureStatus,
    pub canonical_bytes: Option<Vec<u8>>,
    pub record_position: Option<usize>,
    pub field_position: Option<usize>,
}

impl CapabilityPureOutcome {
    /// py: `capability_pure_boundary.py`, `CapabilityPureOutcome.__post_init__` (the type checks are type-enforced).
    pub fn __post_init__(&self) -> Result<(), pyvalue::PyError> {
        let fail = |message: &str| {
            Err(pyvalue::PyError { kind: pyvalue::PyErrorKind::ValueError, message: message.to_owned() })
        };
        if self.status == CapabilityPureStatus::Ok {
            if self.canonical_bytes.is_none() {
                return fail("Accepted capability outcomes require canonical bytes");
            }
            if self.record_position.is_some() || self.field_position.is_some() {
                return fail("Accepted capability outcomes carry no coordinates");
            }
        } else if self.canonical_bytes.is_some() {
            return fail("Rejected capability outcomes carry no canonical bytes");
        } else if self.field_position.is_some() && self.record_position.is_none() {
            return fail("A field coordinate requires a record coordinate");
        }
        Ok(())
    }
}

pub const CAPABILITY_PURE_ABSENT: CapabilityPureValue =
    CapabilityPureValue { tag: CapabilityPureTag::Absent, text: None, integer: None, boolean: None };

#[must_use]
pub fn capability_pure_text(value: PyStr) -> CapabilityPureValue {
    CapabilityPureValue { tag: CapabilityPureTag::Text, text: Some(value), ..CAPABILITY_PURE_ABSENT }
}

#[must_use]
pub fn capability_pure_integer(value: i128) -> CapabilityPureValue {
    CapabilityPureValue { tag: CapabilityPureTag::Integer, integer: Some(value), ..CAPABILITY_PURE_ABSENT }
}

#[must_use]
pub fn capability_pure_boolean(value: bool) -> CapabilityPureValue {
    CapabilityPureValue { tag: CapabilityPureTag::Boolean, boolean: Some(value), ..CAPABILITY_PURE_ABSENT }
}

#[must_use]
pub fn capability_pure_enumeration(value: PyStr) -> CapabilityPureValue {
    CapabilityPureValue { tag: CapabilityPureTag::Enumeration, text: Some(value), ..CAPABILITY_PURE_ABSENT }
}

struct KeySpec {
    key: &'static str,
    tag: CapabilityPureTag,
    optional: bool,
    vocabulary: Option<&'static [&'static str]>,
    non_empty: bool,
}

const fn key(key: &'static str, tag: CapabilityPureTag) -> KeySpec {
    KeySpec { key, tag, optional: false, vocabulary: None, non_empty: false }
}

const fn words(key: &'static str, tag: CapabilityPureTag, words: &'static [&'static str]) -> KeySpec {
    KeySpec { vocabulary: Some(words), ..self::key(key, tag) }
}

const fn optional_words(key: &'static str, words: &'static [&'static str]) -> KeySpec {
    KeySpec { optional: true, ..self::words(key, ENUMERATION, words) }
}

const fn non_empty(key: &'static str) -> KeySpec {
    KeySpec { non_empty: true, ..self::key(key, TEXT) }
}

const fn optional_non_empty(key: &'static str) -> KeySpec {
    KeySpec { optional: true, ..non_empty(key) }
}

const TEXT: CapabilityPureTag = CapabilityPureTag::Text;
const INTEGER: CapabilityPureTag = CapabilityPureTag::Integer;
const BOOLEAN: CapabilityPureTag = CapabilityPureTag::Boolean;
const ENUMERATION: CapabilityPureTag = CapabilityPureTag::Enumeration;

const DECLARATIONS: &[&str] = &["undeclared", "declared"];
const PACKAGE_ROLES: &[&str] = &["root", "dependency"];
const COLUMN_VARIANTS: &[&str] = &["undeclared", "blocked", "checked"];
const PROFILE_ORDERS: &[&str] = &["base", "supplied_overlay", "dependency"];
const PROFILE_SCHEMAS: &[&str] = &["pietto.capability-profile.v1"];
const PROFILE_KINDS: &[&str] = &["base", "overlay"];
const TARGET_KINDS: &[&str] = &["database", "extension"];
const OWNER_KINDS: &[&str] = &["compiler", "project"];
const BLOCKER_KINDS: &[&str] = &["profile_not_declared_available", "profile_authority_mismatch"];
const BLOCKER_PROFILE_ROLES: &[&str] = &["selected", "bucket"];
const CAPABILITY_DOMAINS: &[&str] = &[
    "logical_type",
    "literal",
    "parameter",
    "scalar_function",
    "unary_operator",
    "binary_operator",
    "comparison",
    "null_test",
    "clause",
    "aggregate",
    "window_function",
    "expression_stage",
    "conversion",
    "dialect_lowering",
    "extension_signature",
];
const CAPABILITY_SUPPORT: &[&str] = &["supported", "explicitly_unsupported"];
const DISPOSITIONS: &[&str] = &["none", "deferred", "out_of_scope"];
const EVIDENCE_SOURCES: &[&str] = &[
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
];
const REASONS: &[&str] = &[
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
];
const LOOKUP_VARIANTS: &[&str] = &["found", "absent", "unknown", "conflict"];
const REQUIREMENT_STATUSES: &[&str] = &["satisfied", "unsupported", "absent", "unknown", "conflict"];

const PROFILE_FIELDS: &[KeySpec] = &[
    words("schema", ENUMERATION, PROFILE_SCHEMAS),
    non_empty("namespace"),
    non_empty("name"),
    non_empty("profile_release"),
    words("kind", ENUMERATION, PROFILE_KINDS),
    words("target_kind", ENUMERATION, TARGET_KINDS),
    non_empty("database_family"),
    non_empty("target_release"),
    optional_non_empty("extension_identity"),
    optional_non_empty("extension_release"),
];

const KEY_FIELDS: &[KeySpec] = &[
    words("domain", ENUMERATION, CAPABILITY_DOMAINS),
    optional_non_empty("subject"),
    optional_non_empty("operation"),
    key("operands", INTEGER),
    optional_non_empty("context"),
    optional_non_empty("dialect"),
    optional_non_empty("extension"),
];

const AVAILABILITY_FIELDS: &[KeySpec] = &[
    words("owner_kind", ENUMERATION, OWNER_KINDS),
    key("owner_position", INTEGER),
    KeySpec { optional: true, ..key("project_path", TEXT) },
];

const FACT_FIELDS: &[KeySpec] = &[
    words("support", ENUMERATION, CAPABILITY_SUPPORT),
    words("disposition", ENUMERATION, DISPOSITIONS),
    optional_non_empty("disposition_owner"),
    optional_non_empty("disposition_reason"),
    key("evidence", INTEGER),
];

const EVIDENCE_FIELDS: &[KeySpec] = &[
    words("source", ENUMERATION, EVIDENCE_SOURCES),
    non_empty("source_path"),
    non_empty("source_reference"),
    optional_words("reason", REASONS),
    optional_non_empty("dialect"),
    optional_non_empty("backend"),
    optional_non_empty("extension"),
];

/// Each record kind's keys as the Python schema splats them: concatenated
/// segments.
const SCHEMA: &[(&str, &[&[KeySpec]])] = &[
    (
        "inspection",
        &[&[
            key("format", ENUMERATION),
            words("declaration", ENUMERATION, DECLARATIONS),
            key("targets", INTEGER),
            key("requirements", INTEGER),
        ]],
    ),
    (
        "package",
        &[&[
            words("role", ENUMERATION, PACKAGE_ROLES),
            non_empty("namespace"),
            non_empty("name"),
            non_empty("release"),
            non_empty("content_digest"),
        ]],
    ),
    ("requirements", &[&[non_empty("namespace"), non_empty("name"), key("count", INTEGER)]]),
    (
        "target",
        &[&[
            key("target", INTEGER),
            words("variant", ENUMERATION, COLUMN_VARIANTS),
            key("supplied_overlays", INTEGER),
            key("dependency_profiles", INTEGER),
            key("availability", INTEGER),
            key("blockers", INTEGER),
        ]],
    ),
    (
        "target_profile",
        &[
            &[key("target", INTEGER), words("order", ENUMERATION, PROFILE_ORDERS), key("profile", INTEGER)],
            PROFILE_FIELDS,
        ],
    ),
    ("availability", &[&[key("target", INTEGER), key("occurrence", INTEGER)], AVAILABILITY_FIELDS, PROFILE_FIELDS]),
    (
        "blocker",
        &[&[
            key("target", INTEGER),
            key("blocker", INTEGER),
            words("kind", ENUMERATION, BLOCKER_KINDS),
            key("has_bucket", BOOLEAN),
            key("bucket_occurrences", INTEGER),
        ]],
    ),
    (
        "blocker_profile",
        &[
            &[key("target", INTEGER), key("blocker", INTEGER), words("role", TEXT, BLOCKER_PROFILE_ROLES)],
            PROFILE_FIELDS,
        ],
    ),
    (
        "blocker_availability",
        &[
            &[key("target", INTEGER), key("blocker", INTEGER), key("occurrence", INTEGER)],
            AVAILABILITY_FIELDS,
            PROFILE_FIELDS,
        ],
    ),
    ("requirement", &[&[key("requirement", INTEGER)], KEY_FIELDS]),
    ("requirement_operand", &[&[key("requirement", INTEGER), key("operand", INTEGER), non_empty("value")]]),
    (
        "cell",
        &[&[
            key("requirement", INTEGER),
            key("target", INTEGER),
            key("has_check", BOOLEAN),
            optional_words("status", REQUIREMENT_STATUSES),
            key("target_occurrences", INTEGER),
            optional_words("target_lookup", LOOKUP_VARIANTS),
            optional_words("target_reason", REASONS),
            key("target_lookup_facts", INTEGER),
            KeySpec { optional: true, ..key("provider_domain_complete", BOOLEAN) },
            optional_words("provider_unknown_reason", REASONS),
            optional_words("provider_lookup", LOOKUP_VARIANTS),
            optional_words("provider_reason", REASONS),
            key("provider_lookup_facts", INTEGER),
        ]],
    ),
    (
        "target_occurrence",
        &[&[
            key("requirement", INTEGER),
            key("target", INTEGER),
            key("occurrence", INTEGER),
            key("profile", INTEGER),
            non_empty("profile_namespace"),
            non_empty("profile_name"),
            non_empty("profile_release"),
            key("profile_fact", INTEGER),
        ]],
    ),
    (
        "target_fact",
        &[&[key("requirement", INTEGER), key("target", INTEGER), key("occurrence", INTEGER)], KEY_FIELDS, FACT_FIELDS],
    ),
    (
        "target_fact_operand",
        &[&[
            key("requirement", INTEGER),
            key("target", INTEGER),
            key("occurrence", INTEGER),
            key("operand", INTEGER),
            non_empty("value"),
        ]],
    ),
    (
        "target_fact_evidence",
        &[
            &[
                key("requirement", INTEGER),
                key("target", INTEGER),
                key("occurrence", INTEGER),
                key("evidence", INTEGER),
            ],
            EVIDENCE_FIELDS,
        ],
    ),
    (
        "provider_fact",
        &[&[key("requirement", INTEGER), key("target", INTEGER), key("fact", INTEGER)], KEY_FIELDS, FACT_FIELDS],
    ),
    (
        "provider_fact_operand",
        &[&[
            key("requirement", INTEGER),
            key("target", INTEGER),
            key("fact", INTEGER),
            key("operand", INTEGER),
            non_empty("value"),
        ]],
    ),
    (
        "provider_fact_evidence",
        &[
            &[key("requirement", INTEGER), key("target", INTEGER), key("fact", INTEGER), key("evidence", INTEGER)],
            EVIDENCE_FIELDS,
        ],
    ),
];

/// `CAPABILITY_PURE_RECORD_KINDS`: the schema's record kinds in declared order.
pub const CAPABILITY_PURE_RECORD_KINDS: [&str; 19] = [
    "inspection",
    "package",
    "requirements",
    "target",
    "target_profile",
    "availability",
    "blocker",
    "blocker_profile",
    "blocker_availability",
    "requirement",
    "requirement_operand",
    "cell",
    "target_occurrence",
    "target_fact",
    "target_fact_operand",
    "target_fact_evidence",
    "provider_fact",
    "provider_fact_operand",
    "provider_fact_evidence",
];

const SINGLETONS: [&str; 3] = ["inspection", "package", "requirements"];

fn schema(kind: &PyStr) -> Option<&'static [&'static [KeySpec]]> {
    SCHEMA.iter().find(|(name, _)| is(kind, name)).map(|(_, keys)| *keys)
}

fn singleton(kind: &PyStr) -> bool {
    SINGLETONS.iter().any(|name| is(kind, name))
}

type Rejected<T> = Result<T, CapabilityPureOutcome>;
/// `_Profile`: eight texts, then the optional extension identity and release.
type Profile<'a> = [Option<&'a PyStr>; 10];
type Scope<'a> = &'a [(&'a str, i128)];

/// `_Key`: domain, subject, operation, operands, context, dialect, extension.
#[derive(PartialEq)]
struct Key<'a> {
    domain: Option<&'a PyStr>,
    subject: Option<&'a PyStr>,
    operation: Option<&'a PyStr>,
    operands: Vec<&'a PyStr>,
    context: Option<&'a PyStr>,
    dialect: Option<&'a PyStr>,
    extension: Option<&'a PyStr>,
}

struct TargetLedger<'a> {
    variant: &'a PyStr,
    dependency_profiles: Vec<Profile<'a>>,
}

struct AvailabilityEntry<'a> {
    owner_kind: &'a PyStr,
    owner_position: i128,
    project_path: Option<&'a PyStr>,
    profile: Profile<'a>,
    record_position: usize,
}

impl AvailabilityEntry<'_> {
    /// `_availability_authority`.
    fn authority(&self) -> (&PyStr, i128, Option<&PyStr>, &Profile<'_>) {
        (self.owner_kind, self.owner_position, self.project_path, &self.profile)
    }
}

const fn reject(
    status: CapabilityPureStatus,
    record_position: Option<usize>,
    field_position: Option<usize>,
) -> CapabilityPureOutcome {
    CapabilityPureOutcome { status, canonical_bytes: None, record_position, field_position }
}

const fn at(status: CapabilityPureStatus, record: usize) -> CapabilityPureOutcome {
    reject(status, Some(record), None)
}

const fn at_field(status: CapabilityPureStatus, record: usize, field: usize) -> CapabilityPureOutcome {
    reject(status, Some(record), Some(field))
}

fn validate_value(value: &CapabilityPureValue, declared: &KeySpec, record: usize, field: usize) -> Rejected<()> {
    use CapabilityPureStatus as S;
    let fail = |status| Err(at_field(status, record, field));
    if value.tag == CapabilityPureTag::Absent {
        if !declared.optional {
            return fail(S::AbsentValueNotAllowed);
        }
        if value.text.is_some() || value.integer.is_some() || value.boolean.is_some() {
            return fail(S::ExtraValuePayload);
        }
        return Ok(());
    }
    if value.tag != declared.tag {
        return fail(S::ValueTagMismatch);
    }
    match value.tag {
        CapabilityPureTag::Text | CapabilityPureTag::Enumeration => {
            let Some(text) = &value.text else {
                return fail(S::MissingValuePayload);
            };
            if value.integer.is_some() || value.boolean.is_some() {
                return fail(S::ExtraValuePayload);
            }
            if declared.non_empty && text.is_empty() {
                return fail(S::InconsistentRecordState);
            }
            if let Some(words) = declared.vocabulary
                && !words.iter().any(|word| is(text, word))
            {
                return fail(S::UnknownEnumeration);
            }
        }
        CapabilityPureTag::Integer => {
            let Some(integer) = value.integer else {
                return fail(S::MissingValuePayload);
            };
            if value.text.is_some() || value.boolean.is_some() {
                return fail(S::ExtraValuePayload);
            }
            if integer < 0 {
                return fail(S::NegativeInteger);
            }
            if integer > CAPABILITY_PURE_MAX_INTEGER {
                return fail(S::IntegerOutOfRange);
            }
        }
        CapabilityPureTag::Boolean | CapabilityPureTag::Absent => {
            if value.boolean.is_none() {
                return fail(S::MissingValuePayload);
            }
            if value.text.is_some() || value.integer.is_some() {
                return fail(S::ExtraValuePayload);
            }
        }
    }
    Ok(())
}

fn validate_fields(record: &CapabilityPureRecord, record_position: usize, segments: &[&[KeySpec]]) -> Rejected<()> {
    let declared_count: usize = segments.iter().map(|segment| segment.len()).sum();
    if record.fields.len() != declared_count {
        return Err(at(CapabilityPureStatus::FieldArityMismatch, record_position));
    }
    for (field_position, (field, declared)) in record.fields.iter().zip(segments.iter().copied().flatten()).enumerate()
    {
        if !is(&field.key, declared.key) {
            return Err(at_field(CapabilityPureStatus::FieldKeyMismatch, record_position, field_position));
        }
        validate_value(&field.value, declared, record_position, field_position)?;
    }
    Ok(())
}

fn expect<'a>(
    records: &'a [CapabilityPureRecord],
    position: usize,
    kind: &str,
    parent_position: usize,
    child: bool,
) -> Rejected<&'a CapabilityPureRecord> {
    use CapabilityPureStatus as S;
    let Some(record) = records.get(position) else {
        return Err(at(if child { S::ChildCountMismatch } else { S::MissingRequiredRecord }, parent_position));
    };
    let Some(segments) = schema(&record.kind) else {
        return Err(at(S::UnknownRecordKind, position));
    };
    if !is(&record.kind, kind) {
        if singleton(&record.kind) {
            return Err(at(S::DuplicateSingletonRecord, position));
        }
        return Err(if child {
            at(S::ChildCountMismatch, parent_position)
        } else {
            at(S::SectionOrderViolation, position)
        });
    }
    validate_fields(record, position, segments)?;
    Ok(record)
}

fn value<'a>(record: &'a CapabilityPureRecord, key: &str) -> &'a CapabilityPureValue {
    record
        .fields
        .iter()
        .find(|field| is(&field.key, key))
        .map(|field| &field.value)
        .expect("A validated capability record always carries its declared key")
}

fn text_value<'a>(record: &'a CapabilityPureRecord, key: &str) -> &'a PyStr {
    value(record, key).text.as_ref().expect("A validated capability text value cannot be absent")
}

fn optional_text(value: &CapabilityPureValue) -> Option<&PyStr> {
    if value.tag == CapabilityPureTag::Absent { None } else { value.text.as_ref() }
}

fn optional_text_value<'a>(record: &'a CapabilityPureRecord, key: &str) -> Option<&'a PyStr> {
    optional_text(value(record, key))
}

fn integer_value(record: &CapabilityPureRecord, key: &str) -> i128 {
    value(record, key).integer.expect("A validated capability integer cannot be absent")
}

fn boolean_value(record: &CapabilityPureRecord, key: &str) -> bool {
    value(record, key).boolean.expect("A validated capability boolean cannot be absent")
}

fn optional_boolean_value(record: &CapabilityPureRecord, key: &str) -> Option<bool> {
    let value = value(record, key);
    if value.tag == CapabilityPureTag::Absent { None } else { value.boolean }
}

fn is_absent(record: &CapabilityPureRecord, key: &str) -> bool {
    value(record, key).tag == CapabilityPureTag::Absent
}

/// Python `optional == literal` where `optional` may be `None`.
fn is_opt(text: Option<&PyStr>, literal: &str) -> bool {
    text.is_some_and(|text| is(text, literal))
}

fn int(position: usize) -> i128 {
    i128::try_from(position).unwrap_or(i128::MAX)
}

fn index(position: i128) -> usize {
    usize::try_from(position).unwrap_or(usize::MAX)
}

fn profile(record: &CapabilityPureRecord, offset: usize) -> Profile<'_> {
    let values = &record.fields[offset..];
    std::array::from_fn(|i| if i < 8 { values[i].value.text.as_ref() } else { optional_text(&values[i].value) })
}

fn profile_reference<'a, 'b>(profile: &'b Profile<'a>) -> &'b [Option<&'a PyStr>] {
    &profile[1..4]
}

fn profile_is_coherent(profile: &Profile<'_>, record_position: usize, field_offset: usize) -> Rejected<()> {
    let (kind, target_kind, extension, ext_release) = (profile[4], profile[5], profile[8], profile[9]);
    let coherent = if is_opt(kind, "base") {
        is_opt(target_kind, "database") && extension.is_none() && ext_release.is_none()
    } else {
        is_opt(target_kind, "extension") && extension.is_some() && ext_release.is_some()
    };
    if coherent {
        Ok(())
    } else {
        Err(at_field(CapabilityPureStatus::InconsistentRecordState, record_position, field_offset + 4))
    }
}

fn scope_matches(record: &CapabilityPureRecord, expected: Scope<'_>) -> bool {
    expected.iter().all(|(key, value)| integer_value(record, key) == *value)
}

/// `_parse_profile_record`: the coherence rejection comes after the profile.
fn parse_profile_record<'a>(
    records: &'a [CapabilityPureRecord],
    position: usize,
    target_position: i128,
    order: &str,
    profile_position: i128,
    parent_position: usize,
) -> Rejected<(usize, Profile<'a>)> {
    use CapabilityPureStatus as S;
    let record = expect(records, position, "target_profile", parent_position, true)?;
    if integer_value(record, "target") != target_position {
        return Err(at_field(S::InconsistentScopeRelation, position, 0));
    }
    if !is(text_value(record, "order"), order) {
        return Err(at_field(S::SectionOrderViolation, position, 1));
    }
    if integer_value(record, "profile") != profile_position {
        return Err(at_field(S::OrdinalSequenceViolation, position, 2));
    }
    let profile = profile(record, 3);
    profile_is_coherent(&profile, position, 3)?;
    Ok((position + 1, profile))
}

fn parse_availability_record<'a>(
    records: &'a [CapabilityPureRecord],
    position: usize,
    kind: &str,
    scope: Scope<'_>,
    occurrence_position: i128,
    parent_position: usize,
) -> Rejected<(usize, AvailabilityEntry<'a>)> {
    use CapabilityPureStatus as S;
    let record = expect(records, position, kind, parent_position, true)?;
    if !scope_matches(record, scope) {
        return Err(at(S::InconsistentScopeRelation, position));
    }
    let ordinal_field = scope.len();
    if integer_value(record, "occurrence") != occurrence_position {
        return Err(at_field(S::OrdinalSequenceViolation, position, ordinal_field));
    }
    let owner_field = ordinal_field + 1;
    let path_field = owner_field + 2;
    let owner_kind = text_value(record, "owner_kind");
    let project_path = optional_text_value(record, "project_path");
    if (is(owner_kind, "compiler") && project_path.is_some()) || (is(owner_kind, "project") && project_path.is_none()) {
        return Err(at_field(S::InconsistentRecordState, position, path_field));
    }
    let profile_offset = path_field + 1;
    let profile = profile(record, profile_offset);
    profile_is_coherent(&profile, position, profile_offset)?;
    Ok((
        position + 1,
        AvailabilityEntry {
            owner_kind,
            owner_position: integer_value(record, "owner_position"),
            project_path,
            profile,
            record_position: position,
        },
    ))
}

fn parse_blocker(
    records: &[CapabilityPureRecord],
    mut position: usize,
    target_position: i128,
    blocker_position: i128,
    dependency_profiles: &[Profile<'_>],
    availability: &[AvailabilityEntry<'_>],
    parent_position: usize,
) -> Rejected<usize> {
    use CapabilityPureStatus as S;
    let blocker = expect(records, position, "blocker", parent_position, true)?;
    let blocker_record_position = position;
    if integer_value(blocker, "target") != target_position {
        return Err(at_field(S::InconsistentScopeRelation, position, 0));
    }
    if integer_value(blocker, "blocker") != blocker_position {
        return Err(at_field(S::OrdinalSequenceViolation, position, 1));
    }
    let blocker_kind = text_value(blocker, "kind");
    let has_bucket = boolean_value(blocker, "has_bucket");
    let bucket_count = integer_value(blocker, "bucket_occurrences");
    position += 1;
    let scope: Scope<'_> = &[("target", target_position), ("blocker", blocker_position)];

    let selected = expect(records, position, "blocker_profile", blocker_record_position, true)?;
    if !scope_matches(selected, scope) {
        return Err(at(S::InconsistentScopeRelation, position));
    }
    if !is(text_value(selected, "role"), "selected") {
        return Err(at_field(S::InconsistentRecordState, position, 2));
    }
    let selected_profile = profile(selected, 3);
    profile_is_coherent(&selected_profile, position, 3)?;
    if dependency_profiles.iter().filter(|profile| **profile == selected_profile).count() != 1 {
        return Err(at(S::InconsistentScopeRelation, position));
    }
    position += 1;

    let mut bucket_profile = None;
    if has_bucket {
        let bucket = expect(records, position, "blocker_profile", blocker_record_position, true)?;
        if !scope_matches(bucket, scope) {
            return Err(at(S::InconsistentScopeRelation, position));
        }
        if !is(text_value(bucket, "role"), "bucket") {
            return Err(at_field(S::InconsistentRecordState, position, 2));
        }
        let profile = profile(bucket, 3);
        profile_is_coherent(&profile, position, 3)?;
        if profile_reference(&profile) != profile_reference(&selected_profile) {
            return Err(at(S::InconsistentScopeRelation, position));
        }
        bucket_profile = Some(profile);
        position += 1;
    }

    let mut bucket_entries = Vec::new();
    for occurrence_position in 0..bucket_count {
        let occurrence;
        (position, occurrence) = parse_availability_record(
            records,
            position,
            "blocker_availability",
            scope,
            occurrence_position,
            blocker_record_position,
        )?;
        if bucket_profile.is_none_or(|bucket| occurrence.profile != bucket) {
            return Err(at(S::InconsistentScopeRelation, position - 1));
        }
        bucket_entries.push(occurrence);
    }

    let expected_bucket = availability
        .iter()
        .filter(|occurrence| profile_reference(&occurrence.profile) == profile_reference(&selected_profile));
    if !bucket_entries.iter().map(AvailabilityEntry::authority).eq(expected_bucket.map(AvailabilityEntry::authority)) {
        return Err(at(S::InconsistentScopeRelation, blocker_record_position));
    }

    let coherent = if is(blocker_kind, "profile_not_declared_available") {
        !has_bucket && bucket_profile.is_none() && bucket_count == 0
    } else {
        has_bucket && bucket_profile.is_some() && bucket_count > 0
    };
    if !coherent {
        return Err(at(S::InconsistentRecordState, blocker_record_position));
    }
    Ok(position)
}

fn parse_target<'a>(
    records: &'a [CapabilityPureRecord],
    mut position: usize,
    target_position: i128,
    declaration: &PyStr,
) -> Rejected<(usize, TargetLedger<'a>)> {
    use CapabilityPureStatus as S;
    let target = expect(records, position, "target", 0, false)?;
    let target_record_position = position;
    if integer_value(target, "target") != target_position {
        return Err(at_field(S::OrdinalSequenceViolation, position, 0));
    }
    let variant = text_value(target, "variant");
    let supplied_count = integer_value(target, "supplied_overlays");
    let dependency_count = integer_value(target, "dependency_profiles");
    let availability_count = integer_value(target, "availability");
    let blocker_count = integer_value(target, "blockers");
    if dependency_count == 0 {
        return Err(at_field(S::InconsistentRecordState, position, 3));
    }
    position += 1;

    let base;
    (position, base) = parse_profile_record(records, position, target_position, "base", 0, target_record_position)?;
    if !is_opt(base[4], "base") {
        return Err(at_field(S::InconsistentRecordState, position - 1, 7));
    }

    let mut supplied = Vec::new();
    for profile_position in 0..supplied_count {
        let profile;
        (position, profile) = parse_profile_record(
            records,
            position,
            target_position,
            "supplied_overlay",
            profile_position,
            target_record_position,
        )?;
        if !is_opt(profile[4], "overlay") {
            return Err(at_field(S::InconsistentRecordState, position - 1, 7));
        }
        supplied.push(profile);
    }

    let mut dependency_profiles = Vec::new();
    for profile_position in 0..dependency_count {
        let profile;
        (position, profile) = parse_profile_record(
            records,
            position,
            target_position,
            "dependency",
            profile_position,
            target_record_position,
        )?;
        dependency_profiles.push(profile);
    }
    if dependency_profiles[0] != base || !is_opt(dependency_profiles[0][4], "base") {
        return Err(at(S::InconsistentScopeRelation, target_record_position));
    }
    let dependency_overlays = &dependency_profiles[1..];
    if dependency_overlays.len() != supplied.len()
        || supplied
            .iter()
            .any(|profile| dependency_overlays.iter().filter(|candidate| *candidate == profile).count() != 1)
    {
        return Err(at(S::InconsistentScopeRelation, target_record_position));
    }

    let mut availability_entries: Vec<AvailabilityEntry<'a>> = Vec::new();
    let mut next_owner_position = [0_i128; 2];
    let mut seen_project = false;
    let mut project_path: Option<&PyStr> = None;
    for occurrence_position in 0..availability_count {
        let entry;
        (position, entry) = parse_availability_record(
            records,
            position,
            "availability",
            &[("target", target_position)],
            occurrence_position,
            target_record_position,
        )?;
        let compiler = is(entry.owner_kind, "compiler");
        if compiler {
            if seen_project {
                return Err(at_field(S::SectionOrderViolation, entry.record_position, 2));
            }
        } else {
            seen_project = true;
            if project_path.is_none() {
                project_path = entry.project_path;
            } else if entry.project_path != project_path {
                return Err(at_field(S::InconsistentScopeRelation, entry.record_position, 4));
            }
        }
        let owner = usize::from(!compiler);
        if entry.owner_position != next_owner_position[owner] {
            return Err(at_field(S::OrdinalSequenceViolation, entry.record_position, 3));
        }
        next_owner_position[owner] += 1;
        availability_entries.push(entry);
    }

    for blocker_position in 0..blocker_count {
        position = parse_blocker(
            records,
            position,
            target_position,
            blocker_position,
            &dependency_profiles,
            &availability_entries,
            target_record_position,
        )?;
    }

    let coherent = if is(declaration, "undeclared") {
        is(variant, "undeclared") && blocker_count == 0
    } else if is(variant, "blocked") {
        blocker_count > 0
    } else {
        is(variant, "checked")
            && blocker_count == 0
            && dependency_profiles
                .iter()
                .all(|profile| availability_entries.iter().any(|available| available.profile == *profile))
    };
    if !coherent {
        return Err(at(S::InconsistentDocumentState, target_record_position));
    }
    Ok((position, TargetLedger { variant, dependency_profiles }))
}

fn parse_operands<'a>(
    records: &'a [CapabilityPureRecord],
    mut position: usize,
    kind: &str,
    scope: Scope<'_>,
    count: i128,
    parent_position: usize,
) -> Rejected<(usize, Vec<&'a PyStr>)> {
    use CapabilityPureStatus as S;
    let mut operands = Vec::new();
    for operand_position in 0..count {
        let operand = expect(records, position, kind, parent_position, true)?;
        if !scope_matches(operand, scope) {
            return Err(at(S::InconsistentScopeRelation, position));
        }
        if integer_value(operand, "operand") != operand_position {
            return Err(at_field(S::OrdinalSequenceViolation, position, scope.len()));
        }
        operands.push(text_value(operand, "value"));
        position += 1;
    }
    Ok((position, operands))
}

fn parse_key<'a>(
    records: &'a [CapabilityPureRecord],
    position: usize,
    record: &'a CapabilityPureRecord,
    offset: usize,
    operand_kind: &str,
    scope: Scope<'_>,
    parent_position: usize,
) -> Rejected<(usize, Key<'a>)> {
    use CapabilityPureStatus as S;
    let fields = &record.fields[offset..offset + KEY_FIELDS.len()];
    let optional = |index: usize| optional_text(&fields[index].value);
    let (subject, operation, dialect, extension) = (optional(1), optional(2), optional(5), optional(6));
    if subject.is_none() && operation.is_none() {
        return Err(at_field(S::InconsistentRecordState, parent_position, offset + 1));
    }
    if extension.is_some() && dialect.is_none() {
        return Err(at_field(S::InconsistentRecordState, parent_position, offset + 6));
    }
    let operand_count = fields[3].value.integer.unwrap_or(0);
    let (position, operands) = parse_operands(records, position, operand_kind, scope, operand_count, parent_position)?;
    let key = Key {
        domain: fields[0].value.text.as_ref(),
        subject,
        operation,
        operands,
        context: optional(4),
        dialect,
        extension,
    };
    Ok((position, key))
}

fn parse_evidence(
    records: &[CapabilityPureRecord],
    position: usize,
    kind: &str,
    scope: Scope<'_>,
    evidence_position: i128,
    parent_position: usize,
) -> Rejected<usize> {
    use CapabilityPureStatus as S;
    let evidence = expect(records, position, kind, parent_position, true)?;
    if !scope_matches(evidence, scope) {
        return Err(at(S::InconsistentScopeRelation, position));
    }
    if integer_value(evidence, "evidence") != evidence_position {
        return Err(at_field(S::OrdinalSequenceViolation, position, scope.len()));
    }
    let dialect = optional_text_value(evidence, "dialect");
    let extension = optional_text_value(evidence, "extension");
    if extension.is_some() && dialect.is_none() {
        return Err(at(S::InconsistentRecordState, position));
    }
    Ok(position + 1)
}

#[expect(clippy::too_many_arguments, reason = "mirrors _parse_fact")]
fn parse_fact(
    records: &[CapabilityPureRecord],
    position: usize,
    fact_kind: &str,
    operand_kind: &str,
    evidence_kind: &str,
    scope: Scope<'_>,
    expected_key: &Key<'_>,
    parent_position: usize,
) -> Rejected<usize> {
    use CapabilityPureStatus as S;
    let fact = expect(records, position, fact_kind, parent_position, true)?;
    let fact_record_position = position;
    if !scope_matches(fact, scope) {
        return Err(at(S::InconsistentScopeRelation, position));
    }
    let (mut position, key) =
        parse_key(records, position + 1, fact, scope.len(), operand_kind, scope, fact_record_position)?;
    if key != *expected_key {
        return Err(at(S::InconsistentScopeRelation, fact_record_position));
    }
    let disposition = text_value(fact, "disposition");
    let owner = optional_text_value(fact, "disposition_owner");
    let reason = optional_text_value(fact, "disposition_reason");
    let coherent =
        if is(disposition, "none") { owner.is_none() && reason.is_none() } else { owner.is_some() && reason.is_some() };
    if !coherent {
        return Err(at(S::InconsistentRecordState, fact_record_position));
    }
    let evidence_count = integer_value(fact, "evidence");
    if evidence_count == 0 {
        return Err(at(S::InconsistentRecordState, fact_record_position));
    }
    for evidence_position in 0..evidence_count {
        position = parse_evidence(records, position, evidence_kind, scope, evidence_position, fact_record_position)?;
    }
    Ok(position)
}

fn lookup_posture(variant: &PyStr, reason: Option<&PyStr>, fact_count: i128, record_position: usize) -> Rejected<()> {
    let coherent = if is(variant, "found") {
        reason.is_none() && fact_count == 1
    } else if is(variant, "absent") {
        is_opt(reason, "no_catalog_entry") && fact_count == 0
    } else if is(variant, "unknown") {
        reason.is_some_and(|reason| !is(reason, "no_catalog_entry") && !is(reason, "conflicting_evidence"))
            && fact_count == 0
    } else {
        is_opt(reason, "conflicting_evidence") && fact_count >= 2
    };
    if coherent { Ok(()) } else { Err(at(CapabilityPureStatus::InconsistentRecordState, record_position)) }
}

#[expect(clippy::too_many_arguments, reason = "mirrors _parse_target_occurrence")]
fn parse_target_occurrence(
    records: &[CapabilityPureRecord],
    position: usize,
    requirement_position: i128,
    target_position: i128,
    occurrence_position: i128,
    target: &TargetLedger<'_>,
    requirement_key: &Key<'_>,
    parent_position: usize,
) -> Rejected<usize> {
    use CapabilityPureStatus as S;
    let occurrence = expect(records, position, "target_occurrence", parent_position, true)?;
    let occurrence_record_position = position;
    if !scope_matches(occurrence, &[("requirement", requirement_position), ("target", target_position)]) {
        return Err(at(S::InconsistentScopeRelation, position));
    }
    if integer_value(occurrence, "occurrence") != occurrence_position {
        return Err(at_field(S::OrdinalSequenceViolation, position, 2));
    }
    let profile_position = integer_value(occurrence, "profile");
    if profile_position >= int(target.dependency_profiles.len()) {
        return Err(at_field(S::InconsistentScopeRelation, position, 3));
    }
    let profile = &target.dependency_profiles[index(profile_position)];
    let reference = [
        Some(text_value(occurrence, "profile_namespace")),
        Some(text_value(occurrence, "profile_name")),
        Some(text_value(occurrence, "profile_release")),
    ];
    if reference[..] != *profile_reference(profile) {
        return Err(at(S::InconsistentScopeRelation, position));
    }
    let fact_scope: Scope<'_> =
        &[("requirement", requirement_position), ("target", target_position), ("occurrence", occurrence_position)];
    parse_fact(
        records,
        position + 1,
        "target_fact",
        "target_fact_operand",
        "target_fact_evidence",
        fact_scope,
        requirement_key,
        occurrence_record_position,
    )
}

fn parse_cell(
    records: &[CapabilityPureRecord],
    mut position: usize,
    requirement_position: i128,
    target_position: i128,
    target: &TargetLedger<'_>,
    requirement_key: &Key<'_>,
    parent_position: usize,
) -> Rejected<usize> {
    use CapabilityPureStatus as S;
    let cell = expect(records, position, "cell", parent_position, true)?;
    let cell_record_position = position;
    if !scope_matches(cell, &[("requirement", requirement_position), ("target", target_position)]) {
        return Err(at(S::InconsistentScopeRelation, position));
    }
    let has_check = boolean_value(cell, "has_check");
    let target_occurrence_count = integer_value(cell, "target_occurrences");
    let target_fact_count = integer_value(cell, "target_lookup_facts");
    let provider_fact_count = integer_value(cell, "provider_lookup_facts");
    let expected_check = if is(target.variant, "blocked") {
        false
    } else if is(target.variant, "checked") {
        true
    } else {
        return Err(at(S::InconsistentDocumentState, position));
    };
    if has_check != expected_check {
        return Err(at_field(S::InconsistentRecordState, position, 2));
    }
    if !has_check {
        const OPTIONAL_FIELDS: [&str; 7] = [
            "status",
            "target_lookup",
            "target_reason",
            "provider_domain_complete",
            "provider_unknown_reason",
            "provider_lookup",
            "provider_reason",
        ];
        if target_occurrence_count != 0
            || target_fact_count != 0
            || provider_fact_count != 0
            || OPTIONAL_FIELDS.iter().any(|key| !is_absent(cell, key))
        {
            return Err(at(S::InconsistentRecordState, position));
        }
        return Ok(position + 1);
    }

    const REQUIRED_FIELDS: [&str; 4] = ["status", "target_lookup", "provider_domain_complete", "provider_lookup"];
    if REQUIRED_FIELDS.iter().any(|key| is_absent(cell, key)) {
        return Err(at(S::InconsistentRecordState, position));
    }
    let target_lookup = text_value(cell, "target_lookup");
    let target_reason = optional_text_value(cell, "target_reason");
    lookup_posture(target_lookup, target_reason, target_fact_count, position)?;
    if target_fact_count != target_occurrence_count {
        return Err(at(S::InconsistentRecordState, position));
    }
    position += 1;
    for occurrence_position in 0..target_occurrence_count {
        position = parse_target_occurrence(
            records,
            position,
            requirement_position,
            target_position,
            occurrence_position,
            target,
            requirement_key,
            cell_record_position,
        )?;
    }

    let provider_lookup = text_value(cell, "provider_lookup");
    let provider_reason = optional_text_value(cell, "provider_reason");
    lookup_posture(provider_lookup, provider_reason, provider_fact_count, cell_record_position)?;
    let domain_complete = optional_boolean_value(cell, "provider_domain_complete")
        .expect("a checked cell carries provider_domain_complete");
    let unknown_reason = optional_text_value(cell, "provider_unknown_reason");
    if is_opt(unknown_reason, "no_catalog_entry") || is_opt(unknown_reason, "conflicting_evidence") {
        return Err(at(S::InconsistentRecordState, cell_record_position));
    }
    let mut coherent = if domain_complete {
        unknown_reason.is_none() && !is(provider_lookup, "unknown")
    } else {
        !is(provider_lookup, "absent")
    };
    if is(provider_lookup, "unknown") {
        coherent = coherent
            && match unknown_reason {
                None => is_opt(provider_reason, "not_evidenced"),
                Some(unknown) => provider_reason == Some(unknown),
            };
    }
    if !coherent {
        return Err(at(S::InconsistentRecordState, cell_record_position));
    }
    for fact_position in 0..provider_fact_count {
        let fact_scope: Scope<'_> =
            &[("requirement", requirement_position), ("target", target_position), ("fact", fact_position)];
        position = parse_fact(
            records,
            position,
            "provider_fact",
            "provider_fact_operand",
            "provider_fact_evidence",
            fact_scope,
            requirement_key,
            cell_record_position,
        )?;
    }
    Ok(position)
}

fn parse_requirement(
    records: &[CapabilityPureRecord],
    position: usize,
    requirement_position: i128,
    targets: &[TargetLedger<'_>],
) -> Rejected<usize> {
    let requirement = expect(records, position, "requirement", 0, false)?;
    let requirement_record_position = position;
    if integer_value(requirement, "requirement") != requirement_position {
        return Err(at_field(CapabilityPureStatus::OrdinalSequenceViolation, position, 0));
    }
    let (mut position, key) = parse_key(
        records,
        position + 1,
        requirement,
        1,
        "requirement_operand",
        &[("requirement", requirement_position)],
        requirement_record_position,
    )?;
    for (target_position, target) in targets.iter().enumerate() {
        position = parse_cell(
            records,
            position,
            requirement_position,
            int(target_position),
            target,
            &key,
            requirement_record_position,
        )?;
    }
    Ok(position)
}

/// Evaluate one immutable capability document without ambient state.
#[must_use]
pub fn evaluate_capability_document(document: &CapabilityPureDocument) -> CapabilityPureOutcome {
    evaluate(document).unwrap_or_else(|rejection| rejection)
}

fn evaluate(document: &CapabilityPureDocument) -> Rejected<CapabilityPureOutcome> {
    use CapabilityPureStatus as S;
    let records = &document.records[..];
    let Some(header) = records.first() else {
        return Err(reject(S::EmptyDocument, None, None));
    };
    let Some(header_schema) = schema(&header.kind).filter(|_| is(&header.kind, "inspection")) else {
        return Err(at(S::MissingHeaderRecord, 0));
    };
    validate_fields(header, 0, header_schema)?;
    if !is(text_value(header, "format"), CAPABILITY_PURE_FORMAT_MARKER) {
        return Err(at_field(S::UnknownFormatMarker, 0, 0));
    }
    let declaration = text_value(header, "declaration");
    let target_count = integer_value(header, "targets");
    let requirement_count = integer_value(header, "requirements");
    if is(declaration, "undeclared") && requirement_count != 0 {
        return Err(at(S::InconsistentDocumentState, 0));
    }

    let mut position = 1;
    expect(records, position, "package", 0, false)?;
    position += 1;

    if is(declaration, "declared") {
        let requirements = expect(records, position, "requirements", 0, false)?;
        if integer_value(requirements, "count") != requirement_count {
            return Err(at_field(S::InconsistentDocumentState, position, 2));
        }
        position += 1;
    } else if records.get(position).is_some_and(|record| is(&record.kind, "requirements")) {
        return Err(at(S::InconsistentDocumentState, position));
    }

    let mut targets = Vec::new();
    for target_position in 0..target_count {
        let target;
        (position, target) = parse_target(records, position, target_position, declaration)?;
        targets.push(target);
    }

    for requirement_position in 0..requirement_count {
        position = parse_requirement(records, position, requirement_position, &targets)?;
    }

    if let Some(trailing) = records.get(position) {
        if schema(&trailing.kind).is_none() {
            return Err(at(S::UnknownRecordKind, position));
        }
        if singleton(&trailing.kind) {
            return Err(at(S::DuplicateSingletonRecord, position));
        }
        return Err(at(S::TrailingRecordAfterDocument, position));
    }
    Ok(CapabilityPureOutcome {
        status: S::Ok,
        canonical_bytes: Some(encode_document(document)),
        record_position: None,
        field_position: None,
    })
}

/// `encode_capability_pure_value`: one value's canonical token, or the
/// Python `ValueError` message.
pub fn encode_capability_pure_value(value: &CapabilityPureValue) -> Result<String, &'static str> {
    match value.tag {
        CapabilityPureTag::Absent => {
            if value.text.is_some() || value.integer.is_some() || value.boolean.is_some() {
                Err("Absent capability values carry no payload")
            } else {
                Ok("n:".to_owned())
            }
        }
        CapabilityPureTag::Text | CapabilityPureTag::Enumeration => {
            let text = value.text.as_ref().ok_or("Capability text values require their payload")?;
            let prefix = if value.tag == CapabilityPureTag::Text { "s" } else { "e" };
            Ok(format!("{prefix}:{}", escape(text)))
        }
        CapabilityPureTag::Integer => match value.integer {
            Some(integer) if integer >= 0 => Ok(format!("i:{integer}")),
            _ => Err("Capability integer values require non-negative payloads"),
        },
        CapabilityPureTag::Boolean => match value.boolean {
            Some(boolean) => Ok(if boolean { "b:true" } else { "b:false" }.to_owned()),
            None => Err("Capability boolean values require their payload"),
        },
    }
}

fn encode_document(document: &CapabilityPureDocument) -> Vec<u8> {
    let mut out = String::new();
    for record in &document.records {
        out.push_str(schema_name(&record.kind));
        for field in &record.fields {
            out.push('\t');
            out.push_str(schema_name(&field.key));
            out.push('=');
            out.push_str(
                &encode_capability_pure_value(&field.value)
                    .expect("An accepted capability document encodes every value."),
            );
        }
        out.push('\n');
    }
    out.into_bytes()
}

/// Record kinds and keys are written raw (Python does not escape them); an
/// accepted document only holds schema names, so they are plain UTF-8.
fn schema_name(name: &PyStr) -> &str {
    name.as_str().expect("An accepted capability document holds only schema names.")
}
