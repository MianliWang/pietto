//! Mirror of `pietto.semantic.extension_catalog` (`src/pietto/semantic/extension_catalog.py`, 1307 lines; Pietto 191f0eed).
//!
//! Each dataclass has `new(..) -> Result<Self, PyError>` that runs `__post_init__`: its value
//! checks in Python's order with the exact `ValueError` text (`type(x) is C` is the Rust type).
//! `_construct_extension_catalog` re-runs `__post_init__` where Python calls `dataclasses.replace`.
#![allow(
    clippy::too_many_arguments,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)] // Python names kept (RS-6)

use std::collections::BTreeMap;
use std::sync::Arc;

use pietto_observe::semantic::extension_catalog_pure_boundary::{
    EXTENSION_CATALOG_PURE_ABSENT, ExtensionCatalogPureDocument, ExtensionCatalogPureStatus,
    ExtensionCatalogPureValue, encode_extension_catalog_pure_value,
    evaluate_extension_catalog_document, extension_catalog_pure_boolean,
    extension_catalog_pure_enumeration, extension_catalog_pure_integer,
    extension_catalog_pure_record, extension_catalog_pure_text, extension_catalog_pure_tuple,
};
use pyvalue::{PyError, PyStr};
use sha2::{Digest, Sha256};

use crate::semantic::capability_facts::{is_blank, value_error};
use crate::semantic::generic_compatibility::LogicalTypeIdentity;
use crate::semantic::model::TypeKind;

/// Runs a dataclass `__post_init__` on a freshly built value.
fn checked<T>(value: T, post_init: fn(&T) -> Result<(), PyError>) -> Result<T, PyError> {
    post_init(&value)?;
    Ok(value)
}

/// py: `semantic/extension_catalog.py:33`
pub fn _require_text(value: &str, label: &str) -> Result<(), PyError> {
    if is_blank(value) {
        return Err(value_error(format!("{label} requires exact nonblank text")));
    }
    Ok(())
}

/// `_require_text` on an optional field: `None` is not exact text either.
fn _require_present_text(value: Option<&str>, label: &str) -> Result<(), PyError> {
    _require_text(value.unwrap_or(""), label)
}

/// py: `semantic/extension_catalog.py:39`
pub fn _require_source_locator(value: &str) -> Result<(), PyError> {
    _require_text(value, "source locator")?;
    // `PurePosixPath(..).is_absolute()`, `PureWindowsPath(..).is_absolute()` or its root (3.13
    // `ntpath.splitroot`): a leading `/` or `\`, or a second code point `:` followed by one.
    let mut chars = value.chars();
    let (first, second, third) = (chars.next(), chars.next(), chars.next());
    let sep = |c: Option<char>| matches!(c, Some('/' | '\\'));
    if sep(first) || (second == Some(':') && sep(third)) {
        return Err(value_error("source locator forbids a host absolute path"));
    }
    Ok(())
}

/// py: `semantic/extension_catalog.py:52`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionCatalogIdentity {
    pub namespace: String,
    pub name: String,
}
impl ExtensionCatalogIdentity {
    pub fn new(namespace: &str, name: &str) -> Result<Self, PyError> {
        let (namespace, name) = (namespace.to_owned(), name.to_owned());
        checked(Self { namespace, name }, Self::__post_init__)
    }
    /// py: line 56
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_text(&self.namespace, "catalog namespace")?;
        _require_text(&self.name, "catalog name")
    }
}

/// py: `semantic/extension_catalog.py:62`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionCatalogReference {
    pub identity: Arc<ExtensionCatalogIdentity>,
    pub release: String,
}
impl ExtensionCatalogReference {
    pub fn new(identity: Arc<ExtensionCatalogIdentity>, release: &str) -> Result<Self, PyError> {
        let release = release.to_owned();
        checked(Self { identity, release }, Self::__post_init__)
    }
    /// py: line 66
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_text(&self.release, "catalog release")
    }
}

/// py: `semantic/extension_catalog.py:73`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionCatalogTarget {
    pub database_family: String,
    pub database_release: String,
    pub extension_identity: String,
    pub extension_release: String,
}
impl ExtensionCatalogTarget {
    pub fn new(
        database_family: &str,
        database_release: &str,
        extension_identity: &str,
        extension_release: &str,
    ) -> Result<Self, PyError> {
        let target = Self {
            database_family: database_family.to_owned(),
            database_release: database_release.to_owned(),
            extension_identity: extension_identity.to_owned(),
            extension_release: extension_release.to_owned(),
        };
        checked(target, Self::__post_init__)
    }
    /// py: line 79
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_text(&self.database_family, "database family")?;
        _require_text(&self.database_release, "database release")?;
        _require_text(&self.extension_identity, "extension identity")?;
        _require_text(&self.extension_release, "extension release")
    }
}

/// py: `semantic/extension_catalog.py:87`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionCatalogSourceProvenance {
    pub source_authority: String,
    pub source_revision: String,
    pub source_locator: String,
    pub curation: String,
}
impl ExtensionCatalogSourceProvenance {
    pub fn new(
        source_authority: &str,
        source_revision: &str,
        source_locator: &str,
        curation: &str,
    ) -> Result<Self, PyError> {
        let provenance = Self {
            source_authority: source_authority.to_owned(),
            source_revision: source_revision.to_owned(),
            source_locator: source_locator.to_owned(),
            curation: curation.to_owned(),
        };
        checked(provenance, Self::__post_init__)
    }
    /// py: line 93
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_text(&self.source_authority, "source authority")?;
        _require_text(&self.source_revision, "source revision")?;
        _require_source_locator(&self.source_locator)?;
        _require_text(&self.curation, "source curation")
    }
}

/// py: `semantic/extension_catalog.py:101`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionCatalogSourceOccurrence {
    pub owner: Arc<ExtensionCatalogReference>,
    pub position: i64,
    pub provenance: Arc<ExtensionCatalogSourceProvenance>,
}
impl ExtensionCatalogSourceOccurrence {
    pub fn new(
        owner: Arc<ExtensionCatalogReference>,
        position: i64,
        provenance: Arc<ExtensionCatalogSourceProvenance>,
    ) -> Result<Self, PyError> {
        checked(
            Self {
                owner,
                position,
                provenance,
            },
            Self::__post_init__,
        )
    }
    /// py: line 106
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.position < 0 {
            return Err(value_error(
                "catalog source occurrence requires a non-negative position",
            ));
        }
        Ok(())
    }
}

/// py: `semantic/extension_catalog.py:117`
pub fn _freeze_source_occurrences(
    values: &[Arc<ExtensionCatalogSourceOccurrence>],
) -> Result<(), PyError> {
    if values
        .iter()
        .enumerate()
        .any(|(position, occurrence)| occurrence.position != position as i64)
    {
        return Err(value_error(
            "catalog source positions must be dense and source ordered",
        ));
    }
    Ok(())
}

/// py: `semantic/extension_catalog.py:141`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionCatalogMetadata {
    pub schema_version: ExtensionCatalogSchemaVersion,
    pub catalog: Arc<ExtensionCatalogReference>,
    pub target: Arc<ExtensionCatalogTarget>,
    pub source_occurrences: Vec<Arc<ExtensionCatalogSourceOccurrence>>,
}
impl ExtensionCatalogMetadata {
    pub fn new(
        schema_version: ExtensionCatalogSchemaVersion,
        catalog: Arc<ExtensionCatalogReference>,
        target: Arc<ExtensionCatalogTarget>,
        source_occurrences: Vec<Arc<ExtensionCatalogSourceOccurrence>>,
    ) -> Result<Self, PyError> {
        let metadata = Self {
            schema_version,
            catalog,
            target,
            source_occurrences,
        };
        checked(metadata, Self::__post_init__)
    }
    /// py: line 147
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _freeze_source_occurrences(&self.source_occurrences)?;
        if self
            .source_occurrences
            .iter()
            .any(|occurrence| occurrence.owner != self.catalog)
        {
            return Err(value_error("catalog sources require exact owner authority"));
        }
        Ok(())
    }
}

/// py: `semantic/extension_catalog.py:167`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionCatalogTypeReference {
    pub kind: ExtensionCatalogTypeReferenceKind,
    pub logical_type: Option<Arc<LogicalTypeIdentity>>,
    pub physical_name: Option<String>,
    pub extension_identity: Option<String>,
}
impl ExtensionCatalogTypeReference {
    pub fn new(
        kind: ExtensionCatalogTypeReferenceKind,
        logical_type: Option<Arc<LogicalTypeIdentity>>,
        physical_name: Option<&str>,
        extension_identity: Option<&str>,
    ) -> Result<Self, PyError> {
        let reference = Self {
            kind,
            logical_type,
            physical_name: physical_name.map(str::to_owned),
            extension_identity: extension_identity.map(str::to_owned),
        };
        checked(reference, Self::__post_init__)
    }
    /// py: line 173
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.kind == ExtensionCatalogTypeReferenceKind::PiettoLogical {
            if self.logical_type.is_none() {
                return Err(value_error(
                    "Pietto logical reference requires exact authority",
                ));
            }
            if self.physical_name.is_some() || self.extension_identity.is_some() {
                return Err(value_error(
                    "Pietto logical reference forbids physical identity",
                ));
            }
            return Ok(());
        }
        if self.logical_type.is_some() {
            return Err(value_error(
                "PostgreSQL type reference forbids logical authority",
            ));
        }
        _require_present_text(
            self.physical_name.as_deref(),
            "PostgreSQL physical type name",
        )?;
        if self.kind == ExtensionCatalogTypeReferenceKind::PostgresBuiltin {
            if self.extension_identity.is_some() {
                return Err(value_error(
                    "PostgreSQL builtin reference forbids extension owner",
                ));
            }
            return Ok(());
        }
        _require_present_text(self.extension_identity.as_deref(), "extension identity")
    }
}

