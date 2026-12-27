//! Mirror of `pietto._project.project_current_join_inputs` (`src/pietto/_project/project_current_join_inputs.py`, 516 lines; Pietto 191f0eed).
//!
//! Semantic pre-match inputs, independent of tail modules and IR allocation.
//! `raise ValueError(msg)` on an invariant is `panic!("ValueError: msg")`.
//! Python's `field(init=False)` values set in `__post_init__` are computed by
//! the `new` constructors; the two reference cycles of the Python object graph
//! (an authority's fields point back at it, a materialized input's properties
//! point back at it) use weak references.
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

use std::collections::HashMap;
use std::sync::{Arc, OnceLock, Weak};

use pietto_ast::ast_nodes::{Ast, AuthoredJoinKind};
use pietto_semantic::semantic::relations::_HIDING_KINDS;

use crate::_project::model::{
    ProjectModuleRowFieldIdentity, ProjectRowField, ProjectRowFieldNullability,
};
use crate::_project::module_attribution::_declaration_identity;
use crate::_project::module_catalog::ProjectDeclarationOccurrence;
use crate::_project::project_completion::{ProjectCompletion, ProjectCompletionDependency};
use crate::_project::project_final_outputs::{
    ProjectConcreteEffectiveOutputEntry, ProjectEffectiveJoinInputAuthority,
    ProjectEffectiveOutputCompletionEntry,
};
use crate::_project::project_ir::{
    ProjectIROutputAnchor, ProjectIROutputValueOccurrence, ProjectIROutputValueRef,
    ProjectIRPlanNodeOccurrence, ProjectIRPlanNodeRef, ProjectIRRelationAnchor,
};
use crate::_project::project_ir_construction::ProjectIRAllocationState;
use crate::_project::project_ir_relational_properties::{
    ProjectIROutputFieldOccurrence, ProjectIROutputRelationalProperties,
    ProjectIRRelationalRowOutput,
};
use crate::_project::project_join_conditions::ProjectJoinCondition;
use crate::_project::project_relationship_uses::{
    ProjectJoinUseIdentity, ProjectJoinUseState, ProjectNonConcreteJoinUse,
    ProjectRelationBindingOccurrence, ProjectRelationJoinUseLedger, ProjectRelationshipUseSet,
    project_join_binding_visible,
};
use crate::_project::project_row_equivalence::ProjectRowEquivalenceField;
use crate::py::ProjectResolvedModuleRelationReferenceOrProjectRelationBindingOccurrenceEtc16094c as DependencyEvidence;

/// `id(x)` of a shared object.
fn _id<T: ?Sized>(value: &Arc<T>) -> usize {
    Arc::as_ptr(value) as *const () as usize
}

/// py: `_project/project_current_join_inputs.py:52`
///
/// Nominal completed-entry adapter implemented by the final-output owner
/// (its one subclass, `ProjectEffectiveJoinInputAuthority`).
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectCurrentInputAuthority {
    ProjectEffectiveJoinInputAuthority(Arc<ProjectEffectiveJoinInputAuthority>),
}
impl ProjectCurrentInputAuthority {
    fn inner(&self) -> &Arc<ProjectEffectiveJoinInputAuthority> {
        match self {
            Self::ProjectEffectiveJoinInputAuthority(inner) => inner,
        }
    }
    /// `id(self)`.
    pub fn id(&self) -> usize {
        _id(self.inner())
    }
    /// `self.completion`.
    pub fn completion(&self) -> Arc<ProjectCompletion> {
        self.inner().completion.clone()
    }
    /// `self.owner`.
    pub fn owner(&self) -> Arc<ProjectDeclarationOccurrence> {
        self.inner().owner.clone()
    }
    /// `self.entry`.
    pub fn entry(&self) -> ProjectConcreteEffectiveOutputEntry {
        self.inner().entry.clone()
    }
    /// `self.fields`.
    pub fn fields(&self) -> Vec<ProjectCurrentSourceField> {
        self.inner().fields.clone()
    }
    /// `self.historical_properties`.
    pub fn historical_properties(&self) -> Option<Arc<ProjectIROutputRelationalProperties>> {
        self.inner().historical_properties.clone()
    }
    /// py: line 62
    pub fn field_parts(
        &self,
    ) -> Vec<(
        Arc<ProjectModuleRowFieldIdentity>,
        Arc<ProjectRowField>,
        crate::py::Witness,
    )> {
        self.inner().field_parts()
    }
    /// py: line 67
    pub fn validate(&self) {
        self.inner().validate()
    }
    /// py: line 70
    pub fn materialized_properties(
        &self,
        ast: &pietto_ast::ast_nodes::Ast,
        output: &Arc<ProjectCurrentMaterializedInput>,
        incoming: Option<&Arc<ProjectIROutputRelationalProperties>>,
    ) -> Arc<ProjectIROutputRelationalProperties> {
        self.inner().materialized_properties(ast, output, incoming)
    }
    /// py: line 77
    ///
    /// Already-retained exact type images; ordinary declared fields need none.
    pub fn type_sources(&self, field_position: i64) -> Vec<Arc<ProjectRowEquivalenceField>> {
        self.inner().type_sources(field_position)
    }
}

