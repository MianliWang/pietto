//! Mirror of `pietto._project.project_query_block_ir_algebra` (`src/pietto/_project/project_query_block_ir_algebra.py`, 435 lines; Pietto 191f0eed).
//!
//! Exact semantic-to-combined JOIN correspondence in the existing IR domains. Python's
//! `id()`-keyed maps key on the shared allocation (`crate::py::PyId`); the heterogeneous
//! `object` refs are the four IR refs (`IrRef`, the verification coordinate union). Raised
//! `TypeError`/`ValueError` are `Err(PyError)`: the CLI emission route catches both.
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
use std::sync::Arc;

use pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence;
use pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult;
use pietto_project_core::_project::project_current_join_inputs::materialized_input;
use pietto_project_core::_project::project_current_joins::{
    ProjectCurrentBinaryJoin, ProjectCurrentJoinRegion,
};
use pietto_project_core::_project::project_final_outputs::{
    ProjectCompletedEffectiveOutput, ProjectFinalOutputRoot,
};
use pietto_project_core::_project::project_grain::{
    ProjectBaseGrainFactorIdentity, ProjectGrainDependencyFact, ProjectGrainDomainFactor,
    ProjectGrainFactorIdentity, ProjectGrainOriginAuthority, ProjectJoinGrainFactorIdentity,
};
use pietto_project_core::_project::project_ir::{
    _declaration_identity, ProjectIRInputSlotOccurrence, ProjectIRInputSlotRef,
    ProjectIRJoinInputUseOccurrence, ProjectIROutputAnchor, ProjectIROutputValueOccurrence,
    ProjectIROutputValueRef, ProjectIRPlanNodeOccurrence, ProjectIRPlanNodeRef,
    ProjectIRRelationAnchor, ProjectIRStructuralUseOccurrence, ProjectIRUseRef,
};
use pietto_project_core::_project::project_ir_construction::ProjectIRAllocationState;
use pietto_project_core::_project::project_ir_properties::{
    ProjectIRJoinRowOutput, ProjectIRJoinedRowField, ProjectIRJoinedRowShape,
};
use pietto_project_core::_project::project_ir_relational_properties::{
    ProjectIROutputCandidateKey, ProjectIROutputFDIndex, ProjectIROutputFieldOccurrence,
    ProjectIROutputRelationalProperties, ProjectIROutputValueClass, ProjectIROutputValueFD,
    ProjectIRProvidedIntrinsicGrain, ProjectIRRelationalRowOutput,
};
use pietto_project_core::_project::project_join_conditions::ProjectJoinCondition;
use pietto_project_core::py::ProjectJoinConditionSetOrProjectJoinConditionCompletion as OperativeConditions;
use pyvalue::PyError;

use crate::_project::project_query_block_ir::{row_output_occurrence, row_output_relation};
use crate::_project::project_query_block_ir_verification::ProjectIRQueryBlockVerificationCoordinate as IrRef;
use crate::py::{PyId, type_error, value_error, zip_strict};

/// py: `_project/project_query_block_ir_algebra.py:62`
pub type ProjectIRSemanticJoin = Arc<ProjectCurrentBinaryJoin>;

/// py: `_project/project_query_block_ir_algebra.py:64`
pub type ProjectIRSemanticJoinRegion = Arc<ProjectCurrentJoinRegion>;