/// py: `semantic/extension_catalog.py:192`
pub fn _require_postgresql_type_reference(
    value: &ExtensionCatalogTypeReference,
    label: &str,
) -> Result<(), PyError> {
    if value.kind == ExtensionCatalogTypeReferenceKind::PiettoLogical {
        return Err(value_error(format!(
            "{label} requires a PostgreSQL-side type reference"
        )));
    }
    Ok(())
}

/// py: `semantic/extension_catalog.py:203`
pub fn _freeze_postgresql_type_references(
    values: &[Arc<ExtensionCatalogTypeReference>],
    label: &str,
) -> Result<(), PyError> {
    values
        .iter()
        .try_for_each(|reference| _require_postgresql_type_reference(reference, label))
}

/// py: `semantic/extension_catalog.py:219`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PostgreSQLCallableIdentity {
    pub sql_name: String,
    pub input_types: Vec<Arc<ExtensionCatalogTypeReference>>,
}
impl PostgreSQLCallableIdentity {
    pub fn new(
        sql_name: &str,
        input_types: Vec<Arc<ExtensionCatalogTypeReference>>,
    ) -> Result<Self, PyError> {
        let sql_name = sql_name.to_owned();
        checked(
            Self {
                sql_name,
                input_types,
            },
            Self::__post_init__,
        )
    }
    /// py: line 223
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_text(&self.sql_name, "PostgreSQL callable name")?;
        _freeze_postgresql_type_references(&self.input_types, "PostgreSQL callable input types")
    }
}

fn arity_operands(arity: PostgreSQLOperatorArity) -> usize {
    match arity {
        PostgreSQLOperatorArity::Unary => 1,
        PostgreSQLOperatorArity::Binary => 2,
    }
}

/// py: `semantic/extension_catalog.py:241`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PostgreSQLOperatorIdentity {
    pub operator_name: String,
    pub arity: PostgreSQLOperatorArity,
    pub operand_types: Vec<Arc<ExtensionCatalogTypeReference>>,
}
impl PostgreSQLOperatorIdentity {
    pub fn new(
        operator_name: &str,
        arity: PostgreSQLOperatorArity,
        operand_types: Vec<Arc<ExtensionCatalogTypeReference>>,
    ) -> Result<Self, PyError> {
        let operator_name = operator_name.to_owned();
        checked(
            Self {
                operator_name,
                arity,
                operand_types,
            },
            Self::__post_init__,
        )
    }
    /// py: line 246
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_text(&self.operator_name, "PostgreSQL operator name")?;
        _freeze_postgresql_type_references(
            &self.operand_types,
            "PostgreSQL operator operand types",
        )?;
        if self.operand_types.len() != arity_operands(self.arity) {
            return Err(value_error(
                "PostgreSQL operator arity must match its operands",
            ));
        }
        Ok(())
    }
}

/// py: `semantic/extension_catalog.py:261`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PostgreSQLCastIdentity {
    pub source_type: Arc<ExtensionCatalogTypeReference>,
    pub target_type: Arc<ExtensionCatalogTypeReference>,
}
impl PostgreSQLCastIdentity {
    pub fn new(
        source_type: Arc<ExtensionCatalogTypeReference>,
        target_type: Arc<ExtensionCatalogTypeReference>,
    ) -> Result<Self, PyError> {
        checked(
            Self {
                source_type,
                target_type,
            },
            Self::__post_init__,
        )
    }
    /// py: line 265
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_postgresql_type_reference(&self.source_type, "PostgreSQL cast source")?;
        _require_postgresql_type_reference(&self.target_type, "PostgreSQL cast target")
    }
}

/// py: `semantic/extension_catalog.py:310`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionCatalogDeclarationTypeUse {
    pub kind: ExtensionCatalogDeclarationTypeUseKind,
    pub exact_type: Option<Arc<ExtensionCatalogTypeReference>>,
    pub source_spelling: Option<String>,
    pub unmodeled_reasons: Vec<ExtensionCatalogUnmodeledReason>,
}
impl ExtensionCatalogDeclarationTypeUse {
    pub fn new(
        kind: ExtensionCatalogDeclarationTypeUseKind,
        exact_type: Option<Arc<ExtensionCatalogTypeReference>>,
        source_spelling: Option<&str>,
        unmodeled_reasons: Vec<ExtensionCatalogUnmodeledReason>,
    ) -> Result<Self, PyError> {
        let source_spelling = source_spelling.map(str::to_owned);
        let type_use = Self {
            kind,
            exact_type,
            source_spelling,
            unmodeled_reasons,
        };
        checked(type_use, Self::__post_init__)
    }
    /// py: line 316
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.kind == ExtensionCatalogDeclarationTypeUseKind::Exact {
            if self.exact_type.is_none() {
                return Err(value_error(
                    "exact declaration type use requires an exact type",
                ));
            }
            if self.source_spelling.is_some() || !self.unmodeled_reasons.is_empty() {
                return Err(value_error(
                    "exact declaration type use forbids unmodeled data",
                ));
            }
            return Ok(());
        }
        if self.exact_type.is_some() {
            return Err(value_error(
                "unmodeled declaration type use forbids an exact type",
            ));
        }
        _require_present_text(self.source_spelling.as_deref(), "unmodeled source spelling")?;
        if self.unmodeled_reasons.is_empty() {
            return Err(value_error(
                "unmodeled declaration type use requires reasons",
            ));
        }
        Ok(())
    }
}

/// py: `semantic/extension_catalog.py:348`
pub fn _freeze_source_positions(values: &[i64]) -> Result<(), PyError> {
    if values.iter().any(|&position| position < 0) {
        return Err(value_error(
            "entry source positions require non-negative exact integers",
        ));
    }
    if values.is_empty() {
        return Err(value_error(
            "catalog entry requires at least one source position",
        ));
    }
    Ok(())
}

/// py: `semantic/extension_catalog.py:363`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionCatalogEntryEvidence {
    pub matchability: ExtensionCatalogMatchability,
    pub exposure: ExtensionCatalogExposure,
    pub unmodeled_reasons: Vec<ExtensionCatalogUnmodeledReason>,
    pub source_positions: Vec<i64>,
}
impl ExtensionCatalogEntryEvidence {
    pub fn new(
        matchability: ExtensionCatalogMatchability,
        exposure: ExtensionCatalogExposure,
        unmodeled_reasons: Vec<ExtensionCatalogUnmodeledReason>,
        source_positions: Vec<i64>,
    ) -> Result<Self, PyError> {
        let evidence = Self {
            matchability,
            exposure,
            unmodeled_reasons,
            source_positions,
        };
        checked(evidence, Self::__post_init__)
    }
    /// py: line 369
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _freeze_source_positions(&self.source_positions)?;
        let reasons = !self.unmodeled_reasons.is_empty();
        if self.matchability == ExtensionCatalogMatchability::ExactMatchable {
            if reasons {
                return Err(value_error(
                    "exact-matchable entry forbids unmodeled reasons",
                ));
            }
        } else if !reasons {
            return Err(value_error("cataloged-unmodeled entry requires reasons"));
        }
        Ok(())
    }
}

/// py: `semantic/extension_catalog.py:412`
pub fn _physical_reference(
    type_use: &ExtensionCatalogDeclarationTypeUse,
    label: &str,
) -> Result<Option<Arc<ExtensionCatalogTypeReference>>, PyError> {
    if type_use.kind == ExtensionCatalogDeclarationTypeUseKind::Unmodeled {
        return Ok(None);
    }
    let reference = type_use
        .exact_type
        .clone()
        .expect("an exact type use carries its type");
    _require_postgresql_type_reference(&reference, label)?;
    Ok(Some(reference))
}

/// py: `semantic/extension_catalog.py:423`
pub fn _type_use_reasons<'a>(
    type_uses: impl IntoIterator<Item = &'a Arc<ExtensionCatalogDeclarationTypeUse>>,
) -> Vec<ExtensionCatalogUnmodeledReason> {
    type_uses
        .into_iter()
        .flat_map(|type_use| type_use.unmodeled_reasons.iter().copied())
        .collect()
}

/// py: `semantic/extension_catalog.py:437`
pub fn _validate_entry_matchability(
    evidence: &ExtensionCatalogEntryEvidence,
    required_reasons: &[ExtensionCatalogUnmodeledReason],
) -> Result<(), PyError> {
    if required_reasons.is_empty() {
        return Ok(());
    }
    if evidence.matchability != ExtensionCatalogMatchability::CatalogedUnmodeled {
        return Err(value_error(
            "unmodeled declaration cannot be exact-matchable",
        ));
    }
    if required_reasons
        .iter()
        .any(|reason| !evidence.unmodeled_reasons.contains(reason))
    {
        return Err(value_error(
            "entry evidence omits a required unmodeled reason",
        ));
    }
    Ok(())
}

