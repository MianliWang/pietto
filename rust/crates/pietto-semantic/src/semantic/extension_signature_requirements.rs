//! Mirror of `pietto.semantic.extension_signature_requirements` (`src/pietto/semantic/extension_signature_requirements.py`, 166 lines; Pietto 191f0eed).

use std::sync::Arc;

use pyvalue::PyError;

use crate::semantic::capability_facts::{CapabilityDomain, value_error};
use crate::semantic::capability_profiles::CapabilityRequirementCollection;
use crate::semantic::extension_catalog::{
    _ExtensionCatalogLookupIdentity, ExtensionCatalogEntryFamily, ExtensionCatalogLookupScope,
    ExtensionCatalogTypeReference, ExtensionCatalogTypeReferenceKind,
};

/// py: `semantic/extension_signature_requirements.py:24`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ExtensionSignatureDialectFamilyBridge {
    /// `POSTGRESQL`
    Postgresql,
}
impl ExtensionSignatureDialectFamilyBridge {
    pub const ALL: &'static [Self] = &[Self::Postgresql];
    pub fn value(self) -> &'static str {
        match self {
            Self::Postgresql => "postgresql",
        }
    }
    /// py: line 28
    pub fn database_family(self) -> &'static str {
        "PostgreSQL"
    }
}
impl PartialOrd for ExtensionSignatureDialectFamilyBridge {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ExtensionSignatureDialectFamilyBridge {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/extension_signature_requirements.py:32` (a non-`str` dialect is `None` here).
pub fn extension_signature_dialect_family_bridge(
    dialect: Option<&str>,
) -> Option<ExtensionSignatureDialectFamilyBridge> {
    let bridge = ExtensionSignatureDialectFamilyBridge::Postgresql;
    (dialect == Some(bridge.value())).then_some(bridge)
}

/// py: `semantic/extension_signature_requirements.py:43`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionSignatureRequirementSelector {
    pub scope: Arc<ExtensionCatalogLookupScope>,
}

/// py: `semantic/extension_signature_requirements.py:52`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionSignatureRequirementSelectorOccurrence {
    pub requirement_position: i64,
    pub selector: Arc<ExtensionSignatureRequirementSelector>,
}
impl ExtensionSignatureRequirementSelectorOccurrence {
    /// py: line 56
    pub fn new(
        requirement_position: i64,
        selector: Arc<ExtensionSignatureRequirementSelector>,
    ) -> Result<Self, PyError> {
        if requirement_position < 0 {
            return Err(value_error(
                "extension signature selector requires an exact position",
            ));
        }
        Ok(Self {
            requirement_position,
            selector,
        })
    }
}

/// py: `semantic/extension_signature_requirements.py:83`
pub fn _selector_type_references(
    scope: &ExtensionCatalogLookupScope,
) -> Result<Vec<Arc<ExtensionCatalogTypeReference>>, PyError> {
    use _ExtensionCatalogLookupIdentity as Identity;
    use ExtensionCatalogEntryFamily as Family;
    match (scope.family, &scope.identity) {
        (Family::NativeType, Identity::ExtensionCatalogTypeReference(reference)) => {
            Ok(vec![reference.clone()])
        }
        (
            Family::ScalarFunction | Family::Aggregate,
            Identity::PostgreSQLCallableIdentity(identity),
        ) => Ok(identity.input_types.clone()),
        (Family::Operator, Identity::PostgreSQLOperatorIdentity(identity)) => {
            Ok(identity.operand_types.clone())
        }
        (Family::Cast, Identity::PostgreSQLCastIdentity(identity)) => Ok(vec![
            identity.source_type.clone(),
            identity.target_type.clone(),
        ]),
        _ => Err(value_error(
            "extension signature selector has an invalid scope identity",
        )),
    }
}

/// py: `semantic/extension_signature_requirements.py:105`
pub fn _validate_extension_owners(
    selector: &ExtensionSignatureRequirementSelector,
    extension: &str,
) -> Result<(), PyError> {
    for reference in _selector_type_references(&selector.scope)? {
        if reference.kind == ExtensionCatalogTypeReferenceKind::ExtensionNative
            && reference.extension_identity.as_deref() != Some(extension)
        {
            return Err(value_error(
                "extension signature selector type owner must match the requirement",
            ));
        }
    }
    Ok(())
}

/// py: `semantic/extension_signature_requirements.py:119`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionSignatureRequirementSelectors {
    pub requirements: Arc<CapabilityRequirementCollection>,
    pub occurrences: Vec<Arc<ExtensionSignatureRequirementSelectorOccurrence>>,
}
impl ExtensionSignatureRequirementSelectors {
    /// py: line 123
    pub fn new(
        requirements: Arc<CapabilityRequirementCollection>,
        occurrences: Vec<Arc<ExtensionSignatureRequirementSelectorOccurrence>>,
    ) -> Result<Self, PyError> {
        let requirement_occurrences = &requirements.occurrences;
        for occurrence in &occurrences {
            let Some(requirement) = usize::try_from(occurrence.requirement_position)
                .ok()
                .and_then(|position| requirement_occurrences.get(position))
            else {
                return Err(value_error(
                    "extension signature selector position must resolve a requirement",
                ));
            };
            let key = &requirement.key;
            if key.domain != CapabilityDomain::ExtensionSignature {
                return Err(value_error(
                    "extension signature selector requires an EXTENSION_SIGNATURE requirement",
                ));
            }
            if key.dialect.is_none() {
                return Err(value_error(
                    "extension signature selector requirement requires a dialect",
                ));
            }
            let Some(extension) = &key.extension else {
                return Err(value_error(
                    "extension signature selector requirement requires an extension",
                ));
            };
            if extension_signature_dialect_family_bridge(key.dialect.as_deref()).is_none() {
                return Err(value_error(
                    "extension signature selector requirement has no dialect-family bridge",
                ));
            }
            _validate_extension_owners(&occurrence.selector, extension)?;
        }
        let expected = requirement_occurrences
            .iter()
            .filter(|requirement| requirement.key.domain == CapabilityDomain::ExtensionSignature)
            .map(|requirement| requirement.position);
        if !expected.eq(occurrences
            .iter()
            .map(|occurrence| occurrence.requirement_position))
        {
            return Err(value_error(
                "extension signature selectors must cover each requirement exactly once in source order",
            ));
        }
        Ok(Self {
            requirements,
            occurrences,
        })
    }
}
