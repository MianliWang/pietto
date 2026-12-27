//! Mirror of `pietto._project.project_join_conditions` (`src/pietto/_project/project_join_conditions.py`, 1251 lines; Pietto 191f0eed).
//!
//! Private pre-match condition facts; no JOIN output or operation admission.
//! `raise ValueError(msg)` on an invariant is `panic!("ValueError: msg")`.
//! A Python back-reference (a field's environment, a condition's root set, an
//! equality's condition) is a `Weak` beside a method of the same name that
//! upgrades it, so the immutable graph has no `Arc` cycle; constructors build
//! the owner with `Arc::new_cyclic`.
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

use std::cell::LazyCell;
use std::collections::{BTreeSet, HashSet};
use std::sync::{Arc, Weak};

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, AuthoredJoinKind, Definition, Expr, Id, NameExpr, NodeId, ShapeDef, ShapeItem, Span,
};
use pietto_diag::errors::{Diagnostic, Severity};
use pietto_semantic::_asof_join as asof;
use pietto_semantic::_flat_relational_admission::availability_diagnostic;
use pietto_semantic::py::AsofFormOrAsofRefusal;
use pietto_semantic::semantic::aggregates::{child_expressions, contains_semantic_aggregate};
use pietto_semantic::semantic::existence_generators::{written_binding, written_read};
use pietto_semantic::semantic::expressions::{
    _UNKNOWN_VALUE_TYPE, infer_row_expression, is_unknown_function_call,
};
use pietto_semantic::semantic::joins as semantic_joins;
use pietto_semantic::semantic::model::{
    RelationshipCallInfo, RowSchema, TypeKind, ValueType, ValueTypeKind,
};
use pietto_semantic::semantic::predicate_checks::_check_bool_expression;
use pietto_semantic::semantic::premises::SourceKey;

use crate::_project::existence_values::{
    ProjectAnyField, ProjectAnyValue, analyze_any_values, join_binder, join_binders,
    validate_any_values,
};
use crate::_project::model::ProjectRowFieldNullability;
use crate::_project::module_catalog::occ_def_raw;
use crate::_project::project_current_join_inputs::{
    ProjectCurrentNullingCause, ProjectCurrentPreMatchInputs, ProjectCurrentSourceField,
};
use crate::_project::project_ir_relational_properties::{
    ProjectIROutputCandidateKey, ProjectIROutputRelationalProperties, ProjectIROutputValueClass,
    ProjectIRSupport,
};
use crate::_project::project_relationship_predicates::{
    ProjectRelationshipPredicateCatalog, ProjectRelationshipPredicateExpression,
    bind_project_relationship_predicates,
};
use crate::_project::project_relationship_uses::{
    _derived_definition, _final_output, ProjectJoinUseState, ProjectNonConcreteJoinUse,
    ProjectRelationBindingOccurrence, ProjectRelationJoinUseLedger, ProjectRelationshipUseSet,
    project_join_binding_visible, project_join_blocking_bindings, project_join_combination_error,
    project_join_mode, validate_project_join_input_bindings,
};
use crate::_project::project_scalar_references::_name_expr;
use crate::_project::row_expression_type_facts::{
    is_nested_relation_field, list_suggestion, nested_value_diagnostic,
    project_row_field_to_semantic_value_type, scalar_field_reference_leaves,
};
use crate::py::{
    DefinitionOrValuesRelationDefEtcab6652 as OccDef, NameExprOrDottedNameExpr,
    ProjectAnyRowBindingOrProjectRelationBindingOccurrenceEtc091b0c as AnyBinding,
    ProjectRowFieldOrProjectJoinConditionFieldEtc1f7dc7 as AnySourceField,
};

/// A Python `StrEnum` with its member values (`ALL`, `value`, ordered by value).
macro_rules! str_enum {
    ($(#[$m:meta])* $name:ident { $($variant:ident = $value:literal),* $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum $name { $( $variant, )* }
        impl $name {
            pub const ALL: &'static [Self] = &[$( Self::$variant, )*];
            pub fn value(self) -> &'static str {
                match self { $( Self::$variant => $value, )* }
            }
        }
        impl PartialOrd for $name {
            fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
                Some(self.cmp(other))
            }
        }
        impl Ord for $name {
            fn cmp(&self, other: &Self) -> std::cmp::Ordering {
                self.value().cmp(other.value())
            }
        }
    };
}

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
    ProjectJoinConditionEnvironment,
    ProjectJoinConditionField,
    ProjectJoinConditionReference,
    ProjectJoinCondition,
    ProjectJoinConditionEquality,
    ProjectJoinConditionKeyMatch,
    ProjectJoinNullRejection,
    ProjectJoinConditionSet,
    ProjectJoinConditionCompletion
);

str_enum! {
    /// py: `_project/project_join_conditions.py:91` — condition evaluation
    /// scopes reserved by the Phase-62 architecture.
    ProjectRelationshipConditionScope {
        RelationshipBaseMatch = "relationship_base_match",
        JoinLocalOnRefinement = "join_local_on_refinement",
        PostJoinFilter = "post_join_filter",
        GenericJoinMatch = "generic_join_match",
    }
}

str_enum! {
    /// py: `_project/project_join_conditions.py:100`
    ProjectRelationshipMinimumBound {
        ZeroAllowed = "zero_allowed",
        AtLeastOne = "at_least_one",
    }
}

str_enum! {
    /// py: `_project/project_join_conditions.py:105`
    ProjectRelationshipMaximumBound {
        AtMostZero = "at_most_zero",
        AtMostOne = "at_most_one",
        UnboundedByOne = "unbounded_by_one",
    }
}

str_enum! {
    /// py: `_project/project_join_conditions.py:130`
    ProjectJoinConditionState {
        Ready = "ready",
        Invalid = "invalid",
        Unavailable = "unavailable",
    }
}

str_enum! {
    /// py: `_project/project_join_conditions.py:136`
    ProjectJoinReferenceState {
        Resolved = "resolved",
        Unknown = "unknown",
        Forward = "forward",
        Ambiguous = "ambiguous",
        Unavailable = "unavailable",
    }
}

/// py: `_project/project_join_conditions.py:111`
///
/// All exact target keys covered by the complete matched class vector.
pub fn resolved_matching_keys(
    keys: &[Arc<ProjectIROutputCandidateKey>],
    matched_classes: &[Arc<ProjectIROutputValueClass>],
) -> Vec<Arc<ProjectIROutputCandidateKey>> {
    // No key, that of at most one row neither, when the vector is empty.
    keys.iter()
        .filter(|key| {
            !matched_classes.is_empty()
                && key
                    .determinants
                    .iter()
                    .all(|item| matched_classes.iter().any(|matched| matched == item))
        })
        .cloned()
        .collect()
}

/// py: `_project/project_join_conditions.py:117`
pub fn _condition_conjuncts(ast: &Ast, expression: Expr) -> Vec<Expr> {
    // Iterative, so an `and` chain of any length keeps its source order.
    let mut conjuncts: Vec<Expr> = Vec::new();
    let mut pending = vec![expression];
    while let Some(current) = pending.pop() {
        match current {
            Expr::BinaryExpr(id) if ast.get(id).operator == "and" => {
                let node = ast.get(id);
                pending.extend([node.right, node.left]);
            }
            _ => conjuncts.push(current),
        }
    }
    conjuncts
}

/// py: `_project/project_join_conditions.py:143`
pub fn _diagnostic(span: &Span, message: impl Into<pyvalue::PyStr>, code: &str) -> Arc<Diagnostic> {
    let mut diagnostic = (*availability_diagnostic(span, message)).clone();
    diagnostic.code = code.to_owned();
    Arc::new(diagnostic)
}

const PIE_S2335: &str = "PIE-S2335";

fn node_span(ast: &Ast, node: NodeId) -> &Span {
    ast.node(node).span().expect("a Node has a span")
}

/// py: `_project/project_join_conditions.py:147`
pub fn _exact_member<T>(item: &Arc<T>, retained: &[Arc<T>]) -> bool {
    retained.iter().any(|member| Arc::ptr_eq(item, member))
}

/// py: `_project/project_join_conditions.py:151`
pub type _InputRow = (
    Arc<ProjectRelationBindingOccurrence>,
    ProjectCurrentSourceField,
    ProjectRowFieldNullability,
    Vec<ProjectCurrentNullingCause>,
);

