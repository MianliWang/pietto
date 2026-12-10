//! Mirror of `pietto._project.package_pure_boundary`: the private total pure
//! boundary for canonical package inspection records.

use pyvalue::PyStr;

use crate::text::{escape, is};

pub const PACKAGE_PURE_FORMAT_MARKER: &str = "pietto.package-inspection.v1";
pub const PACKAGE_PURE_MAX_INTEGER: i128 = (1 << 63) - 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PackagePureTag {
    Text,
    Integer,
    Enumeration,
    Absent,
}

impl PackagePureTag {
    /// The `StrEnum` value.
    #[must_use]
    pub const fn value(self) -> &'static str {
        match self {
            Self::Text => "s",
            Self::Integer => "i",
            Self::Enumeration => "e",
            Self::Absent => "n",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PackagePureStatus {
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
    InvalidSha256,
    MissingRequiredRecord,
    SectionOrderViolation,
    OrdinalSequenceViolation,
    ChildCountMismatch,
    TrailingRecordAfterDocument,
    InconsistentDocumentState,
    InconsistentRecordState,
    InconsistentScopeRelation,
}

impl PackagePureStatus {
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
            Self::InvalidSha256 => "invalid_sha256",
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
pub struct PackagePureValue {
    pub tag: PackagePureTag,
    pub text: Option<PyStr>,
    pub integer: Option<i128>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PackagePureField {
    pub key: PyStr,
    pub value: PackagePureValue,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PackagePureRecord {
    pub kind: PyStr,
    pub fields: Vec<PackagePureField>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct PackagePureDocument {
    pub records: Vec<PackagePureRecord>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PackagePureOutcome {
    pub status: PackagePureStatus,
    pub canonical_bytes: Option<Vec<u8>>,
    pub record_position: Option<usize>,
    pub field_position: Option<usize>,
}

impl PackagePureOutcome {
    /// py: `package_pure_boundary.py`, `PackagePureOutcome.__post_init__` (the type checks are type-enforced).
    pub fn __post_init__(&self) -> Result<(), pyvalue::PyError> {
        let fail = |message: &str| {
            Err(pyvalue::PyError { kind: pyvalue::PyErrorKind::ValueError, message: message.to_owned() })
        };
        if self.status == PackagePureStatus::Ok {
            if self.canonical_bytes.is_none() {
                return fail("Accepted package outcomes require canonical bytes.");
            }
            if self.record_position.is_some() || self.field_position.is_some() {
                return fail("Accepted package outcomes carry no coordinates.");
            }
        } else if self.canonical_bytes.is_some() {
            return fail("Rejected package outcomes carry no canonical bytes.");
        } else if self.field_position.is_some() && self.record_position.is_none() {
            return fail("A field coordinate requires a record coordinate.");
        }
        Ok(())
    }
}

pub const PACKAGE_PURE_ABSENT: PackagePureValue =
    PackagePureValue { tag: PackagePureTag::Absent, text: None, integer: None };

#[must_use]
pub fn package_pure_text(value: PyStr) -> PackagePureValue {
    PackagePureValue { tag: PackagePureTag::Text, text: Some(value), integer: None }
}

#[must_use]
pub fn package_pure_integer(value: i128) -> PackagePureValue {
    PackagePureValue { tag: PackagePureTag::Integer, text: None, integer: Some(value) }
}

#[must_use]
pub fn package_pure_enumeration(value: PyStr) -> PackagePureValue {
    PackagePureValue { tag: PackagePureTag::Enumeration, text: Some(value), integer: None }
}

struct KeySpec {
    key: &'static str,
    tag: PackagePureTag,
    optional: bool,
    vocabulary: Option<&'static [&'static str]>,
    non_empty: bool,
    sha256: bool,
}

const fn key(key: &'static str, tag: PackagePureTag) -> KeySpec {
    KeySpec { key, tag, optional: false, vocabulary: None, non_empty: false, sha256: false }
}

const fn optional(key: &'static str, tag: PackagePureTag) -> KeySpec {
    KeySpec { optional: true, ..self::key(key, tag) }
}

const fn vocabulary(key: &'static str, words: &'static [&'static str]) -> KeySpec {
    KeySpec { vocabulary: Some(words), ..self::key(key, ENUMERATION) }
}

const fn non_empty(key: &'static str) -> KeySpec {
    KeySpec { non_empty: true, ..self::key(key, TEXT) }
}

const fn sha256(key: &'static str) -> KeySpec {
    KeySpec { sha256: true, ..self::key(key, TEXT) }
}

const TEXT: PackagePureTag = PackagePureTag::Text;
const INTEGER: PackagePureTag = PackagePureTag::Integer;
const ENUMERATION: PackagePureTag = PackagePureTag::Enumeration;

const OUTCOMES: &[&str] = &["success", "rejected", "error"];
const PACKAGE_ROLES: &[&str] = &["dependency", "root"];
const ASSET_KINDS: &[&str] = &["module_source"];
const LOCATOR_KINDS: &[&str] = &["local_directory"];
const ERROR_KINDS: &[&str] = &[
    "project_root",
    "config_read",
    "config_parse",
    "config_schema",
    "project_path",
    "project_glob",
    "project_resource",
    "source_read",
];
const SEVERITIES: &[&str] = &["error", "warning"];
const REJECTION_KINDS: &[&str] = &["cycle", "conflict", "diamond"];
const CONFLICT_REASONS: &[&str] = &[
    "identity_different_physical_root",
    "physical_root_incompatible_coordinate",
    "incompatible_content_digest_pin",
    "incompatible_occurrences",
];
const ALLOWED_CONFLICT_REASON_TUPLES: &[&[&str]] = &[
    &["identity_different_physical_root"],
    &["identity_different_physical_root", "incompatible_content_digest_pin"],
    &["physical_root_incompatible_coordinate"],
    &["physical_root_incompatible_coordinate", "incompatible_content_digest_pin"],
    &["incompatible_content_digest_pin"],
    &["incompatible_occurrences"],
];

const SCHEMA: &[(&str, &[KeySpec])] = &[
    (
        "inspection",
        &[
            key("format", ENUMERATION),
            vocabulary("outcome", OUTCOMES),
            key("packages", INTEGER),
            key("errors", INTEGER),
            key("diagnostics", INTEGER),
            key("rejections", INTEGER),
        ],
    ),
    ("root", &[non_empty("namespace"), non_empty("name"), non_empty("version")]),
    (
        "package",
        &[
            key("package", INTEGER),
            vocabulary("role", PACKAGE_ROLES),
            non_empty("namespace"),
            non_empty("name"),
            non_empty("version"),
            non_empty("project_path"),
            sha256("content_digest"),
            key("assets", INTEGER),
            key("dependencies", INTEGER),
        ],
    ),
    ("asset", &[key("package", INTEGER), key("asset", INTEGER), vocabulary("kind", ASSET_KINDS), non_empty("path")]),
    (
        "dependency",
        &[
            key("package", INTEGER),
            key("dependency", INTEGER),
            non_empty("namespace"),
            non_empty("name"),
            non_empty("version"),
            sha256("content_digest_pin"),
            vocabulary("locator_kind", LOCATOR_KINDS),
            non_empty("authored_path"),
            non_empty("resolved_project_path"),
            key("target_package", INTEGER),
        ],
    ),
    ("error", &[key("error", INTEGER), vocabulary("kind", ERROR_KINDS), key("message", TEXT), optional("path", TEXT)]),
    (
        "diagnostic",
        &[
            key("diagnostic", INTEGER),
            key("code", TEXT),
            vocabulary("severity", SEVERITIES),
            key("message", TEXT),
            optional("path", TEXT),
            key("line", INTEGER),
            key("column", INTEGER),
            optional("end_line", INTEGER),
            optional("end_column", INTEGER),
            optional("suggestion", TEXT),
        ],
    ),
    (
        "rejection",
        &[
            key("rejection", INTEGER),
            vocabulary("kind", REJECTION_KINDS),
            key("conflict_reasons", INTEGER),
            key("occurrences", INTEGER),
            non_empty("message"),
        ],
    ),
    ("rejection_reason", &[key("rejection", INTEGER), key("reason", INTEGER), vocabulary("value", CONFLICT_REASONS)]),
    (
        "rejection_occurrence",
        &[
            key("rejection", INTEGER),
            key("occurrence", INTEGER),
            key("dependency_position", INTEGER),
            non_empty("declaring_namespace"),
            non_empty("declaring_name"),
            non_empty("declaring_version"),
            non_empty("declaring_project_path"),
            sha256("declaring_content_digest"),
            non_empty("namespace"),
            non_empty("name"),
            non_empty("version"),
            sha256("content_digest_pin"),
            vocabulary("locator_kind", LOCATOR_KINDS),
            non_empty("authored_path"),
            non_empty("resolved_project_path"),
        ],
    ),
];

/// `PACKAGE_PURE_RECORD_KINDS`: the schema's record kinds in declared order.
pub const PACKAGE_PURE_RECORD_KINDS: [&str; 10] = [
    "inspection",
    "root",
    "package",
    "asset",
    "dependency",
    "error",
    "diagnostic",
    "rejection",
    "rejection_reason",
    "rejection_occurrence",
];

fn schema(kind: &PyStr) -> Option<&'static [KeySpec]> {
    SCHEMA.iter().find(|(name, _)| is(kind, name)).map(|(_, keys)| *keys)
}

type Coordinate<'a> = (&'a PyStr, &'a PyStr, &'a PyStr);
type Ledger<'a> = (Coordinate<'a>, &'a PyStr);
type Rejected<T> = Result<T, PackagePureOutcome>;

/// One occurrence: declaring coordinate, declaring project path, declaring
/// digest, target coordinate, digest pin, resolved project path, position.
struct Occurrence<'a> {
    declaring: Coordinate<'a>,
    declaring_project_path: &'a PyStr,
    declaring_digest: &'a PyStr,
    target: Coordinate<'a>,
    pin: &'a PyStr,
    resolved_project_path: &'a PyStr,
    position: usize,
}

const fn reject(
    status: PackagePureStatus,
    record_position: Option<usize>,
    field_position: Option<usize>,
) -> PackagePureOutcome {
    PackagePureOutcome { status, canonical_bytes: None, record_position, field_position }
}

const fn at(status: PackagePureStatus, record: usize) -> PackagePureOutcome {
    reject(status, Some(record), None)
}

const fn at_field(status: PackagePureStatus, record: usize, field: usize) -> PackagePureOutcome {
    reject(status, Some(record), Some(field))
}

fn validate_value(value: &PackagePureValue, declared: &KeySpec, record: usize, field: usize) -> Rejected<()> {
    use PackagePureStatus as S;
    let fail = |status| Err(at_field(status, record, field));
    if value.tag == PackagePureTag::Absent {
        if !declared.optional {
            return fail(S::AbsentValueNotAllowed);
        }
        if value.text.is_some() || value.integer.is_some() {
            return fail(S::ExtraValuePayload);
        }
        return Ok(());
    }
    if value.tag != declared.tag {
        return fail(S::ValueTagMismatch);
    }
    if matches!(value.tag, PackagePureTag::Text | PackagePureTag::Enumeration) {
        let Some(text) = &value.text else {
            return fail(S::MissingValuePayload);
        };
        if value.integer.is_some() {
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
        if declared.sha256
            && (text.len() != 64 || !text.code_points().all(|cp| matches!(cp, 0x30..=0x39 | 0x61..=0x66)))
        {
            return fail(S::InvalidSha256);
        }
        return Ok(());
    }
    let Some(integer) = value.integer else {
        return fail(S::MissingValuePayload);
    };
    if value.text.is_some() {
        return fail(S::ExtraValuePayload);
    }
    if integer < 0 {
        return fail(S::NegativeInteger);
    }
    if integer > PACKAGE_PURE_MAX_INTEGER {
        return fail(S::IntegerOutOfRange);
    }
    Ok(())
}

fn validate_fields(record: &PackagePureRecord, record_position: usize, specification: &[KeySpec]) -> Rejected<()> {
    if record.fields.len() != specification.len() {
        return Err(at(PackagePureStatus::FieldArityMismatch, record_position));
    }
    for (field_position, (field, declared)) in record.fields.iter().zip(specification).enumerate() {
        if !is(&field.key, declared.key) {
            return Err(at_field(PackagePureStatus::FieldKeyMismatch, record_position, field_position));
        }
        validate_value(&field.value, declared, record_position, field_position)?;
    }
    Ok(())
}

fn expect<'a>(
    records: &'a [PackagePureRecord],
    position: usize,
    kind: &str,
    parent_position: usize,
    child: bool,
) -> Rejected<&'a PackagePureRecord> {
    use PackagePureStatus as S;
    let Some(record) = records.get(position) else {
        return Err(at(if child { S::ChildCountMismatch } else { S::MissingRequiredRecord }, parent_position));
    };
    let Some(specification) = schema(&record.kind) else {
        return Err(at(S::UnknownRecordKind, position));
    };
    if !is(&record.kind, kind) {
        if is(&record.kind, "inspection") || is(&record.kind, "root") {
            return Err(at(S::DuplicateSingletonRecord, position));
        }
        return Err(if child {
            at(S::ChildCountMismatch, parent_position)
        } else {
            at(S::SectionOrderViolation, position)
        });
    }
    validate_fields(record, position, specification)?;
    Ok(record)
}

fn value<'a>(record: &'a PackagePureRecord, key: &str) -> &'a PackagePureValue {
    record
        .fields
        .iter()
        .find(|field| is(&field.key, key))
        .map(|field| &field.value)
        .expect("A validated package record always carries its declared key.")
}

fn text_value<'a>(record: &'a PackagePureRecord, key: &str) -> &'a PyStr {
    value(record, key).text.as_ref().expect("A validated package text value cannot be absent.")
}

