//! Mirror of `pietto._project.project_query_block_ir_pure_boundary`: the pure
//! portable Phase-63 query-block IR observation and its total evaluator.
//!
//! The Python dataclasses are mirrored field for field, so a value whose tag
//! and payload disagree (Python builds one only by bypassing
//! `__post_init__`) still reaches `_value_is_closed`. Python's own type
//! checks (`type(x) is str`, an exact record class) are the native shell's
//! conversion and have no counterpart here.

use std::collections::HashMap;
use std::fmt::Write as _;

use pyvalue::PyStr;

use crate::pyobj::{Py, Raise};
use crate::text::is;

mod predicates;
mod relational;
mod structure;

pub const PROJECT_QUERY_BLOCK_IR_INSPECTION_FORMAT: &str = "pietto.phase63-query-block-ir-inspection.v1";
pub const PROJECT_FLAT_RELATIONAL_IR_INSPECTION_FORMAT: &str = "pietto.phase64-flat-relational-ir-inspection.v1";
const MAX_INTEGER: i128 = (1 << 63) - 1;

macro_rules! str_enum {
    ($(#[$meta:meta])* $name:ident { $($variant:ident = $value:literal,)* }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum $name { $($variant,)* }

        impl $name {
            /// Every member, in declaration order.
            pub const ALL: &'static [Self] = &[$(Self::$variant,)*];

            /// The `StrEnum` value.
            #[must_use]
            pub const fn value(self) -> &'static str {
                match self { $(Self::$variant => $value,)* }
            }

            /// The member whose value is `value`.
            #[must_use]
            pub fn from_value(value: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|member| member.value() == value)
            }
        }
    };
}

str_enum!(ProjectQueryBlockIRPortableRefDomain {
    PlanNode = "plan_node",
    OutputValue = "output_value",
    InputSlot = "input_slot",
    Use = "use",
    OwnerEntry = "owner_entry",
    Operator = "operator",
    RowField = "row_field",
    RelationalProperty = "relational_property",
    ValueClass = "value_class",
    CandidateKey = "candidate_key",
    ValueFd = "value_fd",
    GrainOrigin = "grain_origin",
    GrainFactor = "grain_factor",
    AnalysisEntry = "analysis_entry",
    TypeEvidence = "type_evidence",
    TypeParameterSource = "type_parameter_source",
    OrderSource = "order_source",
    OrderBinding = "order_binding",
    OrderProof = "order_proof",
    Requirement = "requirement",
    Proof = "proof",
    Diagnostic = "diagnostic",
    PredicateExpression = "predicate_expression",
    PredicateCall = "predicate_call",
    PredicateEquality = "predicate_equality",
    PredicateInputKey = "predicate_input_key",
    PredicateKeyMatch = "predicate_key_match",
    ExistenceUse = "existence_use",
    ScalarAnyUse = "scalar_any_use",
    ScalarAnyValue = "scalar_any_value",
    ScalarAnyField = "scalar_any_field",
    ScalarAnyReference = "scalar_any_reference",
    ScalarAnyCandidate = "scalar_any_candidate",
    PredicateAnyScope = "predicate_any_scope",
});

str_enum!(ProjectQueryBlockIRPureTag {
    Text = "text",
    Integer = "integer",
    Boolean = "boolean",
    Enumeration = "enumeration",
    Ref = "ref",
    Refs = "refs",
    Texts = "texts",
    Integers = "integers",
    Enumerations = "enumerations",
    Absent = "absent",
});

str_enum!(ProjectQueryBlockIRRecordKind {
    Header = "header",
    OwnerEntry = "owner_entry",
    OwnerLet = "owner_let",
    Dependency = "dependency",
    Node = "node",
    Output = "output",
    InputSlot = "input_slot",
    Use = "use",
    Operator = "operator",
    RowField = "row_field",
    RelationalProperty = "relational_property",
    ValueClass = "value_class",
    CandidateKey = "candidate_key",
    ValueFd = "value_fd",
    GrainOrigin = "grain_origin",
    GrainFactor = "grain_factor",
    GrainDependency = "grain_dependency",
    WindowSelected = "window_selected",
    WindowHidden = "window_hidden",
    Algebra = "algebra",
    Condition = "condition",
    InputCorrespondence = "input_correspondence",
    PredicateExpression = "predicate_expression",
    PredicateCall = "predicate_call",
    PredicateArgument = "predicate_argument",
    PredicateJoin = "predicate_join",
    PredicateEquality = "predicate_equality",
    PredicateInputKey = "predicate_input_key",
    PredicateKeyMatch = "predicate_key_match",
    ExistenceUse = "existence_use",
    ScalarAnyUse = "scalar_any_use",
    ScalarAnyValue = "scalar_any_value",
    ScalarAnyField = "scalar_any_field",
    ScalarAnyReference = "scalar_any_reference",
    ScalarAnyCandidate = "scalar_any_candidate",
    PredicateAnyScope = "predicate_any_scope",
    Distinct = "distinct",
    Set = "set",
    SetOperand = "set_operand",
    SetFieldMap = "set_field_map",
    TypeEquivalence = "type_equivalence",
    TypeParameterSource = "type_parameter_source",
    OrderSource = "order_source",
    OrderBinding = "order_binding",
    OrderProof = "order_proof",
    Diagnostic = "diagnostic",
    Requirement = "requirement",
    Proof = "proof",
    TerminalInput = "terminal_input",
    AnalysisReverseUse = "analysis_reverse_use",
    AnalysisTopological = "analysis_topological",
    AnalysisReachability = "analysis_reachability",
    End = "end",
});

str_enum!(ProjectQueryBlockIRPureStatus {
    Ok = "ok",
    InvalidDocument = "invalid_document",
    InvalidHeader = "invalid_header",
    UnknownFormat = "unknown_format",
    InvalidRecordKind = "invalid_record_kind",
    InvalidSectionOrder = "invalid_section_order",
    InvalidField = "invalid_field",
    InvalidValue = "invalid_value",
    InvalidRef = "invalid_ref",
    DanglingRef = "dangling_ref",
    InvalidCount = "invalid_count",
    InvalidEntry = "invalid_entry",
    InvalidActiveMapping = "invalid_active_mapping",
    InvalidTerminal = "invalid_terminal",
    InvalidTopology = "invalid_topology",
    InvalidOperator = "invalid_operator",
    InvalidProperty = "invalid_property",
    InvalidGrain = "invalid_grain",
    InvalidWindow = "invalid_window",
    InvalidAnalysis = "invalid_analysis",
});

