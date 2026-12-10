//! Mirror of `pietto._project.project_set_operations` (`src/pietto/_project/project_set_operations.py`, 336 lines; Pietto 191f0eed).
//!
//! Private set-operation evidence over exact completed visible operand
//! fields. Constructors follow `project_unnest`'s convention.

use std::sync::Arc;

use pietto_ast::ast_nodes::{
    Ast, Definition, Id, SetOperationKind, SetOperationQuantifier, SetRelationDef,
};
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};

use crate::_project::model::{ProjectResolvedType, ProjectRowFieldNullability};
use crate::_project::module_catalog::ProjectDeclarationOccurrence;
use crate::_project::module_relation_resolution::ProjectResolvedSetOperand;
use crate::_project::project_completion::{
    ProjectCompletion, ProjectCompletionDependency, ProjectEffectiveOutputEntry,
};
use crate::_project::project_current_join_inputs::ProjectCurrentInputAuthority;
use crate::_project::project_final_outputs::{
    ProjectEffectiveJoinInputAuthority, ProjectEffectiveOutputCompletionEntry,
};
use crate::_project::project_row_equivalence::{
    ProjectRowEquivalenceField, ProjectRowEquivalenceInput, compatible_row_types, selected_field,
};
use crate::py::DefinitionOrValuesRelationDefEtcab6652 as OccurrenceDefinition;
use crate::py::ProjectCompletedOutputFieldOrProjectRowEquivalenceInput as Selected;
use crate::py::ProjectResolvedModuleRelationReferenceOrProjectRelationBindingOccurrenceEtc16094c as DependencyEvidence;

