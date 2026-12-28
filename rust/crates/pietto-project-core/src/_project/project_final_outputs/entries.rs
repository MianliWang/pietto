//! Effective output entries and lookups in completion order.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::{
    _DerivedRelation, _completed_field_identity, _derived_definition, _limit_clause, _same_objects,
    _semantic_facts, _validate_completed_output_root, _validate_completion_overlay_membership, Arc,
    Ast, Definition, Diagnostic, ProjectCompletionDependency, ProjectDeclarationOccurrence,
    ProjectEffectiveOutputCompletionTerminal, ProjectEffectiveOutputEntry, ProjectNoJoinReplayRoot,
};

/// py: `_project/project_final_outputs.py:1755`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectFinalOutputRoot {
    ProjectConcreteJoinedQualify(
        Arc<crate::_project::project_joined_qualify::ProjectConcreteJoinedQualify>,
    ),
    ProjectConcreteNoJoinReplay(Arc<super::ProjectConcreteNoJoinReplay>),
}

/// py: `_project/project_final_outputs.py:1759`
pub struct ProjectCompletedEffectiveOutput {
    pub owner: Arc<ProjectDeclarationOccurrence>,
    pub base_entry: ProjectEffectiveOutputEntry,
    pub root: ProjectFinalOutputRoot,
    pub fields: Vec<Arc<super::ProjectCompletedOutputField>>,
    pub schema: Arc<crate::_project::model::ProjectRowSchema>,
    pub row_domain: Arc<super::ProjectCompletedRowDomain>,
    pub ordering: Option<Arc<super::ProjectRelationOrdering>>,
    pub limit: Option<Arc<super::ProjectRelationLimit>>,
    pub dependencies: Vec<Arc<ProjectCompletionDependency>>,
}
pyvalue::identity_eq!(ProjectCompletedEffectiveOutput);
impl ProjectCompletedEffectiveOutput {
    /// py: line 1759 (with the `__post_init__` of line 1780)
    pub fn new(ast: &Ast, output: Self) -> Arc<Self> {
        let definition = _derived_definition(&output.owner);
        assert!(
            Arc::ptr_eq(&output.base_entry.owner(), &output.owner)
                && !output.schema.is_unknown
                && _same_objects(&output.dependencies, &output.base_entry.dependencies()),
            "ValueError: Completed effective output requires exact base authority."
        );
        let items = derived!(ast, &definition, select_items);
        assert!(
            output.fields.len() == items.len()
                && output
                    .fields
                    .iter()
                    .zip(items)
                    .enumerate()
                    .all(|(ordinal, (field, item))| {
                        Arc::ptr_eq(&field.owner, &output.owner)
                            && usize::try_from(field.selected_output_ordinal) == Ok(ordinal)
                            && field.item == *item
                    }),
            "ValueError: Completed effective output must cover every select once."
        );
        assert!(
            output
                .schema
                .fields
                .keys()
                .eq(output.fields.iter().map(|field| &field.output_name))
                && output.fields.iter().all(|field| {
                    output
                        .schema
                        .fields
                        .get(&field.output_name)
                        .is_some_and(|member| Arc::ptr_eq(member, &field.field))
                }),
            "ValueError: Final schema must project the exact ordered field tuple."
        );
        assert!(
            derived!(ast, &definition, order_by_clause).is_none() == output.ordering.is_none()
                && output
                    .ordering
                    .as_ref()
                    .is_none_or(|ordering| Arc::ptr_eq(&ordering.owner, &output.owner)),
            "ValueError: Final relation ordering must match exact authorship."
        );
        assert!(
            _limit_clause(ast, &definition).is_none() == output.limit.is_none()
                && output
                    .limit
                    .as_ref()
                    .is_none_or(|limit| Arc::ptr_eq(&limit.owner, &output.owner)),
            "ValueError: Final relation limit must match exact authorship."
        );
        let output = Arc::new(output);
        _validate_completed_output_root(ast, &output);
        output
    }
}