type D = ProjectQueryBlockIRPortableRefDomain;
type K = ProjectQueryBlockIRRecordKind;
type S = ProjectQueryBlockIRPureStatus;
type T = ProjectQueryBlockIRPureTag;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectQueryBlockIRPortableRef {
    pub domain: ProjectQueryBlockIRPortableRefDomain,
    pub position: i128,
}

/// `ProjectQueryBlockIRPortableRef(domain=..., position=...)`: the
/// constructor's bound check raises `ValueError`.
pub(crate) fn portable_ref(domain: D, position: i128) -> Py<ProjectQueryBlockIRPortableRef> {
    if (0..=MAX_INTEGER).contains(&position) {
        Ok(ProjectQueryBlockIRPortableRef { domain, position })
    } else {
        Err(Raise)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ProjectQueryBlockIRPureValue {
    pub tag: ProjectQueryBlockIRPureTag,
    pub text: Option<PyStr>,
    pub integer: Option<i128>,
    pub boolean: Option<bool>,
    pub enumeration: Option<PyStr>,
    pub r#ref: Option<ProjectQueryBlockIRPortableRef>,
    pub refs: Vec<ProjectQueryBlockIRPortableRef>,
    pub texts: Vec<PyStr>,
    pub integers: Vec<i128>,
    pub enumerations: Vec<PyStr>,
}

pub const PROJECT_QUERY_BLOCK_IR_PURE_ABSENT: ProjectQueryBlockIRPureValue = ProjectQueryBlockIRPureValue {
    tag: T::Absent,
    text: None,
    integer: None,
    boolean: None,
    enumeration: None,
    r#ref: None,
    refs: Vec::new(),
    texts: Vec::new(),
    integers: Vec::new(),
    enumerations: Vec::new(),
};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ProjectQueryBlockIRPureField {
    pub key: PyStr,
    pub value: ProjectQueryBlockIRPureValue,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ProjectQueryBlockIRPureRecord {
    pub kind: ProjectQueryBlockIRRecordKind,
    pub fields: Vec<ProjectQueryBlockIRPureField>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ProjectQueryBlockIRPureDocument {
    pub format_marker: PyStr,
    pub records: Vec<ProjectQueryBlockIRPureRecord>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ProjectQueryBlockIRPureOutcome {
    pub status: ProjectQueryBlockIRPureStatus,
    pub canonical_bytes: Option<Vec<u8>>,
    pub record_position: Option<usize>,
    pub field_position: Option<usize>,
}

fn value_of(tag: T) -> ProjectQueryBlockIRPureValue {
    ProjectQueryBlockIRPureValue { tag, ..PROJECT_QUERY_BLOCK_IR_PURE_ABSENT }
}

#[must_use]
pub fn project_query_block_ir_pure_text(value: PyStr) -> ProjectQueryBlockIRPureValue {
    ProjectQueryBlockIRPureValue { text: Some(value), ..value_of(T::Text) }
}

#[must_use]
pub fn project_query_block_ir_pure_integer(value: i128) -> ProjectQueryBlockIRPureValue {
    ProjectQueryBlockIRPureValue { integer: Some(value), ..value_of(T::Integer) }
}

#[must_use]
pub fn project_query_block_ir_pure_boolean(value: bool) -> ProjectQueryBlockIRPureValue {
    ProjectQueryBlockIRPureValue { boolean: Some(value), ..value_of(T::Boolean) }
}

#[must_use]
pub fn project_query_block_ir_pure_enumeration(value: PyStr) -> ProjectQueryBlockIRPureValue {
    ProjectQueryBlockIRPureValue { enumeration: Some(value), ..value_of(T::Enumeration) }
}

#[must_use]
pub fn project_query_block_ir_pure_ref(value: ProjectQueryBlockIRPortableRef) -> ProjectQueryBlockIRPureValue {
    ProjectQueryBlockIRPureValue { r#ref: Some(value), ..value_of(T::Ref) }
}

#[must_use]
pub fn project_query_block_ir_pure_refs(values: Vec<ProjectQueryBlockIRPortableRef>) -> ProjectQueryBlockIRPureValue {
    if values.is_empty() {
        PROJECT_QUERY_BLOCK_IR_PURE_ABSENT
    } else {
        ProjectQueryBlockIRPureValue { refs: values, ..value_of(T::Refs) }
    }
}

#[must_use]
pub fn project_query_block_ir_pure_texts(values: Vec<PyStr>) -> ProjectQueryBlockIRPureValue {
    if values.is_empty() {
        PROJECT_QUERY_BLOCK_IR_PURE_ABSENT
    } else {
        ProjectQueryBlockIRPureValue { texts: values, ..value_of(T::Texts) }
    }
}

#[must_use]
pub fn project_query_block_ir_pure_integers(values: Vec<i128>) -> ProjectQueryBlockIRPureValue {
    if values.is_empty() {
        PROJECT_QUERY_BLOCK_IR_PURE_ABSENT
    } else {
        ProjectQueryBlockIRPureValue { integers: values, ..value_of(T::Integers) }
    }
}

#[must_use]
pub fn project_query_block_ir_pure_enumerations(values: Vec<PyStr>) -> ProjectQueryBlockIRPureValue {
    if values.is_empty() {
        PROJECT_QUERY_BLOCK_IR_PURE_ABSENT
    } else {
        ProjectQueryBlockIRPureValue { enumerations: values, ..value_of(T::Enumerations) }
    }
}

/// `_FieldSpec`: `optional` adds `ABSENT` to the accepted tags.
struct FieldSpec {
    key: &'static str,
    tag: T,
    domain: Option<D>,
    optional: bool,
}

const fn req(key: &'static str, tag: T) -> FieldSpec {
    FieldSpec { key, tag, domain: None, optional: false }
}

const fn opt(key: &'static str, tag: T) -> FieldSpec {
    FieldSpec { key, tag, domain: None, optional: true }
}

const fn rref(key: &'static str, tag: T, domain: D) -> FieldSpec {
    FieldSpec { key, tag, domain: Some(domain), optional: false }
}

const fn oref(key: &'static str, tag: T, domain: D) -> FieldSpec {
    FieldSpec { key, tag, domain: Some(domain), optional: true }
}

/// A promoted `&'static [FieldSpec]` built from const calls.
macro_rules! fields {
    ($($spec:expr),* $(,)?) => {{
        const FIELDS: &[FieldSpec] = &[$($spec),*];
        FIELDS
    }};
}

#[allow(clippy::too_many_lines, reason = "the schema table mirrors `_SCHEMAS` entry for entry")]
const fn schema(kind: K) -> &'static [FieldSpec] {
    use ProjectQueryBlockIRPureTag::{
        Boolean as B, Enumeration as E, Integer as I, Integers as IS, Ref as R, Refs as RS, Text as TX, Texts as TS,
    };
    match kind {
        K::Diagnostic => fields![
            rref("ref", R, D::Diagnostic),
            req("code", TX),
            req("severity", E),
            req("message", TX),
            opt("path", TX),
            req("line", I),
            req("column", I),
            opt("end_line", I),
            opt("end_column", I),
        ],
        K::Requirement => fields![
            rref("ref", R, D::Requirement),
            oref("owner", R, D::OwnerEntry),
            req("scope", E),
            req("unit", E),
            req("state", E),
            req("enforcement_required", B),
            req("represented", B),
            oref("joins", RS, D::PlanNode),
            oref("inputs", RS, D::Use),
            oref("proofs", RS, D::Proof),
            oref("diagnostic", R, D::Diagnostic),
            opt("site", TX),
            opt("problems", TS),
        ],
        K::Proof => fields![
            rref("ref", R, D::Proof),
            rref("requirement", R, D::Requirement),
            req("kind", E),
            oref("joins", RS, D::PlanNode),
            oref("inputs", RS, D::Use),
            oref("producers", RS, D::OwnerEntry),
            oref("premise_nodes", RS, D::PlanNode),
            oref("children", RS, D::Proof),
            req("roots", TS),
        ],
        K::TerminalInput => {
            fields![rref("owner", R, D::OwnerEntry), req("ordinal", I), rref("blocker", R, D::OwnerEntry),]
        }
        K::Set => fields![
            rref("node", R, D::PlanNode),
            rref("output", R, D::OutputValue),
            req("kind", E),
            req("quantifier", E),
            req("operand_count", I),
            req("requires_equivalence", B),
            req("full_row_unique", B),
            rref("origin", R, D::GrainOrigin),
            req("span", TX),
        ],
        K::SetOperand => fields![
            rref("node", R, D::PlanNode),
            req("ordinal", I),
            rref("use", R, D::Use),
            rref("producer", R, D::OwnerEntry),
            rref("output", R, D::OutputValue),
            oref("fields", RS, D::RowField),
            oref("types", RS, D::TypeEvidence),
        ],
        K::SetFieldMap => fields![
            rref("node", R, D::PlanNode),
            req("position", I),
            rref("output", R, D::RowField),
            rref("inputs", RS, D::RowField),
            rref("value_uses", RS, D::Use),
            rref("membership_uses", RS, D::Use),
        ],
        K::Distinct => fields![
            rref("node", R, D::PlanNode),
            rref("input", R, D::OutputValue),
            rref("fields", RS, D::RowField),
            rref("types", RS, D::TypeEvidence),
            rref("origin", R, D::GrainOrigin),
            req("nulls_equal", B),
            req("full_row_unique", B),
            req("clause", TX),
            oref("order_proofs", RS, D::OrderProof),
        ],
        K::OrderSource => fields![
            rref("ref", R, D::OrderSource),
            rref("owner", R, D::OwnerEntry),
            req("source_kind", TX),
            oref("fields", RS, D::RowField),
            opt("site", TX),
        ],
        K::OrderBinding => fields![
            rref("ref", R, D::OrderBinding),
            rref("owner", R, D::OwnerEntry),
            rref("ordering", R, D::PlanNode),
            req("ordinal", I),
            req("item", TX),
            req("mode", E),
            oref("visible", RS, D::OrderSource),
            oref("targets", RS, D::OrderSource),
            oref("property", R, D::RelationalProperty),
            oref("seed", RS, D::ValueClass),
            oref("requested", RS, D::ValueClass),
        ],
        K::OrderProof => fields![
            rref("ref", R, D::OrderProof),
            rref("binding", R, D::OrderBinding),
            req("mode", E),
            oref("visible", RS, D::OrderSource),
            oref("targets", RS, D::OrderSource),
            oref("property", R, D::RelationalProperty),
            oref("seed", RS, D::ValueClass),
            oref("requested", RS, D::ValueClass),
            oref("closure", RS, D::ValueClass),
            opt("steps", TS),
        ],
        K::TypeEquivalence => fields![
            rref("ref", R, D::TypeEvidence),
            rref("field", R, D::RowField),
            req("capability", TX),
            oref("parents", RS, D::TypeEvidence),
            oref("parameter_source", R, D::TypeParameterSource),
        ],
        K::TypeParameterSource => fields![
            rref("ref", R, D::TypeParameterSource),
            rref("capability", R, D::TypeEvidence),
            req("owner", TX),
            req("role", E),
            req("type_name", E),
            req("site", TX),
            req("parameters", IS),
            req("argument_sites", TS),
        ],
        K::Algebra => fields![
            rref("node", R, D::PlanNode),
            rref("owner", R, D::OwnerEntry),
            rref("output", R, D::OutputValue),
            req("kind", E),
            rref("inputs", RS, D::Use),
            req("span", TX),
        ],
        K::Condition => fields![
            rref("node", R, D::PlanNode),
            req("mode", E),
            opt("scope", E),
            opt("expression", TX),
            opt("conjuncts", TS),
            opt("base", TS),
            opt("references", TS),
        ],
        K::InputCorrespondence => fields![
            rref("node", R, D::PlanNode),
            req("ordinal", I),
            rref("use", R, D::Use),
            oref("producer", R, D::OwnerEntry),
            rref("output", R, D::OutputValue),
        ],
        K::ScalarAnyUse => fields![
            rref("ref", R, D::ScalarAnyUse),
            rref("owner", R, D::OwnerEntry),
            req("authored", TX),
            req("authored_owner", TX),
            req("authored_context", TX),
            req("current", TX),
            req("context", TX),
            req("owner_definition", TX),
            req("authored_prefix", I),
            req("current_prefix", I),
            oref("values", RS, D::ScalarAnyValue),
        ],
        K::ScalarAnyValue => fields![
            rref("ref", R, D::ScalarAnyValue),
            rref("use", R, D::ScalarAnyUse),
            oref("parent", R, D::ScalarAnyValue),
            oref("target", R, D::OwnerEntry),
            req("context", TX),
            req("expression", TX),
            req("type", TX),
            req("nullability", E),
            req("field_count", I),
            opt("input_names", TS),
            oref("fields", RS, D::ScalarAnyField),
            req("reference_count", I),
            oref("references", RS, D::ScalarAnyReference),
            oref("nested", RS, D::ScalarAnyValue),
        ],
        K::ScalarAnyField => fields![
            rref("ref", R, D::ScalarAnyField),
            rref("value", R, D::ScalarAnyValue),
            req("ordinal", I),
            req("name", TX),
            req("type", TX),
            req("nullability", E),
            req("definition", TX),
        ],
        K::ScalarAnyReference => fields![
            rref("ref", R, D::ScalarAnyReference),
            rref("value", R, D::ScalarAnyValue),
            req("ordinal", I),
            req("expression", TX),
            req("candidate_count", I),
            oref("candidates", RS, D::ScalarAnyCandidate),
        ],
        K::ScalarAnyCandidate => fields![
            rref("ref", R, D::ScalarAnyCandidate),
            rref("reference", R, D::ScalarAnyReference),
            req("ordinal", I),
            req("kind", E),
            req("binding", TX),
            req("name", TX),
            req("field_name", TX),
            req("type", TX),
            req("nullability", E),
            req("field", TX),
            oref("local", R, D::ScalarAnyUse),
            oref("target", R, D::OwnerEntry),
            opt("position", I),
            opt("field_position", I),
            opt("input_names", TS),
            opt("let_expression", TX),
        ],
        K::PredicateAnyScope => fields![
            rref("expression", R, D::PredicateExpression),
            req("ordinal", I),
            rref("use", R, D::ScalarAnyUse),
            oref("target", R, D::OwnerEntry),
            opt("relation", TX),
            req("position", E),
            req("container_ordinal", I),
            req("read_ordinal", I),
            req("before", TX),
            req("after", TX),
        ],
        K::ExistenceUse => fields![
            rref("ref", R, D::ExistenceUse),
            rref("owner", R, D::OwnerEntry),
            req("authored_owner", TX),
            req("context", TX),
            req("any", TX),
            req("clause", TX),
            req("input_ordinal", I),
            req("preceding_join_count", I),
            oref("node", R, D::PlanNode),
        ],
        K::PredicateExpression => fields![
            rref("ref", R, D::PredicateExpression),
            rref("owner", R, D::OwnerEntry),
            req("role", E),
            req("context", TX),
            req("authored", TX),
            req("normalized", TX),
            oref("calls", RS, D::PredicateCall),
        ],
        K::PredicateCall => fields![
            rref("ref", R, D::PredicateCall),
            rref("expression", R, D::PredicateExpression),
            req("ordinal", I),
            req("call", TX),
            req("template", TX),
            opt("shapes", TS),
            req("expanded", TX),
            opt("mandatory", TS),
        ],
        K::PredicateArgument => fields![
            rref("call", R, D::PredicateCall),
            req("ordinal", I),
            req("binding", I),
            rref("target", R, D::OwnerEntry),
            req("parameter", TX),
            req("argument", TX),
            req("occurrence", TX),
            req("relation", TX),
            req("shape", TX),
        ],
        K::PredicateJoin => fields![
            rref("node", R, D::PlanNode),
            oref("expression", R, D::PredicateExpression),
            oref("equalities", RS, D::PredicateEquality),
            opt("bindings", IS),
            opt("key_counts", IS),
            oref("keys", RS, D::PredicateInputKey),
            oref("matches", RS, D::PredicateKeyMatch),
        ],
        K::PredicateEquality => fields![
            rref("ref", R, D::PredicateEquality),
            rref("node", R, D::PlanNode),
            req("position", I),
            req("comparison", TX),
            req("left_binding", I),
            req("left_field", I),
            req("right_binding", I),
            req("right_field", I),
            oref("calls", RS, D::PredicateCall),
        ],
        K::PredicateInputKey => fields![
            rref("ref", R, D::PredicateInputKey),
            rref("node", R, D::PlanNode),
            req("binding", I),
            req("ordinal", I),
            req("strength", E),
            // The key of at most one row has no class.
            opt("class_sizes", IS),
            opt("fields", IS),
        ],
        K::PredicateKeyMatch => fields![
            rref("ref", R, D::PredicateKeyMatch),
            rref("node", R, D::PlanNode),
            rref("key", R, D::PredicateInputKey),
            rref("equalities", RS, D::PredicateEquality),
            req("minimum", E),
            req("maximum", E),
        ],
        K::Header => fields![
            req("format", TX),
            req("verification", E),
            req("node_start", I),
            req("output_start", I),
            req("slot_start", I),
            req("use_start", I),
            req("node_end", I),
            req("output_end", I),
            req("slot_end", I),
            req("use_end", I),
            oref("schedule", RS, D::OwnerEntry),
        ],
        K::OwnerEntry => fields![
            rref("ref", R, D::OwnerEntry),
            req("module_path", TX),
            req("module_position", I),
            req("namespace", E),
            req("declaration_kind", E),
            req("declared_name", TX),
            req("declaration_position", I),
            req("variant", E),
            oref("active_output", R, D::OutputValue),
            oref("active_property", R, D::RelationalProperty),
            oref("relation_input_owner", R, D::OwnerEntry),
            oref("relation_input_use", R, D::Use),
            opt("compatibility", E),
            opt("terminal_reason", E),
            opt("blocker_kind", E),
            oref("blocker_entry", R, D::OwnerEntry),
            oref("blocker_uses", RS, D::Use),
        ],
        K::OwnerLet => fields![rref("owner", R, D::OwnerEntry), req("let_position", I)],
        K::Dependency => fields![
            rref("consumer", R, D::OwnerEntry),
            rref("target", R, D::OwnerEntry),
            req("ordinal", I),
            req("evidence_kind", E),
        ],
        K::Node => fields![rref("ref", R, D::PlanNode), req("stage", E)],
        K::Output => fields![
            rref("ref", R, D::OutputValue),
            rref("producer", R, D::PlanNode),
            req("kind", E),
            oref("owner", R, D::OwnerEntry),
            oref("row_field", R, D::RowField),
        ],
        K::InputSlot => fields![rref("ref", R, D::InputSlot), rref("consumer", R, D::PlanNode), req("ordinal", I)],
        K::Use => fields![
            rref("ref", R, D::Use),
            rref("output", R, D::OutputValue),
            rref("slot", R, D::InputSlot),
            req("kind", E),
            oref("owner", R, D::OwnerEntry),
        ],
        K::Operator => fields![
            rref("ref", R, D::Operator),
            rref("owner", R, D::OwnerEntry),
            req("ordinal", I),
            rref("node", R, D::PlanNode),
            rref("row_output", R, D::OutputValue),
            req("kind", E),
            req("evidence_kind", E),
            req("provenance", E),
            req("selected_count", I),
            req("hidden_count", I),
        ],
        K::RowField => fields![
            rref("ref", R, D::RowField),
            rref("property", R, D::RelationalProperty),
            req("field_position", I),
            req("name", TX),
            req("nullability", E),
            req("provenance", E),
            req("semantic_source_kind", E),
            oref("introduction_use", R, D::Use),
            oref("nulling_joins", RS, D::PlanNode),
            oref("final_owner", R, D::OwnerEntry),
            opt("final_kind", E),
            opt("final_position", I),
            opt("final_name", TX),
        ],
        K::RelationalProperty => fields![
            rref("ref", R, D::RelationalProperty),
            rref("owner", R, D::OwnerEntry),
            req("ordinal", I),
            rref("output", R, D::OutputValue),
            req("multiplicity", E),
            oref("fields", RS, D::RowField),
            oref("value_classes", RS, D::ValueClass),
            oref("candidate_keys", RS, D::CandidateKey),
            oref("value_fds", RS, D::ValueFd),
            oref("fd_index_universe", RS, D::ValueClass),
            oref("fd_index_facts", RS, D::ValueFd),
            req("grain_state", E),
            oref("grain_origins", RS, D::GrainOrigin),
            oref("grain_factors", RS, D::GrainFactor),
            oref("active_grain_factors", RS, D::GrainFactor),
            req("ordering_kind", E),
            opt("order_directions", T::Enumerations),
            opt("cardinality_bound", I),
            req("determinism", E),
            req("error_behavior", E),
            req("side_effects", E),
            req("evaluation_count", E),
        ],
        K::ValueClass => fields![
            rref("ref", R, D::ValueClass),
            rref("property", R, D::RelationalProperty),
            rref("members", RS, D::RowField),
        ],
        // The key of at most one row, and its FD, have no determinant.
        K::CandidateKey => fields![
            rref("ref", R, D::CandidateKey),
            rref("property", R, D::RelationalProperty),
            oref("determinants", RS, D::ValueClass),
            req("strength", E),
        ],
        K::ValueFd => fields![
            rref("ref", R, D::ValueFd),
            rref("property", R, D::RelationalProperty),
            oref("determinants", RS, D::ValueClass),
            rref("dependents", RS, D::ValueClass),
            req("strength", E),
        ],
        K::GrainOrigin => fields![
            rref("ref", R, D::GrainOrigin),
            rref("operator", R, D::PlanNode),
            req("kind", E),
            oref("factors", RS, D::GrainFactor),
        ],
        K::GrainFactor => fields![
            rref("ref", R, D::GrainFactor),
            rref("property", R, D::RelationalProperty),
            req("kind", E),
            req("use_kind", E),
            oref("owner", R, D::OwnerEntry),
            oref("operator", R, D::PlanNode),
            oref("introduction_use", R, D::Use),
            oref("nulling_joins", RS, D::PlanNode),
            req("active", B),
        ],
        K::GrainDependency => fields![
            rref("property", R, D::RelationalProperty),
            rref("determinants", RS, D::GrainFactor),
            rref("dependents", RS, D::GrainFactor),
        ],
        K::WindowSelected => fields![
            rref("operator", R, D::Operator),
            rref("owner", R, D::OwnerEntry),
            req("ordinal", I),
            rref("output", R, D::OutputValue),
            rref("row_field", R, D::RowField),
            req("evidence_kind", E),
        ],
        K::WindowHidden => fields![
            rref("operator", R, D::Operator),
            rref("owner", R, D::OwnerEntry),
            req("ordinal", I),
            req("evidence_kind", E),
        ],
        K::AnalysisReverseUse => {
            fields![rref("ref", R, D::AnalysisEntry), rref("output", R, D::OutputValue), oref("uses", RS, D::Use),]
        }
        K::AnalysisTopological => {
            fields![rref("ref", R, D::AnalysisEntry), req("position", I), rref("node", R, D::PlanNode),]
        }
        K::AnalysisReachability => fields![
            rref("ref", R, D::AnalysisEntry),
            rref("source", R, D::PlanNode),
            oref("reachable", RS, D::PlanNode),
        ],
        K::End => fields![],
    }
}

/// `_DEFINITION_DOMAINS`.
const fn definition_domain(kind: K) -> Option<D> {
    Some(match kind {
        K::OwnerEntry => D::OwnerEntry,
        K::ScalarAnyUse => D::ScalarAnyUse,
        K::ScalarAnyValue => D::ScalarAnyValue,
        K::ScalarAnyField => D::ScalarAnyField,
        K::ScalarAnyReference => D::ScalarAnyReference,
        K::ScalarAnyCandidate => D::ScalarAnyCandidate,
        K::ExistenceUse => D::ExistenceUse,
        K::PredicateExpression => D::PredicateExpression,
        K::PredicateCall => D::PredicateCall,
        K::PredicateEquality => D::PredicateEquality,
        K::PredicateInputKey => D::PredicateInputKey,
        K::PredicateKeyMatch => D::PredicateKeyMatch,
        K::Node => D::PlanNode,
        K::Output => D::OutputValue,
        K::InputSlot => D::InputSlot,
        K::Use => D::Use,
        K::Operator => D::Operator,
        K::RowField => D::RowField,
        K::RelationalProperty => D::RelationalProperty,
        K::ValueClass => D::ValueClass,
        K::CandidateKey => D::CandidateKey,
        K::ValueFd => D::ValueFd,
        K::GrainOrigin => D::GrainOrigin,
        K::GrainFactor => D::GrainFactor,
        K::AnalysisReverseUse | K::AnalysisTopological | K::AnalysisReachability => D::AnalysisEntry,
        K::TypeEquivalence => D::TypeEvidence,
        K::TypeParameterSource => D::TypeParameterSource,
        K::OrderSource => D::OrderSource,
        K::OrderBinding => D::OrderBinding,
        K::OrderProof => D::OrderProof,
        K::Diagnostic => D::Diagnostic,
        K::Requirement => D::Requirement,
        K::Proof => D::Proof,
        _ => return None,
    })
}

// ---- record access -------------------------------------------------------

type Record = ProjectQueryBlockIRPureRecord;
type Value = ProjectQueryBlockIRPureValue;
type Ref = ProjectQueryBlockIRPortableRef;
type Outcome = ProjectQueryBlockIRPureOutcome;
/// A validator's answer: `Ok(None)` passes, `Ok(Some(_))` rejects, `Err`
/// is an exception the evaluator turns into `INVALID_DOCUMENT`.
type Check = Py<Option<Outcome>>;

/// `_reject(status, record_position, field_position)`.
fn reject_at(status: S, record_position: usize, field_position: usize) -> Option<Outcome> {
    Some(Outcome {
        status,
        canonical_bytes: None,
        record_position: Some(record_position),
        field_position: Some(field_position),
    })
}

/// `_reject(status)`.
fn reject(status: S) -> Check {
    Ok(reject_at(status, 0, 0))
}

/// `_field`: the one value under `key` (`ValueError` otherwise).
fn field<'a>(record: &'a Record, key: &str) -> Py<&'a Value> {
    let mut matches = record.fields.iter().filter(|f| is(&f.key, key));
    match (matches.next(), matches.next()) {
        (Some(found), None) => Ok(&found.value),
        _ => Err(Raise),
    }
}

/// `_ref`: `cast` does not check, so an absent optional ref is `None`.
fn r(record: &Record, key: &str) -> Py<Option<Ref>> {
    Ok(field(record, key)?.r#ref)
}

/// `_ref(...)` used where `None` raises (`.position`, `declared[...]`).
fn rq(record: &Record, key: &str) -> Py<Ref> {
    r(record, key)?.ok_or(Raise)
}

fn rs<'a>(record: &'a Record, key: &str) -> Py<&'a [Ref]> {
    Ok(&field(record, key)?.refs)
}

/// `_integer` where `None` would raise (arithmetic, ordering, `range`).
fn int(record: &Record, key: &str) -> Py<i128> {
    field(record, key)?.integer.ok_or(Raise)
}

fn text<'a>(record: &'a Record, key: &str) -> Py<Option<&'a PyStr>> {
    Ok(field(record, key)?.text.as_ref())
}

