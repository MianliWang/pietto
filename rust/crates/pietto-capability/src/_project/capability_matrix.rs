//! Mirror of `pietto._project.capability_matrix` (`src/pietto/_project/capability_matrix.py`, 250 lines; Pietto 191f0eed).
//!
//! Private ordered multi-target capability-checking matrix. The exact-type and iterable checks
//! and the `__new__` refusals are the Rust types; the column, cell and row authority checks of
//! Python (and its `AssertionError`s) hold by construction from
//! [`check_package_capability_requirements`].

use std::collections::HashMap;
use std::sync::Arc;

use pietto_package::_project::package_load_plan::{DeclaringPackage, LoadedPackage, same_package};
use pietto_semantic::semantic::capability_composition::CapabilityProfileCompositionSuccess;
use pietto_semantic::semantic::capability_profiles::CapabilityRequirementOccurrence;
use pyvalue::PyError;

use crate::_project::capability_availability::{
    DeclaredCapabilityProfileAvailabilityReady, PackageCapabilityRequirementBinding, value_error,
};
use crate::_project::capability_checking::{
    CapabilityRequirementCheck, PackageCapabilityRequirementsResult,
    check_package_capability_requirements,
};
use crate::_project::extension_signature_provider::ExtensionSignatureProviderContext;

/// py: `_project/capability_matrix.py:31`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CapabilityCheckingTargetContext {
    pub position: i64,
    pub composition: Arc<CapabilityProfileCompositionSuccess>,
    pub availability: Arc<DeclaredCapabilityProfileAvailabilityReady>,
    pub extension_signature_provider_context: Option<Arc<ExtensionSignatureProviderContext>>,
}
impl CapabilityCheckingTargetContext {
    /// py: line 39
    pub fn new(
        position: i64,
        composition: Arc<CapabilityProfileCompositionSuccess>,
        availability: Arc<DeclaredCapabilityProfileAvailabilityReady>,
        extension_signature_provider_context: Option<Arc<ExtensionSignatureProviderContext>>,
    ) -> Result<Self, PyError> {
        if position < 0 {
            return Err(value_error(
                "matrix target context requires a non-negative position",
            ));
        }
        Ok(Self {
            position,
            composition,
            availability,
            extension_signature_provider_context,
        })
    }
}

/// py: `_project/capability_matrix.py:54`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CapabilityCheckingTargetColumn {
    pub position: i64,
    pub context: Arc<CapabilityCheckingTargetContext>,
    pub result: PackageCapabilityRequirementsResult,
}

/// py: `_project/capability_matrix.py:64`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CapabilityCheckingMatrixCell {
    pub column: Arc<CapabilityCheckingTargetColumn>,
    pub check: Option<Arc<CapabilityRequirementCheck>>,
}

/// py: `_project/capability_matrix.py:73`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CapabilityCheckingMatrixRow {
    pub occurrence: Arc<CapabilityRequirementOccurrence>,
    pub cells: Vec<Arc<CapabilityCheckingMatrixCell>>,
}

/// py: `_project/capability_matrix.py:82`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PackageCapabilityCheckingMatrix {
    pub package: LoadedPackage,
    pub binding: Option<Arc<PackageCapabilityRequirementBinding>>,
    pub contexts: Vec<Arc<CapabilityCheckingTargetContext>>,
    pub columns: Vec<Arc<CapabilityCheckingTargetColumn>>,
    pub rows: Vec<Arc<CapabilityCheckingMatrixRow>>,
}

/// py: `_project/capability_matrix.py:96`
pub fn _freeze_contexts(contexts: &[Arc<CapabilityCheckingTargetContext>]) -> Result<(), PyError> {
    if contexts
        .iter()
        .enumerate()
        .any(|(position, context)| context.position != position as i64)
    {
        return Err(value_error(
            "matrix target positions must be dense and caller ordered",
        ));
    }
    let mut seen = HashMap::new();
    for context in contexts {
        let key = (
            Arc::as_ptr(&context.composition),
            Arc::as_ptr(&context.availability),
            context
                .extension_signature_provider_context
                .as_ref()
                .map(Arc::as_ptr),
        );
        let first = *seen.entry(key).or_insert(context.position);
        if first != context.position {
            return Err(value_error(format!(
                "matrix target position {} duplicates position {first}",
                context.position
            )));
        }
    }
    Ok(())
}

