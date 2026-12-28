//! Construct DISTINCT witnesses and the final ordering after duplicate elimination.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::{
    _DistinctSource, _completed_field_source_is_rooted, _derived_definition,
    _distinct_source_targets, _domain_is_global, _no_join_terminal, _relation_limit,
    _relation_order_source_is_rooted, _root_base_entry, _selected_type_sources, _source_location,
    _terminal, _validate_distinct_order_proofs, _validate_distinct_projection,
    _validate_projection_domain, Arc, Ast, Definition, Diagnostic, Expr, Id,
    ProjectCompletedEffectiveOutput, ProjectCompletedOutputField, ProjectCompletedOutputSource,
    ProjectCompletedRowDomain, ProjectCompletedRowDomainKind, ProjectCompletionBlocker,
    ProjectConcreteEffectiveOutputEntry, ProjectDeclarationOccurrence,
    ProjectDistinctFullRowUniqueness, ProjectDistinctUnsupported,
    ProjectEffectiveOutputCompletionTerminalReason, ProjectFinalOutputRoot,
    ProjectJoinedAggregationMode, ProjectNonConcreteRelationOrdering,
    ProjectPreservedRowDomainAuthority, ProjectRelationLimitResult, ProjectRelationOrderItem,
    ProjectRelationOrderSource, ProjectRelationOrdering, ProjectRelationOrderingBlocker,
    ProjectRelationOrderingNonConcreteReason, ProjectRowEquivalence, Severity,
};

/// py: `_project/project_final_outputs.py:386`
pub struct ProjectDistinct {
    pub owner: Arc<ProjectDeclarationOccurrence>,
    pub clause: Id<pietto_ast::ast_nodes::DistinctClause>,
    pub root: ProjectFinalOutputRoot,
    pub fields: Vec<Arc<ProjectCompletedOutputField>>,
    pub types: Arc<crate::_project::module_resolution::ProjectTypeSourceResolutionSet>,
    pub equivalence: Arc<ProjectRowEquivalence>,
    pub ordering: Option<Arc<ProjectRelationOrdering>>,
    pub order_proofs: Vec<ProjectDistinctOrderProof>,
    pub input_domain: Arc<ProjectCompletedRowDomain>,
    pub global_input: bool,
    pub origin: Arc<crate::_project::project_grain::ProjectDistinctGrainOrigin>,
    pub uniqueness: Arc<ProjectDistinctFullRowUniqueness>,
}

