//! Mirror of `pietto._project.nested_relation_facts` (`src/pietto/_project/nested_relation_facts.py`, 358 lines; Pietto 191f0eed).
//!
//! Exact-type checks hold by construction; value invariants panic with the Python message.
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

use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, CollectRelationExpr, Expr, Id};

use crate::_project::model::{
    ProjectDeclarationOccurrenceIdentity, ProjectModuleRowFieldIdentity, ProjectModuleRowFieldKind,
    ProjectNestedRelationType,
};
use crate::_project::module_catalog::{ProjectModuleCatalogSet, RelationReadExpression};
use crate::_project::module_relation_resolution::ProjectResolvedExpressionBlockRead;
use crate::_project::module_semantic_fact_preservation::{
    _occurrence_identity as _identity, ProjectModuleCollectReadFact,
    ProjectModuleRelationSemanticFacts, ProjectModuleSelectFact, ProjectModuleSemanticFactSet,
    ProjectModuleUnnestOccurrenceFact, ProjectNestedRelationFactReason,
    ProjectNestedRelationFactStatus,
};
use crate::_project::project_ir::py_eq;

/// The `CollectRelationExpr` a read names (`read.expression`), if it is one.
fn collect_of(read: &ProjectResolvedExpressionBlockRead) -> Option<Id<CollectRelationExpr>> {
    match read.read.expression {
        RelationReadExpression::CollectRelationExpr(id) => Some(id),
        _ => None,
    }
}

/// The selection's authored expression, if it is a `CollectRelationExpr`.
fn selected_collect(
    ast: &Ast,
    selection: &ProjectModuleSelectFact,
) -> Option<Id<CollectRelationExpr>> {
    match ast.get(selection.item).expression {
        Expr::CollectRelationExpr(id) => Some(id),
        _ => None,
    }
}

/// py: `_project/nested_relation_facts.py:35`; `collect_read` is `compare=False`.
#[derive(Clone)]
pub struct ProjectCollectOccurrenceFact {
    pub owner: Arc<ProjectDeclarationOccurrenceIdentity>,
    pub selection: Arc<ProjectModuleSelectFact>,
    pub collect_read: Arc<ProjectModuleCollectReadFact>,
    pub authored_collect: Id<CollectRelationExpr>,
    pub resolution: Arc<ProjectResolvedExpressionBlockRead>,
    pub output: Option<Arc<ProjectModuleRowFieldIdentity>>,
    pub target: Option<Arc<ProjectDeclarationOccurrenceIdentity>>,
    pub nested_type: Option<Arc<ProjectNestedRelationType>>,
    pub status: ProjectNestedRelationFactStatus,
    pub reason: ProjectNestedRelationFactReason,
}
py_eq!(ProjectCollectOccurrenceFact; owner, selection, authored_collect, resolution, output,
    target, nested_type, status, reason);
impl ProjectCollectOccurrenceFact {
    /// py: line 55
    pub fn __post_init__(&self, ast: &Ast) {
        if _identity(&self.selection.owner) != self.owner {
            panic!("ValueError: Collect fact owner must match its selection.");
        }
        if selected_collect(ast, &self.selection) != Some(self.authored_collect) {
            panic!("ValueError: Collect fact requires its exact authored expression.");
        }
        if collect_of(&self.resolution) != Some(self.authored_collect)
            || !Arc::ptr_eq(&self.resolution.read.owner, &self.selection.owner)
        {
            panic!("ValueError: Collect fact requires its exact scoped read resolution.");
        }
        if !Arc::ptr_eq(&self.collect_read.read, &self.resolution) {
            panic!("ValueError: Collect fact is a view of its exact Collect read.");
        }
        let output_name = &self.selection.output_name;
        let output_exact = match (&self.output, output_name) {
            (None, None) => true,
            (Some(output), Some(name)) => {
                output.owner == self.owner
                    && output.kind == ProjectModuleRowFieldKind::RelationOutput
                    && output.field_position == self.selection.selected_output_ordinal
                    && output.name == *name
            }
            _ => false,
        };
        if !output_exact {
            panic!("ValueError: Collect output must retain its selected occurrence.");
        }
        let symbol_target = self
            .resolution
            .target_symbol
            .as_ref()
            .map(|symbol| _identity(&symbol.target_occurrence));
        if self.target != symbol_target {
            panic!("ValueError: Collect target must be its resolved relation.");
        }
        // py: line 94, `_require_nested_state(status, reason, operation="Collect")`.
        if (self.status == ProjectNestedRelationFactStatus::Available)
            != (self.reason == ProjectNestedRelationFactReason::ScalarBoundary)
        {
            panic!("ValueError: Collect fact availability must match its reason.");
        }
        if self.status == ProjectNestedRelationFactStatus::Unavailable {
            if self.nested_type.is_some() {
                panic!("ValueError: Unavailable Collect facts must not guess a nested type.");
            }
            return;
        }
        let available = match (&self.output, &self.target, &self.nested_type) {
            (Some(_), Some(target), Some(nested)) => {
                self.collect_read
                    .nested_type
                    .as_ref()
                    .is_some_and(|read| Arc::ptr_eq(read, nested))
                    && _is_local_let(target, &self.owner)
                    && nested.element_relation == *target
            }
            _ => false,
        };
        if !available {
            panic!("ValueError: Available Collect facts require their resolved local let.");
        }
    }
}

