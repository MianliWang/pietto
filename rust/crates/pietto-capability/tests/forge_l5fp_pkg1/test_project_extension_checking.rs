//! `tests/test_project_extension_checking.py`: the provider context's constructors. The
//! checker, its matrix and the capability inspection retired with the package explain document
//! (PC2.09).

use std::sync::Arc;

use pietto_capability::_project::extension_signature_provider::{
    ExtensionSignatureProviderContext,
    ExtensionSignatureProviderSelectionOccurrence as SelectionOccurrence,
};
use pietto_semantic::semantic::capability_facts::{CapabilityDomain, CapabilityKey};
use pietto_semantic::semantic::extension_signature_requirements::{
    ExtensionSignatureRequirementSelector, ExtensionSignatureRequirementSelectorOccurrence,
    ExtensionSignatureRequirementSelectors,
};

use super::catalog::{
    key, native_entry, provider_catalog, requirements, selection, target_release,
};
use crate::forge::{assert_py_err, forged};

/// tests/test_project_extension_checking.py::test_context_rejects_missing_duplicate_extra_and_nonselector_bindings
///
/// Type-enforced (Q1): the "ordered iterable" refusal of a `set` of occurrences (`Vec`).
#[test]
fn test_context_rejects_missing_duplicate_extra_and_nonselector_bindings() {
    let catalog = provider_catalog(&[native_entry()]);
    let scope = Arc::clone(&catalog.exact_entry_groups[0].scope);
    let selection = selection(&catalog);
    let selector_at = |position: i64| {
        let selector = Arc::new(ExtensionSignatureRequirementSelector {
            scope: Arc::clone(&scope),
        });
        Arc::new(ExtensionSignatureRequirementSelectorOccurrence::new(position, selector).unwrap())
    };
    let selectors = Arc::new(
        ExtensionSignatureRequirementSelectors::new(
            requirements(&[key("first"), key("second")], "slice8"),
            vec![selector_at(0), selector_at(1)],
        )
        .unwrap(),
    );
    let occurrence =
        |position| Arc::new(SelectionOccurrence::new(position, Arc::clone(&selection)).unwrap());
    let occurrences = vec![occurrence(0), occurrence(1)];
    let context =
        ExtensionSignatureProviderContext::new(Arc::clone(&selectors), occurrences.clone())
            .unwrap();
    assert_eq!(context.selections, occurrences);
    for invalid in [
        occurrences[..1].to_vec(),
        vec![Arc::clone(&occurrences[0]), Arc::clone(&occurrences[0])],
        vec![occurrence(0), occurrence(1), occurrence(2)],
    ] {
        assert_py_err!(
            ExtensionSignatureProviderContext::new(Arc::clone(&selectors), invalid),
            ValueError,
            "cover each selector exactly once"
        );
    }

    let nonextension = Arc::new(
        CapabilityKey::new(
            CapabilityDomain::Conversion,
            Some("conversion"),
            None,
            &[],
            None,
            None,
            None,
        )
        .unwrap(),
    );
    let mixed = requirements(&[nonextension, key("extension")], "mixed");
    let mixed_selectors =
        Arc::new(ExtensionSignatureRequirementSelectors::new(mixed, vec![selector_at(1)]).unwrap());
    assert_py_err!(
        ExtensionSignatureProviderContext::new(mixed_selectors, vec![occurrence(0)]),
        ValueError,
        "cover each selector exactly once"
    );
}

/// tests/test_project_extension_checking.py::test_context_rejects_an_internally_inconsistent_selection_target
#[test]
fn test_context_rejects_an_internally_inconsistent_selection_target() {
    let catalog = provider_catalog(&[native_entry()]);
    let selection = selection(&catalog);
    let selection = Arc::new(forged!(*selection, requested_target = target_release("18")));
    assert_py_err!(SelectionOccurrence::new(0, selection), ValueError, "target");
}
