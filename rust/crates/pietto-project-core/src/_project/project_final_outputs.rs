//! Mirror of `pietto._project.project_final_outputs` (`src/pietto/_project/project_final_outputs.py`, 8895 lines; Pietto 191f0eed).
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

use crate::_project::module_catalog::ProjectDeclarationOccurrence;
use crate::_project::project_completion::{
    ProjectCompletionDependency, ProjectEffectiveOutputEntry,
};
use crate::_project::project_joined_aggregation::{
    ProjectJoinedAggregationMode, ProjectJoinedAnyGroupKey,
};
use crate::_project::project_row_equivalence::ProjectRowEquivalence;
use crate::_project::row_expression_type_facts::{
    is_nested_relation_field, nested_distinct_diagnostic, nested_reference_diagnostic,
    project_row_field_to_semantic_value_type, scalar_field_reference_leaves,
};
use crate::py::DefinitionOrValuesRelationDefEtcab6652;
use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Ast, Definition, Expr, Id, LimitClause, SelectItem, WindowExpr};
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};
use pietto_semantic::py::LiteralExprOrParameterRefExpr;
use pietto_semantic::semantic::model::{ValueType, ValueTypeKind};
use pietto_semantic::semantic::premises::Relied;
use pietto_semantic::semantic::relation_limits::{
    _INVALID_LIMIT_MESSAGE, MAX_RELATION_LIMIT, resolved_limit,
};
use pietto_semantic::semantic::set_operations::conversion;
use pietto_semantic::semantic::window_input_analysis::{
    WindowInputBinding, WindowInputOriginKind, WindowInputScope,
};
use std::sync::Arc;

/// `definition.<field>` of a table or query definition (`_DerivedRelation`).
macro_rules! derived {
    ($ast:expr, $definition:expr, $field:ident) => {
        match $definition {
            $crate::_project::project_final_outputs::_DerivedRelation::TableDef(id) => {
                &$ast.get(*id).$field
            }
            $crate::_project::project_final_outputs::_DerivedRelation::QueryDef(id) => {
                &$ast.get(*id).$field
            }
        }
    };
}

// py: line 362 `_CONCRETE_COMPUTATIONS` is the `_ConcreteComputation`
// variants of `WindowComputationAnalysisOrAggregateWindowComputationEtc306895`.

/// py: `_project/project_final_outputs.py:366`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum _DerivedRelation {
    TableDef(Id<pietto_ast::ast_nodes::TableDef>),
    QueryDef(Id<pietto_ast::ast_nodes::QueryDef>),
}

/// py: `_project/project_final_outputs.py:370`
pub struct ProjectDistinctFullRowUniqueness {
    /// Weak: the DISTINCT owns this witness (Python's reference cycle).
    pub distinct: std::sync::Weak<ProjectDistinct>,
    pub nulls_equal: bool,
}
pyvalue::identity_eq!(ProjectDistinctFullRowUniqueness);
impl ProjectDistinctFullRowUniqueness {
    /// py: line 377
    pub fn fields(&self) -> Vec<Arc<ProjectCompletedOutputField>> {
        self.distinct().fields.clone()
    }
    /// py: line 381
    pub fn equivalence(&self) -> Arc<ProjectRowEquivalence> {
        Arc::clone(&self.distinct().equivalence)
    }
    /// `self.distinct` (alive while its DISTINCT is).
    pub fn distinct(&self) -> Arc<ProjectDistinct> {
        self.distinct
            .upgrade()
            .expect("a DISTINCT uniqueness witness outlived its DISTINCT")
    }
}

mod distinct;
pub use distinct::{
    _distinct_global_input, _distinct_ordering, _finish_completed_output, ProjectDistinct,
    ProjectDistinctOrderProof, ProjectRetainedTarget,
};

/// The exact base entry of a completed projection root (DISTINCT's check).
fn _root_base_entry(root: &ProjectFinalOutputRoot) -> ProjectEffectiveOutputEntry {
    match root {
        ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(root) => {
            ProjectEffectiveOutputEntry::ProjectEffectiveOutputTerminal(Arc::clone(
                &root.window_stage.input_aggregation.input_filter.entry,
            ))
        }
        ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(root) => root.base_entry.clone(),
    }
}

/// py: `_project/project_final_outputs.py:457`
pub struct ProjectDistinctUnsupported {
    pub equivalence: Arc<ProjectRowEquivalence>,
    pub diagnostics: Vec<Arc<Diagnostic>>,
}
pyvalue::identity_eq!(ProjectDistinctUnsupported);
impl ProjectDistinctUnsupported {
    /// py: line 457 (with the `__post_init__` of line 463)
    pub fn new(ast: &Ast, equivalence: Arc<ProjectRowEquivalence>) -> Self {
        assert!(
            !equivalence.supported(),
            "ValueError: Unsupported DISTINCT requires unsupported field evidence."
        );
        let mut diagnostics = Vec::new();
        for evidence in &equivalence.evidence {
            let Some(reason) = evidence.reason else {
                continue;
            };
            let crate::py::ProjectCompletedOutputFieldOrProjectRowEquivalenceInput::ProjectCompletedOutputField(selected) = &evidence.selected else {
                panic!("TypeError: SELECT DISTINCT diagnostics require selected field evidence.");
            };
            let expression = ast.get(selected.item).expression;
            if is_nested_relation_field(Some(&selected.field)) {
                // A collected relation has no equality (PIE-S2805), and its
                // type has no public name.
                diagnostics.push(match expression {
                    Expr::CollectRelationExpr(collect) => nested_distinct_diagnostic(ast, collect),
                    _ => nested_reference_diagnostic(
                        ast,
                        expression,
                        &_table_or_query(&_derived_definition(&selected.owner)),
                        None,
                        selected.owner.let_position.is_some(),
                    ),
                });
                continue;
            }
            diagnostics.push(Arc::new(Diagnostic::new(
                "PIE-S2339",
                Severity::Error,
                format!(
                    "DISTINCT field '{}' of type '{}' has unsupported row equivalence: {}.",
                    selected.output_name,
                    selected.field.resolved_type.name,
                    reason.value()
                ),
                _source_location(ast, expression),
                None,
            )));
        }
        Self {
            equivalence,
            diagnostics,
        }
    }
}

/// `_DerivedRelation` as the shared `TableDef | QueryDef` union.
fn _table_or_query(definition: &_DerivedRelation) -> crate::py::TableDefOrQueryDef {
    match *definition {
        _DerivedRelation::TableDef(id) => crate::py::TableDefOrQueryDef::TableDef(id),
        _DerivedRelation::QueryDef(id) => crate::py::TableDefOrQueryDef::QueryDef(id),
    }
}

crate::project_str_enum! {
    /// py: `_project/project_final_outputs.py:507`
    ProjectCompletedRowDomainKind {
        /// `PRESERVED`
        Preserved = "preserved",
        /// `GROUPED`
        Grouped = "grouped",
        /// `GLOBAL`
        Global = "global",
        /// `DISTINCT`
        Distinct = "distinct",
        /// `SET`
        Set = "set",
        /// `VALUES`
        Values = "values",
    }
}

/// py: `_project/project_final_outputs.py:518`
#[derive(Clone)]
pub enum ProjectPreservedRowDomainAuthority {
    ProjectIRProvidedIntrinsicGrain(
        Arc<crate::_project::project_ir_relational_properties::ProjectIRProvidedIntrinsicGrain>,
    ),
    ProjectCompletedRowDomain(Arc<ProjectCompletedRowDomain>),
}

/// py: `_project/project_final_outputs.py:521`
#[derive(Clone, PartialEq, Eq)]
pub enum ProjectGroupedRowDomainBasis {
    ProjectJoinedGroupKeyOccurrence(
        Arc<crate::_project::project_joined_aggregation::ProjectJoinedGroupKeyOccurrence>,
    ),
    ProjectJoinedComputedGroupKeyOccurrence(
        Arc<crate::_project::project_joined_aggregation::ProjectJoinedComputedGroupKeyOccurrence>,
    ),
    ProjectRelationClauseDependencyFact(
        Arc<crate::_project::aggregate_grouped_clause_facts::ProjectRelationClauseDependencyFact>,
    ),
}

/// py: `_project/project_final_outputs.py:529`
pub struct ProjectCompletedRowDomain {
    pub kind: ProjectCompletedRowDomainKind,
    pub distinct: Option<Arc<ProjectDistinct>>,
    pub set_origin: Option<Arc<crate::_project::project_grain::ProjectSetGrainOrigin>>,
    pub preserved: Option<ProjectPreservedRowDomainAuthority>,
    pub grouped_basis: Vec<ProjectGroupedRowDomainBasis>,
}
pyvalue::identity_eq!(ProjectCompletedRowDomain);
impl ProjectCompletedRowDomain {
    /// py: line 529 (with the `__post_init__` of line 548)
    pub fn new(
        kind: ProjectCompletedRowDomainKind,
        distinct: Option<Arc<ProjectDistinct>>,
        set_origin: Option<Arc<crate::_project::project_grain::ProjectSetGrainOrigin>>,
        preserved: Option<ProjectPreservedRowDomainAuthority>,
        grouped_basis: Vec<ProjectGroupedRowDomainBasis>,
    ) -> Arc<Self> {
        use ProjectCompletedRowDomainKind as Kind;
        let inherited = preserved.is_some() || !grouped_basis.is_empty();
        if kind == Kind::Set {
            assert!(
                set_origin.is_some() && distinct.is_none() && !inherited,
                "ValueError: Set row domain requires exact operation provenance."
            );
        } else {
            assert!(
                set_origin.is_none(),
                "ValueError: Non-set row domains cannot carry a set origin."
            );
            if kind == Kind::Values {
                assert!(
                    distinct.is_none() && !inherited,
                    "ValueError: VALUES row domain has no inherited row authority."
                );
            } else if let Some(distinct) = &distinct {
                let expected = if distinct.global_input {
                    Kind::Global
                } else {
                    Kind::Distinct
                };
                assert!(
                    kind == expected && !inherited,
                    "ValueError: DISTINCT row domain requires its exact quotient witness."
                );
            } else {
                match kind {
                    Kind::Distinct => {
                        panic!("ValueError: DISTINCT row domain requires an authored witness.")
                    }
                    Kind::Preserved => assert!(
                        preserved.is_some() && grouped_basis.is_empty(),
                        "ValueError: Preserved row domain requires one exact authority."
                    ),
                    Kind::Grouped => assert!(
                        preserved.is_none() && !grouped_basis.is_empty(),
                        "ValueError: Grouped row domain requires exact group-key evidence."
                    ),
                    _ => assert!(
                        !inherited,
                        "ValueError: GLOBAL row domain has no inherited or grouped factors."
                    ),
                }
            }
        }
        Arc::new(Self {
            kind,
            distinct,
            set_origin,
            preserved,
            grouped_basis,
        })
    }
}

crate::project_str_enum! {
    /// py: `_project/project_final_outputs.py:616`
    ProjectNoJoinScalarStatus {
        /// `CONCRETE`
        Concrete = "concrete",
        /// `TYPE_NON_CONCRETE`
        TypeNonConcrete = "type_non_concrete",
    }
}

mod projection;
pub use projection::{
    _analyze_no_join_scalar, _carry_origin, _completed_field, _direct_joined_field,
    _field_from_value_type, _joined_type_symbols, _no_join_where, _project_type_symbols,
    ProjectCompletedOutputField, ProjectCompletedOutputSource, ProjectConcreteNoJoinWhere,
    ProjectNoJoinGroupedOutput, ProjectNoJoinQualifyCandidate,
    ProjectNoJoinQualifyReferenceResolution, ProjectNoJoinScalarExpression, ProjectNoJoinWhereKind,
    ProjectNoJoinWindowInput,
};

/// py: `_project/project_final_outputs.py:840`
pub struct ProjectNoJoinHiddenWindowInputUse {
    pub context: Arc<ProjectNoJoinWindowInput>,
    pub hidden: Id<WindowExpr>,
    pub expression: Expr,
    pub role: crate::_project::window_semantics::WindowDependencyRole,
    pub global_ordinal: i64,
    pub role_ordinal: i64,
    pub binding: Option<Arc<pietto_semantic::semantic::window_input_analysis::WindowInputBinding>>,
    pub target: Option<crate::py::ProjectRowFieldOrLetBindingOrSelectItem>,
}
pyvalue::identity_eq!(ProjectNoJoinHiddenWindowInputUse);
impl ProjectNoJoinHiddenWindowInputUse {
    /// py: line 840 (with the `__post_init__` of line 852)
    pub fn new(
        ast: &Ast,
        context: Arc<ProjectNoJoinWindowInput>,
        hidden: Id<WindowExpr>,
        expression: Expr,
        role: crate::_project::window_semantics::WindowDependencyRole,
        global_ordinal: i64,
        role_ordinal: i64,
        binding: Option<Arc<WindowInputBinding>>,
        target: Option<crate::py::ProjectRowFieldOrLetBindingOrSelectItem>,
    ) -> Arc<Self> {
        assert!(
            global_ordinal >= 0 && role_ordinal >= 0,
            "ValueError: Hidden window input use requires exact roots and ordinals."
        );
        if role == crate::_project::window_semantics::WindowDependencyRole::RelationInput {
            assert!(
                Expr::CallExpr(ast.get(hidden).call) == expression
                    && binding.is_none()
                    && target.is_none(),
                "ValueError: Hidden relation membership cannot invent a field binding."
            );
        } else if !matches!(expression, Expr::NameExpr(_) | Expr::DottedNameExpr(_)) {
            panic!("ValueError: Hidden field preparation requires a direct reference.");
        } else if let Some(binding) = &binding {
            let matches: Vec<_> = context
                .scope
                .bindings
                .iter()
                .zip(&context.targets)
                .filter(|(item, _)| Arc::ptr_eq(item, binding))
                .map(|(_, target)| target)
                .collect();
            assert!(
                matches.len() == 1 && target.as_ref().is_some_and(|target| target == matches[0]),
                "ValueError: Hidden binding requires its original Project correspondence."
            );
        } else {
            assert!(
                target.is_none(),
                "ValueError: An unresolved hidden input cannot have a Project target."
            );
        }
        Arc::new(Self {
            context,
            hidden,
            expression,
            role,
            global_ordinal,
            role_ordinal,
            binding,
            target,
        })
    }
}

/// py: `_project/project_final_outputs.py:896`
pub struct ProjectNoJoinHiddenWindowComputation {
    pub scope: Arc<pietto_semantic::semantic::window_input_analysis::WindowInputScope>,
    pub expression: Id<WindowExpr>,
    pub analysis: Option<crate::py::WindowComputationAnalysisOrAggregateWindowComputationEtc306895>,
    pub value_types: IndexMap<Expr, Arc<ValueType>>,
    pub diagnostics: Vec<Arc<Diagnostic>>,
    pub input_context: Option<Arc<ProjectNoJoinWindowInput>>,
    pub input_uses: Option<Vec<Arc<ProjectNoJoinHiddenWindowInputUse>>>,
}
pyvalue::identity_eq!(ProjectNoJoinHiddenWindowComputation);
impl ProjectNoJoinHiddenWindowComputation {
    /// py: line 896 (with the `__post_init__` of line 929); `construction`
    /// is the `InitVar` (context and uses).
    pub fn new(
        ast: &Ast,
        scope: Arc<WindowInputScope>,
        expression: Id<WindowExpr>,
        analysis: Option<crate::py::WindowComputationAnalysisOrAggregateWindowComputationEtc306895>,
        value_types: IndexMap<Expr, Arc<ValueType>>,
        diagnostics: Vec<Arc<Diagnostic>>,
        construction: Option<(
            Arc<ProjectNoJoinWindowInput>,
            Option<Vec<Arc<ProjectNoJoinHiddenWindowInputUse>>>,
        )>,
    ) -> Arc<Self> {
        use crate::py::WindowComputationAnalysisOrAggregateWindowComputationEtc306895 as Analysis;
        if ast.get(expression).use_kind != pietto_ast::ast_nodes::WindowUseKind::Inline {
            assert!(
                analysis.is_none() && value_types.is_empty() && diagnostics.is_empty(),
                "ValueError: Hidden named window rejection cannot invent a site."
            );
        } else {
            let concrete = match &analysis {
                None => panic!("ValueError: Hidden inline window requires a kernel result."),
                Some(Analysis::WindowComputationAnalysis(item)) => {
                    Some((item.expression, item.result.value_type.is_some()))
                }
                Some(Analysis::AggregateWindowComputation(item)) => {
                    Some((item.expression, item.result.value_type.is_some()))
                }
                Some(Analysis::WindowComputationUnsupported(_)) => None,
            };
            assert!(
                concrete.is_none_or(|(site, typed)| site == expression && typed),
                "ValueError: Concrete hidden window lost its exact result type."
            );
        }
        let (input_context, input_uses) = match construction {
            None => (None, None),
            Some((context, uses)) => {
                assert!(
                    Arc::ptr_eq(&context.scope, &scope)
                        && uses.as_ref().is_none_or(|uses| {
                            uses.iter().enumerate().all(|(index, item)| {
                                Arc::ptr_eq(&item.context, &context)
                                    && item.hidden == expression
                                    && usize::try_from(item.global_ordinal) == Ok(index)
                            })
                        }),
                    "ValueError: Hidden preparation must retain its original scope and use."
                );
                (Some(context), uses)
            }
        };
        Arc::new(Self {
            scope,
            expression,
            analysis,
            value_types,
            diagnostics,
            input_context,
            input_uses,
        })
    }
    /// py: line 985
    pub fn value_type(&self) -> Option<Arc<ValueType>> {
        use crate::py::WindowComputationAnalysisOrAggregateWindowComputationEtc306895 as Analysis;
        match self.analysis.as_ref()? {
            Analysis::WindowComputationAnalysis(item) => item.result.value_type.clone(),
            Analysis::AggregateWindowComputation(item) => item.result.value_type.clone(),
            Analysis::WindowComputationUnsupported(_) => None,
        }
    }
}

crate::project_str_enum! {
    /// py: `_project/project_final_outputs.py:1060`
    ProjectNoJoinQualifyKind {
        /// `ABSENT`
        Absent = "absent",
        /// `AUTHORED_QUALIFY`
        AuthoredQualify = "authored_qualify",
    }
}

/// py: `_project/project_final_outputs.py:1066`
pub struct ProjectNoJoinQualify {
    pub owner: Arc<ProjectDeclarationOccurrence>,
    pub kind: ProjectNoJoinQualifyKind,
    pub mode: ProjectJoinedAggregationMode,
    pub scope: Arc<pietto_semantic::semantic::window_input_analysis::WindowInputScope>,
    pub selected_windows:
        Vec<Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleWindowOutputFact>>,
    pub clause: Option<Id<pietto_ast::ast_nodes::QualifyClause>>,
    pub references: Vec<Arc<ProjectNoJoinQualifyReferenceResolution>>,
    pub hidden_attempts: Vec<Arc<ProjectNoJoinHiddenWindowComputation>>,
    pub predicate:
        Option<Arc<crate::_project::project_joined_qualify::_ProjectQualifyPredicateAnalysis>>,
    pub input_context: Option<Arc<ProjectNoJoinWindowInput>>,
}
pyvalue::identity_eq!(ProjectNoJoinQualify);
impl ProjectNoJoinQualify {
    /// py: line 1066 (with the `__post_init__` of line 1093); `construction`
    /// is the `InitVar`.
    pub fn new(
        ast: &Ast,
        owner: Arc<ProjectDeclarationOccurrence>,
        kind: ProjectNoJoinQualifyKind,
        mode: ProjectJoinedAggregationMode,
        scope: Arc<WindowInputScope>,
        selected_windows: Vec<
            Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleWindowOutputFact>,
        >,
        clause: Option<Id<pietto_ast::ast_nodes::QualifyClause>>,
        references: Vec<Arc<ProjectNoJoinQualifyReferenceResolution>>,
        hidden_attempts: Vec<Arc<ProjectNoJoinHiddenWindowComputation>>,
        predicate: Option<
            Arc<crate::_project::project_joined_qualify::_ProjectQualifyPredicateAnalysis>,
        >,
        construction: Option<Arc<ProjectNoJoinWindowInput>>,
    ) -> Arc<Self> {
        use crate::_project::project_joined_qualify::_QualifyOperand as Operand;
        use pietto_semantic::semantic::window_input_analysis::WindowInputScopeKind;
        if let Some(context) = &construction {
            assert!(
                Arc::ptr_eq(&context.owner, &owner) && Arc::ptr_eq(&context.scope, &scope),
                "ValueError: QUALIFY input correspondence requires its original scope."
            );
        }
        let qualify_clause = *derived!(ast, &_derived_definition(&owner), qualify_clause);
        let expected_scope_kind = if mode == ProjectJoinedAggregationMode::Absent {
            WindowInputScopeKind::Row
        } else {
            WindowInputScopeKind::GroupedResult
        };
        assert!(
            scope.kind == expected_scope_kind
                && !(mode == ProjectJoinedAggregationMode::Global && !selected_windows.is_empty()),
            "ValueError: No-JOIN QUALIFY scope must match its exact stage mode."
        );
        let result = Arc::new(Self {
            owner,
            kind,
            mode,
            scope,
            selected_windows,
            clause,
            references,
            hidden_attempts,
            predicate,
            input_context: construction,
        });
        if kind == ProjectNoJoinQualifyKind::Absent {
            assert!(
                qualify_clause.is_none()
                    && result.clause.is_none()
                    && result.references.is_empty()
                    && result.hidden_attempts.is_empty()
                    && result.predicate.is_none(),
                "ValueError: Absent no-JOIN QUALIFY cannot manufacture evidence."
            );
            return result;
        }
        let clause = result
            .clause
            .filter(|clause| Some(*clause) == qualify_clause)
            .filter(|clause| {
                result
                    .predicate
                    .as_ref()
                    .is_some_and(|predicate| predicate.clause == *clause)
            })
            .expect("ValueError: Authored no-JOIN QUALIFY requires the shared kernel.");
        let operands = crate::_project::project_joined_qualify::_qualify_operands(
            ast,
            ast.get(clause).expression,
        );
        let reference_operands: Vec<Expr> = operands
            .iter()
            .filter_map(|operand| match *operand {
                Operand::NameExpr(id) => Some(Expr::NameExpr(id)),
                Operand::DottedNameExpr(id) => Some(Expr::DottedNameExpr(id)),
                _ => None,
            })
            .collect();
        let hidden_operands: Vec<Id<WindowExpr>> = operands
            .iter()
            .filter_map(|operand| match *operand {
                Operand::WindowExpr(id) => Some(id),
                _ => None,
            })
            .collect();
        assert!(
            result.references.len() == reference_operands.len()
                && result.references.iter().zip(&reference_operands).all(
                    |(resolution, expression)| {
                        crate::_project::project_scalar_references::_name_expr(
                            &resolution.expression,
                        ) == *expression
                            && Arc::ptr_eq(&resolution.owner, &result.owner)
                            && Arc::ptr_eq(&resolution.scope, &result.scope)
                            && _same_objects(&resolution.selected_windows, &result.selected_windows)
                    }
                ),
            "ValueError: No-JOIN QUALIFY references lost source order."
        );
        assert!(
            result.hidden_attempts.len() == hidden_operands.len()
                && result.hidden_attempts.iter().zip(&hidden_operands).all(
                    |(attempt, expression)| {
                        attempt.expression == *expression
                            && Arc::ptr_eq(&attempt.scope, &result.scope)
                    }
                ),
            "ValueError: No-JOIN hidden windows lost source order."
        );
        _validate_no_join_qualify_predicate(ast, &result);
        result
    }
    /// py: line 1176
    pub fn concrete(&self) -> bool {
        self.predicate
            .as_ref()
            .is_none_or(|predicate| predicate.reason.is_none())
    }
}

crate::project_str_enum! {
    /// py: `_project/project_final_outputs.py:1273`
    ProjectRelationOrderDirection {
        /// `ASC`
        Asc = "asc",
        /// `DESC`
        Desc = "desc",
    }
}

mod ordering;
use ordering::{_completed_outputs, _named_output, _output_type, none_output_key};
pub use ordering::{
    _joined_fallback_is_absent, _no_join_fallback_is_absent, _no_join_order_key_diagnostics,
    _no_join_order_output_ambiguity, ProjectNonConcreteRelationLimit,
    ProjectNonConcreteRelationOrdering, ProjectRelationLimit, ProjectRelationLimitResult,
    ProjectRelationOrderInput, ProjectRelationOrderSource, ProjectRelationOrdering,
    ProjectRelationOrderingBlocker, ProjectRelationOrderingNonConcreteReason,
    ProjectRelationOrderingResult, ScalarOutput, existing_outputs,
};

/// py: `_project/project_final_outputs.py:1289`
pub struct ProjectRelationOrderItem {
    pub owner: Arc<ProjectDeclarationOccurrence>,
    pub clause: Id<pietto_ast::ast_nodes::OrderByClause>,
    pub source_ordinal: i64,
    pub item: Id<pietto_ast::ast_nodes::OrderItem>,
    pub expression: Expr,
    pub direction: ProjectRelationOrderDirection,
    pub value_type: Arc<ValueType>,
    pub source: ProjectRelationOrderSource,
}
pyvalue::identity_eq!(ProjectRelationOrderItem);
impl ProjectRelationOrderItem {
    /// py: line 1289 (with the `__post_init__` of line 1309)
    pub fn new(
        ast: &Ast,
        owner: Arc<ProjectDeclarationOccurrence>,
        clause: Id<pietto_ast::ast_nodes::OrderByClause>,
        source_ordinal: i64,
        item: Id<pietto_ast::ast_nodes::OrderItem>,
        expression: Expr,
        direction: ProjectRelationOrderDirection,
        value_type: Arc<ValueType>,
        source: ProjectRelationOrderSource,
    ) -> Arc<Self> {
        let authored = ast.get(item);
        let expected = match authored.direction.as_deref() {
            None | Some("asc") => ProjectRelationOrderDirection::Asc,
            Some("desc") => ProjectRelationOrderDirection::Desc,
            Some(other) => {
                panic!("ValueError: '{other}' is not a valid ProjectRelationOrderDirection")
            }
        };
        assert!(
            *derived!(ast, &_derived_definition(&owner), order_by_clause) == Some(clause)
                && usize::try_from(source_ordinal).is_ok_and(|ordinal| ast
                    .get(clause)
                    .items
                    .get(ordinal)
                    == Some(&item))
                && authored.expression == expression
                && direction == expected
                && value_type.kind == ValueTypeKind::Known,
            "ValueError: Relation order item lost exact source/type authority."
        );
        let result = Arc::new(Self {
            owner,
            clause,
            source_ordinal,
            item,
            expression,
            direction,
            value_type,
            source,
        });
        _validate_relation_order_source(ast, &result);
        result
    }
}

/// py: `_project/project_final_outputs.py:1532`
pub struct ProjectNoJoinReplayRoot {
    pub owner: Arc<ProjectDeclarationOccurrence>,
    pub base_entry: ProjectEffectiveOutputEntry,
    pub upstream_entry: ProjectConcreteEffectiveOutputEntry,
    pub semantic_facts:
        Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleRelationSemanticFacts>,
    pub blocker: Option<ProjectCompletionBlocker>,
}
pyvalue::identity_eq!(ProjectNoJoinReplayRoot);
impl ProjectNoJoinReplayRoot {
    /// py: line 1532 (with the `__post_init__` of line 1557)
    pub fn new(
        ast: &Ast,
        owner: Arc<ProjectDeclarationOccurrence>,
        base_entry: ProjectEffectiveOutputEntry,
        upstream_entry: ProjectConcreteEffectiveOutputEntry,
        semantic_facts: Arc<
            crate::_project::module_semantic_fact_preservation::ProjectModuleRelationSemanticFacts,
        >,
        blocker: Option<ProjectCompletionBlocker>,
    ) -> Arc<Self> {
        use crate::py::ProjectResolvedModuleRelationReferenceOrProjectRelationBindingOccurrenceEtc16094c as Evidence;
        assert!(
            derived!(ast, &_derived_definition(&owner), join_clauses).is_empty(),
            "ValueError: No-JOIN replay root cannot reopen authored JOIN."
        );
        let dependencies = base_entry.dependencies();
        let valid = Arc::ptr_eq(&base_entry.owner(), &owner)
            && Arc::ptr_eq(&semantic_facts.owner, &owner)
            && match (&semantic_facts.resolution, &dependencies[..]) {
                (Some(resolution), [dependency]) => {
                    matches!(&dependency.evidence,
                        Evidence::ProjectResolvedModuleRelationReference(evidence)
                            if Arc::ptr_eq(evidence, resolution))
                        && Arc::ptr_eq(&dependency.target, &upstream_entry.owner())
                }
                _ => false,
            };
        assert!(
            valid,
            "ValueError: No-JOIN replay root requires exact retained authority."
        );
        Arc::new(Self {
            owner,
            base_entry,
            upstream_entry,
            semantic_facts,
            blocker,
        })
    }
}