/// py: `_project/project_current_join_inputs.py:84`
///
/// Built inside the authority's `Arc::new_cyclic`, so it holds the authority
/// weakly; Python's repeated `self.authority.validate()` is the caller's
/// (the authority validates itself before it makes its fields).
pub struct ProjectCurrentInputField {
    pub authority: Weak<ProjectEffectiveJoinInputAuthority>,
    pub field_position: i64,
    pub identity: Arc<ProjectModuleRowFieldIdentity>,
    pub evidence: Arc<ProjectRowField>,
    pub original: crate::py::Witness,
    pub effective_nullability: ProjectRowFieldNullability,
}
impl PartialEq for ProjectCurrentInputField {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectCurrentInputField {}
impl std::hash::Hash for ProjectCurrentInputField {
    /// Python identity (`eq=False` or a plain class).
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectCurrentInputField {
    /// py: line 92 (`__post_init__`), over the authority's `field_parts()`.
    pub fn new(
        authority: Weak<ProjectEffectiveJoinInputAuthority>,
        field_position: i64,
        parts: &[(
            Arc<ProjectModuleRowFieldIdentity>,
            Arc<ProjectRowField>,
            crate::py::Witness,
        )],
    ) -> Self {
        if field_position < 0 || field_position as usize >= parts.len() {
            panic!("ValueError: Current input field requires exact producer-field membership.");
        }
        let (identity, evidence, original) = parts[field_position as usize].clone();
        let effective_nullability = evidence.nullability;
        Self {
            authority,
            field_position,
            identity,
            evidence,
            original,
            effective_nullability,
        }
    }
    /// `self.authority` (alive while any caller holds the authority).
    pub fn authority(&self) -> ProjectCurrentInputAuthority {
        ProjectCurrentInputAuthority::ProjectEffectiveJoinInputAuthority(
            self.authority
                .upgrade()
                .expect("a current input field outlives its authority"),
        )
    }
}

/// py: `_project/project_current_join_inputs.py:113`
#[derive(Clone)]
pub enum ProjectCurrentSourceField {
    ProjectIROutputFieldOccurrence(Arc<ProjectIROutputFieldOccurrence>),
    ProjectCurrentInputField(Arc<ProjectCurrentInputField>),
}
impl ProjectCurrentSourceField {
    /// `id(self)`.
    pub fn id(&self) -> usize {
        match self {
            Self::ProjectIROutputFieldOccurrence(field) => _id(field),
            Self::ProjectCurrentInputField(field) => _id(field),
        }
    }
    /// `self.field_position`.
    pub fn field_position(&self) -> i64 {
        match self {
            Self::ProjectIROutputFieldOccurrence(field) => field.field_position,
            Self::ProjectCurrentInputField(field) => field.field_position,
        }
    }
    /// `self.evidence`.
    pub fn evidence(&self) -> Arc<ProjectRowField> {
        match self {
            Self::ProjectIROutputFieldOccurrence(field) => field.evidence.clone(),
            Self::ProjectCurrentInputField(field) => field.evidence.clone(),
        }
    }
    /// `self.effective_nullability`.
    pub fn effective_nullability(&self) -> ProjectRowFieldNullability {
        match self {
            Self::ProjectIROutputFieldOccurrence(field) => field.effective_nullability,
            Self::ProjectCurrentInputField(field) => field.effective_nullability,
        }
    }
}
impl PartialEq for ProjectCurrentSourceField {
    /// `is`: both members are identity objects.
    fn eq(&self, other: &Self) -> bool {
        self.id() == other.id()
    }
}
impl Eq for ProjectCurrentSourceField {}

/// py: `_project/project_current_join_inputs.py:116`
pub type ProjectCurrentNullingCause = Arc<ProjectJoinUseIdentity>;

/// py: `_project/project_current_join_inputs.py:117`
pub type ProjectCurrentInputRow = (
    Arc<ProjectRelationBindingOccurrence>,
    ProjectCurrentSourceField,
    ProjectRowFieldNullability,
    Vec<ProjectCurrentNullingCause>,
);

/// py: `_project/project_current_join_inputs.py:125`
pub struct ProjectCurrentInputRowField {
    pub field_position: i64,
    pub source_field: ProjectCurrentSourceField,
    pub identity: Arc<ProjectModuleRowFieldIdentity>,
    pub evidence: Arc<ProjectRowField>,
    pub effective_nullability: ProjectRowFieldNullability,
}
impl PartialEq for ProjectCurrentInputRowField {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectCurrentInputRowField {}
impl std::hash::Hash for ProjectCurrentInputRowField {
    /// Python identity (`eq=False` or a plain class).
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectCurrentInputRowField {
    /// py: line 132 (`__post_init__`)
    pub fn new(
        field_position: i64,
        source_field: ProjectCurrentSourceField,
        identity: Arc<ProjectModuleRowFieldIdentity>,
    ) -> Self {
        if field_position != source_field.field_position() {
            panic!("ValueError: Materialized input field requires its exact source occurrence.");
        }
        Self {
            field_position,
            evidence: source_field.evidence(),
            effective_nullability: source_field.effective_nullability(),
            source_field,
            identity,
        }
    }
}

/// py: `_project/project_current_join_inputs.py:147`
pub struct ProjectCurrentInputRowShape {
    pub authority: ProjectCurrentInputAuthority,
    pub producer: Arc<ProjectIRPlanNodeOccurrence>,
    pub relation: Arc<ProjectIRRelationAnchor>,
    pub fields: Vec<Arc<ProjectCurrentInputRowField>>,
}
impl PartialEq for ProjectCurrentInputRowShape {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectCurrentInputRowShape {}
impl std::hash::Hash for ProjectCurrentInputRowShape {
    /// Python identity (`eq=False` or a plain class).
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectCurrentInputRowShape {
    /// py: line 153 (`__post_init__`)
    pub fn new(
        authority: ProjectCurrentInputAuthority,
        producer: Arc<ProjectIRPlanNodeOccurrence>,
    ) -> Self {
        authority.validate();
        let completion = authority.completion();
        if producer.anchor.identity != _declaration_identity(&authority.owner())
            || !Arc::ptr_eq(
                &producer.r#ref.scope,
                &completion.plan.structural_stage.scope,
            )
        {
            panic!("ValueError: Materialized input must retain exact producer and snapshot roots.");
        }
        let parts = authority.field_parts();
        let members = authority.fields();
        if parts.len() != members.len() {
            panic!("ValueError: Materialized input requires every producer field.");
        }
        let fields: Vec<Arc<ProjectCurrentInputRowField>> = members
            .into_iter()
            .enumerate()
            .map(|(position, member)| {
                Arc::new(ProjectCurrentInputRowField::new(
                    position as i64,
                    member,
                    parts[position].0.clone(),
                ))
            })
            .collect();
        if fields
            .iter()
            .zip(&parts)
            .any(|(member, part)| !Arc::ptr_eq(&member.evidence, &part.1))
        {
            panic!("ValueError: Materialized field cannot substitute equal-looking evidence.");
        }
        Self {
            authority,
            relation: producer.anchor.clone(),
            producer,
            fields,
        }
    }
}

/// py: `_project/project_current_join_inputs.py:189`
///
/// A located row boundary over an already completed semantic producer.
pub struct ProjectCurrentMaterializedInput {
    pub occurrence: Arc<ProjectIROutputValueOccurrence>,
    pub row_shape: Arc<ProjectCurrentInputRowShape>,
    pub authority: ProjectCurrentInputAuthority,
    pub starting_allocation: Arc<ProjectIRAllocationState>,
    pub incoming: Option<Arc<ProjectIROutputRelationalProperties>>,
    pub set_inputs: Vec<Arc<ProjectIROutputRelationalProperties>>,
    pub node: Arc<ProjectIRPlanNodeOccurrence>,
    pub ending_allocation: Arc<ProjectIRAllocationState>,
    /// The builder and then each consumer own the properties, which name
    /// this input as their output. Keep only their exact identity here.
    properties: OnceLock<Weak<ProjectIROutputRelationalProperties>>,
}
impl PartialEq for ProjectCurrentMaterializedInput {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectCurrentMaterializedInput {}
impl std::hash::Hash for ProjectCurrentMaterializedInput {
    /// Python identity (`eq=False` or a plain class).
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectCurrentMaterializedInput {
    /// py: line 208 (`__post_init__`)
    pub fn new(
        ast: &pietto_ast::ast_nodes::Ast,
        authority: ProjectCurrentInputAuthority,
        starting_allocation: Arc<ProjectIRAllocationState>,
        incoming: Option<Arc<ProjectIROutputRelationalProperties>>,
        set_inputs: Vec<Arc<ProjectIROutputRelationalProperties>>,
    ) -> (Arc<Self>, Arc<ProjectIROutputRelationalProperties>) {
        authority.validate();
        let allocation = &starting_allocation;
        if !Arc::ptr_eq(
            &allocation.scope,
            &authority.completion().plan.structural_stage.scope,
        ) || authority.historical_properties().is_some()
        {
            panic!(
                "ValueError: Materialization requires exact completed, not historical, input authority."
            );
        }
        let anchor = Arc::new(ProjectIRRelationAnchor {
            identity: _declaration_identity(&authority.owner()),
        });
        let node = Arc::new(ProjectIRPlanNodeOccurrence {
            r#ref: Arc::new(ProjectIRPlanNodeRef {
                scope: allocation.scope.clone(),
                position: allocation.next_plan_node_position,
            }),
            anchor: anchor.clone(),
        });
        let occurrence = Arc::new(ProjectIROutputValueOccurrence {
            r#ref: Arc::new(ProjectIROutputValueRef {
                scope: allocation.scope.clone(),
                position: allocation.next_output_value_position,
            }),
            producer: node.clone(),
            anchor: ProjectIROutputAnchor::ProjectIRRelationAnchor(anchor),
        });
        let row_shape = Arc::new(ProjectCurrentInputRowShape::new(
            authority.clone(),
            node.clone(),
        ));
        let ending_allocation = Arc::new(ProjectIRAllocationState {
            scope: allocation.scope.clone(),
            next_plan_node_position: allocation.next_plan_node_position + 1,
            next_output_value_position: allocation.next_output_value_position + 1,
            next_input_slot_position: allocation.next_input_slot_position,
            next_use_position: allocation.next_use_position,
        });
        let input = Arc::new(Self {
            occurrence,
            row_shape,
            authority: authority.clone(),
            starting_allocation: starting_allocation.clone(),
            incoming: incoming.clone(),
            set_inputs,
            node,
            ending_allocation,
            properties: OnceLock::new(),
        });
        let properties = authority.materialized_properties(ast, &input, incoming.as_ref());
        let exact = match materialized_input(&properties.output) {
            Some(output) => Arc::ptr_eq(&output, &input),
            None => false,
        };
        if !exact {
            panic!("ValueError: Materialized properties require the exact input output root.");
        }
        input
            .properties
            .set(Arc::downgrade(&properties))
            .unwrap_or_else(|_| unreachable!("a new materialized input has no properties"));
        (input, properties)
    }