/// py: `_project/project_query_block_ir_algebra.py:68`
pub struct ProjectIRJoinInputCorrespondence {
    pub source: Arc<ProjectIRJoinInputUseOccurrence>,
    pub r#use: Arc<ProjectIRJoinInputUseOccurrence>,
    pub source_properties: Arc<ProjectIROutputRelationalProperties>,
    pub producer: Option<Arc<ProjectDeclarationOccurrence>>,
}
impl PartialEq for ProjectIRJoinInputCorrespondence {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectIRJoinInputCorrespondence {}
impl std::hash::Hash for ProjectIRJoinInputCorrespondence {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_query_block_ir_algebra.py:76`
pub struct ProjectIRComposedJoin {
    pub source: ProjectIRSemanticJoin,
    pub condition: Arc<ProjectJoinCondition>,
    pub source_properties: Arc<ProjectIROutputRelationalProperties>,
    pub node: Arc<ProjectIRPlanNodeOccurrence>,
    pub inputs: Vec<Arc<ProjectIRJoinInputCorrespondence>>,
    pub output: Arc<ProjectIRJoinRowOutput>,
}
impl PartialEq for ProjectIRComposedJoin {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectIRComposedJoin {}
impl std::hash::Hash for ProjectIRComposedJoin {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectIRComposedJoin {
    /// py: line 85
    pub fn input_uses(&self) -> Vec<Arc<ProjectIRJoinInputUseOccurrence>> {
        self.inputs.iter().map(|item| item.r#use.clone()).collect()
    }
}

/// py: `_project/project_query_block_ir_algebra.py:90`
pub struct ProjectIRComposedJoinPrefix {
    pub semantic_entry: Arc<ProjectCompletedEffectiveOutput>,
    pub region: ProjectIRSemanticJoinRegion,
    pub starting_allocation: Arc<ProjectIRAllocationState>,
    pub ending_allocation: Arc<ProjectIRAllocationState>,
    pub joins: Vec<Arc<ProjectIRComposedJoin>>,
    pub final_join: Arc<ProjectIRComposedJoin>,
    pub ref_images: Vec<(IrRef, IrRef)>,
}
impl PartialEq for ProjectIRComposedJoinPrefix {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectIRComposedJoinPrefix {}
impl std::hash::Hash for ProjectIRComposedJoinPrefix {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectIRComposedJoinPrefix {
    /// py: line 100
    pub fn nodes(&self) -> Vec<Arc<ProjectIRPlanNodeOccurrence>> {
        self.joins.iter().map(|item| item.node.clone()).collect()
    }
    /// py: line 104
    pub fn outputs(&self) -> Vec<Arc<ProjectIROutputValueOccurrence>> {
        self.joins
            .iter()
            .map(|item| item.output.occurrence.clone())
            .collect()
    }
    /// py: line 108
    pub fn uses(&self) -> Vec<Arc<ProjectIRJoinInputUseOccurrence>> {
        self.joins
            .iter()
            .flat_map(|item| item.input_uses())
            .collect()
    }
    /// py: line 112
    pub fn slots(&self) -> Vec<Arc<ProjectIRInputSlotOccurrence>> {
        self.uses().into_iter().map(|u| u.slot.clone()).collect()
    }
}

fn structural_use_ref(item: &ProjectIRStructuralUseOccurrence) -> Arc<ProjectIRUseRef> {
    match item {
        ProjectIRStructuralUseOccurrence::ProjectIRUseOccurrence(u) => u.r#ref.clone(),
        ProjectIRStructuralUseOccurrence::ProjectIROperatorFlowUseOccurrence(u) => u.r#ref.clone(),
    }
}

/// py: `_project/project_query_block_ir_algebra.py:116`
pub fn _historical_refs(completed: &Arc<ProjectConcreteCompletedSemanticResult>) -> Vec<IrRef> {
    let plan = &completed
        .verification
        .root
        .evaluation
        .project_plan
        .structural_stage;
    let nodes = plan
        .nodes
        .iter()
        .map(|n| IrRef::ProjectIRPlanNodeRef(n.r#ref.clone()));
    let outputs = plan
        .outputs
        .iter()
        .map(|o| IrRef::ProjectIROutputValueRef(o.r#ref.clone()));
    let slots = plan
        .input_slots
        .iter()
        .map(|s| IrRef::ProjectIRInputSlotRef(s.r#ref.clone()));
    let uses = plan
        .uses
        .iter()
        .map(|u| IrRef::ProjectIRUseRef(structural_use_ref(u)));
    nodes.chain(outputs).chain(slots).chain(uses).collect()
}

/// py: `_project/project_query_block_ir_algebra.py:127`
pub fn _mapped_ref(
    original: &IrRef,
    images: &HashMap<usize, IrRef>,
    historical: &[IrRef],
) -> Result<IrRef, PyError> {
    if let Some(result) = images.get(&original.py_id()) {
        return Ok(result.clone());
    }
    if historical
        .iter()
        .any(|item| item.py_id() == original.py_id())
    {
        return Ok(original.clone());
    }
    Err(value_error(
        "Composed provenance has no exact source-to-combined image.",
    ))
}

/// `cast(ProjectIRPlanNodeRef, ...)`: an image of another kind fails the consumer's exact-type
/// check (Python carries the wrong object on until that check).
fn node_ref(value: IrRef) -> Result<Arc<ProjectIRPlanNodeRef>, PyError> {
    match value {
        IrRef::ProjectIRPlanNodeRef(r) => Ok(r),
        _ => Err(type_error("Composed image is not a plan-node ref.")),
    }
}

/// `cast(ProjectIRUseRef, ...)`.
fn use_ref(value: IrRef) -> Result<Arc<ProjectIRUseRef>, PyError> {
    match value {
        IrRef::ProjectIRUseRef(r) => Ok(r),
        _ => Err(type_error("Composed image is not a use ref.")),
    }
}

/// py: `_project/project_query_block_ir_algebra.py:138`
///
/// Remap retained rows/uses; never invoke semantic JOIN construction.
pub fn build_project_ir_join_prefix(
    completed: &Arc<ProjectConcreteCompletedSemanticResult>,
    entry: &Arc<ProjectCompletedEffectiveOutput>,
    region: &ProjectIRSemanticJoinRegion,
    active: &HashMap<usize, ProjectIRRelationalRowOutput>,
    allocation: &Arc<ProjectIRAllocationState>,
    previous: &[Arc<ProjectIRComposedJoinPrefix>],
) -> Result<Arc<ProjectIRComposedJoinPrefix>, PyError> {
    let mut images: HashMap<usize, IrRef> = previous
        .iter()
        .flat_map(|prefix| prefix.ref_images.iter())
        .map(|(source, target)| (source.py_id(), target.clone()))
        .collect();
    let historical = _historical_refs(completed);
    let mut row_images: HashMap<usize, ProjectIRRelationalRowOutput> = HashMap::new();
    let mut use_images: HashMap<usize, Arc<ProjectIRJoinInputUseOccurrence>> = previous
        .iter()
        .flat_map(|prefix| prefix.joins.iter())
        .flat_map(|join| join.inputs.iter())
        .map(|item| (item.source.py_id(), item.r#use.clone()))
        .collect();
    let mut current = allocation.clone();
    let mut built: Vec<Arc<ProjectIRComposedJoin>> = Vec::new();
    let mut own_images: Vec<(IrRef, IrRef)> = Vec::new();
    let mut final_join: Option<Arc<ProjectIRComposedJoin>> = None;
    let condition_entries = match &completed.effective_outputs.operative_conditions {
        None => {
            return Err(value_error(
                "Composed JOIN requires retained operative conditions.",
            ));
        }
        Some(OperativeConditions::ProjectJoinConditionSet(set)) => &set.entries,
        Some(OperativeConditions::ProjectJoinConditionCompletion(set)) => &set.entries,
    };
    let ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(root) = &entry.root else {
        return Err(type_error(
            "Composed JOIN prefix requires a joined semantic tail.",
        ));
    };
    // `input_filter.joined_semantics` is its preservation witness's object (`__post_init__`
    // enforces the identity); the skeleton does not carry the `init=False` field.
    let final_source = root
        .window_stage
        .input_aggregation
        .input_filter
        .preservation
        .joined_semantics
        .final_output();
    for original in &region.joins {
        let matches: Vec<&Arc<ProjectJoinCondition>> = condition_entries
            .iter()
            .filter(|c| {
                Arc::ptr_eq(&c.ledger, &region.ledger) && Arc::ptr_eq(&c.r#use, &original.r#use)
            })
            .collect();
        if matches.len() != 1 {
            return Err(value_error(
                "Composed JOIN requires its exact operative condition.",
            ));
        }
        let condition = matches[0].clone();
        let source_results: Vec<Arc<ProjectIROutputRelationalProperties>> = region
            .join_properties
            .iter()
            .filter(|p| std::ptr::eq(p.join.as_ptr(), Arc::as_ptr(original)))
            .map(|p| p.relational.clone())
            .collect();
        if source_results.len() != 1 {
            return Err(value_error(
                "Composed JOIN requires its exact semantic property result.",
            ));
        }
        let node = Arc::new(ProjectIRPlanNodeOccurrence {
            r#ref: Arc::new(ProjectIRPlanNodeRef {
                scope: allocation.scope.clone(),
                position: current.next_plan_node_position,
            }),
            anchor: Arc::new(ProjectIRRelationAnchor {
                identity: _declaration_identity(&entry.owner),
            }),
        });
        let mut local_images: Vec<(IrRef, IrRef)> = vec![(
            IrRef::ProjectIRPlanNodeRef(original.node.r#ref.clone()),
            IrRef::ProjectIRPlanNodeRef(node.r#ref.clone()),
        )];
        let mut inputs: Vec<Arc<ProjectIRJoinInputCorrespondence>> = Vec::new();
        let sources = [&original.left_input, &original.right_input];
        for (ordinal, (old_use, source)) in zip_strict(&original.input_uses, &sources)?
            .into_iter()
            .enumerate()
        {
            let ordinal = ordinal as i64;
            let mut producer: Option<Arc<ProjectDeclarationOccurrence>> = None;
            let mut incoming = row_images.get(&source.output.py_id()).cloned();
            if incoming.is_none() {
                let owner = if let Some(materialized) = materialized_input(&source.output) {
                    let authority = &materialized.authority;
                    let authority_entry = authority.entry().py_id();
                    if !completed
                        .effective_outputs
                        .entries
                        .iter()
                        .any(|retained| retained.py_id() == authority_entry)
                    {
                        return Err(value_error(
                            "Composed input cannot use a foreign completed entry.",
                        ));
                    }
                    authority.owner()
                } else {
                    let relation = row_output_relation(&source.output);
                    let owners: Vec<&Arc<ProjectDeclarationOccurrence>> = completed
                        .effective_outputs
                        .owners
                        .iter()
                        .filter(|owner| {
                            relation
                                .as_ref()
                                .is_some_and(|r| *_declaration_identity(owner) == *r.identity)
                        })
                        .collect();
                    let occurrence = row_output_occurrence(&source.output);
                    let outputs = &completed
                        .verification
                        .root
                        .evaluation
                        .project_plan
                        .structural_stage
                        .outputs;
                    if owners.len() != 1
                        || !outputs
                            .iter()
                            .any(|o| occurrence.as_ref().is_some_and(|x| Arc::ptr_eq(x, o)))
                    {
                        return Err(value_error(
                            "Composed input requires its exact historical producer.",
                        ));
                    }
                    owners[0].clone()
                };
                incoming = active.get(&owner.py_id()).cloned();
                producer = Some(owner);
            }
            let Some(incoming) = incoming else {
                return Err(value_error(
                    "Composed input requires an explicit available active output.",
                ));
            };
            let Some(incoming_occurrence) = row_output_occurrence(&incoming) else {
                return Err(type_error(
                    "Composed input requires an exact output occurrence.",
                ));
            };
            let slot = Arc::new(ProjectIRInputSlotOccurrence {
                r#ref: Arc::new(ProjectIRInputSlotRef {
                    scope: allocation.scope.clone(),
                    position: current.next_input_slot_position + ordinal,
                }),
                consumer: node.clone(),
                input_ordinal: ordinal,
            });
            let r#use = Arc::new(ProjectIRJoinInputUseOccurrence {
                r#ref: Arc::new(ProjectIRUseRef {
                    scope: allocation.scope.clone(),
                    position: current.next_use_position + ordinal,
                }),
                output: incoming_occurrence,
                slot: slot.clone(),
            });
            inputs.push(Arc::new(ProjectIRJoinInputCorrespondence {
                source: old_use.clone(),
                r#use: r#use.clone(),
                source_properties: (*source).clone(),
                producer,
            }));
            use_images.insert(old_use.py_id(), r#use.clone());
            local_images.push((
                IrRef::ProjectIRUseRef(old_use.r#ref.clone()),
                IrRef::ProjectIRUseRef(r#use.r#ref.clone()),
            ));
            local_images.push((
                IrRef::ProjectIRInputSlotRef(old_use.slot.r#ref.clone()),
                IrRef::ProjectIRInputSlotRef(slot.r#ref.clone()),
            ));
        }
        images.extend(
            local_images
                .iter()
                .map(|(source, target)| (source.py_id(), target.clone())),
        );
        let mut fields: Vec<Arc<ProjectIRJoinedRowField>> = Vec::new();
        for old_field in &original.output.row_shape.fields {
            let Some(introduction) = use_images.get(&old_field.introduction_use.py_id()) else {
                return Err(value_error(
                    "Composed field lost its introduction-use image.",
                ));
            };
            let nulling_joins = old_field
                .nulling_joins
                .iter()
                .map(|r| {
                    let image = _mapped_ref(
                        &IrRef::ProjectIRPlanNodeRef(r.clone()),
                        &images,
                        &historical,
                    )?;
                    node_ref(image)
                })
                .collect::<Result<Vec<_>, _>>()?;
            let field = ProjectIRJoinedRowField {
                field_position: old_field.field_position,
                evidence: old_field.evidence.clone(),
                introduction_use: introduction.clone(),
                nulling_joins,
                effective_nullability: old_field.effective_nullability,
            };
            field.__post_init__();
            fields.push(Arc::new(field));
        }
        let occurrence = Arc::new(ProjectIROutputValueOccurrence {
            r#ref: Arc::new(ProjectIROutputValueRef {
                scope: allocation.scope.clone(),
                position: current.next_output_value_position,
            }),
            producer: node.clone(),
            anchor: ProjectIROutputAnchor::ProjectIRRelationAnchor(node.anchor.clone()),
        });
        let row_shape = ProjectIRJoinedRowShape {
            relation: node.anchor.clone(),
            producer: node.clone(),
            fields,
        };
        row_shape.__post_init__();
        let output = ProjectIRJoinRowOutput {
            occurrence: occurrence.clone(),
            row_shape: Arc::new(row_shape),
        };
        output.__post_init__();
        let output = Arc::new(output);
        let old_ref = IrRef::ProjectIROutputValueRef(original.output.occurrence.r#ref.clone());
        let new_ref = IrRef::ProjectIROutputValueRef(occurrence.r#ref.clone());
        local_images.push((old_ref.clone(), new_ref.clone()));
        images.insert(old_ref.py_id(), new_ref);
        own_images.extend(local_images);
        let joined = Arc::new(ProjectIRComposedJoin {
            source: original.clone(),
            condition,
            source_properties: source_results[0].clone(),
            node,
            inputs,
            output: output.clone(),
        });
        built.push(joined.clone());
        row_images.insert(
            original.output.py_id(),
            ProjectIRRelationalRowOutput::ProjectIRJoinRowOutput(output),
        );
        if Arc::ptr_eq(&original.output, &final_source) {
            final_join = Some(joined);
        }
        current = Arc::new(ProjectIRAllocationState {
            scope: allocation.scope.clone(),
            next_plan_node_position: current.next_plan_node_position + 1,
            next_output_value_position: current.next_output_value_position + 1,
            next_input_slot_position: current.next_input_slot_position + 2,
            next_use_position: current.next_use_position + 2,
        });
    }
    let Some(final_join) = final_join else {
        return Err(value_error(
            "Composed prefix requires the explicit semantic final JOIN output.",
        ));
    };
    Ok(Arc::new(ProjectIRComposedJoinPrefix {
        semantic_entry: entry.clone(),
        region: region.clone(),
        starting_allocation: allocation.clone(),
        ending_allocation: current,
        joins: built,
        final_join,
        ref_images: own_images,
    }))
}

/// py: `_project/project_query_block_ir_algebra.py:330`
///
/// Image one JOIN input's historical factors, and the base and source factors nested in them,
/// to the factors of the input's active producer.
pub fn input_factor_images(
    old: &[Arc<ProjectGrainDomainFactor>],
    new: &[Arc<ProjectGrainDomainFactor>],
) -> Result<HashMap<usize, ProjectGrainFactorIdentity>, PyError> {
    let mut images: HashMap<usize, ProjectGrainFactorIdentity> = HashMap::new();
    let mut pending: Vec<(ProjectGrainFactorIdentity, ProjectGrainFactorIdentity)> =
        zip_strict(old, new)?
            .into_iter()
            .map(|(a, b)| (a.identity.clone(), b.identity.clone()))
            .collect();
    while let Some((before, after)) = pending.pop() {
        images.insert(before.py_id(), after.clone());
        if let (
            ProjectGrainFactorIdentity::ProjectJoinGrainFactorIdentity(before),
            ProjectGrainFactorIdentity::ProjectJoinGrainFactorIdentity(after),
        ) = (&before, &after)
        {
            pending.push((base_identity(&before.base), base_identity(&after.base)));
            if let (Some(b), Some(a)) = (&before.source_factor, &after.source_factor) {
                pending.push((
                    ProjectGrainFactorIdentity::ProjectJoinGrainFactorIdentity(b.clone()),
                    ProjectGrainFactorIdentity::ProjectJoinGrainFactorIdentity(a.clone()),
                ));
            }
        }
    }
    Ok(images)
}

/// A base factor as the factor union (the same object).
pub(crate) fn base_identity(base: &ProjectBaseGrainFactorIdentity) -> ProjectGrainFactorIdentity {
    use ProjectBaseGrainFactorIdentity as B;
    use ProjectGrainFactorIdentity as F;
    match base {
        B::ProjectSourceGrainFactorIdentity(x) => F::ProjectSourceGrainFactorIdentity(x.clone()),
        B::ProjectGroupedGrainFactorIdentity(x) => F::ProjectGroupedGrainFactorIdentity(x.clone()),
        B::ProjectDistinctGrainFactorIdentity(x) => {
            F::ProjectDistinctGrainFactorIdentity(x.clone())
        }
        B::ProjectSetGrainFactorIdentity(x) => F::ProjectSetGrainFactorIdentity(x.clone()),
    }
}

/// `cast(ProjectBaseGrainFactorIdentity, ...)`: a non-base image fails the JOIN factor's
/// exact-type check.
fn as_base(
    identity: ProjectGrainFactorIdentity,
) -> Result<ProjectBaseGrainFactorIdentity, PyError> {
    use ProjectBaseGrainFactorIdentity as B;
    use ProjectGrainFactorIdentity as F;
    Ok(match identity {
        F::ProjectSourceGrainFactorIdentity(x) => B::ProjectSourceGrainFactorIdentity(x),
        F::ProjectGroupedGrainFactorIdentity(x) => B::ProjectGroupedGrainFactorIdentity(x),
        F::ProjectDistinctGrainFactorIdentity(x) => B::ProjectDistinctGrainFactorIdentity(x),
        F::ProjectSetGrainFactorIdentity(x) => B::ProjectSetGrainFactorIdentity(x),
        _ => return Err(type_error("JOIN grain factor requires a base factor.")),
    })
}

/// The nested `factor()` closure of `image_project_ir_join_properties`.
struct FactorImager<'a> {
    ref_images: &'a HashMap<usize, IrRef>,
    historical: &'a [IrRef],
    factor_images: &'a mut HashMap<usize, ProjectGrainFactorIdentity>,
    input_images: &'a HashMap<usize, HashMap<usize, ProjectGrainFactorIdentity>>,
}

impl FactorImager<'_> {
    fn factor(
        &mut self,
        identity: &ProjectGrainFactorIdentity,
        scope: Option<&HashMap<usize, ProjectGrainFactorIdentity>>,
    ) -> Result<ProjectGrainFactorIdentity, PyError> {
        let key = identity.py_id();
        let known = scope
            .and_then(|s| s.get(&key))
            .or_else(|| self.factor_images.get(&key));
        if let Some(known) = known {
            return Ok(known.clone());
        }
        let result = match identity {
            ProjectGrainFactorIdentity::ProjectJoinGrainFactorIdentity(join) => {
                let input_images = self.input_images;
                let inner = input_images.get(&join.introduction_use.py_id());
                let base = as_base(self.factor(&base_identity(&join.base), inner)?)?;
                let introduction_use = use_ref(_mapped_ref(
                    &IrRef::ProjectIRUseRef(join.introduction_use.clone()),
                    self.ref_images,
                    self.historical,
                )?)?;
                let nulling_joins = join
                    .nulling_joins
                    .iter()
                    .map(|r| {
                        let image = _mapped_ref(
                            &IrRef::ProjectIRPlanNodeRef(r.clone()),
                            self.ref_images,
                            self.historical,
                        )?;
                        node_ref(image)
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                let source_factor = match &join.source_factor {
                    None => None,
                    Some(source) => {
                        let source = ProjectGrainFactorIdentity::ProjectJoinGrainFactorIdentity(
                            source.clone(),
                        );
                        match self.factor(&source, inner)? {
                            ProjectGrainFactorIdentity::ProjectJoinGrainFactorIdentity(x) => {
                                Some(x)
                            }
                            _ => {
                                return Err(type_error(
                                    "JOIN grain source factor requires a JOIN factor.",
                                ));
                            }
                        }
                    }
                };
                let imaged = ProjectJoinGrainFactorIdentity {
                    base,
                    introduction_use,
                    nulling_joins,
                    source_factor,
                    kind: join.kind,
                };
                imaged.__post_init__();
                ProjectGrainFactorIdentity::ProjectJoinGrainFactorIdentity(Arc::new(imaged))
            }
            ProjectGrainFactorIdentity::ProjectGroupedGrainFactorIdentity(grouped) => {
                if !self
                    .historical
                    .iter()
                    .any(|r| r.py_id() == grouped.operator.py_id())
                {
                    return Err(value_error(
                        "Composed grouped input requires its active factor image.",
                    ));
                }
                identity.clone()
            }
            _ => identity.clone(),
        };
        self.factor_images.insert(key, result.clone());
        Ok(result)
    }
}

/// The field/key/FD kernels of `project_ir_relational_properties` over one JOIN output:
/// `_field_occurrences`, `_preserving_classes`, `_image_keys_and_fds(support=source)` and
/// `_compile_output_fd_index`.
fn join_kernels(
    source: &Arc<ProjectIROutputRelationalProperties>,
    output: &ProjectIRRelationalRowOutput,
) -> (
    Vec<Arc<ProjectIROutputFieldOccurrence>>,
    Vec<Arc<ProjectIROutputValueClass>>,
    Vec<Arc<ProjectIROutputCandidateKey>>,
    Vec<Arc<ProjectIROutputValueFD>>,
    Arc<ProjectIROutputFDIndex>,
) {
    use pietto_project_core::_project::project_ir_relational_properties::{
        _compile_output_fd_index, _field_occurrences, _image_keys_and_fds, _preserving_classes,
    };
    let fields = _field_occurrences(output);
    let (classes, images) = _preserving_classes(source, output, &fields);
    let (keys, fds) = _image_keys_and_fds(
        source,
        output,
        &classes,
        &images,
        Some(pietto_project_core::py::Witness::of(source)),
        false,
    );
    let fd_index = _compile_output_fd_index(output, &classes, &fds);
    (fields, classes, keys, fds, fd_index)
}

/// py: `_project/project_query_block_ir_algebra.py:351`
///
/// Use existing field/key/FD kernels and mechanically image grain coordinates. A factor that a
/// JOIN introduces at an input images its base and source factor through that input's own
/// producer: two inputs may share one historical factor that their producers no longer share.
pub fn image_project_ir_join_properties(
    source: &Arc<ProjectIROutputRelationalProperties>,
    output: &Arc<ProjectIRJoinRowOutput>,
    origins: &Arc<dyn ProjectGrainOriginAuthority>,
    ref_images: &HashMap<usize, IrRef>,
    historical: &[IrRef],
    factor_images: &mut HashMap<usize, ProjectGrainFactorIdentity>,
    input_images: &HashMap<usize, HashMap<usize, ProjectGrainFactorIdentity>>,
) -> Result<Arc<ProjectIROutputRelationalProperties>, PyError> {
    let row_output = ProjectIRRelationalRowOutput::ProjectIRJoinRowOutput(output.clone());
    let (fields, classes, keys, fds, fd_index) = join_kernels(source, &row_output);
    let old = &source.grain;
    let mut imager = FactorImager {
        ref_images,
        historical,
        factor_images,
        input_images,
    };
    let factors = old
        .factors
        .iter()
        .map(|f| {
            Ok(Arc::new(ProjectGrainDomainFactor {
                identity: imager.factor(&f.identity, None)?,
            }))
        })
        .collect::<Result<Vec<_>, PyError>>()?;
    let active = old
        .active
        .iter()
        .map(|f| imager.factor(f, None))
        .collect::<Result<Vec<_>, PyError>>()?;
    let mut dependencies = Vec::new();
    for d in &old.dependencies {
        let determinants = d
            .determinants
            .iter()
            .map(|f| imager.factor(f, None))
            .collect::<Result<Vec<_>, PyError>>()?;
        let dependents = d
            .dependents
            .iter()
            .map(|f| imager.factor(f, None))
            .collect::<Result<Vec<_>, PyError>>()?;
        dependencies.push(Arc::new(ProjectGrainDependencyFact {
            determinants,
            dependents,
        }));
    }
    let grain = ProjectIRProvidedIntrinsicGrain {
        output: row_output.clone(),
        state: old.state,
        factors,
        active,
        dependencies,
        origin_set: origins.clone(),
        witness: pietto_project_core::py::Witness::of(source),
    };
    grain.__post_init__();
    let properties = ProjectIROutputRelationalProperties {
        output: row_output,
        fields,
        value_classes: classes,
        keys,
        fds,
        fd_index,
        grain: Arc::new(grain),
    };
    properties.__post_init__();
    Ok(Arc::new(properties))
}
