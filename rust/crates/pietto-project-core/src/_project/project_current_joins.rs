#![deny(clippy::unwrap_used)]
//! Mirror of `pietto._project.project_current_joins` (`src/pietto/_project/project_current_joins.py`, 1123 lines; Pietto 191f0eed).
//!
//! Current direct-binary rows from exact authored facts, outside combined IR.
//! `raise ValueError(msg)` on an invariant is `panic!("ValueError: msg")`.
//! The current region owns its JOINs and their properties. The links between
//! them are weak because a key or FD can name its own JOIN as a witness.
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
#![allow(clippy::mutable_key_type)] // value classes hash by identity, as in Python

use std::collections::HashSet;
use std::sync::{Arc, OnceLock, Weak};

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Ast, AuthoredJoinKind};
use pietto_project_base::_project::project_compiled_schema::{
    _carried, Address, Record, Records, Value, at, predicate_equalities,
};

use crate::_project::model::ProjectRowFieldNullability;
use crate::_project::project_current_join_inputs::{
    ProjectCurrentJoinInputScope, ProjectCurrentSourceField, require_current_input_properties,
};
use crate::_project::project_grain::{
    ProjectCompositeGrainOriginAuthority, ProjectGrainBasisState, ProjectGrainFactorIdentity,
    ProjectGrainOriginAuthority,
};
use crate::_project::project_ir::{
    ProjectIRInputSlotOccurrence, ProjectIRInputSlotRef, ProjectIRJoinInputUseOccurrence,
    ProjectIROutputAnchor, ProjectIROutputValueOccurrence, ProjectIROutputValueRef,
    ProjectIRPlanNodeOccurrence, ProjectIRPlanNodeRef, ProjectIRRelationAnchor, ProjectIRUseRef,
};
use crate::_project::project_ir_construction::ProjectIRAllocationState;
use crate::_project::project_ir_joins::{
    _all_non_null, _classes_for_output, _grain, _image_fd, _image_key, _introduction_use,
    _is_join_factor, _ordered_classes, _universe_positions, JoinNodeRef, JoinUseRef,
    ProjectIRJoinUnavailableProperty,
};
use crate::_project::project_ir_properties::{
    ProjectIRJoinRowOutput, ProjectIRJoinedRowField, ProjectIRJoinedRowShape,
    ProjectIRProvidedNullExtension, ProjectIRProvidedPropertySlot,
};
use crate::_project::project_ir_relational_properties::{
    _compile_output_fd_index, _field_occurrences, _frontier, _key_fds, JOIN_ALTERNATIVE_PAIRS,
    OutputDependencies, ProjectIROutputCandidateKey, ProjectIROutputRelationalProperties,
    ProjectIROutputValueClass, ProjectIROutputValueFD, ProjectIRProvidedIntrinsicGrain,
    ProjectIRRelationalRowOutput, ProjectIRSupport, ProjectOutputFDs,
};
use crate::_project::project_join_conditions::{
    ProjectJoinCondition, ProjectJoinConditionSet, resolved_matching_keys,
};
use crate::_project::project_relationship_uses::{
    ProjectNonConcreteJoinUse, ProjectRelationBindingOccurrence, ProjectRelationJoinUseLedger,
};
use crate::_project::project_row_keys::ProjectRowUniquenessStrength;
use crate::moved::_project::project_query_block_ir::CompiledIRReference;
use crate::py::{ProjectIRProvidedNullExtensionOrProjectIRJoinUnavailableProperty, Witness};

type ValueClass = Arc<ProjectIROutputValueClass>;
type Properties = Arc<ProjectIROutputRelationalProperties>;

/// py: `_project/project_current_joins.py:75`
pub type ProjectCurrentFieldInput = (
    Option<Arc<ProjectRelationBindingOccurrence>>,
    ProjectCurrentSourceField,
);

/// `is` over two field-input tuples (Python compares the retained tuple itself).
fn same_inputs(a: &[ProjectCurrentFieldInput], b: &[ProjectCurrentFieldInput]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|((ab, af), (bb, bf))| {
            af == bf
                && match (ab, bb) {
                    (None, None) => true,
                    (Some(x), Some(y)) => Arc::ptr_eq(x, y),
                    _ => false,
                }
        })
}

fn ptr_id<T>(value: &Arc<T>) -> usize {
    Arc::as_ptr(value) as *const () as usize
}