/// py: `_project/project_final_outputs.py:1584`
pub struct ProjectConcreteNoJoinReplay {
    pub owner: Arc<ProjectDeclarationOccurrence>,
    pub replay_root: Arc<ProjectNoJoinReplayRoot>,
    pub base_entry: ProjectEffectiveOutputEntry,
    pub upstream_entry: ProjectConcreteEffectiveOutputEntry,
    pub semantic_facts: Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleRelationSemanticFacts>,
    pub input_schema: Arc<crate::_project::model::ProjectRowSchema>,
    pub let_scope: Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
    pub r#where: Arc<ProjectConcreteNoJoinWhere>,
    pub mode: ProjectJoinedAggregationMode,
    pub aggregate_readiness: Option<Arc<crate::_project::aggregate_grouped_clause_facts::ProjectAggregateGroupedClauseReadiness>>,
    pub base_state: Arc<crate::_project::model::ProjectRelationRowSchemaState>,
    pub window_state: Arc<crate::_project::model::ProjectRelationRowSchemaState>,
    pub window_outputs: Vec<Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleWindowOutputFact>>,
    pub window_scope: Arc<pietto_semantic::semantic::window_input_analysis::WindowInputScope>,
    pub clause_dependencies: Vec<Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleClauseDependencyFact>>,
    pub qualify: Arc<ProjectNoJoinQualify>,
    pub predicate_expressions: Vec<Arc<crate::_project::project_relationship_predicates::ProjectRelationshipPredicateExpression>>,
}
pyvalue::identity_eq!(ProjectConcreteNoJoinReplay);
impl ProjectConcreteNoJoinReplay {
    /// py: line 1584 (with the `__post_init__` of line 1629)
    pub fn new(ast: &Ast, replay: Self) -> Arc<Self> {
        use crate::_project::model::ProjectRelationRowSchemaStatus as Status;
        let definition = _derived_definition(&replay.owner);
        let let_clause = *derived!(ast, &definition, let_clause);
        let bindings: &[Id<pietto_ast::ast_nodes::LetBinding>] = match let_clause {
            Some(clause) => &ast.get(clause).bindings,
            None => &[],
        };
        let where_clause = *derived!(ast, &definition, where_clause);
        let contexts: Vec<(pietto_ast::ast_nodes::NodeId, Expr)> = bindings
            .iter()
            .map(|binding| (binding.raw(), ast.get(*binding).expression))
            .chain(where_clause.map(|clause| (clause.raw(), ast.get(clause).expression)))
            .chain(
                derived!(ast, &definition, select_items)
                    .iter()
                    .map(|item| (item.raw(), ast.get(*item).expression)),
            )
            .collect();
        let predicates = &replay.predicate_expressions;
        assert!(
            predicates.is_empty()
                || (predicates.len() == contexts.len()
                    && predicates
                        .iter()
                        .zip(&contexts)
                        .all(|(record, (context, expression))| {
                            Arc::ptr_eq(&record.owner, &replay.owner)
                                && record.context == *context
                                && record.authored == *expression
                        })),
            "ValueError: No-JOIN predicate inventory requires complete exact clause ownership."
        );
        let root = &replay.replay_root;
        let valid = Arc::ptr_eq(&root.owner, &replay.owner)
            && root.base_entry == replay.base_entry
            && root.upstream_entry == replay.upstream_entry
            && Arc::ptr_eq(&root.semantic_facts, &replay.semantic_facts)
            && root.blocker.is_none()
            && Arc::ptr_eq(&_entry_schema(&replay.upstream_entry), &replay.input_schema)
            && !replay.input_schema.is_unknown
            && matches!(
                replay.let_scope.status,
                crate::_project::let_scope_facts::ProjectLetScopeFactsStatus::Absent
                    | crate::_project::let_scope_facts::ProjectLetScopeFactsStatus::Concrete
            )
            && Arc::ptr_eq(&replay.r#where.owner, &replay.owner)
            && replay.base_state.status == Status::Concrete
            && replay.window_state.status == Status::Concrete
            && Arc::ptr_eq(&replay.qualify.owner, &replay.owner)
            && replay.qualify.mode == replay.mode
            && Arc::ptr_eq(&replay.qualify.scope, &replay.window_scope)
            && _same_objects(&replay.qualify.selected_windows, &replay.window_outputs)
            && replay.qualify.concrete();
        assert!(
            valid,
            "ValueError: Concrete no-JOIN replay requires every closed stage."
        );
        let normalized: Vec<Expr> = if predicates.is_empty() {
            bindings
                .iter()
                .map(|binding| ast.get(*binding).expression)
                .collect()
        } else {
            predicates[..bindings.len()]
                .iter()
                .map(|record| record.expression)
                .collect()
        };
        let let_scope = &replay.let_scope;
        let let_definition = let_scope.definition.as_ref().map(|item| match *item {
            crate::_project::let_scope_facts::_DerivedRelation::TableDef(id) => {
                _DerivedRelation::TableDef(id)
            }
            crate::_project::let_scope_facts::_DerivedRelation::QueryDef(id) => {
                _DerivedRelation::QueryDef(id)
            }
        });
        let valid = let_definition.as_ref() == Some(&definition)
            && let_scope.clause == let_clause
            && let_scope
                .input_schema
                .as_ref()
                .is_some_and(|schema| Arc::ptr_eq(schema, &replay.input_schema))
            && let_scope.bindings == bindings
            && let_scope
                .binding_expressions
                .keys()
                .eq(bindings.iter().map(|binding| &ast.get(*binding).name))
            && bindings
                .iter()
                .zip(&normalized)
                .all(|(binding, expression)| {
                    let_scope.binding_expressions.get(&ast.get(*binding).name) == Some(expression)
                });
        assert!(
            valid,
            "ValueError: No-JOIN replay requires complete exact LET normalization."
        );
        let expected_windows: Vec<_> = derived!(ast, &definition, select_items)
            .iter()
            .filter(|item| matches!(ast.get(**item).expression, Expr::WindowExpr(_)))
            .collect();
        assert!(
            replay.window_outputs.len() == expected_windows.len()
                && replay.window_outputs.iter().zip(&expected_windows).all(|(output, item)| {
                    Arc::ptr_eq(&output.owner, &replay.owner)
                        && output.item == **item
                        && output.status
                            == crate::_project::module_semantic_fact_preservation::ProjectModuleCandidateBucketStatus::Concrete
                }),
            "ValueError: No-JOIN replay windows must be complete and concrete."
        );
        assert!(
            replay
                .clause_dependencies
                .iter()
                .all(|item| Arc::ptr_eq(&item.owner, &replay.owner)),
            "ValueError: No-JOIN replay clause facts require the exact owner."
        );
        match &replay.aggregate_readiness {
            None => {}
            Some(_) if replay.mode == ProjectJoinedAggregationMode::Absent => {
                panic!("ValueError: Absent aggregation cannot retain grouped readiness.")
            }
            Some(readiness) => assert!(
                readiness.definition == _table_or_query(&definition)
                    && Arc::ptr_eq(&readiness.finalization.state, &replay.base_state),
                "ValueError: Aggregate replay requires exact current readiness."
            ),
        }
        assert!(
            replay.mode == ProjectJoinedAggregationMode::Absent
                || replay.aggregate_readiness.is_some(),
            "ValueError: Aggregate replay requires exact current readiness."
        );
        Arc::new(replay)
    }
}

mod entries;
use entries::_values_root;
pub use entries::{
    ProjectCompletedEffectiveOutput, ProjectCompletedValuesOutputField,
    ProjectConcreteEffectiveOutputEntry, ProjectCurrentJoinAdmission,
    ProjectEffectiveOutputCompletion, ProjectEffectiveOutputCompletionEntry,
    ProjectFinalOutputRoot, ProjectValuesGrainOrigin,
};

/// py: `_project/project_final_outputs.py:1828`: a canonical non-SELECT field
/// with complete positional operand provenance.
pub struct ProjectCompletedSetOutputField {
    pub root: Arc<crate::_project::project_set_operations::ProjectSetOperation>,
    pub source: Arc<crate::_project::project_set_operations::ProjectSetColumn>,
    pub output_position: i64,
    pub owner: Arc<ProjectDeclarationOccurrence>,
    pub output_name: String,
    pub identity: Arc<crate::_project::model::ProjectModuleRowFieldIdentity>,
    pub field: Arc<crate::_project::model::ProjectRowField>,
}
pyvalue::identity_eq!(ProjectCompletedSetOutputField);
impl ProjectCompletedSetOutputField {
    /// py: line 1828 (with the `__post_init__` of line 1839)
    pub fn new(
        root: Arc<crate::_project::project_set_operations::ProjectSetOperation>,
        source: Arc<crate::_project::project_set_operations::ProjectSetColumn>,
        output_position: i64,
    ) -> Arc<Self> {
        #[cfg(feature = "forge-counters")]
        pietto_semantic::forge_counters::hit("ProjectCompletedSetOutputField.__post_init__");
        assert!(
            usize::try_from(output_position).is_ok_and(|position| root
                .columns
                .get(position)
                .is_some_and(|column| Arc::ptr_eq(column, &source))),
            "ValueError: Set field requires its exact operation column."
        );
        let crate::py::ProjectCompletedOutputFieldOrProjectRowEquivalenceInput::ProjectRowEquivalenceInput(first) =
            &source.inputs[0].selected
        else {
            panic!("TypeError: Set label requires the first completed operand field.");
        };
        let owner = Arc::clone(&root.owner);
        let output_name = first.identity.name.clone();
        let identity = _completed_field_identity(&owner, output_position, &output_name);
        let field = Arc::new(crate::_project::model::ProjectRowField {
            name: output_name.clone(),
            resolved_type: Arc::clone(&source.resolved_type),
            nullability: source.nullability,
            field_def: None,
            provenance: None,
            result_role: crate::_project::model::ProjectRowResultRole::OrdinaryRowValue,
        });
        Arc::new(Self {
            root,
            source,
            output_position,
            owner,
            output_name,
            identity,
            field,
        })
    }
    /// py: line 1870
    pub fn type_sources(
        &self,
    ) -> Vec<Arc<crate::_project::project_row_equivalence::ProjectRowEquivalenceField>> {
        self.source.inputs.clone()
    }
}

/// py: `_project/project_final_outputs.py:1875`
pub struct ProjectSetFullRowUniqueness {
    /// Weak: the set output owns this witness (Python's reference cycle).
    pub output: std::sync::Weak<ProjectCompletedSetOutput>,
    pub nulls_equal: bool,
}
pyvalue::identity_eq!(ProjectSetFullRowUniqueness);
impl ProjectSetFullRowUniqueness {
    /// py: line 1874 (with the `__post_init__` of line 1879); `root` is the
    /// output's root (the output is still being built).
    pub fn new(
        output: std::sync::Weak<ProjectCompletedSetOutput>,
        root: &crate::_project::project_set_operations::ProjectSetOperation,
    ) -> Arc<Self> {
        assert!(
            root.full_row_unique && root.requires_equivalence,
            "ValueError: Set uniqueness requires an exact DISTINCT set operator."
        );
        Arc::new(Self {
            output,
            nulls_equal: true,
        })
    }
    /// `self.output` (alive while the set output is).
    pub fn output(&self) -> Arc<ProjectCompletedSetOutput> {
        self.output
            .upgrade()
            .expect("a set uniqueness witness outlived its output")
    }
    /// py: line 1887
    pub fn fields(&self) -> Vec<Arc<ProjectCompletedSetOutputField>> {
        self.output().fields.clone()
    }
}

/// py: `_project/project_final_outputs.py:1892`: the non-SELECT variant in the
/// canonical effective-output ledger.
pub struct ProjectCompletedSetOutput {
    pub root: Arc<crate::_project::project_set_operations::ProjectSetOperation>,
    pub fields: Vec<Arc<ProjectCompletedSetOutputField>>,
    pub schema: Arc<crate::_project::model::ProjectRowSchema>,
    pub row_domain: Arc<ProjectCompletedRowDomain>,
    pub uniqueness: Option<Arc<ProjectSetFullRowUniqueness>>,
    pub ordering: (),
    pub limit: (),
}
pyvalue::identity_eq!(ProjectCompletedSetOutput);
impl ProjectCompletedSetOutput {
    /// py: line 1892 (with the `__post_init__` of line 1903)
    pub fn new(
        ast: &Ast,
        root: Arc<crate::_project::project_set_operations::ProjectSetOperation>,
    ) -> Arc<Self> {
        #[cfg(feature = "forge-counters")]
        pietto_semantic::forge_counters::hit("ProjectCompletedSetOutput.__post_init__");
        let fields: Vec<_> = root
            .columns
            .iter()
            .enumerate()
            .map(|(position, column)| {
                ProjectCompletedSetOutputField::new(
                    Arc::clone(&root),
                    Arc::clone(column),
                    i64::try_from(position).expect("a column position fits i64"),
                )
            })
            .collect();
        let schema = Arc::new(crate::_project::model::ProjectRowSchema {
            fields: fields
                .iter()
                .map(|field| (field.output_name.clone(), Arc::clone(&field.field)))
                .collect(),
            is_unknown: false,
        });
        let origin = crate::_project::project_grain::ProjectSetGrainOrigin::new(
            ast,
            Arc::clone(&root),
            _set_input_domains(&root),
        );
        let row_domain = ProjectCompletedRowDomain::new(
            ProjectCompletedRowDomainKind::Set,
            None,
            Some(origin),
            None,
            Vec::new(),
        );
        let output = Arc::new_cyclic(|weak| Self {
            uniqueness: root
                .full_row_unique
                .then(|| ProjectSetFullRowUniqueness::new(weak.clone(), &root)),
            root,
            fields,
            schema,
            row_domain,
            ordering: (),
            limit: (),
        });
        output.validate();
        output
    }
    /// py: line 1943
    pub fn owner(&self) -> Arc<ProjectDeclarationOccurrence> {
        Arc::clone(&self.root.owner)
    }
    /// py: line 1947
    pub fn base_entry(&self) -> ProjectEffectiveOutputEntry {
        self.root.scope.base_entry.clone()
    }
    /// py: line 1951
    pub fn dependencies(&self) -> Vec<Arc<ProjectCompletionDependency>> {
        self.base_entry().dependencies()
    }
    /// py: line 1954
    pub fn validate(&self) {
        let owner = self.owner();
        assert!(
            self.fields.len() == self.root.columns.len()
                && self.fields.iter().zip(&self.root.columns).enumerate().all(
                    |(position, (field, column))| {
                        Arc::ptr_eq(&field.root, &self.root)
                            && Arc::ptr_eq(&field.source, column)
                            && usize::try_from(field.output_position) == Ok(position)
                            && Arc::ptr_eq(&field.owner, &owner)
                            && self
                                .schema
                                .fields
                                .get(&field.output_name)
                                .is_some_and(|member| Arc::ptr_eq(member, &field.field))
                            && Arc::ptr_eq(&field.field.resolved_type, &column.resolved_type)
                            && field.field.nullability == column.nullability
                            && field.field.result_role
                                == crate::_project::model::ProjectRowResultRole::OrdinaryRowValue
                    }
                ),
            "ValueError: Completed set output lost exact source/field/type mappings."
        );
        assert!(
            self.schema
                .fields
                .keys()
                .eq(self.fields.iter().map(|field| &field.output_name)),
            "ValueError: Set output labels must retain first-operand positional order."
        );
        assert!(
            self.row_domain.set_origin.as_ref().is_some_and(|origin| {
                Arc::ptr_eq(&origin.witness, &self.root)
                    && _same_objects(&origin.input_domains, &_set_input_domains(&self.root))
            }),
            "ValueError: Set output lost its exact row-domain provenance."
        );
        assert!(
            self.uniqueness
                .as_ref()
                .is_none_or(|uniqueness| std::ptr::eq(uniqueness.output.as_ptr(), self)),
            "ValueError: Set uniqueness cannot be grafted from another output."
        );
    }
}

/// `tuple(_entry_row_domain(use.authority.entry) for use in root.uses)`.
fn _set_input_domains(
    root: &crate::_project::project_set_operations::ProjectSetOperation,
) -> Vec<ProjectPreservedRowDomainAuthority> {
    root.uses
        .iter()
        .map(|item| _entry_row_domain(&item.authority.entry))
        .collect()
}

/// py: `_project/project_final_outputs.py:2033`: the zero-input typed variant
/// in the canonical effective-output ledger.
pub struct ProjectCompletedValuesOutput {
    pub base_entry: Arc<crate::_project::project_completion::ProjectEffectiveOutputTerminal>,
    pub root: crate::py::ProjectValuesRelationOrProjectTableFunctionRelationEtce9cafe,
    pub fields: Vec<Arc<ProjectCompletedValuesOutputField>>,
    pub schema: Arc<crate::_project::model::ProjectRowSchema>,
    pub row_domain: Arc<ProjectCompletedRowDomain>,
    pub origin: Arc<ProjectValuesGrainOrigin>,
    pub uniqueness: (),
    pub ordering: (),
    pub limit: (),
}
pyvalue::identity_eq!(ProjectCompletedValuesOutput);
impl ProjectCompletedValuesOutput {
    /// py: line 2033 (with the `__post_init__` of line 2058)
    pub fn new(
        base_entry: Arc<crate::_project::project_completion::ProjectEffectiveOutputTerminal>,
        root: crate::py::ProjectValuesRelationOrProjectTableFunctionRelationEtce9cafe,
    ) -> Arc<Self> {
        let (columns, schema, diagnostics, definition) = _values_root(&root);
        assert!(
            base_entry.owner.definition == definition && diagnostics.is_empty(),
            "TypeError: Completed VALUES output requires its exact typed body."
        );
        let fields = columns
            .iter()
            .map(|column| {
                ProjectCompletedValuesOutputField::new(
                    Arc::clone(&base_entry.owner),
                    column.source(),
                )
            })
            .collect();
        let schema = Arc::clone(
            schema.expect("ValueError: Completed VALUES output requires its typed schema."),
        );
        drop(columns);
        let origin = Arc::new(ProjectValuesGrainOrigin {
            witness: root.clone(),
        });
        let output = Arc::new(Self {
            base_entry,
            root,
            fields,
            schema,
            row_domain: ProjectCompletedRowDomain::new(
                ProjectCompletedRowDomainKind::Values,
                None,
                None,
                None,
                Vec::new(),
            ),
            origin,
            uniqueness: (),
            ordering: (),
            limit: (),
        });
        output.validate();
        output
    }
    /// py: line 2088
    pub fn owner(&self) -> Arc<ProjectDeclarationOccurrence> {
        Arc::clone(&self.base_entry.owner)
    }
    /// py: line 2092
    pub fn dependencies(&self) -> Vec<Arc<ProjectCompletionDependency>> {
        self.base_entry.dependencies.clone()
    }
    /// py: line 2095
    pub fn validate(&self) {
        use crate::py::ProjectValuesRelationOrProjectTableFunctionRelationEtce9cafe as Root;
        let owner = self.owner();
        let (columns, _, _, _) = _values_root(&self.root);
        let valid =
            self.base_entry.dependencies.is_empty()
                && matches!(
                owner.definition,
                crate::py::DefinitionOrValuesRelationDefEtcab6652::ValuesRelationDef(_)
                    | crate::py::DefinitionOrValuesRelationDefEtcab6652::TableFunctionRelationDef(_)
                    | crate::py::DefinitionOrValuesRelationDefEtcab6652::UnnestRelationDef(_)
            ) && self.fields.len() == columns.len()
                && self.fields.iter().zip(&columns).all(|(field, column)| {
                    Arc::ptr_eq(&field.owner, &owner)
                        && field.is_source(column)
                        && self
                            .schema
                            .fields
                            .get(&field.output_name)
                            .is_some_and(|member| Arc::ptr_eq(member, &field.field))
                        && Arc::ptr_eq(&field.field, column.field())
                })
                && self
                    .schema
                    .fields
                    .keys()
                    .eq(self.fields.iter().map(|field| &field.output_name))
                && self.row_domain.kind == ProjectCompletedRowDomainKind::Values
                && self.origin.witness == self.root
                && match &self.root {
                    Root::ProjectUnnestRelation(root) => {
                        self.fields.len() == root.fact.element_fields.len()
                            && self
                                .fields
                                .iter()
                                .zip(&root.fact.element_fields)
                                .all(|(field, identity)| *field.identity == **identity)
                    }
                    _ => true,
                };
        assert!(
            valid,
            "ValueError: Completed VALUES output lost its exact typed header."
        );
    }
}

crate::project_str_enum! {
    /// py: `_project/project_final_outputs.py:2119`
    ProjectEffectiveOutputCompletionTerminalReason {
        /// `CURRENT_JOIN_CONDITION_NON_CONCRETE`
        CurrentJoinConditionNonConcrete = "current_join_condition_non_concrete",
        /// `CURRENT_JOIN_INPUT_NON_CONCRETE`
        CurrentJoinInputNonConcrete = "current_join_input_non_concrete",
        /// `CURRENT_JOIN_TAIL_NON_CONCRETE`
        CurrentJoinTailNonConcrete = "current_join_tail_non_concrete",
        /// `JOINED_QUALIFY_NON_CONCRETE`
        JoinedQualifyNonConcrete = "joined_qualify_non_concrete",
        /// `UPSTREAM_EFFECTIVE_OUTPUT_NON_CONCRETE`
        UpstreamEffectiveOutputNonConcrete = "upstream_effective_output_non_concrete",
        /// `LET_NON_CONCRETE`
        LetNonConcrete = "let_non_concrete",
        /// `WHERE_NON_CONCRETE`
        WhereNonConcrete = "where_non_concrete",
        /// `AGGREGATION_NON_CONCRETE`
        AggregationNonConcrete = "aggregation_non_concrete",
        /// `WINDOW_NON_CONCRETE`
        WindowNonConcrete = "window_non_concrete",
        /// `QUALIFY_NON_CONCRETE`
        QualifyNonConcrete = "qualify_non_concrete",
        /// `PROJECTION_NON_CONCRETE`
        ProjectionNonConcrete = "projection_non_concrete",
        /// `ORDER_NON_CONCRETE`
        OrderNonConcrete = "order_non_concrete",
        /// `LIMIT_NON_CONCRETE`
        LimitNonConcrete = "limit_non_concrete",
        /// `DISTINCT_NON_CONCRETE`
        DistinctNonConcrete = "distinct_non_concrete",
        /// `SET_NON_CONCRETE`
        SetNonConcrete = "set_non_concrete",
    }
}

/// Python `is` on a blocker's payload.
pub trait SameObject {
    fn same(&self, other: &Self) -> bool;
}
impl<T: ?Sized> SameObject for Arc<T> {
    fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(self, other)
    }
}
impl<T> SameObject for Id<T> {
    fn same(&self, other: &Self) -> bool {
        self == other
    }
}
impl<T: SameObject> SameObject for Vec<T> {
    /// A retained tuple: the same members in the same order.
    fn same(&self, other: &Self) -> bool {
        self.len() == other.len() && self.iter().zip(other).all(|(left, right)| left.same(right))
    }
}

/// `ProjectCompletionBlocker`: Python's `blocker: object` of a completion terminal and its
/// no-JOIN replay root, closed over every object a builder stops on. `==` is Python `is`;
/// `class_name` is `type(blocker).__name__`.
macro_rules! completion_blocker {
    ($($variant:ident($ty:ty) $(= $class:literal)?),* $(,)?) => {
        #[derive(Clone)]
        pub enum ProjectCompletionBlocker {
            $($variant($ty)),*
        }
        impl ProjectCompletionBlocker {
            /// `type(blocker).__name__`.
            #[must_use]
            pub fn class_name(&self) -> &'static str {
                match self {
                    $(Self::$variant(_) => completion_blocker!(@class $variant $($class)?)),*
                }
            }
        }
        impl PartialEq for ProjectCompletionBlocker {
            fn eq(&self, other: &Self) -> bool {
                match (self, other) {
                    $((Self::$variant(left), Self::$variant(right)) => left.same(right),)*
                    _ => false,
                }
            }
        }
        impl Eq for ProjectCompletionBlocker {}
        impl std::fmt::Debug for ProjectCompletionBlocker {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.class_name())
            }
        }
    };
    (@class $variant:ident $class:literal) => { $class };
    (@class $variant:ident) => { stringify!($variant) };
}
completion_blocker! {
    ProjectConcreteJoinedWindowStage(
        Arc<crate::_project::project_joined_windows::ProjectConcreteJoinedWindowStage>
    ),
    ProjectConcreteJoinedAggregation(
        Arc<crate::_project::project_joined_aggregation::ProjectConcreteJoinedAggregation>
    ),
    ProjectModuleCollectReadFact(
        Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleCollectReadFact>
    ),
    ProjectRelationOrdering(Arc<ProjectRelationOrdering>),
    ProjectNonConcreteRelationOrdering(Arc<ProjectNonConcreteRelationOrdering>),
    ProjectScalarReferenceResolution(
        Arc<crate::_project::project_scalar_references::ProjectScalarReferenceResolution>
    ),
    ProjectConcreteJoinedNamespaceExpression(
        Arc<crate::_project::project_scalar_namespaces::ProjectConcreteJoinedNamespaceExpression>
    ),
    ProjectNonConcreteJoinedNamespaceExpression(
        Arc<crate::_project::project_scalar_namespaces::ProjectNonConcreteJoinedNamespaceExpression>
    ),
    ProjectSelectedWindowResultBinding(
        Arc<crate::_project::project_joined_windows::ProjectSelectedWindowResultBinding>
    ),
    ProjectJoinedStageOutputOccurrence(
        Arc<crate::_project::project_joined_aggregation::ProjectJoinedStageOutputOccurrence>
    ),
    ProjectNonConcreteJoinedQualify(
        Arc<crate::_project::project_joined_qualify::ProjectNonConcreteJoinedQualify>
    ),
    ProjectNonConcreteRelationLimit(Arc<ProjectNonConcreteRelationLimit>),
    ProjectDistinctUnsupported(Arc<ProjectDistinctUnsupported>),
    ProjectRelationLetScopeFacts(
        Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>
    ),
    ProjectNoJoinScalarExpression(Arc<ProjectNoJoinScalarExpression>),
    ProjectNoJoinGroupedOutput(Arc<ProjectNoJoinGroupedOutput>),
    ProjectModuleWindowOutputFact(
        Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleWindowOutputFact>
    ),
    ProjectModuleNestedCarryFact(
        Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleNestedCarryFact>
    ),
    // The ANY values of a refused `let:` binding (a tuple).
    AnyValues(Vec<Arc<crate::_project::existence_values::ProjectAnyValue>>) = "tuple",
    NamedWindowResolutionFailure(
        Arc<pietto_semantic::semantic::window_semantics::NamedWindowResolutionFailure>
    ),
    ProjectNoJoinQualify(Arc<ProjectNoJoinQualify>),
    ProjectConcreteNoJoinWhere(Arc<ProjectConcreteNoJoinWhere>),
    // The selected window outputs (`window_outputs`, a tuple) when one is missing.
    WindowOutputs(
        Vec<Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleWindowOutputFact>>
    ) = "tuple",
    // A SELECT item whose nested carry is refused (`_no_join_carry`).
    SelectItem(Id<SelectItem>),
    ProjectAggregateGroupedClauseReadiness(
        Arc<crate::_project::aggregate_grouped_clause_facts::ProjectAggregateGroupedClauseReadiness>
    ),
    ProjectRelationRowSchemaState(Arc<crate::_project::model::ProjectRelationRowSchemaState>),
    SatisfyingClause(Id<pietto_ast::ast_nodes::SatisfyingClause>),
    // `definition.select_items`.
    SelectItems(Vec<Id<pietto_ast::ast_nodes::SelectItem>>) = "tuple",
    // The upstream terminal (`UPSTREAM_EFFECTIVE_OUTPUT_NON_CONCRETE`).
    ProjectEffectiveOutputTerminal(
        Arc<crate::_project::project_completion::ProjectEffectiveOutputTerminal>
    ),
    ProjectEffectiveOutputCompletionTerminal(Arc<ProjectEffectiveOutputCompletionTerminal>),
    ProjectSetFailure(Arc<crate::_project::project_set_operations::ProjectSetFailure>),
    ProjectCurrentJoinInputFailure(
        Arc<crate::_project::project_current_join_inputs::ProjectCurrentJoinInputFailure>
    ),
    // The unready JOIN conditions.
    JoinConditions(Vec<Arc<crate::_project::project_join_conditions::ProjectJoinCondition>>) = "tuple",
    ProjectNonConcreteJoinedRowSemantics(
        Arc<crate::_project::project_joined_row_semantics::ProjectNonConcreteJoinedRowSemantics>
    ),
}

/// py: `_project/project_final_outputs.py:2138`
pub struct ProjectEffectiveOutputCompletionTerminal {
    pub owner: Arc<ProjectDeclarationOccurrence>,
    pub base_entry: ProjectEffectiveOutputEntry,
    pub reason: ProjectEffectiveOutputCompletionTerminalReason,
    pub blocker: ProjectCompletionBlocker,
    pub dependencies: Vec<Arc<ProjectCompletionDependency>>,
    pub joined_qualify: Option<crate::_project::project_joined_qualify::ProjectJoinedQualifyResult>,
    pub replay_root: Option<Arc<ProjectNoJoinReplayRoot>>,
    pub upstream_entry: Option<ProjectEffectiveOutputCompletionEntry>,
    pub diagnostics: Vec<Arc<Diagnostic>>,
    pub current_region:
        Option<Arc<crate::_project::project_current_joins::ProjectCurrentJoinRegion>>,
    pub current_inputs:
        Option<Arc<crate::_project::project_current_join_inputs::ProjectCurrentJoinInputScope>>,
    /// The relation analysed past its refused WHERE or `let:` clause, for the
    /// diagnostics of its later clauses only; never an output. shortcut: only a
    /// terminal twin is kept, as its one reader (`_twin_diagnostics`) reads no
    /// other; keep the completed one too if a reader ever needs it.
    pub twin: Option<Arc<ProjectEffectiveOutputCompletionTerminal>>,
    pub output: (),
}
pyvalue::identity_eq!(ProjectEffectiveOutputCompletionTerminal);
impl ProjectEffectiveOutputCompletionTerminal {
    /// py: line 2138 (with the `__post_init__` of line 2179)
    pub fn new(
        owner: Arc<ProjectDeclarationOccurrence>,
        base_entry: ProjectEffectiveOutputEntry,
        reason: ProjectEffectiveOutputCompletionTerminalReason,
        blocker: ProjectCompletionBlocker,
        dependencies: Vec<Arc<ProjectCompletionDependency>>,
        joined_qualify: Option<crate::_project::project_joined_qualify::ProjectJoinedQualifyResult>,
        replay_root: Option<Arc<ProjectNoJoinReplayRoot>>,
        upstream_entry: Option<ProjectEffectiveOutputCompletionEntry>,
        diagnostics: Vec<Arc<Diagnostic>>,
        current_region: Option<
            Arc<crate::_project::project_current_joins::ProjectCurrentJoinRegion>,
        >,
        current_inputs: Option<
            Arc<crate::_project::project_current_join_inputs::ProjectCurrentJoinInputScope>,
        >,
        twin: Option<Arc<ProjectEffectiveOutputCompletionTerminal>>,
    ) -> Arc<Self> {
        let result = Arc::new(Self {
            owner,
            base_entry,
            reason,
            blocker,
            dependencies,
            joined_qualify,
            replay_root,
            upstream_entry,
            diagnostics,
            current_region,
            current_inputs,
            twin,
            output: (),
        });
        result.__post_init__();
        result
    }

    /// py: line 2179
    pub fn __post_init__(self: &Arc<Self>) {
        use crate::_project::project_completion::{
            ProjectEffectiveOutputEntry as Base, ProjectEffectiveOutputTerminalReason,
        };
        use crate::_project::project_joined_qualify::ProjectJoinedQualifyResult as Qualify;
        use ProjectCompletionBlocker as Blocker;
        use ProjectEffectiveOutputCompletionEntry as Entry;
        use ProjectEffectiveOutputCompletionTerminalReason as Reason;
        assert!(
            Arc::ptr_eq(&self.base_entry.owner(), &self.owner)
                && self.dependencies.same(&self.base_entry.dependencies()),
            "ValueError: Completion terminal requires exact base authority."
        );
        if self.reason == Reason::SetNonConcrete {
            let valid = matches!(
                self.owner.definition,
                DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::SetRelationDef(_))
            ) && match &self.blocker {
                Blocker::ProjectSetFailure(failure) => {
                    failure.scope.base_entry == self.base_entry
                        && failure.diagnostics.same(&self.diagnostics)
                }
                _ => false,
            } && self.joined_qualify.is_none()
                && self.replay_root.is_none()
                && self.upstream_entry.is_none()
                && self.current_region.is_none()
                && self.current_inputs.is_none();
            assert!(
                valid,
                "ValueError: Set terminal requires its exact failure scope and no partial output."
            );
            return;
        }
        if self.current_region.is_some() {
            _validate_current_terminal(self);
            return;
        }
        if let Some(current_inputs) = &self.current_inputs {
            assert!(
                Arc::ptr_eq(&current_inputs.ledger.owner, &self.owner)
                    && self.joined_qualify.is_none()
                    && self.replay_root.is_none()
                    && self.upstream_entry.is_none(),
                "ValueError: Current input terminal requires its exact complete blocker scope."
            );
            let valid = if self.reason == Reason::CurrentJoinInputNonConcrete {
                matches!(&self.blocker, Blocker::ProjectCurrentJoinInputFailure(failure)
                    if Arc::ptr_eq(&failure.scope, current_inputs))
            } else {
                self.reason == Reason::CurrentJoinConditionNonConcrete
                    && matches!(&self.blocker, Blocker::JoinConditions(conditions)
                    if !conditions.is_empty()
                        && conditions.iter().all(|item| {
                            !item.ready && Arc::ptr_eq(&item.ledger, &current_inputs.ledger)
                        }))
            };
            assert!(
                valid,
                "ValueError: Current terminal must retain its exact input/condition failure."
            );
            return;
        }
        let joined_tail = matches!(&self.base_entry, Base::ProjectEffectiveOutputTerminal(base)
            if base.reason == ProjectEffectiveOutputTerminalReason::JoinedTailPending);
        if joined_tail {
            let Some(result) = &self.joined_qualify else {
                panic!("ValueError: Joined completion terminal requires an exact Slice-11 result.");
            };
            assert!(
                Arc::ptr_eq(&_joined_result_owner(result), &self.owner)
                    && self.replay_root.is_none()
                    && self.upstream_entry.is_none(),
                "ValueError: Joined completion terminal requires an exact Slice-11 result."
            );
            if self.reason == Reason::JoinedQualifyNonConcrete {
                assert!(
                    matches!((result, &self.blocker), (
                        Qualify::ProjectNonConcreteJoinedQualify(result),
                        Blocker::ProjectNonConcreteJoinedQualify(blocker),
                    ) if Arc::ptr_eq(result, blocker)),
                    "ValueError: Joined terminal requires its exact Slice-11 blocker."
                );
            } else {
                assert!(
                    matches!(result, Qualify::ProjectConcreteJoinedQualify(_))
                        && matches!(
                            self.reason,
                            Reason::DistinctNonConcrete
                                | Reason::ProjectionNonConcrete
                                | Reason::OrderNonConcrete
                                | Reason::LimitNonConcrete
                        ),
                    "ValueError: Joined terminal reason requires exact concrete Slice-11 authority."
                );
            }
            return;
        }
        let Some(upstream) = &self.upstream_entry else {
            panic!("ValueError: No-JOIN terminal requires exact upstream authority.");
        };
        assert!(
            self.joined_qualify.is_none() && self.dependencies.len() == 1,
            "ValueError: No-JOIN terminal requires exact upstream authority."
        );
        assert!(
            Arc::ptr_eq(&self.dependencies[0].target, &upstream.owner()),
            "ValueError: No-JOIN terminal lost its exact upstream dependency."
        );
        if self.reason == Reason::UpstreamEffectiveOutputNonConcrete {
            let valid = self.replay_root.is_none()
                && match (upstream, &self.blocker) {
                    (
                        Entry::ProjectEffectiveOutputTerminal(upstream),
                        Blocker::ProjectEffectiveOutputTerminal(blocker),
                    ) => Arc::ptr_eq(upstream, blocker),
                    (
                        Entry::ProjectEffectiveOutputCompletionTerminal(upstream),
                        Blocker::ProjectEffectiveOutputCompletionTerminal(blocker),
                    ) => Arc::ptr_eq(upstream, blocker),
                    _ => false,
                };
            assert!(
                valid,
                "ValueError: Upstream terminal requires exact earlier evidence."
            );
            return;
        }
        assert!(
            !matches!(
                upstream,
                Entry::ProjectEffectiveOutputTerminal(_)
                    | Entry::ProjectEffectiveOutputCompletionTerminal(_)
            ) && self.reason != Reason::JoinedQualifyNonConcrete,
            "ValueError: Local no-JOIN blocker requires concrete upstream evidence."
        );
        assert!(
            self.replay_root.as_ref().is_some_and(|root| {
                Arc::ptr_eq(&root.owner, &self.owner)
                    && root.base_entry == self.base_entry
                    && root.upstream_entry.is_completion_entry(upstream)
                    && root.blocker.as_ref() == Some(&self.blocker)
            }),
            "ValueError: No-JOIN terminal requires its exact local replay blocker."
        );
    }
}

/// py: `_project/project_final_outputs.py:2371`
pub struct ProjectEffectiveJoinInputAuthority {
    pub completion: Arc<crate::_project::project_completion::ProjectCompletion>,
    pub owner: Arc<ProjectDeclarationOccurrence>,
    pub entry: ProjectConcreteEffectiveOutputEntry,
    pub fields: Vec<crate::_project::project_current_join_inputs::ProjectCurrentSourceField>,
    pub historical_properties: Option<
        Arc<crate::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties>,
    >,
}
pyvalue::identity_eq!(ProjectEffectiveJoinInputAuthority);
impl ProjectEffectiveJoinInputAuthority {
    /// py: line 2371 (with the `__post_init__` of line 2382): the authority's input fields
    /// hold it weakly (Python's reference cycle).
    pub fn new(
        completion: Arc<crate::_project::project_completion::ProjectCompletion>,
        entry: ProjectConcreteEffectiveOutputEntry,
    ) -> Arc<Self> {
        #[cfg(feature = "forge-counters")]
        pietto_semantic::forge_counters::hit("ProjectEffectiveJoinInputAuthority.__post_init__");
        use crate::_project::project_current_join_inputs::{
            ProjectCurrentInputField, ProjectCurrentSourceField as Field,
        };
        _validate_effective_input(&completion, &entry);
        let parts = _field_parts(&completion, &entry);
        Arc::new_cyclic(|weak| {
            let (historical_properties, fields) = match &entry {
                ProjectConcreteEffectiveOutputEntry::ProjectExistingEffectiveOutput(existing) => (
                    Some(Arc::clone(&existing.properties)),
                    existing
                        .properties
                        .fields
                        .iter()
                        .map(|field| Field::ProjectIROutputFieldOccurrence(Arc::clone(field)))
                        .collect(),
                ),
                _ => (
                    None,
                    (0..parts.len())
                        .map(|position| {
                            Field::ProjectCurrentInputField(Arc::new(
                                ProjectCurrentInputField::new(
                                    weak.clone(),
                                    i64::try_from(position).expect("a field position fits i64"),
                                    &parts,
                                ),
                            ))
                        })
                        .collect(),
                ),
            };
            Self {
                owner: entry.owner(),
                completion,
                entry,
                fields,
                historical_properties,
            }
        })
    }
    /// py: line 2397
    pub fn validate(&self) {
        #[cfg(feature = "forge-counters")]
        pietto_semantic::forge_counters::hit("ProjectEffectiveJoinInputAuthority.validate");
        _validate_effective_input(&self.completion, &self.entry);
    }
    /// py: line 2426
    pub fn type_sources(
        &self,
        field_position: i64,
    ) -> Vec<Arc<crate::_project::project_row_equivalence::ProjectRowEquivalenceField>> {
        _entry_type_sources(&self.entry, field_position)
    }
    /// py: line 2431
    pub fn field_parts(
        &self,
    ) -> Vec<(
        Arc<crate::_project::model::ProjectModuleRowFieldIdentity>,
        Arc<crate::_project::model::ProjectRowField>,
        crate::py::Witness,
    )> {
        #[cfg(feature = "forge-counters")]
        pietto_semantic::forge_counters::hit("ProjectEffectiveJoinInputAuthority.field_parts");
        self.validate();
        _field_parts(&self.completion, &self.entry)
    }
    /// py: line 2450
    pub fn materialized_properties(
        self: &Arc<Self>,
        ast: &Ast,
        output: &Arc<crate::_project::project_current_join_inputs::ProjectCurrentMaterializedInput>,
        incoming: Option<&Arc<crate::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties>>,
    ) -> Arc<crate::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties>
    {
        _current_input_properties(ast, self, output, incoming)
    }
}

mod authority;
use authority::_validate_effective_input;
pub use authority::{
    _completed_field_source_is_rooted, _entry_replay_root, _entry_row_domain, _field_parts,
    _is_exact_member, _relation_order_source_is_rooted, _same_objects,
    _validate_completed_field_source, _validate_completed_output_root,
    _validate_completed_output_sources, _validate_projection_domain,
    _validate_relation_order_source,
};

/// py: `_project/project_final_outputs.py:2459`
pub struct ProjectCurrentInputGroupedContext {
    pub authority: Arc<ProjectEffectiveJoinInputAuthority>,
    pub node: Arc<crate::_project::project_ir::ProjectIRPlanNodeOccurrence>,
}
pyvalue::identity_eq!(ProjectCurrentInputGroupedContext);
impl ProjectCurrentInputGroupedContext {
    /// py: line 2459 (with the `__post_init__` of line 2465)
    pub fn new(
        authority: Arc<ProjectEffectiveJoinInputAuthority>,
        node: Arc<crate::_project::project_ir::ProjectIRPlanNodeOccurrence>,
    ) -> Arc<Self> {
        let ProjectConcreteEffectiveOutputEntry::ProjectCompletedEffectiveOutput(entry) =
            &authority.entry
        else {
            panic!("ValueError: Grouped input context requires exact completed group evidence.");
        };
        assert!(
            _projection_domain(entry).kind == ProjectCompletedRowDomainKind::Grouped
                && node.anchor.identity
                    == crate::_project::project_ir::_declaration_identity(&authority.owner)
                && Arc::ptr_eq(
                    &node.r#ref.scope,
                    &authority.completion.plan.structural_stage.scope
                ),
            "ValueError: Grouped input context requires exact completed group evidence."
        );
        Arc::new(Self { authority, node })
    }
}
impl crate::_project::project_ir_evaluation_context::ProjectIRGroupedEvaluationContext
    for ProjectCurrentInputGroupedContext
{
}
impl crate::_project::project_ir_evaluation_context::ProjectIRGroupedEvaluationContextMethods
    for ProjectCurrentInputGroupedContext
{
    /// py: line 2480
    fn grouped_operator_node(
        &self,
    ) -> Arc<crate::_project::project_ir::ProjectIRPlanNodeOccurrence> {
        Arc::clone(&self.node)
    }
    /// py: line 2484
    fn grouped_owner(&self) -> Arc<crate::_project::model::ProjectDeclarationOccurrenceIdentity> {
        crate::_project::project_ir::_declaration_identity(&self.authority.owner)
    }
    /// py: line 2488: `_projection_domain(entry).grouped_basis` (only its length is read).
    fn grouped_keys(&self) -> Vec<crate::py::Object> {
        let ProjectConcreteEffectiveOutputEntry::ProjectCompletedEffectiveOutput(entry) =
            &self.authority.entry
        else {
            panic!("TypeError: Grouped input requires completed semantic fields.");
        };
        vec![crate::py::Object; _projection_domain(entry).grouped_basis.len()]
    }
}

/// py: `_project/project_final_outputs.py:2496`
pub struct ProjectCurrentInputGrainAuthority {
    pub source: Arc<ProjectEffectiveJoinInputAuthority>,
    pub incoming:
        Arc<crate::_project::project_ir_relational_properties::ProjectIRProvidedIntrinsicGrain>,
    pub context: Option<Arc<ProjectCurrentInputGroupedContext>>,
}
pyvalue::identity_eq!(ProjectCurrentInputGrainAuthority);
impl crate::_project::project_grain::ProjectGrainOriginAuthority
    for ProjectCurrentInputGrainAuthority
{
}