/// py: `_project/project_set_operations.py:34`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectSetFailureReason {
    /// `QUANTIFIER_REQUIRED`
    QuantifierRequired,
    /// `OPERAND_ARITY`
    OperandArity,
    /// `INPUT_UNAVAILABLE`
    InputUnavailable,
    /// `WIDTH_MISMATCH`
    WidthMismatch,
    /// `TYPE_MISMATCH`
    TypeMismatch,
    /// `EQUIVALENCE_UNSUPPORTED`
    EquivalenceUnsupported,
}
impl ProjectSetFailureReason {
    pub const ALL: &'static [Self] = &[
        Self::QuantifierRequired,
        Self::OperandArity,
        Self::InputUnavailable,
        Self::WidthMismatch,
        Self::TypeMismatch,
        Self::EquivalenceUnsupported,
    ];
    #[must_use]
    pub fn value(self) -> &'static str {
        match self {
            Self::QuantifierRequired => "quantifier_required",
            Self::OperandArity => "operand_arity",
            Self::InputUnavailable => "input_unavailable",
            Self::WidthMismatch => "width_mismatch",
            Self::TypeMismatch => "type_mismatch",
            Self::EquivalenceUnsupported => "equivalence_unsupported",
        }
    }
}
impl PartialOrd for ProjectSetFailureReason {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectSetFailureReason {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_set_operations.py:43`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectSetMultiplicityLaw {
    /// `UNION_ALL`
    UnionAll,
    /// `UNION_DISTINCT`
    UnionDistinct,
    /// `INTERSECT_ALL`
    IntersectAll,
    /// `INTERSECT_DISTINCT`
    IntersectDistinct,
    /// `EXCEPT_ALL`
    ExceptAll,
    /// `EXCEPT_DISTINCT`
    ExceptDistinct,
}
impl ProjectSetMultiplicityLaw {
    pub const ALL: &'static [Self] = &[
        Self::UnionAll,
        Self::UnionDistinct,
        Self::IntersectAll,
        Self::IntersectDistinct,
        Self::ExceptAll,
        Self::ExceptDistinct,
    ];
    #[must_use]
    pub fn value(self) -> &'static str {
        match self {
            Self::UnionAll => "union_all",
            Self::UnionDistinct => "union_distinct",
            Self::IntersectAll => "intersect_all",
            Self::IntersectDistinct => "intersect_distinct",
            Self::ExceptAll => "except_all",
            Self::ExceptDistinct => "except_distinct",
        }
    }
    /// `ProjectSetMultiplicityLaw(f"{kind.value}_{quantifier.value}")`.
    #[must_use]
    pub fn of(kind: SetOperationKind, quantifier: SetOperationQuantifier) -> Self {
        use SetOperationKind as K;
        use SetOperationQuantifier as Q;
        match (kind, quantifier) {
            (K::Union, Q::All) => Self::UnionAll,
            (K::Union, Q::Distinct) => Self::UnionDistinct,
            (K::Intersect, Q::All) => Self::IntersectAll,
            (K::Intersect, Q::Distinct) => Self::IntersectDistinct,
            (K::Except, Q::All) => Self::ExceptAll,
            (K::Except, Q::Distinct) => Self::ExceptDistinct,
        }
    }
}
impl PartialOrd for ProjectSetMultiplicityLaw {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectSetMultiplicityLaw {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// The set body of a set owner (`owner.definition`, an exact `SetRelationDef`).
fn set_definition(owner: &ProjectDeclarationOccurrence) -> Option<Id<SetRelationDef>> {
    match owner.definition {
        OccurrenceDefinition::Definition(Definition::SetRelationDef(set)) => Some(set),
        _ => None,
    }
}

/// py: `_project/project_set_operations.py:53`
pub struct ProjectSetInputScope {
    pub completion: Arc<ProjectCompletion>,
    pub base_entry: ProjectEffectiveOutputEntry,
    pub available: Vec<ProjectEffectiveOutputCompletionEntry>,
    pub references: Vec<Arc<ProjectResolvedSetOperand>>,
}
impl PartialEq for ProjectSetInputScope {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSetInputScope {}
impl std::hash::Hash for ProjectSetInputScope {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectSetInputScope {
    /// py: line 59
    ///
    /// # Panics
    /// When the scope is not its completion's exact dependency-first
    /// available prefix (Python's `ValueError`).
    #[must_use]
    pub fn new(
        ast: &Ast,
        completion: Arc<ProjectCompletion>,
        base_entry: ProjectEffectiveOutputEntry,
        available: Vec<ProjectEffectiveOutputCompletionEntry>,
    ) -> Self {
        #[cfg(feature = "forge-counters")]
        pietto_semantic::forge_counters::hit("ProjectSetInputScope.__post_init__");
        let owner = base_entry.owner();
        let set = set_definition(&owner);
        assert!(
            set.is_some() && completion.entries.contains(&base_entry),
            "ValueError: Set scope requires its exact completion owner."
        );
        let topology = &completion.topology;
        assert!(
            !topology
                .blocked_owners
                .iter()
                .any(|item| Arc::ptr_eq(&owner, item)),
            "ValueError: Cyclic set scope cannot be constructed."
        );
        let mut prefix: Vec<Arc<ProjectDeclarationOccurrence>> = topology.blocked_owners.clone();
        for predecessor in &completion.schedule {
            if Arc::ptr_eq(predecessor, &owner) {
                break;
            }
            prefix.push(Arc::clone(predecessor));
        }
        assert!(
            available.len() == prefix.len()
                && available
                    .iter()
                    .zip(&prefix)
                    .all(|(entry, expected)| Arc::ptr_eq(&entry.owner(), expected)),
            "ValueError: Set scope requires the exact dependency-first available prefix."
        );
        for entry in &available {
            let retained = completion.find_owner(&entry.owner());
            let base = entry.base_entry();
            assert!(
                retained.len() == 1 && retained[0] == base,
                "ValueError: Set scope cannot retain a foreign producer entry."
            );
        }
        let references: Vec<Arc<ProjectResolvedSetOperand>> = topology
            .set_operands
            .iter()
            .filter(|item| Arc::ptr_eq(&item.reference.owner, &owner))
            .cloned()
            .collect();
        let set = set.expect("a set owner");
        assert!(
            references.len() == ast.get(ast.get(set).body).operands.len(),
            "ValueError: Set scope must retain every exact operand occurrence."
        );
        Self {
            completion,
            base_entry,
            available,
            references,
        }
    }
}

/// py: `_project/project_set_operations.py:126`
pub struct ProjectSetOperandUse {
    pub scope: Arc<ProjectSetInputScope>,
    pub resolution: Arc<ProjectResolvedSetOperand>,
    pub dependency: Arc<ProjectCompletionDependency>,
    pub authority: Arc<ProjectEffectiveJoinInputAuthority>,
    pub fields: Vec<Arc<ProjectRowEquivalenceField>>,
}
impl PartialEq for ProjectSetOperandUse {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSetOperandUse {}
impl std::hash::Hash for ProjectSetOperandUse {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectSetOperandUse {
    /// py: line 133
    ///
    /// # Panics
    /// When the use lost its exact operand, dependency or entry authority
    /// (Python's `ValueError`).
    #[must_use]
    pub fn new(
        ast: &Ast,
        scope: Arc<ProjectSetInputScope>,
        resolution: Arc<ProjectResolvedSetOperand>,
        dependency: Arc<ProjectCompletionDependency>,
        authority: Arc<ProjectEffectiveJoinInputAuthority>,
    ) -> Self {
        #[cfg(feature = "forge-counters")]
        pietto_semantic::forge_counters::hit("ProjectSetOperandUse.__post_init__");
        let reference = &resolution.reference;
        let evidence_is_resolution = matches!(
            &dependency.evidence,
            DependencyEvidence::ProjectResolvedSetOperand(item) if Arc::ptr_eq(item, &resolution)
        );
        let exact = scope
            .references
            .iter()
            .any(|item| Arc::ptr_eq(item, &resolution))
            && scope
                .base_entry
                .dependencies()
                .iter()
                .any(|item| Arc::ptr_eq(item, &dependency))
            && evidence_is_resolution
            && resolution
                .target_symbol()
                .as_ref()
                .is_some_and(|target| Arc::ptr_eq(&authority.owner, &target.target_occurrence))
            && Arc::ptr_eq(&authority.completion, &scope.completion)
            && scope
                .available
                .iter()
                .any(|entry| authority.entry.is_completion_entry(entry))
            && dependency.dependency_ordinal == reference.operand_ordinal;
        assert!(
            exact,
            "ValueError: Set use lost exact operand/dependency/current-entry authority."
        );
        let input_authority = ProjectCurrentInputAuthority::ProjectEffectiveJoinInputAuthority(
            Arc::clone(&authority),
        );
        input_authority.validate();
        let types = Arc::clone(
            &scope
                .completion
                .plan
                .attribution
                ._authority
                .type_source_resolutions,
        );
        let width = input_authority.field_parts().len();
        let fields = (0..width)
            .map(|position| {
                let position = i64::try_from(position).expect("a field position");
                Arc::new(ProjectRowEquivalenceField::new(
                    ast,
                    Selected::ProjectRowEquivalenceInput(Arc::new(
                        ProjectRowEquivalenceInput::new(input_authority.clone(), position),
                    )),
                    Arc::clone(&types),
                ))
            })
            .collect();
        Self {
            scope,
            resolution,
            dependency,
            authority,
            fields,
        }
    }
}

/// py: `_project/project_set_operations.py:174`: original positional SET
/// nullability law over a complete operand vector.
///
/// # Panics
/// When `states` is empty (Python's `ValueError`).
#[must_use]
pub fn resolved_set_nullability(
    kind: SetOperationKind,
    states: &[ProjectRowFieldNullability],
) -> ProjectRowFieldNullability {
    assert!(
        !states.is_empty(),
        "ValueError: Set nullability requires complete exact operand states."
    );
    if kind == SetOperationKind::Except {
        states[0]
    } else if (kind == SetOperationKind::Intersect
        && states.contains(&ProjectRowFieldNullability::NonNull))
        || states
            .iter()
            .all(|state| *state == ProjectRowFieldNullability::NonNull)
    {
        ProjectRowFieldNullability::NonNull
    } else if states.contains(&ProjectRowFieldNullability::Unknown) {
        ProjectRowFieldNullability::Unknown
    } else {
        ProjectRowFieldNullability::Nullable
    }
}

/// py: `_project/project_set_operations.py:199`
pub struct ProjectSetColumn {
    pub uses: Vec<Arc<ProjectSetOperandUse>>,
    pub position: i64,
    pub kind: SetOperationKind,
    pub inputs: Vec<Arc<ProjectRowEquivalenceField>>,
    pub nullability: ProjectRowFieldNullability,
    pub resolved_type: Arc<ProjectResolvedType>,
}
impl PartialEq for ProjectSetColumn {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSetColumn {}
impl std::hash::Hash for ProjectSetColumn {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectSetColumn {
    /// py: line 207
    ///
    /// # Panics
    /// When the uses do not all have a compatible field at `position`
    /// (Python's `ValueError`).
    #[must_use]
    pub fn new(
        uses: Vec<Arc<ProjectSetOperandUse>>,
        position: i64,
        kind: SetOperationKind,
    ) -> Self {
        #[cfg(feature = "forge-counters")]
        pietto_semantic::forge_counters::hit("ProjectSetColumn.__post_init__");
        let index = usize::try_from(position).ok();
        let index = index
            .filter(|index| !uses.is_empty() && uses.iter().all(|item| *index < item.fields.len()))
            .expect("ValueError: Set column requires a complete positional field map.");
        let inputs: Vec<Arc<ProjectRowEquivalenceField>> = uses
            .iter()
            .map(|item| Arc::clone(&item.fields[index]))
            .collect();
        assert!(
            inputs
                .iter()
                .all(|item| compatible_row_types(&inputs[0], item)),
            "ValueError: Set column requires exact compatible type evidence."
        );
        let states: Vec<ProjectRowFieldNullability> = inputs
            .iter()
            .map(|item| selected_field(&item.selected).nullability)
            .collect();
        let nullability = resolved_set_nullability(kind, &states);
        // A copy of its inputs' exact type, nested descriptor included
        // (D-S04-3); a fresh record keeps flat observation bytes unchanged.
        let resolved_type = Arc::new((*selected_field(&inputs[0].selected).resolved_type).clone());
        Self {
            uses,
            position,
            kind,
            inputs,
            nullability,
            resolved_type,
        }
    }

    /// py: line 228
    #[must_use]
    pub fn membership_sources(
        &self,
    ) -> Vec<(Arc<ProjectSetOperandUse>, Arc<ProjectRowEquivalenceField>)> {
        assert_eq!(
            self.uses.len(),
            self.inputs.len(),
            "zip() arguments differ in length"
        );
        self.uses
            .iter()
            .cloned()
            .zip(self.inputs.iter().cloned())
            .collect()
    }

    /// py: line 234
    #[must_use]
    pub fn value_sources(
        &self,
    ) -> Vec<(Arc<ProjectSetOperandUse>, Arc<ProjectRowEquivalenceField>)> {
        let mut sources = self.membership_sources();
        if self.kind == SetOperationKind::Except {
            sources.truncate(1);
        }
        sources
    }
}

/// py: `_project/project_set_operations.py:242`
pub struct ProjectSetOperation {
    pub scope: Arc<ProjectSetInputScope>,
    pub uses: Vec<Arc<ProjectSetOperandUse>>,
    pub columns: Vec<Arc<ProjectSetColumn>>,
    pub owner: Arc<ProjectDeclarationOccurrence>,
    pub multiplicity: ProjectSetMultiplicityLaw,
    pub requires_equivalence: bool,
    pub full_row_unique: bool,
}
impl PartialEq for ProjectSetOperation {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSetOperation {}
impl std::hash::Hash for ProjectSetOperation {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectSetOperation {
    /// py: line 251
    ///
    /// # Panics
    /// When the uses are not the scope's operands in order with explicit
    /// quantifier, equal widths and the needed capability (Python's
    /// `TypeError`/`ValueError`).
    #[must_use]
    pub fn new(
        ast: &Ast,
        scope: Arc<ProjectSetInputScope>,
        uses: Vec<Arc<ProjectSetOperandUse>>,
    ) -> Self {
        #[cfg(feature = "forge-counters")]
        pietto_semantic::forge_counters::hit("ProjectSetOperation.__post_init__");
        let owner = scope.base_entry.owner();
        let set =
            set_definition(&owner).expect("TypeError: Set operation requires an exact set body.");
        let body = ast.get(ast.get(set).body);
        let quantifier = body
            .quantifier
            .filter(|_| body.operands.len() >= 2 && uses.len() == body.operands.len())
            .expect("ValueError: Set operation requires explicit quantifier and complete arity.");
        assert!(
            uses.len() == scope.references.len()
                && uses
                    .iter()
                    .zip(&scope.references)
                    .all(|(item, resolution)| {
                        Arc::ptr_eq(&item.scope, &scope)
                            && Arc::ptr_eq(&item.resolution, resolution)
                    }),
            "ValueError: Set operation cannot reorder or deduplicate operand uses."
        );
        let width = uses[0].fields.len();
        assert!(
            uses.iter().all(|item| item.fields.len() == width),
            "ValueError: Set operation requires equal concrete widths."
        );
        let requires = resolved_requires_equivalence(body.kind, Some(quantifier));
        assert!(
            !requires
                || uses
                    .iter()
                    .all(|item| item.fields.iter().all(|field| field.reason.is_none())),
            "ValueError: Set operation lacks required row-equivalence capability."
        );
        let columns = (0..width)
            .map(|position| {
                Arc::new(ProjectSetColumn::new(
                    uses.clone(),
                    i64::try_from(position).expect("a column position"),
                    body.kind,
                ))
            })
            .collect();
        Self {
            multiplicity: ProjectSetMultiplicityLaw::of(body.kind, quantifier),
            requires_equivalence: requires,
            full_row_unique: quantifier == SetOperationQuantifier::Distinct,
            scope,
            uses,
            columns,
            owner,
        }
    }
}

/// py: `_project/project_set_operations.py:301`
pub struct ProjectSetFailure {
    pub scope: Arc<ProjectSetInputScope>,
    pub reason: ProjectSetFailureReason,
    pub blockers: Vec<ProjectSetBlocker>,
    pub diagnostics: Vec<Arc<Diagnostic>>,
}

/// `ProjectSetFailure.blockers`: Python's `tuple[object, ...]`, closed over what
/// `_complete_set_output` stops on.
#[derive(Clone)]
pub enum ProjectSetBlocker {
    /// A resolution issue of the set relation's own name.
    Issue(Arc<crate::_project::module_relation_resolution::ProjectModuleRelationResolutionIssue>),
    /// A body without ALL/DISTINCT or with fewer than two operands.
    Body(Id<pietto_ast::ast_nodes::SetOperationBody>),
    /// An operand whose name does not resolve or that has no exact available entry.
    Operand(Arc<ProjectResolvedSetOperand>),
    /// An operand relation's non-concrete entry.
    Entry(ProjectEffectiveOutputCompletionEntry),
    Use(Arc<ProjectSetOperandUse>),
    Field(Arc<ProjectRowEquivalenceField>),
}
impl PartialEq for ProjectSetFailure {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSetFailure {}
impl std::hash::Hash for ProjectSetFailure {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_set_operations.py:308`
///
/// # Panics
/// When the scope's owner is not a set relation (Python's `assert`).
#[must_use]
pub fn set_diagnostic(
    ast: &Ast,
    scope: &ProjectSetInputScope,
    code: &str,
    message: &str,
    position: Option<usize>,
) -> Arc<Diagnostic> {
    let set = set_definition(&scope.base_entry.owner()).expect("a set relation");
    let body = ast.get(ast.get(set).body);
    let span = match position {
        None => &body.operator_span,
        Some(position) => &ast.get(body.operands[position]).span,
    };
    Arc::new(Diagnostic::new(
        code,
        Severity::Error,
        message,
        Arc::new(SourceLocation::new(
            span.path.as_deref().cloned(),
            i64::from(span.line),
            i64::from(span.column),
            Some(i64::from(span.end_line)),
            Some(i64::from(span.end_column)),
        )),
        None,
    ))
}

/// py: `_project/project_set_operations.py:332`
#[must_use]
pub fn resolved_requires_equivalence(
    kind: SetOperationKind,
    quantifier: Option<SetOperationQuantifier>,
) -> bool {
    kind != SetOperationKind::Union || quantifier == Some(SetOperationQuantifier::Distinct)
}
