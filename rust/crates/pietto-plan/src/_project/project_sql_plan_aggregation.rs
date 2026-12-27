//! Mirror of `pietto._project.project_sql_plan_aggregation` (`src/pietto/_project/project_sql_plan_aggregation.py`, 861 lines; Pietto 191f0eed).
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

use pietto_semantic::semantic::grouping_sets::{is_flag, sets_of};

/// py: `_project/project_sql_plan_aggregation.py:98`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum GroupKey {
    ProjectGroupKeyFact(std::sync::Arc<pietto_project_core::_project::aggregate_grouped_schema::ProjectGroupKeyFact>),
    ProjectComputedGroupKeyFact(std::sync::Arc<pietto_project_core::_project::aggregate_grouped_schema::ProjectComputedGroupKeyFact>),
    ProjectJoinedGroupKeyOccurrence(std::sync::Arc<pietto_project_core::_project::project_joined_aggregation::ProjectJoinedGroupKeyOccurrence>),
    ProjectJoinedComputedGroupKeyOccurrence(std::sync::Arc<pietto_project_core::_project::project_joined_aggregation::ProjectJoinedComputedGroupKeyOccurrence>),
}

/// py: `_project/project_sql_plan_aggregation.py:104`
#[derive(Clone, PartialEq, Eq)]
pub enum Aggregate {
    ProjectAggregateExpressionAnalysis(std::sync::Arc<pietto_project_core::_project::aggregate_grouped_schema::ProjectAggregateExpressionAnalysis>),
    ProjectJoinedAggregateOccurrence(std::sync::Arc<pietto_project_core::_project::project_joined_aggregation::ProjectJoinedAggregateOccurrence>),
}

/// py: `_project/project_sql_plan_aggregation.py:105`
#[derive(Clone, PartialEq, Eq)]
pub enum Output {
    ProjectAggregateSelectedResult(std::sync::Arc<pietto_project_core::_project::aggregate_grouped_schema::ProjectAggregateSelectedResult>),
    ProjectGroupedSelectedResult(std::sync::Arc<pietto_project_core::_project::aggregate_grouped_schema::ProjectGroupedSelectedResult>),
    ProjectJoinedStageOutputOccurrence(std::sync::Arc<pietto_project_core::_project::project_joined_aggregation::ProjectJoinedStageOutputOccurrence>),
}

/// py: `_project/project_sql_plan_aggregation.py:110`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ResultKey {
    GroupKey(crate::_project::project_sql_plan_aggregation::GroupKey),
    SelectItem(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>),
    CallExpr(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::CallExpr>),
}

/// py: `_project/project_sql_plan_aggregation.py:111`
#[derive(Clone, PartialEq, Eq)]
pub enum Reference {
    Expression(pietto_ast::ast_nodes::Expr),
    ProjectModuleExpressionReferenceFact(std::sync::Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleExpressionReferenceFact>),
    ProjectJoinedNamespaceReferenceResolution(pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedNamespaceReferenceResolution),
    ProjectRelationClauseDependencyFact(std::sync::Arc<pietto_project_core::_project::aggregate_grouped_clause_facts::ProjectRelationClauseDependencyFact>),
    ProjectJoinedSatisfyingOutputReference(std::sync::Arc<pietto_project_core::_project::project_joined_aggregation::ProjectJoinedSatisfyingOutputReference>),
    ProjectJoinedSatisfyingAggregateReference(std::sync::Arc<pietto_project_core::_project::project_joined_aggregation::ProjectJoinedSatisfyingAggregateReference>),
}

/// py: `_project/project_sql_plan_aggregation.py:119`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum Risk {
    ProjectJoinedGroupProtection(std::sync::Arc<pietto_project_core::_project::project_joined_aggregation::ProjectJoinedGroupProtection>),
    ProjectJoinedAggregateGrainLinkage(std::sync::Arc<pietto_project_core::_project::project_joined_aggregation::ProjectJoinedAggregateGrainLinkage>),
    ProjectJoinedAggregatePairLinkage(std::sync::Arc<pietto_project_core::_project::project_joined_aggregation::ProjectJoinedAggregatePairLinkage>),
}

/// py: `_project/project_sql_plan_aggregation.py:124`
#[derive(Clone, PartialEq, Eq)]
pub enum Evidence {
    ProjectAggregateCompositionResultFact(std::sync::Arc<pietto_project_core::_project::model::ProjectAggregateCompositionResultFact>),
    ProjectAggregateExpressionAnalysis(std::sync::Arc<pietto_project_core::_project::aggregate_grouped_schema::ProjectAggregateExpressionAnalysis>),
    ProjectConcreteJoinedNamespaceExpression(std::sync::Arc<pietto_project_core::_project::project_scalar_namespaces::ProjectConcreteJoinedNamespaceExpression>),
    ProjectJoinedSatisfyingAnalysis(std::sync::Arc<pietto_project_core::_project::project_joined_aggregation::ProjectJoinedSatisfyingAnalysis>),
    SatisfyingResultPredicateInfo(std::sync::Arc<pietto_semantic::semantic::model::SatisfyingResultPredicateInfo>),
}

