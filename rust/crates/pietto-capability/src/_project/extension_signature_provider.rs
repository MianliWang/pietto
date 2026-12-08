//! Mirror of `pietto._project.extension_signature_provider` (`src/pietto/_project/extension_signature_provider.py`, 529 lines; Pietto 191f0eed).
//!
//! The provider's selection and context records, which `pietto-plan`'s target assessment carries;
//! the provider itself served the package explain document, which no command writes since
//! PC2.09. The constructors return the `ValueError` text of `__post_init__`; the exact-type and
//! iterable checks and the `__new__` refusals are the Rust types. `is` on catalogs is
//! `Arc::ptr_eq`.

use std::sync::Arc;

use pietto_semantic::semantic::extension_signature_requirements::ExtensionSignatureRequirementSelectors;
use pyvalue::PyError;

use crate::_project::capability_availability::value_error;
use crate::_project::extension_catalog_availability::{
    ExtensionCatalogSelectionOutcome, ExtensionCatalogSelectionResult,
};

/// py: `_project/extension_signature_provider.py:82`
pub fn _validate_selection_result(
    selection: &ExtensionCatalogSelectionResult,
) -> Result<(), PyError> {
    let requested = &*selection.requested_target;
    for candidate in &selection.candidates {
        if *candidate.identity.target != *requested
            || *candidate.catalog.metadata.target != *requested
        {
            return Err(value_error(
                "extension provider candidate target authority disagrees",
            ));
        }
    }
    let selected = selection.selected_catalog.as_ref();
    if selection.outcome == ExtensionCatalogSelectionOutcome::Selected {
        let agrees = selected.is_some_and(|selected| {
            *selected.metadata.target == *requested
                && selection
                    .candidates
                    .iter()
                    .any(|candidate| Arc::ptr_eq(&candidate.catalog, selected))
        });
        if !agrees {
            return Err(value_error(
                "extension provider selected target authority disagrees",
            ));
        }
    } else if selected.is_some() {
        return Err(value_error(
            "unselected extension provider authority forbids a catalog",
        ));
    }
    Ok(())
}

/// py: `_project/extension_signature_provider.py:116`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionSignatureProviderSelectionOccurrence {
    pub requirement_position: i64,
    pub selection: Arc<ExtensionCatalogSelectionResult>,
}
impl ExtensionSignatureProviderSelectionOccurrence {
    /// py: line 121
    pub fn new(
        requirement_position: i64,
        selection: Arc<ExtensionCatalogSelectionResult>,
    ) -> Result<Self, PyError> {
        if requirement_position < 0 {
            return Err(value_error(
                "extension provider selection requires an exact position",
            ));
        }
        _validate_selection_result(&selection)?;
        Ok(Self {
            requirement_position,
            selection,
        })
    }
}

/// py: `_project/extension_signature_provider.py:128`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionSignatureProviderContext {
    pub selectors: Arc<ExtensionSignatureRequirementSelectors>,
    pub selections: Vec<Arc<ExtensionSignatureProviderSelectionOccurrence>>,
}
impl ExtensionSignatureProviderContext {
    /// py: line 133
    pub fn new(
        selectors: Arc<ExtensionSignatureRequirementSelectors>,
        selections: Vec<Arc<ExtensionSignatureProviderSelectionOccurrence>>,
    ) -> Result<Self, PyError> {
        let expected = selectors.occurrences.iter().map(|o| o.requirement_position);
        if !expected.eq(selections.iter().map(|o| o.requirement_position)) {
            return Err(value_error(
                "extension provider selections must cover each selector exactly once in source order",
            ));
        }
        Ok(Self {
            selectors,
            selections,
        })
    }
}
