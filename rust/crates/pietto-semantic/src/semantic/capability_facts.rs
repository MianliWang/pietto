//! Mirror of `pietto.semantic.capability_facts` (`src/pietto/semantic/capability_facts.py`, 230 lines; Pietto 191f0eed).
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

use pyvalue::{PyError, PyErrorKind};

use crate::generated::capability_tables::{DISPOSITIONS, EVIDENCE, FactRow};

/// py: `semantic/capability_facts.py:11`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CapabilityDomain {
    /// `LOGICAL_TYPE`
    LogicalType,
    /// `LITERAL`
    Literal,
    /// `PARAMETER`
    Parameter,
    /// `SCALAR_FUNCTION`
    ScalarFunction,
    /// `UNARY_OPERATOR`
    UnaryOperator,
    /// `BINARY_OPERATOR`
    BinaryOperator,
    /// `COMPARISON`
    Comparison,
    /// `NULL_TEST`
    NullTest,
    /// `CLAUSE`
    Clause,
    /// `AGGREGATE`
    Aggregate,
    /// `WINDOW_FUNCTION`
    WindowFunction,
    /// `EXPRESSION_STAGE`
    ExpressionStage,
    /// `CONVERSION`
    Conversion,
    /// `DIALECT_LOWERING`
    DialectLowering,
    /// `EXTENSION_SIGNATURE`
    ExtensionSignature,
}
impl CapabilityDomain {
    pub const ALL: &'static [Self] = &[
        Self::LogicalType,
        Self::Literal,
        Self::Parameter,
        Self::ScalarFunction,
        Self::UnaryOperator,
        Self::BinaryOperator,
        Self::Comparison,
        Self::NullTest,
        Self::Clause,
        Self::Aggregate,
        Self::WindowFunction,
        Self::ExpressionStage,
        Self::Conversion,
        Self::DialectLowering,
        Self::ExtensionSignature,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::LogicalType => "logical_type",
            Self::Literal => "literal",
            Self::Parameter => "parameter",
            Self::ScalarFunction => "scalar_function",
            Self::UnaryOperator => "unary_operator",
            Self::BinaryOperator => "binary_operator",
            Self::Comparison => "comparison",
            Self::NullTest => "null_test",
            Self::Clause => "clause",
            Self::Aggregate => "aggregate",
            Self::WindowFunction => "window_function",
            Self::ExpressionStage => "expression_stage",
            Self::Conversion => "conversion",
            Self::DialectLowering => "dialect_lowering",
            Self::ExtensionSignature => "extension_signature",
        }
    }
}
impl PartialOrd for CapabilityDomain {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for CapabilityDomain {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/capability_facts.py:31`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CapabilitySupport {
    /// `SUPPORTED`
    Supported,
    /// `EXPLICITLY_UNSUPPORTED`
    ExplicitlyUnsupported,
}
impl CapabilitySupport {
    pub const ALL: &'static [Self] = &[Self::Supported, Self::ExplicitlyUnsupported];
    pub fn value(self) -> &'static str {
        match self {
            Self::Supported => "supported",
            Self::ExplicitlyUnsupported => "explicitly_unsupported",
        }
    }
}
impl PartialOrd for CapabilitySupport {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for CapabilitySupport {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/capability_facts.py:38`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CapabilityDispositionKind {
    /// `NONE`
    None,
    /// `DEFERRED`
    Deferred,
    /// `OUT_OF_SCOPE`
    OutOfScope,
}
impl CapabilityDispositionKind {
    pub const ALL: &'static [Self] = &[Self::None, Self::Deferred, Self::OutOfScope];
    pub fn value(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Deferred => "deferred",
            Self::OutOfScope => "out_of_scope",
        }
    }
}
impl PartialOrd for CapabilityDispositionKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for CapabilityDispositionKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/capability_facts.py:46`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CapabilityEvidenceSource {
    /// `GRAMMAR_AST`
    GrammarAst,
    /// `SEMANTIC_CATALOG`
    SemanticCatalog,
    /// `SEMANTIC_PROCEDURE`
    SemanticProcedure,
    /// `SEMANTIC_MODEL`
    SemanticModel,
    /// `IR`
    Ir,
    /// `BACKEND`
    Backend,
    /// `PROJECT`
    Project,
    /// `PUBLIC`
    Public,
    /// `ROADMAP`
    Roadmap,
    /// `TEST`
    Test,
    /// `SPEC`
    Spec,
}
impl CapabilityEvidenceSource {
    pub const ALL: &'static [Self] = &[
        Self::GrammarAst,
        Self::SemanticCatalog,
        Self::SemanticProcedure,
        Self::SemanticModel,
        Self::Ir,
        Self::Backend,
        Self::Project,
        Self::Public,
        Self::Roadmap,
        Self::Test,
        Self::Spec,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::GrammarAst => "grammar_ast",
            Self::SemanticCatalog => "semantic_catalog",
            Self::SemanticProcedure => "semantic_procedure",
            Self::SemanticModel => "semantic_model",
            Self::Ir => "ir",
            Self::Backend => "backend",
            Self::Project => "project",
            Self::Public => "public",
            Self::Roadmap => "roadmap",
            Self::Test => "test",
            Self::Spec => "spec",
        }
    }
}
impl PartialOrd for CapabilityEvidenceSource {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for CapabilityEvidenceSource {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/capability_facts.py:62`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CapabilityReasonCode {
    /// `NO_CATALOG_ENTRY`
    NoCatalogEntry,
    /// `NOT_EVIDENCED`
    NotEvidenced,
    /// `NO_CURRENT_RESULT_RULE`
    NoCurrentResultRule,
    /// `UNRESOLVED_EXPRESSION`
    UnresolvedExpression,
    /// `NULL_LITERAL_NO_CONCRETE_TYPE`
    NullLiteralNoConcreteType,
    /// `UNKNOWN_NULLABILITY`
    UnknownNullability,
    /// `SQL_THREE_VALUED_TRUTH`
    SqlThreeValuedTruth,
    /// `DIALECT_LOWERING_GAP`
    DialectLoweringGap,
    /// `CONFLICTING_EVIDENCE`
    ConflictingEvidence,
    /// `EXTENSION_CATALOG_UNDECLARED`
    ExtensionCatalogUndeclared,
    /// `EXTENSION_CATALOG_SELECTION_AMBIGUOUS`
    ExtensionCatalogSelectionAmbiguous,
    /// `EXTENSION_CATALOG_SELECTION_CONFLICT`
    ExtensionCatalogSelectionConflict,
    /// `EXTENSION_CATALOG_TARGET_MISMATCH`
    ExtensionCatalogTargetMismatch,
    /// `EXTENSION_CATALOG_NOT_PROVIDER_ELIGIBLE`
    ExtensionCatalogNotProviderEligible,
    /// `EXTENSION_CATALOGED_UNMODELED`
    ExtensionCatalogedUnmodeled,
    /// `EXTENSION_CATALOG_COMPLETENESS_INCOMPLETE`
    ExtensionCatalogCompletenessIncomplete,
    /// `EXTENSION_CATALOG_COMPLETENESS_CONFLICT`
    ExtensionCatalogCompletenessConflict,
    /// `EXTENSION_CATALOG_COMPLETENESS_UNAVAILABLE`
    ExtensionCatalogCompletenessUnavailable,
}
impl CapabilityReasonCode {
    pub const ALL: &'static [Self] = &[
        Self::NoCatalogEntry,
        Self::NotEvidenced,
        Self::NoCurrentResultRule,
        Self::UnresolvedExpression,
        Self::NullLiteralNoConcreteType,
        Self::UnknownNullability,
        Self::SqlThreeValuedTruth,
        Self::DialectLoweringGap,
        Self::ConflictingEvidence,
        Self::ExtensionCatalogUndeclared,
        Self::ExtensionCatalogSelectionAmbiguous,
        Self::ExtensionCatalogSelectionConflict,
        Self::ExtensionCatalogTargetMismatch,
        Self::ExtensionCatalogNotProviderEligible,
        Self::ExtensionCatalogedUnmodeled,
        Self::ExtensionCatalogCompletenessIncomplete,
        Self::ExtensionCatalogCompletenessConflict,
        Self::ExtensionCatalogCompletenessUnavailable,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::NoCatalogEntry => "no_catalog_entry",
            Self::NotEvidenced => "not_evidenced",
            Self::NoCurrentResultRule => "no_current_result_rule",
            Self::UnresolvedExpression => "unresolved_expression",
            Self::NullLiteralNoConcreteType => "null_literal_no_concrete_type",
            Self::UnknownNullability => "unknown_nullability",
            Self::SqlThreeValuedTruth => "sql_three_valued_truth",
            Self::DialectLoweringGap => "dialect_lowering_gap",
            Self::ConflictingEvidence => "conflicting_evidence",
            Self::ExtensionCatalogUndeclared => "extension_catalog_undeclared",
            Self::ExtensionCatalogSelectionAmbiguous => "extension_catalog_selection_ambiguous",
            Self::ExtensionCatalogSelectionConflict => "extension_catalog_selection_conflict",
            Self::ExtensionCatalogTargetMismatch => "extension_catalog_target_mismatch",
            Self::ExtensionCatalogNotProviderEligible => "extension_catalog_not_provider_eligible",
            Self::ExtensionCatalogedUnmodeled => "extension_cataloged_unmodeled",
            Self::ExtensionCatalogCompletenessIncomplete => {
                "extension_catalog_completeness_incomplete"
            }
            Self::ExtensionCatalogCompletenessConflict => "extension_catalog_completeness_conflict",
            Self::ExtensionCatalogCompletenessUnavailable => {
                "extension_catalog_completeness_unavailable"
            }
        }
    }
}
impl PartialOrd for CapabilityReasonCode {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for CapabilityReasonCode {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// A Python `ValueError` with its exact `str(exc)`.
pub(crate) fn value_error(message: impl Into<String>) -> PyError {
    PyError {
        kind: PyErrorKind::ValueError,
        message: message.into(),
    }
}

/// Python `not text.strip()`: empty or only `str.isspace` code points.
pub(crate) fn is_blank(text: &str) -> bool {
    text.chars().all(|ch| pyvalue::unicode::is_space(ch as u32))
}

/// py: `semantic/capability_facts.py:89` (the `type(value) is not str` half is the Rust type)
pub fn _require_nonblank_text(value: &str, field_name: &str) -> Result<String, PyError> {
    if is_blank(value) {
        return Err(value_error(format!(
            "{field_name} requires exact nonblank text"
        )));
    }
    Ok(value.to_owned())
}

/// py: `semantic/capability_facts.py:97`
pub fn _require_optional_nonblank_text(
    value: Option<&str>,
    field_name: &str,
) -> Result<Option<String>, PyError> {
    value
        .map(|text| _require_nonblank_text(text, field_name))
        .transpose()
}

/// py: `semantic/capability_facts.py:109`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CapabilityKey {
    pub domain: crate::semantic::capability_facts::CapabilityDomain,
    pub subject: Option<String>,
    pub operation: Option<String>,
    pub operands: Vec<String>,
    pub context: Option<String>,
    pub dialect: Option<String>,
    pub extension: Option<String>,
}
impl CapabilityKey {
    /// `CapabilityKey(domain, subject, operation, operands, context, dialect, extension)`.
    pub fn new(
        domain: CapabilityDomain,
        subject: Option<&str>,
        operation: Option<&str>,
        operands: &[&str],
        context: Option<&str>,
        dialect: Option<&str>,
        extension: Option<&str>,
    ) -> Result<Self, PyError> {
        let key = Self {
            domain,
            subject: subject.map(str::to_owned),
            operation: operation.map(str::to_owned),
            operands: operands
                .iter()
                .map(|operand| (*operand).to_owned())
                .collect(),
            context: context.map(str::to_owned),
            dialect: dialect.map(str::to_owned),
            extension: extension.map(str::to_owned),
        };
        key.__post_init__()?;
        Ok(key)
    }

