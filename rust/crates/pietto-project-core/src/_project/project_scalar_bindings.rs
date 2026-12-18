//! Mirror of `pietto._project.project_scalar_bindings` (`src/pietto/_project/project_scalar_bindings.py`, 269 lines; Pietto 191f0eed).
//!
//! Private Phase-63 authored JOIN binding and visible-field lookup authority.
//! `init=False` fields are computed by the `new` constructors.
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

use crate::_project::model::{type_error, value_error};
use std::sync::Arc;

use pietto_ast::ast_nodes::Ast;

use crate::_project::project_current_joins::ProjectCurrentJoinRegion;
use crate::_project::project_ir::ProjectIRJoinInputUseOccurrence;
use crate::_project::project_ir_properties::ProjectIRJoinedRowField;
use crate::_project::project_query_block::{
    ProjectCurrentJoinedRowSource, ProjectQueryBlockRowSource,
};
use crate::_project::project_relationship_uses::{
    ProjectJoinUseState, ProjectRelationBindingOccurrence, ProjectRelationJoinUseLedger,
};
use crate::_project::project_scalar_references::{
    ProjectConcreteScalarEnvironment, ProjectScalarEnvironmentField,
    ProjectScalarReferenceOccurrence, ProjectScalarReferenceResolution, ProjectScalarSourceField,
};
use crate::py::NameExprOrDottedNameExpr;

/// Python identity (`eq=False`) for the classes below.
macro_rules! identity_eq {
    ($($name:ident),*) => {$(
        impl PartialEq for $name {
            fn eq(&self, other: &Self) -> bool {
                std::ptr::eq(self, other)
            }
        }
        impl Eq for $name {}
        impl std::hash::Hash for $name {
            fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
                std::ptr::hash(self, state)
            }
        }
    )*};
}
identity_eq!(
    ProjectVisibleJoinedBinding,
    ProjectJoinedScalarBindingEnvironment
);

/// py: `_project/project_scalar_bindings.py:27`
pub fn _joined_environment_field(
    environment: &Arc<ProjectConcreteScalarEnvironment>,
    candidate: &Arc<ProjectScalarEnvironmentField>,
) -> Result<Arc<ProjectIRJoinedRowField>, pyvalue::PyError> {
    if !environment
        .fields
        .iter()
        .any(|retained| Arc::ptr_eq(candidate, retained))
    {
        return Err(value_error(
            "Visible field must belong to its exact scalar environment.",
        ));
    }
    Ok(match &candidate.source_field {
        ProjectScalarSourceField::ProjectIRJoinedRowField(source) => source.clone(),
        _ => {
            return Err(type_error(
                "Joined visibility requires exact joined field occurrences.",
            ));
        }
    })
}

/// py: `_project/project_scalar_bindings.py:39`
pub fn _binding_available(
    environment: &Arc<ProjectConcreteScalarEnvironment>,
    binding: &Arc<ProjectRelationBindingOccurrence>,
) -> bool {
    if binding.state == ProjectJoinUseState::Concrete {
        return true;
    }
    let ProjectQueryBlockRowSource::ProjectCurrentJoinedRowSource(source) = &environment.row_source
    else {
        return false;
    };
    if binding.state != ProjectJoinUseState::Blocked {
        return false;
    }
    match &source.region.input_scope {
        None => false,
        Some(scope) => scope
            .bindings
            .iter()
            .any(|item| Arc::ptr_eq(&item.binding, binding) && item.authority.is_some()),
    }
}