/// py: `_project/nested_relation_facts.py:117`
#[derive(Clone, PartialEq, Eq)]
pub struct ProjectNestedRelationFactSet {
    pub catalogs: Arc<ProjectModuleCatalogSet>,
    pub semantic: Arc<ProjectModuleSemanticFactSet>,
    pub collect_facts: Vec<Arc<ProjectCollectOccurrenceFact>>,
    pub unnest_inputs: Vec<Arc<ProjectModuleUnnestOccurrenceFact>>,
}
impl ProjectNestedRelationFactSet {
    /// py: line 128 (the semantic `issues` tuple-identity check has no Rust counterpart: the
    /// issues are one `Vec` owned by the fact set)
    pub fn __post_init__(&self, ast: &Ast) {
        if !Arc::ptr_eq(&self.semantic.authority.catalogs, &self.catalogs) {
            panic!("ValueError: Nested relation facts require semantic catalog authority.");
        }
        // Every fact is the one the semantic root derives, in authored order;
        // the supplied facts never decide a status, reason, target or type.
        let (collects, unnests) = _derive_nested_facts(ast, &self.semantic);
        if self.collect_facts.len() != collects.len()
            || !self
                .collect_facts
                .iter()
                .zip(&collects)
                .all(|(supplied, expected)| _same_collect(supplied, expected))
        {
            panic!(
                "ValueError: Nested relation facts must retain every Collect occurrence in order."
            );
        }
        if self.unnest_inputs.len() != unnests.len()
            || !self
                .unnest_inputs
                .iter()
                .zip(&unnests)
                .all(|(supplied, expected)| _same_unnest(supplied, expected))
        {
            panic!(
                "ValueError: Nested relation facts must retain every Unnest occurrence in order."
            );
        }
        _validate_unnest_sources(&self.collect_facts, &self.unnest_inputs);
    }
}

/// py: `_project/nested_relation_facts.py:172`
pub fn build_project_nested_relation_facts(
    ast: &Ast,
    catalogs: &Arc<ProjectModuleCatalogSet>,
    semantic: &Arc<ProjectModuleSemanticFactSet>,
) -> Arc<ProjectNestedRelationFactSet> {
    let (collect_facts, unnest_inputs) = _derive_nested_facts(ast, semantic);
    let value = ProjectNestedRelationFactSet {
        catalogs: catalogs.clone(),
        semantic: semantic.clone(),
        collect_facts,
        unnest_inputs,
    };
    value.__post_init__(ast);
    Arc::new(value)
}

/// py: `_project/nested_relation_facts.py:190`
pub fn _derive_nested_facts(
    ast: &Ast,
    semantic: &ProjectModuleSemanticFactSet,
) -> (
    Vec<Arc<ProjectCollectOccurrenceFact>>,
    Vec<Arc<ProjectModuleUnnestOccurrenceFact>>,
) {
    let mut collects = Vec::new();
    let mut unnests = Vec::new();
    for environment in &semantic.environments {
        if environment.module.parsed_input.is_none() {
            continue;
        }
        for semantic_fact in &environment.relation_facts {
            if let Some(unnest) = &semantic_fact.unnest_occurrence {
                unnests.push(unnest.clone());
            } else if semantic_fact.owner.table_function.is_none() {
                // A table-function occurrence's body is its containing relation's.
                collects.extend(_collect_facts(ast, semantic_fact));
            }
        }
    }
    (collects, unnests)
}