    /// py: line 120
    pub fn __post_init__(&self) -> Result<(), PyError> {
        let subject = _require_optional_nonblank_text(self.subject.as_deref(), "subject")?;
        let operation = _require_optional_nonblank_text(self.operation.as_deref(), "operation")?;
        if subject.is_none() && operation.is_none() {
            return Err(value_error("Capability key requires subject or operation"));
        }
        for operand in &self.operands {
            _require_nonblank_text(operand, "operand")?;
        }
        _require_optional_nonblank_text(self.context.as_deref(), "context")?;
        let dialect = _require_optional_nonblank_text(self.dialect.as_deref(), "dialect")?;
        let extension = _require_optional_nonblank_text(self.extension.as_deref(), "extension")?;
        if extension.is_some() && dialect.is_none() {
            return Err(value_error("Capability key extension requires a dialect"));
        }
        Ok(())
    }
}

/// py: `semantic/capability_facts.py:150`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CapabilityDisposition {
    pub kind: crate::semantic::capability_facts::CapabilityDispositionKind,
    pub owner: Option<String>,
    pub reason: Option<String>,
}
impl CapabilityDisposition {
    /// `CapabilityDisposition(kind, owner, reason)`.
    pub fn new(
        kind: CapabilityDispositionKind,
        owner: Option<&str>,
        reason: Option<&str>,
    ) -> Result<Self, PyError> {
        let disposition = Self {
            kind,
            owner: owner.map(str::to_owned),
            reason: reason.map(str::to_owned),
        };
        disposition.__post_init__()?;
        Ok(disposition)
    }