/// py: `_project/project_scalar_bindings.py:58`
///
/// One exact authored Phase-62 binding and its final visible occurrences.
pub struct ProjectVisibleJoinedBinding {
    pub scalar_environment: Arc<ProjectConcreteScalarEnvironment>,
    pub binding: Arc<ProjectRelationBindingOccurrence>,
    pub introduction_use: Arc<ProjectIRJoinInputUseOccurrence>,
    pub fields: Vec<Arc<ProjectScalarEnvironmentField>>,
}
impl ProjectVisibleJoinedBinding {
    /// py: line 78
    pub fn __post_init__(&self) -> Result<(), pyvalue::PyError> {
        if !_binding_available(&self.scalar_environment, &self.binding) {
            return Err(value_error(
                "Visible binding requires exact concrete authority.",
            ));
        }
        let mut ids: Vec<*const ProjectScalarEnvironmentField> =
            self.fields.iter().map(Arc::as_ptr).collect();
        ids.sort_unstable();
        ids.dedup();
        if ids.len() != self.fields.len() {
            return Err(value_error(
                "Visible binding fields cannot repeat an occurrence.",
            ));
        }
        for item in &self.fields {
            let source = _joined_environment_field(&self.scalar_environment, item)?;
            if !Arc::ptr_eq(&source.introduction_use, &self.introduction_use) {
                return Err(value_error("Visible fields require exact JOIN provenance."));
            }
        }
        if !self.fields.is_sorted_by_key(|item| item.position) {
            return Err(value_error(
                "Visible binding fields must retain final row order.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/project_scalar_bindings.py:104`
///
/// Exact authored bindings plus visible/hidden final joined occurrences.
pub struct ProjectJoinedScalarBindingEnvironment {
    pub scalar_environment: Arc<ProjectConcreteScalarEnvironment>,
    pub row_source: Arc<ProjectCurrentJoinedRowSource>,
    pub region: Arc<ProjectCurrentJoinRegion>,
    pub ledger: Arc<ProjectRelationJoinUseLedger>,
    pub bindings: Vec<Arc<ProjectVisibleJoinedBinding>>,
    pub visible_fields: Vec<Arc<ProjectScalarEnvironmentField>>,
    pub hidden_fields: Vec<Arc<ProjectScalarEnvironmentField>>,
}
impl ProjectJoinedScalarBindingEnvironment {
    /// py: line 142 (`__post_init__`)
    pub fn new(
        scalar_environment: Arc<ProjectConcreteScalarEnvironment>,
    ) -> Result<Self, pyvalue::PyError> {
        let ProjectQueryBlockRowSource::ProjectCurrentJoinedRowSource(row_source) =
            &scalar_environment.row_source
        else {
            return Err(type_error(
                "Joined bindings require a verified joined row source.",
            ));
        };
        let row_source = row_source.clone();
        let region = row_source.region.clone();
        let ledger = region.ledger.clone();
        if ledger
            .bindings
            .iter()
            .any(|binding| !_binding_available(&scalar_environment, binding))
        {
            return Err(value_error(
                "Concrete joined bindings require concrete ledger entries.",
            ));
        }
        let mut names: Vec<&str> = ledger
            .bindings
            .iter()
            .map(|binding| binding.name.as_str())
            .collect();
        names.sort_unstable();
        names.dedup();
        if names.len() != ledger.bindings.len() {
            return Err(value_error("Concrete joined binding names must be unique."));
        }
        let scalar_fields = &scalar_environment.fields;
        let sources: Vec<Arc<ProjectIRJoinedRowField>> = scalar_fields
            .iter()
            .map(|item| _joined_environment_field(&scalar_environment, item))
            .collect::<Result<_, _>>()?;
        let introductions: Vec<Arc<ProjectIRJoinInputUseOccurrence>> = ledger
            .bindings
            .iter()
            .map(|binding| region.introduction(binding))
            .collect::<Result<_, _>>()?;
        let mut ids: Vec<*const ProjectIRJoinInputUseOccurrence> =
            introductions.iter().map(Arc::as_ptr).collect();
        ids.sort_unstable();
        ids.dedup();
        if ids.len() != introductions.len() {
            return Err(value_error(
                "Authored bindings require distinct introduction uses.",
            ));
        }
        let visible_bindings: Vec<Arc<ProjectVisibleJoinedBinding>> = ledger
            .bindings
            .iter()
            .zip(&introductions)
            .map(|(binding, introduction)| {
                let visible = ProjectVisibleJoinedBinding {
                    scalar_environment: scalar_environment.clone(),
                    binding: binding.clone(),
                    introduction_use: introduction.clone(),
                    fields: scalar_fields
                        .iter()
                        .zip(&sources)
                        .filter(|(_, source)| Arc::ptr_eq(&source.introduction_use, introduction))
                        .map(|(item, _)| item.clone())
                        .collect(),
                };
                visible.__post_init__()?;
                Ok(Arc::new(visible))
            })
            .collect::<Result<_, pyvalue::PyError>>()?;
        let is_visible = |item: &Arc<ProjectScalarEnvironmentField>| {
            visible_bindings
                .iter()
                .any(|binding| binding.fields.iter().any(|field| Arc::ptr_eq(field, item)))
        };
        let visible_count: usize = {
            let mut ids: Vec<*const ProjectScalarEnvironmentField> = visible_bindings
                .iter()
                .flat_map(|binding| binding.fields.iter().map(Arc::as_ptr))
                .collect();
            ids.sort_unstable();
            ids.dedup();
            ids.len()
        };
        let visible_fields: Vec<_> = scalar_fields
            .iter()
            .filter(|item| is_visible(item))
            .cloned()
            .collect();
        let hidden_fields: Vec<_> = scalar_fields
            .iter()
            .filter(|item| !is_visible(item))
            .cloned()
            .collect();
        if visible_fields.len() + hidden_fields.len() != scalar_fields.len()
            || visible_count != visible_fields.len()
        {
            return Err(value_error(
                "Visible and hidden fields must exactly partition the row.",
            ));
        }
        if !hidden_fields.is_empty() {
            // Every field of a current JOIN row is introduced by an authored binding.
            return Err(value_error(
                "Hidden fields require non-terminal path provenance.",
            ));
        }
        Ok(Self {
            scalar_environment,
            row_source,
            region,
            ledger,
            bindings: visible_bindings,
            visible_fields,
            hidden_fields,
        })
    }
}

/// py: `_project/project_scalar_bindings.py:221`
///
/// Build joined visibility only from one exact Slice-3 concrete environment.
pub fn build_project_joined_scalar_binding_environment(
    scalar_environment: &Arc<ProjectConcreteScalarEnvironment>,
) -> Result<Arc<ProjectJoinedScalarBindingEnvironment>, pyvalue::PyError> {
    Ok(Arc::new(ProjectJoinedScalarBindingEnvironment::new(
        scalar_environment.clone(),
    )?))
}

/// py: `_project/project_scalar_bindings.py:231`
///
/// Discover exact visible candidates without changing Slice-3 classification.
pub fn resolve_project_joined_scalar_reference(
    ast: &Ast,
    binding_environment: &Arc<ProjectJoinedScalarBindingEnvironment>,
    reference: &Arc<ProjectScalarReferenceOccurrence>,
) -> Arc<ProjectScalarReferenceResolution> {
    if !Arc::ptr_eq(
        &reference.environment,
        &binding_environment.scalar_environment,
    ) {
        panic!("ValueError: Joined lookup requires an exact same-root reference.");
    }
    let candidates: Vec<Arc<ProjectScalarEnvironmentField>> = match &reference.expression {
        NameExprOrDottedNameExpr::NameExpr(id) => {
            let name = &ast.get(*id).name;
            binding_environment
                .visible_fields
                .iter()
                .filter(|item| item.evidence.name == *name)
                .cloned()
                .collect()
        }
        NameExprOrDottedNameExpr::DottedNameExpr(id) => {
            let parts = &ast.get(*id).parts;
            if parts.len() != 2 {
                Vec::new()
            } else {
                let (qualifier, field_name) = (&parts[0], &parts[1]);
                let bindings: Vec<&Arc<ProjectVisibleJoinedBinding>> = binding_environment
                    .bindings
                    .iter()
                    .filter(|binding| binding.binding.name == *qualifier)
                    .collect();
                if bindings.len() > 1 {
                    panic!("ValueError: Concrete binding qualifier must be unique.");
                }
                match bindings.first() {
                    None => Vec::new(),
                    Some(binding) => binding
                        .fields
                        .iter()
                        .filter(|item| item.evidence.name == *field_name)
                        .cloned()
                        .collect(),
                }
            }
        }
    };
    Arc::new(ProjectScalarReferenceResolution::new(
        reference.clone(),
        candidates,
    ))
}