/// py: `_project/project_current_joins.py:81`
pub struct ProjectCurrentJoinGrainWitness {
    pub condition: Arc<ProjectJoinCondition>,
    pub left: Arc<ProjectIRProvidedIntrinsicGrain>,
    pub right: Arc<ProjectIRProvidedIntrinsicGrain>,
}
impl PartialEq for ProjectCurrentJoinGrainWitness {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectCurrentJoinGrainWitness {}
impl std::hash::Hash for ProjectCurrentJoinGrainWitness {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_current_joins.py:88`
pub struct _CurrentPrefix {
    pub condition: Arc<ProjectJoinCondition>,
    pub join: Arc<ProjectCurrentBinaryJoin>,
    pub properties: Arc<ProjectCurrentJoinProperties>,
    pub origins: Vec<ProjectCurrentFieldInput>,
    pub allocation: Arc<ProjectIRAllocationState>,
}
impl PartialEq for _CurrentPrefix {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for _CurrentPrefix {}
impl std::hash::Hash for _CurrentPrefix {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl _CurrentPrefix {
    /// py: line 95 (`__post_init__`)
    pub fn new(
        condition: Arc<ProjectJoinCondition>,
        join: Arc<ProjectCurrentBinaryJoin>,
        properties: Arc<ProjectCurrentJoinProperties>,
        origins: Vec<ProjectCurrentFieldInput>,
        allocation: Arc<ProjectIRAllocationState>,
    ) -> Arc<Self> {
        let output = &join.output;
        if !Arc::ptr_eq(&properties.join(), &join)
            || !properties.relational.output.is(
                &ProjectIRRelationalRowOutput::ProjectIRJoinRowOutput(output.clone()),
            )
            || join.r#use.clause != condition.r#use.clause
            || origins.len() != output.row_shape.fields.len()
        {
            panic!("ValueError: Current prefix requires exact previous operator and field roots.");
        }
        if !same_inputs(&origins, &join.field_inputs) {
            panic!("ValueError: Current prefix must retain exact output field-role authority.");
        }
        let last =
            |items: &[Arc<ProjectIRInputSlotOccurrence>]| items[items.len() - 1].r#ref.position;
        if !Arc::ptr_eq(&allocation.scope, &join.node.r#ref.scope)
            || allocation.next_plan_node_position != join.node.r#ref.position + 1
            || allocation.next_output_value_position != output.occurrence.r#ref.position + 1
            || allocation.next_input_slot_position != last(&join.input_slots) + 1
            || allocation.next_use_position
                != join.input_uses[join.input_uses.len() - 1].r#ref.position + 1
        {
            panic!("ValueError: Current prefix allocation must follow its exact last operator.");
        }
        if output
            .row_shape
            .fields
            .iter()
            .zip(&origins)
            .any(|(field, (_, origin))| !Arc::ptr_eq(&field.evidence, &origin.evidence()))
        {
            panic!("ValueError: Current prefix must retain every exact input-field image.");
        }
        Arc::new(Self {
            condition,
            join,
            properties,
            origins,
            allocation,
        })
    }
}

/// py: `_project/project_current_joins.py:135`
pub struct ProjectCurrentBinaryJoin {
    pub condition: Arc<ProjectJoinCondition>,
    pub left_input: Properties,
    pub right_input: Properties,
    pub left_fields: Vec<ProjectCurrentFieldInput>,
    pub starting_allocation: Arc<ProjectIRAllocationState>,
    pub prefix: Option<Arc<_CurrentPrefix>>,
    pub input_scope: Option<Arc<ProjectCurrentJoinInputScope>>,
    pub r#use: Arc<ProjectNonConcreteJoinUse>,
    pub kind: AuthoredJoinKind,
    pub node: Arc<ProjectIRPlanNodeOccurrence>,
    pub input_slots: Vec<Arc<ProjectIRInputSlotOccurrence>>,
    pub input_uses: Vec<Arc<ProjectIRJoinInputUseOccurrence>>,
    pub output: Arc<ProjectIRJoinRowOutput>,
    pub field_inputs: Vec<ProjectCurrentFieldInput>,
    /// The verifier checks this identity against the region's retained pair.
    /// A JOIN witness can outlive that region and must not retain its proofs.
    pub properties: OnceLock<Weak<ProjectCurrentJoinProperties>>,
    pub ending_allocation: Arc<ProjectIRAllocationState>,
}
impl PartialEq for ProjectCurrentBinaryJoin {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectCurrentBinaryJoin {}
impl std::hash::Hash for ProjectCurrentBinaryJoin {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectCurrentBinaryJoin {
    /// py: line 153 (`__post_init__`)
    pub fn new(
        ast: &Ast,
        condition: Arc<ProjectJoinCondition>,
        left_input: Properties,
        right_input: Properties,
        left_fields: Vec<ProjectCurrentFieldInput>,
        starting_allocation: Arc<ProjectIRAllocationState>,
        prefix: Option<Arc<_CurrentPrefix>>,
        input_scope: Option<Arc<ProjectCurrentJoinInputScope>>,
    ) -> (Arc<Self>, Arc<ProjectCurrentJoinProperties>) {
        if !condition.ready {
            panic!("ValueError: Current binary JOIN requires exact ready authority.");
        }
        let kind = condition.r#use.kind(ast);
        let valid_mode = (kind == AuthoredJoinKind::Cross
            && condition.mode == "M5"
            && condition.expression.is_none()
            && condition.scope.is_none())
            || (kind != AuthoredJoinKind::Cross && condition.mode == "M3");
        if !valid_mode {
            panic!("ValueError: Current binary JOIN kind/mode is not supported here.");
        }
        let same_scope = |a: Option<&Arc<ProjectCurrentJoinInputScope>>| match (a, &input_scope) {
            (None, None) => true,
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            _ => false,
        };
        match &prefix {
            None => {
                if condition.r#use.identity.join_position != 0 {
                    panic!("ValueError: Current first JOIN must retain its exact named input.");
                }
                match &input_scope {
                    None => {
                        if !condition.environment.bindings[0]
                            .output
                            .as_ref()
                            .is_some_and(|output| Arc::ptr_eq(output, &left_input))
                        {
                            panic!(
                                "ValueError: Current first JOIN lost its exact historical input."
                            );
                        }
                    }
                    Some(scope) => {
                        require_current_input_properties(&scope.bindings[0], &left_input)
                    }
                }
            }
            Some(prefix) => {
                if !Weak::ptr_eq(&prefix.condition.root, &condition.root)
                    || !Arc::ptr_eq(&prefix.condition.r#use.owner, &condition.r#use.owner)
                    || prefix.condition.r#use.identity.join_position + 1
                        != condition.r#use.identity.join_position
                    || !Arc::ptr_eq(&left_input, &prefix.properties.relational)
                    || !same_inputs(&left_fields, &prefix.origins)
                    || !Arc::ptr_eq(&starting_allocation, &prefix.allocation)
                    || prefix
                        .condition
                        .inputs
                        .as_ref()
                        .is_some_and(|inputs| !same_scope(Some(&inputs.scope)))
                {
                    panic!(
                        "ValueError: Current JOIN prefix must retain exact prior operation authority."
                    );
                }
            }
        }
        let right_fields: Vec<ProjectCurrentSourceField> = match &input_scope {
            None => {
                if !condition
                    .r#use
                    .target_binding
                    .output
                    .as_ref()
                    .is_some_and(|output| Arc::ptr_eq(output, &right_input))
                {
                    panic!("ValueError: Current right input lost its historical output.");
                }
                right_input
                    .fields
                    .iter()
                    .cloned()
                    .map(ProjectCurrentSourceField::ProjectIROutputFieldOccurrence)
                    .collect()
            }
            Some(scope) => {
                if !Arc::ptr_eq(&scope.ledger, &condition.ledger)
                    || !Arc::ptr_eq(&scope.uses, &condition.root().uses)
                    || condition
                        .inputs
                        .as_ref()
                        .is_some_and(|inputs| !Arc::ptr_eq(&inputs.scope, scope))
                {
                    panic!(
                        "ValueError: Current binary condition must retain its exact input scope."
                    );
                }
                let right_binding =
                    &scope.bindings[(condition.r#use.identity.join_position + 1) as usize];
                require_current_input_properties(right_binding, &right_input);
                right_binding.fields()
            }
        };
        if left_fields.len() != left_input.fields.len() {
            panic!("ValueError: Current JOIN requires exact pre-match input membership.");
        }
        let environment = &condition.environment;
        for ((binding, original), current) in left_fields.iter().zip(&left_input.fields) {
            let Some(binding) = binding else {
                let ProjectCurrentSourceField::ProjectIROutputFieldOccurrence(original) = original
                else {
                    panic!(
                        "ValueError: Hidden prefix field requires exact structural input provenance."
                    );
                };
                let ProjectIRRelationalRowOutput::ProjectIRJoinRowOutput(left_output) =
                    &left_input.output
                else {
                    panic!(
                        "ValueError: Hidden prefix field requires exact structural input provenance."
                    );
                };
                if prefix.is_none()
                    || !Arc::ptr_eq(&current.evidence, &original.evidence)
                    || !Arc::ptr_eq(
                        &left_output.row_shape.fields[current.field_position as usize]
                            .introduction_use
                            .output,
                        &original.output.occurrence(),
                    )
                {
                    panic!(
                        "ValueError: Hidden prefix field requires exact structural input provenance."
                    );
                }
                continue;
            };
            let originals: Vec<ProjectCurrentSourceField> = match &input_scope {
                None => binding
                    .output
                    .as_ref()
                    .map(|output| {
                        output
                            .fields
                            .iter()
                            .cloned()
                            .map(ProjectCurrentSourceField::ProjectIROutputFieldOccurrence)
                            .collect()
                    })
                    .unwrap_or_default(),
                Some(scope) => scope
                    .bindings
                    .iter()
                    .filter(|item| Arc::ptr_eq(&item.binding, binding))
                    .flat_map(|item| item.fields())
                    .collect(),
            };
            let earlier = &environment.bindings[..environment.bindings.len().saturating_sub(1)];
            if !earlier.iter().any(|item| Arc::ptr_eq(item, binding))
                || !originals.iter().any(|item| item == original)
                || !Arc::ptr_eq(&current.evidence, &original.evidence())
            {
                panic!("ValueError: Current JOIN left field lost exact binding/input authority.");
            }
        }
        let allocation = &starting_allocation;
        if [&left_input, &right_input].iter().any(|properties| {
            !Arc::ptr_eq(
                &properties.output.occurrence().r#ref.scope,
                &allocation.scope,
            )
        }) {
            panic!("ValueError: Current JOIN requires one exact allocation scope.");
        }
        let scope = &allocation.scope;
        let anchor = ProjectIRRelationAnchor::new(condition.r#use.identity.owner.clone());
        let node = ProjectIRPlanNodeOccurrence::new(
            ProjectIRPlanNodeRef::new(scope, allocation.next_plan_node_position),
            anchor.clone(),
        );
        let slots: Vec<_> = (0..2)
            .map(|i| {
                ProjectIRInputSlotOccurrence::new(
                    ProjectIRInputSlotRef::new(scope, allocation.next_input_slot_position + i),
                    node.clone(),
                    i,
                )
            })
            .collect();
        let uses: Vec<_> = [&left_input, &right_input]
            .iter()
            .enumerate()
            .map(|(i, properties)| {
                ProjectIRJoinInputUseOccurrence::new(
                    ProjectIRUseRef::new(scope, allocation.next_use_position + i as i64),
                    properties.output.occurrence(),
                    slots[i].clone(),
                )
            })
            .collect();
        let left_only = matches!(kind, AuthoredJoinKind::Semi | AuthoredJoinKind::Anti);
        let mut origins = left_fields.clone();
        if !left_only {
            origins.extend(
                right_fields
                    .into_iter()
                    .map(|member| (Some(condition.r#use.target_binding.clone()), member)),
            );
        }
        let rejected: HashSet<(usize, usize)> = condition
            .null_rejections
            .iter()
            .map(|proof| (ptr_id(&proof.field.binding), proof.field.input_field.id()))
            .collect();
        let left_nulling = matches!(kind, AuthoredJoinKind::Right | AuthoredJoinKind::Full);
        let right_nulling = matches!(kind, AuthoredJoinKind::Left | AuthoredJoinKind::Full);
        let right_members: &[_] = if left_only { &[] } else { &right_input.fields };
        let mut fields = Vec::new();
        for (position, member) in left_input.fields.iter().chain(right_members).enumerate() {
            let is_right = position >= left_input.fields.len();
            let previous = match (&left_input.output, is_right) {
                (ProjectIRRelationalRowOutput::ProjectIRJoinRowOutput(output), false) => {
                    Some(output.row_shape.fields[position].clone())
                }
                _ => None,
            };
            let (introduction, nulling) = match previous {
                Some(previous) => {
                    let mut nulling = previous.nulling_joins.clone();
                    if left_nulling {
                        nulling.push(node.r#ref.clone());
                    }
                    (previous.introduction_use.clone(), nulling)
                }
                None => (
                    uses[usize::from(is_right)].clone(),
                    if (is_right && right_nulling) || (!is_right && left_nulling) {
                        vec![node.r#ref.clone()]
                    } else {
                        Vec::new()
                    },
                ),
            };
            let (binding, original) = &origins[position];
            // `id(None)` never names a rejected field.
            let binding_id = binding.as_ref().map_or(0, ptr_id);
            let nullability = resolved_join_field_nullability(
                kind,
                member.effective_nullability,
                !nulling.is_empty(),
                rejected.contains(&(binding_id, original.id())),
            );
            fields.push(ProjectIRJoinedRowField::new(
                position as i64,
                member.evidence.clone(),
                introduction,
                nulling,
                nullability,
            ));
        }
        let output = ProjectIRJoinRowOutput::new(
            ProjectIROutputValueOccurrence::new(
                ProjectIROutputValueRef::new(scope, allocation.next_output_value_position),
                node.clone(),
                ProjectIROutputAnchor::ProjectIRRelationAnchor(anchor.clone()),
            ),
            ProjectIRJoinedRowShape::new(anchor, node.clone(), fields),
        );
        let ending_allocation = ProjectIRAllocationState::new(
            scope.clone(),
            allocation.next_plan_node_position + 1,
            allocation.next_output_value_position + 1,
            allocation.next_input_slot_position + 2,
            allocation.next_use_position + 2,
        );
        let join = Arc::new(Self {
            r#use: condition.r#use.clone(),
            condition,
            left_input,
            right_input,
            left_fields,
            starting_allocation,
            prefix,
            input_scope,
            kind,
            node,
            input_slots: slots,
            input_uses: uses,
            output,
            field_inputs: origins,
            properties: OnceLock::new(),
            ending_allocation,
        });
        let properties = ProjectCurrentJoinProperties::new(&join);
        let _ = join.properties.set(Arc::downgrade(&properties));
        (join, properties)
    }
}

/// py: `_project/project_current_joins.py:384`
pub struct ProjectCurrentJoinProperties {
    pub join: Weak<ProjectCurrentBinaryJoin>,
    pub relational: Properties,
    pub null_extension: ProjectIRProvidedNullExtensionOrProjectIRJoinUnavailableProperty,
    pub ordering: Arc<ProjectIRJoinUnavailableProperty>,
}
impl PartialEq for ProjectCurrentJoinProperties {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectCurrentJoinProperties {}
impl std::hash::Hash for ProjectCurrentJoinProperties {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectCurrentJoinProperties {
    /// The JOIN belonging to these properties in the same region.
    pub fn join(&self) -> Arc<ProjectCurrentBinaryJoin> {
        self.join
            .upgrade()
            .expect("current JOIN properties outlived their JOIN")
    }

    /// py: line 392 (`__post_init__`). The grain-witness re-check is not ported:
    /// `_properties` builds exactly the witness it checks.
    pub fn new(join: &Arc<ProjectCurrentBinaryJoin>) -> Arc<Self> {
        let relational = _properties(join);
        let output = &join.output;
        let null_extension = if output
            .row_shape
            .fields
            .iter()
            .any(|item| !item.nulling_joins.is_empty())
        {
            ProjectIRProvidedNullExtensionOrProjectIRJoinUnavailableProperty::ProjectIRProvidedNullExtension(
                ProjectIRProvidedNullExtension::new(output.clone()),
            )
        } else {
            ProjectIRProvidedNullExtensionOrProjectIRJoinUnavailableProperty::ProjectIRJoinUnavailableProperty(
                Arc::new(ProjectIRJoinUnavailableProperty::new(
                    output.clone(),
                    ProjectIRProvidedPropertySlot::NullExtension,
                )),
            )
        };
        Arc::new(Self {
            join: Arc::downgrade(join),
            relational,
            null_extension,
            ordering: Arc::new(ProjectIRJoinUnavailableProperty::new(
                output.clone(),
                ProjectIRProvidedPropertySlot::RelationResultOrdering,
            )),
        })
    }
}

/// py: `_project/project_current_joins.py:425`
///
/// Original current field law; retained NULL provenance is never cleared.
pub fn resolved_join_field_nullability(
    kind: AuthoredJoinKind,
    incoming: ProjectRowFieldNullability,
    null_extended: bool,
    rejected: bool,
) -> ProjectRowFieldNullability {
    if null_extended {
        ProjectRowFieldNullability::Nullable
    } else if kind == AuthoredJoinKind::Inner && rejected {
        ProjectRowFieldNullability::NonNull
    } else {
        incoming
    }
}

/// py: `_project/project_current_joins.py:436`
///
/// Each left row has at most one RHS match: a key of the JOIN's target is
/// matched by its `on`.
pub fn current_forward_at_most_one(condition: &Arc<ProjectJoinCondition>) -> bool {
    condition
        .key_matches
        .iter()
        .any(|proof| Arc::ptr_eq(&proof.binding, &condition.r#use.target_binding))
}

/// py: `_project/project_current_joins.py:444`
///
/// The `on` equalities match every GROUP BY key of a grouped right input: its
/// rows are one per distinct key tuple (one NULL group per NULL key, which no
/// `==` matches), so each left row matches at most one of them. Only an
/// aggregate's fan-out proof reads this.
pub fn current_grouped_key_match(join: &Arc<ProjectCurrentBinaryJoin>) -> bool {
    let right = &join.right_input;
    let target = &join.condition.r#use.target_binding;
    let mut positions: HashSet<i64> = HashSet::new();
    for equality in &join.condition.mandatory_equalities {
        for (own, other) in [
            (&equality.left, &equality.right),
            (&equality.right, &equality.left),
        ] {
            if Arc::ptr_eq(&own.binding, target) && !Arc::ptr_eq(&other.binding, target) {
                positions.insert(own.input_field.field_position());
            }
        }
    }
    let matched = _classes_at(&right.value_classes, &positions);
    resolved_matching_keys(&right.keys, &matched)
        .iter()
        .any(|key| {
            key.supports
                .iter()
                .any(|item| matches!(item, ProjectIRSupport::GroupedContext(_)))
        })
}

/// The classes of `classes` with a member at one of `positions`.
fn _classes_at(classes: &[ValueClass], positions: &HashSet<i64>) -> Vec<ValueClass> {
    classes
        .iter()
        .filter(|group| {
            group
                .members
                .iter()
                .any(|member| positions.contains(&member.field_position))
        })
        .cloned()
        .collect()
}

/// A JOIN's grain witness: `ProjectCurrentJoinGrainWitness(condition, left.grain, right.grain)`.
fn _grain_witness(
    condition: &Arc<ProjectJoinCondition>,
    left: &Properties,
    right: &Properties,
) -> Witness {
    Witness::of(&Arc::new(ProjectCurrentJoinGrainWitness {
        condition: condition.clone(),
        left: left.grain.clone(),
        right: right.grain.clone(),
    }))
}

/// py: `_project/project_current_joins.py:476`
pub fn _properties(join: &Arc<ProjectCurrentBinaryJoin>) -> Properties {
    if matches!(join.kind, AuthoredJoinKind::Semi | AuthoredJoinKind::Anti) {
        return _left_subset_properties(join);
    }
    let (left, right) = (&join.left_input, &join.right_input);
    let kind = join.kind;
    let target = &join.condition.r#use.target_binding;
    let forward_at_most_one = current_forward_at_most_one(&join.condition)
        || right.grain.state == ProjectGrainBasisState::Global;
    let mut reverse_at_most_one = left.grain.state == ProjectGrainBasisState::Global;
    // Bound the accumulated left row, not one named input inside that row.
    let mut matched_left_positions: HashSet<i64> = HashSet::new();
    for equality in &join.condition.mandatory_equalities {
        for (own, other) in [
            (&equality.left, &equality.right),
            (&equality.right, &equality.left),
        ] {
            if Arc::ptr_eq(&own.binding, target) || !Arc::ptr_eq(&other.binding, target) {
                continue;
            }
            for (position, (binding, original)) in join.left_fields.iter().enumerate() {
                if binding
                    .as_ref()
                    .is_some_and(|b| Arc::ptr_eq(b, &own.binding))
                    && *original == own.input_field
                {
                    matched_left_positions.insert(position as i64);
                }
            }
        }
    }
    let matched_left_classes = _classes_at(&left.value_classes, &matched_left_positions);
    reverse_at_most_one |= !resolved_matching_keys(&left.keys, &matched_left_classes).is_empty();
    let mut local_reverse_sources = Vec::new();
    if !reverse_at_most_one
        && matches!(kind, AuthoredJoinKind::Inner | AuthoredJoinKind::Right)
        && let ProjectIRRelationalRowOutput::ProjectIRJoinRowOutput(left_output) = &left.output
    {
        let mut introductions: Vec<JoinUseRef> = Vec::new();
        for ((binding, _original), current) in
            join.left_fields.iter().zip(&left_output.row_shape.fields)
        {
            let matched = join.condition.key_matches.iter().any(|proof| {
                binding
                    .as_ref()
                    .is_some_and(|binding| Arc::ptr_eq(&proof.binding, binding))
            });
            let introduction = JoinUseRef::Project(current.introduction_use.r#ref.clone());
            if matched && !introductions.contains(&introduction) {
                introductions.push(introduction);
            }
        }
        local_reverse_sources = _local_reverse_factor_groups(&left.grain, &introductions);
    }
    let origin_set: Option<Arc<dyn ProjectGrainOriginAuthority>> = if std::ptr::addr_eq(
        Arc::as_ptr(&left.grain.origin_set),
        Arc::as_ptr(&right.grain.origin_set),
    ) {
        None
    } else {
        Some(Arc::new(ProjectCompositeGrainOriginAuthority {
            witness: Witness::of(&join.condition),
            left: left.grain.origin_set.clone(),
            right: right.grain.origin_set.clone(),
        }))
    };
    // Python hands its own prepared images here; they are the same images the
    // kernel derives from `witness=join`, so the kernel derives them.
    resolved_join_properties(
        kind,
        left,
        right,
        &ProjectIRRelationalRowOutput::ProjectIRJoinRowOutput(join.output.clone()),
        &_input_refs(join),
        &JoinNodeRef::Project(join.node.r#ref.clone()),
        forward_at_most_one,
        reverse_at_most_one,
        &ProjectIRSupport::Opaque(Witness::of(join)),
        &_grain_witness(&join.condition, left, right),
        origin_set.as_ref(),
        !matches!(
            left.output,
            ProjectIRRelationalRowOutput::ProjectIRJoinRowOutput(_)
        ),
        &local_reverse_sources,
    )
}

fn _input_refs(join: &ProjectCurrentBinaryJoin) -> Vec<JoinUseRef> {
    join.input_uses
        .iter()
        .map(|item| JoinUseRef::Project(item.r#ref.clone()))
        .collect()
}

/// py: `_project/project_current_joins.py:581`
///
/// Original current JOIN key/FD/grain algebra over resolved input images.
pub fn resolved_join_properties(
    kind: AuthoredJoinKind,
    left: &Properties,
    right: &Properties,
    output: &ProjectIRRelationalRowOutput,
    input_uses: &[JoinUseRef],
    node_ref: &JoinNodeRef,
    forward_at_most_one: bool,
    reverse_at_most_one: bool,
    witness: &ProjectIRSupport,
    grain_witness: &Witness,
    origin_set: Option<&Arc<dyn ProjectGrainOriginAuthority>>,
    named_left_input: bool,
    local_reverse_sources: &[Vec<ProjectGrainFactorIdentity>],
) -> Properties {
    let left_nulling = matches!(kind, AuthoredJoinKind::Right | AuthoredJoinKind::Full);
    let right_nulling = matches!(kind, AuthoredJoinKind::Left | AuthoredJoinKind::Full);
    let fields = _field_occurrences(output);
    let (left_classes, left_images) = _classes_for_output(&left.value_classes, output, &fields, 0);
    let (right_classes, right_images) = _classes_for_output(
        &right.value_classes,
        output,
        &fields,
        left.fields.len() as i64,
    );
    let classes: Vec<ValueClass> = left_classes.into_iter().chain(right_classes).collect();
    let image_keys = |keys: &[Arc<ProjectIROutputCandidateKey>], images, force_lax, single| {
        keys.iter()
            .map(|key| _image_key(key, images, &classes, output, force_lax, witness, single))
            .collect::<Vec<_>>()
    };
    let left_keys = image_keys(&left.keys, &left_images, left_nulling, forward_at_most_one);
    let right_keys = image_keys(
        &right.keys,
        &right_images,
        right_nulling,
        reverse_at_most_one,
    );
    // A NULL-extended side's key over no column (at most one row) holds for
    // its matched rows only, which no column tells apart: neither it nor an
    // FD over no column transfers.
    let transferred = |keys: Vec<Arc<ProjectIROutputCandidateKey>>, nulling: bool| -> Vec<_> {
        keys.into_iter()
            .filter(|key| !key.determinants.is_empty() || !nulling)
            .collect()
    };
    let left_keys = transferred(left_keys, left_nulling);
    let right_keys = transferred(right_keys, right_nulling);
    let mut keys: Vec<Arc<ProjectIROutputCandidateKey>> = if forward_at_most_one {
        left_keys.clone()
    } else {
        Vec::new()
    };
    if reverse_at_most_one {
        keys.extend(right_keys.iter().cloned());
    }
    // Past the budget only keys that `main` pairs pair: alternatives would
    // multiply over a chain of JOINs.
    let paired = left_keys.len() * right_keys.len() <= JOIN_ALTERNATIVE_PAIRS;
    for lhs in &left_keys {
        for rhs in &right_keys {
            let alternative = lhs.alternative || rhs.alternative;
            if alternative && !paired {
                continue;
            }
            let both: Vec<ValueClass> = lhs
                .determinants
                .iter()
                .chain(&rhs.determinants)
                .cloned()
                .collect();
            let determinants = _ordered_classes(&both, &classes);
            let strict = (lhs.strength == ProjectRowUniquenessStrength::Strict
                && rhs.strength == ProjectRowUniquenessStrength::Strict)
                || determinants.iter().all(_all_non_null);
            let key = ProjectIROutputCandidateKey {
                output: output.clone(),
                determinants,
                strength: if strict {
                    ProjectRowUniquenessStrength::Strict
                } else {
                    ProjectRowUniquenessStrength::Lax
                },
                supports: vec![
                    ProjectIRSupport::Key(lhs.clone()),
                    ProjectIRSupport::Key(rhs.clone()),
                    witness.clone(),
                ],
                alternative,
                // A pair holds where both of its keys hold.
                provenance: lhs.provenance.min(rhs.provenance),
            };
            key.__post_init__();
            keys.push(Arc::new(key));
        }
    }
    let frontier = _frontier(&keys);
    let both_global = left.grain.state == ProjectGrainBasisState::Global
        && right.grain.state == ProjectGrainBasisState::Global;
    let node: &[JoinNodeRef] = std::slice::from_ref(node_ref);
    let grain = _grain(
        output,
        &left.grain,
        &right.grain,
        &input_uses[0],
        &input_uses[1],
        if right_nulling { node } else { &[] },
        if left_nulling { node } else { &[] },
        forward_at_most_one,
        reverse_at_most_one,
        grain_witness,
        origin_set,
        named_left_input,
        false,
        if kind == AuthoredJoinKind::Full && both_global {
            ProjectGrainBasisState::Unknown
        } else {
            ProjectGrainBasisState::Global
        },
        local_reverse_sources,
    );
    _relational(
        output,
        fields,
        classes,
        frontier,
        grain,
        vec![
            (left.clone(), left_images, left_nulling),
            (right.clone(), right_images, right_nulling),
        ],
        left_nulling,
        witness,
        &input_uses[0],
    )
}

// Keep each side's output-local class image. Reusing a parent's facts
// directly would point to its output, and break proof and field identity.
type DependencyInput = (Properties, IndexMap<ValueClass, ValueClass>, bool);

pub(crate) struct JoinDependencies {
    output: ProjectIRRelationalRowOutput,
    classes: Vec<ValueClass>,
    keys: Vec<Arc<ProjectIROutputCandidateKey>>,
    inputs: Vec<DependencyInput>,
    left_nulling: bool,
    witness: ProjectIRSupport,
    facts: OnceLock<Vec<Arc<ProjectIROutputValueFD>>>,
    pub(crate) indexed: OnceLock<ProjectOutputFDs>,
}

impl JoinDependencies {
    fn expand(&self) -> Vec<Arc<ProjectIROutputValueFD>> {
        let positions = _universe_positions(&self.classes);
        let mut inherited = Vec::new();
        for (properties, images, weaken) in &self.inputs {
            let facts = match &properties.dependencies {
                OutputDependencies::Ready(value) => &value.fds,
                OutputDependencies::Join(parent) => parent.facts(),
            };
            for fact in facts {
                if fact.determinants.is_empty() && *weaken {
                    continue;
                }
                let strength = if *weaken
                    && (self.left_nulling || !fact.determinants.iter().all(_all_non_null))
                {
                    ProjectRowUniquenessStrength::Lax
                } else {
                    fact.strength
                };
                if let Some(image) = _image_fd(
                    fact,
                    images,
                    &positions,
                    &self.output,
                    strength,
                    &self.witness,
                ) {
                    inherited.push(image);
                }
            }
        }
        // SEMI/ANTI only merge the images of left facts. They do not add
        // new dependencies from their copied keys.
        _key_fds(&self.output, &self.classes, &self.keys, inherited)
    }

    // Resolve only the parents in postorder. An eager output consumes its
    // own expansion directly. A lazy output keeps that expansion for reuse.
    fn resolve_inputs(&self) {
        let mut pending = vec![self];
        while let Some(&node) = pending.last() {
            if let Some(parent) = node
                .inputs
                .iter()
                .find_map(|(properties, ..)| match &properties.dependencies {
                    OutputDependencies::Join(parent) if parent.facts.get().is_none() => {
                        Some(parent.as_ref())
                    }
                    _ => None,
                })
            {
                pending.push(parent);
            } else {
                pending.pop();
                if !pending.is_empty() {
                    node.facts.get_or_init(|| node.expand());
                }
            }
        }
    }

    fn facts(&self) -> &Vec<Arc<ProjectIROutputValueFD>> {
        if let Some(facts) = self.facts.get() {
            return facts;
        }
        self.resolve_inputs();
        self.facts.get_or_init(|| self.expand())
    }

    pub(crate) fn indexed(&self) -> &ProjectOutputFDs {
        self.indexed.get_or_init(|| {
            let fds = self.facts();
            let result = ProjectOutputFDs {
                fd_index: _compile_output_fd_index(&self.output, &self.classes, fds),
                fds: fds.clone(),
            };
            result.validate(&self.output);
            result
        })
    }
}

fn _relational(
    output: &ProjectIRRelationalRowOutput,
    fields: Vec<
        Arc<crate::_project::project_ir_relational_properties::ProjectIROutputFieldOccurrence>,
    >,
    classes: Vec<ValueClass>,
    keys: Vec<Arc<ProjectIROutputCandidateKey>>,
    grain: Arc<ProjectIRProvidedIntrinsicGrain>,
    inputs: Vec<DependencyInput>,
    left_nulling: bool,
    witness: &ProjectIRSupport,
    first_use: &JoinUseRef,
) -> Properties {
    let join = JoinDependencies {
        output: output.clone(),
        classes: classes.clone(),
        keys: if inputs.len() == 1 {
            Vec::new()
        } else {
            keys.clone()
        },
        inputs,
        left_nulling,
        witness: witness.clone(),
        facts: OnceLock::new(),
        indexed: OnceLock::new(),
    };
    // Replay checks all dependencies immediately. A current JOIN with no
    // keys must not retain an otherwise unused witness back to its owner.
    if matches!(first_use, JoinUseRef::Compiled(_)) || keys.is_empty() {
        join.resolve_inputs();
        return ProjectIROutputRelationalProperties::make(
            output,
            fields,
            classes,
            keys,
            join.expand(),
            grain,
        );
    }
    let properties = ProjectIROutputRelationalProperties {
        output: output.clone(),
        fields,
        value_classes: classes,
        keys,
        dependencies: OutputDependencies::Join(Arc::new(join)),
        grain,
    };
    properties.validate_row();
    Arc::new(properties)
}

/// py: `_project/project_current_joins.py:724`
pub fn _left_subset_properties(join: &Arc<ProjectCurrentBinaryJoin>) -> Properties {
    resolved_left_subset_properties(
        &join.left_input,
        &join.right_input,
        &ProjectIRRelationalRowOutput::ProjectIRJoinRowOutput(join.output.clone()),
        &_input_refs(join),
        &ProjectIRSupport::Opaque(Witness::of(join)),
        &_grain_witness(&join.condition, &join.left_input, &join.right_input),
        None,
        !matches!(
            join.left_input.output,
            ProjectIRRelationalRowOutput::ProjectIRJoinRowOutput(_)
        ),
    )
}

/// py: `_project/project_current_joins.py:743`
///
/// Original SEMI/ANTI left-subset property kernel over resolved inputs.
pub fn resolved_left_subset_properties(
    left: &Properties,
    right: &Properties,
    output: &ProjectIRRelationalRowOutput,
    input_uses: &[JoinUseRef],
    witness: &ProjectIRSupport,
    grain_witness: &Witness,
    origin_set: Option<&Arc<dyn ProjectGrainOriginAuthority>>,
    named_left_input: bool,
) -> Properties {
    let fields = _field_occurrences(output);
    let (classes, images) = _classes_for_output(&left.value_classes, output, &fields, 0);
    let keys: Vec<_> = left
        .keys
        .iter()
        .map(|key| _image_key(key, &images, &classes, output, false, witness, false))
        .collect();
    let grain = _grain(
        output,
        &left.grain,
        &right.grain,
        &input_uses[0],
        &input_uses[1],
        &[],
        &[],
        false,
        false,
        grain_witness,
        origin_set,
        named_left_input,
        true,
        ProjectGrainBasisState::Global,
        &[],
    );
    _relational(
        output,
        fields,
        classes,
        keys,
        grain,
        vec![(left.clone(), images, false)],
        false,
        witness,
        &input_uses[0],
    )
}

/// py: `_project/project_current_joins.py:816`
pub struct ProjectCurrentJoinRegion {
    pub conditions: Arc<ProjectJoinConditionSet>,
    pub ledger: Arc<ProjectRelationJoinUseLedger>,
    pub starting_allocation: Arc<ProjectIRAllocationState>,
    pub input_scope: Option<Arc<ProjectCurrentJoinInputScope>>,
    pub input_properties: Vec<Properties>,
    pub operative: Vec<Arc<ProjectJoinCondition>>,
    pub joins: Vec<Arc<ProjectCurrentBinaryJoin>>,
    pub join_properties: Vec<Arc<ProjectCurrentJoinProperties>>,
    pub ending_allocation: Arc<ProjectIRAllocationState>,
    pub final_properties: Arc<ProjectCurrentJoinProperties>,
    pub binding_introductions: Vec<Arc<ProjectIRJoinInputUseOccurrence>>,
}
impl PartialEq for ProjectCurrentJoinRegion {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectCurrentJoinRegion {}
impl std::hash::Hash for ProjectCurrentJoinRegion {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectCurrentJoinRegion {
    /// py: line 833 (`__post_init__`)
    pub fn new(
        ast: &Ast,
        conditions: Arc<ProjectJoinConditionSet>,
        ledger: Arc<ProjectRelationJoinUseLedger>,
        starting_allocation: Arc<ProjectIRAllocationState>,
        input_scope: Option<Arc<ProjectCurrentJoinInputScope>>,
        input_properties: Vec<Properties>,
        operative: Vec<Arc<ProjectJoinCondition>>,
    ) -> Arc<Self> {
        if !conditions
            .uses
            .ledgers
            .iter()
            .any(|item| Arc::ptr_eq(item, &ledger))
        {
            panic!("ValueError: Current JOIN region requires exact use roots.");
        }
        let mut selected: Vec<Arc<ProjectJoinCondition>> = conditions
            .entries
            .iter()
            .filter(|item| Arc::ptr_eq(&item.ledger, &ledger))
            .cloned()
            .collect();
        match &input_scope {
            Some(scope) => {
                let root = Arc::as_ptr(&conditions);
                if !Arc::ptr_eq(&scope.uses, &conditions.uses)
                    || !Arc::ptr_eq(&scope.ledger, &ledger)
                    || input_properties.len() != ledger.bindings.len()
                    || operative.len() != selected.len()
                    || operative.iter().zip(&selected).any(|(new, old)| {
                        new.root.as_ptr() != root || !Arc::ptr_eq(&new.r#use, &old.r#use)
                    })
                {
                    panic!(
                        "ValueError: Current region requires exact operative condition/input membership."
                    );
                }
                for (binding, properties) in scope.bindings.iter().zip(&input_properties) {
                    require_current_input_properties(binding, properties);
                }
                selected = operative.clone();
                for (position, condition) in selected.iter().enumerate() {
                    if let Some(inputs) = &condition.inputs
                        && (inputs.prefix.len() != position
                            || inputs
                                .prefix
                                .iter()
                                .zip(&selected[..position])
                                .any(|(actual, retained)| !Arc::ptr_eq(actual, retained)))
                    {
                        panic!(
                            "ValueError: Current JOIN requires its exact operative prefix conditions."
                        );
                    }
                }
            }
            None => {
                if !input_properties.is_empty() || !operative.is_empty() {
                    panic!("ValueError: Current input overrides require their exact scope.");
                }
            }
        }
        let conditions_used = selected;
        if conditions_used.len() != ledger.uses.len()
            || conditions_used.is_empty()
            || conditions_used.iter().any(|item| {
                !item.ready
                    || !matches!(
                        item.r#use.kind(ast),
                        AuthoredJoinKind::Inner
                            | AuthoredJoinKind::Left
                            | AuthoredJoinKind::Cross
                            | AuthoredJoinKind::Right
                            | AuthoredJoinKind::Full
                            | AuthoredJoinKind::Semi
                            | AuthoredJoinKind::Anti
                    )
            })
        {
            panic!("ValueError: Current JOIN region requires every ready supported occurrence.");
        }
        let base = &ledger.bindings[0];
        let mut left = match &input_scope {
            None => base.output.clone(),
            Some(_) => Some(input_properties[0].clone()),
        }
        .unwrap_or_else(|| {
            panic!("ValueError: Current JOIN region requires an available base input.")
        });
        let mut origins: Vec<ProjectCurrentFieldInput> = match &input_scope {
            None => left
                .fields
                .iter()
                .cloned()
                .map(ProjectCurrentSourceField::ProjectIROutputFieldOccurrence)
                .collect::<Vec<_>>(),
            Some(scope) => scope.bindings[0].fields(),
        }
        .into_iter()
        .map(|member| (Some(base.clone()), member))
        .collect();
        let mut allocation = starting_allocation.clone();
        let mut built: Vec<Arc<ProjectCurrentBinaryJoin>> = Vec::new();
        let mut properties: Vec<Arc<ProjectCurrentJoinProperties>> = Vec::new();
        let mut introductions: Vec<Arc<ProjectIRJoinInputUseOccurrence>> = Vec::new();
        for (position, condition) in conditions_used.iter().enumerate() {
            let right = match &input_scope {
                None => condition.r#use.target_binding.output.clone(),
                Some(_) => Some(input_properties[position + 1].clone()),
            }
            .unwrap_or_else(|| {
                panic!("ValueError: Current JOIN region requires an available right input.")
            });
            let prefix = built.last().map(|join| {
                _CurrentPrefix::new(
                    conditions_used[position - 1].clone(),
                    join.clone(),
                    properties[properties.len() - 1].clone(),
                    origins.clone(),
                    allocation.clone(),
                )
            });
            let (node, step) = ProjectCurrentBinaryJoin::new(
                ast,
                condition.clone(),
                left,
                right,
                origins,
                allocation,
                prefix,
                input_scope.clone(),
            );
            origins = node.field_inputs.clone();
            left = step.relational.clone();
            properties.push(step);
            allocation = node.ending_allocation.clone();
            if introductions.is_empty() {
                introductions.push(node.input_uses[0].clone());
            }
            introductions.push(node.input_uses[1].clone());
            built.push(node);
        }
        Arc::new(Self {
            conditions,
            ledger,
            starting_allocation,
            input_scope,
            input_properties,
            operative,
            joins: built,
            final_properties: properties[properties.len() - 1].clone(),
            join_properties: properties,
            ending_allocation: allocation,
            binding_introductions: introductions,
        })
    }

    /// py: line 958
    pub fn introduction(
        &self,
        binding: &Arc<ProjectRelationBindingOccurrence>,
    ) -> Arc<ProjectIRJoinInputUseOccurrence> {
        if !self
            .ledger
            .bindings
            .iter()
            .any(|retained| Arc::ptr_eq(retained, binding))
        {
            panic!("ValueError: Current introduction requires exact binding membership.");
        }
        self.binding_introductions[binding.identity.binding_position as usize].clone()
    }
}

/// py: `_project/project_current_joins.py:967`
#[derive(Debug)]
pub struct CompiledPropertyInputUse {
    pub r#ref: Arc<CompiledIRReference>,
}
impl PartialEq for CompiledPropertyInputUse {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledPropertyInputUse {}
impl std::hash::Hash for CompiledPropertyInputUse {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// A compiled record lookup; Python raises `KeyError`/`ValueError` on a bad record, a
/// defect once the compiled input verified.
fn _get<'a>(record: &'a Record, name: &str) -> &'a Value {
    record
        .get(name)
        .unwrap_or_else(|error| panic!("{error:?}: compiled record field {name}"))
}

fn _at<'a>(records: &'a Records, value: &Value) -> &'a Record {
    at(records, value).unwrap_or_else(|error| panic!("{error:?}: compiled record address"))
}

fn _items(value: &Value) -> &[Value] {
    value
        .tuple()
        .unwrap_or_else(|| panic!("TypeError: compiled record field is not a tuple"))
}

fn _int(value: &Value) -> i64 {
    match value {
        Value::Int(value) => *value,
        _ => panic!("TypeError: compiled ordinal is not an int"),
    }
}

fn _address(value: &Value) -> &Address {
    value
        .address()
        .unwrap_or_else(|| panic!("AttributeError: compiled record value is not an address"))
}

/// py: `_project/project_current_joins.py:1018`
///
/// The GROUP BY aggregate of a compiled JOIN input whose own relation groups
/// its rows, or None (live completion materializes it as its groups,
/// `ProjectCurrentInputGroupedContext`).
pub fn compiled_grouped_input<'a>(records: &'a Records, use_: &Address) -> Option<&'a Record> {
    let mut address = _get(&records[use_], "producer");
    if _address(address).kind == "source" {
        return None;
    }
    let owner = _get(_at(records, address), "owner");
    while matches!(_address(address).kind.as_str(), "row" | "window" | "result")
        && _get(_at(records, address), "owner") == owner
    {
        address = _get(_at(records, address), "input");
    }
    if _address(address).kind != "aggregate" {
        return None;
    }
    let record = _at(records, address);
    if _get(record, "owner") != owner
        || !matches!(_get(record, "mode"), Value::Str(mode) if mode == "grouped")
    {
        return None;
    }
    Some(record)
}

/// py: `_project/project_current_joins.py:1042`
///
/// One compiled JOIN input's properties as its live binding's JOIN reads
/// them: a grouped input (`compiled_grouped_input`) without the dependency of
/// its groups on their source rows.
pub fn compiled_join_input_properties(
    records: &Records,
    use_: &Address,
    built: CompiledBuiltProperties<'_>,
) -> Properties {
    let properties = built(_address(_get(&records[use_], "producer")));
    let Some(aggregate) = compiled_grouped_input(records, use_) else {
        return properties;
    };
    let group = built(&aggregate.address).grain.active.clone();
    let rows = built(_address(_get(aggregate, "input")))
        .grain
        .active
        .clone();
    let grain = &properties.grain;
    let kept: Vec<_> = grain
        .dependencies
        .iter()
        .filter(|item| item.determinants != group || item.dependents != rows)
        .cloned()
        .collect();
    if kept.len() == grain.dependencies.len() {
        return properties;
    }
    let mut grain = (**grain).clone();
    grain.dependencies = kept;
    grain.__post_init__();
    let replaced = ProjectIROutputRelationalProperties {
        grain: Arc::new(grain),
        ..(*properties).clone()
    };
    replaced.__post_init__();
    Arc::new(replaced)
}

/// py: `_project/project_current_joins.py:971`
///
/// The value classes of one input that a compiled JOIN's equalities match.
pub fn _compiled_matched_classes(
    records: &Records,
    record: &Record,
    incoming: &ProjectIROutputRelationalProperties,
    side: usize,
) -> Vec<ValueClass> {
    let positions: HashSet<i64> = _items(_get(record, "equalities"))
        .iter()
        .map(|a| {
            let operand = _get(_at(records, a), if side == 0 { "left" } else { "right" });
            _int(_get(
                _at(records, _get(_at(records, operand), "port")),
                "ordinal",
            ))
        })
        .collect();
    _classes_at(&incoming.value_classes, &positions)
}

/// py: `_project/project_current_joins.py:986`
///
/// Project the exact positive ON equalities onto one current JOIN side.
pub fn _compiled_predicate_matched_classes(
    records: &Records,
    record: &Record,
    incoming: &ProjectIROutputRelationalProperties,
    side: usize,
) -> Vec<ValueClass> {
    let uses = _items(_get(record, "inputs"));
    let mut positions: HashSet<i64> = HashSet::new();
    let equalities = predicate_equalities(records, record)
        .unwrap_or_else(|error| panic!("{error:?}: compiled JOIN predicate"));
    for equality in equalities {
        let operands = _items(_get(equality, "operands"));
        for (own, other) in [(&operands[0], &operands[1]), (&operands[1], &operands[0])] {
            let is_read = |value: &Value| value.address().is_some_and(|a| a.kind == "read");
            if is_read(own)
                && is_read(other)
                && *_get(_at(records, own), "use") == uses[side]
                && *_get(_at(records, other), "use") == uses[1 - side]
            {
                positions.insert(_int(_get(
                    _at(records, _get(_at(records, own), "port")),
                    "ordinal",
                )));
            }
        }
    }
    _classes_at(&incoming.value_classes, &positions)
}

/// py: `_project/project_current_joins.py:1007`
///
/// `current_forward_at_most_one` for a compiled JOIN: a key of its right
/// input is matched by the JOIN's equalities.
pub fn compiled_forward_at_most_one(
    records: &Records,
    record: &Record,
    right: &ProjectIROutputRelationalProperties,
) -> bool {
    let matched = _compiled_matched_classes(records, record, right, 1);
    let predicate_matched = _compiled_predicate_matched_classes(records, record, right, 1);
    !resolved_matching_keys(&right.keys, &matched).is_empty()
        || !resolved_matching_keys(&right.keys, &predicate_matched).is_empty()
}

/// py: `_project/project_current_joins.py:1111`
///
/// `current_grouped_key_match` for a compiled JOIN: its `on` equalities match
/// every GROUP BY key of a grouped right input.
pub fn compiled_grouped_key_match(
    records: &Records,
    record: &Record,
    right: &ProjectIROutputRelationalProperties,
) -> bool {
    if compiled_grouped_input(records, _address(&_items(_get(record, "inputs"))[1])).is_none() {
        return false;
    }
    let mut matched = _compiled_matched_classes(records, record, right, 1);
    matched.extend(_compiled_predicate_matched_classes(
        records, record, right, 1,
    ));
    !resolved_matching_keys(&right.keys, &matched).is_empty()
}

/// py: `_project/project_current_joins.py:1017`
///
/// Every matched input's complete active factor group, in grain order.
pub fn _local_reverse_factor_groups(
    grain: &ProjectIRProvidedIntrinsicGrain,
    introductions: &[JoinUseRef],
) -> Vec<Vec<ProjectGrainFactorIdentity>> {
    if introductions.is_empty() {
        return Vec::new();
    }
    let mut groups: Vec<(JoinUseRef, Vec<ProjectGrainFactorIdentity>)> = Vec::new();
    for factor in &grain.active {
        if !_is_join_factor(factor) {
            continue;
        }
        let introduction = _introduction_use(factor);
        if !introductions.contains(&introduction) {
            continue;
        }
        match groups.iter_mut().find(|(key, _)| *key == introduction) {
            Some((_, group)) => group.push(factor.clone()),
            None => groups.push((introduction, vec![factor.clone()])),
        }
    }
    groups.into_iter().map(|(_, group)| group).collect()
}

/// `built[address].properties.relational` of one compiled producer (the compiled
/// lane owns `built`).
pub type CompiledBuiltProperties<'a> = &'a dyn Fn(&Address) -> Properties;

/// `references`: each compiled record's IR reference.
pub type CompiledReferences = IndexMap<Arc<Address>, Arc<CompiledIRReference>>;

fn _reference(references: &CompiledReferences, address: &Address) -> Arc<CompiledIRReference> {
    references
        .get(address)
        .unwrap_or_else(|| panic!("KeyError: compiled reference"))
        .clone()
}

fn _producer<'a>(records: &'a Records, use_: &Value) -> &'a Address {
    _get(_at(records, use_), "producer")
        .address()
        .unwrap_or_else(|| panic!("TypeError: compiled producer is not an address"))
}

/// py: `_project/project_current_joins.py:1026`
///
/// Re-derive local input keys without bounding the accumulated left row.
pub fn compiled_local_reverse_sources(
    records: &Records,
    record: &Record,
    left: &ProjectIROutputRelationalProperties,
    built: CompiledBuiltProperties<'_>,
    references: &CompiledReferences,
) -> Vec<Vec<ProjectGrainFactorIdentity>> {
    let is_str = |name: &str, values: &[&str]| matches!(record.get(name), Ok(Value::Str(text)) if values.contains(&text.as_str()));
    if !is_str("law", &["current"]) || !is_str("kind", &["inner", "right"]) {
        return Vec::new();
    }
    let inputs = _items(_get(record, "inputs"));
    let (left_use, right_use) = (&inputs[0], &inputs[1]);
    let mut fields: Vec<(Value, HashSet<i64>)> = Vec::new();
    let equalities = predicate_equalities(records, record)
        .unwrap_or_else(|error| panic!("{error:?}: compiled JOIN predicate"));
    for equality in equalities {
        let operands = _items(_get(equality, "operands"));
        for (own, other) in [(&operands[0], &operands[1]), (&operands[1], &operands[0])] {
            let is_read = |value: &Value| value.address().is_some_and(|a| a.kind == "read");
            if !is_read(own)
                || !is_read(other)
                || *_get(_at(records, own), "use") != *left_use
                || *_get(_at(records, other), "use") != *right_use
            {
                continue;
            }
            let (binding, chain) = _carried(
                records,
                _get(record, "owner"),
                _get(_at(records, own), "port"),
            )
            .unwrap_or_else(|error| panic!("{error:?}: compiled carried port"));
            if let Some(last) = chain.last() {
                let key = if binding.is_none() {
                    left_use.clone()
                } else {
                    binding
                };
                let ordinal = _int(_get(last, "ordinal"));
                match fields.iter_mut().find(|(item, _)| *item == key) {
                    Some((_, positions)) => {
                        positions.insert(ordinal);
                    }
                    None => fields.push((key, HashSet::from([ordinal]))),
                }
            }
        }
    }
    let mut introductions: Vec<JoinUseRef> = Vec::new();
    for (use_, positions) in &fields {
        let properties = built(_producer(records, use_));
        let matched = _classes_at(&properties.value_classes, positions);
        let address = use_
            .address()
            .unwrap_or_else(|| panic!("TypeError: compiled use is not an address"));
        if !resolved_matching_keys(&properties.keys, &matched).is_empty() {
            let introduction = JoinUseRef::Compiled(_reference(references, address));
            if !introductions.contains(&introduction) {
                introductions.push(introduction);
            }
        }
    }
    _local_reverse_factor_groups(&left.grain, &introductions)
}

/// py: `_project/project_current_joins.py:1066`
///
/// Bind compiled inputs to the existing current JOIN kernel. Python reads
/// `completed.root.records`; callers pass those records.
pub fn compiled_join_properties(
    records: &Records,
    record: &Record,
    output: &ProjectIRRelationalRowOutput,
    built: CompiledBuiltProperties<'_>,
    origin: &Arc<dyn ProjectGrainOriginAuthority>,
    references: &CompiledReferences,
) -> Properties {
    let uses: Vec<&Record> = _items(_get(record, "inputs"))
        .iter()
        .map(|a| _at(records, a))
        .collect();
    let producer = |use_: &Record| {
        _get(use_, "producer")
            .address()
            .unwrap_or_else(|| panic!("TypeError: compiled producer is not an address"))
            .clone()
    };
    let (left, right) = (
        compiled_join_input_properties(records, &uses[0].address, built),
        compiled_join_input_properties(records, &uses[1].address, built),
    );
    let input_uses: Vec<JoinUseRef> = uses
        .iter()
        .map(|item| JoinUseRef::Compiled(_reference(references, &item.address)))
        .collect();
    let kind = match _get(record, "kind") {
        Value::Str(text) => AuthoredJoinKind::from_value(text)
            .unwrap_or_else(|| panic!("ValueError: '{text}' is not a valid AuthoredJoinKind")),
        _ => panic!("ValueError: compiled JOIN kind is not text"),
    };
    let named_left = producer(uses[0]).kind != "join";
    if matches!(kind, AuthoredJoinKind::Semi | AuthoredJoinKind::Anti) {
        // The support and grain witness are the compiled `record`, no `_ADAPTERS` class: the
        // portable encoder fails closed on it either way, so they stay `Witness::Unset`.
        return resolved_left_subset_properties(
            &left,
            &right,
            output,
            &input_uses,
            &ProjectIRSupport::Opaque(Witness::Unset),
            &Witness::Unset,
            Some(origin),
            named_left,
        );
    }
    let matched_left = _compiled_matched_classes(records, record, &left, 0);
    let matched_right = _compiled_matched_classes(records, record, &right, 1);
    let right_keys = right.keys.clone();
    let forward_keys = if matched_right.is_empty() {
        Vec::new()
    } else {
        resolved_matching_keys(&right_keys, &matched_right)
    };
    let reverse_keys = if matched_left.is_empty() {
        Vec::new()
    } else {
        resolved_matching_keys(&left.keys, &matched_left)
    };
    let matched_set: HashSet<&ValueClass> = matched_left.iter().collect();
    let source_is_key = !matched_left.is_empty()
        && left
            .keys
            .iter()
            .any(|key| key.determinants.iter().collect::<HashSet<_>>() == matched_set);
    let predicate_forward_keys = resolved_matching_keys(
        &right_keys,
        &_compiled_predicate_matched_classes(records, record, &right, 1),
    );
    let predicate_reverse_keys = resolved_matching_keys(
        &left.keys,
        &_compiled_predicate_matched_classes(records, record, &left, 0),
    );
    resolved_join_properties(
        kind,
        &left,
        &right,
        output,
        &input_uses,
        &JoinNodeRef::Compiled(_reference(references, &record.address)),
        !forward_keys.is_empty()
            || !predicate_forward_keys.is_empty()
            || right.grain.state == ProjectGrainBasisState::Global,
        (source_is_key && !reverse_keys.is_empty())
            || !predicate_reverse_keys.is_empty()
            || left.grain.state == ProjectGrainBasisState::Global,
        &ProjectIRSupport::Opaque(Witness::Unset),
        &Witness::Unset,
        Some(origin),
        named_left,
        &compiled_local_reverse_sources(records, record, &left, built, references),
    )
}