fn integer_value(record: &PackagePureRecord, key: &str) -> i128 {
    value(record, key).integer.expect("A validated package integer cannot be absent.")
}

fn coordinate<'a>(record: &'a PackagePureRecord, prefix: &str) -> Coordinate<'a> {
    (
        text_value(record, &format!("{prefix}namespace")),
        text_value(record, &format!("{prefix}name")),
        text_value(record, &format!("{prefix}version")),
    )
}

/// A position or count as the Python `int` it is compared with.
fn int(position: usize) -> i128 {
    i128::try_from(position).unwrap_or(i128::MAX)
}

fn parse_package<'a>(
    records: &'a [PackagePureRecord],
    mut position: usize,
    package_position: i128,
    package_count: i128,
    ledger: &mut Vec<Ledger<'a>>,
) -> Rejected<usize> {
    use PackagePureStatus as S;
    let package = expect(records, position, "package", 0, false)?;
    let package_record_position = position;
    if integer_value(package, "package") != package_position {
        return Err(at_field(S::OrdinalSequenceViolation, position, 0));
    }
    let expected_role = if package_position == package_count - 1 { "root" } else { "dependency" };
    if !is(text_value(package, "role"), expected_role) {
        return Err(at_field(S::InconsistentRecordState, position, 1));
    }
    let asset_count = integer_value(package, "assets");
    let dependency_count = integer_value(package, "dependencies");
    if asset_count == 0 {
        return Err(at_field(S::InconsistentRecordState, position, 7));
    }
    position += 1;
    for asset_position in 0..asset_count {
        let asset = expect(records, position, "asset", package_record_position, true)?;
        if integer_value(asset, "package") != package_position {
            return Err(at_field(S::InconsistentScopeRelation, position, 0));
        }
        if integer_value(asset, "asset") != asset_position {
            return Err(at_field(S::OrdinalSequenceViolation, position, 1));
        }
        position += 1;
    }

    for dependency_position in 0..dependency_count {
        let dependency = expect(records, position, "dependency", package_record_position, true)?;
        if integer_value(dependency, "package") != package_position {
            return Err(at_field(S::InconsistentScopeRelation, position, 0));
        }
        if integer_value(dependency, "dependency") != dependency_position {
            return Err(at_field(S::OrdinalSequenceViolation, position, 1));
        }
        let target = integer_value(dependency, "target_package");
        if target >= package_position || target >= int(ledger.len()) {
            return Err(at_field(S::InconsistentScopeRelation, position, 9));
        }
        let (target_coordinate, target_digest) = ledger[usize::try_from(target).unwrap_or(usize::MAX)];
        if coordinate(dependency, "") != target_coordinate
            || text_value(dependency, "content_digest_pin") != target_digest
        {
            return Err(at(S::InconsistentScopeRelation, position));
        }
        position += 1;
    }

    ledger.push((coordinate(package, ""), text_value(package, "content_digest")));
    Ok(position)
}