/// py: `_project/project_final_outputs.py:1990`: one typed VALUES header
/// column, or one Unnest element field, as a canonical non-SELECT field.
#[derive(Debug)]
pub struct ProjectCompletedValuesOutputField {
    pub owner: Arc<ProjectDeclarationOccurrence>,
    pub source: crate::py::ProjectValuesColumnOrProjectUnnestColumn,
    pub output_name: String,
    pub identity: Arc<crate::_project::model::ProjectModuleRowFieldIdentity>,
    pub field: Arc<crate::_project::model::ProjectRowField>,
}
pyvalue::identity_eq!(ProjectCompletedValuesOutputField);
impl ProjectCompletedValuesOutputField {
    /// py: line 1990 (with the `__post_init__` of line 2000)
    pub fn new(
        owner: Arc<ProjectDeclarationOccurrence>,
        source: crate::py::ProjectValuesColumnOrProjectUnnestColumn,
    ) -> Arc<Self> {
        use crate::py::ProjectValuesColumnOrProjectUnnestColumn as Column;
        let (position, name, field) = match &source {
            Column::ProjectValuesColumn(column) => (column.position, &column.name, &column.field),
            Column::ProjectUnnestColumn(column) => (column.position, &column.name, &column.field),
        };
        let identity = _completed_field_identity(&owner, position, name);
        let (output_name, field) = (name.clone(), Arc::clone(field));
        Arc::new(Self {
            owner,
            source,
            output_name,
            identity,
            field,
        })
    }
    /// py: line 2014
    pub fn output_position(&self) -> i64 {
        match &self.source {
            crate::py::ProjectValuesColumnOrProjectUnnestColumn::ProjectValuesColumn(column) => {
                column.position
            }
            crate::py::ProjectValuesColumnOrProjectUnnestColumn::ProjectUnnestColumn(column) => {
                column.position
            }
        }
    }
    /// py: line 2018
    pub fn type_sources(
        &self,
    ) -> Vec<Arc<crate::_project::project_row_equivalence::ProjectRowEquivalenceField>> {
        Vec::new()
    }
    /// `f.source is column` for a VALUES/table-function or Unnest column.
    pub(super) fn is_source(&self, column: &_ValuesColumn<'_>) -> bool {
        use crate::py::ProjectValuesColumnOrProjectUnnestColumn as Column;
        match (&self.source, column) {
            (Column::ProjectValuesColumn(a), _ValuesColumn::Values(b)) => Arc::ptr_eq(a, b),
            (Column::ProjectUnnestColumn(a), _ValuesColumn::Unnest(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

/// One column of a VALUES, table-function or Unnest root.
pub(super) enum _ValuesColumn<'a> {
    Values(&'a Arc<crate::_project::project_values::ProjectValuesColumn>),
    Unnest(&'a Arc<crate::_project::project_unnest::ProjectUnnestColumn>),
}
impl _ValuesColumn<'_> {
    pub(super) fn source(&self) -> crate::py::ProjectValuesColumnOrProjectUnnestColumn {
        use crate::py::ProjectValuesColumnOrProjectUnnestColumn as Column;
        match self {
            Self::Values(column) => Column::ProjectValuesColumn(Arc::clone(column)),
            Self::Unnest(column) => Column::ProjectUnnestColumn(Arc::clone(column)),
        }
    }
    pub(super) fn field(&self) -> &Arc<crate::_project::model::ProjectRowField> {
        match self {
            Self::Values(column) => &column.field,
            Self::Unnest(column) => &column.field,
        }
    }
}

/// `root.columns`, `root.schema`, `root.diagnostics` and the definition of a
/// VALUES, table-function or Unnest root.
pub(super) fn _values_root(
    root: &crate::py::ProjectValuesRelationOrProjectTableFunctionRelationEtce9cafe,
) -> (
    Vec<_ValuesColumn<'_>>,
    Option<&Arc<crate::_project::model::ProjectRowSchema>>,
    &[Arc<Diagnostic>],
    crate::py::DefinitionOrValuesRelationDefEtcab6652,
) {
    use crate::py::DefinitionOrValuesRelationDefEtcab6652 as Occurrence;
    use crate::py::ProjectValuesRelationOrProjectTableFunctionRelationEtce9cafe as Root;
    match root {
        Root::ProjectValuesRelation(root) => (
            root.columns.iter().map(_ValuesColumn::Values).collect(),
            root.schema.as_ref(),
            &root.diagnostics,
            Occurrence::ValuesRelationDef(root.definition),
        ),
        Root::ProjectTableFunctionRelation(root) => (
            root.columns.iter().map(_ValuesColumn::Values).collect(),
            root.schema.as_ref(),
            &root.diagnostics,
            Occurrence::TableFunctionRelationDef(root.definition),
        ),
        Root::ProjectUnnestRelation(root) => (
            root.columns.iter().map(_ValuesColumn::Unnest).collect(),
            root.schema.as_ref(),
            &root.diagnostics,
            Occurrence::UnnestRelationDef(root.definition),
        ),
    }
}

/// py: `_project/project_final_outputs.py:2023`: VALUES, generated series or
/// Unnest element rows have no row identity of their own.
pub struct ProjectValuesGrainOrigin {
    pub witness: crate::py::ProjectValuesRelationOrProjectTableFunctionRelationEtce9cafe,
}
pyvalue::identity_eq!(ProjectValuesGrainOrigin);
impl crate::_project::project_grain::ProjectGrainOriginAuthority for ProjectValuesGrainOrigin {}

/// py: `_project/project_final_outputs.py:2354`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectConcreteEffectiveOutputEntry {
    ProjectExistingEffectiveOutput(
        Arc<crate::_project::project_completion::ProjectExistingEffectiveOutput>,
    ),
    ProjectCompletedEffectiveOutput(Arc<ProjectCompletedEffectiveOutput>),
    ProjectCompletedSetOutput(Arc<super::ProjectCompletedSetOutput>),
    ProjectCompletedValuesOutput(Arc<super::ProjectCompletedValuesOutput>),
}

/// py: `_project/project_final_outputs.py:2360`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectEffectiveOutputCompletionEntry {
    ProjectExistingEffectiveOutput(
        Arc<crate::_project::project_completion::ProjectExistingEffectiveOutput>,
    ),
    ProjectEffectiveOutputTerminal(
        Arc<crate::_project::project_completion::ProjectEffectiveOutputTerminal>,
    ),
    ProjectCompletedEffectiveOutput(Arc<ProjectCompletedEffectiveOutput>),
    ProjectCompletedSetOutput(Arc<super::ProjectCompletedSetOutput>),
    ProjectCompletedValuesOutput(Arc<super::ProjectCompletedValuesOutput>),
    ProjectEffectiveOutputCompletionTerminal(Arc<ProjectEffectiveOutputCompletionTerminal>),
}

/// py: `_project/project_final_outputs.py:2773`
pub struct ProjectCurrentJoinAdmission {
    pub completion: Arc<crate::_project::project_completion::ProjectCompletion>,
    pub region: Arc<crate::_project::project_current_joins::ProjectCurrentJoinRegion>,
    pub semantic_facts:
        Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleRelationSemanticFacts>,
    pub diagnostics: Vec<Arc<Diagnostic>>,
}
pyvalue::identity_eq!(ProjectCurrentJoinAdmission);
impl ProjectCurrentJoinAdmission {
    /// py: line 2781 (`__post_init__`). Exact owner-held temporary diagnostics retired by a
    /// successful JOIN region.
    pub fn new(
        ast: &Ast,
        completion: Arc<crate::_project::project_completion::ProjectCompletion>,
        region: Arc<crate::_project::project_current_joins::ProjectCurrentJoinRegion>,
    ) -> Arc<Self> {
        use pietto_ast::ast_nodes::AuthoredJoinKind as Kind;
        assert!(
            Arc::ptr_eq(
                &region.conditions.uses,
                &completion.verification.root.join_regions.uses
            ),
            "ValueError: JOIN admission retirement requires exact completed operation roots."
        );
        let facts = _semantic_facts(&completion, &region.ledger.owner);
        let definition = match _derived_definition(&facts.owner) {
            _DerivedRelation::TableDef(id) => Definition::TableDef(id),
            _DerivedRelation::QueryDef(id) => Definition::QueryDef(id),
        };
        assert!(
            facts.helper_diagnostics
                == pietto_semantic::_flat_relational_admission::syntax_diagnostics(
                    ast, definition, true, false,
                )
                && region.joins.iter().all(|join| {
                    matches!(
                        join.r#use.kind(ast),
                        Kind::Inner
                            | Kind::Left
                            | Kind::Cross
                            | Kind::Right
                            | Kind::Full
                            | Kind::Semi
                            | Kind::Anti
                    )
                }),
            "ValueError: JOIN retirement requires its exact syntax-availability producer."
        );
        let diagnostics = facts.helper_diagnostics.clone();
        Arc::new(Self {
            completion,
            region,
            semantic_facts: facts,
            diagnostics,
        })
    }
}

/// py: `_project/project_final_outputs.py:2816`
pub struct ProjectEffectiveOutputCompletion {
    pub base: Arc<crate::_project::project_completion::ProjectCompletion>,
    pub joined_qualifies: Arc<crate::_project::project_joined_qualify::ProjectJoinedQualifySet>,
    pub replay_roots: Vec<Arc<ProjectNoJoinReplayRoot>>,
    pub joined_route_stops: Vec<Arc<ProjectEffectiveOutputCompletionTerminal>>,
    pub owners: Vec<Arc<ProjectDeclarationOccurrence>>,
    pub dependencies: Vec<Arc<ProjectCompletionDependency>>,
    pub schedule: Vec<Arc<ProjectDeclarationOccurrence>>,
    pub entries: Vec<ProjectEffectiveOutputCompletionEntry>,
    pub current_regions: Vec<Arc<crate::_project::project_current_joins::ProjectCurrentJoinRegion>>,
    pub current_readiness: Vec<
        crate::py::ProjectConcreteJoinedRowSemanticsOrProjectNonConcreteJoinedRowSemanticsEtc7d2e43,
    >,
    pub current_tails: Vec<Arc<crate::_project::project_joined_qualify::ProjectJoinedQualifySet>>,
    pub condition_authority:
        Option<Arc<crate::_project::project_join_conditions::ProjectJoinConditionSet>>,
    pub operative_conditions:
        Option<crate::py::ProjectJoinConditionSetOrProjectJoinConditionCompletion>,
    pub input_scopes:
        Vec<Arc<crate::_project::project_current_join_inputs::ProjectCurrentJoinInputScope>>,
    pub allocation_events:
        Vec<crate::py::ProjectCurrentMaterializedInputOrProjectCurrentJoinRegion>,
    pub join_admissions: Vec<Arc<ProjectCurrentJoinAdmission>>,
}
pyvalue::identity_eq!(ProjectEffectiveOutputCompletion);
impl ProjectEffectiveOutputCompletion {
    /// py: line 2863 (`__post_init__`). `owners`, `dependencies` and `schedule` are the
    /// base's own (Python requires the identical tuples).
    pub fn new(
        ast: &Ast,
        base: Arc<crate::_project::project_completion::ProjectCompletion>,
        joined_qualifies: Arc<crate::_project::project_joined_qualify::ProjectJoinedQualifySet>,
        replay_roots: Vec<Arc<ProjectNoJoinReplayRoot>>,
        joined_route_stops: Vec<Arc<ProjectEffectiveOutputCompletionTerminal>>,
        entries: Vec<ProjectEffectiveOutputCompletionEntry>,
        current_regions: Vec<Arc<crate::_project::project_current_joins::ProjectCurrentJoinRegion>>,
        current_readiness: Vec<
            crate::py::ProjectConcreteJoinedRowSemanticsOrProjectNonConcreteJoinedRowSemanticsEtc7d2e43,
        >,
        current_tails: Vec<Arc<crate::_project::project_joined_qualify::ProjectJoinedQualifySet>>,
        condition_authority: Option<
            Arc<crate::_project::project_join_conditions::ProjectJoinConditionSet>,
        >,
        operative_conditions: Option<
            crate::py::ProjectJoinConditionSetOrProjectJoinConditionCompletion,
        >,
        input_scopes: Vec<
            Arc<crate::_project::project_current_join_inputs::ProjectCurrentJoinInputScope>,
        >,
        allocation_events: Vec<
            crate::py::ProjectCurrentMaterializedInputOrProjectCurrentJoinRegion,
        >,
    ) -> Arc<Self> {
        for (i, root) in replay_roots.iter().enumerate() {
            assert!(
                !replay_roots[..i]
                    .iter()
                    .any(|other| Arc::ptr_eq(other, root)),
                "ValueError: Completion overlay cannot repeat one replay root."
            );
        }
        assert!(
            joined_route_stops
                .iter()
                .all(|stop| { entries.iter().any(|entry| entry.is_base(&stop.base_entry)) }),
            "ValueError: A joined-route stop must keep its exact base entry."
        );
        assert!(
            Arc::ptr_eq(
                &joined_qualifies
                    .window_set
                    .aggregation_set
                    .filter_set
                    .completion,
                &base
            ),
            "ValueError: Completion overlay must retain exact Slice-7 authority."
        );
        assert!(
            entries.len() == base.owners.len()
                && entries
                    .iter()
                    .zip(&base.entries)
                    .zip(&base.owners)
                    .all(|((entry, base_entry), owner)| {
                        Arc::ptr_eq(&entry.owner(), owner)
                            && match entry {
                                ProjectEffectiveOutputCompletionEntry::ProjectExistingEffectiveOutput(_)
                                | ProjectEffectiveOutputCompletionEntry::ProjectEffectiveOutputTerminal(_) => {
                                    entry.is_base(base_entry)
                                }
                                _ => entry.base_entry() == *base_entry,
                            }
                    }),
            "ValueError: Completion overlay requires one exact entry per owner."
        );
        let join_admissions = current_regions
            .iter()
            .map(|region| {
                ProjectCurrentJoinAdmission::new(ast, Arc::clone(&base), Arc::clone(region))
            })
            .collect();
        let overlay = Self {
            owners: base.owners.clone(),
            dependencies: base.dependencies.clone(),
            schedule: base.schedule.clone(),
            base,
            joined_qualifies,
            replay_roots,
            joined_route_stops,
            entries,
            current_regions,
            current_readiness,
            current_tails,
            condition_authority,
            operative_conditions,
            input_scopes,
            allocation_events,
            join_admissions,
        };
        _validate_completion_overlay_membership(&overlay);
        Arc::new(overlay)
    }
    /// py: line 2945
    pub fn find_owner(
        &self,
        owner: &Arc<ProjectDeclarationOccurrence>,
    ) -> Vec<ProjectEffectiveOutputCompletionEntry> {
        self.entries
            .iter()
            .filter(|entry| Arc::ptr_eq(&entry.owner(), owner))
            .cloned()
            .collect()
    }
}

impl ProjectEffectiveOutputEntry {
    /// `entry.owner`.
    #[must_use]
    pub fn owner(&self) -> Arc<ProjectDeclarationOccurrence> {
        match self {
            Self::ProjectExistingEffectiveOutput(item) => Arc::clone(&item.owner),
            Self::ProjectEffectiveOutputTerminal(item) => Arc::clone(&item.owner),
        }
    }
    /// `entry.dependencies`.
    #[must_use]
    pub fn dependencies(&self) -> Vec<Arc<ProjectCompletionDependency>> {
        match self {
            Self::ProjectExistingEffectiveOutput(item) => item.dependencies.clone(),
            Self::ProjectEffectiveOutputTerminal(item) => item.dependencies.clone(),
        }
    }
}

impl ProjectEffectiveOutputCompletionEntry {
    /// `entry.owner`.
    #[must_use]
    pub fn owner(&self) -> Arc<ProjectDeclarationOccurrence> {
        match self {
            Self::ProjectExistingEffectiveOutput(item) => Arc::clone(&item.owner),
            Self::ProjectEffectiveOutputTerminal(item) => Arc::clone(&item.owner),
            Self::ProjectCompletedEffectiveOutput(item) => Arc::clone(&item.owner),
            Self::ProjectCompletedSetOutput(item) => item.owner(),
            Self::ProjectCompletedValuesOutput(item) => item.owner(),
            Self::ProjectEffectiveOutputCompletionTerminal(item) => Arc::clone(&item.owner),
        }
    }
    /// The entry as a concrete producer (`ProjectExistingEffectiveOutput`, a completed SELECT,
    /// set or VALUES output), else `None`.
    #[must_use]
    pub fn concrete(&self) -> Option<ProjectConcreteEffectiveOutputEntry> {
        use ProjectConcreteEffectiveOutputEntry as C;
        match self {
            Self::ProjectExistingEffectiveOutput(item) => {
                Some(C::ProjectExistingEffectiveOutput(Arc::clone(item)))
            }
            Self::ProjectCompletedEffectiveOutput(item) => {
                Some(C::ProjectCompletedEffectiveOutput(Arc::clone(item)))
            }
            Self::ProjectCompletedSetOutput(item) => {
                Some(C::ProjectCompletedSetOutput(Arc::clone(item)))
            }
            Self::ProjectCompletedValuesOutput(item) => {
                Some(C::ProjectCompletedValuesOutput(Arc::clone(item)))
            }
            Self::ProjectEffectiveOutputTerminal(_)
            | Self::ProjectEffectiveOutputCompletionTerminal(_) => None,
        }
    }
    /// `self is base` for a base-ledger entry.
    #[must_use]
    pub fn is_base(&self, base: &ProjectEffectiveOutputEntry) -> bool {
        match (self, base) {
            (
                Self::ProjectExistingEffectiveOutput(a),
                ProjectEffectiveOutputEntry::ProjectExistingEffectiveOutput(b),
            ) => Arc::ptr_eq(a, b),
            (
                Self::ProjectEffectiveOutputTerminal(a),
                ProjectEffectiveOutputEntry::ProjectEffectiveOutputTerminal(b),
            ) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
    /// The entry itself for a base entry, else its `base_entry`.
    #[must_use]
    pub fn base_entry(&self) -> ProjectEffectiveOutputEntry {
        match self {
            Self::ProjectExistingEffectiveOutput(item) => {
                ProjectEffectiveOutputEntry::ProjectExistingEffectiveOutput(Arc::clone(item))
            }
            Self::ProjectEffectiveOutputTerminal(item) => {
                ProjectEffectiveOutputEntry::ProjectEffectiveOutputTerminal(Arc::clone(item))
            }
            Self::ProjectCompletedEffectiveOutput(item) => item.base_entry.clone(),
            Self::ProjectCompletedSetOutput(item) => item.base_entry(),
            Self::ProjectCompletedValuesOutput(item) => {
                ProjectEffectiveOutputEntry::ProjectEffectiveOutputTerminal(Arc::clone(
                    &item.base_entry,
                ))
            }
            Self::ProjectEffectiveOutputCompletionTerminal(item) => item.base_entry.clone(),
        }
    }
}

impl ProjectConcreteEffectiveOutputEntry {
    /// `entry.owner`.
    #[must_use]
    pub fn owner(&self) -> Arc<ProjectDeclarationOccurrence> {
        match self {
            Self::ProjectExistingEffectiveOutput(item) => Arc::clone(&item.owner),
            Self::ProjectCompletedEffectiveOutput(item) => Arc::clone(&item.owner),
            Self::ProjectCompletedSetOutput(item) => item.owner(),
            Self::ProjectCompletedValuesOutput(item) => item.owner(),
        }
    }
    /// The same entry as a member of the completion union.
    #[must_use]
    pub fn completion_entry(&self) -> ProjectEffectiveOutputCompletionEntry {
        use ProjectEffectiveOutputCompletionEntry as E;
        match self {
            Self::ProjectExistingEffectiveOutput(entry) => {
                E::ProjectExistingEffectiveOutput(Arc::clone(entry))
            }
            Self::ProjectCompletedEffectiveOutput(entry) => {
                E::ProjectCompletedEffectiveOutput(Arc::clone(entry))
            }
            Self::ProjectCompletedSetOutput(entry) => {
                E::ProjectCompletedSetOutput(Arc::clone(entry))
            }
            Self::ProjectCompletedValuesOutput(entry) => {
                E::ProjectCompletedValuesOutput(Arc::clone(entry))
            }
        }
    }
    /// `self is entry` across the two unions.
    #[must_use]
    pub fn is_completion_entry(&self, entry: &ProjectEffectiveOutputCompletionEntry) -> bool {
        use ProjectEffectiveOutputCompletionEntry as E;
        match (self, entry) {
            (Self::ProjectExistingEffectiveOutput(a), E::ProjectExistingEffectiveOutput(b)) => {
                Arc::ptr_eq(a, b)
            }
            (Self::ProjectCompletedEffectiveOutput(a), E::ProjectCompletedEffectiveOutput(b)) => {
                Arc::ptr_eq(a, b)
            }
            (Self::ProjectCompletedSetOutput(a), E::ProjectCompletedSetOutput(b)) => {
                Arc::ptr_eq(a, b)
            }
            (Self::ProjectCompletedValuesOutput(a), E::ProjectCompletedValuesOutput(b)) => {
                Arc::ptr_eq(a, b)
            }
            _ => false,
        }
    }
}
