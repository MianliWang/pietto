//! Mirror of `pietto._project.module_pure_boundary`: the private Rust-ready
//! pure boundary over the canonical module inspection document.
//!
//! The record kinds and their declared rules are data
//! (`module_pure_boundary/declarations.rs`, generated from the oracle). This
//! file is the walk that reads them. Where the Python walk can raise (a
//! `tuple.index` miss, an absent payload read as present), the Rust walk
//! returns that `ValueError` as a [`PyError`] with the same text.

use std::collections::{HashMap, HashSet};

use pyvalue::{PyError, PyErrorKind, PyStr};

use crate::text::{escape, is};

mod declarations;

use declarations::{COLLECTED_KEYS, PURE_KIND_DECLARATIONS, PURE_SUBTREE_KINDS, SUBSET_KEYS};

pub const PURE_DOCUMENT_FORMAT_MARKER: &str = "pietto.module-inspection.v1";
pub const PURE_MAX_INTEGER: i128 = (1 << 63) - 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProjectPureTag {
    Text,
    Integer,
    Boolean,
    Enumeration,
    Absent,
}

impl ProjectPureTag {
    /// The `StrEnum` value.
    #[must_use]
    pub const fn value(self) -> &'static str {
        match self {
            Self::Text => "s",
            Self::Integer => "i",
            Self::Boolean => "b",
            Self::Enumeration => "e",
            Self::Absent => "n",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProjectPureStatus {
    Ok,
    EmptyDocument,
    MissingHeaderRecord,
    UnexpectedHeaderRecord,
    UnknownRecordKind,
    UnknownFormatMarker,
    FieldArityMismatch,
    FieldKeyMismatch,
    ValueTagMismatch,
    AbsentValueNotAllowed,
    MissingValuePayload,
    ExtraValuePayload,
    NegativeInteger,
    UnknownEnumeration,
    OrphanRecord,
    ScopeOrdinalMismatch,
    SectionOrderViolation,
    ChildOrderViolation,
    OrdinalSequenceViolation,
    DuplicateSingletonRecord,
    MissingRequiredRecord,
    ChildCountMismatch,
    TrailingRecordAfterDocument,
    IntegerOutOfRange,
    InconsistentRecordState,
    InconsistentScopeRelation,
}

impl ProjectPureStatus {
    /// The `StrEnum` value.
    #[must_use]
    pub const fn value(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::EmptyDocument => "empty_document",
            Self::MissingHeaderRecord => "missing_header_record",
            Self::UnexpectedHeaderRecord => "unexpected_header_record",
            Self::UnknownRecordKind => "unknown_record_kind",
            Self::UnknownFormatMarker => "unknown_format_marker",
            Self::FieldArityMismatch => "field_arity_mismatch",
            Self::FieldKeyMismatch => "field_key_mismatch",
            Self::ValueTagMismatch => "value_tag_mismatch",
            Self::AbsentValueNotAllowed => "absent_value_not_allowed",
            Self::MissingValuePayload => "missing_value_payload",
            Self::ExtraValuePayload => "extra_value_payload",
            Self::NegativeInteger => "negative_integer",
            Self::UnknownEnumeration => "unknown_enumeration",
            Self::OrphanRecord => "orphan_record",
            Self::ScopeOrdinalMismatch => "scope_ordinal_mismatch",
            Self::SectionOrderViolation => "section_order_violation",
            Self::ChildOrderViolation => "child_order_violation",
            Self::OrdinalSequenceViolation => "ordinal_sequence_violation",
            Self::DuplicateSingletonRecord => "duplicate_singleton_record",
            Self::MissingRequiredRecord => "missing_required_record",
            Self::ChildCountMismatch => "child_count_mismatch",
            Self::TrailingRecordAfterDocument => "trailing_record_after_document",
            Self::IntegerOutOfRange => "integer_out_of_range",
            Self::InconsistentRecordState => "inconsistent_record_state",
            Self::InconsistentScopeRelation => "inconsistent_scope_relation",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ProjectPureValue {
    pub tag: ProjectPureTag,
    pub text: Option<PyStr>,
    pub integer: Option<i128>,
    pub boolean: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ProjectPureField {
    pub key: PyStr,
    pub value: ProjectPureValue,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ProjectPureRecord {
    pub kind: PyStr,
    pub fields: Vec<ProjectPureField>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ProjectPureDocument {
    pub records: Vec<ProjectPureRecord>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ProjectPureOutcome {
    pub status: ProjectPureStatus,
    pub canonical_bytes: Option<Vec<u8>>,
    pub record_position: Option<usize>,
    pub field_position: Option<usize>,
}

impl ProjectPureOutcome {
    /// py: `__post_init__` — an outcome's status, payload and coordinates stay one atomic tuple
    /// (the type checks are the Rust field types).
    ///
    /// # Errors
    /// `ValueError` with Python's message for an inconsistent outcome.
    pub fn __post_init__(&self) -> Result<(), PyError> {
        let fail = |message: &str| Err(PyError { kind: PyErrorKind::ValueError, message: message.to_owned() });
        if self.status == ProjectPureStatus::Ok {
            if self.canonical_bytes.is_none() {
                return fail("An accepted portable outcome carries its payload.");
            }
            if self.record_position.is_some() || self.field_position.is_some() {
                return fail("An accepted portable outcome carries no coordinate.");
            }
            return Ok(());
        }
        if self.canonical_bytes.is_some() {
            return fail("A rejected portable outcome carries no payload.");
        }
        if self.field_position.is_some() && self.record_position.is_none() {
            return fail("A field coordinate requires its record coordinate.");
        }
        Ok(())
    }
}

pub const PURE_ABSENT: ProjectPureValue =
    ProjectPureValue { tag: ProjectPureTag::Absent, text: None, integer: None, boolean: None };

#[must_use]
pub fn pure_text(value: PyStr) -> ProjectPureValue {
    ProjectPureValue { tag: ProjectPureTag::Text, text: Some(value), ..PURE_ABSENT }
}

#[must_use]
pub fn pure_integer(value: i128) -> ProjectPureValue {
    ProjectPureValue { tag: ProjectPureTag::Integer, integer: Some(value), ..PURE_ABSENT }
}

#[must_use]
pub fn pure_boolean(value: bool) -> ProjectPureValue {
    ProjectPureValue { tag: ProjectPureTag::Boolean, boolean: Some(value), ..PURE_ABSENT }
}

#[must_use]
pub fn pure_enumeration(value: PyStr) -> ProjectPureValue {
    ProjectPureValue { tag: ProjectPureTag::Enumeration, text: Some(value), ..PURE_ABSENT }
}

/// Escape one payload into the canonical single-line representation.
#[must_use]
pub fn escape_pure_text(value: &PyStr) -> String {
    escape(value)
}

/// Render one already validated portable value as its canonical token, or
/// the Python `ValueError` message.
pub fn encode_pure_value(value: &ProjectPureValue) -> Result<String, &'static str> {
    match value.tag {
        ProjectPureTag::Absent => {
            if value.text.is_some() || value.integer.is_some() || value.boolean.is_some() {
                Err("An absent portable value carries no payload.")
            } else {
                Ok("n:".to_owned())
            }
        }
        ProjectPureTag::Text => match &value.text {
            Some(text) => Ok(format!("s:{}", escape_pure_text(text))),
            None => Err("A portable text value requires its payload."),
        },
        ProjectPureTag::Enumeration => match &value.text {
            Some(text) => Ok(format!("e:{}", escape_pure_text(text))),
            None => Err("A portable enumeration value requires its payload."),
        },
        ProjectPureTag::Integer => match value.integer {
            Some(integer) if integer >= 0 => Ok(format!("i:{integer}")),
            _ => Err("A portable integer value requires a non-negative payload."),
        },
        ProjectPureTag::Boolean => match value.boolean {
            Some(boolean) => Ok(if boolean { "b:true" } else { "b:false" }.to_owned()),
            None => Err("A portable boolean value requires its payload."),
        },
    }
}

/// `_PureKeySpec`.
struct PureKeySpec {
    key: &'static str,
    tag: ProjectPureTag,
    optional: bool,
    vocabulary: Option<&'static [&'static str]>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PureStateKind {
    Combination,
    PresenceGroup,
    Positive,
    StrictlyLess,
    LowercaseHex,
    ModulePath,
    MultiRequiresTrue,
    NonEmptyIfPresent,
    EqualityCombination,
    EqualIfPresent,
    TerminalCombination,
}

/// `_PureStateRule`.
struct PureStateRule {
    rule: PureStateKind,
    keys: &'static [&'static str],
    admitted: &'static [&'static [&'static str]],
    presence_keys: &'static [&'static str],
    text_length: usize,
    terminal: &'static [&'static str],
    when: &'static [&'static str],
}

const STATE_RULE: PureStateRule = PureStateRule {
    rule: PureStateKind::Combination,
    keys: &[],
    admitted: &[],
    presence_keys: &[],
    text_length: 0,
    terminal: &[],
    when: &[],
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum PureScopeKind {
    AncestorEqual,
    AncestorCombination,
    UncleCombination,
    PreviousSiblingEqual,
    PreviousSiblingIncreasing,
    PreviousSiblingNonDecreasing,
    GroupedSequencesEqual,
    GroupedAscendsByCollected,
    GroupedGroupsAgree,
    CollectedSetsEqual,
    CollectedSubset,
    CollectedImplies,
    LedgerMatch,
    LedgerMatchUnlessLedger,
    DeferredLedgerMatch,
    DeferredLedgerExcludes,
    DeferredUnlessLedger,
    GroupFirstIncreasing,
    ScopeRequiresChild,
    SiblingBucketsComplete,
    DistinctSiblings,
    DistinctSubtrees,
    ScopeContainsAncestor,
    ScopeExcludesAncestor,
}

type Pairs = &'static [(&'static str, &'static str)];
type Keyed = &'static [(&'static str, &'static [&'static str])];

/// `_PureScopeRule`.
struct PureScopeRule {
    rule: PureScopeKind,
    scope: &'static str,
    pairs: Pairs,
    admitted: &'static [&'static [&'static str]],
    presence: &'static [&'static str],
    distinct: &'static [&'static str],
    excluded: &'static [&'static str],
    order: &'static [&'static str],
    subset: Keyed,
    ancestor_scope: &'static str,
    ancestor_pairs: Pairs,
    fixed: Keyed,
    child: &'static str,
    child_key: &'static str,
    at: &'static str,
    when: &'static [&'static str],
    when_all: Pairs,
    when_ancestor: Pairs,
    absent_alternative: &'static [&'static str],
    unless_child: &'static str,
    unless_pairs: Pairs,
    unless_fixed: Keyed,
}

