//! Mirror of `pietto._project.package_extension_signature_selectors` (`src/pietto/_project/package_extension_signature_selectors.py`, 65 lines; Pietto 191f0eed).
//!
//! Private loaded-package extension-signature selector binding. `is` on packages is
//! [`same_package`]; on identities and keys it is `Arc::ptr_eq`.

use std::sync::Arc;

use pietto_package::_project::package_load_plan::{
    _package_catalog, DeclaringPackage, LoadedPackage, same_package,
};
use pietto_semantic::semantic::extension_signature_requirements::{
    ExtensionSignatureRequirementSelectorOccurrence, ExtensionSignatureRequirementSelectors,
};
use pyvalue::PyError;

use crate::_project::capability_availability::{PackageCapabilityRequirementBinding, value_error};

/// py: `_project/package_extension_signature_selectors.py:19`: bind one loaded package's exact
/// typed selector sidecar when schema v3.
pub fn _package_extension_signature_requirement_selectors(
    package: &LoadedPackage,
    binding: Option<&Arc<PackageCapabilityRequirementBinding>>,
) -> Result<Option<Arc<ExtensionSignatureRequirementSelectors>>, PyError> {
    let declaring = DeclaringPackage::LoadedPackage(package.clone());
    let manifest = &_package_catalog(&declaring).root_package.manifest;
    let declaration = manifest.capability_requirements.as_ref();
    let Some(binding) = binding else {
        if declaration.is_some_and(|d| !d.extension_signature_selectors.is_empty()) {
            return Err(value_error(
                "Unbound package requirements forbid selector authority.",
            ));
        }
        return Ok(None);
    };
    if !same_package(
        &DeclaringPackage::LoadedPackage(binding.package.clone()),
        &declaring,
    ) {
        return Err(value_error(
            "Package extension selectors require exact package ownership.",
        ));
    }
    let Some(declaration) = declaration else {
        return Err(value_error(
            "Package extension selectors require declared requirements.",
        ));
    };
    let requirements = &binding.requirements;
    if !Arc::ptr_eq(&requirements.identity, &declaration.identity)
        || requirements.occurrences.len() != declaration.keys.len()
        || requirements
            .occurrences
            .iter()
            .zip(&declaration.keys)
            .any(|(occurrence, key)| !Arc::ptr_eq(&occurrence.key, key))
    {
        return Err(value_error(
            "Package extension selectors require exact binding authority.",
        ));
    }
    match manifest.schema_version {
        1 => Err(value_error(
            "Schema-v1 packages forbid requirement bindings.",
        )),
        2 => Ok(None),
        _ => {
            let occurrences = declaration
                .extension_signature_selectors
                .iter()
                .map(|occurrence| {
                    ExtensionSignatureRequirementSelectorOccurrence::new(
                        occurrence.requirement_position,
                        Arc::clone(&occurrence.selector),
                    )
                    .map(Arc::new)
                })
                .collect::<Result<_, _>>()?;
            Ok(Some(Arc::new(ExtensionSignatureRequirementSelectors::new(
                Arc::clone(requirements),
                occurrences,
            )?)))
        }
    }
}
