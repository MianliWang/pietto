#![deny(clippy::unwrap_used)]
//! Mirror of `pietto._project.project_current_joins` (`src/pietto/_project/project_current_joins.py`, 1123 lines; Pietto 191f0eed).
//!
//! Current direct-binary rows from exact authored facts, outside combined IR.
//! The compiled path returns schema errors for unavailable JOIN evidence.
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

use crate::_project::model::ProjectRowFieldNullability;
use crate::_project::project_current_join_inputs::{
    ProjectCurrentInputAuthority::ProjectEffectiveJoinInputAuthority, ProjectCurrentJoinInputScope,
    ProjectCurrentSourceField, require_current_input_properties,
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
    _is_join_factor, _universe_positions, JoinNodeRef, JoinUseRef,
    ProjectIRJoinUnavailableProperty,
};
use crate::_project::project_ir_properties::{
    ProjectIRJoinRowOutput, ProjectIRJoinedRowField, ProjectIRJoinedRowShape,
    ProjectIRProvidedNullExtension, ProjectIRProvidedPropertySlot,
};
use crate::_project::project_ir_relational_properties::{
    _add_key_facts, _compile_output_fd_index, _field_occurrences, _frontier, _image_fds, _key_fds,
    Images, JOIN_ALTERNATIVE_PAIRS, JOIN_KEY_PAIRS, OutputDependencies,
    ProjectIROutputCandidateKey, ProjectIROutputRelationalProperties, ProjectIROutputValueClass,
    ProjectIROutputValueFD, ProjectIRProvidedIntrinsicGrain, ProjectIRRelationalRowOutput,
    ProjectIRSupport, ProjectOutputFDs,
};
use crate::_project::project_join_conditions::{
    ProjectJoinCondition, ProjectJoinConditionSet, resolved_matching_keys,
};
use crate::_project::project_relationship_uses::{
    ProjectNonConcreteJoinUse, ProjectRelationBindingOccurrence, ProjectRelationJoinUseLedger,
};
use crate::_project::project_reliances::least;
use crate::_project::project_row_keys::ProjectRowUniquenessStrength;
use crate::moved::_project::project_query_block_ir::CompiledIRReference;
use crate::py::{ProjectIRProvidedNullExtensionOrProjectIRJoinUnavailableProperty, Witness};
use pietto_semantic::semantic::premises::Relied;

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

