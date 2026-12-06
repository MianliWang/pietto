//! Mirror of `pietto._project.aggregate_grouped_persistence` (`src/pietto/_project/aggregate_grouped_persistence.py`, 211 lines; Pietto 191f0eed).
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

/// py: `_project/aggregate_grouped_persistence.py:49`
#[derive(Clone, PartialEq, Eq)]
pub struct ProjectAggregateGroupedPersistenceBundle {
    pub definition: crate::py::TableDefOrQueryDef,
    pub let_scope_facts: std::sync::Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
    pub dependency_lineage_readiness: std::sync::Arc<crate::_project::aggregate_grouped_dependency_lineage::ProjectAggregateGroupedDependencyLineageReadiness>,
    pub state: std::sync::Arc<crate::_project::model::ProjectRelationRowSchemaState>,
    pub aggregate_result_facts: indexmap::IndexMap<String, crate::_project::model::ProjectAnyAggregateResultFact>,
}
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Ast, Definition};

use crate::_project::aggregate_grouped_dependency_lineage::build_project_aggregate_grouped_dependency_lineage_readiness;
use crate::_project::let_scope_facts::{
    _RelationDefinition, ProjectLetScopeFactsStatus, build_project_relation_let_scope_facts,
};
use crate::_project::model::{
    ProjectAnyAggregateResultFact, ProjectRelationRowSchemaReason, ProjectRelationRowSchemaState,
    ProjectRelationRowSchemaStatus as Status, ProjectRowSchema, ProjectSymbol, ProjectSymbolKind,
};
use crate::_project::row_dependency_graph::ProjectRowDependencyGraphStatus;
use crate::_project::row_lineage::{ProjectRelationRowLineage, ProjectRowLineageStatus};
use crate::py::{DefinitionOrValuesRelationDefEtcab6652 as OccDef, TableDefOrQueryDef};

type Result<T> = std::result::Result<T, pyvalue::PyError>;

fn check(condition: bool, message: &str) -> Result<()> {
    if condition {
        Ok(())
    } else {
        Err(pyvalue::PyError {
            kind: pyvalue::PyErrorKind::ValueError,
            message: message.to_owned(),
        })
    }
}

/// `fact is other`: the same aggregate result fact object.
fn same_fact(fact: &ProjectAnyAggregateResultFact, other: &ProjectAnyAggregateResultFact) -> bool {
    match (fact, other) {
        (
            ProjectAnyAggregateResultFact::ProjectAggregateResultFact(left),
            ProjectAnyAggregateResultFact::ProjectAggregateResultFact(right),
        ) => Arc::ptr_eq(left, right),
        (
            ProjectAnyAggregateResultFact::ProjectAggregateCompositionResultFact(left),
            ProjectAnyAggregateResultFact::ProjectAggregateCompositionResultFact(right),
        ) => Arc::ptr_eq(left, right),
        _ => false,
    }
}

/// py: `_project/aggregate_grouped_persistence.py:38`
pub fn _is_project_aggregate_grouped_definition(
    ast: &Ast,
    definition: &TableDefOrQueryDef,
) -> bool {
    let (group_by_clause, select_items) = match *definition {
        TableDefOrQueryDef::TableDef(id) => {
            (ast.get(id).group_by_clause, &ast.get(id).select_items)
        }
        TableDefOrQueryDef::QueryDef(id) => {
            (ast.get(id).group_by_clause, &ast.get(id).select_items)
        }
    };
    group_by_clause.is_some()
        || select_items.iter().any(|&item| {
            pietto_semantic::semantic::aggregates::contains_semantic_aggregate(
                ast,
                ast.get(item).expression,
            )
        })
}

impl ProjectAggregateGroupedPersistenceBundle {
    /// py: line 58
    ///
    /// # Errors
    /// Python's `ValueError` when the bundle is not one atomic, exactly nested result.
    pub fn __post_init__(&self, ast: &Ast) -> Result<()> {
        let let_clause = match self.definition {
            TableDefOrQueryDef::TableDef(id) => ast.get(id).let_clause,
            TableDefOrQueryDef::QueryDef(id) => ast.get(id).let_clause,
        };
        let facts = &self.let_scope_facts;
        match let_clause {
            None => check(
                facts.status == ProjectLetScopeFactsStatus::Absent && facts.clause.is_none(),
                "Persistence bundle absent let facts mismatch",
            )?,
            Some(clause) => check(
                facts.clause == Some(clause),
                "Persistence bundle let-fact identity mismatch",
            )?,
        }
        let readiness = &self.dependency_lineage_readiness;
        check(
            readiness.definition == self.definition,
            "Persistence bundle definition identity mismatch",
        )?;
        let graph = &readiness.dependency_graph;
        check(
            self.state.status.value() == graph.status.value()
                && self.state.reason.value() == graph.reason.value(),
            "Persistence bundle outer state mismatch",
        )?;
        let finalization = &readiness.clause_readiness.finalization;
        if graph.status == ProjectRowDependencyGraphStatus::Concrete {
            check(
                Arc::ptr_eq(&self.state, &finalization.state),
                "Concrete persistence bundle must retain finalized state",
            )?;
            let nested = &finalization.aggregate_result_facts;
            return check(
                self.aggregate_result_facts.keys().eq(nested.keys())
                    && nested
                        .iter()
                        .all(|(name, fact)| same_fact(&self.aggregate_result_facts[name], fact)),
                "Concrete persistence bundle must retain aggregate facts",
            );
        }
        check(
            finalization.state.status == Status::Concrete
                || Arc::ptr_eq(&self.state, &finalization.state),
            "Nested non-concrete persistence must retain finalized state",
        )?;
        check(
            self.aggregate_result_facts.is_empty(),
            "Non-concrete persistence bundle forbids facts",
        )?;
        if self.state.status == Status::Unknown {
            check(
                self.state
                    .schema
                    .as_ref()
                    .is_some_and(|schema| schema.fields.is_empty() && schema.is_unknown),
                "Unknown persistence bundle requires empty unknown schema",
            )
        } else {
            check(
                self.state.schema.is_none(),
                "Deferred or blocked persistence bundle forbids schema",
            )
        }
    }
}