const SCOPE_RULE: PureScopeRule = PureScopeRule {
    rule: PureScopeKind::AncestorEqual,
    scope: "",
    pairs: &[],
    admitted: &[],
    presence: &[],
    distinct: &[],
    excluded: &[],
    order: &[],
    subset: &[],
    ancestor_scope: "",
    ancestor_pairs: &[],
    fixed: &[],
    child: "",
    child_key: "",
    at: "any",
    when: &[],
    when_all: &[],
    when_ancestor: &[],
    absent_alternative: &[],
    unless_child: "",
    unless_pairs: &[],
    unless_fixed: &[],
};

/// `_PureKindSpec`.
struct PureKindSpec {
    kind: &'static str,
    parent: Option<&'static str>,
    child_order: i64,
    ordinal_key: Option<&'static str>,
    singleton: bool,
    keys: &'static [PureKeySpec],
    counts: Pairs,
    parent_ordinal_keys: &'static [&'static str],
    is_scope: bool,
    state_rules: &'static [PureStateRule],
    scope_rules: &'static [PureScopeRule],
}

/// `PURE_RECORD_KINDS`.
pub fn pure_record_kinds() -> impl Iterator<Item = &'static str> {
    PURE_KIND_DECLARATIONS.iter().map(|spec| spec.kind)
}

/// `PURE_ENUMERATION_VOCABULARIES[name]`.
#[must_use]
pub fn pure_enumeration_vocabulary(name: &str) -> Option<&'static [&'static str]> {
    declarations::PURE_ENUMERATION_VOCABULARIES.iter().find(|(key, _)| *key == name).map(|(_, words)| *words)
}

const PURE_HEADER_KINDS: [&str; 2] = ["inspection", "owner"];
const PURE_REQUIRED_MODULE_RECORDS: [&str; 3] = ["digest", "readiness", "graph"];

fn schema(kind: &PyStr) -> Option<&'static PureKindSpec> {
    PURE_KIND_DECLARATIONS.iter().find(|spec| is(kind, spec.kind))
}

fn schema_of(kind: &str) -> &'static PureKindSpec {
    PURE_KIND_DECLARATIONS.iter().find(|spec| spec.kind == kind).expect("a declared kind")
}

/// Why the walk stopped: a normalized rejection, or the exception the Python
/// walk raises on the same input.
enum Stop {
    Reject(ProjectPureOutcome),
    Raise(PyError),
}

type Step<T> = Result<T, Stop>;

fn reject<T>(status: ProjectPureStatus, record_position: Option<usize>, field_position: Option<usize>) -> Step<T> {
    Err(Stop::Reject(ProjectPureOutcome { status, canonical_bytes: None, record_position, field_position }))
}

fn at<T>(status: ProjectPureStatus, record: usize) -> Step<T> {
    reject(status, Some(record), None)
}

fn scope_relation<T>(position: usize) -> Step<T> {
    at(ProjectPureStatus::InconsistentScopeRelation, position)
}

fn record_state<T>(position: usize) -> Step<T> {
    at(ProjectPureStatus::InconsistentRecordState, position)
}

fn value_error<T>(message: &str) -> Step<T> {
    Err(Stop::Raise(PyError { kind: PyErrorKind::ValueError, message: message.to_owned() }))
}

/// `tuple.index(x)`.
fn index_of(vocabulary: &[&str], text: &PyStr) -> Step<usize> {
    match vocabulary.iter().position(|word| is(text, word)) {
        Some(position) => Ok(position),
        None => value_error("tuple.index(x): x not in tuple"),
    }
}

type LedgerKey = (&'static str, Vec<&'static str>);
type Tokens = Vec<PyStr>;
/// One sibling kind's buckets: identity tokens to `(index, declared count)`.
type Buckets = HashMap<Tokens, Vec<(i128, i128)>>;