fn en<'a>(record: &'a Record, key: &str) -> Py<Option<&'a PyStr>> {
    Ok(field(record, key)?.enumeration.as_ref())
}

/// `_enumeration(record, key) == literal`.
fn en_is(record: &Record, key: &str, literal: &str) -> Py<bool> {
    Ok(en(record, key)?.is_some_and(|value| is(value, literal)))
}

/// `_enumeration(record, key) in {literals}`.
fn en_in(record: &Record, key: &str, literals: &[&str]) -> Py<bool> {
    Ok(en(record, key)?.is_some_and(|value| literals.iter().any(|literal| is(value, literal))))
}

fn ens<'a>(record: &'a Record, key: &str) -> Py<&'a [PyStr]> {
    Ok(&field(record, key)?.enumerations)
}

fn boolean(record: &Record, key: &str) -> Py<bool> {
    field(record, key)?.boolean.ok_or(Raise)
}

fn absent(record: &Record, key: &str) -> Py<bool> {
    Ok(field(record, key)?.tag == T::Absent)
}

/// `json.loads(_text(record, key))`.
fn syntax(record: &Record, key: &str) -> Py<pyvalue::json::Value> {
    crate::pyobj::json_opt(text(record, key)?)
}

fn records(document: &ProjectQueryBlockIRPureDocument, kind: K) -> Vec<&Record> {
    document.records.iter().filter(|record| record.kind == kind).collect()
}