// The ledger and producer retain source order. Positions locate candidates.
// Membership still requires both the exact binding and the exact source field.
fn left_origin_id(
    earlier: &[Arc<ProjectRelationBindingOccurrence>],
    scope: Option<&ProjectCurrentJoinInputScope>,
    binding: &Arc<ProjectRelationBindingOccurrence>,
    original: &ProjectCurrentSourceField,
) -> Option<usize> {
    let position = usize::try_from(binding.identity.binding_position).ok()?;
    if !Arc::ptr_eq(earlier.get(position)?, binding) {
        return None;
    }
    let field = usize::try_from(original.field_position()).ok()?;
    let Some(scope) = scope else {
        return binding.output.as_ref()?.fields.get(field).map(ptr_id);
    };
    let input = scope.bindings.get(position)?;
    if !Arc::ptr_eq(&input.binding, binding) {
        return None;
    }
    let ProjectEffectiveJoinInputAuthority(authority) = input.authority.as_ref()?;
    authority
        .fields
        .get(field)
        .map(ProjectCurrentSourceField::id)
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
        let earlier = &environment.bindings[..environment.bindings.len().saturating_sub(1)];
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
            if left_origin_id(earlier, input_scope.as_deref(), binding, original)
                != Some(original.id())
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
    _matched_key(condition, &condition.r#use.target_binding).is_some()
}

/// The declared keys behind a key of `binding` that `condition` matches, where it matches one.
pub(crate) fn _matched_key(
    condition: &ProjectJoinCondition,
    binding: &Arc<ProjectRelationBindingOccurrence>,
) -> Option<Relied> {
    let keys: Vec<_> = (condition.key_matches.iter())
        .filter(|proof| Arc::ptr_eq(&proof.binding, binding))
        .map(|proof| proof.key.clone())
        .collect();
    least(&keys)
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
    let global = |side: &Properties| {
        (side.grain.state == ProjectGrainBasisState::Global).then(Relied::default)
    };
    let forward_at_most_one = global(right).or_else(|| _matched_key(&join.condition, target));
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
    let reverse_at_most_one =
        global(left).or_else(|| least(&resolved_matching_keys(&left.keys, &matched_left_classes)));
    let mut local_reverse_sources = Vec::new();
    if reverse_at_most_one.is_none()
        && matches!(kind, AuthoredJoinKind::Inner | AuthoredJoinKind::Right)
        && let ProjectIRRelationalRowOutput::ProjectIRJoinRowOutput(left_output) = &left.output
    {
        let mut introductions: Vec<(JoinUseRef, Relied)> = Vec::new();
        for ((binding, _original), current) in
            join.left_fields.iter().zip(&left_output.row_shape.fields)
        {
            let matched = (binding.as_ref()).and_then(|own| _matched_key(&join.condition, own));
            let introduction = JoinUseRef::Project(current.introduction_use.r#ref.clone());
            if let Some(relied) = matched
                && !introductions.iter().any(|(item, _)| *item == introduction)
            {
                introductions.push((introduction, relied));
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
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
pub fn resolved_join_properties(
    kind: AuthoredJoinKind,
    left: &Properties,
    right: &Properties,
    output: &ProjectIRRelationalRowOutput,
    input_uses: &[JoinUseRef],
    node_ref: &JoinNodeRef,
    forward_at_most_one: Option<Relied>,
    reverse_at_most_one: Option<Relied>,
    witness: &ProjectIRSupport,
    grain_witness: &Witness,
    origin_set: Option<&Arc<dyn ProjectGrainOriginAuthority>>,
    named_left_input: bool,
    local_reverse_sources: &[(Vec<ProjectGrainFactorIdentity>, Relied)],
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
    let left_keys = image_keys(
        &left.keys,
        &left_images,
        left_nulling,
        forward_at_most_one.as_ref(),
    );
    let right_keys = image_keys(
        &right.keys,
        &right_images,
        right_nulling,
        reverse_at_most_one.as_ref(),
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
    let mut keys: Vec<Arc<ProjectIROutputCandidateKey>> = if forward_at_most_one.is_some() {
        left_keys.clone()
    } else {
        Vec::new()
    };
    if reverse_at_most_one.is_some() {
        keys.extend(right_keys.iter().cloned());
    }
    // Past the first budget only keys that `main` pairs pair, and past the second only one
    // of them on each side, the first strict one if any: keys multiply over a chain of JOINs.
    let mut sides = [&left_keys, &right_keys].map(|keys| keys.iter().collect::<Vec<_>>());
    if sides[0].len() * sides[1].len() > JOIN_ALTERNATIVE_PAIRS {
        for keys in &mut sides {
            keys.retain(|key| !key.alternative);
        }
    }
    if sides[0].len() * sides[1].len() > JOIN_KEY_PAIRS {
        for keys in &mut sides {
            let first = keys.iter().copied();
            let first =
                first.min_by_key(|key| key.strength != ProjectRowUniquenessStrength::Strict);
            *keys = first.into_iter().collect();
        }
    }
    let [paired_left, paired_right] = sides;
    for lhs in paired_left {
        for &rhs in &paired_right {
            // Each image is in output order, with every left class before
            // every right class. The two sides have no classes in common.
            let determinants: Vec<ValueClass> = lhs
                .determinants
                .iter()
                .chain(&rhs.determinants)
                .cloned()
                .collect();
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
                alternative: lhs.alternative || rhs.alternative,
                // A pair holds where both of its keys hold.
                provenance: lhs.provenance.min(rhs.provenance),
                relied: lhs.relied.and(&rhs.relied),
            };
            key.__post_init__();
            keys.push(Arc::new(key));
        }
    }
    let frontier = _frontier(&keys);
    let left_ends = left_nulling || forward_at_most_one.is_none();
    let right_ends = right_nulling || reverse_at_most_one.is_none();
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
            (left.clone(), left_images, left_nulling, left_ends),
            (right.clone(), right_images, right_nulling, right_ends),
        ],
        left_nulling,
        witness,
    )
}

// Keep each side's output-local class image. Reusing a parent's facts
// directly would point to its output, and break proof and field identity.
// Then whether the JOIN NULL-extends the side, and whether the side's keys end
// there: no key of the output says what they do.
type DependencyInput = (Properties, IndexMap<ValueClass, ValueClass>, bool, bool);

enum DependencyOrigin {
    Join {
        inputs: Vec<DependencyInput>,
        left_nulling: bool,
        witness: ProjectIRSupport,
    },
    // Another output of a JOIN's row (`imaged_properties`).
    Image {
        source: Properties,
        images: Images,
        support: Option<Witness>,
    },
}

pub(crate) struct JoinDependencies {
    output: ProjectIRRelationalRowOutput,
    classes: Vec<ValueClass>,
    keys: Vec<Arc<ProjectIROutputCandidateKey>>,
    origin: DependencyOrigin,
    facts: OnceLock<Vec<Arc<ProjectIROutputValueFD>>>,
    pub(crate) indexed: OnceLock<ProjectOutputFDs>,
}

impl JoinDependencies {
    pub(crate) fn imaged(
        output: &ProjectIRRelationalRowOutput,
        classes: &[ValueClass],
        keys: &[Arc<ProjectIROutputCandidateKey>],
        source: &Properties,
        images: Images,
        support: Option<Witness>,
    ) -> Self {
        Self {
            output: output.clone(),
            classes: classes.to_vec(),
            keys: keys.to_vec(),
            origin: DependencyOrigin::Image {
                source: source.clone(),
                images,
                support,
            },
            facts: OnceLock::new(),
            indexed: OnceLock::new(),
        }
    }

    fn expand(&self) -> Vec<Arc<ProjectIROutputValueFD>> {
        fn facts_of(properties: &Properties) -> &Vec<Arc<ProjectIROutputValueFD>> {
            match &properties.dependencies {
                OutputDependencies::Ready(value) => &value.fds,
                OutputDependencies::Join(parent) => parent.facts(),
            }
        }
        let (inputs, left_nulling, witness) = match &self.origin {
            DependencyOrigin::Join {
                inputs,
                left_nulling,
                witness,
            } => (inputs, *left_nulling, witness),
            DependencyOrigin::Image {
                source,
                images,
                support,
            } => {
                return _image_fds(
                    facts_of(source),
                    &self.output,
                    &self.classes,
                    images,
                    support.as_ref(),
                    false,
                    &self.keys,
                );
            }
        };
        let positions = _universe_positions(&self.classes);
        let mut inherited = Vec::new();
        for (properties, images, weaken, ends) in inputs {
            let mut facts = facts_of(properties);
            let mut stated;
            if *ends {
                stated = facts.clone();
                let (output, classes) = (&properties.output, &properties.value_classes);
                _add_key_facts(output, classes, &properties.keys, &mut stated, true);
                facts = &stated;
            }
            for fact in facts {
                if fact.determinants.is_empty() && *weaken {
                    continue;
                }
                let strength =
                    if *weaken && (left_nulling || !fact.determinants.iter().all(_all_non_null)) {
                        ProjectRowUniquenessStrength::Lax
                    } else {
                        fact.strength
                    };
                if let Some(image) =
                    _image_fd(fact, images, &positions, &self.output, strength, witness)
                {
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
    fn resolve_inputs<'a>(&'a self) {
        let mut pending = vec![self];
        while let Some(&node) = pending.last() {
            let unread = |properties: &'a Properties| match &properties.dependencies {
                OutputDependencies::Join(parent) if parent.facts.get().is_none() => {
                    Some(parent.as_ref())
                }
                _ => None,
            };
            let parent = match &node.origin {
                DependencyOrigin::Join { inputs, .. } => inputs
                    .iter()
                    .find_map(|(properties, ..)| unread(properties)),
                DependencyOrigin::Image { source, .. } => unread(source),
            };
            if let Some(parent) = parent {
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
) -> Properties {
    let join = JoinDependencies {
        output: output.clone(),
        classes: classes.clone(),
        keys: if inputs.len() == 1 {
            Vec::new()
        } else {
            keys.clone()
        },
        origin: DependencyOrigin::Join {
            inputs,
            left_nulling,
            witness: witness.clone(),
        },
        facts: OnceLock::new(),
        indexed: OnceLock::new(),
    };
    // A current JOIN with no keys must not retain an otherwise unused witness
    // back to its owner.
    if keys.is_empty() {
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
        .map(|key| _image_key(key, &images, &classes, output, false, witness, None))
        .collect();
    let grain = _grain(
        output,
        &left.grain,
        &right.grain,
        &input_uses[0],
        &input_uses[1],
        &[],
        &[],
        None,
        None,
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
        vec![(left.clone(), images, false, false)],
        false,
        witness,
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
    ) -> Result<Arc<ProjectIRJoinInputUseOccurrence>, pyvalue::PyError> {
        let invalid = || {
            crate::_project::model::value_error(
                "Current introduction requires exact binding membership.",
            )
        };
        let position = usize::try_from(binding.identity.binding_position).map_err(|_| invalid())?;
        if !self
            .ledger
            .bindings
            .get(position)
            .is_some_and(|retained| Arc::ptr_eq(retained, binding))
        {
            return Err(invalid());
        }
        self.binding_introductions
            .get(position)
            .cloned()
            .ok_or_else(invalid)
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

/// py: `_project/project_current_joins.py:1017`
///
/// Every matched input's complete active factor group, in grain order.
pub fn _local_reverse_factor_groups(
    grain: &ProjectIRProvidedIntrinsicGrain,
    introductions: &[(JoinUseRef, Relied)],
) -> Vec<(Vec<ProjectGrainFactorIdentity>, Relied)> {
    if introductions.is_empty() {
        return Vec::new();
    }
    let mut groups: Vec<(JoinUseRef, Vec<ProjectGrainFactorIdentity>, Relied)> = Vec::new();
    for factor in &grain.active {
        if !_is_join_factor(factor) {
            continue;
        }
        let introduction = _introduction_use(factor);
        let Some((_, relied)) = introductions.iter().find(|(item, _)| *item == introduction) else {
            continue;
        };
        match groups.iter_mut().find(|(key, _, _)| *key == introduction) {
            Some((_, group, _)) => group.push(factor.clone()),
            None => groups.push((introduction, vec![factor.clone()], relied.clone())),
        }
    }
    (groups.into_iter())
        .map(|(_, group, relied)| (group, relied))
        .collect()
}

pub use compiled::*;

mod compiled {
    #![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use pietto_project_base::_project::project_compiled_schema::{
        _carried, Address, LATEST_ROW, Record, Records, SchemaError, Value, is_join_law,
        positive_comparisons, predicate_equalities,
    };

    type Checked<T> = Result<T, SchemaError>;
    const INVALID: SchemaError = SchemaError::Python("ValueError");

    fn lookup<'a>(records: &'a Records, address: &Address) -> Checked<&'a Record> {
        let record = records
            .get(address)
            .ok_or(SchemaError::Python("KeyError"))?;
        if &record.address != address {
            return Err(INVALID);
        }
        Ok(record)
    }

    fn address(value: &Value) -> Checked<&Address> {
        value.address().ok_or(SchemaError::Python("AttributeError"))
    }

    fn items(value: &Value) -> Checked<&[Value]> {
        value.tuple().ok_or(SchemaError::Python("TypeError"))
    }

    fn pair(value: &Value) -> Checked<&[Value; 2]> {
        items(value)?.try_into().map_err(|_| INVALID)
    }

    fn ordinal(record: &Record) -> Checked<i64> {
        match record.get("ordinal")? {
            Value::Int(n) if *n >= 0 => Ok(*n),
            Value::Int(_) => Err(INVALID),
            _ => Err(SchemaError::Python("TypeError")),
        }
    }

    fn producer<'a>(records: &'a Records, use_: &Address) -> Checked<&'a Address> {
        if use_.kind != "use" {
            return Err(INVALID);
        }
        address(lookup(records, use_)?.get("producer")?)
    }

    /// Inspect the producer of this input only. Stop at a declaration boundary
    /// without asking for any of the other declaration's inputs or properties.
    pub fn compiled_grouped_input<'a>(
        records: &'a Records,
        use_: &Address,
    ) -> Checked<Option<&'a Record>> {
        let mut record = lookup(records, producer(records, use_)?)?;
        if record.address.kind == "source" {
            return Ok(None);
        }
        let owner = address(record.get("owner")?)?;
        // A simple path cannot take more steps than there are records.
        for _ in 0..records.len() {
            match record.address.kind.as_str() {
                "row" | "window" | "result" if address(record.get("owner")?)? == owner => {
                    record = lookup(records, address(record.get("input")?)?)?;
                }
                "aggregate" if address(record.get("owner")?)? == owner => {
                    let Value::Str(mode) = record.get("mode")? else {
                        return Err(SchemaError::Python("TypeError"));
                    };
                    return match mode.as_str() {
                        "grouped" => Ok(Some(record)),
                        "global" => Ok(None),
                        _ => Err(INVALID),
                    };
                }
                _ => return Ok(None),
            }
        }
        Err(INVALID)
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
    ) -> Checked<Properties> {
        let properties = built(producer(records, use_)?)?;
        let Some(aggregate) = compiled_grouped_input(records, use_)? else {
            return Ok(properties);
        };
        let group = built(&aggregate.address)?.grain.active.clone();
        let rows = built(address(aggregate.get("input")?)?)?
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
            return Ok(properties);
        }
        let mut grain = (**grain).clone();
        grain.dependencies = kept;
        grain.__post_init__();
        let replaced = ProjectIROutputRelationalProperties {
            grain: Arc::new(grain),
            ..(*properties).clone()
        };
        replaced.__post_init__();
        Ok(Arc::new(replaced))
    }

    /// The classes of one input matched by authored equalities.
    pub fn _compiled_matched_classes(
        records: &Records,
        record: &Record,
        incoming: &ProjectIROutputRelationalProperties,
        side: usize,
    ) -> Checked<Vec<ValueClass>> {
        let [left, right] = pair(record.get("inputs")?)?;
        let (field, input) = match side {
            0 => ("left", left),
            1 => ("right", right),
            _ => return Err(INVALID),
        };
        let mut positions = HashSet::new();
        for item in items(record.get("equalities")?)? {
            let equality = lookup(records, address(item)?)?;
            let read = lookup(records, address(equality.get(field)?)?)?;
            if address(equality.get("owner")?)? != &record.address || read.get("use")? != input {
                return Err(INVALID);
            }
            let port = lookup(records, address(read.get("port")?)?)?;
            positions.insert(ordinal(port)?);
        }
        Ok(_classes_at(&incoming.value_classes, &positions))
    }

    /// Visit the read on the requested side of each positive two-sided equality,
    /// preserving the original equality order and both operand orientations.
    fn matched_ports(
        records: &Records,
        record: &Record,
        side: usize,
        mut visit: impl FnMut(&Value) -> Checked<()>,
    ) -> Checked<()> {
        let [left, right] = pair(record.get("inputs")?)?;
        let (own, other) = match side {
            0 => (left, right),
            1 => (right, left),
            _ => return Err(INVALID),
        };
        for equality in predicate_equalities(records, record)? {
            let [first, second] = pair(equality.get("operands")?)?;
            let a = lookup(records, address(first)?)?;
            let b = lookup(records, address(second)?)?;
            for (read, peer) in [(a, b), (b, a)] {
                if read.get("use")? == own && peer.get("use")? == other {
                    visit(read.get("port")?)?;
                }
            }
        }
        Ok(())
    }

    pub fn _compiled_predicate_matched_classes(
        records: &Records,
        record: &Record,
        incoming: &ProjectIROutputRelationalProperties,
        side: usize,
    ) -> Checked<Vec<ValueClass>> {
        let mut positions = HashSet::new();
        matched_ports(records, record, side, |port| {
            positions.insert(ordinal(lookup(records, address(port)?)?)?);
            Ok(())
        })?;
        Ok(_classes_at(&incoming.value_classes, &positions))
    }

    /// py: `_project/project_current_joins.py:1007`
    ///
    /// `current_forward_at_most_one` for a compiled JOIN: a key of its right
    /// input is matched by the JOIN's equalities.
    pub fn compiled_forward_at_most_one(
        records: &Records,
        record: &Record,
        right: &ProjectIROutputRelationalProperties,
    ) -> Checked<bool> {
        let matched = _compiled_matched_classes(records, record, right, 1)?;
        let predicate_matched = _compiled_predicate_matched_classes(records, record, right, 1)?;
        Ok(!resolved_matching_keys(&right.keys, &matched).is_empty()
            || !resolved_matching_keys(&right.keys, &predicate_matched).is_empty())
    }

    /// py: `_project/project_current_joins.py:1111`
    ///
    /// `current_grouped_key_match` for a compiled JOIN: its `on` equalities match
    /// every GROUP BY key of a grouped right input.
    pub fn compiled_grouped_key_match(
        records: &Records,
        record: &Record,
        right: &ProjectIROutputRelationalProperties,
    ) -> Checked<bool> {
        let [_, rhs] = pair(record.get("inputs")?)?;
        if compiled_grouped_input(records, address(rhs)?)?.is_none() {
            return Ok(false);
        }
        let mut matched = _compiled_matched_classes(records, record, right, 1)?;
        matched.extend(_compiled_predicate_matched_classes(
            records, record, right, 1,
        )?);
        Ok(!resolved_matching_keys(&right.keys, &matched).is_empty())
    }

    /// `ProjectJoinCondition::latest_one` for a compiled JOIN: its law is an asof JOIN's, and its
    /// equalities and its time match a key of its right source. `verify_export` holds the law
    /// against the plan, and the SQL is written only from the whole latest-row condition.
    pub fn compiled_latest_one(
        records: &Records,
        record: &Record,
        right: &ProjectIROutputRelationalProperties,
    ) -> Checked<bool> {
        if !matches!(record.get("law")?, Value::Str(law) if law == LATEST_ROW) {
            return Ok(false);
        }
        let [_, rhs] = pair(record.get("inputs")?)?;
        let mut positions = HashSet::new();
        for test in positive_comparisons(records, record.get("predicate")?, &["==", ">=", "<="])? {
            for read in items(test.get("operands")?)? {
                let read = lookup(records, address(read)?)?;
                if read.get("use")? == rhs {
                    positions.insert(ordinal(lookup(records, address(read.get("port")?)?)?)?);
                }
            }
        }
        let matched = _classes_at(&right.value_classes, &positions);
        Ok(!resolved_matching_keys(&right.keys, &matched).is_empty())
    }

    /// `built[address].properties.relational` of one compiled producer (the compiled
    /// lane owns `built`).
    pub type CompiledBuiltProperties<'a> = &'a dyn Fn(&Address) -> Checked<Properties>;

    /// `references`: each compiled record's IR reference.
    pub type CompiledReferences = IndexMap<Arc<Address>, Arc<CompiledIRReference>>;

    fn reference(
        references: &CompiledReferences,
        address: &Address,
    ) -> Checked<Arc<CompiledIRReference>> {
        let item = references
            .get(address)
            .ok_or(SchemaError::Python("KeyError"))?;
        if item.kind != address.kind || item.position != address.position {
            return Err(INVALID);
        }
        Ok(item.clone())
    }

    /// Re-derive local input keys without bounding the accumulated left row.
    pub fn compiled_local_reverse_sources(
        records: &Records,
        record: &Record,
        left: &ProjectIROutputRelationalProperties,
        built: CompiledBuiltProperties<'_>,
        references: &CompiledReferences,
    ) -> Checked<Vec<(Vec<ProjectGrainFactorIdentity>, Relied)>> {
        if !is_join_law(record.get("law")?)
            || !matches!(record.get("kind")?, Value::Str(kind) if matches!(kind.as_str(), "inner" | "right"))
        {
            return Ok(Vec::new());
        }
        let [left_use, _] = pair(record.get("inputs")?)?;
        let mut fields: IndexMap<Address, HashSet<i64>> = IndexMap::new();
        matched_ports(records, record, 0, |port| {
            let (binding, chain) = _carried(records, record.get("owner")?, port)?;
            if let Some((last, prefix)) = chain.split_last() {
                if prefix.iter().any(|step| step.address == last.address) {
                    return Err(INVALID);
                }
                let input = if binding.is_none() {
                    left_use
                } else {
                    &binding
                };
                fields
                    .entry(address(input)?.clone())
                    .or_default()
                    .insert(ordinal(last)?);
            }
            Ok(())
        })?;
        let mut introductions: Vec<(JoinUseRef, Relied)> = Vec::new();
        for (input, positions) in &fields {
            let properties = built(producer(records, input)?)?;
            let matched = _classes_at(&properties.value_classes, positions);
            if !resolved_matching_keys(&properties.keys, &matched).is_empty() {
                let introduction = JoinUseRef::Compiled(reference(references, input)?);
                if !introductions.iter().any(|(item, _)| *item == introduction) {
                    introductions.push((introduction, Relied::default()));
                }
            }
        }
        Ok(_local_reverse_factor_groups(&left.grain, &introductions))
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
    ) -> Checked<Properties> {
        let [lhs, rhs] = pair(record.get("inputs")?)?;
        let (lhs, rhs) = (address(lhs)?, address(rhs)?);
        for (position, input) in [(0, lhs), (1, rhs)] {
            let usage = lookup(records, input)?;
            if address(usage.get("consumer")?)? != &record.address || ordinal(usage)? != position {
                return Err(INVALID);
            }
        }
        let left = compiled_join_input_properties(records, lhs, built)?;
        let right = compiled_join_input_properties(records, rhs, built)?;
        let input_uses = [
            JoinUseRef::Compiled(reference(references, lhs)?),
            JoinUseRef::Compiled(reference(references, rhs)?),
        ];
        let Value::Str(kind) = record.get("kind")? else {
            return Err(INVALID);
        };
        let kind = AuthoredJoinKind::from_value(kind).ok_or(INVALID)?;
        let named_left = producer(records, lhs)?.kind != "join";
        if matches!(kind, AuthoredJoinKind::Semi | AuthoredJoinKind::Anti) {
            // The support and grain witness are the compiled `record`, no `_ADAPTERS` class: the
            // portable encoder fails closed on it either way, so they stay `Witness::Unset`.
            return Ok(resolved_left_subset_properties(
                &left,
                &right,
                output,
                &input_uses,
                &ProjectIRSupport::Opaque(Witness::Unset),
                &Witness::Unset,
                Some(origin),
                named_left,
            ));
        }
        let matched_left = _compiled_matched_classes(records, record, &left, 0)?;
        let matched_right = _compiled_matched_classes(records, record, &right, 1)?;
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
            &_compiled_predicate_matched_classes(records, record, &right, 1)?,
        );
        let predicate_reverse_keys = resolved_matching_keys(
            &left.keys,
            &_compiled_predicate_matched_classes(records, record, &left, 0)?,
        );
        Ok(resolved_join_properties(
            kind,
            &left,
            &right,
            output,
            &input_uses,
            &JoinNodeRef::Compiled(reference(references, &record.address)?),
            // Compiled records name no declaration: their reliances are records of their own.
            (!forward_keys.is_empty()
                || !predicate_forward_keys.is_empty()
                || right.grain.state == ProjectGrainBasisState::Global)
                .then(Relied::default),
            ((source_is_key && !reverse_keys.is_empty())
                || !predicate_reverse_keys.is_empty()
                || left.grain.state == ProjectGrainBasisState::Global)
                .then(Relied::default),
            &ProjectIRSupport::Opaque(Witness::Unset),
            &Witness::Unset,
            Some(origin),
            named_left,
            &compiled_local_reverse_sources(records, record, &left, built, references)?,
        ))
    }
}