/// The `_physical_reference` of each use, in order; `None` when one is unmodeled.
fn exact_references(
    type_uses: &[Arc<ExtensionCatalogDeclarationTypeUse>],
    label: &str,
) -> Result<Option<Vec<Arc<ExtensionCatalogTypeReference>>>, PyError> {
    let references = type_uses
        .iter()
        .map(|type_use| _physical_reference(type_use, label))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(references.into_iter().collect())
}

/// py: `semantic/extension_catalog.py:457`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PostgreSQLCallableDeclaration {
    pub sql_name: String,
    pub input_types: Vec<Arc<ExtensionCatalogDeclarationTypeUse>>,
    pub identity: Option<Arc<PostgreSQLCallableIdentity>>,
}
impl PostgreSQLCallableDeclaration {
    pub fn new(
        sql_name: &str,
        input_types: Vec<Arc<ExtensionCatalogDeclarationTypeUse>>,
        identity: Option<Arc<PostgreSQLCallableIdentity>>,
    ) -> Result<Self, PyError> {
        let sql_name = sql_name.to_owned();
        checked(
            Self {
                sql_name,
                input_types,
                identity,
            },
            Self::__post_init__,
        )
    }
    /// py: line 462
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_text(&self.sql_name, "PostgreSQL callable declaration name")?;
        let references =
            exact_references(&self.input_types, "PostgreSQL callable declaration input")?;
        match (references, &self.identity) {
            (Some(_), None) => Err(value_error(
                "exact callable declaration requires an identity",
            )),
            (Some(references), Some(identity)) => {
                if **identity != PostgreSQLCallableIdentity::new(&self.sql_name, references)? {
                    return Err(value_error(
                        "callable declaration identity must match its types",
                    ));
                }
                Ok(())
            }
            (None, Some(_)) => Err(value_error(
                "unmodeled callable declaration forbids exact identity",
            )),
            (None, None) => Ok(()),
        }
    }
}

/// py: `semantic/extension_catalog.py:487`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionNativeTypeCatalogEntry {
    pub type_identity: Arc<ExtensionCatalogTypeReference>,
    pub logical_mapping: Option<Arc<ExtensionCatalogTypeReference>>,
    pub evidence: Arc<ExtensionCatalogEntryEvidence>,
}
impl ExtensionNativeTypeCatalogEntry {
    pub fn new(
        type_identity: Arc<ExtensionCatalogTypeReference>,
        logical_mapping: Option<Arc<ExtensionCatalogTypeReference>>,
        evidence: Arc<ExtensionCatalogEntryEvidence>,
    ) -> Result<Self, PyError> {
        checked(
            Self {
                type_identity,
                logical_mapping,
                evidence,
            },
            Self::__post_init__,
        )
    }
    /// py: line 492
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.type_identity.kind != ExtensionCatalogTypeReferenceKind::ExtensionNative {
            return Err(value_error(
                "native type entry requires EXTENSION_NATIVE identity",
            ));
        }
        if let Some(mapping) = &self.logical_mapping
            && mapping.kind != ExtensionCatalogTypeReferenceKind::PiettoLogical
        {
            return Err(value_error(
                "native type mapping requires PIETTO_LOGICAL identity",
            ));
        }
        _validate_entry_matchability(&self.evidence, &[])
    }
}

/// py: `semantic/extension_catalog.py:529`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionScalarFunctionCatalogEntry {
    pub declaration: Arc<PostgreSQLCallableDeclaration>,
    pub result_type: Arc<ExtensionCatalogDeclarationTypeUse>,
    pub null_call_behavior: PostgreSQLNullCallBehavior,
    pub volatility: PostgreSQLVolatility,
    pub parallel_safety: PostgreSQLParallelSafety,
    pub has_default_arguments: bool,
    pub is_variadic: bool,
    pub returns_set: bool,
    pub has_polymorphic_or_pseudo_types: bool,
    pub evidence: Arc<ExtensionCatalogEntryEvidence>,
}
impl ExtensionScalarFunctionCatalogEntry {
    pub fn new(
        declaration: Arc<PostgreSQLCallableDeclaration>,
        result_type: Arc<ExtensionCatalogDeclarationTypeUse>,
        null_call_behavior: PostgreSQLNullCallBehavior,
        volatility: PostgreSQLVolatility,
        parallel_safety: PostgreSQLParallelSafety,
        has_default_arguments: bool,
        is_variadic: bool,
        returns_set: bool,
        has_polymorphic_or_pseudo_types: bool,
        evidence: Arc<ExtensionCatalogEntryEvidence>,
    ) -> Result<Self, PyError> {
        let entry = Self {
            declaration,
            result_type,
            null_call_behavior,
            volatility,
            parallel_safety,
            has_default_arguments,
            is_variadic,
            returns_set,
            has_polymorphic_or_pseudo_types,
            evidence,
        };
        checked(entry, Self::__post_init__)
    }
    /// py: line 541
    pub fn __post_init__(&self) -> Result<(), PyError> {
        use ExtensionCatalogUnmodeledReason as Reason;
        _physical_reference(&self.result_type, "scalar function result")?;
        let mut required = _type_use_reasons(&self.declaration.input_types);
        required.extend(_type_use_reasons([&self.result_type]));
        for (flag, reason) in [
            (self.has_default_arguments, Reason::DefaultArguments),
            (self.is_variadic, Reason::VariadicArguments),
            (self.returns_set, Reason::SetReturning),
            (
                self.has_polymorphic_or_pseudo_types,
                Reason::PolymorphicOrPseudoType,
            ),
        ] {
            if flag {
                required.push(reason);
            }
        }
        _validate_entry_matchability(&self.evidence, &required)
    }
}

/// py: `semantic/extension_catalog.py:592`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionAggregateCatalogEntry {
    pub kind: PostgreSQLAggregateKind,
    pub declaration: Arc<PostgreSQLCallableDeclaration>,
    pub result_type: Arc<ExtensionCatalogDeclarationTypeUse>,
    pub parallel_safety: PostgreSQLParallelSafety,
    pub has_direct_arguments: bool,
    pub is_variadic: bool,
    pub evidence: Arc<ExtensionCatalogEntryEvidence>,
}
impl ExtensionAggregateCatalogEntry {
    pub fn new(
        kind: PostgreSQLAggregateKind,
        declaration: Arc<PostgreSQLCallableDeclaration>,
        result_type: Arc<ExtensionCatalogDeclarationTypeUse>,
        parallel_safety: PostgreSQLParallelSafety,
        has_direct_arguments: bool,
        is_variadic: bool,
        evidence: Arc<ExtensionCatalogEntryEvidence>,
    ) -> Result<Self, PyError> {
        let entry = Self {
            kind,
            declaration,
            result_type,
            parallel_safety,
            has_direct_arguments,
            is_variadic,
            evidence,
        };
        checked(entry, Self::__post_init__)
    }
    /// py: line 601
    pub fn __post_init__(&self) -> Result<(), PyError> {
        use ExtensionCatalogUnmodeledReason as Reason;
        _physical_reference(&self.result_type, "aggregate result")?;
        let mut required = _type_use_reasons(&self.declaration.input_types);
        required.extend(_type_use_reasons([&self.result_type]));
        for (flag, reason) in [
            (
                self.kind != PostgreSQLAggregateKind::Ordinary,
                Reason::OrderedSetOrHypotheticalSetAggregate,
            ),
            (self.has_direct_arguments, Reason::DirectArguments),
            (self.is_variadic, Reason::VariadicArguments),
        ] {
            if flag {
                required.push(reason);
            }
        }
        _validate_entry_matchability(&self.evidence, &required)
    }
}

/// py: `semantic/extension_catalog.py:636`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionOperatorCatalogEntry {
    pub operator_name: String,
    pub arity: PostgreSQLOperatorArity,
    pub operand_types: Vec<Arc<ExtensionCatalogDeclarationTypeUse>>,
    pub identity: Option<Arc<PostgreSQLOperatorIdentity>>,
    pub result_type: Arc<ExtensionCatalogDeclarationTypeUse>,
    pub evidence: Arc<ExtensionCatalogEntryEvidence>,
}
impl ExtensionOperatorCatalogEntry {
    pub fn new(
        operator_name: &str,
        arity: PostgreSQLOperatorArity,
        operand_types: Vec<Arc<ExtensionCatalogDeclarationTypeUse>>,
        identity: Option<Arc<PostgreSQLOperatorIdentity>>,
        result_type: Arc<ExtensionCatalogDeclarationTypeUse>,
        evidence: Arc<ExtensionCatalogEntryEvidence>,
    ) -> Result<Self, PyError> {
        let entry = Self {
            operator_name: operator_name.to_owned(),
            arity,
            operand_types,
            identity,
            result_type,
            evidence,
        };
        checked(entry, Self::__post_init__)
    }
    /// py: line 644
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_text(&self.operator_name, "operator declaration name")?;
        if self.operand_types.len() != arity_operands(self.arity) {
            return Err(value_error(
                "operator declaration arity must match its operands",
            ));
        }
        let references = exact_references(&self.operand_types, "operator declaration operand")?;
        match (references, &self.identity) {
            (Some(_), None) => {
                return Err(value_error(
                    "exact operator declaration requires an identity",
                ));
            }
            (Some(references), Some(identity)) => {
                let expected =
                    PostgreSQLOperatorIdentity::new(&self.operator_name, self.arity, references)?;
                if **identity != expected {
                    return Err(value_error("operator identity must match its declaration"));
                }
            }
            (None, Some(_)) => {
                return Err(value_error(
                    "unmodeled operator declaration forbids exact identity",
                ));
            }
            (None, None) => {}
        }
        _physical_reference(&self.result_type, "operator result")?;
        let mut required = _type_use_reasons(&self.operand_types);
        required.extend(_type_use_reasons([&self.result_type]));
        _validate_entry_matchability(&self.evidence, &required)
    }
}