fn flat(document: &ProjectQueryBlockIRPureDocument) -> bool {
    is(&document.format_marker, PROJECT_FLAT_RELATIONAL_IR_INSPECTION_FORMAT)
}

/// `declared`: every defined ref and its record.
struct Declared<'a> {
    map: HashMap<Ref, &'a Record>,
}

impl<'a> Declared<'a> {
    /// `declared[ref]`: `KeyError` for a missing or `None` ref.
    fn get(&self, key: Option<Ref>) -> Py<&'a Record> {
        key.and_then(|key| self.map.get(&key).copied()).ok_or(Raise)
    }

    fn at(&self, key: Ref) -> Py<&'a Record> {
        self.get(Some(key))
    }

    fn contains(&self, key: Ref) -> bool {
        self.map.contains_key(&key)
    }
}

/// `_let_positions`.
fn let_positions(document: &ProjectQueryBlockIRPureDocument) -> Py<HashMap<Option<Ref>, i128>> {
    records(document, K::OwnerLet)
        .into_iter()
        .map(|record| Ok((r(record, "owner")?, int(record, "let_position")?)))
        .collect()
}

/// `range(len(values))` as a comparison target.
fn is_range(values: impl IntoIterator<Item = i128>) -> bool {
    values.into_iter().enumerate().all(|(i, value)| i128::try_from(i).is_ok_and(|i| i == value))
}