    /// py: line 157
    pub fn __post_init__(&self) -> Result<(), PyError> {
        let owner = _require_optional_nonblank_text(self.owner.as_deref(), "owner")?;
        let reason = _require_optional_nonblank_text(self.reason.as_deref(), "reason")?;
        if self.kind == CapabilityDispositionKind::None {
            if owner.is_some() || reason.is_some() {
                return Err(value_error("NONE disposition forbids owner and reason"));
            }
            return Ok(());
        }
        if owner.is_none() || reason.is_none() {
            return Err(value_error(
                "Deferred dispositions require owner and reason",
            ));
        }
        Ok(())
    }
}

/// py: `semantic/capability_facts.py:173`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CapabilityEvidence {
    pub source: crate::semantic::capability_facts::CapabilityEvidenceSource,
    pub source_path: String,
    pub source_reference: String,
    pub reason: Option<crate::semantic::capability_facts::CapabilityReasonCode>,
    pub dialect: Option<String>,
    pub backend: Option<String>,
    pub extension: Option<String>,
}
impl CapabilityEvidence {
    /// `CapabilityEvidence(source, source_path, source_reference, reason, dialect, backend, extension)`.
    pub fn new(
        source: CapabilityEvidenceSource,
        source_path: &str,
        source_reference: &str,
        reason: Option<CapabilityReasonCode>,
        dialect: Option<&str>,
        backend: Option<&str>,
        extension: Option<&str>,
    ) -> Result<Self, PyError> {
        let evidence = Self {
            source,
            source_path: source_path.to_owned(),
            source_reference: source_reference.to_owned(),
            reason,
            dialect: dialect.map(str::to_owned),
            backend: backend.map(str::to_owned),
            extension: extension.map(str::to_owned),
        };
        evidence.__post_init__()?;
        Ok(evidence)
    }