fn leaf_raw(leaf: &NameExprOrDottedNameExpr) -> NodeId {
    match leaf {
        NameExprOrDottedNameExpr::NameExpr(id) => id.raw(),
        NameExprOrDottedNameExpr::DottedNameExpr(id) => id.raw(),
    }
}

/// py: `_project/project_join_conditions.py:159`
///
/// The bare-name arguments of unknown function calls in `expression` that
/// name a JOIN input, such as the rows of a call of a relationship the
/// module does not declare: rows, not field references. Typing reports the
/// call (PIE-S2103).
pub fn _unknown_call_rows(
    ast: &Ast,
    expression: Expr,
    bindings: &BTreeSet<String>,
) -> Vec<Id<NameExpr>> {
    let mut rows: Vec<Id<NameExpr>> = Vec::new();
    let mut pending = vec![expression];
    while let Some(node) = pending.pop() {
        if let Expr::CallExpr(call) = node
            && is_unknown_function_call(ast, call)
        {
            rows.extend(
                ast.get(call)
                    .arguments
                    .iter()
                    .filter_map(|argument| match argument {
                        Expr::NameExpr(id) if bindings.contains(&ast.get(*id).name) => Some(*id),
                        _ => None,
                    }),
            );
        }
        pending.extend(child_expressions(ast, node));
    }
    rows
}