// ---- shape -----------------------------------------------------------------

fn value_is_closed(value: &Value) -> bool {
    let payloads = [
        value.text.is_some(),
        value.integer.is_some(),
        value.boolean.is_some(),
        value.enumeration.is_some(),
        value.r#ref.is_some(),
        !value.refs.is_empty(),
        !value.texts.is_empty(),
        !value.integers.is_empty(),
        !value.enumerations.is_empty(),
    ];
    let count = payloads.iter().filter(|present| **present).count();
    if value.tag == T::Absent {
        return count == 0;
    }
    let selected = match value.tag {
        T::Text => payloads[0],
        T::Integer => payloads[1],
        T::Boolean => payloads[2],
        T::Enumeration => payloads[3],
        T::Ref => payloads[4],
        T::Refs => payloads[5],
        T::Texts => payloads[6],
        T::Integers => payloads[7],
        T::Enumerations | T::Absent => payloads[8],
    };
    selected
        && count == 1
        && value.integer.iter().chain(&value.integers).all(|i| (0..=MAX_INTEGER).contains(i))
        && value.r#ref.iter().chain(&value.refs).all(|r| (0..=MAX_INTEGER).contains(&r.position))
}

fn validate_shape(document: &ProjectQueryBlockIRPureDocument) -> Option<Outcome> {
    let records = &document.records;
    if records.first().is_none_or(|record| record.kind != K::Header) {
        return reject_at(S::InvalidHeader, 0, 0);
    }
    if records.last().is_none_or(|record| record.kind != K::End) {
        return reject_at(S::InvalidSectionOrder, records.len(), 0);
    }
    for (record_position, record) in records.iter().enumerate() {
        let schema = schema(record.kind);
        if record.fields.len() != schema.len() {
            return reject_at(S::InvalidField, record_position, 0);
        }
        for (field_position, (field, expected)) in record.fields.iter().zip(schema).enumerate() {
            if !is(&field.key, expected.key) {
                return reject_at(S::InvalidField, record_position, field_position);
            }
            let tag = field.value.tag;
            if !(tag == expected.tag || (expected.optional && tag == T::Absent)) || !value_is_closed(&field.value) {
                return reject_at(S::InvalidValue, record_position, field_position);
            }
            if let Some(domain) = expected.domain
                && field.value.r#ref.iter().chain(&field.value.refs).any(|r| r.domain != domain)
            {
                return reject_at(S::InvalidRef, record_position, field_position);
            }
        }
    }
    if records.windows(2).any(|pair| pair[0].kind > pair[1].kind) {
        return reject_at(S::InvalidSectionOrder, 0, 0);
    }
    if records.iter().filter(|record| record.kind == K::Header).count() != 1 {
        return reject_at(S::InvalidHeader, 0, 0);
    }
    if records.iter().filter(|record| record.kind == K::End).count() != 1 {
        return reject_at(S::InvalidSectionOrder, 0, 0);
    }
    None
}