/// py: `_project/project_sql_plan_aggregation.py:134`
pub struct ProjectSQLAggregationAuthority {
    pub source: crate::py::ProjectAggregateGroupedClauseReadinessOrProjectConcreteJoinedAggregationEtc15dfb4,
    pub mode: pietto_project_core::_project::project_joined_aggregation::ProjectJoinedAggregationMode,
    pub context: crate::py::ProjectIRAggregateEvaluationContextOrProjectIRQueryBlockAggregateEvaluationContextEtc1c252f,
    pub properties: std::sync::Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties>,
    pub keys: Vec<crate::_project::project_sql_plan_aggregation::GroupKey>,
    pub aggregates: Vec<crate::_project::project_sql_plan_aggregation::Aggregate>,
    pub key_references: Vec<Vec<crate::_project::project_sql_plan_aggregation::Reference>>,
    pub argument_references: Vec<Vec<crate::_project::project_sql_plan_aggregation::Reference>>,
    pub output_keys: Vec<crate::_project::project_sql_plan_aggregation::ResultKey>,
    pub outputs: Vec<crate::_project::project_sql_plan_aggregation::Output>,
    pub risks: Vec<crate::_project::project_sql_plan_aggregation::Risk>,
    pub satisfying: Option<crate::py::ProjectJoinedSatisfyingAnalysisOrSatisfyingResultPredicateInfo>,
    pub satisfying_references: Vec<crate::_project::project_sql_plan_aggregation::Reference>,
}
impl PartialEq for ProjectSQLAggregationAuthority {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLAggregationAuthority {}
impl std::hash::Hash for ProjectSQLAggregationAuthority {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// The joined-QUALIFY branch of `authority`.
fn joined_authority(
    ast: &pietto_ast::ast_nodes::Ast,
    entry: &pietto_qbir::_project::project_query_block_ir::ProjectIRCompletedQueryBlockOutput,
    root: &pietto_project_core::_project::project_joined_qualify::ProjectConcreteJoinedQualify,
) -> Option<std::sync::Arc<ProjectSQLAggregationAuthority>> {
    use crate::py::ProjectAggregateGroupedClauseReadinessOrProjectConcreteJoinedAggregationEtc15dfb4 as Source;
    use crate::py::ProjectIRAggregateEvaluationContextOrProjectIRQueryBlockAggregateEvaluationContextEtc1c252f as Context;
    use crate::py::ProjectJoinedSatisfyingAnalysisOrSatisfyingResultPredicateInfo as Satisfying;
    use pietto_project_core::_project::project_joined_aggregation::{
        ProjectJoinedAggregationMode as Mode, ProjectJoinedAnyGroupKey as K,
        ProjectJoinedSatisfyingReference as SR,
    };
    use pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedNamespaceReferenceResolution as J;
    use std::sync::Arc;
    let joined = &root.window_stage.input_aggregation;
    if joined.mode == Mode::Absent {
        return None;
    }
    let [context] = &entry.aggregate_contexts[..] else {
        return None;
    };
    let properties: Vec<_> = entry
        .row_properties
        .iter()
        .filter(|p| {
            Arc::ptr_eq(
                &p.relational.output.occurrence().producer,
                context.operator.node(),
            )
        })
        .map(|p| p.relational.clone())
        .collect();
    let [properties] = &properties[..] else {
        return None;
    };
    let mut output_keys = Vec::new();
    for output in &joined.stage_outputs {
        output_keys.push(if let Some(key) = &output.group_key {
            ResultKey::GroupKey(joined_group_key(key))
        } else if let Some(aggregate) = &output.aggregate {
            ResultKey::SelectItem(aggregate.item)
        } else if output.composition.is_some() {
            ResultKey::SelectItem(output.item)
        } else {
            return None;
        });
    }
    fn resolutions(values: &[J]) -> impl Iterator<Item = Reference> + '_ {
        values
            .iter()
            .cloned()
            .map(Reference::ProjectJoinedNamespaceReferenceResolution)
    }
    // The compiled records repeat the factors of a stage; what `total_order::once` proved is not
    // among them.
    let by_factors = !joined.read_once;
    Some(Arc::new(ProjectSQLAggregationAuthority {
        source: Source::ProjectConcreteJoinedAggregation(joined.clone()),
        mode: joined.mode,
        context: Context::ProjectIRQueryBlockAggregateEvaluationContext(context.clone()),
        properties: properties.clone(),
        keys: joined.group_keys.iter().map(joined_group_key).collect(),
        aggregates: joined
            .aggregates
            .iter()
            .cloned()
            .map(Aggregate::ProjectJoinedAggregateOccurrence)
            .collect(),
        key_references: joined
            .group_keys
            .iter()
            .map(|key| match key {
                K::ProjectJoinedGroupKeyOccurrence(k) => resolutions(&k.resolutions).collect(),
                K::ProjectJoinedComputedGroupKeyOccurrence(k) => {
                    vec![Reference::ProjectJoinedNamespaceReferenceResolution(
                        J::ProjectJoinedLetReferenceResolution(k.resolutions.0.clone()),
                    )]
                }
            })
            .collect(),
        argument_references: joined
            .aggregates
            .iter()
            .map(|a| match &a.argument_analysis {
                None => Vec::new(),
                // A flag reads no value (`call_arguments`).
                Some(_) if is_flag(ast, pietto_ast::ast_nodes::Expr::CallExpr(a.call)) => {
                    Vec::new()
                }
                // Remaining tuple fields or the delimiter and ordering keys
                // of string_agg, in authored order and with repeats intact.
                Some(analysis) => resolutions(&analysis.resolutions)
                    .chain(
                        a.extra_argument_analyses
                            .iter()
                            .flat_map(|extra| resolutions(extra.resolutions())),
                    )
                    .collect(),
            })
            .collect(),
        output_keys,
        outputs: joined
            .stage_outputs
            .iter()
            .cloned()
            .map(Output::ProjectJoinedStageOutputOccurrence)
            .collect(),
        risks: joined
            .group_protections
            .iter()
            .cloned()
            .map(Risk::ProjectJoinedGroupProtection)
            .chain(
                joined
                    .grain_linkages
                    .iter()
                    .cloned()
                    .map(Risk::ProjectJoinedAggregateGrainLinkage),
            )
            .chain(
                joined
                    .pair_linkages
                    .iter()
                    .cloned()
                    .map(Risk::ProjectJoinedAggregatePairLinkage),
            )
            .filter(|_| by_factors)
            .collect(),
        satisfying: joined
            .satisfying
            .clone()
            .map(Satisfying::ProjectJoinedSatisfyingAnalysis),
        satisfying_references: joined
            .satisfying
            .iter()
            .flat_map(|s| s.references.iter())
            .map(|r| match r {
                SR::ProjectJoinedSatisfyingOutputReference(r) => {
                    Reference::ProjectJoinedSatisfyingOutputReference(r.clone())
                }
                SR::ProjectJoinedSatisfyingAggregateReference(r) => {
                    Reference::ProjectJoinedSatisfyingAggregateReference(r.clone())
                }
            })
            .collect(),
    }))
}

/// py: `_project/project_sql_plan_aggregation.py:155`
/// Read existing products without invoking semantic or IR constructors.
pub fn authority(
    ast: &pietto_ast::ast_nodes::Ast,
    completed: &std::sync::Arc<pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult>,
    entry: &pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry,
) -> Result<
    Option<
        std::sync::Arc<
            crate::_project::project_sql_plan_aggregation::ProjectSQLAggregationAuthority,
        >,
    >,
    crate::_project::project_sql_plan::Raised,
> {
    use crate::py::ProjectAggregateGroupedClauseReadinessOrProjectConcreteJoinedAggregationEtc15dfb4 as Source;
    use crate::py::ProjectIRAggregateEvaluationContextOrProjectIRQueryBlockAggregateEvaluationContextEtc1c252f as Context;
    use crate::py::ProjectJoinedSatisfyingAnalysisOrSatisfyingResultPredicateInfo as Satisfying;
    use pietto_ast::ast_nodes::Expr;
    use pietto_project_core::_project::aggregate_grouped_clause_facts::{
        ProjectAggregateGroupedClauseReadinessStatus as Status,
        ProjectRelationClauseDependencyKind as DependencyKind,
    };
    use pietto_project_core::_project::model::{
        ProjectAnyAggregateResultFact as AnyFact, ProjectRowResultRole as Role,
    };
    use pietto_project_core::_project::project_final_outputs::ProjectFinalOutputRoot as Root;
    use pietto_project_core::_project::project_joined_aggregation::ProjectJoinedAggregationMode as Mode;
    use pietto_project_core::py::{
        ProjectAggregateResultFactOrProjectAggregateLeafFact as AnalysisFact,
        ProjectAggregateSchemaFactsOrProjectGroupedSchemaFacts as Candidate,
        TableDefOrQueryDef as Def,
    };
    use pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry as E;
    use std::sync::Arc;
    let owner = crate::_project::project_sql_plan::entry_owner(entry);
    let Some(definition) =
        crate::_project::project_sql_plan_windows::relation_definition(&owner.definition)
    else {
        return Ok(None);
    };
    let facts_references = |groups: &[Vec<Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleExpressionReferenceFact>>]| -> Vec<Vec<Reference>> {
        groups
            .iter()
            .map(|g| g.iter().cloned().map(Reference::ProjectModuleExpressionReferenceFact).collect())
            .collect()
    };
    let (source, key_references, selections, selected_references) = match entry {
        E::ProjectIRReusedEffectiveOutput(e) => {
            let facts = e.semantic_entry.fragment.semantic_facts();
            let selected: Vec<_> = facts
                .select_facts
                .iter()
                .map(|f| f.references.clone())
                .collect();
            (
                facts.aggregate_grouped_clause_readiness.clone(),
                facts_references(&facts.group_key_references),
                facts.select_facts.clone(),
                facts_references(&selected),
            )
        }
        E::ProjectIRReboundExistingOutput(e) => {
            let facts = e.semantic_entry.fragment.semantic_facts();
            let selected: Vec<_> = facts
                .select_facts
                .iter()
                .map(|f| f.references.clone())
                .collect();
            (
                facts.aggregate_grouped_clause_readiness.clone(),
                facts_references(&facts.group_key_references),
                facts.select_facts.clone(),
                facts_references(&selected),
            )
        }
        E::ProjectIRCompletedQueryBlockOutput(e) => match &e.semantic_entry.root {
            Root::ProjectConcreteJoinedQualify(root) => return Ok(joined_authority(ast, e, root)),
            Root::ProjectConcreteNoJoinReplay(root) => {
                let references: Vec<_> = completed
                    .roots
                    .row_references
                    .iter()
                    .filter(|r| Arc::ptr_eq(&r.entry, &e.semantic_entry))
                    .collect();
                let [references] = references[..] else {
                    return Ok(None);
                };
                (
                    root.aggregate_readiness.clone(),
                    facts_references(&references.groups),
                    e.semantic_entry
                        .fields
                        .iter()
                        .map(|f| f.select_fact.clone())
                        .collect(),
                    facts_references(&references.selections),
                )
            }
        },
        E::ProjectIRCompletedSetOperationOutput(_) | E::ProjectIRCompletedValuesOutput(_) => {
            return Ok(None);
        }
    };
    let Some(source) = source.filter(|s| s.status == Status::Concrete) else {
        return Ok(None);
    };
    let Some(candidate) = &source.finalization.candidate else {
        return Ok(None);
    };
    let (mode, groups): (Mode, Vec<GroupKey>) = match candidate {
        Candidate::ProjectGroupedSchemaFacts(c) => (
            Mode::Grouped,
            c.group_keys.iter().map(any_group_key).collect(),
        ),
        Candidate::ProjectAggregateSchemaFacts(_) => (Mode::Global, Vec::new()),
    };
    let analyses = &source.finalization.analyses;
    let mut aggregates = Vec::new();
    let mut argument_references = Vec::new();
    let mut output_keys = Vec::new();
    let mut outputs = Vec::new();
    crate::_project::project_sql_plan::strict_zip(&[selections.len(), selected_references.len()])?;
    for (selection, references) in selections.iter().zip(&selected_references) {
        let item = selection.item;
        if matches!(ast.get(item).expression, Expr::WindowExpr(_)) {
            continue;
        }
        let matched = match candidate {
            Candidate::ProjectAggregateSchemaFacts(c) => c.selected_results.get(&item).map(|r| {
                (
                    Output::ProjectAggregateSelectedResult(r.clone()),
                    r.field.clone(),
                    Some(r.fact.clone()),
                )
            }),
            Candidate::ProjectGroupedSchemaFacts(c) => c.selected_results.get(&item).map(|r| {
                (
                    Output::ProjectGroupedSelectedResult(r.clone()),
                    r.field.clone(),
                    r.aggregate_fact.clone(),
                )
            }),
        };
        let Some((result, field, fact)) = matched else {
            return Ok(None);
        };
        outputs.push(result);
        if field.result_role != Role::AggregateResult {
            // A dict comprehension keeps the last value of a repeated key.
            let Some((_, key)) = source
                .finalization
                .group_projections
                .iter()
                .rev()
                .find(|(i, _)| *i == item)
            else {
                return Ok(None);
            };
            output_keys.push(ResultKey::GroupKey(any_group_key(key)));
            continue;
        }
        let matches: Vec<_> = analyses.iter().filter(|a| a.item == item).collect();
        match fact {
            Some(AnyFact::ProjectAggregateCompositionResultFact(fact)) => {
                if matches.len() != fact.leaves.len()
                    || matches.iter().zip(&fact.leaves).any(|(value, leaf)| {
                        !matches!(&value.fact, AnalysisFact::ProjectAggregateLeafFact(l) if Arc::ptr_eq(l, leaf))
                    })
                {
                    return Ok(None);
                }
                for analysis in matches {
                    aggregates.push(Aggregate::ProjectAggregateExpressionAnalysis(
                        analysis.clone(),
                    ));
                    let call = analysis.call(ast);
                    // Just as for a selected flag, the names are key positions.
                    if is_flag(ast, Expr::CallExpr(call)) {
                        argument_references.push(Vec::new());
                        continue;
                    }
                    let call = ast.get(call);
                    let child_ids: std::collections::HashSet<Expr> = call
                        .arguments
                        .iter()
                        .copied()
                        .chain(
                            call.aggregate_order_by
                                .iter()
                                .map(|o| ast.get(*o).expression),
                        )
                        .map(|argument| match &analysis.predicate_expression {
                            Some(predicate) if predicate.authored == argument => {
                                predicate.expression
                            }
                            _ => argument,
                        })
                        .flat_map(|argument| _argument_nodes(ast, argument))
                        .collect();
                    let mut kept = Vec::new();
                    for reference in references {
                        if child_ids.contains(&_reference_expression(ast, reference)?) {
                            kept.push(reference.clone());
                        }
                    }
                    argument_references.push(kept);
                }
                output_keys.push(ResultKey::SelectItem(item));
            }
            fact => {
                let [analysis] = matches[..] else {
                    return Ok(None);
                };
                let same_fact = matches!(
                    (&analysis.fact, &fact),
                    (AnalysisFact::ProjectAggregateResultFact(a), Some(AnyFact::ProjectAggregateResultFact(b)))
                        if Arc::ptr_eq(a, b)
                );
                if !Arc::ptr_eq(&analysis.field, &field) || !same_fact {
                    return Ok(None);
                }
                aggregates.push(Aggregate::ProjectAggregateExpressionAnalysis(
                    analysis.clone(),
                ));
                argument_references.push(if is_flag(ast, ast.get(item).expression) {
                    Vec::new()
                } else {
                    references.clone()
                });
                output_keys.push(ResultKey::SelectItem(item));
            }
        }
    }
    let (contexts, properties): (Vec<Context>, Vec<_>) = match entry {
        E::ProjectIRReusedEffectiveOutput(e) => {
            let root = &completed.verification.root;
            let contexts: Vec<_> = root
                .evaluation
                .aggregate_contexts
                .iter()
                .filter(|c| Arc::ptr_eq(&c.fragment, &e.semantic_entry.fragment))
                .collect();
            let properties = root
                .base_relational
                .outputs
                .iter()
                .filter(|p| {
                    contexts.len() == 1
                        && Arc::ptr_eq(&p.output.occurrence().producer, &contexts[0].operator.node)
                })
                .cloned()
                .collect();
            (
                contexts
                    .into_iter()
                    .cloned()
                    .map(Context::ProjectIRAggregateEvaluationContext)
                    .collect(),
                properties,
            )
        }
        E::ProjectIRReboundExistingOutput(e) => (
            e.aggregate_contexts
                .iter()
                .cloned()
                .map(Context::ProjectIRQueryBlockAggregateEvaluationContext)
                .collect(),
            e.row_properties
                .iter()
                .filter(|p| {
                    e.aggregate_contexts.len() == 1
                        && Arc::ptr_eq(
                            &p.relational.output.occurrence().producer,
                            e.aggregate_contexts[0].operator.node(),
                        )
                })
                .map(|p| p.relational.clone())
                .collect(),
        ),
        E::ProjectIRCompletedQueryBlockOutput(e) => (
            e.aggregate_contexts
                .iter()
                .cloned()
                .map(Context::ProjectIRQueryBlockAggregateEvaluationContext)
                .collect(),
            e.row_properties
                .iter()
                .filter(|p| {
                    e.aggregate_contexts.len() == 1
                        && Arc::ptr_eq(
                            &p.relational.output.occurrence().producer,
                            e.aggregate_contexts[0].operator.node(),
                        )
                })
                .map(|p| p.relational.clone())
                .collect(),
        ),
        E::ProjectIRCompletedSetOperationOutput(_) | E::ProjectIRCompletedValuesOutput(_) => {
            unreachable!("returned above")
        }
    };
    let ([context], [properties]) = (&contexts[..], &properties[..]) else {
        return Ok(None);
    };
    if key_references.len() != groups.len() {
        return Ok(None);
    }
    let satisfying_clause = match definition {
        Def::TableDef(id) => ast.get(id).satisfying_clause.is_some(),
        Def::QueryDef(id) => ast.get(id).satisfying_clause.is_some(),
    };
    if satisfying_clause && (source.satisfying.is_none() || source.occurrence_facts.is_none()) {
        return Ok(None);
    }
    Ok(Some(Arc::new(ProjectSQLAggregationAuthority {
        source: Source::ProjectAggregateGroupedClauseReadiness(source.clone()),
        mode,
        context: context.clone(),
        properties: properties.clone(),
        keys: groups,
        aggregates,
        key_references,
        argument_references,
        output_keys,
        outputs,
        risks: Vec::new(),
        satisfying: source
            .satisfying
            .clone()
            .map(Satisfying::SatisfyingResultPredicateInfo),
        satisfying_references: source
            .occurrence_facts
            .iter()
            .flatten()
            .filter(|f| f.kind == DependencyKind::SatisfyingOutput)
            .cloned()
            .map(Reference::ProjectRelationClauseDependencyFact)
            .collect(),
    })))
}

/// py: `_project/project_sql_plan_aggregation.py:373`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectSQLAggregateEmptyInput {
    /// `NO_GROUPS`
    NoGroups,
    /// `ONE_GLOBAL_ROW`
    OneGlobalRow,
}
impl ProjectSQLAggregateEmptyInput {
    pub const ALL: &'static [Self] = &[Self::NoGroups, Self::OneGlobalRow];
    pub fn value(self) -> &'static str {
        match self {
            Self::NoGroups => "no_groups",
            Self::OneGlobalRow => "one_global_row",
        }
    }
}
impl PartialOrd for ProjectSQLAggregateEmptyInput {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectSQLAggregateEmptyInput {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_sql_plan_aggregation.py:379`
pub struct ProjectSQLAggregation {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub block: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub definition: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub authority: std::sync::Arc<
        crate::_project::project_sql_plan_aggregation::ProjectSQLAggregationAuthority,
    >,
    pub mode:
        pietto_project_core::_project::project_joined_aggregation::ProjectJoinedAggregationMode,
    pub keys: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
    pub aggregates: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
    pub inputs: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
    pub results: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
    pub empty_input: crate::_project::project_sql_plan_aggregation::ProjectSQLAggregateEmptyInput,
    /// Each grouping set as positions in `keys`; none for a plain GROUP BY.
    pub sets: Vec<Vec<usize>>,
}
impl ProjectSQLAggregation {
    /// Whether some set totals the key at `position`: its column is None in the rows of that set.
    #[must_use]
    pub fn totals(&self, position: usize) -> bool {
        self.sets.iter().any(|set| !set.contains(&position))
    }
}

/// The grouping sets of `clause`, and what they give for an input without a row: the set of no
/// key has its one row then, as an aggregate without GROUP BY does.
pub fn sets_and_empty_input(
    ast: &pietto_ast::ast_nodes::Ast,
    clause: Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::GroupByClause>>,
) -> (Vec<Vec<usize>>, ProjectSQLAggregateEmptyInput) {
    let sets = sets_of(ast, clause);
    let one_row = clause.is_none() || sets.iter().any(Vec::is_empty);
    (
        sets,
        if one_row {
            ProjectSQLAggregateEmptyInput::OneGlobalRow
        } else {
            ProjectSQLAggregateEmptyInput::NoGroups
        },
    )
}
impl PartialEq for ProjectSQLAggregation {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLAggregation {}
impl std::hash::Hash for ProjectSQLAggregation {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_aggregation.py:393`
pub struct ProjectSQLGroupKey {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub aggregation: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub position: i64,
    pub source: crate::_project::project_sql_plan_aggregation::GroupKey,
    pub reference: crate::_project::project_sql_plan_aggregation::Reference,
    pub input: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub result: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
}
impl PartialEq for ProjectSQLGroupKey {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLGroupKey {}
impl std::hash::Hash for ProjectSQLGroupKey {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_aggregation.py:404`
pub struct ProjectSQLAggregate {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub aggregation: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub position: i64,
    pub source: crate::_project::project_sql_plan_aggregation::Aggregate,
    pub arguments: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
    pub order_by: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
    pub result: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub value_type: std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
}
impl PartialEq for ProjectSQLAggregate {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLAggregate {}
impl std::hash::Hash for ProjectSQLAggregate {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// Whether the SQL of the `sum` `sum` of `plan` gives 0 because there can be nothing to add.
#[must_use]
pub fn sum_or_zero(
    plan: &crate::_project::project_sql_plan::ProjectSQLPlan,
    sum: &ProjectSQLAggregate,
) -> bool {
    let stage = (plan.aggregations.iter()).find(|stage| stage.r#ref == sum.aggregation);
    let value = (sum.arguments.first())
        .and_then(|value| usize::try_from(value.position).ok())
        .and_then(|value| plan.expressions.get(value));
    or_zero(
        value.map(|value| &**value.value_type()),
        stage.is_some_and(|stage| stage.empty_input == ProjectSQLAggregateEmptyInput::NoGroups),
    )
}

/// [`sum_or_zero`] of a `sum` over a window.
#[must_use]
pub fn window_sum_or_zero(
    ast: &pietto_ast::ast_nodes::Ast,
    plan: &crate::_project::project_sql_plan::ProjectSQLPlan,
    sum: &crate::_project::project_sql_plan_windows::ProjectSQLWindow,
) -> bool {
    use pietto_semantic::py::ValidatedFrameOrValidatedFrameNotApplicable as Frame;
    let policy = (plan.window_policies.iter()).find(|policy| policy.r#ref == sum.policy);
    let has_row = policy.is_some_and(|policy| match &policy.specification.frame {
        Frame::ValidatedFrame(frame) => frame.resolved.holds_its_row(ast),
        Frame::ValidatedFrameNotApplicable(_) => false,
    });
    let mut values = plan.window_arguments.iter();
    let value = values.find(|value| Some(&value.r#ref) == sum.arguments.first());
    or_zero(value.and_then(|value| value.value_type.as_deref()), has_row)
}

fn or_zero(value: Option<&pietto_semantic::semantic::model::ValueType>, has_row: bool) -> bool {
    use pietto_semantic::semantic::aggregates::{SumOverNothing, sum_over_nothing};
    use pietto_semantic::semantic::model::EffectiveNullability::NonNull;
    let never_none = value.is_some_and(|value| value.nullability == NonNull);
    sum_over_nothing(never_none, has_row) == SumOverNothing::OrZero
}

/// py: `_project/project_sql_plan_aggregation.py:416`
pub struct ProjectSQLAggregateSite {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub owner:
        std::sync::Arc<pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence>,
    pub block: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub role: crate::_project::project_sql_plan_expressions::ProjectSQLExpressionRole,
    pub ordinal: i64,
    pub occurrence: crate::py::SelectItemOrSatisfyingClause,
    pub expression: pietto_ast::ast_nodes::Expr,
    pub aggregation: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub authority: std::sync::Arc<
        crate::_project::project_sql_plan_aggregation::ProjectSQLAggregationAuthority,
    >,
    pub evidence: crate::_project::project_sql_plan_aggregation::Evidence,
    pub references: Vec<crate::_project::project_sql_plan_aggregation::Reference>,
}
impl PartialEq for ProjectSQLAggregateSite {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLAggregateSite {}
impl std::hash::Hash for ProjectSQLAggregateSite {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_aggregation.py:431`
pub struct ProjectSQLResultReference {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub site:
        std::sync::Arc<crate::_project::project_sql_plan_aggregation::ProjectSQLAggregateSite>,
    pub expression: pietto_ast::ast_nodes::Expr,
    pub value_type: std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    pub reference: crate::_project::project_sql_plan_aggregation::Reference,
    pub port: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub symbol: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLSymbol>,
}
impl PartialEq for ProjectSQLResultReference {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLResultReference {}
impl std::hash::Hash for ProjectSQLResultReference {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_aggregation.py:442`
pub struct ProjectSQLAggregateArgumentCall {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub site:
        std::sync::Arc<crate::_project::project_sql_plan_aggregation::ProjectSQLAggregateSite>,
    pub expression: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::CallExpr>,
    pub value_type: std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    pub callee_symbol: std::sync::Arc<pietto_ir::ir::model::SymbolId>,
    pub arguments: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
}
impl PartialEq for ProjectSQLAggregateArgumentCall {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLAggregateArgumentCall {}
impl std::hash::Hash for ProjectSQLAggregateArgumentCall {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_aggregation.py:454`
pub struct ProjectSQLAggregateProjection {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub block: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub aggregation: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub semantic: std::sync::Arc<
        pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleSelectFact,
    >,
    pub source: crate::_project::project_sql_plan_aggregation::Output,
    pub input: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub export: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
}
impl PartialEq for ProjectSQLAggregateProjection {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLAggregateProjection {}
impl std::hash::Hash for ProjectSQLAggregateProjection {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_aggregation.py:465`
pub struct ProjectSQLAggregateRisk {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub aggregation: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub source: crate::_project::project_sql_plan_aggregation::Risk,
}
impl PartialEq for ProjectSQLAggregateRisk {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLAggregateRisk {}
impl std::hash::Hash for ProjectSQLAggregateRisk {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_aggregation.py:471`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum Witness {
    ProjectSQLAggregation(
        std::sync::Arc<crate::_project::project_sql_plan_aggregation::ProjectSQLAggregation>,
    ),
    ProjectSQLGroupKey(
        std::sync::Arc<crate::_project::project_sql_plan_aggregation::ProjectSQLGroupKey>,
    ),
    ProjectSQLAggregate(
        std::sync::Arc<crate::_project::project_sql_plan_aggregation::ProjectSQLAggregate>,
    ),
    ProjectSQLAggregateProjection(
        std::sync::Arc<
            crate::_project::project_sql_plan_aggregation::ProjectSQLAggregateProjection,
        >,
    ),
    ProjectSQLAggregateRisk(
        std::sync::Arc<crate::_project::project_sql_plan_aggregation::ProjectSQLAggregateRisk>,
    ),
}

/// py: `_project/project_sql_plan_aggregation.py:480`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectSQLAggregateDemandKind {
    /// `GROUPING_AND_EMPTY_INPUT`
    GroupingAndEmptyInput,
    /// `GROUP_COMPARISON`
    GroupComparison,
    /// `AGGREGATE_OPERATION`
    AggregateOperation,
    /// `RESULT_PROJECTION`
    ResultProjection,
    /// `RETAINED_RISK`
    RetainedRisk,
}
impl ProjectSQLAggregateDemandKind {
    pub const ALL: &'static [Self] = &[
        Self::GroupingAndEmptyInput,
        Self::GroupComparison,
        Self::AggregateOperation,
        Self::ResultProjection,
        Self::RetainedRisk,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::GroupingAndEmptyInput => "grouping_and_empty_input",
            Self::GroupComparison => "group_comparison",
            Self::AggregateOperation => "aggregate_operation",
            Self::ResultProjection => "result_projection",
            Self::RetainedRisk => "retained_risk",
        }
    }
}
impl PartialOrd for ProjectSQLAggregateDemandKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectSQLAggregateDemandKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_sql_plan_aggregation.py:489`
pub struct ProjectSQLAggregateDemand {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub kind: crate::_project::project_sql_plan_aggregation::ProjectSQLAggregateDemandKind,
    pub witness: crate::_project::project_sql_plan_aggregation::Witness,
    pub subject: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub origin: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
}
impl PartialEq for ProjectSQLAggregateDemand {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLAggregateDemand {}
impl std::hash::Hash for ProjectSQLAggregateDemand {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_aggregation.py:497`
pub fn aggregate_call(
    ast: &pietto_ast::ast_nodes::Ast,
    source: &crate::_project::project_sql_plan_aggregation::Aggregate,
) -> pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::CallExpr> {
    match source {
        Aggregate::ProjectAggregateExpressionAnalysis(analysis) => analysis.call(ast),
        Aggregate::ProjectJoinedAggregateOccurrence(occurrence) => occurrence.call,
    }
}

/// py: `_project/project_sql_plan_aggregation.py:501`
pub fn aggregate_key(
    ast: &pietto_ast::ast_nodes::Ast,
    source: &crate::_project::project_sql_plan_aggregation::Aggregate,
) -> crate::py::SelectItemOrCallExpr {
    let call = aggregate_call(ast, source);
    let item = match source {
        Aggregate::ProjectAggregateExpressionAnalysis(analysis) => analysis.item,
        Aggregate::ProjectJoinedAggregateOccurrence(occurrence) => occurrence.item,
    };
    if call.raw() != ast.get(item).expression.raw() {
        crate::py::SelectItemOrCallExpr::CallExpr(call)
    } else {
        crate::py::SelectItemOrCallExpr::SelectItem(item)
    }
}

/// py: `_project/project_sql_plan_aggregation.py:505`
pub fn composition_fact(
    output: &crate::_project::project_sql_plan_aggregation::Output,
) -> Option<
    std::sync::Arc<pietto_project_core::_project::model::ProjectAggregateCompositionResultFact>,
> {
    use pietto_project_core::_project::model::ProjectAnyAggregateResultFact as F;
    let fact = match output {
        Output::ProjectAggregateSelectedResult(result) => Some(&result.fact),
        Output::ProjectGroupedSelectedResult(result) => result.aggregate_fact.as_ref(),
        Output::ProjectJoinedStageOutputOccurrence(output) => {
            return output.composition.clone();
        }
    };
    match fact {
        Some(F::ProjectAggregateCompositionResultFact(fact)) => Some(fact.clone()),
        _ => None,
    }
}

/// py: `_project/project_sql_plan_aggregation.py:516`
pub fn composition_references(
    ast: &pietto_ast::ast_nodes::Ast,
    fact: &std::sync::Arc<
        pietto_project_core::_project::model::ProjectAggregateCompositionResultFact,
    >,
) -> Vec<pietto_ast::ast_nodes::Expr> {
    use pietto_ast::ast_nodes::Expr;
    pietto_semantic::semantic::aggregates::aggregate_composition_leaves(ast, fact.expression)
        .unwrap_or_default()
        .into_iter()
        .filter(|node| {
            matches!(
                node,
                Expr::NameExpr(_) | Expr::DottedNameExpr(_) | Expr::CallExpr(_)
            )
        })
        .collect()
}

/// py: `_project/project_sql_plan_aggregation.py:528`
pub fn _argument_nodes(
    ast: &pietto_ast::ast_nodes::Ast,
    expression: pietto_ast::ast_nodes::Expr,
) -> Vec<pietto_ast::ast_nodes::Expr> {
    let mut nodes = vec![expression];
    for child in pietto_semantic::semantic::aggregates::child_expressions(ast, expression) {
        nodes.extend(_argument_nodes(ast, child));
    }
    nodes
}

/// py: `_project/project_sql_plan_aggregation.py:541`
pub fn _reference_expression(
    _ast: &pietto_ast::ast_nodes::Ast,
    reference: &crate::_project::project_sql_plan_aggregation::Reference,
) -> Result<pietto_ast::ast_nodes::Expr, crate::_project::project_sql_plan::Raised> {
    // `project_sql_plan_expressions.reference_expression` over this module's `Reference` domain.
    use pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedNamespaceReferenceResolution as J;
    use pietto_project_core::_project::project_scalar_references::_name_expr;
    use pietto_project_core::py::GroupByItemOrExpressionOrOrderItem as O;
    Ok(match reference {
        Reference::Expression(expression) => *expression,
        Reference::ProjectRelationClauseDependencyFact(fact) => match &fact.source_occurrence {
            O::Expression(expression) => *expression,
            _ => {
                return Err(crate::_project::project_sql_plan::Raised::value_error(
                    "Expression reference requires an expression occurrence",
                ));
            }
        },
        Reference::ProjectJoinedSatisfyingOutputReference(reference) => {
            pietto_ast::ast_nodes::Expr::NameExpr(reference.expression)
        }
        Reference::ProjectJoinedSatisfyingAggregateReference(reference) => {
            pietto_ast::ast_nodes::Expr::CallExpr(reference.expression)
        }
        Reference::ProjectModuleExpressionReferenceFact(fact) => _name_expr(&fact.expression),
        Reference::ProjectJoinedNamespaceReferenceResolution(
            J::ProjectJoinedLetReferenceResolution(r),
        ) => _name_expr(&r.reference.expression),
        Reference::ProjectJoinedNamespaceReferenceResolution(
            J::ProjectScalarReferenceResolution(r),
        ) => _name_expr(&r.reference.expression),
    })
}

/// py: `_project/project_sql_plan_aggregation.py:547`
pub fn argument_evidence(source: &crate::_project::project_sql_plan_aggregation::Aggregate) -> Option<crate::py::ProjectAggregateExpressionAnalysisOrProjectConcreteJoinedNamespaceExpressionEtc1cda53>{
    use crate::py::ProjectAggregateExpressionAnalysisOrProjectConcreteJoinedNamespaceExpressionEtc1cda53 as E;
    match source {
        Aggregate::ProjectAggregateExpressionAnalysis(analysis) => {
            Some(E::ProjectAggregateExpressionAnalysis(analysis.clone()))
        }
        Aggregate::ProjectJoinedAggregateOccurrence(occurrence) => occurrence
            .argument_analysis
            .clone()
            .map(E::ProjectConcreteJoinedNamespaceExpression),
    }
}

/// py: `_project/project_sql_plan_aggregation.py:559`
pub fn result_type(
    source: &crate::_project::project_sql_plan_aggregation::Aggregate,
) -> std::sync::Arc<pietto_semantic::semantic::model::ValueType> {
    match source {
        Aggregate::ProjectAggregateExpressionAnalysis(analysis) => {
            analysis.result_value_type.clone()
        }
        Aggregate::ProjectJoinedAggregateOccurrence(occurrence) => {
            occurrence.result_value_type.clone()
        }
    }
}

/// py: `_project/project_sql_plan_aggregation.py:563`
pub fn reference_composition(
    reference: &crate::_project::project_sql_plan_aggregation::Reference,
) -> Option<
    std::sync::Arc<pietto_project_core::_project::model::ProjectAggregateCompositionResultFact>,
> {
    use pietto_project_core::_project::model::ProjectAnyAggregateResultFact as F;
    match reference {
        Reference::ProjectRelationClauseDependencyFact(fact) => match &fact.aggregate_result_fact {
            Some(F::ProjectAggregateCompositionResultFact(fact)) => Some(fact.clone()),
            _ => None,
        },
        Reference::ProjectJoinedSatisfyingOutputReference(reference) => {
            reference.output.composition.clone()
        }
        _ => None,
    }
}

/// py: `_project/project_sql_plan_aggregation.py:574`
pub fn site_compositions(
    site: &std::sync::Arc<crate::_project::project_sql_plan_aggregation::ProjectSQLAggregateSite>,
) -> Vec<std::sync::Arc<pietto_project_core::_project::model::ProjectAggregateCompositionResultFact>>
{
    if let Evidence::ProjectAggregateCompositionResultFact(fact) = &site.evidence {
        return vec![fact.clone()];
    }
    site.references
        .iter()
        .filter_map(reference_composition)
        .collect()
}

/// py: `_project/project_sql_plan_aggregation.py:586`
pub fn site_expansions(
    ast: &pietto_ast::ast_nodes::Ast,
    site: &std::sync::Arc<crate::_project::project_sql_plan_aggregation::ProjectSQLAggregateSite>,
) -> Result<
    indexmap::IndexMap<pietto_ast::ast_nodes::Expr, pietto_ast::ast_nodes::Expr>,
    crate::_project::project_sql_plan::Raised,
> {
    // shortcut: keyed by node identity; Python's dict keys AST nodes by value (equal spans), never seen to differ.
    let mut expansions = indexmap::IndexMap::new();
    for reference in &site.references {
        if let Some(fact) = reference_composition(reference) {
            expansions.insert(_reference_expression(ast, reference)?, fact.expression);
        }
    }
    Ok(expansions)
}

/// py: `_project/project_sql_plan_aggregation.py:594`
pub fn site_references(
    ast: &pietto_ast::ast_nodes::Ast,
    site: &std::sync::Arc<crate::_project::project_sql_plan_aggregation::ProjectSQLAggregateSite>,
) -> Result<
    Vec<crate::_project::project_sql_plan_aggregation::Reference>,
    crate::_project::project_sql_plan::Raised,
> {
    let mut references = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for reference in &site.references {
        let parts = match reference_composition(reference) {
            Some(fact) => composition_references(ast, &fact)
                .into_iter()
                .map(Reference::Expression)
                .collect(),
            None => vec![reference.clone()],
        };
        for part in parts {
            if seen.insert(_reference_expression(ast, &part)?.raw()) {
                references.push(part);
            }
        }
    }
    Ok(references)
}

/// py: `_project/project_sql_plan_aggregation.py:608`
pub fn site_types(
    _ast: &pietto_ast::ast_nodes::Ast,
    site: &std::sync::Arc<crate::_project::project_sql_plan_aggregation::ProjectSQLAggregateSite>,
) -> indexmap::IndexMap<
    pietto_ast::ast_nodes::Expr,
    std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
> {
    // shortcut: keyed by node identity; Python's dict keys AST nodes by value (equal spans), never seen to differ.
    let mut values = match &site.evidence {
        Evidence::ProjectAggregateExpressionAnalysis(analysis) => {
            return analysis.argument_value_types.clone();
        }
        Evidence::SatisfyingResultPredicateInfo(info) => info.expression_value_types.clone(),
        Evidence::ProjectAggregateCompositionResultFact(fact) => {
            fact.expression_value_types.clone()
        }
        Evidence::ProjectConcreteJoinedNamespaceExpression(expression) => {
            expression.value_types.clone()
        }
        Evidence::ProjectJoinedSatisfyingAnalysis(analysis) => analysis.value_types.clone(),
    };
    for fact in site_compositions(site) {
        values.extend(
            fact.expression_value_types
                .iter()
                .map(|(k, v)| (*k, v.clone())),
        );
    }
    values
}

/// py: `_project/project_sql_plan_aggregation.py:625`
pub fn result_key(
    ast: &pietto_ast::ast_nodes::Ast,
    site: &std::sync::Arc<ProjectSQLAggregateSite>,
    reference: &Reference,
) -> Result<ResultKey, crate::_project::project_sql_plan::Raised> {
    use crate::py::ProjectAggregateGroupedClauseReadinessOrProjectConcreteJoinedAggregationEtc15dfb4 as S;
    use pietto_ast::ast_nodes::Expr;
    use pietto_project_core::py::ProjectAggregateSchemaFactsOrProjectGroupedSchemaFacts as Candidate;
    let fail = |message: &str| {
        Err(crate::_project::project_sql_plan::Raised::value_error(
            message,
        ))
    };
    let key_of = |key: crate::py::SelectItemOrCallExpr| match key {
        crate::py::SelectItemOrCallExpr::SelectItem(item) => ResultKey::SelectItem(item),
        crate::py::SelectItemOrCallExpr::CallExpr(call) => ResultKey::CallExpr(call),
    };
    let item = match reference {
        Reference::Expression(reference) => {
            let inside = site_compositions(site).iter().any(|fact| {
                composition_references(ast, fact)
                    .iter()
                    .any(|part| part.raw() == reference.raw())
            });
            if !inside {
                return fail("Composition reference is outside its selected expression");
            }
            let expression = match reference {
                Expr::CallExpr(call) => {
                    let matches: Vec<_> = site
                        .authority
                        .aggregates
                        .iter()
                        .filter(|source| aggregate_call(ast, source) == *call)
                        .collect();
                    if matches.len() != 1 {
                        return fail("Composition call requires its exact aggregate occurrence");
                    }
                    return Ok(key_of(aggregate_key(ast, matches[0])));
                }
                Expr::NameExpr(id) => {
                    pietto_project_core::py::NameExprOrDottedNameExpr::NameExpr(*id)
                }
                Expr::DottedNameExpr(id) => {
                    pietto_project_core::py::NameExprOrDottedNameExpr::DottedNameExpr(*id)
                }
                _ => return fail("Composition result reference requires a call or group key"),
            };
            let source = match &site.authority.source {
                S::ProjectConcreteJoinedAggregation(joined) => {
                    // shortcut: Python's dict keys AST nodes by value (equal spans); keyed by identity here.
                    let keys: Vec<_> = joined
                        .stage_outputs
                        .iter()
                        .filter_map(|output| output.composition_group_keys.get(reference).cloned())
                        .collect();
                    if keys.len() != 1 {
                        return fail("Joined composition requires its exact group-key occurrence");
                    }
                    return Ok(ResultKey::GroupKey(joined_group_key(&keys[0])));
                }
                S::ProjectAggregateGroupedClauseReadiness(source) => source,
            };
            let finalization = &source.finalization;
            let (Some(Candidate::ProjectGroupedSchemaFacts(candidate)), Some(context)) =
                (&finalization.candidate, finalization.analyses.first())
            else {
                return fail("Composition group reference requires its original grouped scope");
            };
            if finalization.analyses.iter().any(|analysis| {
                analysis.definition != context.definition
                    || !std::sync::Arc::ptr_eq(&analysis.input_schema, &context.input_schema)
                    || !std::sync::Arc::ptr_eq(&analysis.let_scope, &context.let_scope)
            }) {
                return fail("Composition group references require one exact input scope");
            }
            let key = pietto_project_core::_project::aggregate_grouped_schema::_resolve_composition_group_key(
                ast,
                &context.definition,
                &expression,
                &context.input_schema,
                &context.let_scope,
                &candidate.group_keys,
            );
            return match key {
                Some(key) => Ok(ResultKey::GroupKey(any_group_key(&key))),
                None => fail("Composition reference requires one exact group key"),
            };
        }
        Reference::ProjectJoinedSatisfyingAggregateReference(reference) => {
            return Ok(key_of(aggregate_key(
                ast,
                &Aggregate::ProjectJoinedAggregateOccurrence(reference.aggregate.clone()),
            )));
        }
        Reference::ProjectJoinedSatisfyingOutputReference(reference) => reference.output.item,
        Reference::ProjectRelationClauseDependencyFact(fact) => match &fact.target_occurrence {
            pietto_project_core::py::ProjectAnyGroupKeyFactOrSelectItem::SelectItem(item) => *item,
            _ => return fail("Satisfying reference requires its retained result target"),
        },
        _ => return fail("Satisfying reference requires its retained result target"),
    };
    let authority = &site.authority;
    crate::_project::project_sql_plan::strict_zip(&[
        authority.outputs.len(),
        authority.output_keys.len(),
    ])?;
    let matches: Vec<&ResultKey> = authority
        .outputs
        .iter()
        .zip(&authority.output_keys)
        .filter(|(output, key)| {
            **key == ResultKey::SelectItem(item)
                || matches!(output, Output::ProjectJoinedStageOutputOccurrence(o) if o.item == item)
                || matches!(&authority.source, S::ProjectAggregateGroupedClauseReadiness(source)
                if source.finalization.group_projections.iter().any(|(selected, projected)| {
                    *selected == item && same_group_key(projected, key)
                }))
        })
        .map(|(_, key)| key)
        .collect();
    // Outputs that select one GROUP BY key twice (`k = key`, `j = key`) share
    // that key's one result; only distinct keys are ambiguous.
    if matches.is_empty() || matches.iter().any(|key| *key != matches[0]) {
        return fail("Satisfying target is not one exact aggregate-stage output");
    }
    Ok(matches[0].clone())
}

/// A single-relation group key as this module's `GroupKey`.
pub fn any_group_key(
    key: &pietto_project_core::_project::aggregate_grouped_schema::ProjectAnyGroupKeyFact,
) -> GroupKey {
    use pietto_project_core::_project::aggregate_grouped_schema::ProjectAnyGroupKeyFact as K;
    match key {
        K::ProjectGroupKeyFact(k) => GroupKey::ProjectGroupKeyFact(k.clone()),
        K::ProjectComputedGroupKeyFact(k) => GroupKey::ProjectComputedGroupKeyFact(k.clone()),
    }
}

/// A joined group key as this module's `GroupKey`.
pub fn joined_group_key(
    key: &pietto_project_core::_project::project_joined_aggregation::ProjectJoinedAnyGroupKey,
) -> GroupKey {
    use pietto_project_core::_project::project_joined_aggregation::ProjectJoinedAnyGroupKey as K;
    match key {
        K::ProjectJoinedGroupKeyOccurrence(k) => {
            GroupKey::ProjectJoinedGroupKeyOccurrence(k.clone())
        }
        K::ProjectJoinedComputedGroupKeyOccurrence(k) => {
            GroupKey::ProjectJoinedComputedGroupKeyOccurrence(k.clone())
        }
    }
}

/// `projected is key` (Python identity of the group-key object).
fn same_group_key(
    projected: &pietto_project_core::_project::aggregate_grouped_schema::ProjectAnyGroupKeyFact,
    key: &ResultKey,
) -> bool {
    use pietto_project_core::_project::aggregate_grouped_schema::ProjectAnyGroupKeyFact as K;
    match (projected, key) {
        (K::ProjectGroupKeyFact(a), ResultKey::GroupKey(GroupKey::ProjectGroupKeyFact(b))) => {
            std::sync::Arc::ptr_eq(a, b)
        }
        (
            K::ProjectComputedGroupKeyFact(a),
            ResultKey::GroupKey(GroupKey::ProjectComputedGroupKeyFact(b)),
        ) => std::sync::Arc::ptr_eq(a, b),
        _ => false,
    }
}

/// py: `_project/project_sql_plan_aggregation.py:720`
pub fn satisfying_effects(
    value: &ProjectSQLAggregationAuthority,
) -> Vec<
    std::sync::Arc<
        pietto_project_core::_project::project_joined_row_filter::ProjectJoinedRowRetentionEffect,
    >,
> {
    match &value.satisfying {
        Some(
            crate::py::ProjectJoinedSatisfyingAnalysisOrSatisfyingResultPredicateInfo::ProjectJoinedSatisfyingAnalysis(
                analysis,
            ),
        ) => analysis.retention_effects.clone(),
        _ => pietto_project_core::_project::project_joined_aggregation::_SATISFYING_RETENTION_EFFECTS
            .clone(),
    }
}

/// py: `_project/project_sql_plan_aggregation.py:728`
pub fn arguments(
    ast: &pietto_ast::ast_nodes::Ast,
    source: &crate::_project::project_sql_plan_aggregation::Aggregate,
) -> Result<Vec<pietto_ast::ast_nodes::Expr>, crate::_project::project_sql_plan::Raised> {
    // `aggregate_call` is typed as a `CallExpr`, so Python's "requires an original direct call" check holds.
    Ok(call_arguments(ast, aggregate_call(ast, source)))
}

/// py: `_project/project_sql_plan_aggregation.py:735`
pub const FILTERED_COUNT: &str = "filtered_count";

/// py: `_project/project_sql_plan_aggregation.py:736`
pub const FILTERED_SUM: &str = "filtered_sum";

/// `semantic.generators.generator_of`: the generator of a call written with one
/// (its Rust port still takes a placeholder argument).
pub(crate) fn generator_of(
    ast: &pietto_ast::ast_nodes::Ast,
    expression: pietto_ast::ast_nodes::Expr,
) -> Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::GeneratorExpr>> {
    let pietto_ast::ast_nodes::Expr::CallExpr(call) = expression else {
        return None;
    };
    match ast.get(call).arguments.as_slice() {
        [pietto_ast::ast_nodes::Expr::GeneratorExpr(generator)] => Some(*generator),
        _ => None,
    }
}

/// py: `_project/project_sql_plan_aggregation.py:739`. A flag reads no value: what it names are
/// places of the GROUP BY.
pub fn call_arguments(
    ast: &pietto_ast::ast_nodes::Ast,
    call: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::CallExpr>,
) -> Vec<pietto_ast::ast_nodes::Expr> {
    if is_flag(ast, pietto_ast::ast_nodes::Expr::CallExpr(call)) {
        return Vec::new();
    }
    let Some(generator) = generator_of(ast, pietto_ast::ast_nodes::Expr::CallExpr(call)) else {
        return ast.get(call).arguments.clone();
    };
    let operands = ast.get(generator).operands();
    if filtered_function(ast, pietto_ast::ast_nodes::Expr::CallExpr(call)).as_deref()
        == Some(FILTERED_COUNT)
    {
        operands[1..].to_vec()
    } else {
        operands
    }
}

/// py: `_project/project_sql_plan_aggregation.py:752`
pub fn filtered_function(
    ast: &pietto_ast::ast_nodes::Ast,
    call: pietto_ast::ast_nodes::Expr,
) -> Option<String> {
    let generator = generator_of(ast, call)?;
    let pietto_ast::ast_nodes::Expr::CallExpr(id) = call else {
        unreachable!("generator_of reads calls only");
    };
    let name = pietto_semantic::semantic::aggregates::callee_name(ast, id);
    let generator = ast.get(generator);
    if pietto_semantic::semantic::aggregates::GROUP_TEST_AGGREGATE_NAMES.contains(&name.as_str()) {
        return generator
            .condition
            .is_none()
            .then(|| format!("group_{name}"));
    }
    generator.condition?;
    Some(
        if matches!(generator.body, pietto_ast::ast_nodes::Expr::LiteralExpr(_)) {
            FILTERED_COUNT
        } else {
            FILTERED_SUM
        }
        .to_owned(),
    )
}

/// py: `_project/project_sql_plan_aggregation.py:770`
pub fn retained_members_valid(
    ast: &pietto_ast::ast_nodes::Ast,
    value: &std::sync::Arc<
        crate::_project::project_sql_plan_aggregation::ProjectSQLAggregationAuthority,
    >,
    owner: &std::sync::Arc<
        pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence,
    >,
) -> Result<bool, crate::_project::project_sql_plan::Raised> {
    use crate::py::ProjectAggregateGroupedClauseReadinessOrProjectConcreteJoinedAggregationEtc15dfb4 as Source;
    use pietto_project_core::_project::aggregate_grouped_clause_facts::ProjectRelationClauseDependencyKind;
    use pietto_project_core::_project::module_semantic_fact_preservation::{
        ProjectModuleCandidateBucketStatus, ProjectModuleFactOccurrenceRole,
    };
    use pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedNamespaceReferenceResolution as N;
    use pietto_project_core::_project::project_scalar_references::_name_expr;
    use pietto_project_core::py::ProjectAggregateSchemaFactsOrProjectGroupedSchemaFacts as Candidate;
    use pietto_project_core::py::ProjectAnyGroupKeyFactOrSelectItem as Target;
    use std::sync::Arc;
    crate::_project::project_sql_plan::strict_zip(&[value.keys.len(), value.key_references.len()])?;
    for (i, (key, references)) in value.keys.iter().zip(&value.key_references).enumerate() {
        let Some(first) = references.first() else {
            return Ok(false);
        };
        match key {
            GroupKey::ProjectGroupKeyFact(_) | GroupKey::ProjectComputedGroupKeyFact(_) => {
                let Reference::ProjectModuleExpressionReferenceFact(first) = first else {
                    return Ok(false);
                };
                if !Arc::ptr_eq(&first.owner, owner)
                    || first.role
                        != pietto_project_core::py::Role::ProjectModuleFactOccurrenceRole(
                            ProjectModuleFactOccurrenceRole::GroupKey,
                        )
                    || first.container_ordinal != i as i64
                    || first.dependency_ordinal != 0
                    || first.status != ProjectModuleCandidateBucketStatus::Concrete
                {
                    return Ok(false);
                }
                match key {
                    GroupKey::ProjectComputedGroupKeyFact(key) => {
                        if references.len() != 1
                            || first.input_field.is_some()
                            || _name_expr(&first.expression).raw() != ast.get(key.item).key.raw()
                            || first.let_candidates.as_slice() != [key.binding]
                        {
                            return Ok(false);
                        }
                    }
                    GroupKey::ProjectGroupKeyFact(key) => {
                        if first
                            .input_field
                            .as_ref()
                            .is_some_and(|field| !Arc::ptr_eq(field, &key.input_field))
                        {
                            return Ok(false);
                        }
                    }
                    _ => unreachable!("matched above"),
                }
            }
            GroupKey::ProjectJoinedGroupKeyOccurrence(_)
            | GroupKey::ProjectJoinedComputedGroupKeyOccurrence(_) => {
                let Source::ProjectConcreteJoinedAggregation(source) = &value.source else {
                    return Ok(false);
                };
                let valid = match key {
                    GroupKey::ProjectJoinedComputedGroupKeyOccurrence(key) => {
                        key.source_ordinal == i as i64
                            && Arc::ptr_eq(&key.input_filter, &source.input_filter)
                            && matches!(
                                references.as_slice(),
                                [Reference::ProjectJoinedNamespaceReferenceResolution(
                                    N::ProjectJoinedLetReferenceResolution(r),
                                )] if Arc::ptr_eq(r, &key.resolutions.0)
                            )
                    }
                    GroupKey::ProjectJoinedGroupKeyOccurrence(key) => {
                        key.source_ordinal == i as i64
                            && Arc::ptr_eq(&key.input_filter, &source.input_filter)
                            && matches!(
                                references.last(),
                                Some(Reference::ProjectJoinedNamespaceReferenceResolution(
                                    N::ProjectScalarReferenceResolution(r),
                                )) if r.target.as_ref().is_some_and(
                                    |t| Arc::ptr_eq(t, &key.field_semantics.scalar_field)
                                )
                            )
                    }
                    _ => unreachable!("matched above"),
                };
                if !valid {
                    return Ok(false);
                }
            }
        }
    }
    for reference in &value.satisfying_references {
        match &value.source {
            Source::ProjectConcreteJoinedAggregation(source) => {
                let present = match reference {
                    Reference::ProjectJoinedSatisfyingOutputReference(r) => source
                        .stage_outputs
                        .iter()
                        .any(|o| Arc::ptr_eq(&r.output, o)),
                    Reference::ProjectJoinedSatisfyingAggregateReference(r) => source
                        .aggregates
                        .iter()
                        .any(|a| Arc::ptr_eq(&r.aggregate, a)),
                    _ => false,
                };
                if !present {
                    return Ok(false);
                }
            }
            Source::ProjectAggregateGroupedClauseReadiness(source) => {
                let Reference::ProjectRelationClauseDependencyFact(reference) = reference else {
                    return Ok(false);
                };
                if reference.kind != ProjectRelationClauseDependencyKind::SatisfyingOutput {
                    return Ok(false);
                }
                let Some(candidate) = &source.finalization.candidate else {
                    return Ok(false);
                };
                let Target::SelectItem(target) = &reference.target_occurrence else {
                    return Ok(false);
                };
                // (field, fact) of each selected result whose item is the target occurrence.
                let matched: Vec<_> = match candidate {
                    Candidate::ProjectAggregateSchemaFacts(facts) => facts
                        .selected_results
                        .iter()
                        .filter(|(item, _)| *item == target)
                        .map(|(_, r)| (r.field.clone(), Some(r.fact.clone())))
                        .collect(),
                    Candidate::ProjectGroupedSchemaFacts(facts) => facts
                        .selected_results
                        .iter()
                        .filter(|(item, _)| *item == target)
                        .map(|(_, r)| (r.field.clone(), r.aggregate_fact.clone()))
                        .collect(),
                };
                let [(field, fact)] = matched.as_slice() else {
                    return Ok(false);
                };
                if !Arc::ptr_eq(&reference.target_field, field)
                    || !same_result_fact(reference.aggregate_result_fact.as_ref(), fact.as_ref())
                {
                    return Ok(false);
                }
            }
        }
    }
    Ok(true)
}

/// `a is b` over two optional aggregate result facts.
fn same_result_fact(
    a: Option<&pietto_project_core::_project::model::ProjectAnyAggregateResultFact>,
    b: Option<&pietto_project_core::_project::model::ProjectAnyAggregateResultFact>,
) -> bool {
    use pietto_project_core::_project::model::ProjectAnyAggregateResultFact as F;
    match (a, b) {
        (None, None) => true,
        (Some(F::ProjectAggregateResultFact(a)), Some(F::ProjectAggregateResultFact(b))) => {
            std::sync::Arc::ptr_eq(a, b)
        }
        (
            Some(F::ProjectAggregateCompositionResultFact(a)),
            Some(F::ProjectAggregateCompositionResultFact(b)),
        ) => std::sync::Arc::ptr_eq(a, b),
        _ => false,
    }
}
