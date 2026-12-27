//! Mirror of `pietto._project.project_sql_plan_windows` (`src/pietto/_project/project_sql_plan_windows.py`, 1152 lines; Pietto 191f0eed).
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

/// py: `_project/project_sql_plan_windows.py:100`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum Source {
    ProjectModuleWindowOutputFact(std::sync::Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleWindowOutputFact>),
    ProjectConcreteWindowComputation(std::sync::Arc<pietto_project_core::_project::project_joined_windows::ProjectConcreteWindowComputation>),
    ProjectNoJoinHiddenWindowComputation(std::sync::Arc<pietto_project_core::_project::project_final_outputs::ProjectNoJoinHiddenWindowComputation>),
}

/// py: `_project/project_sql_plan_windows.py:105`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum Selected {
    ProjectModuleWindowOutputFact(std::sync::Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleWindowOutputFact>),
    ProjectSelectedWindowResultBinding(std::sync::Arc<pietto_project_core::_project::project_joined_windows::ProjectSelectedWindowResultBinding>),
}

/// py: `_project/project_sql_plan_windows.py:106`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Analysis {
    WindowExpressionAnalysis(
        std::sync::Arc<pietto_semantic::semantic::window_semantics::WindowExpressionAnalysis>,
    ),
    AggregateWindowAnalysis(
        std::sync::Arc<pietto_semantic::semantic::window_semantics::AggregateWindowAnalysis>,
    ),
    WindowComputationAnalysis(
        std::sync::Arc<pietto_semantic::semantic::window_semantics::WindowComputationAnalysis>,
    ),
    AggregateWindowComputation(
        std::sync::Arc<pietto_semantic::semantic::window_semantics::AggregateWindowComputation>,
    ),
}

/// py: `_project/project_sql_plan_windows.py:113`
/// The occurrence-neutral results of hidden and joined window sites
/// (`WindowComputationAnalysis`, `AggregateWindowComputation`).
pub fn is_computation(value: &Analysis) -> bool {
    matches!(
        value,
        Analysis::WindowComputationAnalysis(_) | Analysis::AggregateWindowComputation(_)
    )
}

/// py: `_project/project_sql_plan_windows.py:114`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum InputContext {
    WindowComputationInput(std::sync::Arc<pietto_project_core::_project::window_semantics::WindowComputationInput>),
    ProjectNoJoinWindowInput(std::sync::Arc<pietto_project_core::_project::project_final_outputs::ProjectNoJoinWindowInput>),
    ProjectJoinedWindowInputNamespace(std::sync::Arc<pietto_project_core::_project::project_joined_windows::ProjectJoinedWindowInputNamespace>),
}

/// py: `_project/project_sql_plan_windows.py:119`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum InputUse {
    WindowDependencyOccurrence(std::sync::Arc<pietto_project_core::_project::window_semantics::WindowDependencyOccurrence>),
    ProjectWindowDependencyOccurrence(std::sync::Arc<pietto_project_core::_project::project_joined_windows::ProjectWindowDependencyOccurrence>),
    ProjectNoJoinHiddenWindowInputUse(std::sync::Arc<pietto_project_core::_project::project_final_outputs::ProjectNoJoinHiddenWindowInputUse>),
}

/// py: `_project/project_sql_plan_windows.py:124`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum Qualify {
    ProjectNoJoinQualify(
        std::sync::Arc<pietto_project_core::_project::project_final_outputs::ProjectNoJoinQualify>,
    ),
    ProjectConcreteJoinedQualify(
        std::sync::Arc<
            pietto_project_core::_project::project_joined_qualify::ProjectConcreteJoinedQualify,
        >,
    ),
}

/// py: `_project/project_sql_plan_windows.py:125`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum Reference {
    ProjectNoJoinQualifyReferenceResolution(std::sync::Arc<pietto_project_core::_project::project_final_outputs::ProjectNoJoinQualifyReferenceResolution>),
    ProjectQualifyReferenceResolution(std::sync::Arc<pietto_project_core::_project::project_joined_qualify::ProjectQualifyReferenceResolution>),
    ProjectNoJoinHiddenWindowComputation(std::sync::Arc<pietto_project_core::_project::project_final_outputs::ProjectNoJoinHiddenWindowComputation>),
    ProjectConcreteWindowComputation(std::sync::Arc<pietto_project_core::_project::project_joined_windows::ProjectConcreteWindowComputation>),
}

/// py: `_project/project_sql_plan_windows.py:131`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Navigation {
    NavigationWindowSemanticFact(
        std::sync::Arc<pietto_semantic::semantic::window_semantics::NavigationWindowSemanticFact>,
    ),
    NavigationWindowComputation(
        std::sync::Arc<pietto_semantic::semantic::window_semantics::NavigationWindowComputation>,
    ),
}

/// py: `_project/project_sql_plan_windows.py:132`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum FrameValue {
    FrameValueWindowSemanticFact(
        std::sync::Arc<pietto_semantic::semantic::window_semantics::FrameValueWindowSemanticFact>,
    ),
    FrameValueWindowComputation(
        std::sync::Arc<pietto_semantic::semantic::window_semantics::FrameValueWindowComputation>,
    ),
}