fn validate_header_and_counts(document: &ProjectQueryBlockIRPureDocument) -> Check {
    let header = &document.records[0];
    let marker = &document.format_marker;
    if !(is(marker, PROJECT_QUERY_BLOCK_IR_INSPECTION_FORMAT)
        || is(marker, PROJECT_FLAT_RELATIONAL_IR_INSPECTION_FORMAT))
        || text(header, "format")? != Some(marker)
    {
        return Ok(reject_at(S::UnknownFormat, 0, 0));
    }
    if !en_is(header, "verification", "verified")? {
        return Ok(reject_at(S::InvalidHeader, 0, 1));
    }
    let mut bounds = [0_i128; 8];
    for (slot, key) in bounds.iter_mut().zip([
        "node_start",
        "output_start",
        "slot_start",
        "use_start",
        "node_end",
        "output_end",
        "slot_end",
        "use_end",
    ]) {
        *slot = int(header, key)?;
    }
    let (starts, ends) = bounds.split_at(4);
    if starts.iter().zip(ends).any(|(start, end)| start > end) {
        return reject(S::InvalidCount);
    }
    // shortcut: CPython builds `tuple(range(end))` here and, for an end near
    // 2**63 (or past free memory), raises a MemoryError the evaluator does not
    // catch; Rust compares without building it and answers the rejection.
    // Only a hand-made document reaches it; model the escape if a caller can.
    for (kind, domain, end) in [
        (K::Node, D::PlanNode, ends[0]),
        (K::Output, D::OutputValue, ends[1]),
        (K::InputSlot, D::InputSlot, ends[2]),
        (K::Use, D::Use, ends[3]),
    ] {
        let refs = records(document, kind).into_iter().map(|record| rq(record, "ref")).collect::<Py<Vec<_>>>()?;
        if refs.iter().any(|r| r.domain != domain)
            || i128::try_from(refs.len()).ok() != Some(end.max(0))
            || !is_range(refs.iter().map(|r| r.position))
        {
            return reject(S::InvalidCount);
        }
    }
    for node in records(document, K::Node) {
        let late = en_in(node, "stage", &["phase63", "phase64"])?;
        if late != (rq(node, "ref")?.position >= starts[0]) {
            return reject(S::InvalidCount);
        }
    }
    Ok(None)
}