    pub(crate) fn has_properties(
        &self,
        properties: &Arc<ProjectIROutputRelationalProperties>,
    ) -> bool {
        self.properties
            .get()
            .is_some_and(|original| std::ptr::eq(original.as_ptr(), Arc::as_ptr(properties)))
    }
}
impl crate::_project::project_ir_relational_properties::ProjectIRRelationalRowOutputExtension
    for ProjectCurrentMaterializedInput
{
}
impl crate::_project::project_ir_relational_properties::ProjectIRRelationalRowOutputExtensionMethods
    for ProjectCurrentMaterializedInput
{
    fn occurrence(&self) -> Arc<ProjectIROutputValueOccurrence> {
        self.occurrence.clone()
    }
    fn row_fields(&self) -> Vec<(Arc<ProjectRowField>, ProjectRowFieldNullability)> {
        self.row_shape
            .fields
            .iter()
            .map(|field| (field.evidence.clone(), field.effective_nullability))
            .collect()
    }
    fn relation(&self) -> Arc<ProjectIRRelationAnchor> {
        self.row_shape.relation.clone()
    }
}

/// `output if isinstance(output, ProjectCurrentMaterializedInput) else None`.
pub fn materialized_input(
    output: &ProjectIRRelationalRowOutput,
) -> Option<Arc<ProjectCurrentMaterializedInput>> {
    match output {
        ProjectIRRelationalRowOutput::ProjectIRRelationalRowOutputExtension(extension) => {
            let any: Arc<dyn std::any::Any + Send + Sync> = extension.clone();
            any.downcast::<ProjectCurrentMaterializedInput>().ok()
        }
        _ => None,
    }
}

/// What keeps a current binding input unavailable: the unresolved binding
/// itself, or the available completion entry of its dependency target.
#[derive(Clone)]
pub enum ProjectCurrentInputBlocker {
    Binding(Arc<ProjectRelationBindingOccurrence>),
    Entry(ProjectEffectiveOutputCompletionEntry),
}

/// py: `_project/project_current_join_inputs.py:267`
pub struct ProjectCurrentBindingInput {
    pub binding: Arc<ProjectRelationBindingOccurrence>,
    pub dependency: Option<Arc<ProjectCompletionDependency>>,
    pub authority: Option<ProjectCurrentInputAuthority>,
    pub blocker: Option<ProjectCurrentInputBlocker>,
}
impl PartialEq for ProjectCurrentBindingInput {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectCurrentBindingInput {}
impl std::hash::Hash for ProjectCurrentBindingInput {
    /// Python identity (`eq=False` or a plain class).
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectCurrentBindingInput {
    /// py: line 273
    pub fn __post_init__(&self) {
        if let Some(dependency) = &self.dependency {
            let exact = match &dependency.evidence {
                DependencyEvidence::ProjectRelationBindingOccurrence(binding) => {
                    Arc::ptr_eq(binding, &self.binding)
                }
                _ => false,
            };
            if !exact {
                panic!("ValueError: Current input dependency must retain its exact binding role.");
            }
        }
        if let Some(authority) = &self.authority {
            let exact = match &self.dependency {
                Some(dependency) => {
                    Arc::ptr_eq(&authority.owner(), &dependency.target) && self.blocker.is_none()
                }
                None => false,
            };
            if !exact {
                panic!("ValueError: Current input requires exact available producer authority.");
            }
            authority.validate();
        } else if self.blocker.is_none() {
            panic!("ValueError: Unavailable current input requires its exact blocker.");
        }
    }
    /// py: line 296
    pub fn fields(&self) -> Vec<ProjectCurrentSourceField> {
        match &self.authority {
            None => Vec::new(),
            Some(authority) => authority.fields(),
        }
    }
}

/// py: `_project/project_current_join_inputs.py:300`
pub fn require_current_input_properties(
    binding: &Arc<ProjectCurrentBindingInput>,
    properties: &Arc<ProjectIROutputRelationalProperties>,
) {
    let Some(authority) = &binding.authority else {
        panic!("ValueError: JOIN input requires exact available property authority.");
    };
    let valid = match authority.historical_properties() {
        Some(historical) => Arc::ptr_eq(properties, &historical),
        None => match materialized_input(&properties.output) {
            Some(output) => output.authority == *authority && output.has_properties(properties),
            None => false,
        },
    };
    if !valid {
        panic!("ValueError: JOIN input properties belong to a foreign or stale producer.");
    }
}

/// The `owner` of any completion entry.
fn _entry_owner(
    entry: &ProjectEffectiveOutputCompletionEntry,
) -> Arc<ProjectDeclarationOccurrence> {
    use ProjectEffectiveOutputCompletionEntry as E;
    match entry {
        E::ProjectExistingEffectiveOutput(item) => item.owner.clone(),
        E::ProjectEffectiveOutputTerminal(item) => item.owner.clone(),
        E::ProjectCompletedEffectiveOutput(item) => item.owner.clone(),
        E::ProjectCompletedSetOutput(item) => item.owner(),
        E::ProjectCompletedValuesOutput(item) => item.owner(),
        E::ProjectEffectiveOutputCompletionTerminal(item) => item.owner.clone(),
    }
}

/// The available-entry form of a concrete effective output entry.
fn _as_completion_entry(
    entry: &ProjectConcreteEffectiveOutputEntry,
) -> ProjectEffectiveOutputCompletionEntry {
    use ProjectConcreteEffectiveOutputEntry as C;
    use ProjectEffectiveOutputCompletionEntry as E;
    match entry {
        C::ProjectExistingEffectiveOutput(item) => E::ProjectExistingEffectiveOutput(item.clone()),
        C::ProjectCompletedEffectiveOutput(item) => {
            E::ProjectCompletedEffectiveOutput(item.clone())
        }
        C::ProjectCompletedSetOutput(item) => E::ProjectCompletedSetOutput(item.clone()),
        C::ProjectCompletedValuesOutput(item) => E::ProjectCompletedValuesOutput(item.clone()),
    }
}

/// py: `_project/project_current_join_inputs.py:318`
pub struct ProjectCurrentJoinInputScope {
    pub completion: Arc<ProjectCompletion>,
    pub uses: Arc<ProjectRelationshipUseSet>,
    pub ledger: Arc<ProjectRelationJoinUseLedger>,
    pub available_entries: Vec<ProjectEffectiveOutputCompletionEntry>,
    pub bindings: Vec<Arc<ProjectCurrentBindingInput>>,
}
impl PartialEq for ProjectCurrentJoinInputScope {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectCurrentJoinInputScope {}
impl std::hash::Hash for ProjectCurrentJoinInputScope {
    /// Python identity (`eq=False` or a plain class).
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectCurrentJoinInputScope {
    /// py: line 327
    pub fn __post_init__(&self) {
        if !Arc::ptr_eq(
            &self.completion.verification.root.join_regions.uses,
            &self.uses,
        ) || !self
            .uses
            .ledgers
            .iter()
            .any(|item| Arc::ptr_eq(&self.ledger, item))
        {
            panic!("ValueError: Current inputs require exact completion/use roots.");
        }
        if self.bindings.len() != self.ledger.bindings.len()
            || self
                .bindings
                .iter()
                .zip(&self.ledger.bindings)
                .any(|(item, binding)| !Arc::ptr_eq(&item.binding, binding))
        {
            panic!("ValueError: Current inputs must retain every binding occurrence in order.");
        }
        for item in &self.bindings {
            let dependency = &item.dependency;
            if let Some(dependency) = dependency
                && !self
                    .completion
                    .dependencies
                    .iter()
                    .any(|retained| Arc::ptr_eq(dependency, retained))
            {
                panic!("ValueError: Current dependency is outside the exact completion root.");
            }
            if let Some(authority) = &item.authority {
                let entry = _as_completion_entry(&authority.entry());
                if !Arc::ptr_eq(&authority.completion(), &self.completion)
                    || !self.available_entries.contains(&entry)
                {
                    panic!("ValueError: Current producer must be an exact available entry.");
                }
                for (position, member) in authority.fields().iter().enumerate() {
                    if member.field_position() != position as i64 {
                        panic!("ValueError: Current producer fields must retain source order.");
                    }
                    if let ProjectCurrentSourceField::ProjectCurrentInputField(field) = member
                        && field.authority.as_ptr() != Arc::as_ptr(authority.inner())
                    {
                        panic!("ValueError: Current input field belongs to a foreign producer.");
                    }
                }
                continue;
            }
            match &item.blocker {
                Some(ProjectCurrentInputBlocker::Binding(blocker))
                    if Arc::ptr_eq(blocker, &item.binding) =>
                {
                    if dependency.is_some() || item.binding.target.is_some() {
                        panic!(
                            "ValueError: Unresolved binding blocker cannot replace a resolved dependency."
                        );
                    }
                }
                blocker => {
                    let matches: Vec<&ProjectEffectiveOutputCompletionEntry> = match blocker {
                        Some(ProjectCurrentInputBlocker::Entry(blocker)) => self
                            .available_entries
                            .iter()
                            .filter(|entry| *entry == blocker)
                            .collect(),
                        _ => Vec::new(),
                    };
                    let exact = match dependency {
                        Some(dependency) if matches.len() == 1 => {
                            Arc::ptr_eq(&_entry_owner(matches[0]), &dependency.target)
                        }
                        _ => false,
                    };
                    if !exact {
                        panic!(
                            "ValueError: Current blocker must retain its exact dependency target."
                        );
                    }
                }
            }
        }
    }
}

/// py: `_project/project_current_join_inputs.py:391`
pub struct ProjectCurrentJoinInputFailure {
    pub scope: Arc<ProjectCurrentJoinInputScope>,
    pub blockers: Vec<ProjectCurrentInputBlocker>,
}
impl PartialEq for ProjectCurrentJoinInputFailure {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectCurrentJoinInputFailure {}
impl std::hash::Hash for ProjectCurrentJoinInputFailure {
    /// Python identity (`eq=False` or a plain class).
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectCurrentJoinInputFailure {
    /// py: line 396 (`__post_init__`)
    pub fn new(scope: Arc<ProjectCurrentJoinInputScope>) -> Self {
        let mut blockers = Vec::new();
        for item in &scope.bindings {
            if item.authority.is_none() {
                match &item.blocker {
                    Some(blocker) => blockers.push(blocker.clone()),
                    None => panic!(
                        "ValueError: Current input failure requires all exact unavailable causes."
                    ),
                }
            } else if item.binding.state == ProjectJoinUseState::Ambiguous {
                blockers.push(ProjectCurrentInputBlocker::Binding(item.binding.clone()));
            }
        }
        if blockers.is_empty() {
            panic!("ValueError: Current input failure requires all exact unavailable causes.");
        }
        Self { scope, blockers }
    }
}

/// py: `_project/project_current_join_inputs.py:414`
pub struct ProjectCurrentPreMatchInputs {
    pub scope: Arc<ProjectCurrentJoinInputScope>,
    pub r#use: Arc<ProjectNonConcreteJoinUse>,
    pub prefix: Vec<Arc<ProjectJoinCondition>>,
    /// Each scope binding's materialized properties, once its region has them:
    /// an `on` matches a completed input's keys too (PL.61 (1)).
    pub materialized: Vec<Arc<ProjectIROutputRelationalProperties>>,
    pub rows: Vec<ProjectCurrentInputRow>,
    pub blocked_bindings: Vec<Arc<ProjectRelationBindingOccurrence>>,
}
impl PartialEq for ProjectCurrentPreMatchInputs {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectCurrentPreMatchInputs {}
impl std::hash::Hash for ProjectCurrentPreMatchInputs {
    /// Python identity (`eq=False` or a plain class).
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectCurrentPreMatchInputs {
    /// py: line 421 (`__post_init__`)
    pub fn new(
        ast: &Ast,
        scope: Arc<ProjectCurrentJoinInputScope>,
        r#use: Arc<ProjectNonConcreteJoinUse>,
        prefix: Vec<Arc<ProjectJoinCondition>>,
        materialized: Vec<Arc<ProjectIROutputRelationalProperties>>,
    ) -> Self {
        if !scope
            .ledger
            .uses
            .iter()
            .any(|retained| Arc::ptr_eq(&r#use, retained))
        {
            panic!("ValueError: Pre-match inputs require exact current scope/use membership.");
        }
        let position = r#use.identity.join_position as usize;
        if !materialized.is_empty() {
            if materialized.len() != scope.bindings.len() {
                panic!("ValueError: Pre-match properties require every scope binding.");
            }
            for (item, properties) in scope.bindings.iter().zip(&materialized) {
                require_current_input_properties(item, properties);
            }
        }
        if prefix.len() != position
            || prefix
                .iter()
                .zip(&scope.ledger.uses[..position])
                .any(|(item, prior)| !Arc::ptr_eq(&item.r#use, prior))
        {
            panic!("ValueError: Pre-match prefix must retain every earlier authored condition.");
        }
        if prefix.iter().any(|item| {
            !Arc::ptr_eq(&item.root().uses, &scope.uses)
                || match &item.inputs {
                    Some(inputs) => !Arc::ptr_eq(&inputs.scope, &scope),
                    None => !item
                        .root()
                        .entries
                        .iter()
                        .any(|retained| Arc::ptr_eq(item, retained)),
                }
        }) {
            panic!("ValueError: Pre-match prefix requires exact retained condition roots.");
        }
        let inputs = &scope.bindings[..(position + 2).min(scope.bindings.len())];
        let fields: Vec<Vec<ProjectCurrentSourceField>> =
            inputs.iter().map(|item| item.fields()).collect();
        let mut nullability: HashMap<(usize, usize), ProjectRowFieldNullability> = HashMap::new();
        for (item, members) in inputs.iter().zip(&fields) {
            for member in members {
                nullability.insert(
                    (_id(&item.binding), member.id()),
                    member.effective_nullability(),
                );
            }
        }
        let mut nulling: HashMap<usize, Vec<ProjectCurrentNullingCause>> = HashMap::new();
        let mut blocked: Vec<Arc<ProjectRelationBindingOccurrence>> = inputs
            .iter()
            .filter(|item| {
                item.authority.is_none() || item.binding.state == ProjectJoinUseState::Ambiguous
            })
            .map(|item| item.binding.clone())
            .collect();
        let where_test = _HIDING_KINDS.contains(&r#use.kind(ast));
        for prior in &prefix {
            let kind = prior.r#use.kind(ast);
            // ANY tests share the outer row. A failed test still blocks a following JOIN.
            if _HIDING_KINDS.contains(&kind) && (prior.ready || where_test) {
                continue;
            }
            if !prior.ready {
                blocked.extend(
                    inputs[..inputs.len() - 1]
                        .iter()
                        .map(|item| item.binding.clone()),
                );
                break;
            }
            let target = &prior.r#use.target_binding;
            if matches!(kind, AuthoredJoinKind::Right | AuthoredJoinKind::Full) {
                let reach = (prior.r#use.identity.join_position + 1) as usize;
                for (item, members) in inputs.iter().zip(&fields).take(reach) {
                    nulling
                        .entry(_id(&item.binding))
                        .or_default()
                        .push(prior.r#use.identity.clone());
                    for member in members {
                        nullability.insert(
                            (_id(&item.binding), member.id()),
                            ProjectRowFieldNullability::Nullable,
                        );
                    }
                }
            }
            if matches!(kind, AuthoredJoinKind::Left | AuthoredJoinKind::Full) {
                nulling
                    .entry(_id(target))
                    .or_default()
                    .push(prior.r#use.identity.clone());
                for (item, members) in inputs.iter().zip(&fields) {
                    if Arc::ptr_eq(&item.binding, target) {
                        for member in members {
                            nullability.insert(
                                (_id(target), member.id()),
                                ProjectRowFieldNullability::Nullable,
                            );
                        }
                    }
                }
            } else if kind == AuthoredJoinKind::Inner {
                for proof in &prior.null_rejections {
                    let target_field = &proof.field;
                    let nulled = nulling
                        .get(&_id(&target_field.binding))
                        .is_some_and(|causes| !causes.is_empty());
                    if !nulled {
                        nullability.insert(
                            (_id(&target_field.binding), target_field.input_field.id()),
                            ProjectRowFieldNullability::NonNull,
                        );
                    }
                }
            }
        }
        let prior_uses = &scope.ledger.uses[..position];
        let mut rows = Vec::new();
        for (item, members) in inputs.iter().zip(&fields) {
            if !project_join_binding_visible(ast, &item.binding, prior_uses) {
                continue;
            }
            for member in members {
                rows.push((
                    item.binding.clone(),
                    member.clone(),
                    // Python's `nullability[...]` KeyError: a proof's field is always an input field.
                    *nullability
                        .get(&(_id(&item.binding), member.id()))
                        .expect("every input field has a nullability"),
                    nulling
                        .get(&_id(&item.binding))
                        .cloned()
                        .unwrap_or_default(),
                ));
            }
        }
        let blocked_bindings = inputs
            .iter()
            .filter(|item| {
                blocked
                    .iter()
                    .any(|value| Arc::ptr_eq(&item.binding, value))
            })
            .map(|item| item.binding.clone())
            .collect();
        Self {
            scope,
            r#use,
            prefix,
            materialized,
            rows,
            blocked_bindings,
        }
    }
}