fn parse_rejection(records: &[PackagePureRecord], mut position: usize, rejection_position: i128) -> Rejected<usize> {
    use PackagePureStatus as S;
    let projected = expect(records, position, "rejection", 0, false)?;
    let rejection_record_position = position;
    if integer_value(projected, "rejection") != rejection_position {
        return Err(at_field(S::OrdinalSequenceViolation, position, 0));
    }
    let kind = text_value(projected, "kind");
    let reason_count = integer_value(projected, "conflict_reasons");
    let occurrence_count = integer_value(projected, "occurrences");
    position += 1;
    let mut reasons: Vec<&PyStr> = Vec::new();
    for reason_position in 0..reason_count {
        let reason = expect(records, position, "rejection_reason", rejection_record_position, true)?;
        if integer_value(reason, "rejection") != rejection_position {
            return Err(at_field(S::InconsistentScopeRelation, position, 0));
        }
        if integer_value(reason, "reason") != reason_position {
            return Err(at_field(S::OrdinalSequenceViolation, position, 1));
        }
        reasons.push(text_value(reason, "value"));
        position += 1;
    }

    let mut occurrences: Vec<Occurrence<'_>> = Vec::new();
    for occurrence_position in 0..occurrence_count {
        let occurrence = expect(records, position, "rejection_occurrence", rejection_record_position, true)?;
        if integer_value(occurrence, "rejection") != rejection_position {
            return Err(at_field(S::InconsistentScopeRelation, position, 0));
        }
        if integer_value(occurrence, "occurrence") != occurrence_position {
            return Err(at_field(S::OrdinalSequenceViolation, position, 1));
        }
        occurrences.push(Occurrence {
            declaring: coordinate(occurrence, "declaring_"),
            declaring_project_path: text_value(occurrence, "declaring_project_path"),
            declaring_digest: text_value(occurrence, "declaring_content_digest"),
            target: coordinate(occurrence, ""),
            pin: text_value(occurrence, "content_digest_pin"),
            resolved_project_path: text_value(occurrence, "resolved_project_path"),
            position,
        });
        position += 1;
    }

    if is(kind, "cycle") {
        if !reasons.is_empty() || occurrences.is_empty() {
            return Err(at(S::InconsistentRecordState, rejection_record_position));
        }
        for (index, occurrence) in occurrences.iter().enumerate() {
            let next = &occurrences[(index + 1) % occurrences.len()];
            if occurrence.target != next.declaring {
                return Err(at(S::InconsistentScopeRelation, occurrence.position));
            }
        }
    } else if is(kind, "conflict") {
        let allowed = ALLOWED_CONFLICT_REASON_TUPLES.iter().any(|tuple| {
            tuple.len() == reasons.len() && tuple.iter().zip(&reasons).all(|(word, reason)| is(reason, word))
        });
        if !allowed || !(1..=2).contains(&occurrences.len()) {
            return Err(at(S::InconsistentRecordState, rejection_record_position));
        }
    } else if !reasons.is_empty() || occurrences.len() != 2 {
        return Err(at(S::InconsistentRecordState, rejection_record_position));
    } else {
        let (first, second) = (&occurrences[0], &occurrences[1]);
        let same_target = (first.target, first.pin, first.resolved_project_path)
            == (second.target, second.pin, second.resolved_project_path);
        let same_declaring = (first.declaring, first.declaring_project_path, first.declaring_digest)
            == (second.declaring, second.declaring_project_path, second.declaring_digest);
        if !same_target || same_declaring {
            return Err(at(S::InconsistentScopeRelation, second.position));
        }
    }
    Ok(position)
}

