//! Mirror of `pietto._project.project_joined_row_filter` (`src/pietto/_project/project_joined_row_filter.py`, 549 lines; Pietto 191f0eed).
//!
//! Private Phase-63 joined WHERE analysis and preservation authority.
//! `raise ValueError(msg)` on an invariant is `panic!("ValueError: msg")`.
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

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use pietto_ast::ast_nodes::{Ast, Definition, Expr, Id, WhereClause};
use pietto_diag::errors::{Diagnostic, Severity};
use pietto_semantic::semantic::aggregates::{
    contains_semantic_aggregate, invalid_context_diagnostic,
};
use pietto_semantic::semantic::expressions::TypeMap;
use pietto_semantic::semantic::join_rows::{Answer, UseSet};
use pietto_semantic::semantic::predicate_checks::_check_bool_expression;

use crate::_project::project_completion::{
    ProjectCompletion, ProjectEffectiveOutputEntry, ProjectEffectiveOutputTerminal,
    ProjectEffectiveOutputTerminalReason, ProjectJoinedCompletionReadiness,
};
use crate::_project::project_ir_properties::ProjectIRPropertyAvailability;
use crate::_project::project_ir_relational_properties::ProjectIRRelationalRowOutput;
use crate::_project::project_joined_row_semantics::{
    ProjectConcreteJoinedRowSemantics, ProjectJoinedRowFieldSemantics,
    ProjectJoinedRowPropertyBridge, ProjectJoinedRowSemanticsResult,
};
use crate::_project::project_scalar_namespaces::{
    ProjectConcreteJoinedNamespaceExpression, ProjectJoinedNamespaceExpressionResult,
    ProjectJoinedScalarNamespace, analyze_project_joined_namespace_expression,
};
use crate::py::{DefinitionOrValuesRelationDefEtcab6652 as OccDef, TableDefOrQueryDef};

type Joined = Arc<ProjectConcreteJoinedRowSemantics>;
type Terminal = Arc<ProjectEffectiveOutputTerminal>;

fn _has_error(diagnostics: &[Arc<Diagnostic>]) -> bool {
    diagnostics
        .iter()
        .any(|diagnostic| diagnostic.severity == Severity::Error)
}