/// py: `_project/project_final_outputs.py:2502`
pub fn _input_source_class(
    properties: &Arc<
        crate::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties,
    >,
    position: i64,
) -> Arc<crate::_project::project_ir_relational_properties::ProjectIROutputValueClass> {
    let field =
        &properties.fields[usize::try_from(position).expect("a field position is non-negative")];
    let matches: Vec<_> = properties
        .value_classes
        .iter()
        .filter(|group| {
            group
                .members
                .iter()
                .any(|member| Arc::ptr_eq(member, field))
        })
        .collect();
    assert!(
        matches.len() == 1,
        "ValueError: Input image requires an exact incoming value class."
    );
    Arc::clone(matches[0])
}

impl _CurrentJoinBuild {
    /// py: line 8180
    pub fn materialize(
        &mut self,
        ast: &Ast,
        authority: &Arc<ProjectEffectiveJoinInputAuthority>,
    ) -> Arc<crate::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties>
    {
        use crate::_project::project_current_join_inputs::{
            ProjectCurrentInputAuthority, ProjectCurrentMaterializedInput,
        };
        use ProjectConcreteEffectiveOutputEntry as Entry;
        if let Some(historical) = &authority.historical_properties {
            return Arc::clone(historical);
        }
        if let Some((result, properties)) = self.materialized.get(&authority.entry) {
            assert!(
                result.has_properties(properties)
                    && matches!(&result.authority,
                    ProjectCurrentInputAuthority::ProjectEffectiveJoinInputAuthority(item)
                        if Arc::ptr_eq(item, authority)),
                "ValueError: Current materialization cannot replace its exact producer."
            );
            return Arc::clone(properties);
        }
        let (set_inputs, incoming) = match &authority.entry {
            Entry::ProjectCompletedSetOutput(entry) => (
                entry
                    .root
                    .uses
                    .iter()
                    .map(|operand| self.materialize(ast, &operand.authority))
                    .collect(),
                None,
            ),
            Entry::ProjectCompletedEffectiveOutput(entry) => match &entry.root {
                ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(root) => {
                    let provider = self.provider(&root.upstream_entry);
                    (Vec::new(), Some(self.materialize(ast, &provider)))
                }
                ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(_) => (Vec::new(), None),
            },
            Entry::ProjectCompletedValuesOutput(_) => (Vec::new(), None),
            Entry::ProjectExistingEffectiveOutput(_) => {
                panic!("TypeError: Materialization requires a completed producer.")
            }
        };
        let (result, properties) = ProjectCurrentMaterializedInput::new(
            ast,
            ProjectCurrentInputAuthority::ProjectEffectiveJoinInputAuthority(Arc::clone(authority)),
            Arc::clone(&self.allocation),
            incoming,
            set_inputs,
        );
        self.materialized.insert(
            authority.entry.clone(),
            (Arc::clone(&result), Arc::clone(&properties)),
        );
        self.events.push(
            crate::py::ProjectCurrentMaterializedInputOrProjectCurrentJoinRegion::ProjectCurrentMaterializedInput(
                Arc::clone(&result),
            ),
        );
        self.allocation = Arc::clone(&result.ending_allocation);
        properties
    }
}

/// py: `_project/project_final_outputs.py:2515`
pub fn _current_input_properties(
    ast: &Ast,
    authority: &Arc<ProjectEffectiveJoinInputAuthority>,
    output: &Arc<crate::_project::project_current_join_inputs::ProjectCurrentMaterializedInput>,
    incoming: Option<
        &Arc<
            crate::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties,
        >,
    >,
) -> Arc<crate::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties> {
    use crate::_project::project_current_join_inputs::{
        ProjectCurrentInputAuthority, materialized_input,
    };
    use crate::_project::project_grain::{
        ProjectGrainBasisState as State, ProjectGrainDependencyFact, ProjectGrainDomainFactor,
        ProjectGrainFactorIdentity, ProjectGroupedGrainFactorIdentity,
        ProjectRelationGrainFactorIdentity,
    };
    use crate::_project::project_ir_relational_properties as props;
    use ProjectConcreteEffectiveOutputEntry as Entry;
    let row_output = props::ProjectIRRelationalRowOutput::ProjectIRRelationalRowOutputExtension(
        Arc::clone(output) as Arc<dyn props::ProjectIRRelationalRowOutputExtension>,
    );
    let own_authority = matches!(&output.authority,
        ProjectCurrentInputAuthority::ProjectEffectiveJoinInputAuthority(item) if Arc::ptr_eq(item, authority));
    let entry = match &authority.entry {
        Entry::ProjectCompletedValuesOutput(entry) => {
            assert!(
                own_authority && incoming.is_none() && output.set_inputs.is_empty(),
                "ValueError: VALUES materialization reads no input properties."
            );
            let fields = props::_field_occurrences(&row_output);
            let classes = props::_singleton_classes(&row_output, &fields);
            let grain = props::ProjectIRProvidedIntrinsicGrain::make(
                &row_output,
                State::Unknown,
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Arc::clone(&entry.origin) as _,
                crate::py::Witness::of(authority),
            );
            return props::ProjectIROutputRelationalProperties::make(
                &row_output,
                fields,
                classes,
                Vec::new(),
                Vec::new(),
                grain,
            );
        }
        Entry::ProjectCompletedSetOutput(entry) => {
            assert!(
                own_authority
                    && incoming.is_none()
                    && output.set_inputs.len() == entry.root.uses.len(),
                "ValueError: Set materialization requires its exact operand property tuple."
            );
            for (operand, properties) in entry.root.uses.iter().zip(&output.set_inputs) {
                let valid = match &operand.authority.historical_properties {
                    Some(historical) => Arc::ptr_eq(properties, historical),
                    None => materialized_input(&properties.output).is_some_and(|input| {
                        matches!(&input.authority,
                            ProjectCurrentInputAuthority::ProjectEffectiveJoinInputAuthority(item)
                                if Arc::ptr_eq(item, &operand.authority))
                            && input.has_properties(properties)
                    }),
                };
                assert!(
                    valid,
                    "ValueError: Set properties cannot borrow another operand producer."
                );
            }
            let origin = entry
                .row_domain
                .set_origin
                .as_ref()
                .expect("ValueError: Set materialization lost its exact grain origin.");
            return props::transfer_set_properties(ast, &row_output, &output.set_inputs, origin);
        }
        Entry::ProjectCompletedEffectiveOutput(entry) => {
            assert!(
                output.set_inputs.is_empty(),
                "ValueError: SELECT materialization cannot acquire set operand properties."
            );
            assert!(
                own_authority,
                "ValueError: Current input properties require the exact completed producer."
            );
            entry
        }
        Entry::ProjectExistingEffectiveOutput(_) => {
            assert!(
                output.set_inputs.is_empty(),
                "ValueError: SELECT materialization cannot acquire set operand properties."
            );
            panic!("ValueError: Current input properties require the exact completed producer.");
        }
    };
    let incoming = match &entry.root {
        ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(root) => {
            let source = root
                .window_stage
                .input_aggregation
                .input_filter
                .joined_semantics
                .property_bridge
                .relational();
            assert!(
                incoming.is_none_or(|incoming| Arc::ptr_eq(incoming, &source)),
                "ValueError: Current joined input cannot substitute its property root."
            );
            source
        }
        ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(root) => {
            let incoming =
                Arc::clone(incoming.expect(
                    "ValueError: Replayed input properties require an exact upstream image.",
                ));
            let valid = match &root.upstream_entry {
                Entry::ProjectExistingEffectiveOutput(upstream) => {
                    Arc::ptr_eq(&incoming, &upstream.properties)
                }
                upstream => materialized_input(&incoming.output).is_some_and(|input| {
                    input.authority.entry() == *upstream && input.has_properties(&incoming)
                }),
            };
            assert!(
                valid,
                "ValueError: Current replay input cannot borrow a stale upstream image."
            );
            // The input's keys of the rows its own WHERE keeps.
            props::with_where_fixed(
                ast,
                &incoming,
                &root.owner,
                Some(&root.let_scope),
                props::ProjectIRSupport::Opaque(crate::py::Witness::of(authority)),
            )
        }
    };
    let name_of = |expression: Expr| match expression {
        Expr::NameExpr(id) => Some(ast.get(id).name.clone()),
        Expr::DottedNameExpr(id) => ast.get(id).parts.last().cloned(),
        _ => None,
    };
    let fields = props::_field_occurrences(&row_output);
    let mut domain = Arc::clone(&entry.row_domain);
    let distinct = domain.distinct.clone();
    if let Some(distinct) = &distinct {
        domain = Arc::clone(&distinct.input_domain);
    }
    let original = Arc::clone(&incoming.grain);
    let (classes, keys, fds, grain) = if domain.kind == ProjectCompletedRowDomainKind::Preserved {
        let source_classes: Vec<_> = entry
            .fields
            .iter()
            .map(|selected| {
                let mut position = None;
                match (&selected.source, &entry.root) {
                    (ProjectCompletedOutputSource::ProjectConcreteJoinedNamespaceExpression(source), _)
                        if matches!(source.expression, Expr::NameExpr(_) | Expr::DottedNameExpr(_))
                            && source.resolutions.len() == 1 =>
                    {
                        if let crate::_project::project_scalar_namespaces::ProjectJoinedNamespaceReferenceResolution::ProjectScalarReferenceResolution(resolution) = &source.resolutions[0]
                            && let Some(target) = &resolution.target
                        {
                            position = Some(target.position);
                        }
                    }
                    (
                        ProjectCompletedOutputSource::ProjectNoJoinScalarExpression(source),
                        ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(root),
                    ) if matches!(source.expression, Expr::NameExpr(_) | Expr::DottedNameExpr(_)) => {
                        // A selected `let` name that renames an input field selects
                        // that field, as P11's group-key candidate reads it.
                        let expression = match source.expression {
                            Expr::NameExpr(id) => crate::_project::aggregate_grouped_clause_facts::_effective_field_let_expression(
                                ast,
                                id,
                                &root.let_scope.binding_expressions,
                                &Default::default(),
                            )
                            .map(|effective| match effective {
                                crate::py::NameExprOrDottedNameExpr::NameExpr(id) => Expr::NameExpr(id),
                                crate::py::NameExprOrDottedNameExpr::DottedNameExpr(id) => Expr::DottedNameExpr(id),
                            }),
                            other => Some(other),
                        };
                        let name = expression.map(|expression| name_of(expression).expect("a name or dotted name"));
                        if let (Some(expression), Some(name)) = (expression, name)
                            && (!matches!(expression, Expr::NameExpr(_))
                                || !root.let_scope.value_types.contains_key(&name))
                        {
                            let member = root.input_schema.fields.get(&name);
                            let matches: Vec<usize> = incoming
                                .fields
                                .iter()
                                .enumerate()
                                .filter(|(_, value)| member.is_some_and(|member| Arc::ptr_eq(&value.evidence, member)))
                                .map(|(i, _)| i)
                                .collect();
                            if let [found] = matches[..] {
                                position = Some(found as i64);
                            }
                        }
                    }
                    _ => {}
                }
                position.map(|position| _input_source_class(&incoming, position))
            })
            .collect();
        let (classes, images) = props::_projection_classes_from_sources(
            &incoming,
            &row_output,
            &fields,
            &source_classes,
        );
        let (keys, fds) = props::_image_keys_and_fds(
            &incoming,
            &row_output,
            &classes,
            &images,
            Some(crate::py::Witness::of(authority)),
            false,
        );
        let grain = original.preserving(
            &row_output,
            Arc::clone(&original.origin_set),
            crate::py::Witness::of(authority),
        );
        (classes, keys, fds, grain)
    } else {
        let mut classes = props::_singleton_classes(&row_output, &fields);
        let context = (domain.kind == ProjectCompletedRowDomainKind::Grouped).then(|| {
            ProjectCurrentInputGroupedContext::new(Arc::clone(authority), Arc::clone(&output.node))
        });
        let origins = Arc::new(ProjectCurrentInputGrainAuthority {
            source: Arc::clone(authority),
            incoming: Arc::clone(&original),
            context: context.clone(),
        });
        let mut dependencies = original.dependencies.clone();
        let (active, factors, keys, state) = match &context {
            None => (
                Vec::new(),
                original.factors.clone(),
                Vec::new(),
                State::Global,
            ),
            Some(context) => {
                use crate::_project::project_ir_evaluation_context::ProjectIRGroupedEvaluationContextMethods;
                let factor = ProjectGrainFactorIdentity::ProjectGroupedGrainFactorIdentity(
                    ProjectGroupedGrainFactorIdentity::new(
                        context.grouped_owner(),
                        Arc::clone(&output.node.r#ref),
                        Arc::clone(context) as _,
                    ),
                );
                let active = vec![factor.clone()];
                let mut factors = original.factors.clone();
                factors.push(Arc::new(ProjectGrainDomainFactor { identity: factor }));
                let several_sets = props::has_grouping_sets(ast, &entry.owner.definition);
                if !original.active.is_empty() && !several_sets {
                    let fact = ProjectGrainDependencyFact {
                        determinants: original.active.clone(),
                        dependents: active.clone(),
                        relied: Relied::default(),
                    };
                    fact.__post_init__();
                    dependencies.push(Arc::new(fact));
                }
                // Every selected output that projects one GROUP BY key is one
                // member of that key's value class, however the selection spells
                // it, as the query-block IR and the compiled replay read it.
                let mut members: Vec<Vec<Arc<props::ProjectIROutputFieldOccurrence>>> =
                    vec![Vec::new(); domain.grouped_basis.len()];
                for (position, selected) in entry.fields.iter().enumerate() {
                    let Some(basis) = _selected_group_basis(&entry.root, &domain, selected) else {
                        continue;
                    };
                    let index: Vec<usize> = domain
                        .grouped_basis
                        .iter()
                        .enumerate()
                        .filter(|(_, item)| _same_basis(item, &basis))
                        .map(|(i, _)| i)
                        .collect();
                    if let [index] = index[..] {
                        members[index].push(Arc::clone(&fields[position]));
                    }
                }
                let replay = matches!(
                    entry.root,
                    ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(_)
                );
                let input_class = |evidence: &Arc<crate::_project::model::ProjectRowField>| {
                    incoming
                        .value_classes
                        .iter()
                        .find(|value| {
                            value
                                .members
                                .iter()
                                .any(|member| Arc::ptr_eq(&member.evidence, evidence))
                        })
                        .cloned()
                };
                // A body without JOIN has the links of its GROUP BY keys
                // (`group_key_links`); a JOIN query's keys read no input class.
                let mut sources = vec![None; members.len()];
                let mut links = None;
                if let ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(root) = &entry.root
                    && let Some(readiness) = &root.aggregate_readiness
                {
                    let (found, equal, constant) =
                        crate::_project::aggregate_grouped_clause_facts::group_key_links(
                            ast,
                            readiness,
                            Some(&root.let_scope),
                        );
                    sources = found;
                    links = Some((equal, constant));
                }
                let key_inputs: Vec<_> = sources
                    .iter()
                    .map(|source| source.as_ref().and_then(input_class))
                    .collect();
                // The class each key compares itself, not through a closed form.
                let compared: Vec<_> =
                    domain
                        .grouped_basis
                        .iter()
                        .map(|item| match item {
                            ProjectGroupedRowDomainBasis::ProjectRelationClauseDependencyFact(
                                fact,
                            ) if replay => input_class(&fact.target_field),
                            _ => None,
                        })
                        .collect();
                let (grouped_classes, keys) = props::grouped_key_classes(
                    &row_output,
                    &fields,
                    (!several_sets).then_some(&members[..]),
                    &key_inputs,
                    &incoming,
                    &[
                        props::ProjectIRSupport::Opaque(crate::py::Witness::of(authority)),
                        props::ProjectIRSupport::GroupedContext(Arc::clone(context) as _),
                    ],
                    links
                        .as_ref()
                        .map(|(equal, constant)| (&equal[..], &constant[..])),
                    Some(&compared),
                );
                classes = grouped_classes;
                (active, factors, keys, State::Factorized)
            }
        };
        let fds = props::_key_fds(&row_output, &classes, &keys, Vec::new());
        let witness = crate::py::Witness::of(&origins);
        let grain = props::ProjectIRProvidedIntrinsicGrain::make(
            &row_output,
            state,
            factors,
            active,
            dependencies,
            origins,
            witness,
        );
        (classes, keys, fds, grain)
    };
    let grain = grain.finished(|| {
        ProjectGrainFactorIdentity::ProjectRelationGrainFactorIdentity(
            ProjectRelationGrainFactorIdentity::new(
                crate::_project::project_ir::_declaration_identity(&entry.owner),
            ),
        )
    });
    let grain = match &distinct {
        Some(distinct) => props::distinct_output_grain(
            &row_output,
            &crate::py::ProjectDistinctGrainOriginOrCompiledGrainChange::ProjectDistinctGrainOrigin(
                Arc::clone(&distinct.origin),
            ),
            crate::py::Witness::of(authority),
        ),
        None => grain,
    };
    let properties = props::ProjectIROutputRelationalProperties::make(
        &row_output,
        fields,
        classes,
        keys,
        fds,
        grain,
    );
    let mut properties = match &distinct {
        None => properties,
        Some(distinct) => props::with_distinct_row_key(
            &properties,
            props::ProjectIRSupport::Opaque(crate::py::Witness::of(&distinct.origin)),
        ),
    };
    if let Some(limit) = &entry.limit
        && props::limit_at_most_one(ast, &limit.owner)
    {
        properties = props::with_at_most_one_row(
            &properties,
            props::ProjectIRSupport::Opaque(crate::py::Witness::of(limit)),
        );
    }
    properties
}

mod joins;
pub use joins::{
    _current_region_for_result, _joined_consumer, _joined_result_owner, _joined_row_domain,
    _promoted_scalar_producer, joined_let_twin,
};
use joins::{_let_twin_output, _row_filter_of, _same_basis, _selected_group_basis, _twin_output};

/// py: `_project/project_final_outputs.py:2954`
pub fn _derived_definition(owner: &Arc<ProjectDeclarationOccurrence>) -> _DerivedRelation {
    match &owner.definition {
        DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::TableDef(id)) => {
            _DerivedRelation::TableDef(*id)
        }
        DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::QueryDef(id)) => {
            _DerivedRelation::QueryDef(*id)
        }
        _ => panic!("TypeError: Final relation semantics require a table or query owner."),
    }
}

/// `definition.limit_clause`.
fn _limit_clause(ast: &Ast, definition: &_DerivedRelation) -> Option<Id<LimitClause>> {
    match *definition {
        _DerivedRelation::TableDef(id) => ast.get(id).limit_clause,
        _DerivedRelation::QueryDef(id) => ast.get(id).limit_clause,
    }
}

/// py: `_project/project_final_outputs.py:2964`
pub fn _source_location(ast: &Ast, expression: Expr) -> Arc<SourceLocation> {
    let span = ast
        .node(expression.raw())
        .span()
        .expect("an expression is a Node");
    Arc::new(SourceLocation::new(
        span.path.as_deref().cloned(),
        span.line.into(),
        span.column.into(),
        Some(span.end_line.into()),
        Some(span.end_column.into()),
    ))
}

/// py: `_project/project_final_outputs.py:3103`
pub fn _collect_read(
    ast: &Ast,
    completion: &Arc<crate::_project::project_completion::ProjectCompletion>,
    owner: &Arc<ProjectDeclarationOccurrence>,
    expression: Id<pietto_ast::ast_nodes::CollectRelationExpr>,
) -> Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleCollectReadFact> {
    let matches: Vec<_> = _semantic_facts(completion, owner)
        .collect_reads
        .iter()
        .filter(|item| item.expression(ast) == expression)
        .cloned()
        .collect();
    assert!(
        matches.len() == 1,
        "ValueError: A Collect SELECT item requires its one read fact."
    );
    matches.into_iter().next().expect("one match")
}

/// py: `_project/project_final_outputs.py:3120`
///
/// The collected let's ORDER BY as its completion resolves it (D-S04-4 R4).
pub fn collect_read_ordering(
    ast: &Ast,
    read: &Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleCollectReadFact>,
) -> ProjectRelationOrderingResult {
    use ProjectRelationOrderingResult as Result;
    let Some(target) = &read.target else {
        return Result::None;
    };
    if let Some(row) = &target.completed_row {
        return (row.ordering.clone()).map_or(Result::None, Result::ProjectRelationOrdering);
    }
    let (Some(input_state), Some(let_scope)) = (&target.input_state, &target.let_scope_facts)
    else {
        return Result::None;
    };
    let Some(input_schema) = &input_state.schema else {
        return Result::None;
    };
    let definition = _derived_definition(&target.owner);
    let nested = &target.nested_references.order;
    let ordering = _no_join_relation_ordering(
        ast,
        &target.owner,
        input_schema,
        let_scope,
        crate::_project::project_joined_aggregation::_mode(ast, &_table_or_query(&definition)),
        &target.clause_dependencies,
        &target.window_outputs,
        &existing_outputs(target),
        nested,
    );
    match &ordering {
        Result::ProjectRelationOrdering(concrete) if !nested.is_empty() => {
            Result::ProjectNonConcreteRelationOrdering(ProjectNonConcreteRelationOrdering::new(
                ast,
                Arc::clone(&target.owner),
                concrete.clause,
                ProjectRelationOrderingNonConcreteReason::ExpressionNonConcrete,
                ProjectRelationOrderingBlocker::Ordering(Arc::clone(concrete)),
                nested.clone(),
            ))
        }
        Result::ProjectNonConcreteRelationOrdering(refused) => {
            if let ProjectRelationOrderingBlocker::NoJoinScalar(blocker) = &refused.blocker
                && _no_join_fallback_is_absent(ast, blocker)
                && let Expr::NameExpr(name) = blocker.expression
                && derived!(ast, &definition, select_items)
                    .iter()
                    .any(|&item| {
                        crate::_project::model::_projection_output_name(ast, item).as_deref()
                            == Some(ast.get(name).name.as_str())
                    })
            {
                return Result::ProjectNonConcreteRelationOrdering(
                    ProjectNonConcreteRelationOrdering::new(
                        ast,
                        Arc::clone(&refused.owner),
                        refused.clause,
                        refused.reason,
                        ProjectRelationOrderingBlocker::Expression(blocker.expression),
                        nested.clone(),
                    ),
                );
            }
            ordering
        }
        _ => ordering,
    }
}

/// py: `_project/project_final_outputs.py:3174`
pub fn _semantic_facts(
    completion: &Arc<crate::_project::project_completion::ProjectCompletion>,
    owner: &Arc<ProjectDeclarationOccurrence>,
) -> Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleRelationSemanticFacts> {
    let matches = completion.plan.semantic_facts.find_owner(owner);
    assert!(
        matches.len() == 1,
        "ValueError: Final output requires one exact historical semantic fact."
    );
    matches.into_iter().next().expect("one match")
}

/// py: `_project/project_final_outputs.py:3184`
pub fn _select_facts(
    ast: &Ast,
    completion: &Arc<crate::_project::project_completion::ProjectCompletion>,
    owner: &Arc<ProjectDeclarationOccurrence>,
) -> Vec<Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleSelectFact>> {
    let facts = _semantic_facts(completion, owner).select_facts.clone();
    let items = derived!(ast, &_derived_definition(owner), select_items);
    assert!(
        facts.len() == items.len()
            && facts
                .iter()
                .zip(items)
                .enumerate()
                .all(|(ordinal, (fact, item))| {
                    Arc::ptr_eq(&fact.owner, owner)
                        && usize::try_from(fact.selected_output_ordinal) == Ok(ordinal)
                        && fact.item == *item
                }),
        "ValueError: Final output requires the exact historical select ledger."
    );
    facts
}

/// py: `_project/project_final_outputs.py:3202`
pub fn _output_names(
    ast: &Ast,
    definition: &_DerivedRelation,
) -> (Option<Vec<String>>, Vec<Arc<Diagnostic>>) {
    use pietto_semantic::semantic::relation_schemas::{
        _duplicate_projection_diagnostic, _projection_output_name, _unnamed_projection_diagnostic,
    };
    let items = derived!(ast, definition, select_items);
    let mut names = Vec::new();
    let mut diagnostics = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for item in items {
        let Some(name) = _projection_output_name(ast, *item) else {
            diagnostics.push(
                _unnamed_projection_diagnostic(
                    ast,
                    *item,
                    pietto_semantic::semantic::model::CheckMode::Strict,
                )
                .expect("AssertionError: Strict projection naming lost its diagnostic."),
            );
            continue;
        };
        if seen.contains(&name) {
            diagnostics.push(_duplicate_projection_diagnostic(ast, *item, &name));
        }
        seen.insert(name.clone());
        names.push(name);
    }
    if !diagnostics.is_empty() || names.len() != items.len() {
        return (None, diagnostics);
    }
    (Some(names), Vec::new())
}

/// py: `_project/project_final_outputs.py:3225`
pub fn _entry_schema(
    entry: &ProjectConcreteEffectiveOutputEntry,
) -> Arc<crate::_project::model::ProjectRowSchema> {
    use ProjectConcreteEffectiveOutputEntry as Entry;
    match entry {
        Entry::ProjectCompletedEffectiveOutput(entry) => Arc::clone(&entry.schema),
        Entry::ProjectCompletedSetOutput(entry) => Arc::clone(&entry.schema),
        Entry::ProjectCompletedValuesOutput(entry) => Arc::clone(&entry.schema),
        Entry::ProjectExistingEffectiveOutput(entry) => {
            let state = &entry.fragment.semantic_facts().state;
            match &state.schema {
                Some(schema)
                    if state.status
                        == crate::_project::model::ProjectRelationRowSchemaStatus::Concrete
                        && !schema.is_unknown =>
                {
                    Arc::clone(schema)
                }
                _ => panic!("ValueError: Historical effective output requires a concrete schema."),
            }
        }
    }
}

/// py: `_project/project_final_outputs.py:3696`
pub fn _completed_field_identity(
    owner: &Arc<ProjectDeclarationOccurrence>,
    position: i64,
    name: &str,
) -> Arc<crate::_project::model::ProjectModuleRowFieldIdentity> {
    let identity = crate::_project::model::ProjectModuleRowFieldIdentity {
        owner: crate::_project::module_attribution::_declaration_identity(owner),
        kind: crate::_project::model::ProjectModuleRowFieldKind::RelationOutput,
        field_position: position,
        name: name.to_owned(),
    };
    identity
        .__post_init__()
        .expect("a relation output is a valid row field identity");
    Arc::new(identity)
}