fn declared_refs(document: &ProjectQueryBlockIRPureDocument) -> Py<Result<Declared<'_>, Option<Outcome>>> {
    let mut map = HashMap::new();
    let mut by_domain: HashMap<D, Vec<Ref>> = HashMap::new();
    for (record_position, record) in document.records.iter().enumerate() {
        let Some(domain) = definition_domain(record.kind) else { continue };
        let reference = rq(record, "ref")?;
        if reference.domain != domain || map.contains_key(&reference) {
            return Ok(Err(reject_at(S::InvalidRef, record_position, 0)));
        }
        map.insert(reference, record);
        by_domain.entry(domain).or_default().push(reference);
    }
    if by_domain.values().any(|refs| !is_range(refs.iter().map(|r| r.position))) {
        return Ok(Err(reject_at(S::InvalidCount, 0, 0)));
    }
    for (record_position, record) in document.records.iter().enumerate() {
        for (field_position, field) in record.fields.iter().enumerate() {
            if field.value.r#ref.iter().chain(&field.value.refs).any(|r| !map.contains_key(r)) {
                return Ok(Err(reject_at(S::DanglingRef, record_position, field_position)));
            }
        }
    }
    Ok(Ok(Declared { map }))
}

// ---- encoding --------------------------------------------------------------