/// Evaluate one immutable portable document without ambient state.
#[must_use]
pub fn evaluate_package_document(document: &PackagePureDocument) -> PackagePureOutcome {
    evaluate(document).unwrap_or_else(|rejection| rejection)
}

fn evaluate(document: &PackagePureDocument) -> Rejected<PackagePureOutcome> {
    use PackagePureStatus as S;
    let records = &document.records[..];
    let Some(header) = records.first() else {
        return Err(reject(S::EmptyDocument, None, None));
    };
    let Some(header_schema) = schema(&header.kind).filter(|_| is(&header.kind, "inspection")) else {
        return Err(at(S::MissingHeaderRecord, 0));
    };
    validate_fields(header, 0, header_schema)?;
    if !is(text_value(header, "format"), PACKAGE_PURE_FORMAT_MARKER) {
        return Err(at_field(S::UnknownFormatMarker, 0, 0));
    }

    let outcome = text_value(header, "outcome");
    let success = is(outcome, "success");
    let package_count = integer_value(header, "packages");
    let error_count = integer_value(header, "errors");
    let diagnostic_count = integer_value(header, "diagnostics");
    let rejection_count = integer_value(header, "rejections");
    if success == (package_count == 0) {
        return Err(at(S::InconsistentDocumentState, 0));
    }
    if !success && package_count != 0 {
        return Err(at(S::InconsistentDocumentState, 0));
    }

    let mut position = 1;
    let mut root_coordinate = None;
    if success {
        let root = expect(records, position, "root", 0, false)?;
        root_coordinate = Some(coordinate(root, ""));
        position += 1;
    } else if records.get(position).is_some_and(|record| is(&record.kind, "root")) {
        return Err(at(S::InconsistentDocumentState, position));
    }

    let mut ledger: Vec<Ledger<'_>> = Vec::new();
    for package_position in 0..package_count {
        position = parse_package(records, position, package_position, package_count, &mut ledger)?;
    }
    if let Some(root) = root_coordinate
        && ledger.last().is_some_and(|(last, _)| *last != root)
    {
        return Err(at(S::InconsistentScopeRelation, 1));
    }

    for error_position in 0..error_count {
        let error = expect(records, position, "error", 0, false)?;
        if integer_value(error, "error") != error_position {
            return Err(at_field(S::OrdinalSequenceViolation, position, 0));
        }
        position += 1;
    }

    let mut has_error_diagnostic = false;
    for diagnostic_position in 0..diagnostic_count {
        let diagnostic = expect(records, position, "diagnostic", 0, false)?;
        if integer_value(diagnostic, "diagnostic") != diagnostic_position {
            return Err(at_field(S::OrdinalSequenceViolation, position, 0));
        }
        has_error_diagnostic |= is(text_value(diagnostic, "severity"), "error");
        position += 1;
    }

    for rejection_position in 0..rejection_count {
        position = parse_rejection(records, position, rejection_position)?;
    }

    if let Some(trailing) = records.get(position) {
        if schema(&trailing.kind).is_none() {
            return Err(at(S::UnknownRecordKind, position));
        }
        if is(&trailing.kind, "inspection") || is(&trailing.kind, "root") {
            return Err(at(S::DuplicateSingletonRecord, position));
        }
        return Err(at(S::TrailingRecordAfterDocument, position));
    }

    let has_error_evidence = error_count != 0 || has_error_diagnostic;
    let consistent = if success {
        !has_error_evidence && rejection_count == 0
    } else if is(outcome, "error") {
        has_error_evidence && rejection_count == 0
    } else {
        rejection_count > 0 && error_count == 0 && !has_error_diagnostic
    };
    if !consistent {
        return Err(at(S::InconsistentDocumentState, 0));
    }
    Ok(PackagePureOutcome {
        status: S::Ok,
        canonical_bytes: Some(encode_document(document)),
        record_position: None,
        field_position: None,
    })
}

