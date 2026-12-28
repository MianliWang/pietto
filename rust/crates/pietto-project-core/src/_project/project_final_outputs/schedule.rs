//! Complete scheduled outputs and check membership of their retained producer prefix.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::*;

fn exactly_one<T>(mut values: impl Iterator<Item = T>) -> Option<T> {
    let first = values.next()?;
    values.next().is_none().then_some(first)
}

fn dependencies_of(entry: &ProjectEffectiveOutputEntry) -> &[Arc<ProjectCompletionDependency>] {
    match entry {
        ProjectEffectiveOutputEntry::ProjectExistingEffectiveOutput(item) => &item.dependencies,
        ProjectEffectiveOutputEntry::ProjectEffectiveOutputTerminal(item) => &item.dependencies,
    }
}

/// py: `_project/project_final_outputs.py:8134`
///
/// Transient work state inside the existing completion schedule. `operative` is keyed by
/// `id(use)`; `providers`/`materialized` by the entry (identity hash).
#[derive(Clone)]
pub struct _CurrentJoinBuild {
    pub completion: Arc<crate::_project::project_completion::ProjectCompletion>,
    pub conditions:
        Arc<crate::_project::project_join_conditions::ProjectJoinConditionSet>,
    pub allocation:
        Arc<crate::_project::project_ir_construction::ProjectIRAllocationState>,
    pub providers: IndexMap<
        ProjectConcreteEffectiveOutputEntry,
        Arc<ProjectEffectiveJoinInputAuthority>,
    >,
    pub materialized: IndexMap<
        ProjectConcreteEffectiveOutputEntry,
        (
            Arc<crate::_project::project_current_join_inputs::ProjectCurrentMaterializedInput>,
            Arc<crate::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties>,
        ),
    >,
    pub operative: IndexMap<
        usize,
        Arc<crate::_project::project_join_conditions::ProjectJoinCondition>,
    >,
    pub scopes: Vec<
        Arc<crate::_project::project_current_join_inputs::ProjectCurrentJoinInputScope>,
    >,
    pub events: Vec<crate::py::ProjectCurrentMaterializedInputOrProjectCurrentJoinRegion>,
    pub regions:
        Vec<Arc<crate::_project::project_current_joins::ProjectCurrentJoinRegion>>,
    pub readiness: Vec<
        crate::py::ProjectConcreteJoinedRowSemanticsOrProjectNonConcreteJoinedRowSemanticsEtc7d2e43,
    >,
    pub tails:
        Vec<Arc<crate::_project::project_joined_qualify::ProjectJoinedQualifySet>>,
}
impl _CurrentJoinBuild {
    /// py: line 8157 (`__post_init__`)
    pub fn new(
        completion: Arc<crate::_project::project_completion::ProjectCompletion>,
        conditions: Arc<crate::_project::project_join_conditions::ProjectJoinConditionSet>,
    ) -> Self {
        let roots = &completion.verification.root.join_regions;
        assert!(
            Arc::ptr_eq(&conditions.uses, &roots.uses),
            "ValueError: Current JOIN work requires exact completion/condition roots."
        );
        let allocation = Arc::clone(&roots.ending_allocation);
        let operative = conditions
            .entries
            .iter()
            .map(|item| (Arc::as_ptr(&item.r#use) as usize, Arc::clone(item)))
            .collect();
        Self {
            completion,
            conditions,
            allocation,
            providers: IndexMap::new(),
            materialized: IndexMap::new(),
            operative,
            scopes: Vec::new(),
            events: Vec::new(),
            regions: Vec::new(),
            readiness: Vec::new(),
            tails: Vec::new(),
        }
    }
    /// py: line 8170
    pub fn provider(
        &mut self,
        entry: &ProjectConcreteEffectiveOutputEntry,
    ) -> Arc<ProjectEffectiveJoinInputAuthority> {
        let completion = &self.completion;
        Arc::clone(self.providers.entry(entry.clone()).or_insert_with(|| {
            ProjectEffectiveJoinInputAuthority::new(Arc::clone(completion), entry.clone())
        }))
    }
    /// Recheck each predicate over precisely its predecessors. The second pass
    /// also sees the materialized input keys when completion supplied any.
    fn rebuild_conditions(
        &mut self,
        ast: &Ast,
        predicates: &[Arc<crate::_project::project_join_conditions::ProjectJoinCondition>],
        scope: &Arc<crate::_project::project_current_join_inputs::ProjectCurrentJoinInputScope>,
        properties: &[Arc<
            crate::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties,
        >],
    ) -> Vec<Arc<crate::_project::project_join_conditions::ProjectJoinCondition>> {
        use crate::_project::project_current_join_inputs::ProjectCurrentPreMatchInputs;
        use crate::_project::project_join_conditions::rebuild_project_join_condition;
        let mut rebuilt = Vec::with_capacity(predicates.len());
        for old in predicates {
            let inputs = Arc::new(ProjectCurrentPreMatchInputs::new(
                ast,
                Arc::clone(scope),
                Arc::clone(&old.r#use),
                rebuilt.clone(),
                properties.to_vec(),
            ));
            let current = rebuild_project_join_condition(ast, old, &inputs);
            self.operative
                .insert(Arc::as_ptr(&old.r#use) as usize, Arc::clone(&current));
            rebuilt.push(current);
        }
        rebuilt
    }

    /// py: line 8224
    pub fn attempt(
        &mut self,
        ast: &mut Ast,
        base_entry: &Arc<crate::_project::project_completion::ProjectEffectiveOutputTerminal>,
        available: &[ProjectEffectiveOutputCompletionEntry],
    ) -> Result<Option<ProjectEffectiveOutputCompletionEntry>, pyvalue::PyError> {
        let _frames = pietto_semantic::semantic::expressions::PythonFrames::enter(1); // py: itself
        use crate::_project::project_current_join_inputs::{
            ProjectCurrentBindingInput, ProjectCurrentInputAuthority, ProjectCurrentInputBlocker,
            ProjectCurrentJoinInputFailure, ProjectCurrentJoinInputScope,
        };
        use crate::_project::project_joined_row_semantics::ProjectJoinedRowSemanticsResult as Semantics;
        use crate::py::ProjectCompletedEffectiveOutputOrProjectEffectiveOutputCompletionTerminalEtc1461a2 as Finished;
        use crate::py::ProjectResolvedModuleRelationReferenceOrProjectRelationBindingOccurrenceEtc16094c as Evidence;
        use ProjectEffectiveOutputCompletionTerminalReason as Reason;
        use pietto_ast::ast_nodes::AuthoredJoinKind as Kind;
        let base =
            ProjectEffectiveOutputEntry::ProjectEffectiveOutputTerminal(Arc::clone(base_entry));
        let terminal = |terminal: Arc<ProjectEffectiveOutputCompletionTerminal>| {
            Some(
                ProjectEffectiveOutputCompletionEntry::ProjectEffectiveOutputCompletionTerminal(
                    terminal,
                ),
            )
        };
        let ledgers = self
            .conditions
            .uses
            .ledgers
            .iter()
            .filter(|ledger| Arc::ptr_eq(&ledger.owner, &base_entry.owner));
        let Some(ledger) = exactly_one(ledgers) else {
            return Ok(None);
        };
        let ledger = Arc::clone(ledger);
        let predicates: Vec<_> = self
            .conditions
            .entries
            .iter()
            .filter(|item| Arc::ptr_eq(&item.ledger, &ledger))
            .cloned()
            .collect();
        let by_owner = |owner: &Arc<ProjectDeclarationOccurrence>| {
            available
                .iter()
                .rev()
                .find(|entry| Arc::ptr_eq(&entry.owner(), owner))
        };
        let changed_input = base_entry.dependencies.iter().any(|dependency| {
            let base = &self.completion.find_owner(&dependency.target)[0];
            !by_owner(&dependency.target).is_some_and(|entry| entry.is_base(base))
        });
        if !changed_input
            && !predicates.iter().any(|item| {
                ast.get(item.r#use.clause).on_clause.is_some()
                    || matches!(
                        item.r#use.kind(ast),
                        Kind::Cross | Kind::Right | Kind::Full | Kind::Semi | Kind::Anti
                    )
            })
        {
            return Ok(None);
        }
        let mut bindings = Vec::new();
        for binding in &ledger.bindings {
            let dependencies = base_entry.dependencies.iter().filter(|item| {
                matches!(&item.evidence, Evidence::ProjectRelationBindingOccurrence(evidence)
                    if Arc::ptr_eq(evidence, binding))
            });
            let input = match exactly_one(dependencies) {
                Some(dependency) => {
                    let source = by_owner(&dependency.target).ok_or_else(|| pyvalue::PyError {
                        kind: pyvalue::PyErrorKind::ValueError,
                        message: "Scheduled current input lost its exact earlier producer.".into(),
                    })?;
                    match source.concrete() {
                        Some(concrete) => ProjectCurrentBindingInput {
                            binding: Arc::clone(binding),
                            dependency: Some(Arc::clone(dependency)),
                            authority: Some(
                                ProjectCurrentInputAuthority::ProjectEffectiveJoinInputAuthority(
                                    self.provider(&concrete),
                                ),
                            ),
                            blocker: None,
                        },
                        None => ProjectCurrentBindingInput {
                            binding: Arc::clone(binding),
                            dependency: Some(Arc::clone(dependency)),
                            authority: None,
                            blocker: Some(ProjectCurrentInputBlocker::Entry(source.clone())),
                        },
                    }
                }
                None => ProjectCurrentBindingInput {
                    binding: Arc::clone(binding),
                    dependency: None,
                    authority: None,
                    blocker: Some(ProjectCurrentInputBlocker::Binding(Arc::clone(binding))),
                },
            };
            input.__post_init__();
            bindings.push(Arc::new(input));
        }
        let scope = ProjectCurrentJoinInputScope {
            completion: Arc::clone(&self.completion),
            uses: Arc::clone(&self.conditions.uses),
            ledger: Arc::clone(&ledger),
            available_entries: available.to_vec(),
            bindings: bindings.clone(),
        };
        scope.__post_init__();
        let scope = Arc::new(scope);
        let mut rebuilt = self.rebuild_conditions(ast, &predicates, &scope, &[]);
        let changed = rebuilt
            .iter()
            .zip(&predicates)
            .any(|(current, old)| !Arc::ptr_eq(current, old));
        let unavailable = bindings.iter().any(|item| {
            item.authority.is_none()
                || item.binding.state
                    == crate::_project::project_relationship_uses::ProjectJoinUseState::Ambiguous
        });
        let supported = !rebuilt.is_empty()
            && rebuilt.iter().all(|item| {
                let mode = item.mode.as_str();
                let classic = matches!(mode, "M1" | "M2" | "M3" | "M4");
                item.ready
                    && match item.r#use.kind(ast) {
                        Kind::Inner | Kind::Left => classic,
                        Kind::Cross => mode == "M5",
                        Kind::Right | Kind::Full | Kind::Semi | Kind::Anti => classic,
                        #[allow(unreachable_patterns)]
                        _ => false,
                    }
            });
        let failures: Vec<_> = rebuilt.iter().filter(|item| !item.ready).cloned().collect();
        if changed || unavailable || supported || !failures.is_empty() {
            self.scopes.push(Arc::clone(&scope));
        }
        if unavailable {
            return Ok(terminal(_terminal(
                &base,
                Reason::CurrentJoinInputNonConcrete,
                ProjectCompletionBlocker::ProjectCurrentJoinInputFailure(Arc::new(
                    ProjectCurrentJoinInputFailure::new(Arc::clone(&scope)),
                )),
                _semantic_facts(&self.completion, &base_entry.owner)
                    .helper_diagnostics
                    .clone(),
                None,
                None,
                None,
                None,
                Some(&scope),
            )));
        }
        if !failures.is_empty() {
            let facts = _semantic_facts(&self.completion, &base_entry.owner);
            let mut typed_ons: Vec<SourceLocation> = Vec::new();
            for (position, condition) in rebuilt.iter().enumerate() {
                let clause = ast.get(condition.r#use.clause);
                let environment = &condition.environment;
                let Some(on_clause) = clause.on_clause else {
                    continue;
                };
                if !clause.uses_named_input
                    || condition.mode != "M3"
                    || condition.value_type.is_none()
                    || rebuilt[..position].iter().any(|prior| !prior.ready)
                    || !environment.blocked_bindings.is_empty()
                    || !matches!(&environment.source_candidates[..],
                        [candidate] if Arc::ptr_eq(candidate, &ledger.bindings[0]))
                    || condition
                        .references
                        .iter()
                        .any(|reference| reference.target.is_none())
                {
                    continue;
                }
                let predicate = &environment.predicate_expression;
                let prior: Vec<&Arc<Diagnostic>> = predicate
                    .iter()
                    .flat_map(|predicate| &predicate.diagnostics)
                    .chain(
                        environment
                            .existence_values
                            .iter()
                            .flat_map(|value| &value.diagnostics),
                    )
                    .collect();
                // Exact rejected calls own this ON error; no successful admission follows.
                if !predicate
                    .as_ref()
                    .is_some_and(|predicate| !predicate.failed_calls.is_empty())
                    && !condition.diagnostics.iter().any(|diagnostic| {
                        diagnostic.severity == Severity::Error
                            && diagnostic.code != "PIE-S2335"
                            && !prior.iter().any(|item| Arc::ptr_eq(item, diagnostic))
                    })
                {
                    continue;
                }
                let span = &ast.get(on_clause).span;
                let location = SourceLocation::new(
                    span.path.as_deref().cloned(),
                    span.line.into(),
                    span.column.into(),
                    Some(span.end_line.into()),
                    Some(span.end_column.into()),
                );
                if !typed_ons.contains(&location) {
                    typed_ons.push(location);
                }
            }
            // Retire only this owner's canonical ON gates, preserving all causes.
            let definition = match _derived_definition(&facts.owner) {
                _DerivedRelation::TableDef(id) => Definition::TableDef(id),
                _DerivedRelation::QueryDef(id) => Definition::QueryDef(id),
            };
            let retired: Vec<_> = pietto_semantic::_flat_relational_admission::syntax_diagnostics(
                ast, definition, true, false,
            )
            .into_iter()
            .filter(|diagnostic| typed_ons.contains(&diagnostic.location))
            .collect();
            let diagnostics = facts
                .helper_diagnostics
                .iter()
                .filter(|diagnostic| !retired.contains(diagnostic))
                .cloned()
                .collect();
            return Ok(terminal(_terminal(
                &base,
                Reason::CurrentJoinConditionNonConcrete,
                ProjectCompletionBlocker::JoinConditions(failures),
                diagnostics,
                None,
                None,
                None,
                None,
                Some(&scope),
            )));
        }
        if !supported {
            return Ok(Some(
                ProjectEffectiveOutputCompletionEntry::ProjectEffectiveOutputTerminal(Arc::clone(
                    base_entry,
                )),
            ));
        }
        let mut properties = Vec::new();
        let mut completed = false;
        for item in &bindings {
            let Some(ProjectCurrentInputAuthority::ProjectEffectiveJoinInputAuthority(authority)) =
                &item.authority
            else {
                return Err(pyvalue::PyError {
                    kind: pyvalue::PyErrorKind::TypeError,
                    message: "Current input requires its exact effective-output adapter.".into(),
                });
            };
            completed = completed || authority.historical_properties.is_none();
            properties.push(self.materialize(ast, authority));
        }
        if completed {
            rebuilt = self.rebuild_conditions(ast, &predicates, &scope, &properties);
        }
        let region = crate::_project::project_current_joins::ProjectCurrentJoinRegion::new(
            ast,
            Arc::clone(&self.conditions),
            Arc::clone(&ledger),
            Arc::clone(&self.allocation),
            Some(Arc::clone(&scope)),
            properties,
            rebuilt,
        );
        self.events.push(
            crate::py::ProjectCurrentMaterializedInputOrProjectCurrentJoinRegion::ProjectCurrentJoinRegion(
                Arc::clone(&region),
            ),
        );
        self.regions.push(Arc::clone(&region));
        self.allocation = Arc::clone(&region.ending_allocation);
        let row_source = Arc::new(
            crate::_project::project_query_block::ProjectCurrentJoinedRowSource::new(
                Arc::clone(&self.completion.verification),
                Arc::clone(&region),
            ),
        );
        let block = crate::_project::project_query_block::ProjectConcreteQueryBlock::new(
            crate::_project::module_carrier::ProjectCompilationMode::ExplicitModules,
            Arc::new(crate::_project::project_query_block::ProjectQueryBlockOwnerBridge::new(
                ast,
                Arc::clone(&base_entry.owner),
            )),
            crate::_project::project_query_block::ProjectQueryBlockRowSource::ProjectCurrentJoinedRowSource(row_source),
        );
        let readiness = match crate::_project::project_completion::build_project_joined_completion(
            ast,
            &crate::_project::project_query_block::ProjectQueryBlockConstructionResult::ProjectConcreteQueryBlock(Arc::new(block)),
            &self.completion.plan.attribution,
        )? {
            crate::_project::project_completion::ProjectJoinedCompletionReadiness::ProjectJoinedRowSemanticsResult(result) => result,
            crate::_project::project_completion::ProjectJoinedCompletionReadiness::ProjectNonConcreteQueryBlock(_) => {
                return Err(crate::_project::model::type_error("Current row source lost its exact semantic result."))
            }
        };
        use crate::py::ProjectConcreteJoinedRowSemanticsOrProjectNonConcreteJoinedRowSemanticsEtc7d2e43 as Readiness;
        let readiness = match readiness {
            Semantics::ProjectNonConcreteJoinedRowSemantics(readiness) => {
                self.readiness
                    .push(Readiness::ProjectNonConcreteJoinedRowSemantics(Arc::clone(
                        &readiness,
                    )));
                let twin = _let_twin_output(ast, &self.completion, base_entry, &readiness)?;
                return Ok(terminal(_terminal_twin(
                    &base,
                    Reason::CurrentJoinTailNonConcrete,
                    ProjectCompletionBlocker::ProjectNonConcreteJoinedRowSemantics(readiness),
                    Vec::new(),
                    None,
                    None,
                    None,
                    Some(&region),
                    None,
                    twin,
                )));
            }
            Semantics::ProjectConcreteJoinedRowSemantics(readiness) => {
                self.readiness
                    .push(Readiness::ProjectConcreteJoinedRowSemantics(Arc::clone(
                        &readiness,
                    )));
                readiness
            }
        };
        let row_filter =
            crate::_project::project_joined_row_filter::build_project_joined_row_filter(
                ast,
                &self.completion,
                base_entry,
                Some(&readiness),
            );
        let filters = crate::_project::project_joined_row_filter::ProjectJoinedRowFilterSet::new(
            Arc::clone(&self.completion),
            vec![row_filter],
            Some(readiness),
        );
        let tail =
            crate::_project::project_joined_qualify::build_project_joined_tail(ast, &filters)?;
        self.tails.push(Arc::clone(&tail));
        Ok(Some(
            match _complete_joined_output(ast, &self.completion, base_entry, &tail.results[0])? {
                Finished::ProjectCompletedEffectiveOutput(output) => {
                    ProjectEffectiveOutputCompletionEntry::ProjectCompletedEffectiveOutput(output)
                }
                Finished::ProjectEffectiveOutputCompletionTerminal(output) => {
                    ProjectEffectiveOutputCompletionEntry::ProjectEffectiveOutputCompletionTerminal(
                        output,
                    )
                }
            },
        ))
    }
    /// py: line 8495. Adopt only a completed output; any other attempt leaves no trace.
    pub fn attempt_optional(
        &mut self,
        ast: &mut Ast,
        base_entry: &Arc<crate::_project::project_completion::ProjectEffectiveOutputTerminal>,
        available: &[ProjectEffectiveOutputCompletionEntry],
    ) -> Result<Option<Arc<ProjectCompletedEffectiveOutput>>, pyvalue::PyError> {
        let _frames = pietto_semantic::semantic::expressions::PythonFrames::enter(1); // py: itself
        // Python restores the mutable maps and truncates the append-only lists: the same state.
        let saved = self.clone();
        if let Some(ProjectEffectiveOutputCompletionEntry::ProjectCompletedEffectiveOutput(
            result,
        )) = self.attempt(ast, base_entry, available)?
        {
            return Ok(Some(result));
        }
        *self = saved;
        Ok(None)
    }
    /// py: line 8534
    pub fn condition_result(
        &self,
    ) -> crate::py::ProjectJoinConditionSetOrProjectJoinConditionCompletion {
        use crate::py::ProjectJoinConditionSetOrProjectJoinConditionCompletion as Result;
        let entries: Vec<_> = self
            .conditions
            .entries
            .iter()
            .map(|item| Arc::clone(&self.operative[&(Arc::as_ptr(&item.r#use) as usize)]))
            .collect();
        if entries
            .iter()
            .zip(&self.conditions.entries)
            .all(|(actual, old)| Arc::ptr_eq(actual, old))
        {
            return Result::ProjectJoinConditionSet(Arc::clone(&self.conditions));
        }
        Result::ProjectJoinConditionCompletion(Arc::new(
            crate::_project::project_join_conditions::ProjectJoinConditionCompletion::new(
                Arc::clone(&self.conditions),
                entries,
            ),
        ))
    }
}

/// `entry` as a member of the completion union.
fn _completion_entry(entry: &ProjectEffectiveOutputEntry) -> ProjectEffectiveOutputCompletionEntry {
    match entry {
        ProjectEffectiveOutputEntry::ProjectExistingEffectiveOutput(item) => {
            ProjectEffectiveOutputCompletionEntry::ProjectExistingEffectiveOutput(Arc::clone(item))
        }
        ProjectEffectiveOutputEntry::ProjectEffectiveOutputTerminal(item) => {
            ProjectEffectiveOutputCompletionEntry::ProjectEffectiveOutputTerminal(Arc::clone(item))
        }
    }
}

/// `definition` when it is a table or query definition.
fn _table_or_query_definition(owner: &ProjectDeclarationOccurrence) -> Option<_DerivedRelation> {
    match &owner.definition {
        DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::TableDef(id)) => {
            Some(_DerivedRelation::TableDef(*id))
        }
        DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::QueryDef(id)) => {
            Some(_DerivedRelation::QueryDef(*id))
        }
        _ => None,
    }
}

/// py: `_project/project_final_outputs.py:8550`
///
/// Complete recoverable outputs once in the exact Slice-7 schedule.
pub fn build_project_effective_output_completion(
    ast: &mut Ast,
    completion: &Arc<crate::_project::project_completion::ProjectCompletion>,
    joined_qualifies: &Arc<crate::_project::project_joined_qualify::ProjectJoinedQualifySet>,
    join_conditions: Option<
        &Arc<crate::_project::project_join_conditions::ProjectJoinConditionSet>,
    >,
) -> Result<Arc<ProjectEffectiveOutputCompletion>, pyvalue::PyError> {
    #[cfg(feature = "forge-counters")]
    pietto_semantic::forge_counters::hit(
        "project_final_outputs.build_project_effective_output_completion",
    );
    let _frames = pietto_semantic::semantic::expressions::PythonFrames::enter(1); // py: itself
    use crate::_project::project_completion::ProjectEffectiveOutputTerminalReason as BaseReason;
    use crate::py::DefinitionOrValuesRelationDefEtcab6652 as Occ;
    use crate::py::ProjectCompletedEffectiveOutputOrProjectEffectiveOutputCompletionTerminalEtc1461a2 as Finished;
    use ProjectEffectiveOutputCompletionEntry as E;
    use pietto_ast::ast_nodes::AuthoredJoinKind as Kind;
    let id = |owner: &Arc<ProjectDeclarationOccurrence>| Arc::as_ptr(owner) as usize;
    let finished = |entry: Finished| match entry {
        Finished::ProjectCompletedEffectiveOutput(item) => E::ProjectCompletedEffectiveOutput(item),
        Finished::ProjectEffectiveOutputCompletionTerminal(item) => {
            E::ProjectEffectiveOutputCompletionTerminal(item)
        }
    };
    assert!(
        Arc::ptr_eq(
            &joined_qualifies
                .window_set
                .aggregation_set
                .filter_set
                .completion,
            completion
        ),
        "ValueError: Effective-output completion roots must share one snapshot."
    );
    let mut qualify_by_owner = IndexMap::new();
    for result in &joined_qualifies.results {
        let owner = _joined_result_owner(result);
        assert!(
            qualify_by_owner
                .insert(id(&owner), result.clone())
                .is_none(),
            "ValueError: One joined owner cannot have multiple Slice-11 results."
        );
    }
    let base_by_owner: IndexMap<usize, ProjectEffectiveOutputEntry> = completion
        .owners
        .iter()
        .zip(&completion.entries)
        .map(|(owner, entry)| (id(owner), entry.clone()))
        .collect();
    // The verified topology partitions owners into blocked and scheduled
    // occurrences. Keep one prefix in that order for every consumer.
    let blocked = &completion.topology.blocked_owners;
    let positions: IndexMap<usize, usize> = blocked
        .iter()
        .chain(&completion.schedule)
        .enumerate()
        .map(|(position, owner)| (id(owner), position))
        .collect();
    assert!(
        positions.len() == blocked.len() + completion.schedule.len()
            && positions.len() == completion.owners.len(),
        "ValueError: Completion overlay requires one exact entry per owner."
    );
    let mut available = Vec::with_capacity(completion.owners.len());
    available.extend(
        blocked
            .iter()
            .map(|owner| _completion_entry(&base_by_owner[&id(owner)])),
    );
    let mut replay_roots = Vec::new();
    let mut joined_route_stops = Vec::new();
    let mut current_state = join_conditions
        .map(|conditions| _CurrentJoinBuild::new(Arc::clone(completion), Arc::clone(conditions)));
    let semantic_result = Arc::clone(
        &completion
            .verification
            .root
            .join_regions
            .uses
            .semantic_result,
    );
    // A replay uses the same checked templates and their expansion budget.
    let predicates = join_conditions.map(|set| Arc::clone(&set.predicates)).unwrap_or_else(|| {
        Arc::new(crate::_project::project_relationship_predicates::ProjectRelationshipPredicateCatalog::new(
            ast,
            Arc::clone(&semantic_result),
        ))
    });
    let mut required_current: std::collections::HashSet<usize> = completion
        .owners
        .iter()
        .filter(|owner| match &owner.definition {
            Occ::Definition(Definition::SetRelationDef(_)) => true,
            _ => _table_or_query_definition(owner)
                .is_some_and(|definition| derived!(ast, &definition, distinct_clause).is_some()),
        })
        .map(id)
        .collect();
    let predicate_owners: std::collections::HashSet<usize> = completion
        .owners
        .iter()
        .filter(|owner| {
            _table_or_query_definition(owner).is_some_and(|definition| {
                derived!(ast, &definition, join_clauses).is_empty()
                    && (!crate::_project::existence_values::any_value_origins(&semantic_result, owner)
                        .is_empty()
                        || crate::_project::project_relationship_predicates::project_owner_has_relationship_calls(
                            ast,
                            &semantic_result,
                            owner,
                        ))
            })
        })
        .map(id)
        .collect();
    required_current.extend(predicate_owners.iter().copied());
    let mut optional_current: std::collections::HashSet<usize> = std::collections::HashSet::new();
    if let Some(join_conditions) = join_conditions {
        required_current.extend(
            join_conditions
                .entries
                .iter()
                .filter(|item| {
                    ast.get(item.r#use.clause).on_clause.is_some()
                        || matches!(
                            item.r#use.kind(ast),
                            Kind::Cross | Kind::Right | Kind::Full | Kind::Semi | Kind::Anti
                        )
                })
                .map(|item| id(&item.r#use.owner)),
        );
        // A relationship-only `via` INNER/LEFT has no ON clause: its owners may use the
        // current route but keep their established one when it yields no completed output.
        optional_current = join_conditions
            .entries
            .iter()
            .map(|item| id(&item.r#use.owner))
            .filter(|owner| !required_current.contains(owner))
            .collect();
        for required_owner in completion.schedule.iter().rev() {
            // ProjectCompletion checks that each entry retains exactly its
            // consumer's dependencies in canonical order.
            let key = id(required_owner);
            let targets = dependencies_of(&base_by_owner[&key])
                .iter()
                .map(|dependency| id(&dependency.target));
            if required_current.contains(&key) {
                required_current.extend(targets);
            } else if optional_current.contains(&key) {
                optional_current.extend(targets);
            }
        }
        optional_current.retain(|owner| !required_current.contains(owner));
    }
    let mut changed_current: std::collections::HashSet<usize> = std::collections::HashSet::new();
    for owner in &completion.schedule {
        let key = id(owner);
        let base_entry = base_by_owner[&key].clone();
        let dependencies = dependencies_of(&base_entry);
        let optional_route = optional_current.contains(&key);
        let current_needed = required_current.contains(&key)
            || optional_route
            || dependencies
                .iter()
                .any(|dependency| changed_current.contains(&id(&dependency.target)));
        match &owner.definition {
            Occ::Definition(Definition::SetRelationDef(_)) => {
                use crate::py::ProjectCompletedSetOutputOrProjectEffectiveOutputCompletionTerminalEtc170a72 as SetResult;
                let entry = match _complete_set_output(
                    ast,
                    completion,
                    &base_entry,
                    &available,
                    current_state.as_mut(),
                ) {
                    SetResult::ProjectCompletedSetOutput(item) => {
                        E::ProjectCompletedSetOutput(item)
                    }
                    SetResult::ProjectEffectiveOutputCompletionTerminal(item) => {
                        E::ProjectEffectiveOutputCompletionTerminal(item)
                    }
                };
                available.push(entry);
                changed_current.insert(key);
                continue;
            }
            Occ::ValuesRelationDef(_)
            | Occ::TableFunctionRelationDef(_)
            | Occ::UnnestRelationDef(_) => {
                use crate::py::ProjectCompletedValuesOutputOrProjectEffectiveOutputEntry as ValuesResult;
                let entry = match _complete_values_output(ast, completion, &base_entry) {
                    ValuesResult::ProjectCompletedValuesOutput(item) => {
                        E::ProjectCompletedValuesOutput(item)
                    }
                    ValuesResult::ProjectEffectiveOutputEntry(item) => _completion_entry(&item),
                };
                if !entry.is_base(&base_entry) {
                    changed_current.insert(key);
                }
                available.push(entry);
                continue;
            }
            _ => {}
        }
        let current = match (&base_entry, current_state.as_mut()) {
            (
                ProjectEffectiveOutputEntry::ProjectEffectiveOutputTerminal(terminal),
                Some(state),
            ) if current_needed => {
                if optional_route {
                    state
                        .attempt_optional(ast, terminal, &available)?
                        .map(E::ProjectCompletedEffectiveOutput)
                } else {
                    state.attempt(ast, terminal, &available)?
                }
            }
            _ => None,
        };
        let target = || id(&dependencies[0].target);
        let upstream = || &available[positions[&target()]];
        let changed_target = || !upstream().is_base(&base_by_owner[&target()]);
        // The no-JOIN replay over its one exact upstream, or a terminal on a non-concrete one.
        let replay = |ast: &mut Ast, message: &str| {
            assert!(dependencies.len() == 1, "ValueError: {message}");
            let upstream = upstream();
            match upstream.concrete() {
                Some(concrete) => finished(_complete_no_join_output(
                    ast,
                    &predicates,
                    completion,
                    &base_entry,
                    &concrete,
                    &available,
                )),
                None => E::ProjectEffectiveOutputCompletionTerminal(_terminal(
                    &base_entry,
                    ProjectEffectiveOutputCompletionTerminalReason::UpstreamEffectiveOutputNonConcrete,
                    match upstream {
                        E::ProjectEffectiveOutputTerminal(item) => {
                            ProjectCompletionBlocker::ProjectEffectiveOutputTerminal(Arc::clone(item))
                        }
                        E::ProjectEffectiveOutputCompletionTerminal(item) => {
                            ProjectCompletionBlocker::ProjectEffectiveOutputCompletionTerminal(
                                Arc::clone(item),
                            )
                        }
                        _ => unreachable!("a non-concrete entry is a terminal"),
                    },
                    Vec::new(),
                    None,
                    None,
                    Some(upstream),
                    None,
                    None,
                )),
            }
        };
        let entry = if let Some(current) = current {
            current
        } else {
            match &base_entry {
                ProjectEffectiveOutputEntry::ProjectExistingEffectiveOutput(existing) => {
                    let changed_upstream = current_needed
                        && dependencies.len() == 1
                        && changed_target();
                    let keeps_base = match _table_or_query_definition(owner) {
                        None => true,
                        Some(definition) => {
                            derived!(ast, &definition, qualify_clause).is_none()
                                && !changed_upstream
                                && !predicate_owners.contains(&key)
                                && derived!(ast, &definition, distinct_clause).is_none()
                                // An invalid LIMIT has no IR operator; the replay's LIMIT stage
                                // owns its PIE-S2307.
                                && !matches!(
                                    _relation_limit(ast, owner),
                                    ProjectRelationLimitResult::ProjectNonConcreteRelationLimit(_)
                                )
                                // A Collect output is completed from its read fact (D-S04-4).
                                && existing.fragment.semantic_facts().collect_reads.is_empty()
                        }
                    };
                    if keeps_base {
                        let promoted = if current_needed && dependencies.len() == 1 {
                            _promoted_scalar_producer(ast, &predicates, completion, existing, upstream())
                        } else {
                            None
                        };
                        match promoted {
                            Some(Finished::ProjectEffectiveOutputCompletionTerminal(stop)) => {
                                // The producer keeps its base route; its JOIN readers follow the stop.
                                joined_route_stops.push(stop);
                                _completion_entry(&base_entry)
                            }
                            Some(Finished::ProjectCompletedEffectiveOutput(promoted)) => {
                                E::ProjectCompletedEffectiveOutput(promoted)
                            }
                            None => _completion_entry(&base_entry),
                        }
                    } else {
                        replay(ast, "Historical QUALIFY replay requires one upstream.")
                    }
                }
                ProjectEffectiveOutputEntry::ProjectEffectiveOutputTerminal(terminal)
                    if terminal.reason == BaseReason::JoinedTailPending =>
                {
                    let result = qualify_by_owner.get(&key).ok_or_else(|| pyvalue::PyError {
                        kind: pyvalue::PyErrorKind::ValueError,
                        message: "Joined-tail completion requires one Slice-11 result.".into(),
                    })?;
                    finished(_complete_joined_output(ast, completion, terminal, result)?)
                }
                ProjectEffectiveOutputEntry::ProjectEffectiveOutputTerminal(terminal)
                    if terminal.reason == BaseReason::UpstreamEffectiveOutputPending
                        || (current_needed
                            && _table_or_query_definition(owner).is_some_and(|definition| {
                                derived!(ast, &definition, join_clauses).is_empty()
                                    && dependencies.len() == 1
                                    && terminal.fragment.semantic_facts().resolution.as_ref().is_some_and(|resolution| {
                                        matches!(&dependencies[0].evidence,
                                            crate::py::ProjectResolvedModuleRelationReferenceOrProjectRelationBindingOccurrenceEtc16094c::ProjectResolvedModuleRelationReference(item)
                                                if Arc::ptr_eq(item, resolution))
                                    })
                                    && (derived!(ast, &definition, distinct_clause).is_some()
                                        || predicate_owners.contains(&key)
                                        || changed_target())
                            })) =>
                {
                    replay(ast, "Pending no-JOIN output requires one exact dependency.")
                }
                _ => _completion_entry(&base_entry),
            }
        };
        if let Some(replay_root) = _entry_replay_root(&entry) {
            replay_roots.push(replay_root);
        }
        if current_needed && !entry.is_base(&base_entry) {
            changed_current.insert(key);
        }
        available.push(entry);
    }
    let entries: Vec<E> = completion
        .owners
        .iter()
        .map(|owner| available[positions[&id(owner)]].clone())
        .collect();
    let pending: std::collections::HashSet<usize> = completion
        .entries
        .iter()
        .filter_map(|entry| match entry {
            ProjectEffectiveOutputEntry::ProjectEffectiveOutputTerminal(terminal)
                if terminal.reason == BaseReason::JoinedTailPending =>
            {
                Some(id(&terminal.owner))
            }
            _ => None,
        })
        .collect();
    assert!(
        qualify_by_owner.len() == pending.len()
            && qualify_by_owner.keys().all(|owner| pending.contains(owner)),
        "ValueError: Slice-11 results must cover the exact joined-tail inventory."
    );
    let (regions, readiness, tails, conditions, scopes, events) = match current_state {
        Some(state) => {
            let conditions = state.condition_result();
            (
                state.regions,
                state.readiness,
                state.tails,
                Some(conditions),
                state.scopes,
                state.events,
            )
        }
        None => Default::default(),
    };
    Ok(ProjectEffectiveOutputCompletion::new(
        ast,
        Arc::clone(completion),
        Arc::clone(joined_qualifies),
        replay_roots,
        joined_route_stops,
        entries,
        regions,
        readiness,
        tails,
        join_conditions.cloned(),
        conditions,
        scopes,
        events,
    ))
}

/// py: `_project/project_final_outputs.py:8863`. Whether a completed root requires the
/// deferred DISTINCT IR consumer (Python reads `completed.effective_outputs.owners`).
pub fn _has_distinct(ast: &Ast, effective_outputs: &ProjectEffectiveOutputCompletion) -> bool {
    effective_outputs.owners.iter().any(|owner| {
        _table_or_query_definition(owner)
            .is_some_and(|definition| derived!(ast, &definition, distinct_clause).is_some())
    })
}

/// py: `_project/project_final_outputs.py:8872` (Python reads `completed.effective_outputs.owners`).
pub fn _has_set_outputs(effective_outputs: &ProjectEffectiveOutputCompletion) -> bool {
    effective_outputs.owners.iter().any(|owner| {
        matches!(
            owner.definition,
            DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::SetRelationDef(_))
        )
    })
}

/// py: `_project/project_final_outputs.py:3461`
pub fn _validate_completion_overlay_membership(overlay: &ProjectEffectiveOutputCompletion) {
    use ProjectEffectiveOutputCompletionEntry as E;
    use ProjectEffectiveOutputCompletionTerminalReason as Reason;
    let id = |owner: &Arc<ProjectDeclarationOccurrence>| Arc::as_ptr(owner) as usize;
    let by_owner: IndexMap<usize, &E> = overlay
        .entries
        .iter()
        .map(|entry| (id(&entry.owner()), entry))
        .collect();
    assert!(
        by_owner.len() == overlay.entries.len(),
        "ValueError: Completion overlay requires one exact entry per owner."
    );
    let mut available: Vec<E> = overlay
        .base
        .topology
        .blocked_owners
        .iter()
        .map(|owner| by_owner[&id(owner)].clone())
        .collect();
    for owner in &overlay.schedule {
        let entry = by_owner[&id(owner)];
        let scope = match entry {
            E::ProjectCompletedSetOutput(entry) => Some(&entry.root.scope),
            E::ProjectEffectiveOutputCompletionTerminal(entry) => match &entry.blocker {
                ProjectCompletionBlocker::ProjectSetFailure(failure) => Some(&failure.scope),
                _ => None,
            },
            _ => None,
        };
        if let Some(scope) = scope {
            assert!(
                Arc::ptr_eq(&scope.completion, &overlay.base)
                    && _same_objects(&scope.available, &available),
                "ValueError: Set scope must retain the exact current producer prefix."
            );
        }
        available.push(entry.clone());
    }
    let current = _validate_current_inventory(overlay);
    let expected_replay_roots: Vec<_> = overlay
        .schedule
        .iter()
        .filter_map(|owner| _entry_replay_root(by_owner[&id(owner)]))
        .collect();
    assert!(
        overlay.replay_roots.len() == expected_replay_roots.len()
            && overlay
                .replay_roots
                .iter()
                .zip(&expected_replay_roots)
                .all(|(actual, expected)| Arc::ptr_eq(actual, expected)),
        "ValueError: Completion overlay requires every exact owner-local replay root."
    );
    for (entry, base_entry) in overlay.entries.iter().zip(&overlay.base.entries) {
        match entry {
            E::ProjectCompletedValuesOutput(entry) => {
                assert!(
                    matches!(base_entry, ProjectEffectiveOutputEntry::ProjectEffectiveOutputTerminal(base)
                        if Arc::ptr_eq(base, &entry.base_entry)),
                    "ValueError: VALUES output is detached from its exact completion root."
                );
                entry.validate();
                continue;
            }
            E::ProjectCompletedSetOutput(entry) => {
                assert!(
                    entry.base_entry() == *base_entry
                        && Arc::ptr_eq(&entry.root.scope.completion, &overlay.base),
                    "ValueError: Set output is detached from its exact completion root."
                );
                entry.validate();
                continue;
            }
            E::ProjectEffectiveOutputCompletionTerminal(terminal)
                if terminal.reason == Reason::SetNonConcrete =>
            {
                assert!(
                    matches!(&terminal.blocker, ProjectCompletionBlocker::ProjectSetFailure(failure)
                        if Arc::ptr_eq(&failure.scope.completion, &overlay.base)),
                    "ValueError: Set failure is detached from its exact completion root."
                );
                continue;
            }
            _ => {}
        }
        if let E::ProjectCompletedEffectiveOutput(completed) = entry
            && let Some(distinct) = &completed.row_domain.distinct
        {
            assert!(
                Arc::ptr_eq(
                    &distinct.types,
                    &overlay
                        .base
                        .plan
                        .attribution
                        ._authority
                        .type_source_resolutions
                ),
                "ValueError: DISTINCT type evidence must retain the exact completion root."
            );
        }
        if let E::ProjectEffectiveOutputCompletionTerminal(terminal) = entry
            && let Some(inputs) = &terminal.current_inputs
        {
            assert!(
                Arc::ptr_eq(&inputs.completion, &overlay.base)
                    && overlay
                        .input_scopes
                        .iter()
                        .any(|scope| Arc::ptr_eq(scope, inputs)),
                "ValueError: Current terminal requires its exact retained input scope."
            );
            if terminal.reason == Reason::CurrentJoinConditionNonConcrete {
                let retained = match &overlay.operative_conditions {
                    Some(crate::py::ProjectJoinConditionSetOrProjectJoinConditionCompletion::ProjectJoinConditionSet(set)) => Some(&set.entries),
                    Some(crate::py::ProjectJoinConditionSetOrProjectJoinConditionCompletion::ProjectJoinConditionCompletion(set)) => Some(&set.entries),
                    None => None,
                };
                assert!(
                    matches!((retained, &terminal.blocker), (Some(retained), ProjectCompletionBlocker::JoinConditions(items))
                        if items.iter().all(|item| retained.iter().any(|kept| Arc::ptr_eq(item, kept)))),
                    "ValueError: Current terminal cannot substitute alternate condition failures."
                );
            }
            continue;
        }
        let owner = entry.owner();
        if let Some((region, readiness, result)) = current.get(&id(&owner)) {
            let valid = match (result, entry) {
                (None, E::ProjectEffectiveOutputCompletionTerminal(terminal)) => {
                    terminal.current_region.as_ref().is_some_and(|found| Arc::ptr_eq(found, region))
                        && match (&terminal.blocker, readiness) {
                            (
                                ProjectCompletionBlocker::ProjectNonConcreteJoinedRowSemantics(blocker),
                                crate::py::ProjectConcreteJoinedRowSemanticsOrProjectNonConcreteJoinedRowSemanticsEtc7d2e43::ProjectNonConcreteJoinedRowSemantics(readiness),
                            ) => Arc::ptr_eq(blocker, readiness),
                            _ => false,
                        }
                }
                (Some(result), E::ProjectCompletedEffectiveOutput(completed)) => {
                    _same_root(&completed.root, result)
                }
                (Some(result), E::ProjectEffectiveOutputCompletionTerminal(terminal)) => {
                    terminal.current_region.as_ref().is_some_and(|found| Arc::ptr_eq(found, region))
                        && terminal.joined_qualify.as_ref() == Some(result)
                }
                _ => false,
            };
            assert!(
                valid,
                "ValueError: Current completion must retain its exact local tail root."
            );
            continue;
        }
        if let ProjectEffectiveOutputEntry::ProjectEffectiveOutputTerminal(base) = base_entry
            && base.reason
                == crate::_project::project_completion::ProjectEffectiveOutputTerminalReason::JoinedTailPending
        {
            let result = exactly_one(overlay.joined_qualifies.results.iter()
                .filter(|result| Arc::ptr_eq(&_joined_result_owner(result), &owner)));
            assert!(result.is_some(), "ValueError: Completion overlay requires one exact Slice-11 result.");
            let valid = result.is_some_and(|result| match entry {
                E::ProjectCompletedEffectiveOutput(completed) => {
                    matches!(result, crate::_project::project_joined_qualify::ProjectJoinedQualifyResult::ProjectConcreteJoinedQualify(_))
                        && _same_root(&completed.root, result)
                }
                E::ProjectEffectiveOutputCompletionTerminal(terminal) => {
                    terminal.joined_qualify.as_ref() == Some(result)
                }
                _ => false,
            });
            assert!(
                valid,
                "ValueError: Completion entry must retain its exact Slice-11 result."
            );
            continue;
        }
        if !matches!(
            entry,
            E::ProjectCompletedEffectiveOutput(_) | E::ProjectEffectiveOutputCompletionTerminal(_)
        ) {
            continue;
        }
        let retained = match dependencies_of(base_entry) {
            [dependency] => by_owner.get(&id(&dependency.target)).copied(),
            _ => None,
        };
        assert!(
            retained.is_some(),
            "ValueError: No-JOIN completion requires one exact upstream entry."
        );
        let valid = retained.is_some_and(|retained| match entry {
            E::ProjectCompletedEffectiveOutput(completed) => matches!(&completed.root,
                ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(root)
                    if root.upstream_entry.is_completion_entry(retained)),
            E::ProjectEffectiveOutputCompletionTerminal(terminal) => {
                terminal.joined_qualify.is_none()
                    && terminal.upstream_entry.as_ref() == Some(retained)
            }
            _ => false,
        });
        assert!(
            valid,
            "ValueError: No-JOIN completion requires its exact upstream overlay entry."
        );
    }
}

/// `root is result` across the completed-root and joined-QUALIFY unions.
fn _same_root(
    root: &ProjectFinalOutputRoot,
    result: &crate::_project::project_joined_qualify::ProjectJoinedQualifyResult,
) -> bool {
    matches!((root, result), (
        ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(root),
        crate::_project::project_joined_qualify::ProjectJoinedQualifyResult::ProjectConcreteJoinedQualify(result),
    ) if Arc::ptr_eq(root, result))
}
