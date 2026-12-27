//! Closed data vocabulary for the private Phase65 SQL-plan observation
//! (`pietto._project.project_sql_plan_portable_schema`).
//!
//! The record-rule tables (`rules.rs`) were generated from the oracle and are
//! kept by hand since its removal; the Python builders `enum`, `ref`, `seq`, `mapping` and `union` only construct
//! those tables at import, so they have no Rust counterpart.

use std::collections::HashMap;
use std::sync::LazyLock;

use pyvalue::PyStr;

mod rules;

pub const FORMAT: &str = "pietto.phase65-sql-plan-observation.v1";
pub const MAX_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_RECORDS: usize = 32768;
pub const MAX_EDGES: usize = 131_072;
pub const MAX_DEPTH: usize = 64;
pub const MAX_TEXT: usize = 262_144;
pub const MAX_DIGITS: usize = 4096;

/// `Tag` (a `StrEnum`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Tag {
    Absent,
    Boolean,
    Integer,
    Float,
    Decimal,
    Text,
    Enum,
    Ref,
    Sequence,
    Mapping,
}

impl Tag {
    pub const ALL: [Self; 10] = [
        Self::Absent,
        Self::Boolean,
        Self::Integer,
        Self::Float,
        Self::Decimal,
        Self::Text,
        Self::Enum,
        Self::Ref,
        Self::Sequence,
        Self::Mapping,
    ];

    /// The member's `.value`.
    #[must_use]
    pub const fn value(self) -> &'static str {
        match self {
            Self::Absent => "absent",
            Self::Boolean => "boolean",
            Self::Integer => "integer",
            Self::Float => "float_hex",
            Self::Decimal => "decimal_text",
            Self::Text => "text",
            Self::Enum => "enum",
            Self::Ref => "ref",
            Self::Sequence => "sequence",
            Self::Mapping => "mapping",
        }
    }

    /// `Tag(text)`; `None` where Python raises `ValueError`.
    #[must_use]
    pub fn from_value(text: &PyStr) -> Option<Self> {
        Self::ALL.into_iter().find(|tag| text.as_surrogatepass_bytes() == tag.value().as_bytes())
    }
}

/// `Ref`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Ref {
    pub domain: PyStr,
    pub position: usize,
}

/// `Value.data`: `None | bool | str | Ref | tuple[Value, ...]`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Data {
    None,
    Bool(bool),
    Text(PyStr),
    Ref(Ref),
    Items(Vec<Value>),
    /// Any other object a decoder passes through unchecked (an `int`,
    /// `float`, `list` or `dict` read from JSON). No tag admits it, so the
    /// pure boundary rejects it before any equality or hash reads it.
    Other,
}

/// `Value`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Value {
    pub tag: Tag,
    pub data: Data,
}

/// `Field`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Field {
    pub name: PyStr,
    pub value: Value,
}

/// `Record`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Record {
    pub kind: PyStr,
    pub r#ref: Ref,
    pub fields: Vec<Field>,
}

/// `Document`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Document {
    pub format: PyStr,
    pub records: Vec<Record>,
}

/// `Shape`: a finite field shape.
#[derive(Debug, PartialEq, Eq, Hash)]
pub struct Shape {
    pub tags: &'static [Tag],
    pub domains: &'static [&'static str],
    pub enums: &'static [&'static str],
    pub items: Option<&'static Shape>,
    pub keys: Option<&'static Shape>,
}

/// `FieldRule`.
#[derive(Debug, PartialEq, Eq, Hash)]
pub struct FieldRule {
    pub name: &'static str,
    pub shape: &'static Shape,
}

/// `RecordRule`.
#[derive(Debug, PartialEq, Eq, Hash)]
pub struct RecordRule {
    pub domain: &'static str,
    pub fields: &'static [FieldRule],
}

/// `RECORD_RULES`, in the oracle mapping's order (predicate variants last), then
/// the kinds added by hand since (Phase88's rewrite records).
pub static RECORD_RULES: &[(&str, RecordRule)] = &rules::RECORD_RULES;

/// `PREDICATE_VARIANT_BASES`: each predicate variant kind and its base kind (and
/// `rewritten_observation`, the root of a rewritten statement's observation).
pub static PREDICATE_VARIANT_BASES: &[(&str, &str)] = &rules::PREDICATE_VARIANT_BASES;

static RULE_INDEX: LazyLock<HashMap<&'static [u8], &'static RecordRule>> =
    LazyLock::new(|| RECORD_RULES.iter().map(|(kind, rule)| (kind.as_bytes(), rule)).collect());

/// `RECORD_RULES.get(kind)`.
#[must_use]
pub fn record_rule(kind: &PyStr) -> Option<&'static RecordRule> {
    RULE_INDEX.get(kind.as_surrogatepass_bytes()).copied()
}

/// `PREDICATE_VARIANT_BASES.get(kind)`.
#[must_use]
pub fn predicate_variant_base(kind: &str) -> Option<&'static str> {
    PREDICATE_VARIANT_BASES.iter().find(|(variant, _)| *variant == kind).map(|(_, base)| *base)
}