    /// py: line 184
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_nonblank_text(&self.source_path, "source_path")?;
        _require_nonblank_text(&self.source_reference, "source_reference")?;
        let dialect = _require_optional_nonblank_text(self.dialect.as_deref(), "dialect")?;
        _require_optional_nonblank_text(self.backend.as_deref(), "backend")?;
        let extension = _require_optional_nonblank_text(self.extension.as_deref(), "extension")?;
        if extension.is_some() && dialect.is_none() {
            return Err(value_error(
                "Capability evidence extension requires a dialect",
            ));
        }
        Ok(())
    }
}

/// py: `semantic/capability_facts.py:201`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CapabilityFact {
    pub key: std::sync::Arc<crate::semantic::capability_facts::CapabilityKey>,
    pub support: crate::semantic::capability_facts::CapabilitySupport,
    pub disposition: std::sync::Arc<crate::semantic::capability_facts::CapabilityDisposition>,
    pub evidence: Vec<std::sync::Arc<crate::semantic::capability_facts::CapabilityEvidence>>,
}
impl CapabilityFact {
    /// `CapabilityFact(key, support, disposition, evidence)`.
    pub fn new(
        key: Arc<CapabilityKey>,
        support: CapabilitySupport,
        disposition: Arc<CapabilityDisposition>,
        evidence: Vec<Arc<CapabilityEvidence>>,
    ) -> Result<Self, PyError> {
        let fact = Self {
            key,
            support,
            disposition,
            evidence,
        };
        fact.__post_init__()?;
        Ok(fact)
    }