fn escape_text(value: &PyStr, out: &mut String) {
    for cp in value.code_points() {
        match cp {
            0x5C => out.push_str("\\\\"),
            0x09 => out.push_str("\\t"),
            0x0A => out.push_str("\\n"),
            0x0D => out.push_str("\\r"),
            0x2C => out.push_str("\\,"),
            0x3A => out.push_str("\\:"),
            0x3D => out.push_str("\\="),
            0x00..0x20 | 0x7F..=0x9F => {
                let _ = write!(out, "\\x{cp:02x}");
            }
            0xD800..=0xDFFF => {
                let _ = write!(out, "\\u{cp:04x}");
            }
            _ => out.push(char::from_u32(cp).unwrap_or(char::REPLACEMENT_CHARACTER)),
        }
    }
}

fn encode_ref(reference: Ref, out: &mut String) {
    let _ = write!(out, "{}:{}", reference.domain.value(), reference.position);
}

fn join<I>(out: &mut String, items: impl IntoIterator<Item = I>, mut each: impl FnMut(I, &mut String)) {
    for (i, item) in items.into_iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        each(item, out);
    }
}

fn encode_value(value: &Value, out: &mut String) {
    match value.tag {
        T::Absent => out.push_str("n:"),
        T::Text => {
            out.push_str("t:");
            escape_text(value.text.as_ref().unwrap_or(&PyStr::new()), out);
        }
        T::Integer => {
            let _ = write!(out, "i:{}", value.integer.unwrap_or_default());
        }
        T::Boolean => out.push_str(if value.boolean == Some(true) { "b:1" } else { "b:0" }),
        T::Enumeration => {
            out.push_str("e:");
            escape_text(value.enumeration.as_ref().unwrap_or(&PyStr::new()), out);
        }
        T::Ref => {
            out.push_str("r:");
            if let Some(reference) = value.r#ref {
                encode_ref(reference, out);
            }
        }
        T::Refs => {
            out.push_str("q:");
            join(out, &value.refs, |reference, out| encode_ref(*reference, out));
        }
        T::Texts => {
            out.push_str("s:");
            join(out, &value.texts, escape_text);
        }
        T::Integers => {
            out.push_str("j:");
            join(out, &value.integers, |integer, out| {
                let _ = write!(out, "{integer}");
            });
        }
        T::Enumerations => {
            out.push_str("z:");
            join(out, &value.enumerations, escape_text);
        }
    }
}

/// `_encode_document`; `None` where `.encode("utf-8")` raises (a key with a
/// lone surrogate).
fn encode_document(document: &ProjectQueryBlockIRPureDocument) -> Option<Vec<u8>> {
    let mut out = String::new();
    for record in &document.records {
        out.push_str(record.kind.value());
        for field in &record.fields {
            out.push('\t');
            out.push_str(field.key.as_str()?);
            out.push('=');
            encode_value(&field.value, &mut out);
        }
        out.push('\n');
    }
    Some(out.into_bytes())
}

// ---- evaluation ------------------------------------------------------------

type Validation = for<'a> fn(&'a ProjectQueryBlockIRPureDocument, &Declared<'a>) -> Check;

fn evaluate(document: &ProjectQueryBlockIRPureDocument) -> Py<Outcome> {
    if let Some(rejection) = validate_shape(document) {
        return Ok(rejection);
    }
    if let Some(rejection) = validate_header_and_counts(document)? {
        return Ok(rejection);
    }
    let declared = match declared_refs(document)? {
        Ok(declared) => declared,
        Err(rejection) => return rejection.ok_or(Raise),
    };
    let validations: [Validation; 15] = [
        structure::validate_entries,
        structure::validate_topology,
        structure::validate_operators,
        structure::validate_properties,
        structure::validate_grain,
        structure::validate_windows,
        relational::validate_algebra,
        predicates::validate_predicates,
        predicates::validate_existence,
        predicates::validate_scalar_any,
        predicates::validate_predicate_any_scopes,
        relational::validate_distincts,
        relational::validate_sets,
        relational::validate_requirements,
        structure::validate_analysis,
    ];
    for validation in validations {
        if let Some(rejection) = validation(document, &declared)? {
            return Ok(rejection);
        }
    }
    Ok(Outcome {
        status: S::Ok,
        canonical_bytes: Some(encode_document(document).ok_or(Raise)?),
        record_position: None,
        field_position: None,
    })
}

/// `evaluate_project_query_block_ir_document`: validate and encode one
/// portable document without ambient state.
#[must_use]
pub fn evaluate_project_query_block_ir_document(
    document: &ProjectQueryBlockIRPureDocument,
) -> ProjectQueryBlockIRPureOutcome {
    evaluate(document).unwrap_or(Outcome {
        status: S::InvalidDocument,
        canonical_bytes: None,
        record_position: Some(0),
        field_position: Some(0),
    })
}