/// py: `semantic/extension_catalog.py:694`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionCastCatalogEntry {
    pub source_type: Arc<ExtensionCatalogDeclarationTypeUse>,
    pub target_type: Arc<ExtensionCatalogDeclarationTypeUse>,
    pub identity: Option<Arc<PostgreSQLCastIdentity>>,
    pub context: PostgreSQLCastContext,
    pub method: PostgreSQLCastMethod,
    pub evidence: Arc<ExtensionCatalogEntryEvidence>,
}
impl ExtensionCastCatalogEntry {
    pub fn new(
        source_type: Arc<ExtensionCatalogDeclarationTypeUse>,
        target_type: Arc<ExtensionCatalogDeclarationTypeUse>,
        identity: Option<Arc<PostgreSQLCastIdentity>>,
        context: PostgreSQLCastContext,
        method: PostgreSQLCastMethod,
        evidence: Arc<ExtensionCatalogEntryEvidence>,
    ) -> Result<Self, PyError> {
        let entry = Self {
            source_type,
            target_type,
            identity,
            context,
            method,
            evidence,
        };
        checked(entry, Self::__post_init__)
    }
    /// py: line 702
    pub fn __post_init__(&self) -> Result<(), PyError> {
        let source = _physical_reference(&self.source_type, "cast source")?;
        let target = _physical_reference(&self.target_type, "cast target")?;
        match (source.zip(target), &self.identity) {
            (Some(_), None) => {
                return Err(value_error("exact cast declaration requires an identity"));
            }
            (Some((source, target)), Some(identity)) => {
                if **identity != PostgreSQLCastIdentity::new(source, target)? {
                    return Err(value_error("cast identity must match its declaration"));
                }
            }
            (None, Some(_)) => {
                return Err(value_error(
                    "unmodeled cast declaration forbids exact identity",
                ));
            }
            (None, None) => {}
        }
        let mut required = _type_use_reasons([&self.source_type]);
        required.extend(_type_use_reasons([&self.target_type]));
        _validate_entry_matchability(&self.evidence, &required)
    }
}

/// py: `semantic/extension_catalog.py:724`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum _ExtensionCatalogEntry {
    ExtensionNativeTypeCatalogEntry(Arc<ExtensionNativeTypeCatalogEntry>),
    ExtensionScalarFunctionCatalogEntry(Arc<ExtensionScalarFunctionCatalogEntry>),
    ExtensionAggregateCatalogEntry(Arc<ExtensionAggregateCatalogEntry>),
    ExtensionOperatorCatalogEntry(Arc<ExtensionOperatorCatalogEntry>),
    ExtensionCastCatalogEntry(Arc<ExtensionCastCatalogEntry>),
}
impl _ExtensionCatalogEntry {
    /// `entry.evidence`.
    pub fn evidence(&self) -> &Arc<ExtensionCatalogEntryEvidence> {
        match self {
            Self::ExtensionNativeTypeCatalogEntry(entry) => &entry.evidence,
            Self::ExtensionScalarFunctionCatalogEntry(entry) => &entry.evidence,
            Self::ExtensionAggregateCatalogEntry(entry) => &entry.evidence,
            Self::ExtensionOperatorCatalogEntry(entry) => &entry.evidence,
            Self::ExtensionCastCatalogEntry(entry) => &entry.evidence,
        }
    }
    /// The entry's own `__post_init__` (what `dataclasses.replace(entry)` re-runs).
    pub fn __post_init__(&self) -> Result<(), PyError> {
        match self {
            Self::ExtensionNativeTypeCatalogEntry(entry) => entry.__post_init__(),
            Self::ExtensionScalarFunctionCatalogEntry(entry) => entry.__post_init__(),
            Self::ExtensionAggregateCatalogEntry(entry) => entry.__post_init__(),
            Self::ExtensionOperatorCatalogEntry(entry) => entry.__post_init__(),
            Self::ExtensionCastCatalogEntry(entry) => entry.__post_init__(),
        }
    }
}

/// py: `semantic/extension_catalog.py:731`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum _ExtensionCatalogLookupIdentity {
    ExtensionCatalogTypeReference(Arc<ExtensionCatalogTypeReference>),
    PostgreSQLCallableIdentity(Arc<PostgreSQLCallableIdentity>),
    PostgreSQLOperatorIdentity(Arc<PostgreSQLOperatorIdentity>),
    PostgreSQLCastIdentity(Arc<PostgreSQLCastIdentity>),
}

/// py: `semantic/extension_catalog.py:747`
pub fn _validate_lookup_identity(
    family: ExtensionCatalogEntryFamily,
    identity: &_ExtensionCatalogLookupIdentity,
) -> Result<(), PyError> {
    use _ExtensionCatalogLookupIdentity as Identity;
    use ExtensionCatalogEntryFamily as Family;
    let (fits, message) = match family {
        Family::NativeType => (
            matches!(identity, Identity::ExtensionCatalogTypeReference(reference)
                if reference.kind == ExtensionCatalogTypeReferenceKind::ExtensionNative),
            "native-type lookup scope requires exact native identity",
        ),
        Family::ScalarFunction | Family::Aggregate => (
            matches!(identity, Identity::PostgreSQLCallableIdentity(_)),
            "callable lookup scope requires exact callable identity",
        ),
        Family::Operator => (
            matches!(identity, Identity::PostgreSQLOperatorIdentity(_)),
            "operator lookup scope requires exact operator identity",
        ),
        Family::Cast => (
            matches!(identity, Identity::PostgreSQLCastIdentity(_)),
            "cast lookup scope requires exact cast identity",
        ),
    };
    if fits {
        Ok(())
    } else {
        Err(value_error(message))
    }
}

/// py: `semantic/extension_catalog.py:772`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionCatalogLookupScope {
    pub family: ExtensionCatalogEntryFamily,
    pub identity: _ExtensionCatalogLookupIdentity,
}
impl ExtensionCatalogLookupScope {
    pub fn new(
        family: ExtensionCatalogEntryFamily,
        identity: _ExtensionCatalogLookupIdentity,
    ) -> Result<Self, PyError> {
        checked(Self { family, identity }, Self::__post_init__)
    }
    /// py: line 776
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _validate_lookup_identity(self.family, &self.identity)
    }
}

/// py: `semantic/extension_catalog.py:788`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionCatalogCompletenessClaim {
    pub scope: Arc<ExtensionCatalogLookupScope>,
    pub kind: ExtensionCatalogCompletenessClaimKind,
    pub source_positions: Vec<i64>,
}
impl ExtensionCatalogCompletenessClaim {
    pub fn new(
        scope: Arc<ExtensionCatalogLookupScope>,
        kind: ExtensionCatalogCompletenessClaimKind,
        source_positions: Vec<i64>,
    ) -> Result<Self, PyError> {
        checked(
            Self {
                scope,
                kind,
                source_positions,
            },
            Self::__post_init__,
        )
    }
    /// py: line 793
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _freeze_source_positions(&self.source_positions)
    }
}

/// py: `semantic/extension_catalog.py:812` (built only by `_construct_extension_catalog`)
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionCatalogExactEntryGroup {
    pub scope: Arc<ExtensionCatalogLookupScope>,
    pub state: ExtensionCatalogExactEntryGroupState,
    pub entries: Vec<_ExtensionCatalogEntry>,
}

/// py: `semantic/extension_catalog.py:828` (built only by `_construct_extension_catalog`)
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionCatalogCompletenessGroup {
    pub scope: Arc<ExtensionCatalogLookupScope>,
    pub state: ExtensionCatalogCompletenessState,
    pub claims: Vec<Arc<ExtensionCatalogCompletenessClaim>>,
}

/// py: `semantic/extension_catalog.py:852`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionCatalogStructuralFailure {
    pub kind: ExtensionCatalogStructuralFailureKind,
    pub item_position: Option<i64>,
    pub source_position: Option<i64>,
}
impl ExtensionCatalogStructuralFailure {
    pub fn new(
        kind: ExtensionCatalogStructuralFailureKind,
        item_position: Option<i64>,
        source_position: Option<i64>,
    ) -> Result<Self, PyError> {
        checked(
            Self {
                kind,
                item_position,
                source_position,
            },
            Self::__post_init__,
        )
    }
    /// py: line 857
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if [self.item_position, self.source_position]
            .iter()
            .flatten()
            .any(|&value| value < 0)
        {
            return Err(value_error(
                "catalog structural failure positions must be exact",
            ));
        }
        Ok(())
    }
}