    /// py: line 209
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.evidence.is_empty() {
            return Err(value_error("Capability fact requires evidence"));
        }
        if has_duplicates(&self.evidence) {
            return Err(value_error("Capability fact forbids duplicate evidence"));
        }
        Ok(())
    }
}

/// Python `len(set(values)) != len(values)` (value equality).
pub(crate) fn has_duplicates<T: std::hash::Hash + Eq>(values: &[T]) -> bool {
    let mut seen = std::collections::HashSet::with_capacity(values.len());
    !values.iter().all(|value| seen.insert(value))
}

/// The duplicate check of each fact table module's `_freeze_*` (`len(set(frozen)) != len(frozen)`),
/// with that module's `ValueError` text; same-key distinct facts stay, in order.
pub fn _freeze_facts(
    facts: &[Arc<CapabilityFact>],
    duplicate_message: &str,
) -> Result<Vec<Arc<CapabilityFact>>, PyError> {
    if has_duplicates(facts) {
        return Err(value_error(duplicate_message));
    }
    Ok(facts.to_vec())
}

/// The facts of one generated table (`crate::generated::capability_tables`), validated as the
/// Python constructors validate them, then frozen as the table module's `_freeze_*` does.
pub(crate) fn facts_from_rows(
    rows: &[FactRow],
    duplicate_message: &str,
) -> Vec<Arc<CapabilityFact>> {
    let build = |row: &FactRow| -> Result<Arc<CapabilityFact>, PyError> {
        let key = CapabilityKey::new(
            row.domain,
            row.subject,
            row.operation,
            row.operands,
            row.context,
            row.dialect,
            row.extension,
        )?;
        let d = &DISPOSITIONS[row.disposition];
        let disposition = CapabilityDisposition::new(d.kind, d.owner, d.reason)?;
        let evidence = row
            .evidence
            .iter()
            .map(|index| {
                let e = &EVIDENCE[*index];
                CapabilityEvidence::new(
                    e.source,
                    e.source_path,
                    e.source_reference,
                    e.reason,
                    e.dialect,
                    e.backend,
                    e.extension,
                )
                .map(Arc::new)
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Arc::new(CapabilityFact::new(
            Arc::new(key),
            row.support,
            Arc::new(disposition),
            evidence,
        )?))
    };
    let facts: Vec<Arc<CapabilityFact>> = rows
        .iter()
        .map(|row| build(row).unwrap_or_else(|error| panic!("generated capability table: {error}")))
        .collect();
    _freeze_facts(&facts, duplicate_message)
        .unwrap_or_else(|error| panic!("generated capability table: {error}"))
}

/// A table built by concatenating other tables (Python `(*a, *b)` / `a + b`).
pub(crate) fn concat_facts(tables: &[&[Arc<CapabilityFact>]]) -> Vec<Arc<CapabilityFact>> {
    tables
        .iter()
        .flat_map(|table| table.iter().cloned())
        .collect()
}