fn _same_joined(a: Option<&Joined>, b: Option<&Joined>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

/// py: `_project/project_joined_row_filter.py:40`
///
/// Whether one concrete joined row has an authored WHERE stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectJoinedRowFilterKind {
    /// `ABSENT`
    Absent,
    /// `AUTHORED_WHERE`
    AuthoredWhere,
}
impl ProjectJoinedRowFilterKind {
    pub const ALL: &'static [Self] = &[Self::Absent, Self::AuthoredWhere];
    pub fn value(self) -> &'static str {
        match self {
            Self::Absent => "absent",
            Self::AuthoredWhere => "authored_where",
        }
    }
}
impl PartialOrd for ProjectJoinedRowFilterKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectJoinedRowFilterKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_joined_row_filter.py:47`
///
/// Target-neutral runtime SQL predicate outcomes, not Pietto nullability.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ProjectSQLPredicateTruth {
    /// `TRUE`
    True,
    /// `FALSE`
    False,
    /// `UNKNOWN`
    Unknown,
}
impl ProjectSQLPredicateTruth {
    pub const ALL: &'static [Self] = &[Self::True, Self::False, Self::Unknown];
    pub fn value(self) -> &'static str {
        match self {
            Self::True => "true",
            Self::False => "false",
            Self::Unknown => "unknown",
        }
    }
}

/// py: `_project/project_joined_row_filter.py:56`
///
/// One declarative SQL truth-to-row-retention rule without execution.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectJoinedRowRetentionEffect {
    pub truth: ProjectSQLPredicateTruth,
    pub retain_row: bool,
}
impl ProjectJoinedRowRetentionEffect {
    /// py: line 62
    pub fn __post_init__(&self) {
        if self.retain_row != (self.truth == ProjectSQLPredicateTruth::True) {
            panic!("ValueError: Only SQL TRUE retains a filtered row.");
        }
    }
}

/// py: `_project/project_joined_row_filter.py:72`
pub static _SQL_ROW_RETENTION_EFFECTS: LazyLock<Vec<Arc<ProjectJoinedRowRetentionEffect>>> =
    LazyLock::new(|| {
        [
            (ProjectSQLPredicateTruth::True, true),
            (ProjectSQLPredicateTruth::False, false),
            (ProjectSQLPredicateTruth::Unknown, false),
        ]
        .into_iter()
        .map(|(truth, retain_row)| {
            let effect = ProjectJoinedRowRetentionEffect { truth, retain_row };
            effect.__post_init__();
            Arc::new(effect)
        })
        .collect()
    });

/// py: `_project/project_joined_row_filter.py:88`
///
/// The exact duplicate-preserving input relation semantics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectJoinedRowMultiplicity {
    /// `BAG`
    Bag,
}
impl ProjectJoinedRowMultiplicity {
    pub const ALL: &'static [Self] = &[Self::Bag];
    pub fn value(self) -> &'static str {
        match self {
            Self::Bag => "bag",
        }
    }
}
impl PartialOrd for ProjectJoinedRowMultiplicity {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectJoinedRowMultiplicity {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_joined_row_filter.py:95`
///
/// Reference-only preservation premises over the exact Slice-6 input.
pub struct ProjectJoinedRowFilterPreservationWitness {
    pub joined_semantics: Joined,
    pub input_property_bridge: Arc<ProjectJoinedRowPropertyBridge>,
    pub multiplicity: ProjectJoinedRowMultiplicity,
}
impl PartialEq for ProjectJoinedRowFilterPreservationWitness {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectJoinedRowFilterPreservationWitness {}
impl std::hash::Hash for ProjectJoinedRowFilterPreservationWitness {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectJoinedRowFilterPreservationWitness {
    /// py: line 109 (`__post_init__`)
    pub fn new(joined_semantics: Joined) -> Arc<Self> {
        let bridge = joined_semantics.property_bridge.clone();
        let output =
            ProjectIRRelationalRowOutput::ProjectIRJoinRowOutput(joined_semantics.final_output());
        if !bridge.relational().output.is(&output)
            || bridge.ordering().availability != ProjectIRPropertyAvailability::Unknown
        {
            panic!("ValueError: Filter preservation requires exact joined properties.");
        }
        Arc::new(Self {
            joined_semantics,
            input_property_bridge: bridge,
            multiplicity: ProjectJoinedRowMultiplicity::Bag,
        })
    }
    /// py: line 121
    pub fn fields(&self) -> Vec<Arc<ProjectJoinedRowFieldSemantics>> {
        self.joined_semantics.fields.clone()
    }
}

/// py: `_project/project_joined_row_filter.py:125`
pub fn _admitted_joined_semantics(
    completion: &Arc<ProjectCompletion>,
    entry: &Terminal,
    current: Option<&Joined>,
) -> Joined {
    if !completion.entries.iter().any(|retained| {
        matches!(retained, ProjectEffectiveOutputEntry::ProjectEffectiveOutputTerminal(item) if Arc::ptr_eq(item, entry))
    }) {
        panic!("ValueError: Joined filtering requires exact ledger membership.");
    }
    if let Some(current) = current {
        let source = current.row_source();
        if !Arc::ptr_eq(&source.base_verification, &completion.verification)
            || !Arc::ptr_eq(
                &current.namespaces.binding_environment.ledger.owner,
                &entry.owner,
            )
            || entry.cycle_blocker.is_some()
            || !completion
                .schedule
                .iter()
                .any(|owner| Arc::ptr_eq(owner, &entry.owner))
        {
            panic!("ValueError: Current filtering requires exact scheduled row-source authority.");
        }
        return current.clone();
    }
    match (&entry.reason, &entry.joined_completion) {
        (
            ProjectEffectiveOutputTerminalReason::JoinedTailPending,
            Some(ProjectJoinedCompletionReadiness::ProjectJoinedRowSemanticsResult(
                ProjectJoinedRowSemanticsResult::ProjectConcreteJoinedRowSemantics(joined),
            )),
        ) => joined.clone(),
        _ => panic!("ValueError: Joined filtering requires exact joined-tail readiness."),
    }
}

/// `entry` is joined-tail ready (`build_project_joined_row_filters`' selection).
fn _joined_tail(entry: &ProjectEffectiveOutputEntry) -> Option<&Terminal> {
    match entry {
        ProjectEffectiveOutputEntry::ProjectEffectiveOutputTerminal(item)
            if item.reason == ProjectEffectiveOutputTerminalReason::JoinedTailPending
                && matches!(
                    item.joined_completion,
                    Some(
                        ProjectJoinedCompletionReadiness::ProjectJoinedRowSemanticsResult(
                            ProjectJoinedRowSemanticsResult::ProjectConcreteJoinedRowSemantics(_)
                        )
                    )
                ) =>
        {
            Some(item)
        }
        _ => None,
    }
}

/// py: `_project/project_joined_row_filter.py:160`
pub fn _definition(entry: &Terminal) -> TableDefOrQueryDef {
    match entry.owner.definition {
        OccDef::Definition(Definition::TableDef(id)) => TableDefOrQueryDef::TableDef(id),
        OccDef::Definition(Definition::QueryDef(id)) => TableDefOrQueryDef::QueryDef(id),
        _ => panic!("TypeError: Joined filtering requires a table or query owner."),
    }
}

fn _where_clause(ast: &Ast, definition: &TableDefOrQueryDef) -> Option<Id<WhereClause>> {
    match *definition {
        TableDefOrQueryDef::TableDef(id) => ast.get(id).where_clause,
        TableDefOrQueryDef::QueryDef(id) => ast.get(id).where_clause,
    }
}

fn _bool_diagnostic(ast: &Ast, expression: Expr, value_types: &TypeMap) -> Option<Arc<Diagnostic>> {
    _check_bool_expression(
        ast,
        expression,
        "where clause",
        value_types,
        None,
        true,
        None,
        None,
    )
}

/// py: `_project/project_joined_row_filter.py:170`
///
/// One closed absent or known-Bool joined row-filter result.
pub struct ProjectConcreteJoinedRowFilter {
    pub completion: Arc<ProjectCompletion>,
    pub entry: Terminal,
    pub current_semantics: Option<Joined>,
    pub kind: ProjectJoinedRowFilterKind,
    pub namespace: Arc<ProjectJoinedScalarNamespace>,
    pub where_clause: Option<Id<WhereClause>>,
    pub expression_analysis: Option<Arc<ProjectConcreteJoinedNamespaceExpression>>,
    pub preservation: Arc<ProjectJoinedRowFilterPreservationWitness>,
    pub diagnostics: Vec<Arc<Diagnostic>>,
    pub retention_effects: Vec<Arc<ProjectJoinedRowRetentionEffect>>,
    /// The refused WHERE this filter stands in for (`refused_where_twin`),
    /// which the later stages analyse past for their diagnostics only.
    pub refused: Option<Arc<ProjectNonConcreteJoinedRowFilter>>,
    pub joined_semantics: Joined,
    pub fields: Vec<Arc<ProjectJoinedRowFieldSemantics>>,
    /// What its WHERE can be, by the inputs that are NULL-extended and those that may be.
    pub(crate) where_answers: Mutex<HashMap<(UseSet, UseSet), Arc<Answer>>>,
}
impl PartialEq for ProjectConcreteJoinedRowFilter {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectConcreteJoinedRowFilter {}
impl std::hash::Hash for ProjectConcreteJoinedRowFilter {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectConcreteJoinedRowFilter {
    /// py: line 211 (`__post_init__`)
    pub fn new(
        ast: &Ast,
        completion: Arc<ProjectCompletion>,
        entry: Terminal,
        current_semantics: Option<Joined>,
        kind: ProjectJoinedRowFilterKind,
        namespace: Arc<ProjectJoinedScalarNamespace>,
        where_clause: Option<Id<WhereClause>>,
        expression_analysis: Option<Arc<ProjectConcreteJoinedNamespaceExpression>>,
        preservation: Arc<ProjectJoinedRowFilterPreservationWitness>,
        diagnostics: Vec<Arc<Diagnostic>>,
        retention_effects: Vec<Arc<ProjectJoinedRowRetentionEffect>>,
    ) -> Arc<Self> {
        Self::new_refused(
            ast,
            completion,
            entry,
            current_semantics,
            kind,
            namespace,
            where_clause,
            expression_analysis,
            preservation,
            diagnostics,
            retention_effects,
            None,
        )
    }
    /// py: line 211 (`__post_init__`), with the `refused` WHERE a twin
    /// stands in for.
    fn new_refused(
        ast: &Ast,
        completion: Arc<ProjectCompletion>,
        entry: Terminal,
        current_semantics: Option<Joined>,
        kind: ProjectJoinedRowFilterKind,
        namespace: Arc<ProjectJoinedScalarNamespace>,
        where_clause: Option<Id<WhereClause>>,
        expression_analysis: Option<Arc<ProjectConcreteJoinedNamespaceExpression>>,
        preservation: Arc<ProjectJoinedRowFilterPreservationWitness>,
        diagnostics: Vec<Arc<Diagnostic>>,
        retention_effects: Vec<Arc<ProjectJoinedRowRetentionEffect>>,
        refused: Option<Arc<ProjectNonConcreteJoinedRowFilter>>,
    ) -> Arc<Self> {
        let joined = _admitted_joined_semantics(&completion, &entry, current_semantics.as_ref());
        let definition = _definition(&entry);
        if !Arc::ptr_eq(&namespace, &joined.post_let)
            || !Arc::ptr_eq(&preservation.joined_semantics, &joined)
        {
            panic!("ValueError: Concrete filter requires exact Slice-6 input authority.");
        }
        if _has_error(&diagnostics) {
            panic!("ValueError: Concrete joined filtering forbids blocking diagnostics.");
        }
        let authored = _where_clause(ast, &definition);
        if refused.as_ref().is_some_and(|refused| {
            kind != ProjectJoinedRowFilterKind::Absent
                || refused.entry != entry
                || !Arc::ptr_eq(&refused.joined_semantics, &joined)
                || Some(refused.where_clause) != authored
        }) {
            panic!("ValueError: A WHERE twin stands in for its exact refused WHERE.");
        }
        match kind {
            ProjectJoinedRowFilterKind::Absent => {
                if (authored.is_some() && refused.is_none())
                    || where_clause.is_some()
                    || expression_analysis.is_some()
                    || !diagnostics.is_empty()
                    || !retention_effects.is_empty()
                {
                    panic!("ValueError: Absent filtering cannot manufacture a predicate.");
                }
            }
            ProjectJoinedRowFilterKind::AuthoredWhere => {
                let valid = match (where_clause, &expression_analysis) {
                    (Some(clause), Some(analysis)) => {
                        let expression = ast.get(clause).expression;
                        authored == Some(clause)
                            && Arc::ptr_eq(&analysis.namespace, &namespace)
                            && analysis.expression == expression
                            && analysis.diagnostics == diagnostics
                            && retention_effects == *_SQL_ROW_RETENTION_EFFECTS
                            && _bool_diagnostic(ast, expression, &analysis.value_types).is_none()
                    }
                    _ => false,
                };
                if !valid {
                    panic!(
                        "ValueError: Authored filtering requires one exact known-Bool predicate."
                    );
                }
            }
        }
        Arc::new(Self {
            fields: joined.fields.clone(),
            joined_semantics: joined,
            completion,
            entry,
            current_semantics,
            kind,
            namespace,
            where_clause,
            expression_analysis,
            preservation,
            diagnostics,
            retention_effects,
            refused,
            where_answers: Mutex::default(),
        })
    }
}

/// py: `_project/project_joined_row_filter.py:264`
///
/// Closed Slice-8 blocker families.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectJoinedRowFilterNonConcreteReason {
    /// `NAMESPACE_EXPRESSION_NON_CONCRETE`
    NamespaceExpressionNonConcrete,
    /// `INVALID_PREDICATE_CONTEXT`
    InvalidPredicateContext,
    /// `KNOWN_NON_BOOL_PREDICATE`
    KnownNonBoolPredicate,
}
impl ProjectJoinedRowFilterNonConcreteReason {
    pub const ALL: &'static [Self] = &[
        Self::NamespaceExpressionNonConcrete,
        Self::InvalidPredicateContext,
        Self::KnownNonBoolPredicate,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::NamespaceExpressionNonConcrete => "namespace_expression_non_concrete",
            Self::InvalidPredicateContext => "invalid_predicate_context",
            Self::KnownNonBoolPredicate => "known_non_bool_predicate",
        }
    }
}
impl PartialOrd for ProjectJoinedRowFilterNonConcreteReason {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectJoinedRowFilterNonConcreteReason {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_joined_row_filter.py:273`
///
/// One exact predicate blocker with no concrete post-filter authority.
pub struct ProjectNonConcreteJoinedRowFilter {
    pub completion: Arc<ProjectCompletion>,
    pub entry: Terminal,
    pub current_semantics: Option<Joined>,
    pub namespace: Arc<ProjectJoinedScalarNamespace>,
    pub where_clause: Id<WhereClause>,
    pub expression_analysis: ProjectJoinedNamespaceExpressionResult,
    pub reason: ProjectJoinedRowFilterNonConcreteReason,
    pub diagnostics: Vec<Arc<Diagnostic>>,
    pub joined_semantics: Joined,
    pub post_filter: (),
    pub preservation: (),
    pub fields: Vec<Arc<ProjectJoinedRowFieldSemantics>>,
}
impl PartialEq for ProjectNonConcreteJoinedRowFilter {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectNonConcreteJoinedRowFilter {}
impl std::hash::Hash for ProjectNonConcreteJoinedRowFilter {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectNonConcreteJoinedRowFilter {
    /// py: line 311 (`__post_init__`). The reason/diagnostics re-derivation
    /// (aggregate and Bool checks rebuilt and compared) is not ported: the
    /// builder makes exactly them.
    pub fn new(
        ast: &Ast,
        completion: Arc<ProjectCompletion>,
        entry: Terminal,
        current_semantics: Option<Joined>,
        namespace: Arc<ProjectJoinedScalarNamespace>,
        where_clause: Id<WhereClause>,
        expression_analysis: ProjectJoinedNamespaceExpressionResult,
        reason: ProjectJoinedRowFilterNonConcreteReason,
        diagnostics: Vec<Arc<Diagnostic>>,
    ) -> Arc<Self> {
        let joined = _admitted_joined_semantics(&completion, &entry, current_semantics.as_ref());
        let definition = _definition(&entry);
        let (analysis_namespace, analysis_expression) = match &expression_analysis {
            ProjectJoinedNamespaceExpressionResult::ProjectConcreteJoinedNamespaceExpression(
                item,
            ) => (&item.namespace, item.expression),
            ProjectJoinedNamespaceExpressionResult::ProjectNonConcreteJoinedNamespaceExpression(
                item,
            ) => (&item.namespace, item.expression),
        };
        if !Arc::ptr_eq(&namespace, &joined.post_let)
            || _where_clause(ast, &definition) != Some(where_clause)
            || !Arc::ptr_eq(analysis_namespace, &namespace)
            || analysis_expression != ast.get(where_clause).expression
        {
            panic!("ValueError: Filter blocker requires exact authored input evidence.");
        }
        Arc::new(Self {
            joined_semantics: joined,
            completion,
            entry,
            current_semantics,
            namespace,
            where_clause,
            expression_analysis,
            reason,
            diagnostics,
            post_filter: (),
            preservation: (),
            fields: Vec::new(),
        })
    }
}

/// py: `_project/project_joined_row_filter.py:382`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectJoinedRowFilterResult {
    ProjectConcreteJoinedRowFilter(Arc<ProjectConcreteJoinedRowFilter>),
    ProjectNonConcreteJoinedRowFilter(Arc<ProjectNonConcreteJoinedRowFilter>),
}
impl ProjectJoinedRowFilterResult {
    /// `(result.completion, result.entry, result.current_semantics)`.
    fn roots(&self) -> (&Arc<ProjectCompletion>, &Terminal, Option<&Joined>) {
        match self {
            Self::ProjectConcreteJoinedRowFilter(item) => (
                &item.completion,
                &item.entry,
                item.current_semantics.as_ref(),
            ),
            Self::ProjectNonConcreteJoinedRowFilter(item) => (
                &item.completion,
                &item.entry,
                item.current_semantics.as_ref(),
            ),
        }
    }
}

/// py: `refused_where_twin`: the filter of the joined rows that a refused
/// WHERE would filter, which the later stages analyse for their own
/// diagnostics, as a single file checks the rest of a relation whose WHERE
/// has an error. It retains the refused WHERE, which emits nothing: its
/// relation stays refused.
pub fn refused_where_twin(
    ast: &Ast,
    refused: &Arc<ProjectNonConcreteJoinedRowFilter>,
) -> Arc<ProjectConcreteJoinedRowFilter> {
    let joined = refused.joined_semantics.clone();
    ProjectConcreteJoinedRowFilter::new_refused(
        ast,
        refused.completion.clone(),
        refused.entry.clone(),
        Some(joined.clone()),
        ProjectJoinedRowFilterKind::Absent,
        refused.namespace.clone(),
        None,
        None,
        ProjectJoinedRowFilterPreservationWitness::new(joined),
        Vec::new(),
        Vec::new(),
        Some(refused.clone()),
    )
}

/// py: `_project/project_joined_row_filter.py:387`
///
/// Analyze WHERE only for one exact joined-tail ledger entry.
pub fn build_project_joined_row_filter(
    ast: &mut Ast,
    completion: &Arc<ProjectCompletion>,
    entry: &Terminal,
    current_semantics: Option<&Joined>,
) -> ProjectJoinedRowFilterResult {
    let _frames = pietto_semantic::semantic::expressions::PythonFrames::enter(1); // py: itself
    let joined = _admitted_joined_semantics(completion, entry, current_semantics);
    let definition = _definition(entry);
    let current = current_semantics.cloned();
    let Some(where_clause) = _where_clause(ast, &definition) else {
        return ProjectJoinedRowFilterResult::ProjectConcreteJoinedRowFilter(
            ProjectConcreteJoinedRowFilter::new(
                ast,
                completion.clone(),
                entry.clone(),
                current,
                ProjectJoinedRowFilterKind::Absent,
                joined.post_let.clone(),
                None,
                None,
                ProjectJoinedRowFilterPreservationWitness::new(joined.clone()),
                Vec::new(),
                Vec::new(),
            ),
        );
    };
    let expression = ast.get(where_clause).expression;
    let facts = completion.plan.semantic_facts.find_owner(&entry.owner);
    let read_types = (facts.len() == 1).then(|| facts[0].scalar_read_types(ast));
    let analysis = analyze_project_joined_namespace_expression(
        ast,
        &joined.post_let,
        expression,
        read_types.as_ref(),
    );
    let ast: &Ast = ast;
    let analysis_diagnostics = match &analysis {
        ProjectJoinedNamespaceExpressionResult::ProjectConcreteJoinedNamespaceExpression(item) => {
            item.diagnostics.clone()
        }
        ProjectJoinedNamespaceExpressionResult::ProjectNonConcreteJoinedNamespaceExpression(
            item,
        ) => item.diagnostics.clone(),
    };
    let blocker = |reason, diagnostics| {
        ProjectJoinedRowFilterResult::ProjectNonConcreteJoinedRowFilter(
            ProjectNonConcreteJoinedRowFilter::new(
                ast,
                completion.clone(),
                entry.clone(),
                current.clone(),
                joined.post_let.clone(),
                where_clause,
                analysis.clone(),
                reason,
                diagnostics,
            ),
        )
    };
    if contains_semantic_aggregate(ast, expression) {
        let mut diagnostics = vec![invalid_context_diagnostic(ast, expression, "where clause")];
        diagnostics.extend(analysis_diagnostics);
        return blocker(
            ProjectJoinedRowFilterNonConcreteReason::InvalidPredicateContext,
            diagnostics,
        );
    }
    let concrete = match &analysis {
        ProjectJoinedNamespaceExpressionResult::ProjectNonConcreteJoinedNamespaceExpression(_) => {
            return blocker(
                ProjectJoinedRowFilterNonConcreteReason::NamespaceExpressionNonConcrete,
                analysis_diagnostics,
            );
        }
        ProjectJoinedNamespaceExpressionResult::ProjectConcreteJoinedNamespaceExpression(item) => {
            item.clone()
        }
    };
    if let Some(bool_diagnostic) = _bool_diagnostic(ast, expression, &concrete.value_types) {
        let mut diagnostics = analysis_diagnostics;
        diagnostics.push(bool_diagnostic);
        return blocker(
            ProjectJoinedRowFilterNonConcreteReason::KnownNonBoolPredicate,
            diagnostics,
        );
    }
    ProjectJoinedRowFilterResult::ProjectConcreteJoinedRowFilter(
        ProjectConcreteJoinedRowFilter::new(
            ast,
            completion.clone(),
            entry.clone(),
            current,
            ProjectJoinedRowFilterKind::AuthoredWhere,
            joined.post_let.clone(),
            Some(where_clause),
            Some(concrete),
            ProjectJoinedRowFilterPreservationWitness::new(joined.clone()),
            analysis_diagnostics,
            _SQL_ROW_RETENTION_EFFECTS.clone(),
        ),
    )
}

/// py: `_project/project_joined_row_filter.py:479`
///
/// Canonical-ledger-ordered Slice-8 results for one completion snapshot.
pub struct ProjectJoinedRowFilterSet {
    pub completion: Arc<ProjectCompletion>,
    pub results: Vec<ProjectJoinedRowFilterResult>,
    pub current_semantics: Option<Joined>,
}
impl PartialEq for ProjectJoinedRowFilterSet {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectJoinedRowFilterSet {}
impl std::hash::Hash for ProjectJoinedRowFilterSet {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectJoinedRowFilterSet {
    /// py: line 488 (`__post_init__`)
    pub fn new(
        completion: Arc<ProjectCompletion>,
        results: Vec<ProjectJoinedRowFilterResult>,
        current_semantics: Option<Joined>,
    ) -> Arc<Self> {
        let expected: Vec<&Terminal> = match &current_semantics {
            None => completion.entries.iter().filter_map(_joined_tail).collect(),
            Some(current) => {
                let owner = &current.namespaces.binding_environment.ledger.owner;
                let expected: Vec<&Terminal> = completion
                    .entries
                    .iter()
                    .filter_map(|entry| match entry {
                        ProjectEffectiveOutputEntry::ProjectEffectiveOutputTerminal(item)
                            if Arc::ptr_eq(&item.owner, owner) =>
                        {
                            Some(item)
                        }
                        _ => None,
                    })
                    .collect();
                if expected.len() != 1 {
                    panic!("ValueError: Current filter scope requires one exact owner entry.");
                }
                _admitted_joined_semantics(&completion, expected[0], Some(current));
                expected
            }
        };
        if results.len() != expected.len()
            || results.iter().zip(&expected).any(|(result, entry)| {
                let (result_completion, result_entry, result_current) = result.roots();
                !Arc::ptr_eq(result_completion, &completion)
                    || !Arc::ptr_eq(result_entry, entry)
                    || !_same_joined(result_current, current_semantics.as_ref())
            })
        {
            panic!("ValueError: Joined filter results must retain canonical ledger order.");
        }
        Arc::new(Self {
            completion,
            results,
            current_semantics,
        })
    }
}

/// py: `_project/project_joined_row_filter.py:530`
///
/// Build exactly one Slice-8 result per eligible canonical ledger entry.
pub fn build_project_joined_row_filters(
    ast: &mut Ast,
    completion: &Arc<ProjectCompletion>,
) -> Arc<ProjectJoinedRowFilterSet> {
    let _frames = pietto_semantic::semantic::expressions::PythonFrames::enter(1); // py: itself
    let entries: Vec<Terminal> = completion
        .entries
        .iter()
        .filter_map(_joined_tail)
        .cloned()
        .collect();
    let results = entries
        .iter()
        .map(|entry| build_project_joined_row_filter(ast, completion, entry, None))
        .collect();
    ProjectJoinedRowFilterSet::new(completion.clone(), results, None)
}