/// py: `semantic/extension_catalog.py:866` (built only by `_construct_extension_catalog`)
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ConstructedExtensionCatalog {
    pub metadata: Arc<ExtensionCatalogMetadata>,
    pub entries: Vec<_ExtensionCatalogEntry>,
    pub exact_entry_groups: Vec<Arc<ExtensionCatalogExactEntryGroup>>,
    pub completeness_claims: Vec<Arc<ExtensionCatalogCompletenessClaim>>,
    pub completeness_groups: Vec<Arc<ExtensionCatalogCompletenessGroup>>,
    pub canonical_bytes: Vec<u8>,
    pub content_sha256: String,
}

/// py: `semantic/extension_catalog.py:880` (built only by `_construct_extension_catalog`)
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionCatalogConstructionResult {
    pub catalog: Option<Arc<ConstructedExtensionCatalog>>,
    pub failures: Vec<Arc<ExtensionCatalogStructuralFailure>>,
}
impl ExtensionCatalogConstructionResult {
    /// py: line 888
    pub fn ok(&self) -> bool {
        self.catalog.is_some()
    }
}

/// py: `semantic/extension_catalog.py:892`
pub fn _entry_family(entry: &_ExtensionCatalogEntry) -> ExtensionCatalogEntryFamily {
    match entry {
        _ExtensionCatalogEntry::ExtensionNativeTypeCatalogEntry(_) => {
            ExtensionCatalogEntryFamily::NativeType
        }
        _ExtensionCatalogEntry::ExtensionScalarFunctionCatalogEntry(_) => {
            ExtensionCatalogEntryFamily::ScalarFunction
        }
        _ExtensionCatalogEntry::ExtensionAggregateCatalogEntry(_) => {
            ExtensionCatalogEntryFamily::Aggregate
        }
        _ExtensionCatalogEntry::ExtensionOperatorCatalogEntry(_) => {
            ExtensionCatalogEntryFamily::Operator
        }
        _ExtensionCatalogEntry::ExtensionCastCatalogEntry(_) => ExtensionCatalogEntryFamily::Cast,
    }
}

/// py: `semantic/extension_catalog.py:906`
pub fn _entry_scope(
    entry: &_ExtensionCatalogEntry,
) -> Result<Option<Arc<ExtensionCatalogLookupScope>>, PyError> {
    use _ExtensionCatalogEntry as Entry;
    use _ExtensionCatalogLookupIdentity as Identity;
    if entry.evidence().matchability != ExtensionCatalogMatchability::ExactMatchable {
        return Ok(None);
    }
    let identity = match entry {
        Entry::ExtensionNativeTypeCatalogEntry(entry) => Some(
            Identity::ExtensionCatalogTypeReference(entry.type_identity.clone()),
        ),
        Entry::ExtensionScalarFunctionCatalogEntry(entry) => entry
            .declaration
            .identity
            .clone()
            .map(Identity::PostgreSQLCallableIdentity),
        Entry::ExtensionAggregateCatalogEntry(entry) => entry
            .declaration
            .identity
            .clone()
            .map(Identity::PostgreSQLCallableIdentity),
        Entry::ExtensionOperatorCatalogEntry(entry) => entry
            .identity
            .clone()
            .map(Identity::PostgreSQLOperatorIdentity),
        Entry::ExtensionCastCatalogEntry(entry) => {
            entry.identity.clone().map(Identity::PostgreSQLCastIdentity)
        }
    };
    let Some(identity) = identity else {
        return Err(value_error(
            "exact-matchable entry requires an exact lookup identity",
        ));
    };
    Ok(Some(Arc::new(ExtensionCatalogLookupScope::new(
        _entry_family(entry),
        identity,
    )?)))
}

/// py: `semantic/extension_catalog.py:928`, as its pure projection (a tuple compares as Python's).
pub fn _entry_semantic_payload(entry: &_ExtensionCatalogEntry) -> ExtensionCatalogPureValue {
    use _ExtensionCatalogEntry as Entry;
    let evidence = entry.evidence();
    let mut payload = match entry {
        Entry::ExtensionNativeTypeCatalogEntry(entry) => {
            vec![entry.type_identity.pure(), entry.logical_mapping.pure()]
        }
        Entry::ExtensionScalarFunctionCatalogEntry(entry) => vec![
            entry.declaration.pure(),
            entry.result_type.pure(),
            entry.null_call_behavior.pure(),
            entry.volatility.pure(),
            entry.parallel_safety.pure(),
            entry.has_default_arguments.pure(),
            entry.is_variadic.pure(),
            entry.returns_set.pure(),
            entry.has_polymorphic_or_pseudo_types.pure(),
        ],
        Entry::ExtensionAggregateCatalogEntry(entry) => vec![
            entry.kind.pure(),
            entry.declaration.pure(),
            entry.result_type.pure(),
            entry.parallel_safety.pure(),
            entry.has_direct_arguments.pure(),
            entry.is_variadic.pure(),
        ],
        Entry::ExtensionOperatorCatalogEntry(entry) => vec![
            entry.operator_name.pure(),
            entry.arity.pure(),
            entry.operand_types.pure(),
            entry.identity.pure(),
            entry.result_type.pure(),
        ],
        Entry::ExtensionCastCatalogEntry(entry) => vec![
            entry.source_type.pure(),
            entry.target_type.pure(),
            entry.identity.pure(),
            entry.context.pure(),
            entry.method.pure(),
        ],
    };
    payload.extend([
        evidence.matchability.pure(),
        evidence.exposure.pure(),
        evidence.unmodeled_reasons.pure(),
    ]);
    extension_catalog_pure_tuple(payload)
}

/// py: `semantic/extension_catalog.py:981` (`_catalog_pure_value`): the canonical pure value of a
/// catalog value; records and enumerations carry their class `__qualname__`.
pub trait CatalogPure {
    fn pure(&self) -> ExtensionCatalogPureValue;
}
impl CatalogPure for str {
    fn pure(&self) -> ExtensionCatalogPureValue {
        extension_catalog_pure_text(PyStr::from(self))
    }
}
impl CatalogPure for String {
    fn pure(&self) -> ExtensionCatalogPureValue {
        self.as_str().pure()
    }
}
impl CatalogPure for bool {
    fn pure(&self) -> ExtensionCatalogPureValue {
        extension_catalog_pure_boolean(*self)
    }
}
impl CatalogPure for i64 {
    fn pure(&self) -> ExtensionCatalogPureValue {
        extension_catalog_pure_integer(i128::from(*self))
    }
}
impl<T: CatalogPure + ?Sized> CatalogPure for Arc<T> {
    fn pure(&self) -> ExtensionCatalogPureValue {
        (**self).pure()
    }
}
impl<T: CatalogPure> CatalogPure for Option<T> {
    fn pure(&self) -> ExtensionCatalogPureValue {
        self.as_ref()
            .map_or(EXTENSION_CATALOG_PURE_ABSENT, CatalogPure::pure)
    }
}
impl<T: CatalogPure> CatalogPure for [T] {
    fn pure(&self) -> ExtensionCatalogPureValue {
        extension_catalog_pure_tuple(self.iter().map(CatalogPure::pure).collect())
    }
}
impl<T: CatalogPure> CatalogPure for Vec<T> {
    fn pure(&self) -> ExtensionCatalogPureValue {
        self.as_slice().pure()
    }
}

macro_rules! pure_enums {
    ($($name:ident),* $(,)?) => {$(
        impl CatalogPure for $name {
            fn pure(&self) -> ExtensionCatalogPureValue {
                extension_catalog_pure_enumeration(
                    PyStr::from(stringify!($name)),
                    PyStr::from(self.value()),
                )
            }
        }
    )*};
}
pure_enums!(
    TypeKind,
    ExtensionCatalogSchemaVersion,
    ExtensionCatalogTypeReferenceKind,
    PostgreSQLOperatorArity,
    ExtensionCatalogDeclarationTypeUseKind,
    ExtensionCatalogUnmodeledReason,
    ExtensionCatalogMatchability,
    ExtensionCatalogExposure,
    PostgreSQLNullCallBehavior,
    PostgreSQLVolatility,
    PostgreSQLParallelSafety,
    PostgreSQLAggregateKind,
    PostgreSQLCastContext,
    PostgreSQLCastMethod,
    ExtensionCatalogEntryFamily,
    ExtensionCatalogCompletenessClaimKind,
    ExtensionCatalogExactEntryGroupState,
    ExtensionCatalogCompletenessState,
    ExtensionCatalogStructuralFailureKind,
);

