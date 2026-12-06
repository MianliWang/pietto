//! Mirror of `pietto._project.project_unnest` (`src/pietto/_project/project_unnest.py`, 87 lines; Pietto 191f0eed).
//!
//! The element rows of one Unnest occurrence as a zero-input relation (S05).
//!
//! Constructors (`new`) stand for the dataclass `__init__` plus
//! `__post_init__`: they compute the `init=False` fields and panic where
//! Python raises an uncaught invariant `ValueError`/`TypeError` (a defect,
//! never a parity cell). Exact `type(x) is C` checks are the Rust types.

use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Ast, Id, UnnestRelationDef};
use pietto_diag::errors::Diagnostic;

use crate::_project::model::{
    ProjectNestedRelationElementField, ProjectRowField, ProjectRowSchema,
};
use crate::_project::module_semantic_fact_preservation::ProjectModuleUnnestOccurrenceFact;

/// py: `_project/project_unnest.py:22`: one element field of an Unnest
/// occurrence: its collected let's output field at `position`, with that
/// child's name, type and nullability; the child's identity is its
/// provenance (D-S05-3).
#[derive(Debug)]
pub struct ProjectUnnestColumn {
    pub position: i64,
    pub child: Arc<ProjectNestedRelationElementField>,
    pub name: String,
    pub field: Arc<ProjectRowField>,
}
impl PartialEq for ProjectUnnestColumn {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectUnnestColumn {}
impl std::hash::Hash for ProjectUnnestColumn {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectUnnestColumn {
    /// py: line 32
    ///
    /// # Panics
    /// When `child` is not the field at `position` (Python's `ValueError`).
    #[must_use]
    pub fn new(position: i64, child: Arc<ProjectNestedRelationElementField>) -> Self {
        assert!(
            child.position == position,
            "Unnest column requires its exact child field."
        );
        Self {
            position,
            name: child.field.name.clone(),
            field: Arc::clone(&child.field),
            child,
        }
    }
}

/// py: `_project/project_unnest.py:43`: the independent facts of one Unnest
/// occurrence's element rows.
///
/// Its rows are those of its argument's nested field in each row of its
/// declaration's input that reaches its JOIN: a bag of the collected let's
/// rows, without order, keys, functional dependencies or a row bound, even
/// when the collected let has them (D-S05-3 N7). It is complete only when
/// its input fact types that field; `diagnostics` are that fact's own.
pub struct ProjectUnnestRelation {
    pub definition: Id<UnnestRelationDef>,
    pub fact: Arc<ProjectModuleUnnestOccurrenceFact>,
    pub columns: Vec<Arc<ProjectUnnestColumn>>,
    pub diagnostics: Vec<Arc<Diagnostic>>,
    pub schema: Option<Arc<ProjectRowSchema>>,
}
impl PartialEq for ProjectUnnestRelation {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectUnnestRelation {}
impl std::hash::Hash for ProjectUnnestRelation {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectUnnestRelation {
    /// py: line 59
    ///
    /// # Panics
    /// When `fact` is not the input fact of `definition`'s let (Python's
    /// `TypeError`).
    #[must_use]
    pub fn new(
        ast: &Ast,
        definition: Id<UnnestRelationDef>,
        fact: Arc<ProjectModuleUnnestOccurrenceFact>,
    ) -> Self {
        assert!(
            fact.query_let == ast.get(definition).source,
            "Unnest rows require their exact let and input fact."
        );
        let columns: Vec<Arc<ProjectUnnestColumn>> = fact
            .nested_type
            .as_ref()
            .map(|nested| {
                nested
                    .element_fields
                    .iter()
                    .map(|item| Arc::new(ProjectUnnestColumn::new(item.position, Arc::clone(item))))
                    .collect()
            })
            .unwrap_or_default();
        let diagnostics = fact.diagnostic.iter().cloned().collect();
        let schema = fact.nested_type.as_ref().map(|_| {
            let mut fields = IndexMap::new();
            for column in &columns {
                fields.insert(column.name.clone(), Arc::clone(&column.field));
            }
            Arc::new(ProjectRowSchema {
                fields,
                is_unknown: false,
            })
        });
        Self {
            definition,
            fact,
            columns,
            diagnostics,
            schema,
        }
    }
}