/// One retained reference target (Python `object`, compared by identity): a
/// DISTINCT ORDER proof target or an ORDER input target.
#[derive(Clone)]
pub enum ProjectRetainedTarget {
    /// An unresolved joined reference (`resolution.target` is `None`).
    None,
    EnvironmentField(
        Arc<crate::_project::project_scalar_references::ProjectScalarEnvironmentField>,
    ),
    LetValue(Arc<crate::_project::project_scalar_namespaces::ProjectJoinedLetValue>),
    Expression(Expr),
    RowField(Arc<crate::_project::model::ProjectRowField>),
    StageOutput(
        Arc<crate::_project::project_joined_aggregation::ProjectJoinedStageOutputOccurrence>,
    ),
    SelectItem(Id<pietto_ast::ast_nodes::SelectItem>),
    GroupByItem(Id<pietto_ast::ast_nodes::GroupByItem>),
    SelectedWindow(
        Arc<crate::_project::project_joined_windows::ProjectSelectedWindowResultBinding>,
    ),
    WindowOutput(
        Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleWindowOutputFact>,
    ),
    CollectRead(
        Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleCollectReadFact>,
    ),
    NestedCarry(
        Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleNestedCarryFact>,
    ),
    LetBinding(Id<pietto_ast::ast_nodes::LetBinding>),
    LetOccurrence(Arc<crate::_project::project_scalar_namespaces::ProjectJoinedLetOccurrence>),
    JoinedWindowInput(
        Arc<crate::_project::project_joined_windows::ProjectJoinedWindowInputBinding>,
    ),
    ClauseDependency(
        Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleClauseDependencyFact>,
    ),
}
impl ProjectRetainedTarget {
    /// Python `is`.
    pub fn is(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::None, Self::None) => true,
            (Self::EnvironmentField(a), Self::EnvironmentField(b)) => Arc::ptr_eq(a, b),
            (Self::LetValue(a), Self::LetValue(b)) => Arc::ptr_eq(a, b),
            (Self::Expression(a), Self::Expression(b)) => a == b,
            (Self::RowField(a), Self::RowField(b)) => Arc::ptr_eq(a, b),
            (Self::StageOutput(a), Self::StageOutput(b)) => Arc::ptr_eq(a, b),
            (Self::SelectItem(a), Self::SelectItem(b)) => a == b,
            (Self::GroupByItem(a), Self::GroupByItem(b)) => a == b,
            (Self::SelectedWindow(a), Self::SelectedWindow(b)) => Arc::ptr_eq(a, b),
            (Self::WindowOutput(a), Self::WindowOutput(b)) => Arc::ptr_eq(a, b),
            (Self::CollectRead(a), Self::CollectRead(b)) => Arc::ptr_eq(a, b),
            (Self::NestedCarry(a), Self::NestedCarry(b)) => Arc::ptr_eq(a, b),
            (Self::LetBinding(a), Self::LetBinding(b)) => a == b,
            (Self::LetOccurrence(a), Self::LetOccurrence(b)) => Arc::ptr_eq(a, b),
            (Self::JoinedWindowInput(a), Self::JoinedWindowInput(b)) => Arc::ptr_eq(a, b),
            (Self::ClauseDependency(a), Self::ClauseDependency(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

/// One DISTINCT ORDER proof: `(item, visible, targets)` when the key is
/// visible, `(item, proof)` when the visible row determines it.
#[derive(Clone)]
pub enum ProjectDistinctOrderProof {
    Visible(
        Arc<ProjectRelationOrderItem>,
        Vec<ProjectRetainedTarget>,
        Vec<ProjectRetainedTarget>,
    ),
    Determined(
        Arc<ProjectRelationOrderItem>,
        Arc<crate::_project::project_ir_relational_properties::ProjectIROutputDeterminationResult>,
    ),
}
impl ProjectDistinctOrderProof {
    /// `proof[0]`.
    pub fn item(&self) -> &Arc<ProjectRelationOrderItem> {
        match self {
            Self::Visible(item, ..) | Self::Determined(item, _) => item,
        }
    }
}
pyvalue::identity_eq!(ProjectDistinct);
impl ProjectDistinct {
    /// py: line 386 (with the `__post_init__` of line 402)
    pub fn new(
        ast: &Ast,
        owner: &Arc<ProjectDeclarationOccurrence>,
        clause: Id<pietto_ast::ast_nodes::DistinctClause>,
        root: ProjectFinalOutputRoot,
        fields: Vec<Arc<ProjectCompletedOutputField>>,
        types: Arc<crate::_project::module_resolution::ProjectTypeSourceResolutionSet>,
        ordering: Option<Arc<ProjectRelationOrdering>>,
        order_proofs: Vec<ProjectDistinctOrderProof>,
        input_domain: Arc<ProjectCompletedRowDomain>,
        global_input: bool,
    ) -> Arc<Self> {
        let equivalence = Arc::new(ProjectRowEquivalence::new(
            ast,
            fields.clone(),
            Arc::clone(&types),
        ));
        let definition = _derived_definition(owner);
        assert!(
            *derived!(ast, &definition, distinct_clause) == Some(clause)
                && equivalence.supported()
                && fields.len() == derived!(ast, &definition, select_items).len()
                && fields.iter().all(|item| Arc::ptr_eq(&item.owner, owner)),
            "ValueError: DISTINCT requires exact authored visible-row authority."
        );
        let base_entry = _root_base_entry(&root);
        _validate_projection_domain(owner, &base_entry, &root, &input_domain);
        assert!(
            fields
                .iter()
                .all(|item| _completed_field_source_is_rooted(&item.source, &root)),
            "ValueError: DISTINCT field sources must retain their exact root."
        );
        let order_clause = *derived!(ast, &definition, order_by_clause);
        assert!(
            order_clause.is_none() == ordering.is_none()
                && ordering.as_ref().is_none_or(|ordering| {
                    Arc::ptr_eq(&ordering.owner, owner)
                        && Some(ordering.clause) == order_clause
                        && ordering
                            .items
                            .iter()
                            .all(|item| _relation_order_source_is_rooted(item, &fields, &root))
                }),
            "ValueError: DISTINCT ORDER requires exact authored/source roots."
        );
        _validate_distinct_projection(ast, &root, &fields);
        assert!(
            global_input == _distinct_global_input(ast, &root, &input_domain),
            "ValueError: DISTINCT requires exact input cardinality evidence."
        );
        let distinct = Arc::new_cyclic(|weak| Self {
            origin: crate::_project::project_grain::ProjectDistinctGrainOrigin::new(
                weak.clone(),
                equivalence.supported(),
                global_input,
                || Arc::clone(&fields[0].identity.owner),
            ),
            uniqueness: Arc::new(ProjectDistinctFullRowUniqueness {
                distinct: weak.clone(),
                nulls_equal: true,
            }),
            owner: Arc::clone(owner),
            clause,
            root,
            fields,
            types,
            equivalence,
            ordering,
            order_proofs,
            input_domain,
            global_input,
        });
        _validate_distinct_order_proofs(ast, &distinct);
        distinct
    }
}

/// py: `_project/project_final_outputs.py:6550`
pub fn _distinct_global_input(
    ast: &Ast,
    root: &ProjectFinalOutputRoot,
    domain: &Arc<ProjectCompletedRowDomain>,
) -> bool {
    if _domain_is_global(
        ast,
        &ProjectPreservedRowDomainAuthority::ProjectCompletedRowDomain(Arc::clone(domain)),
    ) {
        return true;
    }
    let ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(root) = root else {
        return false;
    };
    if root.mode != ProjectJoinedAggregationMode::Absent {
        return false;
    }
    match &root.upstream_entry {
        ProjectConcreteEffectiveOutputEntry::ProjectCompletedEffectiveOutput(upstream) => upstream
            .limit
            .as_ref()
            .is_some_and(|limit| limit.row_count_upper_bound <= 1),
        ProjectConcreteEffectiveOutputEntry::ProjectExistingEffectiveOutput(upstream)
            if matches!(
                upstream.owner.definition,
                crate::py::DefinitionOrValuesRelationDefEtcab6652::Definition(
                    Definition::TableDef(_) | Definition::QueryDef(_)
                )
            ) =>
        {
            let bound = _relation_limit(ast, &upstream.owner);
            let operators = upstream
                .fragment
                .logical_stage
                .operators
                .iter()
                .filter(|operator| {
                    operator.kind
                        == crate::_project::project_ir_operators::ProjectIRLogicalOperatorKind::Limit
                        && Arc::ptr_eq(&operator.node, &upstream.fragment.root)
                })
                .count();
            matches!(bound, ProjectRelationLimitResult::ProjectRelationLimit(bound) if bound.row_count_upper_bound <= 1)
                && operators == 1
        }
        _ => false,
    }
}

/// py: `_project/project_final_outputs.py:6606`
pub fn _distinct_ordering(
    ast: &Ast,
    root: &ProjectFinalOutputRoot,
    fields: &[Arc<ProjectCompletedOutputField>],
    ordering: Option<&Arc<ProjectRelationOrdering>>,
) -> (
    Vec<ProjectDistinctOrderProof>,
    Option<Arc<ProjectNonConcreteRelationOrdering>>,
) {
    use crate::_project::project_ir_relational_properties::{
        ProjectIROutputDeterminationStatus, ProjectIROutputValueClass,
        ProjectIROutputValueClassSet, strictly_determines_output,
    };
    #[cfg(feature = "forge-counters")]
    pietto_semantic::forge_counters::hit("project_final_outputs._distinct_ordering");
    let Some(ordering) = ordering else {
        return (Vec::new(), None);
    };
    let mut visible: Vec<ProjectRetainedTarget> = Vec::new();
    for selected in fields {
        // A projected expression proves its result only, not its free inputs.
        let projected = match &selected.source {
            ProjectCompletedOutputSource::ProjectNoJoinScalarExpression(source) => {
                Some(source.expression)
            }
            ProjectCompletedOutputSource::ProjectConcreteJoinedNamespaceExpression(source) => {
                Some(source.expression)
            }
            _ => None,
        };
        if projected.is_some_and(|expression| {
            !matches!(expression, Expr::NameExpr(_) | Expr::DottedNameExpr(_))
        }) {
            continue;
        }
        if let Some(targets) =
            _distinct_source_targets(ast, _DistinctSource::Completed(&selected.source))
        {
            visible.extend(targets);
        }
    }
    let properties = match root {
        ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(root) => Some(
            root.window_stage
                .input_aggregation
                .input_filter
                .joined_semantics
                .property_bridge
                .relational(),
        ),
        ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(root) => match &root.upstream_entry {
            ProjectConcreteEffectiveOutputEntry::ProjectExistingEffectiveOutput(upstream) => {
                Some(Arc::clone(&upstream.properties))
            }
            _ => None,
        },
    };
    let value_class = |target: &ProjectRetainedTarget| -> Option<Arc<ProjectIROutputValueClass>> {
        let properties = properties.as_ref()?;
        let matches: Vec<_> = properties
            .value_classes
            .iter()
            .filter(|group| {
                group.members.iter().any(|member| match target {
                    ProjectRetainedTarget::EnvironmentField(field) => {
                        field.position == member.field_position
                    }
                    ProjectRetainedTarget::RowField(field) => Arc::ptr_eq(field, &member.evidence),
                    _ => false,
                })
            })
            .collect();
        match matches[..] {
            [group] => Some(Arc::clone(group)),
            _ => None,
        }
    };
    let mut proofs = Vec::new();
    for item in &ordering.items {
        let targets = _distinct_source_targets(ast, _DistinctSource::Order(&item.source));
        if let ProjectRelationOrderSource::ProjectModuleSelectFact(_) = &item.source {
            // An output that the key names is itself a value of the merged row.
            let output = targets.unwrap_or_default();
            let mut shown = visible.clone();
            shown.extend(
                (output.iter())
                    .filter(|target| !visible.iter().any(|value| target.is(value)))
                    .cloned(),
            );
            proofs.push(ProjectDistinctOrderProof::Visible(
                Arc::clone(item),
                shown,
                output,
            ));
            continue;
        }
        if let Some(targets) = &targets
            && targets
                .iter()
                .all(|target| visible.iter().any(|value| target.is(value)))
        {
            proofs.push(ProjectDistinctOrderProof::Visible(
                Arc::clone(item),
                visible.clone(),
                targets.clone(),
            ));
            continue;
        }
        if let (Some(properties), Some(targets)) = (&properties, &targets) {
            let seed_classes: Vec<_> = visible.iter().map(value_class).collect();
            let requested_classes: Option<Vec<_>> = targets.iter().map(value_class).collect();
            if let Some(requested_classes) = requested_classes {
                let index = &properties.fd_index;
                let restrict = |classes: &[Arc<ProjectIROutputValueClass>]| {
                    index
                        .universe
                        .iter()
                        .filter(|value| classes.iter().any(|item| Arc::ptr_eq(item, value)))
                        .cloned()
                        .collect::<Vec<_>>()
                };
                let seed: Vec<_> = seed_classes.into_iter().flatten().collect();
                let proof = strictly_determines_output(
                    index,
                    &ProjectIROutputValueClassSet::new(index, restrict(&seed)),
                    &ProjectIROutputValueClassSet::new(index, restrict(&requested_classes)),
                );
                if proof.status == ProjectIROutputDeterminationStatus::Proven {
                    proofs.push(ProjectDistinctOrderProof::Determined(
                        Arc::clone(item),
                        proof,
                    ));
                    continue;
                }
            }
        }
        let diagnostic = Arc::new(Diagnostic::new(
            "PIE-S2340",
            Severity::Error,
            "DISTINCT ORDER value is not proved determined by the complete visible row; selecting a hidden representative is unsupported.",
            _source_location(ast, item.expression),
            None,
        ));
        return (
            Vec::new(),
            Some(ProjectNonConcreteRelationOrdering::new(
                ast,
                Arc::clone(&ordering.owner),
                ordering.clause,
                ProjectRelationOrderingNonConcreteReason::DistinctOrderNotDetermined,
                ProjectRelationOrderingBlocker::Item(Arc::clone(item)),
                vec![diagnostic],
            )),
        );
    }
    (proofs, None)
}

/// py: `_project/project_final_outputs.py:6707`
pub fn _finish_completed_output(
    ast: &Ast,
    completion: &Arc<crate::_project::project_completion::ProjectCompletion>,
    owner: &Arc<ProjectDeclarationOccurrence>,
    base_entry: &crate::_project::project_completion::ProjectEffectiveOutputEntry,
    root: &ProjectFinalOutputRoot,
    fields: &[Arc<ProjectCompletedOutputField>],
    schema: &Arc<crate::_project::model::ProjectRowSchema>,
    row_domain: &Arc<ProjectCompletedRowDomain>,
    ordering: Option<&Arc<ProjectRelationOrdering>>,
    limit: Option<&Arc<super::ProjectRelationLimit>>,
    dependencies: &[Arc<crate::_project::project_completion::ProjectCompletionDependency>],
) -> crate::py::ProjectCompletedEffectiveOutputOrProjectEffectiveOutputCompletionTerminalEtc1461a2 {
    use crate::py::ProjectCompletedEffectiveOutputOrProjectEffectiveOutputCompletionTerminalEtc1461a2 as Finished;
    use ProjectEffectiveOutputCompletionTerminalReason as Reason;
    let sources: Vec<_> = fields
        .iter()
        .map(|selected| _selected_type_sources(ast, root, selected))
        .collect();
    let mut fields = fields.to_vec();
    if sources.iter().any(|parents| !parents.is_empty()) {
        // `dataclasses.replace(selected, type_sources=parents)`.
        fields = fields
            .iter()
            .zip(sources)
            .map(|(selected, parents)| {
                ProjectCompletedOutputField::new(
                    ast,
                    Arc::clone(&selected.owner),
                    Arc::clone(&selected.select_fact),
                    selected.selected_output_ordinal,
                    selected.item,
                    selected.output_name.clone(),
                    Arc::clone(&selected.identity),
                    selected.source.clone(),
                    parents,
                    Arc::clone(&selected.field),
                    selected.result_role,
                )
            })
            .collect();
    }
    let stop = |reason, blocker: ProjectCompletionBlocker, diagnostics: Vec<Arc<Diagnostic>>| {
        Finished::ProjectEffectiveOutputCompletionTerminal(match root {
            ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(result) => _terminal(
                base_entry,
                reason,
                blocker,
                diagnostics,
                Some(&crate::_project::project_joined_qualify::ProjectJoinedQualifyResult::ProjectConcreteJoinedQualify(Arc::clone(result))),
                None,
                None,
                None,
                None,
            ),
            ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(root) => _no_join_terminal(
                ast,
                &root.semantic_facts,
                base_entry,
                &root.upstream_entry,
                reason,
                blocker,
                diagnostics,
            ),
        })
    };
    let mut row_domain = Arc::clone(row_domain);
    if let Some(clause) = *derived!(ast, &_derived_definition(owner), distinct_clause) {
        _validate_distinct_projection(ast, root, &fields);
        let equivalence = Arc::new(ProjectRowEquivalence::new(
            ast,
            fields.clone(),
            Arc::clone(
                &completion
                    .plan
                    .attribution
                    ._authority
                    .type_source_resolutions,
            ),
        ));
        if !equivalence.supported() {
            let failure = Arc::new(ProjectDistinctUnsupported::new(
                ast,
                Arc::clone(&equivalence),
            ));
            let diagnostics = failure.diagnostics.clone();
            return stop(
                Reason::DistinctNonConcrete,
                ProjectCompletionBlocker::ProjectDistinctUnsupported(failure),
                diagnostics,
            );
        }
        let (order_proofs, order_failure) = _distinct_ordering(ast, root, &fields, ordering);
        if let Some(order_failure) = order_failure {
            let diagnostics = order_failure.diagnostics.clone();
            return stop(
                Reason::OrderNonConcrete,
                ProjectCompletionBlocker::ProjectNonConcreteRelationOrdering(order_failure),
                diagnostics,
            );
        }
        let global_input = _distinct_global_input(ast, root, &row_domain);
        let distinct = ProjectDistinct::new(
            ast,
            owner,
            clause,
            root.clone(),
            fields.clone(),
            Arc::clone(&equivalence.types),
            ordering.cloned(),
            order_proofs,
            row_domain,
            global_input,
        );
        row_domain = ProjectCompletedRowDomain::new(
            if distinct.global_input {
                ProjectCompletedRowDomainKind::Global
            } else {
                ProjectCompletedRowDomainKind::Distinct
            },
            Some(distinct),
            None,
            None,
            Vec::new(),
        );
    }
    Finished::ProjectCompletedEffectiveOutput(ProjectCompletedEffectiveOutput::new(
        ast,
        ProjectCompletedEffectiveOutput {
            owner: Arc::clone(owner),
            base_entry: base_entry.clone(),
            root: root.clone(),
            fields,
            schema: Arc::clone(schema),
            row_domain,
            ordering: ordering.cloned(),
            limit: limit.cloned(),
            dependencies: dependencies.to_vec(),
        },
    ))
}