fn join_position(r#use: &ProjectNonConcreteJoinUse) -> usize {
    usize::try_from(r#use.identity.join_position).expect("a JOIN position is not negative")
}

/// py: `_project/project_join_conditions.py:181`
///
/// Replay only existing input nullability, without allocating prefix IR.
///
/// A prior JOIN blocks the accumulated left input: no authored JOIN joins by
/// itself, so its eventual shape/effective output is deliberately not
/// guessed at this boundary.
pub fn _input_rows(
    ast: &Ast,
    roots: &Arc<ProjectRelationshipUseSet>,
    ledger: &Arc<ProjectRelationJoinUseLedger>,
    r#use: &Arc<ProjectNonConcreteJoinUse>,
) -> (Vec<_InputRow>, Vec<Arc<ProjectRelationBindingOccurrence>>) {
    let position = join_position(r#use);
    let bindings: Vec<&Arc<ProjectRelationBindingOccurrence>> =
        ledger.bindings.iter().take(position + 2).collect();
    let prior = &ledger.uses[..position.min(ledger.uses.len())];
    let mut rows: Vec<_InputRow> = Vec::new();
    for binding in &bindings {
        let output = match (&binding.output, &binding.target) {
            (Some(output), _) => Some(output.clone()),
            (None, Some(target)) if binding.state == ProjectJoinUseState::Ambiguous => {
                _final_output(&roots.relational, target)
            }
            _ => None,
        };
        let Some(output) = output else {
            continue;
        };
        if !project_join_binding_visible(ast, binding, prior) {
            continue;
        }
        for item in &output.fields {
            rows.push((
                (*binding).clone(),
                ProjectCurrentSourceField::ProjectIROutputFieldOccurrence(item.clone()),
                item.effective_nullability,
                Vec::new(),
            ));
        }
    }
    let blocked = bindings
        .iter()
        .enumerate()
        .filter(|(index, binding)| {
            binding.state != ProjectJoinUseState::Concrete || (position != 0 && *index <= position)
        })
        .map(|(_, binding)| (*binding).clone())
        .collect();
    (rows, blocked)
}

/// What a condition's root set gives its environment while the set itself
/// is still being built (`Arc::new_cyclic`).
struct ConditionRoot<'a> {
    set: &'a Weak<ProjectJoinConditionSet>,
    uses: &'a Arc<ProjectRelationshipUseSet>,
    predicate_expressions: &'a [Arc<ProjectRelationshipPredicateExpression>],
}

/// py: `_project/project_join_conditions.py:220`
pub struct ProjectJoinConditionEnvironment {
    pub root: Weak<ProjectJoinConditionSet>,
    pub ledger: Arc<ProjectRelationJoinUseLedger>,
    pub r#use: Arc<ProjectNonConcreteJoinUse>,
    pub inputs: Option<Arc<ProjectCurrentPreMatchInputs>>,
    pub bindings: Vec<Arc<ProjectRelationBindingOccurrence>>,
    pub source_candidates: Vec<Arc<ProjectRelationBindingOccurrence>>,
    pub blocked_bindings: Vec<Arc<ProjectRelationBindingOccurrence>>,
    pub fields: Vec<Arc<ProjectJoinConditionField>>,
    pub _rows: Vec<_InputRow>,
    pub predicate_expression: Option<Arc<ProjectRelationshipPredicateExpression>>,
    pub expression: Option<Expr>,
    pub reference_leaves: Vec<NameExprOrDottedNameExpr>,
    /// Row arguments of unknown calls: no reference, typed unknown silently.
    pub unknown_call_rows: Vec<Id<NameExpr>>,
    pub existence_values: Vec<Arc<ProjectAnyValue>>,
}
impl ProjectJoinConditionEnvironment {
    /// py: line 239 (`__post_init__`)
    fn new(
        ast: &Ast,
        root: &ConditionRoot<'_>,
        ledger: Arc<ProjectRelationJoinUseLedger>,
        r#use: Arc<ProjectNonConcreteJoinUse>,
        inputs: Option<Arc<ProjectCurrentPreMatchInputs>>,
    ) -> Arc<Self> {
        if !_exact_member(&ledger, &root.uses.ledgers) || !_exact_member(&r#use, &ledger.uses) {
            panic!("ValueError: Condition environment requires exact root/ledger/use membership.");
        }
        let (rows, blocked) = match &inputs {
            None => _input_rows(ast, root.uses, &ledger, &r#use),
            Some(inputs) => {
                if !Arc::ptr_eq(&inputs.scope.uses, root.uses)
                    || !Arc::ptr_eq(&inputs.scope.ledger, &ledger)
                    || !Arc::ptr_eq(&inputs.r#use, &r#use)
                {
                    panic!(
                        "ValueError: Current condition inputs require exact use/root membership."
                    );
                }
                (inputs.rows.clone(), inputs.blocked_bindings.clone())
            }
        };
        let bindings: Vec<Arc<ProjectRelationBindingOccurrence>> = ledger
            .bindings
            .iter()
            .take(join_position(&r#use) + 2)
            .cloned()
            .collect();
        // A JOIN with `on` and a CROSS JOIN read the accumulated row rooted at
        // the FROM input; a JOIN without `on` has no source input to read.
        let source_candidates =
            if matches!(project_join_mode(ast, r#use.clause).as_str(), "M3" | "M5") {
                vec![ledger.bindings[0].clone()]
            } else {
                Vec::new()
            };
        let on_clause = ast.get(r#use.clause).on_clause;
        let matches: Vec<&Arc<ProjectRelationshipPredicateExpression>> = root
            .predicate_expressions
            .iter()
            .filter(|item| {
                Arc::ptr_eq(&item.owner, &ledger.owner)
                    && on_clause.is_some_and(|on| item.context == on.raw())
            })
            .collect();
        if matches.len() > 1 {
            panic!("ValueError: JOIN ON requires one exact predicate expression occurrence.");
        }
        let normalized = matches.first().map(|item| (*item).clone());
        let expression = match &normalized {
            Some(normalized) => Some(normalized.expression),
            None => on_clause.map(|on| ast.get(on).expression),
        };
        let unknown_call_rows = match expression {
            None => Vec::new(),
            Some(expression) => _unknown_call_rows(
                ast,
                expression,
                &bindings
                    .iter()
                    .map(|binding| binding.name.clone())
                    .collect(),
            ),
        };
        let row_ids: HashSet<Id<NameExpr>> = unknown_call_rows.iter().copied().collect();
        let reference_leaves = match expression {
            None => Vec::new(),
            Some(expression) => match &normalized {
                Some(normalized) => normalized.scalar_references(ast),
                None => scalar_field_reference_leaves(ast, expression),
            }
            .into_iter()
            .filter(|leaf| {
                !matches!(leaf, NameExprOrDottedNameExpr::NameExpr(id) if row_ids.contains(id))
            })
            .collect(),
        };
        Arc::new_cyclic(|environment| {
            let fields: Vec<Arc<ProjectJoinConditionField>> = (0..rows.len())
                .map(|position| {
                    ProjectJoinConditionField::new(environment.clone(), position, &rows)
                })
                .collect();
            let mut existence_values = Vec::new();
            if let (Some(on), Some(expression)) = (on_clause, expression) {
                let outer_fields: Vec<Arc<ProjectAnyField>> = fields
                    .iter()
                    .map(|item| {
                        let field = ProjectAnyField {
                            binding: AnyBinding::ProjectRelationBindingOccurrence(
                                item.binding.clone(),
                            ),
                            source_field: AnySourceField::ProjectJoinConditionField(item.clone()),
                        };
                        field.__post_init__();
                        Arc::new(field)
                    })
                    .collect();
                existence_values = analyze_any_values(
                    ast,
                    &root.uses.semantic_result,
                    &ledger.owner,
                    ast.get(on).expression,
                    expression,
                    &outer_fields,
                    &[],
                    inputs
                        .as_ref()
                        .map(|inputs| inputs.scope.available_entries.as_slice())
                        .unwrap_or_default(),
                    normalized
                        .as_ref()
                        .map(|normalized| normalized.any_expressions.as_slice())
                        .unwrap_or_default(),
                    normalized
                        .as_ref()
                        .map(|normalized| normalized.any_bindings.as_slice()),
                    normalized
                        .as_ref()
                        .map(|normalized| normalized.failed_calls.as_slice())
                        .unwrap_or_default(),
                );
            }
            if let Some(expression) = expression {
                validate_any_values(ast, &ledger.owner, expression, &existence_values);
            }
            Self {
                root: root.set.clone(),
                ledger,
                r#use,
                inputs,
                bindings,
                source_candidates,
                blocked_bindings: blocked,
                fields,
                _rows: rows,
                predicate_expression: normalized,
                expression,
                reference_leaves,
                unknown_call_rows,
                existence_values,
            }
        })
    }

    /// `self.root`.
    pub fn root(&self) -> Arc<ProjectJoinConditionSet> {
        self.root
            .upgrade()
            .expect("a condition environment's root set is alive")
    }
}

/// py: `_project/project_join_conditions.py:350`
pub struct ProjectJoinConditionField {
    pub environment: Weak<ProjectJoinConditionEnvironment>,
    pub position: i64,
    pub binding: Arc<ProjectRelationBindingOccurrence>,
    pub input_field: ProjectCurrentSourceField,
    pub nullability: ProjectRowFieldNullability,
    pub null_extensions: Vec<ProjectCurrentNullingCause>,
    pub value_type: Arc<ValueType>,
}
impl ProjectJoinConditionField {
    /// py: line 359 (`__post_init__`); `rows` is the environment's `_rows`.
    pub fn new(
        environment: Weak<ProjectJoinConditionEnvironment>,
        position: usize,
        rows: &[_InputRow],
    ) -> Arc<Self> {
        let Some((binding, member, nullability, nulling)) = rows.get(position) else {
            panic!("ValueError: Pre-match field requires an exact input-field position.");
        };
        Arc::new(Self {
            environment,
            position: i64::try_from(position).expect("under 2**63 fields"),
            binding: binding.clone(),
            input_field: member.clone(),
            nullability: *nullability,
            null_extensions: nulling.clone(),
            value_type: project_row_field_to_semantic_value_type(
                &member.evidence(),
                *nullability,
                false,
            ),
        })
    }

    /// `self.environment`.
    pub fn environment(&self) -> Arc<ProjectJoinConditionEnvironment> {
        self.environment
            .upgrade()
            .expect("a condition field's environment is alive")
    }
}

/// py: `_project/project_join_conditions.py:380`
pub struct ProjectJoinConditionReference {
    pub environment: Arc<ProjectJoinConditionEnvironment>,
    pub position: i64,
    pub expression: NameExprOrDottedNameExpr,
    pub binding_candidates: Vec<Arc<ProjectRelationBindingOccurrence>>,
    pub candidates: Vec<Arc<ProjectJoinConditionField>>,
    pub state: ProjectJoinReferenceState,
    pub target: Option<Arc<ProjectJoinConditionField>>,
}
impl ProjectJoinConditionReference {
    /// py: line 389 (`__post_init__`)
    pub fn new(
        ast: &Ast,
        environment: &Arc<ProjectJoinConditionEnvironment>,
        position: usize,
    ) -> Arc<Self> {
        let env = environment;
        if env.expression.is_none() {
            panic!("ValueError: Reference requires an exact authored ON environment.");
        }
        let Some(expression) = env.reference_leaves.get(position).cloned() else {
            panic!("ValueError: Reference requires an exact expression occurrence.");
        };
        let (parts, name): (&[String], &str) = match expression {
            NameExprOrDottedNameExpr::NameExpr(id) => (&[], &ast.get(id).name),
            NameExprOrDottedNameExpr::DottedNameExpr(id) => {
                let parts = &ast.get(id).parts;
                (parts, parts.last().map_or("", String::as_str))
            }
        };
        let qualified = !parts.is_empty();
        let bindings: Vec<Arc<ProjectRelationBindingOccurrence>> = env
            .bindings
            .iter()
            .filter(|binding| !qualified || (parts.len() == 2 && binding.name == parts[0]))
            .cloned()
            .collect();
        let mut candidates: Vec<Arc<ProjectJoinConditionField>> = env
            .fields
            .iter()
            .filter(|item| {
                _exact_member(&item.binding, &bindings) && item.input_field.evidence().name == name
            })
            .cloned()
            .collect();
        // As in a single file, keep collisions with the generator's own field,
        // but never read a missing field from the row that its name hides.
        if !qualified
            && let Some(binder) = join_binder(ast, env.r#use.clause)
            && !candidates
                .iter()
                .any(|item| Arc::ptr_eq(&item.binding, &env.r#use.target_binding))
        {
            candidates.retain(|item| item.binding.name != binder);
        }
        let later: Vec<Arc<ProjectRelationBindingOccurrence>> = env.ledger.bindings
            [env.bindings.len().min(env.ledger.bindings.len())..]
            .iter()
            .filter(|binding| !parts.is_empty() && binding.name == parts[0])
            .cloned()
            .collect();
        let state = if (qualified && bindings.len() > 1) || candidates.len() > 1 {
            ProjectJoinReferenceState::Ambiguous
        } else if bindings
            .iter()
            .any(|binding| _exact_member(binding, &env.blocked_bindings))
        {
            ProjectJoinReferenceState::Unavailable
        } else if candidates.is_empty() {
            if later.is_empty() {
                ProjectJoinReferenceState::Unknown
            } else {
                ProjectJoinReferenceState::Forward
            }
        } else if candidates[0].value_type.kind == ValueTypeKind::Unknown {
            ProjectJoinReferenceState::Unavailable
        } else {
            ProjectJoinReferenceState::Resolved
        };
        let target = (candidates.len() == 1 && state == ProjectJoinReferenceState::Resolved)
            .then(|| candidates[0].clone());
        Arc::new(Self {
            environment: environment.clone(),
            position: i64::try_from(position).expect("under 2**63 references"),
            expression,
            binding_candidates: if bindings.is_empty() { later } else { bindings },
            candidates,
            state,
            target,
        })
    }
}

/// py: `_project/project_join_conditions.py:460`
///
/// An ON read without one target, named as a single file names it.
pub fn _reference_diagnostic(
    ast: &Ast,
    reference: &Arc<ProjectJoinConditionReference>,
    binders: &IndexMap<String, String>,
) -> Arc<Diagnostic> {
    let state = reference.state;
    let span = node_span(ast, leaf_raw(&reference.expression));
    if state == ProjectJoinReferenceState::Unavailable {
        // Of the reads without a type, only one of an output that is None in every row has a
        // binding whose relation reports no error.
        let none = reference.candidates.first().and_then(|item| {
            let binding = written_binding(&item.binding.name, binders);
            item.input_field.evidence().none_read(binding)
        });
        let message = none.map_or_else(
            || "JOIN ON reference is unavailable.".to_owned(),
            |none| format!("JOIN ON reference is unavailable: {none}"),
        );
        return _diagnostic(span, &message, PIE_S2335);
    }
    let mut message = format!(
        "JOIN ON reference is {}: {}",
        state.value(),
        written_read(ast, (&reference.expression).into(), binders)
    );
    let names: Vec<String> = reference
        .candidates
        .iter()
        .map(|item| {
            let binding = written_binding(&item.binding.name, binders);
            format!("{binding}.{}", item.input_field.evidence().name)
        })
        .collect();
    let distinct: HashSet<&String> = names.iter().collect();
    if state == ProjectJoinReferenceState::Ambiguous
        && distinct.len() == names.len()
        && names.len() > 1
    {
        message += &format!("; write {}", semantic_joins::_or_names(&names));
    }
    _diagnostic(span, &message, PIE_S2335)
}

/// py: `_project/project_join_conditions.py:484`
pub struct ProjectJoinCondition {
    pub root: Weak<ProjectJoinConditionSet>,
    pub ledger: Arc<ProjectRelationJoinUseLedger>,
    pub r#use: Arc<ProjectNonConcreteJoinUse>,
    pub inputs: Option<Arc<ProjectCurrentPreMatchInputs>>,
    pub environment: Arc<ProjectJoinConditionEnvironment>,
    pub mode: String,
    pub scope: Option<ProjectRelationshipConditionScope>,
    pub expression: Option<Expr>,
    pub conjuncts: Vec<Expr>,
    pub references: Vec<Arc<ProjectJoinConditionReference>>,
    pub mandatory_equalities: Vec<Arc<ProjectJoinConditionEquality>>,
    pub match_inputs: Vec<(
        Arc<ProjectRelationBindingOccurrence>,
        Arc<ProjectIROutputRelationalProperties>,
    )>,
    pub key_matches: Vec<Arc<ProjectJoinConditionKeyMatch>>,
    pub value_type: Option<Arc<ValueType>>,
    pub value_types: IndexMap<Expr, Arc<ValueType>>,
    pub state: ProjectJoinConditionState,
    pub ready: bool,
    pub diagnostics: Vec<Arc<Diagnostic>>,
    /// The diagnostics that only say a blocked input binding is unavailable.
    pub unavailable_diagnostics: Vec<Arc<Diagnostic>>,
    pub null_rejections: Vec<Arc<ProjectJoinNullRejection>>,
}
impl ProjectJoinCondition {
    /// py: line 513 (`__post_init__`)
    fn new(
        ast: &Ast,
        root: &ConditionRoot<'_>,
        ledger: Arc<ProjectRelationJoinUseLedger>,
        r#use: Arc<ProjectNonConcreteJoinUse>,
        inputs: Option<Arc<ProjectCurrentPreMatchInputs>>,
    ) -> Arc<Self> {
        let env = ProjectJoinConditionEnvironment::new(
            ast,
            root,
            ledger.clone(),
            r#use.clone(),
            inputs.clone(),
        );
        let clause_id = r#use.clause;
        let clause = ast.get(clause_id);
        let mode = project_join_mode(ast, clause_id);
        let expression = env.expression;
        let scope = expression.map(|_| ProjectRelationshipConditionScope::GenericJoinMatch);
        let conjuncts = expression
            .map(|expression| _condition_conjuncts(ast, expression))
            .unwrap_or_default();
        let references: Vec<Arc<ProjectJoinConditionReference>> = match expression {
            Some(_) => (0..env.reference_leaves.len())
                .map(|position| ProjectJoinConditionReference::new(ast, &env, position))
                .collect(),
            None => Vec::new(),
        };
        let mut diagnostics: Vec<Arc<Diagnostic>> = env
            .predicate_expression
            .as_ref()
            .map(|predicate| predicate.diagnostics.clone())
            .unwrap_or_default();
        // A typed ANY restates its rejected calls' errors, which the record owns.
        let owned: HashSet<*const Diagnostic> = diagnostics.iter().map(Arc::as_ptr).collect();
        for value in &env.existence_values {
            diagnostics.extend(
                value
                    .diagnostics
                    .iter()
                    .filter(|item| !owned.contains(&Arc::as_ptr(item)))
                    .cloned(),
            );
        }
        let mut combination = project_join_combination_error(ast, clause_id);
        if combination.is_none() && clause.asof {
            let clauses: Vec<Id<pietto_ast::ast_nodes::JoinClause>> = match r#use
                .target_binding
                .owner
                .definition
            {
                OccDef::Definition(Definition::TableDef(id)) => ast.get(id).join_clauses.clone(),
                OccDef::Definition(Definition::QueryDef(id)) => ast.get(id).join_clauses.clone(),
                _ => Vec::new(),
            };
            let position = clauses
                .iter()
                .position(|item| *item == clause_id)
                .unwrap_or(0);
            if clauses[..position].iter().any(|item| ast.get(*item).asof) {
                combination = Some(asof::ASOF_SECOND_MESSAGE.to_owned());
            }
        }
        if let Some(combination) = combination {
            diagnostics.push(_diagnostic(&clause.span, &combination, "PIE-S2336"));
        }
        // A JOIN with `on` and a CROSS JOIN read the FROM input; a JOIN without
        // `on` has no source input, since no relationship joins by itself.
        let mut unavailable = !env.blocked_bindings.is_empty() || env.source_candidates.len() != 1;
        // A relationship call's row argument that names an input with no
        // relation to read only says that input is unavailable.
        let blocked_names: HashSet<&str> = env
            .blocked_bindings
            .iter()
            .map(|binding| binding.name.as_str())
            .collect();
        let mut unavailable_diagnostics: Vec<Arc<Diagnostic>> = Vec::new();
        for failure in env
            .predicate_expression
            .iter()
            .flat_map(|predicate| &predicate.failed_calls)
        {
            for argument in &ast.get(failure.expression).arguments {
                let Expr::NameExpr(argument) = *argument else {
                    continue;
                };
                let argument = ast.get(argument);
                if !blocked_names.contains(argument.name.as_str()) {
                    continue;
                }
                unavailable_diagnostics.extend(
                    failure
                        .diagnostics
                        .iter()
                        .filter(|diagnostic| {
                            diagnostic
                                .message
                                .starts_with("Unavailable row argument for ")
                                && (diagnostic.location.line, diagnostic.location.column)
                                    == (
                                        i64::from(argument.span.line),
                                        i64::from(argument.span.column),
                                    )
                        })
                        .cloned(),
                );
            }
        }
        // A JOIN without `on` that is INNER or LEFT keeps its own projection.
        if unavailable
            && (expression.is_some()
                || !matches!(
                    clause.kind,
                    AuthoredJoinKind::Inner | AuthoredJoinKind::Left
                ))
        {
            if env.source_candidates.is_empty()
                && r#use.target_binding.output.is_some()
                && project_join_blocking_bindings(ast, &ledger, &r#use).is_empty()
            {
                diagnostics.push(_diagnostic(
                    &clause.span,
                    "JOIN source binding is unknown.",
                    PIE_S2335,
                ));
            } else {
                let diagnostic = _diagnostic(
                    &clause.span,
                    "JOIN pre-match input or relationship authority is unavailable.",
                    PIE_S2335,
                );
                unavailable_diagnostics.push(diagnostic.clone());
                diagnostics.push(diagnostic);
            }
        }
        let mut value_types: IndexMap<Expr, Arc<ValueType>> = IndexMap::new();
        for value in &env.existence_values {
            for (expression, value_type) in &value.value_types {
                value_types.insert(*expression, value_type.clone());
            }
        }
        for row in &env.unknown_call_rows {
            value_types.insert(Expr::NameExpr(*row), _UNKNOWN_VALUE_TYPE.clone());
        }
        let binders = LazyCell::new(|| join_binders(ast, clause_id));
        for reference in &references {
            if reference.candidates.len() == 1
                && is_nested_relation_field(Some(&reference.candidates[0].input_field.evidence()))
            {
                // A collected relation has no value to compare (PIE-S2805).
                diagnostics.push(_nested_reference_diagnostic(
                    ast,
                    &binders,
                    &ledger,
                    &r#use,
                    &reference.expression,
                ));
            } else if let Some(target) = &reference.target {
                value_types.insert(_name_expr(&reference.expression), target.value_type.clone());
            } else {
                diagnostics.push(_reference_diagnostic(ast, reference, &binders));
                if reference.state == ProjectJoinReferenceState::Unavailable {
                    unavailable_diagnostics.push(diagnostics.last().expect("pushed").clone());
                }
            }
        }
        let mut value_type = None;
        if let Some(expression) = expression {
            // The author wrote no such JOIN, but a test in `where`.
            let tested = matches!(clause.kind, AuthoredJoinKind::Semi | AuthoredJoinKind::Anti);
            if contains_semantic_aggregate(ast, expression) {
                let place = if tested { "ANY predicates" } else { "JOIN ON" };
                diagnostics.push(_diagnostic(
                    node_span(ast, expression.raw()),
                    format!("Aggregate expressions are unavailable in {place}."),
                    PIE_S2335,
                ));
            } else if references
                .iter()
                .all(|reference| reference.target.is_some())
            {
                let empty_row = Arc::new(RowSchema {
                    fields: IndexMap::new(),
                    is_unknown: false,
                    joined: false,
                });
                let failed_calls = env
                    .predicate_expression
                    .as_ref()
                    .map(|predicate| predicate.failed_calls.as_slice())
                    .unwrap_or_default();
                #[allow(clippy::unnecessary_mut_passed)]
                // the kernel appends to `diagnostics` (a Python list out-parameter)
                let inferred = infer_row_expression(
                    ast,
                    expression,
                    &empty_row,
                    &mut value_types,
                    &mut diagnostics,
                    true,
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                    failed_calls,
                );
                if let Some(predicate_diagnostic) = _check_bool_expression(
                    ast,
                    expression,
                    if tested { "ANY" } else { "JOIN ON" },
                    &value_types,
                    None,
                    true,
                    None,
                    None,
                ) {
                    diagnostics.push(predicate_diagnostic);
                }
                if inferred.kind == ValueTypeKind::Unknown && diagnostics.is_empty() {
                    // An `any(...)` whose input has no row says why, or
                    // follows a failure that is reported.
                    if env.existence_values.iter().any(|value| {
                        value.value_type.kind != ValueTypeKind::Known
                            && value.diagnostics.is_empty()
                    }) {
                        unavailable = true;
                    } else {
                        diagnostics.push(_diagnostic(
                            node_span(ast, expression.raw()),
                            "JOIN ON expression type is unavailable.",
                            PIE_S2335,
                        ));
                    }
                }
                value_type = Some(inferred);
            }
        }
        let has_error = |diagnostics: &[Arc<Diagnostic>]| {
            diagnostics
                .iter()
                .any(|diagnostic| diagnostic.severity == Severity::Error)
        };
        if clause.asof && expression.is_some() && !unavailable && !has_error(&diagnostics) {
            // A conjunct with its own error gets no form message.
            if let Err(refused) = asof_key(ast, &r#use, &env, &references) {
                diagnostics.push(refused);
            }
        }
        let state = if has_error(&diagnostics) {
            ProjectJoinConditionState::Invalid
        } else if unavailable {
            ProjectJoinConditionState::Unavailable
        } else {
            ProjectJoinConditionState::Ready
        };
        let ready = state == ProjectJoinConditionState::Ready;
        Arc::new_cyclic(|condition| {
            let mut this = Self {
                root: root.set.clone(),
                ledger,
                r#use,
                inputs,
                environment: env,
                mode,
                scope,
                expression,
                conjuncts,
                references,
                mandatory_equalities: Vec::new(),
                match_inputs: Vec::new(),
                key_matches: Vec::new(),
                value_type,
                value_types,
                state,
                ready,
                diagnostics,
                unavailable_diagnostics,
                null_rejections: Vec::new(),
            };
            this.mandatory_equalities = this
                .conjuncts
                .iter()
                .enumerate()
                .filter(|(_, conjunct)| ready && _equality_fields(ast, &this, **conjunct).is_some())
                .map(|(position, _)| {
                    ProjectJoinConditionEquality::new(ast, condition.clone(), &this, position)
                })
                .collect();
            this.match_inputs = this
                .environment
                .bindings
                .iter()
                .filter_map(|binding| {
                    _matching_properties(&this, binding)
                        .map(|properties| (binding.clone(), properties))
                })
                .collect();
            let mut key_matches = Vec::new();
            if ready && !this.mandatory_equalities.is_empty() {
                for (binding, properties) in &this.match_inputs {
                    for key in resolved_matching_keys(
                        &properties.keys,
                        &_matched_classes(&this, binding, properties),
                    ) {
                        key_matches.push(ProjectJoinConditionKeyMatch::new(
                            condition.clone(),
                            &this,
                            binding.clone(),
                            key,
                        ));
                    }
                }
            }
            this.key_matches = key_matches;
            let mut null_rejections = Vec::new();
            if ready {
                for (position, conjunct) in this.conjuncts.iter().enumerate() {
                    for reference in &this.references {
                        if _null_rejection_reason(ast, *conjunct, reference).is_some() {
                            null_rejections.push(ProjectJoinNullRejection::new(
                                ast,
                                condition.clone(),
                                &this,
                                position,
                                reference.clone(),
                            ));
                        }
                    }
                }
            }
            this.null_rejections = null_rejections;
            this
        })
    }

    /// `self.root`.
    pub fn root(&self) -> Arc<ProjectJoinConditionSet> {
        self.root
            .upgrade()
            .expect("a JOIN condition's root set is alive")
    }

    /// `dataclasses.replace(self, ledger=..., use=..., inputs=...)`: the init fields rerun
    /// through `__post_init__` against this condition's root set.
    pub fn replaced(
        &self,
        ast: &Ast,
        ledger: Arc<ProjectRelationJoinUseLedger>,
        r#use: Arc<ProjectNonConcreteJoinUse>,
        inputs: Option<Arc<ProjectCurrentPreMatchInputs>>,
    ) -> Arc<Self> {
        let set = self.root();
        let root = ConditionRoot {
            set: &self.root,
            uses: &set.uses,
            predicate_expressions: &set.predicate_expressions,
        };
        Self::new(ast, &root, ledger, r#use, inputs)
    }
}

/// py: `_project/project_join_conditions.py:742`
///
/// An asof JOIN's form, flat inputs, time and key types and uniqueness,
/// as a single file checks them: the declared key that leaves one latest row.
///
/// # Errors
/// PIE-S2336 or PIE-S2386.
pub fn asof_key(
    ast: &Ast,
    r#use: &Arc<ProjectNonConcreteJoinUse>,
    env: &Arc<ProjectJoinConditionEnvironment>,
    references: &[Arc<ProjectJoinConditionReference>],
) -> Result<SourceKey, Arc<Diagnostic>> {
    let clause_id = r#use.clause;
    let clause = ast.get(clause_id);
    let target = &r#use.target_binding;
    let mut earlier: Vec<String> = Vec::new();
    for item in &env.fields {
        if !Arc::ptr_eq(&item.binding, target) && !earlier.contains(&item.binding.name) {
            earlier.push(item.binding.name.clone());
        }
    }
    let first = earlier
        .first()
        .cloned()
        .unwrap_or_else(|| target.name.clone());
    let form = match asof::asof_form(ast, clause_id, &earlier, &first) {
        AsofFormOrAsofRefusal::AsofRefusal(refusal) => {
            return Err(_diagnostic(&refusal.span, &refusal.message, "PIE-S2336"));
        }
        AsofFormOrAsofRefusal::AsofForm(form) => form,
    };
    if asof::collects_or_unnests(ast, occ_def_raw(&target.owner.definition))
        || env.fields.iter().any(|item| {
            !Arc::ptr_eq(&item.binding, target)
                && is_nested_relation_field(Some(&item.input_field.evidence()))
        })
    {
        return Err(_diagnostic(
            &clause.span,
            "Do the asof JOIN in a query with only flat fields first.",
            "PIE-S2336",
        ));
    }
    let types: IndexMap<NodeId, Arc<ValueType>> = references
        .iter()
        .filter_map(|reference| {
            reference
                .target
                .as_ref()
                .map(|target| (leaf_raw(&reference.expression), target.value_type.clone()))
        })
        .collect();
    let canonical = |leaf: NodeId| -> Option<String> {
        types
            .get(&leaf)
            .filter(|found| found.resolved_type.kind == TypeKind::Builtin)
            .map(|found| found.resolved_type.name.clone())
    };
    for (left, right) in &form.keys {
        let message = asof::key_type_message(canonical(left.raw()).as_deref())
            .or_else(|| asof::key_type_message(canonical(right.raw()).as_deref()));
        if let Some(message) = message {
            return Err(_diagnostic(
                &asof::conjunct_span(ast, &(*left, *right)),
                &message,
                "PIE-S2336",
            ));
        }
    }
    if let Some(message) = asof::time_type_message(
        canonical(form.time.0.raw()).as_deref(),
        canonical(form.time.1.raw()).as_deref(),
    ) {
        return Err(_diagnostic(
            &asof::conjunct_span(ast, &form.time),
            &message,
            "PIE-S2336",
        ));
    }
    let source =
        target
            .target
            .as_ref()
            .and_then(|target| match target.target_occurrence.definition {
                OccDef::Definition(Definition::SourceDef(id)) => Some(id),
                _ => None,
            });
    let Some((source, shape_name)) =
        source.and_then(|source| Some((source, ast.get(source).shape_name.clone()?)))
    else {
        return Err(_diagnostic(
            &clause.span,
            asof::ASOF_SOURCE_MESSAGE,
            "PIE-S2386",
        ));
    };
    let shape = _key_shape(
        target
            .output
            .as_ref()
            .map(|output| output.keys.as_slice())
            .unwrap_or_default(),
    );
    let uniques: Vec<(String, Vec<String>)> = shape
        .map(|shape| {
            ast.get(shape)
                .uniques()
                .into_iter()
                .map(|item| {
                    let unique = ast.get(item);
                    (unique.name.clone(), unique.field_names.clone())
                })
                .collect()
        })
        .unwrap_or_default();
    let earlier_fields: Vec<(String, Vec<String>)> = earlier
        .iter()
        .map(|name| {
            let mut fields: Vec<String> = Vec::new();
            for item in &env.fields {
                let field = item.input_field.evidence().name.clone();
                if item.binding.name == *name && !fields.contains(&field) {
                    fields.push(field);
                }
            }
            (name.clone(), fields)
        })
        .collect();
    let items: Vec<String> = match shape {
        Some(shape) => ast
            .get(shape)
            .items
            .iter()
            .map(|item| shape_item_name(ast, *item))
            .collect(),
        None => {
            let mut names: Vec<String> = Vec::new();
            for item in &env.fields {
                let field = item.input_field.evidence().name.clone();
                if Arc::ptr_eq(&item.binding, target) && !names.contains(&field) {
                    names.push(field);
                }
            }
            names
        }
    };
    let shape_label = shape.map_or(shape_name, |shape| ast.get(shape).name.clone());
    let key = asof::unique_key(
        ast,
        &form,
        &first,
        &target.name,
        &shape_label,
        &uniques,
        &earlier_fields,
        &items,
    )
    .map_err(|message| _diagnostic(&clause.span, &message, "PIE-S2386"))?;
    if !asof::lowered(ast, clause_id) {
        // Only the latest-row test keeps one joined row; fail closed without it.
        return Err(_diagnostic(
            &clause.span,
            "A project takes an asof JOIN only in a table or query without a `let NAME:` block \
             whose FROM is not a table function: do the asof JOIN in one first, and read it \
             with `from`.",
            "PIE-S2336",
        ));
    }
    let key = shape.and_then(|shape| ast.get(shape).uniques().get(key).copied());
    key.map(|key| (source, key))
        .ok_or_else(|| _diagnostic(&clause.span, asof::ASOF_SOURCE_MESSAGE, "PIE-S2386"))
}

fn shape_item_name(ast: &Ast, item: ShapeItem) -> String {
    match item {
        ShapeItem::FieldDef(id) => ast.get(id).name.clone(),
        ShapeItem::CheckDef(id) => ast.get(id).name.clone(),
        ShapeItem::UniqueDef(id) => ast.get(id).name.clone(),
        ShapeItem::IndexDef(id) => ast.get(id).name.clone(),
    }
}

/// py: `_project/project_join_conditions.py:841`
///
/// The shape whose declared UNIQUE supports one of `keys`, or None.
pub fn _key_shape(keys: &[Arc<ProjectIROutputCandidateKey>]) -> Option<Id<ShapeDef>> {
    use crate::_project::project_row_keys::ProjectRowUniquenessEvidence;
    // Python's breadth-first `getattr` walk: only a key fact's evidence has a
    // `declaration`, and only keys, FDs and key facts have `supports`.
    enum Pending {
        Support(ProjectIRSupport),
        Evidence(Arc<ProjectRowUniquenessEvidence>),
    }
    let mut pending: std::collections::VecDeque<Pending> = keys
        .iter()
        .map(|key| Pending::Support(ProjectIRSupport::Key(key.clone())))
        .collect();
    while let Some(item) = pending.pop_front() {
        match item {
            Pending::Evidence(evidence) => {
                if let crate::py::DefinitionOrValuesRelationDefEtcab6652::Definition(
                    pietto_ast::ast_nodes::Definition::ShapeDef(shape),
                ) = evidence.declaration.shape_occurrence.definition
                {
                    return Some(shape);
                }
            }
            Pending::Support(ProjectIRSupport::Key(key)) => {
                pending.extend(key.supports.iter().cloned().map(Pending::Support));
            }
            Pending::Support(ProjectIRSupport::Fd(fact)) => {
                pending.extend(fact.supports.iter().cloned().map(Pending::Support));
            }
            Pending::Support(ProjectIRSupport::CandidateKeyFact(fact)) => {
                pending.extend(fact.supports.iter().cloned().map(Pending::Evidence));
            }
            Pending::Support(_) => {}
        }
    }
    None
}

/// py: `_project/project_join_conditions.py:856`
///
/// PIE-S2805 for one read of a nested field in a JOIN condition. The SEMI or
/// ANTI JOIN that an ANY before a later JOIN becomes is an ANY test, and its
/// row is named as written.
fn _nested_reference_diagnostic(
    ast: &Ast,
    binders: &IndexMap<String, String>,
    ledger: &Arc<ProjectRelationJoinUseLedger>,
    r#use: &Arc<ProjectNonConcreteJoinUse>,
    leaf: &NameExprOrDottedNameExpr,
) -> Arc<Diagnostic> {
    let owner = &ledger.owner;
    let on_clause = ast.get(r#use.clause).on_clause;
    let leaf_expression = _name_expr(leaf);
    let suggestion = list_suggestion(
        ast,
        leaf_expression,
        &_derived_definition(owner),
        on_clause.map(|on| ast.get(on).expression),
        owner.let_position.is_some(),
    );
    if !binders.is_empty() {
        let reference = written_read(ast, leaf.into(), binders);
        return nested_value_diagnostic(
            ast,
            leaf_expression,
            "an ANY test",
            Some(&reference),
            suggestion.as_deref(),
        );
    }
    nested_value_diagnostic(ast, leaf_expression, "JOIN ON", None, suggestion.as_deref())
}

/// py: `_project/project_join_conditions.py:886`
pub fn _equality_fields(
    ast: &Ast,
    condition: &ProjectJoinCondition,
    expression: Expr,
) -> Option<(
    Arc<ProjectJoinConditionField>,
    Arc<ProjectJoinConditionField>,
)> {
    let Expr::ComparisonExpr(comparison) = expression else {
        return None;
    };
    let comparison = ast.get(comparison);
    if comparison.operator != "==" {
        return None;
    }
    let side = |operand: Expr| -> Option<Arc<ProjectJoinConditionField>> {
        let found: Vec<&Arc<ProjectJoinConditionField>> = condition
            .references
            .iter()
            .filter(|reference| leaf_raw(&reference.expression) == operand.raw())
            .filter_map(|reference| reference.target.as_ref())
            .collect();
        (found.len() == 1).then(|| found[0].clone())
    };
    let left = side(comparison.left);
    let right = side(comparison.right);
    let (left, right) = (left?, right?);
    // Only an `==` that keeps a key's distinctions matches a key (PL.134).
    pietto_semantic::semantic::join_fanout::keeps_key_distinctions(
        Some(&left.input_field.evidence().resolved_type.name),
        Some(&right.input_field.evidence().resolved_type.name),
    )
    .then_some((left, right))
}

/// py: `_project/project_join_conditions.py:903`
///
/// One mandatory ON equality with exact fields and every predicate call it
/// comes from; a hand-written equality comes from none.
pub struct ProjectJoinConditionEquality {
    pub condition: Weak<ProjectJoinCondition>,
    pub conjunct_position: i64,
    pub comparison: Id<pietto_ast::ast_nodes::ComparisonExpr>,
    pub left: Arc<ProjectJoinConditionField>,
    pub right: Arc<ProjectJoinConditionField>,
    pub calls: Vec<Arc<RelationshipCallInfo>>,
}
impl ProjectJoinConditionEquality {
    /// py: line 915 (`__post_init__`); `draft` is the condition being built.
    fn new(
        ast: &Ast,
        condition: Weak<ProjectJoinCondition>,
        draft: &ProjectJoinCondition,
        conjunct_position: usize,
    ) -> Arc<Self> {
        if !draft.ready || conjunct_position >= draft.conjuncts.len() {
            panic!("ValueError: Match equality requires an exact ready ON conjunct.");
        }
        let comparison = draft.conjuncts[conjunct_position];
        let (Some((left, right)), Expr::ComparisonExpr(comparison)) =
            (_equality_fields(ast, draft, comparison), comparison)
        else {
            panic!("ValueError: Match equality requires two exactly resolved field reads.");
        };
        let calls = draft
            .environment
            .predicate_expression
            .iter()
            .flat_map(|predicate| &predicate.calls)
            .filter(|call| call.mandatory_equalities.contains(&comparison))
            .cloned()
            .collect();
        Arc::new(Self {
            condition,
            conjunct_position: i64::try_from(conjunct_position).expect("under 2**63 conjuncts"),
            comparison,
            left,
            right,
            calls,
        })
    }

    /// `self.condition`.
    pub fn condition(&self) -> Arc<ProjectJoinCondition> {
        self.condition
            .upgrade()
            .expect("a match equality's condition is alive")
    }
}

/// py: `_project/project_join_conditions.py:946`
pub fn _matching_properties(
    condition: &ProjectJoinCondition,
    binding: &Arc<ProjectRelationBindingOccurrence>,
) -> Option<Arc<ProjectIROutputRelationalProperties>> {
    // The properties whose keys an `on` matches: a historical input's, or a
    // completed input's once its region materializes it (PL.61 (1)).
    let properties = binding.output.clone();
    let Some(inputs) = &condition.inputs else {
        return properties;
    };
    let positions: Vec<usize> = (0..inputs.scope.bindings.len())
        .filter(|i| Arc::ptr_eq(&inputs.scope.bindings[*i].binding, binding))
        .collect();
    let [position] = positions[..] else {
        return None;
    };
    let authority = inputs.scope.bindings[position].authority.as_ref()?;
    if let Some(historical) = authority.historical_properties() {
        return properties.filter(|properties| Arc::ptr_eq(&historical, properties));
    }
    inputs.materialized.get(position).cloned()
}

/// py: `_project/project_join_conditions.py:965`
pub fn _binding_equalities(
    condition: &ProjectJoinCondition,
    binding: &Arc<ProjectRelationBindingOccurrence>,
) -> Vec<(
    Arc<ProjectJoinConditionEquality>,
    Arc<ProjectJoinConditionField>,
)> {
    let target = &condition.r#use.target_binding;
    let mut found = Vec::new();
    for equality in &condition.mandatory_equalities {
        for (own, other) in [
            (&equality.left, &equality.right),
            (&equality.right, &equality.left),
        ] {
            let own_target = Arc::ptr_eq(binding, target);
            let other_target = Arc::ptr_eq(&other.binding, target);
            if Arc::ptr_eq(&own.binding, binding) && own_target != other_target {
                found.push((equality.clone(), own.clone()));
            }
        }
    }
    found
}

/// py: `_project/project_join_conditions.py:984`
pub fn _matched_classes(
    condition: &ProjectJoinCondition,
    binding: &Arc<ProjectRelationBindingOccurrence>,
    properties: &Arc<ProjectIROutputRelationalProperties>,
) -> Vec<Arc<ProjectIROutputValueClass>> {
    // A field of the binding's own properties, or the current field of a
    // materialized input at its position.
    let positions: HashSet<i64> = _binding_equalities(condition, binding)
        .iter()
        .map(|(_, field)| field.input_field.field_position())
        .collect();
    properties
        .value_classes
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

/// py: `_project/project_join_conditions.py:995`
///
/// A complete declared input key constrained by this ON's cross-input
/// equalities. Extra filters can only reduce matches; no existence/coverage
/// is asserted.
pub struct ProjectJoinConditionKeyMatch {
    pub condition: Weak<ProjectJoinCondition>,
    pub binding: Arc<ProjectRelationBindingOccurrence>,
    pub key: Arc<ProjectIROutputCandidateKey>,
    pub properties: Arc<ProjectIROutputRelationalProperties>,
    pub equalities: Vec<Arc<ProjectJoinConditionEquality>>,
    pub minimum: ProjectRelationshipMinimumBound,
    pub maximum: ProjectRelationshipMaximumBound,
}
impl ProjectJoinConditionKeyMatch {
    /// py: line 1013 (`__post_init__`); `draft` is the condition being built.
    pub fn new(
        condition: Weak<ProjectJoinCondition>,
        draft: &ProjectJoinCondition,
        binding: Arc<ProjectRelationBindingOccurrence>,
        key: Arc<ProjectIROutputCandidateKey>,
    ) -> Arc<Self> {
        if !draft.ready || !_exact_member(&binding, &draft.environment.bindings) {
            panic!("ValueError: Key match requires an exact ready ON input occurrence.");
        }
        let candidates: Vec<&Arc<ProjectIROutputRelationalProperties>> = draft
            .match_inputs
            .iter()
            .filter(|(item, _)| Arc::ptr_eq(item, &binding))
            .map(|(_, properties)| properties)
            .collect();
        let properties = (candidates.len() == 1).then(|| candidates[0].clone());
        let Some(properties) = properties.filter(|properties| {
            _exact_member(&key, &properties.keys)
                && _exact_member(
                    &key,
                    &resolved_matching_keys(
                        &properties.keys,
                        &_matched_classes(draft, &binding, properties),
                    ),
                )
        }) else {
            panic!("ValueError: Key match requires a complete exact input key.");
        };
        let equalities = _binding_equalities(draft, &binding)
            .into_iter()
            .map(|(equality, _)| equality)
            .collect();
        Arc::new(Self {
            condition,
            binding,
            key,
            properties,
            equalities,
            minimum: ProjectRelationshipMinimumBound::ZeroAllowed,
            maximum: ProjectRelationshipMaximumBound::AtMostOne,
        })
    }

    /// `self.condition`.
    pub fn condition(&self) -> Arc<ProjectJoinCondition> {
        self.condition
            .upgrade()
            .expect("a key match's condition is alive")
    }
}

/// py: `_project/project_join_conditions.py:1052`
pub fn _null_rejection_reason(
    ast: &Ast,
    conjunct: Expr,
    reference: &Arc<ProjectJoinConditionReference>,
) -> Option<String> {
    reference.target.as_ref()?;
    let leaf = leaf_raw(&reference.expression);
    if conjunct.raw() == leaf {
        return Some("true_boolean_operand".to_owned());
    }
    match conjunct {
        Expr::ComparisonExpr(id)
            if ast.get(id).left.raw() == leaf || ast.get(id).right.raw() == leaf =>
        {
            Some("strict_comparison_operand".to_owned())
        }
        Expr::IsNullExpr(id) if ast.get(id).negated && ast.get(id).value.raw() == leaf => {
            Some("is_not_null_operand".to_owned())
        }
        _ => None,
    }
}

/// py: `_project/project_join_conditions.py:1069`
pub struct ProjectJoinNullRejection {
    pub condition: Weak<ProjectJoinCondition>,
    pub conjunct_position: i64,
    pub reference: Arc<ProjectJoinConditionReference>,
    pub reason: String,
    pub field: Arc<ProjectJoinConditionField>,
}
impl ProjectJoinNullRejection {
    /// py: line 1076 (`__post_init__`); `draft` is the condition being built.
    pub fn new(
        ast: &Ast,
        condition: Weak<ProjectJoinCondition>,
        draft: &ProjectJoinCondition,
        conjunct_position: usize,
        reference: Arc<ProjectJoinConditionReference>,
    ) -> Arc<Self> {
        if !draft.ready
            || !_exact_member(&reference, &draft.references)
            || conjunct_position >= draft.conjuncts.len()
        {
            panic!(
                "ValueError: Null rejection requires exact ready condition/reference membership."
            );
        }
        let reason = _null_rejection_reason(ast, draft.conjuncts[conjunct_position], &reference);
        let (Some(reason), Some(field)) = (reason, reference.target.clone()) else {
            panic!("ValueError: Null rejection requires a sufficient exact conjunct proof.");
        };
        Arc::new(Self {
            condition,
            conjunct_position: i64::try_from(conjunct_position).expect("under 2**63 conjuncts"),
            reference,
            reason,
            field,
        })
    }

    /// `self.condition`.
    pub fn condition(&self) -> Arc<ProjectJoinCondition> {
        self.condition
            .upgrade()
            .expect("a null rejection's condition is alive")
    }
}

/// py: `_project/project_join_conditions.py:1099`
///
/// Rebuilt with exact use roots; consumed by completed semantic results.
pub struct ProjectJoinConditionSet {
    pub uses: Arc<ProjectRelationshipUseSet>,
    pub entries: Vec<Arc<ProjectJoinCondition>>,
    pub diagnostics: Vec<Arc<Diagnostic>>,
    pub predicates: Arc<ProjectRelationshipPredicateCatalog>,
    pub predicate_expressions: Vec<Arc<ProjectRelationshipPredicateExpression>>,
}
impl ProjectJoinConditionSet {
    /// py: line 1110 (`__post_init__`)
    pub fn new(ast: &mut Ast, uses: Arc<ProjectRelationshipUseSet>) -> Arc<Self> {
        for ledger in &uses.ledgers {
            validate_project_join_input_bindings(ast, &uses, ledger);
        }
        let predicates = Arc::new(ProjectRelationshipPredicateCatalog::new(
            ast,
            uses.semantic_result.clone(),
        ));
        let mut predicate_expressions = Vec::new();
        for ledger in &uses.ledgers {
            predicate_expressions.extend(bind_project_relationship_predicates(
                ast,
                &predicates,
                ledger,
                Some(&uses.relational),
            ));
        }
        let ast = &*ast;
        Arc::new_cyclic(|set| {
            let entries: Vec<Arc<ProjectJoinCondition>> = {
                let root = ConditionRoot {
                    set,
                    uses: &uses,
                    predicate_expressions: &predicate_expressions,
                };
                uses.ledgers
                    .iter()
                    .flat_map(|ledger| ledger.uses.iter().map(move |r#use| (ledger, r#use)))
                    .map(|(ledger, r#use)| {
                        ProjectJoinCondition::new(ast, &root, ledger.clone(), r#use.clone(), None)
                    })
                    .collect()
            };
            let mut diagnostics = predicates.diagnostics.clone();
            for entry in &entries {
                diagnostics.extend(entry.diagnostics.iter().cloned());
            }
            Self {
                uses,
                entries,
                diagnostics,
                predicates,
                predicate_expressions,
            }
        })
    }
}

/// py: `_project/project_join_conditions.py:1144`
pub fn build_project_join_conditions(
    ast: &mut Ast,
    uses: &Arc<ProjectRelationshipUseSet>,
) -> Arc<ProjectJoinConditionSet> {
    #[cfg(feature = "forge-counters")]
    pietto_semantic::forge_counters::hit("project_join_conditions.build_project_join_conditions");
    ProjectJoinConditionSet::new(ast, uses.clone())
}

/// py: `_project/project_join_conditions.py:1150`
///
/// Reuse unchanged evidence, otherwise analyze the exact current input root.
pub fn rebuild_project_join_condition(
    ast: &Ast,
    historical: &Arc<ProjectJoinCondition>,
    inputs: &Arc<ProjectCurrentPreMatchInputs>,
) -> Arc<ProjectJoinCondition> {
    #[cfg(feature = "forge-counters")]
    pietto_semantic::forge_counters::hit("project_join_conditions.rebuild_project_join_condition");
    let set = historical.root();
    if !Arc::ptr_eq(&inputs.r#use, &historical.r#use) || !Arc::ptr_eq(&inputs.scope.uses, &set.uses)
    {
        panic!("ValueError: Condition rebuild requires exact authored and current roots.");
    }
    let old = &historical.environment;
    let same_rows = old._rows.len() == inputs.rows.len()
        && old.blocked_bindings.len() == inputs.blocked_bindings.len()
        && old
            .blocked_bindings
            .iter()
            .zip(&inputs.blocked_bindings)
            .all(|(left, right)| Arc::ptr_eq(left, right))
        && old.rows_match(&inputs.rows);
    let unchanged = same_rows
        && inputs
            .scope
            .bindings
            .iter()
            .take(join_position(&historical.r#use) + 2)
            .all(|item| {
                let historical_properties = item
                    .authority
                    .as_ref()
                    .and_then(|authority| authority.historical_properties());
                match (historical_properties, &item.binding.output) {
                    (Some(properties), Some(output)) => Arc::ptr_eq(&properties, output),
                    _ => false,
                }
            });
    if unchanged && old.existence_values.is_empty() {
        return historical.clone();
    }
    let root = ConditionRoot {
        set: &historical.root,
        uses: &set.uses,
        predicate_expressions: &set.predicate_expressions,
    };
    ProjectJoinCondition::new(
        ast,
        &root,
        historical.ledger.clone(),
        historical.r#use.clone(),
        Some(inputs.clone()),
    )
}

impl ProjectJoinConditionEnvironment {
    /// The `rebuild_project_join_condition` row test: each row's binding,
    /// field, nullability and nulling causes are the same objects.
    fn rows_match(&self, rows: &[_InputRow]) -> bool {
        self._rows.len() == rows.len()
            && self._rows.iter().zip(rows).all(|(left, right)| {
                Arc::ptr_eq(&left.0, &right.0)
                    && left.1.id() == right.1.id()
                    && left.2 == right.2
                    && left.3.len() == right.3.len()
                    && left.3.iter().zip(&right.3).all(|(a, b)| Arc::ptr_eq(a, b))
            })
    }
}

impl ProjectJoinCondition {
    /// Whether this is an asof JOIN: `asof_key` held for it, so each earlier row has one latest
    /// row at most.
    pub fn latest_one(&self, ast: &Ast) -> bool {
        self.ready && self.expression.is_some() && ast.get(self.r#use.clause).asof
    }

    /// `dataclasses.replace(condition, use=use)`: Python's `__post_init__` over this condition's
    /// root set, ledger and inputs with another use (its environment refuses a use outside the
    /// ledger). Lane l5fp-pcore3 (Q3: the refusal was not reachable from outside the module).
    pub fn replace_use(&self, ast: &Ast, r#use: Arc<ProjectNonConcreteJoinUse>) -> Arc<Self> {
        let set = self.root();
        let root = ConditionRoot {
            set: &self.root,
            uses: &set.uses,
            predicate_expressions: &set.predicate_expressions,
        };
        Self::new(ast, &root, self.ledger.clone(), r#use, self.inputs.clone())
    }
}

/// py: `_project/project_join_conditions.py:1194`
///
/// The final operative occurrence tuple, retaining its immutable historical set.
pub struct ProjectJoinConditionCompletion {
    pub historical: Arc<ProjectJoinConditionSet>,
    pub entries: Vec<Arc<ProjectJoinCondition>>,
    pub diagnostics: Vec<Arc<Diagnostic>>,
}
impl ProjectJoinConditionCompletion {
    /// py: line 1202 (`__post_init__`)
    pub fn new(
        historical: Arc<ProjectJoinConditionSet>,
        entries: Vec<Arc<ProjectJoinCondition>>,
    ) -> Self {
        if entries.len() != historical.entries.len() {
            panic!(
                "ValueError: Operative conditions require the complete historical occurrence set."
            );
        }
        for (entry, old) in entries.iter().zip(&historical.entries) {
            if !std::ptr::eq(entry.root.as_ptr(), Arc::as_ptr(&historical))
                || !Arc::ptr_eq(&entry.r#use, &old.r#use)
                || !Arc::ptr_eq(&entry.ledger, &old.ledger)
            {
                panic!("ValueError: Operative conditions cannot replace authored roots.");
            }
            if !Arc::ptr_eq(entry, old)
                && !entry
                    .inputs
                    .as_ref()
                    .is_some_and(|inputs| Arc::ptr_eq(&inputs.scope.uses, &historical.uses))
            {
                panic!("ValueError: Rebuilt condition requires its exact current input root.");
            }
        }
        let diagnostics = entries
            .iter()
            .flat_map(|entry| entry.diagnostics.iter().cloned())
            .collect();
        Self {
            historical,
            entries,
            diagnostics,
        }
    }
    /// py: line 1235
    pub fn uses(&self) -> Arc<ProjectRelationshipUseSet> {
        self.historical.uses.clone()
    }
    /// py: line 1239
    pub fn predicates(&self) -> Arc<ProjectRelationshipPredicateCatalog> {
        self.historical.predicates.clone()
    }
    /// py: line 1243
    pub fn predicate_expressions(&self) -> Vec<Arc<ProjectRelationshipPredicateExpression>> {
        self.historical.predicate_expressions.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn str_enums_keep_their_python_values_and_order() {
        assert_eq!(
            ProjectRelationshipConditionScope::GenericJoinMatch.value(),
            "generic_join_match"
        );
        assert!(ProjectJoinReferenceState::Ambiguous < ProjectJoinReferenceState::Forward);
        assert_eq!(ProjectJoinConditionState::ALL.len(), 3);
    }
}