macro_rules! pure_records {
    ($($name:ident { $($field:ident),* $(,)? })*) => {$(
        impl CatalogPure for $name {
            fn pure(&self) -> ExtensionCatalogPureValue {
                extension_catalog_pure_record(
                    PyStr::from(stringify!($name)),
                    vec![$((PyStr::from(stringify!($field)), self.$field.pure())),*],
                )
            }
        }
    )*};
}
pure_records! {
    LogicalTypeIdentity { name, kind }
    ExtensionCatalogIdentity { namespace, name }
    ExtensionCatalogReference { identity, release }
    ExtensionCatalogTarget { database_family, database_release, extension_identity, extension_release }
    ExtensionCatalogSourceProvenance { source_authority, source_revision, source_locator, curation }
    ExtensionCatalogSourceOccurrence { owner, position, provenance }
    ExtensionCatalogMetadata { schema_version, catalog, target, source_occurrences }
    ExtensionCatalogTypeReference { kind, logical_type, physical_name, extension_identity }
    PostgreSQLCallableIdentity { sql_name, input_types }
    PostgreSQLOperatorIdentity { operator_name, arity, operand_types }
    PostgreSQLCastIdentity { source_type, target_type }
    ExtensionCatalogDeclarationTypeUse { kind, exact_type, source_spelling, unmodeled_reasons }
    ExtensionCatalogEntryEvidence { matchability, exposure, unmodeled_reasons, source_positions }
    PostgreSQLCallableDeclaration { sql_name, input_types, identity }
    ExtensionNativeTypeCatalogEntry { type_identity, logical_mapping, evidence }
    ExtensionScalarFunctionCatalogEntry {
        declaration, result_type, null_call_behavior, volatility, parallel_safety,
        has_default_arguments, is_variadic, returns_set, has_polymorphic_or_pseudo_types, evidence
    }
    ExtensionAggregateCatalogEntry {
        kind, declaration, result_type, parallel_safety, has_direct_arguments, is_variadic, evidence
    }
    ExtensionOperatorCatalogEntry { operator_name, arity, operand_types, identity, result_type, evidence }
    ExtensionCastCatalogEntry { source_type, target_type, identity, context, method, evidence }
    ExtensionCatalogLookupScope { family, identity }
    ExtensionCatalogCompletenessClaim { scope, kind, source_positions }
    ExtensionCatalogExactEntryGroup { scope, state, entries }
    ExtensionCatalogCompletenessGroup { scope, state, claims }
    ExtensionCatalogStructuralFailure { kind, item_position, source_position }
}

impl CatalogPure for _ExtensionCatalogEntry {
    fn pure(&self) -> ExtensionCatalogPureValue {
        match self {
            Self::ExtensionNativeTypeCatalogEntry(entry) => entry.pure(),
            Self::ExtensionScalarFunctionCatalogEntry(entry) => entry.pure(),
            Self::ExtensionAggregateCatalogEntry(entry) => entry.pure(),
            Self::ExtensionOperatorCatalogEntry(entry) => entry.pure(),
            Self::ExtensionCastCatalogEntry(entry) => entry.pure(),
        }
    }
}
impl CatalogPure for _ExtensionCatalogLookupIdentity {
    fn pure(&self) -> ExtensionCatalogPureValue {
        match self {
            Self::ExtensionCatalogTypeReference(identity) => identity.pure(),
            Self::PostgreSQLCallableIdentity(identity) => identity.pure(),
            Self::PostgreSQLOperatorIdentity(identity) => identity.pure(),
            Self::PostgreSQLCastIdentity(identity) => identity.pure(),
        }
    }
}

/// py: `semantic/extension_catalog.py:981`
pub fn _catalog_pure_value<T: CatalogPure + ?Sized>(value: &T) -> ExtensionCatalogPureValue {
    value.pure()
}

/// py: `semantic/extension_catalog.py:1011`
pub fn _encode_catalog_value<T: CatalogPure + ?Sized>(value: &T) -> Vec<u8> {
    // Rust text is valid UTF-8, so the strict encoding Python may fail on cannot fail here.
    encode_extension_catalog_pure_value(&value.pure()).expect("catalog text encodes as UTF-8")
}

/// py: `semantic/extension_catalog.py:1015`
pub fn _extension_catalog_pure_document(
    metadata: &ExtensionCatalogMetadata,
    entries: &[_ExtensionCatalogEntry],
    exact_entry_groups: &[Arc<ExtensionCatalogExactEntryGroup>],
    completeness_claims: &[Arc<ExtensionCatalogCompletenessClaim>],
    completeness_groups: &[Arc<ExtensionCatalogCompletenessGroup>],
) -> ExtensionCatalogPureDocument {
    let root = extension_catalog_pure_tuple(vec![
        "extension_catalog".pure(),
        metadata.pure(),
        entries.pure(),
        exact_entry_groups.pure(),
        completeness_claims.pure(),
        completeness_groups.pure(),
    ]);
    ExtensionCatalogPureDocument { root: Some(root) }
}

/// py: `semantic/extension_catalog.py:1036`
pub fn _entry_sort_key(entry: &_ExtensionCatalogEntry) -> Vec<u8> {
    let key = extension_catalog_pure_tuple(vec![_entry_family(entry).pure(), entry.pure()]);
    encode_extension_catalog_pure_value(&key).expect("catalog text encodes as UTF-8")
}

/// `sorted(values, key=key)`: stable, by the key bytes.
fn sorted_by_bytes<T: Clone>(values: &[T], key: impl Fn(&T) -> Vec<u8>) -> Vec<T> {
    let mut keyed: Vec<(Vec<u8>, &T)> = values.iter().map(|value| (key(value), value)).collect();
    keyed.sort_by(|left, right| left.0.cmp(&right.0));
    keyed.into_iter().map(|(_, value)| value.clone()).collect()
}

/// py: `semantic/extension_catalog.py:1061`
pub fn _new_exact_entry_group(
    scope: &Arc<ExtensionCatalogLookupScope>,
    entries: &[_ExtensionCatalogEntry],
) -> Arc<ExtensionCatalogExactEntryGroup> {
    let payloads: Vec<_> = entries.iter().map(_entry_semantic_payload).collect();
    let state = if entries.len() == 1 {
        ExtensionCatalogExactEntryGroupState::Unique
    } else if payloads[1..].iter().all(|payload| *payload == payloads[0]) {
        ExtensionCatalogExactEntryGroupState::ConsistentDuplicate
    } else {
        ExtensionCatalogExactEntryGroupState::EvidenceConflict
    };
    Arc::new(ExtensionCatalogExactEntryGroup {
        scope: scope.clone(),
        state,
        entries: entries.to_vec(),
    })
}

/// py: `semantic/extension_catalog.py:1079`
pub fn _new_completeness_group(
    scope: &Arc<ExtensionCatalogLookupScope>,
    claims: &[Arc<ExtensionCatalogCompletenessClaim>],
) -> Arc<ExtensionCatalogCompletenessGroup> {
    use ExtensionCatalogCompletenessClaimKind as Kind;
    let all = |kind: Kind| claims.iter().all(|claim| claim.kind == kind);
    let state = if all(Kind::Complete) {
        ExtensionCatalogCompletenessState::Complete
    } else if all(Kind::Incomplete) {
        ExtensionCatalogCompletenessState::Incomplete
    } else {
        ExtensionCatalogCompletenessState::Conflict
    };
    Arc::new(ExtensionCatalogCompletenessGroup {
        scope: scope.clone(),
        state,
        claims: claims.to_vec(),
    })
}