/// py: `_project/nested_relation_facts.py:216`
pub fn _collect_facts(
    ast: &Ast,
    semantic_fact: &ProjectModuleRelationSemanticFacts,
) -> Vec<Arc<ProjectCollectOccurrenceFact>> {
    let selections: Vec<_> = semantic_fact
        .select_facts
        .iter()
        .filter_map(|selection| {
            selected_collect(ast, selection).map(|collect| (selection, collect))
        })
        .collect();
    let reads = &semantic_fact.collect_reads;
    if reads.len() != selections.len()
        || reads
            .iter()
            .zip(&selections)
            .any(|(read, (_, collect))| collect_of(&read.read) != Some(*collect))
    {
        panic!("ValueError: Every Collect occurrence requires its one read fact.");
    }
    let owner_identity = _identity(&semantic_fact.owner);
    let output_names: Vec<&Option<String>> = semantic_fact
        .select_facts
        .iter()
        .map(|selection| &selection.output_name)
        .collect();
    let mut found = Vec::new();
    for ((selection, expression), read) in selections.into_iter().zip(reads) {
        let output = selection.output_name.as_ref().map(|name| {
            let identity = ProjectModuleRowFieldIdentity {
                owner: owner_identity.clone(),
                kind: ProjectModuleRowFieldKind::RelationOutput,
                field_position: selection.selected_output_ordinal,
                name: name.clone(),
            };
            identity
                .__post_init__()
                .expect("a selected output is a valid row field identity");
            Arc::new(identity)
        });
        let target = read
            .read
            .target_symbol
            .as_ref()
            .map(|symbol| _identity(&symbol.target_occurrence));
        let mut nested = None;
        let reason = match (&target, &read.nested_type, &output) {
            (None, _, _) => ProjectNestedRelationFactReason::TargetUnavailable,
            (Some(target), _, _) if !_is_local_let(target, &owner_identity) => {
                ProjectNestedRelationFactReason::TargetNotLocalLet
            }
            (Some(_), None, _) => ProjectNestedRelationFactReason::TargetUnavailable,
            // A colliding output name keeps every occurrence; none wins.
            (Some(_), Some(_), None) => ProjectNestedRelationFactReason::OutputUnavailable,
            (Some(_), Some(_), Some(output))
                if output_names
                    .iter()
                    .filter(|name| name.as_deref() == Some(output.name.as_str()))
                    .count()
                    != 1 =>
            {
                ProjectNestedRelationFactReason::OutputUnavailable
            }
            (Some(_), Some(nested_type), Some(_)) => {
                nested = Some(nested_type.clone());
                ProjectNestedRelationFactReason::ScalarBoundary
            }
        };
        let fact = ProjectCollectOccurrenceFact {
            owner: owner_identity.clone(),
            selection: selection.clone(),
            collect_read: read.clone(),
            authored_collect: expression,
            resolution: read.read.clone(),
            output,
            target,
            status: if nested.is_some() {
                ProjectNestedRelationFactStatus::Available
            } else {
                ProjectNestedRelationFactStatus::Unavailable
            },
            nested_type: nested,
            reason,
        };
        fact.__post_init__(ast);
        found.push(Arc::new(fact));
    }
    found
}

/// py: `_project/nested_relation_facts.py:280`
pub fn _same_collect(
    supplied: &ProjectCollectOccurrenceFact,
    expected: &ProjectCollectOccurrenceFact,
) -> bool {
    Arc::ptr_eq(&supplied.selection, &expected.selection)
        && Arc::ptr_eq(&supplied.collect_read, &expected.collect_read)
        && supplied.authored_collect == expected.authored_collect
        && Arc::ptr_eq(&supplied.resolution, &expected.resolution)
        && supplied == expected
        && _same_child_fields(&supplied.nested_type, &expected.nested_type)
}

/// py: `_project/nested_relation_facts.py:292`: an Unnest fact is its occurrence's own input
/// fact, not an equal copy (D-S05-7).
pub fn _same_unnest(
    supplied: &Arc<ProjectModuleUnnestOccurrenceFact>,
    expected: &Arc<ProjectModuleUnnestOccurrenceFact>,
) -> bool {
    Arc::ptr_eq(supplied, expected)
}

/// py: `_project/nested_relation_facts.py:302`: child fields are the semantic root's own field
/// facts, not equal copies.
pub fn _same_child_fields(
    supplied: &Option<Arc<ProjectNestedRelationType>>,
    expected: &Option<Arc<ProjectNestedRelationType>>,
) -> bool {
    match (supplied, expected) {
        (Some(supplied), Some(expected)) => {
            if supplied.element_fields.len() != expected.element_fields.len() {
                panic!("ValueError: zip() arguments differ in length");
            }
            supplied
                .element_fields
                .iter()
                .zip(&expected.element_fields)
                .all(|(item, other)| Arc::ptr_eq(&item.field, &other.field))
        }
        (None, None) => true,
        _ => false,
    }
}

/// py: `_project/nested_relation_facts.py:318`
pub fn _validate_unnest_sources(
    collect_facts: &[Arc<ProjectCollectOccurrenceFact>],
    unnest_inputs: &[Arc<ProjectModuleUnnestOccurrenceFact>],
) {
    for unnest in unnest_inputs {
        let Some(source_field) = &unnest.source_field else {
            continue;
        };
        // The field is the Collect's own output, or another relation's that hands it on.
        let matches = collect_facts
            .iter()
            .filter(|collect| {
                collect.status == ProjectNestedRelationFactStatus::Available
                    && collect.output.as_ref().is_some_and(|output| {
                        output == source_field || output.owner != source_field.owner
                    })
                    && unnest
                        .collect_read
                        .as_ref()
                        .is_some_and(|read| Arc::ptr_eq(&collect.collect_read, read))
                    && match (&collect.nested_type, &unnest.nested_type) {
                        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                        (None, None) => true,
                        _ => false,
                    }
            })
            .count();
        if matches != 1 {
            panic!("ValueError: Unnest nested fields require one exact Collect authority.");
        }
    }
}

/// py: `_project/nested_relation_facts.py:343`: S03 collects a relation let of the Collect's
/// own declaration only.
pub fn _is_local_let(
    target: &ProjectDeclarationOccurrenceIdentity,
    owner: &ProjectDeclarationOccurrenceIdentity,
) -> bool {
    target.let_position.is_some()
        && !target.table_function
        && target.module_position == owner.module_position
        && target.declaration_position == owner.declaration_position
}