/// py: `_project/project_sql_plan_windows.py:136`
pub struct ProjectSQLWindowAuthority {
    pub root: crate::py::ProjectModuleRelationSemanticFactsOrProjectConcreteNoJoinReplayEtc8c0b18,
    pub selected: Vec<crate::_project::project_sql_plan_windows::Selected>,
    pub hidden: Vec<
        crate::py::ProjectNoJoinHiddenWindowComputationOrProjectConcreteWindowComputationEtc282eb3,
    >,
    pub named: Option<
        std::sync::Arc<pietto_semantic::semantic::window_semantics::ResolvedNamedWindowNamespace>,
    >,
    pub qualify: Option<crate::_project::project_sql_plan_windows::Qualify>,
}
impl PartialEq for ProjectSQLWindowAuthority {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLWindowAuthority {}
impl std::hash::Hash for ProjectSQLWindowAuthority {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_windows.py:150`
pub fn authority(
    entry: &pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry,
) -> Result<
    Option<std::sync::Arc<ProjectSQLWindowAuthority>>,
    crate::_project::project_sql_plan::Raised,
> {
    use crate::py::ProjectModuleRelationSemanticFactsOrProjectConcreteNoJoinReplayEtc8c0b18 as Root;
    use crate::py::ProjectNoJoinHiddenWindowComputationOrProjectConcreteWindowComputationEtc282eb3 as Hidden;
    use pietto_project_core::_project::project_final_outputs::ProjectFinalOutputRoot as R;
    use pietto_project_core::py::ResolvedNamedWindowNamespaceOrNamedWindowResolutionFailure as N;
    use pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry as E;
    let resolved = |named: &Option<N>| match named {
        None => Ok(None),
        Some(N::ResolvedNamedWindowNamespace(named)) => Ok(Some(named.clone())),
        Some(_) => Err(crate::_project::project_sql_plan::Raised::value_error(
            "Windows require a successful original named namespace",
        )),
    };
    let (root, selected, hidden, named, qualify): (_, Vec<Selected>, Vec<_>, _, Option<Qualify>) =
        match entry {
            E::ProjectIRReusedEffectiveOutput(_) | E::ProjectIRReboundExistingOutput(_) => {
                let facts = match entry {
                    E::ProjectIRReusedEffectiveOutput(e) => {
                        e.semantic_entry.fragment.semantic_facts()
                    }
                    E::ProjectIRReboundExistingOutput(e) => {
                        e.semantic_entry.fragment.semantic_facts()
                    }
                    _ => unreachable!(),
                };
                let selected: Vec<Selected> = facts
                    .window_outputs
                    .iter()
                    .cloned()
                    .map(Selected::ProjectModuleWindowOutputFact)
                    .collect();
                let named = resolved(&facts.named_window_namespace)?;
                (
                    Root::ProjectModuleRelationSemanticFacts(facts),
                    selected,
                    Vec::new(),
                    named,
                    None,
                )
            }
            E::ProjectIRCompletedQueryBlockOutput(e) => match &e.semantic_entry.root {
                R::ProjectConcreteNoJoinReplay(root) => (
                    Root::ProjectConcreteNoJoinReplay(root.clone()),
                    root.window_outputs
                        .iter()
                        .cloned()
                        .map(Selected::ProjectModuleWindowOutputFact)
                        .collect(),
                    root.qualify
                        .hidden_attempts
                        .iter()
                        .cloned()
                        .map(Hidden::ProjectNoJoinHiddenWindowComputation)
                        .collect(),
                    resolved(&root.semantic_facts.named_window_namespace)?,
                    root.qualify
                        .clause
                        .is_some()
                        .then(|| Qualify::ProjectNoJoinQualify(root.qualify.clone())),
                ),
                R::ProjectConcreteJoinedQualify(root) => (
                    Root::ProjectConcreteJoinedQualify(root.clone()),
                    root.window_stage
                        .selected_results
                        .iter()
                        .cloned()
                        .map(Selected::ProjectSelectedWindowResultBinding)
                        .collect(),
                    root.hidden_computations
                        .iter()
                        .cloned()
                        .map(Hidden::ProjectConcreteWindowComputation)
                        .collect(),
                    Some(root.window_stage.named_namespace.clone()),
                    root.qualify_clause
                        .is_some()
                        .then(|| Qualify::ProjectConcreteJoinedQualify(root.clone())),
                ),
            },
            _ => return Ok(None),
        };
    if selected.is_empty() && hidden.is_empty() && qualify.is_none() {
        return Ok(None);
    }
    Ok(Some(std::sync::Arc::new(ProjectSQLWindowAuthority {
        root,
        selected,
        hidden,
        named,
        qualify,
    })))
}

/// py: `_project/project_sql_plan_windows.py:190`
pub fn selected_source(value: &Selected) -> Source {
    match value {
        Selected::ProjectSelectedWindowResultBinding(binding) => {
            Source::ProjectConcreteWindowComputation(binding.computation.clone())
        }
        Selected::ProjectModuleWindowOutputFact(fact) => {
            Source::ProjectModuleWindowOutputFact(fact.clone())
        }
    }
}

/// py: `_project/project_sql_plan_windows.py:198`
pub fn sources(value: &ProjectSQLWindowAuthority) -> Vec<Source> {
    use crate::py::ProjectNoJoinHiddenWindowComputationOrProjectConcreteWindowComputationEtc282eb3 as Hidden;
    value
        .selected
        .iter()
        .map(selected_source)
        .chain(value.hidden.iter().map(|item| match item {
            Hidden::ProjectNoJoinHiddenWindowComputation(c) => {
                Source::ProjectNoJoinHiddenWindowComputation(c.clone())
            }
            Hidden::ProjectConcreteWindowComputation(c) => {
                Source::ProjectConcreteWindowComputation(c.clone())
            }
        }))
        .collect()
}

/// py: `_project/project_sql_plan_windows.py:202`
pub fn analysis(source: &Source) -> Result<Analysis, crate::_project::project_sql_plan::Raised> {
    use pietto_project_core::_project::module_semantic_fact_preservation::_WindowAnalysis as M;
    use pietto_project_core::_project::project_joined_windows::_Computation as J;
    use pietto_project_core::py::WindowComputationAnalysisOrAggregateWindowComputationEtc306895 as H;
    let result = match source {
        Source::ProjectModuleWindowOutputFact(fact) => match &fact.analysis {
            Some(M::WindowExpressionAnalysis(a)) => {
                Some(Analysis::WindowExpressionAnalysis(a.clone()))
            }
            Some(M::AggregateWindowAnalysis(a)) => {
                Some(Analysis::AggregateWindowAnalysis(a.clone()))
            }
            _ => None,
        },
        Source::ProjectConcreteWindowComputation(c) => Some(match &c.analysis {
            J::WindowComputationAnalysis(a) => Analysis::WindowComputationAnalysis(a.clone()),
            J::AggregateWindowComputation(a) => Analysis::AggregateWindowComputation(a.clone()),
        }),
        Source::ProjectNoJoinHiddenWindowComputation(c) => match &c.analysis {
            Some(H::WindowComputationAnalysis(a)) => {
                Some(Analysis::WindowComputationAnalysis(a.clone()))
            }
            Some(H::AggregateWindowComputation(a)) => {
                Some(Analysis::AggregateWindowComputation(a.clone()))
            }
            _ => None,
        },
    };
    result.ok_or_else(|| {
        crate::_project::project_sql_plan::Raised::value_error(
            "Window computation requires its retained successful analysis",
        )
    })
}

/// py: `_project/project_sql_plan_windows.py:211`
pub fn effective(
    source: &Source,
) -> Result<
    pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::WindowExpr>,
    crate::_project::project_sql_plan::Raised,
> {
    Ok(match analysis(source)? {
        Analysis::WindowComputationAnalysis(a) => a.expression,
        Analysis::AggregateWindowComputation(a) => a.expression,
        Analysis::WindowExpressionAnalysis(a) => a.semantic_fact.expression,
        Analysis::AggregateWindowAnalysis(a) => a.semantic_fact.expression,
    })
}

/// py: `_project/project_sql_plan_windows.py:220`
pub fn authored(
    source: &Source,
) -> Result<
    pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::WindowExpr>,
    crate::_project::project_sql_plan::Raised,
> {
    Ok(match analysis(source)? {
        Analysis::WindowComputationAnalysis(a) => a.authored_expression(),
        Analysis::AggregateWindowComputation(a) => a.authored_expression(),
        Analysis::WindowExpressionAnalysis(a) => a.authored_expression(),
        Analysis::AggregateWindowAnalysis(a) => a.authored_expression(),
    })
}

/// The private stage-port key a window input or QUALIFY operand resolves to
/// (`ProjectSQLStagePort.key`).
pub type StageKey = crate::py::ProjectRowFieldOrLetBindingEtc4210bf;

/// A `TableDef`/`QueryDef` occurrence definition; any other definition is `None`.
pub(crate) fn relation_definition(
    definition: &pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652,
) -> Option<pietto_project_core::py::TableDefOrQueryDef> {
    use pietto_ast::ast_nodes::Definition as D;
    use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as O;
    use pietto_project_core::py::TableDefOrQueryDef as R;
    match definition {
        O::Definition(D::TableDef(id)) => Some(R::TableDef(*id)),
        O::Definition(D::QueryDef(id)) => Some(R::QueryDef(*id)),
        _ => None,
    }
}

fn relation_raw(
    definition: &pietto_project_core::py::TableDefOrQueryDef,
) -> pietto_ast::ast_nodes::NodeId {
    use pietto_project_core::py::TableDefOrQueryDef as R;
    match definition {
        R::TableDef(id) => id.raw(),
        R::QueryDef(id) => id.raw(),
    }
}

/// `(definition.let_clause, definition.select_items)`.
fn relation_parts<'a>(
    ast: &'a pietto_ast::ast_nodes::Ast,
    definition: &pietto_project_core::py::TableDefOrQueryDef,
) -> (
    Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::LetClause>>,
    &'a [pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>],
) {
    use pietto_project_core::py::TableDefOrQueryDef as R;
    match definition {
        R::TableDef(id) => {
            let node = ast.get(*id);
            (node.let_clause, &node.select_items)
        }
        R::QueryDef(id) => {
            let node = ast.get(*id);
            (node.let_clause, &node.select_items)
        }
    }
}

/// A Project input target as a stage key (a `SelectItem` is a `ResultKey`).
fn target_key(
    target: &pietto_project_core::py::ProjectRowFieldOrLetBindingOrSelectItem,
) -> StageKey {
    use pietto_project_core::py::ProjectRowFieldOrLetBindingOrSelectItem as T;
    match target {
        T::ProjectRowField(field) => StageKey::ProjectRowField(field.clone()),
        T::LetBinding(id) => StageKey::LetBinding(*id),
        T::SelectItem(id) => StageKey::ResultKey(
            crate::_project::project_sql_plan_aggregation::ResultKey::SelectItem(*id),
        ),
    }
}

/// `left is right` over Project input targets.
fn same_target(
    left: &pietto_project_core::py::ProjectRowFieldOrLetBindingOrSelectItem,
    right: &pietto_project_core::py::ProjectRowFieldOrLetBindingOrSelectItem,
) -> bool {
    use pietto_project_core::py::ProjectRowFieldOrLetBindingOrSelectItem as T;
    match (left, right) {
        (T::ProjectRowField(a), T::ProjectRowField(b)) => std::sync::Arc::ptr_eq(a, b),
        (T::LetBinding(a), T::LetBinding(b)) => a == b,
        (T::SelectItem(a), T::SelectItem(b)) => a == b,
        _ => false,
    }
}

/// py: `_project/project_sql_plan_windows.py:224`
/// Check a supplied association, without looking up an expression or choosing a target.
pub fn project_targets_valid(
    ast: &pietto_ast::ast_nodes::Ast,
    context: &crate::py::WindowComputationInputOrProjectNoJoinWindowInput,
) -> bool {
    use crate::py::WindowComputationInputOrProjectNoJoinWindowInput as C;
    use pietto_ast::ast_nodes::Expr;
    use pietto_project_core::py::ProjectRowFieldOrLetBindingOrSelectItem as T;
    use pietto_semantic::semantic::window_input_analysis::WindowInputOriginKind as O;
    let (schema, targets, definition, scope) = match context {
        C::WindowComputationInput(c) => (
            c.project_schema.as_ref(),
            &c.project_targets,
            Some(c.definition.clone()),
            &c.scope,
        ),
        C::ProjectNoJoinWindowInput(c) => (
            Some(&c.input_schema),
            &c.targets,
            relation_definition(&c.owner.definition),
            &c.scope,
        ),
    };
    let (Some(schema), Some(definition)) = (schema, definition) else {
        return false;
    };
    if targets.len() != scope.bindings.len() {
        return false;
    }
    let (let_clause, selected) = relation_parts(ast, &definition);
    let lets: &[_] = match let_clause {
        None => &[],
        Some(clause) => &ast.get(clause).bindings,
    };
    scope
        .bindings
        .iter()
        .zip(targets)
        .all(|(binding, target)| match (binding.origin, target) {
            (O::UpstreamField, T::ProjectRowField(field)) => {
                schema.fields.values().any(|f| std::sync::Arc::ptr_eq(f, field))
                    && field.name == binding.target_name
            }
            (O::UpstreamField, _) => false,
            (O::LetBinding, T::LetBinding(id)) => {
                lets.contains(id) && ast.get(*id).name == binding.target_name
            }
            (O::LetBinding, _) => false,
            (_, T::SelectItem(id)) => {
                selected.contains(id)
                    && !matches!(ast.get(*id).expression, Expr::WindowExpr(_))
                    && pietto_project_core::_project::module_semantic_fact_preservation::_projection_output_name(ast, *id).as_deref()
                        == Some(binding.target_name.as_str())
            }
            _ => false,
        })
}

/// py: `_project/project_sql_plan_windows.py:279`
pub fn input_context(
    ast: &pietto_ast::ast_nodes::Ast,
    source: &Source,
) -> Result<InputContext, crate::_project::project_sql_plan::Raised> {
    use crate::_project::project_sql_plan::Raised;
    use crate::py::WindowComputationInputOrProjectNoJoinWindowInput as C;
    use pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleCandidateBucketStatus as Status;
    use std::sync::Arc;
    match source {
        Source::ProjectModuleWindowOutputFact(source) => {
            let fact = match (&source.project_fact, &source.retained_project_fact) {
                (Some(fact), Some(retained))
                    if source.status == Status::Concrete && Arc::ptr_eq(fact, retained) =>
                {
                    fact
                }
                _ => {
                    return Err(Raised::value_error(
                        "Selected window has no concrete original project fact",
                    ));
                }
            };
            let Some(result) =
                pietto_project_core::_project::window_semantics::retained_window_computation_input(
                    fact,
                )
                .filter(|result| {
                    result.project_schema.is_some()
                        && result.item == source.item
                        && relation_raw(&result.definition)
                            == pietto_project_core::_project::module_catalog::occ_def_raw(
                                &source.owner.definition,
                            )
                })
            else {
                return Err(Raised::value_error(
                    "Selected window lost its original input bindings",
                ));
            };
            if !project_targets_valid(ast, &C::WindowComputationInput(result.clone())) {
                return Err(Raised::value_error(
                    "Selected window Project correspondence is incomplete or foreign",
                ));
            }
            Ok(InputContext::WindowComputationInput(result))
        }
        Source::ProjectNoJoinHiddenWindowComputation(source) => {
            let context = match (&source.input_context, &source.input_uses) {
                (Some(context), Some(_)) if Arc::ptr_eq(&context.scope, &source.scope) => context,
                _ => {
                    return Err(Raised::value_error(
                        "Hidden window lost construction-time input preparation",
                    ));
                }
            };
            if !project_targets_valid(ast, &C::ProjectNoJoinWindowInput(context.clone())) {
                return Err(Raised::value_error(
                    "Hidden window Project correspondence is incomplete or foreign",
                ));
            }
            Ok(InputContext::ProjectNoJoinWindowInput(context.clone()))
        }
        Source::ProjectConcreteWindowComputation(source) => Ok(
            InputContext::ProjectJoinedWindowInputNamespace(source.input_namespace.clone()),
        ),
    }
}

/// py: `_project/project_sql_plan_windows.py:316`
pub fn input_uses(
    ast: &pietto_ast::ast_nodes::Ast,
    source: &Source,
) -> Result<Vec<InputUse>, crate::_project::project_sql_plan::Raised> {
    input_context(ast, source)?;
    Ok(match source {
        Source::ProjectModuleWindowOutputFact(source) => source
            .project_fact
            .as_ref()
            .expect("input_context checked the project fact")
            .dependency_occurrences
            .iter()
            .cloned()
            .map(InputUse::WindowDependencyOccurrence)
            .collect(),
        Source::ProjectNoJoinHiddenWindowComputation(source) => source
            .input_uses
            .as_ref()
            .expect("input_context checked the input uses")
            .iter()
            .cloned()
            .map(InputUse::ProjectNoJoinHiddenWindowInputUse)
            .collect(),
        Source::ProjectConcreteWindowComputation(source) => source
            .dependencies
            .iter()
            .cloned()
            .map(InputUse::ProjectWindowDependencyOccurrence)
            .collect(),
    })
}

/// py: `_project/project_sql_plan_windows.py:327`
pub fn joined_target(
    binding: &std::sync::Arc<
        pietto_project_core::_project::project_joined_windows::ProjectJoinedWindowInputBinding,
    >,
) -> Result<StageKey, crate::_project::project_sql_plan::Raised> {
    use crate::_project::project_sql_plan::Raised;
    use crate::_project::project_sql_plan_aggregation::{ResultKey, joined_group_key};
    if let Some(output) = &binding.stage_output {
        if let Some(key) = &output.group_key {
            return Ok(StageKey::ResultKey(ResultKey::GroupKey(joined_group_key(
                key,
            ))));
        }
        let Some(aggregate) = &output.aggregate else {
            return Err(Raised::value_error(
                "Window group input lost its aggregate output",
            ));
        };
        return Ok(StageKey::ResultKey(ResultKey::SelectItem(aggregate.item)));
    }
    if let Some(value) = &binding.let_value {
        return Ok(StageKey::ProjectJoinedLetOccurrence(
            value.occurrence.clone(),
        ));
    }
    match &binding.joined_field {
        None => Err(Raised::value_error(
            "Window row input lost its exact joined field",
        )),
        Some(field) => Ok(StageKey::ProjectScalarEnvironmentField(
            field.scalar_field.clone(),
        )),
    }
}

/// py: `_project/project_sql_plan_windows.py:342`
pub fn group_target(
    target: StageKey,
    aggregate: Option<
        &crate::_project::project_sql_plan_aggregation::ProjectSQLAggregationAuthority,
    >,
) -> StageKey {
    use crate::_project::project_sql_plan_aggregation::{ResultKey, any_group_key};
    use crate::py::ProjectAggregateGroupedClauseReadinessOrProjectConcreteJoinedAggregationEtc15dfb4 as A;
    if let (Some(aggregate), StageKey::ResultKey(ResultKey::SelectItem(target_item))) =
        (aggregate, &target)
        && let A::ProjectAggregateGroupedClauseReadiness(source) = &aggregate.source
        && let Some((_, key)) = source
            .finalization
            .group_projections
            .iter()
            .find(|(item, _)| item == target_item)
    {
        return StageKey::ResultKey(ResultKey::GroupKey(any_group_key(key)));
    }
    target
}

/// py: `_project/project_sql_plan_windows.py:356`
pub fn input_target(
    ast: &pietto_ast::ast_nodes::Ast,
    source: &Source,
    r#use: &InputUse,
    aggregate: Option<
        &crate::_project::project_sql_plan_aggregation::ProjectSQLAggregationAuthority,
    >,
) -> Result<Option<StageKey>, crate::_project::project_sql_plan::Raised> {
    use crate::_project::project_sql_plan::Raised;
    use pietto_project_core::_project::window_semantics::WindowDependencyRole as D;
    use pietto_project_core::py::ProjectJoinedWindowInputNamespaceOrProjectJoinedWindowInputBindingEtcfe7e2a as J;
    use std::sync::Arc;
    let role = match r#use {
        InputUse::WindowDependencyOccurrence(u) => u.role,
        InputUse::ProjectWindowDependencyOccurrence(u) => u.role,
        InputUse::ProjectNoJoinHiddenWindowInputUse(u) => u.role,
    };
    if role == D::RelationInput {
        return Ok(None);
    }
    let target = match r#use {
        InputUse::WindowDependencyOccurrence(u) => {
            let context = input_context(ast, source)?;
            let (InputContext::WindowComputationInput(context), Some(computation), Some(binding)) =
                (&context, &u.computation, &u.binding)
            else {
                return Err(Raised::value_error(
                    "Selected window use lost its original binding context",
                ));
            };
            if !Arc::ptr_eq(computation, context) {
                return Err(Raised::value_error(
                    "Selected window use lost its original binding context",
                ));
            }
            let matched: Vec<_> = context
                .scope
                .bindings
                .iter()
                .zip(&context.project_targets)
                .filter(|(member, _)| Arc::ptr_eq(member, binding))
                .map(|(_, target)| target)
                .collect();
            let [target] = matched[..] else {
                return Err(Raised::value_error(
                    "Window binding is not an exact retained member",
                ));
            };
            target_key(target)
        }
        InputUse::ProjectNoJoinHiddenWindowInputUse(u) => {
            let lost = || Raised::value_error("Hidden window use lost its preparation result");
            let same_context = matches!(
                input_context(ast, source)?,
                InputContext::ProjectNoJoinWindowInput(c) if Arc::ptr_eq(&c, &u.context)
            );
            if !same_context || u.hidden != authored(source)? {
                return Err(lost());
            }
            let (Some(binding), Some(target)) = (&u.binding, &u.target) else {
                return Err(lost());
            };
            let matches: Vec<_> = u
                .context
                .scope
                .bindings
                .iter()
                .zip(&u.context.targets)
                .filter(|(member, _)| Arc::ptr_eq(member, binding))
                .map(|(_, target)| target)
                .collect();
            if !matches!(matches[..], [only] if same_target(only, target)) {
                return Err(Raised::value_error(
                    "Hidden input lost its exact Project target correspondence",
                ));
            }
            target_key(target)
        }
        InputUse::ProjectWindowDependencyOccurrence(u) => match &u.target {
            J::ProjectJoinedWindowInputBinding(binding) => joined_target(binding)?,
            J::ProjectJoinedWindowInputNamespace(_) => {
                return Err(Raised::value_error(
                    "Joined field use requires an original input binding",
                ));
            }
        },
    };
    Ok(Some(group_target(target, aggregate)))
}

/// py: `_project/project_sql_plan_windows.py:405`
pub fn result_type(
    source: &Source,
) -> Result<
    std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    crate::_project::project_sql_plan::Raised,
> {
    let result = match analysis(source)? {
        Analysis::WindowComputationAnalysis(a) => a.result.clone(),
        Analysis::AggregateWindowComputation(a) => a.result.clone(),
        Analysis::WindowExpressionAnalysis(a) => a.semantic_fact.result.clone(),
        Analysis::AggregateWindowAnalysis(a) => a.semantic_fact.result.clone(),
    };
    match &result.value_type {
        Some(value_type)
            if value_type.kind == pietto_semantic::semantic::model::ValueTypeKind::Known =>
        {
            Ok(value_type.clone())
        }
        _ => Err(crate::_project::project_sql_plan::Raised::value_error(
            "Window result requires its original concrete type",
        )),
    }
}

/// py: `_project/project_sql_plan_windows.py:415`
pub fn components(
    source: &Source,
) -> Result<Components, crate::_project::project_sql_plan::Raised> {
    Ok(match analysis(source)? {
        Analysis::AggregateWindowComputation(value) => Components {
            partitions: value.partition_bindings.clone(),
            orders: value.order_bindings.clone(),
            ..Components::default()
        },
        Analysis::AggregateWindowAnalysis(value) => Components {
            partitions: value.partition_binding_fact.bindings.clone(),
            orders: value
                .order_binding_fact
                .as_ref()
                .map(|fact| fact.bindings.clone())
                .unwrap_or_default(),
            ..Components::default()
        },
        Analysis::WindowExpressionAnalysis(value) => {
            let navigation = value
                .navigation_fact
                .clone()
                .map(Navigation::NavigationWindowSemanticFact);
            let frame_value = value
                .frame_value_fact
                .clone()
                .map(FrameValue::FrameValueWindowSemanticFact);
            let modifiers = match (&value.navigation_fact, &value.frame_value_fact) {
                (Some(navigation), _) => Some(navigation.modifiers.clone()),
                (None, Some(frame_value)) => Some(frame_value.modifiers.clone()),
                (None, None) => None,
            };
            Components {
                partitions: value.partition_binding_fact.bindings.clone(),
                orders: value.order_binding_fact.bindings.clone(),
                ranking: value.ranking_fact.as_ref().map(|fact| fact.advance_policy),
                distribution: value
                    .distribution_fact
                    .as_ref()
                    .map(|fact| fact.distribution_policy),
                bucket_count: value
                    .distribution_fact
                    .as_ref()
                    .and_then(|fact| fact.bucket_count.clone()),
                navigation,
                frame_value,
                modifiers,
            }
        }
        Analysis::WindowComputationAnalysis(value) => Components {
            partitions: value.partition_bindings.clone(),
            orders: value.order_bindings.clone(),
            ranking: value.ranking_advance_policy,
            distribution: value.distribution_policy,
            bucket_count: value.bucket_count.clone(),
            navigation: value
                .navigation
                .clone()
                .map(Navigation::NavigationWindowComputation),
            frame_value: value
                .frame_value
                .clone()
                .map(FrameValue::FrameValueWindowComputation),
            modifiers: Some(value.modifiers.clone()),
        },
    })
}

/// The eight components `components` returns, by name.
#[derive(Default)]
pub struct Components {
    pub partitions: Vec<
        std::sync::Arc<pietto_semantic::semantic::window_semantics::WindowPartitionFieldBinding>,
    >,
    pub orders:
        Vec<std::sync::Arc<pietto_semantic::semantic::window_semantics::WindowOrderFieldBinding>>,
    pub ranking: Option<pietto_semantic::semantic::window_semantics::RankingAdvancePolicy>,
    pub distribution: Option<pietto_semantic::semantic::window_semantics::DistributionWindowPolicy>,
    pub bucket_count: Option<pyvalue::PyInt>,
    pub navigation: Option<Navigation>,
    pub frame_value: Option<FrameValue>,
    pub modifiers: Option<
        std::sync::Arc<
            pietto_semantic::semantic::window_semantics::ResolvedWindowFunctionModifiers,
        >,
    >,
}

impl Navigation {
    /// `navigation.value_type`.
    pub fn value_type(&self) -> &std::sync::Arc<pietto_semantic::semantic::model::ValueType> {
        match self {
            Self::NavigationWindowSemanticFact(v) => &v.value_type,
            Self::NavigationWindowComputation(v) => &v.value_type,
        }
    }
    /// `navigation.default_fact`.
    pub fn default_fact(
        &self,
    ) -> &std::sync::Arc<pietto_semantic::semantic::window_semantics::NavigationDefaultFact> {
        match self {
            Self::NavigationWindowSemanticFact(v) => &v.default_fact,
            Self::NavigationWindowComputation(v) => &v.default_fact,
        }
    }
}

impl FrameValue {
    /// `frame_value.value_type`.
    pub fn value_type(&self) -> &std::sync::Arc<pietto_semantic::semantic::model::ValueType> {
        match self {
            Self::FrameValueWindowSemanticFact(v) => &v.value_type,
            Self::FrameValueWindowComputation(v) => &v.value_type,
        }
    }
}

/// py: `_project/project_sql_plan_windows.py:466`
pub fn use_type(
    source: &Source,
    r#use: &InputUse,
) -> Result<
    Option<std::sync::Arc<pietto_semantic::semantic::model::ValueType>>,
    crate::_project::project_sql_plan::Raised,
> {
    use pietto_project_core::_project::window_semantics::WindowDependencyRole as D;
    let parts = components(source)?;
    let (role, ordinal) = match r#use {
        InputUse::WindowDependencyOccurrence(u) => (u.role, u.role_ordinal),
        InputUse::ProjectWindowDependencyOccurrence(u) => (u.role, u.role_ordinal),
        InputUse::ProjectNoJoinHiddenWindowInputUse(u) => (u.role, u.role_ordinal),
    };
    let index = |len: usize| {
        usize::try_from(ordinal)
            .ok()
            .filter(|i| *i < len)
            .ok_or_else(|| {
                crate::_project::project_sql_plan::Raised::new(
                    "IndexError",
                    "tuple index out of range",
                )
            })
    };
    Ok(match role {
        D::RelationInput => None,
        D::WindowPartition => Some(
            parts.partitions[index(parts.partitions.len())?]
                .value_type
                .clone(),
        ),
        D::WindowOrder => Some(parts.orders[index(parts.orders.len())?].value_type.clone()),
        D::WindowDefault => match &parts.navigation {
            Some(navigation) => navigation.default_fact().value_type.clone(),
            None => {
                return Err(crate::_project::project_sql_plan::Raised::value_error(
                    "Window default lost its navigation authority",
                ));
            }
        },
        _ => match (&parts.navigation, &parts.frame_value) {
            (Some(navigation), _) => Some(navigation.value_type().clone()),
            (None, Some(frame_value)) => Some(frame_value.value_type().clone()),
            (None, None) => Some(aggregate_argument_type(source, ordinal)?),
        },
    })
}

/// py: `_project/project_sql_plan_windows.py:485`
pub fn aggregate_argument_type(
    source: &Source,
    position: i64,
) -> Result<
    std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    crate::_project::project_sql_plan::Raised,
> {
    let types = match analysis(source)? {
        Analysis::AggregateWindowAnalysis(value) => value.argument_types.clone(),
        Analysis::AggregateWindowComputation(value) => value.argument_types.clone(),
        _ => {
            return Err(crate::_project::project_sql_plan::Raised::value_error(
                "Window argument lost its specialized type",
            ));
        }
    };
    usize::try_from(position)
        .ok()
        .and_then(|i| types.get(i).cloned())
        .ok_or_else(|| {
            crate::_project::project_sql_plan::Raised::new("IndexError", "tuple index out of range")
        })
}

/// `context.analysis is original_analysis`.
fn same_analysis(
    left: &pietto_project_core::_project::window_semantics::WindowAnalysis,
    right: &Analysis,
) -> bool {
    use pietto_project_core::_project::window_semantics::WindowAnalysis as W;
    use std::sync::Arc;
    match (left, right) {
        (W::WindowExpressionAnalysis(a), Analysis::WindowExpressionAnalysis(b)) => {
            Arc::ptr_eq(a, b)
        }
        (W::AggregateWindowAnalysis(a), Analysis::AggregateWindowAnalysis(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

/// Python's AttributeError for a set or VALUES entry, which has no single-relation fragment.
// shortcut: the message is fixed text (Python names the class); nothing reads it.
fn no_fragment() -> crate::_project::project_sql_plan::Raised {
    crate::_project::project_sql_plan::Raised::new("AttributeError", "fragment")
}

/// `left is right` for optional shared values (`None is None` holds).
fn same_option<T>(left: Option<&std::sync::Arc<T>>, right: Option<&std::sync::Arc<T>>) -> bool {
    match (left, right) {
        (Some(a), Some(b)) => std::sync::Arc::ptr_eq(a, b),
        (None, None) => true,
        _ => false,
    }
}

/// py: `_project/project_sql_plan_windows.py:494`
/// Validate the new transport prerequisite; old IR validity does not imply it.
pub fn ready(
    ast: &pietto_ast::ast_nodes::Ast,
    source: &Source,
    entry: &pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry,
    aggregate: Option<
        &crate::_project::project_sql_plan_aggregation::ProjectSQLAggregationAuthority,
    >,
) -> Result<bool, crate::_project::project_sql_plan::Raised> {
    use pietto_project_core::_project::model::ProjectRowResultRole as R;
    use pietto_project_core::_project::project_final_outputs::ProjectFinalOutputRoot as Root;
    use pietto_project_core::_project::window_semantics::WindowDependencyRole as D;
    use pietto_project_core::py::ProjectJoinedWindowInputNamespaceOrProjectJoinedWindowInputBindingEtcfe7e2a as J;
    use pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry as E;
    use pietto_semantic::semantic::window_input_analysis::WindowInputOriginKind as O;
    use std::sync::Arc;
    let context = input_context(ast, source)?;
    let original_analysis = analysis(source)?;
    result_type(source)?;
    ir_evidence(source, entry)?;
    let expected = pietto_project_core::_project::window_semantics::window_dependency_sources(
        ast,
        effective(source)?,
    );
    let uses = input_uses(ast, source)?;
    if uses.len() != expected.len() {
        return Ok(false);
    }
    if let Source::ProjectNoJoinHiddenWindowComputation(_) = source {
        let (
            E::ProjectIRCompletedQueryBlockOutput(entry),
            InputContext::ProjectNoJoinWindowInput(context),
        ) = (entry, &context)
        else {
            return Ok(false);
        };
        let Root::ProjectConcreteNoJoinReplay(root) = &entry.semantic_entry.root else {
            return Ok(false);
        };
        if !Arc::ptr_eq(&context.owner, &entry.semantic_entry.owner)
            || !Arc::ptr_eq(&context.scope, &root.window_scope)
            || !Arc::ptr_eq(&context.input_schema, &root.input_schema)
            || !Arc::ptr_eq(&context.let_scope, &root.let_scope)
            || !same_option(Some(&context.base_schema), root.base_state.schema.as_ref())
        {
            return Ok(false);
        }
    }
    if let Source::ProjectModuleWindowOutputFact(_) = source {
        let InputContext::WindowComputationInput(context) = &context else {
            return Ok(false);
        };
        let schema = match entry {
            E::ProjectIRCompletedQueryBlockOutput(entry) => match &entry.semantic_entry.root {
                Root::ProjectConcreteNoJoinReplay(root) => Some(root.input_schema.clone()),
                Root::ProjectConcreteJoinedQualify(_) => return Ok(false),
            },
            E::ProjectIRReusedEffectiveOutput(entry) => {
                match &entry.semantic_entry.fragment.semantic_facts().input_state {
                    None => return Ok(false),
                    Some(state) => state.schema.clone(),
                }
            }
            E::ProjectIRReboundExistingOutput(entry) => {
                match &entry.semantic_entry.fragment.semantic_facts().input_state {
                    None => return Ok(false),
                    Some(state) => state.schema.clone(),
                }
            }
            E::ProjectIRCompletedSetOperationOutput(_) | E::ProjectIRCompletedValuesOutput(_) => {
                return Err(no_fragment());
            }
        };
        if !same_option(context.project_schema.as_ref(), schema.as_ref()) {
            return Ok(false);
        }
    }
    let mut ordinals: std::collections::HashMap<D, i64> = std::collections::HashMap::new();
    for (position, (r#use, (role, expression))) in uses.iter().zip(&expected).enumerate() {
        let counter = ordinals.entry(*role).or_insert(0);
        let ordinal = *counter;
        *counter += 1;
        let (use_role, use_expression, global_ordinal, role_ordinal) = match r#use {
            InputUse::WindowDependencyOccurrence(u) => {
                (u.role, u.expression, u.global_ordinal, u.role_ordinal)
            }
            InputUse::ProjectWindowDependencyOccurrence(u) => {
                (u.role, Some(u.expression), u.global_ordinal, u.role_ordinal)
            }
            InputUse::ProjectNoJoinHiddenWindowInputUse(u) => {
                (u.role, Some(u.expression), u.global_ordinal, u.role_ordinal)
            }
        };
        if use_role != *role
            || use_expression != Some(*expression)
            || usize::try_from(global_ordinal).ok() != Some(position)
            || role_ordinal != ordinal
        {
            return Ok(false);
        }
        // (binding.value_type, binding is one of the members) for a present binding.
        let binding: Option<(Arc<pietto_semantic::semantic::model::ValueType>, bool)> = match r#use
        {
            InputUse::WindowDependencyOccurrence(u) => {
                let InputContext::WindowComputationInput(context) = &context else {
                    return Ok(false);
                };
                if !u
                    .computation
                    .as_ref()
                    .is_some_and(|c| Arc::ptr_eq(c, context))
                    || !same_analysis(&context.analysis, &original_analysis)
                {
                    return Ok(false);
                }
                let expected_role = u.binding.as_ref().and_then(|b| match b.origin {
                    O::GroupKey => Some(R::GroupKey),
                    O::AggregateResult => Some(R::AggregateResult),
                    _ => None,
                });
                if u.target_result_role != expected_role {
                    return Ok(false);
                }
                u.binding.as_ref().map(|b| {
                    (
                        b.value_type.clone(),
                        context.scope.bindings.iter().any(|m| Arc::ptr_eq(m, b)),
                    )
                })
            }
            InputUse::ProjectNoJoinHiddenWindowInputUse(u) => {
                let (
                    InputContext::ProjectNoJoinWindowInput(context),
                    Source::ProjectNoJoinHiddenWindowComputation(hidden),
                ) = (&context, source)
                else {
                    return Ok(false);
                };
                if !Arc::ptr_eq(&u.context, context) || u.hidden != hidden.expression {
                    return Ok(false);
                }
                u.binding.as_ref().map(|b| {
                    (
                        b.value_type.clone(),
                        context.scope.bindings.iter().any(|m| Arc::ptr_eq(m, b)),
                    )
                })
            }
            InputUse::ProjectWindowDependencyOccurrence(u) => {
                let (
                    Source::ProjectConcreteWindowComputation(computation),
                    InputContext::ProjectJoinedWindowInputNamespace(context),
                ) = (source, &context)
                else {
                    return Ok(false);
                };
                if !Arc::ptr_eq(&u.site, &computation.site) {
                    return Ok(false);
                }
                match &u.target {
                    J::ProjectJoinedWindowInputBinding(b) => Some((
                        b.value_type.clone(),
                        context.bindings.iter().any(|m| Arc::ptr_eq(m, b)),
                    )),
                    J::ProjectJoinedWindowInputNamespace(_) => None,
                }
            }
        };
        if *role == D::RelationInput {
            if binding.is_some() {
                return Ok(false);
            }
            continue;
        }
        let Some((value_type, member)) = binding else {
            return Ok(false);
        };
        if !member
            || use_type(source, r#use)?.as_deref() != Some(&*value_type)
            || input_target(ast, source, r#use, aggregate)?.is_none()
        {
            return Ok(false);
        }
    }
    Ok(true)
}

/// `policy.evidence is source`.
fn selected_is_source(
    evidence: &pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockWindowSelectedEvidence,
    source: &Source,
) -> bool {
    use pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockWindowSelectedEvidence as V;
    use std::sync::Arc;
    match (evidence, source) {
        (V::ProjectConcreteWindowComputation(a), Source::ProjectConcreteWindowComputation(b)) => {
            Arc::ptr_eq(a, b)
        }
        (V::ProjectModuleWindowOutputFact(a), Source::ProjectModuleWindowOutputFact(b)) => {
            Arc::ptr_eq(a, b)
        }
        _ => false,
    }
}

/// `source is hidden`.
fn hidden_is_source(
    hidden: &pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockWindowHiddenEvidence,
    source: &Source,
) -> bool {
    use pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockWindowHiddenEvidence as V;
    use std::sync::Arc;
    match (hidden, source) {
        (V::ProjectConcreteWindowComputation(a), Source::ProjectConcreteWindowComputation(b)) => {
            Arc::ptr_eq(a, b)
        }
        (
            V::ProjectNoJoinHiddenWindowComputation(a),
            Source::ProjectNoJoinHiddenWindowComputation(b),
        ) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

/// `ProjectSQLWindowPolicy.ir_operator`.
pub type IrOperator =
    crate::py::ProjectIRLogicalOperatorOccurrenceOrProjectIRQueryBlockOperatorOccurrenceEtcacc49c;
/// `ProjectSQLWindowPolicy.ir_policy`.
pub type IrPolicy =
    crate::py::ProjectIRProvidedEvaluationPolicyOrProjectIRQueryBlockWindowPolicyEtcfa6346;
/// `ProjectSQLWindowPolicy.ir_effect`.
pub type IrEffect = crate::py::ProjectIREffectEvidenceOrProjectIRQueryBlockEffectEvidence;

/// py: `_project/project_sql_plan_windows.py:599`
/// Read the original operator, stage-result policy and unknown effects.
pub fn ir_evidence(
    source: &Source,
    entry: &pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry,
) -> Result<(IrOperator, Option<IrPolicy>, IrEffect), crate::_project::project_sql_plan::Raised> {
    use crate::_project::project_sql_plan::Raised;
    use pietto_project_core::_project::project_ir_operators::ProjectIRLogicalOperatorKind as K;
    use pietto_project_core::_project::project_ir_properties::{
        ProjectIRCurrentOutput as Current, ProjectIRProvidedProperty as Provided,
    };
    use pietto_project_core::py::ProjectIRScalarFieldOutputOrProjectIRStageScalarFieldOutput as Scalar;
    use pietto_qbir::_project::project_query_block_ir::{
        ProjectIRConcreteQueryBlockEntry as E, ProjectIRQueryBlockEffectOutput as Out,
        ProjectIRQueryBlockOperatorEvidence as Ev, ProjectIRQueryBlockOperatorKind as QK,
    };
    use std::sync::Arc;
    let lost =
        || Raised::value_error("Window computation lost its original IR operator or result policy");
    let no_policy =
        || Raised::value_error("Only an original hidden computation has no IR scalar policy");
    let no_effect =
        || Raised::value_error("Window computation requires its exact original effect evidence");
    let fragment = match entry {
        E::ProjectIRCompletedQueryBlockOutput(entry) => {
            let policies: Vec<_> = entry
                .window_policies
                .iter()
                .filter(|policy| selected_is_source(&policy.evidence, source))
                .collect();
            let operators: Vec<_> = entry
                .operators
                .iter()
                .filter(|o| {
                    matches!(
                        o.kind,
                        QK::ProjectIRLogicalOperatorKind(K::WindowEvaluation)
                    )
                })
                .collect();
            let ([operator], [] | [_]) = (&operators[..], &policies[..]) else {
                return Err(lost());
            };
            let policy = policies.first();
            let matched: Vec<_> = match policy {
                None => {
                    if !matches!(&operator.evidence, Ev::ProjectIRQueryBlockWindowEvidence(e)
                        if e.hidden.iter().any(|hidden| hidden_is_source(hidden, source)))
                    {
                        return Err(no_policy());
                    }
                    entry
                        .effects
                        .iter()
                        .filter(|effect| {
                            matches!(&effect.output, Out::ProjectIRQueryBlockRowOutput(o)
                                if Arc::ptr_eq(&o.occurrence.producer, &operator.node))
                        })
                        .collect()
                }
                Some(policy) => entry
                    .effects
                    .iter()
                    .filter(|effect| {
                        matches!(&effect.output, Out::ProjectIRQueryBlockScalarOutput(o)
                            if Arc::ptr_eq(o, &policy.output))
                    })
                    .collect(),
            };
            let [effect] = matched[..] else {
                return Err(no_effect());
            };
            return Ok((
                IrOperator::ProjectIRQueryBlockOperatorOccurrence((*operator).clone()),
                policy.map(|p| IrPolicy::ProjectIRQueryBlockWindowPolicy((*p).clone())),
                IrEffect::ProjectIRQueryBlockEffectEvidence(effect.clone()),
            ));
        }
        E::ProjectIRReboundExistingOutput(entry) => &entry.rebuilt_fragment,
        E::ProjectIRReusedEffectiveOutput(entry) => &entry.semantic_entry.fragment,
        E::ProjectIRCompletedSetOperationOutput(_) | E::ProjectIRCompletedValuesOutput(_) => {
            return Err(no_fragment());
        }
    };
    let scalar_occurrence = |output: &Scalar| match output {
        Scalar::ProjectIRScalarFieldOutput(o) => o.occurrence.clone(),
        Scalar::ProjectIRStageScalarFieldOutput(o) => o.occurrence.clone(),
    };
    let operators = &fragment.logical_stage.operators;
    let policies: Vec<_> = fragment
        .property_stage
        .provided
        .iter()
        .filter_map(|p| match p {
            Provided::ProjectIRProvidedEvaluationPolicy(p) => Some(p),
            _ => None,
        })
        .filter(|policy| {
            matches!(source, Source::ProjectModuleWindowOutputFact(s) if Arc::ptr_eq(s, &policy.evidence))
                && operators.iter().any(|o| {
                    o.kind == K::WindowEvaluation
                        && Arc::ptr_eq(&scalar_occurrence(&policy.output).producer, &o.node)
                })
        })
        .collect();
    let window_operators: Vec<_> = operators
        .iter()
        .filter(|o| o.kind == K::WindowEvaluation)
        .collect();
    let ([operator], [] | [_]) = (&window_operators[..], &policies[..]) else {
        return Err(lost());
    };
    // A logical operator is never a query-block operator with hidden evidence.
    let Some(policy) = policies.first() else {
        return Err(no_policy());
    };
    let matched: Vec<_> = fragment
        .property_stage
        .effects
        .iter()
        .filter(|effect| match (&effect.output, &policy.output) {
            (Current::ProjectIRScalarFieldOutput(a), Scalar::ProjectIRScalarFieldOutput(b)) => {
                Arc::ptr_eq(a, b)
            }
            (
                Current::ProjectIRStageScalarFieldOutput(a),
                Scalar::ProjectIRStageScalarFieldOutput(b),
            ) => Arc::ptr_eq(a, b),
            _ => false,
        })
        .collect();
    let [effect] = matched[..] else {
        return Err(no_effect());
    };
    Ok((
        IrOperator::ProjectIRLogicalOperatorOccurrence((*operator).clone()),
        Some(IrPolicy::ProjectIRProvidedEvaluationPolicy(
            (*policy).clone(),
        )),
        IrEffect::ProjectIREffectEvidence(effect.clone()),
    ))
}

/// py: `_project/project_sql_plan_windows.py:659`
pub fn qualifier_references(
    ast: &pietto_ast::ast_nodes::Ast,
    value: &Qualify,
) -> Result<Vec<Reference>, crate::_project::project_sql_plan::Raised> {
    use pietto_project_core::_project::project_joined_qualify::_QualifyOperand as O;
    let (references, hidden, clause): (Vec<Reference>, Vec<Source>, _) = match value {
        Qualify::ProjectNoJoinQualify(v) => (
            v.references
                .iter()
                .cloned()
                .map(Reference::ProjectNoJoinQualifyReferenceResolution)
                .collect(),
            v.hidden_attempts
                .iter()
                .cloned()
                .map(Source::ProjectNoJoinHiddenWindowComputation)
                .collect(),
            v.clause,
        ),
        Qualify::ProjectConcreteJoinedQualify(v) => (
            v.references
                .iter()
                .cloned()
                .map(Reference::ProjectQualifyReferenceResolution)
                .collect(),
            v.hidden_computations
                .iter()
                .cloned()
                .map(Source::ProjectConcreteWindowComputation)
                .collect(),
            v.qualify_clause,
        ),
    };
    let mut indexed = std::collections::HashMap::new();
    for reference in references {
        indexed.insert(reference_expression(&reference).raw(), reference);
    }
    for item in hidden {
        let key = authored(&item)?.raw();
        indexed.insert(
            key,
            match item {
                Source::ProjectNoJoinHiddenWindowComputation(c) => {
                    Reference::ProjectNoJoinHiddenWindowComputation(c)
                }
                Source::ProjectConcreteWindowComputation(c) => {
                    Reference::ProjectConcreteWindowComputation(c)
                }
                Source::ProjectModuleWindowOutputFact(_) => {
                    unreachable!("hidden computations only")
                }
            },
        );
    }
    let Some(clause) = clause else {
        return Ok(Vec::new());
    };
    pietto_project_core::_project::project_joined_qualify::_qualify_operands(
        ast,
        ast.get(clause).expression,
    )
    .into_iter()
    .map(|operand| {
        let raw = match operand {
            O::NameExpr(id) => id.raw(),
            O::DottedNameExpr(id) => id.raw(),
            O::WindowExpr(id) => id.raw(),
        };
        // shortcut: Python's KeyError message is an object id; nothing reads it.
        indexed.get(&raw).cloned().ok_or_else(|| {
            crate::_project::project_sql_plan::Raised::new("KeyError", "qualify operand")
        })
    })
    .collect()
}

/// py: `_project/project_sql_plan_windows.py:684`
pub fn reference_expression(reference: &Reference) -> pietto_ast::ast_nodes::Expr {
    use pietto_ast::ast_nodes::Expr;
    match reference {
        Reference::ProjectConcreteWindowComputation(c) => Expr::WindowExpr(c.site.expression),
        Reference::ProjectNoJoinHiddenWindowComputation(c) => Expr::WindowExpr(c.expression),
        Reference::ProjectNoJoinQualifyReferenceResolution(r) => {
            pietto_project_core::_project::project_scalar_references::_name_expr(&r.expression)
        }
        Reference::ProjectQualifyReferenceResolution(r) => {
            pietto_project_core::_project::project_scalar_references::_name_expr(&r.expression)
        }
    }
}

/// py: `_project/project_sql_plan_windows.py:690`
pub fn qualify_target(
    ast: &pietto_ast::ast_nodes::Ast,
    value: &Qualify,
    reference: &Reference,
    aggregate: Option<
        &crate::_project::project_sql_plan_aggregation::ProjectSQLAggregationAuthority,
    >,
) -> Result<StageKey, crate::_project::project_sql_plan::Raised> {
    use crate::_project::project_sql_plan::Raised;
    use crate::py::WindowComputationInputOrProjectNoJoinWindowInput as C;
    use pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleCandidateBucketStatus as Status;
    use pietto_project_core::_project::project_final_outputs::ProjectNoJoinQualifyCandidate as N;
    use pietto_project_core::_project::project_joined_qualify::ProjectQualifyReferenceCandidate as J;
    use std::sync::Arc;
    let unambiguous = || Raised::value_error("QUALIFY requires its original unambiguous candidate");
    match reference {
        Reference::ProjectNoJoinHiddenWindowComputation(c) => Ok(StageKey::Source(
            Source::ProjectNoJoinHiddenWindowComputation(c.clone()),
        )),
        Reference::ProjectConcreteWindowComputation(c) => Ok(StageKey::Source(
            Source::ProjectConcreteWindowComputation(c.clone()),
        )),
        Reference::ProjectNoJoinQualifyReferenceResolution(r) => {
            let same = |a: &N, b: &N| match (a, b) {
                (N::WindowInputBinding(a), N::WindowInputBinding(b)) => Arc::ptr_eq(a, b),
                (N::ProjectModuleWindowOutputFact(a), N::ProjectModuleWindowOutputFact(b)) => {
                    Arc::ptr_eq(a, b)
                }
                _ => false,
            };
            let target = match (&r.target, &r.candidates[..]) {
                (Some(target), [only]) if r.status == Status::Concrete && same(only, target) => {
                    target
                }
                _ => return Err(unambiguous()),
            };
            match target {
                N::WindowInputBinding(target) => {
                    let no_correspondence = || {
                        Raised::value_error("QUALIFY has no original Project input correspondence")
                    };
                    let Qualify::ProjectNoJoinQualify(value) = value else {
                        return Err(no_correspondence());
                    };
                    let context = match &value.input_context {
                        Some(context) if Arc::ptr_eq(&r.scope, &value.scope) => context,
                        _ => return Err(no_correspondence()),
                    };
                    if !Arc::ptr_eq(&context.scope, &value.scope)
                        || !Arc::ptr_eq(&context.owner, &value.owner)
                        || !project_targets_valid(
                            ast,
                            &C::ProjectNoJoinWindowInput(context.clone()),
                        )
                    {
                        return Err(Raised::value_error(
                            "QUALIFY lost its original Project input context",
                        ));
                    }
                    let matches: Vec<_> = context
                        .scope
                        .bindings
                        .iter()
                        .zip(&context.targets)
                        .filter(|(binding, _)| Arc::ptr_eq(binding, target))
                        .map(|(_, key)| key)
                        .collect();
                    let [key] = matches[..] else {
                        return Err(Raised::value_error(
                            "QUALIFY target must belong to the exact input scope",
                        ));
                    };
                    Ok(group_target(target_key(key), aggregate))
                }
                N::ProjectModuleWindowOutputFact(fact) => Ok(StageKey::Source(selected_source(
                    &Selected::ProjectModuleWindowOutputFact(fact.clone()),
                ))),
                N::SelectItem(_) => Err(unambiguous()),
            }
        }
        Reference::ProjectQualifyReferenceResolution(r) => {
            let same = |a: &J, b: &J| match (a, b) {
                (J::ProjectJoinedWindowInputBinding(a), J::ProjectJoinedWindowInputBinding(b)) => {
                    Arc::ptr_eq(a, b)
                }
                (
                    J::ProjectSelectedWindowResultBinding(a),
                    J::ProjectSelectedWindowResultBinding(b),
                ) => Arc::ptr_eq(a, b),
                (J::ProjectJoinedLetValue(a), J::ProjectJoinedLetValue(b)) => Arc::ptr_eq(a, b),
                _ => false,
            };
            let target = match (&r.target, &r.candidates[..]) {
                (Some(target), [only]) if r.status == Status::Concrete && same(only, target) => {
                    target
                }
                _ => return Err(unambiguous()),
            };
            match target {
                J::ProjectJoinedWindowInputBinding(binding) => joined_target(binding),
                J::ProjectSelectedWindowResultBinding(binding) => {
                    Ok(StageKey::Source(selected_source(
                        &Selected::ProjectSelectedWindowResultBinding(binding.clone()),
                    )))
                }
                J::SelectItem(_) => Err(unambiguous()),
                J::ProjectJoinedLetValue(value) => Ok(StageKey::ProjectJoinedLetOccurrence(
                    value.occurrence.clone(),
                )),
            }
        }
    }
}

/// py: `_project/project_sql_plan_windows.py:734`
pub fn qualify_types(
    value: &crate::_project::project_sql_plan_windows::Qualify,
) -> Result<
    indexmap::IndexMap<
        pietto_ast::ast_nodes::Expr,
        std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    >,
    crate::_project::project_sql_plan::Raised,
> {
    match value {
        Qualify::ProjectNoJoinQualify(value) => match &value.predicate {
            Some(predicate) => Ok(predicate.value_types.clone()),
            None => Err(crate::_project::project_sql_plan::Raised::value_error(
                "Authored QUALIFY requires its predicate evidence",
            )),
        },
        Qualify::ProjectConcreteJoinedQualify(value) => Ok(value.value_types.clone()),
    }
}

/// py: `_project/project_sql_plan_windows.py:742`
pub fn qualify_effects(
    value: &crate::_project::project_sql_plan_windows::Qualify,
) -> Result<
    Vec<std::sync::Arc<pietto_project_core::_project::project_joined_row_filter::ProjectJoinedRowRetentionEffect>>,
    crate::_project::project_sql_plan::Raised,
>{
    match value {
        Qualify::ProjectNoJoinQualify(value) => match &value.predicate {
            Some(predicate) => Ok(predicate.retention_effects.clone()),
            None => Err(crate::_project::project_sql_plan::Raised::value_error(
                "Authored QUALIFY requires its predicate evidence",
            )),
        },
        Qualify::ProjectConcreteJoinedQualify(value) => Ok(value.retention_effects.clone()),
    }
}

/// py: `_project/project_sql_plan_windows.py:751`
pub struct ProjectSQLWindow {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub block: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub definition: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub position: i64,
    pub source: crate::_project::project_sql_plan_windows::Source,
    pub selected: Option<crate::_project::project_sql_plan_windows::Selected>,
    pub authored: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::WindowExpr>,
    pub effective: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::WindowExpr>,
    pub function: std::sync::Arc<pietto_ast::window_identity::WindowFunctionIdentity>,
    pub context: crate::_project::project_sql_plan_windows::InputContext,
    pub inputs: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
    pub uses: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
    pub arguments: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
    pub result: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub value_type: std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    pub policy: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
}
impl PartialEq for ProjectSQLWindow {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLWindow {}
impl std::hash::Hash for ProjectSQLWindow {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_windows.py:771`
pub struct ProjectSQLWindowUse {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub window: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub source: crate::_project::project_sql_plan_windows::InputUse,
    pub role: pietto_project_core::_project::window_semantics::WindowDependencyRole,
    pub position: i64,
    pub role_position: i64,
    pub expression: pietto_ast::ast_nodes::Expr,
    pub input: Option<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
    pub binding: Option<crate::py::WindowInputBindingOrProjectJoinedWindowInputBinding>,
    pub value_type: Option<std::sync::Arc<pietto_semantic::semantic::model::ValueType>>,
}
impl PartialEq for ProjectSQLWindowUse {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLWindowUse {}
impl std::hash::Hash for ProjectSQLWindowUse {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_windows.py:784`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectSQLWindowArgumentRole {
    /// `VALUE`
    Value,
    /// `DEFAULT`
    Default,
    /// `OFFSET`
    Offset,
    /// `BUCKET`
    Bucket,
    /// `POSITION`
    Position,
}
impl ProjectSQLWindowArgumentRole {
    pub const ALL: &'static [Self] = &[
        Self::Value,
        Self::Default,
        Self::Offset,
        Self::Bucket,
        Self::Position,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::Value => "value",
            Self::Default => "default",
            Self::Offset => "offset",
            Self::Bucket => "bucket",
            Self::Position => "position",
        }
    }
}
impl PartialOrd for ProjectSQLWindowArgumentRole {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectSQLWindowArgumentRole {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_sql_plan_windows.py:792`
pub fn argument_role(
    ast: &pietto_ast::ast_nodes::Ast,
    source: &Source,
    position: i64,
) -> Result<ProjectSQLWindowArgumentRole, crate::_project::project_sql_plan::Raised> {
    use ProjectSQLWindowArgumentRole as A;
    let kind = &ast.get(effective(source)?).identity.name;
    Ok(if kind == "ntile" {
        A::Bucket
    } else if position == 0 {
        A::Value
    } else if position == 2 {
        A::Default
    } else if kind == "nth_value" {
        A::Position
    } else {
        A::Offset
    })
}

/// py: `_project/project_sql_plan_windows.py:808`
pub fn argument_type(
    source: &Source,
    position: i64,
) -> Result<
    Option<std::sync::Arc<pietto_semantic::semantic::model::ValueType>>,
    crate::_project::project_sql_plan::Raised,
> {
    let parts = components(source)?;
    if position == 0 {
        if let Some(navigation) = &parts.navigation {
            return Ok(Some(navigation.value_type().clone()));
        }
        if let Some(frame_value) = &parts.frame_value {
            return Ok(Some(frame_value.value_type().clone()));
        }
    }
    if matches!(
        analysis(source)?,
        Analysis::AggregateWindowAnalysis(_) | Analysis::AggregateWindowComputation(_)
    ) {
        return aggregate_argument_type(source, position).map(Some);
    }
    Ok(match (&parts.navigation, position) {
        (Some(navigation), 2) => navigation.default_fact().value_type.clone(),
        _ => None,
    })
}

/// py: `_project/project_sql_plan_windows.py:827`
pub struct ProjectSQLWindowArgument {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub window: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub position: i64,
    pub role: crate::_project::project_sql_plan_windows::ProjectSQLWindowArgumentRole,
    pub expression: pietto_ast::ast_nodes::Expr,
    pub value_type: Option<std::sync::Arc<pietto_semantic::semantic::model::ValueType>>,
    pub r#use: Option<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
    pub parameter: Option<
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLQueryParameter>,
    >,
}
impl PartialEq for ProjectSQLWindowArgument {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLWindowArgument {}
impl std::hash::Hash for ProjectSQLWindowArgument {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// The offsets of a frame's finite bounds, the start's first.
pub fn frame_offsets(
    ast: &pietto_ast::ast_nodes::Ast,
    specification: &pietto_semantic::semantic::window_semantics::ValidatedWindowSpecification,
) -> Vec<pietto_ast::ast_nodes::Expr> {
    use pietto_semantic::py::ValidatedFrameOrValidatedFrameNotApplicable as V;
    let resolved = match &specification.frame {
        V::ValidatedFrame(frame) => &frame.resolved,
        V::ValidatedFrameNotApplicable(frame) => &frame.resolved,
    };
    [resolved.start, resolved.end]
        .into_iter()
        .flatten()
        .filter_map(|bound| ast.get(bound).offset)
        .collect()
}

/// py: `_project/project_sql_plan_windows.py:840`
pub struct ProjectSQLWindowPolicy {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub window: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub specification: std::sync::Arc<pietto_semantic::semantic::window_semantics::ValidatedWindowSpecification>,
    pub partitions: Vec<std::sync::Arc<pietto_semantic::semantic::window_semantics::WindowPartitionFieldBinding>>,
    pub orders: Vec<std::sync::Arc<pietto_semantic::semantic::window_semantics::WindowOrderFieldBinding>>,
    pub modifiers: Option<std::sync::Arc<pietto_semantic::semantic::window_semantics::ResolvedWindowFunctionModifiers>>,
    pub named_use: Option<std::sync::Arc<pietto_semantic::semantic::window_semantics::ResolvedNamedWindowUse>>,
    pub namespace: Option<std::sync::Arc<pietto_semantic::semantic::window_semantics::ResolvedNamedWindowNamespace>>,
    pub ranking: Option<pietto_semantic::semantic::window_semantics::RankingAdvancePolicy>,
    pub distribution: Option<pietto_semantic::semantic::window_semantics::DistributionWindowPolicy>,
    pub bucket_count: Option<pyvalue::PyInt>,
    pub navigation: Option<crate::_project::project_sql_plan_windows::Navigation>,
    pub frame_value: Option<crate::_project::project_sql_plan_windows::FrameValue>,
    pub ir_operator: crate::py::ProjectIRLogicalOperatorOccurrenceOrProjectIRQueryBlockOperatorOccurrenceEtcacc49c,
    pub ir_policy: Option<crate::py::ProjectIRProvidedEvaluationPolicyOrProjectIRQueryBlockWindowPolicyEtcfa6346>,
    pub ir_effect: crate::py::ProjectIREffectEvidenceOrProjectIRQueryBlockEffectEvidence,
    /// The frame offsets that header parameters give, the start's first.
    pub frame_parameters:
        Vec<std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLCountRead>>,
}
impl PartialEq for ProjectSQLWindowPolicy {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLWindowPolicy {}
impl std::hash::Hash for ProjectSQLWindowPolicy {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_windows.py:865`
pub struct ProjectSQLQualifySite {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub owner:
        std::sync::Arc<pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence>,
    pub block: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub role: crate::_project::project_sql_plan_expressions::ProjectSQLExpressionRole,
    pub ordinal: i64,
    pub occurrence: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::QualifyClause>,
    pub evidence: crate::_project::project_sql_plan_windows::Qualify,
    pub aggregate: Option<
        std::sync::Arc<
            crate::_project::project_sql_plan_aggregation::ProjectSQLAggregationAuthority,
        >,
    >,
    pub references: Vec<crate::_project::project_sql_plan_windows::Reference>,
}
impl PartialEq for ProjectSQLQualifySite {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLQualifySite {}
impl std::hash::Hash for ProjectSQLQualifySite {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_windows.py:878`
pub struct ProjectSQLWindowReference {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub site: std::sync::Arc<crate::_project::project_sql_plan_windows::ProjectSQLQualifySite>,
    pub expression: pietto_ast::ast_nodes::Expr,
    pub value_type: std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    pub reference: crate::_project::project_sql_plan_windows::Reference,
    pub port: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub symbol: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLSymbol>,
}
impl PartialEq for ProjectSQLWindowReference {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLWindowReference {}
impl std::hash::Hash for ProjectSQLWindowReference {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_windows.py:889`
pub struct ProjectSQLWindowProjection {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub window: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub block: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub semantic: std::sync::Arc<
        pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleSelectFact,
    >,
    pub source: crate::_project::project_sql_plan_windows::Selected,
    pub input: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub export: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
}
impl PartialEq for ProjectSQLWindowProjection {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLWindowProjection {}
impl std::hash::Hash for ProjectSQLWindowProjection {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_windows.py:899`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectSQLWindowDemandKind {
    /// `INPUT_BAG_AND_RESULT`
    InputBagAndResult,
    /// `INPUT_USE`
    InputUse,
    /// `ARGUMENT`
    Argument,
    /// `POLICY`
    Policy,
    /// `PROJECTION`
    Projection,
}
impl ProjectSQLWindowDemandKind {
    pub const ALL: &'static [Self] = &[
        Self::InputBagAndResult,
        Self::InputUse,
        Self::Argument,
        Self::Policy,
        Self::Projection,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::InputBagAndResult => "input_bag_and_result",
            Self::InputUse => "input_use",
            Self::Argument => "argument",
            Self::Policy => "frame_modifiers_named_components",
            Self::Projection => "result_projection",
        }
    }
}
impl PartialOrd for ProjectSQLWindowDemandKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectSQLWindowDemandKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_sql_plan_windows.py:907`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum Witness {
    ProjectSQLWindow(std::sync::Arc<crate::_project::project_sql_plan_windows::ProjectSQLWindow>),
    ProjectSQLWindowUse(
        std::sync::Arc<crate::_project::project_sql_plan_windows::ProjectSQLWindowUse>,
    ),
    ProjectSQLWindowArgument(
        std::sync::Arc<crate::_project::project_sql_plan_windows::ProjectSQLWindowArgument>,
    ),
    ProjectSQLWindowPolicy(
        std::sync::Arc<crate::_project::project_sql_plan_windows::ProjectSQLWindowPolicy>,
    ),
    ProjectSQLWindowProjection(
        std::sync::Arc<crate::_project::project_sql_plan_windows::ProjectSQLWindowProjection>,
    ),
}

/// py: `_project/project_sql_plan_windows.py:917`
pub struct ProjectSQLWindowDemand {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub subject: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub kind: crate::_project::project_sql_plan_windows::ProjectSQLWindowDemandKind,
    pub witness: crate::_project::project_sql_plan_windows::Witness,
    pub origin: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
}
impl PartialEq for ProjectSQLWindowDemand {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLWindowDemand {}
impl std::hash::Hash for ProjectSQLWindowDemand {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// Moved down to `pietto-project-core` (its compiled route passes it between two port calls).
pub use pietto_project_core::ports::WindowStatic;

/// py: `_project/project_sql_plan_windows.py:925`
/// Apply original window signatures/formulas to resolved, static arguments.
pub fn resolved_result_type(
    function: &str,
    value_type: Option<&pietto_semantic::semantic::model::ValueType>,
    arguments: &[(String, WindowStatic)],
) -> Result<
    std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    crate::_project::project_sql_plan::Raised,
> {
    use crate::_project::project_sql_plan::Raised;
    use pietto_ast::ast_nodes::LiteralValue as L;
    use pietto_semantic::semantic::generic_compatibility::{
        LogicalTypeIdentity, SignatureBindingResult, bind_signature,
    };
    use pietto_semantic::semantic::model::{
        EffectiveNullability as N, ResolvedType, TypeKind, ValueType, ValueTypeKind,
    };
    use pietto_semantic::semantic::nullability_formulas::{
        NullabilityEvaluationContext, NullabilityEvaluationResult,
        evaluate_signature_result_nullability,
    };
    use pietto_semantic::semantic::window_analysis as ranking;
    use pietto_semantic::semantic::window_navigation_analysis as navigation;
    use std::sync::Arc;
    let compiled = |category: &str| Raised::new("CompiledError", &format!("COMPILED_{category}"));
    if ["sum", "count", "avg", "min", "max"].contains(&function) {
        // An aggregate over a window types as the same aggregate does.
        let typed = pietto_semantic::semantic::aggregates::semantic_aggregate_result_value_type(
            function, value_type,
        );
        return match typed {
            Some(typed) if arguments.is_empty() => Ok(typed),
            _ => Err(compiled("WINDOW_SIGNATURE")),
        };
    }
    let identity =
        |v: &ValueType| LogicalTypeIdentity::new(&v.resolved_type.name, v.resolved_type.kind);
    let mut logical: Vec<Arc<LogicalTypeIdentity>> = match value_type {
        None => Vec::new(),
        Some(v) => vec![identity(v)?],
    };
    let mut nulls: Vec<N> = value_type.map(|v| v.nullability).into_iter().collect();
    // dict(arguments): a later role replaces an earlier one.
    let by_role = |role: &str| {
        arguments
            .iter()
            .rev()
            .find(|(r, _)| r == role)
            .map(|(_, v)| v)
    };
    let (signature, formula) = match function {
        "row_number" | "rank" | "dense_rank" => (
            ranking::_RANKING_SIGNATURE.clone(),
            ranking::_RANKING_RESULT_FORMULA.clone(),
        ),
        "percent_rank" | "cume_dist" | "ntile" => {
            // The one `_DISTRIBUTION_FUNCTIONS` row whose identity has this name.
            let pair = match function {
                "percent_rank" => (
                    ranking::_PERCENT_RANK_SIGNATURE.clone(),
                    ranking::_PERCENT_RANK_RESULT_FORMULA.clone(),
                ),
                "cume_dist" => (
                    ranking::_CUME_DIST_SIGNATURE.clone(),
                    ranking::_CUME_DIST_RESULT_FORMULA.clone(),
                ),
                _ => (
                    ranking::_NTILE_SIGNATURE.clone(),
                    ranking::_NTILE_RESULT_FORMULA.clone(),
                ),
            };
            logical = if function == "ntile" {
                vec![ranking::_DISTRIBUTION_INT_RESULT_IDENTITY.clone()]
            } else {
                Vec::new()
            };
            nulls = if logical.is_empty() {
                Vec::new()
            } else {
                vec![N::NonNull]
            };
            pair
        }
        "lag" | "lead" => {
            let Some(value_type) = value_type else {
                return Err(compiled("WINDOW_VALUE_TYPE"));
            };
            let offset = by_role("offset");
            let zero = matches!(offset, Some(WindowStatic::Literal(L::Int(i))) if *i == pyvalue::PyInt::from(0i64));
            let formula = if zero {
                navigation::_ZERO_RESULT_FORMULA.clone()
            } else {
                navigation::_BOUNDARY_RESULT_FORMULA.clone()
            };
            if offset.is_some() {
                logical.push(navigation::_INT_IDENTITY.clone());
                nulls.push(N::NonNull);
            }
            if let Some(default) = by_role("default") {
                logical.push(match default {
                    WindowStatic::Literal(L::None | L::Str(_)) => identity(value_type)?,
                    WindowStatic::Parameter { tag, .. } => {
                        LogicalTypeIdentity::new(tag, TypeKind::Builtin)?
                    }
                    WindowStatic::Literal(_) => LogicalTypeIdentity::new("Int", TypeKind::Builtin)?,
                });
                // A header-parameter default keeps its declared nullability.
                let nullable = matches!(
                    default,
                    WindowStatic::Literal(L::None) | WindowStatic::Parameter { nullable: true, .. }
                );
                nulls.push(if nullable { N::Nullable } else { N::NonNull });
            }
            (navigation::_NAVIGATION_SIGNATURE.clone(), formula)
        }
        "first_value" | "last_value" | "nth_value" => {
            if value_type.is_none() {
                return Err(compiled("WINDOW_VALUE_TYPE"));
            }
            if function == "nth_value" {
                logical.push(navigation::_INT_IDENTITY.clone());
                nulls.push(N::NonNull);
                (
                    navigation::_NTH_VALUE_SIGNATURE.clone(),
                    navigation::_NTH_VALUE_RESULT_FORMULA.clone(),
                )
            } else {
                (
                    navigation::_FRAME_VALUE_SIGNATURE.clone(),
                    navigation::_FRAME_VALUE_RESULT_FORMULA.clone(),
                )
            }
        }
        _ => return Err(compiled("WINDOW_FUNCTION")),
    };
    let arguments: Vec<_> = logical.into_iter().map(Some).collect();
    let SignatureBindingResult::SignatureMatch(matched) = bind_signature(&signature, &arguments)
    else {
        return Err(compiled("WINDOW_SIGNATURE"));
    };
    let context = NullabilityEvaluationContext::new(nulls, matched.omitted_positions.clone())?;
    let NullabilityEvaluationResult::NullabilityEvaluationMatch(nullable) =
        evaluate_signature_result_nullability(&formula, &context)
    else {
        return Err(compiled("WINDOW_NULLABILITY"));
    };
    Ok(Arc::new(ValueType {
        resolved_type: Arc::new(ResolvedType {
            name: matched.result_type.name.clone(),
            kind: matched.result_type.kind,
            definition: None,
        }),
        nullability: nullable.value,
        kind: ValueTypeKind::Known,
        digits: Default::default(),
    }))
}

/// py: `_project/project_sql_plan_windows.py:1042`
#[derive(Debug)]
pub struct CompiledFrameBound {
    pub kind: pietto_ast::ast_nodes::WindowFrameBoundKind,
    pub offset:
        Option<Arc<crate::_project::project_sql_plan_expressions::CompiledExpressionPrimitive>>,
}
impl PartialEq for CompiledFrameBound {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledFrameBound {}
impl std::hash::Hash for CompiledFrameBound {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_windows.py:1048`
#[derive(Debug)]
pub struct CompiledWindowFrame {
    pub unit: pietto_ast::ast_nodes::WindowFrameUnit,
    pub start: Arc<CompiledFrameBound>,
    pub end: Arc<CompiledFrameBound>,
    pub exclusion: Option<pietto_semantic::semantic::window_semantics::WindowFrameExclusion>,
}
impl PartialEq for CompiledWindowFrame {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledWindowFrame {}
impl std::hash::Hash for CompiledWindowFrame {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl CompiledWindowFrame {
    /// py: line 1055
    pub fn resolved(&self) -> &Self {
        self
    }
}

/// py: `_project/project_sql_plan_windows.py:1060`
#[derive(Debug)]
pub struct CompiledWindowSpecification {
    pub r#ref: Arc<CompiledIRReference>,
    pub frame: Option<Arc<CompiledWindowFrame>>,
}
impl PartialEq for CompiledWindowSpecification {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledWindowSpecification {}
impl std::hash::Hash for CompiledWindowSpecification {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_windows.py:1066`
#[derive(Debug)]
pub struct CompiledWindowPolicy {
    pub r#ref: Arc<CompiledIRReference>,
    pub window: Arc<CompiledIRReference>,
    pub specification: Arc<CompiledWindowSpecification>,
}
impl PartialEq for CompiledWindowPolicy {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledWindowPolicy {}
impl std::hash::Hash for CompiledWindowPolicy {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

use pietto_project_base::_project::project_compiled_schema::{Address, Record, SchemaError, Value};
use pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference;
use std::sync::Arc;

use crate::_project::project_sql_plan::CompiledRecords;

/// `value[index]` of a described tuple (IndexError past its end, TypeError for a non-tuple).
/// shortcut: a `str` is not indexed by character; the IR verification admits only tuples here.
fn item(value: &Value, index: usize) -> Result<&Value, SchemaError> {
    value
        .tuple()
        .ok_or(SchemaError::Python("TypeError"))?
        .get(index)
        .ok_or(SchemaError::Python("IndexError"))
}

/// `records[value]` (KeyError unless an address of a record).
fn record_at<'a>(
    records: &'a CompiledRecords,
    value: &Value,
) -> Result<&'a Arc<Record>, SchemaError> {
    value
        .address()
        .and_then(|address| records.get(address))
        .ok_or(SchemaError::Python("KeyError"))
}

/// `refs[value]` (KeyError unless a referenced address).
fn ref_at(
    refs: &indexmap::IndexMap<Arc<Address>, Arc<CompiledIRReference>>,
    address: &Address,
) -> Result<Arc<CompiledIRReference>, SchemaError> {
    refs.get(address)
        .cloned()
        .ok_or(SchemaError::Python("KeyError"))
}

/// `Enum(value)` of a str-valued enum (ValueError for any other value).
fn member<T>(value: &Value, from_value: impl Fn(&str) -> Option<T>) -> Result<T, SchemaError> {
    match value {
        Value::Str(text) => from_value(text),
        _ => None,
    }
    .ok_or(SchemaError::Python("ValueError"))
}

fn exclusion(
    value: &Value,
) -> Result<Option<pietto_semantic::semantic::window_semantics::WindowFrameExclusion>, SchemaError>
{
    use pietto_semantic::semantic::window_semantics::WindowFrameExclusion as X;
    if value.is_none() {
        return Ok(None);
    }
    member(value, |text| {
        X::ALL.iter().copied().find(|x| x.value() == text)
    })
    .map(Some)
}

/// py: `_project/project_sql_plan_windows.py:1072`
pub fn compiled_window_policies(
    records: &CompiledRecords,
    refs: &indexmap::IndexMap<Arc<Address>, Arc<CompiledIRReference>>,
    primitives: &indexmap::IndexMap<
        Arc<Address>,
        Arc<crate::_project::project_sql_plan_expressions::CompiledExpressionPrimitive>,
    >,
) -> Result<Vec<Arc<CompiledWindowPolicy>>, SchemaError> {
    use pietto_ast::ast_nodes::{WindowFrameBoundKind, WindowFrameUnit};
    let bound = |described: &Value| -> Result<Arc<CompiledFrameBound>, SchemaError> {
        let kind = member(item(described, 0)?, WindowFrameBoundKind::from_value)?;
        let offset = item(described, 1)?;
        let offset = if offset.is_none() {
            None
        } else {
            Some(
                offset
                    .address()
                    .and_then(|address| primitives.get(address))
                    .cloned()
                    .ok_or(SchemaError::Python("KeyError"))?,
            )
        };
        Ok(Arc::new(CompiledFrameBound { kind, offset }))
    };
    let mut result = Vec::new();
    for record in records.values() {
        if record.address.kind != "window_value" {
            continue;
        }
        let specification = record_at(records, record.get("specification")?)?;
        let described = specification.get("frame")?;
        let frame = if described.is_none() {
            None
        } else {
            Some(Arc::new(CompiledWindowFrame {
                unit: member(item(described, 0)?, WindowFrameUnit::from_value)?,
                start: bound(item(described, 1)?)?,
                end: bound(item(described, 2)?)?,
                exclusion: exclusion(item(described, 3)?)?,
            }))
        };
        let r#ref = ref_at(refs, &specification.address)?;
        result.push(Arc::new(CompiledWindowPolicy {
            r#ref: r#ref.clone(),
            window: ref_at(refs, &record.address)?,
            specification: Arc::new(CompiledWindowSpecification { r#ref, frame }),
        }));
    }
    Ok(result)
}

/// py: `_project/project_sql_plan_windows.py:1108`
pub fn verify_compiled_window_policies(
    plan: &crate::_project::project_sql_plan::CompiledSQLPlan,
) -> Result<&[Arc<CompiledWindowPolicy>], SchemaError> {
    use pietto_ast::ast_nodes::{WindowFrameBoundKind, WindowFrameUnit};
    use pietto_project_base::moved::_project::project_compiled_verification::need;
    let (records, refs) = (&plan.ir.completed.root.records, &plan.references);
    let expected: Vec<&Arc<Record>> = records
        .values()
        .filter(|r| r.address.kind == "window_value")
        .collect();
    need(
        plan.window_policies.len() == expected.len(),
        "PLAN_WINDOW_POLICIES",
    )?;
    for (policy, record) in plan.window_policies.iter().zip(&expected) {
        let specification = record_at(records, record.get("specification")?)?;
        need(
            Arc::ptr_eq(&policy.window, &ref_at(refs, &record.address)?)
                && Arc::ptr_eq(&policy.r#ref, &ref_at(refs, &specification.address)?)
                && Arc::ptr_eq(&policy.specification.r#ref, &policy.r#ref),
            "PLAN_WINDOW_POLICY",
        )?;
        let (described, frame) = (specification.get("frame")?, &policy.specification.frame);
        if described.is_none() {
            need(frame.is_none(), "PLAN_WINDOW_FRAME")?;
            continue;
        }
        let Some(frame) = frame else {
            return Err(SchemaError::Python("ValueError"));
        };
        need(
            frame.unit == member(item(described, 0)?, WindowFrameUnit::from_value)?
                && frame.exclusion == exclusion(item(described, 3)?)?,
            "PLAN_WINDOW_FRAME",
        )?;
        for (actual, described) in [
            (&frame.start, item(described, 1)?),
            (&frame.end, item(described, 2)?),
        ] {
            let (kind, offset) = (item(described, 0)?, item(described, 1)?);
            let kind = member(kind, WindowFrameBoundKind::from_value)?;
            let offset_holds = if offset.is_none() {
                actual.offset.is_none()
            } else {
                let expression = offset
                    .address()
                    .and_then(|address| plan.expressions.get(address))
                    .ok_or(SchemaError::Python("KeyError"))?
                    .expression();
                actual
                    .offset
                    .as_ref()
                    .is_some_and(|o| Arc::ptr_eq(o, expression))
            };
            need(
                actual.kind == kind && offset_holds,
                "PLAN_WINDOW_FRAME_BOUND",
            )?;
        }
    }
    Ok(&plan.window_policies)
}

#[cfg(test)]
mod compiled_window_tests {
    use super::*;
    use crate::_project::project_sql_emission_parameters::PyValue;
    use crate::_project::project_sql_plan_expressions::CompiledExpressionPrimitive;

    fn at(kind: &str, position: i64) -> Arc<Address> {
        Arc::new(Address {
            kind: kind.to_owned(),
            position,
        })
    }

    #[test]
    fn frames_read_their_records_and_refuse_malformed_ones() {
        let s = |text: &str| Value::Str(text.to_owned());
        let frame = |unit: &str, offset: Value| {
            Value::Tuple(vec![
                s(unit),
                Value::Tuple(vec![s("offset_preceding"), offset]),
                Value::Tuple(vec![s("current_row"), Value::None]),
                s("ties"),
            ])
        };
        let records_with = |frame: Value| -> CompiledRecords {
            let window = vec![
                Value::None,
                Value::Tuple(vec![]),
                Value::Address((*at("window_spec", 0)).clone()),
            ];
            let window = [window, vec![Value::None; 3]].concat();
            let spec = vec![
                Value::Tuple(vec![]),
                Value::Tuple(vec![]),
                frame,
                Value::None,
            ];
            [("window_value", window), ("window_spec", spec)]
                .into_iter()
                .map(|(kind, values)| {
                    let address = at(kind, 0);
                    let record = Record {
                        address: (*address).clone(),
                        values,
                    };
                    (address, Arc::new(record))
                })
                .collect()
        };
        let refs: indexmap::IndexMap<_, _> = [at("window_value", 0), at("window_spec", 0)]
            .into_iter()
            .map(|a| {
                let r = Arc::new(CompiledIRReference {
                    scope: pietto_project_core::py::Object,
                    kind: a.kind.clone(),
                    position: a.position,
                });
                (a, r)
            })
            .collect();
        let literal = Arc::new(CompiledExpressionPrimitive {
            value: PyValue::Int(pyvalue::PyInt::from(2)),
            operator: None,
            negated: false,
        });
        let primitives: indexmap::IndexMap<_, _> =
            [(at("literal", 0), literal.clone())].into_iter().collect();
        let offset = Value::Address((*at("literal", 0)).clone());

        let policies = compiled_window_policies(
            &records_with(frame("rows", offset.clone())),
            &refs,
            &primitives,
        )
        .expect("a policy");
        let [policy] = policies.as_slice() else {
            panic!("one policy")
        };
        assert!(Arc::ptr_eq(&policy.window, &refs[0]) && Arc::ptr_eq(&policy.r#ref, &refs[1]));
        let frame_read = policy.specification.frame.as_ref().expect("a frame");
        assert_eq!(
            frame_read.unit,
            pietto_ast::ast_nodes::WindowFrameUnit::Rows
        );
        assert!(Arc::ptr_eq(
            frame_read.start.offset.as_ref().expect("an offset"),
            &literal
        ));
        assert!(frame_read.end.offset.is_none() && frame_read.exclusion.is_some());

        let error =
            |frame| compiled_window_policies(&records_with(frame), &refs, &primitives).err();
        assert!(matches!(
            error(frame("hours", offset)),
            Some(SchemaError::Python("ValueError"))
        ));
        let missing = Value::Address((*at("literal", 1)).clone());
        assert!(matches!(
            error(frame("rows", missing)),
            Some(SchemaError::Python("KeyError"))
        ));
        assert!(matches!(
            error(s("rows")),
            Some(SchemaError::Python("TypeError"))
        ));
        let none = compiled_window_policies(&records_with(Value::None), &refs, &primitives)
            .expect("no frame");
        assert!(none[0].specification.frame.is_none());
    }
}