/// `encode_package_pure_value`: one value's canonical token, or the Python
/// `ValueError` message.
pub fn encode_package_pure_value(value: &PackagePureValue) -> Result<String, &'static str> {
    match (value.tag, &value.text, value.integer) {
        (PackagePureTag::Absent, None, None) => Ok("n:".to_owned()),
        (PackagePureTag::Absent, _, _) => Err("Absent package values carry no payload."),
        (PackagePureTag::Text, Some(text), _) => Ok(format!("s:{}", escape(text))),
        (PackagePureTag::Enumeration, Some(text), _) => Ok(format!("e:{}", escape(text))),
        (PackagePureTag::Text | PackagePureTag::Enumeration, None, _) => {
            Err("Package text values require their payload.")
        }
        (PackagePureTag::Integer, _, Some(integer)) if integer >= 0 => Ok(format!("i:{integer}")),
        (PackagePureTag::Integer, _, _) => Err("Package integer values require non-negative payloads."),
    }
}

fn encode_document(document: &PackagePureDocument) -> Vec<u8> {
    let mut out = String::new();
    for record in &document.records {
        out.push_str(schema_name(&record.kind));
        for field in &record.fields {
            out.push('\t');
            out.push_str(schema_name(&field.key));
            out.push('=');
            out.push_str(
                &encode_package_pure_value(&field.value).expect("An accepted package document encodes every value."),
            );
        }
        out.push('\n');
    }
    out.into_bytes()
}

/// Record kinds and keys are written raw (Python does not escape them); an
/// accepted document only holds schema names, so they are plain UTF-8.
fn schema_name(name: &PyStr) -> &str {
    name.as_str().expect("An accepted package document holds only schema names.")
}