/// py: `_project/capability_matrix.py:182`
/// py: `_project/capability_matrix.py:138`
pub fn _canonical_column(
    package: &LoadedPackage,
    binding: Option<&Arc<PackageCapabilityRequirementBinding>>,
    context: &Arc<CapabilityCheckingTargetContext>,
) -> Result<Arc<CapabilityCheckingTargetColumn>, PyError> {
    let result = check_package_capability_requirements(
        package,
        binding,
        &context.composition,
        &context.availability,
        context.extension_signature_provider_context.as_deref(),
    )?;
    _validated_column(package, binding, context, result)
}

/// py: `_project/capability_matrix.py:151`: `_canonical_column`'s checks of Slice 6's result,
/// apart so a test can hand it a foreign result (L5, INDEX Q3).
pub fn _validated_column(
    package: &LoadedPackage,
    binding: Option<&Arc<PackageCapabilityRequirementBinding>>,
    context: &Arc<CapabilityCheckingTargetContext>,
    result: PackageCapabilityRequirementsResult,
) -> Result<Arc<CapabilityCheckingTargetColumn>, PyError> {
    use PackageCapabilityRequirementsResult as R;
    let (result_package, composition, availability, result_binding) = match &result {
        R::PackageCapabilityRequirementsUndeclared(r) => {
            (&r.package, &r.composition, &r.availability, None)
        }
        R::PackageCapabilityRequirementsBlocked(r) => (
            &r.package,
            &r.composition,
            &r.availability,
            Some(&r.binding),
        ),
        R::PackageCapabilityRequirementsChecked(r) => (
            &r.package,
            &r.composition,
            &r.availability,
            Some(&r.binding),
        ),
    };
    if !same_package(
        &DeclaringPackage::LoadedPackage(result_package.clone()),
        &DeclaringPackage::LoadedPackage(package.clone()),
    ) || !Arc::ptr_eq(composition, &context.composition)
        || !Arc::ptr_eq(availability, &context.availability)
    {
        return Err(value_error(
            "matrix column requires exact Slice 6 authority",
        ));
    }
    match binding {
        None if result_binding.is_some() => {
            return Err(value_error(
                "binding-free matrix column requires UNDECLARED result",
            ));
        }
        Some(binding) if result_binding.is_none_or(|actual| !Arc::ptr_eq(actual, binding)) => {
            return Err(value_error(
                "bound matrix column requires exact binding authority",
            ));
        }
        _ => {}
    }
    Ok(Arc::new(CapabilityCheckingTargetColumn {
        position: context.position,
        context: Arc::clone(context),
        result,
    }))
}

pub fn build_package_capability_checking_matrix(
    package: &LoadedPackage,
    binding: Option<&Arc<PackageCapabilityRequirementBinding>>,
    contexts: Vec<Arc<CapabilityCheckingTargetContext>>,
) -> Result<Arc<PackageCapabilityCheckingMatrix>, PyError> {
    if binding.is_some_and(|binding| {
        !same_package(
            &DeclaringPackage::LoadedPackage(binding.package.clone()),
            &DeclaringPackage::LoadedPackage(package.clone()),
        )
    }) {
        return Err(value_error(
            "capability matrix rejects foreign package binding authority",
        ));
    }
    _freeze_contexts(&contexts)?;
    let columns = contexts
        .iter()
        .map(|context| _canonical_column(package, binding, context))
        .collect::<Result<Vec<_>, PyError>>()?;

    let rows = binding.map_or_else(Vec::new, |binding| {
        binding
            .requirements
            .occurrences
            .iter()
            .enumerate()
            .map(|(requirement_position, occurrence)| {
                let cells = columns
                    .iter()
                    .map(|column| {
                        let check = match &column.result {
                            PackageCapabilityRequirementsResult::PackageCapabilityRequirementsChecked(
                                result,
                            ) => Some(Arc::clone(&result.checks[requirement_position])),
                            _ => None,
                        };
                        Arc::new(CapabilityCheckingMatrixCell {
                            column: Arc::clone(column),
                            check,
                        })
                    })
                    .collect();
                Arc::new(CapabilityCheckingMatrixRow {
                    occurrence: Arc::clone(occurrence),
                    cells,
                })
            })
            .collect()
    });
    Ok(Arc::new(PackageCapabilityCheckingMatrix {
        package: package.clone(),
        binding: binding.cloned(),
        contexts,
        columns,
        rows,
    }))
}