/// py: `semantic/extension_catalog.py:1097`. The Rust types already hold what Python's
/// `INVALID_METADATA` and `INVALID_*_COLLECTION` failures reject, so those cannot arise here.
///
/// # Errors
/// What Python raises out of the construction: a `ValueError` from a structural failure's own
/// constructor (a negative occurrence position set past `__post_init__`).
///
/// # Panics
/// On the `AssertionError` Python raises when the constructed catalog fails its pure schema.
pub fn _construct_extension_catalog(
    metadata: &Arc<ExtensionCatalogMetadata>,
    entries: &[_ExtensionCatalogEntry],
    completeness_claims: &[Arc<ExtensionCatalogCompletenessClaim>],
) -> Result<ExtensionCatalogConstructionResult, PyError> {
    use ExtensionCatalogStructuralFailureKind as Kind;
    let mut failures = Vec::new();
    let mut fail = |kind, item: usize, source: Option<i64>| -> Result<(), PyError> {
        let failure = ExtensionCatalogStructuralFailure::new(kind, Some(item as i64), source)?;
        failures.push(Arc::new(failure));
        Ok(())
    };
    for (position, occurrence) in metadata.source_occurrences.iter().enumerate() {
        if occurrence.position != position as i64 {
            fail(
                Kind::SourcePositionSequenceMismatch,
                position,
                Some(occurrence.position),
            )?;
        }
        if occurrence.owner != metadata.catalog {
            fail(Kind::SourceOwnerMismatch, position, None)?;
        }
    }
    let sources = metadata.source_occurrences.len() as i64;
    let mut valid_entries = Vec::new();
    for (item, entry) in entries.iter().enumerate() {
        if entry
            .__post_init__()
            .and_then(|()| entry.evidence().__post_init__())
            .is_err()
        {
            fail(Kind::InvalidEntry, item, None)?;
            continue;
        }
        valid_entries.push(entry.clone());
        for &source in &entry.evidence().source_positions {
            if source >= sources {
                fail(Kind::EntrySourcePositionOutOfRange, item, Some(source))?;
            }
        }
    }
    let mut valid_claims = Vec::new();
    for (item, claim) in completeness_claims.iter().enumerate() {
        if claim
            .__post_init__()
            .and_then(|()| claim.scope.__post_init__())
            .is_err()
        {
            fail(Kind::InvalidCompletenessDeclaration, item, None)?;
            continue;
        }
        valid_claims.push(claim.clone());
        for &source in &claim.source_positions {
            if source >= sources {
                fail(
                    Kind::CompletenessSourcePositionOutOfRange,
                    item,
                    Some(source),
                )?;
            }
        }
    }
    if !failures.is_empty() {
        return Ok(ExtensionCatalogConstructionResult {
            catalog: None,
            failures,
        });
    }

    // Python groups by value in a dict and orders the groups by the encoded scope; equal scopes
    // encode equally, so one ordered map keyed by those bytes does both.
    let canonical_entries = sorted_by_bytes(&valid_entries, _entry_sort_key);
    let mut entries_by_scope = BTreeMap::new();
    for entry in &canonical_entries {
        if let Some(scope) = _entry_scope(entry)? {
            entries_by_scope
                .entry(_encode_catalog_value(&scope))
                .or_insert_with(|| (scope, Vec::new()))
                .1
                .push(entry.clone());
        }
    }
    let exact_entry_groups: Vec<_> = entries_by_scope
        .into_values()
        .map(|(scope, group)| _new_exact_entry_group(&scope, &group))
        .collect();

    let canonical_claims = sorted_by_bytes(&valid_claims, _encode_catalog_value);
    let mut claims_by_scope = BTreeMap::new();
    for claim in &canonical_claims {
        claims_by_scope
            .entry(_encode_catalog_value(&claim.scope))
            .or_insert_with(|| (claim.scope.clone(), Vec::new()))
            .1
            .push(claim.clone());
    }
    let completeness_groups: Vec<_> = claims_by_scope
        .into_values()
        .map(|(scope, group)| _new_completeness_group(&scope, &group))
        .collect();

    let outcome = evaluate_extension_catalog_document(&_extension_catalog_pure_document(
        metadata,
        &canonical_entries,
        &exact_entry_groups,
        &canonical_claims,
        &completeness_groups,
    ))?;
    assert!(
        outcome.status == ExtensionCatalogPureStatus::Ok,
        "Constructed catalog must satisfy its pure schema: {} at item {} field {}",
        outcome.status.value(),
        py_optional(outcome.item_position),
        py_optional(outcome.field_position),
    );
    let canonical_bytes = outcome
        .canonical_bytes
        .expect("an OK outcome carries its bytes");
    let content_sha256 = Sha256::digest(&canonical_bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let catalog = ConstructedExtensionCatalog {
        metadata: metadata.clone(),
        entries: canonical_entries,
        exact_entry_groups,
        completeness_claims: canonical_claims,
        completeness_groups,
        canonical_bytes,
        content_sha256,
    };
    Ok(ExtensionCatalogConstructionResult {
        catalog: Some(Arc::new(catalog)),
        failures,
    })
}

/// `str()` of an `int | None` in an f-string.
fn py_optional(value: Option<usize>) -> String {
    value.map_or_else(|| "None".to_owned(), |value| value.to_string())
}

/// py: `semantic/extension_catalog.py:29`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ExtensionCatalogSchemaVersion {
    /// `EXTENSION_CATALOG_V1`
    ExtensionCatalogV1,
}
impl ExtensionCatalogSchemaVersion {
    pub const ALL: &'static [Self] = &[Self::ExtensionCatalogV1];
    pub fn value(self) -> &'static str {
        match self {
            Self::ExtensionCatalogV1 => "pietto.extension-catalog.v1",
        }
    }
}
impl PartialOrd for ExtensionCatalogSchemaVersion {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ExtensionCatalogSchemaVersion {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/extension_catalog.py:160`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ExtensionCatalogTypeReferenceKind {
    /// `PIETTO_LOGICAL`
    PiettoLogical,
    /// `POSTGRES_BUILTIN`
    PostgresBuiltin,
    /// `EXTENSION_NATIVE`
    ExtensionNative,
}
impl ExtensionCatalogTypeReferenceKind {
    pub const ALL: &'static [Self] = &[
        Self::PiettoLogical,
        Self::PostgresBuiltin,
        Self::ExtensionNative,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::PiettoLogical => "pietto_logical",
            Self::PostgresBuiltin => "postgres_builtin",
            Self::ExtensionNative => "extension_native",
        }
    }
}
impl PartialOrd for ExtensionCatalogTypeReferenceKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ExtensionCatalogTypeReferenceKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/extension_catalog.py:235`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PostgreSQLOperatorArity {
    /// `UNARY`
    Unary,
    /// `BINARY`
    Binary,
}
impl PostgreSQLOperatorArity {
    pub const ALL: &'static [Self] = &[Self::Unary, Self::Binary];
    pub fn value(self) -> &'static str {
        match self {
            Self::Unary => "unary",
            Self::Binary => "binary",
        }
    }
}
impl PartialOrd for PostgreSQLOperatorArity {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for PostgreSQLOperatorArity {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/extension_catalog.py:276`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ExtensionCatalogDeclarationTypeUseKind {
    /// `EXACT`
    Exact,
    /// `UNMODELED`
    Unmodeled,
}
impl ExtensionCatalogDeclarationTypeUseKind {
    pub const ALL: &'static [Self] = &[Self::Exact, Self::Unmodeled];
    pub fn value(self) -> &'static str {
        match self {
            Self::Exact => "exact",
            Self::Unmodeled => "unmodeled",
        }
    }
}
impl PartialOrd for ExtensionCatalogDeclarationTypeUseKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ExtensionCatalogDeclarationTypeUseKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/extension_catalog.py:281`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ExtensionCatalogUnmodeledReason {
    /// `UNSUPPORTED_TYPE_FORM`
    UnsupportedTypeForm,
    /// `DEFAULT_ARGUMENTS`
    DefaultArguments,
    /// `VARIADIC_ARGUMENTS`
    VariadicArguments,
    /// `POLYMORPHIC_OR_PSEUDO_TYPE`
    PolymorphicOrPseudoType,
    /// `SET_RETURNING`
    SetReturning,
    /// `TABLE_OR_COMPOSITE_RETURN`
    TableOrCompositeReturn,
    /// `ORDERED_SET_OR_HYPOTHETICAL_SET_AGGREGATE`
    OrderedSetOrHypotheticalSetAggregate,
    /// `DIRECT_ARGUMENTS`
    DirectArguments,
}
impl ExtensionCatalogUnmodeledReason {
    pub const ALL: &'static [Self] = &[
        Self::UnsupportedTypeForm,
        Self::DefaultArguments,
        Self::VariadicArguments,
        Self::PolymorphicOrPseudoType,
        Self::SetReturning,
        Self::TableOrCompositeReturn,
        Self::OrderedSetOrHypotheticalSetAggregate,
        Self::DirectArguments,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::UnsupportedTypeForm => "unsupported_type_form",
            Self::DefaultArguments => "default_arguments",
            Self::VariadicArguments => "variadic_arguments",
            Self::PolymorphicOrPseudoType => "polymorphic_or_pseudo_type",
            Self::SetReturning => "set_returning",
            Self::TableOrCompositeReturn => "table_or_composite_return",
            Self::OrderedSetOrHypotheticalSetAggregate => {
                "ordered_set_or_hypothetical_set_aggregate"
            }
            Self::DirectArguments => "direct_arguments",
        }
    }
}
impl PartialOrd for ExtensionCatalogUnmodeledReason {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ExtensionCatalogUnmodeledReason {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/extension_catalog.py:337`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ExtensionCatalogMatchability {
    /// `EXACT_MATCHABLE`
    ExactMatchable,
    /// `CATALOGED_UNMODELED`
    CatalogedUnmodeled,
}
impl ExtensionCatalogMatchability {
    pub const ALL: &'static [Self] = &[Self::ExactMatchable, Self::CatalogedUnmodeled];
    pub fn value(self) -> &'static str {
        match self {
            Self::ExactMatchable => "exact_matchable",
            Self::CatalogedUnmodeled => "cataloged_unmodeled",
        }
    }
}
impl PartialOrd for ExtensionCatalogMatchability {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ExtensionCatalogMatchability {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/extension_catalog.py:342`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ExtensionCatalogExposure {
    /// `DIRECT_SQL_SURFACE`
    DirectSqlSurface,
    /// `IMPLEMENTATION_SUPPORT`
    ImplementationSupport,
    /// `UNCLASSIFIED`
    Unclassified,
}
impl ExtensionCatalogExposure {
    pub const ALL: &'static [Self] = &[
        Self::DirectSqlSurface,
        Self::ImplementationSupport,
        Self::Unclassified,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::DirectSqlSurface => "direct_sql_surface",
            Self::ImplementationSupport => "implementation_support",
            Self::Unclassified => "unclassified",
        }
    }
}
impl PartialOrd for ExtensionCatalogExposure {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ExtensionCatalogExposure {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/extension_catalog.py:508`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PostgreSQLNullCallBehavior {
    /// `UNKNOWN`
    Unknown,
    /// `CALLED_ON_NULL_INPUT`
    CalledOnNullInput,
    /// `STRICT`
    Strict,
}
impl PostgreSQLNullCallBehavior {
    pub const ALL: &'static [Self] = &[Self::Unknown, Self::CalledOnNullInput, Self::Strict];
    pub fn value(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::CalledOnNullInput => "called_on_null_input",
            Self::Strict => "strict",
        }
    }
}
impl PartialOrd for PostgreSQLNullCallBehavior {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for PostgreSQLNullCallBehavior {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/extension_catalog.py:514`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PostgreSQLVolatility {
    /// `UNKNOWN`
    Unknown,
    /// `IMMUTABLE`
    Immutable,
    /// `STABLE`
    Stable,
    /// `VOLATILE`
    Volatile,
}
impl PostgreSQLVolatility {
    pub const ALL: &'static [Self] =
        &[Self::Unknown, Self::Immutable, Self::Stable, Self::Volatile];
    pub fn value(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::Immutable => "immutable",
            Self::Stable => "stable",
            Self::Volatile => "volatile",
        }
    }
}
impl PartialOrd for PostgreSQLVolatility {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for PostgreSQLVolatility {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/extension_catalog.py:521`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PostgreSQLParallelSafety {
    /// `UNKNOWN`
    Unknown,
    /// `UNSAFE`
    Unsafe,
    /// `RESTRICTED`
    Restricted,
    /// `SAFE`
    Safe,
}
impl PostgreSQLParallelSafety {
    pub const ALL: &'static [Self] = &[Self::Unknown, Self::Unsafe, Self::Restricted, Self::Safe];
    pub fn value(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::Unsafe => "unsafe",
            Self::Restricted => "restricted",
            Self::Safe => "safe",
        }
    }
}
impl PartialOrd for PostgreSQLParallelSafety {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for PostgreSQLParallelSafety {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/extension_catalog.py:585`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PostgreSQLAggregateKind {
    /// `ORDINARY`
    Ordinary,
    /// `ORDERED_SET`
    OrderedSet,
    /// `HYPOTHETICAL_SET`
    HypotheticalSet,
}
impl PostgreSQLAggregateKind {
    pub const ALL: &'static [Self] = &[Self::Ordinary, Self::OrderedSet, Self::HypotheticalSet];
    pub fn value(self) -> &'static str {
        match self {
            Self::Ordinary => "ordinary",
            Self::OrderedSet => "ordered_set",
            Self::HypotheticalSet => "hypothetical_set",
        }
    }
}
impl PartialOrd for PostgreSQLAggregateKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for PostgreSQLAggregateKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/extension_catalog.py:679`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PostgreSQLCastContext {
    /// `UNKNOWN`
    Unknown,
    /// `EXPLICIT_ONLY`
    ExplicitOnly,
    /// `ASSIGNMENT`
    Assignment,
    /// `IMPLICIT`
    Implicit,
}
impl PostgreSQLCastContext {
    pub const ALL: &'static [Self] = &[
        Self::Unknown,
        Self::ExplicitOnly,
        Self::Assignment,
        Self::Implicit,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::ExplicitOnly => "explicit_only",
            Self::Assignment => "assignment",
            Self::Implicit => "implicit",
        }
    }
}
impl PartialOrd for PostgreSQLCastContext {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for PostgreSQLCastContext {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/extension_catalog.py:686`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PostgreSQLCastMethod {
    /// `UNKNOWN`
    Unknown,
    /// `FUNCTION`
    Function,
    /// `BINARY`
    Binary,
    /// `INOUT`
    Inout,
}
impl PostgreSQLCastMethod {
    pub const ALL: &'static [Self] = &[Self::Unknown, Self::Function, Self::Binary, Self::Inout];
    pub fn value(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::Function => "function",
            Self::Binary => "binary",
            Self::Inout => "inout",
        }
    }
}
impl PartialOrd for PostgreSQLCastMethod {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for PostgreSQLCastMethod {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/extension_catalog.py:739`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ExtensionCatalogEntryFamily {
    /// `NATIVE_TYPE`
    NativeType,
    /// `SCALAR_FUNCTION`
    ScalarFunction,
    /// `AGGREGATE`
    Aggregate,
    /// `OPERATOR`
    Operator,
    /// `CAST`
    Cast,
}
impl ExtensionCatalogEntryFamily {
    pub const ALL: &'static [Self] = &[
        Self::NativeType,
        Self::ScalarFunction,
        Self::Aggregate,
        Self::Operator,
        Self::Cast,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::NativeType => "native_type",
            Self::ScalarFunction => "scalar_function",
            Self::Aggregate => "aggregate",
            Self::Operator => "operator",
            Self::Cast => "cast",
        }
    }
}
impl PartialOrd for ExtensionCatalogEntryFamily {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ExtensionCatalogEntryFamily {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/extension_catalog.py:782`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ExtensionCatalogCompletenessClaimKind {
    /// `COMPLETE`
    Complete,
    /// `INCOMPLETE`
    Incomplete,
}
impl ExtensionCatalogCompletenessClaimKind {
    pub const ALL: &'static [Self] = &[Self::Complete, Self::Incomplete];
    pub fn value(self) -> &'static str {
        match self {
            Self::Complete => "complete",
            Self::Incomplete => "incomplete",
        }
    }
}
impl PartialOrd for ExtensionCatalogCompletenessClaimKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ExtensionCatalogCompletenessClaimKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/extension_catalog.py:805`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ExtensionCatalogExactEntryGroupState {
    /// `UNIQUE`
    Unique,
    /// `CONSISTENT_DUPLICATE`
    ConsistentDuplicate,
    /// `EVIDENCE_CONFLICT`
    EvidenceConflict,
}
impl ExtensionCatalogExactEntryGroupState {
    pub const ALL: &'static [Self] = &[
        Self::Unique,
        Self::ConsistentDuplicate,
        Self::EvidenceConflict,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::Unique => "unique",
            Self::ConsistentDuplicate => "consistent_duplicate",
            Self::EvidenceConflict => "evidence_conflict",
        }
    }
}
impl PartialOrd for ExtensionCatalogExactEntryGroupState {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ExtensionCatalogExactEntryGroupState {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/extension_catalog.py:821`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ExtensionCatalogCompletenessState {
    /// `COMPLETE`
    Complete,
    /// `INCOMPLETE`
    Incomplete,
    /// `CONFLICT`
    Conflict,
}
impl ExtensionCatalogCompletenessState {
    pub const ALL: &'static [Self] = &[Self::Complete, Self::Incomplete, Self::Conflict];
    pub fn value(self) -> &'static str {
        match self {
            Self::Complete => "complete",
            Self::Incomplete => "incomplete",
            Self::Conflict => "conflict",
        }
    }
}
impl PartialOrd for ExtensionCatalogCompletenessState {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ExtensionCatalogCompletenessState {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/extension_catalog.py:837`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ExtensionCatalogStructuralFailureKind {
    /// `INVALID_METADATA`
    InvalidMetadata,
    /// `INVALID_ENTRY_COLLECTION`
    InvalidEntryCollection,
    /// `INVALID_ENTRY`
    InvalidEntry,
    /// `INVALID_COMPLETENESS_COLLECTION`
    InvalidCompletenessCollection,
    /// `INVALID_COMPLETENESS_DECLARATION`
    InvalidCompletenessDeclaration,
    /// `SOURCE_POSITION_SEQUENCE_MISMATCH`
    SourcePositionSequenceMismatch,
    /// `SOURCE_OWNER_MISMATCH`
    SourceOwnerMismatch,
    /// `ENTRY_SOURCE_POSITION_OUT_OF_RANGE`
    EntrySourcePositionOutOfRange,
    /// `COMPLETENESS_SOURCE_POSITION_OUT_OF_RANGE`
    CompletenessSourcePositionOutOfRange,
}
impl ExtensionCatalogStructuralFailureKind {
    pub const ALL: &'static [Self] = &[
        Self::InvalidMetadata,
        Self::InvalidEntryCollection,
        Self::InvalidEntry,
        Self::InvalidCompletenessCollection,
        Self::InvalidCompletenessDeclaration,
        Self::SourcePositionSequenceMismatch,
        Self::SourceOwnerMismatch,
        Self::EntrySourcePositionOutOfRange,
        Self::CompletenessSourcePositionOutOfRange,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::InvalidMetadata => "invalid_metadata",
            Self::InvalidEntryCollection => "invalid_entry_collection",
            Self::InvalidEntry => "invalid_entry",
            Self::InvalidCompletenessCollection => "invalid_completeness_collection",
            Self::InvalidCompletenessDeclaration => "invalid_completeness_declaration",
            Self::SourcePositionSequenceMismatch => "source_position_sequence_mismatch",
            Self::SourceOwnerMismatch => "source_owner_mismatch",
            Self::EntrySourcePositionOutOfRange => "entry_source_position_out_of_range",
            Self::CompletenessSourcePositionOutOfRange => {
                "completeness_source_position_out_of_range"
            }
        }
    }
}
impl PartialOrd for ExtensionCatalogStructuralFailureKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ExtensionCatalogStructuralFailureKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}