/// `_PureFrame`: one open scope during the single validation pass.
struct PureFrame<'a> {
    kind: &'static str,
    ordinal: Option<i128>,
    record_position: usize,
    declared_counts: Vec<(i128, &'static str)>,
    record: &'a ProjectPureRecord,
    child_counts: HashMap<&'static str, i128>,
    last_child_order: i64,
    previous_child: HashMap<&'static str, &'a ProjectPureRecord>,
    seen_children: HashMap<&'static str, HashSet<Tokens>>,
    membership_required: Vec<(&'static str, &'static str, &'a ProjectPureValue, bool)>,
    membership_seen: HashSet<(&'static str, &'static str)>,
    collected: HashMap<(&'static str, &'static str), Vec<(usize, PyStr)>>,
    buckets: HashMap<&'static str, Buckets>,
    subtree: Vec<Tokens>,
    identity: Tokens,
    group_first: HashMap<&'static str, Vec<i128>>,
    grouped_tuples: HashMap<LedgerKey, Vec<Tokens>>,
    ledger_sets: HashMap<LedgerKey, (usize, HashSet<Tokens>)>,
    deferred: Vec<(LedgerKey, Vec<Tokens>, bool)>,
}

impl<'a> PureFrame<'a> {
    fn new(
        kind: &'static str,
        ordinal: Option<i128>,
        record_position: usize,
        declared_counts: Vec<(i128, &'static str)>,
        record: &'a ProjectPureRecord,
    ) -> Self {
        Self {
            kind,
            ordinal,
            record_position,
            declared_counts,
            record,
            child_counts: HashMap::new(),
            last_child_order: -1,
            previous_child: HashMap::new(),
            seen_children: HashMap::new(),
            membership_required: Vec::new(),
            membership_seen: HashSet::new(),
            collected: HashMap::new(),
            buckets: HashMap::new(),
            subtree: Vec::new(),
            identity: Vec::new(),
            group_first: HashMap::new(),
            grouped_tuples: HashMap::new(),
            ledger_sets: HashMap::new(),
            deferred: Vec::new(),
        }
    }

    fn child_count(&self, kind: &str) -> i128 {
        self.child_counts.get(kind).copied().unwrap_or(0)
    }

    fn collected(&self, pair: (&'static str, &'static str)) -> &[(usize, PyStr)] {
        self.collected.get(&pair).map_or(&[], Vec::as_slice)
    }

    fn grouped(&self, key: &LedgerKey) -> &[Tokens] {
        self.grouped_tuples.get(key).map_or(&[], Vec::as_slice)
    }
}

fn keyed(entry: &(&'static str, &'static [&'static str])) -> LedgerKey {
    (entry.0, entry.1.to_vec())
}

#[cfg(feature = "forge-counters")]
thread_local! {
    static TUPLES_HASHED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The ledger tuples validation has put into sets on this thread so far: the work count that
/// tests compare at two document sizes (X1).
#[cfg(feature = "forge-counters")]
#[must_use]
pub fn ledger_tuples_hashed() -> usize {
    TUPLES_HASHED.get()
}

#[cfg(feature = "forge-counters")]
fn hashed(tuples: usize) {
    TUPLES_HASHED.set(TUPLES_HASHED.get() + tuples);
}

/// The frame's ledger under `key` as a set, extended by the tuples pushed since its last read: a
/// ledger only grows while its frame is open (X1: a set rebuilt per record was quadratic).
fn ledger_set<'f>(frame: &'f mut PureFrame<'_>, key: LedgerKey) -> &'f HashSet<Tokens> {
    let collected = frame.grouped_tuples.get(&key).map_or(&[][..], Vec::as_slice);
    let (read, set) = frame.ledger_sets.entry(key).or_default();
    #[cfg(feature = "forge-counters")]
    hashed(collected.len() - *read);
    set.extend(collected[*read..].iter().cloned());
    *read = collected.len();
    set
}

fn validate_fields(record: &ProjectPureRecord, specification: &PureKindSpec, record_position: usize) -> Step<()> {
    #[cfg(test)]
    forge_tests::VALIDATED.set(forge_tests::VALIDATED.get() + 1);
    if record.fields.len() != specification.keys.len() {
        return at(ProjectPureStatus::FieldArityMismatch, record_position);
    }
    for (position, (supplied, declared)) in record.fields.iter().zip(specification.keys).enumerate() {
        if !is(&supplied.key, declared.key) {
            return reject(ProjectPureStatus::FieldKeyMismatch, Some(record_position), Some(position));
        }
        validate_value(&supplied.value, declared, record_position, position)?;
    }
    Ok(())
}

fn validate_value(value: &ProjectPureValue, declared: &PureKeySpec, record: usize, field: usize) -> Step<()> {
    use ProjectPureStatus as S;
    let fail = |status| reject(status, Some(record), Some(field));
    if value.tag == ProjectPureTag::Absent {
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
        ProjectPureTag::Text | ProjectPureTag::Enumeration => {
            let Some(text) = &value.text else {
                return fail(S::MissingValuePayload);
            };
            if value.integer.is_some() || value.boolean.is_some() {
                return fail(S::ExtraValuePayload);
            }
            if value.tag == ProjectPureTag::Enumeration
                && let Some(words) = declared.vocabulary
                && !words.iter().any(|word| is(text, word))
            {
                return fail(S::UnknownEnumeration);
            }
        }
        ProjectPureTag::Integer => {
            let Some(integer) = value.integer else {
                return fail(S::MissingValuePayload);
            };
            if value.text.is_some() || value.boolean.is_some() {
                return fail(S::ExtraValuePayload);
            }
            if integer < 0 {
                return fail(S::NegativeInteger);
            }
            if integer > PURE_MAX_INTEGER {
                return fail(S::IntegerOutOfRange);
            }
        }
        ProjectPureTag::Boolean | ProjectPureTag::Absent => {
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

/// `_value_of`.
fn value_of<'a>(record: &'a ProjectPureRecord, key: &str) -> Step<&'a ProjectPureValue> {
    match record.fields.iter().find(|supplied| is(&supplied.key, key)) {
        Some(supplied) => Ok(&supplied.value),
        None => value_error("A validated record always carries its declared key."),
    }
}

/// `_text_of`.
fn text_of<'a>(record: &'a ProjectPureRecord, key: &str) -> Step<&'a PyStr> {
    match record.fields.iter().find(|supplied| is(&supplied.key, key)) {
        Some(supplied) => match &supplied.value.text {
            Some(text) => Ok(text),
            None => value_error("A validated text payload cannot be absent."),
        },
        None => value_error("A validated record always carries its declared key."),
    }
}

/// `_integer_of`.
fn integer_of(record: &ProjectPureRecord, key: &str) -> Step<i128> {
    match record.fields.iter().find(|supplied| is(&supplied.key, key)) {
        Some(supplied) => match supplied.value.integer {
            Some(integer) => Ok(integer),
            None => value_error("A validated integer payload cannot be absent."),
        },
        None => value_error("A validated record always carries its declared key."),
    }
}

fn token(text: &str) -> PyStr {
    PyStr::from(text)
}

/// `_state_token`.
fn state_token(value: &ProjectPureValue) -> PyStr {
    match value.tag {
        ProjectPureTag::Absent => token("absent"),
        ProjectPureTag::Integer => token(match value.integer {
            Some(0) => "zero",
            Some(1) => "one",
            _ => "many",
        }),
        ProjectPureTag::Boolean => token(if value.boolean == Some(true) { "true" } else { "false" }),
        ProjectPureTag::Text | ProjectPureTag::Enumeration => value.text.clone().unwrap_or_default(),
    }
}

/// `_is_pure_module_path`.
fn is_pure_module_path(value: &PyStr) -> bool {
    let points: Vec<u32> = value.code_points().collect();
    let suffix: Vec<u32> = ".pietto".chars().map(u32::from).collect();
    if !points.ends_with(&suffix) {
        return false;
    }
    if points.iter().any(|&cp| cp == 0 || cp == u32::from('\\')) || points.first() == Some(&u32::from('/')) {
        return false;
    }
    if points.len() >= 2 && pyvalue::unicode::is_alpha(points[0]) && points[1] == u32::from(':') {
        return false;
    }
    points.split(|&cp| cp == u32::from('/')).all(|part| !matches!(part, [] | [0x2E] | [0x2E, 0x2E]))
}

/// `_exact_token`.
fn exact_token(value: &ProjectPureValue) -> PyStr {
    match value.tag {
        ProjectPureTag::Absent => token("n:"),
        ProjectPureTag::Integer => token(&format!("i:{}", value.integer.map_or("None".to_owned(), |i| i.to_string()))),
        ProjectPureTag::Boolean => token(if value.boolean == Some(true) { "b:true" } else { "b:false" }),
        ProjectPureTag::Text | ProjectPureTag::Enumeration => {
            let mut rendered = token(if value.tag == ProjectPureTag::Enumeration { "e:" } else { "s:" });
            match &value.text {
                Some(text) => rendered.push_pystr(text),
                None => rendered.push_str("None"),
            }
            rendered
        }
    }
}

/// `_presence_token`.
fn presence_token(value: &ProjectPureValue) -> PyStr {
    token(if value.tag == ProjectPureTag::Absent { "absent" } else { "present" })
}

fn admits(row: &[&str], observed: &[PyStr]) -> bool {
    row.len() == observed.len() && row.iter().zip(observed).all(|(cell, seen)| *cell == "*" || is(seen, cell))
}

fn contains(words: &[&str], text: &PyStr) -> bool {
    words.iter().any(|word| is(text, word))
}

/// `_sibling_is_terminal`.
fn sibling_is_terminal(
    record: &ProjectPureRecord,
    specification: &PureKindSpec,
    parent_frame: Option<&PureFrame<'_>>,
) -> Step<bool> {
    let (Some(parent_frame), Some(ordinal_key)) = (parent_frame, specification.ordinal_key) else {
        return Ok(false);
    };
    let Some(declared) =
        parent_frame.declared_counts.iter().find(|(_, child_kind)| *child_kind == specification.kind).map(|(c, _)| *c)
    else {
        return Ok(false);
    };
    Ok(integer_of(record, ordinal_key)? == declared - 1)
}

/// `_identity_tokens`.
fn identity_tokens(record: &ProjectPureRecord, specification: &PureKindSpec) -> Step<Tokens> {
    let positional =
        |key: &str| specification.parent_ordinal_keys.contains(&key) || specification.ordinal_key == Some(key);
    specification
        .keys
        .iter()
        .filter(|declared| !positional(declared.key))
        .map(|declared| Ok(exact_token(value_of(record, declared.key)?)))
        .collect()
}

/// `_ordered_key`.
fn ordered_key(
    record: &ProjectPureRecord,
    specification: &PureKindSpec,
    key: &str,
    rule: &PureScopeRule,
) -> Step<i128> {
    let supplied = value_of(record, key)?;
    if supplied.tag == ProjectPureTag::Integer {
        return integer_of(record, key);
    }
    let vocabulary = if rule.order.is_empty() { declared_vocabulary(specification, key)? } else { rule.order };
    let text = supplied.text.clone().unwrap_or_default();
    Ok(i128::try_from(index_of(vocabulary, &text)?).unwrap_or(i128::MAX))
}

/// `_declared_vocabulary`.
fn declared_vocabulary(specification: &PureKindSpec, key: &str) -> Step<&'static [&'static str]> {
    for declared in specification.keys {
        if declared.key == key
            && let Some(vocabulary) = declared.vocabulary
        {
            return Ok(vocabulary);
        }
    }
    value_error("A declared order rule requires an enumeration key.")
}

/// The parts of a ledger match rule `_ledger_candidates` and `_ledger_keys`
/// read; the excusing view is the `replace(...)` Python builds.
struct LedgerView {
    child: &'static str,
    pairs: Pairs,
    fixed: Keyed,
    ancestor_pairs: Pairs,
    absent_alternative: &'static [&'static str],
}

impl LedgerView {
    fn of(rule: &PureScopeRule) -> Self {
        Self {
            child: rule.child,
            pairs: rule.pairs,
            fixed: rule.fixed,
            ancestor_pairs: rule.ancestor_pairs,
            absent_alternative: rule.absent_alternative,
        }
    }

    fn excuse(rule: &PureScopeRule) -> Self {
        Self {
            child: rule.unless_child,
            pairs: rule.unless_pairs,
            fixed: rule.unless_fixed,
            ancestor_pairs: &[],
            absent_alternative: &[],
        }
    }

    /// `(child, _ledger_keys(rule))`.
    fn key(&self) -> LedgerKey {
        let keys = self.pairs.iter().map(|(_, ledger_key)| *ledger_key);
        let fixed = self.fixed.iter().map(|(ledger_key, _)| *ledger_key);
        let ancestor = self.ancestor_pairs.iter().map(|(_, ledger_key)| *ledger_key);
        (self.child, keys.chain(fixed).chain(ancestor).collect())
    }

    /// `_ledger_candidates`.
    fn candidates(&self, record: &ProjectPureRecord, owner_record: Option<&ProjectPureRecord>) -> Step<Vec<Tokens>> {
        let prefix: Tokens =
            self.pairs.iter().map(|(key, _)| Ok(exact_token(value_of(record, key)?))).collect::<Step<_>>()?;
        let mut prefixes = vec![prefix.clone()];
        if !self.absent_alternative.is_empty() {
            prefixes.push(
                prefix
                    .iter()
                    .zip(self.pairs)
                    .map(
                        |(token_, (_, ledger_key))| {
                            if self.absent_alternative.contains(ledger_key) { token("n:") } else { token_.clone() }
                        },
                    )
                    .collect(),
            );
        }
        let suffix: Tokens = match owner_record {
            None => Vec::new(),
            Some(owner) => self
                .ancestor_pairs
                .iter()
                .map(|(key, _)| Ok(exact_token(value_of(owner, key)?)))
                .collect::<Step<_>>()?,
        };
        let mut alternatives: Vec<Tokens> = vec![Vec::new()];
        for (_, admitted) in self.fixed {
            alternatives = alternatives
                .iter()
                .flat_map(|chosen| {
                    admitted.iter().map(move |cell| {
                        let mut next = chosen.clone();
                        next.push(token(cell));
                        next
                    })
                })
                .collect();
        }
        Ok(prefixes
            .iter()
            .flat_map(|chosen| {
                alternatives.iter().map(|middle| chosen.iter().chain(middle).chain(&suffix).cloned().collect())
            })
            .collect())
    }
}

/// `_grouped`.
fn grouped(collected: &[(usize, PyStr)]) -> Vec<Vec<&PyStr>> {
    let mut groups: Vec<(usize, Vec<&PyStr>)> = Vec::new();
    for (owner, value) in collected {
        match groups.last_mut() {
            Some((last, values)) if last == owner => values.push(value),
            _ => groups.push((*owner, vec![value])),
        }
    }
    groups.into_iter().map(|(_, values)| values).collect()
}

/// `_close_grouped_sequences`.
fn close_grouped_sequences(frame: &PureFrame<'_>, parent_frame: Option<&mut PureFrame<'_>>) -> Step<()> {
    let specification = schema_of(frame.kind);
    let position = frame.record_position;
    for rule in specification.scope_rules {
        match rule.rule {
            PureScopeKind::GroupedSequencesEqual => {
                let grouped_ = grouped(frame.collected(rule.pairs[0]));
                let expected = grouped(frame.collected(rule.pairs[1]));
                if expected.len() != 1 || grouped_.iter().any(|group| *group != expected[0]) {
                    return scope_relation(position);
                }
            }
            PureScopeKind::GroupedAscendsByCollected => {
                let rank: HashMap<&PyStr, usize> =
                    frame.collected(rule.pairs[1]).iter().enumerate().map(|(i, (_, value))| (value, i)).collect();
                for group in grouped(frame.collected(rule.pairs[0])) {
                    if group.iter().any(|value| !rank.contains_key(value)) {
                        return scope_relation(position);
                    }
                    let ranked: Vec<usize> = group.iter().map(|value| rank[value]).collect();
                    if !ranked.windows(2).all(|pair| pair[0] < pair[1]) {
                        return scope_relation(position);
                    }
                }
            }
            PureScopeKind::GroupedGroupsAgree => {
                let groups = grouped(frame.collected(rule.pairs[0]));
                let ordered: Vec<&PyStr> = frame.collected(rule.pairs[1]).iter().map(|(_, value)| value).collect();
                if groups.len() != ordered.len() {
                    return scope_relation(position);
                }
                let rank: HashMap<&PyStr, usize> = ordered.iter().enumerate().map(|(i, value)| (*value, i)).collect();
                for group in &groups {
                    if group.iter().any(|value| !rank.contains_key(value))
                        || group.iter().any(|value| groups[rank[value]] != *group)
                    {
                        return scope_relation(position);
                    }
                }
            }
            PureScopeKind::CollectedSetsEqual => {
                let set = |pair| frame.collected(pair).iter().map(|(_, value)| value).collect::<HashSet<_>>();
                if set(rule.pairs[0]) != set(rule.pairs[1]) {
                    return scope_relation(position);
                }
            }
            PureScopeKind::CollectedSubset => {
                let contained: HashSet<&Tokens> = frame.grouped(&keyed(&rule.subset[0])).iter().collect();
                let container: HashSet<&Tokens> = frame.grouped(&keyed(&rule.subset[1])).iter().collect();
                if !contained.is_subset(&container) {
                    return scope_relation(position);
                }
            }
            PureScopeKind::CollectedImplies => {
                let first = |item: &Tokens| item.first().cloned().expect("a collected tuple has a first key");
                if !frame.grouped(&keyed(&rule.subset[0])).iter().any(|item| contains(rule.excluded, &first(item))) {
                    continue;
                }
                let observed: Tokens = rule
                    .pairs
                    .iter()
                    .map(|(key, _)| Ok(state_token(value_of(frame.record, key)?)))
                    .collect::<Step<_>>()?;
                if !rule.admitted.iter().any(|row| admits(row, &observed)) {
                    return scope_relation(position);
                }
                if frame.grouped(&keyed(&rule.subset[1])).iter().any(|item| !contains(rule.order, &first(item))) {
                    return scope_relation(position);
                }
            }
            PureScopeKind::ScopeRequiresChild => {
                if let Some((selector, admitted_when)) = rule.when.split_first() {
                    let supplied = value_of(frame.record, selector)?;
                    let observed =
                        if rule.presence.contains(selector) { presence_token(supplied) } else { state_token(supplied) };
                    if !contains(admitted_when, &observed) {
                        continue;
                    }
                }
                if !frame
                    .collected((rule.child, rule.child_key))
                    .iter()
                    .any(|(_, value)| !contains(rule.excluded, value))
                {
                    return scope_relation(position);
                }
            }
            _ => {}
        }
    }
    if PURE_SUBTREE_KINDS.contains(&frame.kind)
        && let Some(parent_frame) = parent_frame
    {
        let seen = parent_frame.seen_children.entry(frame.kind).or_default();
        let member: Tokens = frame.identity.iter().chain(frame.subtree.iter().flatten()).cloned().collect();
        if seen.contains(&member) {
            return scope_relation(position);
        }
        seen.insert(member);
    }
    for buckets in frame.buckets.values() {
        for members in buckets.values() {
            let counts: HashSet<i128> = members.iter().map(|(_, count)| *count).collect();
            let declared = if counts.len() == 1 { counts.into_iter().next() } else { None };
            let dense = members.iter().enumerate().all(|(i, (index, _))| i128::try_from(i).ok() == Some(*index));
            let complete =
                declared.is_some_and(|declared| i128::try_from(members.len()).ok() == Some(declared) || declared == -1);
            if !complete || !dense {
                return scope_relation(position);
            }
        }
    }
    Ok(())
}

/// `_membership_required`.
fn membership_required<'a>(
    record: &ProjectPureRecord,
    specification: &PureKindSpec,
    stack: &[PureFrame<'a>],
) -> Step<Vec<(&'static str, &'static str, &'a ProjectPureValue, bool)>> {
    let mut required = Vec::new();
    for rule in specification.scope_rules {
        if !matches!(rule.rule, PureScopeKind::ScopeContainsAncestor | PureScopeKind::ScopeExcludesAncestor) {
            continue;
        }
        let mut holds = true;
        for (key, expected) in rule.when_all {
            if !is(&state_token(value_of(record, key)?), expected) {
                holds = false;
                break;
            }
        }
        if !holds {
            continue;
        }
        let Some(ancestor) = ancestor_frame(stack, rule.scope) else {
            continue;
        };
        let (key, ancestor_key) = rule.pairs[0];
        required.push((
            rule.child,
            key,
            value_of(stack[ancestor].record, ancestor_key)?,
            rule.rule == PureScopeKind::ScopeContainsAncestor,
        ));
    }
    Ok(required)
}

/// `_identical_values`.
fn identical_values(left: &ProjectPureValue, right: &ProjectPureValue) -> bool {
    left == right
}

/// `_ancestor_frame`: the innermost open frame of one declared kind.
fn ancestor_frame(stack: &[PureFrame<'_>], kind: &str) -> Option<usize> {
    stack.iter().rposition(|frame| frame.kind == kind)
}

/// `_selector_token`.
fn selector_token(record: &ProjectPureRecord, key: &str, rule: &PureScopeRule) -> Step<PyStr> {
    let supplied = value_of(record, key)?;
    Ok(if rule.presence.contains(&key) { presence_token(supplied) } else { state_token(supplied) })
}

/// `_scope_rule_applies`.
fn scope_rule_applies(
    rule: &PureScopeRule,
    record: &ProjectPureRecord,
    specification: &PureKindSpec,
    stack: &[PureFrame<'_>],
) -> Step<bool> {
    if !rule.when_ancestor.is_empty() {
        let Some(ancestor) = ancestor_frame(stack, rule.scope) else {
            return Ok(false);
        };
        for (key, ancestor_key) in rule.when_ancestor {
            if !identical_values(value_of(record, key)?, value_of(stack[ancestor].record, ancestor_key)?) {
                return Ok(false);
            }
        }
    }
    if let Some((selector, admitted_when)) = rule.when.split_first()
        && !contains(admitted_when, &selector_token(record, selector, rule)?)
    {
        return Ok(false);
    }
    for (key, expected) in rule.when_all {
        if !is(&selector_token(record, key, rule)?, expected) {
            return Ok(false);
        }
    }
    match rule.at {
        "first" => match specification.ordinal_key {
            Some(ordinal_key) => Ok(integer_of(record, ordinal_key)? == 0),
            None => Ok(false),
        },
        "last" => sibling_is_terminal(record, specification, stack.last()),
        _ => Ok(true),
    }
}

/// `_validate_scope_rules`.
fn validate_scope_rules<'a>(
    record: &'a ProjectPureRecord,
    specification: &'static PureKindSpec,
    position: usize,
    stack: &mut [PureFrame<'a>],
) -> Step<()> {
    let parent = stack.len() - 1;
    for rule in specification.scope_rules {
        if !scope_rule_applies(rule, record, specification, stack)? {
            continue;
        }
        match rule.rule {
            PureScopeKind::AncestorEqual => {
                let Some(ancestor) = ancestor_frame(stack, rule.scope) else {
                    return scope_relation(position);
                };
                for (key, ancestor_key) in rule.pairs {
                    if !identical_values(value_of(record, key)?, value_of(stack[ancestor].record, ancestor_key)?) {
                        return scope_relation(position);
                    }
                }
            }
            PureScopeKind::AncestorCombination => {
                let Some(ancestor) = ancestor_frame(stack, rule.scope) else {
                    return scope_relation(position);
                };
                let mut observed = Vec::new();
                for (key, ancestor_key) in rule.pairs {
                    observed.push(state_token(value_of(record, key)?));
                    let supplied = value_of(stack[ancestor].record, ancestor_key)?;
                    observed.push(if rule.presence.contains(ancestor_key) {
                        presence_token(supplied)
                    } else {
                        state_token(supplied)
                    });
                }
                if !rule.admitted.iter().any(|row| admits(row, &observed)) {
                    return scope_relation(position);
                }
            }
            PureScopeKind::UncleCombination => {
                let Some(ancestor) = ancestor_frame(stack, rule.scope) else {
                    return scope_relation(position);
                };
                let Some((_, last)) = stack[ancestor].collected((rule.child, rule.child_key)).last() else {
                    continue;
                };
                let mut observed: Tokens =
                    rule.pairs.iter().map(|(key, _)| Ok(state_token(value_of(record, key)?))).collect::<Step<_>>()?;
                observed.push(last.clone());
                if !rule.admitted.iter().any(|row| admits(row, &observed)) {
                    return scope_relation(position);
                }
            }
            PureScopeKind::LedgerMatch | PureScopeKind::LedgerMatchUnlessLedger => {
                let Some(ledger_frame) = ancestor_frame(stack, rule.scope) else {
                    return scope_relation(position);
                };
                if rule.rule == PureScopeKind::LedgerMatchUnlessLedger {
                    let excuse = LedgerView::excuse(rule);
                    let candidates = excuse.candidates(record, None)?;
                    let excused = ledger_set(&mut stack[ledger_frame], excuse.key());
                    if candidates.iter().any(|candidate| excused.contains(candidate)) {
                        continue;
                    }
                }
                let mut owner_record = None;
                if !rule.ancestor_scope.is_empty() {
                    let Some(owner_frame) = ancestor_frame(stack, rule.ancestor_scope) else {
                        return scope_relation(position);
                    };
                    owner_record = Some(stack[owner_frame].record);
                }
                let view = LedgerView::of(rule);
                let candidates = view.candidates(record, owner_record)?;
                let ledger = ledger_set(&mut stack[ledger_frame], view.key());
                if !candidates.iter().any(|candidate| ledger.contains(candidate)) {
                    return scope_relation(position);
                }
            }
            PureScopeKind::DeferredUnlessLedger => {
                let (Some(ledger_frame), Some(outer_frame)) =
                    (ancestor_frame(stack, rule.scope), ancestor_frame(stack, rule.ancestor_scope))
                else {
                    return scope_relation(position);
                };
                let view = LedgerView::of(rule);
                let candidates = view.candidates(record, None)?;
                let near = ledger_set(&mut stack[ledger_frame], view.key());
                if candidates.iter().any(|candidate| near.contains(candidate)) {
                    continue;
                }
                let far = keyed(&rule.subset[0]);
                let candidate = vec![exact_token(value_of(record, rule.pairs[0].0)?)];
                stack[outer_frame].deferred.push((far, vec![candidate], true));
            }
            PureScopeKind::DeferredLedgerMatch | PureScopeKind::DeferredLedgerExcludes => {
                let Some(ledger_frame) = ancestor_frame(stack, rule.scope) else {
                    return scope_relation(position);
                };
                let mut deferred_owner = None;
                if !rule.ancestor_scope.is_empty() {
                    let Some(owner_frame) = ancestor_frame(stack, rule.ancestor_scope) else {
                        return scope_relation(position);
                    };
                    deferred_owner = Some(stack[owner_frame].record);
                }
                let view = LedgerView::of(rule);
                let candidates = view.candidates(record, deferred_owner)?;
                let excludes = rule.rule == PureScopeKind::DeferredLedgerExcludes;
                stack[ledger_frame].deferred.push((view.key(), candidates, excludes));
            }
            PureScopeKind::GroupFirstIncreasing => {
                let Some(ancestor) = ancestor_frame(stack, rule.scope) else {
                    return scope_relation(position);
                };
                let seen: Vec<i128> = rule.pairs.iter().map(|(key, _)| integer_of(record, key)).collect::<Step<_>>()?;
                if stack[ancestor].group_first.get(specification.kind).is_some_and(|before| seen <= *before) {
                    return scope_relation(position);
                }
                stack[ancestor].group_first.insert(specification.kind, seen);
            }
            PureScopeKind::PreviousSiblingEqual => {
                let Some(previous) = stack[parent].previous_child.get(specification.kind).copied() else {
                    continue;
                };
                for (key, previous_key) in rule.pairs {
                    if !identical_values(value_of(record, key)?, value_of(previous, previous_key)?) {
                        return scope_relation(position);
                    }
                }
            }
            PureScopeKind::PreviousSiblingIncreasing => {
                let Some(previous) = stack[parent].previous_child.get(specification.kind).copied() else {
                    continue;
                };
                if let Some((selector, admitted_when)) = rule.when.split_first()
                    && !contains(admitted_when, &state_token(value_of(previous, selector)?))
                {
                    continue;
                }
                let seen: Vec<i128> = rule
                    .pairs
                    .iter()
                    .map(|(key, _)| ordered_key(record, specification, key, rule))
                    .collect::<Step<_>>()?;
                let before: Vec<i128> = rule
                    .pairs
                    .iter()
                    .map(|(_, key)| ordered_key(previous, specification, key, rule))
                    .collect::<Step<_>>()?;
                if seen <= before {
                    return scope_relation(position);
                }
            }
            PureScopeKind::PreviousSiblingNonDecreasing => {
                let Some(previous) = stack[parent].previous_child.get(specification.kind).copied() else {
                    continue;
                };
                if let Some((selector, admitted_when)) = rule.when.split_first()
                    && !contains(admitted_when, &state_token(value_of(previous, selector)?))
                {
                    continue;
                }
                for (key, previous_key) in rule.pairs {
                    let vocabulary =
                        if rule.order.is_empty() { declared_vocabulary(specification, key)? } else { rule.order };
                    let current = index_of(vocabulary, text_of(record, key)?)?;
                    if current < index_of(vocabulary, text_of(previous, previous_key)?)? {
                        return scope_relation(position);
                    }
                }
            }
            PureScopeKind::DistinctSiblings => {
                let member: Tokens =
                    rule.distinct.iter().map(|key| Ok(exact_token(value_of(record, key)?))).collect::<Step<_>>()?;
                let seen = stack[parent].seen_children.entry(specification.kind).or_default();
                if seen.contains(&member) {
                    return scope_relation(position);
                }
                seen.insert(member);
            }
            // Every remaining shape is settled when the owning scope closes.
            _ => {}
        }
    }
    Ok(())
}

/// `_validate_state_rules`.
fn validate_state_rules(
    record: &ProjectPureRecord,
    specification: &PureKindSpec,
    position: usize,
    parent_frame: &PureFrame<'_>,
) -> Step<()> {
    for rule in specification.state_rules {
        match rule.rule {
            PureStateKind::Combination => {
                let observed: Tokens = rule
                    .keys
                    .iter()
                    .map(|key| {
                        let supplied = value_of(record, key)?;
                        Ok(if rule.presence_keys.contains(key) {
                            presence_token(supplied)
                        } else {
                            state_token(supplied)
                        })
                    })
                    .collect::<Step<_>>()?;
                if !rule.admitted.iter().any(|row| admits(row, &observed)) {
                    return record_state(position);
                }
            }
            PureStateKind::PresenceGroup => {
                let present: HashSet<bool> = rule
                    .keys
                    .iter()
                    .map(|key| Ok(value_of(record, key)?.tag != ProjectPureTag::Absent))
                    .collect::<Step<_>>()?;
                if present.len() != 1 {
                    return record_state(position);
                }
            }
            PureStateKind::Positive => {
                if integer_of(record, rule.keys[0])? < 1 {
                    return record_state(position);
                }
            }
            PureStateKind::EqualIfPresent => {
                if let Some((selector, admitted_when)) = rule.when.split_first()
                    && !contains(admitted_when, &state_token(value_of(record, selector)?))
                {
                    continue;
                }
                let (left, right) = (value_of(record, rule.keys[0])?, value_of(record, rule.keys[1])?);
                if left.tag == ProjectPureTag::Absent || right.tag == ProjectPureTag::Absent {
                    continue;
                }
                if !identical_values(left, right) {
                    return record_state(position);
                }
            }
            PureStateKind::NonEmptyIfPresent => {
                for key in rule.keys {
                    let supplied = value_of(record, key)?;
                    if supplied.tag != ProjectPureTag::Absent && supplied.text.as_ref().is_none_or(PyStr::is_empty) {
                        return record_state(position);
                    }
                }
            }
            PureStateKind::MultiRequiresTrue => {
                let (counted, flag) = (rule.keys[0], rule.keys[1]);
                if integer_of(record, counted)? > 1 && value_of(record, flag)?.boolean != Some(true) {
                    return record_state(position);
                }
            }
            PureStateKind::TerminalCombination => {
                let observed = state_token(value_of(record, rule.keys[0])?);
                let (terminal, interior) = (rule.terminal[0], rule.terminal[1]);
                let expected =
                    if sibling_is_terminal(record, specification, Some(parent_frame))? { terminal } else { interior };
                if !is(&observed, expected) {
                    return record_state(position);
                }
            }
            PureStateKind::StrictlyLess => {
                if integer_of(record, rule.keys[0])? >= integer_of(record, rule.keys[1])? {
                    return record_state(position);
                }
            }
            PureStateKind::EqualityCombination => {
                let (selector, left_key, right_key) = (rule.keys[0], rule.keys[1], rule.keys[2]);
                let left = value_of(record, left_key)?;
                let right = value_of(record, right_key)?;
                let observed = [
                    state_token(value_of(record, selector)?),
                    token(if identical_values(left, right) { "equal" } else { "distinct" }),
                ];
                if !rule
                    .admitted
                    .iter()
                    .any(|row| row.len() == 2 && is(&observed[0], row[0]) && is(&observed[1], row[1]))
                {
                    return record_state(position);
                }
            }
            PureStateKind::ModulePath => {
                for key in rule.keys {
                    let supplied = value_of(record, key)?;
                    if supplied.tag == ProjectPureTag::Absent {
                        continue;
                    }
                    if !is_pure_module_path(&supplied.text.clone().unwrap_or_default()) {
                        return record_state(position);
                    }
                }
            }
            PureStateKind::LowercaseHex => {
                let text = value_of(record, rule.keys[0])?.text.clone().unwrap_or_default();
                if text.len() != rule.text_length
                    || !text.code_points().all(|cp| matches!(cp, 0x30..=0x39 | 0x61..=0x66))
                {
                    return record_state(position);
                }
            }
        }
    }
    Ok(())
}

/// `_declared_counts`.
fn declared_counts(record: &ProjectPureRecord, specification: &PureKindSpec) -> Step<Vec<(i128, &'static str)>> {
    specification
        .counts
        .iter()
        .map(|(count_key, child_kind)| Ok((integer_of(record, count_key)?, *child_kind)))
        .collect()
}

/// `_close_frame`.
fn close_frame(frame: &PureFrame<'_>, parent_frame: Option<&mut PureFrame<'_>>) -> Step<()> {
    let position = frame.record_position;
    for (child, child_key, _, expected) in &frame.membership_required {
        if frame.membership_seen.contains(&(*child, *child_key)) != *expected {
            return scope_relation(position);
        }
    }
    if frame.kind == "module" {
        for required in PURE_REQUIRED_MODULE_RECORDS {
            if frame.child_count(required) == 0 {
                return at(ProjectPureStatus::MissingRequiredRecord, position);
            }
        }
    }
    for (declared, child_kind) in &frame.declared_counts {
        if frame.child_count(child_kind) != *declared {
            return at(ProjectPureStatus::ChildCountMismatch, position);
        }
    }
    // One set per ledger, not per deferred check (X1: per check was quadratic).
    let mut ledgers: HashMap<&LedgerKey, HashSet<&Tokens>> = HashMap::new();
    for (ledger_key, candidates, excluded) in &frame.deferred {
        let ledger = ledgers.entry(ledger_key).or_insert_with(|| {
            let tuples = frame.grouped(ledger_key);
            #[cfg(feature = "forge-counters")]
            hashed(tuples.len());
            tuples.iter().collect()
        });
        if candidates.iter().any(|candidate| ledger.contains(candidate)) == *excluded {
            return scope_relation(position);
        }
    }
    close_grouped_sequences(frame, parent_frame)
}

/// Pop the innermost frame and settle it against its parent.
fn close_top(stack: &mut Vec<PureFrame<'_>>) -> Step<()> {
    let frame = stack.pop().expect("an open frame");
    close_frame(&frame, stack.last_mut())
}

/// Evaluate one portable document into canonical bytes or one rejection.
///
/// The Python procedure documents itself as total; where it nevertheless
/// raises, this returns the same `ValueError` text as the error.
pub fn evaluate_pure_document(document: &ProjectPureDocument) -> Result<ProjectPureOutcome, PyError> {
    let records = &document.records[..];
    let walked = if records.is_empty() {
        reject(ProjectPureStatus::EmptyDocument, None, None)
    } else {
        validate_header(records).and_then(|()| validate_structure(records))
    };
    match walked {
        Ok(()) => Ok(ProjectPureOutcome {
            status: ProjectPureStatus::Ok,
            canonical_bytes: Some(encode_document(document)),
            record_position: None,
            field_position: None,
        }),
        Err(Stop::Reject(outcome)) => Ok(outcome),
        Err(Stop::Raise(error)) => Err(error),
    }
}

/// `_validate_header`.
fn validate_header(records: &[ProjectPureRecord]) -> Step<()> {
    if !is(&records[0].kind, "inspection") {
        return at(ProjectPureStatus::MissingHeaderRecord, 0);
    }
    validate_fields(&records[0], schema_of("inspection"), 0)?;
    if !records[0].fields[0].value.text.as_ref().is_some_and(|text| is(text, PURE_DOCUMENT_FORMAT_MARKER)) {
        return reject(ProjectPureStatus::UnknownFormatMarker, Some(0), Some(0));
    }
    match records.get(1) {
        None => reject(ProjectPureStatus::MissingHeaderRecord, None, None),
        Some(owner) if !is(&owner.kind, "owner") => at(ProjectPureStatus::MissingHeaderRecord, 1),
        Some(_) => Ok(()),
    }
}

/// `_validate_structure`.
fn validate_structure(records: &[ProjectPureRecord]) -> Step<()> {
    let declared_modules = integer_of(&records[0], "modules")?;
    let inspection = schema_of("inspection");
    let mut stack = vec![PureFrame::new("inspection", None, 0, declared_counts(&records[0], inspection)?, &records[0])];
    for (position, record) in records.iter().enumerate().skip(1) {
        let Some(specification) = schema(&record.kind) else {
            return at(ProjectPureStatus::UnknownRecordKind, position);
        };
        let settles = specification.parent.filter(|parent| stack.iter().any(|frame| frame.kind == *parent));
        if let Some(parent) = settles {
            while stack.last().is_some_and(|frame| frame.kind != parent) {
                close_top(&mut stack)?;
            }
        }
        validate_fields(record, specification, position)?;
        let header = PURE_HEADER_KINDS.contains(&specification.kind);
        if settles.is_none() {
            return at(
                if header { ProjectPureStatus::UnexpectedHeaderRecord } else { ProjectPureStatus::OrphanRecord },
                position,
            );
        }
        if position > 1 {
            if header {
                return at(ProjectPureStatus::UnexpectedHeaderRecord, position);
            }
            if declared_modules == 0 {
                return at(ProjectPureStatus::TrailingRecordAfterDocument, position);
            }
        }

        let parent = stack.len() - 1;
        validate_state_rules(record, specification, position, &stack[parent])?;
        validate_scope(record, specification, &stack, position)?;
        validate_order_and_ordinal(record, specification, &mut stack[parent], position)?;
        validate_scope_rules(record, specification, position, &mut stack)?;

        let kind = specification.kind;
        *stack[parent].child_counts.entry(kind).or_insert(0) += 1;
        stack[parent].previous_child.insert(kind, record);
        let identity = identity_tokens(record, specification)?;
        for frame in &mut stack {
            if PURE_SUBTREE_KINDS.contains(&frame.kind) {
                frame.subtree.push(std::iter::once(token(kind)).chain(identity.iter().cloned()).collect());
            }
        }
        for rule in specification.scope_rules {
            if rule.rule != PureScopeKind::SiblingBucketsComplete {
                continue;
            }
            let bucket: Tokens =
                rule.distinct.iter().map(|key| Ok(exact_token(value_of(record, key)?))).collect::<Step<_>>()?;
            let (index_key, count_key) = rule.pairs[0];
            let index = integer_of(record, index_key)?;
            let count = if count_key.is_empty() { -1 } else { integer_of(record, count_key)? };
            stack[parent].buckets.entry(kind).or_default().entry(bucket).or_default().push((index, count));
        }
        let parent_position = stack[parent].record_position;
        for frame in &mut stack {
            if let Some((_, entries)) = SUBSET_KEYS.iter().find(|(scope, _)| *scope == frame.kind) {
                for entry in entries.iter().filter(|entry| entry.0 == kind) {
                    let tokens: Tokens =
                        entry.1.iter().map(|key| Ok(exact_token(value_of(record, key)?))).collect::<Step<_>>()?;
                    frame.grouped_tuples.entry(keyed(entry)).or_default().push(tokens);
                }
            }
            if let Some((_, entries)) = COLLECTED_KEYS.iter().find(|(scope, _)| *scope == frame.kind) {
                for &(collected_kind, collected_key) in entries.iter().filter(|entry| entry.0 == kind) {
                    let observed = state_token(value_of(record, collected_key)?);
                    frame
                        .collected
                        .entry((collected_kind, collected_key))
                        .or_default()
                        .push((parent_position, observed));
                }
            }
        }
        for frame in &mut stack {
            for (child, child_key, required, _) in &frame.membership_required {
                if *child == kind && identical_values(value_of(record, child_key)?, required) {
                    frame.membership_seen.insert((child, child_key));
                }
            }
        }
        if specification.is_scope {
            let ordinal = match specification.ordinal_key {
                None => None,
                Some(ordinal_key) => Some(integer_of(record, ordinal_key)?),
            };
            let mut frame = PureFrame::new(kind, ordinal, position, declared_counts(record, specification)?, record);
            frame.membership_required = membership_required(record, specification, &stack)?;
            frame.identity = identity;
            stack.push(frame);
        }
    }
    while !stack.is_empty() {
        close_top(&mut stack)?;
    }
    Ok(())
}

/// `_validate_scope`: every parent ordinal equals its open scope.
fn validate_scope(
    record: &ProjectPureRecord,
    specification: &PureKindSpec,
    stack: &[PureFrame<'_>],
    position: usize,
) -> Step<()> {
    let open_ordinals: Vec<i128> = stack.iter().filter_map(|frame| frame.ordinal).collect();
    if open_ordinals.len() != specification.parent_ordinal_keys.len() {
        return at(ProjectPureStatus::ScopeOrdinalMismatch, position);
    }
    for (expected, key) in open_ordinals.iter().zip(specification.parent_ordinal_keys) {
        if integer_of(record, key)? != *expected {
            return at(ProjectPureStatus::ScopeOrdinalMismatch, position);
        }
    }
    Ok(())
}

/// `_validate_order_and_ordinal`.
fn validate_order_and_ordinal(
    record: &ProjectPureRecord,
    specification: &PureKindSpec,
    parent_frame: &mut PureFrame<'_>,
    position: usize,
) -> Step<()> {
    if specification.child_order < parent_frame.last_child_order {
        return at(
            if parent_frame.kind == "module" {
                ProjectPureStatus::SectionOrderViolation
            } else {
                ProjectPureStatus::ChildOrderViolation
            },
            position,
        );
    }
    parent_frame.last_child_order = specification.child_order;
    if specification.singleton {
        if parent_frame.child_count(specification.kind) != 0 {
            return at(ProjectPureStatus::DuplicateSingletonRecord, position);
        }
        return Ok(());
    }
    let Some(ordinal_key) = specification.ordinal_key else {
        return Ok(());
    };
    if integer_of(record, ordinal_key)? != parent_frame.child_count(specification.kind) {
        return at(ProjectPureStatus::OrdinalSequenceViolation, position);
    }
    Ok(())
}

/// `_encode_document`: kinds and keys are written raw, as Python does; an
/// accepted document holds only schema names.
fn encode_document(document: &ProjectPureDocument) -> Vec<u8> {
    let mut out = String::new();
    for record in &document.records {
        out.push_str(record.kind.as_str().expect("An accepted document holds only schema names."));
        for supplied in &record.fields {
            out.push('\t');
            out.push_str(supplied.key.as_str().expect("An accepted document holds only schema names."));
            out.push('=');
            out.push_str(&encode_pure_value(&supplied.value).expect("An accepted document encodes every value."));
        }
        out.push('\n');
    }
    out.into_bytes()
}

#[cfg(test)]
mod forge_tests;