/// `_analyze_no_join_scalar` after its predicate record is selected; with no predicate
/// expressions (the ORDER keys) the record is `None` and the arena is not written.
pub fn _analyze_no_join_scalar_record(
    ast: &Ast,
    owner: &Arc<ProjectDeclarationOccurrence>,
    completion: Option<&Arc<crate::_project::project_completion::ProjectCompletion>>,
    available: &[ProjectEffectiveOutputCompletionEntry],
    input_schema: &Arc<crate::_project::model::ProjectRowSchema>,
    let_scope: &Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
    let_values: &IndexMap<String, Expr>,
    expression: Expr,
    read_types: Option<&IndexMap<Expr, Arc<ValueType>>>,
    captures: Option<
        &IndexMap<Id<pietto_ast::ast_nodes::CapturedFieldExpr>, crate::py::ValueTypeOrDiagnostic>,
    >,
    record: Option<Arc<crate::_project::project_relationship_predicates::ProjectRelationshipPredicateExpression>>,
) -> Arc<ProjectNoJoinScalarExpression> {
    let _frames = pietto_semantic::semantic::expressions::PythonFrames::enter(1); // py: `_analyze_no_join_scalar`
    use crate::_project::existence_values::{ProjectAnyField, ProjectAnyLetValue};
    let definition = _derived_definition(owner);
    let normalized = record
        .as_ref()
        .map_or(expression, |record| record.expression);
    let failed_calls: &[_] = record.as_ref().map_or(&[], |record| &record.failed_calls);
    let mut any_values = Vec::new();
    if let Some(completion) = completion {
        let root = &completion
            .verification
            .root
            .join_regions
            .uses
            .semantic_result;
        let resolution = _semantic_facts(completion, owner).resolution.clone();
        let outer_fields: Vec<_> = resolution
            .map(|resolution| {
                input_schema
                    .fields
                    .values()
                    .map(|field| {
                        Arc::new(ProjectAnyField {
                            binding: crate::py::ProjectAnyRowBindingOrProjectRelationBindingOccurrenceEtc091b0c::ProjectResolvedModuleRelationReference(Arc::clone(&resolution)),
                            source_field: crate::py::ProjectRowFieldOrProjectJoinConditionFieldEtc1f7dc7::ProjectRowField(Arc::clone(field)),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let let_value_facts: Vec<_> = let_scope
            .bindings
            .iter()
            .filter_map(|&binding| {
                let name = &ast.get(binding).name;
                let value_type = let_scope.value_types.get(name)?;
                Some(Arc::new(ProjectAnyLetValue {
                    binding,
                    expression: *let_values.get(name).expect("KeyError: let value"),
                    value_type: Arc::clone(value_type),
                    authority: crate::py::ProjectJoinedLetValueOrProjectRelationLetScopeFacts::ProjectRelationLetScopeFacts(Arc::clone(let_scope)),
                }))
            })
            .collect();
        any_values = crate::_project::existence_values::analyze_any_values(
            ast,
            root,
            owner,
            expression,
            normalized,
            &outer_fields,
            &let_value_facts,
            available,
            record
                .as_ref()
                .map_or(&[], |record| &record.any_expressions),
            record.as_ref().map(|record| record.any_bindings.as_slice()),
            failed_calls,
        );
    }
    let mut value_types = crate::_project::row_expression_type_facts::scalar_read_types_within(
        ast, normalized, read_types,
    );
    for value in &any_values {
        value_types.extend(
            value
                .value_types
                .iter()
                .map(|(key, item)| (*key, Arc::clone(item))),
        );
    }
    let mut diagnostics: Vec<Arc<Diagnostic>> = record
        .as_ref()
        .map(|record| record.diagnostics.clone())
        .unwrap_or_default();
    diagnostics.extend(
        any_values
            .iter()
            .flat_map(|value| value.diagnostics.iter().cloned()),
    );
    let seed_types = value_types.clone();
    let from_clause = ast.get(*derived!(ast, &definition, from_clause));
    let qualifier = from_clause
        .binding_name
        .as_deref()
        .unwrap_or(&from_clause.source_name);
    // shortcut: sem's plain `infer_row_expression` (`let:` values as a plain map, although
    // `checked_let_values` may give a `LetValues`: one keeps the forms it writes in one arena,
    // and the callers share it across analyses that each type a fresh copy); move to
    // `infer_row_expression_in` once the project threads one arena with its `Lets`.
    let infer = |schema: &pietto_semantic::semantic::model::RowSchema,
                 found: &mut Vec<Arc<Diagnostic>>,
                 types: &mut IndexMap<Expr, Arc<ValueType>>| {
        let _frames = pietto_semantic::semantic::expressions::PythonFrames::enter(1); // py: `infer`
        pietto_semantic::semantic::expressions::infer_row_expression(
            ast,
            normalized,
            schema,
            types,
            found,
            true,
            Some(qualifier),
            Some(&let_scope.value_types),
            Some(let_values),
            None,
            None,
            read_types,
            captures,
            failed_calls,
        )
    };
    let start = crate::_project::row_expression_type_facts::each_diagnostic_once(&mut diagnostics);
    let value_type = infer(
        &crate::_project::row_expression_type_facts::project_row_schema_to_semantic_row_schema(
            input_schema,
            false,
        ),
        &mut diagnostics,
        &mut value_types,
    );
    crate::_project::row_expression_type_facts::add_shape_typed_diagnostics(
        input_schema,
        &mut diagnostics,
        start,
        &mut |schema, found| {
            infer(schema, found, &mut seed_types.clone());
        },
    );
    value_types.insert(expression, Arc::clone(&value_type));
    let status = if value_type.kind == ValueTypeKind::Unknown
        || diagnostics
            .iter()
            .any(|item| item.severity == Severity::Error)
    {
        ProjectNoJoinScalarStatus::TypeNonConcrete
    } else {
        ProjectNoJoinScalarStatus::Concrete
    };
    ProjectNoJoinScalarExpression::new(
        ast,
        Arc::clone(owner),
        Arc::clone(input_schema),
        Arc::clone(let_scope),
        expression,
        status,
        Some(value_type),
        value_types,
        diagnostics,
        any_values,
        record,
    )
}

/// py: `_project/project_final_outputs.py:3935`
pub fn _relation_limit(
    ast: &Ast,
    owner: &Arc<ProjectDeclarationOccurrence>,
) -> ProjectRelationLimitResult {
    let Some(clause) = _limit_clause(ast, &_derived_definition(owner)) else {
        return ProjectRelationLimitResult::None;
    };
    let expression = ast.get(clause).expression;
    // `check_relation_limits(Script(definitions=(definition,)))`: the one
    // definition's limit is its only possible diagnostic.
    let Some((operand, value)) = resolved_limit(ast, expression) else {
        let span = ast
            .node(expression.raw())
            .span()
            .expect("an expression is a Node");
        let diagnostic = Diagnostic::new(
            "PIE-S2307",
            Severity::Error,
            _INVALID_LIMIT_MESSAGE,
            Arc::new(SourceLocation::new(
                span.path.as_deref().cloned(),
                span.line.into(),
                span.column.into(),
                Some(span.end_line.into()),
                Some(span.end_column.into()),
            )),
            None,
        );
        return ProjectRelationLimitResult::ProjectNonConcreteRelationLimit(
            ProjectNonConcreteRelationLimit::new(ast, owner, clause, vec![Arc::new(diagnostic)]),
        );
    };
    ProjectRelationLimitResult::ProjectRelationLimit(ProjectRelationLimit::new(
        ast, owner, clause, operand, value,
    ))
}

/// py: `_project/project_final_outputs.py:4034`
///
/// The exact nested input field carried by one no-JOIN SELECT item.
pub fn _no_join_carry(
    ast: &Ast,
    completion: &Arc<crate::_project::project_completion::ProjectCompletion>,
    owner: &Arc<ProjectDeclarationOccurrence>,
    select_fact: &Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleSelectFact>,
    input_schema: &Arc<crate::_project::model::ProjectRowSchema>,
    let_scope: &Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
    output_field: Option<&Arc<crate::_project::model::ProjectRowField>>,
) -> Option<crate::py::ProjectModuleNestedCarryFactOrSelectItem> {
    use crate::_project::module_semantic_fact_preservation as facts;
    let definition = _derived_definition(owner);
    let item = select_fact.item;
    let expression = ast.get(item).expression;
    if !crate::_project::row_expression_type_facts::admits_nested_carry(
        ast,
        expression,
        &_table_or_query(&definition),
        owner.let_position.is_some(),
    ) {
        return None;
    }
    let from_clause = ast.get(*derived!(ast, &definition, from_clause));
    let references = facts::_expression_reference_facts(
        ast,
        owner,
        &crate::py::Role::ProjectModuleFactOccurrenceRole(
            facts::ProjectModuleFactOccurrenceRole::SelectValue,
        ),
        select_fact.selected_output_ordinal,
        expression,
        from_clause
            .binding_name
            .as_deref()
            .unwrap_or(&from_clause.source_name),
        Some(input_schema),
        facts::ProjectModuleCandidateBucketStatus::Concrete,
        let_scope,
        &let_scope.bindings,
        &[],
    );
    if references.len() != 1
        || references[0].status != facts::ProjectModuleCandidateBucketStatus::Concrete
        || !crate::_project::row_expression_type_facts::is_nested_relation_field(
            references[0].input_field.as_ref(),
        )
    {
        return None;
    }
    let output_name = select_fact
        .output_name
        .as_deref()
        .expect("AssertionError: a carried SELECT item has its output name");
    let origin = _carry_origin(ast, completion, owner, output_name);
    let (Some(origin), Some(output_field)) = (origin, output_field) else {
        return Some(crate::py::ProjectModuleNestedCarryFactOrSelectItem::SelectItem(item));
    };
    let evidence = Arc::clone(
        references[0]
            .input_field
            .as_ref()
            .expect("a nested relation field"),
    );
    Some(
        crate::py::ProjectModuleNestedCarryFactOrSelectItem::ProjectModuleNestedCarryFact(
            facts::ProjectModuleNestedCarryFact::new(
                ast,
                Arc::clone(owner),
                Arc::clone(select_fact),
                facts::ProjectNestedCarryReference::ProjectModuleExpressionReferenceFact(
                    Arc::clone(&references[0]),
                ),
                Arc::clone(&evidence),
                Arc::clone(output_field),
                evidence.nullability,
                origin,
                None,
            ),
        ),
    )
}

/// py: `_project/project_final_outputs.py:4086`
///
/// The exact nested input field carried by one joined SELECT item.
pub fn _joined_carry(
    ast: &Ast,
    completion: &Arc<crate::_project::project_completion::ProjectCompletion>,
    aggregation: &Arc<
        crate::_project::project_joined_aggregation::ProjectConcreteJoinedAggregation,
    >,
    select_fact: &Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleSelectFact>,
) -> Option<crate::py::ProjectModuleNestedCarryFactOrProjectScalarReferenceResolution> {
    use crate::_project::project_scalar_namespaces::ProjectJoinedNamespaceReferenceResolution as Resolution;
    use crate::py::ProjectModuleNestedCarryFactOrProjectScalarReferenceResolution as Carry;
    let owner = Arc::clone(&aggregation.input_filter.entry.owner);
    let expression = ast.get(select_fact.item).expression;
    if !crate::_project::row_expression_type_facts::admits_nested_carry(
        ast,
        expression,
        &_table_or_query(&_derived_definition(&owner)),
        owner.let_position.is_some(),
    ) {
        return None;
    }
    let leaf = match expression {
        Expr::NameExpr(id) => crate::py::NameExprOrDottedNameExpr::NameExpr(id),
        Expr::DottedNameExpr(id) => crate::py::NameExprOrDottedNameExpr::DottedNameExpr(id),
        _ => panic!("cast: an admitted nested carry is a name"),
    };
    let namespace = &aggregation.input_filter.namespace;
    let resolution =
        crate::_project::project_scalar_namespaces::resolve_project_joined_namespace_reference(
            ast,
            namespace,
            &Arc::new(
                crate::_project::project_scalar_references::ProjectScalarReferenceOccurrence::new(
                    Arc::clone(&namespace.binding_environment.scalar_environment),
                    leaf,
                ),
            ),
        );
    let Resolution::ProjectScalarReferenceResolution(resolution) = resolution else {
        return None;
    };
    let target = Arc::clone(resolution.target.as_ref()?);
    if !crate::_project::row_expression_type_facts::is_nested_relation_field(Some(&target.evidence))
    {
        return None;
    }
    let output_name = select_fact
        .output_name
        .as_deref()
        .expect("AssertionError: a carried SELECT item has its output name");
    let Some(origin) = _carry_origin(ast, completion, &owner, output_name) else {
        return Some(Carry::ProjectScalarReferenceResolution(resolution));
    };
    let nullability =
        crate::_project::project_scalar_references::_source_field_parts(&target.source_field).2;
    let output_field = Arc::new(crate::_project::model::ProjectRowField {
        name: output_name.to_owned(),
        resolved_type: Arc::clone(&target.evidence.resolved_type),
        nullability,
        field_def: target.evidence.field_def,
        provenance: Some(Arc::new(
            crate::_project::model::ProjectRowFieldProvenance {
                kind: crate::_project::model::ProjectRowFieldProvenanceKind::DirectProjection,
                symbol: None,
                location: Some(_source_location(ast, expression)),
                untyped_null: false,
            },
        )),
        result_role: crate::_project::model::ProjectRowResultRole::OrdinaryRowValue,
    });
    Some(Carry::ProjectModuleNestedCarryFact(
        crate::_project::module_semantic_fact_preservation::ProjectModuleNestedCarryFact::new(
            ast,
            Arc::clone(&owner),
            Arc::clone(select_fact),
            crate::_project::module_semantic_fact_preservation::ProjectNestedCarryReference::ProjectScalarReferenceResolution(resolution),
            Arc::clone(&target.evidence),
            output_field,
            nullability,
            origin,
            Some(Arc::clone(namespace)),
        ),
    ))
}

/// py: `_project/project_final_outputs.py:4142`
///
/// Every SELECT item reports its own errors, as in a single file; the first one that is
/// not concrete blocks the outputs.
pub fn _joined_final_fields(
    ast: &mut Ast,
    completion: &Arc<crate::_project::project_completion::ProjectCompletion>,
    result: &Arc<crate::_project::project_joined_qualify::ProjectConcreteJoinedQualify>,
    names: &[String],
) -> (
    Option<Vec<Arc<ProjectCompletedOutputField>>>,
    Option<ProjectCompletionBlocker>,
    Vec<Arc<Diagnostic>>,
) {
    use crate::_project::model::{
        ProjectRowFieldProvenanceKind as Provenance, ProjectRowResultRole as Role,
    };
    use crate::_project::project_joined_aggregation::{
        ProjectJoinedAggregationMode as Mode, ProjectJoinedStageOutputRole,
    };
    use crate::_project::project_scalar_namespaces::{
        ProjectJoinedNamespaceExpressionResult as Analysis,
        ProjectJoinedNamespaceReferenceResolution as Resolution,
    };
    use ProjectCompletedOutputSource as Source;
    use ProjectCompletionBlocker as Blocker;
    let stage = &result.window_stage;
    let aggregation = &stage.input_aggregation;
    let owner = Arc::clone(&aggregation.input_filter.entry.owner);
    let definition = _derived_definition(&owner);
    let select_facts = _select_facts(ast, completion, &owner);
    let select_items = derived!(ast, &definition, select_items).clone();
    assert!(
        select_items.len() == names.len() && names.len() == select_facts.len(),
        "ValueError: zip() arguments differ in length"
    );
    let type_symbols = _joined_type_symbols(aggregation);
    // DISTINCT needs a type of each column.
    let distinct = derived!(ast, &definition, distinct_clause).is_some();
    let mut completed = Vec::new();
    let mut blocker: Option<Blocker> = None;
    let mut blocked: Vec<Arc<Diagnostic>> = Vec::new();
    for (ordinal, ((&item, name), select_fact)) in select_items
        .iter()
        .zip(names)
        .zip(&select_facts)
        .enumerate()
    {
        let ordinal = i64::try_from(ordinal).expect("a SELECT ordinal fits i64");
        let expression = ast.get(item).expression;
        let location = _source_location(ast, expression);
        // An output that is only None, whose value has the type of `type_unread_none`.
        let mut untyped = false;
        let (source, row_field): (Source, Option<Arc<crate::_project::model::ProjectRowField>>) =
            if matches!(expression, Expr::WindowExpr(_)) {
                let Some(source) = stage
                    .selected_results
                    .iter()
                    .find(|item| item.selected_output_ordinal == ordinal)
                else {
                    let mut diagnostics = blocked;
                    diagnostics.extend(stage.diagnostics.iter().cloned());
                    return (
                        None,
                        Some(blocker.unwrap_or(Blocker::ProjectConcreteJoinedWindowStage(
                            Arc::clone(stage),
                        ))),
                        diagnostics,
                    );
                };
                let row_field = _field_from_value_type(
                    name,
                    &source.value_type,
                    Role::WindowResult,
                    &type_symbols,
                    Provenance::DerivedExpression,
                    &location,
                    None,
                );
                (
                    Source::ProjectSelectedWindowResultBinding(Arc::clone(source)),
                    row_field,
                )
            } else if let Expr::CollectRelationExpr(collect) = expression {
                let source = _collect_read(ast, completion, &owner, collect);
                let resolved = source.resolved_type();
                let ordering = match &resolved {
                    None => ProjectRelationOrderingResult::None,
                    Some(_) => collect_read_ordering(ast, &source),
                };
                let (
                    Some(resolved),
                    ProjectRelationOrderingResult::ProjectRelationOrdering(_),
                    Mode::Absent,
                ) = (&resolved, &ordering, aggregation.mode)
                else {
                    // The read reports its own refusal; later items still report
                    // theirs.
                    if blocker.is_none() {
                        blocker = Some(match ordering {
                            ProjectRelationOrderingResult::None => {
                                Blocker::ProjectModuleCollectReadFact(source)
                            }
                            ProjectRelationOrderingResult::ProjectRelationOrdering(ordering) => {
                                Blocker::ProjectRelationOrdering(ordering)
                            }
                            ProjectRelationOrderingResult::ProjectNonConcreteRelationOrdering(
                                ordering,
                            ) => Blocker::ProjectNonConcreteRelationOrdering(ordering),
                        });
                    }
                    continue;
                };
                let row_field =
                    crate::_project::model::project_collect_output_field(name, resolved, &location)
                        .expect("a resolved Collect read is a nested relation");
                (
                    Source::ProjectModuleCollectReadFact(source),
                    Some(row_field),
                )
            } else if aggregation.mode == Mode::Absent
                && let Some(carried) = _joined_carry(ast, completion, aggregation, select_fact)
            {
                match carried {
                    crate::py::ProjectModuleNestedCarryFactOrProjectScalarReferenceResolution::ProjectModuleNestedCarryFact(carried) => {
                        let row_field = Arc::clone(&carried.output_field);
                        (Source::ProjectModuleNestedCarryFact(carried), Some(row_field))
                    }
                    crate::py::ProjectModuleNestedCarryFactOrProjectScalarReferenceResolution::ProjectScalarReferenceResolution(carried) => {
                        blocker.get_or_insert(Blocker::ProjectScalarReferenceResolution(carried));
                        continue;
                    }
                }
            } else if aggregation.mode == Mode::Absent {
                let read_types = _semantic_facts(completion, &owner).scalar_read_types(ast);
                let analysis = match crate::_project::project_scalar_namespaces::analyze_project_joined_namespace_expression(
                    ast,
                    &aggregation.input_filter.namespace,
                    expression,
                    Some(&read_types),
                ) {
                    Analysis::ProjectNonConcreteJoinedNamespaceExpression(analysis) => {
                        if let Some(none) = analysis.unread_none(ast) {
                            untyped = true;
                            none
                        } else {
                            blocked.extend(analysis.diagnostics.iter().cloned());
                            blocker.get_or_insert(Blocker::ProjectNonConcreteJoinedNamespaceExpression(analysis));
                            continue;
                        }
                    }
                    Analysis::ProjectConcreteJoinedNamespaceExpression(analysis) => analysis,
                };
                let row_field = _direct_joined_field(ast, name, &analysis).or_else(|| {
                    _field_from_value_type(
                        name,
                        &analysis.value_type,
                        Role::OrdinaryRowValue,
                        &type_symbols,
                        if analysis.resolutions.iter().any(|resolution| {
                            matches!(
                                resolution,
                                Resolution::ProjectJoinedLetReferenceResolution(_)
                            )
                        }) {
                            Provenance::LetDerived
                        } else {
                            Provenance::DerivedExpression
                        },
                        &location,
                        None,
                    )
                });
                (
                    Source::ProjectConcreteJoinedNamespaceExpression(analysis),
                    row_field,
                )
            } else {
                let Some(source) = aggregation
                    .stage_outputs
                    .iter()
                    .find(|item| item.selected_output_ordinal == ordinal)
                else {
                    let mut diagnostics = blocked;
                    diagnostics.extend(aggregation.diagnostics.iter().cloned());
                    return (
                        None,
                        Some(blocker.unwrap_or(Blocker::ProjectConcreteJoinedAggregation(
                            Arc::clone(aggregation),
                        ))),
                        diagnostics,
                    );
                };
                let role = if source.role == ProjectJoinedStageOutputRole::GroupKey {
                    Role::GroupKey
                } else {
                    Role::AggregateResult
                };
                let mut value_type = &source.value_type;
                if let Some(composition) = &source.composition
                    && value_type.kind == ValueTypeKind::Unknown
                {
                    untyped = true;
                    value_type = &composition.expression_value_types[&expression];
                }
                let row_field = _field_from_value_type(
                    name,
                    value_type,
                    role,
                    &type_symbols,
                    if role == Role::GroupKey {
                        Provenance::DirectProjection
                    } else {
                        Provenance::Aggregate
                    },
                    &location,
                    None,
                );
                (
                    Source::ProjectJoinedStageOutputOccurrence(Arc::clone(source)),
                    row_field,
                )
            };
        let Some(row_field) = row_field else {
            return (
                None,
                Some(blocker.unwrap_or_else(|| _source_blocker(&source))),
                blocked,
            );
        };
        if untyped && distinct {
            let blocker = blocker.unwrap_or_else(|| _source_blocker(&source));
            return (None, Some(blocker), blocked);
        }
        let row_field = if untyped {
            Arc::new(row_field.untyped_none())
        } else {
            row_field
        };
        completed.push(_completed_field(
            ast,
            &owner,
            select_fact,
            name,
            &row_field,
            &source,
        ));
    }
    if blocker.is_some() {
        return (None, blocker, blocked);
    }
    (Some(completed), None, Vec::new())
}

/// The source of a SELECT item whose type has no project field, as its blocker.
fn _source_blocker(source: &ProjectCompletedOutputSource) -> ProjectCompletionBlocker {
    use ProjectCompletedOutputSource as Source;
    use ProjectCompletionBlocker as Blocker;
    match source {
        Source::ProjectConcreteJoinedNamespaceExpression(source) => {
            Blocker::ProjectConcreteJoinedNamespaceExpression(Arc::clone(source))
        }
        Source::ProjectJoinedStageOutputOccurrence(source) => {
            Blocker::ProjectJoinedStageOutputOccurrence(Arc::clone(source))
        }
        Source::ProjectSelectedWindowResultBinding(source) => {
            Blocker::ProjectSelectedWindowResultBinding(Arc::clone(source))
        }
        Source::ProjectNoJoinScalarExpression(source) => {
            Blocker::ProjectNoJoinScalarExpression(Arc::clone(source))
        }
        Source::ProjectNoJoinGroupedOutput(source) => {
            Blocker::ProjectNoJoinGroupedOutput(Arc::clone(source))
        }
        Source::ProjectModuleWindowOutputFact(source) => {
            Blocker::ProjectModuleWindowOutputFact(Arc::clone(source))
        }
        Source::ProjectModuleCollectReadFact(source) => {
            Blocker::ProjectModuleCollectReadFact(Arc::clone(source))
        }
        Source::ProjectModuleNestedCarryFact(source) => {
            Blocker::ProjectModuleNestedCarryFact(Arc::clone(source))
        }
    }
}

/// `result.window_stage.input_aggregation` of either window stage.
fn _stage_aggregation(
    stage: &crate::_project::project_joined_windows::ProjectJoinedWindowStageResult,
) -> crate::_project::project_joined_aggregation::ProjectJoinedAggregationResult {
    use crate::_project::project_joined_aggregation::ProjectJoinedAggregationResult as Aggregation;
    use crate::_project::project_joined_windows::ProjectJoinedWindowStageResult as Stage;
    match stage {
        Stage::ProjectConcreteJoinedWindowStage(stage) => {
            Aggregation::ProjectConcreteJoinedAggregation(Arc::clone(&stage.input_aggregation))
        }
        Stage::ProjectNonConcreteJoinedWindowStage(stage) => stage.input_aggregation.clone(),
    }
}

/// py: `_project/project_final_outputs.py:4534`
///
/// The diagnostics of a joined relation whose SELECT repeats an output name, every item
/// named, where an item's own errors are those `_joined_final_fields` would report of it.
pub fn _repeated_joined_select_diagnostics(
    ast: &mut Ast,
    completion: &Arc<crate::_project::project_completion::ProjectCompletion>,
    result: &Arc<crate::_project::project_joined_qualify::ProjectConcreteJoinedQualify>,
) -> Vec<Arc<Diagnostic>> {
    use crate::_project::project_scalar_namespaces::ProjectJoinedNamespaceExpressionResult as Analysis;
    let aggregation = Arc::clone(&result.window_stage.input_aggregation);
    assert!(
        aggregation.mode == ProjectJoinedAggregationMode::Absent,
        "AssertionError: A concrete joined aggregation repeats no output name."
    );
    let owner = Arc::clone(&aggregation.input_filter.entry.owner);
    let read_types = _semantic_facts(completion, &owner).scalar_read_types(ast);
    let items = derived!(ast, &_derived_definition(&owner), select_items).clone();
    let select_facts = _select_facts(ast, completion, &owner);
    // One select fact per SELECT item, in order, as `_joined_final_fields`
    // zips them.
    assert!(
        select_facts.len() == items.len(),
        "AssertionError: Joined projection lost a select fact."
    );
    _select_item_diagnostics(ast, &items, &mut |ast, ordinal, item, _| {
        let expression = ast.get(item).expression;
        let ordinal = usize::try_from(ordinal).expect("an ordinal is non-negative");
        if matches!(
            expression,
            Expr::WindowExpr(_) | Expr::CollectRelationExpr(_)
        ) || _joined_carry(ast, completion, &aggregation, &select_facts[ordinal]).is_some()
        {
            return Vec::new();
        }
        match crate::_project::project_scalar_namespaces::analyze_project_joined_namespace_expression(
            ast,
            &aggregation.input_filter.namespace,
            expression,
            Some(&read_types),
        ) {
            Analysis::ProjectNonConcreteJoinedNamespaceExpression(analysis) => {
                let mut found = analysis.diagnostics.clone();
                found.sort_by_key(pietto_semantic::semantic::analyzer::_diagnostic_order);
                found
            }
            // As in `_joined_final_fields`, a concrete item types its output and
            // reports nothing.
            Analysis::ProjectConcreteJoinedNamespaceExpression(_) => Vec::new(),
        }
    })
}

/// py: `_project/project_final_outputs.py:4580`
///
/// The diagnostics of a joined relation with GROUP BY or aggregates whose WHERE holds and
/// whose SELECT repeats an output name, as a single file reports them.
pub fn _repeated_aggregated_select_diagnostics(
    ast: &mut Ast,
    completion: &Arc<crate::_project::project_completion::ProjectCompletion>,
    result: &Arc<crate::_project::project_joined_qualify::ProjectNonConcreteJoinedQualify>,
) -> Vec<Arc<Diagnostic>> {
    use crate::_project::project_joined_aggregation::{
        ProjectJoinedAggregateResult, ProjectJoinedAggregationMode, ProjectJoinedAggregationResult,
        ProjectJoinedSelectedOutputIssueKind,
    };
    use crate::_project::project_scalar_namespaces::ProjectJoinedNamespaceExpressionResult as Analysis;
    let ProjectJoinedAggregationResult::ProjectNonConcreteJoinedAggregation(aggregation) =
        _stage_aggregation(&result.window_stage)
    else {
        return Vec::new();
    };
    let repeats: Vec<_> = aggregation
        .selected_output_issues
        .iter()
        .filter(|issue| issue.kind == ProjectJoinedSelectedOutputIssueKind::DuplicateOutputName)
        .collect();
    let Some(first) = repeats.first() else {
        return Vec::new();
    };
    let input_filter = Arc::clone(&first.input_filter);
    let owner = Arc::clone(&input_filter.entry.owner);
    let grouped = crate::_project::project_joined_aggregation::_mode(
        ast,
        &_table_or_query(&_derived_definition(&owner)),
    ) == ProjectJoinedAggregationMode::Grouped;
    let read_types = _semantic_facts(completion, &owner).scalar_read_types(ast);
    let mut groups: IndexMap<i64, Vec<Arc<Diagnostic>>> = IndexMap::new();
    let mut ordinals: std::collections::HashMap<*const Diagnostic, i64> =
        std::collections::HashMap::new();
    for issue in repeats {
        let (Some(ordinal), Some(item)) = (issue.selected_output_ordinal, issue.item) else {
            panic!("AssertionError: A repeated output name is one SELECT item.");
        };
        let mut reported = issue.diagnostics.clone();
        for aggregate in &aggregation.aggregate_results {
            if let ProjectJoinedAggregateResult::ProjectJoinedAggregateIssue(aggregate) = aggregate
                && aggregate.selected_output_ordinal == ordinal
            {
                reported.extend(aggregate.diagnostics.iter().cloned());
            }
        }
        ordinals.extend(
            reported
                .iter()
                .map(|diagnostic| (Arc::as_ptr(diagnostic), ordinal)),
        );
        let expression = ast.get(item).expression;
        if grouped
            && !matches!(expression, Expr::WindowExpr(_) | Expr::CollectRelationExpr(_))
            && !pietto_semantic::semantic::aggregates::contains_semantic_aggregate(ast, expression)
            && let Analysis::ProjectNonConcreteJoinedNamespaceExpression(analysis) =
                crate::_project::project_scalar_namespaces::analyze_project_joined_namespace_expression(
                    ast,
                    &input_filter.namespace,
                    expression,
                    Some(&read_types),
                )
        {
            reported.extend(analysis.diagnostics.iter().cloned());
        }
        groups.insert(ordinal, _repeated_item_diagnostics(ast, item, &reported));
    }
    let mut found = Vec::new();
    for diagnostic in &aggregation.diagnostics {
        match ordinals.get(&Arc::as_ptr(diagnostic)) {
            None => found.push(Arc::clone(diagnostic)),
            Some(ordinal) => {
                if let Some(group) = groups.shift_remove(ordinal) {
                    found.extend(group);
                }
            }
        }
    }
    assert!(
        groups.is_empty(),
        "AssertionError: A repeated output name lost its PIE-S2305."
    );
    found
}

/// py: `_project/project_final_outputs.py:4649`
///
/// `own` gets the arena: an item's own errors may normalize its predicate.
pub fn _select_item_diagnostics(
    ast: &mut Ast,
    items: &[Id<SelectItem>],
    own: &mut dyn FnMut(&mut Ast, i64, Id<SelectItem>, bool) -> Vec<Arc<Diagnostic>>,
) -> Vec<Arc<Diagnostic>> {
    let mut outputs = std::collections::BTreeSet::new();
    let mut found = Vec::new();
    for (ordinal, item) in items.iter().enumerate() {
        let mut repeated = _repeated_output_name(ast, *item, &mut outputs);
        let ordinal = i64::try_from(ordinal).expect("ordinal fits");
        let errors = own(ast, ordinal, *item, !repeated.is_empty());
        if repeated.is_empty() {
            found.extend(errors);
        } else {
            repeated.extend(errors);
            found.extend(_repeated_item_diagnostics(ast, *item, &repeated));
        }
    }
    found
}

/// py: `_project/project_final_outputs.py:4675`
pub fn _repeated_item_diagnostics(
    ast: &Ast,
    item: Id<SelectItem>,
    diagnostics: &[Arc<Diagnostic>],
) -> Vec<Arc<Diagnostic>> {
    let bare = matches!(ast.get(item).expression, Expr::NameExpr(_));
    let mut kept: Vec<_> = diagnostics
        .iter()
        .filter(|diagnostic| !bare || diagnostic.code != "PIE-S2102")
        .cloned()
        .collect();
    kept.sort_by_key(pietto_semantic::semantic::analyzer::_diagnostic_order);
    kept
}

/// py: `_project/project_final_outputs.py:4706`
pub fn _repeated_output_name(
    ast: &Ast,
    item: Id<SelectItem>,
    outputs: &mut std::collections::BTreeSet<String>,
) -> Vec<Arc<Diagnostic>> {
    use pietto_semantic::semantic::relation_schemas::{
        _duplicate_projection_diagnostic, _projection_output_name,
    };
    let Some(output) = _projection_output_name(ast, item) else {
        return Vec::new();
    };
    // `set.add` after the membership test: a new name joins `outputs`.
    if outputs.insert(output.clone()) {
        Vec::new()
    } else {
        vec![_duplicate_projection_diagnostic(ast, item, &output)]
    }
}

/// py: `_project/project_final_outputs.py:4721`
pub fn _order_direction(
    ast: &Ast,
    item: Id<pietto_ast::ast_nodes::OrderItem>,
) -> ProjectRelationOrderDirection {
    match ast.get(item).direction.as_deref() {
        None | Some("asc") => ProjectRelationOrderDirection::Asc,
        Some("desc") => ProjectRelationOrderDirection::Desc,
        Some(other) => panic!("ValueError: {other:?} is not a valid ProjectRelationOrderDirection"),
    }
}

/// py: `_project/project_final_outputs.py:4727`
///
/// NEW binding preparation only where no resolved occurrence ledger exists.
pub fn _prepare_relation_order_inputs(
    ast: &Ast,
    item: &Arc<ProjectRelationOrderItem>,
) -> Vec<Arc<ProjectRelationOrderInput>> {
    use crate::_project::project_scalar_namespaces::ProjectJoinedNamespaceReferenceResolution as Joined;
    use crate::py::ProjectModuleExpressionReferenceFactOrProjectScalarReferenceResolutionEtc47d45b as Resolution;
    use ProjectRelationOrderSource as Source;
    use ProjectRetainedTarget as Target;
    #[cfg(feature = "forge-counters")]
    pietto_semantic::forge_counters::hit("project_final_outputs._prepare_relation_order_inputs");
    let leaf = |expression: &crate::py::NameExprOrDottedNameExpr| -> Expr {
        match *expression {
            crate::py::NameExprOrDottedNameExpr::NameExpr(id) => id.into(),
            crate::py::NameExprOrDottedNameExpr::DottedNameExpr(id) => id.into(),
        }
    };
    let typed = |value_types: &IndexMap<Expr, Arc<ValueType>>, expression: Expr| {
        Arc::clone(
            value_types
                .get(&expression)
                .expect("KeyError: ORDER reference type"),
        )
    };
    let mut values: Vec<(Expr, Resolution, Target, Target, Arc<ValueType>)> = Vec::new();
    match &item.source {
        Source::ProjectNoJoinScalarExpression(source) => {
            let definition = _derived_definition(&item.owner);
            let from_clause = ast.get(*derived!(ast, &definition, from_clause));
            let references =
                crate::_project::module_semantic_fact_preservation::_order_expression_reference_facts(
                    ast,
                    &item.owner,
                    item.source_ordinal,
                    item.item,
                    from_clause.binding_name.as_deref().unwrap_or(&from_clause.source_name),
                    &source.input_schema,
                    &source.let_scope,
                );
            for reference in references {
                let (target, determination) = match &reference.input_field {
                    Some(field) => (
                        Target::RowField(Arc::clone(field)),
                        Target::RowField(Arc::clone(field)),
                    ),
                    None if reference.let_candidates.len() == 1 => {
                        let binding = reference.let_candidates[0];
                        (
                            Target::LetBinding(binding),
                            Target::Expression(ast.get(binding).expression),
                        )
                    }
                    None => (Target::None, Target::None),
                };
                let expression = leaf(&reference.expression);
                values.push((
                    expression,
                    Resolution::ProjectModuleExpressionReferenceFact(Arc::clone(&reference)),
                    target,
                    determination,
                    typed(&source.value_types, expression),
                ));
            }
        }
        Source::ProjectConcreteJoinedNamespaceExpression(source) => {
            for reference in &source.resolutions {
                let (expression, resolution, target, determination) = match reference {
                    Joined::ProjectJoinedLetReferenceResolution(reference) => (
                        leaf(&reference.reference.expression),
                        Resolution::ProjectJoinedLetReferenceResolution(Arc::clone(reference)),
                        Target::LetOccurrence(Arc::clone(&reference.target.occurrence)),
                        Target::LetValue(Arc::clone(&reference.target)),
                    ),
                    Joined::ProjectScalarReferenceResolution(reference) => {
                        let target = reference.target.as_ref().map_or(Target::None, |field| {
                            Target::EnvironmentField(Arc::clone(field))
                        });
                        (
                            leaf(&reference.reference.expression),
                            Resolution::ProjectScalarReferenceResolution(Arc::clone(reference)),
                            target.clone(),
                            target,
                        )
                    }
                };
                values.push((
                    expression,
                    resolution,
                    target,
                    determination,
                    typed(&source.value_types, expression),
                ));
            }
        }
        // The normal ORDER resolver already chose this exact group/window target.
        Source::ProjectModuleClauseDependencyFact(source) => {
            let target = match source.target_occurrences[0] {
                crate::py::SelectItemOrGroupByItem::SelectItem(id) => Target::SelectItem(id),
                crate::py::SelectItemOrGroupByItem::GroupByItem(id) => Target::GroupByItem(id),
            };
            values.push((
                item.expression,
                Resolution::ProjectModuleClauseDependencyFact(Arc::clone(source)),
                target.clone(),
                target,
                Arc::clone(&item.value_type),
            ));
        }
        Source::ProjectModuleSelectFact(source) => values.push((
            item.expression,
            Resolution::ProjectModuleSelectFact(Arc::clone(source)),
            Target::SelectItem(source.item),
            Target::SelectItem(source.item),
            Arc::clone(&item.value_type),
        )),
        Source::ProjectJoinedWindowInputBinding(source) => values.push((
            item.expression,
            Resolution::ProjectJoinedWindowInputBinding(Arc::clone(source)),
            Target::JoinedWindowInput(Arc::clone(source)),
            source.stage_output.as_ref().map_or(Target::None, |output| {
                Target::StageOutput(Arc::clone(output))
            }),
            Arc::clone(&item.value_type),
        )),
        Source::ProjectSelectedWindowResultBinding(source) => values.push((
            item.expression,
            Resolution::ProjectSelectedWindowResultBinding(Arc::clone(source)),
            Target::SelectedWindow(Arc::clone(source)),
            Target::SelectedWindow(Arc::clone(source)),
            Arc::clone(&item.value_type),
        )),
        Source::ProjectModuleWindowOutputFact(source) => values.push((
            item.expression,
            Resolution::ProjectModuleWindowOutputFact(Arc::clone(source)),
            Target::WindowOutput(Arc::clone(source)),
            Target::WindowOutput(Arc::clone(source)),
            Arc::clone(&item.value_type),
        )),
    }
    values
        .into_iter()
        .enumerate()
        .map(
            |(position, (expression, resolution, target, determination_target, value_type))| {
                Arc::new(ProjectRelationOrderInput {
                    item: Arc::clone(item),
                    expression,
                    position: i64::try_from(position).expect("an ORDER input position fits i64"),
                    resolution,
                    target,
                    determination_target,
                    value_type,
                })
            },
        )
        .collect()
}

/// py: `_project/project_final_outputs.py:4800`
///
/// Refuse an ungrouped ORDER BY key, named alone, that is both an input field and a
/// SELECT output of another value, as a single file does.
pub fn _joined_order_output_ambiguity(
    ast: &Ast,
    namespace: &Arc<crate::_project::project_scalar_namespaces::ProjectJoinedScalarNamespace>,
    definition: &_DerivedRelation,
    key: Expr,
) -> Option<Arc<Diagnostic>> {
    let Expr::NameExpr(key_id) = key else {
        return None;
    };
    let key_name = &ast.get(key_id).name;
    if namespace
        .let_values
        .iter()
        .any(|value| ast.get(value.occurrence.binding).name == *key_name)
    {
        return None;
    }
    let environment = &namespace.binding_environment;
    let field = |expression: Expr| {
        let leaf = match expression {
            Expr::NameExpr(id) => crate::py::NameExprOrDottedNameExpr::NameExpr(id),
            Expr::DottedNameExpr(id) => crate::py::NameExprOrDottedNameExpr::DottedNameExpr(id),
            _ => return None,
        };
        crate::_project::project_scalar_bindings::resolve_project_joined_scalar_reference(
            ast,
            environment,
            &Arc::new(
                crate::_project::project_scalar_references::ProjectScalarReferenceOccurrence::new(
                    Arc::clone(&environment.scalar_environment),
                    leaf,
                ),
            ),
        )
        .target
        .clone()
    };
    let target = field(key)?;
    let empty = pietto_semantic::semantic::model::RowSchema::default();
    if derived!(ast, definition, select_items)
        .iter()
        .filter(|&&selected| {
            crate::_project::model::_projection_output_name(ast, selected).as_deref()
                == Some(key_name.as_str())
        })
        .all(|&selected| {
            let expression = ast.get(selected).expression;
            !matches!(expression, Expr::WindowExpr(_))
                && field(pietto_semantic::semantic::expressions::let_value(
                    ast,
                    expression,
                    &empty,
                    namespace.written_lets.as_ref().map(|values| &values.items),
                ))
                .is_some_and(|found| Arc::ptr_eq(&found, &target))
        })
    {
        return None;
    }
    let binding = environment
        .bindings
        .iter()
        .find(|item| {
            item.fields
                .iter()
                .any(|candidate| Arc::ptr_eq(candidate, &target))
        })
        .map(|item| item.binding.name.clone())
        .expect("StopIteration: the target's binding");
    Some(
        pietto_semantic::semantic::expressions::order_output_ambiguity_diagnostic(
            ast,
            key_id,
            &format!("{binding}.{key_name}"),
            true,
        ),
    )
}

/// py: `_project/project_final_outputs.py:4961`
pub fn _joined_relation_ordering(
    ast: &mut Ast,
    result: &Arc<crate::_project::project_joined_qualify::ProjectConcreteJoinedQualify>,
    outputs: &[ScalarOutput],
) -> ProjectRelationOrderingResult {
    use crate::_project::project_joined_aggregation::ProjectJoinedAggregationMode as Mode;
    use crate::_project::project_scalar_namespaces::ProjectJoinedNamespaceExpressionResult as Analysis;
    use ProjectRelationOrderingNonConcreteReason as Reason;
    use ProjectRelationOrderingResult as Result;
    let stage = Arc::clone(&result.window_stage);
    let aggregation = Arc::clone(&stage.input_aggregation);
    let owner = Arc::clone(&aggregation.input_filter.entry.owner);
    let definition = _derived_definition(&owner);
    let Some(clause) = *derived!(ast, &definition, order_by_clause) else {
        return Result::None;
    };
    let refuse = |ast: &Ast, reason, blocker, diagnostics| {
        Result::ProjectNonConcreteRelationOrdering(ProjectNonConcreteRelationOrdering::new(
            ast,
            Arc::clone(&owner),
            clause,
            reason,
            blocker,
            diagnostics,
        ))
    };
    if aggregation.mode == Mode::Global {
        return refuse(
            ast,
            Reason::GlobalOrderUnsupported,
            ProjectRelationOrderingBlocker::JoinedAggregation(Arc::clone(&aggregation)),
            Vec::new(),
        );
    }
    let namespace = Arc::clone(&aggregation.input_filter.namespace);
    let items = ast.get(clause).items.clone();
    let mut ordered = Vec::new();
    // The first key that stops the order, and each error of every key, as a single file reports
    // them.
    let mut stopped = None;
    let mut found: Vec<Arc<Diagnostic>> = Vec::new();
    for (ordinal, &item) in items.iter().enumerate() {
        let expression = ast.get(item).expression;
        let (source, value_type) = if aggregation.mode == Mode::Grouped {
            let Expr::NameExpr(name) = expression else {
                let diagnostic =
                    pietto_semantic::semantic::group_by::_grouped_order_by_unsupported_diagnostic(
                        ast,
                        expression.raw(),
                    );
                found.push(diagnostic);
                stopped.get_or_insert((
                    Reason::GroupedOrderUnsupported,
                    ProjectRelationOrderingBlocker::OrderItem(item),
                ));
                continue;
            };
            let input_candidates = stage
                .post_window
                .pre_window
                .candidates(ast, &crate::py::NameExprOrDottedNameExpr::NameExpr(name));
            let selected_candidates = stage.post_window.selected_candidates(&ast.get(name).name);
            if input_candidates.len() == 1 {
                let source = Arc::clone(&input_candidates[0]);
                let value_type = Arc::clone(&source.value_type);
                (
                    ProjectRelationOrderSource::ProjectJoinedWindowInputBinding(source),
                    value_type,
                )
            } else if input_candidates.is_empty() && selected_candidates.len() == 1 {
                let source = Arc::clone(&selected_candidates[0]);
                let value_type = Arc::clone(&source.value_type);
                (
                    ProjectRelationOrderSource::ProjectSelectedWindowResultBinding(source),
                    value_type,
                )
            } else {
                let diagnostic =
                    pietto_semantic::semantic::group_by::_grouped_order_by_unsupported_diagnostic(
                        ast,
                        expression.raw(),
                    );
                found.push(diagnostic);
                stopped.get_or_insert((
                    Reason::GroupedOrderUnsupported,
                    ProjectRelationOrderingBlocker::JoinedCandidates(
                        input_candidates,
                        selected_candidates,
                    ),
                ));
                continue;
            }
        } else {
            if let Some(ambiguity) =
                _joined_order_output_ambiguity(ast, &namespace, &definition, expression)
            {
                found.push(ambiguity);
                stopped.get_or_insert((
                    Reason::ExpressionNonConcrete,
                    ProjectRelationOrderingBlocker::OrderItem(item),
                ));
                continue;
            }
            let reported = found.len();
            pietto_semantic::semantic::expressions::_append_invalid_count_context_diagnostic(
                ast, expression, &mut found, "order by",
            );
            match crate::_project::project_scalar_namespaces::analyze_project_joined_namespace_expression(
                ast, &namespace, expression, None,
            ) {
                Analysis::ProjectConcreteJoinedNamespaceExpression(_) if found.len() > reported => {
                    stopped.get_or_insert((
                        Reason::ExpressionNonConcrete,
                        ProjectRelationOrderingBlocker::OrderItem(item),
                    ));
                    continue;
                }
                Analysis::ProjectConcreteJoinedNamespaceExpression(analysis) => {
                    let value_type = Arc::clone(&analysis.value_type);
                    (ProjectRelationOrderSource::ProjectConcreteJoinedNamespaceExpression(analysis), value_type)
                }
                Analysis::ProjectNonConcreteJoinedNamespaceExpression(analysis) => {
                    let fallback = match expression {
                        Expr::NameExpr(name) if _joined_fallback_is_absent(&analysis) => Some(name),
                        _ => None,
                    };
                    let selected_candidates = fallback
                        .map(|name| stage.post_window.selected_candidates(&ast.get(name).name))
                        .unwrap_or_default();
                    let named = fallback
                        .filter(|_| selected_candidates.is_empty())
                        .and_then(|name| _named_output(outputs, &ast.get(name).name));
                    if let Some(named) = named {
                        named
                    } else if selected_candidates.len() != 1 {
                        let name = fallback.map(|name| ast.get(name).name.as_str());
                        if let Some(diagnostics) = none_output_key(ast, outputs, name, expression) {
                            found.extend(diagnostics);
                            stopped.get_or_insert((
                                Reason::ExpressionNonConcrete,
                                ProjectRelationOrderingBlocker::OrderItem(item),
                            ));
                            continue;
                        }
                        found.extend(analysis.diagnostics.iter().cloned());
                        stopped.get_or_insert((
                            Reason::ExpressionNonConcrete,
                            ProjectRelationOrderingBlocker::JoinedNamespace(analysis),
                        ));
                        continue;
                    } else {
                        let source = Arc::clone(&selected_candidates[0]);
                        let value_type = Arc::clone(&source.value_type);
                        (ProjectRelationOrderSource::ProjectSelectedWindowResultBinding(source), value_type)
                    }
                }
            }
        };
        ordered.push(ProjectRelationOrderItem::new(
            ast,
            Arc::clone(&owner),
            clause,
            i64::try_from(ordinal).expect("an ORDER ordinal fits i64"),
            item,
            expression,
            _order_direction(ast, item),
            value_type,
            source,
        ));
    }
    if let Some((reason, blocker)) = stopped {
        return refuse(ast, reason, blocker, found);
    }
    let prepared = ordered
        .iter()
        .map(|item| _prepare_relation_order_inputs(ast, item))
        .collect();
    Result::ProjectRelationOrdering(ProjectRelationOrdering::new(
        ast,
        owner,
        clause,
        ordered,
        Some(prepared),
    ))
}

/// py: `_project/project_final_outputs.py:5092`
pub fn mixed_aggregate_diagnostics(
    ast: &mut Ast,
    aggregation: &Arc<
        crate::_project::project_joined_aggregation::ProjectNonConcreteJoinedAggregation,
    >,
    read_types: Option<&IndexMap<Expr, Arc<ValueType>>>,
) -> (Vec<Arc<Diagnostic>>, bool) {
    use crate::_project::module_semantic_fact_preservation::ProjectModuleCandidateBucketStatus as Status;
    use crate::_project::project_joined_aggregation::{
        ProjectJoinedAggregateResult as Aggregate,
        ProjectJoinedSelectedOutputIssueKind as IssueKind,
    };
    use crate::_project::project_joined_row_filter::ProjectJoinedRowFilterResult as Filter;
    use crate::_project::project_scalar_namespaces::{
        ProjectJoinedNamespaceExpressionResult as Analysis,
        ProjectJoinedNamespaceReferenceResolution as Resolution,
        analyze_project_joined_namespace_expression as analyze,
    };
    use crate::py::NameExprOrDottedNameExpr as Leaf;
    use std::collections::BTreeSet;
    let Filter::ProjectConcreteJoinedRowFilter(input_filter) = &aggregation.input_filter else {
        return (Vec::new(), false);
    };
    let namespace = &input_filter.namespace;
    let definition = _derived_definition(&input_filter.entry.owner);
    let keys: Vec<Expr> = derived!(ast, &definition, order_by_clause)
        .map(|clause| {
            ast.get(clause)
                .items
                .iter()
                .map(|&item| ast.get(item).expression)
                .collect()
        })
        .unwrap_or_default();
    let predicate =
        derived!(ast, &definition, qualify_clause).map(|clause| ast.get(clause).expression);
    let hidden = predicate.map_or_else(Vec::new, |predicate| {
        pietto_semantic::semantic::expressions::_window_expressions(ast, predicate)
    });
    let reported: BTreeSet<i64> = aggregation
        .selected_output_issues
        .iter()
        .filter(|issue| {
            matches!(
                issue.kind,
                IssueKind::CollectReadProjection | IssueKind::NestedFieldProjection
            )
        })
        .filter_map(|issue| issue.selected_output_ordinal)
        .collect();
    let mut found: Vec<Arc<Diagnostic>> = Vec::new();
    // A refused WHERE or `let:` binding reports its own errors, and its reads
    // fail as others do.
    let bound: Vec<Analysis> = namespace
        .refused
        .iter()
        .map(|&ordinal| {
            let expression = namespace.occurrences[ordinal as usize].expression;
            analyze(ast, namespace, expression, read_types)
        })
        .collect();
    let mut analyses: Vec<Analysis> = input_filter
        .refused
        .iter()
        .map(|refused| refused.expression_analysis.clone())
        .chain(bound.iter().cloned())
        .collect();
    let mut failed: BTreeSet<Arc<SourceLocation>> = BTreeSet::new();
    let fails = |analysis: &Analysis| {
        _analysis_parts(analysis).1.iter().any(|resolution| {
            matches!(resolution, Resolution::ProjectScalarReferenceResolution(resolution)
                if resolution.target.is_none()
                    && (resolution.status == Status::Ambiguous
                        || (resolution.status == Status::Absent
                            && matches!(resolution.reference.expression, Leaf::DottedNameExpr(_)))))
        })
    };
    // A window, named or not, selected or hidden in QUALIFY, and QUALIFY
    // outside its windows report here only the reads that fail, as a single
    // file's JOIN reads check them.
    let select_items = derived!(ast, &definition, select_items).clone();
    let mut read_roots: Vec<Expr> = Vec::new();
    let windows = select_items
        .iter()
        .filter_map(|&selected| match ast.get(selected).expression {
            Expr::WindowExpr(window) => Some(window),
            _ => None,
        })
        .chain(hidden.iter().copied());
    for window in windows {
        let window = ast.get(window);
        let spec = ast.get(window.spec);
        read_roots.extend(ast.get(window.call).arguments.iter().copied());
        read_roots.extend(spec.partition_by.iter().copied());
        read_roots.extend(spec.order_by.iter().map(|&item| ast.get(item).expression));
    }
    for &declaration in derived!(ast, &definition, named_windows) {
        if let Some(spec) = ast.get(declaration).spec {
            let spec = ast.get(spec);
            read_roots.extend(spec.partition_by.iter().copied());
            read_roots.extend(spec.order_by.iter().map(|&item| ast.get(item).expression));
        }
    }
    read_roots.extend(predicate);
    for root in read_roots {
        for leaf in
            crate::_project::row_expression_type_facts::scalar_field_reference_leaves(ast, root)
        {
            let leaf = match leaf {
                Leaf::NameExpr(id) => Expr::NameExpr(id),
                Leaf::DottedNameExpr(id) => Expr::DottedNameExpr(id),
            };
            let analysis = analyze(ast, namespace, leaf, read_types);
            if fails(&analysis) {
                found.extend(_analysis_parts(&analysis).0.iter().cloned());
                failed.insert(_source_location(ast, leaf));
            }
            analyses.push(analysis);
        }
    }
    let mut item_types: IndexMap<i64, Arc<ValueType>> = aggregation
        .aggregate_results
        .iter()
        .filter_map(|aggregate| match aggregate {
            Aggregate::ProjectJoinedAggregateOccurrence(aggregate) => Some((
                aggregate.selected_output_ordinal,
                Arc::clone(&aggregate.result_value_type),
            )),
            _ => None,
        })
        .collect();
    let mut output_names = BTreeSet::new();
    for (ordinal, &selected) in select_items.iter().enumerate() {
        // Only selects which of the item's errors are kept: its PIE-S2305 is
        // reported with the aggregation's own diagnostics.
        let ordinal = i64::try_from(ordinal).expect("a SELECT ordinal fits i64");
        let repeats = !_repeated_output_name(ast, selected, &mut output_names).is_empty();
        let expression = ast.get(selected).expression;
        if matches!(
            expression,
            Expr::CollectRelationExpr(_) | Expr::WindowExpr(_)
        ) {
            continue;
        }
        let analysis = analyze(ast, namespace, expression, read_types);
        if let Analysis::ProjectConcreteJoinedNamespaceExpression(concrete) = &analysis {
            item_types
                .entry(ordinal)
                .or_insert_with(|| Arc::clone(&concrete.value_type));
        }
        if !(reported.contains(&ordinal)
            || pietto_semantic::semantic::aggregates::contains_semantic_aggregate(ast, expression))
        {
            let diagnostics = _analysis_parts(&analysis).0;
            if repeats {
                found.extend(_repeated_item_diagnostics(ast, selected, diagnostics));
            } else {
                found.extend(diagnostics.iter().cloned());
            }
        }
        analyses.push(analysis);
    }
    // A binding without an error of its own is inlined as written (`k = None`).
    let mut lets: IndexMap<String, Expr> = namespace
        .unadmitted_types
        .keys()
        .map(|name| {
            let written = namespace
                .written_lets
                .as_ref()
                .and_then(|written| written.items.get(name).copied())
                .unwrap_or_else(|| panic!("KeyError: {name}"));
            (name.clone(), written)
        })
        .collect();
    lets.extend(namespace.let_values.iter().map(|value| {
        (
            ast.get(value.occurrence.binding).name.clone(),
            value.normalized_expression(),
        )
    }));
    if let Some(predicate) = predicate {
        let qualify = _mixed_qualify_diagnostics(
            ast,
            namespace,
            &definition,
            predicate,
            &hidden,
            &lets,
            &item_types,
        );
        // As a single file keeps only a failed read's own error there.
        found.extend(
            qualify
                .into_iter()
                .filter(|diagnostic| !failed.contains(&diagnostic.location)),
        );
    }
    let input_schema = pietto_semantic::semantic::model::RowSchema {
        is_unknown: true,
        ..Default::default()
    };
    // The names `analysis` reads that resolve to nothing.
    let nothing = |ast: &Ast, analysis: &Analysis| -> BTreeSet<String> {
        _analysis_parts(analysis)
            .1
            .iter()
            .filter_map(|resolution| match resolution {
                Resolution::ProjectScalarReferenceResolution(resolution)
                    if resolution.target.is_none() && resolution.status == Status::Absent =>
                {
                    match resolution.reference.expression {
                        Leaf::NameExpr(id) => Some(ast.get(id).name.clone()),
                        Leaf::DottedNameExpr(_) => None,
                    }
                }
                _ => None,
            })
            .collect()
    };
    // As in a single file, a key reads a binding refused for its value as
    // written, and what that value reads resolves as the key's own reads do.
    let mut order_lets = namespace.written_let_expressions(ast);
    order_lets.extend(
        lets.iter()
            .map(|(name, expression)| (name.clone(), *expression)),
    );
    let unbound: BTreeSet<String> = bound
        .iter()
        .flat_map(|analysis| nothing(ast, analysis))
        .collect();
    for key in keys {
        let mut resolve = |ast: &mut Ast, found: &mut Vec<Arc<Diagnostic>>| {
            if let Some(ambiguity) =
                _joined_order_output_ambiguity(ast, namespace, &definition, key)
            {
                found.push(ambiguity);
                return (order_lets.clone(), BTreeSet::new());
            }
            let first = analyze(ast, namespace, key, read_types);
            analyses.push(first.clone());
            // A name that PIE-S2329 refused reads the field it shadows, if
            // any, and never a SELECT output.
            let name = match (key, &first) {
                (
                    Expr::NameExpr(id),
                    Analysis::ProjectNonConcreteJoinedNamespaceExpression(analysis),
                ) if !order_lets.contains_key(&ast.get(id).name)
                    && !namespace.rejected.contains(&ast.get(id).name)
                    && _joined_fallback_is_absent(analysis) =>
                {
                    Some(ast.get(id).name.clone())
                }
                _ => None,
            };
            let outputs: Vec<Expr> = name.as_ref().map_or_else(Vec::new, |name| {
                select_items
                    .iter()
                    .filter(|&&selected| {
                        crate::_project::model::_projection_output_name(ast, selected).as_ref()
                            == Some(name)
                    })
                    .map(|&selected| ast.get(selected).expression)
                    .collect()
            });
            let mut key_lets = order_lets.clone();
            let analysis = match (name, outputs.as_slice()) {
                (Some(name), &[output]) if !matches!(output, Expr::WindowExpr(_)) => {
                    // The key reads that output, as a single file types it with the
                    // output's type: the name's own unknown-field error is dropped,
                    // the output's errors stand at its SELECT item, and PIE-S2380
                    // inlines the output, whose names that read nothing are no input
                    // fields.
                    key_lets.insert(name, output);
                    analyze(ast, namespace, output, read_types)
                }
                _ => {
                    if outputs.len() < 2 {
                        found.extend(_analysis_parts(&first).0.iter().cloned());
                    }
                    first
                }
            };
            let mut absent = nothing(ast, &analysis);
            absent.extend(unbound.iter().cloned());
            (key_lets, absent)
        };
        // The relation has an aggregate, as its PIE-S2312 says.
        pietto_semantic::semantic::expressions::append_order_key_diagnostics(
            ast,
            key,
            &mut found,
            &mut resolve,
            &input_schema,
            true,
            true,
        );
    }
    let read_fails = analyses.iter().any(fails);
    (found, read_fails)
}

/// `(analysis.diagnostics, analysis.resolutions)` of either joined namespace result.
fn _analysis_parts(
    analysis: &crate::_project::project_scalar_namespaces::ProjectJoinedNamespaceExpressionResult,
) -> (
    &[Arc<Diagnostic>],
    &[crate::_project::project_scalar_namespaces::ProjectJoinedNamespaceReferenceResolution],
) {
    use crate::_project::project_scalar_namespaces::ProjectJoinedNamespaceExpressionResult as Analysis;
    match analysis {
        Analysis::ProjectConcreteJoinedNamespaceExpression(analysis) => {
            (&analysis.diagnostics, &analysis.resolutions)
        }
        Analysis::ProjectNonConcreteJoinedNamespaceExpression(analysis) => {
            (&analysis.diagnostics, &analysis.resolutions)
        }
    }
}

/// py: `_project/project_final_outputs.py:5316`
pub fn _mixed_qualify_diagnostics(
    ast: &mut Ast,
    namespace: &Arc<crate::_project::project_scalar_namespaces::ProjectJoinedScalarNamespace>,
    definition: &_DerivedRelation,
    predicate: Expr,
    hidden: &[Id<WindowExpr>],
    lets: &IndexMap<String, Expr>,
    item_types: &IndexMap<i64, Arc<ValueType>>,
) -> Vec<Arc<Diagnostic>> {
    use pietto_semantic::semantic::expressions::{_UNKNOWN_VALUE_TYPE, Lets};
    use pietto_semantic::semantic::model::{RowField, RowSchema};
    let semantic_definition = match *definition {
        _DerivedRelation::TableDef(id) => pietto_semantic::py::TableDefOrQueryDef::TableDef(id),
        _DerivedRelation::QueryDef(id) => pietto_semantic::py::TableDefOrQueryDef::QueryDef(id),
    };
    let mut found = Vec::new();
    let mut value_types = pietto_semantic::semantic::expressions::ValueTypes::new();
    let select_items = derived!(ast, definition, select_items).clone();
    let from_clause = ast.get(*derived!(ast, definition, from_clause));
    let field_qualifier = from_clause
        .binding_name
        .clone()
        .unwrap_or_else(|| from_clause.source_name.clone());
    let definition_name = derived!(ast, definition, name).clone();
    let unknown_input = Arc::new(RowSchema {
        is_unknown: true,
        ..Default::default()
    });
    let no_types = IndexMap::new();
    let no_lets = IndexMap::new();
    for (ordinal, &window) in (select_items.len()..).zip(hidden) {
        let span = ast.get(window).span.clone();
        let source_id = span.path.as_deref().map_or_else(
            || pyvalue::PyStr::from(&definition_name),
            pyvalue::PyStr::clone,
        );
        let item = ast.push(SelectItem {
            span,
            alias: None,
            expression: Expr::WindowExpr(window),
        });
        pietto_semantic::semantic::window_analysis::analyze_window_expression(
            ast,
            &semantic_definition,
            item,
            i64::try_from(ordinal).expect("a hidden ordinal fits i64"),
            &source_id,
            &unknown_input,
            &field_qualifier,
            &mut IndexMap::new(),
            &mut found,
            Some(&no_types),
            Some(Lets::Plain(&no_lets)),
            None,
            None,
            false,
            true,
            true,
            false,
        );
        value_types
            .items
            .insert(Expr::WindowExpr(window), Arc::clone(&_UNKNOWN_VALUE_TYPE));
    }
    let mut fields = IndexMap::new();
    for binding in &namespace.binding_environment.bindings {
        for item in &binding.fields {
            let key = format!("{}.{}", binding.binding.name, item.evidence.name);
            fields.insert(
                key.clone(),
                Arc::new(RowField {
                    name: key,
                    resolved_type: Arc::clone(&item.value_type.resolved_type),
                    nullability: item.value_type.nullability,
                    definition: item.evidence.field_def,
                    elements: None,
                    digits: item.value_type.digits,
                }),
            );
        }
    }
    let names: Vec<Option<String>> = select_items
        .iter()
        .map(|&selected| crate::_project::model::_projection_output_name(ast, selected))
        .collect();
    let output_types: IndexMap<String, Arc<ValueType>> = names
        .iter()
        .enumerate()
        .filter_map(|(ordinal, name)| {
            let name = name.as_ref()?;
            (names
                .iter()
                .filter(|other| other.as_ref() == Some(name))
                .count()
                == 1)
                .then(|| {
                    let ordinal = i64::try_from(ordinal).expect("a SELECT ordinal fits i64");
                    let value_type = item_types.get(&ordinal).unwrap_or(&_UNKNOWN_VALUE_TYPE);
                    (name.clone(), Arc::clone(value_type))
                })
        })
        .collect();
    let let_value_types: IndexMap<String, Arc<ValueType>> = namespace
        .let_values
        .iter()
        .map(|value| {
            (
                ast.get(value.occurrence.binding).name.clone(),
                Arc::clone(&value.value_type),
            )
        })
        .collect();
    pietto_semantic::semantic::expressions::append_qualify_diagnostics(
        ast,
        &pietto_semantic::_builtin_shadows::ShadowScope::current(),
        predicate,
        semantic_definition,
        &RowSchema {
            fields,
            is_unknown: false,
            joined: true,
        },
        &mut value_types,
        &mut found,
        Some(&let_value_types),
        Some(Lets::Plain(lets)),
        // The bindings a refused `let:` clause does not admit; one without an
        // error of its own is still typed as written (`lets`).
        &namespace.refused_names(ast),
        &output_types,
        true,
        None,
    );
    found
}

/// py: `_project/project_final_outputs.py:5405`
pub fn _window_output_value_type(
    output: &Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleWindowOutputFact>,
) -> Arc<ValueType> {
    output
        .project_fact
        .as_ref()
        .filter(|_| {
            output.status
                == crate::_project::module_semantic_fact_preservation::ProjectModuleCandidateBucketStatus::Concrete
        })
        .and_then(|fact| fact.semantic_fact.result.value_type.clone())
        .expect("ValueError: Concrete replay window requires one exact result type.")
}

/// py: `_project/project_final_outputs.py:5416`
pub fn _no_join_window_scope(
    ast: &Ast,
    definition: &_DerivedRelation,
    input_schema: &Arc<crate::_project::model::ProjectRowSchema>,
    let_scope: &Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
    mode: ProjectJoinedAggregationMode,
    base_schema: &Arc<crate::_project::model::ProjectRowSchema>,
) -> Arc<pietto_semantic::semantic::window_input_analysis::WindowInputScope> {
    use crate::_project::row_expression_type_facts::project_row_schema_to_semantic_row_schema as semantic_schema;
    use pietto_semantic::semantic::window_input_analysis::WindowInputScopeKind;
    let semantic_input = semantic_schema(input_schema, false);
    let mut value_types = IndexMap::new();
    for &item in derived!(ast, definition, select_items) {
        let expression = ast.get(item).expression;
        if matches!(expression, Expr::WindowExpr(_)) {
            continue;
        }
        let field = crate::_project::model::_projection_output_name(ast, item)
            .and_then(|name| base_schema.fields.get(&name));
        if let Some(field) = field {
            value_types.insert(
                expression,
                project_row_field_to_semantic_value_type(field, field.nullability, false),
            );
        }
    }
    if mode != ProjectJoinedAggregationMode::Global {
        let from_clause = ast.get(*derived!(ast, definition, from_clause));
        let semantic_definition = match *definition {
            _DerivedRelation::TableDef(id) => {
                pietto_semantic::semantic::group_by::DerivedRelation::TableDef(id)
            }
            _DerivedRelation::QueryDef(id) => {
                pietto_semantic::semantic::group_by::DerivedRelation::QueryDef(id)
            }
        };
        return pietto_semantic::semantic::window_input_analysis::build_window_input_scope(
            ast,
            &semantic_definition,
            &semantic_input,
            from_clause
                .binding_name
                .as_deref()
                .unwrap_or(&from_clause.source_name),
            &value_types,
            Some(&let_scope.value_types),
            Some(&let_scope.binding_expressions),
            None,
            true,
        );
    }
    let bindings = base_schema
        .fields
        .values()
        .map(|field| {
            Arc::new(
                WindowInputBinding::new(
                    &field.name,
                    project_row_field_to_semantic_value_type(field, field.nullability, false),
                    WindowInputOriginKind::AggregateResult,
                    &field.name,
                    None,
                )
                .expect("a grouped result binding validates"),
            )
        })
        .collect();
    Arc::new(
        WindowInputScope::new(
            WindowInputScopeKind::GroupedResult,
            semantic_schema(base_schema, false),
            bindings,
            false,
            true,
            Vec::new(),
        )
        .expect("a grouped result scope validates"),
    )
}

/// py: `_project/project_final_outputs.py:5467`
pub fn _no_join_qualify_candidates(
    ast: &Ast,
    owner: &Arc<ProjectDeclarationOccurrence>,
    scope: &Arc<pietto_semantic::semantic::window_input_analysis::WindowInputScope>,
    selected_windows: &[Arc<
        crate::_project::module_semantic_fact_preservation::ProjectModuleWindowOutputFact,
    >],
    expression: &crate::py::NameExprOrDottedNameExpr,
) -> Vec<ProjectNoJoinQualifyCandidate> {
    use crate::py::NameExprOrDottedNameExpr as Leaf;
    use ProjectNoJoinQualifyCandidate as Candidate;
    let definition = _derived_definition(owner);
    let inputs = |leaf: &Leaf| -> Vec<Candidate> {
        let parts = match *leaf {
            Leaf::NameExpr(id) => {
                let name = &ast.get(id).name;
                return (scope.bindings.iter())
                    .filter(|item| item.name == *name)
                    .map(|item| Candidate::WindowInputBinding(Arc::clone(item)))
                    .collect();
            }
            Leaf::DottedNameExpr(id) => &ast.get(id).parts,
        };
        let from_clause = ast.get(*derived!(ast, &definition, from_clause));
        if !scope.allows_qualified_fields
            || parts.len() != 2
            || parts[0]
                != *from_clause
                    .binding_name
                    .as_ref()
                    .unwrap_or(&from_clause.source_name)
        {
            return Vec::new();
        }
        (scope.bindings.iter())
            .filter(|item| {
                item.name == parts[1] && item.origin == WindowInputOriginKind::UpstreamField
            })
            .map(|item| Candidate::WindowInputBinding(Arc::clone(item)))
            .collect()
    };
    let mut candidates = inputs(expression);
    let Leaf::NameExpr(key) = *expression else {
        return candidates;
    };
    let name = &ast.get(key).name;
    candidates.extend(
        selected_windows
            .iter()
            .filter(|item| item.output_name.as_ref() == Some(name))
            .map(|item| Candidate::ProjectModuleWindowOutputFact(Arc::clone(item))),
    );
    crate::_project::project_joined_qualify::add_row_outputs(
        ast,
        &_table_or_query(&definition),
        key,
        inputs,
        Candidate::SelectItem,
        &mut candidates,
    );
    candidates
}

/// py: `_project/project_final_outputs.py:5495`
pub fn _no_join_qualify_candidate_value_type(
    candidate: &ProjectNoJoinQualifyCandidate,
) -> Arc<ValueType> {
    match candidate {
        ProjectNoJoinQualifyCandidate::WindowInputBinding(item) => Arc::clone(&item.value_type),
        ProjectNoJoinQualifyCandidate::ProjectModuleWindowOutputFact(item) => {
            _window_output_value_type(item)
        }
        ProjectNoJoinQualifyCandidate::SelectItem(_) => {
            panic!("AssertionError: A computed output is no QUALIFY target.")
        }
    }
}

/// py: `_project/project_final_outputs.py:5505`
pub fn _validate_no_join_qualify_predicate(ast: &Ast, result: &Arc<ProjectNoJoinQualify>) {
    use crate::_project::project_joined_qualify::_ProjectQualifyPredicateNonConcreteReason as Reason;
    use crate::py::WindowComputationAnalysisOrAggregateWindowComputationEtc306895 as Analysis;
    let same = |value_types: &IndexMap<Expr, Arc<ValueType>>, key: Expr, value: &Arc<ValueType>| {
        value_types
            .get(&key)
            .is_some_and(|found| Arc::ptr_eq(found, value))
    };
    let (Some(predicate), Some(clause)) = (&result.predicate, result.clause) else {
        panic!("ValueError: Authored no-JOIN QUALIFY requires a predicate result.");
    };
    let hidden_blocked = result.hidden_attempts.iter().any(|attempt| {
        !matches!(
            attempt.analysis,
            Some(Analysis::WindowComputationAnalysis(_) | Analysis::AggregateWindowComputation(_))
        )
    });
    let reference_blocked = result
        .references
        .iter()
        .any(|resolution| resolution.target.is_none());
    let has_window = !(result.selected_windows.is_empty() && result.hidden_attempts.is_empty());
    let expected_early = if !has_window {
        Some(Reason::WindowComputationRequired)
    } else if hidden_blocked {
        Some(Reason::HiddenWindowNonConcrete)
    } else if reference_blocked {
        Some(Reason::ReferenceNonConcrete)
    } else {
        None
    };
    if expected_early.is_some() {
        assert!(
            predicate.reason == expected_early
                && predicate.kernel_value_type.is_none()
                && predicate.value_types.is_empty()
                && predicate.retention_effects.is_empty(),
            "ValueError: No-JOIN QUALIFY blocker precedence must remain exact."
        );
        return;
    }
    for resolution in &result.references {
        let expression = match resolution.expression {
            crate::py::NameExprOrDottedNameExpr::NameExpr(id) => Expr::NameExpr(id),
            crate::py::NameExprOrDottedNameExpr::DottedNameExpr(id) => Expr::DottedNameExpr(id),
        };
        assert!(
            resolution.target.as_ref().is_some_and(|target| same(
                &predicate.value_types,
                expression,
                &_no_join_qualify_candidate_value_type(target)
            )),
            "ValueError: No-JOIN QUALIFY references require exact type seeds."
        );
    }
    for attempt in &result.hidden_attempts {
        assert!(
            attempt.value_type().is_some_and(|value_type| same(
                &predicate.value_types,
                Expr::WindowExpr(attempt.expression),
                &value_type
            )),
            "ValueError: No-JOIN hidden windows require exact type seeds."
        );
    }
    let value_type = predicate
        .kernel_value_type
        .as_ref()
        .filter(|value_type| {
            same(
                &predicate.value_types,
                ast.get(clause).expression,
                value_type,
            )
        })
        .expect("ValueError: No-JOIN QUALIFY requires its exact kernel root type.");
    let has_error = predicate
        .diagnostics
        .iter()
        .any(|item| item.severity == Severity::Error);
    let valid = match predicate.reason {
        None => {
            value_type.kind == ValueTypeKind::Known
                && value_type.resolved_type.name == "Bool"
                && crate::_project::project_joined_qualify::is_sql_row_retention(
                    &predicate.retention_effects,
                )
                && !has_error
        }
        Some(Reason::ScalarKernelNonConcrete) => {
            predicate.retention_effects.is_empty()
                && (value_type.kind == ValueTypeKind::Unknown || has_error)
        }
        Some(reason) => {
            reason == Reason::KnownNonBoolPredicate
                && value_type.kind == ValueTypeKind::Known
                && value_type.resolved_type.name != "Bool"
                && predicate.retention_effects.is_empty()
                && predicate
                    .diagnostics
                    .iter()
                    .any(|item| item.code == "PIE-S2202")
        }
    };
    assert!(
        valid,
        "ValueError: No-JOIN QUALIFY predicate result lost exact semantics."
    );
}

/// py: `_project/project_final_outputs.py:5587`
pub fn _hidden_no_join_window(
    ast: &mut Ast,
    owner: &Arc<ProjectDeclarationOccurrence>,
    mode: ProjectJoinedAggregationMode,
    scope: &Arc<pietto_semantic::semantic::window_input_analysis::WindowInputScope>,
    expression: Id<WindowExpr>,
    input_context: &Arc<ProjectNoJoinWindowInput>,
    nested_leaves: &std::collections::BTreeSet<Option<Arc<SourceLocation>>>,
) -> Arc<ProjectNoJoinHiddenWindowComputation> {
    #[cfg(feature = "forge-counters")]
    pietto_semantic::forge_counters::hit("project_final_outputs._hidden_no_join_window");
    use crate::_project::window_semantics::WindowDependencyRole as Role;
    use crate::py::WindowComputationAnalysisOrAggregateWindowComputationEtc306895 as Analysis;
    use pietto_semantic::py::WindowComputationAnalysisOrAggregateWindowComputationEtc306895 as Outcome;
    use pietto_semantic::semantic::window_input_analysis::WindowInputScopeKind;
    use pietto_semantic::semantic::window_semantics::WindowComputationUnsupported;
    if ast.get(expression).use_kind != pietto_ast::ast_nodes::WindowUseKind::Inline {
        return ProjectNoJoinHiddenWindowComputation::new(
            ast,
            Arc::clone(scope),
            expression,
            None,
            IndexMap::new(),
            Vec::new(),
            Some((Arc::clone(input_context), None)),
        );
    }
    let mut value_types = IndexMap::new();
    let mut diagnostics: Vec<Arc<Diagnostic>> = Vec::new();
    let mut input_uses: Option<Vec<Arc<ProjectNoJoinHiddenWindowInputUse>>> = None;
    let from_clause = ast.get(*derived!(ast, &_derived_definition(owner), from_clause));
    let qualifier = from_clause
        .binding_name
        .clone()
        .unwrap_or_else(|| from_clause.source_name.clone());
    let mut prepare_inputs =
        |ast: &Ast, effective: Id<WindowExpr>, _: &mut IndexMap<Expr, Arc<ValueType>>| {
            let mut uses: Vec<Arc<ProjectNoJoinHiddenWindowInputUse>> = Vec::new();
            let mut ordinals: IndexMap<Role, i64> = IndexMap::new();
            for (role, source) in
                crate::_project::window_semantics::window_dependency_sources(ast, effective)
            {
                if role != Role::RelationInput
                    && !matches!(source, Expr::NameExpr(_) | Expr::DottedNameExpr(_))
                {
                    continue;
                }
                let binding = if role == Role::RelationInput {
                    None
                } else {
                    // The lookups Python's hidden-preparation window tests observe.
                    #[cfg(feature = "forge-counters")]
                    pietto_semantic::forge_counters::hit(
                        "project_final_outputs.prepare_inputs.resolve",
                    );
                    scope.resolve(ast, source, &qualifier)
                };
                let ordinal = ordinals.get(&role).copied().unwrap_or(0);
                ordinals.insert(role, ordinal + 1);
                // `targets[id(binding)]`: the target zipped with that exact binding.
                let target = binding.as_ref().map(|binding| {
                    scope
                        .bindings
                        .iter()
                        .zip(&input_context.targets)
                        .find(|(item, _)| Arc::ptr_eq(item, binding))
                        .map(|(_, target)| target.clone())
                        .expect("KeyError: a resolved binding is one of the scope's")
                });
                uses.push(ProjectNoJoinHiddenWindowInputUse::new(
                    ast,
                    Arc::clone(input_context),
                    effective,
                    source,
                    role,
                    i64::try_from(uses.len()).expect("a use ordinal fits i64"),
                    ordinal,
                    binding,
                    target,
                ));
            }
            input_uses = Some(uses);
        };
    let let_scope = &input_context.let_scope;
    let row = scope.kind == WindowInputScopeKind::Row;
    let computed = pietto_semantic::semantic::window_input_analysis::computed_let_names(
        ast,
        &let_scope.binding_expressions,
    );
    let bare_value_types = scope.bare_value_types();
    let global = mode == ProjectJoinedAggregationMode::Global;
    let call = ast.get(expression).call;
    let output_reads = scope.qualified_output_reads(ast, call, &qualifier);
    let outcome = pietto_semantic::semantic::window_analysis::analyze_window_computation(
        ast,
        expression,
        Some(&scope.row_schema),
        &qualifier,
        &mut value_types,
        &mut diagnostics,
        Some(&bare_value_types),
        scope.allows_qualified_fields,
        None,
        // As in a single file (PIE-S2103 at the call).
        global.then_some(&*pietto_semantic::semantic::window_analysis::_NO_GROUP_HIDDEN_WINDOW),
        Some(&mut prepare_inputs),
        None,
        &computed,
        row.then_some(&let_scope.binding_expressions),
        true,
        // Its arguments read a ROW scope's `let:` names, as a selected one's do.
        row.then_some(&let_scope.binding_value_types),
        row.then_some(pietto_semantic::semantic::expressions::Lets::Plain(
            &let_scope.binding_expressions,
        )),
        &std::collections::BTreeSet::new(),
    );
    let mut analysis = match outcome {
        Outcome::WindowComputationAnalysis(item) => Analysis::WindowComputationAnalysis(item),
        Outcome::AggregateWindowComputation(item) => Analysis::AggregateWindowComputation(item),
        Outcome::WindowComputationUnsupported(item) => Analysis::WindowComputationUnsupported(item),
    };
    let window = ast.get(expression);
    let spec = ast.get(window.spec);
    let values = std::iter::once(Expr::CallExpr(window.call))
        .chain(spec.partition_by.iter().copied())
        .chain(spec.order_by.iter().map(|&item| ast.get(item).expression));
    let unsupported = |reason: &str| {
        Analysis::WindowComputationUnsupported(Arc::new(WindowComputationUnsupported {
            expression,
            identity: Arc::new(window.identity.clone()),
            reason: reason.to_owned(),
        }))
    };
    let reads_nested = values.into_iter().any(|value| {
        scalar_field_reference_leaves(ast, value)
            .into_iter()
            .any(|leaf| {
                let leaf = match leaf {
                    crate::py::NameExprOrDottedNameExpr::NameExpr(id) => Expr::NameExpr(id),
                    crate::py::NameExprOrDottedNameExpr::DottedNameExpr(id) => {
                        Expr::DottedNameExpr(id)
                    }
                };
                nested_leaves.contains(&Some(_source_location(ast, leaf)))
            })
    });
    let ambiguous =
        pietto_semantic::semantic::window_analysis::ambiguous_reads(ast, scope, expression, None);
    if !ambiguous.is_empty() {
        diagnostics = ambiguous;
        analysis = unsupported("window reads a name an output and an input field share");
    } else if reads_nested {
        diagnostics = match &analysis {
            Analysis::WindowComputationUnsupported(refused) => {
                let leaves: Vec<_> = nested_leaves.iter().cloned().collect();
                crate::_project::row_expression_type_facts::without_nested_window_refusal(
                    ast,
                    &diagnostics,
                    refused.expression,
                    &refused.reason,
                    &leaves,
                )
            }
            _ => Vec::new(),
        };
        if diagnostics.is_empty() {
            analysis = unsupported("window input reads a nested relation field");
        }
    } else if matches!(analysis, Analysis::AggregateWindowComputation(_))
        && !output_reads.is_empty()
    {
        diagnostics.extend(output_reads);
        analysis = unsupported("window argument names an output as a field");
    } else {
        let wide = match &analysis {
            Analysis::WindowComputationAnalysis(item) => Some(
                pietto_semantic::py::WindowExpressionAnalysisOrAggregateWindowAnalysisEtcddcd29::WindowComputationAnalysis(Arc::clone(item)),
            ),
            Analysis::AggregateWindowComputation(item) => Some(
                pietto_semantic::py::WindowExpressionAnalysisOrAggregateWindowAnalysisEtcddcd29::AggregateWindowComputation(Arc::clone(item)),
            ),
            Analysis::WindowComputationUnsupported(_) => None,
        };
        if let Some(wide) = wide {
            // A frame offset and a count literal are checked as in a single file (PIE-S2104).
            let refused = pietto_semantic::semantic::expressions::_window_literal_range_diagnostics(
                ast,
                expression,
                &wide,
                Some(&scope.row_schema),
                &let_scope.binding_expressions,
                &std::collections::BTreeSet::new(),
            );
            if !refused.is_empty() {
                diagnostics.extend(refused);
                analysis = unsupported("window frame offset or count that no target emits");
            }
        }
    }
    ProjectNoJoinHiddenWindowComputation::new(
        ast,
        Arc::clone(scope),
        expression,
        Some(analysis),
        value_types,
        diagnostics,
        Some((Arc::clone(input_context), input_uses)),
    )
}

/// py: `_project/project_final_outputs.py:5735`
pub fn _no_join_qualify(
    ast: &mut Ast,
    owner: &Arc<ProjectDeclarationOccurrence>,
    mode: ProjectJoinedAggregationMode,
    scope: &Arc<pietto_semantic::semantic::window_input_analysis::WindowInputScope>,
    selected_windows: &[Arc<
        crate::_project::module_semantic_fact_preservation::ProjectModuleWindowOutputFact,
    >],
    input_context: &Arc<ProjectNoJoinWindowInput>,
    nested: &[Arc<Diagnostic>],
) -> Arc<ProjectNoJoinQualify> {
    use crate::_project::project_joined_qualify::_QualifyOperand as Operand;
    use crate::py::NameExprOrDottedNameExpr as Leaf;
    use crate::py::WindowComputationAnalysisOrAggregateWindowComputationEtc306895 as Analysis;
    let definition = _derived_definition(owner);
    let Some(clause) = *derived!(ast, &definition, qualify_clause) else {
        return ProjectNoJoinQualify::new(
            ast,
            Arc::clone(owner),
            ProjectNoJoinQualifyKind::Absent,
            mode,
            Arc::clone(scope),
            selected_windows.to_vec(),
            None,
            Vec::new(),
            Vec::new(),
            None,
            Some(Arc::clone(input_context)),
        );
    };
    let mut references: Vec<Arc<ProjectNoJoinQualifyReferenceResolution>> = Vec::new();
    let mut hidden: Vec<Arc<ProjectNoJoinHiddenWindowComputation>> = Vec::new();
    let mut diagnostics: Vec<Arc<Diagnostic>> = Vec::new();
    let nested_leaves: std::collections::BTreeSet<_> = nested
        .iter()
        .map(|item| Some(Arc::clone(&item.location)))
        .collect();
    let operands =
        crate::_project::project_joined_qualify::_qualify_operands(ast, ast.get(clause).expression);
    for operand in operands {
        let expression = match operand {
            Operand::WindowExpr(window) => {
                let attempt = _hidden_no_join_window(
                    ast,
                    owner,
                    mode,
                    scope,
                    window,
                    input_context,
                    &nested_leaves,
                );
                diagnostics.extend(attempt.diagnostics.iter().cloned());
                hidden.push(attempt);
                continue;
            }
            Operand::NameExpr(id) => Leaf::NameExpr(id),
            Operand::DottedNameExpr(id) => Leaf::DottedNameExpr(id),
        };
        let candidates =
            _no_join_qualify_candidates(ast, owner, scope, selected_windows, &expression);
        let resolution = ProjectNoJoinQualifyReferenceResolution::new(
            ast,
            Arc::clone(owner),
            Arc::clone(scope),
            selected_windows.to_vec(),
            expression.clone(),
            candidates,
        );
        if resolution.target.is_none() {
            diagnostics.push(
                crate::_project::project_joined_qualify::_qualify_reference_diagnostic(
                    ast,
                    owner,
                    &expression,
                    resolution.status,
                ),
            );
        }
        references.push(resolution);
    }
    let hidden_blocked = hidden.iter().any(|attempt| {
        !matches!(
            attempt.analysis,
            Some(Analysis::WindowComputationAnalysis(_) | Analysis::AggregateWindowComputation(_))
        )
    });
    let reference_blocked = references
        .iter()
        .any(|resolution| resolution.target.is_none());
    let mut value_types = IndexMap::new();
    if !hidden_blocked && !reference_blocked {
        for resolution in &references {
            let target = resolution
                .target
                .as_ref()
                .expect("AssertionError: Concrete replay QUALIFY reference lost target.");
            let expression = match resolution.expression {
                Leaf::NameExpr(id) => Expr::NameExpr(id),
                Leaf::DottedNameExpr(id) => Expr::DottedNameExpr(id),
            };
            value_types.insert(expression, _no_join_qualify_candidate_value_type(target));
        }
        for attempt in &hidden {
            let value_type = attempt
                .value_type()
                .expect("AssertionError: Concrete replay hidden window lost value type.");
            value_types.insert(Expr::WindowExpr(attempt.expression), value_type);
        }
    }
    let predicate = crate::_project::project_joined_qualify::_analyze_qualify_predicate(
        ast,
        clause,
        !(selected_windows.is_empty() && hidden.is_empty()),
        hidden_blocked,
        reference_blocked,
        &value_types,
        &crate::_project::module_semantic_fact_preservation::with_nested_references(
            &diagnostics,
            nested,
        ),
    );
    ProjectNoJoinQualify::new(
        ast,
        Arc::clone(owner),
        ProjectNoJoinQualifyKind::AuthoredQualify,
        mode,
        Arc::clone(scope),
        selected_windows.to_vec(),
        Some(clause),
        references,
        hidden,
        Some(predicate),
        Some(Arc::clone(input_context)),
    )
}

/// py: `_project/project_final_outputs.py:5837`
pub fn _no_join_final_fields(
    ast: &Ast,
    completion: &Arc<crate::_project::project_completion::ProjectCompletion>,
    owner: &Arc<ProjectDeclarationOccurrence>,
    input_schema: &Arc<crate::_project::model::ProjectRowSchema>,
    let_scope: &Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
    mode: ProjectJoinedAggregationMode,
    aggregate_readiness: Option<
        &Arc<
            crate::_project::aggregate_grouped_clause_facts::ProjectAggregateGroupedClauseReadiness,
        >,
    >,
    base_schema: &Arc<crate::_project::model::ProjectRowSchema>,
    window_outputs: &[Arc<
        crate::_project::module_semantic_fact_preservation::ProjectModuleWindowOutputFact,
    >],
    names: &[String],
    pretyped_expressions: Option<&IndexMap<Expr, Arc<ProjectNoJoinScalarExpression>>>,
) -> (
    Option<Vec<Arc<ProjectCompletedOutputField>>>,
    Option<ProjectCompletionBlocker>,
    Vec<Arc<Diagnostic>>,
) {
    use crate::_project::model::{
        ProjectRowFieldProvenanceKind as Provenance, ProjectRowResultRole as Role,
    };
    use crate::py::ProjectModuleNestedCarryFactOrSelectItem as Carry;
    use ProjectCompletedOutputSource as Source;
    use ProjectCompletionBlocker as Blocker;
    use ProjectJoinedAggregationMode as Mode;
    let definition = _derived_definition(owner);
    let select_facts = _select_facts(ast, completion, owner);
    let windows_by_ordinal: IndexMap<i64, _> = window_outputs
        .iter()
        .map(|item| (item.selected_output_ordinal, item))
        .collect();
    let input_fields: Vec<_> = input_schema.fields.values().cloned().collect();
    let type_symbols = _project_type_symbols(&input_fields);
    let let_values = crate::_project::let_scope_facts::checked_let_values(
        ast,
        let_scope,
        &let_scope.binding_expressions,
    );
    let select_items = derived!(ast, &definition, select_items);
    assert!(
        select_items.len() == names.len() && names.len() == select_facts.len(),
        "ValueError: zip() arguments have different lengths"
    );
    let mut completed = Vec::new();
    for (ordinal, ((&item, name), select_fact)) in select_items
        .iter()
        .zip(names)
        .zip(&select_facts)
        .enumerate()
    {
        let expression = ast.get(item).expression;
        let base_field = base_schema.fields.get(name);
        // An output that is only None, or that reads one. DISTINCT needs a type of each column.
        let untyped = derived!(ast, &definition, distinct_clause).is_none()
            && base_field.is_some_and(|field| {
                field.resolved_type.kind == crate::_project::model::ProjectResolvedTypeKind::Unknown
            });
        let (source, row_field) = match expression {
            Expr::WindowExpr(_) => {
                let ordinal = i64::try_from(ordinal).expect("a SELECT ordinal fits i64");
                let Some(source) = windows_by_ordinal.get(&ordinal) else {
                    return (
                        None,
                        Some(Blocker::WindowOutputs(window_outputs.to_vec())),
                        Vec::new(),
                    );
                };
                let row_field = _field_from_value_type(
                    name,
                    &_window_output_value_type(source),
                    Role::WindowResult,
                    &type_symbols,
                    Provenance::DerivedExpression,
                    &_source_location(ast, expression),
                    None,
                );
                (
                    Source::ProjectModuleWindowOutputFact(Arc::clone(source)),
                    row_field,
                )
            }
            Expr::CollectRelationExpr(collect) => {
                let source = _collect_read(ast, completion, owner, collect);
                let resolved_type = source.resolved_type();
                if mode != Mode::Absent
                    || resolved_type.is_none()
                    || base_field
                        .is_none_or(|field| Some(&field.resolved_type) != resolved_type.as_ref())
                {
                    return (
                        None,
                        Some(Blocker::ProjectModuleCollectReadFact(source)),
                        Vec::new(),
                    );
                }
                match collect_read_ordering(ast, &source) {
                    ProjectRelationOrderingResult::ProjectRelationOrdering(_) => {}
                    ProjectRelationOrderingResult::ProjectNonConcreteRelationOrdering(ordering) => {
                        return (
                            None,
                            Some(Blocker::ProjectNonConcreteRelationOrdering(ordering)),
                            Vec::new(),
                        );
                    }
                    ProjectRelationOrderingResult::None => {
                        return (
                            None,
                            Some(Blocker::ProjectModuleCollectReadFact(source)),
                            Vec::new(),
                        );
                    }
                }
                (
                    Source::ProjectModuleCollectReadFact(source),
                    base_field.cloned(),
                )
            }
            _ if mode == Mode::Absent => {
                match _no_join_carry(
                    ast,
                    completion,
                    owner,
                    select_fact,
                    input_schema,
                    let_scope,
                    base_field,
                ) {
                    Some(Carry::ProjectModuleNestedCarryFact(carried)) => (
                        Source::ProjectModuleNestedCarryFact(carried),
                        base_field.cloned(),
                    ),
                    Some(Carry::SelectItem(refused)) => {
                        return (None, Some(Blocker::SelectItem(refused)), Vec::new());
                    }
                    None => {
                        let pretyped =
                            pretyped_expressions.and_then(|types| types.get(&expression));
                        let analysis = match pretyped {
                            Some(analysis) => Arc::clone(analysis),
                            None => {
                                let facts = _semantic_facts(completion, owner);
                                _analyze_no_join_scalar_record(
                                    ast,
                                    owner,
                                    Some(completion),
                                    &[],
                                    input_schema,
                                    let_scope,
                                    &let_values,
                                    expression,
                                    Some(&facts.scalar_read_types(ast)),
                                    Some(&facts.captured_value_types),
                                    // No predicate expressions: `select_project_predicate_expression(())`.
                                    None,
                                )
                            }
                        };
                        let analysis = if untyped {
                            analysis.unread_none(ast)
                        } else {
                            analysis
                        };
                        if analysis.status != ProjectNoJoinScalarStatus::Concrete {
                            let diagnostics = analysis.diagnostics.clone();
                            return (
                                None,
                                Some(Blocker::ProjectNoJoinScalarExpression(analysis)),
                                diagnostics,
                            );
                        }
                        (
                            Source::ProjectNoJoinScalarExpression(analysis),
                            base_field.cloned(),
                        )
                    }
                }
            }
            _ => {
                let readiness = aggregate_readiness
                    .expect("AssertionError: Grouped projection lost its exact readiness.");
                let Some(row_field) = base_field else {
                    return (
                        None,
                        Some(Blocker::ProjectAggregateGroupedClauseReadiness(Arc::clone(
                            readiness,
                        ))),
                        Vec::new(),
                    );
                };
                let source = ProjectNoJoinGroupedOutput::new(
                    Arc::clone(readiness),
                    Arc::clone(select_fact),
                    Arc::clone(row_field),
                );
                (
                    Source::ProjectNoJoinGroupedOutput(source),
                    Some(Arc::clone(row_field)),
                )
            }
        };
        // Only a Collect read, a carried nested field or a nested GROUP BY key
        // (D73.05) outputs a non-scalar value.
        let Some(row_field) = row_field.filter(|row_field| {
            crate::_project::model::SCALAR_RESOLVED_TYPE_KINDS
                .contains(&row_field.resolved_type.kind)
                || untyped
                || matches!(
                    source,
                    Source::ProjectModuleCollectReadFact(_)
                        | Source::ProjectModuleNestedCarryFact(_)
                )
                || (matches!(source, Source::ProjectNoJoinGroupedOutput(_))
                    && row_field.result_role == Role::GroupKey
                    && is_nested_relation_field(Some(row_field)))
        }) else {
            return (None, Some(_source_blocker(&source)), Vec::new());
        };
        completed.push(_completed_field(
            ast,
            owner,
            select_fact,
            name,
            &row_field,
            &source,
        ));
    }
    (Some(completed), None, Vec::new())
}

/// py: `_project/project_final_outputs.py:6050`
///
/// The ORDER BY of a body without JOIN inputs; each read of a nested field of a replayed
/// body reports its PIE-S2805 (``nested``) in place of a key refusal.
pub fn _no_join_relation_ordering(
    ast: &Ast,
    owner: &Arc<ProjectDeclarationOccurrence>,
    input_schema: &Arc<crate::_project::model::ProjectRowSchema>,
    let_scope: &Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
    mode: ProjectJoinedAggregationMode,
    clause_dependencies: &[Arc<
        crate::_project::module_semantic_fact_preservation::ProjectModuleClauseDependencyFact,
    >],
    window_outputs: &[Arc<
        crate::_project::module_semantic_fact_preservation::ProjectModuleWindowOutputFact,
    >],
    outputs: &[ScalarOutput],
    nested: &[Arc<Diagnostic>],
) -> ProjectRelationOrderingResult {
    use crate::_project::module_semantic_fact_preservation::{
        ProjectModuleCandidateBucketStatus, ProjectModuleFactOccurrenceRole, with_nested_references,
    };
    use crate::_project::project_joined_aggregation::ProjectJoinedAggregationMode as Mode;
    use ProjectRelationOrderingNonConcreteReason as Reason;
    use ProjectRelationOrderingResult as Result;
    #[cfg(feature = "forge-counters")]
    pietto_semantic::forge_counters::hit("project_final_outputs._no_join_relation_ordering");
    let definition = _derived_definition(owner);
    let Some(clause) = *derived!(ast, &definition, order_by_clause) else {
        return Result::None;
    };
    let refuse = |reason, blocker, diagnostics| {
        Result::ProjectNonConcreteRelationOrdering(ProjectNonConcreteRelationOrdering::new(
            ast,
            Arc::clone(owner),
            clause,
            reason,
            blocker,
            diagnostics,
        ))
    };
    if mode == Mode::Global {
        return refuse(
            Reason::GlobalOrderUnsupported,
            ProjectRelationOrderingBlocker::Clause(clause),
            Vec::new(),
        );
    }
    let items = ast.get(clause).items.clone();
    let let_values = crate::_project::let_scope_facts::checked_let_values(
        ast,
        let_scope,
        &let_scope.binding_expressions,
    );
    if mode != Mode::Grouped {
        // Each key's errors, key by key, as a single file reports them.
        let mut found: Vec<Arc<Diagnostic>> = Vec::new();
        for &item in &items {
            let key = ast.get(item).expression;
            let ambiguity =
                _no_join_order_output_ambiguity(ast, &definition, input_schema, let_scope, key);
            for diagnostic in ambiguity.map_or_else(
                || _no_join_order_key_diagnostics(ast, &definition, input_schema, let_scope, key),
                |ambiguity| vec![ambiguity],
            ) {
                if !found.contains(&diagnostic) {
                    found.push(diagnostic);
                }
            }
        }
        if !found.is_empty() {
            return refuse(
                Reason::KeyUnresolved,
                ProjectRelationOrderingBlocker::Clause(clause),
                found,
            );
        }
    }
    let mut ordered = Vec::new();
    // The first grouped key that names no output, and the error of each.
    let mut stopped = None;
    let mut unsupported = Vec::new();
    for (ordinal, &item) in items.iter().enumerate() {
        let expression = ast.get(item).expression;
        let ordinal = i64::try_from(ordinal).expect("an ORDER ordinal fits i64");
        let (source, value_type) = if mode == Mode::Grouped {
            let facts: Vec<_> = clause_dependencies
                .iter()
                .filter(|fact| {
                    fact.role == ProjectModuleFactOccurrenceRole::GroupedOrder
                        && fact.source_ordinal == ordinal
                        && fact.source_occurrence
                            == crate::py::GroupByItemOrOrderItemOrNameExprOrCallExpr::OrderItem(
                                item,
                            )
                })
                .cloned()
                .collect();
            if !matches!(expression, Expr::NameExpr(_))
                || facts.len() != 1
                || facts[0].status != ProjectModuleCandidateBucketStatus::Concrete
                || facts[0].target_occurrences.len() != 1
                || facts[0].target_fields.len() != 1
                // A collected list may be a group key, but has no order.
                || is_nested_relation_field(facts[0].target_fields.first())
            {
                unsupported.push(
                    pietto_semantic::semantic::group_by::_grouped_order_by_unsupported_diagnostic(
                        ast,
                        expression.raw(),
                    ),
                );
                stopped.get_or_insert(ProjectRelationOrderingBlocker::ClauseDependencies(facts));
                continue;
            }
            let fact = Arc::clone(&facts[0]);
            let target = fact.target_occurrences[0].clone();
            let selected_window: Vec<_> = window_outputs
                .iter()
                .filter(|output| {
                    crate::py::SelectItemOrGroupByItem::SelectItem(output.item) == target
                })
                .collect();
            if selected_window.is_empty() {
                let target_field = &fact.target_fields[0];
                let value_type =
                    crate::_project::row_expression_type_facts::project_row_field_to_semantic_value_type(
                        target_field,
                        target_field.nullability,
                        false,
                    );
                (
                    ProjectRelationOrderSource::ProjectModuleClauseDependencyFact(fact),
                    value_type,
                )
            } else {
                assert!(
                    selected_window.len() == 1,
                    "ValueError: Grouped ORDER window target must be unique."
                );
                let source = Arc::clone(selected_window[0]);
                let value_type = _window_output_value_type(&source);
                (
                    ProjectRelationOrderSource::ProjectModuleWindowOutputFact(source),
                    value_type,
                )
            }
        } else {
            if pietto_semantic::semantic::aggregates::contains_semantic_aggregate(ast, expression) {
                let diagnostic = pietto_semantic::semantic::aggregates::invalid_context_diagnostic(
                    ast, expression, "order by",
                );
                return refuse(
                    Reason::ExpressionNonConcrete,
                    ProjectRelationOrderingBlocker::OrderItem(item),
                    vec![diagnostic],
                );
            }
            if crate::_project::row_expression_type_facts::reads_collected_list(
                ast,
                expression,
                input_schema,
            ) {
                // A list operation is typed on its own, but reads its row's
                // list only in a SELECT item: here that read is its PIE-S2805.
                return refuse(
                    Reason::ExpressionNonConcrete,
                    ProjectRelationOrderingBlocker::OrderItem(item),
                    nested.to_vec(),
                );
            }
            let analysis = _analyze_no_join_scalar_record(
                ast,
                owner,
                None,
                &[],
                input_schema,
                let_scope,
                &let_values,
                expression,
                None,
                None,
                None,
            );
            if analysis.status == ProjectNoJoinScalarStatus::Concrete {
                let value_type = analysis
                    .value_type
                    .clone()
                    .expect("AssertionError: Concrete no-JOIN ORDER lost its type.");
                (
                    ProjectRelationOrderSource::ProjectNoJoinScalarExpression(analysis),
                    value_type,
                )
            } else {
                let fallback = match expression {
                    Expr::NameExpr(name) if _no_join_fallback_is_absent(ast, &analysis) => {
                        Some(ast.get(name).name.as_str())
                    }
                    _ => None,
                };
                let selected: Vec<_> = fallback
                    .map(|name| {
                        window_outputs
                            .iter()
                            .filter(|output| output.output_name.as_deref() == Some(name))
                            .collect()
                    })
                    .unwrap_or_default();
                let named = fallback
                    .filter(|_| selected.is_empty())
                    .and_then(|name| _named_output(outputs, name));
                if let Some(named) = named {
                    named
                } else if let Some(diagnostics) =
                    none_output_key(ast, outputs, fallback, expression)
                {
                    return refuse(
                        Reason::ExpressionNonConcrete,
                        ProjectRelationOrderingBlocker::OrderItem(item),
                        diagnostics,
                    );
                } else if selected.len() != 1 {
                    let mut analysis = analysis;
                    if !nested.is_empty() {
                        let diagnostics = with_nested_references(&analysis.diagnostics, nested);
                        analysis = _replace_no_join_diagnostics(ast, &analysis, diagnostics);
                    }
                    let diagnostics = analysis.diagnostics.clone();
                    return refuse(
                        Reason::ExpressionNonConcrete,
                        ProjectRelationOrderingBlocker::NoJoinScalar(analysis),
                        diagnostics,
                    );
                } else {
                    let source = Arc::clone(selected[0]);
                    let value_type = _window_output_value_type(&source);
                    (
                        ProjectRelationOrderSource::ProjectModuleWindowOutputFact(source),
                        value_type,
                    )
                }
            }
        };
        if value_type.kind != ValueTypeKind::Known {
            // A None output of a grouped query.
            return refuse(
                Reason::ExpressionNonConcrete,
                ProjectRelationOrderingBlocker::OrderItem(item),
                Vec::new(),
            );
        }
        ordered.push(ProjectRelationOrderItem::new(
            ast,
            Arc::clone(owner),
            clause,
            ordinal,
            item,
            expression,
            _order_direction(ast, item),
            value_type,
            source,
        ));
    }
    if let Some(blocker) = stopped {
        return refuse(
            Reason::GroupedOrderUnsupported,
            blocker,
            with_nested_references(&unsupported, nested),
        );
    }
    let prepared = ordered
        .iter()
        .map(|item| _prepare_relation_order_inputs(ast, item))
        .collect();
    Result::ProjectRelationOrdering(ProjectRelationOrdering::new(
        ast,
        Arc::clone(owner),
        clause,
        ordered,
        Some(prepared),
    ))
}

/// `dataclasses.replace(analysis, diagnostics=...)`: the same analysis, checked again.
fn _replace_no_join_diagnostics(
    ast: &Ast,
    analysis: &Arc<ProjectNoJoinScalarExpression>,
    diagnostics: Vec<Arc<Diagnostic>>,
) -> Arc<ProjectNoJoinScalarExpression> {
    ProjectNoJoinScalarExpression::new(
        ast,
        Arc::clone(&analysis.owner),
        Arc::clone(&analysis.input_schema),
        Arc::clone(&analysis.let_scope),
        analysis.expression,
        analysis.status,
        analysis.value_type.clone(),
        analysis.value_types.clone(),
        diagnostics,
        analysis.existence_values.clone(),
        analysis.predicate_expression.clone(),
    )
}

/// py: `_project/project_final_outputs.py:6268`
pub fn _no_join_row_domain(
    upstream_entry: &ProjectConcreteEffectiveOutputEntry,
    mode: ProjectJoinedAggregationMode,
    readiness: Option<
        &Arc<
            crate::_project::aggregate_grouped_clause_facts::ProjectAggregateGroupedClauseReadiness,
        >,
    >,
) -> Arc<ProjectCompletedRowDomain> {
    use crate::_project::project_joined_aggregation::ProjectJoinedAggregationMode as Mode;
    use ProjectCompletedRowDomainKind as Kind;
    match mode {
        Mode::Absent => ProjectCompletedRowDomain::new(
            Kind::Preserved,
            None,
            None,
            Some(_entry_row_domain(upstream_entry)),
            Vec::new(),
        ),
        Mode::Global => ProjectCompletedRowDomain::new(Kind::Global, None, None, None, Vec::new()),
        Mode::Grouped => {
            let readiness =
                readiness.expect("AssertionError: Grouped row domain lost its exact readiness.");
            let basis: Vec<_> = readiness
                .dependency_facts
                .iter()
                .filter(|fact| {
                    fact.kind
                        == crate::_project::aggregate_grouped_clause_facts::ProjectRelationClauseDependencyKind::GroupKeyInput
                })
                .map(|fact| ProjectGroupedRowDomainBasis::ProjectRelationClauseDependencyFact(Arc::clone(fact)))
                .collect();
            assert!(
                !basis.is_empty(),
                "ValueError: Grouped row domain requires exact group-key occurrences."
            );
            ProjectCompletedRowDomain::new(Kind::Grouped, None, None, None, basis)
        }
    }
}

/// py: `_project/project_final_outputs.py:6296`
pub fn _terminal(
    base_entry: &ProjectEffectiveOutputEntry,
    reason: ProjectEffectiveOutputCompletionTerminalReason,
    blocker: ProjectCompletionBlocker,
    diagnostics: Vec<Arc<Diagnostic>>,
    joined_qualify: Option<&crate::_project::project_joined_qualify::ProjectJoinedQualifyResult>,
    replay_root: Option<&Arc<ProjectNoJoinReplayRoot>>,
    upstream_entry: Option<&ProjectEffectiveOutputCompletionEntry>,
    current_region: Option<&Arc<crate::_project::project_current_joins::ProjectCurrentJoinRegion>>,
    current_inputs: Option<
        &Arc<crate::_project::project_current_join_inputs::ProjectCurrentJoinInputScope>,
    >,
) -> Arc<ProjectEffectiveOutputCompletionTerminal> {
    _terminal_twin(
        base_entry,
        reason,
        blocker,
        diagnostics,
        joined_qualify,
        replay_root,
        upstream_entry,
        current_region,
        current_inputs,
        None,
    )
}

/// `_terminal` with the `twin` it keeps.
fn _terminal_twin(
    base_entry: &ProjectEffectiveOutputEntry,
    reason: ProjectEffectiveOutputCompletionTerminalReason,
    blocker: ProjectCompletionBlocker,
    diagnostics: Vec<Arc<Diagnostic>>,
    joined_qualify: Option<&crate::_project::project_joined_qualify::ProjectJoinedQualifyResult>,
    replay_root: Option<&Arc<ProjectNoJoinReplayRoot>>,
    upstream_entry: Option<&ProjectEffectiveOutputCompletionEntry>,
    current_region: Option<&Arc<crate::_project::project_current_joins::ProjectCurrentJoinRegion>>,
    current_inputs: Option<
        &Arc<crate::_project::project_current_join_inputs::ProjectCurrentJoinInputScope>,
    >,
    twin: Option<Arc<ProjectEffectiveOutputCompletionTerminal>>,
) -> Arc<ProjectEffectiveOutputCompletionTerminal> {
    let current_region = current_region
        .cloned()
        .or_else(|| joined_qualify.and_then(_current_region_for_result));
    ProjectEffectiveOutputCompletionTerminal::new(
        base_entry.owner(),
        base_entry.clone(),
        reason,
        blocker,
        base_entry.dependencies(),
        joined_qualify.cloned(),
        replay_root.cloned(),
        upstream_entry.cloned(),
        diagnostics,
        current_region,
        current_inputs.cloned(),
        twin,
    )
}

/// py: `_project/project_final_outputs.py:6325`
pub fn _no_join_terminal(
    ast: &Ast,
    semantic_facts: &Arc<
        crate::_project::module_semantic_fact_preservation::ProjectModuleRelationSemanticFacts,
    >,
    base_entry: &ProjectEffectiveOutputEntry,
    upstream_entry: &ProjectConcreteEffectiveOutputEntry,
    reason: ProjectEffectiveOutputCompletionTerminalReason,
    blocker: ProjectCompletionBlocker,
    diagnostics: Vec<Arc<Diagnostic>>,
) -> Arc<ProjectEffectiveOutputCompletionTerminal> {
    let replay_root = ProjectNoJoinReplayRoot::new(
        ast,
        base_entry.owner(),
        base_entry.clone(),
        upstream_entry.clone(),
        Arc::clone(semantic_facts),
        Some(blocker.clone()),
    );
    _terminal(
        base_entry,
        reason,
        blocker,
        diagnostics,
        None,
        Some(&replay_root),
        Some(&upstream_entry.completion_entry()),
        None,
        None,
    )
}

/// py: `_project/project_final_outputs.py:6351`
pub fn _entry_type_sources(
    entry: &ProjectConcreteEffectiveOutputEntry,
    position: i64,
) -> Vec<Arc<crate::_project::project_row_equivalence::ProjectRowEquivalenceField>> {
    use ProjectConcreteEffectiveOutputEntry as Entry;
    let position = usize::try_from(position).expect("a field position is non-negative");
    match entry {
        Entry::ProjectExistingEffectiveOutput(_) => Vec::new(),
        Entry::ProjectCompletedEffectiveOutput(entry) => {
            entry.fields[position].type_sources.clone()
        }
        Entry::ProjectCompletedSetOutput(entry) => entry.fields[position].type_sources(),
        Entry::ProjectCompletedValuesOutput(entry) => entry.fields[position].type_sources(),
    }
}

/// py: `_project/project_final_outputs.py:6359`
pub fn _selected_type_sources(
    ast: &Ast,
    root: &ProjectFinalOutputRoot,
    selected: &Arc<ProjectCompletedOutputField>,
) -> Vec<Arc<crate::_project::project_row_equivalence::ProjectRowEquivalenceField>> {
    let expression = ast.get(selected.item).expression;
    let name = match expression {
        Expr::NameExpr(id) => ast.get(id).name.clone(),
        Expr::DottedNameExpr(id) => ast
            .get(id)
            .parts
            .last()
            .expect("a dotted name has parts")
            .clone(),
        _ => return Vec::new(),
    };
    match (root, &selected.source) {
        (
            ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(root),
            ProjectCompletedOutputSource::ProjectNoJoinScalarExpression(_),
        ) => {
            if matches!(expression, Expr::NameExpr(_))
                && root.let_scope.value_types.contains_key(&name)
            {
                return Vec::new();
            }
            let member = root.input_schema.fields.get(&name);
            let positions: Vec<usize> = root
                .input_schema
                .fields
                .values()
                .enumerate()
                .filter(|(_, field)| member.is_some_and(|member| Arc::ptr_eq(member, field)))
                .map(|(position, _)| position)
                .collect();
            match positions[..] {
                [position] => _entry_type_sources(
                    &root.upstream_entry,
                    i64::try_from(position).expect("a schema position fits i64"),
                ),
                _ => Vec::new(),
            }
        }
        (
            ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(root),
            ProjectCompletedOutputSource::ProjectConcreteJoinedNamespaceExpression(source),
        ) if source.resolutions.len() == 1 => {
            let crate::_project::project_scalar_namespaces::ProjectJoinedNamespaceReferenceResolution::ProjectScalarReferenceResolution(resolution) = &source.resolutions[0] else {
                return Vec::new();
            };
            let Some(target) = &resolution.target else {
                return Vec::new();
            };
            let semantic = &root
                .window_stage
                .input_aggregation
                .input_filter
                .joined_semantics
                .fields
                [usize::try_from(target.position).expect("a field position is non-negative")];
            match &semantic.current_input {
                Some(current) => {
                    let crate::_project::project_current_join_inputs::ProjectCurrentInputAuthority::ProjectEffectiveJoinInputAuthority(authority) = current.authority();
                    _entry_type_sources(&authority.entry, current.field_position)
                }
                None => Vec::new(),
            }
        }
        _ => Vec::new(),
    }
}

/// py: `_project/project_final_outputs.py:6408`
pub fn _projection_domain(
    entry: &Arc<ProjectCompletedEffectiveOutput>,
) -> Arc<ProjectCompletedRowDomain> {
    match &entry.row_domain.distinct {
        None => Arc::clone(&entry.row_domain),
        Some(distinct) => Arc::clone(&distinct.input_domain),
    }
}

/// py: `_project/project_final_outputs.py:6415`: bind type and Decimal
/// provenance to the exact selected source value.
pub fn _validate_distinct_projection(
    ast: &Ast,
    root: &ProjectFinalOutputRoot,
    fields: &[Arc<ProjectCompletedOutputField>],
) {
    use ProjectCompletedOutputSource as Source;
    for selected in fields {
        let row_field = &selected.field;
        let value_type = match &selected.source {
            Source::ProjectModuleCollectReadFact(source) => {
                // A Collect output is typed by its read alone (D-S04-4).
                assert!(
                    source
                        .resolved_type()
                        .is_some_and(|resolved| *row_field.resolved_type == *resolved)
                        && row_field.nullability
                            == crate::_project::model::ProjectRowFieldNullability::NonNull,
                    "ValueError: A Collect output keeps its read's nested type."
                );
                continue;
            }
            Source::ProjectModuleNestedCarryFact(source) => {
                assert!(
                    Arc::ptr_eq(&row_field.resolved_type, &source.evidence.resolved_type)
                        && row_field.nullability == source.nullability,
                    "ValueError: A carried output keeps its field's nested type."
                );
                continue;
            }
            Source::ProjectNoJoinScalarExpression(_) | Source::ProjectNoJoinGroupedOutput(_)
                if matches!(root, ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(_)) =>
            {
                let ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(root) = root else {
                    unreachable!()
                };
                assert!(
                    root.base_state
                        .schema
                        .as_ref()
                        .and_then(|schema| schema.fields.get(&selected.output_name))
                        .is_some_and(|member| Arc::ptr_eq(member, row_field)),
                    "ValueError: DISTINCT field requires its exact pre-projection type/source."
                );
                continue;
            }
            Source::ProjectConcreteJoinedNamespaceExpression(source) => {
                if let Some(direct) = _direct_joined_field(ast, &selected.output_name, source) {
                    assert!(
                        Arc::ptr_eq(&row_field.resolved_type, &direct.resolved_type)
                            && row_field.field_def == direct.field_def
                            && row_field.nullability == direct.nullability,
                        "ValueError: DISTINCT field cannot borrow another source type."
                    );
                    continue;
                }
                Arc::clone(&source.value_type)
            }
            Source::ProjectJoinedStageOutputOccurrence(source) => Arc::clone(&source.value_type),
            Source::ProjectSelectedWindowResultBinding(source) => Arc::clone(&source.value_type),
            Source::ProjectModuleWindowOutputFact(source) => _window_output_value_type(source),
            _ => panic!("ValueError: DISTINCT field requires an exact completed source."),
        };
        // A selected window reads its input with shapes typed (`_window_output_facts`).
        let actual = project_row_field_to_semantic_value_type(
            row_field,
            row_field.nullability,
            matches!(selected.source, Source::ProjectModuleWindowOutputFact(_)),
        );
        assert!(
            row_field.field_def.is_none()
                && actual.resolved_type == value_type.resolved_type
                && actual.nullability == value_type.nullability,
            "ValueError: DISTINCT computed field cannot substitute its type evidence."
        );
    }
}

/// py: `_project/project_final_outputs.py:6486`
pub fn _validate_distinct_order_proofs(ast: &Ast, distinct: &Arc<ProjectDistinct>) {
    #[cfg(feature = "forge-counters")]
    pietto_semantic::forge_counters::hit("project_final_outputs._validate_distinct_order_proofs");
    let (expected, failure) = _distinct_ordering(
        ast,
        &distinct.root,
        &distinct.fields,
        distinct.ordering.as_ref(),
    );
    assert!(
        failure.is_none() && distinct.order_proofs.len() == expected.len(),
        "ValueError: DISTINCT ORDER requires complete determination evidence."
    );
    let same = |actual: &[ProjectRetainedTarget], required: &[ProjectRetainedTarget]| {
        actual.len() == required.len()
            && actual
                .iter()
                .zip(required)
                .all(|(item, retained)| item.is(retained))
    };
    for (actual, required) in distinct.order_proofs.iter().zip(&expected) {
        match (actual, required) {
            (
                ProjectDistinctOrderProof::Visible(item, visible, targets),
                ProjectDistinctOrderProof::Visible(
                    required_item,
                    required_visible,
                    required_targets,
                ),
            ) => {
                assert!(
                    Arc::ptr_eq(item, required_item),
                    "ValueError: DISTINCT ORDER proof lost its exact item."
                );
                assert!(
                    same(visible, required_visible) && same(targets, required_targets),
                    "ValueError: DISTINCT ORDER proof lost its visible source roots."
                );
            }
            (
                ProjectDistinctOrderProof::Determined(item, proof),
                ProjectDistinctOrderProof::Determined(required_item, current),
            ) => {
                assert!(
                    Arc::ptr_eq(item, required_item),
                    "ValueError: DISTINCT ORDER proof lost its exact item."
                );
                let facts = |result: &crate::_project::project_ir_relational_properties::ProjectIROutputDeterminationResult| {
                    result
                        .closure
                        .witness
                        .iter()
                        .map(|step| Arc::clone(&step.fact))
                        .collect::<Vec<_>>()
                };
                assert!(
                    Arc::ptr_eq(&proof.seed.index, &current.seed.index)
                        && _same_objects(&proof.seed.classes, &current.seed.classes)
                        && _same_objects(&proof.requested.classes, &current.requested.classes)
                        && proof.status
                            == crate::_project::project_ir_relational_properties::ProjectIROutputDeterminationStatus::Proven
                        && _same_objects(
                            &proof.closure.classes.classes,
                            &current.closure.classes.classes
                        )
                        && {
                            let (actual, required) = (facts(proof), facts(current));
                            actual.len() == required.len()
                                && actual.iter().zip(&required).all(|(a, b)| Arc::ptr_eq(a, b))
                        },
                    "ValueError: DISTINCT ORDER FD proof must retain its exact property roots."
                );
            }
            _ => panic!("ValueError: DISTINCT ORDER proof lost its exact item."),
        }
    }
}

/// py: `_project/project_final_outputs.py:6527`. A set operation can read the one before it several
/// times, so each domain is looked at once.
pub fn _domain_is_global(ast: &Ast, domain: &ProjectPreservedRowDomainAuthority) -> bool {
    let mut pending = vec![domain];
    let mut seen = std::collections::HashSet::new();
    while let Some(domain) = pending.pop() {
        let domain = match domain {
            ProjectPreservedRowDomainAuthority::ProjectIRProvidedIntrinsicGrain(grain) => {
                if grain.state == crate::_project::project_grain::ProjectGrainBasisState::Global {
                    return true;
                }
                continue;
            }
            ProjectPreservedRowDomainAuthority::ProjectCompletedRowDomain(domain) => domain,
        };
        if !seen.insert(Arc::as_ptr(domain)) {
            continue;
        }
        match domain.kind {
            ProjectCompletedRowDomainKind::Global => return true,
            ProjectCompletedRowDomainKind::Set => {
                let Some(origin) = &domain.set_origin else {
                    continue;
                };
                if origin.factor.is_some() {
                    continue;
                }
                let crate::py::DefinitionOrValuesRelationDefEtcab6652::Definition(
                    Definition::SetRelationDef(definition),
                ) = &origin.witness.owner.definition
                else {
                    panic!("AssertionError: a set origin's owner is a set relation");
                };
                let body = ast.get(ast.get(*definition).body);
                let read = match body.kind {
                    pietto_ast::ast_nodes::SetOperationKind::Intersect => usize::MAX,
                    _ => 1,
                };
                pending.extend(origin.input_domains.iter().take(read));
            }
            _ => pending.extend(&domain.preserved),
        }
    }
    false
}

/// A completed or ORDER source, as `_distinct_source_targets` reads it.
pub enum _DistinctSource<'a> {
    Completed(&'a ProjectCompletedOutputSource),
    Order(&'a ProjectRelationOrderSource),
}

/// py: `_project/project_final_outputs.py:6580`: read retained
/// scalar/group/window references; never infer inverse expressions.
pub fn _distinct_source_targets(
    ast: &Ast,
    source: _DistinctSource<'_>,
) -> Option<Vec<ProjectRetainedTarget>> {
    use crate::_project::project_scalar_namespaces::ProjectJoinedNamespaceReferenceResolution as Resolution;
    use ProjectCompletedOutputSource as Completed;
    use ProjectRelationOrderSource as Order;
    use ProjectRetainedTarget as Target;
    let joined = |source: &crate::_project::project_scalar_namespaces::ProjectConcreteJoinedNamespaceExpression| {
        source
            .resolutions
            .iter()
            .map(|resolution| match resolution {
                Resolution::ProjectScalarReferenceResolution(item) => item
                    .target
                    .as_ref()
                    .map_or(Target::None, |target| Target::EnvironmentField(Arc::clone(target))),
                Resolution::ProjectJoinedLetReferenceResolution(item) => {
                    Target::LetValue(Arc::clone(&item.target))
                }
            })
            .collect()
    };
    let scalar = |source: &ProjectNoJoinScalarExpression| {
        let mut targets = Vec::new();
        for leaf in scalar_field_reference_leaves(ast, source.expression) {
            let (name, bare) = match leaf {
                crate::py::NameExprOrDottedNameExpr::NameExpr(id) => {
                    (ast.get(id).name.clone(), true)
                }
                crate::py::NameExprOrDottedNameExpr::DottedNameExpr(id) => (
                    ast.get(id)
                        .parts
                        .last()
                        .expect("a dotted name has parts")
                        .clone(),
                    false,
                ),
            };
            let target = if bare && source.let_scope.value_types.contains_key(&name) {
                // The plan names a `let` by its authored expression, as an ORDER BY read does.
                (source.let_scope.bindings.iter())
                    .find(|binding| ast.get(**binding).name == name)
                    .map(|binding| Target::Expression(ast.get(*binding).expression))
            } else {
                source
                    .input_schema
                    .fields
                    .get(&name)
                    .map(|field| Target::RowField(Arc::clone(field)))
            };
            targets.push(target?);
        }
        Some(targets)
    };
    match source {
        _DistinctSource::Completed(Completed::ProjectConcreteJoinedNamespaceExpression(source))
        | _DistinctSource::Order(Order::ProjectConcreteJoinedNamespaceExpression(source)) => {
            Some(joined(source))
        }
        _DistinctSource::Completed(Completed::ProjectNoJoinScalarExpression(source))
        | _DistinctSource::Order(Order::ProjectNoJoinScalarExpression(source)) => scalar(source),
        _DistinctSource::Order(Order::ProjectJoinedWindowInputBinding(source)) => source
            .stage_output
            .as_ref()
            .map(|output| vec![Target::StageOutput(Arc::clone(output))]),
        _DistinctSource::Order(Order::ProjectModuleSelectFact(source)) => {
            Some(vec![Target::SelectItem(source.item)])
        }
        _DistinctSource::Order(Order::ProjectModuleClauseDependencyFact(source)) => Some(
            source
                .target_occurrences
                .iter()
                .map(|item| match *item {
                    crate::py::SelectItemOrGroupByItem::SelectItem(id) => Target::SelectItem(id),
                    crate::py::SelectItemOrGroupByItem::GroupByItem(id) => Target::GroupByItem(id),
                })
                .collect(),
        ),
        _DistinctSource::Completed(Completed::ProjectNoJoinGroupedOutput(source)) => {
            Some(vec![Target::SelectItem(source.select_fact.item)])
        }
        _DistinctSource::Completed(Completed::ProjectJoinedStageOutputOccurrence(source)) => {
            Some(vec![Target::StageOutput(Arc::clone(source))])
        }
        _DistinctSource::Completed(Completed::ProjectSelectedWindowResultBinding(source))
        | _DistinctSource::Order(Order::ProjectSelectedWindowResultBinding(source)) => {
            Some(vec![Target::SelectedWindow(Arc::clone(source))])
        }
        _DistinctSource::Completed(Completed::ProjectModuleWindowOutputFact(source))
        | _DistinctSource::Order(Order::ProjectModuleWindowOutputFact(source)) => {
            Some(vec![Target::WindowOutput(Arc::clone(source))])
        }
        _DistinctSource::Completed(Completed::ProjectModuleCollectReadFact(source)) => {
            Some(vec![Target::CollectRead(Arc::clone(source))])
        }
        _DistinctSource::Completed(Completed::ProjectModuleNestedCarryFact(source)) => {
            Some(vec![Target::NestedCarry(Arc::clone(source))])
        }
    }
}

/// py: `_project/project_final_outputs.py:6799`
pub fn _complete_set_output(
    ast: &Ast,
    completion: &Arc<crate::_project::project_completion::ProjectCompletion>,
    base_entry: &ProjectEffectiveOutputEntry,
    available: &[ProjectEffectiveOutputCompletionEntry],
    mut current: Option<&mut _CurrentJoinBuild>,
) -> crate::py::ProjectCompletedSetOutputOrProjectEffectiveOutputCompletionTerminalEtc170a72 {
    use crate::_project::project_set_operations::{
        ProjectSetBlocker as Blocker, ProjectSetFailure, ProjectSetFailureReason as Reason,
        ProjectSetInputScope, ProjectSetOperandUse, ProjectSetOperation, set_diagnostic,
    };
    use crate::py::ProjectCompletedSetOutputOrProjectEffectiveOutputCompletionTerminalEtc170a72 as Completed;
    use crate::py::ProjectResolvedModuleRelationReferenceOrProjectRelationBindingOccurrenceEtc16094c as Evidence;
    let scope = Arc::new(ProjectSetInputScope::new(
        ast,
        Arc::clone(completion),
        base_entry.clone(),
        available.to_vec(),
    ));
    let owner = base_entry.owner();
    let DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::SetRelationDef(set)) =
        owner.definition
    else {
        panic!("AssertionError: a set relation owner");
    };
    let set = ast.get(set);
    let body = ast.get(set.body);
    let failed = |reason: Reason, blockers: Vec<Blocker>, diagnostics: Vec<Arc<Diagnostic>>| {
        let failure = Arc::new(ProjectSetFailure {
            scope: Arc::clone(&scope),
            reason,
            blockers,
            diagnostics,
        });
        Completed::ProjectEffectiveOutputCompletionTerminal(_terminal(
            base_entry,
            ProjectEffectiveOutputCompletionTerminalReason::SetNonConcrete,
            ProjectCompletionBlocker::ProjectSetFailure(Arc::clone(&failure)),
            failure.diagnostics.clone(),
            None,
            None,
            None,
            None,
            None,
        ))
    };
    let environment = &scope.references[0].environment;
    let owner_symbols = environment.find_scoped_relation_name(&owner, &set.name);
    if owner_symbols.len() != 1 || !Arc::ptr_eq(&owner_symbols[0].target_occurrence, &owner) {
        let issues = environment.find_scoped_issues(&owner, &set.name);
        let owner_diagnostics = issues
            .iter()
            .flat_map(|issue| match &issue.diagnostic {
                Some(diagnostic) => vec![Arc::clone(diagnostic)],
                None => issue.suppressing_diagnostics.clone(),
            })
            .collect();
        let issues = issues.into_iter().map(Blocker::Issue).collect();
        return failed(Reason::InputUnavailable, issues, owner_diagnostics);
    }
    if body.quantifier.is_none() || body.operands.len() < 2 {
        let reason = if body.quantifier.is_none() {
            Reason::QuantifierRequired
        } else {
            Reason::OperandArity
        };
        return failed(
            reason,
            vec![Blocker::Body(set.body)],
            vec![set_diagnostic(
                ast,
                &scope,
                "PIE-S2341",
                "Set operations require explicit ALL/DISTINCT and at least two authored operands.",
                None,
            )],
        );
    }
    let mut uses: Vec<Arc<ProjectSetOperandUse>> = Vec::new();
    let mut blockers: Vec<Blocker> = Vec::new();
    let mut diagnostics: Vec<Arc<Diagnostic>> = Vec::new();
    let dependencies = base_entry.dependencies();
    for resolution in &scope.references {
        let ordinal = resolution.reference.operand_ordinal;
        let Some(target) = resolution.target_symbol() else {
            blockers.push(Blocker::Operand(Arc::clone(resolution)));
            diagnostics.extend(resolution.diagnostics.iter().cloned());
            continue;
        };
        let entries: Vec<_> = available
            .iter()
            .filter(|entry| Arc::ptr_eq(&entry.owner(), &target.target_occurrence))
            .collect();
        let concrete = match entries.as_slice() {
            [entry] => entry.concrete(),
            _ => None,
        };
        let Some(entry) = concrete else {
            if entries.is_empty() {
                blockers.push(Blocker::Operand(Arc::clone(resolution)));
            }
            blockers.extend(entries.iter().map(|entry| Blocker::Entry((*entry).clone())));
            // An operand relation that fails reports its own failure.
            if entries.len() != 1 {
                diagnostics.push(set_diagnostic(
                    ast,
                    &scope,
                    "PIE-S2342",
                    &format!(
                        "Set operand {} has no concrete completed output.",
                        ordinal + 1
                    ),
                    Some(usize::try_from(ordinal).expect("an operand ordinal is non-negative")),
                ));
            }
            continue;
        };
        let matching: Vec<_> = dependencies
            .iter()
            .filter(|dependency| {
                matches!(&dependency.evidence, Evidence::ProjectResolvedSetOperand(item) if Arc::ptr_eq(item, resolution))
            })
            .collect();
        assert!(
            matching.len() == 1,
            "ValueError: Set operand must have one exact pre-scheduling dependency."
        );
        let authority = match current.as_deref_mut() {
            Some(current) => current.provider(&entry),
            None => ProjectEffectiveJoinInputAuthority::new(Arc::clone(completion), entry),
        };
        uses.push(Arc::new(ProjectSetOperandUse::new(
            ast,
            Arc::clone(&scope),
            Arc::clone(resolution),
            Arc::clone(matching[0]),
            authority,
        )));
    }
    if !blockers.is_empty() {
        return failed(Reason::InputUnavailable, blockers, diagnostics);
    }
    // A set operation compares rows, and a nested field has no equality.
    for item in &uses {
        let ordinal = usize::try_from(item.resolution.reference.operand_ordinal)
            .expect("an operand ordinal is non-negative");
        let nested = item
            .fields
            .iter()
            .map(|field| crate::_project::project_row_equivalence::selected_field(&field.selected))
            .find(|field| is_nested_relation_field(Some(field)));
        if let Some(nested) = nested {
            blockers.push(Blocker::Use(Arc::clone(item)));
            let operand = body.operands[ordinal];
            diagnostics.push(
                crate::_project::row_expression_type_facts::nested_set_operand_diagnostic(
                    ast,
                    operand.raw(),
                    &ast.get(operand).relation_name,
                    &nested.name,
                ),
            );
        }
    }
    if !blockers.is_empty() {
        return failed(Reason::TypeMismatch, blockers, diagnostics);
    }
    let widths: Vec<usize> = uses.iter().map(|item| item.fields.len()).collect();
    if widths.iter().any(|width| *width != widths[0]) {
        let shown: Vec<String> = widths.iter().map(usize::to_string).collect();
        // Python's tuple repr: `(2,)` for one operand never reaches here (two at least).
        return failed(
            Reason::WidthMismatch,
            uses.iter()
                .map(|item| Blocker::Use(Arc::clone(item)))
                .collect(),
            vec![set_diagnostic(
                ast,
                &scope,
                "PIE-S2342",
                &format!("Set operand widths differ: ({}).", shown.join(", ")),
                None,
            )],
        );
    }
    for position in 0..widths[0] {
        use crate::_project::project_row_equivalence::{column_type, untyped_none};
        let column: Vec<_> = (uses.iter())
            .map(|item| Arc::clone(&item.fields[position]))
            .collect();
        // `coalesce(None, None)` has no SQL of its own, unlike a `None`.
        let computed = || {
            (uses.iter().zip(&column)).position(|(item, field)| {
                untyped_none(field) && {
                    let definition = _derived_definition(&item.authority.owner);
                    let item = derived!(ast, &definition, select_items)[position];
                    !pietto_semantic::semantic::expressions::_is_null_literal(
                        ast,
                        ast.get(item).expression,
                    )
                }
            })
        };
        let common = column_type(&column);
        let Some(operand) = common.as_ref().err().copied().or_else(computed) else {
            continue;
        };
        let field = &column[operand];
        let typed = (column[..operand].iter()).position(|field| !untyped_none(field));
        let place = format!("Set operand {}, field {}", operand + 1, position + 1);
        let name = &crate::_project::project_row_equivalence::selected_field(&field.selected).name;
        let message = if untyped_none(field) && common.is_ok() {
            format!(
                "{place}: `{name}` is None in every row; write `{name} = None`, which takes its type \
                 from the other operands"
            )
        } else if untyped_none(field) {
            format!(
                "Field {} of the set operation is None in every operand, which gives it no type; \
                 select a typed value in one of them, such as `x if test else None`",
                position + 1
            )
        } else if let Some(first) = typed.filter(|_| field.type_concrete()) {
            blockers.push(Blocker::Field(Arc::clone(&column[first])));
            let builtin = |place: usize| {
                let field = crate::_project::project_row_equivalence::selected_field(
                    &column[place].selected,
                );
                let kind = &field.resolved_type;
                let builtin = kind.kind == crate::_project::model::ProjectResolvedTypeKind::Builtin;
                builtin.then(|| (place, field.name.clone(), kind.name.clone()))
            };
            let way =
                (builtin(first).zip(builtin(operand))).map(|(one, other)| conversion(one, other));
            // Two enums of one name are told apart by their modules.
            let named = |place: usize| {
                let field = &column[place].selected;
                &crate::_project::project_row_equivalence::selected_field(field)
                    .resolved_type
                    .name
            };
            let alike = named(first) == named(operand);
            format!(
                "{place} needs a type that goes with the others: {} in operand {}, and {} in \
                 operand {}{}",
                set_field_type_text(&column[first], alike),
                first + 1,
                set_field_type_text(field, alike),
                operand + 1,
                way.unwrap_or_default()
            )
        } else if field.reason
            == Some(
                crate::_project::project_row_equivalence::ProjectRowEquivalenceReason::UnknownType,
            )
        {
            format!(
                "{place}: the type of `{name}` is not known, as where it comes from a None of an \
                 earlier query; give it a typed value there, such as `x if test else None`"
            )
        } else {
            format!(
                "{place}: {}; write its value as `Decimal(..., 18, 2)`, with the digits that it \
                 needs",
                set_field_type_text(field, false)
            )
        };
        blockers.push(Blocker::Field(Arc::clone(field)));
        diagnostics.push(set_diagnostic(
            ast,
            &scope,
            "PIE-S2343",
            &message,
            Some(operand),
        ));
    }
    if !blockers.is_empty() {
        return failed(Reason::TypeMismatch, blockers, diagnostics);
    }
    if body.kind != pietto_ast::ast_nodes::SetOperationKind::Union
        || body.quantifier == Some(pietto_ast::ast_nodes::SetOperationQuantifier::Distinct)
    {
        for (operand, item) in uses.iter().enumerate() {
            for (position, fact) in item.fields.iter().enumerate() {
                if crate::_project::project_row_equivalence::untyped_none(fact) {
                    continue;
                }
                if fact.reason.is_some() {
                    blockers.push(Blocker::Field(Arc::clone(fact)));
                    diagnostics.push(set_diagnostic(
                        ast,
                        &scope,
                        "PIE-S2344",
                        &format!(
                            "Set operand {}, field {}: {}, a type that only `union all` takes: the \
                             other set operations compare rows",
                            operand + 1,
                            position + 1,
                            set_field_type_text(fact, false)
                        ),
                        Some(operand),
                    ));
                }
            }
        }
    }
    if !blockers.is_empty() {
        return failed(Reason::EquivalenceUnsupported, blockers, diagnostics);
    }
    Completed::ProjectCompletedSetOutput(ProjectCompletedSetOutput::new(
        ast,
        Arc::new(ProjectSetOperation::new(ast, scope, uses)),
    ))
}

/// py: `_project/project_final_outputs.py:7000`
pub fn _complete_values_output(
    ast: &Ast,
    completion: &Arc<crate::_project::project_completion::ProjectCompletion>,
    base_entry: &ProjectEffectiveOutputEntry,
) -> crate::py::ProjectCompletedValuesOutputOrProjectEffectiveOutputEntry {
    use crate::py::DefinitionOrValuesRelationDefEtcab6652 as Occurrence;
    use crate::py::ProjectCompletedValuesOutputOrProjectEffectiveOutputEntry as Completed;
    use crate::py::ProjectValuesRelationOrProjectTableFunctionRelationEtce9cafe as Root;
    let owner = base_entry.owner();
    assert!(
        matches!(
            owner.definition,
            Occurrence::ValuesRelationDef(_)
                | Occurrence::TableFunctionRelationDef(_)
                | Occurrence::UnnestRelationDef(_)
        ),
        "AssertionError: a VALUES, table function or Unnest owner"
    );
    let terminal = match base_entry {
        ProjectEffectiveOutputEntry::ProjectEffectiveOutputTerminal(terminal)
            if terminal.dependencies.is_empty() =>
        {
            terminal
        }
        _ => panic!("ValueError: VALUES completion requires its dependency-free base terminal."),
    };
    let facts = _semantic_facts(completion, &owner);
    let root = match owner.definition {
        Occurrence::ValuesRelationDef(id) => Root::ProjectValuesRelation(Arc::new(
            crate::_project::project_values::ProjectValuesRelation::new(ast, id),
        )),
        Occurrence::TableFunctionRelationDef(id) => Root::ProjectTableFunctionRelation(Arc::new(
            crate::_project::project_table_function::ProjectTableFunctionRelation::new(ast, id),
        )),
        Occurrence::UnnestRelationDef(id) => {
            let unnest = facts
                .unnest_occurrence
                .clone()
                .expect("ValueError: Unnest completion requires its exact input fact.");
            Root::ProjectUnnestRelation(Arc::new(
                crate::_project::project_unnest::ProjectUnnestRelation::new(ast, id, unnest),
            ))
        }
        _ => unreachable!("checked above"),
    };
    let (_, schema, diagnostics, _) = _values_root(&root);
    assert!(
        facts.helper_diagnostics.as_slice() == diagnostics,
        "ValueError: VALUES completion lost its exact semantic diagnostics."
    );
    // An Unnest whose field is untyped also keeps its base terminal.
    if !diagnostics.is_empty() || schema.is_none() {
        return Completed::ProjectEffectiveOutputEntry(base_entry.clone());
    }
    Completed::ProjectCompletedValuesOutput(ProjectCompletedValuesOutput::new(
        Arc::clone(terminal),
        root,
    ))
}

/// `qualify.window_stage.input_aggregation.input_filter.namespace` of either
/// joined QUALIFY result.
pub fn qualify_namespace(
    qualify: &crate::_project::project_joined_qualify::ProjectJoinedQualifyResult,
) -> Arc<crate::_project::project_scalar_namespaces::ProjectJoinedScalarNamespace> {
    use crate::_project::project_joined_qualify::ProjectJoinedQualifyResult as Qualify;
    use crate::_project::project_joined_row_filter::ProjectJoinedRowFilterResult as Filter;
    match qualify {
        Qualify::ProjectConcreteJoinedQualify(qualify) => Arc::clone(
            &qualify
                .window_stage
                .input_aggregation
                .input_filter
                .namespace,
        ),
        Qualify::ProjectNonConcreteJoinedQualify(qualify) => {
            match _row_filter_of(qualify).expect("a joined aggregation keeps its filter") {
                Filter::ProjectConcreteJoinedRowFilter(filter) => Arc::clone(&filter.namespace),
                Filter::ProjectNonConcreteJoinedRowFilter(filter) => Arc::clone(&filter.namespace),
            }
        }
    }
}

/// py: `_project/project_final_outputs.py:7040`
pub fn _complete_joined_output(
    ast: &mut Ast,
    completion: &Arc<crate::_project::project_completion::ProjectCompletion>,
    base_entry: &Arc<crate::_project::project_completion::ProjectEffectiveOutputTerminal>,
    result: &crate::_project::project_joined_qualify::ProjectJoinedQualifyResult,
) -> Result<
    crate::py::ProjectCompletedEffectiveOutputOrProjectEffectiveOutputCompletionTerminalEtc1461a2,
    pyvalue::PyError,
> {
    use crate::_project::project_joined_qualify::ProjectJoinedQualifyResult as Qualify;
    use crate::py::ProjectCompletedEffectiveOutputOrProjectEffectiveOutputCompletionTerminalEtc1461a2 as Finished;
    use ProjectCompletionBlocker as Blocker;
    use ProjectEffectiveOutputCompletionTerminalReason as Reason;
    let base = ProjectEffectiveOutputEntry::ProjectEffectiveOutputTerminal(Arc::clone(base_entry));
    let stop = |reason, blocker, diagnostics| {
        Finished::ProjectEffectiveOutputCompletionTerminal(_terminal(
            &base,
            reason,
            blocker,
            diagnostics,
            Some(result),
            None,
            None,
            None,
            None,
        ))
    };
    let concrete = match result {
        Qualify::ProjectNonConcreteJoinedQualify(refused) => {
            let mut diagnostics = refused.diagnostics.clone();
            diagnostics.extend(_repeated_aggregated_select_diagnostics(
                ast, completion, refused,
            ));
            let twin = match _row_filter_of(refused) {
                Some(crate::_project::project_joined_row_filter::ProjectJoinedRowFilterResult::ProjectNonConcreteJoinedRowFilter(row_filter)) => {
                    let twin_filter =
                        crate::_project::project_joined_row_filter::refused_where_twin(ast, &row_filter);
                    _twin_output(
                        ast,
                        completion,
                        base_entry,
                        crate::_project::project_joined_row_filter::ProjectJoinedRowFilterResult::ProjectConcreteJoinedRowFilter(twin_filter),
                        Arc::clone(&row_filter.joined_semantics),
                    )?
                }
                _ => None,
            };
            return Ok(Finished::ProjectEffectiveOutputCompletionTerminal(
                _terminal_twin(
                    &base,
                    Reason::JoinedQualifyNonConcrete,
                    Blocker::ProjectNonConcreteJoinedQualify(Arc::clone(refused)),
                    diagnostics,
                    Some(result),
                    None,
                    None,
                    None,
                    None,
                    twin,
                ),
            ));
        }
        Qualify::ProjectConcreteJoinedQualify(concrete) => Arc::clone(concrete),
    };
    let owner = Arc::clone(&base_entry.owner);
    let definition = _derived_definition(&owner);
    let (names, name_diagnostics) = _output_names(ast, &definition);
    let Some(names) = names else {
        let select_items = derived!(ast, &definition, select_items).clone();
        // With every item named, only a repeated name stops the outputs, so each
        // other item still reports its own errors, as in a single file.
        let diagnostics = if select_items
            .iter()
            .all(|&item| crate::_project::model::_projection_output_name(ast, item).is_some())
        {
            _repeated_joined_select_diagnostics(ast, completion, &concrete)
        } else {
            name_diagnostics
        };
        return Ok(stop(
            Reason::ProjectionNonConcrete,
            Blocker::SelectItems(select_items),
            diagnostics,
        ));
    };
    let (fields, blocker, diagnostics) = _joined_final_fields(ast, completion, &concrete, &names);
    let Some(fields) = fields else {
        return Ok(stop(
            Reason::ProjectionNonConcrete,
            blocker.expect("a refused projection has its blocker"),
            diagnostics,
        ));
    };
    let ordering = match _joined_relation_ordering(ast, &concrete, &_completed_outputs(&fields)) {
        ProjectRelationOrderingResult::ProjectNonConcreteRelationOrdering(ordering) => {
            let diagnostics = ordering.diagnostics.clone();
            return Ok(stop(
                Reason::OrderNonConcrete,
                Blocker::ProjectNonConcreteRelationOrdering(ordering),
                diagnostics,
            ));
        }
        ProjectRelationOrderingResult::ProjectRelationOrdering(ordering) => Some(ordering),
        ProjectRelationOrderingResult::None => None,
    };
    let limit = match _relation_limit(ast, &owner) {
        ProjectRelationLimitResult::ProjectNonConcreteRelationLimit(limit) => {
            let diagnostics = limit.diagnostics.clone();
            return Ok(stop(
                Reason::LimitNonConcrete,
                Blocker::ProjectNonConcreteRelationLimit(limit),
                diagnostics,
            ));
        }
        ProjectRelationLimitResult::ProjectRelationLimit(limit) => Some(limit),
        ProjectRelationLimitResult::None => None,
    };
    let schema = Arc::new(crate::_project::model::ProjectRowSchema {
        fields: fields
            .iter()
            .map(|output| (output.output_name.clone(), Arc::clone(&output.field)))
            .collect(),
        is_unknown: false,
    });
    Ok(_finish_completed_output(
        ast,
        completion,
        &owner,
        &base,
        &ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(Arc::clone(&concrete)),
        &fields,
        &schema,
        &_joined_row_domain(&concrete),
        ordering.as_ref(),
        limit.as_ref(),
        &base_entry.dependencies,
    ))
}

/// py: `_project/project_final_outputs.py:7146`
pub fn _complete_no_join_output(
    ast: &mut Ast,
    predicate_catalog: &Arc<
        crate::_project::project_relationship_predicates::ProjectRelationshipPredicateCatalog,
    >,
    completion: &Arc<crate::_project::project_completion::ProjectCompletion>,
    base_entry: &ProjectEffectiveOutputEntry,
    upstream_entry: &ProjectConcreteEffectiveOutputEntry,
    available: &[ProjectEffectiveOutputCompletionEntry],
) -> crate::py::ProjectCompletedEffectiveOutputOrProjectEffectiveOutputCompletionTerminalEtc1461a2 {
    let _frames = pietto_semantic::semantic::expressions::PythonFrames::enter(1); // py: itself
    use crate::_project::aggregate_grouped_clause_facts::ProjectAggregateGroupedClauseReadinessStatus as ReadinessStatus;
    use crate::_project::existence_values::{ProjectAnyField, ProjectAnyLetValue};
    use crate::_project::model::{
        ProjectRelationRowSchemaReason as SchemaReason,
        ProjectRelationRowSchemaStatus as SchemaStatus,
    };
    use crate::_project::module_semantic_fact_preservation as facts;
    use crate::py::DefinitionOrValuesRelationDefEtcab6652 as Occurrence;
    use crate::py::ProjectCompletedEffectiveOutputOrProjectEffectiveOutputCompletionTerminalEtc1461a2 as Finished;
    use ProjectCompletionBlocker as Blocker;
    use ProjectEffectiveOutputCompletionTerminalReason as Reason;
    const LETS: usize = 0;
    const WHERE: usize = 1;
    const PROJECTION: usize = 2;
    const WINDOWS: usize = 3;
    const QUALIFY: usize = 4;
    const ORDER: usize = 5;
    let owner = base_entry.owner();
    let definition = _derived_definition(&owner);
    let table_or_query = _table_or_query(&definition);
    let semantic_definition = match definition {
        _DerivedRelation::TableDef(id) => pietto_semantic::py::TableDefOrQueryDef::TableDef(id),
        _DerivedRelation::QueryDef(id) => pietto_semantic::py::TableDefOrQueryDef::QueryDef(id),
    };
    let fact_definition = match definition {
        _DerivedRelation::TableDef(id) => facts::_DerivedRelation::TableDef(id),
        _DerivedRelation::QueryDef(id) => facts::_DerivedRelation::QueryDef(id),
    };
    assert!(
        derived!(ast, &definition, join_clauses).is_empty(),
        "ValueError: Effective no-JOIN replay cannot reopen authored JOIN."
    );
    let semantic = _semantic_facts(completion, &owner);
    let dependencies = base_entry.dependencies();
    let resolution = semantic
        .resolution
        .clone()
        .filter(|resolution| {
            dependencies.len() == 1
                && matches!(
                    &dependencies[0].evidence,
                    crate::py::ProjectResolvedModuleRelationReferenceOrProjectRelationBindingOccurrenceEtc16094c::ProjectResolvedModuleRelationReference(item)
                        if Arc::ptr_eq(item, resolution)
                )
                && Arc::ptr_eq(&dependencies[0].target, &upstream_entry.owner())
        })
        .expect("ValueError: No-JOIN replay requires one exact retained dependency.");
    let input_schema = _entry_schema(upstream_entry);
    macro_rules! upstream {
        ($ty:path) => {
            match resolution.target_symbol.target_occurrence.definition {
                Occurrence::Definition(Definition::SourceDef(id)) => <$ty>::SourceDef(id),
                Occurrence::Definition(Definition::TableDef(id)) => <$ty>::TableDef(id),
                Occurrence::Definition(Definition::QueryDef(id)) => <$ty>::QueryDef(id),
                Occurrence::Definition(Definition::SetRelationDef(id)) => <$ty>::SetRelationDef(id),
                Occurrence::ValuesRelationDef(id) => <$ty>::ValuesRelationDef(id),
                Occurrence::TableFunctionRelationDef(id) => <$ty>::TableFunctionRelationDef(id),
                _ => panic!("TypeError: No-JOIN replay upstream must produce rows."),
            }
        };
    }
    let let_upstream = upstream!(crate::_project::let_scope_facts::_RelationDefinition);
    let schema_upstream = upstream!(crate::py::SourceDefOrTableDefEtcd9442d);
    let uses = &completion.verification.root.join_regions.uses;
    assert!(Arc::ptr_eq(
        &predicate_catalog.semantic_result,
        &uses.semantic_result
    ));
    let predicate_expressions =
        crate::_project::project_relationship_predicates::bind_project_no_join_relationship_predicates(
            ast,
            predicate_catalog,
            &owner,
            Some(&uses.relational),
            Some(&input_schema),
        );
    let normalized_bindings: IndexMap<Id<pietto_ast::ast_nodes::LetBinding>, Expr> =
        predicate_expressions
            .iter()
            .filter_map(|record| Some((ast.cast(record.context)?, record.expression)))
            .collect();
    let failed_let_calls: Vec<_> = predicate_expressions
        .iter()
        .filter(|record| {
            ast.cast::<pietto_ast::ast_nodes::LetBinding>(record.context)
                .is_some()
        })
        .flat_map(|record| record.failed_calls.iter().cloned())
        .collect();
    let mut let_scope = crate::_project::let_scope_facts::build_project_relation_let_scope_facts(
        ast,
        &table_or_query,
        Some(&input_schema),
        Some(&let_upstream),
        None,
        (!normalized_bindings.is_empty()).then_some(&normalized_bindings),
        &failed_let_calls,
    );
    // A read of a nested field of the replayed input has no scalar value: the
    // stage that types its clause stops with its PIE-S2805 beside its own
    // diagnostics, as it stops for them. A stage that stops with neither
    // reports the later stages' instead, since a relation with a nested
    // field read reports no PIE-S2333 of its own.
    let nested = facts::nested_reference_facts(
        ast,
        &fact_definition,
        Some(&input_schema),
        &let_scope,
        owner.let_position.is_some(),
    );
    let stages: [&[Arc<Diagnostic>]; 6] = [
        &nested.lets,
        &nested.r#where,
        &nested.projection,
        &nested.windows,
        &nested.qualify,
        &nested.order,
    ];
    let stop =
        |ast: &Ast, stage: usize, reason: Reason, blocker: Blocker, own: &[Arc<Diagnostic>]| {
            let mut diagnostics = facts::with_nested_references(own, stages[stage]);
            if diagnostics.is_empty() {
                diagnostics = stages[stage + 1..]
                    .iter()
                    .flat_map(|later| later.iter().cloned())
                    .collect();
            }
            Finished::ProjectEffectiveOutputCompletionTerminal(_no_join_terminal(
                ast,
                &semantic,
                base_entry,
                upstream_entry,
                reason,
                blocker,
                diagnostics,
            ))
        };
    let (names, name_diagnostics) = _output_names(ast, &definition);
    let Some(names) = names else {
        return stop(
            ast,
            PROJECTION,
            Reason::ProjectionNonConcrete,
            Blocker::SelectItems(derived!(ast, &definition, select_items).clone()),
            &name_diagnostics,
        );
    };
    let mut let_any_values = Vec::new();
    let mut earlier_lets: Vec<Arc<ProjectAnyLetValue>> = Vec::new();
    let outer_fields: Vec<_> = input_schema
        .fields
        .values()
        .map(|field| {
            Arc::new(ProjectAnyField {
                binding: crate::py::ProjectAnyRowBindingOrProjectRelationBindingOccurrenceEtc091b0c::ProjectResolvedModuleRelationReference(Arc::clone(&resolution)),
                source_field: crate::py::ProjectRowFieldOrProjectJoinConditionFieldEtc1f7dc7::ProjectRowField(Arc::clone(field)),
            })
        })
        .collect();
    for binding in let_scope.bindings.clone() {
        let authored = ast.get(binding).expression;
        let record =
            crate::_project::project_relationship_predicates::select_project_predicate_expression(
                ast,
                &predicate_expressions,
                &owner,
                authored,
            );
        let normalized = record.as_ref().map_or(authored, |record| record.expression);
        let checked = crate::_project::existence_values::analyze_any_values(
            ast,
            &predicate_catalog.semantic_result,
            &owner,
            authored,
            normalized,
            &outer_fields,
            &earlier_lets,
            available,
            record
                .as_ref()
                .map_or(&[], |record| &record.any_expressions),
            record.as_ref().map(|record| record.any_bindings.as_slice()),
            record.as_ref().map_or(&[], |record| &record.failed_calls),
        );
        let_any_values.extend(checked.iter().cloned());
        // A typed ANY restates its rejected calls' errors, which the record owns.
        let owned_by_record: &[Arc<Diagnostic>] =
            record.as_ref().map_or(&[], |record| &record.diagnostics);
        let mut errors: Vec<Arc<Diagnostic>> = owned_by_record.to_vec();
        errors.extend(
            checked
                .iter()
                .flat_map(|value| value.diagnostics.iter())
                .filter(|item| !owned_by_record.iter().any(|own| Arc::ptr_eq(own, item)))
                .cloned(),
        );
        if !errors.is_empty() {
            let mut retained = errors.clone();
            if record
                .as_ref()
                .is_some_and(|record| !record.failed_calls.is_empty())
            {
                // A rejected call keeps the errors the LET scope scanned around
                // it; any other LET error keeps only its own diagnostics.
                retained.extend(
                    let_scope
                        .diagnostics
                        .iter()
                        .filter(|diagnostic| !errors.iter().any(|own| Arc::ptr_eq(own, diagnostic)))
                        .cloned(),
                );
            }
            return stop(
                ast,
                LETS,
                Reason::LetNonConcrete,
                Blocker::AnyValues(checked),
                &retained,
            );
        }
        if !checked.is_empty() {
            let mut next = (*let_scope).clone();
            next.existence_values = let_any_values.clone();
            for value in &checked {
                next.expression_value_types.extend(
                    value
                        .value_types
                        .iter()
                        .map(|(key, value)| (*key, Arc::clone(value))),
                );
            }
            if let [value] = checked.as_slice()
                && normalized == Expr::AnyExpr(value.expression)
            {
                // The binding is this ANY: the plan reads its type by identity, so the name and
                // the authored spelling keep the type that the check of the ANY recorded.
                let name = &ast.get(binding).name;
                for types in [&mut next.value_types, &mut next.binding_value_types] {
                    if let Some(known) = types.get_mut(name) {
                        *known = Arc::clone(&value.value_type);
                    }
                }
                next.expression_value_types
                    .insert(authored, Arc::clone(&value.value_type));
            }
            // `dataclasses.replace` runs `__post_init__` again.
            next.__post_init__(ast)
                .expect("a replaced let scope keeps its exact authority");
            let_scope = Arc::new(next);
        }
        if let Some(value_type) = let_scope.value_types.get(&ast.get(binding).name) {
            earlier_lets.push(Arc::new(ProjectAnyLetValue {
                binding,
                expression: normalized,
                value_type: Arc::clone(value_type),
                authority: crate::py::ProjectJoinedLetValueOrProjectRelationLetScopeFacts::ProjectRelationLetScopeFacts(Arc::clone(&let_scope)),
            }));
        }
    }
    use crate::_project::let_scope_facts::ProjectLetScopeFactsStatus as LetStatus;
    if !nested.lets.is_empty()
        || !matches!(let_scope.status, LetStatus::Absent | LetStatus::Concrete)
    {
        return stop(
            ast,
            LETS,
            Reason::LetNonConcrete,
            Blocker::ProjectRelationLetScopeFacts(Arc::clone(&let_scope)),
            &let_scope.diagnostics,
        );
    }
    let read_types = semantic.scalar_read_types(ast);
    let r#where = _no_join_where(
        ast,
        &owner,
        Some(completion),
        available,
        &input_schema,
        &let_scope,
        Some(&read_types),
        Some(&semantic.captured_value_types),
        &predicate_expressions,
    );
    let r#where = match r#where {
        crate::py::ProjectConcreteNoJoinWhereOrProjectNoJoinScalarExpression::ProjectNoJoinScalarExpression(refused) => {
            let diagnostics = refused.diagnostics.clone();
            return stop(ast, WHERE, Reason::WhereNonConcrete, Blocker::ProjectNoJoinScalarExpression(refused), &diagnostics);
        }
        crate::py::ProjectConcreteNoJoinWhereOrProjectNoJoinScalarExpression::ProjectConcreteNoJoinWhere(concrete) => {
            if !nested.r#where.is_empty() {
                let diagnostics = concrete.diagnostics.clone();
                return stop(ast, WHERE, Reason::WhereNonConcrete, Blocker::ProjectConcreteNoJoinWhere(concrete), &diagnostics);
            }
            concrete
        }
    };
    if let Some(no_group) = pietto_semantic::semantic::satisfying::no_group_satisfying_diagnostic(
        ast,
        semantic_definition,
    ) {
        let clause = derived!(ast, &definition, satisfying_clause).expect("a SATISFYING clause");
        return stop(
            ast,
            PROJECTION,
            Reason::AggregationNonConcrete,
            Blocker::SatisfyingClause(clause),
            &[no_group],
        );
    }
    let upstream_symbol = facts::_project_symbol_for_resolution(ast, &resolution);
    let mode = crate::_project::project_joined_aggregation::_mode(ast, &table_or_query);
    let limit = _relation_limit(ast, &owner);
    let mut aggregate_readiness = None;
    let mut pretyped_expressions: IndexMap<Expr, Arc<ProjectNoJoinScalarExpression>> =
        IndexMap::new();
    let mut pretyped_arguments: IndexMap<Expr, Arc<ProjectNoJoinScalarExpression>> =
        IndexMap::new();
    let let_values = crate::_project::let_scope_facts::checked_let_values(
        ast,
        &let_scope,
        &let_scope.binding_expressions,
    );
    let select_items = derived!(ast, &definition, select_items).clone();
    // Both passes inspect the same predicate and scalar facts. Pretyping
    // first checks that there is a predicate or an ANY value to analyze.
    let predicate_record = |ast: &mut Ast, expression| {
        crate::_project::project_relationship_predicates::select_project_predicate_expression(
            ast,
            &predicate_expressions,
            &owner,
            expression,
        )
    };
    let analyze_item = |ast: &Ast, expression, record| {
        _analyze_no_join_scalar_record(
            ast,
            &owner,
            Some(completion),
            available,
            &input_schema,
            &let_scope,
            &let_values,
            expression,
            Some(&read_types),
            Some(&semantic.captured_value_types),
            record,
        )
    };
    // Each error of the items that hold no aggregate, but one where an error is `reported`: what
    // stops the relation reports its own alone.
    let item_errors = |ast: &mut Ast, reported: &[Arc<Diagnostic>]| {
        let mut found: Vec<Arc<Diagnostic>> = Vec::new();
        for &item in &select_items {
            let expression = ast.get(item).expression;
            if matches!(
                expression,
                Expr::WindowExpr(_) | Expr::CollectRelationExpr(_)
            ) || pietto_semantic::semantic::aggregates::contains_semantic_aggregate(
                ast, expression,
            ) {
                continue;
            }
            let record = predicate_record(ast, expression);
            let analysis = analyze_item(ast, expression, record);
            found.extend(
                (analysis.diagnostics.iter())
                    .filter(|error| {
                        error.severity == Severity::Error
                            && !(reported.iter()).any(|item| item.location == error.location)
                    })
                    .cloned(),
            );
        }
        found
    };
    let pretype =
        |ast: &mut Ast,
         expression: Expr,
         reason: Reason,
         into: &mut IndexMap<Expr, Arc<ProjectNoJoinScalarExpression>>| {
            let record = predicate_record(ast, expression);
            if record.is_none()
                && !crate::_project::existence_values::expression_has_any_values(
                    ast,
                    &predicate_catalog.semantic_result,
                    &owner,
                    expression,
                )
            {
                return None;
            }
            let analysis = analyze_item(ast, expression, record);
            if analysis.status != ProjectNoJoinScalarStatus::Concrete {
                let found = item_errors(ast, &analysis.diagnostics);
                let diagnostics = facts::merge_in_source_order(&analysis.diagnostics, &found);
                return Some(stop(
                    ast,
                    PROJECTION,
                    reason,
                    Blocker::ProjectNoJoinScalarExpression(analysis),
                    &diagnostics,
                ));
            }
            into.insert(expression, analysis);
            None
        };
    if mode != ProjectJoinedAggregationMode::Absent {
        use pietto_semantic::semantic::aggregates::{
            aggregate_composition_leaves, is_semantic_aggregate_call,
        };
        for &item in &select_items {
            let Some(parts) = aggregate_composition_leaves(ast, ast.get(item).expression) else {
                continue;
            };
            for leaf in parts {
                let Expr::CallExpr(call) = leaf else {
                    continue;
                };
                if !is_semantic_aggregate_call(ast, leaf) {
                    continue;
                }
                let [argument] = ast.get(call).arguments[..] else {
                    continue;
                };
                if let Some(stopped) = pretype(
                    ast,
                    argument,
                    Reason::AggregationNonConcrete,
                    &mut pretyped_arguments,
                ) {
                    return stopped;
                }
            }
        }
    }
    let base_state;
    let aggregate_result_facts: Vec<crate::_project::model::ProjectAnyAggregateResultFact>;
    if mode == ProjectJoinedAggregationMode::Absent {
        for &item in &select_items {
            let expression = ast.get(item).expression;
            // The window stage types a window, whose call is no scalar one.
            if matches!(expression, Expr::WindowExpr(_)) {
                continue;
            }
            if let Some(stopped) = pretype(
                ast,
                expression,
                Reason::ProjectionNonConcrete,
                &mut pretyped_expressions,
            ) {
                return stopped;
            }
        }
        let schema_result = crate::_project::model::_project_direct_relation_row_schema(
            ast,
            &table_or_query,
            &input_schema,
            &upstream_symbol,
            &schema_upstream,
            None,
            &owner.identity.module_path,
            Some(&let_scope),
            Some(&read_types),
            Some(&semantic.captured_value_types),
            false,
            Some(&pretyped_expressions),
            Some(&semantic.collect_read_types(ast)),
            false,
        );
        base_state = crate::_project::model::_project_relation_row_schema_state_from_result(
            &schema_result,
            if matches!(
                schema_upstream,
                crate::py::SourceDefOrTableDefEtcd9442d::SourceDef(_)
            ) {
                SchemaReason::DirectSourceConcrete
            } else {
                SchemaReason::RelationUpstreamConcrete
            },
        )
        .expect("a direct row schema result has one exact state");
        if !nested.projection.is_empty() || base_state.status != SchemaStatus::Concrete {
            // The schema types each item and drops why one has no type.
            let mut diagnostics = schema_result.diagnostics.clone();
            diagnostics.extend(item_errors(ast, &schema_result.diagnostics));
            return stop(
                ast,
                PROJECTION,
                Reason::ProjectionNonConcrete,
                Blocker::ProjectRelationRowSchemaState(Arc::clone(&base_state)),
                &diagnostics,
            );
        }
        aggregate_result_facts = Vec::new();
    } else {
        let built = crate::_project::aggregate_grouped_clause_facts::build_project_aggregate_grouped_clause_readiness(
            ast,
            &table_or_query,
            &input_schema,
            &upstream_symbol,
            &owner.identity.module_path,
            Some(&let_scope),
            true,
            Some(&pretyped_arguments),
        );
        let readiness =
            crate::_project::aggregate_grouped_clause_facts::with_single_file_grouping_diagnostics(
                ast,
                &built,
                &semantic.base_row_fact.state,
                &input_schema,
                Some(&let_scope),
            );
        base_state = Arc::clone(&readiness.finalization.state);
        if !nested.projection.is_empty()
            || base_state.status != SchemaStatus::Concrete
            || (derived!(ast, &definition, satisfying_clause).is_some()
                && readiness.status != ReadinessStatus::Concrete)
            || (readiness.status != ReadinessStatus::Concrete
                && derived!(ast, &definition, order_by_clause).is_none()
                && !matches!(
                    limit,
                    ProjectRelationLimitResult::ProjectNonConcreteRelationLimit(_)
                ))
        {
            let found = item_errors(ast, &readiness.diagnostics);
            let diagnostics = facts::merge_in_source_order(&readiness.diagnostics, &found);
            return stop(
                ast,
                PROJECTION,
                Reason::AggregationNonConcrete,
                Blocker::ProjectAggregateGroupedClauseReadiness(readiness),
                &diagnostics,
            );
        }
        aggregate_result_facts = select_items
            .iter()
            .filter(|&&item| !matches!(ast.get(item).expression, Expr::WindowExpr(_)))
            .filter_map(|&item| {
                let name = crate::_project::model::_projection_output_name(ast, item)?;
                readiness
                    .finalization
                    .aggregate_result_facts
                    .get(&name)
                    .cloned()
            })
            .collect();
        aggregate_readiness = Some(readiness);
    }
    let base_schema = base_state
        .schema
        .clone()
        .filter(|schema| !schema.is_unknown)
        .expect("AssertionError: Concrete replay base state lost its schema.");
    let selected_window_items: Vec<_> = select_items
        .iter()
        .copied()
        .filter(|&item| matches!(ast.get(item).expression, Expr::WindowExpr(_)))
        .collect();
    if mode == ProjectJoinedAggregationMode::Global && !selected_window_items.is_empty() {
        return stop(
            ast,
            WINDOWS,
            Reason::WindowNonConcrete,
            Blocker::SelectItems(selected_window_items),
            &[],
        );
    }
    let named = match &semantic.named_window_namespace {
        Some(crate::py::ResolvedNamedWindowNamespaceOrNamedWindowResolutionFailure::NamedWindowResolutionFailure(failure)) => {
            let diagnostics = pietto_semantic::semantic::window_analysis::named_window_resolution_diagnostics(
                ast,
                &pietto_semantic::py::NamedWindowResolutionFailureOrNamedWindowUseResolutionFailure::NamedWindowResolutionFailure(Arc::clone(failure)),
            );
            return stop(ast, WINDOWS, Reason::WindowNonConcrete, Blocker::NamedWindowResolutionFailure(Arc::clone(failure)), &diagnostics);
        }
        Some(crate::py::ResolvedNamedWindowNamespaceOrNamedWindowResolutionFailure::ResolvedNamedWindowNamespace(named)) => Some(named),
        None => None,
    };
    let (window_state, window_outputs) = facts::_window_output_facts(
        ast,
        &owner,
        &fact_definition,
        &input_schema,
        &upstream_symbol,
        &let_scope,
        &base_state,
        &completion.plan.semantic_facts.capabilities,
        named,
    );
    if !nested.windows.is_empty()
        || window_state.status != SchemaStatus::Concrete
        || window_outputs
            .iter()
            .any(|output| output.status != facts::ProjectModuleCandidateBucketStatus::Concrete)
    {
        let diagnostics: Vec<_> = window_outputs
            .iter()
            .flat_map(|output| output.diagnostics.iter().cloned())
            .collect();
        return stop(
            ast,
            WINDOWS,
            Reason::WindowNonConcrete,
            Blocker::WindowOutputs(window_outputs),
            &diagnostics,
        );
    }
    let window_scope = _no_join_window_scope(
        ast,
        &definition,
        &input_schema,
        &let_scope,
        mode,
        &base_schema,
    );
    let clause_dependencies = facts::_clause_dependency_facts(
        ast,
        &owner,
        &fact_definition,
        Some(&input_schema),
        facts::ProjectModuleCandidateBucketStatus::Concrete,
        &base_state,
        Some(&window_state),
        &let_scope,
        &aggregate_result_facts,
        &facts::_computed_group_keys(aggregate_readiness.as_ref()),
    );
    let input_context = ProjectNoJoinWindowInput::new(
        ast,
        Arc::clone(&owner),
        Arc::clone(&window_scope),
        Arc::clone(&input_schema),
        Arc::clone(&let_scope),
        Arc::clone(&base_schema),
        facts::_window_project_targets(
            ast,
            &fact_definition,
            &window_scope,
            &input_schema,
            &let_scope,
            &base_schema,
        ),
    );
    let qualify = _no_join_qualify(
        ast,
        &owner,
        mode,
        &window_scope,
        &window_outputs,
        &input_context,
        &nested.qualify,
    );
    if !nested.qualify.is_empty() || !qualify.concrete() {
        let diagnostics = qualify
            .predicate
            .as_ref()
            .expect("AssertionError: Authored replay QUALIFY lost its predicate result.")
            .diagnostics
            .clone();
        return stop(
            ast,
            QUALIFY,
            Reason::QualifyNonConcrete,
            Blocker::ProjectNoJoinQualify(qualify),
            &diagnostics,
        );
    }
    let (fields, blocker, diagnostics) = _no_join_final_fields(
        ast,
        completion,
        &owner,
        &input_schema,
        &let_scope,
        mode,
        aggregate_readiness.as_ref(),
        &base_schema,
        &window_outputs,
        &names,
        Some(&pretyped_expressions),
    );
    let Some(fields) = fields else {
        return stop(
            ast,
            PROJECTION,
            Reason::ProjectionNonConcrete,
            blocker.expect("a refused projection names its blocker"),
            &diagnostics,
        );
    };
    let ordering = _no_join_relation_ordering(
        ast,
        &owner,
        &input_schema,
        &let_scope,
        mode,
        &clause_dependencies,
        &window_outputs,
        &_completed_outputs(&fields),
        &nested.order,
    );
    if let ProjectRelationLimitResult::ProjectNonConcreteRelationLimit(limit) = &limit {
        // A LIMIT error is reported whatever ORDER BY is, with the ORDER BY
        // errors a check reports of any relation without JOIN inputs, each
        // read of a nested field included.
        let checked: &[Arc<Diagnostic>] = match &ordering {
            ProjectRelationOrderingResult::ProjectNonConcreteRelationOrdering(ordering)
                if ordering.reason == ProjectRelationOrderingNonConcreteReason::KeyUnresolved =>
            {
                &ordering.diagnostics
            }
            _ => &[],
        };
        let mut diagnostics = facts::with_nested_references(checked, &nested.order);
        diagnostics.extend(limit.diagnostics.iter().cloned());
        return Finished::ProjectEffectiveOutputCompletionTerminal(_no_join_terminal(
            ast,
            &semantic,
            base_entry,
            upstream_entry,
            Reason::LimitNonConcrete,
            Blocker::ProjectNonConcreteRelationLimit(Arc::clone(limit)),
            diagnostics,
        ));
    }
    let ordering = match ordering {
        ProjectRelationOrderingResult::ProjectNonConcreteRelationOrdering(ordering) => {
            let diagnostics = ordering.diagnostics.clone();
            return stop(
                ast,
                ORDER,
                Reason::OrderNonConcrete,
                Blocker::ProjectNonConcreteRelationOrdering(ordering),
                &diagnostics,
            );
        }
        ProjectRelationOrderingResult::ProjectRelationOrdering(ordering) => {
            if !nested.order.is_empty() {
                return stop(
                    ast,
                    ORDER,
                    Reason::OrderNonConcrete,
                    Blocker::ProjectRelationOrdering(ordering),
                    &[],
                );
            }
            Some(ordering)
        }
        ProjectRelationOrderingResult::None => {
            assert!(
                nested.order.is_empty(),
                "a nested ORDER BY read has its ORDER BY"
            );
            None
        }
    };
    let replay_root = ProjectNoJoinReplayRoot::new(
        ast,
        Arc::clone(&owner),
        base_entry.clone(),
        upstream_entry.clone(),
        Arc::clone(&semantic),
        None,
    );
    let replay = ProjectConcreteNoJoinReplay::new(
        ast,
        ProjectConcreteNoJoinReplay {
            owner: Arc::clone(&owner),
            replay_root,
            base_entry: base_entry.clone(),
            upstream_entry: upstream_entry.clone(),
            semantic_facts: Arc::clone(&semantic),
            input_schema: Arc::clone(&input_schema),
            let_scope: Arc::clone(&let_scope),
            r#where,
            mode,
            aggregate_readiness: aggregate_readiness.clone(),
            base_state,
            window_state,
            window_outputs,
            window_scope,
            clause_dependencies,
            qualify,
            predicate_expressions,
        },
    );
    let schema = Arc::new(crate::_project::model::ProjectRowSchema {
        fields: fields
            .iter()
            .map(|output| (output.output_name.clone(), Arc::clone(&output.field)))
            .collect(),
        is_unknown: false,
    });
    let limit = match limit {
        ProjectRelationLimitResult::ProjectRelationLimit(limit) => Some(limit),
        _ => None,
    };
    _finish_completed_output(
        ast,
        completion,
        &owner,
        base_entry,
        &ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(replay),
        &fields,
        &schema,
        &_no_join_row_domain(upstream_entry, mode, aggregate_readiness.as_ref()),
        ordering.as_ref(),
        limit.as_ref(),
        &dependencies,
    )
}

/// py: `_project/project_final_outputs.py:7885`
pub fn _validate_current_terminal(terminal: &Arc<ProjectEffectiveOutputCompletionTerminal>) {
    use crate::_project::project_joined_qualify::ProjectJoinedQualifyResult as Qualify;
    use ProjectCompletionBlocker as Blocker;
    use ProjectEffectiveOutputCompletionTerminalReason as Reason;
    let region = terminal
        .current_region
        .as_ref()
        .expect("ValueError: Current terminal requires exact local JOIN authority.");
    assert!(
        Arc::ptr_eq(&region.ledger.owner, &terminal.owner)
            && matches!(&terminal.base_entry,
                ProjectEffectiveOutputEntry::ProjectEffectiveOutputTerminal(base)
                    if base.cycle_blocker.is_none())
            && terminal.replay_root.is_none()
            && terminal.upstream_entry.is_none(),
        "ValueError: Current terminal requires exact local JOIN authority."
    );
    match &terminal.joined_qualify {
        None => {
            let Blocker::ProjectNonConcreteJoinedRowSemantics(blocker) = &terminal.blocker else {
                panic!("ValueError: Current readiness terminal requires its exact blocker.");
            };
            assert!(
                terminal.reason == Reason::CurrentJoinTailNonConcrete,
                "ValueError: Current readiness terminal requires its exact blocker."
            );
            let environment = match &blocker.namespaces {
                crate::_project::project_scalar_namespaces::ProjectJoinedLetNamespaceResult::ProjectConcreteJoinedLetNamespaces(namespaces) => &namespaces.binding_environment,
                crate::_project::project_scalar_namespaces::ProjectJoinedLetNamespaceResult::ProjectNonConcreteJoinedLetNamespaces(namespaces) => &namespaces.binding_environment,
            };
            assert!(
                Arc::ptr_eq(&environment.row_source.region, region),
                "ValueError: Current readiness blocker lost exact JOIN membership."
            );
        }
        Some(result) => {
            assert!(
                _current_region_for_result(result).is_some_and(|found| Arc::ptr_eq(&found, region)),
                "ValueError: Current terminal cannot substitute an alternate tail root."
            );
            if terminal.reason == Reason::JoinedQualifyNonConcrete {
                assert!(
                    matches!((result, &terminal.blocker), (
                        Qualify::ProjectNonConcreteJoinedQualify(result),
                        Blocker::ProjectNonConcreteJoinedQualify(blocker),
                    ) if Arc::ptr_eq(result, blocker)),
                    "ValueError: Current terminal must retain its exact QUALIFY blocker."
                );
            } else {
                assert!(
                    matches!(result, Qualify::ProjectConcreteJoinedQualify(_))
                        && matches!(
                            terminal.reason,
                            Reason::DistinctNonConcrete
                                | Reason::ProjectionNonConcrete
                                | Reason::OrderNonConcrete
                                | Reason::LimitNonConcrete
                        ),
                    "ValueError: Current terminal requires concrete tail evidence for finalization."
                );
            }
        }
    }
}

/// py: `_project/project_final_outputs.py:7935`. Each current region's owner (by `id`) with
/// its region, readiness and, for a concrete readiness, its one local tail result.
///
/// A binding's adapter is checked by its own `validate()`; the field-graft replay is not
/// repeated: the adapter's only constructor built its fields from the same entry.
pub fn _validate_current_inventory(
    overlay: &ProjectEffectiveOutputCompletion,
) -> IndexMap<
    usize,
    (
        Arc<crate::_project::project_current_joins::ProjectCurrentJoinRegion>,
        crate::py::ProjectConcreteJoinedRowSemanticsOrProjectNonConcreteJoinedRowSemanticsEtc7d2e43,
        Option<crate::_project::project_joined_qualify::ProjectJoinedQualifyResult>,
    ),
> {
    use crate::_project::project_current_join_inputs::{
        ProjectCurrentInputAuthority, materialized_input,
    };
    use crate::py::ProjectConcreteJoinedRowSemanticsOrProjectNonConcreteJoinedRowSemanticsEtc7d2e43 as Readiness;
    use crate::py::ProjectCurrentMaterializedInputOrProjectCurrentJoinRegion as Event;
    use crate::py::ProjectJoinConditionSetOrProjectJoinConditionCompletion as Operative;
    let id = |owner: &Arc<ProjectDeclarationOccurrence>| Arc::as_ptr(owner) as usize;
    let in_schedule_order = |owners: Vec<Arc<ProjectDeclarationOccurrence>>| {
        let expected: Vec<_> = overlay
            .schedule
            .iter()
            .filter(|owner| owners.iter().any(|item| Arc::ptr_eq(owner, item)))
            .collect();
        owners.len() == expected.len()
            && owners.iter().zip(expected).all(|(a, b)| Arc::ptr_eq(a, b))
    };
    let Some(historical) = &overlay.condition_authority else {
        assert!(
            overlay.current_regions.is_empty()
                && overlay.current_readiness.is_empty()
                && overlay.current_tails.is_empty()
                && overlay.input_scopes.is_empty()
                && overlay.allocation_events.is_empty()
                && overlay.operative_conditions.is_none(),
            "ValueError: Current completion requires its exact condition authority."
        );
        return IndexMap::new();
    };
    assert!(
        Arc::ptr_eq(
            &historical.uses,
            &overlay.base.verification.root.join_regions.uses
        ),
        "ValueError: Current completion roots must share exact historical authority."
    );
    let operative = match &overlay.operative_conditions {
        Some(Operative::ProjectJoinConditionSet(set)) if Arc::ptr_eq(set, historical) => {
            &set.entries
        }
        Some(Operative::ProjectJoinConditionCompletion(set))
            if Arc::ptr_eq(&set.historical, historical) =>
        {
            &set.entries
        }
        _ => panic!("ValueError: Current completion requires its exact operative condition tuple."),
    };
    assert!(
        in_schedule_order(
            overlay
                .input_scopes
                .iter()
                .map(|scope| Arc::clone(&scope.ledger.owner))
                .collect()
        ),
        "ValueError: Current input scopes require unique scheduled owner order."
    );
    let entries: IndexMap<usize, &ProjectEffectiveOutputCompletionEntry> = overlay
        .entries
        .iter()
        .map(|entry| (id(&entry.owner()), entry))
        .collect();
    let mut prefix: Vec<ProjectEffectiveOutputCompletionEntry> = overlay
        .base
        .topology
        .blocked_owners
        .iter()
        .map(|owner| entries[&id(owner)].clone())
        .collect();
    for owner in &overlay.schedule {
        if let Some(scope) = overlay
            .input_scopes
            .iter()
            .find(|scope| Arc::ptr_eq(&scope.ledger.owner, owner))
        {
            assert!(
                Arc::ptr_eq(&scope.completion, &overlay.base)
                    && Arc::ptr_eq(&scope.uses, &historical.uses)
                    && _same_objects(&scope.available_entries, &prefix),
                "ValueError: Current input scope must retain the exact available prefix."
            );
            scope.__post_init__();
            for binding in &scope.bindings {
                if let Some(ProjectCurrentInputAuthority::ProjectEffectiveJoinInputAuthority(
                    authority,
                )) = &binding.authority
                {
                    authority.validate();
                }
            }
        }
        prefix.push(entries[&id(owner)].clone());
    }
    for condition in operative {
        let Some(inputs) = &condition.inputs else {
            continue;
        };
        assert!(
            overlay
                .input_scopes
                .iter()
                .any(|scope| Arc::ptr_eq(&inputs.scope, scope)),
            "ValueError: Operative condition lost its exact retained input scope."
        );
        let position = condition.r#use.identity.join_position;
        let expected: Vec<_> = operative
            .iter()
            .filter(|item| {
                Arc::ptr_eq(&item.ledger, &condition.ledger)
                    && item.r#use.identity.join_position < position
            })
            .collect();
        assert!(
            inputs.prefix.len() == expected.len()
                && inputs
                    .prefix
                    .iter()
                    .zip(expected)
                    .all(|(a, b)| Arc::ptr_eq(a, b)),
            "ValueError: Operative condition cannot substitute an alternate prefix."
        );
    }
    let event_regions: Vec<_> = overlay
        .allocation_events
        .iter()
        .filter_map(|event| match event {
            Event::ProjectCurrentJoinRegion(region) => Some(region),
            Event::ProjectCurrentMaterializedInput(_) => None,
        })
        .collect();
    assert!(
        event_regions.len() == overlay.current_regions.len()
            && event_regions
                .iter()
                .zip(&overlay.current_regions)
                .all(|(a, b)| Arc::ptr_eq(a, b))
            && overlay.current_regions.len() == overlay.current_readiness.len(),
        "ValueError: Current allocation ledger must retain every exact region once."
    );
    let mut allocation = &overlay
        .base
        .verification
        .root
        .join_regions
        .ending_allocation;
    let mut materialized: Vec<
        &Arc<crate::_project::project_current_join_inputs::ProjectCurrentMaterializedInput>,
    > = Vec::new();
    for event in &overlay.allocation_events {
        let (starting, ending) = match event {
            Event::ProjectCurrentJoinRegion(region) => {
                (&region.starting_allocation, &region.ending_allocation)
            }
            Event::ProjectCurrentMaterializedInput(input) => {
                (&input.starting_allocation, &input.ending_allocation)
            }
        };
        assert!(
            Arc::ptr_eq(starting, allocation),
            "ValueError: Current allocations require exact contiguous construction roots."
        );
        allocation = ending;
        if let Event::ProjectCurrentMaterializedInput(input) = event {
            assert!(
                !materialized
                    .iter()
                    .any(|item| item.authority.entry() == input.authority.entry()),
                "ValueError: One current producer cannot have competing materializations."
            );
            materialized.push(input);
        }
    }
    let is_item = |output: &crate::_project::project_ir_relational_properties::ProjectIRRelationalRowOutput,
                   item: &Arc<crate::_project::project_current_join_inputs::ProjectCurrentMaterializedInput>| {
        materialized_input(output).is_some_and(|found| Arc::ptr_eq(&found, item))
    };
    for item in &materialized {
        let consumed = overlay.current_regions.iter().any(|region| {
            region
                .input_properties
                .iter()
                .any(|properties| is_item(&properties.output, item))
        }) || materialized.iter().any(|other| {
            other
                .incoming
                .as_ref()
                .is_some_and(|incoming| is_item(&incoming.output, item))
                || other
                    .set_inputs
                    .iter()
                    .any(|parent| is_item(&parent.output, item))
        });
        assert!(
            consumed,
            "ValueError: Current input materialization requires an exact consumer."
        );
    }
    assert!(
        in_schedule_order(
            overlay
                .current_regions
                .iter()
                .map(|region| Arc::clone(&region.ledger.owner))
                .collect()
        ),
        "ValueError: Current JOIN regions must retain complete scheduled order."
    );
    let mut results = IndexMap::new();
    let mut tails = overlay.current_tails.iter();
    for (region, readiness) in overlay
        .current_regions
        .iter()
        .zip(&overlay.current_readiness)
    {
        assert!(
            Arc::ptr_eq(&region.conditions, historical)
                && region.input_scope.as_ref().is_some_and(|scope| {
                    overlay
                        .input_scopes
                        .iter()
                        .any(|item| Arc::ptr_eq(item, scope))
                }),
            "ValueError: Current JOIN region lost exact condition/input authority."
        );
        let selected: Vec<_> = operative
            .iter()
            .filter(|item| Arc::ptr_eq(&item.ledger, &region.ledger))
            .collect();
        assert!(
            region.operative.len() == selected.len()
                && region
                    .operative
                    .iter()
                    .zip(selected)
                    .all(|(a, b)| Arc::ptr_eq(a, b)),
            "ValueError: Current JOIN cannot consume stale condition readiness."
        );
        let source = match readiness {
            Readiness::ProjectConcreteJoinedRowSemantics(item) => {
                &item.namespaces.binding_environment.row_source
            }
            Readiness::ProjectNonConcreteJoinedRowSemantics(item) => match &item.namespaces {
                crate::_project::project_scalar_namespaces::ProjectJoinedLetNamespaceResult::ProjectConcreteJoinedLetNamespaces(item) => &item.binding_environment.row_source,
                crate::_project::project_scalar_namespaces::ProjectJoinedLetNamespaceResult::ProjectNonConcreteJoinedLetNamespaces(item) => &item.binding_environment.row_source,
            },
        };
        assert!(
            Arc::ptr_eq(&source.region, region)
                && Arc::ptr_eq(&source.base_verification, &overlay.base.verification),
            "ValueError: Current readiness must retain its exact input region."
        );
        let mut result = None;
        if let Readiness::ProjectConcreteJoinedRowSemantics(readiness) = readiness {
            let tail = tails
                .next()
                .filter(|tail| tail.results.len() == 1)
                .expect("ValueError: Current completion requires each exact local tail once.");
            let filters = &tail.window_set.aggregation_set.filter_set;
            assert!(
                Arc::ptr_eq(&filters.completion, &overlay.base)
                    && filters
                        .current_semantics
                        .as_ref()
                        .is_some_and(|semantics| Arc::ptr_eq(semantics, readiness)),
                "ValueError: Current tail cannot use foreign owner-local readiness."
            );
            result = Some(tail.results[0].clone());
        }
        results.insert(
            id(&region.ledger.owner),
            (Arc::clone(region), readiness.clone(), result),
        );
    }
    assert!(
        tails.next().is_none(),
        "ValueError: Current completion cannot retain an unrelated tail."
    );
    results
}

mod schedule;
pub use schedule::{
    _CurrentJoinBuild, _has_distinct, _has_set_outputs, _validate_completion_overlay_membership,
    build_project_effective_output_completion,
};

/// py: `_project/project_final_outputs.py:8879`
pub fn completed_set_admission_diagnostics(
    ast: &Ast,
    overlay: &Arc<ProjectEffectiveOutputCompletion>,
) -> Vec<Arc<Diagnostic>> {
    let mut diagnostics = Vec::new();
    for entry in &overlay.entries {
        let ProjectEffectiveOutputCompletionEntry::ProjectCompletedSetOutput(entry) = entry else {
            continue;
        };
        let owner = entry.owner();
        let facts = _semantic_facts(&overlay.base, &owner);
        let DefinitionOrValuesRelationDefEtcab6652::Definition(definition) = &owner.definition
        else {
            panic!("ValueError: Set admission requires its exact owner-held temporary cause.");
        };
        assert!(
            facts.helper_diagnostics
                == pietto_semantic::_flat_relational_admission::syntax_diagnostics(
                    ast,
                    *definition,
                    false,
                    false,
                ),
            "ValueError: Set admission requires its exact owner-held temporary cause."
        );
        diagnostics.extend(facts.helper_diagnostics.iter().cloned());
    }
    diagnostics
}

// Union accessors: the attribute reads Python makes on these unions by duck
// typing (`entry.owner`, `entry.base_entry`, `entry.dependencies`). Enum
// `==` already compares the variant's object by identity (`is`).
/// A set operand field as PIE-S2343 names it: its name and type, a Decimal with its precision and
/// scale or the reason it has none, and a declared type with its `module`.
fn set_field_type_text(
    field: &crate::_project::project_row_equivalence::ProjectRowEquivalenceField,
    module: bool,
) -> String {
    use crate::_project::project_row_equivalence::{
        ProjectRowEquivalenceReason as Reason, selected_field,
    };
    let row = selected_field(&field.selected);
    let kind = match (&field.decimal, field.reason) {
        (Some(decimal), _) => format!("Decimal({}, {})", decimal.precision, decimal.scale),
        (None, Some(Reason::DecimalParametersMissing)) if field.decimal_type_expr.is_none() => {
            "a computed Decimal of unknown digits".to_owned()
        }
        (None, Some(Reason::DecimalParametersMissing)) => {
            "a Decimal without a known precision and scale".to_owned()
        }
        (None, Some(Reason::DecimalParametersInvalid)) => {
            "a Decimal without a valid precision and scale".to_owned()
        }
        (None, Some(Reason::UnknownType | Reason::TypeEvidenceMismatch)) => {
            "of no known type".to_owned()
        }
        _ => {
            let (name, symbol) = (&row.resolved_type.name, &row.resolved_type.symbol);
            match symbol.as_ref().and_then(|symbol| symbol.path.as_str()) {
                Some(path) if module => format!("{name} of {path}"),
                _ => name.clone(),
            }
        }
    };
    format!("`{}` is {kind}", row.name)
}