/// py: `_project/aggregate_grouped_persistence.py:134`
///
/// # Panics
/// Python's `ValueError` on an unknown input or an upstream whose symbol or lineage
/// disagrees with it.
pub fn build_project_aggregate_grouped_persistence(
    ast: &mut Ast,
    definition: &TableDefOrQueryDef,
    input_schema: &Arc<ProjectRowSchema>,
    upstream_symbol: &Arc<ProjectSymbol>,
    upstream_lineage: Option<&Arc<ProjectRelationRowLineage>>,
    fallback_path: &pyvalue::PyStr,
) -> Arc<ProjectAggregateGroupedPersistenceBundle> {
    assert!(
        !input_schema.is_unknown,
        "ValueError: Aggregate/grouped persistence requires concrete input"
    );
    let kind = upstream_symbol.kind;
    let concrete_lineage =
        upstream_lineage.is_some_and(|lineage| lineage.status == ProjectRowLineageStatus::Concrete);
    let upstream_definition = match &upstream_symbol.definition {
        OccDef::Definition(Definition::SourceDef(id)) => {
            assert!(
                kind == ProjectSymbolKind::Source && upstream_lineage.is_none(),
                "ValueError: Source persistence requires no upstream lineage"
            );
            _RelationDefinition::SourceDef(*id)
        }
        OccDef::Definition(Definition::TableDef(id)) => {
            assert!(
                kind == ProjectSymbolKind::Table,
                "ValueError: Relation persistence symbol kind mismatch"
            );
            assert!(
                concrete_lineage,
                "ValueError: Relation persistence requires concrete upstream lineage"
            );
            _RelationDefinition::TableDef(*id)
        }
        OccDef::Definition(Definition::QueryDef(id)) => {
            assert!(
                kind == ProjectSymbolKind::Query,
                "ValueError: Relation persistence symbol kind mismatch"
            );
            assert!(
                concrete_lineage,
                "ValueError: Relation persistence requires concrete upstream lineage"
            );
            _RelationDefinition::QueryDef(*id)
        }
        _ => panic!("ValueError: Aggregate/grouped persistence requires relation upstream"),
    };
    let let_scope_facts = build_project_relation_let_scope_facts(
        ast,
        definition,
        Some(input_schema),
        Some(&upstream_definition),
        None,
        None,
        &[],
    );
    let readiness = build_project_aggregate_grouped_dependency_lineage_readiness(
        ast,
        definition,
        input_schema,
        upstream_symbol,
        upstream_lineage,
        fallback_path,
        Some(&let_scope_facts),
    );
    let graph = &readiness.dependency_graph;
    let finalization = &readiness.clause_readiness.finalization;
    let (state, aggregate_result_facts) = if finalization.state.status != Status::Concrete {
        (Arc::clone(&finalization.state), IndexMap::new())
    } else if graph.status == ProjectRowDependencyGraphStatus::Concrete {
        (
            Arc::clone(&finalization.state),
            finalization.aggregate_result_facts.clone(),
        )
    } else {
        let status = *Status::ALL
            .iter()
            .find(|status| status.value() == graph.status.value())
            .expect("a row schema status of the graph's value");
        let reason = *ProjectRelationRowSchemaReason::ALL
            .iter()
            .find(|reason| reason.value() == graph.reason.value())
            .unwrap_or_else(|| {
                panic!(
                    "ValueError: {:?} is not a valid ProjectRelationRowSchemaReason",
                    graph.reason.value()
                )
            });
        let state = ProjectRelationRowSchemaState {
            status,
            schema: (status == Status::Unknown).then(|| {
                Arc::new(ProjectRowSchema {
                    fields: IndexMap::new(),
                    is_unknown: true,
                })
            }),
            reason,
        };
        if let Err(error) = state.__post_init__() {
            panic!("{error}");
        }
        (Arc::new(state), IndexMap::new())
    };
    let bundle = ProjectAggregateGroupedPersistenceBundle {
        definition: definition.clone(),
        let_scope_facts,
        dependency_lineage_readiness: Arc::clone(&readiness),
        state,
        aggregate_result_facts,
    };
    if let Err(error) = bundle.__post_init__(ast) {
        panic!("{error}");
    }
    Arc::new(bundle)
}
