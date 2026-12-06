//! Mirror of `pietto._project.package_capability_requirements` (`src/pietto/_project/package_capability_requirements.py`, 36 lines; Pietto 191f0eed).
//!
//! Private package-owned capability requirement binding construction.

use std::sync::Arc;

use pietto_package::_project::package_load_plan::{
    _package_catalog, DeclaringPackage, LoadedPackage,
};
use pietto_semantic::semantic::capability_profiles::{
    CapabilityRequirementCollection, CapabilityRequirementOccurrence,
};
use pyvalue::PyError;

use crate::_project::capability_availability::PackageCapabilityRequirementBinding;

/// py: `_project/package_capability_requirements.py:18`: build one binding from an
/// already-loaded package's own declaration.
pub fn _package_capability_requirement_binding(
    package: &LoadedPackage,
) -> Result<Option<Arc<PackageCapabilityRequirementBinding>>, PyError> {
    let declaring = DeclaringPackage::LoadedPackage(package.clone());
    let catalog = _package_catalog(&declaring);
    let Some(declaration) = &catalog.root_package.manifest.capability_requirements else {
        return Ok(None);
    };
    let occurrences = declaration
        .keys
        .iter()
        .enumerate()
        .map(|(position, key)| {
            CapabilityRequirementOccurrence::new(
                Arc::clone(&declaration.identity),
                position as i64,
                Arc::clone(key),
            )
            .map(Arc::new)
        })
        .collect::<Result<_, _>>()?;
    let requirements =
        CapabilityRequirementCollection::new(Arc::clone(&declaration.identity), occurrences)?;
    Ok(Some(Arc::new(PackageCapabilityRequirementBinding {
        package: package.clone(),
        requirements: Arc::new(requirements),
    })))
}
